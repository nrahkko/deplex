//! Matkaversioiden tekijä (Deplex 0.28.0, Median 1.14.0:sta): offline-katseluun sopiva MP4. Ajetaan omana
//! konttinaan `deplex-matka` (deploy/compose.matka.yaml).
//!
//! Kontti ajetaan Jellyfinin kuvasta, koska siinä on valmiina jellyfin-ffmpeg ja näytönohjainten tuki
//! (NVENC, VA-API). Kontilla ei ole verkkoa. Se näkee kirjastokansiot vain luku -tilassa samoilla poluilla
//! kuin Jellyfin (`MATKA_JUURET`) ja matkakansion (`MATKA_KANSIO`), johon ydin kirjoittaa pyynnöt.
//!
//! Pyyntö kertoo vain lähdetiedoston, valitut raidat ja tavan (kopio vai muunnos). Komentorivin rakentaa
//! tämä tiedosto, ei ydin, joten pyyntö ei voi ajaa mitään muuta kuin ffmpegin näillä asetuksilla.
//!
//! Kansiot: `jono/` (ytimen pyynnöt) → `tyo/` (käsittelyssä) → `valmis/<avain>.mp4`; `tila/<avain>.json`
//! (edistys), `tulos/<avain>.json` (ytimelle), `peru/<avain>` (ydin perui). Yksi työ kerrallaan.

