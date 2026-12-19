//! Asetukset ympäristömuuttujista ja salaisuustiedostoista.
//!
//! Salaisuudet luetaan aina tiedostoista (`*_FILE`, Docker secrets). Suora
//! ympäristömuuttuja hyväksytään vain kehitystilassa (`DEPLEX_DEV=1`), jotta
//! tuotannossa salaisuus ei päädy `docker inspect` -tulosteeseen.

use std::{
    fmt,
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail};
use url::Url;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct LibrarySpec {
    pub name: String,
    /// `movies` tai `tvshows` (Jellyfinin CollectionTypeOptions).
    pub collection_type: String,
    pub paths: Vec<String>,
    /// Ei verkkohakuja (0.9.0: kotivideot): ei metatieto- eikä kuvalähteitä internetistä.
    #[serde(default)]
    pub offline: bool,
}

/// Kenelle moduuli näytetään.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Visibility {
    /// Kaikki profiilit, myös lapsiprofiilit (esim. pelit).
    Kaikki,
    /// Vain pääprofiili eli tilin omistaja: hänen omat palvelunsa (kuvat, tiedostot,
    /// tekoäly). Palvelut kirjaavat sisään samalla Authentik-tunnuksella.
    Paaprofiili,
    /// 0.36.0: kaikki paitsi lapsiprofiilit.
    Aikuiset,
    /// 0.36.0: vain `ModuleSpec::profiles`-listan profiilit (ylläpidon linkkikortit).
    Valitut,
}

#[derive(Clone, Debug)]
pub struct ModuleSpec {
    /// Moduulin tunniste, esim. `pelit` tai `kuvat`.
    pub id: String,
    pub label: String,
    /// Osoite, johon käyttöliittymä vie käyttäjän.
    pub public_url: String,
    /// Sisäverkon terveystarkistus (200 = terve).
    pub health_url: String,
    pub visibility: Visibility,
    /// Palvelu toimii vain kotiverkossa ja meshissä (päätös 26.10.2026: pelit). Kodin
    /// ulkopuolella kortti näyttää viestin linkin sijaan. Ei pääsynhallintaa.
    pub home_only: bool,
    /// Kodin ulkopuolella näytettävä viesti; tyhjä = käyttöliittymän oletus.
    pub away_message: Option<String>,
    /// Liitännäisen tyyppi (`tyyppi=`): `linkki` (oletus, pelkkä linkkikortti), kuvakeluokat `pilvi`,
    /// `tekoaly`, `kuvat`, `pelit`, `muu`, sekä palvelutyypit `romm`, `immich`, `nextcloud`, `ai`, `sonarr`,
    /// `radarr` ja `arr` (muut *arr-sovellukset). Tyyppi määrää kuvakkeen ja API-avaimen otsakkeen.
    pub kind: String,
    /// Liitännäisen API-avain tiedostona (`avain_file=`).
    pub key_file: Option<String>,
    /// Liitännäisen API-avain: `avain_file=`-tiedostosta tai muuttujasta `DEPLEX_MODULE_KEY_<TUNNISTE>`
    /// (`…_FILE`-tiedostona tai arvona; tunniste isoin kirjaimin, viiva = alaviiva). Terveystarkistus lähetetään
    /// avaimella, jolloin tila kertoo myös, kelpaako avain. Ei koskaan lokiin eikä rajapintaan.
    pub key: Option<ApiKey>,
    /// 0.36.0: kortin kuvake (Iconin nimi) ja korostusväri (`#rrggbb`); tyhjä = tyypin oletus.
    pub icon: Option<String>,
    pub color: Option<String>,
    /// 0.36.0: kortin alarivi; tyhjä = osoitteen palvelinnimi.
    pub description: Option<String>,
    /// `Visibility::Valitut`: profiilit, joille kortti näkyy.
    pub profiles: Vec<uuid::Uuid>,
    /// 0.36.0: ylläpidon linkkikortti (muokattavissa); ympäristön ja Sonarr/Radarr-asetusten kortit eivät ole.
    pub editable: bool,
}

/// API-avain, jonka `Debug` ei paljasta arvoa.
#[derive(Clone)]
pub struct ApiKey(pub String);

impl std::fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApiKey(***)")
    }
}

/// Liitännäisen avainmuuttujan nimi: `sonarr` → `DEPLEX_MODULE_KEY_SONARR`, `oma-arr` → `DEPLEX_MODULE_KEY_OMA_ARR`.
pub fn module_key_var(id: &str) -> String {
    format!("DEPLEX_MODULE_KEY_{}", id.to_ascii_uppercase().replace('-', "_"))
}

pub const MODULE_KINDS: &[&str] =
    &["linkki", "pilvi", "tekoaly", "kuvat", "pelit", "muu", "romm", "immich", "nextcloud", "ai", "sonarr", "radarr", "arr"];

/// Osoitealue `osoite/etuliite` (esim. `10.20.0.0/22`). Oma pieni tyyppi, jotta
/// ytimeen ei tarvita uutta riippuvuutta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IpNet {
    addr: IpAddr,
    prefix: u8,
}

impl IpNet {
    /// 0.41.0: kontin oma verkko reititystaulusta.
    pub fn uusi(addr: IpAddr, prefix: u8) -> Self {
        Self { addr, prefix }
    }

    #[cfg(test)]
    pub fn new_for_test(addr: IpAddr, prefix: u8) -> Self {
        Self { addr, prefix }
    }

    pub fn contains(&self, ip: &IpAddr) -> bool {
        // IPv4-osoite IPv6-muodossa (::ffff:a.b.c.d) verrataan IPv4-alueeseen.
        let ip = match ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(*ip),
            v4 => *v4,
        };
        match (self.addr, ip) {
            (IpAddr::V4(net), IpAddr::V4(ip)) => {
                let mask = if self.prefix == 0 { 0 } else { u32::MAX << (32 - self.prefix) };
                u32::from(net) & mask == u32::from(ip) & mask
            }
            (IpAddr::V6(net), IpAddr::V6(ip)) => {
                let mask = if self.prefix == 0 { 0 } else { u128::MAX << (128 - self.prefix) };
                u128::from(net) & mask == u128::from(ip) & mask
            }
            _ => false,
        }
    }

    /// Yksittäinen osoite (`/32`, `/128`), esim. Dockerin yhdyskäytävä `172.29.8.1/32`, jonka
    /// takana näkyy koko mesh (löydös L75, 21.9.2026). Ei kerro, ovatko laitteet samassa paikassa.
    pub fn is_single(&self) -> bool {
        match self.addr {
            IpAddr::V4(_) => self.prefix == 32,
            IpAddr::V6(_) => self.prefix == 128,
        }
    }

    /// Lähiverkko: yksityinen aliverkko (10/8, 172.16/12, 192.168/16, fc00::/7), ei yksittäinen
    /// osoite. Mesh (100.64.0.0/10) ei ole lähiverkko.
    pub fn is_private_lan(&self) -> bool {
        if self.is_single() {
            return false;
        }
        match self.addr {
            IpAddr::V4(v4) => v4.is_private(),
            IpAddr::V6(v6) => (v6.segments()[0] & 0xfe00) == 0xfc00,
        }
    }
}

impl fmt::Display for IpNet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.addr, self.prefix)
    }
}

/// Suoran TV:n viritin Jellyfinissä.
#[derive(Clone, Debug, PartialEq)]
pub struct TunerSpec {
    pub name: String,
    /// `m3u` tai `hdhomerun` (Jellyfinin viritintyypit).
    pub kind: String,
    /// M3U-tiedoston polku Jellyfin-kontissa (esim. `/livetv/yle.m3u`) tai osoite.
    pub url: String,
    /// Yhtäaikaisten lähetysten enimmäismäärä.
    pub count: u32,
    /// 0.8.0: lähteen oma ohjelmaopas (XMLTV-tiedoston polku tai osoite), valinnainen.
    pub guide: Option<String>,
}

/// Suora TV (19.10.2026). Tyhjä = ominaisuus pois.
#[derive(Clone, Debug, Default)]
pub struct LiveTvConfig {
    pub tuners: Vec<TunerSpec>,
    /// XMLTV-opas Jellyfin-kontissa (media-opas kirjoittaa).
    pub guide_path: Option<String>,
    /// Tallennuskansio Jellyfin-kontissa.
    pub recording_path: Option<String>,
    /// Lähteet, joiden HLS-lähetys välitetään selaimelle sellaisenaan ytimen kautta
    /// (Ylen jakeluverkko: kaikki laadut, ääniraidat ja tekstitykset).
    pub passthrough_hosts: Vec<String>,
    /// Varakanavat (päätös 20.10.2026, A): ensisijaisen kanavan numero → varakanavan numero.
    /// Kun läpivietävä lähde (Ylen nettilähetys) ei vastaa, ydin avaa varakanavan
    /// (sama kanava antennista). Varakanavat eivät näy kanavalistassa eikä oppaassa.
    pub fallback: Vec<(String, String)>,
    /// beta.64 (päätös 11.11.2026, A2): tekstityskanavat, kanavan numero → rinnakkaiskanavan numero.
    /// Jellyfin ei anna tekstitystä suoraan lähetykseen, joten `deplex-teksti` piirtää DVB-tekstityksen
    /// kuvaan ja tarjoaa tuloksen Jellyfinille omana kanavanaan. Ydin avaa rinnakkaiskanavan, kun katsoja
    /// haluaa tekstityksen. Rinnakkaiskanavat eivät näy kanavalistassa eivätkä oppaassa.
    pub tekstitys: Vec<(String, String)>,
    /// beta.66 (päätös 16.11.2026, valinta A): kanavat, joilla mainoskatkon näkymä alkaa itsestään, ja
    /// viive sekunteina (logo poissa näin kauan). Vain mitatusti luotettavat kanavat: `7=20` = TV5, 20 s.
    pub autokatko: Vec<(String, u32)>,
    /// beta.27: omat kanavat (tilin pääprofiili lisää M3U-listan). `DEPLEX_LIVETV_OMAT=0` = pois.
    pub omat: bool,
    /// beta.27: verkkotunnukset, joihin omien kanavien listat ja lähetykset eivät saa osoittaa
    /// (kodin omat palvelut; pyyntö kiertäisi reitittimen kautta takaisin kotiverkkoon).
    pub omat_estetyt: Vec<String>,
    /// beta.35: omien kanavien ohjelmaopas (`DEPLEX_LIVETV_OMAT_OPAS` = media-epg-kontin osoite). `None` = pois.
    pub omat_opas: Option<OmatOpasConfig>,
    /// 0.6.0: ytimen osoite Jellyfinin näkökulmasta (`DEPLEX_INTERNAL_URL`, oletus `http://deplex:8080`).
    /// Jellyfin hakee esimerkkikanavan listan ja oppaan tästä osoitteesta.
    pub sisainen_url: String,
    /// 1.11.0 (päätös 7.12.2026, A): omien ja jaettujen kanavien tallennus Jellyfinin DVR:llä. `None` = pois.
    pub omat_tallennus: Option<OmatTallennusConfig>,
}

/// 1.11.0: ydin antaa Jellyfinille M3U-listan tallennettavista omista kanavista (oma viritin, piilotetut
/// numerot 10000–). Lähetys kulkee ytimen läpiviennin kautta, kuten katsottaessa.
#[derive(Clone, Debug)]
pub struct OmatTallennusConfig {
    /// Yhtäaikaisia tallennuksia (virittimen TunerCount).
    pub virittimia: u32,
    /// Ytimen osoite Jellyfin-kontista katsottuna (`DEPLEX_LIVETV_OMAT_TALLENNUS_OSOITE`).
    pub osoite: Url,
    /// Lähetyspalvelimet, joiden kanavia ei tarjota tallennettaviksi (`DEPLEX_LIVETV_OMAT_TALLENNUS_ESTETYT`).
    pub estetyt: Vec<String>,
}

/// Tallennettavien omien kanavien numerot Jellyfinissä alkavat tästä (piilotetaan kanavalistasta ja oppaasta).
pub const TALLENNUS_NRO_ALKU: u32 = 10_000;
/// Tallennusvirittimen kanavalistan polku ytimessä.
/// 0.21.2: `gateway` kelpaa vain, kun julkaistu portti kuuntelee pelkkää konetta (`DEPLEX_BIND` 127.x tai ::1).
/// Verkkoon julkaistussa portissa myös kotiverkon laitteet voivat tulla yhdyskäytävän osoitteesta (Docker
/// Desktop, OrbStack, ilman iptablesia), ja ne voisivat silloin väittää olevansa kuka tahansa.
fn proxy_host(host: Option<String>, bind: Option<String>) -> Option<String> {
    let host = host.map(|h| h.trim().to_string()).filter(|h| !h.is_empty())?;
    if host == crate::proxy::GATEWAY {
        let bind = bind.map(|b| b.trim().trim_matches(|c| c == '[' || c == ']').to_string()).unwrap_or_default();
        let paikallinen = bind.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback());
        if !paikallinen {
            tracing::error!(
                bind = %bind,
                "DEPLEX_PROXY_HOST=gateway vaatii DEPLEX_BIND=127.0.0.1: välityspalvelimeen ei luoteta (aja asentaja valinnalla --proxy other)"
            );
            return None;
        }
    }
    Some(host)
}

