//! Kioskitila (beta.52, päätös 9.11.2026).
//!
//! Vuokra- ja yleisökäytön televisio: kuka tahansa television edessä voi katsoa suoraa TV:tä (ohjelmaopas ja
//! kanavat), mutta ei mitään muuta. Kioski ei ole uusi tunniste vaan **liitetyn television tila**:
//!
//! 1. Kirjautunut käyttäjä (esim. Mikko) liittää television tavalliseen tapaan koodilla (`/liita`).
//! 2. Hän kytkee sen kioskiin selaimessa (Asetukset → Laitteet). Istunto pysyy Mikon tilillä, ja
//!    `kioski_profile_id` kertoo, minkä profiilin nimissä suora TV näytetään (pääprofiili, jos sillä on suora TV,
//!    muuten ensimmäinen aikuinen). Kioskissa sallitaan vain [`sallittu`]-polut; kaikki muu on 403.
//! 3. Katsoja, joka haluaa elokuviin, painaa televisiossa Kirjaudu: televisio aloittaa pariliitoksen omalla
//!    kioskitunnisteellaan, ja hyväksytystä istunnosta tulee **vierasistunto** (`kioski_vieras`). Kioskitunniste
//!    säilyy televisiossa, joten omistaja ei vaihdu. Vierasistunto päättyy tyhjäkäynnillä (oletus 2 h) myös
//!    palvelimella, tai kun katsoja palaa kioskiin (televisio poistaa vierasistuntonsa itse).
//! 4. Pääkäyttäjä (role-admin, pääprofiili) näkee kaikkien tilien televisiot (Asetukset → Liitetyt laitteet,
//!    `/api/liitetyt`). Polku toimii kaikkialta (P-KIOSKI2 A), joten muutokset vaativat tuoreen Authentik-kirjautumisen.
//!
//! Kioskitelevisiot saavat yhteensä enintään `DEPLEX_KIOSKI_VIRITTIMET` antennilähetystä (oletus 2, P-KIOSKI4).
//! Varaus vapautuu, kun televisio lopettaa katselun tai sen striimi on ollut hiljaa [`ELOSSA`] (virta pois).
//! Omat ja jaetut kanavat eivät näy kioskissa: niiden lähettäjä ei ole hyväksynyt yleisökäyttöä.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{Path, State},
    http::{Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    auth::session::{Auth, revoke_jf_token},
    db,
    error::{AppError, AppResult},
    state::AppState,
};

/// Kioskin tarvitsema TV-sovellus: beta.44 osaa kioskinäkymän. Vanhempi näyttäisi pelkkiä virheitä.
pub const TV_VAHINTAAN: u32 = 44;
/// Antennilähetyksen varaus vapautuu, jos striimistä ei ole haettu mitään näin pitkään.
pub const ELOSSA: Duration = Duration::from_secs(120);

/// Istunnon kioskitila (vain laitteen istunnoille; selaimella aina oletus).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tila {
    /// Kioskissa: profiili, jonka nimissä suora TV näytetään.
    pub profiili: Option<Uuid>,
    /// Kioskitelevisiolla koodilla kirjautuneen katsojan istunto.
    pub vieras: bool,
}

impl Tila {
    pub fn on(&self) -> bool {
        self.profiili.is_some()
    }
}

/// Ajonaikainen kysely (ei vaadi `.sqlx`-tallennetta). Puuttuva rivi = oletus.
pub async fn tila(pool: &PgPool, session_id: Uuid) -> sqlx::Result<Tila> {
    let r: Option<(Option<Uuid>, bool)> =
        sqlx::query_as("select kioski_profile_id, kioski_vieras from session where id = $1").bind(session_id).fetch_optional(pool).await?;
    Ok(r.map(|(profiili, vieras)| Tila { profiili, vieras }).unwrap_or_default())
}