use std::{
    fs,
    io::{BufRead, BufReader},
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

/// Lokirivi stderriin (kontin loki); ei raskaita riippuvuuksia.
pub fn loki(viesti: &str) {
    eprintln!("deplex-matka: {viesti}");
}

const KIERROS: Duration = Duration::from_secs(5);
const SYDAN: &str = ".elossa";
/// Sallitut kooderit: prosessori, NVIDIA (NVENC) sekä Intel ja AMD (VA-API).
pub const KOODERIT: [&str; 3] = ["libx264", "h264_nvenc", "h264_vaapi"];
const PAATTEET: [&str; 12] = ["mkv", "mp4", "m4v", "avi", "ts", "m2ts", "mpg", "mpeg", "mov", "wmv", "webm", "flv"];

#[derive(Deserialize, Serialize, Debug, Clone, PartialEq)]
pub struct Pyynto {
    pub id: String,
    /// Lähdetiedosto Jellyfinin polulla (sama kontin sisällä).
    pub tulo: String,
    /// Kuvaraidan ja ääniraidan indeksit tiedostossa (Jellyfinin `Index`).
    pub kuva: u32,
    pub aani: Option<u32>,
    /// "kopio" (kuva sellaisenaan) tai "muunnos" (H.264).
    pub tapa: String,
    /// HEVC-kopio tarvitsee hvc1-merkinnän, jotta iPhone toistaa sen.
    #[serde(default)]
    pub hevc: bool,
    /// Pienennys 1080p:hen (4K).
    #[serde(default)]
    pub pienenna: bool,
    #[serde(default)]
    pub lomitettu: bool,
    /// Kesto sekunteina edistystä varten.
    #[serde(default)]
    pub kesto: f64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Tulos {
    pub id: String,
    pub ok: bool,
    pub virhe: Option<String>,
    pub koko: u64,
    /// Käytetty kooderi ("kopio", "h264_nvenc", "libx264").
    pub kooderi: Option<String>,
    pub sekunnit: u64,
}

pub struct Asetukset {
    pub kansio: PathBuf,
    pub juuret: Vec<PathBuf>,
    pub ffmpeg: PathBuf,
    /// Ensisijainen kooderi; libx264 on aina varalla.
    pub kooderi: String,
    /// VA-API-laite (`MATKA_VAAPI_LAITE`, oletus /dev/dri/renderD128).
    pub vaapi: PathBuf,
}

fn env(n: &str) -> Option<String> {
    std::env::var(n).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn polku(s: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(s.trim_end_matches('/'));
    if !p.is_absolute() || p.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)) || p == Path::new("/") {
        return Err(format!("kelvoton polku {s:?}"));
    }
    Ok(p)
}

pub fn asetukset_ymparistosta() -> Result<Asetukset, String> {
    let kansio = polku(&env("MATKA_KANSIO").unwrap_or_else(|| "/matka".into()))?;
    let juuret = env("MATKA_JUURET")
        .ok_or("MATKA_JUURET puuttuu")?
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(polku)
        .collect::<Result<Vec<_>, _>>()?;
    if juuret.is_empty() {
        return Err("MATKA_JUURET on tyhjä".into());
    }
    if juuret.iter().any(|j| j.starts_with(&kansio) || kansio.starts_with(j)) {
        return Err("matkakansio ja kirjastokansio eivät saa olla sisäkkäin".into());
    }
    let ffmpeg = polku(&env("MATKA_FFMPEG").unwrap_or_else(|| "/usr/lib/jellyfin-ffmpeg/ffmpeg".into()))?;
    let kooderi = env("MATKA_KOODERI").unwrap_or_else(|| "libx264".into());
    if !KOODERIT.contains(&kooderi.as_str()) {
        return Err(format!("MATKA_KOODERI {kooderi} ei kelpaa ({})", KOODERIT.join(", ")));
    }
    let vaapi = polku(&env("MATKA_VAAPI_LAITE").unwrap_or_else(|| "/dev/dri/renderD128".into()))?;
    Ok(Asetukset { kansio, juuret, ffmpeg, kooderi, vaapi })
}

pub fn kelvollinen_id(s: &str) -> bool {
    (8..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// Tarkistaa pyynnön: lähde on tavallinen tiedosto jonkin kirjastokansion alla, ilman linkkejä, tunnettu pääte.
pub fn tarkista(a: &Asetukset, p: &Pyynto) -> Result<PathBuf, String> {
    if !kelvollinen_id(&p.id) {
        return Err("kelvoton tunniste".into());
    }
    if !["kopio", "muunnos"].contains(&p.tapa.as_str()) {
        return Err("kelvoton tapa".into());
    }
    if p.kuva > 99 || p.aani.is_some_and(|x| x > 99) {
        return Err("kelvoton raita".into());
    }
    if p.tulo.len() > 1024 || p.tulo.chars().any(char::is_control) {
        return Err("kelvoton polku".into());
    }
    let tulo = PathBuf::from(&p.tulo);
    if !tulo.is_absolute() || tulo.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)) {
        return Err("polun pitää olla absoluuttinen ilman . ja .. -osia".into());
    }
    let juuri = a.juuret.iter().find(|j| tulo.starts_with(j) && tulo != **j).ok_or("lähde ei ole kirjastokansiossa")?;
    let paate = tulo.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    if !PAATTEET.contains(&paate.as_str()) {
        return Err(format!("lähteen pääte {paate:?} ei kelpaa"));
    }
    let rel = tulo.strip_prefix(juuri).map_err(|_| "lähde ei ole juuren alla")?;
    let mut nyky = juuri.clone();
    for osa in rel.components() {
        nyky.push(osa);
        let m = fs::symlink_metadata(&nyky).map_err(|e| format!("lähdettä ei löydy: {e}"))?;
        if m.file_type().is_symlink() {
            return Err("linkki lähteen polussa".into());
        }
    }
    if !fs::metadata(&tulo).map(|m| m.is_file()).unwrap_or(false) {
        return Err("lähde ei ole tavallinen tiedosto".into());
    }
    Ok(tulo)
}

/// ffmpegin argumentit. Ääni on aina AAC-stereo; tekstitykset tekee ydin erikseen (WebVTT).
/// `vaapi` on VA-API-laite (käytetään vain kooderilla h264_vaapi).
pub fn argumentit(p: &Pyynto, tulo: &Path, ulos: &Path, kooderi: &str, vaapi: &Path) -> Vec<String> {
    let mut a: Vec<String> = ["-nostdin", "-hide_banner", "-loglevel", "error", "-nostats", "-progress", "pipe:1", "-y"].iter().map(|s| s.to_string()).collect();
    if p.tapa == "muunnos" && kooderi == "h264_vaapi" {
        a.extend(["-vaapi_device".into(), vaapi.to_string_lossy().into_owned()]);
    }
    a.extend(["-fflags".into(), "+genpts".into(), "-i".into(), tulo.to_string_lossy().into_owned()]);
    a.extend(["-map".into(), format!("0:{}", p.kuva)]);
    if let Some(n) = p.aani {
        a.extend(["-map".into(), format!("0:{n}")]);
    }
    a.extend(["-map_metadata".into(), "-1".into(), "-map_chapters".into(), "0".into(), "-sn".into(), "-dn".into()]);
    if p.tapa == "kopio" {
        a.extend(["-c:v".into(), "copy".into()]);
        if p.hevc {
            a.extend(["-tag:v".into(), "hvc1".into()]);
        }
    } else {
        let mut suotimet = Vec::new();
        if p.lomitettu {
            suotimet.push("yadif=0:-1:1".to_string());
        }
        suotimet.push(if p.pienenna { "scale=-2:1080".into() } else { "scale=trunc(iw/2)*2:trunc(ih/2)*2".to_string() });
        if kooderi == "h264_vaapi" {
            suotimet.push("format=nv12".into());
            suotimet.push("hwupload".into());
        } else {
            suotimet.push("format=yuv420p".into());
        }
        a.extend(["-vf".into(), suotimet.join(",")]);
        match kooderi {
            "h264_nvenc" => a.extend(
                ["-c:v", "h264_nvenc", "-preset", "p5", "-rc", "vbr", "-cq", "23", "-b:v", "0", "-maxrate", "8M", "-bufsize", "16M", "-profile:v", "high"]
                    .iter()
                    .map(|s| s.to_string()),
            ),
            "h264_vaapi" => a.extend(["-c:v", "h264_vaapi", "-qp", "23", "-profile:v", "high"].iter().map(|s| s.to_string())),
            _ => a.extend(
                ["-c:v", "libx264", "-preset", "veryfast", "-crf", "21", "-maxrate", "8M", "-bufsize", "16M", "-profile:v", "high", "-threads", "2"]
                    .iter()
                    .map(|s| s.to_string()),
            ),
        }
    }
    if p.aani.is_some() {
        a.extend(["-c:a", "aac", "-ac", "2", "-b:a", "160k"].iter().map(|s| s.to_string()));
    }
    a.extend(["-avoid_negative_ts", "make_zero", "-movflags", "+faststart", "-f", "mp4"].iter().map(|s| s.to_string()));
    a.push(ulos.to_string_lossy().into_owned());
    a
}

fn kirjoita_atomisesti(tiedosto: &Path, data: &[u8]) {
    let tmp = tiedosto.with_extension("tmp");
    if fs::write(&tmp, data).is_ok() {
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o640));
        let _ = fs::rename(&tmp, tiedosto);
    }
}

