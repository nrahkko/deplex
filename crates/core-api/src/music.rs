//! Musiikki: esittäjät, albumit ja kappaleet.
//!
//! Sama periaate kuin videoissa: Jellyfinin vastaukset muunnetaan kevyeksi
//! muodoksi (`media::map_item`), ja jokainen kysely tehdään profiilin omalla
//! Jellyfin-käyttäjällä, joten kirjastorajaukset pätevät myös musiikkiin.

use axum::{
    Json,
    extract::{Path, Query, State},
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    auth::session::Viewer,
    error::{AppError, AppResult},
    media::{call, check_id, items_of, map_item, uid},
    state::AppState,
};

const ALBUM_FIELDS: &str = "PrimaryImageAspectRatio,DateCreated,ChildCount,Genres";
const TRACK_FIELDS: &str = "PrimaryImageAspectRatio,DateCreated";
const IMAGES: &str = "Primary,Backdrop";

fn common(v: &Viewer, fields: &str) -> Vec<(&'static str, String)> {
    vec![
        uid(v),
        ("fields", fields.to_string()),
        ("enableUserData", "true".to_string()),
        ("imageTypeLimit", "1".to_string()),
        ("enableImageTypes", IMAGES.to_string()),
    ]
}

fn optional_id(id: &Option<String>) -> AppResult<Option<&str>> {
    match id.as_deref().filter(|s| !s.is_empty()) {
        Some(i) => {
            check_id(i)?;
            Ok(Some(i))
        }
        None => Ok(None),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumsQuery {
    parent_id: Option<String>,
    artist_id: Option<String>,
    sort: Option<String>,
    order: Option<String>,
    start: Option<u32>,
    limit: Option<u32>,
    genre: Option<String>,
}

/// Albumit kirjastosta tai esittäjältä.
pub async fn albums(State(state): State<AppState>, v: Viewer, Query(q): Query<AlbumsQuery>) -> AppResult<Json<Value>> {
    let mut query = common(&v, ALBUM_FIELDS);
    query.push(("recursive", "true".into()));
    query.push(("includeItemTypes", "MusicAlbum".into()));
    query.push(("startIndex", q.start.unwrap_or(0).to_string()));
    query.push(("limit", q.limit.unwrap_or(60).clamp(1, 200).to_string()));
    if let Some(p) = optional_id(&q.parent_id)? {
        if crate::radio_osio::keep_parent(&state, &v, p).await {
            query.push(("parentId", p.to_string()));
        }
    }
    if let Some(a) = optional_id(&q.artist_id)? {
        query.push(("albumArtistIds", a.to_string()));
    }
    if let Some(g) = q.genre.as_deref().filter(|g| !g.is_empty() && g.chars().count() < 100) {
        query.push(("genres", g.to_string()));
    }
    let sort = q.sort.as_deref().unwrap_or("added");
    let sort_by = match sort {
        "added" => "DateCreated,SortName",
        "name" => "SortName",
        "artist" => "AlbumArtist,SortName",
        "year" => "ProductionYear,PremiereDate,SortName",
        "random" => "Random",
        _ => return Err(AppError::BadRequest("lajittelu added, name, artist, year tai random".into())),
    };
    let default_order = if matches!(sort, "name" | "artist") { "asc" } else { "desc" };
    let order = if q.order.as_deref().unwrap_or(default_order) == "asc" { "Ascending" } else { "Descending" };
    query.push(("sortBy", sort_by.into()));
    query.push(("sortOrder", order.into()));
    let r = call(&state, &v, Method::GET, "/Items", &query, None).await?;
    Ok(Json(json!({
        "total": r.get("TotalRecordCount").cloned().unwrap_or(json!(0)),
        "start": r.get("StartIndex").cloned().unwrap_or(json!(0)),
        "items": items_of(&r),
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistsQuery {
    parent_id: Option<String>,
    start: Option<u32>,
    limit: Option<u32>,
}

/// Albumiesittäjät (ei jokaista vierailevaa esittäjää), aakkosjärjestyksessä.
pub async fn artists(State(state): State<AppState>, v: Viewer, Query(q): Query<ArtistsQuery>) -> AppResult<Json<Value>> {
    let mut query = common(&v, "PrimaryImageAspectRatio,DateCreated");
    query.push(("startIndex", q.start.unwrap_or(0).to_string()));
    query.push(("limit", q.limit.unwrap_or(60).clamp(1, 200).to_string()));
    query.push(("sortBy", "SortName".into()));
    query.push(("sortOrder", "Ascending".into()));
    if let Some(p) = optional_id(&q.parent_id)? {
        if crate::radio_osio::keep_parent(&state, &v, p).await {
            query.push(("parentId", p.to_string()));
        }
    }
    let r = call(&state, &v, Method::GET, "/Artists/AlbumArtists", &query, None).await?;
    Ok(Json(json!({
        "total": r.get("TotalRecordCount").cloned().unwrap_or(json!(0)),
        "start": r.get("StartIndex").cloned().unwrap_or(json!(0)),
        "items": items_of(&r),
    })))
}

fn with_overview(raw: &Value) -> Value {
    let mut out = map_item(raw);
    out["overview"] = raw.get("Overview").cloned().unwrap_or(Value::Null);
    out["genres"] = raw.get("Genres").cloned().unwrap_or(Value::Null);
    out
}

/// Albumi kappaleineen (levy- ja raitajärjestyksessä).
pub async fn album(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    let mut detail_q = common(&v, "Overview,Genres,ChildCount,DateCreated");
    detail_q.retain(|(k, _)| *k != "imageTypeLimit");
    let mut tracks_q = common(&v, TRACK_FIELDS);
    tracks_q.push(("parentId", id.clone()));
    tracks_q.push(("recursive", "true".into()));
    tracks_q.push(("includeItemTypes", "Audio".into()));
    tracks_q.push(("sortBy", "ParentIndexNumber,IndexNumber,SortName".into()));
    tracks_q.push(("limit", "500".into()));
    let path = format!("/Items/{id}");
    let (detail, tracks) = tokio::join!(
        call(&state, &v, Method::GET, &path, &detail_q, None),
        call(&state, &v, Method::GET, "/Items", &tracks_q, None),
    );
    let detail = detail?;
    if detail["Type"] != "MusicAlbum" {
        return Err(AppError::NotFound);
    }
    let tracks = items_of(&tracks?);
    let total: i64 = tracks.iter().filter_map(|t| t["runtimeTicks"].as_i64()).sum();
    let discs = tracks.iter().filter_map(|t| t["seasonNumber"].as_i64()).max().unwrap_or(1);
    let mut album = with_overview(&detail);
    album["totalTicks"] = json!(total);
    album["discs"] = json!(discs);
    Ok(Json(json!({ "album": album, "tracks": tracks })))
}

/// Esittäjä albumeineen (uusin ensin).
pub async fn artist(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    let detail_q = common(&v, "Overview,Genres");
    let mut albums_q = common(&v, ALBUM_FIELDS);
    albums_q.push(("albumArtistIds", id.clone()));
    albums_q.push(("recursive", "true".into()));
    albums_q.push(("includeItemTypes", "MusicAlbum".into()));
    albums_q.push(("sortBy", "ProductionYear,PremiereDate,SortName".into()));
    albums_q.push(("sortOrder", "Descending".into()));
    albums_q.push(("limit", "200".into()));
    let path = format!("/Items/{id}");
    let (detail, albums) = tokio::join!(
        call(&state, &v, Method::GET, &path, &detail_q, None),
        call(&state, &v, Method::GET, "/Items", &albums_q, None),
    );
    let detail = detail?;
    if detail["Type"] != "MusicArtist" {
        return Err(AppError::NotFound);
    }
    Ok(Json(json!({ "artist": with_overview(&detail), "albums": items_of(&albums?) })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TracksQuery {
    parent_id: Option<String>,
    artist_id: Option<String>,
    album_id: Option<String>,
    shuffle: Option<bool>,
    limit: Option<u32>,
}

/// Kappalelista jonoon: kirjaston, esittäjän tai albumin kappaleet, haluttaessa sekoitettuna.
pub async fn tracks(State(state): State<AppState>, v: Viewer, Query(q): Query<TracksQuery>) -> AppResult<Json<Value>> {
    let mut query = common(&v, TRACK_FIELDS);
    query.push(("recursive", "true".into()));
    query.push(("includeItemTypes", "Audio".into()));
    query.push(("limit", q.limit.unwrap_or(100).clamp(1, 300).to_string()));
    if let Some(a) = optional_id(&q.album_id)? {
        query.push(("parentId", a.to_string()));
    } else if let Some(p) = optional_id(&q.parent_id)? {
        if crate::radio_osio::keep_parent(&state, &v, p).await {
            query.push(("parentId", p.to_string()));
        }
    }
    if let Some(a) = optional_id(&q.artist_id)? {
        query.push(("artistIds", a.to_string()));
    }
    let sort = if q.shuffle == Some(true) { "Random" } else { "Album,ParentIndexNumber,IndexNumber,SortName" };
    query.push(("sortBy", sort.into()));
    let r = call(&state, &v, Method::GET, "/Items", &query, None).await?;
    Ok(Json(json!({ "items": items_of(&r) })))
}
