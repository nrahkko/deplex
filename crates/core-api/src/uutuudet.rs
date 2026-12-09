//! Uutuusilmoitukset ja Uutta sinulle -rivi (1.3, päätös 3.12.2026; suunnitelma
//! projektin muistiinpano kohta 4.3, P2 = A).
//!
//! **Havainnointi** (`run`): ydin käy kymmenen minuutin välein läpi kirjastojen uusimmat elokuvat, sarjat, jaksot ja
//! albumit sekä RomM:n uusimmat pelit ja kirjaa uudet tauluun `uutuus` omalla kellollaan. Jellyfinin DateCreated on
//! usein tiedoston luontiaika, ja kirjasto skannataan yöllä, joten sen varaan ei voi laskea. Sama elokuva, sarja,
//! jakso tai albumi toisella tunnisteella (toinen versio, laadun päivitys) ei ole uutuus (`avain`). Ensimmäinen
//! kierros alustaa: nykyiset kohteet kirjataan Jellyfinin päiväyksellä, eikä niistä ilmoiteta puhelimeen.
//!
//! **Puhelin** (`kysy`, `GET /api/laite/uutuudet`): puhelinsovellus kysyy muutaman tunnin välein, onko sen
//! profiileille uutta, ja näyttää ilmoituksen itse (ei Googlen push-palvelua). Kustakin kohteesta kerrotaan kerran
//! (`uutuus_ilmoitettu`). Hiljaisena aikana ei kerrota mitään; uutuudet odottavat seuraavaan kyselyyn. Kysely ei pidä
//! laitteen istuntoa auki eikä näy Live-tilanteessa (`HiljainenLaite`).
//!
//! **Etusivu** (`rivi`): katsomattomat uutuudet edellisen käynnin jälkeen, vähintään kahden ja enintään 14 päivän
//! ajalta. Uudet jaksot sarjan korttina ("3 uutta jaksoa"). Musiikki ja pelit vain puhelimeen: niillä on omat rivinsä.
//!
//! **Profiilin valinnat** (`uutuus_asetus`): elokuvat, uudet sarjat, uudet jaksot (seuratuista, kaikista tai ei),
//! musiikki, pelit ja hiljainen aika (oletus 22–8). Valinnat koskevat sekä puhelinta että etusivun riviä. Ikärajat,
//! profiilin kirjastot ja lapsiprofiilin peliasetus pätevät kuten selatessa.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    time::Duration,
};

use axum::{
    Json,
    extract::{Path, State},
};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Row, postgres::PgRow};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

use crate::{
    auth::session::{HiljainenLaite, Viewer},
    db::Profile,
    error::{AppError, AppResult},
    media::{IMAGE_TYPES, Kirjasto, LIST_FIELDS, img, map_item, str_of},
    pelit::{self, Peli},
    state::AppState,
    versiot::norm,
};

/// Havainnointikierros ja ensimmäinen kierros käynnistyksestä.
const KIERROS: Duration = Duration::from_secs(600);
const ALKU: Duration = Duration::from_secs(45);
/// Uutuus kerrotaan aikaisintaan näin kauan havainnosta (Jellyfin hakee kuvat ja tiedot).
const ASETTUMINEN_S: u64 = 600;
/// Ilman tunnistetietoja (TMDb tms.) kohde odottaa näin kauan ennen kuin siitä kerrotaan.
const METATIEDOT_S: u64 = 3 * 3600;
/// Puhelimen tarkistusväli (sovellus ajastaa sen mukaan).
const TARKISTUS_S: u64 = 3 * 3600;
/// Puhelimeen enintään näin vanhat uutuudet (puhelin oli pitkään pois päältä).
const IKKUNA_PV: i32 = 7;
/// Etusivun rivi: edellisen käynnin jälkeen, kuitenkin vähintään 2 ja enintään 14 päivää.
const RIVI_VAHINTAAN_PV: i32 = 2;
const RIVI_ENINTAAN_PV: i32 = 14;
const RIVILLA: usize = 24;
/// Puhelimeen enintään näin monta ilmoitusta kerralla; enemmästä tulee yksi kooste.
const ILMOITUKSIA: usize = 4;
/// Albumeista ja peleistä tätä useampi yhdeksi ilmoitukseksi.
const ERIKSEEN: usize = 3;

/// Havainnoitavat kirjastotyypit: Jellyfinin tyyppi ja montako uusinta katsotaan kierroksella.
const ELOKUVAT: &[(&str, u32)] = &[("Movie", 100)];
const SARJAT: &[(&str, u32)] = &[("Series", 60), ("Episode", 400)];
const MUSIIKKI: &[(&str, u32)] = &[("MusicAlbum", 100)];

fn sekunnit_env(nimi: &str, oletus: u64) -> u64 {
    std::env::var(nimi).ok().and_then(|s| s.parse::<u64>().ok()).unwrap_or(oletus)
}

fn asettuminen() -> f64 {
    sekunnit_env("DEPLEX_UUTUUS_ASETTUMINEN_S", ASETTUMINEN_S) as f64
}

fn metatiedot() -> f64 {
    sekunnit_env("DEPLEX_UUTUUS_METATIEDOT_S", METATIEDOT_S) as f64
}

fn tarkistus() -> u64 {
    sekunnit_env("DEPLEX_UUTUUS_TARKISTUS_S", TARKISTUS_S).max(900)
}

// ------------------------------------------------------------ profiilin valinnat

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub enum Jaksot {
    Seuratut,
    Kaikki,
    Ei,
}

impl Jaksot {
    fn nimi(self) -> &'static str {
        match self {
            Jaksot::Seuratut => "seuratut",
            Jaksot::Kaikki => "kaikki",
            Jaksot::Ei => "ei",
        }
    }

    fn lue(s: &str) -> Self {
        match s {
            "kaikki" => Jaksot::Kaikki,
            "ei" => Jaksot::Ei,
            _ => Jaksot::Seuratut,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct Asetukset {
    pub elokuvat: bool,
    pub sarjat: bool,
    pub jaksot: Jaksot,
    pub musiikki: bool,
    pub pelit: bool,
    pub hiljaa_alku: i16,
    pub hiljaa_loppu: i16,
}

impl Default for Asetukset {
    fn default() -> Self {
        Asetukset { elokuvat: true, sarjat: true, jaksot: Jaksot::Seuratut, musiikki: true, pelit: true, hiljaa_alku: 22, hiljaa_loppu: 8 }
    }
}

pub async fn lue_asetukset(db: &PgPool, profile_id: Uuid) -> AppResult<Asetukset> {
    let r = sqlx::query("select elokuvat, sarjat, jaksot, musiikki, pelit, hiljaa_alku, hiljaa_loppu from uutuus_asetus where profile_id = $1")
        .bind(profile_id)
        .fetch_optional(db)
        .await?;
    Ok(r.map(|r| Asetukset {
        elokuvat: r.get("elokuvat"),
        sarjat: r.get("sarjat"),
        jaksot: Jaksot::lue(r.get::<String, _>("jaksot").as_str()),
        musiikki: r.get("musiikki"),
        pelit: r.get("pelit"),
        hiljaa_alku: r.get("hiljaa_alku"),
        hiljaa_loppu: r.get("hiljaa_loppu"),
    })
    .unwrap_or_default())
}

/// Onko tunti (0–23) hiljaista aikaa. Alku = loppu: ei hiljaista aikaa. Alku > loppu: yli keskiyön (22–8).
pub fn hiljainen(tunti: i16, alku: i16, loppu: i16) -> bool {
    if alku == loppu {
        false
    } else if alku < loppu {
        (alku..loppu).contains(&tunti)
    } else {
        tunti >= alku || tunti < loppu
    }
}

/// Tunti paikallista aikaa (kontin `TZ`, Mediassa Europe/Helsinki).
async fn tunti_nyt(db: &PgPool) -> AppResult<i16> {
    Ok(sqlx::query_scalar("select extract(hour from now() at time zone $1)::smallint").bind(crate::live::aikavyohyke()).fetch_one(db).await?)
}

// ------------------------------------------------------------ havainnointi

/// Kirjastossa nähty kohde.
#[derive(Debug, Clone)]
struct Havainto {
    item_id: String,
    laji: &'static str,
    avain: Option<String>,
    kirjasto: Option<String>,
    sarja_id: Option<String>,
    nimi: String,
    alusta: Option<String>,
    ika: Option<i16>,
    /// Jellyfinin DateCreated (vain alustuksessa).
    luotu: Option<OffsetDateTime>,
}

/// ProviderIds-kentän arvo (Jellyfinin avaimet ovat "Tmdb", "Imdb" …; kirjainkoko vaihtelee versioittain).
fn tunniste<'a>(pids: &'a Value, avain: &str) -> Option<&'a str> {
    pids.as_object()?
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(avain))
        .and_then(|(_, v)| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 64 && !s.chars().any(char::is_whitespace))
}