pub const TALLENNUS_M3U_POLKU: &str = "/sisainen/tallennus/kanavat.m3u";

/// beta.35 (päätös 2.11.2026, A): kanavakohtainen opas iptv-org-hakijalla omassa kontissa.
#[derive(Clone, Debug)]
pub struct OmatOpasConfig {
    /// media-epg-kontti (tarjoaa guide.xml:n ja tila.json:n).
    pub url: Url,
    /// channels.xml, jonka ydin kirjoittaa kontille (jaettu kansio).
    pub kanavat: PathBuf,
    /// iptv-org:n kanavaluettelo (TSV) kuvassa.
    pub hakemisto: PathBuf,
    /// Haut muutoksen jälkeen (sekunteja; kääre huomaa tiedoston minuutin sisällä ja haku kestää).
    pub viive: Vec<u64>,
    /// beta.36 (päätös 2.11.2026, A): kiinteät opaskanavat (Muut kanavat) channels.xml-muodossa. Rivien
    /// `xmltv_id` = kanavalistan `tvg-id` (`muut-*`), joten Jellyfin yhdistää ohjelmat kanaviin itse.
    pub kiinteat: Option<PathBuf>,
    /// Sama guide.xml Jellyfinin polkuna (toinen XMLTV-opas Jellyfiniin). `None` = ei viedä Jellyfiniin.
    pub jellyfin_polku: Option<String>,
}

impl LiveTvConfig {
    pub fn enabled(&self) -> bool {
        !self.tuners.is_empty()
    }

    /// Jellyfinin virittimet: asetetut ja 1.11.0:n omien kanavien tallennusviritin (Deplex 0.21.0: lisätään
    /// tässä, jotta se säilyy myös ylläpidossa asetettujen virittimien rinnalla).
    pub fn jellyfin_tuners(&self) -> Vec<TunerSpec> {
        let mut v = self.tuners.clone();
        if let Some(t) = &self.omat_tallennus {
            let mut url = t.osoite.clone();
            url.set_path(TALLENNUS_M3U_POLKU);
            v.push(TunerSpec { name: "Omat kanavat (tallennus)".into(), kind: "m3u".into(), url: url.to_string(), count: t.virittimia, guide: None });
        }
        v
    }

    /// Jellyfinin XMLTV-oppaat: media-opas (telkku) ja beta.36:sta media-epg:n guide.xml (Muut kanavat).
    pub fn guide_paths(&self) -> Vec<String> {
        let mut v: Vec<String> = self.guide_path.iter().cloned().collect();
        if let Some(p) = self.omat_opas.as_ref().and_then(|o| o.jellyfin_polku.clone()) {
            if !v.contains(&p) {
                v.push(p);
            }
        }
        // 0.8.0: lähteiden omat oppaat (esim. esimerkkikanava EbS).
        for p in self.tuners.iter().filter_map(|t| t.guide.clone()) {
            if !v.contains(&p) {
                v.push(p);
            }
        }
        v
    }

    /// Kanavan varakanavan numero, jos sellainen on asetettu.
    pub fn fallback_for(&self, number: &str) -> Option<&str> {
        self.fallback.iter().find(|(p, _)| p == number).map(|(_, b)| b.as_str())
    }

    /// Onko kanava varakanava (piilotetaan kanavalistasta ja oppaasta).
    pub fn is_fallback_channel(&self, number: &str) -> bool {
        self.fallback.iter().any(|(_, b)| b == number)
    }

    /// beta.64: kanavan tekstitetyn rinnakkaiskanavan numero, jos sellainen on asetettu.
    /// beta.66: mainoskatkon automaattisen alun viive tällä kanavalla (s); `None` = katsoja aloittaa itse.
    pub fn autokatko_for(&self, number: &str) -> Option<u32> {
        self.autokatko.iter().find(|(k, _)| k == number).map(|(_, s)| *s)
    }

    pub fn tekstitys_for(&self, number: &str) -> Option<&str> {
        self.tekstitys.iter().find(|(p, _)| p == number).map(|(_, b)| b.as_str())
    }

    /// Kanavat, joita ei näytetä katsojalle: varakanavat ja tekstitetyt rinnakkaiskanavat.
    pub fn is_hidden_channel(&self, number: &str) -> bool {
        self.is_fallback_channel(number) || self.tekstitys.iter().any(|(_, b)| b == number) || is_tallennus_numero(number)
    }
}

/// 1.11.0: omien kanavien tallennusvirittimen kanava (numero 10000–). Piilossa aina, myös kun tallennus on
/// pois päältä (Jellyfin voi vielä hetken muistaa kanavat).
pub fn is_tallennus_numero(number: &str) -> bool {
    number.trim().parse::<u32>().is_ok_and(|n| n >= TALLENNUS_NRO_ALKU)
}

/// Kuka saa käyttää televisiota. Oikeus kuuluu tilille, ja sen saavat kaikki tilin
/// profiilit, myös lapsiprofiilit (päätös 20.10.2026: kaikki oman tilin profiilit,
/// mutta ei esimerkiksi toinen tili).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CastAccess {
    /// Kaikki tilit (lasten rajaukset koskevat silti sisältöä).
    Kaikki,
    /// Ylläpitäjätilit (`yllapitaja`, oletus) ja tilit, jotka kuuluvat johonkin luetelluista
    /// Authentikin ryhmistä (`ryhma:<nimi>`), esim. `yllapitaja,ryhma:role-ydinperhe`.
    /// Ryhmäjäsenyys luetaan kirjautuessa, joten muutos näkyy seuraavan kirjautumisen jälkeen.
    Tilit { yllapitaja: bool, ryhmat: Vec<String> },
}

impl CastAccess {
    pub fn ryhmat(&self) -> &[String] {
        match self {
            CastAccess::Tilit { ryhmat, .. } => ryhmat,
            CastAccess::Kaikki => &[],
        }
    }
}

fn parse_cast_access(s: &str) -> Result<CastAccess> {
    if s == "kaikki" {
        return Ok(CastAccess::Kaikki);
    }
    let mut yllapitaja = false;
    let mut ryhmat: Vec<String> = Vec::new();
    for t in s.split(',').map(str::trim) {
        if t == "yllapitaja" {
            yllapitaja = true;
        } else if let Some(g) = t.strip_prefix("ryhma:").map(str::trim) {
            if g.is_empty() || g.chars().count() > 64 || g.chars().any(char::is_control) {
                bail!("DEPLEX_CAST_DEVICES: ryhmän nimi {g:?}: 1–64 merkkiä");
            }
            if !ryhmat.iter().any(|r| r == g) {
                ryhmat.push(g.to_string());
            }
        } else {
            bail!("DEPLEX_CAST_DEVICES: käyttäjät {t:?}, odotettiin kaikki, yllapitaja tai ryhma:<OIDC-ryhmä>");
        }
    }
    Ok(CastAccess::Tilit { yllapitaja, ryhmat })
}

/// Pelivirta (beta.44, päätös 7.11.2026): RomM:n osoite ja asiakasavain (vain lukuoikeudet). Puuttuu = pelirivit pois.
#[derive(Clone)]
pub struct RommConfig {
    /// RomM:n osoite, josta ydin hakee listat (`DEPLEX_ROMM_URL`, esim. `http://romm:8080` samassa verkossa).
    pub url: Url,
    /// Osoite, josta selain avaa pelin (`DEPLEX_ROMM_PUBLIC_URL`, https). Puuttuu = `url`, jonka pitää silloin olla https.
    pub public_url: Option<Url>,
    /// RomM:n asiakasavain (`DEPLEX_ROMM_TOKEN_FILE`): roms.read, platforms.read, collections.read, assets.read.
    pub token: String,
}


/// Chromecast-vastaanotin (televisio), jota ydin ohjaa Cast-protokollalla.
#[derive(Clone, Debug, PartialEq)]
pub struct CastDevice {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub access: CastAccess,
}

/// Kuvat (1.10, päätös 6.12.2026: B): Immichin kuvat. Avaimet ovat käyttäjäkohtaisia (kannassa salattuina);
/// ytimelle annetaan vain osoitteet. Puuttuu = Kuvat-osio pois. Deplex 0.20: myös ylläpidosta (Tila → Palvelut).
#[derive(Clone)]
pub struct ImmichConfig {
    /// Osoite, josta ydin tavoittaa Immichin, esim. `http://immich-server:2283` (yhteinen verkko).
    pub url: Url,
    /// Selaimen osoite (Avaa Immichissä, avaimen luontiohje), esim. `https://photos.example.org`.
    pub julkinen: Url,
}

/// Radiopaja (1.8, päätös 5.12.2026: P-RADIO1–5 = B, B, B, A, A): kappaletoiveet radiosta talteen.
/// Radiopaja on oma konttinsa omassa linkkiverkossaan; vain ydin puhuu sille.
#[derive(Clone)]
pub struct RadioConfig {
    /// Sisäverkko-osoite, esim. `http://media-radio:8790`.
    pub url: Url,
    /// Rajapinnan avain (`DEPLEX_RADIO_KEY_FILE`), sama tiedosto kuin Radiopajan `RADIOPAJA_API_KEY_FILE`.
    pub key: String,
}

/// Seerr (beta.18, päätös 31.10.2026): elokuva- ja sarjatoiveet sekä trailerit. Seerr hoitaa
/// Radarrin ja Sonarrin; ydin vain välittää toiveen. Puuttuu = ominaisuus pois.
#[derive(Clone)]
pub struct SeerrConfig {
    /// Seerrin sisäverkko-osoite, esim. `http://overseerr:5055`.
    pub url: Url,
    /// Seerrin API-avain (`DEPLEX_SEERR_API_KEY_FILE`).
    pub api_key: String,
    /// Seerr-käyttäjä, jonka nimissä muiden kuin pääprofiilien toiveet lähetetään. Käyttäjällä
    /// on vain toiveoikeus, joten toive jää odottamaan ylläpitäjän hyväksyntää.
    pub wish_user: u32,
    /// Ylläpitäjätilin (role-admin) pääprofiilin toiveet tämän Seerr-käyttäjän nimissä, jolloin ne
    /// hyväksytään heti (päätös 31.10.2026: omat toiveet suoraan lataukseen). Puuttuu = sähköposti.
    pub admin_user: Option<u32>,
    /// Seerrin julkinen osoite (`DEPLEX_SEERR_PUBLIC_URL`, esim. `https://seerr.example.org`): ylläpidon
    /// Tarkastele-linkki avaa toiveen Seerrissä (beta.19).
    pub public_url: Option<Url>,
    /// TMDb-julisteiden osoite (`DEPLEX_SEERR_IMAGES`). Selain ei ota yhteyttä TMDb:hen,
    /// vaan ydin hakee julisteen.
    pub images: Url,
}

