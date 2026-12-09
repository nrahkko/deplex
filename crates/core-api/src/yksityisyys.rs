//! Yksityisyys (Media 1.4, päätös 3.12.2026, suunnitelma 4.4, P1 A).
//!
//! **Älä kerää katseludataa, ei räätälöityjä suosituksia** (`keruu_pois`):
//! - profiilin katseluja ei kirjata ylläpidon tilastoihin (`tilastot::kirjaa`), ja jo kirjatut piilotetaan
//!   tilastoista ja Jellyfin-historian näkymästä niin kauan kuin asetus on päällä;
//! - suosituksia ei lasketa (`suositukset`), eikä Sinulle- ja Koska tykkäsit -rivejä näytetä;
//! - ylläpitäjä näkee profiilista vain Live-kokonaismäärät (Live ei koskaan näytä profiileja eikä kohteita);
//! - katselukohdat ja katsottu-merkinnät (Jellyfin) säilyvät, jotta Jatka katselua ja Seuraavaksi toimivat.
//!
//! **Poista katseludata, nollaa suositukset**: oletuksena profiilin tilastorivit ja suositustiedot. Nollaushetkeä
//! (`nollattu`) vanhempia katseluja ei käytetä suosituksiin eikä näytetä ylläpidon Jellyfin-historiassa.
//! Valinnaisina omat arviot sekä katselukohdat ja katsottu-merkinnät (Jellyfinin käyttäjätiedot: kohta, katsottu,
//! toistokerrat ja viimeisin toisto; Oma lista säilyy). Jellyfinin nollaus tehdään taustalla, ja sen eteneminen
//! näkyy asetuksissa.
//!
//! Lapsiprofiilin asetuksia muuttaa tilin pääprofiili (tuore PIN), kuten muitakin lapsiprofiilin asetuksia.
//! Aikuinen ja pääprofiili muuttavat omansa. Kioski ja etätoisto eivät pääse näihin (kioskin sallitut polut).
//! Asetuksen muutoksia ja poistoja ei kirjata tapahtumalokiin; sovelluslokiin jää vain määrä ilman profiilia.

use std::{
    collections::{HashMap, HashSet},
    sync::{Mutex, OnceLock},
};

use axum::{
    Json,
    extract::{Path, State},
};
use futures_util::StreamExt;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    auth::session::{Auth, Viewer},
    db::{self, Profile},
    error::{AppError, AppResult},
    state::AppState,
    versiot::norm,
};

/// Profiilin yksityisyysasetus. Puuttuva rivi = oletus (keruu päällä, ei nollausta).
#[derive(Debug, Clone, Default)]
pub struct Asetus {
    pub keruu_pois: bool,
    pub nollattu: Option<OffsetDateTime>,
}

pub async fn lue(db: &PgPool, profile: Uuid) -> sqlx::Result<Asetus> {
    let r: Option<(bool, Option<OffsetDateTime>)> =
        sqlx::query_as("select keruu_pois, nollattu from yksityisyys where profile_id = $1").bind(profile).fetch_optional(db).await?;
    Ok(r.map(|(keruu_pois, nollattu)| Asetus { keruu_pois, nollattu }).unwrap_or_default())
}

/// Kirjataanko profiilin katselut tilastoihin. Kannan virhe = ei kirjata (yksityisyyden puolelle).
pub async fn keruu_sallittu(db: &PgPool, profile: Uuid) -> bool {
    match sqlx::query_scalar::<_, bool>("select keruu_pois from yksityisyys where profile_id = $1").bind(profile).fetch_optional(db).await {
        Ok(Some(pois)) => !pois,
        Ok(None) => true,
        Err(e) => {
            tracing::debug!(virhe = %e, "yksityisyysasetuksen luku");
            false
        }
    }
}

// ------------------------------------------------------------------ Jellyfinin nollaus (taustalla)

