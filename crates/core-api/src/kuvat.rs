//! Kuvat (1.10, päätös 6.12.2026: B): Immichin kuvat Median sisällä.
//!
//! **Kuka näkee mitä.** Immichin ylläpitäjäkään ei näe muiden käyttäjien kuvia, joten jokainen tili käyttää omaa
//! Immich-avaintaan (vain lukuoikeudet), jonka tilin pääprofiili liittää asetuksissa. Avain tallennetaan kantaan
//! salattuna (`immich_avain`, ydinavaimen `at_rest`-johdannainen); selain ei koskaan näe sitä.
//!  - **Pääprofiili** näkee kaiken, minkä avain näkee: oma aikajana, muistot, albumit (omat ja jaetut) ja henkilöt.
//!  - **Muut profiilit** (aikuiset ja lapset) näkevät vain albumit, jotka pääprofiili on niille sallinut
//!    (`profile_kuva_albumi`). Ei henkilöitä eikä muistoja: kasvontunnistus erehtyy, albumi ei.
//!  - Ilman avainta Immich näkyy kuten ennen moduulikorttina (`DEPLEX_MODULES`), eikä Kuvat-osiota ole.
//!
//! **Selain ei puhu Immichille.** Ydin hakee listat ja välittää pikkukuvat, esikatselukuvat ja videot (Range),
//! kuten Jellyfinin kanssa. Jokainen välitetty kuva tarkistetaan: profiilille on annettu se listassa (muisti
//! 30 min), tai Immich vahvistaa sen (pääprofiili: kohde näkyy avaimella; muu profiili: kohde on sallitussa
//! albumissa). Lukittu kansio, piilotetut ja roskakorin kohteet eivät näy koskaan.
//!
//! Avaimen oikeudet tarkistetaan liitettäessä: vaaditut lukuoikeudet on oltava, eikä kirjoitus- tai
//! poisto-oikeuksia saa olla (`all` hylätään). Näin ytimen kautta ei voi muuttaa eikä poistaa mitään Immichissä.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
};
use futures_util::future::join_all;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::{
    auth::session::Auth,
    config::ImmichConfig,
    db::{self, Profile},
    error::{AppError, AppResult},
    state::AppState,
};

/// Avaimelta vaaditut oikeudet (Immich 3.4: `x-immich-permission`).
pub const VAADITUT: [&str; 6] = ["user.read", "asset.read", "asset.view", "album.read", "memory.read", "person.read"];
/// Etusivun rivillä kuvia enintään.
const RIVILLA: usize = 24;
/// Listan kautta annettu kuva kelpaa välitykseen näin kauan.
const ANNETTU: Duration = Duration::from_secs(30 * 60);
/// Immichin vahvistama (tai kieltämä) kohde muistetaan näin kauan.
const TARKISTETTU: Duration = Duration::from_secs(10 * 60);
/// Etusivun rivi muistetaan profiileittain näin kauan.
const RIVI_MUISTI: Duration = Duration::from_secs(120);
/// Etusivu ei odota Immichiä tätä kauemmin.
const RIVI_AIKARAJA: Duration = Duration::from_millis(2500);
/// Profiilille sallittuja albumeita enintään.
pub const MAX_ALBUMIT: usize = 50;
/// Annettujen kuvien muisti profiilia kohden (ylitys tyhjentää vanhimman puolen).
const ANNETUT_MAX: usize = 50_000;
/// Pikku- ja esikatselukuvan enimmäiskoko.
const KUVA_MAX: u64 = 25 * 1024 * 1024;

/// Tilin avain (purettu muistiin; ei koskaan lokiin eikä vastaukseen).
#[derive(Clone)]
pub struct Tili {
    avain: String,
    pub kayttaja: String,
    pub nimi: String,
}

impl std::fmt::Debug for Tili {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tili").field("kayttaja", &self.kayttaja).field("nimi", &self.nimi).finish_non_exhaustive()
    }
}

/// Mitä profiili saa nähdä.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Nakyma {
    /// Pääprofiili: kaikki, minkä avain näkee.
    Kaikki,
    /// Muu profiili: vain nämä albumit (ei tyhjä).
    Albumit(Vec<String>),
}

pub struct Immich {
    http: reqwest::Client,
    virta: reqwest::Client,
    base: String,
    julkinen: String,
    tilit: Mutex<HashMap<Uuid, Option<Arc<Tili>>>>,
    annetut: Mutex<HashMap<Uuid, (Instant, HashSet<String>)>>,
    tarkistetut: Mutex<HashMap<(Uuid, String), (Instant, bool)>>,
    rivit: Mutex<HashMap<Uuid, (Instant, Value)>>,
}

impl Immich {
    pub fn new(cfg: &ImmichConfig) -> anyhow::Result<Self> {
        let ua = concat!("deplex/", env!("CARGO_PKG_VERSION"));
        let http = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(ua)
            .build()?;
        let virta = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(ua)
            .build()?;
        Ok(Self {
            http,
            virta,
            base: format!("{}/api", cfg.url.as_str().trim_end_matches('/')),
            julkinen: cfg.julkinen.as_str().trim_end_matches('/').to_string(),
            tilit: Mutex::new(HashMap::new()),
            annetut: Mutex::new(HashMap::new()),
            tarkistetut: Mutex::new(HashMap::new()),
            rivit: Mutex::new(HashMap::new()),
        })
    }

    pub fn julkinen(&self) -> &str {
        &self.julkinen
    }

    /// Käynnistyksen tarkistus: Immichin julkinen ping (ei avainta). Kirjaa tuloksen lokiin.
    /// Deplex 0.20: ylläpidon yhteystesti. Ok = Immichin versio (julkinen, ei avainta).
    pub async fn versio(&self) -> Result<String, String> {
        let ping = self.http.get(format!("{}/server/ping", self.base)).send().await.map_err(|e| format!("ei yhteyttä: {}", e.without_url()))?;
        if !ping.status().is_success() {
            return Err(format!("Immich vastasi {}", ping.status().as_u16()));
        }
        let v: Value = match self.http.get(format!("{}/server/version", self.base)).send().await {
            Ok(r) if r.status().is_success() => r.json().await.unwrap_or(Value::Null),
            _ => Value::Null,
        };
        Ok(match (v["major"].as_u64(), v["minor"].as_u64(), v["patch"].as_u64()) {
            (Some(a), Some(b), Some(c)) => format!("{a}.{b}.{c}"),
            _ => String::new(),
        })
    }

    pub async fn tarkista(&self) {
        match self.http.get(format!("{}/server/ping", self.base)).send().await {
            Ok(r) if r.status().is_success() => tracing::info!("Immich vastaa (Kuvat käytössä)"),
            Ok(r) => tracing::warn!(tila = r.status().as_u16(), "Immich vastasi virheellä (Kuvat)"),
            Err(e) => tracing::warn!(virhe = %e.without_url(), "Immich ei vastaa (Kuvat)"),
        }
    }

