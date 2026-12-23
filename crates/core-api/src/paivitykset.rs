//! 0.18.0: päivitysten tarkistus ylläpidossa (päätös C, 6.12.2026).
//!
//! Deplex ei päivitä itseään: ydin ei saa Dockerin ohjausliitäntää. Ylläpitäjä painaa *Tarkista päivitykset*, ydin
//! hakee julkaisun `releases.json`-tiedoston (vain silloin, ei taustalla) ja kertoo nykyisen ja uusimman version,
//! päivityksen tyypin (korjaus / ominaisuus / pääversio) ja koon (pieni / suuri), välissä olevien versioiden
//! vaikutukset sekä komennon, jolla päivitys tehdään. Suuri = pääversio tai yksikin varoitustason vaikutus
//! (tietokantamuutos, ominaisuus poistuu, median käsittely muuttuu, vaatii toimenpiteitä).
//!
//! Ympäristö: `DEPLEX_UPDATE_CHECK=off` piilottaa toiminnon; `DEPLEX_UPDATE_REPO` (oletus `nrahkko/deplex`) ja
//! `DEPLEX_UPDATE_URL` (oletus repon uusimman julkaisun `releases.json`). Asennusohjelma kirjoittaa
//! `DEPLEX_INSTALL_METHOD` (`sh`/`ps1`) ja `DEPLEX_INSTALL_DIR`, joista komento muodostetaan.

use std::{
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use axum::{Json, extract::{Query, State}};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    auth::session::AdminAuth,
    error::{AppError, AppResult},
    state::AppState,
};

const OLETUSREPO: &str = "nrahkko/deplex";
/// Painallus hakee aina tuoreen tiedon; saman 5 s sisällä näytetään edellinen tulos (toistuvat painallukset).
const UUSI_HAKU_VALI: Duration = Duration::from_secs(5);
const MAX_KOKO: usize = 1 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Versio(pub u64, pub u64, pub u64);

impl Versio {
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim().trim_start_matches('v');
        let core = s.split(['-', '+']).next()?;
        let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
        let v = Versio(it.next()??, it.next()??, it.next()??);
        it.next().is_none().then_some(v)
    }
}

impl std::fmt::Display for Versio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// Päivityksen tyyppi version numeroista: korjaus (x.y.Z), ominaisuus (x.Y.0), pääversio (X.0.0).
pub fn tyyppi(nyt: Versio, uusin: Versio) -> &'static str {
    if uusin.0 != nyt.0 {
        "major"
    } else if uusin.1 != nyt.1 {
        "feature"
    } else {
        "fix"
    }
}

/// Välissä olevat julkaisut (nykyistä uudemmat, uusimpaan asti), uusin ensin, sekä tieto siitä, kattaako lista
/// nykyisen version (vanhemmista versioista ei ole vaikutustietoja).
pub fn valiin(julkaisut: &[Value], nyt: Versio, uusin: Versio) -> (Vec<Value>, bool) {
    let mut out: Vec<(Versio, Value)> = julkaisut
        .iter()
        .filter_map(|r| Some((Versio::parse(r["version"].as_str()?)?, r.clone())))
        .filter(|(v, _)| *v > nyt && *v <= uusin)
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    let vanhin = julkaisut.iter().filter_map(|r| Versio::parse(r["version"].as_str()?)).min();
    (out.into_iter().map(|(_, r)| r).collect(), vanhin.is_some_and(|v| v <= nyt))
}

