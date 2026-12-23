//! Live-tilanne (beta.69, päätös 1.12.2026): "live tieto kohta jossa näkee paljonko media toistetaan sillä
//! hetkellä, paljonko dataa kulkee ja onko joku online. Ei tartte olla tietoa kuka katsoo ja mitä."
//!
//! Ydin näkee toiston kahta kautta: toistoraportit (selain, televisiot, puhelin, cast, musiikki) ja striimit,
//! jotka kulkevat sen läpi (`/stream/…`: elokuvat, sarjat, musiikki, suora TV, tekstitykset).
//!
//! - **Toistot nyt:** raportti alle 35 s sitten. Tauolla oleva soitin ei raportoi, joten tauko näkyy
//!   10 min tauko-raportista. Suora TV (ei jatkuvia raportteja): striimissä liikennettä alle 20 s sitten.
//!   Muunnetut (Transcode) erikseen. Lataukset puhelimeen eivät ole toistoja; niiden tavut ovat datavirtaa.
//! - **Käyttäjät paikalla:** tilit, joilla on ollut kirjautunut pyyntö viiden minuutin sisällä. Laitteet =
//!   istunnot samalla ehdolla (selain, televisio, puhelin).
//! - **Datavirta:** striimien tavut asiakkaille, kotiverkko ja mesh erikseen internetistä.
//!
//! Kymmenen sekunnin näytteet pysyvät muistissa tunnin (live-käyrä). Minuuttikoosteet tallennetaan tauluun
//! `live_minuutti` (35 vrk) ja päiväkoosteet tauluun `live_paiva` (400 vrk). **Vain määriä:** ei tilejä,
//! profiileja, laitteita, kohteita eikä osoitteita. Muistissa on istunnon ja kohteen tunnisteet toistojen
//! laskemiseksi; niitä ei anneta rajapinnasta ulos eikä kirjoiteta tietokantaan.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Mutex, MutexGuard, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{Query, State},
};
use bytes::Bytes;
use futures_util::{Stream, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

use crate::{
    auth::session::AdminAuth,
    error::{AppError, AppResult},
    playback::normalize_id,
    state::AppState,
    tilastot::Tapahtuma,
    toiveet::require_owner,
};

/// Näyteväli (s) ja muistissa pidettävä historia (tunti).
pub const NAYTEVALI_S: u64 = 10;
const NAYTTEITA: usize = 360;
/// Toisto on käynnissä, jos raportista on alle tämän (soittimet raportoivat 10 s välein).
const RAPORTTI_TUORE: Duration = Duration::from_secs(35);
/// Tauolla oleva soitin ei raportoi: tauko näkyy näin kauan tauko-raportista.
const TAUKO_NAKYY: Duration = Duration::from_secs(600);
/// Raportiton toisto (suora TV): striimissä liikennettä alle tämän.
const DATA_TUORE: Duration = Duration::from_secs(20);
/// Pysäytyksen jälkeinen striimin jälkiliikenne ei herätä toistoa (vain pidempi liikenne).
const LOPETUS_HILJAA: Duration = Duration::from_secs(30);
/// Käyttäjä ja laite ovat paikalla, jos kirjautunut pyyntö on alle viiden minuutin takaa.
const PAIKALLA: Duration = Duration::from_secs(300);
/// Muistista poistetaan merkinnät, joihin ei ole tullut mitään näin pitkään aikaan.
const POISTO: Duration = Duration::from_secs(900);
/// Säilytys: minuuttikoosteet 35 vrk, päiväkoosteet 400 vrk.
const MINUUTIT_PV: i32 = 35;
const PAIVAT_PV: i32 = 400;

/// Päivien raja paikallisessa ajassa (kontin `TZ`, Mediassa Europe/Helsinki).
pub fn aikavyohyke() -> &'static str {
    static TZ: OnceLock<String> = OnceLock::new();
    TZ.get_or_init(|| std::env::var("TZ").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "Europe/Helsinki".into()))
}

#[derive(Default)]
pub struct Live {
    koti: AtomicU64,
    ulos: AtomicU64,
    tila: Mutex<Tila>,
}

#[derive(Default)]
struct Tila {
    toistot: HashMap<(Uuid, String), Toisto>,
    tilit: HashMap<Uuid, Instant>,
    istunnot: HashMap<Uuid, Instant>,
    /// Tänään paikalla olleet tilit. Vain määrä tallennetaan; joukko nollautuu päivän vaihtuessa.
    paivan_tilit: HashSet<Uuid>,
    naytteet: VecDeque<Nayte>,
    kertyma: Kertyma,
}

#[derive(Debug, Default, Clone)]
struct Toisto {
    raportti: Option<Instant>,
    data: Option<Instant>,
    tauolla: bool,
    muunnos: bool,
    lopetettu: Option<Instant>,
}

/// Hetken tilanne (10 s näyte). Datavirta kbit/s.
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Nayte {
    pub t: i64,
    pub toistot: u32,
    pub tauolla: u32,
    pub muunnokset: u32,
    pub kayttajat: u32,
    pub laitteet: u32,
    pub koti_kbps: u32,
    pub ulos_kbps: u32,
}