    /// GET Immichin rajapintaan tilin avaimella. 401/403 = avain ei kelpaa tai oikeus puuttuu.
    async fn get(&self, avain: &str, polku: &str, q: &[(&str, String)]) -> AppResult<Value> {
        let r = self
            .http
            .get(format!("{}{polku}", self.base))
            .header("x-api-key", avain)
            .header(header::ACCEPT, "application/json")
            .query(q)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("Immich ei vastannut: {}", e.without_url())))?;
        match r.status() {
            s if s.is_success() => r.json().await.map_err(|e| AppError::Upstream(format!("Immich: vastaus ei ole JSONia: {}", e.without_url()))),
            reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::BAD_REQUEST => Err(AppError::NotFound),
            reqwest::StatusCode::UNAUTHORIZED => Err(AppError::Forbidden("immich_avain_hylatty")),
            reqwest::StatusCode::FORBIDDEN => Err(AppError::NotFound),
            s => Err(AppError::Upstream(format!("Immich vastasi {s} ({polku})"))),
        }
    }

    /// Välitettävä vastaus (kuva tai video). Range kulkee läpi.
    async fn virta(&self, avain: &str, polku: &str, q: &[(&str, &str)], range: Option<&HeaderValue>) -> AppResult<reqwest::Response> {
        let mut rq = self.virta.get(format!("{}{polku}", self.base)).header("x-api-key", avain).query(q);
        if let Some(r) = range {
            rq = rq.header(reqwest::header::RANGE, r.clone());
        }
        let r = rq.send().await.map_err(|e| AppError::Upstream(format!("Immich ei vastannut: {}", e.without_url())))?;
        match r.status() {
            s if s.is_success() => Ok(r),
            reqwest::StatusCode::RANGE_NOT_SATISFIABLE => Err(AppError::BadRequest("virheellinen alue".into())),
            reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::BAD_REQUEST | reqwest::StatusCode::FORBIDDEN => Err(AppError::NotFound),
            reqwest::StatusCode::UNAUTHORIZED => Err(AppError::Forbidden("immich_avain_hylatty")),
            s => Err(AppError::Upstream(format!("Immich vastasi {s}"))),
        }
    }

    /// Tilin avain kannasta (muistissa). `None` = tilillä ei ole avainta.
    pub async fn tili(&self, state: &AppState, account: Uuid) -> Option<Arc<Tili>> {
        if let Some(t) = self.tilit.lock().await.get(&account) {
            return t.clone();
        }
        let rivi = sqlx::query("select avain, immich_user_id, immich_nimi from immich_avain where account_id = $1")
            .bind(account)
            .fetch_optional(&state.db)
            .await;
        let tili = match rivi {
            Ok(Some(r)) => {
                let salattu: Vec<u8> = r.get("avain");
                match state.keys.open_at_rest(&aad(account), &salattu).and_then(|b| String::from_utf8(b).ok()) {
                    Some(avain) => Some(Arc::new(Tili { avain, kayttaja: r.get("immich_user_id"), nimi: r.get("immich_nimi") })),
                    None => {
                        tracing::warn!(tili = %account, "Immich-avaimen purku epäonnistui (ydinavain vaihtunut?)");
                        None
                    }
                }
            }
            Ok(None) => None,
            Err(e) => {
                // Kannan virhe: ei muisteta, yritetään seuraavalla kerralla uudelleen.
                tracing::warn!(virhe = %e, "Immich-avaimen luku");
                return None;
            }
        };
        self.tilit.lock().await.insert(account, tili.clone());
        tili
    }

    /// Unohtaa tilin avaimen ja kaikki muistetut tarkistukset (avain vaihtui tai poistettiin, albumit muuttuivat).
    async fn unohda(&self, account: Uuid) {
        self.tilit.lock().await.remove(&account);
        self.annetut.lock().await.clear();
        self.tarkistetut.lock().await.clear();
        self.rivit.lock().await.clear();
    }

    async fn anna(&self, profile: Uuid, ids: impl IntoIterator<Item = String>) {
        let mut m = self.annetut.lock().await;
        let e = m.entry(profile).or_insert_with(|| (Instant::now(), HashSet::new()));
        if e.0.elapsed() > ANNETTU {
            *e = (Instant::now(), HashSet::new());
        }
        if e.1.len() > ANNETUT_MAX {
            e.1.clear();
        }
        e.1.extend(ids);
    }

    async fn annettu(&self, profile: Uuid, id: &str) -> bool {
        self.annetut.lock().await.get(&profile).is_some_and(|(t, s)| t.elapsed() < ANNETTU && s.contains(id))
    }
}

fn aad(account: Uuid) -> String {
    format!("immich-avain:{account}")
}

/// Immichin tunniste (uuid, pienet kirjaimet). Muu = 404.
fn tunniste(s: &str) -> AppResult<String> {
    Uuid::parse_str(s).map(|u| u.to_string()).map_err(|_| AppError::NotFound)
}

/// Kuukauden tunniste `YYYY-MM-01` (Immichin aikajanan kori).
fn kuukausi(s: &str) -> AppResult<String> {
    let ok = s.len() == 10
        && s.as_bytes()[4] == b'-'
        && s.as_bytes()[7] == b'-'
        && s.bytes().enumerate().all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
        && s[5..7].parse::<u8>().is_ok_and(|m| (1..=12).contains(&m))
        && &s[8..10] == "01";
    if ok { Ok(s.to_string()) } else { Err(AppError::BadRequest("kk muodossa VVVV-KK-01".into())) }
}

/// Näkyykö kohde koskaan (lukittu kansio, piilotettu ja roskakori eivät).
fn nakyva(visibility: Option<&str>, roskissa: bool) -> bool {
    !roskissa && matches!(visibility.map(str::to_ascii_lowercase).as_deref(), Some("timeline" | "archive"))
}

// ------------------------------------------------------------------ oikeudet

/// Avaimen oikeuksien tarkistus. `Ok` = kelpaa; `Err` = virhekoodi selaimelle.
pub fn oikeudet_kelpaavat(oikeudet: &[String]) -> Result<(), String> {
    if oikeudet.iter().any(|o| o == "all") {
        return Err("kuvat:kaikki".into());
    }
    let liikaa: Vec<&str> = oikeudet.iter().map(String::as_str).filter(|o| !vain_luku(o)).collect();
    if !liikaa.is_empty() {
        return Err(format!("kuvat:kirjoitus:{}", liikaa.join(",")));
    }
    let puuttuu: Vec<&str> = VAADITUT.iter().copied().filter(|v| !oikeudet.iter().any(|o| o == v)).collect();
    if !puuttuu.is_empty() {
        return Err(format!("kuvat:puuttuu:{}", puuttuu.join(",")));
    }
    Ok(())
}

/// Lukuoikeus: `*.read`, `*.statistics` tai `asset.view`. Kaikki muu (luonti, muutos, poisto, lataus, jako) ei.
fn vain_luku(o: &str) -> bool {
    o.ends_with(".read") || o.ends_with(".statistics") || o == "asset.view"
}

/// Avaimen muoto ennen kuin se lähetetään Immichille.
fn avain_muoto(a: &str) -> bool {
    (20..=200).contains(&a.len()) && a.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_=+/.".contains(&b))
}

// ------------------------------------------------------------------ näkymä

fn immich(state: &AppState) -> AppResult<Arc<Immich>> {
    state.immich.get().ok_or(AppError::NotFound)
}

