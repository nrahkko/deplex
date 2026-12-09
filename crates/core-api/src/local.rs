//! Paikalliset tilit (Deplex J3, päätös P4 B): sähköposti + salasana (Argon2id) ja valinnainen
//! TOTP-kaksivaiheinen tunnistus (RFC 6238). Toimii rinnakkain OIDC:n kanssa: kirjautuminen tuottaa
//! saman `Account`-tuloksen, ja profiilit, PIN ja istunnot eivät tiedä, kumpi oli käytössä.
//!
//! Suojaukset: Argon2id (OWASP-parametrit), tilikohtainen lukitus väärien yritysten jälkeen
//! (15 min → 30 min → … kuten PIN), pyytäjäkohtainen nopeusrajoitus ilman CrowdSecia,
//! vakioaikainen vertailu, TOTP-salaisuus sinetöitynä palvelimen avaimella.

use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

use argon2::{
    Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version,
    password_hash::{SaltString, rand_core::OsRng},
};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::json;
use sha1::Sha1;
use time::OffsetDateTime;

use crate::{
    auth::session::{Auth, SESSION_COOKIE, set_cookie},
    db,
    error::{AppError, AppResult},
    state::AppState,
};

const TOTP_PURPOSE: &str = "totp-secret";
const MIN_PASSWORD: usize = 10;
const MAX_PASSWORD: usize = 256;
/// Nopeusrajoitus: enintään näin monta kirjautumisyritystä osoitetta kohden minuutissa.
const RATE_PER_MINUTE: u32 = 10;

// ---------------------------------------------------------------- salasana

fn hasher() -> anyhow::Result<Argon2<'static>> {
    let params = Params::new(19 * 1024, 2, 1, None).map_err(|e| anyhow::anyhow!("argon2-parametrit: {e}"))?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
}

pub fn hash_password(password: &str) -> anyhow::Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Ok(hasher()?.hash_password(password.as_bytes(), &salt).map_err(|e| anyhow::anyhow!("salasanan tiiviste: {e}"))?.to_string())
}

pub fn verify_password(password: &str, stored: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(stored) else { return false };
    hasher().map(|h| h.verify_password(password.as_bytes(), &parsed).is_ok()).unwrap_or(false)
}

pub fn validate_password(p: &str) -> Result<(), &'static str> {
    let n = p.chars().count();
    if n < MIN_PASSWORD {
        return Err("salasanassa on oltava vähintään 10 merkkiä");
    }
    if n > MAX_PASSWORD {
        return Err("salasana on liian pitkä");
    }
    Ok(())
}

/// Käyttäjätunnus: 3–32 merkkiä, pieniä kirjaimia, numeroita, `.`, `_`, `-`. Isot kirjaimet pienennetään.
pub fn validate_username(u: &str) -> Result<String, &'static str> {
    let u = u.trim().to_ascii_lowercase();
    let ok = (3..=32).contains(&u.len()) && u.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'_' || b == b'-');
    if ok { Ok(u) } else { Err("käyttäjätunnus: 3–32 merkkiä, kirjaimia a–z, numeroita ja . _ -") }
}

pub fn validate_email(e: &str) -> Result<String, &'static str> {
    let e = e.trim().to_ascii_lowercase();
    let ok = e.len() <= 254 && e.split_once('@').is_some_and(|(u, d)| !u.is_empty() && d.contains('.') && !d.starts_with('.') && !d.ends_with('.'));
    if ok { Ok(e) } else { Err("sähköpostiosoite ei kelpaa") }
}

// ---------------------------------------------------------------- TOTP

const B32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

pub fn base32_encode(data: &[u8]) -> String {
    let mut out = String::new();
    let mut bits = 0u32;
    let mut n = 0u32;
    for &b in data {
        bits = (bits << 8) | b as u32;
        n += 8;
        while n >= 5 {
            out.push(B32[((bits >> (n - 5)) & 31) as usize] as char);
            n -= 5;
        }
    }
    if n > 0 {
        out.push(B32[((bits << (5 - n)) & 31) as usize] as char);
    }
    out
}