/// Kuluvan minuutin kooste: kirjoitetaan tietokantaan, kun minuutti vaihtuu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Kertyma {
    /// unix-aika / 60
    minuutti: i64,
    toistot: u32,
    tauolla: u32,
    muunnokset: u32,
    kayttajat: u32,
    laitteet: u32,
    tavut_koti: u64,
    tavut_ulos: u64,
    huippu_kbps: u32,
    toisto_s: u32,
    naytteita: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Luokka {
    Toistossa { muunnos: bool },
    Tauolla,
    /// Ei näy nyt, mutta merkintä pidetään (esim. juuri pysäytetty).
    Ei,
    /// Poistetaan muistista.
    Vanha,
}

fn ika(nyt: Instant, x: Option<Instant>) -> Option<Duration> {
    x.map(|i| nyt.saturating_duration_since(i))
}

/// Toiston tila hetkellä `nyt` raporttien ja striimin liikenteen perusteella.
fn luokittele(t: &Toisto, nyt: Instant) -> Luokka {
    let (raportti, data) = (ika(nyt, t.raportti), ika(nyt, t.data));
    if let Some(l) = ika(nyt, t.lopetettu) {
        return if l > POISTO { Luokka::Vanha } else { Luokka::Ei };
    }
    // Tauko-raportti on luotettava: jatko lähettää raportin 10 s:ssa (myös puskurin täyttö tauolla ohitetaan).
    if t.tauolla && raportti.is_some_and(|r| r < TAUKO_NAKYY) {
        return Luokka::Tauolla;
    }
    let raportoi = raportti.is_some_and(|r| r < RAPORTTI_TUORE);
    if raportoi || data.is_some_and(|d| d < DATA_TUORE) {
        return Luokka::Toistossa { muunnos: t.muunnos && raportoi };
    }
    let tuorein = [raportti, data].into_iter().flatten().min();
    if tuorein.is_none_or(|x| x > POISTO) { Luokka::Vanha } else { Luokka::Ei }
}

impl Live {
    fn lukko(&self) -> MutexGuard<'_, Tila> {
        // Paniikki muualla ei saa pysäyttää laskentaa.
        self.tila.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Kirjautunut pyyntö (`Auth`): tili ja istunto ovat paikalla.
    pub fn nahty(&self, tili: Uuid, istunto: Uuid) {
        let nyt = Instant::now();
        let mut t = self.lukko();
        t.tilit.insert(tili, nyt);
        t.istunnot.insert(istunto, nyt);
        t.paivan_tilit.insert(tili);
    }

    /// Toistoraportti (alku, väliraportti, loppu). `muunnos` = Transcode, jos se tiedetään.
    pub fn raportti(&self, istunto: Uuid, kohde: &str, tapahtuma: Tapahtuma, tauolla: bool, muunnos: Option<bool>) {
        let nyt = Instant::now();
        let mut t = self.lukko();
        let e = t.toistot.entry((istunto, normalize_id(kohde))).or_default();
        if tapahtuma == Tapahtuma::Loppu {
            e.lopetettu = Some(nyt);
            e.tauolla = false;
            return;
        }
        e.raportti = Some(nyt);
        e.tauolla = tauolla;
        e.lopetettu = None;
        if let Some(m) = muunnos {
            e.muunnos = m;
        }
    }

    /// Striimin liikennettä: toisto on elossa, vaikka raportteja ei tulisi (suora TV).
    fn kosketa(&self, avain: &(Uuid, String)) {
        let nyt = Instant::now();
        let mut t = self.lukko();
        let e = t.toistot.entry(avain.clone()).or_default();
        e.data = Some(nyt);
        if ika(nyt, e.lopetettu).is_some_and(|l| l > LOPETUS_HILJAA) {
            e.lopetettu = None;
        }
    }

    fn tavut(&self, koti: bool, n: usize) {
        let laskuri = if koti { &self.koti } else { &self.ulos };
        laskuri.fetch_add(n as u64, Ordering::Relaxed);
    }

    /// Kaikki asiakkaille lähetetyt striimitavut tähän mennessä (kotiverkko, internet).
    fn laskurit(&self) -> (u64, u64) {
        (self.koti.load(Ordering::Relaxed), self.ulos.load(Ordering::Relaxed))
    }

    /// 10 s näyte: luokittelee toistot, laskee paikalla olevat ja siivoaa vanhat merkinnät.
    fn nayte(&self, nyt: Instant, unix: i64, koti_kbps: u32, ulos_kbps: u32) -> Nayte {
        let mut t = self.lukko();
        let mut n = Nayte { t: unix, koti_kbps, ulos_kbps, ..Default::default() };
        t.toistot.retain(|_, e| match luokittele(e, nyt) {
            Luokka::Toistossa { muunnos } => {
                n.toistot += 1;
                n.muunnokset += u32::from(muunnos);
                true
            }
            Luokka::Tauolla => {
                n.tauolla += 1;
                true
            }
            Luokka::Ei => true,
            Luokka::Vanha => false,
        });
        t.tilit.retain(|_, v| nyt.saturating_duration_since(*v) < POISTO);
        t.istunnot.retain(|_, v| nyt.saturating_duration_since(*v) < POISTO);
        n.kayttajat = t.tilit.values().filter(|v| nyt.saturating_duration_since(**v) < PAIKALLA).count() as u32;
        n.laitteet = t.istunnot.values().filter(|v| nyt.saturating_duration_since(**v) < PAIKALLA).count() as u32;
        if t.naytteet.len() >= NAYTTEITA {
            t.naytteet.pop_front();
        }
        t.naytteet.push_back(n);
        n
    }

