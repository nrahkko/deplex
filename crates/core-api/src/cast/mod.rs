//! Cast televisioon (pyyntö 19.10.2026: "palvelin ohjaa telkkaria").
//!
//! Ydin puhuu television sisäänrakennetulle Chromecastille Cast v2 -protokollaa:
//! käynnistää Googlen oletusvastaanottimen (Default Media Receiver), antaa sille
//! allekirjoitetun osoitteen ja ohjaa toistoa. Selain ei puhu televisiolle lainkaan,
//! joten "Toista telkkarissa" toimii kaikilla laitteilla (iPhone, Safari, Firefox),
//! eikä sivulle tarvita Googlen koodia.
//!
//! Jokaisella cast-istunnolla on oma Jellyfin-tunniste profiilin nimissä. Televisio
//! hakee lähetyksen osoitteella, jonka allekirjoitus sidotaan cast-istuntoon, ei
//! selaimen istuntoon: profiilin vaihto tai puhelimen lukitus ei katkaise elokuvaa.
//! Istunto päättyy, kun toisto loppuu, se pysäytetään tai televisio vaihtaa toiseen
//! sovellukseen. Katselukohta tallentuu Jellyfiniin kuten selaimessakin.

pub mod link;
pub mod proto;

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicI64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::HeaderMap,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::{
    auth::session::{Viewer, ensure_jf_user, jf_username},
    config::{CastAccess, CastDevice},
    error::{AppError, AppResult},
    jellyfin::UserCtx,
    media::{check_id, str_of},
    playback::{StreamClaims, normalize_id, rest_after_item, sign_claims, stream_ttl_secs},
    state::AppState,
};
use link::{Broadcast, Link, PLATFORM_ID};
use proto::{NS_CONNECTION, NS_MEDIA, NS_RECEIVER};

/// Googlen oletusvastaanotin: ei vaadi rekisteröintiä, toistaa HLS:n ja MP4:n.
pub const DEFAULT_MEDIA_RECEIVER: &str = "CC1AD845";
const TICKS: f64 = 10_000_000.0;
/// Yhteys suljetaan, kun televisiossa ei ole omaa toistoa näin pitkään.
const IDLE_DISCONNECT: Duration = Duration::from_secs(120);
/// Vastaanottimen käynnistyksen odotus. Philips (20.10.2026): noin 5 s tyhjästä tilasta,
/// toisen sovelluksen ollessa auki pidempään.
const LAUNCH_WAIT: Duration = Duration::from_secs(30);
/// Odotus, kun televisio kysyy lupaa ruudulla (USER_PENDING_AUTHORIZATION).
const LAUNCH_AUTH_WAIT: Duration = Duration::from_secs(60);
/// Television osoitteiden voimassaolo. Pääsy päättyy joka tapauksessa cast-istunnon
/// mukana; pidempi aika riittää suoralle lähetykselle, joka jää pyörimään koko päiväksi.
const CAST_URL_TTL_SECS: i64 = 24 * 3600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Vod,
    Live,
}

/// Cast-istunto: kenen nimissä ja mitä televisio toistaa.
pub struct CastSession {
    pub id: Uuid,
    pub device_id: String,
    pub account_id: Uuid,
    pub profile_id: Uuid,
    pub profile_name: String,
    /// Jellyfin-kohde (elokuva, jakso tai kanava), väliviivaton.
    pub item_id: String,
    pub kind: Kind,
    pub title: String,
    pub subtitle: Option<String>,
    /// Cast-istunnon oma Jellyfin-tunniste.
    pub jf: UserCtx,
    pub play_session_id: Option<String>,
    pub media_source_id: Option<String>,
    pub live_stream_id: Option<String>,
    pub play_method: &'static str,
    pub started: OffsetDateTime,
    /// beta.69: lähettäjän kirjautumisistunto. Television hakema striimi on allekirjoitettu sillä, joten
    /// Live-tilanne laskee raportit ja striimin liikenteen samaksi toistoksi.
    lahettajan_istunto: Uuid,
    reported_start: AtomicBool,
    ended: AtomicBool,
    /// Lataus onnistui: vasta tämän jälkeen television tilaviestit voivat päättää istunnon.
    loaded: AtomicBool,
    /// Vastaanottimen mediaSessionId (0 = ei vielä tiedossa).
    media_session: AtomicI64,
}

#[derive(Clone, Debug, Default)]
struct Receiver {
    app_id: Option<String>,
    app_name: Option<String>,
    status_text: Option<String>,
    session_id: Option<String>,
    transport_id: Option<String>,
    volume: Option<f64>,
    muted: Option<bool>,
}

#[derive(Clone, Debug, Default)]
struct Media {
    media_session_id: Option<i64>,
    player_state: String,
    idle_reason: Option<String>,
    current_time: f64,
    duration: Option<f64>,
    at: Option<Instant>,
}

#[derive(Default)]
struct DeviceState {
    receiver: Receiver,
    receiver_at: Option<Instant>,
    media: Media,
    session: Option<Arc<CastSession>>,
    last_activity: Option<Instant>,
    last_error: Option<String>,
    /// Viimeisin LAUNCH_STATUS (launchRequestId, status), esim. USER_ALLOWED.
    launch: Option<(i64, String)>,
    /// Viimeisin LAUNCH_ERROR (requestId, syy).
    launch_error: Option<(i64, String)>,
}

pub struct Device {
    pub cfg: CastDevice,
    link: tokio::sync::Mutex<Option<Arc<Link>>>,
    state: Mutex<DeviceState>,
    op: tokio::sync::Mutex<()>,
}

pub struct CastManager {
    devices: Vec<Arc<Device>>,
}

impl CastManager {
    pub fn new(cfg: &[CastDevice]) -> Self {
        Self {
            devices: cfg
                .iter()
                .map(|c| {
                    Arc::new(Device {
                        cfg: c.clone(),
                        link: tokio::sync::Mutex::new(None),
                        state: Mutex::new(DeviceState::default()),
                        op: tokio::sync::Mutex::new(()),
                    })
                })
                .collect(),
        }
    }

    /// beta.33 (Asetukset → Liitännäiset): kaikki määritetyt televisiot, osoite, käyttöoikeus ja tila.
    /// `tarkista` kysyy tilan televisiolta (kuten `devices?probe=true`).
    pub async fn yhteenveto(&self, state: &AppState, tarkista: bool, account: Uuid) -> Vec<Value> {
        let mut out = Vec::new();
        for d in &self.devices {
            if tarkista {
                let virhe = d.refresh_receiver(state).await.err().map(|e| {
                    tracing::debug!(laite = %d.cfg.id, virhe = %e, "televisio ei vastannut");
                    "Televisio ei vastaa. Onko se päällä?".to_string()
                });
                d.state.lock().expect("lukko").last_error = virhe;
            }
            let access = match &d.cfg.access {
                CastAccess::Kaikki => json!({ "all": true, "admins": true, "groups": [] }),
                CastAccess::Tilit { yllapitaja, ryhmat } => json!({ "all": false, "admins": yllapitaja, "groups": ryhmat }),
            };
            out.push(json!({
                "id": d.cfg.id,
                "name": d.cfg.name,
                "address": format!("{}:{}", d.cfg.host, d.cfg.port),
                "access": access,
                "status": d.status_json(Some(account)),
            }));
        }
        out
    }

    pub fn device(&self, id: &str) -> Option<Arc<Device>> {
        self.devices.iter().find(|d| d.cfg.id == id).cloned()
    }

