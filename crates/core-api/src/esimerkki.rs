//! Esimerkkikanava (0.6.0, päätös 3.12.2026): suora TV ja tallennus ilman viritinlaitetta.
//!
//! Asennusvelho tarjoaa valmiiksi valittuna yhden kanavan, jonka lähettäjä sallii uudelleenkäytön:
//! **EbS** (European Broadcasting Service, Euroopan komissio). Komission Audiovisual Servicen
//! käyttöehdot: EU:n omistama sisältö on CC BY 4.0 -lisenssillä, kun lähde mainitaan
//! (`© European Union, <vuosi>, licensed under CC BY 4.0`) eikä sisältöä vääristetä. Logot ja nimet
//! eivät kuulu lisenssiin, joten kanavalla ei ole logoa. (Al Jazeera English hylättiin 3.12.:
//! käyttöehdot kieltävät virran välittämisen ja tallentamisen toisen sovelluksessa.)
//!
//! Esimerkki on tavallinen M3U-kanavalähde Jellyfinissä, joten katselu ja tallennus toimivat kuten
//! muillakin kanavilla. Ydin tarjoaa Jellyfinille kaksi pientä tiedostoa sisäverkossa:
//! * `GET /api/livetv/esimerkki.m3u`: yhden kanavan lista (lähetys suoraan komission palvelimelta);
//! * `GET /api/livetv/esimerkki.xml`: XMLTV-opas, jonka ydin muuntaa komission aikataulusta
//!   (sama rajapinta, jota komission oma sivu käyttää) ja pitää välimuistissa [`OPAS_IKA`].
//!
//! Molemmat vastaavat 404, kun esimerkki ei ole käytössä: mitään ei haeta verkosta ilman asentajan
//! valintaa. Komission palvelin on läpivientilistalla, joten selain saa kaikki 27 ääniraitaa
//! (myös suomen) suoraan.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use axum::{
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use quick_xml::escape::escape;
use serde_json::Value;
use time::{OffsetDateTime, format_description::FormatItem, macros::format_description};

use crate::{
    config::{LiveTvConfig, TunerSpec},
    state::AppState,
};

/// Kanavan nimi (näkyy kanavalistan ryhmäotsikkona ja kanavana).
pub const NIMI: &str = "EbS";
/// Kanavan numero: korkea, jotta oma antenni- tai M3U-lista saa alkupään numerot.
pub const NUMERO: &str = "99";
/// Kanavan tunniste listassa ja oppaassa (yhdistää ohjelmat kanavaan).
pub const TVG_ID: &str = "ebs.deplex";
/// Lähetyksen palvelin (läpivientilistalle).
pub const PALVELIN: &str = "streams.prd.commavservices.eu";
/// Lähetys: komission oma HLS (luettu komission sivulta 3.12.2026).
pub const VIRTA: &str = "https://streams.prd.commavservices.eu/live/ebs/index.m3u8";
/// Komission aikataulu (sama rajapinta kuin audiovisual.ec.europa.eu/en/ebs/grid).
const AIKATAULU: &str = "https://8hwk2cyeyb.execute-api.eu-west-1.amazonaws.com/parrotfish-prod/ebs/grid";
/// Lähde ja lisenssi (näytetään ylläpidossa ja ohjelmatiedoissa).
pub const LAHDE: &str = "https://audiovisual.ec.europa.eu/en/ebs";
pub const EHDOT: &str = "https://audiovisual.ec.europa.eu/en/conditions-of-use";
/// Kuinka kauan muunnettu opas kelpaa ennen uutta hakua.
const OPAS_IKA: Duration = Duration::from_secs(6 * 3600);
/// Montako päivää eteenpäin opas haetaan (tämä päivä mukaan lukien).
const PAIVIA: i64 = 4;
/// Ohjelman pituus, kun komissio ei vielä tiedä sitä (tulevat ohjelmat).
const OLETUSKESTO: time::Duration = time::Duration::minutes(30);
/// 0.7.1: komission aikataulussa on vain päivän suorat lähetykset (3–4 kpl); muun ajan EbS näyttää
/// tallenteita ja uusintoja, joita ei listata. Aukot täytetään tällä yleisohjelmalla tasatunnein,
/// jotta oppaassa näkyy aina jotain.
pub const TAYTE_NIMI: &str = "EbS – EU news and recorded events";
const TAYTE_KUVAUS: &str = "Between its live programmes, EbS (Europe by Satellite) shows recordings of EU events, press conferences and background footage. Live programmes are listed separately in the guide.";

