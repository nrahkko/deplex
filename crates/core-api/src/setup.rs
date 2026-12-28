//! Asennusvelho (Deplex J3, suunnitelman osa 5). Näkyy vain, kun yhtään tiliä ei ole eikä asennusta
//! ole merkitty tehdyksi. Askeleet ennen pääkäyttäjän luontia vaativat *asennustunnisteen*, jonka
//! ydin tulostaa lokiin ja kirjoittaa tiedostoon `<DATA_DIR>/secrets/setup-token` — näin kukaan
//! muu ei ehdi luoda pääkäyttäjää, jos osoite on jo julkinen. Pääkäyttäjän luonnin jälkeen loput
//! askeleet vaativat ylläpitäjän istunnon (velho jatkaa kirjautuneena).
//!
//! Rakennekuvan säännöt: kirjastot ovat valinnaisia (nolla sallittu), Live TV on oma kytkimensä
//! (compose-profiili, ei velhon askel), käyttöliittymä seuraa valintoja.

use std::path::Path;

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;

use crate::{
    auth::session::{Auth, SESSION_COOKIE, set_cookie},
    config::LibrarySpec,
    db,
    error::{AppError, AppResult},
    state::AppState,
};

pub const SETTING_COMPLETED: &str = "setup_completed";
pub const SETTING_LIBRARIES: &str = "libraries";
const TOKEN_HEADER: &str = "x-setup-token";

/// Tila, joka elää ytimessä: asennustunniste (vain kun asennus on kesken).
#[derive(Default)]
pub struct SetupState {
    token: std::sync::Mutex<Option<String>>,
}

impl SetupState {
    fn token(&self) -> Option<String> {
        self.token.lock().expect("lukko").clone()
    }
    fn clear(&self) {
        *self.token.lock().expect("lukko") = None;
    }
}

fn token_path(data_dir: &Path) -> std::path::PathBuf {
    data_dir.join("secrets").join("setup-token")
}

/// Käynnistyksessä: jos asennus on kesken, lue tai luo tunniste ja kerro se lokissa.
pub async fn init(state: &AppState) {
    if !needs_setup(state).await {
        state.setup.clear();
        let _ = std::fs::remove_file(token_path(&state.cfg.data_dir));
        return;
    }
    let path = token_path(&state.cfg.data_dir);
    let existing = std::fs::read_to_string(&path).ok().map(|s| s.trim().to_string()).filter(|s| s.len() >= 16);
    let token = match existing {
        Some(t) => t,
        None => {
            let t = crate::crypto::random_token(24);
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let written = {
                use std::io::Write;
                let mut o = std::fs::OpenOptions::new();
                o.write(true).create(true).truncate(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    o.mode(0o600);
                }
                o.open(&path).and_then(|mut f| f.write_all(t.as_bytes()))
            };
            if let Err(e) = written {
                tracing::warn!(virhe = %e, polku = %path.display(), "asennustunnistetta ei voitu kirjoittaa tiedostoon (DATA_DIR ei kirjoitettava?)");
            }
            t
        }
    };
    *state.setup.token.lock().expect("lukko") = Some(token.clone());
    match state.public_origin() {
        Some(o) => tracing::warn!("ASENNUS KESKEN — avaa {o}/setup ja anna asennustunniste: {token}"),
        None => tracing::warn!("ASENNUS KESKEN — avaa palvelimen osoite selaimessa (esim. http://<palvelimen-ip>:8080/setup) ja anna asennustunniste: {token}"),
    }
    tracing::warn!("Setup token: {token}");
}

/// Velho näytetään, kun tilejä ei ole eikä asennusta ole merkitty tehdyksi.
pub async fn needs_setup(state: &AppState) -> bool {
    match (db::account_count(&state.db).await, db::setting_get(&state.db, SETTING_COMPLETED).await) {
        (Ok(0), Ok(None)) => true,
        (Ok(_), Ok(_)) => false,
        _ => false,
    }
}

/// Merkitsee asennuksen tehdyksi, jos se oli kesken (esim. ensimmäinen OIDC-ylläpitäjä).
pub async fn complete_if_pending(state: &AppState, how: &str) {
    if db::setting_get(&state.db, SETTING_COMPLETED).await.ok().flatten().is_some() {
        return;
    }
    let v = json!({ "at": OffsetDateTime::now_utc().unix_timestamp(), "how": how, "version": env!("CARGO_PKG_VERSION") });
    if db::setting_set(&state.db, SETTING_COMPLETED, &v).await.is_ok() {
        state.setup.clear();
        let _ = std::fs::remove_file(token_path(&state.cfg.data_dir));
        tracing::info!(tapa = how, "asennus merkitty tehdyksi");
    }
}

