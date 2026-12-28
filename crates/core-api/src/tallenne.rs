//! Tallenteiden tunnistus (beta.61, päätös 11.11.2026, valinta A).
//!
//! Televisiosta tallennetulla elokuvalla on vain oppaan nimi ("Elokuva: Top Gun: Maverick (12)") ja kuvaus.
//! Ydin siistii nimen, hakee elokuvan Seerrin kautta TMDb:stä ja näyttää tallenteen samoilla tiedoilla kuin
//! kirjaston elokuvat: juliste, taustakuva, vuosi, kuvaus, lajityypit, arvosana ja tekijät.
//!
//! - Tunnistus hyväksytään itsestään vain, kun siistitty nimi vastaa täsmälleen TMDb:n nimeä tai
//!   alkuperäistä nimeä (kirjainkoko ja välimerkit sivuutetaan). Muuten tila on `ei_loytynyt` ja aikuisen
//!   profiili voi valita oikean elokuvan itse.
//! - Korjaus: aikuisen profiili (sama oikeus kuin tallenteen poistossa) voi vaihtaa elokuvan tai poistaa
//!   tunnistuksen. Käsin tehtyä valintaa ei koskaan korvata automaattisesti.
//! - Jellyfiniin ja tallennetiedostoihin ei kosketa: tiedot ovat ytimen omassa taulussa `tallenne_tunnistus`
//!   ja ne yhdistetään vastaukseen. Kuvat haetaan ytimen kautta (`/img/tmdb/<tiedosto>`), istunto vaaditaan.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;

use crate::{
    auth::session::Viewer,
    error::{AppError, AppResult},
    media::{call, check_id, uid},
    seerr,
    state::AppState,
    versiot::norm,
};

const KUVA_MAX: usize = 4 * 1024 * 1024;
const HAKU_MAX: usize = 100;

#[derive(Clone, Debug)]
pub struct Rivi {
    pub tila: String,
    /// 1.12.0: `movie` tai `tv`.
    pub laji: String,
    pub alkuperainen: String,
    pub tmdb_id: Option<i32>,
    pub tiedot: Option<Value>,
}

// ------------------------------------------------------------ nimen siistiminen ja valinta

/// "Elokuva: Beck: Kartelli (11) (16)" → "Beck: Kartelli". Etuliite ja lopun sulkumerkinnät (ikäraja,
/// jakson numero, uusinta) pois. Tyhjäksi jäävä nimi palautetaan sellaisenaan.
pub fn puhdista(nimi: &str) -> String {
    let mut s = nimi.trim();
    for etuliite in ["Elokuva:", "elokuva:", "ELOKUVA:", "Leffa:", "Kotikatsomo:", "Film:"] {
        if let Some(r) = s.strip_prefix(etuliite) {
            s = r.trim_start();
            break;
        }
    }
    let mut out = s.trim_end();
    while out.ends_with(')') {
        let Some(alku) = out.rfind('(') else { break };
        let sisus = &out[alku + 1..out.len() - 1];
        // Vain lyhyet merkinnät: (12), (S), (K16), (U), (7), (11). Pitkä sulkulauseke voi kuulua nimeen.
        if sisus.chars().count() > 4 || alku == 0 {
            break;
        }
        out = out[..alku].trim_end();
    }
    if out.is_empty() { nimi.trim().to_string() } else { out.to_string() }
}

