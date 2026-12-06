//! Kohtaukset (1.5, päätös 3.12.2026, suunnitelma 4.5, P3 = B).
//!
//! `GET /api/items/{id}/kohtaukset?lahde=` = toistettavan version luvut (Jellyfinin `Chapters`) profiilin omalla
//! Jellyfin-tunnisteella, joten kirjastot ja ikärajat pätevät. `lahde` (toistettava versio) hyväksytään vain, jos se
//! on tämän kohteen oma versio (kohteen `MediaSources`), kuten esikatselukuvissa.
//!
//! - **Luvut** (`laji: "luvut"`), kun niitä on vähintään kaksi. Yleiset nimet ("Chapter 3", "Kappale 3",
//!   "00:05:00.000", "Scene 4") ja roskat (osoitteet, rikkinäinen merkistö) jätetään pois, jolloin soitin näyttää
//!   "Kohtaus 3". Tunnukset (Intro, End Credits, Recap …) kerrotaan roolina (`alkutunnus`, `lopputekstit`, `kertaus`).
//!   Mittaus 5.12.2026: luvut on 345 elokuvassa (13 %) ja 2 510 jaksossa (36 %); nimistä valtaosa on yleisiä.
//! - **Automaattiset** (`laji: "automaattinen"`): muille viiden minuutin välein, jos versiolla on aikajanan
//!   esikatselukuvat (soitin näyttää kuvan niistä, uutta laskentaa ei tarvita) ja kesto on vähintään 10 min.
//! - Muuten `laji: null` ja tyhjä lista: soitin ei näytä Kohtaukset-nappia.

use std::sync::LazyLock;

use axum::{
    Json,
    extract::{Path, Query, State},
};
use regex::Regex;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    auth::session::Viewer,
    error::AppResult,
    media::{call, check_id, uid},
    state::AppState,
};

/// Automaattisten kohtausten väli ja pienin kesto, jolle ne tehdään.
const VALI_S: f64 = 300.0;
const AUTOMAATTISET_ALKAEN_S: f64 = 600.0;
/// Lukuja enintään (jaksoissa on joskus luku joka minuutille).
const LUVUT_MAX: usize = 200;
const NIMI_MAX: usize = 80;

#[derive(Debug, Clone, PartialEq)]
pub struct Kohtaus {
    pub alku: f64,
    pub nimi: Option<String>,
    pub rooli: Option<&'static str>,
}

impl Kohtaus {
    fn json(&self) -> Value {
        json!({ "alku": (self.alku * 1000.0).round() / 1000.0, "nimi": self.nimi, "rooli": self.rooli })
    }
}

/// Yleinen luvun nimi (numero, "Chapter 3", "Kappale 03", "Part A", aikaleima, "(Unnamed scene)").
static YLEINEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:\d{1,3}|(?:chapter|chap\.?|ch\.?|kappale|luku|kapitel|kapittel|chapitre|capitolo|cap[ií]tulo|hoofdstuk|scene|sc[eè]ne|szene|kohtaus|part|osa|jakso|episode|track|глава|часть|сцена)\s*[#.:\-]?\s*(?:\d{1,3}|[a-z]|[ivxlc]{1,6})?|\d{1,2}:\d{2}(?::\d{2})?(?:[.,:]\d{1,3})?|\(?unnamed(?: scene| chapter)?\)?)$",
    )
    .expect("kelvollinen lauseke")
});

/// UTF-8 luettuna Windows-1252:na ("Ð“Ð»Ð°Ð²Ð°" = "Глава"): tyypillinen aloitusmerkki ja sen perään
/// 0x80–0xBF-alueen tai Windows-1252:n välimerkki.
fn rikkinainen_merkisto(s: &str) -> bool {
    const CP1252: &str = "\u{20AC}\u{201A}\u{0192}\u{201E}\u{2026}\u{2020}\u{2021}\u{02C6}\u{2030}\u{0160}\u{2039}\u{0152}\u{017D}\u{2018}\u{2019}\u{201C}\u{201D}\u{2022}\u{2013}\u{2014}\u{02DC}\u{2122}\u{0161}\u{203A}\u{0153}\u{017E}\u{0178}";
    let c: Vec<char> = s.chars().collect();
    c.windows(2).any(|w| matches!(w[0], 'Ð' | 'Ñ' | 'Ã' | 'Â') && (('\u{80}'..='\u{BF}').contains(&w[1]) || CP1252.contains(w[1])))
}

fn roskaa(s: &str) -> bool {
    let p = s.to_lowercase();
    p.contains("www.") || p.contains("http") || p.contains(".com") || p.contains(".net") || p.contains(".org") || rikkinainen_merkisto(s)
}

