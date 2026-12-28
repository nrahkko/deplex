//! Etätoisto Media TV -sovellukseen (beta.23, cast vaihe 1).
//!
//! 1.7 (päätös 5.12.2026): **kaukosäädin** (vaihe 2). Puhelin tai selain voi keskeyttää, jatkaa, kelata ja vaihtaa
//! tekstityksen tai ääniraidan; komento kulkee samaa komentokanavaa (`tyyppi: "ohjaus"`). Televisio kertoo
//! komentokyselyssä osaavansa ohjauksen (`ohjaus=1`, TV beta.52); vanhemmalle sovellukselle tarjotaan vain lopetus.
//!
//! Päätös 31.10.2026 (vikailmoitus 89904d3b, päätökset C1 = A, C2 = a, C3 = a): puhelimen
//! "Toista telkkarissa" -listalle tulevat Chromecastien rinnalle televisiot, joissa Media
//! TV -sovellus on auki. Ydin välittää komennot televisiolle avoimen pyynnön kautta
//! (`GET /api/laite/komennot?odota=25`), joten televisio tarvitsee vain lähtevän yhteyden.
//!
//! Löytäminen ilman luetteloa: televisio näkyy vain, kun
//! - se on **päällä nyt**: kysely on käynnissä tai tullut viimeisen 40 s aikana,
//! - se on **samassa verkossa** kuin pyytäjä (ks. [`same_network`]), ja
//! - pyytäjä on kirjautunut (mikä tahansa tili; beta.55).
//!
//! beta.55: **lupakysely televisiossa.** Ilman kyselyä toistaa
//! television oma tili ja `DEPLEX_TV_CAST_ACCESS`; muut tilit saavat televisiosta vastauksen
//! *Salli kerran / Salli aina / Hylkää* (30 s). "Salli aina" tallentuu tauluun `etatoisto_lupa`.
//! **Kioskitelevisio** (kioski tai kioskin vierasistunto): kysely aina kaikille, myös kioskin
//! asettajalle, ja vain *Hyväksy / Hylkää*; päättäjä on ruudun ääressä oleva ihminen, ei tili.
//!
//! Toisto tehdään **pyytäjän profiililla**: etätoistolla on oma Jellyfin-tunniste profiilin
//! nimissä (kuten Chromecastin cast-istunnolla), ja televisio saa vain tähän toistoon rajatun
//! tunnisteen (`X-Media-Etatoisto: <id>.<salaisuus>`). Tunniste kelpaa vain yhdessä television
//! oman laitetunnisteen kanssa ja vain toiston aloitukseen ja raportteihin tästä yhdestä
//! kohteesta. Television oma profiili ei vaihdu, eikä televisio saa pyytäjän istuntoa.

use std::{
    collections::{HashMap, VecDeque},
    net::IpAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use rand::Rng;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::sync::Notify;
use uuid::Uuid;

use crate::{
    auth::session::{Auth, Viewer, ensure_jf_user, jf_username},
    config::IpNet,
    crypto,
    db::{Account, Profile},
    error::{AppError, AppResult},
    jellyfin::UserCtx,
    modules::real_ip,
    playback::normalize_id,
    state::AppState,
};

/// Television lähettämä otsake: `<etätoiston id>.<salaisuus>`.
pub const HEADER: &str = "x-media-etatoisto";
/// Komentokyselyn enimmäisodotus. Traefik ja CrowdSec päästävät tämän läpi tavallisena pyyntönä.
const POLL_MAX: Duration = Duration::from_secs(25);
/// Televisio on "päällä", jos kysely on käynnissä tai tullut näin äskettäin (40 s; kehitystilassa
/// testi voi lyhentää: `DEPLEX_TV_PRESENT_S`).
static PRESENT_S: AtomicU64 = AtomicU64::new(40);

fn present_window() -> Duration {
    Duration::from_secs(PRESENT_S.load(Ordering::Relaxed))
}
/// Komento vanhenee, jos televisio ei nouda sitä.
const COMMAND_TTL: Duration = Duration::from_secs(30);
/// Puhelin odottaa, että televisio noutaa toistokomennon.
const PICKUP_WAIT: Duration = Duration::from_secs(8);
/// beta.55: lupakysely televisiossa, vastausaika ruudulla (30 s; kehitystilassa testi voi lyhentää:
/// `DEPLEX_TV_LUPA_S`).
static LUPA_S: AtomicU64 = AtomicU64::new(30);

fn lupa_wait() -> Duration {
    Duration::from_secs(LUPA_S.load(Ordering::Relaxed))
}
/// Toistokomentoja enintään näin monta minuutissa televisiota kohden.
const PLAYS_PER_MINUTE: usize = 6;
/// Etätoisto päättyy, jos televisiosta ei tule raporttia näin pitkään (televisio sammui).
const REPORT_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// Unohdettu televisio (ei kyselyä) poistetaan muistista.
const FORGET_AFTER: Duration = Duration::from_secs(15 * 60);
const TICKS: f64 = 10_000_000.0;
/// Puhelimen listan tunnisteen etuliite (Chromecastit ovat asetusten nimillä).
pub const HANDLE_PREFIX: &str = "mtv-";

/// Kahden osoitteen samuus "samaksi verkoksi":
/// - **kotona:** molemmat samassa kodin lähiverkossa (`DEPLEX_HOME_NETWORKS`:n yksityinen aliverkko,
///   esim. 10.20.0.0/22). Mesh (100.64.0.0/10) ei ole lähiverkko: kotitelkkariin ei voi
///   castata kodin ulkopuolelta huomaamatta.
/// - **muualla:** täsmälleen sama osoite eli sama reititin. Ei kuitenkaan osoite, joka on
///   asetuksissa yksittäisenä (`/32`): palvelimen Traefik näkee koko meshin Dockerin yhdyskäytävänä
///   `172.29.8.1` (löydös L75), joten se ei kerro, ovatko laitteet samassa paikassa.
///
/// beta.26: asetusten yksittäinen osoite (`/32`) on yhdyskäytävä, jonka takana voi olla mitä tahansa
/// (Dockerin yhdyskäytävä, aliverkkoreitittimen osoite). Se ei kelpaa samaksi verkoksi edes kodin
/// lähiverkon sisällä.
pub fn same_network(a: IpAddr, b: IpAddr, home: &[IpNet]) -> bool {
    let (a, b) = (canonical(a), canonical(b));
    if home.iter().any(|n| n.is_single() && (n.contains(&a) || n.contains(&b))) {
        return false;
    }
    if home.iter().any(|n| n.is_private_lan() && n.contains(&a) && n.contains(&b)) {
        return true;
    }
    if a != b || a.is_loopback() || a.is_unspecified() {
        return false;
    }
    // Sama kodin lähiverkon osoite on jo käsitelty yllä.
    !home.iter().any(|n| n.is_private_lan() && n.contains(&a))
}

/// beta.26: puhelimen sijainti. `suora` = osoite, jolta pyyntö tuli (Traefikin
/// `X-Real-Ip`); `julkinen` = osoitepalvelun allekirjoittama julkinen osoite (`X-Media-Osoite`),
/// jonka puhelin sai kysymällä suoraan internetin yli, myös mesh päällä.
#[derive(Clone, Copy, Default, Debug)]
pub struct Paikka {
    pub suora: Option<IpAddr>,
    pub julkinen: Option<IpAddr>,
}

impl Paikka {
    pub fn from_headers(state: &AppState, headers: &HeaderMap) -> Self {
        Self { suora: real_ip(headers), julkinen: state.osoite.from_headers(headers) }
    }
}

/// Onko puhelin samassa paikassa kuin televisio (`tv` = television osoite ytimen näkökulmasta):
/// 1. suora osoite on samassa verkossa ([`same_network`]: kodin lähiverkko tai sama reititin);
/// 2. julkinen osoite on sama kuin television (sama reititin muualla, puhelimessa mesh);
/// 3. julkinen osoite on kodin julkinen osoite (`home_public`, ydin kysyy sen osoitepalvelulta) ja
///    televisio on kodin lähiverkossa (puhelin kotona, mesh päällä).
pub fn same_place(p: Paikka, tv: IpAddr, home: &[IpNet], home_public: Option<IpAddr>) -> bool {
    if p.suora.is_some_and(|a| same_network(a, tv, home)) {
        return true;
    }
    let Some(j) = p.julkinen.map(canonical) else { return false };
    if same_network(j, tv, home) {
        return true;
    }
    let tv = canonical(tv);
    home_public.map(canonical) == Some(j) && home.iter().any(|n| n.is_private_lan() && n.contains(&tv))
}

fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
        v4 => v4,
    }
}