/// Lisenssimerkintä, jonka CC BY 4.0 edellyttää.
pub fn attribuutio(vuosi: i32) -> String {
    format!("© European Union, {vuosi}, licensed under CC BY 4.0")
}

/// 0.8.0: esimerkki on tavallinen kanavalähteen rivi (nimi, M3U-osoite, opas), jonka ylläpitäjä näkee,
/// voi muokata ja poistaa. Ydin tarjoaa vain lähteen tiedostot (`/api/livetv/esimerkki.m3u` ja `.xml`),
/// koska komissio ei julkaise valmista M3U-listaa eikä XMLTV-opasta.
pub fn rivi(lt: &LiveTvConfig) -> TunerSpec {
    TunerSpec { name: NIMI.into(), kind: "m3u".into(), url: m3u_url(lt), count: 2, guide: Some(opas_url(lt)) }
}

/// Kanavalistan osoite Jellyfinille (sisäverkossa).
pub fn m3u_url(lt: &LiveTvConfig) -> String {
    format!("{}/api/livetv/esimerkki.m3u", lt.sisainen_url.trim_end_matches('/'))
}

/// Jellyfinin XMLTV-oppaan osoite esimerkille.
pub fn opas_url(lt: &LiveTvConfig) -> String {
    format!("{}/api/livetv/esimerkki.xml", lt.sisainen_url.trim_end_matches('/'))
}

/// Onko jokin kanavalähde esimerkin lista (vain silloin ydin hakee komission aikataulua).
pub fn kaytossa(lt: &LiveTvConfig) -> bool {
    let url = m3u_url(lt);
    lt.tuners.iter().any(|t| t.url == url)
}

/// Esimerkin vaatimat lisäasetukset, kun sen rivi on lähteissä: lähetyspalvelin läpivientiin ja
/// tallennuskansio. Palauttaa, onko esimerkki käytössä.
pub fn valmistele(lt: &mut LiveTvConfig) -> bool {
    if !kaytossa(lt) {
        return false;
    }
    if !lt.passthrough_hosts.iter().any(|h| h == PALVELIN) {
        lt.passthrough_hosts.push(PALVELIN.into());
    }
    if lt.recording_path.is_none() {
        lt.recording_path = Some("/recordings".into());
    }
    true
}

/// Yhden kanavan M3U-lista.
pub fn m3u() -> String {
    format!("#EXTM3U\n#EXTINF:-1 tvg-id=\"{TVG_ID}\" tvg-chno=\"{NUMERO}\" tvg-name=\"{NIMI}\" group-title=\"{NIMI}\",{NIMI}\n{VIRTA}\n")
}

// ---------------------------------------------------------------- opas

