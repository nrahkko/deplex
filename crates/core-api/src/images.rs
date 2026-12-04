//! Kuvat Jellyfinistä ytimen kautta. Vaatii voimassa olevan istunnon.
//!
//! beta.43.2 (T3): rajatulla profiililla (lapsi tai ikäraja) kohteen näkyvyys tarkistetaan profiilin omalla
//! Jellyfin-käyttäjällä ennen kuvan hakua, jotta ikärajan ylittävän elokuvan juliste ei aukea jaetusta
//! linkistä. Itse kuva haetaan edelleen ylläpitäjän tunnisteella (Jellyfinin kuvapolku ei suodata käyttäjittäin),
//! mutta päätös tulee Jellyfinin `/Items/{id}?userId=` -vastauksesta, joka noudattaa käyttäjän politiikkaa.
//! Päätös pidetään välimuistissa 10 min (profiili, kohde), koska ruudukko hakee samat kuvat toistuvasti.

use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use reqwest::Method;
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    auth::session::Credential,
    db,
    jellyfin::{JfError, UserCtx},
    media::valid_id,
    state::{AppState, ProfileGate},
};

const KINDS: [&str; 7] = ["Primary", "Backdrop", "Thumb", "Logo", "Banner", "Art", "Disc"];

#[derive(Deserialize)]
pub struct ImgQuery {
    tag: Option<String>,
    w: Option<u32>,
    h: Option<u32>,
    q: Option<u32>,
}

pub(crate) async fn session_valid(state: &AppState, headers: &HeaderMap) -> bool {
    session_id(state, headers).await.is_some()
}

/// Istunnon tunniste välimuistista tai kannasta; `None` = ei voimassa olevaa istuntoa.
pub(crate) async fn session_id(state: &AppState, headers: &HeaderMap) -> Option<Uuid> {
    let cred = Credential::from_headers(headers)?;
    let key = cred.cache_key();
    if let Some(id) = state.cache.session_for_token(&key) {
        return Some(id);
    }
    match db::find_session(&state.db, &cred.hash()).await {
        Ok(Some((s, _))) if s.kind == cred.kind() => {
            state.cache.remember_token(key, s.id);
            Some(s.id)
        }
        _ => None,
    }
}

/// Rajatun profiilin näkyvyystarkistus. `true` = kuva saa näkyä. Rajaamaton profiili (aikuinen ilman
/// ikärajaa) tai istunto ilman aktiivista profiilia (profiilin valinta) ei vaadi tarkistusta.
async fn visible_for_session(state: &AppState, session_id: Uuid, item: &str) -> bool {
    let Some(session) = crate::stream::stream_session(state, session_id).await else {
        return false;
    };
    let Some(profile_id) = session.active_profile_id else {
        return true;
    };
    let gate = match state.cache.profile_gate(profile_id) {
        Some(g) => g,
        None => match db::profile_gate(&state.db, profile_id).await {
            Ok(Some(g)) => {
                state.cache.remember_profile_gate(profile_id, g.clone());
                g
            }
            _ => return false,
        },
    };
    let ProfileGate { restricted: true, jf_user_id: Some(user_id) } = gate else {
        return true;
    };
    if let Some(v) = state.cache.visibility(profile_id, item) {
        return v;
    }
    let (Some(token), Some(device_id)) = (session.jf_token.clone(), session.jf_device_id.clone()) else {
        return false;
    };
    let ctx = UserCtx { user_id: user_id.clone(), token, device_id };
    let q = [("userId", user_id)];
    // 0.9.0: avatussa yksityisessä tilassa myös yksityisten kirjastojen kuvat (ei välimuistiin: lukitus sulkee heti).
    if let Some(y) = crate::yksityinen::muistista(state, session_id, profile_id) {
        let qy = [("userId", y.user_id.clone())];
        if state.jf.user(&y, Method::GET, &format!("/Items/{item}"), &qy, None).await.is_ok() {
            return true;
        }
    }
    let visible = match state.jf.user(&ctx, Method::GET, &format!("/Items/{item}"), &q, None).await {
        Ok(_) => true,
        Err(JfError::NotFound) | Err(JfError::Status(_)) => false,
        Err(JfError::Unauthorized) => {
            // Tunniste vanheni: istunnon muu kutsu uusii sen, ja välimuisti vanhenee 30 s:ssa. Ei päätöstä muistiin.
            state.cache.invalidate(session_id);
            return false;
        }
        Err(e) => {
            tracing::debug!(virhe = %e, "kuvan näkyvyystarkistus epäonnistui");
            return false;
        }
    };
    state.cache.remember_visibility(profile_id, item, visible);
    visible
}

