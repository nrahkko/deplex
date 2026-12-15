//! Järjestelmäasetukset asennusvelhosta ja ylläpidosta (Deplex 0.3, päätös 9.11.2026: A = kanta + salaus, voimaan heti).
//!
//! Ryhmät: `osoite`, `seerr`, `sonarr`, `radarr`, `opensubtitles`, `oidc`, `viritin`, `kiihdytys`, `ominaisuudet`.
//! Jokainen ryhmä on yksi rivi taulussa `jarjestelma_asetus`: julkiset kentät `arvo`-sarakkeessa, salaisuudet
//! (API-avaimet, salasanat) `salattu`-sarakkeessa ytimen tallennusavaimella salattuna. Salaisuuksia ei koskaan
//! palauteta rajapinnasta eikä kirjata lokiin; näkymä kertoo vain, onko sellainen tallennettu.
//!
//! **Ympäristö voittaa.** Jos ryhmä on annettu ympäristömuuttujilla (esim. `DEPLEX_SEERR_URL`), ylläpito näyttää sen
//! lukittuna eikä kannan arvoa käytetä. Näin olemassa olevat asennukset toimivat kuten ennen.
//!
//! **Voimaan heti:** Seerr, OpenSubtitles, OIDC, Sonarr/Radarr-liitännäiset, osoite, kiihdytys ja kytkimet vaihtuvat
//! ajon aikana. Viritin kirjoitetaan heti Jellyfiniin, mutta suoran TV:n reitit ja taustatyöt käynnistyvät vasta ytimen
//! uudelleenkäynnistyksessä (ylläpito tarjoaa painikkeen; Docker käynnistää ytimen uudelleen muutamassa sekunnissa).
//!
//! Näytönohjainta ei voi liittää konttiin sen sisältä (päätös 9.11.: A): ydin kysyy Jellyfiniltä, mitkä laitteet se
//! näkee, ja ylläpito kertoo, mikä compose-lisäosa tarvitaan, jos laitetta ei näy.

use std::{collections::BTreeMap, sync::atomic::Ordering, time::Duration};

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use url::Url;

use crate::{
    auth::{oidc::Oidc, session::Auth},
    config::{ApiKey, Config, LiveTvConfig, ModuleSpec, SeerrConfig, TunerSpec, Visibility},
    crypto::Keys,
    error::{AppError, AppResult},
    state::AppState,
};

pub const RYHMAT: &[&str] = &["osoite", "seerr", "sonarr", "radarr", "romm", "immich", "opensubtitles", "oidc", "viritin", "kiihdytys", "ominaisuudet"];
pub const TV_SOVELLUS_OLETUS: &str = "https://github.com/nrahkko/deplex/releases/latest";

type Salaisuudet = BTreeMap<String, String>;

/// Ylläpidon kytkimet. Oletuksena kaikki päällä paitsi mobiilisovelluksen linkki (Deplexillä ei vielä ole omaa).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Ominaisuudet {
    /// Chromecast ja TV-sovellukseen toisto (palvelimen cast ja etätoisto).
    pub cast: bool,
    /// Lataa tiedostona.
    pub lataus: bool,
    /// Android TV -sovelluksen latauslinkki asetuksissa.
    pub tv_linkki: bool,
    pub tv_url: String,
    /// Mobiilisovelluksen latauslinkki asetuksissa (näkyy, kun osoite on annettu).
    pub mobiili_linkki: bool,
    pub mobiili_url: String,
}

impl Default for Ominaisuudet {
    fn default() -> Self {
        Self { cast: true, lataus: true, tv_linkki: true, tv_url: TV_SOVELLUS_OLETUS.into(), mobiili_linkki: false, mobiili_url: String::new() }
    }
}

// ---------------------------------------------------------------- kanta

struct Rivi {
    arvo: Value,
    salaisuudet: Salaisuudet,
}

fn tarkoitus(ryhma: &str) -> String {
    format!("jarjestelma:{ryhma}")
}

async fn lue(db: &PgPool, keys: &Keys, ryhma: &str) -> Option<Rivi> {
    let row: Option<(Value, Option<Vec<u8>>)> =
        sqlx::query_as("select arvo, salattu from jarjestelma_asetus where ryhma = $1").bind(ryhma).fetch_optional(db).await.ok()?;
    let (arvo, salattu) = row?;
    let salaisuudet = salattu
        .and_then(|b| keys.open_at_rest(&tarkoitus(ryhma), &b))
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    Some(Rivi { arvo, salaisuudet })
}

async fn kirjoita(state: &AppState, ryhma: &str, arvo: &Value, salaisuudet: &Salaisuudet) -> AppResult<()> {
    let salattu = if salaisuudet.is_empty() {
        None
    } else {
        Some(state.keys.seal_at_rest(&tarkoitus(ryhma), &serde_json::to_vec(salaisuudet).map_err(anyhow::Error::from)?))
    };
    sqlx::query(
        "insert into jarjestelma_asetus (ryhma, arvo, salattu, paivitetty) values ($1, $2, $3, now()) \
         on conflict (ryhma) do update set arvo = excluded.arvo, salattu = excluded.salattu, paivitetty = now()",
    )
    .bind(ryhma)
    .bind(arvo)
    .bind(salattu)
    .execute(&state.db)
    .await
    .map_err(anyhow::Error::from)?;
    Ok(())
}

async fn poista(state: &AppState, ryhma: &str) -> AppResult<()> {
    sqlx::query("delete from jarjestelma_asetus where ryhma = $1").bind(ryhma).execute(&state.db).await.map_err(anyhow::Error::from)?;
    Ok(())
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().trim().to_string()
}

// ---------------------------------------------------------------- käynnistys

