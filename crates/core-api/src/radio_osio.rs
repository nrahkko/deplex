//! 1.9: Radiopaja-osio (päätös 6.12.2026, P-RADIO6–9): live-radio ohjelmaoppaineen, kanavien ja podcastien lisäys
//! sekä podcastien kuuntelu jatka-kohdasta. Vain aikuisten profiileille (lapsiprofiili saa 403).
//!
//! Lisäyspyyntö (kanava tai podcast-syöte) menee Radiopajaan heti, jos sen palvelin on jo hyväksytty
//! (`radiopalvelin`); muuten se odottaa ylläpitäjän hyväksyntää (kuten omat TV-kanavat). Hyväksyntä hyväksyy
//! palvelimen ja vie kaikki sen odottavat pyynnöt Radiopajaan.
//!
//! Ääni (suora lähetys, jakso) kulkee Median kautta: selain ei koskaan näe Radiopajan osoitetta eikä avainta.

use std::{
    sync::LazyLock,
    time::{Duration, Instant},
};

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    auth::session::{AdminAuth, Viewer},
    db,
    error::{AppError, AppResult},
    radio::Radio,
    state::AppState,
    toiveet::{clean_reason, require_owner},
};

const NAME_MAX: usize = 120;
const URL_MAX: usize = 2000;
/// Lisäyspyyntöjä tilille tunnissa (kanavat + podcastit yhteensä).
const PER_HOUR: i64 = 10;
/// Odottavia pyyntöjä profiilille enintään.
const OPEN_MAX: i64 = 10;
const ADMIN_LIMIT: i64 = 300;
const OWN_LIMIT: i64 = 50;
/// Oppaan auki olo pitää kanavat kuuntelussa (nyt soi tuoreena); vuokra uusitaan enintään kerran minuutissa.
const DEMAND_GAP: Duration = Duration::from_secs(60);
const DEMAND_SECONDS: u32 = 300;
const COVER_MAX: usize = 5 * 1024 * 1024;

static LAST_DEMAND: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
/// Palvelinlista siemennetään Radiopajan nykyisistä kanavista kerran käynnistyksen jälkeen.
static SEEDED: LazyLock<tokio::sync::OnceCell<()>> = LazyLock::new(tokio::sync::OnceCell::new);

pub const STATUSES: [&str; 4] = ["odottaa", "lisatty", "hylatty", "virhe"];

fn radio_of(state: &AppState) -> AppResult<&Radio> {
    state.radio.as_ref().ok_or(AppError::NotFound)
}

/// Aikuisen profiili ja Radiopaja käytössä.
fn adult<'a>(state: &'a AppState, v: &Viewer) -> AppResult<&'a Radio> {
    let radio = radio_of(state)?;
    if v.profile.kind == "child" {
        return Err(AppError::Forbidden("Radiopaja ei ole käytössä lapsiprofiilissa"));
    }
    Ok(radio)
}

/// Deplex 0.15: osio, joka on valittu käyttöön (asennus: nauhoitin, live-radio, podcastit erikseen).
#[derive(Clone, Copy)]
enum Osa {
    Live,
    Kanavat,
    Podcastit,
}

fn adult_osa<'a>(state: &'a AppState, v: &Viewer, osa: Osa) -> AppResult<&'a Radio> {
    let radio = adult(state, v)?;
    let ok = match osa {
        Osa::Live => radio.live,
        // Kanavia tarvitaan sekä kuunteluun että nauhoitukseen.
        Osa::Kanavat => radio.live || radio.recording,
        Osa::Podcastit => radio.podcasts,
    };
    if !ok {
        return Err(AppError::Forbidden(match osa {
            Osa::Live => "live-radio ei ole käytössä",
            Osa::Kanavat => "radiokanavat eivät ole käytössä",
            Osa::Podcastit => "podcastit eivät ole käytössä",
        }));
    }
    Ok(radio)
}

fn rfc3339(t: OffsetDateTime) -> Option<String> {
    t.format(&time::format_description::well_known::Rfc3339).ok()
}

