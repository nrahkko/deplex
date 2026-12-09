//! mpv-soitin erillisenä prosessina. Sovellus käynnistää mpv:n palvelimen allekirjoitetulla toisto-osoitteella ja
//! lukee kohdan, keston ja tauon mpv:n JSON-IPC-pistokkeesta. mpv:lle ei välitetä vapaita valitsimia: osoitteiden
//! pitää olla saman palvelimen http(s)-osoitteita, ja muut arvot tarkistetaan.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::Url;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Toisto {
    url: String,
    otsikko: String,
    alku: f64,
    aid: Option<u32>,
    #[serde(default)]
    tekstitykset: Vec<String>,
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Tila {
    kaynnissa: bool,
    aika: f64,
    kesto: f64,
    tauko: bool,
    virhe: Option<String>,
}

pub struct Mpv {
    ohjelma: Option<PathBuf>,
    lapsi: Option<Child>,
    pistoke: PathBuf,
    viimeisin: Tila,
}

fn etsi_polusta(nimi: &str) -> Option<PathBuf> {
    let polku = std::env::var_os("PATH")?;
    std::env::split_paths(&polku).map(|d| d.join(nimi)).find(|p| p.is_file())
}

/// Toisto-osoitteen tarkistus: saman palvelimen http(s)-osoite ilman tunnuksia.
fn sallittu(osoite: &str, palvelin: &Url) -> Result<String, String> {
    let u = Url::parse(osoite).map_err(|_| "virheellinen toisto-osoite".to_string())?;
    if !matches!(u.scheme(), "http" | "https") || !crate::sama_palvelin(&u, palvelin) || !u.username().is_empty() || u.password().is_some() {
        return Err("toisto-osoite ei ole tämän palvelimen".into());
    }
    Ok(u.to_string())
}

fn siisti_otsikko(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(300).collect()
}

impl Mpv {
    pub fn uusi() -> Self {
        let pistoke = std::env::temp_dir().join(format!("deplex-mpv-{}.sock", std::process::id()));
        Mpv { ohjelma: etsi_polusta("mpv"), lapsi: None, pistoke, viimeisin: Tila::default() }
    }

    pub fn saatavilla(&self) -> bool {
        self.ohjelma.is_some()
    }

    pub fn komento(ohjelma: &Path, pistoke: &Path, palvelin: &Url, t: &Toisto) -> Result<Command, String> {
        let url = sallittu(&t.url, palvelin)?;
        let mut c = Command::new(ohjelma);
        c.arg("--no-terminal")
            .arg("--force-window=immediate")
            .arg("--keep-open=no")
            .arg("--idle=no")
            .arg("--ytdl=no")
            .arg(format!("--input-ipc-server={}", pistoke.display()))
            .arg(format!("--force-media-title={}", siisti_otsikko(&t.otsikko)));
        if t.alku.is_finite() && t.alku > 0.0 {
            c.arg(format!("--start={:.3}", t.alku));
        }
        if let Some(a) = t.aid.filter(|a| (1..=99).contains(a)) {
            c.arg(format!("--aid={a}"));
        }
        for s in t.tekstitykset.iter().take(50) {
            c.arg(format!("--sub-file={}", sallittu(s, palvelin)?));
        }
        c.arg("--").arg(url);
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        Ok(c)
    }

    pub fn toista(&mut self, palvelin: &Url, t: Toisto) -> Result<(), String> {
        let ohjelma = self.ohjelma.clone().ok_or("mpv puuttuu")?;
        self.lopeta();
        let _ = std::fs::remove_file(&self.pistoke);
        let lapsi = Self::komento(&ohjelma, &self.pistoke, palvelin, &t)?.spawn().map_err(|e| format!("mpv ei käynnistynyt: {e}"))?;
        self.lapsi = Some(lapsi);
        self.viimeisin = Tila { kaynnissa: true, aika: t.alku.max(0.0), ..Default::default() };
        Ok(())
    }

    pub fn tila(&mut self) -> Tila {
        let Some(lapsi) = self.lapsi.as_mut() else {
            return Tila { kaynnissa: false, ..self.viimeisin.clone() };
        };
        match lapsi.try_wait() {
            Ok(Some(status)) => {
                self.lapsi = None;
                self.viimeisin.kaynnissa = false;
                // mpv: 0 = loppui tai suljettiin, 4 = lopetettiin; 1–3 = tiedostoa ei voitu toistaa.
                if !matches!(status.code(), Some(0) | Some(4) | None) {
                    self.viimeisin.virhe = Some(format!("mpv päättyi koodilla {status}"));
                }
                let _ = std::fs::remove_file(&self.pistoke);
                self.viimeisin.clone()
            }
            Ok(None) => {
                if let Some((aika, kesto, tauko)) = kysy(&self.pistoke) {
                    if let Some(a) = aika {
                        self.viimeisin.aika = a;
                    }
                    if let Some(k) = kesto {
                        self.viimeisin.kesto = k;
                    }
                    self.viimeisin.tauko = tauko.unwrap_or(false);
                }
                self.viimeisin.kaynnissa = true;
                self.viimeisin.clone()
            }
            Err(e) => {
                self.viimeisin.virhe = Some(e.to_string());
                self.viimeisin.clone()
            }
        }
    }

