//! Oma alkuteema (beta.48, päätös 7.11.2026; suunnitelma
//! osa 4, P-SKRIPTI A, P-TOISTO A).
//!
//! Ennen elokuvaa tai sarjan ensimmäistä jaksoa soitin toistaa lyhyen tunnuksen ja/tai näyttää ylläpitäjän
//! tiedotekortin. *Ohita* on näkyvissä koko ajan. Ei jatkettaessa kesken jäänyttä eikä automaattisesti alkavan
//! seuraavan jakson eteen (selain ei silloin kysy), eikä musiikissa, suorassa TV:ssä tai trailereissa.
//!
//! - **Lähteet:** valmis Deplex-tunnus (käyttöliittymän staattinen tiedosto `/alkuteema/tunnus.mp4`,
//!   `tools/alkuteema/tee_tunnus.py`), ylläpitäjän lataamat videot (MP4: H.264 + AAC, enintään 30 s ja 50 Mt,
//!   kansio `DEPLEX_ALKUTEEMAT`) ja tiedotekortit (otsikko, teksti, voimassaoloaika, kohde).
//! - **Valinta:** profiilin `profile_player.alkuteema` (`oletus` = ylläpitäjän oletus profiilityypille, `pois`,
//!   `valmis`, `satunnainen`, `video:<uuid>`); ylläpitäjän oletukset aikuisille ja lapsille taulussa `kv`.
//!   Puuttuva tai kohderyhmälle kuulumaton video → Deplex-tunnus.
//! - **Katselukerta:** saman elokuvan (tai saman sarjan jaksojen) alkuteema näytetään profiilille enintään kerran
//!   `DEPLEX_ALKUTEEMA_IKKUNA_S`-ajassa (oletus 3 h). Muisti on ytimen muistissa; uudelleenkäynnistys nollaa sen.
//! - **Ei ulkoisia mainosskriptejä** (P-SKRIPTI C ja D hylätty: CSP, seuranta, GDPR, lapset, XSS).
//! - beta.53 (päätös 9.11.2026, A): myös laitteen istunto (TV-sovellus beta.45+) saa alkuteeman. Vanhemmat
//!   TV-versiot eivät kysy sitä, joten ne toistavat kuten ennen. Kioskin tunnisteella polku on kielletty
//!   (`kioski::sallittu`), joten kioski ei näytä alkuteemaa. Chromecast (cast) ei kysy.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, Request, State},
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use futures_util::StreamExt;
use time::OffsetDateTime;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tower::ServiceExt;
use tower_http::services::ServeFile;
use uuid::Uuid;

use crate::{
    auth::session::{AdminAuth, Auth},
    db::Profile,
    error::{AppError, AppResult},
    media::check_id,
    state::AppState,
    toiveet::require_owner,
};

/// Valmiin Media-tunnuksen osoite (käyttöliittymän staattinen tiedosto) ja kesto.
pub const VALMIS_URL: &str = "/alkuteema/tunnus.mp4";
pub const VALMIS_KESTO: f64 = 5.0;
pub const MAX_KOKO: usize = 50 * 1024 * 1024;
pub const MAX_KESTO_MS: u32 = 30_500;
pub const MIN_KESTO_MS: u32 = 500;
const MAX_VIDEOITA: i64 = 20;
const MAX_KORTTEJA: i64 = 50;
const KV_OLETUS: &str = "alkuteema_oletus";
const KOHTEET: &[&str] = &["kaikki", "aikuiset", "lapset"];

// ------------------------------------------------------------------ valinnat

/// Kelpaako arvo profiilin (`oletus` sallittu) tai ylläpitäjän oletuksen valinnaksi.
pub fn kelpo_valinta(v: &str, salli_oletus: bool) -> bool {
    matches!(v, "pois" | "valmis" | "satunnainen")
        || (salli_oletus && v == "oletus")
        || v.strip_prefix("video:").is_some_and(|u| Uuid::parse_str(u).is_ok())
}

fn lapsi(p: &Profile) -> bool {
    p.kind == "child"
}

