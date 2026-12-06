//! Kokoelmat omana näkymänään (1.2, päätös 3.12.2026).
//!
//! Kokoelma = TMDb-kokoelma (`ProviderIds.TmdbCollection`), sama kuin kohdesivun jatko-osarivillä
//! (beta.17): vähintään kaksi elokuvaa. Nimi, kuvaus ja kuvat TMDb:stä Seerrin kautta; ne haetaan
//! taustalla välimuistiin (ilman Seerriä nimeksi tulee kokoelman ensimmäinen elokuva). Profiilille
//! näytetään vain kokoelmat, joissa on vähintään kaksi sille näkyvää elokuvaa (ikärajat ja
//! kirjastot), ja saman elokuvan versiot lasketaan kerran.

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{Path, State},
};
use reqwest::Method;
use serde_json::{Value, json};
use tokio::sync::{Mutex, RwLock};

use crate::{
    auth::session::Viewer,
    error::{AppError, AppResult},
    media::{IMAGE_TYPES, LIST_FIELDS, call, map_item, uid},
    state::AppState,
    versiot::{self, norm},
};

const CHUNK: usize = 50;
const NAKYMA_TTL: Duration = Duration::from_secs(10 * 60);
const KUVAUS_MAX: usize = 1200;

#[derive(Clone, Debug, PartialEq)]
pub struct Tiedot {
    pub nimi: String,
    pub kuvaus: Option<String>,
    pub juliste: Option<String>,
    pub tausta: Option<String>,
}

/// TMDb-kokoelman tiedot (kokoelman id → tiedot; `None` = TMDb ei tunne).
static TIEDOT: LazyLock<RwLock<HashMap<String, Option<Tiedot>>>> = LazyLock::new(Default::default);

struct Kokoelma {
    id: String,
    /// Profiilille näkyvät elokuvat (käyttöliittymän muodossa), vanhin ensin.
    jasenet: Vec<Value>,
}

/// Profiilin näkymä: (koottu, versioiden sukupolvi, kokoelmat).
type Nakyma = (Instant, u64, Arc<Vec<Kokoelma>>);
static NAKYMAT: LazyLock<Mutex<HashMap<String, Nakyma>>> = LazyLock::new(Default::default);

/// TMDb-kuvan tiedostonimi polusta `/abc.jpg` (näytetään ytimen kautta `/img/tmdb/`).
fn tmdb_kuva(polku: Option<&str>) -> Option<String> {
    let f = polku?.trim_start_matches('/');
    crate::seerr::valid_image_file(f).then(|| format!("/img/tmdb/{f}?tag=t"))
}

/// Seerrin `/api/v1/collection/{id}` -vastauksesta.
pub fn tiedot_seerrista(v: &Value) -> Option<Tiedot> {
    let nimi = v.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())?;
    Some(Tiedot {
        nimi: nimi.to_string(),
        kuvaus: v
            .get("overview")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(KUVAUS_MAX).collect()),
        juliste: tmdb_kuva(v.get("posterPath").and_then(Value::as_str)),
        tausta: tmdb_kuva(v.get("backdropPath").and_then(Value::as_str)),
    })
}

fn vuodet(jasenet: &[Value]) -> Option<String> {
    let mut y: Vec<i64> = jasenet.iter().filter_map(|i| i.get("year").and_then(Value::as_i64)).collect();
    y.sort_unstable();
    match (y.first(), y.last()) {
        (Some(a), Some(b)) if a == b => Some(a.to_string()),
        (Some(a), Some(b)) => Some(format!("{a}–{b}")),
        _ => None,
    }
}

/// Kokoelman kortti tai otsikko: TMDb-tiedot, muuten ensimmäisen elokuvan nimi ja juliste.
fn kortti(k: &Kokoelma, t: Option<&Tiedot>) -> Value {
    let eka = k.jasenet.first();
    let nimi = t.map(|t| t.nimi.clone()).or_else(|| eka.and_then(|i| i.get("name")).and_then(Value::as_str).map(str::to_string));
    let juliste = t
        .and_then(|t| t.juliste.clone())
        .map(Value::from)
        .or_else(|| eka.and_then(|i| i.get("images")).and_then(|im| im.get("poster")).cloned())
        .unwrap_or(Value::Null);
    json!({
        "id": k.id,
        "name": nimi,
        "poster": juliste,
        "count": k.jasenet.len(),
        "years": vuodet(&k.jasenet),
    })
}

