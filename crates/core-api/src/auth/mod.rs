//! Kirjautuminen Authentikin kautta (BFF). Selain saa vain istuntoevästeen.

pub mod oidc;
pub mod session;

use axum::{
    Form, Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;

use crate::{
    crypto, db,
    error::AppResult,
    state::AppState,
};
use session::{Auth, OIDC_COOKIE, SESSION_COOKIE, clear_cookie, cookie_value, end_session, revoke_jf_token, set_cookie};

const TXN_PURPOSE: &str = "oidc-txn";
const TXN_MAX_AGE: i64 = 600;

#[derive(Serialize, Deserialize)]
struct Txn {
    state: String,
    nonce: String,
    verifier: String,
    next: String,
    reauth: bool,
    started: i64,
}

#[derive(Deserialize)]
pub struct LoginQuery {
    next: Option<String>,
    reauth: Option<String>,
}

/// Hyväksyy vain sovelluksen sisäiset polut (ei avointa uudelleenohjausta).
fn safe_next(next: Option<&str>) -> String {
    match next {
        Some(n) if n.starts_with('/') && !n.starts_with("//") && !n.starts_with("/\\") && !n.contains("://") && n.len() < 512 => {
            n.to_string()
        }
        _ => "/".to_string(),
    }
}

fn error_page(status: StatusCode, title: &str, message: &str, app: &str) -> Response {
    fn esc(s: &str) -> String {
        s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
    }
    let body = format!(
        r#"<!doctype html><html lang="fi"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{t} · {a}</title><style>
:root{{color-scheme:dark}}body{{margin:0;min-height:100vh;display:grid;place-items:center;background:#0c0f14;color:#e9e4d8;font:16px/1.5 system-ui,sans-serif}}
main{{max-width:28rem;padding:2rem}}h1{{font-weight:600;font-size:1.4rem;margin:0 0 .75rem}}p{{color:#b7b0a2}}
a{{display:inline-block;margin-top:1.25rem;padding:.7rem 1.2rem;border-radius:.6rem;background:#d9a441;color:#14110a;text-decoration:none;font-weight:600}}
</style></head><body><main><h1>{t}</h1><p>{m}</p><a href="/auth/login">Kirjaudu uudelleen</a></main></body></html>"#,
        t = esc(title),
        m = esc(message),
        a = esc(app)
    );
    (status, [(header::CACHE_CONTROL, "no-store")], Html(body)).into_response()
}

pub async fn login(State(state): State<AppState>, Query(q): Query<LoginQuery>) -> Response {
    let discovery = match state.oidc.discovery().await {
        Ok(d) => d,
        Err(e) => {
            tracing::warn!(virhe = ?e, "Authentik ei vastaa");
            return error_page(
                StatusCode::BAD_GATEWAY,
                "Kirjautumispalvelu ei vastaa",
                "Authentikiin ei saatu yhteyttä. Yritä hetken kuluttua uudelleen.",
                &state.cfg.app_name,
            );
        }
    };
    let txn = Txn {
        state: crypto::random_token(24),
        nonce: crypto::random_token(24),
        verifier: crypto::random_token(48),
        next: safe_next(q.next.as_deref()),
        reauth: q.reauth.as_deref() == Some("1"),
        started: OffsetDateTime::now_utc().unix_timestamp(),
    };
    let url = match state.oidc.authorize_url(
        &discovery,
        oidc::AuthorizeParams {
            state: &txn.state,
            nonce: &txn.nonce,
            code_challenge: &crypto::pkce_challenge(&txn.verifier),
            reauth: txn.reauth,
        },
    ) {
        Ok(u) => u,
        Err(e) => {
            tracing::error!(virhe = ?e, "kirjautumisosoitteen muodostus");
            return error_page(StatusCode::INTERNAL_SERVER_ERROR, "Kirjautuminen ei onnistu", "Sisäinen virhe.", &state.cfg.app_name);
        }
    };
    let cookie = state.keys.seal_cookie(TXN_PURPOSE, &serde_json::to_vec(&txn).expect("txn on JSONia"));
    (
        StatusCode::FOUND,
        [
            (header::LOCATION, url),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        [(header::SET_COOKIE, set_cookie(OIDC_COOKIE, &cookie, TXN_MAX_AGE))],
    )
        .into_response()
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

pub async fn callback(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<CallbackQuery>) -> Response {
    let app = state.cfg.app_name.clone();
    let clear_txn = [(header::SET_COOKIE, clear_cookie(OIDC_COOKIE))];

    let Some(txn) = cookie_value(&headers, OIDC_COOKIE)
        .and_then(|c| state.keys.open_cookie(TXN_PURPOSE, c))
        .and_then(|b| serde_json::from_slice::<Txn>(&b).ok())
    else {
        return error_page(
            StatusCode::BAD_REQUEST,
            "Kirjautuminen vanheni",
            "Kirjautumisen tila puuttuu tai vanheni. Aloita kirjautuminen uudelleen.",
            &app,
        );
    };
    let now = OffsetDateTime::now_utc();
    if now.unix_timestamp() - txn.started > TXN_MAX_AGE {
        return (clear_txn, error_page(StatusCode::BAD_REQUEST, "Kirjautuminen vanheni", "Aloita kirjautuminen uudelleen.", &app))
            .into_response();
    }
    if let Some(err) = q.error.as_deref() {
        tracing::info!(virhe = err, "Authentik palautti virheen");
        let msg = if err == "access_denied" {
            "Tunnuksellasi ei ole pääsyä tähän palveluun."
        } else {
            "Authentik keskeytti kirjautumisen."
        };
        return (clear_txn, error_page(StatusCode::FORBIDDEN, "Kirjautuminen ei onnistunut", msg, &app)).into_response();
    }
    let (Some(code), Some(returned_state)) = (q.code.as_deref(), q.state.as_deref()) else {
        return (clear_txn, error_page(StatusCode::BAD_REQUEST, "Kirjautuminen ei onnistunut", "Paluuosoitteesta puuttuu koodi.", &app))
            .into_response();
    };
    if !crypto::ct_eq(returned_state.as_bytes(), txn.state.as_bytes()) {
        return (clear_txn, error_page(StatusCode::BAD_REQUEST, "Kirjautuminen ei onnistunut", "Tila ei täsmää.", &app))
            .into_response();
    }

    let claims = match state.oidc.exchange(code, &txn.verifier, &txn.nonce).await {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(virhe = ?e, "koodin vaihto tai id_tokenin validointi epäonnistui");
            return (
                clear_txn,
                error_page(StatusCode::BAD_GATEWAY, "Kirjautuminen ei onnistunut", "Tunnistautumista ei voitu vahvistaa.", &app),
            )
                .into_response();
        }
    };

    // Ryhmät rooleiksi. Authentikin sovellussidos rajaa jo pääsyn; tämä on toinen lukko.
    let mut roles = Vec::new();
    for g in &claims.groups {
        if g == &state.cfg.admin_group {
            roles.push("admin".to_string());
        } else if state.cfg.allowed_groups.contains(g) {
            roles.push("user".to_string());
        }
    }
    roles.sort();
    roles.dedup();
    if roles.is_empty() {
        tracing::info!(sub = %claims.sub, "kirjautuminen hylätty: ei sallittua ryhmää");
        return (clear_txn, error_page(StatusCode::FORBIDDEN, "Ei käyttöoikeutta", "Tunnuksellasi ei ole pääsyä tähän palveluun.", &app))
            .into_response();
    }

    let auth_time = claims
        .auth_time
        .and_then(|t| OffsetDateTime::from_unix_timestamp(t).ok())
        .unwrap_or(now);
    if txn.reauth && auth_time.unix_timestamp() < txn.started - 120 {
        // prompt=login pyydettiin, mutta Authentik ei kirjauttanut uudelleen.
        return (
            clear_txn,
            error_page(StatusCode::FORBIDDEN, "Uusi kirjautuminen vaaditaan", "Kirjautumista ei tehty uudelleen. Yritä uudelleen.", &app),
        )
            .into_response();
    }

    // Ryhmät, joihin asetukset viittaavat (esim. televisio `ryhma:role-ydinperhe`), tilille
    // merkinnöin `ryhma:<nimi>`. Pääsyä palveluun ne eivät anna: se ratkesi yllä.
    for g in &claims.groups {
        if state.cfg.referenced_groups().any(|r| r == g) {
            roles.push(format!("ryhma:{g}"));
        }
    }
    roles.sort();
    roles.dedup();

    let result: AppResult<Response> = async {
        let account = db::upsert_account(&state.db, &claims.sub, &claims.display_name(), claims.email.as_deref(), &roles).await?;
        db::ensure_owner_profile(&state.db, account.id, &claims.display_name()).await?;
        // beta.21: Matrix-nimi Authentikista Matrix-ilmoituksia varten. Tyhjä väite ei kumoa
        // aiempaa arvoa (esim. ylläpitäjätunnus, jolla ei ole omaa Matrix-attribuuttia).
        if let Some(lp) = crate::matrix::localpart(claims.matrix_localpart.as_deref()) {
            sqlx::query("update account set matrix_localpart = $2 where id = $1 and matrix_localpart is distinct from $2")
                .bind(account.id)
                .bind(&lp)
                .execute(&state.db)
                .await?;
        }

        // Vanha istunto samassa selaimessa päätetään (istunnon kiinnitys).
        if let Some(old) = cookie_value(&headers, SESSION_COOKIE) {
            if let Some((s, _)) = db::find_session(&state.db, &crypto::sha256(old.as_bytes())).await? {
                end_session(&state, s.id).await;
            }
        }

        let token = crypto::random_token(32);
        let csrf = crypto::random_token(24);
        let ua = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).map(|s| s.chars().take(200).collect::<String>());
        let ttl = time::Duration::try_from(state.cfg.session_ttl).unwrap_or(time::Duration::days(30));
        let session = db::create_session(
            &state.db,
            db::NewSession {
                token_hash: &crypto::sha256(token.as_bytes()),
                account_id: account.id,
                csrf_token: &csrf,
                auth_time,
                via_reauth: txn.reauth,
                oidc_sid: claims.sid.as_deref(),
                user_agent: ua.as_deref(),
                expires_at: now + ttl,
                kind: db::KIND_BROWSER,
                device_name: None,
            },
        )
        .await?;
        db::audit(&state.db, Some(account.id), None, if txn.reauth { "reauth" } else { "login" }, json!({ "session": session.id })).await;
        tracing::info!(tili = %account.id, uudelleen = txn.reauth, "kirjautuminen onnistui");

        let mut resp = Redirect::to(&txn.next).into_response();
        let h = resp.headers_mut();
        h.append(header::SET_COOKIE, set_cookie(SESSION_COOKIE, &token, ttl.whole_seconds()));
        h.append(header::SET_COOKIE, clear_cookie(OIDC_COOKIE));
        h.insert(header::CACHE_CONTROL, "no-store".parse().expect("vakio"));
        Ok(resp)
    }
    .await;

    match result {
        Ok(r) => r,
        Err(e) => {
            let _ = e.into_response();
            (clear_txn, error_page(StatusCode::INTERNAL_SERVER_ERROR, "Kirjautuminen ei onnistunut", "Sisäinen virhe.", &app)).into_response()
        }
    }
}

/// Uloskirjautuminen: istunto pois täältä, sitten Authentikin istunnon päätös.
pub async fn logout(State(state): State<AppState>, auth: Auth) -> AppResult<Response> {
    end_session(&state, auth.session.id).await;
    db::audit(&state.db, Some(auth.account.id), None, "logout", json!({})).await;
    let redirect = state
        .oidc
        .discovery()
        .await
        .ok()
        .and_then(|d| d.end_session_endpoint)
        .unwrap_or_else(|| "/".to_string());
    let mut resp = Json(json!({ "redirect": redirect })).into_response();
    resp.headers_mut().append(header::SET_COOKIE, clear_cookie(SESSION_COOKIE));
    Ok(resp)
}

#[derive(Deserialize)]
pub struct BackchannelForm {
    logout_token: String,
}

/// Authentik ilmoittaa palvelimelta palvelimelle, että käyttäjän istunto päättyi.
pub async fn backchannel_logout(State(state): State<AppState>, Form(f): Form<BackchannelForm>) -> Response {
    let claims = match state.oidc.validate_logout_token(&f.logout_token).await {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(virhe = ?e, "back-channel logout hylätty");
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid_request" }))).into_response();
        }
    };
    let ended = match (&claims.sid, &claims.sub) {
        (Some(sid), _) => db::delete_sessions_by_sid(&state.db, sid).await,
        (None, Some(sub)) => match db::account_by_sub(&state.db, sub).await {
            Ok(Some(a)) => db::delete_sessions_by_account(&state.db, a.id).await,
            Ok(None) => Ok(Vec::new()),
            Err(e) => Err(e),
        },
        (None, None) => Ok(Vec::new()),
    };
    match ended {
        Ok(list) => {
            tracing::info!(istuntoja = list.len(), "back-channel logout: istunnot päätetty");
            for s in list {
                state.cache.invalidate(s.id);
                revoke_jf_token(&state, s.id, s.jf_token, s.jf_device_id);
            }
            (StatusCode::OK, [(header::CACHE_CONTROL, "no-store")]).into_response()
        }
        Err(e) => {
            tracing::error!(virhe = %e, "back-channel logout: tietokanta");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::safe_next;

    #[test]
    fn avoin_uudelleenohjaus_estetaan() {
        assert_eq!(safe_next(Some("/elokuvat?x=1")), "/elokuvat?x=1");
        assert_eq!(safe_next(Some("//evil.example")), "/");
        assert_eq!(safe_next(Some("/\\evil.example")), "/");
        assert_eq!(safe_next(Some("https://evil.example")), "/");
        assert_eq!(safe_next(Some("/x?u=https://a")), "/");
        assert_eq!(safe_next(None), "/");
    }
}
