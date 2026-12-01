//! Aikajanan esikatselukuvat (beta.49, päätös 8.11.2026, P-TRICKPLAY A).
//!
//! Jellyfin tekee kuvat itse ajastetulla tehtävällä klo 02.00, enintään 5 h yössä, vain avainruuduista ja
//! näytönohjaimen purulla (mittaus 8.11.2026: koko kirjasto noin 9 h). Kirjastoskannaus ei tee kuvia. Ydin
//! asettaa tämän käynnistyksessä (`jellyfin::apply_trickplay_options`, `jellyfin::set_trickplay`) ja välittää kuvat:
//!
//! - `GET /api/items/{id}/trickplay?lahde=` = kuvien muoto profiilin omalla Jellyfin-tunnisteella (sama
//!   oikeustarkistus kuin kohteen sivulla). Ei kuvia = `{"trickplay": null}`, ei virhettä: soitin näyttää silloin
//!   pelkän ajan.
//! - `GET /api/items/{id}/trickplay/{leveys}/{arkki}.jpg?lahde=` = yksi arkki (sarakkeet × rivit kuvaa). Näkyvyys
//!   tarkistetaan profiilin tunnisteella (päätös välimuistissa 10 min kuten kuvissa), itse arkki haetaan
//!   ylläpitäjän tunnisteella.
//!
//! `lahde` = toistettava versio (`mediaSourceId`). Jos sitä ei ole annettu, käytetään kohteen omaa versiota. Pyydetyn
//! version puuttuessa kuvia ei näytetä lainkaan, koska toisen version kuvat osuisivat väärään kohtaan.
//!
//! **Turvallisuus (beta.49.1):** Jellyfin hakee arkin `mediaSourceId`:n perusteella ja jättää polun `itemId`:n huomiotta
//! (`GetItemById(mediaSourceId ?? itemId)`). Siksi `lahde` hyväksytään vain, jos se on juuri tämän kohteen versio
//! (avain kohteen `Trickplay`-kentässä, luettuna profiilin omalla tunnisteella). Muuten lapsiprofiili voisi pyytää
//! sallitun elokuvan osoitteella K-18-elokuvan kuvia. Päätös (profiili, kohde, versio) pidetään välimuistissa 10 min.

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    auth::session::{AdminAuth, Viewer},
    error::{AppError, AppResult},
    jellyfin::TRICKPLAY_TASK,
    media::{call, check_id, uid, valid_id},
    state::AppState,
    toiveet::require_owner,
};

/// Soitin hakee lähimmän leveyden tähän (Jellyfin tekee asetusten mukaan vain 320 px).
const TOIVELEVEYS: u32 = 320;
const ARKKI_MAX: u32 = 100_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arkisto {
    /// Versio (Jellyfinin `mediaSourceId`), jonka kuvat nämä ovat.
    pub lahde: String,
    /// Polun leveys (Jellyfinin avain) ja yhden kuvan todellinen koko.
    pub leveys: u32,
    pub kuva_leveys: u32,
    pub kuva_korkeus: u32,
    pub sarakkeet: u32,
    pub rivit: u32,
    pub maara: u32,
    pub vali_ms: u32,
}

fn tunniste(s: &str) -> String {
    s.replace('-', "").to_ascii_lowercase()
}

fn luku(v: &Value, k: &str, ala: u64, yla: u64) -> Option<u32> {
    v.get(k).and_then(Value::as_u64).filter(|n| (ala..=yla).contains(n)).map(|n| n as u32)
}

/// Jellyfinin `Trickplay`-kenttä (`{mediaSourceId: {leveys: TrickplayInfoDto}}`) → käytettävä arkisto. Järjettömät
/// arvot hylätään (soitin laskee niistä kuvan kohdan ja arkin numeron).
pub fn valitse(tp: &Value, lahde: Option<&str>, kohde: &str) -> Option<Arkisto> {
    let versiot = tp.as_object()?;
    let avain = match lahde {
        Some(l) => versiot.keys().find(|k| tunniste(k) == tunniste(l))?,
        None => versiot.keys().find(|k| tunniste(k) == tunniste(kohde)).or_else(|| versiot.keys().next())?,
    };
    let mut paras: Option<Arkisto> = None;
    for (w, info) in versiot.get(avain)?.as_object()? {
        let Some(leveys) = w.parse::<u32>().ok().filter(|w| (16..=1920).contains(w)) else { continue };
        let (Some(kuva_leveys), Some(kuva_korkeus), Some(sarakkeet), Some(rivit), Some(maara), Some(vali_ms)) = (
            luku(info, "Width", 16, 1920),
            luku(info, "Height", 9, 1080),
            luku(info, "TileWidth", 1, 32),
            luku(info, "TileHeight", 1, 32),
            luku(info, "ThumbnailCount", 1, 1_000_000),
            luku(info, "Interval", 500, 600_000),
        ) else {
            continue;
        };
        let a = Arkisto { lahde: tunniste(avain), leveys, kuva_leveys, kuva_korkeus, sarakkeet, rivit, maara, vali_ms };
        if paras.as_ref().is_none_or(|p| a.leveys.abs_diff(TOIVELEVEYS) < p.leveys.abs_diff(TOIVELEVEYS)) {
            paras = Some(a);
        }
    }
    paras
}

