//! Omien kanavien ohjelmaopas (beta.35, päätös 2.11.2026: A — kanavakohtainen opas iptv-org-hakijalla).
//!
//! Käyttäjä valitsee omalle kanavalle opaslähteen iptv-org:n luettelosta (`site` + `site_id`; hakemisto
//! `DEPLEX_LIVETV_OMAT_OPAS_HAKEMISTO`, rakennus `tools/epg/hakemisto.py`). Ydin kirjoittaa kaikista
//! valinnoista yhden `channels.xml`-tiedoston jaettuun kansioon; `media-epg`-kontti (virallinen
//! `ghcr.io/iptv-org/epg` + kääre `deploy/livetv/epg/`) hakee oppaan ulkoa, kun tiedosto muuttuu ja
//! ajastetusti, ja tarjoaa `guide.xml`:n sisäverkossa. Ydin lukee oppaan, tallettaa ohjelmat
//! lähdeavaimittain (`oma_ohjelma`) ja näyttää ne kanavalistassa (nyt / seuraavaksi), oppaassa ja
//! TV-sovelluksessa vain saman tilin aikuisille profiileille, kuten kanavat itse.
//!
//! Sisäverkon suojaus: käyttäjä ei anna osoitetta. `site` kelpaa vain, jos se on hakemiston sivusto
//! (hakija osaa vain ne), ja `site_id` on sivuston oma tunniste ilman ohjaus- ja XML-merkkejä. Ydin ei
//! puhu ulos lainkaan; vain `media-epg` on ulosmenoverkossa.

use std::{
    collections::{HashMap, HashSet},
    io::Write,
    sync::{Arc, Mutex, RwLock},
    time::Duration,
};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use quick_xml::{
    Reader,
    events::{BytesRef, Event},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use time::{OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339};
use uuid::Uuid;

use crate::{
    auth::session::Viewer,
    config::OmatOpasConfig,
    error::{AppError, AppResult},
    state::AppState,
};

/// Opaskanavia tiliä kohden ja koko palvelussa (jokainen on ulospäin lähtevä haku).
pub const OPPAITA_MAX_TILI: i64 = 50;
pub const OPPAITA_MAX: i64 = 200;
/// Haun tulosten enimmäismäärä.
const HAKU_MAX: usize = 40;
/// Oppaan ikkuna: menneet 6 h säilytetään (katselun aloitus), tulevat 8 vrk.
const MENNYT: time::Duration = time::Duration::hours(6);
const TULEVA: time::Duration = time::Duration::days(8);
/// guide.xml:n enimmäiskoko.
const OPAS_MAX: usize = 64 * 1024 * 1024;
/// Haku media-epg:stä tähän väliin; muutoksen jälkeen uudelleen `cfg.viive` sekunnin päästä (2 ja 6 min).
const HAKUVALI: Duration = Duration::from_secs(30 * 60);

// ------------------------------------------------------------ hakemisto

/// Yksi hakemiston rivi (lainaa hakemiston tekstiä).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rivi<'a> {
    pub site: &'a str,
    pub site_id: &'a str,
    pub xmltv_id: &'a str,
    pub lang: &'a str,
    pub nimi: &'a str,
}

/// iptv-org:n kanavaluettelo muistissa (noin 180 000 riviä, 10 Mt).
///
/// 0.35.1: tiivis muoto. Aiemmin jokainen rivi oli viisi erillistä `String`iä ja oma pienaakkoshakumerkkijono
/// (~1 miljoona varausta, ~60 Mt muistia koko ajan). Nyt kelvolliset rivit ovat yhdessä tekstissä, hakumerkkijonot
/// toisessa, ja kummastakin pidetään vain rivien alkukohdat (~20 Mt).
pub struct Hakemisto {
    /// Kelvolliset rivit `site\tsite_id\txmltv_id\tlang\tnimi\n`.
    teksti: String,
    alut: Vec<u32>,
    /// Pienaakkosin `nimi xmltv_id site\n` samassa järjestyksessä (haku).
    haku: String,
    haku_alut: Vec<u32>,
    sivustot: HashSet<String>,
    pub versio: String,
}

impl Hakemisto {
    pub fn lue(lahde: &str) -> Self {
        let mut teksti = String::with_capacity(lahde.len());
        let mut alut = Vec::new();
        let mut haku = String::with_capacity(lahde.len());
        let mut haku_alut = Vec::new();
        let mut sivustot = HashSet::new();
        let mut versio = String::new();
        for (i, rivi) in lahde.lines().enumerate() {
            if i == 0 && rivi.starts_with('#') {
                versio = rivi.trim_start_matches('#').trim().to_string();
                continue;
            }
            let mut k = rivi.split('\t');
            let (Some(site), Some(site_id), Some(xmltv_id), Some(lang), Some(nimi)) = (k.next(), k.next(), k.next(), k.next(), k.next()) else {
                continue;
            };
            // Kentissä ei saa olla erottimia (tunniste_kelpaa hylkää ohjausmerkit, nimestä ne poistetaan).
            if !sivusto_kelpaa(site) || !tunniste_kelpaa(site_id) || nimi.is_empty() || xmltv_id.contains(['\t', '\n']) || lang.contains(['\t', '\n']) {
                continue;
            }
            let nimi: String = nimi.chars().filter(|c| !c.is_control()).take(120).collect();
            if nimi.is_empty() {
                continue;
            }
            alut.push(teksti.len() as u32);
            for (j, osa) in [site, site_id, xmltv_id, lang, nimi.as_str()].into_iter().enumerate() {
                if j > 0 {
                    teksti.push('\t');
                }
                teksti.push_str(osa);
            }
            teksti.push('\n');
            haku_alut.push(haku.len() as u32);
            haku.push_str(&format!("{nimi} {xmltv_id} {site}").to_lowercase());
            haku.push('\n');
            if !sivustot.contains(site) {
                sivustot.insert(site.to_string());
            }
        }
        teksti.shrink_to_fit();
        haku.shrink_to_fit();
        alut.shrink_to_fit();
        haku_alut.shrink_to_fit();
        Self { teksti, alut, haku, haku_alut, sivustot, versio }
    }

    pub fn len(&self) -> usize {
        self.alut.len()
    }