/// Vertailumuoto: pienet kirjaimet, vain kirjaimet ja numerot.
pub fn avain(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Paras osuma hakutuloksista (Seerrin järjestys = TMDb:n osuvuus): ensimmäinen elokuva, jonka nimi tai
/// alkuperäinen nimi vastaa täsmälleen. `None` = ei varmaa osumaa.
#[cfg(test)]
pub fn valitse(nimi: &str, tulokset: &[Value]) -> Option<u32> {
    valitse_laji(nimi, tulokset, "movie")
}

/// 1.12.0: sama sarjoille (`laji` = `tv`; Seerrin hakutuloksen tyyppi `series`).
pub fn valitse_laji(nimi: &str, tulokset: &[Value], laji: &str) -> Option<u32> {
    let k = avain(nimi);
    if k.chars().count() < 2 {
        return None;
    }
    let tyyppi = if laji == "tv" { "series" } else { "movie" };
    tulokset
        .iter()
        .filter(|r| r["type"] == tyyppi)
        .find(|r| {
            [r["title"].as_str(), r["originalTitle"].as_str()].into_iter().flatten().any(|t| avain(t) == k)
        })
        .and_then(|r| r["tmdbId"].as_u64())
        .and_then(|n| u32::try_from(n).ok())
}

fn tiedosto(v: &Value, kentta: &str) -> Option<String> {
    v.get(kentta).and_then(Value::as_str).and_then(seerr::poster_file).map(str::to_string)
}

/// Seerrin `movie`-vastaus → talletettavat tiedot.
pub fn tiedot_seerrista(v: &Value) -> Value {
    let teksti = |k: &str, max: usize| -> Option<String> {
        v.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(|s| s.chars().take(max).collect())
    };
    // 1.12.0: sarjan kentät ovat name / originalName / firstAirDate.
    let title = teksti("title", 200).or_else(|| teksti("name", 200));
    let original = teksti("originalTitle", 200).or_else(|| teksti("originalName", 200)).filter(|o| Some(o) != title.as_ref());
    let genres: Vec<String> = v
        .get("genres")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|g| g.get("name").and_then(Value::as_str)).take(8).map(|s| s.chars().take(40).collect()).collect())
        .unwrap_or_default();
    let mut people: Vec<Value> = Vec::new();
    let hlo = |p: &Value, role: Option<&str>, tyyppi: &str| -> Option<Value> {
        let name: String = p.get("name").and_then(Value::as_str)?.trim().chars().take(80).collect();
        if name.is_empty() {
            return None;
        }
        Some(json!({ "name": name, "role": role.map(|r| r.chars().take(80).collect::<String>()), "type": tyyppi, "kuva": tiedosto(p, "profilePath") }))
    };
    if let Some(crew) = v.pointer("/credits/crew").and_then(Value::as_array) {
        for (job, tyyppi) in [("Director", "Director"), ("Screenplay", "Writer"), ("Writer", "Writer")] {
            for p in crew.iter().filter(|p| p["job"] == job).take(3) {
                if let Some(h) = hlo(p, None, tyyppi) {
                    if !people.iter().any(|x| x["name"] == h["name"] && x["type"] == h["type"]) {
                        people.push(h);
                    }
                }
            }
        }
    }
    if let Some(cast) = v.pointer("/credits/cast").and_then(Value::as_array) {
        people.extend(cast.iter().take(12).filter_map(|p| hlo(p, p.get("character").and_then(Value::as_str).filter(|s| !s.is_empty()), "Actor")));
    }
    json!({
        "title": title,
        "originalTitle": original,
        "year": v.get("releaseDate").or_else(|| v.get("firstAirDate")).and_then(Value::as_str).and_then(|d| d.get(..4)).and_then(|y| y.parse::<u32>().ok()),
        "overview": teksti("overview", 2000),
        "tagline": teksti("tagline", 200),
        "genres": genres,
        "rating": v.get("voteAverage").and_then(Value::as_f64).filter(|r| *r > 0.0).map(|r| (r * 10.0).round() / 10.0),
        "poster": tiedosto(v, "posterPath"),
        "backdrop": tiedosto(v, "backdropPath"),
        "people": people,
    })
}

fn kuva(file: &str) -> Value {
    json!(format!("/img/tmdb/{file}?tag=t"))
}