/// Katselukohtien ja katsottu-merkintöjen nollauksen tila profiileittain (muistissa; uudelleenkäynnistys unohtaa).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Poisto {
    kaynnissa: bool,
    tehty: usize,
    yhteensa: usize,
    virheita: usize,
    #[serde(with = "time::serde::rfc3339::option")]
    valmis: Option<OffsetDateTime>,
}

fn poistot() -> &'static Mutex<HashMap<Uuid, Poisto>> {
    static P: OnceLock<Mutex<HashMap<Uuid, Poisto>>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(HashMap::new()))
}

fn poiston_tila(profile: Uuid) -> Option<Poisto> {
    poistot().lock().expect("lukko").get(&profile).cloned()
}

fn paivita(profile: Uuid, f: impl FnOnce(&mut Poisto)) {
    if let Some(p) = poistot().lock().expect("lukko").get_mut(&profile) {
        f(p);
    }
}

/// Sivun koko ja yläraja Jellyfinin käyttäjätietojen läpikäynnissä.
const SIVU: usize = 500;
const SIVUJA_ENINTAAN: usize = 40;
/// Rinnakkaiset nollauskutsut Jellyfiniin.
const RINNAKKAIN: usize = 4;

/// Nollattava kohde: jakso → sarja (Jellyfin nollaa kansion kaikki jaksot), kappale → albumi, muut sellaisinaan.
fn nollattava(i: &Value) -> Option<String> {
    let id = |k: &str| i[k].as_str().map(norm).filter(|s| crate::media::valid_id(s));
    match i["Type"].as_str() {
        Some("Episode") => id("SeriesId").or_else(|| id("Id")),
        Some("Audio") => id("AlbumId").or_else(|| id("Id")),
        _ => id("Id"),
    }
}

/// Onko kohteella käyttäjätietoja (toistettu, katsottu tai kesken).
fn on_tietoja(i: &Value) -> bool {
    let u = &i["UserData"];
    u["LastPlayedDate"].as_str().is_some()
        || u["Played"].as_bool() == Some(true)
        || u["PlaybackPositionTicks"].as_i64().is_some_and(|t| t > 0)
        || u["PlayCount"].as_i64().is_some_and(|c| c > 0)
}

/// Profiilin Jellyfin-käyttäjän kohteet, joilla on katselutietoja: viimeksi toistetut (kunnes tiedot loppuvat),
/// kesken olevat ja katsotut.
async fn kerattavat(state: &AppState, uid: &str) -> anyhow::Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    let mut nahty = HashSet::new();
    let mut lisaa = |i: &Value, out: &mut Vec<String>| {
        if let Some(t) = nollattava(i)
            && nahty.insert(t.clone())
        {
            out.push(t);
        }
    };
    let pohja = |extra: &[(&'static str, String)], start: usize| {
        let mut q: Vec<(&'static str, String)> = vec![
            ("userId", uid.to_string()),
            ("recursive", "true".into()),
            ("isFolder", "false".into()),
            ("enableUserData", "true".into()),
            ("enableImages", "false".into()),
            ("enableTotalRecordCount", "false".into()),
            ("startIndex", start.to_string()),
            ("limit", SIVU.to_string()),
        ];
        q.extend_from_slice(extra);
        q
    };
    // Viimeksi toistetut ensin; kun vastaan tulee kohde ilman tietoja, loput ovat toistamattomia.
    'sivut: for sivu in 0..SIVUJA_ENINTAAN {
        let q = pohja(&[("sortBy", "DatePlayed,SortName".into()), ("sortOrder", "Descending".into())], sivu * SIVU);
        let r = state.jf.admin(Method::GET, "/Items", &q, None).await?;
        let items = r["Items"].as_array().cloned().unwrap_or_default();
        for i in &items {
            if !on_tietoja(i) {
                break 'sivut;
            }
            lisaa(i, &mut out);
        }
        if items.len() < SIVU {
            break;
        }
    }
    for extra in [[("filters", "IsResumable".to_string())], [("isPlayed", "true".to_string())]] {
        for sivu in 0..SIVUJA_ENINTAAN {
            let r = state.jf.admin(Method::GET, "/Items", &pohja(&extra, sivu * SIVU), None).await?;
            let items = r["Items"].as_array().cloned().unwrap_or_default();
            for i in items.iter().filter(|i| on_tietoja(i)) {
                lisaa(i, &mut out);
            }
            if items.len() < SIVU {
                break;
            }
        }
    }
    Ok(out)
}

