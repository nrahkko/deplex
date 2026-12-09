//! Tekstitysten haku ja lisäys (beta.39, päätös 4.11.2026: D1 B, D2 A, D3 A, D4 OpenSubtitles, D5 A).
//!
//! Käyttäjä lisää elokuvaan tai jaksoon tekstityksen hakemalla sen OpenSubtitles.comista tai lataamalla
//! oman tiedoston. Ydin tekee kaiken: API-avain ei mene selaimelle, ja tiedosto tarkistetaan ja muunnetaan
//! UTF-8-SRT:ksi ennen kuin se lähetetään Jellyfiniin (`POST /Videos/{id}/Subtitles`). Jellyfin tallentaa sen
//! omaan metatietokansioonsa (`SaveSubtitlesWithMedia` pois, media pysyy `:ro`), ajaa kohteen päivityksen itse
//! ja listaa tekstityksen ulkoisena raitana, joten verkkosoitin, TV-sovellus ja Chromecast näyttävät sen ilman
//! muutoksia.
//!
//! - `GET    /api/items/{id}/tekstitykset`            tila, lisätyt ja kiintiö (vain tietokanta)
//! - `GET    /api/items/{id}/tekstitykset/haku?kieli=fin`  haku palveluntarjoajalta (välimuisti 24 h)
//! - `POST   /api/items/{id}/tekstitykset`            lisää haettu tekstitys
//! - `POST   /api/items/{id}/tekstitykset/tiedosto?kieli=fin`  lisää oma `.srt` tai `.vtt` (enintään 2 Mt)
//! - `DELETE /api/items/{id}/tekstitykset/{lisays}`   poista itse lisätty (Jellyfinin poisto koskisi mitä tahansa
//!   ulkoista raitaa, myös median vieressä olevaa, joten poistoyksikkö on tämä moduuli)
//!
//! Oikeus: aikuisprofiili selaimessa (ei lapsiprofiili, ei televisio). Enintään `DEPLEX_SUBTITLES_PER_PROFILE`
//! lisäystä profiilia kohden ja `DEPLEX_SUBTITLES_PER_DAY` haettua tekstitystä palvelimelle vuorokaudessa.
//! OpenSubtitlesin ilmainen tili antaa 20 latausta vuorokaudessa, ja tili on koko perheen yhteinen.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    future::Future,
    pin::Pin,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
};
use base64::Engine as _;
use futures_util::StreamExt;
use regex::Regex;
use reqwest::{Method, StatusCode, header};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use time::OffsetDateTime;
use url::Url;
use uuid::Uuid;

use crate::{
    auth::session::Viewer,
    config::{AutoMode, SubtitlesConfig},
    db,
    error::{AppError, AppResult},
    media::{call, check_id, uid},
    microdvd,
    state::AppState,
};

/// Tiedoston enimmäiskoko sekä ladattaessa että Jellyfiniin lähetettäessä.
const MAX_BYTES: usize = microdvd::MAX_BYTES;
/// Enimmäismäärä vihjeitä (pitkässäkin elokuvassa alle 3 000).
const MAX_CUES: usize = 20_000;
const SEARCH_TTL: Duration = Duration::from_secs(24 * 3600);
const CACHE_MAX: usize = 500;
const RESULTS_MAX: usize = 25;
const TOKEN_TTL: Duration = Duration::from_secs(20 * 3600);
/// Jellyfin ajaa kohteen päivityksen itse latauksen jälkeen; odotetaan raidan ilmestymistä näin kauan.
const POLL_TOTAL: Duration = Duration::from_secs(25);
const POLL_STEP: Duration = Duration::from_millis(1500);
/// Hakuja enintään näin monta tiliä kohden kymmenessä minuutissa.
const SEARCHES_PER_10_MIN: i64 = 40;
/// OpenSubtitles-tiiviste lasketaan tiedoston ensimmäisestä ja viimeisestä näin monesta tavusta.
const HASH_CHUNK: u64 = 65_536;

/// Kieli: ytimen (ja Jellyfinin) kolmikirjaimiset koodit → OpenSubtitlesin koodit.
pub const LANGUAGES: &[(&str, &str)] = &[
    ("fin", "fi"),
    ("eng", "en"),
    ("swe", "sv"),
    ("nor", "no"),
    ("dan", "da"),
    ("isl", "is"),
    ("deu", "de"),
    ("fra", "fr"),
    ("spa", "es"),
    ("ita", "it"),
    ("por", "pt-pt,pt-br"),
    ("rus", "ru"),
    ("pol", "pl"),
    ("est", "et"),
    ("nld", "nl"),
    ("jpn", "ja"),
    ("kor", "ko"),
    ("zho", "zh-cn,zh-tw"),
    ("hin", "hi"),
    ("tha", "th"),
    ("tur", "tr"),
    ("ara", "ar"),
    ("sme", "se"),
];

pub fn os_codes(lang3: &str) -> Option<&'static str> {
    LANGUAGES.iter().find(|(a, _)| *a == lang3).map(|(_, b)| *b)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Movie,
    Episode,
}

impl Kind {
    fn api(self) -> &'static str {
        match self {
            Kind::Movie => "movie",
            Kind::Episode => "episode",
        }
    }
}

/// Kohde, jolle tekstitystä haetaan (Jellyfinin tiedoista).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Target {
    pub kind: Option<Kind>,
    pub title: String,
    pub year: Option<u32>,
    pub tmdb: Option<u64>,
    pub imdb: Option<u64>,
    pub parent_tmdb: Option<u64>,
    pub parent_imdb: Option<u64>,
    pub series_name: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
}

fn id_number(v: &Value) -> Option<u64> {
    let digits: String = v.as_str()?.chars().filter(char::is_ascii_digit).collect();
    digits.parse::<u64>().ok().filter(|n| *n > 0)
}

/// Jellyfinin kohde (ja jakson sarja) → haun tiedot. `None` = ei elokuva eikä jakso.
pub fn target_of(item: &Value, series: Option<&Value>) -> Option<Target> {
    let kind = match item["Type"].as_str()? {
        "Movie" => Kind::Movie,
        "Episode" => Kind::Episode,
        _ => return None,
    };
    let ids = &item["ProviderIds"];
    let mut t = Target {
        kind: Some(kind),
        title: item["Name"].as_str().unwrap_or("").to_string(),
        year: item["ProductionYear"].as_u64().and_then(|y| u32::try_from(y).ok()),
        tmdb: id_number(&ids["Tmdb"]),
        imdb: id_number(&ids["Imdb"]),
        ..Target::default()
    };
    if kind == Kind::Episode {
        t.series_name = item["SeriesName"].as_str().map(str::to_string);
        t.season = item["ParentIndexNumber"].as_u64().and_then(|n| u32::try_from(n).ok());
        t.episode = item["IndexNumber"].as_u64().and_then(|n| u32::try_from(n).ok());
        if let Some(s) = series {
            t.parent_tmdb = id_number(&s["ProviderIds"]["Tmdb"]);
            t.parent_imdb = id_number(&s["ProviderIds"]["Imdb"]);
        }
    }
    Some(t)
}

/// Haun parametrit OpenSubtitlesille (aakkosjärjestyksessä, kuten rajapinta suosittelee).
pub fn os_params(t: &Target, lang3: &str) -> AppResult<BTreeMap<&'static str, String>> {
    let langs = os_codes(lang3).ok_or_else(|| AppError::BadRequest("kieli ei kelpaa".into()))?;
    let mut p: BTreeMap<&'static str, String> = BTreeMap::new();
    p.insert("ai_translated", "exclude".into());
    p.insert("foreign_parts_only", "exclude".into());
    p.insert("languages", langs.into());
    p.insert("machine_translated", "exclude".into());
    p.insert("order_by", "download_count".into());
    p.insert("order_direction", "desc".into());
    match t.kind {
        Some(Kind::Movie) => {
            p.insert("type", "movie".into());
            if let Some(n) = t.tmdb {
                p.insert("tmdb_id", n.to_string());
            } else if let Some(n) = t.imdb {
                p.insert("imdb_id", n.to_string());
            } else {
                p.insert("query", t.title.to_lowercase());
                if let Some(y) = t.year {
                    p.insert("year", y.to_string());
                }
            }
        }
        Some(Kind::Episode) => {
            let (Some(s), Some(e)) = (t.season, t.episode) else {
                return Err(AppError::BadRequest("jakson kausi- ja jaksonumero puuttuvat".into()));
            };
            p.insert("type", "episode".into());
            p.insert("season_number", s.to_string());
            p.insert("episode_number", e.to_string());
            if let Some(n) = t.parent_tmdb {
                p.insert("parent_tmdb_id", n.to_string());
            } else if let Some(n) = t.parent_imdb {
                p.insert("parent_imdb_id", n.to_string());
            } else if let Some(name) = &t.series_name {
                p.insert("query", name.to_lowercase());
            } else {
                return Err(AppError::BadRequest("sarjan tiedot puuttuvat".into()));
            }
        }
        None => return Err(AppError::BadRequest("vain elokuville ja jaksoille".into())),
    }
    Ok(p)
}

/// Yksi hakutulos.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub file_id: u64,
    pub release: String,
    pub hearing_impaired: bool,
    pub trusted: bool,
    pub downloads: u64,
    pub rating: f64,
    pub fps: Option<f64>,
    pub title: Option<String>,
    pub year: Option<u32>,
    /// Täsmää tiedoston tiivisteeseen (`moviehash_match`): tekstitys on tehty juuri tälle tiedostolle.
    pub file_match: bool,
}

fn short(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect()
}

pub fn parse_hits(v: &Value) -> Vec<Hit> {
    v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let a = &d["attributes"];
            let file = a["files"].as_array()?.first()?;
            let file_id = file["file_id"].as_u64().or_else(|| file["file_id"].as_str()?.parse().ok())?;
            let release = a["release"].as_str().or_else(|| file["file_name"].as_str()).unwrap_or("");
            let fd = &a["feature_details"];
            Some(Hit {
                file_id,
                release: short(release, 200),
                hearing_impaired: a["hearing_impaired"].as_bool().unwrap_or(false),
                trusted: a["from_trusted"].as_bool().unwrap_or(false),
                downloads: a["download_count"].as_u64().unwrap_or(0),
                rating: a["ratings"].as_f64().unwrap_or(0.0),
                fps: a["fps"].as_f64().filter(|f| *f > 0.0),
                title: fd["title"].as_str().or_else(|| fd["movie_name"].as_str()).map(|s| short(s, 120)),
                year: fd["year"].as_u64().and_then(|y| u32::try_from(y).ok()),
                file_match: a["moviehash_match"].as_bool().unwrap_or(false),
            })
        })
        .collect()
}

fn sort_hits(hits: &mut [Hit]) {
    hits.sort_by(|a, b| b.file_match.cmp(&a.file_match).then(b.trusted.cmp(&a.trusted)).then(b.downloads.cmp(&a.downloads)));
}

/// Täyttötyön valinta täsmäävistä tuloksista: ei kuulovammaisille tarkoitettua, ensin luotettu, sitten ladatuin.
/// Vain tiedostoon täsmäävät kelpaavat; yhtään ei palauteta, jos mikään ei täsmää.
pub fn pick_best(hits: &[Hit]) -> Option<&Hit> {
    hits.iter()
        .filter(|h| h.file_match)
        .min_by(|a, b| {
            a.hearing_impaired
                .cmp(&b.hearing_impaired)
                .then(b.trusted.cmp(&a.trusted))
                .then(b.downloads.cmp(&a.downloads))
                .then(a.file_id.cmp(&b.file_id))
        })
}