fn kirjoita_tulos(a: &Asetukset, t: &Tulos) {
    kirjoita_atomisesti(&a.kansio.join("tulos").join(format!("{}.json", t.id)), &serde_json::to_vec(t).unwrap_or_default());
}

enum Ajo {
    Ok,
    Peruttu,
    Virhe(String),
}

/// Ajaa ffmpegin, kirjoittaa edistyksen ja katkaisee työn, jos ydin perui sen.
fn aja_ffmpeg(a: &Asetukset, p: &Pyynto, args: &[String]) -> Ajo {
    let nice = Path::new("/usr/bin/nice").exists();
    let mut cmd = if nice {
        let mut c = Command::new("/usr/bin/nice");
        c.arg("-n").arg("10").arg(&a.ffmpeg);
        c
    } else {
        Command::new(&a.ffmpeg)
    };
    let lapsi = cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut lapsi = match lapsi {
        Ok(l) => l,
        Err(e) => return Ajo::Virhe(format!("ffmpegin käynnistys: {e}")),
    };
    let stderr = lapsi.stderr.take();
    let virheet = std::thread::spawn(move || {
        let mut rivit: Vec<String> = Vec::new();
        if let Some(s) = stderr {
            for r in BufReader::new(s).lines().map_while(Result::ok) {
                rivit.push(r);
                if rivit.len() > 20 {
                    rivit.remove(0);
                }
            }
        }
        rivit.join(" | ")
    });
    let tila = a.kansio.join("tila").join(format!("{}.json", p.id));
    let peru = a.kansio.join("peru").join(&p.id);
    let mut viime = Instant::now() - Duration::from_secs(10);
    let mut peruttu = false;
    if let Some(out) = lapsi.stdout.take() {
        for r in BufReader::new(out).lines().map_while(Result::ok) {
            if viime.elapsed() < Duration::from_secs(2) {
                continue;
            }
            if let Some(us) = r.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok()) {
                viime = Instant::now();
                let edistys = if p.kesto > 0.0 { (us / 1e6 / p.kesto).clamp(0.0, 0.999) } else { 0.0 };
                kirjoita_atomisesti(&tila, serde_json::json!({ "edistys": edistys }).to_string().as_bytes());
                let _ = fs::write(a.kansio.join("tulos").join(SYDAN), b"");
                if peru.exists() {
                    peruttu = true;
                    let _ = lapsi.kill();
                    break;
                }
            }
        }
    }
    let status = lapsi.wait();
    let virheteksti = virheet.join().unwrap_or_default();
    let _ = fs::remove_file(&tila);
    if peruttu || peru.exists() {
        return Ajo::Peruttu;
    }
    match status {
        Ok(s) if s.success() => Ajo::Ok,
        Ok(s) => Ajo::Virhe(format!("ffmpeg päättyi ({s}): {}", virheteksti.chars().take(400).collect::<String>())),
        Err(e) => Ajo::Virhe(format!("ffmpeg: {e}")),
    }
}

