//! Kirjaston tunnistuksen korjaus (1.1, päätös 3.12.2026).
//!
//! Aikuisen profiili voi korjata väärin tunnistetun elokuvan tai sarjan: haku TMDb:stä Jellyfinin
//! oman tunnistuksen kautta (`/Items/RemoteSearch/Movie|Series`), valinta ja Jellyfin tunnistaa
//! kohteen uudelleen (`/Items/RemoteSearch/Apply`). Tiedot ja kuvat vaihtuvat kaikille, joten myös
//! henkilösivut, kokoelmat, haku ja versioiden ryhmittely käyttävät oikeita tietoja.
//!
//! - **Kuka:** aikuisen profiili, kuten tallenteiden tunnistuksessa. Lapsiprofiili, kioskitelevisio ja
//!   etätoisto eivät. Kohteen pitää näkyä profiilille (ikärajat ja kirjastot pätevät).
//! - **Kirjaus:** jokainen korjaus ja peruminen on rivi taulussa `tunnistus_korjaus` (kuka, milloin,
//!   vanhat ja uudet tunnisteet) ja tapahtumalokissa.
//! - **Peruminen yhdellä painalluksella:** vanhat tunnisteet takaisin samalla tavalla.
//! - **Ilmoitus:** ylläpitäjät saavat Matrix-viestin (ei tekijälle itselleen). Uusinta 10 min välein 7 vrk.
//! - **Käsin tehtyä ei korvata automaattisesti:** Jellyfin ei vaihda tunnisteita tavallisessa
//!   päivityksessä. Jos se luo kohteen uudelleen (esim. Radarr vaihtoi tiedoston), vahti tekee
//!   korjauksen uudelle kohteelle samasta tiedostosta tai kansiosta. Jos joku tunnistaa kohteen
//!   uudelleen suoraan Jellyfinissä, vahti ei kumoa sitä.
//! - Jellyfinin päivitys voi kestää minuutteja (sarjan kaikki jaksot), joten korjaus ajetaan taustalla.

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{Path, Query, State},
};
use regex::Regex;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    auth::session::{AdminAuth, Viewer},
    error::{AppError, AppResult},
    jellyfin::JfError,
    media::{call, check_id, uid},
    state::AppState,
    versiot::norm,
};

const HAKU_MAX: usize = 100;
const TULOKSIA_MAX: usize = 12;
const KUVAUS_MAX: usize = 400;
/// Jos Jellyfin ei vastaa minuutissa (sarjan kaikki jaksot), tunnisteita seurataan enintään näin kauan.
const SEURANTA_MAX: Duration = Duration::from_secs(10 * 60);
/// Taustakierros: keskeneräiset, ilmoitukset; vahti harvemmin.
const KIERROS: Duration = Duration::from_secs(10 * 60);
const VAHTI_VALI: Duration = Duration::from_secs(6 * 3600);
const CHUNK: usize = 50;
/// Korjauksen tunnisteet: vain nämä hyväksytään käyttäjältä.
const SALLITUT: [&str; 3] = ["Tmdb", "Imdb", "Tvdb"];

/// Tämän prosessin käynnissä olevat korjaukset. Siivous koskee vain muihin (edellinen prosessi kaatui
/// tai käynnistyi uudelleen kesken): käynnistyksen siivous voi ajaa vasta, kun ensimmäinen korjaus on jo alkanut.
static KESKEN: LazyLock<std::sync::Mutex<HashSet<Uuid>>> = LazyLock::new(Default::default);

fn kesken(id: Uuid, paalla: bool) {
    if let Ok(mut k) = KESKEN.lock() {
        if paalla {
            k.insert(id);
        } else {
            k.remove(&id);
        }
    }
}

fn on_kesken(id: &Uuid) -> bool {
    KESKEN.lock().map(|k| k.contains(id)).unwrap_or(false)
}

// ------------------------------------------------------------ apufunktiot (testattavat)

/// Vain sallitut tunnisteet oikeassa muodossa. `None` = ei yhtään kelvollista.
pub fn sallitut(v: &Value) -> Option<Value> {
    let o = v.as_object()?;
    let mut out = Map::new();
    for k in SALLITUT {
        let Some(s) = o.get(k).and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        let ok = match k {
            "Imdb" => s.len() <= 12 && s.len() > 2 && s.starts_with("tt") && s[2..].bytes().all(|b| b.is_ascii_digit()),
            _ => !s.is_empty() && s.len() <= 10 && s.bytes().all(|b| b.is_ascii_digit()) && s.trim_start_matches('0') != "",
        };
        if ok {
            out.insert(k.to_string(), json!(s));
        }
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

/// Pääasiallinen tunniste vertailuun: TMDb, sitten IMDb, sitten TVDB.
pub fn paa(v: &Value) -> Option<(&'static str, String)> {
    SALLITUT.iter().find_map(|k| v.get(*k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(|s| (*k, s.to_string())))
}

/// Onko kohde tunnistettu samaksi: sama tunniste ensimmäisessä avaimessa, joka molemmilla on.
pub fn sama(a: &Value, b: &Value) -> bool {
    SALLITUT.iter().find_map(|k| match (a.get(*k).and_then(Value::as_str), b.get(*k).and_then(Value::as_str)) {
        (Some(x), Some(y)) if !x.is_empty() && !y.is_empty() => Some(x == y),
        _ => None,
    }) == Some(true)
}

static RE_IMDB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(tt\d{6,10})\b").unwrap());
static RE_TMDB_URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)themoviedb\.org/(?:movie|tv)/(\d{1,10})").unwrap());
static RE_TMDB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^tmdb[:\s]*(\d{1,10})$").unwrap());

/// Hakusana tunnisteena: IMDb (`tt0111161` tai osoite), TMDb-osoite tai `tmdb:123`.
pub fn tunniste_hakusanasta(s: &str) -> Option<(&'static str, String)> {
    let s = s.trim();
    if let Some(c) = RE_TMDB_URL.captures(s).or_else(|| RE_TMDB.captures(s)) {
        return Some(("Tmdb", c[1].to_string()));
    }
    RE_IMDB.captures(s).map(|c| ("Imdb", c[1].to_ascii_lowercase()))
}

static RE_VUOSI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b((?:19|20)\d{2})\b").unwrap());
static RE_ROSKA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(2160p|1080p|1080i|720p|576p|480p|4k|uhd|hdr10?|bluray|blu-ray|bdrip|brrip|web-?dl|webrip|web|hdtv|dvdrip|dvd|remux|x264|x265|h\.?264|h\.?265|hevc|xvid|aac|ac3|dts|proper|repack|extended|unrated|remastered|cd\d|part\s?\d)\b").unwrap()
});

