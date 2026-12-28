//! Suora TV (19.10.2026): kanavat, ohjelmaopas, tallennukset ja suora toisto.
//!
//! Jellyfin hoitaa virittimet, oppaan ja tallennukset. Toisto kulkee kahta tietä:
//!
//! * **Läpivienti** (Ylen nettilähetys): kanavan lähde on HLS-osoite sallitulla
//!   palvelimella. Selain saa lähetyksen sellaisenaan ytimen kautta: kaikki laadut,
//!   ääniraidat, tekstitykset ja Ylen neljän tunnin aikasiirto. Jellyfin ei ole
//!   toistossa mukana eikä varaa viritintä.
//! * **Jellyfin** (antenni, VBox): Jellyfin avaa lähetyksen, purkaa lomituksen ja
//!   muuntaa sen selaimelle (NVENC). Suljetaan, kun katselu loppuu.
//!
//! Pääsy: profiilin `live_tv_allowed` (lapsille vain erikseen sallittuna, päätös
//! 19.10.2026). Sama oikeus on Jellyfinin käyttäjäpolitiikassa, joten moottori
//! valvoo sen itsekin.
//!
//! **Varakanava** (päätös 20.10.2026, A): jos läpivietävä lähde ei vastaa avattaessa
//! (kodin netti poikki, Yle vaihtanut osoitetta), ydin avaa saman kanavan antennista
//! (`DEPLEX_LIVETV_FALLBACK`, kanavanumerot). Varakanavat eivät näy listassa eikä
//! oppaassa. Varan käyttö kirjataan lokiin (`tapahtuma="yle-vara"`), ja palvelimen
//! tarkistus laskee merkinnät aamutarkistukseen.

use std::{collections::HashSet, time::Duration};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use futures_util::StreamExt;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{
    auth::session::Viewer,
    config::LiveTvConfig,
    error::{AppError, AppResult},
    media::{call, check_id, items_of, str_of, uid},
    playback::{Caps, REMOTE_MAX_BITRATE, StreamExtra, device_profile, normalize_id, sign_stream_with, strip_secrets},
    state::AppState,
};

/// Kanavan lähde, joka välitetään selaimelle sellaisenaan: kiinteän listan palvelin tai
/// (beta.27) ylläpitäjän hyväksymä omien kanavien palvelin.
pub fn passthrough_source(state: &AppState, path: &str) -> Option<url::Url> {
    let u = url::Url::parse(path).ok()?;
    (passthrough_allowed(&state.cfg.livetv.passthrough_hosts, state.cfg.dev_mode, &u) || crate::omat::lapivienti_sallittu(state, &u))
        .then_some(u)
}

/// Läpiviennin yhteys: kiinteän listan palvelimille entinen asiakas, omien kanavien
/// palvelimille (beta.27) asiakas, joka hyväksyy vain julkiset osoitteet eikä seuraa ohjauksia.
pub fn http_for<'a>(state: &'a AppState, u: &url::Url) -> &'a reqwest::Client {
    if passthrough_allowed(&state.cfg.livetv.passthrough_hosts, state.cfg.dev_mode, u) { &state.ext_http } else { &state.omat.virta_http }
}

/// Sallittu läpivientiosoite: https ja palvelin sallittujen listalla. Kehitystilassa
/// (`DEPLEX_DEV=1`) myös http, jotta läpivientiä voi testata paikallisesti.
pub fn passthrough_allowed(hosts: &[String], dev_mode: bool, u: &url::Url) -> bool {
    let scheme_ok = u.scheme() == "https" || (dev_mode && u.scheme() == "http");
    scheme_ok && u.username().is_empty() && u.password().is_none() && u.host_str().is_some_and(|h| hosts.contains(&h.to_ascii_lowercase()))
}

// ------------------------------------------------------------ varakanava

/// Läpivietävän lähteen tarkistuksen aikaraja. Ylen master-soittolista tulee
/// Suomesta alle 0,2 sekunnissa; kodin netin ollessa poikki vara aukeaa tämän jälkeen.
const UPSTREAM_CHECK: Duration = Duration::from_secs(4);

/// Vastaako läpivietävä lähde: soittolista aukeaa aikarajassa ja on HLS:ää
/// (alkaa `#EXTM3U`). Virhe on lyhyt syy lokiin.
pub async fn upstream_alive(state: &AppState, u: &url::Url) -> Result<(), String> {
    let resp = http_for(state, u).get(u.as_str()).timeout(UPSTREAM_CHECK).send().await.map_err(|e| {
        if e.is_timeout() {
            "aikakatkaisu".to_string()
        } else if e.is_connect() {
            "ei yhteyttä".to_string()
        } else {
            "pyyntö epäonnistui".to_string()
        }
    })?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("HTTP {}", status.as_u16()));
    }
    let mut head = Vec::new();
    let mut body = resp.bytes_stream();
    while head.len() < 32 {
        match body.next().await {
            Some(Ok(chunk)) => head.extend_from_slice(&chunk),
            Some(Err(e)) => return Err(if e.is_timeout() { "aikakatkaisu".into() } else { "vastaus katkesi".into() }),
            None => break,
        }
    }
    let text = String::from_utf8_lossy(&head);
    if text.trim_start_matches('\u{feff}').trim_start().starts_with("#EXTM3U") {
        Ok(())
    } else {
        Err("ei HLS-soittolista".into())
    }
}

// ------------------------------------------------------------ Chromecastin palamuoto

/// Läpivietävän soittolistan enimmäiskoko muodon tunnistuksessa.
const FORMAT_PLAYLIST_MAX: usize = 1024 * 1024;

/// Ensimmäisen palan pääte (`aac`, `ts`, `m4s` …) soittolistasta, ilman kyselyosaa.
fn first_segment_ext(playlist: &str) -> Option<String> {
    let line = playlist.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#'))?;
    let path = line.split(['?', '#']).next()?;
    let ext = path.rsplit('/').next()?.rsplit_once('.')?.1;
    Some(ext.to_ascii_lowercase())
}

/// Masterin ensimmäinen laatu ja oletusääniraita (URI). Jos soittolista ei ole master
/// (ei `#EXT-X-STREAM-INF`, esim. BBC News), se on itse videon soittolista: `(None, None)`.
pub fn master_refs(master: &str) -> (Option<String>, Option<String>) {
    let lines: Vec<&str> = master.lines().map(str::trim).collect();
    let video = lines
        .iter()
        .position(|l| l.starts_with("#EXT-X-STREAM-INF"))
        .and_then(|i| lines[i + 1..].iter().find(|l| !l.is_empty() && !l.starts_with('#')))
        .map(|l| l.to_string());
    let uri = |l: &&str| l.split("URI=\"").nth(1).and_then(|r| r.split('"').next()).map(String::from);
    let audios: Vec<&&str> = lines.iter().filter(|l| l.starts_with("#EXT-X-MEDIA:") && l.contains("TYPE=AUDIO") && l.contains("URI=\"")).collect();
    let audio = audios.iter().find(|l| l.contains("DEFAULT=YES")).or(audios.first()).and_then(|l| uri(l));
    (video, audio)
}

/// Chromecastin oletusvastaanotin tarvitsee läpivietävän HLS:n palamuodon (beta.24):
/// (ääni, video) kenttiin `hlsSegmentFormat` ja `hlsVideoSegmentFormat`.
/// - fMP4 (`#EXT-X-MAP`, esim. MTV Uutiset Live) → `fmp4`, `fmp4`
/// - MPEG-TS ja erilliset AAC-ääniraidat (Yle, ORF III) → `aac`, `mpeg2_ts`
/// - MPEG-TS, ääni samoissa paloissa (Al Jazeera, DW) → `ts`, `mpeg2_ts`
pub fn hls_formats(video: &str, audio: Option<&str>) -> (&'static str, &'static str) {
    if video.contains("#EXT-X-MAP") {
        return ("fmp4", "fmp4");
    }
    match audio {
        None => ("ts", "mpeg2_ts"),
        Some(a) if a.contains("#EXT-X-MAP") => ("fmp4", "mpeg2_ts"),
        Some(a) => match first_segment_ext(a).as_deref() {
            Some("ts") => ("ts", "mpeg2_ts"),
            Some("mp3") => ("mp3", "mpeg2_ts"),
            Some("ac3") => ("ac3", "mpeg2_ts"),
            Some("m4s" | "mp4" | "m4a") => ("fmp4", "mpeg2_ts"),
            _ => ("aac", "mpeg2_ts"),
        },
    }
}

/// Soittolista sallitulta läpivientipalvelimelta (aikaraja ja kokoraja).
async fn fetch_playlist(state: &AppState, u: &url::Url) -> Option<String> {
    passthrough_source(state, u.as_str())?;
    let resp = http_for(state, u).get(u.as_str()).timeout(UPSTREAM_CHECK).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let raw = crate::stream::read_limited(resp, FORMAT_PLAYLIST_MAX).await?;
    Some(String::from_utf8_lossy(&raw).into_owned())
}

