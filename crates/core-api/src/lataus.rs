//! Lataa tiedostona (beta.50, päätös 8.11.2026): elokuvan, jakson tai kappaleen alkuperäinen tiedosto
//! selaimen latauksena, esimerkiksi iPhonen Tiedostot-sovellukseen ja sieltä VLC:lle lentokonekatselua varten.
//!
//! - `GET /api/items/{id}/lataus?lahde=` palauttaa `{ url, fileName, bytes, container }`. `url` on tavallinen
//!   allekirjoitettu striimiosoite (8 h) suoraan alkuperäiseen tiedostoon (`static=true`, ei muunnosta), jonka
//!   lopussa on `lataus=<tiedostonimi>`. Striimiproxy poistaa parametrin ennen Jellyfiniä ja asettaa vastaukseen
//!   `Content-Disposition: attachment`, jolloin selain tallentaa tiedoston sen sijaan että soittaisi sen.
//! - Oikeus: aikuisprofiili selaimessa (ei lapsiprofiili, ei televisio eikä laite). Kohteen näkyvyys tarkistetaan
//!   profiilin omalla Jellyfin-tunnisteella (sama kuin kohteen sivulla), joten ikärajat ja piilotetut kirjastot
//!   pätevät kuten toistossa.
//! - Tiedoston polkua ei palauteta. Tekstityksiä ei paketoida mukaan.

use axum::{
    Json,
    extract::{Path, Query, State},
};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    auth::session::Viewer,
    error::{AppError, AppResult},
    media::{call, check_id, uid},
    playback::{normalize_id, sign_stream},
    state::AppState,
};

#[derive(Debug, Deserialize)]
pub struct Kysely {
    /// Versio (Jellyfinin `mediaSourceId`); ilman sitä kohteen ensimmäinen versio.
    lahde: Option<String>,
}

/// RFC 5987 -koodauksen sallitut merkit (`attr-char`) ovat kirjaimet, numerot ja `!#$&+-.^_`|~`.
const ATTR: &AsciiSet = &NON_ALPHANUMERIC.remove(b'!').remove(b'#').remove(b'$').remove(b'&').remove(b'+').remove(b'-').remove(b'.').remove(b'^').remove(b'_').remove(b'`').remove(b'|').remove(b'~');

/// Tiedostonimen kielletyt merkit pois, välilyönnit siistitään, pituus enintään 150 merkkiä.
pub fn puhdista(nimi: &str) -> String {
    let s: String = nimi
        .chars()
        .map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { ' ' } else { c })
        .collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s: String = s.chars().take(150).collect();
    s.trim_matches(|c: char| c == '.' || c.is_whitespace()).to_string()
}

/// `Content-Disposition`-arvo: ASCII-varanimi ja UTF-8-nimi (RFC 6266).
pub fn otsake(nimi: &str) -> String {
    let nimi = puhdista(nimi);
    let nimi = if nimi.is_empty() { "media".to_string() } else { nimi };
    let ascii: String = nimi.chars().map(|c| if c.is_ascii() && c != '%' { c } else { '_' }).collect();
    format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{}", utf8_percent_encode(&nimi, ATTR))
}

/// Erottaa osoitteen kyselystä `lataus`-parametrin: (kysely ilman sitä, tiedostonimi).
pub fn erota_lataus(query: &str) -> (String, Option<String>) {
    let mut nimi = None;
    let mut ulos = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
        if k.eq_ignore_ascii_case("lataus") {
            nimi = Some(v.into_owned());
        } else {
            ulos.append_pair(&k, &v);
        }
    }
    (ulos.finish(), nimi)
}

fn paate(src: &Value) -> Option<String> {
    let ok = |e: &str| !e.is_empty() && e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric());
    let polusta = src["Path"].as_str().and_then(|p| p.rsplit_once('.')).map(|(_, e)| e.to_ascii_lowercase()).filter(|e| ok(e));
    polusta.or_else(|| {
        let c = src["Container"].as_str()?.split(',').next()?.to_ascii_lowercase();
        let c = if c == "matroska" { "mkv".to_string() } else { c };
        ok(&c).then_some(c)
    })
}

fn nimi(it: &Value) -> String {
    let n = it["Name"].as_str().unwrap_or("media");
    match it["Type"].as_str() {
        Some("Episode") => {
            let sarja = it["SeriesName"].as_str().unwrap_or("");
            match (it["ParentIndexNumber"].as_i64(), it["IndexNumber"].as_i64()) {
                (Some(k), Some(j)) => format!("{sarja} - S{k:02}E{j:02} - {n}"),
                _ => format!("{sarja} - {n}"),
            }
        }
        Some("Audio") => match it["Artists"].as_array().and_then(|a| a.first()).and_then(Value::as_str) {
            Some(a) => format!("{a} - {n}"),
            None => n.to_string(),
        },
        _ => match it["ProductionYear"].as_i64() {
            Some(y) => format!("{n} ({y})"),
            None => n.to_string(),
        },
    }
}