    /// Lisää näytteen kuluvaan minuuttiin. Palauttaa edellisen minuutin koosteen, kun minuutti vaihtui.
    fn kerry(&self, n: &Nayte, koti: u64, ulos: u64, vali_s: u32) -> Option<Kertyma> {
        let mut t = self.lukko();
        kerry(&mut t.kertyma, n, koti, ulos, vali_s)
    }

    /// Rajapinnalle: näytteet ja kuluvan minuutin vielä tallentamaton osuus.
    fn kuva(&self) -> (Vec<Nayte>, Kertyma, u32) {
        let t = self.lukko();
        (t.naytteet.iter().copied().collect(), t.kertyma, t.paivan_tilit.len() as u32)
    }

    fn paivan_kayttajat(&self) -> u32 {
        self.lukko().paivan_tilit.len() as u32
    }

    /// Paikallinen päivä vaihtui: tämän päivän käyttäjät lasketaan alusta.
    fn uusi_paiva(&self) {
        self.lukko().paivan_tilit.clear();
    }
}

fn kerry(k: &mut Kertyma, n: &Nayte, koti: u64, ulos: u64, vali_s: u32) -> Option<Kertyma> {
    let minuutti = n.t.div_euclid(60);
    let valmis = (k.naytteita > 0 && k.minuutti != minuutti).then(|| std::mem::take(k));
    k.minuutti = minuutti;
    k.toistot = k.toistot.max(n.toistot);
    k.tauolla = k.tauolla.max(n.tauolla);
    k.muunnokset = k.muunnokset.max(n.muunnokset);
    k.kayttajat = k.kayttajat.max(n.kayttajat);
    k.laitteet = k.laitteet.max(n.laitteet);
    k.tavut_koti += koti;
    k.tavut_ulos += ulos;
    k.huippu_kbps = k.huippu_kbps.max(n.koti_kbps.saturating_add(n.ulos_kbps));
    k.toisto_s = k.toisto_s.saturating_add(n.toistot.saturating_mul(vali_s));
    k.naytteita += 1;
    valmis
}

/// Striimin runko, joka laskee asiakkaalle lähtevät tavut datavirtaan ja pitää toiston elossa.
/// `toisto = false`: lataus puhelimeen (tavut lasketaan, toistoa ei).
pub fn laske<S, E>(state: &AppState, istunto: Uuid, kohde: &str, koti: bool, toisto: bool, runko: S) -> impl Stream<Item = Result<Bytes, E>> + Send + 'static
where
    S: Stream<Item = Result<Bytes, E>> + Send + 'static,
    E: Send + 'static,
{
    let state = state.clone();
    let avain = (istunto, normalize_id(kohde));
    if toisto {
        state.live.kosketa(&avain);
    }
    let mut kosketettu = Instant::now();
    runko.map(move |osa| {
        if let Ok(b) = &osa {
            state.live.tavut(koti, b.len());
            // Toiston merkintä enintään kerran sekunnissa (lukko), tavut joka palassa.
            if toisto && kosketettu.elapsed() >= Duration::from_secs(1) {
                kosketettu = Instant::now();
                state.live.kosketa(&avain);
            }
        }
        osa
    })
}

// ------------------------------------------------------------------ näytteet ja tallennus

/// Taustatehtävä (main): näyte 10 s välein, minuuttikooste tietokantaan, siivous tunnin välein.
pub async fn run(state: AppState) {
    let mut tz = aikavyohyke().to_string();
    if let Err(e) = sqlx::query("select now() at time zone $1").bind(&tz).execute(&state.db).await {
        tracing::warn!(virhe = %e, aikavyohyke = %tz, "live: tuntematon aikavyöhyke, päivät UTC:nä");
        tz = "UTC".into();
    }
    let mut ajastin = tokio::time::interval(Duration::from_secs(NAYTEVALI_S));
    ajastin.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut edellinen: Option<(Instant, u64, u64)> = None;
    let mut siivottu: Option<Instant> = None;
    let mut paiva: Option<time::Date> = None;
    loop {
        ajastin.tick().await;
        let nyt = Instant::now();
        let unix = OffsetDateTime::now_utc().unix_timestamp();
        let (koti, ulos) = state.live.laskurit();
        let (dk, du, dt) = match edellinen {
            Some((t0, k0, u0)) => (koti.saturating_sub(k0), ulos.saturating_sub(u0), nyt.saturating_duration_since(t0).as_secs_f64()),
            None => (0, 0, 0.0),
        };
        edellinen = Some((nyt, koti, ulos));
        let n = state.live.nayte(nyt, unix, kbps(dk, dt), kbps(du, dt));
        let vali_s = if dt >= 1.0 { dt.round() as u32 } else { 0 };
        if let Some(k) = state.live.kerry(&n, dk, du, vali_s)
            && let Err(e) = tallenna(&state, &k, &tz, &mut paiva).await
        {
            tracing::warn!(virhe = %e, "live: minuutin tallennus epäonnistui");
        }
        if siivottu.is_none_or(|s| s.elapsed() > Duration::from_secs(3600)) {
            siivottu = Some(nyt);
            if let Err(e) = siivoa(&state).await {
                tracing::warn!(virhe = %e, "live: siivous epäonnistui");
            }
        }
    }
}