    pub fn lopeta(&mut self) {
        if let Some(mut l) = self.lapsi.take() {
            let _ = l.kill();
            let _ = l.wait();
        }
        let _ = std::fs::remove_file(&self.pistoke);
    }
}

/// Kysyy mpv:ltä kohdan, keston ja tauon (JSON-IPC, rivi per pyyntö; tapahtumarivit ohitetaan).
fn kysy(pistoke: &Path) -> Option<(Option<f64>, Option<f64>, Option<bool>)> {
    let mut s = UnixStream::connect(pistoke).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(400))).ok()?;
    s.set_write_timeout(Some(Duration::from_millis(400))).ok()?;
    for (id, p) in [(1, "time-pos"), (2, "duration"), (3, "pause")] {
        let rivi = json!({ "command": ["get_property", p], "request_id": id }).to_string();
        s.write_all(format!("{rivi}\n").as_bytes()).ok()?;
    }
    let mut lukija = BufReader::new(s);
    let (mut aika, mut kesto, mut tauko) = (None, None, None);
    let mut saatu = 0;
    let mut rivi = String::new();
    while saatu < 3 {
        rivi.clear();
        if lukija.read_line(&mut rivi).ok()? == 0 {
            break;
        }
        let Ok(v) = serde_json::from_str::<Value>(&rivi) else { continue };
        match v.get("request_id").and_then(Value::as_i64) {
            Some(1) => aika = v["data"].as_f64(),
            Some(2) => kesto = v["data"].as_f64(),
            Some(3) => tauko = v["data"].as_bool(),
            _ => continue,
        }
        saatu += 1;
    }
    Some((aika, kesto, tauko))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palvelin() -> Url {
        Url::parse("https://media.example.org/").unwrap()
    }

    fn toisto(url: &str) -> Toisto {
        Toisto { url: url.into(), otsikko: "Elokuva\n--vo=null".into(), alku: 12.5, aid: Some(2), tekstitykset: vec![] }
    }

    #[test]
    fn vain_oman_palvelimen_osoitteet() {
        let p = palvelin();
        assert!(sallittu("https://media.example.org/api/stream/x", &p).is_ok());
        assert!(sallittu("https://media.example.org:443/a", &p).is_ok());
        assert!(sallittu("http://media.example.org/a", &p).is_err(), "eri skeema");
        assert!(sallittu("https://muu.example.org/a", &p).is_err());
        assert!(sallittu("file:///etc/passwd", &p).is_err());
        assert!(sallittu("https://x@media.example.org/a", &p).is_err());
        assert!(sallittu("--script=/tmp/x.lua", &p).is_err());
    }

    #[test]
    fn komento_ei_paasta_valitsimia_lapi() {
        let c = Mpv::komento(Path::new("/usr/bin/mpv"), Path::new("/tmp/s.sock"), &palvelin(), &toisto("https://media.example.org/api/stream/abc?x=1&y=2")).unwrap();
        let args: Vec<String> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args[args.len() - 2], "--");
        assert_eq!(args.last().unwrap(), "https://media.example.org/api/stream/abc?x=1&y=2");
        assert!(args.contains(&"--force-media-title=Elokuva--vo=null".to_string()), "rivinvaihto poistettu: {args:?}");
        assert!(args.contains(&"--start=12.500".to_string()));
        assert!(args.contains(&"--aid=2".to_string()));
        assert!(args.contains(&"--ytdl=no".to_string()));
        let mut t = toisto("https://media.example.org/a");
        t.tekstitykset = vec!["https://evil.example.com/x.srt".into()];
        assert!(Mpv::komento(Path::new("/usr/bin/mpv"), Path::new("/tmp/s.sock"), &palvelin(), &t).is_err());
        t.tekstitykset = vec![];
        t.aid = Some(1000);
        let c = Mpv::komento(Path::new("/usr/bin/mpv"), Path::new("/tmp/s.sock"), &palvelin(), &t).unwrap();
        assert!(!c.get_args().any(|a| a.to_string_lossy().starts_with("--aid")));
    }
}
