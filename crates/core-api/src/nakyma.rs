//! 0.43.0: Elokuvat ja Sarjat -näkymä televisioihin. Järjestys (myös pituus), kategoria
//! (myös yhdistelmät, joissa vaaditaan molemmat lajityypit) ja ikäryhmä yhtä aikaa.
//!
//! Jellyfin ei osaa "molemmat lajityypit" -ehtoa eikä ikäryhmiä, joten ydin hakee profiilin omalla tunnuksella
//! kirjaston kevyen luettelon, pitää sen hetken muistissa ja järjestää sen itse. Näytettävä sivu haetaan aina
//! Jellyfinistä profiilin tunnuksella, joten ikäraja ja kirjastorajaus pätevät, vaikka luettelo olisi vanha.
//! Ikäryhmä on vain ryhmittelyä: se ei koskaan avaa mitään, mitä profiili ei muuten näe.

use std::{
    cmp::Ordering,
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{Path, Query, State},
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    auth::session::Viewer,
    error::{AppError, AppResult},
    media::{self, IMAGE_TYPES, LIST_FIELDS},
    state::AppState,
};

const TTL: Duration = Duration::from_secs(300);
const SIVU: usize = 1000;
const JAKSOSIVU: usize = 5000;
const MUISTISSA: usize = 40;

/// Kategorian tunniste ja lajityypit, jotka kaikki vaaditaan. Yhdistelmät ensin, sitten yksittäiset.
const KATEGORIAT: &[(&str, &[&str])] = &[
    ("scifi-komedia", &["scifi", "komedia"]),
    ("romanttinen-komedia", &["romanssi", "komedia"]),
    ("toimintakomedia", &["toiminta", "komedia"]),
    ("sotadraama", &["sota", "draama"]),
    ("kauhukomedia", &["kauhu", "komedia"]),
    ("animaatio", &["animaatio"]),
    ("dokumentti", &["dokumentti"]),
    ("draama", &["draama"]),
    ("fantasia", &["fantasia"]),
    ("historia", &["historia"]),
    ("jannitys", &["jannitys"]),
    ("kauhu", &["kauhu"]),
    ("komedia", &["komedia"]),
    ("lannen", &["lannen"]),
    ("lapset", &["lapset"]),
    ("musiikki", &["musiikki"]),
    ("mysteeri", &["mysteeri"]),
    ("perhe", &["perhe"]),
    ("rikos", &["rikos"]),
    ("romanssi", &["romanssi"]),
    ("scifi", &["scifi"]),
    ("seikkailu", &["seikkailu"]),
    ("sota", &["sota"]),
    ("toiminta", &["toiminta"]),
    ("tositv", &["tositv"]),
];

const IAT: &[&str] = &["lapset", "teinit", "perhe", "aikuisen-kanssa", "k18"];

/// Sanat, joista lajityyppi tunnistetaan: suomi, englanti, ruotsi, norja, tanska, saksa, ranska, espanja ja kiina
/// (TMDb:n nimet Jellyfinin metatietokielillä, myös sarjojen yhdistetyt: "Sci-Fi & Fantasy").
const SANAT: &[(&[&str], &str)] = &[
    (&["science fiction", "science-fiction", "sci-fi", "scifi", "tieteis", "ciencia ficción", "科幻"], "scifi"),
    (&["komedi", "comed", "comédie", "komöd", "喜剧"], "komedia"),
    (&["romanssi", "romance", "romantiikka", "romantik", "liebesfilm", "爱情"], "romanssi"),
    (&["toiminta", "action", "acción", "动作"], "toiminta"),
    (&["seikkailu", "adventure", "äventyr", "eventyr", "abenteuer", "aventur", "冒险"], "seikkailu"),
    (&["draama", "drama", "drame", "剧情"], "draama"),
    (&["kauhu", "horror", "skräck", "skrekk", "gyser", "horreur", "terror", "恐怖"], "kauhu"),
    (&["trilleri", "thriller", "jännitys", "suspense", "惊悚"], "jannitys"),
    (&["animaatio", "animation", "animerat", "animasjon", "animación", "动画"], "animaatio"),
    (&["dokument", "documenta", "纪录"], "dokumentti"),
    (&["fantasia", "fantasy", "fantastique", "fantasía", "奇幻"], "fantasia"),
    (&["histori", "history", "histoire", "历史"], "historia"),
    (&["länkkäri", "lännenelokuva", "western", "västern", "西部"], "lannen"),
    (&["musiikki", "music", "musik", "musique", "música", "音乐"], "musiikki"),
    (&["mysteeri", "mystery", "mysteri", "mystère", "misterio", "悬疑"], "mysteeri"),
    (&["perhe", "family", "famil", "家庭"], "perhe"),
    (&["rikos", "crime", "krim", "crimen", "犯罪"], "rikos"),
    (&["tosi-tv", "reality", "真人秀"], "tositv"),
    (&["krieg", "krig", "guerre", "guerra", "bélic", "战争"], "sota"),
    (&["儿童"], "lapset"),
];

