//! 0.9.0: kirjastojen hallinta ylläpidossa (Ylläpito → Kirjastot) ja kirjastokohtainen näkyvyys.
//!
//! Kirjastot ovat Jellyfinin kirjastoja (VirtualFolders). Deplexin luomat tallennetaan kantaan
//! (`setup::SETTING_LIBRARIES`), jotta ne syntyvät uudelleen, jos Jellyfinin asetukset katoavat.
//! `DEPLEX_JELLYFIN_LIBRARIES`-kirjastot ovat lukittuja: ympäristö loisi ne käynnistyksessä uudelleen.
//!
//! Näkyvyys (`Nakyvyys`) laskee jokaiselle profiilille Jellyfin-käyttäjän kansiot:
//! - Profiilin lista tyhjä = "Kaikki kirjastot" = kaikki paitsi *rajatut* (uudet kirjastot, P2) ja yksityiset.
//! - `none` listassa = aikuinen, jolta on otettu pois kaikki kirjastot (tyhjä lista tarkoittaisi kaikkia).
//! - Ylläpitäjätilin pääprofiili näkee kaiken (paitsi yksityiset, osa 3).
//! - Muun tilin pääprofiilin rajaus on tilin muiden profiilien katto.

use std::collections::{HashMap, HashSet};

use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    auth::session::AdminAuth,
    db::{self, Profile},
    error::{AppError, AppResult},
    setup::{self, LibraryIn, MEDIA_ROOTS},
    state::AppState,
};

/// Aikuisen tai pääprofiilin lista, jossa ei ole yhtään kirjastoa (tyhjä lista = kaikki).
pub const EI_MITAAN: &str = "none";
/// Kirjastot, jotka eivät kuulu "Kaikki kirjastot" -valintaan (Jellyfinin tunnisteet).
const SETTING_RAJATUT: &str = "libraries_restricted";

/// Yksi muokkaus kerrallaan: Jellyfinin kirjastomuutokset ja kannan lista pysyvät samassa tahdissa.
static LUKKO: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Debug, Clone, Default)]
pub struct Nakyvyys {
    /// Kaikkien kirjastojen tunnisteet.
    pub kaikki: Vec<String>,
    pub rajatut: HashSet<String>,
    pub yksityiset: HashSet<String>,
    /// Tilit, joiden pääprofiili näkee kaiken.
    pub yllapitajat: HashSet<Uuid>,
    /// Tilin pääprofiilin kansiot muille saman tilin profiileille (vain rajatut pääprofiilit).
    pub katot: HashMap<Uuid, Vec<String>>,
    /// Osa 3: profiili → sille sallitut yksityiset kirjastot (`yksityinen_oikeus`).
    pub oikeudet: HashMap<Uuid, Vec<String>>,
}

impl Nakyvyys {
    /// "Kaikki kirjastot" -valinnan sisältö. None = Jellyfinin kaikki kansiot (ei rajattuja eikä yksityisiä).
    pub fn oletus(&self) -> Option<Vec<String>> {
        if self.rajatut.is_empty() && self.yksityiset.is_empty() {
            return None;
        }
        Some(self.kaikki.iter().filter(|id| !self.rajatut.contains(*id) && !self.yksityiset.contains(*id)).cloned().collect())
    }

    fn julkiset(&self) -> Option<Vec<String>> {
        if self.yksityiset.is_empty() {
            return None;
        }
        Some(self.kaikki.iter().filter(|id| !self.yksityiset.contains(*id)).cloned().collect())
    }

    fn perus(&self, kind: &str, account: Uuid, list: &[String]) -> Option<Vec<String>> {
        let ids: Vec<String> = list.iter().filter(|x| *x != EI_MITAAN).cloned().collect();
        let tyhja = list.iter().any(|x| x == EI_MITAAN);
        if kind == "child" {
            return Some(ids);
        }
        if kind == "owner" && self.yllapitajat.contains(&account) {
            return self.julkiset();
        }
        if ids.is_empty() && !tyhja { self.oletus() } else { Some(ids) }
    }

    /// Profiilin Jellyfin-kansiot. None = kaikki (`EnableAllFolders`).
    pub fn kansiot_for(&self, kind: &str, account: Uuid, list: &[String]) -> Option<Vec<String>> {
        let mut k = self.perus(kind, account, list);
        if kind != "owner"
            && let Some(katto) = self.katot.get(&account)
        {
            k = Some(match k {
                None => katto.clone(),
                Some(v) => v.into_iter().filter(|x| katto.contains(x)).collect(),
            });
        }
        if self.yksityiset.is_empty() {
            return k;
        }
        Some(match k {
            None => self.kaikki.iter().filter(|x| !self.yksityiset.contains(*x)).cloned().collect(),
            Some(v) => v.into_iter().filter(|x| !self.yksityiset.contains(x)).collect(),
        })
    }

