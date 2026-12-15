//! Ulkoasut (0.37.0): profiilikohtainen ulkoasu, ylläpidon pakotus ja ylläpitäjän asentamat ulkoasupaketit.
//!
//! - **Sisäänrakennetut**: `deplex` (oletus, nykyinen ulkoasu teemoineen) ja neljä valmista: `teatteri`,
//!   `meripihka`, `keskiyo`, `turkoosi`. Niiden värit ja asettelu ovat käyttöliittymässä (`web/src/lib/ulkoasu.ts`).
//! - **Ulkoasupaketti** (modi): `manifest.json` (värit ja asettelun valinnat) ja valinnainen CSS kuvineen ja
//!   fontteineen. **Ei JavaScriptiä.** Paketin asentaa vain ylläpitäjän pääprofiili; käyttäjät valitsevat
//!   asennetuista. Tiedostot `<DEPLEX_DATA_DIR>/ulkoasut/<id>/`, tarjoillaan osoitteesta `/ulkoasut/<id>/<tiedosto>`.
//!   Sivun CSP (style-src, img-src, font-src 'self') estää paketin CSS:ää hakemasta mitään muualta, ja palvelin
//!   hylkää `@import`-säännöt ja `url()`-viittaukset muihin kuin paketin omiin tiedostoihin.
//! - **Pakotus**: ylläpitäjä voi asettaa kaikille saman ulkoasun (`jarjestelma_asetus`, ryhmä `ulkoasu`).
//!   Profiilin oma valinta säilyy ja palaa käyttöön, kun pakotus poistetaan.

use std::collections::BTreeMap;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{OnceLock, RwLock};

use axum::{
    body::Body,
    extract::{Path, State},
    http::{header, HeaderValue, StatusCode},
    response::Response,
    Json,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::auth::session::{AdminAuth, Auth};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

pub const SISAANRAKENNETUT: &[&str] = &["deplex", "teatteri", "meripihka", "keskiyo", "turkoosi"];
pub const OLETUS: &str = "deplex";

/// Paketin rajat (selain lähettää tiedostot base64:nä JSONissa).
pub const MAX_TIEDOSTOJA: usize = 30;
pub const MAX_TIEDOSTO: usize = 2 * 1024 * 1024;
pub const MAX_YHTEENSA: usize = 4 * 1024 * 1024;
pub const MAX_CSS: usize = 200 * 1024;
pub const MAX_PAKETTEJA: usize = 30;
/// Pyynnön enimmäiskoko: base64 kasvattaa noin kolmanneksella.
pub const MAX_PYYNTO: usize = MAX_YHTEENSA / 3 * 4 + 256 * 1024;

const VARIT: &[&str] =
    &["tausta", "pinta", "pinta2", "pinta3", "viiva", "teksti", "teksti2", "himmea", "korostus", "korostusteksti", "vaara"];
const PAATTEET: &[(&str, &str)] = &[
    ("css", "text/css; charset=utf-8"),
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("webp", "image/webp"),
    ("woff2", "font/woff2"),
];

#[derive(Default)]
struct Tila {
    pakotettu: Option<String>,
    omat: Vec<Value>,
}

fn tila() -> &'static RwLock<Tila> {
    static T: OnceLock<RwLock<Tila>> = OnceLock::new();
    T.get_or_init(|| RwLock::new(Tila::default()))
}

fn hakemisto(state: &AppState) -> PathBuf {
    state.cfg.data_dir.join("ulkoasut")
}

pub fn kelpo_id(id: &str) -> bool {
    let b = id.as_bytes();
    (2..=32).contains(&b.len())
        && b[0].is_ascii_lowercase() | b[0].is_ascii_digit()
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

fn kelpo_tiedostonimi(n: &str) -> bool {
    let b = n.as_bytes();
    (1..=64).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'_' | b'-'))
        && !n.contains("..")
        && n != "manifest.json"
}

fn sisaltotyyppi(n: &str) -> Option<&'static str> {
    let paate = n.rsplit_once('.')?.1;
    PAATTEET.iter().find(|(p, _)| *p == paate).map(|(_, t)| *t)
}