/// Läpivietävän kanavan palamuoto televisiota varten. Jos lähdettä ei saada luettua,
/// käytetään Ylen muotoa (AAC + MPEG-TS) kuten ennen beta.24:ää.
pub async fn cast_hls_formats(state: &AppState, upstream: &url::Url) -> (&'static str, &'static str) {
    const OLETUS: (&str, &str) = ("aac", "mpeg2_ts");
    let Some(master) = fetch_playlist(state, upstream).await else {
        return OLETUS;
    };
    let (video_ref, audio_ref) = master_refs(&master);
    let video = match video_ref {
        None => master,
        Some(r) => match upstream.join(&r).ok() {
            Some(u) => match fetch_playlist(state, &u).await {
                Some(v) => v,
                None => return OLETUS,
            },
            None => return OLETUS,
        },
    };
    let audio = match audio_ref {
        None => None,
        Some(r) => match upstream.join(&r).ok() {
            Some(u) => match fetch_playlist(state, &u).await {
                Some(a) => Some(a),
                None => return OLETUS,
            },
            None => return OLETUS,
        },
    };
    let formats = hls_formats(&video, audio.as_deref());
    tracing::debug!(aani = formats.0, video = formats.1, "cast: läpivietävän kanavan palamuoto");
    formats
}

/// Kanavan numero Jellyfinin kanavatiedoista (M3U:n `tvg-chno`).
fn number_of(c: &Value) -> Option<&str> {
    c.get("ChannelNumber").or_else(|| c.get("Number")).and_then(Value::as_str)
}

/// Kaikkien kanavien haku (myös varakanavat) ilman kuvia ja ohjelmia.
pub fn all_channels_query(user_id: &str) -> Vec<(&'static str, String)> {
    vec![
        ("userId", user_id.to_string()),
        ("enableImages", "false".into()),
        ("enableUserData", "false".into()),
        ("addCurrentProgram", "false".into()),
        ("limit", "500".into()),
    ]
}

/// Varakanava kaikkien kanavien listasta ensisijaisen kanavan numeron mukaan.
/// Palauttaa varakanavan tunnisteen ja ensisijaisen kanavan numeron.
pub fn backup_channel(cfg: &LiveTvConfig, all: &[Value], channel_id: &str) -> Option<(String, String)> {
    let want = normalize_id(channel_id);
    let primary = all.iter().find(|c| c["Id"].as_str().is_some_and(|id| normalize_id(id) == want))?;
    let number = number_of(primary)?;
    let backup_number = cfg.fallback_for(number)?;
    let backup = all.iter().find(|c| number_of(c) == Some(backup_number))?;
    Some((backup["Id"].as_str()?.to_string(), number.to_string()))
}

/// beta.64: tekstitetty rinnakkaiskanava kaikkien kanavien listasta ensisijaisen kanavan numeron mukaan.
pub fn subtitled_channel(cfg: &LiveTvConfig, all: &[Value], channel_id: &str) -> Option<(String, String)> {
    let want = normalize_id(channel_id);
    let primary = all.iter().find(|c| c["Id"].as_str().is_some_and(|id| normalize_id(id) == want))?;
    let number = number_of(primary)?;
    let sub_number = cfg.tekstitys_for(number)?;
    let sub = all.iter().find(|c| number_of(c) == Some(sub_number))?;
    Some((sub["Id"].as_str()?.to_string(), number.to_string()))
}

/// Lokimerkintä varan käytöstä. palvelimen tarkistus laskee `"yle-vara"`-merkinnät
/// (pakotetut ovat `"yle-vara-pakotettu"`, eivätkä ne laske).
pub fn log_fallback(number: &str, why: &str, forced: bool, via: &'static str) {
    if forced {
        tracing::info!(tapahtuma = "yle-vara-pakotettu", kanava = %number, kautta = via, "suora TV: varakanava pakotettu (ylläpitäjä)");
    } else {
        tracing::warn!(tapahtuma = "yle-vara", kanava = %number, syy = %why, kautta = via, "suora TV: nettilähetys ei vastannut, kanava avataan antennista");
    }
}

fn require_live(v: &Viewer, state: &AppState) -> AppResult<()> {
    if !state.cfg.livetv.enabled() {
        return Err(AppError::NotFound);
    }
    if !v.profile.live_tv_allowed() {
        return Err(AppError::Forbidden("suora TV ei ole käytössä tällä profiililla"));
    }
    Ok(())
}

fn require_manage(v: &Viewer, state: &AppState) -> AppResult<()> {
    require_live(v, state)?;
    if !v.profile.live_tv_manage() {
        return Err(AppError::Forbidden("tallennuksia hallitsevat aikuisten profiilit"));
    }
    Ok(())
}

fn parse_date(v: &Value) -> Option<OffsetDateTime> {
    v.as_str().and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
}

fn iso(t: OffsetDateTime) -> String {
    t.format(&Rfc3339).unwrap_or_default()
}

/// Jellyfinin ohjelma → käyttöliittymän muoto.
pub fn map_program(p: &Value) -> Value {
    json!({
        "id": p.get("Id"),
        "channelId": p.get("ChannelId"),
        "name": p.get("Name"),
        "episodeTitle": p.get("EpisodeTitle"),
        "start": p.get("StartDate"),
        "end": p.get("EndDate"),
        "overview": p.get("Overview"),
        "seasonNumber": p.get("ParentIndexNumber"),
        "episodeNumber": p.get("IndexNumber"),
        "year": p.get("ProductionYear"),
        "officialRating": p.get("OfficialRating"),
        "isMovie": p.get("IsMovie").and_then(Value::as_bool).unwrap_or(false),
        "isSports": p.get("IsSports").and_then(Value::as_bool).unwrap_or(false),
        "isNews": p.get("IsNews").and_then(Value::as_bool).unwrap_or(false),
        "isKids": p.get("IsKids").and_then(Value::as_bool).unwrap_or(false),
        "isSeries": p.get("IsSeries").and_then(Value::as_bool).unwrap_or(false),
        "isLive": p.get("IsLive").and_then(Value::as_bool).unwrap_or(false),
        "isPremiere": p.get("IsPremiere").and_then(Value::as_bool).unwrap_or(false),
        "timerId": p.get("TimerId"),
        "seriesTimerId": p.get("SeriesTimerId"),
    })
}

fn channel_number(c: &Value) -> f64 {
    c.get("ChannelNumber")
        .or_else(|| c.get("Number"))
        .and_then(Value::as_str)
        .and_then(|n| n.parse::<f64>().ok())
        .unwrap_or(f64::MAX)
}

/// Muut kanavat (päätös 1.11.2026): numerot 100 alkaen (`livetv/muut.m3u`). Käyttöliittymä
/// näyttää ne omana ryhmänään nykyisten kanavien perässä.
pub const OTHER_FROM: f64 = 100.0;

fn map_channel(c: &Value) -> Value {
    let id = str_of(c, "Id").unwrap_or("");
    let n = channel_number(c);
    let other = n >= OTHER_FROM && n < f64::MAX;
    let image = c
        .get("ImageTags")
        .and_then(|t| t.get("Primary"))
        .and_then(Value::as_str)
        .map(|tag| crate::media::img(id, "Primary", tag))
        .unwrap_or(Value::Null);
    json!({
        "id": c.get("Id"),
        "name": c.get("Name"),
        "number": c.get("ChannelNumber").or_else(|| c.get("Number")),
        "image": image,
        "other": other,
    })
}

async fn channels_raw(state: &AppState, v: &Viewer) -> AppResult<Vec<Value>> {
    let q = vec![
        uid(v),
        ("enableImages", "true".into()),
        ("enableUserData", "false".into()),
        ("addCurrentProgram", "false".into()),
        ("limit", "200".into()),
    ];
    let r = call(state, v, Method::GET, "/LiveTv/Channels", &q, None).await?;
    let mut list = r.get("Items").and_then(Value::as_array).cloned().unwrap_or_default();
    // Varakanavat ja tekstitetyt rinnakkaiskanavat (beta.64) ovat Jellyfinissä, mutta eivät näy
    // katsojalle (ydin avaa ne tarvittaessa).
    list.retain(|c| !number_of(c).is_some_and(|n| state.cfg.livetv.is_hidden_channel(n)));
    list.sort_by(|a, b| channel_number(a).total_cmp(&channel_number(b)).then_with(|| a["Name"].as_str().cmp(&b["Name"].as_str())));
    Ok(list)
}

/// 1.11.0: näkyvien kanavien tunnisteet ohjelmahakuun (`channelIds`). Tyhjä lista = ei rajausta.
fn channel_ids(chans: &[Value]) -> Option<String> {
    let ids: Vec<&str> = chans.iter().filter_map(|c| c["Id"].as_str()).collect();
    (!ids.is_empty()).then(|| ids.join(","))
}

