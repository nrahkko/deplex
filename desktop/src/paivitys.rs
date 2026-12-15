//! 0.31.0: työpöytäsovelluksen päivitys käyttäjän pyynnöstä (Niila 12.12.2026: A, sovellus asentaa itse).
//!
//! Palvelimen sivu kertoo, että palvelin on uudempi kuin sovellus, ja näyttää välissä tulleet muutokset. Vasta kun
//! käyttäjä painaa Päivitä, sovellus lataa saman version asennustiedoston projektin julkaisusta, tarkistaa sen
//! julkaisun SHA256SUMSia vasten ja asentaa:
//!
//! - Windows: NSIS-asennin `/P /R /UPDATE` (näkyvä eteneminen, sovellus käynnistyy uudelleen, asetukset säilyvät)
//! - Mac: .dmg liitetään vain luku -tilassa, Deplex.app kopioidaan nykyisen paikalle, sovellus avataan uudelleen
//! - Linux AppImage: tiedosto vaihdetaan paikalleen ja käynnistetään
//! - Linux .deb: paketti avataan järjestelmän asentimeen (pääkäyttäjän oikeudet kysyy järjestelmä)
//!
//! Vanhempaan versioon ei palata, ja versiosta, alustasta ja tiedostonimestä muodostuu ainoa sallittu osoite.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use sha2::{Digest, Sha256};

const ENINT: u64 = 400 * 1024 * 1024;

/// `x.y.z` ilman esiversiota.
pub fn versio(s: &str) -> Option<(u32, u32, u32)> {
    let mut o = s.trim().split('.').map(|x| if x.is_empty() || x.len() > 6 || !x.bytes().all(|b| b.is_ascii_digit()) { None } else { x.parse::<u32>().ok() });
    let v = (o.next()??, o.next()??, o.next()??);
    if o.next().is_some() {
        return None;
    }
    Some(v)
}

#[derive(Debug, Clone, PartialEq)]
pub enum Tapa {
    Windows,
    Mac,
    AppImage(PathBuf),
    Deb,
}

/// 0.40.0: Flatpakina asennettu sovellus päivitetään Flatpakilla, ei itse.
pub fn flatpak() -> bool {
    std::env::var_os("FLATPAK_ID").is_some_and(|s| !s.is_empty())
}

/// Tämän koneen asennustapa ja julkaisun tiedostonimi.
pub fn tapa() -> Tapa {
    if cfg!(windows) {
        Tapa::Windows
    } else if cfg!(target_os = "macos") {
        Tapa::Mac
    } else if let Some(p) = std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file()) {
        Tapa::AppImage(p)
    } else {
        Tapa::Deb
    }
}