/// Tekstitysten haku (beta.39, päätös 4.11.2026: D1 B): ydin hakee OpenSubtitles.comista ja tallentaa tuloksen
/// Jellyfiniin. Puuttuu (tunnusta ei asetettu) = ominaisuus pois.
#[derive(Clone)]
pub struct SubtitlesConfig {
    /// OpenSubtitlesin rajapinta (`DEPLEX_OPENSUBTITLES_URL`; testeissä oma testipalvelin).
    pub url: Url,
    /// Rajapinta-avain (`DEPLEX_OPENSUBTITLES_API_KEY_FILE`, opensubtitles.com/consumers).
    pub api_key: String,
    /// beta.43.2 (T5): kehitystilassa latauslinkki saa osoittaa paikalliseen testipalvelimeen.
    pub dev: bool,
    /// Palvelimen oma OpenSubtitles-tili: ilmainen tili antaa 20 latausta vuorokaudessa (jaettu koko perheelle).
    pub username: String,
    pub password: String,
    /// Enintään näin monta lisäystä profiilia kohden vuorokaudessa (`DEPLEX_SUBTITLES_PER_PROFILE`, oletus 5).
    pub per_profile_day: u32,
    /// Enintään näin monta lataamalla haettua tekstitystä koko palvelimella vuorokaudessa
    /// (`DEPLEX_SUBTITLES_PER_DAY`, oletus 15: jättää varaa OpenSubtitlesin 20 latauksen rajaan).
    pub per_day: u32,
    /// Automaattinen täyttö (beta.40, päätös 4.11.2026: "A ensin ja sitten C"): `DEPLEX_SUBTITLES_AUTO` = `off` (oletus),
    /// `dry` (kuiva-ajo: hakee ja kirjaa osumat, ei lataa mitään) tai `on`. Täyttö hyväksyy vain tiedostoon täsmäävät
    /// (tiedoston tiiviste) suomenkieliset tulokset.
    pub auto: AutoMode,
    /// Enintään näin monta automaattista latausta vuorokaudessa (`DEPLEX_SUBTITLES_AUTO_PER_DAY`, oletus 100).
    pub auto_per_day: u32,
    /// Täyttö pysähtyy, kun palveluntarjoajan jäljellä oleva päiväkiintiö on tämän alla, jotta käsin lisäyksille jää varaa
    /// (`DEPLEX_SUBTITLES_AUTO_RESERVE`, oletus 200; ilmaisella tilillä täyttö ei siis koskaan käynnisty).
    pub auto_reserve: u32,
    /// Odotus täyttötyön pyyntöjen välillä (`DEPLEX_SUBTITLES_AUTO_PACE_MS`, oletus 700 ms: alle 5 pyyntöä sekunnissa).
    pub auto_pace_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoMode {
    Off,
    Dry,
    On,
}

/// Matrix-ilmoitukset (beta.21, päätös 31.10.2026: MX1 = A, MX2 = a). Median oma bottitunnus lähettää
/// toivojalle viestin hylkäyksestä ja kirjastoon tulosta salaamattomaan huoneeseen, jossa on vain
/// botti ja tilin omistaja.
#[derive(Clone)]
pub struct MatrixConfig {
    /// Homeserverin asiakasrajapinta, esim. `https://matrix.example.org`.
    pub url: Url,
    /// Bottitunnuksen pääsytunnus (`DEPLEX_MATRIX_TOKEN_FILE`, MAS:n compat-tunnus).
    pub token: String,
    /// Palvelimen nimi tunnuksissa (`@nimi:<server_name>`), esim. `example.org`.
    pub server_name: String,
}

#[derive(Clone)]
pub struct OidcSettings {
    pub issuer: String,
    pub client_id: String,
    pub client_secret: String,
}

pub struct Config {
    /// Käyttöliittymän ja Jellyfinin metatietojen oletuskieli (`DEPLEX_LANG`: en, fi, se, sv, nb, de, zh; oletus en).
    pub lang: String,
    /// Metatietojen maakoodi (`DEPLEX_METADATA_COUNTRY`; oletus kielen mukaan).
    pub metadata_country: String,
    /// Ytimen kirjoitettava kansio (`DEPLEX_DATA_DIR`, oletus `/data`): itse luodut salaisuudet,
    /// asennusvelhon tila ja kantavedokset päivityksissä.
    pub data_dir: std::path::PathBuf,
    pub public_url: Url,
    /// `DEPLEX_PUBLIC_URL` annettu ympäristössä (lukitsee osoitteen ylläpidossa).
    pub public_url_env: bool,
    /// `DEPLEX_ACCESS`: miten Deplexiin päästään (`home`, `vpn`, `domain`); asentaja kirjoittaa,
    /// velho näyttää vastaavan ohjeen. Ei vaikuta toimintaan. Tuntematon arvo = ei asetettu.
    pub access: Option<String>,
    /// `DEPLEX_LAN_URL` (0.10.1): koneen lähiverkko-osoite asentajalta. Velho ehdottaa sitä, kun osoite olisi
    /// muuten `localhost`, jota perheen muut laitteet eivät tavoita. Vain http(s)-osoite kelpaa.
    pub lan_url: Option<String>,
    pub listen: SocketAddr,
    pub app_name: String,
    /// 0.10.0 `DEPLEX_FEEDBACK_REPO`: GitHub-repo, johon ylläpitäjä voi välittää vian tai idean
    /// (oletus Deplexin oma). Tyhjä = ei välitysnappia (esim. oma haara ilman issueita).
    pub feedback_repo: Option<String>,
    pub static_dir: PathBuf,

    pub db_host: String,
    pub db_port: u16,
    pub db_name: String,
    pub db_user: String,
    pub db_password: String,

    /// OIDC-kirjautuminen on valinnainen (P4 B): `None` = vain paikalliset tilit.
    pub oidc: Option<OidcSettings>,
    pub oidc_scopes: String,
    pub allowed_groups: Vec<String>,
    pub admin_group: String,
    /// Väite, josta OIDC-ryhmät luetaan (`DEPLEX_OIDC_GROUPS_CLAIM`, oletus `groups`; esim. `realm_access.roles`).
    pub oidc_groups_claim: String,

    pub session_key: Vec<u8>,
    pub pin_pepper: Vec<u8>,
    pub session_ttl: Duration,
    pub session_idle: Duration,
    pub owner_idle: Duration,
    /// Laitteen (television) istunto: tyhjäkäynti ja enimmäisikä (päätös 24.10.2026: 30 / 180 vrk).
    pub device_idle: Duration,
    pub device_max_age: Duration,
    /// beta.52 (päätös 9.11.2026, P-KIOSKI4): kioskitelevisioiden yhtäaikaiset antennikanavat (`DEPLEX_KIOSKI_VIRITTIMET`,
    /// oletus 2). Ylen nettilähetykset eivät varaa viritintä.
    pub kioski_virittimet: usize,
    /// beta.52 (P-KIOSKI5): kioskitelevisiolla koodilla kirjautuneen vieraan istunnon tyhjäkäynti (oletus 2 h).
    pub kioski_vieras_idle: Duration,

    pub jellyfin_url: Url,
    pub jellyfin_admin_user: String,
    pub jellyfin_admin_password: String,
    pub jellyfin_libraries: Vec<LibrarySpec>,
    pub jellyfin_hwaccel: String,
    pub jellyfin_metadata_path: Option<String>,

    pub modules: Vec<ModuleSpec>,
    /// Kotiverkko ja mesh (`DEPLEX_HOME_NETWORKS`): näistä tulevat pyynnöt näkevät
    /// `koti`-moduulit linkkeinä. Osoite luetaan Traefikin `X-Real-Ip`-otsakkeesta.
    pub home_networks: Vec<IpNet>,
    /// beta.43.2 (T4): `DEPLEX_PROXY_HOST` = sen kontin nimi, jonka lähettämään `X-Real-Ip`-otsakkeeseen luotetaan
    /// (esim. `traefik`). Muilta vertaisilta otsake poistetaan ja tilalle kirjoitetaan yhteyden oma osoite,
    /// jotta samassa Docker-verkossa oleva toinen kontti ei voi esiintyä kotiverkon laitteena. Tyhjä = ei luoteta
    /// kehenkään: otsakkeet korvataan yhteyden omalla osoitteella.
    pub proxy_host: Option<String>,
    pub livetv: LiveTvConfig,
    pub cast_devices: Vec<CastDevice>,
    /// beta.23: ketkä saavat toistaa Media TV -sovellukseen television oman tilin lisäksi
    /// (`DEPLEX_TV_CAST_ACCESS`, sama muoto kuin televisioiden käyttäjät; oletus `yllapitaja`).
    pub tv_cast_access: CastAccess,
    /// beta.25: TV-sovelluksen jakelukansio (`DEPLEX_TV_JAKELU`; `media-tv.apk` + `media-tv.json`). Tyhjä = pois.
    pub tv_jakelu: Option<std::path::PathBuf>,
    /// beta.26: osoitepalvelu (`DEPLEX_OSOITEPALVELU`, esim. `https://osoite.example.org/v1/osoite`) ja sen
    /// HMAC-avain (`DEPLEX_OSOITE_AVAIN_FILE`, 64 heksamerkkiä). Puuttuu = mesh-laitteiden cast vain kuten ennen.
    pub osoitepalvelu: Option<Url>,
    pub osoite_avain: Option<String>,
    pub seerr: Option<SeerrConfig>,
    /// 1.6: Sonarr media-arr-sillan kautta (`DEPLEX_SONARR_URL`, esim. `http://media-arr-silta:8989`): sarjan
    /// puuttuvat jaksot ja niiden haku. Silta lisää API-avaimen; ydin ei saa sitä. Puuttuu = ominaisuus pois.
    pub sonarr: Option<Url>,
    pub romm: Option<RommConfig>,
    /// 1.10: Kuvat-osio Immichistä. `None` = pois.
    pub immich: Option<ImmichConfig>,
    /// 1.8 (päätös 5.12.2026, P-RADIO1 = B): Radiopaja-moottori kappaletoiveille. `None` = pois.
    pub radio: Option<RadioConfig>,
    /// beta.46: mainoskatkojen kansio (`DEPLEX_MAINOKSET`, deplex-adbreaks-kontin `.edl`-tulokset, vain luku). Tyhjä = pois.
    pub mainokset: Option<std::path::PathBuf>,
    /// 0.28.0: matkaversioiden kansio (`DEPLEX_MATKA`), jaettu deplex-matka-kontin kanssa. `None` = pois.
    pub matka: Option<std::path::PathBuf>,
    /// 0.28.0: matkaversioiden yhteiskoko enintään (`DEPLEX_MATKA_RAJA_GT`, oletus 200 Gt), tavuina.
    pub matka_raja: u64,
    /// 0.28.0: käyttämätön versio poistetaan päivien jälkeen (`DEPLEX_MATKA_PAIVAT`, oletus 60).
    pub matka_paivat: u32,
    /// beta.48: omien alkuteemavideoiden kansio (`DEPLEX_ALKUTEEMAT`, ydin kirjoittaa latauksessa). Tyhjä = vain
    /// valmis Media-tunnus ja tiedotekortit.
    pub alkuteemat: Option<std::path::PathBuf>,
    /// beta.48: katselukerta (`DEPLEX_ALKUTEEMA_IKKUNA_S`, oletus 3 h): saman elokuvan tai sarjan alkuteema näytetään
    /// profiilille enintään kerran tänä aikana.
    pub alkuteema_ikkuna: std::time::Duration,
    /// beta.49 (P-TRICKPLAY A, päätös 8.11.2026): aikajanan esikatselukuvat (`DEPLEX_TRICKPLAY`, oletus 1). Päällä ydin
    /// ottaa ne käyttöön video- ja sarjakirjastoissa ja ajastaa Jellyfinin yöajon; `0` = pois myös Jellyfinistä (paluu).
    pub trickplay: bool,
    pub matrix: Option<MatrixConfig>,
    /// 0.8.0: valmis reuna (Traefik + CrowdSec, `deploy/compose.edge.yaml`) ylläpidon suojauskorttiin. `None` = ei reunaa.
    pub edge: Option<EdgeConfig>,
    /// beta.39: tekstitysten haku ja lisäys. `None` = pois.
    pub subtitles: Option<SubtitlesConfig>,
    pub dev_mode: bool,
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("public_url", &self.public_url.as_str())
            .field("listen", &self.listen)
            .field("app_name", &self.app_name)
            .field("static_dir", &self.static_dir)
            .field("db", &format!("{}@{}:{}/{}", self.db_user, self.db_host, self.db_port, self.db_name))
            .field("oidc_issuer", &self.oidc.as_ref().map(|o| o.issuer.as_str()))
            .field("oidc_client_id", &self.oidc.as_ref().map(|o| o.client_id.as_str()))
            .field("allowed_groups", &self.allowed_groups)
            .field("admin_group", &self.admin_group)
            .field("jellyfin_url", &self.jellyfin_url.as_str())
            .field("jellyfin_libraries", &self.jellyfin_libraries)
            .field("jellyfin_hwaccel", &self.jellyfin_hwaccel)
            .field("modules", &self.modules)
            .field("home_networks", &self.home_networks.iter().map(ToString::to_string).collect::<Vec<_>>())
            .field("livetv", &self.livetv)
            .field("cast_devices", &self.cast_devices)
            .field("tv_cast_access", &self.tv_cast_access)
            .field("tv_jakelu", &self.tv_jakelu)
            .field("osoitepalvelu", &self.osoitepalvelu.as_ref().map(Url::as_str))
            .field("device_idle_days", &(self.device_idle.as_secs() / 86400))
            .field("device_max_days", &(self.device_max_age.as_secs() / 86400))
            .field("kioski_virittimet", &self.kioski_virittimet)
            .field("kioski_vieras_idle_min", &(self.kioski_vieras_idle.as_secs() / 60))
            .field("romm", &self.romm.as_ref().map(|r| r.url.to_string()))
            .field("immich", &self.immich.as_ref().map(|r| r.url.to_string()))
            .field("radio", &self.radio.as_ref().map(|r| r.url.to_string()))
            .field("mainokset", &self.mainokset)
            .field("matka", &self.matka)
            .field("alkuteemat", &self.alkuteemat)
            .field("alkuteema_ikkuna", &self.alkuteema_ikkuna)
            .field("trickplay", &self.trickplay)
            .field("seerr", &self.seerr.as_ref().map(|s| format!("{} toiveet käyttäjänä {}, ylläpitäjä {:?}", s.url, s.wish_user, s.admin_user)))
            .field("sonarr", &self.sonarr.as_ref().map(Url::as_str))
            .field("matrix", &self.matrix.as_ref().map(|m| format!("{} palvelimella {}", m.url, m.server_name)))
            .field(
                "subtitles",
                &self.subtitles.as_ref().map(|t| format!("{} tilillä {}, {}/profiili, {}/vrk, täyttö {:?}", t.url, t.username, t.per_profile_day, t.per_day, t.auto)),
            )
            .field("dev_mode", &self.dev_mode)
            .finish_non_exhaustive()
    }
}