/// Osoite tarkistettuna: http(s), ei tunnuksia, ei liian pitkä. Palauttaa (osoite, palvelin pienellä).
pub fn clean_url(raw: &str) -> AppResult<(String, String)> {
    let s = raw.trim();
    if s.is_empty() || s.chars().count() > URL_MAX || s.chars().any(char::is_control) {
        return Err(AppError::BadRequest("osoite puuttuu tai on liian pitkä".into()));
    }
    let u = url::Url::parse(s).map_err(|_| AppError::BadRequest("osoite ei kelpaa".into()))?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err(AppError::BadRequest("osoitteen pitää alkaa http:// tai https://".into()));
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err(AppError::BadRequest("osoitteessa ei saa olla tunnuksia".into()));
    }
    let host = u.host_str().map(|h| h.trim_end_matches('.').to_ascii_lowercase()).filter(|h| !h.is_empty());
    let host = host.ok_or_else(|| AppError::BadRequest("osoitteesta puuttuu palvelin".into()))?;
    Ok((u.to_string(), host))
}

fn clean_name(raw: Option<&str>) -> AppResult<String> {
    let s: String = raw.unwrap_or("").chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > NAME_MAX {
        return Err(AppError::BadRequest("nimi enintään 120 merkkiä".into()));
    }
    Ok(s)
}

fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url).ok()?.host_str().map(|h| h.trim_end_matches('.').to_ascii_lowercase())
}

/// Hyväksytyt palvelimet siemennetään Radiopajan nykyisistä kanavista ja podcasteista (ne on jo valittu).
pub async fn seed(state: &AppState) {
    let Some(radio) = state.radio.as_ref() else {
        return;
    };
    let _ = SEEDED
        .get_or_try_init(|| async {
            let mut hosts = Vec::new();
            for (path, key) in [("/api/channels", "channels"), ("/api/podcasts", "podcasts")] {
                let v = radio.call(Method::GET, path, None).await.map_err(|e| {
                    tracing::warn!(virhe = %e, "Radiopajan palvelinlistaa ei saatu (yritetään myöhemmin)");
                })?;
                for c in v.get(key).and_then(Value::as_array).into_iter().flatten() {
                    if let Some(h) = c.get("url").and_then(Value::as_str).and_then(host_of) {
                        hosts.push(h);
                    }
                }
            }
            hosts.sort();
            hosts.dedup();
            let mut n = 0u64;
            for h in &hosts {
                n += sqlx::query("insert into radiopalvelin (host) values ($1) on conflict do nothing")
                    .bind(h)
                    .execute(&state.db)
                    .await
                    .map(|r| r.rows_affected())
                    .unwrap_or(0);
            }
            tracing::info!(tapahtuma = "radiopalvelin_siemen", uusia = n, yhteensa = hosts.len(), "Radiopajan palvelimet hyväksytyiksi");
            Ok::<(), ()>(())
        })
        .await;
}

// ------------------------------------------------------------------ live-radio

#[derive(Deserialize)]
pub struct GuideQuery {
    rows: Option<u32>,
}

/// Ohjelmaopas: päällä olevat kanavat, nyt soi ja äsken soineet. Pitää kanavat kuuntelussa oppaan ollessa auki.
pub async fn opas(State(state): State<AppState>, v: Viewer, Query(q): Query<GuideQuery>) -> AppResult<Json<Value>> {
    let radio = adult_osa(&state, &v, Osa::Live)?;
    seed(&state).await;
    let rows = q.rows.unwrap_or(8).clamp(1, 20);
    let renew = {
        let mut last = LAST_DEMAND.lock().unwrap_or_else(|e| e.into_inner());
        let due = last.is_none_or(|t| t.elapsed() >= DEMAND_GAP);
        if due {
            *last = Some(Instant::now());
        }
        due
    };
    if renew {
        if let Err(e) = radio.call(Method::POST, "/api/demand", Some(json!({ "seconds": DEMAND_SECONDS, "why": "media-opas" }))).await {
            tracing::warn!(virhe = %e, "Radiopajan kuunteluvuokra epäonnistui");
        }
    }
    let g = radio.call(Method::GET, &format!("/api/guide?rows={rows}"), None).await?;
    let channels: Vec<Value> = g
        .get("channels")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|c| {
            json!({
                "id": c.get("id"),
                "name": c.get("name"),
                "genre": c.get("genre"),
                "hls": c.get("hls"),
                "now": c.get("now"),
                "history": c.get("history"),
            })
        })
        .collect();
    Ok(Json(json!({ "channels": channels, "admin": v.profile.is_owner() && v.auth.is_admin() })))
}

