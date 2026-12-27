//! Istunnot: eväste, CSRF-suoja ja pyyntöjen tunnistus.
//!
//! Kaksi tunnistetapaa (beta.10): selain lähettää evästeen (ja CSRF-tarkisteen
//! kirjoittaessaan), laite (televisio) otsakkeen `Authorization: Bearer`. Tunnisteet
//! eivät käy ristiin: eväste kelpaa vain selainistunnolle ja Bearer vain laitteen
//! istunnolle. Bearer ei tarvitse CSRF-suojaa, koska selain ei lisää sitä itsestään.

use axum::{
    extract::FromRequestParts,
    http::{HeaderMap, HeaderValue, Method, request::Parts},
};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    crypto,
    db::{self, Account, Profile, Session},
    error::{AppError, AppResult},
    jellyfin::{JfError, UserCtx, profile::PolicySpec},
    state::AppState,
};

/// Evästeiden perusnimet. https-asennuksessa nimen eteen tulee `__Host-` ja lippu `Secure`
/// (selain sitoo evästeen tähän verkkotunnukseen ja TLS:ään). http-asennuksessa (pelkkä kotiverkko,
/// `DEPLEX_PUBLIC_URL` alkaa `http://`) selain hylkäisi `__Host-`/`Secure`-evästeen, joten silloin
/// käytetään paljasta nimeä — ydin varoittaa tästä käynnistyksessä ja velho asennuksessa.
pub const SESSION_COOKIE: &str = "media_session";
pub const OIDC_COOKIE: &str = "media_oidc";
pub const CSRF_HEADER: &str = "x-csrf-token";

/// Pyynnön tunniste: selaimen eväste tai laitteen Bearer.
#[derive(Clone, Copy)]
pub enum Credential<'a> {
    Cookie(&'a str),
    Bearer(&'a str),
}

impl<'a> Credential<'a> {
    /// Bearer ensin (selain ei lähetä sitä itsestään), muuten eväste.
    pub fn from_headers(headers: &'a HeaderMap) -> Option<Self> {
        if let Some(v) = headers.get(axum::http::header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
            let v = v.trim();
            if v.len() > 7 && v[..7].eq_ignore_ascii_case("bearer ") {
                let t = v[7..].trim();
                if !t.is_empty() && t.len() <= 256 {
                    return Some(Credential::Bearer(t));
                }
            }
        }
        cookie_value(headers, SESSION_COOKIE).map(Credential::Cookie)
    }

    pub fn token(&self) -> &'a str {
        match self {
            Credential::Cookie(t) | Credential::Bearer(t) => t,
        }
    }

    /// Istunnon tyyppi, jolle tämä tunniste kelpaa.
    pub fn kind(&self) -> &'static str {
        match self {
            Credential::Cookie(_) => db::KIND_BROWSER,
            Credential::Bearer(_) => db::KIND_DEVICE,
        }
    }

    pub fn hash(&self) -> Vec<u8> {
        crypto::sha256(self.token().as_bytes())
    }

    /// Välimuistin avain: tyyppi mukana, jotta välimuisti ei ohita tyyppitarkistusta.
    pub fn cache_key(&self) -> Vec<u8> {
        let mut k = Vec::with_capacity(33);
        k.push(if matches!(self, Credential::Bearer(_)) { b'L' } else { b'S' });
        k.extend(self.hash());
        k
    }
}

/// Pääprofiilin hallinta vaatii PIN-koodin viimeisen 15 minuutin ajalta.
pub const PIN_FRESH: time::Duration = time::Duration::minutes(15);
/// Pääprofiili on auki enintään näin kauan yhdellä PIN-koodin syötöllä.
pub const OWNER_MAX_OPEN: time::Duration = time::Duration::hours(12);
/// "Tuore kirjautuminen" lukituksen avaamiseen ja palvelimen ylläpitoon.
pub const AUTH_FRESH: time::Duration = time::Duration::minutes(10);

pub fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    // Hyväksytään kumpikin kirjoitusasu, jotta https↔http-vaihto ei jätä vanhaa evästettä roikkumaan.
    let secure_name = format!("__Host-{name}");
    raw_cookie_value(headers, &secure_name).or_else(|| raw_cookie_value(headers, name))
}

