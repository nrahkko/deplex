//! Omat kanavat suoraan TV:hen (beta.27, päätös 1.11.2026: A, kaikki tilit, pääprofiili).
//!
//! Tilin **pääprofiili** lisää M3U-listan osoitteen. Ydin hakee ja jäsentää listan, ja käyttäjä
//! valitsee kanavat. Valitut kanavat näkyvät **vain saman tilin aikuisten profiileille** (ei koskaan
//! lapsen profiilille) kanavalistan lopussa numeroilla 500–699 (kolme numeroa: TV-sovelluksen
//! numeronäppäimet valitsevat enintään kolminumeroisen kanavan).
//!
//! Toisto kulkee ytimen **läpiviennillä** (kuten Ylen nettilähetys), eli palvelimen ja kodin yhteyden
//! kautta. Siksi **uuden lähetyspalvelimen hyväksyy ylläpitäjä** (Matrix-ilmoitus ja *Asetukset →
//! Kanavalähteet*). Kiinteän listan palvelimet (`DEPLEX_LIVETV_PASSTHROUGH`) ovat hyväksyttyjä, ja
//! ylläpitäjän oma lisäys hyväksytään samalla. Linja 9.10., 20.10. ja 1.11.2026: palvelin ei välitä
//! tarkistamattomia lähteitä.
//!
//! **Sisäverkon suojaus (SSRF):** käyttäjän antamaa osoitetta ei saa käyttää kodin sisäverkon
//! tutkimiseen. Siksi
//! * vain `http`/`https`, ei tunnusta osoitteessa, ei paljasta IP-osoitetta, vain oletusportit,
//!   ei kodin omia verkkotunnuksia (`DEPLEX_LIVETV_OMAT_ESTETYT`);
//! * nimipalvelu hyväksyy vain julkiset osoitteet (`JulkinenNimi`): yksityiset, mesh (100.64/10),
//!   paikalliset ja erikoisosoitteet hylätään yhteyden muodostushetkellä, joten nimen vaihtuminen
//!   kesken (DNS rebinding) ei auta;
//! * listan haussa enintään kolme uudelleenohjausta, jokainen tarkistetaan; lähetyksessä ei yhtään.
//!
//! Lähde ei päivity itsestään (1.11.: vieras taho voisi vaihtaa lähteen): *Päivitä lista* hakee
//! uuden version ja kertoo, mitkä valitut kanavat muuttuivat; käyttäjä päättää.
//!
//! **Yksityiset kanavat (beta.31, päätös 2.11.2026):** pääprofiili voi asettaa tilille erillisen
//! yksityisen PIN-koodin ja merkitä kanavia yksityisiksi. Ne ovat piilossa kaikilta profiileilta
//! (myös pääprofiililta), kunnes PIN syötetään. Avaus koskee yhtä laitetta ja profiilia (istunto +
//! profiili), kestää [`AVAUS_KESTO`] viimeisestä käytöstä, sulkeutuu *Lukitse*-napista ja
//! profiilin vaihdossa, ja on vain muistissa: ytimen uudelleenkäynnistys lukitsee kaiken. Kun PIN
//! on asetettu, myös hallinta (listojen selaus ja valinnat) vaatii avauksen. Yksityisen kanavan
//! nimi ei näy tilastoissa, Chromecastin tilassa eikä ylläpitäjän palvelinpyynnöissä.

use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    auth::session::{AdminAuth, Viewer},
    config::Config,
    error::{AppError, AppResult},
    pin,
    state::AppState,
};

/// Omien kanavien numerot alkavat tästä (Yle ja antenni 1–, muut kanavat 100–199, varakanavat 900–).
pub const NUMERO_ALKU: i32 = 500;
/// Viimeinen numero: 200 kanavaa tiliä kohden (`VALITTUJA_MAX`). Vapautunut numero käytetään uudelleen.
pub const NUMERO_LOPPU: i32 = 699;
/// Listan enimmäiskoko ja kanavamäärä.
const LISTA_MAX: usize = 5 * 1024 * 1024;
const KANAVIA_MAX: usize = 5000;
/// Tiliä kohden.
const LAHTEITA_MAX: i64 = 10;
const VALITTUJA_MAX: i64 = 200;
/// Yhdellä valinnalla lisättäviä (kukin kokeillaan).
const LISAYS_MAX: usize = 50;
/// Toistokoe: soittolistat ja ensimmäisen palan alku.
const SOITTOLISTA_MAX: usize = 4 * 1024 * 1024;
const PALA_MAX: usize = 64 * 1024;
const KOE_AIKA: Duration = Duration::from_secs(12);
const SIVU: i64 = 100;
/// Yksityisten kanavien avaus: 30 minuuttia viimeisestä käytöstä (avaus, yksityisen kanavan
/// toiston aloitus tai hallinnan toiminto; kanavalistan päivitys ei pidennä).
pub const AVAUS_KESTO: Duration = Duration::from_secs(30 * 60);
/// Yksityisen kanavan nimi tilastoissa ja Chromecastin tilassa.
pub const YKSITYINEN_NIMI: &str = "Yksityinen kanava";

// ------------------------------------------------------------ verkko

/// Omien kanavien verkkoyhteydet ja hyväksyttyjen palvelinten välimuisti.
pub struct Omat {
    /// Listan haku: enintään kolme tarkistettua uudelleenohjausta.
    pub lista_http: reqwest::Client,
    /// Lähetys (toistokoe ja läpivienti): ei uudelleenohjauksia, koska läpivienti seuraa
    /// soittolistan hakemistoa samalla palvelimella.
    pub virta_http: reqwest::Client,
    hyvaksytyt: RwLock<HashSet<String>>,
    dev: bool,
    estetyt: Vec<String>,
    /// Yksityisten kanavien avaukset istunnoittain (vain muistissa).
    avaukset: Mutex<HashMap<Uuid, Avaus>>,
    /// beta.34: läpiviennissä havaitut hyväksymättömät palvelimet (ei kirjata joka soittolistalla).
    havaitut: Mutex<HashMap<String, Instant>>,
}

/// beta.34: sama havaittu palvelin kirjataan enintään kerran tässä ajassa.
const HAVAINTO_VALI: Duration = Duration::from_secs(600);

/// Avaus koskee istuntoa (laite tai selain) ja sen aktiivista profiilia.
#[derive(Clone, Copy)]
struct Avaus {
    profiili: Uuid,
    asti: Instant,
    asti_utc: OffsetDateTime,
}

impl Omat {
    pub fn new(cfg: &Config) -> anyhow::Result<Self> {
        let dev = cfg.dev_mode;
        let estetyt = cfg.livetv.omat_estetyt.clone();
        let resolver = Arc::new(JulkinenNimi { dev });
        let ua = concat!("deplex/", env!("CARGO_PKG_VERSION"));
        let est = estetyt.clone();
        let lista_http = reqwest::Client::builder()
            .no_proxy()
            .dns_resolver(resolver.clone())
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(20))
            .user_agent(ua)
            .redirect(reqwest::redirect::Policy::custom(move |a| {
                if a.previous().len() >= 3 {
                    a.error("liian monta uudelleenohjausta")
                } else if let Err(syy) = tarkista_osoite(a.url(), dev, &est) {
                    a.error(format!("uudelleenohjaus estetty: {syy}"))
                } else {
                    a.follow()
                }
            }))
            .build()?;
        let virta_http = reqwest::Client::builder()
            .no_proxy()
            .dns_resolver(resolver)
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(30))
            .user_agent(ua)
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self {
            lista_http,
            virta_http,
            hyvaksytyt: RwLock::new(HashSet::new()),
            dev,
            estetyt,
            avaukset: Mutex::new(HashMap::new()),
            havaitut: Mutex::new(HashMap::new()),
        })
    }

    /// Onko omien kanavien palvelin hyväksytty (ylläpitäjä). Kiinteä lista tarkistetaan erikseen.
    pub fn hyvaksytty(&self, palvelin: &str) -> bool {
        self.hyvaksytyt.read().map(|s| s.contains(palvelin)).unwrap_or(false)
    }

    /// Osoite kelpaa omaksi lähteeksi (ks. moduulin kuvaus).
    pub fn tarkista(&self, u: &url::Url) -> Result<(), &'static str> {
        tarkista_osoite(u, self.dev, &self.estetyt)
    }

    /// beta.34: läpiviennin kohde (ohjaus, laatu, pala): samat säännöt, pidempi osoite.
    pub fn tarkista_kohde(&self, u: &url::Url) -> Result<(), &'static str> {
        tarkista_pituus(u, self.dev, &self.estetyt, KOHDE_MAX)
    }

    fn avaukset(&self) -> std::sync::MutexGuard<'_, HashMap<Uuid, Avaus>> {
        self.avaukset.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Yksityiset kanavat auki tällä istunnolla ja profiililla: voimassaoloaika.
    pub fn auki(&self, istunto: Uuid, profiili: Uuid) -> Option<OffsetDateTime> {
        self.avaukset().get(&istunto).filter(|a| a.profiili == profiili && a.asti > Instant::now()).map(|a| a.asti_utc)
    }

    /// Avaa (oikea PIN) tai pidentää: [`AVAUS_KESTO`] tästä hetkestä.
    pub fn avaa(&self, istunto: Uuid, profiili: Uuid) -> OffsetDateTime {
        let nyt = Instant::now();
        let asti_utc = OffsetDateTime::now_utc() + AVAUS_KESTO;
        let mut m = self.avaukset();
        m.retain(|_, a| a.asti > nyt);
        m.insert(istunto, Avaus { profiili, asti: nyt + AVAUS_KESTO, asti_utc });
        asti_utc
    }

    /// Käyttö pidentää avausta, jos se on voimassa.
    pub fn jatka(&self, istunto: Uuid, profiili: Uuid) {
        if self.auki(istunto, profiili).is_some() {
            self.avaa(istunto, profiili);
        }
    }

    /// Lukitse-nappi, profiilin vaihto ja uloskirjautuminen.
    pub fn lukitse(&self, istunto: Uuid) {
        self.avaukset().remove(&istunto);
    }

    /// Hyväksytyt palvelimet kannasta (käynnistyessä ja jokaisen ylläpitäjän päätöksen jälkeen).
    pub async fn lataa(&self, db: &sqlx::PgPool) {
        match sqlx::query_scalar::<_, String>("select palvelin from oma_palvelin where tila = 'hyvaksytty'").fetch_all(db).await {
            Ok(rows) => {
                if let Ok(mut s) = self.hyvaksytyt.write() {
                    *s = rows.into_iter().collect();
                }
            }
            Err(e) => tracing::warn!(virhe = %e, "omat kanavat: hyväksyttyjen palvelinten luku"),
        }
    }
}

/// Nimipalvelu, joka palauttaa vain julkiset osoitteet. Kehitystilassa myös paikallinen kone
/// (testipalvelimet), ei koskaan muuta sisäverkkoa.
pub(crate) struct JulkinenNimi {
    dev: bool,
}

impl JulkinenNimi {
    pub(crate) fn new(dev: bool) -> Self {
        Self { dev }
    }
}

impl reqwest::dns::Resolve for JulkinenNimi {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let dev = self.dev;
        let host = name.as_str().to_string();
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0u16)).await?.collect();
            let ok: Vec<SocketAddr> = found.into_iter().filter(|a| julkinen_ip(a.ip(), dev)).collect();
            if ok.is_empty() {
                return Err(Box::new(std::io::Error::other("nimi ei osoita julkiseen osoitteeseen")) as Box<dyn std::error::Error + Send + Sync>);
            }
            Ok(Box::new(ok.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// Julkinen (internetin) osoite. Hylätään yksityiset, mesh/CGNAT (100.64/10), paikalliset,
/// linkkipaikalliset, dokumentaatio- ja testiverkot, ryhmälähetys, varatut sekä IPv6:n
/// ULA- ja siirtymäosoitteet, joihin voi koodata yksityisen IPv4-osoitteen.
pub fn julkinen_ip(ip: IpAddr, dev: bool) -> bool {
    match ip {
        IpAddr::V4(v4) => julkinen_v4(v4, dev),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return julkinen_v4(v4, dev);
            }
            if v6.is_loopback() {
                return dev;
            }
            let s = v6.segments();
            !(v6.is_unspecified()
                || v6.is_multicast()
                || s[0] == 0                                 // ::/16 (myös IPv4-yhteensopivat)
                || (s[0] & 0xfe00) == 0xfc00                 // ULA fc00::/7
                || (s[0] & 0xffc0) == 0xfe80                 // linkkipaikallinen
                || (s[0] & 0xffc0) == 0xfec0                 // vanha paikallinen
                || (s[0] == 0x64 && s[1] == 0xff9b)          // NAT64
                || (s[0] == 0x2001 && s[1] == 0)             // Teredo
                || (s[0] == 0x2001 && s[1] == 0x0db8)        // dokumentaatio
                || s[0] == 0x2002) // 6to4
        }
    }
}