/// Lukee ympäristömuuttujan `DEPLEX_*`. Vanha nimi `MEDIA_*` (media-alusta ≤ 0.1) hyväksytään
/// yhden pääversion ajan varoituksella, jotta vanha asennus käynnistyy ennen muuttujien uudelleennimeämistä.
pub fn env(name: &str) -> Option<String> {
    let read = |n: &str| std::env::var(n).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    if let Some(v) = read(name) {
        return Some(v);
    }
    let legacy = name.strip_prefix("DEPLEX_").map(|rest| format!("MEDIA_{rest}"))?;
    let v = read(&legacy)?;
    warn_legacy_once(&legacy, name);
    Some(v)
}

fn warn_legacy_once(legacy: &str, name: &str) {
    use std::sync::{Mutex, OnceLock};
    static SEEN: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    let mut seen = SEEN.get_or_init(|| Mutex::new(Default::default())).lock().expect("lukko");
    if seen.insert(legacy.to_string()) {
        tracing::warn!("ympäristömuuttuja {legacy} on vanhentunut: käytä nimeä {name} (vanha nimi poistuu versiossa 2.0)");
    }
}

fn env_or(name: &str, default: &str) -> String {
    env(name).unwrap_or_else(|| default.to_string())
}

fn require(name: &str) -> Result<String> {
    env(name).ok_or_else(|| anyhow!("ympäristömuuttuja {name} puuttuu"))
}

/// Lukee salaisuuden: ensisijaisesti tiedostosta `<NAME>_FILE`, toissijaisesti muuttujasta `<NAME>`
/// (Portainerin lomake antaa arvot muuttujina; tiedosto on silti suositus, koska muuttuja näkyy
/// `docker inspect`-tulosteessa).
fn secret(name: &str, _dev_mode: bool) -> Result<String> {
    match secret_opt(name)? {
        Some(v) => Ok(v),
        None => bail!("salaisuus puuttuu: aseta {name}_FILE (tiedosto) tai {name}"),
    }
}

fn secret_opt(name: &str) -> Result<Option<String>> {
    let file_var = format!("{name}_FILE");
    if let Some(path) = env(&file_var) {
        let raw = std::fs::read_to_string(&path)
            .with_context(|| format!("salaisuustiedostoa {file_var} ei voitu lukea"))?;
        let value = raw.trim().to_string();
        if value.is_empty() {
            bail!("salaisuustiedosto {file_var} on tyhjä");
        }
        return Ok(Some(value));
    }
    Ok(env(name))
}

/// Salaisuus, jonka ydin luo itse, jos asentaja ei anna sitä: `<DATA_DIR>/secrets/<nimi>`
/// (64 heksamerkkiä, oikeudet 0600). Näin Portainer-asennus ei vaadi yhtään salaisuustiedostoa:
/// vain tietokannan salasana tulee asentajalta. Kansio on compose-levy `deplex-data`.
fn secret_or_generate(name: &str, dev_mode: bool, data_dir: &std::path::Path) -> Result<String> {
    if let Some(v) = secret_opt(name)? {
        return Ok(v);
    }
    let file = data_dir.join("secrets").join(name.trim_start_matches("DEPLEX_").to_ascii_lowercase());
    if let Ok(raw) = std::fs::read_to_string(&file) {
        let v = raw.trim().to_string();
        if !v.is_empty() {
            return Ok(v);
        }
    }
    let _ = dev_mode;
    let mut bytes = [0u8; 32];
    use rand::RngCore;
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    let value: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    std::fs::create_dir_all(file.parent().expect("secrets-kansio"))
        .with_context(|| format!("{name}: kansiota {} ei voitu luoda — anna salaisuus itse tai liitä kirjoitettava levy DEPLEX_DATA_DIR:iin", data_dir.display()))?;
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&file)
            .with_context(|| format!("{name}: tiedostoa {} ei voitu luoda", file.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        f.write_all(value.as_bytes())?;
    }
    tracing::info!(tiedosto = %file.display(), "{name} luotiin automaattisesti");
    Ok(value)
}

/// `DEPLEX_OSOITEPALVELU` puuttuu = pois. Jos osoite on annettu, avain on pakollinen.
fn parse_osoitepalvelu(dev_mode: bool) -> Result<(Option<Url>, Option<String>)> {
    let Some(raw) = env("DEPLEX_OSOITEPALVELU") else {
        return Ok((None, None));
    };
    let url = Url::parse(&raw).context("DEPLEX_OSOITEPALVELU")?;
    if url.host_str().is_none() || !(url.scheme() == "https" || (dev_mode && url.scheme() == "http")) {
        bail!("DEPLEX_OSOITEPALVELU: https-osoite, esim. https://osoite.example.org/v1/osoite");
    }
    Ok((Some(url), Some(secret("DEPLEX_OSOITE_AVAIN", dev_mode)?)))
}

/// Valmiin reunan tiedot suojauskorttiin (0.8.0, vain luku).
#[derive(Clone)]
pub struct EdgeConfig {
    /// Julkinen verkkotunnus, jolle varmenne on (`DEPLEX_EDGE_HOST`).
    pub host: String,
    /// Reunan https-portti sisäverkossa (`DEPLEX_EDGE_TLS`, oletus `deplex-edge:8443`).
    pub tls: String,
    /// CrowdSecin paikallinen rajapinta (`DEPLEX_EDGE_CROWDSEC_URL`).
    pub crowdsec_url: Url,
    /// Deplexin oma bouncer-avain: voi vain lukea estot (`DEPLEX_EDGE_CROWDSEC_KEY`).
    pub crowdsec_key: String,
}

impl fmt::Debug for EdgeConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EdgeConfig").field("host", &self.host).field("tls", &self.tls).field("crowdsec_url", &self.crowdsec_url.as_str()).finish_non_exhaustive()
    }
}

/// `DEPLEX_EDGE_HOST` puuttuu = ei valmista reunaa. Muuten CrowdSecin osoite ja avain ovat pakollisia.
fn parse_edge() -> Result<Option<EdgeConfig>> {
    let Some(host) = env("DEPLEX_EDGE_HOST") else {
        return Ok(None);
    };
    let host = host.to_ascii_lowercase();
    if host.split('.').count() < 2 || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') {
        bail!("DEPLEX_EDGE_HOST: verkkotunnus, esim. media.example.org");
    }
    let tls = env("DEPLEX_EDGE_TLS").unwrap_or_else(|| "deplex-edge:8443".into());
    if !tls.rsplit_once(':').is_some_and(|(h, p)| !h.is_empty() && p.parse::<u16>().is_ok()) {
        bail!("DEPLEX_EDGE_TLS: nimi:portti, esim. deplex-edge:8443");
    }
    let crowdsec_url = Url::parse(&require("DEPLEX_EDGE_CROWDSEC_URL")?).context("DEPLEX_EDGE_CROWDSEC_URL")?;
    if !matches!(crowdsec_url.scheme(), "http" | "https") {
        bail!("DEPLEX_EDGE_CROWDSEC_URL: http(s)-osoite");
    }
    let crowdsec_key = require("DEPLEX_EDGE_CROWDSEC_KEY")?;
    Ok(Some(EdgeConfig { host, tls, crowdsec_url, crowdsec_key }))
}

/// `DEPLEX_MATRIX_URL` puuttuu = Matrix-ilmoitukset pois. Jos osoite on annettu, pääsytunnus ja
/// palvelimen nimi ovat pakollisia.
fn parse_matrix(dev_mode: bool) -> Result<Option<MatrixConfig>> {
    let Some(raw) = env("DEPLEX_MATRIX_URL") else {
        return Ok(None);
    };
    let url = Url::parse(raw.trim_end_matches('/')).context("DEPLEX_MATRIX_URL")?;
    if url.host_str().is_none() || !(url.scheme() == "https" || (dev_mode && url.scheme() == "http")) {
        bail!("DEPLEX_MATRIX_URL: https-osoite, esim. https://matrix.example.org");
    }
    let server_name = require("DEPLEX_MATRIX_SERVER_NAME")?;
    if !server_name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':')) {
        bail!("DEPLEX_MATRIX_SERVER_NAME: palvelimen nimi, esim. example.org");
    }
    Ok(Some(MatrixConfig { url, token: secret("DEPLEX_MATRIX_TOKEN", dev_mode)?, server_name }))
}

/// Tunnus (`DEPLEX_OPENSUBTITLES_USERNAME_FILE`; kehityksessä myös `DEPLEX_OPENSUBTITLES_USERNAME`) puuttuu =
/// tekstitysten haku pois. Jos tunnus on annettu, API-avain ja salasana ovat pakollisia (`…_FILE`).
/// Osoite on oletuksena OpenSubtitlesin oma; muu vain kehityksessä.
fn parse_subtitles(dev_mode: bool) -> Result<Option<SubtitlesConfig>> {
    if env("DEPLEX_OPENSUBTITLES_USERNAME_FILE").is_none() && env("DEPLEX_OPENSUBTITLES_USERNAME").is_none() {
        return Ok(None);
    }
    let username = secret("DEPLEX_OPENSUBTITLES_USERNAME", dev_mode)?;
    let password = secret("DEPLEX_OPENSUBTITLES_PASSWORD", dev_mode)?;
    let api_key = secret("DEPLEX_OPENSUBTITLES_API_KEY", dev_mode)?;
    subtitles_config(username, password, api_key, dev_mode).map(Some)
}

/// OpenSubtitles-asetukset tunnuksista; rajat ja muut valinnat ympäristöstä (oletukset). Käyttää myös ylläpito
/// (Deplex 0.3), kun tunnukset on tallennettu kantaan.
pub fn subtitles_config(username: String, password: String, api_key: String, dev_mode: bool) -> Result<SubtitlesConfig> {
    let url = Url::parse(env_or("DEPLEX_OPENSUBTITLES_URL", "https://api.opensubtitles.com/api/v1").trim_end_matches('/'))
        .context("DEPLEX_OPENSUBTITLES_URL")?;
    if url.host_str().is_none() || !(url.scheme() == "https" || (dev_mode && url.scheme() == "http")) {
        bail!("DEPLEX_OPENSUBTITLES_URL: https-osoite (http vain kehitystilassa)");
    }
    let limit = |name: &str, default: u32| -> Result<u32> {
        match env(name) {
            None => Ok(default),
            Some(v) => v.parse::<u32>().ok().filter(|n| (1..=1000).contains(n)).ok_or_else(|| anyhow!("{name}: luku 1–1000")),
        }
    };
    Ok(SubtitlesConfig {
        url,
        api_key,
        username,
        password,
        per_profile_day: limit("DEPLEX_SUBTITLES_PER_PROFILE", 5)?,
        per_day: limit("DEPLEX_SUBTITLES_PER_DAY", 15)?,
        dev: dev_mode,
        auto: match env("DEPLEX_SUBTITLES_AUTO").as_deref().map(str::to_ascii_lowercase).as_deref() {
            None | Some("off") => AutoMode::Off,
            Some("dry") => AutoMode::Dry,
            Some("on") => AutoMode::On,
            Some(_) => bail!("DEPLEX_SUBTITLES_AUTO: off, dry tai on"),
        },
        auto_per_day: limit("DEPLEX_SUBTITLES_AUTO_PER_DAY", 100)?,
        auto_reserve: match env("DEPLEX_SUBTITLES_AUTO_RESERVE") {
            None => 200,
            Some(v) => v.parse::<u32>().ok().filter(|n| *n <= 100_000).ok_or_else(|| anyhow!("DEPLEX_SUBTITLES_AUTO_RESERVE: luku 0–100000"))?,
        },
        auto_pace_ms: match env("DEPLEX_SUBTITLES_AUTO_PACE_MS") {
            None => 700,
            Some(v) => v.parse::<u64>().ok().filter(|n| *n <= 60_000).ok_or_else(|| anyhow!("DEPLEX_SUBTITLES_AUTO_PACE_MS: luku 0–60000"))?,
        },
    })
}

/// `DEPLEX_ROMM_URL` puuttuu = pelirivit pois. Jos osoite on annettu, avain on pakollinen.
fn parse_romm(dev_mode: bool) -> Result<Option<RommConfig>> {
    let Some(raw) = env("DEPLEX_ROMM_URL") else {
        return Ok(None);
    };
    let public = env("DEPLEX_ROMM_PUBLIC_URL");
    let token = secret("DEPLEX_ROMM_TOKEN", dev_mode)?;
    romm_config(&raw, public.as_deref(), token, dev_mode).map(Some)
}

/// RomM-asetus osista: ympäristöstä (`DEPLEX_ROMM_*`) tai ylläpidon kortista (Asetukset → Liitännäiset, 0.3.1).
/// Selaimen osoitteen pitää olla https (peli avautuu siitä): joko `public` tai, sen puuttuessa, `url`.
pub fn romm_config(url: &str, public: Option<&str>, token: String, dev_mode: bool) -> Result<RommConfig> {
    let url = Url::parse(url.trim().trim_end_matches('/')).context("RomM:n osoite")?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        bail!("RomM:n osoite: http(s)-osoite, esim. http://romm:8080");
    }
    let public_url = match public.map(str::trim).filter(|v| !v.is_empty()) {
        None => None,
        Some(v) => {
            let u = Url::parse(v.trim_end_matches('/')).context("RomM:n selainosoite")?;
            if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
                bail!("RomM:n selainosoite: http(s)-osoite");
            }
            if u.scheme() != "https" && !dev_mode {
                bail!("RomM:n selainosoitteen pitää olla https-osoite (peli avautuu siitä selaimessa)");
            }
            Some(u)
        }
    };
    if public_url.is_none() && url.scheme() != "https" && !dev_mode {
        bail!("RomM:n osoitteen pitää olla https-osoite, tai anna erikseen selaimen https-osoite");
    }
    if token.trim().is_empty() {
        bail!("RomM:n API-tunnus puuttuu");
    }
    Ok(RommConfig { url, public_url, token: token.trim().to_string() })
}

