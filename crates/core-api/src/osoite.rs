//! Puhelimen julkinen osoite osoitepalvelulta (beta.26, 1.11.2026).
//!
//! Päätös 1.11.2026 (arvio K5, päätös A): samassa verkossa oleva puhelin, tabletti tai tietokone
//! voi castata samassa verkossa olevaan Media TV -sovellukseen, myös kun laitteessa on mesh päällä.
//!
//! Mesh-laitteen pyynnöt näkyvät palvelimelle Dockerin yhdyskäytävänä (`172.29.8.1`, löydös L75), joten
//! osoitteesta ei näe, missä laite on. Selain kysyy siksi osoitteensa osoitepalvelulta
//! (`deploy/osoite/osoite.py`) suoraan internetin yli ja antaa saamansa allekirjoitetun tunnisteen
//! ytimelle otsakkeessa `X-Media-Osoite`. Ydin tarkistaa allekirjoituksen samalla avaimella
//! (`DEPLEX_OSOITE_AVAIN_FILE`) ja hyväksyy enintään 5 minuuttia vanhan tunnisteen.
//!
//! Ydin kysyy samalta palvelulta 5 minuutin välein **kodin julkisen osoitteen** (palvelimen lähtevä
//! osoite): mesh-puhelin, jonka julkinen osoite on kodin osoite, on kotona.
//!
//! Tunniste: `v1~<osoite>~<unix-aika>~<hex HMAC-SHA256(avain, "osoite-v1|<osoite>|<aika>")>`.
//! Väärä, vanha tai muotoiltu tunniste ei laajenna mitään: silloin käytetään suoraa osoitetta.

use std::{
    net::IpAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::http::HeaderMap;
use hmac::{Hmac, Mac};
use serde::Deserialize;
use sha2::Sha256;
use time::OffsetDateTime;

use crate::state::AppState;

pub const HEADER: &str = "x-media-osoite";
/// Tunnisteen ikäraja (päätös 1.11.: 5 min) ja sallittu kellon ero tulevaisuuteen.
const MAX_AGE_S: i64 = 300;
const MAX_FUTURE_S: i64 = 60;
/// Kodin osoite haetaan näin usein, ja se on voimassa näin kauan viimeisestä onnistuneesta hausta.
const HOME_EVERY: Duration = Duration::from_secs(5 * 60);
const HOME_VALID: Duration = Duration::from_secs(20 * 60);

type HmacSha256 = Hmac<Sha256>;

pub struct Osoitepalvelu {
    url: Option<String>,
    key: Option<Vec<u8>>,
    home: Mutex<Option<(IpAddr, Instant)>>,
}

#[derive(Deserialize)]
struct Answer {
    tunniste: String,
}

fn mac(key: &[u8], ip: &str, at: i64) -> HmacSha256 {
    let mut m = <HmacSha256 as Mac>::new_from_slice(key).expect("HMAC hyväksyy minkä tahansa avaimen");
    m.update(format!("osoite-v1|{ip}|{at}").as_bytes());
    m
}

/// Tunniste (yksikkötestit; tuotannossa tunnisteen tekee osoitepalvelu).
#[cfg(test)]
pub fn sign(key: &[u8], ip: &str, at: i64) -> String {
    let tag = mac(key, ip, at).finalize().into_bytes();
    format!("v1~{ip}~{at}~{}", tag.iter().map(|b| format!("{b:02x}")).collect::<String>())
}

/// Tarkistaa tunnisteen ja palauttaa siinä olevan osoitteen.
pub fn verify(key: &[u8], token: &str, now: i64) -> Option<IpAddr> {
    if token.len() > 200 {
        return None;
    }
    let mut parts = token.split('~');
    let (v, ip_s, at_s, tag_s) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    if v != "v1" || parts.next().is_some() || tag_s.len() != 64 {
        return None;
    }
    let ip: IpAddr = ip_s.parse().ok()?;
    let at: i64 = at_s.parse().ok()?;
    if now - at > MAX_AGE_S || at - now > MAX_FUTURE_S {
        return None;
    }
    let tag: Vec<u8> = (0..64).step_by(2).map(|i| u8::from_str_radix(&tag_s[i..i + 2], 16).ok()).collect::<Option<_>>()?;
    mac(key, ip_s, at).verify_slice(&tag).ok()?;
    Some(canonical(ip))
}

fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
        v4 => v4,
    }
}