fn raw_cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(axum::http::header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .map(str::trim)
        .find_map(|kv| kv.strip_prefix(name).and_then(|rest| rest.strip_prefix('=')))
}

pub fn set_cookie(name: &str, value: &str, max_age_secs: i64, secure: bool) -> HeaderValue {
    let s = if secure {
        format!("__Host-{name}={value}; Path=/; HttpOnly; Secure; SameSite=Lax; Max-Age={max_age_secs}")
    } else {
        format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age_secs}")
    };
    HeaderValue::from_str(&s).expect("evästeen arvo on ASCIIa")
}

pub fn clear_cookie(name: &str, secure: bool) -> HeaderValue {
    set_cookie(name, "", 0, secure)
}

/// Kirjautunut pyyntö. Profiili voi vielä puuttua (profiilivalinta).
#[derive(Clone)]
pub struct Auth {
    pub session: Session,
    pub account: Account,
    pub profile: Option<Profile>,
    /// beta.52: laitteen kioskitila (selaimella aina oletus).
    pub kioski: crate::kioski::Tila,
}

impl Auth {
    pub fn is_admin(&self) -> bool {
        self.account.roles.iter().any(|r| r == "admin")
    }

    /// Kuuluuko tili Authentikin ryhmään (vain asetuksissa mainitut ryhmät tallennetaan).
    pub fn in_group(&self, group: &str) -> bool {
        self.account.roles.iter().any(|r| r.strip_prefix("ryhma:") == Some(group))
    }

    /// Laitteen istunto ei ole koskaan "tuore": laitteella ei voi ohittaa PIN-koodia,
    /// hyväksyä toista laitetta eikä tehdä ylläpitoa. Ne vaativat Authentik-kirjautumisen
    /// selaimessa.
    pub fn auth_is_fresh(&self) -> bool {
        !self.session.is_device() && OffsetDateTime::now_utc() - self.session.auth_time < AUTH_FRESH
    }

    pub fn is_device(&self) -> bool {
        self.session.is_device()
    }

    /// Tuore kirjautuminen, joka pyydettiin nimenomaan uudelleen (prompt=login).
    /// Vaaditaan olemassa olevan PIN-koodin ohittamiseen (unohtunut PIN, lukitus).
    pub fn reauth_is_fresh(&self) -> bool {
        self.session.via_reauth && self.auth_is_fresh()
    }

    pub fn pin_is_fresh(&self) -> bool {
        self.session.pin_verified_at.is_some_and(|t| OffsetDateTime::now_utc() - t < PIN_FRESH)
    }

    /// Pääprofiili auki ja PIN syötetty äskettäin.
    pub fn require_owner_fresh(&self) -> AppResult<&Profile> {
        match &self.profile {
            Some(p) if p.is_owner() && self.pin_is_fresh() => Ok(p),
            Some(p) if p.is_owner() => Err(AppError::PinRequired),
            _ => Err(AppError::Forbidden("vain pääprofiili voi hallita profiileja")),
        }
    }
}

fn check_csrf(parts: &Parts, session: &Session, state: &AppState) -> AppResult<()> {
    let sent = parts.headers.get(CSRF_HEADER).and_then(|v| v.to_str().ok()).unwrap_or("");
    if !crypto::ct_eq(sent.as_bytes(), session.csrf_token.as_bytes()) {
        return Err(AppError::Forbidden("CSRF-tarkiste puuttuu tai on väärä"));
    }
    if let Some(origin) = parts.headers.get(axum::http::header::ORIGIN).and_then(|v| v.to_str().ok()) {
        if !state.origin_ok(origin, &parts.headers) {
            return Err(AppError::Forbidden("väärä origin"));
        }
    }
    if parts.headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) == Some("cross-site") {
        return Err(AppError::Forbidden("ristisivuinen pyyntö"));
    }
    Ok(())
}

impl FromRequestParts<AppState> for Auth {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let cred = Credential::from_headers(&parts.headers).ok_or(AppError::Unauthorized)?;
        let (session, account) = db::find_session(&state.db, &cred.hash()).await?.ok_or(AppError::Unauthorized)?;
        if session.kind != cred.kind() {
            // Eväste laitteen istuntoon tai Bearer selaimen istuntoon: ei kelpaa.
            tracing::warn!(istunto = %session.id, "tunniste väärää tyyppiä");
            return Err(AppError::Unauthorized);
        }
        let now = OffsetDateTime::now_utc();
        // beta.52: kioskitila ja vierasistunto (vain laitteille; ajonaikainen kysely).
        let kioski = if session.is_device() { crate::kioski::tila(&state.db, session.id).await? } else { Default::default() };