    pub fn kansiot(&self, p: &Profile) -> Option<Vec<String>> {
        self.kansiot_for(&p.kind, p.account_id, &p.allowed_libraries)
    }

    /// Kattojen laskenta pääprofiileista (tili, lista). Kutsutaan, kun muut kentät on täytetty.
    fn laske_katot(&mut self, owners: &[(Uuid, Vec<String>)]) {
        let mut katot = HashMap::new();
        for (account, list) in owners {
            if self.yllapitajat.contains(account) {
                continue;
            }
            if let Some(v) = self.perus("owner", *account, list) {
                katot.insert(*account, v);
            }
        }
        self.katot = katot;
    }
}

async fn rajatut(state: &AppState) -> HashSet<String> {
    db::setting_get(&state.db, SETTING_RAJATUT)
        .await
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_value::<Vec<String>>(v).ok())
        .unwrap_or_default()
        .into_iter()
        .collect()
}

async fn tallenna_rajatut(state: &AppState, set: &HashSet<String>) -> AppResult<()> {
    let mut v: Vec<&String> = set.iter().collect();
    v.sort();
    db::setting_set(&state.db, SETTING_RAJATUT, &json!(v)).await?;
    Ok(())
}

/// Näkyvyys Jellyfinin kirjastolistasta ja kannasta.
pub async fn lue_kansioista(state: &AppState, folders: &[Value]) -> AppResult<Nakyvyys> {
    let kaikki: Vec<String> = folders.iter().filter_map(|f| f["ItemId"].as_str().map(String::from)).collect();
    let yksityiset_nimet: Vec<String> = setup::stored_library_list(state).await.into_iter().filter(|l| l.private).map(|l| l.name).collect();
    let yksityiset = folders
        .iter()
        .filter(|f| f["Name"].as_str().is_some_and(|n| yksityiset_nimet.iter().any(|y| y.eq_ignore_ascii_case(n))))
        .filter_map(|f| f["ItemId"].as_str().map(String::from))
        .collect();
    let yllapitajat: HashSet<Uuid> =
        sqlx::query_scalar::<_, Uuid>("select id from account where 'admin' = any(roles)").fetch_all(&state.db).await?.into_iter().collect();
    let owners: Vec<(Uuid, Vec<String>)> =
        sqlx::query_as("select account_id, allowed_libraries from profile where kind = 'owner'").fetch_all(&state.db).await?;
    let mut oikeudet: HashMap<Uuid, Vec<String>> = HashMap::new();
    let rivit: Vec<(Uuid, String)> = sqlx::query_as("select profile_id, library_id from yksityinen_oikeus").fetch_all(&state.db).await?;
    for (p, l) in rivit {
        oikeudet.entry(p).or_default().push(l);
    }
    let mut n = Nakyvyys { kaikki, rajatut: rajatut(state).await, yksityiset, yllapitajat, katot: HashMap::new(), oikeudet };
    n.laske_katot(&owners);
    Ok(n)
}

pub async fn lue(state: &AppState) -> AppResult<Nakyvyys> {
    let folders = state.jf.virtual_folders().await?;
    lue_kansioista(state, &folders).await
}

// ---------------------------------------------------------------- apurit

fn trim(p: &str) -> &str {
    p.trim_end_matches('/')
}

fn locations(f: &Value) -> Vec<String> {
    f["Locations"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(|s| trim(s).to_string()).collect()).unwrap_or_default()
}

/// Onko kansio (tai sen ylä- tai alakansio) jo jossain muussa kirjastossa.
fn kansio_kaytossa<'a>(folders: &'a [Value], path: &str, ohita: Option<&str>) -> Option<&'a str> {
    folders.iter().filter(|f| f["ItemId"].as_str() != ohita).find_map(|f| {
        let hit = locations(f).iter().any(|l| l == path || path.starts_with(&format!("{l}/")) || l.starts_with(&format!("{path}/")));
        if hit { f["Name"].as_str() } else { None }
    })
}

fn lukittu(state: &AppState, name: &str) -> bool {
    state.cfg.jellyfin_libraries.iter().any(|l| l.name.eq_ignore_ascii_case(name))
}

/// Suoran TV:n tallenteiden kansio (Jellyfin tekee sen itse). Deplex hoitaa sen: ei muokata eikä poisteta käsin.
fn tallenteet(state: &AppState, f: &Value) -> bool {
    tallennekansio(state.cfg.livetv.recording_path.as_deref(), &locations(f))
}

/// 0.44.0: tallenteiden kirjasto Jellyfinin kirjastolistasta.
pub fn tallennekirjasto<'a>(state: &AppState, folders: &'a [Value]) -> Option<&'a Value> {
    folders.iter().find(|f| tallenteet(state, f))
}

fn tallennekansio(recording_path: Option<&str>, l: &[String]) -> bool {
    let rp = recording_path.map(trim).filter(|r| !r.is_empty()).unwrap_or("/recordings");
    !l.is_empty() && l.iter().all(|x| x == rp || x.starts_with(&format!("{rp}/")))
}

