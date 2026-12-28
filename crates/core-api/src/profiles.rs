//! Profiilit, profiilin valinta ja PIN-koodit.
//!
//! Authentik tunnistaa tilin, sovellus hallitsee profiileja. Pääprofiiliin
//! pääsee vain PIN-koodilla, ja aktiivinen profiili on palvelimen tila
//! (istuntorivi), ei selaimen muistia.

use axum::{
    Json,
    extract::{Path, State},
};
use serde::Deserialize;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    auth::session::{Auth, clear_active_profile, ensure_jf_user, refresh_jf_session, revoke_jf_token},
    avatar,
    db::{self, Profile},
    error::{AppError, AppResult},
    jellyfin::profile::PolicySpec,
    pin,
    state::AppState,
};

/// beta.45: `oma` = profiilin oma teema (korostusväri ja pohja taulussa `profile_ilme`, ks. `ilme.rs`).
/// beta.47: kahdeksan maisemateemaa (Deplexin demojulisteiden paletit; tyylit app.css, tools/teemat/maisemat.py).
pub const THEMES: [&str; 13] = [
    "yo", "kaamos", "ruska", "valo", "oma", "pitkayo", "porotie", "lasisatama", "juhannus", "kupari", "revontulet",
    "yojuna", "tundra",
];
const MAX_PROFILES: usize = 12;

fn valid_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

fn valid_rating(r: &str) -> bool {
    crate::jellyfin::FINNISH_LEVELS.contains(&r)
}

pub async fn me_json(state: &AppState, auth: &Auth) -> AppResult<Value> {
    // beta.52: kioskissa ei mitään tilin tietoja (television edessä voi olla kuka tahansa).
    if auth.kioski.on() {
        return Ok(json!({
            "kioski": true,
            "vieras": false,
            "kind": auth.session.kind,
            "account": { "name": null, "isAdmin": false },
            "profile": null,
            "engine": state.jf.status().await,
        }));
    }
    let owner = db::owner_profile(&state.db, auth.account.id).await?;
    let profile = match &auth.profile {
        Some(p) => {
            let mut v = avatar::profile_json(p, avatar::versions(state, auth.account.id).await.get(&p.id).copied());
            v["appearance"] = crate::ilme::hae(&state.db, p.id).await.json();
            // beta.58: asetusten "Face ID ja sormenjälki" -kohta näkyy vain PIN-profiileille.
            v["hasPin"] = json!(p.has_pin());
            Some(v)
        }
        None => None,
    };
    Ok(json!({
        "account": { "name": auth.account.display_name, "isAdmin": auth.is_admin(), "authKind": auth.account.auth_kind, "email": auth.account.email },
        "csrf": auth.session.csrf_token,
        "kind": auth.session.kind,
        "profile": profile,
        "ownerHasPin": owner.as_ref().is_some_and(Profile::has_pin),
        // 0.37.0: ylläpidon pakottama ulkoasu ja asennettujen ulkoasupakettien manifestit.
        "skins": crate::ulkoasut::me_json(),
        // 0.38.0: tekoäly (asennettu, profiilin valinta, merkityshaku käytössä).
        "ai": crate::tekoaly::me_json(state, auth.profile.as_ref().map(|p| p.id)).await,
        // 0.39.0: kielimalli (lisätieto, vinkit), profiilin oikeudet ja pilvipalvelun hyväksyntä.
        "aiChat": crate::kielimalli::me_json(state, auth.profile.as_ref()).await,
        "ownerId": owner.as_ref().map(|p| p.id),
        "authFresh": auth.auth_is_fresh(),
        "reauthFresh": auth.reauth_is_fresh(),
        "pinFresh": auth.pin_is_fresh(),
        "engine": state.jf.status().await,
        "kioski": false,
        "vieras": auth.kioski.vieras,
        "vierasIdleMinutes": auth.kioski.vieras.then(|| state.cfg.kioski_vieras_idle.as_secs() / 60),
        // 1.10: Kuvat-osio (käytössä, tilillä avain, näkyykö tälle profiilille).
        "kuvat": crate::kuvat::me_tila(state, auth).await,
    }))
}