/// Kohderyhmät, joiden sisältö sopii profiilille.
fn sallitut(lapsi: bool) -> [&'static str; 2] {
    if lapsi { ["kaikki", "lapset"] } else { ["kaikki", "aikuiset"] }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Oletus {
    pub aikuiset: String,
    pub lapset: String,
}

impl Default for Oletus {
    /// Ennen kuin ylläpitäjä valitsee: ei alkuteemaa kenellekään (käyttöönotto ei muuta katselua).
    fn default() -> Self {
        Self { aikuiset: "pois".into(), lapset: "pois".into() }
    }
}

pub async fn oletus(db: &PgPool) -> Oletus {
    let v: Option<Value> = sqlx::query_scalar("select value from kv where key = $1").bind(KV_OLETUS).fetch_optional(db).await.ok().flatten();
    let d = Oletus::default();
    let lue = |k: &str, d: &str| {
        v.as_ref().and_then(|v| v.get(k)).and_then(Value::as_str).filter(|s| kelpo_valinta(s, false)).unwrap_or(d).to_string()
    };
    Oletus { aikuiset: lue("aikuiset", &d.aikuiset), lapset: lue("lapset", &d.lapset) }
}

/// Asetussivulle: profiilille sallitut omat videot ja ylläpitäjän oletus tälle profiilityypille.
pub async fn valinnat(state: &AppState, p: &Profile) -> (Vec<Value>, String) {
    let o = oletus(&state.db).await;
    let oletus = if lapsi(p) { o.lapset } else { o.aikuiset };
    if state.cfg.alkuteemat.is_none() {
        return (Vec::new(), oletus);
    }
    let rivit = sqlx::query(
        "select id, nimi, kesto_ms from alkuteema where laji = 'video' and aktiivinen and kohde = any($1) order by luotu",
    )
    .bind(sallitut(lapsi(p)).to_vec())
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let videot = rivit
        .iter()
        .map(|r| {
            json!({ "id": r.get::<Uuid, _>("id"), "nimi": r.get::<String, _>("nimi"),
                    "kesto": r.get::<Option<i32>, _>("kesto_ms").unwrap_or(0) as f64 / 1000.0 })
        })
        .collect();
    (videot, oletus)
}

// ------------------------------------------------------------------ katselukerta

/// Milloin profiilille on viimeksi näytetty alkuteema elokuvalle tai sarjalle.
#[derive(Default)]
pub struct Muisti {
    naytetty: Mutex<HashMap<(Uuid, String), Instant>>,
}

impl Muisti {
    /// Tosi, jos samalle katselukerralle on näytetty alkuteema `ikkuna`-ajan sisällä.
    pub fn askettain(&self, profiili: Uuid, avain: &str, ikkuna: Duration) -> bool {
        let m = self.naytetty.lock().expect("alkuteeman muisti");
        m.get(&(profiili, avain.to_string())).is_some_and(|t| t.elapsed() < ikkuna)
    }

    pub fn merkitse(&self, profiili: Uuid, avain: &str, ikkuna: Duration) {
        let mut m = self.naytetty.lock().expect("alkuteeman muisti");
        if m.len() > 2000 {
            m.retain(|_, t| t.elapsed() < ikkuna);
        }
        m.insert((profiili, avain.to_string()), Instant::now());
    }
}

// ------------------------------------------------------------------ MP4-tarkistus

#[derive(Debug, Clone, PartialEq)]
pub struct Mp4 {
    pub kesto_ms: u32,
    pub leveys: u16,
    pub korkeus: u16,
    pub aani: bool,
}

fn be32(b: &[u8], i: usize) -> Option<u32> {
    b.get(i..i + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn be64(b: &[u8], i: usize) -> Option<u64> {
    b.get(i..i + 8).map(|s| u64::from_be_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}

fn be16(b: &[u8], i: usize) -> Option<u16> {
    b.get(i..i + 2).map(|s| u16::from_be_bytes([s[0], s[1]]))
}

/// MP4-laatikko: tyyppi ja sisältö (ilman otsaketta).
type Laatikko<'a> = ([u8; 4], &'a [u8]);

/// Laatikot annetusta tavujonosta.
fn laatikot(b: &[u8]) -> Result<Vec<Laatikko<'_>>, &'static str> {
    let mut v = Vec::new();
    let mut i = 0usize;
    while i + 8 <= b.len() {
        let koko = be32(b, i).ok_or("rikkinäinen MP4")? as u64;
        let tyyppi: [u8; 4] = b[i + 4..i + 8].try_into().map_err(|_| "rikkinäinen MP4")?;
        let (otsake, koko) = match koko {
            0 => (8u64, (b.len() - i) as u64),
            1 => (16u64, be64(b, i + 8).ok_or("rikkinäinen MP4")?),
            k => (8u64, k),
        };
        if koko < otsake || (i as u64).saturating_add(koko) > b.len() as u64 {
            return Err("rikkinäinen MP4 (laatikon koko)");
        }
        v.push((tyyppi, &b[i + otsake as usize..i + koko as usize]));
        i += koko as usize;
        if v.len() > 10_000 {
            return Err("rikkinäinen MP4 (liikaa laatikoita)");
        }
    }
    Ok(v)
}

fn lapsi_laatikko<'a>(b: &'a [u8], t: &[u8; 4]) -> Option<&'a [u8]> {
    laatikot(b).ok()?.into_iter().find(|(x, _)| x == t).map(|(_, s)| s)
}

/// Tarkistaa, että tiedosto on MP4 (ISO BMFF), jossa on H.264-videoraita ja enintään AAC-ääniraitoja, ja palauttaa
/// keston ja kuvakoon. Muita raitoja (tekstitys, aikakoodi) ei hylätä.
pub fn tarkista_mp4(b: &[u8]) -> Result<Mp4, &'static str> {
    let ylin = laatikot(b)?;
    if ylin.first().map(|(t, _)| t) != Some(b"ftyp") {
        return Err("ei MP4-tiedosto (ftyp puuttuu)");
    }
    if !ylin.iter().any(|(t, _)| t == b"mdat") {
        return Err("MP4-tiedostossa ei ole kuvaa eikä ääntä (mdat puuttuu)");
    }
    let moov = ylin.iter().find(|(t, _)| t == b"moov").map(|(_, s)| *s).ok_or("MP4-tiedoston tiedot puuttuvat (moov)")?;
    let mvhd = lapsi_laatikko(moov, b"mvhd").ok_or("MP4-tiedoston kesto puuttuu (mvhd)")?;
    let (aikayksikko, kesto) = match mvhd.first() {
        Some(1) => (be32(mvhd, 20).ok_or("mvhd")? as u64, be64(mvhd, 24).ok_or("mvhd")?),
        Some(0) => (be32(mvhd, 12).ok_or("mvhd")? as u64, be32(mvhd, 16).ok_or("mvhd")? as u64),
        _ => return Err("tuntematon mvhd-versio"),
    };
    if aikayksikko == 0 {
        return Err("MP4-tiedoston aikayksikkö on nolla");
    }
    let kesto_ms = (kesto.saturating_mul(1000) / aikayksikko).min(u32::MAX as u64) as u32;
    let mut video: Option<(u16, u16)> = None;
    let mut aani = false;
    for (t, trak) in laatikot(moov)? {
        if &t != b"trak" {
            continue;
        }
        let Some(mdia) = lapsi_laatikko(trak, b"mdia") else { continue };
        let kasittelija = lapsi_laatikko(mdia, b"hdlr").and_then(|h| h.get(8..12)).unwrap_or(b"????");
        let stsd = lapsi_laatikko(mdia, b"minf")
            .and_then(|m| lapsi_laatikko(m, b"stbl"))
            .and_then(|s| lapsi_laatikko(s, b"stsd"));
        let muoto = stsd.and_then(|s| s.get(12..16)).unwrap_or(b"????");
        match kasittelija {
            b"vide" => {
                if !matches!(muoto, b"avc1" | b"avc3") {
                    return Err("videon pitää olla H.264 (avc1)");
                }
                // VisualSampleEntry: laatikon otsake 8 + 6 + 2 + 2 + 2 + 12 → leveys ja korkeus.
                let e = stsd.and_then(|s| s.get(8..)).unwrap_or(&[]);
                video = Some((be16(e, 32).unwrap_or(0), be16(e, 34).unwrap_or(0)));
            }
            b"soun" => {
                if muoto != b"mp4a" {
                    return Err("äänen pitää olla AAC (mp4a)");
                }
                aani = true;
            }
            _ => {}
        }
    }
    let (leveys, korkeus) = video.ok_or("MP4-tiedostossa ei ole videoraitaa")?;
    if kesto_ms < MIN_KESTO_MS {
        return Err("video on liian lyhyt (alle 0,5 s)");
    }
    if kesto_ms > MAX_KESTO_MS {
        return Err("video on liian pitkä (enintään 30 s)");
    }
    Ok(Mp4 { kesto_ms, leveys, korkeus, aani })
}