/// Ennen tilan luontia: kannan arvot, jotka vaikuttavat `Config`-rakenteeseen (viritin, kiihdytys). Palauttaa
/// osoitteen ja kytkimet tilaa varten.
pub async fn kaynnistys(cfg: &mut Config, db: &PgPool) -> (Option<Url>, Ominaisuudet) {
    let keys = Keys::derive(&cfg.session_key);
    if cfg.livetv.tuners.is_empty()
        && let Some(r) = lue(db, &keys, "viritin").await
    {
        match tuners_from(&r.arvo, &cfg.livetv) {
            Ok(t) if !t.is_empty() => {
                cfg.livetv.tuners = t;
                let opas = s(&r.arvo, "guide");
                if !opas.is_empty() {
                    cfg.livetv.guide_path = Some(opas);
                }
                if cfg.livetv.recording_path.is_none() {
                    cfg.livetv.recording_path = Some("/recordings".into());
                }
                let esimerkki = crate::esimerkki::valmistele(&mut cfg.livetv);
                tracing::info!(virittimia = cfg.livetv.tuners.len(), esimerkki, "suoran TV:n kanavalähteet ylläpidon asetuksista");
            }
            Ok(_) => {}
            Err(e) => tracing::warn!(virhe = %e, "tallennettu viritinasetus ei kelpaa; ohitetaan"),
        }
    }
    if config_env_unset("DEPLEX_JELLYFIN_HWACCEL")
        && let Some(r) = lue(db, &keys, "kiihdytys").await
    {
        let hw = s(&r.arvo, "hwaccel");
        if matches!(hw.as_str(), "none" | "nvenc" | "qsv" | "vaapi") {
            cfg.jellyfin_hwaccel = hw;
        }
    }
    let osoite = if cfg.public_url_env {
        None
    } else {
        lue(db, &keys, "osoite").await.and_then(|r| Url::parse(&s(&r.arvo, "url")).ok())
    };
    let ominaisuudet = lue(db, &keys, "ominaisuudet").await.and_then(|r| serde_json::from_value(r.arvo).ok()).unwrap_or_default();
    (osoite, ominaisuudet)
}

fn config_env_unset(name: &str) -> bool {
    crate::config::env(name).is_none()
}

/// Tilan luonnin jälkeen: ottaa kannan integraatiot käyttöön niille ryhmille, joita ympäristö ei lukitse.
/// Virhe yhdessä ryhmässä kirjataan eikä estä käynnistystä.
pub async fn ota_kayttoon(state: &AppState) {
    rakenna_oidc(state).await;
    for ryhma in ["seerr", "romm", "immich", "opensubtitles"] {
        if lukittu(state, ryhma) {
            continue;
        }
        if let Some(r) = lue(&state.db, &state.keys, ryhma).await
            && let Err(e) = kayttoon(state, ryhma, &r.arvo, &r.salaisuudet).await
        {
            tracing::warn!(ryhma, virhe = %e, "tallennettua asetusta ei voitu ottaa käyttöön");
        }
    }
    paivita_liitannaiset(state).await;
}

/// Onko ryhmä asetettu ympäristössä (lukittu ylläpidossa).
pub fn lukittu(state: &AppState, ryhma: &str) -> bool {
    let c = &state.cfg;
    match ryhma {
        "osoite" => c.public_url_env,
        "seerr" => c.seerr.is_some(),
        "sonarr" | "radarr" => state.modules.env_has(ryhma),
        "romm" => c.romm.is_some(),
        "immich" => c.immich.is_some(),
        "opensubtitles" => c.subtitles.is_some(),
        "oidc" => c.oidc.is_some(),
        "viritin" => !config_env_unset("DEPLEX_LIVETV_TUNERS"),
        "kiihdytys" => !config_env_unset("DEPLEX_JELLYFIN_HWACCEL"),
        _ => false,
    }
}

// ---------------------------------------------------------------- rakentajat

fn http_url(raw: &str, nimi: &str, vaadi_https: bool) -> AppResult<Url> {
    let u = Url::parse(raw.trim().trim_end_matches('/')).map_err(|_| AppError::BadRequest(format!("{nimi}: virheellinen osoite")))?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        return Err(AppError::BadRequest(format!("{nimi}: http(s)-osoite")));
    }
    if vaadi_https && u.scheme() != "https" {
        return Err(AppError::BadRequest(format!("{nimi}: https-osoite")));
    }
    Ok(u)
}

/// Tallennetut kanavalähteet. 0.8.0: jokaisella rivillä voi olla oma opas (`guide`), ja 0.6–0.7:n
/// kytkin `esimerkki: true` muuttuu tavalliseksi esimerkkiriviksi (tallentuu sellaisena seuraavalla
/// tallennuksella).
fn tuners_from(arvo: &Value, lt: &LiveTvConfig) -> anyhow::Result<Vec<TunerSpec>> {
    let list = arvo["tuners"].as_array().cloned().unwrap_or_default();
    let spec: Vec<String> = list
        .iter()
        .map(|t| {
            format!(
                "{}|{}|{}|{}|{}",
                s(t, "name").replace(['|', ';'], " "),
                s(t, "kind"),
                s(t, "url").replace(['|', ';'], ""),
                t["count"].as_u64().unwrap_or(1),
                s(t, "guide").replace(['|', ';'], "")
            )
        })
        .collect();
    let mut out = crate::config::parse_tuners(&spec.join(";"))?;
    if arvo["esimerkki"].as_bool() == Some(true) {
        let r = crate::esimerkki::rivi(lt);
        if !out.iter().any(|t| t.url == r.url) {
            out.push(r);
        }
    }
    Ok(out)
}

fn tuner_json(t: &TunerSpec) -> Value {
    json!({ "name": t.name, "kind": t.kind, "url": t.url, "count": t.count, "guide": t.guide.clone().unwrap_or_default() })
}

