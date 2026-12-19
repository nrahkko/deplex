//! Tilastot (beta.22, päätös 31.10.2026, ehdotus `ee985ead`, päätös B).
//!
//! "Olisi kiva jos näkisi mitä katsottu ja millä profiililla ja kuinka monesti. Näkyisi missä on
//! katsottu, ip, laite." Jellyfin näkee kaikki toistot ytimen nimissä, joten ydin kirjaa itse:
//!
//! - **mitä**: kohde (elokuva, jakso, suora kanava, musiikki) Jellyfinin tiedoista
//! - **kuka**: tili ja profiili
//! - **missä**: laite (television nimi, selain ja käyttöjärjestelmä, cast-televisio), kotona vai
//!   kodin ulkopuolella, IP-osoite **vain lyhennettynä** (`198.51.x.x`). Ei paikannusta.
//! - **kuinka kauan**: raporttien välit, kun toisto ei ollut tauolla (enintään 60 s kerrallaan)
//!
//! Säilytys: IP 90 vrk, tapahtumat 12 kk, sen jälkeen kuukausikoosteet. Katselukerta on
//! vähintään minuutin katselu (suora TV: avaus). Vanhempi historia luetaan Jellyfinin
//! katselutiedoista (`/api/admin/tilastot/historia`).
//!
//! Näkyy vain ylläpitäjätilin pääprofiilille (PIN), kuten vikailmoitukset ja toiveet. Asetuksissa on
//! kaikille rivi, joka kertoo tästä.

use std::{
    collections::{HashMap, HashSet},
    net::IpAddr,
    sync::OnceLock,
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, header},
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

use crate::{
    auth::session::{AdminAuth, Viewer},
    error::{AppError, AppResult},
    jellyfin::UserCtx,
    state::AppState,
    toiveet::require_owner,
};

pub const IP_DAYS: i32 = 90;
pub const EVENT_MONTHS: i32 = 12;
/// Katselukerta: vähintään näin monta sekuntia (suora TV: jokainen avaus).
pub const KERTA_S: i32 = 60;
/// Yhden raporttivälin enimmäispituus: pidempi tauko raporteissa ei ole katselua.
const VALI_MAX_S: i32 = 60;

// ------------------------------------------------------------------ apufunktiot

/// IP-osoite lyhennettynä: IPv4 kaksi ensimmäistä tavua (`198.51.x.x`), IPv6 kolme ensimmäistä ryhmää.
pub fn short_ip(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            format!("{}.{}.x.x", o[0], o[1])
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return short_ip(IpAddr::V4(v4));
            }
            let s = v6.segments();
            format!("{:x}:{:x}:{:x}:…", s[0], s[1], s[2])
        }
    }
}

/// Selain ja käyttöjärjestelmä User-Agentista, esim. "Safari, iPhone". Tarkka versio ei kiinnosta.
pub fn browser_name(ua: &str) -> String {
    let browser = if ua.contains("Edg/") {
        "Edge"
    } else if ua.contains("Firefox/") || ua.contains("FxiOS") {
        "Firefox"
    } else if ua.contains("SamsungBrowser") {
        "Samsung Internet"
    } else if ua.contains("Chrome/") || ua.contains("CriOS") {
        "Chrome"
    } else if ua.contains("Safari/") {
        "Safari"
    } else {
        "Selain"
    };
    let os = if ua.contains("iPhone") {
        Some("iPhone")
    } else if ua.contains("iPad") {
        Some("iPad")
    } else if ua.contains("Android") {
        Some("Android")
    } else if ua.contains("Windows") {
        Some("Windows")
    } else if ua.contains("Mac OS X") || ua.contains("Macintosh") {
        Some("macOS")
    } else if ua.contains("CrOS") {
        Some("ChromeOS")
    } else if ua.contains("Linux") {
        Some("Linux")
    } else {
        None
    };
    match os {
        Some(o) => format!("{browser}, {o}"),
        None => browser.to_string(),
    }
}

fn laji_of(jf_type: &str) -> &'static str {
    match jf_type {
        "Movie" => "elokuva",
        "Episode" => "jakso",
        "TvChannel" | "LiveTvChannel" | "Program" => "suora",
        "Audio" | "MusicVideo" => "musiikki",
        _ => "muu",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tapahtuma {
    Alku,
    Kesken,
    Loppu,
}

impl Tapahtuma {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "start" | "/Sessions/Playing" => Some(Self::Alku),
            "progress" | "/Sessions/Playing/Progress" => Some(Self::Kesken),
            "stop" | "/Sessions/Playing/Stopped" => Some(Self::Loppu),
            _ => None,
        }
    }
}

