//! 0.9.0 osa 3: yksityiset kirjastot.
//!
//! Yksityinen kirjasto ei ole minkään profiilin tavallisessa Jellyfin-käyttäjässä (`Nakyvyys::kansiot` poistaa sen
//! aina), joten haku, uusimmat, Jatka katselua, suositukset ja seuraava jakso eivät koskaan näe sitä.
//!
//! Profiilille, jolle yksityinen kirjasto on sallittu (profiilin `allowed_libraries`), tehdään erillinen piilotettu
//! Jellyfin-käyttäjä ("varjokäyttäjä", P5), jonka kansiot ovat vain nämä kirjastot. Kun laite on avannut yksityisen
//! tilan tilin yksityisellä PIN-koodilla (sama kuin yksityisillä kanavilla, P4: `Omat::avaa`), selain lähettää
//! otsakkeen `X-Deplex-Yksityinen: 1` ja `Viewer` käyttää varjokäyttäjää. Katseluhistoria on siis erillinen.
//! Varjokäyttäjän tunniste on vain muistissa; lukitus, profiilin vaihto ja uloskirjautuminen mitätöivät sen.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    auth::session::{Viewer, jf_device_id},
    crypto,
    db::Profile,
    error::{AppError, AppResult},
    jellyfin::{JfError, UserCtx, profile::PolicySpec},
    kirjastot::Nakyvyys,
    state::AppState,
};

pub const HEADER: &str = "x-deplex-yksityinen";
/// Vastaus, kun yksityinen tila on lukittunut: selain palaa tavalliseen näkymään.
pub const LUKITTU: &str = "yksityinen_lukittu";

/// Avatut varjokäyttäjän tunnisteet: (istunto, profiili) → konteksti.
static KONTEKSTIT: LazyLock<Mutex<HashMap<(Uuid, Uuid), UserCtx>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn kontekstit() -> std::sync::MutexGuard<'static, HashMap<(Uuid, Uuid), UserCtx>> {
    KONTEKSTIT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Varjokäyttäjän nimi Jellyfinissä. `y-`-alku tunnistaa sen ylläpidon listoissa (nimet peitetään).
pub fn kayttajanimi(profile_id: Uuid) -> String {
    format!("y-{}", &profile_id.simple().to_string()[..12])
}

fn salaisuus_tarkoitus(profile_id: Uuid) -> String {
    format!("jf-yksityinen:{profile_id}")
}

fn laite(session_id: Uuid, profile_id: Uuid) -> String {
    format!("{}-y", jf_device_id(session_id, profile_id))
}

/// Varjokäyttäjän politiikka: aikuinen ilman ikärajaa, vain annetut kansiot, ei suoraa TV:tä.
pub fn politiikka(kansiot: Vec<String>) -> PolicySpec {
    PolicySpec { child: false, max_rating: None, folders: Some(kansiot), live_tv: false, live_tv_manage: false }
}

async fn rivi(state: &AppState, profile_id: Uuid) -> AppResult<Option<(String, Vec<u8>)>> {
    Ok(sqlx::query_as("select jf_user_id, jf_secret from yksityinen_kayttaja where profile_id = $1")
        .bind(profile_id)
        .fetch_optional(&state.db)
        .await?)
}