fn seerr_config(arvo: &Value, sal: &Salaisuudet) -> AppResult<SeerrConfig> {
    let url = http_url(&s(arvo, "url"), "Seerrin osoite", false)?;
    let api_key = sal.get("apiKey").cloned().filter(|k| !k.is_empty()).ok_or_else(|| AppError::BadRequest("Seerrin API-avain puuttuu".into()))?;
    let wish_user = arvo["wishUser"].as_u64().filter(|n| *n > 0).unwrap_or(0) as u32;
    let admin_user = arvo["adminUser"].as_u64().filter(|n| *n > 0).map(|n| n as u32);
    let public_url = match s(arvo, "publicUrl") {
        p if p.is_empty() => None,
        p => Some(http_url(&p, "Seerrin julkinen osoite", false)?),
    };
    let images = crate::config::seerr_images().map_err(AppError::Internal)?;
    Ok(SeerrConfig { url, api_key, wish_user, admin_user, public_url, images })
}

fn arr_spec(ryhma: &str, arvo: &Value, sal: &Salaisuudet) -> Option<ModuleSpec> {
    let url = Url::parse(s(arvo, "url").trim_end_matches('/')).ok()?;
    let public = match s(arvo, "publicUrl") {
        p if p.is_empty() => url.to_string(),
        p => p,
    };
    Some(ModuleSpec {
        id: ryhma.to_string(),
        label: if ryhma == "sonarr" { "Sonarr".into() } else { "Radarr".into() },
        public_url: public.trim_end_matches('/').to_string(),
        health_url: format!("{}/api/v3/system/status", url.as_str().trim_end_matches('/')),
        visibility: Visibility::Paaprofiili,
        home_only: false,
        away_message: None,
        kind: ryhma.to_string(),
        key_file: None,
        key: sal.get("apiKey").cloned().filter(|k| !k.is_empty()).map(ApiKey),
        icon: None,
        color: None,
        description: None,
        profiles: Vec::new(),
        editable: false,
    })
}

/// Sonarr ja Radarr kannasta liitännäisiksi (ympäristön samanniminen voittaa).
async fn paivita_liitannaiset(state: &AppState) {
    let mut extra = Vec::new();
    for ryhma in ["sonarr", "radarr"] {
        if let Some(r) = lue(&state.db, &state.keys, ryhma).await
            && let Some(spec) = arr_spec(ryhma, &r.arvo, &r.salaisuudet)
        {
            extra.push(spec);
        }
    }
    // 0.36.0: ylläpidon linkkikortit.
    extra.extend(crate::linkkikortit::specit(state).await);
    state.modules.set_extra(extra).await;
}

/// 0.36.0: linkkikorttien muutoksen jälkeen (linkkikortit.rs).
pub async fn paivita_kortit(state: &AppState) {
    paivita_liitannaiset(state).await;
}

fn oidc_from(state: &AppState, arvo: &Value, sal: &Salaisuudet) -> AppResult<Oidc> {
    let issuer = s(arvo, "issuer");
    if !(issuer.starts_with("https://") || issuer.starts_with("http://")) {
        return Err(AppError::BadRequest("OIDC: issuer-osoite (https://…)".into()));
    }
    let client_id = s(arvo, "clientId");
    let secret = sal.get("clientSecret").cloned().unwrap_or_default();
    if client_id.is_empty() || secret.is_empty() {
        return Err(AppError::BadRequest("OIDC: client id ja client secret".into()));
    }
    let redirect = state.redirect_uri().ok_or(AppError::Conflict("aseta palvelimen osoite ennen kertakirjautumista"))?;
    let scopes = Some(s(arvo, "scopes")).filter(|x| !x.is_empty()).unwrap_or_else(|| "openid profile email".into());
    let claim = Some(s(arvo, "groupsClaim")).filter(|x| !x.is_empty()).unwrap_or_else(|| "groups".into());
    let allowed: Vec<String> = s(arvo, "allowedGroups").split(',').map(|g| g.trim().to_string()).filter(|g| !g.is_empty()).collect();
    let allowed = if allowed.is_empty() { vec!["role-admin".into(), "role-user".into()] } else { allowed };
    let admin = Some(s(arvo, "adminGroup")).filter(|x| !x.is_empty()).unwrap_or_else(|| "role-admin".into());
    Oidc::new(&issuer, &client_id, &secret, &scopes, &redirect, &claim, allowed, &admin, &s(arvo, "label")).map_err(AppError::Internal)
}

/// Rakentaa OIDC:n uudelleen (osoite muuttui): ympäristöstä tai kannasta.
pub async fn rakenna_oidc(state: &AppState) {
    let c = &state.cfg;
    if let Some(o) = &c.oidc {
        match state.redirect_uri() {
            Some(r) => match Oidc::new(
                &o.issuer,
                &o.client_id,
                &o.client_secret,
                &c.oidc_scopes,
                &r,
                &c.oidc_groups_claim,
                c.allowed_groups.clone(),
                &c.admin_group,
                "",
            ) {
                Ok(x) => state.oidc.set(Some(x)),
                Err(e) => tracing::warn!(virhe = %e, "OIDC:tä ei voitu rakentaa uudelleen"),
            },
            None => state.oidc.set(None),
        }
        return;
    }
    if let Some(r) = lue(&state.db, &state.keys, "oidc").await {
        match oidc_from(state, &r.arvo, &r.salaisuudet) {
            Ok(x) => state.oidc.set(Some(x)),
            Err(e) => {
                tracing::warn!(virhe = %e, "OIDC pois: asetus ei kelpaa");
                state.oidc.set(None);
            }
        }
    }
}