/// Shell-merkkijono yksinkertaisiin lainausmerkkeihin (sh).
fn sh_lainaa(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// PowerShell-merkkijono yksinkertaisiin lainausmerkkeihin.
fn ps_lainaa(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// 0.38.0: asentajan komennot tälle versiolle lisävalitsimin (esim. tekoälyn lisäys tai poisto).
/// `sh_lisa` lisätään sh-komentoon ja `ps_lisa` PowerShell-komentoon sellaisenaan (vain vakioita, ei käyttäjän syötettä).
pub fn asennuskomennot(versio: &str, kansio: Option<&str>, sh_lisa: &str, ps_lisa: &str) -> Value {
    let repo = repo();
    let tag = format!("v{versio}");
    let kansio = kansio.filter(|k| !k.is_empty() && k.len() < 500 && !k.contains(['\n', '\r', '\0']));
    let sh_dir = kansio.map(|k| format!(" --dir {}", sh_lainaa(k))).unwrap_or_default();
    let ps_dir = kansio.map(|k| format!(" -Dir {}", ps_lainaa(k))).unwrap_or_default();
    json!([
        { "method": "sh", "command": format!("curl -fsSL https://github.com/{repo}/releases/download/{tag}/install.sh | sh -s -- --version {tag}{sh_dir} {sh_lisa}") },
        { "method": "ps1", "command": format!("& ([scriptblock]::Create((irm https://github.com/{repo}/releases/download/{tag}/install.ps1))) -Version {tag}{ps_dir} {ps_lisa}") },
    ])
}

/// Komennot päivitykseen tähän versioon, asennustavan mukaiset ensin.
pub fn komennot(repo: &str, uusin: Versio, tapa: Option<&str>, kansio: Option<&str>) -> Vec<Value> {
    let tag = format!("v{uusin}");
    let kansio = kansio.filter(|k| !k.is_empty() && k.len() < 500 && !k.contains(['\n', '\r', '\0']));
    let sh = {
        let dir = kansio.map(|k| format!(" --dir {}", sh_lainaa(k))).unwrap_or_default();
        format!("curl -fsSL https://github.com/{repo}/releases/download/{tag}/install.sh | sh -s -- --version {tag}{dir}")
    };
    let ps1 = {
        let dir = kansio.map(|k| format!(" -Dir {}", ps_lainaa(k))).unwrap_or_default();
        format!("& ([scriptblock]::Create((irm https://github.com/{repo}/releases/download/{tag}/install.ps1))) -Version {tag}{dir}")
    };
    let compose = format!("DEPLEX_VERSION={uusin}   # .env or the stack's variables, then: docker compose pull && docker compose up -d");
    let mut out = vec![
        json!({ "method": "sh", "command": sh }),
        json!({ "method": "ps1", "command": ps1 }),
        json!({ "method": "compose", "command": compose }),
    ];
    if let Some(t) = tapa {
        out.sort_by_key(|c| c["method"].as_str() != Some(t));
    }
    out
}

/// Tulos julkaisutiedoista: kaikki muu kuin haku (testattava ilman verkkoa).
pub fn tulos(d: &Value, nyt: Versio, repo: &str, tapa: Option<&str>, kansio: Option<&str>) -> AppResult<Value> {
    let julkaisut = d["releases"].as_array().filter(|_| d["schema"] == 1).ok_or_else(|| {
        AppError::Upstream("releases.json: tuntematon muoto".into())
    })?;
    let uusin = julkaisut
        .iter()
        .filter_map(|r| Versio::parse(r["version"].as_str()?))
        .max()
        .ok_or_else(|| AppError::Upstream("releases.json: ei julkaisuja".into()))?;
    let ajan_tasalla = uusin <= nyt;
    let (valissa, kattaa) = valiin(julkaisut, nyt, uusin);
    let varoitukset: Vec<Value> = valissa
        .iter()
        .flat_map(|r| {
            let v = r["version"].clone();
            r["warnings"].as_array().cloned().unwrap_or_default().into_iter().map(move |mut w| {
                w["version"] = v.clone();
                w
            })
        })
        .collect();
    let tyyppi_ = if ajan_tasalla { Value::Null } else { json!(tyyppi(nyt, uusin)) };
    let suuri = !ajan_tasalla && (uusin.0 != nyt.0 || !kattaa || varoitukset.iter().any(|w| w["level"] == "warning"));
    Ok(json!({
        "enabled": true,
        "current": nyt.to_string(),
        "latest": uusin.to_string(),
        "upToDate": ajan_tasalla,
        "type": tyyppi_,
        "size": if ajan_tasalla { Value::Null } else if suuri { json!("large") } else { json!("small") },
        "coversCurrent": kattaa,
        "releases": valissa,
        "warnings": varoitukset,
        "notesUrl": format!("https://github.com/{repo}/releases/tag/v{uusin}"),
        "changelogUrl": format!("https://github.com/{repo}/blob/v{uusin}/CHANGELOG.md"),
        "backupUrl": format!("https://github.com/{repo}/blob/v{uusin}/docs/install.md#backups"),
        "installMethod": tapa,
        "commands": if ajan_tasalla { json!([]) } else { json!(komennot(repo, uusin, tapa, kansio)) },
    }))
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn kaytossa() -> bool {
    !matches!(env("DEPLEX_UPDATE_CHECK").as_deref(), Some("off" | "0" | "false" | "no"))
}

fn repo() -> String {
    env("DEPLEX_UPDATE_REPO")
        .filter(|r| r.split('/').count() == 2 && r.chars().all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c)))
        .unwrap_or_else(|| OLETUSREPO.into())
}

fn osoite(repo: &str) -> String {
    env("DEPLEX_UPDATE_URL").unwrap_or_else(|| format!("https://github.com/{repo}/releases/latest/download/releases.json"))
}

/// Oma asiakas: uudelleenohjaus vain GitHubin latauspalvelimille (tai testin omaan osoitteeseen).
fn asiakas(url: &str) -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    let oma = reqwest::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string));
    C.get_or_init(move || {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(15))
            .user_agent(concat!("deplex/", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::custom(move |a| {
                let host = a.url().host_str().unwrap_or("");
                let ok = a.url().scheme() == "https"
                    && (host == "github.com" || host.ends_with(".githubusercontent.com"))
                    || oma.as_deref() == Some(host);
                if a.previous().len() >= 5 || !ok { a.stop() } else { a.follow() }
            }))
            .build()
            .expect("reqwest-asiakas")
    })
}

