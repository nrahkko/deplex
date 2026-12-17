//! Tekoäly, osa B (0.39.0): valinnainen kielimalli — lisätietoa nimikkeistä ja vinkit katsottavaksi.
//!
//! **Valinnainen kaikilla tasoilla** (päätökset 15.12.2026):
//! - **Palvelin:** ei käytössä ennen kuin ylläpitäjä antaa mallin osoitteen (Ylläpito → Palvelimen asetukset →
//!   Tekoäly → Kielimalli) tai `DEPLEX_AI_CHAT_URL`:n. Poisto (`DELETE /api/admin/kielimalli`) poistaa asetukset,
//!   avaimen ja profiilien valinnat.
//! - **Kyvyt:** ylläpitäjä sallii lisätiedon ja vinkit erikseen; lapsiprofiileille vain erikseen sallittuna.
//! - **Profiili:** jokainen kytkee kyvyt itseltään pois (Asetukset → Yksityisyys).
//! - **Pilvi:** osoite luokitellaan paikalliseksi (oma verkko, `localhost`, kontin nimi) tai pilveksi. Pilvi vaatii
//!   ylläpitäjän erillisen vahvistuksen *ja* jokaisen profiilin oman hyväksynnän tälle palvelulle ennen ensimmäistä
//!   viestiä; käyttöliittymä näyttää aina, minne viestit menevät. Palvelun vaihto vaatii uuden hyväksynnän.
//!
//! **Mitä mallille lähtee:** nimikkeen tiedot (nimi, vuosi, lajityypit, kuvaus, tekijät) ja käyttäjän kysymys;
//! vinkeissä lisäksi profiilin viimeksi katsottujen ja suosikkien *nimet* sekä ehdokkaat kirjastosta. Ei profiilin
//! tai tilin nimeä, ei osoitteita, ei muita profiileja. Ehdokkaat haetaan profiilin omalla Jellyfin-käyttäjällä, ja
//! mallin vastauksesta hyväksytään vain ehdokkaiden tunnisteet, joten ikärajat pätevät. Viestejä ei kirjata lokiin.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::{extract::State, http::StatusCode, Json};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{json, Value};
use url::Url;
use uuid::Uuid;

use crate::auth::session::{AdminAuth, Auth, Viewer};
use crate::db::Profile;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

const TARKOITUS: &str = "jarjestelma:kielimalli";
/// Pyyntöjä profiilia kohden kymmenessä minuutissa.
const RAJA: usize = 30;
const MAX_KYSYMYS: usize = 500;
const MAX_TOIVE: usize = 300;

fn env(nimi: &str) -> Option<String> {
    std::env::var(nimi).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

#[derive(Debug, Clone, Default)]
pub struct Asetukset {
    pub url: String,
    pub malli: String,
    pub avain: Option<String>,
    pub lisatieto: bool,
    pub vinkit: bool,
    pub lapset: bool,
    /// Pilvipalvelun isäntä, jonka ylläpitäjä on vahvistanut (pilven käyttöön vaaditaan sama isäntä).
    pub pilvi_vahvistettu: Option<String>,
    /// Ympäristömuuttujista: osoitetta ja avainta ei voi muuttaa käyttöliittymästä.
    pub lukittu: bool,
}

impl Asetukset {
    pub fn isanta(&self) -> String {
        Url::parse(&self.url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default()
    }
    pub fn pilvi(&self) -> bool {
        on_pilvi(&self.url)
    }
    /// Käytössä: osoite annettu ja pilvessä ylläpitäjän vahvistus tälle isännälle.
    pub fn kaytossa(&self) -> bool {
        !self.url.is_empty() && (!self.pilvi() || self.pilvi_vahvistettu.as_deref() == Some(self.isanta().as_str()))
    }
}

/// Paikallinen = oma verkko: `localhost`, kontin nimi (ei pistettä), `.local`/`.lan`/`.home.arpa`/`.internal`, yksityiset
/// IPv4-osoitteet (myös 100.64/10, jota mesh-verkot käyttävät) ja IPv6:n paikalliset. Kaikki muu on pilveä.
pub fn on_pilvi(url: &str) -> bool {
    let Ok(u) = Url::parse(url) else { return true };
    let Some(host) = u.host_str() else { return true };
    let host = host.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    if let Ok(ip) = host.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v) => {
                let o = v.octets();
                !(v.is_loopback() || v.is_private() || v.is_link_local() || (o[0] == 100 && (64..128).contains(&o[1])))
            }
            IpAddr::V6(v) => {
                let s = v.segments()[0];
                !(v.is_loopback() || (s & 0xfe00) == 0xfc00 || (s & 0xffc0) == 0xfe80)
            }
        };
    }
    if host == "localhost" || !host.contains('.') {
        return false;
    }
    !["local", "lan", "home.arpa", "internal", "localhost"].iter().any(|t| host.ends_with(&format!(".{t}")))
}

fn chat_osoite(url: &str) -> String {
    let u = url.trim_end_matches('/');
    if u.ends_with("/chat/completions") {
        u.to_string()
    } else if u.ends_with("/v1") {
        format!("{u}/chat/completions")
    } else {
        format!("{u}/v1/chat/completions")
    }
}

