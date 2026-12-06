//! 1.6: tekstityksen ajoituksen siirto (vikailmoitus 4.12.2026 "tekstitys ei ole tahdissa").
//!
//! Kaikki tekstimuotoiset tekstitykset kulkevat ytimen kautta WebVTT:nä, joten ajoitus siirretään täällä:
//! tekstityksen osoitteeseen lisätty `siirto=<millisekuntia>` (positiivinen = teksti myöhemmin, negatiivinen =
//! aiemmin) kirjoittaa repliikkien ajat uudelleen. Sama keino toimii selaimessa, televisiossa ja puhelimessa,
//! eikä tiedostoon tai Jellyfiniin kosketa. Valinta tallentuu vain laitteelle (syy voi olla laitekohtainen).

/// Suurin siirto kumpaankin suuntaan (5 min); suurempi arvo rajataan tähän.
pub const RAJA_MS: i64 = 300_000;
/// Siirrettävän tekstityksen enimmäiskoko (tavallinen elokuvan tekstitys on 50–200 kt).
pub const MAX_BYTES: usize = 4 * 1024 * 1024;

/// Erottaa `siirto`-kentän kyselystä: (kysely ilman kenttää, siirto millisekunteina). Nolla ja
/// kelvoton arvo = ei siirtoa. Kenttä ei koskaan mene Jellyfinille.
pub fn erota(query: &str) -> (String, Option<i64>) {
    if !query.to_ascii_lowercase().contains("siirto=") {
        return (query.to_string(), None);
    }
    let mut siirto = None;
    let mut ulos = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
        if k.eq_ignore_ascii_case("siirto") {
            siirto = v.trim().parse::<i64>().ok().map(|n| n.clamp(-RAJA_MS, RAJA_MS)).filter(|n| *n != 0);
        } else {
            ulos.append_pair(&k, &v);
        }
    }
    (ulos.finish(), siirto)
}

