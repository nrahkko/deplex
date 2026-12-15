//! Elokuvien versiot (beta.15): sama TMDb-tunniste = yksi kortti.
//!
//! Sama elokuva voi olla Jellyfinissä useana tiedostona: huonompi ja parempi kopio,
//! suomeksi tai saameksi puhuttu versio omassa kansiossaan tai kaksiosainen tiedosto.
//! Ydin kokoaa ryhmät taustalla ylläpitäjän tunnuksella ja piilottaa listoista muut kuin
//! profiilille parhaan version. Kohdesivu näyttää kaikki versiot valittaviksi.
//!
//! Näkyvyys tarkistetaan profiilin omalla Jellyfin-tunnuksella (ikärajat): piilotus ei vie
//! profiililta elokuvaa, jonka paras versio olisi sille näkymätön. Jos tarkistus ei onnistu,
//! mitään ei piiloteta (tuplat näkyvät kuten ennen). Tiedostoihin ja Jellyfiniin ei kosketa.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use reqwest::Method;
use serde_json::{Value, json};
use tokio::sync::{Mutex, RwLock};

use crate::{auth::session::Viewer, media, state::AppState};

/// Ryhmät kootaan uudelleen tämän välein (uudet tiedostot näkyvät viimeistään tämän jälkeen).
const REBUILD: Duration = Duration::from_secs(30 * 60);
const RETRY: Duration = Duration::from_secs(5 * 60);
/// Profiilin näkyvyys tarkistetaan uudelleen tämän välein.
const VIEW_TTL: Duration = Duration::from_secs(10 * 60);
/// Jellyfinin pyyntörivin raja on 8 kt; tätä useampi piilotettava suodatetaan sivulta.
pub const MAX_EXCLUDE: usize = 180;
const CHUNK: usize = 50;

#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    /// Pienet kirjaimet, ei viivoja.
    pub id: String,
    /// Jellyfinin muoto (sellaisenaan rajapintaan).
    pub raw_id: String,
    /// Kansion kieli: `elokuvat-suomeksi` → fin, `elokuvat-saameksi` → sme.
    pub dub: Option<&'static str>,
    /// Oletusääniraidan (tai ensimmäisen) kieli, ISO 639-2.
    pub lang: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub hdr: bool,
    /// Moniosainen tiedosto (CD1, part 2 …).
    pub part: Option<u32>,
    /// Tiedostonimi ilman päätettä (erottimeksi, jos kaksi versiota näyttää muuten samalta).
    pub file: String,
    /// Kesto minuutteina.
    pub minutes: Option<i64>,
    /// Näyte, esikatselu tai traileri (nimen mukaan): ei koskaan ensisijainen.
    pub sample: bool,
}

#[derive(Default)]
pub struct Index {
    pub groups: Vec<Vec<Member>>,
    pub group_of: HashMap<String, usize>,
    pub generation: u64,
    /// beta.17: TMDb-kokoelma (jatko-osat) → jäsenet Jellyfinin muodossa (vähintään kaksi elokuvaa).
    pub collections: HashMap<String, Vec<String>>,
    /// beta.17: elokuva (normalisoitu tunniste) → TMDb-kokoelma.
    pub collection_of: HashMap<String, String>,
    /// 1.5.2: sama sarja useassa kirjastokansiossa (esim. sarjat-1 ja sarjat-3, 40 sarjaa 5.12.2026):
    /// jäsenet Jellyfinin muodossa, eniten jaksoja ensin. Listoilla näkyy yksi, sivulla kaikkien kaudet.
    pub sarjat: Vec<Vec<String>>,
    /// Sarja (normalisoitu tunniste) → `sarjat`-ryhmä.
    pub sarja_of: HashMap<String, usize>,
}

pub struct UserView {
    generation: u64,
    made: Instant,
    /// Profiilille näkyvät ryhmien jäsenet.
    pub visible: HashSet<String>,
    /// Ryhmä → profiilin paras versio.
    pub primary: HashMap<usize, String>,
    /// Listoista piilotettavat (Jellyfinin muodossa).
    pub excluded: Vec<String>,
    pub excluded_set: HashSet<String>,
    /// 1.5.2: sarjaryhmä → profiilin näkyvät jäsenet (normalisoitu), ensisijainen ensin.
    pub sarja_jasenet: HashMap<usize, Vec<String>>,
}

impl UserView {
    fn empty() -> Self {
        Self {
            generation: 0,
            made: Instant::now(),
            visible: HashSet::new(),
            primary: HashMap::new(),
            excluded: Vec::new(),
            excluded_set: HashSet::new(),
            sarja_jasenet: HashMap::new(),
        }
    }

    /// 1.5.2: sarjan kaikki profiilille näkyvät kopiot (Jellyfinin muodossa), ensisijainen ensin;
    /// tyhjä, jos sarja ei ole ryhmässä.
    pub fn sarjan_jasenet(&self, index: &Index, id: &str) -> Vec<String> {
        let Some(g) = index.sarja_of.get(&norm(id)) else { return Vec::new() };
        let Some(nakyvat) = self.sarja_jasenet.get(g) else { return Vec::new() };
        index.sarjat[*g]
            .iter()
            .filter(|raw| nakyvat.contains(&norm(raw)))
            .cloned()
            .collect()
    }