fn kelpo_vari(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// Onko ulkoasu olemassa (sisäänrakennettu tai asennettu paketti).
pub fn olemassa(id: &str) -> bool {
    SISAANRAKENNETUT.contains(&id) || tila().read().unwrap().omat.iter().any(|m| m["id"] == id)
}

pub fn pakotettu() -> Option<String> {
    tila().read().unwrap().pakotettu.clone()
}

/// `/api/me`:n `skins`-osa: pakotus ja asennettujen pakettien manifestit.
pub fn me_json() -> Value {
    let t = tila().read().unwrap();
    json!({ "forced": t.pakotettu, "custom": t.omat })
}

// ------------------------------------------------------------ manifestin tarkistus

fn teksti(v: &Value, mika: &str, max: usize, pakollinen: bool) -> AppResult<Value> {
    let virhe = || AppError::BadRequest(format!("{mika}: teksti (enintään {max} merkkiä) tai kielittäin {{\"fi\": …, \"en\": …}}"));
    match v {
        Value::Null if !pakollinen => Ok(Value::Null),
        Value::String(s) if !s.trim().is_empty() && s.chars().count() <= max => Ok(json!(s.trim())),
        Value::Object(o) if !o.is_empty() && o.len() <= 12 => {
            let mut ulos = Map::new();
            for (k, s) in o {
                let s = s.as_str().map(str::trim).filter(|s| !s.is_empty() && s.chars().count() <= max).ok_or_else(virhe)?;
                if !(2..=3).contains(&k.len()) || !k.bytes().all(|b| b.is_ascii_lowercase()) {
                    return Err(virhe());
                }
                ulos.insert(k.clone(), json!(s));
            }
            Ok(Value::Object(ulos))
        }
        _ => Err(virhe()),
    }
}

fn valinta(o: &Map<String, Value>, avain: &str, sallitut: &[&str], oletus: &str) -> AppResult<Value> {
    match o.get(avain) {
        None | Some(Value::Null) => Ok(json!(oletus)),
        Some(Value::String(s)) if sallitut.contains(&s.as_str()) => Ok(json!(s)),
        _ => Err(AppError::BadRequest(format!("asettelu.{avain}: {}", sallitut.join(", ")))),
    }
}

/// Tarkistaa manifestin ja palauttaa siistityn version (vain tunnetut kentät).
pub fn tarkista_manifest(m: &Value) -> AppResult<Value> {
    let o = m.as_object().ok_or_else(|| AppError::BadRequest("manifest.json: JSON-olio".into()))?;
    let id = o.get("id").and_then(Value::as_str).unwrap_or_default();
    if !kelpo_id(id) {
        return Err(AppError::BadRequest("id: 2–32 merkkiä, pienet kirjaimet a–z, numerot ja viiva".into()));
    }
    if SISAANRAKENNETUT.contains(&id) {
        return Err(AppError::BadRequest("id on varattu sisäänrakennetulle ulkoasulle".into()));
    }
    let nimi = teksti(o.get("nimi").unwrap_or(&Value::Null), "nimi", 40, true)?;
    let kuvaus = teksti(o.get("kuvaus").unwrap_or(&Value::Null), "kuvaus", 160, false)?;
    let tekija = teksti(o.get("tekija").unwrap_or(&Value::Null), "tekija", 60, false)?;
    let versio = match o.get("versio") {
        None | Some(Value::Null) => Value::Null,
        Some(Value::String(s)) if !s.is_empty() && s.len() <= 16 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) => json!(s),
        _ => return Err(AppError::BadRequest("versio: esim. 1.0.0".into())),
    };
    let pohja = valinta(o, "pohja", &["tumma", "vaalea"], "tumma")?;
    let mut varit = Map::new();
    if let Some(v) = o.get("varit").filter(|v| !v.is_null()) {
        let v = v.as_object().ok_or_else(|| AppError::BadRequest("varit: JSON-olio".into()))?;
        for (k, c) in v {
            if !VARIT.contains(&k.as_str()) {
                return Err(AppError::BadRequest(format!("varit: tuntematon väri {k} (sallitut: {})", VARIT.join(", "))));
            }
            let c = c.as_str().filter(|c| kelpo_vari(c)).ok_or_else(|| AppError::BadRequest(format!("varit.{k}: muodossa #rrggbb")))?;
            varit.insert(k.clone(), json!(c.to_ascii_lowercase()));
        }
    }
    let tyhja = Map::new();
    let a = match o.get("asettelu") {
        None | Some(Value::Null) => &tyhja,
        Some(Value::Object(a)) => a,
        _ => return Err(AppError::BadRequest("asettelu: JSON-olio".into())),
    };
    let pyoristys = match a.get("pyoristys") {
        None | Some(Value::Null) => Value::Null,
        Some(v) => match v.as_u64() {
            Some(n) if n <= 24 => json!(n),
            _ => return Err(AppError::BadRequest("asettelu.pyoristys: 0–24 (pikseliä)".into())),
        },
    };
    let kirjastoruudut = match a.get("kirjastoruudut") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        _ => return Err(AppError::BadRequest("asettelu.kirjastoruudut: true tai false".into())),
    };
    let asettelu = json!({
        "navigaatio": valinta(a, "navigaatio", &["yla", "sivu"], "yla")?,
        "nosto": valinta(a, "nosto", &["koko", "kehys", "ei"], "koko")?,
        "kortit": valinta(a, "kortit", &["pysty", "vaaka"], "pysty")?,
        "otsikkofontti": valinta(a, "otsikkofontti", &["oletus", "sans"], "oletus")?,
        "pyoristys": pyoristys,
        "kirjastoruudut": kirjastoruudut,
    });
    let css = match o.get("css") {
        None | Some(Value::Null) => Value::Null,
        Some(Value::String(s)) if kelpo_tiedostonimi(s) && s.ends_with(".css") => json!(s),
        _ => return Err(AppError::BadRequest("css: paketin CSS-tiedoston nimi, esim. ulkoasu.css".into())),
    };
    Ok(json!({
        "id": id, "nimi": nimi, "kuvaus": kuvaus, "tekija": tekija, "versio": versio,
        "pohja": pohja, "varit": varit, "asettelu": asettelu, "css": css,
    }))
}