    fn osa<'a>(teksti: &'a str, alut: &[u32], i: usize) -> &'a str {
        let alku = alut[i] as usize;
        let loppu = alut.get(i + 1).map_or(teksti.len(), |&l| l as usize);
        &teksti[alku..loppu - 1]
    }

    fn rivi(&self, i: usize) -> Rivi<'_> {
        let mut k = Self::osa(&self.teksti, &self.alut, i).splitn(5, '\t');
        let mut seur = || k.next().unwrap_or("");
        Rivi { site: seur(), site_id: seur(), xmltv_id: seur(), lang: seur(), nimi: seur() }
    }

    fn rivit(&self) -> impl Iterator<Item = Rivi<'_>> {
        (0..self.len()).map(|i| self.rivi(i))
    }

    pub fn sivusto(&self, site: &str) -> bool {
        self.sivustot.contains(site)
    }

    pub fn sivustoja(&self) -> usize {
        self.sivustot.len()
    }

    pub fn etsi_tarkka(&self, site: &str, site_id: &str) -> Option<Rivi<'_>> {
        self.rivit().find(|r| r.site == site && r.site_id == site_id)
    }

    /// Haku: jokaisen sanan on esiinnyttävä nimessä, xmltv-tunnisteessa tai sivustossa. Tarkat
    /// nimiosumat ensin, sitten nimen alusta alkavat, sitten muut; samannimiset sivuston mukaan.
    pub fn hae(&self, kysely: &str) -> Vec<Rivi<'_>> {
        let sanat: Vec<String> = kysely.split_whitespace().map(|s| s.to_lowercase()).filter(|s| !s.is_empty()).take(6).collect();
        if sanat.is_empty() {
            return Vec::new();
        }
        let koko = sanat.join(" ");
        let mut osumat: Vec<(u8, Rivi<'_>)> = (0..self.len())
            .filter(|&i| {
                let h = Self::osa(&self.haku, &self.haku_alut, i);
                sanat.iter().all(|s| h.contains(s.as_str()))
            })
            .map(|i| {
                let r = self.rivi(i);
                let nimi = r.nimi.to_lowercase();
                let arvo = if nimi == koko { 0 } else if nimi.starts_with(&koko) { 1 } else { 2 };
                (arvo, r)
            })
            .collect();
        osumat.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.nimi.len().cmp(&b.1.nimi.len())).then_with(|| a.1.site.cmp(b.1.site)));
        osumat.into_iter().map(|(_, r)| r).take(HAKU_MAX).collect()
    }

    /// Ehdotukset kanavalle: listan `tvg-id` = iptv-org:n xmltv-tunniste, muuten sama nimi.
    pub fn ehdota(&self, tvg_id: Option<&str>, nimi: &str) -> Vec<Rivi<'_>> {
        let mut out: Vec<Rivi<'_>> = Vec::new();
        if let Some(t) = tvg_id.filter(|t| !t.is_empty()) {
            out.extend(self.rivit().filter(|r| r.xmltv_id == t));
        }
        if out.is_empty() {
            let n = nimi.trim().to_lowercase();
            if n.len() >= 3 {
                out.extend(self.rivit().filter(|r| r.nimi.to_lowercase() == n));
            }
        }
        out.truncate(HAKU_MAX);
        out
    }
}

pub fn sivusto_kelpaa(s: &str) -> bool {
    (3..=80).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
}

/// Sivuston oma tunniste: ei ohjausmerkkejä eikä XML:n erikoismerkkejä (kirjoitetaan attribuutiksi).
pub fn tunniste_kelpaa(s: &str) -> bool {
    !s.is_empty() && s.chars().count() <= 200 && !s.chars().any(|c| c.is_control() || matches!(c, '<' | '>' | '"' | '\'' | '&' | '\\'))
}

/// Lähdeavain channels.xml:ään ja guide.xml:ään: sama lähde eri tileillä haetaan kerran.
pub fn avain(site: &str, site_id: &str) -> String {
    let mut h = Sha256::new();
    h.update(site.as_bytes());
    h.update(b"\n");
    h.update(site_id.as_bytes());
    let d = h.finalize();
    format!("oma-{}", hex::encode(&d[..8]))
}

fn xml_attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn xml_text(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// channels.xml hakijalle. Rivit avaimen mukaan, jotta sama sisältö tuottaa saman tiedoston.
pub fn channels_xml(rivit: &[(String, String, String, String, String)]) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<channels>\n");
    for (avain, site, site_id, lang, nimi) in rivit {
        s.push_str(&format!(
            "  <channel site=\"{}\" lang=\"{}\" xmltv_id=\"{}\" site_id=\"{}\">{}</channel>\n",
            xml_attr(site),
            xml_attr(lang),
            xml_attr(avain),
            xml_attr(site_id),
            xml_text(nimi)
        ));
    }
    s.push_str("</channels>\n");
    s
}

// ------------------------------------------------------------ tila

pub struct Opas {
    pub cfg: OmatOpasConfig,
    http: reqwest::Client,
    hakemisto: RwLock<Option<Arc<Hakemisto>>>,
    /// Viimeksi kirjoitetun channels.xml:n tiiviste (ei kirjoiteta turhaan).
    kirjoitettu: Mutex<Option<String>>,
    /// Edellisen onnistuneen guide.xml:n ETag/Last-Modified (304 = ei muutosta).
    etag: Mutex<Option<String>>,
    /// Muutoksen jälkeen haku pian.
    heratys: tokio::sync::Notify,
}

impl Opas {
    pub fn new(cfg: &OmatOpasConfig) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(120))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("deplex/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self {
            cfg: cfg.clone(),
            http,
            hakemisto: RwLock::new(None),
            kirjoitettu: Mutex::new(None),
            etag: Mutex::new(None),
            heratys: tokio::sync::Notify::new(),
        })
    }

    pub fn hakemisto(&self) -> Option<Arc<Hakemisto>> {
        self.hakemisto.read().expect("hakemiston lukko").clone()
    }

    async fn lataa_hakemisto(&self) {
        let polku = self.cfg.hakemisto.clone();
        let h = tokio::task::spawn_blocking(move || std::fs::read_to_string(&polku).map(|t| Hakemisto::lue(&t))).await;
        match h {
            Ok(Ok(h)) => {
                tracing::info!(kanavia = h.len(), sivustoja = h.sivustoja(), versio = %h.versio, "omat kanavat: opashakemisto luettu");
                *self.hakemisto.write().expect("hakemiston lukko") = Some(Arc::new(h));
            }
            Ok(Err(e)) => tracing::warn!(virhe = %e, polku = %self.cfg.hakemisto.display(), "omat kanavat: opashakemistoa ei voitu lukea"),
            Err(e) => tracing::warn!(virhe = %e, "omat kanavat: opashakemiston luku"),
        }
    }

    /// Muutos valinnoissa: channels.xml heti ja haku pian.
    pub fn muuttui(&self) {
        self.heratys.notify_one();
    }
}

fn opas(state: &AppState) -> AppResult<&Opas> {
    state.omat_opas.as_ref().ok_or(AppError::NotFound)
}

// ------------------------------------------------------------ channels.xml

async fn valinnat_rivit(state: &AppState) -> Result<Vec<(String, String, String, String, String)>, sqlx::Error> {
    let rows = sqlx::query("select distinct on (avain) avain, site, site_id, lang, nimi from oma_opas order by avain, created_at")
        .fetch_all(&state.db)
        .await?;
    Ok(rows
        .iter()
        .filter_map(|r| {
            Some((
                r.try_get::<String, _>("avain").ok()?,
                r.try_get::<String, _>("site").ok()?,
                r.try_get::<String, _>("site_id").ok()?,
                r.try_get::<String, _>("lang").ok()?,
                r.try_get::<String, _>("nimi").ok()?,
            ))
        })
        .collect())
}