/// Tavut aikavälillä → kbit/s.
fn kbps(tavut: u64, dt: f64) -> u32 {
    if dt < 1.0 {
        return 0;
    }
    (tavut as f64 * 8.0 / 1000.0 / dt).round().min(f64::from(u32::MAX)) as u32
}

fn i32_(x: u32) -> i32 {
    i32::try_from(x).unwrap_or(i32::MAX)
}

fn i64_(x: u64) -> i64 {
    i64::try_from(x).unwrap_or(i64::MAX)
}

/// Minuuttirivi ja päivärivin päivitys yhdessä tapahtumassa. Päivän vaihtuessa päivän käyttäjät nollataan
/// ennen kirjoitusta, jottei edellisen päivän määrä päädy uuden päivän riville.
async fn tallenna(state: &AppState, k: &Kertyma, tz: &str, paiva: &mut Option<time::Date>) -> sqlx::Result<()> {
    let aika = OffsetDateTime::from_unix_timestamp(k.minuutti * 60).unwrap_or_else(|_| OffsetDateTime::now_utc());
    let tama: time::Date = sqlx::query_scalar("select ($1::timestamptz at time zone $2)::date").bind(aika).bind(tz).fetch_one(&state.db).await?;
    if paiva.is_some_and(|d| d != tama) {
        state.live.uusi_paiva();
    }
    *paiva = Some(tama);
    let paivan = state.live.paivan_kayttajat();
    let mut tx = state.db.begin().await?;
    sqlx::query(
        r#"insert into live_minuutti (aika, toistot, tauolla, muunnokset, kayttajat, laitteet, tavut_koti, tavut_ulos, huippu_kbps, toisto_s)
           values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
           on conflict (aika) do update set
             toistot = greatest(live_minuutti.toistot, excluded.toistot),
             tauolla = greatest(live_minuutti.tauolla, excluded.tauolla),
             muunnokset = greatest(live_minuutti.muunnokset, excluded.muunnokset),
             kayttajat = greatest(live_minuutti.kayttajat, excluded.kayttajat),
             laitteet = greatest(live_minuutti.laitteet, excluded.laitteet),
             tavut_koti = live_minuutti.tavut_koti + excluded.tavut_koti,
             tavut_ulos = live_minuutti.tavut_ulos + excluded.tavut_ulos,
             huippu_kbps = greatest(live_minuutti.huippu_kbps, excluded.huippu_kbps),
             toisto_s = live_minuutti.toisto_s + excluded.toisto_s"#,
    )
    .bind(aika)
    .bind(i32_(k.toistot))
    .bind(i32_(k.tauolla))
    .bind(i32_(k.muunnokset))
    .bind(i32_(k.kayttajat))
    .bind(i32_(k.laitteet))
    .bind(i64_(k.tavut_koti))
    .bind(i64_(k.tavut_ulos))
    .bind(i32_(k.huippu_kbps))
    .bind(i32_(k.toisto_s))
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        r#"insert into live_paiva (paiva, toistot, toistot_aika, tauolla, muunnokset, kayttajat, paivan_kayttajat, laitteet,
                                   tavut_koti, tavut_ulos, huippu_kbps, huippu_kbps_aika, toisto_s, minuutteja)
           values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $3, $12, 1)
           on conflict (paiva) do update set
             toistot_aika = case when excluded.toistot > live_paiva.toistot then excluded.toistot_aika else live_paiva.toistot_aika end,
             toistot = greatest(live_paiva.toistot, excluded.toistot),
             tauolla = greatest(live_paiva.tauolla, excluded.tauolla),
             muunnokset = greatest(live_paiva.muunnokset, excluded.muunnokset),
             kayttajat = greatest(live_paiva.kayttajat, excluded.kayttajat),
             paivan_kayttajat = greatest(live_paiva.paivan_kayttajat, excluded.paivan_kayttajat),
             laitteet = greatest(live_paiva.laitteet, excluded.laitteet),
             tavut_koti = live_paiva.tavut_koti + excluded.tavut_koti,
             tavut_ulos = live_paiva.tavut_ulos + excluded.tavut_ulos,
             huippu_kbps_aika = case when excluded.huippu_kbps > live_paiva.huippu_kbps then excluded.huippu_kbps_aika else live_paiva.huippu_kbps_aika end,
             huippu_kbps = greatest(live_paiva.huippu_kbps, excluded.huippu_kbps),
             toisto_s = live_paiva.toisto_s + excluded.toisto_s,
             minuutteja = live_paiva.minuutteja + 1"#,
    )
    .bind(tama)
    .bind(i32_(k.toistot))
    .bind(aika)
    .bind(i32_(k.tauolla))
    .bind(i32_(k.muunnokset))
    .bind(i32_(k.kayttajat))
    .bind(i32_(paivan))
    .bind(i32_(k.laitteet))
    .bind(i64_(k.tavut_koti))
    .bind(i64_(k.tavut_ulos))
    .bind(i32_(k.huippu_kbps))
    .bind(i32_(k.toisto_s))
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