    /// Voimassa oleva cast-istunto striimien tarkistusta varten.
    pub fn session(&self, id: Uuid) -> Option<Arc<CastSession>> {
        self.devices.iter().find_map(|d| {
            let st = d.state.lock().expect("lukko");
            st.session.as_ref().filter(|s| s.id == id && !s.ended.load(Ordering::SeqCst)).cloned()
        })
    }

    pub fn is_empty(&self) -> bool {
        self.devices.is_empty()
    }

    /// Taustatehtävä: katselukohdan raportointi ja joutilaan yhteyden sulku.
    pub async fn run(state: AppState) {
        if state.cast.is_empty() {
            return;
        }
        loop {
            tokio::time::sleep(Duration::from_secs(10)).await;
            for d in state.cast.devices.clone() {
                d.tick(&state).await;
            }
        }
    }
}

fn media_status_of(p: &Value) -> Option<Media> {
    let st = p.get("status")?.as_array()?.first()?;
    Some(Media {
        media_session_id: st.get("mediaSessionId").and_then(Value::as_i64),
        player_state: st.get("playerState").and_then(Value::as_str).unwrap_or("IDLE").to_string(),
        idle_reason: st.get("idleReason").and_then(Value::as_str).map(String::from),
        current_time: st.get("currentTime").and_then(Value::as_f64).unwrap_or(0.0),
        duration: st.get("media").and_then(|m| m.get("duration")).and_then(Value::as_f64).filter(|d| *d > 0.0),
        at: Some(Instant::now()),
    })
}

fn receiver_of(p: &Value) -> Receiver {
    let status = &p["status"];
    let app = status.get("applications").and_then(Value::as_array).and_then(|a| a.first());
    let s = |v: Option<&Value>, k: &str| v.and_then(|a| a.get(k)).and_then(Value::as_str).map(String::from);
    Receiver {
        app_id: s(app, "appId"),
        app_name: s(app, "displayName"),
        status_text: s(app, "statusText"),
        session_id: s(app, "sessionId"),
        transport_id: s(app, "transportId"),
        volume: status.get("volume").and_then(|v| v.get("level")).and_then(Value::as_f64),
        muted: status.get("volume").and_then(|v| v.get("muted")).and_then(Value::as_bool),
    }
}