// ------------------------------------------------------------------ tila

/// Etätoisto: kenen nimissä televisio toistaa.
pub struct Session {
    pub id: Uuid,
    secret_hash: Vec<u8>,
    /// Television laiteistunto.
    pub tv_session: Uuid,
    pub account: Account,
    pub profile: Profile,
    /// Jellyfin-kohde väliviivattomana.
    pub item_id: String,
    pub title: String,
    pub subtitle: Option<String>,
    /// Etätoiston oma Jellyfin-tunniste profiilin nimissä.
    pub jf: UserCtx,
    pub started: OffsetDateTime,
    created: Instant,
    status: Mutex<Status>,
    ended: AtomicBool,
}

#[derive(Default)]
struct Status {
    /// Televisio noutanut komennon.
    picked: Option<Instant>,
    /// Viimeisin raportti: kohta (s), tauko, milloin.
    position: f64,
    paused: bool,
    reported: Option<Instant>,
    duration: Option<f64>,
    stopped: bool,
    play_session_id: Option<String>,
    media_source_id: Option<String>,
    /// Puhelin pyysi lopetusta.
    stopping: bool,
    /// 1.7: toiston raidat kaukosäätimelle (ytimen toistovastauksesta) ja valitut raidat.
    audio_tracks: Vec<Value>,
    subtitles: Vec<Value>,
    audio_index: Option<i64>,
    subtitle_index: Option<i64>,
}

struct Tv {
    handle: String,
    account_id: Uuid,
    name: String,
    ip: Option<IpAddr>,
    seen: Instant,
    /// Käynnissä olevat kyselyt ja uusimman kyselyn järjestysnumero.
    waiting: u32,
    generation: u64,
    pending: VecDeque<(Value, Instant)>,
    notify: Arc<Notify>,
    session: Option<Arc<Session>>,
    plays: VecDeque<Instant>,
    last_error: Option<String>,
    /// beta.25: sovellus ilmoitti poistuvansa ruudulta (`DELETE /api/laite/komennot`).
    left: bool,
    /// beta.55: kioskitelevisio (kioski tai kioskin vierasistunto): lupakysely aina, ei "Salli aina".
    kioski: bool,
    /// 1.7: sovellus osaa kaukosäätimen komennot (tauko, jatko, kelaus, tekstitys, ääniraita).
    ohjaus: bool,
}

impl Tv {
    fn present(&self) -> bool {
        !self.left && (self.waiting > 0 || self.seen.elapsed() < present_window())
    }
}

#[derive(Default)]
pub struct Etatoisto {
    tvs: Mutex<HashMap<Uuid, Tv>>,
    /// beta.55: avoimet lupakyselyt (kyselyn id → televisio ja vastauskanava).
    luvat: Mutex<HashMap<Uuid, LupaOdotus>>,
}

/// beta.55: television vastaus lupakyselyyn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Vastaus {
    Kerran,
    Aina,
    Hylkaa,
}

struct LupaOdotus {
    tv: Uuid,
    tx: tokio::sync::oneshot::Sender<Vastaus>,
}

fn new_handle() -> String {
    const A: &[u8] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut rng = rand::rngs::OsRng;
    let s: String = (0..10).map(|_| A[rng.gen_range(0..A.len())] as char).collect();
    format!("{HANDLE_PREFIX}{s}")
}

impl Etatoisto {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Uuid, Tv>> {
        self.tvs.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Voimassa oleva etätoisto (striimin allekirjoitus, raportit).
    pub fn session(&self, id: Uuid) -> Option<Arc<Session>> {
        self.lock()
            .values()
            .find_map(|t| t.session.as_ref().filter(|s| s.id == id && !s.ended.load(Ordering::SeqCst)).cloned())
    }