/// Tiedoston sisältö vastaa päätettä (estää esim. HTML:n naamioimisen kuvaksi).
fn tunniste_ok(nimi: &str, d: &[u8]) -> bool {
    match nimi.rsplit_once('.').map(|(_, p)| p) {
        Some("png") => d.starts_with(b"\x89PNG\r\n\x1a\n"),
        Some("jpg" | "jpeg") => d.starts_with(&[0xff, 0xd8, 0xff]),
        Some("webp") => d.len() > 12 && &d[..4] == b"RIFF" && &d[8..12] == b"WEBP",
        Some("woff2") => d.starts_with(b"wOF2"),
        Some("css") => std::str::from_utf8(d).is_ok(),
        _ => false,
    }
}

/// CSS:n tarkistus: ei `@import`ia eikä selaimen vanhoja koodikoukkuja; `url()` vain paketin omiin tiedostoihin.
pub fn tarkista_css(css: &str, tiedostot: &[String]) -> Result<(), String> {
    let pieni = css.to_ascii_lowercase();
    for kielletty in ["@import", "javascript:", "expression(", "-moz-binding", "behavior:", "@namespace"] {
        if pieni.contains(kielletty) {
            return Err(format!("CSS ei saa sisältää: {kielletty}"));
        }
    }
    // Kenoviivaa käytetään CSS:ssä merkkien koodaamiseen (esim. \75rl( = url(), joten se on kielletty kokonaan.
    if css.contains('\\') {
        return Err("CSS ei saa sisältää kenoviivaa (\\)".into());
    }
    let mut loput = pieni.as_str();
    while let Some(i) = loput.find("url(") {
        let alku = &loput[i + 4..];
        let loppu = alku.find(')').ok_or("url( ilman sulkevaa sulkua")?;
        let arvo = alku[..loppu].trim().trim_matches(|c| c == '"' || c == '\'').trim();
        let arvo = arvo.strip_prefix("./").unwrap_or(arvo);
        if !tiedostot.iter().any(|t| t == arvo) {
            return Err(format!("url({arvo}): vain paketin omat tiedostot (esim. url(tausta.webp))"));
        }
        loput = &alku[loppu..];
    }
    Ok(())
}

// ------------------------------------------------------------ lataus ja tallennus