pub async fn hae(State(state): State<AppState>, v: Viewer, Path(id): Path<String>, Query(q): Query<Kysely>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    if v.profile.kind == "child" || v.etatoisto.is_some() || v.auth.session.kind != "selain" {
        return Err(AppError::Forbidden("lataus ei ole sallittu tälle profiilille"));
    }
    let it = call(&state, &v, Method::GET, &format!("/Items/{id}"), &[uid(&v), ("fields", "MediaSources".into())], None).await?;
    let kind_path = match it["Type"].as_str() {
        Some("Movie" | "Episode" | "Video" | "MusicVideo") => "videos",
        Some("Audio") => "audio",
        _ => return Err(AppError::BadRequest("kohteella ei ole ladattavaa tiedostoa".into())),
    };
    let lahteet = it["MediaSources"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let src = match q.lahde.as_deref() {
        Some(l) => {
            check_id(l)?;
            lahteet.iter().find(|s| s["Id"].as_str().is_some_and(|i| normalize_id(i) == normalize_id(l)))
        }
        None => lahteet.first(),
    }
    .ok_or(AppError::NotFound)?;
    if src["Protocol"].as_str().is_some_and(|p| p != "File") {
        return Err(AppError::BadRequest("kohteella ei ole ladattavaa tiedostoa".into()));
    }
    let src_id = src["Id"].as_str().unwrap_or(&id).to_string();
    let tiedosto = match paate(src) {
        Some(e) => format!("{}.{e}", puhdista(&nimi(&it))),
        None => puhdista(&nimi(&it)),
    };
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    query.append_pair("static", "true").append_pair("mediaSourceId", &src_id);
    if let Some(tag) = src["ETag"].as_str() {
        query.append_pair("Tag", tag);
    }
    query.append_pair("lataus", &tiedosto);
    let rest = format!("{kind_path}/{}/stream?{}", normalize_id(&id), query.finish());
    tracing::info!(profiili = %v.profile.id, kohde = %normalize_id(&id), "lataus: tiedostolataus aloitettu");
    Ok(Json(json!({
        "url": sign_stream(&state, &v, &id, &rest),
        "fileName": tiedosto,
        "bytes": src.get("Size"),
        "container": src.get("Container"),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nimi_puhdistetaan() {
        assert_eq!(puhdista("Mitä? Kuka: \"Minä\" / sinä."), "Mitä Kuka Minä sinä");
        assert_eq!(puhdista("  ..  "), "");
        assert_eq!(puhdista(&"a".repeat(300)).chars().count(), 150);
    }

    #[test]
    fn otsake_on_ascii_ja_utf8() {
        let o = otsake("Ääniä (2019).mkv");
        assert_eq!(o, "attachment; filename=\"__ni_ (2019).mkv\"; filename*=UTF-8''%C3%84%C3%A4ni%C3%A4%20%282019%29.mkv".replace("__ni_", "__ni_"));
    }

    #[test]
    fn lataus_erotetaan_kyselysta() {
        let (k, n) = erota_lataus("static=true&mediaSourceId=abc&lataus=Elokuva%20%282019%29.mkv&Tag=x");
        assert_eq!(n.as_deref(), Some("Elokuva (2019).mkv"));
        assert_eq!(k, "static=true&mediaSourceId=abc&Tag=x");
        assert_eq!(erota_lataus("static=true"), ("static=true".to_string(), None));
    }

    #[test]
    fn paate_polusta_tai_sailiosta() {
        assert_eq!(paate(&json!({ "Path": "/media/Elokuvat/A.B.2019.MKV", "Container": "matroska,webm" })).as_deref(), Some("mkv"));
        assert_eq!(paate(&json!({ "Container": "matroska,webm" })).as_deref(), Some("mkv"));
        assert_eq!(paate(&json!({ "Container": "mov,mp4,m4a" })).as_deref(), Some("mov"));
        assert_eq!(paate(&json!({})), None);
    }

    #[test]
    fn jakson_ja_elokuvan_nimi() {
        assert_eq!(nimi(&json!({ "Type": "Episode", "SeriesName": "Sarja", "ParentIndexNumber": 1, "IndexNumber": 2, "Name": "Jakso" })), "Sarja - S01E02 - Jakso");
        assert_eq!(nimi(&json!({ "Type": "Movie", "Name": "Elokuva", "ProductionYear": 2019 })), "Elokuva (2019)");
        assert_eq!(nimi(&json!({ "Type": "Audio", "Name": "Laulu", "Artists": ["Bändi"] })), "Bändi - Laulu");
    }
}
