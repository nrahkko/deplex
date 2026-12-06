//! 1.6 (U1): sarjan puuttuvat jaksot ja niiden pyytäminen (vikailmoitus 4.12.2026 "Rings of Power is missing a
//! bunch of episodes": katsoja ei nähnyt, että jaksoja puuttuu, eikä voinut tehdä asialle mitään).
//!
//! Tieto tulee Sonarrista, joka tietää mitkä jaksot on esitetty ja mitkä niistä ovat seurannassa:
//! - puuttuva = esitetty, seurannassa, Sonarrilla ei tiedostoa **eikä** jaksoa ole kirjastossa (kopiot yhdistettyinä,
//!   sarjat.rs) — kirjastossa voi olla jaksoja, joita Sonarr ei tunne.
//! - seuraamattomia jaksoja ei näytetä: kokonaan pyytämättömät kaudet kuuluvat toiveisiin (Seerr).
//! - "Pyydä puuttuvat jaksot" käynnistää Sonarrin haun näille jaksoille. Mitään ei poisteta eikä seurantaa muuteta.
//!
//! Ydin ei saa Sonarrin API-avainta: yhteys kulkee media-arr-sillan kautta (`DEPLEX_SONARR_URL`), joka lisää avaimen
//! ja päästää läpi vain sarjalistan, jaksolistan, latausjonon ja jaksohaun (`POST /api/v3/command?episodeIds=1,2`,
//! runko rakennetaan sillassa). Puuttuu = ominaisuus pois.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::Result;
use axum::{
    Json,
    extract::{Path, State},
};
use reqwest::Method;
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{
    auth::session::Viewer,
    error::{AppError, AppResult},
    media::{call, check_id, uid},
    state::AppState,
};

/// Sarjalista muistissa (Sonarrin sarjat muuttuvat harvoin; uusi toive näkyy viimeistään tämän jälkeen).
const SARJAT_TTL: Duration = Duration::from_secs(300);
/// Sama sarja voidaan pyytää uudelleen aikaisintaan tämän jälkeen (hakupalveluja ei kuormiteta turhaan).
const PYYNTO_VALI: Duration = Duration::from_secs(1800);
/// Enintään näin monta jaksoa yhdellä pyynnöllä (loput seuraavalla).
const PYYNTO_MAX: usize = 60;
/// Sillan `episodeIds`-kenttä hyväksyy enintään 100 numeroa.
const LISTA_MAX: usize = 400;

#[derive(Clone, Debug)]
struct SonarrSarja {
    id: i64,
    tvdb: Option<i64>,
    tmdb: Option<i64>,
    imdb: Option<String>,
}

pub struct Sonarr {
    http: reqwest::Client,
    base: String,
    sarjat: Mutex<Option<(Instant, Arc<Vec<SonarrSarja>>)>>,
    pyynnot: Mutex<HashMap<i64, (Instant, OffsetDateTime)>>,
}