/// Kannassa olevat (velhossa luodut) kirjastot — yhdistetään ympäristön kirjastoihin käynnistyksessä.
pub async fn stored_libraries(state: &AppState) -> Vec<LibrarySpec> {
    db::setting_get(&state.db, SETTING_LIBRARIES)
        .await
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_value::<Vec<LibraryIn>>(v).ok())
        .map(|v| v.into_iter().filter_map(|l| l.into_spec().ok()).collect())
        .unwrap_or_default()
}

fn token_ok(state: &AppState, headers: &HeaderMap) -> bool {
    let Some(expected) = state.setup.token() else { return false };
    let given = headers.get(TOKEN_HEADER).and_then(|v| v.to_str().ok()).unwrap_or("").trim();
    crate::crypto::ct_eq(given.as_bytes(), expected.as_bytes())
}

/// Askeleen lupa: asennus kesken + oikea tunniste, tai ylläpitäjän istunto.
async fn allowed(state: &AppState, headers: &HeaderMap, auth: Option<&Auth>) -> AppResult<()> {
    if auth.is_some_and(|a| a.is_admin()) {
        return Ok(());
    }
    if needs_setup(state).await && token_ok(state, headers) {
        return Ok(());
    }
    Err(AppError::Forbidden("setup_token"))
}

// ---------------------------------------------------------------- rajapinta

/// `GET /api/setup/status` (ei kirjautumista): tarvitaanko velhoa ja mitä ydin näkee ympärillään.
pub async fn status(State(state): State<AppState>) -> AppResult<Response> {
    let needs = needs_setup(&state).await;
    let jf = state.jf.status().await;
    let db_ok = sqlx::query_scalar::<_, i32>("select 1").fetch_one(&state.db).await.is_ok();
    Ok(Json(json!({
        "needsSetup": needs,
        "version": env!("CARGO_PKG_VERSION"),
        "appName": state.cfg.app_name,
        "lang": state.cfg.lang,
        "publicUrl": state.public_url().map(|u| u.to_string()),
        "publicUrlLocked": state.cfg.public_url_env,
        "access": state.cfg.access,
        "lanUrl": state.cfg.lan_url,
        "httpWarning": !state.cookie_secure(),
        "oidcConfigured": state.oidc.is_some(),
        "hwaccel": state.cfg.jellyfin_hwaccel,
        "mediaPath": "/media",
        "jellyfin": { "ready": jf.ready, "version": jf.version, "error": jf.error },
        "db": if db_ok { "ok" } else { "error" },
    }))
    .into_response())
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields, rename = "SetupStartBody"))]
pub struct StartBody {
    token: String,
}