pub async fn lue(state: &AppState) -> Asetukset {
    let rivi: Option<(Value, Option<Vec<u8>>)> =
        sqlx::query_as("select arvo, salattu from jarjestelma_asetus where ryhma = 'kielimalli'").fetch_optional(&state.db).await.ok().flatten();
    let (arvo, salattu) = rivi.unwrap_or((json!({}), None));
    let mut a = Asetukset {
        url: arvo["url"].as_str().unwrap_or_default().to_string(),
        malli: arvo["malli"].as_str().unwrap_or_default().to_string(),
        avain: salattu.and_then(|s| state.keys.open_at_rest(TARKOITUS, &s)).and_then(|b| String::from_utf8(b).ok()),
        lisatieto: arvo["lisatieto"].as_bool().unwrap_or(true),
        vinkit: arvo["vinkit"].as_bool().unwrap_or(true),
        lapset: arvo["lapset"].as_bool().unwrap_or(false),
        pilvi_vahvistettu: arvo["pilviVahvistettu"].as_str().map(str::to_string),
        lukittu: false,
    };
    if let Some(u) = env("DEPLEX_AI_CHAT_URL") {
        a.url = u;
        a.lukittu = true;
        if let Some(m) = env("DEPLEX_AI_CHAT_MODEL") {
            a.malli = m;
        }
        let avain = env("DEPLEX_AI_CHAT_KEY")
            .or_else(|| env("DEPLEX_AI_CHAT_KEY_FILE").and_then(|f| std::fs::read_to_string(f).ok()).map(|s| s.trim().to_string()));
        if avain.is_some() {
            a.avain = avain;
        }
    }
    a
}

// ------------------------------------------------------------ profiili

#[derive(Debug, Clone, Default)]
struct ProfiilinValinnat {
    lisatieto: Option<bool>,
    vinkit: Option<bool>,
    pilvi: Option<String>,
}

async fn valinnat(state: &AppState, p: Uuid) -> ProfiilinValinnat {
    let r: Option<(Option<bool>, Option<bool>, Option<String>)> =
        sqlx::query_as("select kielimalli_lisatieto, kielimalli_vinkit, kielimalli_pilvi from profile_tekoaly where profile_id = $1")
            .bind(p)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
    r.map(|(lisatieto, vinkit, pilvi)| ProfiilinValinnat { lisatieto, vinkit, pilvi }).unwrap_or_default()
}

/// Mitä tämä profiili saa käyttää (palvelimen sallimat ∩ profiilin omat; lapsille vain sallittuna).
struct Oikeus {
    a: Asetukset,
    lisatieto: bool,
    vinkit: bool,
    hyvaksytty: bool,
    sallittu: bool,
    oma_lisatieto: bool,
    oma_vinkit: bool,
}

async fn oikeus(state: &AppState, p: &Profile) -> Oikeus {
    let a = lue(state).await;
    let v = valinnat(state, p.id).await;
    let sallittu = a.kaytossa() && (p.kind != "child" || a.lapset);
    let oma_lisatieto = v.lisatieto.unwrap_or(true);
    let oma_vinkit = v.vinkit.unwrap_or(true);
    let hyvaksytty = !a.pilvi() || v.pilvi.as_deref() == Some(a.isanta().as_str());
    Oikeus {
        lisatieto: sallittu && a.lisatieto && oma_lisatieto,
        vinkit: sallittu && a.vinkit && oma_vinkit,
        hyvaksytty,
        sallittu,
        oma_lisatieto,
        oma_vinkit,
        a,
    }
}

