//! 0.23.0: puhelinsovelluksen (Android-hybridi) selainistunto laitteen istunnosta.
//!
//! Puhelinsovellus näyttää palvelimen oman käyttöliittymän WebView'ssa. Jotta käyttäjän ei tarvitse kirjautua toiseen
//! kertaan, laitteen istunto (Bearer) voi pyytää kertakäyttöisen siirtokoodin (`POST /api/laite/verkkoistunto`), ja
//! WebView avaa sillä selainistunnon (`GET /auth/laite-siirto`). Uusi istunto on tavallinen selainistunto (eväste +
//! CSRF) samalle tilille ja samalle profiilille kuin laitteella.
//!
//! Turvallisuus:
//! - koodi on 32 merkin satunnainen tunniste, voimassa 60 s ja vain kerran; muistissa on vain sen tiiviste;
//! - koodi kulkee otsakkeessa `X-Deplex-Siirto`, ei osoitteessa (ei lokeihin eikä selainhistoriaan). Toinen sivusto ei
//!   voi lähettää omaa otsakettaan selaimen kautta (CORS-esikysely hylätään), joten koodia ei voi käyttää kirjautumisen
//!   ristisivuhyökkäykseen;
//! - uusi istunto ei ole "tuore": ylläpito, laitteiden hyväksyntä ja PIN-koodin ohitus vaativat edelleen uuden
//!   kirjautumisen. PIN-koodin aika kopioidaan, joten pääprofiili ei pysy auki pidempään kuin laitteella;
//! - kioskitilan laitteet eivät saa koodia.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    Json,
};
use serde::Deserialize;
use serde_json::json;
use time::OffsetDateTime;

use crate::{
    auth::session::{AUTH_FRESH, Auth, SESSION_COOKIE, set_cookie},
    crypto, db,
    error::{AppError, AppResult},
    state::AppState,
};

pub const HEADER: &str = "x-deplex-siirto";
const VOIMASSA: Duration = Duration::from_secs(60);
const ENINTAAN: usize = 64;

struct Siirto {
    tili: db::Account,
    profiili: Option<uuid::Uuid>,
    pin: Option<OffsetDateTime>,
    laite: uuid::Uuid,
    loppuu: Instant,
}

static SIIRROT: LazyLock<Mutex<HashMap<Vec<u8>, Siirto>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn siivoa(m: &mut HashMap<Vec<u8>, Siirto>) {
    let nyt = Instant::now();
    m.retain(|_, s| s.loppuu > nyt);
}

/// Laitteen istunto pyytää siirtokoodin.
pub async fn luo(auth: Auth) -> AppResult<Response> {
    if !auth.is_device() {
        return Err(AppError::Forbidden("vain laitteen istunnolle"));
    }
    if auth.kioski.on() || auth.kioski.vieras {
        return Err(AppError::Forbidden("kioskitila"));
    }
    let koodi = crypto::random_token(32);
    {
        let mut m = SIIRROT.lock().unwrap_or_else(|e| e.into_inner());
        siivoa(&mut m);
        if m.len() >= ENINTAAN {
            return Err(AppError::TooMany("siirtokoodeja"));
        }
        m.insert(
            crypto::sha256(koodi.as_bytes()),
            Siirto {
                tili: auth.account.clone(),
                profiili: auth.profile.as_ref().map(|p| p.id),
                pin: auth.session.pin_verified_at,
                laite: auth.session.id,
                loppuu: Instant::now() + VOIMASSA,
            },
        );
    }
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({ "koodi": koodi, "voimassa": VOIMASSA.as_secs() })),
    )
        .into_response())
}

#[derive(Deserialize)]
pub struct SiirtoQuery {
    next: Option<String>,
}

/// WebView avaa selainistunnon siirtokoodilla (otsakkeessa) ja ohjataan `next`-sivulle.
pub async fn avaa(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<SiirtoQuery>) -> Response {
    match avaa_sisalto(&state, &headers, q).await {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "laitteen siirtokoodi hylättiin");
            (StatusCode::UNAUTHORIZED, [(header::CACHE_CONTROL, "no-store")], "siirtokoodi ei kelpaa").into_response()
        }
    }
}

async fn avaa_sisalto(state: &AppState, headers: &HeaderMap, q: SiirtoQuery) -> AppResult<Response> {
    let koodi = headers.get(HEADER).and_then(|v| v.to_str().ok()).map(str::trim).filter(|k| !k.is_empty() && k.len() <= 128).ok_or(AppError::Unauthorized)?;
    let s = {
        let mut m = SIIRROT.lock().unwrap_or_else(|e| e.into_inner());
        siivoa(&mut m);
        m.remove(&crypto::sha256(koodi.as_bytes())).ok_or(AppError::Unauthorized)?
    };
    // Laitteen istunto on yhä olemassa (poistettua laitetta ei voi käyttää siirtoon).
    let elossa: Option<i32> = sqlx::query_scalar("select 1 from session where id = $1 and kind = $2 and expires_at > now()")
        .bind(s.laite)
        .bind(db::KIND_DEVICE)
        .fetch_optional(&state.db)
        .await
        .map_err(AppError::from)?;
    if elossa.is_none() {
        return Err(AppError::Unauthorized);
    }
    let vanha = OffsetDateTime::now_utc() - AUTH_FRESH - time::Duration::minutes(1);
    let (token, ttl) = crate::auth::start_browser_session(state, headers, &s.tili, vanha, false, None).await?;
    if let Some(pid) = s.profiili {
        if let Some((uusi, _)) = db::find_session(&state.db, &crypto::sha256(token.as_bytes())).await? {
            db::set_session_profile(&state.db, uusi.id, Some(pid), s.pin, None, None).await?;
        }
    }
    db::audit(&state.db, Some(s.tili.id), None, "laite-siirto", json!({ "laite": s.laite })).await;
    let next = crate::auth::safe_next(q.next.as_deref());
    let mut r = Redirect::to(&next).into_response();
    let h = r.headers_mut();
    h.append(header::SET_COOKIE, set_cookie(SESSION_COOKIE, &token, ttl.whole_seconds(), state.cookie_secure()));
    h.insert(header::CACHE_CONTROL, "no-store".parse().expect("vakio"));
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tili() -> db::Account {
        db::Account { id: uuid::Uuid::nil(), oidc_sub: "s".into(), display_name: "t".into(), email: None, roles: vec![], auth_kind: "local".into() }
    }

    #[test]
    fn vanhentuneet_siivotaan() {
        let mut m = HashMap::new();
        m.insert(vec![1], Siirto { tili: tili(), profiili: None, pin: None, laite: uuid::Uuid::nil(), loppuu: Instant::now() - Duration::from_secs(1) });
        m.insert(vec![2], Siirto { tili: tili(), profiili: None, pin: None, laite: uuid::Uuid::nil(), loppuu: Instant::now() + VOIMASSA });
        siivoa(&mut m);
        assert_eq!(m.len(), 1);
        assert!(m.contains_key(&vec![2]));
    }
}