/// OpenSubtitles-tiiviste ("moviehash"): tiedoston koko + kaikki 64-bittiset little-endian-sanat tiedoston
/// ensimmäisestä ja viimeisestä 64 kt:sta (ylivuoto ohitetaan). Alle 128 kt:n tiedostolle ei tiivistettä.
pub fn moviehash(size: u64, head: &[u8], tail: &[u8]) -> Option<String> {
    let n = usize::try_from(HASH_CHUNK).ok()?;
    if size < 2 * HASH_CHUNK || head.len() != n || tail.len() != n {
        return None;
    }
    let sum = |b: &[u8]| {
        b.chunks_exact(8)
            .fold(0u64, |acc, c| acc.wrapping_add(u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]])))
    };
    Some(format!("{:016x}", size.wrapping_add(sum(head)).wrapping_add(sum(tail))))
}

/// Tiedoston koko tavuina Jellyfinin kohteesta (`MediaSources[0].Size`).
pub fn media_size(item: &Value) -> Option<u64> {
    item["MediaSources"].as_array()?.first()?["Size"].as_u64().filter(|n| *n > 0)
}

/// Ladattu tiedosto.
pub struct Downloaded {
    pub bytes: Vec<u8>,
    pub file_name: String,
}

type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Tekstityslähde. Ensimmäinen on OpenSubtitles.com; SubDL tai Podnapisi voidaan lisätä samalla rajapinnalla.
pub trait Provider: Send + Sync {
    fn id(&self) -> &'static str;
    fn search<'a>(&'a self, t: &'a Target, lang3: &'a str) -> BoxFut<'a, AppResult<Vec<Hit>>>;
    fn download<'a>(&'a self, file_id: u64) -> BoxFut<'a, AppResult<Downloaded>>;
    /// Haku tiedoston tiivisteellä: vain tulokset, jotka täsmäävät juuri tähän tiedostoon.
    fn search_hash<'a>(&'a self, hash: &'a str, lang3: &'a str) -> BoxFut<'a, AppResult<Vec<Hit>>>;
    /// Jäljellä olevat lataukset, jos tiedetään (viimeisestä latausvastauksesta).
    fn remaining(&self) -> Option<u32>;
}

struct Token {
    value: String,
    base: Url,
    at: Instant,
}

/// Jäljellä olevat lataukset (vastaus `POST /download`).
struct Left {
    remaining: u32,
    until: OffsetDateTime,
}

pub struct OpenSubtitles {
    cfg: SubtitlesConfig,
    http: reqwest::Client,
    token: tokio::sync::Mutex<Option<Token>>,
    left: Mutex<Option<Left>>,
}

impl OpenSubtitles {
    pub fn new(cfg: &SubtitlesConfig) -> anyhow::Result<Self> {
        // beta.43.2 (T5): nimet vain julkisiin osoitteisiin (kehitystilassa myös paikallinen testipalvelin), ja
        // latauslinkin jokainen uudelleenohjaus (≤ 3) tarkistetaan samalla link_allowed-säännöllä kuin linkki itse:
        // kaapattu kolmas osapuoli ei voi ohjata ydintä kotiverkkoon.
        let base = cfg.url.clone();
        let http = reqwest::Client::builder()
            .user_agent(format!("Media v{}", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(30))
            .dns_resolver(std::sync::Arc::new(crate::omat::JulkinenNimi::new(cfg.dev)))
            .redirect(reqwest::redirect::Policy::custom(move |a| {
                if a.previous().len() >= 3 {
                    a.error("liian monta uudelleenohjausta")
                } else if !link_allowed(a.url(), &base) {
                    a.error("uudelleenohjaus OpenSubtitlesin ulkopuolelle estetty")
                } else {
                    a.follow()
                }
            }))
            .build()?;
        Ok(Self { cfg: cfg.clone(), http, token: tokio::sync::Mutex::new(None), left: Mutex::new(None) })
    }

    /// Deplex 0.3: tunnusten tarkistus ylläpidossa (kirjautuminen, ei latausta).
    pub(crate) async fn tarkista(&self) -> AppResult<()> {
        self.token(true).await.map(|_| ())
    }

    fn upstream(what: &str, e: reqwest::Error) -> AppError {
        AppError::Upstream(format!("OpenSubtitles {what}: {}", e.without_url()))
    }

    /// Kirjautuu ja antaa pääsytunnuksen sekä osoitteen, jota kutsut käyttävät. Tunniste pidetään muistissa 20 tuntia
    /// (rajapinta vanhentaa sen vuorokaudessa). VIP-tilit saavat omaa osoitetta; se hyväksytään vain, jos se on
    /// opensubtitles.com-nimen alla ja asetettu osoite on oletus.
    async fn token(&self, force: bool) -> AppResult<(String, Url)> {
        let mut guard = self.token.lock().await;
        if !force {
            if let Some(t) = guard.as_ref().filter(|t| t.at.elapsed() < TOKEN_TTL) {
                return Ok((t.value.clone(), t.base.clone()));
            }
        }
        let url = format!("{}/login", self.cfg.url.as_str().trim_end_matches('/'));
        let resp = self
            .http
            .post(url)
            .header("Api-Key", &self.cfg.api_key)
            .header("Accept", "application/json")
            .json(&json!({ "username": self.cfg.username, "password": self.cfg.password }))
            .send()
            .await
            .map_err(|e| Self::upstream("kirjautuminen", e))?;
        let status = resp.status();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(AppError::Upstream("OpenSubtitles hylkäsi tunnuksen tai API-avaimen".into()));
        }
        if !status.is_success() {
            return Err(AppError::Upstream(format!("OpenSubtitles kirjautuminen: {status}")));
        }
        let body: Value = resp.json().await.map_err(|e| Self::upstream("kirjautumisvastaus", e))?;
        let value = body["token"].as_str().filter(|t| !t.is_empty()).ok_or_else(|| AppError::Upstream("OpenSubtitles ei antanut tunnistetta".into()))?;
        let mut base = self.cfg.url.clone();
        if self.cfg.url.host_str() == Some("api.opensubtitles.com") {
            if let Some(h) = body["base_url"].as_str().map(|h| h.trim_end_matches('/').to_ascii_lowercase()) {
                if h == "api.opensubtitles.com" || (h.ends_with(".opensubtitles.com") && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')) {
                    if let Ok(u) = Url::parse(&format!("https://{h}/api/v1")) {
                        base = u;
                    }
                }
            }
        }
        *guard = Some(Token { value: value.to_string(), base: base.clone(), at: Instant::now() });
        Ok((value.to_string(), base))
    }

    fn check_left(&self) -> AppResult<()> {
        if let Some(l) = self.left.lock().expect("lukko").as_ref() {
            if l.remaining == 0 && OffsetDateTime::now_utc() < l.until {
                return Err(AppError::TooMany("OpenSubtitlesin päiväkiintiö on täynnä"));
            }
        }
        Ok(())
    }

    async fn request(&self, method: Method, path: &str, query: &[(&str, String)], body: Option<&Value>) -> AppResult<Value> {
        for attempt in 0..2 {
            let (token, base) = self.token(attempt == 1).await?;
            let mut req = self
                .http
                .request(method.clone(), format!("{}/{}", base.as_str().trim_end_matches('/'), path))
                .header("Api-Key", &self.cfg.api_key)
                .header("Accept", "application/json")
                .bearer_auth(&token);
            if !query.is_empty() {
                req = req.query(query);
            }
            if let Some(b) = body {
                req = req.json(b);
            }
            let resp = req.send().await.map_err(|e| Self::upstream(path, e))?;
            let status = resp.status();
            if status == StatusCode::UNAUTHORIZED && attempt == 0 {
                continue;
            }
            if status == StatusCode::NOT_ACCEPTABLE || status == StatusCode::TOO_MANY_REQUESTS {
                return Err(AppError::TooMany("OpenSubtitlesin kiintiö tai pyyntöraja on täynnä"));
            }
            if !status.is_success() {
                return Err(AppError::Upstream(format!("OpenSubtitles {path}: {status}")));
            }
            return resp.json::<Value>().await.map_err(|e| Self::upstream(path, e));
        }
        Err(AppError::Upstream("OpenSubtitles hylkäsi tunnisteen".into()))
    }

    async fn search_impl(&self, t: &Target, lang3: &str) -> AppResult<Vec<Hit>> {
        let params = os_params(t, lang3)?;
        let q: Vec<(&str, String)> = params.into_iter().collect();
        let v = self.request(Method::GET, "subtitles", &q, None).await?;
        Ok(parse_hits(&v))
    }

    /// Tiivisteellä haettaessa palautetaan vain tulokset, joissa rajapinta kertoo täsmäyksen (`moviehash_match`).
    /// Jos lippu puuttuu vastauksesta, tuloksia ei pidetä täsmäävinä (ei väärää varmuutta).
    async fn search_hash_impl(&self, hash: &str, lang3: &str) -> AppResult<Vec<Hit>> {
        if hash.len() != 16 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(AppError::BadRequest("tiiviste ei kelpaa".into()));
        }
        let langs = os_codes(lang3).ok_or_else(|| AppError::BadRequest("kieli ei kelpaa".into()))?;
        let mut p: BTreeMap<&'static str, String> = BTreeMap::new();
        p.insert("ai_translated", "exclude".into());
        p.insert("foreign_parts_only", "exclude".into());
        p.insert("languages", langs.into());
        p.insert("machine_translated", "exclude".into());
        p.insert("moviehash", hash.to_ascii_lowercase());
        p.insert("moviehash_match", "only".into());
        p.insert("order_by", "download_count".into());
        p.insert("order_direction", "desc".into());
        let q: Vec<(&str, String)> = p.into_iter().collect();
        let v = self.request(Method::GET, "subtitles", &q, None).await?;
        Ok(parse_hits(&v).into_iter().filter(|h| h.file_match).collect())
    }

    async fn download_impl(&self, file_id: u64) -> AppResult<Downloaded> {
        self.check_left()?;
        let v = self.request(Method::POST, "download", &[], Some(&json!({ "file_id": file_id, "sub_format": "srt" }))).await?;
        if let Some(rem) = v["remaining"].as_u64() {
            let until = v["reset_time_utc"]
                .as_str()
                .or_else(|| v["reset_time"].as_str())
                .and_then(|s| OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).ok())
                .unwrap_or_else(|| OffsetDateTime::now_utc() + time::Duration::hours(1));
            *self.left.lock().expect("lukko") = Some(Left { remaining: u32::try_from(rem).unwrap_or(u32::MAX), until });
        }
        let link = v["link"].as_str().and_then(|l| Url::parse(l).ok()).ok_or_else(|| AppError::Upstream("OpenSubtitles ei antanut latauslinkkiä".into()))?;
        if !link_allowed(&link, &self.cfg.url) {
            return Err(AppError::Upstream("OpenSubtitlesin latauslinkki ei kelpaa".into()));
        }
        let resp = self.http.get(link).send().await.map_err(|e| Self::upstream("lataus", e))?;
        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!("OpenSubtitles lataus: {}", resp.status())));
        }
        if resp.content_length().is_some_and(|n| n as usize > MAX_BYTES) {
            return Err(AppError::Conflict("tekstitys on liian suuri"));
        }
        let mut bytes: Vec<u8> = Vec::new();
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| Self::upstream("lataus", e))?;
            bytes.extend_from_slice(&chunk);
            if bytes.len() > MAX_BYTES {
                return Err(AppError::Conflict("tekstitys on liian suuri"));
            }
        }
        Ok(Downloaded { bytes, file_name: short(v["file_name"].as_str().unwrap_or(""), 200) })
    }
}

