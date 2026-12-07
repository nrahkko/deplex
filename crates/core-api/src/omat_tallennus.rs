//! Omien ja jaettujen kanavien tallennus (1.11.0, päätös 7.12.2026: A — Jellyfinin DVR tallentaa).
//!
//! Ydin antaa Jellyfinille oman virittimen (`DEPLEX_LIVETV_OMAT_TALLENNUS`), jonka kanavalista
//! (`/sisainen/tallennus/kanavat.m3u`) sisältää tallennettavat omat kanavat:
//!
//! * kanavalla on opaslähde (oma opas, `oma_opas`), se ei ole yksityinen eikä merkitty toimimattomaksi,
//!   sen palvelin on hyväksytty eikä ole tallennukselta estetty (`DEPLEX_LIVETV_OMAT_TALLENNUS_ESTETYT`);
//! * `tvg-id` on oppaan avain (`oma-…`), joten Jellyfin yhdistää ohjelmat samasta guide.xml:stä, jonka se jo
//!   lukee (`DEPLEX_LIVETV_OMAT_OPAS_JELLYFIN`);
//! * numero on pysyvä ja piilotettu (10000–), joten kanava ei näy kanavalistassa eikä oppaassa kahdesti.
//!
//! Kanavan osoite (`/sisainen/tallennus/<kanava>/index.m3u8`) ohjaa ytimen läpivientiin, kuten katsottaessa:
//! lähetyksen jokainen haku kulkee ytimen kautta ja [`crate::omat::kohde_sallittu`] valvoo kohteet. Jellyfin
//! ei saa kanavan lähdeosoitetta. Allekirjoitus merkitään tallennukseksi (ei istuntoa), ja ydin hyväksyy sen
//! vain Jellyfin-kontin osoitteesta (nimi `DEPLEX_JELLYFIN_URL`:sta, selvitetään Dockerin nimipalvelusta).
//!
//! Näkyvyys: oman kanavan ajastukset ja tallenteet näkyvät vain niille, jotka saavat katsoa kanavaa
//! (omistajatilin aikuiset; jaetun kanavan kaikkien tilien aikuiset). Lapsille ei koskaan.

