//! Toiveet ja trailerit (beta.18, päätös 31.10.2026).
//!
//! - `GET /api/toiveet/haku?q=` hakee Seerrin kautta elokuvia ja sarjoja, joita voi toivoa.
//! - `POST /api/toiveet` lähettää toiveen Seerriin. Kaikki profiilit voivat toivoa, myös
//!   lapsiprofiilit. Muiden kuin pääprofiilin toiveet odottavat hyväksyntää; ylläpitäjän
//!   pääprofiilin toiveet hyväksytään heti (`DEPLEX_SEERR_ADMIN_USER`, päätös 31.10.2026).
//!   Enintään 10 toivetta tunnissa tiliä kohden.
//! - `GET /api/toiveet/kuva/{koko}/{tiedosto}` välittää TMDb-julisteen, jotta selain ei ota
//!   yhteyttä ulkopuoliseen palveluun.
//! - `GET /api/items/{id}/trailer` palauttaa YouTube-trailerin tunnisteen. Lapsiprofiileille
//!   ei trailereita.
//!
//! beta.19 (päätös 31.10.2026): toiveet tauluun `toive`, jotta ylläpitäjä voi tarkastella, hyväksyä
//! ja hylätä ne Mediassa (Asetukset → Toiveet, kuten vikailmoitukset) ja toivoja saa ilmoituksen
//! hylkäyksestä syineen sekä kirjastoon tulosta.
//! - `GET /api/admin/toiveet?tila=`, `POST /api/admin/toiveet/{id}/hyvaksy`, `…/hylkaa` (role-admin,
//!   vain selain ja vain pääprofiili, jottei tilin lapsiprofiili voi hyväksyä omia toiveitaan). Hyväksyntä ja hylkäys tehdään Seerriin; Seerr vie hyväksytyn Radarriin tai Sonarriin.
//! - `GET /api/toiveet/omat` (profiilin omat toiveet), `GET /api/toiveet/ilmoitukset` ja
//!   `POST /api/toiveet/ilmoitukset/kuittaa`.
//! - Taustatehtävä lukee Seerristä 10 minuutin välein avointen toiveiden tilan: Seerrissä tehty
//!   hyväksyntä tai hylkäys ja kirjastoon tulo päivittyvät myös Mediaan.
//!
//! beta.22.1 (31.10.2026): Seerr merkitsee median saatavaksi, kun Radarr tai Sonarr on tuonut tiedoston,
//! mutta Jellyfin näkee sen vasta kirjaston skannauksessa (reaaliaikainen seuranta pois, ajastettu
//! skannaus klo 04.30). Jos kirjastoon tullutta toivetta ei löydy Jellyfinistä, ydin käynnistää kyseisen
//! kirjaston skannauksen (enintään 15 min välein, tunnin ajan) ja tarkistaa uudelleen 3 minuutin
//! kuluttua. Kirjastoon tulon ilmoitus (Media ja Matrix) odottaa Katso-linkkiä enintään 6 tuntia.

use std::{
    collections::HashMap,
    sync::LazyLock,
    time::{Duration, Instant},
};

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use time::OffsetDateTime;
use tokio::sync::Notify;
use uuid::Uuid;

use crate::{
    auth::session::{AdminAuth, Auth, Viewer},
    db,
    error::{AppError, AppResult},
    media::{call, check_id, uid},
    seerr::{self, Kind},
    state::AppState,
};