/// Profiilille sallitut albumit (muu kuin pääprofiili).
async fn sallitut(db: &PgPool, profile: Uuid) -> AppResult<Vec<(String, String)>> {
    let rows = sqlx::query("select album_id, nimi from profile_kuva_albumi where profile_id = $1 order by lisatty, album_id")
        .bind(profile)
        .fetch_all(db)
        .await?;
    Ok(rows.iter().map(|r| (r.get("album_id"), r.get("nimi"))).collect())
}

/// Profiilin näkymä ja tilin avain. 404 = Kuvat ei käytössä tälle profiilille.
async fn nakyma(state: &AppState, auth: &Auth) -> AppResult<(Arc<Tili>, Nakyma, Profile)> {
    let im_a = immich(state)?;
    let im = &*im_a;
    let p = auth.profile.clone().ok_or(AppError::ProfileRequired)?;
    let tili = im.tili(state, auth.account.id).await.ok_or(AppError::NotFound)?;
    if p.is_owner() {
        return Ok((tili, Nakyma::Kaikki, p));
    }
    let albumit: Vec<String> = sallitut(&state.db, p.id).await?.into_iter().map(|(a, _)| a).collect();
    if albumit.is_empty() {
        return Err(AppError::NotFound);
    }
    Ok((tili, Nakyma::Albumit(albumit), p))
}

/// Onko Kuvat-osio käytössä tälle istunnolle ja profiilille (yläpalkki, etusivun valikoima).
pub async fn kaytossa(state: &AppState, auth: &Auth, p: &Profile) -> bool {
    let Some(im) = state.immich.get() else { return false };
    if im.tili(state, auth.account.id).await.is_none() {
        return false;
    }
    p.is_owner() || sallitut(&state.db, p.id).await.is_ok_and(|a| !a.is_empty())
}

/// `/api/me`-vastauksen `kuvat`-kenttä.
pub async fn me_tila(state: &AppState, auth: &Auth) -> Value {
    let Some(im) = state.immich.get() else { return json!({ "kaytossa": false }) };
    let avain = im.tili(state, auth.account.id).await.is_some();
    let nakyy = match &auth.profile {
        Some(p) => avain && kaytossa(state, auth, p).await,
        None => false,
    };
    json!({ "kaytossa": true, "avain": avain, "nakyy": nakyy })
}

// ------------------------------------------------------------------ muunnokset

/// Aikajanan kori (sarakemuoto) → kuvat. Näkymättömät pois.
fn korin_kuvat(v: &Value) -> Vec<Value> {
    let ids = v["id"].as_array().cloned().unwrap_or_default();
    let col = |k: &str, i: usize| v[k].as_array().and_then(|a| a.get(i)).cloned().unwrap_or(Value::Null);
    let mut out = Vec::with_capacity(ids.len());
    for (i, id) in ids.iter().enumerate() {
        let Some(id) = id.as_str() else { continue };
        if Uuid::parse_str(id).is_err() {
            continue;
        }
        let vis = col("visibility", i);
        if !nakyva(vis.as_str(), col("isTrashed", i).as_bool().unwrap_or(false)) {
            continue;
        }
        let kuva = col("isImage", i).as_bool().unwrap_or(true);
        out.push(json!({
            "id": id,
            "video": !kuva,
            "pvm": col("fileCreatedAt", i),
            "siirto": col("localOffsetHours", i),
            "suhde": col("ratio", i).as_f64().filter(|r| r.is_finite() && *r > 0.0).unwrap_or(1.0),
            "kesto": col("duration", i),
            "suosikki": col("isFavorite", i).as_bool().unwrap_or(false),
        }));
    }
    out
}

/// Immichin `AssetResponseDto` → kuva. Näkymätön = `None`.
fn kohteen_kuva(a: &Value) -> Option<Value> {
    let id = a["id"].as_str().filter(|s| Uuid::parse_str(s).is_ok())?;
    if !nakyva(a["visibility"].as_str(), a["isTrashed"].as_bool().unwrap_or(false)) {
        return None;
    }
    let (w, h) = (a["width"].as_f64().unwrap_or(0.0), a["height"].as_f64().unwrap_or(0.0));
    let suhde = if w > 0.0 && h > 0.0 { w / h } else { 1.0 };
    Some(json!({
        "id": id,
        "video": a["type"].as_str() == Some("VIDEO"),
        "pvm": a["fileCreatedAt"],
        "paikallinen": a["localDateTime"],
        "suhde": suhde,
        "kesto": a["duration"],
        "suosikki": a["isFavorite"].as_bool().unwrap_or(false),
    }))
}

fn albumi_json(a: &Value) -> Option<Value> {
    let id = a["id"].as_str().filter(|s| Uuid::parse_str(s).is_ok())?;
    Some(json!({
        "id": id,
        "nimi": a["albumName"].as_str().unwrap_or(""),
        "kuvaus": a["description"].as_str().unwrap_or(""),
        "maara": a["assetCount"].as_u64().unwrap_or(0),
        "kansi": a["albumThumbnailAssetId"].as_str().filter(|s| Uuid::parse_str(s).is_ok()),
        "alku": a["startDate"],
        "loppu": a["endDate"],
        "jaettu": a["shared"].as_bool().unwrap_or(false),
    }))
}

fn ids_of(kuvat: &[Value]) -> Vec<String> {
    kuvat.iter().filter_map(|k| k["id"].as_str().map(str::to_string)).collect()
}

/// Uusin ensin; sama kohde vain kerran.
fn jarjesta(kuvat: &mut Vec<Value>) {
    kuvat.sort_by(|a, b| b["pvm"].as_str().unwrap_or("").cmp(a["pvm"].as_str().unwrap_or("")));
    let mut nahty = HashSet::new();
    kuvat.retain(|k| k["id"].as_str().is_some_and(|i| nahty.insert(i.to_string())));
}

// ------------------------------------------------------------------ Immich-kyselyt

/// Aikajanan parametrit: albumi, henkilö tai (ilman kumpaakaan) oma aikajana.
fn aikajana_q(albumi: Option<&str>, henkilo: Option<&str>) -> Vec<(&'static str, String)> {
    let mut q = vec![("order", "desc".to_string())];
    match (albumi, henkilo) {
        (Some(a), _) => q.push(("albumId", a.to_string())),
        (None, Some(h)) => q.push(("personId", h.to_string())),
        // Oma aikajana: arkistoidut ja lukitut eivät kuulu siihen (Immichin oma näkymä).
        (None, None) => q.push(("visibility", "timeline".to_string())),
    }
    q
}

async fn korit(im: &Immich, t: &Tili, albumi: Option<&str>, henkilo: Option<&str>) -> AppResult<Vec<(String, u64)>> {
    let v = im.get(&t.avain, "/timeline/buckets", &aikajana_q(albumi, henkilo)).await?;
    Ok(v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|b| Some((b["timeBucket"].as_str()?.get(..10)?.to_string(), b["count"].as_u64().unwrap_or(0))))
                .filter(|(k, n)| *n > 0 && kuukausi(k).is_ok())
                .collect()
        })
        .unwrap_or_default())
}