fn julkinen_v4(ip: Ipv4Addr, dev: bool) -> bool {
    if ip.is_loopback() {
        return dev;
    }
    let o = ip.octets();
    !(ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || o[0] == 0
        || (o[0] == 100 && (o[1] & 0xc0) == 64)      // CGNAT / mesh 100.64.0.0/10
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)   // IETF 192.0.0.0/24
        || (o[0] == 198 && (o[1] & 0xfe) == 18)      // testiverkko 198.18.0.0/15
        || o[0] >= 240)
}

/// Omien kanavien osoitteen säännöt (lista ja lähetys).
pub fn tarkista_osoite(u: &url::Url, dev: bool, estetyt: &[String]) -> Result<(), &'static str> {
    tarkista_pituus(u, dev, estetyt, 2048)
}

/// beta.34: uudelleenohjauksen, laadun ja palan osoite saa olla pidempi kuin lähteen (Pluton
/// ohjauksen jälkeen ~2 400 merkkiä, kyselyosa enintään 4 096).
pub const KOHDE_MAX: usize = 6144;

fn tarkista_pituus(u: &url::Url, dev: bool, estetyt: &[String], max: usize) -> Result<(), &'static str> {
    if u.as_str().len() > max {
        return Err("osoite on liian pitkä");
    }
    if !matches!(u.scheme(), "http" | "https") {
        return Err("vain http- ja https-osoitteet kelpaavat");
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err("osoitteessa ei saa olla tunnusta tai salasanaa");
    }
    let Some(url::Host::Domain(h)) = u.host() else {
        return Err("paljas IP-osoite ei kelpaa (lähetysyhtiöt käyttävät nimeä)");
    };
    let h = h.trim_end_matches('.').to_ascii_lowercase();
    if !dev && u.port().is_some() {
        return Err("vain oletusportit (80 ja 443) kelpaavat");
    }
    let sisainen = ["local", "lan", "internal", "intranet", "home", "home.arpa", "corp", "localdomain"];
    if !dev && (h == "localhost" || h.ends_with(".localhost") || !h.contains('.')) {
        return Err("sisäverkon nimi ei kelpaa");
    }
    if sisainen.iter().any(|s| h == *s || h.ends_with(&format!(".{s}"))) {
        return Err("sisäverkon nimi ei kelpaa");
    }
    if estetyt.iter().any(|e| h == *e || h.ends_with(&format!(".{e}"))) {
        return Err("kodin omien palvelujen osoitteet eivät kelpaa");
    }
    Ok(())
}

/// Palvelimen nimi (pienillä kirjaimilla) hyväksyntää varten.
pub fn palvelin_of(u: &url::Url) -> String {
    u.host_str().unwrap_or("").trim_end_matches('.').to_ascii_lowercase()
}

// ------------------------------------------------------------ M3U

/// Listan kanava kannassa ja vastauksissa (lyhyet avaimet: listat voivat olla suuria).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Merkinta {
    pub n: String,
    pub u: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub g: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t: Option<String>,
}

#[derive(Debug, Default)]
pub struct Jasennys {
    pub kanavat: Vec<Merkinta>,
    /// Ohitetut rivit: muu kuin http(s), paljas IP, erikoisasetuksia vaativa, kaksoiskappale.
    pub ohitettu: usize,
}

fn siisti(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(max).collect()
}

fn attribuutti(rivi: &str, nimi: &str) -> Option<String> {
    let avain = format!("{nimi}=\"");
    let alku = rivi.find(&avain)? + avain.len();
    let loppu = rivi[alku..].find('"')? + alku;
    let v = siisti(&rivi[alku..loppu], 120);
    (!v.is_empty()).then_some(v)
}

/// `#EXTINF:-1 tvg-id="x" group-title="Uutiset",Nimi, jossa voi olla pilkku`: nimi alkaa
/// ensimmäisestä pilkusta viimeisen lainausmerkin jälkeen.
fn extinf_nimi(rivi: &str) -> String {
    let jalkeen = rivi.rfind('"').map(|i| i + 1).unwrap_or(0);
    match rivi[jalkeen..].find(',') {
        Some(i) => siisti(&rivi[jalkeen + i + 1..], 120),
        None => String::new(),
    }
}

/// Jäsentää M3U-listan. Vain kanavat, joiden osoite täyttää omien kanavien säännöt.
pub fn jasenna(teksti: &str, tarkista: impl Fn(&url::Url) -> Result<(), &'static str>) -> Result<Jasennys, &'static str> {
    let teksti = teksti.trim_start_matches('\u{feff}');
    if !teksti.trim_start().starts_with("#EXTM3U") {
        return Err("osoite ei palauttanut M3U-listaa (#EXTM3U puuttuu)");
    }
    let mut out = Jasennys::default();
    let mut nahty: HashSet<String> = HashSet::new();
    let mut nimi = String::new();
    let mut ryhma: Option<String> = None;
    let mut tvg: Option<String> = None;
    let mut erikois = false;
    for rivi in teksti.lines().map(str::trim) {
        if rivi.is_empty() {
            continue;
        }
        if let Some(r) = rivi.strip_prefix("#EXTINF") {
            nimi = extinf_nimi(r);
            if nimi.is_empty() {
                nimi = attribuutti(r, "tvg-name").unwrap_or_default();
            }
            ryhma = attribuutti(r, "group-title");
            tvg = attribuutti(r, "tvg-id");
            erikois = false;
            continue;
        }
        if let Some(g) = rivi.strip_prefix("#EXTGRP:") {
            if ryhma.is_none() {
                ryhma = Some(siisti(g, 120)).filter(|s| !s.is_empty());
            }
            continue;
        }
        if rivi.starts_with("#EXTVLCOPT") || rivi.starts_with("#KODIPROP") || rivi.starts_with("#EXTHTTP") {
            // Vaatii erikoisotsakkeita (selain, viittaaja, DRM): läpivienti ei lähetä niitä.
            erikois = true;
            continue;
        }
        if rivi.starts_with('#') {
            continue;
        }
        // Osoiterivi.
        let ok = !erikois
            && !rivi.contains('|')
            && url::Url::parse(rivi).ok().filter(|u| tarkista(u).is_ok()).is_some()
            && nahty.insert(rivi.to_string());
        if ok {
            let u = url::Url::parse(rivi).expect("tarkistettu");
            let n = if nimi.is_empty() { palvelin_of(&u) } else { std::mem::take(&mut nimi) };
            out.kanavat.push(Merkinta { n, u: rivi.to_string(), g: ryhma.take(), t: tvg.take() });
            if out.kanavat.len() > KANAVIA_MAX {
                return Err("listassa on yli 5000 kanavaa: valitse pienempi lista (esim. maa- tai aiheosio)");
            }
        } else {
            out.ohitettu += 1;
        }
        nimi.clear();
        ryhma = None;
        tvg = None;
        erikois = false;
    }
    Ok(out)
}

// ------------------------------------------------------------ toistokoe

fn hakemisto(u: &url::Url) -> Option<String> {
    u.as_str().split('?').next()?.rsplit_once('/').map(|(d, _)| format!("{d}/"))
}

/// Soittolistan viittaus läpiviennin säännöillä (sama palvelin, lähteen hakemiston alla,
/// sallittu tiedostomuoto). Palauttaa haettavan osoitteen.
fn lapivietava(lahde: &url::Url, viittaus: &str) -> Option<url::Url> {
    let kohde = lahde.join(viittaus).ok()?;
    let dir = hakemisto(lahde)?;
    let s = kohde.as_str();
    let loput = s.strip_prefix(&dir)?;
    let (polku, kysely) = match loput.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (loput, None),
    };
    crate::stream::ext_upstream(lahde, polku, kysely)
}

fn ensimmainen_uri(soittolista: &str, jalkeen: &str) -> Option<String> {
    let mut rivit = soittolista.lines().map(str::trim);
    while let Some(r) = rivit.next() {
        if r.starts_with(jalkeen) {
            return rivit.find(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_string);
        }
    }
    None
}

fn ensimmainen_pala(soittolista: &str) -> Option<String> {
    soittolista.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_string)
}

fn uri_attribuutti(rivi: &str) -> Option<String> {
    let alku = rivi.find("URI=\"")? + 5;
    let loppu = rivi[alku..].find('"')? + alku;
    Some(rivi[alku..loppu].to_string())
}

/// beta.34: toistokokeen virhe. `Palvelin` = kanava tarvitsee palvelimen, jota ei ole hyväksytty
/// (uudelleenohjauksen kohde tai palat toisella palvelimella).
#[derive(Debug)]
pub enum KoeVirhe {
    Syy(String),
    Palvelin(String),
}

impl From<String> for KoeVirhe {
    fn from(s: String) -> Self {
        Self::Syy(s)
    }
}

impl From<&str> for KoeVirhe {
    fn from(s: &str) -> Self {
        Self::Syy(s.to_string())
    }
}

/// Kohde kelpaa läpivientiin: reitti muodostuu ja palvelin on sallittu, muuten `Palvelin`.
fn seuraava(state: &AppState, source: &url::Url, t: &url::Url, mita: &str) -> Result<(), KoeVirhe> {
    if crate::stream::lapi_reitti(source, t).is_none() {
        return Err(KoeVirhe::Syy(format!("{mita}: osoite ei kelpaa läpivientiin (merkit tai tiedostomuoto)")));
    }
    if kohde_sallittu(state, source, t) {
        return Ok(());
    }
    if let Err(syy) = state.omat.tarkista_kohde(t) {
        return Err(KoeVirhe::Syy(format!("{mita} palvelimella {}: {syy}", palvelin_of(t))));
    }
    Err(KoeVirhe::Palvelin(palvelin_of(t)))
}

/// Haku läpiviennin säännöillä: enintään kolme uudelleenohjausta sallituille palvelimille.
/// Palauttaa sisällön ja lopullisen osoitteen.
async fn hae(state: &AppState, source: &url::Url, u: &url::Url, max: usize, alku: bool) -> Result<(Vec<u8>, url::Url), KoeVirhe> {
    let mut url = u.clone();
    for _ in 0..=3 {
        let mut req = state.omat.virta_http.get(url.as_str());
        if alku {
            req = req.header(reqwest::header::RANGE, format!("bytes=0-{}", max - 1));
        }
        let resp = req.send().await.map_err(|e| {
            if e.is_timeout() { "aikakatkaisu".to_string() } else if e.is_connect() { "yhteys ei auennut".to_string() } else { "ei vastausta".to_string() }
        })?;
        let st = resp.status();
        if st.is_redirection() {
            let next = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|l| url.join(l).ok())
                .ok_or("uudelleenohjaus ilman kohdetta")?;
            seuraava(state, source, &next, "uudelleenohjaus")?;
            url = next;
            continue;
        }
        if !st.is_success() {
            return Err(format!("palvelin vastasi {}", st.as_u16()).into());
        }
        if alku {
            let mut out = Vec::new();
            let mut s = resp.bytes_stream();
            while let Some(c) = s.next().await {
                let c = c.map_err(|_| "lähetys katkesi".to_string())?;
                out.extend_from_slice(&c);
                if out.len() >= max {
                    break;
                }
            }
            return Ok((out, url));
        }
        let body = crate::stream::read_limited(resp, max).await.ok_or_else(|| "soittolista liian suuri tai katkesi".to_string())?;
        return Ok((body, url));
    }
    Err("liian monta uudelleenohjausta".into())
}

fn odottaa(h: &str) -> String {
    format!("odottaa palvelimen {h} hyväksyntää (uudelleenohjaus tai palat)")
}

