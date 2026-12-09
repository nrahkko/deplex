//! Kappaletoiveet Radiopajaan (1.8, päätös 5.12.2026: P-RADIO1–5 = B, B, B, A, A).
//!
//! Radiopaja on oma konttinsa (`media-radio`) Median takana: se kuuntelee radiokanavia tarpeen mukaan, leikkaa
//! toivotun kappaleen talteen, kun se soi, ja tallentaa sen Jellyfinin kirjastoon *Radiopaja*. Selain ei puhu
//! Radiopajalle: vain ydin, omassa linkkiverkossa ja avaimella (`DEPLEX_RADIO_KEY_FILE`).
//!
//! - `POST /api/radiotoiveet` (`{artist, title}`): toive lähtee Radiopajaan heti. Lapsiprofiilit eivät toivo
//!   kappaleita, koska Radiopaja-kirjasto ei näy niille oletuksena (P-RADIO4). Enintään 10 toivetta tunnissa tiliä
//!   kohden ja 20 avointa profiilia kohden.
//! - Nettihaku (P-RADIO3 = B): Radiopaja hakee kappaleen netistä vasta radio-odotuksen jälkeen ja oman
//!   päiväkiintiönsä puitteissa, ja vain jos toiveella on **lupa**. Ylläpitäjän pääprofiilin toiveella lupa on heti;
//!   muille ylläpitäjä antaa sen (Asetukset → Toiveet → Kappaleet) tai hylkää toiveen.
//! - `GET /api/radiotoiveet/omat`: profiilin omat kappaletoiveet tiloineen. Hylkäykset ja kirjastoon tulot näkyvät
//!   toivojalle samoissa ilmoituksissa kuin elokuvatoiveet (`toiveet::notices`).
//! - Taustatehtävä lukee avointen toiveiden tilan Radiopajasta 2 minuutin välein (heti uuden toiveen jälkeen):
//!   valmis → *kirjastossa*, epäonnistunut tai vanhentunut → *ei löytynyt*. Kirjastoon tulleelle haetaan Jellyfinistä
//!   albumi (Kuuntele-linkki); tarvittaessa ydin päivittää vain Radiopaja-kirjaston.