/// TOTP-koodi (6 numeroa, 30 s, SHA-1) annetulle aika-askeleelle.
fn totp_at(secret: &[u8], step: u64) -> u32 {
    let mut mac = Hmac::<Sha1>::new_from_slice(secret).expect("HMAC hyväksyy kaikki avainpituudet");
    mac.update(&step.to_be_bytes());
    let h = mac.finalize().into_bytes();
    let o = (h[19] & 0x0f) as usize;
    let code = u32::from_be_bytes([h[o] & 0x7f, h[o + 1], h[o + 2], h[o + 3]]);
    code % 1_000_000
}

/// Hyväksyy nykyisen ja viereiset askeleet (±30 s kellovirhe).
pub fn totp_verify(secret: &[u8], code: &str, now_unix: i64) -> bool {
    let Ok(given) = code.trim().replace(' ', "").parse::<u32>() else { return false };
    if code.trim().replace(' ', "").len() != 6 {
        return false;
    }
    let step = (now_unix.max(0) as u64) / 30;
    [step.wrapping_sub(1), step, step + 1].iter().any(|s| crate::crypto::ct_eq(&totp_at(secret, *s).to_be_bytes(), &given.to_be_bytes()))
}

fn seal_totp(state: &AppState, secret: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(state.keys.seal_at_rest(TOTP_PURPOSE, secret))
}

fn open_totp(state: &AppState, sealed: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    let data = base64::engine::general_purpose::STANDARD.decode(sealed).ok()?;
    state.keys.open_at_rest(TOTP_PURPOSE, &data)
}

// ---------------------------------------------------------------- nopeusrajoitus

#[derive(Default)]
pub struct LoginGuard {
    hits: Mutex<HashMap<Option<IpAddr>, (u32, Instant)>>,
}

impl LoginGuard {
    /// `true` = pyyntö saa jatkaa.
    fn allow(&self, ip: Option<IpAddr>) -> bool {
        let mut m = self.hits.lock().expect("lukko");
        let now = Instant::now();
        m.retain(|_, (_, t)| now.duration_since(*t) < Duration::from_secs(60));
        let e = m.entry(ip).or_insert((0, now));
        e.0 += 1;
        e.0 <= RATE_PER_MINUTE
    }
}

fn client_ip(headers: &HeaderMap) -> Option<IpAddr> {
    crate::modules::real_ip(headers)
}

impl AppState {
    /// Nopeusrajoitus kirjautumista vastaaville pyynnöille (myös kutsun hyväksyntä).
    pub fn login_guard_allow(&self, headers: &HeaderMap) -> bool {
        self.login_guard.allow(client_ip(headers))
    }
}

// ---------------------------------------------------------------- rajapinta