/// Toistokoe (soittolista → laatu → ensimmäinen pala läpiviennin säännöillä) kanavalle tilin nimissä.
/// beta.34: Uusi tarvittava palvelin pyydetään hyväksyttäväksi;
/// ylläpitäjän kanavalla se hyväksytään samalla ja koetta jatketaan (enintään neljä palvelinta).
/// Palauttaa tuloksen ja sen, syntyikö uusi odottava pyyntö (Matrix-ilmoitus).
pub async fn kokeile_kanavalle(state: &AppState, tili: Uuid, admin: bool, u: &url::Url) -> (Result<(), String>, bool) {
    let mut uusi = false;
    let mut nahdyt: Vec<String> = Vec::new();
    for _ in 0..5 {
        let h = match tokio::time::timeout(KOE_AIKA, kokeile_inner(state, u)).await {
            Ok(Ok(())) => return (Ok(()), uusi),
            Ok(Err(KoeVirhe::Syy(s))) => return (Err(s), uusi),
            Err(_) => return (Err("aikakatkaisu".into()), uusi),
            Ok(Err(KoeVirhe::Palvelin(h))) => h,
        };
        if nahdyt.contains(&h) {
            break;
        }
        nahdyt.push(h.clone());
        if !julkinen_palvelin(state, &h).await {
            return (Err(format!("palvelin {h} ei osoita julkiseen osoitteeseen (sisäverkkoon tai ei löydy)")), uusi);
        }
        match pyyda(state, tili, admin, &h, Some(&palvelin_of(u))).await {
            Ok(n) => uusi |= n,
            Err(e) => tracing::warn!(virhe = %e, palvelin = %h, "omat kanavat: liittyvän palvelimen pyyntö"),
        }
        if !state.omat.hyvaksytty(&h) {
            let tila: Option<String> =
                sqlx::query_scalar("select tila from oma_palvelin where palvelin = $1").bind(&h).fetch_optional(&state.db).await.ok().flatten();
            return match tila.as_deref() {
                Some("hylatty") => (Err(format!("palvelin {h} on hylätty (uudelleenohjaus tai palat)")), uusi),
                _ => (Err(odottaa(&h)), uusi),
            };
        }
    }
    (Err("kanava tarvitsee liian monta palvelinta".into()), uusi)
}

async fn kokeile_inner(state: &AppState, u: &url::Url) -> Result<(), KoeVirhe> {
    state.omat.tarkista(u).map_err(KoeVirhe::from)?;
    // Sama haku kuin läpiviennissä: soittolistan nimi lähteen hakemistossa ilman osoitteen
    // kyselyosaa (läpivienti ei välitä sitä ensimmäiseen pyyntöön).
    let tiedosto = u.path_segments().and_then(|mut s| s.next_back()).unwrap_or("");
    let Some(mu0) = lapivietava(u, tiedosto).filter(|_| tiedosto.to_ascii_lowercase().ends_with(".m3u8")) else {
        return Err("osoite ei ole HLS-soittolista (.m3u8)".into());
    };
    let (master, eff0) = match hae(state, u, &mu0, SOITTOLISTA_MAX, false).await {
        Ok((b, e)) => (String::from_utf8(b).map_err(|_| "ei tekstiä".to_string())?, e),
        Err(KoeVirhe::Syy(e)) if u.query().is_some() => return Err(format!("{e}; osoitteen tunnisteosaa (?…) läpivienti ei välitä").into()),
        Err(e) => return Err(e),
    };
    if !master.trim_start().starts_with("#EXTM3U") {
        return Err("ei HLS-lähetys".into());
    }
    if master.contains("#EXT-X-SESSION-KEY") || master.contains("SAMPLE-AES") || master.contains("skd://") {
        return Err("salattu lähetys (DRM)".into());
    }
    let (teksti, mu) = if master.contains("#EXT-X-STREAM-INF") {
        let v = ensimmainen_uri(&master, "#EXT-X-STREAM-INF").ok_or("laatulista on tyhjä")?;
        let vu = eff0.join(&v).map_err(|_| "laadun osoite on virheellinen")?;
        seuraava(state, u, &vu, "laatu")?;
        let (b, eff1) = hae(state, u, &vu, SOITTOLISTA_MAX, false).await?;
        let teksti = String::from_utf8(b).map_err(|_| "ei tekstiä".to_string())?;
        if !teksti.trim_start().starts_with("#EXTM3U") {
            return Err("laadun soittolista ei ole HLS".into());
        }
        (teksti, eff1)
    } else {
        (master, eff0)
    };
    let mut avain: Option<url::Url> = None;
    for rivi in teksti.lines().map(str::trim) {
        if rivi.starts_with("#EXT-X-KEY") && !rivi.contains("METHOD=NONE") {
            // beta.34: AES-128 avoimella avaimella (Pluto) kulkee läpi kuten palat; DRM (SAMPLE-AES,
            // muu avainmuoto) ei.
            let identity = !rivi.contains("KEYFORMAT=") || rivi.contains("KEYFORMAT=\"identity\"");
            if !rivi.contains("METHOD=AES-128") || !identity {
                return Err("salattu lähetys (DRM, läpivienti ei tue)".into());
            }
            if avain.is_none() {
                let k = uri_attribuutti(rivi).ok_or("salausavaimen osoite puuttuu")?;
                let ku = mu.join(&k).map_err(|_| "salausavaimen osoite on virheellinen")?;
                seuraava(state, u, &ku, "salausavain")?;
                avain = Some(ku);
            }
        }
        if rivi.starts_with("#EXT-X-MAP") {
            let m = uri_attribuutti(rivi).ok_or("alustuspala puuttuu")?;
            let mu_ = mu.join(&m).map_err(|_| "alustuspalan osoite on virheellinen")?;
            seuraava(state, u, &mu_, "alustuspala")?;
        }
    }
    let pala = ensimmainen_pala(&teksti).ok_or("soittolistassa ei ole paloja")?;
    let pu = mu.join(&pala).map_err(|_| "palan osoite on virheellinen")?;
    seuraava(state, u, &pu, "pala")?;
    let (data, _) = hae(state, u, &pu, PALA_MAX, true).await?;
    if data.is_empty() {
        return Err("ensimmäinen pala on tyhjä".into());
    }
    if let Some(ku) = avain {
        let (k, _) = hae(state, u, &ku, 64, true).await.map_err(|e| match e {
            KoeVirhe::Syy(s) => KoeVirhe::Syy(format!("salausavain: {s}")),
            p => p,
        })?;
        if k.len() != 16 {
            return Err("salausavain ei kelpaa (AES-128-avain on 16 tavua)".into());
        }
    }
    Ok(())
}

/// beta.34: epäonnistuneet tai kokeilemattomat toistokokeet uudelleen (käynnistyessä ja ylläpitäjän
/// hyväksynnän jälkeen), neljä kerrallaan. Samanaikaiset kutsut yhdistetään.
pub async fn uudelleenkoe(state: AppState) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static KAYNNISSA: AtomicBool = AtomicBool::new(false);
    static UUDESTAAN: AtomicBool = AtomicBool::new(false);
    if !state.cfg.livetv.omat {
        return;
    }
    if KAYNNISSA.swap(true, Ordering::SeqCst) {
        UUDESTAAN.store(true, Ordering::SeqCst);
        return;
    }
    loop {
        UUDESTAAN.store(false, Ordering::SeqCst);
        let rivit = sqlx::query(
            r#"select k.id, k.osoite, k.account_id, coalesce('admin' = any(a.roles), false) as admin
                 from oma_kanava k join account a on a.id = k.account_id
                where k.toimii is distinct from true
                order by k.testattu_at nulls first limit 500"#,
        )
        .fetch_all(&state.db)
        .await
        .unwrap_or_else(|e| {
            tracing::warn!(virhe = %e, "omat kanavat: uudelleenkokeen luku");
            Vec::new()
        });
        let kohteet: Vec<(Uuid, url::Url, Uuid, bool)> = rivit
            .iter()
            .filter_map(|r| {
                let u = url::Url::parse(&r.try_get::<String, _>("osoite").ok()?).ok()?;
                Some((r.try_get("id").ok()?, u, r.try_get("account_id").ok()?, r.try_get("admin").ok()?))
            })
            .collect();
        if !kohteet.is_empty() {
            let st = &state;
            let tulokset: Vec<(Uuid, (Result<(), String>, bool))> = stream::iter(
                kohteet.into_iter().map(|(id, u, tili, admin)| async move { (id, kokeile_kanavalle(st, tili, admin, &u).await) }),
            )
            .buffer_unordered(4)
            .collect()
            .await;
            let mut toimii = 0;
            let mut ilmoitettava = false;
            for (id, (t, uusi)) in &tulokset {
                kirjaa_koe(&state, *id, t).await;
                toimii += usize::from(t.is_ok());
                ilmoitettava |= *uusi;
            }
            tracing::info!(kokeiltu = tulokset.len(), toimii, "omat kanavat: toistokokeet uudelleen");
            if ilmoitettava {
                ilmoita(&state).await;
            }
        }
        if !UUDESTAAN.load(Ordering::SeqCst) {
            break;
        }
    }
    KAYNNISSA.store(false, Ordering::SeqCst);
}

// ------------------------------------------------------------ oikeudet

fn kaytossa(state: &AppState) -> AppResult<()> {
    if state.cfg.livetv.enabled() && state.cfg.livetv.omat { Ok(()) } else { Err(AppError::NotFound) }
}

/// Lisäys ja hallinta: tilin pääprofiili.
fn vaadi_paa(state: &AppState, v: &Viewer) -> AppResult<()> {
    kaytossa(state)?;
    if !v.profile.is_owner() {
        return Err(AppError::Forbidden("omat kanavat lisätään tilin pääprofiililla"));
    }
    if !v.profile.live_tv_allowed() {
        return Err(AppError::Forbidden("suora TV ei ole käytössä tällä profiililla"));
    }
    Ok(())
}

/// Katselu: tilin aikuiset profiilit, ei koskaan lapsen profiili.
pub(crate) fn saa_katsoa(state: &AppState, v: &Viewer) -> bool {
    state.cfg.livetv.enabled() && state.cfg.livetv.omat && v.profile.kind != "child" && v.profile.live_tv_allowed()
}

/// Palvelimen tila katsojan kannalta: kiinteä lista tai ylläpitäjän hyväksymä.
pub fn palvelin_sallittu(state: &AppState, palvelin: &str) -> bool {
    state.cfg.livetv.passthrough_hosts.iter().any(|h| h == palvelin) || state.omat.hyvaksytty(palvelin)
}

// ------------------------------------------------------------ yksityisyys

/// Onko tilillä yksityinen PIN (eli voiko kanavia merkitä yksityisiksi ja onko hallinta lukossa).
pub(crate) async fn pin_asetettu(state: &AppState, account: Uuid) -> AppResult<bool> {
    Ok(sqlx::query_scalar::<_, bool>("select exists (select 1 from oma_yksityisyys where account_id = $1)")
        .bind(account)
        .fetch_one(&state.db)
        .await?)
}

fn iso(t: OffsetDateTime) -> Option<String> {
    t.format(&time::format_description::well_known::Rfc3339).ok()
}

/// Hallinta: pääprofiili, ja jos tilillä on yksityinen PIN, avaus tällä laitteella.
/// Lukossa `pin_required` (403), jolloin käyttöliittymä näyttää PIN-kentän.
pub(crate) async fn vaadi_hallinta(state: &AppState, v: &Viewer) -> AppResult<()> {
    vaadi_paa(state, v)?;
    if pin_asetettu(state, v.auth.account.id).await? {
        if state.omat.auki(v.auth.session.id, v.profile.id).is_none() {
            return Err(AppError::PinRequired);
        }
        state.omat.jatka(v.auth.session.id, v.profile.id);
    }
    Ok(())
}

/// Tarkistaa yksityisen PIN-koodin rivilukon alla: 5 väärää yritystä lukitsee kuten profiileissa
/// (15 min, 30 min, 1 h, … enintään vuorokausi).
pub(crate) async fn tarkista_pin(state: &AppState, v: &Viewer, koodi: &str) -> AppResult<()> {
    if !pin::is_valid_pin(koodi) {
        return Err(AppError::BadRequest("PIN on 4–6 numeroa".into()));
    }
    let account = v.auth.account.id;
    let mut tx = state.db.begin().await?;
    let r = sqlx::query("select pin_hash, vaarat, lukittu_asti, lukituksia from oma_yksityisyys where account_id = $1 for update")
        .bind(account)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(AppError::NotFound)?;
    let nyt = OffsetDateTime::now_utc();
    if let Some(asti) = r.try_get::<Option<OffsetDateTime>, _>("lukittu_asti")?.filter(|t| *t > nyt) {
        return Err(AppError::Locked { until: asti });
    }
    let hash: String = r.try_get("pin_hash")?;
    let vaarat: i32 = r.try_get("vaarat")?;
    let lukituksia: i32 = r.try_get("lukituksia")?;
    let pepper = state.cfg.pin_pepper.clone();
    let code = koodi.to_string();
    let ok = tokio::task::spawn_blocking(move || pin::verify_pin(&pepper, &code, &hash))
        .await
        .map_err(|e| AppError::Internal(e.into()))??;
    if ok {
        sqlx::query("update oma_yksityisyys set vaarat = 0, lukittu_asti = null, lukituksia = 0 where account_id = $1")
            .bind(account)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Ok(());
    }
    let vaarat = vaarat + 1;
    if vaarat >= pin::MAX_ATTEMPTS {
        let asti = nyt + pin::lock_duration(lukituksia);
        sqlx::query("update oma_yksityisyys set vaarat = 0, lukittu_asti = $2, lukituksia = lukituksia + 1 where account_id = $1")
            .bind(account)
            .bind(asti)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        crate::db::audit(&state.db, Some(account), Some(v.profile.id), "oma_yksityinen_lukitus", json!({ "until": asti.unix_timestamp() })).await;
        tracing::warn!(tapahtuma = "oma_yksityinen", "omat kanavat: yksityinen PIN lukittu liian monen väärän yrityksen jälkeen");
        return Err(AppError::Locked { until: asti });
    }
    sqlx::query("update oma_yksityisyys set vaarat = $2 where account_id = $1").bind(account).bind(vaarat).execute(&mut *tx).await?;
    tx.commit().await?;
    Err(AppError::WrongPin { remaining: pin::MAX_ATTEMPTS - vaarat })
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields, rename = "OmatPinPyynto"))]
pub struct PinPyynto {
    pin: String,
    nykyinen: Option<String>,
}