fn audio_headers(h: &mut HeaderMap, upstream: &reqwest::header::HeaderMap, cache: &'static str) {
    for name in [header::CONTENT_RANGE, header::ACCEPT_RANGES, header::CONTENT_LENGTH] {
        if let Some(v) = upstream.get(name.as_str()).and_then(|v| HeaderValue::from_bytes(v.as_bytes()).ok()) {
            h.insert(name, v);
        }
    }
    // Vain äänityypit läpi: vastaus tulee Median osoitteesta, joten lähteen tyyppiin ei luoteta sellaisenaan.
    let tyyppi = upstream.get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    let tyyppi = tyyppi.split(';').next().unwrap_or("").trim().to_string();
    let ok = tyyppi.starts_with("audio/") || tyyppi == "application/ogg" || tyyppi == "video/mp4";
    let v = if ok { HeaderValue::from_str(&tyyppi).ok() } else { None };
    h.insert(header::CONTENT_TYPE, v.unwrap_or(HeaderValue::from_static("audio/mpeg")));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; sandbox"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
}

/// Kanavan suora lähetys Radiopajan kautta (metatiedot riisuttuina). Radiopaja rajaa kuuntelijamäärän.
pub async fn kuuntele(State(state): State<AppState>, v: Viewer, Path(id): Path<i64>) -> AppResult<Response> {
    let radio = adult_osa(&state, &v, Osa::Live)?;
    let resp = radio.virta(&format!("/api/channels/{id}/listen"), None).await?;
    let mut out = Response::builder().status(StatusCode::OK);
    let h = out.headers_mut().expect("rakentaja on kunnossa");
    let upstream = resp.headers().clone();
    audio_headers(h, &upstream, "no-store");
    h.remove(header::CONTENT_LENGTH);
    tracing::info!(tapahtuma = "radio_kuuntelu", kanava = id, "live-radio auki");
    out.body(Body::from_stream(resp.bytes_stream())).map_err(|e| AppError::Internal(e.into()))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct SearchBody {
    term: String,
}

/// Kanavahaku (radio-browser Radiopajan kautta). Tulokset voi lisätä kuten käsin annetun osoitteen.
pub async fn haku(State(state): State<AppState>, v: Viewer, Json(b): Json<SearchBody>) -> AppResult<Json<Value>> {
    let radio = adult_osa(&state, &v, Osa::Kanavat)?;
    let term = clean_name(Some(&b.term))?;
    if term.chars().count() < 2 {
        return Err(AppError::BadRequest("hakusana on liian lyhyt".into()));
    }
    let r = radio.call(Method::POST, "/api/channels/search", Some(json!({ "term": term, "limit": 30 }))).await?;
    let known: Vec<String> = sqlx::query_scalar("select host from radiopalvelin").fetch_all(&state.db).await?;
    let results: Vec<Value> = r
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let url = s.get("url").and_then(Value::as_str)?;
            let host = host_of(url)?;
            Some(json!({
                "name": s.get("name"),
                "url": url,
                "country": s.get("country"),
                "codec": s.get("codec"),
                "bitrate": s.get("bitrate"),
                "tags": s.get("tags"),
                "added": s.get("added").and_then(Value::as_bool).unwrap_or(false),
                "approvedHost": known.contains(&host),
            }))
        })
        .collect();
    Ok(Json(json!({ "results": results })))
}

// ------------------------------------------------------------------ lisäyspyynnöt

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct AddBody {
    url: String,
    name: Option<String>,
}

/// Lähde Radiopajaan. Palauttaa (radio_id, nimi).
async fn send(radio: &Radio, kind: &str, url: &str, name: &str) -> AppResult<(i64, String)> {
    let (path, body) = if kind == "kanava" {
        ("/api/channels", json!({ "url": url, "name": name }))
    } else {
        ("/api/podcasts", json!({ "url": url }))
    };
    let r = radio.call(Method::POST, path, Some(body)).await?;
    let id = r.get("id").and_then(Value::as_i64).ok_or_else(|| AppError::Upstream("Radiopaja: tunniste puuttuu".into()))?;
    let nimi = r.get(if kind == "kanava" { "name" } else { "title" }).and_then(Value::as_str).unwrap_or(name).to_string();
    Ok((id, nimi))
}

