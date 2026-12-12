//! 0.29.0: julkaisutiedot sovellusten päivitysilmoitukseen. Sovellus (työpöytä, puhelin, televisio, Sailfish,
//! Koti-valikon verkkosovellus) vertaa omaa versiotaan palvelimen versioon ja näyttää ennen päivitystä, mitä
//! välissä on lisätty, muutettu, korjattu ja poistettu, sekä julkaisujen varoitukset. Päivitys on aina käyttäjän
//! valinta: palvelin vain kertoo.
//!
//! Lähteet käännetään ytimeen: `CHANGELOG.md` (osiot ja kohdat, englanniksi) ja `docs/releases.json` (yhteenveto ja
//! varoitukset suomeksi ja englanniksi). `GET /api/julkaisutiedot?alkaen=0.27.0` ei vaadi istuntoa: tiedot ovat samat
//! kuin projektin julkisilla sivuilla.

use std::sync::LazyLock;

use axum::{Json, extract::Query};
use serde::Deserialize;
use serde_json::{Value, json};

const MUUTOSLOKI: &str = include_str!("../../../CHANGELOG.md");
const JULKAISUT: &str = include_str!("../../../docs/releases.json");
const ENINTAAN: usize = 30;

/// Versio vertailuun: `0.27.1` → (0, 27, 1); esiversiot (`0.3.0-pre.2`) ja kelvottomat → `None`.
pub fn versio(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim().trim_start_matches('v');
    if s.contains('-') {
        return None;
    }
    let mut o = s.split('.').map(|x| x.parse::<u32>().ok());
    let v = (o.next()??, o.next()??, o.next()??);
    if o.next().is_some() {
        return None;
    }
    Some(v)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Julkaisu {
    pub versio: String,
    pub paiva: String,
    /// (osion nimi pienillä: added, changed, fixed, removed, security, deprecated; kohdat)
    pub osiot: Vec<(String, Vec<String>)>,
}

/// Markdownin korostukset ja linkit pois: `**a**` → a, `*a*` → a, `` `a` `` → a, `[a](b)` → a.
fn siisti(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut ch = s.chars().peekable();
    while let Some(c) = ch.next() {
        match c {
            '*' | '`' => {}
            '[' => {
                let mut teksti = String::new();
                let mut suljettu = false;
                for d in ch.by_ref() {
                    if d == ']' {
                        suljettu = true;
                        break;
                    }
                    teksti.push(d);
                }
                out.push_str(&teksti);
                if suljettu && ch.peek() == Some(&'(') {
                    for d in ch.by_ref() {
                        if d == ')' {
                            break;
                        }
                    }
                } else if !suljettu {
                    out.insert(out.len() - teksti.len(), '[');
                }
            }
            _ => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Jäsentää muutoslokin: `## [x.y.z] — päivä`, `### Osio`, kohdat `- …` (jatkorivit sisennettyinä).
pub fn jasenna(md: &str) -> Vec<Julkaisu> {
    let mut out: Vec<Julkaisu> = Vec::new();
    let mut osio: Option<String> = None;
    for rivi in md.lines() {
        if let Some(otsikko) = rivi.strip_prefix("## ") {
            osio = None;
            let Some(v) = otsikko.strip_prefix('[').and_then(|x| x.split_once(']')) else { continue };
            if versio(v.0).is_none() {
                continue;
            }
            let paiva = v.1.trim().trim_start_matches(['—', '-', '–']).trim().to_string();
            out.push(Julkaisu { versio: v.0.to_string(), paiva, osiot: Vec::new() });
            continue;
        }
        let Some(j) = out.last_mut() else { continue };
        if let Some(o) = rivi.strip_prefix("### ") {
            let nimi = o.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
            osio = Some(nimi.clone());
            j.osiot.push((nimi, Vec::new()));
            continue;
        }
        if osio.is_none() {
            continue;
        }
        let Some((_, kohdat)) = j.osiot.last_mut() else { continue };
        if let Some(k) = rivi.strip_prefix("- ") {
            kohdat.push(k.trim().to_string());
        } else if rivi.starts_with("  ") && !rivi.trim().is_empty() {
            if let Some(viim) = kohdat.last_mut() {
                viim.push(' ');
                viim.push_str(rivi.trim());
            }
        }
    }
    for j in &mut out {
        for (_, k) in &mut j.osiot {
            for x in k.iter_mut() {
                *x = siisti(x);
            }
        }
        j.osiot.retain(|(_, k)| !k.is_empty());
    }
    out
}

static LOKI: LazyLock<Vec<Julkaisu>> = LazyLock::new(|| jasenna(MUUTOSLOKI));
static TIEDOT: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(JULKAISUT).unwrap_or(Value::Null));

#[derive(Deserialize, Default)]
pub struct Kysely {
    /// Sovelluksen oma versio: julkaisut tätä uudemmat (ja enintään palvelimen versio).
    alkaen: Option<String>,
}

/// Julkaisut, jotka ovat uudempia kuin `alkaen` ja enintään `asti`, uusin ensin.
pub fn valilta(alkaen: Option<&str>, asti: &str) -> Vec<Value> {
    let a = alkaen.and_then(versio);
    let b = versio(asti);
    let tiedot = TIEDOT["releases"].as_array().cloned().unwrap_or_default();
    LOKI.iter()
        .filter(|j| {
            let v = versio(&j.versio);
            v.is_some() && a.is_none_or(|a| v > Some(a)) && b.is_none_or(|b| v <= Some(b))
        })
        .take(ENINTAAN)
        .map(|j| {
            let t = tiedot.iter().find(|r| r["version"].as_str() == Some(j.versio.as_str())).cloned().unwrap_or(Value::Null);
            let osiot: serde_json::Map<String, Value> = j.osiot.iter().map(|(n, k)| (n.clone(), json!(k))).collect();
            json!({
                "versio": j.versio,
                "paiva": j.paiva,
                "yhteenveto": t["summary"],
                "varoitukset": t["warnings"].as_array().cloned().unwrap_or_default(),
                "osiot": osiot,
            })
        })
        .collect()
}

/// `GET /api/julkaisutiedot?alkaen=0.27.0`: palvelimen versio ja julkaisut sovelluksen version jälkeen.
pub async fn hae(Query(q): Query<Kysely>) -> Json<Value> {
    let palvelin = env!("CARGO_PKG_VERSION");
    let alkaen = q.alkaen.as_deref().filter(|s| s.len() <= 32);
    let uudempi = alkaen.and_then(versio).zip(versio(palvelin)).is_some_and(|(a, p)| a > p);
    Json(json!({
        "versio": palvelin,
        "julkaisut": valilta(alkaen, palvelin),
        // Sovellus on uudempi kuin palvelin: päivitystä ei tarjota (palvelin kannattaa päivittää).
        "sovellusUudempi": uudempi,
        "julkaisusivu": format!("https://github.com/nrahkko/deplex/releases/tag/v{palvelin}"),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ESIMERKKI: &str = "# Changelog\n\n## [Unreleased]\n\n## [0.3.0] — 2026-12-12\n\n### Added\n\n- **Offline**: a *new*\n  thing with [docs](docs/x.md).\n- `Second` item.\n\n### Removed\n\n- Old thing.\n\n## [0.2.1] — 2026-12-11\n\n### Fixed\n\n- A fix.\n\n## [0.2.0-pre.1] — 2026-12-01\n\n### Added\n\n- Pre.\n";

    #[test]
    fn versiot() {
        assert_eq!(versio("v0.27.1"), Some((0, 27, 1)));
        assert_eq!(versio("0.3.0-pre.2"), None);
        assert_eq!(versio("1.2"), None);
        assert!(versio("0.10.0") > versio("0.9.9"));
    }

    #[test]
    fn jasennys() {
        let j = jasenna(ESIMERKKI);
        assert_eq!(j.len(), 2, "keskeneräinen ja esiversio pois");
        assert_eq!(j[0].versio, "0.3.0");
        assert_eq!(j[0].paiva, "2026-12-12");
        assert_eq!(j[0].osiot[0], ("added".into(), vec!["Offline: a new thing with docs.".into(), "Second item.".into()]));
        assert_eq!(j[0].osiot[1], ("removed".into(), vec!["Old thing.".into()]));
        assert_eq!(j[1].osiot[0].0, "fixed");
    }

    #[test]
    fn oikea_muutosloki_jasentyy() {
        assert!(LOKI.len() > 20, "muutoslokissa on julkaisuja");
        assert!(LOKI.iter().all(|j| versio(&j.versio).is_some()));
        let v = valilta(Some("0.26.0"), "0.27.0");
        assert_eq!(v.len(), 1);
        assert_eq!(v[0]["versio"], "0.27.0");
        assert!(v[0]["osiot"]["added"].as_array().is_some_and(|a| !a.is_empty()));
        assert!(v[0]["yhteenveto"]["fi"].is_string(), "yhteenveto releases.jsonista");
        assert!(valilta(Some("0.27.0"), "0.27.0").is_empty());
        assert_eq!(valilta(Some("0.20.0"), "0.22.0").iter().map(|j| j["versio"].as_str().unwrap().to_string()).collect::<Vec<_>>(), ["0.22.0", "0.21.3", "0.21.2", "0.21.1", "0.21.0", "0.20.1"]);
    }
}