/// Yhdistää tunnistuksen kohteen JSONiin (`map_item`/`map_detail`-muoto). Tunnistamattomalle vain siistitty nimi.
pub fn sovita(item: &mut Value, rivi: Option<&Rivi>, yksityiskohdat: bool) {
    if let Some(n) = item["name"].as_str() {
        item["name"] = json!(puhdista(n));
    }
    let Some(r) = rivi.filter(|r| matches!(r.tila.as_str(), "auto" | "kasin")) else { return };
    let Some(t) = r.tiedot.as_ref() else { return };
    // 1.12.0: sarjaksi tunnistettu tallenne: nimeksi sarjan nimi, jakson nimi talteen.
    item["tunnistusLaji"] = json!(r.laji);
    if r.laji == "tv" && item["episodeTitle"].is_null() {
        if let Some(n) = item["name"].as_str().filter(|n| avain(n) != t["title"].as_str().map(avain).unwrap_or_default()) {
            item["episodeTitle"] = json!(n);
        }
    }
    for (kohde, lahde) in [("name", "title"), ("year", "year"), ("communityRating", "rating"), ("tagline", "tagline")] {
        if !t[lahde].is_null() {
            item[kohde] = t[lahde].clone();
        }
    }
    // Suomenkielinen kuvaus TMDb:stä; jos sitä ei ole, oppaan kuvaus jää.
    if !t["overview"].is_null() {
        item["overview"] = t["overview"].clone();
    }
    if t["genres"].as_array().is_some_and(|a| !a.is_empty()) {
        item["genres"] = t["genres"].clone();
    }
    if let Some(p) = t["poster"].as_str() {
        item["images"]["poster"] = kuva(p);
        item["images"]["posterBlurhash"] = Value::Null;
    }
    if let Some(b) = t["backdrop"].as_str() {
        item["images"]["backdrop"] = kuva(b);
        item["images"]["backdropBlurhash"] = Value::Null;
    }
    if yksityiskohdat {
        item["originalTitle"] = t["originalTitle"].clone();
        if let Some(a) = t["people"].as_array().filter(|a| !a.is_empty()) {
            item["people"] = json!(a
                .iter()
                .map(|p| json!({ "name": p["name"], "role": p["role"], "type": p["type"], "image": p["kuva"].as_str().map(kuva) }))
                .collect::<Vec<_>>());
        }
    }
}

// ------------------------------------------------------------ tietokanta

fn rivi_of(r: &sqlx::postgres::PgRow) -> Rivi {
    Rivi { tila: r.get("tila"), laji: r.get("laji"), alkuperainen: r.get("alkuperainen"), tmdb_id: r.get("tmdb_id"), tiedot: r.get("tiedot") }
}

pub async fn rivit(state: &AppState, ids: &[String]) -> HashMap<String, Rivi> {
    if ids.is_empty() {
        return HashMap::new();
    }
    match sqlx::query("select item_id, tila, laji, alkuperainen, tmdb_id, tiedot from tallenne_tunnistus where item_id = any($1)")
        .bind(ids)
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => rows.iter().map(|r| (r.get::<String, _>("item_id"), rivi_of(r))).collect(),
        Err(e) => {
            tracing::warn!(virhe = %e, "tallenteiden tunnistusten luku epäonnistui");
            HashMap::new()
        }
    }
}

pub async fn rivi(state: &AppState, id: &str) -> Option<Rivi> {
    rivit(state, &[norm(id)]).await.remove(&norm(id))
}

/// Automaattinen tulos: ei koskaan korvaa käsin tehtyä valintaa (`kasin`, `ei`).
async fn tallenna_auto(state: &AppState, id: &str, nimi: &str, laji: &str, tmdb: Option<u32>, tiedot: Option<&Value>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into tallenne_tunnistus (item_id, alkuperainen, tila, tmdb_id, tiedot, laji) values ($1, $2, $3, $4, $5, $6)
         on conflict (item_id) do update set tila = excluded.tila, tmdb_id = excluded.tmdb_id, tiedot = excluded.tiedot,
           alkuperainen = excluded.alkuperainen, laji = excluded.laji, updated_at = now()
         where tallenne_tunnistus.tila in ('auto', 'ei_loytynyt')",
    )
    .bind(norm(id))
    .bind(nimi)
    .bind(if tmdb.is_some() { "auto" } else { "ei_loytynyt" })
    .bind(tmdb.map(|t| t as i32))
    .bind(tiedot)
    .bind(laji)
    .execute(&state.db)
    .await
    .map(|_| ())
}

