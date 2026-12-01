//! deplex-teksti (beta.64, päätös 11.11.2026, A2): suoran TV:n tekstittäjä.
//!
//! Jellyfin ei anna tekstitystä suoraan antennilähetykseen: se karsii lähetyksen raidat yhteen kuvaan
//! ja yhteen ääneen (mitattu 11.11.2026, projektin muistiinpano).
//! Tämä pieni palvelin lukee kanavan antennilaitteelta (VBox), piirtää DVB-tekstityksen kuvaan ffmpegillä
//! ja antaa tuloksen MPEG-TS-virtana. Jellyfin näkee sen tavallisena kanavana (`vbox.m3u`, numerot 913–),
//! ja ydin avaa sen, kun katsoja haluaa tekstityksen.
//!
//! * `GET /k/<kanavan nimi>`: lähetys. Vain `TEKSTI_KANAVAT`-listan nimet. Yksi ffmpeg per katselu;
//!   ffmpeg lopetetaan, kun lukija (Jellyfin) sulkee yhteyden.
//! * `GET /a/<kanavan nimi>`: äänikorjaus (0.1.0-beta.68, päätös 17.11.2026, A). VBox merkitsee TV5 HD:n ja
//!   Kutonen HD:n HE-AAC-äänen (LATM) MPEG-ääneksi, joten Jellyfin ei saa ääntä purettua eikä kanava käynnisty
//!  . Tämä polku lukee kanavan
//!   oikealla äänimuodolla ja kopioi kuvan ja äänen sellaisenaan uuteen MPEG-TS-virtaan, jossa ääni on merkitty
//!   oikein. Ei muunnosta, ei näytönohjainta. Vain `TEKSTI_AANIKORJAUS`-listan kanavat (`nimi=muoto`).
//! * `GET /terve`: tila.
//!
//! Ei riippuvuuksia (vain std): palvelin on pieni, eikä siinä ole salaisuuksia eikä tilaa.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

struct Asetukset {
    lahde: String,
    kanavat: Vec<String>,
    ffmpeg: String,
    enintaan: usize,
    gpu: bool,
    bittinopeus: String,
    /// Äänikorjattavat kanavat: (VBoxin kanavanimi, äänen oikea muoto ffmpegin nimellä).
    aanikorjaus: Vec<(String, String)>,
    aani_enintaan: usize,
}

/// Äänikorjauksen sallitut muodot (ffmpegin purkajan nimi). Lista on suljettu: arvo päätyy ffmpegin valitsimeksi.
const AANIMUODOT: [&str; 4] = ["aac_latm", "aac", "mp2", "ac3"];

/// `TV5 HD=aac_latm,Kutonen HD=aac_latm` → parit. Virheellinen kohta → `Err(kohta)`.
fn jasenna_aanikorjaus(arvo: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for kohta in arvo.split(',').map(str::trim).filter(|k| !k.is_empty()) {
        let (nimi, muoto) = kohta.rsplit_once('=').ok_or_else(|| kohta.to_string())?;
        let (nimi, muoto) = (nimi.trim(), muoto.trim());
        if !nimi_kelpaa(nimi) || !AANIMUODOT.contains(&muoto) || out.iter().any(|(n, _): &(String, String)| n == nimi) {
            return Err(kohta.to_string());
        }
        out.push((nimi.to_string(), muoto.to_string()));
    }
    Ok(out)
}