        let idle = if kioski.vieras {
            state.cfg.kioski_vieras_idle
        } else if session.is_device() {
            state.cfg.device_idle
        } else {
            state.cfg.session_idle
        };
        if now - session.last_seen_at > idle {
            end_session(state, session.id).await;
            return Err(AppError::Unauthorized);
        }
        if !session.is_device() && !matches!(parts.method, Method::GET | Method::HEAD | Method::OPTIONS) {
            check_csrf(parts, &session, state)?;
        }
        if now - session.last_seen_at > time::Duration::minutes(5) {
            let db = state.db.clone();
            let id = session.id;
            tokio::spawn(async move {
                let _ = db::touch_session(&db, id).await;
            });
        }

        let mut profile = None;
        if let Some(kp) = kioski.profiili {
            // Kioskissa vain suora TV: polku tarkistetaan ennen kuin pyyntö pääsee käsittelijälle.
            let path = parts.extensions.get::<axum::extract::OriginalUri>().map_or_else(|| parts.uri.path(), |u| u.0.path());
            let etatoisto = parts.headers.contains_key(crate::etatoisto::HEADER) && crate::kioski::sallittu_etatoistolle(&parts.method, path);
            if !crate::kioski::sallittu(&parts.method, path) && !etatoisto {
                return Err(AppError::Forbidden("kioskitila: vain suora TV"));
            }
            // Profiili ei lukitu tyhjäkäynnillä (ei PIN-koodia kioskissa); profiilin poisto päättää istunnon.
            let p = db::get_profile(&state.db, account.id, kp).await?.ok_or(AppError::Unauthorized)?;
            state.cache.remember_token(cred.cache_key(), session.id);
            // beta.69: Live-tilanne (käyttäjiä ja laitteita paikalla; vain määrä näkyy).
            state.live.nahty(account.id, session.id);
            return Ok(Auth { session, account, profile: Some(p), kioski });
        }
        if let Some(pid) = session.active_profile_id {
            if let Some(p) = db::get_profile(&state.db, account.id, pid).await? {
                // Pääprofiili lukittuu tyhjäkäynnin jälkeen (katselu pitää sen auki,
                // koska toistoraportit päivittävät istunnon) ja viimeistään
                // OWNER_MAX_OPEN PIN-koodin syöttämisen jälkeen.
                let owner_expired = p.is_owner()
                    && (now - session.last_seen_at > state.cfg.owner_idle
                        || session.pin_verified_at.is_none_or(|t| now - t > OWNER_MAX_OPEN));
                if owner_expired {
                    // Takaisin profiilivalintaan.
                    clear_active_profile(state, &session).await?;
                } else {
                    profile = Some(p);
                }
            }
        }
        state.cache.remember_token(cred.cache_key(), session.id);
        state.live.nahty(account.id, session.id);
        Ok(Auth { session, account, profile, kioski })
    }
}

/// Kirjautunut pyyntö, jolla on aktiivinen profiili ja Jellyfin-tunniste.
#[derive(Clone)]
pub struct Viewer {
    pub auth: Auth,
    pub profile: Profile,
    pub jf: UserCtx,
    /// beta.23: Media TV toistaa pyytäjän profiililla (`X-Media-Etatoisto`). Striimin
    /// allekirjoitus sidotaan etätoistoon, ja Jellyfin-tunnistetta ei uusita istuntoon.
    pub etatoisto: Option<Uuid>,
    /// 0.9.0: yksityinen tila (`X-Deplex-Yksityinen: 1`): `jf` on profiilin yksityisten kirjastojen käyttäjä.
    pub yksityinen: bool,
}

