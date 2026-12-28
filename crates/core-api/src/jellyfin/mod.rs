//! Jellyfin päättömänä moottorina (arkkitehtuurin vaihtoehto B).
//!
//! Jellyfin ei näy internetiin eikä kotiverkkoon: vain ydin puhuu sille
//! sisäverkossa. Ydin alustaa palvelimen itse (asennusvelho, asetukset,
//! kirjastot) ja luo jokaiselle profiilille oman Jellyfin-käyttäjän, jonka
//! salasanaa kukaan ei näe. Lapsiprofiilien rajaukset asetetaan myös
//! Jellyfinin omaan käyttäjäpolitiikkaan, joten moottori valvoo ne itsekin.

pub mod profile;

use std::time::Duration;

use anyhow::{Context, anyhow};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::sync::RwLock;

use crate::config::{Config, LibrarySpec, LiveTvConfig};

/// Jellyfinin laitetunnisteet: "media-ydin" säilyy tahallaan, jotta vanhojen asennusten tokenit ja
/// laitemerkinnät pysyvät voimassa (laite = CLIENT + DEVICE_ID). Muutetaan vasta pääversiossa 2.0.
pub const CLIENT: &str = "media-ydin";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const ADMIN_DEVICE_ID: &str = "media-ydin-yllapito";
/// Kirjastojen ajastettu skannaus klo 04.30 (palvelimen paikallista aikaa).
const SCAN_TIME_OF_DAY_TICKS: i64 = (4 * 3600 + 30 * 60) * 10_000_000;
/// Ohjelmaoppaan päivitys klo 03.45: media-opas hakee uuden oppaan klo 03.15.
const GUIDE_TIME_OF_DAY_TICKS: i64 = (3 * 3600 + 45 * 60) * 10_000_000;
/// beta.49 (P-TRICKPLAY A, päätös 8.11.2026): aikajanan esikatselukuvat Jellyfinin ajastetulla tehtävällä klo 02.00,
/// enintään 5 h yössä. Tehtävä ohittaa valmiit videot, joten seuraava yö jatkaa siitä, mihin edellinen jäi.
pub const TRICKPLAY_TASK: &str = "RefreshTrickplayImages";
const TRICKPLAY_TIME_OF_DAY_TICKS: i64 = 2 * 3600 * 10_000_000;
const TRICKPLAY_MAX_RUNTIME_TICKS: i64 = 5 * 3600 * 10_000_000;
/// Esikatselukuvien muoto (Jellyfinin oletukset, kirjoitetaan silti): 320 px leveät kuvat 10 s välein 10 × 10 -arkeiksi.
pub const TRICKPLAY_WIDTH: i64 = 320;
pub const TRICKPLAY_INTERVAL_MS: i64 = 10_000;
/// Tallennukset alkavat 2 minuuttia etuajassa ja jatkuvat 5 minuuttia yli:
/// lähetykset harvoin osuvat oppaan minuutilleen.
const RECORDING_PRE_PADDING_SECS: i64 = 120;
const RECORDING_POST_PADDING_SECS: i64 = 300;

