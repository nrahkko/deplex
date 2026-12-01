//! Toiston segmentit (beta.46, päätös 7.11.2026, P-MAINOS A): mainoskatkot, alkutunnukset ja lopputekstit.
//!
//! - **Mainoskatkot** tallenteista: `deplex-adbreaks`-kontti ajaa comskipin valmiille tallenteille ja kirjoittaa
//!   `.edl`-tiedoston kansioon `DEPLEX_MAINOKSET`. Tiedoston nimi on avain `sha256(suhteellinen polku + "\n" + koko)`
//!   (32 heksamerkkiä), joten tulos ei koskaan siirry toiselle tai muuttuneelle tiedostolle. Ydin lukee kansion
//!   vain luku -tilassa.
//! - **Alkutunnukset ja lopputekstit**: Jellyfinin media-segmentit (`GET /MediaSegments/{id}`), jos jokin lisäosa
//!   (esim. Intro Skipper) niitä tuottaa. Jellyfinin omat mainossegmentit otetaan myös mukaan.
//!
//! `GET /api/items/{id}/segmentit` profiilin omalla Jellyfin-tunnisteella: kohde, johon profiililla ei ole
//! oikeutta, antaa saman virheen kuin `/api/items/{id}`. Puuttuvat tiedot = tyhjä lista, ei virhettä
//! (toisto ei saa kaatua tähän).

use axum::{
    Json,
    extract::{Path, State},
};
use reqwest::Method;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    auth::session::Viewer,
    error::AppResult,
    media::{call, check_id, uid},
    state::AppState,
};

const TICKS: f64 = 10_000_000.0;
/// Lyhyemmät katkot jätetään pois (comskipin satunnaiset mustat ruudut).
const MIN_PITUUS: f64 = 5.0;
const EDL_MAX: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Segmentti {
    pub laji: &'static str,
    pub alku: f64,
    pub loppu: f64,
}

impl Segmentti {
    fn json(&self) -> Value {
        json!({ "kind": self.laji, "start": (self.alku * 10.0).round() / 10.0, "end": (self.loppu * 10.0).round() / 10.0 })
    }
}

/// Tallenteen avain: sama laskenta kuin `deploy/adbreaks/mainos.sh`:ssa.
pub fn avain(suhteellinen: &str, koko: u64) -> String {
    let h = Sha256::digest(format!("{suhteellinen}\n{koko}").as_bytes());
    hex::encode(h)[..32].to_string()
}

/// comskipin `.edl`: rivit `alku loppu tyyppi` sekunteina. Tyypit 0 (leikkaa) ja 3 (mainos) = mainos.
pub fn jasenna_edl(s: &str, kesto: Option<f64>) -> Vec<Segmentti> {
    let mut v: Vec<Segmentti> = s
        .lines()
        .take(500)
        .filter_map(|r| {
            let mut o = r.split_whitespace();
            let a: f64 = o.next()?.parse().ok()?;
            let b: f64 = o.next()?.parse().ok()?;
            let t = o.next().unwrap_or("0");
            if !matches!(t, "0" | "3") || !a.is_finite() || !b.is_finite() || a < 0.0 {
                return None;
            }
            let b = kesto.map_or(b, |k| b.min(k));
            (b - a >= MIN_PITUUS).then_some(Segmentti { laji: "mainos", alku: a, loppu: b })
        })
        .collect();
    v.sort_by(|x, y| x.alku.total_cmp(&y.alku));
    v
}

fn jellyfin_laji(t: &str) -> Option<&'static str> {
    match t {
        "Intro" => Some("alkutunnus"),
        "Outro" => Some("lopputekstit"),
        "Commercial" => Some("mainos"),
        "Recap" => Some("kertaus"),
        _ => None,
    }
}

