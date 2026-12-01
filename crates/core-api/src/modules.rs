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
    /// Liitännäisen tyyppi (kuvake; 1.x: sovitin).
    pub kind: String,
    /// Pääseekö tämän pyynnön tekijä palveluun (aina tosi, ellei `home_only`).
    pub reachable: bool,
    /// Onko liitännäiselle annettu API-avain (`avain_file=`). Itse avainta ei koskaan palauteta.
    pub has_key: bool,
    /// Palvelu vastasi 401/403: avain puuttuu, on väärä tai siltä puuttuu oikeus.
    pub key_rejected: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    pub checked_at: Option<OffsetDateTime>,
    #[serde(skip)]
    failures: u32,
}

pub struct Modules {
    /// Ympäristön liitännäiset (`DEPLEX_MODULES`) ja ylläpidosta lisätyt (Deplex 0.3: Sonarr, Radarr) yhdessä.
    env_specs: Vec<ModuleSpec>,
    specs: RwLock<Vec<ModuleSpec>>,
    status: RwLock<HashMap<String, ModuleStatus>>,
    http: reqwest::Client,
}

fn initial_status(s: &ModuleSpec) -> ModuleStatus {
    ModuleStatus {
        id: s.id.clone(),
        label: s.label.clone(),
        url: s.public_url.clone(),
        visibility: s.visibility,
        available: false,
        home_only: s.home_only,
        away_message: s.away_message.clone(),
        kind: s.kind.clone(),
        reachable: true,
        has_key: s.key.is_some(),
        key_rejected: false,
        checked_at: None,
        failures: 0,
    }
}

impl Modules {
    pub fn new(specs: Vec<ModuleSpec>) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(5)).build()?;
        let status = specs.iter().map(|s| (s.id.clone(), initial_status(s))).collect();
        Ok(Self { env_specs: specs.clone(), specs: RwLock::new(specs), status: RwLock::new(status), http })
    }

    /// Onko tunniste ympäristön liitännäinen (ylläpito ei voi muuttaa sitä).
    pub fn env_has(&self, id: &str) -> bool {
        self.env_specs.iter().any(|s| s.id == id)
    }

    /// Asettaa ylläpidon liitännäiset. Ympäristön samanniminen voittaa. Tila tarkistetaan heti uudelleen.
    pub async fn set_extra(&self, extra: Vec<ModuleSpec>) {
        let mut all = self.env_specs.clone();
        for e in extra {
            if !self.env_has(&e.id) {
                all.push(e);
            }
        }
        let mut status = self.status.write().await;
        status.retain(|id, _| all.iter().any(|s| &s.id == id));
        for s in &all {
            let fresh = initial_status(s);
            let st = status.entry(s.id.clone()).or_insert_with(|| fresh.clone());
            if st.url != fresh.url || st.has_key != fresh.has_key || st.label != fresh.label {
                *st = fresh;
            }
        }
        *self.specs.write().await = all;
    }

    /// Moduulit määrittelyjärjestyksessä.
    pub async fn snapshot(&self) -> Vec<ModuleStatus> {
        let map = self.status.read().await;
        self.specs.read().await.iter().filter_map(|s| map.get(&s.id).cloned()).collect()
    }

    /// Tarkistaa moduulit 30 sekunnin välein; virheiden jatkuessa harvemmin
    /// (enintään viiden minuutin välein). Uusi tai muuttunut liitännäinen tarkistetaan heti.
    pub async fn run(&self) {
        let mut next_check: HashMap<String, (tokio::time::Instant, String)> = HashMap::new();
        loop {
            let now = tokio::time::Instant::now();
            let specs = self.specs.read().await.clone();
            for spec in &specs {
                let sig = format!("{}|{}", spec.health_url, spec.key.as_ref().map(|k| k.0.len()).unwrap_or(0));
                if next_check.get(&spec.id).is_some_and(|(t, s)| *t > now && *s == sig) {
                    continue;
                }
                let mut req = self.http.get(&spec.health_url);
                if let Some(key) = &spec.key {
                    req = with_key(req, &spec.kind, &key.0);
                }
                let (ok, rejected) = match req.send().await {
                    Ok(r) => (r.status().is_success(), matches!(r.status().as_u16(), 401 | 403)),
                    Err(_) => (false, false),
                };
                let mut map = self.status.write().await;
                if let Some(st) = map.get_mut(&spec.id) {
                    if rejected && !st.key_rejected {
                        tracing::warn!(moduuli = %spec.id, "liitännäinen hylkäsi API-avaimen (401/403)");
                    }
                    st.key_rejected = rejected;
                    if st.available != ok {
                        tracing::info!(moduuli = %spec.id, saatavilla = ok, "moduulin tila muuttui");
                    }
                    st.available = ok;
                    st.checked_at = Some(OffsetDateTime::now_utc());
                    st.failures = if ok { 0 } else { st.failures.saturating_add(1) };
                    let delay = if ok { 30 } else { (30u64 << st.failures.min(4)).min(300) };
                    next_check.insert(spec.id.clone(), (now + Duration::from_secs(delay), sig));
                }
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
}

/// API-avain liitännäisen omassa muodossaan. Sonarr, Radarr ja muut *arr-sovellukset sekä Immich lukevat
/// `X-Api-Key`-otsakkeen; RomM ja Nextcloud-tyyppiset palvelut `Authorization: Bearer` -otsakkeen. Tuntematon
/// tyyppi saa `X-Api-Key`-otsakkeen (yleisin itse ylläpidettävissä palveluissa).
pub(crate) fn with_key(req: reqwest::RequestBuilder, kind: &str, key: &str) -> reqwest::RequestBuilder {
    match kind {
        "romm" | "nextcloud" | "ai" => req.bearer_auth(key),
        _ => req.header("X-Api-Key", key),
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