/// Tarkistaa levyllä olevan tiedoston lukematta sitä kokonaan muistiin (ydin ajetaan 256 Mt:n rajalla): ylimmän
/// tason laatikoista luetaan vain `ftyp` ja `moov` (enintään 8 Mt), `mdat` todetaan olemassa olevaksi.
pub async fn tarkista_mp4_tiedosto(polku: &std::path::Path) -> Result<Mp4, &'static str> {
    const MOOV_MAX: u64 = 8 * 1024 * 1024;
    let mut f = tokio::fs::File::open(polku).await.map_err(|_| "tiedoston luku")?;
    let pituus = f.metadata().await.map_err(|_| "tiedoston luku")?.len();
    let mut kooste: Vec<u8> = Vec::new();
    let (mut ftyp, mut moov, mut mdat) = (false, false, false);
    let mut i = 0u64;
    let mut kierros = 0;
    while i + 8 <= pituus {
        kierros += 1;
        if kierros > 1000 {
            return Err("rikkinäinen MP4 (liikaa laatikoita)");
        }
        f.seek(std::io::SeekFrom::Start(i)).await.map_err(|_| "tiedoston luku")?;
        let mut h = [0u8; 16];
        let n = f.read(&mut h).await.map_err(|_| "tiedoston luku")?;
        if n < 8 {
            break;
        }
        let koko = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64;
        let tyyppi = [h[4], h[5], h[6], h[7]];
        let koko = match koko {
            0 => pituus - i,
            1 if n >= 16 => u64::from_be_bytes([h[8], h[9], h[10], h[11], h[12], h[13], h[14], h[15]]),
            1 => return Err("rikkinäinen MP4 (laatikon koko)"),
            k => k,
        };
        if koko < 8 || i.saturating_add(koko) > pituus {
            return Err("rikkinäinen MP4 (laatikon koko)");
        }
        if i == 0 && &tyyppi != b"ftyp" {
            return Err("ei MP4-tiedosto (ftyp puuttuu)");
        }
        match &tyyppi {
            b"ftyp" | b"moov" if !(ftyp && &tyyppi == b"ftyp") && !(moov && &tyyppi == b"moov") => {
                if koko > MOOV_MAX {
                    return Err("MP4-tiedoston tiedot ovat liian suuret");
                }
                let mut b = vec![0u8; koko as usize];
                f.seek(std::io::SeekFrom::Start(i)).await.map_err(|_| "tiedoston luku")?;
                f.read_exact(&mut b).await.map_err(|_| "tiedoston luku")?;
                if &tyyppi == b"ftyp" {
                    ftyp = true;
                } else {
                    moov = true;
                }
                kooste.extend_from_slice(&b);
            }
            b"mdat" => mdat = true,
            _ => {}
        }
        i += koko;
    }
    if mdat {
        kooste.extend_from_slice(b"\0\0\0\x08mdat");
    }
    tarkista_mp4(&kooste)
}

// ------------------------------------------------------------------ soittimen päätös