/// Missä katsottiin. Laitteen nimi luetaan vasta taustatehtävässä (istunnon rivi).
#[derive(Debug, Clone)]
enum Laite {
    /// Television sovellus: istunnon laitenimi.
    Tv,
    Selain(String),
    Cast(String),
}

struct Kirjaus {
    account_id: Uuid,
    profile_id: Option<Uuid>,
    profile_name: String,
    session_id: Uuid,
    item_id: String,
    tapahtuma: Tapahtuma,
    kohta_s: Option<i32>,
    tauko: bool,
    laite: Laite,
    koti: bool,
    ip: Option<String>,
    ctx: UserCtx,
}

/// beta.38: selaimen etätoisto. Selain lähettää toiston Chromecastille tai AirPlay-laitteelle,
/// ja raportti kertoo kohteen lajin ("Cast" tai "AirPlay"). Muu arvo hylätään (tilastoihin ei
/// kirjoiteta selaimen antamaa vapaata tekstiä).
pub fn etalaite_nimi(raw: Option<&str>) -> Option<String> {
    match raw.map(str::trim) {
        Some("Cast") => Some("Cast (selaimesta)".into()),
        Some("AirPlay") => Some("AirPlay (selaimesta)".into()),
        _ => None,
    }
}

fn paikka(state: &AppState, v: &Viewer, headers: &HeaderMap, etalaite: Option<&str>) -> (Laite, bool, Option<String>) {
    let laite = if v.auth.is_device() {
        Laite::Tv
    } else if let Some(n) = etalaite_nimi(etalaite) {
        Laite::Cast(n)
    } else {
        Laite::Selain(browser_name(headers.get(header::USER_AGENT).and_then(|h| h.to_str().ok()).unwrap_or("")))
    };
    let koti = crate::modules::kotona_laatuun(headers, &state.cfg.home_networks);
    let ip = crate::modules::real_ip(headers).map(short_ip);
    (laite, koti, ip)
}

/// Toistoraportti (selain, televisio, musiikki). Kirjataan taustalla: raportin vastaus ei odota.
#[allow(clippy::too_many_arguments)]
pub fn kirjaa_toisto(state: &AppState, v: &Viewer, headers: &HeaderMap, event: &str, item_id: &str, position_ticks: Option<i64>, paused: bool, etalaite: Option<&str>) {
    let Some(tapahtuma) = Tapahtuma::parse(event) else { return };
    // 0.9.0: yksityisten kirjastojen katselu ei näy tilastoissa (nimi ja kohde jäisivät ylläpidon näkyviin).
    if v.yksityinen {
        return;
    }
    let (laite, koti, ip) = paikka(state, v, headers, etalaite);
    spawn(
        state,
        Kirjaus {
            account_id: v.auth.account.id,
            profile_id: Some(v.profile.id),
            profile_name: v.profile.name.clone(),
            session_id: v.auth.session.id,
            item_id: item_id.to_string(),
            tapahtuma,
            kohta_s: position_ticks.map(|t| (t.max(0) / 10_000_000).min(i32::MAX as i64) as i32),
            tauko: paused,
            laite,
            koti,
            ip,
            ctx: v.jf.clone(),
        },
    );
}

/// Suoran kanavan avaus: yksi tapahtuma (kesto ei ole tiedossa).
pub fn kirjaa_suora(state: &AppState, v: &Viewer, headers: &HeaderMap, channel_id: &str) {
    // beta.69: Live-tilanne laskee suoran TV:n toiston striimin liikenteestä (live::laske), ei tästä: avattu
    // lähetys voi olla eri kanava kuin pyydetty (tekstitetty rinnakkaiskanava, varakanava), jolloin sama katselu
    // näkyisi alussa kahtena toistona.
    kirjaa_toisto(state, v, headers, "start", channel_id, None, false, None);
}

/// Cast-istunnon raportti (ydin ohjaa television Chromecastia). Televisio on kotona.
#[allow(clippy::too_many_arguments)]
pub fn kirjaa_cast(
    state: &AppState,
    session_id: Uuid,
    account_id: Uuid,
    profile_id: Uuid,
    profile_name: &str,
    device: &str,
    item_id: &str,
    path: &str,
    position_s: f64,
    paused: bool,
    ctx: &UserCtx,
) {
    let Some(tapahtuma) = Tapahtuma::parse(path) else { return };
    let name = state.cfg.cast_devices.iter().find(|d| d.id == device).map(|d| d.name.clone()).unwrap_or_else(|| device.to_string());
    spawn(
        state,
        Kirjaus {
            account_id,
            profile_id: Some(profile_id),
            profile_name: profile_name.to_string(),
            session_id,
            item_id: item_id.to_string(),
            tapahtuma,
            kohta_s: Some(position_s.max(0.0).min(i32::MAX as f64) as i32),
            tauko: paused,
            laite: Laite::Cast(name),
            koti: true,
            ip: None,
            ctx: ctx.clone(),
        },
    );
}

