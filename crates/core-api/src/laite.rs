//! Laitteet: television pariliitos ja laitetunnisteet (beta.10).
//!
//! Päätös 24.10.2026, vaihtoehto A2: televisio ei kirjaudu Authentikiin itse. Se pyytää
//! pariliitoksen ja näyttää koodin; kirjautunut käyttäjä hyväksyy koodin puhelimella
//! (sivu `/liita`, tuore Authentik-kirjautuminen vaaditaan), ja televisio noutaa oman
//! tunnisteensa kerran. Laitteen istunto on tavallinen `session`-rivi tyypillä `laite`:
//! profiilit, PIN-koodit, ikärajat ja Jellyfin-tunnisteet toimivat kuten selaimessa.
//!
//! Turvarajat:
//! - koodi 8 merkkiä 32 merkin aakkostosta (40 bittiä), voimassa 10 min, tallennetaan
//!   vain tiivisteenä; koodin syöttö vaatii kirjautuneen istunnon ja lukittuu tililtä
//!   viiden väärän yrityksen jälkeen 10 minuutiksi
//! - tunnisteen nouto onnistuu vain kerran (istunto luodaan noudettaessa)
//! - avoimia pariliitoksia enintään 5 osoitetta kohden ja 50 yhteensä
//! - laitteen istunto ei ole koskaan "tuore" (ks. `Auth::auth_is_fresh`), joten laitteella
//!   ei voi hyväksyä toista laitetta, ohittaa PIN-koodia eikä tehdä ylläpitoa
//! - Authentikin uloskirjautuminen (`sid`) ei katkaise televisiota; tilin kaikkien
//!   istuntojen päättäminen (`sub`) katkaisee. Laitteet poistetaan Laitteet-listalta.

use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use rand::Rng;
use serde::Deserialize;
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    auth::session::{Auth, revoke_jf_token},
    crypto, db,
    error::{AppError, AppResult},
    state::AppState,
};

/// Ei 0/O eikä 1/I: koodi luetaan televisiosta ja kirjoitetaan puhelimeen.
const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const CODE_LEN: usize = 8;
pub const PAIRING_TTL_SECS: i64 = 600;
const POLL_INTERVAL_SECS: u64 = 3;
const MAX_OPEN_PER_IP: i64 = 5;
const MAX_OPEN_TOTAL: i64 = 50;
const WRONG_CODE_LIMIT: u32 = 5;
const WRONG_CODE_WINDOW: Duration = Duration::from_secs(600);
const NAME_MAX: usize = 40;
const DEFAULT_NAME: &str = "Televisio";

// ------------------------------------------------------------------ apufunktiot

fn new_code() -> String {
    let mut rng = rand::rngs::OsRng;
    (0..CODE_LEN).map(|_| CODE_ALPHABET[rng.gen_range(0..CODE_ALPHABET.len())] as char).collect()
}

/// Käyttäjän kirjoittama koodi vertailumuotoon: isot kirjaimet, väliviivat ja välit pois.
pub fn normalize_code(input: &str) -> Option<String> {
    let c: String = input
        .chars()
        .filter(|ch| !matches!(ch, '-' | ' ' | '\u{a0}'))
        .map(|ch| ch.to_ascii_uppercase())
        .collect();
    (c.len() == CODE_LEN && c.bytes().all(|b| CODE_ALPHABET.contains(&b))).then_some(c)
}

/// Näyttömuoto televisiolle: `ABCD-EFGH`.
pub fn display_code(c: &str) -> String {
    format!("{}-{}", &c[..4], &c[4..])
}

fn code_hash(c: &str) -> Vec<u8> {
    crypto::sha256(format!("pariliitos:{c}").as_bytes())
}

fn poll_hash(p: &str) -> Vec<u8> {
    crypto::sha256(format!("pariliitos-kysely:{p}").as_bytes())
}

/// Laitteen nimi: ohjausmerkit pois, välit yhdeksi, enintään 40 merkkiä.
pub fn clean_name(raw: Option<&str>) -> String {
    let s: String = raw
        .unwrap_or("")
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let s: String = s.chars().take(NAME_MAX).collect();
    if s.is_empty() { DEFAULT_NAME.to_string() } else { s }
}

/// Pyytäjän osoite Traefikin `X-Real-Ip`-otsakkeesta. Ydin on vain Traefikin takana,
/// ja Traefik asettaa otsakkeen itse. Käytetään vain rajoittamiseen, ei pääsynhallintaan.
fn client_ip(headers: &HeaderMap) -> Option<String> {
    headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<IpAddr>().ok())
        .map(|ip| ip.to_string())
}