#[derive(Debug, thiserror::Error)]
pub enum JfError {
    #[error("Jellyfin ei hyväksynyt tunnistetta")]
    Unauthorized,
    #[error("Jellyfin: ei löytynyt")]
    NotFound,
    #[error("Jellyfin vastasi {0}")]
    Status(StatusCode),
    #[error("yhteys Jellyfiniin: {0}")]
    Transport(#[from] reqwest::Error),
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

impl From<JfError> for crate::error::AppError {
    fn from(e: JfError) -> Self {
        match e {
            JfError::NotFound => crate::error::AppError::NotFound,
            other => crate::error::AppError::Upstream(other.to_string()),
        }
    }
}

pub type JfResult<T> = Result<T, JfError>;

/// Profiilin istuntokohtainen Jellyfin-tunniste.
#[derive(Clone, Debug)]
pub struct UserCtx {
    pub user_id: String,
    pub token: String,
    pub device_id: String,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub ready: bool,
    pub version: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct RatingLevel {
    pub level: &'static str,
    pub score: i64,
    #[serde(rename = "subScore")]
    pub sub_score: Option<i64>,
}

pub const FINNISH_LEVELS: [&str; 5] = ["S", "7", "12", "16", "18"];

pub struct Jellyfin {
    base: String,
    api: reqwest::Client,
    streams: reqwest::Client,
    admin_user: String,
    admin_password: String,
    /// Metatietojen kieli ja maa (`DEPLEX_LANG`, `DEPLEX_METADATA_COUNTRY`).
    lang: String,
    country: String,
    admin_token: RwLock<Option<String>>,
    status: RwLock<EngineStatus>,
    ratings: RwLock<Vec<RatingLevel>>,
    /// 1.2: tason Jellyfin-nimi (esim. FI-K-12) kirjaston ikärajasuodattimelle (`maxOfficialRating`).
    rating_names: RwLock<std::collections::HashMap<&'static str, String>>,
    /// Yhdistetyt kirjastot (vanhan kirjaston tunniste → uuden nimi), joiden profiilien
    /// kirjastovalinnat ydin siirtää alustuksen jälkeen.
    library_moves: RwLock<Vec<LibraryMove>>,
    /// 0.44.0: uusien kirjastojen skannaus on pyydetty eikä sen läpimenoa ole vielä varmistettu.
    scan_requested: std::sync::atomic::AtomicBool,
    /// Transkoodauksen kiihdytys (`none`, `nvenc`, `qsv`, `vaapi`). Ympäristöstä tai ylläpidosta (Deplex 0.3),
    /// vaihdettavissa ajon aikana.
    hwaccel: RwLock<String>,
}

/// Kirjasto, jonka kaikki kansiot siirtyivät toiseen kirjastoon.
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryMove {
    pub from_id: String,
    pub from_name: String,
    pub to_name: String,
}

/// Kirjasto, jota ei ole asetuksissa mutta jonka jokainen kansio kuuluu asetusten
/// samantyyppiseen kirjastoon, on yhdistetty siihen (esim. Elokuvat suomeksi → Elokuvat,
/// päätös 20.10.2026). Kirjastoa, jossa on yksikin muu kansio, ei kosketa: kirjoitusvirhe
/// asetuksissa ei voi poistaa kirjastoa.
pub fn absorbed_libraries(existing: &[Value], specs: &[LibrarySpec]) -> Vec<LibraryMove> {
    let mut out = Vec::new();
    for f in existing {
        let name = f["Name"].as_str().unwrap_or("");
        if name.is_empty() || specs.iter().any(|s| s.name.eq_ignore_ascii_case(name)) {
            continue;
        }
        let locations: Vec<&str> = f["Locations"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        if locations.is_empty() {
            continue;
        }
        let kind = f["CollectionType"].as_str().unwrap_or("");
        let target = specs.iter().find(|s| {
            s.collection_type.eq_ignore_ascii_case(kind) && locations.iter().all(|l| s.paths.iter().any(|p| p.trim_end_matches('/') == l.trim_end_matches('/')))
        });
        if let (Some(t), Some(id)) = (target, f["ItemId"].as_str()) {
            out.push(LibraryMove { from_id: id.to_string(), from_name: name.to_string(), to_name: t.name.clone() });
        }
    }
    out
}

/// Jellyfinin `Authorization: MediaBrowser ...` -otsake.
pub fn auth_header(device_name: &str, device_id: &str, token: Option<&str>) -> String {
    fn clean(s: &str) -> String {
        s.chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-'))
            .take(64)
            .collect()
    }
    let mut h = format!(
        r#"MediaBrowser Client="{CLIENT}", Device="{}", DeviceId="{}", Version="{VERSION}""#,
        clean(device_name),
        clean(device_id)
    );
    if let Some(t) = token {
        h.push_str(&format!(r#", Token="{}""#, clean(t)));
    }
    h
}

async fn into_json(resp: reqwest::Response) -> JfResult<Value> {
    let bytes = resp.bytes().await?;
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&bytes).map_err(|e| JfError::Other(anyhow!("Jellyfinin JSON: {e}")))
}

impl Jellyfin {
    fn cfg_lang(&self) -> &str {
        &self.lang
    }

    fn cfg_country(&self) -> &str {
        &self.country
    }

    pub fn new(cfg: &Config) -> anyhow::Result<Self> {
        let api = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(60))
            .build()?;
        // Striimeille ei kokonaisaikakatkaisua: elokuvan suora toisto voi kestää tunteja.
        let streams = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .pool_idle_timeout(Duration::from_secs(30))
            .build()?;
        Ok(Self {
            base: cfg.jellyfin_url.as_str().trim_end_matches('/').to_string(),
            api,
            streams,
            admin_user: cfg.jellyfin_admin_user.clone(),
            admin_password: cfg.jellyfin_admin_password.clone(),
            lang: cfg.lang.clone(),
            country: cfg.metadata_country.clone(),
            admin_token: RwLock::new(None),
            status: RwLock::new(EngineStatus::default()),
            ratings: RwLock::new(Vec::new()),
            rating_names: RwLock::new(std::collections::HashMap::new()),
            library_moves: RwLock::new(Vec::new()),
            scan_requested: std::sync::atomic::AtomicBool::new(false),
            hwaccel: RwLock::new(cfg.jellyfin_hwaccel.clone()),
        })
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn stream_client(&self) -> &reqwest::Client {
        &self.streams
    }

    pub async fn status(&self) -> EngineStatus {
        self.status.read().await.clone()
    }

    pub async fn ratings(&self) -> Vec<RatingLevel> {
        self.ratings.read().await.clone()
    }

    /// Ikärajatason (S, 7, 12, 16, 18) nimi Jellyfinin luettelossa; `None`, jos Jellyfin ei tunne sitä.
    pub async fn rating_name(&self, level: &str) -> Option<String> {
        self.rating_names.read().await.get(level).cloned()
    }

    async fn request(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
        auth: &str,
    ) -> JfResult<reqwest::Response> {
        let url = format!("{}{}", self.base, path);
        let mut rb = self.api.request(method, &url).header("Authorization", auth).query(query);
        if let Some(b) = body {
            rb = rb.json(b);
        }
        let resp = rb.send().await?;
        match resp.status() {
            s if s.is_success() => Ok(resp),
            StatusCode::UNAUTHORIZED => Err(JfError::Unauthorized),
            StatusCode::NOT_FOUND => Err(JfError::NotFound),
            s => Err(JfError::Status(s)),
        }
    }

    // ------------------------------------------------------------ ylläpito

    async fn admin_login(&self) -> JfResult<String> {
        let auth = auth_header("media-ydin", ADMIN_DEVICE_ID, None);
        let body = json!({ "Username": self.admin_user, "Pw": self.admin_password });
        let resp = self.request(Method::POST, "/Users/AuthenticateByName", &[], Some(&body), &auth).await?;
        let v = into_json(resp).await?;
        let token = v["AccessToken"]
            .as_str()
            .ok_or_else(|| anyhow!("Jellyfin ei palauttanut ylläpitäjän tunnistetta"))?
            .to_string();
        *self.admin_token.write().await = Some(token.clone());
        Ok(token)
    }

    async fn admin_token(&self) -> JfResult<String> {
        if let Some(t) = self.admin_token.read().await.clone() {
            return Ok(t);
        }
        self.admin_login().await
    }

    /// Ylläpitäjän otsake suoraan välitettäviä pyyntöjä varten (kuvat).
    pub async fn admin_header(&self) -> JfResult<String> {
        let token = self.admin_token().await?;
        Ok(auth_header("media-ydin", ADMIN_DEVICE_ID, Some(&token)))
    }

    pub async fn forget_admin_token(&self) {
        *self.admin_token.write().await = None;
    }

    /// Ylläpitäjän pyyntö. Vanhentunut tunniste uusitaan kerran.
    pub async fn admin(&self, method: Method, path: &str, query: &[(&str, String)], body: Option<&Value>) -> JfResult<Value> {
        for attempt in 0..2 {
            let token = self.admin_token().await?;
            let auth = auth_header("media-ydin", ADMIN_DEVICE_ID, Some(&token));
            match self.request(method.clone(), path, query, body, &auth).await {
                Err(JfError::Unauthorized) if attempt == 0 => {
                    *self.admin_token.write().await = None;
                }
                Ok(resp) => return into_json(resp).await,
                Err(e) => return Err(e),
            }
        }
        Err(JfError::Unauthorized)
    }

    /// 0.35.0: ylläpitäjän GET, jonka vastaus luetaan virtana (Jellyfinin lokitiedostot voivat olla kymmeniä megatavuja;
    /// 0.35.1 ei lue niitä kokonaan muistiin). Vanhentunut tunniste uusitaan kerran.
    pub async fn admin_response(&self, path: &str, query: &[(&str, String)]) -> JfResult<reqwest::Response> {
        for attempt in 0..2 {
            let token = self.admin_token().await?;
            let auth = auth_header("media-ydin", ADMIN_DEVICE_ID, Some(&token));
            match self.request(Method::GET, path, query, None, &auth).await {
                Err(JfError::Unauthorized) if attempt == 0 => {
                    *self.admin_token.write().await = None;
                }
                r => return r,
            }
        }
        Err(JfError::Unauthorized)
    }

    /// Profiilin pyyntö istunnon omalla tunnisteella.
    pub async fn user(
        &self,
        ctx: &UserCtx,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> JfResult<Value> {
        let auth = auth_header("Media-selain", &ctx.device_id, Some(&ctx.token));
        let resp = self.request(method, path, query, body, &auth).await?;
        into_json(resp).await
    }

    // ------------------------------------------------------------ käyttäjät

    /// Kirjautuu profiilin Jellyfin-käyttäjänä. Palauttaa tunnisteen.
    pub async fn authenticate(&self, username: &str, password: &str, device_id: &str) -> JfResult<String> {
        let auth = auth_header("Media-selain", device_id, None);
        let body = json!({ "Username": username, "Pw": password });
        let resp = self.request(Method::POST, "/Users/AuthenticateByName", &[], Some(&body), &auth).await?;
        let v = into_json(resp).await?;
        Ok(v["AccessToken"]
            .as_str()
            .ok_or_else(|| anyhow!("Jellyfin ei palauttanut tunnistetta"))?
            .to_string())
    }

    /// Mitätöi tunnisteen (uloskirjautuminen, profiilin vaihto). Virheet ohitetaan.
    pub async fn logout(&self, token: &str, device_id: &str) {
        let auth = auth_header("Media-selain", device_id, Some(token));
        if let Err(e) = self.request(Method::POST, "/Sessions/Logout", &[], None, &auth).await {
            tracing::debug!(virhe = %e, "Jellyfin-tunnisteen mitätöinti epäonnistui");
        }
    }

    pub async fn create_user(&self, name: &str, password: &str) -> JfResult<String> {
        let v = self
            .admin(Method::POST, "/Users/New", &[], Some(&json!({ "Name": name, "Password": password })))
            .await?;
        Ok(v["Id"].as_str().ok_or_else(|| anyhow!("Jellyfin ei palauttanut käyttäjän tunnistetta"))?.to_string())
    }

    pub async fn delete_user(&self, user_id: &str) -> JfResult<()> {
        match self.admin(Method::DELETE, &format!("/Users/{user_id}"), &[], None).await {
            Ok(_) | Err(JfError::NotFound) => Ok(()),
            Err(e) => Err(e),
        }
    }

    pub async fn set_password(&self, user_id: &str, new_password: &str) -> JfResult<()> {
        let q = [("userId", user_id.to_string())];
        let body = json!({ "NewPw": new_password, "ResetPassword": false });
        self.admin(Method::POST, "/Users/Password", &q, Some(&body)).await?;
        Ok(())
    }

    /// Päivittää käyttäjän politiikan. Nykyinen politiikka luetaan ensin, jotta
    /// tuntemattomat kentät (myös uusissa Jellyfin-versioissa) säilyvät.
    pub async fn apply_policy(&self, user_id: &str, policy: &profile::PolicySpec) -> JfResult<()> {
        let user = self.admin(Method::GET, &format!("/Users/{user_id}"), &[], None).await?;
        let mut p = user["Policy"].clone();
        if !p.is_object() {
            return Err(JfError::Other(anyhow!("käyttäjältä puuttuu Policy")));
        }
        policy.apply(&mut p);
        self.admin(Method::POST, &format!("/Users/{user_id}/Policy"), &[], Some(&p)).await?;
        Ok(())
    }

    /// Kieliasetukset: suomenkielinen tekstitys, kun ääniraita on muulla kielellä.
    /// Profiilin Jellyfin-käyttäjän asetukset. beta.33: ääni- ja tekstityskieli profiilin
    /// soitinasetuksista (Asetukset → Mediasoitin); oletukset kuten ennen (ääni tiedoston
    /// oletus, tekstitys suomeksi, älykäs).
    pub async fn apply_user_configuration(&self, user_id: &str, p: &crate::asetukset::Soitin) -> JfResult<()> {
        let user = self.admin(Method::GET, &format!("/Users/{user_id}"), &[], None).await?;
        let mut c = user["Configuration"].clone();
        if !c.is_object() {
            c = json!({});
        }
        // beta.43.4: Jellyfin tuntee vain yhden kielen: ensimmäinen kieli (oletus suomi). Ydin valitsee raidan
        // koko järjestyksen mukaan (`playback::valitse_raita`); tämä vain pitää Jellyfinin oman oletuksen samana.
        let kielet = p.aanikielet();
        c["AudioLanguagePreference"] = json!(kielet.first().cloned().unwrap_or_default());
        c["PlayDefaultAudioTrack"] = json!(kielet.is_empty());
        c["SubtitleLanguagePreference"] = json!(p.subtitle_lang);
        c["SubtitleMode"] = json!(p.jellyfin_subtitle_mode());
        c["RememberAudioSelections"] = json!(true);
        c["RememberSubtitleSelections"] = json!(true);
        c["HidePlayedInLatest"] = json!(true);
        c["EnableNextEpisodeAutoPlay"] = json!(true);
        self.admin(Method::POST, "/Users/Configuration", &[("userId", user_id.to_string())], Some(&c)).await?;
        Ok(())
    }

    // ------------------------------------------------------------ alustus

    pub async fn public_info(&self) -> JfResult<Value> {
        let auth = auth_header("media-ydin", ADMIN_DEVICE_ID, None);
        let resp = self.request(Method::GET, "/System/Info/Public", &[], None, &auth).await?;
        into_json(resp).await
    }

    async fn startup_call(&self, method: Method, path: &str, body: Option<&Value>) -> JfResult<Value> {
        let auth = auth_header("media-ydin", ADMIN_DEVICE_ID, None);
        let resp = self.request(method, path, &[], body, &auth).await?;
        into_json(resp).await
    }

    async fn run_wizard(&self) -> JfResult<()> {
        tracing::info!("Jellyfin on uusi: ajetaan asennusvelho");
        self.startup_call(
            Method::POST,
            "/Startup/Configuration",
            Some(&json!({
                "ServerName": "deplex",
                "UICulture": self.cfg_lang(),
                "MetadataCountryCode": self.cfg_country(),
                "PreferredMetadataLanguage": self.cfg_lang()
            })),
        )
        .await?;
        // Verkkokäyttöliittymä hakee ensimmäisen käyttäjän ennen sen asettamista;
        // osa versioista alustaa käyttäjäolion vasta tässä kutsussa.
        let _ = self.startup_call(Method::GET, "/Startup/User", None).await;
        self.startup_call(
            Method::POST,
            "/Startup/User",
            Some(&json!({ "Name": self.admin_user, "Password": self.admin_password })),
        )
        .await?;
        // Jellyfin ei näy minnekään muualle kuin ytimen sisäverkkoon. Etäkäyttö
        // jätetään sallituksi, jotta konttiverkon osoitteen tulkinta ei estä ydintä.
        let _ = self
            .startup_call(Method::POST, "/Startup/RemoteAccess", Some(&json!({ "EnableRemoteAccess": true })))
            .await;
        self.startup_call(Method::POST, "/Startup/Complete", None).await?;
        Ok(())
    }

    /// Ajaa alustuksen alusta loppuun. Turvallinen ajaa joka käynnistyksellä:
    /// jokainen vaihe tarkistaa nykytilan ennen kirjoitusta.
    pub async fn bootstrap(&self, cfg: &Config, extra_libraries: &[LibrarySpec]) -> JfResult<()> {
        let info = self.public_info().await?;
        let version = info["Version"].as_str().map(String::from);
        // Jellyfin 12 vastaa käynnistyksen ensimmäiset sekunnit kevyellä apupalvelimella,
        // joka ilmoittaa asennuksen tekemättömäksi (havaittu 19.10.2026). Velho ajetaan
        // vain, jos ylläpitotunnus ei kelpaa: kelpaava tunnus = asennus on jo tehty.
        let completed = info["StartupWizardCompleted"].as_bool() == Some(true);
        if !completed && self.admin_login().await.is_err() {
            self.run_wizard().await?;
        }
        self.admin_login().await?;
        self.apply_server_config(cfg).await?;
        self.apply_encoding().await?;
        // Ympäristön kirjastot + velhossa luodut (kannassa). Sama nimi: ympäristö voittaa.
        let mut libs = cfg.jellyfin_libraries.clone();
        for l in extra_libraries {
            if !libs.iter().any(|x| x.name.eq_ignore_ascii_case(&l.name)) {
                libs.push(l.clone());
            }
        }
        self.ensure_libraries(&libs, cfg.trickplay).await?;
        self.ensure_daily_trigger("RefreshLibrary", SCAN_TIME_OF_DAY_TICKS, None).await?;
        // Esikatselukuvien yöajo. Virhe ei estä käynnistystä (kuvat ovat lisä, toisto toimii ilman).
        // beta.49.2: ominaisuus pois → myös ajastus pois, ettei tehtävä pyöri yöllä tyhjänä ja näy ylläpidon listassa ajastettuna.
        let tp = if cfg.trickplay {
            self.ensure_daily_trigger(TRICKPLAY_TASK, TRICKPLAY_TIME_OF_DAY_TICKS, Some(TRICKPLAY_MAX_RUNTIME_TICKS)).await
        } else {
            self.clear_triggers(TRICKPLAY_TASK).await
        };
        if let Err(e) = tp {
            tracing::warn!(virhe = %e, "esikatselukuvien yöajon ajastusta ei saatu asetettua");
        }
        // Suora TV ei estä moottorin käyttöönottoa: virhe kirjataan ja yritetään seuraavalla kerralla.
        if let Err(e) = self.ensure_livetv(&cfg.livetv).await {
            tracing::warn!(virhe = %e, "suoran TV:n asetuksia ei saatu ajan tasalle");
        }
        self.load_ratings().await?;
        *self.status.write().await = EngineStatus { ready: true, version, error: None };
        Ok(())
    }

    pub async fn mark_unavailable(&self, error: String) {
        let mut s = self.status.write().await;
        s.ready = false;
        s.error = Some(error);
    }

    async fn apply_server_config(&self, cfg: &Config) -> JfResult<()> {
        let mut c = self.admin(Method::GET, "/System/Configuration", &[], None).await?;
        let before = c.clone();
        c["QuickConnectAvailable"] = json!(false);
        c["LibraryScanFanoutConcurrency"] = json!(2);
        c["LibraryMetadataRefreshConcurrency"] = json!(2);
        c["ParallelImageEncodingLimit"] = json!(2);
        c["EnableFolderView"] = json!(false);
        c["EnableGroupingMoviesIntoCollections"] = json!(false);
        c["PreferredMetadataLanguage"] = json!(self.cfg_lang());
        c["MetadataCountryCode"] = json!(self.cfg_country());
        c["UICulture"] = json!(self.cfg_lang());
        c["EnableMetrics"] = json!(false);
        if let Some(path) = &cfg.jellyfin_metadata_path {
            c["MetadataPath"] = json!(path);
        }
        if cfg.trickplay {
            let hw = self.hwaccel.read().await.clone();
            apply_trickplay_options(&mut c["TrickplayOptions"], hw != "none");
        }
        if c != before {
            self.admin(Method::POST, "/System/Configuration", &[], Some(&c)).await?;
            tracing::info!("Jellyfinin palvelinasetukset päivitetty");
        }
        Ok(())
    }

    /// Nykyinen kiihdytys.
    pub async fn hwaccel(&self) -> String {
        self.hwaccel.read().await.clone()
    }

    /// Vaihtaa kiihdytyksen ja kirjoittaa sen heti Jellyfiniin (Deplex 0.3, ylläpito).
    pub async fn set_hwaccel(&self, value: &str) -> JfResult<()> {
        *self.hwaccel.write().await = value.to_string();
        self.apply_encoding().await
    }

    /// Kansion sisältö Jellyfin-kontissa (ylläpitäjän hakemistorajapinta): (nimi, polku, onko kansio).
    pub async fn dir_entries(&self, path: &str, files: bool) -> JfResult<Vec<(String, String, bool)>> {
        let q = [("path", path.to_string()), ("includeFiles", files.to_string()), ("includeDirectories", "true".to_string())];
        let v = self.admin(Method::GET, "/Environment/DirectoryContents", &q, None).await?;
        Ok(v.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|e| {
                        let p = e["Path"].as_str()?.to_string();
                        let name = e["Name"].as_str().map(String::from).unwrap_or_else(|| p.rsplit('/').next().unwrap_or_default().to_string());
                        Some((name, p, e["Type"].as_str() == Some("Directory")))
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Mitä laitteita Jellyfin-kontti näkee (`/dev/dri/renderD*`, `/dev/nvidia*`). Jellyfinin oma hakemistorajapinta
    /// (ylläpitäjä) kertoo tämän ilman pääsyä Dockeriin. Virhe = tyhjä lista.
    pub async fn gpu_devices(&self) -> Vec<String> {
        // 0.40.2: ensin /dev (tiedostot ja kansiot) ja /dev/dri vain, jos se on olemassa. Ennen /dev/dri kysyttiin
        // aina, ja koneella ilman näytönohjainta Jellyfin kirjasi jokaisesta kyselystä virheen lokiinsa.
        let hae = |dir: &'static str, kansiot: bool| {
            let q = [("path", dir.to_string()), ("includeFiles", "true".to_string()), ("includeDirectories", kansiot.to_string())];
            async move { self.admin(Method::GET, "/Environment/DirectoryContents", &q, None).await.ok().and_then(|v| v.as_array().cloned()).unwrap_or_default() }
        };
        let polku = |e: &Value| e["Path"].as_str().unwrap_or_default().to_string();
        let dev = hae("/dev", true).await;
        let mut out: Vec<String> = dev.iter().map(polku).filter(|p| p.rsplit('/').next().unwrap_or_default().starts_with("nvidia")).collect();
        if dev.iter().any(|e| polku(e).trim_end_matches('/') == "/dev/dri") {
            out.extend(hae("/dev/dri", false).await.iter().map(polku).filter(|p| p.rsplit('/').next().unwrap_or_default().starts_with("renderD")));
        }
        out.sort();
        out.dedup();
        out
    }

    async fn apply_encoding(&self) -> JfResult<()> {
        let hw = self.hwaccel.read().await.clone();
        let mut e = self.admin(Method::GET, "/System/Configuration/encoding", &[], None).await?;
        let before = e.clone();
        e["TranscodingTempPath"] = json!("/cache/transcodes");
        // 0.10.2: muunnoksen jarru pois. Lomitetun TV-tallenteen palat ovat 6 s, vaikka soittolista lupaa 3 s, ja
        // 180 s:n jarru pysäytti ffmpegin pysyvästi noin 6 minuutin kohdalla (muunnettu toisto jumittui). Ydin
        // kirjoittaa tämän asetuksen jokaisessa käynnistyksessä, joten korjaus tehdään täällä eikä Jellyfinissä.
        // Jarrun saa takaisin vasta, kun lomitetun lähteen palan pituus täsmää avainkuvaväliin.
        e["EnableThrottling"] = json!(false);
        e["ThrottleDelaySeconds"] = json!(180);
        e["EnableSegmentDeletion"] = json!(true);
        e["SegmentKeepSeconds"] = json!(720);
        e["EncoderPreset"] = json!("veryfast");
        e["HardwareAccelerationType"] = json!(hw);
        match hw.as_str() {
            "nvenc" => {
                // Quadro P2000 (Pascal): NVDEC purkaa nämä; MPEG-4 Part 2 (AVI) jää prosessorille.
                e["EnableHardwareEncoding"] = json!(true);
                e["HardwareDecodingCodecs"] = json!(["h264", "hevc", "mpeg2video", "vc1", "vp8", "vp9"]);
                e["EnableEnhancedNvdecDecoder"] = json!(true);
                e["AllowHevcEncoding"] = json!(false);
                // HDR → SDR muunnettaessa (tonemap_cuda, bt2390). Ilman tätä HDR-elokuva näkyi
                // haaleana (28.10.2026: kirkkaus 79 → 102, kylläisyys 22 → 48 samassa kohdassa).
                e["EnableTonemapping"] = json!(true);
            }
            "none" => {
                e["EnableHardwareEncoding"] = json!(false);
                e["HardwareDecodingCodecs"] = json!([]);
            }
            _ => {
                e["EnableHardwareEncoding"] = json!(true);
            }
        }
        if e != before {
            self.admin(Method::POST, "/System/Configuration/encoding", &[], Some(&e)).await?;
            tracing::info!(kiihdytys = %hw, "Jellyfinin transkoodausasetukset päivitetty");
        }
        Ok(())
    }

    async fn library_options(&self, spec: &LibrarySpec, trickplay: bool) -> JfResult<Value> {
        // Sama tapa kuin Jellyfinin omalla käyttöliittymällä: haetaan tarjolla olevat
        // metatieto- ja kuvalähteet ja otetaan käyttöön niiden oletukset.
        let q = [("libraryContentType", spec.collection_type.clone()), ("isNewLibrary", "true".to_string())];
        let avail = self.admin(Method::GET, "/Libraries/AvailableOptions", &q, None).await.unwrap_or(Value::Null);
        let names = |list: &Value, only_default: bool| -> Vec<String> {
            list.as_array()
                .map(|a| {
                    a.iter()
                        .filter(|o| !only_default || o["DefaultEnabled"].as_bool().unwrap_or(false))
                        .filter_map(|o| o["Name"].as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut type_options: Vec<Value> = avail["TypeOptions"]
            .as_array()
            .map(|types| {
                types
                    .iter()
                    .map(|t| {
                        json!({
                            "Type": t["Type"],
                            "MetadataFetchers": names(&t["MetadataFetchers"], true),
                            "MetadataFetcherOrder": names(&t["MetadataFetchers"], false),
                            "ImageFetchers": names(&t["ImageFetchers"], true),
                            "ImageFetcherOrder": names(&t["ImageFetchers"], false),
                            "ImageOptions": t["DefaultImageOptions"].clone(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        if spec.collection_type == "tvshows" {
            enable_tmdb_for_tv(&mut type_options);
        }
        let paths: Vec<Value> = spec.paths.iter().map(|p| json!({ "Path": p })).collect();
        let mut opts = json!({
            "Enabled": true,
            "EnablePhotos": false,
            "EnableRealtimeMonitor": false,
            "EnableLUFSScan": false,
            "EnableChapterImageExtraction": false,
            "ExtractChapterImagesDuringLibraryScan": false,
            "EnableTrickplayImageExtraction": trickplay && trickplay_type(&spec.collection_type),
            "ExtractTrickplayImagesDuringLibraryScan": false,
            "SaveLocalMetadata": false,
            "EnableInternetProviders": true,
            "EnableAutomaticSeriesGrouping": true,
            "EnableEmbeddedTitles": false,
            "EnableEmbeddedExtrasTitles": false,
            "EnableEmbeddedEpisodeInfos": false,
            "AutomaticRefreshIntervalDays": 0,
            "PreferredMetadataLanguage": self.cfg_lang(),
            "MetadataCountryCode": self.cfg_country(),
            "SeasonZeroDisplayName": if self.cfg_lang() == "fi" { "Erikoisjaksot" } else { "Specials" },
            "MetadataSavers": [],
            "SaveSubtitlesWithMedia": false,
            "SaveLyricsWithMedia": false,
            "SaveTrickplayWithMedia": false,
            "SkipSubtitlesIfEmbeddedSubtitlesPresent": true,
            "SubtitleDownloadLanguages": [],
            "PathInfos": paths,
            "TypeOptions": type_options,
        });
        if spec.offline {
            make_offline(&mut opts);
        }
        Ok(opts)
    }

    pub async fn virtual_folders(&self) -> JfResult<Vec<Value>> {
        let v = self.admin(Method::GET, "/Library/VirtualFolders", &[], None).await?;
        Ok(v.as_array().cloned().unwrap_or_default())
    }

    /// Yhdistettyjen kirjastojen siirrot profiileille (tyhjentää listan).
    pub async fn take_library_moves(&self) -> Vec<LibraryMove> {
        std::mem::take(&mut *self.library_moves.write().await)
    }

    /// 0.9.0: uusi kirjasto ylläpidosta. Skannaus käynnistyy heti.
    pub async fn create_library(&self, spec: &LibrarySpec, trickplay: bool) -> JfResult<()> {
        let opts = self.library_options(spec, trickplay).await?;
        let q = [("name", spec.name.clone()), ("collectionType", spec.collection_type.clone()), ("refreshLibrary", "true".to_string())];
        self.admin(Method::POST, "/Library/VirtualFolders", &q, Some(&json!({ "LibraryOptions": opts }))).await?;
        Ok(())
    }

    /// Nimeää kirjaston uudelleen. Jellyfin siirtää kirjaston kansion, joten tunniste vaihtuu, ja uusi tunniste
    /// syntyy vasta kirjastojen tarkistuksessa (oikea Jellyfin: `ItemId` puuttuu ilman `refreshLibrary`-ajoa,
    /// todettu 4.12.2026). `refresh` = käynnistä tarkistus (tausta-ajo Jellyfinissä).
    pub async fn rename_library(&self, name: &str, new_name: &str, refresh: bool) -> JfResult<()> {
        let q = [("name", name.to_string()), ("newName", new_name.to_string()), ("refreshLibrary", refresh.to_string())];
        self.admin(Method::POST, "/Library/VirtualFolders/Name", &q, None).await?;
        Ok(())
    }

    pub async fn add_library_path(&self, name: &str, path: &str) -> JfResult<()> {
        let body = json!({ "Name": name, "PathInfo": { "Path": path } });
        self.admin(Method::POST, "/Library/VirtualFolders/Paths", &[("refreshLibrary", "false".into())], Some(&body)).await?;
        Ok(())
    }

    pub async fn remove_library_path(&self, name: &str, path: &str) -> JfResult<()> {
        let q = [("name", name.to_string()), ("path", path.to_string()), ("refreshLibrary", "false".to_string())];
        self.admin(Method::DELETE, "/Library/VirtualFolders/Paths", &q, None).await?;
        Ok(())
    }

    /// Poistaa kirjaston Jellyfinistä. Tiedostoihin ei kosketa (media on liitetty vain luku -tilassa).
    pub async fn delete_library(&self, name: &str) -> JfResult<()> {
        let q = [("name", name.to_string()), ("refreshLibrary", "true".to_string())];
        self.admin(Method::DELETE, "/Library/VirtualFolders", &q, None).await?;
        Ok(())
    }

    /// Luo puuttuvat kirjastot ja lisää puuttuvat polut. Poistaa vain kirjaston, jonka
    /// kaikki kansiot on siirretty asetuksissa toiseen kirjastoon (`absorbed_libraries`).
    /// Tiedostoihin ei kosketa; katselutiedot säilyvät (kohteiden tunnisteet tulevat polusta).
    ///
    /// Järjestys: ensin kansiot uuteen kirjastoon, sitten vanhan poisto. Viimeinen poisto tehdään
    /// `refreshLibrary=true`: Jellyfin 12.2 poistaa kirjaston kannasta vasta ylätason
    /// tarkistuksessa (`ValidateTopLibraryFolders`) ja käyttäjien näkymistä vasta sitä seuraavassa,
    /// joten pelkkä skannaus jätti vanhat kirjastot näkyviin Jellyfinin uudelleenkäynnistykseen
    /// asti (tuotanto 20.10.2026). Poisto päivityksellä tarkistaa heti ja käynnistää skannauksen,
    /// jonka oma tarkistus lataa näkymät kannasta uudelleen. Välissä sama kansio on hetken kahdessa
    /// kirjastossa ilman skannausta, mikä ei haittaa.
    ///
    /// Palauttaa, käynnistyikö skannaus.
    pub async fn ensure_libraries(&self, specs: &[LibrarySpec], trickplay: bool) -> JfResult<bool> {
        let existing = self.virtual_folders().await?;
        let moves = absorbed_libraries(&existing, specs);
        let mut created = false;
        for spec in specs {
            let found = existing
                .iter()
                .find(|f| f["Name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&spec.name)));
            match found {
                None => {
                    let opts = self.library_options(spec, trickplay).await?;
                    let q = [
                        ("name", spec.name.clone()),
                        ("collectionType", spec.collection_type.clone()),
                        ("refreshLibrary", "false".to_string()),
                    ];
                    self.admin(Method::POST, "/Library/VirtualFolders", &q, Some(&json!({ "LibraryOptions": opts })))
                        .await
                        .with_context(|| format!("kirjaston {} luonti", spec.name))?;
                    tracing::info!(kirjasto = %spec.name, "Jellyfin-kirjasto luotu");
                    created = true;
                }
                Some(folder) => {
                    self.fix_library(folder, spec, trickplay).await;
                    let have: Vec<&str> =
                        folder["Locations"].as_array().map(|a| a.iter().filter_map(|l| l.as_str()).collect()).unwrap_or_default();
                    for path in spec.paths.iter().filter(|p| !have.contains(&p.as_str())) {
                        let body = json!({ "Name": spec.name, "PathInfo": { "Path": path } });
                        self.admin(Method::POST, "/Library/VirtualFolders/Paths", &[("refreshLibrary", "false".into())], Some(&body))
                            .await
                            .with_context(|| format!("polun {path} lisäys kirjastoon {}", spec.name))?;
                        tracing::info!(kirjasto = %spec.name, polku = %path, "kirjastoon lisätty polku");
                        created = true;
                    }
                }
            }
        }
        for (i, m) in moves.iter().enumerate() {
            let refresh = if i + 1 == moves.len() { "true" } else { "false" };
            let q = [("name", m.from_name.clone()), ("refreshLibrary", refresh.to_string())];
            self.admin(Method::DELETE, "/Library/VirtualFolders", &q, None)
                .await
                .with_context(|| format!("kirjaston {} yhdistäminen kirjastoon {}", m.from_name, m.to_name))?;
            tracing::info!(kirjasto = %m.from_name, kohde = %m.to_name, "kirjasto yhdistetty (kansiot siirretty)");
        }
        if !moves.is_empty() {
            self.library_moves.write().await.extend(moves);
        }
        if created {
            self.admin(Method::POST, "/Library/Refresh", &[], None).await?;
            self.scan_requested.store(true, std::sync::atomic::Ordering::Relaxed);
            tracing::info!("kirjastojen skannaus käynnistetty");
        }
        Ok(created)
    }

    /// 0.44.0: varmistaa, että uusien kirjastojen skannaus menee läpi. Jellyfin keskeyttää käynnissä olevan skannauksen,
    /// kun toista pyydetään (esim. suoran TV:n tallennuskansion lisäys), ja hukkaa uuden, jos jokin muu tehtävä päättyy
    /// juuri silloin (12.4). Kirjastot jäivät silloin tyhjiksi seuraavaan yöhön. Kutsutaan taustalla.
    pub async fn verify_scan(&self) {
        if !self.scan_requested.swap(false, std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        for _ in 0..24 {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            let Ok(t) = self.scan_task().await else { continue };
            if t["State"].as_str() != Some("Idle") {
                continue;
            }
            if t["LastExecutionResult"]["Status"].as_str() != Some("Cancelled") {
                return;
            }
            match self.run_task("RefreshLibrary").await {
                Ok(()) => tracing::info!("keskeytynyt kirjastojen skannaus aloitettu uudelleen"),
                Err(e) => tracing::warn!(virhe = %e, "keskeytynyt kirjastojen skannaus ei käynnistynyt uudelleen"),
            }
        }
    }

    /// Olemassa olevan kirjaston asetusten korjaus. Kaikki korjaukset kirjoitetaan yhdellä kutsulla, koska Jellyfin
    /// korvaa kirjaston koko asetusolion: kaksi peräkkäistä kirjoitusta samasta lähtötilasta kumoaisi ensimmäisen.
    /// Kun asetukset ovat kunnossa, mitään ei tehdä. Virhe ei estä käynnistystä.
    ///
    /// - **Sarjakirjaston TMDb (beta.14).** Kirjastot luotiin aiemmin Jellyfinin `DefaultEnabled`-oletuksilla, joissa
    ///   TMDb on pois päältä sarjojen kuvista sekä kausien ja jaksojen tiedoista (28.10.2026: 154 sarjaa ilman yhtään
    ///   julistetta). Korjauksen jälkeen käynnistetään puuttuvien tietojen haku.
    /// - **Esikatselukuvat (beta.49).** Päällä video- ja sarjakirjastoissa, ei koskaan kirjastoskannauksen aikana
    ///   (P-TRICKPLAY A: vain yöajossa). `DEPLEX_TRICKPLAY=0` ottaa ne pois kaikista kirjastoista.
    async fn fix_library(&self, folder: &Value, spec: &LibrarySpec, trickplay: bool) {
        let (Some(id), Some(name)) = (folder["ItemId"].as_str(), folder["Name"].as_str()) else {
            return;
        };
        let mut opts = folder["LibraryOptions"].clone();
        if !opts.is_object() {
            return;
        }
        let tmdb = spec.collection_type == "tvshows"
            && opts.get_mut("TypeOptions").and_then(Value::as_array_mut).is_some_and(|types| enable_tmdb_for_tv(types));
        let kuvat = trickplay && trickplay_type(&spec.collection_type);
        let tp = set_trickplay(&mut opts, kuvat);
        let offline = spec.offline && make_offline(&mut opts);
        if !tmdb && !tp && !offline {
            return;
        }
        let body = json!({ "Id": id, "LibraryOptions": opts });
        if let Err(e) = self.admin(Method::POST, "/Library/VirtualFolders/LibraryOptions", &[], Some(&body)).await {
            tracing::warn!(kirjasto = %name, virhe = %e, "kirjaston asetuksia ei saatu korjattua");
            return;
        }
        if tp {
            tracing::info!(kirjasto = %name, esikatselukuvat = kuvat, "kirjaston esikatselukuvat päivitetty");
        }
        if offline {
            tracing::info!(kirjasto = %name, "kirjaston verkkohaut otettu pois (kotivideot)");
        }
        if !tmdb {
            return;
        }
        // Sama kuin Jellyfinin "Etsi puuttuvat metatiedot": olemassa olevaa ei korvata.
        let q = [
            ("Recursive", "true".to_string()),
            ("MetadataRefreshMode", "FullRefresh".to_string()),
            ("ImageRefreshMode", "FullRefresh".to_string()),
            ("ReplaceAllMetadata", "false".to_string()),
            ("ReplaceAllImages", "false".to_string()),
        ];
        match self.admin(Method::POST, &format!("/Items/{id}/Refresh"), &q, None).await {
            Ok(_) => tracing::info!(kirjasto = %name, "sarjakirjastoon TMDb käyttöön, puuttuvien haku käynnistetty"),
            Err(e) => tracing::warn!(kirjasto = %name, virhe = %e, "sarjakirjaston puuttuvien haku ei käynnistynyt"),
        }
    }

    /// Ajastettu tehtävä kerran vuorokaudessa annettuun aikaan (esim. kirjastojen skannaus). `max` = enimmäiskesto
    /// tikkeinä (beta.49: esikatselukuvat), jonka jälkeen Jellyfin keskeyttää tehtävän.
    async fn ensure_daily_trigger(&self, key: &str, ticks: i64, max: Option<i64>) -> JfResult<()> {
        let tasks = self.admin(Method::GET, "/ScheduledTasks", &[("isHidden", "false".into())], None).await?;
        let Some(task) = tasks.as_array().and_then(|a| a.iter().find(|t| t["Key"].as_str() == Some(key))) else {
            return Ok(());
        };
        if !daily_trigger_is(&task["Triggers"], ticks, max)
            && let Some(id) = task["Id"].as_str()
        {
            self.admin(Method::POST, &format!("/ScheduledTasks/{id}/Triggers"), &[], Some(&daily_trigger(ticks, max))).await?;
            tracing::info!(tehtava = key, enimmaiskesto_h = max.map(|m| m / 36_000_000_000), "ajastettu tehtävä asetettu kerran vuorokaudessa");
        }
        Ok(())
    }

    /// beta.49.2: poistaa tehtävän kaikki ajastukset (tyhjä lista). Tuntematon tehtävä ohitetaan hiljaa.
    async fn clear_triggers(&self, key: &str) -> JfResult<()> {
        let tasks = self.admin(Method::GET, "/ScheduledTasks", &[("isHidden", "false".into())], None).await?;
        let Some(task) = tasks.as_array().and_then(|a| a.iter().find(|t| t["Key"].as_str() == Some(key))) else {
            return Ok(());
        };
        let on_ajastuksia = task["Triggers"].as_array().is_some_and(|a| !a.is_empty());
        if on_ajastuksia && let Some(id) = task["Id"].as_str() {
            self.admin(Method::POST, &format!("/ScheduledTasks/{id}/Triggers"), &[], Some(&json!([]))).await?;
            tracing::info!(tehtava = key, "ajastettu tehtävä otettu pois ajastuksesta");
        }
        Ok(())
    }

    /// beta.22.1: uusien tiedostojen haku yhdestä kirjastotyypistä (`movies` tai `tvshows`), sama kuin
    /// Jellyfinin "Skannaa kirjasto". Reaaliaikainen kansioseuranta on pois päältä ja ajastettu skannaus
    /// on klo 04.30, joten Radarrin tai Sonarrin tuoma toive näkyisi muuten vasta seuraavana aamuna.
    /// Olemassa olevia tietoja ei korvata. Kirjasto, jonka skannaus on jo käynnissä, ohitetaan.
    /// Palauttaa käynnistettyjen kirjastojen nimet.
    pub async fn scan_new(&self, collection_type: &str) -> JfResult<Vec<String>> {
        let folders = self.admin(Method::GET, "/Library/VirtualFolders", &[], None).await?;
        let mut started = Vec::new();
        for f in folders.as_array().map(Vec::as_slice).unwrap_or(&[]) {
            if f["CollectionType"].as_str() != Some(collection_type) || f["RefreshStatus"].as_str() == Some("Running") {
                continue;
            }
            let Some(id) = f["ItemId"].as_str() else { continue };
            let q = [
                ("Recursive", "true".to_string()),
                ("MetadataRefreshMode", "Default".to_string()),
                ("ImageRefreshMode", "Default".to_string()),
                ("ReplaceAllMetadata", "false".to_string()),
                ("ReplaceAllImages", "false".to_string()),
            ];
            self.admin(Method::POST, &format!("/Items/{id}/Refresh"), &q, None).await?;
            started.push(f["Name"].as_str().unwrap_or(id).to_string());
        }
        Ok(started)
    }

    /// beta.49.1: tuntematon tehtävä on virhe (`NotFound`), ei hiljainen ohitus, jotta ylläpito ei luule käynnistäneensä mitään.
    /// Jellyfinin API-avaimet, joiden sovellusnimi alkaa `prefix` (avaimet ovat ylläpitäjätason avaimia).
    /// Palauttaa (sovellusnimi, luotu, avain) -kolmikot uusin ensin.
    pub async fn api_keys(&self, prefix: &str) -> JfResult<Vec<(String, Option<String>, String)>> {
        let v = self.admin(Method::GET, "/Auth/Keys", &[], None).await?;
        let mut out: Vec<(String, Option<String>, String)> = v["Items"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|k| {
                        let app = k["AppName"].as_str()?;
                        let token = k["AccessToken"].as_str()?;
                        app.starts_with(prefix).then(|| (app.to_string(), k["DateCreated"].as_str().map(str::to_string), token.to_string()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.sort_by(|a, b| b.1.cmp(&a.1));
        Ok(out)
    }

    /// Luo Jellyfiniin API-avaimen sovellusnimellä `app` ja palauttaa sen (Jellyfin ei palauta avainta luonnissa,
    /// joten se luetaan listasta: uusin tällä nimellä).
    pub async fn create_api_key(&self, app: &str) -> JfResult<String> {
        self.admin(Method::POST, "/Auth/Keys", &[("app", app.to_string())], None).await?;
        self.api_keys(app)
            .await?
            .into_iter()
            .find(|(name, _, _)| name == app)
            .map(|(_, _, token)| token)
            .ok_or_else(|| JfError::Other(anyhow!("Jellyfin ei palauttanut luotua avainta")))
    }

    /// Poistaa API-avaimen.
    pub async fn revoke_api_key(&self, token: &str) -> JfResult<()> {
        self.admin(Method::DELETE, &format!("/Auth/Keys/{token}"), &[], None).await?;
        Ok(())
    }

    /// 0.44.0: voiko Jellyfin kirjoittaa kansioon. `None` = vastausta ei saatu.
    pub async fn path_writable(&self, path: &str) -> Option<bool> {
        let body = json!({ "ValidateWritable": true, "Path": path });
        match self.admin(Method::POST, "/Environment/ValidatePath", &[], Some(&body)).await {
            Ok(_) => Some(true),
            // Jellyfin 12.4 vastaa 500, kun kokeilutiedoston kirjoitus ei onnistu.
            Err(JfError::Status(s)) if s == StatusCode::INTERNAL_SERVER_ERROR || s == StatusCode::FORBIDDEN => Some(false),
            Err(_) => None,
        }
    }

    /// Kirjastojen skannauksen tila (`State`, `LastExecutionResult`).
    pub async fn scan_task(&self) -> JfResult<Value> {
        let tasks = self.admin(Method::GET, "/ScheduledTasks", &[("isHidden", "false".into())], None).await?;
        tasks.as_array().and_then(|a| a.iter().find(|t| t["Key"].as_str() == Some("RefreshLibrary"))).cloned().ok_or(JfError::NotFound)
    }

    pub async fn run_task(&self, key: &str) -> JfResult<()> {
        let tasks = self.admin(Method::GET, "/ScheduledTasks", &[("isHidden", "false".into())], None).await?;
        let Some(id) = tasks
            .as_array()
            .and_then(|a| a.iter().find(|t| t["Key"].as_str() == Some(key)))
            .and_then(|t| t["Id"].as_str())
        else {
            return Err(JfError::NotFound);
        };
        self.admin(Method::POST, &format!("/ScheduledTasks/Running/{id}"), &[], None).await?;
        Ok(())
    }

    /// beta.49: käynnissä olevan tehtävän pysäytys (ylläpito: esikatselukuvien koeajo). Ei käynnissä = ei mitään.
    pub async fn stop_task(&self, key: &str) -> JfResult<()> {
        let tasks = self.admin(Method::GET, "/ScheduledTasks", &[("isHidden", "false".into())], None).await?;
        let Some(t) = tasks.as_array().and_then(|a| a.iter().find(|t| t["Key"].as_str() == Some(key))) else {
            return Err(JfError::NotFound);
        };
        if t["State"].as_str() == Some("Running")
            && let Some(id) = t["Id"].as_str()
        {
            self.admin(Method::DELETE, &format!("/ScheduledTasks/Running/{id}"), &[], None).await?;
        }
        Ok(())
    }

    /// Suora TV: virittimet, ohjelmaopas ja tallennukset ympäristön mukaan.
    ///
    /// Ydin omistaa Jellyfinin suoran TV:n asetukset kuten kirjastotkin: viritin tai
    /// XMLTV-opas, jota ei ole asetuksissa, poistetaan (esim. käsin tehty kokeilu).
    pub async fn ensure_livetv(&self, cfg: &LiveTvConfig) -> JfResult<()> {
        if !cfg.enabled() {
            return Ok(());
        }
        let mut changed = false;
        let opts = self.admin(Method::GET, "/System/Configuration/livetv", &[], None).await?;
        let hosts = opts["TunerHosts"].as_array().cloned().unwrap_or_default();
        let tuners = cfg.jellyfin_tuners();
        for spec in &tuners {
            let mut wanted = json!({
                "Type": spec.kind,
                "Url": spec.url,
                "FriendlyName": spec.name,
                "TunerCount": spec.count,
                "ImportFavoritesOnly": false,
                "AllowHWTranscoding": true,
                "AllowFmp4TranscodingContainer": false,
                "AllowStreamSharing": true,
                "EnableStreamLooping": false,
                "IgnoreDts": true,
                "ReadAtNativeFramerate": false,
                "FallbackMaxStreamingBitrate": 30_000_000,
            });
            match hosts.iter().find(|h| h["Url"].as_str() == Some(spec.url.as_str())) {
                None => {
                    self.admin(Method::POST, "/LiveTv/TunerHosts", &[], Some(&wanted)).await?;
                    tracing::info!(viritin = %spec.name, osoite = %spec.url, "viritin lisätty");
                    changed = true;
                }
                Some(h) => {
                    let same = h["Type"].as_str() == Some(spec.kind.as_str())
                        && h["FriendlyName"].as_str() == Some(spec.name.as_str())
                        && h["TunerCount"].as_u64() == Some(u64::from(spec.count));
                    if !same {
                        wanted["Id"] = h["Id"].clone();
                        self.admin(Method::POST, "/LiveTv/TunerHosts", &[], Some(&wanted)).await?;
                        tracing::info!(viritin = %spec.name, "virittimen asetukset päivitetty");
                        changed = true;
                    }
                }
            }
        }
        for h in &hosts {
            let url = h["Url"].as_str().unwrap_or("");
            if !tuners.iter().any(|t| t.url == url) {
                if let Some(id) = h["Id"].as_str() {
                    self.admin(Method::DELETE, "/LiveTv/TunerHosts", &[("id", id.to_string())], None).await?;
                    tracing::info!(osoite = url, "viritin poistettu (ei asetuksissa)");
                    changed = true;
                }
            }
        }

        let providers = opts["ListingProviders"].as_array().cloned().unwrap_or_default();
        // beta.36: useampi XMLTV-opas (media-opas ja media-epg:n guide.xml Muut kanaville).
        let guide_paths = cfg.guide_paths();
        for path in &guide_paths {
            let mut wanted = json!({
                "Type": "xmltv",
                "Path": path,
                "EnableAllTuners": true,
                "EnabledTuners": [],
                "ChannelMappings": [],
                // tv_grab_fi:n (telkku.com) luokat suomeksi.
                "MovieCategories": ["elokuvat", "movie"],
                "SportsCategories": ["urheilu", "sports"],
                "NewsCategories": ["uutiset", "news"],
                "KidsCategories": ["lapset", "kids", "children"],
            });
            let existing = providers.iter().find(|p| p["Type"] == "xmltv" && p["Path"].as_str() == Some(path.as_str()));
            match existing {
                None => {
                    let q = [("validateListings", "false".to_string()), ("validateLogin", "false".to_string())];
                    self.admin(Method::POST, "/LiveTv/ListingProviders", &q, Some(&wanted)).await?;
                    tracing::info!(opas = %path, "ohjelmaopas lisätty");
                    changed = true;
                }
                Some(p) => {
                    let same = p["MovieCategories"] == wanted["MovieCategories"] && p["SportsCategories"] == wanted["SportsCategories"];
                    if !same {
                        wanted["Id"] = p["Id"].clone();
                        let q = [("validateListings", "false".to_string()), ("validateLogin", "false".to_string())];
                        self.admin(Method::POST, "/LiveTv/ListingProviders", &q, Some(&wanted)).await?;
                        changed = true;
                    }
                }
            }
        }
        for p in &providers {
            let keep = p["Type"] == "xmltv" && p["Path"].as_str().is_some_and(|g| guide_paths.iter().any(|x| x == g));
            if !keep {
                if let Some(id) = p["Id"].as_str() {
                    self.admin(Method::DELETE, "/LiveTv/ListingProviders", &[("id", id.to_string())], None).await?;
                    tracing::info!(opas = p["Path"].as_str().unwrap_or("?"), "ohjelmaopas poistettu (ei asetuksissa)");
                    changed = true;
                }
            }
        }

        // Tallennukset: kansio ja etu-/jälkivarat. Luetaan uudelleen, koska yllä olevat
        // kutsut muuttivat samaa asetusta.
        let mut opts = self.admin(Method::GET, "/System/Configuration/livetv", &[], None).await?;
        let before = opts.clone();
        if let Some(path) = &cfg.recording_path {
            opts["RecordingPath"] = json!(path);
            opts["EnableRecordingSubfolders"] = json!(true);
        }
        opts["PrePaddingSeconds"] = json!(RECORDING_PRE_PADDING_SECS);
        opts["PostPaddingSeconds"] = json!(RECORDING_POST_PADDING_SECS);
        if opts != before {
            self.admin(Method::POST, "/System/Configuration/livetv", &[], Some(&opts)).await?;
            tracing::info!("suoran TV:n tallennusasetukset päivitetty");
        }
        self.ensure_daily_trigger("RefreshGuide", GUIDE_TIME_OF_DAY_TICKS, None).await?;
        // Varakanavat lisätään kanavalistaan (vbox.m3u) käsin. Jellyfin lukee listan vasta
        // oppaan päivityksessä, joten puuttuvat varakanavat haetaan heti eikä vasta yöllä.
        if !changed && !cfg.fallback.is_empty() {
            let q = [("enableImages", "false".to_string()), ("addCurrentProgram", "false".to_string()), ("limit", "500".to_string())];
            let list = self.admin(Method::GET, "/LiveTv/Channels", &q, None).await?;
            let numbers: Vec<&str> = list["Items"]
                .as_array()
                .map(|a| a.iter().filter_map(|c| c.get("ChannelNumber").or_else(|| c.get("Number")).and_then(Value::as_str)).collect())
                .unwrap_or_default();
            let missing: Vec<&str> = cfg.fallback.iter().map(|(_, b)| b.as_str()).filter(|b| !numbers.contains(b)).collect();
            if !missing.is_empty() {
                tracing::warn!(puuttuvat = %missing.join(","), "varakanavia ei ole Jellyfinissä: kanavalista luetaan uudelleen");
                changed = true;
            }
        }
        if changed {
            self.run_task("RefreshGuide").await?;
            tracing::info!("ohjelmaoppaan päivitys käynnistetty");
        }
        Ok(())
    }

    /// Suomen ikärajat Jellyfinin pisteasteikolle. Jellyfin vertaa eri maiden
    /// luokituksia pisteinä, joten K-12 rajaa myös esimerkiksi PG-13:n.
    async fn load_ratings(&self) -> JfResult<()> {
        let list = self.admin(Method::GET, "/Localization/ParentalRatings", &[], None).await.unwrap_or(Value::Null);
        let mut out = Vec::new();
        let mut names = std::collections::HashMap::new();
        for level in FINNISH_LEVELS {
            let fallback = if level == "S" { 0 } else { level.parse::<i64>().unwrap_or(18) };
            let found = list.as_array().and_then(|a| {
                a.iter().find(|r| {
                    let name = r["Name"].as_str().unwrap_or("").to_ascii_uppercase().replace(' ', "");
                    let name = name.trim_start_matches("FI-").trim_start_matches("K-").trim_start_matches('K');
                    name == level
                })
            });
            if let Some(n) = found.and_then(|r| r["Name"].as_str()) {
                names.insert(level, n.to_string());
            }
            let (score, sub) = match found {
                Some(r) => (
                    r["RatingScore"]["score"].as_i64().or_else(|| r["Value"].as_i64()).unwrap_or(fallback),
                    r["RatingScore"]["subScore"].as_i64(),
                ),
                None => (fallback, None),
            };
            out.push(RatingLevel { level, score, sub_score: sub });
        }
        *self.ratings.write().await = out;
        *self.rating_names.write().await = names;
        Ok(())
    }
}

/// Sarjakirjaston TMDb-lähteet: Jellyfin 12 ei merkitse TMDb:tä oletukseksi sarjojen
/// kuville eikä kausien ja jaksojen tiedoille (se olettaa TVDB-liitännäisen). Lisää TMDb:n
/// ensimmäiseksi niihin luetteloihin, joiden järjestyksessä se on tarjolla. Palauttaa
/// `true`, jos jotain muuttui.
pub fn enable_tmdb_for_tv(types: &mut [Value]) -> bool {
    const TMDB: &str = "TheMovieDb";
    let mut changed = false;
    for t in types.iter_mut() {
        if !matches!(t["Type"].as_str(), Some("Series" | "Season" | "Episode")) {
            continue;
        }
        for (list, order) in [("MetadataFetchers", "MetadataFetcherOrder"), ("ImageFetchers", "ImageFetcherOrder")] {
            let offered = t[order].as_array().is_some_and(|a| a.iter().any(|v| v.as_str() == Some(TMDB)));
            if !offered {
                continue;
            }
            if !t[list].is_array() {
                t[list] = json!([]);
            }
            let have = t[list].as_array_mut().expect("tarkistettu yllä");
            if !have.iter().any(|v| v.as_str() == Some(TMDB)) {
                have.insert(0, json!(TMDB));
                changed = true;
            }
        }
    }
    changed
}

/// Paikalliset kuvalähteet, jotka saavat olla päällä myös verkottomassa kirjastossa (kuva tiedostosta).
const LOCAL_IMAGE_FETCHERS: [&str; 2] = ["Embedded Image Extractor", "Screen Grabber"];

/// 0.9.0 (P3, kotivideot): kirjasto ilman verkkohakuja. Metatietolähteet pois, kuvalähteistä vain paikalliset,
/// `EnableInternetProviders` pois. Nimet tulevat tiedostonimistä. Palauttaa `true`, jos jotain muuttui.
pub fn make_offline(opts: &mut Value) -> bool {
    let mut changed = false;
    if opts.get("EnableInternetProviders").and_then(Value::as_bool) != Some(false) {
        opts["EnableInternetProviders"] = json!(false);
        changed = true;
    }
    if let Some(types) = opts.get_mut("TypeOptions").and_then(Value::as_array_mut) {
        for t in types.iter_mut() {
            if t["MetadataFetchers"].as_array().is_none_or(|a| !a.is_empty()) {
                t["MetadataFetchers"] = json!([]);
                changed = true;
            }
            let keep: Vec<Value> = t["ImageFetchers"]
                .as_array()
                .map(|a| a.iter().filter(|v| v.as_str().is_some_and(|n| LOCAL_IMAGE_FETCHERS.contains(&n))).cloned().collect())
                .unwrap_or_default();
            if t["ImageFetchers"].as_array().is_none_or(|a| a.len() != keep.len()) {
                t["ImageFetchers"] = json!(keep);
                changed = true;
            }
        }
    }
    changed
}

/// Kirjastotyypit, joiden videoille tehdään esikatselukuvat (ei musiikkia).
pub fn trickplay_type(kind: &str) -> bool {
    matches!(kind, "movies" | "tvshows" | "homevideos" | "mixed")
}

/// Kirjaston esikatselukuva-asetukset: `on` = kuvat yöajossa, ei koskaan kirjastoskannauksen aikana. Palauttaa
/// `true`, jos jotain muuttui.
pub fn set_trickplay(opts: &mut Value, on: bool) -> bool {
    let mut changed = false;
    for (k, v) in [("EnableTrickplayImageExtraction", on), ("ExtractTrickplayImagesDuringLibraryScan", false)] {
        if opts.get(k).and_then(Value::as_bool) != Some(v) {
            opts[k] = json!(v);
            changed = true;
        }
    }
    changed
}

/// beta.49: Jellyfinin esikatselukuva-asetukset mittauksen 8.11.2026 tavan D mukaan: vain avainruudut ja näytönohjaimen
/// purku (`hw`), yksi säie matalimmalla prioriteetilla. Kirjastoskannaus ei odota kuvia. Muoto (10 s, 320 px, 10 × 10)
/// on Jellyfinin oletus, mutta se kirjoitetaan, koska soitin laskee kuvan kohdan siitä. Tuntemattomat kentät säilyvät.
pub fn apply_trickplay_options(o: &mut Value, hw: bool) {
    if !o.is_object() {
        *o = json!({});
    }
    o["EnableHwAcceleration"] = json!(hw);
    o["EnableHwEncoding"] = json!(false);
    o["EnableKeyFrameOnlyExtraction"] = json!(true);
    o["ScanBehavior"] = json!("NonBlocking");
    o["ProcessPriority"] = json!("Idle");
    o["ProcessThreads"] = json!(1);
    o["Interval"] = json!(TRICKPLAY_INTERVAL_MS);
    o["WidthResolutions"] = json!([TRICKPLAY_WIDTH]);
    o["TileWidth"] = json!(10);
    o["TileHeight"] = json!(10);
}

/// Päivittäinen ajastus Jellyfinin muodossa; `max` = enimmäiskesto tikkeinä.
pub fn daily_trigger(ticks: i64, max: Option<i64>) -> Value {
    let mut t = json!({ "Type": "DailyTrigger", "TimeOfDayTicks": ticks });
    if let Some(m) = max {
        t["MaxRuntimeTicks"] = json!(m);
    }
    json!([t])
}

/// Onko tehtävällä täsmälleen tämä yksi päivittäinen ajastus (myös enimmäiskesto; `None` = ei enimmäiskestoa).
pub fn daily_trigger_is(triggers: &Value, ticks: i64, max: Option<i64>) -> bool {
    triggers.as_array().is_some_and(|a| {
        a.len() == 1
            && a[0]["Type"].as_str() == Some("DailyTrigger")
            && a[0]["TimeOfDayTicks"].as_i64() == Some(ticks)
            && a[0].get("MaxRuntimeTicks").and_then(Value::as_i64) == max
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn esikatselukuvien_asetukset() {
        let mut c = json!({ "TrickplayOptions": { "EnableHwAcceleration": false, "Qscale": 4, "JpegQuality": 90, "Tuleva": "säilyy" } });
        apply_trickplay_options(&mut c["TrickplayOptions"], true);
        let o = &c["TrickplayOptions"];
        assert_eq!(o["EnableHwAcceleration"], true);
        assert_eq!(o["EnableKeyFrameOnlyExtraction"], true);
        assert_eq!(o["EnableHwEncoding"], false);
        assert_eq!(o["ProcessPriority"], "Idle");
        assert_eq!(o["ProcessThreads"], 1);
        assert_eq!(o["WidthResolutions"], json!([320]));
        assert_eq!((o["Interval"].as_i64(), o["TileWidth"].as_i64(), o["TileHeight"].as_i64()), (Some(10_000), Some(10), Some(10)));
        assert_eq!((o["Qscale"].as_i64(), o["JpegQuality"].as_i64(), o["Tuleva"].as_str()), (Some(4), Some(90), Some("säilyy")));
        let ennen = c.clone();
        apply_trickplay_options(&mut c["TrickplayOptions"], true);
        assert_eq!(c, ennen, "toinen kerta ei muuta mitään");
        let mut tyhja = json!({});
        apply_trickplay_options(&mut tyhja["TrickplayOptions"], false);
        assert_eq!(tyhja["TrickplayOptions"]["EnableHwAcceleration"], false);
        assert_eq!(tyhja["TrickplayOptions"]["EnableKeyFrameOnlyExtraction"], true);
    }

    #[test]
    fn kirjaston_esikatselukuvat() {
        let mut o = json!({ "EnableTrickplayImageExtraction": false, "ExtractTrickplayImagesDuringLibraryScan": false, "Muu": 1 });
        assert!(set_trickplay(&mut o, true));
        assert_eq!(o["EnableTrickplayImageExtraction"], true);
        assert!(!set_trickplay(&mut o, true), "kunnossa: ei kirjoitusta");
        o["ExtractTrickplayImagesDuringLibraryScan"] = json!(true);
        assert!(set_trickplay(&mut o, true), "skannauksen aikainen haku otetaan pois");
        assert_eq!(o["ExtractTrickplayImagesDuringLibraryScan"], false);
        assert!(set_trickplay(&mut o, false));
        assert_eq!(o["EnableTrickplayImageExtraction"], false);
        assert_eq!(o["Muu"], 1);
        assert!(trickplay_type("movies") && trickplay_type("tvshows") && trickplay_type("homevideos"));
        assert!(!trickplay_type("music") && !trickplay_type("livetv"));
    }

    #[test]
    fn paivittainen_ajastus() {
        let h = 36_000_000_000i64;
        let t = daily_trigger(2 * h, Some(5 * h));
        assert!(daily_trigger_is(&t, 2 * h, Some(5 * h)));
        assert!(!daily_trigger_is(&t, 2 * h, None), "enimmäiskesto kuuluu vertailuun");
        assert!(!daily_trigger_is(&t, 3 * h, Some(5 * h)));
        let ilman = daily_trigger(4 * h + h / 2, None);
        assert!(ilman[0].get("MaxRuntimeTicks").is_none());
        assert!(daily_trigger_is(&ilman, 4 * h + h / 2, None));
        // Jellyfin palauttaa puuttuvan enimmäiskeston nullina.
        let jf = json!([{ "Type": "DailyTrigger", "TimeOfDayTicks": 3 * h, "MaxRuntimeTicks": null }]);
        assert!(daily_trigger_is(&jf, 3 * h, None));
        assert!(!daily_trigger_is(&json!([{ "Type": "IntervalTrigger", "IntervalTicks": 12 * h }]), 3 * h, None));
        assert!(!daily_trigger_is(&json!([]), 3 * h, None));
    }

    fn spec(name: &str, kind: &str, paths: &[&str]) -> LibrarySpec {
        LibrarySpec { name: name.into(), collection_type: kind.into(), paths: paths.iter().map(|p| p.to_string()).collect(), offline: false }
    }

    #[test]
    fn yhdistetyt_kirjastot() {
        let existing = vec![
            json!({"Name": "Elokuvat", "CollectionType": "movies", "ItemId": "a", "Locations": ["/media/elokuvat"]}),
            json!({"Name": "Elokuvat suomeksi", "CollectionType": "movies", "ItemId": "b", "Locations": ["/media/elokuvat-suomeksi/"]}),
            json!({"Name": "Sekalaiset", "CollectionType": "movies", "ItemId": "c", "Locations": ["/media/elokuvat-saameksi", "/media/muu"]}),
            json!({"Name": "Kotivideot", "CollectionType": "homevideos", "ItemId": "d", "Locations": ["/media/elokuvat-suomeksi"]}),
            json!({"Name": "Tyhjä", "CollectionType": "movies", "ItemId": "e", "Locations": []}),
        ];
        let specs = vec![spec("Elokuvat", "movies", &["/media/elokuvat", "/media/elokuvat-suomeksi", "/media/elokuvat-saameksi"])];
        let moves = absorbed_libraries(&existing, &specs);
        // Vain kirjasto, jonka kaikki kansiot siirtyivät samantyyppiseen kirjastoon.
        assert_eq!(moves, vec![LibraryMove { from_id: "b".into(), from_name: "Elokuvat suomeksi".into(), to_name: "Elokuvat".into() }]);
        // Asetusten kirjastoa itseään ei koskaan yhdistetä.
        assert!(absorbed_libraries(&existing[..1], &specs).is_empty());
    }
    #[test]
    fn tmdb_sarjoille() {
        // Tuotannon Sarjat-kirjasto 28.10.2026 ennen korjausta (luettu Jellyfin 12.3:sta).
        let mut types = vec![
            json!({"Type": "Series", "MetadataFetchers": ["TheMovieDb"], "MetadataFetcherOrder": ["TheMovieDb", "The Open Movie Database"],
                   "ImageFetchers": [], "ImageFetcherOrder": ["TheMovieDb"]}),
            json!({"Type": "Season", "MetadataFetchers": [], "MetadataFetcherOrder": ["TheMovieDb"], "ImageFetchers": [], "ImageFetcherOrder": ["TheMovieDb"]}),
            json!({"Type": "Episode", "MetadataFetchers": [], "MetadataFetcherOrder": ["TheMovieDb", "The Open Movie Database"],
                   "ImageFetchers": ["Screen Grabber"], "ImageFetcherOrder": ["TheMovieDb", "The Open Movie Database", "Embedded Image Extractor", "Screen Grabber"]}),
            json!({"Type": "Movie", "MetadataFetchers": [], "MetadataFetcherOrder": ["TheMovieDb"], "ImageFetchers": [], "ImageFetcherOrder": ["TheMovieDb"]}),
        ];
        assert!(enable_tmdb_for_tv(&mut types));
        assert_eq!(types[0]["MetadataFetchers"], json!(["TheMovieDb"]));
        assert_eq!(types[0]["ImageFetchers"], json!(["TheMovieDb"]));
        assert_eq!(types[1]["MetadataFetchers"], json!(["TheMovieDb"]));
        assert_eq!(types[1]["ImageFetchers"], json!(["TheMovieDb"]));
        assert_eq!(types[2]["MetadataFetchers"], json!(["TheMovieDb"]));
        assert_eq!(types[2]["ImageFetchers"], json!(["TheMovieDb", "Screen Grabber"]));
        // Elokuviin ei kosketa (eivät kuulu sarjakirjastoon).
        assert_eq!(types[3]["MetadataFetchers"], json!([]));
        // Toinen kerta ei muuta mitään: korjaus ajetaan vain kerran.
        assert!(!enable_tmdb_for_tv(&mut types));
        // Jos TMDb:tä ei ole tarjolla (esim. liitännäinen puuttuu), sitä ei lisätä.
        let mut ilman = vec![json!({"Type": "Series", "MetadataFetchers": [], "MetadataFetcherOrder": ["TheTVDB"], "ImageFetchers": [], "ImageFetcherOrder": []})];
        assert!(!enable_tmdb_for_tv(&mut ilman));
        assert_eq!(ilman[0]["MetadataFetchers"], json!([]));
    }
    #[test]
    fn kotivideot_ilman_verkkoa() {
        let mut o = json!({
            "EnableInternetProviders": true,
            "TypeOptions": [{ "Type": "Movie", "MetadataFetchers": ["TheMovieDb"], "ImageFetchers": ["TheMovieDb", "Screen Grabber", "Embedded Image Extractor"] }]
        });
        assert!(make_offline(&mut o));
        assert_eq!(o["EnableInternetProviders"], false);
        assert_eq!(o["TypeOptions"][0]["MetadataFetchers"], json!([]));
        assert_eq!(o["TypeOptions"][0]["ImageFetchers"], json!(["Screen Grabber", "Embedded Image Extractor"]));
        assert!(!make_offline(&mut o), "toinen kerta ei muuta mitään");
    }

}