fn numero(s: Option<&str>) -> Option<&str> {
    s.filter(|s| s.bytes().all(|b| b.is_ascii_digit()) && s.trim_start_matches('0') != "")
}

fn imdb(s: Option<&str>) -> Option<&str> {
    s.filter(|s| s.len() > 2 && s.starts_with("tt") && s[2..].bytes().all(|b| b.is_ascii_digit()))
}

/// Mikä kohde on (eri versioilla sama): elokuva ja sarja tunnisteista, jakso sarjasta ja numerosta, albumi
/// MusicBrainzista tai esittäjästä ja nimestä. `None` = tunnisteita ei vielä ole.
pub(crate) fn avain(i: &Value) -> Option<String> {
    let p = &i["ProviderIds"];
    match i["Type"].as_str()? {
        "Movie" => numero(tunniste(p, "Tmdb"))
            .map(|t| format!("elokuva:tmdb:{t}"))
            .or_else(|| imdb(tunniste(p, "Imdb")).map(|t| format!("elokuva:imdb:{t}"))),
        "Series" => numero(tunniste(p, "Tvdb"))
            .map(|t| format!("sarja:tvdb:{t}"))
            .or_else(|| numero(tunniste(p, "Tmdb")).map(|t| format!("sarja:tmdb:{t}")))
            .or_else(|| imdb(tunniste(p, "Imdb")).map(|t| format!("sarja:imdb:{t}"))),
        "Episode" => {
            let sarja = norm(str_of(i, "SeriesId")?);
            let kausi = i["ParentIndexNumber"].as_i64()?;
            let jakso = i["IndexNumber"].as_i64()?;
            Some(format!("jakso:{sarja}:{kausi}:{jakso}"))
        }
        "MusicAlbum" => tunniste(p, "MusicBrainzReleaseGroup")
            .map(|t| format!("albumi:mbrg:{}", t.to_ascii_lowercase()))
            .or_else(|| tunniste(p, "MusicBrainzAlbum").map(|t| format!("albumi:mb:{}", t.to_ascii_lowercase())))
            .or_else(|| {
                let nimi = str_of(i, "Name")?.trim().to_lowercase();
                let tekija = str_of(i, "AlbumArtist").unwrap_or("").trim().to_lowercase();
                Some(format!("albumi:nimi:{tekija}|{nimi}"))
            }),
        _ => None,
    }
}

fn havainto(i: &Value, kirjasto: &str) -> Option<Havainto> {
    let laji = match i["Type"].as_str()? {
        "Movie" => "movie",
        "Series" => "series",
        "Episode" => "episode",
        "MusicAlbum" => "album",
        _ => return None,
    };
    let id = norm(str_of(i, "Id")?);
    if !crate::media::valid_id(&id) {
        return None;
    }
    let nimi = match laji {
        "episode" => format!("{} – {}", str_of(i, "SeriesName").unwrap_or(""), str_of(i, "Name").unwrap_or("")),
        _ => str_of(i, "Name").unwrap_or("").to_string(),
    };
    Some(Havainto {
        item_id: id,
        laji,
        avain: avain(i),
        kirjasto: Some(norm(kirjasto)),
        sarja_id: str_of(i, "SeriesId").map(norm),
        nimi: nimi.chars().take(300).collect(),
        alusta: None,
        ika: None,
        luotu: str_of(i, "DateCreated").and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok()),
    })
}

fn peli_havainto(p: &Peli) -> Havainto {
    Havainto {
        item_id: format!("peli-{}", p.id),
        laji: "game",
        avain: Some(format!("peli:{}", p.id)),
        kirjasto: None,
        sarja_id: None,
        nimi: p.nimi.chars().take(300).collect(),
        alusta: Some(p.alusta.chars().take(120).collect()),
        ika: p.ika.map(i16::from),
        luotu: None,
    }
}

/// Kirjaa uudet havainnot. Alustuksessa nähty-aika on Jellyfinin päiväys (ei tulevaisuutta), ja kohteet ilman
/// päiväystä (pelit) eivät ole uutuuksia. Palauttaa uusien uutuuksien määrän.
async fn tallenna(db: &PgPool, havainnot: &[Havainto], alustus: bool) -> sqlx::Result<usize> {
    if havainnot.is_empty() {
        return Ok(0);
    }
    let ids: Vec<String> = havainnot.iter().map(|h| h.item_id.clone()).collect();
    let tunnetut: HashMap<String, Option<String>> = sqlx::query("select item_id, avain from uutuus where item_id = any($1)")
        .bind(&ids)
        .fetch_all(db)
        .await?
        .into_iter()
        .map(|r| (r.get("item_id"), r.get("avain")))
        .collect();
    let mut uusia = 0;
    for h in havainnot {
        match tunnetut.get(&h.item_id) {
            Some(Some(_)) => {}
            Some(None) => {
                // Tunnistetiedot tulivat: jos sama kohde oli jo kirjastossa, tämä ei ole uutuus.
                if let Some(a) = &h.avain {
                    sqlx::query(
                        "update uutuus set avain = $2,
                                uusi = uusi and not exists (select 1 from uutuus u where u.avain = $2 and u.item_id <> $1)
                          where item_id = $1 and avain is null",
                    )
                    .bind(&h.item_id)
                    .bind(a)
                    .execute(db)
                    .await?;
                }
            }
            None => {
                let r = sqlx::query(
                    "insert into uutuus (item_id, laji, avain, kirjasto, sarja_id, nimi, alusta, ika, uusi, nahty)
                     values ($1, $2, $3, $4, $5, $6, $7, $8,
                             case when $9 and $10::timestamptz is null then false
                                  else not exists (select 1 from uutuus u where $3::text is not null and u.avain = $3) end,
                             case when $9 then least(coalesce($10, now()), now()) else now() end)
                     on conflict (item_id) do nothing
                     returning uusi",
                )
                .bind(&h.item_id)
                .bind(h.laji)
                .bind(&h.avain)
                .bind(&h.kirjasto)
                .bind(&h.sarja_id)
                .bind(&h.nimi)
                .bind(&h.alusta)
                .bind(h.ika)
                .bind(alustus)
                .bind(h.luotu)
                .fetch_optional(db)
                .await?;
                if !alustus && r.is_some_and(|r| r.get::<bool, _>("uusi")) {
                    uusia += 1;
                }
            }
        }
    }
    Ok(uusia)
}