use std::{
    sync::LazyLock,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use axum::{
    Json,
    extract::{Path, Query, State},
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use time::OffsetDateTime;
use tokio::sync::Notify;
use uuid::Uuid;

use crate::{
    auth::session::{AdminAuth, Viewer},
    config::RadioConfig,
    db,
    error::{AppError, AppResult},
    state::AppState,
    toiveet::{clean_reason, require_owner},
};

const PER_HOUR: i64 = 10;
const OPEN_MAX: i64 = 20;
const ARTIST_MAX: usize = 120;
const TITLE_MAX: usize = 160;
const OWN_LIMIT: i64 = 50;
const ADMIN_LIMIT: i64 = 300;
const SYNC_EVERY: Duration = Duration::from_secs(2 * 60);
/// Kirjaston päivitys enintään näin usein (kappale on Radiopajan kansiossa, mutta Jellyfin ei vielä näe sitä).
const SCAN_GAP: Duration = Duration::from_secs(10 * 60);
/// Radiopajan tilaa luetaan näin monesta uusimmasta toiveesta (riittää: avoimia on enintään 20 profiilia kohden).
const RADIO_LIST: u32 = 500;
pub const STATUSES: [&str; 4] = ["radiossa", "kirjastossa", "hylatty", "ei_loytynyt"];

static WAKE: LazyLock<Notify> = LazyLock::new(Notify::new);
static LAST_SCAN: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

// ------------------------------------------------------------------ Radiopajan asiakas

pub struct Radio {
    http: reqwest::Client,
    /// 1.9: suorat lähetykset ja jaksot (ei kokonaisaikarajaa: kuuntelu voi kestää tunteja).
    pub(crate) virta: reqwest::Client,
    /// 1.9: musiikkikirjastojen tunnisteet (Radiopaja-kirjasto erikseen) välimuistissa 10 min.
    pub(crate) kirjastot: tokio::sync::Mutex<Option<(Instant, Vec<(String, bool)>)>>,
    base: String,
    key: String,
    /// Jellyfinin kirjasto, johon Radiopaja tallentaa (`DEPLEX_RADIO_LIBRARY`, oletus *Radiopaja*).
    pub library: String,
    /// Deplex 0.15: kappaleiden nauhoitus kanavalta (`DEPLEX_RADIO_RECORDING`, oletus päällä). Pois = vain live-radio ja
    /// podcastit: kappaletoiveet piilossa ja niiden kutsut 403. Sama arvo menee Radiopajalle (`RADIOPAJA_RECORDING`).
    pub recording: bool,
    /// Deplex 0.15: live-radio (`DEPLEX_RADIO_LIVE`) ja podcastit (`DEPLEX_RADIO_PODCASTS`), oletus päällä.
    pub live: bool,
    pub podcasts: bool,
}

/// Deplex 0.15: Radiopajan kirjaston kansio Jellyfinissä (compose.radio.yaml liittää sen vain luku -tilassa).
pub const KIRJASTON_KANSIO: &str = "/radiopaja";

fn nauhoitus_ymparistosta(v: Option<&str>) -> bool {
    !matches!(v.map(|s| s.trim().to_ascii_lowercase()).as_deref(), Some("0" | "false" | "no" | "off" | "ei"))
}

impl Radio {
    pub fn new(cfg: &RadioConfig) -> Result<Self> {
        let http = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("media-ydin/", env!("CARGO_PKG_VERSION")))
            .build()?;
        let library = std::env::var("DEPLEX_RADIO_LIBRARY").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let virta = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(3))
            .read_timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("media-ydin/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self {
            http,
            virta,
            kirjastot: tokio::sync::Mutex::new(None),
            base: cfg.url.as_str().trim_end_matches('/').to_string(),
            key: cfg.key.clone(),
            library: library.unwrap_or_else(|| "Radiopaja".to_string()),
            recording: nauhoitus_ymparistosta(std::env::var("DEPLEX_RADIO_RECORDING").ok().as_deref()),
            live: nauhoitus_ymparistosta(std::env::var("DEPLEX_RADIO_LIVE").ok().as_deref()),
            podcasts: nauhoitus_ymparistosta(std::env::var("DEPLEX_RADIO_PODCASTS").ok().as_deref()),
        })
    }

    pub(crate) async fn call(&self, method: Method, path: &str, body: Option<Value>) -> AppResult<Value> {
        let mut rq = self.http.request(method, format!("{}{path}", self.base)).header("X-Radiopaja-Avain", &self.key);
        if let Some(b) = body {
            rq = rq.json(&b);
        }
        let r = rq.send().await.map_err(|e| AppError::Upstream(format!("Radiopaja: {}", e.without_url())))?;
        let status = r.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Err(AppError::NotFound);
        }
        if status == reqwest::StatusCode::BAD_REQUEST {
            let detail = r.json::<Value>().await.ok().and_then(|v| v.get("detail").and_then(Value::as_str).map(str::to_string));
            return Err(AppError::BadRequest(detail.unwrap_or_else(|| "Radiopaja hylkäsi pyynnön".into()).chars().take(300).collect()));
        }
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(AppError::TooMany("Radiopajalla on jo liian monta kuuntelijaa"));
        }
        if !status.is_success() {
            return Err(AppError::Upstream(format!("Radiopaja vastasi {status}")));
        }
        r.json::<Value>().await.map_err(|e| AppError::Upstream(format!("Radiopaja: {}", e.without_url())))
    }

    /// Uusi toive Radiopajaan. Palauttaa Radiopajan toiveen numeron.
    pub async fn create(&self, artist: &str, title: &str, lupa: bool) -> AppResult<i64> {
        let body = json!({
            "query": format!("{artist} - {title}"),
            "artist": artist,
            "title": title,
            "allow_download": lupa,
            "origin": "media",
        });
        let w = self.call(Method::POST, "/api/wishes", Some(body)).await?;
        w.get("id").and_then(Value::as_i64).ok_or_else(|| AppError::Upstream("Radiopaja: toiveen numero puuttuu".into()))
    }

    /// 1.9: suora pyyntö virtana (live-radio, jakson ääni). Range välitetään.
    pub(crate) async fn virta(&self, path: &str, range: Option<&axum::http::HeaderValue>) -> AppResult<reqwest::Response> {
        let mut rq = self.virta.get(format!("{}{path}", self.base)).header("X-Radiopaja-Avain", &self.key);
        if let Some(r) = range {
            rq = rq.header(reqwest::header::RANGE, r.clone());
        }
        let r = rq.send().await.map_err(|e| AppError::Upstream(format!("Radiopaja: {}", e.without_url())))?;
        match r.status() {
            s if s.is_success() => Ok(r),
            reqwest::StatusCode::NOT_FOUND => Err(AppError::NotFound),
            reqwest::StatusCode::TOO_MANY_REQUESTS => Err(AppError::TooMany("Radiopajalla on jo liian monta kuuntelijaa")),
            reqwest::StatusCode::RANGE_NOT_SATISFIABLE => Err(AppError::BadRequest("virheellinen alue".into())),
            s => Err(AppError::Upstream(format!("Radiopaja vastasi {s}"))),
        }
    }

    pub async fn allow(&self, id: i64, lupa: bool) -> AppResult<()> {
        self.call(Method::POST, &format!("/api/wishes/{id}/allow"), Some(json!({ "allow": lupa }))).await.map(|_| ())
    }

    /// Toiveen poisto Radiopajasta. Jo poistettu on kunnossa.
    pub async fn remove(&self, id: i64) -> AppResult<()> {
        match self.call(Method::DELETE, &format!("/api/wishes/{id}"), None).await {
            Ok(_) | Err(AppError::NotFound) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Radiopajan uusimmat toiveet (tila, tilateksti, virhe).
    pub async fn wishes(&self) -> AppResult<Vec<Value>> {
        let v = self.call(Method::GET, &format!("/api/wishes?limit={RADIO_LIST}"), None).await?;
        Ok(v.get("wishes").and_then(Value::as_array).cloned().unwrap_or_default())
    }
}

fn radio_of(state: &AppState) -> AppResult<&Radio> {
    state.radio.as_ref().ok_or(AppError::NotFound)
}

/// Radiopajan toiveen tila Median tilaksi: `Some((tila, syy))`, kun toive on päättynyt; `None` = yhä auki.
pub fn final_state(w: &Value) -> Option<(&'static str, Option<String>)> {
    match w.get("state").and_then(Value::as_str) {
        Some("done") => Some(("kirjastossa", None)),
        Some("failed") => {
            let syy = w
                .get("last_error")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Kappaletta ei saatu talteen");
            Some(("ei_loytynyt", Some(syy.chars().take(500).collect())))
        }
        _ => None,
    }
}

/// Toivojalle näytettävä vaihe: odottavalle Radiopajan laskema teksti, muuten edistyminen.
pub fn phase_text(w: &Value) -> Option<String> {
    let pick = |k: &str| w.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let text = match w.get("state").and_then(Value::as_str) {
        Some("waiting") => pick("wait_text").or_else(|| pick("progress")).or(Some("Odottaa radiosta")),
        Some("queued") => Some("Jonossa"),
        Some("downloading") => Some("Haetaan netistä"),
        Some("recording" | "cutting" | "tagging") => Some("Nauhoitetaan radiosta"),
        _ => pick("progress"),
    };
    text.map(|s| s.chars().take(300).collect())
}

/// Esittäjä ja kappale: välilyönnit siistitään, ohjausmerkit ja tyhjät hylätään.
pub fn clean_field(raw: &str, max: usize, name: &str) -> AppResult<String> {
    let s = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.is_empty() || s.chars().count() > max || s.chars().any(char::is_control) {
        return Err(AppError::BadRequest(format!("{name}: 1–{max} merkkiä")));
    }
    Ok(s)
}

// ------------------------------------------------------------------ toivojan reitit

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields, rename = "RadioWishBody"))]
pub struct WishBody {
    artist: String,
    title: String,
}

