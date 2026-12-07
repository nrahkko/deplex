//! beta.43.2 (T4): `X-Real-Ip`-otsakkeeseen luotetaan vain, kun yhteys tulee Traefikiltä.
//!
//! Ydin on `traefik`-verkossa yhdessä parinkymmenen muun kontin kanssa (Nextcloud, Immich, Paperless…).
//! Mikä tahansa niistä voisi kutsua ydintä suoraan porttiin 8080 ja asettaa otsakkeen `X-Real-Ip: 10.20.0.5`,
//! jolloin ydin pitäisi pyyntöä kotiverkon laitteen pyyntönä (laatuvalinta, Pelit-linkit, castin "sama verkko",
//! pariliitosraja). Traefikin osoite ei ole kiinteä, joten nimi `DEPLEX_PROXY_HOST` (tuotannossa `traefik`)
//! selvitetään Dockerin nimipalvelusta minuutin välein, ja vertaisosoitetta verrataan siihen.
//!
//! Luotetulta vertaiselta otsake menee läpi sellaisenaan. Muilta `X-Real-Ip` ja `X-Forwarded-For` poistetaan ja
//! `X-Real-Ip`:ksi kirjoitetaan yhteyden oma osoite (konttiverkon osoite, joka ei kuulu kotiverkkoon).
//! Jos nimeä ei saada selvitettyä (nimipalvelu alhaalla), keneenkään ei luoteta ja asiasta varoitetaan kerran
//! minuutissa: kotiverkon ominaisuudet ovat silloin pois, mutta kukaan ei pääse esiintymään kotiverkon laitteena.