async fn add(state: &AppState, v: &Viewer, kind: &'static str, b: AddBody) -> AppResult<Json<Value>> {
    let radio = adult_osa(state, v, if kind == "podcast" { Osa::Podcastit } else { Osa::Kanavat })?;
    let (url, host) = clean_url(&b.url)?;
    let name = clean_name(b.name.as_deref())?;
    let account = &v.auth.account;
    let recent: i64 = sqlx::query_scalar(
        "select count(*) from audit_log where account_id = $1 and event = 'radiolahde' and at > now() - interval '1 hour'",
    )
    .bind(account.id)
    .fetch_one(&state.db)
    .await?;
    if recent >= PER_HOUR {
        return Err(AppError::TooMany("liian monta lisäystä tunnin sisällä"));
    }
    let open: Vec<(Uuid, String)> = sqlx::query_as("select id, url from radiolahde where profile_id = $1 and status = 'odottaa'")
        .bind(v.profile.id)
        .fetch_all(&state.db)
        .await?;
    if let Some((id, _)) = open.iter().find(|(_, u)| *u == url) {
        return Ok(Json(json!({ "status": "odottaa", "id": id, "exists": true })));
    }
    if open.len() as i64 >= OPEN_MAX {
        return Err(AppError::TooMany("odottavia lisäyksiä on jo 10"));
    }
    seed(state).await;
    let approved: bool = sqlx::query_scalar("select exists(select 1 from radiopalvelin where host = $1)")
        .bind(&host)
        .fetch_one(&state.db)
        .await?;
    // Ylläpitäjän pääprofiili hyväksyy samalla palvelimen (kuten elokuvatoiveissa), kun lisäys onnistuu.
    let admin = v.profile.is_owner() && v.auth.is_admin();
    let direct = approved || admin;
    // Suora lisäys: Radiopajan virhe (esim. "ei ole podcast-syöte") palautetaan heti, eikä riviä jää.
    let sent = if direct { Some(send(radio, kind, &url, &name).await?) } else { None };
    if sent.is_some() && !approved {
        sqlx::query("insert into radiopalvelin (host, approved_by) values ($1, $2) on conflict do nothing")
            .bind(&host)
            .bind(account.id)
            .execute(&state.db)
            .await?;
    }
    let (status, radio_id, nimi) = match &sent {
        Some((rid, n)) => ("lisatty", Some(*rid as i32), n.clone()),
        None => ("odottaa", None, name.clone()),
    };
    let id: Uuid = sqlx::query_scalar(
        r#"insert into radiolahde (kind, name, url, host, account_id, profile_id, profile_name, status, radio_id, decided_at)
           values ($1, $2, $3, $4, $5, $6, $7, $8, $9, case when $8 = 'lisatty' then now() end)
           returning id"#,
    )
    .bind(kind)
    .bind(&nimi)
    .bind(&url)
    .bind(&host)
    .bind(account.id)
    .bind(v.profile.id)
    .bind(&v.profile.name)
    .bind(status)
    .bind(radio_id)
    .fetch_one(&state.db)
    .await?;
    db::audit(&state.db, Some(account.id), Some(v.profile.id), "radiolahde", json!({ "id": id, "laji": kind, "palvelin": host, "tila": status }))
        .await;
    tracing::info!(tapahtuma = "radiolahde", laji = kind, tila = status, "Radiopajan lähde");
    Ok(Json(json!({ "status": status, "id": id, "radioId": radio_id, "name": nimi })))
}

pub async fn lisaa_kanava(State(state): State<AppState>, v: Viewer, Json(b): Json<AddBody>) -> AppResult<Json<Value>> {
    add(&state, &v, "kanava", b).await
}

pub async fn lisaa_podcast(State(state): State<AppState>, v: Viewer, Json(b): Json<AddBody>) -> AppResult<Json<Value>> {
    add(&state, &v, "podcast", b).await
}