/// `POST /api/setup/start`: tarkistaa tunnisteen (askel 0).
pub async fn start(State(state): State<AppState>, Json(b): Json<StartBody>) -> AppResult<Response> {
    if !needs_setup(&state).await {
        return Err(AppError::Conflict("setup_done"));
    }
    let mut h = HeaderMap::new();
    h.insert(TOKEN_HEADER, b.token.trim().parse().map_err(|_| AppError::BadRequest("tunniste".into()))?);
    if !token_ok(&state, &h) {
        return Ok((StatusCode::FORBIDDEN, Json(json!({ "error": "invalid_token" }))).into_response());
    }
    Ok(Json(json!({ "ok": true })).into_response())
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct AdminBody {
    name: String,
    username: String,
    email: Option<String>,
    password: String,
}

/// `POST /api/setup/admin` (askel 1): luo pääkäyttäjän paikallisen tilin, pääprofiilin ja istunnon.
pub async fn admin(State(state): State<AppState>, headers: HeaderMap, Json(b): Json<AdminBody>) -> AppResult<Response> {
    if !needs_setup(&state).await {
        return Err(AppError::Conflict("setup_done"));
    }
    if !token_ok(&state, &headers) {
        return Err(AppError::Forbidden("setup_token"));
    }
    let name: String = b.name.trim().chars().take(40).collect();
    if name.is_empty() {
        return Err(AppError::BadRequest("nimi puuttuu".into()));
    }
    let username = crate::local::validate_username(&b.username).map_err(|m| AppError::BadRequest(m.to_string()))?;
    let email = match b.email.as_deref().map(str::trim).filter(|e| !e.is_empty()) {
        Some(e) => Some(crate::local::validate_email(e).map_err(|m| AppError::BadRequest(m.to_string()))?),
        None => None,
    };
    crate::local::validate_password(&b.password).map_err(|m| AppError::BadRequest(m.to_string()))?;
    let hash = crate::local::hash_password(&b.password).map_err(|e| AppError::BadRequest(e.to_string()))?;
    let roles = vec!["admin".to_string(), "user".to_string()];
    let account = db::create_local_account(&state.db, &name, &username, email.as_deref(), &hash, &roles).await?;
    db::ensure_owner_profile(&state.db, account.id, &name).await?;
    db::audit(&state.db, Some(account.id), None, "setup_admin_created", json!({})).await;
    let (token, ttl) = crate::auth::start_browser_session(&state, &headers, &account, OffsetDateTime::now_utc(), false, None).await?;
    let mut resp = Json(json!({ "ok": true, "accountId": account.id })).into_response();
    resp.headers_mut().append(axum::http::header::SET_COOKIE, set_cookie(SESSION_COOKIE, &token, ttl.whole_seconds(), state.cookie_secure()));
    Ok(resp)
}

#[derive(Serialize)]
struct Folder {
    name: String,
    path: String,
    guess: &'static str,
    files: usize,
    subfolders: usize,
}

/// Piilotetaan piste- ja NAS-järjestelmäkansiot (`@eaDir`, `#recycle`, `lost+found`) sekä 0.20.0:sta macOS:n
/// sovelluspaketit (iMovie-kirjasto, Kuvat-kirjasto, Final Cut …): ne ovat sovellusten tietokantoja eivätkä
/// kirjastokansioita (Macin testiasennus 7.12.2026: `~/Movies`-kansion paketit tulivat velhossa kirjastoiksi).
pub fn visible_dir(name: &str) -> bool {
    !(name.starts_with('.') || name.starts_with('@') || name.starts_with('#') || name == "lost+found" || name == "$RECYCLE.BIN" || macos_paketti(name))
}

fn macos_paketti(name: &str) -> bool {
    const PAATTEET: &[&str] = &[
        ".imovielibrary", ".theater", ".photoslibrary", ".photolibrary", ".migratedphotolibrary", ".aplibrary", ".fcpbundle",
        ".tvlibrary", ".musiclibrary", ".app", ".rcproject", ".dvdmedia",
    ];
    let n = name.to_lowercase();
    PAATTEET.iter().any(|p| n.ends_with(p))
}

/// Kansion tyyppiehdotus velhoon. Ensin nimi (kotivideot ennen muita, koska omia videoita ei saa hakea
/// internetistä), sitten yksi taso syvemmälle: kausikansiot viittaavat sarjaan, tiedostot alikansiossa elokuvaan.
/// `sample` on ensimmäisen alikansion sisältö (nimi, onko kansio).
fn guess_type(name: &str, files: usize, subfolders: usize, sample: &[(String, bool)]) -> &'static str {
    let n = name.to_lowercase();
    let n = n.replace(['_', '-', '.'], " ");
    let compact = n.replace(' ', "");
    if ["kotivideo", "homevideo", "homemovie", "familyvideo", "perhevideo", "omatvideot", "hjemmevideo", "hemvideo", "heimvideo", "家庭视频"]
        .iter()
        .any(|k| compact.contains(k))
    {
        return "homevideos";
    }
    if ["movie", "film", "elokuv", "filme", "película", "电影"].iter().any(|k| n.contains(k)) {
        return "movies";
    }
    if ["show", "series", "serie", "sarja", "season", "kausi", "电视"].iter().any(|k| n.contains(k)) || n.split(' ').any(|w| w == "tv") {
        return "tvshows";
    }
    if ["music", "musiikki", "musik", "audio", "album", "音乐"].iter().any(|k| n.contains(k)) {
        return "music";
    }
    if sample.iter().any(|(s, d)| *d && is_season_dir(s)) {
        return "tvshows";
    }
    if sample.iter().any(|(_, d)| !*d) {
        return "movies";
    }
    if subfolders > 0 && files == 0 && !sample.is_empty() { "tvshows" } else { "movies" }
}