/// Tunnistettava tallenne: Jellyfinin kohde, oppaan nimi, lajin vihje Jellyfiniltä ja kanava.
#[derive(Clone, Debug)]
pub struct Tunnistettava {
    pub id: String,
    pub nimi: String,
    pub vihje: Option<&'static str>,
    pub kanava: Option<String>,
}

/// Jellyfinin tallenteesta lajin vihje: jakso tai sarjaohjelma = sarja, elokuvaohjelma = elokuva.
pub fn vihje(i: &Value) -> Option<&'static str> {
    if i["Type"] == "Episode" || i["IsSeries"] == true || i["SeriesName"].as_str().is_some_and(|s| !s.is_empty()) {
        Some("tv")
    } else if i["IsMovie"] == true || i["Type"] == "Movie" {
        Some("movie")
    } else {
        None
    }
}

pub fn tunnistettava(i: &Value) -> Option<Tunnistettava> {
    Some(Tunnistettava {
        id: i["Id"].as_str()?.to_string(),
        nimi: i["Name"].as_str()?.to_string(),
        vihje: vihje(i),
        kanava: i["ChannelId"].as_str().map(str::to_string),
    })
}

// ------------------------------------------------------------ tunnistus

/// Tunnistaa tallenteet, joilla ei vielä ole riviä. Yksi ajo kerrallaan; Seerrin virhe jättää rivin luomatta,
/// jolloin tallennetta yritetään seuraavalla kerralla uudelleen.
pub async fn tunnista_puuttuvat(state: AppState, tallenteet: Vec<Tunnistettava>) {
    let Some(s) = state.seerr.get() else { return };
    let Ok(_vuoro) = state.tallenne_ajo.try_lock() else { return };
    let ids: Vec<String> = tallenteet.iter().map(|t| norm(&t.id)).collect();
    let on = rivit(&state, &ids).await;
    for t in tallenteet.iter().filter(|t| !on.contains_key(&norm(&t.id))) {
        let (id, nimi) = (&t.id, &t.nimi);
        // 1.12.0: laji Jellyfinin tiedoista; omien kanavien tallenteilla sarjasäännöstä (opas ei kerro).
        let laji = match t.vihje {
            Some(l) => l,
            None if crate::omat_sarjat::on_sarja(&state, t.kanava.as_deref(), nimi).await => "tv",
            None => "movie",
        };
        let haku = puhdista(nimi);
        let tulokset = match s.search(&haku.chars().take(HAKU_MAX).collect::<String>()).await {
            Ok(t) => t,
            Err(e) => {
                tracing::debug!(virhe = %e, "tallenteen tunnistus: haku epäonnistui");
                continue;
            }
        };
        let (tmdb, tiedot) = match valitse_laji(&haku, &tulokset, laji) {
            Some(t) => match if laji == "tv" { s.tv_raw(t).await } else { s.movie_raw(t).await } {
                Ok(v) => (Some(t), Some(tiedot_seerrista(&v))),
                Err(e) => {
                    tracing::debug!(virhe = %e, "tallenteen tunnistus: tietojen haku epäonnistui");
                    continue;
                }
            },
            None => (None, None),
        };
        match tallenna_auto(&state, id, nimi, laji, tmdb, tiedot.as_ref()).await {
            Ok(()) => tracing::info!(tallenne = %id, tmdb = ?tmdb, laji, "tallenne tunnistettu"),
            Err(e) => tracing::warn!(virhe = %e, "tallenteen tunnistuksen tallennus epäonnistui"),
        }
    }
}