#[derive(Deserialize)]
pub struct PaatosKysely {
    /// `movie` tai `episode` (selain tietää kohteen lajin; muille ei alkuteemaa).
    laji: Option<String>,
    /// Jakson sarja: katselukerta = sarja, ei yksittäinen jakso.
    sarja: Option<String>,
}

fn valmis() -> Value {
    json!({ "id": "valmis", "nimi": "Deplex", "url": VALMIS_URL, "kesto": VALMIS_KESTO })
}

fn video_json(id: Uuid, nimi: &str, kesto_ms: Option<i32>) -> Value {
    json!({ "id": id, "nimi": nimi, "url": format!("/api/alkuteemat/{id}/video"), "kesto": kesto_ms.unwrap_or(0) as f64 / 1000.0 })
}

/// Valinnasta video (tai ei mitään). Puuttuva tai kohderyhmälle kuulumaton oma video → Deplex-tunnus.
async fn ratkaise(state: &AppState, valinta: &str, lapsi: bool) -> Option<Value> {
    let omat = state.cfg.alkuteemat.is_some();
    let kohteet = sallitut(lapsi).to_vec();
    match valinta {
        "pois" => None,
        "satunnainen" if omat => {
            let r = sqlx::query(
                "select id, nimi, kesto_ms from alkuteema where laji = 'video' and aktiivinen and kohde = any($1) order by random() limit 1",
            )
            .bind(&kohteet)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
            Some(r.map_or_else(valmis, |r| video_json(r.get("id"), &r.get::<String, _>("nimi"), r.get("kesto_ms"))))
        }
        v if omat && v.starts_with("video:") => {
            let id = Uuid::parse_str(&v[6..]).ok()?;
            let r = sqlx::query(
                "select id, nimi, kesto_ms from alkuteema where id = $1 and laji = 'video' and aktiivinen and kohde = any($2)",
            )
            .bind(id)
            .bind(&kohteet)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
            Some(r.map_or_else(valmis, |r| video_json(r.get("id"), &r.get::<String, _>("nimi"), r.get("kesto_ms"))))
        }
        _ => Some(valmis()),
    }
}

async fn voimassa_kortti(db: &PgPool, lapsi: bool) -> Option<Value> {
    let r = sqlx::query(
        "select id, nimi, teksti, kesto_s from alkuteema
          where laji = 'kortti' and aktiivinen and kohde = any($1)
            and (alkaa is null or alkaa <= now()) and (paattyy is null or paattyy > now())
          order by luotu desc limit 1",
    )
    .bind(sallitut(lapsi).to_vec())
    .fetch_optional(db)
    .await
    .ok()
    .flatten()?;
    Some(json!({
        "id": r.get::<Uuid, _>("id"),
        "otsikko": r.get::<String, _>("nimi"),
        "teksti": r.get::<Option<String>, _>("teksti").unwrap_or_default(),
        "kesto": r.get::<Option<i32>, _>("kesto_s").unwrap_or(6),
    }))
}

/// `GET /api/items/{id}/alkuteema?laji=movie|episode&sarja=…`: mitä soitin näyttää ennen kohdetta.
/// Selain kysyy vain, kun toisto alkaa alusta eikä seuraava jakso alkanut itsestään.
pub async fn paatos(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Query(q): Query<PaatosKysely>,
) -> AppResult<Json<Value>> {
    let p = auth.profile.clone().ok_or(AppError::ProfileRequired)?;
    check_id(&id)?;
    let tyhja = |syy: &str| Json(json!({ "video": null, "kortti": null, "syy": syy }));
    let laji = q.laji.as_deref().unwrap_or("");
    if !matches!(laji, "movie" | "episode") {
        return Ok(tyhja("laji"));
    }
    let avain = match (laji, q.sarja.as_deref()) {
        ("episode", Some(s)) if crate::media::valid_id(s) => format!("sarja:{s}"),
        _ => format!("kohde:{id}"),
    };
    let ikkuna = state.cfg.alkuteema_ikkuna;
    if state.alkuteema.askettain(p.id, &avain, ikkuna) {
        return Ok(tyhja("katselukerta"));
    }
    let s = crate::asetukset::lue(&state.db, p.id).await;
    let lapsi = lapsi(&p);
    let valinta = if s.alkuteema == "oletus" {
        let o = oletus(&state.db).await;
        if lapsi { o.lapset } else { o.aikuiset }
    } else {
        s.alkuteema.clone()
    };
    let video = ratkaise(&state, &valinta, lapsi).await;
    let kortti = if s.tiedotteet { voimassa_kortti(&state.db, lapsi).await } else { None };
    if video.is_some() || kortti.is_some() {
        state.alkuteema.merkitse(p.id, &avain, ikkuna);
    }
    Ok(Json(json!({ "video": video, "kortti": kortti, "syy": if video.is_none() && kortti.is_none() { "pois" } else { "" } })))
}

// ------------------------------------------------------------------ omien videoiden jako

fn kansio(state: &AppState) -> AppResult<&PathBuf> {
    let k = state.cfg.alkuteemat.as_ref().ok_or(AppError::Conflict("omat alkuteemavideot eivät ole käytössä (DEPLEX_ALKUTEEMAT)"))?;
    // Deplex-oletus on kansio datalevyllä (`/data/alkuteemat`): luodaan ensimmäisellä käytöllä.
    if !k.exists() {
        let _ = std::fs::create_dir_all(k);
    }
    Ok(k)
}

