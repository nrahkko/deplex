//! mpv-soitin erillisenä prosessina. Sovellus käynnistää mpv:n palvelimen allekirjoitetulla toisto-osoitteella ja
//! lukee kohdan, keston ja tauon mpv:n JSON-IPC-pistokkeesta. mpv:lle ei välitetä vapaita valitsimia: osoitteiden
//! pitää olla saman palvelimen http(s)-osoitteita, ja muut arvot tarkistetaan.
//!
//! 0.24.0: Mac ja Windows. IPC on Linuxilla ja Macilla Unix-pistoke, Windowsilla nimetty putki. mpv etsitään ensin
//! sovelluksen paketista (Windows: `mpv/mpv.exe`, Mac: `mpv/mpv.app`), sitten PATHista ja Macin tavallisista
//! asennuspaikoista (Homebrew, /Applications), koska Macin ohjelmat eivät saa käyttäjän komentotulkin PATHia.

use std::io::{BufRead, BufReader, Read, Write};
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
    /// 0.42.3: tekstitysraita (`--sid`): 1–99 tai "no"; muu arvo ohitetaan (mpv valitsee itse).
    #[serde(default)]
    sid: Option<serde_json::Value>,
    /// 0.34.0: sovelluksen sisäinen toisto valitsee `tekstitykset`-listasta tämän (palvelin ennen 0.42.3:a).
    #[serde(default)]
    teksti: Option<usize>,
    /// 0.34.0: käyttäjä valitsi "ei tekstitystä".
    #[serde(default)]
    ei_tekstia: bool,
    /// 0.40.0 (työpöydän soitinpaneeli, MPRIS): toinen rivi (sarja tai vuosi), kansikuva (saman palvelimen osoite)
    /// ja onko seuraava jakso.
    #[serde(default)]
    alaotsikko: Option<String>,
    #[serde(default)]
    kuva: Option<String>,
    #[serde(default)]
    seuraava: bool,
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
impl Toisto {
    pub fn url(&self) -> &str {
        &self.url
    }
    pub fn otsikko(&self) -> &str {
        &self.otsikko
    }
    pub fn alku(&self) -> f64 {
        self.alku
    }
    pub fn aid(&self) -> Option<u32> {
        self.aid
    }
    pub fn tekstitykset(&self) -> &[String] {
        &self.tekstitykset
    }
    /// 0.42.3: tekstitysraita sisäiselle toistolle samoin säännöin kuin `--sid`.
    pub fn sid_valinta(&self) -> Option<String> {
        self.sid.as_ref().and_then(sid_arvo)
    }
    pub fn teksti(&self) -> Option<usize> {
        self.teksti
    }
    pub fn ei_tekstia(&self) -> bool {
        self.ei_tekstia
    }
    pub fn alaotsikko(&self) -> Option<&str> {
        self.alaotsikko.as_deref()
    }
    pub fn kuva(&self) -> Option<&str> {
        self.kuva.as_deref()
    }
    pub fn seuraava(&self) -> bool {
        self.seuraava
    }
}

/// 0.42.3: `--sid`-arvo vain sallituista muodoista, jottei sivu voi välittää mpv:lle muita valitsimia.
fn sid_arvo(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::String(s) if s == "no" => Some("no".into()),
        serde_json::Value::Number(n) => n.as_u64().filter(|n| (1..=99).contains(n)).map(|n| n.to_string()),
        _ => None,
    }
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

#[cfg(windows)]
const OHJELMA: &str = "mpv.exe";
#[cfg(not(windows))]
const OHJELMA: &str = "mpv";

fn etsi_polusta(nimi: &str) -> Option<PathBuf> {
    let polku = std::env::var_os("PATH")?;
    std::env::split_paths(&polku).map(|d| d.join(nimi)).find(|p| p.is_file())
}

/// Ehdokkaat järjestyksessä: paketin mukana tullut mpv, PATH, käyttöjärjestelmän tavalliset paikat.
pub fn ehdokkaat(resurssit: Option<&Path>) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(r) = resurssit {
        v.push(r.join("mpv").join(OHJELMA));
        v.push(r.join("mpv").join("mpv.app").join("Contents").join("MacOS").join("mpv"));
    }
    if let Some(p) = etsi_polusta(OHJELMA) {
        v.push(p);
    }
    if cfg!(target_os = "macos") {
        for p in ["/opt/homebrew/bin/mpv", "/usr/local/bin/mpv", "/opt/local/bin/mpv", "/Applications/mpv.app/Contents/MacOS/mpv"] {
            v.push(PathBuf::from(p));
        }
    }
    v
}

fn etsi(resurssit: Option<&Path>) -> Option<PathBuf> {
    ehdokkaat(resurssit).into_iter().find(|p| p.is_file())
}