fn lahde_json(r: &sqlx::postgres::PgRow) -> AppResult<Value> {
    Ok(json!({
        "id": r.try_get::<Uuid, _>("id")?,
        "kind": r.try_get::<String, _>("kind")?,
        "name": r.try_get::<String, _>("name")?,
        "url": r.try_get::<String, _>("url")?,
        "host": r.try_get::<String, _>("host")?,
        "status": r.try_get::<String, _>("status")?,
        "reason": r.try_get::<Option<String>, _>("reason")?,
        "radioId": r.try_get::<Option<i32>, _>("radio_id")?,
        "createdAt": rfc3339(r.try_get("created_at")?),
        "decidedAt": r.try_get::<Option<OffsetDateTime>, _>("decided_at")?.and_then(rfc3339),
    }))
}

const COLUMNS: &str = "l.id, l.kind, l.name, l.url, l.host, l.status, l.reason, l.radio_id, l.created_at, l.decided_at";

/// Profiilin omat lisäyspyynnöt (uusin ensin).
pub async fn pyynnot(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    adult(&state, &v)?;
    let rows = sqlx::query(&format!("select {COLUMNS} from radiolahde l where l.profile_id = $1 order by l.created_at desc limit $2"))
        .bind(v.profile.id)
        .bind(OWN_LIMIT)
        .fetch_all(&state.db)
        .await?;
    let items = rows.iter().map(lahde_json).collect::<AppResult<Vec<_>>>()?;
    Ok(Json(json!({ "requests": items })))
}

// ------------------------------------------------------------------ podcastit

pub async fn podcastit(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    let radio = adult_osa(&state, &v, Osa::Podcastit)?;
    let r = radio.call(Method::GET, "/api/podcasts", None).await?;
    let list: Vec<Value> = r
        .get("podcasts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|p| {
            json!({
                "id": p.get("id"),
                "title": p.get("title"),
                "author": p.get("author"),
                "description": p.get("description"),
                "hasCover": p.get("has_cover").and_then(Value::as_i64).unwrap_or(0) != 0 || p.get("has_cover").and_then(Value::as_bool).unwrap_or(false),
                "ready": p.get("ready"),
                "keep": p.get("keep"),
                "checkedAt": p.get("checked_at"),
                "error": p.get("last_error").and_then(Value::as_str).filter(|s| !s.is_empty()),
            })
        })
        .collect();
    Ok(Json(json!({ "podcasts": list, "admin": v.profile.is_owner() && v.auth.is_admin() })))
}

pub async fn jaksot(State(state): State<AppState>, v: Viewer, Path(id): Path<i64>) -> AppResult<Json<Value>> {
    let radio = adult_osa(&state, &v, Osa::Podcastit)?;
    let r = radio.call(Method::GET, &format!("/api/podcasts/{id}/episodes?limit=50"), None).await?;
    let eps: Vec<Value> = r.get("episodes").and_then(Value::as_array).cloned().unwrap_or_default();
    let ids: Vec<i32> = eps.iter().filter_map(|e| e.get("id").and_then(Value::as_i64)).map(|i| i as i32).collect();
    let kohdat: Vec<(i32, f32, f32, bool)> =
        sqlx::query_as("select episode_id, position, duration, played from podcast_kohta where profile_id = $1 and episode_id = any($2)")
            .bind(v.profile.id)
            .bind(&ids)
            .fetch_all(&state.db)
            .await?;
    let out: Vec<Value> = eps
        .iter()
        .map(|e| {
            let eid = e.get("id").and_then(Value::as_i64).unwrap_or(-1) as i32;
            let k = kohdat.iter().find(|k| k.0 == eid);
            json!({
                "id": eid,
                "title": e.get("title"),
                "description": e.get("description"),
                "published": e.get("published"),
                "duration": e.get("duration"),
                "state": e.get("state"),
                "ready": e.get("state").and_then(Value::as_str) == Some("ready"),
                "position": k.map(|k| k.1).unwrap_or(0.0),
                "played": k.is_some_and(|k| k.3),
            })
        })
        .collect();
    Ok(Json(json!({ "episodes": out })))
}