/// Aseta tai vaihda yksityinen PIN (pääprofiili). Vaihto vaatii nykyisen PIN-koodin tai tuoreen
/// uudelleenkirjautumisen selaimessa (unohtunut PIN). Avaa yksityiset kanavat tällä laitteella.
pub async fn aseta_pin(State(state): State<AppState>, v: Viewer, Json(b): Json<PinPyynto>) -> AppResult<Json<Value>> {
    vaadi_paa(&state, &v)?;
    tallenna_pin(&state, &v, &b.pin, b.nykyinen.as_deref()).await?;
    Ok(Json(yhteenveto(&state, &v).await?))
}

/// Tilin yksityisen PIN-koodin asetus tai vaihto (0.9.0: myös yksityiset kirjastot ilman suoraa TV:tä).
/// Vaihto vaatii nykyisen PIN-koodin tai tuoreen uudelleenkirjautumisen. Avaa yksityisen tilan tällä laitteella.
pub(crate) async fn tallenna_pin(state: &AppState, v: &Viewer, uusi: &str, nykyinen: Option<&str>) -> AppResult<()> {
    if !pin::is_valid_pin(uusi) {
        return Err(AppError::BadRequest("PIN on 4–6 numeroa".into()));
    }
    let vaihto = pin_asetettu(state, v.auth.account.id).await?;
    if vaihto && !v.auth.reauth_is_fresh() {
        let nykyinen = nykyinen.ok_or(AppError::PinRequired)?;
        tarkista_pin(state, v, nykyinen).await?;
    }
    let pepper = state.cfg.pin_pepper.clone();
    let code = uusi.to_string();
    let hash = tokio::task::spawn_blocking(move || pin::hash_pin(&pepper, &code)).await.map_err(|e| AppError::Internal(e.into()))??;
    sqlx::query(
        r#"insert into oma_yksityisyys (account_id, pin_hash) values ($1, $2)
           on conflict (account_id) do update set pin_hash = excluded.pin_hash, vaarat = 0, lukittu_asti = null,
                                                  lukituksia = 0, updated_at = now()"#,
    )
    .bind(v.auth.account.id)
    .bind(&hash)
    .execute(&state.db)
    .await?;
    state.omat.avaa(v.auth.session.id, v.profile.id);
    crate::db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "oma_yksityinen_pin", json!({ "vaihto": vaihto })).await;
    tracing::info!(tapahtuma = "oma_yksityinen", vaihto, "yksityinen PIN asetettu");
    Ok(())
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct Nykyinen {
    nykyinen: Option<String>,
}

/// Poista yksityinen PIN: kaikki yksityiset kanavat muuttuvat tavallisiksi (näkyvät tilin aikuisille
/// profiileille). Nykyinen PIN tai tuore uudelleenkirjautuminen.
pub async fn poista_pin(State(state): State<AppState>, v: Viewer, Json(b): Json<Nykyinen>) -> AppResult<Json<Value>> {
    vaadi_paa(&state, &v)?;
    if !pin_asetettu(&state, v.auth.account.id).await? {
        return Err(AppError::NotFound);
    }
    if !v.auth.reauth_is_fresh() {
        let nykyinen = b.nykyinen.as_deref().ok_or(AppError::PinRequired)?;
        tarkista_pin(&state, &v, nykyinen).await?;
    }
    let mut tx = state.db.begin().await?;
    let r = sqlx::query("update oma_kanava set yksityinen = false where account_id = $1 and yksityinen").bind(v.auth.account.id).execute(&mut *tx).await?;
    sqlx::query("delete from oma_yksityisyys where account_id = $1").bind(v.auth.account.id).execute(&mut *tx).await?;
    tx.commit().await?;
    state.omat.lukitse(v.auth.session.id);
    crate::db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "oma_yksityinen_pin_poisto", json!({ "kanavia": r.rows_affected() })).await;
    tracing::info!(tapahtuma = "oma_yksityinen", kanavia = r.rows_affected(), "omat kanavat: yksityinen PIN poistettu");
    Ok(Json(yhteenveto(&state, &v).await?))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct AvausPyynto {
    pin: String,
}

/// Avaa yksityiset kanavat tällä laitteella (tilin aikuiset profiilit, PIN-koodilla).
pub async fn avaa(State(state): State<AppState>, v: Viewer, Json(b): Json<AvausPyynto>) -> AppResult<Json<Value>> {
    kaytossa(&state)?;
    if !saa_katsoa(&state, &v) {
        return Err(AppError::Forbidden("omat kanavat eivät ole käytössä tällä profiililla"));
    }
    if !pin_asetettu(&state, v.auth.account.id).await? {
        return Err(AppError::NotFound);
    }
    tarkista_pin(&state, &v, &b.pin).await?;
    let asti = state.omat.avaa(v.auth.session.id, v.profile.id);
    crate::db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "oma_yksityinen_avaus", json!({ "laite": v.auth.is_device() })).await;
    tracing::info!(tapahtuma = "oma_yksityinen", laite = v.auth.is_device(), "omat kanavat: yksityiset avattu");
    Ok(Json(json!({ "unlocked": true, "until": iso(asti) })))
}

/// Lukitse yksityiset kanavat tällä laitteella.
pub async fn lukitse(State(state): State<AppState>, v: Viewer) -> AppResult<StatusCode> {
    kaytossa(&state)?;
    state.omat.lukitse(v.auth.session.id);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct Yksityisyys {
    yksityinen: bool,
}

/// Merkitse kanava yksityiseksi tai tavalliseksi (pääprofiili, avattuna; yksityiseksi vain PIN-koodin kanssa).
pub async fn aseta_yksityinen(
    State(state): State<AppState>,
    v: Viewer,
    Path(id): Path<Uuid>,
    Json(b): Json<Yksityisyys>,
) -> AppResult<Json<Value>> {
    vaadi_hallinta(&state, &v).await?;
    if b.yksityinen && !pin_asetettu(&state, v.auth.account.id).await? {
        return Err(AppError::BadRequest("aseta ensin yksityinen PIN-koodi".into()));
    }
    let r = sqlx::query("update oma_kanava set yksityinen = $3 where id = $1 and account_id = $2")
        .bind(id)
        .bind(v.auth.account.id)
        .bind(b.yksityinen)
        .execute(&state.db)
        .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    // beta.37: yksityinen kanava ei voi olla jaettu.
    if b.yksityinen {
        crate::omat_jako::peru(&state, id).await?;
    }
    crate::db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "oma_kanava_yksityisyys", json!({ "yksityinen": b.yksityinen })).await;
    Ok(Json(yhteenveto(&state, &v).await?))
}

// ------------------------------------------------------------ kanavalista ja toisto

/// Katsojan omat kanavat kanavalistaan (vain hyväksytyt palvelimet) ja yksityisten kanavien
/// tila (`privateChannels`: onko PIN asetettu, onko auki tällä laitteella). Yksityiset kanavat
/// tulevat mukaan vain avattuna (`private: true`).
pub async fn kanavat_listaan(state: &AppState, v: &Viewer) -> (Vec<Value>, Value) {
    let mut tila = json!({ "available": false, "unlocked": false, "until": null });
    if !saa_katsoa(state, v) {
        return (Vec::new(), tila);
    }
    let pin = pin_asetettu(state, v.auth.account.id).await.unwrap_or_else(|e| {
        tracing::warn!(virhe = %e, "omat kanavat: yksityisyyden luku");
        false
    });
    let auki = if pin { state.omat.auki(v.auth.session.id, v.profile.id) } else { None };
    tila = json!({ "available": pin, "unlocked": auki.is_some(), "until": auki.and_then(iso) });
    let rows = match sqlx::query(
        "select id, nimi, numero, palvelin, yksityinen, toimii, syy, jaettu, jaettu_numero from oma_kanava where account_id = $1 and (not yksityinen or $2) order by numero",
    )
    .bind(v.auth.account.id)
    .bind(auki.is_some())
    .fetch_all(&state.db)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "omat kanavat: luku");
            return (Vec::new(), tila);
        }
    };
    // beta.37: muiden tilien jaetut kanavat listan loppuun (numerot 700–799).
    let jaetut = crate::omat_jako::kanavat_listaan(state, v).await;
    // beta.35: opas (nyt ja seuraavat kolme) niille kanaville, joille on valittu opaslähde.
    let nyt = OffsetDateTime::now_utc();
    let mut ids: Vec<Uuid> = rows.iter().filter_map(|r| r.try_get::<Uuid, _>("id").ok()).collect();
    ids.extend(jaetut.iter().filter_map(|c| c["id"].as_str()).filter_map(|s| Uuid::try_parse(s).ok()));
    let ohjelmat = crate::omat_opas::ohjelmat_kanaville(state, &ids, nyt, nyt + time::Duration::hours(8)).await;
    let kanavat: Vec<Value> = rows
        .iter()
        .filter_map(|r| {
            let palvelin: String = r.try_get("palvelin").ok()?;
            if !palvelin_sallittu(state, &palvelin) {
                return None;
            }
            let id: Uuid = r.try_get("id").ok()?;
            let numero: i32 = r.try_get("numero").ok()?;
            let tunniste = id.simple().to_string();
            let (now, upcoming) = ohjelmat.get(&tunniste).map(|o| crate::omat_opas::nyt_ja_seuraavat(o, nyt)).unwrap_or((Value::Null, Vec::new()));
            let mut c = json!({
                "id": tunniste,
                "name": r.try_get::<String, _>("nimi").ok()?,
                "number": numero.to_string(),
                "image": Value::Null,
                "other": true,
                "own": true,
                "now": now,
                "upcoming": upcoming,
            });
            if r.try_get::<bool, _>("yksityinen").unwrap_or(false) {
                c["private"] = json!(true);
            }
            // beta.37: omistajalle tieto, että kanava on jaettu kaikille (ja millä numerolla muut näkevät sen).
            if r.try_get::<String, _>("jaettu").ok().as_deref() == Some("jaettu") {
                c["sharedByMe"] = json!(true);
                c["sharedNumber"] = json!(r.try_get::<Option<i32>, _>("jaettu_numero").ok().flatten().map(|n| n.to_string()));
            }
            // beta.32: toistokoe epäonnistui (vikailmoitukset 27048cb2, 4be87431): kerrotaan listassa ja
            // soittimessa syy, ettei kanava näytä vain mustaa ruutua.
            if r.try_get::<Option<bool>, _>("toimii").ok().flatten() == Some(false) {
                c["works"] = json!(false);
                c["problem"] = json!(r.try_get::<Option<String>, _>("syy").ok().flatten());
            }
            Some(c)
        })
        .collect();
    let mut kanavat = kanavat;
    for mut c in jaetut {
        let id = c["id"].as_str().unwrap_or("").to_string();
        let (now, upcoming) = ohjelmat.get(&id).map(|o| crate::omat_opas::nyt_ja_seuraavat(o, nyt)).unwrap_or((Value::Null, Vec::new()));
        c["now"] = now;
        c["upcoming"] = json!(upcoming);
        kanavat.push(c);
    }
    (kanavat, tila)
}