/// Taustalla: puolen tunnin välein uudet tallenteet (ylläpitäjän tunnisteella) ja poistettujen rivien siivous.
pub async fn run(state: AppState) {
    if state.seerr.is_none() || !state.cfg.livetv.enabled() {
        return;
    }
    tokio::time::sleep(Duration::from_secs(90)).await;
    loop {
        let q = [("limit", "500".to_string())];
        if let Ok(r) = state.jf.admin(Method::GET, "/LiveTv/Recordings", &q, None).await {
            let lista: Vec<Tunnistettava> = r
                .get("Items")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter(|i| i["Status"] != "InProgress").filter_map(tunnistettava).collect())
                .unwrap_or_default();
            let elossa: HashSet<String> = r
                .get("Items")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|i| i["Id"].as_str().map(norm)).collect())
                .unwrap_or_default();
            // Siivous vain, kun lista on uskottava (vähintään yksi tallenne): tyhjä vastaus voi olla häiriö.
            if !elossa.is_empty() {
                let ids: Vec<String> = elossa.into_iter().collect();
                if let Err(e) = sqlx::query("delete from tallenne_tunnistus where item_id <> all($1)").bind(&ids).execute(&state.db).await {
                    tracing::warn!(virhe = %e, "tallenteiden tunnistusten siivous epäonnistui");
                }
            }
            tunnista_puuttuvat(state.clone(), lista).await;
        }
        tokio::time::sleep(Duration::from_secs(1800)).await;
    }
}

// ------------------------------------------------------------ ensimmäinen tallenne

/// 0.44.0: ensimmäiset tallenteet näkyviin heti. Jellyfin lisää uuden tallenteen kirjastoon päivittämällä kansion, jonka
/// se jo tuntee, mutta tyhjää tallennuskansiota se ei ole ottanut kirjastoon. Uudessa asennuksessa tallenteet näkyivät
/// siksi vasta yön skannauksen (klo 04.30) jälkeen. Kun tallennus on käynnissä eikä yhtään tallennetta tunneta, kirjastot
/// skannataan (vain koko kirjaston skannaus ottaa uuden pääkansion mukaan). Tehtävä päättyy, kun ensimmäinen tallenne
/// on näkyvissä, tai kolmen yrityksen jälkeen.
pub async fn ensimmainen(state: AppState) {
    if !state.cfg.livetv.enabled() || state.cfg.livetv.recording_path.is_none() {
        return;
    }
    let mut yrityksia = 0;
    while yrityksia < 3 {
        tokio::time::sleep(Duration::from_secs(if state.cfg.dev_mode { 2 } else { 45 })).await;
        match skannaa_ensimmainen(&state).await {
            Ok(Ensimmainen::Nakyy) => return,
            Ok(Ensimmainen::Skannataan) => yrityksia += 1,
            Ok(Ensimmainen::Odotetaan) => {}
            Err(e) => tracing::debug!(virhe = %e, "ensimmäisen tallenteen tarkistus epäonnistui"),
        }
    }
}

enum Ensimmainen {
    Nakyy,
    Odotetaan,
    Skannataan,
}

async fn skannaa_ensimmainen(state: &AppState) -> crate::jellyfin::JfResult<Ensimmainen> {
    let tallenteet = state.jf.admin(Method::GET, "/LiveTv/Recordings", &[("limit", "1".into())], None).await?;
    if tallenteet["Items"].as_array().is_some_and(|a| !a.is_empty()) {
        return Ok(Ensimmainen::Nakyy);
    }
    let ajastukset = state.jf.admin(Method::GET, "/LiveTv/Timers", &[], None).await?;
    let kaynnissa = ajastukset["Items"].as_array().is_some_and(|a| a.iter().any(|t| t["Status"] == "InProgress"));
    if !kaynnissa || state.jf.scan_task().await?["State"] != "Idle" {
        return Ok(Ensimmainen::Odotetaan);
    }
    state.jf.run_task("RefreshLibrary").await?;
    tracing::info!("ensimmäinen tallennus käynnissä: kirjastot skannataan, jotta se näkyy tallenteissa");
    Ok(Ensimmainen::Skannataan)
}

// ------------------------------------------------------------ korjaus (aikuisen profiili)