/// `DEPLEX_IMMICH_URL` puuttuu = Kuvat-osio pois (Deplex 0.20: voidaan asettaa myös ylläpidossa).
/// `DEPLEX_IMMICH_PUBLIC_URL` oletuksena sama.
fn parse_immich(_dev_mode: bool) -> Result<Option<ImmichConfig>> {
    let Some(raw) = env("DEPLEX_IMMICH_URL") else {
        return Ok(None);
    };
    immich_config(&raw, env("DEPLEX_IMMICH_PUBLIC_URL").as_deref()).map(Some)
}

/// Immichin osoitteet (ympäristöstä tai ylläpidosta). Selaimen osoite saa olla http (kotiverkon Immich):
/// sitä käytetään vain *Avaa Immichissä* -linkkiin ja avaimen luontiohjeeseen.
pub fn immich_config(url: &str, julkinen: Option<&str>) -> Result<ImmichConfig> {
    let url = Url::parse(url.trim().trim_end_matches('/')).context("Immichin osoite")?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        bail!("Immichin osoite: http(s)-osoite, esim. http://immich-server:2283");
    }
    let julkinen = match julkinen.map(str::trim).filter(|j| !j.is_empty()) {
        Some(j) => Url::parse(j.trim_end_matches('/')).context("Immichin selainosoite")?,
        None => url.clone(),
    };
    if !matches!(julkinen.scheme(), "http" | "https") || julkinen.host_str().is_none() {
        bail!("Immichin selainosoite: http(s)-osoite");
    }
    Ok(ImmichConfig { url, julkinen })
}

/// `DEPLEX_RADIO_URL` puuttuu = kappaletoiveet pois. Jos osoite on annettu, avain on pakollinen.
fn parse_radio(dev_mode: bool) -> Result<Option<RadioConfig>> {
    let Some(raw) = env("DEPLEX_RADIO_URL") else {
        return Ok(None);
    };
    let url = Url::parse(raw.trim_end_matches('/')).context("DEPLEX_RADIO_URL")?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        bail!("DEPLEX_RADIO_URL: http(s)-osoite, esim. http://media-radio:8790");
    }
    let key = secret("DEPLEX_RADIO_KEY", dev_mode)?;
    if key.chars().count() < 16 || key.chars().any(char::is_control) {
        bail!("DEPLEX_RADIO_KEY: vähintään 16 merkkiä, ei ohjausmerkkejä");
    }
    Ok(Some(RadioConfig { url, key }))
}

/// `DEPLEX_SONARR_URL` puuttuu = puuttuvien jaksojen näyttö ja pyytäminen pois.
fn parse_sonarr() -> Result<Option<Url>> {
    let Some(raw) = env("DEPLEX_SONARR_URL") else {
        return Ok(None);
    };
    let url = Url::parse(raw.trim_end_matches('/')).context("DEPLEX_SONARR_URL")?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        bail!("DEPLEX_SONARR_URL: http(s)-osoite, esim. http://media-arr-silta:8989");
    }
    Ok(Some(url))
}

/// `DEPLEX_SEERR_URL` puuttuu = toiveet ja Seerrin trailerit pois. Jos osoite on annettu,
/// API-avain ja toivekäyttäjä ovat pakollisia.
fn parse_seerr(dev_mode: bool) -> Result<Option<SeerrConfig>> {
    let Some(raw) = env("DEPLEX_SEERR_URL") else {
        return Ok(None);
    };
    let url = Url::parse(raw.trim_end_matches('/')).context("DEPLEX_SEERR_URL")?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        bail!("DEPLEX_SEERR_URL: http(s)-osoite, esim. http://overseerr:5055");
    }
    let wish_user: u32 = require("DEPLEX_SEERR_WISH_USER")?
        .parse()
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| anyhow!("DEPLEX_SEERR_WISH_USER: Seerr-käyttäjän numero (vain toiveoikeus)"))?;
    let admin_user = match env("DEPLEX_SEERR_ADMIN_USER") {
        None => None,
        Some(v) => Some(
            v.parse::<u32>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| anyhow!("DEPLEX_SEERR_ADMIN_USER: Seerr-käyttäjän numero"))?,
        ),
    };
    let public_url = match env("DEPLEX_SEERR_PUBLIC_URL") {
        None => None,
        Some(v) => {
            let u = Url::parse(v.trim_end_matches('/')).context("DEPLEX_SEERR_PUBLIC_URL")?;
            if u.scheme() != "https" && !dev_mode {
                bail!("DEPLEX_SEERR_PUBLIC_URL:n pitää olla https-osoite");
            }
            Some(u)
        }
    };
    let images = seerr_images()?;
    Ok(Some(SeerrConfig { url, api_key: secret("DEPLEX_SEERR_API_KEY", dev_mode)?, wish_user, admin_user, public_url, images }))
}

/// Avaimet annetaan 64 heksamerkkinä (`openssl rand -hex 32`). Muuten
/// hyväksytään vähintään 32 tavun merkkijono sellaisenaan.
fn key_bytes(name: &str, value: &str) -> Result<Vec<u8>> {
    let is_hex = value.len() >= 64 && value.len() % 2 == 0 && value.bytes().all(|b| b.is_ascii_hexdigit());
    if is_hex {
        let bytes = (0..value.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&value[i..i + 2], 16))
            .collect::<std::result::Result<Vec<u8>, _>>()
            .with_context(|| format!("{name}: virheellinen heksa"))?;
        return Ok(bytes);
    }
    if value.len() < 32 {
        bail!("{name}: avain on liian lyhyt (vähintään 32 tavua tai 64 heksamerkkiä)");
    }
    Ok(value.as_bytes().to_vec())
}

fn parse_libraries(spec: &str) -> Result<Vec<LibrarySpec>> {
    let mut out = Vec::new();
    for part in spec.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let fields: Vec<&str> = part.split('|').map(str::trim).collect();
        if fields.len() != 3 {
            bail!("DEPLEX_JELLYFIN_LIBRARIES: odotettiin nimi|tyyppi|polut, saatiin {part:?}");
        }
        let collection_type = fields[1].to_string();
        if !matches!(collection_type.as_str(), "movies" | "tvshows" | "music" | "homevideos" | "mixed") {
            bail!("DEPLEX_JELLYFIN_LIBRARIES: tuntematon kirjastotyyppi {collection_type:?}");
        }
        let paths: Vec<String> = fields[2]
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(String::from)
            .collect();
        if paths.is_empty() || paths.iter().any(|p| !p.starts_with('/')) {
            bail!("DEPLEX_JELLYFIN_LIBRARIES: kirjaston {:?} polkujen pitää olla absoluuttisia", fields[0]);
        }
        out.push(LibrarySpec { name: fields[0].to_string(), collection_type, paths, offline: false });
    }
    Ok(out)
}

fn parse_modules(spec: &str) -> Result<Vec<ModuleSpec>> {
    let mut out = Vec::new();
    for part in spec.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let all: Vec<&str> = part.split('|').map(str::trim).collect();
        // Kentät 1–6 ovat paikkasidonnaisia; sen jälkeen `avain=arvo`-lisäkentät (tyyppi=, avain_file=).
        let (fields, extras): (Vec<&str>, Vec<&str>) = all.iter().enumerate().fold((vec![], vec![]), |(mut f, mut e), (i, x)| {
            if i < 6 && !(i >= 4 && x.contains('=')) { f.push(x) } else { e.push(x) }
            (f, e)
        });
        if !(4..=6).contains(&fields.len()) {
            bail!("DEPLEX_MODULES: odotettiin tunniste|nimi|osoite|terveysosoite[|näkyvyys[|koti[:viesti]]][|tyyppi=…][|avain_file=…], saatiin {part:?}");
        }
        let mut kind = "linkki".to_string();
        let mut key_file = None;
        for x in extras {
            match x.split_once('=') {
                Some(("tyyppi", v)) if MODULE_KINDS.contains(&v.trim()) => kind = v.trim().to_string(),
                Some(("tyyppi", v)) => bail!("DEPLEX_MODULES: tyyppi {v:?}, odotettiin jokin: {}", MODULE_KINDS.join(", ")),
                Some(("avain_file", v)) if !v.trim().is_empty() => key_file = Some(v.trim().to_string()),
                _ => bail!("DEPLEX_MODULES: tuntematon lisäkenttä {x:?} (sallitut: tyyppi=…, avain_file=…)"),
            }
        }
        if fields[0].is_empty() || !fields[0].bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
            bail!("DEPLEX_MODULES: tunniste {:?}: vain pieniä kirjaimia a–z, numeroita ja viivoja", fields[0]);
        }
        Url::parse(fields[2]).with_context(|| format!("DEPLEX_MODULES: virheellinen osoite {:?}", fields[2]))?;
        Url::parse(fields[3]).with_context(|| format!("DEPLEX_MODULES: virheellinen terveysosoite {:?}", fields[3]))?;
        let visibility = match fields.get(4).copied().unwrap_or("kaikki") {
            "kaikki" => Visibility::Kaikki,
            "paaprofiili" => Visibility::Paaprofiili,
            "aikuiset" => Visibility::Aikuiset,
            other => bail!("DEPLEX_MODULES: näkyvyys {other:?}, odotettiin kaikki, aikuiset tai paaprofiili"),
        };
        let (home_only, away_message) = match fields.get(5).copied().unwrap_or("") {
            "" => (false, None),
            "koti" => (true, None),
            other => match other.strip_prefix("koti:").map(str::trim) {
                Some(msg) if !msg.is_empty() && msg.chars().count() <= 200 => (true, Some(msg.to_string())),
                Some(_) => bail!("DEPLEX_MODULES: koti-viesti 1–200 merkkiä"),
                None => bail!("DEPLEX_MODULES: kuudes kenttä {other:?}, odotettiin koti tai koti:viesti"),
            },
        };
        if out.iter().any(|m: &ModuleSpec| m.id == fields[0]) {
            bail!("DEPLEX_MODULES: tunniste {:?} on kahdesti", fields[0]);
        }
        out.push(ModuleSpec {
            id: fields[0].to_string(),
            label: fields[1].to_string(),
            public_url: fields[2].to_string(),
            health_url: fields[3].to_string(),
            visibility,
            home_only,
            away_message,
            kind,
            key_file,
            key: None,
            icon: None,
            color: None,
            description: None,
            profiles: Vec::new(),
            editable: false,
        });
    }
    Ok(out)
}

/// Lukee liitännäisten API-avaimet (`avain_file=` ensin, sitten `DEPLEX_MODULE_KEY_<TUNNISTE>`).
fn resolve_module_keys(modules: &mut [ModuleSpec]) -> Result<()> {
    for m in modules {
        m.key = match &m.key_file {
            Some(path) => {
                let raw = std::fs::read_to_string(path)
                    .with_context(|| format!("DEPLEX_MODULES {}: avaintiedostoa {path} ei voitu lukea", m.id))?;
                let v = raw.trim().to_string();
                if v.is_empty() {
                    bail!("DEPLEX_MODULES {}: avaintiedosto {path} on tyhjä", m.id);
                }
                Some(ApiKey(v))
            }
            None => secret_opt(&module_key_var(&m.id))?.map(|v| ApiKey(v.trim().to_string())).filter(|k| !k.0.is_empty()),
        };
    }
    Ok(())
}

/// `DEPLEX_FEEDBACK_REPO`: puuttuu = Deplexin oma repo; tyhjä = ei välitystä; muuten `https://github.com/<omistaja>/<repo>`.
pub fn parse_feedback_repo(raw: Option<&str>) -> Option<String> {
    const OLETUS: &str = "https://github.com/nrahkko/deplex";
    let Some(v) = raw else { return Some(OLETUS.to_string()) };
    let v = v.trim().trim_end_matches('/');
    if v.is_empty() {
        return None;
    }
    let polku = v.strip_prefix("https://github.com/")?;
    let osat: Vec<&str> = polku.split('/').collect();
    let ok = osat.len() == 2
        && osat.iter().all(|o| !o.is_empty() && o.len() <= 100 && o.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)));
    if ok {
        Some(v.to_string())
    } else {
        tracing::warn!("DEPLEX_FEEDBACK_REPO ei ole muotoa https://github.com/<omistaja>/<repo>; välitys pois");
        None
    }
}

/// `DEPLEX_ACCESS`: vain tunnetut tasot kelpaavat, muuten `None` (velho ei esivalitse mitään).
fn parse_access(v: Option<&str>) -> Option<String> {
    let v = v?.trim().to_ascii_lowercase();
    matches!(v.as_str(), "home" | "vpn" | "domain").then_some(v)
}