fn tuore(auth: &crate::auth::session::Auth) -> AppResult<()> {
    if auth.auth_is_fresh() { Ok(()) } else { Err(AppError::ReauthRequired) }
}

fn loyda<'a>(folders: &'a [Value], id: &str) -> AppResult<&'a Value> {
    folders.iter().find(|f| f["ItemId"].as_str() == Some(id)).ok_or(AppError::NotFound)
}

fn id_nimella(folders: &[Value], name: &str) -> Option<String> {
    folders.iter().find(|f| f["Name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name))).and_then(|f| f["ItemId"].as_str().map(String::from))
}

type ProfiiliRivi = (Uuid, Uuid, String, String, String, Vec<String>, String, bool);

async fn profiilit(state: &AppState) -> AppResult<Vec<ProfiiliRivi>> {
    Ok(sqlx::query_as(
        r#"select p.id, p.account_id, p.name, p.kind, p.avatar_color, p.allowed_libraries, a.display_name,
                  ('admin' = any(a.roles))
             from profile p join account a on a.id = p.account_id
            order by ('admin' = any(a.roles)) desc, a.created_at, (p.kind = 'owner') desc, p.created_at"#,
    )
    .fetch_all(&state.db)
    .await?)
}

async fn aseta_lista(state: &AppState, id: Uuid, list: &[String]) -> AppResult<()> {
    sqlx::query("update profile set allowed_libraries = $2 where id = $1").bind(id).bind(list).execute(&state.db).await?;
    Ok(())
}

/// Poistetun kirjaston tunniste pois profiileilta. Aikuisen tai pääprofiilin lista ei muutu tyhjäksi ("kaikki").
async fn poista_profiileilta(state: &AppState, id: &str) -> AppResult<u64> {
    let r = sqlx::query(
        r#"update profile
              set allowed_libraries = case
                    when kind <> 'child' and cardinality(array_remove(allowed_libraries, $1)) = 0 then array['none']
                    else array_remove(allowed_libraries, $1) end
            where $1 = any(allowed_libraries)"#,
    )
    .bind(id)
    .execute(&state.db)
    .await?;
    Ok(r.rows_affected())
}

async fn kirjastot_muuttuivat(state: &AppState) {
    crate::profiles::sync_policies(state).await;
    state.cache.forget_all_profiles();
}

/// Kirjaston tunniste nimen perusteella, kun Jellyfin on ehtinyt tarkistaa kirjastot (enintään 60 s).
async fn odota_tunniste(state: &AppState, name: &str) -> Option<String> {
    for i in 0..60 {
        if let Ok(f) = state.jf.virtual_folders().await
            && let Some(id) = id_nimella(&f, name)
        {
            return Some(id);
        }
        tokio::time::sleep(std::time::Duration::from_millis(if i < 10 { 300 } else { 1000 })).await;
    }
    None
}

// ---------------------------------------------------------------- rajapinta

/// `GET /api/admin/kirjastot`: kirjastot, mediajuuret ja profiilien näkyvyys.
pub async fn lista(State(state): State<AppState>, AdminAuth(_auth): AdminAuth) -> AppResult<Json<Value>> {
    let engine = state.jf.status().await;
    if !engine.ready {
        return Ok(Json(json!({ "engineReady": false, "libraries": [], "roots": [], "profiles": [] })));
    }
    let folders = state.jf.virtual_folders().await?;
    let nak = lue_kansioista(&state, &folders).await?;
    let stored = setup::stored_library_list(&state).await;
    let libraries: Vec<Value> = folders
        .iter()
        .map(|f| {
            let name = f["Name"].as_str().unwrap_or_default();
            let id = f["ItemId"].as_str().unwrap_or_default();
            let tallennettu = stored.iter().find(|l| l.name.eq_ignore_ascii_case(name));
            let source = if lukittu(&state, name) {
                "env"
            } else if tallenteet(&state, f) {
                "recordings"
            } else if tallennettu.is_some() {
                "deplex"
            } else {
                "jellyfin"
            };
            json!({
                "id": id,
                "name": name,
                "type": tallennettu.map(|l| l.kind.clone()).or_else(|| f["CollectionType"].as_str().map(String::from)),
                "paths": locations(f),
                "source": source,
                "shared": !nak.rajatut.contains(id),
                "private": nak.yksityiset.contains(id),
                "refreshStatus": f.get("RefreshStatus"),
            })
        })
        .collect();
    let mut roots = Vec::new();
    for r in MEDIA_ROOTS {
        let entries = state.jf.dir_entries(r, true).await.unwrap_or_default();
        roots.push(json!({ "path": r, "used": r == "/media" || entries.iter().any(|(n, _, _)| setup::visible_dir(n)) }));
    }
    let profiles: Vec<Value> = profiilit(&state)
        .await?
        .into_iter()
        .map(|(id, account, name, kind, color, list, account_name, admin)| {
            let mut sees = nak.kansiot_for(&kind, account, &list).unwrap_or_else(|| nak.kaikki.clone());
            if !nak.yksityiset.is_empty() {
                sees.retain(|x| !nak.yksityiset.contains(x));
                if kind != "child" {
                    sees.extend(nak.oikeudet.get(&id).into_iter().flatten().filter(|x| nak.yksityiset.contains(*x)).cloned());
                }
            }
            json!({
                "id": id,
                "name": name,
                "kind": kind,
                "color": color,
                "account": account,
                "accountName": account_name,
                "adminOwner": admin && kind == "owner",
                "all": list.is_empty(),
                "sees": sees,
            })
        })
        .collect();
    Ok(Json(json!({ "engineReady": true, "libraries": libraries, "roots": roots, "profiles": profiles })))
}

#[derive(Deserialize)]
pub struct KansioKysely {
    polku: String,
}

/// `GET /api/admin/kirjastot/kansiot?polku=/media`: kansion alikansiot valitsinta varten.
pub async fn kansiot(State(state): State<AppState>, AdminAuth(_auth): AdminAuth, Query(q): Query<KansioKysely>) -> AppResult<Json<Value>> {
    let polku = trim(q.polku.trim()).to_string();
    let polku = if polku.is_empty() { "/media".to_string() } else { polku };
    if !MEDIA_ROOTS.contains(&polku.as_str()) && !setup::media_path_ok(&polku) {
        return Err(AppError::BadRequest("kansio ei ole mediakansion alla".into()));
    }
    let entries = state.jf.dir_entries(&polku, true).await?;
    let mut folders: Vec<(String, String)> =
        entries.iter().filter(|(n, _, d)| *d && setup::visible_dir(n)).map(|(n, p, _)| (n.clone(), trim(p).to_string())).collect();
    folders.sort_by_key(|a| a.0.to_lowercase());
    folders.truncate(500);
    let files = entries.iter().filter(|(_, _, d)| !*d).count();
    let parent = if MEDIA_ROOTS.contains(&polku.as_str()) { None } else { polku.rsplit_once('/').map(|(p, _)| p.to_string()) };
    Ok(Json(json!({
        "path": polku,
        "parent": parent,
        "files": files,
        "folders": folders.into_iter().map(|(name, path)| json!({ "name": name, "path": path })).collect::<Vec<_>>(),
    })))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct UusiKirjasto {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    paths: Vec<String>,
}

/// `POST /api/admin/kirjastot`: uusi kirjasto. Näkyy aluksi vain ylläpitäjän pääprofiilille (P2).
pub async fn luo(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Json(b): Json<UusiKirjasto>) -> AppResult<Json<Value>> {
    tuore(&auth)?;
    let _lukko = LUKKO.lock().await;
    let lib = LibraryIn { name: b.name, kind: b.kind, paths: b.paths, private: false };
    let spec = lib.clone().into_spec().map_err(|m| AppError::BadRequest(m.to_string()))?;
    let folders = state.jf.virtual_folders().await?;
    if folders.len() >= 30 {
        return Err(AppError::Conflict("liikaa_kirjastoja"));
    }
    if id_nimella(&folders, &spec.name).is_some() {
        return Err(AppError::Conflict("kirjasto_olemassa"));
    }
    for p in &spec.paths {
        if let Some(n) = kansio_kaytossa(&folders, p, None) {
            return Err(AppError::BadRequest(format!("kansio {p} on jo kirjastossa {n}")));
        }
    }
    state.jf.create_library(&spec, state.cfg.trickplay).await?;
    let mut list = setup::stored_library_list(&state).await;
    list.retain(|l| !l.name.eq_ignore_ascii_case(&spec.name));
    list.push(LibraryIn { name: spec.name.clone(), kind: lib.kind.clone(), paths: spec.paths.clone(), private: false });
    setup::store_library_list(&state, &list).await?;
    let id = odota_tunniste(&state, &spec.name).await;
    if let Some(id) = &id {
        let mut r = rajatut(&state).await;
        r.insert(id.clone());
        tallenna_rajatut(&state, &r).await?;
    }
    kirjastot_muuttuivat(&state).await;
    db::audit(&state.db, Some(auth.account.id), None, "library_create", json!({ "name": spec.name, "type": lib.kind, "paths": spec.paths.len() })).await;
    tracing::info!(kirjasto = %spec.name, "kirjasto luotu ylläpidosta");
    Ok(Json(json!({ "ok": true, "id": id })))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields, rename = "KirjastotMuutos"))]
pub struct Muutos {
    name: Option<String>,
    paths: Option<Vec<String>>,
}

/// `PUT /api/admin/kirjastot/{id}`: nimi ja kansiot.
pub async fn muuta(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Path(id): Path<String>, Json(b): Json<Muutos>) -> AppResult<Json<Value>> {
    tuore(&auth)?;
    let _lukko = LUKKO.lock().await;
    let folders = state.jf.virtual_folders().await?;
    let f = loyda(&folders, &id)?;
    let name = f["Name"].as_str().unwrap_or_default().to_string();
    if lukittu(&state, &name) || tallenteet(&state, f) {
        return Err(AppError::Conflict("kirjasto_lukittu"));
    }
    let mut list = setup::stored_library_list(&state).await;
    let idx = list.iter().position(|l| l.name.eq_ignore_ascii_case(&name));
    let ctype = f["CollectionType"].as_str().unwrap_or_default().to_string();
    let kind = idx.map(|i| list[i].kind.clone()).unwrap_or_else(|| ctype.clone());
    let uusi_nimi = b.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&name).to_string();
    let nykyiset = locations(f);
    let polut = b.paths.clone().unwrap_or_else(|| nykyiset.clone());
    // Tarkistus samalla säännöllä kuin luonnissa (tyyppi vain tarkistusta varten, jos kirjasto on tehty Jellyfinissä).
    let tyyppi = if matches!(kind.as_str(), "movies" | "tvshows" | "music" | "homevideos") { kind.clone() } else { "movies".into() };
    let spec = LibraryIn { name: uusi_nimi.clone(), kind: tyyppi, paths: polut, private: false }
        .into_spec()
        .map_err(|m| AppError::BadRequest(m.to_string()))?;
    for p in spec.paths.iter().filter(|p| !nykyiset.contains(p)) {
        if let Some(n) = kansio_kaytossa(&folders, p, Some(&id)) {
            return Err(AppError::BadRequest(format!("kansio {p} on jo kirjastossa {n}")));
        }
    }
    let nimetty = spec.name != name;
    if nimetty {
        if spec.name.eq_ignore_ascii_case(&name) {
            // Pelkkä kirjainkoko: Jellyfin vertaa nimiä kirjainkoosta välittämättä, joten kierretään väliaikaisen nimen kautta.
            let valiaika = format!("{}~", spec.name);
            state.jf.rename_library(&name, &valiaika, false).await?;
            state.jf.rename_library(&valiaika, &spec.name, true).await?;
        } else {
            if id_nimella(&folders, &spec.name).is_some() {
                return Err(AppError::Conflict("kirjasto_olemassa"));
            }
            state.jf.rename_library(&name, &spec.name, true).await?;
        }
    }
    let lisatyt: Vec<&String> = spec.paths.iter().filter(|p| !nykyiset.contains(p)).collect();
    let poistetut: Vec<&String> = nykyiset.iter().filter(|p| !spec.paths.contains(p)).collect();
    for p in &lisatyt {
        state.jf.add_library_path(&spec.name, p).await?;
    }
    for p in &poistetut {
        state.jf.remove_library_path(&spec.name, p).await?;
    }
    if !lisatyt.is_empty() || !poistetut.is_empty() {
        let _ = state.jf.admin(reqwest::Method::POST, "/Library/Refresh", &[], None).await;
    }
    match idx {
        Some(i) => {
            list[i].name = spec.name.clone();
            list[i].paths = spec.paths.clone();
        }
        // Jellyfinissä tehty kirjasto otetaan Deplexin hoitoon, jos sen tyyppi on tuttu.
        None if matches!(ctype.as_str(), "movies" | "tvshows" | "music") => {
            list.push(LibraryIn { name: spec.name.clone(), kind: ctype.clone(), paths: spec.paths.clone(), private: false });
        }
        None => {}
    }
    setup::store_library_list(&state, &list).await?;
    // Nimen vaihto siirtää Jellyfinin kirjastokansion, jolloin tunniste vaihtuu. Uusi tunniste ilmestyy, kun Jellyfin
    // on tarkistanut kirjastot (tausta-ajo): odotetaan enintään minuutti.
    let uusi_id = if nimetty { odota_tunniste(&state, &spec.name).await } else { Some(id.clone()) };
    if nimetty && uusi_id.is_none() {
        tracing::warn!(kirjasto = %spec.name, "uutta tunnistetta ei saatu minuutissa: profiilien valinnat jäivät vanhaan tunnisteeseen");
    }
    if let Some(uusi) = uusi_id.as_ref().filter(|u| **u != id) {
        db::replace_library(&state.db, &id, uusi).await?;
        sqlx::query("update yksityinen_oikeus set library_id = $2 where library_id = $1").bind(&id).bind(uusi).execute(&state.db).await?;
        let mut r = rajatut(&state).await;
        if r.remove(&id) {
            r.insert(uusi.clone());
            tallenna_rajatut(&state, &r).await?;
        }
        kirjastot_muuttuivat(&state).await;
    } else if nimetty {
        state.cache.forget_all_profiles();
    }
    db::audit(
        &state.db,
        Some(auth.account.id),
        None,
        "library_update",
        json!({ "renamed": nimetty, "added": lisatyt.len(), "removed": poistetut.len() }),
    )
    .await;
    Ok(Json(json!({ "ok": true, "id": uusi_id })))
}