    /// `excludeItemIds`-parametri, jos piilotettavia on ja ne mahtuvat pyyntöön.
    pub fn exclude_param(&self) -> Option<String> {
        (!self.excluded.is_empty() && self.excluded.len() <= MAX_EXCLUDE).then(|| self.excluded.join(","))
    }
}

#[derive(Default)]
pub struct Versions {
    index: RwLock<Arc<Index>>,
    users: Mutex<HashMap<String, Arc<UserView>>>,
    /// 1.1: tunnistuksen korjaus muutti TMDb-tunnistetta → ryhmät heti uudelleen.
    kick: tokio::sync::Notify,
}

pub fn norm(id: &str) -> String {
    id.replace('-', "").to_ascii_lowercase()
}

// ------------------------------------------------------------ tiedoston tiedot

/// Kansion kieli polusta: `/media/elokuvat-suomeksi/…` → fin.
pub fn dub_of(path: &str) -> Option<&'static str> {
    path.split('/').find_map(|seg| {
        let s = seg.to_ascii_lowercase();
        if s.ends_with("-suomeksi") {
            Some("fin")
        } else if s.ends_with("-saameksi") {
            Some("sme")
        } else if s.ends_with("-ruotsiksi") {
            Some("swe")
        } else if s.ends_with("-englanniksi") {
            Some("eng")
        } else {
            None
        }
    })
}

/// Osan numero tiedostonimestä: `…CD2…`, `part 1`, `pt2`, `disc1`, `osa 2`.
pub fn part_of(file: &str) -> Option<u32> {
    let s = file.to_ascii_lowercase();
    let b = s.as_bytes();
    for key in ["cd", "part", "pt", "disc", "disk", "osa"] {
        let mut from = 0;
        while let Some(pos) = s[from..].find(key) {
            let at = from + pos;
            from = at + key.len();
            if at > 0 && b[at - 1].is_ascii_alphanumeric() {
                continue;
            }
            let mut i = at + key.len();
            while i < b.len() && matches!(b[i], b' ' | b'.' | b'_' | b'-') {
                i += 1;
            }
            let start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i == start || i - start > 1 || (i < b.len() && b[i].is_ascii_alphanumeric()) {
                continue;
            }
            if let Ok(n) = s[start..i].parse::<u32>() {
                if (1..=9).contains(&n) {
                    return Some(n);
                }
            }
        }
    }
    None
}

/// Laatuluokka kuvan koosta. Leveys ratkaisee (laajakangas 1920×800 = 1080p).
pub fn quality(width: Option<i64>, height: Option<i64>) -> Option<&'static str> {
    let (w, h) = (width.unwrap_or(0), height.unwrap_or(0));
    if w == 0 && h == 0 {
        return None;
    }
    Some(if w >= 3000 || h >= 2000 {
        "4K"
    } else if w >= 1700 || h >= 1000 {
        "1080p"
    } else if w >= 1200 || h >= 700 {
        "720p"
    } else {
        "SD"
    })
}

fn quality_score(q: Option<&str>) -> i32 {
    match q {
        Some("4K") => 4,
        Some("1080p") => 3,
        Some("720p") => 2,
        Some("SD") => 1,
        _ => 0,
    }
}

fn clean_lang(l: Option<&str>) -> Option<String> {
    let l = l?.trim().to_ascii_lowercase();
    if l.is_empty() || matches!(l.as_str(), "und" | "mul" | "zxx" | "mis" | "?" | "unk") {
        return None;
    }
    Some(match l.as_str() {
        "fi" => "fin".into(),
        "en" => "eng".into(),
        "sv" => "swe".into(),
        "se" | "smn" | "sms" | "sma" | "smj" => "sme".into(),
        _ => l,
    })
}

fn file_stem(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match name.rfind('.') {
        Some(i) if i > 0 && name.len() - i <= 5 => name[..i].to_string(),
        _ => name.to_string(),
    }
}

pub fn member_of(item: &Value) -> Option<Member> {
    let raw = item.get("Id")?.as_str()?.to_string();
    let path = item.get("Path").and_then(Value::as_str).unwrap_or("");
    let streams = item.get("MediaStreams").and_then(Value::as_array).cloned().unwrap_or_default();
    let video = streams.iter().find(|s| s["Type"] == "Video");
    let audio: Vec<&Value> = streams.iter().filter(|s| s["Type"] == "Audio").collect();
    let default_audio = audio.iter().find(|s| s["IsDefault"] == true).or_else(|| audio.first());
    let range = video.and_then(|v| v.get("VideoRangeType").or_else(|| v.get("VideoRange"))).and_then(Value::as_str).unwrap_or("SDR");
    Some(Member {
        id: norm(&raw),
        raw_id: raw,
        dub: dub_of(path),
        lang: clean_lang(default_audio.and_then(|a| a.get("Language")).and_then(Value::as_str)),
        width: video.and_then(|v| v.get("Width")).and_then(Value::as_i64),
        height: video.and_then(|v| v.get("Height")).and_then(Value::as_i64),
        hdr: !range.eq_ignore_ascii_case("SDR") && !range.eq_ignore_ascii_case("Unknown"),
        part: part_of(&file_stem(path)),
        file: file_stem(path),
        minutes: item.get("RunTimeTicks").and_then(Value::as_i64).map(|t| t / 600_000_000),
        sample: is_sample(&file_stem(path)),
    })
}

/// `…sample`, `…_preview`, `Trailer - …`: näytteet jäävät versiovalinnan loppuun.
pub fn is_sample(file: &str) -> bool {
    let s = file.to_ascii_lowercase();
    ["sample", "preview", "trailer"].iter().any(|k| s.contains(k))
}