/// Säilytys: minuuttikoosteet 35 vrk, päiväkoosteet 400 vrk.
pub async fn siivoa(state: &AppState) -> sqlx::Result<(u64, u64)> {
    let m = sqlx::query("delete from live_minuutti where aika < now() - make_interval(days => $1)").bind(MINUUTIT_PV).execute(&state.db).await?;
    let p = sqlx::query("delete from live_paiva where paiva < current_date - $1").bind(PAIVAT_PV).execute(&state.db).await?;
    Ok((m.rows_affected(), p.rows_affected()))
}

// ------------------------------------------------------------------ rajapinta (ylläpitäjän pääprofiili)

fn iso(t: Option<OffsetDateTime>) -> Value {
    t.and_then(|t| t.format(&Rfc3339).ok()).map_or(Value::Null, Value::from)
}

/// `GET /api/admin/live`: tilanne nyt, tunnin näytteet (10 s) ja tämän päivän kertymä.
pub async fn nyt(State(state): State<AppState>, AdminAuth(auth): AdminAuth) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let (naytteet, kesken, paivan_nyt) = state.live.kuva();
    let nyt = naytteet.last().copied().unwrap_or(Nayte { t: OffsetDateTime::now_utc().unix_timestamp(), ..Default::default() });
    let rivi = sqlx::query(
        "select tavut_koti, tavut_ulos, toisto_s::bigint as toisto_s, paivan_kayttajat, toistot, toistot_aika
           from live_paiva where paiva = (now() at time zone $1)::date",
    )
    .bind(aikavyohyke())
    .fetch_optional(&state.db)
    .await?;
    let (koti, ulos, toisto_s, kayttajat, huippu, huippu_aika) = match &rivi {
        Some(r) => (
            r.get::<i64, _>("tavut_koti"),
            r.get::<i64, _>("tavut_ulos"),
            r.get::<i64, _>("toisto_s"),
            r.get::<i32, _>("paivan_kayttajat"),
            r.get::<i32, _>("toistot"),
            r.get::<Option<OffsetDateTime>, _>("toistot_aika"),
        ),
        None => (0, 0, 0, 0, 0, None),
    };
    Ok(Json(json!({
        "nyt": nyt,
        "naytteet": naytteet,
        "valiS": NAYTEVALI_S,
        "tanaan": {
            // Tallennettu päivärivi + kuluvan minuutin osuus (tallennetaan minuutin vaihtuessa).
            "kotiTavut": koti + i64_(kesken.tavut_koti),
            "ulosTavut": ulos + i64_(kesken.tavut_ulos),
            "toistoS": toisto_s + i64::from(kesken.toisto_s),
            "kayttajat": kayttajat.max(i32_(paivan_nyt)),
            "huippuToistot": huippu.max(i32_(kesken.toistot)),
            "huippuToistotAika": iso(huippu_aika),
        }
    })))
}

/// 0.41.0: `GET /api/admin/live/toistotavat` — käynnissä olevien toistojen tapa (suora toisto, uudelleenpaketointi,
/// muunnos), muunnoksen syyt ja tekniset tiedot Jellyfinin istunnoista. Live-näkymän linjan mukaisesti (beta.69) ei kerrota,
/// kuka katsoo eikä mitä: vain laitteen tyyppi, lähteen ja toiston koodekit, bittinopeus ja syyt.
pub async fn toistotavat(State(state): State<AppState>, AdminAuth(auth): AdminAuth) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    Ok(Json(json!({ "toistot": toistot(&state).await? })))
}

/// Käynnissä olevat toistot ilman katsojaa ja nimikettä (Live-näkymä ja tekoälyavustajan `get_playback`).
pub async fn toistot(state: &AppState) -> AppResult<Vec<Value>> {
    let q = [("activeWithinSeconds", "120".to_string())];
    let istunnot = state.jf.admin(axum::http::Method::GET, "/Sessions", &q, None).await.map_err(|e| AppError::Upstream(e.to_string()))?;
    Ok(istunnot.as_array().map(Vec::as_slice).unwrap_or(&[]).iter().filter_map(toistotapa).collect())
}

fn toistotapa(s: &Value) -> Option<Value> {
    let item = s.get("NowPlayingItem")?;
    let tapa = s["PlayState"]["PlayMethod"].as_str().unwrap_or("DirectPlay");
    let virrat = item["MediaStreams"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let video = virrat.iter().find(|v| v["Type"] == "Video");
    let aani_i = s["PlayState"]["AudioStreamIndex"].as_i64();
    let aani = virrat.iter().find(|v| v["Type"] == "Audio" && aani_i.is_none_or(|i| v["Index"].as_i64() == Some(i)));
    let t = &s["TranscodingInfo"];
    Some(json!({
        "tapa": tapa,
        "tauolla": s["PlayState"]["IsPaused"].as_bool().unwrap_or(false),
        "laji": item["MediaType"],
        "laite": s.get("Client"),
        "lahde": {
            "sailio": item.get("Container"),
            "video": video.map(|v| json!({ "koodekki": v["Codec"], "profiili": v["Profile"], "bittisyvyys": v["BitDepth"],
                                             "leveys": v["Width"], "korkeus": v["Height"], "alue": v["VideoRangeType"] })),
            "aani": aani.map(|a| json!({ "koodekki": a["Codec"], "kanavat": a["Channels"] })),
            "bittinopeus": item.pointer("/MediaSources/0/Bitrate").or_else(|| video.and_then(|v| v.get("BitRate"))),
        },
        "muunnos": if t.is_object() { json!({
            "sailio": t["Container"],
            "video": t["VideoCodec"],
            "aani": t["AudioCodec"],
            "kuvaSellaisenaan": t["IsVideoDirect"],
            "aaniSellaisenaan": t["IsAudioDirect"],
            "bittinopeus": t["Bitrate"],
            "laitteisto": t["HardwareAccelerationType"],
            "syyt": t["TranscodeReasons"],
            "eteneminen": t["CompletionPercentage"],
        }) } else { Value::Null },
    }))
}

#[derive(Debug, Deserialize)]
pub struct HistoriaQuery {
    jakso: Option<String>,
}

/// Jakson rivit: 24 h ja 7 vrk minuuttikoosteista (5 min / 1 h välein), 30 vrk ja 12 kk päiväkoosteista.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Jakso {
    Vrk,
    Viikko,
    Kuukausi,
    Vuosi,
}