impl FromRequestParts<AppState> for Viewer {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let auth = Auth::from_request_parts(parts, state).await?;
        if let Some(h) = parts.headers.get(crate::etatoisto::HEADER) {
            // beta.55: myös kioskitelevisio toistaa etätoistona (tunniste sidottu tähän televisioon ja kohteeseen).
            let h = h.to_str().map_err(|_| AppError::Forbidden("etätoiston tunniste ei kelpaa"))?;
            return crate::etatoisto::viewer(state, auth, h, parts.uri.path());
        }
        let profile = auth.profile.clone().ok_or(AppError::ProfileRequired)?;
        if parts.headers.get(crate::yksityinen::HEADER).is_some_and(|v| v.as_bytes() == b"1") {
            let jf = crate::yksityinen::konteksti(state, auth.session.id, &profile).await?;
            return Ok(Viewer { auth, profile, jf, etatoisto: None, yksityinen: true });
        }
        let jf = jf_ctx(state, &auth.session, &profile).await?;
        Ok(Viewer { auth, profile, jf, etatoisto: None, yksityinen: false })
    }
}

/// 1.3: laitteen hiljainen tunnistus puhelimen taustakyselyille (uutuusilmoitukset, `GET /api/laite/uutuudet`).
///
/// Toisin kuin `Auth`, tämä ei päivitä istunnon viimeistä käyttöaikaa eikä Live-tilannetta: taustatarkistus ei pidä
/// laitteen istuntoa auki (laite vanhenee 30 vrk:n käyttämättömyyden jälkeen kuten ennenkin), ei pidennä pääprofiilin
/// avoinna oloa eikä näy käyttäjänä paikalla. Profiilia ei valita; kioskissa ei ilmoituksia.
pub struct HiljainenLaite {
    pub session: Session,
    pub account: Account,
    pub kioski: bool,
}

impl FromRequestParts<AppState> for HiljainenLaite {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let cred = Credential::from_headers(&parts.headers).ok_or(AppError::Unauthorized)?;
        if !matches!(cred, Credential::Bearer(_)) {
            return Err(AppError::Unauthorized);
        }
        let (session, account) = db::find_session(&state.db, &cred.hash()).await?.ok_or(AppError::Unauthorized)?;
        if !session.is_device() {
            return Err(AppError::Unauthorized);
        }
        let kioski = crate::kioski::tila(&state.db, session.id).await?;
        let idle = if kioski.vieras { state.cfg.kioski_vieras_idle } else { state.cfg.device_idle };
        if OffsetDateTime::now_utc() - session.last_seen_at > idle {
            end_session(state, session.id).await;
            return Err(AppError::Unauthorized);
        }
        Ok(HiljainenLaite { session, account, kioski: kioski.on() || kioski.vieras })
    }
}

/// Palvelimen ylläpito: role-admin-ryhmä.
pub struct AdminAuth(pub Auth);

impl FromRequestParts<AppState> for AdminAuth {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let auth = Auth::from_request_parts(parts, state).await?;
        if !auth.is_admin() {
            return Err(AppError::Forbidden("vaatii ylläpitäjän roolin"));
        }
        if auth.is_device() {
            // Ylläpito vain selaimessa, vaikka televisio olisi ylläpitäjän tilillä.
            return Err(AppError::Forbidden("ylläpito vain selaimessa"));
        }
        Ok(AdminAuth(auth))
    }
}

// ------------------------------------------------------------ Jellyfin-tunnisteet

fn token_purpose(session_id: Uuid) -> String {
    format!("jf-token:{session_id}")
}

fn secret_purpose(profile_id: Uuid) -> String {
    format!("jf-user:{profile_id}")
}

pub fn jf_username(p: &Profile) -> String {
    format!("p-{}", &p.id.simple().to_string()[..12])
}

pub fn decrypt_session_token(state: &AppState, session_id: Uuid, enc: &[u8]) -> Option<String> {
    state.keys.open_at_rest(&token_purpose(session_id), enc).and_then(|b| String::from_utf8(b).ok())
}

async fn jf_ctx(state: &AppState, session: &Session, profile: &Profile) -> AppResult<UserCtx> {
    if let (Some(enc), Some(device_id), Some(user_id)) = (&session.jf_token, &session.jf_device_id, &profile.jf_user_id) {
        if let Some(token) = decrypt_session_token(state, session.id, enc) {
            return Ok(UserCtx { user_id: user_id.clone(), token, device_id: device_id.clone() });
        }
    }
    refresh_jf_session(state, session.id, profile).await
}

