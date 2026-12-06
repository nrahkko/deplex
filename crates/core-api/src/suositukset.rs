//! Suositukset (Media 1.4, päätös 3.12.2026, suunnitelma 4.4): etusivun rivit *Sinulle* ja *Koska tykkäsit …*.
//!
//! Lasketaan ytimessä paikallisesti kirjaston omista tiedoista. Ulkopuolisiin palveluihin ei tehdä kyselyjä.
//!
//! - **Piirteet** (`Indeksi`, yhteinen kaikille profiileille): lajityypit, ohjaajat, käsikirjoittajat, näyttelijät
//!   (kuusi ensimmäistä), studiot, vuosikymmen, tuotantomaa ja elokuvien ääniraitojen kielet. Koostetaan Jellyfinistä
//!   ylläpitäjän tunnuksella käynnistyksen jälkeen ja kuuden tunnin välein. Harvinainen piirre painaa enemmän kuin
//!   yleinen (IDF), ja piirre, joka on vain yhdellä teoksella, jätetään pois.
//! - **Maku** (profiilikohtainen, lasketaan pyydettäessä, välimuisti 15 min; vanhentunut tulos annetaan heti ja uusi
//!   lasketaan taustalla): omat arviot (rakastin +3, ylös +1,5,
//!   alas −2) ja katselu (katsotut elokuvat; sarjat katsottujen jaksojen määrän mukaan). Arvio korvaa katselun.
//!   Nollaushetkeä vanhempia katseluja ei käytetä (`yksityisyys.nollattu`).
//! - **Sinulle:** kirjaston teokset maun mukaan; katsotut ja arvioidut pois, enintään kaksi samalta ohjaajalta.
//! - **Koska tykkäsit X:** siemen vaihtuu päivittäin viiden viimeksi tykätyn joukosta (ilman arvioita viimeksi
//!   katsottujen: *Koska katsoit X*); rivillä X:ää eniten muistuttavat teokset.
//! - Profiilin kirjastot ja ikärajat pätevät: ehdokkaat rajataan profiilin kirjastoihin, ja kohteet haetaan lopuksi
//!   profiilin Jellyfin-käyttäjänä (ikärajan ylittävät jäävät pois). Elokuvan versioista näytetään profiilin paras.
//! - *Älä kerää katseludataa* (`yksityisyys.keruu_pois`) = ei laskentaa eikä rivejä.
//! - Arvioita, makua tai suosituksia ei kirjoiteta lokiin eikä tietokantaan: ne lasketaan muistissa.

use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Arc, Mutex, OnceLock, RwLock},
    time::{Duration, Instant},
};

use reqwest::Method;
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

use crate::{
    arviot::{self, Arvio},
    auth::session::Viewer,
    error::AppResult,
    media::{Kirjasto, LIST_FIELDS, str_of},
    state::AppState,
    versiot::norm,
    yksityisyys,
};

// ------------------------------------------------------------------ asetukset

/// Ensimmäinen koostaminen käynnistyksestä ja koostamisväli.
const ALKU_S: u64 = 60;
const VALI_S: u64 = 6 * 3600;
/// Epäonnistunut koostaminen yritetään uudelleen tämän jälkeen.
const UUSINTA_S: u64 = 600;
/// Profiilin suositusten välimuisti.
const VALIMUISTI_S: u64 = 900;
/// Päivittäinen vaihtelu (osuus pisteistä), jotta rivit eivät ole joka päivä samat.
const VAIHTELU: f32 = 0.06;
/// Rivillä enintään; ehdokkaita haetaan enemmän, koska ikäraja voi rajata osan pois.
const RIVILLA: usize = 20;
const EHDOKKAITA: usize = 60;
/// Koska tykkäsit -rivin siemenet (viimeksi tykätyt tai katsotut).
const SIEMENIA: usize = 5;
/// Sinulle-rivin näkyvä alku: samoja teoksia ei toisteta Koska tykkäsit -rivillä, jos sille jää silti vähintään
/// `KOSKA_VAHINTAAN` teosta.
const SINULLE_NAKYVAT: usize = 12;
const KOSKA_VAHINTAAN: usize = 8;
/// Samalta ohjaajalta enintään Sinulle-rivillä.
const OHJAAJALTA: usize = 2;

const NAYTTELIJOITA: usize = 6;
const KIRJOITTAJIA: usize = 3;
const STUDIOITA: usize = 2;
const MAITA: usize = 2;
const SIVU: usize = 400;

/// Ääniraitojen kielet piirteiksi (ISO 639-2; B-muodot yhdistetään T-muotoihin, ks. `kieli_norm`). Englanti puuttuu
/// tarkoituksella: se on lähes kaikissa elokuvissa, joten se ei erottele.
const KIELET: &[&str] = &[
    "fin", "swe", "nor", "nob", "dan", "isl", "sme", "smn", "sms", "deu", "ger", "fra", "fre", "ita", "spa", "por", "nld", "dut",
    "rus", "pol", "ces", "cze", "est", "hun", "tur", "ara", "heb", "hin", "tha", "jpn", "kor", "zho", "chi", "ukr", "ell", "gre",
];

fn sekunnit(nimi: &str, oletus: u64) -> u64 {
    std::env::var(nimi).ok().and_then(|s| s.parse::<u64>().ok()).unwrap_or(oletus)
}