async fn programs_between(
    state: &AppState,
    v: &Viewer,
    from: OffsetDateTime,
    to: OffsetDateTime,
    channel_ids: Option<&str>,
) -> AppResult<Vec<Value>> {
    programs_filtered(state, v, from, to, channel_ids, None).await
}

/// Oppaan luokat (beta.15): Jellyfin merkitsee ohjelmat opas.xml:n luokista
/// (asetukset `MovieCategories` = elokuvat, `SportsCategories` = urheilu).
pub fn guide_kind(kind: &str) -> Option<&'static str> {
    match kind {
        "movie" | "elokuvat" => Some("isMovie"),
        "sports" | "urheilu" => Some("isSports"),
        _ => None,
    }
}

async fn programs_filtered(
    state: &AppState,
    v: &Viewer,
    from: OffsetDateTime,
    to: OffsetDateTime,
    channel_ids: Option<&str>,
    kind: Option<&'static str>,
) -> AppResult<Vec<Value>> {
    let mut q = vec![
        uid(v),
        ("minEndDate", iso(from)),
        ("maxStartDate", iso(to)),
        ("sortBy", "StartDate".into()),
        ("sortOrder", "Ascending".into()),
        ("enableImages", "false".into()),
        ("enableUserData", "false".into()),
        ("enableTotalRecordCount", "false".into()),
        ("fields", "Overview".into()),
        ("limit", "3000".into()),
    ];
    if let Some(ids) = channel_ids {
        q.push(("channelIds", ids.to_string()));
    }
    if let Some(k) = kind {
        q.push((k, "true".into()));
    }
    let r = call(state, v, Method::GET, "/LiveTv/Programs", &q, None).await?;
    Ok(r.get("Items").and_then(Value::as_array).cloned().unwrap_or_default())
}

// ------------------------------------------------------------ tila

pub async fn status(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    let enabled = state.cfg.livetv.enabled() && v.profile.live_tv_allowed();
    Ok(Json(json!({
        "enabled": enabled,
        "canManage": enabled && v.profile.live_tv_manage(),
    })))
}

// ------------------------------------------------------------ kanavat ja opas

/// Kanavat nykyisine ja seuraavine ohjelmineen.
pub async fn channels(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    require_live(&v, &state)?;
    let now = OffsetDateTime::now_utc();
    // 1.11.0: ohjelmat vain näkyviltä kanavilta (piilotetut tallennuskanavat veisivät hakurajan).
    let chans = channels_raw(&state, &v).await?;
    let ids = channel_ids(&chans);
    let progs = programs_between(&state, &v, now, now + time::Duration::hours(8), ids.as_deref()).await.unwrap_or_default();
    let out: Vec<Value> = chans
        .iter()
        .map(|c| {
            let id = c["Id"].as_str().unwrap_or("");
            let mine: Vec<&Value> = progs.iter().filter(|p| p["ChannelId"].as_str() == Some(id)).collect();
            let current = mine.iter().find(|p| {
                parse_date(&p["StartDate"]).is_some_and(|s| s <= now) && parse_date(&p["EndDate"]).is_some_and(|e| e > now)
            });
            let upcoming: Vec<Value> = mine
                .iter()
                .filter(|p| parse_date(&p["StartDate"]).is_some_and(|s| s > now))
                .take(3)
                .map(|p| map_program(p))
                .collect();
            let mut ch = map_channel(c);
            // beta.66: mainoskatko alkaa itsestään vain mitatusti luotettavilla kanavilla.
            if let Some(sek) = ch["number"].as_str().and_then(|n| state.cfg.livetv.autokatko_for(n)) {
                ch["autoBreak"] = json!(sek);
            }
            ch["now"] = current.map(|p| map_program(p)).unwrap_or(Value::Null);
            ch["upcoming"] = json!(upcoming);
            ch
        })
        .collect();
    // beta.27: katsojan omat kanavat (hyväksytyt palvelimet) listan loppuun, numerot 500–699.
    // beta.31: yksityiset vain avattuna; `privateChannels` kertoo, näytetäänkö avaus/lukitus.
    let mut out = out;
    // beta.52: kioskissa vain palvelimen kanavat (omien ja jaettujen lähettäjä ei ole hyväksynyt yleisökäyttöä).
    let (omat, yksityiset) = if v.auth.kioski.on() { (Vec::new(), json!({ "available": false, "unlocked": false, "until": null })) } else { crate::omat::kanavat_listaan(&state, &v).await };
    out.extend(omat);
    // 1.11.0: omien kanavien ohjelmille tallennustieto.
    {
        let mut ohjelmat: Vec<&mut Value> = Vec::new();
        for c in out.iter_mut().filter(|c| c["own"] == true) {
            let Some(o) = c.as_object_mut() else { continue };
            for (k, x) in o.iter_mut() {
                match k.as_str() {
                    "now" if x.is_object() => ohjelmat.push(x),
                    "upcoming" => ohjelmat.extend(x.as_array_mut().into_iter().flatten()),
                    _ => {}
                }
            }
        }
        crate::omat_tallennus::merkitse(&state, &v, &mut ohjelmat).await;
    }
    Ok(Json(json!({ "channels": out, "serverTime": iso(now), "privateChannels": yksityiset })))
}

#[derive(Deserialize)]
pub struct GuideQuery {
    start: Option<String>,
    hours: Option<i64>,
    /// beta.15: `movie` tai `sports` = vain sen luokan ohjelmat, koko opas kerralla.
    kind: Option<String>,
}

/// Ohjelmaopas aikaikkunalle (enintään 24 tuntia, 1 vrk taaksepäin – 8 vrk eteenpäin).
/// Luokan kanssa (`kind`) ikkuna voi olla koko opas (enintään 9 vrk), koska ohjelmia on vähän.
pub async fn guide(State(state): State<AppState>, v: Viewer, Query(g): Query<GuideQuery>) -> AppResult<Json<Value>> {
    require_live(&v, &state)?;
    let kind = match g.kind.as_deref().filter(|k| !k.is_empty()) {
        Some(k) => Some(guide_kind(k).ok_or_else(|| AppError::BadRequest("luokka movie tai sports".into()))?),
        None => None,
    };
    let now = OffsetDateTime::now_utc();
    let start = match g.start.as_deref() {
        Some(s) => OffsetDateTime::parse(s, &Rfc3339).map_err(|_| AppError::BadRequest("start ISO 8601 -muodossa".into()))?,
        // Luokkalista alkaa käynnissä olevista (pitkä elokuva voi olla alkanut 3 h sitten).
        None if kind.is_some() => now - time::Duration::hours(3),
        None => now - time::Duration::minutes(30),
    };
    if start < now - time::Duration::days(1) || start > now + time::Duration::days(8) {
        return Err(AppError::BadRequest("opas ulottuu vuorokauden taaksepäin ja 8 vuorokautta eteenpäin".into()));
    }
    let hours = if kind.is_some() { g.hours.unwrap_or(216).clamp(1, 216) } else { g.hours.unwrap_or(6).clamp(1, 24) };
    let end = start + time::Duration::hours(hours);
    let chans = channels_raw(&state, &v).await?;
    let ids = channel_ids(&chans);
    let progs = programs_filtered(&state, &v, start, end, ids.as_deref(), kind).await;
    // Vain näkyvien kanavien ohjelmat (varakanavilla voi olla sama opas kuin ensisijaisella).
    let shown: HashSet<String> = chans.iter().filter_map(|c| c["Id"].as_str()).map(normalize_id).collect();
    let mut programs: Vec<Value> = progs?
        .iter()
        .filter(|p| p["ChannelId"].as_str().is_some_and(|id| shown.contains(&normalize_id(id))))
        .map(map_program)
        .collect();
    let mut channels: Vec<Value> = chans.iter().map(map_channel).collect();
    // beta.35: omat kanavat oppaaseen (vain ne, joilla on opaslähde; luokkalistaan luokan mukaan).
    let (omat, _) = if v.auth.kioski.on() { (Vec::new(), json!({ "available": false, "unlocked": false, "until": null })) } else { crate::omat::kanavat_listaan(&state, &v).await };
    if !omat.is_empty() {
        let ids: Vec<uuid::Uuid> = omat.iter().filter_map(|c| c["id"].as_str()).filter_map(|s| uuid::Uuid::try_parse(s).ok()).collect();
        let own_programs = crate::omat_opas::ohjelmat_kanaville(&state, &ids, start, end).await;
        for mut c in omat {
            let id = c["id"].as_str().unwrap_or("").to_string();
            let Some(ps) = own_programs.get(&id) else { continue };
            c["now"] = Value::Null;
            c["upcoming"] = json!([]);
            let mine: Vec<Value> = ps.iter().filter(|p| kind.is_none_or(|k| p[k] == true)).cloned().collect();
            if kind.is_some() && mine.is_empty() {
                continue;
            }
            programs.extend(mine);
            channels.push(c);
        }
        // 1.11.0: tallennettavien omien kanavien ohjelmille tallennustieto.
        let mut omat_ohjelmat: Vec<&mut Value> = programs.iter_mut().filter(|p| p["own"] == true).collect();
        crate::omat_tallennus::merkitse(&state, &v, &mut omat_ohjelmat).await;
    }
    Ok(Json(json!({
        "start": iso(start),
        "end": iso(end),
        "kind": g.kind.as_deref().and_then(|k| guide_kind(k)).map(|k| if k == "isMovie" { "movie" } else { "sports" }),
        "serverTime": iso(now),
        "channels": channels,
        "programs": programs,
    })))
}