/// Kioskissa sallitut pyynnöt (`/api`-etuliite poistettuna). Kaikki muu on 403.
pub fn sallittu(method: &Method, path: &str) -> bool {
    let p = path.strip_prefix("/api").unwrap_or(path);
    let seg: Vec<&str> = p.trim_start_matches('/').split('/').collect();
    match (method, seg.as_slice()) {
        (&Method::GET, ["me"] | ["config"]) => true,
        (&Method::GET, ["livetv", "status" | "channels" | "guide"]) => true,
        (&Method::GET, ["livetv", "programs", id]) => !id.is_empty(),
        (&Method::POST, ["livetv", "play", id]) => !id.is_empty(),
        (&Method::POST, ["livetv", "stop"]) => true,
        (&Method::GET, ["laite", "paivitys"] | ["laite", "paivitys", "apk"]) => true,
        (&Method::POST, ["ilmoitukset"]) => true,
        // beta.55: kioskitelevisio näkyy puhelimille (komentokanava) ja vastaa lupakyselyyn.
        (&Method::GET | &Method::DELETE, ["laite", "komennot"]) => true,
        (&Method::POST, ["laite", "lupa"]) => true,
        _ => false,
    }
}

/// beta.55: kioskitelevision etätoisto (`X-Media-Etatoisto`): vain toiston aloitus ja raportit. Tunniste
/// tarkistetaan erikseen (`etatoisto::viewer`): kelpaa vain tämän television ja tämän kohteen toistoon.
pub fn sallittu_etatoistolle(method: &Method, path: &str) -> bool {
    let p = path.strip_prefix("/api").unwrap_or(path);
    let seg: Vec<&str> = p.trim_start_matches('/').split('/').collect();
    // beta.58: lisäksi lähettäjän soitinasetukset ja kohteen ohitukset (TV beta.48 käyttää; tunnisteen rajaus
    // `etatoisto::viewer`:ssä sitoo ohitukset etätoiston kohteeseen).
    matches!(
        (method, seg.as_slice()),
        (&Method::POST, ["playback", _]) | (&Method::GET, ["me", "soitin"]) | (&Method::GET, ["items", _, "segmentit"])
    )
}

/// TV-sovelluksen versio istunnon User-Agentista (`MediaTV/0.1.0-beta.44 (Android 9; …)` → 44).
pub fn tv_versio(user_agent: Option<&str>) -> Option<u32> {
    let rest = user_agent?.split("MediaTV/").nth(1)?;
    let ver = rest.split([' ', ';', ')']).next()?;
    let beta = ver.split("-beta.").nth(1)?;
    beta.split(['.', '-']).next()?.parse().ok()
}

// ------------------------------------------------------------------ virittimet

/// Kioskitelevisioiden antennilähetykset: istunto → (Jellyfinin lähetystunnus, viimeisin striimipyyntö).
#[derive(Default)]
pub struct Virittimet {
    m: Mutex<HashMap<Uuid, (Option<String>, Instant)>>,
}

impl Virittimet {
    /// Varaa paikan istunnolle. `Err` = kaikki kioskien paikat käytössä. `Ok(Some(ls))` = istunnon edellinen
    /// lähetys, joka kutsujan pitää sulkea (sama televisio vaihtoi kanavaa).
    pub fn varaa(&self, s: Uuid, max: usize) -> Result<Option<String>, ()> {
        let mut m = self.m.lock().expect("virittimien lukko");
        m.retain(|_, (_, at)| at.elapsed() < ELOSSA);
        let muut = m.keys().filter(|k| **k != s).count();
        if muut >= max {
            return Err(());
        }
        let edellinen = m.insert(s, (None, Instant::now())).and_then(|(ls, _)| ls);
        Ok(edellinen)
    }

    pub fn aseta(&self, s: Uuid, live_stream_id: Option<String>) {
        if let Some(e) = self.m.lock().expect("virittimien lukko").get_mut(&s) {
            *e = (live_stream_id, Instant::now());
        }
    }

    pub fn vapauta(&self, s: Uuid) -> Option<String> {
        self.m.lock().expect("virittimien lukko").remove(&s).and_then(|(ls, _)| ls)
    }

    /// Striimipyyntö: varaus pysyy elossa.
    pub fn kosketa(&self, s: Uuid) {
        let mut m = self.m.lock().expect("virittimien lukko");
        if let Some(e) = m.get_mut(&s) {
            e.1 = Instant::now();
        }
    }

    pub fn kaytossa(&self) -> usize {
        let mut m = self.m.lock().expect("virittimien lukko");
        m.retain(|_, (_, at)| at.elapsed() < ELOSSA);
        m.len()
    }
}