/// Testit voivat poistaa vaihtelun (`DEPLEX_SUOSITUS_VAIHTELU=0`).
fn vaihtelu() -> f32 {
    std::env::var("DEPLEX_SUOSITUS_VAIHTELU").ok().and_then(|s| s.parse::<f32>().ok()).map_or(VAIHTELU, |x| x.clamp(0.0, 0.5))
}

// ------------------------------------------------------------------ piirteet

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Laji {
    Genre,
    Ohjaaja,
    Kirjoittaja,
    Nayttelija,
    Studio,
    Vuosikymmen,
    Maa,
    Kieli,
}

impl Laji {
    /// Kuinka paljon yhteinen piirre painaa (ennen harvinaisuutta).
    fn paino(self) -> f32 {
        match self {
            Laji::Genre => 1.0,
            Laji::Ohjaaja => 1.5,
            Laji::Kirjoittaja => 1.0,
            Laji::Nayttelija => 0.8,
            Laji::Studio => 0.6,
            Laji::Vuosikymmen => 0.4,
            Laji::Maa => 0.4,
            Laji::Kieli => 0.6,
        }
    }
}

fn kieli_norm(k: &str) -> &str {
    match k {
        "ger" => "deu",
        "fre" => "fra",
        "dut" => "nld",
        "cze" => "ces",
        "chi" => "zho",
        "gre" => "ell",
        "nob" | "nno" => "nor",
        x => x,
    }
}