/// Kirjaukset käsitellään yksi kerrallaan saapumisjärjestyksessä: cast lähettää alun ja
/// ensimmäisen väliraportin peräkkäin, ja rinnakkain ne tekisivät kaksi riviä.
static JONO: OnceLock<tokio::sync::mpsc::UnboundedSender<Kirjaus>> = OnceLock::new();

/// Käynnistää kirjausjonon (main). Ilman sitä kirjauksia ei tehdä.
pub fn start(state: AppState) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Kirjaus>();
    if JONO.set(tx).is_err() {
        return;
    }
    tokio::spawn(async move {
        while let Some(k) = rx.recv().await {
            if let Err(e) = kirjaa(&state, k).await {
                tracing::debug!(virhe = %e, "katselun kirjaus");
            }
        }
    });
}

fn spawn(_state: &AppState, k: Kirjaus) {
    if let Some(tx) = JONO.get() {
        let _ = tx.send(k);
    }
}

struct Meta {
    laji: &'static str,
    title: String,
    series_id: Option<String>,
    series_name: Option<String>,
    season: Option<i32>,
    episode: Option<i32>,
}

async fn meta(state: &AppState, ctx: &UserCtx, item_id: &str) -> Meta {
    // beta.27: oma kanava (Jellyfin ei tunne sitä).
    if let Some(nimi) = crate::omat::kanavan_nimi(state, item_id).await {
        return Meta { laji: "suora", title: nimi.chars().take(200).collect(), series_id: None, series_name: None, season: None, episode: None };
    }
    let path = format!("/Items/{item_id}");
    match state.jf.user(ctx, Method::GET, &path, &[("userId", ctx.user_id.clone())], None).await {
        Ok(v) => {
            let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
            let n = |k: &str| v.get(k).and_then(Value::as_i64).and_then(|x| i32::try_from(x).ok());
            Meta {
                laji: laji_of(v.get("Type").and_then(Value::as_str).unwrap_or("")),
                title: s("Name").unwrap_or_else(|| "(nimetön)".into()).chars().take(200).collect(),
                series_id: s("SeriesId").map(|x| x.replace('-', "")),
                series_name: s("SeriesName"),
                season: n("ParentIndexNumber"),
                episode: n("IndexNumber"),
            }
        }
        Err(_) => Meta { laji: "muu", title: "(tuntematon)".into(), series_id: None, series_name: None, season: None, episode: None },
    }
}

async fn laite_nimi(state: &AppState, k: &Kirjaus) -> (&'static str, String) {
    match &k.laite {
        Laite::Selain(n) => ("selain", n.clone()),
        Laite::Cast(n) => ("cast", n.clone()),
        Laite::Tv => {
            let name: Option<String> = sqlx::query_scalar("select device_name from session where id = $1")
                .bind(k.session_id)
                .fetch_optional(&state.db)
                .await
                .ok()
                .flatten()
                .flatten();
            ("tv", name.unwrap_or_else(|| "Televisio".into()))
        }
    }
}

async fn insert(state: &AppState, k: &Kirjaus) -> sqlx::Result<()> {
    let m = meta(state, &k.ctx, &k.item_id).await;
    let (laite_laji, laite) = laite_nimi(state, k).await;
    // Suora TV: kesto ei ole tiedossa, joten avaus on valmis tapahtuma.
    let valmis = m.laji == "suora";
    sqlx::query(
        r#"insert into katselu (account_id, profile_id, profile_name, session_id, item_id, laji, title, series_id, series_name,
                                season, episode, laite_laji, laite, koti, ip, tauko, kohta_s, ended_at)
           values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, case when $18 then now() end)"#,
    )
    .bind(k.account_id)
    .bind(k.profile_id)
    .bind(&k.profile_name)
    .bind(k.session_id)
    .bind(&k.item_id)
    .bind(m.laji)
    .bind(&m.title)
    .bind(&m.series_id)
    .bind(&m.series_name)
    .bind(m.season)
    .bind(m.episode)
    .bind(laite_laji)
    .bind(&laite)
    .bind(k.koti)
    .bind(&k.ip)
    .bind(k.tauko)
    .bind(k.kohta_s)
    .bind(valmis)
    .execute(&state.db)
    .await?;
    Ok(())
}