impl Provider for OpenSubtitles {
    fn id(&self) -> &'static str {
        "opensubtitles"
    }

    fn search<'a>(&'a self, t: &'a Target, lang3: &'a str) -> BoxFut<'a, AppResult<Vec<Hit>>> {
        Box::pin(self.search_impl(t, lang3))
    }

    fn download<'a>(&'a self, file_id: u64) -> BoxFut<'a, AppResult<Downloaded>> {
        Box::pin(self.download_impl(file_id))
    }

    fn search_hash<'a>(&'a self, hash: &'a str, lang3: &'a str) -> BoxFut<'a, AppResult<Vec<Hit>>> {
        Box::pin(self.search_hash_impl(hash, lang3))
    }

    fn remaining(&self) -> Option<u32> {
        let l = self.left.lock().expect("lukko");
        l.as_ref().filter(|l| OffsetDateTime::now_utc() < l.until).map(|l| l.remaining)
    }
}

/// Latauslinkki saa osoittaa vain OpenSubtitlesiin tai samaan osoitteeseen kuin asetettu rajapinta (testit).
pub fn link_allowed(link: &Url, base: &Url) -> bool {
    let Some(h) = link.host_str().map(str::to_ascii_lowercase) else {
        return false;
    };
    let ok_scheme = link.scheme() == "https" || (base.scheme() == "http" && link.scheme() == "http");
    ok_scheme
        && (h == "opensubtitles.com"
            || h.ends_with(".opensubtitles.com")
            || h == "opensubtitles.org"
            || h.ends_with(".opensubtitles.org")
            || Some(h.as_str()) == base.host_str().map(str::to_ascii_lowercase).as_deref())
}

// ------------------------------------------------------------ tiedoston käsittely

const CP1252_HIGH: [char; 32] = [
    '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{02C6}', '\u{2030}', '\u{0160}',
    '\u{2039}', '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}', '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}',
    '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
];

fn cp1252_byte(c: char) -> Option<u8> {
    // Latin-1-merkit (myös 0x80–0x9F:n ohjausmerkit, kun väliaikainen purku oli ISO-8859-1) menevät sellaisinaan;
    // Windows-1252:n erikoismerkit (€, „, ” …) taulusta.
    match c as u32 {
        0..=0xFF => Some(c as u32 as u8),
        _ => CP1252_HIGH.iter().position(|h| *h == c).map(|i| 0x80 + i as u8),
    }
}

/// UTF-16 (BOM) tai UTF-8 (BOM:lla tai ilman), muuten Windows-1252 (vanhat suomennokset).
fn decode_text(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        let le = bytes[0] == 0xFF;
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect();
        return String::from_utf16_lossy(&units);
    }
    fix_mojibake(microdvd::decode(bytes))
}

/// Tupla-UTF-8 ("Ã¤" ä:n tilalla): jos teksti on pelkkiä Latin-1/Windows-1252-merkkejä ja tavut muodostavat kelvollista
/// UTF-8:aa, käytetään sitä.
fn fix_mojibake(s: String) -> String {
    let pairs = s.matches('\u{00C3}').count();
    if pairs < 3 {
        return s;
    }
    let bytes: Option<Vec<u8>> = s.chars().map(cp1252_byte).collect();
    match bytes.and_then(|b| String::from_utf8(b).ok()) {
        Some(fixed) if fixed.matches('\u{00C3}').count() < pairs / 2 => fixed,
        _ => s,
    }
}

static TIMING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:(\d{1,3}):)?(\d{1,2}):(\d{2})[,.](\d{1,3})\s*-->\s*(?:(\d{1,3}):)?(\d{1,2}):(\d{2})[,.](\d{1,3})")
        .expect("kelvollinen lauseke")
});
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<[^>]*>").expect("kelvollinen lauseke"));
static ASS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\\[^}]*\}").expect("kelvollinen lauseke"));

fn frac_ms(s: &str) -> u64 {
    let mut d: String = s.chars().take(3).collect();
    while d.len() < 3 {
        d.push('0');
    }
    d.parse().unwrap_or(0)
}

fn millis(h: Option<&str>, m: &str, s: &str, f: &str) -> u64 {
    let h: u64 = h.and_then(|x| x.parse().ok()).unwrap_or(0);
    ((h * 60 + m.parse::<u64>().unwrap_or(0)) * 60 + s.parse::<u64>().unwrap_or(0)) * 1000 + frac_ms(f)
}

fn srt_time(ms: u64) -> String {
    format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

/// Yksi tekstirivi: ASS-koodit ja kaikki muut kuin `<i> <b> <u>` -merkinnät pois, ohjausmerkit pois.
fn clean_line(l: &str) -> String {
    let l = ASS.replace_all(l, "");
    let l = TAG.replace_all(&l, |c: &regex::Captures| {
        let t = c[0].to_ascii_lowercase();
        if matches!(t.as_str(), "<i>" | "</i>" | "<b>" | "</b>" | "<u>" | "</u>") { t } else { String::new() }
    });
    let l: String = l.chars().filter(|c| !c.is_control() || *c == '\t').collect::<String>().trim().to_string();
    // Pelkät tyhjät merkinnät (`<b></b>`) eivät ole tekstiä.
    if TAG.replace_all(&l, "").trim().is_empty() { String::new() } else { l }
}

/// Tarkistettu ja muunnettu tekstitys.
#[derive(Debug)]
pub struct Normalized {
    pub srt: String,
    pub cues: usize,
    pub sha256: String,
    /// ä, ö ja å -merkkien määrä (lokiin: suomen koodausvika näkyy nollana).
    pub umlauts: usize,
}

/// SRT tai WebVTT (mikä tahansa koodaus yllä) → UTF-8-SRT. `Err` kertoo syyn lokiin.
pub fn normalize(bytes: &[u8]) -> Result<Normalized, &'static str> {
    if bytes.is_empty() {
        return Err("tyhjä tiedosto");
    }
    if bytes.len() > MAX_BYTES {
        return Err("tiedosto on liian suuri");
    }
    let text = decode_text(bytes).replace("\r\n", "\n").replace('\r', "\n");
    if text.chars().filter(|c| *c == '\u{FFFD}').count() > 20 {
        return Err("merkistö ei ole luettavissa");
    }
    let mut blocks: Vec<Vec<&str>> = Vec::new();
    let mut cur: Vec<&str> = Vec::new();
    for l in text.lines() {
        if l.trim().is_empty() {
            if !cur.is_empty() {
                blocks.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(l);
        }
    }
    if !cur.is_empty() {
        blocks.push(cur);
    }
    let mut cues: Vec<(u64, u64, String)> = Vec::new();
    for b in &blocks {
        let Some((i, c)) = b.iter().take(3).enumerate().find_map(|(i, l)| TIMING.captures(l).map(|c| (i, c))) else {
            continue;
        };
        let start = millis(c.get(1).map(|m| m.as_str()), &c[2], &c[3], &c[4]);
        let end = millis(c.get(5).map(|m| m.as_str()), &c[6], &c[7], &c[8]);
        if end <= start {
            continue;
        }
        let lines: Vec<String> = b[i + 1..].iter().map(|l| clean_line(l)).filter(|l| !l.is_empty()).collect();
        if lines.is_empty() {
            continue;
        }
        cues.push((start, end, lines.join("\n")));
        if cues.len() > MAX_CUES {
            return Err("liikaa vihjeitä");
        }
    }
    if cues.is_empty() {
        return Err("ei tunnistettavia vihjeitä (tarvitaan SRT tai WebVTT)");
    }
    cues.sort_by_key(|c| c.0);
    let mut out = String::with_capacity(bytes.len());
    for (n, (s, e, t)) in cues.iter().enumerate() {
        out.push_str(&format!("{}\n{} --> {}\n{}\n\n", n + 1, srt_time(*s), srt_time(*e), t));
    }
    if out.len() > MAX_BYTES {
        return Err("tiedosto on liian suuri");
    }
    let umlauts = out.chars().filter(|c| "äöåÄÖÅ".contains(*c)).count();
    let sha256 = hex::encode(Sha256::digest(out.as_bytes()));
    Ok(Normalized { cues: cues.len(), srt: out, sha256, umlauts })
}

// ------------------------------------------------------------ Jellyfinin raidat

fn dirname(p: &str) -> &str {
    p.rsplit_once('/').map_or("", |(d, _)| d)
}

fn basename(p: &str) -> &str {
    p.rsplit_once('/').map_or(p, |(_, b)| b)
}

/// Kohteen tiedoston nimi (beta.41): vain nimi, ei kansiota. Ensisijaisesti `MediaSources[0].Path`, muuten kohteen `Path`.
/// Käyttöliittymä näyttää sen haun tulosten yllä, jotta tekstitysten julkaisunimiä voi verrata siihen.
pub fn media_file_name(item: &Value) -> Option<String> {
    let path = item["MediaSources"][0]["Path"]
        .as_str()
        .filter(|p| !p.is_empty())
        .or_else(|| item["Path"].as_str().filter(|p| !p.is_empty()))?;
    let name = basename(path).trim();
    (!name.is_empty()).then(|| name.chars().take(300).collect())
}

/// Ulkoinen tekstitysraita, joka ei ole median vieressä: eli ydin on lisännyt sen (Jellyfinin metatietokansio).
#[derive(Clone, Debug, PartialEq)]
pub struct InternalSub {
    pub name: String,
    pub index: i64,
}

/// Kohteen `MediaSources[0]`: kaikki ulkoiset tekstitykset, joiden kansio on eri kuin median.
pub fn internal_subs(item: &Value) -> Vec<InternalSub> {
    let src = &item["MediaSources"][0];
    let Some(media_path) = src["Path"].as_str().filter(|p| !p.is_empty()) else {
        return Vec::new();
    };
    let media_dir = dirname(media_path);
    src["MediaStreams"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["Type"] == "Subtitle" && s["IsExternal"] == true)
        .filter_map(|s| {
            let p = s["Path"].as_str()?;
            let index = s["Index"].as_i64()?;
            (dirname(p) != media_dir).then(|| InternalSub { name: basename(p).to_string(), index })
        })
        .collect()
}

/// Odottaville riveille (kieli, kuulovammaisille) ensimmäinen vapaa nimi, joka sopii Jellyfinin nimeämistapaan
/// `<video>.<kieli>[.forced][.sdh][.<n>].srt`. Tulos: (rivin järjestysnumero, nimi).
pub fn assign_names(pending: &[(String, bool)], subs: &[InternalSub], claimed: &HashSet<String>) -> Vec<(usize, String)> {
    let mut taken: HashSet<String> = claimed.clone();
    let mut out = Vec::new();
    for (i, (lang, hi)) in pending.iter().enumerate() {
        let sdh = if *hi { r"\.sdh" } else { "" };
        let Ok(re) = Regex::new(&format!(r"(?i)\.{}(\.forced)?{}(\.\d+)?\.srt$", regex::escape(lang), sdh)) else { continue };
        if let Some(s) = subs.iter().find(|s| !taken.contains(&s.name) && re.is_match(&s.name) && (*hi || !s.name.to_ascii_lowercase().contains(".sdh"))) {
            taken.insert(s.name.clone());
            out.push((i, s.name.clone()));
        }
    }
    out
}

// ------------------------------------------------------------ tila ja käsittelijät

pub struct Tekstitys {
    pub cfg: SubtitlesConfig,
    provider: Arc<dyn Provider>,
    cache: Mutex<HashMap<String, (Instant, Vec<Hit>)>>,
}

impl Tekstitys {
    pub fn new(cfg: &SubtitlesConfig) -> anyhow::Result<Self> {
        Ok(Self { cfg: cfg.clone(), provider: Arc::new(OpenSubtitles::new(cfg)?), cache: Mutex::new(HashMap::new()) })
    }

    fn cached(&self, key: &str) -> Option<Vec<Hit>> {
        let c = self.cache.lock().expect("lukko");
        c.get(key).filter(|(at, _)| at.elapsed() < SEARCH_TTL).map(|(_, h)| h.clone())
    }

    fn remember(&self, key: String, hits: Vec<Hit>) {
        let mut c = self.cache.lock().expect("lukko");
        if c.len() >= CACHE_MAX {
            c.retain(|_, (at, _)| at.elapsed() < SEARCH_TTL);
        }
        if c.len() >= CACHE_MAX {
            c.clear();
        }
        c.insert(key, (Instant::now(), hits));
    }
}

fn rfc3339(t: OffsetDateTime) -> Option<String> {
    t.format(&time::format_description::well_known::Rfc3339).ok()
}

/// Oikeus lisätä: aikuisprofiili selaimessa (D3 A). Lapsiprofiili ja televisio eivät.
fn can_add(v: &Viewer) -> bool {
    v.profile.kind != "child" && v.etatoisto.is_none() && v.auth.session.kind == "selain"
}

fn service(state: &AppState) -> AppResult<std::sync::Arc<Tekstitys>> {
    state.tekstitys.get().ok_or(AppError::NotFound)
}

fn gate(state: &AppState, v: &Viewer) -> AppResult<()> {
    service(state)?;
    if !can_add(v) {
        return Err(AppError::Forbidden("tekstitysten lisäys ei ole sallittu tälle profiilille"));
    }
    Ok(())
}

fn lang_of(s: &str) -> AppResult<String> {
    let l = s.trim().to_ascii_lowercase();
    if os_codes(&l).is_some() { Ok(l) } else { Err(AppError::BadRequest("kieli ei kelpaa".into())) }
}

/// Käytetyt lisäykset viimeisen 24 tunnin ajalta: (tämä profiili, palvelin lataamalla haetut).
async fn used(state: &AppState, profile: Uuid) -> AppResult<(i64, i64)> {
    let r = sqlx::query(
        "select count(*) filter (where profile_id = $1) as p, count(*) filter (where source = 'opensubtitles') as s \
         from tekstitys_lisays where created_at > now() - interval '24 hours'",
    )
    .bind(profile)
    .fetch_one(&state.db)
    .await?;
    Ok((r.get("p"), r.get("s")))
}

fn quota_json(t: &Tekstitys, used: (i64, i64)) -> Value {
    json!({
        "profileLeft": (i64::from(t.cfg.per_profile_day) - used.0).max(0),
        "serverLeft": (i64::from(t.cfg.per_day) - used.1).max(0),
    })
}

async fn added_json(state: &AppState, v: &Viewer, item: &str) -> AppResult<Vec<Value>> {
    let rows = sqlx::query(
        "select id, language, hearing_impaired, source, release_name, profile_id, profile_name, created_at, jf_name \
         from tekstitys_lisays where item_id = $1 and deleted_at is null order by created_at",
    )
    .bind(item)
    .fetch_all(&state.db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            let pid: Option<Uuid> = r.get("profile_id");
            let created: OffsetDateTime = r.get("created_at");
            let id: Uuid = r.get("id");
            json!({
                "id": id,
                "language": r.get::<String, _>("language"),
                "hearingImpaired": r.get::<bool, _>("hearing_impaired"),
                "source": r.get::<String, _>("source"),
                "release": r.get::<Option<String>, _>("release_name"),
                "addedBy": r.get::<String, _>("profile_name"),
                "mine": pid == Some(v.profile.id),
                "canDelete": pid == Some(v.profile.id) || v.auth.is_admin() || r.get::<String, _>("source") == "automaatti",
                "createdAt": rfc3339(created),
                "ready": r.get::<Option<String>, _>("jf_name").is_some(),
            })
        })
        .collect())
}