/// Kohteen piirteet Jellyfinin tiedoista (kielet haetaan erikseen, ks. `rakenna`).
fn piirteet(i: &Value) -> Vec<(Laji, String)> {
    let mut out = Vec::new();
    for g in i["Genres"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        let g = g.trim().to_lowercase();
        if !g.is_empty() {
            out.push((Laji::Genre, g));
        }
    }
    let (mut kirjoittajia, mut nayttelijoita) = (0, 0);
    for p in i["People"].as_array().into_iter().flatten() {
        let tunniste = p["Id"].as_str().map(norm).filter(|s| !s.is_empty()).or_else(|| p["Name"].as_str().map(|n| n.trim().to_lowercase()));
        let Some(t) = tunniste.filter(|t| !t.is_empty()) else { continue };
        match p["Type"].as_str() {
            Some("Director") => out.push((Laji::Ohjaaja, t)),
            Some("Writer") if kirjoittajia < KIRJOITTAJIA => {
                kirjoittajia += 1;
                out.push((Laji::Kirjoittaja, t));
            }
            Some("Actor") if nayttelijoita < NAYTTELIJOITA => {
                nayttelijoita += 1;
                out.push((Laji::Nayttelija, t));
            }
            _ => {}
        }
    }
    for s in i["Studios"].as_array().into_iter().flatten().take(STUDIOITA) {
        if let Some(n) = s["Name"].as_str().map(|n| n.trim().to_lowercase()).filter(|n| !n.is_empty()) {
            out.push((Laji::Studio, n));
        }
    }
    if let Some(y) = i["ProductionYear"].as_i64()
        && (1870..=2100).contains(&y)
    {
        out.push((Laji::Vuosikymmen, (y / 10 * 10).to_string()));
    }
    for m in i["ProductionLocations"].as_array().into_iter().flatten().filter_map(Value::as_str).take(MAITA) {
        let m = m.trim().to_lowercase();
        if !m.is_empty() {
            out.push((Laji::Maa, m));
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Teos: elokuvan versiot ja saman sarjan kohteet ovat sama teos (uutuuksien avain; ilman tunnisteita kohde itse).
fn teos_of(i: &Value, id: &str) -> String {
    crate::uutuudet::avain(i).unwrap_or_else(|| id.to_string())
}

struct Kohde {
    id: String,
    sarja: bool,
    kirjasto: String,
    teos: String,
    nimi: String,
    arvosana: Option<f32>,
    ohjaajat: Vec<u32>,
    /// Piirteet painoineen (laji × harvinaisuus), pituus 1, järjestetty piirteen mukaan.
    vektori: Vec<(u32, f32)>,
}

/// Koko kirjaston piirteet (elokuvat ja sarjat).
pub struct Indeksi {
    kohteet: Vec<Kohde>,
    id: HashMap<String, usize>,
    teos: HashMap<String, Vec<usize>>,
    piirteita: usize,
}

impl Indeksi {
    /// Teoksen ensimmäinen kohde (pisteytyksen edustaja).
    fn edustaja(&self, k: usize) -> usize {
        self.teos.get(&self.kohteet[k].teos).and_then(|v| v.first().copied()).unwrap_or(k)
    }
}

#[derive(Default)]
struct Rakentaja {
    sanasto: HashMap<(Laji, String), u32>,
    lajit: Vec<Laji>,
    kohteet: Vec<(Kohde, Vec<u32>)>,
    id: HashMap<String, usize>,
}

impl Rakentaja {
    fn piirre(&mut self, laji: Laji, nimi: String) -> u32 {
        let seuraava = self.lajit.len() as u32;
        let id = *self.sanasto.entry((laji, nimi)).or_insert(seuraava);
        if id == seuraava {
            self.lajit.push(laji);
        }
        id
    }

    fn lisaa(&mut self, i: &Value, kirjasto: &str, sarja: bool) {
        let Some(id) = str_of(i, "Id").map(norm).filter(|s| crate::media::valid_id(s)) else { return };
        if self.id.contains_key(&id) {
            return;
        }
        let mut f = Vec::new();
        let mut ohjaajat = Vec::new();
        for (laji, nimi) in piirteet(i) {
            let p = self.piirre(laji, nimi);
            if laji == Laji::Ohjaaja {
                ohjaajat.push(p);
            }
            f.push(p);
        }
        let k = Kohde {
            teos: teos_of(i, &id),
            id: id.clone(),
            sarja,
            kirjasto: norm(kirjasto),
            nimi: str_of(i, "Name").unwrap_or("").to_string(),
            arvosana: i["CommunityRating"].as_f64().map(|x| x as f32),
            ohjaajat,
            vektori: Vec::new(),
        };
        self.id.insert(id, self.kohteet.len());
        self.kohteet.push((k, f));
    }

    fn kieli(&mut self, id: &str, kieli: &str) {
        let Some(&k) = self.id.get(&norm(id)) else { return };
        let p = self.piirre(Laji::Kieli, kieli_norm(kieli).to_string());
        let f = &mut self.kohteet[k].1;
        if !f.contains(&p) {
            f.push(p);
        }
    }

    fn valmis(self) -> Indeksi {
        // Harvinaisuus teoksittain: saman elokuvan versiot lasketaan kerran.
        let mut df = vec![0u32; self.lajit.len()];
        let mut teokset: HashMap<&str, HashSet<u32>> = HashMap::new();
        for (k, f) in &self.kohteet {
            teokset.entry(k.teos.as_str()).or_default().extend(f.iter().copied());
        }
        for f in teokset.values() {
            for &p in f {
                df[p as usize] += 1;
            }
        }
        let n = teokset.len() as f32;
        let paino: Vec<f32> = df
            .iter()
            .zip(&self.lajit)
            .map(|(&d, laji)| if d < 2 { 0.0 } else { laji.paino() * ((n + 1.0) / (d as f32 + 1.0)).ln().max(0.0) })
            .collect();
        let piirteita = paino.iter().filter(|&&w| w > 0.0).count();
        let mut kohteet = Vec::with_capacity(self.kohteet.len());
        let mut teos: HashMap<String, Vec<usize>> = HashMap::new();
        for (mut k, mut f) in self.kohteet {
            f.sort_unstable();
            f.dedup();
            let mut v: Vec<(u32, f32)> = f.iter().map(|&p| (p, paino[p as usize])).filter(|(_, w)| *w > 0.0).collect();
            let pituus = v.iter().map(|(_, w)| w * w).sum::<f32>().sqrt();
            if pituus > 0.0 {
                for (_, w) in &mut v {
                    *w /= pituus;
                }
            }
            k.vektori = v;
            teos.entry(k.teos.clone()).or_default().push(kohteet.len());
            kohteet.push(k);
        }
        Indeksi { kohteet, id: self.id, teos, piirteita }
    }
}

/// Koostaa piirteet Jellyfinistä: elokuva- ja sarjakirjastot sivuittain, sitten elokuvien ääniraitojen kielet.
async fn rakenna(state: &AppState) -> anyhow::Result<Indeksi> {
    let mut b = Rakentaja::default();
    for f in state.jf.virtual_folders().await? {
        let Some(kirjasto) = f["ItemId"].as_str() else { continue };
        let (tyyppi, sarja) = match f["CollectionType"].as_str() {
            Some("movies") => ("Movie", false),
            Some("tvshows") => ("Series", true),
            _ => continue,
        };
        for sivu in 0..200 {
            let q = [
                ("parentId", kirjasto.to_string()),
                ("recursive", "true".into()),
                ("includeItemTypes", tyyppi.into()),
                ("fields", "Genres,People,Studios,ProductionLocations,ProviderIds".into()),
                ("sortBy", "SortName".into()),
                ("enableImages", "false".into()),
                ("enableUserData", "false".into()),
                ("enableTotalRecordCount", "false".into()),
                ("startIndex", (sivu * SIVU).to_string()),
                ("limit", SIVU.to_string()),
            ];
            let r = state.jf.admin(Method::GET, "/Items", &q, None).await?;
            let items = r["Items"].as_array().cloned().unwrap_or_default();
            for i in &items {
                b.lisaa(i, kirjasto, sarja);
            }
            if items.len() < SIVU {
                break;
            }
        }
        if sarja {
            continue;
        }
        for kieli in KIELET {
            let q = [
                ("parentId", kirjasto.to_string()),
                ("recursive", "true".into()),
                ("includeItemTypes", "Movie".into()),
                ("audioLanguages", (*kieli).into()),
                ("enableImages", "false".into()),
                ("enableUserData", "false".into()),
                ("enableTotalRecordCount", "false".into()),
                ("limit", "20000".into()),
            ];
            match state.jf.admin(Method::GET, "/Items", &q, None).await {
                Ok(r) => {
                    for i in r["Items"].as_array().into_iter().flatten() {
                        if let Some(id) = str_of(i, "Id") {
                            b.kieli(id, kieli);
                        }
                    }
                }
                // Kieli on lisäpiirre: virhe ohittaa vain sen.
                Err(e) => tracing::debug!(virhe = %e, kieli, "suositukset: kielen haku"),
            }
        }
    }
    Ok(b.valmis())
}

fn indeksi_solu() -> &'static RwLock<Option<Arc<Indeksi>>> {
    static I: OnceLock<RwLock<Option<Arc<Indeksi>>>> = OnceLock::new();
    I.get_or_init(|| RwLock::new(None))
}

fn indeksi() -> Option<Arc<Indeksi>> {
    indeksi_solu().read().ok()?.clone()
}

/// Taustatehtävä: piirteet käynnistyksen jälkeen ja kuuden tunnin välein (`DEPLEX_SUOSITUS_ALKU_S`,
/// `DEPLEX_SUOSITUS_VALI_S`). Jellyfinin käynnistymistä odotetaan.
pub async fn run(state: AppState) {
    tokio::time::sleep(Duration::from_secs(sekunnit("DEPLEX_SUOSITUS_ALKU_S", ALKU_S))).await;
    let vali = Duration::from_secs(sekunnit("DEPLEX_SUOSITUS_VALI_S", VALI_S).max(1));
    loop {
        if !state.jf.status().await.ready {
            tokio::time::sleep(Duration::from_secs(30)).await;
            continue;
        }
        let alku = Instant::now();
        let seuraava = match rakenna(&state).await {
            Ok(ind) => {
                tracing::info!(
                    tapahtuma = "suositukset",
                    kohteita = ind.kohteet.len(),
                    teoksia = ind.teos.len(),
                    piirteita = ind.piirteita,
                    kesto_ms = alku.elapsed().as_millis() as u64,
                    "suositusten piirteet koottu"
                );
                if let Ok(mut w) = indeksi_solu().write() {
                    *w = Some(Arc::new(ind));
                }
                vali
            }
            Err(e) => {
                tracing::warn!(virhe = %e, "suositusten piirteitä ei saatu koottua; yritetään myöhemmin uudelleen");
                Duration::from_secs(UUSINTA_S).min(vali)
            }
        };
        tokio::time::sleep(seuraava).await;
    }
}

// ------------------------------------------------------------------ profiilin maku

/// Miksi Koska-rivin siemen valittiin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Syy {
    Tykkasit,
    Katsoit,
}

struct Koska {
    siemen: usize,
    syy: Syy,
    kohteet: Vec<usize>,
}

/// Profiilin suositukset: teosten edustajat pisteiden mukaan.
pub struct Tulos {
    ind: Arc<Indeksi>,
    sinulle: Vec<usize>,
    koska: Option<Koska>,
}

struct Signaali {
    kohde: usize,
    paino: f32,
}

fn arvion_paino(arvo: i16) -> f32 {
    match arvo {
        2 => 3.0,
        1 => 1.5,
        -1 => -2.0,
        _ => 0.0,
    }
}

/// Katsotun elokuvan paino: viimeisen vuoden aikana katsottu painaa enemmän.
fn elokuvan_paino(aika: Option<OffsetDateTime>, nyt: OffsetDateTime) -> f32 {
    match aika {
        Some(t) if nyt - t < time::Duration::days(365) => 1.0,
        _ => 0.6,
    }
}

/// Sarjan paino katsottujen jaksojen mukaan: yksi jakso 0,85, viisi 1,4, kaksikymmentä tai enemmän 2.
fn sarjan_paino(jaksoja: usize) -> f32 {
    (0.5 + 0.5 * (1.0 + jaksoja as f32).ln()).min(2.0)
}

/// Arvosanan vaikutus (TMDb 0–10): ±12 %.
fn laatu(arvosana: Option<f32>) -> f32 {
    arvosana.map_or(1.0, |r| 1.0 + 0.04 * (r - 6.5).clamp(-3.0, 3.0))
}

/// Päivittäinen vaihtelu: sama profiili, päivä ja kohde = sama kerroin.
fn kerroin(profiili: Uuid, paiva: i64, kohde: &str, maara: f32) -> f32 {
    if maara <= 0.0 {
        return 1.0;
    }
    let mut h = DefaultHasher::new();
    (profiili, paiva, kohde).hash(&mut h);
    let x = (h.finish() % 10_000) as f32 / 10_000.0;
    1.0 + maara * (2.0 * x - 1.0)
}

fn pisteet(maku: &HashMap<u32, f32>, k: &Kohde) -> f32 {
    k.vektori.iter().map(|(p, w)| maku.get(p).copied().unwrap_or(0.0) * w).sum()
}

fn samankaltaisuus(a: &Kohde, b: &Kohde) -> f32 {
    let (mut i, mut j, mut s) = (0, 0, 0.0);
    while i < a.vektori.len() && j < b.vektori.len() {
        match a.vektori[i].0.cmp(&b.vektori[j].0) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                s += a.vektori[i].1 * b.vektori[j].1;
                i += 1;
                j += 1;
            }
        }
    }
    s
}

