//! Mediarajapinta: kirjastot, kotinäkymä, selaus, kohteet ja haku.
//!
//! Jellyfinin vastaukset muunnetaan kevyeksi, vakaaksi muodoksi, jotta
//! käyttöliittymä ei sido itseään Jellyfinin rajapintaan. Kuvat kulkevat
//! ytimen kautta (`/img/...`), joten Jellyfin ei näy selaimelle lainkaan.

use axum::{
    Json,
    extract::{Path, Query, State},
};
use futures_util::future::join_all;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    auth::session::{Viewer, jf_device_id, uusi_jf_tunniste},
    error::{AppError, AppResult},
    jellyfin::{JfError, UserCtx},
    state::AppState,
    versiot,
};

pub(crate) const LIST_FIELDS: &str = "PrimaryImageAspectRatio,DateCreated,ChildCount,RecursiveItemCount";
const HERO_COUNT: usize = 10;
/// Oma lista etusivulla (beta.17).
const FAVORITES_LIMIT: u32 = 40;
const HERO_FIELDS: &str = "PrimaryImageAspectRatio,DateCreated,Overview,Genres,Taglines";
const DETAIL_FIELDS: &str =
    "Overview,Genres,Taglines,People,Studios,MediaSources,OriginalTitle,ExternalUrls,ProviderIds,ChildCount,RecursiveItemCount,ProductionLocations";
pub(crate) const IMAGE_TYPES: &str = "Primary,Backdrop,Thumb,Logo";

pub fn valid_id(id: &str) -> bool {
    let hex = |s: &str| s.bytes().all(|b| b.is_ascii_hexdigit());
    (id.len() == 32 && hex(id)) || (id.len() == 36 && hex(&id.replace('-', "")) && id.matches('-').count() == 4)
}

pub fn check_id(id: &str) -> AppResult<()> {
    if valid_id(id) { Ok(()) } else { Err(AppError::BadRequest("virheellinen tunniste".into())) }
}

/// Profiilin pyyntö Jellyfinille. Vanhentunut tunniste uusitaan kerran.
pub async fn call(
    state: &AppState,
    v: &Viewer,
    method: Method,
    path: &str,
    query: &[(&str, String)],
    body: Option<&Value>,
) -> AppResult<Value> {
    match state.jf.user(&v.jf, method.clone(), path, query, body).await {
        // Etätoiston tunniste on etätoiston oma: sitä ei uusita television istuntoon (beta.23).
        Err(JfError::Unauthorized) if v.etatoisto.is_some() => Err(AppError::Forbidden("etätoisto on päättynyt")),
        // 0.9.0: yksityisen tilan tunniste uusitaan varjokäyttäjälle, ei tavalliselle profiilille.
        Err(JfError::Unauthorized) if v.yksityinen => {
            let ctx = crate::yksityinen::uusi(state, v.auth.session.id, &v.profile, Some(&v.jf.token)).await?;
            Ok(state.jf.user(&ctx, method, path, query, body).await?)
        }
        Err(JfError::Status(s)) if s == reqwest::StatusCode::FORBIDDEN && v.yksityinen => Err(AppError::Forbidden("ei oikeutta kohteeseen")),
        Err(JfError::Unauthorized) => {
            // B15: uusinta vain, jos profiili on yhä istunnon aktiivinen (muuten 409 profile_changed).
            let ctx: UserCtx = uusi_jf_tunniste(state, v.auth.session.id, &v.profile, Some(&v.jf.token)).await?;
            Ok(state.jf.user(&ctx, method, path, query, body).await?)
        }
        // B15 (beta.43.6): 403 = tunniste kuuluu toiselle käyttäjälle tai kohde on rajattu. Ennen 502.
        Err(JfError::Status(s)) if s == reqwest::StatusCode::FORBIDDEN && v.etatoisto.is_none() => {
            let nyt = crate::db::session_by_id(&state.db, v.auth.session.id).await?;
            if nyt.as_ref().and_then(|n| n.active_profile_id) != Some(v.profile.id) {
                return Err(AppError::ProfileChanged);
            }
            if v.jf.device_id != jf_device_id(v.auth.session.id, v.profile.id) {
                // Vanhan muotoinen (ennen beta.43.6) tai toisen profiilin tunniste: uusi kerran tälle profiilille.
                tracing::info!(profiili = %v.profile.id, "Jellyfin 403 vanhalla tunnisteella: uusitaan");
                let ctx: UserCtx = uusi_jf_tunniste(state, v.auth.session.id, &v.profile, Some(&v.jf.token)).await?;
                return Ok(state.jf.user(&ctx, method, path, query, body).await?);
            }
            Err(AppError::Forbidden("ei oikeutta kohteeseen"))
        }
        r => Ok(r?),
    }
}

pub(crate) fn img(id: &str, kind: &str, tag: &str) -> Value {
    json!(format!("/img/{id}/{kind}?tag={tag}"))
}

pub(crate) fn str_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn first_tag(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str).map(String::from)
}

fn blurhash(v: &Value, kind: &str, tag: Option<&str>) -> Value {
    let tag = match tag {
        Some(t) => t,
        None => return Value::Null,
    };
    v.get("ImageBlurHashes").and_then(|b| b.get(kind)).and_then(|m| m.get(tag)).cloned().unwrap_or(Value::Null)
}

fn images(v: &Value) -> Value {
    let id = str_of(v, "Id").unwrap_or("");
    let tags = v.get("ImageTags").cloned().unwrap_or(Value::Null);
    let primary_tag = str_of(&tags, "Primary");
    let kind = str_of(v, "Type").unwrap_or("");

    // Jaksoille ja kausille juliste tulee sarjalta, jakson oma kuva on "still".
    let (poster, poster_hash) = match (kind, primary_tag) {
        ("Episode", _) => match (str_of(v, "SeriesId"), str_of(v, "SeriesPrimaryImageTag")) {
            (Some(sid), Some(t)) => (img(sid, "Primary", t), Value::Null),
            _ => (Value::Null, Value::Null),
        },
        (_, Some(t)) => (img(id, "Primary", t), blurhash(v, "Primary", Some(t))),
        ("Season", None) => match (str_of(v, "SeriesId"), str_of(v, "SeriesPrimaryImageTag")) {
            (Some(sid), Some(t)) => (img(sid, "Primary", t), Value::Null),
            _ => (Value::Null, Value::Null),
        },
        // Kappaleen kansikuva tulee albumilta, jos tiedostossa ei ole omaa.
        ("Audio", None) => match (str_of(v, "AlbumId"), str_of(v, "AlbumPrimaryImageTag")) {
            (Some(aid), Some(t)) => (img(aid, "Primary", t), Value::Null),
            _ => (Value::Null, Value::Null),
        },
        _ => (Value::Null, Value::Null),
    };
    let still = if kind == "Episode" {
        primary_tag.map(|t| img(id, "Primary", t)).unwrap_or(Value::Null)
    } else {
        Value::Null
    };
    let (backdrop, backdrop_hash) = match first_tag(v, "BackdropImageTags") {
        Some(t) => (img(id, "Backdrop", &t), blurhash(v, "Backdrop", Some(&t))),
        None => match (str_of(v, "ParentBackdropItemId"), first_tag(v, "ParentBackdropImageTags")) {
            (Some(pid), Some(t)) => (img(pid, "Backdrop", &t), Value::Null),
            _ => (Value::Null, Value::Null),
        },
    };
    let thumb = match str_of(&tags, "Thumb") {
        Some(t) => img(id, "Thumb", t),
        None => match (str_of(v, "ParentThumbItemId"), str_of(v, "ParentThumbImageTag")) {
            (Some(pid), Some(t)) => img(pid, "Thumb", t),
            _ => Value::Null,
        },
    };
    let logo = match str_of(&tags, "Logo") {
        Some(t) => img(id, "Logo", t),
        None => match (str_of(v, "ParentLogoItemId"), str_of(v, "ParentLogoImageTag")) {
            (Some(pid), Some(t)) => img(pid, "Logo", t),
            _ => Value::Null,
        },
    };
    json!({
        "poster": poster,
        "posterHash": poster_hash,
        "still": still,
        "backdrop": backdrop,
        "backdropHash": backdrop_hash,
        "thumb": thumb,
        "logo": logo,
        "aspect": v.get("PrimaryImageAspectRatio").cloned().unwrap_or(Value::Null),
    })
}

