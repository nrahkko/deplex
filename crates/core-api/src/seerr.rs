//! Seerr-asiakas (beta.18, päätös 31.10.2026): toiveet ja trailerit.
//!
//! - Toive: käyttäjä hakee elokuvaa tai sarjaa, jota kirjastossa ei ole, ja toivoo sitä.
//!   Ydin lähettää toiveen Seerriin, ja Seerr hoitaa Radarrin ja Sonarrin. Pääprofiilin
//!   toive lähtee tilin omalla Seerr-käyttäjällä (ylläpitäjällä `DEPLEX_SEERR_ADMIN_USER`, muilla
//!   sähköpostiosoitteen mukaan), muiden
//!   profiilien toiveet toivekäyttäjällä, jolla on vain toiveoikeus: ne odottavat
//!   ylläpitäjän hyväksyntää Seerrissä.
//! - Traileri: Jellyfinin `RemoteTrailers` kattaa vain osan elokuvista, joten puuttuvat
//!   haetaan Seerrin TMDb-tiedoista (`relatedVideos`). Tulos pidetään muistissa vuorokauden.
//! - Lisämateriaalit (1.5): samat TMDb-videot (kulissien takaa, featuretteja, klippejä …) samasta välimuistista.
//!
//! API-avain kulkee vain otsakkeessa `X-Api-Key` eikä päädy lokiin.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use anyhow::Result;
use reqwest::{Method, StatusCode};
use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    config::SeerrConfig,
    error::{AppError, AppResult},
};

const TRAILER_TTL: Duration = Duration::from_secs(24 * 3600);
const USERS_TTL: Duration = Duration::from_secs(600);
const CACHE_MAX: usize = 5000;
const OVERVIEW_MAX: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Movie,
    Series,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "movie" => Some(Kind::Movie),
            "series" => Some(Kind::Series),
            _ => None,
        }
    }

    /// Nimi ytimen rajapinnassa.
    pub fn api(self) -> &'static str {
        match self {
            Kind::Movie => "movie",
            Kind::Series => "series",
        }
    }

    /// Nimi Seerrin rajapinnassa.
    fn seerr(self) -> &'static str {
        match self {
            Kind::Movie => "movie",
            Kind::Series => "tv",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Trailer {
    #[serde(rename = "youtubeId")]
    pub youtube_id: String,
    pub name: String,
}

/// Toiveen lähetyksen tulos: `pending`, `approved` tai `exists`, ja Seerrin pyynnön numero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub outcome: &'static str,
    pub request_id: Option<u32>,
}

/// Elokuvan tai sarjan tiedot Seerristä (TMDb suomeksi) ja Seerrin tila.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub title: String,
    pub year: Option<u32>,
    /// TMDb-julisteen tiedostonimi.
    pub poster: Option<String>,
    /// `mediaInfo.status` (puuttuu, jos Seerr ei tunne mediaa).
    pub media_status: Option<u64>,
    /// Seerrin pyynnöt: (numero, tila 1 odottaa / 2 hyväksytty / 3 hylätty / 5 valmis).
    pub requests: Vec<(u32, u64)>,
}

type UserList = Option<(Instant, Vec<(String, u32)>)>;
type VideoCache = HashMap<(Kind, u32), (Instant, Vec<Video>)>;

pub struct Seerr {
    http: reqwest::Client,
    base: String,
    key: String,
    pub wish_user: u32,
    pub admin_user: Option<u32>,
    public: Option<String>,
    images: String,
    users: Mutex<UserList>,
    videot: Mutex<VideoCache>,
}

/// Seerrin `mediaInfo.status`: 2 odottaa, 3 käsittelyssä, 4 osittain, 5 saatavilla, 6 estetty.
pub fn status_of(media_info: &Value) -> &'static str {
    match media_info.get("status").and_then(Value::as_u64) {
        Some(2 | 3) => "requested",
        Some(4) => "partial",
        Some(5) => "available",
        Some(6) => "blocked",
        _ => "none",
    }
}