async fn kori(im: &Immich, t: &Tili, kk: &str, albumi: Option<&str>, henkilo: Option<&str>) -> AppResult<Vec<Value>> {
    let mut q = aikajana_q(albumi, henkilo);
    q.push(("timeBucket", kk.to_string()));
    let v = im.get(&t.avain, "/timeline/bucket", &q).await?;
    Ok(korin_kuvat(&v))
}

/// Uusimmat kuvat (enintään `n`): pääprofiililla oma aikajana, muulla sallitut albumit yhdessä.
async fn uusimmat(im: &Immich, t: &Tili, nakyma: &Nakyma, n: usize) -> AppResult<Vec<Value>> {
    let lahteet: Vec<Option<String>> = match nakyma {
        Nakyma::Kaikki => vec![None],
        Nakyma::Albumit(a) => a.iter().cloned().map(Some).collect(),
    };
    let haut = lahteet.iter().map(|a| async move {
        let mut out = Vec::new();
        for (kk, _) in korit(im, t, a.as_deref(), None).await? {
            out.extend(kori(im, t, &kk, a.as_deref(), None).await?);
            if out.len() >= n {
                break;
            }
        }
        AppResult::Ok(out)
    });
    let mut kaikki = Vec::new();
    for r in join_all(haut).await {
        match r {
            Ok(v) => kaikki.extend(v),
            // Poistettu tai jakamaton albumi ei kaada muita.
            Err(AppError::NotFound) => {}
            Err(e) => return Err(e),
        }
    }
    jarjesta(&mut kaikki);
    kaikki.truncate(n);
    Ok(kaikki)
}

/// Päivän muistot (Immichin "tänä päivänä vuosia sitten"). Vain pääprofiilille.
async fn muistot_tanaan(state: &AppState, im: &Immich, t: &Tili) -> AppResult<Vec<Value>> {
    let tanaan: String = sqlx::query_scalar("select (now() at time zone $1)::date::text")
        .bind(crate::live::aikavyohyke())
        .fetch_one(&state.db)
        .await?;
    let tama_vuosi: i64 = tanaan.get(..4).and_then(|s| s.parse().ok()).unwrap_or(0);
    let v = im.get(&t.avain, "/memories", &[("for", tanaan.clone()), ("isTrashed", "false".into())]).await?;
    let mut out = Vec::new();
    for m in v.as_array().cloned().unwrap_or_default() {
        if m["type"].as_str() != Some("on_this_day") {
            continue;
        }
        let kuvat: Vec<Value> = m["assets"].as_array().map(|a| a.iter().filter_map(kohteen_kuva).collect()).unwrap_or_default();
        if kuvat.is_empty() {
            continue;
        }
        let vuosi = m["data"]["year"].as_i64().unwrap_or(0);
        out.push(json!({ "id": m["id"], "vuosi": vuosi, "vuottaSitten": (tama_vuosi - vuosi).max(0), "kuvat": kuvat }));
    }
    out.sort_by_key(|m| -m["vuottaSitten"].as_i64().unwrap_or(0));
    Ok(out)
}

// ------------------------------------------------------------------ reitit: tila ja avain

/// `GET /api/kuvat`: tila asetuksille ja osiolle.
pub async fn tila(State(state): State<AppState>, auth: Auth) -> AppResult<Json<Value>> {
    Ok(Json(tila_json(&state, &auth).await))
}