/// Käynnistyksessä: pakotus kannasta ja asennetut paketit levyltä (viallinen paketti ohitetaan lokimerkinnällä).
pub async fn lataa(state: &AppState) {
    let pakotettu: Option<String> = sqlx::query_scalar("select arvo->>'pakotettu' from jarjestelma_asetus where ryhma = 'ulkoasu'")
        .fetch_optional(&state.db)
        .await
        .unwrap_or_else(|e| {
            tracing::warn!(virhe = %e, "ulkoasun pakotusta ei saatu luettua");
            None
        })
        .flatten();
    let omat = lue_paketit(&hakemisto(state)).await;
    let mut t = tila().write().unwrap();
    t.omat = omat;
    t.pakotettu = pakotettu.filter(|p| SISAANRAKENNETUT.contains(&p.as_str()) || t.omat.iter().any(|m| m["id"] == p.as_str()));
}

async fn lue_paketit(juuri: &FsPath) -> Vec<Value> {
    let mut ulos = Vec::new();
    let Ok(mut d) = tokio::fs::read_dir(juuri).await else { return ulos };
    while let Ok(Some(e)) = d.next_entry().await {
        let nimi = e.file_name().to_string_lossy().to_string();
        if !kelpo_id(&nimi) {
            continue;
        }
        match lue_paketti(&e.path(), &nimi).await {
            Ok(m) => ulos.push(m),
            Err(v) => tracing::warn!(ulkoasu = %nimi, virhe = %v, "ulkoasupaketti ohitettiin"),
        }
    }
    ulos.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    ulos.truncate(MAX_PAKETTEJA);
    ulos
}

async fn lue_paketti(kansio: &FsPath, id: &str) -> Result<Value, String> {
    let raaka = tokio::fs::read(kansio.join("manifest.json")).await.map_err(|e| format!("manifest.json: {e}"))?;
    let m: Value = serde_json::from_slice(&raaka).map_err(|e| format!("manifest.json: {e}"))?;
    let mut m = tarkista_manifest(&m).map_err(|e| e.to_string())?;
    if m["id"] != id {
        return Err("kansion nimi ja manifestin id eroavat".into());
    }
    let mut tiedostot = Vec::new();
    let mut d = tokio::fs::read_dir(kansio).await.map_err(|e| e.to_string())?;
    while let Ok(Some(e)) = d.next_entry().await {
        let n = e.file_name().to_string_lossy().to_string();
        if kelpo_tiedostonimi(&n) && sisaltotyyppi(&n).is_some() {
            tiedostot.push(n);
        }
    }
    tiedostot.sort();
    if let Some(css) = m["css"].as_str() {
        let sisalto = tokio::fs::read_to_string(kansio.join(css)).await.map_err(|e| format!("{css}: {e}"))?;
        tarkista_css(&sisalto, &tiedostot)?;
    }
    m["tiedostot"] = json!(tiedostot);
    Ok(m)
}

async fn paivita_omat(state: &AppState) {
    let omat = lue_paketit(&hakemisto(state)).await;
    let mut t = tila().write().unwrap();
    t.omat = omat;
}

// ------------------------------------------------------------ rajapinta

fn vain_paaprofiili(a: &Auth) -> AppResult<()> {
    match &a.profile {
        Some(p) if p.is_owner() => Ok(()),
        _ => Err(AppError::Forbidden("ulkoasuja hallitaan pääprofiililla")),
    }
}

/// Ylläpito: ulkoasut, pakotus ja montako profiilia käyttää kutakin.
pub async fn admin_lista(State(state): State<AppState>, AdminAuth(_a): AdminAuth) -> AppResult<Json<Value>> {
    let kaytossa: Vec<(String, i64)> = sqlx::query_as("select ulkoasu, count(*) from profile_ilme group by ulkoasu")
        .fetch_all(&state.db)
        .await
        .map_err(|e| AppError::Internal(e.into()))?;
    let t = tila().read().unwrap();
    Ok(Json(json!({
        "forced": t.pakotettu,
        "builtin": SISAANRAKENNETUT,
        "custom": t.omat,
        "usage": kaytossa.into_iter().collect::<BTreeMap<_, _>>(),
        "limits": { "files": MAX_TIEDOSTOJA, "fileBytes": MAX_TIEDOSTO, "totalBytes": MAX_YHTEENSA, "cssBytes": MAX_CSS },
    })))
}