pub fn tiedostonimi(t: &Tapa, versio: &str) -> String {
    match t {
        Tapa::Windows => format!("deplex-desktop-{versio}-windows-x64-setup.exe"),
        Tapa::Mac => format!("deplex-desktop-{versio}-macos-{}.dmg", if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" }),
        // 0.40.0: myös 64-bittinen ARM (Raspberry Pi 5, ARM-kannettavat).
        Tapa::AppImage(_) => format!("deplex-desktop-{versio}-{}.AppImage", if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" }),
        Tapa::Deb => format!("deplex-desktop-{versio}-{}.deb", if cfg!(target_arch = "aarch64") { "arm64" } else { "amd64" }),
    }
}

/// Saako tähän versioon päivittää: kelvollinen ja uudempi kuin nykyinen.
pub fn sallittu(uusi: &str, nykyinen: &str) -> Result<(), String> {
    let u = versio(uusi).ok_or("virheellinen versio")?;
    let n = versio(nykyinen).ok_or("nykyinen versio ei kelpaa")?;
    if u <= n {
        return Err("sovellus on jo tätä versiota tai uudempi".into());
    }
    Ok(())
}

fn lataa(agentti: &ureq::Agent, url: &str, kohde: &Path, enint: u64) -> Result<String, String> {
    let r = agentti.get(url).call().map_err(|e| format!("lataus epäonnistui ({e})"))?;
    let mut lukija = r.into_reader().take(enint + 1);
    let mut f = std::fs::File::create(kohde).map_err(|e| e.to_string())?;
    let mut tiiviste = Sha256::new();
    let mut puskuri = vec![0u8; 256 * 1024];
    let mut yht = 0u64;
    loop {
        let n = lukija.read(&mut puskuri).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        yht += n as u64;
        if yht > enint {
            return Err("tiedosto on liian suuri".into());
        }
        tiiviste.update(&puskuri[..n]);
        std::io::Write::write_all(&mut f, &puskuri[..n]).map_err(|e| e.to_string())?;
    }
    Ok(tiiviste.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Lataa ja tarkistaa asennustiedoston kansioon `kansio`. `pohja` on julkaisujen juuri (testissä paikallinen).
pub fn hae(pohja: &str, versio: &str, nimi: &str, kansio: &Path) -> Result<PathBuf, String> {
    let agentti = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(20)).timeout_read(Duration::from_secs(120)).redirects(5).build();
    std::fs::create_dir_all(kansio).map_err(|e| e.to_string())?;
    let lista_polku = kansio.join("SHA256SUMS");
    lataa(&agentti, &format!("{pohja}/v{versio}/SHA256SUMS"), &lista_polku, 1024 * 1024)?;
    let lista = std::fs::read_to_string(&lista_polku).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&lista_polku);
    let odotettu = crate::tv::tiiviste_listasta(&lista, nimi).ok_or("julkaisussa ei ole tämän koneen asennustiedostoa")?;
    let kohde = kansio.join(nimi);
    let saatu = lataa(&agentti, &format!("{pohja}/v{versio}/{nimi}"), &kohde, ENINT)?;
    if saatu != odotettu {
        let _ = std::fs::remove_file(&kohde);
        return Err("ladatun tiedoston tiiviste ei täsmää julkaisuun".into());
    }
    Ok(kohde)
}

/// Mitä asennuksen jälkeen: sovellus suljetaan (uusi käynnistyy itse) tai käyttäjä jatkaa järjestelmän asentimessa.
#[derive(Debug, PartialEq)]
pub enum Jatko {
    Sulje,
    Jarjestelma,
}

/// Nykyisen sovelluksen .app-kansio (Mac): `…/Deplex.app/Contents/MacOS/<ohjelma>`.
fn mac_paketti() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let p = exe.parent()?.parent()?.parent()?.to_path_buf();
    p.extension().is_some_and(|e| e == "app").then_some(p)
}

pub fn asenna(t: &Tapa, tiedosto: &Path) -> Result<Jatko, String> {
    match t {
        Tapa::Windows => {
            Command::new(tiedosto).args(["/P", "/R", "/UPDATE"]).spawn().map_err(|e| format!("asennin ei käynnistynyt: {e}"))?;
            Ok(Jatko::Sulje)
        }
        Tapa::Mac => {
            let paketti = mac_paketti().ok_or("sovelluksen kansiota ei löydy")?;
            let liitos = tiedosto.with_extension("liitos");
            let _ = std::fs::create_dir_all(&liitos);
            let ok = Command::new("hdiutil").args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"]).arg(&liitos).arg(tiedosto).status().map_err(|e| e.to_string())?;
            if !ok.success() {
                return Err("levykuvaa ei voitu avata".into());
            }
            let tulos = (|| {
                let uusi_app = std::fs::read_dir(&liitos).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "app")).ok_or("levykuvassa ei ole sovellusta")?;
                let valiaikainen = paketti.with_extension("app.uusi");
                let vanha = paketti.with_extension("app.vanha");
                let _ = std::fs::remove_dir_all(&valiaikainen);
                let _ = std::fs::remove_dir_all(&vanha);
                if !Command::new("ditto").arg(&uusi_app).arg(&valiaikainen).status().map_err(|e| e.to_string())?.success() {
                    return Err("sovellusta ei voitu kopioida (oikeudet?)".to_string());
                }
                std::fs::rename(&paketti, &vanha).map_err(|e| format!("vanhaa sovellusta ei voitu siirtää: {e}"))?;
                if let Err(e) = std::fs::rename(&valiaikainen, &paketti) {
                    let _ = std::fs::rename(&vanha, &paketti);
                    return Err(format!("uutta sovellusta ei voitu siirtää: {e}"));
                }
                let _ = std::fs::remove_dir_all(&vanha);
                Ok(())
            })();
            let _ = Command::new("hdiutil").args(["detach", "-quiet"]).arg(&liitos).status();
            let _ = std::fs::remove_dir(&liitos);
            tulos?;
            Command::new("open").arg("-n").arg(&paketti).spawn().map_err(|e| e.to_string())?;
            Ok(Jatko::Sulje)
        }
        Tapa::AppImage(polku) => {
            let uusi = polku.with_extension("AppImage.uusi");
            std::fs::copy(tiedosto, &uusi).map_err(|e| e.to_string())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&uusi, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
            }
            std::fs::rename(&uusi, polku).map_err(|e| format!("tiedostoa ei voitu vaihtaa: {e}"))?;
            Command::new(polku).spawn().map_err(|e| e.to_string())?;
            Ok(Jatko::Sulje)
        }
        Tapa::Deb => {
            Command::new("xdg-open").arg(tiedosto).spawn().map_err(|e| format!("asenninta ei voitu avata: {e}"))?;
            Ok(Jatko::Jarjestelma)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versiot_ja_rajat() {
        assert_eq!(versio("0.31.0"), Some((0, 31, 0)));
        assert_eq!(versio("0.31.0-pre.1"), None);
        assert_eq!(versio("../0.1.0"), None);
        assert_eq!(versio("1.2"), None);
        assert!(sallittu("0.31.1", "0.31.0").is_ok());
        assert!(sallittu("0.10.0", "0.9.9").is_ok());
        assert!(sallittu("0.31.0", "0.31.0").is_err(), "sama versio");
        assert!(sallittu("0.30.0", "0.31.0").is_err(), "ei paluuta vanhempaan");
        assert!(sallittu("x", "0.31.0").is_err());
    }

    #[test]
    fn tiedostonimet() {
        assert_eq!(tiedostonimi(&Tapa::Windows, "0.31.0"), "deplex-desktop-0.31.0-windows-x64-setup.exe");
        #[cfg(target_arch = "x86_64")]
        {
            assert_eq!(tiedostonimi(&Tapa::Deb, "0.31.0"), "deplex-desktop-0.31.0-amd64.deb");
            assert_eq!(tiedostonimi(&Tapa::AppImage(PathBuf::from("/x")), "0.31.0"), "deplex-desktop-0.31.0-x86_64.AppImage");
        }
        #[cfg(target_arch = "aarch64")]
        {
            assert_eq!(tiedostonimi(&Tapa::Deb, "0.31.0"), "deplex-desktop-0.31.0-arm64.deb");
            assert_eq!(tiedostonimi(&Tapa::AppImage(PathBuf::from("/x")), "0.31.0"), "deplex-desktop-0.31.0-aarch64.AppImage");
        }
        assert!(tiedostonimi(&Tapa::Mac, "0.31.0").ends_with(".dmg"));
    }
}
