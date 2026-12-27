//! 0.42.3 (Median 1.15.2:sta): ytimen avaamat antennilähetykset.
//!
//! Jellyfin pitää virittimen lähetyksen auki niin kauan kuin sillä on kuluttajia. Ennen tätä ydin sulki lähetyksen vain
//! soittimen pyynnöstä (`/api/livetv/stop`). Kanavia selattaessa osa avauksista jäi auki: avaus valmistui vasta, kun
//! televisio oli jo siirtynyt eteenpäin tai sammutettu, tai sovellus käynnistyi uudelleen kesken katselun. Muutama
//! unohtunut lähetys riitti täyttämään virittimen kaikki paikat, eikä uusi kanava enää auennut ("M3U simultaneous stream
//! limit has been reached").
//!
//! Nyt ydin pitää kirjaa avaamistaan lähetyksistä soittimittain (istunto + selaimen välilehden tunniste):
//!
//! 1. **Uusi avaus samasta soittimesta** sulkee soittimen edelliset lähetykset ennen avausta.
//! 2. **Korvattu avaus** (soitin pyysi toista kanavaa ennen kuin tämä valmistui) suljetaan heti.
//! 3. **Katsomaton lähetys** suljetaan, kun sen striimistä ei ole haettu mitään [`HILJAA`] aikaan
//!    (televisio sammui, sovellus kaatui, yhteys katkesi).
//!
//! Avaus tehdään omassa tehtävässään, joten soittimen katkaisema pyyntö ei jätä lähetystä kirjaamatta.

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

use reqwest::Method;
use uuid::Uuid;

use crate::{jellyfin::UserCtx, state::AppState};

/// Lähetys suljetaan, jos sen striimistä ei ole haettu mitään näin pitkään.
pub const HILJAA: Duration = Duration::from_secs(180);

/// Testeissä (kehitystila) lyhyempi raja: `DEPLEX_VIRITIN_HILJAA_S`.
fn hiljaa(dev: bool) -> Duration {
    let s = if dev { crate::config::env("DEPLEX_VIRITIN_HILJAA_S").and_then(|x| x.parse::<u64>().ok()).filter(|s| (2..=3600).contains(s)) } else { None };
    s.map_or(HILJAA, Duration::from_secs)
}

/// Soitin: istunto ja selaimen välilehden tunniste (televisiot ja puhelin: tyhjä).
pub type Soitin = (Uuid, String);

/// Suljettava lähetys.
#[derive(Clone, Debug)]
pub struct Lahetys {
    pub live_stream_id: String,
    pub play_session_id: Option<String>,
    pub jf: UserCtx,
}

struct Avoin {
    l: Lahetys,
    nahty: Instant,
}

#[derive(Default)]
struct Tila {
    /// Soittimen viimeisimmän avauksen järjestysnumero.
    vuoro: HashMap<Soitin, u64>,
    avoimet: HashMap<Soitin, Vec<Avoin>>,
}

#[derive(Default)]
pub struct Avoimet {
    t: Mutex<Tila>,
}

/// Selaimen välilehden tunniste: enintään 40 merkkiä, kirjaimia, numeroita ja `-`. Muu = ei tunnistetta.
pub fn soittimen_tunniste(s: Option<&str>) -> String {
    match s {
        Some(x) if !x.is_empty() && x.len() <= 40 && x.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') => x.to_string(),
        _ => String::new(),
    }
}

impl Avoimet {
    fn lukko(&self) -> MutexGuard<'_, Tila> {
        self.t.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Soitin aloittaa uuden avauksen: palauttaa avauksen vuoron ja soittimen edelliset lähetykset,
    /// jotka kutsujan pitää sulkea.
    pub fn aloita(&self, soitin: &Soitin) -> (u64, Vec<Lahetys>) {
        let mut t = self.lukko();
        let vuoro = {
            let v = t.vuoro.entry(soitin.clone()).or_insert(0);
            *v += 1;
            *v
        };
        let edelliset = t.avoimet.remove(soitin).unwrap_or_default().into_iter().map(|a| a.l).collect();
        (vuoro, edelliset)
    }

    /// Avaus valmistui. `false` = soitin on jo pyytänyt toista kanavaa: kutsujan pitää sulkea lähetys.
    pub fn lisaa(&self, soitin: &Soitin, vuoro: u64, l: Lahetys) -> bool {
        let mut t = self.lukko();
        if t.vuoro.get(soitin).copied() != Some(vuoro) {
            return false;
        }
        t.avoimet.entry(soitin.clone()).or_default().push(Avoin { l, nahty: Instant::now() });
        true
    }

    /// Soitin lopetti katselun: lähetys pois kirjanpidosta (kutsuja sulkee sen).
    pub fn poista(&self, istunto: Uuid, live_stream_id: &str) {
        let mut t = self.lukko();
        for (k, v) in t.avoimet.iter_mut() {
            if k.0 == istunto {
                v.retain(|a| a.l.live_stream_id != live_stream_id);
            }
        }
        t.avoimet.retain(|_, v| !v.is_empty());
    }

    /// Istunnon striimipyyntö: sen lähetykset ovat katselussa.
    pub fn kosketa(&self, istunto: Uuid) {
        let nyt = Instant::now();
        let mut t = self.lukko();
        for (k, v) in t.avoimet.iter_mut() {
            if k.0 == istunto {
                for a in v.iter_mut() {
                    a.nahty = nyt;
                }
            }
        }
    }

