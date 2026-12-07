//! Sovelluksen jaettu tila ja istuntojen lyhytaikainen välimuisti.

use std::{
    collections::HashMap,
    ops::Deref,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    auth::oidc::Oidc, cast::CastManager, config::Config, crypto::Keys, jellyfin::Jellyfin, modules::Modules, web::WebAssets,
};

#[derive(Clone)]
pub struct AppState(Arc<Inner>);

pub struct Inner {
    pub cfg: Config,
    pub db: PgPool,
    pub keys: Keys,
    pub oidc: Oidc,
    pub jf: Jellyfin,
    pub modules: Modules,
    pub web: WebAssets,
    pub cache: SessionCache,
    /// Väärien pariliitoskoodien laskuri tileittäin.
    pub pair_guard: crate::laite::PairGuard,
    /// Televisiot (Cast).
    pub cast: CastManager,
    /// Media TV -sovelluksen etätoisto (beta.23, cast vaihe 1).
    pub etatoisto: crate::etatoisto::Etatoisto,
    /// TV-sovelluksen automaattinen päivitys (beta.25).
    pub tv_jakelu: crate::tvpaivitys::Jakelu,
    /// beta.57: puhelinsovelluksen jakelu (sama kansio, `media-mobiili.apk`).
    pub mobiili_jakelu: crate::tvpaivitys::Jakelu,
    /// beta.61: tallenteiden tunnistus, yksi ajo kerrallaan.
    pub tallenne_ajo: tokio::sync::Mutex<()>,
    /// Puhelimen julkinen osoite osoitepalvelun tunnisteesta (beta.26, cast mesh-laitteilta).
    pub osoite: crate::osoite::Osoitepalvelu,
    /// Suoran lähetyksen läpivienti internetistä (Ylen jakeluverkko).
    pub ext_http: reqwest::Client,
    /// Omat kanavat (beta.27): listojen ja lähetysten yhteydet, hyväksytyt palvelimet.
    pub omat: crate::omat::Omat,
    /// Omien kanavien ohjelmaopas (beta.35): hakemisto, channels.xml ja media-epg. `None` = pois.
    pub omat_opas: Option<crate::omat_opas::Opas>,
    /// Elokuvien versiot (beta.15): sama TMDb-tunniste = yksi kortti.
    pub versions: crate::versiot::Versions,
    /// Seerr (beta.18): toiveet ja trailerit. `None` = ominaisuus pois.
    pub seerr: Option<crate::seerr::Seerr>,
    /// 1.6: Sonarr (sillan kautta): sarjan puuttuvat jaksot. `None` = ominaisuus pois.
    pub sonarr: Option<crate::puuttuvat::Sonarr>,
    /// beta.44: pelivirta (RomM). `None` = pelirivit pois.
    pub romm: Option<crate::pelit::Romm>,
    /// 1.10: Kuvat (Immich). `None` = osio pois.
    pub immich: Option<crate::kuvat::Immich>,
    /// 1.8: kappaletoiveet Radiopajaan. `None` = pois.
    pub radio: Option<crate::radio::Radio>,
    /// Matrix-ilmoitukset toiveista (beta.21). `None` = pois.
    pub matrix: Option<crate::matrix::Matrix>,
    /// Tekstitysten haku ja lisäys (beta.39). `None` = pois.
    pub tekstitys: Option<crate::tekstitys::Tekstitys>,
    /// beta.43.2 (T4): luotettu välityspalvelin (`DEPLEX_PROXY_HOST`), jolta X-Real-Ip hyväksytään.
    pub proxy: crate::proxy::ProxyTrust,
    /// 1.11.0: omien kanavien tallennus (Jellyfin-kontin tunnistus, kanavakartta).
    pub omat_tallennus: crate::omat_tallennus::Tallennus,
    /// beta.48: milloin profiilille näytettiin alkuteema (katselukerta).
    pub alkuteema: crate::alkuteema::Muisti,
    /// beta.52: kioskitelevisioiden antennilähetykset (`DEPLEX_KIOSKI_VIRITTIMET`).
    pub kioski: crate::kioski::Virittimet,
    /// beta.69: Live-tilanne (toistot, käyttäjät ja datavirta nyt; vain määriä).
    pub live: crate::live::Live,
}

impl AppState {
    pub fn new(inner: Inner) -> Self {
        Self(Arc::new(inner))
    }
}