/// Oma kanava toistoon: `Ok(None)` = ei oma kanava (Jellyfinin kanava), `Err` = oma kanava,
/// mutta katsoja tai palvelin ei saa sitä.
pub async fn lahde_toistoon(state: &AppState, v: &Viewer, channel_id: &str) -> AppResult<Option<url::Url>> {
    let Some(id) = Uuid::try_parse(channel_id).ok() else { return Ok(None) };
    let row = sqlx::query("select account_id, osoite, palvelin, yksityinen from oma_kanava where id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    let Some(r) = row else { return Ok(None) };
    let account: Uuid = r.try_get("account_id")?;
    // beta.37: toisen tilin kanava toistuu, jos se on jaettu kaikille (ei yksityinen).
    let toisen = account != v.auth.account.id;
    if !saa_katsoa(state, v) || (toisen && !crate::omat_jako::saa_toistaa(state, v, id).await) {
        return Err(AppError::NotFound);
    }
    // beta.31: yksityinen kanava vain avattuna tällä laitteella (aloitus pidentää avausta).
    let yksityinen: bool = r.try_get("yksityinen")?;
    if yksityinen && !toisen {
        if state.omat.auki(v.auth.session.id, v.profile.id).is_none() {
            return Err(AppError::Forbidden("yksityiset kanavat ovat lukossa: avaa ne PIN-koodilla"));
        }
        state.omat.jatka(v.auth.session.id, v.profile.id);
    }
    let palvelin: String = r.try_get("palvelin")?;
    if !palvelin_sallittu(state, &palvelin) {
        return Err(AppError::Forbidden("kanavan palvelin odottaa ylläpitäjän hyväksyntää"));
    }
    let osoite: String = r.try_get("osoite")?;
    let u = url::Url::parse(&osoite).map_err(|_| AppError::BadRequest("kanavan osoite on virheellinen".into()))?;
    state.omat.tarkista(&u).map_err(|s| AppError::BadRequest(s.into()))?;
    Ok(Some(u))
}

/// Oman kanavan nimi tilastoihin ja Chromecastin tilaan (Jellyfin ei tunne omia kanavia).
/// Yksityisen kanavan nimi ei näy: tilastot näkee ylläpitäjä ja Chromecastin tilan kaikki
/// samassa verkossa olevat.
pub async fn kanavan_nimi(state: &AppState, item_id: &str) -> Option<String> {
    let id = Uuid::try_parse(item_id).ok()?;
    sqlx::query_scalar::<_, String>("select case when yksityinen then $2 else nimi end from oma_kanava where id = $1")
        .bind(id)
        .bind(YKSITYINEN_NIMI)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
}

/// Vikailmoituksen tekniset tiedot (`soitin.kanava`): yksityisen oman kanavan nimen tilalle
/// [`YKSITYINEN_NIMI`]. Kanava tunnistetaan tunnisteesta, joten vanhemmatkin asiakkaat on katettu.
pub async fn peita_yksityinen(state: &AppState, account: Uuid, context: &mut Value) {
    let Some(kanava) = context.get_mut("soitin").and_then(|s| s.get_mut("kanava")).and_then(Value::as_object_mut) else { return };
    let Some(id) = kanava.get("id").and_then(Value::as_str).and_then(|i| Uuid::try_parse(i).ok()) else { return };
    let yksityinen = sqlx::query_scalar::<_, bool>("select yksityinen from oma_kanava where id = $1 and account_id = $2")
        .bind(id)
        .bind(account)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .unwrap_or(false);
    if yksityinen {
        kanava.insert("nimi".into(), json!(YKSITYINEN_NIMI));
    }
}

/// Läpiviennin lähde, jos se on hyväksytyn oman kanavan palvelimella (striimin allekirjoitus
/// on jo sitonut osoitteen katsojaan; tämä on uusintatarkistus ja peruutus hylkäyksen jälkeen).
pub fn lapivienti_sallittu(state: &AppState, u: &url::Url) -> bool {
    state.cfg.livetv.omat && state.omat.tarkista(u).is_ok() && state.omat.hyvaksytty(&palvelin_of(u))
}

/// beta.34 (päätös 2.11.2026, A): saako läpivienti hakea kohteen (uudelleenohjaus, laatu, pala) lähteelle
/// `source`. Kiinteän listan palvelin (https), lähteen oma palvelin tai ylläpitäjän hyväksymä palvelin;
/// omien kanavien säännöt (ei paljasta IP:tä, sisäverkon nimiä, tunnuksia) koskevat aina.
pub fn kohde_sallittu(state: &AppState, source: &url::Url, t: &url::Url) -> bool {
    let fixed = &state.cfg.livetv.passthrough_hosts;
    let host = palvelin_of(t);
    if fixed.iter().any(|h| *h == host) {
        return crate::livetv::passthrough_allowed(fixed, state.cfg.dev_mode, t);
    }
    state.cfg.livetv.omat && state.omat.tarkista_kohde(t).is_ok() && (host == palvelin_of(source) || state.omat.hyvaksytty(&host))
}

/// beta.34: palvelimen nimi osoittaa vain julkisiin osoitteisiin (ennen hyväksyntäpyyntöä; yhteyden
/// muodostuksessa sama tarkistus tehdään joka kerta).
async fn julkinen_palvelin(state: &AppState, h: &str) -> bool {
    match tokio::net::lookup_host((h, 443u16)).await {
        Ok(it) => {
            let osoitteet: Vec<SocketAddr> = it.collect();
            !osoitteet.is_empty() && osoitteet.iter().all(|a| julkinen_ip(a.ip(), state.omat.dev))
        }
        Err(_) => false,
    }
}

/// beta.34: läpiviennissä vastaan tullut palvelin, jota ei ole hyväksytty (esim. mainoskatkon palat):
/// hyväksyntäpyyntö katsojan tilin nimissä. Ylläpitäjän oma kanava hyväksyy palvelimen samalla
/// (kuten ylläpitäjän oma lista), muuten Matrix-ilmoitus. Kiinteän listan lähteillä ei pyyntöjä.
pub fn havaittu(state: &AppState, source: &url::Url, istunto: Uuid, palvelimet: Vec<String>) {
    let lahde = palvelin_of(source);
    if !state.cfg.livetv.omat || state.cfg.livetv.passthrough_hosts.iter().any(|h| *h == lahde) {
        return;
    }
    let uudet: Vec<String> = {
        let mut m = state.omat.havaitut.lock().unwrap_or_else(|e| e.into_inner());
        m.retain(|_, t| t.elapsed() < HAVAINTO_VALI);
        let mut out = Vec::new();
        for h in palvelimet {
            let ok = url::Url::parse(&format!("https://{h}/")).is_ok_and(|u| state.omat.tarkista(&u).is_ok());
            if ok && kelvollinen_palvelin(&h) && !m.contains_key(&h) && !state.omat.hyvaksytty(&h) {
                m.insert(h.clone(), Instant::now());
                out.push(h);
            }
        }
        out
    };
    if uudet.is_empty() {
        return;
    }
    let st = state.clone();
    tokio::spawn(async move {
        let rivi = sqlx::query("select s.account_id, 'admin' = any(a.roles) as admin from session s join account a on a.id = s.account_id where s.id = $1")
            .bind(istunto)
            .fetch_optional(&st.db)
            .await;
        let Ok(Some(r)) = rivi else { return };
        let (Ok(tili), Ok(admin)) = (r.try_get::<Uuid, _>("account_id"), r.try_get::<Option<bool>, _>("admin")) else { return };
        let mut ilmoitettava = false;
        for h in &uudet {
            if !julkinen_palvelin(&st, h).await {
                tracing::warn!(palvelin = %h, lahde = %lahde, "omat kanavat: läpiviennin palvelin ei osoita julkiseen osoitteeseen");
                continue;
            }
            match pyyda(&st, tili, admin.unwrap_or(false), h, Some(&lahde)).await {
                Ok(n) => ilmoitettava |= n,
                Err(e) => tracing::warn!(virhe = %e, palvelin = %h, "omat kanavat: havaitun palvelimen kirjaus"),
            }
        }
        tracing::info!(tapahtuma = "oma_palvelin", lahde = %lahde, palvelimet = ?uudet, "omat kanavat: läpiviennissä uusi palvelin");
        if ilmoitettava {
            ilmoita(&st).await;
        }
    });
}

// ------------------------------------------------------------ rajapinnat (pääprofiili)

/// Yksityisyyden tila hallinnalle: PIN asetettu, auki tällä laitteella (asti).
async fn yksityisyys_tila(state: &AppState, v: &Viewer) -> AppResult<Value> {
    let pin = pin_asetettu(state, v.auth.account.id).await?;
    let auki = if pin { state.omat.auki(v.auth.session.id, v.profile.id) } else { None };
    Ok(json!({ "pin": pin, "auki": auki.is_some(), "asti": auki.and_then(iso), "kesto": AVAUS_KESTO.as_secs() / 60 }))
}

pub(crate) async fn yhteenveto_json(state: &AppState, v: &Viewer) -> AppResult<Value> {
    yhteenveto(state, v).await
}

async fn yhteenveto(state: &AppState, v: &Viewer) -> AppResult<Value> {
    let yksityisyys = yksityisyys_tila(state, v).await?;
    let lahteet = sqlx::query(
        r#"select l.id, l.nimi, l.osoite, l.haettu_at, l.ohitettu, jsonb_array_length(l.lista) as kanavia,
                  (select count(*) from oma_kanava k where k.lahde_id = l.id) as valittuja
             from oma_lahde l where l.account_id = $1 order by l.created_at"#,
    )
    .bind(v.auth.account.id)
    .fetch_all(&state.db)
    .await?;
    let kanavat = sqlx::query(
        r#"select k.id, k.lahde_id, k.nimi, k.osoite, k.palvelin, k.ryhma, k.numero, k.toimii, k.syy, k.testattu_at,
                  k.yksityinen, k.jaettu, k.jaettu_numero, k.jaettu_syy, k.jaettu_pyydetty_at, p.tila, p.syy as palvelin_syy
             from oma_kanava k left join oma_palvelin p on p.palvelin = k.palvelin
            where k.account_id = $1 order by k.numero"#,
    )
    .bind(v.auth.account.id)
    .fetch_all(&state.db)
    .await?;
    let iso = |t: Option<time::OffsetDateTime>| t.and_then(|t| t.format(&time::format_description::well_known::Rfc3339).ok());
    let oppaat = crate::omat_opas::valinnat_tilille(state, v.auth.account.id).await;
    let lahteet: Vec<Value> = lahteet
        .iter()
        .map(|r| {
            json!({
                "id": r.try_get::<Uuid, _>("id").ok(),
                "nimi": r.try_get::<String, _>("nimi").ok(),
                "osoite": r.try_get::<String, _>("osoite").ok(),
                "haettu": iso(r.try_get("haettu_at").ok()),
                "kanavia": r.try_get::<i32, _>("kanavia").unwrap_or(0),
                "ohitettu": r.try_get::<i32, _>("ohitettu").unwrap_or(0),
                "valittuja": r.try_get::<i64, _>("valittuja").unwrap_or(0),
            })
        })
        .collect();
    let kanavat: Vec<Value> = kanavat
        .iter()
        .map(|r| {
            let palvelin: String = r.try_get("palvelin").unwrap_or_default();
            let tila = if state.cfg.livetv.passthrough_hosts.contains(&palvelin) {
                "hyvaksytty".to_string()
            } else {
                r.try_get::<Option<String>, _>("tila").ok().flatten().unwrap_or_else(|| "odottaa".into())
            };
            let tunniste = r.try_get::<Uuid, _>("id").ok().map(|u| u.simple().to_string());
            json!({
                "jako": crate::omat_jako::jako_json(r),
                "opas": tunniste.as_deref().and_then(|t| oppaat.get(t)).cloned().unwrap_or(Value::Null),
                "id": tunniste,
                "lahde": r.try_get::<Uuid, _>("lahde_id").ok(),
                "nimi": r.try_get::<String, _>("nimi").ok(),
                "numero": r.try_get::<i32, _>("numero").ok(),
                "ryhma": r.try_get::<Option<String>, _>("ryhma").ok().flatten(),
                "palvelin": palvelin,
                "tila": tila,
                "palvelinSyy": r.try_get::<Option<String>, _>("palvelin_syy").ok().flatten(),
                "toimii": r.try_get::<Option<bool>, _>("toimii").ok().flatten(),
                "syy": r.try_get::<Option<String>, _>("syy").ok().flatten(),
                "testattu": iso(r.try_get("testattu_at").ok()),
                "yksityinen": r.try_get::<bool, _>("yksityinen").unwrap_or(false),
            })
        })
        .collect();
    Ok(json!({
        "lahteet": lahteet,
        "kanavat": kanavat,
        "rajat": { "lahteita": LAHTEITA_MAX, "valittuja": VALITTUJA_MAX, "oppaita": crate::omat_opas::OPPAITA_MAX_TILI },
        "yksityisyys": yksityisyys,
        "opas": state.omat_opas.is_some(),
    }))
}

/// Hallinnan tila. Lukossa (PIN asetettu, ei avattu tällä laitteella) vain `lukittu` ja
/// yksityisyyden tila: listoja ja kanavia ei näytetä.
pub async fn tila(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    vaadi_paa(&state, &v)?;
    match vaadi_hallinta(&state, &v).await {
        Ok(()) => Ok(Json(yhteenveto(&state, &v).await?)),
        Err(AppError::PinRequired) => Ok(Json(json!({ "lukittu": true, "yksityisyys": yksityisyys_tila(&state, &v).await? }))),
        Err(e) => Err(e),
    }
}

/// beta.43.2 (T12): listahakuja (≤ 5 Mt ulkoa) tiliä kohden enintään näin monta 10 minuutissa.
/// Laskuri on audit_log-taulussa (`oma_lista_haku`), kuten tekstityshaun kiintiö.
const LISTAHAKU_RAJA: i64 = 20;

async fn listahaku_raja(state: &AppState, v: &Viewer) -> AppResult<()> {
    let n: i64 = sqlx::query_scalar(
        "select count(*) from audit_log where account_id = $1 and event = 'oma_lista_haku' and at > now() - interval '10 minutes'",
    )
    .bind(v.auth.account.id)
    .fetch_one(&state.db)
    .await?;
    if n >= LISTAHAKU_RAJA {
        return Err(AppError::TooMany("liian monta listahakua: yritä 10 minuutin kuluttua"));
    }
    crate::db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "oma_lista_haku", json!({})).await;
    Ok(())
}