/// `GET /api/items/{id}/tekstitykset`: onko ominaisuus käytössä, saako profiili lisätä, lisätyt ja kiintiö.
pub async fn lista(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    let Some(t) = state.tekstitys.get() else {
        return Ok(Json(json!({ "enabled": false, "canAdd": false })));
    };
    if !can_add(&v) {
        return Ok(Json(json!({ "enabled": true, "canAdd": false })));
    }
    // Odottavat rivit yhdistetään Jellyfinin raitoihin, jos raita ehti ilmestyä vasta pyynnön jälkeen.
    let _ = resolve_pending(&state, &id).await;
    let used = used(&state, v.profile.id).await?;
    Ok(Json(json!({
        "enabled": true,
        "canAdd": true,
        "languages": LANGUAGES.iter().map(|(a, _)| *a).collect::<Vec<_>>(),
        "added": added_json(&state, &v, &id).await?,
        "quota": quota_json(&t, used),
    })))
}

/// Kohde profiilin omalla tunnuksella (ikärajat ja kirjastot pätevät) → haun tiedot.
async fn target(state: &AppState, v: &Viewer, id: &str) -> AppResult<Target> {
    let q = [uid(v), ("fields", "ProviderIds".into())];
    let item = call(state, v, Method::GET, &format!("/Items/{id}"), &q, None).await?;
    let series = match (item["Type"].as_str(), item["SeriesId"].as_str()) {
        (Some("Episode"), Some(sid)) if crate::media::valid_id(sid) => {
            call(state, v, Method::GET, &format!("/Items/{sid}"), &q, None).await.ok()
        }
        _ => None,
    };
    target_of(&item, series.as_ref()).ok_or_else(|| AppError::BadRequest("tekstityksiä voi lisätä vain elokuviin ja jaksoihin".into()))
}

#[derive(Deserialize)]
pub struct HakuKysely {
    kieli: Option<String>,
}

/// `GET /api/items/{id}/tekstitykset/haku?kieli=fin`
pub async fn hae(State(state): State<AppState>, v: Viewer, Path(id): Path<String>, Query(q): Query<HakuKysely>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    gate(&state, &v)?;
    let t = service(&state)?;
    let lang = lang_of(q.kieli.as_deref().unwrap_or("fin"))?;
    let recent: i64 = sqlx::query_scalar(
        "select count(*) from audit_log where account_id = $1 and event = 'tekstitys_haku' and at > now() - interval '10 minutes'",
    )
    .bind(v.auth.account.id)
    .fetch_one(&state.db)
    .await?;
    if recent >= SEARCHES_PER_10_MIN {
        return Err(AppError::TooMany("liian monta hakua kymmenessä minuutissa"));
    }
    let tg = target(&state, &v, &id).await?;
    let key = format!("{}|{lang}|{:?}", t.provider.id(), os_params(&tg, &lang)?);
    let (mut hits, cached) = match t.cached(&key) {
        Some(h) => (h, true),
        None => {
            let h = t.provider.search(&tg, &lang).await?;
            t.remember(key, h.clone());
            (h, false)
        }
    };
    // Tiedoston tiiviste: toinen haku palauttaa vain tähän tiedostoon täsmäävät. Yhdistetään samaan listaan ja
    // merkitään; jos tiivistettä tai hakua ei saada, lista on entisellään (ilman merkintöjä).
    let mut hash_fresh = false;
    let mut file_hash_known = false;
    let mut file_name: Option<String> = None;
    if let Some(item) = jf_item(&state, &id).await.ok() {
        file_name = media_file_name(&item);
        if let Some(hash) = file_hash(&state, &id, &item).await {
            file_hash_known = true;
            let hkey = format!("{}|{lang}|tiiviste|{hash}", t.provider.id());
            let matched = match t.cached(&hkey) {
                Some(m) => m,
                None => match t.provider.search_hash(&hash, &lang).await {
                    Ok(m) => {
                        hash_fresh = true;
                        t.remember(hkey, m.clone());
                        m
                    }
                    Err(e) => {
                        tracing::warn!(tapahtuma = "tekstitys", virhe = %e, "tiivistehaku ei onnistunut; lista ilman täsmäysmerkintöjä");
                        Vec::new()
                    }
                },
            };
            let ids: HashSet<u64> = matched.iter().map(|m| m.file_id).collect();
            for m in matched {
                if !hits.iter().any(|h| h.file_id == m.file_id) {
                    hits.push(m);
                }
            }
            for h in &mut hits {
                h.file_match = ids.contains(&h.file_id);
            }
        }
    }
    if !cached || hash_fresh {
        db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "tekstitys_haku", json!({ "kieli": lang, "tulokset": hits.len() })).await;
    }
    sort_hits(&mut hits);
    hits.truncate(RESULTS_MAX);
    let results: Vec<Value> = hits
        .iter()
        .map(|h| {
            json!({
                "id": h.file_id.to_string(),
                "language": lang,
                "release": h.release,
                "hearingImpaired": h.hearing_impaired,
                "trusted": h.trusted,
                "downloads": h.downloads,
                "rating": h.rating,
                "fps": h.fps,
                "title": h.title,
                "year": h.year,
                "fileMatch": h.file_match,
            })
        })
        .collect();
    Ok(Json(json!({
        "provider": t.provider.id(),
        "item": { "title": tg.series_name.clone().unwrap_or_else(|| tg.title.clone()), "episode": (tg.kind == Some(Kind::Episode)).then(|| tg.title.clone()), "year": tg.year },
        "language": lang,
        "results": results,
        "cached": cached,
        "fileHash": file_hash_known,
        "fileName": file_name,
    })))
}

async fn jf_item(state: &AppState, id: &str) -> AppResult<Value> {
    Ok(state.jf.admin(Method::GET, &format!("/Items/{id}"), &[("fields", "MediaSources,Path".into())], None).await?)
}