/// Ottaa yhden ryhmän käyttöön (tarkistus tehty ennen).
async fn kayttoon(state: &AppState, ryhma: &str, arvo: &Value, sal: &Salaisuudet) -> AppResult<()> {
    match ryhma {
        "osoite" => {
            let u = match s(arvo, "url") {
                x if x.is_empty() => None,
                x => Some(http_url(&x, "osoite", false)?),
            };
            *state.julkinen.write().expect("osoitteen lukko") = u;
            rakenna_oidc(state).await;
        }
        "seerr" => {
            let c = seerr_config(arvo, sal)?;
            if c.wish_user == 0 {
                return Err(AppError::BadRequest("valitse Seerrin toivekäyttäjä".into()));
            }
            state.seerr.set(Some(crate::seerr::Seerr::new(&c).map_err(AppError::Internal)?));
        }
        "sonarr" | "radarr" => paivita_liitannaiset(state).await,
        "romm" => {
            let c = romm_from(state, arvo, sal)?;
            state.romm.set(Some(crate::pelit::Romm::new(&c).map_err(AppError::Internal)?));
        }
        "immich" => {
            let c = immich_from(arvo)?;
            state.immich.set(Some(crate::kuvat::Immich::new(&c).map_err(AppError::Internal)?));
        }
        "opensubtitles" => {
            let c = subtitles_from(state, arvo, sal)?;
            state.tekstitys.set(Some(crate::tekstitys::Tekstitys::new(&c).map_err(AppError::Internal)?));
        }
        "oidc" => state.oidc.set(Some(oidc_from(state, arvo, sal)?)),
        "viritin" => {
            let mut lt = state.cfg.livetv.clone();
            lt.tuners = tuners_from(arvo, &state.cfg.livetv).map_err(|e| AppError::BadRequest(e.to_string()))?;
            let opas = s(arvo, "guide");
            if !opas.is_empty() {
                lt.guide_path = Some(opas);
            }
            if lt.recording_path.is_none() {
                lt.recording_path = Some("/recordings".into());
            }
            // 0.8.0: esimerkki on käytössä, kun sen rivi on lähteissä (Jellyfin hakee listan ja oppaan alla).
            state.esimerkki_opas.aseta(crate::esimerkki::valmistele(&mut lt));
            if state.jf.status().await.ready {
                state.jf.ensure_livetv(&lt).await?;
            }
            let ennen: Vec<&str> = state.cfg.livetv.tuners.iter().map(|t| t.url.as_str()).collect();
            let nyt: Vec<&str> = lt.tuners.iter().map(|t| t.url.as_str()).collect();
            if ennen != nyt {
                state.restart_needed.store(true, Ordering::Relaxed);
            }
        }
        "kiihdytys" => {
            let hw = s(arvo, "hwaccel");
            state.jf.set_hwaccel(&hw).await?;
        }
        "ominaisuudet" => {
            let o: Ominaisuudet = serde_json::from_value(arvo.clone()).map_err(|e| AppError::BadRequest(e.to_string()))?;
            *state.ominaisuudet.write().expect("kytkinten lukko") = o;
        }
        _ => return Err(AppError::NotFound),
    }
    Ok(())
}

fn romm_from(state: &AppState, arvo: &Value, sal: &Salaisuudet) -> AppResult<crate::config::RommConfig> {
    let url = s(arvo, "url");
    let key = sal.get("apiKey").cloned().unwrap_or_default();
    if url.is_empty() || key.is_empty() {
        return Err(AppError::BadRequest("RomM: osoite ja API-tunnus".into()));
    }
    let public = s(arvo, "publicUrl");
    crate::config::romm_config(&url, Some(&public), key, state.cfg.dev_mode).map_err(|e| AppError::BadRequest(format!("{e:#}")))
}

/// Deplex 0.20: Immichin osoitteet ylläpidosta. Avaimia ei ole: jokainen tilin pääprofiili liittää omansa.
fn immich_from(arvo: &Value) -> AppResult<crate::config::ImmichConfig> {
    let url = s(arvo, "url");
    if url.is_empty() {
        return Err(AppError::BadRequest("Immich: osoite".into()));
    }
    let public = s(arvo, "publicUrl");
    crate::config::immich_config(&url, Some(&public)).map_err(|e| AppError::BadRequest(format!("{e:#}")))
}

fn subtitles_from(state: &AppState, arvo: &Value, sal: &Salaisuudet) -> AppResult<crate::config::SubtitlesConfig> {
    let user = s(arvo, "username");
    let pass = sal.get("password").cloned().unwrap_or_default();
    let key = sal.get("apiKey").cloned().unwrap_or_default();
    if user.is_empty() || pass.is_empty() || key.is_empty() {
        return Err(AppError::BadRequest("OpenSubtitles: käyttäjätunnus, salasana ja API-avain".into()));
    }
    crate::config::subtitles_config(user, pass, key, state.cfg.dev_mode).map_err(AppError::Internal)
}

// ---------------------------------------------------------------- tarkistukset

