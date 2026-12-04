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

/// Piilotetaan piste- ja NAS-järjestelmäkansiot (`@eaDir`, `#recycle`, `lost+found`).
pub fn visible_dir(name: &str) -> bool {
    !(name.starts_with('.') || name.starts_with('@') || name.starts_with('#') || name == "lost+found" || name == "$RECYCLE.BIN")
}

fn guess_type(name: &str, files: usize, subfolders: usize) -> &'static str {
    let n = name.to_ascii_lowercase();
    if ["movie", "film", "elokuv", "filme", "película", "电影"].iter().any(|k| n.contains(k)) {
        return "movies";
    }
    if ["show", "series", "serie", "sarja", "tv", "season", "kausi"].iter().any(|k| n.contains(k)) {
        return "tvshows";
    }
    if ["music", "musiikki", "musik", "audio", "album", "音乐"].iter().any(|k| n.contains(k)) {
        return "music";
    }
    if subfolders > 0 && files == 0 { "tvshows" } else { "movies" }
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
                out.push(Folder { path, guess: guess_type(&name, files, subfolders), name, files, subfolders });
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
            if let Ok(inner) = std::fs::read_dir(e.path()) {
                for i in inner.filter_map(|i| i.ok()).take(2000) {
                    if i.path().is_dir() { subfolders += 1 } else { files += 1 }
                }
            }
            out.push(Folder { path: format!("/media/{name}"), guess: guess_type(&name, files, subfolders), name, files, subfolders });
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
    db::setting_set(&state.db, SETTING_LIBRARIES, &serde_json::to_value(&list).expect("json")).await?;
    let applied = if state.jf.status().await.ready && !specs.is_empty() {
        match state.jf.ensure_libraries(&specs, state.cfg.trickplay).await {
            Ok(()) => {
                let _ = state.jf.admin(reqwest::Method::POST, "/Library/Refresh", &[], None).await;
                crate::profiles::sync_policies(&state).await;
                true
            }
            Err(e) => {
                tracing::warn!(virhe = %e, "velho: kirjastojen luonti Jellyfiniin epäonnistui, yritetään käynnistyksessä uudelleen");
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