pub async fn create(State(state): State<AppState>, v: Viewer, Json(b): Json<WishBody>) -> AppResult<Json<Value>> {
    let radio = radio_of(&state)?;
    if !radio.recording {
        return Err(AppError::Forbidden("kappaleiden nauhoitus on pois käytöstä"));
    }
    if v.profile.kind == "child" {
        return Err(AppError::Forbidden("kappaletoiveet eivät ole käytössä lapsiprofiilissa"));
    }
    let artist = clean_field(&b.artist, ARTIST_MAX, "esittäjä")?;
    let title = clean_field(&b.title, TITLE_MAX, "kappale")?;
    let account = &v.auth.account;
    let recent: i64 = sqlx::query_scalar(
        "select count(*) from audit_log where account_id = $1 and event = 'radiotoive' and at > now() - interval '1 hour'",
    )
    .bind(account.id)
    .fetch_one(&state.db)
    .await?;
    if recent >= PER_HOUR {
        return Err(AppError::TooMany("liian monta kappaletoivetta tunnin sisällä"));
    }
    let open: Vec<(Uuid, String, String)> = sqlx::query_as(
        "select id, lower(artist), lower(title) from radiotoive where profile_id = $1 and status = 'radiossa'",
    )
    .bind(v.profile.id)
    .fetch_all(&state.db)
    .await?;
    if let Some((id, _, _)) = open.iter().find(|(_, a, t)| *a == artist.to_lowercase() && *t == title.to_lowercase()) {
        return Ok(Json(json!({ "status": "exists", "id": id })));
    }
    if open.len() as i64 >= OPEN_MAX {
        return Err(AppError::TooMany("avoimia kappaletoiveita on jo 20"));
    }
    // Ylläpitäjän pääprofiili: nettihaun lupa heti (kuten elokuvatoiveiden hyväksyntä, päätös 31.10.2026).
    let lupa = v.profile.is_owner() && v.auth.is_admin();
    let id: Uuid = sqlx::query_scalar(
        r#"insert into radiotoive (account_id, profile_id, profile_name, artist, title, lupa, decided_at, decided_by, vaihe)
           values ($1, $2, $3, $4, $5, $6, case when $6 then now() end, case when $6 then $1 end, 'Lähetetään')
           returning id"#,
    )
    .bind(account.id)
    .bind(v.profile.id)
    .bind(&v.profile.name)
    .bind(&artist)
    .bind(&title)
    .bind(lupa)
    .fetch_one(&state.db)
    .await?;
    // Lähetys heti; jos Radiopaja ei vastaa, taustatehtävä yrittää uudelleen (toive ei katoa).
    let sent = match radio.create(&artist, &title, lupa).await {
        Ok(rid) => {
            sqlx::query("update radiotoive set radio_id = $2, vaihe = 'Odottaa radiosta' where id = $1")
                .bind(id)
                .bind(rid as i32)
                .execute(&state.db)
                .await?;
            Some(rid)
        }
        Err(e) => {
            tracing::warn!(virhe = %e, "kappaletoive ei mennyt Radiopajaan, yritetään uudelleen taustalla");
            None
        }
    };
    db::audit(
        &state.db,
        Some(account.id),
        Some(v.profile.id),
        "radiotoive",
        json!({ "id": id, "esittaja": artist, "kappale": title, "lupa": lupa, "radiopaja": sent }),
    )
    .await;
    tracing::info!(tapahtuma = "radiotoive", lupa, lahetetty = sent.is_some(), "kappaletoive Radiopajaan");
    WAKE.notify_one();
    Ok(Json(json!({ "status": "radiossa", "id": id, "lupa": lupa })))
}

