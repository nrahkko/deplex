//! Tekoäly, osa A (0.38.0): merkityshaku paikallisella upotusmallilla.
//!
//! **Valinnainen kaikilla tasoilla** (päätös 15.12.2026):
//! - **Asennus:** tekoälyä ei asenneta valmiiksi. Ylläpitäjä lisää sen asentajalla (`--ai on`) tai
//!   `compose.ai.yaml`-lisätiedostolla; silloin ydin saa `DEPLEX_AI_URL`:n. Ilman sitä tekoälyä ei ole, eikä
//!   käyttöliittymässä näy siitä mitään paitsi ylläpidon ohjeet sen lisäämiseen.
//! - **Poisto:** kun tekoäly poistetaan (`--ai off` tai lisätiedosto pois), ydin poistaa käynnistyessään kaikki
//!   tekoälyn tiedot kannasta (hakemisto `ai_upotus`). Asentaja poistaa kontin ja mallin levyltä.
//! - **Ylläpito:** merkityshaku päälle tai pois koko palvelimelta (`jarjestelma_asetus`, ryhmä `tekoaly`).
//! - **Profiili:** jokainen profiili voi kytkeä tekoälyn pois itseltään (`profile_tekoaly`).
//!
//! Malli (`deplex-ai`, llama.cpp + bge-m3) on sisäverkossa ilman pääsyä internetiin: mikään ei lähde palvelimelta.
//! Rajapinta on OpenAI-yhteensopiva `/v1/embeddings`, joten oma palvelin (llama.cpp, Ollama, LM Studio) käy myös.
//!
//! **Rajaukset:** hakemisto sisältää elokuvat ja sarjat kaikista jaetuista kirjastoista (ei yksityisiä kirjastoja).
//! Osumat haetaan Jellyfinistä *profiilin omalla käyttäjällä*, joten ikärajat ja kirjasto-oikeudet rajaavat ne
//! samoin kuin tavallisessa haussa. Malli ei koskaan päätä, mitä profiili saa nähdä.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use axum::{
    extract::{Query, State},
    http::StatusCode,
    Json,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::sync::Notify;

use crate::auth::session::{AdminAuth, Auth, Viewer};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// Erä upotuksia yhdellä kutsulla.
const ERA: usize = 16;
/// Kohteen teksti mallille enintään näin monta merkkiä, juoni siitä enintään `JUONI`.
const MAX_TEKSTI: usize = 800;
const JUONI: usize = 600;
/// Hausta palautetaan enintään näin monta osumaa.
const OSUMIA: usize = 20;

fn env(nimi: &str) -> Option<String> {
    std::env::var(nimi).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// Mallipalvelimen osoite (`DEPLEX_AI_URL`); `None` = tekoäly ei asennettu.
pub fn osoite() -> Option<String> {
    env("DEPLEX_AI_URL").map(|u| u.trim_end_matches('/').to_string())
}

/// Mallin nimi: tallennetaan upotusten rinnalle, jotta mallin vaihto rakentaa hakemiston uudelleen.
fn malli() -> String {
    env("DEPLEX_AI_MODEL").unwrap_or_else(|| "bge-m3".into())
}

#[derive(Default, Clone)]
struct Tila {
    tavoitettavissa: bool,
    tarkistettu: Option<time::OffsetDateTime>,
    virhe: Option<String>,
    kohteita: usize,
    valmiina: usize,
    kaynnissa: bool,
    rakennettu: Option<time::OffsetDateTime>,
    haku: bool,
}

struct Kohde {
    id: String,
    v: Box<[i8]>,
}

#[derive(Default)]
struct Yhteinen {
    tila: RwLock<Tila>,
    indeksi: RwLock<Vec<Kohde>>,
    herata: Notify,
}

fn y() -> &'static Yhteinen {
    static Y: OnceLock<Yhteinen> = OnceLock::new();
    Y.get_or_init(Yhteinen::default)
}

fn http() -> &'static reqwest::Client {
    static H: OnceLock<reqwest::Client> = OnceLock::new();
    H.get_or_init(|| reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(60)).build().expect("http-asiakas"))
}