/// Kaikki muut kuin `A–Z a–z 0–9 - _ . ~` prosenttikoodataan (myös välilyönti `%20`), koska
/// Seerrin rajapinnan tarkistus hylkää osan muuten sallituista merkeistä.
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn year(s: Option<&str>) -> Option<u32> {
    s.and_then(|d| d.get(..4)).and_then(|y| y.parse().ok())
}

/// TMDb-julisteen tiedostonimi (`/abc123.jpg` → `abc123.jpg`), muuten `None`.
pub fn poster_file(path: &str) -> Option<&str> {
    let f = path.strip_prefix('/')?;
    valid_image_file(f).then_some(f)
}

pub fn valid_image_file(f: &str) -> bool {
    let Some((stem, ext)) = f.rsplit_once('.') else {
        return false;
    };
    (1..=64).contains(&stem.len()) && stem.bytes().all(|b| b.is_ascii_alphanumeric()) && matches!(ext, "jpg" | "png")
}

/// Hakutulos käyttöliittymälle. Henkilöt ja aikuisviihde pois.
pub fn map_result(r: &Value) -> Option<Value> {
    if r.get("adult").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let kind = match r.get("mediaType").and_then(Value::as_str)? {
        "movie" => Kind::Movie,
        "tv" => Kind::Series,
        _ => return None,
    };
    let id = r.get("id").and_then(Value::as_u64).filter(|n| *n > 0 && *n <= u32::MAX as u64)?;
    let (title, original, date) = match kind {
        Kind::Movie => ("title", "originalTitle", "releaseDate"),
        Kind::Series => ("name", "originalName", "firstAirDate"),
    };
    let title = r.get(title).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())?;
    let original = r.get(original).and_then(Value::as_str).filter(|o| *o != title);
    let overview: Option<String> = r
        .get("overview")
        .and_then(Value::as_str)
        .map(|o| o.chars().take(OVERVIEW_MAX).collect::<String>())
        .filter(|o| !o.trim().is_empty());
    let poster = r
        .get("posterPath")
        .and_then(Value::as_str)
        .and_then(poster_file)
        .map(|f| format!("/api/toiveet/kuva/w342/{f}"));
    let info = r.get("mediaInfo").cloned().unwrap_or(Value::Null);
    let item_id = info
        .get("jellyfinMediaId")
        .and_then(Value::as_str)
        .filter(|s| crate::media::valid_id(s));
    Some(json!({
        "type": kind.api(),
        "tmdbId": id,
        "title": title,
        "originalTitle": original,
        "year": year(r.get(date).and_then(Value::as_str)),
        "overview": overview,
        "poster": poster,
        "status": status_of(&info),
        "itemId": item_id,
    }))
}

/// YouTube-videon tunniste osoitteesta (`watch?v=`, `youtu.be/`, `embed/`).
pub fn youtube_id(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let host = u.host_str()?.trim_start_matches("www.").trim_start_matches("m.");
    let id = match host {
        "youtube.com" | "youtube-nocookie.com" => {
            if u.path() == "/watch" {
                u.query_pairs().find(|(k, _)| k == "v").map(|(_, v)| v.into_owned())
            } else {
                u.path().strip_prefix("/embed/").map(str::to_string)
            }
        }
        "youtu.be" => Some(u.path().trim_start_matches('/').to_string()),
        _ => None,
    }?;
    valid_youtube_id(&id).then_some(id)
}

pub fn valid_youtube_id(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Jellyfinin `RemoteTrailers`: ensimmäinen YouTube-traileri.
pub fn from_jellyfin(item: &Value) -> Option<Trailer> {
    item.get("RemoteTrailers")?.as_array()?.iter().find_map(|t| {
        let id = youtube_id(t.get("Url")?.as_str()?)?;
        let name = t.get("Name").and_then(Value::as_str).unwrap_or("").chars().take(200).collect();
        Some(Trailer { youtube_id: id, name })
    })
}

/// Seerrin `relatedVideos`: traileri ennen teaseria, vain YouTube (testeissä; ydin käyttää `videot_from` +
/// `valitse_traileri`).
#[cfg(test)]
pub fn pick_video(videos: &[Value]) -> Option<Trailer> {
    valitse_traileri(&videot_from(videos))
}

/// TMDb-video YouTubessa (1.5). `tyyppi` on TMDb:n laji: Trailer, Teaser, Clip, Featurette, Behind the Scenes,
/// Bloopers tai Opening Credits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Video {
    pub youtube_id: String,
    pub name: String,
    pub tyyppi: String,
}