/// Versio, jonka kieli on saame tai suomi (kansion tai ääniraidan mukaan).
fn spoken(m: &Member) -> Option<&str> {
    m.dub.or(m.lang.as_deref())
}

/// Järjestysavain: suurempi = parempi. Lapsiprofiilille ensin saameksi ja suomeksi puhuttu
/// versio, aikuiselle alkuperäinen kieli (ei puhuttu-kansiota). Näytteet aina viimeisinä.
/// Sitten paras kuva, osa 1, tunnetut tiedot, pidempi kesto ja lopuksi tunniste (sorted).
fn rank(m: &Member, child: bool) -> (i32, i32, i32, i32, i32, i64) {
    let lang = if child {
        match spoken(m) {
            Some("sme") => 2,
            Some("fin") => 1,
            _ => 0,
        }
    } else {
        m.dub.is_none() as i32
    };
    let q = quality_score(quality(m.width, m.height));
    let part = -(m.part.unwrap_or(1) as i32);
    let known = m.width.is_some() as i32;
    (!m.sample as i32, lang, q, part, known, m.minutes.unwrap_or(0))
}

pub fn sorted<'a>(members: impl IntoIterator<Item = &'a Member>, child: bool) -> Vec<&'a Member> {
    let mut v: Vec<&Member> = members.into_iter().collect();
    v.sort_by(|a, b| rank(b, child).cmp(&rank(a, child)).then_with(|| a.id.cmp(&b.id)));
    v
}

/// Ryhmät TMDb-tunnisteen mukaan (vain ne, joissa on vähintään kaksi tiedostoa).
pub fn group_by_tmdb(items: &[Value]) -> Vec<Vec<String>> {
    let mut by: HashMap<String, Vec<String>> = HashMap::new();
    for i in items {
        let tmdb = i.get("ProviderIds").and_then(|p| p.get("Tmdb")).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty() && *t != "0");
        if let (Some(t), Some(id)) = (tmdb, i.get("Id").and_then(Value::as_str)) {
            by.entry(t.to_string()).or_default().push(id.to_string());
        }
    }
    let mut groups: Vec<Vec<String>> = by.into_values().filter(|g| g.len() > 1).collect();
    groups.sort();
    groups
}

pub fn index_from(groups: Vec<Vec<Member>>, generation: u64) -> Index {
    let mut group_of = HashMap::new();
    for (gi, g) in groups.iter().enumerate() {
        for m in g {
            group_of.insert(m.id.clone(), gi);
        }
    }
    Index { groups, group_of, generation, ..Default::default() }
}