fn tiedosto(k: &std::path::Path, id: Uuid) -> PathBuf {
    k.join(format!("{id}.mp4"))
}

/// `GET /api/alkuteemat/{id}/video`: oma video Range-tuella. Lapsi ei saa aikuisten videota; ylläpitäjän
/// pääprofiili (esikatselu ylläpidossa) saa kaikki, myös pois käytöstä olevat.
pub async fn video(State(state): State<AppState>, auth: Auth, Path(id): Path<String>, req: Request) -> AppResult<Response> {
    let p = auth.profile.clone().ok_or(AppError::ProfileRequired)?;
    let id = Uuid::parse_str(&id).map_err(|_| AppError::NotFound)?;
    let k = kansio(&state)?;
    let r = sqlx::query("select kohde, aktiivinen from alkuteema where id = $1 and laji = 'video'")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    let kohde: String = r.get("kohde");
    let aktiivinen: bool = r.get("aktiivinen");
    let yllapitaja = p.is_owner() && auth.is_admin();
    if !yllapitaja && (!aktiivinen || !sallitut(lapsi(&p)).contains(&kohde.as_str())) {
        return Err(AppError::NotFound);
    }
    let polku = tiedosto(k, id);
    let mut res = match ServeFile::new(&polku).oneshot(req).await {
        Ok(r) => r.map(Body::new),
        Err(e) => match e {},
    };
    if res.status().as_u16() == 404 {
        return Err(AppError::NotFound);
    }
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=3600"));
    Ok(res.into_response())
}

// ------------------------------------------------------------------ ylläpito

fn rivi_json(r: &sqlx::postgres::PgRow) -> Value {
    let laji: String = r.get("laji");
    let id: Uuid = r.get("id");
    let fmt = |t: Option<OffsetDateTime>| t.and_then(|t| t.format(&time::format_description::well_known::Rfc3339).ok());
    let mut v = json!({
        "id": id,
        "laji": laji,
        "nimi": r.get::<String, _>("nimi"),
        "kohde": r.get::<String, _>("kohde"),
        "aktiivinen": r.get::<bool, _>("aktiivinen"),
        "luotu": fmt(r.get("luotu")),
    });
    if laji == "video" {
        v["kesto"] = json!(r.get::<Option<i32>, _>("kesto_ms").unwrap_or(0) as f64 / 1000.0);
        v["koko"] = json!(r.get::<Option<i64>, _>("koko"));
        v["leveys"] = json!(r.get::<Option<i32>, _>("leveys"));
        v["korkeus"] = json!(r.get::<Option<i32>, _>("korkeus"));
        v["aani"] = json!(r.get::<Option<bool>, _>("aani"));
        v["url"] = json!(format!("/api/alkuteemat/{id}/video"));
    } else {
        v["teksti"] = json!(r.get::<Option<String>, _>("teksti").unwrap_or_default());
        v["alkaa"] = json!(fmt(r.get("alkaa")));
        v["paattyy"] = json!(fmt(r.get("paattyy")));
        v["kesto"] = json!(r.get::<Option<i32>, _>("kesto_s").unwrap_or(6));
    }
    v
}

/// `GET /api/admin/alkuteemat`: oletukset, videot ja kortit.
pub async fn admin_tila(State(state): State<AppState>, AdminAuth(auth): AdminAuth) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let o = oletus(&state.db).await;
    let rivit = sqlx::query("select * from alkuteema order by laji, luotu").fetch_all(&state.db).await?;
    let (videot, kortit): (Vec<Value>, Vec<Value>) =
        rivit.iter().map(rivi_json).partition(|v| v["laji"] == "video");
    Ok(Json(json!({
        "omatVideot": state.cfg.alkuteemat.is_some(),
        "oletus": { "aikuiset": o.aikuiset, "lapset": o.lapset },
        "valmis": valmis(),
        "videot": videot,
        "kortit": kortit,
        "rajat": { "koko": MAX_KOKO, "kesto": 30, "videoita": MAX_VIDEOITA, "kortteja": MAX_KORTTEJA },
    })))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct OletusMuutos {
    aikuiset: String,
    lapset: String,
}

/// `PUT /api/admin/alkuteemat/oletus`: ylläpitäjän oletus aikuisille ja lapsille.
pub async fn admin_oletus(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Json(b): Json<OletusMuutos>,
) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    if !kelpo_valinta(&b.aikuiset, false) || !kelpo_valinta(&b.lapset, false) {
        return Err(AppError::BadRequest("oletus pois, valmis, satunnainen tai video:<tunniste>".into()));
    }
    sqlx::query("insert into kv (key, value, updated_at) values ($1, $2, now()) on conflict (key) do update set value = excluded.value, updated_at = now()")
        .bind(KV_OLETUS)
        .bind(json!({ "aikuiset": b.aikuiset, "lapset": b.lapset }))
        .execute(&state.db)
        .await?;
    tracing::info!(tapahtuma = "alkuteema_oletus", aikuiset = %b.aikuiset, lapset = %b.lapset, "alkuteeman oletus muutettu");
    admin_tila(State(state), AdminAuth(auth)).await
}

fn tarkista_nimi(n: &str) -> AppResult<String> {
    let n = n.trim();
    if n.is_empty() || n.chars().count() > 80 || n.chars().any(char::is_control) {
        return Err(AppError::BadRequest("nimi 1–80 merkkiä".into()));
    }
    Ok(n.to_string())
}

