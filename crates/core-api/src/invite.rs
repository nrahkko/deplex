//! Perheenjäsenet paikallisilla tileillä (Deplex J3): ylläpitäjä luo kutsulinkin, kutsuttu avaa sen,
//! asettaa salasanan ja saa tilin + pääprofiilin. OIDC-asennuksessa perhe tulee ryhmien kautta kuten
//! ennen; kutsut ovat lisäpolku, eivät korvaa sitä. Ylläpitäjä näkee myös tilit ja voi poistaa tilin
//! (profiilit, istunnot ja laitteet poistuvat mukana — `on delete cascade`).

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::{
    auth::session::{AdminAuth, SESSION_COOKIE, set_cookie},
    crypto, db,
    error::{AppError, AppResult},
    state::AppState,
};

const INVITE_DAYS: i64 = 7;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct NewInvite {
    name: String,
    email: Option<String>,
    #[serde(default)]
    admin: bool,
}

/// `POST /api/admin/invites`: luo kutsun; linkki palautetaan vain tässä vastauksessa (tiiviste kantaan).
pub async fn create(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Json(b): Json<NewInvite>) -> AppResult<Response> {
    if !auth.auth_is_fresh() {
        return Err(AppError::ReauthRequired);
    }
    let name: String = b.name.trim().chars().take(40).collect();
    if name.is_empty() {
        return Err(AppError::BadRequest("nimi puuttuu".into()));
    }
    let email = match b.email.as_deref().map(str::trim).filter(|e| !e.is_empty()) {
        Some(e) => Some(crate::local::validate_email(e).map_err(|m| AppError::BadRequest(m.to_string()))?),
        None => None,
    };
    let roles: Vec<String> = if b.admin { vec!["admin".into(), "user".into()] } else { vec!["user".into()] };
    let token = crypto::random_token(32);
    let invite = db::create_invite(&state.db, &crypto::sha256(token.as_bytes()), &name, email.as_deref(), &roles, auth.account.id, OffsetDateTime::now_utc() + Duration::days(INVITE_DAYS)).await?;
    db::audit(&state.db, Some(auth.account.id), None, "invite_created", json!({ "invite": invite.id, "name": name })).await;
    let url = format!("{}/kutsu/{token}", state.link_origin());
    Ok(Json(json!({ "invite": invite, "url": url })).into_response())
}

/// `GET /api/admin/invites`: kutsut ja tilit (perhenäkymä).
pub async fn list(State(state): State<AppState>, AdminAuth(_auth): AdminAuth) -> AppResult<Response> {
    let invites = db::list_invites(&state.db).await?;
    let accounts = db::list_accounts(&state.db).await?;
    Ok(Json(json!({ "invites": invites, "accounts": accounts, "oidc": state.oidc.is_some() })).into_response())
}

/// `DELETE /api/admin/invites/{id}`: peruu käyttämättömän kutsun.
pub async fn delete(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Path(id): Path<Uuid>) -> AppResult<Response> {
    if !db::delete_invite(&state.db, id).await? {
        return Err(AppError::NotFound);
    }
    db::audit(&state.db, Some(auth.account.id), None, "invite_deleted", json!({ "invite": id })).await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `DELETE /api/admin/accounts/{id}`: poistaa tilin (ei omaa). Istunnot ja laitteet päättyvät.
pub async fn delete_account(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Path(id): Path<Uuid>) -> AppResult<Response> {
    if !auth.auth_is_fresh() {
        return Err(AppError::ReauthRequired);
    }
    if id == auth.account.id {
        return Err(AppError::Conflict("own_account"));
    }
    let ended = db::delete_sessions_by_account(&state.db, id).await?;
    for s in ended {
        state.cache.invalidate(s.id);
        crate::auth::session::revoke_jf_token(&state, s.id, s.jf_token, s.jf_device_id);
    }
    if !db::delete_account(&state.db, id).await? {
        return Err(AppError::NotFound);
    }
    db::audit(&state.db, Some(auth.account.id), None, "account_deleted", json!({ "account": id })).await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

fn lookup_ok(i: &db::Invite) -> bool {
    i.used_at.is_none() && i.expires_at > OffsetDateTime::now_utc()
}

/// `GET /api/invite/{token}` (ei kirjautumista): kutsun tiedot sivulle.
pub async fn lookup(State(state): State<AppState>, Path(token): Path<String>) -> AppResult<Response> {
    let Some(i) = db::invite_by_token(&state.db, &crypto::sha256(token.as_bytes())).await? else {
        return Err(AppError::NotFound);
    };
    Ok(Json(json!({ "valid": lookup_ok(&i), "name": i.name, "email": i.email, "appName": state.cfg.app_name, "httpWarning": !state.cookie_secure() })).into_response())
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct AcceptBody {
    username: String,
    email: Option<String>,
    password: String,
}

/// `POST /api/invite/{token}/accept`: luo tilin ja pääprofiilin, kirjaa sisään.
pub async fn accept(State(state): State<AppState>, headers: HeaderMap, Path(token): Path<String>, Json(b): Json<AcceptBody>) -> AppResult<Response> {
    if !state.login_guard_allow(&headers) {
        return Ok((StatusCode::TOO_MANY_REQUESTS, Json(json!({ "error": "rate_limited" }))).into_response());
    }
    let Some(i) = db::invite_by_token(&state.db, &crypto::sha256(token.as_bytes())).await? else {
        return Err(AppError::NotFound);
    };
    if !lookup_ok(&i) {
        return Err(AppError::Conflict("invite_used_or_expired"));
    }
    let username = crate::local::validate_username(&b.username).map_err(|m| AppError::BadRequest(m.to_string()))?;
    let email = match i.email.clone().or(b.email).as_deref().map(str::trim).filter(|e| !e.is_empty()) {
        Some(e) => Some(crate::local::validate_email(e).map_err(|m| AppError::BadRequest(m.to_string()))?),
        None => None,
    };
    crate::local::validate_password(&b.password).map_err(|m| AppError::BadRequest(m.to_string()))?;
    if db::local_login_by_identifier(&state.db, &username).await?.is_some() {
        return Err(AppError::Conflict("username_in_use"));
    }
    if let Some(e) = &email {
        if db::local_login_by_identifier(&state.db, e).await?.is_some() {
            return Err(AppError::Conflict("email_in_use"));
        }
    }
    let hash = crate::local::hash_password(&b.password).map_err(|e| AppError::BadRequest(e.to_string()))?;
    if !db::claim_invite(&state.db, i.id).await? {
        return Err(AppError::Conflict("invite_used_or_expired"));
    }
    let account = match db::create_local_account(&state.db, &i.name, &username, email.as_deref(), &hash, &i.roles).await {
        Ok(a) => a,
        Err(e) => {
            let _ = db::release_invite(&state.db, i.id).await;
            return Err(e.into());
        }
    };
    db::ensure_owner_profile(&state.db, account.id, &i.name).await?;
    db::mark_invite_used(&state.db, i.id, account.id).await?;
    db::audit(&state.db, Some(account.id), None, "invite_accepted", json!({ "invite": i.id })).await;
    let (tok, ttl) = crate::auth::start_browser_session(&state, &headers, &account, OffsetDateTime::now_utc(), false, None).await?;
    let mut resp = Json(json!({ "ok": true })).into_response();
    resp.headers_mut().append(header::SET_COOKIE, set_cookie(SESSION_COOKIE, &tok, ttl.whole_seconds(), state.cookie_secure()));
    Ok(resp)
}
