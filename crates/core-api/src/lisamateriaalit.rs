//! Lisämateriaalit (1.5, päätös 3.12.2026, suunnitelma 4.5, P3 = B).
//!
//! `GET /api/items/{id}/lisamateriaalit` elokuvalle tai sarjalle:
//! - **kirjasto:** Jellyfinin lisämateriaalit (`SpecialFeatures`; sarjalla myös kausien omat, esim. Scrubsin
//!   *Extras*-kansiot). Haetaan profiilin omalla Jellyfin-tunnisteella, joten kirjastot ja ikärajat pätevät. Näytteet
//!   (`Sample`) ja tunnusmusiikit jätetään pois. Videot toistetaan Median soittimessa kuten muutkin kohteet.
//! - **youtube:** TMDb:n videot Seerrin kautta (sama välimuisti kuin trailereilla): kulissien takaa, featuretteja,
//!   mokat, klippejä, teaserit ja muut trailerit. Traileri-napin video jätetään pois. Ei lapsiprofiileille, kuten
//!   trailerit (päätös 31.10.2026).
//!
//! `GET /api/lisamateriaalit/kuva/{youtubeId}` = YouTube-videon pikkukuva ytimen kautta, jotta katsojan osoite ei näy
//! Googlelle sivua avattaessa (vasta kun video käynnistetään, kuten trailereissa).

use std::{sync::OnceLock, time::Duration};

use axum::{
    Json,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::{StreamExt, stream};
use reqwest::Method;
use serde_json::{Value, json};

use crate::{
    auth::session::Viewer,
    error::AppResult,
    media::{call, check_id, map_item, uid},
    seerr::{self, Kind, Video},
    state::AppState,
};

/// Kirjaston lisämateriaaleja enintään (sarjassa kaikki kaudet yhteensä) ja YouTube-videoita enintään.
const KIRJASTO_MAX: usize = 80;
const YOUTUBE_MAX: usize = 24;
const KUVA_MAX: usize = 1024 * 1024;

/// Jellyfinin `ExtraType` → laji. `None` = ei näytetä (näytteet, tunnusmusiikit ja -videot).
fn kirjaston_laji(extra: Option<&str>) -> Option<&'static str> {
    match extra {
        Some("Sample" | "ThemeSong" | "ThemeVideo") => None,
        Some("BehindTheScenes") => Some("kulissit"),
        Some("DeletedScene") => Some("poistettu"),
        Some("Featurette") => Some("featurette"),
        Some("Interview") => Some("haastattelu"),
        Some("Scene") => Some("kohtaus"),
        Some("Short") => Some("lyhyt"),
        Some("Trailer") => Some("traileri"),
        Some("Clip") => Some("klippi"),
        _ => Some("muu"),
    }
}

/// TMDb:n videotyyppi → laji ja järjestys (kulissien takaa ensin, trailerit viimeisinä). Muut tyypit jätetään pois.
fn youtube_laji(tyyppi: &str) -> Option<(&'static str, u8)> {
    match tyyppi {
        "Behind the Scenes" => Some(("kulissit", 0)),
        "Featurette" => Some(("featurette", 1)),
        "Bloopers" => Some(("mokat", 2)),
        "Clip" => Some(("klippi", 3)),
        "Opening Credits" => Some(("alkutekstit", 4)),
        "Teaser" => Some(("teaser", 5)),
        "Trailer" => Some(("traileri", 6)),
        _ => None,
    }
}