fn rfc3339(t: OffsetDateTime) -> Option<String> {
    t.format(&time::format_description::well_known::Rfc3339).ok()
}

const COLUMNS: &str =
    "r.id, r.artist, r.title, r.status, r.lupa, r.vaihe, r.reason, r.item_id, r.created_at, r.decided_at, r.available_at";

/// Kappaletoive samassa muodossa kuin elokuvatoive (`type: music`), jotta ilmoitukset ja listat toimivat samoin.
pub fn wish_json(r: &sqlx::postgres::PgRow) -> AppResult<Value> {
    let id: Uuid = r.try_get("id")?;
    let artist: String = r.try_get("artist")?;
    let title: String = r.try_get("title")?;
    let status: String = r.try_get("status")?;
    let lupa: bool = r.try_get("lupa")?;
    let vaihe: Option<String> = r.try_get("vaihe")?;
    let reason: Option<String> = r.try_get("reason")?;
    let item_id: Option<String> = r.try_get("item_id")?;
    let created: OffsetDateTime = r.try_get("created_at")?;
    let decided: Option<OffsetDateTime> = r.try_get("decided_at")?;
    let available: Option<OffsetDateTime> = r.try_get("available_at")?;
    Ok(json!({
        "id": id,
        "type": "music",
        "title": format!("{artist} – {title}"),
        "artist": artist,
        "song": title,
        "status": status,
        "lupa": lupa,
        "phase": vaihe,
        "reason": reason,
        "itemId": item_id,
        "poster": null,
        "year": null,
        "createdAt": rfc3339(created),
        "decidedAt": decided.and_then(rfc3339),
        "availableAt": available.and_then(rfc3339),
    }))
}

pub async fn own(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    radio_of(&state)?;
    let rows = sqlx::query(&format!("select {COLUMNS} from radiotoive r where r.profile_id = $1 order by r.created_at desc limit $2"))
        .bind(v.profile.id)
        .bind(OWN_LIMIT)
        .fetch_all(&state.db)
        .await?;
    let wishes = rows.iter().map(wish_json).collect::<AppResult<Vec<_>>>()?;
    Ok(Json(json!({ "wishes": wishes })))
}

/// Kuittaamattomat ilmoitukset toivojalle (yhdistetään elokuvatoiveiden ilmoituksiin): hylätyt, ei löytyneet ja
/// kirjastoon tulleet, joilla on albumi (Kuuntele) tai jotka ovat odottaneet albumia yli 6 tuntia.
pub async fn notices(state: &AppState, profile_id: Uuid, days: i32) -> AppResult<Vec<Value>> {
    if state.radio.is_none() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(&format!(
        r#"select {COLUMNS} from radiotoive r
            where r.profile_id = $1 and r.notice_seen_at is null
              and ((r.status in ('hylatty', 'ei_loytynyt') and coalesce(r.decided_at, r.created_at) > now() - make_interval(days => $2::int))
                or (r.status = 'kirjastossa' and r.available_at > now() - make_interval(days => $2::int)
                    and (r.item_id is not null or r.available_at <= now() - interval '{}')))
            order by coalesce(r.available_at, r.decided_at, r.created_at) desc
            limit 10"#,
        crate::toiveet::ITEM_WAIT_SQL
    ))
    .bind(profile_id)
    .bind(days)
    .fetch_all(&state.db)
    .await?;
    rows.iter().map(wish_json).collect()
}

