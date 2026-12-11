//! 0.25.0: Deplexin TV-sovelluksen asennus Android TV:hen kotiverkossa (P-TV1 = B).
//!
//! Kulku: APK ladataan Deplexin julkaisusta (sama versio kuin tämä sovellus) → SHA-256 tarkistetaan julkaisun
//! SHA256SUMSia vasten ja allekirjoitusvarmenne lukitulla tiivisteellä → ADB-yhteys televisioon (portti 5555,
//! televisio kysyy luvan ruudulla) → asennus → sovelluksen avaus.
//!
//! ADB on toteutettu Rustilla (`adb_client`), joten Googlen `adb`-ohjelmaa ei tarvita. Yhteyden avain on vain tämän
//! koneen sovelluskansiossa. Televisio hyväksyy avaimen kerran ("Salli aina tältä tietokoneelta").
//!
//! Turvallisuus: vain lähiverkon osoitteet (yksityiset, link-local ja oma kone; CGNAT/Tailscale 100.64/10 ei), koska ADB on
//! tarkoitettu kotiverkkoon. APK:n varmenne lukitaan: Android tarkistaa itse, että paketin allekirjoitus vastaa
//! varmennetta, joten lukittu varmenne + Androidin tarkistus = vain Deplexin oma paketti asentuu.

use std::io::Read;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use sha2::{Digest, Sha256};

/// Deplexin julkaisuavaimen varmenteen SHA-256 (sama kuin puhelin- ja TV-sovelluksissa; docs/android.md).
pub const VARMENNE_SHA256: &str = "da6b60ec852747e451399826aecccdcd98c068fa0d08d0d520c7647b76fc7f11";
pub const PAKETTI: &str = "io.github.nrahkko.deplex.tv";
pub const JULKAISUT: &str = "https://github.com/nrahkko/deplex/releases/download";
const APK_ENINT: u64 = 200 * 1024 * 1024;

/// Asennuksen vaihe käyttöliittymälle (kysellään `tv_tila`-komennolla).
#[derive(Default)]
pub struct Tila {
    pub vaihe: Mutex<String>,
}

impl Tila {
    fn aseta(&self, s: &str) {
        if let Ok(mut v) = self.vaihe.lock() {
            *v = s.to_string();
        }
    }
}

/// Television osoite: `192.168.1.20`, `192.168.1.20:5555` tai `tv.local`. Vain lähiverkko.
pub fn osoite(syote: &str) -> Result<SocketAddr, String> {
    let s = syote.trim();
    if s.is_empty() || s.len() > 253 || s.contains('/') || s.contains('@') || s.chars().any(char::is_whitespace) {
        return Err("anna television IP-osoite, esimerkiksi 192.168.1.20".into());
    }
    let kohde = if s.parse::<SocketAddr>().is_ok() || s.rsplit_once(':').is_some_and(|(h, p)| !h.contains(':') && p.parse::<u16>().is_ok()) {
        s.to_string()
    } else {
        format!("{s}:5555")
    };
    let osoitteet: Vec<SocketAddr> = kohde.to_socket_addrs().map_err(|_| "osoitetta ei löytynyt".to_string())?.collect();
    osoitteet
        .into_iter()
        .find(|a| lahiverkko(a.ip()))
        .ok_or_else(|| "vain kotiverkon osoite kelpaa (esimerkiksi 192.168.x.x tai 10.x.x.x)".to_string())
}

pub fn lahiverkko(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_link_local() || v.is_loopback(),
        IpAddr::V6(v) => (v.segments()[0] & 0xfe00) == 0xfc00 || (v.segments()[0] & 0xffc0) == 0xfe80 || v.is_loopback(),
    }
}