/// YouTube-videot lisämateriaaleiksi: tunnetut tyypit lajeittain (TMDb:n järjestys lajin sisällä), ilman
/// Traileri-napin videota.
pub fn youtube_lista(videot: &[Video], paatraileri: Option<&str>) -> Vec<Value> {
    let mut l: Vec<(u8, usize, &Video, &'static str)> = videot
        .iter()
        .enumerate()
        .filter(|(_, v)| Some(v.youtube_id.as_str()) != paatraileri)
        .filter_map(|(i, v)| youtube_laji(&v.tyyppi).map(|(laji, j)| (j, i, v, laji)))
        .collect();
    l.sort_by_key(|(j, i, _, _)| (*j, *i));
    l.into_iter()
        .take(YOUTUBE_MAX)
        .map(|(_, _, v, laji)| {
            json!({
                "youtubeId": v.youtube_id,
                "name": v.name,
                "laji": laji,
                "kuva": format!("/api/lisamateriaalit/kuva/{}", v.youtube_id),
            })
        })
        .collect()
}

fn lukumaara(v: &Value) -> u64 {
    v.get("SpecialFeatureCount").and_then(Value::as_u64).unwrap_or(0)
}

/// Yhden kohteen (elokuva, sarja tai kausi) lisämateriaalit. Virhe = ei lisämateriaaleja (sivu näkyy silti).
async fn omistajan(state: &AppState, v: &Viewer, omistaja: &str, kausi: Option<i64>) -> Vec<Value> {
    let r = match call(state, v, Method::GET, &format!("/Items/{omistaja}/SpecialFeatures"), &[uid(v)], None).await {
        Ok(r) => r,
        Err(e) => {
            tracing::debug!(virhe = %e, "lisämateriaalien haku epäonnistui");
            return Vec::new();
        }
    };
    let lista = r.as_array().or_else(|| r.get("Items").and_then(Value::as_array)).cloned().unwrap_or_default();
    lista
        .iter()
        .filter_map(|x| {
            let laji = kirjaston_laji(x.get("ExtraType").and_then(Value::as_str))?;
            let mut m = map_item(x);
            m["laji"] = json!(laji);
            m["kausi"] = json!(kausi);
            Some(m)
        })
        .collect()
}

/// `GET /api/items/{id}/lisamateriaalit`
pub async fn hae(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    let q = vec![uid(&v), ("fields", "ProviderIds,RemoteTrailers,SpecialFeatureCount".to_string())];
    let d = call(&state, &v, Method::GET, &format!("/Items/{id}"), &q, None).await?;
    let kind = match d.get("Type").and_then(Value::as_str) {
        Some("Movie") => Kind::Movie,
        Some("Series") => Kind::Series,
        _ => return Ok(Json(json!({ "kirjasto": [], "youtube": [] }))),
    };

    let mut kirjasto = if lukumaara(&d) > 0 { omistajan(&state, &v, &id, None).await } else { Vec::new() };
    if kind == Kind::Series {
        let q = vec![uid(&v), ("fields", "SpecialFeatureCount".to_string())];
        let kaudet = call(&state, &v, Method::GET, &format!("/Shows/{id}/Seasons"), &q, None).await.unwrap_or(Value::Null);
        let kaudet: Vec<(String, Option<i64>)> = kaudet
            .get("Items")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter(|s| lukumaara(s) > 0)
                    .filter_map(|s| Some((s.get("Id")?.as_str()?.to_string(), s.get("IndexNumber").and_then(Value::as_i64))))
                    .collect()
            })
            .unwrap_or_default();
        let (st, vw) = (&state, &v);
        let mut osat: Vec<(Option<i64>, Vec<Value>)> = stream::iter(kaudet)
            .map(|(sid, n)| async move { (n, omistajan(st, vw, &sid, n).await) })
            .buffer_unordered(4)
            .collect()
            .await;
        osat.sort_by_key(|(n, _)| n.unwrap_or(i64::MAX));
        for (_, l) in osat {
            kirjasto.extend(l);
        }
    }
    kirjasto.truncate(KIRJASTO_MAX);

    // Lapsiprofiilille ei YouTubea (kuten trailerit).
    let youtube = if v.profile.kind == "child" {
        Vec::new()
    } else {
        let tmdb = d
            .get("ProviderIds")
            .and_then(|p| p.get("Tmdb"))
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|n| *n > 0);
        match (state.seerr.as_ref(), tmdb) {
            (Some(s), Some(n)) => match s.videot(kind, n).await {
                Some(videot) => {
                    // Traileri-nappi näyttää Jellyfinin trailerin, muuten ensimmäisen TMDb-trailerin (toiveet::trailer).
                    let paa = seerr::from_jellyfin(&d).or_else(|| seerr::valitse_traileri(&videot));
                    youtube_lista(&videot, paa.as_ref().map(|t| t.youtube_id.as_str()))
                }
                None => Vec::new(),
            },
            _ => Vec::new(),
        }
    };
    Ok(Json(json!({ "kirjasto": kirjasto, "youtube": youtube })))
}