/// Oletushakusana tiedoston tai kansion nimestä (Jellyfinin nykyinen nimi voi olla juuri se väärä).
/// Elokuvalla kansio, jos sen nimessä on vuosi, muuten tiedoston nimi. Palauttaa nimen ja vuoden.
pub fn nimi_polusta(polku: &str, laji: &str) -> Option<(String, Option<i32>)> {
    let osat: Vec<&str> = polku.trim_end_matches('/').rsplit('/').collect();
    let tiedosto = *osat.first()?;
    let pohja = if laji == "series" {
        tiedosto.to_string()
    } else {
        let kansio = osat.get(1).copied().unwrap_or("");
        if RE_VUOSI.is_match(kansio) { kansio.to_string() } else { tiedosto.rsplit_once('.').map(|(a, _)| a).unwrap_or(tiedosto).to_string() }
    };
    let mut s = pohja.replace(['[', ']', '{', '}'], " ");
    if !s.contains(' ') {
        s = s.replace(['.', '_'], " ");
    }
    // Vuosi = viimeinen vuosiluku ennen laatumerkintöjä (ei alusta: "2012 (2009)", "1917.2019.1080p").
    let roska = RE_ROSKA.find(&s).map(|m| m.start()).filter(|&i| i > 0).unwrap_or(s.len());
    let vuodet: Vec<(usize, i32)> = RE_VUOSI
        .find_iter(&s)
        .filter(|m| m.start() > 0 && m.start() < roska)
        .filter_map(|m| Some((m.start(), m.as_str().parse().ok()?)))
        .collect();
    let (loppu, vuosi) = match vuodet.last() {
        Some(&(i, y)) => (i, Some(y)),
        None => (roska, None),
    };
    // Nimi = vuotta (tai ensimmäistä laatumerkintää) edeltävä osa.
    let nimi = s[..loppu].replace(['(', ')'], " ");
    let nimi = nimi.split_whitespace().collect::<Vec<_>>().join(" ");
    let nimi = nimi.trim_matches(|c: char| c == '-' || c.is_whitespace()).to_string();
    (nimi.chars().count() >= 2).then_some((nimi, vuosi))
}

/// TMDb-kuvan tiedostonimi Jellyfinin hakutuloksen osoitteesta (näytetään ytimen kautta).
pub fn tmdb_tiedosto(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://image.tmdb.org/t/p/")?;
    let file = rest.rsplit('/').next()?;
    crate::seerr::valid_image_file(file).then_some(file)
}

fn lyhenna(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= n {
        return s.to_string();
    }
    let mut out: String = s.chars().take(n).collect();
    if let Some(i) = out.rfind(' ') {
        out.truncate(i);
    }
    out.push('…');
    out
}

/// Jellyfinin hakutulos käyttöliittymälle. `None` = ei käyttökelpoista tunnistetta tai nimeä.
pub fn tulos(r: &Value, nykyiset: &Value, kuvat: bool) -> Option<Value> {
    let ids = sallitut(r.get("ProviderIds")?)?;
    let nimi = r.get("Name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())?;
    let vuosi = r
        .get("ProductionYear")
        .and_then(Value::as_i64)
        .or_else(|| r.get("PremiereDate").and_then(Value::as_str).and_then(|d| d.get(..4)).and_then(|y| y.parse().ok()));
    let kuvaus = r.get("Overview").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(|s| lyhenna(s, KUVAUS_MAX));
    let kuva = kuvat
        .then(|| r.get("ImageUrl").and_then(Value::as_str).and_then(tmdb_tiedosto).map(|f| format!("/img/tmdb/{f}?tag=t")))
        .flatten();
    Some(json!({
        "nimi": nimi,
        "vuosi": vuosi,
        "kuvaus": kuvaus,
        "kuva": kuva,
        "tunnisteet": ids,
        "nykyinen": sama(&ids, nykyiset),
        "lahde": r.get("SearchProviderName").and_then(Value::as_str),
    }))
}

/// Saman nimikkeen toinen tarjoaja (esim. OMDb vain IMDb-tunnisteella) pois: yksikin yhteinen tunniste = sama.
pub fn karsi(tulokset: impl Iterator<Item = Value>) -> Vec<Value> {
    let mut nahdyt: HashSet<(String, String)> = HashSet::new();
    let mut out = Vec::new();
    for t in tulokset {
        let ids: Vec<(String, String)> = t["tunnisteet"]
            .as_object()
            .map(|o| o.iter().filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string()))).collect())
            .unwrap_or_default();
        if ids.iter().any(|i| nahdyt.contains(i)) {
            continue;
        }
        nahdyt.extend(ids);
        out.push(t);
        if out.len() >= TULOKSIA_MAX {
            break;
        }
    }
    out
}

fn nimi_vuosi(nimi: &str, vuosi: Option<i32>) -> String {
    match vuosi {
        Some(y) => format!("{nimi} ({y})"),
        None => nimi.to_string(),
    }
}

// ------------------------------------------------------------ kohde

struct Kohde {
    id: String,
    laji: Option<&'static str>,
    nimi: String,
    vuosi: Option<i32>,
    tunnisteet: Value,
    polku: Option<String>,
}

fn kohde_of(i: &Value) -> Option<Kohde> {
    Some(Kohde {
        id: norm(i.get("Id")?.as_str()?),
        laji: match i.get("Type").and_then(Value::as_str) {
            Some("Movie") => Some("movie"),
            Some("Series") => Some("series"),
            _ => None,
        },
        nimi: i.get("Name").and_then(Value::as_str).unwrap_or("").to_string(),
        vuosi: i.get("ProductionYear").and_then(Value::as_i64).map(|y| y as i32),
        tunnisteet: i.get("ProviderIds").filter(|p| p.is_object()).cloned().unwrap_or_else(|| json!({})),
        polku: i.get("Path").and_then(Value::as_str).map(str::to_string),
    })
}