/// APK:n allekirjoitusvarmenteen SHA-256 (APK Signature Scheme v2 tai v3, ensimmäisen allekirjoittajan
/// ensimmäinen varmenne). Allekirjoitusta ei tarkisteta tässä: Android tekee sen asennuksessa juuri tällä
/// varmenteella, joten riittää lukita varmenne.
pub fn varmenne(apk: &[u8]) -> Result<String, String> {
    let virhe = || "APK:n allekirjoituslohkoa ei löytynyt".to_string();
    // End of Central Directory: haetaan lopusta (kommentti enintään 64 kt).
    let alku = apk.len().saturating_sub(22 + 65_535);
    let eocd = (alku..apk.len().saturating_sub(21)).rev().find(|&i| apk[i..i + 4] == [0x50, 0x4b, 0x05, 0x06]).ok_or_else(virhe)?;
    let cd = u32::from_le_bytes(apk[eocd + 16..eocd + 20].try_into().map_err(|_| virhe())?) as usize;
    if cd < 32 || cd > apk.len() || &apk[cd - 16..cd] != b"APK Sig Block 42" {
        return Err(virhe());
    }
    let koko = u64::from_le_bytes(apk[cd - 24..cd - 16].try_into().map_err(|_| virhe())?) as usize;
    let lohko_alku = cd.checked_sub(koko + 8).ok_or_else(virhe)?;
    let mut p = &apk[lohko_alku + 8..cd - 24];
    let mut v3 = None;
    while p.len() >= 12 {
        let pituus = u64::from_le_bytes(p[..8].try_into().map_err(|_| virhe())?) as usize;
        if pituus < 4 || p.len() < 8 + pituus {
            return Err(virhe());
        }
        let id = u32::from_le_bytes(p[8..12].try_into().map_err(|_| virhe())?);
        let arvo = &p[12..8 + pituus];
        if id == 0x7109_871a {
            return ensimmainen_varmenne(arvo);
        }
        if id == 0xf053_68c0 {
            v3 = Some(arvo);
        }
        p = &p[8 + pituus..];
    }
    v3.map(ensimmainen_varmenne).unwrap_or_else(|| Err(virhe()))
}

fn pituusetuliite(p: &mut &[u8]) -> Result<Vec<u8>, String> {
    if p.len() < 4 {
        return Err("APK:n allekirjoituslohko on vajaa".into());
    }
    let n = u32::from_le_bytes(p[..4].try_into().unwrap_or_default()) as usize;
    if p.len() < 4 + n {
        return Err("APK:n allekirjoituslohko on vajaa".into());
    }
    let v = p[4..4 + n].to_vec();
    *p = &p[4 + n..];
    Ok(v)
}