pub fn jellyfin_segmentit(v: &Value) -> Vec<Segmentti> {
    v.get("Items")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|s| {
                    let laji = jellyfin_laji(s.get("Type")?.as_str()?)?;
                    let alku = s.get("StartTicks")?.as_i64()? as f64 / TICKS;
                    let loppu = s.get("EndTicks")?.as_i64()? as f64 / TICKS;
                    (loppu - alku >= 1.0 && alku >= 0.0).then_some(Segmentti { laji, alku, loppu })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Mainoskatkot tallenteelle, jos se on tallennekansiossa ja tulos on olemassa.
async fn mainoskatkot(state: &AppState, polku: &str, koko: u64, kesto: Option<f64>) -> Vec<Segmentti> {
    let (Some(kansio), Some(juuri)) = (&state.cfg.mainokset, &state.cfg.livetv.recording_path) else {
        return Vec::new();
    };
    let juuri = juuri.trim_end_matches('/');
    let Some(rel) = polku.strip_prefix(juuri).and_then(|r| r.strip_prefix('/')) else {
        return Vec::new();
    };
    if rel.split('/').any(|o| o == "..") {
        return Vec::new();
    }
    let tiedosto = kansio.join(format!("{}.edl", avain(rel, koko)));
    match tokio::fs::metadata(&tiedosto).await {
        Ok(m) if m.is_file() && m.len() <= EDL_MAX => {}
        _ => return Vec::new(),
    }
    match tokio::fs::read_to_string(&tiedosto).await {
        Ok(s) => jasenna_edl(&s, kesto),
        Err(e) => {
            tracing::warn!(virhe = %e, "mainoskatkojen luku epäonnistui");
            Vec::new()
        }
    }
}

/// Segmentit päällekkäisyydet poistaen: tallenteen omat mainoskatkot voittavat Jellyfinin mainossegmentit.
pub fn yhdista(mut omat: Vec<Segmentti>, jf: Vec<Segmentti>) -> Vec<Segmentti> {
    let omia_mainoksia = omat.iter().any(|s| s.laji == "mainos");
    omat.extend(jf.into_iter().filter(|s| !(omia_mainoksia && s.laji == "mainos")));
    omat.sort_by(|x, y| x.alku.total_cmp(&y.alku));
    omat
}

pub async fn hae(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    // Kohde profiilin tunnisteella: sama oikeustarkistus kuin kohteen sivulla.
    let it = call(&state, &v, Method::GET, &format!("/Items/{id}"), &[uid(&v), ("fields", "Path,MediaSources".into())], None).await?;
    let lahde = it.get("MediaSources").and_then(Value::as_array).and_then(|a| a.first());
    let polku = lahde.and_then(|m| m.get("Path")).or_else(|| it.get("Path")).and_then(Value::as_str).unwrap_or("");
    let koko = lahde.and_then(|m| m.get("Size")).and_then(Value::as_u64).unwrap_or(0);
    let kesto = it.get("RunTimeTicks").and_then(Value::as_i64).map(|t| t as f64 / TICKS);
    let omat = if polku.is_empty() || koko == 0 { Vec::new() } else { mainoskatkot(&state, polku, koko, kesto).await };
    let jf = match call(&state, &v, Method::GET, &format!("/MediaSegments/{id}"), &[], None).await {
        Ok(r) => jellyfin_segmentit(&r),
        Err(_) => Vec::new(),
    };
    let kaikki = yhdista(omat, jf);
    Ok(Json(json!({ "segments": kaikki.iter().map(Segmentti::json).collect::<Vec<_>>() })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avain_on_vakaa() {
        // Sama arvo kuin: printf 'Other/a b.ts\n123' | sha256sum | cut -c1-32
        assert_eq!(avain("Other/a b.ts", 123), "ed2edf36824dbb1f6dbbb335db75b445");
        assert_ne!(avain("Other/a b.ts", 123), avain("Other/a b.ts", 124));
        assert_eq!(avain("Other/a b.ts", 123).len(), 32);
    }

    #[test]
    fn edl() {
        let s = "0.00\t12.10\t3\n720.50 965.24 3\n1500 1502 3\n2000 2300 1\nroskaa\n3000 3500 0\n7000 7600 3\n";
        let v = jasenna_edl(s, Some(7500.0));
        assert_eq!(v.iter().map(|x| (x.alku, x.loppu)).collect::<Vec<_>>(), vec![(0.0, 12.1), (720.5, 965.24), (3000.0, 3500.0), (7000.0, 7500.0)]);
        assert!(jasenna_edl("", None).is_empty());
        assert!(jasenna_edl("-5 30 3\nNaN 5 3", None).is_empty());
    }

    #[test]
    fn jellyfin() {
        let v = json!({"Items": [
            {"Type": "Intro", "StartTicks": 0, "EndTicks": 900_000_000i64},
            {"Type": "Outro", "StartTicks": 25_000_000_000i64, "EndTicks": 26_000_000_000i64},
            {"Type": "Preview", "StartTicks": 0, "EndTicks": 10},
            {"Type": "Commercial", "StartTicks": 10_000_000_000i64, "EndTicks": 11_000_000_000i64}
        ]});
        let s = jellyfin_segmentit(&v);
        assert_eq!(s.iter().map(|x| x.laji).collect::<Vec<_>>(), vec!["alkutunnus", "lopputekstit", "mainos"]);
        assert_eq!((s[0].alku, s[0].loppu), (0.0, 90.0));
        let y = yhdista(vec![Segmentti { laji: "mainos", alku: 500.0, loppu: 600.0 }], s);
        assert_eq!(y.iter().map(|x| x.laji).collect::<Vec<_>>(), vec!["alkutunnus", "mainos", "lopputekstit"], "Jellyfinin mainos pois, kun omia on");
    }
}