pub async fn ack(state: &AppState, profile_id: Uuid, ids: &[Uuid]) -> AppResult<u64> {
    if state.radio.is_none() {
        return Ok(0);
    }
    Ok(sqlx::query("update radiotoive set notice_seen_at = now() where profile_id = $1 and id = any($2) and notice_seen_at is null")
        .bind(profile_id)
        .bind(ids)
        .execute(&state.db)
        .await?
        .rows_affected())
}

// ------------------------------------------------------------------ ylläpito

#[derive(Deserialize)]
pub struct AdminQuery {
    tila: Option<String>,
}

pub async fn admin_list(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Query(q): Query<AdminQuery>) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    if state.radio.is_none() {
        return Ok(Json(json!({ "wishes": [], "counts": {}, "enabled": false })));
    }
    let filter = q.tila.as_deref().unwrap_or("luvatta");
    if !matches!(filter, "luvatta" | "kaikki") && !STATUSES.contains(&filter) {
        return Err(AppError::BadRequest("tila: luvatta, radiossa, kirjastossa, hylatty, ei_loytynyt tai kaikki".into()));
    }
    let rows = sqlx::query(&format!(
        r#"select {COLUMNS}, r.profile_name, a.display_name as account_name, d.display_name as decided_by_name
             from radiotoive r
             join account a on a.id = r.account_id
             left join account d on d.id = r.decided_by
            where $1 = 'kaikki' or ($1 = 'luvatta' and r.status = 'radiossa' and not r.lupa) or r.status = $1
            order by r.created_at desc
            limit $2"#
    ))
    .bind(filter)
    .bind(ADMIN_LIMIT)
    .fetch_all(&state.db)
    .await?;
    let mut wishes = Vec::with_capacity(rows.len());
    for r in &rows {
        let mut w = wish_json(r)?;
        w["profileName"] = json!(r.try_get::<String, _>("profile_name")?);
        w["accountName"] = json!(r.try_get::<String, _>("account_name")?);
        w["decidedBy"] = json!(r.try_get::<Option<String>, _>("decided_by_name")?);
        wishes.push(w);
    }
    let luvatta: i64 = sqlx::query_scalar("select count(*) from radiotoive where status = 'radiossa' and not lupa")
        .fetch_one(&state.db)
        .await?;
    let counts: Vec<(String, i64)> = sqlx::query_as("select status, count(*) from radiotoive group by status").fetch_all(&state.db).await?;
    let mut counts: serde_json::Map<String, Value> = counts.into_iter().map(|(k, n)| (k, json!(n))).collect();
    counts.insert("luvatta".into(), json!(luvatta));
    Ok(Json(json!({ "wishes": wishes, "counts": counts, "enabled": true })))
}

/// Nettihaun lupa (P-RADIO3): Radiopaja saa hakea kappaleen netistä radio-odotuksen jälkeen.
pub async fn admin_allow(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let radio = radio_of(&state)?;
    let row: (String, bool, Option<i32>) = sqlx::query_as("select status, lupa, radio_id from radiotoive where id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    if row.0 != "radiossa" {
        return Err(AppError::Conflict("toive on jo päättynyt"));
    }
    if row.1 {
        return Ok(Json(json!({ "lupa": true })));
    }
    if let Some(rid) = row.2 {
        radio.allow(rid as i64, true).await?;
    }
    sqlx::query("update radiotoive set lupa = true, decided_at = now(), decided_by = $2 where id = $1")
        .bind(id)
        .bind(auth.account.id)
        .execute(&state.db)
        .await?;
    db::audit(&state.db, Some(auth.account.id), None, "radiotoive_lupa", json!({ "id": id, "radiopaja": row.2 })).await;
    tracing::info!(tapahtuma = "radiotoive_lupa", "kappaletoiveelle nettihaun lupa");
    Ok(Json(json!({ "lupa": true })))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields, rename = "RadioDeclineBody"))]
pub struct DeclineBody {
    reason: Option<String>,
}

/// Hylkäys: toive poistetaan Radiopajasta, ja toivoja saa ilmoituksen syineen.
pub async fn admin_decline(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Path(id): Path<Uuid>,
    Json(b): Json<DeclineBody>,
) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let radio = radio_of(&state)?;
    let reason = clean_reason(b.reason.as_deref())?;
    let row: (String, Option<i32>) = sqlx::query_as("select status, radio_id from radiotoive where id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    if row.0 != "radiossa" {
        return Err(AppError::Conflict("toive on jo päättynyt"));
    }
    if let Some(rid) = row.1 {
        radio.remove(rid as i64).await?;
    }
    sqlx::query(
        "update radiotoive set status = 'hylatty', reason = $2, decided_at = now(), decided_by = $3, vaihe = null where id = $1 and status = 'radiossa'",
    )
    .bind(id)
    .bind(reason.as_deref())
    .bind(auth.account.id)
    .execute(&state.db)
    .await?;
    db::audit(&state.db, Some(auth.account.id), None, "radiotoive_hylatty", json!({ "id": id, "syy": reason })).await;
    tracing::info!(tapahtuma = "radiotoive_hylatty", "kappaletoive hylätty");
    Ok(Json(json!({ "status": "hylatty" })))
}