#[derive(Deserialize)]
pub struct Pakotus {
    id: Option<String>,
}

pub async fn aseta_pakotus(State(state): State<AppState>, AdminAuth(a): AdminAuth, Json(b): Json<Pakotus>) -> AppResult<StatusCode> {
    vain_paaprofiili(&a)?;
    let id = b.id.filter(|s| !s.is_empty());
    if let Some(i) = &id {
        if !olemassa(i) {
            return Err(AppError::BadRequest("tuntematon ulkoasu".into()));
        }
    }
    sqlx::query(
        "insert into jarjestelma_asetus (ryhma, arvo) values ('ulkoasu', $1)
         on conflict (ryhma) do update set arvo = excluded.arvo, paivitetty = now()",
    )
    .bind(json!({ "pakotettu": id }))
    .execute(&state.db)
    .await
    .map_err(|e| AppError::Internal(e.into()))?;
    tila().write().unwrap().pakotettu = id.clone();
    crate::db::audit(&state.db, Some(a.account.id), a.profile.as_ref().map(|p| p.id), "ulkoasu_pakotus", json!({ "ulkoasu": id })).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Tiedosto {
    nimi: String,
    data: String,
}

#[derive(Deserialize)]
pub struct Asennus {
    manifest: Value,
    #[serde(default)]
    tiedostot: Vec<Tiedosto>,
}

/// Asentaa tai päivittää ulkoasupaketin (sama id korvaa vanhan kokonaan).
pub async fn asenna(State(state): State<AppState>, AdminAuth(a): AdminAuth, Json(b): Json<Asennus>) -> AppResult<(StatusCode, Json<Value>)> {
    vain_paaprofiili(&a)?;
    let m = tarkista_manifest(&b.manifest)?;
    let id = m["id"].as_str().unwrap_or_default().to_string();
    let uusi = !tila().read().unwrap().omat.iter().any(|x| x["id"] == id.as_str());
    if uusi && tila().read().unwrap().omat.len() >= MAX_PAKETTEJA {
        return Err(AppError::BadRequest(format!("enintään {MAX_PAKETTEJA} ulkoasupakettia")));
    }
    if b.tiedostot.len() > MAX_TIEDOSTOJA {
        return Err(AppError::BadRequest(format!("enintään {MAX_TIEDOSTOJA} tiedostoa")));
    }
    let mut sisallot: Vec<(String, Vec<u8>)> = Vec::new();
    let mut yhteensa = 0usize;
    for t in &b.tiedostot {
        let nimi = t.nimi.to_ascii_lowercase();
        if !kelpo_tiedostonimi(&nimi) || sisaltotyyppi(&nimi).is_none() {
            return Err(AppError::BadRequest(format!(
                "{}: sallitut tiedostot .css, .png, .jpg, .webp ja .woff2, nimessä pienet kirjaimet, numerot, piste, viiva ja alaviiva",
                t.nimi
            )));
        }
        if sisallot.iter().any(|(n, _)| *n == nimi) {
            return Err(AppError::BadRequest(format!("{nimi}: sama tiedosto kahdesti")));
        }
        let d = STANDARD.decode(t.data.as_bytes()).map_err(|_| AppError::BadRequest(format!("{nimi}: virheellinen base64")))?;
        let raja = if nimi.ends_with(".css") { MAX_CSS } else { MAX_TIEDOSTO };
        if d.len() > raja {
            return Err(AppError::BadRequest(format!("{nimi}: enintään {} kt", raja / 1024)));
        }
        if !tunniste_ok(&nimi, &d) {
            return Err(AppError::BadRequest(format!("{nimi}: sisältö ei vastaa tiedostopäätettä")));
        }
        yhteensa += d.len();
        sisallot.push((nimi, d));
    }
    if yhteensa > MAX_YHTEENSA {
        return Err(AppError::BadRequest(format!("paketti enintään {} Mt", MAX_YHTEENSA / 1024 / 1024)));
    }
    let nimet: Vec<String> = sisallot.iter().map(|(n, _)| n.clone()).collect();
    if let Some(css) = m["css"].as_str() {
        let (_, d) = sisallot.iter().find(|(n, _)| n == css).ok_or_else(|| AppError::BadRequest(format!("{css} puuttuu paketista")))?;
        tarkista_css(std::str::from_utf8(d).unwrap_or_default(), &nimet).map_err(AppError::BadRequest)?;
    }
    // Väliaikaiseen kansioon ja vaihto yhdellä nimeämisellä, jotta puolikas paketti ei ole koskaan käytössä.
    let juuri = hakemisto(&state);
    let valiaikainen = juuri.join(format!(".{id}.uusi"));
    let vanha = juuri.join(format!(".{id}.vanha"));
    let kohde = juuri.join(&id);
    let kirjoita = async {
        let _ = tokio::fs::remove_dir_all(&valiaikainen).await;
        tokio::fs::create_dir_all(&valiaikainen).await?;
        let mut tallennettava = m.clone();
        if let Some(o) = tallennettava.as_object_mut() {
            o.remove("tiedostot");
        }
        tokio::fs::write(valiaikainen.join("manifest.json"), serde_json::to_vec_pretty(&tallennettava)?).await?;
        for (n, d) in &sisallot {
            tokio::fs::write(valiaikainen.join(n), d).await?;
        }
        let _ = tokio::fs::remove_dir_all(&vanha).await;
        if tokio::fs::try_exists(&kohde).await.unwrap_or(false) {
            tokio::fs::rename(&kohde, &vanha).await?;
        }
        tokio::fs::rename(&valiaikainen, &kohde).await?;
        let _ = tokio::fs::remove_dir_all(&vanha).await;
        anyhow::Ok(())
    };
    kirjoita.await.map_err(|e| {
        tracing::warn!(virhe = %e, kansio = %juuri.display(), "ulkoasupakettia ei voitu tallentaa");
        AppError::Internal(anyhow::anyhow!("ulkoasupakettia ei voitu tallentaa: {e}"))
    })?;
    paivita_omat(&state).await;
    crate::db::audit(&state.db, Some(a.account.id), a.profile.as_ref().map(|p| p.id), "ulkoasu_asennus", json!({ "ulkoasu": id, "uusi": uusi, "tiedostoja": nimet.len() })).await;
    let tallennettu = tila().read().unwrap().omat.iter().find(|x| x["id"] == id.as_str()).cloned().unwrap_or(m);
    Ok((if uusi { StatusCode::CREATED } else { StatusCode::OK }, Json(tallennettu)))
}

/// Poistaa paketin. Sitä käyttäneet profiilit palaavat Deplex-ulkoasuun, ja pakotus poistuu, jos se osoitti tähän.
pub async fn poista(State(state): State<AppState>, AdminAuth(a): AdminAuth, Path(id): Path<String>) -> AppResult<StatusCode> {
    vain_paaprofiili(&a)?;
    if !kelpo_id(&id) || SISAANRAKENNETUT.contains(&id.as_str()) {
        return Err(AppError::BadRequest("sisäänrakennettua ulkoasua ei voi poistaa".into()));
    }
    if !tila().read().unwrap().omat.iter().any(|m| m["id"] == id.as_str()) {
        return Err(AppError::NotFound);
    }
    tokio::fs::remove_dir_all(hakemisto(&state).join(&id)).await.map_err(|e| AppError::Internal(e.into()))?;
    let palautettu = sqlx::query("update profile_ilme set ulkoasu = 'deplex', updated_at = now() where ulkoasu = $1")
        .bind(&id)
        .execute(&state.db)
        .await
        .map_err(|e| AppError::Internal(e.into()))?
        .rows_affected();
    if pakotettu().as_deref() == Some(id.as_str()) {
        sqlx::query("update jarjestelma_asetus set arvo = '{\"pakotettu\": null}'::jsonb, paivitetty = now() where ryhma = 'ulkoasu'")
            .execute(&state.db)
            .await
            .map_err(|e| AppError::Internal(e.into()))?;
        tila().write().unwrap().pakotettu = None;
    }
    paivita_omat(&state).await;
    crate::db::audit(&state.db, Some(a.account.id), a.profile.as_ref().map(|p| p.id), "ulkoasu_poisto", json!({ "ulkoasu": id, "profiileja": palautettu })).await;
    Ok(StatusCode::NO_CONTENT)
}

/// `/ulkoasut/<id>/<tiedosto>`: paketin tiedostot (vain kirjautuneille, vain luetellut tiedostot).
pub async fn tiedosto(State(state): State<AppState>, _auth: Auth, Path((id, nimi)): Path<(String, String)>) -> AppResult<Response> {
    if !kelpo_id(&id) || !kelpo_tiedostonimi(&nimi) {
        return Err(AppError::NotFound);
    }
    let tyyppi = sisaltotyyppi(&nimi).ok_or(AppError::NotFound)?;
    let luettelossa = tila().read().unwrap().omat.iter().any(|m| {
        m["id"] == id.as_str() && m["tiedostot"].as_array().is_some_and(|t| t.iter().any(|x| x == nimi.as_str()))
    });
    if !luettelossa {
        return Err(AppError::NotFound);
    }
    let d = tokio::fs::read(hakemisto(&state).join(&id).join(&nimi)).await.map_err(|_| AppError::NotFound)?;
    let mut r = Response::new(Body::from(d));
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(tyyppi));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; img-src 'self'; font-src 'self'; style-src 'self'"));
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idt() {
        assert!(kelpo_id("oma-tyyli2"));
        assert!(!kelpo_id("Oma"));
        assert!(!kelpo_id("-a"));
        assert!(!kelpo_id("a"));
        assert!(kelpo_tiedostonimi("tausta.webp"));
        assert!(!kelpo_tiedostonimi("../x.css"));
        assert!(!kelpo_tiedostonimi("manifest.json"));
        assert!(!kelpo_tiedostonimi(".piilo.css"));
    }

    #[test]
    fn manifest() {
        let m = tarkista_manifest(&json!({
            "id": "koe", "nimi": {"fi": "Koe", "en": "Test"}, "varit": {"tausta": "#000000", "korostus": "#FF0000"},
            "asettelu": {"navigaatio": "sivu", "kortit": "vaaka", "pyoristys": 8}, "css": "ulkoasu.css", "ylimaarainen": 1
        }))
        .unwrap();
        assert_eq!(m["varit"]["korostus"], "#ff0000");
        assert_eq!(m["asettelu"]["navigaatio"], "sivu");
        assert_eq!(m["asettelu"]["nosto"], "koko");
        assert!(m.get("ylimaarainen").is_none());
        assert!(tarkista_manifest(&json!({"id": "deplex", "nimi": "x"})).is_err());
        assert!(tarkista_manifest(&json!({"id": "koe", "nimi": "x", "varit": {"tausta": "red"}})).is_err());
        assert!(tarkista_manifest(&json!({"id": "koe", "nimi": "x", "varit": {"tuntematon": "#000000"}})).is_err());
        assert!(tarkista_manifest(&json!({"id": "koe", "nimi": "x", "asettelu": {"pyoristys": 99}})).is_err());
        assert!(tarkista_manifest(&json!({"id": "koe"})).is_err());
    }

    #[test]
    fn css() {
        let t = vec!["tausta.webp".to_string(), "fontti.woff2".to_string()];
        assert!(tarkista_css("body{background:url(tausta.webp)} @font-face{src:url('./fontti.woff2')}", &t).is_ok());
        assert!(tarkista_css("@import 'x.css';", &t).is_err());
        assert!(tarkista_css("a{background:url(https://evil.example/x.png)}", &t).is_err());
        assert!(tarkista_css("a{background:url(data:image/png;base64,AA)}", &t).is_err());
        assert!(tarkista_css("a{background:\\75rl(x)}", &t).is_err());
        assert!(tarkista_css("a{background:URL(muu.png)}", &t).is_err());
    }

    #[test]
    fn tunnisteet() {
        assert!(tunniste_ok("a.png", b"\x89PNG\r\n\x1a\nxxxx"));
        assert!(!tunniste_ok("a.png", b"<html>"));
        assert!(tunniste_ok("a.webp", b"RIFF\0\0\0\0WEBPVP8 "));
        assert!(!tunniste_ok("a.svg", b"<svg/>"));
    }
}