/// TMDb-kokoelmat (`ProviderIds.TmdbCollection`, esim. Itse ilkimys 1–4): kokoelma → jäsenet ja
/// jäsen → kokoelma. Vain kokoelmat, joissa on vähintään kaksi tiedostoa (31.10.2026: 188 kokoelmaa,
/// 869 elokuvaa). Jellyfinin BoxSet-kokoelmia ei tarvita.
pub fn collections_from(items: &[Value]) -> (HashMap<String, Vec<String>>, HashMap<String, String>) {
    let mut by: HashMap<String, Vec<String>> = HashMap::new();
    for i in items {
        let c = i
            .get("ProviderIds")
            .and_then(|p| p.get("TmdbCollection"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty() && *t != "0");
        if let (Some(c), Some(id)) = (c, i.get("Id").and_then(Value::as_str)) {
            by.entry(c.to_string()).or_default().push(id.to_string());
        }
    }
    by.retain(|_, v| v.len() > 1);
    let mut of = HashMap::new();
    for (c, ids) in &by {
        for id in ids {
            of.insert(norm(id), c.clone());
        }
    }
    (by, of)
}

/// Profiilin näkymä: näkyvistä jäsenistä paras jää listoille, muut piilotetaan.
pub fn view_from(index: &Index, visible: HashSet<String>, child: bool) -> UserView {
    let mut primary = HashMap::new();
    let mut excluded = Vec::new();
    for (gi, g) in index.groups.iter().enumerate() {
        let seen: Vec<&Member> = g.iter().filter(|m| visible.contains(&m.id)).collect();
        if seen.len() < 2 {
            continue;
        }
        let order = sorted(seen, child);
        primary.insert(gi, order[0].id.clone());
        excluded.extend(order[1..].iter().map(|m| m.raw_id.clone()));
    }
    // 1.5.2: sarjat: ensimmäinen näkyvä jäsen (eniten jaksoja) jää listoille.
    let mut sarja_jasenet = HashMap::new();
    for (gi, g) in index.sarjat.iter().enumerate() {
        let seen: Vec<&String> = g.iter().filter(|raw| visible.contains(&norm(raw))).collect();
        if seen.len() < 2 {
            continue;
        }
        excluded.extend(seen[1..].iter().map(|raw| raw.to_string()));
        sarja_jasenet.insert(gi, seen.iter().map(|raw| norm(raw)).collect());
    }
    excluded.sort();
    let excluded_set = excluded.iter().map(|id| norm(id)).collect();
    UserView { generation: index.generation, made: Instant::now(), visible, primary, excluded, excluded_set, sarja_jasenet }
}

/// 1.5.2: listan rivin ryhmä: elokuvan versioryhmä tai sarjaryhmä (eri avaruudet).
fn ryhma(index: &Index, id: &str) -> Option<(bool, usize)> {
    index.group_of.get(id).map(|g| (false, *g)).or_else(|| index.sarja_of.get(id).map(|g| (true, *g)))
}

/// Versiovalinnan tiedot kohteelle (vähintään kaksi profiilille näkyvää versiota).
pub fn versions_json(index: &Index, view: &UserView, id: &str, child: bool) -> Option<Value> {
    let gi = *index.group_of.get(&norm(id))?;
    let seen: Vec<&Member> = index.groups[gi].iter().filter(|m| view.visible.contains(&m.id)).collect();
    if seen.len() < 2 {
        return None;
    }
    let order = sorted(seen, child);
    let key = |m: &Member| (spoken(m).map(String::from), quality(m.width, m.height), m.hdr, m.part);
    let mut counts: HashMap<_, usize> = HashMap::new();
    for m in &order {
        *counts.entry(key(m)).or_default() += 1;
    }
    let me = norm(id);
    Some(json!(order
        .iter()
        .map(|m| json!({
            "id": m.raw_id,
            "current": m.id == me,
            "language": spoken(m),
            "dub": m.dub.is_some(),
            "quality": quality(m.width, m.height),
            "hdr": m.hdr,
            "part": m.part,
            "sample": m.sample,
            // Tiedostonimi vain, jos versio ei muuten erotu toisesta (esim. väärin tunnistettu elokuva).
            "hint": (counts[&key(m)] > 1).then(|| m.file.replace(['.', '_'], " ")),
        }))
        .collect::<Vec<_>>()))
}

/// Poistaa listalta piilotetut ja saman ryhmän toistot (ensimmäinen esiintymä jää).
pub fn dedupe(items: Vec<Value>, index: &Index, view: &UserView, drop_excluded: bool) -> Vec<Value> {
    let mut groups_seen = HashSet::new();
    items
        .into_iter()
        .filter(|i| {
            let Some(id) = i.get("id").and_then(Value::as_str).map(norm) else { return true };
            if drop_excluded && view.excluded_set.contains(&id) {
                return false;
            }
            match ryhma(index, &id) {
                Some(g) => groups_seen.insert(g),
                None => true,
            }
        })
        .collect()
}

/// Raakalistan (Jellyfinin muoto) siivous etusivun riveille: saman ryhmän toistoista jää
/// yksi, ensimmäisen esiintymän paikalle; profiilin paras versio, jos se on listalla.
pub fn dedupe_raw(items: Vec<Value>, index: &Index, view: &UserView) -> Vec<Value> {
    let gid = |i: &Value| i.get("Id").and_then(Value::as_str).map(norm).and_then(|id| ryhma(index, &id));
    let mut best: HashMap<(bool, usize), usize> = HashMap::new();
    for (pos, i) in items.iter().enumerate() {
        if let Some(g) = gid(i) {
            let oma = i.get("Id").and_then(Value::as_str).map(norm);
            let is_primary = match g {
                (false, g) => view.primary.get(&g).is_some_and(|p| oma.as_deref() == Some(p)),
                (true, g) => view.sarja_jasenet.get(&g).and_then(|j| j.first()).is_some_and(|p| oma.as_deref() == Some(p)),
            };
            if is_primary || !best.contains_key(&g) {
                best.insert(g, pos);
            }
        }
    }
    let mut emitted = HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for i in &items {
        match gid(i) {
            None => out.push(i.clone()),
            Some(g) => {
                if emitted.insert(g) {
                    out.push(items[best[&g]].clone());
                }
            }
        }
    }
    out
}

// ------------------------------------------------------------ kokoaminen ja välimuisti

impl Versions {
    /// Kokoaa ryhmät uudelleen heti (ei odoteta puolta tuntia).
    pub fn kick(&self) {
        self.kick.notify_one();
    }

    pub async fn index(&self) -> Arc<Index> {
        self.index.read().await.clone()
    }

    async fn store(&self, idx: Index) {
        *self.index.write().await = Arc::new(idx);
        self.users.lock().await.clear();
    }

    /// Profiilin näkymä välimuistista tai uudelleen tarkistettuna. Virhe → ei piilotuksia.
    pub async fn view(&self, state: &AppState, v: &Viewer) -> (Arc<Index>, Arc<UserView>) {
        let index = self.index().await;
        if index.groups.is_empty() && index.sarjat.is_empty() {
            return (index, Arc::new(UserView::empty()));
        }
        let key = format!("{}:{}", v.jf.user_id, v.profile.kind);
        if let Some(u) = self.users.lock().await.get(&key) {
            if u.generation == index.generation && u.made.elapsed() < VIEW_TTL {
                return (index, u.clone());
            }
        }
        let ids: Vec<&str> = index
            .groups
            .iter()
            .flatten()
            .map(|m| m.raw_id.as_str())
            .chain(index.sarjat.iter().flatten().map(String::as_str))
            .collect();
        let mut visible = HashSet::new();
        for chunk in ids.chunks(CHUNK) {
            let q = vec![
                media::uid(v),
                ("ids", chunk.join(",")),
                ("enableImages", "false".to_string()),
                ("enableUserData", "false".to_string()),
                ("enableTotalRecordCount", "false".to_string()),
            ];
            match media::call(state, v, Method::GET, "/Items", &q, None).await {
                Ok(r) => {
                    for i in r.get("Items").and_then(Value::as_array).into_iter().flatten() {
                        if let Some(id) = i.get("Id").and_then(Value::as_str) {
                            visible.insert(norm(id));
                        }
                    }
                }
                Err(e) => {
                    tracing::warn!(virhe = %e, "versioiden näkyvyyttä ei saatu tarkistettua: tuplat näkyvät");
                    return (index, Arc::new(UserView::empty()));
                }
            }
        }
        let view = Arc::new(view_from(&index, visible, v.profile.kind == "child"));
        if view.excluded.len() > MAX_EXCLUDE {
            tracing::warn!(piilotettavia = view.excluded.len(), raja = MAX_EXCLUDE, "versioita liikaa pyyntöön: suodatetaan sivulta");
        }
        self.users.lock().await.insert(key, view.clone());
        (index, view)
    }
}

async fn build(state: &AppState, generation: u64) -> Result<Index, String> {
    let q = vec![
        ("includeItemTypes", "Movie".to_string()),
        ("recursive", "true".to_string()),
        ("fields", "ProviderIds".to_string()),
        ("enableImages", "false".to_string()),
        ("enableUserData", "false".to_string()),
    ];
    let mut all = state.jf.admin(Method::GET, "/Items", &q, None).await.map_err(|e| e.to_string())?;
    // 0.35.1: koko kirjaston lista otetaan vastauksesta (ei kopiota; suurella kirjastolla kymmeniä megatavuja).
    let items = match all.get_mut("Items").map(Value::take) {
        Some(Value::Array(a)) => a,
        _ => Vec::new(),
    };
    let groups = group_by_tmdb(&items);
    let ids: Vec<String> = groups.iter().flatten().cloned().collect();
    let mut members: HashMap<String, Member> = HashMap::new();
    for chunk in ids.chunks(CHUNK) {
        let q = vec![
            ("ids", chunk.join(",")),
            ("fields", "MediaStreams,Path".to_string()),
            ("enableImages", "false".to_string()),
            ("enableUserData", "false".to_string()),
        ];
        let r = state.jf.admin(Method::GET, "/Items", &q, None).await.map_err(|e| e.to_string())?;
        for i in r.get("Items").and_then(Value::as_array).into_iter().flatten() {
            if let Some(m) = member_of(i) {
                members.insert(m.id.clone(), m);
            }
        }
    }
    let groups: Vec<Vec<Member>> = groups
        .into_iter()
        .map(|g| g.iter().filter_map(|id| members.get(&norm(id)).cloned()).collect::<Vec<_>>())
        .filter(|g| g.len() > 1)
        .collect();
    let (collections, collection_of) = collections_from(&items);
    let mut idx = index_from(groups, generation);
    idx.collections = collections;
    idx.collection_of = collection_of;
    // 1.5.2: sarjat, jotka ovat useassa kansiossa. Virhe ei kaada elokuvien ryhmiä.
    match sarjaryhmat(state).await {
        Ok(sarjat) => {
            for (gi, g) in sarjat.iter().enumerate() {
                for raw in g {
                    idx.sarja_of.insert(norm(raw), gi);
                }
            }
            idx.sarjat = sarjat;
        }
        Err(e) => tracing::warn!(virhe = %e, "sarjojen kopioita ei saatu koottua (sarjat näkyvät erikseen)"),
    }
    Ok(idx)
}

/// 1.5.2: sarjan tunniste ryhmittelyyn: TMDb, sitten TVDB, sitten IMDb.
pub fn sarjan_avain(i: &Value) -> Option<String> {
    let p = i.get("ProviderIds")?;
    for (k, etu) in [("Tmdb", "tmdb"), ("Tvdb", "tvdb"), ("Imdb", "imdb")] {
        if let Some(t) = p.get(k).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty() && *t != "0") {
            return Some(format!("{etu}:{t}"));
        }
    }
    None
}