/// Lajityypin nimi → omat tunnisteet.
fn lajit(nimi: &str) -> Vec<&'static str> {
    let n = nimi.to_lowercase();
    let mut out: Vec<&'static str> = SANAT.iter().filter(|(sanat, _)| sanat.iter().any(|s| n.contains(s))).map(|(_, id)| *id).collect();
    // Kokonaisina sanoina: "war" ja "sota" ovat osa muita sanoja.
    let mut sanat = n.split(|c: char| !c.is_alphanumeric());
    if sanat.clone().any(|s| matches!(s, "sota" | "war")) {
        out.push("sota");
    }
    if sanat.any(|s| matches!(s, "lapset" | "lasten" | "kids" | "children" | "barn" | "kinder")) {
        out.push("lapset");
    }
    out
}

/// Ikäraja vuosina ryhmittelyä varten. Tuntematon tai "ei luokiteltu" = `None`.
/// NC-17 ("ei alle 18-vuotiaille") on 18, R ja TV-MA 17 (aikuisen seurassa). Maan etuliite (FI-K-12, DE-16, GB-12A)
/// ohitetaan; muuten ratkaisee luokituksen ensimmäinen luku.
fn ika(luokitus: &str) -> Option<u8> {
    let n = luokitus.trim().to_uppercase().replace(' ', "");
    let n = n.split(':').next_back().unwrap_or("");
    let (maa, n) = match n.split_once('-') {
        Some((m, l)) if m.len() == 2 && m.bytes().all(|b| b.is_ascii_uppercase()) && !matches!(m, "TV" | "PG" | "NC") => (m, l),
        _ => ("", n),
    };
    match n {
        "G" | "TV-G" | "TV-Y" | "S" | "T" | "U" | "UC" | "AL" | "BTL" | "TP" => return Some(0),
        "A" => return Some(if maa == "IN" { 18 } else { 0 }),
        "TV-Y7" | "TV-Y7-FV" => return Some(7),
        "PG" | "TV-PG" => return Some(10),
        "PG-13" => return Some(13),
        "TV-14" => return Some(14),
        "R" | "TV-MA" => return Some(17),
        "NC-17" | "X" => return Some(18),
        _ => {}
    }
    let numero: String = n.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
    numero.parse().ok().filter(|i| *i <= 21)
}

fn ryhmassa(r: &Rivi, ryhma: &str) -> bool {
    let Some(i) = r.ika else { return false };
    let on = |x: &str| r.lajit.contains(&x);
    match ryhma {
        // Sarjoissa pelkkä animaatio toisi mukaan aikuisten animaatiosarjat.
        "lapset" => i <= 7 && (on("perhe") || on("lapset") || (!r.sarja && on("animaatio"))),
        "teinit" => (12..=16).contains(&i) && !on("dokumentti"),
        "perhe" => i <= 12 && on("perhe"),
        "aikuisen-kanssa" => i == 17,
        "k18" => i >= 18,
        _ => false,
    }
}

fn kategoriassa(r: &Rivi, id: &str) -> bool {
    KATEGORIAT.iter().find(|(k, _)| *k == id).is_some_and(|(_, vaaditut)| vaaditut.iter().all(|l| r.lajit.contains(l)))
}

#[derive(Clone, Debug, Default)]
struct Rivi {
    id: String,
    sarja: bool,
    nimi: String,
    julkaistu: Option<String>,
    lisatty: Option<String>,
    arvosana: Option<f64>,
    kesto: Option<i64>,
    ika: Option<u8>,
    lajit: Vec<&'static str>,
}