/// Kohteen nykytila ylläpitäjän tunnuksella (tunnisteet ja polku, myös ikärajan takaa).
async fn kohde(state: &AppState, id: &str) -> Result<Option<Kohde>, JfError> {
    let q = vec![
        ("ids", id.to_string()),
        ("fields", "ProviderIds,Path".to_string()),
        ("enableImages", "false".to_string()),
        ("enableUserData", "false".to_string()),
    ];
    let r = state.jf.admin(Method::GET, "/Items", &q, None).await?;
    Ok(r.get("Items").and_then(Value::as_array).and_then(|a| a.first()).and_then(kohde_of))
}

fn saa_korjata(v: &Viewer) -> bool {
    v.profile.kind != "child" && !v.auth.kioski.on() && v.etatoisto.is_none()
}

fn vaadi(v: &Viewer) -> AppResult<()> {
    if saa_korjata(v) { Ok(()) } else { Err(AppError::Forbidden("tunnistusta korjaavat aikuisten profiilit")) }
}

/// Kohde, jonka profiili näkee ja joka on elokuva tai sarja.
async fn korjattava(state: &AppState, v: &Viewer, id: &str) -> AppResult<(Kohde, &'static str)> {
    vaadi(v)?;
    check_id(id)?;
    // Näkyvyys profiilin omalla tunnuksella: 404, jos ikäraja tai kirjasto rajaa pois.
    call(state, v, Method::GET, &format!("/Items/{id}"), &[uid(v)], None).await?;
    let k = kohde(state, id).await?.ok_or(AppError::NotFound)?;
    let laji = k.laji.ok_or_else(|| AppError::BadRequest("vain elokuvan tai sarjan tunnistusta voi korjata".into()))?;
    Ok((k, laji))
}

fn tekija(v: &Viewer) -> String {
    let tili = v.auth.account.display_name.trim();
    let profiili = v.profile.name.trim();
    if tili.is_empty() || tili == profiili { profiili.to_string() } else { format!("{profiili} ({tili})") }
}

// ------------------------------------------------------------ rajapinta

#[derive(Deserialize)]
pub struct HakuQuery {
    q: Option<String>,
    vuosi: Option<i32>,
}

/// `GET /api/items/{id}/tunnistus/haku?q=&vuosi=`: ehdotukset Jellyfinin tunnistuksesta. Ilman hakusanaa
/// nimi ja vuosi tiedoston tai kansion nimestä. Hakusanaksi käy myös IMDb- tai TMDb-tunniste tai -osoite.
pub async fn haku(State(state): State<AppState>, v: Viewer, Path(id): Path<String>, Query(h): Query<HakuQuery>) -> AppResult<Json<Value>> {
    let (k, laji) = korjattava(&state, &v, &id).await?;
    let annettu = h.q.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let (sana, vuosi) = match annettu {
        Some(s) => (s.chars().take(HAKU_MAX).collect::<String>(), h.vuosi),
        None => {
            let (n, y) = k.polku.as_deref().and_then(|p| nimi_polusta(p, laji)).unwrap_or_else(|| (k.nimi.clone(), None));
            (n.chars().take(HAKU_MAX).collect(), h.vuosi.or(y))
        }
    };
    let vuosi = vuosi.filter(|y| (1870..=2100).contains(y));
    let mut info = json!({ "Name": sana });
    match tunniste_hakusanasta(&sana) {
        Some((avain, arvo)) => {
            info["ProviderIds"] = json!({ avain: arvo });
        }
        None if sana.chars().count() < 2 => return Err(AppError::BadRequest("hakusana on liian lyhyt".into())),
        None => {
            if let Some(y) = vuosi {
                info["Year"] = json!(y);
            }
        }
    }
    let polku = if laji == "movie" { "/Items/RemoteSearch/Movie" } else { "/Items/RemoteSearch/Series" };
    let body = json!({ "SearchInfo": info, "ItemId": k.id, "IncludeDisabledProviders": false });
    let r = state.jf.admin(Method::POST, polku, &[], Some(&body)).await?;
    let tulokset = karsi(r.as_array().into_iter().flatten().filter_map(|x| tulos(x, &k.tunnisteet, state.seerr.is_some())));
    Ok(Json(json!({ "q": sana, "vuosi": vuosi, "laji": laji, "tulokset": tulokset })))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct KorjausReq {
    tunnisteet: Value,
    nimi: Option<String>,
    vuosi: Option<i32>,
}

/// `POST /api/items/{id}/tunnistus` `{ tunnisteet, nimi, vuosi }`: valittu hakutulos. Jellyfin päivittää
/// kohteen taustalla; vastaus heti (`tila: kaynnissa`).
pub async fn korjaa(State(state): State<AppState>, v: Viewer, Path(id): Path<String>, Json(req): Json<KorjausReq>) -> AppResult<Json<Value>> {
    vaadi(&v)?;
    let uudet = sallitut(&req.tunnisteet).ok_or_else(|| AppError::BadRequest("virheellinen tunniste".into()))?;
    let (k, laji) = korjattava(&state, &v, &id).await?;
    if sama(&uudet, &k.tunnisteet) {
        return Err(AppError::Conflict("kohde on jo tunnistettu näin"));
    }
    let nimi: String = req.nimi.as_deref().map(str::trim).unwrap_or("").chars().take(200).collect();
    let vuosi = req.vuosi.filter(|y| (1870..=2100).contains(y));
    let haku = json!({ "Name": nimi, "ProductionYear": vuosi, "ProviderIds": uudet, "SearchProviderName": "TheMovieDb" });
    let rivi = aloita(&state, Some(&v), &k, laji, None, &uudet, haku, tekija(&v)).await?;
    crate::db::audit(
        &state.db,
        Some(v.auth.account.id),
        Some(v.profile.id),
        "tunnistus_korjaus",
        json!({ "item": k.id, "korjaus": rivi, "vanhat": k.tunnisteet, "uudet": uudet }),
    )
    .await;
    Ok(Json(json!({ "ok": true, "korjaus": rivi, "tila": "kaynnissa" })))
}

/// `DELETE /api/items/{id}/tunnistus`: viimeisimmän korjauksen peruminen (vanhat tunnisteet takaisin).
pub async fn peru(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let (k, laji) = korjattava(&state, &v, &id).await?;
    let r = sqlx::query(
        "select id, tila, peruu, peruttu_at, vanha_nimi, vanha_vuosi, vanhat_tunnisteet from tunnistus_korjaus
          where item_id = $1 order by created_at desc limit 1",
    )
    .bind(&k.id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    let tila: String = r.try_get("tila")?;
    let peruu: Option<Uuid> = r.try_get("peruu")?;
    let peruttu: Option<OffsetDateTime> = r.try_get("peruttu_at")?;
    if peruu.is_some() || peruttu.is_some() || tila == "kaynnissa" {
        return Err(AppError::Conflict("ei peruttavaa korjausta"));
    }
    let alkuperainen: Uuid = r.try_get("id")?;
    let vanha_nimi: String = r.try_get("vanha_nimi")?;
    let vanha_vuosi: Option<i32> = r.try_get("vanha_vuosi")?;
    let vanhat: Value = r.try_get("vanhat_tunnisteet")?;
    let haku = json!({ "Name": vanha_nimi, "ProductionYear": vanha_vuosi, "ProviderIds": vanhat });
    let rivi = aloita(&state, Some(&v), &k, laji, Some(alkuperainen), &vanhat, haku, tekija(&v)).await?;
    crate::db::audit(
        &state.db,
        Some(v.auth.account.id),
        Some(v.profile.id),
        "tunnistus_peruminen",
        json!({ "item": k.id, "korjaus": rivi, "peruu": alkuperainen }),
    )
    .await;
    Ok(Json(json!({ "ok": true, "korjaus": rivi, "tila": "kaynnissa" })))
}

/// Kohdesivun lisätieto (aikuisen profiili, elokuva tai sarja): saako korjata ja viimeisin korjaus.
pub async fn tila_json(state: &AppState, v: &Viewer, id: &str, tyyppi: &str) -> Option<Value> {
    if v.profile.kind == "child" || !matches!(tyyppi, "movie" | "series") {
        return None;
    }
    let voi = saa_korjata(v);
    let r = match sqlx::query(
        "select id, tila, peruu, peruttu_at, vanha_nimi, vanha_vuosi, uusi_nimi, uusi_vuosi, tekija, created_at
           from tunnistus_korjaus where item_id = $1 order by created_at desc limit 1",
    )
    .bind(norm(id))
    .fetch_optional(&state.db)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "tunnistuksen korjausten luku epäonnistui");
            None
        }
    };
    let viimeisin = r.map(|r| {
        let tila: String = r.try_get("tila").unwrap_or_default();
        let peruu: Option<Uuid> = r.try_get("peruu").ok().flatten();
        let peruttu: Option<OffsetDateTime> = r.try_get("peruttu_at").ok().flatten();
        let aika: Option<OffsetDateTime> = r.try_get("created_at").ok();
        json!({
            "id": r.try_get::<Uuid, _>("id").ok(),
            "tila": tila,
            "peruminen": peruu.is_some(),
            "peruttu": peruttu.is_some(),
            "vanhaNimi": r.try_get::<String, _>("vanha_nimi").ok(),
            "vanhaVuosi": r.try_get::<Option<i32>, _>("vanha_vuosi").ok().flatten(),
            "uusiNimi": r.try_get::<Option<String>, _>("uusi_nimi").ok().flatten(),
            "uusiVuosi": r.try_get::<Option<i32>, _>("uusi_vuosi").ok().flatten(),
            "tekija": r.try_get::<String, _>("tekija").ok(),
            "aika": aika.and_then(|a| a.format(&time::format_description::well_known::Rfc3339).ok()),
            "voiPerua": voi && peruu.is_none() && peruttu.is_none() && tila != "kaynnissa",
        })
    });
    Some(json!({ "voiKorjata": voi, "viimeisin": viimeisin }))
}