async fn tila_json(state: &AppState, auth: &Auth) -> Value {
    let Some(im) = state.immich.get() else {
        return json!({ "kaytossa": false });
    };
    let owner = auth.profile.as_ref().is_some_and(Profile::is_owner);
    let tili = im.tili(state, auth.account.id).await;
    let nakyy = match &auth.profile {
        Some(p) => kaytossa(state, auth, p).await,
        None => false,
    };
    json!({
        "kaytossa": true,
        "avain": tili.is_some(),
        "omistaja": owner,
        "nakyy": nakyy,
        // Immich-käyttäjän nimi vain pääprofiilille (asetuksissa: "liitetty käyttäjään …").
        "nimi": if owner { tili.as_ref().map(|t| t.nimi.clone()) } else { None },
        "immichUrl": im.julkinen(),
        "oikeudet": VAADITUT,
    })
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct AvainBody {
    avain: String,
}

/// `PUT /api/kuvat/avain`: pääprofiili liittää oman Immich-avaimensa (PIN tuore).
pub async fn aseta_avain(State(state): State<AppState>, auth: Auth, Json(b): Json<AvainBody>) -> AppResult<Json<Value>> {
    let im_a = immich(&state)?;
    let im = &*im_a;
    if auth.is_device() {
        return Err(AppError::Forbidden("avain liitetään selaimessa"));
    }
    let owner = auth.require_owner_fresh()?.clone();
    let avain = b.avain.trim().to_string();
    if !avain_muoto(&avain) {
        return Err(AppError::BadRequest("kuvat:muoto".into()));
    }
    let tiedot = match im.get(&avain, "/api-keys/me", &[]).await {
        Ok(v) => v,
        Err(AppError::Forbidden(_)) | Err(AppError::NotFound) => return Err(AppError::BadRequest("kuvat:hylatty".into())),
        Err(e) => return Err(e),
    };
    let oikeudet: Vec<String> =
        tiedot["permissions"].as_array().map(|a| a.iter().filter_map(|o| o.as_str().map(str::to_string)).collect()).unwrap_or_default();
    oikeudet_kelpaavat(&oikeudet).map_err(AppError::BadRequest)?;
    let kayttaja = match im.get(&avain, "/users/me", &[]).await {
        Ok(v) => v,
        Err(AppError::Forbidden(_)) | Err(AppError::NotFound) => return Err(AppError::BadRequest("kuvat:hylatty".into())),
        Err(e) => return Err(e),
    };
    let user_id = kayttaja["id"].as_str().filter(|s| !s.is_empty() && s.len() <= 64).ok_or_else(|| AppError::Upstream("Immich: käyttäjä ilman tunnistetta".into()))?;
    let nimi: String = kayttaja["name"].as_str().or(kayttaja["email"].as_str()).unwrap_or("").chars().take(200).collect();
    let salattu = state.keys.seal_at_rest(&aad(auth.account.id), avain.as_bytes());
    let edellinen: Option<String> = sqlx::query_scalar("select immich_user_id from immich_avain where account_id = $1")
        .bind(auth.account.id)
        .fetch_optional(&state.db)
        .await?;
    let mut tx = state.db.begin().await?;
    sqlx::query(
        r#"insert into immich_avain (account_id, avain, immich_user_id, immich_nimi)
           values ($1, $2, $3, $4)
           on conflict (account_id) do update
              set avain = excluded.avain, immich_user_id = excluded.immich_user_id, immich_nimi = excluded.immich_nimi,
                  lisatty = now(), tarkistettu = now()"#,
    )
    .bind(auth.account.id)
    .bind(&salattu)
    .bind(user_id)
    .bind(&nimi)
    .execute(&mut *tx)
    .await?;
    // Eri Immich-käyttäjän avain: vanhan käyttäjän albumit eivät enää päde muille profiileille.
    if edellinen.as_deref().is_some_and(|e| e != user_id) {
        sqlx::query("delete from profile_kuva_albumi where profile_id in (select id from profile where account_id = $1)")
            .bind(auth.account.id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    im.unohda(auth.account.id).await;
    crate::etusivu::lisaa_kuvarivi(&state.db, owner.id).await;
    db::audit(&state.db, Some(auth.account.id), Some(owner.id), "kuvat_avain", json!({ "immichKayttaja": user_id })).await;
    tracing::info!(tapahtuma = "kuvat_avain", tili = %auth.account.id, "Immich-avain liitetty");
    Ok(Json(tila_json(&state, &auth).await))
}

/// `DELETE /api/kuvat/avain`: avain ja muiden profiilien albumiluvat pois (PIN tuore).
pub async fn poista_avain(State(state): State<AppState>, auth: Auth) -> AppResult<Json<Value>> {
    let im_a = immich(&state)?;
    let im = &*im_a;
    let owner = auth.require_owner_fresh()?.clone();
    let mut tx = state.db.begin().await?;
    sqlx::query("delete from immich_avain where account_id = $1").bind(auth.account.id).execute(&mut *tx).await?;
    sqlx::query("delete from profile_kuva_albumi where profile_id in (select id from profile where account_id = $1)")
        .bind(auth.account.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    im.unohda(auth.account.id).await;
    db::audit(&state.db, Some(auth.account.id), Some(owner.id), "kuvat_avain_pois", json!({})).await;
    tracing::info!(tapahtuma = "kuvat_avain_pois", tili = %auth.account.id, "Immich-avain poistettu");
    Ok(Json(tila_json(&state, &auth).await))
}

// ------------------------------------------------------------------ reitit: sisältö

/// `GET /api/kuvat/muistot`: päivän muistot (pääprofiili; muille tyhjä).
pub async fn muistot(State(state): State<AppState>, auth: Auth) -> AppResult<Json<Value>> {
    let (t, nakyma, p) = nakyma(&state, &auth).await?;
    let im_a = immich(&state)?;
    let im = &*im_a;
    if nakyma != Nakyma::Kaikki {
        return Ok(Json(json!({ "muistot": [] })));
    }
    let m = muistot_tanaan(&state, im, &t).await?;
    let ids: Vec<String> = m.iter().flat_map(|x| x["kuvat"].as_array().map(|a| ids_of(a)).unwrap_or_default()).collect();
    im.anna(p.id, ids).await;
    Ok(Json(json!({ "muistot": m })))
}

#[derive(Deserialize)]
pub struct AikajanaQuery {
    albumi: Option<String>,
    henkilo: Option<String>,
    kk: Option<String>,
}

/// Lähteet, joista profiilin pyytämä aikajana kootaan. Muu profiili: albumin pitää olla sallittu, henkilöt eivät.
fn lahteet(nakyma: &Nakyma, albumi: Option<String>, henkilo: Option<String>) -> AppResult<(Vec<Option<String>>, Option<String>)> {
    let albumi = albumi.filter(|s| !s.is_empty()).map(|s| tunniste(&s)).transpose()?;
    let henkilo = henkilo.filter(|s| !s.is_empty()).map(|s| tunniste(&s)).transpose()?;
    match nakyma {
        Nakyma::Kaikki => Ok((vec![albumi], henkilo)),
        Nakyma::Albumit(sallitut) => {
            if henkilo.is_some() {
                return Err(AppError::NotFound);
            }
            match albumi {
                Some(a) if sallitut.contains(&a) => Ok((vec![Some(a)], None)),
                Some(_) => Err(AppError::NotFound),
                None => Ok((sallitut.iter().cloned().map(Some).collect(), None)),
            }
        }
    }
}

/// `GET /api/kuvat/aikajana?albumi=&henkilo=`: kuukaudet ja määrät (uusin ensin).
pub async fn aikajana(State(state): State<AppState>, auth: Auth, Query(q): Query<AikajanaQuery>) -> AppResult<Json<Value>> {
    let (t, nakyma, _p) = nakyma(&state, &auth).await?;
    let im_a = immich(&state)?;
    let im = &*im_a;
    let (lahteet, henkilo) = lahteet(&nakyma, q.albumi, q.henkilo)?;
    let haut = lahteet.iter().map(|a| korit(im, &t, a.as_deref(), henkilo.as_deref()));
    let mut maarat: HashMap<String, u64> = HashMap::new();
    let mut yksi_onnistui = false;
    let mut viimeisin_virhe = None;
    for r in join_all(haut).await {
        match r {
            Ok(v) => {
                yksi_onnistui = true;
                for (kk, n) in v {
                    *maarat.entry(kk).or_default() += n;
                }
            }
            Err(e) => viimeisin_virhe = Some(e),
        }
    }
    if !yksi_onnistui {
        return Err(viimeisin_virhe.unwrap_or(AppError::NotFound));
    }
    let mut kuukaudet: Vec<(String, u64)> = maarat.into_iter().collect();
    kuukaudet.sort_by(|a, b| b.0.cmp(&a.0));
    let yhteensa: u64 = kuukaudet.iter().map(|(_, n)| n).sum();
    Ok(Json(json!({
        "kuukaudet": kuukaudet.iter().map(|(kk, n)| json!({ "kk": kk, "maara": n })).collect::<Vec<_>>(),
        "yhteensa": yhteensa,
    })))
}

/// `GET /api/kuvat/aikajana/kuukausi?kk=VVVV-KK-01&albumi=&henkilo=`: kuukauden kuvat (uusin ensin).
pub async fn aikajana_kuukausi(State(state): State<AppState>, auth: Auth, Query(q): Query<AikajanaQuery>) -> AppResult<Json<Value>> {
    let (t, nakyma, p) = nakyma(&state, &auth).await?;
    let im_a = immich(&state)?;
    let im = &*im_a;
    let kk = kuukausi(q.kk.as_deref().unwrap_or(""))?;
    let (lahteet, henkilo) = lahteet(&nakyma, q.albumi, q.henkilo)?;
    let haut = lahteet.iter().map(|a| kori(im, &t, &kk, a.as_deref(), henkilo.as_deref()));
    let mut kuvat = Vec::new();
    let mut yksi_onnistui = false;
    let mut viimeisin_virhe = None;
    for r in join_all(haut).await {
        match r {
            Ok(v) => {
                yksi_onnistui = true;
                kuvat.extend(v);
            }
            Err(e) => viimeisin_virhe = Some(e),
        }
    }
    if !yksi_onnistui {
        return Err(viimeisin_virhe.unwrap_or(AppError::NotFound));
    }
    jarjesta(&mut kuvat);
    im.anna(p.id, ids_of(&kuvat)).await;
    Ok(Json(json!({ "kk": kk, "kuvat": kuvat })))
}

/// `GET /api/kuvat/albumit`: pääprofiilille kaikki avaimen albumit (omat ja jaetut), muille sallitut.
pub async fn albumit(State(state): State<AppState>, auth: Auth) -> AppResult<Json<Value>> {
    let (t, nakyma, p) = nakyma(&state, &auth).await?;
    let im_a = immich(&state)?;
    let im = &*im_a;
    let lista = match &nakyma {
        Nakyma::Kaikki => kaikki_albumit(im, &t).await?,
        Nakyma::Albumit(sallitut) => {
            let haut = sallitut.iter().map(|a| {
                let polku = format!("/albums/{a}");
                let t = &t;
                async move { im.get(&t.avain, &polku, &[]).await }
            });
            join_all(haut).await.into_iter().filter_map(Result::ok).filter_map(|a| albumi_json(&a)).collect()
        }
    };
    im.anna(p.id, lista.iter().filter_map(|a| a["kansi"].as_str().map(str::to_string))).await;
    Ok(Json(json!({ "albumit": lista })))
}

/// Avaimen kaikki albumit, uusin kuva ensin.
async fn kaikki_albumit(im: &Immich, t: &Tili) -> AppResult<Vec<Value>> {
    let v = im.get(&t.avain, "/albums", &[]).await?;
    let mut lista: Vec<Value> = v.as_array().map(|a| a.iter().filter_map(albumi_json).collect()).unwrap_or_default();
    // Jaetut albumit: Immich antaa ilman suodatinta sekä omat että jaetut (3.x); varmistetaan erikseen.
    if let Ok(jaetut) = im.get(&t.avain, "/albums", &[("isOwned", "false".into())]).await {
        let olemassa: HashSet<String> = lista.iter().filter_map(|a| a["id"].as_str().map(str::to_string)).collect();
        for a in jaetut.as_array().cloned().unwrap_or_default() {
            if let Some(j) = albumi_json(&a) {
                if !olemassa.contains(j["id"].as_str().unwrap_or("")) {
                    lista.push(j);
                }
            }
        }
    }
    lista.retain(|a| a["maara"].as_u64().unwrap_or(0) > 0);
    lista.sort_by(|a, b| b["loppu"].as_str().unwrap_or("").cmp(a["loppu"].as_str().unwrap_or("")));
    Ok(lista)
}

/// `GET /api/kuvat/albumit/{id}`: albumin tiedot (kuvat aikajanasta `?albumi=`).
pub async fn albumi(State(state): State<AppState>, auth: Auth, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let (t, nakyma, _p) = nakyma(&state, &auth).await?;
    let im_a = immich(&state)?;
    let im = &*im_a;
    let id = tunniste(&id)?;
    if let Nakyma::Albumit(s) = &nakyma {
        if !s.contains(&id) {
            return Err(AppError::NotFound);
        }
    }
    let a = im.get(&t.avain, &format!("/albums/{id}"), &[]).await?;
    Ok(Json(albumi_json(&a).ok_or(AppError::NotFound)?))
}

/// `GET /api/kuvat/henkilot`: nimetyt henkilöt (vain pääprofiili).
pub async fn henkilot(State(state): State<AppState>, auth: Auth) -> AppResult<Json<Value>> {
    let (t, nakyma, _p) = nakyma(&state, &auth).await?;
    let im_a = immich(&state)?;
    let im = &*im_a;
    if nakyma != Nakyma::Kaikki {
        return Err(AppError::NotFound);
    }
    let v = im.get(&t.avain, "/people", &[("withHidden", "false".into()), ("size", "500".into())]).await?;
    let lista: Vec<Value> = v["people"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|h| !h["isHidden"].as_bool().unwrap_or(false))
                .filter_map(|h| {
                    let id = h["id"].as_str().filter(|s| Uuid::parse_str(s).is_ok())?;
                    let nimi = h["name"].as_str().map(str::trim).filter(|s| !s.is_empty())?;
                    Some(json!({ "id": id, "nimi": nimi, "suosikki": h["isFavorite"].as_bool().unwrap_or(false) }))
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Json(json!({ "henkilot": lista })))
}

#[derive(Deserialize)]
pub struct KokoQuery {
    koko: Option<String>,
}

fn kuva_otsakkeet(h: &mut HeaderMap, upstream: &reqwest::header::HeaderMap, video: bool) {
    for name in [header::CONTENT_RANGE, header::ACCEPT_RANGES, header::CONTENT_LENGTH] {
        if let Some(v) = upstream.get(name.as_str()).and_then(|v| HeaderValue::from_bytes(v.as_bytes()).ok()) {
            h.insert(name, v);
        }
    }
    // Vain kuva- ja videotyypit läpi: vastaus tulee Median osoitteesta.
    let tyyppi = upstream.get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    let tyyppi = tyyppi.split(';').next().unwrap_or("").trim().to_string();
    let ok = if video { tyyppi.starts_with("video/") } else { tyyppi.starts_with("image/") && tyyppi != "image/svg+xml" };
    let oletus = if video { "video/mp4" } else { "image/jpeg" };
    h.insert(header::CONTENT_TYPE, if ok { HeaderValue::from_str(&tyyppi).unwrap_or(HeaderValue::from_static(oletus)) } else { HeaderValue::from_static(oletus) });
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; sandbox"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=86400"));
}

/// Saako profiili kohteen: annettu listassa, tai Immich vahvistaa (muistetaan 10 min).
async fn saa_nahda(im: &Immich, t: &Tili, nakyma: &Nakyma, profile: Uuid, id: &str) -> AppResult<()> {
    if im.annettu(profile, id).await {
        return Ok(());
    }
    let avain = (profile, id.to_string());
    if let Some((aika, ok)) = im.tarkistetut.lock().await.get(&avain) {
        if aika.elapsed() < TARKISTETTU {
            return if *ok { Ok(()) } else { Err(AppError::NotFound) };
        }
    }
    let ok = match im.get(&t.avain, &format!("/assets/{id}"), &[]).await {
        Ok(a) => {
            let nakyy = nakyva(a["visibility"].as_str(), a["isTrashed"].as_bool().unwrap_or(false));
            match nakyma {
                Nakyma::Kaikki => nakyy,
                Nakyma::Albumit(sallitut) => {
                    nakyy && match im.get(&t.avain, "/albums", &[("assetId", id.to_string())]).await {
                        Ok(v) => v.as_array().is_some_and(|a| a.iter().any(|al| al["id"].as_str().is_some_and(|x| sallitut.iter().any(|s| s == x)))),
                        Err(AppError::NotFound) => false,
                        Err(e) => return Err(e),
                    }
                }
            }
        }
        Err(AppError::NotFound) => false,
        Err(e) => return Err(e),
    };
    im.tarkistetut.lock().await.insert(avain, (Instant::now(), ok));
    if ok { Ok(()) } else { Err(AppError::NotFound) }
}

/// `GET /api/kuvat/kuva/{id}?koko=pieni|iso`: pikkukuva (ruudukko) tai esikatselukuva (katselin).
pub async fn kuva(State(state): State<AppState>, auth: Auth, Path(id): Path<String>, Query(q): Query<KokoQuery>) -> AppResult<Response> {
    let (t, nakyma, p) = nakyma(&state, &auth).await?;
    let im_a = immich(&state)?;
    let im = &*im_a;
    let id = tunniste(&id)?;
    saa_nahda(im, &t, &nakyma, p.id, &id).await?;
    let koko = match q.koko.as_deref().unwrap_or("pieni") {
        "pieni" => "thumbnail",
        "iso" => "preview",
        _ => return Err(AppError::BadRequest("koko: pieni tai iso".into())),
    };
    let resp = im.virta(&t.avain, &format!("/assets/{id}/thumbnail"), &[("size", koko)], None).await?;
    if resp.content_length().is_some_and(|n| n > KUVA_MAX) {
        return Err(AppError::Upstream("Immich: liian suuri kuva".into()));
    }
    let mut out = Response::builder().status(StatusCode::OK);
    let upstream = resp.headers().clone();
    kuva_otsakkeet(out.headers_mut().expect("rakentaja on kunnossa"), &upstream, false);
    out.body(Body::from_stream(resp.bytes_stream())).map_err(|e| AppError::Internal(e.into()))
}

/// `GET /api/kuvat/video/{id}`: video (Immichin toistoversio), Range kulkee läpi.
pub async fn video(State(state): State<AppState>, auth: Auth, Path(id): Path<String>, headers: HeaderMap) -> AppResult<Response> {
    let (t, nakyma, p) = nakyma(&state, &auth).await?;
    let im_a = immich(&state)?;
    let im = &*im_a;
    let id = tunniste(&id)?;
    saa_nahda(im, &t, &nakyma, p.id, &id).await?;
    let resp = im.virta(&t.avain, &format!("/assets/{id}/video/playback"), &[], headers.get(header::RANGE)).await?;
    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut out = Response::builder().status(status);
    let upstream = resp.headers().clone();
    kuva_otsakkeet(out.headers_mut().expect("rakentaja on kunnossa"), &upstream, true);
    out.body(Body::from_stream(resp.bytes_stream())).map_err(|e| AppError::Internal(e.into()))
}

/// `GET /api/kuvat/henkilot/{id}/kuva`: henkilön kasvokuva (vain pääprofiili).
pub async fn henkilon_kuva(State(state): State<AppState>, auth: Auth, Path(id): Path<String>) -> AppResult<Response> {
    let (t, nakyma, _p) = nakyma(&state, &auth).await?;
    let im_a = immich(&state)?;
    let im = &*im_a;
    if nakyma != Nakyma::Kaikki {
        return Err(AppError::NotFound);
    }
    let id = tunniste(&id)?;
    let resp = im.virta(&t.avain, &format!("/people/{id}/thumbnail"), &[], None).await?;
    if resp.content_length().is_some_and(|n| n > KUVA_MAX) {
        return Err(AppError::Upstream("Immich: liian suuri kuva".into()));
    }
    let mut out = Response::builder().status(StatusCode::OK);
    let upstream = resp.headers().clone();
    kuva_otsakkeet(out.headers_mut().expect("rakentaja on kunnossa"), &upstream, false);
    out.body(Body::from_stream(resp.bytes_stream())).map_err(|e| AppError::Internal(e.into()))
}

// ------------------------------------------------------------------ muiden profiilien albumit

/// `GET /api/kuvat/profiilit`: tilin muut profiilit ja niille sallitut albumit sekä pääprofiilin albumit valittaviksi.
pub async fn profiilit(State(state): State<AppState>, auth: Auth) -> AppResult<Json<Value>> {
    let im_a = immich(&state)?;
    let im = &*im_a;
    let p = auth.profile.clone().ok_or(AppError::ProfileRequired)?;
    if !p.is_owner() {
        return Err(AppError::Forbidden("vain pääprofiili"));
    }
    let t = im.tili(&state, auth.account.id).await.ok_or(AppError::NotFound)?;
    let kaikki = kaikki_albumit(im, &t).await?;
    im.anna(p.id, kaikki.iter().filter_map(|a| a["kansi"].as_str().map(str::to_string))).await;
    let mut out = Vec::new();
    for q in db::list_profiles(&state.db, auth.account.id).await? {
        if q.is_owner() {
            continue;
        }
        let a = sallitut(&state.db, q.id).await?;
        out.push(json!({
            "id": q.id,
            "nimi": q.name,
            "tyyppi": q.kind,
            "albumit": a.iter().map(|(id, nimi)| json!({ "id": id, "nimi": nimi })).collect::<Vec<_>>(),
        }));
    }
    Ok(Json(json!({ "profiilit": out, "albumit": kaikki, "maxAlbumit": MAX_ALBUMIT })))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct AlbumitBody {
    albumit: Vec<String>,
}

/// `PUT /api/kuvat/profiilit/{id}`: profiilille sallitut albumit (koko lista; PIN tuore).
pub async fn aseta_profiili(
    State(state): State<AppState>,
    auth: Auth,
    Path(profile_id): Path<Uuid>,
    Json(b): Json<AlbumitBody>,
) -> AppResult<Json<Value>> {
    let im_a = immich(&state)?;
    let im = &*im_a;
    let owner = auth.require_owner_fresh()?.clone();
    let q = db::get_profile(&state.db, auth.account.id, profile_id).await?.ok_or(AppError::NotFound)?;
    if q.is_owner() {
        return Err(AppError::BadRequest("pääprofiili näkee kaikki kuvat".into()));
    }
    let t = im.tili(&state, auth.account.id).await.ok_or(AppError::NotFound)?;
    let mut ids = Vec::new();
    for a in &b.albumit {
        let id = tunniste(a).map_err(|_| AppError::BadRequest("virheellinen albumin tunniste".into()))?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.len() > MAX_ALBUMIT {
        return Err(AppError::BadRequest(format!("enintään {MAX_ALBUMIT} albumia")));
    }
    // Jokaisen albumin pitää näkyä avaimella (oma tai jaettu); nimi talteen asetusnäkymää varten.
    let haut = ids.iter().map(|id| {
        let polku = format!("/albums/{id}");
        let t = &t;
        async move { im.get(&t.avain, &polku, &[]).await }
    });
    let mut nimet = Vec::new();
    for (id, r) in ids.iter().zip(join_all(haut).await) {
        match r {
            Ok(a) => nimet.push((id.clone(), a["albumName"].as_str().unwrap_or("").chars().take(200).collect::<String>())),
            Err(AppError::NotFound) => return Err(AppError::BadRequest("albumia ei löydy Immichistä".into())),
            Err(e) => return Err(e),
        }
    }
    let mut tx = state.db.begin().await?;
    sqlx::query("delete from profile_kuva_albumi where profile_id = $1").bind(q.id).execute(&mut *tx).await?;
    for (id, nimi) in &nimet {
        sqlx::query("insert into profile_kuva_albumi (profile_id, album_id, nimi) values ($1, $2, $3)")
            .bind(q.id)
            .bind(id)
            .bind(nimi)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    im.unohda(auth.account.id).await;
    if !nimet.is_empty() {
        crate::etusivu::lisaa_kuvarivi(&state.db, q.id).await;
    }
    db::audit(&state.db, Some(auth.account.id), Some(owner.id), "kuvat_albumit", json!({ "profiili": q.id, "albumeja": nimet.len() })).await;
    Ok(Json(json!({
        "id": q.id,
        "albumit": nimet.iter().map(|(id, nimi)| json!({ "id": id, "nimi": nimi })).collect::<Vec<_>>(),
    })))
}

// ------------------------------------------------------------------ etusivu

/// Etusivun kuvarivi: pääprofiilille päivän muistot (tai uusimmat), muille sallittujen albumien uusimmat.
/// Ei televisiolle (vanhat TV-sovellukset näyttäisivät kuvat elokuvina). `Err` = rivi jää pois.
pub async fn rivi(state: &AppState, auth: &Auth, p: &Profile) -> AppResult<Value> {
    if auth.is_device() {
        return Err(AppError::NotFound);
    }
    let im_a = immich(state)?;
    let im = &*im_a;
    if let Some((aika, v)) = im.rivit.lock().await.get(&p.id) {
        if aika.elapsed() < RIVI_MUISTI {
            return Ok(v.clone());
        }
    }
    let (t, nakyma, p) = nakyma(state, auth).await?;
    let haku = async {
        let mut otsikko = "Uusimmat kuvat";
        let mut muisto = false;
        let mut kuvat = Vec::new();
        if nakyma == Nakyma::Kaikki {
            if let Ok(m) = muistot_tanaan(state, im, &t).await {
                for x in &m {
                    for k in x["kuvat"].as_array().cloned().unwrap_or_default() {
                        let mut k = k;
                        k["vuottaSitten"] = x["vuottaSitten"].clone();
                        kuvat.push(k);
                    }
                }
                if !kuvat.is_empty() {
                    otsikko = "Muistoja tältä päivältä";
                    muisto = true;
                }
            }
        }
        if kuvat.is_empty() {
            kuvat = uusimmat(im, &t, &nakyma, RIVILLA).await?;
        }
        // Sama kuva voi kuulua useaan muistoon: rivissä vain kerran (järjestys säilyy).
        let mut nahty = HashSet::new();
        kuvat.retain(|k| k["id"].as_str().is_some_and(|i| nahty.insert(i.to_string())));
        kuvat.truncate(RIVILLA);
        AppResult::Ok((otsikko, muisto, kuvat))
    };
    let (otsikko, muisto, kuvat) = tokio::time::timeout(RIVI_AIKARAJA, haku).await.map_err(|_| AppError::Upstream("Immich ei vastannut ajoissa".into()))??;
    im.anna(p.id, ids_of(&kuvat)).await;
    let items: Vec<Value> = kuvat
        .iter()
        .map(|k| {
            json!({
                "id": k["id"],
                "image": format!("/api/kuvat/kuva/{}?koko=pieni", k["id"].as_str().unwrap_or("")),
                "video": k["video"],
                "date": k["pvm"],
                "ratio": k["suhde"],
                "yearsAgo": k.get("vuottaSitten").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    let v = json!({ "id": "kuvat", "kind": "kuvat", "title": otsikko, "memories": muisto, "moreUrl": "/kuvat", "items": items });
    im.rivit.lock().await.insert(p.id, (Instant::now(), v.clone()));
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn oikeudet() {
        assert!(oikeudet_kelpaavat(&s(&VAADITUT)).is_ok());
        let mut lisa = s(&VAADITUT);
        lisa.extend(s(&["timeline.read", "asset.statistics", "tag.read"]));
        assert!(oikeudet_kelpaavat(&lisa).is_ok(), "ylimääräiset lukuoikeudet kelpaavat");
        assert_eq!(oikeudet_kelpaavat(&s(&["all"])).unwrap_err(), "kuvat:kaikki");
        let mut kirj = s(&VAADITUT);
        kirj.extend(s(&["asset.delete", "album.update"]));
        assert_eq!(oikeudet_kelpaavat(&kirj).unwrap_err(), "kuvat:kirjoitus:asset.delete,album.update");
        let mut lataus = s(&VAADITUT);
        lataus.push("asset.download".into());
        assert!(oikeudet_kelpaavat(&lataus).unwrap_err().starts_with("kuvat:kirjoitus:"), "lataus ei ole katselua");
        assert_eq!(oikeudet_kelpaavat(&s(&["asset.read", "asset.view"])).unwrap_err(), "kuvat:puuttuu:user.read,album.read,memory.read,person.read");
    }

    #[test]
    fn muodot() {
        assert!(avain_muoto("AbCdEfGhIjKlMnOpQrStUvWxYz0123456789abcd"));
        assert!(!avain_muoto("lyhyt"));
        assert!(!avain_muoto("välilyönti ei kelpaa avaimessa lainkaan"));
        assert!(kuukausi("2026-12-01").is_ok());
        assert!(kuukausi("2026-13-01").is_err());
        assert!(kuukausi("2026-12-02").is_err());
        assert!(kuukausi("2026-12-01T00").is_err());
        assert!(tunniste("../albums").is_err());
        assert_eq!(tunniste("6C3B1D2A-0000-4000-8000-000000000001").unwrap(), "6c3b1d2a-0000-4000-8000-000000000001");
    }

    #[test]
    fn nakyvyys() {
        assert!(nakyva(Some("timeline"), false));
        assert!(nakyva(Some("archive"), false));
        assert!(!nakyva(Some("locked"), false), "lukittu kansio ei koskaan");
        assert!(!nakyva(Some("hidden"), false));
        assert!(!nakyva(Some("timeline"), true), "roskakori ei");
        assert!(!nakyva(None, false));
    }

    #[test]
    fn kori_sarakkeista() {
        let a = "00000000-0000-4000-8000-000000000001";
        let b = "00000000-0000-4000-8000-000000000002";
        let c = "00000000-0000-4000-8000-000000000003";
        let v = json!({
            "id": [a, b, c, "ei-uuid"],
            "isImage": [true, false, true, true],
            "visibility": ["timeline", "archive", "locked", "timeline"],
            "isTrashed": [false, false, false, false],
            "fileCreatedAt": ["2026-12-01T10:00:00Z", "2026-12-02T10:00:00Z", "2026-12-03T10:00:00Z", "x"],
            "localOffsetHours": [2, 2, 2, 2],
            "ratio": [1.5, 0.5625, 1.0, 1.0],
            "duration": [null, 12000, null, null],
            "isFavorite": [false, true, false, false]
        });
        let k = korin_kuvat(&v);
        assert_eq!(k.len(), 2, "lukittu ja virheellinen pois");
        assert_eq!(k[1]["video"], true);
        assert_eq!(k[1]["kesto"], 12000);
        let mut k = k;
        jarjesta(&mut k);
        assert_eq!(k[0]["id"], b, "uusin ensin");
    }

    #[test]
    fn lahteet_rajaavat() {
        let a = "00000000-0000-4000-8000-00000000000a".to_string();
        let b = "00000000-0000-4000-8000-00000000000b".to_string();
        let n = Nakyma::Albumit(vec![a.clone()]);
        assert_eq!(lahteet(&n, None, None).unwrap().0, vec![Some(a.clone())]);
        assert!(matches!(lahteet(&n, Some(b.clone()), None), Err(AppError::NotFound)), "sallimaton albumi");
        assert!(matches!(lahteet(&n, None, Some(b.clone())), Err(AppError::NotFound)), "ei henkilöitä");
        let (l, h) = lahteet(&Nakyma::Kaikki, None, Some(b.clone())).unwrap();
        assert_eq!((l, h), (vec![None], Some(b)));
    }
}