/// Luvun nimi näytettäväksi: `(nimi, rooli)`. Yleinen nimi tai roska = `(None, None)`.
pub fn nimea(raaka: &str) -> (Option<String>, Option<&'static str>) {
    let s = raaka.trim();
    if s.is_empty() {
        return (None, None);
    }
    let p = s.to_lowercase();
    let rooli = match p.trim_end_matches(['.', '…']) {
        "intro" | "opening" | "opening credits" | "opening titles" | "opening theme" | "title sequence" | "titles" | "main titles"
        | "main title" | "title card" | "op" | "theme song" => Some("alkutunnus"),
        "end credits" | "credits" | "ending" | "ending credits" | "ending theme" | "closing credits" | "end titles" | "ed" | "outro" => {
            Some("lopputekstit")
        }
        "recap" | "previously on" | "previously" => Some("kertaus"),
        _ => None,
    };
    if rooli.is_some() {
        return (None, rooli);
    }
    if YLEINEN.is_match(&p) || roskaa(s) {
        return (None, None);
    }
    (Some(s.chars().take(NIMI_MAX).collect()), None)
}

/// Jellyfinin `Chapters` → kohtaukset alkuajan mukaan. Lopun jälkeiset ja päällekkäiset (alle 1 s) pois.
pub fn luvut(chapters: &Value, kesto_s: Option<f64>) -> Vec<Kohtaus> {
    let Some(a) = chapters.as_array() else { return Vec::new() };
    let mut l: Vec<(f64, &str)> = a
        .iter()
        .filter_map(|c| {
            let t = c.get("StartPositionTicks").and_then(Value::as_i64).filter(|t| *t >= 0)?;
            Some((t as f64 / 10_000_000.0, c.get("Name").and_then(Value::as_str).unwrap_or("")))
        })
        .collect();
    l.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<Kohtaus> = Vec::new();
    for (alku, nimi) in l {
        if kesto_s.is_some_and(|k| alku >= k - 1.0) || out.last().is_some_and(|p| alku - p.alku < 1.0) {
            continue;
        }
        let (nimi, rooli) = nimea(nimi);
        out.push(Kohtaus { alku, nimi, rooli });
        if out.len() >= LUVUT_MAX {
            break;
        }
    }
    out
}

/// Viiden minuutin välein; viimeinen vähintään minuutti ennen loppua.
pub fn automaattiset(kesto_s: f64) -> Vec<Kohtaus> {
    if !(kesto_s >= AUTOMAATTISET_ALKAEN_S) {
        return Vec::new();
    }
    (0..LUVUT_MAX)
        .map(|i| i as f64 * VALI_S)
        .take_while(|t| *t < kesto_s - 60.0)
        .map(|alku| Kohtaus { alku, nimi: None, rooli: None })
        .collect()
}

fn tunniste(s: &str) -> String {
    s.replace('-', "").to_ascii_lowercase()
}

fn kesto(v: &Value) -> Option<f64> {
    v.get("RunTimeTicks").and_then(Value::as_i64).filter(|t| *t > 0).map(|t| t as f64 / 10_000_000.0)
}

/// Onko kohteen `Trickplay`-kentässä kuvat tälle versiolle.
fn esikatselukuvat(v: &Value, lahde: &str) -> bool {
    v.get("Trickplay")
        .and_then(Value::as_object)
        .and_then(|o| o.iter().find(|(k, _)| tunniste(k) == tunniste(lahde)))
        .and_then(|(_, w)| w.as_object())
        .is_some_and(|w| !w.is_empty())
}

#[derive(Debug, Deserialize)]
pub struct KohtausQuery {
    lahde: Option<String>,
}

fn vastaus(laji: Option<&str>, l: &[Kohtaus]) -> Json<Value> {
    Json(json!({ "laji": laji, "kohtaukset": l.iter().map(Kohtaus::json).collect::<Vec<_>>() }))
}