async fn kirjaa(state: &AppState, k: Kirjaus) -> sqlx::Result<()> {
    // 1.4 (P1 A): "Älä kerää katseludataa" = profiilin katseluja ei kirjata (ei uutta riviä eikä päivityksiä).
    if let Some(p) = k.profile_id
        && !crate::yksityisyys::keruu_sallittu(&state.db, p).await
    {
        return Ok(());
    }
    if k.tapahtuma == Tapahtuma::Alku {
        // Saman istunnon edellinen avoin katselu samasta kohteesta päättyy (esim. uusi alku ilman loppua).
        sqlx::query("update katselu set ended_at = last_at where session_id = $1 and item_id = $2 and ended_at is null")
            .bind(k.session_id)
            .bind(&k.item_id)
            .execute(&state.db)
            .await?;
        return insert(state, &k).await;
    }
    // beta.38: selaimen etätoisto alkaa yleensä kesken katselun (alku puhelimessa, sitten laite).
    // Väliraportti, jossa on lähetyskohde, siirtää rivin cast-laitteelle; takaisin ei siirretä.
    let etalaite = match &k.laite {
        Laite::Cast(n) => Some(n.as_str()),
        _ => None,
    };
    let n = sqlx::query(
        r#"update katselu set
               katsottu_s = katsottu_s + case when tauko then 0
                                               else least(greatest(extract(epoch from now() - last_at), 0), $6)::int end,
               tauko = $3,
               last_at = now(),
               kohta_s = coalesce($4, kohta_s),
               ended_at = case when $5 then now() end,
               laite_laji = case when $7::text is not null and laite_laji = 'selain' then 'cast' else laite_laji end,
               laite = case when $7::text is not null and laite_laji = 'selain' then $7 else laite end
            where id = (select id from katselu
                         where session_id = $1 and item_id = $2 and ended_at is null and last_at > now() - interval '6 hours'
                         order by started_at desc limit 1)"#,
    )
    .bind(k.session_id)
    .bind(&k.item_id)
    .bind(k.tauko)
    .bind(k.kohta_s)
    .bind(k.tapahtuma == Tapahtuma::Loppu)
    .bind(VALI_MAX_S)
    .bind(etalaite)
    .execute(&state.db)
    .await?
    .rows_affected();
    if n == 0 && k.tapahtuma == Tapahtuma::Kesken {
        // Alkuraportti puuttui (esim. ytimen uudelleenkäynnistys kesken katselun): aloitetaan tästä.
        insert(state, &k).await?;
    }
    Ok(())
}

// ------------------------------------------------------------------ säilytys

/// Taustatehtävä kerran vuorokaudessa: IP-osoitteet pois 90 vrk:n jälkeen, yli 12 kk vanhat
/// tapahtumat kuukausikoosteiksi. Myös hylätyt (yli 6 h ilman raporttia) katselut päätetään.
pub async fn run(state: AppState) {
    // Kehitystilassa testi voi ajaa siivouksen heti (DEPLEX_STATS_CLEANUP_DELAY_S).
    let delay = if state.cfg.dev_mode {
        crate::config::env("DEPLEX_STATS_CLEANUP_DELAY_S").and_then(|v| v.parse().ok()).unwrap_or(300)
    } else {
        300
    };
    tokio::time::sleep(Duration::from_secs(delay)).await;
    loop {
        match siivoa(&state).await {
            Ok((ip, koosteet, poistettu)) if ip + koosteet + poistettu > 0 => {
                tracing::info!(ip_poistettu = ip, koosteita = koosteet, tapahtumia_poistettu = poistettu, "katseluloki siivottu");
            }
            Ok(_) => {}
            Err(e) => tracing::warn!(virhe = %e, "katselulokin siivous"),
        }
        tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
    }
}

pub async fn siivoa(state: &AppState) -> sqlx::Result<(u64, u64, u64)> {
    let ip = sqlx::query("update katselu set ip = null where ip is not null and started_at < now() - make_interval(days => $1)")
        .bind(IP_DAYS)
        .execute(&state.db)
        .await?
        .rows_affected();
    sqlx::query("update katselu set ended_at = last_at where ended_at is null and last_at < now() - interval '6 hours'")
        .execute(&state.db)
        .await?;
    let mut tx = state.db.begin().await?;
    let raja = "date_trunc('month', now() - make_interval(months => $1))";
    let koosteet = sqlx::query(&format!(
        r#"insert into katselu_kuukausi (kuukausi, account_id, profile_id, profile_name, laji, item_id, title, series_id, series_name,
                                         laite_laji, laite, tapahtumat, kotona, kerrat, sekunnit)
           select date_trunc('month', started_at)::date, account_id, profile_id, profile_name, laji, item_id, min(title), series_id,
                  min(series_name), laite_laji, laite, count(*), count(*) filter (where koti),
                  count(*) filter (where laji = 'suora' or katsottu_s >= {KERTA_S}), sum(katsottu_s)
             from katselu where started_at < {raja}
            group by 1, account_id, profile_id, profile_name, laji, item_id, series_id, laite_laji, laite"#
    ))
    .bind(EVENT_MONTHS)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let poistettu = sqlx::query(&format!("delete from katselu where started_at < {raja}"))
        .bind(EVENT_MONTHS)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    tx.commit().await?;
    Ok((ip, koosteet, poistettu))
}

