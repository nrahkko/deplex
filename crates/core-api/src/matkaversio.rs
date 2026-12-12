//! Matkaversiot ytimessä (Deplex 0.28.0, Median 1.14.0:sta): offline-katseluun sopiva MP4 (H.264/HEVC +
//! AAC-stereo) ja tekstitykset WebVTT:nä (iPhone, Sailfish, työpöytä; lento, mökki).
//!
//! - `POST /api/items/{id}/matka` pyytää version (jono), `GET` kertoo tilan. Aikuisprofiili selaimessa tai
//!   puhelinsovelluksessa (Android, Sailfish); ei lapsiprofiili, televisio eikä etätoisto. Kohteen näkyvyys
//!   tarkistetaan profiilin omalla Jellyfin-tunnisteella.
//! - Versio yksilöidään kohteella, lähteellä ja ääniraidalla (`avain`). Valmis versio jaetaan kaikille, joille
//!   kohde näkyy: `GET /api/matka/{avain}/video` (Range-tuki) ja `/teksti/{n}`.
//! - Ydin kirjoittaa pyynnön matkakansion jonoon; deplex-matka-kontti (crates/matka) tekee kuvan ja äänen. Ydin
//!   hakee tekstitykset Jellyfiniltä valmiina WebVTT:nä, kun video on valmis.
//! - Siivous: yli `DEPLEX_MATKA_PAIVAT` (60) päivää käyttämättömät pois, ja koko pidetään alle
//!   `DEPLEX_MATKA_RAJA_GT` (200 Gt) poistamalla pisimpään käyttämättömät.
//! - Tekstitysten järjestys (enintään 8): profiilin tekstityskieli, ääniraidan kielet, englanti, muut.
//! - 0.29.0: `GET /api/matka/{avain}/linkit` antaa allekirjoitetut osoitteet (`?lupa=`, 24 h), joilla
//!   työpöytäsovellus lataa tiedostot omaan kansioonsa ilman selaimen evästettä (kuten mpv:n toisto-osoitteet).

use std::{
    collections::HashMap,
    path::{Path as FsPath, PathBuf},
    time::Duration,
};

use axum::{
    Json,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, HeaderValue, header},
    response::Response,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tower::ServiceExt;

use deplex_matka::{Pyynto, Tulos};

use crate::{
    auth::session::{AdminAuth, Viewer},
    error::{AppError, AppResult},
    media::{call, check_id, uid},
    playback::normalize_id,
    state::AppState,
};

const TEKSTIT_MAX: usize = 8;
const SIIVOUS: Duration = Duration::from_secs(600);
/// Allekirjoitetun latauslinkin voimassaolo (työpöytäsovellus; keskeytynyt lataus jatkuu samalla linkillä).
const LUPA_S: i64 = 24 * 3600;

pub fn kaytossa(state: &AppState) -> bool {
    state.cfg.matka.is_some()
}

fn kansio(state: &AppState) -> AppResult<PathBuf> {
    state.cfg.matka.clone().ok_or(AppError::NotFound)
}

pub fn avain(item: &str, lahde: &str, aani: Option<u32>) -> String {
    let h = Sha256::digest(format!("matka-v1|{}|{}|{}", normalize_id(item), normalize_id(lahde), aani.map(|a| a.to_string()).unwrap_or_default()));
    h.iter().take(12).map(|b| format!("{b:02x}")).collect()
}