/// Luo profiilille Jellyfin-käyttäjän, jos sitä ei vielä ole. Palauttaa
/// käyttäjän tunnisteen ja salasanan.
pub async fn ensure_jf_user(state: &AppState, profile: &Profile) -> AppResult<(String, String)> {
    if let (Some(uid), Some(sec)) = (&profile.jf_user_id, &profile.jf_secret) {
        if let Some(pw) = state.keys.open_at_rest(&secret_purpose(profile.id), sec) {
            if let Ok(pw) = String::from_utf8(pw) {
                return Ok((uid.clone(), pw));
            }
        }
    }
    let password = crypto::random_token(32);
    let name = jf_username(profile);
    let uid = match state.jf.create_user(&name, &password).await {
        Ok(id) => id,
        Err(JfError::Status(s)) if s.as_u16() == 400 => {
            // Käyttäjä on jo olemassa (esim. palautettu tietokanta): asetetaan uusi salasana.
            let users = state.jf.admin(reqwest::Method::GET, "/Users", &[], None).await?;
            let id = users
                .as_array()
                .and_then(|a| a.iter().find(|u| u["Name"].as_str() == Some(name.as_str())))
                .and_then(|u| u["Id"].as_str())
                .map(String::from)
                .ok_or_else(|| AppError::Upstream(format!("Jellyfin-käyttäjää {name} ei voitu luoda")))?;
            state.jf.set_password(&id, &password).await?;
            id
        }
        Err(e) => return Err(e.into()),
    };
    let ratings = state.jf.ratings().await;
    let nakyvyys = crate::kirjastot::lue(state).await?;
    state.jf.apply_policy(&uid, &PolicySpec::from_profile(profile, &ratings, &nakyvyys)).await?;
    let soitin = crate::asetukset::lue(&state.db, profile.id).await;
    state.jf.apply_user_configuration(&uid, &soitin).await?;
    let enc = state.keys.seal_at_rest(&secret_purpose(profile.id), password.as_bytes());
    db::set_profile_jellyfin(&state.db, profile.id, &uid, &enc).await?;
    tracing::info!(profiili = %profile.id, "profiilille luotu Jellyfin-käyttäjä");
    Ok((uid, password))
}

/// B15 (beta.43.6): tunnisteen uusinnat sarjallistetaan istunnoittain (64 lukkoa hajautettuna), jotta saman
/// istunnon rinnakkaiset pyynnöt eivät hae Jellyfiniltä kilpaa tunnisteita.
fn uusintalukko(session_id: Uuid) -> &'static tokio::sync::Mutex<()> {
    static LUKOT: std::sync::OnceLock<Vec<tokio::sync::Mutex<()>>> = std::sync::OnceLock::new();
    let lukot = LUKOT.get_or_init(|| (0..64).map(|_| tokio::sync::Mutex::new(())).collect());
    &lukot[(session_id.as_u128() % 64) as usize]
}

/// B15 (beta.43.6): Jellyfinin laitetunniste on profiilikohtainen. Jellyfin pitää laitetta kohden voimassa vain yhden
/// tunnisteen, joten yhteinen laite antoi vanhan profiilin kirjautumisen mitätöidä uuden profiilin tunnisteen.
pub fn jf_device_id(session_id: Uuid, profile_id: Uuid) -> String {
    format!("media-{}-{}", session_id.simple(), &profile_id.simple().to_string()[..8])
}

/// Hakee istunnolle uuden Jellyfin-tunnisteen aktiivisen profiilin nimissä.
pub async fn refresh_jf_session(state: &AppState, session_id: Uuid, profile: &Profile) -> AppResult<UserCtx> {
    uusi_jf_tunniste(state, session_id, profile, None).await
}