fn kind_of(t: &str) -> &'static str {
    match t {
        "Movie" => "movie",
        "Series" => "series",
        "Season" => "season",
        "Episode" => "episode",
        "BoxSet" => "collection",
        "Video" => "video",
        "MusicAlbum" => "album",
        "MusicArtist" => "artist",
        "Audio" => "track",
        "CollectionFolder" | "UserView" | "Folder" => "folder",
        _ => "other",
    }
}

fn user_data(v: &Value) -> Value {
    let u = v.get("UserData").cloned().unwrap_or(Value::Null);
    if u.is_null() {
        return Value::Null;
    }
    json!({
        "played": u.get("Played").and_then(Value::as_bool).unwrap_or(false),
        "progress": u.get("PlayedPercentage").and_then(Value::as_f64).map(|p| (p / 100.0).clamp(0.0, 1.0)),
        "positionTicks": u.get("PlaybackPositionTicks").and_then(Value::as_i64).unwrap_or(0),
        "unplayed": u.get("UnplayedItemCount").and_then(Value::as_i64),
        "favorite": u.get("IsFavorite").and_then(Value::as_bool).unwrap_or(false),
    })
}

pub fn map_item(v: &Value) -> Value {
    let t = str_of(v, "Type").unwrap_or("");
    json!({
        "id": v.get("Id"),
        "type": kind_of(t),
        "name": v.get("Name"),
        "year": v.get("ProductionYear"),
        "officialRating": v.get("OfficialRating"),
        "communityRating": v.get("CommunityRating"),
        "runtimeTicks": v.get("RunTimeTicks"),
        "premiereDate": v.get("PremiereDate"),
        "endDate": v.get("EndDate"),
        "status": v.get("Status"),
        "overview": v.get("Overview"),
        "genres": v.get("Genres"),
        "tagline": v.get("Taglines").and_then(Value::as_array).and_then(|a| a.first()),
        "seriesId": v.get("SeriesId"),
        "seriesName": v.get("SeriesName"),
        "seasonId": v.get("SeasonId"),
        "seasonNumber": v.get("ParentIndexNumber"),
        "indexNumber": v.get("IndexNumber"),
        "childCount": v.get("ChildCount"),
        "isFolder": v.get("IsFolder"),
        "collectionType": v.get("CollectionType"),
        "images": images(v),
        "userData": user_data(v),
        "mediaType": v.get("MediaType"),
        "album": v.get("Album"),
        "albumId": v.get("AlbumId"),
        "albumArtist": v.get("AlbumArtist"),
        "albumArtists": refs(v.get("AlbumArtists")),
        "artists": artists_of(v),
        "container": v.get("Container"),
    })
}

/// Jellyfinin `[{ "Name": .., "Id": .. }]` → `[{ "id": .., "name": .. }]`.
fn refs(v: Option<&Value>) -> Value {
    match v.and_then(Value::as_array) {
        Some(a) if !a.is_empty() => json!(a
            .iter()
            .filter_map(|r| Some(json!({ "id": r.get("Id"), "name": r.get("Name")?.as_str()? })))
            .collect::<Vec<_>>()),
        _ => Value::Null,
    }
}

/// Kappaleen esittäjät tunnisteineen (`ArtistItems`), muuten pelkät nimet (`Artists`).
fn artists_of(v: &Value) -> Value {
    let items = refs(v.get("ArtistItems"));
    if !items.is_null() {
        return items;
    }
    match v.get("Artists").and_then(Value::as_array) {
        Some(a) if !a.is_empty() => {
            json!(a.iter().filter_map(Value::as_str).map(|n| json!({ "id": null, "name": n })).collect::<Vec<_>>())
        }
        _ => Value::Null,
    }
}

fn media_summary(v: &Value) -> Value {
    let Some(src) = v.get("MediaSources").and_then(Value::as_array).and_then(|a| a.first()) else {
        return Value::Null;
    };
    let streams = src.get("MediaStreams").and_then(Value::as_array).cloned().unwrap_or_default();
    let video = streams.iter().find(|s| s["Type"] == "Video");
    let audio: Vec<Value> = streams
        .iter()
        .filter(|s| s["Type"] == "Audio")
        // 0.26.0: indeksi kohdesivun ääni- ja tekstitysvalikoille (valinta välitetään toistolle).
        .map(|s| json!({ "index": s.get("Index"), "language": s.get("Language"), "title": s.get("DisplayTitle"), "codec": s.get("Codec"), "channels": s.get("Channels"), "kind": crate::playback::audio_kind(s) }))
        .collect();
    let subtitles: Vec<Value> = streams
        .iter()
        .filter(|s| s["Type"] == "Subtitle")
        // 0.44.0: raidan oma nimi ("Signs"), muoto ja kuulovammaisten tekstitys, jotta raidat erottaa ennen toistoa.
        .map(|s| {
            let muoto = s["Codec"].as_str().map(str::to_ascii_lowercase);
            json!({
                "index": s.get("Index"), "language": s.get("Language"), "title": s.get("DisplayTitle"), "name": s.get("Title"),
                "forced": s.get("IsForced"), "hearingImpaired": s.get("IsHearingImpaired"), "format": muoto.as_deref().map(crate::playback::subtitle_format),
            })
        })
        .collect();
    json!({
        "container": src.get("Container"),
        "size": src.get("Size"),
        "bitrate": src.get("Bitrate"),
        "video": video.map(|s| json!({
            "codec": s.get("Codec"), "width": s.get("Width"), "height": s.get("Height"),
            "range": s.get("VideoRangeType"), "title": s.get("DisplayTitle")
        })),
        "audio": audio,
        "subtitles": subtitles,
    })
}