/// "Season 1", "Kausi 02", "S01", "Staffel 3", "Säsong 1", "Specials".
fn is_season_dir(name: &str) -> bool {
    let n = name.to_lowercase();
    let n = n.trim();
    if n == "specials" || n == "erikoisjaksot" {
        return true;
    }
    for k in ["season", "kausi", "staffel", "säsong", "sesong", "temporada", "saison"] {
        if let Some(rest) = n.strip_prefix(k) {
            return rest.trim().chars().next().is_some_and(|c| c.is_ascii_digit());
        }
    }
    n.len() >= 2 && n.starts_with('s') && n[1..].chars().all(|c| c.is_ascii_digit())
}

/// `GET /api/setup/folders` (askel 3): `/media`:n alikansiot ja tyyppiehdotus.
pub async fn folders(State(state): State<AppState>, headers: HeaderMap, auth: Result<Auth, AppError>) -> AppResult<Response> {
    allowed(&state, &headers, auth.as_ref().ok()).await?;
    // Deplex 0.3: mediakansio on liitetty vain Jellyfiniin (compose), joten kansiot luetaan Jellyfinin kautta.
    // Ytimen oma /media on varalla (kehitys ja vanhat asennukset).
    // 0.9.0: myös lisälevyt /media2…/media4 (tyhjät ohitetaan).
    if state.jf.status().await.ready
        && let Ok(first) = state.jf.dir_entries("/media", false).await
    {
        let mut out = Vec::new();
        for root in MEDIA_ROOTS {
            let dirs = if root == "/media" { first.clone() } else { state.jf.dir_entries(root, false).await.unwrap_or_default() };
            let mut dirs: Vec<_> = dirs.into_iter().filter(|(n, _, d)| *d && visible_dir(n)).collect();
            dirs.sort();
            for (name, path, _) in dirs.into_iter().take(50) {
                let inner = state.jf.dir_entries(&path, true).await.unwrap_or_default();
                let subfolders = inner.iter().filter(|(_, _, d)| *d).count();
                let files = inner.len() - subfolders;
                let sample = match inner.iter().find(|(n, _, d)| *d && visible_dir(n)) {
                    Some((_, p, _)) => state.jf.dir_entries(p, true).await.unwrap_or_default().into_iter().map(|(n, _, d)| (n, d)).collect(),
                    None => Vec::new(),
                };
                out.push(Folder { path, guess: guess_type(&name, files, subfolders, &sample), name, files, subfolders });
            }
        }
        return Ok(Json(json!({ "root": "/media", "mounted": true, "folders": out })).into_response());
    }
    let root = Path::new("/media");
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(root) {
        let mut entries: Vec<_> = rd.filter_map(|e| e.ok()).filter(|e| e.path().is_dir()).collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries.into_iter().take(50) {
            let name = e.file_name().to_string_lossy().to_string();
            if !visible_dir(&name) {
                continue;
            }
            let (mut files, mut subfolders) = (0, 0);
            let mut sample = Vec::new();
            if let Ok(inner) = std::fs::read_dir(e.path()) {
                for i in inner.filter_map(|i| i.ok()).take(2000) {
                    if i.path().is_dir() {
                        subfolders += 1;
                        if sample.is_empty()
                            && let Ok(rd) = std::fs::read_dir(i.path())
                        {
                            sample = rd.filter_map(|x| x.ok()).take(200).map(|x| (x.file_name().to_string_lossy().to_string(), x.path().is_dir())).collect();
                        }
                    } else {
                        files += 1
                    }
                }
            }
            out.push(Folder { path: format!("/media/{name}"), guess: guess_type(&name, files, subfolders, &sample), name, files, subfolders });
        }
    }
    Ok(Json(json!({ "root": "/media", "mounted": root.is_dir(), "folders": out })).into_response())
}

/// Mediakansioiden juuret Jellyfin-kontissa: pääkansio ja 0.9.0:n lisälevyt (`DEPLEX_MEDIA_PATH_2…4`).
pub const MEDIA_ROOTS: [&str; 4] = ["/media", "/media2", "/media3", "/media4"];

