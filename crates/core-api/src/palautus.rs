//! Paikallisen tilin salasanan palautus (0.33.0, päätös 13.12.2026).
//!
//! Ylläpitäjä luo tilille kertakäyttöisen palautuslinkin (`/palauta/<tunniste>`), joka on voimassa
//! vuorokauden. Linkin avaaja asettaa uuden salasanan; samalla kaksivaiheinen tunnistus poistuu,
//! lukitus nollataan ja tilin istunnot päättyvät. Ainoalle ylläpitäjälle sama linkki tulostuu
//! palvelimen komennolla `deplex reset-link <käyttäjätunnus tai sähköposti>`.
//!
//! Tunniste ei ole tietokannassa: se on palvelimen avaimella sinetöity (tili, vanhenemisaika,
//! sormenjälki nykyisestä salasanasta ja kaksivaiheisen tunnistuksen tilasta). Kun salasana vaihtuu,
//! sormenjälki ei enää täsmää, joten linkki toimii vain kerran, ja uusi salasanan vaihto mitätöi
//! myös aiemmin luodut linkit.

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use base64::Engine;
use serde::Deserialize;
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::{
    auth::session::AdminAuth,
    crypto::{self, Keys},
    db,
    error::{AppError, AppResult},
    state::AppState,
};

const PURPOSE: &str = "salasanan-palautus";
pub const VOIMASSA_TUNTEJA: i64 = 24;

fn sormenjalki(login: &db::LocalLogin) -> [u8; 16] {
    let mut aine = Vec::new();
    aine.extend_from_slice(login.password_hash.as_deref().unwrap_or("").as_bytes());
    aine.push(b'|');
    aine.push(u8::from(login.totp_enabled));
    aine.extend_from_slice(login.totp_secret.as_deref().unwrap_or("").as_bytes());
    let mut ulos = [0u8; 16];
    ulos.copy_from_slice(&crypto::sha256(&aine)[..16]);
    ulos
}

/// Sinetöity tunniste tilille. `None`, jos tili ei ole paikallinen (kertakirjautumisen tilin salasana on muualla).
pub fn luo_tunniste(keys: &Keys, login: &db::LocalLogin, vanhenee: OffsetDateTime) -> Option<String> {
    if login.account.auth_kind != "local" {
        return None;
    }
    let mut p = Vec::with_capacity(40);
    p.extend_from_slice(login.account.id.as_bytes());
    p.extend_from_slice(&vanhenee.unix_timestamp().to_be_bytes());
    p.extend_from_slice(&sormenjalki(login));
    Some(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(keys.seal_at_rest(PURPOSE, &p)))
}

/// Avaa tunnisteen: tilin tunnus, vanhenemisaika ja sormenjälki. Ei vielä tarkista tiliä.
fn avaa(keys: &Keys, tunniste: &str) -> Option<(Uuid, i64, [u8; 16])> {
    if tunniste.len() > 400 {
        return None;
    }
    let data = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(tunniste).ok()?;
    let p = keys.open_at_rest(PURPOSE, &data)?;
    if p.len() != 40 {
        return None;
    }
    let id = Uuid::from_slice(&p[..16]).ok()?;
    let vanhenee = i64::from_be_bytes(p[16..24].try_into().ok()?);
    let mut sj = [0u8; 16];
    sj.copy_from_slice(&p[24..40]);
    Some((id, vanhenee, sj))
}

/// Tunnistetta vastaava tili, jos linkki on yhä voimassa ja käyttämätön.
async fn voimassa(state: &AppState, tunniste: &str) -> AppResult<Option<db::LocalLogin>> {
    let Some((id, vanhenee, sj)) = avaa(&state.keys, tunniste) else {
        return Ok(None);
    };
    if vanhenee <= OffsetDateTime::now_utc().unix_timestamp() {
        return Ok(None);
    }
    let Some(login) = db::local_login_by_id(&state.db, id).await? else {
        return Ok(None);
    };
    if login.account.auth_kind != "local" || !crypto::ct_eq(&sormenjalki(&login), &sj) {
        return Ok(None);
    }
    Ok(Some(login))
}

/// `POST /api/admin/accounts/{id}/reset-link`: palautuslinkki paikalliselle tilille (näytetään vain tässä vastauksessa).
pub async fn luo_linkki(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Path(id): Path<Uuid>) -> AppResult<Response> {
    if !auth.auth_is_fresh() {
        return Err(AppError::ReauthRequired);
    }
    let login = db::local_login_by_id(&state.db, id).await?.ok_or(AppError::NotFound)?;
    let vanhenee = OffsetDateTime::now_utc() + Duration::hours(VOIMASSA_TUNTEJA);
    let Some(tunniste) = luo_tunniste(&state.keys, &login, vanhenee) else {
        return Err(AppError::Conflict("not_local_account"));
    };
    db::audit(&state.db, Some(auth.account.id), None, "password_reset_link", json!({ "account": id })).await;
    let url = format!("{}/palauta/{tunniste}", state.link_origin());
    Ok(Json(json!({ "url": url, "hours": VOIMASSA_TUNTEJA, "name": login.account.display_name })).into_response())
}