use std::{
    collections::{HashMap, HashSet},
    net::SocketAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::{
    body::Body,
    extract::{ConnectInfo, Path, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use reqwest::Method;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

use crate::{
    auth::session::Viewer,
    error::{AppError, AppResult},
    media::call,
    playback::{StreamClaims, sign_claims},
    proxy::ProxyTrust,
    state::AppState,
};

/// Tallennuksen allekirjoituksen voimassaolo: pisin tallennus jälkivaroineen (Jellyfin hakee soittolistaa
/// koko tallennuksen ajan samalla osoitteella).
const TALLENNUS_TTL_SECS: i64 = 14 * 3600;
/// Kanavakartan välimuisti.
const KARTTA_TTL: Duration = Duration::from_secs(60);
/// Kanavalistan muutoksen tarkistus ja Jellyfinin oppaan päivityksen väli enintään.
const TARKISTUSVALI: Duration = Duration::from_secs(300);
const PAIVITYS_MIN: Duration = Duration::from_secs(600);
/// Ohjelman alun vertailun sallittu ero (Jellyfin ja ydin lukevat saman guide.xml:n).
const ALKU_TOLERANSSI: i64 = 90;

/// Tallennettava oma kanava.
#[derive(Clone, Debug)]
pub struct Kanava {
    pub id: Uuid,
    pub nimi: String,
    pub avain: String,
    pub nro: i32,
}

#[derive(Clone, Debug)]
struct Kartta {
    /// Jellyfinin kanava (väliviivaton) → (oma kanava, omistajatili).
    jf: HashMap<String, (Uuid, Uuid)>,
    haettu: Instant,
}

pub struct Tallennus {
    jellyfin: ProxyTrust,
    kartta: Mutex<Option<Kartta>>,
    /// Viimeksi Jellyfinille tarjotun kanavalistan tiiviste ja Jellyfinin oppaan viimeisin päivitys.
    tiiviste: Mutex<Option<String>>,
    paivitetty: Mutex<Option<Instant>>,
}

impl Tallennus {
    pub fn new(cfg: &crate::config::Config) -> Self {
        Self {
            jellyfin: ProxyTrust::new(cfg.jellyfin_url.host_str().map(str::to_string)),
            kartta: Mutex::new(None),
            tiiviste: Mutex::new(None),
            paivitetty: Mutex::new(None),
        }
    }

    /// Onko pyyntö Jellyfin-kontista.
    pub async fn jellyfinilta(&self, peer: std::net::IpAddr) -> bool {
        self.jellyfin.trusts(peer).await
    }

    fn unohda_kartta(&self) {
        *self.kartta.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

pub fn kaytossa(state: &AppState) -> bool {
    state.cfg.livetv.omat_tallennus.is_some()
}

fn norm(id: &str) -> String {
    id.replace('-', "").to_ascii_lowercase()
}

// ------------------------------------------------------------ tallennettavat kanavat

/// Tallennettavat kanavat numeroineen (puuttuva numero annetaan nyt). Järjestys numeron mukaan.
pub async fn tallennettavat(state: &AppState) -> Result<Vec<Kanava>, sqlx::Error> {
    let Some(cfg) = state.cfg.livetv.omat_tallennus.as_ref() else { return Ok(Vec::new()) };
    let rows = sqlx::query(
        r#"select k.id, k.nimi, k.palvelin, k.tallennus_nro, o.avain
             from oma_kanava k join oma_opas o on o.kanava_id = k.id
            where not k.yksityinen and k.toimii is not false
            order by k.created_at, k.id"#,
    )
    .fetch_all(&state.db)
    .await?;
    let mut out: Vec<Kanava> = Vec::new();
    let mut ilman: Vec<Uuid> = Vec::new();
    for r in &rows {
        let palvelin: String = r.try_get("palvelin")?;
        if cfg.estetyt.iter().any(|h| *h == palvelin) || !crate::omat::palvelin_sallittu(state, &palvelin) {
            continue;
        }
        let id: Uuid = r.try_get("id")?;
        let nro: Option<i32> = r.try_get("tallennus_nro")?;
        if nro.is_none() {
            ilman.push(id);
        }
        out.push(Kanava { id, nimi: r.try_get("nimi")?, avain: r.try_get("avain")?, nro: nro.unwrap_or(0) });
    }
    if !ilman.is_empty() {
        let uudet = sqlx::query(
            "update oma_kanava set tallennus_nro = nextval('oma_kanava_tallennus_nro') where id = any($1) and tallennus_nro is null returning id, tallennus_nro",
        )
        .bind(&ilman)
        .fetch_all(&state.db)
        .await?;
        let m: HashMap<Uuid, i32> = uudet.iter().filter_map(|r| Some((r.try_get("id").ok()?, r.try_get("tallennus_nro").ok()?))).collect();
        for k in out.iter_mut().filter(|k| k.nro == 0) {
            if let Some(n) = m.get(&k.id) {
                k.nro = *n;
            }
        }
        out.retain(|k| k.nro > 0);
    }
    out.sort_by_key(|k| k.nro);
    Ok(out)
}

/// M3U:n nimi: ei pilkkuja eikä rivinvaihtoja (`#EXTINF`-rivin rakenne).
fn m3u_nimi(s: &str) -> String {
    s.chars().map(|c| if c.is_control() || c == ',' || c == '"' { ' ' } else { c }).collect::<String>().trim().to_string()
}

pub fn kanavalista(osoite: &url::Url, kanavat: &[Kanava]) -> String {
    let base = osoite.as_str().trim_end_matches('/');
    let mut s = String::from("#EXTM3U\n");
    for k in kanavat {
        let nimi = m3u_nimi(&k.nimi);
        s.push_str(&format!(
            "#EXTINF:-1 tvg-id=\"{}\" tvg-chno=\"{}\" tvg-name=\"{}\" group-title=\"Omat kanavat\",{}\n{}/sisainen/tallennus/{}/index.m3u8\n",
            k.avain,
            k.nro,
            nimi,
            nimi,
            base,
            k.id.simple()
        ));
    }
    s
}

fn kielletty() -> Response {
    (StatusCode::FORBIDDEN, "").into_response()
}

/// `GET /sisainen/tallennus/kanavat.m3u`: Jellyfinin tallennusvirittimen kanavalista (vain Jellyfinille).
pub async fn kanavat_m3u(State(state): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>) -> Response {
    let Some(cfg) = state.cfg.livetv.omat_tallennus.as_ref() else { return (StatusCode::NOT_FOUND, "").into_response() };
    if !state.omat_tallennus.jellyfinilta(peer.ip()).await {
        tracing::warn!(vertainen = %peer.ip(), "omat kanavat: tallennuslistaa pyydettiin muualta kuin Jellyfinistä");
        return kielletty();
    }
    let kanavat = match tallennettavat(&state).await {
        Ok(k) => k,
        Err(e) => {
            tracing::warn!(virhe = %e, "omat kanavat: tallennettavien luku");
            return (StatusCode::SERVICE_UNAVAILABLE, "").into_response();
        }
    };
    let body = kanavalista(&cfg.osoite, &kanavat);
    *state.omat_tallennus.tiiviste.lock().unwrap_or_else(|e| e.into_inner()) = Some(hex::encode(Sha256::digest(body.as_bytes())));
    let mut r = Response::new(Body::from(body));
    r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("audio/x-mpegurl; charset=utf-8"));
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

/// `GET /sisainen/tallennus/{kanava}/index.m3u8`: Jellyfin avaa kanavan → ohjaus läpivientiin
/// tallennuksen allekirjoituksella.
pub async fn kanava(State(state): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, Path(id): Path<String>) -> Response {
    if !kaytossa(&state) {
        return (StatusCode::NOT_FOUND, "").into_response();
    }
    if !state.omat_tallennus.jellyfinilta(peer.ip()).await {
        tracing::warn!(vertainen = %peer.ip(), "omat kanavat: tallennuskanavaa pyydettiin muualta kuin Jellyfinistä");
        return kielletty();
    }
    let Ok(id) = Uuid::try_parse(&id) else { return (StatusCode::NOT_FOUND, "").into_response() };
    let kanavat = match tallennettavat(&state).await {
        Ok(k) => k,
        Err(e) => {
            tracing::warn!(virhe = %e, "omat kanavat: tallennettavien luku");
            return (StatusCode::SERVICE_UNAVAILABLE, "").into_response();
        }
    };
    let Some(k) = kanavat.into_iter().find(|k| k.id == id) else {
        tracing::warn!(kanava = %id, "omat kanavat: tallennus pyysi kanavaa, joka ei ole tallennettava");
        return (StatusCode::NOT_FOUND, "").into_response();
    };
    let osoite: Option<String> = sqlx::query_scalar("select osoite from oma_kanava where id = $1").bind(id).fetch_optional(&state.db).await.ok().flatten();
    let Some(u) = osoite.and_then(|o| url::Url::parse(&o).ok()) else { return (StatusCode::NOT_FOUND, "").into_response() };
    if state.omat.tarkista(&u).is_err() || crate::livetv::passthrough_source(&state, u.as_str()).is_none() {
        tracing::warn!(kanava = %id, "omat kanavat: tallennettavan kanavan lähde ei kelpaa läpivientiin");
        return kielletty();
    }
    let file = u.path_segments().and_then(|mut s| s.next_back()).filter(|f| !f.is_empty()).unwrap_or("playlist.m3u8").to_string();
    let claims = StreamClaims {
        s: Uuid::nil(),
        p: Uuid::nil(),
        i: id.simple().to_string(),
        e: OffsetDateTime::now_utc().unix_timestamp() + TALLENNUS_TTL_SECS,
        u: Some(u.to_string()),
        c: None,
        y: false,
        t: Some(true),
    };
    let osoite = sign_claims(&state, &claims, &format!("ext/{}/{}", id.simple(), file));
    tracing::info!(kanava = %k.nimi, numero = k.nro, "omat kanavat: Jellyfin avasi kanavan tallennettavaksi");
    let mut r = Response::new(Body::empty());
    *r.status_mut() = StatusCode::FOUND;
    if let Ok(v) = HeaderValue::from_str(&osoite) {
        r.headers_mut().insert(header::LOCATION, v);
    }
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

// ------------------------------------------------------------ paras laatu

/// Tallennukselle vain yksi laatu: suurin kaistanleveys enintään 1080p:n kuvalla (ffmpeg valitsisi muuten
/// ensimmäisen, Plutolla 360p). Muut rivit (ääni- ja tekstitysraidat, versio) säilyvät. Mediasoittolista
/// palautetaan sellaisenaan.
pub fn paras_variantti(master: &str) -> String {
    let rivit: Vec<&str> = master.lines().collect();
    let mut variantit: Vec<(usize, usize, u64, Option<u64>)> = Vec::new();
    let mut i = 0;
    while i < rivit.len() {
        let r = rivit[i].trim();
        if let Some(attr) = r.strip_prefix("#EXT-X-STREAM-INF:") {
            let mut j = i + 1;
            while j < rivit.len() && (rivit[j].trim().is_empty() || rivit[j].trim_start().starts_with('#')) {
                j += 1;
            }
            if j < rivit.len() {
                variantit.push((i, j, attribuutti_luku(attr, "BANDWIDTH").unwrap_or(0), korkeus(attr)));
            }
            i = j + 1;
            continue;
        }
        i += 1;
    }
    if variantit.len() < 2 {
        return master.to_string();
    }
    let valittu = variantit
        .iter()
        .filter(|v| v.3.is_none_or(|h| h <= 1080))
        .max_by_key(|v| v.2)
        .or_else(|| variantit.iter().min_by_key(|v| (v.3.unwrap_or(u64::MAX), v.2)))
        .copied()
        .expect("variantteja on");
    let pois: HashSet<usize> = variantit.iter().filter(|v| v.0 != valittu.0).flat_map(|v| [v.0, v.1]).collect();
    let mut out = String::with_capacity(master.len());
    for (n, r) in rivit.iter().enumerate() {
        if pois.contains(&n) || r.trim_start().starts_with("#EXT-X-I-FRAME-STREAM-INF") {
            continue;
        }
        out.push_str(r);
        out.push('\n');
    }
    out
}

fn attribuutti<'a>(attr: &'a str, nimi: &str) -> Option<&'a str> {
    // Lainausmerkkien sisällä voi olla pilkkuja (CODECS="avc1…,mp4a…").
    let mut rest = attr;
    loop {
        let (k, loput) = rest.split_once('=')?;
        let (arvo, seuraava) = if let Some(l) = loput.strip_prefix('"') {
            let (a, s) = l.split_once('"')?;
            (a, s.strip_prefix(',').unwrap_or(s))
        } else {
            loput.split_once(',').unwrap_or((loput, ""))
        };
        if k.trim().eq_ignore_ascii_case(nimi) {
            return Some(arvo);
        }
        if seuraava.is_empty() {
            return None;
        }
        rest = seuraava;
    }
}

fn attribuutti_luku(attr: &str, nimi: &str) -> Option<u64> {
    attribuutti(attr, nimi)?.trim().parse().ok()
}

fn korkeus(attr: &str) -> Option<u64> {
    attribuutti(attr, "RESOLUTION")?.split_once('x')?.1.trim().parse().ok()
}

// ------------------------------------------------------------ Jellyfinin kanavat ↔ omat kanavat

/// Päivittää kartan Jellyfinin kanavalistasta (vain kun tallennus on käytössä) ja palauttaa kaikki tunnetut
/// rivit kannasta. Välimuisti minuutin.
async fn kartta(state: &AppState) -> HashMap<String, (Uuid, Uuid)> {
    if let Some(k) = state.omat_tallennus.kartta.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if k.haettu.elapsed() < KARTTA_TTL {
            return k.jf.clone();
        }
    }
    if kaytossa(state) {
        paivita_kartta(state).await;
    }
    let rows = sqlx::query("select jf_kanava, kanava_id, account_id from oma_tallennus_kanava").fetch_all(&state.db).await.unwrap_or_default();
    let jf: HashMap<String, (Uuid, Uuid)> =
        rows.iter().filter_map(|r| Some((r.try_get::<String, _>("jf_kanava").ok()?, (r.try_get("kanava_id").ok()?, r.try_get("account_id").ok()?)))).collect();
    // Tyhjää karttaa ei pidetä muistissa: Jellyfin lukee kanavalistan vasta oppaan päivityksessä.
    if !jf.is_empty() {
        *state.omat_tallennus.kartta.lock().unwrap_or_else(|e| e.into_inner()) = Some(Kartta { jf: jf.clone(), haettu: Instant::now() });
    }
    jf
}

async fn paivita_kartta(state: &AppState) {
    let q = [("enableImages", "false".to_string()), ("addCurrentProgram", "false".to_string()), ("limit", "1000".to_string())];
    let Ok(list) = state.jf.admin(Method::GET, "/LiveTv/Channels", &q, None).await else { return };
    let mut nrot: Vec<i32> = Vec::new();
    let mut jf_nro: Vec<(String, i32)> = Vec::new();
    for c in list["Items"].as_array().into_iter().flatten() {
        let (Some(id), Some(n)) = (c["Id"].as_str(), c.get("ChannelNumber").or_else(|| c.get("Number")).and_then(Value::as_str)) else { continue };
        if !crate::config::is_tallennus_numero(n) {
            continue;
        }
        let Ok(n) = n.trim().parse::<i32>() else { continue };
        nrot.push(n);
        jf_nro.push((norm(id), n));
    }
    if nrot.is_empty() {
        return;
    }
    let rows = sqlx::query("select id, account_id, tallennus_nro from oma_kanava where tallennus_nro = any($1)")
        .bind(&nrot)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
    let m: HashMap<i32, (Uuid, Uuid)> =
        rows.iter().filter_map(|r| Some((r.try_get("tallennus_nro").ok()?, (r.try_get("id").ok()?, r.try_get("account_id").ok()?)))).collect();
    for (jf, n) in jf_nro {
        let Some((kanava, tili)) = m.get(&n) else { continue };
        if jf.len() != 32 || !jf.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let _ = sqlx::query(
            "insert into oma_tallennus_kanava (jf_kanava, kanava_id, account_id) values ($1, $2, $3)
             on conflict (jf_kanava) do update set kanava_id = excluded.kanava_id, account_id = excluded.account_id
             where oma_tallennus_kanava.kanava_id <> excluded.kanava_id or oma_tallennus_kanava.account_id <> excluded.account_id",
        )
        .bind(&jf)
        .bind(kanava)
        .bind(tili)
        .execute(&state.db)
        .await;
    }
}

/// Oman kanavan Jellyfin-kanava (tallennusvirittimeltä), jos Jellyfin on jo lukenut sen.
pub async fn jf_kanava_omalle(state: &AppState, kanava: Uuid) -> Option<String> {
    let k = kartta(state).await;
    if let Some(jf) = k.iter().find(|(_, (o, _))| *o == kanava).map(|(jf, _)| jf.clone()) {
        return Some(jf);
    }
    state.omat_tallennus.unohda_kartta();
    kartta(state).await.into_iter().find(|(_, (o, _))| *o == kanava).map(|(jf, _)| jf)
}

/// Katsojan rajaus Jellyfinin kanaviin: omien kanavien Jellyfin-kanavat, ja niistä ne, joita katsoja saa nähdä
/// (→ oman kanavan tunniste).
pub struct Rajaus {
    omat: HashSet<String>,
    nakyvat: HashMap<String, Uuid>,
}

impl Rajaus {
    pub fn tyhja() -> Self {
        Self { omat: HashSet::new(), nakyvat: HashMap::new() }
    }

    /// Saako katsoja nähdä tämän Jellyfinin kanavan ajastukset ja tallenteet.
    pub fn sallii(&self, jf_kanava: Option<&str>) -> bool {
        match jf_kanava.map(norm) {
            Some(k) if self.omat.contains(&k) => self.nakyvat.contains_key(&k),
            _ => true,
        }
    }

    /// Oma kanava, jos Jellyfinin kanava on katsojalle näkyvä oma kanava.
    pub fn oma(&self, jf_kanava: Option<&str>) -> Option<Uuid> {
        jf_kanava.map(norm).and_then(|k| self.nakyvat.get(&k).copied())
    }

    /// Oman kanavan Jellyfin-kanava (katsojalle näkyvä).
    pub fn jf_kanava(&self, oma: Uuid) -> Option<String> {
        self.nakyvat.iter().find(|(_, o)| **o == oma).map(|(k, _)| k.clone())
    }

    pub fn on_omia(&self) -> bool {
        !self.omat.is_empty()
    }
}

pub async fn rajaus(state: &AppState, v: &Viewer) -> Rajaus {
    let k = kartta(state).await;
    if k.is_empty() {
        return Rajaus::tyhja();
    }
    let omat: HashSet<String> = k.keys().cloned().collect();
    let mut nakyvat = HashMap::new();
    if crate::omat::saa_katsoa(state, v) && !v.auth.kioski.on() {
        let ids: Vec<Uuid> = k.values().map(|(id, _)| *id).collect::<HashSet<_>>().into_iter().collect();
        let rows = sqlx::query("select id, account_id, (jaettu = 'jaettu' and not yksityinen) as jaettu from oma_kanava where id = any($1)")
            .bind(&ids)
            .fetch_all(&state.db)
            .await
            .unwrap_or_default();
        let nyt: HashMap<Uuid, (Uuid, bool)> =
            rows.iter().filter_map(|r| Some((r.try_get("id").ok()?, (r.try_get("account_id").ok()?, r.try_get("jaettu").ok()?)))).collect();
        let tili = v.auth.account.id;
        for (jf, (kanava, omistaja)) in &k {
            let nakyy = match nyt.get(kanava) {
                Some((omistaja, jaettu)) => *omistaja == tili || *jaettu,
                // Kanava on poistettu: tallenteet näkyvät enää omistajatilin aikuisille.
                None => *omistaja == tili,
            };
            if nakyy {
                nakyvat.insert(jf.clone(), *kanava);
            }
        }
    }
    Rajaus { omat, nakyvat }
}

// ------------------------------------------------------------ ohjelmat ja ajastukset

/// Oman ohjelman tunnisteesta (`oma-<avain>-<unix>`) alku.
pub fn ohjelman_alku(id: &str) -> Option<OffsetDateTime> {
    let (avain, aika) = id.rsplit_once('-')?;
    if !avain.starts_with("oma-") {
        return None;
    }
    OffsetDateTime::from_unix_timestamp(aika.parse().ok()?).ok()
}

/// Tallennettavat kanavat, joilla on kanava Jellyfinissä ja joita katsoja saa katsoa.
pub async fn tallennettavat_katsojalle(state: &AppState, v: &Viewer, r: &Rajaus) -> HashMap<Uuid, String> {
    if !kaytossa(state) || !v.profile.live_tv_manage() {
        return HashMap::new();
    }
    let Ok(kanavat) = tallennettavat(state).await else { return HashMap::new() };
    kanavat.into_iter().filter_map(|k| r.jf_kanava(k.id).map(|jf| (k.id, jf))).collect()
}

/// Merkitsee omien kanavien ohjelmiin `recordable` ja Jellyfinin ajastuksen (`timerId`).
pub async fn merkitse(state: &AppState, v: &Viewer, ohjelmat: &mut [&mut Value]) {
    if ohjelmat.is_empty() || !kaytossa(state) || !v.profile.live_tv_manage() {
        return;
    }
    let r = rajaus(state, v).await;
    let tallennettavat = tallennettavat_katsojalle(state, v, &r).await;
    if tallennettavat.is_empty() {
        return;
    }
    // (oma kanava, alku) → ajastus
    let mut ajastukset: Vec<(Uuid, i64, String, Option<String>)> = Vec::new();
    if let Ok(t) = call(state, v, Method::GET, "/LiveTv/Timers", &[], None).await {
        for x in t["Items"].as_array().into_iter().flatten() {
            let Some(oma) = r.oma(x["ChannelId"].as_str()) else { continue };
            let Some(alku) = x["StartDate"].as_str().and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok()) else { continue };
            if x["Status"].as_str().is_some_and(|s| s == "Cancelled") {
                continue;
            }
            let Some(id) = x["Id"].as_str() else { continue };
            ajastukset.push((oma, alku.unix_timestamp(), id.to_string(), x["SeriesTimerId"].as_str().map(str::to_string)));
        }
    }
    // 1.12.0: katsojan tilin sarjasäännöt (kanava + nimi).
    let saannot = crate::omat_sarjat::saantokartta(state, v).await;
    for p in ohjelmat.iter_mut() {
        if p["own"] != true {
            continue;
        }
        let Some(kanava) = p["channelId"].as_str().and_then(|s| Uuid::try_parse(s).ok()) else { continue };
        if !tallennettavat.contains_key(&kanava) {
            continue;
        }
        p["recordable"] = json!(true);
        if let Some(sid) = p["name"].as_str().and_then(|n| saannot.get(&(kanava, crate::tallenne::avain(n)))) {
            p["seriesTimerId"] = json!(sid);
        }
        let Some(alku) = p["start"].as_str().and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok()).map(|t| t.unix_timestamp()) else { continue };
        if let Some((_, _, id, sarja)) = ajastukset.iter().find(|(o, a, _, _)| *o == kanava && (a - alku).abs() <= ALKU_TOLERANSSI) {
            p["timerId"] = json!(id);
            if sarja.is_some() {
                p["seriesTimerId"] = json!(sarja);
            }
        }
    }
}

/// Oman kanavan ohjelman tallennus: Jellyfinin ohjelma samalta kanavalta samaan aikaan.
pub async fn jf_ohjelma(state: &AppState, v: &Viewer, kanava: &str, ohjelma: &str) -> AppResult<String> {
    if !kaytossa(state) {
        return Err(AppError::NotFound);
    }
    let alku = ohjelman_alku(ohjelma).ok_or_else(|| AppError::BadRequest("tuntematon ohjelma".into()))?;
    let kanava = Uuid::try_parse(kanava).map_err(|_| AppError::BadRequest("kanava puuttuu".into()))?;
    let mut r = rajaus(state, v).await;
    let mut tallennettavat = tallennettavat_katsojalle(state, v, &r).await;
    if !tallennettavat.contains_key(&kanava) {
        // Jellyfin on ehkä juuri lukenut uuden kanavan: kartta uudelleen kerran.
        state.omat_tallennus.unohda_kartta();
        r = rajaus(state, v).await;
        tallennettavat = tallennettavat_katsojalle(state, v, &r).await;
    }
    let Some(jf) = tallennettavat.get(&kanava) else {
        // Kanava ei ole tallennettava tai katsoja ei näe sitä (sama vastaus molemmille).
        return Err(AppError::BadRequest("tätä kanavaa ei voi tallentaa".into()));
    };
    let fmt = |t: OffsetDateTime| t.format(&Rfc3339).unwrap_or_default();
    let q = vec![
        crate::media::uid(v),
        ("channelIds", jf.clone()),
        ("minStartDate", fmt(alku - time::Duration::seconds(ALKU_TOLERANSSI))),
        ("maxStartDate", fmt(alku + time::Duration::seconds(ALKU_TOLERANSSI))),
        // Edellinen ohjelma päättyy alkuun: se rajataan pois päättymisajalla.
        ("minEndDate", fmt(alku + time::Duration::seconds(1))),
        ("sortBy", "StartDate".into()),
        ("enableImages", "false".into()),
        ("enableUserData", "false".into()),
        ("limit", "10".into()),
    ];
    let res = call(state, v, Method::GET, "/LiveTv/Programs", &q, None).await?;
    let paras = res["Items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["ChannelId"].as_str().map(norm).as_deref() == Some(jf.as_str()))
        .filter_map(|p| {
            let a = p["StartDate"].as_str().and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())?;
            Some(((a - alku).whole_seconds().abs(), p["Id"].as_str()?.to_string()))
        })
        .filter(|(d, _)| *d <= ALKU_TOLERANSSI)
        .min_by_key(|(d, _)| *d);
    paras.map(|(_, id)| id).ok_or_else(|| AppError::Conflict("ohjelma ei ole vielä Jellyfinin oppaassa: yritä hetken päästä uudelleen"))
}

// ------------------------------------------------------------ taustatyö

/// Kanavalistan muutos → Jellyfin lukee listan uudelleen (oppaan päivitys), enintään 10 minuutin välein.
pub async fn run(state: AppState) {
    if !kaytossa(&state) {
        return;
    }
    let Some(cfg) = state.cfg.livetv.omat_tallennus.clone() else { return };
    tokio::time::sleep(Duration::from_secs(45)).await;
    loop {
        if let Ok(kanavat) = tallennettavat(&state).await {
            let tiiviste = hex::encode(Sha256::digest(kanavalista(&cfg.osoite, &kanavat).as_bytes()));
            let muuttui = state.omat_tallennus.tiiviste.lock().unwrap_or_else(|e| e.into_inner()).as_deref() != Some(tiiviste.as_str());
            let saa = state.omat_tallennus.paivitetty.lock().unwrap_or_else(|e| e.into_inner()).is_none_or(|t| t.elapsed() >= PAIVITYS_MIN);
            if muuttui && saa && state.jf.status().await.ready {
                match state.jf.run_task("RefreshGuide").await {
                    Ok(()) => {
                        tracing::info!(kanavia = kanavat.len(), "omat kanavat: tallennettavat muuttuivat, Jellyfinin oppaan päivitys käynnistetty");
                        *state.omat_tallennus.paivitetty.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
                        state.omat_tallennus.unohda_kartta();
                    }
                    Err(e) => tracing::warn!(virhe = %e, "omat kanavat: Jellyfinin oppaan päivitys"),
                }
            }
        }
        tokio::time::sleep(TARKISTUSVALI).await;
    }
}

/// Ylläpidon tila (`/api/admin/kanavalahteet` → `tallennus`).
pub async fn admin_json(state: &AppState) -> Value {
    let Some(cfg) = state.cfg.livetv.omat_tallennus.as_ref() else { return json!({ "kaytossa": false }) };
    let kanavat = tallennettavat(state).await.unwrap_or_default();
    let jf = kartta(state).await;
    let jellyfinissa: HashSet<Uuid> = jf.values().map(|(k, _)| *k).collect();
    json!({
        "kaytossa": true,
        "virittimia": cfg.virittimia,
        "estetyt": cfg.estetyt,
        "kanavia": kanavat.len(),
        "jellyfinissa": kanavat.iter().filter(|k| jellyfinissa.contains(&k.id)).count(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLUTO: &str = "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-STREAM-INF:PROGRAM-ID=1,BANDWIDTH=900000,RESOLUTION=640x360,CODECS=\"avc1.4d401e,mp4a.40.2\"\n360p/playlist.m3u8\n#EXT-X-STREAM-INF:PROGRAM-ID=1,BANDWIDTH=4500000,RESOLUTION=1920x1080,CODECS=\"avc1.640028,mp4a.40.2\"\n1080p/playlist.m3u8\n#EXT-X-STREAM-INF:PROGRAM-ID=1,BANDWIDTH=9000000,RESOLUTION=3840x2160\n2160p/playlist.m3u8\n#EXT-X-I-FRAME-STREAM-INF:BANDWIDTH=100000,URI=\"iframe.m3u8\"\n";

    #[test]
    fn paras_alle_1080p() {
        let o = paras_variantti(PLUTO);
        assert!(o.contains("1080p/playlist.m3u8"));
        assert!(!o.contains("360p/playlist.m3u8"));
        assert!(!o.contains("2160p/playlist.m3u8"));
        assert!(!o.contains("I-FRAME"));
        assert!(o.contains("#EXT-X-VERSION:3"));
        assert_eq!(o.matches("#EXT-X-STREAM-INF").count(), 1);
    }

    #[test]
    fn mediasoittolista_ja_yksi_laatu_sellaisenaan() {
        let media = "#EXTM3U\n#EXT-X-TARGETDURATION:6\n#EXTINF:6,\nseg1.ts\n";
        assert_eq!(paras_variantti(media), media);
        let yksi = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\na.m3u8\n";
        assert_eq!(paras_variantti(yksi), yksi);
    }

    #[test]
    fn vain_liian_suuria_valitaan_pienin() {
        let m = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=9000000,RESOLUTION=3840x2160\na.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=6000000,RESOLUTION=2560x1440\nb.m3u8\n";
        let o = paras_variantti(m);
        assert!(o.contains("b.m3u8") && !o.contains("a.m3u8"));
    }

    #[test]
    fn attribuutit_lainausmerkeissa() {
        let a = "CODECS=\"avc1.4d401e,mp4a.40.2\",BANDWIDTH=123,RESOLUTION=1280x720";
        assert_eq!(attribuutti_luku(a, "BANDWIDTH"), Some(123));
        assert_eq!(korkeus(a), Some(720));
    }

    #[test]
    fn kanavalista_ja_nimet() {
        let u = url::Url::parse("http://media-ydin:8080").unwrap();
        let id = Uuid::parse_str("0b6f1d38-0f2e-4c1e-9d6d-1d2b3c4d5e6f").unwrap();
        let l = kanavalista(&u, &[Kanava { id, nimi: "Red Bull, TV\n\"x\"".into(), avain: "oma-0123456789abcdef".into(), nro: 10003 }]);
        assert!(l.starts_with("#EXTM3U\n"));
        assert!(l.contains("tvg-id=\"oma-0123456789abcdef\" tvg-chno=\"10003\""));
        assert!(l.contains(",Red Bull  TV  x \n") || l.contains(",Red Bull  TV  x\n"), "{l}");
        assert!(l.contains("http://media-ydin:8080/sisainen/tallennus/0b6f1d380f2e4c1e9d6d1d2b3c4d5e6f/index.m3u8"));
    }

    #[test]
    fn ohjelman_alku_tunnisteesta() {
        let t = ohjelman_alku("oma-0123456789abcdef-1765100000").unwrap();
        assert_eq!(t.unix_timestamp(), 1_765_100_000);
        assert!(ohjelman_alku("abc-123").is_none());
        assert!(ohjelman_alku("oma-x").is_none());
    }

    #[test]
    fn rajaus_sallii_muut_kuin_omat() {
        let mut r = Rajaus::tyhja();
        r.omat.insert("aa".repeat(16));
        r.omat.insert("bb".repeat(16));
        r.nakyvat.insert("bb".repeat(16), Uuid::nil());
        assert!(r.sallii(Some(&"cc".repeat(16))), "Ylen kanava");
        assert!(r.sallii(None));
        assert!(!r.sallii(Some(&"aa".repeat(16))), "toisen tilin oma kanava");
        assert!(r.sallii(Some(&"BB".repeat(16))), "näkyvä oma kanava");
        assert_eq!(r.oma(Some(&"bb".repeat(16))), Some(Uuid::nil()));
    }
}