fn ensimmainen_varmenne(arvo: &[u8]) -> Result<String, String> {
    let mut p = arvo;
    let allekirjoittajat = pituusetuliite(&mut p)?;
    let mut a = allekirjoittajat.as_slice();
    let allekirjoittaja = pituusetuliite(&mut a)?;
    let mut s = allekirjoittaja.as_slice();
    let allekirjoitettu = pituusetuliite(&mut s)?;
    let mut d = allekirjoitettu.as_slice();
    let _tiivisteet = pituusetuliite(&mut d)?;
    let varmenteet = pituusetuliite(&mut d)?;
    let mut v = varmenteet.as_slice();
    let ensimmainen = pituusetuliite(&mut v)?;
    Ok(hex(&Sha256::digest(&ensimmainen)))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// SHA256SUMS-tiedostosta tiedoston tiiviste.
pub fn tiiviste_listasta(lista: &str, nimi: &str) -> Option<String> {
    lista.lines().find_map(|r| {
        let (h, n) = r.split_once(char::is_whitespace)?;
        (n.trim().trim_start_matches('*') == nimi && h.len() == 64 && h.bytes().all(|c| c.is_ascii_hexdigit())).then(|| h.to_lowercase())
    })
}

fn lataa(agentti: &ureq::Agent, url: &str, enint: u64) -> Result<Vec<u8>, String> {
    let r = agentti.get(url).call().map_err(|e| format!("lataus epäonnistui ({e})"))?;
    let mut v = Vec::new();
    r.into_reader().take(enint + 1).read_to_end(&mut v).map_err(|e| e.to_string())?;
    if v.len() as u64 > enint {
        return Err("tiedosto on liian suuri".into());
    }
    Ok(v)
}

/// Lataa ja tarkistaa TV-sovelluksen. `pohja` on julkaisujen juuri (testissä paikallinen palvelin).
pub fn hae_apk(pohja: &str, versio: &str, kohde: &Path) -> Result<(), String> {
    let agentti = ureq::AgentBuilder::new().timeout(Duration::from_secs(300)).redirects(5).build();
    let nimi = format!("deplex-tv-{versio}.apk");
    let lista = String::from_utf8(lataa(&agentti, &format!("{pohja}/v{versio}/SHA256SUMS"), 1024 * 1024)?).map_err(|e| e.to_string())?;
    let odotettu = tiiviste_listasta(&lista, &nimi).ok_or("julkaisussa ei ole TV-sovellusta")?;
    let apk = lataa(&agentti, &format!("{pohja}/v{versio}/{nimi}"), APK_ENINT)?;
    if hex(&Sha256::digest(&apk)) != odotettu {
        return Err("ladatun TV-sovelluksen tiiviste ei täsmää julkaisuun".into());
    }
    if varmenne(&apk)? != VARMENNE_SHA256 {
        return Err("TV-sovelluksen allekirjoitusvarmenne ei ole Deplexin".into());
    }
    std::fs::write(kohde, &apk).map_err(|e| e.to_string())
}

/// ADB-avain sovelluskansiossa: luodaan kerran (2048-bittinen RSA, PKCS#8), luettavissa vain käyttäjälle.
pub fn adb_avain(kansio: &Path) -> Result<PathBuf, String> {
    use pkcs8::EncodePrivateKey;
    let polku = kansio.join("adbkey");
    if polku.is_file() {
        return Ok(polku);
    }
    std::fs::create_dir_all(kansio).map_err(|e| e.to_string())?;
    let avain = rsa::PrivateKey::new(&mut rand::rngs::SysRng, 2048).map_err(|e| e.to_string())?;
    let pem = avain.to_pkcs8_pem(pkcs8::LineEnding::LF).map_err(|e| e.to_string())?;
    let mut asetukset = std::fs::OpenOptions::new();
    asetukset.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        asetukset.mode(0o600);
    }
    let mut f = asetukset.open(&polku).map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut f, pem.as_bytes()).map_err(|e| e.to_string())?;
    Ok(polku)
}