/// Äänikorjauksen valitsimet: lähde luetaan annetulla äänimuodolla, kuva ja ääni kopioidaan sellaisenaan.
/// Lähetyksen omat aikaleimat säilyvät (`-copyts`), jotta kuva ja ääni pysyvät tahdissa kuten lähteessä.
/// Lyhyt tunnistusaika: äänimuoto on annettu ja kuvan tiedot tulevat ensimmäisestä avainkuvasta. Mitattu 17.11.2026
/// TV5 HD:llä: ensimmäinen tavu 2,1 s (2 s tunnistuksella 3,5 s; VBox suoraan 1,3 s).
fn aani_valitsimet(osoite: &str, muoto: &str) -> Vec<String> {
    ["-hide_banner", "-nostdin", "-v", "error", "-fflags", "+genpts+discardcorrupt", "-rw_timeout", "15000000", "-analyzeduration", "500000", "-probesize", "1000000",
        "-c:a", muoto, "-i", osoite, "-map", "0:v:0", "-map", "0:a:0", "-c", "copy", "-copyts", "-muxdelay", "0", "-muxpreload", "0",
        "-flush_packets", "1", "-f", "mpegts", "pipe:1"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

fn env_tai(nimi: &str, oletus: &str) -> String {
    std::env::var(nimi).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).unwrap_or_else(|| oletus.to_string())
}

fn loki(viesti: &str) {
    println!("deplex-teksti: {viesti}");
}

/// Prosenttikoodauksen purku (`MTV3%20HD` → `MTV3 HD`). Virheellinen koodaus → `None`.
fn pura(polku: &str) -> Option<String> {
    let b = polku.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = b.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Kanavan nimi lähteen osoitteeksi. Nimi on jo tarkistettu sallittujen listasta.
fn koodaa(nimi: &str) -> String {
    nimi.bytes()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.') { (c as char).to_string() } else { format!("%{c:02X}") })
        .collect()
}

fn nimi_kelpaa(n: &str) -> bool {
    !n.is_empty() && n.len() <= 64 && n.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '+'))
}

/// ffmpegin valitsimet. Näytönohjaimella (oletus) purku, lomituksen poisto, tekstityksen piirto ja koodaus
/// tehdään kaikki ohjaimella: mitattu 11.11.2026 Quadro P2000:lla noin 4 % ohjaimesta ja 7 % yhdestä ytimestä.
fn ffmpeg_valitsimet(a: &Asetukset, osoite: &str) -> Vec<String> {
    let mut v: Vec<String> = ["-hide_banner", "-nostdin", "-v", "error"].iter().map(|s| s.to_string()).collect();
    let mut lisaa = |osat: &[&str]| v.extend(osat.iter().map(|s| s.to_string()));
    if a.gpu {
        lisaa(&["-init_hw_device", "cuda=cu:0", "-filter_hw_device", "cu", "-hwaccel", "cuda", "-hwaccel_output_format", "cuda"]);
    }
    lisaa(&["-rw_timeout", "15000000", "-analyzeduration", "2000000", "-i", osoite]);
    let suodin = if a.gpu {
        "[0:v:0]yadif_cuda=0:-1:0[v];[0:s:0]scale=1920:1080,format=yuva420p,hwupload=derive_device=cuda[s];[v][s]overlay_cuda=eof_action=pass:repeatlast=0[o]"
    } else {
        "[0:v:0]yadif[v];[v][0:s:0]overlay=eof_action=pass:repeatlast=0[o]"
    };
    lisaa(&["-filter_complex", suodin, "-map", "[o]", "-map", "0:a:0"]);
    if a.gpu {
        lisaa(&["-c:v", "h264_nvenc", "-preset", "p4"]);
    } else {
        lisaa(&["-c:v", "libx264", "-preset", "veryfast"]);
    }
    let b = a.bittinopeus.as_str();
    lisaa(&["-b:v", b, "-maxrate", b, "-bufsize", b, "-g", "50", "-c:a", "copy", "-f", "mpegts", "pipe:1"]);
    v
}

fn vastaa(s: &mut TcpStream, tila: &str, tyyppi: &str, runko: &str) {
    let _ = write!(s, "HTTP/1.1 {tila}\r\nContent-Type: {tyyppi}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{runko}", runko.len());
}

/// Pyyntörivi (`GET /polku HTTP/1.1`) ja otsakkeiden ohitus. Enintään 8 kt.
fn lue_pyynto(s: &TcpStream) -> Option<(String, String)> {
    let mut r = BufReader::new(s.try_clone().ok()?).take(8192);
    let mut rivi = String::new();
    r.read_line(&mut rivi).ok()?;
    let mut osat = rivi.split_whitespace();
    let (metodi, polku) = (osat.next()?.to_string(), osat.next()?.to_string());
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).ok()? == 0 || h == "\r\n" || h == "\n" {
            break;
        }
    }
    Some((metodi, polku))
}