const PER_HOUR: i64 = 10;
const QUERY_MIN: usize = 2;
const QUERY_MAX: usize = 100;
const IMAGE_MAX: usize = 2 * 1024 * 1024;
const REASON_MAX: usize = 500;
const ADMIN_LIMIT: i64 = 300;
const OWN_LIMIT: i64 = 50;
/// Ilmoitukset näkyvät toivojalle tämän ajan.
const NOTICE_DAYS: i64 = 60;
const SYNC_EVERY: Duration = Duration::from_secs(10 * 60);
/// Ylläpitolista odottaa synkronointia enintään tämän verran.
const SYNC_ON_LIST: Duration = Duration::from_secs(6);
/// beta.22.1 (31.10.2026, "Apocalipsis Z": Seerr ilmoitti saapumisen klo 19.45, Jellyfin näki tiedoston
/// vasta käsin käynnistetyssä skannauksessa klo 20.22). Kun toive on Seerrin mukaan kirjastossa mutta
/// Jellyfin ei vielä löydä sitä, ydin käynnistää kirjaston skannauksen. Saman kirjastotyypin skannausten
/// väli on vähintään tämä,
const SCAN_GAP: Duration = Duration::from_secs(15 * 60);
/// ja skannauksia tehdään enintään tunnin ajan kirjastoon tulosta; sen jälkeen odotetaan yöllistä
/// skannausta (klo 04.30), ettei väärin tunnistettu kohde käynnistä skannausta 10 minuutin välein.
const SCAN_WINDOW_SQL: &str = "1 hour";
/// Skannauksen jälkeen seuraava kierros tämän ajan kuluttua (ei 10 minuutin päästä).
const RECHECK_AFTER_SCAN: Duration = Duration::from_secs(3 * 60);
/// Kirjastoon tulon ilmoitus (Media ja Matrix) odottaa Jellyfinin kohdetta eli Katso-linkkiä enintään
/// näin kauan. Ilmoitus ei saa luvata "nyt katsottavissa", kun Media ei vielä näytä kohdetta.
pub const ITEM_WAIT_SQL: &str = "6 hours";
/// Viimeisin skannaus kirjastotyypeittäin (`movies`, `tvshows`).
static LAST_SCAN: std::sync::Mutex<Vec<(&'static str, Instant)>> = std::sync::Mutex::new(Vec::new());
/// Herättää taustakierroksen skannauksen jälkeen.
static RECHECK: LazyLock<Notify> = LazyLock::new(Notify::new);
pub const STATUSES: [&str; 4] = ["odottaa", "hyvaksytty", "hylatty", "kirjastossa"];

fn rfc3339(t: OffsetDateTime) -> Option<String> {
    t.format(&time::format_description::well_known::Rfc3339).ok()
}

fn poster_url(file: Option<&str>, size: &str) -> Option<String> {
    file.filter(|f| seerr::valid_image_file(f)).map(|f| format!("/api/toiveet/kuva/{size}/{f}"))
}

fn seerr_of(state: &AppState) -> AppResult<std::sync::Arc<seerr::Seerr>> {
    state.seerr.get().ok_or(AppError::NotFound)
}

#[derive(Deserialize)]
pub struct SearchQuery {
    q: String,
}

pub async fn search(State(state): State<AppState>, v: Viewer, Query(SearchQuery { q }): Query<SearchQuery>) -> AppResult<Json<Value>> {
    let s = seerr_of(&state)?;
    let q = q.trim();
    let n = q.chars().count();
    if !(QUERY_MIN..=QUERY_MAX).contains(&n) || q.chars().any(char::is_control) {
        return Err(AppError::BadRequest("hakusana 2–100 merkkiä".into()));
    }
    let mut results = s.search(q).await?;
    // Lapsiprofiili ei näe, mitä kirjastossa on hänen ikärajojensa ulkopuolella.
    if v.profile.kind == "child" {
        results.retain(|r| r["status"] != "available");
        for r in &mut results {
            r["itemId"] = Value::Null;
        }
    }
    Ok(Json(json!({ "results": results })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields, rename = "ToiveetWishBody"))]
pub struct WishBody {
    #[serde(rename = "type")]
    kind: String,
    tmdb_id: u32,
    /// Vanha kenttä (beta.18): nimi luetaan nyt Seerristä, jotta lista ei näytä asiakkaan antamaa nimeä.
    #[allow(dead_code)]
    title: Option<String>,
}

pub async fn create(State(state): State<AppState>, v: Viewer, Json(b): Json<WishBody>) -> AppResult<Json<Value>> {
    let s = seerr_of(&state)?;
    let kind = Kind::parse(&b.kind).ok_or_else(|| AppError::BadRequest("tyyppi: movie tai series".into()))?;
    if b.tmdb_id == 0 || b.tmdb_id > i32::MAX as u32 {
        return Err(AppError::BadRequest("tmdbId puuttuu".into()));
    }
    let account = &v.auth.account;
    let recent: i64 = sqlx::query_scalar(
        "select count(*) from audit_log where account_id = $1 and event = 'toive' and at > now() - interval '1 hour'",
    )
    .bind(account.id)
    .fetch_one(&state.db)
    .await?;
    if recent >= PER_HOUR {
        return Err(AppError::TooMany("liian monta toivetta tunnin sisällä"));
    }
    // Sama profiili on jo toivonut tämän: ei uutta riviä eikä uutta pyyntöä.
    let open: Option<String> = sqlx::query_scalar(
        "select status from toive where profile_id = $1 and kind = $2 and tmdb_id = $3 and status in ('odottaa', 'hyvaksytty') limit 1",
    )
    .bind(v.profile.id)
    .bind(kind.api())
    .bind(b.tmdb_id as i32)
    .fetch_optional(&state.db)
    .await?;
    if open.is_some() {
        return Ok(Json(json!({ "status": "exists" })));
    }
    let det = s.details(kind, b.tmdb_id).await?;
    if det.title.is_empty() {
        return Err(AppError::NotFound);
    }

    // Pääprofiili toivoo omalla Seerr-käyttäjällään: ylläpitäjä asetetulla käyttäjällä (hyväksytään
    // heti, päätös 31.10.2026), muut sähköpostin mukaan. Muut profiilit (myös ylläpitäjän lasten
    // profiilit) ja tunnistamaton tili toivekäyttäjällä, jolloin toive odottaa hyväksyntää.
    let own = if !v.profile.is_owner() {
        None
    } else if let (true, Some(id)) = (v.auth.is_admin(), s.admin_user) {
        Some(id)
    } else {
        match account.email.as_deref() {
            Some(e) => s.user_by_email(e).await,
            None => None,
        }
    };
    let user = own.unwrap_or(s.wish_user);
    let sent = s.request(kind, b.tmdb_id, user).await?;
    let mut status = if sent.outcome == "approved" { "hyvaksytty" } else { "odottaa" };
    if sent.outcome == "exists" {
        // Sama media oli jo toivottu: tila Seerrin mediatiedoista (hyväksytty, hylätty tai kirjastossa).
        if let Some(n) = seerr::next_status(status, kind, det.media_status, seerr::combined_request(&det.requests)) {
            status = n;
        }
    }
    let id: Uuid = sqlx::query_scalar(
        r#"insert into toive (account_id, profile_id, profile_name, kind, tmdb_id, title, year, poster,
                              seerr_request, seerr_user, status, decided_at, available_at)
           values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11,
                   case when $11 in ('hyvaksytty', 'hylatty') then now() end,
                   case when $11 = 'kirjastossa' then now() end)
           returning id"#,
    )
    .bind(account.id)
    .bind(v.profile.id)
    .bind(&v.profile.name)
    .bind(kind.api())
    .bind(b.tmdb_id as i32)
    .bind(&det.title)
    .bind(det.year.map(|y| y as i32))
    .bind(det.poster.as_deref())
    .bind(sent.request_id.map(|n| n as i32))
    .bind(user as i32)
    .bind(status)
    .fetch_one(&state.db)
    .await?;
    db::audit(
        &state.db,
        Some(account.id),
        Some(v.profile.id),
        "toive",
        json!({ "id": id, "type": kind.api(), "tmdbId": b.tmdb_id, "title": det.title, "omaKayttaja": own.is_some(),
                "tulos": sent.outcome, "pyynto": sent.request_id }),
    )
    .await;
    tracing::info!(tapahtuma = "toive", tyyppi = kind.api(), tmdb = b.tmdb_id, tulos = sent.outcome, tila = status, "toive lähetetty Seerriin");
    Ok(Json(json!({ "status": sent.outcome, "id": id, "state": status })))
}