/// `GET /api/auth/methods` (ei kirjautumista): mitä kirjautumistapoja palvelin tarjoaa.
pub async fn methods(State(state): State<AppState>) -> AppResult<Response> {
    let local = db::has_local_accounts(&state.db).await?;
    Ok(Json(json!({
        "appName": state.cfg.app_name,
        "local": local,
        "oidc": state.oidc.is_some(),
        "oidcName": state.oidc.get().map(|o| if o.label.is_empty() { "OIDC".to_string() } else { o.label.clone() }),
        "needsSetup": crate::setup::needs_setup(&state).await,
        "httpWarning": !state.cookie_secure(),
    }))
    .into_response())
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct LoginBody {
    /// Käyttäjätunnus tai sähköposti (`email` hyväksytään vanhana avaimena).
    #[serde(alias = "email")]
    user: String,
    password: String,
    code: Option<String>,
    next: Option<String>,
}

/// Yhteinen tarkistus kirjautumiselle ja uudelleentunnistukselle. Virheet palautetaan samalla
/// viiveellä ja samalla viestillä riippumatta siitä, oliko tiliä olemassa.
async fn check_credentials(state: &AppState, ident: &str, password: &str, code: Option<&str>) -> AppResult<db::LocalLogin> {
    let Some(login) = db::local_login_by_identifier(&state.db, ident).await? else {
        // Sama Argon2-kustannus kuin oikealla tilillä, jotta vastausaika ei paljasta tilin olemassaoloa.
        let _ = verify_password(password, "$argon2id$v=19$m=19456,t=2,p=1$AAAAAAAAAAAAAAAAAAAAAA$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
        return Err(AppError::Forbidden("invalid_credentials"));
    };
    let now = OffsetDateTime::now_utc();
    if let Some(until) = login.login_locked_until.filter(|u| *u > now) {
        return Err(AppError::Locked { until });
    }
    let ok = login.password_hash.as_deref().is_some_and(|h| verify_password(password, h));
    if !ok {
        let fails = login.failed_logins + 1;
        let lock = if fails % 5 == 0 { Some(now + crate::pin::lock_duration(fails / 5 - 1)) } else { None };
        db::record_local_login(&state.db, login.account.id, false, lock).await?;
        return Err(AppError::Forbidden("invalid_credentials"));
    }
    if login.totp_enabled {
        let Some(code) = code.filter(|c| !c.trim().is_empty()) else {
            return Err(AppError::Forbidden("totp_required"));
        };
        let secret = login.totp_secret.as_deref().and_then(|s| open_totp(state, s)).ok_or(AppError::Forbidden("totp_unavailable"))?;
        if !totp_verify(&secret, code, now.unix_timestamp()) {
            // J6: väärä koodi lukitsee tilin samalla porrastuksella kuin väärä salasana; muuten salasanan
            // tietävä voisi kokeilla kuusinumeroisia koodeja rajatta useista osoitteista.
            let fails = login.failed_logins + 1;
            let lock = if fails % 5 == 0 { Some(now + crate::pin::lock_duration(fails / 5 - 1)) } else { None };
            db::record_local_login(&state.db, login.account.id, false, lock).await?;
            return Err(AppError::Forbidden("invalid_code"));
        }
    }
    db::record_local_login(&state.db, login.account.id, true, None).await?;
    Ok(login)
}

fn forbidden_json(code: &'static str) -> Response {
    let status = match code {
        "invalid_credentials" | "invalid_code" => StatusCode::UNAUTHORIZED,
        "totp_required" => StatusCode::UNAUTHORIZED,
        _ => StatusCode::FORBIDDEN,
    };
    (status, [(header::CACHE_CONTROL, "no-store")], Json(json!({ "error": code }))).into_response()
}

/// `POST /api/auth/local/login`: sähköposti + salasana (+ TOTP-koodi). Onnistuessa istuntoeväste.
pub async fn login(State(state): State<AppState>, headers: HeaderMap, Json(b): Json<LoginBody>) -> Response {
    if !state.login_guard.allow(client_ip(&headers)) {
        return (StatusCode::TOO_MANY_REQUESTS, Json(json!({ "error": "rate_limited" }))).into_response();
    }
    let ident = b.user.trim().to_string();
    if ident.is_empty() || ident.len() > 254 {
        return forbidden_json("invalid_credentials");
    }
    let login = match check_credentials(&state, &ident, &b.password, b.code.as_deref()).await {
        Ok(l) => l,
        Err(AppError::Forbidden(code)) => return forbidden_json(code),
        Err(e) => return e.into_response(),
    };
    let result: AppResult<Response> = async {
        db::ensure_owner_profile(&state.db, login.account.id, &login.account.display_name).await?;
        let (token, ttl) = crate::auth::start_browser_session(&state, &headers, &login.account, OffsetDateTime::now_utc(), false, None).await?;
        let next = crate::auth::safe_next(b.next.as_deref());
        let mut resp = Json(json!({ "ok": true, "next": next })).into_response();
        let h = resp.headers_mut();
        h.append(header::SET_COOKIE, set_cookie(SESSION_COOKIE, &token, ttl.whole_seconds(), state.cookie_secure()));
        h.insert(header::CACHE_CONTROL, "no-store".parse().expect("vakio"));
        Ok(resp)
    }
    .await;
    result.unwrap_or_else(|e| e.into_response())
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct ReauthBody {
    password: String,
    code: Option<String>,
}

/// `POST /api/auth/local/reauth`: tuore tunnistus paikalliselle tilille (PIN:n ohitus, laitteen
/// hyväksyntä, ylläpito) — vastaa OIDC:n `prompt=login`-kierrosta.
pub async fn reauth(State(state): State<AppState>, auth: Auth, headers: HeaderMap, Json(b): Json<ReauthBody>) -> Response {
    if auth.account.auth_kind != "local" {
        return forbidden_json("not_local_account");
    }
    if !state.login_guard.allow(client_ip(&headers)) {
        return (StatusCode::TOO_MANY_REQUESTS, Json(json!({ "error": "rate_limited" }))).into_response();
    }
    let ident = match db::local_login_by_id(&state.db, auth.account.id).await {
        Ok(Some(l)) => l.username.or(l.account.email).unwrap_or_default(),
        _ => String::new(),
    };
    match check_credentials(&state, &ident, &b.password, b.code.as_deref()).await {
        Ok(_) => {}
        Err(AppError::Forbidden(code)) => return forbidden_json(code),
        Err(e) => return e.into_response(),
    }
    match db::refresh_session_auth_time(&state.db, auth.session.id).await {
        Ok(()) => {
            state.cache.invalidate(auth.session.id);
            db::audit(&state.db, Some(auth.account.id), None, "reauth", json!({ "session": auth.session.id })).await;
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => AppError::from(e).into_response(),
    }
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct PasswordBody {
    current: String,
    new: String,
}

/// `POST /api/auth/local/password`: salasanan vaihto (vaatii nykyisen).
pub async fn change_password(State(state): State<AppState>, auth: Auth, Json(b): Json<PasswordBody>) -> AppResult<Response> {
    if auth.account.auth_kind != "local" {
        return Err(AppError::Forbidden("not_local_account"));
    }
    let login = db::local_login_by_id(&state.db, auth.account.id).await?.ok_or(AppError::NotFound)?;
    if !login.password_hash.as_deref().is_some_and(|h| verify_password(&b.current, h)) {
        return Err(AppError::Forbidden("invalid_credentials"));
    }
    validate_password(&b.new).map_err(|m| AppError::BadRequest(m.to_string()))?;
    let hash = hash_password(&b.new).map_err(|e| AppError::BadRequest(e.to_string()))?;
    db::set_password_hash(&state.db, auth.account.id, &hash).await?;
    db::audit(&state.db, Some(auth.account.id), None, "password_change", json!({})).await;
    Ok(Json(json!({ "ok": true })).into_response())
}

/// `POST /api/auth/local/totp/setup`: luo uuden salaisuuden (ei vielä käytössä) ja palauttaa sen
/// todennussovellusta varten (`otpauth://`-osoite ja base32-avain käsin syötettäväksi).
pub async fn totp_setup(State(state): State<AppState>, auth: Auth) -> AppResult<Response> {
    if auth.account.auth_kind != "local" {
        return Err(AppError::Forbidden("not_local_account"));
    }
    if !auth.auth_is_fresh() {
        return Err(AppError::ReauthRequired);
    }
    let mut secret = [0u8; 20];
    use rand::RngCore;
    rand::rngs::OsRng.fill_bytes(&mut secret);
    db::set_totp(&state.db, auth.account.id, Some(&seal_totp(&state, &secret)), false).await?;
    let b32 = base32_encode(&secret);
    let issuer = percent_encoding::utf8_percent_encode(&state.cfg.app_name, percent_encoding::NON_ALPHANUMERIC).to_string();
    let who = db::local_login_by_id(&state.db, auth.account.id).await?.and_then(|l| l.username.or(l.account.email)).unwrap_or_else(|| "deplex".into());
    let label = percent_encoding::utf8_percent_encode(&who, percent_encoding::NON_ALPHANUMERIC).to_string();
    let uri = format!("otpauth://totp/{issuer}:{label}?secret={b32}&issuer={issuer}&algorithm=SHA1&digits=6&period=30");
    Ok(Json(json!({ "secret": b32, "uri": uri })).into_response())
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct CodeBody {
    code: String,
}

/// `POST /api/auth/local/totp/confirm`: ottaa TOTP:n käyttöön, kun käyttäjä syöttää ensimmäisen koodin.
pub async fn totp_confirm(State(state): State<AppState>, auth: Auth, Json(b): Json<CodeBody>) -> AppResult<Response> {
    let login = db::local_login_by_id(&state.db, auth.account.id).await?.ok_or(AppError::NotFound)?;
    let secret = login.totp_secret.as_deref().and_then(|s| open_totp(&state, s)).ok_or(AppError::BadRequest("TOTP:tä ei ole alustettu".into()))?;
    if !totp_verify(&secret, &b.code, OffsetDateTime::now_utc().unix_timestamp()) {
        return Err(AppError::Forbidden("invalid_code"));
    }
    db::set_totp(&state.db, auth.account.id, login.totp_secret.as_deref(), true).await?;
    db::audit(&state.db, Some(auth.account.id), None, "totp_enabled", json!({})).await;
    Ok(Json(json!({ "ok": true })).into_response())
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct DisableBody {
    password: String,
}

/// `POST /api/auth/local/totp/disable`: poistaa TOTP:n (vaatii salasanan).
pub async fn totp_disable(State(state): State<AppState>, auth: Auth, Json(b): Json<DisableBody>) -> AppResult<Response> {
    let login = db::local_login_by_id(&state.db, auth.account.id).await?.ok_or(AppError::NotFound)?;
    if !login.password_hash.as_deref().is_some_and(|h| verify_password(&b.password, h)) {
        return Err(AppError::Forbidden("invalid_credentials"));
    }
    db::set_totp(&state.db, auth.account.id, None, false).await?;
    db::audit(&state.db, Some(auth.account.id), None, "totp_disabled", json!({})).await;
    Ok(Json(json!({ "ok": true })).into_response())
}

/// `GET /api/auth/local/status`: oman tilin tila asetuksia varten.
pub async fn status(State(state): State<AppState>, auth: Auth) -> AppResult<Response> {
    if auth.account.auth_kind != "local" {
        return Ok(Json(json!({ "local": false })).into_response());
    }
    let login = db::local_login_by_id(&state.db, auth.account.id).await?.ok_or(AppError::NotFound)?;
    Ok(Json(json!({ "local": true, "username": login.username, "email": login.account.email, "totpEnabled": login.totp_enabled })).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totp_rfc6238_vektori() {
        // RFC 6238 liite B: avain "12345678901234567890", aika 59 s → 287082 (SHA-1, 8 numeroa → 6 viimeistä 287082).
        let secret = b"12345678901234567890";
        assert_eq!(totp_at(secret, 59 / 30), 287082 % 1_000_000);
        assert!(totp_verify(secret, "287082", 59));
        assert!(totp_verify(secret, "287 082", 59 + 30), "viereinen askel käy");
        assert!(!totp_verify(secret, "000000", 59));
        assert!(!totp_verify(secret, "28708", 59));
    }

    #[test]
    fn base32_tunnettu() {
        assert_eq!(base32_encode(b"foobar"), "MZXW6YTBOI");
        assert_eq!(base32_encode(b"f"), "MY");
        assert_eq!(base32_encode(b""), "");
    }

    #[test]
    fn salasana_kierros() {
        let h = hash_password("salasana-joka-kelpaa").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify_password("salasana-joka-kelpaa", &h));
        assert!(!verify_password("vaara", &h));
        assert!(validate_password("lyhyt").is_err());
        assert_eq!(validate_email(" Aino@Example.org ").unwrap(), "aino@example.org");
        assert_eq!(validate_username(" Aino_1 ").unwrap(), "aino_1");
        assert!(validate_username("ai").is_err() && validate_username("aino testi").is_err());
        assert!(validate_email("ei-osoite").is_err());
    }
}