const KV_ALUSTUS: &str = "uutuus-alustus";

/// Onko lähde (`jellyfin`, `pelit`) jo alustettu.
async fn alustettu(db: &PgPool, lahde: &str) -> sqlx::Result<bool> {
    let v: Option<Value> = sqlx::query_scalar("select value from kv where key = $1").bind(KV_ALUSTUS).fetch_optional(db).await?;
    Ok(v.is_some_and(|v| v[lahde].is_string()))
}

async fn merkitse_alustetuksi(db: &PgPool, lahde: &str) -> sqlx::Result<()> {
    let nyt = OffsetDateTime::now_utc().format(&Rfc3339).unwrap_or_default();
    sqlx::query(
        "insert into kv (key, value, updated_at) values ($1, jsonb_build_object($2::text, $3::text), now())
         on conflict (key) do update set value = kv.value || excluded.value, updated_at = now()",
    )
    .bind(KV_ALUSTUS)
    .bind(lahde)
    .bind(nyt)
    .execute(db)
    .await?;
    Ok(())
}

#[derive(Debug, Default)]
struct Kierros {
    kohteita: usize,
    uusia: usize,
    alustettiin: Vec<&'static str>,
}

/// Yksi havainnointikierros: Jellyfinin kirjastot ja RomM. Jellyfinin virhe keskeyttää kierroksen (alustus ei
/// saa jäädä puolitiehen); RomM:n virhe vain ohittaa pelit.
async fn kierros(state: &AppState) -> anyhow::Result<Kierros> {
    let mut tulos = Kierros::default();
    let alustus = !alustettu(&state.db, "jellyfin").await?;
    let mut havainnot = Vec::new();
    for f in state.jf.virtual_folders().await? {
        let Some(kirjasto) = f["ItemId"].as_str() else { continue };
        let tyypit = match f["CollectionType"].as_str() {
            Some("movies") => ELOKUVAT,
            Some("tvshows") => SARJAT,
            Some("music") => MUSIIKKI,
            _ => continue,
        };
        for (tyyppi, maara) in tyypit {
            let q = [
                ("parentId", kirjasto.to_string()),
                ("recursive", "true".into()),
                ("includeItemTypes", (*tyyppi).into()),
                ("sortBy", "DateCreated".into()),
                ("sortOrder", "Descending".into()),
                ("limit", maara.to_string()),
                ("fields", "ProviderIds,DateCreated".into()),
                ("enableImages", "false".into()),
                ("enableUserData", "false".into()),
                ("enableTotalRecordCount", "false".into()),
            ];
            let r = state.jf.admin(Method::GET, "/Items", &q, None).await?;
            havainnot.extend(r["Items"].as_array().into_iter().flatten().filter_map(|i| havainto(i, kirjasto)));
        }
    }
    // Vanhin ensin: alustuksessa saman kohteen vanhin versio jää uutuudeksi, uudemmat ovat versioita.
    havainnot.sort_by_key(|h| h.luotu);
    tulos.kohteita += havainnot.len();
    tulos.uusia += tallenna(&state.db, &havainnot, alustus).await?;
    if alustus {
        merkitse_alustetuksi(&state.db, "jellyfin").await?;
        tulos.alustettiin.push("jellyfin");
    }
    if let Some(romm) = state.romm.get() {
        match romm.lista(pelit::Lista::Latest).await {
            Ok(lista) => {
                let alustus = !alustettu(&state.db, "pelit").await?;
                let h: Vec<Havainto> = lista.iter().rev().map(peli_havainto).collect();
                tulos.kohteita += h.len();
                tulos.uusia += tallenna(&state.db, &h, alustus).await?;
                if alustus {
                    merkitse_alustetuksi(&state.db, "pelit").await?;
                    tulos.alustettiin.push("pelit");
                }
            }
            Err(e) => tracing::debug!(virhe = %e, "uutuudet: RomM ei vastannut, pelit ohitettiin"),
        }
    }
    Ok(tulos)
}

/// Taustatehtävä: havainnointi kymmenen minuutin välein (ensimmäinen 45 s käynnistyksestä) ja vanhojen
/// ilmoitusmerkintöjen siivous.
pub async fn run(state: AppState) {
    let alku = Duration::from_secs(sekunnit_env("DEPLEX_UUTUUS_ALKU_S", ALKU.as_secs()));
    let vali = Duration::from_secs(sekunnit_env("DEPLEX_UUTUUS_KIERROS_S", KIERROS.as_secs()).max(1));
    tokio::time::sleep(alku).await;
    loop {
        if state.jf.status().await.ready {
            match kierros(&state).await {
                Ok(k) if !k.alustettiin.is_empty() => {
                    tracing::info!(tapahtuma = "uutuudet", kohteita = k.kohteita, alustettiin = ?k.alustettiin, "uutuuksien seuranta alustettu")
                }
                Ok(k) if k.uusia > 0 => tracing::info!(tapahtuma = "uutuudet", kohteita = k.kohteita, uusia = k.uusia, "uusia kohteita kirjastossa"),
                Ok(_) => {}
                Err(e) => tracing::warn!(virhe = %e, "uutuuksien havainnointi epäonnistui"),
            }
            if let Err(e) = sqlx::query("delete from uutuus_ilmoitettu where aika < now() - interval '30 days'").execute(&state.db).await {
                tracing::debug!(virhe = %e, "uutuusmerkintöjen siivous");
            }
        }
        tokio::time::sleep(vali).await;
    }
}

// ------------------------------------------------------------ Jellyfin profiilin silmin

/// Profiilin kirjastot (Jellyfinin näkymät). Ylläpitäjän tunnisteella `userId`:n nimissä.
async fn nakymat(state: &AppState, uid: &str) -> AppResult<HashSet<String>> {
    let v = state.jf.admin(Method::GET, "/UserViews", &[("userId", uid.to_string())], None).await?;
    Ok(v["Items"].as_array().into_iter().flatten().filter_map(|i| str_of(i, "Id")).map(norm).collect())
}