/// Seerrin `relatedVideos` → YouTube-videot TMDb:n järjestyksessä (vain kelvolliset tunnisteet, ei kaksoiskappaleita).
pub fn videot_from(videos: &[Value]) -> Vec<Video> {
    let mut out: Vec<Video> = Vec::new();
    for v in videos {
        if v.get("site").and_then(Value::as_str) != Some("YouTube") {
            continue;
        }
        let Some(id) = v.get("key").and_then(Value::as_str).filter(|k| valid_youtube_id(k)) else { continue };
        if out.iter().any(|x| x.youtube_id == id) {
            continue;
        }
        out.push(Video {
            youtube_id: id.to_string(),
            name: v.get("name").and_then(Value::as_str).unwrap_or("").chars().take(200).collect(),
            tyyppi: v.get("type").and_then(Value::as_str).unwrap_or("").chars().take(40).collect(),
        });
    }
    out
}

/// Traileri videoista: ensimmäinen Trailer, muuten ensimmäinen Teaser.
pub fn valitse_traileri(videot: &[Video]) -> Option<Trailer> {
    let of = |kind: &str| videot.iter().find(|v| v.tyyppi == kind).map(|v| Trailer { youtube_id: v.youtube_id.clone(), name: v.name.clone() });
    of("Trailer").or_else(|| of("Teaser"))
}

/// Toiveen tulos Seerrin vastauksesta: 1 = odottaa hyväksyntää, 2 = hyväksytty.
pub fn request_outcome(status: StatusCode, body: &Value) -> Option<&'static str> {
    match status.as_u16() {
        200 | 201 => match body.get("status").and_then(Value::as_u64) {
            Some(2) => Some("approved"),
            _ => Some("pending"),
        },
        // 409: sama toive on jo olemassa; 202: kaikki kaudet on jo toivottu tai saatavilla.
        202 | 409 => Some("exists"),
        _ => None,
    }
}

/// Seerrin `movie`/`tv`-vastaus → `Details`.
pub fn details_from(kind: Kind, v: &Value) -> Details {
    let (title, date) = match kind {
        Kind::Movie => ("title", "releaseDate"),
        Kind::Series => ("name", "firstAirDate"),
    };
    let info = v.get("mediaInfo");
    Details {
        title: v.get(title).and_then(Value::as_str).unwrap_or("").trim().chars().take(200).collect(),
        year: year(v.get(date).and_then(Value::as_str)),
        poster: v.get("posterPath").and_then(Value::as_str).and_then(poster_file).map(str::to_string),
        media_status: info.and_then(|i| i.get("status")).and_then(Value::as_u64),
        requests: info
            .and_then(|i| i.get("requests"))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|r| Some((u32::try_from(r.get("id")?.as_u64()?).ok()?, r.get("status")?.as_u64()?)))
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// Toiveen uusi tila Seerrin tiedoista; `None` = ei muutosta.
///
/// - media saatavilla (5), sarjasta myös osittain (4) → `kirjastossa`
/// - odottava toive: pyyntö hyväksytty (2) tai valmis (5) tai media käsittelyssä (3) → `hyvaksytty`;
///   pyyntö hylätty (3) → `hylatty`
pub fn next_status(current: &str, kind: Kind, media: Option<u64>, request: Option<u64>) -> Option<&'static str> {
    if current == "hylatty" || current == "kirjastossa" {
        return None;
    }
    if media == Some(5) || (kind == Kind::Series && media == Some(4)) {
        return Some("kirjastossa");
    }
    if current == "odottaa" {
        if matches!(request, Some(2 | 5)) || media == Some(3) {
            return Some("hyvaksytty");
        }
        if request == Some(3) {
            return Some("hylatty");
        }
    }
    None
}