/// Varjokäyttäjä (luodaan tarvittaessa): tunniste ja salasana.
async fn varjo(state: &AppState, profile: &Profile, kansiot: &[String]) -> AppResult<(String, String)> {
    if let Some((uid, sec)) = rivi(state, profile.id).await?
        && let Some(pw) = state.keys.open_at_rest(&salaisuus_tarkoitus(profile.id), &sec).and_then(|b| String::from_utf8(b).ok())
    {
        return Ok((uid, pw));
    }
    let password = crypto::random_token(32);
    let name = kayttajanimi(profile.id);
    let uid = match state.jf.create_user(&name, &password).await {
        Ok(id) => id,
        Err(JfError::Status(s)) if s.as_u16() == 400 => {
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
    state.jf.apply_policy(&uid, &politiikka(kansiot.to_vec())).await?;
    let soitin = crate::asetukset::lue(&state.db, profile.id).await;
    state.jf.apply_user_configuration(&uid, &soitin).await?;
    let enc = state.keys.seal_at_rest(&salaisuus_tarkoitus(profile.id), password.as_bytes());
    sqlx::query(
        r#"insert into yksityinen_kayttaja (profile_id, jf_user_id, jf_secret) values ($1, $2, $3)
           on conflict (profile_id) do update set jf_user_id = excluded.jf_user_id, jf_secret = excluded.jf_secret"#,
    )
    .bind(profile.id)
    .bind(&uid)
    .bind(&enc)
    .execute(&state.db)
    .await?;
    tracing::info!(profiili = %profile.id, "profiilille luotu yksityisten kirjastojen Jellyfin-käyttäjä");
    Ok((uid, password))
}

/// Profiilin yksityiset kirjastot (tunnisteet). Lapsella ei koskaan.
pub fn sallitut(nak: &Nakyvyys, p: &Profile) -> Vec<String> {
    if p.kind == "child" {
        return Vec::new();
    }
    nak.oikeudet.get(&p.id).map(|v| v.iter().filter(|x| nak.yksityiset.contains(*x)).cloned().collect()).unwrap_or_default()
}

/// Muistissa oleva varjokonteksti, jos yksityinen tila on yhä auki (striimit ja kuvat).
pub fn muistista(state: &AppState, session_id: Uuid, profile_id: Uuid) -> Option<UserCtx> {
    if state.omat.auki(session_id, profile_id).is_none() {
        return None;
    }
    kontekstit().get(&(session_id, profile_id)).cloned()
}

/// Varjokonteksti pyynnölle. Vaatii avatun yksityisen tilan (muuten 403 `yksityinen_lukittu`) ja jatkaa sitä.
pub async fn konteksti(state: &AppState, session_id: Uuid, profile: &Profile) -> AppResult<UserCtx> {
    if profile.kind == "child" {
        return Err(AppError::Forbidden("yksityiset kirjastot eivät ole lapsiprofiileille"));
    }
    if state.omat.auki(session_id, profile.id).is_none() {
        unohda_istunto(state, session_id);
        return Err(AppError::Forbidden(LUKITTU));
    }
    state.omat.jatka(session_id, profile.id);
    if let Some(ctx) = kontekstit().get(&(session_id, profile.id)).cloned() {
        return Ok(ctx);
    }
    uusi(state, session_id, profile, None).await
}

/// Uusi tunniste (myös vanhentuneen tilalle). `hylatty` = tunniste, joka ei enää kelpaa.
pub async fn uusi(state: &AppState, session_id: Uuid, profile: &Profile, hylatty: Option<&str>) -> AppResult<UserCtx> {
    // Rinnakkaiset pyynnöt eivät kirjaudu kilpaa: Jellyfin pitää laitetta kohden vain yhden tunnisteen, joten
    // toinen kirjautuminen mitätöisi ensimmäisen (sama kuin B15 tavallisilla tunnisteilla).
    static LUKKO: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _lukko = LUKKO.lock().await;
    if let Some(ctx) = kontekstit().get(&(session_id, profile.id)).filter(|c| Some(c.token.as_str()) != hylatty).cloned() {
        return Ok(ctx);
    }
    let nak = crate::kirjastot::lue(state).await?;
    let kansiot = sallitut(&nak, profile);
    if kansiot.is_empty() {
        return Err(AppError::Forbidden("profiilille ei ole yksityisiä kirjastoja"));
    }
    let (uid, pw) = varjo(state, profile, &kansiot).await?;
    let device_id = laite(session_id, profile.id);
    let name = kayttajanimi(profile.id);
    let token = match state.jf.authenticate(&name, &pw, &device_id).await {
        Ok(t) => t,
        Err(JfError::Unauthorized) => {
            let fresh = crypto::random_token(32);
            state.jf.set_password(&uid, &fresh).await?;
            let enc = state.keys.seal_at_rest(&salaisuus_tarkoitus(profile.id), fresh.as_bytes());
            sqlx::query("update yksityinen_kayttaja set jf_secret = $2 where profile_id = $1").bind(profile.id).bind(&enc).execute(&state.db).await?;
            state.jf.authenticate(&name, &fresh, &device_id).await?
        }
        Err(e) => return Err(e.into()),
    };
    let ctx = UserCtx { user_id: uid, token, device_id };
    kontekstit().insert((session_id, profile.id), ctx.clone());
    Ok(ctx)
}

/// Istunnon varjotunnisteet pois (lukitus, profiilin vaihto, uloskirjautuminen). Mitätöinti taustalla.
pub fn unohda_istunto(state: &AppState, session_id: Uuid) {
    let pois: Vec<UserCtx> = {
        let mut m = kontekstit();
        let avaimet: Vec<(Uuid, Uuid)> = m.keys().filter(|(s, _)| *s == session_id).copied().collect();
        avaimet.into_iter().filter_map(|k| m.remove(&k)).collect()
    };
    for ctx in pois {
        let state = state.clone();
        tokio::spawn(async move { state.jf.logout(&ctx.token, &ctx.device_id).await });
    }
}

/// Varjokäyttäjien politiikat ajan tasalle (kirjaston jako, yksityisyys, poisto). Profiili ilman yksityisiä
/// kirjastoja saa tyhjän kansiolistan; käyttäjä jää, jotta historia säilyy, jos jako palaa.
pub async fn synkronoi(state: &AppState, nak: &Nakyvyys) {
    let rivit: Vec<(Uuid, String)> = match sqlx::query_as("select profile_id, jf_user_id from yksityinen_kayttaja").fetch_all(&state.db).await {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "yksityisten käyttäjien listaa ei voitu lukea");
            return;
        }
    };
    if rivit.is_empty() {
        return;
    }
    let profiilit = crate::db::profiles_with_jellyfin(&state.db).await.unwrap_or_default();
    for (pid, uid) in rivit {
        let Some(p) = profiilit.iter().find(|p| p.id == pid) else { continue };
        if let Err(e) = state.jf.apply_policy(&uid, &politiikka(sallitut(nak, p))).await {
            tracing::warn!(profiili = %pid, virhe = %e, "yksityisen käyttäjän politiikan päivitys epäonnistui");
        }
    }
}