fn tarkista_kohde(k: &str) -> AppResult<()> {
    if KOHTEET.contains(&k) { Ok(()) } else { Err(AppError::BadRequest("kohde kaikki, aikuiset tai lapset".into())) }
}

#[derive(Deserialize)]
pub struct Lataus {
    nimi: String,
    kohde: Option<String>,
}

/// Lähetetty runko kirjoitetaan suoraan väliaikaistiedostoon (ei koko videota muistiin) ja tarkistetaan levyltä.
async fn vastaanota(body: Body, polku: &std::path::Path) -> AppResult<u64> {
    let virhe = |e: std::io::Error| AppError::Internal(anyhow::anyhow!("alkuteeman tallennus: {e}"));
    let mut f = tokio::fs::File::create(polku).await.map_err(virhe)?;
    let mut virta = body.into_data_stream();
    let mut koko = 0u64;
    while let Some(pala) = virta.next().await {
        let pala = pala.map_err(|_| AppError::BadRequest("video on liian suuri (enintään 50 Mt) tai lähetys katkesi".into()))?;
        koko += pala.len() as u64;
        if koko > MAX_KOKO as u64 {
            return Err(AppError::BadRequest("video on liian suuri (enintään 50 Mt)".into()));
        }
        f.write_all(&pala).await.map_err(virhe)?;
    }
    f.flush().await.map_err(virhe)?;
    f.sync_all().await.map_err(virhe)?;
    Ok(koko)
}

/// `POST /api/admin/alkuteemat/videot?nimi=…&kohde=…`, runko = MP4-tiedosto sellaisenaan.
pub async fn admin_lisaa_video(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Query(q): Query<Lataus>,
    body: Body,
) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let k = kansio(&state)?.clone();
    let nimi = tarkista_nimi(&q.nimi)?;
    let kohde = q.kohde.unwrap_or_else(|| "kaikki".into());
    tarkista_kohde(&kohde)?;
    let maara: i64 = sqlx::query_scalar("select count(*) from alkuteema where laji = 'video'").fetch_one(&state.db).await?;
    if maara >= MAX_VIDEOITA {
        return Err(AppError::Conflict("videoita on enintään 20: poista ensin jokin"));
    }
    let id = Uuid::new_v4();
    let valmis = tiedosto(&k, id);
    let valiaikainen = k.join(format!(".{id}.osa"));
    let tulos = async {
        let koko = vastaanota(body, &valiaikainen).await?;
        let m = tarkista_mp4_tiedosto(&valiaikainen).await.map_err(|e| AppError::BadRequest(e.into()))?;
        Ok::<_, AppError>((koko, m))
    }
    .await;
    let (koko, m) = match tulos {
        Ok(v) => v,
        Err(e) => {
            let _ = tokio::fs::remove_file(&valiaikainen).await;
            return Err(e);
        }
    };
    tokio::fs::rename(&valiaikainen, &valmis).await.map_err(|e| AppError::Internal(anyhow::anyhow!("alkuteeman tallennus: {e}")))?;
    let tulos = sqlx::query(
        "insert into alkuteema (id, laji, nimi, kohde, koko, kesto_ms, leveys, korkeus, aani, luoja)
         values ($1, 'video', $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(id)
    .bind(&nimi)
    .bind(&kohde)
    .bind(koko as i64)
    .bind(m.kesto_ms as i32)
    .bind(m.leveys as i32)
    .bind(m.korkeus as i32)
    .bind(m.aani)
    .bind(auth.profile.as_ref().map(|p| p.id))
    .execute(&state.db)
    .await;
    if let Err(e) = tulos {
        let _ = tokio::fs::remove_file(&valmis).await;
        return Err(e.into());
    }
    tracing::info!(tapahtuma = "alkuteema_video", id = %id, koko, kesto_ms = m.kesto_ms, "alkuteemavideo lisätty");
    admin_tila(State(state), AdminAuth(auth)).await
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct VideoMuutos {
    nimi: Option<String>,
    kohde: Option<String>,
    aktiivinen: Option<bool>,
}

/// `PATCH /api/admin/alkuteemat/videot/{id}`: nimi, kohde, käytössä.
pub async fn admin_muuta_video(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Path(id): Path<Uuid>,
    Json(b): Json<VideoMuutos>,
) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let nimi = b.nimi.as_deref().map(tarkista_nimi).transpose()?;
    if let Some(k) = &b.kohde {
        tarkista_kohde(k)?;
    }
    let n = sqlx::query(
        "update alkuteema set nimi = coalesce($2, nimi), kohde = coalesce($3, kohde), aktiivinen = coalesce($4, aktiivinen),
                muokattu = now() where id = $1 and laji = 'video'",
    )
    .bind(id)
    .bind(nimi)
    .bind(&b.kohde)
    .bind(b.aktiivinen)
    .execute(&state.db)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(AppError::NotFound);
    }
    admin_tila(State(state), AdminAuth(auth)).await
}