// ------------------------------------------------------------ vektorit

fn normalisoi(v: &mut [f32]) {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        for x in v.iter_mut() {
            *x /= n;
        }
    }
}

/// Normalisoitu vektori 8-bittisiksi (×127): neljäsosa tilasta, haun tarkkuus riittää järjestykseen.
fn kvantisoi(v: &[f32]) -> Box<[i8]> {
    v.iter().map(|x| (x * 127.0).round().clamp(-127.0, 127.0) as i8).collect()
}

fn pistetulo(a: &[i8], b: &[i8]) -> f32 {
    let s: i32 = a.iter().zip(b).map(|(x, y)| i32::from(*x) * i32::from(*y)).sum();
    s as f32 / (127.0 * 127.0)
}

/// Upotukset mallipalvelimelta (OpenAI-yhteensopiva `/v1/embeddings`).
async fn upota(url: &str, tekstit: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
    let r = http().post(format!("{url}/v1/embeddings")).json(&json!({ "input": tekstit, "model": malli() })).send().await?;
    if !r.status().is_success() {
        anyhow::bail!("mallipalvelin vastasi {}", r.status());
    }
    let mut d: Value = r.json().await?;
    let mut data = d["data"].take().as_array().cloned().unwrap_or_default();
    data.sort_by_key(|x| x["index"].as_u64().unwrap_or(0));
    let ulos: Vec<Vec<f32>> = data
        .iter()
        .map(|x| x["embedding"].as_array().map(|a| a.iter().filter_map(Value::as_f64).map(|f| f as f32).collect()).unwrap_or_default())
        .collect();
    if ulos.len() != tekstit.len() || ulos.iter().any(Vec::is_empty) {
        anyhow::bail!("mallipalvelin palautti {} upotusta {} tekstille", ulos.len(), tekstit.len());
    }
    Ok(ulos)
}

/// Kohteen kuvaus mallille: nimi, vuosi, alkuperäinen nimi, lajityypit, juonen alku ja muutama tekijä.
/// 0.38.1: lyhyempi (enintään noin 800 merkkiä) ja juoni ennen tekijöitä: mallin työ kasvaa tekstin pituuden mukana,
/// ja pienellä palvelimella pitkät tekstit hidastivat ensimmäistä hakemistoa (noin yksi nimike sekunnissa).
pub fn teksti(i: &Value) -> String {
    let mut s = String::new();
    s.push_str(i["Name"].as_str().unwrap_or_default());
    if let Some(v) = i["ProductionYear"].as_u64() {
        s.push_str(&format!(" ({v})"));
    }
    s.push('.');
    if let Some(o) = i["OriginalTitle"].as_str().filter(|o| Some(*o) != i["Name"].as_str()) {
        s.push_str(&format!(" {o}."));
    }
    let lista = |k: &str| -> Vec<String> {
        i[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().or_else(|| x["Name"].as_str())).map(str::to_string).collect()
    };
    let lajit = lista("Genres");
    if !lajit.is_empty() {
        s.push_str(&format!(" {}.", lajit.join(", ")));
    }
    if let Some(o) = i["Overview"].as_str().map(str::trim).filter(|o| !o.is_empty()) {
        s.push(' ');
        s.push_str(&lyhenna(o, JUONI));
    }
    let tekijat: Vec<String> = lista("People").into_iter().take(4).collect();
    if !tekijat.is_empty() {
        s.push_str(&format!(" {}.", tekijat.join(", ")));
    }
    s.chars().take(MAX_TEKSTI).collect()
}

/// Enintään `max` merkkiä, katkaistuna virkkeen tai sanan rajalta.
fn lyhenna(t: &str, max: usize) -> String {
    if t.chars().count() <= max {
        return t.to_string();
    }
    let alku: String = t.chars().take(max).collect();
    if let Some(i) = alku.rfind(['.', '!', '?']).filter(|i| *i > max / 2) {
        return alku[..=i].to_string();
    }
    match alku.rfind(' ') {
        Some(i) => format!("{}…", &alku[..i]),
        None => alku,
    }
}

// ------------------------------------------------------------ asetukset