// ------------------------------------------------------------------ synkronointi

pub async fn run(state: AppState) {
    if state.radio.is_none() {
        return;
    }
    crate::radio_osio::seed(&state).await;
    // Deplex 0.14: kirjaston luonti omana tehtävänään, ettei Jellyfinin odotus viivästytä toiveiden tilaa.
    let st = state.clone();
    tokio::spawn(async move { varmista_kirjasto(&st).await });
    let every = if state.cfg.dev_mode {
        std::env::var("DEPLEX_RADIO_SYNC_S").ok().and_then(|v| v.parse().ok()).map(Duration::from_secs).unwrap_or(SYNC_EVERY)
    } else {
        SYNC_EVERY
    };
    tokio::time::sleep(Duration::from_secs(5)).await;
    loop {
        match sync(&state).await {
            Ok(n) if n > 0 => tracing::info!(muuttui = n, "kappaletoiveiden tila päivitetty Radiopajasta"),
            Ok(_) => {}
            Err(e) => tracing::warn!(virhe = %e, "kappaletoiveiden synkronointi Radiopajasta epäonnistui"),
        }
        tokio::select! {
            _ = tokio::time::sleep(every) => {}
            _ = WAKE.notified() => tokio::time::sleep(Duration::from_secs(1)).await,
        }
    }
}

