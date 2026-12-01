//! Palvelimen ylläpito: moottorin tila, kirjastot ja skannaus.
//! Tila vaatii role-admin-ryhmän; skannaus lisäksi tuoreen kirjautumisen.

use axum::{Json, extract::State};
use reqwest::Method;
use serde_json::{Value, json};

use crate::{
    auth::session::AdminAuth,
    error::{AppError, AppResult},
    state::AppState,
};

pub async fn status(State(state): State<AppState>, AdminAuth(_auth): AdminAuth) -> AppResult<Json<Value>> {
    let engine = state.jf.status().await;
    if !engine.ready {
        return Ok(Json(json!({ "engine": engine, "libraries": [], "counts": null, "scan": null })));
    }
    let hidden = [("isHidden", "false".to_string())];
    let (folders, counts, tasks, encoding) = tokio::join!(
        state.jf.virtual_folders(),
        state.jf.admin(Method::GET, "/Items/Counts", &[], None),
        state.jf.admin(Method::GET, "/ScheduledTasks", &hidden, None),
        state.jf.admin(Method::GET, "/System/Configuration/encoding", &[], None),
    );
    let libraries: Vec<Value> = folders?
        .iter()
        .map(|f| {
            json!({
                "id": f.get("ItemId"),
                "name": f.get("Name"),
                "type": f.get("CollectionType"),
                "paths": f.get("Locations").and_then(Value::as_array).map(|a| a.len()),
                "refreshStatus": f.get("RefreshStatus"),
                "refreshProgress": f.get("RefreshProgress"),
            })
        })
        .collect();
    let scan = tasks.ok().and_then(|t| {
        t.as_array().and_then(|a| a.iter().find(|x| x["Key"] == "RefreshLibrary")).map(|x| {
            json!({
                "state": x.get("State"),
                "progress": x.get("CurrentProgressPercentage"),
                "lastResult": x.get("LastExecutionResult").map(|r| json!({
                    "status": r.get("Status"),
                    "endTime": r.get("EndTimeUtc"),
                })),
            })
        })
    });
    let counts = counts.ok().map(|c| {
        json!({
            "movies": c.get("MovieCount"),
            "series": c.get("SeriesCount"),
            "episodes": c.get("EpisodeCount"),
            "albums": c.get("AlbumCount"),
            "songs": c.get("SongCount"),
            "artists": c.get("ArtistCount"),
        })
    });
    Ok(Json(json!({
        "engine": engine,
        "libraries": libraries,
        "counts": counts,
        "scan": scan,
        "hwaccel": encoding.ok().and_then(|e| e.get("HardwareAccelerationType").cloned()),
        "ratings": state.jf.ratings().await,
    })))
}

pub async fn scan(State(state): State<AppState>, AdminAuth(auth): AdminAuth) -> AppResult<Json<Value>> {
    if !auth.auth_is_fresh() {
        return Err(AppError::ReauthRequired);
    }
    state.jf.admin(Method::POST, "/Library/Refresh", &[], None).await?;
    crate::db::audit(&state.db, Some(auth.account.id), None, "library_scan", json!({})).await;
    Ok(Json(json!({ "started": true })))
}

/// Ikärajat käyttöliittymälle (profiilien hallinta).
pub async fn ratings(State(state): State<AppState>, _auth: crate::auth::session::Auth) -> AppResult<Json<Value>> {
    Ok(Json(json!({ "levels": crate::jellyfin::FINNISH_LEVELS, "scores": state.jf.ratings().await })))
}