pub async fn poster(State(state): State<AppState>, headers: HeaderMap, Path((size, file)): Path<(String, String)>) -> Response {
    if !crate::images::session_valid(&state, &headers).await {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(s) = state.seerr.get() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !matches!(size.as_str(), "w185" | "w342") || !seerr::valid_image_file(&file) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let r = match state.ext_http.get(s.image_url(&size, &file)).send().await {
        Ok(r) if r.status().is_success() => r,
        Ok(r) if r.status() == StatusCode::NOT_FOUND => return StatusCode::NOT_FOUND.into_response(),
        Ok(r) => {
            tracing::debug!(tila = %r.status(), "TMDb-juliste ei latautunut");
            return StatusCode::BAD_GATEWAY.into_response();
        }
        Err(e) => {
            tracing::debug!(virhe = %e.without_url(), "TMDb-juliste ei latautunut");
            return StatusCode::BAD_GATEWAY.into_response();
        }
    };
    let ctype = r.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let ctype = match ctype.split(';').next().unwrap_or("").trim() {
        t @ ("image/jpeg" | "image/png" | "image/webp") => t.to_string(),
        _ => return StatusCode::BAD_GATEWAY.into_response(),
    };
    if r.content_length().is_some_and(|n| n as usize > IMAGE_MAX) {
        return StatusCode::BAD_GATEWAY.into_response();
    }
    let bytes = match r.bytes().await {
        Ok(b) if b.len() <= IMAGE_MAX => b,
        _ => return StatusCode::BAD_GATEWAY.into_response(),
    };
    let mut res = Response::new(Body::from(bytes));
    let h = res.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&ctype) {
        h.insert(header::CONTENT_TYPE, v);
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=604800"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    res
}

/// Traileri: Jellyfinin `RemoteTrailers` ensin, muuten Seerrin TMDb-tiedot. Kohde haetaan
/// profiilin omalla tunnuksella, joten ikärajat ja kirjastot pätevät.
pub async fn trailer(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    if v.profile.kind == "child" {
        return Ok(Json(json!({ "trailer": null })));
    }
    let q = vec![uid(&v), ("fields", "ProviderIds,RemoteTrailers".to_string())];
    let d = call(&state, &v, Method::GET, &format!("/Items/{id}"), &q, None).await?;
    let kind = match d.get("Type").and_then(Value::as_str) {
        Some("Movie") => Kind::Movie,
        Some("Series") => Kind::Series,
        _ => return Ok(Json(json!({ "trailer": null }))),
    };
    if let Some(t) = seerr::from_jellyfin(&d) {
        return Ok(Json(json!({ "trailer": t, "source": "jellyfin" })));
    }
    let tmdb = d
        .get("ProviderIds")
        .and_then(|p| p.get("Tmdb"))
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|n| *n > 0);
    let t = match (state.seerr.get(), tmdb) {
        (Some(s), Some(n)) => s.trailer(kind, n).await,
        _ => None,
    };
    Ok(Json(json!({ "trailer": t, "source": t.as_ref().map(|_| "seerr") })))
}