/// Sarjat samalla tunnisteella (vähintään kaksi), Jellyfinin muodossa.
pub fn ryhmittele_sarjat(items: &[Value]) -> Vec<Vec<String>> {
    let mut by: HashMap<String, Vec<String>> = HashMap::new();
    for i in items {
        if let (Some(k), Some(id)) = (sarjan_avain(i), i.get("Id").and_then(Value::as_str)) {
            by.entry(k).or_default().push(id.to_string());
        }
    }
    let mut g: Vec<Vec<String>> = by.into_values().filter(|g| g.len() > 1).collect();
    for x in &mut g {
        x.sort();
    }
    g.sort();
    g
}

/// Järjestys: eniten jaksoja ensin, tasatilanteessa tunnisteen mukaan (pysyvä).
pub fn jarjesta_sarjat(ryhma: &mut [String], jaksoja: &HashMap<String, i64>) {
    ryhma.sort_by(|a, b| {
        let ja = jaksoja.get(&norm(a)).copied().unwrap_or(0);
        let jb = jaksoja.get(&norm(b)).copied().unwrap_or(0);
        jb.cmp(&ja).then_with(|| a.cmp(b))
    });
}

async fn sarjaryhmat(state: &AppState) -> Result<Vec<Vec<String>>, String> {
    let q = vec![
        ("includeItemTypes", "Series".to_string()),
        ("recursive", "true".to_string()),
        ("fields", "ProviderIds".to_string()),
        ("enableImages", "false".to_string()),
        ("enableUserData", "false".to_string()),
    ];
    let mut all = state.jf.admin(Method::GET, "/Items", &q, None).await.map_err(|e| e.to_string())?;
    // 0.35.1: koko kirjaston lista otetaan vastauksesta (ei kopiota; suurella kirjastolla kymmeniä megatavuja).
    let items = match all.get_mut("Items").map(Value::take) {
        Some(Value::Array(a)) => a,
        _ => Vec::new(),
    };
    let mut ryhmat = ryhmittele_sarjat(&items);
    // Jaksomäärä kopioittain (ryhmissä on vain kymmeniä sarjoja).
    let mut jaksoja = HashMap::new();
    for raw in ryhmat.iter().flatten() {
        let q = vec![
            ("parentId", raw.clone()),
            ("recursive", "true".to_string()),
            ("includeItemTypes", "Episode".to_string()),
            ("limit", "0".to_string()),
            ("enableTotalRecordCount", "true".to_string()),
        ];
        if let Ok(r) = state.jf.admin(Method::GET, "/Items", &q, None).await {
            jaksoja.insert(norm(raw), r.get("TotalRecordCount").and_then(Value::as_i64).unwrap_or(0));
        }
    }
    for g in &mut ryhmat {
        jarjesta_sarjat(g, &jaksoja);
    }
    Ok(ryhmat)
}