impl Jakso {
    fn parse(s: Option<&str>) -> AppResult<Self> {
        match s.unwrap_or("24h") {
            "24h" => Ok(Self::Vrk),
            "7d" => Ok(Self::Viikko),
            "30d" => Ok(Self::Kuukausi),
            "12kk" => Ok(Self::Vuosi),
            _ => Err(AppError::BadRequest("jakso 24h, 7d, 30d tai 12kk".into())),
        }
    }

    /// Minuuttirivien jakso ja välin pituus (vain 24 h ja 7 vrk).
    fn minuutit(self) -> Option<(&'static str, &'static str, i64)> {
        match self {
            Self::Vrk => Some(("24 hours", "5 minutes", 300)),
            Self::Viikko => Some(("7 days", "1 hour", 3600)),
            _ => None,
        }
    }

    fn paivia(self) -> i32 {
        match self {
            Self::Vrk => 2,
            Self::Viikko => 7,
            Self::Kuukausi => 30,
            Self::Vuosi => 365,
        }
    }

    /// Vuorokauden tunnit (vilkkain aika) minuuttiriveistä: enintään 30 vrk.
    fn tunnit(self) -> &'static str {
        match self {
            Self::Vrk => "24 hours",
            Self::Viikko => "7 days",
            _ => "30 days",
        }
    }
}

fn rivi_json(r: &sqlx::postgres::PgRow) -> Value {
    json!({
        "t": r.get::<i64, _>("t"),
        "toistot": r.get::<i32, _>("toistot"),
        "tauolla": r.get::<i32, _>("tauolla"),
        "muunnokset": r.get::<i32, _>("muunnokset"),
        "kayttajat": r.get::<i32, _>("kayttajat"),
        "laitteet": r.get::<i32, _>("laitteet"),
        "kotiTavut": r.get::<i64, _>("koti"),
        "ulosTavut": r.get::<i64, _>("ulos"),
        "huippuKbps": r.get::<i32, _>("huippu_kbps"),
        "toistoS": r.get::<i64, _>("toisto_s"),
        "minuutteja": r.get::<i32, _>("minuutteja"),
    })
}