// ------------------------------------------------------------------ omat toiveet ja ilmoitukset

fn wish_json(r: &sqlx::postgres::PgRow) -> AppResult<Value> {
    let id: Uuid = r.try_get("id")?;
    let kind: String = r.try_get("kind")?;
    let tmdb: i32 = r.try_get("tmdb_id")?;
    let title: String = r.try_get("title")?;
    let year: Option<i32> = r.try_get("year")?;
    let poster: Option<String> = r.try_get("poster")?;
    let status: String = r.try_get("status")?;
    let reason: Option<String> = r.try_get("reason")?;
    let item_id: Option<String> = r.try_get("item_id")?;
    let created: OffsetDateTime = r.try_get("created_at")?;
    let decided: Option<OffsetDateTime> = r.try_get("decided_at")?;
    let available: Option<OffsetDateTime> = r.try_get("available_at")?;
    Ok(json!({
        "id": id,
        "type": kind,
        "tmdbId": tmdb,
        "title": title,
        "year": year,
        "poster": poster_url(poster.as_deref(), "w185"),
        "status": status,
        "reason": reason,
        "itemId": item_id,
        "createdAt": rfc3339(created),
        "decidedAt": decided.and_then(rfc3339),
        "availableAt": available.and_then(rfc3339),
    }))
}

const WISH_COLUMNS: &str =
    "t.id, t.kind, t.tmdb_id, t.title, t.year, t.poster, t.status, t.reason, t.item_id, t.created_at, t.decided_at, t.available_at";

/// Profiilin omat toiveet uusin ensin (hakusivun Omat toiveet).
pub async fn own(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    let rows = sqlx::query(&format!(
        "select {WISH_COLUMNS} from toive t where t.profile_id = $1 order by t.created_at desc limit $2"
    ))
    .bind(v.profile.id)
    .bind(OWN_LIMIT)
    .fetch_all(&state.db)
    .await?;
    let wishes = rows.iter().map(wish_json).collect::<AppResult<Vec<_>>>()?;
    Ok(Json(json!({ "wishes": wishes })))
}