fn aika(i: &Value) -> Option<OffsetDateTime> {
    i["UserData"]["LastPlayedDate"].as_str().and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
}

/// Profiilin katsotut (Jellyfin, profiilin käyttäjä): viimeksi katsotut ensin.
async fn katsotut(state: &AppState, uid: &str, tyyppi: &str, enintaan: usize) -> AppResult<Vec<Value>> {
    let q = [
        ("userId", uid.to_string()),
        ("recursive", "true".into()),
        ("includeItemTypes", tyyppi.into()),
        ("isPlayed", "true".into()),
        ("sortBy", "DatePlayed".into()),
        ("sortOrder", "Descending".into()),
        ("fields", "ProviderIds".into()),
        ("enableUserData", "true".into()),
        ("enableImages", "false".into()),
        ("enableTotalRecordCount", "false".into()),
        ("limit", enintaan.to_string()),
    ];
    Ok(state.jf.admin(Method::GET, "/Items", &q, None).await?["Items"].as_array().cloned().unwrap_or_default())
}

/// Laskee profiilin rivit. Ei signaaleja = tyhjä tulos (rivit jäävät pois).
async fn laske(state: &AppState, profiili: Uuid, uid: &str, libs: &[Kirjasto], ind: Arc<Indeksi>) -> AppResult<Tulos> {
    let tyhja = |ind: Arc<Indeksi>| Tulos { ind, sinulle: Vec::new(), koska: None };
    let asetus = yksityisyys::lue(&state.db, profiili).await?;
    if asetus.keruu_pois {
        return Ok(tyhja(ind));
    }
    let kirjastot: HashSet<String> = libs.iter().filter(|k| k.kind == "movies" || k.kind == "tvshows").map(|k| norm(&k.id)).collect();
    if kirjastot.is_empty() {
        return Ok(tyhja(ind));
    }
    let (arviot, elokuvat, jaksot) =
        tokio::join!(arviot::kaikki(&state.db, profiili), katsotut(state, uid, "Movie", 1000), katsotut(state, uid, "Episode", 3000));
    let (arviot, elokuvat, jaksot) = (arviot?, elokuvat?, jaksot?);
    let nyt = OffsetDateTime::now_utc();
    let tuore = |t: Option<OffsetDateTime>| match asetus.nollattu {
        Some(raja) => t.is_some_and(|t| t >= raja),
        None => true,
    };

    // Nähdyt teokset (arvioidut ja katsotut) eivät ole ehdokkaita, vaikka katselu olisi ennen nollausta.
    let mut nahty: HashSet<String> = HashSet::new();
    let mut signaalit: Vec<Signaali> = Vec::new();
    let mut arvioitu: HashSet<String> = HashSet::new();
    let arvion_kohde = |a: &Arvio| -> Option<usize> {
        a.avain.as_ref().and_then(|k| ind.teos.get(k)).and_then(|x| x.first().copied()).or_else(|| ind.id.get(&a.item_id).map(|&k| ind.edustaja(k)))
    };
    let mut tykatyt: Vec<usize> = Vec::new();
    for a in &arviot {
        nahty.insert(a.avain.clone().unwrap_or_else(|| a.item_id.clone()));
        let Some(k) = arvion_kohde(a) else { continue };
        let teos = ind.kohteet[k].teos.clone();
        nahty.insert(teos.clone());
        if !arvioitu.insert(teos) {
            continue;
        }
        signaalit.push(Signaali { kohde: k, paino: arvion_paino(a.arvo) });
        if a.arvo >= 1 {
            tykatyt.push(k);
        }
    }
    let mut katsotut_kohteet: Vec<(usize, Option<OffsetDateTime>)> = Vec::new();
    for i in &elokuvat {
        let Some(&k) = str_of(i, "Id").map(norm).and_then(|id| ind.id.get(&id)) else { continue };
        let k = ind.edustaja(k);
        let teos = ind.kohteet[k].teos.clone();
        nahty.insert(teos.clone());
        let t = aika(i);
        if arvioitu.contains(&teos) || !tuore(t) || katsotut_kohteet.iter().any(|(x, _)| *x == k) {
            continue;
        }
        signaalit.push(Signaali { kohde: k, paino: elokuvan_paino(t, nyt) });
        katsotut_kohteet.push((k, t));
    }
    // Sarjat: katsotut jaksot sarjoittain (nollauksen jälkeiset painoon, kaikki nähdyiksi).
    let mut sarjat: HashMap<usize, (usize, Option<OffsetDateTime>)> = HashMap::new();
    for i in &jaksot {
        let Some(&k) = str_of(i, "SeriesId").map(norm).and_then(|id| ind.id.get(&id)) else { continue };
        let k = ind.edustaja(k);
        nahty.insert(ind.kohteet[k].teos.clone());
        let t = aika(i);
        if !tuore(t) {
            continue;
        }
        let e = sarjat.entry(k).or_insert((0, None));
        e.0 += 1;
        e.1 = e.1.max(t);
    }
    for (k, (n, t)) in sarjat {
        if arvioitu.contains(&ind.kohteet[k].teos) {
            continue;
        }
        signaalit.push(Signaali { kohde: k, paino: sarjan_paino(n) });
        if n >= 2 {
            katsotut_kohteet.push((k, t));
        }
    }
    if signaalit.is_empty() {
        return Ok(tyhja(ind));
    }

    // Maku = signaalien painotettu summa.
    let mut maku: HashMap<u32, f32> = HashMap::new();
    for s in &signaalit {
        for (p, w) in &ind.kohteet[s.kohde].vektori {
            *maku.entry(*p).or_default() += s.paino * w;
        }
    }
    let paiva = nyt.unix_timestamp().div_euclid(86_400);
    let vaihtelu = vaihtelu();
    let ehdokas = |k: usize| -> bool {
        let x = &ind.kohteet[k];
        kirjastot.contains(&x.kirjasto) && !nahty.contains(&x.teos) && ind.edustaja(k) == k
    };

    // Sinulle: maun mukaan, enintään kaksi samalta ohjaajalta.
    let mut pisteytetyt: Vec<(f32, usize)> = (0..ind.kohteet.len())
        .filter(|&k| ehdokas(k))
        .filter_map(|k| {
            let x = &ind.kohteet[k];
            let p = pisteet(&maku, x);
            (p > 0.0).then(|| (p * laatu(x.arvosana) * kerroin(profiili, paiva, &x.id, vaihtelu), k))
        })
        .collect();
    pisteytetyt.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut ohjaajat: HashMap<u32, usize> = HashMap::new();
    let mut sinulle = Vec::new();
    for (_, k) in pisteytetyt {
        let x = &ind.kohteet[k];
        if x.ohjaajat.iter().any(|o| ohjaajat.get(o).copied().unwrap_or(0) >= OHJAAJALTA) {
            continue;
        }
        for o in &x.ohjaajat {
            *ohjaajat.entry(*o).or_default() += 1;
        }
        sinulle.push(k);
        if sinulle.len() >= EHDOKKAITA {
            break;
        }
    }

    // Koska tykkäsit: siemen viimeksi tykätyistä (ilman arvioita viimeksi katsotuista), vaihtuu päivittäin.
    let (mut siemenet, syy) = if tykatyt.is_empty() {
        katsotut_kohteet.sort_by(|a, b| b.1.cmp(&a.1));
        (katsotut_kohteet.into_iter().map(|(k, _)| k).collect::<Vec<_>>(), Syy::Katsoit)
    } else {
        (tykatyt, Syy::Tykkasit)
    };
    siemenet.retain(|&k| kirjastot.contains(&ind.kohteet[k].kirjasto) && !ind.kohteet[k].vektori.is_empty());
    siemenet.dedup();
    siemenet.truncate(SIEMENIA);
    let koska = if siemenet.is_empty() {
        None
    } else {
        let mut h = DefaultHasher::new();
        profiili.hash(&mut h);
        let valinta = (h.finish() as i64).wrapping_add(paiva).rem_euclid(siemenet.len() as i64) as usize;
        let siemen = siemenet[valinta];
        let s = &ind.kohteet[siemen];
        let mut lahimmat: Vec<(f32, usize)> = (0..ind.kohteet.len())
            .filter(|&k| ehdokas(k) && k != siemen && ind.kohteet[k].teos != s.teos)
            .filter_map(|k| {
                let x = &ind.kohteet[k];
                let p = samankaltaisuus(s, x);
                (p > 0.05).then(|| (p * laatu(x.arvosana), k))
            })
            .collect();
        lahimmat.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        // Sinulle-rivin näkyvää alkua ei toisteta, jos rivi jää silti riittävän pitkäksi (pieni kirjasto: toistetaan).
        let nakyvat: HashSet<usize> = sinulle.iter().take(SINULLE_NAKYVAT).copied().collect();
        let ilman: Vec<usize> = lahimmat.iter().map(|&(_, k)| k).filter(|k| !nakyvat.contains(k)).collect();
        let kohteet: Vec<usize> = if ilman.len() >= KOSKA_VAHINTAAN {
            ilman.into_iter().take(EHDOKKAITA).collect()
        } else {
            lahimmat.into_iter().take(EHDOKKAITA).map(|(_, k)| k).collect()
        };
        (!kohteet.is_empty()).then_some(Koska { siemen, syy, kohteet })
    };
    Ok(Tulos { ind, sinulle, koska })
}