pub async fn program(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    require_live(&v, &state)?;
    check_id(&id)?;
    let p = call(&state, &v, Method::GET, &format!("/LiveTv/Programs/{id}"), &[uid(&v)], None).await?;
    let mut out = map_program(&p);
    out["channelName"] = p.get("ChannelName").cloned().unwrap_or(Value::Null);
    Ok(Json(out))
}

// ------------------------------------------------------------ tallennukset

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct TimerBody {
    program_id: String,
    /// 1.11.0: oman kanavan ohjelman kanava (oman ohjelman tunniste ei yksin kerro kanavaa).
    #[serde(default)]
    channel_id: Option<String>,
}

async fn timer_defaults(state: &AppState, v: &Viewer, program_id: &str) -> AppResult<Value> {
    check_id(program_id)?;
    call(state, v, Method::GET, "/LiveTv/Timers/Defaults", &[("programId", program_id.to_string())], None).await
}

/// 0.44.0: ajastus hylätään heti, jos Jellyfin ei voi kirjoittaa tallennuskansioon. Muuten ajastus onnistuisi, mutta
/// tallennetta ei koskaan syntyisi.
async fn require_writable_folder(state: &AppState) -> AppResult<()> {
    let Some(kansio) = state.cfg.livetv.recording_path.as_deref() else { return Ok(()) };
    if state.jf.path_writable(kansio).await == Some(false) {
        tracing::error!(kansio, "Jellyfin ei voi kirjoittaa tallennuskansioon: anna kansion omistajaksi käyttäjä 10002 (chown 10002:10002)");
        return Err(AppError::Conflict("tallennuskansio"));
    }
    Ok(())
}

/// Yksittäisen ohjelman tallennus.
pub async fn create_timer(State(state): State<AppState>, v: Viewer, Json(b): Json<TimerBody>) -> AppResult<Json<Value>> {
    require_manage(&v, &state)?;
    require_writable_folder(&state).await?;
    if b.program_id.starts_with("oma-") {
        return create_own_timer(state, v, b).await;
    }
    let defaults = timer_defaults(&state, &v, &b.program_id).await?;
    call(&state, &v, Method::POST, "/LiveTv/Timers", &[], Some(&defaults)).await?;
    tracing::info!(ohjelma = %b.program_id, "tallennus ajastettu");
    program(State(state), v, Path(b.program_id)).await
}

/// 1.11.0: oman kanavan ohjelman tallennus. Jellyfinin ohjelma haetaan tallennuskanavalta saman alun mukaan.
async fn create_own_timer(state: AppState, v: Viewer, b: TimerBody) -> AppResult<Json<Value>> {
    let kanava = b.channel_id.as_deref().ok_or_else(|| AppError::BadRequest("kanava puuttuu".into()))?;
    let jf = crate::omat_tallennus::jf_ohjelma(&state, &v, kanava, &b.program_id).await?;
    let defaults = timer_defaults(&state, &v, &jf).await?;
    call(&state, &v, Method::POST, "/LiveTv/Timers", &[], Some(&defaults)).await?;
    tracing::info!(ohjelma = %jf, "oman kanavan tallennus ajastettu");
    let p = call(&state, &v, Method::GET, &format!("/LiveTv/Programs/{jf}"), &[uid(&v)], None).await?;
    Ok(Json(json!({ "id": b.program_id, "timerId": p.get("TimerId"), "seriesTimerId": null, "recordable": true })))
}

/// 1.11.0: ajastus tai sarja-ajastus vain, jos katsoja näkee sen kanavan (oman kanavan ajastukset rajattu).
async fn require_visible_timer(state: &AppState, v: &Viewer, path: &str, id: &str) -> AppResult<()> {
    let r = crate::omat_tallennus::rajaus(state, v).await;
    if !r.on_omia() {
        return Ok(());
    }
    let lista = call(state, v, Method::GET, path, &[], None).await?;
    let haettu = normalize_id(id);
    let kanava = lista["Items"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["Id"].as_str().map(normalize_id).as_deref() == Some(haettu.as_str())))
        .map(|x| x["ChannelId"].as_str().map(str::to_string));
    match kanava {
        Some(k) if r.sallii(k.as_deref()) => Ok(()),
        _ => Err(AppError::NotFound),
    }
}