const XMLTV_AIKA: &[FormatItem<'static>] = format_description!("[year][month][day][hour][minute][second] +0000");
const PAIVA: &[FormatItem<'static>] = format_description!("[year][month][day]");

/// Esimerkin tila ja muunnettu opas välimuistissa. `paalla` vaihtuu heti, kun ylläpito tallentaa
/// asetuksen, jotta Jellyfin saa listan ja oppaan jo tallennuksen jälkeisessä oppaan päivityksessä
/// (läpivienti selaimelle tulee käyttöön uudelleenkäynnistyksessä).
pub struct Opas {
    http: reqwest::Client,
    viimeisin: Mutex<Option<(Instant, String)>>,
    paalla: AtomicBool,
}

impl Opas {
    pub fn new(paalla: bool) -> Self {
        Self {
            paalla: AtomicBool::new(paalla),
            http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(20))
                .redirect(reqwest::redirect::Policy::none())
                .user_agent(concat!("deplex/", env!("CARGO_PKG_VERSION")))
                .build()
                .expect("esimerkin http-asiakas"),
            viimeisin: Mutex::new(None),
        }
    }

    pub fn paalla(&self) -> bool {
        self.paalla.load(Ordering::Relaxed)
    }

    pub fn aseta(&self, paalla: bool) {
        self.paalla.store(paalla, Ordering::Relaxed);
    }

    /// Voimassa oleva opas välimuistista tai uusi haku. Haun epäonnistuessa palautetaan vanha opas,
    /// jos sellainen on; muuten virhe.
    async fn hae(&self, nyt: OffsetDateTime) -> Result<String, String> {
        if let Some((t, x)) = self.viimeisin.lock().expect("oppaan lukko").as_ref()
            && t.elapsed() < OPAS_IKA
        {
            return Ok(x.clone());
        }
        let alku = nyt.date();
        let loppu = alku + time::Duration::days(PAIVIA - 1);
        let q = [
            ("channelName", "EBS".to_string()),
            ("dateFrom", alku.format(PAIVA).unwrap_or_default()),
            ("dateTo", loppu.format(PAIVA).unwrap_or_default()),
            ("withCompleteThesaurusData", "false".to_string()),
        ];
        let tulos = async {
            let r = self.http.get(AIKATAULU).query(&q).send().await.map_err(|e| e.to_string())?;
            if !r.status().is_success() {
                return Err(format!("aikataulu vastasi {}", r.status()));
            }
            let v: Value = r.json().await.map_err(|e| e.to_string())?;
            Ok(xmltv(&v, nyt.year()))
        }
        .await;
        let mut lukko = self.viimeisin.lock().expect("oppaan lukko");
        match tulos {
            Ok(x) => {
                *lukko = Some((Instant::now(), x.clone()));
                Ok(x)
            }
            Err(e) => match lukko.as_ref() {
                Some((_, vanha)) => {
                    tracing::warn!(virhe = %e, "esimerkkikanavan opasta ei saatu; käytetään edellistä");
                    Ok(vanha.clone())
                }
                None => Err(e),
            },
        }
    }
}

/// Poistaa HTML-merkinnät (komission otsikot ovat `<p>…</p>`) ja tiivistää välit.
fn teksti(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut tagissa = false;
    for c in html.chars() {
        match c {
            '<' => tagissa = true,
            '>' => {
                tagissa = false;
                out.push(' ');
            }
            _ if !tagissa => out.push(c),
            _ => {}
        }
    }
    let out = out.replace("&nbsp;", " ").replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Ensimmäinen englanninkielinen (tai mikä tahansa) teksti listasta `[{language, content}]`.
fn kieli_teksti(v: &Value) -> Option<String> {
    let a = v.as_array()?;
    let valittu = a.iter().find(|t| t["language"].as_str() == Some("EN")).or_else(|| a.first())?;
    let t = teksti(valittu["content"].as_str()?);
    (!t.is_empty()).then_some(t)
}

/// Komission aikataulu (päivät → ohjelmat) XMLTV-muotoon.
pub fn xmltv(aikataulu: &Value, vuosi: i32) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<tv generator-info-name=\"Deplex\">\n");
    out.push_str(&format!("  <channel id=\"{TVG_ID}\"><display-name>{NIMI}</display-name><url>{LAHDE}</url></channel>\n"));
    let attr = attribuutio(vuosi);
    // (alku, kesto s; 0 = ei tiedossa, nimi, kuvaus, suora). Tulevilla ohjelmilla komissio ei tiedä kestoa (0):
    // ohjelma jatkuu seuraavan alkuun, enintään [`OLETUSKESTO`].
    let mut rivit: Vec<(OffsetDateTime, f64, String, Option<String>, bool)> = Vec::new();
    for paiva in aikataulu.as_array().into_iter().flatten() {
        for p in paiva["programs"].as_array().into_iter().flatten() {
            if p["status"].as_str().is_some_and(|s| s != "PUBLISHED") {
                continue;
            }
            let Some(alku) = p["startDatetime"].as_str().and_then(|s| OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).ok()) else {
                continue;
            };
            let kesto = p["duration"].as_f64().filter(|k| k.is_finite() && *k > 0.0).unwrap_or(0.0);
            let Some(nimi) = kieli_teksti(&p["titles"]) else { continue };
            let kuvaus = p["transmissions"]
                .as_array()
                .and_then(|t| t.iter().find_map(|t| kieli_teksti(&t["media"]["summaries"])));
            let suora = p["broadcastStatus"].as_str() == Some("LIVE");
            rivit.push((alku, kesto, nimi, kuvaus, suora));
        }
    }
    rivit.sort_by_key(|o| o.0);
    rivit.dedup_by_key(|o| o.0);
    let mut ohjelmat: Vec<(OffsetDateTime, OffsetDateTime, String, Option<String>, bool)> = Vec::with_capacity(rivit.len());
    for (i, (alku, kesto, nimi, kuvaus, suora)) in rivit.iter().enumerate() {
        let seuraava = rivit.get(i + 1).map(|r| r.0);
        let loppu = if *kesto > 0.0 {
            *alku + time::Duration::seconds_f64(*kesto)
        } else {
            let oletus = *alku + OLETUSKESTO;
            seuraava.map_or(oletus, |s| s.min(oletus))
        };
        if loppu > *alku {
            ohjelmat.push((*alku, loppu, nimi.clone(), kuvaus.clone(), *suora));
        }
    }
    // Aukot täytteellä: koko haettu jakso ensimmäisen päivän alusta viimeisen päivän loppuun (UTC).
    let paivat: Vec<time::Date> = aikataulu
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| p["date"].as_str().and_then(|d| time::Date::parse(d, PAIVA).ok()))
        .collect();
    if let (Some(eka), Some(vika)) = (paivat.iter().min(), paivat.iter().max()) {
        let jakso_alku = eka.midnight().assume_utc();
        let jakso_loppu = (*vika + time::Duration::days(1)).midnight().assume_utc();
        let mut taytteet = Vec::new();
        let mut kohta = jakso_alku;
        for (alku, loppu, ..) in ohjelmat.iter().chain(std::iter::once(&(jakso_loppu, jakso_loppu, String::new(), None, false))) {
            let raja = (*alku).min(jakso_loppu);
            while kohta < raja {
                // Seuraava tasatunti, kuitenkin enintään aukon loppuun.
                let tunti = kohta.replace_minute(0).and_then(|t| t.replace_second(0)).and_then(|t| t.replace_nanosecond(0)).unwrap_or(kohta)
                    + time::Duration::HOUR;
                let pala_loppu = tunti.min(raja);
                if pala_loppu - kohta >= time::Duration::MINUTE {
                    taytteet.push((kohta, pala_loppu, TAYTE_NIMI.to_string(), Some(TAYTE_KUVAUS.to_string()), false));
                }
                kohta = pala_loppu;
            }
            kohta = kohta.max(*loppu);
        }
        ohjelmat.extend(taytteet);
        ohjelmat.sort_by_key(|o| o.0);
    }
    for (alku, loppu, nimi, kuvaus, suora) in &ohjelmat {
        let (Ok(a), Ok(l)) = (alku.to_offset(time::UtcOffset::UTC).format(XMLTV_AIKA), loppu.to_offset(time::UtcOffset::UTC).format(XMLTV_AIKA)) else {
            continue;
        };
        let desc = match kuvaus {
            Some(k) if k != nimi => format!("{k}\n\n{attr}"),
            _ => attr.clone(),
        };
        out.push_str(&format!(
            "  <programme start=\"{a}\" stop=\"{l}\" channel=\"{TVG_ID}\"><title lang=\"en\">{}</title><desc lang=\"en\">{}</desc><category lang=\"en\">news</category>{}</programme>\n",
            escape(nimi.as_str()),
            escape(desc.as_str()),
            if *suora { "<live/>" } else { "" }
        ));
    }
    out.push_str("</tv>\n");
    out
}