fn rivi(i: &Value) -> Option<Rivi> {
    let teksti = |k: &str| i[k].as_str().filter(|s| !s.is_empty()).map(String::from);
    let mut l: Vec<&'static str> = i["Genres"].as_array().into_iter().flatten().filter_map(Value::as_str).flat_map(lajit).collect();
    l.sort_unstable();
    l.dedup();
    let vuosi = i["ProductionYear"].as_i64().map(|v| format!("{v:04}"));
    // Vuosi ensin: ensi-ilta voi puuttua tai olla eri maan julkaisu. Saman vuoden sisällä ensi-illan mukaan.
    let ensi = teksti("PremiereDate").map(|d| d.chars().take(10).collect::<String>());
    let julkaistu = match (vuosi, ensi) {
        (Some(v), Some(d)) => Some(format!("{v} {d}")),
        (Some(v), None) => Some(v),
        (None, Some(d)) => Some(format!("{} {d}", d.chars().take(4).collect::<String>())),
        (None, None) => None,
    };
    let nimi = teksti("SortName").or_else(|| teksti("Name")).unwrap_or_default().to_lowercase();
    Some(Rivi {
        id: i["Id"].as_str()?.to_string(),
        sarja: i["Type"].as_str() == Some("Series"),
        nimi,
        julkaistu,
        lisatty: teksti("DateCreated"),
        arvosana: i["CommunityRating"].as_f64().filter(|a| *a > 0.0),
        kesto: i["RunTimeTicks"].as_i64().filter(|k| *k > 0),
        ika: i["OfficialRating"].as_str().and_then(ika),
        lajit: l,
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Jarjestys {
    Nimi,
    Julkaisu,
    Lisatty,
    Arvostelu,
    Pituus,
}

/// Puuttuva tieto aina viimeiseksi suunnasta riippumatta; tasatilanteessa nimi A–Ö.
fn vertaa<T: PartialOrd>(a: &Option<T>, b: &Option<T>, nouseva: bool) -> Ordering {
    match (a, b) {
        (Some(x), Some(y)) => {
            let o = x.partial_cmp(y).unwrap_or(Ordering::Equal);
            if nouseva { o } else { o.reverse() }
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn jarjesta(l: &mut [&Rivi], j: Jarjestys, nouseva: bool) {
    l.sort_by(|a, b| {
        let o = match j {
            Jarjestys::Nimi => return if nouseva { a.nimi.cmp(&b.nimi) } else { b.nimi.cmp(&a.nimi) }.then_with(|| a.id.cmp(&b.id)),
            Jarjestys::Julkaisu => vertaa(&a.julkaistu, &b.julkaistu, nouseva),
            Jarjestys::Lisatty => vertaa(&a.lisatty, &b.lisatty, nouseva),
            Jarjestys::Arvostelu => vertaa(&a.arvosana, &b.arvosana, nouseva),
            Jarjestys::Pituus => vertaa(&a.kesto, &b.kesto, nouseva),
        };
        o.then_with(|| a.nimi.cmp(&b.nimi)).then_with(|| a.id.cmp(&b.id))
    });
}

/// Profiili, yksityinen tila ja kirjasto: yksityisen tilan luettelo ei saa näkyä tavallisena edes määrinä.
type Avain = (Uuid, bool, String);

/// Profiilien luettelot kirjastoittain. Profiilin asetusten muutos tyhjentää ne heti.
#[derive(Default)]
pub struct Muisti(Mutex<HashMap<Avain, (Instant, Arc<Vec<Rivi>>)>>);

impl Muisti {
    pub fn unohda(&self, profiili: Uuid) {
        self.0.lock().expect("näkymän lukko").retain(|(p, ..), _| *p != profiili);
    }
    fn hae(&self, a: &Avain) -> Option<Arc<Vec<Rivi>>> {
        self.0.lock().expect("näkymän lukko").get(a).filter(|(t, _)| t.elapsed() < TTL).map(|(_, l)| l.clone())
    }
    fn tallenna(&self, a: Avain, l: Arc<Vec<Rivi>>) {
        let mut m = self.0.lock().expect("näkymän lukko");
        m.retain(|_, (t, _)| t.elapsed() < TTL);
        if m.len() >= MUISTISSA {
            if let Some(vanhin) = m.iter().min_by_key(|(_, (t, _))| *t).map(|(k, _)| k.clone()) {
                m.remove(&vanhin);
            }
        }
        m.insert(a, (Instant::now(), l));
    }
}

async fn luettelo(state: &AppState, v: &Viewer, kirjasto: &str) -> AppResult<Arc<Vec<Rivi>>> {
    let avain = (v.profile.id, v.yksityinen, kirjasto.to_string());
    if let Some(l) = state.nakymat.hae(&avain) {
        return Ok(l);
    }
    let (_, versiot) = state.versions.view(state, v).await;
    let mut out: Vec<Rivi> = Vec::new();
    for sivu in 0..100 {
        let q = [
            media::uid(v),
            ("parentId", kirjasto.to_string()),
            ("recursive", "true".into()),
            ("includeItemTypes", "Movie,Series".into()),
            ("fields", "Genres,SortName,DateCreated".into()),
            ("sortBy", "SortName".into()),
            ("enableImages", "false".into()),
            ("enableUserData", "false".into()),
            ("enableTotalRecordCount", "false".into()),
            ("startIndex", (sivu * SIVU).to_string()),
            ("limit", SIVU.to_string()),
        ];
        let r = media::call(state, v, Method::GET, "/Items", &q, None).await?;
        let kohteet = r["Items"].as_array().map(Vec::as_slice).unwrap_or_default();
        out.extend(kohteet.iter().filter_map(rivi).filter(|r| !versiot.excluded_set.contains(&r.id.to_lowercase().replace('-', ""))));
        if kohteet.len() < SIVU {
            break;
        }
    }
    if out.iter().any(|r| r.sarja && r.kesto.is_none()) {
        jaksojen_kestot(state, v, kirjasto, &mut out).await;
    }
    let l = Arc::new(out);
    state.nakymat.tallenna(avain, l.clone());
    Ok(l)
}

/// Sarjan pituus = jaksojen keston mediaani, kun Jellyfin ei tiedä sitä. Virhe → kesto jää puuttumaan.
async fn jaksojen_kestot(state: &AppState, v: &Viewer, kirjasto: &str, rivit: &mut [Rivi]) {
    let mut kestot: HashMap<String, Vec<i64>> = HashMap::new();
    for sivu in 0..40 {
        let q = [
            media::uid(v),
            ("parentId", kirjasto.to_string()),
            ("recursive", "true".into()),
            ("includeItemTypes", "Episode".into()),
            ("enableImages", "false".into()),
            ("enableUserData", "false".into()),
            ("enableTotalRecordCount", "false".into()),
            ("startIndex", (sivu * JAKSOSIVU).to_string()),
            ("limit", JAKSOSIVU.to_string()),
        ];
        let r = match media::call(state, v, Method::GET, "/Items", &q, None).await {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(virhe = %e, "jaksojen kestoja ei saatu: sarjan pituus voi puuttua järjestyksestä");
                return;
            }
        };
        let jaksot = r["Items"].as_array().map(Vec::as_slice).unwrap_or_default();
        for j in jaksot {
            if let (Some(s), Some(k)) = (j["SeriesId"].as_str(), j["RunTimeTicks"].as_i64().filter(|k| *k > 0)) {
                kestot.entry(s.to_string()).or_default().push(k);
            }
        }
        if jaksot.len() < JAKSOSIVU {
            break;
        }
    }
    for r in rivit.iter_mut().filter(|r| r.sarja && r.kesto.is_none()) {
        if let Some(k) = kestot.get_mut(&r.id) {
            k.sort_unstable();
            r.kesto = Some(k[k.len() / 2]);
        }
    }
}

#[derive(Deserialize)]
pub struct NakymaKysely {
    sort: Option<String>,
    order: Option<String>,
    kategoria: Option<String>,
    ika: Option<String>,
    start: Option<usize>,
    limit: Option<usize>,
}

/// `GET /api/nakyma/{kirjasto}`: sama muoto kuin `/api/items` (total, start, items).
pub async fn sivu(State(state): State<AppState>, v: Viewer, Path(id): Path<String>, Query(q): Query<NakymaKysely>) -> AppResult<Json<Value>> {
    media::check_id(&id)?;
    let (j, oletus) = match q.sort.as_deref().unwrap_or("name") {
        "name" => (Jarjestys::Nimi, true),
        "year" => (Jarjestys::Julkaisu, false),
        "added" => (Jarjestys::Lisatty, false),
        "rating" => (Jarjestys::Arvostelu, false),
        "length" => (Jarjestys::Pituus, false),
        _ => return Err(AppError::BadRequest("järjestys name, year, added, rating tai length".into())),
    };
    let nouseva = match q.order.as_deref() {
        None | Some("") => oletus,
        Some("asc") => true,
        Some("desc") => false,
        Some(_) => return Err(AppError::BadRequest("suunta asc tai desc".into())),
    };
    let kategoria = q.kategoria.as_deref().filter(|k| !k.is_empty());
    if kategoria.is_some_and(|k| !KATEGORIAT.iter().any(|(x, _)| *x == k)) {
        return Err(AppError::BadRequest("tuntematon kategoria".into()));
    }
    let ryhma = q.ika.as_deref().filter(|k| !k.is_empty());
    if ryhma.is_some_and(|k| !IAT.contains(&k)) {
        return Err(AppError::BadRequest("tuntematon ikäryhmä".into()));
    }
    let l = luettelo(&state, &v, &id).await?;
    let mut osumat: Vec<&Rivi> =
        l.iter().filter(|r| kategoria.is_none_or(|k| kategoriassa(r, k)) && ryhma.is_none_or(|k| ryhmassa(r, k))).collect();
    jarjesta(&mut osumat, j, nouseva);
    let alku = q.start.unwrap_or(0).min(osumat.len());
    let raja = q.limit.unwrap_or(60).clamp(1, 100);
    let ids: Vec<&str> = osumat[alku..].iter().take(raja).map(|r| r.id.as_str()).collect();
    let mut kohteet = Vec::new();
    if !ids.is_empty() {
        let kysely = [
            media::uid(&v),
            ("ids", ids.join(",")),
            ("fields", LIST_FIELDS.into()),
            ("enableUserData", "true".into()),
            ("imageTypeLimit", "1".into()),
            ("enableImageTypes", IMAGE_TYPES.into()),
            ("enableTotalRecordCount", "false".into()),
        ];
        let r = media::call(&state, &v, Method::GET, "/Items", &kysely, None).await?;
        kohteet = media::items_of(&r);
        let paikka: HashMap<&str, usize> = ids.iter().enumerate().map(|(n, i)| (*i, n)).collect();
        kohteet.sort_by_key(|k| k["id"].as_str().and_then(|i| paikka.get(i).copied()).unwrap_or(usize::MAX));
    }
    // `next`: seuraavan sivun alku. Kohde voi puuttua sivulta (poistettu tai rajattu luettelon jälkeen), joten
    // sovellus ei saa laskea alkua saatujen kohteiden määrästä.
    let seuraava = alku + ids.len();
    Ok(Json(json!({ "total": osumat.len(), "start": alku, "next": (seuraava < osumat.len()).then_some(seuraava), "items": kohteet })))
}

/// `GET /api/nakyma/{kirjasto}/valinnat`: kategoriat ja ikäryhmät, joissa profiilille on sisältöä, määrineen.
pub async fn valinnat(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    media::check_id(&id)?;
    let l = luettelo(&state, &v, &id).await?;
    let laske = |on: &dyn Fn(&Rivi) -> bool| l.iter().filter(|r| on(r)).count();
    let kategoriat: Vec<Value> = KATEGORIAT
        .iter()
        .map(|(k, _)| (*k, laske(&|r| kategoriassa(r, k))))
        .filter(|(_, n)| *n > 0)
        .map(|(k, n)| json!({ "id": k, "count": n }))
        .collect();
    let iat: Vec<Value> =
        IAT.iter().map(|k| (*k, laske(&|r| ryhmassa(r, k)))).filter(|(_, n)| *n > 0).map(|(k, n)| json!({ "id": k, "count": n })).collect();
    Ok(Json(json!({ "total": l.len(), "kategoriat": kategoriat, "iat": iat })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(id: &str, luokitus: &str, genret: &[&str], sarja: bool) -> Rivi {
        rivi(&json!({ "Id": id, "Name": id, "Type": if sarja { "Series" } else { "Movie" }, "OfficialRating": luokitus, "Genres": genret })).unwrap()
    }

    #[test]
    fn ikarajat_tuotannon_nimilla() {
        for (n, i) in [
            ("FI-S", 0), ("G", 0), ("TV-Y7", 7), ("FI-K-7", 7), ("FI-K7", 7), ("FI-7", 7), ("PG", 10), ("FI-K-12", 12), ("12", 12),
            ("PG-13", 13), ("TV-14", 14), ("FI-K-15", 15), ("FI-K16", 16), ("R", 17), ("TV-MA", 17), ("NC-17", 18), ("FI-K-18", 18), ("FI-K-6-4", 6),
            ("DE-16", 16), ("FSK 12", 12), ("DE-FSK-0", 0), ("GB-U", 0), ("GB-12A", 12), ("GB-PG", 10), ("SE-Btl", 0), ("SE-Från 7 år", 7), ("NO-A", 0),
            ("NO-9", 9), ("AU-MA15+", 15), ("US-R", 17), ("IN-A", 18), ("FR-16", 16),
        ] {
            assert_eq!(ika(n), Some(i), "{n}");
        }
        for n in ["NR", "US:not rated", "", "Unrated", "GP", "K", "FI-K-"] {
            assert_eq!(ika(n), None, "{n}");
        }
    }

    #[test]
    fn ryhmat() {
        let ice = r("ice", "FI-K-7", &["Animaatio", "Perhe"], false);
        assert!(ryhmassa(&ice, "lapset") && ryhmassa(&ice, "perhe") && !ryhmassa(&ice, "teinit"));
        let simpsonit = r("simpsonit", "FI-K7", &["Animaatio", "Komedia"], true);
        assert!(!ryhmassa(&simpsonit, "lapset"), "aikuisten animaatiosarja ei ole lastenohjelma");
        let omen = r("omen", "R", &["Kauhu"], false);
        assert!(ryhmassa(&omen, "aikuisen-kanssa"));
        assert!(["lapset", "teinit", "perhe", "k18"].iter().all(|x| !ryhmassa(&omen, x)), "R vain omassa ryhmässään");
        let ilman = r("ilman", "NR", &["Perhe", "Animaatio"], false);
        assert!(IAT.iter().all(|x| !ryhmassa(&ilman, x)), "ikärajaton ei kuulu mihinkään ryhmään");
        assert!(ryhmassa(&r("saw", "FI-K-18", &["Kauhu"], false), "k18"));
        assert!(!ryhmassa(&r("dok", "FI-K-12", &["Dokumentti"], false), "teinit"));
    }

    #[test]
    fn yhdistelma_vaatii_molemmat() {
        let a = r("a", "S", &["Science fiction", "Comedy"], false);
        assert!(kategoriassa(&a, "scifi-komedia") && kategoriassa(&a, "scifi") && kategoriassa(&a, "komedia"));
        assert!(!kategoriassa(&r("b", "S", &["Science fiction"], false), "scifi-komedia"));
        let s = r("s", "S", &["Sci-Fi & Fantasia", "Sota & Politiikka", "Toiminta & Seikkailu"], true);
        for k in ["scifi", "fantasia", "sota", "toiminta", "seikkailu"] {
            assert!(kategoriassa(&s, k), "{k}");
        }
        assert_eq!(lajit("Award Show"), Vec::<&str>::new(), "war osana sanaa ei ole sota");
        for (nimi, id) in [
            ("Komödie", "komedia"), ("Komedi", "komedia"), ("Kriegsfilm", "sota"), ("Krimi", "rikos"), ("Kriminal", "rikos"), ("Liebesfilm", "romanssi"),
            ("Äventyr", "seikkailu"), ("Skräck", "kauhu"), ("Dokumentarfilm", "dokumentti"), ("Familj", "perhe"), ("Familie", "perhe"), ("科幻", "scifi"),
            ("喜剧", "komedia"), ("Barn", "lapset"), ("Västern", "lannen"), ("Animasjon", "animaatio"), ("Historisk", "historia"),
        ] {
            assert_eq!(lajit(nimi), [id], "{nimi}");
        }
        assert_eq!(lajit("战争政治"), ["sota"]);
        assert_eq!(lajit("动作冒险"), ["toiminta", "seikkailu"]);
        // Jokaisen kategorian lajityyppi on olemassa myös yksittäisenä.
        for (_, v) in KATEGORIAT {
            assert!(v.iter().all(|l| KATEGORIAT.iter().any(|(k, _)| k == l)));
        }
    }

    #[test]
    fn puuttuva_tieto_viimeisena_molempiin_suuntiin() {
        let mk = |id: &str, k: Option<i64>| Rivi { id: id.into(), nimi: id.into(), kesto: k, ..Default::default() };
        let l = [mk("a", Some(2)), mk("b", None), mk("c", Some(9)), mk("d", Some(2))];
        let ids = |nouseva| {
            let mut v: Vec<&Rivi> = l.iter().collect();
            jarjesta(&mut v, Jarjestys::Pituus, nouseva);
            v.iter().map(|r| r.id.clone()).collect::<String>()
        };
        assert_eq!(ids(true), "adcb");
        assert_eq!(ids(false), "cadb");
    }
}