/// `GET /api/auth/local/reset/{tunniste}` (ei kirjautumista): onko linkki voimassa ja kenen tili.
pub async fn tiedot(State(state): State<AppState>, Path(tunniste): Path<String>) -> AppResult<Response> {
    let login = voimassa(&state, &tunniste).await?;
    Ok(Json(json!({
        "valid": login.is_some(),
        "name": login.as_ref().map(|l| l.account.display_name.clone()),
        "username": login.as_ref().and_then(|l| l.username.clone()),
        "totp": login.as_ref().is_some_and(|l| l.totp_enabled),
        "appName": state.cfg.app_name,
        "httpWarning": !state.cookie_secure(),
    }))
    .into_response())
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct PalautusBody {
    password: String,
}

/// `POST /api/auth/local/reset/{tunniste}` (ei kirjautumista): asettaa uuden salasanan.
pub async fn aseta(State(state): State<AppState>, headers: HeaderMap, Path(tunniste): Path<String>, Json(b): Json<PalautusBody>) -> AppResult<Response> {
    if !state.login_guard_allow(&headers) {
        return Ok((StatusCode::TOO_MANY_REQUESTS, Json(json!({ "error": "rate_limited" }))).into_response());
    }
    let Some(login) = voimassa(&state, &tunniste).await? else {
        return Err(AppError::Conflict("reset_used_or_expired"));
    };
    crate::local::validate_password(&b.password).map_err(|m| AppError::BadRequest(m.to_string()))?;
    let hash = crate::local::hash_password(&b.password).map_err(|e| AppError::BadRequest(e.to_string()))?;
    let id = login.account.id;
    db::set_password_hash(&state.db, id, &hash).await?;
    db::set_totp(&state.db, id, None, false).await?;
    // Lukitus pois: unohtunut salasana on usein myös lukinnut tilin vääriin yrityksiin.
    sqlx::query("update account set failed_logins = 0, login_locked_until = null where id = $1").bind(id).execute(&state.db).await?;
    // Vanhat istunnot päättyvät: jos salasana on vuotanut, sen haltija ei jää sisään.
    for s in db::delete_sessions_by_account(&state.db, id).await? {
        state.cache.invalidate(s.id);
        crate::auth::session::revoke_jf_token(&state, s.id, s.jf_token, s.jf_device_id);
    }
    db::audit(&state.db, Some(id), None, "password_reset", json!({ "totp_removed": login.totp_enabled })).await;
    Ok(Json(json!({ "ok": true, "username": login.username })).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tili(hash: &str, totp: bool) -> db::LocalLogin {
        db::LocalLogin {
            account: db::Account { id: Uuid::from_u128(7), oidc_sub: "local:7".into(), display_name: "Aino".into(), email: None, roles: vec!["user".into()], auth_kind: "local".into() },
            username: Some("aino".into()),
            password_hash: Some(hash.into()),
            totp_secret: totp.then(|| "s".to_string()),
            totp_enabled: totp,
            failed_logins: 0,
            login_locked_until: None,
        }
    }

    #[test]
    fn tunniste_avautuu_ja_sitoutuu_salasanaan() {
        let keys = Keys::derive(b"testiavain-testiavain-testiavain-testiavain");
        let a = tili("hash-1", false);
        let t = luo_tunniste(&keys, &a, OffsetDateTime::from_unix_timestamp(2_000_000_000).unwrap()).unwrap();
        let (id, vanhenee, sj) = avaa(&keys, &t).unwrap();
        assert_eq!(id, a.account.id);
        assert_eq!(vanhenee, 2_000_000_000);
        assert_eq!(sj, sormenjalki(&a));
        // Salasanan vaihto tai kaksivaiheisen tunnistuksen muutos mitätöi linkin.
        assert_ne!(sj, sormenjalki(&tili("hash-2", false)));
        assert_ne!(sj, sormenjalki(&tili("hash-1", true)));
        // Toinen avain tai peukaloitu tunniste ei avaudu.
        assert!(avaa(&Keys::derive(b"toinen-avain-toinen-avain-toinen-avain-xx"), &t).is_none());
        let mut huono = t.clone();
        huono.replace_range(5..6, if &t[5..6] == "A" { "B" } else { "A" });
        assert!(avaa(&keys, &huono).is_none());
        assert!(avaa(&keys, "ei-tunniste").is_none());
    }

    #[test]
    fn kertakirjautumisen_tilille_ei_linkkia() {
        let keys = Keys::derive(b"testiavain-testiavain-testiavain-testiavain");
        let mut a = tili("x", false);
        a.account.auth_kind = "oidc".into();
        assert!(luo_tunniste(&keys, &a, OffsetDateTime::now_utc()).is_none());
    }
}