async fn haku_paalla(state: &AppState) -> bool {
    sqlx::query_scalar::<_, Option<bool>>("select (arvo->>'haku')::boolean from jarjestelma_asetus where ryhma = 'tekoaly'")
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .flatten()
        .unwrap_or(true)
}

async fn profiili_paalla(state: &AppState, profile_id: uuid::Uuid) -> bool {
    sqlx::query_scalar::<_, bool>("select kaytossa from profile_tekoaly where profile_id = $1")
        .bind(profile_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .unwrap_or(true)
}

/// `/api/me`:n `ai`-osa: asennettu, profiilin oma valinta ja onko merkityshaku käytössä tälle profiilille.
pub async fn me_json(state: &AppState, profile_id: Option<uuid::Uuid>) -> Value {
    if osoite().is_none() {
        return json!({ "installed": false });
    }
    let palvelin = y().tila.read().unwrap().haku;
    let oma = match profile_id {
        Some(p) => profiili_paalla(state, p).await,
        None => false,
    };
    json!({ "installed": true, "profileOn": oma, "search": palvelin && oma })
}

// ------------------------------------------------------------ hakemisto

/// Käynnistyksessä. Ilman tekoälyä poistetaan sen tiedot; muuten rakennetaan hakemisto taustalla.
pub async fn kaynnista(state: AppState) {
    let Some(url) = osoite() else {
        match sqlx::query("delete from ai_upotus").execute(&state.db).await {
            Ok(r) if r.rows_affected() > 0 => {
                tracing::info!(poistettu = r.rows_affected(), "tekoäly ei ole asennettu: sen hakemisto poistettiin kannasta")
            }
            Ok(_) => {}
            Err(e) => tracing::warn!(virhe = %e, "tekoälyn tietoja ei voitu poistaa"),
        }
        return;
    };
    y().tila.write().unwrap().haku = haku_paalla(&state).await;
    lataa_muistiin(&state).await;
    let valein = env("DEPLEX_AI_INDEX_S").and_then(|s| s.parse::<u64>().ok()).unwrap_or(900).max(2);
    tokio::spawn(async move {
        loop {
            let terve = http().get(format!("{url}/health")).timeout(Duration::from_secs(5)).send().await.is_ok_and(|r| r.status().is_success());
            {
                let mut t = y().tila.write().unwrap();
                t.tavoitettavissa = terve;
                t.tarkistettu = Some(time::OffsetDateTime::now_utc());
            }
            let jf_valmis = state.jf.status().await.ready;
            if terve && jf_valmis && y().tila.read().unwrap().haku {
                if let Err(e) = rakenna(&state, &url).await {
                    tracing::warn!(virhe = %e, "tekoälyn hakemiston päivitys keskeytyi");
                    y().tila.write().unwrap().virhe = Some(e.to_string());
                }
            }
            // Mallipalvelin käynnistyy tai lataa mallia: tarkistetaan pian uudelleen.
            let odota = if terve && jf_valmis { valein } else { 15.min(valein) };
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(odota)) => {}
                _ = y().herata.notified() => {}
            }
        }
    });
}

async fn lataa_muistiin(state: &AppState) {
    let rivit: Vec<(String, Vec<u8>)> = sqlx::query_as("select item_id, vektori from ai_upotus where malli = $1")
        .bind(malli())
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
    let kohteet: Vec<Kohde> = rivit.into_iter().map(|(id, v)| Kohde { id, v: v.into_iter().map(|b| b as i8).collect() }).collect();
    let n = kohteet.len();
    *y().indeksi.write().unwrap() = kohteet;
    let mut t = y().tila.write().unwrap();
    t.valmiina = n;
}

/// Elokuvat ja sarjat jaetuista kirjastoista; muuttuneet (teksti tai malli) upotetaan, poistuneet poistetaan.
async fn rakenna(state: &AppState, url: &str) -> anyhow::Result<()> {
    y().tila.write().unwrap().kaynnissa = true;
    let tulos = rakenna_sisalto(state, url).await;
    let mut t = y().tila.write().unwrap();
    t.kaynnissa = false;
    if tulos.is_ok() {
        t.virhe = None;
        t.rakennettu = Some(time::OffsetDateTime::now_utc());
    }
    tulos
}