fn no_store(status: StatusCode, body: serde_json::Value) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

// ------------------------------------------------------------------ väärät koodit

/// Väärien koodien laskuri tileittäin (muistissa; uudelleenkäynnistys nollaa).
#[derive(Default)]
pub struct PairGuard {
    fails: Mutex<HashMap<Uuid, (u32, Instant)>>,
}

impl PairGuard {
    /// Lukittu? Palauttaa jäljellä olevan ajan.
    fn locked(&self, account: Uuid) -> Option<Duration> {
        let mut map = self.fails.lock().expect("pariliitoslaskurin lukko");
        match map.get(&account) {
            Some((_, first)) if first.elapsed() >= WRONG_CODE_WINDOW => {
                map.remove(&account);
                None
            }
            Some((n, first)) if *n >= WRONG_CODE_LIMIT => Some(WRONG_CODE_WINDOW - first.elapsed()),
            _ => None,
        }
    }

    fn fail(&self, account: Uuid) {
        let mut map = self.fails.lock().expect("pariliitoslaskurin lukko");
        if map.len() > 4096 {
            map.retain(|_, (_, first)| first.elapsed() < WRONG_CODE_WINDOW);
        }
        let e = map.entry(account).or_insert((0, Instant::now()));
        if e.1.elapsed() >= WRONG_CODE_WINDOW {
            *e = (0, Instant::now());
        }
        e.0 += 1;
    }

    fn clear(&self, account: Uuid) {
        self.fails.lock().expect("pariliitoslaskurin lukko").remove(&account);
    }
}

fn guard_check(state: &AppState, auth: &Auth) -> AppResult<()> {
    if let Some(left) = state.pair_guard.locked(auth.account.id) {
        let until = OffsetDateTime::now_utc() + time::Duration::try_from(left).unwrap_or(time::Duration::minutes(10));
        return Err(AppError::Locked { until });
    }
    Ok(())
}

/// Hakee voimassa olevan, ratkaisemattoman pariliitoksen koodilla. Väärä tai vanhentunut
/// koodi kasvattaa laskuria.
async fn find_open(state: &AppState, auth: &Auth, code: &str) -> AppResult<db::Pairing> {
    guard_check(state, auth)?;
    let found = match normalize_code(code) {
        Some(c) => db::pairing_by_code(&state.db, &code_hash(&c)).await?,
        None => None,
    };
    match found {
        Some(p) if p.expires_at > OffsetDateTime::now_utc() && p.approved_at.is_none() && p.rejected_at.is_none() => Ok(p),
        _ => {
            state.pair_guard.fail(auth.account.id);
            tracing::info!(tili = %auth.account.id, "pariliitos: tuntematon tai vanhentunut koodi");
            Err(AppError::NotFound)
        }
    }
}

/// beta.57 (päätös 10.11.2026, vaihtoehto A): kioskitelevision koodin saa hyväksyä ilman tuoretta
/// Authentik-kirjautumista, kun
/// 1. pariliitoksen aloitti televisio, joka on yhä kioskissa (hyväksytystä tulee vierasistunto, joka päättyy
///    tyhjäkäynnillä tai kun katsoja palaa kioskiin),
/// 2. hyväksyjällä on profiili auki (PIN, jos profiililla on PIN) ja
/// 3. hyväksyjä on samassa paikassa kuin televisio (sama tarkistus kuin etätoistossa).
/// Tavallinen pariliitos (uusi pysyvä laite tilille) vaatii edelleen tuoreen kirjautumisen.
async fn kioski_helpotus(state: &AppState, auth: &Auth, headers: &HeaderMap, p: &db::Pairing) -> bool {
    let Some(k) = p.kioski_istunto else { return false };
    if auth.profile.is_none() {
        return false;
    }
    let Some(tv) = p.client_ip.as_deref().and_then(|s| s.parse::<IpAddr>().ok()) else { return false };
    let paikka = crate::etatoisto::Paikka::from_headers(state, headers);
    if !crate::etatoisto::same_place(paikka, tv, &state.cfg.home_networks, state.osoite.home()) {
        return false;
    }
    crate::kioski::tila(&state.db, k).await.is_ok_and(|t| t.on())
}