/// Kuittaamattomat ilmoitukset: hylätyt (syineen) ja kirjastoon tulleet, enintään 60 vrk.
/// beta.22.1: kirjastoon tullut näytetään, kun Jellyfin on löytänyt kohteen (Katso-linkki), tai
/// `ITEM_WAIT_SQL` jälkeen ilman linkkiä.
pub async fn notices(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    let rows = sqlx::query(&format!(
        r#"select {WISH_COLUMNS} from toive t
            where t.profile_id = $1 and t.notice_seen_at is null
              and ((t.status = 'hylatty' and t.decided_at > now() - make_interval(days => $2::int))
                or (t.status = 'kirjastossa' and t.available_at > now() - make_interval(days => $2::int)
                    and (t.item_id is not null or t.available_at <= now() - interval '{ITEM_WAIT_SQL}')))
            order by coalesce(t.available_at, t.decided_at) desc
            limit 10"#
    ))
    .bind(v.profile.id)
    .bind(NOTICE_DAYS as i32)
    .fetch_all(&state.db)
    .await?;
    let mut notices = rows.iter().map(wish_json).collect::<AppResult<Vec<_>>>()?;
    // 1.8: kappaletoiveiden ilmoitukset samaan listaan (uusin ensin, enintään 10).
    notices.extend(crate::radio::notices(&state, v.profile.id, NOTICE_DAYS as i32).await?);
    let at = |w: &Value| w["availableAt"].as_str().or(w["decidedAt"].as_str()).or(w["createdAt"].as_str()).unwrap_or("").to_string();
    notices.sort_by_key(|w| std::cmp::Reverse(at(w)));
    notices.truncate(10);
    Ok(Json(json!({ "notices": notices })))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct AckBody {
    ids: Vec<Uuid>,
}

pub async fn ack(State(state): State<AppState>, v: Viewer, Json(b): Json<AckBody>) -> AppResult<Json<Value>> {
    if b.ids.is_empty() || b.ids.len() > 50 {
        return Err(AppError::BadRequest("ids: 1–50".into()));
    }
    let n = sqlx::query("update toive set notice_seen_at = now() where profile_id = $1 and id = any($2) and notice_seen_at is null")
        .bind(v.profile.id)
        .bind(&b.ids)
        .execute(&state.db)
        .await?
        .rows_affected();
    let n = n + crate::radio::ack(&state, v.profile.id, &b.ids).await?;
    Ok(Json(json!({ "acknowledged": n })))
}

// ------------------------------------------------------------------ ylläpito

/// Toiveiden käsittely vaatii ylläpitäjätilin **pääprofiilin** (PIN-koodin takana). Muuten tilin
/// lapsiprofiili voisi hyväksyä omat toiveensa. beta.20: sama vikailmoitusten ylläpidossa.
pub(crate) fn require_owner(auth: &Auth) -> AppResult<()> {
    if auth.profile.as_ref().is_some_and(|p| p.is_owner()) {
        Ok(())
    } else {
        Err(AppError::Forbidden("ylläpito vaatii pääprofiilin"))
    }
}

#[derive(Deserialize)]
pub struct AdminQuery {
    tila: Option<String>,
}

pub async fn admin_list(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Query(q): Query<AdminQuery>) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let filter = q.tila.as_deref().unwrap_or("odottaa");
    if filter != "kaikki" && !STATUSES.contains(&filter) {
        return Err(AppError::BadRequest("tila: odottaa, hyvaksytty, hylatty, kirjastossa tai kaikki".into()));
    }
    // Seerrissä tehdyt päätökset ja kirjastoon tulleet näkyviin ennen listaa (enintään 6 s).
    if state.seerr.is_some() && tokio::time::timeout(SYNC_ON_LIST, sync(&state)).await.is_err() {
        tracing::warn!("toiveiden synkronointi Seerristä ei valmistunut ennen listaa");
    }
    if state.matrix.is_some() {
        // beta.21: synkronoinnin löytämät hylkäykset ja kirjastoon tulot Matrixiin (ei odoteta).
        let st = state.clone();
        tokio::spawn(async move { crate::matrix::deliver(&st).await });
    }
    let rows = sqlx::query(&format!(
        r#"select {WISH_COLUMNS}, t.profile_name, t.seerr_user, a.display_name as account_name,
                  d.display_name as decided_by_name
             from toive t
             join account a on a.id = t.account_id
             left join account d on d.id = t.decided_by
            where $1 = 'kaikki' or t.status = $1
            order by t.created_at desc
            limit $2"#
    ))
    .bind(filter)
    .bind(ADMIN_LIMIT)
    .fetch_all(&state.db)
    .await?;
    let mut wishes = Vec::with_capacity(rows.len());
    for r in &rows {
        let mut w = wish_json(r)?;
        let profile_name: String = r.try_get("profile_name")?;
        let account_name: String = r.try_get("account_name")?;
        let decided_by: Option<String> = r.try_get("decided_by_name")?;
        let seerr_user: i32 = r.try_get("seerr_user")?;
        let kind = Kind::parse(w["type"].as_str().unwrap_or("")).unwrap_or(Kind::Movie);
        let tmdb = w["tmdbId"].as_u64().unwrap_or(0) as u32;
        w["profileName"] = json!(profile_name);
        w["accountName"] = json!(account_name);
        w["decidedBy"] = json!(decided_by);
        w["seerrUser"] = json!(seerr_user);
        w["seerrUrl"] = json!(state.seerr.get().and_then(|s| s.link(kind, tmdb)));
        wishes.push(w);
    }
    let counts: Vec<(String, i64)> = sqlx::query_as("select status, count(*) from toive group by status")
        .fetch_all(&state.db)
        .await?;
    let counts: HashMap<String, i64> = counts.into_iter().collect();
    Ok(Json(json!({ "wishes": wishes, "counts": counts, "enabled": state.seerr.is_some() })))
}

pub async fn admin_approve(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    decide(&state, &auth, id, true, None).await
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields, rename = "ToiveetDeclineBody"))]
pub struct DeclineBody {
    reason: Option<String>,
}