/// beta.36: kiinteät opaskanavat (Muut kanavat) channels.xml-muotoisesta tiedostosta. `xmltv_id` on
/// kanavalistan `tvg-id` (`muut-*`), jolla Jellyfin yhdistää ohjelmat. Sivuston on oltava hakemistossa.
pub fn jasenna_kiinteat(xml: &[u8], hakemisto: Option<&Hakemisto>) -> Result<Vec<(String, String, String, String, String)>, String> {
    // Ei trim_text: quick-xml 0.42 pilkkoo tekstin viitteiden kohdalta, ja trimmaus söisi välilyönnit
    // (`Highlights &amp; analysis` → `Highlights&analysis`). siisti() tiivistää välit lopuksi.
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut out: Vec<(String, String, String, String, String)> = Vec::new();
    let mut nyky: Option<(String, String, String, String)> = None;
    let mut nimi = String::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Err(e) => return Err(format!("XML rivillä {}: {e}", reader.error_position())),
            Ok(Event::Eof) => break,
            Ok(Event::Start(e)) if e.name().as_ref() == "channel" => {
                let mut k: HashMap<String, String> = HashMap::new();
                for a in e.attributes().flatten() {
                    k.insert(a.key.as_ref().to_string(), attr_arvo(&a));
                }
                nyky = Some((
                    k.get("site").cloned().unwrap_or_default().to_lowercase(),
                    k.get("site_id").cloned().unwrap_or_default(),
                    k.get("xmltv_id").cloned().unwrap_or_default(),
                    k.get("lang").cloned().unwrap_or_else(|| "en".into()),
                ));
                nimi.clear();
            }
            Ok(Event::Text(t)) if nyky.is_some() => nimi.push_str(&t.xml10_content()),
            Ok(Event::GeneralRef(r)) if nyky.is_some() => nimi.push_str(&viite(&r)),
            Ok(Event::End(e)) if e.name().as_ref() == "channel" => {
                if let Some((site, site_id, xmltv_id, lang)) = nyky.take() {
                    let n = siisti(&nimi, 120);
                    let kelpaa = sivusto_kelpaa(&site)
                        && tunniste_kelpaa(&site_id)
                        && tunniste_kelpaa(&xmltv_id)
                        && !xmltv_id.starts_with("oma-")
                        && (2..=3).contains(&lang.len())
                        && !n.is_empty()
                        && hakemisto.is_none_or(|h| h.sivusto(&site));
                    if !kelpaa {
                        tracing::warn!(site, xmltv_id, "omat kanavat: kiinteä opaskanava ohitettu (kelvoton tai tuntematon sivusto)");
                    } else if !out.iter().any(|r| r.0 == xmltv_id) {
                        out.push((xmltv_id, site, site_id, lang, n));
                    }
                }
            }
            _ => {}
        }
        buf.clear();
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

async fn kiinteat_rivit(state: &AppState) -> Vec<(String, String, String, String, String)> {
    let Some(polku) = state.omat_opas.as_ref().and_then(|o| o.cfg.kiinteat.clone()) else { return Vec::new() };
    let hakemisto = state.omat_opas.as_ref().and_then(|o| o.hakemisto());
    match tokio::fs::read(&polku).await {
        Ok(xml) => match jasenna_kiinteat(&xml, hakemisto.as_deref()) {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(virhe = %e, polku = %polku.display(), "omat kanavat: kiinteiden opaskanavien tiedosto");
                Vec::new()
            }
        },
        Err(e) => {
            tracing::warn!(virhe = %e, polku = %polku.display(), "omat kanavat: kiinteiden opaskanavien tiedostoa ei voitu lukea");
            Vec::new()
        }
    }
}

/// Kirjoittaa channels.xml:n, jos sisältö muuttui (tmp + rename, jotta kääre ei lue puolikasta).
pub async fn kirjoita_kanavat(state: &AppState) -> bool {
    let Some(o) = state.omat_opas.as_ref() else { return false };
    let mut rivit = match valinnat_rivit(state).await {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "omat kanavat: opasvalintojen luku");
            return false;
        }
    };
    // beta.36: kiinteät kanavat (Muut kanavat) samaan tiedostoon.
    rivit.extend(kiinteat_rivit(state).await);
    let xml = channels_xml(&rivit);
    let tiiviste = hex::encode(Sha256::digest(xml.as_bytes()));
    if o.kirjoitettu.lock().expect("lukko").as_deref() == Some(tiiviste.as_str()) {
        return false;
    }
    let polku = o.cfg.kanavat.clone();
    let xml2 = xml.clone();
    let tulos = tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        if let Some(d) = polku.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = polku.with_extension("xml.tmp");
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(xml2.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, &polku)
    })
    .await;
    match tulos {
        Ok(Ok(())) => {
            tracing::info!(kanavia = rivit.len(), polku = %o.cfg.kanavat.display(), "omat kanavat: channels.xml kirjoitettu");
            *o.kirjoitettu.lock().expect("lukko") = Some(tiiviste.clone());
            aseta_tila(state, "channels_sha256", &tiiviste).await;
            aseta_tila(state, "channels_kanavia", &rivit.len().to_string()).await;
            true
        }
        Ok(Err(e)) => {
            tracing::warn!(virhe = %e, polku = %o.cfg.kanavat.display(), "omat kanavat: channels.xml kirjoitus");
            false
        }
        Err(e) => {
            tracing::warn!(virhe = %e, "omat kanavat: channels.xml kirjoitus");
            false
        }
    }
}

async fn aseta_tila(state: &AppState, avain: &str, arvo: &str) {
    if let Err(e) = sqlx::query("insert into oma_opas_tila (avain, arvo, paivitetty) values ($1, $2, now()) on conflict (avain) do update set arvo = excluded.arvo, paivitetty = now()")
        .bind(avain)
        .bind(arvo)
        .execute(&state.db)
        .await
    {
        tracing::warn!(virhe = %e, avain, "omat kanavat: opastilan kirjoitus");
    }
}

pub async fn tila_arvot(state: &AppState) -> HashMap<String, (String, Option<OffsetDateTime>)> {
    let rows = sqlx::query("select avain, arvo, paivitetty from oma_opas_tila").fetch_all(&state.db).await.unwrap_or_default();
    rows.iter()
        .filter_map(|r| Some((r.try_get::<String, _>("avain").ok()?, (r.try_get::<String, _>("arvo").ok()?, r.try_get("paivitetty").ok()))))
        .collect()
}

// ------------------------------------------------------------ guide.xml

#[derive(Debug, Clone, PartialEq)]
pub struct Ohjelma {
    pub avain: String,
    pub alku: OffsetDateTime,
    pub loppu: OffsetDateTime,
    pub otsikko: String,
    pub kuvaus: Option<String>,
    pub luokka: Option<String>,
}

/// XMLTV-aika: `20261102193000 +0000` (myös ilman siirtymää = UTC, tai `+0200`).
pub fn xmltv_aika(s: &str) -> Option<OffsetDateTime> {
    let s = s.trim();
    let (pvm, siirto) = match s.split_once(' ') {
        Some((a, b)) => (a, Some(b.trim())),
        None => (s, None),
    };
    if pvm.len() < 12 || !pvm.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n = |a: usize, b: usize| pvm.get(a..b).and_then(|x| x.parse::<i32>().ok());
    let (y, mo, d, h, mi) = (n(0, 4)?, n(4, 6)?, n(6, 8)?, n(8, 10)?, n(10, 12)?);
    let se = if pvm.len() >= 14 { n(12, 14)? } else { 0 };
    let offset = match siirto {
        Some(z) if z.len() == 5 && (z.starts_with('+') || z.starts_with('-')) => {
            let hh: i8 = z[1..3].parse().ok()?;
            let mm: i8 = z[3..5].parse().ok()?;
            let sign = if z.starts_with('-') { -1 } else { 1 };
            UtcOffset::from_hms(sign * hh, sign * mm, 0).ok()?
        }
        _ => UtcOffset::UTC,
    };
    let date = time::Date::from_calendar_date(y, time::Month::try_from(u8::try_from(mo).ok()?).ok()?, u8::try_from(d).ok()?).ok()?;
    let t = time::Time::from_hms(u8::try_from(h).ok()?, u8::try_from(mi).ok()?, u8::try_from(se).ok()?).ok()?;
    Some(date.with_time(t).assume_offset(offset))
}