/// Lukee tiedoston palan Jellyfinin alkuperäisestä virrasta (`static=true`) Range-pyynnöllä. Jellyfinin pitää vastata
/// 206:lla ja täsmälleen pyydetyllä määrällä tavuja; muuten (esim. Range sivuutettu ja koko tiedosto tulossa)
/// keskeytetään heti, jottei kokonaista elokuvaa ladata.
async fn range_bytes(state: &AppState, id: &str, auth: &str, start: u64, len: u64) -> AppResult<Vec<u8>> {
    let url = format!("{}/Videos/{id}/stream", state.jf.base());
    let resp = state
        .jf
        .stream_client()
        .get(&url)
        .query(&[("static", "true"), ("mediaSourceId", id)])
        .header("Authorization", auth)
        .header(header::RANGE, format!("bytes={start}-{}", start + len - 1))
        .header(header::ACCEPT_ENCODING, "identity")
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| AppError::Upstream(format!("Jellyfin tiedoston luku: {}", e.without_url())))?;
    if resp.status() != StatusCode::PARTIAL_CONTENT {
        return Err(AppError::Upstream(format!("Jellyfin ei antanut tiedoston palaa ({})", resp.status())));
    }
    let want = usize::try_from(len).unwrap_or(usize::MAX);
    let mut out: Vec<u8> = Vec::with_capacity(want);
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| AppError::Upstream(format!("Jellyfin tiedoston luku: {}", e.without_url())))?;
        out.extend_from_slice(&chunk);
        if out.len() > want {
            return Err(AppError::Upstream("Jellyfin antoi pyydettyä enemmän tavuja".into()));
        }
    }
    if out.len() != want {
        return Err(AppError::Upstream("Jellyfin antoi pyydettyä vähemmän tavuja".into()));
    }
    Ok(out)
}

/// Kohteen tiedoston OpenSubtitles-tiiviste. Muistetaan kannassa (kohde + koko), joten tiedosto luetaan kerran;
/// jos koko muuttuu (tiedosto vaihdettu), tiiviste lasketaan uudelleen. `None` = ei laskettavissa (ei kokoa, liian
/// pieni tai Jellyfin ei antanut paloja); haku toimii silloin ilman tiivistettä.
async fn file_hash(state: &AppState, id: &str, item: &Value) -> Option<String> {
    let size = media_size(item).filter(|n| *n >= 2 * HASH_CHUNK)?;
    let size_db = i64::try_from(size).ok()?;
    if let Ok(Some(h)) = sqlx::query_scalar::<_, String>("select hash from tekstitys_tiiviste where item_id = $1 and size = $2")
        .bind(id)
        .bind(size_db)
        .fetch_optional(&state.db)
        .await
    {
        return Some(h);
    }
    let auth = state.jf.admin_header().await.ok()?;
    let head = range_bytes(state, id, &auth, 0, HASH_CHUNK).await;
    let tail = range_bytes(state, id, &auth, size - HASH_CHUNK, HASH_CHUNK).await;
    let (head, tail) = match (head, tail) {
        (Ok(h), Ok(t)) => (h, t),
        (a, b) => {
            let why = a.err().or_else(|| b.err()).map(|e| e.to_string()).unwrap_or_default();
            tracing::debug!(tapahtuma = "tekstitys", syy = %why, "tiedoston tiivistettä ei saatu");
            return None;
        }
    };
    let hash = moviehash(size, &head, &tail)?;
    let _ = sqlx::query(
        "insert into tekstitys_tiiviste (item_id, size, hash) values ($1, $2, $3) \
         on conflict (item_id) do update set size = excluded.size, hash = excluded.hash, computed_at = now()",
    )
    .bind(id)
    .bind(size_db)
    .bind(&hash)
    .execute(&state.db)
    .await;
    Some(hash)
}

/// Yhdistää odottavat rivit Jellyfinin raitoihin (nimen mukaan). Palauttaa, löytyikö jotain uutta.
async fn resolve_pending(state: &AppState, item: &str) -> AppResult<bool> {
    let pending = sqlx::query("select id, language, hearing_impaired from tekstitys_lisays where item_id = $1 and deleted_at is null and jf_name is null order by created_at")
        .bind(item)
        .fetch_all(&state.db)
        .await?;
    if pending.is_empty() {
        return Ok(false);
    }
    let claimed: HashSet<String> = sqlx::query_scalar::<_, String>("select jf_name from tekstitys_lisays where item_id = $1 and deleted_at is null and jf_name is not null")
        .bind(item)
        .fetch_all(&state.db)
        .await?
        .into_iter()
        .collect();
    let subs = internal_subs(&jf_item(state, item).await?);
    let keys: Vec<(String, bool)> = pending.iter().map(|r| (r.get::<String, _>("language"), r.get::<bool, _>("hearing_impaired"))).collect();
    let found = assign_names(&keys, &subs, &claimed);
    for (i, name) in &found {
        let rid: Uuid = pending[*i].get("id");
        sqlx::query("update tekstitys_lisays set jf_name = $2 where id = $1").bind(rid).bind(name).execute(&state.db).await?;
    }
    Ok(!found.is_empty())
}

/// Lisää normalisoidun tekstityksen: varaa rivin (kaksoisnapautus ei lähetä kahta), lähettää Jellyfiniin ja odottaa
/// raidan ilmestymistä.
#[allow(clippy::too_many_arguments)]
/// Kuka tekstityksen lisäsi: käyttäjä (tili ja profiili) tai täyttötyö (ei tiliä eikä profiilia).
struct Actor {
    account: Option<Uuid>,
    profile: Option<Uuid>,
    name: String,
}

impl Actor {
    fn of(v: &Viewer) -> Self {
        Self { account: Some(v.auth.account.id), profile: Some(v.profile.id), name: v.profile.name.clone() }
    }

    fn auto() -> Self {
        Self { account: None, profile: None, name: "automaattinen täyttö".into() }
    }
}

#[allow(clippy::too_many_arguments)]
async fn attach(
    state: &AppState,
    who: &Actor,
    item: &str,
    tg: &Target,
    lang: &str,
    hearing_impaired: bool,
    source: &str,
    provider_file: Option<u64>,
    release: Option<&str>,
    n: &Normalized,
    wait: bool,
) -> AppResult<Value> {
    let kind = tg.kind.map_or("movie", Kind::api);
    let inserted = sqlx::query(
        "insert into tekstitys_lisays (item_id, kind, tmdb_id, language, hearing_impaired, source, provider_file, release_name, \
         sha256, bytes, cues, content, account_id, profile_id, profile_name) \
         values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15) returning id",
    )
    .bind(item)
    .bind(kind)
    .bind(tg.tmdb.and_then(|x| i32::try_from(x).ok()))
    .bind(lang)
    .bind(hearing_impaired)
    .bind(source)
    .bind(provider_file.map(|f| f.to_string()))
    .bind(release.map(|r| short(r, 300)))
    .bind(&n.sha256)
    .bind(i32::try_from(n.srt.len()).unwrap_or(i32::MAX))
    .bind(i32::try_from(n.cues).unwrap_or(i32::MAX))
    .bind(&n.srt)
    .bind(who.account)
    .bind(who.profile)
    .bind(&who.name)
    .fetch_one(&state.db)
    .await;
    let row = match inserted {
        Ok(r) => r,
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => return Ok(json!({ "status": "exists" })),
        Err(e) => return Err(e.into()),
    };
    let rid: Uuid = row.get("id");
    let body = json!({
        "Language": lang,
        "Format": "srt",
        "IsForced": false,
        "IsHearingImpaired": hearing_impaired,
        "Data": base64::engine::general_purpose::STANDARD.encode(n.srt.as_bytes()),
    });
    if let Err(e) = state.jf.admin(Method::POST, &format!("/Videos/{item}/Subtitles"), &[], Some(&body)).await {
        // Varattu rivi pois: tekstitystä ei tullut, eikä sen pidä kuluttaa kiintiötä tai estää uutta yritystä.
        let _ = sqlx::query("delete from tekstitys_lisays where id = $1").bind(rid).execute(&state.db).await;
        return Err(e.into());
    }
    db::audit(
        &state.db,
        who.account,
        who.profile,
        "tekstitys",
        json!({ "id": rid, "kohde": item, "kieli": lang, "lahde": source, "vihjeita": n.cues, "ao": n.umlauts, "julkaisu": release.map(|r| short(r, 120)) }),
    )
    .await;
    tracing::info!(tapahtuma = "tekstitys", lahde = source, kieli = lang, vihjeita = n.cues, ao = n.umlauts, "tekstitys lisätty");
    if !wait {
        // Täyttötyö ei odota raitaa: se yhdistetään Jellyfinin raitaan, kun lista tai poisto seuraavan kerran haetaan.
        return Ok(json!({ "status": "pending", "id": rid }));
    }
    let deadline = Instant::now() + POLL_TOTAL;
    let mut ready = false;
    while Instant::now() < deadline {
        tokio::time::sleep(POLL_STEP).await;
        if resolve_pending(state, item).await.unwrap_or(false) {
            ready = true;
            break;
        }
    }
    Ok(json!({ "status": if ready { "added" } else { "pending" }, "id": rid }))
}