pub async fn kansi(State(state): State<AppState>, v: Viewer, Path(id): Path<i64>) -> AppResult<Response> {
    let radio = adult_osa(&state, &v, Osa::Podcastit)?;
    let resp = radio.virta(&format!("/api/podcasts/{id}/cover"), None).await?;
    let tyyppi = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    let tyyppi = tyyppi.split(';').next().unwrap_or("").trim().to_string();
    if !["image/jpeg", "image/png", "image/webp", "image/gif"].contains(&tyyppi.as_str()) {
        return Err(AppError::NotFound);
    }
    let bytes = resp.bytes().await.map_err(|e| AppError::Upstream(format!("Radiopaja: {}", e.without_url())))?;
    if bytes.len() > COVER_MAX {
        return Err(AppError::NotFound);
    }
    Response::builder()
        .header(header::CONTENT_TYPE, tyyppi)
        .header(header::CACHE_CONTROL, "private, max-age=86400")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(Body::from(bytes))
        .map_err(|e| AppError::Internal(e.into()))
}

/// Jakson ääni (Range välitetään, joten kelaus ja jatka-kohta toimivat).
pub async fn aani(State(state): State<AppState>, v: Viewer, Path(id): Path<i64>, headers: HeaderMap) -> AppResult<Response> {
    let radio = adult_osa(&state, &v, Osa::Podcastit)?;
    let resp = radio.virta(&format!("/api/episodes/{id}/audio"), headers.get(header::RANGE)).await?;
    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut out = Response::builder().status(status);
    let h = out.headers_mut().expect("rakentaja on kunnossa");
    let upstream = resp.headers().clone();
    audio_headers(h, &upstream, "private, max-age=3600");
    out.body(Body::from_stream(resp.bytes_stream())).map_err(|e| AppError::Internal(e.into()))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct KohtaBody {
    position: f64,
    duration: Option<f64>,
    played: Option<bool>,
}

pub async fn kohta(State(state): State<AppState>, v: Viewer, Path(id): Path<i64>, Json(b): Json<KohtaBody>) -> AppResult<Json<Value>> {
    adult_osa(&state, &v, Osa::Podcastit)?;
    if !(0..=i32::MAX as i64).contains(&id) {
        return Err(AppError::NotFound);
    }
    let ok = |x: f64| x.is_finite() && (0.0..=86_400.0 * 2.0).contains(&x);
    let duration = b.duration.unwrap_or(0.0);
    if !ok(b.position) || !ok(duration) {
        return Err(AppError::BadRequest("kohta ei kelpaa".into()));
    }
    // Loppuun asti (alle minuutti jäljellä) = kuunneltu.
    let played = b.played.unwrap_or(duration > 0.0 && duration - b.position < 60.0);
    sqlx::query(
        r#"insert into podcast_kohta (profile_id, episode_id, position, duration, played, updated_at)
           values ($1, $2, $3, $4, $5, now())
           on conflict (profile_id, episode_id) do update
              set position = excluded.position, duration = excluded.duration, played = excluded.played, updated_at = now()"#,
    )
    .bind(v.profile.id)
    .bind(id as i32)
    .bind(b.position as f32)
    .bind(duration as f32)
    .bind(played)
    .execute(&state.db)
    .await?;
    Ok(Json(json!({ "position": b.position, "played": played })))
}

// ------------------------------------------------------------------ ylläpito

#[derive(Deserialize)]
pub struct AdminQuery {
    tila: Option<String>,
}

pub async fn admin_list(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Query(q): Query<AdminQuery>) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    if state.radio.is_none() {
        return Ok(Json(json!({ "sources": [], "counts": {}, "hosts": [], "enabled": false })));
    }
    let filter = q.tila.as_deref().unwrap_or("odottaa");
    if filter != "kaikki" && !STATUSES.contains(&filter) {
        return Err(AppError::BadRequest("tila: odottaa, lisatty, hylatty, virhe tai kaikki".into()));
    }
    let rows = sqlx::query(&format!(
        r#"select {COLUMNS}, l.profile_name, a.display_name as account_name, d.display_name as decided_by_name
             from radiolahde l
             join account a on a.id = l.account_id
             left join account d on d.id = l.decided_by
            where $1 = 'kaikki' or l.status = $1
            order by l.created_at desc
            limit $2"#
    ))
    .bind(filter)
    .bind(ADMIN_LIMIT)
    .fetch_all(&state.db)
    .await?;
    let mut items = Vec::with_capacity(rows.len());
    for r in &rows {
        let mut s = lahde_json(r)?;
        s["profileName"] = json!(r.try_get::<String, _>("profile_name")?);
        s["accountName"] = json!(r.try_get::<String, _>("account_name")?);
        s["decidedBy"] = json!(r.try_get::<Option<String>, _>("decided_by_name")?);
        items.push(s);
    }
    let counts: Vec<(String, i64)> = sqlx::query_as("select status, count(*) from radiolahde group by status").fetch_all(&state.db).await?;
    let counts: serde_json::Map<String, Value> = counts.into_iter().map(|(k, n)| (k, json!(n))).collect();
    let hosts: Vec<String> = sqlx::query_scalar("select host from radiopalvelin order by host").fetch_all(&state.db).await?;
    Ok(Json(json!({ "sources": items, "counts": counts, "hosts": hosts, "enabled": true })))
}