fn siisti(s: &str, max: usize) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

/// quick-xml 0.42 (beta.43.2, T1): entiteetti- ja merkkiviitteet (`&amp;`, `&#x26;`) tulevat omina
/// `GeneralRef`-tapahtumina tekstin välissä. Tuntematon entiteetti jätetään pois (ei `&nimi;`-roskaa otsikkoon).
fn viite(r: &BytesRef<'_>) -> String {
    if r.is_char_ref() {
        return r.resolve_char_ref().ok().flatten().map(String::from).unwrap_or_default();
    }
    quick_xml::escape::resolve_predefined_entity(r.as_ref()).unwrap_or("").to_string()
}

/// Attribuutin arvo entiteetit purettuna (`&amp;` → `&`); jos purku ei onnistu, raaka arvo.
fn attr_arvo(a: &quick_xml::events::attributes::Attribute<'_>) -> String {
    a.normalized_value(quick_xml::XmlVersion::Explicit1_0).map(|c| c.into_owned()).unwrap_or_else(|_| a.value.to_string())
}

/// guide.xml → ohjelmat, joiden lähdeavain on valittu ja jotka osuvat ikkunaan. Muut sivuutetaan.
pub fn jasenna_opas(xml: &[u8], avaimet: &HashSet<String>, nyt: OffsetDateTime) -> Result<Vec<Ohjelma>, String> {
    // Ei trim_text: quick-xml 0.42 pilkkoo tekstin viitteiden kohdalta, ja trimmaus söisi välilyönnit
    // (`Highlights &amp; analysis` → `Highlights&analysis`). siisti() tiivistää välit lopuksi.
    let mut reader = Reader::from_reader(xml);
    let mut out = Vec::new();
    let mut buf = Vec::new();
    let mut nyky: Option<(String, OffsetDateTime, OffsetDateTime)> = None;
    let mut otsikko = String::new();
    let mut kuvaus = String::new();
    let mut luokka = String::new();
    let mut kentta: Option<&'static str> = None;
    let alaraja = nyt - MENNYT;
    let ylaraja = nyt + TULEVA;
    loop {
        match reader.read_event_into(&mut buf) {
            Err(e) => return Err(format!("XML rivillä {}: {e}", reader.error_position())),
            Ok(Event::Eof) => break,
            Ok(Event::Start(e)) => match e.name().as_ref() {
                "programme" => {
                    let mut ch = None;
                    let mut start = None;
                    let mut stop = None;
                    for a in e.attributes().flatten() {
                        let v = attr_arvo(&a);
                        match a.key.as_ref() {
                            "channel" => ch = Some(v),
                            "start" => start = xmltv_aika(&v),
                            "stop" => stop = xmltv_aika(&v),
                            _ => {}
                        }
                    }
                    nyky = match (ch, start, stop) {
                        (Some(c), Some(s), Some(e)) if avaimet.contains(&c) && e > s && e > alaraja && s < ylaraja => Some((c, s, e)),
                        _ => None,
                    };
                    otsikko.clear();
                    kuvaus.clear();
                    luokka.clear();
                }
                "title" if nyky.is_some() && otsikko.is_empty() => kentta = Some("title"),
                "desc" if nyky.is_some() && kuvaus.is_empty() => kentta = Some("desc"),
                "category" if nyky.is_some() && luokka.is_empty() => kentta = Some("category"),
                _ => {}
            },
            Ok(Event::Text(t)) => {
                if let Some(k) = kentta {
                    let teksti = t.xml10_content();
                    match k {
                        "title" => otsikko.push_str(&teksti),
                        "desc" => kuvaus.push_str(&teksti),
                        _ => luokka.push_str(&teksti),
                    }
                }
            }
            Ok(Event::GeneralRef(r)) => {
                if let Some(k) = kentta {
                    let teksti = viite(&r);
                    match k {
                        "title" => otsikko.push_str(&teksti),
                        "desc" => kuvaus.push_str(&teksti),
                        _ => luokka.push_str(&teksti),
                    }
                }
            }
            Ok(Event::End(e)) => match e.name().as_ref() {
                "title" | "desc" | "category" => kentta = None,
                "programme" => {
                    if let Some((avain, alku, loppu)) = nyky.take() {
                        let o = siisti(&otsikko, 300);
                        let k = siisti(&kuvaus, 2000);
                        let l = siisti(&luokka, 60);
                        out.push(Ohjelma {
                            avain,
                            alku,
                            loppu,
                            otsikko: if o.is_empty() { "–".into() } else { o },
                            kuvaus: if k.is_empty() || k == otsikko.trim() { None } else { Some(k) },
                            luokka: if l.is_empty() { None } else { Some(l) },
                        });
                    }
                }
                _ => {}
            },
            _ => {}
        }
        buf.clear();
    }
    out.sort_by(|a, b| a.avain.cmp(&b.avain).then(a.alku.cmp(&b.alku)));
    out.dedup_by(|a, b| a.avain == b.avain && a.alku == b.alku);
    Ok(out)
}

async fn valitut_avaimet(state: &AppState) -> HashSet<String> {
    sqlx::query_scalar::<_, String>("select distinct avain from oma_opas").fetch_all(&state.db).await.unwrap_or_default().into_iter().collect()
}

/// Hakee guide.xml:n media-epg:stä ja korvaa ohjelmat niillä avaimilla, joita opas sisältää.
pub async fn hae_opas(state: &AppState) -> Result<usize, String> {
    let o = opas(state).map_err(|_| "opas ei käytössä".to_string())?;
    let avaimet = valitut_avaimet(state).await;
    if avaimet.is_empty() && o.cfg.kiinteat.is_none() {
        return Ok(0);
    }
    let mut url = o.cfg.url.clone();
    url.set_path("/guide.xml");
    let mut req = o.http.get(url.clone());
    if let Some(e) = o.etag.lock().expect("lukko").clone() {
        req = req.header(reqwest::header::IF_NONE_MATCH, e);
    }
    let resp = req.send().await.map_err(|e| format!("yhteys media-epg: {e}"))?;
    if resp.status() == reqwest::StatusCode::NOT_MODIFIED {
        return Err("ei muuttunut".into());
    }
    if !resp.status().is_success() {
        return Err(format!("media-epg vastasi {}", resp.status().as_u16()));
    }
    let etag = resp.headers().get(reqwest::header::ETAG).and_then(|v| v.to_str().ok()).map(str::to_string);
    if resp.content_length().is_some_and(|l| l as usize > OPAS_MAX) {
        return Err("guide.xml on liian suuri".into());
    }
    let body = resp.bytes().await.map_err(|e| format!("guide.xml luku: {e}"))?;
    if body.len() > OPAS_MAX {
        return Err("guide.xml on liian suuri".into());
    }
    let nyt = OffsetDateTime::now_utc();
    let ohjelmat = tokio::task::spawn_blocking(move || jasenna_opas(&body, &avaimet, nyt)).await.map_err(|e| e.to_string())??;
    let mukana: HashSet<&str> = ohjelmat.iter().map(|o| o.avain.as_str()).collect();
    let mukana: Vec<String> = mukana.into_iter().map(str::to_string).collect();
    let mut tx = state.db.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("delete from oma_ohjelma where avain = any($1)").bind(&mukana).execute(&mut *tx).await.map_err(|e| e.to_string())?;
    for osa in ohjelmat.chunks(500) {
        let (mut a, mut s, mut e, mut t, mut k, mut l) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for o in osa {
            a.push(o.avain.clone());
            s.push(o.alku);
            e.push(o.loppu);
            t.push(o.otsikko.clone());
            k.push(o.kuvaus.clone());
            l.push(o.luokka.clone());
        }
        sqlx::query(
            "insert into oma_ohjelma (avain, alku, loppu, otsikko, kuvaus, luokka) select * from unnest($1::text[], $2::timestamptz[], $3::timestamptz[], $4::text[], $5::text[], $6::text[]) on conflict do nothing",
        )
        .bind(&a)
        .bind(&s)
        .bind(&e)
        .bind(&t)
        .bind(&k)
        .bind(&l)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    }
    tx.commit().await.map_err(|e| e.to_string())?;
    *o.etag.lock().expect("lukko") = etag;
    Ok(ohjelmat.len())
}