/// Tekee yhden matkaversion. NVENC-muunnoksen epäonnistuessa yritetään kerran libx264:llä.
pub fn tee(a: &Asetukset, p: &Pyynto) -> Tulos {
    let alku = Instant::now();
    let virhe = |v: String| Tulos { id: p.id.clone(), ok: false, virhe: Some(v), koko: 0, kooderi: None, sekunnit: alku.elapsed().as_secs() };
    let tulo = match tarkista(a, p) {
        Ok(t) => t,
        Err(e) => return virhe(e),
    };
    let _ = fs::create_dir_all(a.kansio.join("valmis"));
    let osa = a.kansio.join("tyo").join(format!("{}.mp4", p.id));
    let valmis = a.kansio.join("valmis").join(format!("{}.mp4", p.id));
    let mut kooderit = vec![if p.tapa == "kopio" { "kopio".to_string() } else { a.kooderi.clone() }];
    if p.tapa == "muunnos" && a.kooderi != "libx264" {
        kooderit.push("libx264".into());
    }
    let mut viimeisin = String::new();
    for k in kooderit {
        let _ = fs::remove_file(&osa);
        let args = argumentit(p, &tulo, &osa, &k, &a.vaapi);
        match aja_ffmpeg(a, p, &args) {
            Ajo::Ok => {
                let koko = fs::metadata(&osa).map(|m| m.len()).unwrap_or(0);
                if koko == 0 {
                    viimeisin = "ffmpeg ei tuottanut tiedostoa".into();
                    continue;
                }
                let _ = fs::set_permissions(&osa, fs::Permissions::from_mode(0o640));
                if let Err(e) = fs::rename(&osa, &valmis) {
                    let _ = fs::remove_file(&osa);
                    return virhe(format!("valmiin nimeäminen: {e}"));
                }
                loki(&format!("valmis {} tapa={} kooderi={k} koko={koko} sekunnit={}", p.id, p.tapa, alku.elapsed().as_secs()));
                return Tulos { id: p.id.clone(), ok: true, virhe: None, koko, kooderi: Some(k), sekunnit: alku.elapsed().as_secs() };
            }
            Ajo::Peruttu => {
                let _ = fs::remove_file(&osa);
                return virhe("peruttu".into());
            }
            Ajo::Virhe(v) => {
                loki(&format!("epäonnistui {} kooderi={k}: {v}", p.id));
                viimeisin = v;
            }
        }
    }
    let _ = fs::remove_file(&osa);
    virhe(viimeisin)
}

fn lue_pyynto(f: &Path) -> Option<Pyynto> {
    fs::metadata(f)
        .ok()
        .filter(|m| m.is_file() && m.len() <= 16 * 1024)
        .and_then(|_| fs::read(f).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
}

/// Jonon vanhin pyyntö (muokkausajan mukaan).
fn seuraava(a: &Asetukset) -> Option<PathBuf> {
    let lista = fs::read_dir(a.kansio.join("jono")).ok()?;
    lista
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p)))
        .min()
        .map(|(_, p)| p)
}

/// Yksi kierros: enintään yksi työ. Palauttaa, tehtiinkö jotain.
pub fn kierros(a: &Asetukset) -> bool {
    for d in ["jono", "tyo", "valmis", "tila", "tulos", "peru"] {
        let _ = fs::create_dir_all(a.kansio.join(d));
    }
    let _ = fs::write(a.kansio.join("tulos").join(SYDAN), b"");
    let Some(f) = seuraava(a) else { return false };
    let pyynto = lue_pyynto(&f);
    let stem = f.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
    let Some(p) = pyynto.filter(|p| kelvollinen_id(&p.id) && p.id == stem) else {
        loki(&format!("kelvoton pyyntö ohitettu: {}", f.display()));
        let _ = fs::remove_file(&f);
        return true;
    };
    // Työn ajaksi pyyntö kansioon tyo/, jotta uudelleenkäynnistys jatkaa sen.
    let kesken = a.kansio.join("tyo").join(format!("{}.json", p.id));
    if fs::rename(&f, &kesken).is_err() {
        let _ = fs::remove_file(&f);
        return true;
    }
    let tulos = if a.kansio.join("peru").join(&p.id).exists() { Tulos { id: p.id.clone(), ok: false, virhe: Some("peruttu".into()), koko: 0, kooderi: None, sekunnit: 0 } } else { tee(a, &p) };
    kirjoita_tulos(a, &tulos);
    let _ = fs::remove_file(&kesken);
    let _ = fs::remove_file(a.kansio.join("peru").join(&p.id));
    true
}