impl Sonarr {
    pub fn new(url: &url::Url) -> Result<Self> {
        let http = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("media-ydin/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self {
            http,
            base: url.as_str().trim_end_matches('/').to_string(),
            sarjat: Mutex::new(None),
            pyynnot: Mutex::new(HashMap::new()),
        })
    }

    async fn hae(&self, method: Method, polku: &str, kysely: &[(&str, String)]) -> AppResult<Value> {
        let r = self
            .http
            .request(method, format!("{}{polku}", self.base))
            .query(kysely)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("Sonarr ei vastaa: {}", if e.is_timeout() { "aikakatkaisu" } else { "yhteysvirhe" })))?;
        let tila = r.status();
        if !tila.is_success() {
            return Err(AppError::Upstream(format!("Sonarr vastasi {}", tila.as_u16())));
        }
        r.json::<Value>().await.map_err(|_| AppError::Upstream("Sonarrin vastaus ei ole JSONia".into()))
    }

    async fn sarjat(&self) -> AppResult<Arc<Vec<SonarrSarja>>> {
        if let Some((t, l)) = self.sarjat.lock().unwrap().as_ref() {
            if t.elapsed() < SARJAT_TTL {
                return Ok(l.clone());
            }
        }
        let v = self.hae(Method::GET, "/api/v3/series", &[]).await?;
        let lista: Vec<SonarrSarja> = v
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|s| {
                        Some(SonarrSarja {
                            id: s.get("id")?.as_i64()?,
                            tvdb: s.get("tvdbId").and_then(Value::as_i64).filter(|n| *n > 0),
                            tmdb: s.get("tmdbId").and_then(Value::as_i64).filter(|n| *n > 0),
                            imdb: s.get("imdbId").and_then(Value::as_str).filter(|x| !x.is_empty()).map(str::to_ascii_lowercase),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let lista = Arc::new(lista);
        *self.sarjat.lock().unwrap() = Some((Instant::now(), lista.clone()));
        Ok(lista)
    }

    /// Edellisen pyynnön aika, jos uusi pyyntö ei ole vielä sallittu.
    fn pyydetty(&self, sarja: i64) -> Option<OffsetDateTime> {
        let mut m = self.pyynnot.lock().unwrap();
        m.retain(|_, (t, _)| t.elapsed() < PYYNTO_VALI);
        m.get(&sarja).map(|(_, a)| *a)
    }
}

/// Jellyfinin sarjan tunnisteet (`ProviderIds`) → Sonarrin sarja. TVDB ensin (Sonarrin oma avain).
fn etsi(lista: &[SonarrSarja], ids: &Value) -> Option<i64> {
    let num = |k: &str| ids.get(k).and_then(Value::as_str).and_then(|s| s.trim().parse::<i64>().ok()).filter(|n| *n > 0);
    let imdb = ids.get("Imdb").and_then(Value::as_str).map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty());
    let (tvdb, tmdb) = (num("Tvdb"), num("Tmdb"));
    lista
        .iter()
        .find(|s| tvdb.is_some() && s.tvdb == tvdb)
        .or_else(|| lista.iter().find(|s| tmdb.is_some() && s.tmdb == tmdb))
        .or_else(|| lista.iter().find(|s| imdb.is_some() && s.imdb == imdb))
        .map(|s| s.id)
}

#[derive(Debug, PartialEq)]
struct Puuttuva {
    id: i64,
    kausi: i64,
    jakso: i64,
    nimi: String,
    esitetty: Option<String>,
    ladataan: bool,
}

#[derive(Debug, Default, PartialEq)]
struct Tilanne {
    puuttuvat: Vec<Puuttuva>,
    tulossa: usize,
    seuraava: Option<String>,
}

/// Puuttuvat jaksot Sonarrin jaksolistasta. `kirjastossa` = (kausi, jakso) -parit, jotka kirjastossa jo on;
/// `jonossa` = Sonarrin latausjonossa olevien jaksojen tunnisteet. Erikoisjaksot (kausi 0) eivät ole mukana.
fn laske(jaksot: &Value, kirjastossa: &HashSet<(i64, i64)>, jonossa: &HashSet<i64>, nyt: OffsetDateTime) -> Tilanne {
    let mut t = Tilanne::default();
    for j in jaksot.as_array().map(Vec::as_slice).unwrap_or_default() {
        let (Some(id), Some(kausi), Some(jakso)) =
            (j.get("id").and_then(Value::as_i64), j.get("seasonNumber").and_then(Value::as_i64), j.get("episodeNumber").and_then(Value::as_i64))
        else {
            continue;
        };
        if kausi <= 0 || j.get("monitored").and_then(Value::as_bool) != Some(true) || j.get("hasFile").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        if kirjastossa.contains(&(kausi, jakso)) {
            continue;
        }
        let esitys = j.get("airDateUtc").and_then(Value::as_str);
        let aika = esitys.and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok());
        match aika {
            // Ei esityspäivää = ei tiedetä, onko jakso olemassa: ei puuttuva eikä tulossa.
            None => {}
            Some(a) if a > nyt => {
                t.tulossa += 1;
                let pvm = esitys.map(|s| s.chars().take(10).collect::<String>());
                if t.seuraava.is_none() || pvm < t.seuraava {
                    t.seuraava = pvm;
                }
            }
            Some(_) => t.puuttuvat.push(Puuttuva {
                id,
                kausi,
                jakso,
                nimi: j.get("title").and_then(Value::as_str).unwrap_or_default().chars().take(200).collect(),
                esitetty: esitys.map(|s| s.chars().take(10).collect()),
                ladataan: jonossa.contains(&id),
            }),
        }
    }
    t.puuttuvat.sort_by_key(|p| (p.kausi, p.jakso));
    t.puuttuvat.truncate(LISTA_MAX);
    t
}

fn sonarr_of(state: &AppState) -> Option<&Sonarr> {
    state.sonarr.as_ref()
}