/// `GET /api/admin/live/historia?jakso=24h|7d|30d|12kk`: käyrät, yhteenveto ja vilkkain aika.
pub async fn historia(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Query(q): Query<HistoriaQuery>) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let jakso = Jakso::parse(q.jakso.as_deref())?;
    let tz = aikavyohyke();
    let (rivit, vali_s, yhteenveto) = if let Some((kesto, vali, vali_s)) = jakso.minuutit() {
        let rivit = sqlx::query(
            r#"select extract(epoch from date_bin($2::interval, aika, timestamptz '2000-01-01 00:00:00+00'))::bigint as t,
                      max(toistot)::int as toistot, max(tauolla)::int as tauolla, max(muunnokset)::int as muunnokset,
                      max(kayttajat)::int as kayttajat, max(laitteet)::int as laitteet,
                      sum(tavut_koti)::bigint as koti, sum(tavut_ulos)::bigint as ulos, max(huippu_kbps)::int as huippu_kbps,
                      sum(toisto_s)::bigint as toisto_s, count(*)::int as minuutteja
                 from live_minuutti where aika >= now() - $1::interval
                group by 1 order by 1"#,
        )
        .bind(kesto)
        .bind(vali)
        .fetch_all(&state.db)
        .await?;
        let s = sqlx::query(
            r#"select coalesce(sum(tavut_koti), 0)::bigint as koti, coalesce(sum(tavut_ulos), 0)::bigint as ulos,
                      coalesce(sum(toisto_s), 0)::bigint as toisto_s, coalesce(max(kayttajat), 0)::int as kayttajat,
                      coalesce(max(laitteet), 0)::int as laitteet, count(*)::int as minuutteja,
                      (select array[toistot::bigint, extract(epoch from aika)::bigint] from live_minuutti
                        where aika >= now() - $1::interval and toistot > 0 order by toistot desc, aika desc limit 1) as huippu_toistot,
                      (select array[huippu_kbps::bigint, extract(epoch from aika)::bigint] from live_minuutti
                        where aika >= now() - $1::interval and huippu_kbps > 0 order by huippu_kbps desc, aika desc limit 1) as huippu_kbps
                 from live_minuutti where aika >= now() - $1::interval"#,
        )
        .bind(kesto)
        .fetch_one(&state.db)
        .await?;
        (rivit.iter().map(rivi_json).collect::<Vec<_>>(), vali_s, yhteenveto_json(&s))
    } else {
        let rivit = sqlx::query(
            r#"select extract(epoch from (paiva::timestamp at time zone $2))::bigint as t,
                      toistot, tauolla, muunnokset, kayttajat, laitteet, tavut_koti as koti, tavut_ulos as ulos,
                      huippu_kbps, toisto_s::bigint as toisto_s, minuutteja, paivan_kayttajat
                 from live_paiva where paiva > (now() at time zone $2)::date - $1
                order by paiva"#,
        )
        .bind(jakso.paivia())
        .bind(tz)
        .fetch_all(&state.db)
        .await?;
        let s = sqlx::query(
            r#"select coalesce(sum(tavut_koti), 0)::bigint as koti, coalesce(sum(tavut_ulos), 0)::bigint as ulos,
                      coalesce(sum(toisto_s), 0)::bigint as toisto_s, coalesce(max(kayttajat), 0)::int as kayttajat,
                      coalesce(max(laitteet), 0)::int as laitteet, coalesce(sum(minuutteja), 0)::int as minuutteja,
                      (select array[toistot::bigint, extract(epoch from toistot_aika)::bigint] from live_paiva
                        where paiva > (now() at time zone $2)::date - $1 and toistot > 0 and toistot_aika is not null
                        order by toistot desc, paiva desc limit 1) as huippu_toistot,
                      (select array[huippu_kbps::bigint, extract(epoch from huippu_kbps_aika)::bigint] from live_paiva
                        where paiva > (now() at time zone $2)::date - $1 and huippu_kbps > 0 and huippu_kbps_aika is not null
                        order by huippu_kbps desc, paiva desc limit 1) as huippu_kbps
                 from live_paiva where paiva > (now() at time zone $2)::date - $1"#,
        )
        .bind(jakso.paivia())
        .bind(tz)
        .fetch_one(&state.db)
        .await?;
        let rivit = rivit
            .iter()
            .map(|r| {
                let mut v = rivi_json(r);
                v["paivanKayttajat"] = json!(r.get::<i32, _>("paivan_kayttajat"));
                v
            })
            .collect::<Vec<_>>();
        (rivit, 86_400, yhteenveto_json(&s))
    };
    // Eri käyttäjiä päivässä (enintään) jakson päiväriveistä; 24 h:lle tämä ja edellinen päivä.
    let paivan_kayttajat: i32 = sqlx::query_scalar(
        "select coalesce(max(paivan_kayttajat), 0)::int from live_paiva where paiva > (now() at time zone $2)::date - $1",
    )
    .bind(jakso.paivia())
    .bind(tz)
    .fetch_one(&state.db)
    .await?;
    let tunnit = sqlx::query(
        r#"select extract(hour from aika at time zone $2)::int as tunti, avg(toistot)::float8 as ka, max(toistot)::int as enintaan
             from live_minuutti where aika >= now() - $1::interval group by 1 order by 1"#,
    )
    .bind(jakso.tunnit())
    .bind(tz)
    .fetch_all(&state.db)
    .await?;
    let mut yhteenveto = yhteenveto;
    yhteenveto["paivanKayttajat"] = json!(paivan_kayttajat);
    Ok(Json(json!({
        "jakso": q.jakso.as_deref().unwrap_or("24h"),
        "valiS": vali_s,
        "paivittain": jakso.minuutit().is_none(),
        "rivit": rivit,
        "yhteenveto": yhteenveto,
        "tunneittain": tunnit.iter().map(|r| json!({
            "tunti": r.get::<i32, _>("tunti"),
            "keskiarvo": (r.get::<f64, _>("ka") * 100.0).round() / 100.0,
            "enintaan": r.get::<i32, _>("enintaan"),
        })).collect::<Vec<_>>(),
    })))
}

fn huippu(r: &sqlx::postgres::PgRow, sarake: &str) -> (i64, Value) {
    match r.get::<Option<Vec<i64>>, _>(sarake).as_deref() {
        Some([arvo, aika]) => (*arvo, iso(OffsetDateTime::from_unix_timestamp(*aika).ok())),
        _ => (0, Value::Null),
    }
}