/// Kohteet tunnisteilla profiilin silmin: Jellyfin jättää pois ikärajan ylittävät. Kirjastorajaus tehdään
/// kutsujassa (`kirjasto`), koska Jellyfin ei rajaa tunnistekyselyä profiilin kirjastoihin.
pub(crate) async fn kohteet(state: &AppState, uid: &str, ids: &[String], fields: &str) -> AppResult<HashMap<String, Value>> {
    let mut out = HashMap::new();
    for pala in ids.chunks(100) {
        let q = [
            ("userId", uid.to_string()),
            ("ids", pala.join(",")),
            ("fields", fields.to_string()),
            ("enableUserData", "true".into()),
            ("imageTypeLimit", "1".into()),
            ("enableImageTypes", IMAGE_TYPES.into()),
            ("enableTotalRecordCount", "false".into()),
        ];
        let r = state.jf.admin(Method::GET, "/Items", &q, None).await?;
        for i in r["Items"].as_array().into_iter().flatten() {
            if let Some(id) = str_of(i, "Id") {
                out.insert(norm(id), i.clone());
            }
        }
    }
    Ok(out)
}

/// Seuraako profiili sarjaa: Oma listalla tai siitä on katsottu jotain.
fn seurattu(s: &Value) -> bool {
    let u = &s["UserData"];
    u["IsFavorite"].as_bool() == Some(true)
        || u["Played"].as_bool() == Some(true)
        || u["PlayedPercentage"].as_f64().is_some_and(|p| p > 0.0)
        || matches!((u["UnplayedItemCount"].as_i64(), s["RecursiveItemCount"].as_i64()), (Some(a), Some(b)) if a < b)
}

fn katsottu(i: &Value) -> bool {
    i["UserData"]["Played"].as_bool() == Some(true)
}

fn juliste(i: &Value) -> Value {
    let id = str_of(i, "Id").map(norm).unwrap_or_default();
    match (i["Type"].as_str(), str_of(&i["ImageTags"], "Primary")) {
        (Some("Episode"), _) => match (str_of(i, "SeriesId"), str_of(i, "SeriesPrimaryImageTag")) {
            (Some(s), Some(t)) => img(&norm(s), "Primary", t),
            _ => Value::Null,
        },
        (_, Some(t)) => img(&id, "Primary", t),
        _ => Value::Null,
    }
}

// ------------------------------------------------------------ ehdokkaat

#[derive(Debug, Clone)]
struct Ehdokas {
    item_id: String,
    laji: String,
    kirjasto: Option<String>,
    sarja_id: Option<String>,
    avain: Option<String>,
    nimi: String,
    alusta: Option<String>,
    ika: Option<i16>,
    nahty: OffsetDateTime,
}

fn ehdokas(r: &PgRow) -> Ehdokas {
    Ehdokas {
        item_id: r.get("item_id"),
        laji: r.get("laji"),
        kirjasto: r.get("kirjasto"),
        sarja_id: r.get("sarja_id"),
        avain: r.get("avain"),
        nimi: r.get("nimi"),
        alusta: r.get("alusta"),
        ika: r.get("ika"),
        nahty: r.get("nahty"),
    }
}

const EHDOKAS: &str = "item_id, laji, kirjasto, sarja_id, avain, nimi, alusta, ika, nahty";

// ------------------------------------------------------------ puhelimen ilmoitukset

/// Ilmoituksen teksti suomeksi. Sovellus muotoilee omalla kielellään rakenteisista kentistä; nämä ovat varalla.
fn jaksot_teksti(jaksot: &[(i64, i64)]) -> String {
    let kaudet: Vec<i64> = {
        let mut k: Vec<i64> = jaksot.iter().map(|j| j.0).collect();
        k.dedup();
        k
    };
    match (jaksot, kaudet.as_slice()) {
        ([(k, j)], _) => format!("Kausi {k}, jakso {j}"),
        (_, [k]) => {
            let a = jaksot.first().map_or(0, |j| j.1);
            let b = jaksot.last().map_or(0, |j| j.1);
            if b - a + 1 == jaksot.len() as i64 {
                format!("Kausi {k}, jaksot {a}–{b}")
            } else {
                format!("Kausi {k}: {} jaksoa", jaksot.len())
            }
        }
        _ => format!("Kaudet {}–{}", kaudet.first().unwrap_or(&0), kaudet.last().unwrap_or(&0)),
    }
}

fn nimi_vuosi(i: &Value) -> String {
    let n = str_of(i, "Name").unwrap_or("");
    match i["ProductionYear"].as_i64() {
        Some(y) => format!("{n} ({y})"),
        None => n.to_string(),
    }
}

fn monikko(n: usize, yksi: &str, monta: &str) -> String {
    if n == 1 { format!("1 {yksi}") } else { format!("{n} {monta}") }
}

/// Ryhmä = yksi ilmoitus. `maarat`-avaimet: elokuva, sarja, jakso, albumi, peli.
struct Ryhma {
    aika: OffsetDateTime,
    laji: &'static str,
    maara: usize,
    nimi: String,
    json: Value,
}