fn http_client() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(8))
        .user_agent(concat!("deplex/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| AppError::Internal(e.into()))
}

/// Kokeilee yhteyden ennen tallennusta. Palauttaa näytettävän tiedon (versio, käyttäjät).
async fn testaa(state: &AppState, ryhma: &str, arvo: &Value, sal: &Salaisuudet) -> AppResult<Value> {
    match ryhma {
        "seerr" => {
            let c = seerr_config(arvo, sal)?;
            let seerr = crate::seerr::Seerr::new(&c).map_err(AppError::Internal)?;
            let version = seerr.version().await.ok_or_else(|| AppError::Upstream("Seerr ei vastannut (osoite?)".into()))?;
            let users = seerr.users().await.map_err(|_| AppError::Upstream("Seerr hylkäsi API-avaimen".into()))?;
            Ok(json!({
                "version": version,
                "users": users.iter().map(|(id, name, admin)| json!({ "id": id, "name": name, "admin": admin })).collect::<Vec<_>>(),
            }))
        }
        "sonarr" | "radarr" => {
            let url = http_url(&s(arvo, "url"), "osoite", false)?;
            let key = sal.get("apiKey").cloned().unwrap_or_default();
            let r = http_client()?
                .get(format!("{}/api/v3/system/status", url.as_str().trim_end_matches('/')))
                .header("X-Api-Key", key)
                .send()
                .await
                .map_err(|e| AppError::Upstream(format!("ei yhteyttä: {}", e.without_url())))?;
            match r.status().as_u16() {
                200 => {
                    let v: Value = r.json().await.unwrap_or(Value::Null);
                    Ok(json!({ "version": v["version"], "appName": v["appName"] }))
                }
                401 | 403 => Err(AppError::Upstream("API-avain hylättiin".into())),
                n => Err(AppError::Upstream(format!("palvelu vastasi {n}"))),
            }
        }
        "romm" => {
            let c = romm_from(state, arvo, sal)?;
            let romm = crate::pelit::Romm::new(&c).map_err(AppError::Internal)?;
            match romm.lista(crate::pelit::Lista::Latest).await {
                Ok(pelit) => Ok(json!({ "games": pelit.len() })),
                Err(e) if e.ends_with(" 401") || e.ends_with(" 403") => Err(AppError::Upstream("RomM hylkäsi API-tunnuksen".into())),
                Err(e) => Err(AppError::Upstream(e)),
            }
        }
        "immich" => {
            let c = immich_from(arvo)?;
            let im = crate::kuvat::Immich::new(&c).map_err(AppError::Internal)?;
            let versio = im.versio().await.map_err(AppError::Upstream)?;
            Ok(json!({ "version": versio }))
        }
        "opensubtitles" => {
            let c = subtitles_from(state, arvo, sal)?;
            crate::tekstitys::OpenSubtitles::new(&c).map_err(AppError::Internal)?.tarkista().await?;
            Ok(json!({ "ok": true }))
        }
        "oidc" => {
            let o = oidc_from(state, arvo, sal)?;
            let d = o.discovery().await.map_err(|e| AppError::Upstream(format!("discovery: {e}")))?;
            Ok(json!({ "issuer": d.issuer, "redirectUri": state.redirect_uri() }))
        }
        _ => Ok(json!({})),
    }
}

// ---------------------------------------------------------------- näkymä

fn oikeus(auth: &Auth) -> AppResult<()> {
    if !auth.is_admin() || auth.is_device() {
        return Err(AppError::Forbidden("vaatii ylläpitäjän"));
    }
    // Asennusvelhossa ylläpitäjällä ei vielä ole valittua profiilia; muuten vain pääprofiili.
    match &auth.profile {
        None => Ok(()),
        Some(p) if p.is_owner() => Ok(()),
        Some(_) => Err(AppError::Forbidden("ylläpito vaatii pääprofiilin")),
    }
}

async fn nakyma(state: &AppState, ryhma: &str) -> Value {
    let lukko = lukittu(state, ryhma);
    let r = lue(&state.db, &state.keys, ryhma).await;
    let arvo = r.as_ref().map(|r| r.arvo.clone()).unwrap_or(json!({}));
    let sal = r.as_ref().map(|r| r.salaisuudet.clone()).unwrap_or_default();
    let has = |k: &str| sal.get(k).is_some_and(|v| !v.is_empty());
    let c = &state.cfg;
    match ryhma {
        "osoite" => json!({
            "locked": lukko,
            "url": state.public_url().map(|u| u.as_str().trim_end_matches('/').to_string()),
            "https": state.cookie_secure(),
        }),
        "seerr" => json!({
            "locked": lukko,
            "active": state.seerr.is_some(),
            "url": if lukko { c.seerr.as_ref().map(|x| x.url.to_string()) } else { Some(s(&arvo, "url")).filter(|x| !x.is_empty()) },
            "publicUrl": s(&arvo, "publicUrl"),
            "wishUser": arvo["wishUser"],
            "adminUser": arvo["adminUser"],
            "hasKey": lukko || has("apiKey"),
        }),
        "sonarr" | "radarr" => json!({
            "locked": lukko,
            "active": r.is_some() || lukko,
            "url": s(&arvo, "url"),
            "publicUrl": s(&arvo, "publicUrl"),
            "hasKey": has("apiKey"),
        }),
        "romm" => json!({
            "locked": lukko,
            "active": state.romm.is_some(),
            "url": if lukko { c.romm.as_ref().map(|x| x.url.as_str().trim_end_matches('/').to_string()) } else { Some(s(&arvo, "url")).filter(|x| !x.is_empty()) },
            "publicUrl": if lukko { c.romm.as_ref().and_then(|x| x.public_url.as_ref()).map(|u| u.as_str().trim_end_matches('/').to_string()).unwrap_or_default() } else { s(&arvo, "publicUrl") },
            "hasKey": lukko || has("apiKey"),
        }),
        "immich" => json!({
            "locked": lukko,
            "active": state.immich.is_some(),
            "url": if lukko { c.immich.as_ref().map(|x| x.url.as_str().trim_end_matches('/').to_string()) } else { Some(s(&arvo, "url")).filter(|x| !x.is_empty()) },
            "publicUrl": if lukko { c.immich.as_ref().map(|x| x.julkinen.as_str().trim_end_matches('/').to_string()).unwrap_or_default() } else { s(&arvo, "publicUrl") },
        }),
        "opensubtitles" => json!({
            "locked": lukko,
            "active": state.tekstitys.is_some(),
            "username": if lukko { c.subtitles.as_ref().map(|x| x.username.clone()).unwrap_or_default() } else { s(&arvo, "username") },
            "hasPassword": lukko || has("password"),
            "hasKey": lukko || has("apiKey"),
        }),
        "oidc" => json!({
            "locked": lukko,
            "active": state.oidc.is_some(),
            "issuer": if lukko { c.oidc.as_ref().map(|o| o.issuer.clone()).unwrap_or_default() } else { s(&arvo, "issuer") },
            "clientId": if lukko { c.oidc.as_ref().map(|o| o.client_id.clone()).unwrap_or_default() } else { s(&arvo, "clientId") },
            "scopes": s(&arvo, "scopes"),
            "groupsClaim": s(&arvo, "groupsClaim"),
            "allowedGroups": s(&arvo, "allowedGroups"),
            "adminGroup": s(&arvo, "adminGroup"),
            "label": s(&arvo, "label"),
            "hasSecret": lukko || has("clientSecret"),
            "redirectUri": state.redirect_uri(),
        }),
        "viritin" => json!({
            "locked": lukko,
            "tuners": c.livetv.tuners.iter().map(tuner_json).collect::<Vec<_>>(),
            // 0.8.0: tallennetut rivit (vanha esimerkki-kytkin rivinä).
            "saved": tuners_from(&arvo, &c.livetv).map(|t| t.iter().map(tuner_json).collect::<Vec<_>>()).unwrap_or_default(),
            "guide": if lukko { c.livetv.guide_path.clone().unwrap_or_default() } else { s(&arvo, "guide") },
            // Esimerkkikanava (EbS, CC BY 4.0): valmis rivi lisättäväksi ja sen lähdetiedot.
            "esimerkkiTiedot": {
                "nimi": crate::esimerkki::NIMI,
                "numero": crate::esimerkki::NUMERO,
                "lahde": crate::esimerkki::LAHDE,
                "ehdot": crate::esimerkki::EHDOT,
                "lisenssi": crate::esimerkki::attribuutio(time::OffsetDateTime::now_utc().year()),
                "rivi": tuner_json(&crate::esimerkki::rivi(&c.livetv)),
                "m3uPolku": "/api/livetv/esimerkki.m3u",
                "opasPolku": "/api/livetv/esimerkki.xml",
            },
        }),
        "kiihdytys" => {
            let devices = state.jf.gpu_devices().await;
            let nvidia = devices.iter().any(|d| d.contains("nvidia"));
            let dri = devices.iter().any(|d| d.contains("/dri/"));
            let mut options = vec!["none"];
            if nvidia {
                options.push("nvenc");
            }
            if dri {
                options.extend(["qsv", "vaapi"]);
            }
            json!({
                "locked": lukko,
                "current": state.jf.hwaccel().await,
                "devices": devices,
                "options": options,
                "engineReady": state.jf.status().await.ready,
            })
        }
        "ominaisuudet" => serde_json::to_value(state.ominaisuudet.read().expect("kytkinten lukko").clone()).unwrap_or_default(),
        _ => Value::Null,
    }
}

/// `GET /api/admin/jarjestelma`: kaikki ryhmät (ei salaisuuksia).
pub async fn hae(State(state): State<AppState>, auth: Auth) -> AppResult<Json<Value>> {
    oikeus(&auth)?;
    let mut out = serde_json::Map::new();
    for r in RYHMAT {
        out.insert((*r).to_string(), nakyma(&state, r).await);
    }
    out.insert("restartNeeded".into(), json!(state.restart_needed.load(Ordering::Relaxed)));
    Ok(Json(Value::Object(out)))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields, rename = "JarjestelmaTallennus"))]