fn kelvollinen_avain(s: &str) -> bool {
    s.len() == 24 && s.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

#[derive(Debug, Clone, PartialEq)]
pub struct TekstiLahde {
    pub indeksi: u32,
    pub kieli: Option<String>,
    pub nimi: String,
    pub pakotettu: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Suunnitelma {
    pub lahde_id: String,
    pub polku: String,
    pub kuva: u32,
    pub aani: Option<u32>,
    pub tapa: &'static str,
    pub hevc: bool,
    pub pienenna: bool,
    pub lomitettu: bool,
    pub kesto: f64,
    pub tekstit: Vec<TekstiLahde>,
    pub arvio: Option<i64>,
}

/// Profiilin kielet matkaversiota varten: ääniraidan kielet (Asetukset → Mediasoitin) ja tekstitysten järjestys.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Kielet {
    pub aani: Vec<String>,
    pub teksti: Vec<String>,
}

impl Kielet {
    pub fn profiilista(s: &crate::asetukset::Soitin) -> Kielet {
        let aani = s.aanikielet();
        let mut teksti: Vec<String> = Vec::new();
        let tk = s.subtitle_lang.trim();
        if !tk.is_empty() && !matches!(tk, "none" | "off" | "orig") {
            teksti.push(tk.to_string());
        }
        for k in aani.iter().map(String::as_str).chain(["eng"]) {
            if !teksti.iter().any(|t| crate::playback::sama_kieli(t, k)) {
                teksti.push(k.to_string());
            }
        }
        Kielet { aani, teksti }
    }
}

fn kielen_paino(k: Option<&str>, jarjestys: &[String]) -> usize {
    k.and_then(|k| jarjestys.iter().position(|x| crate::playback::sama_kieli(x, k))).unwrap_or(jarjestys.len())
}

/// Valitsee lähteen, raidat ja tavan Jellyfinin kohteesta (`fields=MediaSources`). Ääniraita valitaan profiilin
/// kielijärjestyksellä kuten toistossa (tavallinen raita ennen kuvailutulkkausta), muuten tiedoston oletus.
pub fn suunnittele(it: &Value, lahde: Option<&str>, aani: Option<u32>, kielet: &Kielet) -> Result<Suunnitelma, &'static str> {
    if !matches!(it["Type"].as_str(), Some("Movie" | "Episode" | "Video" | "MusicVideo")) {
        return Err("kohteella ei ole videotiedostoa");
    }
    let lahteet = it["MediaSources"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let src = match lahde {
        Some(l) => lahteet.iter().find(|s| s["Id"].as_str().is_some_and(|i| normalize_id(i) == normalize_id(l))),
        None => lahteet.first(),
    }
    .ok_or("versiota ei löydy")?;
    if src["Protocol"].as_str().is_some_and(|p| p != "File") {
        return Err("kohteella ei ole tiedostoa");
    }
    let polku = src["Path"].as_str().filter(|p| p.starts_with('/')).ok_or("tiedoston polku puuttuu")?.to_string();
    let virrat = src["MediaStreams"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let upotettu = |s: &&Value| !s["IsExternal"].as_bool().unwrap_or(false);
    let v = virrat.iter().filter(upotettu).find(|s| s["Type"] == "Video").ok_or("kohteessa ei ole kuvaa")?;
    let kuva = v["Index"].as_u64().ok_or("kuvaraidan indeksi puuttuu")? as u32;
    let koodekki = v["Codec"].as_str().unwrap_or("").to_ascii_lowercase();
    let korkeus = v["Height"].as_u64().unwrap_or(0);
    let syvyys = v["BitDepth"].as_u64().unwrap_or(8);
    let pikseli = v["PixelFormat"].as_str().unwrap_or("");
    let kymmenen = syvyys > 8 || pikseli.contains("10");
    let iso = korkeus > 1600;
    let (tapa, hevc) = match koodekki.as_str() {
        "h264" if !kymmenen && !iso => ("kopio", false),
        "hevc" | "h265" if !iso => ("kopio", true),
        _ => ("muunnos", false),
    };
    let aanet: Vec<&Value> = virrat.iter().filter(upotettu).filter(|s| s["Type"] == "Audio").collect();
    let idx = |s: &Value| s["Index"].as_u64().map(|n| n as u32);
    let aani = match aani {
        Some(a) => Some(aanet.iter().filter_map(|s| idx(s)).find(|n| *n == a).ok_or("ääniraitaa ei löydy")?),
        None => {
            let tiedoston = aanet.iter().find(|s| s["IsDefault"].as_bool() == Some(true)).or(aanet.first()).and_then(|s| s["Index"].as_i64());
            let profiilin = crate::playback::valitse_raita(&aanet, &kielet.aani, tiedoston).and_then(|n| u32::try_from(n).ok());
            let oletus = src["DefaultAudioStreamIndex"].as_i64().and_then(|n| u32::try_from(n).ok());
            profiilin
                .filter(|o| aanet.iter().any(|s| idx(s) == Some(*o)))
                .or(oletus.filter(|o| aanet.iter().any(|s| idx(s) == Some(*o))))
                .or_else(|| aanet.iter().find(|s| s["IsDefault"].as_bool() == Some(true)).and_then(|s| idx(s)))
                .or_else(|| aanet.first().and_then(|s| idx(s)))
        }
    };
    let mut tekstit: Vec<TekstiLahde> = virrat
        .iter()
        .filter(|s| s["Type"] == "Subtitle" && s["IsTextSubtitleStream"].as_bool() == Some(true))
        .filter(|s| !s["Codec"].as_str().is_some_and(|c| c.eq_ignore_ascii_case("microdvd")))
        .filter_map(|s| {
            Some(TekstiLahde {
                indeksi: idx(s)?,
                kieli: s["Language"].as_str().filter(|k| !k.is_empty()).map(str::to_ascii_lowercase),
                nimi: s["DisplayTitle"].as_str().or(s["Title"].as_str()).unwrap_or("Subtitles").chars().take(80).collect(),
                pakotettu: s["IsForced"].as_bool().unwrap_or(false),
            })
        })
        .collect();
    tekstit.sort_by_key(|t| (kielen_paino(t.kieli.as_deref(), &kielet.teksti), t.pakotettu, t.indeksi));
    tekstit.truncate(TEKSTIT_MAX);
    let kesto = it["RunTimeTicks"].as_i64().or(src["RunTimeTicks"].as_i64()).map(|t| t as f64 / 1e7).unwrap_or(0.0);
    Ok(Suunnitelma {
        lahde_id: normalize_id(src["Id"].as_str().unwrap_or("")),
        polku,
        kuva,
        aani,
        tapa,
        hevc,
        pienenna: tapa == "muunnos" && korkeus > 1100,
        lomitettu: tapa == "muunnos" && v["IsInterlaced"].as_bool().unwrap_or(false),
        kesto,
        tekstit,
        arvio: src["Size"].as_i64(),
    })
}

fn nimi(it: &Value) -> String {
    let n = it["Name"].as_str().unwrap_or("Untitled");
    match (it["Type"].as_str(), it["SeriesName"].as_str(), it["ParentIndexNumber"].as_i64(), it["IndexNumber"].as_i64()) {
        (Some("Episode"), Some(s), Some(k), Some(j)) => format!("{s} S{k:02}E{j:02} {n}"),
        (Some("Episode"), Some(s), _, _) => format!("{s}: {n}"),
        _ => match it["ProductionYear"].as_i64() {
            Some(y) => format!("{n} ({y})"),
            None => n.to_string(),
        },
    }
    .chars()
    .take(200)
    .collect()
}

/// Puhelinsovellukset (Android, Sailfish) tunnistetaan sovellustunnisteesta; televisiot ja muut laitteet eivät käy.
fn puhelinsovellus(headers: &HeaderMap) -> bool {
    headers.get(header::USER_AGENT).and_then(|h| h.to_str().ok()).is_some_and(|ua| ua.starts_with("MediaMobiili/") || ua.starts_with("DeplexSailfish/"))
}

/// Aikuisprofiili selaimessa (myös työpöytäsovellus) tai puhelinsovelluksessa. Ei lapsiprofiili, televisio eikä
/// etätoisto.
fn oikeus(v: &Viewer, headers: &HeaderMap) -> AppResult<()> {
    let istunto_ok = v.auth.session.kind == "selain" || (v.auth.session.kind == "laite" && puhelinsovellus(headers));
    if v.profile.kind == "child" || v.etatoisto.is_some() || !istunto_ok {
        return Err(AppError::Forbidden("matkaversio ei ole sallittu tälle profiilille"));
    }
    Ok(())
}

async fn hae_kohde(state: &AppState, v: &Viewer, id: &str) -> AppResult<Value> {
    call(state, v, Method::GET, &format!("/Items/{id}"), &[uid(v), ("fields", "MediaSources,ParentId".into())], None).await
}

fn lue_edistys(k: &FsPath, avain: &str) -> Option<f64> {
    let b = std::fs::read(k.join("tila").join(format!("{avain}.json"))).ok()?;
    serde_json::from_slice::<Value>(&b).ok()?["edistys"].as_f64()
}

fn aika(r: &sqlx::postgres::PgRow, s: &str) -> Value {
    r.try_get::<Option<OffsetDateTime>, _>(s).ok().flatten().and_then(|t| t.format(&Rfc3339).ok()).map(Value::from).unwrap_or(Value::Null)
}

async fn tila_json(state: &AppState, r: &sqlx::postgres::PgRow) -> Value {
    let k = state.cfg.matka.clone().unwrap_or_default();
    let avain: String = r.get("avain");
    let mut tila: String = r.get("tila");
    let edistys = if tila == "jonossa" { lue_edistys(&k, &avain) } else { None };
    if edistys.is_some() {
        tila = "tekeilla".into();
    }
    let jonossa_ennen: i64 = if tila == "jonossa" {
        sqlx::query_scalar("select count(*) from matka where tila = 'jonossa' and luotu < $1")
            .bind(r.get::<OffsetDateTime, _>("luotu"))
            .fetch_one(&state.db)
            .await
            .unwrap_or(0)
    } else {
        0
    };
    let tekstit: Value = r.try_get("tekstit").unwrap_or(json!([]));
    let tekstit: Vec<Value> = tekstit
        .as_array()
        .map(|a| {
            a.iter()
                .map(|t| {
                    let n = t["n"].as_u64().unwrap_or(0);
                    json!({ "n": n, "kieli": t["kieli"], "nimi": t["nimi"], "pakotettu": t["pakotettu"], "osoite": format!("/api/matka/{avain}/teksti/{n}") })
                })
                .collect()
        })
        .unwrap_or_default();
    let valmis = tila == "valmis";
    json!({
        "avain": avain,
        "itemId": r.get::<String, _>("item_id"),
        "lahdeId": r.get::<String, _>("lahde_id"),
        "aani": r.get::<Option<i32>, _>("aani"),
        "tila": tila,
        "nimi": r.get::<String, _>("nimi"),
        "tapa": r.get::<String, _>("tapa"),
        "edistys": edistys.unwrap_or(if valmis { 1.0 } else { 0.0 }),
        "jonossaEnnen": jonossa_ennen,
        "koko": r.get::<Option<i64>, _>("koko"),
        "arvio": r.get::<Option<i64>, _>("arvio"),
        "kesto": r.get::<Option<i32>, _>("kesto_s"),
        "syy": r.get::<Option<String>, _>("syy"),
        "video": if valmis { Value::from(format!("/api/matka/{avain}/video")) } else { Value::Null },
        "tekstit": if valmis { Value::from(tekstit) } else { json!([]) },
        "luotu": aika(r, "luotu"),
        "valmis": aika(r, "valmis_at"),
    })
}

async fn rivi(state: &AppState, avain: &str) -> AppResult<Option<sqlx::postgres::PgRow>> {
    Ok(sqlx::query("select * from matka where avain = $1").bind(avain).fetch_optional(&state.db).await?)
}

#[derive(Deserialize, Default)]
pub struct Valinta {
    lahde: Option<String>,
    aani: Option<u32>,
}

async fn valmistele(state: &AppState, v: &Viewer, headers: &HeaderMap, id: &str, q: &Valinta) -> AppResult<(Value, Suunnitelma, String)> {
    oikeus(v, headers)?;
    check_id(id)?;
    if let Some(l) = &q.lahde {
        check_id(l)?;
    }
    let it = hae_kohde(state, v, id).await?;
    let kielet = Kielet::profiilista(&crate::asetukset::lue(&state.db, v.profile.id).await);
    let s = suunnittele(&it, q.lahde.as_deref(), q.aani, &kielet).map_err(|e| AppError::BadRequest(e.into()))?;
    let a = avain(id, &s.lahde_id, s.aani);
    Ok((it, s, a))
}

/// `GET /api/items/{id}/matka?lahde=&aani=`: matkaversion tila ("ei", "jonossa", "tekeilla", "valmis", "virhe").
pub async fn tila(State(state): State<AppState>, v: Viewer, headers: HeaderMap, Path(id): Path<String>, Query(q): Query<Valinta>) -> AppResult<Json<Value>> {
    kansio(&state)?;
    let (_, s, a) = valmistele(&state, &v, &headers, &id, &q).await?;
    match rivi(&state, &a).await? {
        Some(r) => Ok(Json(tila_json(&state, &r).await)),
        None => Ok(Json(json!({ "avain": a, "tila": "ei", "tapa": s.tapa, "arvio": s.arvio, "tekstit": [] }))),
    }
}

fn kirjoita_pyynto(k: &FsPath, p: &Pyynto) -> std::io::Result<()> {
    let tiedosto = k.join("jono").join(format!("{}.json", p.id));
    std::fs::create_dir_all(k.join("jono"))?;
    let _ = std::fs::remove_file(k.join("peru").join(&p.id));
    let tmp = tiedosto.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(p).unwrap_or_default())?;
    std::fs::rename(&tmp, &tiedosto)
}

/// `POST /api/items/{id}/matka` (runko `{lahde?, aani?}`): pyytää matkaversion. Valmis tai jonossa oleva palautetaan
/// sellaisenaan; epäonnistunut yritetään uudelleen.
pub async fn pyyda(State(state): State<AppState>, v: Viewer, headers: HeaderMap, Path(id): Path<String>, body: Option<Json<Value>>) -> AppResult<Json<Value>> {
    let k = kansio(&state)?;
    let b = body.map(|Json(b)| b).unwrap_or(Value::Null);
    let q = Valinta { lahde: b["lahde"].as_str().map(String::from), aani: b["aani"].as_u64().and_then(|n| u32::try_from(n).ok()) };
    let (it, s, a) = valmistele(&state, &v, &headers, &id, &q).await?;
    if let Some(r) = rivi(&state, &a).await? {
        let tila: String = r.get("tila");
        let tiedosto_ok = tila != "valmis" || k.join("valmis").join(format!("{a}.mp4")).exists();
        if tila != "virhe" && tiedosto_ok {
            return Ok(Json(tila_json(&state, &r).await));
        }
        sqlx::query("delete from matka where avain = $1").bind(&a).execute(&state.db).await?;
    }
    let tekstit: Vec<Value> = s.tekstit.iter().map(|t| json!({ "indeksi": t.indeksi, "kieli": t.kieli, "nimi": t.nimi, "pakotettu": t.pakotettu })).collect();
    sqlx::query(
        "insert into matka (avain, item_id, lahde_id, aani, nimi, tapa, arvio, kesto_s, tekstit_lahde, pyytaja) \
         values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) on conflict (avain) do nothing",
    )
    .bind(&a)
    .bind(normalize_id(&id))
    .bind(&s.lahde_id)
    .bind(s.aani.map(|n| n as i32))
    .bind(nimi(&it))
    .bind(s.tapa)
    .bind(s.arvio)
    .bind(s.kesto.round() as i32)
    .bind(Value::from(tekstit))
    .bind(v.profile.id)
    .execute(&state.db)
    .await?;
    let p = Pyynto { id: a.clone(), tulo: s.polku.clone(), kuva: s.kuva, aani: s.aani, tapa: s.tapa.into(), hevc: s.hevc, pienenna: s.pienenna, lomitettu: s.lomitettu, kesto: s.kesto };
    let kk = k.clone();
    let kirjoitus = tokio::task::spawn_blocking(move || kirjoita_pyynto(&kk, &p)).await;
    if !matches!(kirjoitus, Ok(Ok(()))) {
        let _ = sqlx::query("delete from matka where avain = $1").bind(&a).execute(&state.db).await;
        return Err(AppError::Upstream("matkaversion pyyntöä ei voitu kirjoittaa".into()));
    }
    tracing::info!(profiili = %v.profile.id, kohde = %normalize_id(&id), avain = %a, tapa = s.tapa, "matkaversio jonoon");
    let r = rivi(&state, &a).await?.ok_or(AppError::NotFound)?;
    Ok(Json(tila_json(&state, &r).await))
}

/// Tiedostopyynnön oikeus: aikuisprofiili, valmis versio ja kohde näkyy profiilille.
async fn tiedoston_oikeus(state: &AppState, v: &Viewer, headers: &HeaderMap, a: &str) -> AppResult<PathBuf> {
    oikeus(v, headers)?;
    let k = kansio(state)?;
    if !kelvollinen_avain(a) {
        return Err(AppError::NotFound);
    }
    let r = rivi(state, a).await?.ok_or(AppError::NotFound)?;
    if r.get::<String, _>("tila") != "valmis" {
        return Err(AppError::NotFound);
    }
    let item: String = r.get("item_id");
    hae_kohde(state, v, &item).await.map_err(|_| AppError::NotFound)?;
    let _ = sqlx::query("update matka set kaytetty_at = now() where avain = $1").bind(a).execute(&state.db).await;
    Ok(k.join("valmis"))
}

async fn tarjoa(polku: PathBuf, tyyppi: &'static str, req: Request) -> AppResult<Response> {
    if !polku.exists() {
        return Err(AppError::NotFound);
    }
    let res = tower_http::services::ServeFile::new(&polku).oneshot(req).await.map_err(|_| AppError::NotFound)?;
    let mut res = res.map(axum::body::Body::new);
    res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static(tyyppi));
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    Ok(res)
}