async fn check_quota(state: &AppState, v: &Viewer, server: bool) -> AppResult<()> {
    let t = service(state)?;
    let (p, s) = used(state, v.profile.id).await?;
    if p >= i64::from(t.cfg.per_profile_day) {
        return Err(AppError::TooMany("profiilin päivän tekstitysraja on täynnä"));
    }
    if server && s >= i64::from(t.cfg.per_day) {
        return Err(AppError::TooMany("palvelimen päivän tekstitysraja on täynnä"));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct LisaaBody {
    tarjoaja: String,
    tunniste: String,
    kieli: String,
    #[serde(default)]
    kuulovammaisille: bool,
    julkaisu: Option<String>,
}

/// `POST /api/items/{id}/tekstitykset`: lataa haetun tekstityksen ja lisää sen kohteelle.
pub async fn lisaa(State(state): State<AppState>, v: Viewer, Path(id): Path<String>, Json(b): Json<LisaaBody>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    gate(&state, &v)?;
    let t = service(&state)?;
    let lang = lang_of(&b.kieli)?;
    if b.tarjoaja != t.provider.id() {
        return Err(AppError::BadRequest("tuntematon tarjoaja".into()));
    }
    if b.tunniste.is_empty() || b.tunniste.len() > 20 || !b.tunniste.bytes().all(|c| c.is_ascii_digit()) {
        return Err(AppError::BadRequest("tunniste ei kelpaa".into()));
    }
    let file_id: u64 = b.tunniste.parse().map_err(|_| AppError::BadRequest("tunniste ei kelpaa".into()))?;
    let tg = target(&state, &v, &id).await?;
    let dup: Option<Uuid> = sqlx::query_scalar("select id from tekstitys_lisays where item_id = $1 and source in ($2, 'automaatti') and provider_file = $3 and deleted_at is null")
        .bind(&id)
        .bind(t.provider.id())
        .bind(file_id.to_string())
        .fetch_optional(&state.db)
        .await?;
    if dup.is_some() {
        return Ok(Json(json!({ "status": "exists" })));
    }
    check_quota(&state, &v, true).await?;
    let dl = t.provider.download(file_id).await?;
    let n = normalize(&dl.bytes).map_err(|why| {
        tracing::warn!(syy = why, tarjoaja = t.provider.id(), "ladattu tekstitys ei kelvannut");
        AppError::Conflict("ladattu tekstitys ei kelvannut (väärä muoto tai merkistö)")
    })?;
    let release = b.julkaisu.as_deref().filter(|r| !r.is_empty()).unwrap_or(&dl.file_name);
    Ok(Json(attach(&state, &Actor::of(&v), &id, &tg, &lang, b.kuulovammaisille, t.provider.id(), Some(file_id), Some(release), &n, true).await?))
}

#[derive(Deserialize)]
pub struct TiedostoKysely {
    kieli: String,
    #[serde(default)]
    kuulovammaisille: bool,
}

/// `POST /api/items/{id}/tekstitykset/tiedosto?kieli=fin`: oma `.srt` tai `.vtt` pyynnön runkona.
pub async fn tiedosto(State(state): State<AppState>, v: Viewer, Path(id): Path<String>, Query(q): Query<TiedostoKysely>, body: Bytes) -> AppResult<Json<Value>> {
    check_id(&id)?;
    gate(&state, &v)?;
    let lang = lang_of(&q.kieli)?;
    let tg = target(&state, &v, &id).await?;
    check_quota(&state, &v, false).await?;
    let n = normalize(&body).map_err(|why| AppError::BadRequest(format!("tiedosto ei kelpaa: {why}")))?;
    // Sama tiedosto samalle kohteelle ja kielelle ei kahta kertaa.
    let dup: Option<Uuid> = sqlx::query_scalar("select id from tekstitys_lisays where item_id = $1 and language = $2 and sha256 = $3 and deleted_at is null")
        .bind(&id)
        .bind(&lang)
        .bind(&n.sha256)
        .fetch_optional(&state.db)
        .await?;
    if dup.is_some() {
        return Ok(Json(json!({ "status": "exists" })));
    }
    Ok(Json(attach(&state, &Actor::of(&v), &id, &tg, &lang, q.kuulovammaisille, "tiedosto", None, None, &n, true).await?))
}

/// `DELETE /api/items/{id}/tekstitykset/{lisays}`: poistaa itse lisätyn (oma tai ylläpitäjä).
pub async fn poista(State(state): State<AppState>, v: Viewer, Path((id, lisays)): Path<(String, Uuid)>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    gate(&state, &v)?;
    let row = sqlx::query("select profile_id, source from tekstitys_lisays where id = $1 and item_id = $2 and deleted_at is null")
        .bind(lisays)
        .bind(&id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    let owner: Option<Uuid> = row.get("profile_id");
    let source: String = row.get("source");
    // Täyttötyön lisäämän (ei omistajaa) saa poistaa kuka tahansa tekstityksiä lisäävä profiili: jos se on väärin
    // ajastettu, sen pitää lähteä yhdellä napilla. Muut: lisääjä tai ylläpitäjä.
    if owner != Some(v.profile.id) && !v.auth.is_admin() && source != "automaatti" {
        return Err(AppError::Forbidden("vain lisääjä tai ylläpitäjä voi poistaa tekstityksen"));
    }
    let _ = resolve_pending(&state, &id).await;
    let name: Option<String> = sqlx::query_scalar("select jf_name from tekstitys_lisays where id = $1").bind(lisays).fetch_one(&state.db).await?;
    if let Some(name) = name {
        let subs = internal_subs(&jf_item(&state, &id).await?);
        match subs.iter().find(|s| s.name == name) {
            Some(s) => {
                state.jf.admin(Method::DELETE, &format!("/Videos/{id}/Subtitles/{}", s.index), &[], None).await?;
            }
            None => tracing::warn!(tapahtuma = "tekstitys", "poistettavaa tekstitystä ei löytynyt Jellyfinistä; merkitään poistetuksi"),
        }
    }
    sqlx::query("update tekstitys_lisays set deleted_at = now() where id = $1").bind(lisays).execute(&state.db).await?;
    if source == "automaatti" {
        // Poistettua ei lisätä uudelleen.
        auto_record(&state, &id, "poistettu", AutoMode::On, 0, None, Some("käyttäjä poisti")).await;
    }
    db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "tekstitys_poisto", json!({ "id": lisays, "kohde": id })).await;
    Ok(Json(json!({ "status": "deleted" })))
}

/// Ylläpidon Liitännäiset-näkymän tila.
pub async fn admin_tila(state: &AppState) -> Value {
    let Some(t) = state.tekstitys.get() else {
        return json!({ "configured": false });
    };
    let used: i64 = sqlx::query_scalar("select count(*) from tekstitys_lisays where source = 'opensubtitles' and created_at > now() - interval '24 hours'")
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);
    json!({
        "configured": true,
        "provider": t.provider.id(),
        "usedToday": used,
        "perDay": t.cfg.per_day,
        "perProfileDay": t.cfg.per_profile_day,
        "auto": auto_tila(state, &t).await,
    })
}

// ------------------------------------------------------------ automaattinen täyttö (beta.40)

/// Jakson pituus, kun koko kirjasto on käyty läpi: uudet elokuvat otetaan mukaan seuraavalla kierroksella.
const AUTO_IDLE: Duration = Duration::from_secs(6 * 3600);
/// Odotus, kun täyttö pysähtyy rajaan (päiväkatto, kiintiön varaus tai palveluntarjoajan raja).
const AUTO_WAIT: Duration = Duration::from_secs(10 * 60);
const AUTO_CHUNK: usize = 40;

fn auto_mode_name(m: AutoMode) -> &'static str {
    match m {
        AutoMode::Off => "off",
        AutoMode::Dry => "dry",
        AutoMode::On => "on",
    }
}

/// Onko elokuvalla jo suomenkielinen tekstitysraita (sisäänrakennettu tai ulkoinen)?
pub fn has_finnish(item: &Value) -> bool {
    let streams = item["MediaStreams"].as_array().or_else(|| item["MediaSources"].as_array()?.first()?["MediaStreams"].as_array());
    streams.is_some_and(|a| {
        a.iter().any(|s| {
            s["Type"].as_str() == Some("Subtitle") && matches!(s["Language"].as_str().map(str::to_ascii_lowercase).as_deref(), Some("fin" | "fi"))
        })
    })
}

async fn auto_record(state: &AppState, item: &str, status: &str, mode: AutoMode, hits: i32, file: Option<u64>, note: Option<&str>) {
    let mode_db = if mode == AutoMode::Dry { "dry" } else { "on" };
    let _ = sqlx::query(
        "insert into tekstitys_auto (item_id, status, mode, hits, provider_file, note) values ($1, $2, $3, $4, $5, $6) \
         on conflict (item_id) do update set status = excluded.status, mode = excluded.mode, hits = excluded.hits, \
         provider_file = excluded.provider_file, note = excluded.note, checked_at = now()",
    )
    .bind(item)
    .bind(status)
    .bind(mode_db)
    .bind(hits)
    .bind(file.map(|f| f.to_string()))
    .bind(note.map(|n| short(n, 200)))
    .execute(&state.db)
    .await;
}

async fn auto_tila(state: &AppState, t: &Tekstitys) -> Value {
    if t.cfg.auto == AutoMode::Off {
        return json!({ "mode": "off" });
    }
    let counts = sqlx::query("select status, count(*) as n from tekstitys_auto group by status").fetch_all(&state.db).await.unwrap_or_default();
    let mut by: serde_json::Map<String, Value> = serde_json::Map::new();
    for r in &counts {
        by.insert(r.get::<String, _>("status"), json!(r.get::<i64, _>("n")));
    }
    let added24: i64 = sqlx::query_scalar("select count(*) from tekstitys_lisays where source = 'automaatti' and created_at > now() - interval '24 hours'")
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);
    let last: Option<OffsetDateTime> = sqlx::query_scalar("select max(checked_at) from tekstitys_auto").fetch_one(&state.db).await.ok().flatten();
    json!({
        "mode": auto_mode_name(t.cfg.auto),
        "perDay": t.cfg.auto_per_day,
        "reserve": t.cfg.auto_reserve,
        "added24h": added24,
        "status": Value::Object(by),
        "last": last.and_then(rfc3339),
    })
}

/// Päiväkatto ja kiintiön varaus: palauttaa syyn, jos täyttö ei saa ladata nyt.
async fn auto_budget(state: &AppState, t: &Tekstitys) -> Result<(), &'static str> {
    let used: i64 = sqlx::query_scalar("select count(*) from tekstitys_lisays where source = 'automaatti' and created_at > now() - interval '24 hours'")
        .fetch_one(&state.db)
        .await
        .map_err(|_| "tietokanta ei vastannut")?;
    if used >= i64::from(t.cfg.auto_per_day) {
        return Err("täytön päiväkatto on täynnä");
    }
    if let Some(left) = t.provider.remaining() {
        if left < t.cfg.auto_reserve {
            return Err("palveluntarjoajan kiintiö on vähissä (varaus käsin lisäyksille)");
        }
    }
    Ok(())
}