async fn rakenna(state: &AppState, p: &Profile, a: &Asetukset, ehdokkaat: &[Ehdokas]) -> AppResult<Vec<Ryhma>> {
    let mut ryhmat: Vec<Ryhma> = Vec::new();
    let jf: Vec<&Ehdokas> = ehdokkaat
        .iter()
        .filter(|e| match e.laji.as_str() {
            "movie" => a.elokuvat,
            "series" => a.sarjat,
            "episode" => a.jaksot != Jaksot::Ei,
            "album" => a.musiikki,
            _ => false,
        })
        .collect();
    if let (false, Some(uid)) = (jf.is_empty(), p.jf_user_id.as_deref()) {
        let nakyvat = nakymat(state, uid).await?;
        let jf: Vec<&Ehdokas> = jf.into_iter().filter(|e| e.kirjasto.as_ref().is_some_and(|k| nakyvat.contains(k))).collect();
        let ids: Vec<String> = jf.iter().map(|e| e.item_id.clone()).collect();
        let kohde = kohteet(state, uid, &ids, "ProviderIds").await?;

        let uudet_sarjat: HashSet<&str> =
            jf.iter().filter(|e| e.laji == "series" && kohde.contains_key(&e.item_id)).map(|e| e.item_id.as_str()).collect();
        // Jaksot sarjoittain (uusien sarjojen jaksoista ei erikseen).
        let mut jaksot: BTreeMap<String, Vec<(&Ehdokas, &Value)>> = BTreeMap::new();
        for e in jf.iter().filter(|e| e.laji == "episode") {
            let (Some(i), Some(s)) = (kohde.get(&e.item_id), e.sarja_id.as_deref()) else { continue };
            if !uudet_sarjat.contains(s) {
                jaksot.entry(s.to_string()).or_default().push((e, i));
            }
        }
        let sarja_ids: Vec<String> = jaksot.keys().cloned().collect();
        let sarjat = if sarja_ids.is_empty() { HashMap::new() } else { kohteet(state, uid, &sarja_ids, "RecursiveItemCount").await? };

        let mut albumit: Vec<(&Ehdokas, &Value)> = Vec::new();
        for e in &jf {
            let Some(i) = kohde.get(&e.item_id) else { continue };
            match e.laji.as_str() {
                "movie" => ryhmat.push(Ryhma {
                    aika: e.nahty,
                    laji: "elokuva",
                    maara: 1,
                    nimi: str_of(i, "Name").unwrap_or("").into(),
                    json: json!({
                        "id": format!("elokuva:{}", e.item_id), "laji": "elokuva", "nimi": i["Name"], "vuosi": i["ProductionYear"],
                        "kohde": e.item_id, "kuva": juliste(i), "otsikko": "Uusi elokuva", "teksti": nimi_vuosi(i),
                    }),
                }),
                "series" => ryhmat.push(Ryhma {
                    aika: e.nahty,
                    laji: "sarja",
                    maara: 1,
                    nimi: str_of(i, "Name").unwrap_or("").into(),
                    json: json!({
                        "id": format!("sarja:{}", e.item_id), "laji": "sarja", "nimi": i["Name"], "vuosi": i["ProductionYear"],
                        "kohde": e.item_id, "kuva": juliste(i), "otsikko": "Uusi sarja", "teksti": nimi_vuosi(i),
                    }),
                }),
                "album" => albumit.push((e, i)),
                _ => {}
            }
        }
        for (sid, mut lista) in jaksot {
            let Some(s) = sarjat.get(&sid) else { continue };
            if a.jaksot == Jaksot::Seuratut && !seurattu(s) {
                continue;
            }
            lista.sort_by_key(|(_, i)| (i["ParentIndexNumber"].as_i64().unwrap_or(0), i["IndexNumber"].as_i64().unwrap_or(0)));
            let numerot: Vec<(i64, i64)> =
                lista.iter().map(|(_, i)| (i["ParentIndexNumber"].as_i64().unwrap_or(0), i["IndexNumber"].as_i64().unwrap_or(0))).collect();
            let aika = lista.iter().map(|(e, _)| e.nahty).max().unwrap_or_else(OffsetDateTime::now_utc);
            let nimi = str_of(s, "Name").unwrap_or("").to_string();
            let maara = lista.len();
            ryhmat.push(Ryhma {
                aika,
                laji: "jakso",
                maara,
                nimi: nimi.clone(),
                json: json!({
                    "id": format!("jaksot:{sid}"), "laji": "jaksot", "nimi": nimi, "maara": maara, "kohde": sid, "kuva": juliste(s),
                    "jaksot": lista.iter().take(20).map(|(_, i)| json!({
                        "kausi": i["ParentIndexNumber"], "jakso": i["IndexNumber"], "nimi": i["Name"],
                    })).collect::<Vec<_>>(),
                    "otsikko": format!("{}: {nimi}", if maara == 1 { "Uusi jakso".to_string() } else { format!("{maara} uutta jaksoa") }),
                    "teksti": jaksot_teksti(&numerot),
                }),
            });
        }
        if albumit.len() > ERIKSEEN {
            let aika = albumit.iter().map(|(e, _)| e.nahty).max().unwrap_or_else(OffsetDateTime::now_utc);
            let nimet: Vec<String> = albumit
                .iter()
                .take(8)
                .map(|(_, i)| format!("{} – {}", str_of(i, "AlbumArtist").unwrap_or(""), str_of(i, "Name").unwrap_or("")))
                .collect();
            ryhmat.push(Ryhma {
                aika,
                laji: "albumi",
                maara: albumit.len(),
                nimi: String::new(),
                json: json!({
                    "id": "albumit", "laji": "albumit", "maara": albumit.len(), "nimet": nimet,
                    "otsikko": format!("{} uutta albumia", albumit.len()), "teksti": nimet.join(", "),
                }),
            });
        } else {
            for (e, i) in albumit {
                let tekija = str_of(i, "AlbumArtist").unwrap_or("");
                ryhmat.push(Ryhma {
                    aika: e.nahty,
                    laji: "albumi",
                    maara: 1,
                    nimi: str_of(i, "Name").unwrap_or("").into(),
                    json: json!({
                        "id": format!("albumi:{}", e.item_id), "laji": "albumi", "nimi": i["Name"], "tekija": tekija, "vuosi": i["ProductionYear"],
                        "kohde": e.item_id, "kuva": juliste(i), "otsikko": "Uusi albumi",
                        "teksti": if tekija.is_empty() { str_of(i, "Name").unwrap_or("").to_string() } else { format!("{tekija} – {}", str_of(i, "Name").unwrap_or("")) },
                    }),
                });
            }
        }
    }

    // Pelit: lapsiprofiilin peliasetus (kyllä / ei / iän mukaan) kuten etusivulla.
    let pelit: Vec<&Ehdokas> = if a.pelit && state.romm.is_some() {
        let tila = pelit::tila(&state.db, p).await;
        ehdokkaat
            .iter()
            .filter(|e| e.laji == "game")
            .filter(|e| {
                let peli = Peli { id: 0, nimi: String::new(), alusta: String::new(), kansi: None, ika: e.ika.and_then(|i| u8::try_from(i).ok()) };
                pelit::sallittu(tila, &peli)
            })
            .collect()
    } else {
        Vec::new()
    };
    let romm = state.romm.get();
    if pelit.len() > ERIKSEEN {
        let aika = pelit.iter().map(|e| e.nahty).max().unwrap_or_else(OffsetDateTime::now_utc);
        let nimet: Vec<String> = pelit.iter().take(8).map(|e| e.nimi.clone()).collect();
        ryhmat.push(Ryhma {
            aika,
            laji: "peli",
            maara: pelit.len(),
            nimi: String::new(),
            json: json!({
                "id": "pelit", "laji": "pelit", "maara": pelit.len(), "nimet": nimet, "url": romm.as_ref().map(|r| r.julkinen()),
                "otsikko": format!("{} uutta peliä", pelit.len()), "teksti": nimet.join(", "),
            }),
        });
    } else {
        for e in pelit {
            let rid = e.item_id.trim_start_matches("peli-");
            let url = rid.parse::<u64>().ok().and_then(|n| romm.as_ref().map(|r| r.url(n)));
            let alusta = e.alusta.clone().unwrap_or_default();
            ryhmat.push(Ryhma {
                aika: e.nahty,
                laji: "peli",
                maara: 1,
                nimi: e.nimi.clone(),
                json: json!({
                    "id": format!("peli:{rid}"), "laji": "peli", "nimi": e.nimi, "tekija": alusta, "url": url,
                    "kuva": format!("/pelikuva/{rid}"), "otsikko": "Uusi peli",
                    "teksti": if alusta.is_empty() { e.nimi.clone() } else { format!("{} ({alusta})", e.nimi) },
                }),
            });
        }
    }
    ryhmat.sort_by_key(|r| r.aika);
    Ok(ryhmat)
}

/// Yli neljä ilmoitusta yhdeksi koosteeksi ("Uutta Mediassa: 5 elokuvaa, 12 jaksoa").
fn kooste(ryhmat: Vec<Ryhma>) -> Vec<Value> {
    if ryhmat.len() <= ILMOITUKSIA {
        return ryhmat.into_iter().map(|r| r.json).collect();
    }
    let mut maarat: BTreeMap<&'static str, usize> = BTreeMap::new();
    for r in &ryhmat {
        *maarat.entry(r.laji).or_default() += r.maara;
    }
    let osat: Vec<String> = [
        ("elokuva", "elokuva", "elokuvaa"),
        ("sarja", "sarja", "sarjaa"),
        ("jakso", "jakso", "jaksoa"),
        ("albumi", "albumi", "albumia"),
        ("peli", "peli", "peliä"),
    ]
    .iter()
    .filter_map(|(k, yksi, monta)| maarat.get(k).map(|n| monikko(*n, yksi, monta)))
    .collect();
    let nimet: Vec<String> = ryhmat.iter().rev().filter(|r| !r.nimi.is_empty()).take(6).map(|r| r.nimi.clone()).collect();
    vec![json!({
        "id": "kooste", "laji": "kooste", "maarat": maarat, "nimet": nimet,
        "otsikko": "Uutta Mediassa", "teksti": osat.join(", "),
    })]
}