/// Taustatehtävä: ryhmät heti, kun Jellyfin on valmis, sitten puolen tunnin välein.
pub async fn run(state: AppState) {
    let mut generation = 0u64;
    loop {
        if !state.jf.status().await.ready {
            tokio::time::sleep(Duration::from_secs(5)).await;
            continue;
        }
        generation += 1;
        let wait = match build(&state, generation).await {
            Ok(idx) => {
                let files: usize = idx.groups.iter().map(Vec::len).sum();
                tracing::info!(ryhmia = idx.groups.len(), tiedostoja = files, kokoelmia = idx.collections.len(), sarjaryhmia = idx.sarjat.len(), "elokuvien versiot koottu");
                state.versions.store(idx).await;
                // Testeissä lyhyempi väli (DEPLEX_VERSIOT_VALI_S), jotta uudet kopiot ryhmittyvät heti.
                std::env::var("DEPLEX_VERSIOT_VALI_S").ok().and_then(|x| x.parse().ok()).map(Duration::from_secs).unwrap_or(REBUILD)
            }
            Err(e) => {
                tracing::warn!(virhe = %e, "elokuvien versioita ei saatu koottua (tuplat näkyvät)");
                RETRY
            }
        };
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = state.versions.kick.notified() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(id: &str, path: &str, w: Option<i64>, lang: Option<&str>) -> Member {
        member_of(&json!({
            "Id": id, "Path": path,
            "MediaStreams": w.map(|w| vec![
                json!({"Type": "Video", "Width": w, "Height": w * 9 / 16, "VideoRangeType": "SDR"}),
                json!({"Type": "Audio", "Language": lang, "IsDefault": true}),
            ]).unwrap_or_default(),
        }))
        .unwrap()
    }

    #[test]
    fn tiedoston_tiedot() {
        assert_eq!(dub_of("/media/elokuvat-suomeksi/Frozen 2.mp4"), Some("fin"));
        assert_eq!(dub_of("/media/elokuvat-saameksi/x.mkv"), Some("sme"));
        assert_eq!(dub_of("/media/elokuvat/x.mkv"), None);
        assert_eq!(part_of("Drunken.Master.1978.DVDRip.XviD.AC3.CD2-WAF"), Some(2));
        assert_eq!(part_of("Elokuva part 1"), Some(1));
        assert_eq!(part_of("Elokuva.pt2"), Some(2));
        assert_eq!(part_of("Cd10 vuotta"), None);
        assert_eq!(part_of("Abcd2"), None);
        assert_eq!(part_of("Coraline"), None);
        assert_eq!(part_of("Hulk.vs.Thor.2009.1080p"), None);
        assert_eq!(quality(Some(3840), Some(1608)), Some("4K"));
        assert_eq!(quality(Some(1920), Some(800)), Some("1080p"));
        assert_eq!(quality(Some(1280), Some(534)), Some("720p"));
        assert_eq!(quality(Some(684), Some(574)), Some("SD"));
        assert_eq!(quality(None, None), None);
        assert_eq!(clean_lang(Some("und")), None);
        assert_eq!(clean_lang(Some("fi")), Some("fin".into()));
        let x = m("AA", "/media/elokuvat/Final.Destination.3.2006.1080p.BluRay.H264.AAC-RARBG.mp4", Some(1920), Some("eng"));
        assert_eq!(x.file, "Final.Destination.3.2006.1080p.BluRay.H264.AAC-RARBG");
        assert_eq!(x.lang.as_deref(), Some("eng"));
        assert_eq!(x.id, "aa");
    }

    #[test]
    fn kokoelmat_tmdb_kokoelmatunnisteella() {
        let items = vec![
            json!({"Id": "a1", "ProviderIds": {"Tmdb": "20352", "TmdbCollection": "86066"}}),
            json!({"Id": "A2-x", "ProviderIds": {"Tmdb": "93456", "TmdbCollection": "86066"}}),
            json!({"Id": "b1", "ProviderIds": {"Tmdb": "1", "TmdbCollection": "999"}}),
            json!({"Id": "c1", "ProviderIds": {"TmdbCollection": ""}}),
            json!({"Id": "c2", "ProviderIds": {"TmdbCollection": "0"}}),
            json!({"Id": "c3", "ProviderIds": {}}),
        ];
        let (by, of) = collections_from(&items);
        assert_eq!(by.len(), 1, "yhden elokuvan kokoelma ja tyhjät pois");
        assert_eq!(by["86066"], vec!["a1".to_string(), "A2-x".to_string()]);
        assert_eq!(of.get("a2x").map(String::as_str), Some("86066"));
        assert!(!of.contains_key("b1"));
    }

    #[test]
    fn ryhmat_tmdb_tunnisteella() {
        let items = vec![
            json!({"Id": "a1", "ProviderIds": {"Tmdb": "920"}}),
            json!({"Id": "a2", "ProviderIds": {"Tmdb": "920"}}),
            json!({"Id": "b1", "ProviderIds": {"Tmdb": "1"}}),
            json!({"Id": "c1", "ProviderIds": {}}),
            json!({"Id": "c2", "ProviderIds": {"Tmdb": ""}}),
            json!({"Id": "c3", "ProviderIds": {"Tmdb": ""}}),
        ];
        assert_eq!(group_by_tmdb(&items), vec![vec!["a1".to_string(), "a2".to_string()]]);
    }

    #[test]
    fn paras_versio_profiilille() {
        // Frozen: englanti 1080p, suomi SD ja suomi 1080p.
        let eng = m("e", "/media/elokuvat/Frozen.2013.1080p.mp4", Some(1920), Some("eng"));
        let fi_sd = m("f1", "/media/elokuvat-suomeksi/Frozen.mp4", Some(852), Some("und"));
        let fi_hd = m("f2", "/media/elokuvat-suomeksi/Frozen (2013).ts", Some(1920), None);
        let idx = index_from(vec![vec![eng.clone(), fi_sd.clone(), fi_hd.clone()]], 1);
        let all: HashSet<String> = ["e", "f1", "f2"].iter().map(|s| s.to_string()).collect();
        let adult = view_from(&idx, all.clone(), false);
        assert_eq!(adult.primary[&0], "e", "aikuiselle alkuperäinen paras kuva");
        assert_eq!(adult.excluded, vec!["f1".to_string(), "f2".to_string()]);
        let child = view_from(&idx, all, true);
        assert_eq!(child.primary[&0], "f2", "lapselle suomeksi puhuttu, paras kuva");
        // Lapsi ei näe englanninkielistä versiota (ikäraja): jäljelle jäävistä paras.
        let child2 = view_from(&idx, ["f1", "f2"].iter().map(|s| s.to_string()).collect(), true);
        assert_eq!(child2.primary[&0], "f2");
        assert_eq!(child2.excluded, vec!["f1".to_string()]);
        // Vain yksi näkyvä versio: ei piiloteta mitään.
        let one = view_from(&idx, ["f1"].iter().map(|s| s.to_string()).collect(), true);
        assert!(one.excluded.is_empty() && one.primary.is_empty());
    }

    #[test]
    fn osat_ja_erottimet() {
        let p1 = m("p1", "/media/elokuvat/Drunken.Master.1978.DVDRip.CD1-WAF.avi", Some(800), None);
        let p2 = m("p2", "/media/elokuvat/Drunken.Master.1978.DVDRip.CD2-WAF.avi", Some(800), None);
        let g1 = m("g1", "/media/elokuvat/The.Good.German[2006]DvDrip[Eng]-aXXo.avi", Some(500), None);
        let g2 = m("g2", "/media/elokuvat/The.Good.Shepherd[2006]DvDrip[Eng]-aXXo.avi", Some(560), None);
        let idx = index_from(vec![vec![p2.clone(), p1.clone()], vec![g1.clone(), g2.clone()]], 1);
        let all: HashSet<String> = ["p1", "p2", "g1", "g2"].iter().map(|s| s.to_string()).collect();
        let v = view_from(&idx, all, false);
        assert_eq!(v.primary[&0], "p1", "osa 1 ensin");
        let vs = versions_json(&idx, &v, "P2", false).unwrap();
        let a = vs.as_array().unwrap();
        assert_eq!(a[0]["id"], "p1");
        assert_eq!(a[0]["part"], 1);
        assert_eq!(a[1]["current"], true);
        assert!(a[0]["hint"].is_null(), "osa erottaa, tiedostonimeä ei tarvita");
        let gs = versions_json(&idx, &v, "g1", false).unwrap();
        let hints: Vec<&str> = gs.as_array().unwrap().iter().filter_map(|x| x["hint"].as_str()).collect();
        assert_eq!(hints.len(), 2, "samannäköiset erotetaan tiedostonimellä");
        assert!(hints.iter().any(|h| h.contains("Good German")));
        assert!(versions_json(&idx, &v, "muu", false).is_none());
    }

    #[test]
    fn etusivun_rivi_paras_versio_ensimmaisen_paikalle() {
        let a = m("a", "/media/elokuvat/A.1080p.mp4", Some(1920), Some("eng"));
        let b = m("b", "/media/elokuvat/A.avi", Some(640), None);
        let idx = index_from(vec![vec![a, b]], 1);
        let v = view_from(&idx, ["a", "b"].iter().map(|s| s.to_string()).collect(), false);
        let raw = vec![json!({"Id": "B"}), json!({"Id": "x"}), json!({"Id": "A"})];
        let ids: Vec<String> = dedupe_raw(raw, &idx, &v).iter().map(|i| i["Id"].as_str().unwrap().to_string()).collect();
        assert_eq!(ids, vec!["A", "x"]);
        let raw = vec![json!({"Id": "b"}), json!({"Id": "y"})];
        let ids: Vec<String> = dedupe_raw(raw, &idx, &v).iter().map(|i| i["Id"].as_str().unwrap().to_string()).collect();
        assert_eq!(ids, vec!["b", "y"], "paras versio ei listalla: piilotettu jää näkyviin");
    }

    #[test]
    fn naytteet_viimeisina() {
        let mut full = m("a", "/media/elokuvat/Star Trek 8 1996 First Contact.mp4", Some(1280), Some("eng"));
        full.minutes = Some(111);
        let mut prev = m("b", "/media/elokuvat/Star Trek 8 1996 First Contact_preview.mp4", Some(1280), Some("eng"));
        prev.minutes = Some(0);
        assert!(prev.sample && !full.sample);
        let idx = index_from(vec![vec![prev, full]], 1);
        let v = view_from(&idx, ["a", "b"].iter().map(|s| s.to_string()).collect(), false);
        assert_eq!(v.primary[&0], "a");
        assert!(is_sample("The Kings.Speech.2010.DVDSCR.XviD.AC3-NYDICsample"));
        assert!(!is_sample("Kuninkaan puhe"));
    }

    #[test]
    fn listan_siivous() {
        let a = m("a", "/media/elokuvat/A.1080p.mp4", Some(1920), Some("eng"));
        let b = m("b", "/media/elokuvat/A.avi", Some(640), None);
        let idx = index_from(vec![vec![a, b]], 1);
        let v = view_from(&idx, ["a", "b"].iter().map(|s| s.to_string()).collect(), false);
        assert_eq!(v.exclude_param().as_deref(), Some("b"));
        let items = vec![json!({"id": "B"}), json!({"id": "x"}), json!({"id": "a"})];
        // Uusimmat-rivi: ensimmäinen esiintymä jää, vaikka se olisi piilotettu versio.
        let kept: Vec<String> = dedupe(items.clone(), &idx, &v, false).iter().map(|i| i["id"].as_str().unwrap().to_string()).collect();
        assert_eq!(kept, vec!["B", "x"]);
        let kept: Vec<String> = dedupe(items, &idx, &v, true).iter().map(|i| i["id"].as_str().unwrap().to_string()).collect();
        assert_eq!(kept, vec!["x", "a"]);
    }
}

/// Tuotannon aineistolla: `VERSIOT_AINEISTO=elokuvat.json cargo test aineisto -- --ignored --nocapture`.
#[cfg(test)]
mod aineisto {
    use super::*;

    #[test]
    #[ignore]
    fn aineisto() {
        let path = std::env::var("VERSIOT_AINEISTO").expect("VERSIOT_AINEISTO");
        let d: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let items = d["Items"].as_array().unwrap().clone();
        let by_id: HashMap<String, &Value> = items.iter().map(|i| (norm(i["Id"].as_str().unwrap()), i)).collect();
        let groups: Vec<Vec<Member>> = group_by_tmdb(&items)
            .into_iter()
            .map(|g| g.iter().filter_map(|id| member_of(by_id[&norm(id)])).collect())
            .collect();
        let idx = index_from(groups, 1);
        let all: HashSet<String> = idx.groups.iter().flatten().map(|m| m.id.clone()).collect();
        let adult = view_from(&idx, all.clone(), false);
        let child = view_from(&idx, all, true);
        println!("ryhmiä {}, piilotettavia aikuinen {} / lapsi {}, param {} merkkiä", idx.groups.len(), adult.excluded.len(), child.excluded.len(), adult.exclude_param().map(|p| p.len()).unwrap_or(0));
        let name = |id: &str| by_id[&norm(id)]["Name"].as_str().unwrap_or("").to_string();
        let mut diff = 0;
        for (gi, _) in idx.groups.iter().enumerate() {
            if adult.primary[&gi] != child.primary[&gi] {
                diff += 1;
            }
        }
        println!("lapsen ja aikuisen paras eroaa {diff} ryhmässä");
        let mut hints = 0;
        let mut parts = 0;
        for (gi, g) in idx.groups.iter().enumerate() {
            let vs = versions_json(&idx, &adult, &g[0].raw_id, false).unwrap();
            let a = vs.as_array().unwrap();
            hints += a.iter().filter(|x| !x["hint"].is_null()).count();
            parts += a.iter().filter(|x| !x["part"].is_null()).count();
            let show = ["Inside Out", "Aladdin"].iter().any(|n| name(&g[0].raw_id).contains(n))
            || a.iter().any(|x| !x["part"].is_null() || !x["hint"].is_null());
            if show {
                println!("-- {} (aikuinen {}, lapsi {})", name(&g[0].raw_id), adult.primary[&gi], child.primary[&gi]);
                for x in a {
                    let f = idx.groups[gi].iter().find(|m| m.raw_id == x["id"].as_str().unwrap()).map(|m| m.file.clone()).unwrap_or_default();
                    println!("   {} {} hdr={} osa={} vihje={} | {}", x["language"], x["quality"], x["hdr"], x["part"], !x["hint"].is_null(), f.chars().take(60).collect::<String>());
                }
            }
        }
        println!("erottimia (tiedostonimi) {hints}, osia {parts}");
    }
}