async fn rakenna_sisalto(state: &AppState, url: &str) -> anyhow::Result<()> {
    let yksityiset = crate::kirjastot::lue(state).await.map(|n| n.yksityiset).unwrap_or_default();
    let mut kohteet: Vec<(String, String)> = Vec::new();
    for f in state.jf.virtual_folders().await? {
        let Some(kirjasto) = f["ItemId"].as_str() else { continue };
        if yksityiset.contains(kirjasto) {
            continue;
        }
        let tyyppi = match f["CollectionType"].as_str() {
            Some("movies") => "Movie",
            Some("tvshows") => "Series",
            _ => continue,
        };
        for sivu in 0..400u32 {
            let q = [
                ("parentId", kirjasto.to_string()),
                ("recursive", "true".into()),
                ("includeItemTypes", tyyppi.into()),
                ("fields", "Overview,Genres,People,Tags,OriginalTitle,ProductionYear".into()),
                ("enableImages", "false".into()),
                ("enableUserData", "false".into()),
                ("enableTotalRecordCount", "false".into()),
                ("sortBy", "SortName".into()),
                ("startIndex", (sivu * 200).to_string()),
                ("limit", "200".into()),
            ];
            let r = state.jf.admin(Method::GET, "/Items", &q, None).await?;
            let items = r["Items"].as_array().cloned().unwrap_or_default();
            for i in &items {
                if let Some(id) = i["Id"].as_str() {
                    kohteet.push((id.to_string(), teksti(i)));
                }
            }
            if items.len() < 200 {
                break;
            }
        }
    }
    kohteet.sort_by(|a, b| a.0.cmp(&b.0));
    kohteet.dedup_by(|a, b| a.0 == b.0);
    let malli = malli();
    let vanhat: HashMap<String, (String, Vec<u8>)> =
        sqlx::query_as::<_, (String, String, Vec<u8>)>("select item_id, malli, tiiviste from ai_upotus").fetch_all(&state.db).await?.into_iter().map(|(i, m, t)| (i, (m, t))).collect();
    let uudet: Vec<(String, String, Vec<u8>)> = kohteet
        .iter()
        .filter_map(|(id, t)| {
            let tiiviste = Sha256::digest(t.as_bytes()).to_vec();
            match vanhat.get(id) {
                Some((m, h)) if *m == malli && *h == tiiviste => None,
                _ => Some((id.clone(), t.clone(), tiiviste)),
            }
        })
        .collect();
    {
        let mut t = y().tila.write().unwrap();
        t.kohteita = kohteet.len();
        t.valmiina = kohteet.len() - uudet.len();
    }
    // Poistuneet kohteet pois.
    let nyt: Vec<String> = kohteet.iter().map(|(i, _)| i.clone()).collect();
    let poistettu = sqlx::query("delete from ai_upotus where not (item_id = any($1))").bind(&nyt).execute(&state.db).await?.rows_affected();
    if !uudet.is_empty() {
        tracing::info!(uusia = uudet.len(), yhteensa = kohteet.len(), "tekoäly: hakemistoa päivitetään");
    }
    for era in uudet.chunks(ERA) {
        if !y().tila.read().unwrap().haku {
            break;
        }
        let tekstit: Vec<String> = era.iter().map(|(_, t, _)| t.clone()).collect();
        let vektorit = upota(url, &tekstit).await?;
        let mut valmiit: Vec<Kohde> = Vec::with_capacity(era.len());
        for ((id, _, tiiviste), mut v) in era.iter().zip(vektorit) {
            normalisoi(&mut v);
            let k = kvantisoi(&v);
            let q: Vec<u8> = k.iter().map(|b| *b as u8).collect();
            valmiit.push(Kohde { id: id.clone(), v: k });
            sqlx::query(
                "insert into ai_upotus (item_id, malli, tiiviste, vektori) values ($1, $2, $3, $4)
                 on conflict (item_id) do update set malli = excluded.malli, tiiviste = excluded.tiiviste,
                     vektori = excluded.vektori, paivitetty = now()",
            )
            .bind(id)
            .bind(&malli)
            .bind(tiiviste)
            .bind(q)
            .execute(&state.db)
            .await?;
        }
        // 0.38.1: valmiit kohteet hakuun heti, ei vasta koko hakemiston jälkeen (ensimmäinen kerta voi kestää kauan).
        {
            let mut ind = y().indeksi.write().unwrap();
            for k in valmiit {
                match ind.iter_mut().find(|x| x.id == k.id) {
                    Some(x) => x.v = k.v,
                    None => ind.push(k),
                }
            }
        }
        y().tila.write().unwrap().valmiina += era.len();
    }
    if !uudet.is_empty() || poistettu > 0 {
        lataa_muistiin(state).await;
        tracing::info!(kohteita = kohteet.len(), "tekoäly: hakemisto valmis");
    }
    let mut t = y().tila.write().unwrap();
    t.valmiina = y().indeksi.read().unwrap().len();
    Ok(())
}