async fn nakyma(state: &AppState, v: &Viewer) -> Arc<Vec<Kokoelma>> {
    let idx = state.versions.index().await;
    if idx.collections.is_empty() {
        return Arc::new(Vec::new());
    }
    let avain = format!("{}:{}", v.jf.user_id, v.profile.kind);
    if let Some((tehty, sukupolvi, k)) = NAKYMAT.lock().await.get(&avain) {
        if *sukupolvi == idx.generation && tehty.elapsed() < NAKYMA_TTL {
            return k.clone();
        }
    }
    let (vidx, vview) = state.versions.view(state, v).await;
    let ids: Vec<&String> = idx.collections.values().flatten().collect();
    let mut ryhmat: HashMap<String, Vec<Value>> = HashMap::new();
    for chunk in ids.chunks(CHUNK) {
        let q = vec![
            uid(v),
            ("ids", chunk.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(",")),
            ("fields", LIST_FIELDS.to_string()),
            ("enableUserData", "true".to_string()),
            ("imageTypeLimit", "1".to_string()),
            ("enableImageTypes", IMAGE_TYPES.to_string()),
        ];
        match call(state, v, Method::GET, "/Items", &q, None).await {
            Ok(r) => {
                for i in r.get("Items").and_then(Value::as_array).into_iter().flatten() {
                    let Some(c) = i.get("Id").and_then(Value::as_str).and_then(|id| idx.collection_of.get(&norm(id))) else {
                        continue;
                    };
                    ryhmat.entry(c.clone()).or_default().push(map_item(i));
                }
            }
            Err(e) => {
                tracing::warn!(virhe = %e, "kokoelmien näkyvyyttä ei saatu tarkistettua");
                return Arc::new(Vec::new());
            }
        }
    }
    let mut out: Vec<Kokoelma> = ryhmat
        .into_iter()
        .filter_map(|(id, jasenet)| {
            let mut jasenet = versiot::dedupe(jasenet, &vidx, &vview, true);
            jasenet.sort_by_key(|i| (i["year"].as_i64().unwrap_or(i64::MAX), i["name"].as_str().unwrap_or("").to_string()));
            (jasenet.len() >= 2).then_some(Kokoelma { id, jasenet })
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    let out = Arc::new(out);
    NAKYMAT.lock().await.insert(avain, (Instant::now(), idx.generation, out.clone()));
    out
}

/// `GET /api/kokoelmat`: profiilille näkyvät kokoelmat nimen mukaan.
pub async fn lista(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    let kaikki = nakyma(&state, &v).await;
    let tiedot = TIEDOT.read().await;
    let mut kortit: Vec<Value> = kaikki.iter().map(|k| kortti(k, tiedot.get(&k.id).and_then(Option::as_ref))).collect();
    kortit.sort_by_key(|k| k["name"].as_str().unwrap_or("").to_lowercase());
    Ok(Json(json!({ "kokoelmat": kortit })))
}

/// `GET /api/kokoelmat/{id}`: kokoelman tiedot ja profiilille näkyvät elokuvat julkaisujärjestyksessä.
pub async fn kokoelma(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    if id.is_empty() || id.len() > 10 || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(AppError::BadRequest("virheellinen kokoelma".into()));
    }
    let kaikki = nakyma(&state, &v).await;
    let k = kaikki.iter().find(|k| k.id == id).ok_or(AppError::NotFound)?;
    let tiedot = TIEDOT.read().await;
    let t = tiedot.get(&id).and_then(Option::as_ref);
    let mut out = kortti(k, t);
    out["overview"] = json!(t.and_then(|t| t.kuvaus.clone()));
    out["backdrop"] = t
        .and_then(|t| t.tausta.clone())
        .map(Value::from)
        .or_else(|| k.jasenet.iter().find_map(|i| i.get("images").and_then(|im| im.get("backdrop")).filter(|b| !b.is_null()).cloned()))
        .unwrap_or(Value::Null);
    out["items"] = json!(k.jasenet);
    Ok(Json(out))
}

/// Taustatehtävä: puuttuvat kokoelmien nimet ja kuvat TMDb:stä (Seerr), kun versiot on koottu.
pub async fn run(state: AppState) {
    // Deplex: Seerr voidaan kytkeä ylläpidosta myöhemmin, joten tehtävä odottaa sitä eikä lopu.
    let mut nahty = 0u64;
    let mut tauko = Duration::from_secs(10);
    loop {
        if state.seerr.is_none() {
            tokio::time::sleep(Duration::from_secs(60)).await;
            continue;
        }
        let idx = state.versions.index().await;
        if idx.generation != nahty && !idx.collections.is_empty() {
            nahty = idx.generation;
            let puuttuvat: Vec<String> = {
                let t = TIEDOT.read().await;
                idx.collections.keys().filter(|c| !t.contains_key(*c)).cloned().collect()
            };
            let (mut haettu, mut puuttuu) = (0, 0);
            for c in puuttuvat {
                let (Some(s), Ok(n)) = (state.seerr.get(), c.parse::<u32>()) else { continue };
                match s.collection_raw(n).await {
                    Ok(v) => {
                        let t = v.as_ref().and_then(tiedot_seerrista);
                        if t.is_some() { haettu += 1 } else { puuttuu += 1 }
                        // Puuttuvaa ei kysytä uudelleen ennen ytimen uudelleenkäynnistystä: nimeksi ensimmäinen elokuva.
                        TIEDOT.write().await.insert(c, t);
                    }
                    Err(e) => {
                        tracing::debug!(virhe = %e, kokoelma = %c, "kokoelman tietoja ei saatu");
                        // Seerr ei vastaa: yritetään uudelleen viiden minuutin kuluttua.
                        nahty = 0;
                        tauko = Duration::from_secs(300);
                        break;
                    }
                }
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
            if haettu + puuttuu > 0 {
                tracing::info!(kokoelmia = haettu, ei_tietoja = puuttuu, "kokoelmien tiedot haettu");
            }
        }
        // Kevyt tarkistus (vain versioiden sukupolvi): uudet kokoelmat näkyvät pian koonnin jälkeen.
        tokio::time::sleep(tauko).await;
        tauko = Duration::from_secs(10);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seerrin_tiedot() {
        let t = tiedot_seerrista(&json!({ "name": "Itse ilkimys -kokoelma", "overview": "Kuvaus.", "posterPath": "/abc1.jpg", "backdropPath": "/../x" }))
            .unwrap();
        assert_eq!(t.nimi, "Itse ilkimys -kokoelma");
        assert_eq!(t.juliste.as_deref(), Some("/img/tmdb/abc1.jpg?tag=t"));
        assert_eq!(t.tausta, None);
        assert_eq!(tiedot_seerrista(&json!({ "name": " " })), None);
    }

    #[test]
    fn kortti_ilman_tmdb_tietoja() {
        let k = Kokoelma {
            id: "10".into(),
            jasenet: vec![
                json!({ "name": "Osa 1", "year": 2001, "images": { "poster": "/img/a/Primary?tag=1" } }),
                json!({ "name": "Osa 2", "year": 2004 }),
            ],
        };
        let j = kortti(&k, None);
        assert_eq!(j["name"], "Osa 1");
        assert_eq!(j["poster"], "/img/a/Primary?tag=1");
        assert_eq!(j["count"], 2);
        assert_eq!(j["years"], "2001–2004");
        let t = Tiedot { nimi: "Sarja".into(), kuvaus: None, juliste: Some("/img/tmdb/p.jpg?tag=t".into()), tausta: None };
        assert_eq!(kortti(&k, Some(&t))["poster"], "/img/tmdb/p.jpg?tag=t");
    }
}