struct Paikka(Arc<AtomicUsize>);
impl Drop for Paikka {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn lopeta(lapsi: &mut Child) {
    let _ = lapsi.kill();
    let _ = lapsi.wait();
}

/// `aani`: `Some(muoto)` = äänikorjaus (kopiointi), `None` = tekstityksen piirto. Kummallakin oma paikkalaskurinsa.
fn laheta(a: &Asetukset, s: &mut TcpStream, nimi: &str, aani: Option<&str>, kaynnissa: &Arc<AtomicUsize>) {
    let (enintaan, laji) = if aani.is_some() { (a.aani_enintaan, "aani") } else { (a.enintaan, "teksti") };
    if kaynnissa.fetch_add(1, Ordering::SeqCst) >= enintaan {
        kaynnissa.fetch_sub(1, Ordering::SeqCst);
        loki(&format!("hylätty laji={laji} kanava={nimi:?} syy=\"paikat käytössä\" enintaan={enintaan}"));
        return vastaa(s, "503 Service Unavailable", "text/plain; charset=utf-8", "lähetyspaikat ovat käytössä\n");
    }
    let _paikka = Paikka(kaynnissa.clone());
    let osoite = format!("{}/{}", a.lahde, koodaa(nimi));
    let valitsimet = match aani {
        Some(muoto) => aani_valitsimet(&osoite, muoto),
        None => ffmpeg_valitsimet(a, &osoite),
    };
    let mut lapsi = match Command::new(&a.ffmpeg).args(valitsimet).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(l) => l,
        Err(e) => {
            loki(&format!("virhe kanava={nimi:?} syy=\"ffmpeg ei käynnistynyt: {e}\""));
            return vastaa(s, "500 Internal Server Error", "text/plain; charset=utf-8", "muunnos ei käynnistynyt\n");
        }
    };
    // ffmpegin virheet lokiin (enintään 40 riviä per katselu: rikkinäinen lähetys ei saa täyttää lokia).
    if let Some(e) = lapsi.stderr.take() {
        let n = nimi.to_string();
        std::thread::spawn(move || {
            // Lähetys alkaa keskeltä kuvaryhmää, joten ffmpeg valittaa puuttuvista kuvan tiedoista ensimmäiseen
            // avainkuvaan asti: tavallista, ei lokiin.
            let melu = |r: &String| ["non-existing PPS", "non-existing SPS", "no frame!", "Last message repeated"].iter().any(|m| r.contains(m));
            for rivi in BufReader::new(e).lines().map_while(Result::ok).filter(|r| !melu(r)).take(40) {
                loki(&format!("ffmpeg kanava={n:?} {rivi}"));
            }
        });
    }
    let mut ulos = lapsi.stdout.take().expect("stdout on putki");
    let alku = Instant::now();
    let mut puskuri = vec![0u8; 188 * 348];
    // Otsakkeet vasta, kun ffmpeg tuottaa kuvaa: jos lähde ei aukea tai tekstitysraitaa ei ole,
    // vastaus on 502 ja ydin avaa kanavan ilman tekstitystä.
    let mut n = ulos.read(&mut puskuri).unwrap_or(0);
    if n == 0 {
        lopeta(&mut lapsi);
        loki(&format!("virhe kanava={nimi:?} syy=\"ffmpeg ei tuottanut lähetystä\" kesto_s={:.1}", alku.elapsed().as_secs_f32()));
        return vastaa(s, "502 Bad Gateway", "text/plain; charset=utf-8", "lähetys ei auennut\n");
    }
    loki(&format!("avattu laji={laji} kanava={nimi:?} viive_s={:.1} kaynnissa={}", alku.elapsed().as_secs_f32(), kaynnissa.load(Ordering::SeqCst)));
    let mut tavuja: u64 = 0;
    let mut syy = "lähde päättyi";
    if s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n").is_err() {
        syy = "lukija sulki";
        n = 0;
    }
    while n > 0 {
        if s.write_all(&puskuri[..n]).is_err() {
            syy = "lukija sulki";
            break;
        }
        tavuja += n as u64;
        n = ulos.read(&mut puskuri).unwrap_or(0);
    }
    lopeta(&mut lapsi);
    loki(&format!("suljettu laji={laji} kanava={nimi:?} syy={syy:?} kesto_s={:.0} megatavua={:.1}", alku.elapsed().as_secs_f32(), tavuja as f64 / 1e6));
}