// ------------------------------------------------------------------ ylläpidon näkymä

#[derive(Deserialize)]
pub struct StatsQuery {
    jakso: Option<String>,
}

fn days_of(jakso: Option<&str>) -> AppResult<Option<i32>> {
    match jakso.unwrap_or("30") {
        "7" => Ok(Some(7)),
        "30" => Ok(Some(30)),
        "365" => Ok(Some(365)),
        "kaikki" => Ok(None),
        _ => Err(AppError::BadRequest("jakso: 7, 30, 365 tai kaikki".into())),
    }
}

fn iso(t: Option<OffsetDateTime>) -> Value {
    t.and_then(|t| t.format(&Rfc3339).ok()).map(Value::String).unwrap_or(Value::Null)
}

/// Yhteinen lähde: tapahtumat jaksolta ja (vain "kaikki") kuukausikoosteet.
fn source() -> String {
    format!(
        r#"with t as (
             select coalesce(series_id, item_id) as kohde, coalesce(series_name, title) as otsikko,
                    case when laji = 'jakso' then 'sarja' else laji end as laji, profile_name, account_id, laite, laite_laji,
                    case when laji = 'suora' or katsottu_s >= {KERTA_S} then 1 else 0 end as kerrat,
                    katsottu_s::bigint as sekunnit, case when koti then 1 else 0 end as kotona, 1 as tapahtumat,
                    started_at as viimeksi
               from katselu where ($1::int is null or started_at > now() - make_interval(days => $1))
                and {JULKISET}
             union all
             select coalesce(series_id, item_id), coalesce(series_name, title),
                    case when laji = 'jakso' then 'sarja' else laji end, profile_name, account_id, laite, laite_laji,
                    kerrat, sekunnit, kotona, tapahtumat, kuukausi::timestamptz
               from katselu_kuukausi where $1::int is null and {JULKISET}
           )"#
    )
}

/// 1.4 (P1 A): profiilit, joiden keruu on pois, eivät näy tilastoissa (eivät myöskään aiemmin kirjatut katselut).
const JULKISET: &str = "(profile_id is null or profile_id not in (select profile_id from yksityisyys where keruu_pois))";