/// B15 (beta.43.6, 7.11.2026): profiilin vaihdon aikana kesken jäänyt vanhan profiilin pyyntö sai 401:n (vanha tunniste
/// mitätöity) ja haki uuden tunnisteen **vanhan** profiilin nimissä istuntoon, jonka aktiivinen profiili oli jo vaihtunut.
/// Istuntoon jäi toisen käyttäjän tunniste → Jellyfin 403 → 502 jokaiseen pyyntöön (pysyvästi, koska tunniste ei
/// vanhentunut). Nyt:
/// - lukon alla tarkistetaan, että istunnon aktiivinen profiili on yhä `profile` (muuten `ProfileChanged`, 409);
/// - jos toinen pyyntö ehti jo hakea tälle profiilille tunnisteen (eri kuin `hylatty`), käytetään sitä;
/// - tallennus on ehdollinen (`active_profile_id = profile.id`); jos profiili vaihtui kesken, uusi tunniste mitätöidään.
pub async fn uusi_jf_tunniste(state: &AppState, session_id: Uuid, profile: &Profile, hylatty: Option<&str>) -> AppResult<UserCtx> {
    let _lukko = uusintalukko(session_id).lock().await;
    let (user_id, password) = ensure_jf_user(state, profile).await?;
    let device_id = jf_device_id(session_id, profile.id);
    let nyt = db::session_by_id(&state.db, session_id).await?.ok_or(AppError::Unauthorized)?;
    if nyt.active_profile_id != Some(profile.id) {
        return Err(AppError::ProfileChanged);
    }
    if let (Some(enc), Some(dev)) = (&nyt.jf_token, &nyt.jf_device_id) {
        if *dev == device_id {
            if let Some(t) = decrypt_session_token(state, session_id, enc) {
                if hylatty != Some(t.as_str()) {
                    return Ok(UserCtx { user_id, token: t, device_id });
                }
            }
        }
    }
    let name = jf_username(profile);
    let token = match state.jf.authenticate(&name, &password, &device_id).await {
        Ok(t) => t,
        Err(JfError::Unauthorized) => {
            // Salasana ei enää kelpaa: ydin omistaa käyttäjän, joten se asettaa uuden.
            let fresh = crypto::random_token(32);
            state.jf.set_password(&user_id, &fresh).await?;
            let enc = state.keys.seal_at_rest(&secret_purpose(profile.id), fresh.as_bytes());
            db::set_profile_jellyfin(&state.db, profile.id, &user_id, &enc).await?;
            state.jf.authenticate(&name, &fresh, &device_id).await?
        }
        Err(e) => return Err(e.into()),
    };
    let enc = state.keys.seal_at_rest(&token_purpose(session_id), token.as_bytes());
    if !db::set_session_jf_token_for_profile(&state.db, session_id, profile.id, &enc, &device_id).await? {
        // Profiili vaihtui kirjautumisen aikana: tunniste ei kuulu enää kenellekään.
        let state = state.clone();
        tokio::spawn(async move { state.jf.logout(&token, &device_id).await });
        return Err(AppError::ProfileChanged);
    }
    state.cache.invalidate(session_id);
    Ok(UserCtx { user_id, token, device_id })
}

/// Jellyfin-tunnisteen mitätöinti taustalla.
pub fn revoke_jf_token(state: &AppState, session_id: Uuid, enc: Option<Vec<u8>>, device_id: Option<String>) {
    let (Some(enc), Some(device_id)) = (enc, device_id) else { return };
    let Some(token) = decrypt_session_token(state, session_id, &enc) else { return };
    let state = state.clone();
    tokio::spawn(async move {
        state.jf.logout(&token, &device_id).await;
    });
}

pub async fn clear_active_profile(state: &AppState, session: &Session) -> AppResult<()> {
    db::set_session_profile(&state.db, session.id, None, None, None, None).await?;
    revoke_jf_token(state, session.id, session.jf_token.clone(), session.jf_device_id.clone());
    state.cache.invalidate(session.id);
    // beta.31: profiilivalintaan palaaminen lukitsee yksityiset kanavat (0.9.0: ja kirjastot).
    state.omat.lukitse(session.id);
    crate::yksityinen::unohda_istunto(state, session.id);
    Ok(())
}

pub async fn end_session(state: &AppState, session_id: Uuid) {
    match db::delete_session(&state.db, session_id).await {
        Ok(Some(ended)) => revoke_jf_token(state, ended.id, ended.jf_token, ended.jf_device_id),
        Ok(None) => {}
        Err(e) => tracing::warn!(virhe = %e, "istunnon poisto epäonnistui"),
    }
    state.cache.invalidate(session_id);
    state.omat.lukitse(session_id);
    crate::yksityinen::unohda_istunto(state, session_id);
}