/// Hyväksyjä: selain, tai beta.57 alkaen Media-puhelinsovellus (vain kioskikoodit, ks. [`kioski_helpotus`]).
fn hyvaksyja(auth: &Auth, headers: &HeaderMap) -> AppResult<()> {
    if !auth.is_device() || puhelin(headers) {
        Ok(())
    } else {
        Err(AppError::Forbidden("laitteita hallitaan selaimessa"))
    }
}

fn puhelin(headers: &HeaderMap) -> bool {
    headers.get(header::USER_AGENT).and_then(|h| h.to_str().ok()).is_some_and(|ua| ua.starts_with("MediaMobiili/"))
}

fn require_browser(auth: &Auth) -> AppResult<()> {
    if auth.is_device() {
        return Err(AppError::Forbidden("laitteita hallitaan selaimessa"));
    }
    Ok(())
}

// ------------------------------------------------------------------ televisio

/// Pyynnön Bearer-tunniste, jos se kuuluu voimassa olevaan kioskitelevisioon (beta.52).
async fn kioski_istunto(state: &AppState, headers: &HeaderMap) -> Option<Uuid> {
    let cred = crate::auth::session::Credential::from_headers(headers)?;
    if !matches!(cred, crate::auth::session::Credential::Bearer(_)) {
        return None;
    }
    let (session, _) = db::find_session(&state.db, &cred.hash()).await.ok()??;
    if !session.is_device() {
        return None;
    }
    crate::kioski::tila(&state.db, session.id).await.ok()?.on().then_some(session.id)
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct StartReq {
    name: Option<String>,
}

/// `POST /api/laite/pariliitos` (kirjautumaton): uusi pariliitos.
pub async fn start(State(state): State<AppState>, headers: HeaderMap, Json(req): Json<StartReq>) -> AppResult<Response> {
    let ip = client_ip(&headers);
    let (from_ip, total) = db::open_pairings(&state.db, ip.as_deref()).await?;
    if from_ip >= MAX_OPEN_PER_IP || total >= MAX_OPEN_TOTAL {
        tracing::warn!(osoitteelta = from_ip, yhteensa = total, "pariliitos: liikaa avoimia");
        let mut r = no_store(StatusCode::TOO_MANY_REQUESTS, json!({ "error": "too_many" }));
        r.headers_mut().insert(header::RETRY_AFTER, "60".parse().expect("vakio"));
        return Ok(r);
    }
    let name = clean_name(req.name.as_deref());
    let expires_at = OffsetDateTime::now_utc() + time::Duration::seconds(PAIRING_TTL_SECS);
    for _ in 0..5 {
        let code = new_code();
        let poll = crypto::random_token(32);
        let inserted = db::insert_pairing(
            &state.db,
            db::NewPairing {
                code_hash: &code_hash(&code),
                poll_hash: &poll_hash(&poll),
                device_name: &name,
                client_ip: ip.as_deref(),
                expires_at,
            },
        )
        .await?;
        if let Some(pairing) = inserted {
            // beta.52: kioskitelevision Kirjaudu-painike lähettää oman tunnisteensa → hyväksytystä istunnosta vierasistunto.
            let kioski = kioski_istunto(&state, &headers).await;
            if let Some(k) = kioski {
                crate::kioski::merkitse_pariliitos(&state.db, pairing, k).await?;
            }
            tracing::info!(laite = %name, kioskista = kioski.is_some(), "pariliitos aloitettu");
            return Ok(no_store(
                StatusCode::OK,
                json!({
                    "code": display_code(&code),
                    "poll": poll,
                    "url": format!("{}/liita?koodi={}", state.link_origin(), code),
                    "expiresIn": PAIRING_TTL_SECS,
                    "interval": POLL_INTERVAL_SECS,
                }),
            ));
        }
    }
    Err(AppError::Internal(anyhow::anyhow!("pariliitoskoodin arvonta törmäsi viidesti")))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct PollReq {
    poll: String,
}

/// `POST /api/laite/pariliitos/tila` (televisio kyselysalaisuudella).
/// 202 odottaa · 200 tunniste (vain kerran) · 403 hylätty · 410 vanhentunut tai jo noudettu.
pub async fn poll(State(state): State<AppState>, headers: HeaderMap, Json(req): Json<PollReq>) -> AppResult<Response> {
    if req.poll.len() > 128 {
        return Ok(no_store(StatusCode::NOT_FOUND, json!({ "error": "not_found" })));
    }
    let Some(p) = db::pairing_by_poll(&state.db, &poll_hash(&req.poll)).await? else {
        return Ok(no_store(StatusCode::NOT_FOUND, json!({ "error": "not_found" })));
    };
    let now = OffsetDateTime::now_utc();
    if p.fetched_at.is_some() {
        return Ok(no_store(StatusCode::GONE, json!({ "error": "used" })));
    }
    if p.rejected_at.is_some() {
        return Ok(no_store(StatusCode::FORBIDDEN, json!({ "error": "rejected" })));
    }
    if p.expires_at <= now {
        return Ok(no_store(StatusCode::GONE, json!({ "error": "expired" })));
    }
    let (Some(account_id), Some(approved_at)) = (p.approved_by, p.approved_at) else {
        return Ok(no_store(StatusCode::ACCEPTED, json!({ "status": "odottaa", "interval": POLL_INTERVAL_SECS })));
    };

    let token = crypto::random_token(32);
    let ua = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).map(|s| s.chars().take(200).collect::<String>());
    let max_age = time::Duration::try_from(state.cfg.device_max_age).unwrap_or(time::Duration::days(180));
    let csrf = crypto::random_token(24);
    let session = db::claim_pairing(
        &state.db,
        p.id,
        db::NewSession {
            token_hash: &crypto::sha256(token.as_bytes()),
            account_id,
            csrf_token: &csrf,
            auth_time: approved_at,
            via_reauth: false,
            oidc_sid: None,
            user_agent: ua.as_deref(),
            expires_at: now + max_age,
            kind: db::KIND_DEVICE,
            device_name: Some(&p.device_name),
        },
    )
    .await?;
    let Some(session) = session else {
        return Ok(no_store(StatusCode::GONE, json!({ "error": "used" })));
    };
    let vieras = crate::kioski::vieraaksi(&state.db, p.id, session.id).await?;
    db::audit(&state.db, Some(account_id), None, "device_paired", json!({ "session": session.id, "name": p.device_name, "vieras": vieras })).await;
    tracing::info!(tili = %account_id, istunto = %session.id, laite = %p.device_name, vieras, "laite liitetty");
    Ok(no_store(
        StatusCode::OK,
        json!({
            "token": token,
            "deviceId": session.id,
            "name": p.device_name,
            // beta.52: kioskitelevision vierasistunto (kioskitunniste säilyy televisiossa).
            "vieras": vieras,
            "vierasIdleMinutes": vieras.then(|| state.cfg.kioski_vieras_idle.as_secs() / 60),
            "expiresAt": session.expires_at.format(&time::format_description::well_known::Rfc3339).ok(),
        }),
    ))
}

// ------------------------------------------------------------------ puhelin (selain)

/// `GET /api/laite/pariliitos/{koodi}`: laitteen nimi hyväksyntäsivulle.
/// beta.57: `authFresh` on tosi myös, kun kioskikoodin saa hyväksyä ilman kirjautumista (`kioskiHelpotus`);
/// verkon hyväksyntäsivu näyttää silloin Hyväksy-painikkeen suoraan.
pub async fn lookup(State(state): State<AppState>, auth: Auth, headers: HeaderMap, Path(koodi): Path<String>) -> AppResult<Response> {
    hyvaksyja(&auth, &headers)?;
    let p = find_open(&state, &auth, &koodi).await?;
    let left = (p.expires_at - OffsetDateTime::now_utc()).whole_seconds().max(0);
    let helpotus = kioski_helpotus(&state, &auth, &headers, &p).await;
    Ok(no_store(
        StatusCode::OK,
        json!({
            "name": p.device_name,
            "expiresIn": left,
            "authFresh": auth.auth_is_fresh() || helpotus,
            "kioski": p.kioski_istunto.is_some(),
            "kioskiHelpotus": helpotus,
            "vierasIdleMinutes": p.kioski_istunto.map(|_| state.cfg.kioski_vieras_idle.as_secs() / 60),
        }),
    ))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct DecideReq {
    code: String,
    approve: bool,
    name: Option<String>,
}

/// `POST /api/laite/hyvaksy`: hyväksyntä tai hylkäys. Hyväksyntä vaatii tuoreen
/// Authentik-kirjautumisen (10 min); muuten `reauth_required`.
/// beta.57: kioskikoodin hyväksyntä samasta verkosta ilman kirjautumista, myös Media-puhelinsovelluksesta
/// ([`kioski_helpotus`]). Puhelinsovellus ei voi hyväksyä tavallista pariliitosta.
pub async fn decide(State(state): State<AppState>, auth: Auth, headers: HeaderMap, Json(req): Json<DecideReq>) -> AppResult<Response> {
    hyvaksyja(&auth, &headers)?;
    let p = find_open(&state, &auth, &req.code).await?;
    let helpotus = kioski_helpotus(&state, &auth, &headers, &p).await;
    if auth.is_device() && !helpotus {
        return Err(AppError::Forbidden("puhelinsovellus hyväksyy vain kioskitelevision koodin samasta verkosta"));
    }
    if req.approve && !auth.auth_is_fresh() && !helpotus {
        return Err(AppError::ReauthRequired);
    }
    let name = match req.name.as_deref() {
        Some(n) => clean_name(Some(n)),
        None => p.device_name.clone(),
    };
    if !db::decide_pairing(&state.db, p.id, auth.account.id, req.approve, &name).await? {
        return Err(AppError::Conflict("pariliitos ehti vanhentua tai ratkaistiin jo"));
    }
    state.pair_guard.clear(auth.account.id);
    let event = if req.approve { "device_approve" } else { "device_reject" };
    let tapa = match (helpotus, auth.is_device()) {
        (false, _) => "kirjautuminen",
        (true, false) => "kioski_selain",
        (true, true) => "kioski_puhelin",
    };
    db::audit(&state.db, Some(auth.account.id), auth.profile.as_ref().map(|p| p.id), event, json!({ "name": name, "tapa": tapa })).await;
    tracing::info!(tili = %auth.account.id, laite = %name, hyvaksytty = req.approve, "pariliitos ratkaistu");
    Ok(no_store(StatusCode::OK, json!({ "ok": true, "name": name })))
}

/// `GET /api/laitteet`: tilin liitetyt laitteet.
pub async fn list(State(state): State<AppState>, auth: Auth) -> AppResult<Response> {
    // beta.52: kioskitila, vierasistunto ja TV-sovelluksen versio mukana.
    let mut devices = crate::kioski::omat_laitteet(&state.db, auth.account.id).await?;
    // beta.55: televisiokohtaiset "Salli aina" -luvat (vain selaimelle; televisio ei näe muiden tilien nimiä).
    if !auth.is_device() {
        let luvat: Vec<(Uuid, Uuid, Option<String>)> = sqlx::query_as(
            r#"select l.tv_session, l.account_id, a.display_name from etatoisto_lupa l
               join session s on s.id = l.tv_session join account a on a.id = l.account_id
               where s.account_id = $1 order by l.created_at"#,
        )
        .bind(auth.account.id)
        .fetch_all(&state.db)
        .await?;
        for d in devices.iter_mut() {
            let id = d["id"].as_str().and_then(|s| s.parse::<Uuid>().ok());
            let omat: Vec<serde_json::Value> = luvat
                .iter()
                .filter(|(tv, _, _)| Some(*tv) == id)
                .map(|(_, tili, nimi)| json!({ "accountId": tili, "name": nimi.clone().unwrap_or_else(|| "Tili".into()) }))
                .collect();
            d["luvat"] = json!(omat);
        }
    }
    let current = auth.is_device().then_some(auth.session.id);
    Ok(no_store(StatusCode::OK, json!({ "devices": devices, "current": current })))
}

fn end_ended(state: &AppState, ended: db::EndedSession) {
    state.cache.invalidate(ended.id);
    revoke_jf_token(state, ended.id, ended.jf_token, ended.jf_device_id);
}

/// `DELETE /api/laitteet/{id}`: selaimesta mikä tahansa tilin laite, laitteesta vain se itse
/// (television "Kirjaudu ulos").
pub async fn delete_one(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>) -> AppResult<Response> {
    if auth.is_device() && auth.session.id != id {
        return Err(AppError::Forbidden("laitteita hallitaan selaimessa"));
    }
    let Some(ended) = db::delete_device(&state.db, auth.account.id, id).await? else {
        return Err(AppError::NotFound);
    };
    end_ended(&state, ended);
    state.kioski.vapauta(id);
    db::audit(&state.db, Some(auth.account.id), None, "device_revoke", json!({ "session": id, "self": auth.is_device() })).await;
    tracing::info!(tili = %auth.account.id, istunto = %id, "laite poistettu");
    Ok(no_store(StatusCode::OK, json!({ "ok": true })))
}

/// `DELETE /api/laitteet/{id}/luvat/{tili}` (beta.55): oman television "Salli aina" -lupa pois (vain selaimesta).
pub async fn peru_lupa(State(state): State<AppState>, auth: Auth, Path((id, tili)): Path<(Uuid, Uuid)>) -> AppResult<Response> {
    require_browser(&auth)?;
    let n = sqlx::query(
        "delete from etatoisto_lupa l using session s where l.tv_session = $1 and l.account_id = $2 and s.id = l.tv_session and s.account_id = $3",
    )
    .bind(id)
    .bind(tili)
    .bind(auth.account.id)
    .execute(&state.db)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(AppError::NotFound);
    }
    db::audit(&state.db, Some(auth.account.id), None, "cast_lupa_peru", json!({ "session": id, "account": tili })).await;
    Ok(no_store(StatusCode::OK, json!({ "ok": true })))
}

/// `DELETE /api/laitteet`: kaikki tilin laitteet (vain selaimesta).
pub async fn delete_all(State(state): State<AppState>, auth: Auth) -> AppResult<Response> {
    require_browser(&auth)?;
    let ended = db::delete_devices(&state.db, auth.account.id).await?;
    let n = ended.len();
    for e in ended {
        end_ended(&state, e);
    }
    db::audit(&state.db, Some(auth.account.id), None, "device_revoke_all", json!({ "count": n })).await;
    tracing::info!(tili = %auth.account.id, laitteita = n, "kaikki laitteet poistettu");
    Ok(no_store(StatusCode::OK, json!({ "ok": true, "removed": n })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn koodi_aakkosto_ja_pituus() {
        for _ in 0..200 {
            let c = new_code();
            assert_eq!(c.len(), CODE_LEN);
            assert!(c.bytes().all(|b| CODE_ALPHABET.contains(&b)));
            assert!(!c.contains(['0', 'O', '1', 'I']));
        }
    }

    #[test]
    fn koodin_normalisointi() {
        assert_eq!(normalize_code("kj4p-7pxq").as_deref(), Some("KJ4P7PXQ"));
        assert_eq!(normalize_code(" KJ4P 7PXQ ").as_deref(), Some("KJ4P7PXQ"));
        assert_eq!(normalize_code("KJ4P7PX"), None, "liian lyhyt");
        assert_eq!(normalize_code("KJ4P7PXQ9"), None, "liian pitkä");
        assert_eq!(normalize_code("KJ4P7PX0"), None, "nolla ei kuulu aakkostoon");
        assert_eq!(normalize_code("KJ4P7PXÄ"), None);
        assert_eq!(display_code("KJ4P7PXQ"), "KJ4P-7PXQ");
    }

    #[test]
    fn tiivisteet_erotettu() {
        assert_ne!(code_hash("ABCDEFGH"), poll_hash("ABCDEFGH"));
        assert_ne!(code_hash("ABCDEFGH"), crypto::sha256(b"ABCDEFGH"));
    }

    #[test]
    fn laitteen_nimi() {
        assert_eq!(clean_name(None), "Televisio");
        assert_eq!(clean_name(Some("   ")), "Televisio");
        assert_eq!(clean_name(Some("Olohuoneen\n\tTV")), "Olohuoneen TV");
        assert_eq!(clean_name(Some(&"x".repeat(100))).chars().count(), 40);
        assert_eq!(clean_name(Some("Gámmi TV")), "Gámmi TV");
    }

    #[test]
    fn vaarat_koodit_lukitsevat() {
        let g = PairGuard::default();
        let a = Uuid::new_v4();
        for _ in 0..WRONG_CODE_LIMIT - 1 {
            g.fail(a);
            assert!(g.locked(a).is_none());
        }
        g.fail(a);
        assert!(g.locked(a).is_some());
        assert!(g.locked(Uuid::new_v4()).is_none(), "toinen tili ei lukitu");
        g.clear(a);
        assert!(g.locked(a).is_none());
    }

    #[test]
    fn osoite_vain_kelvollisena() {
        let mut h = HeaderMap::new();
        assert_eq!(client_ip(&h), None);
        h.insert("x-real-ip", "203.0.113.7".parse().unwrap());
        assert_eq!(client_ip(&h).as_deref(), Some("203.0.113.7"));
        h.insert("x-real-ip", "ei-osoite".parse().unwrap());
        assert_eq!(client_ip(&h), None);
    }
}