impl Deref for AppState {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

/// Kuvat ja HLS-segmentit haetaan kymmeniä kertoja minuutissa. Niille riittää
/// tieto siitä, että istunto on yhä voimassa; sitä ei kysytä joka kerta
/// tietokannasta. Välimuisti tyhjennetään uloskirjautumisessa ja profiilin
/// vaihdossa, ja merkintä vanhenee viimeistään puolessa minuutissa.
#[derive(Default)]
pub struct SessionCache {
    by_token: Mutex<HashMap<Vec<u8>, (Uuid, Instant)>>,
    streams: Mutex<HashMap<Uuid, StreamSession>>,
    /// beta.43.2 (T3): profiilin rajaustieto kuvareitille (lapsiprofiili / ikäraja → Jellyfin-käyttäjä).
    profiles: Mutex<HashMap<Uuid, (ProfileGate, Instant)>>,
    /// beta.43.2 (T3): rajatun profiilin kohteen näkyvyys Jellyfinissä (profiili, kohde) → näkyykö.
    visibility: Mutex<HashMap<(Uuid, String), (bool, Instant)>>,
}

/// Kuvareitin tarvitsema tieto profiilista: onko katselu rajattu (lapsi tai ikäraja) ja mikä on
/// profiilin Jellyfin-käyttäjä, jolla näkyvyys tarkistetaan.
#[derive(Clone)]
pub struct ProfileGate {
    pub restricted: bool,
    pub jf_user_id: Option<String>,
}

#[derive(Clone)]
pub struct StreamSession {
    pub active_profile_id: Option<Uuid>,
    pub jf_token: Option<String>,
    pub jf_device_id: Option<String>,
    pub fetched: Instant,
}

const TTL: Duration = Duration::from_secs(30);
const MAX_ENTRIES: usize = 4096;
/// Profiilin rajaustieto vanhenee minuutissa (ikärajan muutos astuu voimaan viimeistään silloin).
const PROFILE_TTL: Duration = Duration::from_secs(60);
/// Näkyvyyspäätös pysyy 10 minuuttia: ruudukko hakee samat kuvat uudelleen jokaisella vierityksellä.
const VISIBILITY_TTL: Duration = Duration::from_secs(600);
const VISIBILITY_MAX: usize = 20_000;

impl SessionCache {
    pub fn session_for_token(&self, token_hash: &[u8]) -> Option<Uuid> {
        let map = self.by_token.lock().expect("välimuistin lukko");
        map.get(token_hash).filter(|(_, at)| at.elapsed() < TTL).map(|(id, _)| *id)
    }

    pub fn remember_token(&self, token_hash: Vec<u8>, session_id: Uuid) {
        let mut map = self.by_token.lock().expect("välimuistin lukko");
        if map.len() >= MAX_ENTRIES {
            map.retain(|_, (_, at)| at.elapsed() < TTL);
        }
        map.insert(token_hash, (session_id, Instant::now()));
    }

    pub fn stream_session(&self, session_id: Uuid) -> Option<StreamSession> {
        let map = self.streams.lock().expect("välimuistin lukko");
        map.get(&session_id).filter(|s| s.fetched.elapsed() < TTL).cloned()
    }

    pub fn remember_stream_session(&self, session_id: Uuid, s: StreamSession) {
        let mut map = self.streams.lock().expect("välimuistin lukko");
        if map.len() >= MAX_ENTRIES {
            map.retain(|_, v| v.fetched.elapsed() < TTL);
        }
        map.insert(session_id, s);
    }

    pub fn invalidate(&self, session_id: Uuid) {
        self.by_token.lock().expect("välimuistin lukko").retain(|_, (id, _)| *id != session_id);
        self.streams.lock().expect("välimuistin lukko").remove(&session_id);
    }

    pub fn profile_gate(&self, profile_id: Uuid) -> Option<ProfileGate> {
        let map = self.profiles.lock().expect("välimuistin lukko");
        map.get(&profile_id).filter(|(_, at)| at.elapsed() < PROFILE_TTL).map(|(g, _)| g.clone())
    }

    pub fn remember_profile_gate(&self, profile_id: Uuid, gate: ProfileGate) {
        let mut map = self.profiles.lock().expect("välimuistin lukko");
        if map.len() >= MAX_ENTRIES {
            map.retain(|_, (_, at)| at.elapsed() < PROFILE_TTL);
        }
        map.insert(profile_id, (gate, Instant::now()));
    }

    /// Profiilin asetusten muutos (ikäraja, kirjastot) mitätöi rajaustiedon ja näkyvyyspäätökset heti.
    pub fn forget_profile(&self, profile_id: Uuid) {
        self.profiles.lock().expect("välimuistin lukko").remove(&profile_id);
        self.visibility.lock().expect("välimuistin lukko").retain(|(p, _), _| *p != profile_id);
    }

    pub fn visibility(&self, profile_id: Uuid, item: &str) -> Option<bool> {
        let map = self.visibility.lock().expect("välimuistin lukko");
        map.get(&(profile_id, item.to_string())).filter(|(_, at)| at.elapsed() < VISIBILITY_TTL).map(|(v, _)| *v)
    }

    pub fn remember_visibility(&self, profile_id: Uuid, item: &str, visible: bool) {
        let mut map = self.visibility.lock().expect("välimuistin lukko");
        if map.len() >= VISIBILITY_MAX {
            map.retain(|_, (_, at)| at.elapsed() < VISIBILITY_TTL);
            if map.len() >= VISIBILITY_MAX {
                map.clear();
            }
        }
        map.insert((profile_id, item.to_string()), (visible, Instant::now()));
    }
}