/// `HH:MM:SS.mmm` tai `MM:SS.mmm` millisekunneiksi.
fn aika(s: &str) -> Option<i64> {
    let (alku, ms) = s.split_once('.')?;
    if ms.len() != 3 || !ms.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let osat: Vec<&str> = alku.split(':').collect();
    if !(2..=3).contains(&osat.len()) || osat.iter().any(|o| o.is_empty() || o.len() > 4 || !o.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let mut t: i64 = 0;
    for o in &osat {
        t = t * 60 + o.parse::<i64>().ok()?;
    }
    Some(t * 1000 + ms.parse::<i64>().ok()?)
}

fn muotoile(ms: i64) -> String {
    let ms = ms.max(0);
    format!("{:02}:{:02}:{:02}.{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

/// Ajoitusrivi (`alku --> loppu [asetukset]`) siirrettynä. `None` = rivi ei ole ajoitusrivi.
/// `Some(None)` = repliikki päättyisi ennen nollaa (jätetään pois).
fn ajoitusrivi(rivi: &str, siirto: i64) -> Option<Option<String>> {
    let (a, loput) = rivi.split_once("-->")?;
    let loput = loput.trim_start();
    let (b, asetukset) = match loput.find(char::is_whitespace) {
        Some(i) => (&loput[..i], loput[i..].trim_end()),
        None => (loput.trim_end(), ""),
    };
    let (a, b) = (aika(a.trim())?, aika(b)?);
    let (a, b) = (a + siirto, b + siirto);
    if b <= 0 {
        return Some(None);
    }
    Some(Some(format!("{} --> {}{}", muotoile(a), muotoile(b), asetukset)))
}

/// Siirtää WebVTT-tiedoston repliikkien ajat. Otsake, tyylit ja huomautukset säilyvät sellaisinaan;
/// repliikki, joka päättyisi ennen nollaa, jää pois, ja nollan yli menevä alku rajataan nollaan.
pub fn siirra(vtt: &str, siirto: i64) -> String {
    let siirto = siirto.clamp(-RAJA_MS, RAJA_MS);
    let teksti = vtt.replace("\r\n", "\n");
    let mut ulos = String::with_capacity(teksti.len() + 64);
    for lohko in teksti.split("\n\n") {
        let mut rivit: Vec<String> = Vec::new();
        let mut pois = false;
        let mut ajoitettu = false;
        for rivi in lohko.split('\n') {
            if !ajoitettu {
                match ajoitusrivi(rivi, siirto) {
                    Some(Some(uusi)) => {
                        ajoitettu = true;
                        rivit.push(uusi);
                        continue;
                    }
                    Some(None) => {
                        pois = true;
                        break;
                    }
                    None => {}
                }
            }
            rivit.push(rivi.to_string());
        }
        if pois {
            continue;
        }
        ulos.push_str(&rivit.join("\n"));
        ulos.push_str("\n\n");
    }
    let pituus = ulos.trim_end_matches('\n').len();
    ulos.truncate(pituus);
    ulos.push('\n');
    ulos
}

#[cfg(test)]
mod tests {
    use super::*;

    const VTT: &str = "WEBVTT\n\nNOTE tehty testiä varten\n\n1\n00:00:01.000 --> 00:00:02.500 line:90%\nEnsimmäinen\n\n00:00:10.000 --> 00:00:12.000\nToinen --> nuoli tekstissä\nkaksi riviä\n\n01:02:03.004 --> 01:02:05.000\nKolmas\n";

    #[test]
    fn kysely() {
        assert_eq!(erota("a=1&siirto=500&b=2"), ("a=1&b=2".to_string(), Some(500)));
        assert_eq!(erota("siirto=-1500"), (String::new(), Some(-1500)));
        assert_eq!(erota("siirto=0"), (String::new(), None));
        assert_eq!(erota("siirto=abc&x=1"), ("x=1".to_string(), None));
        assert_eq!(erota("siirto=99999999"), (String::new(), Some(RAJA_MS)));
        assert_eq!(erota("siirto=-99999999"), (String::new(), Some(-RAJA_MS)));
        assert_eq!(erota("x=1"), ("x=1".to_string(), None));
        assert_eq!(erota(""), (String::new(), None));
    }

    #[test]
    fn myohemmin() {
        let s = siirra(VTT, 1500);
        assert!(s.starts_with("WEBVTT\n\nNOTE tehty testiä varten\n\n1\n00:00:02.500 --> 00:00:04.000 line:90%\nEnsimmäinen\n\n"));
        assert!(s.contains("00:00:11.500 --> 00:00:13.500\nToinen --> nuoli tekstissä\nkaksi riviä\n"));
        assert!(s.contains("01:02:04.504 --> 01:02:06.500\nKolmas\n"));
        assert!(s.ends_with("Kolmas\n") && !s.ends_with("\n\n"));
    }

    #[test]
    fn aiemmin_pudottaa_ja_rajaa() {
        // -2,5 s: ensimmäinen päättyy nollaan → pois (myös sen tunnisterivi); toinen siirtyy.
        let s = siirra(VTT, -2500);
        assert!(!s.contains("Ensimmäinen") && !s.contains("\n1\n"));
        assert!(s.contains("00:00:07.500 --> 00:00:09.500\nToinen"));
        // -1,5 s: ensimmäisen alku menisi nollan alle → rajataan nollaan, loppu 1,0 s.
        let s = siirra(VTT, -1500);
        assert!(s.contains("1\n00:00:00.000 --> 00:00:01.000 line:90%\nEnsimmäinen"));
    }

    #[test]
    fn lyhyt_muoto_ja_rivinvaihdot() {
        let s = siirra("WEBVTT\r\n\r\n00:05.000 --> 00:07.000\r\nMoi\r\n", 1000);
        assert_eq!(s, "WEBVTT\n\n00:00:06.000 --> 00:00:08.000\nMoi\n");
    }

    #[test]
    fn ei_ajoitusta_sailyy() {
        assert_eq!(siirra("WEBVTT\n\nSTYLE\n::cue { color: red }\n", 5000), "WEBVTT\n\nSTYLE\n::cue { color: red }\n");
        // Kelvoton aika: rivi jää ennalleen.
        assert!(siirra("WEBVTT\n\nxx --> yy\nMoi\n", 5000).contains("xx --> yy"));
    }

    #[test]
    fn tunnit_yli_sadan() {
        assert_eq!(aika("100:00:00.000"), Some(360_000_000));
        assert_eq!(aika("1:2.3"), None);
        assert_eq!(muotoile(360_000_001), "100:00:00.001");
    }
}