fn kasittele(a: &Asetukset, mut s: TcpStream, kaynnissa: &Arc<AtomicUsize>, aani_kaynnissa: &Arc<AtomicUsize>) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(20)));
    let Some((metodi, polku)) = lue_pyynto(&s) else { return };
    let polku = polku.split('?').next().unwrap_or("");
    if metodi != "GET" && metodi != "HEAD" {
        return vastaa(&mut s, "405 Method Not Allowed", "text/plain", "");
    }
    if polku == "/terve" {
        let runko = format!(
            "{{\"tila\":\"ok\",\"kaynnissa\":{},\"enintaan\":{},\"kanavia\":{},\"aani_kaynnissa\":{},\"aani_enintaan\":{},\"aani_kanavia\":{}}}\n",
            kaynnissa.load(Ordering::SeqCst),
            a.enintaan,
            a.kanavat.len(),
            aani_kaynnissa.load(Ordering::SeqCst),
            a.aani_enintaan,
            a.aanikorjaus.len()
        );
        return vastaa(&mut s, "200 OK", "application/json", &runko);
    }
    // (kanavan nimi, äänikorjauksen muoto tai None = tekstitys)
    let kohde: Option<(String, Option<String>)> = if let Some(p) = polku.strip_prefix("/k/") {
        pura(p).filter(|n| a.kanavat.iter().any(|k| k == n)).map(|n| (n, None))
    } else if let Some(p) = polku.strip_prefix("/a/") {
        pura(p).and_then(|n| a.aanikorjaus.iter().find(|(k, _)| *k == n).map(|(_, m)| (n, Some(m.clone()))))
    } else {
        None
    };
    let Some((nimi, aani)) = kohde else {
        return vastaa(&mut s, "404 Not Found", "text/plain; charset=utf-8", "tuntematon kanava\n");
    };
    if metodi == "HEAD" {
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nConnection: close\r\n\r\n");
        return;
    }
    match aani {
        Some(muoto) => laheta(a, &mut s, &nimi, Some(&muoto), aani_kaynnissa),
        None => laheta(a, &mut s, &nimi, None, kaynnissa),
    }
}