/// `GET /api/admin/tilastot?jakso=7|30|365|kaikki`
pub async fn stats(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Query(q): Query<StatsQuery>) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let days = days_of(q.jakso.as_deref())?;
    let src = source();

    let s = sqlx::query(&format!(
        r#"{src} select coalesce(sum(kerrat) filter (where laji <> 'musiikki'), 0)::bigint as kerrat,
                        coalesce(sum(sekunnit) filter (where laji <> 'musiikki'), 0)::bigint as sekunnit,
                        count(distinct kohde) filter (where laji <> 'musiikki' and kerrat > 0) as kohteita,
                        count(distinct profile_name) filter (where kerrat > 0) as profiileja,
                        coalesce(sum(kerrat) filter (where laji = 'musiikki'), 0)::bigint as musiikki
                   from t"#
    ))
    .bind(days)
    .fetch_one(&state.db)
    .await?;
    let yhteenveto = json!({
        "kerrat": s.try_get::<i64, _>("kerrat")?,
        "sekunnit": s.try_get::<i64, _>("sekunnit")?,
        "kohteita": s.try_get::<i64, _>("kohteita")?,
        "profiileja": s.try_get::<i64, _>("profiileja")?,
        "musiikki": s.try_get::<i64, _>("musiikki")?,
    });

    let rows = sqlx::query(&format!(
        r#"{src} select kohde, min(otsikko) as otsikko, laji, sum(kerrat)::bigint as kerrat, sum(sekunnit)::bigint as sekunnit,
                        array_agg(distinct profile_name order by profile_name) as profiilit, max(viimeksi) as viimeksi
                   from t where laji in ('elokuva', 'sarja', 'suora')
                  group by kohde, laji having sum(kerrat) > 0
                  order by 4 desc, 5 desc, 2 limit 20"#
    ))
    .bind(days)
    .fetch_all(&state.db)
    .await?;
    let mut top = Vec::new();
    for r in &rows {
        let laji: String = r.try_get("laji")?;
        let kohde: String = r.try_get("kohde")?;
        top.push(json!({
            "otsikko": r.try_get::<String, _>("otsikko")?,
            "laji": laji,
            // Elokuvan ja sarjan sivu Mediassa; kanavalla ei omaa sivua.
            "itemId": if laji == "suora" { Value::Null } else { Value::String(kohde) },
            "kerrat": r.try_get::<i64, _>("kerrat")?,
            "sekunnit": r.try_get::<i64, _>("sekunnit")?,
            "profiilit": r.try_get::<Vec<String>, _>("profiilit")?,
            "viimeksi": iso(r.try_get("viimeksi")?),
        }));
    }

    let rows = sqlx::query(&format!(
        r#"{src} select t.profile_name, coalesce(a.display_name, '–') as tili,
                        sum(kerrat) filter (where laji <> 'musiikki')::bigint as kerrat,
                        coalesce(sum(sekunnit) filter (where laji <> 'musiikki'), 0)::bigint as sekunnit,
                        sum(kerrat) filter (where laji = 'musiikki')::bigint as musiikki, max(viimeksi) as viimeksi
                   from t left join account a on a.id = t.account_id
                  group by t.profile_name, a.display_name
                  order by 3 desc nulls last, 4 desc"#
    ))
    .bind(days)
    .fetch_all(&state.db)
    .await?;
    let mut profiilit = Vec::new();
    for r in &rows {
        profiilit.push(json!({
            "profiili": r.try_get::<String, _>("profile_name")?,
            "tili": r.try_get::<String, _>("tili")?,
            "kerrat": r.try_get::<Option<i64>, _>("kerrat")?.unwrap_or(0),
            "sekunnit": r.try_get::<i64, _>("sekunnit")?,
            "musiikki": r.try_get::<Option<i64>, _>("musiikki")?.unwrap_or(0),
            "viimeksi": iso(r.try_get("viimeksi")?),
        }));
    }

    let rows = sqlx::query(&format!(
        r#"{src} select laite, laite_laji, sum(tapahtumat)::bigint as tapahtumat, sum(kotona)::bigint as kotona,
                        sum(kerrat)::bigint as kerrat, sum(sekunnit)::bigint as sekunnit, max(viimeksi) as viimeksi
                   from t group by laite, laite_laji order by 6 desc, 3 desc"#
    ))
    .bind(days)
    .fetch_all(&state.db)
    .await?;
    let mut laitteet = Vec::new();
    for r in &rows {
        let tapahtumat: i64 = r.try_get("tapahtumat")?;
        let kotona: i64 = r.try_get("kotona")?;
        laitteet.push(json!({
            "laite": r.try_get::<String, _>("laite")?,
            "laji": r.try_get::<String, _>("laite_laji")?,
            "kerrat": r.try_get::<i64, _>("kerrat")?,
            "sekunnit": r.try_get::<i64, _>("sekunnit")?,
            "kotona": kotona,
            "ulkona": tapahtumat - kotona,
            "viimeksi": iso(r.try_get("viimeksi")?),
        }));
    }

    let rows = sqlx::query(
        r#"select k.started_at, k.profile_name, coalesce(a.display_name, '–') as tili, k.laji, k.title, k.series_name,
                  k.season, k.episode, k.item_id, k.series_id, k.laite, k.laite_laji, k.koti, k.ip, k.katsottu_s,
                  k.ended_at is null and k.last_at > now() - interval '2 minutes' as nyt
             from katselu k left join account a on a.id = k.account_id
            where ($1::int is null or k.started_at > now() - make_interval(days => $1))
              and (k.profile_id is null or k.profile_id not in (select profile_id from yksityisyys where keruu_pois))
            order by k.started_at desc limit 100"#,
    )
    .bind(days)
    .fetch_all(&state.db)
    .await?;
    let mut aikajana = Vec::new();
    for r in &rows {
        let laji: String = r.try_get("laji")?;
        let series: Option<String> = r.try_get("series_name")?;
        let (season, episode): (Option<i32>, Option<i32>) = (r.try_get("season")?, r.try_get("episode")?);
        let title: String = r.try_get("title")?;
        let item: String = r.try_get("item_id")?;
        let link = match laji.as_str() {
            "elokuva" | "jakso" => Some(item),
            _ => None,
        };
        aikajana.push(json!({
            "aika": iso(r.try_get("started_at")?),
            "profiili": r.try_get::<String, _>("profile_name")?,
            "tili": r.try_get::<String, _>("tili")?,
            "laji": laji,
            "otsikko": series.clone().unwrap_or_else(|| title.clone()),
            "tarkenne": series.map(|_| match (season, episode) {
                (Some(s), Some(e)) => format!("K{s} J{e} · {title}"),
                _ => title.clone(),
            }),
            "itemId": link,
            "laite": r.try_get::<String, _>("laite")?,
            "laiteLaji": r.try_get::<String, _>("laite_laji")?,
            "koti": r.try_get::<bool, _>("koti")?,
            "ip": r.try_get::<Option<String>, _>("ip")?,
            "sekunnit": r.try_get::<i32, _>("katsottu_s")?,
            "nyt": r.try_get::<bool, _>("nyt")?,
        }));
    }

    let alkaen: Option<OffsetDateTime> = sqlx::query_scalar("select min(started_at) from katselu").fetch_one(&state.db).await?;
    // 1.4: montako profiilia on kytkenyt keruun pois (ei nimiä: ylläpitäjä näkee vain, että tilastoista puuttuu jotain).
    let piilotettuja: i64 = sqlx::query_scalar("select count(*) from yksityisyys where keruu_pois").fetch_one(&state.db).await?;
    Ok(Json(json!({
        "jakso": days.map(|d| d.to_string()).unwrap_or_else(|| "kaikki".into()),
        "yhteenveto": yhteenveto,
        "katsotuimmat": top,
        "profiilit": profiilit,
        "laitteet": laitteet,
        "aikajana": aikajana,
        "tallennus": { "alkaen": iso(alkaen), "ipPaivaa": IP_DAYS, "tapahtumiaKk": EVENT_MONTHS, "kertaSekuntia": KERTA_S, "keruuPois": piilotettuja },
    })))
}

