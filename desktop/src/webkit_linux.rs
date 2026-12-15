//! 0.35.1: WebKitGTK:n kaksi Linux-korjausta työpöytäsovellukseen (testaajan palaute 15.12.2026).
//!
//! 1. **Pehmeä vieritys pois.** WebKitGTK animoi oletuksena jokaisen hiiren rullan pykälän. Kun sivun piirto vie
//!    aikaa, animaatiot kasautuvat: mitä nopeammin rullaa, sitä hitaammin sivu liikkuu, ja vieritys jatkuu vielä
//!    rullauksen jälkeen. Kosketuslevyn vieritys on WebKitissä joka tapauksessa omaa (kineettistä) vieritystään.
//!    `DEPLEX_PEHMEA_VIERITYS=1` palauttaa WebKitin oletuksen.
//! 2. **Kaatumisraportti sulkemisen jälkeen.** WebKitGTK 2.52 + Mesa: WebKitWebProcess kaatuu omissa
//!    lopetuskäsittelijöissään (`exit` → libgbm vapauttaa puskurin kahdesti) minuutteja sovelluksen sulkemisen jälkeen,
//!    ja työpöytä näyttää kaatumisraportin. Sovelluksen lopussa web-prosessit lopetetaan suoraan (SIGKILL), jolloin
//!    lopetuskäsittelijät eivät aja. Verkkoprosessiin (evästeet, tallennettu tila) ei kosketa.

use std::{collections::HashMap, fs};

pub fn aseta_vieritys(ikkuna: &tauri::WebviewWindow) {
    if std::env::var("DEPLEX_PEHMEA_VIERITYS").as_deref() == Ok("1") {
        return;
    }
    let _ = ikkuna.with_webview(|pw| {
        use webkit2gtk::{SettingsExt, WebViewExt};
        if let Some(s) = pw.inner().settings() {
            s.set_enable_smooth_scrolling(false);
        }
    });
}

/// Tämän prosessin jälkeläiset nimen alun mukaan (`/proc/<pid>/stat`: pid, (comm), tila, ppid).
fn jalkelaiset(juuri: u32, nimi: &str) -> Vec<u32> {
    let mut vanhempi: HashMap<u32, u32> = HashMap::new();
    let mut nimet: HashMap<u32, String> = HashMap::new();
    let Ok(d) = fs::read_dir("/proc") else { return Vec::new() };
    for e in d.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else { continue };
        let (Some(a), Some(b)) = (stat.find('('), stat.rfind(')')) else { continue };
        let comm = &stat[a + 1..b];
        let ppid = stat[b + 1..].split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
        vanhempi.insert(pid, ppid);
        nimet.insert(pid, comm.to_string());
    }
    nimet
        .iter()
        .filter(|(_, n)| n.starts_with(nimi))
        .map(|(&p, _)| p)
        .filter(|&p| {
            let mut x = p;
            for _ in 0..16 {
                match vanhempi.get(&x) {
                    Some(&v) if v == juuri => return true,
                    Some(&v) if v > 1 => x = v,
                    _ => return false,
                }
            }
            false
        })
        .collect()
}

pub fn lopeta_web_prosessit() {
    for pid in jalkelaiset(std::process::id(), "WebKitWebProces") {
        // SAFETY: kill(2) oman jälkeläisen pid:lle; virhe (prosessi jo poissa) ohitetaan.
        unsafe {
            libc::kill(pid as i32, libc::SIGKILL);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::jalkelaiset;

    #[test]
    fn loytaa_oman_lapsen() {
        let mut lapsi = std::process::Command::new("sleep").arg("5").spawn().unwrap();
        let oma = std::process::id();
        let loydetyt = jalkelaiset(oma, "sleep");
        assert!(loydetyt.contains(&lapsi.id()), "{loydetyt:?}");
        assert!(jalkelaiset(oma, "WebKitWebProces").is_empty());
        lapsi.kill().unwrap();
        let _ = lapsi.wait();
    }
}