enum Step {
    Next,
    Wait(&'static str),
}

async fn auto_pace(t: &Tekstitys) {
    if t.cfg.auto_pace_ms > 0 {
        tokio::time::sleep(Duration::from_millis(t.cfg.auto_pace_ms)).await;
    }
}

/// Yksi elokuva: ohita, jos suomi on jo tai tulos on tuore; muuten tiiviste → haku → (kuiva-ajossa kirjaus, muuten lataus).
async fn auto_item(state: &AppState, t: &Tekstitys, item: &Value) -> AppResult<Step> {
    let Some(id) = item["Id"].as_str().filter(|s| crate::media::valid_id(s)).map(str::to_ascii_lowercase) else {
        return Ok(Step::Next);
    };
    if has_finnish(item) {
        return Ok(Step::Next);
    }
    let mode = t.cfg.auto;
    if let Some(r) = sqlx::query(
        "select status, mode, checked_at > now() - interval '30 days' as tuore30, checked_at > now() - interval '1 day' as tuore1 \
         from tekstitys_auto where item_id = $1",
    )
    .bind(&id)
    .fetch_optional(&state.db)
    .await?
    {
        let (status, rmode): (String, String) = (r.get("status"), r.get("mode"));
        let (tuore30, tuore1): (bool, bool) = (r.get("tuore30"), r.get("tuore1"));
        let done = match status.as_str() {
            "lisatty" | "poistettu" => true,
            // Kuiva-ajon osuma odottaa varsinaista täyttöä; kuiva-ajossa sitä ei tehdä uudelleen.
            "osuma" => rmode == "dry" && mode == AutoMode::Dry && tuore30,
            "ei_loytynyt" | "ei_tiivistetta" => tuore30,
            _ => tuore1,
        };
        if done {
            return Ok(Step::Next);
        }
    }
    // Käyttäjän jo lisäämä (tai poistama) suomenkielinen tekstitys estää täytön.
    let own = sqlx::query(
        "select count(*) filter (where deleted_at is null) as aktiiviset, count(*) filter (where deleted_at is not null) as poistetut \
         from tekstitys_lisays where item_id = $1 and language = 'fin'",
    )
    .bind(&id)
    .fetch_one(&state.db)
    .await?;
    if own.get::<i64, _>("aktiiviset") > 0 {
        return Ok(Step::Next);
    }
    if own.get::<i64, _>("poistetut") > 0 {
        auto_record(state, &id, "poistettu", mode, 0, None, Some("tekstitys on poistettu aiemmin")).await;
        return Ok(Step::Next);
    }
    if mode == AutoMode::On {
        if let Err(why) = auto_budget(state, t).await {
            return Ok(Step::Wait(why));
        }
    }
    let Some(hash) = file_hash(state, &id, item).await else {
        auto_record(state, &id, "ei_tiivistetta", mode, 0, None, None).await;
        return Ok(Step::Next);
    };
    let hits = match t.provider.search_hash(&hash, "fin").await {
        Ok(h) => h,
        Err(AppError::TooMany(_)) => return Ok(Step::Wait("palveluntarjoajan pyyntö- tai päiväraja")),
        Err(e) => {
            auto_record(state, &id, "virhe", mode, 0, None, Some(&e.to_string())).await;
            auto_pace(t).await;
            return Ok(Step::Next);
        }
    };
    auto_pace(t).await;
    let Some(best) = pick_best(&hits) else {
        auto_record(state, &id, "ei_loytynyt", mode, 0, None, None).await;
        return Ok(Step::Next);
    };
    let n_hits = i32::try_from(hits.iter().filter(|h| h.file_match).count()).unwrap_or(i32::MAX);
    if mode != AutoMode::On {
        auto_record(state, &id, "osuma", mode, n_hits, Some(best.file_id), Some(&best.release)).await;
        return Ok(Step::Next);
    }
    let dl = match t.provider.download(best.file_id).await {
        Ok(d) => d,
        Err(AppError::TooMany(_)) => return Ok(Step::Wait("palveluntarjoajan päiväkiintiö on täynnä")),
        Err(e) => {
            auto_record(state, &id, "virhe", mode, n_hits, Some(best.file_id), Some(&e.to_string())).await;
            auto_pace(t).await;
            return Ok(Step::Next);
        }
    };
    auto_pace(t).await;
    let n = match normalize(&dl.bytes) {
        Ok(n) => n,
        Err(why) => {
            auto_record(state, &id, "virhe", mode, n_hits, Some(best.file_id), Some(&format!("tiedosto ei kelvannut: {why}"))).await;
            return Ok(Step::Next);
        }
    };
    let Some(tg) = target_of(item, None) else {
        return Ok(Step::Next);
    };
    match attach(state, &Actor::auto(), &id, &tg, "fin", best.hearing_impaired, "automaatti", Some(best.file_id), Some(&best.release), &n, false).await {
        Ok(_) => auto_record(state, &id, "lisatty", mode, n_hits, Some(best.file_id), Some(&best.release)).await,
        Err(e) => auto_record(state, &id, "virhe", mode, n_hits, Some(best.file_id), Some(&e.to_string())).await,
    }
    Ok(Step::Next)
}

/// Yksi kierros: kaikki elokuvat läpi. `Ok(None)` = valmis, `Ok(Some(syy))` = pysähtyi rajaan.
async fn auto_pass(state: &AppState, t: &Tekstitys) -> AppResult<Option<&'static str>> {
    let q = vec![
        ("includeItemTypes", "Movie".to_string()),
        ("recursive", "true".to_string()),
        ("fields", "ProviderIds".to_string()),
        ("enableImages", "false".to_string()),
        ("enableUserData", "false".to_string()),
    ];
    let all = state.jf.admin(Method::GET, "/Items", &q, None).await?;
    let ids: Vec<String> = all["Items"].as_array().into_iter().flatten().filter_map(|i| i["Id"].as_str().map(str::to_string)).collect();
    for chunk in ids.chunks(AUTO_CHUNK) {
        let q = vec![
            ("ids", chunk.join(",")),
            ("fields", "MediaStreams,MediaSources,ProviderIds,Path".to_string()),
            ("enableImages", "false".to_string()),
            ("enableUserData", "false".to_string()),
        ];
        let r = state.jf.admin(Method::GET, "/Items", &q, None).await?;
        for item in r["Items"].as_array().into_iter().flatten() {
            if let Step::Wait(why) = auto_item(state, t, item).await? {
                return Ok(Some(why));
            }
        }
    }
    Ok(None)
}