/// Aloittaa Jellyfinin käyttäjätietojen nollauksen taustalla. `false` = nollaus on jo käynnissä.
fn aloita_nollaus(state: &AppState, profile: Uuid, uid: String) -> bool {
    {
        let mut p = poistot().lock().expect("lukko");
        if p.get(&profile).is_some_and(|x| x.kaynnissa) {
            return false;
        }
        p.insert(profile, Poisto { kaynnissa: true, tehty: 0, yhteensa: 0, virheita: 0, valmis: None });
    }
    let state = state.clone();
    tokio::spawn(async move {
        let kohteet = match kerattavat(&state, &uid).await {
            Ok(k) => k,
            Err(e) => {
                tracing::warn!(virhe = %e, "katselukohtien nollaus: Jellyfinin tietoja ei saatu");
                paivita(profile, |p| {
                    p.kaynnissa = false;
                    p.virheita += 1;
                    p.valmis = Some(OffsetDateTime::now_utc());
                });
                return;
            }
        };
        paivita(profile, |p| p.yhteensa = kohteet.len());
        let st = &state;
        let uid = &uid;
        futures_util::stream::iter(kohteet)
            .map(|id| async move {
                let r = st.jf.admin(Method::DELETE, &format!("/UserPlayedItems/{id}"), &[("userId", uid.clone())], None).await;
                (id, r)
            })
            .buffer_unordered(RINNAKKAIN)
            .for_each(|(_, r)| async move {
                let virhe = r.is_err();
                paivita(profile, |p| {
                    p.tehty += 1;
                    if virhe {
                        p.virheita += 1;
                    }
                });
            })
            .await;
        crate::suositukset::unohda(profile);
        let tila = poiston_tila(profile);
        paivita(profile, |p| {
            p.kaynnissa = false;
            p.valmis = Some(OffsetDateTime::now_utc());
        });
        if let Some(t) = tila {
            tracing::info!(tapahtuma = "yksityisyys", kohteita = t.yhteensa, virheita = t.virheita, "katselukohdat ja katsottu-merkinnät nollattu");
        }
    });
    true
}

// ------------------------------------------------------------------ tila ja muutokset

/// Jellyfinin kohteiden määrä, joilla on katsottu-merkintä tai katselukohta (ikkunan luku). Virhe = `null`.
async fn jf_maara(state: &AppState, uid: &str) -> Option<i64> {
    let laske = |extra: (&'static str, &'static str)| {
        let q: Vec<(&str, String)> = vec![
            ("userId", uid.to_string()),
            ("recursive", "true".into()),
            ("isFolder", "false".into()),
            ("enableImages", "false".into()),
            ("enableUserData", "false".into()),
            ("enableTotalRecordCount", "true".into()),
            ("limit", "1".into()),
            (extra.0, extra.1.to_string()),
        ];
        async move { state.jf.admin(Method::GET, "/Items", &q, None).await.ok().and_then(|r| r["TotalRecordCount"].as_i64()) }
    };
    let (katsotut, kesken) = tokio::join!(laske(("isPlayed", "true")), laske(("filters", "IsResumable")));
    Some(katsotut? + kesken?)
}