// ------------------------------------------------------------------ välimuisti

/// Profiilin välimuistipaikka: viimeisin tulos ja onko uusi laskenta taustalla käynnissä.
#[derive(Default)]
struct Paikka {
    tulos: Option<(Instant, Arc<Tulos>)>,
    laskee: bool,
}

type Solu = Arc<tokio::sync::Mutex<Paikka>>;

fn valimuisti() -> &'static Mutex<HashMap<Uuid, Solu>> {
    static V: OnceLock<Mutex<HashMap<Uuid, Solu>>> = OnceLock::new();
    V.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Profiilin suositukset lasketaan uudelleen seuraavalla etusivun latauksella (arvio, asetus tai poisto muuttui).
pub fn unohda(profile: Uuid) {
    if let Ok(mut m) = valimuisti().lock() {
        m.remove(&profile);
    }
}

/// Profiilin suositukset välimuistista tai laskettuina. Ensimmäisellä kerralla (ja arvion, asetuksen tai poiston
/// jälkeen, `unohda`) lasketaan heti, ja rinnakkainen rivi odottaa samaa laskentaa. 1.4.1: vanhentunut tulos
/// annetaan heti, ja uusi lasketaan taustalla, jotta etusivun lataus ei odota laskentaa.
async fn tulos(state: &AppState, v: &Viewer, libs: &[Kirjasto]) -> AppResult<Option<Arc<Tulos>>> {
    let Some(ind) = indeksi() else { return Ok(None) };
    let solu = {
        let mut m = valimuisti().lock().map_err(|_| anyhow::anyhow!("suositusten välimuisti"))?;
        m.entry(v.profile.id).or_default().clone()
    };
    let mut g = solu.lock().await;
    let ttl = Duration::from_secs(sekunnit("DEPLEX_SUOSITUS_VALIMUISTI_S", VALIMUISTI_S));
    if let Some((tuore, r)) = g.tulos.as_ref().map(|(t, r)| (t.elapsed() < ttl && Arc::ptr_eq(&r.ind, &ind), r.clone())) {
        if !tuore && !g.laskee {
            g.laskee = true;
            let (state, solu, libs, profiili, uid) = (state.clone(), solu.clone(), libs.to_vec(), v.profile.id, v.jf.user_id.clone());
            tokio::spawn(async move {
                let uusi = laske(&state, profiili, &uid, &libs, ind).await;
                let mut g = solu.lock().await;
                g.laskee = false;
                match uusi {
                    Ok(r) => g.tulos = Some((Instant::now(), Arc::new(r))),
                    Err(e) => tracing::debug!(virhe = %e, "suositusten taustalaskenta"),
                }
            });
        }
        return Ok(Some(r));
    }
    let r = Arc::new(laske(state, v.profile.id, &v.jf.user_id, libs, ind).await?);
    g.tulos = Some((Instant::now(), r.clone()));
    Ok(Some(r))
}