fn main() {
    let kanavat: Vec<String> = env_tai("TEKSTI_KANAVAT", "").split(',').map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect();
    if let Some(huono) = kanavat.iter().find(|k| !nimi_kelpaa(k)) {
        eprintln!("deplex-teksti: TEKSTI_KANAVAT: kanavan nimi ei kelpaa: {huono:?}");
        std::process::exit(2);
    }
    let lahde = env_tai("TEKSTI_LAHDE", "").trim_end_matches('/').to_string();
    let aanikorjaus = match jasenna_aanikorjaus(&env_tai("TEKSTI_AANIKORJAUS", "")) {
        Ok(v) => v,
        Err(kohta) => {
            eprintln!("deplex-teksti: TEKSTI_AANIKORJAUS: kohta ei kelpaa: {kohta:?} (muoto: nimi=aac_latm, sallitut muodot {AANIMUODOT:?})");
            std::process::exit(2);
        }
    };
    if !(lahde.starts_with("http://") || lahde.starts_with("https://")) || (kanavat.is_empty() && aanikorjaus.is_empty()) {
        eprintln!("deplex-teksti: TEKSTI_LAHDE (http-osoite) ja TEKSTI_KANAVAT tai TEKSTI_AANIKORJAUS vaaditaan");
        std::process::exit(2);
    }
    let tila = env_tai("TEKSTI_TILA", "gpu");
    if tila != "gpu" && tila != "cpu" {
        eprintln!("deplex-teksti: TEKSTI_TILA: gpu tai cpu");
        std::process::exit(2);
    }
    let a = Arc::new(Asetukset {
        lahde,
        kanavat,
        ffmpeg: env_tai("TEKSTI_FFMPEG", "/usr/lib/jellyfin-ffmpeg/ffmpeg"),
        enintaan: env_tai("TEKSTI_ENINTAAN", "3").parse().ok().filter(|n| (1..=8).contains(n)).unwrap_or(3),
        gpu: tila == "gpu",
        bittinopeus: Some(env_tai("TEKSTI_BITTINOPEUS", "8M")).filter(|b| b.len() <= 6 && b.chars().all(|c| c.is_ascii_alphanumeric())).unwrap_or_else(|| "8M".into()),
        aanikorjaus,
        aani_enintaan: env_tai("TEKSTI_AANI_ENINTAAN", "4").parse().ok().filter(|n| (1..=8).contains(n)).unwrap_or(4),
    });
    let kuuntele = env_tai("TEKSTI_KUUNTELE", "0.0.0.0:8099");
    let kuuntelija = match TcpListener::bind(&kuuntele) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("deplex-teksti: portti {kuuntele} ei auennut: {e}");
            std::process::exit(1);
        }
    };
    loki(&format!(
        "käynnissä osoite={kuuntele} kanavia={} enintaan={} tila={tila} aanikorjaus={} aani_enintaan={} versio={}",
        a.kanavat.len(),
        a.enintaan,
        a.aanikorjaus.len(),
        a.aani_enintaan,
        env!("CARGO_PKG_VERSION")
    ));
    let (kaynnissa, aani_kaynnissa) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    for yhteys in kuuntelija.incoming().flatten() {
        let (a, k, ak) = (a.clone(), kaynnissa.clone(), aani_kaynnissa.clone());
        std::thread::spawn(move || kasittele(&a, yhteys, &k, &ak));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nimet_ja_koodaus() {
        assert_eq!(pura("MTV3%20HD").as_deref(), Some("MTV3 HD"));
        assert_eq!(pura("MTV%2"), None);
        assert_eq!(pura("%zz"), None);
        assert_eq!(koodaa("MTV Sub HD"), "MTV%20Sub%20HD");
        assert_eq!(koodaa("a/b?c"), "a%2Fb%3Fc");
        assert!(nimi_kelpaa("Nelonen HD") && nimi_kelpaa("Yle Teema+Fem"));
        assert!(!nimi_kelpaa("") && !nimi_kelpaa("a/b") && !nimi_kelpaa("a?b") && !nimi_kelpaa("a%b") && !nimi_kelpaa(&"x".repeat(65)));
    }

    #[test]
    fn valitsimet() {
        let mut a = Asetukset { lahde: "http://v".into(), kanavat: vec![], ffmpeg: "f".into(), enintaan: 3, gpu: true, bittinopeus: "8M".into(), aanikorjaus: vec![], aani_enintaan: 4 };
        let g = ffmpeg_valitsimet(&a, "http://v/MTV3%20HD").join(" ");
        assert!(g.contains("-hwaccel cuda") && g.contains("overlay_cuda") && g.contains("h264_nvenc") && g.contains("-i http://v/MTV3%20HD") && g.ends_with("-f mpegts pipe:1"));
        a.gpu = false;
        let c = ffmpeg_valitsimet(&a, "http://v/x").join(" ");
        assert!(!c.contains("cuda") && c.contains("libx264") && c.contains("[v][0:s:0]overlay"));
    }

    #[test]
    fn aanikorjaus() {
        let v = jasenna_aanikorjaus(" TV5 HD=aac_latm, Kutonen HD = aac_latm ,").unwrap();
        assert_eq!(v, vec![("TV5 HD".to_string(), "aac_latm".to_string()), ("Kutonen HD".to_string(), "aac_latm".to_string())]);
        assert!(jasenna_aanikorjaus("").unwrap().is_empty());
        // Muoto päätyy ffmpegin valitsimeksi: vain suljetun listan arvot, ei toistoja, ei muotoa vailla olevia.
        for huono in ["TV5 HD", "TV5 HD=", "TV5 HD=copy", "TV5 HD=aac_latm -i x", "a/b=aac", "TV5 HD=aac,TV5 HD=mp2"] {
            assert!(jasenna_aanikorjaus(huono).is_err(), "{huono}");
        }
        let o = aani_valitsimet("http://v/TV5%20HD", "aac_latm").join(" ");
        assert!(o.contains("-c:a aac_latm -i http://v/TV5%20HD -map 0:v:0 -map 0:a:0 -c copy") && o.ends_with("-f mpegts pipe:1"));
        assert!(!o.contains("cuda") && !o.contains("nvenc"));
    }
}