/// `GET /api/admin/tunnistukset`: viimeisimmät korjaukset ja perumiset (ylläpitäjän pääprofiili).
pub async fn admin_lista(State(state): State<AppState>, AdminAuth(auth): AdminAuth) -> AppResult<Json<Value>> {
    crate::toiveet::require_owner(&auth)?;
    let rivit = sqlx::query(
        "select id, item_id, laji, peruu, tila, virhe, vanha_nimi, vanha_vuosi, uusi_nimi, uusi_vuosi, vanhat_tunnisteet,
                uudet_tunnisteet, tekija, created_at, peruttu_at
           from tunnistus_korjaus order by created_at desc limit 100",
    )
    .fetch_all(&state.db)
    .await?;
    let aika = |t: Option<OffsetDateTime>| t.and_then(|a| a.format(&time::format_description::well_known::Rfc3339).ok());
    let lista: Vec<Value> = rivit
        .iter()
        .map(|r| {
            json!({
                "id": r.try_get::<Uuid, _>("id").ok(),
                "itemId": r.try_get::<String, _>("item_id").ok(),
                "laji": r.try_get::<String, _>("laji").ok(),
                "peruminen": r.try_get::<Option<Uuid>, _>("peruu").ok().flatten().is_some(),
                "tila": r.try_get::<String, _>("tila").ok(),
                "virhe": r.try_get::<Option<String>, _>("virhe").ok().flatten(),
                "vanha": nimi_vuosi(&r.try_get::<String, _>("vanha_nimi").unwrap_or_default(), r.try_get("vanha_vuosi").ok().flatten()),
                "uusi": r.try_get::<Option<String>, _>("uusi_nimi").ok().flatten().map(|n| nimi_vuosi(&n, r.try_get("uusi_vuosi").ok().flatten())),
                "vanhatTunnisteet": r.try_get::<Value, _>("vanhat_tunnisteet").ok(),
                "uudetTunnisteet": r.try_get::<Value, _>("uudet_tunnisteet").ok(),
                "tekija": r.try_get::<String, _>("tekija").ok(),
                "aika": aika(r.try_get("created_at").ok()),
                "peruttu": aika(r.try_get("peruttu_at").ok().flatten()),
            })
        })
        .collect();
    Ok(Json(json!({ "korjaukset": lista })))
}

// ------------------------------------------------------------ ajo