/// `DELETE /api/admin/alkuteemat/videot/{id}`: rivi ja tiedosto. Profiilit ja oletukset, jotka valitsivat sen,
/// saavat jatkossa Media-tunnuksen (`ratkaise`).
pub async fn admin_poista_video(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let n = sqlx::query("delete from alkuteema where id = $1 and laji = 'video'").bind(id).execute(&state.db).await?.rows_affected();
    if n == 0 {
        return Err(AppError::NotFound);
    }
    if let Some(k) = &state.cfg.alkuteemat
        && let Err(e) = tokio::fs::remove_file(tiedosto(k, id)).await
    {
        tracing::warn!(virhe = %e, id = %id, "alkuteemavideon tiedoston poisto");
    }
    tracing::info!(tapahtuma = "alkuteema_video_poisto", id = %id, "alkuteemavideo poistettu");
    admin_tila(State(state), AdminAuth(auth)).await
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct Kortti {
    otsikko: String,
    #[serde(default)]
    teksti: String,
    kohde: Option<String>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    alkaa: Option<OffsetDateTime>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    paattyy: Option<OffsetDateTime>,
    kesto: Option<i32>,
    aktiivinen: Option<bool>,
}

fn tarkista_kortti(k: &Kortti) -> AppResult<(String, String, String, i32)> {
    let otsikko = tarkista_nimi(&k.otsikko)?;
    let teksti = k.teksti.trim().to_string();
    if teksti.chars().count() > 500 || teksti.chars().any(|c| c.is_control() && c != '\n') {
        return Err(AppError::BadRequest("teksti enintään 500 merkkiä".into()));
    }
    let kohde = k.kohde.clone().unwrap_or_else(|| "kaikki".into());
    tarkista_kohde(&kohde)?;
    let kesto = k.kesto.unwrap_or(6);
    if !(3..=15).contains(&kesto) {
        return Err(AppError::BadRequest("kortin kesto 3–15 sekuntia".into()));
    }
    if let (Some(a), Some(p)) = (k.alkaa, k.paattyy)
        && p <= a
    {
        return Err(AppError::BadRequest("päättymisen pitää olla alun jälkeen".into()));
    }
    Ok((otsikko, teksti, kohde, kesto))
}

/// `POST /api/admin/alkuteemat/kortit`: uusi tiedotekortti.
pub async fn admin_lisaa_kortti(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Json(b): Json<Kortti>,
) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let (otsikko, teksti, kohde, kesto) = tarkista_kortti(&b)?;
    let maara: i64 = sqlx::query_scalar("select count(*) from alkuteema where laji = 'kortti'").fetch_one(&state.db).await?;
    if maara >= MAX_KORTTEJA {
        return Err(AppError::Conflict("kortteja on enintään 50: poista ensin vanhoja"));
    }
    sqlx::query(
        "insert into alkuteema (id, laji, nimi, teksti, kohde, alkaa, paattyy, kesto_s, aktiivinen, luoja)
         values ($1, 'kortti', $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(Uuid::new_v4())
    .bind(&otsikko)
    .bind(&teksti)
    .bind(&kohde)
    .bind(b.alkaa)
    .bind(b.paattyy)
    .bind(kesto)
    .bind(b.aktiivinen.unwrap_or(true))
    .bind(auth.profile.as_ref().map(|p| p.id))
    .execute(&state.db)
    .await?;
    admin_tila(State(state), AdminAuth(auth)).await
}

/// `PUT /api/admin/alkuteemat/kortit/{id}`: koko kortti.
pub async fn admin_muuta_kortti(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Path(id): Path<Uuid>,
    Json(b): Json<Kortti>,
) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let (otsikko, teksti, kohde, kesto) = tarkista_kortti(&b)?;
    let n = sqlx::query(
        "update alkuteema set nimi = $2, teksti = $3, kohde = $4, alkaa = $5, paattyy = $6, kesto_s = $7,
                aktiivinen = $8, muokattu = now() where id = $1 and laji = 'kortti'",
    )
    .bind(id)
    .bind(&otsikko)
    .bind(&teksti)
    .bind(&kohde)
    .bind(b.alkaa)
    .bind(b.paattyy)
    .bind(kesto)
    .bind(b.aktiivinen.unwrap_or(true))
    .execute(&state.db)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(AppError::NotFound);
    }
    admin_tila(State(state), AdminAuth(auth)).await
}