fn hex_key(raw: &str) -> Option<Vec<u8>> {
    let s = raw.trim();
    if s.len() < 64 || s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

impl Osoitepalvelu {
    /// `url` ja heksamuotoinen avain (vähintään 32 tavua). Kumpi tahansa puuttuu = pois käytöstä.
    pub fn new(url: Option<String>, key_hex: Option<&str>) -> anyhow::Result<Self> {
        let key = match key_hex {
            Some(k) => Some(hex_key(k).ok_or_else(|| anyhow::anyhow!("DEPLEX_OSOITE_AVAIN: vähintään 64 heksamerkkiä"))?),
            None => None,
        };
        let url = url.filter(|_| key.is_some());
        Ok(Self { url, key, home: Mutex::new(None) })
    }

    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    /// Selaimen tunnisteen osoite (`X-Media-Osoite`), jos tunniste on kelvollinen.
    pub fn from_headers(&self, headers: &HeaderMap) -> Option<IpAddr> {
        let key = self.key.as_deref()?;
        let token = headers.get(HEADER)?.to_str().ok()?;
        verify(key, token.trim(), OffsetDateTime::now_utc().unix_timestamp())
    }

    /// Kodin julkinen osoite (palvelimen lähtevä osoite), jos haettu viimeisen 20 minuutin aikana.
    pub fn home(&self) -> Option<IpAddr> {
        let g = self.home.lock().unwrap_or_else(|e| e.into_inner());
        g.filter(|(_, at)| at.elapsed() < HOME_VALID).map(|(ip, _)| ip)
    }

    fn set_home(&self, ip: IpAddr) -> bool {
        let mut g = self.home.lock().unwrap_or_else(|e| e.into_inner());
        let changed = g.map(|(old, _)| old) != Some(ip);
        *g = Some((ip, Instant::now()));
        changed
    }
}

/// Taustatehtävä: kodin julkinen osoite osoitepalvelulta 5 minuutin välein.
pub async fn run(state: AppState) {
    let Some(url) = state.osoite.url().map(str::to_string) else { return };
    let mut failing = false;
    loop {
        match fetch_home(&state, &url).await {
            Ok(ip) => {
                if state.osoite.set_home(ip) || failing {
                    tracing::info!(osoite = %ip, "osoitepalvelu: kodin julkinen osoite");
                }
                failing = false;
            }
            Err(e) => {
                if !failing {
                    tracing::warn!(virhe = %e, "osoitepalvelu ei vastannut: mesh-laitteiden cast kotona ei toimi ennen seuraavaa onnistunutta hakua");
                }
                failing = true;
            }
        }
        tokio::time::sleep(HOME_EVERY).await;
    }
}

async fn fetch_home(state: &AppState, url: &str) -> anyhow::Result<IpAddr> {
    let res = state.ext_http.get(url).timeout(Duration::from_secs(10)).send().await?.error_for_status()?;
    let a: Answer = res.json().await?;
    let key = state.osoite.key.as_deref().ok_or_else(|| anyhow::anyhow!("avain puuttuu"))?;
    verify(key, &a.tunniste, OffsetDateTime::now_utc().unix_timestamp()).ok_or_else(|| anyhow::anyhow!("tunniste ei kelpaa (eri avain?)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &[u8] = &[7u8; 32];

    #[test]
    fn tunniste_kelpaa_ja_vanhenee() {
        let t = sign(KEY, "198.51.100.20", 1_000_000);
        assert_eq!(verify(KEY, &t, 1_000_000), Some("198.51.100.20".parse().unwrap()));
        assert_eq!(verify(KEY, &t, 1_000_300), Some("198.51.100.20".parse().unwrap()), "5 min käy");
        assert_eq!(verify(KEY, &t, 1_000_301), None, "yli 5 min vanha");
        assert_eq!(verify(KEY, &t, 999_940), Some("198.51.100.20".parse().unwrap()), "kello 60 s edellä");
        assert_eq!(verify(KEY, &t, 999_939), None, "liian kaukana tulevaisuudessa");
    }

    #[test]
    fn vaarennos_ja_muoto_hylataan() {
        let t = sign(KEY, "198.51.100.20", 1_000_000);
        assert_eq!(verify(&[8u8; 32], &t, 1_000_000), None, "eri avain");
        let toinen = t.replace("198.51.100.20", "198.51.100.21");
        assert_eq!(verify(KEY, &toinen, 1_000_000), None, "osoite vaihdettu");
        let aika = t.replace("~1000000~", "~1000001~");
        assert_eq!(verify(KEY, &aika, 1_000_000), None, "aika vaihdettu");
        for bad in ["", "v1", "v2~1.2.3.4~1~00", "v1~ei-osoite~1000000~", "v1~1.2.3.4~x~00"] {
            assert_eq!(verify(KEY, bad, 1_000_000), None, "{bad}");
        }
        assert_eq!(verify(KEY, &format!("{t}~lisa"), 1_000_000), None);
    }

    #[test]
    fn ipv4_upotettu_ipv6() {
        let t = sign(KEY, "::ffff:198.51.100.20", 5);
        assert_eq!(verify(KEY, &t, 5), Some("198.51.100.20".parse().unwrap()));
    }

    #[test]
    fn avain_ja_kaytto() {
        assert!(Osoitepalvelu::new(Some("https://x".into()), Some("abc")).is_err());
        let p = Osoitepalvelu::new(Some("https://x".into()), None).unwrap();
        assert!(p.url().is_none(), "ilman avainta pois käytöstä");
        let k = "07".repeat(32);
        let p = Osoitepalvelu::new(Some("https://x".into()), Some(&k)).unwrap();
        assert_eq!(p.url(), Some("https://x"));
        let mut h = HeaderMap::new();
        let now = OffsetDateTime::now_utc().unix_timestamp();
        h.insert(HEADER, sign(KEY, "198.51.100.20", now).parse().unwrap());
        assert_eq!(p.from_headers(&h), Some("198.51.100.20".parse().unwrap()));
        assert!(p.home().is_none());
        p.set_home("203.0.113.10".parse().unwrap());
        assert_eq!(p.home(), Some("203.0.113.10".parse().unwrap()));
    }
}