pub async fn delete_timer(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<StatusCode> {
    require_manage(&v, &state)?;
    check_id(&id)?;
    require_visible_timer(&state, &v, "/LiveTv/Timers", &id).await?;
    call(&state, &v, Method::DELETE, &format!("/LiveTv/Timers/{id}"), &[], None).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Sarjan tallennus: kaikki tulevat uudet jaksot samalta kanavalta.
pub async fn create_series_timer(State(state): State<AppState>, v: Viewer, Json(b): Json<TimerBody>) -> AppResult<Json<Value>> {
    require_manage(&v, &state)?;
    require_writable_folder(&state).await?;
    if b.program_id.starts_with("oma-") {
        // 1.12.0: omien kanavien sarjatallennus = ytimen sääntö (kanava + ohjelman nimi).
        let kanava = b.channel_id.as_deref().ok_or_else(|| AppError::BadRequest("kanava puuttuu".into()))?;
        return Ok(Json(crate::omat_sarjat::luo(&state, &v, kanava, &b.program_id).await?));
    }
    let mut defaults = timer_defaults(&state, &v, &b.program_id).await?;
    defaults["RecordNewOnly"] = json!(true);
    defaults["RecordAnyChannel"] = json!(false);
    defaults["RecordAnyTime"] = json!(true);
    call(&state, &v, Method::POST, "/LiveTv/SeriesTimers", &[], Some(&defaults)).await?;
    tracing::info!(ohjelma = %b.program_id, "sarjan tallennus ajastettu");
    program(State(state), v, Path(b.program_id)).await
}

pub async fn delete_series_timer(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<StatusCode> {
    require_manage(&v, &state)?;
    if id.starts_with("oma-") {
        crate::omat_sarjat::poista(&state, &v, &id).await?;
        return Ok(StatusCode::NO_CONTENT);
    }
    check_id(&id)?;
    require_visible_timer(&state, &v, "/LiveTv/SeriesTimers", &id).await?;
    call(&state, &v, Method::DELETE, &format!("/LiveTv/SeriesTimers/{id}"), &[], None).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Tulevat ja käynnissä olevat tallennukset sekä sarjatallennukset.
pub async fn timers(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    require_live(&v, &state)?;
    let (t, s, r) = tokio::join!(
        call(&state, &v, Method::GET, "/LiveTv/Timers", &[], None),
        call(&state, &v, Method::GET, "/LiveTv/SeriesTimers", &[], None),
        crate::omat_tallennus::rajaus(&state, &v),
    );
    // 1.11.0: oman kanavan ajastus näkyy vain kanavan katsojille, ja kanavana on oma kanava (toisto, linkit).
    let kanava = |x: &Value| match r.oma(x["ChannelId"].as_str()) {
        Some(oma) => json!(oma.simple().to_string()),
        None => x.get("ChannelId").cloned().unwrap_or(Value::Null),
    };
    let map_timer = |x: &Value| {
        json!({
            "id": x.get("Id"),
            "programId": x.get("ProgramId"),
            "seriesTimerId": x.get("SeriesTimerId"),
            "name": x.get("Name"),
            "channelId": kanava(x),
            "own": r.oma(x["ChannelId"].as_str()).is_some(),
            "channelName": x.get("ChannelName"),
            "start": x.get("StartDate"),
            "end": x.get("EndDate"),
            "status": x.get("Status"),
            "episodeTitle": x.get("ProgramInfo").and_then(|p| p.get("EpisodeTitle")),
        })
    };
    let list = |r: &Value| r.get("Items").and_then(Value::as_array).cloned().unwrap_or_default();
    let t = t?;
    let omat_saannot = crate::omat_sarjat::saannot(&state, &v).await;
    Ok(Json(json!({
        "timers": list(&t).iter().filter(|x| r.sallii(x["ChannelId"].as_str())).map(map_timer).collect::<Vec<_>>(),
        "seriesTimers": s.map(|s| list(&s).iter().filter(|x| r.sallii(x["ChannelId"].as_str())).map(|x| json!({
            "id": x.get("Id"),
            "name": x.get("Name"),
            "channelId": kanava(x),
            "channelName": x.get("ChannelName"),
        })).chain(omat_saannot).collect::<Vec<_>>()).unwrap_or_default(),
    })))
}

/// Valmiit ja käynnissä olevat tallenteet (Jellyfinin kohteita, toistetaan kuten muutkin).
pub async fn recordings(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    require_live(&v, &state)?;
    let q = vec![
        uid(&v),
        ("enableImages", "true".into()),
        ("enableUserData", "true".into()),
        ("fields", "Overview,PrimaryImageAspectRatio,ChannelInfo,DateCreated".into()),
        ("limit", "300".into()),
    ];
    let (r, rajaus) = tokio::join!(call(&state, &v, Method::GET, "/LiveTv/Recordings", &q, None), crate::omat_tallennus::rajaus(&state, &v));
    let r = r?;
    let raw = r.get("Items").and_then(Value::as_array).cloned().unwrap_or_default();
    // 1.11.0: oman kanavan tallenne vain kanavan katsojille.
    let nakyvat: Vec<bool> = raw.iter().map(|i| rajaus.sallii(i["ChannelId"].as_str())).collect();
    let raw: Vec<Value> = raw.into_iter().zip(nakyvat.iter()).filter(|(_, n)| **n).map(|(i, _)| i).collect();
    let items: Vec<Value> = items_of(&r)
        .into_iter()
        .zip(nakyvat.iter())
        .filter(|(_, n)| **n)
        .map(|(i, _)| i)
        .zip(raw.iter())
        .map(|(mut it, src)| {
            it["channelName"] = src.get("ChannelName").cloned().unwrap_or(Value::Null);
            it["recordedAt"] = src.get("StartDate").or_else(|| src.get("DateCreated")).cloned().unwrap_or(Value::Null);
            it["inProgress"] = json!(src.get("Status").and_then(Value::as_str) == Some("InProgress"));
            it
        })
        .collect();
    // beta.61: tunnistetut tallenteet elokuvan tiedoilla; uudet tunnistetaan taustalla.
    let ids: Vec<String> = raw.iter().filter_map(|i| i["Id"].as_str().map(crate::versiot::norm)).collect();
    let rivit = crate::tallenne::rivit(&state, &ids).await;
    let mut items = items;
    for it in items.iter_mut() {
        let r = it["id"].as_str().map(crate::versiot::norm).and_then(|k| rivit.get(&k));
        it["tunnistus"] = r.map(|r| json!(r.tila)).unwrap_or(Value::Null);
        crate::tallenne::sovita(it, r, false);
    }
    let puuttuvat: Vec<crate::tallenne::Tunnistettava> = raw
        .iter()
        .filter(|i| i["Status"] != "InProgress")
        .filter_map(crate::tallenne::tunnistettava)
        .filter(|t| !rivit.contains_key(&crate::versiot::norm(&t.id)))
        .collect();
    if !puuttuvat.is_empty() {
        tokio::spawn(crate::tallenne::tunnista_puuttuvat(state.clone(), puuttuvat));
    }
    Ok(Json(json!({ "items": items, "canDelete": v.profile.live_tv_manage() })))
}

pub async fn delete_recording(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<StatusCode> {
    require_manage(&v, &state)?;
    check_id(&id)?;
    // beta.65: Jellyfinin `DELETE /LiveTv/Recordings/{id}` poistaa vain kirjastomerkinnän ja jättää tiedoston
    // levylle (havaittu tuotannossa 13.11.2026). Tallenne poistetaan siksi kohdepoistolla, joka poistaa myös
    // tiedoston. Kohdepoisto poistaisi minkä tahansa kohteen, joten ensin varmistetaan, että tunniste on tälle
    // profiilille näkyvä tallenne ja että sen tiedosto on tallennuskansiossa.
    let q = vec![uid(&v), ("limit", "500".into()), ("fields", "Path".into())];
    // Koko lista ylläpitotunnuksella: jäännekansion siivous tarvitsee myös muiden profiilien näkemät jaksot.
    let kaikki = state.jf.admin(Method::GET, "/LiveTv/Recordings", &[("limit", "1000".into())], None).await.unwrap_or(Value::Null);
    let lista = call(&state, &v, Method::GET, "/LiveTv/Recordings", &q, None).await?;
    let haettu = crate::versiot::norm(&id);
    let tallenne = lista
        .get("Items")
        .and_then(Value::as_array)
        .and_then(|a| a.iter().find(|i| i["Id"].as_str().map(crate::versiot::norm).as_deref() == Some(haettu.as_str())))
        .ok_or(AppError::NotFound)?;
    if !crate::omat_tallennus::rajaus(&state, &v).await.sallii(tallenne["ChannelId"].as_str()) {
        return Err(AppError::NotFound);
    }
    if !polku_tallennuskansiossa(tallenne["Path"].as_str(), state.cfg.livetv.recording_path.as_deref()) {
        tracing::error!(tallenne = %id, "tallenteen tiedosto ei ole tallennuskansiossa; poistoa ei tehdä");
        return Err(AppError::Upstream("tallenteen tiedosto ei ole tallennuskansiossa".into()));
    }
    if let Err(e) = state.jf.admin(Method::DELETE, &format!("/Items/{id}"), &[], None).await {
        // Tallenne jää näkyviin: parempi kuin merkinnän poisto, joka jättäisi tiedoston levylle näkymättömiin.
        tracing::error!(tallenne = %id, virhe = %e, "tallenteen poisto epäonnistui Jellyfinissa");
        return Err(e.into());
    }
    let _ = sqlx::query("delete from tallenne_tunnistus where item_id = $1").bind(&haettu).execute(&state.db).await;
    tracing::info!(tallenne = %id, "tallenne ja sen tiedosto poistettu");
    // beta.67 (päätös 17.11.2026): sarjatallenteen viimeisen jakson jälkeen levylle jäi tyhjä sarjakansio
    // tietotiedostoineen. Se siivotaan Jellyfinin kautta; epäonnistuminen ei kaada poistoa.
    if let Some(sarja) = tallenne["SeriesId"].as_str() {
        // Jos koko listaa ei saatu, ei siivota (varovainen oletus: muita jaksoja voi olla).
        let muita = kaikki["Items"].as_array().is_none_or(|a| {
            a.iter().any(|i| i["SeriesId"].as_str() == Some(sarja) && i["Id"].as_str().map(crate::versiot::norm).as_deref() != Some(haettu.as_str()))
        });
        if !muita {
            siivoa_sarjakansio(&state, sarja).await;
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Poistaa tallennuskansiossa olevan sarjan kohteen (ja sen kansion), jos sarjassa ei ole enää yhtään jaksoa.
/// Kolme ehtoa ennen poistoa: kohde on sarja, sen kansio on tallennuskansion alla (polku tunnettava) ja jaksoja on nolla.
async fn siivoa_sarjakansio(state: &AppState, sarja: &str) {
    let Some(kansio) = state.cfg.livetv.recording_path.as_deref().filter(|k| !k.is_empty()) else { return };
    if check_id(sarja).is_err() {
        return;
    }
    let tulos: Result<bool, crate::jellyfin::JfError> = async {
        let kohde = state.jf.admin(Method::GET, &format!("/Items/{sarja}"), &[("fields", "Path".into())], None).await?;
        let polku = kohde["Path"].as_str().unwrap_or("");
        if kohde["Type"] != "Series" || polku.is_empty() || !polku_tallennuskansiossa(Some(polku), Some(kansio)) {
            return Ok(false);
        }
        let q = [("parentId", sarja.to_string()), ("recursive", "true".into()), ("includeItemTypes", "Episode,Video,Movie".into()), ("limit", "1".into())];
        let jaksot = state.jf.admin(Method::GET, "/Items", &q, None).await?;
        if jaksot["TotalRecordCount"].as_i64() != Some(0) {
            return Ok(false);
        }
        state.jf.admin(Method::DELETE, &format!("/Items/{sarja}"), &[], None).await?;
        Ok(true)
    }
    .await;
    match tulos {
        Ok(true) => tracing::info!(sarja = %sarja, "tyhjäksi jäänyt sarjatallenteen kansio poistettu"),
        Ok(false) => {}
        Err(e) => tracing::warn!(sarja = %sarja, virhe = %e, "tyhjän sarjakansion siivous ei onnistunut"),
    }
}

/// Onko tallenteen tiedosto tallennuskansion alla. Tuntematon polku tai kansio = ei estetä (Jellyfin ei aina
/// kerro polkua, eikä kansiota ole pakko määrittää); tunnettu polku muualla = estetään.
fn polku_tallennuskansiossa(polku: Option<&str>, kansio: Option<&str>) -> bool {
    match (polku, kansio) {
        (Some(p), Some(k)) if !p.is_empty() && !k.is_empty() => {
            let k = k.trim_end_matches('/');
            !p.split('/').any(|osa| osa == "..") && p.strip_prefix(k).is_some_and(|loppu| loppu.starts_with('/'))
        }
        _ => true,
    }
}

// ------------------------------------------------------------ suora toisto

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct PlayBody {
    caps: Caps,
    max_bitrate: Option<i64>,
    /// Ylläpitäjä: avaa varakanava, vaikka nettilähetys vastaisi (todennus ja vianetsintä).
    fallback: bool,
    /// beta.64: katsoja haluaa tekstityksen (antennikanavat, joilla on tekstitetty rinnakkaiskanava).
    /// beta.67 (päätös 17.11.2026): puuttuva kenttä = profiilin tekstitysasetuksen mukaan (TV-sovellus,
    /// puhelinsovellus, kioski ja etätoisto eivät lähetä omaa valintaa): tekstitys on päällä, ellei
    /// profiilin asetus "Milloin tekstitys näytetään" ole "ei koskaan" tai "vain pakotetut".
    subtitles: Option<bool>,
    /// 0.42.3: selaimen välilehden tunniste (sama istunto voi katsoa kahta kanavaa eri välilehdillä).
    /// Televisiot ja puhelin eivät lähetä: istunto = yksi soitin.
    soitin: Option<String>,
}

/// Kanavan lähde ilman lähetyksen avaamista (ei varaa viritintä).
async fn channel_source(state: &AppState, v: &Viewer, channel_id: &str, profile: &Value) -> AppResult<Value> {
    let body = json!({ "UserId": v.jf.user_id, "DeviceProfile": profile, "AutoOpenLiveStream": false });
    let info = call(state, v, Method::POST, &format!("/Items/{channel_id}/PlaybackInfo"), &[uid(v)], Some(&body)).await?;
    info["MediaSources"]
        .as_array()
        .and_then(|a| a.first())
        .cloned()
        .ok_or_else(|| AppError::BadRequest("kanavalla ei ole lähdettä".into()))
}

/// Suora toisto: läpivienti (Yle) tai Jellyfinin avaama ja muuntama lähetys (antenni).
/// Jos läpivietävä lähde ei vastaa, avataan kanavan varakanava (sama kanava antennista).
pub async fn play(
    State(state): State<AppState>,
    v: Viewer,
    Path(channel_id): Path<String>,
    headers: HeaderMap,
    Json(b): Json<PlayBody>,
) -> AppResult<Json<Value>> {
    // 0.42.3: soittimen edelliset lähetykset kiinni ennen avausta, jotta viritin vapautuu. Avaus tehdään
    // omassa tehtävässään: jos soitin katkaisee pyynnön (kanavaa vaihdettiin), avattu lähetys kirjataan
    // silti ja suljetaan, eikä se jää varaamaan viritintä.
    let soitin = (v.auth.session.id, crate::virittimet::soittimen_tunniste(b.soitin.as_deref()));
    let (vuoro, edelliset) = state.virittimet.aloita(&soitin);
    for l in &edelliset {
        crate::virittimet::sulje(&state, l).await;
    }
    let tehtava = {
        let (state, v, channel_id, headers) = (state.clone(), v.clone(), channel_id.clone(), headers.clone());
        tokio::spawn(async move {
            let r = play_inner(state.clone(), &v, channel_id, &headers, b).await;
            kirjaa_avaus(&state, &v, &soitin, vuoro, r).await
        })
    };
    let r = tehtava.await.map_err(|e| AppError::Upstream(format!("kanavan avaus keskeytyi: {e}")))?;
    if r.is_ok() && !v.auth.kioski.on() {
        // beta.22: katseluloki (tilastot), pyydetty kanava myös varakanavaa käytettäessä.
        crate::tilastot::kirjaa_suora(&state, &v, &headers, &channel_id);
    }
    r
}

/// Avattu antennilähetys kirjanpitoon. Jos soitin ehti pyytää toista kanavaa, lähetys suljetaan heti.
async fn kirjaa_avaus(
    state: &AppState,
    v: &Viewer,
    soitin: &crate::virittimet::Soitin,
    vuoro: u64,
    r: AppResult<Json<Value>>,
) -> AppResult<Json<Value>> {
    let Ok(Json(out)) = r else { return r };
    let Some(ls) = out["liveStreamId"].as_str().filter(|_| out["mode"] == "jellyfin") else {
        return Ok(Json(out));
    };
    let l = crate::virittimet::Lahetys {
        live_stream_id: ls.to_string(),
        play_session_id: out["playSessionId"].as_str().map(String::from),
        jf: v.jf.clone(),
    };
    if state.virittimet.lisaa(soitin, vuoro, l.clone()) {
        return Ok(Json(out));
    }
    tracing::info!(tapahtuma = "korvattu-avaus-suljettu", "suora TV: kanavaa vaihdettiin ennen kuin avaus valmistui, lähetys suljettu");
    crate::virittimet::sulje(state, &l).await;
    Err(AppError::Conflict("kanavaa vaihdettiin ennen kuin tämä avaus valmistui"))
}

async fn play_inner(state: AppState, v: &Viewer, channel_id: String, headers: &HeaderMap, b: PlayBody) -> AppResult<Json<Value>> {
    require_live(v, &state)?;
    check_id(&channel_id)?;
    if b.fallback && (!v.auth.is_admin() || v.auth.kioski.on()) {
        return Err(AppError::Forbidden("varakanavan pakotus on vain ylläpitäjälle"));
    }
    let mut max_bitrate = b.max_bitrate.unwrap_or(20_000_000).clamp(1_000_000, 60_000_000);
    // Kodin ulkopuolella sama bittinopeusraja kuin tallenteilla (beta.14). Kokorajaa ei
    // tarvita: antennikanavat ovat enintään 1920×1080.
    if !crate::modules::kotona_laatuun(headers, &state.cfg.home_networks) {
        max_bitrate = max_bitrate.min(REMOTE_MAX_BITRATE);
    }
    // beta.27: oma kanava läpivientinä (ei varakanavaa, ei Jellyfiniä). Ei kioskissa (beta.52).
    let oma = if v.auth.kioski.on() { None } else { crate::omat::lahde_toistoon(&state, v, &channel_id).await? };
    if let Some(upstream) = oma {
        if b.fallback {
            return Err(AppError::BadRequest("omalla kanavalla ei ole varakanavaa".into()));
        }
        return Ok(Json(passthrough_json(&state, v, &channel_id, &upstream)));
    }
    let profile = device_profile(&b.caps, max_bitrate);
    let source = channel_source(&state, v, &channel_id, &profile).await?;
    let path = source["Path"].as_str().unwrap_or("");

    let Some(upstream) = passthrough_source(&state, path) else {
        if b.fallback {
            return Err(AppError::BadRequest("kanava ei ole nettilähetys, varakanavaa ei käytetä".into()));
        }
        let haluaa = match b.subtitles {
            Some(x) => x,
            None => !matches!(crate::asetukset::lue(&state.db, v.profile.id).await.subtitle_mode.as_str(), "off" | "forced"),
        };
        return open_antenna(&state, v, &channel_id, max_bitrate, &profile, haluaa).await;
    };
    if v.auth.kioski.on() {
        // Nettilähetys ei varaa viritintä: televisio vaihtoi antennikanavalta → paikka vapaaksi
        // (0.42.3: itse lähetys on jo suljettu, `play`).
        state.kioski.vapauta(v.auth.session.id);
    }
    let problem = if b.fallback { Some("pakotettu".to_string()) } else { upstream_alive(&state, &upstream).await.err() };
    let Some(why) = problem else {
        return Ok(Json(passthrough_json(&state, v, &channel_id, &upstream)));
    };
    match find_backup(&state, v, &channel_id).await {
        Some((backup_id, number)) => {
            log_fallback(&number, &why, b.fallback, if v.auth.is_device() { "tv-sovellus" } else { "selain" });
            open_tuner(&state, v, &backup_id, &channel_id, max_bitrate, &profile).await.inspect_err(|e| {
                tracing::warn!(kanava = %number, virhe = %e, "suora TV: varakanava ei auennut");
            })
        }
        None if b.fallback => Err(AppError::BadRequest("kanavalla ei ole varakanavaa".into())),
        None => {
            // Ei varaa: annetaan selaimen yrittää lähdettä (virhe näkyy toistossa).
            tracing::warn!(syy = %why, "suora TV: läpivietävä lähde ei vastannut, eikä kanavalla ole varakanavaa");
            Ok(Json(passthrough_json(&state, v, &channel_id, &upstream)))
        }
    }
}

fn passthrough_json(state: &AppState, v: &Viewer, channel_id: &str, upstream: &url::Url) -> Value {
    let file = upstream.path_segments().and_then(|mut s| s.next_back()).unwrap_or("playlist.m3u8").to_string();
    let rest = format!("ext/{}/{}", normalize_id(channel_id), file);
    let url = sign_stream_with(state, v, channel_id, &rest, StreamExtra { upstream: Some(upstream.to_string()), cast: None });
    json!({
        "kind": "hls",
        "mode": "passthrough",
        "url": url,
        "channelId": channel_id,
    })
}

/// Antennikanava (beta.64): jos kanavalla on tekstitetty rinnakkaiskanava ja katsoja haluaa
/// tekstityksen, avataan se. Jos rinnakkaiskanava ei aukea (deplex-teksti alhaalla, lähetyksessä ei
/// juuri nyt ole tekstitysraitaa), avataan kanava ilman tekstitystä: katselu ei saa kaatua tekstitykseen.
/// Vastauksen `subtitles` kertoo soittimelle, onko valinta tarjolla ja onko tekstitys päällä.
async fn open_antenna(state: &AppState, v: &Viewer, channel_id: &str, max_bitrate: i64, profile: &Value, want: bool) -> AppResult<Json<Value>> {
    let variant = find_subtitled(state, v, channel_id).await;
    let mut failed = false;
    if let (true, Some((sub_id, number))) = (want, variant.as_ref()) {
        match open_tuner(state, v, sub_id, channel_id, max_bitrate, profile).await {
            Ok(Json(mut out)) => {
                // Sama kanava katsojalle: ei varakanavan merkintöjä.
                if let Some(o) = out.as_object_mut() {
                    o.remove("fallback");
                }
                out["subtitles"] = json!({ "available": true, "on": true });
                return Ok(Json(out));
            }
            Err(e) => {
                tracing::warn!(tapahtuma = "tekstityskanava-ei-auennut", kanava = %number, virhe = %e, "suora TV: tekstitetty kanava ei auennut, avataan ilman tekstitystä");
                failed = true;
            }
        }
    }
    let Json(mut out) = open_tuner(state, v, channel_id, channel_id, max_bitrate, profile).await?;
    if variant.is_some() {
        out["subtitles"] = json!({ "available": true, "on": false, "failed": failed });
    }
    Ok(Json(out))
}

/// Tekstitetty rinnakkaiskanava (tunniste) ja ensisijaisen kanavan numero.
async fn find_subtitled(state: &AppState, v: &Viewer, channel_id: &str) -> Option<(String, String)> {
    if state.cfg.livetv.tekstitys.is_empty() {
        return None;
    }
    match call(state, v, Method::GET, "/LiveTv/Channels", &all_channels_query(&v.jf.user_id), None).await {
        Ok(r) => subtitled_channel(&state.cfg.livetv, r["Items"].as_array().map(Vec::as_slice).unwrap_or(&[]), channel_id),
        Err(e) => {
            tracing::warn!(virhe = %e, "suora TV: kanavalistaa ei saatu tekstityskanavan hakuun");
            None
        }
    }
}

/// Varakanava katsojan nimissä (Jellyfinin kaikista kanavista, myös piilotetuista).
async fn find_backup(state: &AppState, v: &Viewer, channel_id: &str) -> Option<(String, String)> {
    if state.cfg.livetv.fallback.is_empty() {
        return None;
    }
    match call(state, v, Method::GET, "/LiveTv/Channels", &all_channels_query(&v.jf.user_id), None).await {
        Ok(r) => backup_channel(&state.cfg.livetv, r["Items"].as_array().map(Vec::as_slice).unwrap_or(&[]), channel_id),
        Err(e) => {
            tracing::warn!(virhe = %e, "suora TV: kanavalistaa ei saatu varakanavan hakuun");
            None
        }
    }
}

/// Antennilähetys. Kioskitelevisiolle (beta.52) varataan ensin paikka: kioskit saavat yhteensä enintään
/// `DEPLEX_KIOSKI_VIRITTIMET` lähetystä, jotta perheen katselu ja tallennukset eivät jää ilman viritintä.
async fn open_tuner(
    state: &AppState,
    v: &Viewer,
    open_id: &str,
    shown_id: &str,
    max_bitrate: i64,
    profile: &Value,
) -> AppResult<Json<Value>> {
    if !v.auth.kioski.on() {
        return open_jellyfin(state, v, open_id, shown_id, max_bitrate, profile).await;
    }
    let s = v.auth.session.id;
    match state.kioski.varaa(s, state.cfg.kioski_virittimet) {
        Err(()) => {
            tracing::info!(tapahtuma = "kioski-virittimet-taynna", istunto = %s, enintaan = state.cfg.kioski_virittimet, "kioski: antennikanavan paikat käytössä");
            return Err(AppError::TooMany("kioskitelevisioiden antennikanavat ovat käytössä, kokeile hetken päästä tai valitse Ylen kanava"));
        }
        // 0.42.3: soittimen edellinen lähetys on jo suljettu (`play`, virittimet.rs); tässä vain paikan varaus.
        Ok(_) => {}
    }
    match open_jellyfin(state, v, open_id, shown_id, max_bitrate, profile).await {
        Ok(out) => {
            state.kioski.aseta(s, out["liveStreamId"].as_str().map(String::from));
            Ok(out)
        }
        Err(e) => {
            state.kioski.vapauta(s);
            Err(e)
        }
    }
}

/// Jellyfin avaa lähetyksen (`open_id`) ja tekee muunnoksen (jellyfin-webin tapa:
/// kyselyparametrit). Käyttöliittymä näyttää kanavan `shown_id`: varakanavaa
/// avattaessa se on ensisijainen kanava, jonka katsoja valitsi.
async fn open_jellyfin(
    state: &AppState,
    v: &Viewer,
    open_id: &str,
    shown_id: &str,
    max_bitrate: i64,
    profile: &Value,
) -> AppResult<Json<Value>> {
    let q = vec![
        uid(v),
        ("StartTimeTicks", "0".into()),
        ("IsPlayback", "true".into()),
        ("AutoOpenLiveStream", "true".into()),
        ("MaxStreamingBitrate", max_bitrate.to_string()),
    ];
    let body = json!({ "DeviceProfile": profile });
    let info = call(state, v, Method::POST, &format!("/Items/{open_id}/PlaybackInfo"), &q, Some(&body)).await?;
    if let Some(code) = info.get("ErrorCode").and_then(Value::as_str) {
        return Err(AppError::BadRequest(format!("suora toisto ei onnistu: {code}")));
    }
    let src = info["MediaSources"]
        .as_array()
        .and_then(|a| a.first())
        .ok_or_else(|| AppError::BadRequest("kanavalla ei ole lähdettä".into()))?;
    let live_stream_id = src["LiveStreamId"].as_str().map(String::from);
    let Some(t) = src["TranscodingUrl"].as_str() else {
        if let Some(ls) = &live_stream_id {
            close_live_stream(state, v, ls).await;
        }
        return Err(AppError::BadRequest("Jellyfin ei tarjonnut muunnosta tälle kanavalle".into()));
    };
    let rest = crate::playback::rest_after_item(t, open_id)
        .ok_or_else(|| AppError::Upstream(format!("odottamaton muunnososoite {}", strip_secrets(t))))?;
    let url = sign_stream_with(state, v, open_id, &rest, StreamExtra::default());
    let mut out = json!({
        "kind": "hls",
        "mode": "jellyfin",
        "url": url,
        "channelId": shown_id,
        "playSessionId": info["PlaySessionId"],
        "mediaSourceId": src["Id"],
        "liveStreamId": live_stream_id,
    });
    if normalize_id(open_id) != normalize_id(shown_id) {
        out["fallback"] = json!(true);
        out["sourceChannelId"] = json!(open_id);
    }
    Ok(Json(out))
}

async fn close_live_stream(state: &AppState, v: &Viewer, live_stream_id: &str) {
    let q = [("liveStreamId", live_stream_id.to_string())];
    if let Err(e) = call(state, v, Method::POST, "/LiveStreams/Close", &q, None).await {
        tracing::debug!(virhe = %e, "suoran lähetyksen sulku epäonnistui");
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct StopBody {
    live_stream_id: Option<String>,
    play_session_id: Option<String>,
}

/// Katselu loppui: Jellyfinin avaama lähetys suljetaan heti, jotta viritin vapautuu.
pub async fn stop(State(state): State<AppState>, v: Viewer, Json(b): Json<StopBody>) -> AppResult<StatusCode> {
    require_live(&v, &state)?;
    if v.auth.kioski.on() {
        state.kioski.vapauta(v.auth.session.id);
    }
    if let Some(ps) = b.play_session_id.as_deref().filter(|s| s.len() <= 64 && s.bytes().all(|c| c.is_ascii_alphanumeric())) {
        let q = [("deviceId", v.jf.device_id.clone()), ("playSessionId", ps.to_string())];
        let _ = call(&state, &v, Method::DELETE, "/Videos/ActiveEncodings", &q, None).await;
    }
    if let Some(ls) = b.live_stream_id.as_deref().filter(|s| s.len() <= 200 && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')) {
        state.virittimet.poista(v.auth.session.id, ls);
        close_live_stream(&state, &v, ls).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    #[test]
    fn tallenteen_polku_tarkistetaan() {
        use super::polku_tallennuskansiossa as ok;
        assert!(ok(Some("/tallenteet/Series/A/Season 1/A S01E01.ts"), Some("/tallenteet")));
        assert!(ok(Some("/tallenteet/Movies/B/B.ts"), Some("/tallenteet/")));
        assert!(!ok(Some("/media/elokuvat/B/B.mkv"), Some("/tallenteet")), "kirjaston elokuvaa ei poisteta");
        assert!(!ok(Some("/tallenteet-vanha/B.ts"), Some("/tallenteet")), "pelkkä alkuosa ei riitä");
        assert!(!ok(Some("/tallenteet/../media/elokuvat/B.mkv"), Some("/tallenteet")));
        assert!(!ok(Some("/tallenteet"), Some("/tallenteet")));
        assert!(ok(None, Some("/tallenteet")) && ok(Some("/x/y.ts"), None));
    }

    use super::*;

    #[test]
    fn oppaan_luokat() {
        assert_eq!(guide_kind("movie"), Some("isMovie"));
        assert_eq!(guide_kind("urheilu"), Some("isSports"));
        assert_eq!(guide_kind("news"), None);
    }

    #[test]
    fn ohjelman_muoto() {
        let p = json!({
            "Id": "aa", "ChannelId": "cc", "Name": "MOT", "StartDate": "2026-10-19T17:00:00.0000000Z",
            "EndDate": "2026-10-19T17:29:00.0000000Z", "Overview": "x", "IsSeries": true, "IndexNumber": 3,
            "ParentIndexNumber": 2, "TimerId": "tt"
        });
        let m = map_program(&p);
        assert_eq!(m["name"], "MOT");
        assert_eq!(m["episodeNumber"], 3);
        assert_eq!(m["seasonNumber"], 2);
        assert_eq!(m["isSeries"], true);
        assert_eq!(m["isMovie"], false);
        assert_eq!(m["timerId"], "tt");
    }

    #[test]
    fn kanavat_numerojarjestykseen() {
        let mut list = [
            json!({"Name": "Teema", "ChannelNumber": "5"}),
            json!({"Name": "TV1", "ChannelNumber": "1"}),
            json!({"Name": "Nimeton"}),
            json!({"Name": "TV2", "ChannelNumber": "2"}),
        ];
        list.sort_by(|a, b| channel_number(a).total_cmp(&channel_number(b)));
        let names: Vec<&str> = list.iter().map(|c| c["Name"].as_str().unwrap()).collect();
        assert_eq!(names, ["TV1", "TV2", "Teema", "Nimeton"]);
    }

    #[test]
    fn lapiviennin_lahteet() {
        let hosts = vec!["yletv.akamaized.net".to_string()];
        let ok = |s: &str, dev: bool| passthrough_allowed(&hosts, dev, &url::Url::parse(s).unwrap());
        assert!(ok("https://yletv.akamaized.net/hls/live/622365/yletv1fin/playlist.m3u8", false));
        assert!(ok("https://YLETV.akamaized.net/x.m3u8", false));
        assert!(!ok("http://yletv.akamaized.net/x.m3u8", false));
        assert!(ok("http://yletv.akamaized.net/x.m3u8", true));
        assert!(!ok("https://muu.example/x.m3u8", false));
        assert!(!ok("https://user:pw@yletv.akamaized.net/x.m3u8", false));
        assert!(!ok("https://yletv.akamaized.net.evil.example/x.m3u8", false));
        assert!(!ok("file:///etc/passwd", true));
    }

    #[test]
    fn tekstityskanava_numeron_mukaan() {
        let cfg = LiveTvConfig { tekstitys: vec![("3".into(), "913".into())], ..Default::default() };
        let all = [
            json!({"Id": "cccc", "Name": "MTV3", "ChannelNumber": "3"}),
            json!({"Id": "eeee", "Name": "TV5", "ChannelNumber": "7"}),
            json!({"Id": "ffff", "Name": "MTV3 (tekstitys)", "ChannelNumber": "913"}),
        ];
        assert_eq!(subtitled_channel(&cfg, &all, "CCCC"), Some(("ffff".into(), "3".into())));
        assert_eq!(subtitled_channel(&cfg, &all, "eeee"), None);
        assert_eq!(subtitled_channel(&cfg, &all, "ffff"), None);
        // Rinnakkaiskanava puuttuu Jellyfinistä: ei tarjota.
        assert_eq!(subtitled_channel(&cfg, &all[..2], "cccc"), None);
    }

    #[test]
    fn varakanava_numeron_mukaan() {
        let cfg = LiveTvConfig { fallback: vec![("1".into(), "901".into()), ("2".into(), "902".into())], ..Default::default() };
        let all = [
            json!({"Id": "aaaa", "Name": "Yle TV1", "ChannelNumber": "1"}),
            json!({"Id": "bbbb", "Name": "Yle TV2", "Number": "2"}),
            json!({"Id": "cccc", "Name": "MTV3", "ChannelNumber": "3"}),
            json!({"Id": "dddd", "Name": "Yle TV1 HD (vara)", "ChannelNumber": "901"}),
        ];
        assert_eq!(backup_channel(&cfg, &all, "aaaa"), Some(("dddd".into(), "1".into())));
        assert_eq!(backup_channel(&cfg, &all, "AAAA"), Some(("dddd".into(), "1".into())));
        // TV2:n varakanava puuttuu Jellyfinistä, MTV3:lle ei ole varaa, tuntematon kanava.
        assert_eq!(backup_channel(&cfg, &all, "bbbb"), None);
        assert_eq!(backup_channel(&cfg, &all, "cccc"), None);
        assert_eq!(backup_channel(&cfg, &all, "eeee"), None);
        assert!(cfg.is_fallback_channel(number_of(&all[3]).unwrap()));
        assert!(!cfg.is_fallback_channel(number_of(&all[0]).unwrap()));
        let none = LiveTvConfig::default();
        assert_eq!(backup_channel(&none, &all, "aaaa"), None);
    }

    #[test]
    fn chromecastin_palamuoto() {
        // Yle (todellinen rakenne): MPEG-TS-video, erilliset AAC-ääniraidat.
        let yle = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"aud\",LANGUAGE=\"swe\",DEFAULT=NO,URI=\"yletv_audio_swe.m3u8\"\n\
                   #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"aud\",LANGUAGE=\"fin\",DEFAULT=YES,URI=\"yletv_audio_fin.m3u8\"\n\
                   #EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID=\"subs\",URI=\"yletv_sub.m3u8\"\n\
                   #EXT-X-STREAM-INF:BANDWIDTH=1000000,AUDIO=\"aud\"\nyletv_video720p50.m3u8\n";
        assert_eq!(master_refs(yle), (Some("yletv_video720p50.m3u8".into()), Some("yletv_audio_fin.m3u8".into())));
        let ts = "#EXTM3U\n#EXT-X-TARGETDURATION:6\n#EXTINF:6,\nyletv_video720p50/Seg_1/yletv_video720p50_1.ts\n";
        let aac = "#EXTM3U\n#EXTINF:6,\nyletv_audio_fin/Seg_1/yletv_audio_fin_1.aac?x=1\n";
        assert_eq!(hls_formats(ts, Some(aac)), ("aac", "mpeg2_ts"));
        // Al Jazeera, DW: ääni samoissa TS-paloissa.
        assert_eq!(hls_formats(ts, None), ("ts", "mpeg2_ts"));
        // MTV Uutiset Live: CMAF (fMP4, init-pala).
        let fmp4 = "#EXTM3U\n#EXT-X-MAP:URI=\"V0_init.mp4\"\n#EXTINF:2,\nV0_1.m4s\n";
        assert_eq!(hls_formats(fmp4, Some(fmp4)), ("fmp4", "fmp4"));
        // BBC News: osoite on suoraan videon soittolista.
        assert_eq!(master_refs("#EXTM3U\n#EXTINF:3.84,\n467052376.ts\n"), (None, None));
        // Ääniraita ilman URI:a (ääni videon paloissa) ei ole erillinen raita.
        assert_eq!(
            master_refs("#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"x\"\n#EXT-X-STREAM-INF:BANDWIDTH=1\nv.m3u8\n"),
            (Some("v.m3u8".into()), None)
        );
        assert_eq!(first_segment_ext("#EXTM3U\n\n#EXTINF:1,\nhttps://x.example/a/b.TS?t=1\n").as_deref(), Some("ts"));
        assert_eq!(first_segment_ext("#EXTM3U\n"), None);
    }

    #[test]
    fn jellyfinin_paivamaara() {
        assert!(parse_date(&json!("2026-10-19T17:00:00.0000000Z")).is_some());
        assert!(parse_date(&json!("ei")).is_none());
    }
}