/// Taustatyö: ei tee mitään, ellei `DEPLEX_SUBTITLES_AUTO` ole `dry` tai `on`. Kuiva-ajo hakee ja kirjaa, ei lataa.
pub async fn run(state: AppState) {
    let Some(t) = state.tekstitys.get() else {
        return;
    };
    if t.cfg.auto == AutoMode::Off {
        return;
    }
    // Testeissä (pyyntöväli 0) ei odotella minuutteja.
    let fast = t.cfg.auto_pace_ms == 0;
    tracing::info!(tapahtuma = "tekstitys_auto", tila = auto_mode_name(t.cfg.auto), "täyttötyö käynnistyy");
    if !fast {
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
    loop {
        if !state.jf.status().await.ready {
            tokio::time::sleep(if fast { Duration::from_millis(500) } else { Duration::from_secs(10) }).await;
            continue;
        }
        let wait = match auto_pass(&state, &t).await {
            Ok(None) => {
                tracing::info!(tapahtuma = "tekstitys_auto", "kierros valmis");
                if fast { Duration::from_secs(2) } else { AUTO_IDLE }
            }
            Ok(Some(why)) => {
                tracing::info!(tapahtuma = "tekstitys_auto", syy = why, "täyttö odottaa");
                if fast { Duration::from_secs(2) } else { AUTO_WAIT }
            }
            Err(e) => {
                tracing::warn!(tapahtuma = "tekstitys_auto", virhe = %e, "täyttökierros keskeytyi");
                if fast { Duration::from_secs(2) } else { AUTO_WAIT }
            }
        };
        tokio::time::sleep(wait).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn movie() -> Target {
        Target { kind: Some(Kind::Movie), title: "Itse ilkimys".into(), year: Some(2010), tmdb: Some(20352), ..Target::default() }
    }

    #[test]
    fn kielet() {
        assert_eq!(os_codes("fin"), Some("fi"));
        assert_eq!(os_codes("zho"), Some("zh-cn,zh-tw"));
        assert_eq!(os_codes("xxx"), None);
        assert!(lang_of("FIN").is_ok());
        assert!(lang_of("fi").is_err());
        assert!(lang_of("../x").is_err());
    }

    #[test]
    fn kohde_jellyfinista() {
        let item = json!({ "Type": "Movie", "Name": "X", "ProductionYear": 2010, "ProviderIds": { "Tmdb": "20352", "Imdb": "tt1323594" } });
        let t = target_of(&item, None).unwrap();
        assert_eq!((t.tmdb, t.imdb, t.year), (Some(20352), Some(1323594), Some(2010)));
        let ep = json!({ "Type": "Episode", "Name": "Pilotti", "SeriesName": "Sarja", "ParentIndexNumber": 2, "IndexNumber": 5, "ProviderIds": {} });
        let series = json!({ "ProviderIds": { "Tmdb": "1399" } });
        let t = target_of(&ep, Some(&series)).unwrap();
        assert_eq!((t.parent_tmdb, t.season, t.episode), (Some(1399), Some(2), Some(5)));
        assert!(target_of(&json!({ "Type": "Series" }), None).is_none());
        assert!(target_of(&json!({ "Type": "MusicAlbum" }), None).is_none());
    }

    #[test]
    fn haun_parametrit() {
        let p = os_params(&movie(), "fin").unwrap();
        assert_eq!(p["tmdb_id"], "20352");
        assert_eq!(p["languages"], "fi");
        assert_eq!(p["type"], "movie");
        assert_eq!(p["ai_translated"], "exclude");
        // Aakkosjärjestys (rajapinnan suositus).
        let keys: Vec<_> = p.keys().copied().collect();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        assert_eq!(keys, sorted);
        // Ilman tunnuksia nimi ja vuosi.
        let t = Target { tmdb: None, ..movie() };
        let p = os_params(&t, "eng").unwrap();
        assert_eq!((p["query"].as_str(), p["year"].as_str()), ("itse ilkimys", "2010"));
        // Jakso: sarjan tunnus + kausi + jakso; ilman numeroita virhe.
        let ep = Target { kind: Some(Kind::Episode), parent_tmdb: Some(1399), season: Some(2), episode: Some(5), ..Target::default() };
        let p = os_params(&ep, "fin").unwrap();
        assert_eq!((p["parent_tmdb_id"].as_str(), p["season_number"].as_str(), p["episode_number"].as_str()), ("1399", "2", "5"));
        assert!(os_params(&Target { season: None, ..ep.clone() }, "fin").is_err());
        assert!(os_params(&movie(), "xx").is_err());
    }

    #[test]
    fn hakutulokset() {
        let v = json!({ "data": [
            { "id": "1", "attributes": { "language": "fi", "release": "Itse.ilkimys.2010.720p", "download_count": 500, "hearing_impaired": false,
              "from_trusted": true, "ratings": 8.5, "fps": 23.976, "feature_details": { "title": "Despicable Me", "year": 2010 },
              "files": [ { "file_id": 998877, "file_name": "a.srt" } ] } },
            { "id": "2", "attributes": { "files": [] } },
            { "id": "3", "attributes": { "download_count": 900, "files": [ { "file_id": "123", "file_name": "b.srt" } ] } } ] });
        let mut hits = parse_hits(&v);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].file_id, 998877);
        assert_eq!(hits[1].file_id, 123);
        assert_eq!(hits[1].release, "b.srt");
        sort_hits(&mut hits);
        assert_eq!(hits[0].file_id, 998877, "luotettu ensin latausmäärästä huolimatta");
        // Tiedostoon täsmäävä menee kaiken edelle.
        hits[1].file_match = true;
        sort_hits(&mut hits);
        assert_eq!(hits[0].file_id, 123, "täsmäävä ensin luotetusta huolimatta");
    }

    #[test]
    fn tiivisteen_laskenta() {
        // Viitearvot lasketettu erillisellä Python-toteutuksella (OpenSubtitlesin esimerkkialgoritmi).
        let head: Vec<u8> = (0..65_536u32).map(|i| ((i * 7) % 251) as u8).collect();
        let tail: Vec<u8> = (0..65_536u32).map(|i| ((i * 13 + 5) % 251) as u8).collect();
        assert_eq!(moviehash(200_000, &head, &tail).as_deref(), Some("d20a519dcd13417a"));
        let zero = vec![0u8; 65_536];
        assert_eq!(moviehash(131_072, &zero, &zero).as_deref(), Some("0000000000020000"));
        // Ylivuoto kiertää ympäri, ei kaadu.
        let ff = vec![255u8; 65_536];
        assert_eq!(moviehash(1u64 << 63, &ff, &ff).as_deref(), Some("7fffffffffffc000"));
        // Liian pieni tiedosto tai väärän mittaiset palat: ei tiivistettä.
        assert_eq!(moviehash(131_071, &zero, &zero), None);
        assert_eq!(moviehash(200_000, &zero[..100], &zero), None);
        assert_eq!(media_size(&json!({ "MediaSources": [{ "Size": 123456 }] })), Some(123_456));
        assert_eq!(media_size(&json!({ "MediaSources": [] })), None);
        assert_eq!(media_size(&json!({ "MediaSources": [{ "Size": 0 }] })), None);
    }

    fn hit(id: u64, matched: bool, hi: bool, trusted: bool, downloads: u64) -> Hit {
        Hit {
            file_id: id,
            release: String::new(),
            hearing_impaired: hi,
            trusted,
            downloads,
            rating: 0.0,
            fps: None,
            title: None,
            year: None,
            file_match: matched,
        }
    }

    #[test]
    fn suomi_on_jo() {
        let with = json!({ "MediaStreams": [{ "Type": "Audio", "Language": "fin" }, { "Type": "Subtitle", "Language": "FIN" }] });
        assert!(has_finnish(&with));
        assert!(has_finnish(&json!({ "MediaStreams": [{ "Type": "Subtitle", "Language": "fi" }] })));
        // Suomenkielinen ääni ei ole tekstitys; englanti ei ole suomi.
        assert!(!has_finnish(&json!({ "MediaStreams": [{ "Type": "Audio", "Language": "fin" }, { "Type": "Subtitle", "Language": "eng" }] })));
        assert!(!has_finnish(&json!({ "MediaStreams": [] })));
        assert!(!has_finnish(&json!({})));
        // MediaSources-haara, kun yläkerran MediaStreams puuttuu.
        assert!(has_finnish(&json!({ "MediaSources": [{ "MediaStreams": [{ "Type": "Subtitle", "Language": "fin" }] }] })));
    }

    #[test]
    fn taytto_valitsee_vain_tasmaavan() {
        // Mikään ei täsmää: ei valintaa, vaikka latauksia olisi paljon.
        assert!(pick_best(&[hit(1, false, false, true, 9000)]).is_none());
        // Täsmäävistä: ei kuulovammaisille, sitten luotettu, sitten ladatuin, sitten pienin tunnus.
        let hits = [hit(1, true, true, true, 900), hit(2, true, false, false, 50), hit(3, true, false, true, 10), hit(4, true, false, true, 40)];
        assert_eq!(pick_best(&hits).map(|h| h.file_id), Some(4));
        let only_hi = [hit(7, true, true, true, 5)];
        assert_eq!(pick_best(&only_hi).map(|h| h.file_id), Some(7), "kuulovammaisten tekstitys kelpaa, jos muuta ei ole");
        let tie = [hit(9, true, false, true, 10), hit(8, true, false, true, 10)];
        assert_eq!(pick_best(&tie).map(|h| h.file_id), Some(8));
    }

    #[test]
    fn latauslinkki() {
        let base = Url::parse("https://api.opensubtitles.com/api/v1").unwrap();
        assert!(link_allowed(&Url::parse("https://dl.opensubtitles.com/x").unwrap(), &base));
        assert!(link_allowed(&Url::parse("https://dl.opensubtitles.org/x").unwrap(), &base));
        assert!(!link_allowed(&Url::parse("https://opensubtitles.com.evil.test/x").unwrap(), &base));
        assert!(!link_allowed(&Url::parse("http://dl.opensubtitles.com/x").unwrap(), &base));
        assert!(!link_allowed(&Url::parse("https://169.254.169.254/x").unwrap(), &base));
        let dev = Url::parse("http://127.0.0.1:9900/api/v1").unwrap();
        assert!(link_allowed(&Url::parse("http://127.0.0.1:9900/dl/1").unwrap(), &dev));
        assert!(!link_allowed(&Url::parse("http://evil.test/dl/1").unwrap(), &dev));
    }

    const SRT: &str = "1\r\n00:00:01,000 --> 00:00:03,500\r\nHei, mitä kuuluu?\r\n\r\n2\r\n00:00:04,000 --> 00:00:06,000\r\n<i>Hyvää päivää</i>\r\n<font color=\"red\">Ääkköset</font> {\\an8}toimivat\r\n\r\n";

    #[test]
    fn utf8_srt() {
        let n = normalize(SRT.as_bytes()).unwrap();
        assert_eq!(n.cues, 2);
        assert!(n.srt.starts_with("1\n00:00:01,000 --> 00:00:03,500\nHei, mitä kuuluu?\n\n2\n"));
        assert!(n.srt.contains("<i>Hyvää päivää</i>\nÄäkköset toimivat\n"), "{}", n.srt);
        assert!(!n.srt.contains("font") && !n.srt.contains("\\an8") && !n.srt.contains('\r'));
        assert!(n.umlauts >= 8);
        assert_eq!(n.sha256.len(), 64);
    }

    #[test]
    fn windows_1252_ja_bom() {
        // "Hei, mitä kuuluu? Ääni ö å" Windows-1252:na.
        let mut b = b"1\n00:00:01,000 --> 00:00:02,000\nHei, mit".to_vec();
        b.extend_from_slice(&[0xE4]);
        b.extend_from_slice(b" kuuluu? ");
        b.extend_from_slice(&[0xC4, 0xF6, 0xE5]);
        b.extend_from_slice(b"\n\n");
        let n = normalize(&b).unwrap();
        assert!(n.srt.contains("mitä kuuluu? Äöå"), "{}", n.srt);
        assert_eq!(n.umlauts, 4);
        // UTF-8 + BOM
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice(SRT.as_bytes());
        assert_eq!(normalize(&bom).unwrap().cues, 2);
    }

    #[test]
    fn utf16() {
        let mut b = vec![0xFF, 0xFE];
        for u in "1\n00:00:01,000 --> 00:00:02,000\nÄäni\n\n".encode_utf16() {
            b.extend_from_slice(&u.to_le_bytes());
        }
        let n = normalize(&b).unwrap();
        assert!(n.srt.contains("Ääni"));
    }

    #[test]
    fn tupla_utf8() {
        // "mitä kuuluu? Ääni ö" kahteen kertaan UTF-8:ksi koodattuna (Latin-1:n kautta).
        let good = "1\n00:00:01,000 --> 00:00:02,000\nmitä kuuluu? Ääni ö, päivää, hänen\n\n";
        let double: String = good.bytes().map(|b| b as char).collect();
        let n = normalize(double.as_bytes()).unwrap();
        assert!(n.srt.contains("mitä kuuluu? Ääni ö, päivää, hänen"), "{}", n.srt);
    }

    #[test]
    fn webvtt() {
        let vtt = "WEBVTT\n\nNOTE kommentti\n\nintro\n00:01.000 --> 00:03.000 align:start\nEnsimmäinen\n\n01:00:00.500 --> 01:00:02.000\nToinen\nrivi\n\n";
        let n = normalize(vtt.as_bytes()).unwrap();
        assert_eq!(n.cues, 2);
        assert!(n.srt.contains("00:00:01,000 --> 00:00:03,000\nEnsimmäinen"));
        assert!(n.srt.contains("01:00:00,500 --> 01:00:02,000\nToinen\nrivi"));
    }

    #[test]
    fn virheelliset_tiedostot() {
        assert!(normalize(b"").is_err());
        assert!(normalize(b"ei tekstitys").is_err());
        assert!(normalize(&vec![b'a'; MAX_BYTES + 1]).is_err());
        // Loppu ennen alkua: vihje pois.
        assert!(normalize(b"1\n00:00:05,000 --> 00:00:02,000\nx\n\n").is_err());
        // Tyhjä teksti: vihje pois.
        assert!(normalize(b"1\n00:00:01,000 --> 00:00:02,000\n<b></b>\n\n").is_err());
    }

    #[test]
    fn jarjestys_ja_html() {
        let src = "2\n00:00:10,000 --> 00:00:11,000\n<script>alert(1)</script>Toinen\n\n1\n00:00:01,000 --> 00:00:02,000\nEnsin\n\n";
        let n = normalize(src.as_bytes()).unwrap();
        assert!(n.srt.starts_with("1\n00:00:01,000"));
        assert!(!n.srt.contains("<script"), "{}", n.srt);
    }

    #[test]
    fn raidat_ja_nimet() {
        let item = json!({ "MediaSources": [ { "Path": "/media/elokuvat/Itse ilkimys (2010)/Itse ilkimys.mkv", "MediaStreams": [
            { "Type": "Video", "Index": 0 },
            { "Type": "Subtitle", "Index": 2, "IsExternal": true, "Path": "/media/elokuvat/Itse ilkimys (2010)/Itse ilkimys.eng.srt" },
            { "Type": "Subtitle", "Index": 3, "IsExternal": true, "Path": "/config/metadata/library/ab/abc/Itse ilkimys.fin.srt" },
            { "Type": "Subtitle", "Index": 4, "IsExternal": true, "Path": "/config/metadata/library/ab/abc/Itse ilkimys.fin.sdh.srt" },
            { "Type": "Subtitle", "Index": 5, "IsExternal": true, "Path": "/config/metadata/library/ab/abc/Itse ilkimys.fin.0.srt" },
            { "Type": "Subtitle", "Index": 1, "IsExternal": false, "Path": "" } ] } ] });
        let subs = internal_subs(&item);
        assert_eq!(subs.iter().map(|s| s.index).collect::<Vec<_>>(), vec![3, 4, 5], "vain median ulkopuolella olevat");
        // Kaksi odottavaa suomea (ei kuulovammaisille) + yksi kuulovammaisille.
        let pending = vec![("fin".to_string(), false), ("fin".to_string(), true), ("fin".to_string(), false)];
        let got = assign_names(&pending, &subs, &HashSet::new());
        assert_eq!(got, vec![(0, "Itse ilkimys.fin.srt".to_string()), (1, "Itse ilkimys.fin.sdh.srt".to_string()), (2, "Itse ilkimys.fin.0.srt".to_string())]);
        // Jo varattu nimi ei mene uudelleen.
        let claimed: HashSet<String> = ["Itse ilkimys.fin.srt".to_string()].into();
        let got = assign_names(&[("fin".to_string(), false)], &subs, &claimed);
        assert_eq!(got, vec![(0, "Itse ilkimys.fin.0.srt".to_string())]);
        // Eri kieli ei sovi.
        assert!(assign_names(&[("swe".to_string(), false)], &subs, &HashSet::new()).is_empty());
        // Ilman median polkua ei voi päätellä mitään.
        assert!(internal_subs(&json!({ "MediaSources": [ { "MediaStreams": [] } ] })).is_empty());
    }

    #[test]
    fn tiedoston_nimi() {
        let item = json!({ "Path": "/media/elokuvat/Vanha.2001.mkv", "MediaSources": [ { "Path": "/media/elokuvat/Itse ilkimys (2010)/Itse.ilkimys.2010.1080p.BluRay.x264-RYHMÄ.mkv" } ] });
        assert_eq!(media_file_name(&item).as_deref(), Some("Itse.ilkimys.2010.1080p.BluRay.x264-RYHMÄ.mkv"), "ensisijaisesti MediaSources[0], vain nimi");
        assert_eq!(media_file_name(&json!({ "Path": "/media/elokuvat/Vanha.2001.mkv", "MediaSources": [ { "Path": "" } ] })).as_deref(), Some("Vanha.2001.mkv"), "tyhjä lähdepolku → kohteen Path");
        assert_eq!(media_file_name(&json!({ "Path": "Pelkka nimi.mp4" })).as_deref(), Some("Pelkka nimi.mp4"), "ilman kansiota");
        assert_eq!(media_file_name(&json!({ "MediaSources": [ { "Path": "/media/elokuvat/" } ] })), None, "kansio ilman tiedostoa");
        assert_eq!(media_file_name(&json!({})), None);
        let pitka = format!("/a/{}.mkv", "x".repeat(500));
        assert_eq!(media_file_name(&json!({ "Path": pitka })).map(|n| n.chars().count()), Some(300), "pituus rajataan");
    }

    #[test]
    fn aika() {
        assert_eq!(srt_time(3_723_456), "01:02:03,456");
        assert_eq!(frac_ms("5"), 500);
        assert_eq!(frac_ms("05"), 50);
        assert_eq!(frac_ms("123"), 123);
    }
}