/// IPC-osoite: Windowsilla nimetty putki, muualla pistoketiedosto väliaikaishakemistossa.
fn ipc_osoite() -> PathBuf {
    let id = std::process::id();
    if cfg!(windows) {
        PathBuf::from(format!(r"\\.\pipe\deplex-mpv-{id}"))
    } else {
        std::env::temp_dir().join(format!("deplex-mpv-{id}.sock"))
    }
}

fn siivoa(ipc: &Path) {
    if !cfg!(windows) {
        let _ = std::fs::remove_file(ipc);
    }
}

/// Toisto-osoitteen tarkistus: saman palvelimen http(s)-osoite ilman tunnuksia.
pub(crate) fn sallittu(osoite: &str, palvelin: &Url) -> Result<String, String> {
    let u = Url::parse(osoite).map_err(|_| "virheellinen toisto-osoite".to_string())?;
    if !matches!(u.scheme(), "http" | "https") || !crate::sama_palvelin(&u, palvelin) || !u.username().is_empty() || u.password().is_some() {
        return Err("toisto-osoite ei ole tämän palvelimen".into());
    }
    Ok(u.to_string())
}

pub(crate) fn siisti_otsikko(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(300).collect()
}

impl Mpv {
    pub fn uusi(resurssit: Option<&Path>) -> Self {
        Mpv { ohjelma: etsi(resurssit), lapsi: None, pistoke: ipc_osoite(), viimeisin: Tila::default() }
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
        if let Some(sid) = t.sid.as_ref().and_then(sid_arvo) {
            c.arg(format!("--sid={sid}"));
        }
        for s in t.tekstitykset.iter().take(50) {
            c.arg(format!("--sub-file={}", sallittu(s, palvelin)?));
        }
        c.arg("--").arg(url);
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            c.creation_flags(CREATE_NO_WINDOW);
        }
        Ok(c)
    }

    /// 0.29.0: ladattu tiedosto sovelluksen latauskansiosta (polut muodostaa lataukset.rs avaimesta).
    pub fn toista_tiedosto(&mut self, video: &Path, otsikko: &str, alku: f64, tekstit: &[PathBuf]) -> Result<(), String> {
        let ohjelma = self.ohjelma.clone().ok_or("mpv puuttuu")?;
        self.lopeta();
        siivoa(&self.pistoke);
        let mut c = Command::new(&ohjelma);
        c.arg("--no-terminal")
            .arg("--force-window=immediate")
            .arg("--keep-open=no")
            .arg("--idle=no")
            .arg("--ytdl=no")
            .arg(format!("--input-ipc-server={}", self.pistoke.display()))
            .arg(format!("--force-media-title={}", siisti_otsikko(otsikko)));
        if alku.is_finite() && alku > 0.0 {
            c.arg(format!("--start={alku:.3}"));
        }
        for s in tekstit.iter().take(8) {
            c.arg(format!("--sub-file={}", s.display()));
        }
        c.arg("--").arg(video);
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            c.creation_flags(CREATE_NO_WINDOW);
        }
        let lapsi = c.spawn().map_err(|e| format!("mpv ei käynnistynyt: {e}"))?;
        self.lapsi = Some(lapsi);
        self.viimeisin = Tila { kaynnissa: true, aika: alku.max(0.0), ..Default::default() };
        Ok(())
    }

    pub fn toista(&mut self, palvelin: &Url, t: Toisto) -> Result<(), String> {
        let ohjelma = self.ohjelma.clone().ok_or("mpv puuttuu")?;
        self.lopeta();
        siivoa(&self.pistoke);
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
                siivoa(&self.pistoke);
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
        siivoa(&self.pistoke);
    }
}

type Vastaus = (Option<f64>, Option<f64>, Option<bool>);

/// Kysyy mpv:ltä kohdan, keston ja tauon (JSON-IPC, rivi per pyyntö; tapahtumarivit ohitetaan). Kysely tehdään
/// omassa säikeessään enintään sekunnin ajan, jotta jumiutunut mpv ei pidä sovelluksen lukkoa.
pub fn kysy(ipc: &Path) -> Option<Vastaus> {
    let ipc = ipc.to_path_buf();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(avaa(&ipc).and_then(|(r, w)| keskustele(r, w)));
    });
    rx.recv_timeout(Duration::from_secs(1)).ok().flatten()
}

#[cfg(unix)]
fn avaa(ipc: &Path) -> Option<(Box<dyn Read + Send>, Box<dyn Write + Send>)> {
    let s = std::os::unix::net::UnixStream::connect(ipc).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(800))).ok()?;
    s.set_write_timeout(Some(Duration::from_millis(800))).ok()?;
    let w = s.try_clone().ok()?;
    Some((Box::new(s), Box::new(w)))
}