/// Koko asennus. Vaiheet kirjoitetaan `tila`an. Palauttaa television nimen (jos se kerrottiin).
pub fn asenna(tila: &Tila, kohde: SocketAddr, avain: &Path, apk: &Path) -> Result<(), String> {
    use adb_client::ADBDeviceExt;
    use adb_client::tcp::ADBTcpDevice;

    tila.aseta("yhdistetaan");
    let mut laite = None;
    let mut viimeisin = String::new();
    // Ensimmäisellä kerralla televisio kysyy luvan; adb_client odottaa vastausta 10 s. Kolme yritystä.
    for _ in 0..3 {
        match ADBTcpDevice::new_with_custom_private_key(kohde, avain) {
            Ok(l) => {
                laite = Some(l);
                break;
            }
            Err(e) => {
                viimeisin = e.to_string();
                if viimeisin.contains("refused") || viimeisin.contains("unreachable") || viimeisin.contains("timed out") && !viimeisin.contains("read") {
                    return Err(format!("televisioon ei saatu yhteyttä ({viimeisin}). Onko verkkovianetsintä päällä?"));
                }
                tila.aseta("hyvaksy");
            }
        }
    }
    let laite = laite.ok_or_else(|| format!("televisio ei hyväksynyt yhteyttä ({viimeisin})"))?;
    tila.aseta("asennetaan");
    laite.install(&apk, None).map_err(|e| format!("asennus epäonnistui ({e})"))?;
    tila.aseta("avataan");
    let mut tuloste = Vec::new();
    let _ = laite.shell_command(
        &format!("monkey -p {PAKETTI} -c android.intent.category.LEANBACK_LAUNCHER 1"),
        Some(&mut tuloste),
        None,
    );
    tila.aseta("valmis");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vain_lahiverkko() {
        assert_eq!(osoite("192.168.1.20").unwrap(), "192.168.1.20:5555".parse().unwrap());
        assert_eq!(osoite(" 10.0.0.7:5556 ").unwrap(), "10.0.0.7:5556".parse().unwrap());
        assert!(osoite("8.8.8.8").is_err());
        assert!(osoite("100.64.1.2").is_err());
        assert!(osoite("http://192.168.1.2").is_err());
        assert!(osoite("").is_err());
        assert!(osoite("192.168.1.2 ; rm").is_err());
        assert!(lahiverkko("fe80::1".parse().unwrap()));
        assert!(!lahiverkko("2001:db8::1".parse().unwrap()));
    }

    #[test]
    fn sha256sums_luku() {
        let l = "aa  muu.apk\nDA6B60EC852747E451399826AECCCDCD98C068FA0D08D0D520C7647B76FC7F11 *deplex-tv-1.2.3.apk\n";
        assert_eq!(tiiviste_listasta(l, "deplex-tv-1.2.3.apk").as_deref(), Some(VARMENNE_SHA256));
        assert_eq!(tiiviste_listasta(l, "deplex-tv-1.2.apk"), None);
    }

    #[test]
    fn rikkinainen_apk_hylataan() {
        assert!(varmenne(b"ei apk").is_err());
        assert!(varmenne(&[0u8; 100]).is_err());
        let mut v = vec![0u8; 64];
        v.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
        v.extend_from_slice(&[0u8; 12]);
        v.extend_from_slice(&40u32.to_le_bytes());
        v.extend_from_slice(&[0u8; 2]);
        assert!(varmenne(&v).is_err());
    }

    #[test]
    fn avain_luodaan_kerran() {
        let k = std::env::temp_dir().join(format!("deplex-adb-{}", std::process::id()));
        let a = adb_avain(&k).unwrap();
        let sisalto = std::fs::read_to_string(&a).unwrap();
        assert!(sisalto.starts_with("-----BEGIN PRIVATE KEY-----"));
        assert_eq!(adb_avain(&k).unwrap(), a);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), sisalto);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&a).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(k);
    }

    /// Oikea julkaisun TV-APK (DEPLEX_TESTI_APK=<polku>): varmenne on Deplexin.
    #[test]
    #[ignore]
    fn oikean_apkn_varmenne() {
        let apk = std::fs::read(std::env::var("DEPLEX_TESTI_APK").expect("DEPLEX_TESTI_APK")).unwrap();
        assert_eq!(varmenne(&apk).unwrap(), VARMENNE_SHA256);
    }

    /// ADB-jäljitelmää vasten (tools/testi/mock_adb.py; DEPLEX_TESTI_ADB=127.0.0.1:<portti>, DEPLEX_TESTI_APK).
    #[test]
    #[ignore]
    fn asennus_jaljitelmaan() {
        let kohde = osoite(&std::env::var("DEPLEX_TESTI_ADB").expect("DEPLEX_TESTI_ADB")).unwrap();
        let apk = PathBuf::from(std::env::var("DEPLEX_TESTI_APK").expect("DEPLEX_TESTI_APK"));
        let k = std::env::temp_dir().join(format!("deplex-adb-j-{}", std::process::id()));
        let avain = adb_avain(&k).unwrap();
        let tila = Tila::default();
        asenna(&tila, kohde, &avain, &apk).unwrap();
        assert_eq!(*tila.vaihe.lock().unwrap(), "valmis");
        // Toinen kerta samalla avaimella: televisio tuntee avaimen, ei kysy uudelleen.
        asenna(&tila, kohde, &avain, &apk).unwrap();
        let _ = std::fs::remove_dir_all(k);
    }

    /// Oikea GitHub-julkaisu (DEPLEX_TESTI_VERSIO=<versio>): lataus, tiiviste ja varmenne.
    #[test]
    #[ignore]
    fn oikea_julkaisu() {
        let v = std::env::var("DEPLEX_TESTI_VERSIO").expect("DEPLEX_TESTI_VERSIO");
        let kohde = std::env::temp_dir().join(format!("deplex-tv-oikea-{}.apk", std::process::id()));
        hae_apk(JULKAISUT, &v, &kohde).unwrap();
        assert!(std::fs::metadata(&kohde).unwrap().len() > 1_000_000);
        let _ = std::fs::remove_file(kohde);
    }
}