// ------------------------------------------------------------------ etusivun rivit

/// Rivin kohteet profiilin Jellyfin-käyttäjänä (ikärajat) pisteiden järjestyksessä, teoksen kaikki versiot mukana
/// (etusivu valitsee profiilin parhaan version). Enintään `RIVILLA` teosta.
async fn raaka(state: &AppState, v: &Viewer, libs: &[Kirjasto], ind: &Indeksi, kohteet: &[usize]) -> AppResult<Vec<Value>> {
    let kirjastot: HashSet<String> = libs.iter().map(|k| norm(&k.id)).collect();
    let versiot = |k: usize| -> Vec<&Kohde> {
        ind.teos
            .get(&ind.kohteet[k].teos)
            .map(|x| x.iter().map(|&i| &ind.kohteet[i]).filter(|x| kirjastot.contains(&x.kirjasto)).collect())
            .unwrap_or_default()
    };
    let ids: Vec<String> = kohteet.iter().flat_map(|&k| versiot(k)).map(|x| x.id.clone()).collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let haetut = crate::uutuudet::kohteet(state, &v.jf.user_id, &ids, LIST_FIELDS).await?;
    let mut out = Vec::new();
    let mut teoksia = 0;
    for &k in kohteet {
        let mukana: Vec<Value> = versiot(k).iter().filter_map(|x| haetut.get(&x.id).cloned()).collect();
        if mukana.is_empty() {
            continue;
        }
        out.extend(mukana);
        teoksia += 1;
        if teoksia >= RIVILLA {
            break;
        }
    }
    Ok(out)
}