/// Soitinasetusten kielet myös varjokäyttäjälle (virhe vain lokiin: tavallinen käyttäjä on jo päivitetty).
pub async fn kielet(state: &AppState, profile_id: Uuid, s: &crate::asetukset::Soitin) {
    if let Ok(Some((uid, _))) = rivi(state, profile_id).await
        && let Err(e) = state.jf.apply_user_configuration(&uid, s).await
    {
        tracing::warn!(profiili = %profile_id, virhe = %e, "yksityisen käyttäjän kieliasetukset eivät päivittyneet");
    }
}

/// Profiilin poisto: varjokäyttäjä pois Jellyfinistä (kannan rivi poistuu profiilin mukana).
pub async fn poista_profiililta(state: &AppState, profile_id: Uuid) {
    if let Ok(Some((uid, _))) = rivi(state, profile_id).await
        && let Err(e) = state.jf.delete_user(&uid).await
    {
        tracing::warn!(profiili = %profile_id, virhe = %e, "yksityisen käyttäjän poisto Jellyfinistä epäonnistui");
    }
}

// ---------------------------------------------------------------- rajapinta

fn iso(t: time::OffsetDateTime) -> Option<String> {
    t.format(&time::format_description::well_known::Rfc3339).ok()
}

/// `GET /api/yksityinen`: onko profiililla yksityisiä kirjastoja, onko PIN ja onko tila auki.
/// Kirjastojen nimet vain auki ollessa.
pub async fn tila(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    let nak = crate::kirjastot::lue(&state).await?;
    let kansiot = sallitut(&nak, &v.profile);
    let pin = crate::omat::pin_asetettu(&state, v.auth.account.id).await?;
    let auki = state.omat.auki(v.auth.session.id, v.profile.id);
    let mut kirjastot = Vec::new();
    if auki.is_some() && !kansiot.is_empty() {
        let folders = state.jf.virtual_folders().await?;
        for f in folders.iter().filter(|f| f["ItemId"].as_str().is_some_and(|id| kansiot.iter().any(|k| k == id))) {
            kirjastot.push(json!({ "id": f["ItemId"], "name": f["Name"], "type": f["CollectionType"] }));
        }
    }
    Ok(Json(json!({
        "available": !kansiot.is_empty(),
        "pinSet": pin,
        "unlocked": auki.is_some(),
        "until": auki.and_then(iso),
        "canSetPin": v.profile.is_owner(),
        "libraries": kirjastot,
    })))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields, rename = "YksityinenAvaus"))]
pub struct Avaus {
    pin: String,
}

/// `POST /api/yksityinen/avaa`: avaa yksityisen tilan tällä laitteella (avaa myös yksityiset kanavat).
pub async fn avaa(State(state): State<AppState>, v: Viewer, Json(b): Json<Avaus>) -> AppResult<Json<Value>> {
    if v.profile.kind == "child" {
        return Err(AppError::Forbidden("yksityiset kirjastot eivät ole lapsiprofiileille"));
    }
    if !crate::omat::pin_asetettu(&state, v.auth.account.id).await? {
        return Err(AppError::NotFound);
    }
    crate::omat::tarkista_pin(&state, &v, &b.pin).await?;
    let asti = state.omat.avaa(v.auth.session.id, v.profile.id);
    crate::db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "yksityinen_avaus", json!({ "laite": v.auth.is_device() })).await;
    Ok(Json(json!({ "unlocked": true, "until": iso(asti) })))
}

/// `POST /api/yksityinen/lukitse`.
pub async fn lukitse(State(state): State<AppState>, v: Viewer) -> AppResult<StatusCode> {
    state.omat.lukitse(v.auth.session.id);
    unohda_istunto(&state, v.auth.session.id);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields, rename = "YksityinenPinPyynto"))]
pub struct PinPyynto {
    pin: String,
    nykyinen: Option<String>,
}

/// `POST /api/yksityinen/pin`: tilin yksityinen PIN (pääprofiili). Sama PIN kuin yksityisillä kanavilla.
pub async fn aseta_pin(State(state): State<AppState>, v: Viewer, Json(b): Json<PinPyynto>) -> AppResult<Json<Value>> {
    if !v.profile.is_owner() {
        return Err(AppError::Forbidden("yksityinen PIN asetetaan tilin pääprofiililla"));
    }
    crate::omat::tallenna_pin(&state, &v, &b.pin, b.nykyinen.as_deref()).await?;
    Ok(Json(json!({ "pinSet": true, "unlocked": true })))
}