/// Allekirjoitettu latauslupa: `matka1.<avain>.<vanhenee>.<profiili>.<mac>`.
fn lupa(state: &AppState, avain: &str, profiili: uuid::Uuid, vanhenee: i64) -> String {
    use base64::Engine;
    let sisalto = format!("matka1.{avain}.{vanhenee}.{profiili}");
    let mac = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(state.keys.sign_stream(sisalto.as_bytes()));
    format!("{sisalto}.{mac}")
}

/// Tarkistaa luvan: oikea avain, voimassa ja aito. Palauttaa profiilin.
fn tarkista_lupa(state: &AppState, avain: &str, lupa: &str) -> Option<uuid::Uuid> {
    use base64::Engine;
    let (sisalto, mac) = lupa.rsplit_once('.')?;
    let mac = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(mac).ok()?;
    if !state.keys.verify_stream(sisalto.as_bytes(), &mac) {
        return None;
    }
    let mut osat = sisalto.split('.');
    if osat.next()? != "matka1" || osat.next()? != avain {
        return None;
    }
    let vanhenee: i64 = osat.next()?.parse().ok()?;
    let profiili: uuid::Uuid = osat.next()?.parse().ok()?;
    if osat.next().is_some() || vanhenee < OffsetDateTime::now_utc().unix_timestamp() {
        return None;
    }
    Some(profiili)
}