pub async fn admin_decline(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Path(id): Path<Uuid>,
    Json(b): Json<DeclineBody>,
) -> AppResult<Json<Value>> {
    let reason = clean_reason(b.reason.as_deref())?;
    decide(&state, &auth, id, false, reason).await
}

/// Hylkäyksen syy: rivinvaihdot säilyvät, muut ohjausmerkit pois, enintään 500 merkkiä. Tyhjä = ei syytä.
pub fn clean_reason(raw: Option<&str>) -> AppResult<Option<String>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let s: String = raw
        .replace("\r\n", "\n")
        .chars()
        .map(|c| if c == '\n' { c } else if c.is_control() { ' ' } else { c })
        .collect();
    let s = s.trim();
    if s.chars().count() > REASON_MAX {
        return Err(AppError::BadRequest("syy enintään 500 merkkiä".into()));
    }
    Ok((!s.is_empty()).then(|| s.to_string()))
}

/// Hyväksyy tai hylkää toiveen Seerrissä ja Mediassa. Sama elokuva tai sarja voi olla useamman
/// profiilin toive: päätös koskee niitä kaikkia, koska Seerrissä pyyntö on yhteinen.
async fn decide(state: &AppState, auth: &Auth, id: Uuid, approve: bool, reason: Option<String>) -> AppResult<Json<Value>> {
    require_owner(auth)?;
    let s = seerr_of(state)?;
    let row = sqlx::query("select kind, tmdb_id, status from toive where id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    let kind_s: String = row.try_get("kind")?;
    let tmdb: i32 = row.try_get("tmdb_id")?;
    let status: String = row.try_get("status")?;
    if status != "odottaa" {
        return Err(AppError::Conflict("toive on jo käsitelty"));
    }
    let kind = Kind::parse(&kind_s).ok_or(AppError::NotFound)?;
    let mut ids: Vec<i32> = sqlx::query_scalar(
        "select distinct seerr_request from toive where kind = $1 and tmdb_id = $2 and status = 'odottaa' and seerr_request is not null",
    )
    .bind(kind.api())
    .bind(tmdb)
    .fetch_all(&state.db)
    .await?;
    if ids.is_empty() {
        // Toive oli jonkun toisen pyynnön kopio: päätetään Seerrin odottavista pyynnöistä.
        let det = s.details(kind, tmdb as u32).await?;
        ids = det.requests.iter().filter(|(_, st)| *st == 1).map(|(n, _)| *n as i32).collect();
    }
    for rid in &ids {
        s.decide(*rid as u32, approve).await?;
    }
    let new = if approve { "hyvaksytty" } else { "hylatty" };
    let n = sqlx::query(
        r#"update toive set status = $1, reason = $2, decided_at = now(), decided_by = $3
            where kind = $4 and tmdb_id = $5 and status = 'odottaa'"#,
    )
    .bind(new)
    .bind(reason.as_deref())
    .bind(auth.account.id)
    .bind(kind.api())
    .bind(tmdb)
    .execute(&state.db)
    .await?
    .rows_affected();
    db::audit(
        &state.db,
        Some(auth.account.id),
        None,
        if approve { "toive_hyvaksytty" } else { "toive_hylatty" },
        json!({ "id": id, "type": kind.api(), "tmdbId": tmdb, "pyynnot": ids, "toiveita": n, "syy": reason }),
    )
    .await;
    tracing::info!(tapahtuma = "toive_paatos", tila = new, tmdb = tmdb, pyyntoja = ids.len(), toiveita = n, "toive käsitelty");
    if !approve && state.matrix.is_some() {
        // Hylkäyksestä viesti heti, ei vasta seuraavalla kierroksella.
        let st = state.clone();
        tokio::spawn(async move { crate::matrix::deliver(&st).await });
    }
    Ok(Json(json!({ "status": new, "updated": n })))
}

// ------------------------------------------------------------------ synkronointi Seerristä

/// Taustatehtävä: avointen toiveiden tila Seerristä 10 minuutin välein.
pub async fn run(state: AppState) {
    if state.seerr.is_none() {
        return;
    }
    // Kehitystilassa testi voi lyhentää odotukset (DEPLEX_WISH_FIRST_SYNC_S, DEPLEX_WISH_RECHECK_S).
    let dev = |name: &str, default: Duration| {
        if state.cfg.dev_mode {
            crate::config::env(name).and_then(|v| v.parse().ok()).map(Duration::from_secs).unwrap_or(default)
        } else {
            default
        }
    };
    let first = dev("DEPLEX_WISH_FIRST_SYNC_S", Duration::from_secs(60));
    let recheck = dev("DEPLEX_WISH_RECHECK_S", RECHECK_AFTER_SCAN);
    tokio::time::sleep(first).await;
    loop {
        let n = sync(&state).await;
        if n > 0 {
            tracing::info!(muuttui = n, "toiveiden tila päivitetty Seerristä");
        }
        // beta.21: hylkäykset ja kirjastoon tulot Matrixiin (uudet ja edellisellä kierroksella epäonnistuneet).
        crate::matrix::deliver(&state).await;
        // beta.22.1: skannauksen jälkeen (tällä tai ylläpitolistan kierroksella) uusi kierros pian.
        tokio::select! {
            _ = tokio::time::sleep(SYNC_EVERY) => {}
            _ = RECHECK.notified() => tokio::time::sleep(recheck).await,
        }
    }
}

/// beta.22.1: kirjaston skannaus, kun kirjastoon tullutta toivetta ei vielä löydy Jellyfinistä.
/// Enintään kerran `SCAN_GAP`-aikana kirjastotyyppiä kohden.
async fn scan_for(state: &AppState, kind: Kind) {
    let collection = match kind {
        Kind::Movie => "movies",
        Kind::Series => "tvshows",
    };
    {
        let mut last = LAST_SCAN.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if last.iter().any(|(c, at)| *c == collection && now.duration_since(*at) < SCAN_GAP) {
            return;
        }
        last.retain(|(c, _)| *c != collection);
        last.push((collection, now));
    }
    match state.jf.scan_new(collection).await {
        Ok(names) if !names.is_empty() => {
            tracing::info!(kirjasto = %names.join(", "), "toive kirjastossa mutta ei vielä Jellyfinissä: kirjaston skannaus käynnistetty");
            RECHECK.notify_one();
        }
        Ok(_) => tracing::debug!(tyyppi = collection, "kirjaston skannaus jo käynnissä tai kirjastoa ei ole"),
        Err(e) => tracing::warn!(virhe = %e, "kirjaston skannaus ei käynnistynyt"),
    }
}

/// Lukee avointen toiveiden tilan Seerristä ja hakee kirjastoon tulleille Jellyfinin kohteen.
/// Palauttaa muuttuneiden rivien määrän. Virheet kirjataan lokiin; seuraava kierros yrittää uudelleen.
pub async fn sync(state: &AppState) -> u64 {
    let Some(s) = state.seerr.get() else {
        return 0;
    };
    let rows = match sqlx::query(&format!(
        r#"select id, kind, tmdb_id, title, status, seerr_request, item_id,
                  coalesce(available_at > now() - interval '{SCAN_WINDOW_SQL}', false) as scan_window
             from toive
            where status in ('odottaa', 'hyvaksytty')
               or (status = 'kirjastossa' and item_id is null and available_at > now() - interval '7 days')
            order by created_at
            limit 500"#
    ))
    .fetch_all(&state.db)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "toiveiden synkronointi: kanta");
            return 0;
        }
    };
    let mut details: HashMap<(Kind, u32), Option<seerr::Details>> = HashMap::new();
    let mut library: Option<Vec<Value>> = None;
    let mut changed = 0u64;
    let mut scan: Vec<Kind> = Vec::new();
    for r in &rows {
        let (Ok(id), Ok(kind_s), Ok(tmdb), Ok(title), Ok(status), Ok(req), Ok(item)) = (
            r.try_get::<Uuid, _>("id"),
            r.try_get::<String, _>("kind"),
            r.try_get::<i32, _>("tmdb_id"),
            r.try_get::<String, _>("title"),
            r.try_get::<String, _>("status"),
            r.try_get::<Option<i32>, _>("seerr_request"),
            r.try_get::<Option<String>, _>("item_id"),
        ) else {
            continue;
        };
        let Some(kind) = Kind::parse(&kind_s) else { continue };
        let tmdb = tmdb as u32;
        let mut next: Option<&'static str> = None;
        if status != "kirjastossa" {
            let state_of = match req {
                Some(rid) => match s.request_state(rid as u32).await {
                    Ok(Some((rq, media))) => Some((media, Some(rq))),
                    Ok(None) => None, // pyyntö poistettu Seerristä: luetaan mediatiedoista
                    Err(e) => {
                        tracing::debug!(virhe = %e, "toiveen pyyntöä ei saatu Seerristä");
                        continue;
                    }
                },
                None => None,
            };
            let (media, request) = match state_of {
                Some(x) => x,
                None => {
                    let d = match details.get(&(kind, tmdb)) {
                        Some(d) => d.clone(),
                        None => {
                            let d = s.details(kind, tmdb).await.ok();
                            details.insert((kind, tmdb), d.clone());
                            d
                        }
                    };
                    let Some(d) = d else { continue };
                    (d.media_status, seerr::combined_request(&d.requests))
                }
            };
            next = seerr::next_status(&status, kind, media, request);
            if let Some(n) = next {
                let res = sqlx::query(
                    r#"update toive set status = $2,
                              decided_at = case when $2 in ('hyvaksytty', 'hylatty') then coalesce(decided_at, now()) else decided_at end,
                              reason = case when $2 = 'hylatty' then coalesce(reason, 'Hylätty Seerrissä') else reason end,
                              available_at = case when $2 = 'kirjastossa' then now() else available_at end
                        where id = $1 and status = $3"#,
                )
                .bind(id)
                .bind(n)
                .bind(&status)
                .execute(&state.db)
                .await;
                match res {
                    Ok(x) => changed += x.rows_affected(),
                    Err(e) => tracing::warn!(virhe = %e, "toiveen tilan päivitys"),
                }
            }
        }
        let now_in_library = next == Some("kirjastossa") || status == "kirjastossa";
        if now_in_library && item.is_none() {
            if let Some(found) = find_item(state, kind, tmdb, &title, &mut library).await {
                let _ = sqlx::query("update toive set item_id = $1 where kind = $2 and tmdb_id = $3 and item_id is null and status = 'kirjastossa'")
                    .bind(&found)
                    .bind(kind.api())
                    .bind(tmdb as i32)
                    .execute(&state.db)
                    .await;
            } else if (next == Some("kirjastossa") || r.try_get::<bool, _>("scan_window").unwrap_or(false)) && !scan.contains(&kind) {
                scan.push(kind);
            }
        }
    }
    for kind in scan {
        scan_for(state, kind).await;
    }
    changed
}