// ------------------------------------------------------------ haku

/// 0.39.0: merkityksen mukaan lähimmät kohteet (tunnisteet) kielimallin vinkkeihin. `None`, jos merkityshaku ei ole
/// käytössä tai mallipalvelin ei vastaa; profiilin rajaukset tehdään kutsujassa (Jellyfin profiilin käyttäjällä).
pub async fn lahimmat(teksti: &str, montako: usize) -> Option<Vec<String>> {
    let url = osoite()?;
    if !y().tila.read().unwrap().haku || y().indeksi.read().unwrap().is_empty() {
        return None;
    }
    let mut v = upota(&url, &[teksti.to_string()]).await.ok()?.remove(0);
    normalisoi(&mut v);
    let q = kvantisoi(&v);
    let mut p: Vec<(f32, String)> = y().indeksi.read().unwrap().iter().filter(|k| k.v.len() == q.len()).map(|k| (pistetulo(&k.v, &q), k.id.clone())).collect();
    p.sort_by(|a, b| b.0.total_cmp(&a.0));
    Some(p.into_iter().take(montako).map(|(_, i)| i).collect())
}


#[derive(Deserialize)]
pub struct Hakukysely {
    q: String,
}

/// `GET /api/haku/merkitys?q=`: merkityksen mukaan lähimmät elokuvat ja sarjat, profiilin näkymän rajaamina.
pub async fn hae(State(state): State<AppState>, v: Viewer, Query(h): Query<Hakukysely>) -> AppResult<Json<Value>> {
    let ei = || Ok(Json(json!({ "enabled": false, "items": [] })));
    let Some(url) = osoite() else { return ei() };
    if !y().tila.read().unwrap().haku || !profiili_paalla(&state, v.profile.id).await {
        return ei();
    }
    let q = h.q.trim();
    if q.chars().count() < 3 {
        return Ok(Json(json!({ "enabled": true, "items": [] })));
    }
    if q.chars().count() > 200 {
        return Err(AppError::BadRequest("hakusana on liian pitkä".into()));
    }
    if y().indeksi.read().unwrap().is_empty() {
        return Ok(Json(json!({ "enabled": true, "items": [], "indexing": true })));
    }
    let mut vektori = match upota(&url, &[q.to_string()]).await {
        Ok(mut v) => v.remove(0),
        Err(e) => {
            tracing::warn!(virhe = %e, "tekoälyhaku: mallipalvelin ei vastannut");
            return Ok(Json(json!({ "enabled": true, "items": [], "unavailable": true })));
        }
    };
    normalisoi(&mut vektori);
    let kysely = kvantisoi(&vektori);
    let mut pisteet: Vec<(f32, String)> = {
        let ind = y().indeksi.read().unwrap();
        ind.iter().filter(|k| k.v.len() == kysely.len()).map(|k| (pistetulo(&k.v, &kysely), k.id.clone())).collect()
    };
    pisteet.sort_by(|a, b| b.0.total_cmp(&a.0));
    // Kärjestä enintään 0,15 heikommat ja vähintään 0,3: kaukaiset osumat eivät auta.
    let karki = pisteet.first().map_or(0.0, |p| p.0);
    let ehdokkaat: Vec<(f32, String)> = pisteet.into_iter().take(60).filter(|(p, _)| *p >= 0.3 && *p >= karki - 0.15).collect();
    if ehdokkaat.is_empty() {
        return Ok(Json(json!({ "enabled": true, "items": [] })));
    }
    // Profiilin omalla Jellyfin-käyttäjällä: ikärajat ja kirjasto-oikeudet rajaavat osumat.
    let ids = ehdokkaat.iter().map(|(_, i)| i.as_str()).collect::<Vec<_>>().join(",");
    let kysely = [
        crate::media::uid(&v),
        ("ids", ids),
        ("fields", crate::media::LIST_FIELDS.into()),
        ("enableUserData", "true".into()),
        ("imageTypeLimit", "1".into()),
        ("enableImageTypes", crate::media::IMAGE_TYPES.into()),
    ];
    let r = crate::media::call(&state, &v, Method::GET, "/Items", &kysely, None).await?;
    let mut nakyvat: HashMap<String, Value> = crate::media::items_of(&r).into_iter().filter_map(|i| i["id"].as_str().map(|s| (s.to_string(), i.clone()))).collect();
    let mut items: Vec<Value> = Vec::new();
    for (p, id) in &ehdokkaat {
        if let Some(mut i) = nakyvat.remove(id) {
            i["score"] = json!((p * 1000.0).round() / 1000.0);
            items.push(i);
        }
        if items.len() >= OSUMIA {
            break;
        }
    }
    let (vidx, vview) = state.versions.view(&state, &v).await;
    Ok(Json(json!({ "enabled": true, "items": crate::versiot::dedupe(items, &vidx, &vview, true) })))
}