/// Pikkukuvien palvelin (testeissä `DEPLEX_YOUTUBE_KUVAT` osoittaa jäljitelmään).
fn kuvapalvelin() -> &'static str {
    static K: OnceLock<String> = OnceLock::new();
    K.get_or_init(|| std::env::var("DEPLEX_YOUTUBE_KUVAT").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "https://i.ytimg.com".into()))
        .trim_end_matches('/')
}

/// `GET /api/lisamateriaalit/kuva/{youtubeId}`: 320 × 180 -pikkukuva. Vaatii istunnon (kuten julisteet).
pub async fn kuva(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if !crate::images::session_valid(&state, &headers).await {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if !seerr::valid_youtube_id(&id) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let url = format!("{}/vi/{id}/mqdefault.jpg", kuvapalvelin());
    let r = match state.ext_http.get(url).timeout(Duration::from_secs(10)).send().await {
        Ok(r) if r.status().is_success() => r,
        Ok(r) if r.status() == StatusCode::NOT_FOUND => return StatusCode::NOT_FOUND.into_response(),
        Ok(r) => {
            tracing::debug!(tila = %r.status(), "YouTube-pikkukuva ei latautunut");
            return StatusCode::BAD_GATEWAY.into_response();
        }
        Err(e) => {
            tracing::debug!(virhe = %e.without_url(), "YouTube-pikkukuva ei latautunut");
            return StatusCode::BAD_GATEWAY.into_response();
        }
    };
    let ctype = r.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let ctype = match ctype.split(';').next().unwrap_or("").trim() {
        t @ ("image/jpeg" | "image/webp" | "image/png") => t.to_string(),
        _ => return StatusCode::BAD_GATEWAY.into_response(),
    };
    if r.content_length().is_some_and(|n| n as usize > KUVA_MAX) {
        return StatusCode::BAD_GATEWAY.into_response();
    }
    let bytes = match r.bytes().await {
        Ok(b) if b.len() <= KUVA_MAX => b,
        _ => return StatusCode::BAD_GATEWAY.into_response(),
    };
    let mut res = Response::new(Body::from(bytes));
    let h = res.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&ctype) {
        h.insert(header::CONTENT_TYPE, v);
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=604800"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(id: &str, tyyppi: &str) -> Video {
        Video { youtube_id: id.into(), name: format!("{tyyppi} {id}"), tyyppi: tyyppi.into() }
    }

    #[test]
    fn kirjaston_lajit() {
        assert_eq!(kirjaston_laji(Some("BehindTheScenes")), Some("kulissit"));
        assert_eq!(kirjaston_laji(Some("Unknown")), Some("muu"));
        assert_eq!(kirjaston_laji(None), Some("muu"));
        assert_eq!(kirjaston_laji(Some("Sample")), None);
        assert_eq!(kirjaston_laji(Some("ThemeSong")), None);
    }

    #[test]
    fn youtube_jarjestys_ja_paatraileri_pois() {
        let v = vec![
            video("aaaaaaaaaaa", "Trailer"),
            video("bbbbbbbbbbb", "Clip"),
            video("ccccccccccc", "Behind the Scenes"),
            video("ddddddddddd", "Trailer"),
            video("eeeeeeeeeee", "Featurette"),
            video("fffffffffff", "Recap"),
            video("ggggggggggg", "Clip"),
        ];
        let l = youtube_lista(&v, Some("aaaaaaaaaaa"));
        let ids: Vec<&str> = l.iter().map(|x| x["youtubeId"].as_str().unwrap()).collect();
        assert_eq!(ids, ["ccccccccccc", "eeeeeeeeeee", "bbbbbbbbbbb", "ggggggggggg", "ddddddddddd"]);
        assert_eq!(l[0]["laji"], "kulissit");
        assert_eq!(l[0]["kuva"], "/api/lisamateriaalit/kuva/ccccccccccc");
        assert_eq!(l[4]["laji"], "traileri");
    }

    #[test]
    fn youtube_enintaan() {
        let v: Vec<Video> = (0..40).map(|i| video(&format!("{i:0>11}"), "Clip")).collect();
        assert_eq!(youtube_lista(&v, None).len(), YOUTUBE_MAX);
    }
}