#[derive(Deserialize, Default)]
pub struct Lupa {
    lupa: Option<String>,
}

/// Tiedoston oikeus luvalla tai istunnolla. Luvalla kohteen näkyvyys tarkistettiin linkkejä annettaessa.
async fn tiedosto_luvalla(state: &AppState, v: Result<Viewer, AppError>, q: &Lupa, headers: &HeaderMap, a: &str) -> AppResult<PathBuf> {
    match q.lupa.as_deref() {
        Some(l) => {
            let k = kansio(state)?;
            if !kelvollinen_avain(a) || tarkista_lupa(state, a, l).is_none() {
                return Err(AppError::NotFound);
            }
            let r = rivi(state, a).await?.ok_or(AppError::NotFound)?;
            if r.get::<String, _>("tila") != "valmis" {
                return Err(AppError::NotFound);
            }
            let _ = sqlx::query("update matka set kaytetty_at = now() where avain = $1").bind(a).execute(&state.db).await;
            Ok(k.join("valmis"))
        }
        None => tiedoston_oikeus(state, &v?, headers, a).await,
    }
}

/// `GET /api/matka/{avain}/linkit`: allekirjoitetut latausosoitteet (24 h) videolle ja tekstityksille.
pub async fn linkit(State(state): State<AppState>, v: Viewer, headers: HeaderMap, Path(a): Path<String>) -> AppResult<Json<Value>> {
    tiedoston_oikeus(&state, &v, &headers, &a).await?;
    let r = rivi(&state, &a).await?.ok_or(AppError::NotFound)?;
    let vanhenee = OffsetDateTime::now_utc().unix_timestamp() + LUPA_S;
    let l = lupa(&state, &a, v.profile.id, vanhenee);
    let tekstit: Value = r.try_get("tekstit").unwrap_or(json!([]));
    let tekstit: Vec<Value> = tekstit
        .as_array()
        .map(|t| {
            t.iter()
                .map(|t| {
                    let n = t["n"].as_u64().unwrap_or(0);
                    json!({ "n": n, "kieli": t["kieli"], "nimi": t["nimi"], "osoite": format!("/api/matka/{a}/teksti/{n}?lupa={l}") })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Json(json!({ "video": format!("/api/matka/{a}/video?lupa={l}"), "tekstit": tekstit, "koko": r.get::<Option<i64>, _>("koko"), "vanhenee": vanhenee })))
}

/// `GET /api/matka/{avain}/video`: valmis MP4, Range-tuki (jatkettava lataus). Istunnolla tai luvalla (`?lupa=`).
pub async fn video(State(state): State<AppState>, v: Result<Viewer, AppError>, Query(q): Query<Lupa>, Path(a): Path<String>, req: Request) -> AppResult<Response> {
    let k = tiedosto_luvalla(&state, v, &q, req.headers(), &a).await?;
    tarjoa(k.join(format!("{a}.mp4")), "video/mp4", req).await
}

/// `GET /api/matka/{avain}/teksti/{n}`: tekstitys WebVTT:nä.
pub async fn teksti(State(state): State<AppState>, v: Result<Viewer, AppError>, Query(q): Query<Lupa>, Path((a, n)): Path<(String, u32)>, req: Request) -> AppResult<Response> {
    if n as usize >= TEKSTIT_MAX {
        return Err(AppError::NotFound);
    }
    let k = tiedosto_luvalla(&state, v, &q, req.headers(), &a).await?;
    tarjoa(k.join(format!("{a}.{n}.vtt")), "text/vtt; charset=utf-8", req).await
}

// ------------------------------------------------------------ taustatyö

/// Hakee tekstityksen Jellyfiniltä WebVTT:nä (Jellyfin muuntaa SRT:n, ASS:n ja upotetut).
async fn hae_vtt(state: &AppState, item: &str, lahde: &str, indeksi: u32) -> Option<Vec<u8>> {
    let auth = state.jf.admin_header().await.ok()?;
    let url = format!("{}/Videos/{item}/{lahde}/Subtitles/{indeksi}/0/Stream.vtt", state.jf.base());
    let resp = state.jf.stream_client().get(&url).header("Authorization", auth).timeout(Duration::from_secs(180)).send().await.ok()?;
    if !resp.status().is_success() {
        tracing::info!(kohde = %item, indeksi, tila = resp.status().as_u16(), "matkaversio: tekstitystä ei saatu");
        return None;
    }
    let b = resp.bytes().await.ok()?;
    if b.len() > 5 * 1024 * 1024 || !b.starts_with(b"WEBVTT") && !b.starts_with("\u{feff}WEBVTT".as_bytes()) {
        return None;
    }
    Some(b.to_vec())
}

async fn tee_tekstit(state: &AppState, k: &FsPath, avain: &str, item: &str, lahde: &str, lahteet: &Value) -> (Vec<Value>, i64) {
    let mut out = Vec::new();
    let mut koko = 0i64;
    for t in lahteet.as_array().map(Vec::as_slice).unwrap_or(&[]).iter().take(TEKSTIT_MAX) {
        let Some(ind) = t["indeksi"].as_u64().and_then(|n| u32::try_from(n).ok()) else { continue };
        let Some(vtt) = hae_vtt(state, item, lahde, ind).await else { continue };
        let n = out.len();
        let tiedosto = k.join("valmis").join(format!("{avain}.{n}.vtt"));
        if tokio::fs::write(&tiedosto, &vtt).await.is_ok() {
            koko += vtt.len() as i64;
            out.push(json!({ "n": n, "kieli": t["kieli"], "nimi": t["nimi"], "pakotettu": t["pakotettu"] }));
        }
    }
    (out, koko)
}

/// Lukee deplex-matka-kontin tulokset. Onnistuneelle haetaan tekstitykset ja versio merkitään valmiiksi.
pub async fn lue_tulokset(state: &AppState) -> usize {
    let Some(k) = state.cfg.matka.clone() else { return 0 };
    let kansio = k.join("tulos");
    let tiedostot: Vec<PathBuf> = tokio::task::spawn_blocking(move || {
        std::fs::read_dir(&kansio)
            .map(|l| l.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect())
            .unwrap_or_default()
    })
    .await
    .unwrap_or_default();
    let mut n = 0;
    for f in tiedostot {
        let t = tokio::fs::read(&f).await.ok().and_then(|b| serde_json::from_slice::<Tulos>(&b).ok());
        let _ = tokio::fs::remove_file(&f).await;
        let Some(t) = t.filter(|t| kelvollinen_avain(&t.id)) else { continue };
        let Ok(Some(r)) = sqlx::query("select item_id, lahde_id, tekstit_lahde from matka where avain = $1 and tila = 'jonossa'").bind(&t.id).fetch_optional(&state.db).await else {
            continue;
        };
        if t.ok {
            let (item, lahde): (String, String) = (r.get("item_id"), r.get("lahde_id"));
            let lahteet: Value = r.try_get("tekstit_lahde").unwrap_or(json!([]));
            let (tekstit, tkoko) = tee_tekstit(state, &k, &t.id, &item, &lahde, &lahteet).await;
            let _ = sqlx::query("update matka set tila = 'valmis', koko = $2, kooderi = $3, tekstit = $4, sekunnit = $5, valmis_at = now(), kaytetty_at = now() where avain = $1")
                .bind(&t.id)
                .bind(t.koko as i64 + tkoko)
                .bind(&t.kooderi)
                .bind(Value::from(tekstit.clone()))
                .bind(t.sekunnit as i32)
                .execute(&state.db)
                .await;
            tracing::info!(avain = %t.id, koko = t.koko, tekstityksia = tekstit.len(), kooderi = t.kooderi.as_deref().unwrap_or(""), sekunnit = t.sekunnit, "matkaversio valmis");
        } else if t.virhe.as_deref() == Some("peruttu") {
            let _ = sqlx::query("delete from matka where avain = $1 and tila = 'jonossa'").bind(&t.id).execute(&state.db).await;
        } else {
            let syy: String = t.virhe.as_deref().unwrap_or("tuntematon").chars().take(400).collect();
            let _ = sqlx::query("update matka set tila = 'virhe', syy = $2, valmis_at = now() where avain = $1").bind(&t.id).bind(&syy).execute(&state.db).await;
            tracing::warn!(avain = %t.id, virhe = %syy, "matkaversion teko epäonnistui");
        }
        n += 1;
    }
    n
}

/// Poistaa version tiedostot ja rivin. Kesken oleva työ perutaan (deplex-matka katkaisee ffmpegin).
pub async fn poista(state: &AppState, avain: &str) {
    let Some(k) = state.cfg.matka.clone() else { return };
    let a = avain.to_string();
    let kk = k.clone();
    let _ = tokio::task::spawn_blocking(move || {
        let _ = std::fs::remove_file(kk.join("jono").join(format!("{a}.json")));
        if kk.join("tyo").join(format!("{a}.json")).exists() {
            let _ = std::fs::create_dir_all(kk.join("peru"));
            let _ = std::fs::write(kk.join("peru").join(&a), b"");
        }
        let _ = std::fs::remove_file(kk.join("valmis").join(format!("{a}.mp4")));
        for n in 0..TEKSTIT_MAX {
            let _ = std::fs::remove_file(kk.join("valmis").join(format!("{a}.{n}.vtt")));
        }
    })
    .await;
    let _ = sqlx::query("delete from matka where avain = $1").bind(avain).execute(&state.db).await;
}

/// Vanhat ja liialliset versiot pois, jumiutuneet virheeksi, orvot tiedostot pois.
pub async fn siivoa(state: &AppState) -> usize {
    let Some(k) = state.cfg.matka.clone() else { return 0 };
    let mut poistetut = 0;
    let vanhat: Vec<String> = sqlx::query_scalar("select avain from matka where tila in ('valmis', 'virhe') and kaytetty_at < now() - make_interval(days => $1)")
        .bind(state.cfg.matka_paivat as i32)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
    for a in vanhat {
        poista(state, &a).await;
        poistetut += 1;
    }
    let raja = state.cfg.matka_raja as i64;
    loop {
        let yht: i64 = sqlx::query_scalar("select coalesce(sum(koko), 0)::bigint from matka where tila = 'valmis'").fetch_one(&state.db).await.unwrap_or(0);
        if yht <= raja {
            break;
        }
        let Ok(Some(a)) = sqlx::query_scalar::<_, String>("select avain from matka where tila = 'valmis' order by kaytetty_at limit 1").fetch_optional(&state.db).await else { break };
        tracing::info!(avain = %a, yhteensa = yht, raja, "matkaversiot: kokoraja ylittyi, pisimpään käyttämätön pois");
        poista(state, &a).await;
        poistetut += 1;
    }
    let _ = sqlx::query("update matka set tila = 'virhe', syy = 'aikakatkaisu: versiota ei tehty kahdessa vuorokaudessa', valmis_at = now() where tila = 'jonossa' and luotu < now() - interval '2 days'")
        .execute(&state.db)
        .await;
    let tunnetut: std::collections::HashSet<String> = sqlx::query_scalar("select avain from matka").fetch_all(&state.db).await.unwrap_or_default().into_iter().collect();
    let orvot = tokio::task::spawn_blocking(move || {
        let mut n = 0;
        if let Ok(lista) = std::fs::read_dir(k.join("valmis")) {
            for e in lista.flatten() {
                let nimi = e.file_name().to_string_lossy().into_owned();
                let a = nimi.split('.').next().unwrap_or("");
                let vanha = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|d| d > Duration::from_secs(3600));
                if vanha && !tunnetut.contains(a) {
                    let _ = std::fs::remove_file(e.path());
                    n += 1;
                }
            }
        }
        n
    })
    .await
    .unwrap_or(0);
    if orvot > 0 {
        tracing::info!(tiedostoja = orvot, "matkaversiot: orvot tiedostot pois");
    }
    poistetut
}

pub async fn run(state: AppState) {
    let Some(k) = state.cfg.matka.clone() else { return };
    for d in ["jono", "tila", "tulos", "valmis", "peru"] {
        let _ = tokio::fs::create_dir_all(k.join(d)).await;
    }
    let sek = |n: &str, d: Duration| std::env::var(n).ok().and_then(|v| v.parse::<u64>().ok()).map(Duration::from_secs).unwrap_or(d);
    let vali = sek("DEPLEX_MATKA_VALI_S", Duration::from_secs(5));
    let mut seuraava = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        lue_tulokset(&state).await;
        if tokio::time::Instant::now() >= seuraava {
            let n = siivoa(&state).await;
            if n > 0 {
                tracing::info!(poistettu = n, "matkaversiot: siivous");
            }
            seuraava = tokio::time::Instant::now() + SIIVOUS;
        }
        tokio::time::sleep(vali).await;
    }
}

// ------------------------------------------------------------ ylläpito

fn tyolainen_elossa(k: &FsPath) -> bool {
    std::fs::metadata(k.join("tulos").join(".elossa")).ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|d| d < Duration::from_secs(180))
}

