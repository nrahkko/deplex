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
    Ok(Json(tila(&state).await?))
}

/// Palvelimen tila (ylläpito ja 0.42.0: tekoälyavustajan `get_status`).
pub async fn tila(state: &AppState) -> AppResult<Value> {
    let engine = state.jf.status().await;
    if !engine.ready {
        return Ok(json!({ "engine": engine, "libraries": [], "counts": null, "scan": null }));
    }
    let hidden = [("isHidden", "false".to_string())];
    let (folders, counts, tasks, encoding) = tokio::join!(
        state.jf.virtual_folders(),
        state.jf.admin(Method::GET, "/Items/Counts", &[], None),
        state.jf.admin(Method::GET, "/ScheduledTasks", &hidden, None),
        state.jf.admin(Method::GET, "/System/Configuration/encoding", &[], None),
    );
    let folders = folders?;
    // 0.20.1: musiikkikirjastojen kappaleet, joita moottori ei pystynyt lukemaan (ei kestoa). Tavallisin syy on
    // tiedosto-oikeudet: Jellyfin ajaa omana käyttäjänään, ja kirjasto on liitetty vain luku -tilassa.
    let lukemattomat = futures_util::future::join_all(folders.iter().map(|f| {
        let state = state.clone();
        let id = f.get("ItemId").and_then(Value::as_str).map(str::to_string);
        let musiikki = f.get("CollectionType").and_then(Value::as_str) == Some("music");
        async move {
            match (musiikki, id) {
                (true, Some(id)) => lukemattomat_kappaleet(&state, &id).await,
                _ => None,
            }
        }
    }))
    .await;
    let libraries: Vec<Value> = folders
        .iter()
        .zip(lukemattomat)
        .map(|(f, lukematta)| {
            json!({
                "id": f.get("ItemId"),
                "name": f.get("Name"),
                "type": f.get("CollectionType"),
                "paths": f.get("Locations").and_then(Value::as_array).map(|a| a.len()),
                "refreshStatus": f.get("RefreshStatus"),
                "refreshProgress": f.get("RefreshProgress"),
                "unreadable": lukematta,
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
    Ok(json!({
        "engine": engine,
        "libraries": libraries,
        "counts": counts,
        "scan": scan,
        "hwaccel": encoding.ok().and_then(|e| e.get("HardwareAccelerationType").cloned()),
        "ratings": state.jf.ratings().await,
    }))
}

/// Kappaleet ilman kestoa (moottori ei saanut tiedostoa auki). `None` = ei voitu laskea.
async fn lukemattomat_kappaleet(state: &AppState, kirjasto: &str) -> Option<u64> {
    let q = [
        ("parentId", kirjasto.to_string()),
        ("recursive", "true".to_string()),
        ("includeItemTypes", "Audio".to_string()),
        ("enableImages", "false".to_string()),
        ("enableUserData", "false".to_string()),
        ("limit", "50000".to_string()),
    ];
    let v = state.jf.admin(Method::GET, "/Items", &q, None).await.ok()?;
    Some(lukemattomat_maara(&v))
}

fn lukemattomat_maara(v: &Value) -> u64 {
    v["Items"]
        .as_array()
        .map(|a| a.iter().filter(|i| i.get("RunTimeTicks").and_then(Value::as_i64).unwrap_or(0) <= 0).count() as u64)
        .unwrap_or(0)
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn kappaleet_ilman_kestoa_lasketaan() {
        let v = json!({ "Items": [{ "RunTimeTicks": 1200000000 }, { "RunTimeTicks": null }, {}, { "RunTimeTicks": 0 }] });
        assert_eq!(super::lukemattomat_maara(&v), 3);
        assert_eq!(super::lukemattomat_maara(&json!({})), 0);
    }
}