/// Kirjaa korjauksen ja käynnistää Jellyfinin päivityksen taustalla. Yksi kerrallaan kohdetta kohden.
#[allow(clippy::too_many_arguments)]
async fn aloita(
    state: &AppState,
    v: Option<&Viewer>,
    k: &Kohde,
    laji: &str,
    peruu: Option<Uuid>,
    uudet: &Value,
    haku: Value,
    tekija: String,
) -> AppResult<Uuid> {
    let r = sqlx::query(
        "insert into tunnistus_korjaus (item_id, laji, polku, peruu, vanha_nimi, vanha_vuosi, vanhat_tunnisteet, uudet_tunnisteet,
                                        tekija, by_account, by_profile)
         values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) returning id",
    )
    .bind(&k.id)
    .bind(laji)
    .bind(k.polku.as_deref())
    .bind(peruu)
    .bind(&k.nimi)
    .bind(k.vuosi)
    .bind(&k.tunnisteet)
    .bind(uudet)
    .bind(&tekija)
    .bind(v.map(|v| v.auth.account.id))
    .bind(v.map(|v| v.profile.id))
    .fetch_one(&state.db)
    .await;
    let id: Uuid = match r {
        Ok(r) => r.try_get("id")?,
        Err(sqlx::Error::Database(e)) if e.code().as_deref() == Some("23505") => {
            return Err(AppError::Conflict("tunnistusta korjataan jo"));
        }
        Err(e) => return Err(e.into()),
    };
    tracing::info!(tapahtuma = "tunnistus_korjaus", kohde = %k.id, korjaus = %id, peruminen = peruu.is_some(), "tunnistuksen korjaus alkaa");
    kesken(id, true);
    let (s, item, odotetut) = (state.clone(), k.id.clone(), uudet.clone());
    tokio::spawn(async move { aja(s, id, item, haku, odotetut).await });
    Ok(id)
}

async fn aja(state: AppState, korjaus: Uuid, item: String, haku: Value, odotetut: Value) {
    let polku = format!("/Items/RemoteSearch/Apply/{item}");
    let q = [("replaceAllImages", "true".to_string())];
    let tulos = match state.jf.admin(Method::POST, &polku, &q, Some(&haku)).await {
        Ok(_) => Ok(()),
        // Jellyfin jatkaa päivitystä, vaikka yhteys katkeaisi (sarja: kaikki jaksot); seurataan tunnisteita.
        Err(JfError::Transport(e)) if e.is_timeout() => {
            tracing::info!(kohde = %item, "tunnistuksen korjaus: Jellyfin päivittää yhä, seurataan tunnisteita");
            seuraa(&state, &item, &odotetut).await
        }
        Err(e) => Err(e.to_string()),
    };
    valmistu(&state, korjaus, &item, tulos).await;
}

async fn seuraa(state: &AppState, item: &str, odotetut: &Value) -> Result<(), String> {
    if paa(odotetut).is_none() {
        // Perumisessa kohteella ei ollut tunnisteita: Jellyfin tunnistaa nimestä, ei vertailukohtaa.
        return Ok(());
    }
    let loppu = Instant::now() + SEURANTA_MAX;
    while Instant::now() < loppu {
        tokio::time::sleep(Duration::from_secs(5)).await;
        if let Ok(Some(k)) = kohde(state, item).await {
            if sama(&k.tunnisteet, odotetut) {
                return Ok(());
            }
        }
    }
    Err("Jellyfin ei vahvistanut uusia tunnisteita".into())
}

async fn valmistu(state: &AppState, korjaus: Uuid, item: &str, tulos: Result<(), String>) {
    let k = kohde(state, item).await.ok().flatten();
    let (tila, virhe) = match &tulos {
        Ok(()) => ("valmis", None),
        Err(e) => ("epaonnistui", Some(e.chars().take(300).collect::<String>())),
    };
    let r = sqlx::query(
        "update tunnistus_korjaus set tila = $2, virhe = $3, uusi_nimi = $4, uusi_vuosi = $5, valmis_at = now()
          where id = $1 and tila = 'kaynnissa' returning peruu",
    )
    .bind(korjaus)
    .bind(tila)
    .bind(virhe.as_deref())
    .bind(k.as_ref().map(|k| k.nimi.clone()))
    .bind(k.as_ref().and_then(|k| k.vuosi))
    .fetch_optional(&state.db)
    .await;
    match r {
        Ok(Some(r)) => {
            let peruu: Option<Uuid> = r.try_get("peruu").ok().flatten();
            if let (Some(p), "valmis") = (peruu, tila) {
                let _ = sqlx::query("update tunnistus_korjaus set peruttu_at = now() where id = $1").bind(p).execute(&state.db).await;
            }
        }
        Ok(None) => {}
        Err(e) => tracing::warn!(virhe = %e, "tunnistuksen korjauksen tilan tallennus epäonnistui"),
    }
    match &tulos {
        Ok(()) => tracing::info!(tapahtuma = "tunnistus_korjaus", kohde = %item, korjaus = %korjaus, nimi = ?k.as_ref().map(|k| &k.nimi), "tunnistus korjattu"),
        Err(e) => tracing::warn!(tapahtuma = "tunnistus_korjaus", kohde = %item, korjaus = %korjaus, virhe = %e, "tunnistuksen korjaus epäonnistui"),
    }
    kesken(korjaus, false);
    state.versions.kick();
    ilmoita(state).await;
}

/// Keskeneräiset rivit, joiden ajo ei ole enää käynnissä (ydin käynnistyi uudelleen tai seuranta loppui):
/// valmis, jos kohteella on uudet tunnisteet, muuten epäonnistui.
async fn siivoa_kesken(state: &AppState, kaikki: bool) {
    let sql = if kaikki {
        "select id, item_id, uudet_tunnisteet from tunnistus_korjaus where tila = 'kaynnissa'"
    } else {
        "select id, item_id, uudet_tunnisteet from tunnistus_korjaus where tila = 'kaynnissa' and created_at < now() - interval '15 minutes'"
    };
    let rivit = match sqlx::query(sql).fetch_all(&state.db).await {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "keskeneräisten tunnistuskorjausten luku epäonnistui");
            return;
        }
    };
    for r in rivit {
        let (Ok(id), Ok(item), Ok(uudet)) = (r.try_get::<Uuid, _>("id"), r.try_get::<String, _>("item_id"), r.try_get::<Value, _>("uudet_tunnisteet")) else {
            continue;
        };
        if on_kesken(&id) {
            continue;
        }
        let tulos = match kohde(state, &item).await {
            Ok(Some(k)) if sama(&k.tunnisteet, &uudet) || paa(&uudet).is_none() => Ok(()),
            Ok(_) => Err("ydin käynnistyi uudelleen kesken, tunnisteet eivät vaihtuneet".to_string()),
            Err(e) => {
                tracing::debug!(virhe = %e, "keskeneräinen tunnistuskorjaus: Jellyfin ei vastannut");
                continue;
            }
        };
        valmistu(state, id, &item, tulos).await;
    }
}