/// `DEPLEX_LAN_URL`: http(s)-osoite, jossa on isäntä (ei polkua eikä kyselyä); muuten `None`.
fn parse_lan_url(v: Option<&str>) -> Option<String> {
    let u = Url::parse(v?.trim()).ok()?;
    let ok = matches!(u.scheme(), "http" | "https") && u.host_str().is_some_and(|h| !h.is_empty()) && u.query().is_none() && matches!(u.path(), "" | "/");
    ok.then(|| u.as_str().trim_end_matches('/').to_string())
}

/// `DEPLEX_HOME_NETWORKS`: `10.20.0.0/22, 100.64.0.0/10, 172.29.8.1/32` (pilkuin).
/// Pelkkä osoite ilman etuliitettä tarkoittaa yhtä osoitetta.
fn parse_networks(spec: &str) -> Result<Vec<IpNet>> {
    let mut out = Vec::new();
    for n in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (a, p) = n.split_once('/').unwrap_or((n, ""));
        let addr: IpAddr = a.parse().with_context(|| format!("DEPLEX_HOME_NETWORKS: virheellinen osoite {n:?}"))?;
        let max = if addr.is_ipv4() { 32 } else { 128 };
        let prefix: u8 = if p.is_empty() {
            max
        } else {
            p.parse().ok().filter(|v| *v <= max).with_context(|| format!("DEPLEX_HOME_NETWORKS: virheellinen etuliite {n:?}"))?
        };
        out.push(IpNet { addr, prefix });
    }
    Ok(out)
}

pub fn parse_tuners(spec: &str) -> Result<Vec<TunerSpec>> {
    let mut out = Vec::new();
    for part in spec.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let f: Vec<&str> = part.split('|').map(str::trim).collect();
        if !(4..=5).contains(&f.len()) {
            bail!("DEPLEX_LIVETV_TUNERS: odotettiin nimi|tyyppi|osoite|virittimiä[|opas], saatiin {part:?}");
        }
        if f[0].is_empty() || f[0].chars().count() > 60 {
            bail!("DEPLEX_LIVETV_TUNERS: nimi 1–60 merkkiä");
        }
        if !matches!(f[1], "m3u" | "hdhomerun") {
            bail!("DEPLEX_LIVETV_TUNERS: tyyppi m3u tai hdhomerun, saatiin {:?}", f[1]);
        }
        if !(f[2].starts_with('/') || f[2].starts_with("http://") || f[2].starts_with("https://")) {
            bail!("DEPLEX_LIVETV_TUNERS: osoite on absoluuttinen polku tai http(s)-osoite, saatiin {:?}", f[2]);
        }
        let count: u32 = f[3].parse().with_context(|| format!("DEPLEX_LIVETV_TUNERS: virittimiä {:?}", f[3]))?;
        if !(1..=16).contains(&count) {
            bail!("DEPLEX_LIVETV_TUNERS: virittimiä 1–16");
        }
        if out.iter().any(|t: &TunerSpec| t.url == f[2]) {
            bail!("DEPLEX_LIVETV_TUNERS: osoite {:?} on kahdesti", f[2]);
        }
        let guide = match f.get(4).copied().filter(|g| !g.is_empty()) {
            None => None,
            Some(g) if g.starts_with('/') || g.starts_with("http://") || g.starts_with("https://") => Some(g.to_string()),
            Some(g) => bail!("DEPLEX_LIVETV_TUNERS: opas on absoluuttinen polku tai http(s)-osoite, saatiin {g:?}"),
        };
        out.push(TunerSpec { name: f[0].to_string(), kind: f[1].to_string(), url: f[2].to_string(), count, guide });
    }
    Ok(out)
}

fn parse_hosts(spec: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for h in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let ok = h.len() <= 253
            && h.split('.').count() >= 2
            && h.split('.').all(|l| !l.is_empty() && l.len() <= 63 && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
        if !ok {
            bail!("DEPLEX_LIVETV_PASSTHROUGH: virheellinen palvelinnimi {h:?}");
        }
        out.push(h.to_ascii_lowercase());
    }
    Ok(out)
}

/// Omien kanavien estetyt verkkotunnukset oletuksena: julkisen osoitteen kaksi viimeistä
/// osaa (`media.example.org` → `example.org`). Yksiosainen nimi (kehitys: `localhost`) ei estä mitään.
fn default_blocked(public_url: &Url) -> Vec<String> {
    match public_url.host() {
        Some(url::Host::Domain(h)) => {
            let labels: Vec<&str> = h.split('.').collect();
            if labels.len() >= 2 { vec![labels[labels.len() - 2..].join(".").to_ascii_lowercase()] } else { Vec::new() }
        }
        _ => Vec::new(),
    }
}

/// `DEPLEX_LIVETV_FALLBACK`: `1=901, 2=902` (ensisijaisen kanavan numero = varakanavan numero).
/// 1.11.0: `DEPLEX_LIVETV_OMAT_TALLENNUS` = yhtäaikaisten tallennusten määrä (1–8; tyhjä tai 0 = pois).
/// Vaatii suoran TV:n, omat kanavat ja omien kanavien oppaan Jellyfinissä (`DEPLEX_LIVETV_OMAT_OPAS_JELLYFIN`):
/// Jellyfin yhdistää kanavan ohjelmat oppaan avaimesta (`tvg-id`).
fn parse_omat_tallennus(lt: &LiveTvConfig, sisainen_url: &str) -> Result<Option<OmatTallennusConfig>> {
    let n = env_or("DEPLEX_LIVETV_OMAT_TALLENNUS", "0");
    let virittimia: u32 = n.trim().parse().map_err(|_| anyhow!("DEPLEX_LIVETV_OMAT_TALLENNUS: luku 0–8"))?;
    if virittimia == 0 {
        return Ok(None);
    }
    if virittimia > 8 {
        bail!("DEPLEX_LIVETV_OMAT_TALLENNUS: enintään 8 yhtäaikaista tallennusta");
    }
    // Deplex 0.21.0: lisätiedosto (compose.livetv.yaml) kytkee tallennuksen oletuksena; ilman omia kanavia tai
    // niiden opasta tallennus jää pois käynnistystä kaatamatta.
    if !lt.omat {
        tracing::warn!("omien kanavien tallennus pois: omat kanavat eivät ole käytössä (DEPLEX_LIVETV_OMAT=0)");
        return Ok(None);
    }
    if lt.omat_opas.as_ref().and_then(|o| o.jellyfin_polku.as_ref()).is_none() {
        tracing::warn!("omien kanavien tallennus pois: opas puuttuu moottorilta (DEPLEX_LIVETV_OMAT_OPAS_JELLYFIN)");
        return Ok(None);
    }
    // Deplex 0.21.0: oletuksena ytimen osoite Jellyfinin näkökulmasta (DEPLEX_INTERNAL_URL, http://deplex:8080).
    let osoite = Url::parse(env("DEPLEX_LIVETV_OMAT_TALLENNUS_OSOITE").as_deref().unwrap_or(sisainen_url).trim()).context("DEPLEX_LIVETV_OMAT_TALLENNUS_OSOITE")?;
    if !matches!(osoite.scheme(), "http" | "https") || osoite.host_str().is_none() || osoite.path() != "/" || osoite.query().is_some() {
        bail!("DEPLEX_LIVETV_OMAT_TALLENNUS_OSOITE: ytimen osoite ilman polkua, esim. http://deplex:8080");
    }
    if lt.tuners.iter().any(|t| t.url.starts_with(osoite.as_str().trim_end_matches('/'))) {
        bail!("DEPLEX_LIVETV_TUNERS: ytimen oma tallennusviritin lisätään itse, älä lisää sitä listaan");
    }
    let estetyt = parse_hosts(&env_or("DEPLEX_LIVETV_OMAT_TALLENNUS_ESTETYT", "")).context("DEPLEX_LIVETV_OMAT_TALLENNUS_ESTETYT")?;
    Ok(Some(OmatTallennusConfig { virittimia, osoite, estetyt }))
}

fn parse_fallback(spec: &str) -> Result<Vec<(String, String)>> {
    parse_parit("DEPLEX_LIVETV_FALLBACK", spec)
}

/// `DEPLEX_LIVETV_AUTOKATKO`: `kanava=sekunnit, …` (beta.66). Viive 10–120 s: lyhyempi sumentaisi ohjelmaa
/// kanavan omien ohjelmamainosten aikana, pidempi päästäisi suuren osan katkosta näkyviin.
fn parse_autokatko(spec: &str) -> Result<Vec<(String, u32)>> {
    let mut out: Vec<(String, u32)> = Vec::new();
    for part in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Some((k, s)) = part.split_once('=').map(|(k, s)| (k.trim(), s.trim())) else {
            bail!("DEPLEX_LIVETV_AUTOKATKO: odotettiin kanava=sekunnit, saatiin {part:?}");
        };
        if k.is_empty() || k.len() > 6 || !k.bytes().all(|b| b.is_ascii_digit()) {
            bail!("DEPLEX_LIVETV_AUTOKATKO: kanavanumero on numero, saatiin {k:?}");
        }
        let sek: u32 = s.parse().ok().filter(|n| (10..=120).contains(n)).ok_or_else(|| anyhow!("DEPLEX_LIVETV_AUTOKATKO: viive 10–120 s, saatiin {s:?}"))?;
        if out.iter().any(|(e, _)| e == k) {
            bail!("DEPLEX_LIVETV_AUTOKATKO: kanava {k} on listassa kahdesti");
        }
        out.push((k.to_string(), sek));
    }
    Ok(out)
}

/// Kanavaparit `a=b, c=d` (kanavanumerot). Sama muoto varakanaville ja tekstityskanaville (beta.64).
fn parse_parit(nimi: &str, spec: &str) -> Result<Vec<(String, String)>> {
    let number_ok = |n: &str| {
        let (whole, frac) = n.split_once('.').unwrap_or((n, ""));
        (1..=6).contains(&whole.len())
            && whole.bytes().all(|b| b.is_ascii_digit())
            && (n.find('.').is_none() || ((1..=3).contains(&frac.len()) && frac.bytes().all(|b| b.is_ascii_digit())))
    };
    let mut out: Vec<(String, String)> = Vec::new();
    for part in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Some((p, b)) = part.split_once('=').map(|(p, b)| (p.trim(), b.trim())) else {
            bail!("{nimi}: odotettiin kanava=rinnakkaiskanava (numerot), saatiin {part:?}");
        };
        if !number_ok(p) || !number_ok(b) {
            bail!("{nimi}: kanavanumerot muotoa 12 tai 12.1, saatiin {part:?}");
        }
        if p == b {
            bail!("{nimi}: kanava {p} ei voi olla oma parinsa");
        }
        if out.iter().any(|(op, ob)| op == p || ob == b || op == b || ob == p) {
            bail!("{nimi}: kanava {p} tai {b} on jo toisessa parissa");
        }
        out.push((p.to_string(), b.to_string()));
    }
    Ok(out)
}

fn parse_cast_devices(spec: &str) -> Result<Vec<CastDevice>> {
    let mut out = Vec::new();
    for part in spec.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let f: Vec<&str> = part.split('|').map(str::trim).collect();
        if !(3..=4).contains(&f.len()) {
            bail!("DEPLEX_CAST_DEVICES: odotettiin tunniste|nimi|osoite[:portti][|käyttäjät], saatiin {part:?}");
        }
        let access = parse_cast_access(f.get(3).copied().unwrap_or("yllapitaja"))?;
        if f[0].is_empty() || f[0].len() > 32 || !f[0].bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
            bail!("DEPLEX_CAST_DEVICES: tunniste {:?}: vain pieniä kirjaimia a–z, numeroita ja viivoja", f[0]);
        }
        if f[1].is_empty() || f[1].chars().count() > 60 {
            bail!("DEPLEX_CAST_DEVICES: nimi 1–60 merkkiä");
        }
        let (host, port) = match f[2].rsplit_once(':') {
            Some((h, p)) => (h, p.parse::<u16>().with_context(|| format!("DEPLEX_CAST_DEVICES: portti {p:?}"))?),
            None => (f[2], 8009),
        };
        if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') {
            bail!("DEPLEX_CAST_DEVICES: osoite {host:?}");
        }
        if out.iter().any(|d: &CastDevice| d.id == f[0]) {
            bail!("DEPLEX_CAST_DEVICES: tunniste {:?} on kahdesti", f[0]);
        }
        out.push(CastDevice { id: f[0].to_string(), name: f[1].to_string(), host: host.to_string(), port, access });
    }
    Ok(out)
}

fn days(name: &str, default: u64) -> Result<Duration> {
    let v = env_or(name, &default.to_string());
    let d: u64 = v.parse().with_context(|| format!("{name}: odotettiin vuorokausia"))?;
    if d == 0 || d > 3650 {
        bail!("{name}: 1–3650 vuorokautta");
    }
    Ok(Duration::from_secs(d * 24 * 3600))
}

fn minutes(name: &str, default: u64) -> Result<Duration> {
    let v = env_or(name, &default.to_string());
    let m: u64 = v.parse().with_context(|| format!("{name}: odotettiin minuutteja"))?;
    Ok(Duration::from_secs(m * 60))
}