pub fn map_detail(v: &Value) -> Value {
    let mut out = map_item(v);
    out["originalTitle"] = v.get("OriginalTitle").cloned().unwrap_or(Value::Null);
    out["studios"] = json!(
        v.get("Studios").and_then(Value::as_array).map(|a| a.iter().filter_map(|s| s.get("Name").cloned()).collect::<Vec<_>>())
    );
    out["countries"] = v.get("ProductionLocations").cloned().unwrap_or(Value::Null);
    out["people"] = json!(
        v.get("People")
            .and_then(Value::as_array)
            .map(|a| a
                .iter()
                .filter(|p| matches!(p["Type"].as_str(), Some("Actor" | "Director" | "Writer" | "GuestStar")))
                .take(24)
                .map(|p| json!({
                    // 1.2: henkilösivun linkki (Jellyfinin henkilökohde).
                    "id": str_of(p, "Id").map(crate::versiot::norm),
                    "name": p.get("Name"),
                    "role": p.get("Role"),
                    "type": p.get("Type"),
                    "image": match (str_of(p, "Id"), str_of(p, "PrimaryImageTag")) {
                        (Some(id), Some(t)) => img(id, "Primary", t),
                        _ => Value::Null,
                    }
                }))
                .collect::<Vec<_>>())
    );
    out["externalUrls"] = v.get("ExternalUrls").cloned().unwrap_or(Value::Null);
    out["media"] = media_summary(v);
    out["mediaSources"] = json!(
        v.get("MediaSources")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(|s| json!({ "id": s.get("Id"), "name": s.get("Name") })).collect::<Vec<_>>())
    );
    out
}

pub(crate) fn items_of(v: &Value) -> Vec<Value> {
    let arr = v.get("Items").and_then(Value::as_array).or_else(|| v.as_array());
    arr.map(|a| a.iter().map(map_item).collect()).unwrap_or_default()
}

pub(crate) fn uid(v: &Viewer) -> (&'static str, String) {
    ("userId", v.jf.user_id.clone())
}

// ------------------------------------------------------------ käsittelijät

pub async fn libraries(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    let views = call(&state, &v, Method::GET, "/UserViews", &[uid(&v)], None).await?;
    // 0.10.1: Deplexin kotivideot ovat Jellyfinissä elokuvakirjastoja ilman verkkohakuja. Tyyppi kerrotaan
    // käyttöliittymälle, ja lapselta ne jätetään pois: niillä ei ole ikärajaa, joten ne olisivat lapselle aina tyhjiä.
    let kotivideot: Vec<String> = crate::setup::stored_library_list(&state)
        .await
        .into_iter()
        .filter(|l| l.kind == "homevideos")
        .map(|l| l.name.to_lowercase())
        .collect();
    let lapsi = v.profile.kind == "child";
    let libs: Vec<Value> = views
        .get("Items")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter(|i| matches!(i["CollectionType"].as_str(), Some("movies" | "tvshows" | "music" | "homevideos")))
                .filter_map(|i| {
                    let koti = i["CollectionType"].as_str() == Some("homevideos")
                        || i["Name"].as_str().is_some_and(|n| kotivideot.contains(&n.to_lowercase()));
                    if koti && lapsi {
                        return None;
                    }
                    Some(json!({
                        "id": i.get("Id"),
                        "name": i.get("Name"),
                        "type": if koti { json!("homevideos") } else { i.get("CollectionType").cloned().unwrap_or(Value::Null) },
                        "image": str_of(&i["ImageTags"], "Primary").map(|t| img(i["Id"].as_str().unwrap_or(""), "Primary", t)),
                        // 1.9: Radiopajan kirjasto avautuu Radiopaja-sivulle (kappaleet, live-radio, podcastit).
                        "radio": crate::radio_osio::is_radio_library(&state, i["Name"].as_str(), i["CollectionType"].as_str()),
                    }))
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Json(json!({ "libraries": libs })))
}

/// Kirjasto etusivulla: tunniste, nimi ja Jellyfinin tyyppi (movies, tvshows, music).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kirjasto {
    pub id: String,
    pub name: String,
    pub kind: String,
}