// ------------------------------------------------------------ ilmoitukset ylläpitäjille

fn viesti(peruminen: bool, tila: &str, vanha: &str, uusi: &str, tekija: &str, linkki: &str) -> crate::matrix::Message {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let (otsikko, kohde) = match (peruminen, tila) {
        (false, "valmis") => ("Tunnistus korjattu", format!("{vanha} → {uusi}")),
        (false, _) => ("Tunnistuksen korjaus epäonnistui", vanha.to_string()),
        (true, "valmis") => ("Tunnistuksen korjaus peruttu", format!("{vanha} → {uusi}")),
        (true, _) => ("Tunnistuksen korjauksen peruminen epäonnistui", vanha.to_string()),
    };
    crate::matrix::Message {
        plain: format!("{otsikko}: {kohde}\nTekijä: {tekija}\nAvaa Mediassa: {linkki}"),
        html: format!(
            "{otsikko}: <b>{}</b><br>Tekijä: {}<br><a href=\"{}\">Avaa Mediassa</a> (korjauksen voi perua kohteen sivulla)",
            esc(&kohde),
            esc(tekija),
            esc(linkki)
        ),
    }
}

/// Lähettää ilmoittamattomat (enintään 7 vrk vanhat) korjaukset ylläpitäjille. Tekijä ei saa omaansa.
pub async fn ilmoita(state: &AppState) {
    if state.matrix.is_none() {
        return;
    }
    let rivit = match sqlx::query(
        "select id, item_id, tila, peruu is not null as peruminen, vanha_nimi, vanha_vuosi, uusi_nimi, uusi_vuosi, tekija, by_account
           from tunnistus_korjaus
          where tila <> 'kaynnissa' and matrix_ilmoitettu_at is null and created_at > now() - interval '7 days'
          order by created_at limit 20",
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "tunnistuskorjausten ilmoitukset: luku");
            return;
        }
    };
    if rivit.is_empty() {
        return;
    }
    let yllapitajat = match sqlx::query("select id, matrix_localpart from account where 'admin' = any(roles) and matrix_localpart is not null")
        .fetch_all(&state.db)
        .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "tunnistuskorjausten ilmoitukset: ylläpitäjät");
            return;
        }
    };
    for r in &rivit {
        let Ok(id) = r.try_get::<Uuid, _>("id") else { continue };
        let item: String = r.try_get("item_id").unwrap_or_default();
        let tila: String = r.try_get("tila").unwrap_or_default();
        let peruminen: bool = r.try_get("peruminen").unwrap_or(false);
        let vanha = nimi_vuosi(&r.try_get::<String, _>("vanha_nimi").unwrap_or_default(), r.try_get("vanha_vuosi").ok().flatten());
        let uusi = nimi_vuosi(
            &r.try_get::<Option<String>, _>("uusi_nimi").ok().flatten().unwrap_or_else(|| "?".into()),
            r.try_get("uusi_vuosi").ok().flatten(),
        );
        let tekija: String = r.try_get("tekija").unwrap_or_default();
        let tekijan_tili: Option<Uuid> = r.try_get("by_account").ok().flatten();
        let linkki = format!("{}/kohde/{item}", state.cfg.public_origin());
        let m = viesti(peruminen, &tila, &vanha, &uusi, &tekija, &linkki);
        let mut lahti = false;
        let mut vastaanottajia = 0;
        for a in &yllapitajat {
            let (Ok(aid), Ok(lp)) = (a.try_get::<Uuid, _>("id"), a.try_get::<String, _>("matrix_localpart")) else { continue };
            if Some(aid) == tekijan_tili {
                continue;
            }
            vastaanottajia += 1;
            let txn = format!("tunnistus-{}-{}", id.simple(), aid.simple());
            match crate::matrix::notice_account(state, aid, &lp, &txn, &m).await {
                Ok(true) => lahti = true,
                Ok(false) => {}
                Err(e) => tracing::warn!(virhe = %e, "tunnistuskorjaus: Matrix-ilmoitus"),
            }
        }
        if lahti || vastaanottajia == 0 {
            let _ = sqlx::query("update tunnistus_korjaus set matrix_ilmoitettu_at = now() where id = $1").bind(id).execute(&state.db).await;
        }
    }
}

// ------------------------------------------------------------ vahti