impl Config {
    /// Authentikin ryhmät, joihin asetukset viittaavat (televisioiden `ryhma:`). Kirjautuessa
    /// tilille tallennetaan vain näiden jäsenyys.
    pub fn referenced_groups(&self) -> impl Iterator<Item = &str> {
        self.cast_devices
            .iter()
            .flat_map(|d| d.access.ryhmat())
            .chain(self.tv_cast_access.ryhmat())
            .map(String::as_str)
    }

    pub fn from_env() -> Result<Self> {
        let dev_mode = env("DEPLEX_DEV").as_deref() == Some("1");

        // Deplex 0.3: osoite on valinnainen. Puuttuu = asennusvelho kysyy sen (kanta); siihen asti ydin käyttää
        // pyynnön omaa osoitetta. Ympäristön arvo voittaa ja lukitsee kentän ylläpidossa.
        let public_url_env = env("DEPLEX_PUBLIC_URL").is_some();
        let public_url = Url::parse(&env_or("DEPLEX_PUBLIC_URL", "http://localhost:8080")).context("DEPLEX_PUBLIC_URL")?;
        match public_url.scheme() {
            "https" => {}
            "http" if !public_url_env => {}
            "http" => tracing::warn!(
                "PUBLIC_URL on http-osoite: istuntoevästeet kulkevat salaamatta. Sopii vain kotiverkkoon; \
                 julkiseen verkkoon tarvitaan TLS (käänteisproxy) ja https-osoite."
            ),
            muu => bail!("PUBLIC_URL: osoitteen pitää alkaa https:// (suositus) tai http:// (vain kotiverkko), ei {muu}://"),
        }
        let listen: SocketAddr = env_or("DEPLEX_LISTEN", "0.0.0.0:8080").parse().context("DEPLEX_LISTEN")?;
        let omat_estetyt = match env("DEPLEX_LIVETV_OMAT_ESTETYT") {
            Some(spec) => parse_hosts(&spec).context("DEPLEX_LIVETV_OMAT_ESTETYT")?,
            None => default_blocked(&public_url),
        };

        let oidc = match env("DEPLEX_OIDC_ISSUER") {
            None => {
                tracing::info!("OIDC ei käytössä: kirjautuminen paikallisilla tileillä (DEPLEX_OIDC_ISSUER kytkee OIDC:n)");
                None
            }
            Some(issuer) => {
                if !(issuer.starts_with("https://") || issuer.starts_with("http://")) {
                    bail!("DEPLEX_OIDC_ISSUER: OIDC-palvelimen issuer-osoite, esim. https://auth.example.org/application/o/deplex/ (Authentik) tai https://auth.example.org (Pocket ID, Keycloak realm, Authelia). Loppukauttaviiva saa olla tai puuttua.");
                }
                Some(OidcSettings {
                    issuer,
                    client_id: require("DEPLEX_OIDC_CLIENT_ID")?,
                    client_secret: secret("DEPLEX_OIDC_CLIENT_SECRET", dev_mode)?,
                })
            }
        };

        let data_dir = std::path::PathBuf::from(env_or("DEPLEX_DATA_DIR", "/data"));
        let lang = env_or("DEPLEX_LANG", "en").to_ascii_lowercase();
        if !["en", "fi", "se", "sv", "nb", "de", "zh"].contains(&lang.as_str()) {
            bail!("DEPLEX_LANG: tuetut kielet en, fi, se, sv, nb, de, zh (annettu {lang:?})");
        }
        let metadata_country = env("DEPLEX_METADATA_COUNTRY").map(|c| c.to_ascii_uppercase()).unwrap_or_else(|| {
            match lang.as_str() { "fi" | "se" => "FI", "sv" => "SE", "nb" => "NO", "de" => "DE", "zh" => "CN", _ => "US" }.to_string()
        });
        let session_key = key_bytes("DEPLEX_SESSION_KEY", &secret_or_generate("DEPLEX_SESSION_KEY", dev_mode, &data_dir)?)?;
        let pin_pepper = key_bytes("DEPLEX_PIN_PEPPER", &secret_or_generate("DEPLEX_PIN_PEPPER", dev_mode, &data_dir)?)?;

        let jellyfin_hwaccel = env_or("DEPLEX_JELLYFIN_HWACCEL", "none");
        if !matches!(jellyfin_hwaccel.as_str(), "none" | "nvenc" | "qsv" | "vaapi") {
            bail!("DEPLEX_JELLYFIN_HWACCEL: none, nvenc, qsv tai vaapi");
        }

        let mut modules = parse_modules(&env_or("DEPLEX_MODULES", ""))?;
        resolve_module_keys(&mut modules)?;
        let osoite = parse_osoitepalvelu(dev_mode)?;
        let home_networks = parse_networks(&env_or("DEPLEX_HOME_NETWORKS", ""))?;
        if home_networks.is_empty() {
            if let Some(m) = modules.iter().find(|m| m.home_only) {
                bail!("DEPLEX_MODULES: moduuli {:?} on merkitty koti, mutta DEPLEX_HOME_NETWORKS puuttuu", m.id);
            }
        }

        let mut cfg = Self {
            lang,
            metadata_country,
            data_dir: data_dir.clone(),
            public_url,
            public_url_env,
            access: parse_access(env("DEPLEX_ACCESS").as_deref()),
            lan_url: parse_lan_url(env("DEPLEX_LAN_URL").as_deref()),
            listen,
            app_name: env_or("DEPLEX_APP_NAME", "Deplex"),
            feedback_repo: parse_feedback_repo(std::env::var("DEPLEX_FEEDBACK_REPO").ok().as_deref()),
            static_dir: PathBuf::from(env_or("DEPLEX_STATIC_DIR", "/app/web")),
            db_host: env_or("DEPLEX_DB_HOST", "deplex-db"),
            db_port: env_or("DEPLEX_DB_PORT", "5432").parse().context("DEPLEX_DB_PORT")?,
            db_name: env_or("DEPLEX_DB_NAME", "deplex"),
            db_user: env_or("DEPLEX_DB_USER", "deplex"),
            db_password: secret("DEPLEX_DB_PASSWORD", dev_mode)?,
            oidc,
            oidc_scopes: env_or("DEPLEX_OIDC_SCOPES", "openid profile email"),
            oidc_groups_claim: env_or("DEPLEX_OIDC_GROUPS_CLAIM", "groups").trim().to_string(),
            allowed_groups: env_or("DEPLEX_ALLOWED_GROUPS", "role-admin,role-user")
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            admin_group: env_or("DEPLEX_ADMIN_GROUP", "role-admin"),
            session_key,
            pin_pepper,
            session_ttl: minutes("DEPLEX_SESSION_TTL_MINUTES", 30 * 24 * 60)?,
            session_idle: minutes("DEPLEX_SESSION_IDLE_MINUTES", 14 * 24 * 60)?,
            owner_idle: minutes("DEPLEX_OWNER_IDLE_MINUTES", 4 * 60)?,
            device_idle: days("DEPLEX_DEVICE_IDLE_DAYS", 30)?,
            device_max_age: days("DEPLEX_DEVICE_MAX_DAYS", 180)?,
            kioski_virittimet: env_or("DEPLEX_KIOSKI_VIRITTIMET", "2")
                .trim()
                .parse::<usize>()
                .ok()
                .filter(|n| *n <= 16)
                .context("DEPLEX_KIOSKI_VIRITTIMET: 0–16")?,
            kioski_vieras_idle: minutes("DEPLEX_KIOSKI_VIERAS_IDLE_MINUTES", 120)?,
            jellyfin_url: Url::parse(&env_or("DEPLEX_JELLYFIN_URL", "http://media-jellyfin:8096"))
                .context("DEPLEX_JELLYFIN_URL")?,
            jellyfin_admin_user: env_or("DEPLEX_JELLYFIN_ADMIN_USER", "media-ydin"),
            jellyfin_admin_password: secret_or_generate("DEPLEX_JELLYFIN_ADMIN_PASSWORD", dev_mode, &data_dir)?,
            jellyfin_libraries: parse_libraries(&env_or("DEPLEX_JELLYFIN_LIBRARIES", ""))?,
            jellyfin_hwaccel,
            jellyfin_metadata_path: env("DEPLEX_JELLYFIN_METADATA_PATH"),
            modules,
            home_networks,
            proxy_host: proxy_host(env("DEPLEX_PROXY_HOST"), env("DEPLEX_PUBLISHED_BIND")),
            livetv: LiveTvConfig {
                tuners: parse_tuners(&env_or("DEPLEX_LIVETV_TUNERS", ""))?,
                guide_path: env("DEPLEX_LIVETV_GUIDE"),
                recording_path: env("DEPLEX_LIVETV_RECORDINGS"),
                passthrough_hosts: parse_hosts(&env_or("DEPLEX_LIVETV_PASSTHROUGH", ""))?,
                fallback: parse_fallback(&env_or("DEPLEX_LIVETV_FALLBACK", ""))?,
                tekstitys: parse_parit("DEPLEX_LIVETV_TEKSTITYS", &env_or("DEPLEX_LIVETV_TEKSTITYS", ""))?,
                autokatko: parse_autokatko(&env_or("DEPLEX_LIVETV_AUTOKATKO", ""))?,
                omat: match env_or("DEPLEX_LIVETV_OMAT", "1").trim() {
                    "1" => true,
                    "0" => false,
                    _ => bail!("DEPLEX_LIVETV_OMAT: 1 tai 0"),
                },
                omat_estetyt,
                omat_opas: match env("DEPLEX_LIVETV_OMAT_OPAS").map(|s| s.trim().to_string()).filter(|s| !s.is_empty() && s != "0") {
                    Some(u) => Some(OmatOpasConfig {
                        url: Url::parse(&u).context("DEPLEX_LIVETV_OMAT_OPAS")?,
                        kanavat: env_or("DEPLEX_LIVETV_OMAT_OPAS_KANAVAT", "/livetv/epg/channels.xml").into(),
                        hakemisto: env_or("DEPLEX_LIVETV_OMAT_OPAS_HAKEMISTO", "/app/epg_hakemisto.tsv").into(),
                        viive: env_or("DEPLEX_LIVETV_OMAT_OPAS_VIIVE", "120,360")
                            .split(',')
                            .map(|x| x.trim().parse::<u64>().map_err(|_| anyhow!("DEPLEX_LIVETV_OMAT_OPAS_VIIVE: sekunteja pilkuin")))
                            .collect::<Result<Vec<_>>>()?,
                        kiinteat: env("DEPLEX_LIVETV_OMAT_OPAS_KIINTEAT").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).map(Into::into),
                        jellyfin_polku: env("DEPLEX_LIVETV_OMAT_OPAS_JELLYFIN").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                    }),
                    None => None,
                },
                sisainen_url: {
                    let u = env_or("DEPLEX_INTERNAL_URL", "http://deplex:8080").trim().trim_end_matches('/').to_string();
                    let p = Url::parse(&u).context("DEPLEX_INTERNAL_URL")?;
                    if !matches!(p.scheme(), "http" | "https") {
                        bail!("DEPLEX_INTERNAL_URL: http(s)-osoite");
                    }
                    u
                },
                omat_tallennus: None,
            },
            cast_devices: parse_cast_devices(&env_or("DEPLEX_CAST_DEVICES", ""))?,
            tv_cast_access: parse_cast_access(env_or("DEPLEX_TV_CAST_ACCESS", "yllapitaja").trim())
                .context("DEPLEX_TV_CAST_ACCESS")?,
            tv_jakelu: Some(env_or("DEPLEX_TV_JAKELU", "")).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).map(Into::into),
            osoitepalvelu: osoite.0,
            osoite_avain: osoite.1,
            seerr: parse_seerr(dev_mode)?,
            sonarr: parse_sonarr()?,
            romm: parse_romm(dev_mode)?,
            immich: parse_immich(dev_mode)?,
            radio: parse_radio(dev_mode)?,
            matka: env("DEPLEX_MATKA").map(|s| s.trim().to_string()).filter(|s| s.starts_with('/') && !s.contains("..") && s != "/").map(Into::into),
            matka_raja: env_or("DEPLEX_MATKA_RAJA_GT", "200").trim().parse::<u64>().unwrap_or(200).clamp(1, 10_000) * 1_000_000_000,
            matka_paivat: env_or("DEPLEX_MATKA_PAIVAT", "60").trim().parse::<u32>().unwrap_or(60).clamp(1, 3650),
            mainokset: Some(env_or("DEPLEX_MAINOKSET", "")).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).map(Into::into),
            alkuteemat: Some(env_or("DEPLEX_ALKUTEEMAT", "")).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).map(Into::into),
            alkuteema_ikkuna: std::time::Duration::from_secs(
                env_or("DEPLEX_ALKUTEEMA_IKKUNA_S", "10800").trim().parse::<u64>().unwrap_or(10800).min(7 * 24 * 3600),
            ),
            trickplay: match env_or("DEPLEX_TRICKPLAY", "1").trim() {
                "1" => true,
                "0" => false,
                _ => bail!("DEPLEX_TRICKPLAY: 1 tai 0"),
            },
            matrix: parse_matrix(dev_mode)?,
            edge: parse_edge()?,
            subtitles: parse_subtitles(dev_mode)?,
            dev_mode,
        };
        // Deplex 0.21.0: tallennusviritin lisätään Jellyfiniin `jellyfin_tuners()`-listasta (myös, kun virittimet
        // asetetaan ylläpidossa eikä ympäristössä).
        cfg.livetv.omat_tallennus = parse_omat_tallennus(&cfg.livetv, &cfg.livetv.sisainen_url)?;
        Ok(cfg)
    }

    /// Osoitteen origin ilman polkua, esim. `https://media.example.org`.
    pub fn public_origin(&self) -> String {
        self.public_url.origin().ascii_serialization()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn gateway_vain_paikalliseen_porttiin() {
        let g = || Some("gateway".to_string());
        assert_eq!(proxy_host(g(), Some("127.0.0.1".into())).as_deref(), Some("gateway"));
        assert_eq!(proxy_host(g(), Some("[::1]".into())).as_deref(), Some("gateway"));
        assert_eq!(proxy_host(g(), Some("0.0.0.0".into())), None, "verkkoon julkaistu portti");
        assert_eq!(proxy_host(g(), Some("192.168.1.10".into())), None);
        assert_eq!(proxy_host(g(), None), None, "tuntematon portti: ei luoteta");
        assert_eq!(proxy_host(Some("traefik".into()), Some("0.0.0.0".into())).as_deref(), Some("traefik"));
        assert_eq!(proxy_host(Some(" ".into()), None), None);
    }


    #[test]
    fn lan_url() {
        assert_eq!(parse_lan_url(Some("http://192.168.1.20:8080")).as_deref(), Some("http://192.168.1.20:8080"));
        assert_eq!(parse_lan_url(Some(" http://192.168.1.20:8080/ ")).as_deref(), Some("http://192.168.1.20:8080"));
        assert_eq!(parse_lan_url(Some("192.168.1.20:8080")), None);
        assert_eq!(parse_lan_url(Some("javascript:alert(1)")), None);
        assert_eq!(parse_lan_url(Some("http://x/y")), None);
        assert_eq!(parse_lan_url(Some("")), None);
        assert_eq!(parse_lan_url(None), None);
    }
    use super::*;

    #[test]
    fn kayttotaso() {
        assert_eq!(parse_access(Some("Domain ")).as_deref(), Some("domain"));
        assert_eq!(parse_access(Some("vpn")).as_deref(), Some("vpn"));
        assert_eq!(parse_access(Some("kaikille")), None);
        assert_eq!(parse_access(Some("")), None);
        assert_eq!(parse_access(None), None);
    }

    #[test]
    fn kirjastot_jasentyvat() {
        let l = parse_libraries("Elokuvat|movies|/media/a; Sarjat|tvshows|/media/b,/media/c").unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(l[1].paths, vec!["/media/b", "/media/c"]);
        assert!(parse_libraries("X|tuntematon|/a").is_err());
        assert!(parse_libraries("X|movies|suhteellinen").is_err());
        assert!(parse_libraries("").unwrap().is_empty());
    }

    #[test]
    fn moduulit_ja_nakyvyys() {
        let m = parse_modules(
            "pelit|Pelit|https://pelit.example/|http://romm:8080/api/heartbeat; \
             kuvat|Kuvat|https://kuvat.example/|https://kuvat.example/api/server/ping|paaprofiili",
        )
        .unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].visibility, Visibility::Kaikki);
        assert_eq!(m[1].visibility, Visibility::Paaprofiili);
        assert!(parse_modules("x|X|https://a/|https://a/|kaikille").is_err());
        assert!(parse_modules("X|X|https://a/|https://a/").is_err());
        assert!(parse_modules("x|X|https://a/|https://a/;x|Y|https://b/|https://b/").is_err());
        assert!(parse_modules("x|X|ei-osoite|https://a/").is_err());
        assert!(parse_modules("").unwrap().is_empty());
        assert!(!m[0].home_only && m[0].away_message.is_none());
    }

    #[test]
    fn moduuli_vain_kotiverkossa() {
        let m = parse_modules(
            "pelit|Pelit|https://p/|https://p/h|kaikki|koti:Pelit toimivat kotiverkossa, tulossa myöhemmin.; \
             a|A|https://a/|https://a/h|paaprofiili|koti",
        )
        .unwrap();
        assert!(m[0].home_only);
        assert_eq!(m[0].away_message.as_deref(), Some("Pelit toimivat kotiverkossa, tulossa myöhemmin."));
        assert_eq!(m[0].visibility, Visibility::Kaikki);
        assert!(m[1].home_only && m[1].away_message.is_none());
        assert!(parse_modules("x|X|https://a/|https://a/|kaikki|kotona").is_err());
        assert!(parse_modules("x|X|https://a/|https://a/|kaikki|koti:").is_err());
        assert!(parse_modules(&format!("x|X|https://a/|https://a/|kaikki|koti:{}", "a".repeat(201))).is_err());
        assert!(parse_modules("x|X|https://a/|https://a/|kaikki|koti|ylim").is_err());
    }

    #[test]
    fn kotiverkon_osoitealueet() {
        let n = parse_networks("10.20.0.0/22, 100.64.0.0/10,172.29.8.1, fd00::/8").unwrap();
        assert_eq!(n.len(), 4);
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        assert!(n[0].contains(&ip("10.20.0.1")));
        assert!(n[0].contains(&ip("10.20.3.254")));
        assert!(!n[0].contains(&ip("10.20.4.1")));
        assert!(n[1].contains(&ip("100.64.0.7")));
        assert!(n[1].contains(&ip("100.127.255.255")));
        assert!(!n[1].contains(&ip("100.128.0.1")));
        assert!(n[2].contains(&ip("172.29.8.1")));
        assert!(!n[2].contains(&ip("172.29.8.2")));
        assert!(n[3].contains(&ip("fd12::1")));
        assert!(!n[3].contains(&ip("2001:db8::1")));
        assert!(n[0].contains(&ip("::ffff:10.20.0.20")), "IPv4 IPv6-muodossa");
        assert!(!n.iter().any(|x| x.contains(&ip("203.0.113.10"))), "julkinen osoite ei ole koti");
        assert_eq!(n[0].to_string(), "10.20.0.0/22");
        assert!(parse_networks("10.20.0.0/33").is_err());
        assert!(parse_networks("ei-osoite/8").is_err());
        assert!(parse_networks("").unwrap().is_empty());
    }

    #[test]
    fn virittimet_ja_cast() {
        let t = parse_tuners("Yle (netti)|m3u|/livetv/yle.m3u|4; Antenni|m3u|http://10.20.0.82/x.m3u|4").unwrap();
        assert_eq!(t.len(), 2);
        assert_eq!(t[0], TunerSpec { name: "Yle (netti)".into(), kind: "m3u".into(), url: "/livetv/yle.m3u".into(), count: 4, guide: None });
        assert!(parse_tuners("X|satip|/a|1").is_err());
        assert!(parse_tuners("X|m3u|suhteellinen|1").is_err());
        assert!(parse_tuners("X|m3u|/a|0").is_err());
        assert!(parse_tuners("X|m3u|/a|1;Y|m3u|/a|2").is_err());
        assert!(parse_tuners("").unwrap().is_empty());
        let g = parse_tuners("EbS|m3u|http://deplex:8080/api/livetv/esimerkki.m3u|2|http://deplex:8080/api/livetv/esimerkki.xml; A|m3u|/a.m3u|1|").unwrap();
        assert_eq!(g[0].guide.as_deref(), Some("http://deplex:8080/api/livetv/esimerkki.xml"));
        assert_eq!(g[1].guide, None, "tyhjä opas = ei opasta");
        assert!(parse_tuners("X|m3u|/a|1|opas.xml").is_err(), "opas suhteellisena");
        let lt = LiveTvConfig { tuners: g, guide_path: Some("/livetv/guide.xml".into()), ..Default::default() };
        assert_eq!(lt.guide_paths(), vec!["/livetv/guide.xml".to_string(), "http://deplex:8080/api/livetv/esimerkki.xml".to_string()]);
        assert_eq!(parse_hosts("yletv.akamaized.net, Esim.Fi").unwrap(), vec!["yletv.akamaized.net", "esim.fi"]);
        assert!(parse_hosts("localhost").is_err());
        assert!(parse_hosts("a/b.fi").is_err());
        let f = parse_fallback("1=901, 2 = 902").unwrap();
        assert_eq!(f, vec![("1".into(), "901".into()), ("2".into(), "902".into())]);
        let lt = LiveTvConfig { fallback: f, ..Default::default() };
        assert_eq!(lt.fallback_for("1"), Some("901"));
        assert_eq!(lt.fallback_for("901"), None);
        assert!(lt.is_fallback_channel("902") && !lt.is_fallback_channel("2"));
        assert_eq!(parse_fallback("5.1=905.1").unwrap(), vec![("5.1".into(), "905.1".into())]);
        assert!(parse_fallback("").unwrap().is_empty());
        // beta.64: tekstityskanavat samalla muodolla; piilossa kuten varakanavat.
        let t = LiveTvConfig { tekstitys: parse_parit("DEPLEX_LIVETV_TEKSTITYS", "3=913,4=914").unwrap(), fallback: parse_fallback("1=901").unwrap(), ..Default::default() };
        assert_eq!(t.tekstitys_for("3"), Some("913"));
        // beta.66: mainoskatkon automaattinen alku vain luetelluilla kanavilla.
        let a = LiveTvConfig { autokatko: parse_autokatko("7=20, 9=30").unwrap(), ..Default::default() };
        assert_eq!((a.autokatko_for("7"), a.autokatko_for("9"), a.autokatko_for("3")), (Some(20), Some(30), None));
        assert!(parse_autokatko("").unwrap().is_empty());
        for bad in ["7", "7=5", "7=121", "7=x", "a=20", "7=20,7=30", "=20"] {
            assert!(parse_autokatko(bad).is_err(), "{bad}");
        }
        assert_eq!(t.tekstitys_for("913"), None);
        assert!(t.is_hidden_channel("914") && t.is_hidden_channel("901") && !t.is_hidden_channel("4"));
        assert!(parse_parit("DEPLEX_LIVETV_TEKSTITYS", "3=3").unwrap_err().to_string().contains("DEPLEX_LIVETV_TEKSTITYS"));
        for bad in ["1", "1=1", "1=901,1=902", "1=901,2=901", "1=901,901=3", "a=901", "1=9011234", "1.=901", "1=901.1234", "-1=901"] {
            assert!(parse_fallback(bad).is_err(), "{bad}");
        }
        let c = parse_cast_devices("olohuone|Olohuoneen telkkari|10.20.3.17; keittio|Keittiö|tv.lan:8010|kaikki").unwrap();
        assert_eq!(
            c[0],
            CastDevice {
                id: "olohuone".into(),
                name: "Olohuoneen telkkari".into(),
                host: "10.20.3.17".into(),
                port: 8009,
                access: CastAccess::Tilit { yllapitaja: true, ryhmat: vec![] }
            }
        );
        assert_eq!(c[1].port, 8010);
        assert_eq!(c[1].access, CastAccess::Kaikki);
        let r = parse_cast_devices("a|X|1.2.3.4|yllapitaja, ryhma:role-ydinperhe,ryhma:role-ydinperhe").unwrap();
        assert_eq!(r[0].access, CastAccess::Tilit { yllapitaja: true, ryhmat: vec!["role-ydinperhe".into()] });
        let r = parse_cast_devices("a|X|1.2.3.4|ryhma:Ydin perhe").unwrap();
        assert_eq!(r[0].access, CastAccess::Tilit { yllapitaja: false, ryhmat: vec!["Ydin perhe".into()] });
        assert_eq!(r[0].access.ryhmat(), ["Ydin perhe".to_string()]);
        assert!(parse_cast_devices("a|X|1.2.3.4|perhe").is_err());
        assert!(parse_cast_devices("a|X|1.2.3.4|ryhma:").is_err());
        assert!(parse_cast_devices("a|X|1.2.3.4|kaikki,yllapitaja").is_err());
        assert!(parse_cast_devices("a|X|1.2.3.4|").is_err());
        assert!(parse_cast_devices("Olohuone|X|1.2.3.4").is_err());
        assert!(parse_cast_devices("a|X|1.2.3.4:portti").is_err());
        assert!(parse_cast_devices("a|X|1.2.3.4;a|Y|1.2.3.5").is_err());
    }

    #[test]
    fn avaimet() {
        let hex = "00".repeat(32);
        assert_eq!(key_bytes("k", &hex).unwrap(), vec![0u8; 32]);
        assert!(key_bytes("k", "lyhyt").is_err());
        assert_eq!(key_bytes("k", &"a".repeat(40)).unwrap().len(), 40);
    }
}

/// Seerrin julisteiden lähde (`DEPLEX_SEERR_IMAGES`, oletus TMDb).
pub fn seerr_images() -> Result<Url> {
    Url::parse(env_or("DEPLEX_SEERR_IMAGES", "https://image.tmdb.org/t/p").trim_end_matches('/')).context("DEPLEX_SEERR_IMAGES")
}