/// `GET /api/admin/matka`: versiot, käyttö, raja ja tekijän tila.
pub async fn admin(State(state): State<AppState>, AdminAuth(auth): AdminAuth) -> AppResult<Json<Value>> {
    let Some(k) = state.cfg.matka.clone() else { return Ok(Json(json!({ "kaytossa": false }))) };
    crate::toiveet::require_owner(&auth)?;
    let rivit = sqlx::query("select * from matka order by luotu desc limit 200").fetch_all(&state.db).await?;
    let mut versiot = Vec::new();
    let mut nimet: HashMap<String, String> = HashMap::new();
    for r in &rivit {
        let mut j = tila_json(&state, r).await;
        j["kaytetty"] = aika(r, "kaytetty_at");
        j["kooderi"] = json!(r.get::<Option<String>, _>("kooderi"));
        j["sekunnit"] = json!(r.get::<Option<i32>, _>("sekunnit"));
        if let Some(p) = r.get::<Option<uuid::Uuid>, _>("pyytaja") {
            let ps = p.to_string();
            if !nimet.contains_key(&ps) {
                let n: Option<String> = sqlx::query_scalar("select name from profile where id = $1").bind(p).fetch_optional(&state.db).await.ok().flatten();
                nimet.insert(ps.clone(), n.unwrap_or_default());
            }
            j["pyytaja"] = json!(nimet.get(&ps));
        }
        versiot.push(j);
    }
    let kaytetty: i64 = sqlx::query_scalar("select coalesce(sum(koko), 0)::bigint from matka where tila = 'valmis'").fetch_one(&state.db).await.unwrap_or(0);
    Ok(Json(json!({
        "kaytossa": true,
        "tekijaElossa": tyolainen_elossa(&k),
        "kaytetty": kaytetty,
        "raja": state.cfg.matka_raja,
        "paivat": state.cfg.matka_paivat,
        "versiot": versiot,
    })))
}