/// Jellyfinin kohde TMDb-tunnisteella: ensin nimellä haku, sitten koko kirjasto (kerran kierroksessa).
async fn find_item(state: &AppState, kind: Kind, tmdb: u32, title: &str, library: &mut Option<Vec<Value>>) -> Option<String> {
    let jf_type = match kind {
        Kind::Movie => "Movie",
        Kind::Series => "Series",
    };
    let want = tmdb.to_string();
    let pick = |items: &[Value]| {
        items.iter().find_map(|i| {
            let ok = i.get("Type").and_then(Value::as_str) == Some(jf_type)
                && i.get("ProviderIds").and_then(|p| p.get("Tmdb")).and_then(Value::as_str).map(str::trim) == Some(want.as_str());
            ok.then(|| i.get("Id").and_then(Value::as_str).map(str::to_string)).flatten()
        })
    };
    let base = vec![
        ("includeItemTypes", jf_type.to_string()),
        ("recursive", "true".to_string()),
        ("fields", "ProviderIds".to_string()),
        ("enableImages", "false".to_string()),
        ("enableUserData", "false".to_string()),
    ];
    let mut q = base.clone();
    q.push(("searchTerm", title.chars().take(100).collect()));
    q.push(("limit", "30".to_string()));
    if let Ok(r) = state.jf.admin(Method::GET, "/Items", &q, None).await {
        if let Some(found) = pick(r.get("Items").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])) {
            return Some(found);
        }
    }
    if library.is_none() {
        let mut all = Vec::new();
        for t in ["Movie", "Series"] {
            let mut q = base.clone();
            q[0] = ("includeItemTypes", t.to_string());
            if let Ok(r) = state.jf.admin(Method::GET, "/Items", &q, None).await {
                all.extend(r.get("Items").and_then(Value::as_array).cloned().unwrap_or_default());
            }
        }
        *library = Some(all);
    }
    library.as_deref().and_then(pick)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hylkayksen_syy() {
        assert_eq!(clean_reason(None).unwrap(), None);
        assert_eq!(clean_reason(Some("   ")).unwrap(), None);
        assert_eq!(clean_reason(Some(" Ei sovi ikärajaan.\r\nKysy isältä \u{0007}")).unwrap().as_deref(), Some("Ei sovi ikärajaan.\nKysy isältä"));
        assert!(clean_reason(Some(&"x".repeat(501))).is_err());
        assert!(clean_reason(Some(&"ä".repeat(500))).is_ok());
    }

    #[test]
    fn julisteen_osoite() {
        assert_eq!(poster_url(Some("abc.jpg"), "w185").as_deref(), Some("/api/toiveet/kuva/w185/abc.jpg"));
        assert_eq!(poster_url(Some("../x.jpg"), "w185"), None);
        assert_eq!(poster_url(None, "w185"), None);
    }
}