pub struct Tallennus {
    #[serde(default)]
    arvo: Value,
    /// Uudet salaisuudet; puuttuva tai tyhjä kenttä = säilytetään tallennettu.
    #[serde(default)]
    salaisuudet: Salaisuudet,
    /// Tallenna, vaikka yhteystesti epäonnistuu (esim. palvelu ei ole vielä käynnissä).
    #[serde(default)]
    pakota: bool,
}

const SALAISUUDET: &[(&str, &[&str])] = &[
    ("seerr", &["apiKey"]),
    ("sonarr", &["apiKey"]),
    ("radarr", &["apiKey"]),
    ("romm", &["apiKey"]),
    ("opensubtitles", &["password", "apiKey"]),
    ("oidc", &["clientSecret"]),
];

fn salliut(ryhma: &str) -> &'static [&'static str] {
    SALAISUUDET.iter().find(|(r, _)| *r == ryhma).map(|(_, k)| *k).unwrap_or(&[])
}

async fn yhdista(state: &AppState, ryhma: &str, uudet: Salaisuudet) -> AppResult<Salaisuudet> {
    let mut sal = lue(&state.db, &state.keys, ryhma).await.map(|r| r.salaisuudet).unwrap_or_default();
    for (k, v) in uudet {
        if !salliut(ryhma).contains(&k.as_str()) {
            return Err(AppError::BadRequest(format!("tuntematon salaisuus {k}")));
        }
        let v = v.trim().to_string();
        if !v.is_empty() {
            sal.insert(k, v);
        }
    }
    Ok(sal)
}

fn tarkista_arvo(ryhma: &str, arvo: &Value, lt: &LiveTvConfig) -> AppResult<Value> {
    match ryhma {
        "osoite" => {
            let url = s(arvo, "url");
            let u = http_url(&url, "osoite", false)?;
            if u.path() != "/" && !u.path().is_empty() {
                return Err(AppError::BadRequest("osoite ilman polkua, esim. https://media.example.org".into()));
            }
            Ok(json!({ "url": u.origin().ascii_serialization() }))
        }
        "viritin" => {
            if !matches!(arvo["esimerkki"], Value::Null | Value::Bool(_)) {
                return Err(AppError::BadRequest("esimerkki: true tai false".into()));
            }
            // Vanha kytkin (0.6–0.7) muuttuu riviksi; tallennetaan pelkät rivit.
            let t = tuners_from(arvo, lt).map_err(|e| AppError::BadRequest(e.to_string()))?;
            Ok(json!({ "tuners": t.iter().map(tuner_json).collect::<Vec<_>>(), "guide": s(arvo, "guide") }))
        }
        "kiihdytys" => {
            let hw = s(arvo, "hwaccel");
            if !matches!(hw.as_str(), "none" | "nvenc" | "qsv" | "vaapi") {
                return Err(AppError::BadRequest("kiihdytys: none, nvenc, qsv tai vaapi".into()));
            }
            Ok(json!({ "hwaccel": hw }))
        }
        "ominaisuudet" => {
            let o: Ominaisuudet = serde_json::from_value(arvo.clone()).map_err(|e| AppError::BadRequest(e.to_string()))?;
            for u in [&o.tv_url, &o.mobiili_url] {
                if !u.is_empty() && !(u.starts_with("https://") || u.starts_with("http://")) {
                    return Err(AppError::BadRequest("latauslinkki: http(s)-osoite".into()));
                }
            }
            Ok(serde_json::to_value(o).unwrap_or_default())
        }
        "seerr" | "sonarr" | "radarr" | "romm" | "immich" | "opensubtitles" | "oidc" => {
            let mut v = arvo.as_object().cloned().unwrap_or_default();
            v.retain(|k, _| {
                matches!(
                    k.as_str(),
                    "url" | "publicUrl" | "wishUser" | "adminUser" | "username" | "issuer" | "clientId" | "scopes" | "groupsClaim" | "allowedGroups" | "adminGroup" | "label"
                )
            });
            Ok(Value::Object(v))
        }
        _ => Err(AppError::NotFound),
    }
}