// ------------------------------------------------------------------ Jellyfinin historia

type Cache = tokio::sync::Mutex<Option<(Instant, Value)>>;

fn history_cache() -> &'static Cache {
    static C: OnceLock<Cache> = OnceLock::new();
    C.get_or_init(|| tokio::sync::Mutex::new(None))
}

const HISTORY_TTL: Duration = Duration::from_secs(600);

/// 1.4: yksityisyysasetuksen muutos tai katseludatan poisto näkyy Jellyfin-historiassa heti.
pub async fn unohda_historia() {
    *history_cache().lock().await = None;
}

/// `GET /api/admin/tilastot/historia`: Jellyfinin katselutiedot profiileittain (katsottu, kerrat,
/// viimeksi), myös ajalta ennen tilastointia. Ei laitetta eikä paikkaa. Välimuisti 10 min.
pub async fn history(State(state): State<AppState>, AdminAuth(auth): AdminAuth) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let mut cache = history_cache().lock().await;
    if let Some((at, v)) = cache.as_ref()
        && at.elapsed() < HISTORY_TTL
    {
        return Ok(Json(v.clone()));
    }
    // 1.4 (P1 A): profiilit, joiden keruu on pois, jäävät pois; nollauksen (Poista katseludata) jälkeen näkyvät vain
    // sen jälkeen toistetut.
    let rows = sqlx::query(
        r#"select p.name, p.jf_user_id, a.display_name, y.nollattu
             from profile p join account a on a.id = p.account_id left join yksityisyys y on y.profile_id = p.id
            where p.jf_user_id is not null and not coalesce(y.keruu_pois, false)
            order by a.display_name, case p.kind when 'owner' then 0 else 1 end, p.name"#,
    )
    .fetch_all(&state.db)
    .await?;
    let mut profiilit = Vec::new();
    // Kohde (elokuva tai sarja) → otsikko, laji, kerrat, profiilit
    let mut top: HashMap<String, (String, &'static str, i64, HashSet<String>)> = HashMap::new();
    for r in &rows {
        let name: String = r.try_get("name")?;
        let jf_user: String = r.try_get("jf_user_id")?;
        let tili: String = r.try_get("display_name")?;
        let nollattu: Option<OffsetDateTime> = r.try_get("nollattu")?;
        let q = [
            ("userId", jf_user),
            ("recursive", "true".to_string()),
            ("includeItemTypes", "Movie,Episode".to_string()),
            ("isPlayed", "true".to_string()),
            ("enableUserData", "true".to_string()),
            ("enableImages", "false".to_string()),
            ("sortBy", "DatePlayed".to_string()),
            ("sortOrder", "Descending".to_string()),
            ("limit", "3000".to_string()),
        ];
        let items = match state.jf.admin(Method::GET, "/Items", &q, None).await {
            Ok(v) => v.get("Items").and_then(Value::as_array).cloned().unwrap_or_default(),
            Err(e) => {
                tracing::debug!(virhe = %e, "tilastot: Jellyfinin historia");
                continue;
            }
        };
        let (mut elokuvia, mut jaksoja) = (0i64, 0i64);
        let mut viimeksi: Option<(String, String)> = None;
        for i in &items {
            let ty = i.get("Type").and_then(Value::as_str).unwrap_or("");
            let ud = i.get("UserData");
            let count = ud.and_then(|u| u.get("PlayCount")).and_then(Value::as_i64).unwrap_or(0).max(1);
            let last = ud.and_then(|u| u.get("LastPlayedDate")).and_then(Value::as_str).map(str::to_string);
            if let Some(raja) = nollattu
                && last.as_deref().and_then(|l| OffsetDateTime::parse(l, &Rfc3339).ok()).is_none_or(|l| l < raja)
            {
                continue;
            }
            let (key, title, laji) = if ty == "Episode" {
                jaksoja += 1;
                (
                    i.get("SeriesId").and_then(Value::as_str).unwrap_or("").replace('-', ""),
                    i.get("SeriesName").and_then(Value::as_str).unwrap_or("").to_string(),
                    "sarja",
                )
            } else {
                elokuvia += 1;
                (
                    i.get("Id").and_then(Value::as_str).unwrap_or("").replace('-', ""),
                    i.get("Name").and_then(Value::as_str).unwrap_or("").to_string(),
                    "elokuva",
                )
            };
            if let Some(l) = last
                && viimeksi.as_ref().is_none_or(|(t, _)| l > *t)
            {
                viimeksi = Some((l, title.clone()));
            }
            if key.is_empty() {
                continue;
            }
            let e = top.entry(key).or_insert_with(|| (title, laji, 0, HashSet::new()));
            e.2 += count;
            e.3.insert(name.clone());
        }
        profiilit.push(json!({
            "profiili": name,
            "tili": tili,
            "elokuvia": elokuvia,
            "jaksoja": jaksoja,
            "viimeksi": viimeksi.as_ref().map(|(t, _)| t.clone()),
            "viimeisin": viimeksi.map(|(_, n)| n),
        }));
    }
    let mut list: Vec<_> = top.into_iter().collect();
    list.sort_by(|a, b| b.1.2.cmp(&a.1.2).then(b.1.3.len().cmp(&a.1.3.len())).then(a.1.0.cmp(&b.1.0)));
    let katsotuimmat: Vec<Value> = list
        .into_iter()
        .take(20)
        .map(|(id, (otsikko, laji, kerrat, profiilit))| {
            let mut p: Vec<String> = profiilit.into_iter().collect();
            p.sort();
            json!({ "itemId": id, "otsikko": otsikko, "laji": laji, "kerrat": kerrat, "profiilit": p })
        })
        .collect();
    let piilotettuja: i64 = sqlx::query_scalar("select count(*) from yksityisyys where keruu_pois").fetch_one(&state.db).await?;
    let v = json!({ "profiilit": profiilit, "katsotuimmat": katsotuimmat, "keruuPois": piilotettuja });
    *cache = Some((Instant::now(), v.clone()));
    Ok(Json(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ip_lyhennetaan() {
        assert_eq!(short_ip("198.51.100.34".parse().unwrap()), "198.51.x.x");
        assert_eq!(short_ip("2001:db8:1234:5678::1".parse().unwrap()), "2001:db8:1234:…");
        assert_eq!(short_ip("::ffff:10.20.0.10".parse().unwrap()), "10.20.x.x");
    }

    #[test]
    fn selaimen_nimi() {
        let iphone = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";
        assert_eq!(browser_name(iphone), "Safari, iPhone");
    }

    #[test]
    fn etalaite_vain_tunnetut() {
        // beta.38: selaimen etätoisto kirjataan cast-laitteeksi; vapaa teksti ei kelpaa.
        assert_eq!(etalaite_nimi(Some("Cast")).as_deref(), Some("Cast (selaimesta)"));
        assert_eq!(etalaite_nimi(Some(" AirPlay ")).as_deref(), Some("AirPlay (selaimesta)"));
        assert_eq!(etalaite_nimi(Some("<script>")), None);
        assert_eq!(etalaite_nimi(None), None);
        let win = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36 Edg/130.0";
        assert_eq!(browser_name(win), "Edge, Windows");
        assert_eq!(browser_name("Mozilla/5.0 (X11; Linux x86_64; rv:131.0) Gecko/20100101 Firefox/131.0"), "Firefox, Linux");
        assert_eq!(browser_name("Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 Chrome/130.0 Mobile Safari/537.36"), "Chrome, Android");
        assert_eq!(browser_name(""), "Selain");
    }

    #[test]
    fn tapahtumat_ja_lajit() {
        assert_eq!(Tapahtuma::parse("start"), Some(Tapahtuma::Alku));
        assert_eq!(Tapahtuma::parse("/Sessions/Playing/Progress"), Some(Tapahtuma::Kesken));
        assert_eq!(Tapahtuma::parse("stop"), Some(Tapahtuma::Loppu));
        assert_eq!(Tapahtuma::parse("x"), None);
        assert_eq!(laji_of("Episode"), "jakso");
        assert_eq!(laji_of("TvChannel"), "suora");
        assert_eq!(laji_of("Audio"), "musiikki");
        assert!(days_of(Some("14")).is_err());
        assert_eq!(days_of(None).unwrap(), Some(30));
        assert_eq!(days_of(Some("kaikki")).unwrap(), None);
    }
}