/// Hyväksyntä: palvelin hyväksytyksi, ja kaikki sen odottavat pyynnöt Radiopajaan.
pub async fn admin_approve(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let radio = radio_of(&state)?;
    let (status, host): (String, String) = sqlx::query_as("select status, host from radiolahde where id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    if status != "odottaa" {
        return Err(AppError::Conflict("pyyntö on jo käsitelty"));
    }
    sqlx::query("insert into radiopalvelin (host, approved_by) values ($1, $2) on conflict do nothing")
        .bind(&host)
        .bind(auth.account.id)
        .execute(&state.db)
        .await?;
    let pending: Vec<(Uuid, String, String, String)> =
        sqlx::query_as("select id, kind, url, name from radiolahde where host = $1 and status = 'odottaa' order by created_at")
            .bind(&host)
            .fetch_all(&state.db)
            .await?;
    let (mut lisatty, mut virhe) = (0, 0);
    let mut own = json!({ "status": "lisatty" });
    for (rid, kind, url, name) in pending {
        let (st, radio_id, reason, nimi) = match send(radio, &kind, &url, &name).await {
            Ok((r, n)) => ("lisatty", Some(r as i32), None, n),
            Err(e) => ("virhe", None, Some(e.to_string().chars().take(300).collect::<String>()), name.clone()),
        };
        if st == "lisatty" {
            lisatty += 1;
        } else {
            virhe += 1;
        }
        sqlx::query(
            "update radiolahde set status = $2, radio_id = $3, reason = $4, name = $5, decided_at = now(), decided_by = $6 where id = $1 and status = 'odottaa'",
        )
        .bind(rid)
        .bind(st)
        .bind(radio_id)
        .bind(reason.as_deref())
        .bind(&nimi)
        .bind(auth.account.id)
        .execute(&state.db)
        .await?;
        if rid == id {
            own = json!({ "status": st, "reason": reason, "radioId": radio_id });
        }
    }
    db::audit(&state.db, Some(auth.account.id), None, "radiolahde_hyvaksytty", json!({ "id": id, "palvelin": host, "lisatty": lisatty, "virhe": virhe }))
        .await;
    tracing::info!(tapahtuma = "radiolahde_hyvaksytty", lisatty, virhe, "Radiopajan palvelin hyväksytty");
    own["host"] = json!(host);
    own["added"] = json!(lisatty);
    own["failed"] = json!(virhe);
    Ok(Json(own))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields, rename = "RadioOsioDeclineBody"))]
pub struct DeclineBody {
    reason: Option<String>,
}

pub async fn admin_decline(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Path(id): Path<Uuid>,
    Json(b): Json<DeclineBody>,
) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let reason = clean_reason(b.reason.as_deref())?;
    let n = sqlx::query(
        "update radiolahde set status = 'hylatty', reason = $2, decided_at = now(), decided_by = $3 where id = $1 and status = 'odottaa'",
    )
    .bind(id)
    .bind(reason.as_deref())
    .bind(auth.account.id)
    .execute(&state.db)
    .await?
    .rows_affected();
    if n == 0 {
        let exists: bool = sqlx::query_scalar("select exists(select 1 from radiolahde where id = $1)").bind(id).fetch_one(&state.db).await?;
        return Err(if exists { AppError::Conflict("pyyntö on jo käsitelty") } else { AppError::NotFound });
    }
    db::audit(&state.db, Some(auth.account.id), None, "radiolahde_hylatty", json!({ "id": id, "syy": reason })).await;
    Ok(Json(json!({ "status": "hylatty" })))
}