use std::{
    collections::HashSet,
    net::{IpAddr, SocketAddr},
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::{
    extract::{ConnectInfo, Request, State},
    http::HeaderValue,
    middleware::Next,
    response::Response,
};

use crate::state::AppState;

const TTL: Duration = Duration::from_secs(60);

/// Luotetun välityspalvelimen osoitteet nimipalvelusta, välimuistissa minuutin.
pub struct ProxyTrust {
    host: Option<String>,
    cache: Mutex<Option<(HashSet<IpAddr>, Instant)>>,
    warned: Mutex<Option<Instant>>,
}

impl ProxyTrust {
    pub fn new(host: Option<String>) -> Self {
        Self { host, cache: Mutex::new(None), warned: Mutex::new(None) }
    }

    /// Luotetaanko tähän vertaiseen. Ilman `DEPLEX_PROXY_HOST`-asetusta: ei kehenkään (ydin näkyy suoraan
    /// verkkoon, joten asiakas voisi itse kirjoittaa `X-Real-Ip`-otsakkeen).
    pub async fn trusts(&self, peer: IpAddr) -> bool {
        let Some(host) = self.host.as_deref() else {
            return false;
        };
        if let Some(set) = self.cached() {
            return set.contains(&peer);
        }
        // Deplex 0.21.1: `gateway` = välityspalvelin ajaa samalla koneella (Caddy, nginx …) ja Deplex kuuntelee vain
        // 127.0.0.1:ssä. Koneen omat yhteydet julkaistuun porttiin tulevat konttiin verkon yhdyskäytävän osoitteesta,
        // joka luetaan reititystaulusta (osoite vaihtuu, jos verkko luodaan uudelleen).
        if host == GATEWAY {
            let gw = std::fs::read_to_string("/proc/net/route").ok().as_deref().and_then(default_gateway);
            let Some(gw) = gw else {
                self.warn(host, "oletusreittiä ei löytynyt (/proc/net/route)");
                return false;
            };
            let set: HashSet<IpAddr> = [IpAddr::V4(gw)].into();
            *self.cache.lock().expect("välityspalvelimen lukko") = Some((set, Instant::now()));
            return IpAddr::V4(gw) == peer;
        }
        match tokio::net::lookup_host((host, 0)).await {
            Ok(addrs) => {
                let set: HashSet<IpAddr> = addrs.map(|a| a.ip()).collect();
                if set.is_empty() {
                    self.warn(host, "nimellä ei ole osoitteita");
                    return false;
                }
                let ok = set.contains(&peer);
                *self.cache.lock().expect("välityspalvelimen lukko") = Some((set, Instant::now()));
                ok
            }
            Err(e) => {
                self.warn(host, &e.to_string());
                false
            }
        }
    }

    fn cached(&self) -> Option<HashSet<IpAddr>> {
        let g = self.cache.lock().expect("välityspalvelimen lukko");
        g.as_ref().filter(|(_, at)| at.elapsed() < TTL).map(|(s, _)| s.clone())
    }

    fn warn(&self, host: &str, virhe: &str) {
        let mut w = self.warned.lock().expect("välityspalvelimen lukko");
        if w.is_none_or(|at| at.elapsed() >= TTL) {
            tracing::warn!(nimi = host, virhe, "välityspalvelimen osoitetta ei saatu: X-Real-Ip-otsakkeeseen ei luoteta");
            *w = Some(Instant::now());
        }
    }
}

/// `DEPLEX_PROXY_HOST=gateway`: luotetaan konttiverkon yhdyskäytävään (välityspalvelin samalla koneella).
pub const GATEWAY: &str = "gateway";

/// Oletusreitin yhdyskäytävä Linuxin `/proc/net/route`-taulusta (osoitteet heksana, pienin tavu ensin).
fn default_gateway(route: &str) -> Option<std::net::Ipv4Addr> {
    route.lines().skip(1).find_map(|l| {
        let c: Vec<&str> = l.split_whitespace().collect();
        if c.len() < 4 || c[1] != "00000000" {
            return None;
        }
        let flags = u16::from_str_radix(c[3], 16).ok()?;
        // RTF_UP (1) ja RTF_GATEWAY (2)
        if flags & 3 != 3 {
            return None;
        }
        let gw = u32::from_str_radix(c[2], 16).ok()?;
        (gw != 0).then(|| std::net::Ipv4Addr::from(gw.to_le_bytes()))
    })
}

/// Puhdistaa osoiteotsakkeet, jos pyyntö ei tule luotetulta välityspalvelimelta.
pub async fn sanitize(State(state): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, mut req: Request, next: Next) -> Response {
    if !state.proxy.trusts(peer.ip()).await {
        strip(req.headers_mut(), peer.ip());
    }
    next.run(req).await
}

fn strip(headers: &mut axum::http::HeaderMap, peer: IpAddr) {
    headers.remove("x-real-ip");
    headers.remove("x-forwarded-for");
    if let Ok(v) = HeaderValue::from_str(&peer.to_string()) {
        headers.insert("x-real-ip", v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderMap;

    #[test]
    fn epaluotettu_vertainen_menettaa_otsakkeen() {
        let mut h = HeaderMap::new();
        h.insert("x-real-ip", "10.20.0.5".parse().unwrap());
        h.insert("x-forwarded-for", "10.20.0.5".parse().unwrap());
        strip(&mut h, "172.29.8.20".parse().unwrap());
        assert_eq!(h.get("x-real-ip").unwrap(), "172.29.8.20");
        assert!(h.get("x-forwarded-for").is_none());
        let koti = vec![crate::config::IpNet::new_for_test("10.20.0.0".parse().unwrap(), 22)];
        assert!(!crate::modules::at_home(&h, &koti), "konttiverkon osoite ei ole kotiverkkoa");
    }

    #[tokio::test]
    async fn ilman_asetusta_ei_luoteta_kehenkaan() {
        let t = ProxyTrust::new(None);
        assert!(!t.trusts("10.0.0.1".parse().unwrap()).await);
    }

    #[tokio::test]
    async fn localhost_nimi_selviaa_ja_vieras_ei_kelpaa() {
        let t = ProxyTrust::new(Some("localhost".into()));
        assert!(t.trusts("127.0.0.1".parse().unwrap()).await || t.trusts("::1".parse().unwrap()).await);
        assert!(!t.trusts("172.29.8.20".parse().unwrap()).await);
        assert!(t.cached().is_some(), "osoitteet jäävät välimuistiin");
    }

    #[test]
    fn yhdyskaytava_reititystaulusta() {
        let taulu = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n\
                     eth1\t0000A8C0\t00000000\t0001\t0\t0\t0\t00FFFFFF\t0\t0\t0\n\
                     eth0\t00000000\t010013AC\t0003\t0\t0\t0\t00000000\t0\t0\t0\n";
        assert_eq!(default_gateway(taulu), Some("172.19.0.1".parse().unwrap()));
        let ilman = "Iface\tDestination\tGateway \tFlags\n eth0\t0000A8C0\t00000000\t0001\n";
        assert_eq!(default_gateway(ilman), None, "sisäverkossa ei oletusreittiä");
        let alhaalla = "Iface\tDestination\tGateway \tFlags\n eth0\t00000000\t010013AC\t0002\n";
        assert_eq!(default_gateway(alhaalla), None, "reitti ei ole käytössä");
    }

    #[tokio::test]
    async fn gateway_luottaa_vain_yhdyskaytavaan() {
        let t = ProxyTrust::new(Some(GATEWAY.into()));
        let gw = std::fs::read_to_string("/proc/net/route").ok().as_deref().and_then(default_gateway);
        if let Some(gw) = gw {
            assert!(t.trusts(IpAddr::V4(gw)).await);
        }
        assert!(!t.trusts("203.0.113.7".parse().unwrap()).await);
    }

    #[tokio::test]
    async fn tuntematon_nimi_ei_luota_kehenkaan() {
        let t = ProxyTrust::new(Some("ei-ole-olemassa.invalid".into()));
        assert!(!t.trusts("127.0.0.1".parse().unwrap()).await);
    }
}