/// Käynnistyksessä keskeneräiset työt takaisin jonoon ja jäänteet pois.
pub fn siivoa_kaynnistyksessa(a: &Asetukset) {
    let Ok(lista) = fs::read_dir(a.kansio.join("tyo")) else { return };
    for e in lista.flatten() {
        let p = e.path();
        match p.extension().and_then(|x| x.to_str()) {
            Some("json") => {
                if let Some(n) = p.file_name() {
                    let _ = fs::rename(&p, a.kansio.join("jono").join(n));
                }
            }
            _ => {
                let _ = fs::remove_file(&p);
            }
        }
    }
    if let Ok(lista) = fs::read_dir(a.kansio.join("tila")) {
        for e in lista.flatten() {
            let _ = fs::remove_file(e.path());
        }
    }
}

pub fn aja() -> ExitCode {
    let a = match asetukset_ymparistosta() {
        Ok(a) => a,
        Err(e) => {
            loki(&format!("asetukset: {e}"));
            return ExitCode::FAILURE;
        }
    };
    for d in ["jono", "tyo", "valmis", "tila", "tulos", "peru"] {
        let _ = fs::create_dir_all(a.kansio.join(d));
    }
    siivoa_kaynnistyksessa(&a);
    // Sydän omassa säikeessään: pitkä työ (esim. +faststart-siirto lopussa) ei saa näyttää kuolleelta.
    let sydan = a.kansio.join("tulos").join(SYDAN);
    std::thread::spawn(move || loop {
        let _ = fs::write(&sydan, b"");
        std::thread::sleep(Duration::from_secs(30));
    });
    loki(&format!("käynnissä: juuria {}, kooderi {}, ffmpeg {}", a.juuret.len(), a.kooderi, a.ffmpeg.display()));
    loop {
        if !kierros(&a) {
            std::thread::sleep(KIERROS);
        }
    }
}