/// Siivous: menneet ohjelmat ja avaimet, joita ei enää valita.
async fn siivoa(state: &AppState) {
    let _ = sqlx::query("delete from oma_ohjelma where loppu < now() - interval '6 hours' or avain not in (select avain from oma_opas)")
        .execute(&state.db)
        .await;
}

/// Taustatyö: hakemisto muistiin, channels.xml ajan tasalle, opas media-epg:stä puolen tunnin välein
/// ja muutoksen jälkeen 2 ja 6 minuutin päästä (kääre huomaa tiedoston minuutin sisällä, haku kestää).
pub async fn run(state: AppState) {
    let Some(o) = state.omat_opas.as_ref() else { return };
    o.lataa_hakemisto().await;
    kirjoita_kanavat(&state).await;
    let mut seuraava = tokio::time::Instant::now() + Duration::from_secs(5);
    let mut jonossa: Vec<tokio::time::Instant> = Vec::new();
    loop {
        let heratys = tokio::time::sleep_until(jonossa.first().copied().unwrap_or(seuraava));
        tokio::select! {
            _ = heratys => {}
            _ = o.heratys.notified() => {
                kirjoita_kanavat(&state).await;
                let n = tokio::time::Instant::now();
                jonossa = o.cfg.viive.iter().map(|s| n + Duration::from_secs(*s)).collect();
                continue;
            }
        }
        let n = tokio::time::Instant::now();
        jonossa.retain(|t| *t > n);
        kirjoita_kanavat(&state).await;
        match hae_opas(&state).await {
            Ok(m) => {
                tracing::info!(ohjelmia = m, "omat kanavat: opas haettu");
                aseta_tila(&state, "guide_haettu", &OffsetDateTime::now_utc().format(&Rfc3339).unwrap_or_default()).await;
                aseta_tila(&state, "guide_ohjelmia", &m.to_string()).await;
                aseta_tila(&state, "guide_virhe", "").await;
                // beta.36: Jellyfin lukee saman guide.xml:n (Muut kanavat): päivitys heti, ei vasta 03.45.
                if o.cfg.jellyfin_polku.is_some() && state.jf.status().await.ready {
                    match state.jf.run_task("RefreshGuide").await {
                        Ok(()) => tracing::info!("omat kanavat: Jellyfinin oppaan päivitys käynnistetty"),
                        Err(e) => tracing::warn!(virhe = %e, "omat kanavat: Jellyfinin oppaan päivitys"),
                    }
                }
            }
            Err(e) if e == "ei muuttunut" => {}
            Err(e) => {
                tracing::warn!(virhe = %e, "omat kanavat: oppaan haku");
                aseta_tila(&state, "guide_virhe", &e).await;
            }
        }
        siivoa(&state).await;
        seuraava = tokio::time::Instant::now() + HAKUVALI;
    }
}

// ------------------------------------------------------------ näyttö

fn iso(t: OffsetDateTime) -> String {
    t.format(&Rfc3339).unwrap_or_default()
}

/// Ohjelman tunniste käyttöliittymälle (ei Jellyfinin tunniste; ei tallennusta).
pub fn ohjelma_id(avain: &str, alku: OffsetDateTime) -> String {
    format!("{avain}-{}", alku.unix_timestamp())
}

pub fn ohjelma_json(kanava_id: &str, avain: &str, alku: OffsetDateTime, loppu: OffsetDateTime, otsikko: &str, kuvaus: Option<&str>, luokka: Option<&str>) -> Value {
    let l = luokka.unwrap_or("").to_lowercase();
    json!({
        "id": ohjelma_id(avain, alku),
        "channelId": kanava_id,
        "name": otsikko,
        "episodeTitle": null,
        "start": iso(alku),
        "end": iso(loppu),
        "overview": kuvaus,
        "seasonNumber": null,
        "episodeNumber": null,
        "year": null,
        "officialRating": null,
        "isMovie": l.contains("movie") || l.contains("film") || l.contains("elokuva"),
        "isSports": l.contains("sport") || l.contains("urheilu"),
        "isNews": l.contains("news") || l.contains("uutis"),
        "isKids": l.contains("kids") || l.contains("children") || l.contains("lasten"),
        "isSeries": false,
        "isLive": false,
        "isPremiere": false,
        "timerId": null,
        "seriesTimerId": null,
        "own": true,
    })
}

/// Kanavien ohjelmat ikkunassa: kanavan tunniste → ohjelmat alun mukaan. beta.37: myös muiden tilien
/// jaetut kanavat, joten haku tehdään kanavatunnisteilla, ei tilillä.
pub async fn ohjelmat_kanaville(state: &AppState, kanavat: &[Uuid], alku: OffsetDateTime, loppu: OffsetDateTime) -> HashMap<String, Vec<Value>> {
    let mut out: HashMap<String, Vec<Value>> = HashMap::new();
    if state.omat_opas.is_none() || kanavat.is_empty() {
        return out;
    }
    let rows = match sqlx::query(
        r#"select o.kanava_id, o.avain, p.alku, p.loppu, p.otsikko, p.kuvaus, p.luokka
             from oma_opas o join oma_ohjelma p on p.avain = o.avain
            where o.kanava_id = any($1) and p.loppu > $2 and p.alku < $3
            order by o.kanava_id, p.alku"#,
    )
    .bind(kanavat)
    .bind(alku)
    .bind(loppu)
    .fetch_all(&state.db)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "omat kanavat: ohjelmien luku");
            return out;
        }
    };
    for r in rows {
        let (Ok(k), Ok(a), Ok(s), Ok(e), Ok(t)) = (
            r.try_get::<Uuid, _>("kanava_id"),
            r.try_get::<String, _>("avain"),
            r.try_get::<OffsetDateTime, _>("alku"),
            r.try_get::<OffsetDateTime, _>("loppu"),
            r.try_get::<String, _>("otsikko"),
        ) else {
            continue;
        };
        let id = k.simple().to_string();
        let j = ohjelma_json(
            &id,
            &a,
            s,
            e,
            &t,
            r.try_get::<Option<String>, _>("kuvaus").ok().flatten().as_deref(),
            r.try_get::<Option<String>, _>("luokka").ok().flatten().as_deref(),
        );
        out.entry(id).or_default().push(j);
    }
    out
}