/// Onko polku jonkin mediajuuren alla (tai juuri itse, lisälevyillä koko levy voi olla kirjasto).
pub fn media_path_ok(p: &str) -> bool {
    if p.contains("..") || p.contains("//") || p.ends_with('/') {
        return false;
    }
    MEDIA_ROOTS.iter().any(|r| p.strip_prefix(r).is_some_and(|rest| rest.starts_with('/') || (rest.is_empty() && *r != "/media")))
}

/// Ensimmäinen nimi, joka esiintyy listassa kahdesti (kirjainkoosta riippumatta).
pub fn duplicate_name(specs: &[LibrarySpec]) -> Option<&str> {
    specs.iter().enumerate().find_map(|(i, a)| specs[..i].iter().any(|b| b.name.to_lowercase() == a.name.to_lowercase()).then_some(a.name.as_str()))
}

/// Kannassa oleva kirjasto (velho ja 0.9.0:n ylläpito).
#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct LibraryIn {
    pub name: String,
    /// movies, tvshows, music tai homevideos (0.9.0: elokuvakirjasto ilman verkkohakuja).
    #[serde(rename = "type")]
    pub kind: String,
    pub paths: Vec<String>,
    /// 0.9.0 osa 3: yksityinen kirjasto (näkyy vain yksityisellä PIN-koodilla avattuna).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
}

impl LibraryIn {
    pub fn into_spec(self) -> Result<LibrarySpec, &'static str> {
        let name: String = self.name.trim().chars().take(60).collect();
        if name.is_empty() {
            return Err("kirjaston nimi puuttuu");
        }
        if name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')) {
            return Err("kirjaston nimessä on kielletty merkki");
        }
        let (collection_type, offline) = match self.kind.as_str() {
            "movies" | "tvshows" | "music" => (self.kind.clone(), false),
            "homevideos" => ("movies".to_string(), true),
            _ => return Err("kirjaston tyyppi: movies, tvshows, music tai homevideos"),
        };
        let mut paths: Vec<String> = self.paths.into_iter().map(|p| p.trim().trim_end_matches('/').to_string()).filter(|p| !p.is_empty()).collect();
        paths.dedup();
        if paths.is_empty() || paths.len() > 20 || paths.iter().any(|p| !media_path_ok(p)) {
            return Err("polkujen on oltava mediakansion (/media tai /media2–/media4) alla");
        }
        Ok(LibrarySpec { name, collection_type, paths, offline })
    }
}

/// Kannan kirjastot sellaisinaan (ylläpidon muokkauksia varten).
pub async fn stored_library_list(state: &AppState) -> Vec<LibraryIn> {
    db::setting_get(&state.db, SETTING_LIBRARIES)
        .await
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_value::<Vec<LibraryIn>>(v).ok())
        .unwrap_or_default()
}

pub async fn store_library_list(state: &AppState, list: &[LibraryIn]) -> AppResult<()> {
    db::setting_set(&state.db, SETTING_LIBRARIES, &serde_json::to_value(list).expect("json")).await?;
    Ok(())
}

/// `POST /api/setup/libraries` (askel 3): tallentaa kirjastot ja luo ne Jellyfiniin. Tyhjä lista on sallittu.
pub async fn libraries(State(state): State<AppState>, headers: HeaderMap, auth: Result<Auth, AppError>, Json(list): Json<Vec<LibraryIn>>) -> AppResult<Response> {
    allowed(&state, &headers, auth.as_ref().ok()).await?;
    if list.len() > 20 {
        return Err(AppError::BadRequest("enintään 20 kirjastoa".into()));
    }
    let specs: Vec<LibrarySpec> = list.iter().cloned().map(|l| l.into_spec()).collect::<Result<_, _>>().map_err(|m| AppError::BadRequest(m.to_string()))?;
    if let Some(d) = duplicate_name(&specs) {
        // Jellyfin antaisi toiselle nimen "…2", eikä Deplex tunnistaisi sitä omakseen (puhdas asennustesti 5.12.2026).
        return Err(AppError::BadRequest(format!("kaksi kirjastoa samalla nimellä: {d}")));
    }
    db::setting_set(&state.db, SETTING_LIBRARIES, &serde_json::to_value(&list).expect("json")).await?;
    let applied = if state.jf.status().await.ready && !specs.is_empty() {
        match state.jf.ensure_libraries(&specs, state.cfg.trickplay).await {
            Ok(skannataan) => {
                // Toinen pyyntö heti perään keskeyttäisi juuri alkaneen skannauksen.
                if !skannataan {
                    let _ = state.jf.admin(reqwest::Method::POST, "/Library/Refresh", &[], None).await;
                }
                let s = state.clone();
                tokio::spawn(async move { s.jf.verify_scan().await });
                crate::profiles::sync_policies(&state).await;
                true
            }
            Err(e) => {
                tracing::warn!(virhe = %format!("{e:#}"), "velho: kirjastojen luonti Jellyfiniin epäonnistui, yritetään käynnistyksessä uudelleen");
                false
            }
        }
    } else {
        false
    };
    Ok(Json(json!({ "ok": true, "count": specs.len(), "applied": applied })).into_response())
}