/// Sarjan tilanne: Sonarrin sarja (jos on) ja puuttuvat jaksot. `None` = sarjaa ei ole Sonarrissa.
async fn tilanne(state: &AppState, v: &Viewer, s: &Sonarr, id: &str) -> AppResult<Option<(i64, Tilanne)>> {
    let d = call(state, v, Method::GET, &format!("/Items/{id}"), &[uid(v), ("fields", "ProviderIds".into())], None).await?;
    if d.get("Type").and_then(Value::as_str) != Some("Series") {
        return Err(AppError::NotFound);
    }
    let Some(sarja) = etsi(&s.sarjat().await?, &d["ProviderIds"]) else {
        return Ok(None);
    };
    // Kirjaston jaksot kaikista kopioista (1.5.2), jotta toisessa kansiossa oleva jakso ei näy puuttuvana.
    // Tavallisella sarjalla (yksi kopio) ryhmää ei ole: haetaan sarjan omat jaksot.
    let mut jasenet = crate::sarjat::jasenet(state, v, id).await;
    if jasenet.is_empty() {
        jasenet.push(id.to_string());
    }
    let q = vec![uid(v), ("enableUserData", "false".to_string())];
    let kysely = [("seriesId", sarja.to_string())];
    let (kirjasto, jaksot, jono) = tokio::join!(
        crate::sarjat::jaksot_raaka(state, v, &jasenet, None, &q),
        s.hae(Method::GET, "/api/v3/episode", &kysely),
        s.hae(Method::GET, "/api/v3/queue/details", &kysely),
    );
    let kirjastossa: HashSet<(i64, i64)> = kirjasto?
        .iter()
        .flat_map(|j| {
            // Kaksoisjakso (IndexNumberEnd) kattaa välin.
            let k = j.get("ParentIndexNumber").and_then(Value::as_i64);
            let a = j.get("IndexNumber").and_then(Value::as_i64);
            let b = j.get("IndexNumberEnd").and_then(Value::as_i64).or(a);
            match (k, a, b) {
                (Some(k), Some(a), Some(b)) if b >= a && b - a < 50 => (a..=b).map(|n| (k, n)).collect::<Vec<_>>(),
                _ => Vec::new(),
            }
        })
        .collect();
    // Jono on lisätieto: sen puuttuminen ei estä listaa.
    let jonossa: HashSet<i64> = jono
        .ok()
        .and_then(|j| j.as_array().map(|a| a.iter().filter_map(|x| x.get("episodeId").and_then(Value::as_i64)).collect()))
        .unwrap_or_default();
    Ok(Some((sarja, laske(&jaksot?, &kirjastossa, &jonossa, OffsetDateTime::now_utc()))))
}

fn aika(a: OffsetDateTime) -> Option<String> {
    a.format(&Rfc3339).ok()
}

/// `GET /api/shows/{id}/puuttuvat`
pub async fn lista(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    let Some(s) = sonarr_of(&state) else {
        return Ok(Json(json!({ "tuettu": false, "puuttuvat": [], "tulossa": 0 })));
    };
    let Some((sarja, t)) = tilanne(&state, &v, s, &id).await? else {
        return Ok(Json(json!({ "tuettu": false, "puuttuvat": [], "tulossa": 0 })));
    };
    let pyydetty = s.pyydetty(sarja);
    let haettavia = t.puuttuvat.iter().filter(|p| !p.ladataan).count();
    Ok(Json(json!({
        "tuettu": true,
        "puuttuvat": t.puuttuvat.iter().map(|p| json!({
            "kausi": p.kausi, "jakso": p.jakso, "nimi": p.nimi, "esitetty": p.esitetty,
            "tila": if p.ladataan { "ladataan" } else { "puuttuu" },
        })).collect::<Vec<_>>(),
        "tulossa": t.tulossa,
        "seuraava": t.seuraava,
        // Lapsiprofiili näkee listan, mutta ei voi käynnistää hakuja.
        "voiPyytaa": v.profile.kind != "child" && haettavia > 0 && pyydetty.is_none(),
        "pyydetty": pyydetty.and_then(aika),
    })))
}