/// `DELETE /api/admin/matka/{avain}`: poistaa version (kesken oleva perutaan).
pub async fn admin_poista(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Path(a): Path<String>) -> AppResult<Json<Value>> {
    kansio(&state)?;
    crate::toiveet::require_owner(&auth)?;
    if !kelvollinen_avain(&a) || rivi(&state, &a).await?.is_none() {
        return Err(AppError::NotFound);
    }
    poista(&state, &a).await;
    tracing::info!(avain = %a, tili = %auth.account.id, "matkaversio poistettu ylläpidosta");
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kohde(video: Value, lisa: Vec<Value>) -> Value {
        let mut virrat = vec![video, json!({ "Index": 1, "Type": "Audio", "Codec": "ac3", "Language": "fin", "IsDefault": true }), json!({ "Index": 2, "Type": "Audio", "Codec": "dts", "Language": "eng" })];
        virrat.extend(lisa);
        json!({
            "Type": "Movie", "Name": "Elokuva", "ProductionYear": 2001, "RunTimeTicks": 60_000_000_000i64,
            "MediaSources": [{ "Id": "aa-bb", "Protocol": "File", "Path": "/media/elokuvat/E/E.mkv", "Size": 123, "DefaultAudioStreamIndex": 2, "MediaStreams": virrat }]
        })
    }

    fn suunnittele_t(it: &Value, lahde: Option<&str>, aani: Option<u32>) -> Result<Suunnitelma, &'static str> {
        suunnittele(it, lahde, aani, &Kielet { aani: vec![], teksti: vec!["fin".into(), "eng".into()] })
    }

    #[test]
    fn profiilin_kielet() {
        let s = suunnittele(&kohde(json!({ "Index": 0, "Type": "Video", "Codec": "h264" }), vec![]), None, None, &Kielet { aani: vec!["eng".into()], teksti: vec![] }).unwrap();
        assert_eq!(s.aani, Some(2), "profiilin äänikieli englanti");
        let s = suunnittele(&kohde(json!({ "Index": 0, "Type": "Video", "Codec": "h264" }), vec![]), None, None, &Kielet { aani: vec!["fi".into()], teksti: vec![] }).unwrap();
        assert_eq!(s.aani, Some(1), "kaksikirjaiminen koodi käy");
        let sub = |i: u32, k: &str| json!({ "Index": i, "Type": "Subtitle", "Codec": "subrip", "Language": k, "IsTextSubtitleStream": true });
        let s = suunnittele(&kohde(json!({ "Index": 0, "Type": "Video", "Codec": "h264" }), vec![sub(3, "fin"), sub(4, "ger"), sub(5, "eng")]), None, None, &Kielet { aani: vec![], teksti: vec!["de".into(), "eng".into()] }).unwrap();
        assert_eq!(s.tekstit.iter().map(|t| t.indeksi).collect::<Vec<_>>(), vec![4, 5, 3], "saksa, englanti, muut");
    }

    #[test]
    fn tapa_koodekin_mukaan() {
        let s = suunnittele_t(&kohde(json!({ "Index": 0, "Type": "Video", "Codec": "h264", "Height": 1080 }), vec![]), None, None).unwrap();
        assert_eq!((s.tapa, s.hevc, s.pienenna, s.kuva), ("kopio", false, false, 0));
        assert_eq!(s.aani, Some(1), "ei profiilin kieltä (orig) → tiedoston oletus, kuten toistossa");
        assert_eq!(s.kesto, 6000.0);
        assert_eq!(s.lahde_id, "aabb");
        let s = suunnittele_t(&kohde(json!({ "Index": 0, "Type": "Video", "Codec": "hevc", "Height": 1080 }), vec![]), None, Some(1)).unwrap();
        assert_eq!((s.tapa, s.hevc, s.aani), ("kopio", true, Some(1)));
        let s = suunnittele_t(&kohde(json!({ "Index": 0, "Type": "Video", "Codec": "hevc", "Height": 2160 }), vec![]), None, None).unwrap();
        assert_eq!((s.tapa, s.pienenna), ("muunnos", true));
        let s = suunnittele_t(&kohde(json!({ "Index": 0, "Type": "Video", "Codec": "h264", "Height": 1080, "BitDepth": 10 }), vec![]), None, None).unwrap();
        assert_eq!((s.tapa, s.pienenna), ("muunnos", false), "10-bittinen H.264 ei soi iPhonessa");
        let s = suunnittele_t(&kohde(json!({ "Index": 0, "Type": "Video", "Codec": "mpeg4", "Height": 480, "IsInterlaced": true }), vec![]), None, None).unwrap();
        assert_eq!((s.tapa, s.lomitettu), ("muunnos", true));
        assert!(suunnittele_t(&kohde(json!({ "Index": 0, "Type": "Video", "Codec": "h264" }), vec![]), None, Some(7)).is_err(), "tuntematon ääniraita");
    }

    #[test]
    fn tekstitykset_kielijarjestyksessa() {
        let sub = |i: u32, c: &str, k: &str, txt: bool| json!({ "Index": i, "Type": "Subtitle", "Codec": c, "Language": k, "DisplayTitle": format!("{k} {c}"), "IsTextSubtitleStream": txt });
        let s = suunnittele_t(
            &kohde(json!({ "Index": 0, "Type": "Video", "Codec": "h264" }), vec![sub(3, "subrip", "eng", true), sub(4, "pgssub", "fin", false), sub(5, "ass", "fin", true), sub(6, "microdvd", "swe", true), sub(7, "subrip", "ger", true)]),
            None,
            None,
        )
        .unwrap();
        let ind: Vec<u32> = s.tekstit.iter().map(|t| t.indeksi).collect();
        assert_eq!(ind, vec![5, 3, 7], "suomi ensin, kuvatekstit ja MicroDVD pois");
    }

    #[test]
    fn avain_on_vakaa() {
        let a = avain("AA-bb", "cc", Some(1));
        assert_eq!(a, avain("aabb", "CC", Some(1)));
        assert_ne!(a, avain("aabb", "cc", Some(2)));
        assert!(kelvollinen_avain(&a));
        assert!(!kelvollinen_avain("../../x"));
    }

    #[test]
    fn jakson_nimi() {
        assert_eq!(nimi(&json!({ "Type": "Episode", "SeriesName": "S", "ParentIndexNumber": 1, "IndexNumber": 2, "Name": "J" })), "S S01E02 J");
        assert_eq!(nimi(&json!({ "Type": "Movie", "Name": "E", "ProductionYear": 1995 })), "E (1995)");
    }
}