async fn hae_lista(state: &AppState, u: &url::Url) -> AppResult<Jasennys> {
    state.omat.tarkista(u).map_err(|s| AppError::BadRequest(s.into()))?;
    let resp = state.omat.lista_http.get(u.as_str()).send().await.map_err(|e| {
        let syy = if e.is_redirect() {
            "uudelleenohjaus estetty (sisäverkko, IP-osoite tai liian monta)"
        } else if e.is_timeout() {
            "lista ei vastannut ajoissa"
        } else if e.is_connect() {
            "listan palvelimeen ei saatu yhteyttä (tai nimi ei osoita julkiseen osoitteeseen)"
        } else {
            "listaa ei saatu haettua"
        };
        AppError::BadRequest(syy.into())
    })?;
    if !resp.status().is_success() {
        return Err(AppError::BadRequest(format!("listan palvelin vastasi {}", resp.status().as_u16())));
    }
    let raw = crate::stream::read_limited(resp, LISTA_MAX).await.ok_or_else(|| AppError::BadRequest("lista on yli 5 Mt tai haku katkesi".into()))?;
    let teksti = String::from_utf8_lossy(&raw);
    let omat = &state.omat;
    jasenna(&teksti, |x| omat.tarkista(x)).map_err(|s| AppError::BadRequest(s.into()))
}

fn ryhmat(kanavat: &[Merkinta]) -> Vec<Value> {
    let mut laskuri: HashMap<&str, usize> = HashMap::new();
    let mut jarjestys: Vec<&str> = Vec::new();
    for k in kanavat {
        let g = k.g.as_deref().unwrap_or("");
        if !laskuri.contains_key(g) {
            jarjestys.push(g);
        }
        *laskuri.entry(g).or_default() += 1;
    }
    jarjestys.into_iter().map(|g| json!({ "nimi": g, "kanavia": laskuri[g] })).collect()
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct UusiLahde {
    nimi: String,
    osoite: String,
}

pub async fn lisaa_lahde(State(state): State<AppState>, v: Viewer, Json(b): Json<UusiLahde>) -> AppResult<(StatusCode, Json<Value>)> {
    vaadi_hallinta(&state, &v).await?;
    let nimi = siisti(&b.nimi, 80);
    if nimi.is_empty() {
        return Err(AppError::BadRequest("anna listalle nimi".into()));
    }
    let u = url::Url::parse(b.osoite.trim()).map_err(|_| AppError::BadRequest("osoite on virheellinen".into()))?;
    let maara: i64 = sqlx::query_scalar("select count(*) from oma_lahde where account_id = $1").bind(v.auth.account.id).fetch_one(&state.db).await?;
    if maara >= LAHTEITA_MAX {
        return Err(AppError::BadRequest(format!("enintään {LAHTEITA_MAX} listaa: poista ensin jokin")));
    }
    listahaku_raja(&state, &v).await?;
    let j = hae_lista(&state, &u).await?;
    if j.kanavat.is_empty() {
        return Err(AppError::BadRequest(format!("listassa ei ole kelvollisia kanavia (ohitettu {})", j.ohitettu)));
    }
    let id: Uuid = sqlx::query_scalar(
        "insert into oma_lahde (account_id, nimi, osoite, lista, ohitettu) values ($1, $2, $3, $4, $5) returning id",
    )
    .bind(v.auth.account.id)
    .bind(&nimi)
    .bind(u.as_str())
    .bind(sqlx::types::Json(&j.kanavat))
    .bind(j.ohitettu.min(i32::MAX as usize) as i32)
    .fetch_one(&state.db)
    .await
    .map_err(|e| match e {
        sqlx::Error::Database(d) if d.is_unique_violation() => AppError::Conflict("sama lista on jo lisätty"),
        e => e.into(),
    })?;
    crate::db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "oma_lahde_lisays", json!({ "kanavia": j.kanavat.len() })).await;
    tracing::info!(tapahtuma = "oma_lahde", kanavia = j.kanavat.len(), ohitettu = j.ohitettu, "omat kanavat: lista lisätty");
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": id, "kanavia": j.kanavat.len(), "ohitettu": j.ohitettu, "ryhmat": ryhmat(&j.kanavat) })),
    ))
}

#[derive(Deserialize)]
pub struct SivuKysely {
    haku: Option<String>,
    ryhma: Option<String>,
    sivu: Option<i64>,
}