/// `POST /api/shows/{id}/puuttuvat`: Sonarrin haku puuttuville jaksoille (ei jo latautuville).
pub async fn pyyda(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    if v.profile.kind == "child" {
        return Err(AppError::Forbidden("lapsiprofiili ei voi pyytää jaksoja"));
    }
    let s = sonarr_of(&state).ok_or(AppError::NotFound)?;
    let (sarja, t) = tilanne(&state, &v, s, &id).await?.ok_or(AppError::NotFound)?;
    if s.pyydetty(sarja).is_some() {
        return Err(AppError::TooMany("jaksot on jo pyydetty, haku on käynnissä"));
    }
    let ids: Vec<String> = t.puuttuvat.iter().filter(|p| !p.ladataan).take(PYYNTO_MAX).map(|p| p.id.to_string()).collect();
    if ids.is_empty() {
        return Ok(Json(json!({ "pyydetty": 0 })));
    }
    let nyt = OffsetDateTime::now_utc();
    // Merkitään ennen kutsua: kaksi yhtäaikaista painallusta ei käynnistä kahta hakua.
    s.pyynnot.lock().unwrap().insert(sarja, (Instant::now(), nyt));
    if let Err(e) = s.hae(Method::POST, "/api/v3/command", &[("episodeIds", ids.join(","))]).await {
        s.pyynnot.lock().unwrap().remove(&sarja);
        return Err(e);
    }
    tracing::info!(profiili = %v.profile.id, sarja = %id, sonarr = sarja, jaksoja = ids.len(), "puuttuvat jaksot pyydetty");
    Ok(Json(json!({ "pyydetty": ids.len(), "aika": aika(nyt) })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    fn jakso(id: i64, k: i64, j: i64, tiedosto: bool, seurannassa: bool, esitys: Option<&str>) -> Value {
        json!({ "id": id, "seasonNumber": k, "episodeNumber": j, "title": format!("Jakso {j}"), "hasFile": tiedosto, "monitored": seurannassa, "airDateUtc": esitys })
    }

    #[test]
    fn puuttuvat_ja_tulossa() {
        let nyt = datetime!(2026-12-05 12:00 UTC);
        let jaksot = json!([
            jakso(1, 1, 1, true, true, Some("2022-09-02T01:00:00Z")),
            jakso(2, 1, 2, false, true, Some("2022-09-02T01:00:00Z")),
            jakso(3, 1, 3, false, true, Some("2022-09-09T04:00:00Z")),
            jakso(4, 1, 4, false, false, Some("2022-09-16T04:00:00Z")),
            jakso(5, 0, 1, false, true, Some("2022-08-01T00:00:00Z")),
            jakso(6, 2, 1, false, true, Some("2026-12-20T04:00:00Z")),
            jakso(7, 2, 2, false, true, Some("2026-12-13T04:00:00Z")),
            jakso(8, 2, 3, false, true, None),
            jakso(9, 1, 5, false, true, Some("2022-09-23T04:00:00Z")),
        ]);
        // Jakso 1x3 on kirjastossa toisessa kansiossa (Sonarr ei tunne tiedostoa); 1x5 on latausjonossa.
        let kirjastossa: HashSet<(i64, i64)> = [(1, 1), (1, 3)].into_iter().collect();
        let jonossa: HashSet<i64> = [9].into_iter().collect();
        let t = laske(&jaksot, &kirjastossa, &jonossa, nyt);
        assert_eq!(t.puuttuvat.iter().map(|p| (p.kausi, p.jakso, p.ladataan)).collect::<Vec<_>>(), vec![(1, 2, false), (1, 5, true)]);
        assert_eq!(t.puuttuvat[0].esitetty.as_deref(), Some("2022-09-02"));
        assert_eq!(t.puuttuvat[0].nimi, "Jakso 2");
        assert_eq!((t.tulossa, t.seuraava.as_deref()), (2, Some("2026-12-13")));
    }

    #[test]
    fn tyhja_ja_kelvoton() {
        let t = laske(&json!(null), &HashSet::new(), &HashSet::new(), OffsetDateTime::now_utc());
        assert_eq!(t, Tilanne::default());
        let t = laske(&json!([{ "id": "x" }, { "seasonNumber": 1 }]), &HashSet::new(), &HashSet::new(), OffsetDateTime::now_utc());
        assert!(t.puuttuvat.is_empty());
    }

    #[test]
    fn sarjan_haku_tunnisteilla() {
        let lista = vec![
            SonarrSarja { id: 1, tvdb: Some(100), tmdb: Some(200), imdb: Some("tt0000001".into()) },
            SonarrSarja { id: 2, tvdb: Some(101), tmdb: None, imdb: None },
            SonarrSarja { id: 3, tvdb: None, tmdb: Some(300), imdb: Some("tt0000003".into()) },
        ];
        assert_eq!(etsi(&lista, &json!({ "Tvdb": "101" })), Some(2));
        assert_eq!(etsi(&lista, &json!({ "Tmdb": "300" })), Some(3));
        assert_eq!(etsi(&lista, &json!({ "Imdb": "TT0000003" })), Some(3));
        // TVDB ratkaisee ensin, vaikka TMDb osoittaisi muualle.
        assert_eq!(etsi(&lista, &json!({ "Tvdb": "100", "Tmdb": "300" })), Some(1));
        assert_eq!(etsi(&lista, &json!({ "Tvdb": "999" })), None);
        assert_eq!(etsi(&lista, &json!({})), None);
        assert_eq!(etsi(&lista, &json!({ "Tvdb": "0", "Tmdb": "" })), None);
    }
}