/// Kanavalistaan (`/api/livetv/channels`): nyt ja seuraavat kolme.
pub fn nyt_ja_seuraavat(ohjelmat: &[Value], nyt: OffsetDateTime) -> (Value, Vec<Value>) {
    let aika = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok());
    let nykyinen = ohjelmat.iter().find(|p| aika(p, "start").is_some_and(|s| s <= nyt) && aika(p, "end").is_some_and(|e| e > nyt)).cloned();
    let tulevat = ohjelmat.iter().filter(|p| aika(p, "start").is_some_and(|s| s > nyt)).take(3).cloned().collect();
    (nykyinen.unwrap_or(Value::Null), tulevat)
}

// ------------------------------------------------------------ rajapinta

fn hakemisto_tai_503(state: &AppState) -> AppResult<Arc<Hakemisto>> {
    opas(state)?.hakemisto().ok_or_else(|| AppError::Upstream("opashakemisto ei ole vielä luettu".into()))
}

fn rivi_json(r: Rivi<'_>) -> Value {
    json!({ "site": r.site, "siteId": r.site_id, "xmltvId": r.xmltv_id, "lang": r.lang, "nimi": r.nimi })
}

#[derive(Deserialize)]
pub struct HakuKysely {
    q: Option<String>,
}

/// `GET /api/livetv/omat/opas/haku?q=`: iptv-org:n luettelosta enintään 40 osumaa.
pub async fn haku(State(state): State<AppState>, v: Viewer, Query(q): Query<HakuKysely>) -> AppResult<Json<Value>> {
    crate::omat::vaadi_hallinta(&state, &v).await?;
    let h = hakemisto_tai_503(&state)?;
    let kysely = q.q.unwrap_or_default();
    if kysely.trim().chars().count() < 2 {
        return Err(AppError::BadRequest("hakusana vähintään kaksi merkkiä".into()));
    }
    let osumat: Vec<Value> = h.hae(&kysely).into_iter().map(rivi_json).collect();
    Ok(Json(json!({ "osumat": osumat, "raja": HAKU_MAX, "versio": h.versio })))
}