/// Yhden profiilin ilmoitukset tälle puhelimelle. Kerrotut kohteet (myös rajauksen takia pois jääneet) merkitään,
/// jotta niitä ei käsitellä uudelleen; Jellyfinin virhe ei merkitse mitään.
async fn profiilille(state: &AppState, laite: Uuid, p: &Profile, luotu: OffsetDateTime, tunti: i16) -> AppResult<Value> {
    let a = lue_asetukset(&state.db, p.id).await?;
    let mut out = json!({ "id": p.id, "nimi": p.name, "hiljaista": false, "ilmoitukset": [] });
    if hiljainen(tunti, a.hiljaa_alku, a.hiljaa_loppu) {
        out["hiljaista"] = json!(true);
        return Ok(out);
    }
    let ehdokkaat: Vec<Ehdokas> = sqlx::query(&format!(
        "select {EHDOKAS} from uutuus u
          where u.uusi
            and u.nahty > greatest($3, now() - make_interval(days => $4))
            and u.nahty < now() - make_interval(secs => $5)
            and (u.avain is not null or u.nahty < now() - make_interval(secs => $6))
            and not exists (select 1 from uutuus_ilmoitettu i where i.session_id = $1 and i.profile_id = $2 and i.item_id = u.item_id)
          order by u.nahty
          limit 500"
    ))
    .bind(laite)
    .bind(p.id)
    .bind(luotu)
    .bind(IKKUNA_PV)
    .bind(asettuminen())
    .bind(metatiedot())
    .fetch_all(&state.db)
    .await?
    .iter()
    .map(ehdokas)
    .collect();
    if ehdokkaat.is_empty() {
        return Ok(out);
    }
    let ryhmat = rakenna(state, p, &a, &ehdokkaat).await?;
    let ids: Vec<String> = ehdokkaat.iter().map(|e| e.item_id.clone()).collect();
    sqlx::query(
        "insert into uutuus_ilmoitettu (session_id, profile_id, item_id) select $1, $2, unnest($3::text[]) on conflict do nothing",
    )
    .bind(laite)
    .bind(p.id)
    .bind(&ids)
    .execute(&state.db)
    .await?;
    out["ilmoitukset"] = json!(kooste(ryhmat));
    Ok(out)
}

/// `GET /api/laite/uutuudet`: puhelimen taustakysely. Kaikki profiilit, jotka ovat tilanneet ilmoitukset tähän
/// puhelimeen. `tarkistus` = seuraavan kyselyn väli sekunteina. Tyhjä `profiilit` = ei tilauksia (sovellus lopettaa
/// kyselyt).
pub async fn kysy(State(state): State<AppState>, laite: HiljainenLaite) -> AppResult<Json<Value>> {
    let tarkistus = tarkistus();
    if laite.kioski {
        return Ok(Json(json!({ "profiilit": [], "tarkistus": tarkistus })));
    }
    let tilaukset: Vec<(Uuid, OffsetDateTime)> =
        sqlx::query_as("select profile_id, luotu from uutuus_laite where session_id = $1 order by luotu").bind(laite.session.id).fetch_all(&state.db).await?;
    let tunti = if tilaukset.is_empty() { 0 } else { tunti_nyt(&state.db).await? };
    let mut profiilit = Vec::new();
    let mut ilmoituksia = 0;
    for (pid, luotu) in tilaukset {
        let Some(p) = crate::db::get_profile(&state.db, laite.account.id, pid).await? else {
            sqlx::query("delete from uutuus_laite where profile_id = $1 and session_id = $2").bind(pid).bind(laite.session.id).execute(&state.db).await?;
            continue;
        };
        let v = match profiilille(&state, laite.session.id, &p, luotu, tunti).await {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(virhe = %e, profiili = %p.id, "uutuuksien kokoaminen epäonnistui");
                json!({ "id": p.id, "nimi": p.name, "hiljaista": false, "ilmoitukset": [], "virhe": true })
            }
        };
        ilmoituksia += v["ilmoitukset"].as_array().map_or(0, Vec::len);
        profiilit.push(v);
        sqlx::query("update uutuus_laite set kysytty = now() where profile_id = $1 and session_id = $2")
            .bind(pid)
            .bind(laite.session.id)
            .execute(&state.db)
            .await?;
    }
    if ilmoituksia > 0 {
        tracing::info!(tapahtuma = "uutuudet", laite = %laite.session.id, profiileja = profiilit.len(), ilmoituksia, "uutuusilmoitukset puhelimeen");
    }
    Ok(Json(json!({ "profiilit": profiilit, "tarkistus": tarkistus })))
}

// ------------------------------------------------------------ asetukset

async fn vastaus(state: &AppState, v: &Viewer) -> AppResult<Json<Value>> {
    let a = lue_asetukset(&state.db, v.profile.id).await?;
    let musiikki = crate::media::home_libraries(state, v).await.map(|l| l.iter().any(|k| k.kind == "music")).unwrap_or(false);
    let pelit = state.romm.is_some() && pelit::tila(&state.db, &v.profile).await != pelit::Tila::Ei;
    let tama = v.auth.is_device().then_some(v.auth.session.id);
    let laitteet: Vec<Value> = sqlx::query(
        "select l.session_id, s.device_name, l.luotu, l.kysytty from uutuus_laite l join session s on s.id = l.session_id
          where l.profile_id = $1 order by l.luotu",
    )
    .bind(v.profile.id)
    .fetch_all(&state.db)
    .await?
    .iter()
    .map(|r| {
        let id: Uuid = r.get("session_id");
        let fmt = |t: Option<OffsetDateTime>| t.and_then(|t| t.format(&Rfc3339).ok());
        json!({
            "id": id,
            "nimi": r.get::<Option<String>, _>("device_name").filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "Puhelin".into()),
            "lisatty": fmt(Some(r.get("luotu"))),
            "tarkistettu": fmt(r.get("kysytty")),
            "tama": Some(id) == tama,
        })
    })
    .collect();
    let tama_tilattu = tama.map(|t| laitteet.iter().any(|l| l["id"] == json!(t)));
    let tunti = tunti_nyt(&state.db).await?;
    Ok(Json(json!({
        "asetukset": a,
        "valikoima": { "musiikki": musiikki, "pelit": pelit },
        "laitteet": laitteet,
        "tamaLaite": tama_tilattu,
        "hiljaistaNyt": hiljainen(tunti, a.hiljaa_alku, a.hiljaa_loppu),
        "tarkistus": tarkistus(),
    })))
}

/// `GET /api/me/uutuudet`
pub async fn hae(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    vastaus(&state, &v).await
}