/// `POST /api/admin/jarjestelma/{ryhma}/testaa`: kokeilee yhteyden tallentamatta (esim. hakee Seerrin käyttäjät).
pub async fn testaa_kasittelija(State(state): State<AppState>, auth: Auth, Path(ryhma): Path<String>, Json(b): Json<Tallennus>) -> AppResult<Json<Value>> {
    oikeus(&auth)?;
    if !RYHMAT.contains(&ryhma.as_str()) {
        return Err(AppError::NotFound);
    }
    let arvo = tarkista_arvo(&ryhma, &b.arvo, &state.cfg.livetv)?;
    let sal = yhdista(&state, &ryhma, b.salaisuudet).await?;
    Ok(Json(testaa(&state, &ryhma, &arvo, &sal).await?))
}

/// `PUT /api/admin/jarjestelma/{ryhma}`: tarkistaa, kokeilee yhteyden, tallentaa ja ottaa käyttöön heti.
pub async fn tallenna(
    State(state): State<AppState>,
    auth: Auth,
    headers: HeaderMap,
    Path(ryhma): Path<String>,
    Json(b): Json<Tallennus>,
) -> AppResult<Response> {
    oikeus(&auth)?;
    if !RYHMAT.contains(&ryhma.as_str()) {
        return Err(AppError::NotFound);
    }
    if lukittu(&state, &ryhma) {
        return Err(AppError::Conflict("asetettu pinon ympäristömuuttujissa"));
    }
    let arvo = tarkista_arvo(&ryhma, &b.arvo, &state.cfg.livetv)?;
    let sal = yhdista(&state, &ryhma, b.salaisuudet).await?;
    let mut testi = Value::Null;
    if !b.pakota {
        match testaa(&state, &ryhma, &arvo, &sal).await {
            Ok(v) => testi = v,
            Err(e) => {
                let viesti = match &e {
                    AppError::Upstream(m) | AppError::BadRequest(m) => m.clone(),
                    AppError::Conflict(m) => (*m).to_string(),
                    _ => "yhteystesti epäonnistui".into(),
                };
                return Ok((StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "error": "test_failed", "message": viesti }))).into_response());
            }
        }
    }
    // Seerr: toivekäyttäjä on pakollinen ennen käyttöönottoa (muuten perheen toiveet menisivät ylläpitäjänä).
    if ryhma == "seerr" && arvo["wishUser"].as_u64().unwrap_or(0) == 0 {
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "error": "wish_user", "message": "valitse toivekäyttäjä", "test": testi }))).into_response());
    }
    let vanha_osoite = state.public_origin();
    kirjoita(&state, &ryhma, &arvo, &sal).await?;
    kayttoon(&state, &ryhma, &arvo, &sal).await?;
    crate::db::audit(&state.db, Some(auth.account.id), auth.profile.as_ref().map(|p| p.id), "jarjestelma_tallennus", json!({ "ryhma": ryhma })).await;
    tracing::info!(tapahtuma = "jarjestelma_tallennus", ryhma = %ryhma, "ylläpitäjä tallensi järjestelmäasetuksen");
    let mut out = json!({ "ok": true, "group": nakyma(&state, &ryhma).await, "test": testi, "restartNeeded": state.restart_needed.load(Ordering::Relaxed) });
    if ryhma == "osoite" && vanha_osoite != state.public_origin() {
        // Selain jatkaa nykyisessä osoitteessa; uusi osoite toimii, kun nimi ja välityspalvelin ovat valmiit.
        let host = headers.get(axum::http::header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
        out["note"] = json!(format!("Osoite vaihtui. Tämä selain jatkaa osoitteessa {host}; avaa uusi osoite, kun se on valmis."));
    }
    Ok(Json(out).into_response())
}