/// Deplex 0.15: Radiopajan kirjasto Jellyfiniin, jos sitä ei vielä ole (musiikki, kansio `/radiopaja`). Kirjasto ei ole
/// rajattu: aikuiset näkevät sen, lapsiprofiilit eivät (niillä on oma kirjastolistansa, P-RADIO6).
async fn varmista_kirjasto(state: &AppState) {
    let Some(radio) = state.radio.as_ref() else {
        return;
    };
    for yritys in 0..30u32 {
        if state.jf.status().await.ready {
            match state.jf.virtual_folders().await {
                Ok(f) if f.iter().any(|f| f["Name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&radio.library))) => return,
                Ok(_) => {
                    let spec = crate::config::LibrarySpec {
                        name: radio.library.clone(),
                        collection_type: "music".into(),
                        paths: vec![KIRJASTON_KANSIO.into()],
                        offline: false,
                    };
                    match state.jf.create_library(&spec, state.cfg.trickplay).await {
                        Ok(()) => {
                            let mut list = crate::setup::stored_library_list(state).await;
                            if !list.iter().any(|l| l.name.eq_ignore_ascii_case(&spec.name)) {
                                list.push(crate::setup::LibraryIn { name: spec.name.clone(), kind: "music".into(), paths: spec.paths.clone(), private: false });
                                let _ = crate::setup::store_library_list(state, &list).await;
                            }
                            tracing::info!(kirjasto = %spec.name, "Radiopajan kirjasto luotu Jellyfiniin");
                            return;
                        }
                        Err(e) => tracing::warn!(virhe = %e, "Radiopajan kirjastoa ei voitu luoda (yritetään uudelleen)"),
                    }
                }
                Err(e) => tracing::debug!(virhe = %e, "Jellyfinin kirjastoja ei saatu"),
            }
        }
        tokio::time::sleep(Duration::from_secs(20 + u64::from(yritys) * 10)).await;
    }
}

/// Avointen toiveiden tila Radiopajasta. Palauttaa muuttuneiden rivien määrän.
pub async fn sync(state: &AppState) -> Result<u64> {
    let Some(radio) = state.radio.as_ref() else {
        return Ok(0);
    };
    let rows = sqlx::query(
        r#"select id, artist, title, status, lupa, radio_id, vaihe, item_id
             from radiotoive
            where status = 'radiossa'
               or (status = 'kirjastossa' and item_id is null and available_at > now() - interval '7 days')
            order by created_at
            limit 500"#,
    )
    .fetch_all(&state.db)
    .await?;
    if rows.is_empty() {
        return Ok(0);
    }
    let mut changed = 0u64;
    let mut list: Option<Vec<Value>> = None;
    let mut missing_items = Vec::new();
    for r in &rows {
        let id: Uuid = r.try_get("id")?;
        let artist: String = r.try_get("artist")?;
        let title: String = r.try_get("title")?;
        let status: String = r.try_get("status")?;
        let lupa: bool = r.try_get("lupa")?;
        let rid: Option<i32> = r.try_get("radio_id")?;
        let vaihe: Option<String> = r.try_get("vaihe")?;
        if status == "kirjastossa" {
            missing_items.push((id, artist, title));
            continue;
        }
        let Some(rid) = rid else {
            // Lähetys ei onnistunut toivottaessa: uusi yritys.
            match radio.create(&artist, &title, lupa).await {
                Ok(n) => {
                    sqlx::query("update radiotoive set radio_id = $2, vaihe = 'Odottaa radiosta' where id = $1 and radio_id is null")
                        .bind(id)
                        .bind(n as i32)
                        .execute(&state.db)
                        .await?;
                    changed += 1;
                }
                Err(e) => tracing::debug!(virhe = %e, "kappaletoive ei vieläkään mennyt Radiopajaan"),
            }
            continue;
        };
        if list.is_none() {
            list = Some(radio.wishes().await.context("Radiopajan toiveet")?);
        }
        let w = list.as_ref().and_then(|l| l.iter().find(|w| w.get("id").and_then(Value::as_i64) == Some(rid as i64)));
        let Some(w) = w else {
            // Ei enää Radiopajassa (poistettu sen omasta näkymästä tai liian vanha listalle).
            let n = sqlx::query(
                "update radiotoive set status = 'ei_loytynyt', reason = 'Toive poistui Radiopajasta', decided_at = now(), vaihe = null where id = $1 and status = 'radiossa'",
            )
            .bind(id)
            .execute(&state.db)
            .await?
            .rows_affected();
            changed += n;
            continue;
        };
        if lupa && w.get("allow_download").and_then(Value::as_i64) == Some(0) {
            // Lupa annettiin, mutta Radiopaja ei saanut sitä (esim. oli alhaalla): korjataan.
            if let Err(e) = radio.allow(rid as i64, true).await {
                tracing::debug!(virhe = %e, "nettihaun lupaa ei saatu Radiopajaan");
            }
        }
        if let Some((next, reason)) = final_state(w) {
            let n = sqlx::query(
                r#"update radiotoive set status = $2, reason = coalesce($3, reason), vaihe = null,
                          decided_at = case when $2 = 'ei_loytynyt' then now() else decided_at end,
                          available_at = case when $2 = 'kirjastossa' then now() else available_at end
                    where id = $1 and status = 'radiossa'"#,
            )
            .bind(id)
            .bind(next)
            .bind(reason.as_deref())
            .execute(&state.db)
            .await?
            .rows_affected();
            changed += n;
            if next == "kirjastossa" {
                missing_items.push((id, artist, title));
            }
        } else {
            let phase = phase_text(w);
            if phase != vaihe {
                sqlx::query("update radiotoive set vaihe = $2 where id = $1").bind(id).bind(phase.as_deref()).execute(&state.db).await?;
            }
        }
    }
    if !missing_items.is_empty() {
        find_items(state, radio, &missing_items).await;
    }
    Ok(changed)
}

/// Kirjastoon tulleiden kappaleiden albumit Jellyfinistä (Kuuntele-linkki). Jos kappaletta ei vielä löydy,
/// päivitetään vain Radiopaja-kirjasto (enintään 10 minuutin välein).
async fn find_items(state: &AppState, radio: &Radio, rows: &[(Uuid, String, String)]) {
    let library = match state.jf.virtual_folders().await {
        Ok(f) => f.into_iter().find(|f| f["Name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&radio.library))),
        Err(e) => {
            tracing::debug!(virhe = %e, "Jellyfinin kirjastoja ei saatu");
            return;
        }
    };
    let Some(lib_id) = library.as_ref().and_then(|f| f["ItemId"].as_str()).map(str::to_string) else {
        tracing::warn!(kirjasto = %radio.library, "Radiopajan kirjastoa ei ole Jellyfinissä (DEPLEX_JELLYFIN_LIBRARIES)");
        return;
    };
    let mut not_found = false;
    for (id, artist, title) in rows {
        let q = vec![
            ("parentId", lib_id.clone()),
            ("includeItemTypes", "Audio".to_string()),
            ("recursive", "true".to_string()),
            ("searchTerm", title.chars().take(100).collect()),
            ("fields", "Path".to_string()),
            ("enableImages", "false".to_string()),
            ("enableUserData", "false".to_string()),
            ("limit", "30".to_string()),
        ];
        let items = match state.jf.admin(Method::GET, "/Items", &q, None).await {
            Ok(v) => v.get("Items").and_then(Value::as_array).cloned().unwrap_or_default(),
            Err(e) => {
                tracing::debug!(virhe = %e, "kappaleen haku Jellyfinistä");
                continue;
            }
        };
        match pick_album(&items, artist, title) {
            Some(album) => {
                let _ = sqlx::query("update radiotoive set item_id = $2 where id = $1 and item_id is null")
                    .bind(id)
                    .bind(&album)
                    .execute(&state.db)
                    .await;
            }
            None => not_found = true,
        }
    }
    if !not_found {
        return;
    }
    {
        let mut last = LAST_SCAN.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|t| t.elapsed() < SCAN_GAP) {
            return;
        }
        *last = Some(Instant::now());
    }
    if library.as_ref().and_then(|f| f["RefreshStatus"].as_str()) == Some("Running") {
        return;
    }
    let q = [
        ("Recursive", "true".to_string()),
        ("MetadataRefreshMode", "Default".to_string()),
        ("ImageRefreshMode", "Default".to_string()),
        ("ReplaceAllMetadata", "false".to_string()),
        ("ReplaceAllImages", "false".to_string()),
    ];
    match state.jf.admin(Method::POST, &format!("/Items/{lib_id}/Refresh"), &q, None).await {
        Ok(_) => {
            tracing::info!(kirjasto = %radio.library, "kappale Radiopajassa mutta ei vielä Jellyfinissä: kirjaston päivitys käynnistetty");
            WAKE.notify_one();
        }
        Err(e) => tracing::warn!(virhe = %e, "Radiopaja-kirjaston päivitys ei käynnistynyt"),
    }
}

fn norm(s: &str) -> String {
    s.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Kappaleen albumi: nimi täsmää (kirjainkoosta ja välilyönneistä riippumatta) ja esittäjä on kappaleen
/// esittäjissä tai albumin esittäjä.
pub fn pick_album(items: &[Value], artist: &str, title: &str) -> Option<String> {
    let (a, t) = (norm(artist), norm(title));
    items.iter().find_map(|i| {
        let name_ok = i.get("Name").and_then(Value::as_str).is_some_and(|n| norm(n) == t);
        let artists = i.get("Artists").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
        let album_artist = i.get("AlbumArtist").and_then(Value::as_str);
        let artist_ok = artists.chain(album_artist).any(|x| norm(x) == a);
        (name_ok && artist_ok).then(|| i.get("AlbumId").and_then(Value::as_str).map(str::to_string)).flatten()
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn nauhoituksen_kytkin() {
        use super::nauhoitus_ymparistosta as n;
        assert!(n(None) && n(Some("1")) && n(Some("true")) && n(Some("")));
        assert!(!n(Some("0")) && !n(Some("false")) && !n(Some(" OFF ")) && !n(Some("ei")));
    }

    use super::*;

    #[test]
    fn kentan_siistiminen() {
        assert_eq!(clean_field("  Mirel   Wagner ", 120, "x").unwrap(), "Mirel Wagner");
        assert!(clean_field("   ", 120, "x").is_err());
        assert!(clean_field("a\u{0007}b", 120, "x").is_err());
        assert!(clean_field(&"ä".repeat(121), 120, "x").is_err());
        assert!(clean_field(&"ä".repeat(120), 120, "x").is_ok());
    }

    #[test]
    fn radiopajan_tila() {
        assert_eq!(final_state(&json!({ "state": "done" })), Some(("kirjastossa", None)));
        assert_eq!(
            final_state(&json!({ "state": "failed", "last_error": "Ei soinut radiossa 14 vuorokaudessa" })),
            Some(("ei_loytynyt", Some("Ei soinut radiossa 14 vuorokaudessa".into())))
        );
        assert_eq!(final_state(&json!({ "state": "failed", "last_error": "" })).unwrap().1.as_deref(), Some("Kappaletta ei saatu talteen"));
        assert_eq!(final_state(&json!({ "state": "waiting" })), None);
        assert_eq!(phase_text(&json!({ "state": "waiting", "wait_text": "Haetaan netistä huomenna" })).as_deref(), Some("Haetaan netistä huomenna"));
        assert_eq!(phase_text(&json!({ "state": "waiting", "wait_text": "" })).as_deref(), Some("Odottaa radiosta"));
        assert_eq!(phase_text(&json!({ "state": "recording" })).as_deref(), Some("Nauhoitetaan radiosta"));
    }

    #[test]
    fn albumin_valinta() {
        let items = vec![
            json!({ "Name": "The Dirt (Live)", "Artists": ["Mirel Wagner"], "AlbumId": "a1" }),
            json!({ "Name": "The  dirt", "Artists": ["Joku Muu"], "AlbumId": "a2" }),
            json!({ "Name": "The Dirt", "AlbumArtist": "Mirel Wagner", "AlbumId": "a3" }),
        ];
        assert_eq!(pick_album(&items, "mirel wagner", "the dirt").as_deref(), Some("a3"));
        assert_eq!(pick_album(&items, "Ei Ole", "The Dirt"), None);
    }
}