fn vaadi_hallinta(v: &Viewer, state: &AppState) -> AppResult<()> {
    if !state.cfg.livetv.enabled() {
        return Err(AppError::NotFound);
    }
    if !v.profile.live_tv_manage() {
        return Err(AppError::Forbidden("tallenteita hallitsevat aikuisten profiilit"));
    }
    Ok(())
}

/// Tallenteen nimi, jos `id` on tälle profiilille näkyvä tallenne (muuten 404).
async fn tallenteen_nimi(state: &AppState, v: &Viewer, id: &str) -> AppResult<String> {
    let q = vec![uid(v), ("limit", "500".into())];
    let r = call(state, v, Method::GET, "/LiveTv/Recordings", &q, None).await?;
    let rajaus = crate::omat_tallennus::rajaus(state, v).await;
    r.get("Items")
        .and_then(Value::as_array)
        .and_then(|a| a.iter().find(|i| i["Id"].as_str().map(norm).as_deref() == Some(norm(id).as_str())))
        // 1.11.0: oman kanavan tallenne vain kanavan katsojille.
        .filter(|i| rajaus.sallii(i["ChannelId"].as_str()))
        .and_then(|i| i["Name"].as_str())
        .map(str::to_string)
        .ok_or(AppError::NotFound)
}

#[derive(Deserialize)]
pub struct HakuQuery {
    q: Option<String>,
}