/// `DELETE /api/admin/alkuteemat/kortit/{id}`.
pub async fn admin_poista_kortti(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let n = sqlx::query("delete from alkuteema where id = $1 and laji = 'kortti'").bind(id).execute(&state.db).await?.rows_affected();
    if n == 0 {
        return Err(AppError::NotFound);
    }
    admin_tila(State(state), AdminAuth(auth)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn laatikko(t: &[u8; 4], sisalto: &[u8]) -> Vec<u8> {
        let mut v = ((sisalto.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend_from_slice(t);
        v.extend_from_slice(sisalto);
        v
    }

    fn trak(kasittelija: &[u8; 4], muoto: &[u8; 4], lev: u16, kor: u16) -> Vec<u8> {
        let mut hdlr = vec![0u8; 8];
        hdlr.extend_from_slice(kasittelija);
        hdlr.extend_from_slice(&[0u8; 13]);
        let mut entry = vec![0u8; 24];
        entry.extend_from_slice(&lev.to_be_bytes());
        entry.extend_from_slice(&kor.to_be_bytes());
        entry.extend_from_slice(&[0u8; 50]);
        let mut stsd = vec![0, 0, 0, 0, 0, 0, 0, 1];
        stsd.extend(laatikko(muoto, &entry));
        let stbl = laatikko(b"stbl", &laatikko(b"stsd", &stsd));
        let minf = laatikko(b"minf", &stbl);
        let mut mdia = laatikko(b"hdlr", &hdlr);
        mdia.extend(minf);
        laatikko(b"trak", &laatikko(b"mdia", &mdia))
    }

    fn mp4(kesto_s: u32, raidat: &[Vec<u8>]) -> Vec<u8> {
        let mut mvhd = vec![0u8; 12];
        mvhd.extend_from_slice(&1000u32.to_be_bytes());
        mvhd.extend_from_slice(&(kesto_s * 1000).to_be_bytes());
        mvhd.extend_from_slice(&[0u8; 80]);
        let mut moov = laatikko(b"mvhd", &mvhd);
        for r in raidat {
            moov.extend_from_slice(r);
        }
        let mut v = laatikko(b"ftyp", b"isom\0\0\x02\0isomavc1");
        v.extend(laatikko(b"moov", &moov));
        v.extend(laatikko(b"mdat", &[1, 2, 3]));
        v
    }

    #[test]
    fn mp4_kelpaa() {
        let m = tarkista_mp4(&mp4(5, &[trak(b"vide", b"avc1", 1920, 1080), trak(b"soun", b"mp4a", 0, 0)])).unwrap();
        assert_eq!(m, Mp4 { kesto_ms: 5000, leveys: 1920, korkeus: 1080, aani: true });
        let m = tarkista_mp4(&mp4(3, &[trak(b"vide", b"avc3", 1280, 720)])).unwrap();
        assert!(!m.aani && m.leveys == 1280);
    }

    #[test]
    fn mp4_hylataan() {
        assert!(tarkista_mp4(&mp4(40, &[trak(b"vide", b"avc1", 1920, 1080)])).unwrap_err().contains("liian pitkä"));
        assert!(tarkista_mp4(&mp4(5, &[trak(b"vide", b"hvc1", 1920, 1080)])).unwrap_err().contains("H.264"));
        assert!(tarkista_mp4(&mp4(5, &[trak(b"vide", b"avc1", 1920, 1080), trak(b"soun", b"Opus", 0, 0)])).unwrap_err().contains("AAC"));
        assert!(tarkista_mp4(&mp4(5, &[trak(b"soun", b"mp4a", 0, 0)])).unwrap_err().contains("videoraitaa"));
        assert!(tarkista_mp4(&mp4(0, &[trak(b"vide", b"avc1", 1920, 1080)])).unwrap_err().contains("lyhyt"));
        assert!(tarkista_mp4(b"\x1aE\xdf\xa3 webm-tiedosto").is_err());
        assert!(tarkista_mp4(b"").is_err());
        let mut katkaistu = mp4(5, &[trak(b"vide", b"avc1", 1920, 1080)]);
        katkaistu.truncate(60);
        assert!(tarkista_mp4(&katkaistu).is_err());
    }

    #[tokio::test]
    async fn mp4_tiedostosta() {
        let d = std::env::temp_dir().join(format!("alkuteema-{}", Uuid::new_v4()));
        let mut v = mp4(5, &[trak(b"vide", b"avc1", 640, 360), trak(b"soun", b"mp4a", 0, 0)]);
        // moov lopussa (ei faststart): ftyp, mdat, moov
        let ftyp_loppu = 8 + 16;
        let moov_alku = ftyp_loppu;
        let moov_pituus = u32::from_be_bytes(v[moov_alku..moov_alku + 4].try_into().unwrap()) as usize;
        let moov: Vec<u8> = v.drain(moov_alku..moov_alku + moov_pituus).collect();
        v.extend(moov);
        tokio::fs::write(&d, &v).await.unwrap();
        assert_eq!(tarkista_mp4_tiedosto(&d).await.unwrap(), Mp4 { kesto_ms: 5000, leveys: 640, korkeus: 360, aani: true });
        tokio::fs::write(&d, b"\x1aE\xdf\xa3webm").await.unwrap();
        assert!(tarkista_mp4_tiedosto(&d).await.is_err());
        let w = mp4(5, &[trak(b"vide", b"avc1", 640, 360)]);
        let ilman_mdat: Vec<u8> = w[..w.len() - 11].to_vec();
        tokio::fs::write(&d, &ilman_mdat).await.unwrap();
        assert!(tarkista_mp4_tiedosto(&d).await.is_err());
        let _ = tokio::fs::remove_file(&d).await;
    }

    #[test]
    fn valinnat() {
        for v in ["pois", "valmis", "satunnainen", "video:6d0b2a0e-4f3a-4f8e-9a3c-2b7f4b1f9e11"] {
            assert!(kelpo_valinta(v, false), "{v}");
        }
        assert!(kelpo_valinta("oletus", true) && !kelpo_valinta("oletus", false));
        for v in ["", "Pois", "video:", "video:123", "mainos", "javascript:alert(1)"] {
            assert!(!kelpo_valinta(v, true), "{v}");
        }
    }

    #[test]
    fn katselukerta() {
        let m = Muisti::default();
        let p = Uuid::new_v4();
        let i = Duration::from_secs(60);
        assert!(!m.askettain(p, "sarja:a", i));
        m.merkitse(p, "sarja:a", i);
        assert!(m.askettain(p, "sarja:a", i));
        assert!(!m.askettain(p, "sarja:b", i));
        assert!(!m.askettain(Uuid::new_v4(), "sarja:a", i));
        assert!(!m.askettain(p, "sarja:a", Duration::ZERO));
    }
}