// ------------------------------------------------------------ profiili ja ylläpito

#[derive(Deserialize)]
pub struct ProfiiliValinta {
    kaytossa: bool,
}

/// `PUT /api/me/tekoaly`: profiilin oma valinta (ei vaadi PIN-koodia).
pub async fn aseta_profiili(State(state): State<AppState>, auth: Auth, Json(b): Json<ProfiiliValinta>) -> AppResult<StatusCode> {
    let p = auth.profile.clone().ok_or(AppError::ProfileRequired)?;
    sqlx::query(
        "insert into profile_tekoaly (profile_id, kaytossa) values ($1, $2)
         on conflict (profile_id) do update set kaytossa = excluded.kaytossa, paivitetty = now()",
    )
    .bind(p.id)
    .bind(b.kaytossa)
    .execute(&state.db)
    .await
    .map_err(|e| AppError::Internal(e.into()))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Ylläpidon komennot tekoälyn lisäämiseen ja poistamiseen (asennustavan mukaan ensin).
fn komennot(paalle: bool) -> Value {
    let arvo = if paalle { "on" } else { "off" };
    let tapa = env("DEPLEX_INSTALL_METHOD");
    let kansio = env("DEPLEX_INSTALL_DIR");
    let mut k = crate::paivitykset::asennuskomennot(env!("CARGO_PKG_VERSION"), kansio.as_deref(), &format!("--ai {arvo}"), &format!("-AI {arvo}"));
    if let Some(t) = tapa {
        if let Some(a) = k.as_array_mut() {
            a.sort_by_key(|c| c["method"].as_str() != Some(t.as_str()));
        }
    }
    k
}

pub async fn admin_tila(State(state): State<AppState>, AdminAuth(_a): AdminAuth) -> AppResult<Json<Value>> {
    let Some(url) = osoite() else {
        return Ok(Json(json!({ "installed": false, "add": komennot(true) })));
    };
    let t = y().tila.read().unwrap().clone();
    let profiileja_pois: i64 = sqlx::query_scalar("select count(*) from profile_tekoaly where not kaytossa").fetch_one(&state.db).await.unwrap_or(0);
    let rfc = |t: Option<time::OffsetDateTime>| t.and_then(|t| t.format(&time::format_description::well_known::Rfc3339).ok());
    // 0.38.2: mallin latauksen virhe (compose.ai.yaml:n latausvaihe kirjoittaa sen taltioon).
    let mallivirhe = match env("DEPLEX_AI_MODEL_DIR") {
        Some(d) => tokio::fs::read_to_string(std::path::Path::new(&d).join("VIRHE")).await.ok().map(|s| s.trim().chars().take(500).collect::<String>()).filter(|s| !s.is_empty()),
        None => None,
    };
    let sisainen = url.contains("deplex-ai:") || url.contains("127.0.0.1") || url.contains("localhost");
    Ok(Json(json!({
        "installed": true,
        "bundled": url.contains("deplex-ai:"),
        "local": sisainen,
        "model": malli(),
        "reachable": t.tavoitettavissa,
        "checkedAt": rfc(t.tarkistettu),
        "search": t.haku,
        "index": { "items": t.kohteita, "done": t.valmiina, "running": t.kaynnissa, "builtAt": rfc(t.rakennettu), "error": t.virhe },
        "profilesOff": profiileja_pois,
        "modelError": mallivirhe,
        "retry": komennot(true),
        "remove": komennot(false),
    })))
}

#[derive(Deserialize)]
pub struct AdminValinta {
    haku: bool,
}

pub async fn admin_aseta(State(state): State<AppState>, AdminAuth(a): AdminAuth, Json(b): Json<AdminValinta>) -> AppResult<StatusCode> {
    if osoite().is_none() {
        return Err(AppError::Conflict("tekoälyä ei ole asennettu"));
    }
    match &a.profile {
        Some(p) if p.is_owner() => {}
        _ => return Err(AppError::Forbidden("tekoälyn asetukset muutetaan pääprofiililla")),
    }
    sqlx::query(
        "insert into jarjestelma_asetus (ryhma, arvo) values ('tekoaly', $1)
         on conflict (ryhma) do update set arvo = excluded.arvo, paivitetty = now()",
    )
    .bind(json!({ "haku": b.haku }))
    .execute(&state.db)
    .await
    .map_err(|e| AppError::Internal(e.into()))?;
    y().tila.write().unwrap().haku = b.haku;
    if b.haku {
        y().herata.notify_one();
    }
    crate::db::audit(&state.db, Some(a.account.id), a.profile.as_ref().map(|p| p.id), "tekoaly_haku", json!({ "haku": b.haku })).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Hakemiston päivitys heti (esim. uusien elokuvien jälkeen).
pub async fn admin_rakenna(AdminAuth(_a): AdminAuth) -> AppResult<StatusCode> {
    if osoite().is_none() {
        return Err(AppError::Conflict("tekoälyä ei ole asennettu"));
    }
    y().herata.notify_one();
    Ok(StatusCode::ACCEPTED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kvantisointi_ja_pistetulo() {
        let mut a = vec![3.0, 4.0];
        normalisoi(&mut a);
        let q = kvantisoi(&a);
        assert_eq!(&*q, &[76, 102]);
        assert!((pistetulo(&q, &q) - 1.0).abs() < 0.02);
        let mut b = vec![-3.0, -4.0];
        normalisoi(&mut b);
        assert!((pistetulo(&q, &kvantisoi(&b)) + 1.0).abs() < 0.02);
    }

    #[test]
    fn kohteen_teksti() {
        let i = json!({
            "Name": "Revontulten yö", "ProductionYear": 2024, "OriginalTitle": "Northern Night",
            "Genres": ["Draama", "Luonto"], "People": [{"Name": "A"}, {"Name": "B"}], "Overview": " Juoni. "
        });
        assert_eq!(teksti(&i), "Revontulten yö (2024). Northern Night. Draama, Luonto. Juoni. A, B.");
        let pitka = json!({ "Name": "x", "Overview": "a".repeat(5000) });
        assert_eq!(teksti(&pitka).chars().count(), 3 + JUONI);
        let virkkeet = json!({ "Name": "x", "Overview": format!("{}. {}", "a".repeat(400), "b ".repeat(300)) });
        assert!(teksti(&virkkeet).ends_with(&format!("{}.", "a".repeat(10))), "{}", teksti(&virkkeet));
    }
}