impl Device {
    async fn link(self: &Arc<Self>, state: &AppState) -> Result<Arc<Link>> {
        let mut guard = self.link.lock().await;
        if let Some(l) = guard.as_ref().filter(|l| l.is_alive()) {
            return Ok(l.clone());
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let l = Arc::new(Link::connect(&self.cfg.host, self.cfg.port, tx).await.with_context(|| format!("{} ({})", self.cfg.name, self.cfg.host))?);
        tracing::info!(laite = %self.cfg.id, varmenne = l.fingerprint.as_deref().unwrap_or("?"), "yhteys televisioon");
        let me = self.clone();
        let st = state.clone();
        tokio::spawn(async move { me.pump(st, rx).await });
        *guard = Some(l.clone());
        Ok(l)
    }

    /// Laitteen tilaviestit: vastaanottimen ja toiston tila, sovelluksen vaihtuminen.
    async fn pump(self: Arc<Self>, state: AppState, mut rx: mpsc::UnboundedReceiver<Broadcast>) {
        while let Some(b) = rx.recv().await {
            let kind = b.payload.get("type").and_then(Value::as_str).unwrap_or("");
            let mut end: Option<(Arc<CastSession>, &'static str)> = None;
            {
                let mut st = self.state.lock().expect("lukko");
                match (b.namespace.as_str(), kind) {
                    (NS_RECEIVER, "LAUNCH_STATUS") => {
                        let id = b.payload.get("launchRequestId").and_then(Value::as_i64).unwrap_or(0);
                        let status = b.payload.get("status").and_then(Value::as_str).unwrap_or("?").to_string();
                        tracing::info!(laite = %self.cfg.id, tila = %status, "vastaanottimen käynnistyksen tila");
                        st.launch = Some((id, status));
                    }
                    (NS_RECEIVER, "LAUNCH_ERROR") => {
                        let id = b.payload.get("requestId").and_then(Value::as_i64).unwrap_or(0);
                        let reason = b.payload.get("reason").and_then(Value::as_str).unwrap_or("?").to_string();
                        st.launch_error = Some((id, reason));
                    }
                    (NS_RECEIVER, "RECEIVER_STATUS") => {
                        st.receiver = receiver_of(&b.payload);
                        st.receiver_at = Some(Instant::now());
                        // Joku avasi televisiossa toisen sovelluksen: oma toisto on päättynyt.
                        // Latauksen aikana tulee vielä edellisen sovelluksen tila: ei päätetä silloin.
                        let loaded = st.session.as_ref().is_some_and(|s| s.loaded.load(Ordering::SeqCst));
                        if loaded && st.receiver.app_id.as_deref() != Some(DEFAULT_MEDIA_RECEIVER) {
                            if let Some(s) = st.session.take() {
                                end = Some((s, "toinen sovellus"));
                            }
                        }
                    }
                    (NS_MEDIA, "MEDIA_STATUS") => {
                        if let Some(m) = media_status_of(&b.payload) {
                            let finished = m.player_state == "IDLE" && m.idle_reason.is_some();
                            let reason = m.idle_reason.clone();
                            // IDLE-tilasta ei tule kestoa eikä kohtaa: viimeisin säilyy raportointia varten.
                            if !finished {
                                st.media = m;
                            } else {
                                // Vain oman median päättyminen: uuden latauksen aikana edellinen
                                // media ilmoittaa keskeytyksestä omalla tunnisteellaan.
                                let ours = st.session.as_ref().is_some_and(|s| {
                                    s.loaded.load(Ordering::SeqCst)
                                        && m.media_session_id.is_some_and(|id| id == s.media_session.load(Ordering::SeqCst))
                                });
                                st.media.player_state = "IDLE".into();
                                st.media.idle_reason = reason.clone();
                                // Loppuun katsottu: kohdaksi kesto, jotta Jellyfin merkitsee katsotuksi
                                // (viimeisin tila voi olla kymmenen sekuntia ennen loppua).
                                if reason.as_deref() == Some("FINISHED") {
                                    if let Some(d) = st.media.duration {
                                        st.media.current_time = d;
                                    }
                                }
                                if ours {
                                    if let Some(s) = st.session.take() {
                                        end = Some((s, if reason.as_deref() == Some("FINISHED") { "valmis" } else { "pysäytetty" }));
                                    }
                                }
                            }
                        }
                    }
                    (NS_CONNECTION, "CLOSE") => {
                        let loaded = st.session.as_ref().is_some_and(|s| s.loaded.load(Ordering::SeqCst));
                        if loaded && st.receiver.transport_id.as_deref() == Some(b.source_id.as_str()) {
                            if let Some(s) = st.session.take() {
                                end = Some((s, "vastaanotin sulkeutui"));
                            }
                        }
                    }
                    _ => {}
                }
            }
            if let Some((s, why)) = end {
                let position = self.state.lock().expect("lukko").media.current_time;
                tokio::spawn(finish_session(state.clone(), s, position, why));
            }
        }
    }

    /// Kymmenen sekunnin välein: tila televisiolta, katselukohta Jellyfiniin.
    async fn tick(self: &Arc<Self>, state: &AppState) {
        let (session, transport, idle_since) = {
            let st = self.state.lock().expect("lukko");
            (st.session.clone(), st.receiver.transport_id.clone(), st.last_activity)
        };
        let link = self.link.lock().await.clone().filter(|l| l.is_alive());
        let Some(link) = link else { return };
        match (session, transport) {
            (Some(s), Some(t)) => {
                if let Ok(p) = link.request(&t, NS_MEDIA, json!({ "type": "GET_STATUS" }), Duration::from_secs(5)).await {
                    if let Some(m) = media_status_of(&p) {
                        self.state.lock().expect("lukko").media = m;
                    }
                }
                report_progress(state, &s, &self.snapshot_media()).await;
                self.state.lock().expect("lukko").last_activity = Some(Instant::now());
            }
            _ => {
                if idle_since.is_none_or(|t| t.elapsed() > IDLE_DISCONNECT) {
                    *self.link.lock().await = None;
                    tracing::debug!(laite = %self.cfg.id, "joutilas yhteys televisioon suljettu");
                }
            }
        }
    }

    fn snapshot_media(&self) -> Media {
        self.state.lock().expect("lukko").media.clone()
    }

    async fn refresh_receiver(self: &Arc<Self>, state: &AppState) -> Result<Receiver> {
        let link = self.link(state).await?;
        let p = link.request(PLATFORM_ID, NS_RECEIVER, json!({ "type": "GET_STATUS" }), Duration::from_secs(5)).await?;
        let r = receiver_of(&p);
        let mut st = self.state.lock().expect("lukko");
        st.receiver = r.clone();
        st.receiver_at = Some(Instant::now());
        st.last_activity = Some(Instant::now());
        Ok(r)
    }

    /// Käynnistää oletusvastaanottimen, jos se ei jo ole auki. Palauttaa (sessionId, transportId).
    ///
    /// Televisio vastaa käynnistykseen heti LAUNCH_STATUS-viestillä (USER_ALLOWED) ja kertoo
    /// sovelluksen vasta sen käynnistyttyä, yleislähetyksenä (Philips 20.10.2026: noin 5 s).
    /// Vastausta ei siksi odoteta pyyntötunnisteella, vaan tilaa seurataan, kunnes vastaanotin
    /// on auki. Jos televisio kysyy lupaa ruudulla, odotetaan pidempään.
    async fn ensure_receiver_app(self: &Arc<Self>, state: &AppState, link: &Link) -> Result<(String, String)> {
        let current = self.refresh_receiver(state).await?;
        if current.app_id.as_deref() == Some(DEFAULT_MEDIA_RECEIVER) {
            if let (Some(s), Some(t)) = (current.session_id, current.transport_id) {
                return Ok((s, t));
            }
        }
        {
            let mut st = self.state.lock().expect("lukko");
            st.launch = None;
            st.launch_error = None;
        }
        let rid = link
            .send_request(PLATFORM_ID, NS_RECEIVER, json!({ "type": "LAUNCH", "appId": DEFAULT_MEDIA_RECEIVER }))
            .await
            .context("vastaanottimen käynnistys")?;
        let started = Instant::now();
        let mut deadline = started + LAUNCH_WAIT;
        let mut asked = false;
        let mut polled = Instant::now();
        loop {
            tokio::time::sleep(Duration::from_millis(200)).await;
            {
                let st = self.state.lock().expect("lukko");
                if st.receiver.app_id.as_deref() == Some(DEFAULT_MEDIA_RECEIVER) {
                    if let (Some(s), Some(t)) = (st.receiver.session_id.clone(), st.receiver.transport_id.clone()) {
                        tracing::info!(laite = %self.cfg.id, kesto_ms = started.elapsed().as_millis() as u64, "vastaanotin käynnistyi");
                        return Ok((s, t));
                    }
                }
                if let Some((id, reason)) = st.launch_error.as_ref().filter(|(id, _)| *id == rid) {
                    bail!("televisio ei käynnistänyt vastaanotinta ({id}: {reason})");
                }
                if let Some((_, status)) = st.launch.as_ref().filter(|(id, _)| *id == rid) {
                    match status.as_str() {
                        "USER_PENDING_AUTHORIZATION" if !asked => {
                            asked = true;
                            deadline = Instant::now() + LAUNCH_AUTH_WAIT;
                            tracing::info!(laite = %self.cfg.id, "televisio kysyy lupaa ruudulla");
                        }
                        s if s.contains("DENIED") || s.contains("NOT_ALLOWED") => bail!("televisio ei sallinut toistoa ({s})"),
                        _ => {}
                    }
                }
            }
            if Instant::now() > deadline {
                bail!("vastaanotin ei käynnistynyt ajoissa");
            }
            if polled.elapsed() > Duration::from_secs(3) {
                polled = Instant::now();
                let _ = self.refresh_receiver(state).await;
            }
        }
    }

    pub fn status_json(&self, viewer_account: Option<Uuid>) -> Value {
        let st = self.state.lock().expect("lukko");
        let fresh = st.receiver_at.is_some_and(|t| t.elapsed() < Duration::from_secs(60));
        let ours = st.receiver.app_id.as_deref() == Some(DEFAULT_MEDIA_RECEIVER);
        let position = match (&st.media.at, st.media.player_state.as_str()) {
            (Some(at), "PLAYING") => st.media.current_time + at.elapsed().as_secs_f64(),
            _ => st.media.current_time,
        };
        let session = st.session.as_ref().map(|s| {
            json!({
                "id": s.id,
                "mine": viewer_account == Some(s.account_id),
                "profileName": s.profile_name,
                "itemId": s.item_id,
                "kind": if s.kind == Kind::Live { "live" } else { "vod" },
                "title": s.title,
                "subtitle": s.subtitle,
                "playerState": st.media.player_state,
                "position": position,
                "duration": st.media.duration,
                "startedAt": s.started.format(&Rfc3339).ok(),
            })
        });
        json!({
            "id": self.cfg.id,
            "name": self.cfg.name,
            "reachable": fresh,
            "app": st.receiver.app_id.as_ref().map(|id| json!({
                "id": id,
                "name": st.receiver.app_name,
                "status": st.receiver.status_text,
                "ours": ours,
            })),
            "volume": st.receiver.volume,
            "muted": st.receiver.muted,
            "session": session,
            "error": st.last_error,
        })
    }
}

// ------------------------------------------------------------ Jellyfin-raportointi

async fn report(state: &AppState, s: &CastSession, path: &str, position: f64, paused: bool) {
    let body = json!({
        "ItemId": s.item_id,
        "MediaSourceId": s.media_source_id,
        "PlaySessionId": s.play_session_id,
        "PositionTicks": (position.max(0.0) * TICKS) as i64,
        "IsPaused": paused,
        "CanSeek": s.kind == Kind::Vod,
        "PlayMethod": s.play_method,
        "LiveStreamId": s.live_stream_id,
    });
    if let Err(e) = state.jf.user(&s.jf, Method::POST, path, &[], Some(&body)).await {
        tracing::debug!(virhe = %e, polku = path, "cast: raportti Jellyfiniin epäonnistui");
    }
    // beta.69: Live-tilanne samalla avaimella kuin televisioon menevä striimi (lähettäjän istunto, kohde).
    // Suora TV näkyy striimin liikenteestä: avattu lähetys voi olla eri kanava kuin pyydetty.
    if s.kind == Kind::Vod
        && let Some(tapahtuma) = crate::tilastot::Tapahtuma::parse(path)
    {
        state.live.raportti(s.lahettajan_istunto, &s.item_id, tapahtuma, paused, None);
    }
    // beta.22: katseluloki (tilastot): laite = cast-televisio, kotona.
    crate::tilastot::kirjaa_cast(
        state,
        s.id,
        s.account_id,
        s.profile_id,
        &s.profile_name,
        &s.device_id,
        &s.item_id,
        path,
        position,
        paused,
        &s.jf,
    );
}

async fn report_progress(state: &AppState, s: &CastSession, m: &Media) {
    if s.kind != Kind::Vod || s.ended.load(Ordering::SeqCst) {
        return;
    }
    if !matches!(m.player_state.as_str(), "PLAYING" | "PAUSED" | "BUFFERING") {
        return;
    }
    if !s.reported_start.swap(true, Ordering::SeqCst) {
        report(state, s, "/Sessions/Playing", m.current_time, false).await;
    }
    report(state, s, "/Sessions/Playing/Progress", m.current_time, m.player_state == "PAUSED").await;
}

/// Päättää istunnon: katselukohta Jellyfiniin, suora lähetys kiinni, tunniste pois.
async fn finish_session(state: AppState, s: Arc<CastSession>, position: f64, why: &'static str) {
    if s.ended.swap(true, Ordering::SeqCst) {
        return;
    }
    tracing::info!(laite = %s.device_id, syy = why, kohta_s = position as i64, "cast-istunto päättyi");
    if s.kind == Kind::Vod && s.reported_start.load(Ordering::SeqCst) {
        report(&state, &s, "/Sessions/Playing/Stopped", position, false).await;
    }
    if let Some(ps) = &s.play_session_id {
        let q = [("deviceId", s.jf.device_id.clone()), ("playSessionId", ps.clone())];
        let _ = state.jf.user(&s.jf, Method::DELETE, "/Videos/ActiveEncodings", &q, None).await;
    }
    if let Some(ls) = &s.live_stream_id {
        let _ = state.jf.user(&s.jf, Method::POST, "/LiveStreams/Close", &[("liveStreamId", ls.clone())], None).await;
    }
    state.jf.logout(&s.jf.token, &s.jf.device_id).await;
}

// ------------------------------------------------------------ toiston valinta

/// Chromecastin oletusvastaanotin: MP4 (H.264/HEVC, AAC/MP3) suoraan, muu HLS-muunnoksena.
/// Dolby-ääntä ei tarjota suoraan: kaikki vastaanottimet eivät pura sitä, ja
/// virheestä seuraisi äänetön elokuva. Ääni muunnetaan silloin AAC:ksi.
pub fn cast_profile(max_bitrate: i64) -> Value {
    json!({
        "Name": "Deplex chromecast",
        "MaxStreamingBitrate": max_bitrate,
        "MaxStaticBitrate": 100_000_000,
        "DirectPlayProfiles": [
            { "Container": "mp4,m4v", "Type": "Video", "VideoCodec": "h264,hevc", "AudioCodec": "aac,mp3" },
            { "Container": "webm", "Type": "Video", "VideoCodec": "vp8,vp9", "AudioCodec": "vorbis,opus" },
            { "Container": "mp3", "Type": "Audio", "AudioCodec": "mp3" },
            { "Container": "aac,m4a", "Type": "Audio", "AudioCodec": "aac" }
        ],
        "TranscodingProfiles": [
            {
                "Container": "ts", "Type": "Video", "VideoCodec": "h264", "AudioCodec": "aac",
                "Protocol": "hls", "Context": "Streaming", "MaxAudioChannels": "2",
                "MinSegments": 1, "BreakOnNonKeyFrames": true
            },
            { "Container": "mp3", "Type": "Audio", "AudioCodec": "mp3", "Protocol": "http", "Context": "Streaming", "MaxAudioChannels": "2" }
        ],
        "ContainerProfiles": [],
        "CodecProfiles": [
            {
                "Type": "Video", "Codec": "h264",
                "Conditions": [
                    { "Condition": "EqualsAny", "Property": "VideoProfile", "Value": "high|main|baseline|constrained baseline", "IsRequired": false },
                    { "Condition": "LessThanEqual", "Property": "VideoLevel", "Value": "51", "IsRequired": false },
                    { "Condition": "LessThanEqual", "Property": "VideoBitDepth", "Value": "8", "IsRequired": false }
                ]
            },
            {
                "Type": "Video", "Codec": "hevc",
                "Conditions": [
                    { "Condition": "EqualsAny", "Property": "VideoProfile", "Value": "main|main 10", "IsRequired": false }
                ]
            }
        ],
        "SubtitleProfiles": [
            { "Format": "vtt", "Method": "External" },
            { "Format": "srt", "Method": "External" },
            { "Format": "subrip", "Method": "External" },
            { "Format": "pgssub", "Method": "Encode" },
            { "Format": "pgs", "Method": "Encode" },
            { "Format": "dvdsub", "Method": "Encode" },
            { "Format": "dvbsub", "Method": "Encode" },
            { "Format": "vobsub", "Method": "Encode" },
            { "Format": "ass", "Method": "Encode" },
            { "Format": "ssa", "Method": "Encode" }
        ]
    })
}

struct Resolved {
    url: String,
    content_type: &'static str,
    hls: Option<(&'static str, &'static str)>,
    stream_type: &'static str,
    play_session_id: Option<String>,
    media_source_id: Option<String>,
    live_stream_id: Option<String>,
    play_method: &'static str,
    duration: Option<f64>,
    /// Aloituskohta sekunteina (jatka katselua). Jellyfinin HLS-muunnos kattaa koko
    /// keston, joten vastaanotin hakee kohdan itse kummassakin toistotavassa.
    start: f64,
    text_track: Option<(String, Option<String>, Option<String>)>,
}

fn absolute(state: &AppState, path: &str) -> String {
    format!("{}{}", state.link_origin(), path)
}

fn claims_for(v: &Viewer, item_id: &str, cast_id: Uuid, upstream: Option<String>) -> StreamClaims {
    StreamClaims {
        s: v.auth.session.id,
        p: v.profile.id,
        i: normalize_id(item_id),
        e: OffsetDateTime::now_utc().unix_timestamp() + CAST_URL_TTL_SECS.max(stream_ttl_secs()),
        u: upstream,
        c: Some(cast_id),
        y: false,
        t: None,
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PlayBody {
    item_id: Option<String>,
    channel_id: Option<String>,
    start_ticks: Option<i64>,
    audio_index: Option<i32>,
    subtitle_index: Option<i32>,
    /// Ylläpitäjä: kanavan varakanava (antenni), vaikka nettilähetys vastaisi.
    fallback: bool,
}

async fn resolve_vod(state: &AppState, v: &Viewer, jf: &UserCtx, cast_id: Uuid, b: &PlayBody, item_id: &str) -> AppResult<Resolved> {
    let mut body = json!({
        "UserId": jf.user_id,
        "DeviceProfile": cast_profile(40_000_000),
        "MaxStreamingBitrate": 40_000_000,
        "StartTimeTicks": b.start_ticks.unwrap_or(0).max(0),
        "EnableDirectPlay": true,
        "EnableDirectStream": true,
        "EnableTranscoding": true,
        "AllowVideoStreamCopy": true,
        "AllowAudioStreamCopy": true,
        "AutoOpenLiveStream": false,
    });
    let q = [("userId", jf.user_id.clone())];
    let polku = format!("/Items/{item_id}/PlaybackInfo");
    let mut info = state.jf.user(jf, Method::POST, &polku, &q, Some(&body)).await?;
    if (b.audio_index.is_some() || b.subtitle_index.is_some())
        && let Some(lahde) = info["MediaSources"][0]["Id"].as_str()
    {
        // 0.42.3: Jellyfin ottaa valitun ääniraidan ja tekstityksen huomioon vain, kun lähde on nimetty.
        body["MediaSourceId"] = json!(lahde);
        if let Some(a) = b.audio_index {
            body["AudioStreamIndex"] = json!(a);
            // Muu kuin oletusääniraita: televisio ei osaa vaihtaa raitaa itse.
            body["EnableDirectPlay"] = json!(false);
        }
        if let Some(si) = b.subtitle_index {
            body["SubtitleStreamIndex"] = json!(si);
        }
        info = state.jf.user(jf, Method::POST, &polku, &q, Some(&body)).await?;
    }
    if let Some(code) = info.get("ErrorCode").and_then(Value::as_str) {
        return Err(AppError::BadRequest(format!("toisto ei onnistu: {code}")));
    }
    let src = info["MediaSources"]
        .as_array()
        .and_then(|a| a.first())
        .ok_or_else(|| AppError::BadRequest("kohteella ei ole toistettavaa lähdettä".into()))?;
    let media_source_id = src["Id"].as_str().unwrap_or(item_id).to_string();
    let duration = src["RunTimeTicks"].as_f64().map(|t| t / TICKS);
    // Valittu tekstitys erillisenä WebVTT-raitana.
    let text_track = b.subtitle_index.and_then(|si| {
        let s = src["MediaStreams"].as_array()?.iter().find(|s| s["Index"].as_i64() == Some(si as i64))?;
        if s["DeliveryMethod"] != "External" {
            return None;
        }
        let streams = src["MediaStreams"].as_array()?;
        let rest = crate::playback::subtitle_rest(s, item_id, crate::microdvd::video_fps_milli(streams))?;
        let url = absolute(state, &sign_claims(state, &claims_for(v, item_id, cast_id, None), &rest));
        Some((url, str_of(s, "Language").map(String::from), str_of(s, "DisplayTitle").map(String::from)))
    });
    let (url, content_type, hls, method) = if src["SupportsDirectPlay"] == true {
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        query.append_pair("static", "true").append_pair("mediaSourceId", &media_source_id);
        if let Some(tag) = src["ETag"].as_str() {
            query.append_pair("Tag", tag);
        }
        let rest = format!("videos/{}/stream?{}", normalize_id(item_id), query.finish());
        let ct = if src["Container"].as_str().is_some_and(|c| c.contains("webm")) { "video/webm" } else { "video/mp4" };
        (sign_claims(state, &claims_for(v, item_id, cast_id, None), &rest), ct, None, "DirectPlay")
    } else if let Some(t) = src["TranscodingUrl"].as_str() {
        let rest = rest_after_item(t, item_id).ok_or_else(|| AppError::Upstream("odottamaton muunnososoite".into()))?;
        (
            sign_claims(state, &claims_for(v, item_id, cast_id, None), &rest),
            "application/x-mpegurl",
            Some(("ts", "mpeg2_ts")),
            "Transcode",
        )
    } else {
        return Err(AppError::BadRequest("televisiolle ei löytynyt toistotapaa".into()));
    };
    Ok(Resolved {
        url: absolute(state, &url),
        content_type,
        hls,
        stream_type: "BUFFERED",
        play_session_id: info["PlaySessionId"].as_str().map(String::from),
        media_source_id: Some(media_source_id),
        live_stream_id: None,
        play_method: method,
        duration,
        start: b.start_ticks.unwrap_or(0).max(0) as f64 / TICKS,
        text_track,
    })
}

/// Kanava televisioon. Läpivietävä lähde (Ylen nettilähetys) suoraan; jos se ei vastaa
/// (tai ylläpitäjä pakottaa), kanavan varakanava antennista kuten selaimessakin.
async fn resolve_live(state: &AppState, v: &Viewer, jf: &UserCtx, cast_id: Uuid, channel_id: &str, force: bool) -> AppResult<Resolved> {
    // beta.27: oma kanava suoraan läpivientinä (ei varakanavaa).
    if let Some(upstream) = crate::omat::lahde_toistoon(state, v, channel_id).await? {
        return Ok(live_passthrough(state, v, cast_id, channel_id, upstream).await);
    }
    let profile = cast_profile(30_000_000);
    let q = [("userId", jf.user_id.clone())];
    let body = json!({ "UserId": jf.user_id, "DeviceProfile": profile, "AutoOpenLiveStream": false });
    let info = state.jf.user(jf, Method::POST, &format!("/Items/{channel_id}/PlaybackInfo"), &q, Some(&body)).await?;
    let path = info["MediaSources"][0]["Path"].as_str().unwrap_or("");
    let Some(upstream) = crate::livetv::passthrough_source(state, path) else {
        if force {
            return Err(AppError::BadRequest("kanava ei ole nettilähetys, varakanavaa ei käytetä".into()));
        }
        return resolve_jellyfin_live(state, v, jf, cast_id, channel_id).await;
    };
    let problem = if force { Some("pakotettu".to_string()) } else { crate::livetv::upstream_alive(state, &upstream).await.err() };
    if let Some(why) = problem {
        let backup = if state.cfg.livetv.fallback.is_empty() {
            None
        } else {
            match state.jf.user(jf, Method::GET, "/LiveTv/Channels", &crate::livetv::all_channels_query(&jf.user_id), None).await {
                Ok(r) => crate::livetv::backup_channel(&state.cfg.livetv, r["Items"].as_array().map(Vec::as_slice).unwrap_or(&[]), channel_id),
                Err(e) => {
                    tracing::warn!(virhe = %e, "cast: kanavalistaa ei saatu varakanavan hakuun");
                    None
                }
            }
        };
        match backup {
            Some((backup_id, number)) => {
                crate::livetv::log_fallback(&number, &why, force, "telkkari");
                return resolve_jellyfin_live(state, v, jf, cast_id, &backup_id).await;
            }
            None if force => return Err(AppError::BadRequest("kanavalla ei ole varakanavaa".into())),
            None => tracing::warn!(syy = %why, "cast: läpivietävä lähde ei vastannut, eikä kanavalla ole varakanavaa"),
        }
    }
    Ok(live_passthrough(state, v, cast_id, channel_id, upstream).await)
}

/// Läpivietävä kanava televisioon (Ylen nettilähetys, muut kanavat, beta.27 omat kanavat).
async fn live_passthrough(state: &AppState, v: &Viewer, cast_id: Uuid, channel_id: &str, upstream: url::Url) -> Resolved {
    let file = upstream.path_segments().and_then(|mut s| s.next_back()).unwrap_or("playlist.m3u8").to_string();
    let rest = format!("ext/{}/{}", normalize_id(channel_id), file);
    let url = sign_claims(state, &claims_for(v, channel_id, cast_id, Some(upstream.to_string())), &rest);
    Resolved {
        url: absolute(state, &url),
        content_type: "application/x-mpegurl",
        // beta.24: muoto lähteen soittolistoista (Yle: MPEG-TS + erilliset AAC-palat,
        // MTV Uutiset Live: fMP4, Al Jazeera: ääni TS-paloissa).
        hls: Some(crate::livetv::cast_hls_formats(state, &upstream).await),
        stream_type: "LIVE",
        play_session_id: None,
        media_source_id: None,
        live_stream_id: None,
        play_method: "DirectStream",
        duration: None,
        start: 0.0,
        text_track: None,
    }
}

/// Jellyfin avaa kanavan (`open_id`: antennikanava tai varakanava) ja muuntaa sen
/// televisiolle MPEG-TS-HLS:ksi.
async fn resolve_jellyfin_live(state: &AppState, v: &Viewer, jf: &UserCtx, cast_id: Uuid, open_id: &str) -> AppResult<Resolved> {
    let profile = cast_profile(30_000_000);
    let q = vec![
        ("userId", jf.user_id.clone()),
        ("StartTimeTicks", "0".to_string()),
        ("IsPlayback", "true".to_string()),
        ("AutoOpenLiveStream", "true".to_string()),
        ("MaxStreamingBitrate", "30000000".to_string()),
    ];
    let info = state
        .jf
        .user(jf, Method::POST, &format!("/Items/{open_id}/PlaybackInfo"), &q, Some(&json!({ "DeviceProfile": profile })))
        .await?;
    let src = &info["MediaSources"][0];
    let live_stream_id = src["LiveStreamId"].as_str().map(String::from);
    let Some(t) = src["TranscodingUrl"].as_str() else {
        if let Some(ls) = &live_stream_id {
            let _ = state.jf.user(jf, Method::POST, "/LiveStreams/Close", &[("liveStreamId", ls.clone())], None).await;
        }
        return Err(AppError::BadRequest("Jellyfin ei tarjonnut muunnosta tälle kanavalle".into()));
    };
    let rest = rest_after_item(t, open_id).ok_or_else(|| AppError::Upstream("odottamaton muunnososoite".into()))?;
    let url = sign_claims(state, &claims_for(v, open_id, cast_id, None), &rest);
    Ok(Resolved {
        url: absolute(state, &url),
        content_type: "application/x-mpegurl",
        hls: Some(("ts", "mpeg2_ts")),
        stream_type: "LIVE",
        play_session_id: info["PlaySessionId"].as_str().map(String::from),
        media_source_id: src["Id"].as_str().map(String::from),
        live_stream_id,
        play_method: "Transcode",
        duration: None,
        start: 0.0,
        text_track: None,
    })
}

/// Cast-istunnon oma Jellyfin-tunniste profiilin nimissä.
async fn cast_token(state: &AppState, v: &Viewer, device: &CastDevice, cast_id: Uuid) -> AppResult<UserCtx> {
    let (user_id, password) = ensure_jf_user(state, &v.profile).await?;
    let device_id = format!("media-cast-{}-{}", device.id, &cast_id.simple().to_string()[..8]);
    let token = state.jf.authenticate(&jf_username(&v.profile), &password, &device_id).await?;
    Ok(UserCtx { user_id, token, device_id })
}

/// Otsikko televisiolle: elokuvan nimi tai sarja + jakso, kanavalla nykyinen ohjelma.
async fn describe(state: &AppState, v: &Viewer, item_id: &str, live: bool) -> (String, Option<String>, Option<(String, String)>) {
    // beta.27: oma kanava (Jellyfin ei tunne sitä).
    if live && let Some(nimi) = crate::omat::kanavan_nimi(state, item_id).await {
        return (nimi, Some("Suora lähetys".into()), None);
    }
    let item = crate::media::call(state, v, Method::GET, &format!("/Items/{item_id}"), &[crate::media::uid(v)], None)
        .await
        .unwrap_or(Value::Null);
    let name = str_of(&item, "Name").unwrap_or("Media").to_string();
    if live {
        return (name, Some("Suora lähetys".into()), None);
    }
    let image = match (str_of(&item, "Type"), str_of(&item, "SeriesId")) {
        (Some("Episode"), Some(sid)) => Some((sid.to_string(), "Primary".to_string())),
        _ if item.get("BackdropImageTags").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) => {
            Some((item_id.to_string(), "Backdrop".to_string()))
        }
        _ => Some((item_id.to_string(), "Primary".to_string())),
    };
    if str_of(&item, "Type") == Some("Episode") {
        let code = match (item["ParentIndexNumber"].as_i64(), item["IndexNumber"].as_i64()) {
            (Some(s), Some(e)) => format!("K{s} J{e} · "),
            _ => String::new(),
        };
        let series = str_of(&item, "SeriesName").unwrap_or(&name).to_string();
        return (series, Some(format!("{code}{name}")), image);
    }
    let year = item["ProductionYear"].as_i64().map(|y| y.to_string());
    (name, year, image)
}

/// Käyttäjälle näytettävä syy (yksityiskohdat lokissa).
fn friendly_error(detail: &str) -> &'static str {
    if detail.contains("LOAD_FAILED") || detail.contains("LOAD_CANCELLED") {
        "Televisio ei saanut toistoa auki."
    } else if detail.contains("ei sallinut") {
        "Televisio ei sallinut toistoa."
    } else if detail.contains("ei käynnistynyt ajoissa") {
        "Televisio ei avannut toistoa ajoissa. Yritä uudelleen."
    } else if detail.contains("yhteyttä") || detail.contains("aikakatkai") || detail.contains("ei vastannut") || detail.contains("katkesi") {
        "Televisio ei vastaa. Onko se päällä?"
    } else {
        "Toisto ei alkanut televisiossa."
    }
}

// ------------------------------------------------------------ rajapinta

/// Saako katsoja käyttää televisiota. Oikeus on tilikohtainen: kaikki sallitun tilin
/// profiilit saavat sen. Muille laitetta ei ole olemassa (404), eikä se näy listassa:
/// painike puuttuu käyttöliittymästä kokonaan.
fn may_use(v: &Viewer, d: &CastDevice) -> bool {
    access_allows(&d.access, &v.auth)
}

/// Käyttäjäsääntö (`kaikki`, `yllapitaja`, `ryhma:<nimi>`): Chromecastit ja beta.23:sta Media TV.
pub(crate) fn access_allows(access: &CastAccess, auth: &crate::auth::session::Auth) -> bool {
    match access {
        CastAccess::Kaikki => true,
        CastAccess::Tilit { yllapitaja, ryhmat } => (*yllapitaja && auth.is_admin()) || ryhmat.iter().any(|g| auth.in_group(g)),
    }
}

fn device_or_404(state: &AppState, v: &Viewer, id: &str) -> AppResult<Arc<Device>> {
    state.cast.device(id).filter(|d| may_use(v, &d.cfg)).ok_or(AppError::NotFound)
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct DevicesQuery {
    probe: bool,
}

/// Määritetyt televisiot ja niiden tila. `probe=true` kysyy tilan televisiolta.
/// beta.23: lisäksi Media-televisiot, joissa sovellus on auki samassa verkossa (`etatoisto`), ja
/// `tvHint`: tilillä on televisio, joten lista kertoo, että Media pitää avata siinä (C3 = a).
pub async fn devices(State(state): State<AppState>, v: Viewer, headers: HeaderMap, Query(q): Query<DevicesQuery>) -> AppResult<Json<Value>> {
    let mut out = Vec::new();
    for d in state.cast.devices.iter().filter(|d| may_use(&v, &d.cfg)) {
        if q.probe {
            if let Err(e) = d.refresh_receiver(&state).await {
                tracing::debug!(laite = %d.cfg.id, virhe = %e, "televisio ei vastannut");
                d.state.lock().expect("lukko").last_error = Some("Televisio ei vastaa. Onko se päällä?".into());
            } else {
                d.state.lock().expect("lukko").last_error = None;
            }
        }
        out.push(d.status_json(Some(v.auth.account.id)));
    }
    out.extend(crate::etatoisto::list(&state, &v, &headers));
    let tv_hint = crate::etatoisto::ohjain(&v, &headers) && crate::etatoisto::account_has_tv(&state, v.auth.account.id).await;
    Ok(Json(json!({ "devices": out, "tvHint": tv_hint })))
}

pub async fn status(State(state): State<AppState>, v: Viewer, headers: HeaderMap, Path(id): Path<String>) -> AppResult<Json<Value>> {
    if id.starts_with(crate::etatoisto::HANDLE_PREFIX) {
        return crate::etatoisto::status(&state, &v, &headers, &id).await;
    }
    let d = device_or_404(&state, &v, &id)?;
    Ok(Json(d.status_json(Some(v.auth.account.id))))
}

/// Toisto televisiossa: elokuva tai jakso (`itemId`) tai kanava (`channelId`).
pub async fn play(State(state): State<AppState>, v: Viewer, headers: HeaderMap, Path(id): Path<String>, Json(b): Json<PlayBody>) -> AppResult<Json<Value>> {
    // 0.9.0: yksityisen kirjaston sisältöä ei toisteta televisioon (nimi näkyisi laitteen tilassa).
    if v.yksityinen {
        return Err(AppError::Forbidden("yksityistä sisältöä ei voi toistaa televisiossa"));
    }
    if id.starts_with(crate::etatoisto::HANDLE_PREFIX) {
        if b.fallback {
            return Err(AppError::BadRequest("varakanava vain Chromecastiin".into()));
        }
        let req = crate::etatoisto::PlayRequest {
            item_id: b.item_id.as_deref(),
            channel: b.channel_id.is_some(),
            start_ticks: b.start_ticks,
            audio_index: b.audio_index,
            subtitle_index: b.subtitle_index,
        };
        return crate::etatoisto::play(&state, &v, &headers, &id, req).await;
    }
    let d = device_or_404(&state, &v, &id)?;
    let (item_id, live) = match (&b.item_id, &b.channel_id) {
        (Some(i), None) => (i.clone(), false),
        (None, Some(c)) => (c.clone(), true),
        _ => return Err(AppError::BadRequest("anna itemId tai channelId".into())),
    };
    check_id(&item_id)?;
    if live {
        if !state.cfg.livetv.enabled() || !v.profile.live_tv_allowed() {
            return Err(AppError::Forbidden("suora TV ei ole käytössä tällä profiililla"));
        }
    }
    if b.fallback && (!live || !v.auth.is_admin()) {
        return Err(AppError::Forbidden("varakanavan pakotus on vain ylläpitäjälle ja kanaville"));
    }
    let _op = d.op.lock().await;
    let cast_id = Uuid::new_v4();
    let jf = cast_token(&state, &v, &d.cfg, cast_id).await?;
    let resolved = if live {
        resolve_live(&state, &v, &jf, cast_id, &item_id, b.fallback).await
    } else {
        resolve_vod(&state, &v, &jf, cast_id, &b, &item_id).await
    };
    let resolved = match resolved {
        Ok(r) => r,
        Err(e) => {
            state.jf.logout(&jf.token, &jf.device_id).await;
            return Err(e);
        }
    };
    let (title, subtitle, image) = describe(&state, &v, &item_id, live).await;
    let session = Arc::new(CastSession {
        id: cast_id,
        device_id: d.cfg.id.clone(),
        account_id: v.auth.account.id,
        profile_id: v.profile.id,
        profile_name: v.profile.name.clone(),
        item_id: normalize_id(&item_id),
        kind: if live { Kind::Live } else { Kind::Vod },
        title: title.clone(),
        subtitle: subtitle.clone(),
        jf: jf.clone(),
        play_session_id: resolved.play_session_id.clone(),
        media_source_id: resolved.media_source_id.clone(),
        live_stream_id: resolved.live_stream_id.clone(),
        play_method: resolved.play_method,
        started: OffsetDateTime::now_utc(),
        lahettajan_istunto: v.auth.session.id,
        reported_start: AtomicBool::new(false),
        ended: AtomicBool::new(false),
        loaded: AtomicBool::new(false),
        media_session: AtomicI64::new(0),
    });
    // Istunto rekisteröidään ennen latausta: televisio hakee osoitteen heti.
    let (previous, prev_position) = {
        let mut st = d.state.lock().expect("lukko");
        let position = st.media.current_time;
        st.media = Media::default();
        st.last_activity = Some(Instant::now());
        (st.session.replace(session.clone()), position)
    };
    if let Some(prev) = previous {
        tokio::spawn(finish_session(state.clone(), prev, prev_position, "korvattu"));
    }
    let result = load_on_device(&state, &d, &session, &resolved, image, &v).await;
    if let Err(e) = result {
        let detail = format!("{e:#}");
        let mut st = d.state.lock().expect("lukko");
        if st.session.as_ref().is_some_and(|s| s.id == cast_id) {
            st.session = None;
        }
        st.last_error = Some(friendly_error(&detail).into());
        drop(st);
        tokio::spawn(finish_session(state.clone(), session, 0.0, "lataus epäonnistui"));
        tracing::warn!(laite = %d.cfg.id, virhe = %detail, "cast: toisto ei alkanut");
        return Err(AppError::Upstream(format!("televisio: {detail}")));
    }
    d.state.lock().expect("lukko").last_error = None;
    tracing::info!(laite = %d.cfg.id, kohde = %session.item_id, profiili = %v.profile.id, tapa = resolved.play_method, "cast: toisto alkoi");
    crate::db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "cast_play", json!({ "device": d.cfg.id, "item": session.item_id, "live": live })).await;
    Ok(Json(d.status_json(Some(v.auth.account.id))))
}

async fn load_on_device(
    state: &AppState,
    d: &Arc<Device>,
    s: &CastSession,
    r: &Resolved,
    image: Option<(String, String)>,
    v: &Viewer,
) -> Result<()> {
    let link = d.link(state).await?;
    let (app_session, transport) = d.ensure_receiver_app(state, &link).await?;
    link.connect_to(&transport).await?;
    let mut images = Vec::new();
    if let Some((img_id, kind)) = image {
        let claims = claims_for(v, &img_id, s.id, None);
        images.push(json!({ "url": absolute(state, &sign_claims(state, &claims, &format!("kuva/{kind}"))) }));
    }
    let mut media = json!({
        "contentId": r.url,
        "contentUrl": r.url,
        "contentType": r.content_type,
        "streamType": r.stream_type,
        "metadata": {
            "metadataType": if s.kind == Kind::Vod { 1 } else { 0 },
            "title": s.title,
            "subtitle": s.subtitle,
            "images": images,
        },
    });
    if let Some((audio, video)) = r.hls {
        media["hlsSegmentFormat"] = json!(audio);
        media["hlsVideoSegmentFormat"] = json!(video);
    }
    if let Some(dur) = r.duration {
        media["duration"] = json!(dur);
    }
    let mut load = json!({
        "type": "LOAD",
        "sessionId": app_session,
        "media": media,
        "autoplay": true,
        "currentTime": r.start,
    });
    if let Some((url, lang, name)) = &r.text_track {
        load["media"]["tracks"] = json!([{
            "trackId": 1, "type": "TEXT", "subtype": "SUBTITLES", "trackContentId": url,
            "trackContentType": "text/vtt", "language": lang, "name": name,
        }]);
        load["activeTrackIds"] = json!([1]);
    }
    let resp = link.request(&transport, NS_MEDIA, load, Duration::from_secs(25)).await?;
    match resp["type"].as_str() {
        Some("MEDIA_STATUS") => {
            if let Some(m) = media_status_of(&resp) {
                if let Some(id) = m.media_session_id {
                    s.media_session.store(id, Ordering::SeqCst);
                }
                d.state.lock().expect("lukko").media = m;
            }
            s.loaded.store(true, Ordering::SeqCst);
            Ok(())
        }
        Some(t) => Err(anyhow!("{t}: {}", resp.get("reason").or_else(|| resp.get("detailedErrorCode")).unwrap_or(&Value::Null))),
        None => bail!("tuntematon vastaus"),
    }
}

#[derive(Deserialize)]
pub struct ControlBody {
    action: String,
    value: Option<f64>,
}

/// Kaukosäädin: play, pause, seek (sekunteina), stop, volume (0–1), mute (1/0).
pub async fn control(State(state): State<AppState>, v: Viewer, headers: HeaderMap, Path(id): Path<String>, Json(b): Json<ControlBody>) -> AppResult<Json<Value>> {
    if id.starts_with(crate::etatoisto::HANDLE_PREFIX) {
        return crate::etatoisto::control(&state, &v, &headers, &id, &b.action, b.value).await;
    }
    let d = device_or_404(&state, &v, &id)?;
    let link = d.link(&state).await.map_err(|e| AppError::Upstream(format!("televisio: {e}")))?;
    let (transport, media_session, session) = {
        let st = d.state.lock().expect("lukko");
        (st.receiver.transport_id.clone(), st.media.media_session_id, st.session.clone())
    };
    let media_cmd = |kind: &str| -> AppResult<(String, Value)> {
        let t = transport.clone().ok_or(AppError::Conflict("televisiossa ei ole toistoa"))?;
        let m = media_session.ok_or(AppError::Conflict("televisiossa ei ole toistoa"))?;
        Ok((t, json!({ "type": kind, "mediaSessionId": m })))
    };
    let wait = Duration::from_secs(8);
    let res = match b.action.as_str() {
        "play" | "pause" => {
            let (t, p) = media_cmd(if b.action == "play" { "PLAY" } else { "PAUSE" })?;
            link.request(&t, NS_MEDIA, p, wait).await
        }
        "seek" => {
            let pos = b.value.ok_or_else(|| AppError::BadRequest("seek tarvitsee arvon".into()))?.max(0.0);
            let (t, mut p) = media_cmd("SEEK")?;
            p["currentTime"] = json!(pos);
            link.request(&t, NS_MEDIA, p, wait).await
        }
        "stop" => {
            let (app_session, t) = {
                let st = d.state.lock().expect("lukko");
                (st.receiver.session_id.clone(), st.receiver.transport_id.clone())
            };
            // Vastaanotin suljetaan kokonaan: televisio palaa edelliseen näkymään.
            let position = d.snapshot_media().current_time;
            if let Some(s) = d.state.lock().expect("lukko").session.take() {
                tokio::spawn(finish_session(state.clone(), s, position, "pysäytetty"));
            }
            match (app_session, t) {
                (Some(sid), Some(_)) => link.request(PLATFORM_ID, NS_RECEIVER, json!({ "type": "STOP", "sessionId": sid }), wait).await,
                _ => Ok(Value::Null),
            }
        }
        "volume" => {
            let level = b.value.ok_or_else(|| AppError::BadRequest("volume tarvitsee arvon 0–1".into()))?.clamp(0.0, 1.0);
            link.request(PLATFORM_ID, NS_RECEIVER, json!({ "type": "SET_VOLUME", "volume": { "level": level } }), wait).await
        }
        "mute" => {
            let muted = b.value.unwrap_or(1.0) > 0.5;
            link.request(PLATFORM_ID, NS_RECEIVER, json!({ "type": "SET_VOLUME", "volume": { "muted": muted } }), wait).await
        }
        _ => return Err(AppError::BadRequest("tuntematon toiminto".into())),
    };
    match res {
        Ok(p) => {
            if let Some(m) = media_status_of(&p) {
                d.state.lock().expect("lukko").media = m;
            } else if p["type"] == "RECEIVER_STATUS" {
                d.state.lock().expect("lukko").receiver = receiver_of(&p);
            }
        }
        Err(e) => return Err(AppError::Upstream(format!("televisio: {e}"))),
    }
    if let Some(s) = session {
        if b.action == "seek" || b.action == "pause" || b.action == "play" {
            report_progress(&state, &s, &d.snapshot_media()).await;
        }
    }
    Ok(Json(d.status_json(Some(v.auth.account.id))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mediatila() {
        let p = json!({"type":"MEDIA_STATUS","status":[{"mediaSessionId":3,"playerState":"PLAYING","currentTime":12.5,"media":{"duration":5400.0}}]});
        let m = media_status_of(&p).unwrap();
        assert_eq!(m.media_session_id, Some(3));
        assert_eq!(m.player_state, "PLAYING");
        assert_eq!(m.duration, Some(5400.0));
        let idle = json!({"type":"MEDIA_STATUS","status":[{"mediaSessionId":3,"playerState":"IDLE","idleReason":"FINISHED"}]});
        assert_eq!(media_status_of(&idle).unwrap().idle_reason.as_deref(), Some("FINISHED"));
        assert!(media_status_of(&json!({"type":"MEDIA_STATUS","status":[]})).is_none());
    }

    #[test]
    fn vastaanottimen_tila() {
        let p = json!({"type":"RECEIVER_STATUS","status":{"applications":[{"appId":"CC1AD845","displayName":"Default Media Receiver","sessionId":"abc","transportId":"web-5","statusText":"Ready"}],"volume":{"level":0.3,"muted":false}}});
        let r = receiver_of(&p);
        assert_eq!(r.app_id.as_deref(), Some(DEFAULT_MEDIA_RECEIVER));
        assert_eq!(r.transport_id.as_deref(), Some("web-5"));
        assert_eq!(r.volume, Some(0.3));
        let empty = receiver_of(&json!({"type":"RECEIVER_STATUS","status":{"volume":{"level":0.5}}}));
        assert!(empty.app_id.is_none());
    }

    #[test]
    fn virheet_kayttajalle() {
        assert_eq!(friendly_error("Keittiö (1.2.3.4): televisioon ei saatu yhteyttä: Connection refused"), "Televisio ei vastaa. Onko se päällä?");
        assert_eq!(friendly_error("LOAD_FAILED: 104"), "Televisio ei saanut toistoa auki.");
        assert_eq!(friendly_error("jotain muuta"), "Toisto ei alkanut televisiossa.");
    }

    #[test]
    fn profiili_ei_tarjoa_dolbya_suoraan() {
        let p = cast_profile(1).to_string();
        assert!(p.contains("\"aac,mp3\""));
        assert!(!p.contains("ac3"));
        assert!(p.contains("\"hls\""));
    }
}