pub async fn lahteen_kanavat(
    State(state): State<AppState>,
    v: Viewer,
    Path(id): Path<Uuid>,
    Query(q): Query<SivuKysely>,
) -> AppResult<Json<Value>> {
    vaadi_hallinta(&state, &v).await?;
    let haku = q.haku.as_deref().map(|s| siisti(s, 80).to_lowercase()).unwrap_or_default();
    let ryhma = q.ryhma.clone();
    let sivu = q.sivu.unwrap_or(0).clamp(0, 1000);
    let lahde = sqlx::query("select lista from oma_lahde where id = $1 and account_id = $2")
        .bind(id)
        .bind(v.auth.account.id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    let lista: sqlx::types::Json<Vec<Merkinta>> = lahde.try_get("lista")?;
    let valitut: HashSet<String> = sqlx::query_scalar::<_, String>("select osoite from oma_kanava where account_id = $1")
        .bind(v.auth.account.id)
        .fetch_all(&state.db)
        .await?
        .into_iter()
        .collect();
    let osumat: Vec<(usize, &Merkinta)> = lista
        .0
        .iter()
        .enumerate()
        .filter(|(_, m)| haku.is_empty() || m.n.to_lowercase().contains(&haku))
        .filter(|(_, m)| ryhma.as_deref().is_none_or(|g| m.g.as_deref().unwrap_or("") == g))
        .collect();
    let yhteensa = osumat.len();
    let sivun: Vec<Value> = osumat
        .into_iter()
        .skip((sivu * SIVU) as usize)
        .take(SIVU as usize)
        .map(|(i, m)| {
            let palvelin = url::Url::parse(&m.u).map(|u| palvelin_of(&u)).unwrap_or_default();
            json!({ "i": i, "nimi": m.n, "ryhma": m.g, "palvelin": palvelin, "valittu": valitut.contains(&m.u) })
        })
        .collect();
    Ok(Json(json!({ "kanavat": sivun, "yhteensa": yhteensa, "sivu": sivu, "sivuja": yhteensa.div_ceil(SIVU as usize), "ryhmat": ryhmat(&lista.0) })))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct Valinnat {
    #[serde(default)]
    lisaa: Vec<usize>,
    #[serde(default)]
    poista: Vec<String>,
    /// beta.31: lisätään suoraan yksityisinä (vaatii yksityisen PIN-koodin).
    #[serde(default)]
    yksityisina: bool,
}

/// Palvelimen hyväksyntäpyyntö: kiinteä lista = ei riviä, ylläpitäjän oma lisäys = hyväksytty,
/// muuten odottaa (Matrix-ilmoitus ylläpitäjille). Palauttaa, syntyikö uusi odottava pyyntö.
async fn pyyda_palvelin(state: &AppState, v: &Viewer, palvelin: &str) -> AppResult<bool> {
    pyyda(state, v.auth.account.id, v.auth.is_admin(), palvelin, None).await
}

/// Hyväksyntäpyyntö tilin nimissä. `liittyy` (beta.34) = listan palvelin, jonka kanava tarvitsee
/// tämän palvelimen (uudelleenohjaus tai palat).
async fn pyyda(state: &AppState, tili: Uuid, admin: bool, palvelin: &str, liittyy: Option<&str>) -> AppResult<bool> {
    if state.cfg.livetv.passthrough_hosts.iter().any(|h| h == palvelin) {
        return Ok(false);
    }
    if admin {
        let r = sqlx::query(
            r#"insert into oma_palvelin (palvelin, tila, pyytaja, kasittelija, kasitelty_at, liittyy) values ($1, 'hyvaksytty', $2, $2, now(), $3)
               on conflict (palvelin) do nothing"#,
        )
        .bind(palvelin)
        .bind(tili)
        .bind(liittyy)
        .execute(&state.db)
        .await?;
        if r.rows_affected() > 0 || !state.omat.hyvaksytty(palvelin) {
            state.omat.lataa(&state.db).await;
        }
        if r.rows_affected() > 0 {
            tracing::info!(tapahtuma = "oma_palvelin", palvelin = %palvelin, liittyy = ?liittyy, tila = "hyvaksytty", "omat kanavat: ylläpitäjän oma palvelin hyväksytty");
        }
        return Ok(false);
    }
    let r = sqlx::query("insert into oma_palvelin (palvelin, pyytaja, liittyy) values ($1, $2, $3) on conflict (palvelin) do nothing")
        .bind(palvelin)
        .bind(tili)
        .bind(liittyy)
        .execute(&state.db)
        .await?;
    if r.rows_affected() > 0 {
        tracing::info!(tapahtuma = "oma_palvelin", palvelin = %palvelin, liittyy = ?liittyy, tila = "odottaa", "omat kanavat: uusi palvelin odottaa hyväksyntää");
    }
    Ok(r.rows_affected() > 0)
}

async fn kirjaa_koe(state: &AppState, id: Uuid, tulos: &Result<(), String>) {
    let (ok, syy) = match tulos {
        Ok(()) => (true, None),
        Err(s) => (false, Some(s.chars().take(200).collect::<String>())),
    };
    if let Err(e) = sqlx::query("update oma_kanava set toimii = $2, syy = $3, testattu_at = now() where id = $1")
        .bind(id)
        .bind(ok)
        .bind(syy)
        .execute(&state.db)
        .await
    {
        tracing::warn!(virhe = %e, "omat kanavat: toistokokeen kirjaus");
    }
}

pub async fn valitse(
    State(state): State<AppState>,
    v: Viewer,
    Path(id): Path<Uuid>,
    Json(b): Json<Valinnat>,
) -> AppResult<Json<Value>> {
    vaadi_hallinta(&state, &v).await?;
    if b.lisaa.len() > LISAYS_MAX {
        return Err(AppError::BadRequest(format!("enintään {LISAYS_MAX} kanavaa kerralla")));
    }
    let lahde = sqlx::query("select lista from oma_lahde where id = $1 and account_id = $2")
        .bind(id)
        .bind(v.auth.account.id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    let lista: sqlx::types::Json<Vec<Merkinta>> = lahde.try_get("lista")?;

    for k in &b.poista {
        if let Ok(kid) = Uuid::try_parse(k) {
            sqlx::query("delete from oma_kanava where id = $1 and account_id = $2").bind(kid).bind(v.auth.account.id).execute(&state.db).await?;
        }
    }

    if b.yksityisina && !b.lisaa.is_empty() && !pin_asetettu(&state, v.auth.account.id).await? {
        return Err(AppError::BadRequest("aseta ensin yksityinen PIN-koodi".into()));
    }
    let mut uudet: Vec<(Uuid, url::Url)> = Vec::new();
    let mut uusi_pyynto = false;
    if !b.lisaa.is_empty() {
        let maara: i64 = sqlx::query_scalar("select count(*) from oma_kanava where account_id = $1").bind(v.auth.account.id).fetch_one(&state.db).await?;
        if maara + b.lisaa.len() as i64 > VALITTUJA_MAX {
            return Err(AppError::BadRequest(format!("enintään {VALITTUJA_MAX} omaa kanavaa (nyt {maara})")));
        }
        // beta.43.2 (B2): saman tilin rinnakkaiset valinnat sarjallistetaan neuvoa-antavalla lukolla, jotta kaksi
        // pyyntöä ei laske samaa vapaata numeroa (unique (account_id, numero) → 500). Lukko vapautuu commitissa.
        let mut tx = state.db.begin().await?;
        sqlx::query("select pg_advisory_xact_lock(hashtext($1))")
            .bind(format!("oma_kanava:{}", v.auth.account.id))
            .execute(&mut *tx)
            .await?;
        for &i in &b.lisaa {
            let m = lista.0.get(i).ok_or_else(|| AppError::BadRequest("kanavaa ei ole listassa".into()))?;
            let u = url::Url::parse(&m.u).map_err(|_| AppError::BadRequest("kanavan osoite on virheellinen".into()))?;
            state.omat.tarkista(&u).map_err(|s| AppError::BadRequest(s.into()))?;
            let palvelin = palvelin_of(&u);
            let kid: Option<Uuid> = sqlx::query_scalar(
                r#"insert into oma_kanava (account_id, lahde_id, nimi, osoite, palvelin, ryhma, numero, yksityinen)
                   values ($1, $2, $3, $4, $5, $6,
                           (select min(n) from generate_series($7, $8) n
                             where not exists (select 1 from oma_kanava o where o.account_id = $1 and o.numero = n)), $9)
                   on conflict (account_id, osoite) do nothing returning id"#,
            )
            .bind(v.auth.account.id)
            .bind(id)
            .bind(if m.n.is_empty() { palvelin.clone() } else { m.n.clone() })
            .bind(u.as_str())
            .bind(&palvelin)
            .bind(&m.g)
            .bind(NUMERO_ALKU)
            .bind(NUMERO_LOPPU)
            .bind(b.yksityisina)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some(kid) = kid {
                uusi_pyynto |= pyyda_palvelin(&state, &v, &palvelin).await?;
                uudet.push((kid, u));
            }
        }
        tx.commit().await?;
    }
    // Toistokoe uusille kanaville, neljä kerrallaan. beta.34: kanavan tarvitsemat muut palvelimet
    // (uudelleenohjaus, palat) pyydetään hyväksyttäviksi; ylläpitäjän kanavalla hyväksytään samalla.
    let st = &state;
    let (tili, admin) = (v.auth.account.id, v.auth.is_admin());
    let tulokset: Vec<(Uuid, (Result<(), String>, bool))> = stream::iter(
        uudet.into_iter().map(|(kid, u)| async move { (kid, kokeile_kanavalle(st, tili, admin, &u).await) }),
    )
    .buffer_unordered(4)
    .collect()
    .await;
    for (kid, (t, uusi)) in &tulokset {
        kirjaa_koe(&state, *kid, t).await;
        uusi_pyynto |= *uusi;
    }
    if uusi_pyynto && state.matrix.is_some() {
        let st = state.clone();
        tokio::spawn(async move { ilmoita(&st).await });
    }
    if !b.lisaa.is_empty() || !b.poista.is_empty() {
        crate::db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "oma_kanava_valinta", json!({ "lisatty": tulokset.len(), "poistettu": b.poista.len(), "yksityisina": b.yksityisina })).await;
    }
    Ok(Json(yhteenveto(&state, &v).await?))
}

pub async fn kokeile_kanava(State(state): State<AppState>, v: Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    vaadi_hallinta(&state, &v).await?;
    let osoite: String = sqlx::query_scalar("select osoite from oma_kanava where id = $1 and account_id = $2")
        .bind(id)
        .bind(v.auth.account.id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    let u = url::Url::parse(&osoite).map_err(|_| AppError::BadRequest("kanavan osoite on virheellinen".into()))?;
    let (t, uusi) = kokeile_kanavalle(&state, v.auth.account.id, v.auth.is_admin(), &u).await;
    kirjaa_koe(&state, id, &t).await;
    if uusi && state.matrix.is_some() {
        let st = state.clone();
        tokio::spawn(async move { ilmoita(&st).await });
    }
    Ok(Json(json!({ "toimii": t.is_ok(), "syy": t.err() })))
}

pub async fn poista_kanava(State(state): State<AppState>, v: Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    vaadi_hallinta(&state, &v).await?;
    let r = sqlx::query("delete from oma_kanava where id = $1 and account_id = $2").bind(id).bind(v.auth.account.id).execute(&state.db).await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    // beta.35: opasvalinta poistui kanavan mukana → channels.xml ajan tasalle.
    if let Some(o) = &state.omat_opas {
        o.muuttui();
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn poista_lahde(State(state): State<AppState>, v: Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    vaadi_hallinta(&state, &v).await?;
    let r = sqlx::query("delete from oma_lahde where id = $1 and account_id = $2").bind(id).bind(v.auth.account.id).execute(&state.db).await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    crate::db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "oma_lahde_poisto", json!({})).await;
    if let Some(o) = &state.omat_opas {
        o.muuttui();
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Päivitä lista: uusi versio korvaa vanhan. Valitut kanavat eivät muutu itsestään; vastaus
/// kertoo, mitkä niistä puuttuvat uudesta listasta tai joiden osoite vaihtui (sama nimi).
pub async fn paivita_lahde(State(state): State<AppState>, v: Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    vaadi_hallinta(&state, &v).await?;
    let osoite: String = sqlx::query_scalar("select osoite from oma_lahde where id = $1 and account_id = $2")
        .bind(id)
        .bind(v.auth.account.id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    let u = url::Url::parse(&osoite).map_err(|_| AppError::BadRequest("listan osoite on virheellinen".into()))?;
    listahaku_raja(&state, &v).await?;
    let j = hae_lista(&state, &u).await?;
    let valitut = sqlx::query("select id, nimi, osoite from oma_kanava where lahde_id = $1 and account_id = $2 order by numero")
        .bind(id)
        .bind(v.auth.account.id)
        .fetch_all(&state.db)
        .await?;
    let osoitteet: HashSet<&str> = j.kanavat.iter().map(|m| m.u.as_str()).collect();
    let mut muuttuneet = Vec::new();
    let mut poistuneet = Vec::new();
    for r in &valitut {
        let kid: Uuid = r.try_get("id")?;
        let nimi: String = r.try_get("nimi")?;
        let vanha: String = r.try_get("osoite")?;
        if osoitteet.contains(vanha.as_str()) {
            continue;
        }
        match j.kanavat.iter().position(|m| m.n == nimi) {
            Some(i) => muuttuneet.push(json!({ "kanava": kid.simple().to_string(), "nimi": nimi, "uusi": i })),
            None => poistuneet.push(json!({ "kanava": kid.simple().to_string(), "nimi": nimi })),
        }
    }
    sqlx::query("update oma_lahde set lista = $3, ohitettu = $4, haettu_at = now() where id = $1 and account_id = $2")
        .bind(id)
        .bind(v.auth.account.id)
        .bind(sqlx::types::Json(&j.kanavat))
        .bind(j.ohitettu.min(i32::MAX as usize) as i32)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "kanavia": j.kanavat.len(), "ohitettu": j.ohitettu, "muuttuneet": muuttuneet, "poistuneet": poistuneet })))
}

// ------------------------------------------------------------ ylläpito

pub async fn admin_lista(State(state): State<AppState>, AdminAuth(auth): AdminAuth) -> AppResult<Json<Value>> {
    kaytossa(&state)?;
    crate::toiveet::require_owner(&auth)?;
    let rows = sqlx::query(
        r#"select p.palvelin, p.tila, p.pyydetty_at, p.kasitelty_at, p.syy, p.liittyy,
                  a.display_name as pyytaja, d.display_name as kasittelija,
                  (select count(*) from oma_kanava k where k.palvelin = p.palvelin) as kanavia,
                  (select count(*) from oma_kanava k where k.palvelin = p.palvelin and k.yksityinen) as yksityisia,
                  (select coalesce(array_agg(x.nimi), '{}') from (select distinct k.nimi from oma_kanava k
                     where k.palvelin = p.palvelin and not k.yksityinen order by k.nimi limit 8) x) as esimerkit,
                  (select coalesce(array_agg(x.osoite), '{}') from (select distinct l.osoite from oma_kanava k
                     join oma_lahde l on l.id = k.lahde_id where k.palvelin = p.palvelin and not k.yksityinen limit 5) x) as listat
             from oma_palvelin p
             left join account a on a.id = p.pyytaja
             left join account d on d.id = p.kasittelija
            order by (p.tila = 'odottaa') desc, p.pyydetty_at desc
            limit 500"#,
    )
    .fetch_all(&state.db)
    .await?;
    let iso = |t: Option<time::OffsetDateTime>| t.and_then(|t| t.format(&time::format_description::well_known::Rfc3339).ok());
    let out: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "palvelin": r.try_get::<String, _>("palvelin").ok(),
                "tila": r.try_get::<String, _>("tila").ok(),
                "pyydetty": iso(r.try_get("pyydetty_at").ok()),
                "kasitelty": iso(r.try_get::<Option<time::OffsetDateTime>, _>("kasitelty_at").ok().flatten()),
                "syy": r.try_get::<Option<String>, _>("syy").ok().flatten(),
                "liittyy": r.try_get::<Option<String>, _>("liittyy").ok().flatten(),
                "pyytaja": r.try_get::<Option<String>, _>("pyytaja").ok().flatten(),
                "kasittelija": r.try_get::<Option<String>, _>("kasittelija").ok().flatten(),
                "kanavia": r.try_get::<i64, _>("kanavia").unwrap_or(0),
                "yksityisia": r.try_get::<i64, _>("yksityisia").unwrap_or(0),
                "esimerkit": r.try_get::<Vec<String>, _>("esimerkit").unwrap_or_default(),
                "listat": r.try_get::<Vec<String>, _>("listat").unwrap_or_default(),
            })
        })
        .collect();
    let odottaa = out.iter().filter(|p| p["tila"] == "odottaa").count();
    // beta.35: opasvalinnat ja haun tila (Asetukset → Kanavalähteet → Oppaat).
    let oppaat = crate::omat_opas::admin_json(&state).await;
    // beta.37: jaetut kanavat (odottavat ja jaetut).
    let jaot = crate::omat_jako::admin_json(&state).await;
    // 1.11.0: omien kanavien tallennus (tila ylläpidolle).
    let tallennus = crate::omat_tallennus::admin_json(&state).await;
    Ok(Json(json!({ "palvelimet": out, "odottaa": odottaa, "oppaat": oppaat, "jaot": jaot, "tallennus": tallennus })))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields, rename = "OmatPaatos"))]
pub struct Paatos {
    syy: Option<String>,
}

fn kelvollinen_palvelin(p: &str) -> bool {
    !p.is_empty() && p.len() <= 253 && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
}