/// `DELETE /api/admin/kirjastot/{id}`: kirjasto pois Deplexistä ja Jellyfinistä. Tiedostot jäävät.
pub async fn poista(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Path(id): Path<String>) -> AppResult<Json<Value>> {
    tuore(&auth)?;
    let _lukko = LUKKO.lock().await;
    let folders = state.jf.virtual_folders().await?;
    let f = loyda(&folders, &id)?;
    let name = f["Name"].as_str().unwrap_or_default().to_string();
    if lukittu(&state, &name) || tallenteet(&state, f) {
        return Err(AppError::Conflict("kirjasto_lukittu"));
    }
    state.jf.delete_library(&name).await?;
    let mut list = setup::stored_library_list(&state).await;
    list.retain(|l| !l.name.eq_ignore_ascii_case(&name));
    setup::store_library_list(&state, &list).await?;
    let profiileja = poista_profiileilta(&state, &id).await?;
    sqlx::query("delete from yksityinen_oikeus where library_id = $1").bind(&id).execute(&state.db).await?;
    let mut r = rajatut(&state).await;
    if r.remove(&id) {
        tallenna_rajatut(&state, &r).await?;
    }
    kirjastot_muuttuivat(&state).await;
    db::audit(&state.db, Some(auth.account.id), None, "library_delete", json!({ "profiles": profiileja })).await;
    tracing::info!(kirjasto = %name, "kirjasto poistettu ylläpidosta (tiedostot ennallaan)");
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct NakyvyysMuutos {
    /// Kuuluuko kirjasto "Kaikki kirjastot" -valintaan.
    kaikille: Option<bool>,
    /// Osa 3: yksityinen kirjasto (näkyy vain yksityisellä PIN-koodilla avattuna, oikeudet erikseen).
    yksityinen: Option<bool>,
    /// Profiilikohtaiset muutokset: tunniste → näkyykö.
    #[serde(default)]
    profiilit: HashMap<Uuid, bool>,
}

/// Uusi lista profiilille, kun kirjaston näkyvyys muuttuu. None = ei muutosta.
/// `oletus` = "Kaikki kirjastot" -valinnan sisältö muutoksen jälkeen (None = kaikki kirjastot).
fn uusi_lista(kind: &str, list: &[String], lib: &str, nakyy: bool, oletus: Option<&[String]>, kaikki: &[String]) -> Option<Vec<String>> {
    let kaikkiin = list.is_empty() && kind != "child";
    let mut ids: Vec<String> = if kaikkiin {
        let pohja = oletus.unwrap_or(kaikki);
        if pohja.iter().any(|x| x == lib) == nakyy {
            return None;
        }
        pohja.to_vec()
    } else {
        let on = list.iter().any(|x| x == lib);
        if on == nakyy {
            return None;
        }
        list.iter().filter(|x| *x != EI_MITAAN).cloned().collect()
    };
    if nakyy {
        ids.push(lib.to_string());
    } else {
        ids.retain(|x| x != lib);
    }
    ids.sort();
    ids.dedup();
    if ids.is_empty() && kind != "child" {
        ids.push(EI_MITAAN.into());
    }
    Some(ids)
}

/// `PUT /api/admin/kirjastot/{id}/nakyvyys`: kuka näkee kirjaston ja onko se yksityinen.
pub async fn aseta_nakyvyys(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Path(id): Path<String>,
    Json(b): Json<NakyvyysMuutos>,
) -> AppResult<Json<Value>> {
    tuore(&auth)?;
    let _lukko = LUKKO.lock().await;
    let folders = state.jf.virtual_folders().await?;
    let f = loyda(&folders, &id)?;
    let name = f["Name"].as_str().unwrap_or_default().to_string();
    let mut nak = lue_kansioista(&state, &folders).await?;
    let oli_yksityinen = nak.yksityiset.contains(&id);
    if let Some(y) = b.yksityinen.filter(|y| *y != oli_yksityinen) {
        aseta_yksityinen(&state, &auth, f, &name, &id, y).await?;
        nak = lue_kansioista(&state, &folders).await?;
    }
    let yksityinen = nak.yksityiset.contains(&id);
    if yksityinen && b.kaikille == Some(true) {
        return Err(AppError::BadRequest("yksityistä kirjastoa ei voi lisätä kaikille".into()));
    }
    if let Some(k) = b.kaikille.filter(|_| !yksityinen) {
        let muuttui = if k { nak.rajatut.remove(&id) } else { nak.rajatut.insert(id.clone()) };
        if muuttui {
            tallenna_rajatut(&state, &nak.rajatut).await?;
        }
    }
    let oletus = nak.oletus();
    let rivit = profiilit(&state).await?;
    let mut muutettu = 0;
    for (pid, nakyy) in &b.profiilit {
        let Some((_, _, _, kind, _, list, _, admin)) = rivit.iter().find(|r| r.0 == *pid) else {
            return Err(AppError::BadRequest(format!("tuntematon profiili {pid}")));
        };
        if yksityinen {
            // Yksityiset oikeudet erikseen; myös ylläpitäjän pääprofiili tarvitsee oman oikeutensa.
            if kind == "child" {
                if *nakyy {
                    return Err(AppError::BadRequest("yksityistä kirjastoa ei voi jakaa lapsiprofiilille".into()));
                }
                continue;
            }
            let r = if *nakyy {
                sqlx::query("insert into yksityinen_oikeus (profile_id, library_id) values ($1, $2) on conflict do nothing")
            } else {
                sqlx::query("delete from yksityinen_oikeus where profile_id = $1 and library_id = $2")
            }
            .bind(pid)
            .bind(&id)
            .execute(&state.db)
            .await?;
            muutettu += r.rows_affected();
            continue;
        }
        if *admin && kind == "owner" {
            continue;
        }
        if let Some(uusi) = uusi_lista(kind, list, &id, *nakyy, oletus.as_deref(), &nak.kaikki) {
            aseta_lista(&state, *pid, &uusi).await?;
            muutettu += 1;
        }
    }
    kirjastot_muuttuivat(&state).await;
    db::audit(
        &state.db,
        Some(auth.account.id),
        None,
        "library_visibility",
        json!({ "all": b.kaikille, "private": b.yksityinen, "profiles": muutettu }),
    )
    .await;
    Ok(Json(json!({ "ok": true })))
}

/// Yksityiseksi: tavalliset valinnat pois (kirjasto ei kuulu enää kenenkään tavalliseen näkymään), kirjasto rajattujen
/// joukkoon (jos yksityisyys myöhemmin poistetaan, se ei ilmesty kaikille) ja oikeus muutoksen tekijän pääprofiilille.
/// Tavalliseksi: yksityiset oikeudet muuttuvat tavallisiksi valinnoiksi samoille profiileille.
async fn aseta_yksityinen(state: &AppState, auth: &crate::auth::session::Auth, f: &Value, name: &str, id: &str, y: bool) -> AppResult<()> {
    let mut list = setup::stored_library_list(state).await;
    let idx = match list.iter().position(|l| l.name.eq_ignore_ascii_case(name)) {
        Some(i) => i,
        None => {
            let ctype = f["CollectionType"].as_str().unwrap_or_default();
            if !matches!(ctype, "movies" | "tvshows" | "music") {
                return Err(AppError::BadRequest("tämän kirjaston yksityisyyttä ei voi muuttaa (tuntematon tyyppi)".into()));
            }
            list.push(LibraryIn { name: name.to_string(), kind: ctype.to_string(), paths: locations(f), private: false });
            list.len() - 1
        }
    };
    if lukittu(state, name) || tallenteet(state, f) {
        return Err(AppError::Conflict("kirjasto_lukittu"));
    }
    list[idx].private = y;
    setup::store_library_list(state, &list).await?;
    let mut r = rajatut(state).await;
    if y {
        poista_profiileilta(state, id).await?;
        if r.insert(id.to_string()) {
            tallenna_rajatut(state, &r).await?;
        }
        let owner: Option<Uuid> = sqlx::query_scalar("select id from profile where account_id = $1 and kind = 'owner'")
            .bind(auth.account.id)
            .fetch_optional(&state.db)
            .await?;
        if let Some(o) = owner {
            sqlx::query("insert into yksityinen_oikeus (profile_id, library_id) values ($1, $2) on conflict do nothing")
                .bind(o)
                .bind(id)
                .execute(&state.db)
                .await?;
        }
    } else {
        let saajat: Vec<Uuid> = sqlx::query_scalar("delete from yksityinen_oikeus where library_id = $1 returning profile_id")
            .bind(id)
            .fetch_all(&state.db)
            .await?;
        let nak = lue(state).await?;
        let oletus = nak.oletus();
        for (pid, _, _, kind, _, plist, _, admin) in profiilit(state).await? {
            if !saajat.contains(&pid) || (admin && kind == "owner") {
                continue;
            }
            if let Some(uusi) = uusi_lista(&kind, &plist, id, true, oletus.as_deref(), &nak.kaikki) {
                aseta_lista(state, pid, &uusi).await?;
            }
        }
    }
    tracing::info!(kirjasto = %name, yksityinen = y, "kirjaston yksityisyys muutettu");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tallenteiden_kansio() {
        // Puhdas asennustesti 5.12.2026: Jellyfinin "Recordings" näkyi poistettavana kirjastona.
        assert!(tallennekansio(None, &["/recordings".to_string()]));
        assert!(tallennekansio(Some("/tallenteet"), &["/tallenteet/sarjat".to_string()]));
        assert!(!tallennekansio(None, &["/recordings2".to_string()]));
        assert!(!tallennekansio(None, &["/recordings".to_string(), "/media/elokuvat".to_string()]));
        assert!(!tallennekansio(None, &[]));
    }

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn ennallaan_ilman_rajauksia() {
        // Ennen 0.9.0:aa: tyhjä lista = kaikki, lapsi tyhjällä ei näe mitään.
        let n = Nakyvyys { kaikki: s(&["a", "b"]), ..Default::default() };
        let t = Uuid::new_v4();
        assert_eq!(n.kansiot_for("adult", t, &[]), None);
        assert_eq!(n.kansiot_for("owner", t, &[]), None);
        assert_eq!(n.kansiot_for("child", t, &[]), Some(vec![]));
        assert_eq!(n.kansiot_for("adult", t, &s(&["a"])), Some(s(&["a"])));
        // none: aikuinen ilman yhtään kirjastoa.
        assert_eq!(n.kansiot_for("adult", t, &s(&[EI_MITAAN])), Some(vec![]));
    }

    #[test]
    fn rajattu_kirjasto_vain_yllapitajalle() {
        let admin = Uuid::new_v4();
        let muu = Uuid::new_v4();
        let mut n = Nakyvyys { kaikki: s(&["a", "b", "x"]), rajatut: ["x".to_string()].into(), yllapitajat: [admin].into(), ..Default::default() };
        n.laske_katot(&[(admin, vec![]), (muu, vec![])]);
        assert_eq!(n.kansiot_for("owner", admin, &[]), None, "ylläpitäjän pääprofiili näkee kaiken");
        assert_eq!(n.kansiot_for("adult", admin, &[]), Some(s(&["a", "b"])));
        assert_eq!(n.kansiot_for("owner", muu, &[]), Some(s(&["a", "b"])));
        // Muun tilin aikuinen: katto on pääprofiilin näkymä, oma valinta ei ylitä sitä.
        assert_eq!(n.kansiot_for("adult", muu, &s(&["a", "x"])), Some(s(&["a"])));
        assert_eq!(n.kansiot_for("child", muu, &s(&["x"])), Some(vec![]));
    }

    #[test]
    fn yksityinen_ei_nay_kenellekaan() {
        let admin = Uuid::new_v4();
        let n = Nakyvyys { kaikki: s(&["a", "p"]), yksityiset: ["p".to_string()].into(), yllapitajat: [admin].into(), ..Default::default() };
        assert_eq!(n.kansiot_for("owner", admin, &[]), Some(s(&["a"])));
        assert_eq!(n.kansiot_for("adult", admin, &s(&["a", "p"])), Some(s(&["a"])));
        assert_eq!(n.kansiot_for("child", admin, &s(&["p"])), Some(vec![]));
    }

    #[test]
    fn nakyvyyden_muutos_listaksi() {
        let kaikki = s(&["a", "b", "x"]);
        let oletus = s(&["a", "b"]);
        // "Kaikki"-profiilille jaetaan rajattu kirjasto: lista muuttuu eksplisiittiseksi.
        assert_eq!(uusi_lista("adult", &[], "x", true, Some(&oletus), &kaikki), Some(s(&["a", "b", "x"])));
        // Jo näkyvä: ei muutosta.
        assert_eq!(uusi_lista("adult", &[], "a", true, Some(&oletus), &kaikki), None);
        // Viimeinen pois aikuiselta: none, ei tyhjä (= kaikki).
        assert_eq!(uusi_lista("adult", &s(&["a"]), "a", false, None, &kaikki), Some(s(&[EI_MITAAN])));
        // Lapsi: tyhjä on tyhjä.
        assert_eq!(uusi_lista("child", &s(&["a"]), "a", false, None, &kaikki), Some(vec![]));
        assert_eq!(uusi_lista("child", &[], "a", true, None, &kaikki), Some(s(&["a"])));
        // none-listaan lisäys.
        assert_eq!(uusi_lista("adult", &s(&[EI_MITAAN]), "b", true, None, &kaikki), Some(s(&["b"])));
    }

    #[test]
    fn kansiot_paallekkain() {
        let f = vec![json!({ "ItemId": "1", "Name": "Elokuvat", "Locations": ["/media/elokuvat/"] })];
        assert_eq!(kansio_kaytossa(&f, "/media/elokuvat", None), Some("Elokuvat"));
        assert_eq!(kansio_kaytossa(&f, "/media/elokuvat/lapset", None), Some("Elokuvat"));
        assert_eq!(kansio_kaytossa(&f, "/media", None), Some("Elokuvat"));
        assert_eq!(kansio_kaytossa(&f, "/media/elokuvat2", None), None);
        assert_eq!(kansio_kaytossa(&f, "/media/elokuvat", Some("1")), None);
    }
}