struct Muisti {
    haettu: Instant,
    tulos: Value,
}

fn muisti() -> &'static Mutex<Option<Muisti>> {
    static M: OnceLock<Mutex<Option<Muisti>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(None))
}

/// Julkaisutiedot verkosta. Virhe: `unreachable` (ei yhteyttä), `bad_response` (väärä vastaus).
async fn hae(url: &str) -> Result<Value, &'static str> {
    let v = asiakas(url).get(url).send().await.map_err(|_| "unreachable")?;
    if !v.status().is_success() {
        return Err("bad_response");
    }
    let tavut = v.bytes().await.map_err(|_| "unreachable")?;
    if tavut.len() > MAX_KOKO {
        return Err("bad_response");
    }
    serde_json::from_slice(&tavut).map_err(|_| "bad_response")
}

#[derive(Deserialize)]
pub struct Kysely {
    /// Hyväksytään vanhoilta sivuilta; jokainen painallus hakee joka tapauksessa uudelleen.
    #[serde(default)]
    #[allow(dead_code)]
    uudelleen: Option<String>,
}

/// `GET /api/admin/paivitykset`: tarkistus (painikkeesta), aina tuore haku (enintään 5 s välein).
pub async fn admin_paivitykset(
    State(_state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Query(q): Query<Kysely>,
) -> AppResult<Json<Value>> {
    let _ = (auth, q);
    Ok(Json(tarkista().await))
}

/// Päivitysten tarkistus (ylläpidon painike ja tekoälyavustajan `check_update`): tuore haku, enintään 5 s välein.
pub async fn tarkista() -> Value {
    if !kaytossa() {
        return json!({ "enabled": false, "current": env!("CARGO_PKG_VERSION") });
    }
    if let Some(m) = muisti().lock().unwrap().as_ref() {
        let ika = m.haettu.elapsed();
        if ika < UUSI_HAKU_VALI {
            let mut t = m.tulos.clone();
            t["checkedSecondsAgo"] = json!(ika.as_secs());
            return t;
        }
    }
    let repo = repo();
    let nyt = Versio::parse(env!("CARGO_PKG_VERSION")).expect("oma versio");
    let d = match hae(&osoite(&repo)).await {
        Ok(d) => d,
        Err(syy) => {
            tracing::warn!(tapahtuma = "paivitys_tarkistus", syy, "päivitysten tarkistus ei onnistunut");
            return json!({ "enabled": true, "current": nyt.to_string(), "error": syy });
        }
    };
    let tapa = env("DEPLEX_INSTALL_METHOD").filter(|t| matches!(t.as_str(), "sh" | "ps1" | "compose"));
    let kansio = env("DEPLEX_INSTALL_DIR");
    let t = match tulos(&d, nyt, &repo, tapa.as_deref(), kansio.as_deref()) {
        Ok(t) => t,
        Err(_) => return json!({ "enabled": true, "current": nyt.to_string(), "error": "bad_response" }),
    };
    tracing::info!(tapahtuma = "paivitys_tarkistus", nykyinen = %nyt, uusin = %t["latest"], "päivitykset tarkistettu");
    *muisti().lock().unwrap() = Some(Muisti { haettu: Instant::now(), tulos: t.clone() });
    let mut t = t;
    t["checkedSecondsAgo"] = json!(0);
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d() -> Value {
        json!({ "schema": 1, "releases": [
            { "version": "0.20.0", "warnings": [] },
            { "version": "0.19.1", "warnings": [{ "kind": "changed", "level": "notice", "en": "n", "fi": "n" }] },
            { "version": "0.19.0", "warnings": [{ "kind": "database", "level": "warning", "en": "db", "fi": "kanta" }] },
            { "version": "0.18.0", "warnings": [] },
        ]})
    }

    #[test]
    fn versiot() {
        assert_eq!(Versio::parse("v0.17.0"), Some(Versio(0, 17, 0)));
        assert_eq!(Versio::parse("1.2.3-beta.1"), Some(Versio(1, 2, 3)));
        assert_eq!(Versio::parse("1.2"), None);
        assert_eq!(Versio::parse("1.2.3.4"), None);
        assert!(Versio(0, 10, 2) < Versio(0, 11, 0));
        assert_eq!(tyyppi(Versio(0, 19, 0), Versio(0, 19, 1)), "fix");
        assert_eq!(tyyppi(Versio(0, 18, 0), Versio(0, 19, 1)), "feature");
        assert_eq!(tyyppi(Versio(0, 19, 0), Versio(1, 0, 0)), "major");
    }

    #[test]
    fn suuri_kun_valissa_varoitus() {
        let t = tulos(&d(), Versio(0, 18, 0), "o/r", None, None).unwrap();
        assert_eq!(t["latest"], "0.20.0");
        assert_eq!(t["type"], "feature");
        assert_eq!(t["size"], "large");
        assert_eq!(t["releases"].as_array().unwrap().len(), 3);
        assert_eq!(t["warnings"][1]["version"], "0.19.0");
        assert_eq!(t["notesUrl"], "https://github.com/o/r/releases/tag/v0.20.0");
    }

    #[test]
    fn pieni_kun_vain_huomioita() {
        let t = tulos(&d(), Versio(0, 19, 0), "o/r", None, None).unwrap();
        assert_eq!(t["size"], "small");
        assert_eq!(t["warnings"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn ajan_tasalla_ja_tuntematon_vanha() {
        let t = tulos(&d(), Versio(0, 20, 0), "o/r", None, None).unwrap();
        assert_eq!(t["upToDate"], true);
        assert!(t["commands"].as_array().unwrap().is_empty());
        let t = tulos(&d(), Versio(0, 9, 0), "o/r", None, None).unwrap();
        assert_eq!(t["coversCurrent"], false);
        assert_eq!(t["size"], "large");
    }

    #[test]
    fn komennot_lainattuina_ja_asennustapa_ensin() {
        let k = komennot("o/r", Versio(0, 20, 0), Some("ps1"), Some("C:\\Users\\O'Brien\\deplex"));
        assert_eq!(k[0]["method"], "ps1");
        assert!(k[0]["command"].as_str().unwrap().ends_with("-Version v0.20.0 -Dir 'C:\\Users\\O''Brien\\deplex'"));
        let k = komennot("o/r", Versio(0, 20, 0), Some("sh"), Some("/home/a b/it's"));
        assert_eq!(k[0]["command"], "curl -fsSL https://github.com/o/r/releases/download/v0.20.0/install.sh | sh -s -- --version v0.20.0 --dir '/home/a b/it'\\''s'");
        let k = komennot("o/r", Versio(0, 20, 0), None, Some("/x\n; rm -rf /"));
        assert!(!k[0]["command"].as_str().unwrap().contains("rm -rf"));
    }

    #[test]
    fn vaara_muoto() {
        assert!(tulos(&json!({ "schema": 2, "releases": [] }), Versio(0, 1, 0), "o/r", None, None).is_err());
        assert!(tulos(&json!({ "schema": 1, "releases": [] }), Versio(0, 1, 0), "o/r", None, None).is_err());
    }
}