#[cfg(windows)]
fn avaa(ipc: &Path) -> Option<(Box<dyn Read + Send>, Box<dyn Write + Send>)> {
    let f = std::fs::OpenOptions::new().read(true).write(true).open(ipc).ok()?;
    let w = f.try_clone().ok()?;
    Some((Box::new(f), Box::new(w)))
}

fn keskustele(lukija: Box<dyn Read + Send>, mut kirjoittaja: Box<dyn Write + Send>) -> Option<Vastaus> {
    let mut pyynnot = String::new();
    for (id, p) in [(1, "time-pos"), (2, "duration"), (3, "pause")] {
        pyynnot.push_str(&json!({ "command": ["get_property", p], "request_id": id }).to_string());
        pyynnot.push('\n');
    }
    kirjoittaja.write_all(pyynnot.as_bytes()).ok()?;
    kirjoittaja.flush().ok()?;
    let mut lukija = BufReader::new(lukija);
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
        Toisto { url: url.into(), otsikko: "Elokuva\n--vo=null".into(), alku: 12.5, aid: Some(2), tekstitykset: vec![], sid: None, teksti: None, ei_tekstia: false, alaotsikko: None, kuva: None, seuraava: false }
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

    /// 0.42.3: valittu tekstitysraita vain sallituissa muodoissa; vanha palvelin ei lähetä kenttää.
    #[test]
    fn tekstitysraita() {
        let args = |sid: serde_json::Value| -> Vec<String> {
            let mut t = toisto("https://media.example.org/a");
            t.sid = Some(sid);
            Mpv::komento(Path::new("/usr/bin/mpv"), Path::new("/tmp/s.sock"), &palvelin(), &t)
                .unwrap()
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect()
        };
        assert!(args(serde_json::json!(3)).contains(&"--sid=3".to_string()));
        assert!(args(serde_json::json!("no")).contains(&"--sid=no".to_string()));
        for huono in [serde_json::json!(0), serde_json::json!(100), serde_json::json!(-1), serde_json::json!("auto --script=/tmp/x"), serde_json::json!([1]), serde_json::json!(1.5)] {
            assert!(!args(huono.clone()).iter().any(|a| a.starts_with("--sid")), "{huono}");
        }
        let t: Toisto = serde_json::from_str(r#"{"url":"https://media.example.org/a","otsikko":"x","alku":0}"#).unwrap();
        assert!(t.sid.is_none() && t.sid_valinta().is_none());
        let t: Toisto = serde_json::from_str(r#"{"url":"https://media.example.org/a","otsikko":"x","alku":0,"sid":2}"#).unwrap();
        assert_eq!(t.sid_valinta().as_deref(), Some("2"));
    }

    #[test]
    fn paketin_mpv_ensin() {
        let r = Path::new("/sovellus/resurssit");
        let e = ehdokkaat(Some(r));
        assert_eq!(e[0], r.join("mpv").join(OHJELMA));
        assert!(e[1].ends_with("mpv.app/Contents/MacOS/mpv"));
        if cfg!(target_os = "macos") {
            assert!(e.iter().any(|p| p == Path::new("/opt/homebrew/bin/mpv")));
        }
    }

    #[test]
    fn ipc_osoite_alustan_mukaan() {
        let o = ipc_osoite().to_string_lossy().into_owned();
        if cfg!(windows) {
            assert!(o.starts_with(r"\\.\pipe\deplex-mpv-"), "{o}");
        } else {
            assert!(o.ends_with(".sock"));
        }
    }

    /// Oikea mpv (CI: DEPLEX_TESTI_MPV=<polku>): IPC toimii tällä alustalla (pistoke tai nimetty putki).
    #[test]
    #[ignore]
    fn oikea_mpv_vastaa() {
        let ohjelma = PathBuf::from(std::env::var("DEPLEX_TESTI_MPV").expect("DEPLEX_TESTI_MPV"));
        let ipc = ipc_osoite();
        siivoa(&ipc);
        let mut lapsi = Command::new(&ohjelma)
            .args(["--idle=yes", "--no-terminal", "--vo=null", "--ao=null", "--pause"])
            .arg(format!("--input-ipc-server={}", ipc.display()))
            .stdin(Stdio::null())
            .spawn()
            .expect("mpv");
        let mut vastaus = None;
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(200));
            vastaus = kysy(&ipc);
            if vastaus.is_some() {
                break;
            }
        }
        let _ = lapsi.kill();
        let _ = lapsi.wait();
        siivoa(&ipc);
        let (_, _, tauko) = vastaus.expect("mpv ei vastannut IPC:hen");
        assert_eq!(tauko, Some(true));
    }
}