fn yhteenveto_json(r: &sqlx::postgres::PgRow) -> Value {
    let (toistot, toistot_aika) = huippu(r, "huippu_toistot");
    let (kbps, kbps_aika) = huippu(r, "huippu_kbps");
    json!({
        "kotiTavut": r.get::<i64, _>("koti"),
        "ulosTavut": r.get::<i64, _>("ulos"),
        "toistoS": r.get::<i64, _>("toisto_s"),
        "huippuKayttajat": r.get::<i32, _>("kayttajat"),
        "huippuLaitteet": r.get::<i32, _>("laitteet"),
        "minuutteja": r.get::<i32, _>("minuutteja"),
        "huippuToistot": toistot,
        "huippuToistotAika": toistot_aika,
        "huippuKbps": kbps,
        "huippuKbpsAika": kbps_aika,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toisto(nyt: Instant, raportti: Option<u64>, data: Option<u64>, tauolla: bool, lopetettu: Option<u64>) -> Toisto {
        let ennen = |s: u64| nyt.checked_sub(Duration::from_secs(s)).unwrap_or(nyt);
        Toisto { raportti: raportti.map(ennen), data: data.map(ennen), tauolla, muunnos: true, lopetettu: lopetettu.map(ennen) }
    }

    #[test]
    fn toiston_luokittelu() {
        let nyt = Instant::now() + Duration::from_secs(3600);
        // Raportti 10 s sitten: käynnissä, muunnos raportista.
        assert_eq!(luokittele(&toisto(nyt, Some(10), None, false, None), nyt), Luokka::Toistossa { muunnos: true });
        // Raportti vanha, striimi elää (suora TV): käynnissä, muunnosta ei tiedetä.
        assert_eq!(luokittele(&toisto(nyt, Some(60), Some(5), false, None), nyt), Luokka::Toistossa { muunnos: false });
        assert_eq!(luokittele(&toisto(nyt, None, Some(5), false, None), nyt), Luokka::Toistossa { muunnos: false });
        // Tauko näkyy 10 min, vaikka puskuri täyttyisi (data).
        assert_eq!(luokittele(&toisto(nyt, Some(400), Some(2), true, None), nyt), Luokka::Tauolla);
        assert_eq!(luokittele(&toisto(nyt, Some(700), None, true, None), nyt), Luokka::Ei);
        // Pysäytetty: jälkiliikenne ei näy.
        assert_eq!(luokittele(&toisto(nyt, Some(3), Some(1), false, Some(2)), nyt), Luokka::Ei);
        // Hiljaa yli 15 min → poistetaan.
        assert_eq!(luokittele(&toisto(nyt, Some(1000), Some(950), false, None), nyt), Luokka::Vanha);
        assert_eq!(luokittele(&toisto(nyt, None, None, false, Some(1000)), nyt), Luokka::Vanha);
    }

    #[test]
    fn raportti_ja_pysaytys() {
        let live = Live::default();
        let s = Uuid::new_v4();
        live.raportti(s, "0123456789ABCDEF0123456789abcdef", Tapahtuma::Alku, false, Some(true));
        let nyt = Instant::now();
        let n = live.nayte(nyt, 1_000, 0, 0);
        assert_eq!((n.toistot, n.muunnokset, n.tauolla), (1, 1, 0));
        live.raportti(s, "01234567-89ab-cdef-0123-456789abcdef", Tapahtuma::Kesken, true, Some(true));
        assert_eq!(live.nayte(Instant::now(), 1_010, 0, 0).tauolla, 1, "sama kohde väliviivoin");
        live.raportti(s, "0123456789abcdef0123456789abcdef", Tapahtuma::Loppu, false, None);
        let n = live.nayte(Instant::now(), 1_020, 0, 0);
        assert_eq!((n.toistot, n.tauolla), (0, 0));
        // Striimin jälkiliikenne heti pysäytyksen jälkeen ei herätä toistoa.
        live.kosketa(&(s, "0123456789abcdef0123456789abcdef".into()));
        assert_eq!(live.nayte(Instant::now(), 1_030, 0, 0).toistot, 0);
    }

    #[test]
    fn kayttajat_ja_laitteet() {
        let live = Live::default();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        live.nahty(a, Uuid::new_v4());
        live.nahty(a, Uuid::new_v4());
        live.nahty(b, Uuid::new_v4());
        let n = live.nayte(Instant::now(), 0, 0, 0);
        assert_eq!((n.kayttajat, n.laitteet), (2, 3));
        assert_eq!(live.paivan_kayttajat(), 2);
        live.uusi_paiva();
        assert_eq!(live.paivan_kayttajat(), 0);
        // Viiden minuutin jälkeen ei paikalla.
        let n = live.nayte(Instant::now() + Duration::from_secs(301), 0, 0, 0);
        assert_eq!((n.kayttajat, n.laitteet), (0, 0));
    }

    #[test]
    fn minuutin_kooste() {
        let mut k = Kertyma::default();
        let n = |t: i64, toistot: u32, kbps: u32| Nayte { t, toistot, koti_kbps: kbps, ..Default::default() };
        assert!(kerry(&mut k, &n(600, 2, 1000), 100, 10, 10).is_none());
        assert!(kerry(&mut k, &n(650, 3, 500), 200, 0, 10).is_none());
        let valmis = kerry(&mut k, &n(660, 1, 0), 5, 0, 10).expect("minuutti vaihtui");
        assert_eq!((valmis.minuutti, valmis.toistot, valmis.tavut_koti, valmis.tavut_ulos), (10, 3, 300, 10));
        assert_eq!((valmis.huippu_kbps, valmis.toisto_s, valmis.naytteita), (1000, 50, 2));
        assert_eq!((k.minuutti, k.toistot, k.tavut_koti, k.naytteita), (11, 1, 5, 1));
        assert_eq!(kbps(1_250_000, 10.0), 1000);
        assert_eq!(kbps(5, 0.5), 0);
    }

    #[test]
    fn jaksot() {
        assert_eq!(Jakso::parse(None).unwrap(), Jakso::Vrk);
        assert_eq!(Jakso::parse(Some("12kk")).unwrap(), Jakso::Vuosi);
        assert!(Jakso::parse(Some("1y")).is_err());
        assert!(Jakso::Kuukausi.minuutit().is_none());
    }
}