async fn paata(state: &AppState, auth: &crate::auth::session::Auth, palvelin: &str, tila: &str, syy: Option<String>) -> AppResult<StatusCode> {
    kaytossa(state)?;
    crate::toiveet::require_owner(auth)?;
    let palvelin = palvelin.to_ascii_lowercase();
    if !kelvollinen_palvelin(&palvelin) {
        return Err(AppError::BadRequest("virheellinen palvelin".into()));
    }
    let syy = syy.map(|s| siisti(&s, 300)).filter(|s| !s.is_empty());
    let r = sqlx::query("update oma_palvelin set tila = $2, syy = $3, kasittelija = $4, kasitelty_at = now() where palvelin = $1")
        .bind(&palvelin)
        .bind(tila)
        .bind(&syy)
        .bind(auth.account.id)
        .execute(&state.db)
        .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    state.omat.lataa(&state.db).await;
    crate::db::audit(&state.db, Some(auth.account.id), auth.profile.as_ref().map(|p| p.id), "oma_palvelin_paatos", json!({ "palvelin": palvelin, "tila": tila })).await;
    tracing::info!(tapahtuma = "oma_palvelin", palvelin = %palvelin, tila = %tila, "omat kanavat: ylläpitäjän päätös");
    if tila == "hyvaksytty" {
        // beta.34: palvelinta odottaneet kanavat (myös liittyvät palvelimet) kokeillaan uudelleen.
        tokio::spawn(uudelleenkoe(state.clone()));
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn admin_hyvaksy(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Path(palvelin): Path<String>,
) -> AppResult<StatusCode> {
    paata(&state, &auth, &palvelin, "hyvaksytty", None).await
}

pub async fn admin_hylkaa(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Path(palvelin): Path<String>,
    Json(b): Json<Paatos>,
) -> AppResult<StatusCode> {
    paata(&state, &auth, &palvelin, "hylatty", b.syy).await
}

// ------------------------------------------------------------ Matrix

/// Ilmoitus ylläpitäjille odottavista palvelimista (uudet, enintään 7 vrk vanhat).
/// Ajetaan uuden pyynnön jälkeen ja 10 minuutin välein; lähetetty merkitään.
pub async fn ilmoita(state: &AppState) {
    if state.matrix.is_none() || !state.cfg.livetv.omat {
        return;
    }
    let odottavat = match sqlx::query(
        r#"select p.palvelin, p.liittyy, coalesce(a.display_name, '–') as pyytaja,
                  (select coalesce(array_agg(x.nimi), '{}') from (select distinct k.nimi from oma_kanava k
                     where k.palvelin = p.palvelin and not k.yksityinen order by k.nimi limit 5) x) as esimerkit
             from oma_palvelin p left join account a on a.id = p.pyytaja
            where p.tila = 'odottaa' and p.matrix_ilmoitettu_at is null and p.pyydetty_at > now() - interval '7 days'
            order by p.pyydetty_at limit 20"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "omat kanavat: odottavien luku");
            return;
        }
    };
    if odottavat.is_empty() {
        return;
    }
    let yllapitajat = match sqlx::query("select id, matrix_localpart from account where 'admin' = any(roles) and matrix_localpart is not null")
        .fetch_all(&state.db)
        .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "omat kanavat: ylläpitäjien luku");
            return;
        }
    };
    let linkki = format!("{}/asetukset#kanavalahteet", state.link_origin());
    for p in &odottavat {
        let palvelin: String = p.try_get("palvelin").unwrap_or_default();
        let pyytaja: String = p.try_get("pyytaja").unwrap_or_default();
        let esimerkit: Vec<String> = p.try_get("esimerkit").unwrap_or_default();
        let liittyy: Option<String> = p.try_get("liittyy").ok().flatten();
        let viesti = viesti(&palvelin, &pyytaja, &esimerkit, liittyy.as_deref(), &linkki);
        let mut lahti = false;
        for a in &yllapitajat {
            let (Ok(id), Ok(lp)) = (a.try_get::<Uuid, _>("id"), a.try_get::<String, _>("matrix_localpart")) else { continue };
            let txn = format!("palvelin-{}-{}", palvelin.replace('.', "_"), id.simple());
            match crate::matrix::notice_account(state, id, &lp, &txn, &viesti).await {
                Ok(true) => lahti = true,
                Ok(false) => {}
                Err(e) => tracing::warn!(virhe = %e, "omat kanavat: Matrix-ilmoitus"),
            }
        }
        if lahti {
            let _ = sqlx::query("update oma_palvelin set matrix_ilmoitettu_at = now() where palvelin = $1").bind(&palvelin).execute(&state.db).await;
            tracing::info!(tapahtuma = "matrix_ilmoitus", palvelin = %palvelin, "omat kanavat: ylläpitäjille ilmoitettu");
        }
    }
}

pub fn viesti(palvelin: &str, pyytaja: &str, esimerkit: &[String], liittyy: Option<&str>, linkki: &str) -> crate::matrix::Message {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    // beta.34: liittyvällä palvelimella ei ole omia kanavia; kerrotaan, minkä listan kanavat sitä tarvitsevat.
    let kanavat = match (esimerkit.is_empty(), liittyy) {
        (true, Some(l)) => format!("palvelimen {l} kanavat (uudelleenohjaus tai palat)"),
        (true, None) => "–".to_string(),
        (false, _) => esimerkit.join(", "),
    };
    crate::matrix::Message {
        plain: format!(
            "Uusi kanavapalvelin odottaa hyväksyntää: {palvelin}\nPyytäjä: {pyytaja}\nKanavat: {kanavat}\nHyväksy tai hylkää: {linkki}"
        ),
        html: format!(
            "Uusi kanavapalvelin odottaa hyväksyntää: <b>{}</b><br>Pyytäjä: {}<br>Kanavat: {}<br><a href=\"{}\">Hyväksy tai hylkää Mediassa</a>",
            esc(palvelin),
            esc(pyytaja),
            esc(&kanavat),
            esc(linkki)
        ),
    }
}

/// Taustatehtävä: hyväksytyt palvelimet muistiin ja Matrix-ilmoitukset 10 minuutin välein.
pub async fn run(state: AppState) {
    state.omat.lataa(&state.db).await;
    // beta.34: käynnistyksen jälkeen epäonnistuneet toistokokeet uudelleen (läpivienti on voinut
    // muuttua, esim. uudelleenohjaukset ja liittyvät palvelimet).
    let st = state.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(20)).await;
        uudelleenkoe(st).await;
    });
    loop {
        ilmoita(&state).await;
        crate::omat_jako::ilmoita(&state).await;
        tokio::time::sleep(Duration::from_secs(600)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> url::Url {
        url::Url::parse(s).unwrap()
    }

    #[test]
    fn julkiset_osoitteet() {
        for ip in ["8.8.8.8", "1.1.1.1", "2a00:1450:4010::200e", "195.197.0.1"] {
            assert!(julkinen_ip(ip.parse().unwrap(), false), "{ip}");
        }
        for ip in [
            "127.0.0.1", "10.0.0.1", "172.16.5.4", "172.31.255.255", "10.20.0.54", "100.64.0.3", "100.127.255.254",
            "169.254.169.254", "0.0.0.0", "255.255.255.255", "224.0.0.1", "192.0.0.8", "192.0.2.1", "198.18.0.1",
            "240.0.0.1", "::1", "::", "fd00::1", "fe80::1", "::ffff:192.168.1.1", "::ffff:127.0.0.1", "64:ff9b::a00:1",
            "2002:c0a8:101::1", "2001:0:4136:e378::1", "2001:db8::1",
        ] {
            assert!(!julkinen_ip(ip.parse().unwrap(), false), "{ip}");
        }
        // Kehitystila: vain paikallinen kone lisäksi, ei muuta sisäverkkoa.
        assert!(julkinen_ip("127.0.0.1".parse().unwrap(), true));
        assert!(julkinen_ip("::1".parse().unwrap(), true));
        assert!(!julkinen_ip("192.168.1.1".parse().unwrap(), true));
        assert!(!julkinen_ip("100.64.0.8".parse().unwrap(), true));
    }

    #[test]
    fn osoitteen_saannot() {
        let est = vec!["example.org".to_string()];
        assert!(tarkista_osoite(&u("https://yletv.akamaized.net/hls/live/x.m3u8"), false, &est).is_ok());
        assert!(tarkista_osoite(&u("http://example.com/lista.m3u"), false, &est).is_ok());
        for (s, syy) in [
            ("ftp://example.com/x", "http"),
            ("https://user:pw@example.com/x", "tunnus"),
            ("https://10.0.0.1/x.m3u8", "IP"),
            ("https://8.8.8.8/x.m3u8", "IP"),
            ("https://[2a00::1]/x.m3u8", "IP"),
            ("https://example.com:8080/x", "portit"),
            ("https://localhost/x", "sisäverkon"),
            ("https://nas/x", "sisäverkon"),
            ("https://nas.local/x", "sisäverkon"),
            ("https://router.home.arpa/x", "sisäverkon"),
            ("https://media.example.org/x", "kodin"),
            ("https://example.org./x", "kodin"),
        ] {
            let e = tarkista_osoite(&u(s), false, &est).expect_err(s);
            assert!(e.contains(syy), "{s}: {e}");
        }
        // Kehitystila: localhost ja muut portit testipalvelimille, IP-osoite ei silloinkaan.
        assert!(tarkista_osoite(&u("http://localhost:9700/lista.m3u"), true, &[]).is_ok());
        assert!(tarkista_osoite(&u("http://127.0.0.1:9700/lista.m3u"), true, &[]).is_err());
        assert!(tarkista_osoite(&u("https://media.example.org./x"), true, &est).is_err());
    }

    #[test]
    fn m3u_jasennys() {
        let lista = "\u{feff}#EXTM3U url-tvg=\"https://epg.example/x.xml\"\n\
            #EXTINF:-1 tvg-id=\"DasErste.de\" tvg-logo=\"https://x/l.png\" group-title=\"Saksa\",Das Erste, HD\n\
            https://daserste.example/hls/int/master.m3u8\n\
            #EXTINF:-1 group-title=\"Uutiset\",DW\n#EXTVLCOPT:http-user-agent=Mozilla\nhttps://dw.example/dw.m3u8\n\
            #EXTINF:-1,Paljas\nhttp://192.0.2.37/live/1.m3u8\n\
            #EXTINF:-1,Putki\nhttps://x.example/a.m3u8|User-Agent=foo\n\
            #EXTINF:-1,RTMP\nrtmp://x.example/live\n\
            #EXTINF:-1,Sama\nhttps://daserste.example/hls/int/master.m3u8\n\
            #EXTINF:-1 tvg-name=\"Nimetty\",\n#EXTGRP:Muut\nhttps://n.example/n.m3u8\n\
            https://ilman.example/i.m3u8\n";
        let j = jasenna(lista, |x| tarkista_osoite(x, false, &[])).unwrap();
        assert_eq!(j.kanavat.len(), 3, "{:?}", j.kanavat);
        assert_eq!(j.kanavat[0], Merkinta {
            n: "Das Erste, HD".into(),
            u: "https://daserste.example/hls/int/master.m3u8".into(),
            g: Some("Saksa".into()),
            t: Some("DasErste.de".into())
        });
        assert_eq!(j.kanavat[1].n, "Nimetty");
        assert_eq!(j.kanavat[1].g.as_deref(), Some("Muut"));
        assert_eq!(j.kanavat[2].n, "ilman.example");
        // DW (erikoisotsake), paljas IP, putki, RTMP ja kaksoiskappale ohitetaan.
        assert_eq!(j.ohitettu, 5);
        assert!(jasenna("<html>", |_| Ok(())).is_err());
        let iso: String = std::iter::once("#EXTM3U\n".to_string())
            .chain((0..5001).map(|i| format!("#EXTINF:-1,K{i}\nhttps://k.example/{i}.m3u8\n")))
            .collect();
        assert!(jasenna(&iso, |_| Ok(())).unwrap_err().contains("5000"));
    }

    #[test]
    fn lapiviennin_viittaukset() {
        let m = u("https://cdn.example/live/kanava/master.m3u8?token=1");
        assert_eq!(lapivietava(&m, "v1/index.m3u8").unwrap().as_str(), "https://cdn.example/live/kanava/v1/index.m3u8");
        assert!(lapivietava(&m, "https://cdn.example/live/kanava/v2/i.m3u8").is_some());
        assert!(lapivietava(&m, "../toinen/i.m3u8").is_none());
        assert!(lapivietava(&m, "https://muu.example/live/kanava/i.m3u8").is_none());
        assert!(lapivietava(&m, "/juuri/i.m3u8").is_none());
        // beta.34: AES-128-avain kulkee läpi (Pluto), muu tiedostomuoto ei.
        assert!(lapivietava(&m, "v1/avain.key").is_some());
        assert!(lapivietava(&m, "v1/avain.bin").is_none());
        assert_eq!(ensimmainen_uri("#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\n\nv1.m3u8\n", "#EXT-X-STREAM-INF").as_deref(), Some("v1.m3u8"));
        assert_eq!(ensimmainen_pala("#EXTM3U\n#EXTINF:6,\nseg1.ts\n").as_deref(), Some("seg1.ts"));
        assert_eq!(uri_attribuutti("#EXT-X-MAP:URI=\"init.mp4\"").as_deref(), Some("init.mp4"));
    }

    #[test]
    fn matrix_viesti() {
        let m = viesti("x<y>.example", "Onni", &["A".into(), "B & C".into()], None, "https://media.example/asetukset#kanavalahteet");
        let l = viesti("cdn.example", "Onni", &[], Some("lista.example"), "https://media.example/");
        assert!(l.plain.contains("Kanavat: palvelimen lista.example kanavat"));
        assert!(m.plain.contains("x<y>.example") && m.plain.contains("Kanavat: A, B & C"));
        assert!(m.html.contains("<b>x&lt;y&gt;.example</b>") && m.html.contains("B &amp; C"));
    }

    #[test]
    fn palvelimen_nimi() {
        assert!(kelvollinen_palvelin("cdn-1.example.com"));
        assert!(!kelvollinen_palvelin("a/b"));
        assert!(!kelvollinen_palvelin(""));
        assert_eq!(palvelin_of(&u("https://CDN.Example.com./x")), "cdn.example.com");
    }
}