/// `PUT /api/me/uutuudet`: kaikki valinnat kerralla.
pub async fn aseta(State(state): State<AppState>, v: Viewer, Json(a): Json<Asetukset>) -> AppResult<Json<Value>> {
    if !(0..24).contains(&a.hiljaa_alku) || !(0..24).contains(&a.hiljaa_loppu) {
        return Err(AppError::BadRequest("hiljaisen ajan tunnit 0–23".into()));
    }
    sqlx::query(
        "insert into uutuus_asetus (profile_id, elokuvat, sarjat, jaksot, musiikki, pelit, hiljaa_alku, hiljaa_loppu)
         values ($1, $2, $3, $4, $5, $6, $7, $8)
         on conflict (profile_id) do update set elokuvat = excluded.elokuvat, sarjat = excluded.sarjat, jaksot = excluded.jaksot,
             musiikki = excluded.musiikki, pelit = excluded.pelit, hiljaa_alku = excluded.hiljaa_alku,
             hiljaa_loppu = excluded.hiljaa_loppu, updated_at = now()",
    )
    .bind(v.profile.id)
    .bind(a.elokuvat)
    .bind(a.sarjat)
    .bind(a.jaksot.nimi())
    .bind(a.musiikki)
    .bind(a.pelit)
    .bind(a.hiljaa_alku)
    .bind(a.hiljaa_loppu)
    .execute(&state.db)
    .await?;
    tracing::info!(tapahtuma = "uutuudet", profiili = %v.profile.id, "uutuusilmoitusten valinnat tallennettu");
    vastaus(&state, &v).await
}

/// `PUT /api/me/uutuudet/laite`: tämän puhelimen tilaus profiilille (vain puhelinsovelluksesta).
pub async fn laite_paalle(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    if !v.auth.is_device() || v.auth.kioski.on() || v.etatoisto.is_some() {
        return Err(AppError::BadRequest("ilmoitukset tilataan puhelinsovelluksesta".into()));
    }
    sqlx::query("insert into uutuus_laite (profile_id, session_id) values ($1, $2) on conflict do nothing")
        .bind(v.profile.id)
        .bind(v.auth.session.id)
        .execute(&state.db)
        .await?;
    tracing::info!(tapahtuma = "uutuudet", profiili = %v.profile.id, laite = %v.auth.session.id, "uutuusilmoitukset tilattu puhelimeen");
    vastaus(&state, &v).await
}

/// `DELETE /api/me/uutuudet/laite`: tämän puhelimen tilaus pois.
pub async fn laite_pois(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    sqlx::query("delete from uutuus_laite where profile_id = $1 and session_id = $2")
        .bind(v.profile.id)
        .bind(v.auth.session.id)
        .execute(&state.db)
        .await?;
    vastaus(&state, &v).await
}

/// `DELETE /api/me/uutuudet/laitteet/{id}`: profiilin tilaus pois puhelimesta (myös selaimesta).
pub async fn laite_poista(State(state): State<AppState>, v: Viewer, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    let n = sqlx::query("delete from uutuus_laite where profile_id = $1 and session_id = $2")
        .bind(v.profile.id)
        .bind(id)
        .execute(&state.db)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(AppError::NotFound);
    }
    tracing::info!(tapahtuma = "uutuudet", profiili = %v.profile.id, laite = %id, "uutuusilmoitukset poistettu puhelimesta");
    vastaus(&state, &v).await
}

// ------------------------------------------------------------ etusivun rivi