/// Kun toiveella ei ole omaa pyyntöä (sama media oli jo toivottu): pyyntöjen yhteinen tila.
/// Yksikin hyväksytty → 2; kaikki hylättyjä → 3; muuten 1 (odottaa) tai `None` (ei pyyntöjä).
pub fn combined_request(requests: &[(u32, u64)]) -> Option<u64> {
    if requests.is_empty() {
        return None;
    }
    if requests.iter().any(|(_, s)| matches!(s, 2 | 5)) {
        return Some(2);
    }
    if requests.iter().all(|(_, s)| *s == 3) {
        return Some(3);
    }
    Some(1)
}

impl Seerr {
    pub fn new(cfg: &SeerrConfig) -> Result<Self> {
        let http = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("deplex/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self {
            http,
            base: cfg.url.as_str().trim_end_matches('/').to_string(),
            key: cfg.api_key.clone(),
            wish_user: cfg.wish_user,
            admin_user: cfg.admin_user,
            public: cfg.public_url.as_ref().map(|u| u.as_str().trim_end_matches('/').to_string()),
            images: cfg.images.as_str().trim_end_matches('/').to_string(),
            users: Mutex::new(None),
            videot: Mutex::new(HashMap::new()),
        })
    }

    pub fn image_url(&self, size: &str, file: &str) -> String {
        format!("{}/{size}/{file}", self.images)
    }

    async fn send(&self, method: Method, path: &str, user: Option<u32>, body: Option<&Value>) -> AppResult<(StatusCode, Value)> {
        let mut rb = self.http.request(method, format!("{}{path}", self.base)).header("X-Api-Key", &self.key);
        if let Some(u) = user {
            rb = rb.header("X-Api-User", u.to_string());
        }
        if let Some(b) = body {
            rb = rb.json(b);
        }
        let r = rb.send().await.map_err(|e| AppError::Upstream(format!("Seerr: {}", e.without_url())))?;
        let status = r.status();
        let bytes = r.bytes().await.map_err(|e| AppError::Upstream(format!("Seerr: {}", e.without_url())))?;
        let v = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        Ok((status, v))
    }

    async fn get(&self, path: &str) -> AppResult<Value> {
        let (status, v) = self.send(Method::GET, path, None, None).await?;
        if !status.is_success() {
            return Err(AppError::Upstream(format!("Seerr {path_head}: {status}", path_head = path.split('?').next().unwrap_or(""))));
        }
        Ok(v)
    }

    /// beta.33: Seerrin tila Asetukset → Liitännäiset -näkymään (versio, jos vastaa).
    pub async fn version(&self) -> Option<String> {
        self.get("/api/v1/status").await.ok().and_then(|v| v.get("version").and_then(Value::as_str).map(String::from))
    }

    /// Deplex 0.3: Seerrin käyttäjät ylläpidon valintaan (toivekäyttäjä). (tunniste, nimi, ylläpitäjä?)
    pub async fn users(&self) -> AppResult<Vec<(u32, String, bool)>> {
        let v = self.get("/api/v1/user?take=200&skip=0").await?;
        Ok(v["results"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|u| {
                        let id = u["id"].as_u64()? as u32;
                        let name = u["displayName"].as_str().or(u["username"].as_str()).or(u["email"].as_str()).unwrap_or("?").to_string();
                        // Seerrin oikeusbitti 2 = ADMIN.
                        let admin = u["permissions"].as_u64().is_some_and(|p| p & 2 != 0);
                        Some((id, name, admin))
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Julkinen osoite (Tarkastele-linkit), jos asetettu.
    pub fn public_url(&self) -> Option<&str> {
        self.public.as_deref()
    }

    /// Haku Seerrin kautta TMDb:stä suomeksi. Vain elokuvat ja sarjat.
    pub async fn search(&self, q: &str) -> AppResult<Vec<Value>> {
        let v = self.get(&format!("/api/v1/search?query={}&page=1&language=fi", encode(q))).await?;
        Ok(v.get("results").and_then(Value::as_array).map(|a| a.iter().filter_map(map_result).collect()).unwrap_or_default())
    }

    /// Lähettää toiveen Seerrille käyttäjän `user` nimissä. Sarjasta toivotaan kaikki kaudet.
    pub async fn request(&self, kind: Kind, tmdb: u32, user: u32) -> AppResult<Sent> {
        let mut body = json!({ "mediaType": kind.seerr(), "mediaId": tmdb });
        if kind == Kind::Series {
            body["seasons"] = json!("all");
        }
        let (status, v) = self.send(Method::POST, "/api/v1/request", Some(user), Some(&body)).await?;
        if let Some(o) = request_outcome(status, &v) {
            let request_id = if o == "exists" { None } else { v.get("id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()) };
            return Ok(Sent { outcome: o, request_id });
        }
        if status == StatusCode::FORBIDDEN {
            return Err(AppError::Forbidden("Seerr ei ottanut toivetta vastaan"));
        }
        let msg = v.get("message").and_then(Value::as_str).unwrap_or("").chars().take(200).collect::<String>();
        Err(AppError::Upstream(format!("Seerr-toive: {status} {msg}")))
    }

    /// Linkki toiveeseen Seerrin käyttöliittymässä (`DEPLEX_SEERR_PUBLIC_URL`).
    pub fn link(&self, kind: Kind, tmdb: u32) -> Option<String> {
        self.public.as_ref().map(|b| format!("{b}/{}/{tmdb}", kind.seerr()))
    }

    /// Elokuvan tai sarjan tiedot ja Seerrin tila (`/api/v1/movie|tv/{tmdb}`).
    pub async fn details(&self, kind: Kind, tmdb: u32) -> AppResult<Details> {
        let v = self.get(&format!("/api/v1/{}/{tmdb}?language=fi", kind.seerr())).await?;
        Ok(details_from(kind, &v))
    }

    /// beta.61: elokuvan täydet tiedot suomeksi (kuvaus, lajityypit, tekijät, kuvat) tallenteen tunnistukseen.
    pub async fn movie_raw(&self, tmdb: u32) -> AppResult<Value> {
        self.get(&format!("/api/v1/movie/{tmdb}?language=fi")).await
    }

    /// 1.12.0: sarjan täydet tiedot suomeksi (tallenteen tunnistus sarjaksi).
    pub async fn tv_raw(&self, tmdb: u32) -> AppResult<Value> {
        self.get(&format!("/api/v1/tv/{tmdb}?language=fi")).await
    }

    /// 1.2: TMDb-kokoelma (nimi, kuvaus, kuvat). `Ok(None)` = kokoelmaa ei ole: Seerr vastaa 404 tai
    /// 500, kun TMDb ei tunne sitä (1.2.1: Seerr vastasi tuotannossa 500 TMDb:n 404:stä). Muu tila tai
    /// yhteysvirhe = `Err` (yritetään myöhemmin uudelleen).
    pub async fn collection_raw(&self, id: u32) -> AppResult<Option<Value>> {
        let (status, v) = self.send(Method::GET, &format!("/api/v1/collection/{id}?language=fi"), None, None).await?;
        match status {
            s if s.is_success() => Ok(Some(v)),
            StatusCode::NOT_FOUND | StatusCode::INTERNAL_SERVER_ERROR => Ok(None),
            s => Err(AppError::Upstream(format!("Seerr-kokoelma: {s}"))),
        }
    }

    /// Seerrin pyynnön tila ja median tila (`/api/v1/request/{id}`). `None` = pyyntö poistettu.
    pub async fn request_state(&self, id: u32) -> AppResult<Option<(u64, Option<u64>)>> {
        let (status, v) = self.send(Method::GET, &format!("/api/v1/request/{id}"), None, None).await?;
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(AppError::Upstream(format!("Seerr-pyyntö: {status}")));
        }
        let req = v.get("status").and_then(Value::as_u64).unwrap_or(1);
        let media = v.get("media").and_then(|m| m.get("status")).and_then(Value::as_u64);
        Ok(Some((req, media)))
    }

    /// Hyväksyy tai hylkää Seerrin pyynnön ylläpitäjän API-avaimella. Hyväksytty pyyntö menee
    /// Radarriin tai Sonarriin. Jo käsitelty tai poistettu pyyntö ei ole virhe.
    pub async fn decide(&self, id: u32, approve: bool) -> AppResult<()> {
        let what = if approve { "approve" } else { "decline" };
        let (status, v) = self.send(Method::POST, &format!("/api/v1/request/{id}/{what}"), None, None).await?;
        if status.is_success() || status == StatusCode::NOT_FOUND {
            return Ok(());
        }
        let msg = v.get("message").and_then(Value::as_str).unwrap_or("").chars().take(200).collect::<String>();
        Err(AppError::Upstream(format!("Seerr {what} {id}: {status} {msg}")))
    }

    /// Seerr-käyttäjä sähköpostiosoitteen mukaan (pääprofiilin toiveet). Lista pidetään
    /// muistissa kymmenen minuuttia.
    pub async fn user_by_email(&self, email: &str) -> Option<u32> {
        let want = email.trim().to_lowercase();
        if want.is_empty() {
            return None;
        }
        let cached = self.users.lock().expect("lukko").as_ref().filter(|(at, _)| at.elapsed() < USERS_TTL).map(|(_, l)| l.clone());
        let list = match cached {
            Some(l) => l,
            None => {
                let v = match self.get("/api/v1/user?take=500&skip=0").await {
                    Ok(v) => v,
                    Err(e) => {
                        tracing::warn!(virhe = %e, "Seerrin käyttäjälista ei latautunut");
                        return None;
                    }
                };
                let l: Vec<(String, u32)> = v
                    .get("results")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|u| {
                                let e = u.get("email")?.as_str()?.trim().to_lowercase();
                                let id = u32::try_from(u.get("id")?.as_u64()?).ok()?;
                                (!e.is_empty()).then_some((e, id))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                *self.users.lock().expect("lukko") = Some((Instant::now(), l.clone()));
                l
            }
        };
        list.iter().find(|(e, _)| *e == want).map(|(_, id)| *id)
    }

    /// Traileri Seerrin TMDb-tiedoista. Myös "ei traileria" muistetaan vuorokauden.
    pub async fn trailer(&self, kind: Kind, tmdb: u32) -> Option<Trailer> {
        valitse_traileri(&self.videot(kind, tmdb).await?)
    }

    /// Kohteen YouTube-videot Seerrin TMDb-tiedoista (1.5: trailerit ja lisämateriaalit samasta haussa). Tulos, myös
    /// tyhjä lista, pidetään muistissa vuorokauden. `None` = haku epäonnistui (ei muisteta: seuraava avaus yrittää
    /// uudelleen).
    pub async fn videot(&self, kind: Kind, tmdb: u32) -> Option<Vec<Video>> {
        if let Some((at, l)) = self.videot.lock().expect("lukko").get(&(kind, tmdb)) {
            if at.elapsed() < TRAILER_TTL {
                return Some(l.clone());
            }
        }
        let l = match self.get(&format!("/api/v1/{}/{tmdb}?language=fi", kind.seerr())).await {
            Ok(v) => v.get("relatedVideos").and_then(Value::as_array).map(|a| videot_from(a)).unwrap_or_default(),
            Err(e) => {
                tracing::debug!(virhe = %e, "videoiden haku Seerristä epäonnistui");
                return None;
            }
        };
        let mut map = self.videot.lock().expect("lukko");
        if map.len() >= CACHE_MAX {
            map.retain(|_, (at, _)| at.elapsed() < TRAILER_TTL);
            if map.len() >= CACHE_MAX {
                map.clear();
            }
        }
        map.insert((kind, tmdb), (Instant::now(), l.clone()));
        Some(l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn koodaus_tiukka() {
        assert_eq!(encode("Taru sormusten herrasta!"), "Taru%20sormusten%20herrasta%21");
        assert_eq!(encode("Äiti's (2020)"), "%C3%84iti%27s%20%282020%29");
        assert_eq!(encode("a-b_c.d~e"), "a-b_c.d~e");
    }

    #[test]
    fn hakutulokset_kartoittuvat() {
        let m = map_result(&json!({
            "id": 438631, "mediaType": "movie", "title": "Dyyni", "originalTitle": "Dune",
            "releaseDate": "2021-09-15", "overview": "Pitkä kuvaus", "posterPath": "/d5NXSklXo0qyIYkgV94XAgMIckC.jpg",
            "mediaInfo": { "status": 5, "jellyfinMediaId": "0123456789abcdef0123456789abcdef" }
        }))
        .unwrap();
        assert_eq!(m["type"], "movie");
        assert_eq!(m["tmdbId"], 438631);
        assert_eq!(m["title"], "Dyyni");
        assert_eq!(m["originalTitle"], "Dune");
        assert_eq!(m["year"], 2021);
        assert_eq!(m["poster"], "/api/toiveet/kuva/w342/d5NXSklXo0qyIYkgV94XAgMIckC.jpg");
        assert_eq!(m["status"], "available");
        assert_eq!(m["itemId"], "0123456789abcdef0123456789abcdef");

        let s = map_result(&json!({ "id": 1399, "mediaType": "tv", "name": "Game of Thrones", "originalName": "Game of Thrones", "firstAirDate": "2011-04-17" })).unwrap();
        assert_eq!(s["type"], "series");
        assert_eq!(s["originalTitle"], Value::Null);
        assert_eq!(s["status"], "none");
        assert_eq!(s["poster"], Value::Null);

        assert!(map_result(&json!({ "id": 1, "mediaType": "person", "name": "X" })).is_none());
        assert!(map_result(&json!({ "id": 2, "mediaType": "movie", "title": "Y", "adult": true })).is_none());
        // Polku ilman kelvollista tiedostonimeä ei kelpaa julisteeksi.
        let bad = map_result(&json!({ "id": 3, "mediaType": "movie", "title": "Z", "posterPath": "/../../etc/passwd" })).unwrap();
        assert_eq!(bad["poster"], Value::Null);
    }

    #[test]
    fn tilat() {
        assert_eq!(status_of(&json!({"status": 2})), "requested");
        assert_eq!(status_of(&json!({"status": 3})), "requested");
        assert_eq!(status_of(&json!({"status": 4})), "partial");
        assert_eq!(status_of(&json!({"status": 6})), "blocked");
        assert_eq!(status_of(&Value::Null), "none");
    }

    #[test]
    fn youtube_tunnisteet() {
        assert_eq!(youtube_id("https://www.youtube.com/watch?v=n9xhJrPXop4").as_deref(), Some("n9xhJrPXop4"));
        assert_eq!(youtube_id("https://youtu.be/n9xhJrPXop4").as_deref(), Some("n9xhJrPXop4"));
        assert_eq!(youtube_id("https://www.youtube-nocookie.com/embed/n9xhJrPXop4").as_deref(), Some("n9xhJrPXop4"));
        assert_eq!(youtube_id("https://vimeo.com/123"), None);
        assert_eq!(youtube_id("https://www.youtube.com/watch?v=liianpitkatunniste"), None);
        assert_eq!(youtube_id("https://evil.example/watch?v=n9xhJrPXop4"), None);
    }

    #[test]
    fn traileri_jellyfinista_ja_seerrista() {
        let j = json!({ "RemoteTrailers": [ { "Url": "https://vimeo.com/1" }, { "Url": "https://www.youtube.com/watch?v=n9xhJrPXop4", "Name": "Trailer" } ] });
        assert_eq!(from_jellyfin(&j).unwrap().youtube_id, "n9xhJrPXop4");
        assert!(from_jellyfin(&json!({})).is_none());

        let v = vec![
            json!({ "site": "YouTube", "type": "Teaser", "key": "aaaaaaaaaaa", "name": "Teaser" }),
            json!({ "site": "Vimeo", "type": "Trailer", "key": "bbbbbbbbbbb" }),
            json!({ "site": "YouTube", "type": "Trailer", "key": "ccccccccccc", "name": "Virallinen traileri" }),
        ];
        let t = pick_video(&v).unwrap();
        assert_eq!(t.youtube_id, "ccccccccccc");
        assert_eq!(t.name, "Virallinen traileri");
        assert_eq!(pick_video(&v[..1]).unwrap().youtube_id, "aaaaaaaaaaa");
        assert!(pick_video(&[json!({ "site": "YouTube", "type": "Trailer", "key": "x\"><script" })]).is_none());
    }

    #[test]
    fn toiveen_tulos() {
        assert_eq!(request_outcome(StatusCode::CREATED, &json!({"status": 1})), Some("pending"));
        assert_eq!(request_outcome(StatusCode::CREATED, &json!({"status": 2})), Some("approved"));
        assert_eq!(request_outcome(StatusCode::CONFLICT, &Value::Null), Some("exists"));
        assert_eq!(request_outcome(StatusCode::ACCEPTED, &Value::Null), Some("exists"));
        assert_eq!(request_outcome(StatusCode::INTERNAL_SERVER_ERROR, &Value::Null), None);
    }

    #[test]
    fn tiedot_ja_pyynnot() {
        let d = details_from(Kind::Movie, &json!({
            "title": "The Devil's Violinist", "releaseDate": "2013-10-31", "posterPath": "/abc.jpg",
            "mediaInfo": { "status": 3, "requests": [ { "id": 108, "status": 2 }, { "id": "x" } ] }
        }));
        assert_eq!(d.title, "The Devil's Violinist");
        assert_eq!(d.year, Some(2013));
        assert_eq!(d.poster.as_deref(), Some("abc.jpg"));
        assert_eq!(d.media_status, Some(3));
        assert_eq!(d.requests, vec![(108, 2)]);
        let e = details_from(Kind::Series, &json!({ "name": "Sarja", "firstAirDate": "" }));
        assert_eq!((e.title.as_str(), e.year, e.media_status, e.requests.len()), ("Sarja", None, None, 0));
    }

    #[test]
    fn tilasiirtymat() {
        use Kind::*;
        assert_eq!(next_status("odottaa", Movie, Some(2), Some(1)), None);
        assert_eq!(next_status("odottaa", Movie, Some(3), Some(2)), Some("hyvaksytty"));
        assert_eq!(next_status("odottaa", Movie, None, Some(5)), Some("hyvaksytty"));
        assert_eq!(next_status("odottaa", Movie, Some(1), Some(3)), Some("hylatty"));
        assert_eq!(next_status("odottaa", Movie, Some(5), Some(2)), Some("kirjastossa"));
        assert_eq!(next_status("hyvaksytty", Movie, Some(4), Some(2)), None);
        assert_eq!(next_status("hyvaksytty", Series, Some(4), Some(2)), Some("kirjastossa"));
        assert_eq!(next_status("hyvaksytty", Movie, Some(3), Some(3)), None);
        assert_eq!(next_status("hylatty", Movie, Some(5), None), None);
        assert_eq!(next_status("kirjastossa", Movie, Some(5), None), None);
        assert_eq!(combined_request(&[]), None);
        assert_eq!(combined_request(&[(1, 1), (2, 5)]), Some(2));
        assert_eq!(combined_request(&[(1, 3), (2, 3)]), Some(3));
        assert_eq!(combined_request(&[(1, 3), (2, 1)]), Some(1));
    }

    #[test]
    fn julistetiedostot() {
        assert!(valid_image_file("abc123.jpg"));
        assert!(!valid_image_file("abc.gif"));
        assert!(!valid_image_file("../a.jpg"));
        assert!(!valid_image_file(".jpg"));
    }
}