async fn tila_json(state: &AppState, p: &Profile, muokattavissa: bool) -> AppResult<Value> {
    let a = lue(&state.db, p.id).await?;
    let tilastot: i64 = sqlx::query_scalar(
        "select (select count(*) from katselu where profile_id = $1) + (select coalesce(sum(tapahtumat), 0) from katselu_kuukausi where profile_id = $1)",
    )
    .bind(p.id)
    .fetch_one(&state.db)
    .await?;
    let arviot = crate::arviot::maara(&state.db, p.id).await?;
    let katselukohdat = match &p.jf_user_id {
        Some(uid) => jf_maara(state, uid).await,
        None => Some(0),
    };
    Ok(json!({
        "keruuPois": a.keruu_pois,
        "nollattu": a.nollattu.and_then(|t| t.format(&time::format_description::well_known::Rfc3339).ok()),
        "muokattavissa": muokattavissa,
        "lapsi": p.kind == "child",
        "maarat": { "tilastot": tilastot, "arviot": arviot, "katselukohdat": katselukohdat },
        "poisto": poiston_tila(p.id),
    }))
}

async fn aseta_keruu(state: &AppState, p: &Profile, pois: bool) -> AppResult<()> {
    sqlx::query(
        "insert into yksityisyys (profile_id, keruu_pois) values ($1, $2)
         on conflict (profile_id) do update set keruu_pois = excluded.keruu_pois, muutettu = now()",
    )
    .bind(p.id)
    .bind(pois)
    .execute(&state.db)
    .await?;
    crate::suositukset::unohda(p.id);
    crate::tilastot::unohda_historia().await;
    tracing::info!(tapahtuma = "yksityisyys", keruu = !pois, "profiilin katseludatan keruu muutettu");
    Ok(())
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct PoistoBody {
    /// Myös omat arviot.
    #[serde(default)]
    arviot: bool,
    /// Myös katselukohdat ja katsottu-merkinnät (Jellyfin; Jatka katselua ja Seuraavaksi tyhjenevät).
    #[serde(default)]
    katselukohdat: bool,
}

async fn poista(state: &AppState, p: &Profile, b: &PoistoBody) -> AppResult<Value> {
    let mut tx = state.db.begin().await?;
    let tapahtumat = sqlx::query("delete from katselu where profile_id = $1").bind(p.id).execute(&mut *tx).await?.rows_affected();
    let koosteet = sqlx::query("delete from katselu_kuukausi where profile_id = $1").bind(p.id).execute(&mut *tx).await?.rows_affected();
    sqlx::query(
        "insert into yksityisyys (profile_id, nollattu) values ($1, now())
         on conflict (profile_id) do update set nollattu = now(), muutettu = now()",
    )
    .bind(p.id)
    .execute(&mut *tx)
    .await?;
    let arviot = if b.arviot {
        sqlx::query("delete from arvio where profile_id = $1").bind(p.id).execute(&mut *tx).await?.rows_affected()
    } else {
        0
    };
    tx.commit().await?;
    crate::suositukset::unohda(p.id);
    crate::tilastot::unohda_historia().await;
    let nollaus = match (&p.jf_user_id, b.katselukohdat) {
        (Some(uid), true) => Some(aloita_nollaus(state, p.id, uid.clone())),
        _ => None,
    };
    tracing::info!(
        tapahtuma = "yksityisyys",
        tilastoriveja = tapahtumat + koosteet,
        arvioita = arviot,
        katselukohdat = b.katselukohdat,
        "profiilin katseludata poistettu"
    );
    Ok(json!({
        "poistettu": { "tilastot": tapahtumat + koosteet, "arviot": arviot },
        // true = nollaus alkoi, false = edellinen nollaus on yhä käynnissä, null = ei pyydetty.
        "katselukohdat": nollaus,
        "poisto": poiston_tila(p.id),
    }))
}

// ------------------------------------------------------------------ oma profiili

fn oma(v: &Viewer) -> AppResult<()> {
    if v.etatoisto.is_some() {
        return Err(AppError::Forbidden("etätoisto ei muuta asetuksia"));
    }
    Ok(())
}

fn muokattava(p: &Profile) -> AppResult<()> {
    if p.kind == "child" {
        return Err(AppError::Forbidden("lapsiprofiilin asetuksia muuttaa tilin pääprofiili"));
    }
    Ok(())
}

/// `GET /api/me/yksityisyys`
pub async fn hae(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    oma(&v)?;
    Ok(Json(tila_json(&state, &v.profile, v.profile.kind != "child").await?))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct KeruuBody {
    keruu_pois: bool,
}

/// `PUT /api/me/yksityisyys`: `{ "keruuPois": true }`
pub async fn aseta(State(state): State<AppState>, v: Viewer, Json(b): Json<KeruuBody>) -> AppResult<Json<Value>> {
    oma(&v)?;
    muokattava(&v.profile)?;
    aseta_keruu(&state, &v.profile, b.keruu_pois).await?;
    Ok(Json(tila_json(&state, &v.profile, true).await?))
}

/// `POST /api/me/yksityisyys/poista`: `{ "arviot": false, "katselukohdat": false }`
pub async fn poista_oma(State(state): State<AppState>, v: Viewer, Json(b): Json<PoistoBody>) -> AppResult<Json<Value>> {
    oma(&v)?;
    muokattava(&v.profile)?;
    Ok(Json(poista(&state, &v.profile, &b).await?))
}

// ------------------------------------------------------------------ lapsiprofiili (tilin pääprofiili)

async fn lapsi(state: &AppState, auth: &Auth, profile_id: Uuid) -> AppResult<Profile> {
    auth.require_owner_fresh()?;
    let p = db::get_profile(&state.db, auth.account.id, profile_id).await?.ok_or(AppError::NotFound)?;
    if p.kind != "child" {
        return Err(AppError::Forbidden("aikuisen profiilin yksityisyysasetuksia muuttaa profiili itse"));
    }
    Ok(p)
}

/// `GET /api/profiles/{id}/yksityisyys`
pub async fn hae_lapsi(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    let p = lapsi(&state, &auth, id).await?;
    Ok(Json(tila_json(&state, &p, true).await?))
}

/// `PUT /api/profiles/{id}/yksityisyys`
pub async fn aseta_lapsi(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>, Json(b): Json<KeruuBody>) -> AppResult<Json<Value>> {
    let p = lapsi(&state, &auth, id).await?;
    aseta_keruu(&state, &p, b.keruu_pois).await?;
    Ok(Json(tila_json(&state, &p, true).await?))
}

/// `POST /api/profiles/{id}/yksityisyys/poista`
pub async fn poista_lapsi(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>, Json(b): Json<PoistoBody>) -> AppResult<Json<Value>> {
    let p = lapsi(&state, &auth, id).await?;
    Ok(Json(poista(&state, &p, &b).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nollattavat_kohteet() {
        let jakso = json!({ "Type": "Episode", "Id": "a".repeat(32), "SeriesId": "b".repeat(32) });
        assert_eq!(nollattava(&jakso), Some("b".repeat(32)));
        let kappale = json!({ "Type": "Audio", "Id": "c".repeat(32), "AlbumId": "d".repeat(32) });
        assert_eq!(nollattava(&kappale), Some("d".repeat(32)));
        let elokuva = json!({ "Type": "Movie", "Id": "e".repeat(32) });
        assert_eq!(nollattava(&elokuva), Some("e".repeat(32)));
        let ilman_sarjaa = json!({ "Type": "Episode", "Id": "f".repeat(32) });
        assert_eq!(nollattava(&ilman_sarjaa), Some("f".repeat(32)));
        assert_eq!(nollattava(&json!({ "Type": "Movie", "Id": "<x>" })), None);
    }

    #[test]
    fn kayttajatiedot() {
        assert!(!on_tietoja(&json!({ "UserData": { "Played": false, "PlaybackPositionTicks": 0, "PlayCount": 0 } })));
        assert!(on_tietoja(&json!({ "UserData": { "Played": true } })));
        assert!(on_tietoja(&json!({ "UserData": { "PlaybackPositionTicks": 5 } })));
        assert!(on_tietoja(&json!({ "UserData": { "PlayCount": 1 } })));
        assert!(on_tietoja(&json!({ "UserData": { "LastPlayedDate": "2026-12-01T10:00:00Z" } })));
        assert!(!on_tietoja(&json!({})));
    }
}