    fn luvat(&self) -> std::sync::MutexGuard<'_, HashMap<Uuid, LupaOdotus>> {
        self.luvat.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn find_handle(&self, handle: &str) -> Option<Uuid> {
        self.lock().iter().find(|(_, t)| t.handle == handle).map(|(k, _)| *k)
    }
}

// ------------------------------------------------------------------ television: komennot

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PollQuery {
    odota: Option<u64>,
    /// 1.7: televisio osaa kaukosäätimen komennot (TV beta.52).
    ohjaus: Option<u8>,
}

/// `GET /api/laite/komennot?odota=25`: television komentojono. Vastaa heti, kun komento tulee
/// (200 `{"komento": …}`), tai tyhjällä (204) odotuksen jälkeen. Vain laitteen istunnolle.
pub async fn poll(State(state): State<AppState>, auth: Auth, headers: HeaderMap, Query(q): Query<PollQuery>) -> AppResult<Response> {
    if !auth.is_device() {
        return Err(AppError::Forbidden("komennot vain television sovellukselle"));
    }
    let wait = Duration::from_secs(q.odota.unwrap_or(25).min(POLL_MAX.as_secs()));
    let ip = real_ip(&headers);
    let tv_id = auth.session.id;
    let ua_versio = headers.get(axum::http::header::USER_AGENT).and_then(|v| v.to_str().ok()).and_then(crate::tvpaivitys::version_from_ua);
    state.tv_jakelu.raportoi(tv_id, None, ua_versio);
    let (known, palasi) = {
        let tvs = state.etatoisto.lock();
        (tvs.contains_key(&tv_id), tvs.get(&tv_id).is_none_or(|t| t.left))
    };
    // beta.34: Media avautui ruudulle (tai palasi) ja uudempi versio odottaa: tarkistus heti eikä
    // vasta 6 tunnin välein (pyyntö 2.11.2026: "philips ei päivittynyt").
    let paivitys = palasi && crate::tvpaivitys::tarjolla(&state, tv_id).await;
    let name = if known {
        None
    } else {
        let n: Option<String> = sqlx::query_scalar("select device_name from session where id = $1")
            .bind(tv_id)
            .fetch_optional(&state.db)
            .await?
            .flatten();
        Some(n.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "Televisio".into()))
    };
    let (notify, generation) = {
        let mut tvs = state.etatoisto.lock();
        let tv = tvs.entry(tv_id).or_insert_with(|| {
            tracing::info!(laite = %tv_id, "televisio avasi komentokanavan");
            Tv {
                handle: new_handle(),
                account_id: auth.account.id,
                name: name.clone().unwrap_or_else(|| "Televisio".into()),
                ip,
                seen: Instant::now(),
                waiting: 0,
                generation: 0,
                pending: VecDeque::new(),
                notify: Arc::new(Notify::new()),
                session: None,
                plays: VecDeque::new(),
                last_error: None,
                left: false,
                kioski: false,
                ohjaus: false,
            }
        });
        tv.left = false;
        tv.kioski = auth.kioski.on() || auth.kioski.vieras;
        tv.ohjaus = q.ohjaus == Some(1);
        tv.ip = ip;
        tv.seen = Instant::now();
        if paivitys && !tv.pending.iter().any(|(c, _)| c["tyyppi"] == "paivitys") {
            tv.pending.push_back((json!({ "tyyppi": "paivitys" }), Instant::now()));
        }
        tv.generation += 1;
        tv.waiting += 1;
        // Uusi kysely korvaa vanhan (esim. sovellus avattiin uudelleen): vanha vastaa tyhjällä.
        tv.notify.notify_waiters();
        (tv.notify.clone(), tv.generation)
    };
    // beta.23.1: laskuri pienenee myös, jos yhteys katkeaa kesken odotuksen (pyyntö pudotetaan).
    // Muuten televisio näkyisi listalla pysyvästi.
    let _vartija = PollGuard { state: state.clone(), tv: tv_id };
    let deadline = Instant::now() + wait;
    let result = loop {
        let notified = notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        {
            let mut tvs = state.etatoisto.lock();
            let Some(tv) = tvs.get_mut(&tv_id) else { break None };
            if tv.generation != generation {
                break None;
            }
            while let Some((_, at)) = tv.pending.front() {
                if at.elapsed() > COMMAND_TTL {
                    tv.pending.pop_front();
                } else {
                    break;
                }
            }
            if let Some((cmd, _)) = tv.pending.pop_front() {
                if let Some(s) = cmd["id"].as_str().and_then(|i| i.parse::<Uuid>().ok()).and_then(|i| {
                    tv.session.as_ref().filter(|s| s.id == i).cloned()
                }) {
                    let mut st = s.status.lock().unwrap_or_else(|e| e.into_inner());
                    if cmd["tyyppi"] == "toista" {
                        st.picked = Some(Instant::now());
                    }
                }
                tv.notify.notify_waiters();
                break Some(cmd);
            }
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || tokio::time::timeout(left, notified).await.is_err() {
            break None;
        }
    };
    Ok(match result {
        Some(cmd) => {
            tracing::info!(laite = %tv_id, komento = %cmd["tyyppi"].as_str().unwrap_or("?"), "televisio nouti komennon");
            Json(json!({ "komento": cmd })).into_response()
        }
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

/// beta.34: televisiot (tai yksi) tarkistavat päivityksen heti: julkaisu kaikille, testitelevisioksi
/// merkintä. Vain kuuntelevat televisiot (Media ruudulla); muut saavat kehotuksen palatessaan, jos
/// päivitys on yhä tarjolla. Vanhempi sovellus ohittaa tuntemattoman komennon.
pub fn kehota_paivitykseen(state: &AppState, vain: Option<Uuid>) {
    let mut tvs = state.etatoisto.lock();
    for (id, tv) in tvs.iter_mut() {
        if vain.is_some_and(|v| v != *id) || tv.left || tv.waiting == 0 {
            continue;
        }
        tv.pending.retain(|(c, _)| c["tyyppi"] != "paivitys");
        tv.pending.push_back((json!({ "tyyppi": "paivitys" }), Instant::now()));
        tv.notify.notify_waiters();
    }
}

/// Käynnissä olevan kyselyn kirjanpito: pudotettaessa (vastaus lähti tai yhteys katkesi) laskuri pienenee.
struct PollGuard {
    state: AppState,
    tv: Uuid,
}

impl Drop for PollGuard {
    fn drop(&mut self) {
        let mut tvs = self.state.etatoisto.lock();
        if let Some(tv) = tvs.get_mut(&self.tv) {
            tv.waiting = tv.waiting.saturating_sub(1);
            tv.seen = Instant::now();
        }
    }
}

/// `DELETE /api/laite/komennot` (beta.25): Media lähti television ruudulta. Televisio poistuu
/// puhelimen listalta heti eikä vasta läsnäolon vanhetessa (enintään noin 65 s, 1.11.2026).
pub async fn leave(State(state): State<AppState>, auth: Auth) -> AppResult<Response> {
    if !auth.is_device() {
        return Err(AppError::Forbidden("komennot vain television sovellukselle"));
    }
    let mut tvs = state.etatoisto.lock();
    if let Some(tv) = tvs.get_mut(&auth.session.id) {
        tv.left = true;
        tv.generation += 1;
        tv.notify.notify_waiters();
        tracing::info!(laite = %auth.session.id, "televisio poistui ruudulta");
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

// ------------------------------------------------------------------ television: pyytäjän katsoja

/// `X-Media-Etatoisto`: katsoja pyytäjän profiilina. Kelpaa vain television omalla laitetunnisteella
/// ja vain toiston aloitukseen (`/api/playback/<kohde>`) ja raportteihin (`/api/playback/report`).
pub fn viewer(state: &AppState, auth: Auth, header: &str, path: &str) -> AppResult<Viewer> {
    let deny = || AppError::Forbidden("etätoiston tunniste ei kelpaa");
    if !auth.is_device() {
        return Err(deny());
    }
    let (id, secret) = header.trim().split_once('.').ok_or_else(deny)?;
    let id: Uuid = id.parse().map_err(|_| deny())?;
    let s = state.etatoisto.session(id).ok_or_else(deny)?;
    if s.tv_session != auth.session.id || !crypto::ct_eq(&crypto::sha256(secret.as_bytes()), &s.secret_hash) {
        return Err(deny());
    }
    // Sisäkkäisen reitittimen polussa ei ole `/api`-etuliitettä.
    let path = path.strip_prefix("/api").unwrap_or(path);
    // beta.58: lähettäjän soitinasetukset (tekstitystyyli, ohitukset) ja etätoiston kohteen ohitettavat jaksot.
    let allowed = path == "/playback/report"
        || path == "/me/soitin"
        || path.strip_prefix("/playback/").is_some_and(|i| !i.contains('/') && normalize_id(i) == s.item_id)
        || path
            .strip_prefix("/items/")
            .and_then(|r| r.strip_suffix("/segmentit"))
            .is_some_and(|i| !i.contains('/') && normalize_id(i) == s.item_id);
    if !allowed {
        return Err(AppError::Forbidden("etätoiston tunniste kelpaa vain tähän toistoon"));
    }
    let profile = s.profile.clone();
    Ok(Viewer {
        auth: Auth { session: auth.session, account: s.account.clone(), profile: Some(profile.clone()), kioski: auth.kioski },
        profile,
        jf: s.jf.clone(),
        etatoisto: Some(s.id),
        yksityinen: false,
    })
}

/// Toisto alkoi televisiossa (vastaus `/api/playback/<kohde>`): kesto ja Jellyfinin toistoistunto.
pub fn started(state: &AppState, id: Uuid, duration_ticks: Option<i64>, play_session_id: &str, media_source_id: &str, raidat: Raidat<'_>) {
    if let Some(s) = state.etatoisto.session(id) {
        let mut st = s.status.lock().unwrap_or_else(|e| e.into_inner());
        st.duration = duration_ticks.map(|t| t as f64 / TICKS);
        st.play_session_id = Some(play_session_id.to_string()).filter(|p| !p.is_empty());
        st.media_source_id = Some(media_source_id.to_string()).filter(|m| !m.is_empty());
        // 1.7: raidat kaukosäätimelle. Osoitteet (allekirjoitetut striimit) eivät kuulu puhelimelle.
        let karsi = |l: &[Value]| -> Vec<Value> {
            l.iter()
                .map(|t| json!({ "index": t.get("index"), "language": t.get("language"), "title": t.get("title"), "kind": t.get("kind") }))
                .collect()
        };
        st.audio_tracks = karsi(raidat.audio);
        st.subtitles = karsi(raidat.subtitles);
        st.audio_index = raidat.audio_index;
        st.subtitle_index = raidat.subtitle_index.filter(|i| *i >= 0);
        // Uusi aloitus (raidan vaihto) ei ole lopetus.
        st.stopped = false;
    }
}

/// 1.7: toiston raidat ja valinnat ytimen toistovastauksesta.
pub struct Raidat<'a> {
    pub audio: &'a [Value],
    pub subtitles: &'a [Value],
    pub audio_index: Option<i64>,
    pub subtitle_index: Option<i64>,
}

/// Television raportti (`/api/playback/report`). Kohteen pitää olla etätoiston kohde.
pub fn check_report_item(state: &AppState, id: Uuid, item_id: &str) -> AppResult<()> {
    match state.etatoisto.session(id) {
        Some(s) if normalize_id(item_id) == s.item_id => Ok(()),
        _ => Err(AppError::Forbidden("etätoiston tunniste kelpaa vain tähän toistoon")),
    }
}

/// Raportti välitetty Jellyfiniin: tila puhelimelle; `stop` päättää etätoiston.
pub fn reported(state: &AppState, id: Uuid, event: &str, position_ticks: Option<i64>, paused: bool, jatkuu: bool) {
    let Some(s) = state.etatoisto.session(id) else { return };
    // 1.7: raidan vaihto aloittaa toiston televisiossa uudelleen; välissä tuleva `stop` ei päätä etätoistoa.
    let lopetus = event == "stop" && !jatkuu;
    {
        let mut st = s.status.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(t) = position_ticks {
            st.position = t.max(0) as f64 / TICKS;
        }
        st.paused = paused || (event == "stop" && jatkuu);
        st.reported = Some(Instant::now());
        if lopetus {
            st.stopped = true;
        }
    }
    if lopetus {
        let state = state.clone();
        tokio::spawn(async move { finish(&state, s, "televisio lopetti").await });
    }
}

/// Etätoiston loppu: Jellyfiniin lopetus (jos televisio ei sitä ehtinyt), tunniste mitätöidään.
async fn finish(state: &AppState, s: Arc<Session>, why: &'static str) {
    if s.ended.swap(true, Ordering::SeqCst) {
        return;
    }
    let (needs_stop, position, ps, ms) = {
        let st = s.status.lock().unwrap_or_else(|e| e.into_inner());
        (st.reported.is_some() && !st.stopped, st.position, st.play_session_id.clone(), st.media_source_id.clone())
    };
    if needs_stop {
        let body = json!({
            "ItemId": s.item_id,
            "MediaSourceId": ms,
            "PlaySessionId": ps,
            "PositionTicks": (position.max(0.0) * TICKS) as i64,
            "IsPaused": true,
            "PlayMethod": "Transcode",
        });
        if let Err(e) = state.jf.user(&s.jf, Method::POST, "/Sessions/Playing/Stopped", &[], Some(&body)).await {
            tracing::debug!(virhe = %e, "etätoisto: lopetusraportti ei mennyt Jellyfiniin");
        }
    }
    state.jf.logout(&s.jf.token, &s.jf.device_id).await;
    {
        let mut tvs = state.etatoisto.lock();
        if let Some(tv) = tvs.get_mut(&s.tv_session)
            && tv.session.as_ref().is_some_and(|x| x.id == s.id)
        {
            tv.session = None;
        }
    }
    tracing::info!(etatoisto = %s.id, syy = why, kohta_s = position as i64, "etätoisto päättyi");
}

// ------------------------------------------------------------------ puhelin: lista, toisto, lopetus

/// beta.55: toisto ilman lupakyselyä: television oma tili tai `DEPLEX_TV_CAST_ACCESS`, ei koskaan kioskissa.
fn ilman_lupaa(state: &AppState, v: &Viewer, tv: &Tv) -> bool {
    !tv.kioski && (v.auth.account.id == tv.account_id || crate::cast::access_allows(&state.cfg.tv_cast_access, &v.auth))
}

/// beta.56: kuka saa ohjata Media-televisioita: selain tai Media-puhelinsovellus (laitteeksi liitetty puhelin,
/// `User-Agent: MediaMobiili/…`). Televisio ei ohjaa televisioita.
pub fn ohjain(v: &Viewer, headers: &HeaderMap) -> bool {
    !v.auth.is_device()
        || headers
            .get(axum::http::header::USER_AGENT)
            .and_then(|h| h.to_str().ok())
            .is_some_and(|ua| ua.starts_with("MediaMobiili/"))
}

/// beta.55: televisio näkyy jokaiselle kirjautuneelle tilille samassa paikassa (Media auki); muut kuin
/// oma tili ja `DEPLEX_TV_CAST_ACCESS` saavat lupakyselyn televisiossa. beta.56: myös puhelinsovellukselle.
fn visible(state: &AppState, v: &Viewer, headers: &HeaderMap, p: Paikka, tv: &Tv) -> bool {
    ohjain(v, headers)
        && tv.present()
        && tv.ip.is_some_and(|b| same_place(p, b, &state.cfg.home_networks, state.osoite.home()))
}

fn status_json(tv: &Tv, viewer_account: Uuid) -> Value {
    let session = tv.session.as_ref().filter(|s| !s.ended.load(Ordering::SeqCst)).map(|s| {
        let st = s.status.lock().unwrap_or_else(|e| e.into_inner());
        let state = if st.stopping || st.stopped {
            "IDLE"
        } else if st.reported.is_none() {
            "BUFFERING"
        } else if st.paused {
            "PAUSED"
        } else {
            "PLAYING"
        };
        let position = match (state, st.reported) {
            ("PLAYING", Some(at)) => st.position + at.elapsed().as_secs_f64(),
            _ => st.position,
        };
        let position = st.duration.map_or(position, |d| position.min(d));
        json!({
            "id": s.id,
            "mine": viewer_account == s.account.id,
            "profileName": s.profile.name,
            "itemId": s.item_id,
            "kind": "vod",
            "title": s.title,
            "subtitle": s.subtitle,
            "playerState": state,
            "position": position,
            "duration": st.duration,
            "startedAt": s.started.format(&Rfc3339).ok(),
            // 1.7: raidat kaukosäätimelle (vain kun televisio osaa ohjauksen).
            "audioTracks": if tv.ohjaus { json!(st.audio_tracks) } else { json!([]) },
            "subtitles": if tv.ohjaus { json!(st.subtitles) } else { json!([]) },
            "audioIndex": st.audio_index,
            "subtitleIndex": st.subtitle_index,
        })
    });
    json!({
        "id": tv.handle,
        "name": tv.name,
        "kind": "mediatv",
        "reachable": tv.present(),
        "app": null,
        "volume": null,
        "muted": null,
        "session": session,
        "error": tv.last_error,
        // Vaihe 1 (beta.23): aloitus ja lopetus. 1.7: kaukosäädin, kun television sovellus osaa sen.
        "controls": if tv.ohjaus { json!(["stop", "play", "pause", "seek", "subtitle", "audio"]) } else { json!(["stop"]) },
    })
}

/// Media-televisiot puhelimen listalle (`GET /api/cast/devices`).
pub fn list(state: &AppState, v: &Viewer, headers: &HeaderMap) -> Vec<Value> {
    let p = Paikka::from_headers(state, headers);
    let tvs = state.etatoisto.lock();
    let mut out: Vec<(String, Value)> = tvs
        .values()
        .filter(|tv| visible(state, v, headers, p, tv))
        .map(|tv| (tv.name.clone(), status_json(tv, v.auth.account.id)))
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.into_iter().map(|(_, j)| j).collect()
}

/// Onko tilillä televisioita (C3 = a: lista kertoo, että Media pitää avata televisiossa).
pub async fn account_has_tv(state: &AppState, account_id: Uuid) -> bool {
    sqlx::query_scalar::<_, bool>("select exists(select 1 from session where account_id = $1 and kind = 'laite' and expires_at > now())")
        .bind(account_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(false)
}

fn tv_for(state: &AppState, v: &Viewer, headers: &HeaderMap, handle: &str) -> AppResult<Uuid> {
    let p = Paikka::from_headers(state, headers);
    let id = state.etatoisto.find_handle(handle).ok_or(AppError::NotFound)?;
    let tvs = state.etatoisto.lock();
    match tvs.get(&id) {
        Some(tv) if visible(state, v, headers, p, tv) => Ok(id),
        _ => Err(AppError::NotFound),
    }
}

/// Tila näkyy myös, kun puhelin on vaihtanut verkkoa: lopetus onnistuu aina omalle toistolle.
pub async fn status(state: &AppState, v: &Viewer, headers: &HeaderMap, handle: &str) -> AppResult<Json<Value>> {
    let id = state.etatoisto.find_handle(handle).ok_or(AppError::NotFound)?;
    let tvs = state.etatoisto.lock();
    let tv = tvs.get(&id).filter(|_| ohjain(v, headers)).ok_or(AppError::NotFound)?;
    Ok(Json(status_json(tv, v.auth.account.id)))
}

/// Puhelimen toistopyyntö (`POST /api/cast/<mtv-…>/play`).
pub struct PlayRequest<'a> {
    pub item_id: Option<&'a str>,
    pub channel: bool,
    pub start_ticks: Option<i64>,
    pub audio_index: Option<i32>,
    pub subtitle_index: Option<i32>,
}

/// Toisto televisiossa pyytäjän profiililla. Vaihe 1: elokuvat ja jaksot (ei kanavia).
pub async fn play(state: &AppState, v: &Viewer, headers: &HeaderMap, handle: &str, req: PlayRequest<'_>) -> AppResult<Json<Value>> {
    let PlayRequest { item_id, channel, start_ticks, audio_index, subtitle_index } = req;
    let tv_id = tv_for(state, v, headers, handle)?;
    if channel {
        return Err(AppError::BadRequest("suora TV Media-televisioon tulee myöhemmin".into()));
    }
    let item_id = item_id.ok_or_else(|| AppError::BadRequest("anna itemId".into()))?;
    crate::media::check_id(item_id)?;
    {
        let mut tvs = state.etatoisto.lock();
        let tv = tvs.get_mut(&tv_id).ok_or(AppError::NotFound)?;
        tv.plays.retain(|t| t.elapsed() < Duration::from_secs(60));
        if tv.plays.len() >= PLAYS_PER_MINUTE {
            return Err(AppError::TooMany("liian monta toistokomentoa minuutissa"));
        }
        tv.plays.push_back(Instant::now());
    }
    // Kohde pyytäjän profiilin nimissä: ikärajat ja kirjastorajaukset pätevät (404 muuten).
    let item = crate::media::call(state, v, Method::GET, &format!("/Items/{item_id}"), &[crate::media::uid(v)], None)
        .await
        .map_err(|_| AppError::NotFound)?;
    let (title, subtitle) = describe(&item);
    // beta.55: lupakysely televisiossa, jos tili ei saa toistaa suoraan.
    let (suora, kioski) = {
        let tvs = state.etatoisto.lock();
        let tv = tvs.get(&tv_id).ok_or(AppError::NotFound)?;
        (ilman_lupaa(state, v, tv), tv.kioski)
    };
    if !suora && !(!kioski && aina_sallittu(state, tv_id, v.auth.account.id).await?) {
        kysy_lupa(state, v, tv_id, &title, subtitle.as_deref(), !kioski).await?;
    }
    let id = Uuid::new_v4();
    let secret = crypto::random_token(24);
    let (user_id, password) = ensure_jf_user(state, &v.profile).await?;
    let device_id = format!("media-etatoisto-{}", &id.simple().to_string()[..12]);
    let token = state.jf.authenticate(&jf_username(&v.profile), &password, &device_id).await?;
    let session = Arc::new(Session {
        id,
        secret_hash: crypto::sha256(secret.as_bytes()),
        tv_session: tv_id,
        account: v.auth.account.clone(),
        profile: v.profile.clone(),
        item_id: normalize_id(item_id),
        title: title.clone(),
        subtitle: subtitle.clone(),
        jf: UserCtx { user_id, token, device_id },
        started: OffsetDateTime::now_utc(),
        created: Instant::now(),
        status: Mutex::new(Status::default()),
        ended: AtomicBool::new(false),
    });
    let command = json!({
        "tyyppi": "toista",
        "id": id,
        "tunniste": format!("{id}.{secret}"),
        "itemId": session.item_id,
        "startTicks": start_ticks.unwrap_or(0).max(0),
        "audioIndex": audio_index,
        "subtitleIndex": subtitle_index,
        "nimi": title,
        "tarkenne": subtitle,
        "pyytaja": v.profile.name,
    });
    let (previous, notify) = {
        let mut tvs = state.etatoisto.lock();
        let tv = tvs.get_mut(&tv_id).ok_or(AppError::NotFound)?;
        // Edellinen toistokomento, jota televisio ei ehtinyt noutaa, korvataan.
        tv.pending.retain(|(c, _)| c["tyyppi"] != "toista");
        tv.pending.push_back((command, Instant::now()));
        tv.last_error = None;
        (tv.session.replace(session.clone()), tv.notify.clone())
    };
    notify.notify_waiters();
    if let Some(prev) = previous {
        let st = state.clone();
        tokio::spawn(async move { finish(&st, prev, "korvattu").await });
    }
    // Odotetaan, että televisio noutaa komennon: puhelin saa heti tiedon, jos se ei vastaa.
    let deadline = Instant::now() + PICKUP_WAIT;
    loop {
        if session.status.lock().unwrap_or_else(|e| e.into_inner()).picked.is_some() {
            break;
        }
        if Instant::now() >= deadline {
            {
                let mut tvs = state.etatoisto.lock();
                if let Some(tv) = tvs.get_mut(&tv_id) {
                    tv.pending.retain(|(c, _)| c["id"] != json!(id));
                    tv.last_error = Some("Televisio ei vastannut. Onko Media auki?".into());
                }
            }
            finish(state, session, "televisio ei noutanut komentoa").await;
            return Err(AppError::Upstream("televisio ei noutanut toistokomentoa".into()));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tracing::info!(laite = %tv_id, etatoisto = %id, kohde = %session.item_id, profiili = %v.profile.id, "etätoisto alkoi");
    crate::db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "cast_play", json!({ "device": "mediatv", "item": session.item_id, "live": false })).await;
    let tvs = state.etatoisto.lock();
    let tv = tvs.get(&tv_id).ok_or(AppError::NotFound)?;
    Ok(Json(status_json(tv, v.auth.account.id)))
}

/// beta.55: onko tilille annettu "Salli aina" tähän televisioon.
async fn aina_sallittu(state: &AppState, tv: Uuid, account: Uuid) -> AppResult<bool> {
    Ok(sqlx::query_scalar::<_, bool>("select exists(select 1 from etatoisto_lupa where tv_session = $1 and account_id = $2)")
        .bind(tv)
        .bind(account)
        .fetch_one(&state.db)
        .await?)
}

/// Poistaa avoimen kyselyn (vastausta ei tullut) ja sulkee ikkunan televisiosta.
fn peru_lupa(state: &AppState, tv_id: Uuid, id: Uuid) {
    state.etatoisto.luvat().remove(&id);
    let mut tvs = state.etatoisto.lock();
    if let Some(tv) = tvs.get_mut(&tv_id) {
        let noutamatta = tv.pending.iter().any(|(c, _)| c["tyyppi"] == "lupa" && c["id"] == json!(id));
        tv.pending.retain(|(c, _)| !(c["tyyppi"] == "lupa" && c["id"] == json!(id)));
        if !noutamatta {
            tv.pending.push_back((json!({ "tyyppi": "lupa_peru", "id": id }), Instant::now()));
        }
        tv.notify.notify_waiters();
    }
}

/// beta.55: lupakysely televisiossa. Televisio näyttää *"<pyytäjä> haluaa katsoa: <nimi>"*;
/// ilman vastausta 30 s → hylätty. `aina` = tarjotaanko "Salli aina" (ei kioskissa).
async fn kysy_lupa(state: &AppState, v: &Viewer, tv_id: Uuid, title: &str, subtitle: Option<&str>, aina: bool) -> AppResult<()> {
    let id = Uuid::new_v4();
    let (tx, rx) = tokio::sync::oneshot::channel();
    {
        let mut luvat = state.etatoisto.luvat();
        if luvat.values().any(|l| l.tv == tv_id) {
            return Err(AppError::Conflict("televisiossa odottaa jo toinen pyyntö"));
        }
        luvat.insert(id, LupaOdotus { tv: tv_id, tx });
    }
    let command = json!({
        "tyyppi": "lupa",
        "id": id,
        "pyytaja": v.profile.name,
        "nimi": title,
        "tarkenne": subtitle,
        "aina": aina,
        "aikaa": lupa_wait().as_secs(),
    });
    {
        let mut tvs = state.etatoisto.lock();
        let Some(tv) = tvs.get_mut(&tv_id) else {
            state.etatoisto.luvat().remove(&id);
            return Err(AppError::NotFound);
        };
        tv.pending.push_back((command, Instant::now()));
        tv.notify.notify_waiters();
    }
    tracing::info!(laite = %tv_id, lupa = %id, profiili = %v.profile.id, "etätoisto: lupakysely televisioon");
    // Televisio noutaa kyselyn PICKUP_WAIT:n kuluessa, tai se ei ole kuulolla.
    let deadline = Instant::now() + PICKUP_WAIT;
    loop {
        let noudettu = {
            let tvs = state.etatoisto.lock();
            tvs.get(&tv_id).is_some_and(|tv| !tv.pending.iter().any(|(c, _)| c["tyyppi"] == "lupa" && c["id"] == json!(id)))
        };
        if noudettu {
            break;
        }
        if Instant::now() >= deadline {
            peru_lupa(state, tv_id, id);
            return Err(AppError::Upstream("televisio ei noutanut lupakyselyä".into()));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let vastaus = match tokio::time::timeout(lupa_wait() + Duration::from_secs(2), rx).await {
        Ok(Ok(v)) => Some(v),
        _ => None,
    };
    let kirjaus = match vastaus {
        Some(Vastaus::Kerran) => "kerran",
        Some(Vastaus::Aina) => "aina",
        Some(Vastaus::Hylkaa) => "hylkaa",
        None => "ei_vastausta",
    };
    crate::db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "cast_lupa", json!({ "device": tv_id, "vastaus": kirjaus })).await;
    tracing::info!(laite = %tv_id, lupa = %id, vastaus = kirjaus, "etätoisto: lupakyselyn vastaus");
    match vastaus {
        Some(Vastaus::Kerran) => Ok(()),
        Some(Vastaus::Aina) => {
            if aina {
                sqlx::query("insert into etatoisto_lupa (tv_session, account_id) values ($1, $2) on conflict do nothing")
                    .bind(tv_id)
                    .bind(v.auth.account.id)
                    .execute(&state.db)
                    .await?;
            }
            Ok(())
        }
        Some(Vastaus::Hylkaa) => Err(AppError::Forbidden("televisiossa hylättiin")),
        None => {
            peru_lupa(state, tv_id, id);
            Err(AppError::Forbidden("televisiossa ei vastattu"))
        }
    }
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct LupaBody {
    id: Uuid,
    vastaus: String,
}

/// `POST /api/laite/lupa {id, vastaus: kerran|aina|hylkaa}` (beta.55): television vastaus lupakyselyyn.
pub async fn lupa_vastaus(State(state): State<AppState>, auth: Auth, Json(b): Json<LupaBody>) -> AppResult<Response> {
    if !auth.is_device() {
        return Err(AppError::Forbidden("lupaan vastaa televisio"));
    }
    let vastaus = match b.vastaus.as_str() {
        "kerran" => Vastaus::Kerran,
        "aina" => Vastaus::Aina,
        "hylkaa" => Vastaus::Hylkaa,
        _ => return Err(AppError::BadRequest("vastaus: kerran, aina tai hylkaa".into())),
    };
    let odotus = {
        let mut luvat = state.etatoisto.luvat();
        match luvat.get(&b.id) {
            Some(l) if l.tv == auth.session.id => luvat.remove(&b.id),
            _ => None,
        }
    };
    let Some(odotus) = odotus else { return Err(AppError::NotFound) };
    let _ = odotus.tx.send(vastaus);
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// 1.7: kaukosäätimen komento televisiolle (`tyyppi: "ohjaus"`). Tila päivitetään heti, jotta puhelin näkee
/// muutoksen; television seuraava raportti korjaa sen todelliseksi.
fn ohjaa(state: &AppState, v: &Viewer, headers: &HeaderMap, tv_id: Uuid, action: &str, value: Option<f64>) -> AppResult<Json<Value>> {
    let mut tvs = state.etatoisto.lock();
    let tv = tvs.get_mut(&tv_id).filter(|_| ohjain(v, headers)).ok_or(AppError::NotFound)?;
    let Some(s) = tv.session.clone().filter(|s| !s.ended.load(Ordering::SeqCst)) else {
        return Err(AppError::Conflict("televisiossa ei ole toistoa"));
    };
    // Ohjata saa oma tili tai ylläpitäjä (kuten lopetus).
    if s.account.id != v.auth.account.id && !v.auth.is_admin() {
        return Err(AppError::Forbidden("toisto on toisen tilin"));
    }
    if !tv.ohjaus {
        return Err(AppError::BadRequest("television sovellus ei osaa kaukosäädintä (päivitä Deplex televisiossa)".into()));
    }
    let mut cmd = json!({ "tyyppi": "ohjaus", "id": s.id });
    {
        let mut st = s.status.lock().unwrap_or_else(|e| e.into_inner());
        if st.picked.is_none() || st.stopping || st.stopped {
            return Err(AppError::Conflict("televisiossa ei ole toistoa"));
        }
        // Kohta juuri nyt (kuten status_json): tauko ja jatko eivät saa hypätä.
        let nyt = match (st.paused, st.reported) {
            (false, Some(at)) => st.position + at.elapsed().as_secs_f64(),
            _ => st.position,
        };
        let indeksi = |l: &[Value], sallittu_pois: bool| -> AppResult<i64> {
            let i = value.filter(|x| x.is_finite() && x.fract() == 0.0).map(|x| x as i64).ok_or_else(|| AppError::BadRequest("raidan numero puuttuu".into()))?;
            if (sallittu_pois && i == -1) || l.iter().any(|t| t["index"].as_i64() == Some(i)) {
                Ok(i)
            } else {
                Err(AppError::BadRequest("raitaa ei ole tässä toistossa".into()))
            }
        };
        match action {
            "pause" => {
                cmd["toiminto"] = json!("tauko");
                st.position = nyt;
                st.paused = true;
            }
            "play" => {
                cmd["toiminto"] = json!("jatka");
                st.paused = false;
            }
            "seek" => {
                let raja = st.duration.unwrap_or(f64::MAX);
                let kohta = value.filter(|x| x.is_finite()).ok_or_else(|| AppError::BadRequest("seek tarvitsee arvon".into()))?.clamp(0.0, raja);
                cmd["toiminto"] = json!("siirry");
                cmd["kohta"] = json!(kohta);
                st.position = kohta;
            }
            "subtitle" => {
                let i = indeksi(&st.subtitles, true)?;
                cmd["toiminto"] = json!("tekstitys");
                cmd["indeksi"] = json!(i);
                st.position = nyt;
                st.subtitle_index = Some(i).filter(|i| *i >= 0);
            }
            "audio" => {
                let i = indeksi(&st.audio_tracks, false)?;
                cmd["toiminto"] = json!("aani");
                cmd["indeksi"] = json!(i);
                st.position = nyt;
                st.audio_index = Some(i);
            }
            _ => return Err(AppError::BadRequest("tuntematon toiminto".into())),
        }
        st.reported = Some(Instant::now());
    }
    // Jonossa jo oleva sama toiminto korvataan (esim. nopeat kelaukset): viimeisin voittaa.
    tv.pending.retain(|(c, _)| !(c["tyyppi"] == "ohjaus" && c["toiminto"] == cmd["toiminto"]));
    tv.pending.push_back((cmd, Instant::now()));
    tv.notify.notify_waiters();
    tracing::info!(laite = %tv_id, toiminto = action, "etätoisto: kaukosäädin");
    Ok(Json(status_json(tv, v.auth.account.id)))
}

/// Puhelimen kaukosäädin. Vaihe 1 (beta.23): lopetus. 1.7: tauko, jatko, kelaus, tekstitys ja ääniraita.
pub async fn control(state: &AppState, v: &Viewer, headers: &HeaderMap, handle: &str, action: &str, value: Option<f64>) -> AppResult<Json<Value>> {
    let tv_id = state.etatoisto.find_handle(handle).ok_or(AppError::NotFound)?;
    if action != "stop" {
        return ohjaa(state, v, headers, tv_id, action, value);
    }
    let (session, unpicked) = {
        let mut tvs = state.etatoisto.lock();
        let tv = tvs.get_mut(&tv_id).filter(|_| ohjain(v, headers)).ok_or(AppError::NotFound)?;
        let Some(s) = tv.session.clone() else {
            return Ok(Json(status_json(tv, v.auth.account.id)));
        };
        // Lopettaa saa oma tili tai ylläpitäjä (muiden toisto näkyy "käytössä").
        if s.account.id != v.auth.account.id && !v.auth.is_admin() {
            return Err(AppError::Forbidden("toisto on toisen tilin"));
        }
        let unpicked = s.status.lock().unwrap_or_else(|e| e.into_inner()).picked.is_none();
        if unpicked {
            tv.pending.retain(|(c, _)| c["id"] != json!(s.id));
        } else {
            tv.pending.push_back((json!({ "tyyppi": "lopeta", "id": s.id }), Instant::now()));
            s.status.lock().unwrap_or_else(|e| e.into_inner()).stopping = true;
        }
        tv.notify.notify_waiters();
        (s, unpicked)
    };
    if unpicked {
        finish(state, session, "puhelin lopetti ennen noutoa").await;
    }
    tracing::info!(laite = %tv_id, "etätoisto: lopetuspyyntö");
    let tvs = state.etatoisto.lock();
    let tv = tvs.get(&tv_id).ok_or(AppError::NotFound)?;
    Ok(Json(status_json(tv, v.auth.account.id)))
}

fn describe(item: &Value) -> (String, Option<String>) {
    let name = item["Name"].as_str().filter(|s| !s.is_empty()).unwrap_or("Media").to_string();
    if item["Type"] == "Episode" {
        let code = match (item["ParentIndexNumber"].as_i64(), item["IndexNumber"].as_i64()) {
            (Some(s), Some(e)) => format!("K{s} J{e} · "),
            _ => String::new(),
        };
        let series = item["SeriesName"].as_str().filter(|s| !s.is_empty()).unwrap_or(&name).to_string();
        return (series, Some(format!("{code}{name}")));
    }
    (name, item["ProductionYear"].as_i64().map(|y| y.to_string()))
}

// ------------------------------------------------------------------ taustatehtävä

/// 15 s välein: vanhentuneet komennot, televisiot jotka eivät enää raportoi, unohdetut televisiot.
pub async fn run(state: AppState) {
    if state.cfg.dev_mode
        && let Some(s) = crate::config::env("DEPLEX_TV_PRESENT_S").and_then(|v| v.parse::<u64>().ok())
    {
        PRESENT_S.store(s.max(1), Ordering::Relaxed);
    }
    if state.cfg.dev_mode
        && let Some(s) = crate::config::env("DEPLEX_TV_LUPA_S").and_then(|v| v.parse::<u64>().ok())
    {
        LUPA_S.store(s.max(1), Ordering::Relaxed);
    }
    loop {
        tokio::time::sleep(Duration::from_secs(15)).await;
        let mut ended: Vec<(Arc<Session>, &'static str)> = Vec::new();
        {
            let mut tvs = state.etatoisto.lock();
            tvs.retain(|_, tv| {
                tv.pending.retain(|(_, at)| at.elapsed() <= COMMAND_TTL);
                if let Some(s) = tv.session.clone() {
                    let st = s.status.lock().unwrap_or_else(|e| e.into_inner());
                    let last = st.reported.or(st.picked).unwrap_or(s.created);
                    if s.ended.load(Ordering::SeqCst) {
                        drop(st);
                        tv.session = None;
                    } else if last.elapsed() > REPORT_TIMEOUT {
                        ended.push((s.clone(), "ei raportteja"));
                    } else if st.stopping && st.reported.is_some_and(|r| r.elapsed() > COMMAND_TTL) && tv.seen.elapsed() > COMMAND_TTL {
                        ended.push((s.clone(), "lopetus ilman vastausta"));
                    }
                }
                tv.session.is_some() || tv.waiting > 0 || tv.seen.elapsed() < FORGET_AFTER
            });
        }
        for (s, why) in ended {
            finish(&state, s, why).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    fn net(s: &str) -> IpNet {
        let (a, p) = s.split_once('/').unwrap();
        IpNet::new_for_test(a.parse().unwrap(), p.parse().unwrap())
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn sama_verkko() {
        let home = vec![net("10.20.0.0/22"), net("100.64.0.0/10"), net("172.29.8.1/32")];
        // Kotona: puhelin langattomassa, televisio kiinteässä, sama /22.
        assert!(same_network(ip("10.20.1.14"), ip("10.20.3.17"), &home));
        // Mesh ei riitä kotitelkkariin.
        assert!(!same_network(ip("100.64.0.7"), ip("10.20.3.17"), &home));
        // Dockerin yhdyskäytävä (koko mesh näkyy tänä osoitteena, L75): ei sama paikka.
        assert!(!same_network(ip("172.29.8.1"), ip("172.29.8.1"), &home));
        // Muualla sama julkinen osoite = sama reititin.
        assert!(same_network(ip("198.51.100.20"), ip("198.51.100.20"), &home));
        assert!(!same_network(ip("198.51.100.20"), ip("198.51.100.21"), &home));
        // Saman paikan reititin meshissä (kun mesh-osoitteet näkyvät): sama osoite.
        assert!(same_network(ip("100.64.0.9"), ip("100.64.0.9"), &home));
        assert!(!same_network(ip("100.64.0.9"), ip("100.64.0.10"), &home));
        // IPv4 IPv6-muodossa.
        let mapped = IpAddr::V6(Ipv4Addr::new(10, 20, 2, 3).to_ipv6_mapped());
        assert!(same_network(mapped, ip("10.20.3.17"), &home));
        assert!(!same_network(ip("127.0.0.1"), ip("127.0.0.1"), &home));
        // beta.26: yksittäinen osoite kodin lähiverkon sisällä (aliverkkoreitittimen osoite) ei kelpaa.
        let home2 = vec![net("10.20.0.0/22"), net("10.20.0.1/32")];
        assert!(!same_network(ip("10.20.0.1"), ip("10.20.3.17"), &home2));
        assert!(same_network(ip("10.20.1.14"), ip("10.20.3.17"), &home2));
    }

    #[test]
    fn sama_paikka_osoitepalvelulla() {
        let home = vec![net("10.20.0.0/22"), net("100.64.0.0/10"), net("172.29.8.1/32")];
        let koti = Some(ip("203.0.113.10"));
        let mesh = |j: &str| Paikka { suora: Some(ip("172.29.8.1")), julkinen: Some(ip(j)) };
        // Kotona mesh päällä: julkinen osoite on kodin osoite, televisio kodin lähiverkossa.
        assert!(same_place(mesh("203.0.113.10"), ip("10.20.3.17"), &home, koti));
        // Ilman tietoa kodin osoitteesta ei päätellä mitään.
        assert!(!same_place(mesh("203.0.113.10"), ip("10.20.3.17"), &home, None));
        // Muualla mesh päällä: sama julkinen osoite kuin televisiolla.
        assert!(same_place(mesh("198.51.100.20"), ip("198.51.100.20"), &home, koti));
        assert!(!same_place(mesh("198.51.100.21"), ip("198.51.100.20"), &home, koti));
        // Muualla oleva puhelin ei näe kotitelkkaria, vaikka mesh vie sen kotiin.
        assert!(!same_place(mesh("198.51.100.20"), ip("10.20.3.17"), &home, koti));
        // Ilman tunnistetta kuten ennen.
        let ei = Paikka { suora: Some(ip("172.29.8.1")), julkinen: None };
        assert!(!same_place(ei, ip("10.20.3.17"), &home, koti));
        let lan = Paikka { suora: Some(ip("10.20.1.14")), julkinen: None };
        assert!(same_place(lan, ip("10.20.3.17"), &home, koti));
        // Kodin julkinen osoite ei yksin tee kotitelkkarista näkyvää muulle kuin kodin lähiverkon televisiolle.
        assert!(!same_place(mesh("203.0.113.10"), ip("198.51.100.20"), &home, koti));
        // Tunniste kertoo kodin osoitteen, mutta televisio on mesh-yhdyskäytävän takana: ei.
        assert!(!same_place(mesh("203.0.113.10"), ip("172.29.8.1"), &home, koti));
    }

    #[test]
    fn tunnisteen_muoto() {
        let h = new_handle();
        assert!(h.starts_with(HANDLE_PREFIX) && h.len() == HANDLE_PREFIX.len() + 10, "{h}");
        assert_ne!(new_handle(), h);
    }
}