pub async fn me(State(state): State<AppState>, auth: Auth) -> AppResult<Json<Value>> {
    Ok(Json(me_json(&state, &auth).await?))
}

pub async fn list(State(state): State<AppState>, auth: Auth) -> AppResult<Json<Value>> {
    let profiles = db::list_profiles(&state.db, auth.account.id).await?;
    let avatars = avatar::versions(&state, auth.account.id).await;
    let avaimelliset = crate::avain::profiilit_joilla_avain(&state, auth.account.id).await;
    let now = OffsetDateTime::now_utc();
    let out: Vec<Value> = profiles
        .iter()
        .map(|p| {
            let mut v = avatar::profile_json(p, avatars.get(&p.id).copied());
            v["hasPin"] = json!(p.has_pin());
            // beta.58: "Avaa Face ID:llä / sormenjäljellä" (vain selaimessa ja vain PIN-profiileille).
            v["hasPasskey"] = json!(!auth.is_device() && p.has_pin() && avaimelliset.contains(&p.id));
            v["locked"] = json!(pin::is_locked(p.pin_locked_until, now));
            v
        })
        .collect();
    // beta.44: lapsiprofiilin pelitila (vain lapsille; muut näkevät kaikki pelit).
    let mut out = out;
    for (v, p) in out.iter_mut().zip(profiles.iter()) {
        if p.kind == "child" {
            v["games"] = json!(crate::pelit::tila_nimi(&state.db, p.id).await);
        }
    }
    Ok(Json(json!({ "profiles": out })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct SelectBody {
    profile_id: Uuid,
    pin: Option<String>,
    /// beta.58: pääsyavain PIN-koodin sijaan.
    avain: Option<crate::avain::Vahvistus>,
}

/// Tarkistaa PIN-koodin rivilukon alla ja päivittää yrityslaskurin.
async fn verify_pin_locked(state: &AppState, account_id: Uuid, profile_id: Uuid, pin_code: &str) -> AppResult<()> {
    let mut tx = state.db.begin().await?;
    let p = db::lock_profile(&mut tx, account_id, profile_id).await?.ok_or(AppError::NotFound)?;
    let now = OffsetDateTime::now_utc();
    if let Some(until) = p.pin_locked_until.filter(|u| *u > now) {
        return Err(AppError::Locked { until });
    }
    let Some(hash) = p.pin_hash.clone() else {
        return Ok(());
    };
    if !pin::is_valid_pin(pin_code) {
        return Err(AppError::BadRequest("PIN on 4–6 numeroa".into()));
    }
    let pepper = state.cfg.pin_pepper.clone();
    let code = pin_code.to_string();
    let ok = tokio::task::spawn_blocking(move || pin::verify_pin(&pepper, &code, &hash))
        .await
        .map_err(|e| AppError::Internal(e.into()))??;
    if ok {
        db::reset_pin_failures(&mut tx, profile_id).await?;
        tx.commit().await?;
        return Ok(());
    }
    let failed = p.failed_pin_attempts + 1;
    if failed >= pin::MAX_ATTEMPTS {
        let until = now + pin::lock_duration(p.lockout_count);
        db::record_pin_failure(&mut tx, profile_id, 0, Some(until), p.lockout_count + 1).await?;
        tx.commit().await?;
        db::audit(&state.db, Some(account_id), Some(profile_id), "pin_lock", json!({ "until": until.unix_timestamp() })).await;
        tracing::warn!(profiili = %profile_id, "PIN lukittu liian monen väärän yrityksen jälkeen");
        return Err(AppError::Locked { until });
    }
    db::record_pin_failure(&mut tx, profile_id, failed, None, p.lockout_count).await?;
    tx.commit().await?;
    Err(AppError::WrongPin { remaining: pin::MAX_ATTEMPTS - failed })
}

pub async fn select(State(state): State<AppState>, auth: Auth, Json(body): Json<SelectBody>) -> AppResult<Json<Value>> {
    let target = db::get_profile(&state.db, auth.account.id, body.profile_id).await?.ok_or(AppError::NotFound)?;
    let now = OffsetDateTime::now_utc();
    let mut pin_verified = None;

    if target.has_pin() {
        // beta.58: pääsyavain (Face ID, sormenjälki) käy PIN-koodin sijaan.
        if let Some(a) = &body.avain {
            crate::avain::tarkista_avaus(&state, &auth, target.id, a).await?;
        } else {
            let code = body.pin.as_deref().ok_or(AppError::PinRequired)?;
            verify_pin_locked(&state, auth.account.id, target.id, code).await?;
        }
        pin_verified = Some(now);
    } else if target.is_owner() {
        // Ensimmäinen kirjautuminen: PIN asetetaan heti. Ilman tuoretta
        // kirjautumista PIN-kooditonta pääprofiilia ei avata.
        if !auth.auth_is_fresh() {
            return Err(AppError::ReauthRequired);
        }
        pin_verified = Some(now);
    }

    // Edellisen profiilin Jellyfin-tunniste pois. beta.31: profiilin vaihto lukitsee yksityiset kanavat.
    state.omat.lukitse(auth.session.id);
    revoke_jf_token(&state, auth.session.id, auth.session.jf_token.clone(), auth.session.jf_device_id.clone());
    db::set_session_profile(&state.db, auth.session.id, Some(target.id), pin_verified, None, None).await?;
    state.cache.invalidate(auth.session.id);
    if let Err(e) = refresh_jf_session(&state, auth.session.id, &target).await {
        // Profiili aukeaa silti; mediapyynnöt yrittävät uudelleen, kun moottori vastaa.
        tracing::warn!(virhe = %e, "Jellyfin-tunnistetta ei saatu profiilin valinnassa");
    }
    db::audit(&state.db, Some(auth.account.id), Some(target.id), "profile_select", json!({})).await;

    let mut fresh = auth.clone();
    fresh.profile = Some(target);
    fresh.session.pin_verified_at = pin_verified;
    Ok(Json(me_json(&state, &fresh).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct VerifyBody {
    pin: Option<String>,
    /// beta.58: pääsyavain PIN-koodin sijaan.
    avain: Option<crate::avain::Vahvistus>,
}

/// Aktiivisen profiilin PIN-koodin uusi vahvistus (profiilien hallinta vaatii
/// tuoreen PIN-koodin). Ei vaihda profiilia eikä Jellyfin-tunnistetta, joten
/// käynnissä oleva toisto ei katkea.
pub async fn verify(State(state): State<AppState>, auth: Auth, Json(body): Json<VerifyBody>) -> AppResult<Json<Value>> {
    let p = auth.profile.clone().ok_or(AppError::ProfileRequired)?;
    if !p.has_pin() {
        return Err(AppError::BadRequest("profiililla ei ole PIN-koodia".into()));
    }
    match (&body.avain, &body.pin) {
        (Some(a), _) => crate::avain::tarkista_avaus(&state, &auth, p.id, a).await?,
        (None, Some(pin)) => verify_pin_locked(&state, auth.account.id, p.id, pin).await?,
        (None, None) => return Err(AppError::PinRequired),
    }
    let now = OffsetDateTime::now_utc();
    db::set_pin_verified(&state.db, auth.session.id, now).await?;
    db::audit(&state.db, Some(auth.account.id), Some(p.id), "pin_verify", json!({})).await;
    let mut fresh = auth.clone();
    fresh.session.pin_verified_at = Some(now);
    Ok(Json(me_json(&state, &fresh).await?))
}

pub async fn deselect(State(state): State<AppState>, auth: Auth) -> AppResult<Json<Value>> {
    clear_active_profile(&state, &auth.session).await?;
    let mut fresh = auth.clone();
    fresh.profile = None;
    fresh.session.pin_verified_at = None;
    Ok(Json(me_json(&state, &fresh).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct PinBody {
    pin: Option<String>,
}

/// PIN-koodin asetus tai vaihto. Pääprofiilille: PIN syötetty äskettäin tai
/// tuore Authentik-kirjautuminen (unohtunut PIN, lukitus). Muille profiileille:
/// pääprofiili auki ja PIN syötetty äskettäin.
pub async fn set_pin(
    State(state): State<AppState>,
    auth: Auth,
    Path(profile_id): Path<Uuid>,
    Json(body): Json<PinBody>,
) -> AppResult<Json<Value>> {
    let target = db::get_profile(&state.db, auth.account.id, profile_id).await?.ok_or(AppError::NotFound)?;
    let active_owner_fresh = auth.profile.as_ref().is_some_and(|p| p.is_owner()) && auth.pin_is_fresh();

    if target.is_owner() {
        // Ensimmäinen PIN: tuore kirjautuminen riittää. Olemassa olevan PIN-koodin
        // ohittaminen vaatii erikseen pyydetyn uuden kirjautumisen (MFA uudelleen).
        let allowed = active_owner_fresh
            || (target.has_pin() && auth.reauth_is_fresh())
            || (!target.has_pin() && auth.auth_is_fresh());
        if !allowed {
            return Err(AppError::ReauthRequired);
        }
    } else if !active_owner_fresh {
        return Err(AppError::PinRequired);
    }

    let hash = match body.pin.as_deref() {
        Some(code) => {
            if !pin::is_valid_pin(code) {
                return Err(AppError::BadRequest("PIN on 4–6 numeroa".into()));
            }
            let pepper = state.cfg.pin_pepper.clone();
            let code = code.to_string();
            Some(
                tokio::task::spawn_blocking(move || pin::hash_pin(&pepper, &code))
                    .await
                    .map_err(|e| AppError::Internal(e.into()))??,
            )
        }
        None if target.is_owner() => return Err(AppError::BadRequest("pääprofiililla on aina PIN".into())),
        None => None,
    };
    db::set_pin(&state.db, target.id, hash.as_deref()).await?;
    db::audit(&state.db, Some(auth.account.id), Some(target.id), "pin_set", json!({ "removed": hash.is_none() })).await;

    let mut fresh = auth.clone();
    if target.is_owner() {
        // Pääprofiili aukeaa saman tien: PIN on juuri syötetty.
        db::set_session_profile(&state.db, auth.session.id, Some(target.id), Some(OffsetDateTime::now_utc()), None, None).await?;
        state.cache.invalidate(auth.session.id);
        if auth.profile.as_ref().map(|p| p.id) != Some(target.id) {
            revoke_jf_token(&state, auth.session.id, auth.session.jf_token.clone(), auth.session.jf_device_id.clone());
        }
        let refreshed = db::get_profile(&state.db, auth.account.id, target.id).await?;
        if let Some(p) = &refreshed {
            if let Err(e) = refresh_jf_session(&state, auth.session.id, p).await {
                tracing::warn!(virhe = %e, "Jellyfin-tunnistetta ei saatu PIN-koodin asetuksen jälkeen");
            }
        }
        fresh.profile = refreshed;
        fresh.session.pin_verified_at = Some(OffsetDateTime::now_utc());
    }
    Ok(Json(me_json(&state, &fresh).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct ProfileBody {
    name: String,
    kind: Option<String>,
    avatar_color: Option<String>,
    max_rating: Option<String>,
    #[serde(default)]
    allowed_libraries: Vec<String>,
    /// Suora TV: null = profiilityypin oletus (lapsille pois, muille päällä).
    live_tv: Option<bool>,
    /// beta.44 (P-PELI2): lapsiprofiilin pelirivit `yes` / `no` / `age` (iän mukaan). Puuttuu = ennallaan (oletus `age`).
    games: Option<String>,
}

/// Kirjastovalinnan tarkistus. 0.9.0: `none` = aikuinen ilman yhtään kirjastoa (tyhjä lista tarkoittaa kaikkia);
/// lapselle `none` on sama kuin tyhjä. Palauttaa tallennettavan listan.
async fn validate_libraries(state: &AppState, kind: &str, ids: &[String]) -> AppResult<Vec<String>> {
    use crate::kirjastot::EI_MITAAN;
    let mut ids: Vec<String> = ids.to_vec();
    ids.dedup();
    if ids.iter().any(|x| x == EI_MITAAN) {
        if ids.len() > 1 {
            ids.retain(|x| x != EI_MITAAN);
        } else {
            return Ok(if kind == "child" { Vec::new() } else { ids });
        }
    }
    if ids.is_empty() {
        return Ok(ids);
    }
    let folders = state.jf.virtual_folders().await?;
    let known: Vec<&str> = folders.iter().filter_map(|f| f["ItemId"].as_str()).collect();
    if let Some(bad) = ids.iter().find(|id| !known.contains(&id.as_str())) {
        return Err(AppError::BadRequest(format!("tuntematon kirjasto {bad}")));
    }
    Ok(ids)
}

pub async fn create(State(state): State<AppState>, auth: Auth, Json(b): Json<ProfileBody>) -> AppResult<Json<Value>> {
    auth.require_owner_fresh()?;
    let existing = db::list_profiles(&state.db, auth.account.id).await?;
    if existing.len() >= MAX_PROFILES {
        return Err(AppError::Conflict("profiileja on jo enimmäismäärä"));
    }
    let name = b.name.trim();
    if name.is_empty() || name.chars().count() > 40 {
        return Err(AppError::BadRequest("nimi on 1–40 merkkiä".into()));
    }
    let kind = b.kind.as_deref().unwrap_or("adult");
    if !matches!(kind, "adult" | "child") {
        return Err(AppError::BadRequest("profiilin tyyppi on adult tai child".into()));
    }
    let color = b.avatar_color.as_deref().unwrap_or("#5b8def");
    if !valid_color(color) {
        return Err(AppError::BadRequest("väri muodossa #rrggbb".into()));
    }
    let rating = match (kind, b.max_rating.as_deref()) {
        ("child", None) => Some("7"),
        (_, Some(r)) if valid_rating(r) => Some(r),
        (_, Some(_)) => return Err(AppError::BadRequest("ikäraja on S, 7, 12, 16 tai 18".into())),
        (_, None) => None,
    };
    let libraries = validate_libraries(&state, kind, &b.allowed_libraries).await?;
    let p = db::insert_profile(
        &state.db,
        auth.account.id,
        db::NewProfile {
            name,
            kind,
            avatar_color: color,
            max_rating: rating,
            allowed_libraries: &libraries,
            live_tv: b.live_tv,
        },
    )
    .await?;
    if let Err(e) = ensure_jf_user(&state, &p).await {
        tracing::warn!(virhe = %e, "Jellyfin-käyttäjä luodaan myöhemmin");
    }
    let mut out = avatar::profile_json(&p, None);
    if kind == "child" {
        if let Some(g) = b.games.as_deref() {
            crate::pelit::aseta_tila(&state.db, p.id, g).await?;
        }
        out["games"] = json!(crate::pelit::tila_nimi(&state.db, p.id).await);
    }
    db::audit(&state.db, Some(auth.account.id), Some(p.id), "profile_create", json!({ "kind": kind })).await;
    Ok(Json(out))
}

pub async fn update(
    State(state): State<AppState>,
    auth: Auth,
    Path(profile_id): Path<Uuid>,
    Json(b): Json<ProfileBody>,
) -> AppResult<Json<Value>> {
    auth.require_owner_fresh()?;
    let p = db::get_profile(&state.db, auth.account.id, profile_id).await?.ok_or(AppError::NotFound)?;
    let name = b.name.trim();
    if name.is_empty() || name.chars().count() > 40 {
        return Err(AppError::BadRequest("nimi on 1–40 merkkiä".into()));
    }
    let color = b.avatar_color.as_deref().unwrap_or(&p.avatar_color).to_string();
    if !valid_color(&color) {
        return Err(AppError::BadRequest("väri muodossa #rrggbb".into()));
    }
    let rating = if p.is_owner() {
        None
    } else {
        match b.max_rating.as_deref() {
            Some(r) if valid_rating(r) => Some(r),
            Some(_) => return Err(AppError::BadRequest("ikäraja on S, 7, 12, 16 tai 18".into())),
            None if p.kind == "child" => Some("7"),
            None => None,
        }
    };
    // Pääprofiilin kirjastot päättää palvelimen ylläpito (Ylläpito → Kirjastot), ei profiilin omistaja.
    let libraries = if p.is_owner() { p.allowed_libraries.clone() } else { validate_libraries(&state, &p.kind, &b.allowed_libraries).await? };
    db::update_profile(
        &state.db,
        p.id,
        db::ProfileUpdate {
            name,
            avatar_color: &color,
            max_rating: rating,
            allowed_libraries: &libraries,
            // Pääprofiilin suora TV on aina oletus (päällä).
            live_tv: if p.is_owner() { None } else { b.live_tv },
        },
    )
    .await?;
    let updated = db::get_profile(&state.db, auth.account.id, p.id).await?.ok_or(AppError::NotFound)?;
    if let Some(uid) = &updated.jf_user_id {
        let ratings = state.jf.ratings().await;
        let nakyvyys = crate::kirjastot::lue(&state).await?;
        state.jf.apply_policy(uid, &PolicySpec::from_profile(&updated, &ratings, &nakyvyys)).await?;
    }
    // beta.43.2 (T3): ikärajan muutos astuu kuvareitillä voimaan heti, ei vasta välimuistin vanhennuttua.
    state.cache.forget_profile(p.id);
    state.nakymat.unohda(p.id);
    let mut games = Value::Null;
    if updated.kind == "child" {
        if let Some(g) = b.games.as_deref() {
            crate::pelit::aseta_tila(&state.db, p.id, g).await?;
        }
        games = json!(crate::pelit::tila_nimi(&state.db, p.id).await);
    }
    db::audit(&state.db, Some(auth.account.id), Some(p.id), "profile_update", json!({ "liveTv": updated.live_tv, "games": games })).await;
    let version = avatar::versions(&state, auth.account.id).await.get(&updated.id).copied();
    let mut out = avatar::profile_json(&updated, version);
    if !games.is_null() {
        out["games"] = games;
    }
    Ok(Json(out))
}

pub async fn delete(State(state): State<AppState>, auth: Auth, Path(profile_id): Path<Uuid>) -> AppResult<Json<Value>> {
    auth.require_owner_fresh()?;
    let p = db::get_profile(&state.db, auth.account.id, profile_id).await?.ok_or(AppError::NotFound)?;
    if p.is_owner() {
        return Err(AppError::Conflict("pääprofiilia ei voi poistaa"));
    }
    for s in db::sessions_with_profile(&state.db, p.id).await? {
        state.cache.invalidate(s.id);
        revoke_jf_token(&state, s.id, s.jf_token, s.jf_device_id);
    }
    crate::yksityinen::poista_profiililta(&state, p.id).await;
    if let Some(uid) = &p.jf_user_id {
        if let Err(e) = state.jf.delete_user(uid).await {
            tracing::warn!(virhe = %e, "Jellyfin-käyttäjän poisto epäonnistui; poistetaan profiili silti");
        }
    }
    db::delete_profile(&state.db, auth.account.id, p.id).await?;
    db::audit(&state.db, Some(auth.account.id), Some(p.id), "profile_delete", json!({})).await;
    Ok(Json(json!({ "deleted": p.id })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct PrefsBody {
    theme: Option<String>,
    subtitle_size: Option<String>,
    /// beta.45: ulkoasu (korostus, pohja, tekstin koko, tiheys); vain annetut kentät muuttuvat.
    appearance: Option<crate::ilme::IlmeBody>,
}

/// Profiilin omat asetukset (teema, tekstityksen koko). Ei vaadi PIN-koodia.
pub async fn prefs(State(state): State<AppState>, auth: Auth, Json(b): Json<PrefsBody>) -> AppResult<Json<Value>> {
    let p = auth.profile.clone().ok_or(AppError::ProfileRequired)?;
    let theme = b.theme.unwrap_or_else(|| p.theme.clone());
    if !THEMES.contains(&theme.as_str()) {
        return Err(AppError::BadRequest("tuntematon teema".into()));
    }
    let size = b.subtitle_size.unwrap_or_else(|| p.subtitle_size.clone());
    if !matches!(size.as_str(), "s" | "m" | "l" | "xl") {
        return Err(AppError::BadRequest("tekstityksen koko s, m, l tai xl".into()));
    }
    // Ulkoasu tarkistetaan ennen yhtäkään kirjoitusta, jotta virheellinen pyyntö ei muuta mitään.
    let ilme = match &b.appearance {
        Some(a) => Some(crate::ilme::yhdista(&crate::ilme::hae(&state.db, p.id).await, a)?),
        None => None,
    };
    db::update_prefs(&state.db, p.id, &theme, &size).await?;
    if let Some(i) = &ilme {
        crate::ilme::tallenna(&state.db, p.id, i).await?;
    }
    let mut fresh = auth.clone();
    fresh.profile = db::get_profile(&state.db, auth.account.id, p.id).await?;
    Ok(Json(me_json(&state, &fresh).await?))
}

/// Yhdistettyjen kirjastojen siirto profiileille: vanhan kirjaston valinta korvautuu
/// kirjastolla, johon sen kansiot siirtyivät (esim. lapsen "Elokuvat suomeksi" →
/// "Elokuvat", päätös 20.10.2026). Ikärajat rajaavat lapsen näkymää kuten ennenkin.
pub async fn apply_library_moves(state: &AppState) {
    let moves = state.jf.take_library_moves().await;
    if moves.is_empty() {
        return;
    }
    let folders = match state.jf.virtual_folders().await {
        Ok(f) => f,
        Err(e) => {
            tracing::warn!(virhe = %e, "kirjastojen siirto profiileille ei onnistunut");
            return;
        }
    };
    for m in &moves {
        let Some(to_id) = folders
            .iter()
            .find(|f| f["Name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&m.to_name)))
            .and_then(|f| f["ItemId"].as_str())
        else {
            tracing::warn!(kirjasto = %m.to_name, "yhdistetyn kirjaston kohdetta ei löytynyt");
            continue;
        };
        match db::replace_library(&state.db, &m.from_id, to_id).await {
            Ok(n) => tracing::info!(vanha = %m.from_name, uusi = %m.to_name, profiileja = n, "profiilien kirjastovalinnat siirretty"),
            Err(e) => tracing::warn!(virhe = %e, vanha = %m.from_name, "profiilien kirjastovalintoja ei voitu siirtää"),
        }
    }
}

/// Päivittää kaikkien profiilien Jellyfin-käyttäjäpolitiikat. Ajetaan, kun moottori on
/// valmis: uuden version rajaukset (esim. suora TV 19.10.2026) koskevat silloin myös
/// aiemmin luotuja profiileja. Virhe yhdessä profiilissa ei estä muita.
pub async fn sync_policies(state: &AppState) {
    let profiles = match db::profiles_with_jellyfin(&state.db).await {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!(virhe = %e, "profiilien politiikkoja ei voitu lukea");
            return;
        }
    };
    // Ilman näkyvyystietoa ei kirjoiteta mitään: oletus antaisi kaikki kirjastot kaikille.
    let nakyvyys = match crate::kirjastot::lue(state).await {
        Ok(n) => n,
        Err(e) => {
            tracing::warn!(virhe = %e, "kirjastojen näkyvyyttä ei voitu lukea, politiikat ennallaan");
            return;
        }
    };
    let ratings = state.jf.ratings().await;
    let mut ok = 0;
    for p in &profiles {
        let Some(uid) = &p.jf_user_id else { continue };
        match state.jf.apply_policy(uid, &PolicySpec::from_profile(p, &ratings, &nakyvyys)).await {
            Ok(()) => ok += 1,
            Err(e) => tracing::warn!(profiili = %p.id, virhe = %e, "Jellyfin-politiikan päivitys epäonnistui"),
        }
    }
    crate::yksityinen::synkronoi(state, &nakyvyys).await;
    tracing::info!(profiileja = profiles.len(), paivitetty = ok, "Jellyfin-käyttäjien politiikat ajan tasalla");
}