impl Arkisto {
    fn json(&self, kohde: &str) -> Value {
        json!({
            "width": self.kuva_leveys,
            "height": self.kuva_korkeus,
            "columns": self.sarakkeet,
            "rows": self.rivit,
            "count": self.maara,
            "intervalMs": self.vali_ms,
            "url": format!("/api/items/{kohde}/trickplay/{}/{{arkki}}.jpg?lahde={}", self.leveys, self.lahde),
        })
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Kysely {
    lahde: Option<String>,
}

fn lahde_kyselysta(q: &Kysely) -> AppResult<Option<&str>> {
    match q.lahde.as_deref().filter(|l| !l.is_empty()) {
        Some(l) if valid_id(l) => Ok(Some(l)),
        Some(_) => Err(AppError::BadRequest("virheellinen versio".into())),
        None => Ok(None),
    }
}

/// `GET /api/items/{id}/trickplay`: esikatselukuvien muoto tai `null`.
pub async fn tiedot(State(state): State<AppState>, v: Viewer, Path(id): Path<String>, Query(q): Query<Kysely>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    let lahde = lahde_kyselysta(&q)?;
    // beta.49.2: kielteinen päätös (kohde ei näy profiilille) muistetaan 10 min, ettei piilotetun kohteen soittimen
    // avaus kysy Jellyfiniltä joka kerta. Myönteistä ei oikaista: kuvien muoto haetaan aina tuoreena.
    let avain = format!("tpk:{}", tunniste(&id));
    if state.cache.visibility(v.profile.id, &avain) == Some(false) {
        return Err(AppError::NotFound);
    }
    // Oikeustarkistus myös, kun ominaisuus on pois: sama vastaus kuin kohteen sivulla.
    let it = match call(&state, &v, Method::GET, &format!("/Items/{id}"), &[uid(&v), ("fields", "Trickplay".into())], None).await {
        Err(AppError::NotFound) => {
            state.cache.remember_visibility(v.profile.id, &avain, false);
            return Err(AppError::NotFound);
        }
        muu => muu?,
    };
    if !state.cfg.trickplay {
        return Ok(Json(json!({ "trickplay": null })));
    }
    let a = it.get("Trickplay").and_then(|tp| valitse(tp, lahde, &id));
    Ok(Json(json!({ "trickplay": a.map(|a| a.json(&id)) })))
}

/// Onko versio `lahde` tämän kohteen esikatselukuvien versio ja näkyykö kohde profiilille (Jellyfin profiilin
/// tunnisteella). Ilman `lahde`-arvoa riittää, että kohteella on kuvia. Päätös välimuistiin avaimella `tp:<kohde>:<versio>`.
async fn sallittu(state: &AppState, v: &Viewer, id: &str, lahde: Option<&str>) -> AppResult<()> {
    let avain = format!("tp:{}:{}", tunniste(id), lahde.map(tunniste).unwrap_or_default());
    match state.cache.visibility(v.profile.id, &avain) {
        Some(true) => return Ok(()),
        Some(false) => return Err(AppError::NotFound),
        None => {}
    }
    let ok = match call(state, v, Method::GET, &format!("/Items/{id}"), &[uid(v), ("fields", "Trickplay".into())], None).await {
        Ok(it) => it.get("Trickplay").and_then(Value::as_object).is_some_and(|versiot| match lahde {
            Some(l) => versiot.keys().any(|k| tunniste(k) == tunniste(l)),
            None => !versiot.is_empty(),
        }),
        Err(AppError::NotFound) => false,
        Err(e) => return Err(e),
    };
    state.cache.remember_visibility(v.profile.id, &avain, ok);
    if ok { Ok(()) } else { Err(AppError::NotFound) }
}

/// `GET /api/items/{id}/trickplay/{leveys}/{arkki}.jpg`: yksi arkki Jellyfinistä.
pub async fn arkki(
    State(state): State<AppState>,
    v: Viewer,
    Path((id, leveys, tiedosto)): Path<(String, String, String)>,
    Query(q): Query<Kysely>,
    otsikot: HeaderMap,
) -> AppResult<Response> {
    check_id(&id)?;
    let lahde = lahde_kyselysta(&q)?;
    let leveys: u32 = leveys.parse().ok().filter(|w| (16..=1920).contains(w)).ok_or(AppError::NotFound)?;
    let n: u32 = tiedosto
        .strip_suffix(".jpg")
        .filter(|s| !s.is_empty() && s.len() <= 6 && s.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|s| s.parse().ok())
        .filter(|n| *n < ARKKI_MAX)
        .ok_or(AppError::NotFound)?;
    if !state.cfg.trickplay {
        return Err(AppError::NotFound);
    }
    sallittu(&state, &v, &id, lahde).await?;
    let mut query: Vec<(&str, String)> = Vec::new();
    if let Some(l) = lahde {
        query.push(("mediaSourceId", tunniste(l)));
    }
    let url = format!("{}/Videos/{id}/Trickplay/{leveys}/{n}.jpg", state.jf.base());
    // beta.49.2: selaimen `If-None-Match` välitetään Jellyfinille, jotta tunnin välimuistiajan jälkeen vastaus on
    // 304 eikä koko arkki (noin 1 Mt) uudestaan.
    let ehto = otsikot.get(header::IF_NONE_MATCH).cloned();
    Ok(hae(&state, &url, &query, ehto).await)
}

/// beta.49.2: `304 Not Modified` ilman runkoa; ETag ja välimuistiaika mukana, jotta selain jatkaa saman arkin käyttöä.
fn vastaa_304(etag: Option<&[u8]>) -> Response {
    let mut out = Response::builder().status(StatusCode::NOT_MODIFIED);
    let h = out.headers_mut().expect("rakentaja on kunnossa");
    if let Some(v) = etag.and_then(|e| HeaderValue::from_bytes(e).ok()) {
        h.insert(header::ETAG, v);
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=3600"));
    out.body(Body::empty()).unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response())
}

/// Arkki Jellyfinistä ylläpitäjän tunnisteella. Vanhentunut tunniste uusitaan kerran.
async fn hae(state: &AppState, url: &str, query: &[(&str, String)], ehto: Option<HeaderValue>) -> Response {
    let mut vastaus = None;
    for yritys in 0..2 {
        let Ok(auth) = state.jf.admin_header().await else {
            return StatusCode::BAD_GATEWAY.into_response();
        };
        let mut pyynto = state.jf.stream_client().get(url).query(query).header("Authorization", auth);
        if let Some(e) = &ehto {
            pyynto = pyynto.header(reqwest::header::IF_NONE_MATCH, e.as_bytes());
        }
        let r = pyynto.send().await;
        if matches!(&r, Ok(x) if x.status().as_u16() == 401) && yritys == 0 {
            state.jf.forget_admin_token().await;
            continue;
        }
        vastaus = Some(r);
        break;
    }
    let r = match vastaus {
        // Jellyfin ei aina vastaa 304:llä, vaikka ETag täsmää: verrataan itse ja jätetään runko lähettämättä.
        Some(Ok(r)) if r.status().is_success() && ehto.is_some() && r.headers().get("etag").map(|e| e.as_bytes()) == ehto.as_ref().map(HeaderValue::as_bytes) => {
            return vastaa_304(r.headers().get("etag").map(|v| v.as_bytes()));
        }
        Some(Ok(r)) if r.status().is_success() => r,
        Some(Ok(r)) if r.status().as_u16() == 304 => return vastaa_304(r.headers().get("etag").map(|v| v.as_bytes())),
        Some(Ok(r)) if r.status().as_u16() == 404 => return StatusCode::NOT_FOUND.into_response(),
        Some(Ok(r)) => {
            tracing::debug!(tila = %r.status(), "esikatselukuvan haku epäonnistui");
            return StatusCode::BAD_GATEWAY.into_response();
        }
        Some(Err(e)) => {
            tracing::debug!(virhe = %e, "esikatselukuvan haku epäonnistui");
            return StatusCode::BAD_GATEWAY.into_response();
        }
        None => return StatusCode::BAD_GATEWAY.into_response(),
    };
    let mut out = Response::builder().status(StatusCode::OK);
    let h = out.headers_mut().expect("rakentaja on kunnossa");
    for name in [header::CONTENT_LENGTH, header::ETAG, header::LAST_MODIFIED] {
        if let Some(v) = r.headers().get(name.as_str()).and_then(|v| HeaderValue::from_bytes(v.as_bytes()).ok()) {
            h.insert(name, v);
        }
    }
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    // Sama välimuistiaika kuin julisteilla: selainta voi käyttää useampi profiili, eikä osoite erottele niitä.
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=3600"));
    out.body(Body::from_stream(r.bytes_stream())).unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response())
}

/// `POST /api/admin/esikatselukuvat/kaynnista`: yöajo nyt (koeajo; ylläpito → Jellyfin → tehtävät).
pub async fn admin_kaynnista(State(state): State<AppState>, AdminAuth(auth): AdminAuth) -> AppResult<StatusCode> {
    require_owner(&auth)?;
    if !state.cfg.trickplay {
        return Err(AppError::NotFound);
    }
    state.jf.run_task(TRICKPLAY_TASK).await?;
    crate::db::audit(&state.db, Some(auth.account.id), auth.profile.as_ref().map(|p| p.id), "esikatselukuvat_kaynnistys", json!({})).await;
    tracing::info!(tapahtuma = "esikatselukuvat_kaynnistys", "ylläpitäjä käynnisti esikatselukuvien teon");
    Ok(StatusCode::ACCEPTED)
}

/// `POST /api/admin/esikatselukuvat/pysayta`: käynnissä oleva ajo seis (valmiit kuvat säilyvät).
pub async fn admin_pysayta(State(state): State<AppState>, AdminAuth(auth): AdminAuth) -> AppResult<StatusCode> {
    require_owner(&auth)?;
    if !state.cfg.trickplay {
        return Err(AppError::NotFound);
    }
    state.jf.stop_task(TRICKPLAY_TASK).await?;
    crate::db::audit(&state.db, Some(auth.account.id), auth.profile.as_ref().map(|p| p.id), "esikatselukuvat_pysaytys", json!({})).await;
    tracing::info!(tapahtuma = "esikatselukuvat_pysaytys", "ylläpitäjä pysäytti esikatselukuvien teon");
    Ok(StatusCode::ACCEPTED)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdef0123456789abcdef";
    const TOINEN: &str = "fedcba9876543210fedcba9876543210";

    fn info(w: u64, h: u64) -> Value {
        json!({ "Width": w, "Height": h, "TileWidth": 10, "TileHeight": 10, "ThumbnailCount": 540, "Interval": 10000, "Bandwidth": 120000 })
    }

    #[test]
    fn valinta() {
        let tp = json!({ ID: { "320": info(320, 134) }, TOINEN: { "320": info(320, 180), "640": info(640, 360) } });
        let a = valitse(&tp, None, ID).expect("oma versio");
        assert_eq!((a.lahde.as_str(), a.leveys, a.kuva_korkeus, a.sarakkeet, a.rivit, a.maara, a.vali_ms), (ID, 320, 134, 10, 10, 540, 10_000));
        let b = valitse(&tp, Some("FEDCBA98-7654-3210-FEDC-BA9876543210"), ID).expect("pyydetty versio väliviivoin");
        assert_eq!((b.lahde.as_str(), b.leveys, b.kuva_korkeus), (TOINEN, 320, 180), "lähin 320:tä");
        assert!(valitse(&tp, Some("11111111111111111111111111111111"), ID).is_none(), "pyydetty versio puuttuu → ei kuvia");
        let vain_toinen = json!({ TOINEN: { "320": info(320, 180) } });
        assert_eq!(valitse(&vain_toinen, None, ID).map(|a| a.lahde), Some(TOINEN.to_string()), "ainoa versio kelpaa");
        assert!(valitse(&json!({}), None, ID).is_none());
        assert!(valitse(&Value::Null, None, ID).is_none());
        let isot = json!({ ID: { "640": info(640, 360), "1280": info(1280, 720) } });
        assert_eq!(valitse(&isot, None, ID).map(|a| a.leveys), Some(640));
    }

    #[test]
    fn jarjettomat_arvot_hylataan() {
        for (k, v) in [("TileWidth", json!(0)), ("TileHeight", json!(99)), ("ThumbnailCount", json!(0)), ("Interval", json!(10)), ("Width", json!(-1))] {
            let mut i = info(320, 180);
            i[k] = v;
            assert!(valitse(&json!({ ID: { "320": i } }), None, ID).is_none(), "{k}");
        }
        let mut puuttuu = info(320, 180);
        puuttuu.as_object_mut().expect("olio").remove("Height");
        assert!(valitse(&json!({ ID: { "320": puuttuu } }), None, ID).is_none());
        assert!(valitse(&json!({ ID: { "abc": info(320, 180), "99999": info(320, 180) } }), None, ID).is_none());
        let osin = json!({ ID: { "abc": info(320, 180), "320": info(320, 180) } });
        assert_eq!(valitse(&osin, None, ID).map(|a| a.leveys), Some(320), "kelvoton leveys ohitetaan, kelvollinen jää");
    }

    #[test]
    fn vastaus() {
        let a = valitse(&json!({ ID: { "320": info(320, 180) } }), None, ID).expect("arkisto");
        let j = a.json(ID);
        assert_eq!(j["url"], format!("/api/items/{ID}/trickplay/320/{{arkki}}.jpg?lahde={ID}"));
        assert_eq!((j["columns"].as_u64(), j["rows"].as_u64(), j["intervalMs"].as_u64()), (Some(10), Some(10), Some(10_000)));
    }
}