/// Jellyfin loi korjatun kohteen uudelleen (uusi tiedosto tai kansio): sama korjaus uudelle kohteelle.
/// Elokuva tunnistetaan samasta tiedostosta tai kansiosta (vain jos kansiossa on yksi elokuva),
/// sarja samasta kansiosta. Olemassa olevaan kohteeseen ei kosketa, vaikka tunnisteet olisivat muuttuneet.
async fn vahti(state: &AppState) {
    let rivit = match sqlx::query(
        "select distinct on (item_id) id, item_id, laji, polku, peruu, uusi_nimi, uusi_vuosi, uudet_tunnisteet
           from tunnistus_korjaus where tila = 'valmis' order by item_id, created_at desc",
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "tunnistusvahti: luku");
            return;
        }
    };
    struct Korjaus {
        item: String,
        laji: String,
        polku: Option<String>,
        nimi: String,
        vuosi: Option<i32>,
        uudet: Value,
    }
    let korjaukset: Vec<Korjaus> = rivit
        .iter()
        .filter(|r| r.try_get::<Option<Uuid>, _>("peruu").ok().flatten().is_none())
        .filter_map(|r| {
            Some(Korjaus {
                item: r.try_get("item_id").ok()?,
                laji: r.try_get("laji").ok()?,
                polku: r.try_get("polku").ok().flatten(),
                nimi: r.try_get::<Option<String>, _>("uusi_nimi").ok().flatten().unwrap_or_default(),
                vuosi: r.try_get("uusi_vuosi").ok().flatten(),
                uudet: r.try_get("uudet_tunnisteet").ok()?,
            })
        })
        .collect();
    if korjaukset.is_empty() {
        return;
    }
    let mut loytyi = HashSet::new();
    let ids: Vec<&str> = korjaukset.iter().map(|k| k.item.as_str()).collect();
    for chunk in ids.chunks(CHUNK) {
        let q = vec![("ids", chunk.join(",")), ("enableImages", "false".to_string()), ("enableUserData", "false".to_string())];
        match state.jf.admin(Method::GET, "/Items", &q, None).await {
            Ok(r) => {
                for i in r.get("Items").and_then(Value::as_array).into_iter().flatten() {
                    if let Some(id) = i.get("Id").and_then(Value::as_str) {
                        loytyi.insert(norm(id));
                    }
                }
            }
            Err(e) => {
                tracing::debug!(virhe = %e, "tunnistusvahti: Jellyfin ei vastannut");
                return;
            }
        }
    }
    let puuttuvat: Vec<&Korjaus> = korjaukset.iter().filter(|k| !loytyi.contains(&k.item) && k.polku.is_some()).collect();
    if puuttuvat.is_empty() {
        return;
    }
    let q = vec![
        ("includeItemTypes", "Movie,Series".to_string()),
        ("recursive", "true".to_string()),
        ("fields", "ProviderIds,Path".to_string()),
        ("enableImages", "false".to_string()),
        ("enableUserData", "false".to_string()),
    ];
    let kaikki: Vec<Kohde> = match state.jf.admin(Method::GET, "/Items", &q, None).await {
        Ok(r) => r.get("Items").and_then(Value::as_array).into_iter().flatten().filter_map(kohde_of).collect(),
        Err(e) => {
            tracing::debug!(virhe = %e, "tunnistusvahti: kirjaston luku");
            return;
        }
    };
    let kansio = |p: &str| p.rsplit_once('/').map(|(a, _)| a.to_string()).unwrap_or_default();
    let mut elokuvia_kansiossa: HashMap<String, usize> = HashMap::new();
    for k in kaikki.iter().filter(|k| k.laji == Some("movie")) {
        if let Some(p) = &k.polku {
            *elokuvia_kansiossa.entry(kansio(p)).or_default() += 1;
        }
    }
    for k in puuttuvat {
        let polku = k.polku.as_deref().unwrap_or("");
        let ehdokas = if k.laji == "series" {
            kaikki.iter().find(|x| x.laji == Some("series") && x.polku.as_deref() == Some(polku))
        } else {
            kaikki.iter().find(|x| x.laji == Some("movie") && x.polku.as_deref() == Some(polku)).or_else(|| {
                let oma = kansio(polku);
                (elokuvia_kansiossa.get(&oma) == Some(&1))
                    .then(|| kaikki.iter().find(|x| x.laji == Some("movie") && x.polku.as_deref().map(kansio).as_deref() == Some(oma.as_str())))
                    .flatten()
            })
        };
        let Some(e) = ehdokas else {
            tracing::info!(kohde = %k.item, "tunnistusvahti: korjattua kohdetta ei enää löydy");
            continue;
        };
        // Historia kulkee kohteen mukana.
        if let Err(err) = sqlx::query("update tunnistus_korjaus set item_id = $2 where item_id = $1").bind(&k.item).bind(&e.id).execute(&state.db).await {
            tracing::warn!(virhe = %err, "tunnistusvahti: kohteen vaihto");
            continue;
        }
        if sama(&e.tunnisteet, &k.uudet) {
            tracing::info!(vanha = %k.item, uusi = %e.id, "tunnistusvahti: kohde luotu uudelleen, tunnisteet oikein");
            continue;
        }
        let Some(laji) = e.laji else { continue };
        let haku = json!({ "Name": k.nimi, "ProductionYear": k.vuosi, "ProviderIds": k.uudet, "SearchProviderName": "TheMovieDb" });
        match aloita(state, None, e, laji, None, &k.uudet, haku, "automaattinen palautus".into()).await {
            Ok(id) => tracing::info!(vanha = %k.item, uusi = %e.id, korjaus = %id, "tunnistusvahti: korjaus tehty uudelleen luodulle kohteelle"),
            Err(err) => tracing::warn!(virhe = %err, kohde = %e.id, "tunnistusvahti: korjauksen palautus"),
        }
    }
}

/// Testien välit (sekunteina): `DEPLEX_TUNNISTUS_KIERROS_S`, `DEPLEX_TUNNISTUS_VAHTI_S`, `DEPLEX_TUNNISTUS_VAHTI_ALKU_S`.
fn kesto_env(nimi: &str, oletus: Duration) -> Duration {
    std::env::var(nimi).ok().and_then(|s| s.parse::<u64>().ok()).filter(|&s| s > 0).map(Duration::from_secs).unwrap_or(oletus)
}