    /// Ottaa kirjanpidosta lähetykset, joiden striimistä ei ole haettu mitään `raja`-aikaan.
    pub fn hiljaiset(&self, raja: Duration) -> Vec<Lahetys> {
        let nyt = Instant::now();
        let mut t = self.lukko();
        let mut out = Vec::new();
        for v in t.avoimet.values_mut() {
            v.retain(|a| {
                let elossa = nyt.saturating_duration_since(a.nahty) < raja;
                if !elossa {
                    out.push(a.l.clone());
                }
                elossa
            });
        }
        t.avoimet.retain(|_, v| !v.is_empty());
        // Vuorot: pidetään vain soittimet, joilla on avoimia lähetyksiä tai tuore avaus (muisti ei kasva).
        if t.vuoro.len() > 10_000 {
            let avoimet: Vec<Soitin> = t.avoimet.keys().cloned().collect();
            t.vuoro.retain(|k, _| avoimet.contains(k));
        }
        out
    }

    pub fn maara(&self) -> usize {
        self.lukko().avoimet.values().map(Vec::len).sum()
    }
}

/// Sulkee lähetyksen Jellyfinissä katsojan tunnisteella: muunnos pois ja lähetyksen kuluttaja vähemmän.
pub async fn sulje(state: &AppState, l: &Lahetys) {
    if let Some(ps) = &l.play_session_id {
        let q = [("deviceId", l.jf.device_id.clone()), ("playSessionId", ps.clone())];
        let _ = state.jf.user(&l.jf, Method::DELETE, "/Videos/ActiveEncodings", &q, None).await;
    }
    let q = [("liveStreamId", l.live_stream_id.clone())];
    if let Err(e) = state.jf.user(&l.jf, Method::POST, "/LiveStreams/Close", &q, None).await {
        tracing::debug!(virhe = %e, "suoran lähetyksen sulku epäonnistui");
    }
}

/// Taustatehtävä: sulkee lähetykset, joita kukaan ei katso.
pub async fn run(state: AppState) {
    let raja = hiljaa(state.cfg.dev_mode);
    // Tarkistus kuudesti rajan aikana (3 min → 30 s).
    let vali = (raja / 6).max(Duration::from_secs(1));
    loop {
        tokio::time::sleep(vali).await;
        let hiljaiset = state.virittimet.hiljaiset(raja);
        if hiljaiset.is_empty() {
            continue;
        }
        tracing::info!(
            tapahtuma = "viritin-vapautettu",
            lahetyksia = hiljaiset.len(),
            avoinna = state.virittimet.maara(),
            "suora TV: suljettiin lähetykset, joiden striimiä ei ole haettu {} s aikana",
            raja.as_secs()
        );
        for l in &hiljaiset {
            sulje(&state, l).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(id: &str) -> Lahetys {
        Lahetys { live_stream_id: id.into(), play_session_id: None, jf: UserCtx { user_id: "u".into(), token: "t".into(), device_id: "d".into() } }
    }

    #[test]
    fn uusi_avaus_sulkee_edellisen_ja_korvattu_suljetaan() {
        let a = Avoimet::default();
        let s = (Uuid::new_v4(), String::new());
        let (v1, e) = a.aloita(&s);
        assert!(e.is_empty());
        assert!(a.lisaa(&s, v1, l("jim")));
        // Kanavan vaihto: Jim palautetaan suljettavaksi.
        let (v2, e) = a.aloita(&s);
        assert_eq!(e.iter().map(|x| x.live_stream_id.as_str()).collect::<Vec<_>>(), ["jim"]);
        // Selataan eteenpäin ennen kuin v2 valmistuu: v2 on korvattu.
        let (v3, _) = a.aloita(&s);
        assert!(!a.lisaa(&s, v2, l("liv")));
        assert!(a.lisaa(&s, v3, l("tv5")));
        assert_eq!(a.maara(), 1);
    }

    #[test]
    fn eri_soittimet_eivat_sulje_toisiaan() {
        let a = Avoimet::default();
        let istunto = Uuid::new_v4();
        let s1 = (istunto, "valilehti-1".to_string());
        let s2 = (istunto, "valilehti-2".to_string());
        let (v1, _) = a.aloita(&s1);
        assert!(a.lisaa(&s1, v1, l("a")));
        let (v2, e) = a.aloita(&s2);
        assert!(e.is_empty());
        assert!(a.lisaa(&s2, v2, l("b")));
        assert_eq!(a.maara(), 2);
        a.poista(istunto, "a");
        assert_eq!(a.maara(), 1);
    }

    #[test]
    fn hiljainen_suljetaan_katsottu_ei() {
        let a = Avoimet::default();
        let s1 = (Uuid::new_v4(), String::new());
        let s2 = (Uuid::new_v4(), String::new());
        let (v1, _) = a.aloita(&s1);
        a.lisaa(&s1, v1, l("hiljainen"));
        let (v2, _) = a.aloita(&s2);
        a.lisaa(&s2, v2, l("katsottu"));
        std::thread::sleep(Duration::from_millis(30));
        a.kosketa(s2.0);
        let pois = a.hiljaiset(Duration::from_millis(20));
        assert_eq!(pois.iter().map(|x| x.live_stream_id.as_str()).collect::<Vec<_>>(), ["hiljainen"]);
        assert_eq!(a.maara(), 1);
    }

    #[test]
    fn tunniste() {
        assert_eq!(soittimen_tunniste(Some("ab-12")), "ab-12");
        assert_eq!(soittimen_tunniste(Some("a b")), "");
        assert_eq!(soittimen_tunniste(Some(&"x".repeat(41))), "");
        assert_eq!(soittimen_tunniste(None), "");
    }
}