pub async fn image(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, kind)): Path<(String, String)>,
    Query(q): Query<ImgQuery>,
) -> Response {
    let Some(sid) = session_id(&state, &headers).await else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    // beta.61: tunnistetun tallenteen TMDb-kuvat (`/img/tmdb/<tiedosto>`); istunto tarkistettu yllä.
    if id == "tmdb" {
        return crate::tallenne::tmdb_kuva(&state, &kind, q.w).await;
    }
    if !valid_id(&id) || !KINDS.contains(&kind.as_str()) {
        return StatusCode::NOT_FOUND.into_response();
    }
    if !visible_for_session(&state, sid, &id).await {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut query: Vec<(&str, String)> = vec![("format", "Webp".into()), ("quality", q.q.unwrap_or(85).clamp(30, 100).to_string())];
    if let Some(tag) = q.tag.as_deref().filter(|t| t.len() <= 64 && t.bytes().all(|b| b.is_ascii_alphanumeric())) {
        query.push(("tag", tag.to_string()));
    }
    if let Some(w) = q.w {
        query.push(("maxWidth", w.clamp(16, 3840).to_string()));
    }
    if let Some(h) = q.h {
        query.push(("maxHeight", h.clamp(16, 2160).to_string()));
    }
    let mut res = fetch(&state, &id, &kind, &query).await;
    if !res.status().is_success() {
        return res;
    }
    let h = res.headers_mut();
    // Tagi vaihtuu, kun kuva vaihtuu: tagillinen osoite voidaan välimuistittaa pitkään.
    let cache = if q.tag.is_some() { "private, max-age=31536000, immutable" } else { "private, max-age=3600" };
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    res
}

/// Kuva Jellyfinistä ylläpitäjän tunnisteella. Vanhentunut tunniste uusitaan kerran.
pub async fn fetch(state: &AppState, id: &str, kind: &str, query: &[(&str, String)]) -> Response {
    let url = format!("{}/Items/{id}/Images/{kind}", state.jf.base());
    let mut resp = None;
    for attempt in 0..2 {
        let auth = match state.jf.admin_header().await {
            Ok(a) => a,
            Err(_) => return StatusCode::BAD_GATEWAY.into_response(),
        };
        let r = state.jf.stream_client().get(&url).query(query).header("Authorization", auth).send().await;
        if matches!(&r, Ok(x) if x.status().as_u16() == 401) && attempt == 0 {
            state.jf.forget_admin_token().await;
            continue;
        }
        resp = Some(r);
        break;
    }
    let Some(resp) = resp else {
        return StatusCode::BAD_GATEWAY.into_response();
    };
    let resp = match resp {
        Ok(r) if r.status().is_success() => r,
        Ok(r) if r.status().as_u16() == 404 => return StatusCode::NOT_FOUND.into_response(),
        Ok(r) => {
            tracing::debug!(tila = %r.status(), "kuvan haku epäonnistui");
            return StatusCode::BAD_GATEWAY.into_response();
        }
        Err(e) => {
            tracing::debug!(virhe = %e, "kuvan haku epäonnistui");
            return StatusCode::BAD_GATEWAY.into_response();
        }
    };
    let mut out = Response::builder().status(StatusCode::OK);
    let h = out.headers_mut().expect("rakentaja on kunnossa");
    for name in [header::CONTENT_TYPE, header::CONTENT_LENGTH, header::ETAG, header::LAST_MODIFIED] {
        if let Some(v) = resp.headers().get(name.as_str()).and_then(|v| HeaderValue::from_bytes(v.as_bytes()).ok()) {
            h.insert(name, v);
        }
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=3600"));
    out.body(Body::from_stream(resp.bytes_stream())).unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response())
}