/// Taustatehtävä: keskeneräiset ja ilmoitukset 10 min välein, vahti 6 h välein (ensimmäinen 2 min käynnistyksestä).
pub async fn run(state: AppState) {
    let kierros = kesto_env("DEPLEX_TUNNISTUS_KIERROS_S", KIERROS);
    let vahti_vali = kesto_env("DEPLEX_TUNNISTUS_VAHTI_S", VAHTI_VALI);
    let vahti_alku = kesto_env("DEPLEX_TUNNISTUS_VAHTI_ALKU_S", Duration::from_secs(120));
    while !state.jf.status().await.ready {
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
    // Edellisen prosessin keskeneräiset (tämän prosessin omat ohitetaan, ks. KESKEN).
    siivoa_kesken(&state, true).await;
    let mut seuraava_vahti = Instant::now() + vahti_alku;
    loop {
        ilmoita(&state).await;
        if Instant::now() >= seuraava_vahti {
            vahti(&state).await;
            seuraava_vahti = Instant::now() + vahti_vali;
        }
        tokio::time::sleep(kierros).await;
        siivoa_kesken(&state, false).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tunnisteiden_suodatus() {
        assert_eq!(sallitut(&json!({ "Tmdb": "603", "Imdb": "tt0133093", "Muu": "x" })), Some(json!({ "Tmdb": "603", "Imdb": "tt0133093" })));
        assert_eq!(sallitut(&json!({ "Tmdb": "60a3" })), None);
        assert_eq!(sallitut(&json!({ "Tmdb": "0" })), None);
        assert_eq!(sallitut(&json!({ "Imdb": "tt" })), None);
        assert_eq!(sallitut(&json!({ "Imdb": "nm0000206" })), None);
        assert_eq!(sallitut(&json!({ "Tvdb": "81189" })), Some(json!({ "Tvdb": "81189" })));
        assert_eq!(sallitut(&json!("603")), None);
    }

    #[test]
    fn sama_kohde() {
        assert!(sama(&json!({ "Tmdb": "1", "Imdb": "tt1" }), &json!({ "Tmdb": "1" })));
        assert!(!sama(&json!({ "Tmdb": "1" }), &json!({ "Tmdb": "2", "Imdb": "tt1" })));
        // TMDb puuttuu toiselta: verrataan IMDb:llä.
        assert!(sama(&json!({ "Imdb": "tt9" }), &json!({ "Tmdb": "2", "Imdb": "tt9" })));
        assert!(!sama(&json!({}), &json!({ "Tmdb": "2" })));
    }

    #[test]
    fn hakusana_tunnisteena() {
        assert_eq!(tunniste_hakusanasta("tt0133093"), Some(("Imdb", "tt0133093".into())));
        assert_eq!(tunniste_hakusanasta("https://www.imdb.com/title/tt0133093/"), Some(("Imdb", "tt0133093".into())));
        assert_eq!(tunniste_hakusanasta("https://www.themoviedb.org/movie/603-the-matrix"), Some(("Tmdb", "603".into())));
        assert_eq!(tunniste_hakusanasta("https://www.themoviedb.org/tv/1399"), Some(("Tmdb", "1399".into())));
        assert_eq!(tunniste_hakusanasta("tmdb:603"), Some(("Tmdb", "603".into())));
        assert_eq!(tunniste_hakusanasta("Matrix"), None);
        assert_eq!(tunniste_hakusanasta("Seitsemän veljestä 1989"), None);
    }

    #[test]
    fn nimi_tiedostosta() {
        assert_eq!(nimi_polusta("/media/elokuvat/Snow.Queen.2020.1080p.mkv", "movie"), Some(("Snow Queen".into(), Some(2020))));
        assert_eq!(nimi_polusta("/media/elokuvat/Frozen (2013)/Frozen (2013) Bluray-1080p.mkv", "movie"), Some(("Frozen".into(), Some(2013))));
        assert_eq!(nimi_polusta("/media/elokuvat/Coraline/Coraline.mkv", "movie"), Some(("Coraline".into(), None)));
        assert_eq!(nimi_polusta("/media/sarjat/Siilo (2023)", "series"), Some(("Siilo".into(), Some(2023))));
        assert_eq!(nimi_polusta("/media/elokuvat/Kaksiosainen.1985.DVDRip.CD1-WAF.avi", "movie"), Some(("Kaksiosainen".into(), Some(1985))));
        assert_eq!(nimi_polusta("/media/elokuvat/2012 (2009)/2012.mkv", "movie"), Some(("2012".into(), Some(2009))));
        assert_eq!(nimi_polusta("/media/elokuvat/Blade.Runner.2049.2017.2160p.mkv", "movie"), Some(("Blade Runner 2049".into(), Some(2017))));
        assert_eq!(nimi_polusta("/media/elokuvat/1917.2019.1080p.mkv", "movie"), Some(("1917".into(), Some(2019))));
    }

    #[test]
    fn hakutulos() {
        let r = json!({
            "Name": "The Matrix", "ProductionYear": 1999, "ProviderIds": { "Tmdb": "603", "Imdb": "tt0133093" },
            "ImageUrl": "https://image.tmdb.org/t/p/original/abc123.jpg", "SearchProviderName": "TheMovieDb",
            "Overview": "Kuvaus."
        });
        let t = tulos(&r, &json!({ "Tmdb": "603" }), true).unwrap();
        assert_eq!(t["nimi"], "The Matrix");
        assert_eq!(t["vuosi"], 1999);
        assert_eq!(t["kuva"], "/img/tmdb/abc123.jpg?tag=t");
        assert_eq!(t["nykyinen"], true);
        assert_eq!(tulos(&r, &json!({}), false).unwrap()["kuva"], Value::Null);
        // Vuosi ensiesityksestä, vieras kuvaosoite pois.
        let r2 = json!({ "Name": "X", "PremiereDate": "2001-05-01T00:00:00Z", "ProviderIds": { "Tmdb": "9" }, "ImageUrl": "https://evil.example/x.jpg" });
        let t2 = tulos(&r2, &json!({}), true).unwrap();
        assert_eq!(t2["vuosi"], 2001);
        assert_eq!(t2["kuva"], Value::Null);
        assert!(tulos(&json!({ "Name": "Y", "ProviderIds": { "Muu": "1" } }), &json!({}), true).is_none());
    }

    #[test]
    fn toinen_tarjoaja_pois() {
        let a = json!({ "tunnisteet": { "Tmdb": "1", "Imdb": "tt1" } });
        let b = json!({ "tunnisteet": { "Imdb": "tt1" } });
        let c = json!({ "tunnisteet": { "Tmdb": "2" } });
        assert_eq!(karsi(vec![a.clone(), b, c.clone()].into_iter()), vec![a, c]);
    }

    #[test]
    fn viestit() {
        let m = viesti(false, "valmis", "Frozen (2010)", "Frozen (2013)", "Aino", "https://media.example/kohde/ab");
        assert!(m.plain.starts_with("Tunnistus korjattu: Frozen (2010) → Frozen (2013)"));
        let p = viesti(true, "valmis", "Frozen (2013)", "Frozen (2010)", "Helmi", "x");
        assert!(p.plain.starts_with("Tunnistuksen korjaus peruttu"));
        let e = viesti(false, "epaonnistui", "A <b>", "?", "N", "x");
        assert!(e.html.contains("A &lt;b&gt;"));
    }
}