/// Kanavan poisto Radiopajasta (ylläpito).
pub async fn admin_remove_channel(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Path(id): Path<i64>) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let radio = radio_of(&state)?;
    radio.call(Method::DELETE, &format!("/api/channels/{id}"), None).await?;
    db::audit(&state.db, Some(auth.account.id), None, "radiokanava_poistettu", json!({ "radiopaja": id })).await;
    Ok(Json(json!({ "ok": true })))
}

/// Podcastin poisto Radiopajasta (ylläpito): jaksot poistuvat Radiopajan kansiosta.
pub async fn admin_remove_podcast(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Path(id): Path<i64>) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let radio = radio_of(&state)?;
    radio.call(Method::DELETE, &format!("/api/podcasts/{id}"), None).await?;
    db::audit(&state.db, Some(auth.account.id), None, "podcast_poistettu", json!({ "radiopaja": id })).await;
    Ok(Json(json!({ "ok": true })))
}

// ------------------------------------------------------------------ Musiikki-kirjaston rajaus

const LIBS_TTL: Duration = Duration::from_secs(10 * 60);

/// Musiikkikirjastot (tunniste, onko Radiopajan kirjasto) profiilin näkymistä; välimuistissa 10 min.
async fn music_libraries(state: &AppState, v: &Viewer, radio: &Radio) -> AppResult<Vec<(String, bool)>> {
    {
        let c = radio.kirjastot.lock().await;
        if let Some((t, libs)) = c.as_ref() {
            if t.elapsed() < LIBS_TTL {
                return Ok(libs.clone());
            }
        }
    }
    let views = crate::media::call(state, v, Method::GET, "/UserViews", &[crate::media::uid(v)], None).await?;
    let mut libs: Vec<(String, bool)> = views
        .get("Items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|i| i["CollectionType"].as_str() == Some("music"))
        .filter_map(|i| Some((i["Id"].as_str()?.to_string(), i["Name"].as_str() == Some(radio.library.as_str()))))
        .collect();
    let mut c = radio.kirjastot.lock().await;
    // Lapsiprofiilin näkymässä ei ole Radiopajaa: yhdistetään aiempaan, jotta kirjastojen tunnisteet pysyvät tiedossa.
    if let Some((_, old)) = c.as_ref() {
        for o in old {
            if !libs.iter().any(|l| l.0 == o.0) {
                libs.push(o.clone());
            }
        }
    }
    *c = Some((Instant::now(), libs.clone()));
    Ok(libs)
}

/// P-RADIO6: Musiikki-kirjasto näyttää myös Radiopajan kappaleet. Kun selataan muuta musiikkikirjastoa kuin
/// Radiopajaa, Jellyfinin `parentId` jätetään pois: Jellyfin palauttaa silloin kaikki profiilin näkemät
/// musiikkikirjastot (aikuisella Musiikki + Radiopaja; lapsiprofiililla vain Musiikki, EnabledFolders rajaa).
/// `true` = `parentId` pidetään.
pub async fn keep_parent(state: &AppState, v: &Viewer, parent: &str) -> bool {
    let Some(radio) = state.radio.as_ref() else {
        return true;
    };
    let Ok(libs) = music_libraries(state, v, radio).await else {
        return true;
    };
    let is_other_music = libs.iter().any(|(id, radio)| id == parent && !radio);
    let has_radio = libs.iter().any(|(_, radio)| *radio);
    !(is_other_music && has_radio)
}

/// `/api/libraries`: onko kirjasto Radiopajan kirjasto (käyttöliittymä vie sen Radiopaja-sivulle).
pub fn is_radio_library(state: &AppState, name: Option<&str>, kind: Option<&str>) -> bool {
    match (state.radio.as_ref(), name, kind) {
        (Some(r), Some(n), Some("music")) => n == r.library,
        _ => false,
    }
}