// ------------------------------------------------------------------ laitelista

struct Rivi {
    id: Uuid,
    account_id: Uuid,
    tili: Option<String>,
    nimi: Option<String>,
    user_agent: Option<String>,
    created_at: OffsetDateTime,
    last_seen_at: OffsetDateTime,
    expires_at: OffsetDateTime,
    kioski_profile_id: Option<Uuid>,
    kioski_profiili: Option<String>,
    kioski_vieras: bool,
}

fn rfc(t: OffsetDateTime) -> Option<String> {
    t.format(&time::format_description::well_known::Rfc3339).ok()
}

impl Rivi {
    fn json(&self, tili: bool) -> Value {
        let versio = tv_versio(self.user_agent.as_deref());
        let mut v = json!({
            "id": self.id,
            "name": self.nimi.clone().unwrap_or_else(|| "Laite".into()),
            "createdAt": rfc(self.created_at),
            "lastSeenAt": rfc(self.last_seen_at),
            "expiresAt": rfc(self.expires_at),
            "kioski": self.kioski_profile_id.is_some(),
            "kioskiProfiili": self.kioski_profiili,
            "vieras": self.kioski_vieras,
            "tvVersio": versio,
            "kioskiMahdollinen": !self.kioski_vieras && versio.is_some_and(|n| n >= TV_VAHINTAAN),
        });
        if tili {
            v["accountId"] = json!(self.account_id);
            v["account"] = json!(self.tili);
        }
        v
    }
}

type RiviTuple = (
    Uuid,
    Uuid,
    Option<String>,
    Option<String>,
    Option<String>,
    OffsetDateTime,
    OffsetDateTime,
    OffsetDateTime,
    Option<Uuid>,
    Option<String>,
    bool,
);

async fn rivit(pool: &PgPool, account: Option<Uuid>) -> sqlx::Result<Vec<Rivi>> {
    let rows: Vec<RiviTuple> = sqlx::query_as(
        r#"select s.id, s.account_id, a.display_name, s.device_name, s.user_agent, s.created_at, s.last_seen_at,
                  s.expires_at, s.kioski_profile_id, p.name, s.kioski_vieras
           from session s join account a on a.id = s.account_id
           left join profile p on p.id = s.kioski_profile_id
           where s.kind = 'laite' and s.expires_at > now() and ($1::uuid is null or s.account_id = $1)
           order by a.display_name nulls last, s.created_at"#,
    )
    .bind(account)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| Rivi {
            id: r.0,
            account_id: r.1,
            tili: r.2,
            nimi: r.3,
            user_agent: r.4,
            created_at: r.5,
            last_seen_at: r.6,
            expires_at: r.7,
            kioski_profile_id: r.8,
            kioski_profiili: r.9,
            kioski_vieras: r.10,
        })
        .collect())
}

/// Oman tilin laitteet kioskitietoineen (`GET /api/laitteet`).
pub async fn omat_laitteet(pool: &PgPool, account: Uuid) -> sqlx::Result<Vec<Value>> {
    Ok(rivit(pool, Some(account)).await?.iter().map(|r| r.json(false)).collect())
}

fn no_store(status: StatusCode, body: Value) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

// ------------------------------------------------------------------ kytkentä

/// Profiili, jonka nimissä kioski näyttää suoraa TV:tä: pääprofiili, jos sillä on suora TV, muuten ensimmäinen
/// aikuinen. Lapsiprofiilia ei käytetä koskaan.
pub fn kioskiprofiili(profiles: &[db::Profile]) -> Option<&db::Profile> {
    profiles
        .iter()
        .find(|p| p.is_owner() && p.live_tv_allowed())
        .or_else(|| profiles.iter().find(|p| p.kind != "child" && p.live_tv_allowed()))
}

