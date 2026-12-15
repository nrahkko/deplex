//! 0.29.0: offline-lataukset työpöytäsovelluksessa (matkaversiot, ks. ytimen matkaversio.rs).
//!
//! Palvelimen sivu pyytää matkaversion tavalliseen tapaan ja antaa valmiin version allekirjoitetut osoitteet
//! (`/api/matka/{avain}/linkit`, 24 h) sovellukselle. Sovellus lataa videon, tekstitykset ja julisteen omaan
//! kansioonsa (`<sovelluksen data>/lataukset`) yksi kerrallaan; keskeytynyt lataus jatkuu Range-pyynnöllä.
//! Ilman verkkoa sovelluksen oma Lataukset-sivu näyttää lataukset, ja mpv toistaa tiedoston kansiosta.
//! Katselukohta palautetaan palvelimelle, kun palvelimen sivu on taas auki (sivu lähettää sen istunnollaan).
//!
//! Turvallisuus: osoitteiden pitää olla valitun palvelimen osoitteita, avain on 24 heksamerkkiä ja tiedostonimet
//! muodostetaan avaimesta, joten sivu ei voi kirjoittaa kansion ulkopuolelle eikä ladata muualta.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use url::Url;

const TEKSTIT_MAX: u32 = 8;
const VIDEO_MAX: u64 = 200 * 1_000_000_000;
const PIENI_MAX: u64 = 10 * 1_000_000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Teksti {
    pub n: u32,
    pub kieli: Option<String>,
    pub nimi: String,
    pub tiedosto: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Lataus {
    pub avain: String,
    pub item_id: String,
    pub lahde_id: String,
    pub nimi: String,
    pub tyyppi: String,
    pub sarja: Option<String>,
    pub kesto: Option<f64>,
    pub koko: u64,
    pub ladattu: u64,
    /// jonossa, ladataan, pysaytetty, valmis, virhe, puuttuu
    pub tila: String,
    pub virhe: Option<String>,
    pub tekstit: Vec<Teksti>,
    pub juliste: Option<String>,
    pub lisatty: u64,
    pub kohta: f64,
    pub katsottu: bool,
    pub synkronoitava: bool,
    /// Palvelin, jolta lataus on (alkuperä). Toisen palvelimen lataukset näkyvät, mutta niitä ei synkronoida sinne.
    pub palvelin: String,
    #[serde(default)]
    pub tauko: bool,
    /// Allekirjoitetut osoitteet: vain muistissa (vanhenevat 24 tunnissa; sivu antaa uudet jatkettaessa).
    #[serde(skip)]
    linkit: Option<Linkit>,
}

#[derive(Clone, Debug)]
struct Linkit {
    video: Url,
    tekstit: Vec<(u32, Url)>,
    juliste: Option<Url>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TekstiLinkki {
    pub n: u32,
    pub kieli: Option<String>,
    #[serde(default)]
    pub nimi: String,
    pub osoite: String,
}

/// Sivun pyyntö: kohteen tiedot ja palvelimen antamat osoitteet (suhteellisia tai saman palvelimen absoluuttisia).
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Pyynto {
    pub avain: String,
    pub item_id: String,
    pub lahde_id: String,
    pub nimi: String,
    pub tyyppi: String,
    pub sarja: Option<String>,
    pub kesto: Option<f64>,
    pub video: String,
    #[serde(default)]
    pub tekstit: Vec<TekstiLinkki>,
    pub juliste: Option<String>,
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Lista {
    pub lataukset: Vec<Lataus>,
    pub nopeus: f64,
    pub kaytetty: u64,
}

pub struct Lataukset {
    kansio: PathBuf,
    lista: Mutex<Vec<Lataus>>,
    kaynnissa: AtomicBool,
    keskeyta: AtomicBool,
    nopeus: Mutex<f64>,
    /// 0.40.0: kutsutaan, kun lataus valmistuu tai epäonnistuu (työpöytäilmoitus).
    ilmoittaja: Mutex<Option<Ilmoittaja>>,
}

pub type Ilmoittaja = Box<dyn Fn(&Lataus) + Send + Sync>;

pub fn kelvollinen_avain(s: &str) -> bool {
    s.len() == 24 && s.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn nyt_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn siisti(s: &str, n: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(n).collect()
}

/// Palvelimen osoite: suhteellinen polku valitun palvelimen alle, absoluuttinen vain saman palvelimen.
pub fn osoite(palvelin: &Url, s: &str) -> Result<Url, String> {
    let u = palvelin.join(s).map_err(|_| "virheellinen osoite".to_string())?;
    if !matches!(u.scheme(), "http" | "https") || !crate::sama_palvelin(&u, palvelin) || !u.username().is_empty() || u.password().is_some() {
        return Err("osoite ei ole tämän palvelimen".into());
    }
    Ok(u)
}

impl Lataukset {
    pub fn uusi(kansio: PathBuf) -> Arc<Self> {
        let _ = fs::create_dir_all(&kansio);
        let mut lista: Vec<Lataus> = fs::read(kansio.join("lataukset.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        lista.retain(|l| kelvollinen_avain(&l.avain));
        let l = Arc::new(Lataukset {
            kansio,
            lista: Mutex::new(lista),
            kaynnissa: AtomicBool::new(false),
            keskeyta: AtomicBool::new(false),
            nopeus: Mutex::new(0.0),
            ilmoittaja: Mutex::new(None),
        });
        l.tarkista();
        l
    }

    pub fn aseta_ilmoittaja(&self, f: Ilmoittaja) {
        if let Ok(mut i) = self.ilmoittaja.lock() {
            *i = Some(f);
        }
    }

    /// 0.40.0: onko latauksia kesken (ladataan tai jonossa).
    pub fn kesken(&self) -> bool {
        self.kaynnissa.load(Ordering::SeqCst) || self.lista.lock().map(|l| l.iter().any(|x| x.tila == "ladataan" || x.tila == "jonossa")).unwrap_or(false)
    }

    fn ilmoita(&self, avain: &str) {
        let Some(l) = self.hae(avain) else { return };
        if let Ok(i) = self.ilmoittaja.lock() {
            if let Some(f) = i.as_ref() {
                f(&l);
            }
        }
    }

    pub fn kansio(&self) -> &Path {
        &self.kansio
    }

    pub fn video(&self, avain: &str) -> PathBuf {
        self.kansio.join(format!("{avain}.mp4"))
    }

    fn osa(&self, avain: &str) -> PathBuf {
        self.kansio.join(format!("{avain}.mp4.osa"))
    }

    fn tallenna(&self, lista: &[Lataus]) {
        let tmp = self.kansio.join("lataukset.json.tmp");
        if fs::write(&tmp, serde_json::to_vec_pretty(lista).unwrap_or_default()).is_ok() {
            let _ = fs::rename(&tmp, self.kansio.join("lataukset.json"));
        }
    }

    fn muuta(&self, avain: &str, f: impl FnOnce(&mut Lataus)) {
        if let Ok(mut lista) = self.lista.lock() {
            if let Some(l) = lista.iter_mut().find(|l| l.avain == avain) {
                f(l);
            }
            self.tallenna(&lista);
        }
    }

    /// Eheys käynnistyksessä: kesken jääneet pysäytetyiksi, valmiit ilman tiedostoa puuttuviksi.
    pub fn tarkista(&self) {
        let Ok(mut lista) = self.lista.lock() else { return };
        for l in lista.iter_mut() {
            if l.tila == "ladataan" || l.tila == "jonossa" {
                l.tila = "pysaytetty".into();
            }
            if l.tila == "valmis" {
                let koko = fs::metadata(self.video(&l.avain)).map(|m| m.len()).unwrap_or(0);
                let tekstit_ok = l.tekstit.iter().all(|t| self.kansio.join(&t.tiedosto).is_file());
                if koko == 0 || (l.koko > 0 && koko != l.koko) || !tekstit_ok {
                    l.tila = "puuttuu".into();
                    l.ladattu = 0;
                }
            }
        }
        self.tallenna(&lista);
    }

    pub fn lista(&self) -> Lista {
        let lataukset = self.lista.lock().map(|l| l.clone()).unwrap_or_default();
        let kaytetty = fs::read_dir(&self.kansio).map(|d| d.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()).unwrap_or(0);
        Lista { lataukset, nopeus: self.nopeus.lock().map(|n| *n).unwrap_or(0.0), kaytetty }
    }

    pub fn hae(&self, avain: &str) -> Option<Lataus> {
        self.lista.lock().ok()?.iter().find(|l| l.avain == avain).cloned()
    }

    /// Lisää tai jatkaa latauksen. Osoitteet tarkistetaan valittua palvelinta vasten.
    pub fn lisaa(self: &Arc<Self>, palvelin: &Url, p: Pyynto) -> Result<(), String> {
        if !kelvollinen_avain(&p.avain) {
            return Err("virheellinen avain".into());
        }
        let video = osoite(palvelin, &p.video)?;
        let mut tekstit = Vec::new();
        let mut tiedot = Vec::new();
        for t in p.tekstit.iter().filter(|t| t.n < TEKSTIT_MAX).take(TEKSTIT_MAX as usize) {
            tekstit.push((t.n, osoite(palvelin, &t.osoite)?));
            tiedot.push(Teksti { n: t.n, kieli: t.kieli.as_deref().map(|k| siisti(k, 16)), nimi: siisti(&t.nimi, 80), tiedosto: format!("{}.{}.vtt", p.avain, t.n) });
        }
        let juliste = match p.juliste.as_deref() {
            Some(j) if !j.is_empty() => Some(osoite(palvelin, j)?),
            _ => None,
        };
        let alkupera = palvelin.origin().ascii_serialization();
        {
            let mut lista = self.lista.lock().map_err(|_| "lukko")?;
            let vanha = lista.iter().position(|l| l.avain == p.avain);
            let (kohta, katsottu, synk, lisatty) = vanha.map(|i| (lista[i].kohta, lista[i].katsottu, lista[i].synkronoitava, lista[i].lisatty)).unwrap_or((0.0, false, false, nyt_ms()));
            if let Some(i) = vanha {
                if lista[i].tila == "valmis" || lista[i].tila == "ladataan" {
                    return Ok(());
                }
                lista.remove(i);
            }
            lista.push(Lataus {
                avain: p.avain.clone(),
                item_id: siisti(&p.item_id, 64),
                lahde_id: siisti(&p.lahde_id, 64),
                nimi: siisti(&p.nimi, 200),
                tyyppi: siisti(&p.tyyppi, 32),
                sarja: p.sarja.as_deref().map(|s| siisti(s, 200)),
                kesto: p.kesto.filter(|k| k.is_finite() && *k >= 0.0),
                koko: 0,
                ladattu: fs::metadata(self.osa(&p.avain)).map(|m| m.len()).unwrap_or(0),
                tila: "jonossa".into(),
                virhe: None,
                tekstit: tiedot,
                juliste: juliste.as_ref().map(|_| format!("{}.jpg", p.avain)),
                lisatty,
                kohta,
                katsottu,
                synkronoitava: synk,
                palvelin: alkupera,
                tauko: false,
                linkit: Some(Linkit { video, tekstit, juliste }),
            });
            self.tallenna(&lista);
        }
        self.aja();
        Ok(())
    }

    pub fn pysayta(&self, avain: &str) {
        let lataa_nyt = self.hae(avain).is_some_and(|l| l.tila == "ladataan");
        self.muuta(avain, |l| {
            l.tauko = true;
            if l.tila == "jonossa" {
                l.tila = "pysaytetty".into();
            }
        });
        if lataa_nyt {
            self.keskeyta.store(true, Ordering::SeqCst);
        }
    }

    pub fn poista(&self, avain: &str) -> Result<(), String> {
        if !kelvollinen_avain(avain) {
            return Err("virheellinen avain".into());
        }
        if self.hae(avain).is_some_and(|l| l.tila == "ladataan") {
            self.keskeyta.store(true, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(400));
        }
        if let Ok(mut lista) = self.lista.lock() {
            lista.retain(|l| l.avain != avain);
            self.tallenna(&lista);
        }
        self.siivoa();
        Ok(())
    }

    /// Kansion tiedostot, joita ei ole listalla, pois (vain avaimella alkavat).
    pub fn siivoa(&self) {
        let tunnetut: Vec<String> = self.lista.lock().map(|l| l.iter().map(|x| x.avain.clone()).collect()).unwrap_or_default();
        if let Ok(d) = fs::read_dir(&self.kansio) {
            for e in d.flatten() {
                let nimi = e.file_name().to_string_lossy().into_owned();
                let avain = nimi.split('.').next().unwrap_or("");
                if kelvollinen_avain(avain) && !tunnetut.iter().any(|t| t == avain) {
                    let _ = fs::remove_file(e.path());
                }
            }
        }
    }

    pub fn kohta(&self, avain: &str, sekunnit: f64, loppu: bool) {
        if !sekunnit.is_finite() || sekunnit < 0.0 {
            return;
        }
        self.muuta(avain, |l| {
            l.kohta = if loppu { 0.0 } else { sekunnit.floor() };
            l.katsottu = loppu;
            l.synkronoitava = true;
        });
    }

    pub fn synkronoitu(&self, avain: &str) {
        self.muuta(avain, |l| l.synkronoitava = false);
    }

    /// Jono omassa säikeessään: yksi lataus kerrallaan.
    fn aja(self: &Arc<Self>) {
        if self.kaynnissa.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        std::thread::Builder::new()
            .name("lataukset".into())
            .spawn(move || {
                loop {
                    let seuraava = me.lista.lock().ok().and_then(|l| l.iter().find(|x| x.tila == "jonossa" && !x.tauko && x.linkit.is_some()).cloned());
                    let Some(l) = seuraava else { break };
                    me.keskeyta.store(false, Ordering::SeqCst);
                    me.kasittele(l);
                }
                if let Ok(mut n) = me.nopeus.lock() {
                    *n = 0.0;
                }
                me.kaynnissa.store(false, Ordering::SeqCst);
            })
            .ok();
    }

    fn kasittele(&self, l: Lataus) {
        let Some(linkit) = l.linkit.clone() else { return };
        self.muuta(&l.avain, |x| {
            x.tila = "ladataan".into();
            x.virhe = None;
        });
        let agentti = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(15)).timeout_read(Duration::from_secs(60)).redirects(0).build();
        let tulos = self.lataa_video(&agentti, &l.avain, &linkit.video).and_then(|koko| {
            for (n, u) in &linkit.tekstit {
                self.lataa_pieni(&agentti, u, &self.kansio.join(format!("{}.{n}.vtt", l.avain)))?;
            }
            if let Some(j) = &linkit.juliste {
                // Juliste ei ole välttämätön: virhe ei kaada latausta.
                let _ = self.lataa_pieni(&agentti, j, &self.kansio.join(format!("{}.jpg", l.avain)));
            }
            Ok(koko)
        });
        match tulos {
            Ok(koko) => {
                self.muuta(&l.avain, |x| {
                    x.tila = "valmis".into();
                    x.koko = koko;
                    x.ladattu = koko;
                    x.linkit = None;
                    if !self.kansio.join(format!("{}.jpg", l.avain)).is_file() {
                        x.juliste = None;
                    }
                });
                self.ilmoita(&l.avain);
            }
            Err(e) => {
                let keskeytetty = self.keskeyta.load(Ordering::SeqCst);
                self.muuta(&l.avain, |x| {
                    if keskeytetty {
                        x.tila = "pysaytetty".into();
                    } else {
                        x.tila = "virhe".into();
                        x.virhe = Some(siisti(&e, 300));
                    }
                });
                if !keskeytetty {
                    self.ilmoita(&l.avain);
                }
            }
        }
    }

    /// Video `.osa`-tiedostoon, jatko Range-pyynnöllä; valmis nimetään `.mp4`:ksi. Palauttaa koon.
    fn lataa_video(&self, agentti: &ureq::Agent, avain: &str, url: &Url) -> Result<u64, String> {
        let osa = self.osa(avain);
        let mut alku = fs::metadata(&osa).map(|m| m.len()).unwrap_or(0);
        let mut pyynto = agentti.request_url("GET", url);
        if alku > 0 {
            pyynto = pyynto.set("Range", &format!("bytes={alku}-"));
        }
        let vastaus = match pyynto.call() {
            Ok(v) => v,
            Err(ureq::Error::Status(416, _)) if alku > 0 => {
                // Osa on jo kokonainen (lataus katkesi juuri lopussa).
                fs::rename(&osa, self.video(avain)).map_err(|e| e.to_string())?;
                return Ok(alku);
            }
            Err(ureq::Error::Status(s, _)) => return Err(format!("palvelin vastasi {s}")),
            Err(e) => return Err(e.to_string()),
        };
        let koko = match vastaus.status() {
            206 => {
                let kokonais = vastaus.header("Content-Range").and_then(|r| r.rsplit('/').next()).and_then(|k| k.parse::<u64>().ok());
                let alku_vastaus = vastaus.header("Content-Range").and_then(|r| r.strip_prefix("bytes ")).and_then(|r| r.split('-').next()).and_then(|a| a.parse::<u64>().ok());
                if alku_vastaus != Some(alku) {
                    return Err("palvelin palautti väärän kohdan".into());
                }
                kokonais.ok_or("koko puuttuu")?
            }
            200 => {
                alku = 0;
                vastaus.header("Content-Length").and_then(|k| k.parse::<u64>().ok()).ok_or("koko puuttuu")?
            }
            s => return Err(format!("palvelin vastasi {s}")),
        };
        if koko == 0 || koko > VIDEO_MAX {
            return Err("koko ei kelpaa".into());
        }
        self.muuta(avain, |x| {
            x.koko = koko;
            x.ladattu = alku;
        });
        let mut tiedosto = if alku > 0 { OpenOptions::new().append(true).open(&osa) } else { File::create(&osa) }.map_err(|e| e.to_string())?;
        let mut lukija = vastaus.into_reader().take(koko - alku);
        let mut puskuri = vec![0u8; 256 * 1024];
        let mut kirjoitettu = alku;
        let mut viime = Instant::now();
        let mut viime_tavut = alku;
        loop {
            if self.keskeyta.load(Ordering::SeqCst) {
                let _ = tiedosto.flush();
                return Err("pysäytetty".into());
            }
            let n = lukija.read(&mut puskuri).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            tiedosto.write_all(&puskuri[..n]).map_err(|e| e.to_string())?;
            kirjoitettu += n as u64;
            if viime.elapsed() >= Duration::from_millis(500) {
                let s = viime.elapsed().as_secs_f64();
                if let Ok(mut nop) = self.nopeus.lock() {
                    *nop = (kirjoitettu - viime_tavut) as f64 / s;
                }
                viime = Instant::now();
                viime_tavut = kirjoitettu;
                if let Ok(mut lista) = self.lista.lock() {
                    if let Some(x) = lista.iter_mut().find(|x| x.avain == avain) {
                        x.ladattu = kirjoitettu;
                    }
                }
            }
        }
        tiedosto.flush().map_err(|e| e.to_string())?;
        drop(tiedosto);
        if kirjoitettu != koko {
            return Err(format!("lataus katkesi ({kirjoitettu} / {koko})"));
        }
        fs::rename(&osa, self.video(avain)).map_err(|e| e.to_string())?;
        Ok(koko)
    }

    fn lataa_pieni(&self, agentti: &ureq::Agent, url: &Url, kohde: &Path) -> Result<(), String> {
        let v = agentti.request_url("GET", url).call().map_err(|e| e.to_string())?;
        let mut data = Vec::new();
        v.into_reader().take(PIENI_MAX + 1).read_to_end(&mut data).map_err(|e| e.to_string())?;
        if data.len() as u64 > PIENI_MAX {
            return Err("liite on liian suuri".into());
        }
        let tmp = kohde.with_extension("tmp");
        fs::write(&tmp, &data).map_err(|e| e.to_string())?;
        fs::rename(&tmp, kohde).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osoitteet_vain_omalta_palvelimelta() {
        let p = Url::parse("https://media.example.org").unwrap();
        assert_eq!(osoite(&p, "/api/matka/x/video?lupa=a").unwrap().as_str(), "https://media.example.org/api/matka/x/video?lupa=a");
        assert!(osoite(&p, "https://muu.example.org/x").is_err());
        assert!(osoite(&p, "//muu.example.org/x").is_err());
        assert!(osoite(&p, "file:///etc/passwd").is_err());
        assert!(osoite(&p, "https://u:s@media.example.org/x").is_err());
    }

    #[test]
    fn avaimet() {
        assert!(kelvollinen_avain("0123456789abcdef01234567"));
        assert!(!kelvollinen_avain("../../../etc/passwd00000"));
        assert!(!kelvollinen_avain("0123456789ABCDEF01234567"));
    }
}