/// `DELETE /api/admin/jarjestelma/{ryhma}`: poistaa tallennetun asetuksen ja kytkee ominaisuuden pois.
pub async fn poista_kasittelija(State(state): State<AppState>, auth: Auth, Path(ryhma): Path<String>) -> AppResult<StatusCode> {
    oikeus(&auth)?;
    if !RYHMAT.contains(&ryhma.as_str()) {
        return Err(AppError::NotFound);
    }
    if lukittu(&state, &ryhma) {
        return Err(AppError::Conflict("asetettu pinon ympäristömuuttujissa"));
    }
    poista(&state, &ryhma).await?;
    match ryhma.as_str() {
        "osoite" => {
            *state.julkinen.write().expect("osoitteen lukko") = None;
            rakenna_oidc(&state).await;
        }
        "seerr" => state.seerr.set(None),
        "romm" => state.romm.set(None),
        "immich" => state.immich.set(None),
        "opensubtitles" => state.tekstitys.set(None),
        "oidc" => state.oidc.set(None),
        "sonarr" | "radarr" => paivita_liitannaiset(&state).await,
        "kiihdytys" => state.jf.set_hwaccel(&state.cfg.jellyfin_hwaccel).await?,
        "ominaisuudet" => *state.ominaisuudet.write().expect("kytkinten lukko") = Ominaisuudet::default(),
        "viritin" => {
            state.esimerkki_opas.aseta(false);
            if !state.cfg.livetv.tuners.is_empty() {
                state.restart_needed.store(true, Ordering::Relaxed);
            }
        }
        _ => {}
    }
    crate::db::audit(&state.db, Some(auth.account.id), auth.profile.as_ref().map(|p| p.id), "jarjestelma_poisto", json!({ "ryhma": ryhma })).await;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/admin/jarjestelma/uudelleenkaynnistys`: ydin sammuu hallitusti; Docker (`restart: unless-stopped`)
/// käynnistää sen uudelleen muutamassa sekunnissa. Käynnissä olevat toistot katkeavat hetkeksi.
pub async fn uudelleenkaynnistys(State(state): State<AppState>, auth: Auth) -> AppResult<StatusCode> {
    oikeus(&auth)?;
    crate::db::audit(&state.db, Some(auth.account.id), auth.profile.as_ref().map(|p| p.id), "uudelleenkaynnistys", json!({})).await;
    tracing::warn!(tapahtuma = "uudelleenkaynnistys", "ylläpitäjä käynnisti ytimen uudelleen");
    tokio::spawn(async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        std::process::exit(0);
    });
    Ok(StatusCode::ACCEPTED)
}

/// Kytkinten tarkistus reiteille: cast, etätoisto ja lataus pois → 404.
pub async fn kytkimet(State(state): State<AppState>, req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let path = req.uri().path();
    let o = state.ominaisuudet.read().expect("kytkinten lukko").clone();
    let pois = (!o.cast && (path.starts_with("/api/cast/") || path.starts_with("/api/etatoisto") || path.starts_with("/api/laite/etatoisto")))
        || (!o.lataus && path.starts_with("/api/items/") && path.ends_with("/lataus"));
    if pois {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "feature_off" }))).into_response();
    }
    next.run(req).await
}

/// Käyttöliittymälle `GET /api/config`: kytkimet ja sovellusten latauslinkit.
pub fn julkiset(state: &AppState) -> Value {
    let o = state.ominaisuudet.read().expect("kytkinten lukko").clone();
    json!({
        "cast": o.cast,
        "download": o.lataus,
        "tvApp": if o.tv_linkki && !o.tv_url.is_empty() { Some(o.tv_url) } else { None },
        "mobileApp": if o.mobiili_linkki && !o.mobiili_url.is_empty() { Some(o.mobiili_url) } else { None },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virittimet_tarkistetaan() {
        let ok = json!({ "tuners": [{ "name": "Antenni", "kind": "hdhomerun", "url": "http://192.0.2.10", "count": 2 }] });
        assert_eq!(tuners_from(&ok, &LiveTvConfig::default()).unwrap().len(), 1);
        let huono = json!({ "tuners": [{ "name": "X", "kind": "dvb", "url": "http://a", "count": 1 }] });
        assert!(tuners_from(&huono, &LiveTvConfig::default()).is_err());
        let pipe = json!({ "tuners": [{ "name": "A|B", "kind": "m3u", "url": "/livetv/a.m3u", "count": 1 }] });
        assert_eq!(tuners_from(&pipe, &LiveTvConfig::default()).unwrap()[0].name, "A B");
        // 0.8.0: vanha esimerkki-kytkin muuttuu riviksi, eikä rivi tule kahdesti.
        let lt = LiveTvConfig { sisainen_url: "http://deplex:8080".into(), ..Default::default() };
        let vanha = json!({ "tuners": [], "esimerkki": true });
        let t = tuners_from(&vanha, &lt).unwrap();
        assert_eq!(t, vec![crate::esimerkki::rivi(&lt)]);
        let tallennettu = tarkista_arvo("viritin", &vanha, &lt).unwrap();
        assert!(tallennettu.get("esimerkki").is_none(), "kytkin ei tallennu");
        assert_eq!(tallennettu["tuners"][0]["guide"], "http://deplex:8080/api/livetv/esimerkki.xml");
        assert_eq!(tuners_from(&json!({ "tuners": tallennettu["tuners"], "esimerkki": true }), &lt).unwrap().len(), 1);
        let muokattu = json!({ "tuners": [{ "name": "EU-TV", "kind": "m3u", "url": "http://deplex:8080/api/livetv/esimerkki.m3u", "count": 1, "guide": "" }] });
        let m = tuners_from(&muokattu, &lt).unwrap();
        assert_eq!((m[0].name.as_str(), m[0].count, m[0].guide.clone()), ("EU-TV", 1, None), "muokattava kuin mikä tahansa rivi");
    }

    #[test]
    fn osoite_ilman_polkua() {
        assert_eq!(tarkista_arvo("osoite", &json!({ "url": "https://media.example.org/" }), &LiveTvConfig::default()).unwrap()["url"], "https://media.example.org");
        assert!(tarkista_arvo("osoite", &json!({ "url": "https://media.example.org/x" }), &LiveTvConfig::default()).is_err());
        assert!(tarkista_arvo("osoite", &json!({ "url": "ftp://x" }), &LiveTvConfig::default()).is_err());
    }

    #[test]
    fn kytkimet_oletus() {
        let o: Ominaisuudet = serde_json::from_value(json!({ "cast": false })).unwrap();
        assert!(!o.cast && o.lataus && o.tv_linkki && o.tv_url == TV_SOVELLUS_OLETUS);
        assert!(tarkista_arvo("ominaisuudet", &json!({ "tvUrl": "javascript:alert(1)" }), &LiveTvConfig::default()).is_err());
    }

    #[test]
    fn tuntematon_salaisuus() {
        assert!(salliut("seerr").contains(&"apiKey"));
        assert!(salliut("osoite").is_empty());
    }
}