/// Kytkee laitteen kioskiin tai pois. `account` = tili, jonka laite on (omistaja tai pääkäyttäjän tarkistama).
async fn kytke(state: &AppState, account: Uuid, id: Uuid, paalla: bool, tekija: &Auth) -> AppResult<Value> {
    type Laite = (Uuid, String, Option<String>, bool, Option<Vec<u8>>, Option<String>, Option<Uuid>);
    let row: Option<Laite> = sqlx::query_as(
        r#"select account_id, kind, user_agent, kioski_vieras, jf_token, jf_device_id, kioski_profile_id
           from session where id = $1 and expires_at > now()"#,
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    let Some((owner, kind, ua, vieras, jf_token, jf_device_id, nyt)) = row else {
        return Err(AppError::NotFound);
    };
    if owner != account || kind != db::KIND_DEVICE {
        return Err(AppError::NotFound);
    }
    if vieras {
        return Err(AppError::Conflict("vierasistuntoa ei voi kytkeä kioskiin; kioski on television omistajan istunnossa"));
    }
    let profiili = if paalla {
        if !state.cfg.livetv.enabled() {
            return Err(AppError::Conflict("suora TV ei ole käytössä tällä palvelimella"));
        }
        if !tv_versio(ua.as_deref()).is_some_and(|n| n >= TV_VAHINTAAN) {
            return Err(AppError::Conflict("päivitä televisio ensin: kioskitila vaatii TV-sovelluksen beta.44:n"));
        }
        let profiles = db::list_profiles(&state.db, account).await?;
        let Some(p) = kioskiprofiili(&profiles) else {
            return Err(AppError::Conflict("tilillä ei ole aikuisen profiilia, jolla suora TV on sallittu"));
        };
        Some(p.clone())
    } else {
        None
    };
    if nyt == profiili.as_ref().map(|p| p.id) {
        return Ok(json!({ "ok": true, "kioski": paalla }));
    }
    sqlx::query(
        r#"update session set kioski_profile_id = $2, active_profile_id = $2, pin_verified_at = null,
                  jf_token = null, jf_device_id = null
           where id = $1"#,
    )
    .bind(id)
    .bind(profiili.as_ref().map(|p| p.id))
    .execute(&state.db)
    .await?;
    revoke_jf_token(state, id, jf_token, jf_device_id);
    state.cache.invalidate(id);
    state.omat.lukitse(id);
    state.kioski.vapauta(id);
    let tapahtuma = if paalla { "device_kiosk_on" } else { "device_kiosk_off" };
    db::audit(
        &state.db,
        Some(tekija.account.id),
        tekija.profile.as_ref().map(|p| p.id),
        tapahtuma,
        json!({ "session": id, "account": account, "profile": profiili.as_ref().map(|p| p.id) }),
    )
    .await;
    tracing::info!(tili = %account, istunto = %id, kioski = paalla, tekija = %tekija.account.id, "laitteen kioskitila vaihdettu");
    Ok(json!({ "ok": true, "kioski": paalla, "profiili": profiili.map(|p| p.name) }))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct KytkeReq {
    paalla: bool,
}

/// `POST /api/laitteet/{id}/kioski` (selain): oman tilin televisio kioskiin tai pois.
pub async fn aseta_oma(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>, Json(req): Json<KytkeReq>) -> AppResult<Response> {
    if auth.is_device() {
        return Err(AppError::Forbidden("laitteita hallitaan selaimessa"));
    }
    if !auth.profile.as_ref().is_some_and(db::Profile::is_owner) {
        return Err(AppError::Forbidden("kioskitilan vaihtaa tilin pääprofiili"));
    }
    let v = kytke(&state, auth.account.id, id, req.paalla, &auth).await?;
    Ok(no_store(StatusCode::OK, v))
}

// ------------------------------------------------------------------ pääkäyttäjä: liitetyt laitteet

/// Pääkäyttäjä: role-admin, selain, pääprofiili auki. Muutokset vaativat lisäksi tuoreen Authentik-kirjautumisen,
/// koska polku toimii myös kodin ja meshin ulkopuolella (P-KIOSKI2 A).
fn paakayttaja(auth: &Auth, muutos: bool) -> AppResult<()> {
    if auth.is_device() {
        return Err(AppError::Forbidden("laitteita hallitaan selaimessa"));
    }
    if !auth.is_admin() {
        return Err(AppError::Forbidden("vaatii ylläpitäjän roolin"));
    }
    if !auth.profile.as_ref().is_some_and(db::Profile::is_owner) {
        return Err(AppError::Forbidden("vain pääprofiili"));
    }
    if muutos && !auth.auth_is_fresh() {
        return Err(AppError::ReauthRequired);
    }
    Ok(())
}

/// `GET /api/liitetyt`: kaikkien tilien televisiot.
pub async fn admin_lista(State(state): State<AppState>, auth: Auth) -> AppResult<Response> {
    paakayttaja(&auth, false)?;
    let laitteet: Vec<Value> = rivit(&state.db, None).await?.iter().map(|r| r.json(true)).collect();
    Ok(no_store(
        StatusCode::OK,
        json!({
            "devices": laitteet,
            "authFresh": auth.auth_is_fresh(),
            "kioskiVirittimet": { "kaytossa": state.kioski.kaytossa(), "enintaan": state.cfg.kioski_virittimet },
        }),
    ))
}

async fn tili_of(state: &AppState, id: Uuid) -> AppResult<Uuid> {
    let r: Option<(Uuid,)> = sqlx::query_as("select account_id from session where id = $1 and kind = 'laite'")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    r.map(|r| r.0).ok_or(AppError::NotFound)
}

/// `POST /api/liitetyt/{id}/kioski`.
pub async fn admin_aseta(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>, Json(req): Json<KytkeReq>) -> AppResult<Response> {
    paakayttaja(&auth, true)?;
    let tili = tili_of(&state, id).await?;
    let v = kytke(&state, tili, id, req.paalla, &auth).await?;
    Ok(no_store(StatusCode::OK, v))
}

/// `DELETE /api/liitetyt/{id}`: minkä tahansa tilin laite pois (televisio palaa liittämiseen).
pub async fn admin_poista(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>) -> AppResult<Response> {
    paakayttaja(&auth, true)?;
    let tili = tili_of(&state, id).await?;
    let Some(ended) = db::delete_device(&state.db, tili, id).await? else {
        return Err(AppError::NotFound);
    };
    state.cache.invalidate(ended.id);
    revoke_jf_token(&state, ended.id, ended.jf_token, ended.jf_device_id);
    state.kioski.vapauta(id);
    db::audit(&state.db, Some(auth.account.id), auth.profile.as_ref().map(|p| p.id), "device_revoke_admin", json!({ "session": id, "account": tili }))
        .await;
    tracing::info!(tili = %tili, istunto = %id, tekija = %auth.account.id, "pääkäyttäjä poisti laitteen");
    Ok(no_store(StatusCode::OK, json!({ "ok": true })))
}

// ------------------------------------------------------------------ pariliitos kioskista

/// Kioskitelevision aloittama pariliitos: hyväksytystä istunnosta tulee vierasistunto.
pub async fn merkitse_pariliitos(pool: &PgPool, pairing: Uuid, kioski_istunto: Uuid) -> sqlx::Result<()> {
    sqlx::query("update device_pairing set kioski_istunto = $2 where id = $1").bind(pairing).bind(kioski_istunto).execute(pool).await?;
    Ok(())
}

/// Noudettu istunto vierasistunnoksi, jos pariliitoksen aloitti yhä voimassa oleva kioskitelevisio.
pub async fn vieraaksi(pool: &PgPool, pairing: Uuid, session: Uuid) -> sqlx::Result<bool> {
    let r = sqlx::query(
        r#"update session set kioski_vieras = true
           where id = $2 and exists (
               select 1 from device_pairing dp join session k on k.id = dp.kioski_istunto
               where dp.id = $1 and k.kioski_profile_id is not null and k.expires_at > now())"#,
    )
    .bind(pairing)
    .bind(session)
    .execute(pool)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// Vierasistunnot, joiden tyhjäkäynti täyttyi (siivous).
pub async fn siivoa_vieraat(pool: &PgPool, idle: Duration) -> sqlx::Result<Vec<db::EndedSession>> {
    let rows: Vec<(Uuid, Option<Vec<u8>>, Option<String>)> = sqlx::query_as(
        r#"delete from session where kioski_vieras and last_seen_at < now() - make_interval(secs => $1)
           returning id, jf_token, jf_device_id"#,
    )
    .bind(idle.as_secs() as f64)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(id, jf_token, jf_device_id)| db::EndedSession { id, jf_token, jf_device_id }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sallitut_polut() {
        assert!(sallittu(&Method::GET, "/api/livetv/guide"));
        assert!(sallittu(&Method::GET, "/livetv/channels"));
        assert!(sallittu(&Method::POST, "/api/livetv/play/abc"));
        assert!(sallittu(&Method::POST, "/api/livetv/stop"));
        assert!(sallittu(&Method::GET, "/api/livetv/programs/abc"));
        assert!(sallittu(&Method::GET, "/api/me"));
        assert!(sallittu(&Method::GET, "/api/laite/paivitys/apk"));
        assert!(!sallittu(&Method::GET, "/api/livetv/recordings"), "tallenteet eivät kuulu kioskiin");
        assert!(!sallittu(&Method::POST, "/api/livetv/timers"));
        assert!(!sallittu(&Method::GET, "/api/livetv/omat"));
        assert!(!sallittu(&Method::GET, "/api/home"));
        assert!(!sallittu(&Method::GET, "/api/profiles"));
        assert!(!sallittu(&Method::POST, "/api/session/profile"));
        assert!(!sallittu(&Method::DELETE, "/api/laitteet/abc"), "kioski ei poista itseään");
        // beta.55: komentokanava ja lupakyselyn vastaus kuuluvat kioskiin; etätoiston aloitus ja raportit vain tunnisteella.
        assert!(sallittu(&Method::GET, "/api/laite/komennot"));
        assert!(sallittu(&Method::DELETE, "/api/laite/komennot"));
        assert!(sallittu(&Method::POST, "/api/laite/lupa"));
        assert!(!sallittu(&Method::POST, "/api/laite/komennot"));
        assert!(!sallittu(&Method::POST, "/api/playback/abc"), "kioskin oma toisto ei ole sallittu");
        assert!(sallittu_etatoistolle(&Method::POST, "/api/playback/abc"));
        assert!(sallittu_etatoistolle(&Method::POST, "/api/playback/report"));
        assert!(!sallittu_etatoistolle(&Method::GET, "/api/playback/abc"));
        assert!(!sallittu_etatoistolle(&Method::POST, "/api/playback/abc/x"));
        assert!(!sallittu_etatoistolle(&Method::GET, "/api/home"));
        // beta.58: lähettäjän soitinasetukset ja kohteen ohitukset.
        assert!(sallittu_etatoistolle(&Method::GET, "/api/me/soitin"));
        assert!(sallittu_etatoistolle(&Method::GET, "/api/items/abc/segmentit"));
        assert!(!sallittu_etatoistolle(&Method::PUT, "/api/me/soitin"));
        assert!(!sallittu_etatoistolle(&Method::GET, "/api/items/abc/trickplay"));
        assert!(!sallittu_etatoistolle(&Method::GET, "/api/items/abc"));
        assert!(!sallittu(&Method::POST, "/api/livetv/play/"));
        assert!(!sallittu(&Method::DELETE, "/api/livetv/stop"));
    }

    #[test]
    fn tv_version_tunnistus() {
        assert_eq!(tv_versio(Some("MediaTV/0.1.0-beta.44 (Android 9; Philips)")), Some(44));
        assert_eq!(tv_versio(Some("MediaTV/0.1.0-beta.43.2 (Android 14)")), Some(43));
        assert_eq!(tv_versio(Some("MediaTV/0.1.0-beta.10")), Some(10));
        assert_eq!(tv_versio(Some("Mozilla/5.0")), None);
        assert_eq!(tv_versio(None), None);
    }

    #[test]
    fn virittimien_raja() {
        let v = Virittimet::default();
        let (a, b, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        assert_eq!(v.varaa(a, 2), Ok(None));
        v.aseta(a, Some("ls-a".into()));
        assert_eq!(v.varaa(b, 2), Ok(None));
        assert!(v.varaa(c, 2).is_err(), "kolmas kioski ei mahdu");
        assert_eq!(v.varaa(a, 2), Ok(Some("ls-a".into())), "sama televisio vaihtaa kanavaa: edellinen suljetaan");
        assert_eq!(v.vapauta(b), None);
        assert_eq!(v.varaa(c, 2), Ok(None));
        assert_eq!(v.kaytossa(), 2);
        assert!(v.varaa(Uuid::new_v4(), 0).is_err(), "raja 0 = ei antennikanavia kioskeille");
    }
}