/// Profiilin kirjastot etusivun järjestyksessä (elokuvat, sarjat, musiikki; Jellyfinin järjestys).
pub async fn home_libraries(state: &AppState, v: &Viewer) -> AppResult<Vec<Kirjasto>> {
    let views = call(state, v, Method::GET, "/UserViews", &[uid(v)], None).await?;
    Ok(views
        .get("Items")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter(|i| matches!(i["CollectionType"].as_str(), Some("movies" | "tvshows" | "music")))
                .filter_map(|i| {
                    Some(Kirjasto {
                        id: i["Id"].as_str()?.to_string(),
                        name: i["Name"].as_str()?.to_string(),
                        kind: i["CollectionType"].as_str()?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default())
}

fn home_base(v: &Viewer, fields: &str, limit: u32) -> Vec<(&'static str, String)> {
    vec![
        uid(v),
        ("limit", limit.to_string()),
        ("fields", fields.to_string()),
        ("enableUserData", "true".into()),
        ("imageTypeLimit", "1".into()),
        ("enableImageTypes", IMAGE_TYPES.into()),
    ]
}

/// Etusivun rivit (beta.43): järjestys ja rivityypit profiilin määrityksestä (`etusivu`), oletus = beta.42.
///
/// Jokainen rivi haetaan Jellyfinistä rinnakkain; yhden rivin virhe jättää vain sen rivin pois.
/// Tyhjät rivit jätetään pois kuten ennenkin. `services`- ja `livetv`-rivit ovat selaimen rivejä:
/// niillä ei ole `items`-kohteita (selain hakee kanavat itse), ja TV-sovellus ohittaa ne.
pub async fn home(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    use crate::etusivu::Rivi;

    let libs = home_libraries(&state, &v).await?;
    // 0.9.0: yksityisessä näkymässä oletusrivit yksityisistä kirjastoista, ei palveluita, pelejä eikä suoraa TV:tä.
    let maaritys = if v.yksityinen { None } else { crate::etusivu::lue(&state.db, v.profile.id).await };
    let custom = maaritys.is_some();
    let pelit_kaytossa = !v.yksityinen && crate::pelit::kaytossa(&state, &v.auth, &v.profile).await;
    let kuvat_kaytossa = !v.yksityinen && crate::kuvat::kaytossa(&state, &v.auth, &v.profile).await;
    let mut rivit = maaritys.unwrap_or_else(|| crate::etusivu::oletus(&libs, pelit_kaytossa, kuvat_kaytossa));
    if v.yksityinen {
        rivit.retain(|r| !matches!(r, Rivi::Services));
    }
    let (vidx, vview) = state.versions.view(&state, &v).await;

    // Karuselli on aina ensimmäisen elokuvakirjaston uusimmat, riippumatta riveistä (beta.15).
    let hero_lib = libs.iter().find(|k| k.kind == "movies").cloned();
    let hero_future = async {
        let Some(k) = hero_lib.as_ref() else { return None };
        let mut q = home_base(&v, HERO_FIELDS, 20);
        q.push(("parentId", k.id.clone()));
        call(&state, &v, Method::GET, "/Items/Latest", &q, None).await.ok()
    };

    let rivi_futures = rivit.iter().map(|r| {
        let state = &state;
        let v = &v;
        let libs = &libs;
        async move {
            match r {
                Rivi::Resume => {
                    let mut q = home_base(v, LIST_FIELDS, 16);
                    q.push(("mediaTypes", "Video".into()));
                    let r = call(state, v, Method::GET, "/UserItems/Resume", &q, None).await;
                    r.map(|r| json!({ "id": "resume", "kind": "resume", "title": "Jatka katselua", "items": items_of(&r) }))
                }
                Rivi::Nextup => {
                    let mut q = home_base(v, LIST_FIELDS, 16);
                    q.push(("enableResumable", "false".into()));
                    q.push(("enableRewatching", "false".into()));
                    let r = call(state, v, Method::GET, "/Shows/NextUp", &q, None).await;
                    // 1.5.2: saman sarjan kopioista yksi jakso.
                    let idx = state.versions.index().await;
                    r.map(|r| {
                        let raa = crate::sarjat::karsi_samat_sarjat(r.get("Items").and_then(Value::as_array).cloned().unwrap_or_default(), &idx);
                        json!({ "id": "nextup", "kind": "nextup", "title": "Seuraavaksi", "items": items_of(&json!({ "Items": raa })) })
                    })
                }
                Rivi::Favorites => {
                    // beta.17: Oma lista = profiilin Jellyfin-suosikit (jokainen profiili on oma Jellyfin-käyttäjänsä).
                    // `title` mukana, jotta vanhat sovellukset (TV beta.15) näyttävät rivin oikealla nimellä.
                    let mut q = home_base(v, LIST_FIELDS, FAVORITES_LIMIT);
                    q.push(("filters", "IsFavorite".into()));
                    q.push(("recursive", "true".into()));
                    q.push(("includeItemTypes", "Movie,Series".into()));
                    q.push(("sortBy", "SortName".into()));
                    call(state, v, Method::GET, "/Items", &q, None).await.map(|r| {
                        json!({ "id": "favorites", "kind": "favorites", "title": "Oma lista", "raw": raw_list(&r), "items": [] })
                    })
                }
                Rivi::Services => Ok(json!({ "id": "services", "kind": "services", "items": [] })),
                // 1.3: Uutta sinulle (kortit valmiina: sarjoissa uusien jaksojen määrä).
                Rivi::Uutuudet => crate::uutuudet::rivi(state, v, libs).await,
                // 1.4: suositukset (versiot karsitaan kuten muissa riveissä, `raw`).
                Rivi::Sinulle => crate::suositukset::rivi_sinulle(state, v, libs).await,
                Rivi::Koska => crate::suositukset::rivi_koska(state, v, libs).await,
                Rivi::Latest { library } => {
                    let Some(k) = libs.iter().find(|k| &k.id == library) else {
                        return Err(AppError::BadRequest("kirjasto ei ole profiilin näkymässä".into()));
                    };
                    let mut q = home_base(v, HERO_FIELDS, 20);
                    q.push(("parentId", k.id.clone()));
                    call(state, v, Method::GET, "/Items/Latest", &q, None).await.map(|r| {
                        json!({ "id": format!("latest-{}", k.id), "kind": "latest", "libraryId": k.id, "title": k.name, "libraryType": k.kind, "raw": raw_list(&r), "items": [] })
                    })
                }
                Rivi::Genre { genre, kind } => {
                    let mut q = home_base(v, LIST_FIELDS, 20);
                    q.push(("recursive", "true".into()));
                    q.push(("includeItemTypes", kind.jellyfin().into()));
                    q.push(("genres", genre.clone()));
                    q.push(("sortBy", "DateCreated,SortName".into()));
                    q.push(("sortOrder", "Descending".into()));
                    let id = format!("genre-{}-{}", tyyppi_nimi(*kind), rivi_tunnus(genre));
                    call(state, v, Method::GET, "/Items", &q, None).await.map(|r| {
                        json!({ "id": id, "kind": "genre", "genre": genre, "type": tyyppi_nimi(*kind), "title": genre, "raw": raw_list(&r), "items": [] })
                    })
                }
                Rivi::Random { kind } => {
                    let mut q = home_base(v, LIST_FIELDS, 20);
                    q.push(("recursive", "true".into()));
                    q.push(("includeItemTypes", kind.jellyfin().into()));
                    q.push(("sortBy", "Random".into()));
                    call(state, v, Method::GET, "/Items", &q, None).await.map(|r| {
                        json!({ "id": format!("random-{}", tyyppi_nimi(*kind)), "kind": "random", "type": tyyppi_nimi(*kind), "title": tyyppi_otsikko(*kind, "Satunnaisia"), "raw": raw_list(&r), "items": [] })
                    })
                }
                Rivi::Unplayed { kind } => {
                    let mut q = home_base(v, LIST_FIELDS, 20);
                    q.push(("recursive", "true".into()));
                    q.push(("includeItemTypes", kind.jellyfin().into()));
                    q.push(("isPlayed", "false".into()));
                    q.push(("sortBy", "DateCreated,SortName".into()));
                    q.push(("sortOrder", "Descending".into()));
                    call(state, v, Method::GET, "/Items", &q, None).await.map(|r| {
                        json!({ "id": format!("unplayed-{}", tyyppi_nimi(*kind)), "kind": "unplayed", "type": tyyppi_nimi(*kind), "title": tyyppi_otsikko(*kind, "Katsomattomia"), "raw": raw_list(&r), "items": [] })
                    })
                }
                Rivi::Livetv { channels } => {
                    // Lupa tarkistetaan myös täällä: profiilin lupa on voinut muuttua tallennuksen jälkeen.
                    if !(state.cfg.livetv.enabled() && v.profile.live_tv_allowed()) {
                        return Err(AppError::Forbidden("suora TV ei ole käytössä"));
                    }
                    Ok(json!({ "id": "livetv", "kind": "livetv", "title": "Suora TV", "channels": channels, "items": [] }))
                }
                // beta.44: pelit RomM:stä. Televisiolle ei (pelit::rivi), ei myöskään, jos RomM ei vastaa 2,5 s:ssa.
                Rivi::Games { list } => crate::pelit::rivi(state, &v.auth, &v.profile, *list).await,
                // 1.10: kuvat Immichistä. Televisiolle ei; Immichin hitaus (yli 2,5 s) jättää rivin pois.
                Rivi::Kuvat => crate::kuvat::rivi(state, &v.auth, &v.profile).await,
            }
        }
    });
    let (hero_raw, tulokset) = tokio::join!(hero_future, join_all(rivi_futures));

    // Jellyfinin raakalistat → versiotuplat pois → kevyt muoto. Tehdään tässä, koska `vidx`/`vview`
    // eivät ole käytettävissä rivien sulkeumissa.
    // beta.43.1 (pyyntö 7.11. 14.03: "kaikki valitut elementit eivät tulleet näkyviin"): pois jääneet rivit
    // kerrotaan vastauksessa (`hidden`: rivi ja syy `empty`/`error`), jotta asetusnäkymä voi näyttää, miksi
    // valittu rivi ei näy etusivulla (esim. Oma lista ilman ♡-merkintöjä).
    let mut rows = Vec::new();
    let mut hidden = Vec::new();
    for (r, tulos) in rivit.iter().zip(tulokset) {
        let mut row = match tulos {
            Ok(row) => row,
            Err(e) => {
                tracing::debug!(virhe = %e, rivi = ?r, "etusivun rivi jäi pois");
                hidden.push(json!({ "row": r, "reason": "error" }));
                continue;
            }
        };
        if let Some(raw) = row.get("raw").and_then(Value::as_array).cloned() {
            let items: Vec<Value> = versiot::dedupe_raw(raw, &vidx, &vview).iter().map(map_item).collect();
            if let Some(o) = row.as_object_mut() {
                o.remove("raw");
            }
            row["items"] = json!(items);
        }
        let selaimen = matches!(r, Rivi::Services | Rivi::Livetv { .. });
        if !selaimen && row["items"].as_array().is_none_or(Vec::is_empty) {
            hidden.push(json!({ "row": r, "reason": "empty" }));
            continue;
        }
        rows.push(row);
    }

    // beta.15: etusivun karuselli = enintään 10 uusinta elokuvaa, joilla on taustakuva ja kuvaus.
    let mut heroes: Vec<Value> = Vec::new();
    if let Some(raw) = hero_raw {
        let list = versiot::dedupe_raw(raw.as_array().cloned().unwrap_or_default(), &vidx, &vview);
        heroes = list
            .iter()
            .filter(|i| first_tag(i, "BackdropImageTags").is_some() && str_of(i, "Overview").is_some())
            .take(HERO_COUNT)
            .map(map_item)
            .collect();
    }
    if heroes.is_empty() {
        // Sarjakirjasto tai ei taustakuvia: ensimmäinen kohde, jolla on taustakuva.
        // Musiikkia ei nosteta: nostokuvan painike avaa videosoittimen.
        if let Some(h) = rows
            .iter()
            .filter(|r| r["libraryType"] != "music")
            .flat_map(|r| r["items"].as_array().cloned().unwrap_or_default())
            .find(|i| !i["images"]["backdrop"].is_null())
        {
            heroes.push(h);
        }
    }
    // `hero` säilyy aiemmille sovelluksille (ensimmäinen nosto).
    let hero = heroes.first().cloned().unwrap_or(Value::Null);
    Ok(Json(json!({ "hero": hero, "heroes": heroes, "rows": rows, "custom": custom, "hidden": hidden })))
}

/// Jellyfinin raakalista talteen riviin (`raw`), jotta versiotuplat voidaan poistaa `home`-funktiossa.
fn raw_list(r: &Value) -> Value {
    json!(r.get("Items").and_then(Value::as_array).cloned().or_else(|| r.as_array().cloned()).unwrap_or_default())
}

fn tyyppi_nimi(k: crate::etusivu::Tyyppi) -> &'static str {
    match k {
        crate::etusivu::Tyyppi::Movie => "movie",
        crate::etusivu::Tyyppi::Series => "series",
    }
}

/// Suomenkielinen otsikko vanhoille asiakkaille (selain käyttää omaa käännöstään `kind`-arvon mukaan).
fn tyyppi_otsikko(k: crate::etusivu::Tyyppi, pohja: &str) -> String {
    match k {
        crate::etusivu::Tyyppi::Movie => format!("{pohja} elokuvia"),
        crate::etusivu::Tyyppi::Series => format!("{pohja} sarjoja"),
    }
}

/// Rivin tunniste lajityypin nimestä (vain turvalliset merkit, jotta tunniste kelpaa avaimeksi).
fn rivi_tunnus(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemsQuery {
    parent_id: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    sort: Option<String>,
    order: Option<String>,
    start: Option<u32>,
    limit: Option<u32>,
    /// Yksi tai useampi lajityyppi (`|`-eroteltu, jokin niistä).
    genre: Option<String>,
    unplayed: Option<bool>,
    /// 1.2: vuosikymmen (esim. 1990) tai yksittäinen vuosi.
    vuosikymmen: Option<i32>,
    vuosi: Option<i32>,
    /// 1.2: enintään tämä ikäraja (S, 7, 12, 16, 18).
    ikaraja: Option<String>,
    /// 1.2: `4k` tai `hd`.
    laatu: Option<String>,
    /// 1.2: tekstityksen ja ääniraidan kieli (ISO 639-2, esim. fin).
    tekstitys: Option<String>,
    aani: Option<String>,
    /// 1.2: studio tai TV-kanava (Jellyfinin studiokohde).
    studio: Option<String>,
}

fn kielikoodi(s: &str) -> AppResult<String> {
    let s = s.trim().to_ascii_lowercase();
    if s.len() == 3 && s.bytes().all(|b| b.is_ascii_lowercase()) { Ok(s) } else { Err(AppError::BadRequest("kielikoodi kolmella kirjaimella".into())) }
}

/// 1.2: kirjaston suodattimet Jellyfinin kyselyyn. Virheellinen arvo = 400.
async fn suodattimet_kyselyyn(state: &AppState, q: &ItemsQuery, query: &mut Vec<(&'static str, String)>) -> AppResult<()> {
    if let Some(g) = q.genre.as_deref() {
        let lista: Vec<&str> = g.split('|').map(str::trim).filter(|x| !x.is_empty()).collect();
        if lista.len() > 10 || lista.iter().any(|x| x.chars().count() > 100) {
            return Err(AppError::BadRequest("enintään 10 lajityyppiä".into()));
        }
        if !lista.is_empty() {
            query.push(("genres", lista.join("|")));
        }
    }
    match (q.vuosi, q.vuosikymmen) {
        (Some(y), _) if (1870..=2100).contains(&y) => query.push(("years", y.to_string())),
        (Some(_), _) => return Err(AppError::BadRequest("virheellinen vuosi".into())),
        (None, Some(d)) if (1870..=2100).contains(&d) && d % 10 == 0 => {
            query.push(("years", (d..d + 10).map(|y| y.to_string()).collect::<Vec<_>>().join(",")));
        }
        (None, Some(_)) => return Err(AppError::BadRequest("virheellinen vuosikymmen".into())),
        (None, None) => {}
    }
    if let Some(r) = q.ikaraja.as_deref().filter(|r| !r.is_empty()) {
        if !crate::jellyfin::FINNISH_LEVELS.contains(&r) {
            return Err(AppError::BadRequest("ikäraja S, 7, 12, 16 tai 18".into()));
        }
        let nimi = state.jf.rating_name(r).await.unwrap_or_else(|| if r == "S" { "FI-S".into() } else { format!("FI-K-{r}") });
        query.push(("maxOfficialRating", nimi));
    }
    match q.laatu.as_deref() {
        None | Some("") => {}
        Some("4k") => query.push(("is4K", "true".into())),
        Some("hd") => query.push(("isHd", "true".into())),
        Some(_) => return Err(AppError::BadRequest("laatu 4k tai hd".into())),
    }
    if let Some(k) = q.tekstitys.as_deref().filter(|k| !k.is_empty()) {
        query.push(("subtitleLanguages", kielikoodi(k)?));
    }
    if let Some(k) = q.aani.as_deref().filter(|k| !k.is_empty()) {
        query.push(("audioLanguages", kielikoodi(k)?));
    }
    if let Some(st) = q.studio.as_deref().filter(|s| !s.is_empty()) {
        check_id(st)?;
        query.push(("studioIds", st.to_string()));
    }
    Ok(())
}

pub async fn items(State(state): State<AppState>, v: Viewer, Query(q): Query<ItemsQuery>) -> AppResult<Json<Value>> {
    let mut query = vec![
        uid(&v),
        ("recursive", "true".into()),
        ("fields", LIST_FIELDS.into()),
        ("enableUserData", "true".into()),
        ("imageTypeLimit", "1".into()),
        ("enableImageTypes", IMAGE_TYPES.into()),
        ("startIndex", q.start.unwrap_or(0).to_string()),
        ("limit", q.limit.unwrap_or(60).min(200).to_string()),
    ];
    if let Some(p) = &q.parent_id {
        check_id(p)?;
        query.push(("parentId", p.clone()));
    }
    let include = match q.kind.as_deref() {
        Some("movie") => "Movie",
        Some("series") => "Series",
        Some("episode") => "Episode",
        None => "Movie,Series",
        Some(_) => return Err(AppError::BadRequest("tyyppi movie, series tai episode".into())),
    };
    query.push(("includeItemTypes", include.into()));
    let sort_by = match q.sort.as_deref().unwrap_or("added") {
        "added" => "DateCreated,SortName",
        "name" => "SortName",
        "year" => "ProductionYear,PremiereDate,SortName",
        "rating" => "CommunityRating,SortName",
        "random" => "Random",
        _ => return Err(AppError::BadRequest("lajittelu added, name, year, rating tai random".into())),
    };
    query.push(("sortBy", sort_by.into()));
    let default_order = if q.sort.as_deref() == Some("name") { "asc" } else { "desc" };
    let order = if q.order.as_deref().unwrap_or(default_order) == "asc" { "Ascending" } else { "Descending" };
    query.push(("sortOrder", order.into()));
    suodattimet_kyselyyn(&state, &q, &mut query).await?;
    if q.unplayed == Some(true) {
        query.push(("isPlayed", "false".into()));
    }
    // beta.15: saman elokuvan muut versiot pois listalta (kohdesivulla versiovalinta).
    let versions = if include.contains("Movie") { Some(state.versions.view(&state, &v).await) } else { None };
    if let Some(p) = versions.as_ref().and_then(|(_, u)| u.exclude_param()) {
        query.push(("excludeItemIds", p));
    }
    let r = call(&state, &v, Method::GET, "/Items", &query, None).await?;
    let mut list = items_of(&r);
    if let Some((idx, u)) = &versions {
        if u.excluded.len() > versiot::MAX_EXCLUDE {
            list = versiot::dedupe(list, idx, u, true);
        }
    }
    Ok(Json(json!({
        "total": r.get("TotalRecordCount").cloned().unwrap_or(json!(0)),
        "start": r.get("StartIndex").cloned().unwrap_or(json!(0)),
        "items": list,
    })))
}

pub async fn item(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    let detail_q = vec![uid(&v), ("fields", DETAIL_FIELDS.into())];
    let similar_q = vec![
        uid(&v),
        ("limit", "12".into()),
        ("fields", LIST_FIELDS.into()),
        ("enableUserData", "true".into()),
    ];
    let detail_path = format!("/Items/{id}");
    let similar_path = format!("/Items/{id}/Similar");
    let (detail, similar) = tokio::join!(
        call(&state, &v, Method::GET, &detail_path, &detail_q, None),
        call(&state, &v, Method::GET, &similar_path, &similar_q, None),
    );
    let detail = detail?;
    let mut out = map_detail(&detail);
    // 1.4: profiilin oma arvio (vain elokuvat ja sarjat; näkyy vain profiilille itselleen).
    if matches!(detail["Type"].as_str(), Some("Movie" | "Series")) {
        let avain = crate::uutuudet::avain(&detail);
        out["omaArvio"] = json!(crate::arviot::oma(&state.db, v.profile.id, &id, avain.as_deref()).await);
    }
    let mut similar = similar.map(|s| items_of(&s)).unwrap_or_default();
    let mut collection: Vec<Value> = Vec::new();
    if out["type"] == "movie" {
        let (idx, u) = state.versions.view(&state, &v).await;
        out["versions"] = versiot::versions_json(&idx, &u, &id, v.profile.kind == "child").unwrap_or(json!([]));
        // Samankaltaisista pois tämän elokuvan muut versiot ja muiden elokuvien toistot.
        let mine = idx.group_of.get(&versiot::norm(&id)).copied();
        similar.retain(|i| i["id"].as_str().map(versiot::norm).and_then(|x| idx.group_of.get(&x).copied()) != mine || mine.is_none());
        similar = versiot::dedupe(similar, &idx, &u, true);
        collection = collection_items(&state, &v, &idx, &u, &id).await;
        // Jatko-osat näkyvät omalla rivillään, joten ne pois samankaltaisista.
        let in_collection: std::collections::HashSet<String> =
            collection.iter().filter_map(|i| i["id"].as_str().map(versiot::norm)).collect();
        similar.retain(|i| i["id"].as_str().map(versiot::norm).is_none_or(|x| !in_collection.contains(&x)));
    } else {
        out["versions"] = json!([]);
    }
    // beta.61: TV-tallenne näytetään tunnistetun elokuvan tiedoilla.
    if let Some(r) = crate::tallenne::rivi(&state, &id).await {
        crate::tallenne::sovita(&mut out, Some(&r), true);
        out["tallenne"] = crate::tallenne::tila_json(&r, &v);
    } else if let Some(t) = crate::tunnistus::tila_json(&state, &v, &id, out["type"].as_str().unwrap_or("")).await {
        // 1.1: kirjaston elokuvan tai sarjan tunnistuksen korjaus (aikuisen profiili).
        out["tunnistus"] = t;
    }
    out["similar"] = json!(similar);
    out["collection"] = json!(collection);
    Ok(Json(out))
}

/// Saman TMDb-kokoelman muut elokuvat (jatko-osat) julkaisuvuoden mukaan, profiilin omalla
/// tunnuksella haettuina (ikärajat ja kirjastot pätevät), tuplaversiot pois.
async fn collection_items(state: &AppState, v: &Viewer, idx: &versiot::Index, u: &versiot::UserView, id: &str) -> Vec<Value> {
    let me = versiot::norm(id);
    let Some(c) = idx.collection_of.get(&me) else {
        return Vec::new();
    };
    let mine = idx.group_of.get(&me).copied();
    let ids: Vec<String> = idx
        .collections
        .get(c)
        .map(|all| {
            all.iter()
                .filter(|x| {
                    let n = versiot::norm(x);
                    n != me && (mine.is_none() || idx.group_of.get(&n).copied() != mine)
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    if ids.is_empty() {
        return Vec::new();
    }
    let q = vec![
        uid(v),
        ("ids", ids.join(",")),
        ("fields", LIST_FIELDS.into()),
        ("enableUserData", "true".into()),
        ("imageTypeLimit", "1".into()),
        ("enableImageTypes", IMAGE_TYPES.into()),
    ];
    let mut list = match call(state, v, Method::GET, "/Items", &q, None).await {
        Ok(r) => versiot::dedupe(items_of(&r), idx, u, true),
        Err(e) => {
            tracing::debug!(virhe = %e, "kokoelmarivi jäi pois");
            return Vec::new();
        }
    };
    list.sort_by_key(|i| (i["year"].as_i64().unwrap_or(i64::MAX), i["name"].as_str().unwrap_or("").to_string()));
    list
}

/// Oma lista (beta.17): profiilin Jellyfin-suosikki.
pub async fn add_favorite(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    let r = call(&state, &v, Method::POST, &format!("/UserFavoriteItems/{id}"), &[uid(&v)], None).await?;
    Ok(Json(json!({ "userData": user_data(&json!({ "UserData": r })) })))
}

pub async fn remove_favorite(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    let r = call(&state, &v, Method::DELETE, &format!("/UserFavoriteItems/{id}"), &[uid(&v)], None).await?;
    Ok(Json(json!({ "userData": user_data(&json!({ "UserData": r })) })))
}

pub async fn seasons(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    let q = vec![uid(&v), ("fields", LIST_FIELDS.into()), ("enableUserData", "true".into())];
    // 1.5.2: sama sarja useassa kansiossa → kaikkien kopioiden kaudet.
    let jasenet = crate::sarjat::jasenet(&state, &v, &id).await;
    if jasenet.len() > 1 {
        return Ok(Json(crate::sarjat::kaudet(&state, &v, &jasenet, &q).await?));
    }
    let r = call(&state, &v, Method::GET, &format!("/Shows/{id}/Seasons"), &q, None).await?;
    Ok(Json(json!({ "items": items_of(&r) })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EpisodesQuery {
    season_id: Option<String>,
}

pub async fn episodes(
    State(state): State<AppState>,
    v: Viewer,
    Path(id): Path<String>,
    Query(q): Query<EpisodesQuery>,
) -> AppResult<Json<Value>> {
    check_id(&id)?;
    let mut query = vec![
        uid(&v),
        ("fields", "Overview,PrimaryImageAspectRatio".into()),
        ("enableUserData", "true".into()),
        ("imageTypeLimit", "1".into()),
    ];
    if let Some(s) = &q.season_id {
        check_id(s)?;
    }
    let jasenet = crate::sarjat::jasenet(&state, &v, &id).await;
    if jasenet.len() > 1 {
        let lista = crate::sarjat::jaksot_raaka(&state, &v, &jasenet, q.season_id.as_deref(), &query).await?;
        return Ok(Json(json!({ "items": items_of(&json!({ "Items": lista })) })));
    }
    if let Some(s) = q.season_id {
        query.push(("seasonId", s));
    }
    let r = call(&state, &v, Method::GET, &format!("/Shows/{id}/Episodes"), &query, None).await?;
    Ok(Json(json!({ "items": items_of(&r) })))
}

/// Seuraava jakso jakson jälkeen (automaattinen jatko soittimessa).
pub async fn next(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    let item = call(&state, &v, Method::GET, &format!("/Items/{id}"), &[uid(&v)], None).await?;
    let Some(series) = str_of(&item, "SeriesId").map(String::from) else {
        return Ok(Json(json!({ "next": null, "previous": null })));
    };
    // 1.5.2: kopioiden yhdistetystä jaksolistasta (kausi voi jatkua toisessa kansiossa).
    // 0.41.0: myös edellinen jakso (soittimen Edellinen jakso -painike), samasta listasta.
    let jasenet = crate::sarjat::jasenet(&state, &v, &series).await;
    let q = vec![uid(&v), ("fields", "Overview,PrimaryImageAspectRatio".into()), ("enableUserData", "true".into())];
    let lista = if jasenet.len() > 1 {
        crate::sarjat::jaksot_raaka(&state, &v, &jasenet, None, &q).await?
    } else {
        let r = call(&state, &v, Method::GET, &format!("/Shows/{series}/Episodes"), &q, None).await?;
        r["Items"].as_array().cloned().unwrap_or_default()
    };
    let next = crate::sarjat::seuraava(&lista, &item).map(|i| map_item(&i));
    let previous = crate::sarjat::edellinen(&lista, &item).map(|i| map_item(&i));
    Ok(Json(json!({ "next": next, "previous": previous })))
}

#[derive(Deserialize)]
pub struct SearchQuery {
    q: String,
}

pub async fn search(State(state): State<AppState>, v: Viewer, Query(s): Query<SearchQuery>) -> AppResult<Json<Value>> {
    let term = s.q.trim();
    if term.is_empty() {
        return Ok(Json(json!({ "items": [] })));
    }
    if term.chars().count() > 100 {
        return Err(AppError::BadRequest("hakusana on liian pitkä".into()));
    }
    let base = |types: &str, limit: u32| -> Vec<(&'static str, String)> {
        vec![
            uid(&v),
            ("searchTerm", term.to_string()),
            ("recursive", "true".into()),
            ("includeItemTypes", types.into()),
            ("limit", limit.to_string()),
            ("fields", LIST_FIELDS.into()),
            ("enableUserData", "true".into()),
            ("imageTypeLimit", "1".into()),
            ("enableImageTypes", IMAGE_TYPES.into()),
        ]
    };
    // Videot, musiikki ja esittäjät erikseen, jotta kappaleet eivät syrjäytä elokuvia.
    let (vidx, vview) = state.versions.view(&state, &v).await;
    let mut video_q = base("Movie,Series,Episode", 48);
    if let Some(p) = vview.exclude_param() {
        video_q.push(("excludeItemIds", p));
    }
    let music_q = base("MusicAlbum,Audio", 40);
    let artist_q = vec![
        uid(&v),
        ("searchTerm", term.to_string()),
        ("limit", "12".to_string()),
        ("fields", "PrimaryImageAspectRatio".to_string()),
        ("imageTypeLimit", "1".to_string()),
        ("enableImageTypes", "Primary,Backdrop".to_string()),
    ];
    let (video, music, artists, people) = tokio::join!(
        call(&state, &v, Method::GET, "/Items", &video_q, None),
        call(&state, &v, Method::GET, "/Items", &music_q, None),
        call(&state, &v, Method::GET, "/Artists", &artist_q, None),
        // 1.2: henkilöt, joilla on profiilille näkyviä nimikkeitä.
        crate::henkilot::hae(&state, &v, term),
    );
    let music = music.map(|r| items_of(&r)).unwrap_or_default();
    let (albums, tracks): (Vec<Value>, Vec<Value>) = music.into_iter().partition(|i| i["type"] == "album");
    Ok(Json(json!({
        "items": versiot::dedupe(items_of(&video?), &vidx, &vview, true),
        "albums": albums,
        "tracks": tracks,
        "artists": artists.map(|r| items_of(&r)).unwrap_or_default(),
        "people": people,
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuodatinQuery {
    parent_id: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
}

/// 1.2: `GET /api/suodattimet?parentId=&type=`: kirjaston suodattimien vaihtoehdot profiilin näkymästä
/// (vuodet, ikärajat, lajityypit, studiot ja kanavat). Kielet ovat käyttöliittymässä kiinteänä listana.
pub async fn suodattimet(State(state): State<AppState>, v: Viewer, Query(s): Query<SuodatinQuery>) -> AppResult<Json<Value>> {
    let tyyppi = match s.kind.as_deref() {
        Some("series") => "Series",
        Some("movie") | None => "Movie",
        Some(_) => return Err(AppError::BadRequest("tyyppi movie tai series".into())),
    };
    let mut fq = vec![uid(&v), ("includeItemTypes", tyyppi.to_string())];
    let mut sq = vec![
        uid(&v),
        ("includeItemTypes", tyyppi.to_string()),
        ("enableImages", "false".to_string()),
        ("enableTotalRecordCount", "false".to_string()),
        ("limit", "1000".to_string()),
    ];
    if let Some(p) = &s.parent_id {
        check_id(p)?;
        fq.push(("parentId", p.clone()));
        sq.push(("parentId", p.clone()));
    }
    let (f, st) = tokio::join!(
        call(&state, &v, Method::GET, "/Items/Filters", &fq, None),
        call(&state, &v, Method::GET, "/Studios", &sq, None),
    );
    let f = f?;
    let mut vuodet: Vec<i64> = f.get("Years").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
    vuodet.sort_unstable_by(|a, b| b.cmp(a));
    vuodet.dedup();
    let mut vuosikymmenet: Vec<i64> = vuodet.iter().map(|y| y - y.rem_euclid(10)).collect();
    vuosikymmenet.dedup();
    let genret: Vec<Value> = f.get("Genres").cloned().and_then(|g| g.as_array().cloned()).unwrap_or_default();
    let studiot: Vec<Value> = st
        .map(|r| {
            r.get("Items")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|x| Some(json!({ "id": crate::versiot::norm(str_of(x, "Id")?), "name": str_of(x, "Name")? })))
                        .collect()
                })
                .unwrap_or_default()
        })
        .unwrap_or_default();
    Ok(Json(json!({
        "years": vuodet,
        "decades": vuosikymmenet,
        "ratings": crate::jellyfin::FINNISH_LEVELS,
        "genres": genret,
        "studios": studiot,
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenresQuery {
    parent_id: Option<String>,
}

pub async fn genres(State(state): State<AppState>, v: Viewer, Query(g): Query<GenresQuery>) -> AppResult<Json<Value>> {
    let mut q = vec![uid(&v), ("sortBy", "SortName".into())];
    if let Some(p) = g.parent_id {
        check_id(&p)?;
        q.push(("parentId", p));
    }
    let r = call(&state, &v, Method::GET, "/Genres", &q, None).await?;
    let names: Vec<Value> = r
        .get("Items")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|i| i.get("Name").cloned()).collect())
        .unwrap_or_default();
    Ok(Json(json!({ "genres": names })))
}

pub async fn mark_played(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    let r = call(&state, &v, Method::POST, &format!("/UserPlayedItems/{id}"), &[uid(&v)], None).await?;
    Ok(Json(json!({ "userData": user_data(&json!({ "UserData": r })) })))
}

pub async fn mark_unplayed(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    let r = call(&state, &v, Method::DELETE, &format!("/UserPlayedItems/{id}"), &[uid(&v)], None).await?;
    Ok(Json(json!({ "userData": user_data(&json!({ "UserData": r })) })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tunnisteet() {
        assert!(valid_id("0123456789abcdef0123456789ABCDEF"));
        assert!(valid_id("01234567-89ab-cdef-0123-456789abcdef"));
        assert!(!valid_id("../../etc/passwd"));
        assert!(!valid_id("0123456789abcdef0123456789abcde"));
        assert!(!valid_id("0123456789abcdef0123456789abcdeg"));
    }

    #[test]
    fn jakson_kuvat_tulevat_sarjalta() {
        let ep = json!({
            "Id": "aa", "Type": "Episode", "SeriesId": "ss", "SeriesPrimaryImageTag": "t1",
            "ImageTags": { "Primary": "t2" },
            "ParentBackdropItemId": "ss", "ParentBackdropImageTags": ["t3"]
        });
        let m = map_item(&ep);
        assert_eq!(m["images"]["poster"], "/img/ss/Primary?tag=t1");
        assert_eq!(m["images"]["still"], "/img/aa/Primary?tag=t2");
        assert_eq!(m["images"]["backdrop"], "/img/ss/Backdrop?tag=t3");
        assert_eq!(m["type"], "episode");
    }

    #[test]
    fn kappaleen_kansi_ja_esittajat() {
        let track = json!({
            "Id": "tt", "Type": "Audio", "MediaType": "Audio", "Name": "Biisi",
            "AlbumId": "al", "AlbumPrimaryImageTag": "t9", "Album": "Levy",
            "AlbumArtist": "Mari Boine", "AlbumArtists": [{ "Name": "Mari Boine", "Id": "ar" }],
            "Artists": ["Mari Boine", "Vieras"],
            "ArtistItems": [{ "Name": "Mari Boine", "Id": "ar" }, { "Name": "Vieras", "Id": "vv" }],
            "ImageTags": {}
        });
        let m = map_item(&track);
        assert_eq!(m["type"], "track");
        assert_eq!(m["images"]["poster"], "/img/al/Primary?tag=t9");
        assert_eq!(m["albumArtists"], json!([{ "id": "ar", "name": "Mari Boine" }]));
        assert_eq!(m["artists"][1], json!({ "id": "vv", "name": "Vieras" }));
        // Ilman ArtistItems-kenttää esittäjät tulevat pelkkinä niminä.
        let mut bare = track.clone();
        bare.as_object_mut().unwrap().remove("ArtistItems");
        assert_eq!(map_item(&bare)["artists"][0], json!({ "id": null, "name": "Mari Boine" }));
        // Oma kansikuva voittaa albumin kuvan.
        let mut own = track.clone();
        own["ImageTags"] = json!({ "Primary": "oma" });
        assert_eq!(map_item(&own)["images"]["poster"], "/img/tt/Primary?tag=oma");
    }
}