/// Uutta sinulle -rivi. Kortit uusin ensin: elokuvat, uudet sarjat ja sarjat, joihin on tullut jaksoja
/// (`uutuus.maara` = katsomattomat uudet jaksot). Katsotut jäävät pois.
pub async fn rivi(state: &AppState, v: &Viewer, libs: &[Kirjasto]) -> AppResult<Value> {
    let tyhja = |items: Vec<Value>| json!({ "id": "uutuudet", "kind": "uutuudet", "title": "Uutta sinulle", "items": items });
    let a = lue_asetukset(&state.db, v.profile.id).await?;
    // Käynti = etusivun lataukset alle tunnin välein; raja on edellisen käynnin loppu.
    let raja: OffsetDateTime = sqlx::query_scalar(
        "insert into uutuus_kaynti (profile_id, edellinen, viimeksi) values ($1, now() - make_interval(days => $2), now())
         on conflict (profile_id) do update set
             edellinen = case when uutuus_kaynti.viimeksi < now() - interval '1 hour' then uutuus_kaynti.viimeksi else uutuus_kaynti.edellinen end,
             viimeksi = now()
         returning least(greatest(edellinen, now() - make_interval(days => $2)), now() - make_interval(days => $3))",
    )
    .bind(v.profile.id)
    .bind(RIVI_ENINTAAN_PV)
    .bind(RIVI_VAHINTAAN_PV)
    .fetch_one(&state.db)
    .await?;
    let lajit: Vec<&str> = [("movie", a.elokuvat), ("series", a.sarjat), ("episode", a.jaksot != Jaksot::Ei)]
        .into_iter()
        .filter_map(|(l, on)| on.then_some(l))
        .collect();
    let kirjastot: Vec<String> = libs.iter().map(|k| norm(&k.id)).collect();
    if lajit.is_empty() || kirjastot.is_empty() {
        return Ok(tyhja(Vec::new()));
    }
    let rivit: Vec<Ehdokas> = sqlx::query(&format!(
        "select {EHDOKAS} from uutuus
          where uusi and laji = any($1) and kirjasto = any($2) and nahty > $3
            and nahty < now() - make_interval(secs => $4)
            and (avain is not null or nahty < now() - make_interval(secs => $5))
          order by nahty desc limit 300"
    ))
    .bind(&lajit)
    .bind(&kirjastot)
    .bind(raja)
    .bind(asettuminen())
    .bind(metatiedot())
    .fetch_all(&state.db)
    .await?
    .iter()
    .map(ehdokas)
    .collect();
    if rivit.is_empty() {
        return Ok(tyhja(Vec::new()));
    }
    // Versiot: jos uutuudeksi kirjattu kohde on korvattu (laadun päivitys), käytetään samaa kohdetta toisella tunnisteella.
    let avaimet: Vec<String> = rivit.iter().filter_map(|e| e.avain.clone()).collect();
    let mut vaihtoehdot: HashMap<String, Vec<String>> = HashMap::new();
    for r in sqlx::query("select item_id, avain from uutuus where avain = any($1) and not uusi and kirjasto = any($2) order by nahty desc")
        .bind(&avaimet)
        .bind(&kirjastot)
        .fetch_all(&state.db)
        .await?
    {
        vaihtoehdot.entry(r.get("avain")).or_default().push(r.get("item_id"));
    }
    let mut ids: Vec<String> = rivit.iter().map(|e| e.item_id.clone()).collect();
    ids.extend(vaihtoehdot.values().flatten().cloned());
    ids.sort();
    ids.dedup();
    let uid = v.jf.user_id.clone();
    let kohde = kohteet(state, &uid, &ids, LIST_FIELDS).await?;
    let elava = |e: &Ehdokas| -> Option<&Value> {
        kohde.get(&e.item_id).or_else(|| {
            let a = e.avain.as_ref()?;
            vaihtoehdot.get(a)?.iter().find_map(|id| kohde.get(id))
        })
    };

    // Sarjat: uudet sarjat ja sarjat, joihin on tullut katsomattomia jaksoja (uusin ensin).
    let mut sarja_jarjestys: Vec<(String, OffsetDateTime)> = Vec::new();
    let mut uudet_jaksot: HashMap<String, usize> = HashMap::new();
    let mut uudet_sarjat: HashSet<String> = HashSet::new();
    let mut kortit: Vec<(OffsetDateTime, Value)> = Vec::new();
    for e in &rivit {
        let Some(i) = elava(e) else { continue };
        match e.laji.as_str() {
            "movie" if !katsottu(i) => {
                let mut k = map_item(i);
                k["uutuus"] = json!({ "laji": "elokuva" });
                kortit.push((e.nahty, k));
            }
            "series" => {
                let id = str_of(i, "Id").map(norm).unwrap_or_default();
                if !sarja_jarjestys.iter().any(|(s, _)| *s == id) {
                    sarja_jarjestys.push((id.clone(), e.nahty));
                }
                uudet_sarjat.insert(id);
            }
            "episode" if !katsottu(i) => {
                let Some(s) = str_of(i, "SeriesId").map(norm) else { continue };
                if !sarja_jarjestys.iter().any(|(x, _)| *x == s) {
                    sarja_jarjestys.push((s.clone(), e.nahty));
                }
                *uudet_jaksot.entry(s).or_default() += 1;
            }
            _ => {}
        }
    }
    let puuttuvat: Vec<String> = sarja_jarjestys.iter().map(|(s, _)| s.clone()).filter(|s| !kohde.contains_key(s)).collect();
    // Sarja on samassa kirjastossa kuin jaksonsa, ja jaksot on jo rajattu profiilin kirjastoihin.
    let lisasarjat = if puuttuvat.is_empty() { HashMap::new() } else { kohteet(state, &uid, &puuttuvat, LIST_FIELDS).await? };
    for (sid, aika) in sarja_jarjestys {
        let Some(s) = kohde.get(&sid).or_else(|| lisasarjat.get(&sid)) else { continue };
        let uusi = uudet_sarjat.contains(&sid);
        let jaksoja = uudet_jaksot.get(&sid).copied().unwrap_or(0);
        if uusi && katsottu(s) {
            continue;
        }
        if !uusi && (jaksoja == 0 || (a.jaksot == Jaksot::Seuratut && !seurattu(s))) {
            continue;
        }
        let mut k = map_item(s);
        k["uutuus"] = if uusi { json!({ "laji": "sarja", "maara": jaksoja }) } else { json!({ "laji": "jaksot", "maara": jaksoja }) };
        kortit.push((aika, k));
    }
    kortit.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(tyhja(kortit.into_iter().take(RIVILLA).map(|(_, k)| k).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hiljainen_aika() {
        assert!(hiljainen(23, 22, 8));
        assert!(hiljainen(0, 22, 8));
        assert!(hiljainen(7, 22, 8));
        assert!(!hiljainen(8, 22, 8));
        assert!(!hiljainen(21, 22, 8));
        assert!(hiljainen(13, 12, 14));
        assert!(!hiljainen(14, 12, 14));
        assert!(!hiljainen(3, 5, 5), "alku = loppu: ei hiljaista aikaa");
    }

    #[test]
    fn avaimet() {
        let e = |t: &str, p: Value| json!({ "Type": t, "Name": "Nimi", "ProviderIds": p });
        assert_eq!(avain(&e("Movie", json!({ "Tmdb": "603", "Imdb": "tt0133093" }))).as_deref(), Some("elokuva:tmdb:603"));
        assert_eq!(avain(&e("Movie", json!({ "imdb": "tt0133093" }))).as_deref(), Some("elokuva:imdb:tt0133093"));
        assert_eq!(avain(&e("Movie", json!({ "Tmdb": "x1" }))), None);
        assert_eq!(avain(&e("Movie", json!({ "Tmdb": "0" }))), None);
        assert_eq!(avain(&e("Movie", json!({}))), None);
        assert_eq!(avain(&e("Series", json!({ "Tmdb": "1", "Tvdb": "2" }))).as_deref(), Some("sarja:tvdb:2"));
        let jakso = json!({ "Type": "Episode", "SeriesId": "AB-CD", "ParentIndexNumber": 2, "IndexNumber": 5 });
        assert_eq!(avain(&jakso).as_deref(), Some("jakso:abcd:2:5"));
        assert_eq!(avain(&json!({ "Type": "Episode", "SeriesId": "ab", "IndexNumber": 5 })), None);
        let albumi = json!({ "Type": "MusicAlbum", "Name": "Ruoktu ", "AlbumArtist": "Gáisá", "ProviderIds": {} });
        assert_eq!(avain(&albumi).as_deref(), Some("albumi:nimi:gáisá|ruoktu"));
        let mb = json!({ "Type": "MusicAlbum", "Name": "X", "ProviderIds": { "MusicBrainzReleaseGroup": "ABC-1" } });
        assert_eq!(avain(&mb).as_deref(), Some("albumi:mbrg:abc-1"));
    }

    #[test]
    fn jaksojen_teksti() {
        assert_eq!(jaksot_teksti(&[(2, 4)]), "Kausi 2, jakso 4");
        assert_eq!(jaksot_teksti(&[(2, 1), (2, 2), (2, 3)]), "Kausi 2, jaksot 1–3");
        assert_eq!(jaksot_teksti(&[(2, 1), (2, 3)]), "Kausi 2: 2 jaksoa");
        assert_eq!(jaksot_teksti(&[(1, 9), (2, 1)]), "Kaudet 1–2");
    }

    #[test]
    fn seuratut_sarjat() {
        assert!(seurattu(&json!({ "UserData": { "IsFavorite": true } })));
        assert!(seurattu(&json!({ "UserData": { "PlayedPercentage": 12.5 } })));
        assert!(seurattu(&json!({ "RecursiveItemCount": 10, "UserData": { "UnplayedItemCount": 4 } })));
        assert!(!seurattu(&json!({ "RecursiveItemCount": 10, "UserData": { "UnplayedItemCount": 10, "PlayedPercentage": 0.0 } })));
        assert!(!seurattu(&json!({})));
    }

    #[test]
    fn koosteeksi() {
        let r = |laji: &'static str, maara: usize, nimi: &str| Ryhma {
            aika: OffsetDateTime::UNIX_EPOCH,
            laji,
            maara,
            nimi: nimi.into(),
            json: json!({ "laji": laji }),
        };
        assert_eq!(kooste(vec![r("elokuva", 1, "A"), r("jakso", 3, "B")]).len(), 2);
        let k = kooste(vec![r("elokuva", 1, "A"), r("elokuva", 1, "B"), r("jakso", 3, "C"), r("albumi", 5, ""), r("peli", 1, "D")]);
        assert_eq!(k.len(), 1);
        assert_eq!(k[0]["laji"], "kooste");
        assert_eq!(k[0]["teksti"], "2 elokuvaa, 3 jaksoa, 5 albumia, 1 peli");
        assert_eq!(k[0]["maarat"]["jakso"], 3);
        assert_eq!(k[0]["nimet"], json!(["D", "C", "B", "A"]));
    }
}
