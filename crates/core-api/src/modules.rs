//! Moduulit: omilla osoitteillaan toimivat palvelut (pelit, kuvat, tiedostot,
//! tekoäly). Moduuli näkyy käyttöliittymässä vain, kun se on määritelty, vastaa
//! terveystarkistukseen ja sen näkyvyys sallii aktiivisen profiilin.
//!
//! Näkyvyys on käyttöliittymän rajaus, ei pääsynhallinta: palvelut kirjaavat
//! sisään Authentikilla, joten varsinainen pääsy ratkeaa Authentikin sidonnoissa.
//!
//! `koti`-moduuli (päätös 26.10.2026: pelit) toimii vain kotiverkossa ja meshissä.
//! Kodin ulkopuolelta tulevalle pyynnölle se palautetaan merkinnällä
//! `reachable: false`, ja kortti näyttää viestin linkin sijaan.

use std::{collections::HashMap, net::IpAddr, time::Duration};

use axum::{Json, extract::State, http::HeaderMap};
use serde::Serialize;
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio::sync::RwLock;

use crate::{
    auth::session::Auth,
    config::{IpNet, ModuleSpec, Visibility},
    error::AppResult,
    state::AppState,
};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleStatus {
    pub id: String,
    pub label: String,
    pub url: String,
    pub visibility: Visibility,
    pub available: bool,
    /// Toimii vain kotiverkossa ja meshissä.
    pub home_only: bool,
    pub away_message: Option<String>,
    /// Pääseekö tämän pyynnön tekijä palveluun (aina tosi, ellei `home_only`).
    pub reachable: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    pub checked_at: Option<OffsetDateTime>,
    #[serde(skip)]
    failures: u32,
}

pub struct Modules {
    specs: Vec<ModuleSpec>,
    status: RwLock<HashMap<String, ModuleStatus>>,
    http: reqwest::Client,
}

impl Modules {
    pub fn new(specs: Vec<ModuleSpec>) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(5)).build()?;
        let status = specs
            .iter()
            .map(|s| {
                (
                    s.id.clone(),
                    ModuleStatus {
                        id: s.id.clone(),
                        label: s.label.clone(),
                        url: s.public_url.clone(),
                        visibility: s.visibility,
                        available: false,
                        home_only: s.home_only,
                        away_message: s.away_message.clone(),
                        reachable: true,
                        checked_at: None,
                        failures: 0,
                    },
                )
            })
            .collect();
        Ok(Self { specs, status: RwLock::new(status), http })
    }

    /// Moduulit määrittelyjärjestyksessä.
    pub async fn snapshot(&self) -> Vec<ModuleStatus> {
        let map = self.status.read().await;
        self.specs.iter().filter_map(|s| map.get(&s.id).cloned()).collect()
    }

    /// Tarkistaa moduulit 30 sekunnin välein; virheiden jatkuessa harvemmin
    /// (enintään viiden minuutin välein).
    pub async fn run(&self) {
        if self.specs.is_empty() {
            return;
        }
        let mut next_check: HashMap<String, tokio::time::Instant> = HashMap::new();
        loop {
            let now = tokio::time::Instant::now();
            for spec in &self.specs {
                if next_check.get(&spec.id).is_some_and(|t| *t > now) {
                    continue;
                }
                let ok = matches!(self.http.get(&spec.health_url).send().await, Ok(r) if r.status().is_success());
                let mut map = self.status.write().await;
                if let Some(st) = map.get_mut(&spec.id) {
                    if st.available != ok {
                        tracing::info!(moduuli = %spec.id, saatavilla = ok, "moduulin tila muuttui");
                    }
                    st.available = ok;
                    st.checked_at = Some(OffsetDateTime::now_utc());
                    st.failures = if ok { 0 } else { st.failures.saturating_add(1) };
                    let delay = if ok { 30 } else { (30u64 << st.failures.min(4)).min(300) };
                    next_check.insert(spec.id.clone(), now + Duration::from_secs(delay));
                }
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    }
}

/// Saako profiili nähdä moduulin. Ilman aktiivista profiilia näytetään vain kaikille tarkoitetut.
pub fn visible_for(visibility: Visibility, owner: bool) -> bool {
    match visibility {
        Visibility::Kaikki => true,
        Visibility::Paaprofiili => owner,
    }
}

/// Pyytäjän osoite Traefikin `X-Real-Ip`-otsakkeesta (ydin on vain Traefikin takana,
/// ja Traefik asettaa otsakkeen itse).
pub(crate) fn real_ip(headers: &HeaderMap) -> Option<IpAddr> {
    headers.get("x-real-ip")?.to_str().ok()?.trim().parse().ok()
}

/// Tuleeko pyyntö kotiverkosta tai meshistä. Ilman osoitetta: ei.
pub fn at_home(headers: &HeaderMap, home: &[IpNet]) -> bool {
    real_ip(headers).is_some_and(|ip| home.iter().any(|n| n.contains(&ip)))
}

pub async fn list(State(state): State<AppState>, auth: Auth, headers: HeaderMap) -> AppResult<Json<Value>> {
    let owner = auth.profile.as_ref().is_some_and(|p| p.is_owner());
    let home = at_home(&headers, &state.cfg.home_networks);
    let mut modules = state.modules.snapshot().await;
    modules.retain(|m| visible_for(m.visibility, owner));
    for m in &mut modules {
        m.reachable = !m.home_only || home;
    }
    Ok(Json(json!({ "modules": modules })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nakyvyys() {
        assert!(visible_for(Visibility::Kaikki, false));
        assert!(visible_for(Visibility::Kaikki, true));
        assert!(!visible_for(Visibility::Paaprofiili, false));
        assert!(visible_for(Visibility::Paaprofiili, true));
    }

    #[test]
    fn kotiverkko_otsakkeesta() {
        let net = |s: &str| {
            let (a, p) = s.split_once('/').unwrap();
            crate::config::IpNet::new_for_test(a.parse().unwrap(), p.parse().unwrap())
        };
        let home = vec![net("10.20.0.0/22"), net("100.64.0.0/10"), net("172.29.8.1/32")];
        let mut h = HeaderMap::new();
        assert!(!at_home(&h, &home), "ilman otsaketta ei kotona");
        h.insert("x-real-ip", "10.20.1.12".parse().unwrap());
        assert!(at_home(&h, &home));
        h.insert("x-real-ip", "100.64.0.4".parse().unwrap());
        assert!(at_home(&h, &home), "mesh");
        h.insert("x-real-ip", "172.29.8.1".parse().unwrap());
        assert!(at_home(&h, &home));
        h.insert("x-real-ip", "203.0.113.10".parse().unwrap());
        assert!(!at_home(&h, &home), "julkinen osoite");
        h.insert("x-real-ip", "ei-osoite".parse().unwrap());
        assert!(!at_home(&h, &home));
        assert!(!at_home(&h, &[]));
    }
}