/// `GET /api/livetv/recordings/{id}/tunnistus/haku?q=`: elokuvaehdotukset; ilman hakusanaa tallenteen siistitty nimi.
pub async fn haku(State(state): State<AppState>, v: Viewer, Path(id): Path<String>, Query(q): Query<HakuQuery>) -> AppResult<Json<Value>> {
    vaadi_hallinta(&v, &state)?;
    check_id(&id)?;
    let nimi = tallenteen_nimi(&state, &v, &id).await?;
    let s = state.seerr.get().ok_or(AppError::NotFound)?;
    let sana: String = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| puhdista(&nimi));
    let sana: String = sana.chars().take(HAKU_MAX).collect();
    if sana.chars().count() < 2 {
        return Err(AppError::BadRequest("hakusana on liian lyhyt".into()));
    }
    // 1.12.0: elokuvat ja sarjat (`type` = movie / series).
    let tulokset: Vec<Value> = s.search(&sana).await?.into_iter().filter(|r| r["type"] == "movie" || r["type"] == "series").take(16).collect();
    Ok(Json(json!({ "q": sana, "tulokset": tulokset })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct AsetaReq {
    tmdb_id: u32,
    /// 1.12.0: `series` (sarja) tai `movie` (oletus).
    #[serde(default)]
    laji: Option<String>,
}

async fn tallenna_kasin(state: &AppState, v: &Viewer, id: &str, nimi: &str, tila: &str, laji: &str, tmdb: Option<u32>, tiedot: Option<&Value>) -> AppResult<()> {
    sqlx::query(
        "insert into tallenne_tunnistus (item_id, alkuperainen, tila, tmdb_id, tiedot, by_profile, laji) values ($1, $2, $3, $4, $5, $6, $7)
         on conflict (item_id) do update set tila = excluded.tila, tmdb_id = excluded.tmdb_id, tiedot = excluded.tiedot,
           alkuperainen = excluded.alkuperainen, by_profile = excluded.by_profile, laji = excluded.laji, updated_at = now()",
    )
    .bind(norm(id))
    .bind(nimi)
    .bind(tila)
    .bind(tmdb.map(|t| t as i32))
    .bind(tiedot)
    .bind(v.profile.id)
    .bind(laji)
    .execute(&state.db)
    .await
    .map_err(|e| AppError::Internal(e.into()))?;
    crate::db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "tallenne_tunnistus", json!({ "item": norm(id), "tila": tila, "tmdb": tmdb })).await;
    Ok(())
}

/// `PUT /api/livetv/recordings/{id}/tunnistus` `{ "tmdbId": n }`: oikea elokuva käsin.
pub async fn aseta(State(state): State<AppState>, v: Viewer, Path(id): Path<String>, Json(req): Json<AsetaReq>) -> AppResult<Json<Value>> {
    vaadi_hallinta(&v, &state)?;
    check_id(&id)?;
    if req.tmdb_id == 0 || req.tmdb_id > i32::MAX as u32 {
        return Err(AppError::BadRequest("virheellinen elokuvan tunniste".into()));
    }
    let nimi = tallenteen_nimi(&state, &v, &id).await?;
    let s = state.seerr.get().ok_or(AppError::NotFound)?;
    let laji = match req.laji.as_deref() {
        Some("series" | "tv") => "tv",
        None | Some("movie") => "movie",
        Some(_) => return Err(AppError::BadRequest("laji movie tai series".into())),
    };
    let raw = if laji == "tv" { s.tv_raw(req.tmdb_id).await? } else { s.movie_raw(req.tmdb_id).await? };
    let tiedot = tiedot_seerrista(&raw);
    if tiedot["title"].is_null() {
        return Err(AppError::NotFound);
    }
    tallenna_kasin(&state, &v, &id, &nimi, "kasin", laji, Some(req.tmdb_id), Some(&tiedot)).await?;
    Ok(Json(json!({ "ok": true, "tila": "kasin", "laji": laji, "tmdbId": req.tmdb_id, "title": tiedot["title"] })))
}

/// `DELETE /api/livetv/recordings/{id}/tunnistus`: ei mikään elokuva; tallenne näkyy oppaan tiedoilla.
pub async fn poista(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    vaadi_hallinta(&v, &state)?;
    check_id(&id)?;
    let nimi = tallenteen_nimi(&state, &v, &id).await?;
    tallenna_kasin(&state, &v, &id, &nimi, "ei", "movie", None, None).await?;
    Ok(Json(json!({ "ok": true, "tila": "ei" })))
}

/// Kohdesivun lisätieto: tunnistuksen tila ja saako tämä profiili korjata sen.
pub fn tila_json(r: &Rivi, v: &Viewer) -> Value {
    json!({ "tila": r.tila, "laji": r.laji, "tmdbId": r.tmdb_id, "alkuperainen": r.alkuperainen, "voiKorjata": v.profile.live_tv_manage() })
}

// ------------------------------------------------------------ kuvat

/// TMDb-kuva ytimen kautta (`/img/tmdb/<tiedosto>?w=`). Istunto on tarkistettu kutsujassa.
pub async fn tmdb_kuva(state: &AppState, file: &str, w: Option<u32>) -> Response {
    let Some(s) = state.seerr.get() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !seerr::valid_image_file(file) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let koko = match w.unwrap_or(342) {
        0..=200 => "w185",
        201..=400 => "w342",
        401..=900 => "w780",
        _ => "w1280",
    };
    let r = match state.ext_http.get(s.image_url(koko, file)).send().await {
        Ok(r) if r.status().is_success() => r,
        Ok(r) if r.status() == StatusCode::NOT_FOUND => return StatusCode::NOT_FOUND.into_response(),
        _ => return StatusCode::BAD_GATEWAY.into_response(),
    };
    let ctype = r.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let ctype = match ctype.split(';').next().unwrap_or("").trim() {
        t @ ("image/jpeg" | "image/png" | "image/webp") => t.to_string(),
        _ => return StatusCode::BAD_GATEWAY.into_response(),
    };
    if r.content_length().is_some_and(|n| n as usize > KUVA_MAX) {
        return StatusCode::BAD_GATEWAY.into_response();
    }
    let bytes = match r.bytes().await {
        Ok(b) if b.len() <= KUVA_MAX => b,
        _ => return StatusCode::BAD_GATEWAY.into_response(),
    };
    let mut res = Response::new(Body::from(bytes));
    let h = res.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&ctype) {
        h.insert(header::CONTENT_TYPE, v);
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=604800"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nimen_siistiminen() {
        assert_eq!(puhdista("Elokuva: Top Gun: Maverick (12)"), "Top Gun: Maverick");
        assert_eq!(puhdista("Elokuva: Beck: Kartelli (11) (16)"), "Beck: Kartelli");
        assert_eq!(puhdista("Elokuva: Judas and the Black Messiah"), "Judas and the Black Messiah");
        assert_eq!(puhdista("Uutisvuoto"), "Uutisvuoto");
        assert_eq!(puhdista("Tuntematon sotilas (S)"), "Tuntematon sotilas");
        // Pitkä sulkulauseke kuuluu nimeen; pelkkä sulkumerkintä ei tyhjennä nimeä.
        assert_eq!(puhdista("Elämä (ja kuolema)"), "Elämä (ja kuolema)");
        assert_eq!(puhdista("(12)"), "(12)");
        assert_eq!(puhdista("Elokuva:"), "Elokuva:");
    }

    #[test]
    fn valinta_vain_tasmalleen() {
        let t = vec![
            json!({ "type": "tv", "tmdbId": 9, "title": "Top Gun: Maverick" }),
            json!({ "type": "movie", "tmdbId": 1, "title": "Top Gun" }),
            json!({ "type": "movie", "tmdbId": 2, "title": "Top Gun – Maverick", "originalTitle": "Top Gun: Maverick" }),
            json!({ "type": "movie", "tmdbId": 3, "title": "Top Gun: Maverick" }),
        ];
        assert_eq!(valitse("Top Gun: Maverick", &t), Some(2));
        assert_eq!(valitse("top gun maverick", &t), Some(2));
        assert_eq!(valitse("Top Gun 3", &t), None);
        assert_eq!(valitse("Beck: Kartelli", &t), None);
        assert_eq!(valitse("!", &t), None);
    }

    #[test]
    fn tiedot_ja_sovitus() {
        let v = json!({
            "title": "Top Gun: Maverick", "originalTitle": "Top Gun: Maverick", "releaseDate": "2022-05-24",
            "overview": "Kuvaus.", "voteAverage": 8.234, "posterPath": "/abc123.jpg", "backdropPath": "/tausta9.jpg",
            "genres": [{ "id": 1, "name": "Toiminta" }],
            "credits": { "cast": [{ "name": "Tom Cruise", "character": "Maverick", "profilePath": "/tc1.jpg" }],
                         "crew": [{ "name": "Joseph Kosinski", "job": "Director" }, { "name": "Muu", "job": "Editor" }] }
        });
        let t = tiedot_seerrista(&v);
        assert_eq!(t["year"], 2022);
        assert_eq!(t["rating"], 8.2);
        assert!(t["originalTitle"].is_null());
        assert_eq!(t["people"].as_array().unwrap().len(), 2);
        let r = Rivi { tila: "auto".into(), laji: "movie".into(), alkuperainen: "Elokuva: Top Gun: Maverick (12)".into(), tmdb_id: Some(1), tiedot: Some(t) };
        let mut item = json!({ "name": "Elokuva: Top Gun: Maverick (12)", "overview": "Oppaan kuvaus.", "images": { "poster": null } });
        sovita(&mut item, Some(&r), true);
        assert_eq!(item["name"], "Top Gun: Maverick");
        assert_eq!(item["overview"], "Kuvaus.");
        assert_eq!(item["images"]["poster"], "/img/tmdb/abc123.jpg?tag=t");
        assert_eq!(item["images"]["backdrop"], "/img/tmdb/tausta9.jpg?tag=t");
        assert_eq!(item["people"][1]["image"], "/img/tmdb/tc1.jpg?tag=t");
        // Poistettu tunnistus: vain siistitty nimi, oppaan kuvaus jää.
        let ei = Rivi { tila: "ei".into(), ..r.clone() };
        let mut item = json!({ "name": "Elokuva: Top Gun: Maverick (12)", "overview": "Oppaan kuvaus.", "images": { "poster": null } });
        sovita(&mut item, Some(&ei), true);
        assert_eq!(item["name"], "Top Gun: Maverick");
        assert_eq!(item["overview"], "Oppaan kuvaus.");
        assert!(item["images"]["poster"].is_null());
    }
}