/// `POST /api/setup/finish` (askel 6): tarkistukset ja asennuksen merkintä tehdyksi.
pub async fn finish(State(state): State<AppState>, headers: HeaderMap, auth: Result<Auth, AppError>) -> AppResult<Response> {
    allowed(&state, &headers, auth.as_ref().ok()).await?;
    let accounts = db::account_count(&state.db).await?;
    if accounts == 0 {
        return Err(AppError::Conflict("no_admin"));
    }
    let jf = state.jf.status().await;
    let libraries = stored_libraries(&state).await.len() + state.cfg.jellyfin_libraries.len();
    complete_if_pending(&state, "wizard").await;
    Ok(Json(json!({
        "ok": true,
        "checks": {
            "db": "ok",
            "admin": "ok",
            "jellyfin": if jf.ready { "ok" } else { "pending" },
            "jellyfinVersion": jf.version,
            "libraries": libraries,
            "https": state.cookie_secure(),
        }
    }))
    .into_response())
}

#[cfg(test)]
mod tests {
    #[test]
    fn macos_paketit_piiloon() {
        assert!(!super::visible_dir("iMovie Library.imovielibrary"));
        assert!(!super::visible_dir("iMovie Theater.theater"));
        assert!(!super::visible_dir("Photos Library.photoslibrary"));
        assert!(super::visible_dir("Elokuvat"));
        assert!(super::visible_dir("Theater"));
    }

    use super::*;

    fn d(n: &str) -> (String, bool) {
        (n.to_string(), true)
    }
    fn f(n: &str) -> (String, bool) {
        (n.to_string(), false)
    }

    #[test]
    fn tyyppi_nimesta() {
        assert_eq!(guess_type("kotivideot", 0, 1, &[f("Mökkilaituri.mp4")]), "homevideos");
        assert_eq!(guess_type("Home Videos", 0, 1, &[]), "homevideos");
        assert_eq!(guess_type("home_movies", 3, 0, &[]), "homevideos");
        assert_eq!(guess_type("elokuvat", 0, 2, &[]), "movies");
        assert_eq!(guess_type("TV", 0, 2, &[]), "tvshows");
        assert_eq!(guess_type("tv-sarjat", 0, 2, &[]), "tvshows");
        assert_eq!(guess_type("Musiikki", 0, 2, &[]), "music");
    }

    #[test]
    fn tyyppi_sisallosta() {
        // Puhdas asennustesti 5.12.2026: "yksityinen/Sherlock Jr. (1924)/….mkv" arvattiin sarjaksi.
        assert_eq!(guess_type("yksityinen", 0, 1, &[f("Sherlock Jr. (1924).mkv")]), "movies");
        assert_eq!(guess_type("lapset", 0, 3, &[d("Season 01"), d("Season 02")]), "tvshows");
        assert_eq!(guess_type("lapset", 0, 3, &[d("Kausi 1")]), "tvshows");
        assert_eq!(guess_type("x", 0, 3, &[d("S01")]), "tvshows");
        assert_eq!(guess_type("x", 4, 0, &[]), "movies");
        assert!(!is_season_dir("Seasonal"));
        assert!(!is_season_dir("Sherlock"));
        assert!(is_season_dir("Specials"));
    }

    #[test]
    fn tuplanimet() {
        let s = |n: &str| LibrarySpec { name: n.into(), collection_type: "movies".into(), paths: vec![], offline: false };
        assert_eq!(duplicate_name(&[s("Elokuvat"), s("Sarjat"), s("elokuvat")]), Some("elokuvat"));
        assert_eq!(duplicate_name(&[s("Elokuvat"), s("Elokuvat (lisälevy 2)")]), None);
    }
}