/// `/api/me`:n `aiChat`-osa.
pub async fn me_json(state: &AppState, p: Option<&Profile>) -> Value {
    let Some(p) = p else { return json!({ "available": false }) };
    let o = oikeus(state, p).await;
    if !o.sallittu {
        return json!({ "available": false });
    }
    json!({
        "available": true,
        "cloud": o.a.pilvi(),
        "host": o.a.isanta(),
        "consent": o.hyvaksytty,
        "info": o.lisatieto,
        "tips": o.vinkit,
        "serverInfo": o.a.lisatieto,
        "serverTips": o.a.vinkit,
        "ownInfo": o.oma_lisatieto,
        "ownTips": o.oma_vinkit,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfiiliMuutos {
    lisatieto: Option<bool>,
    vinkit: Option<bool>,
    /// true = hyväksyy nykyisen pilvipalvelun; false = peruu hyväksynnän.
    pilvi_hyvaksytty: Option<bool>,
}

/// `PUT /api/me/kielimalli`: profiilin omat valinnat ja pilvipalvelun hyväksyntä (ei vaadi PIN-koodia).
pub async fn aseta_profiili(State(state): State<AppState>, auth: Auth, Json(b): Json<ProfiiliMuutos>) -> AppResult<StatusCode> {
    let p = auth.profile.clone().ok_or(AppError::ProfileRequired)?;
    let a = lue(&state).await;
    let pilvi: Option<Option<String>> = match b.pilvi_hyvaksytty {
        Some(true) if a.pilvi() && a.kaytossa() => Some(Some(a.isanta())),
        Some(true) => return Err(AppError::BadRequest("hyväksyttävää pilvipalvelua ei ole".into())),
        Some(false) => Some(None),
        None => None,
    };
    sqlx::query(
        "insert into profile_tekoaly (profile_id, kielimalli_lisatieto, kielimalli_vinkit, kielimalli_pilvi)
         values ($1, $2, $3, $4)
         on conflict (profile_id) do update set
             kielimalli_lisatieto = coalesce($2, profile_tekoaly.kielimalli_lisatieto),
             kielimalli_vinkit = coalesce($3, profile_tekoaly.kielimalli_vinkit),
             kielimalli_pilvi = case when $5 then $4 else profile_tekoaly.kielimalli_pilvi end,
             paivitetty = now()",
    )
    .bind(p.id)
    .bind(b.lisatieto)
    .bind(b.vinkit)
    .bind(pilvi.clone().flatten())
    .bind(pilvi.is_some())
    .execute(&state.db)
    .await
    .map_err(|e| AppError::Internal(e.into()))?;
    if let Some(h) = pilvi {
        crate::db::audit(&state.db, Some(auth.account.id), Some(p.id), "kielimalli_pilvi_hyvaksynta", json!({ "palvelu": h })).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

// ------------------------------------------------------------ mallikutsu

fn rajoitin() -> &'static Mutex<HashMap<Uuid, VecDeque<Instant>>> {
    static R: OnceLock<Mutex<HashMap<Uuid, VecDeque<Instant>>>> = OnceLock::new();
    R.get_or_init(Default::default)
}

fn tarkista_raja(p: Uuid) -> AppResult<()> {
    let mut m = rajoitin().lock().unwrap();
    let q = m.entry(p).or_default();
    let nyt = Instant::now();
    while q.front().is_some_and(|t| nyt.duration_since(*t) > Duration::from_secs(600)) {
        q.pop_front();
    }
    if q.len() >= RAJA {
        return Err(AppError::TooMany("tekoälypyyntöjä on liikaa: odota hetki"));
    }
    q.push_back(nyt);
    Ok(())
}

fn http() -> &'static reqwest::Client {
    static H: OnceLock<reqwest::Client> = OnceLock::new();
    H.get_or_init(|| reqwest::Client::builder().timeout(Duration::from_secs(180)).build().expect("http-asiakas"))
}

/// Mallikutsun virhe: koodi, jonka käyttöliittymä kääntää (`timeout`, `unreachable`, `key`, `notFound`, `quota`,
/// `status`, `unreadable`, `empty`), ja palvelimen HTTP-tila. Ei viestien sisältöä.
#[derive(Debug, Clone, Copy)]
struct MalliVirhe {
    koodi: &'static str,
    tila: Option<u16>,
}

impl MalliVirhe {
    fn json(self) -> Value {
        json!({ "error": self.koodi, "httpStatus": self.tila })
    }
}

/// Vastausten tokenirajat. 0.40.2: ennen 400 / 500 / 10, jolloin ajatteleva malli käytti koko rajan ajatteluun
/// ja vastaus jäi tyhjäksi (ja *Testaa* näytti virhettä, vaikka malli toimi). Raja on vain yläraja: ajattelematon
/// malli vastaa yhtä lyhyesti kuin ennenkin, koska kehote pyytää lyhyttä vastausta.
const VASTAUS_TOKENIT: u32 = 2000;
const VINKKI_TOKENIT: u32 = 2400;
const TESTI_TOKENIT: u32 = 600;

/// Yksi kysymys mallille.
async fn kysy(a: &Asetukset, viestit: Vec<Value>, max_tokens: u32) -> Result<String, MalliVirhe> {
    match kysy_kerran(a, &viestit, max_tokens, false).await {
        // 0.40.2: OpenAI:n ajattelevat mallit (o-sarja, gpt-5) hylkäävät `max_tokens`-kentän ja muun kuin oletuslämpötilan
        // (400). Silloin kysytään kerran uudelleen `max_completion_tokens`-kentällä ilman lämpötilaa.
        Err(Uudelleen) => kysy_kerran(a, &viestit, max_tokens, true).await.map_err(|e| match e {
            Uudelleen => MalliVirhe { koodi: "status", tila: Some(400) },
            Virhe(v) => v,
        }),
        Err(Virhe(v)) => Err(v),
        Ok(t) => Ok(t),
    }
}

enum Yritys {
    Uudelleen,
    Virhe(MalliVirhe),
}
use Yritys::{Uudelleen, Virhe};

async fn kysy_kerran(a: &Asetukset, viestit: &[Value], max_tokens: u32, uudet_kentat: bool) -> Result<String, Yritys> {
    let v = |koodi, tila| Virhe(MalliVirhe { koodi, tila });
    let mut runko = json!({
        "model": if a.malli.is_empty() { "default" } else { a.malli.as_str() },
        "messages": viestit,
        "stream": false,
    });
    if uudet_kentat {
        runko["max_completion_tokens"] = json!(max_tokens);
    } else {
        runko["temperature"] = json!(0.4);
        runko["max_tokens"] = json!(max_tokens);
    }
    let mut req = http().post(chat_osoite(&a.url)).json(&runko);
    if let Some(k) = &a.avain {
        req = req.bearer_auth(k);
    }
    let r = req.send().await.map_err(|e| v(if e.is_timeout() { "timeout" } else { "unreachable" }, None))?;
    let tila = r.status();
    if !tila.is_success() {
        let t = Some(tila.as_u16());
        if tila.as_u16() == 400 && !uudet_kentat {
            let teksti = r.text().await.unwrap_or_default();
            if teksti.contains("max_completion_tokens") || teksti.contains("temperature") {
                return Err(Uudelleen);
            }
            return Err(v("status", t));
        }
        return Err(match tila.as_u16() {
            401 | 403 => v("key", t),
            404 => v("notFound", t),
            429 => v("quota", t),
            _ => v("status", t),
        });
    }
    let d: Value = r.json().await.map_err(|_| v("unreadable", None))?;
    vastaus(&d).map_err(|koodi| v(koodi, None))
}

/// 0.40.2: vastauksen teksti ilman mallin ajattelua. Ajattelevat mallit (DeepSeek R1/V4 Pro, Qwen3, gpt-oss…)
/// antavat päättelyn joko omassa kentässään (`reasoning_content`, `reasoning`) tai tekstin alussa
/// `<think>…</think>`-lohkona; lohko poistetaan. Jos teksti jäi tyhjäksi, koska tokenit loppuivat kesken ajattelun,
/// virhe on `length` (eikä `empty`), jotta ylläpitäjä näkee syyn.
fn vastaus(d: &Value) -> Result<String, &'static str> {
    let valinta = &d["choices"][0];
    let raaka = valinta["message"]["content"].as_str().unwrap_or_default();
    let teksti = ilman_ajattelua(raaka);
    if !teksti.is_empty() {
        return Ok(teksti);
    }
    if valinta["finish_reason"].as_str() == Some("length") {
        return Err("length");
    }
    Err("empty")
}

fn ilman_ajattelua(s: &str) -> String {
    let mut t = s.trim();
    // Avoin lohko ilman loppua = koko teksti oli ajattelua.
    for (alku, loppu) in [("<think>", "</think>"), ("<thinking>", "</thinking>")] {
        if let Some(rest) = t.strip_prefix(alku) {
            t = match rest.find(loppu) {
                Some(i) => rest[i + loppu.len()..].trim(),
                None => "",
            };
        }
    }
    t.to_string()
}

fn kielen_nimi(kieli: &str) -> &'static str {
    match kieli {
        "fi" => "suomeksi (Finnish)",
        "se" => "in North Sámi (davvisámegiella); if you cannot, in Finnish",
        "sv" => "in Swedish",
        "nb" => "in Norwegian Bokmål",
        "de" => "in German",
        "zh" => "in Simplified Chinese",
        _ => "in English",
    }
}

/// Nimikkeen tiedot mallille (vain kuvaavat tiedot; ei katselutietoja).
fn kuvaus(i: &Value) -> String {
    let lista = |k: &str, n: usize| -> String {
        i[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().or_else(|| x["Name"].as_str())).take(n).collect::<Vec<_>>().join(", ")
    };
    let mut s = format!("{}", i["Name"].as_str().unwrap_or_default());
    if let Some(v) = i["ProductionYear"].as_u64() {
        s.push_str(&format!(" ({v})"));
    }
    let tyyppi = match i["Type"].as_str() {
        Some("Series") => "series",
        Some("Episode") => "episode",
        _ => "film",
    };
    s.push_str(&format!("\nType: {tyyppi}"));
    if let Some(sarja) = i["SeriesName"].as_str() {
        s.push_str(&format!("\nSeries: {sarja}"));
    }
    for (otsikko, k, n) in [("Genres", "Genres", 5), ("Studios", "Studios", 3), ("People", "People", 8)] {
        let l = lista(k, n);
        if !l.is_empty() {
            s.push_str(&format!("\n{otsikko}: {l}"));
        }
    }
    if let Some(r) = i["OfficialRating"].as_str() {
        s.push_str(&format!("\nAge rating: {r}"));
    }
    if let Some(o) = i["Overview"].as_str() {
        s.push_str(&format!("\nDescription: {}", o.chars().take(1200).collect::<String>()));
    }
    s
}

fn tarkista_kieli(k: Option<&str>) -> String {
    k.filter(|k| k.len() <= 3 && k.bytes().all(|b| b.is_ascii_lowercase())).unwrap_or("en").to_string()
}

fn malli_json(a: &Asetukset) -> Value {
    json!({ "cloud": a.pilvi(), "host": a.isanta(), "model": a.malli })
}

// ------------------------------------------------------------ lisätieto

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LisatietoPyynto {
    item_id: String,
    kysymys: Option<String>,
    kieli: Option<String>,
}

/// `POST /api/tekoaly/lisatieto`: taustatietoa nimikkeestä tai vastaus yhteen kysymykseen (ei juonipaljastuksia).
pub async fn lisatieto(State(state): State<AppState>, v: Viewer, Json(b): Json<LisatietoPyynto>) -> AppResult<Json<Value>> {
    let o = oikeus(&state, &v.profile).await;
    if !o.lisatieto {
        return Err(AppError::Forbidden("lisätieto ei ole käytössä"));
    }
    if !o.hyvaksytty {
        return Err(AppError::Conflict("pilvipalvelun hyväksyntä puuttuu"));
    }
    crate::media::check_id(&b.item_id)?;
    let kysymys = b.kysymys.as_deref().map(str::trim).filter(|k| !k.is_empty());
    if kysymys.is_some_and(|k| k.chars().count() > MAX_KYSYMYS) {
        return Err(AppError::BadRequest("kysymys on liian pitkä".into()));
    }
    tarkista_raja(v.profile.id)?;
    // Profiilin omalla käyttäjällä: kohde, jota profiili ei näe, ei mene mallille.
    let q = [
        crate::media::uid(&v),
        ("ids", b.item_id.clone()),
        ("fields", "Overview,Genres,People,Studios,ProductionYear,OfficialRating,SeriesName".into()),
        ("enableImages", "false".into()),
    ];
    let r = crate::media::call(&state, &v, Method::GET, "/Items", &q, None).await?;
    let Some(item) = r["Items"].as_array().and_then(|a| a.first()).cloned() else { return Err(AppError::NotFound) };
    let kieli = tarkista_kieli(b.kieli.as_deref());
    let jarjestelma = format!(
        "You help viewers of a home media library. Answer {}, in at most 150 words, in plain text without headings. \
         Give background and context (production, reception, what kind of experience it is). Never reveal plot twists or \
         the ending. If you are not sure about a fact, say so instead of guessing. Answer only about this title.",
        kielen_nimi(&kieli)
    );
    let kayttaja = format!(
        "{}\n\nQuestion: {}",
        kuvaus(&item),
        kysymys.unwrap_or("Tell me about the background of this title and what makes it worth watching.")
    );
    tracing::info!(tapahtuma = "kielimalli_lisatieto", pilvi = o.a.pilvi(), "kielimallin lisätieto");
    match kysy(&o.a, vec![json!({ "role": "system", "content": jarjestelma }), json!({ "role": "user", "content": kayttaja })], VASTAUS_TOKENIT).await {
        Ok(vastaus) => Ok(Json(json!({ "answer": vastaus, "model": malli_json(&o.a) }))),
        Err(e) => {
            tracing::warn!(tapahtuma = "kielimalli_virhe", koodi = e.koodi, tila = e.tila, "kielimalli ei vastannut");
            let mut j = e.json();
            j["model"] = malli_json(&o.a);
            Ok(Json(j))
        }
    }
}

// ------------------------------------------------------------ vinkit

#[derive(Deserialize)]
pub struct VinkkiPyynto {
    toive: Option<String>,
    kieli: Option<String>,
}

async fn profiilin_kohteet(state: &AppState, v: &Viewer, lisa: &[(&'static str, String)]) -> AppResult<Vec<Value>> {
    let mut q = vec![
        crate::media::uid(v),
        ("recursive", "true".into()),
        ("includeItemTypes", "Movie,Series".into()),
        ("fields", "Overview,Genres,ProductionYear".into()),
        ("enableImages", "false".into()),
        ("enableUserData", "true".into()),
        ("enableTotalRecordCount", "false".into()),
    ];
    q.extend(lisa.iter().cloned());
    Ok(crate::media::call(state, v, Method::GET, "/Items", &q, None).await?["Items"].as_array().cloned().unwrap_or_default())
}

/// Ensimmäinen JSON-olio tekstistä (mallit lisäävät joskus selityksiä tai koodiaitoja).
fn json_vastauksesta(t: &str) -> Option<Value> {
    let alku = t.find('{')?;
    let loppu = t.rfind('}')?;
    serde_json::from_str(&t[alku..=loppu]).ok()
}

/// `POST /api/tekoaly/vinkit`: enintään viisi vinkkiä profiilin omasta kirjastosta perusteluineen.
pub async fn vinkit(State(state): State<AppState>, v: Viewer, Json(b): Json<VinkkiPyynto>) -> AppResult<Json<Value>> {
    let o = oikeus(&state, &v.profile).await;
    if !o.vinkit {
        return Err(AppError::Forbidden("vinkit eivät ole käytössä"));
    }
    if !o.hyvaksytty {
        return Err(AppError::Conflict("pilvipalvelun hyväksyntä puuttuu"));
    }
    let toive = b.toive.as_deref().map(str::trim).filter(|t| !t.is_empty());
    if toive.is_some_and(|t| t.chars().count() > MAX_TOIVE) {
        return Err(AppError::BadRequest("toive on liian pitkä".into()));
    }
    tarkista_raja(v.profile.id)?;
    // Mitä profiili on katsonut ja merkinnyt suosikiksi: vain nimet mallille.
    let katsotut = profiilin_kohteet(&state, &v, &[("isPlayed", "true".into()), ("sortBy", "DatePlayed".into()), ("sortOrder", "Descending".into()), ("limit", "12".into())]).await?;
    let suosikit = profiilin_kohteet(&state, &v, &[("filters", "IsFavorite".into()), ("limit", "8".into())]).await?;
    // Ehdokkaat: toiveen mukaan merkityshausta (jos käytössä), muuten satunnaiset katsomattomat.
    let mut ehdokkaat: Vec<Value> = Vec::new();
    if let Some(t) = toive {
        if let Some(ids) = crate::tekoaly::lahimmat(t, 60).await {
            if !ids.is_empty() {
                ehdokkaat = profiilin_kohteet(&state, &v, &[("ids", ids.join(","))]).await?;
                let jarjestys: HashMap<&str, usize> = ids.iter().enumerate().map(|(n, i)| (i.as_str(), n)).collect();
                ehdokkaat.sort_by_key(|i| i["Id"].as_str().and_then(|x| jarjestys.get(x)).copied().unwrap_or(usize::MAX));
            }
        }
    }
    if ehdokkaat.len() < 10 {
        let lisaa = profiilin_kohteet(&state, &v, &[("isPlayed", "false".into()), ("sortBy", "Random".into()), ("limit", "60".into())]).await?;
        for i in lisaa {
            if !ehdokkaat.iter().any(|x| x["Id"] == i["Id"]) {
                ehdokkaat.push(i);
            }
        }
    }
    ehdokkaat.retain(|i| !i["UserData"]["Played"].as_bool().unwrap_or(false));
    ehdokkaat.truncate(60);
    if ehdokkaat.is_empty() {
        return Ok(Json(json!({ "items": [], "model": malli_json(&o.a) })));
    }
    // Lyhyet tunnisteet (k1, k2 …) mallille: lyhyempi viesti, eikä malli voi keksiä kirjaston ulkopuolisia tunnisteita.
    let rivit: Vec<String> = ehdokkaat
        .iter()
        .enumerate()
        .map(|(n, i)| {
            let lajit = i["Genres"].as_array().into_iter().flatten().filter_map(Value::as_str).take(3).collect::<Vec<_>>().join(", ");
            let kuvaus: String = i["Overview"].as_str().unwrap_or_default().chars().take(160).collect();
            format!("k{} | {} ({}) | {} | {}", n + 1, i["Name"].as_str().unwrap_or_default(), i["ProductionYear"].as_u64().map(|y| y.to_string()).unwrap_or_default(), lajit, kuvaus)
        })
        .collect();
    let nimet = |l: &[Value]| l.iter().filter_map(|i| i["Name"].as_str()).collect::<Vec<_>>().join("; ");
    let kieli = tarkista_kieli(b.kieli.as_deref());
    let jarjestelma = format!(
        "You recommend what to watch from a home media library. Choose at most 5 titles ONLY from the candidate list, \
         using their k-numbers. Give each a one-sentence reason {} that relates to the viewer's wish or taste. \
         Never reveal plot twists. Reply with JSON only: {{\"picks\":[{{\"k\":\"k3\",\"reason\":\"...\"}}]}}",
        kielen_nimi(&kieli)
    );
    let kayttaja = format!(
        "Recently watched: {}\nFavourites: {}\nWish: {}\n\nCandidates (k | title (year) | genres | description):\n{}",
        if katsotut.is_empty() { "-".into() } else { nimet(&katsotut) },
        if suosikit.is_empty() { "-".into() } else { nimet(&suosikit) },
        toive.unwrap_or("anything good for tonight"),
        rivit.join("\n")
    );
    tracing::info!(tapahtuma = "kielimalli_vinkit", pilvi = o.a.pilvi(), ehdokkaita = ehdokkaat.len(), "kielimallin vinkit");
    let vastaus = match kysy(&o.a, vec![json!({ "role": "system", "content": jarjestelma }), json!({ "role": "user", "content": kayttaja })], VINKKI_TOKENIT).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(tapahtuma = "kielimalli_virhe", koodi = e.koodi, tila = e.tila, "kielimalli ei vastannut");
            let mut j = e.json();
            j["items"] = json!([]);
            j["model"] = malli_json(&o.a);
            return Ok(Json(j));
        }
    };
    let valinnat: Vec<(usize, String)> = json_vastauksesta(&vastaus)
        .and_then(|j| j["picks"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|p| {
            let n: usize = p["k"].as_str()?.trim().trim_start_matches(['k', 'K']).parse().ok()?;
            let syy: String = p["reason"].as_str().unwrap_or_default().chars().take(300).collect();
            (1..=ehdokkaat.len()).contains(&n).then_some((n - 1, syy))
        })
        .collect();
    if valinnat.is_empty() {
        return Ok(Json(json!({ "items": [], "error": "noPicks", "model": malli_json(&o.a) })));
    }
    let mut ids: Vec<String> = Vec::new();
    let mut syyt: HashMap<String, String> = HashMap::new();
    for (n, syy) in valinnat.into_iter().take(5) {
        if let Some(id) = ehdokkaat[n]["Id"].as_str() {
            if !ids.iter().any(|x| x == id) {
                ids.push(id.to_string());
                syyt.insert(id.to_string(), syy);
            }
        }
    }
    let q = [
        crate::media::uid(&v),
        ("ids", ids.join(",")),
        ("fields", crate::media::LIST_FIELDS.into()),
        ("enableUserData", "true".into()),
        ("imageTypeLimit", "1".into()),
        ("enableImageTypes", crate::media::IMAGE_TYPES.into()),
    ];
    let r = crate::media::call(&state, &v, Method::GET, "/Items", &q, None).await?;
    let mut kohteet: HashMap<String, Value> = crate::media::items_of(&r).into_iter().filter_map(|i| i["id"].as_str().map(|s| (s.to_string(), i.clone()))).collect();
    let items: Vec<Value> = ids
        .iter()
        .filter_map(|id| {
            kohteet.remove(id).map(|mut i| {
                i["reason"] = json!(syyt.get(id).cloned().unwrap_or_default());
                i
            })
        })
        .collect();
    Ok(Json(json!({ "items": items, "model": malli_json(&o.a) })))
}

// ------------------------------------------------------------ ylläpito

fn vain_paaprofiili(a: &Auth) -> AppResult<()> {
    match &a.profile {
        Some(p) if p.is_owner() => Ok(()),
        _ => Err(AppError::Forbidden("kielimallin asetukset muutetaan pääprofiililla")),
    }
}

pub async fn admin_lue(State(state): State<AppState>, AdminAuth(_a): AdminAuth) -> AppResult<Json<Value>> {
    let a = lue(&state).await;
    let hyvaksyneet: i64 = if a.pilvi() {
        sqlx::query_scalar("select count(*) from profile_tekoaly where kielimalli_pilvi = $1").bind(a.isanta()).fetch_one(&state.db).await.unwrap_or(0)
    } else {
        0
    };
    Ok(Json(json!({
        "configured": !a.url.is_empty(),
        "enabled": a.kaytossa(),
        "locked": a.lukittu,
        "url": a.url,
        "model": a.malli,
        "hasKey": a.avain.is_some(),
        "cloud": !a.url.is_empty() && a.pilvi(),
        "host": a.isanta(),
        "cloudConfirmed": a.pilvi_vahvistettu.as_deref() == Some(a.isanta().as_str()),
        "info": a.lisatieto,
        "tips": a.vinkit,
        "children": a.lapset,
        "profilesConsented": hyvaksyneet,
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminMuutos {
    url: Option<String>,
    model: Option<String>,
    /// Tyhjä merkkijono poistaa avaimen; puuttuva säilyttää.
    key: Option<String>,
    info: Option<bool>,
    tips: Option<bool>,
    children: Option<bool>,
    /// Ylläpitäjä vahvistaa pilvipalvelun käytön (osoitteen isännälle).
    confirm_cloud: Option<bool>,
}

fn tarkista_url(u: &str) -> AppResult<()> {
    let p = Url::parse(u).map_err(|_| AppError::BadRequest("osoite muodossa http(s)://palvelin:portti".into()))?;
    if !matches!(p.scheme(), "http" | "https") || p.host_str().is_none() || u.len() > 300 {
        return Err(AppError::BadRequest("osoite muodossa http(s)://palvelin:portti".into()));
    }
    // Avain lähtisi pilveen salaamattomana.
    if p.scheme() == "http" && on_pilvi(u) {
        return Err(AppError::BadRequest("pilvipalvelun osoitteen pitää alkaa https://".into()));
    }
    Ok(())
}

pub async fn admin_aseta(State(state): State<AppState>, AdminAuth(a): AdminAuth, Json(b): Json<AdminMuutos>) -> AppResult<Json<Value>> {
    vain_paaprofiili(&a)?;
    let mut nyt = lue(&state).await;
    if nyt.lukittu && (b.url.is_some() || b.key.is_some() || b.model.is_some()) {
        return Err(AppError::Conflict("osoite on asetettu ympäristömuuttujalla (DEPLEX_AI_CHAT_URL)"));
    }
    if let Some(u) = &b.url {
        let u = u.trim();
        tarkista_url(u)?;
        if u != nyt.url {
            nyt.pilvi_vahvistettu = None;
        }
        nyt.url = u.to_string();
    }
    if let Some(m) = &b.model {
        let m = m.trim();
        if m.len() > 120 || m.chars().any(char::is_control) {
            return Err(AppError::BadRequest("mallin nimi enintään 120 merkkiä".into()));
        }
        nyt.malli = m.to_string();
    }
    if let Some(k) = &b.key {
        let k = k.trim();
        if k.len() > 400 || k.chars().any(char::is_control) {
            return Err(AppError::BadRequest("avain enintään 400 merkkiä".into()));
        }
        nyt.avain = (!k.is_empty()).then(|| k.to_string());
    }
    if nyt.url.is_empty() {
        return Err(AppError::BadRequest("anna mallipalvelimen osoite".into()));
    }
    for (kentta, arvo) in [(&mut nyt.lisatieto, b.info), (&mut nyt.vinkit, b.tips), (&mut nyt.lapset, b.children)] {
        if let Some(v) = arvo {
            *kentta = v;
        }
    }
    match b.confirm_cloud {
        Some(true) if nyt.pilvi() => nyt.pilvi_vahvistettu = Some(nyt.isanta()),
        Some(false) => nyt.pilvi_vahvistettu = None,
        _ => {}
    }
    let arvo = json!({
        "url": if nyt.lukittu { "" } else { nyt.url.as_str() },
        "malli": nyt.malli, "lisatieto": nyt.lisatieto, "vinkit": nyt.vinkit, "lapset": nyt.lapset,
        "pilviVahvistettu": nyt.pilvi_vahvistettu,
    });
    let salattu = (!nyt.lukittu).then(|| nyt.avain.as_ref().map(|k| state.keys.seal_at_rest(TARKOITUS, k.as_bytes()))).flatten();
    sqlx::query(
        "insert into jarjestelma_asetus (ryhma, arvo, salattu) values ('kielimalli', $1, $2)
         on conflict (ryhma) do update set arvo = excluded.arvo, salattu = excluded.salattu, paivitetty = now()",
    )
    .bind(&arvo)
    .bind(salattu)
    .execute(&state.db)
    .await
    .map_err(|e| AppError::Internal(e.into()))?;
    crate::db::audit(
        &state.db,
        Some(a.account.id),
        a.profile.as_ref().map(|p| p.id),
        "kielimalli_asetukset",
        json!({ "palvelu": nyt.isanta(), "pilvi": nyt.pilvi(), "pilviVahvistettu": nyt.pilvi_vahvistettu.is_some(), "lisatieto": nyt.lisatieto, "vinkit": nyt.vinkit, "lapset": nyt.lapset }),
    )
    .await;
    admin_lue(State(state), AdminAuth(a)).await
}

/// Kokeilee mallia lyhyellä kysymyksellä (ei kirjaston tietoja).
pub async fn admin_testi(State(state): State<AppState>, AdminAuth(a): AdminAuth) -> AppResult<Json<Value>> {
    vain_paaprofiili(&a)?;
    let asetukset = lue(&state).await;
    if asetukset.url.is_empty() {
        return Err(AppError::BadRequest("anna ensin mallipalvelimen osoite".into()));
    }
    let alku = Instant::now();
    let r = kysy(&asetukset, vec![json!({ "role": "user", "content": "Reply with the single word: ok" })], TESTI_TOKENIT).await;
    Ok(Json(match r {
        Ok(v) => json!({ "ok": true, "reply": v.chars().take(80).collect::<String>(), "ms": alku.elapsed().as_millis() as u64 }),
        Err(e) => {
            let mut j = e.json();
            j["ok"] = json!(false);
            j
        }
    }))
}

/// Poistaa kielimallin kokonaan: asetukset, avaimen ja profiilien valinnat ja hyväksynnät.
pub async fn admin_poista(State(state): State<AppState>, AdminAuth(a): AdminAuth) -> AppResult<StatusCode> {
    vain_paaprofiili(&a)?;
    sqlx::query("delete from jarjestelma_asetus where ryhma = 'kielimalli'").execute(&state.db).await.map_err(|e| AppError::Internal(e.into()))?;
    sqlx::query("update profile_tekoaly set kielimalli_lisatieto = null, kielimalli_vinkit = null, kielimalli_pilvi = null")
        .execute(&state.db)
        .await
        .map_err(|e| AppError::Internal(e.into()))?;
    crate::db::audit(&state.db, Some(a.account.id), a.profile.as_ref().map(|p| p.id), "kielimalli_poisto", json!({})).await;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    #[test]
    fn ajattelu_pois_vastauksesta() {
        let d = |c: Value, f: &str| json!({ "choices": [{ "message": { "content": c }, "finish_reason": f }] });
        assert_eq!(vastaus(&d(json!("Hei"), "stop")).unwrap(), "Hei");
        assert_eq!(vastaus(&d(json!("<think>pohdin\npitkään</think>\n\nVastaus"), "stop")).unwrap(), "Vastaus");
        assert_eq!(vastaus(&d(json!("<think>kesken"), "length")), Err("length"));
        assert_eq!(vastaus(&d(Value::Null, "length")), Err("length"));
        assert_eq!(vastaus(&d(json!(""), "stop")), Err("empty"));
        // DeepSeek-tyyli: päättely omassa kentässään, sisältö tyhjä, koska raja loppui.
        let r = json!({ "choices": [{ "message": { "content": "", "reasoning_content": "..." }, "finish_reason": "length" }] });
        assert_eq!(vastaus(&r), Err("length"));
    }

    use super::*;

    #[test]
    fn pilviluokitus() {
        for u in ["http://localhost:11434", "http://ollama:11434", "http://192.168.1.20:8080", "http://10.0.0.5", "http://100.70.1.2:11434",
                  "http://kone.local:1234", "http://[::1]:8080", "http://[fd12::1]/v1", "http://palvelin.home.arpa"] {
            assert!(!on_pilvi(u), "{u}");
        }
        for u in ["https://api.openai.com/v1", "https://api.mistral.ai", "https://openrouter.ai/api/v1", "http://8.8.8.8", "eioleosoite"] {
            assert!(on_pilvi(u), "{u}");
        }
    }

    #[test]
    fn osoitteet() {
        assert_eq!(chat_osoite("http://ollama:11434"), "http://ollama:11434/v1/chat/completions");
        assert_eq!(chat_osoite("https://ai.example/api/chat/completions"), "https://ai.example/api/chat/completions");
        assert_eq!(chat_osoite("https://api.openai.com/v1/"), "https://api.openai.com/v1/chat/completions");
        assert_eq!(chat_osoite("https://x/v1/chat/completions"), "https://x/v1/chat/completions");
        assert!(tarkista_url("http://api.openai.com/v1").is_err());
        assert!(tarkista_url("http://ollama:11434").is_ok());
        assert!(tarkista_url("ftp://x").is_err());
    }

    #[test]
    fn json_poiminta() {
        let v = json_vastauksesta("Tässä:\n```json\n{\"picks\":[{\"k\":\"k2\",\"reason\":\"x\"}]}\n```").unwrap();
        assert_eq!(v["picks"][0]["k"], "k2");
        assert!(json_vastauksesta("ei jsonia").is_none());
    }

    #[test]
    fn kaytossa() {
        let mut a = Asetukset { url: "https://api.openai.com/v1".into(), ..Default::default() };
        assert!(!a.kaytossa());
        a.pilvi_vahvistettu = Some("api.openai.com".into());
        assert!(a.kaytossa());
        a.url = "https://muu.example/v1".into();
        assert!(!a.kaytossa());
        let b = Asetukset { url: "http://ollama:11434".into(), ..Default::default() };
        assert!(b.kaytossa());
    }
}