/// Terveystarkistus: sydän päivittynyt kahden minuutin sisällä (työn aikana edistys päivittää sitä).
pub fn terve() -> ExitCode {
    let kansio = PathBuf::from(env("MATKA_KANSIO").unwrap_or_else(|| "/matka".into()));
    let ok = fs::metadata(kansio.join("tulos").join(SYDAN)).ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|d| d < Duration::from_secs(120));
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ymparisto(nimi: &str) -> (PathBuf, Asetukset) {
        let juuri = std::env::temp_dir().join(format!("matkatesti-{nimi}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&juuri);
        fs::create_dir_all(juuri.join("media/elokuvat/X")).unwrap();
        fs::create_dir_all(juuri.join("matka")).unwrap();
        let a = Asetukset { kansio: juuri.join("matka"), juuret: vec![juuri.join("media/elokuvat")], ffmpeg: "/usr/bin/false".into(), kooderi: "libx264".into(), vaapi: "/dev/dri/renderD128".into() };
        (juuri, a)
    }

    fn pyynto(tulo: &Path) -> Pyynto {
        Pyynto { id: "0123456789abcdef01234567".into(), tulo: tulo.to_string_lossy().into(), kuva: 0, aani: Some(1), tapa: "kopio".into(), hevc: false, pienenna: false, lomitettu: false, kesto: 60.0 }
    }

    #[test]
    fn tarkistus() {
        let (j, a) = ymparisto("tarkistus");
        let f = j.join("media/elokuvat/X/X.mkv");
        fs::write(&f, b"x").unwrap();
        assert!(tarkista(&a, &pyynto(&f)).is_ok());
        let mut p = pyynto(&f);
        p.id = "../../etc".into();
        assert!(tarkista(&a, &p).is_err(), "tunniste");
        let mut p = pyynto(&f);
        p.tapa = "-vf".into();
        assert!(tarkista(&a, &p).is_err(), "tapa");
        let ulko = j.join("muu.mkv");
        fs::write(&ulko, b"x").unwrap();
        assert!(tarkista(&a, &pyynto(&ulko)).is_err(), "kirjaston ulkopuolella");
        let p = pyynto(&j.join("media/elokuvat/X/../../../muu.mkv"));
        assert!(tarkista(&a, &p).is_err(), "..");
        let txt = j.join("media/elokuvat/X/X.txt");
        fs::write(&txt, b"x").unwrap();
        assert!(tarkista(&a, &pyynto(&txt)).is_err(), "pääte");
        std::os::unix::fs::symlink(&ulko, j.join("media/elokuvat/X/linkki.mkv")).unwrap();
        assert!(tarkista(&a, &pyynto(&j.join("media/elokuvat/X/linkki.mkv"))).is_err(), "linkki");
        assert!(tarkista(&a, &pyynto(&j.join("media/elokuvat/X/puuttuu.mkv"))).is_err(), "puuttuu");
    }

    #[test]
    fn argumentit_kopio_ja_muunnos() {
        let mut p = pyynto(Path::new("/m/a.mkv"));
        p.hevc = true;
        let a = argumentit(&p, Path::new("/m/a.mkv"), Path::new("/o.mp4"), "kopio", Path::new("/dev/dri/renderD128")).join(" ");
        assert!(a.contains("-map 0:0 -map 0:1"), "{a}");
        assert!(a.contains("-c:v copy -tag:v hvc1"), "{a}");
        assert!(a.contains("-c:a aac -ac 2"), "{a}");
        assert!(a.contains("-movflags +faststart -f mp4 /o.mp4"), "{a}");
        p.tapa = "muunnos".into();
        p.pienenna = true;
        p.lomitettu = true;
        let a = argumentit(&p, Path::new("/m/a.mkv"), Path::new("/o.mp4"), "h264_nvenc", Path::new("/dev/dri/renderD128")).join(" ");
        assert!(a.contains("-vf yadif=0:-1:1,scale=-2:1080,format=yuv420p"), "{a}");
        assert!(a.contains("-c:v h264_nvenc"), "{a}");
        p.aani = None;
        let a = argumentit(&p, Path::new("/m/a.mkv"), Path::new("/o.mp4"), "libx264", Path::new("/dev/dri/renderD128")).join(" ");
        assert!(a.contains("-c:v libx264") && !a.contains("-c:a"), "{a}");
        let a = argumentit(&p, Path::new("/m/a.mkv"), Path::new("/o.mp4"), "h264_vaapi", Path::new("/dev/dri/renderD129")).join(" ");
        assert!(a.starts_with("-nostdin") && a.contains("-vaapi_device /dev/dri/renderD129 -fflags"), "{a}");
        assert!(a.contains("format=nv12,hwupload -c:v h264_vaapi"), "{a}");
    }

    #[test]
    fn epaonnistunut_ffmpeg_antaa_virheen_ja_jono_tyhjenee() {
        let (j, a) = ymparisto("virhe");
        let f = j.join("media/elokuvat/X/X.mkv");
        fs::write(&f, b"x").unwrap();
        fs::create_dir_all(a.kansio.join("jono")).unwrap();
        let p = pyynto(&f);
        fs::write(a.kansio.join("jono").join(format!("{}.json", p.id)), serde_json::to_vec(&p).unwrap()).unwrap();
        assert!(kierros(&a));
        let t: Tulos = serde_json::from_slice(&fs::read(a.kansio.join("tulos").join(format!("{}.json", p.id))).unwrap()).unwrap();
        assert!(!t.ok && t.virhe.is_some(), "{t:?}");
        assert!(fs::read_dir(a.kansio.join("jono")).unwrap().next().is_none());
        assert!(fs::read_dir(a.kansio.join("tyo")).unwrap().next().is_none());
        assert!(!kierros(&a), "tyhjä jono");
    }

    #[test]
    fn kaynnistys_palauttaa_keskeneraiset() {
        let (_j, a) = ymparisto("kesken");
        for d in ["jono", "tyo", "tila"] {
            fs::create_dir_all(a.kansio.join(d)).unwrap();
        }
        fs::write(a.kansio.join("tyo/abcdef0123456789.json"), b"{}").unwrap();
        fs::write(a.kansio.join("tyo/abcdef0123456789.mp4"), b"osa").unwrap();
        fs::write(a.kansio.join("tila/abcdef0123456789.json"), b"{}").unwrap();
        siivoa_kaynnistyksessa(&a);
        assert!(a.kansio.join("jono/abcdef0123456789.json").exists());
        assert!(!a.kansio.join("tyo/abcdef0123456789.mp4").exists());
        assert!(!a.kansio.join("tila/abcdef0123456789.json").exists());
    }
}