/// `Sinulle`-rivi etusivulle (`kind` = `sinulle`).
pub async fn rivi_sinulle(state: &AppState, v: &Viewer, libs: &[Kirjasto]) -> AppResult<Value> {
    let tyhja = json!({ "id": "sinulle", "kind": "sinulle", "title": "Sinulle", "items": [] });
    let Some(t) = tulos(state, v, libs).await? else { return Ok(tyhja) };
    if t.sinulle.is_empty() {
        return Ok(tyhja);
    }
    let raw = raaka(state, v, libs, &t.ind, &t.sinulle).await?;
    Ok(json!({ "id": "sinulle", "kind": "sinulle", "title": "Sinulle", "raw": raw, "items": [] }))
}

/// `Koska tykkäsit …` -rivi etusivulle (`kind` = `koska`). `seed` kertoo selaimelle, mihin rivi perustuu.
pub async fn rivi_koska(state: &AppState, v: &Viewer, libs: &[Kirjasto]) -> AppResult<Value> {
    let tyhja = json!({ "id": "koska", "kind": "koska", "title": "Koska tykkäsit", "items": [] });
    let Some(t) = tulos(state, v, libs).await? else { return Ok(tyhja) };
    let Some(k) = &t.koska else { return Ok(tyhja) };
    let raw = raaka(state, v, libs, &t.ind, &k.kohteet).await?;
    let s = &t.ind.kohteet[k.siemen];
    let (syy, otsikko) = match k.syy {
        Syy::Tykkasit => ("tykkasit", format!("Koska tykkäsit: {}", s.nimi)),
        Syy::Katsoit => ("katsoit", format!("Koska katsoit: {}", s.nimi)),
    };
    Ok(json!({
        "id": "koska",
        "kind": "koska",
        "title": otsikko,
        "seed": { "id": s.id, "name": s.nimi, "type": if s.sarja { "series" } else { "movie" }, "syy": syy },
        "raw": raw,
        "items": []
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kohde(i: Value, kirjasto: &str, sarja: bool, b: &mut Rakentaja) {
        b.lisaa(&i, kirjasto, sarja);
    }

    fn elokuva(id: char, tmdb: &str, genret: &[&str], ohjaaja: &str, vuosi: i64) -> Value {
        json!({
            "Id": id.to_string().repeat(32), "Type": "Movie", "Name": format!("E{id}"), "ProductionYear": vuosi,
            "Genres": genret, "ProviderIds": { "Tmdb": tmdb },
            "People": [{ "Id": ohjaaja.repeat(32), "Name": ohjaaja, "Type": "Director" }],
        })
    }

    #[test]
    fn piirteet_jellyfinista() {
        let i = json!({
            "Genres": ["Draama", " Komedia "], "ProductionYear": 1994, "ProductionLocations": ["Finland", "Sweden", "Norway"],
            "Studios": [{ "Name": "Yle" }, { "Name": "SVT" }, { "Name": "NRK" }],
            "People": [
                { "Id": "a".repeat(32), "Type": "Director" },
                { "Id": "b".repeat(32), "Type": "Writer" },
                { "Id": "c".repeat(32), "Type": "Actor" }, { "Id": "d".repeat(32), "Type": "Actor" },
                { "Id": "e".repeat(32), "Type": "Actor" }, { "Id": "f".repeat(32), "Type": "Actor" },
                { "Id": "1".repeat(32), "Type": "Actor" }, { "Id": "2".repeat(32), "Type": "Actor" },
                { "Id": "3".repeat(32), "Type": "Actor" },
                { "Id": "4".repeat(32), "Type": "Producer" }
            ]
        });
        let p = piirteet(&i);
        let laske = |l: Laji| p.iter().filter(|(x, _)| *x == l).count();
        assert_eq!(laske(Laji::Genre), 2);
        assert!(p.contains(&(Laji::Genre, "komedia".into())));
        assert_eq!(laske(Laji::Ohjaaja), 1);
        assert_eq!(laske(Laji::Kirjoittaja), 1);
        assert_eq!(laske(Laji::Nayttelija), NAYTTELIJOITA, "vain kuusi ensimmäistä näyttelijää");
        assert_eq!(laske(Laji::Studio), STUDIOITA);
        assert_eq!(laske(Laji::Maa), MAITA);
        assert!(p.contains(&(Laji::Vuosikymmen, "1990".into())));
        assert!(!p.iter().any(|(_, n)| n == &"4".repeat(32)), "tuottaja ei ole piirre");
    }

    #[test]
    fn kielet_yhdistetaan() {
        assert_eq!(kieli_norm("ger"), "deu");
        assert_eq!(kieli_norm("chi"), "zho");
        assert_eq!(kieli_norm("nob"), "nor");
        assert_eq!(kieli_norm("kor"), "kor");
    }

    #[test]
    fn indeksi_ja_samankaltaisuus() {
        let mut b = Rakentaja::default();
        kohde(elokuva('a', "1", &["Kauhu", "Jännitys"], "x", 1980), "L1", false, &mut b);
        kohde(elokuva('b', "2", &["Kauhu", "Jännitys"], "x", 1984), "L1", false, &mut b);
        kohde(elokuva('c', "3", &["Komedia"], "y", 2010), "L1", false, &mut b);
        kohde(elokuva('d', "4", &["Komedia", "Romantiikka"], "y", 2012), "L1", false, &mut b);
        // Saman elokuvan toinen versio: sama teos.
        kohde(elokuva('e', "1", &["Kauhu", "Jännitys"], "x", 1980), "L1", false, &mut b);
        b.kieli(&"c".repeat(32), "fre");
        b.kieli(&"d".repeat(32), "fra");
        let ind = b.valmis();
        assert_eq!(ind.kohteet.len(), 5);
        assert_eq!(ind.teos.len(), 4);
        assert_eq!(ind.teos["elokuva:tmdb:1"].len(), 2);
        let k = |c: char| ind.id[&c.to_string().repeat(32)];
        assert_eq!(ind.edustaja(k('e')), k('a'));
        let s = |x: char, y: char| samankaltaisuus(&ind.kohteet[k(x)], &ind.kohteet[k(y)]);
        assert!(s('a', 'b') > 0.5, "sama ohjaaja ja lajityypit");
        assert!(s('c', 'd') > 0.3, "sama ohjaaja, lajityyppi ja kieli");
        assert!(s('a', 'c') < 0.01, "ei yhteistä");
        let pituus: f32 = ind.kohteet[k('a')].vektori.iter().map(|(_, w)| w * w).sum();
        assert!((pituus - 1.0).abs() < 1e-4);
    }

    #[test]
    fn painot() {
        assert_eq!(arvion_paino(2), 3.0);
        assert_eq!(arvion_paino(-1), -2.0);
        assert!(sarjan_paino(1) < sarjan_paino(5));
        assert_eq!(sarjan_paino(100), 2.0);
        assert!(laatu(Some(9.5)) > 1.0 && laatu(Some(3.0)) < 1.0 && laatu(None) == 1.0);
        assert!((laatu(Some(20.0)) - 1.12).abs() < 1e-6);
        let nyt = OffsetDateTime::now_utc();
        assert_eq!(elokuvan_paino(Some(nyt), nyt), 1.0);
        assert_eq!(elokuvan_paino(Some(nyt - time::Duration::days(400)), nyt), 0.6);
        assert_eq!(elokuvan_paino(None, nyt), 0.6);
        let p = Uuid::nil();
        assert_eq!(kerroin(p, 1, "a", 0.0), 1.0);
        let k = kerroin(p, 1, "a", 0.06);
        assert!((0.94..=1.06).contains(&k));
        assert_eq!(k, kerroin(p, 1, "a", 0.06), "sama päivä = sama kerroin");
    }
}