// ---------------------------------------------------------------- reitit

fn ei_kaytossa() -> Response {
    StatusCode::NOT_FOUND.into_response()
}

/// `GET /api/livetv/esimerkki.m3u` (Jellyfin hakee sisäverkosta). 0.8.0: aina saatavilla, jotta
/// ylläpitäjä voi avata tiedoston ja nähdä, miltä M3U-lista näyttää; se ei hae mitään ulkoa.
pub async fn lista() -> Response {
    ([(header::CONTENT_TYPE, "audio/x-mpegurl; charset=utf-8"), (header::CACHE_CONTROL, "no-store")], m3u()).into_response()
}

/// `GET /api/livetv/esimerkki.xml` (Jellyfin hakee sisäverkosta oppaan päivityksessä).
pub async fn opas(State(state): State<AppState>) -> Response {
    if !state.esimerkki_opas.paalla() {
        return ei_kaytossa();
    }
    match state.esimerkki_opas.hae(OffsetDateTime::now_utc()).await {
        Ok(x) => ([(header::CONTENT_TYPE, "application/xml; charset=utf-8"), (header::CACHE_CONTROL, "no-store")], x).into_response(),
        Err(e) => {
            tracing::warn!(virhe = %e, "esimerkkikanavan opasta ei saatu");
            StatusCode::BAD_GATEWAY.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn m3u_on_yksi_kanava() {
        let m = m3u();
        assert!(m.starts_with("#EXTM3U\n"));
        assert_eq!(m.lines().filter(|l| l.starts_with("#EXTINF")).count(), 1);
        assert!(m.contains("tvg-id=\"ebs.deplex\""));
        assert!(m.lines().last().unwrap().starts_with("https://streams.prd.commavservices.eu/"));
    }

    #[test]
    fn rivi_ja_valmistelu() {
        let mut lt = LiveTvConfig { sisainen_url: "http://deplex:8080/".into(), ..Default::default() };
        assert!(!valmistele(&mut lt), "ilman riviä esimerkki ei ole käytössä");
        assert!(lt.passthrough_hosts.is_empty());
        let r = rivi(&lt);
        assert_eq!(r.url, "http://deplex:8080/api/livetv/esimerkki.m3u");
        assert_eq!(r.guide.as_deref(), Some("http://deplex:8080/api/livetv/esimerkki.xml"));
        lt.tuners.push(r.clone());
        assert!(valmistele(&mut lt));
        assert!(valmistele(&mut lt));
        assert_eq!(lt.passthrough_hosts, vec![PALVELIN.to_string()], "kerran");
        assert_eq!(lt.recording_path.as_deref(), Some("/recordings"));
        assert!(lt.guide_paths().contains(&"http://deplex:8080/api/livetv/esimerkki.xml".to_string()));
        let t = crate::config::parse_tuners(&format!("{}|m3u|{}|2|{}", r.name, r.url, r.guide.unwrap())).expect("kelpaa viritinmuodoksi");
        assert_eq!(t[0], rivi(&lt));
    }

    #[test]
    fn aikataulu_xmltv_muotoon() {
        let v = json!([{
            "date": "20261203",
            "programs": [
                { "startDatetime": "2026-12-03T08:15:05.320Z", "duration": 128, "status": "PUBLISHED", "broadcastStatus": "LIVE",
                  "titles": [{ "language": "FR", "content": "<p>Ranska</p>" }, { "language": "EN", "content": "<p>Council &amp; Parliament in <b>Brussels</b></p>" }],
                  "transmissions": [{ "media": { "summaries": [{ "language": "EN", "content": "<p>Doorstep</p>" }] } }] },
                { "startDatetime": "2026-12-03T07:00:00Z", "duration": 600, "status": "PUBLISHED",
                  "titles": [{ "language": "EN", "content": "Stockshots <x>" }] },
                { "startDatetime": "2026-12-03T09:00:00Z", "duration": 60, "status": "DRAFT", "titles": [{ "language": "EN", "content": "Luonnos" }] },
                { "startDatetime": "2026-12-03T10:00:00Z", "duration": 0, "status": "PUBLISHED", "titles": [{ "language": "EN", "content": "Tuleva" }] },
                { "startDatetime": "2026-12-03T10:10:00Z", "duration": 0, "status": "PUBLISHED", "titles": [{ "language": "EN", "content": "Viimeinen" }] },
                { "startDatetime": "2026-12-03T11:00:00Z", "duration": 3501.88, "status": "PUBLISHED", "titles": [{ "language": "EN", "content": "Desimaali" }] }
            ]
        }]);
        let x = xmltv(&v, 2026);
        let omat = x.matches("<programme ").count() - x.matches(TAYTE_NIMI).count();
        assert_eq!(omat, 5, "{x}");
        assert!(x.contains("start=\"20261203100000 +0000\" stop=\"20261203101000 +0000\""), "kesto 0 → seuraavan alkuun");
        assert!(x.contains("start=\"20261203101000 +0000\" stop=\"20261203104000 +0000\""), "kesto 0, ei seuraavaa → 30 min");
        assert!(x.contains("start=\"20261203110000 +0000\" stop=\"20261203115821 +0000\""), "desimaalikesto");
        let eka = x.find("start=\"20261203070000 +0000\"").expect("järjestys aikajärjestykseen");
        let toka = x.find("start=\"20261203081505 +0000\" stop=\"20261203081713 +0000\"").expect("kesto sekunteina");
        assert!(eka < toka);
        assert!(x.contains("<title lang=\"en\">Council &amp; Parliament in Brussels</title>"));
        assert!(x.contains("Doorstep\n\n© European Union, 2026, licensed under CC BY 4.0"));
        assert!(x.contains("Stockshots"));
        assert!(!x.contains("<x>"), "HTML pois");
        assert!(!x.contains("Luonnos"));
        assert_eq!(x.matches("<live/>").count(), 1);
        quick_xml::Reader::from_str(&x).read_event().expect("kelvollinen XML");
    }

    /// 0.7.1: koko päivä on katettu ilman aukkoja ja päällekkäisyyksiä; täyte tasatunnein.
    #[test]
    fn aukot_taytetaan() {
        let v = json!([{
            "date": "20261204",
            "programs": [
                { "startDatetime": "2026-12-04T00:00:00Z", "duration": 0, "status": "PUBLISHED", "titles": [{ "language": "EN", "content": "Yo" }] },
                { "startDatetime": "2026-12-04T11:00:00Z", "duration": 0, "status": "PUBLISHED", "titles": [{ "language": "EN", "content": "Briefing" }] },
                { "startDatetime": "2026-12-04T18:45:00Z", "duration": 1800, "status": "PUBLISHED", "titles": [{ "language": "EN", "content": "Ilta" }] }
            ]
        }]);
        let x = xmltv(&v, 2026);
        let aika = |s: &str| OffsetDateTime::parse(&format!("{}-{}-{}T{}:{}:{}Z", &s[0..4], &s[4..6], &s[6..8], &s[8..10], &s[10..12], &s[12..14]), &time::format_description::well_known::Rfc3339).unwrap();
        let mut jaksot: Vec<(OffsetDateTime, OffsetDateTime)> = x
            .match_indices("<programme start=\"")
            .map(|(i, _)| {
                let a = &x[i + 18..i + 32];
                let j = x[i..].find("stop=\"").unwrap() + i + 6;
                (aika(a), aika(&x[j..j + 14]))
            })
            .collect();
        jaksot.sort();
        assert_eq!(jaksot.first().unwrap().0, aika("20261204000000"));
        assert_eq!(jaksot.last().unwrap().1, aika("20261205000000"));
        for w in jaksot.windows(2) {
            assert_eq!(w[0].1, w[1].0, "ei aukkoja eikä päällekkäisyyksiä: {w:?}");
        }
        assert!(x.contains(&format!("start=\"20261204003000 +0000\" stop=\"20261204010000 +0000\" channel=\"{TVG_ID}\"><title lang=\"en\">{}", escape(TAYTE_NIMI))), "täyte tasatuntiin");
        assert!(x.contains("start=\"20261204184500 +0000\" stop=\"20261204191500 +0000\""));
        assert!(jaksot.iter().all(|(a, l)| *l - *a <= time::Duration::HOUR), "täyte enintään tunnin paloina");
    }

    /// Todellinen komission aikataulu (tallennettu tiedosto): `DEPLEX_EBS_JSON=… cargo test -- --ignored todellinen`.
    #[test]
    #[ignore]
    fn todellinen_aikataulu() {
        let polku = std::env::var("DEPLEX_EBS_JSON").expect("DEPLEX_EBS_JSON");
        let v: Value = serde_json::from_str(&std::fs::read_to_string(polku).unwrap()).unwrap();
        let x = xmltv(&v, 2026);
        let mut r = quick_xml::Reader::from_str(&x);
        loop {
            match r.read_event().expect("kelvollinen XML") {
                quick_xml::events::Event::Eof => break,
                _ => {}
            }
        }
        println!("{x}");
        assert!(x.matches("<programme ").count() > 0);
    }
}