async fn kanava_tilille(state: &AppState, v: &Viewer, id: Uuid) -> AppResult<(String, Option<String>)> {
    let r = sqlx::query(
        r#"select k.nimi, k.osoite, l.lista from oma_kanava k join oma_lahde l on l.id = k.lahde_id
            where k.id = $1 and k.account_id = $2"#,
    )
    .bind(id)
    .bind(v.auth.account.id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    let nimi: String = r.try_get("nimi")?;
    let osoite: String = r.try_get("osoite")?;
    let lista: Value = r.try_get("lista")?;
    let tvg = lista
        .as_array()
        .and_then(|a| a.iter().find(|m| m.get("u").and_then(Value::as_str) == Some(osoite.as_str())))
        .and_then(|m| m.get("t").and_then(Value::as_str))
        .map(str::to_string);
    Ok((nimi, tvg))
}

async fn valinta_json(state: &AppState, id: Uuid) -> AppResult<Value> {
    let r = sqlx::query(
        r#"select o.site, o.site_id, o.lang, o.nimi, o.avain, o.created_at,
                  (select count(*) from oma_ohjelma p where p.avain = o.avain and p.loppu > now()) as ohjelmia,
                  (select max(p.loppu) from oma_ohjelma p where p.avain = o.avain) as viimeisin
             from oma_opas o where o.kanava_id = $1"#,
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    Ok(match r {
        None => Value::Null,
        Some(r) => json!({
            "site": r.try_get::<String, _>("site").ok(),
            "siteId": r.try_get::<String, _>("site_id").ok(),
            "lang": r.try_get::<String, _>("lang").ok(),
            "nimi": r.try_get::<String, _>("nimi").ok(),
            "ohjelmia": r.try_get::<i64, _>("ohjelmia").unwrap_or(0),
            "viimeisin": r.try_get::<Option<OffsetDateTime>, _>("viimeisin").ok().flatten().map(iso),
            "valittu": r.try_get::<OffsetDateTime, _>("created_at").ok().map(iso),
        }),
    })
}

/// `GET /api/livetv/omat/kanavat/{id}/opas`: nykyinen valinta ja ehdotukset (tvg-id tai sama nimi).
pub async fn kanavan_opas(State(state): State<AppState>, v: Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    crate::omat::vaadi_hallinta(&state, &v).await?;
    let h = hakemisto_tai_503(&state)?;
    let (nimi, tvg) = kanava_tilille(&state, &v, id).await?;
    let ehdotukset: Vec<Value> = h.ehdota(tvg.as_deref(), &nimi).into_iter().map(rivi_json).collect();
    Ok(Json(json!({ "opas": valinta_json(&state, id).await?, "ehdotukset": ehdotukset, "tvgId": tvg })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct OpasValinta {
    site: String,
    site_id: String,
    /// Vain käsin syötetylle lähteelle, jota hakemisto ei tunne (oletus en).
    lang: Option<String>,
}

/// `PUT /api/livetv/omat/kanavat/{id}/opas`: valitse lähde. Sivuston on oltava hakemistossa.
pub async fn aseta(State(state): State<AppState>, v: Viewer, Path(id): Path<Uuid>, Json(b): Json<OpasValinta>) -> AppResult<Json<Value>> {
    crate::omat::vaadi_hallinta(&state, &v).await?;
    let o = opas(&state)?;
    let h = hakemisto_tai_503(&state)?;
    let site = b.site.trim().to_lowercase();
    let site_id = b.site_id.trim().to_string();
    if !sivusto_kelpaa(&site) || !h.sivusto(&site) {
        return Err(AppError::BadRequest("sivusto ei ole oppaan lähteiden luettelossa".into()));
    }
    if !tunniste_kelpaa(&site_id) {
        return Err(AppError::BadRequest("kanavan tunniste on virheellinen".into()));
    }
    let (kanavan_nimi, _) = kanava_tilille(&state, &v, id).await?;
    let (lang, nimi) = match h.etsi_tarkka(&site, &site_id) {
        Some(r) => (r.lang.to_string(), r.nimi.to_string()),
        None => {
            let l = b.lang.unwrap_or_else(|| "en".into()).trim().to_lowercase();
            if !(2..=3).contains(&l.len()) || !l.bytes().all(|c| c.is_ascii_lowercase()) {
                return Err(AppError::BadRequest("kielikoodi on virheellinen".into()));
            }
            (l, kanavan_nimi)
        }
    };
    let r = sqlx::query(
        r#"select (select count(*) from oma_opas where account_id = $1 and kanava_id <> $2) as tilin,
                  (select count(*) from oma_opas where kanava_id <> $2) as kaikki"#,
    )
    .bind(v.auth.account.id)
    .bind(id)
    .fetch_one(&state.db)
    .await?;
    if r.try_get::<i64, _>("tilin").unwrap_or(0) >= OPPAITA_MAX_TILI {
        return Err(AppError::Conflict("opaskanavien enimmäismäärä tilillä"));
    }
    if r.try_get::<i64, _>("kaikki").unwrap_or(0) >= OPPAITA_MAX {
        return Err(AppError::Conflict("opaskanavien enimmäismäärä palvelussa"));
    }
    let av = avain(&site, &site_id);
    sqlx::query(
        r#"insert into oma_opas (kanava_id, account_id, site, site_id, lang, avain, nimi) values ($1, $2, $3, $4, $5, $6, $7)
           on conflict (kanava_id) do update set site = excluded.site, site_id = excluded.site_id, lang = excluded.lang,
             avain = excluded.avain, nimi = excluded.nimi, created_at = now()"#,
    )
    .bind(id)
    .bind(v.auth.account.id)
    .bind(&site)
    .bind(&site_id)
    .bind(&lang)
    .bind(&av)
    .bind(&nimi)
    .execute(&state.db)
    .await?;
    crate::db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "oma_opas_valinta", json!({ "site": site })).await;
    tracing::info!(tapahtuma = "oma_opas_valinta", site, "omat kanavat: opaslähde valittu");
    o.muuttui();
    Ok(Json(json!({ "opas": valinta_json(&state, id).await? })))
}

/// `DELETE /api/livetv/omat/kanavat/{id}/opas`.
pub async fn poista(State(state): State<AppState>, v: Viewer, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    crate::omat::vaadi_hallinta(&state, &v).await?;
    let o = opas(&state)?;
    let r = sqlx::query("delete from oma_opas where kanava_id = $1 and account_id = $2").bind(id).bind(v.auth.account.id).execute(&state.db).await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    o.muuttui();
    Ok(StatusCode::NO_CONTENT)
}

/// Tilin opasvalinnat yhteenvetoon (`/api/livetv/omat`): kanavan tunniste → valinta.
pub async fn valinnat_tilille(state: &AppState, tili: Uuid) -> HashMap<String, Value> {
    let mut out = HashMap::new();
    if state.omat_opas.is_none() {
        return out;
    }
    let rows = sqlx::query(
        r#"select o.kanava_id, o.site, o.site_id, o.nimi,
                  (select count(*) from oma_ohjelma p where p.avain = o.avain and p.loppu > now()) as ohjelmia,
                  (select max(p.loppu) from oma_ohjelma p where p.avain = o.avain) as viimeisin
             from oma_opas o where o.account_id = $1"#,
    )
    .bind(tili)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    for r in rows {
        if let Ok(k) = r.try_get::<Uuid, _>("kanava_id") {
            out.insert(
                k.simple().to_string(),
                json!({
                    "site": r.try_get::<String, _>("site").ok(),
                    "siteId": r.try_get::<String, _>("site_id").ok(),
                    "nimi": r.try_get::<String, _>("nimi").ok(),
                    "ohjelmia": r.try_get::<i64, _>("ohjelmia").unwrap_or(0),
                    "viimeisin": r.try_get::<Option<OffsetDateTime>, _>("viimeisin").ok().flatten().map(iso),
                }),
            );
        }
    }
    out
}

/// Ylläpidolle (`/api/admin/kanavalahteet`): haun tila ja kaikki opasvalinnat.
pub async fn admin_json(state: &AppState) -> Value {
    let Some(o) = state.omat_opas.as_ref() else { return json!({ "enabled": false }) };
    let tila = tila_arvot(state).await;
    let arvo = |k: &str| tila.get(k).map(|(a, _)| a.clone()).filter(|a| !a.is_empty());
    let rows = sqlx::query(
        r#"select o.site, o.site_id, o.nimi, o.lang, o.created_at, k.nimi as kanava, k.numero, a.display_name as tili,
                  (select count(*) from oma_ohjelma p where p.avain = o.avain and p.loppu > now()) as ohjelmia,
                  (select max(p.loppu) from oma_ohjelma p where p.avain = o.avain) as viimeisin
             from oma_opas o join oma_kanava k on k.id = o.kanava_id join account a on a.id = o.account_id
            order by a.display_name, k.numero"#,
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let valinnat: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "tili": r.try_get::<String, _>("tili").ok(),
                "kanava": r.try_get::<String, _>("kanava").ok(),
                "numero": r.try_get::<i32, _>("numero").ok(),
                "site": r.try_get::<String, _>("site").ok(),
                "siteId": r.try_get::<String, _>("site_id").ok(),
                "nimi": r.try_get::<String, _>("nimi").ok(),
                "lang": r.try_get::<String, _>("lang").ok(),
                "ohjelmia": r.try_get::<i64, _>("ohjelmia").unwrap_or(0),
                "viimeisin": r.try_get::<Option<OffsetDateTime>, _>("viimeisin").ok().flatten().map(iso),
                "valittu": r.try_get::<OffsetDateTime, _>("created_at").ok().map(iso),
            })
        })
        .collect();
    let haettu = arvo("guide_haettu");
    let ika_h = haettu.as_deref().and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok()).map(|t| (OffsetDateTime::now_utc() - t).whole_hours());
    json!({
        "enabled": true,
        "url": o.cfg.url.as_str(),
        "hakemisto": o.hakemisto().map(|h| json!({ "kanavia": h.len(), "sivustoja": h.sivustoja(), "versio": h.versio })),
        "channelsKanavia": arvo("channels_kanavia").and_then(|s| s.parse::<i64>().ok()).unwrap_or(0),
        "kiinteita": kiinteat_rivit(state).await.len(),
        "jellyfin": o.cfg.jellyfin_polku,
        "haettu": haettu,
        "ikaTunteina": ika_h,
        "ohjelmia": arvo("guide_ohjelmia").and_then(|s| s.parse::<i64>().ok()),
        "virhe": arvo("guide_virhe"),
        "rajat": { "tili": OPPAITA_MAX_TILI, "kaikki": OPPAITA_MAX },
        "valinnat": valinnat,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avaimet_ja_merkit() {
        let a = avain("nhl.com", "network");
        assert!(a.starts_with("oma-") && a.len() == 20, "{a}");
        assert_eq!(a, avain("nhl.com", "network"));
        assert_ne!(a, avain("nhl.com", "network2"));
        assert!(sivusto_kelpaa("nhl.com") && sivusto_kelpaa("epg.iptvx.one"));
        assert!(!sivusto_kelpaa("NHL.com") && !sivusto_kelpaa("a") && !sivusto_kelpaa("x/y"));
        assert!(tunniste_kelpaa("RO1#HBO.ro") && tunniste_kelpaa("nhl-network-usa/14156") && tunniste_kelpaa("1#45#العتبة"));
        assert!(!tunniste_kelpaa("") && !tunniste_kelpaa("a<b") && !tunniste_kelpaa("a\nb") && !tunniste_kelpaa("x\"y"));
        assert!(!tunniste_kelpaa(&"x".repeat(201)));
    }

    #[test]
    fn channels_xml_koodaus() {
        let x = channels_xml(&[("oma-0123456789abcdef".into(), "epgshare01.online".into(), "RO1#HBO & <x>".into(), "ro".into(), "HBO <Max> & Co".into())]);
        assert!(x.contains("site_id=\"RO1#HBO &amp; &lt;x&gt;\""), "{x}");
        assert!(x.contains(">HBO &lt;Max&gt; &amp; Co</channel>"), "{x}");
        assert!(x.contains("xmltv_id=\"oma-0123456789abcdef\""));
        assert!(x.starts_with("<?xml") && x.ends_with("</channels>\n"));
    }

    #[test]
    fn xmltv_ajat() {
        let t = xmltv_aika("20261102193000 +0000").unwrap();
        assert_eq!(t.unix_timestamp(), 1793647800);
        // New Yorkin aika: sama hetki kuin 19.30 UTC.
        assert_eq!(xmltv_aika("20261102143000 -0500").unwrap().unix_timestamp(), 1793647800);
        assert_eq!(xmltv_aika("20261102213000 +0200").unwrap().unix_timestamp(), 1793647800);
        assert_eq!(xmltv_aika("20261102193000").unwrap().unix_timestamp(), 1793647800);
        assert_eq!(xmltv_aika("202611021930").unwrap().unix_timestamp(), 1793647800);
        assert!(xmltv_aika("2026-11-02").is_none() && xmltv_aika("20261399000000").is_none());
    }

    #[test]
    fn oppaan_jasennys() {
        let nyt = OffsetDateTime::from_unix_timestamp(1793647800).unwrap();
        let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<tv generator-info-name="epg">
  <channel id="oma-aaaaaaaaaaaaaaaa"><display-name>NHL Network</display-name></channel>
  <programme start="20261102190000 +0000" stop="20261102200000 +0000" channel="oma-aaaaaaaaaaaaaaaa">
    <title lang="en">NHL  Tonight</title><desc lang="en">Highlights &amp; analysis &#x2013; late &unknown; show</desc><category lang="en">Sports</category>
  </programme>
  <programme start="20261102200000 +0000" stop="20261102230000 +0000" channel="oma-aaaaaaaaaaaaaaaa">
    <title>Bruins at Leafs</title><desc>Bruins at Leafs</desc><category>Sports</category>
  </programme>
  <programme start="20261101000000 +0000" stop="20261101010000 +0000" channel="oma-aaaaaaaaaaaaaaaa"><title>Vanha</title></programme>
  <programme start="20261102190000 +0000" stop="20261102200000 +0000" channel="oma-bbbbbbbbbbbbbbbb"><title>Muu</title></programme>
  <programme start="20261102230000 +0000" stop="20261102220000 +0000" channel="oma-aaaaaaaaaaaaaaaa"><title>Loppu ennen alkua</title></programme>
</tv>"#;
        let avaimet: HashSet<String> = ["oma-aaaaaaaaaaaaaaaa".to_string()].into_iter().collect();
        let o = jasenna_opas(xml, &avaimet, nyt).unwrap();
        assert_eq!(o.len(), 2, "{o:?}");
        assert_eq!(o[0].otsikko, "NHL Tonight");
        // quick-xml 0.42: entiteetti- ja merkkiviitteet omina tapahtumina; tuntematon entiteetti jää pois.
        assert_eq!(o[0].kuvaus.as_deref(), Some("Highlights & analysis – late show"));
        assert_eq!(o[0].luokka.as_deref(), Some("Sports"));
        // Kuvaus = otsikko → ei kuvausta.
        assert_eq!(o[1].kuvaus, None);
        assert!(jasenna_opas(b"<tv><programme", &avaimet, nyt).is_err());
        let (nyky, tulevat) = nyt_ja_seuraavat(
            &o.iter().map(|p| ohjelma_json("k", &p.avain, p.alku, p.loppu, &p.otsikko, p.kuvaus.as_deref(), p.luokka.as_deref())).collect::<Vec<_>>(),
            nyt,
        );
        assert_eq!(nyky["name"], "NHL Tonight");
        assert_eq!(nyky["isSports"], true);
        assert_eq!(tulevat.len(), 1);
    }

    #[test]
    fn kiinteat_kanavat() {
        let h = Hakemisto::lue("# x\nruv.is\truv\tRUV.is@SD\tis\tRÚV\nallente.fi\t50025\t\tfi\tBBC News\n");
        let xml = r#"<?xml version="1.0"?><channels>
  <channel site="ruv.is" lang="is" xmltv_id="muut-ruv" site_id="ruv">RÚV</channel>
  <channel site="allente.fi" lang="fi" xmltv_id="muut-bbc-news" site_id="5002&#x35;">BBC &amp; News</channel>
  <channel site="tuntematon.example" lang="en" xmltv_id="muut-x" site_id="1">X</channel>
  <channel site="ruv.is" lang="is" xmltv_id="oma-0123456789abcdef" site_id="ruv2">Varattu etuliite</channel>
  <channel site="ruv.is" lang="is" xmltv_id="muut-ruv" site_id="ruv">Kaksoiskappale</channel>
</channels>"#
        .as_bytes();
        let r = jasenna_kiinteat(xml, Some(&h)).unwrap();
        assert_eq!(r.len(), 2, "{r:?}");
        assert_eq!(r[0].0, "muut-bbc-news");
        assert_eq!(r[0].4, "BBC & News");
        // Attribuutin merkkiviite puretaan (raakana "5002&#x35;" hylättäisiin &-merkin takia).
        assert_eq!(r[0].2, "50025");
        assert_eq!(r[1], ("muut-ruv".into(), "ruv.is".into(), "ruv".into(), "is".into(), "RÚV".into()));
        // Ilman hakemistoa (ei vielä luettu) sivustoa ei tarkisteta.
        assert_eq!(jasenna_kiinteat(xml, None).unwrap().len(), 3);
        assert!(jasenna_kiinteat(b"<channels><channel", Some(&h)).is_err());
        let x = channels_xml(&r);
        assert!(x.contains("xmltv_id=\"muut-ruv\"") && x.contains("site_id=\"50025\""));
    }

    #[test]
    fn hakemiston_haku() {
        let h = Hakemisto::lue(
            "# iptv-org/epg abc 2026-10-28 rivejä=4\nnhl.com\tnetwork\tNHLNetwork.us@SD\ten\tNHL Network\ntvguide.com\t9233009455\tNHLNetwork.us@SD\ten\tNHL Network\n\
             pluto.tv\t5ddbf866\t\ten\tPluto TV Adventure\nBAD.site\tx\t\ten\tHuono\nepgshare01.online\tRO1#HBO.ro\t\tro\tHBO\n",
        );
        assert_eq!(h.len(), 4);
        assert!(h.sivusto("nhl.com") && !h.sivusto("bad.site"));
        assert_eq!(h.versio, "iptv-org/epg abc 2026-10-28 rivejä=4");
        let o = h.hae("nhl network");
        assert_eq!(o.len(), 2);
        assert_eq!(o[0].site, "nhl.com");
        assert_eq!(h.hae("NHLNetwork.us").len(), 2);
        assert_eq!(h.hae("hbo")[0].site_id, "RO1#HBO.ro");
        assert!(h.hae("").is_empty() && h.hae("xyzzy").is_empty());
        assert_eq!(h.ehdota(Some("NHLNetwork.us@SD"), "muu").len(), 2);
        assert_eq!(h.ehdota(None, "pluto tv adventure")[0].site_id, "5ddbf866");
        assert!(h.ehdota(Some("Ei.ole"), "ei").is_empty());
        assert_eq!(h.etsi_tarkka("nhl.com", "network").unwrap().lang, "en");
    }
}