/// `GET /api/items/{id}/kohtaukset?lahde=`
pub async fn hae(State(state): State<AppState>, v: Viewer, Path(id): Path<String>, Query(q): Query<KohtausQuery>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    let lahde = match q.lahde.as_deref().filter(|l| !l.is_empty()) {
        Some(l) => {
            check_id(l)?;
            l.to_string()
        }
        None => id.clone(),
    };
    let kentat = || vec![uid(&v), ("fields", "Chapters,MediaSources,Trickplay".to_string())];
    let d = call(&state, &v, Method::GET, &format!("/Items/{id}"), &kentat(), None).await?;
    let (lahdekohde, kesto_s) = if tunniste(&lahde) == tunniste(&id) {
        let k = kesto(&d);
        (d.clone(), k)
    } else {
        // Toinen versio: vain kohteen oma versio kelpaa, ja sen tiedot haetaan profiilin tunnisteella.
        let lahteet = d.get("MediaSources").and_then(Value::as_array);
        let Some(ms) = lahteet.and_then(|a| a.iter().find(|m| m.get("Id").and_then(Value::as_str).is_some_and(|x| tunniste(x) == tunniste(&lahde))))
        else {
            return Ok(vastaus(None, &[]));
        };
        let k = kesto(ms);
        match call(&state, &v, Method::GET, &format!("/Items/{lahde}"), &kentat(), None).await {
            Ok(x) => {
                let k = k.or_else(|| kesto(&x));
                (x, k)
            }
            Err(e) => {
                tracing::debug!(virhe = %e, "version lukujen haku epäonnistui");
                (Value::Null, k)
            }
        }
    };
    let l = luvut(lahdekohde.get("Chapters").unwrap_or(&Value::Null), kesto_s);
    if l.len() >= 2 {
        return Ok(vastaus(Some("luvut"), &l));
    }
    if esikatselukuvat(&d, &lahde) || esikatselukuvat(&lahdekohde, &lahde) {
        let a = kesto_s.map(automaattiset).unwrap_or_default();
        if !a.is_empty() {
            return Ok(vastaus(Some("automaattinen"), &a));
        }
    }
    Ok(vastaus(None, &[]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yleiset_nimet_pois() {
        for n in [
            "Chapter 1", "Chapter 01", "chapter 12", "Kappale 3", "Luku 4", "Kapitel 2", "Chapitre 5", "Capítulo 6", "Scene 10",
            "Part 2", "Part A", "Part 01", "Episode", "12", "00:05:00.000", "1:02:03", "(Unnamed scene)", "Глава 1", "Ch. 3",
            "  ", "", "Chapter",
        ] {
            assert_eq!(nimea(n), (None, None), "{n:?}");
        }
    }

    #[test]
    fn roskat_pois() {
        assert_eq!(nimea("www.exyusubs.com"), (None, None));
        assert_eq!(nimea("Ð“Ð»Ð°Ð²Ð° 1"), (None, None));
        assert_eq!(nimea("Visit http://example.org"), (None, None));
    }

    #[test]
    fn roolit() {
        assert_eq!(nimea("Intro"), (None, Some("alkutunnus")));
        assert_eq!(nimea("Opening Credits"), (None, Some("alkutunnus")));
        assert_eq!(nimea("OP"), (None, Some("alkutunnus")));
        assert_eq!(nimea("End Credits"), (None, Some("lopputekstit")));
        assert_eq!(nimea("credits"), (None, Some("lopputekstit")));
        assert_eq!(nimea("Previously On..."), (None, Some("kertaus")));
        assert_eq!(nimea("Recap"), (None, Some("kertaus")));
    }

    #[test]
    fn oikeat_nimet_sailyvat() {
        assert_eq!(nimea(" What's Your Secret "), (Some("What's Your Secret".into()), None));
        assert_eq!(nimea("Cold Open"), (Some("Cold Open".into()), None));
        assert_eq!(nimea("Año nuevo"), (Some("Año nuevo".into()), None));
        assert_eq!(nimea("Part Intro"), (Some("Part Intro".into()), None));
        assert_eq!(nimea(&"x".repeat(100)).0.unwrap().chars().count(), NIMI_MAX);
    }

    #[test]
    fn luvut_jarjestyksessa_ilman_paallekkaisia() {
        let c = json!([
            { "StartPositionTicks": 6_000_000_000i64, "Name": "Kappale 2" },
            { "StartPositionTicks": 0, "Name": "Intro" },
            { "StartPositionTicks": 6_005_000_000i64, "Name": "Kaksoiskappale" },
            { "StartPositionTicks": 12_000_000_000i64, "Name": "Off to the Hamptons" },
            { "StartPositionTicks": 99_000_000_000i64, "Name": "Lopun jälkeen" },
            { "StartPositionTicks": -5, "Name": "Rikki" }
        ]);
        let l = luvut(&c, Some(5400.0));
        assert_eq!(l.len(), 3);
        assert_eq!(l[0], Kohtaus { alku: 0.0, nimi: None, rooli: Some("alkutunnus") });
        assert_eq!(l[1], Kohtaus { alku: 600.0, nimi: None, rooli: None });
        assert_eq!(l[2].nimi.as_deref(), Some("Off to the Hamptons"));
        assert!(luvut(&json!(null), None).is_empty());
        assert_eq!(luvut(&c, None).len(), 4);
    }

    #[test]
    fn automaattiset_viiden_minuutin_valein() {
        let a = automaattiset(95.0 * 60.0);
        assert_eq!(a.len(), 19);
        assert_eq!(a[1].alku, 300.0);
        assert_eq!(a.last().unwrap().alku, 90.0 * 60.0);
        assert_eq!(automaattiset(18_030.0).last().unwrap().alku, 17_700.0);
        assert!(automaattiset(9.0 * 60.0).is_empty());
        assert!(automaattiset(f64::NAN).is_empty());
        assert_eq!(automaattiset(10.0 * 60.0).len(), 2);
    }

    #[test]
    fn esikatselukuvat_versiolle() {
        let d = json!({ "Trickplay": { "0123456789abcdef0123456789abcdef": { "320": {} } } });
        assert!(esikatselukuvat(&d, "01234567-89ab-cdef-0123-456789abcdef"));
        assert!(!esikatselukuvat(&d, "ffffffffffffffffffffffffffffffff"));
        assert!(!esikatselukuvat(&json!({ "Trickplay": { "0123456789abcdef0123456789abcdef": {} } }), "0123456789abcdef0123456789abcdef"));
    }
}
