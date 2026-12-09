//! TV-sovelluksen automaattinen päivitys (beta.25, 1.11.2026).
//!
//! Päätös 1.11.2026: televisiot päivittävät Media TV -sovelluksen itse. Uusi versio menee ensin
//! testitelevisioille (olohuoneen Philips) ja muille vasta, kun ylläpitäjä julkaisee sen
//! (Asetukset → Televisiot → Julkaise kaikille). Android ei salli paluuta vanhempaan versioon,
//! joten virheellistä versiota ei saa levitä kaikkiin paikkoihin kerralla.
//!
//! Jakelukansio (`DEPLEX_TV_JAKELU`, vain luku) sisältää `media-tv.apk` ja `media-tv.json`
//! (`versionCode`, `versionName`, `sha256`). Ydin laskee tiivisteen itse ja hylkää paketin, jos se
//! ei täsmää. Uuden version julkaisu = tiedostot kansioon; ytimen päivitystä ei tarvita.
//!
//! Tila tietokannan `kv`-taulussa (avain `tv_jakelu`): vakaa versio, testitelevisiot, pysäytys.
//! Televisioiden ilmoittamat versiot pidetään muistissa (uudelleenkäynnistys nollaa).
//!
//! beta.57 (päätös 10.11.2026): sama jakelu Media-puhelinsovellukselle ([`Laji::Mobiili`]): samassa kansiossa
//! `media-mobiili.apk` ja `media-mobiili.json`, tila avaimella `mobiili_jakelu`. Laite kysyy samoista
//! osoitteista; sovellustunniste (`MediaMobiili/` vs `MediaTV/`) ratkaisee, kumpi paketti tarjotaan.
//! Ylläpidon osoitteet ottavat `?laji=mobiili`.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Mutex,
    time::{Duration, SystemTime},
};

use axum::{
    Json,
    body::Body,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    auth::session::{AdminAuth, Auth},
    crypto, db,
    error::{AppError, AppResult},
    state::AppState,
    toiveet::require_owner,
};

/// Jaettava sovellus.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Laji {
    #[default]
    Tv,
    Mobiili,
}

impl Laji {
    fn kv(self) -> &'static str {
        match self {
            Laji::Tv => "tv_jakelu",
            Laji::Mobiili => "mobiili_jakelu",
        }
    }
    fn apk(self) -> &'static str {
        match self {
            Laji::Tv => "media-tv.apk",
            Laji::Mobiili => "media-mobiili.apk",
        }
    }
    fn manifest(self) -> &'static str {
        match self {
            Laji::Tv => "media-tv.json",
            Laji::Mobiili => "media-mobiili.json",
        }
    }
    pub fn ua_prefix(self) -> &'static str {
        match self {
            Laji::Tv => "MediaTV/",
            Laji::Mobiili => "MediaMobiili/",
        }
    }
    /// Pyytävän sovelluksen laji tunnisteesta (oletus televisio, kuten ennen beta.57:ää).
    pub fn from_headers(headers: &HeaderMap) -> Self {
        let ua = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("");
        if ua.starts_with(Laji::Mobiili.ua_prefix()) { Laji::Mobiili } else { Laji::Tv }
    }
}
const APK_MAX: u64 = 200 * 1024 * 1024;

#[derive(Clone, Serialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Paketti {
    pub version_code: i64,
    pub version_name: String,
    pub sha256: String,
    pub koko: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    version_code: i64,
    version_name: String,
    sha256: String,
}

#[derive(Clone)]
struct Raportti {
    version_code: Option<i64>,
    version_name: Option<String>,
    nahty: OffsetDateTime,
}

/// Paketin välimuisti: avain = (apk:n koko ja muutosaika, manifestin muutosaika).
type Avain = (u64, SystemTime, SystemTime);

pub struct Jakelu {
    laji: Laji,
    dir: Option<PathBuf>,
    cache: Mutex<Option<(Avain, Option<Paketti>)>>,
    versiot: Mutex<HashMap<Uuid, Raportti>>,
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Tila {
    /// Kaikille jaettava versio (versionCode). `None` = vain testitelevisiot saavat päivityksiä.
    pub vakaa: Option<i64>,
    pub testilaitteet: Vec<Uuid>,
    pub pysaytetty: bool,
}

impl Tila {
    /// Tarjotaanko pakettia tälle televisiolle (versiosta riippumatta).
    pub fn sallii(&self, p: &Paketti, laite: Uuid) -> bool {
        !self.pysaytetty && (self.testilaitteet.contains(&laite) || self.vakaa == Some(p.version_code))
    }
}

/// `MediaTV/0.1.0-beta.22 (Android 12; TPM191E)` → `0.1.0-beta.22` (myös `MediaMobiili/…`).
pub fn version_from_ua(ua: &str) -> Option<String> {
    let rest = ua.strip_prefix("MediaTV/").or_else(|| ua.strip_prefix("MediaMobiili/"))?;
    let v: String = rest.chars().take_while(|c| !c.is_whitespace()).take(40).collect();
    (!v.is_empty()).then_some(v)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn rfc3339(t: OffsetDateTime) -> Option<String> {
    t.format(&time::format_description::well_known::Rfc3339).ok()
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Jakelu {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self::lajille(Laji::Tv, dir)
    }

    pub fn lajille(laji: Laji, dir: Option<PathBuf>) -> Self {
        Self { laji, dir, cache: Mutex::new(None), versiot: Mutex::new(HashMap::new()) }
    }

    fn apk_path(&self) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(self.laji.apk()))
    }

    /// Jaossa oleva paketti, jos kansio, manifesti ja tiiviste ovat kunnossa.
    pub async fn paketti(&self) -> Option<Paketti> {
        let dir = self.dir.clone()?;
        let apk = tokio::fs::metadata(dir.join(self.laji.apk())).await.ok()?;
        let man = tokio::fs::metadata(dir.join(self.laji.manifest())).await.ok()?;
        let avain: Avain = (apk.len(), apk.modified().ok()?, man.modified().ok()?);
        if let Some((k, p)) = self.cache.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            if *k == avain {
                return p.clone();
            }
        }
        let p = Self::lataa(self.laji, dir, apk.len()).await;
        *self.cache.lock().unwrap_or_else(|e| e.into_inner()) = Some((avain, p.clone()));
        p
    }

    async fn lataa(laji: Laji, dir: PathBuf, koko: u64) -> Option<Paketti> {
        let raw = tokio::fs::read(dir.join(laji.manifest())).await.ok()?;
        let m: Manifest = match serde_json::from_slice(&raw) {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!(laji = ?laji, virhe = %e, "TV-jakelu: manifestia ei voi lukea");
                return None;
            }
        };
        if koko == 0 || koko > APK_MAX || m.version_code <= 0 || !is_hex64(&m.sha256) {
            tracing::warn!(laji = ?laji, koko, versio = m.version_code, "TV-jakelu: paketti hylätty (koko, versio tai tiiviste)");
            return None;
        }
        let path = dir.join(laji.apk());
        let laskettu = tokio::task::spawn_blocking(move || std::fs::read(path).map(|b| hex(&crypto::sha256(&b))))
            .await
            .ok()?
            .ok()?;
        if !laskettu.eq_ignore_ascii_case(&m.sha256) {
            tracing::warn!(laji = ?laji, versio = %m.version_name, "TV-jakelu: tiiviste ei täsmää, pakettia ei jaeta");
            return None;
        }
        tracing::info!(laji = ?laji, versio = %m.version_name, koodi = m.version_code, koko, "TV-jakelu: paketti jaossa");
        Some(Paketti { version_code: m.version_code, version_name: m.version_name, sha256: laskettu.to_lowercase(), koko })
    }

    /// Television ilmoittama versio (päivitystarkistus ja komentokysely).
    pub fn raportoi(&self, laite: Uuid, version_code: Option<i64>, version_name: Option<String>) {
        let mut m = self.versiot.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() > 1024 {
            m.retain(|_, r| OffsetDateTime::now_utc() - r.nahty < time::Duration::days(30));
        }
        let e = m.entry(laite).or_insert(Raportti { version_code: None, version_name: None, nahty: OffsetDateTime::now_utc() });
        e.nahty = OffsetDateTime::now_utc();
        if version_code.is_some() {
            e.version_code = version_code;
        }
        if version_name.is_some() {
            e.version_name = version_name;
        }
    }

    fn raportti(&self, laite: Uuid) -> Option<Raportti> {
        self.versiot.lock().unwrap_or_else(|e| e.into_inner()).get(&laite).cloned()
    }
}

/// beta.34 (pyyntö 2.11.2026: "philips ei päivittynyt"): onko televisiolle tarjolla uudempi versio.
/// Komentokanavan avautuessa televisio kehotetaan tarkistamaan heti eikä vasta 6 tunnin päästä.
pub async fn tarjolla(state: &AppState, laite: Uuid) -> bool {
    let Some(p) = state.tv_jakelu.paketti().await else { return false };
    let Ok(tila) = lue_tila(state, Laji::Tv).await else { return false };
    if !tila.sallii(&p, laite) {
        return false;
    }
    match state.tv_jakelu.raportti(laite) {
        Some(Raportti { version_code: Some(c), .. }) => c < p.version_code,
        Some(Raportti { version_name: Some(n), .. }) => n != p.version_name,
        _ => false,
    }
}

pub fn jakelu(state: &AppState, laji: Laji) -> &Jakelu {
    match laji {
        Laji::Tv => &state.tv_jakelu,
        Laji::Mobiili => &state.mobiili_jakelu,
    }
}

pub async fn lue_tila(state: &AppState, laji: Laji) -> AppResult<Tila> {
    let v: Option<Value> = sqlx::query_scalar("select value from kv where key = $1").bind(laji.kv()).fetch_optional(&state.db).await?;
    Ok(v.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default())
}

async fn tallenna_tila(state: &AppState, laji: Laji, t: &Tila) -> AppResult<()> {
    sqlx::query("insert into kv (key, value, updated_at) values ($1, $2, now()) on conflict (key) do update set value = excluded.value, updated_at = now()")
        .bind(laji.kv())
        .bind(serde_json::to_value(t).map_err(|e| AppError::Internal(e.into()))?)
        .execute(&state.db)
        .await?;
    Ok(())
}

fn no_store(status: StatusCode, body: Value) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

fn ua_version(headers: &HeaderMap) -> Option<String> {
    headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).and_then(version_from_ua)
}

fn require_device(auth: &Auth) -> AppResult<()> {
    if !auth.is_device() {
        return Err(AppError::Forbidden("päivitykset vain television sovellukselle"));
    }
    Ok(())
}

// ------------------------------------------------------------------ televisio

#[derive(Deserialize)]
pub struct TarkistusQuery {
    versio: Option<i64>,
}

/// `GET /api/laite/paivitys?versio=<versionCode>`: onko tälle televisiolle uudempaa versiota.
pub async fn tarkista(
    State(state): State<AppState>,
    auth: Auth,
    headers: HeaderMap,
    Query(q): Query<TarkistusQuery>,
) -> AppResult<Response> {
    require_device(&auth)?;
    let laite = auth.session.id;
    let laji = Laji::from_headers(&headers);
    let j = jakelu(&state, laji);
    j.raportoi(laite, q.versio.filter(|v| *v > 0), ua_version(&headers));
    paivita_ua(&state, laite, &headers).await;
    let tila = lue_tila(&state, laji).await?;
    let paivitys = match (j.paketti().await, q.versio) {
        (Some(p), Some(nyt)) if p.version_code > nyt && tila.sallii(&p, laite) => Some(p),
        _ => None,
    };
    if let Some(p) = &paivitys {
        tracing::info!(laji = ?laji, laite = %laite, nyt = ?q.versio, tarjolla = p.version_code, "TV-jakelu: päivitys tarjolla");
    }
    Ok(no_store(
        StatusCode::OK,
        json!({
            "paivitys": paivitys.map(|p| json!({
                "versionCode": p.version_code,
                "versionName": p.version_name,
                "koko": p.koko,
                "sha256": p.sha256,
                "osoite": "/api/laite/paivitys/apk",
            })),
            "tarkistaUudelleen": 6 * 3600,
        }),
    ))
}

/// beta.54: television nykyinen tunniste istunnolle (`session.user_agent` tallentui aiemmin vain
/// liitettäessä, joten kioskin versiotarkistus ja laitelista näkivät liittämishetken version).
/// Vain `MediaTV/`-alkuinen, enintään 300 merkkiä ja muuttunut. Virhe ei estä vastausta.
async fn paivita_ua(state: &AppState, laite: Uuid, headers: &HeaderMap) {
    let Some(ua) = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()) else { return };
    if !(ua.starts_with("MediaTV/") || ua.starts_with("MediaMobiili/")) || ua.chars().count() > 300 {
        return;
    }
    match sqlx::query("update session set user_agent = $2 where id = $1 and kind = 'laite' and user_agent is distinct from $2")
        .bind(laite)
        .bind(ua)
        .execute(&state.db)
        .await
    {
        Ok(r) if r.rows_affected() > 0 => tracing::info!(laite = %laite, ua = %ua, "TV-jakelu: television versiotieto päivitetty"),
        Ok(_) => {}
        Err(e) => tracing::warn!(laite = %laite, virhe = %e, "TV-jakelu: versiotiedon päivitys epäonnistui"),
    }
}

/// `GET /api/laite/paivitys/apk`: asennustiedosto, jos se on tälle televisiolle sallittu.
pub async fn lataa(State(state): State<AppState>, auth: Auth, headers: HeaderMap) -> AppResult<Response> {
    require_device(&auth)?;
    let laite = auth.session.id;
    let laji = Laji::from_headers(&headers);
    let j = jakelu(&state, laji);
    let Some(p) = j.paketti().await else { return Err(AppError::NotFound) };
    if !lue_tila(&state, laji).await?.sallii(&p, laite) {
        return Err(AppError::Forbidden("versio ei ole jaossa tälle laitteelle"));
    }
    let path = j.apk_path().ok_or(AppError::NotFound)?;
    let file = tokio::fs::File::open(&path).await.map_err(|_| AppError::NotFound)?;
    tracing::info!(laji = ?laji, laite = %laite, versio = %p.version_name, "TV-jakelu: asennustiedosto ladataan");
    let stream = tokio_util::io::ReaderStream::new(file);
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/vnd.android.package-archive".to_string()),
            (header::CONTENT_LENGTH, p.koko.to_string()),
            (header::CACHE_CONTROL, "no-store".to_string()),
            (header::HeaderName::from_static("x-media-tv-sha256"), p.sha256.clone()),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}

// ------------------------------------------------------------------ ensiasennus (selain, beta.60)

/// beta.60 (päätös 10.11.2026, valinta B): puhelinsovelluksen ensiasennus selaimesta. Kirjautunut tili saa
/// jakelukansion puhelinpaketin (sama tiedosto, jonka sovellus saa päivityksenä), ellei jakelua ole pysäytetty.
/// Laiteistunnoille (TV, puhelinsovellus) ei: ne käyttävät `/api/laite/paivitys`.
async fn ensiasennus(state: &AppState, auth: &Auth) -> AppResult<Option<Paketti>> {
    if auth.is_device() {
        return Err(AppError::Forbidden("ensiasennus vain selaimesta"));
    }
    let Some(p) = jakelu(state, Laji::Mobiili).paketti().await else { return Ok(None) };
    Ok(if lue_tila(state, Laji::Mobiili).await?.pysaytetty { None } else { Some(p) })
}

/// `GET /api/me/mobiilisovellus`: onko puhelinsovellus ladattavissa (versio ja koko).
pub async fn me_mobiili(State(state): State<AppState>, auth: Auth) -> AppResult<Response> {
    let p = ensiasennus(&state, &auth).await?;
    Ok(no_store(
        StatusCode::OK,
        json!({ "sovellus": p.map(|p| json!({
            "versionName": p.version_name, "koko": p.koko, "sha256": p.sha256, "osoite": "/api/me/mobiilisovellus/apk",
        })) }),
    ))
}

/// `GET /api/me/mobiilisovellus/apk`: asennustiedosto selaimen latauksena.
pub async fn me_mobiili_apk(State(state): State<AppState>, auth: Auth) -> AppResult<Response> {
    let Some(p) = ensiasennus(&state, &auth).await? else { return Err(AppError::NotFound) };
    let j = jakelu(&state, Laji::Mobiili);
    let path = j.apk_path().ok_or(AppError::NotFound)?;
    let file = tokio::fs::File::open(&path).await.map_err(|_| AppError::NotFound)?;
    tracing::info!(tili = %auth.account.id, versio = %p.version_name, "Puhelinsovellus: ensiasennus ladataan selaimesta");
    // Tiedostonimessä vain versiosta turvalliset merkit.
    let versio: String = p.version_name.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')).collect();
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/vnd.android.package-archive".to_string()),
            (header::CONTENT_LENGTH, p.koko.to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"media-{versio}.apk\"")),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        Body::from_stream(tokio_util::io::ReaderStream::new(file)),
    )
        .into_response())
}

// ------------------------------------------------------------------ ylläpito (selain)

/// `GET /api/admin/tv`: jaossa oleva paketti, jakelun tila ja kaikkien tilien televisiot versioineen.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct LajiQuery {
    laji: Laji,
}

/// beta.57: `?laji=mobiili` = puhelinsovellus (laitteet, joiden tunniste on `MediaMobiili/…`); oletus televisiot
/// (kaikki muut laitteet, kuten ennen).
pub async fn admin_tila(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Query(q): Query<LajiQuery>) -> AppResult<Response> {
    require_owner(&auth)?;
    let laji = q.laji;
    let j = jakelu(&state, laji);
    let tila = lue_tila(&state, laji).await?;
    let paketti = j.paketti().await;
    let rows = sqlx::query(
        r#"select s.id, coalesce(s.device_name, 'Televisio') as nimi, a.display_name as tili, s.user_agent,
                  s.created_at, s.last_seen_at
             from session s join account a on a.id = s.account_id
            where s.kind = 'laite' and s.expires_at > now()
              and (coalesce(s.user_agent, '') like 'MediaMobiili/%') = $1
            order by s.created_at"#,
    )
    .bind(laji == Laji::Mobiili)
    .fetch_all(&state.db)
    .await?;
    let mut laitteet = Vec::with_capacity(rows.len());
    for r in rows {
        let id: Uuid = r.try_get("id")?;
        let ua: Option<String> = r.try_get("user_agent")?;
        let rap = j.raportti(id);
        let versio = rap.as_ref().and_then(|x| x.version_name.clone()).or_else(|| ua.as_deref().and_then(version_from_ua));
        let koodi = rap.as_ref().and_then(|x| x.version_code);
        let ajan_tasalla = match (&paketti, koodi) {
            (Some(p), Some(k)) => Some(k >= p.version_code),
            _ => None,
        };
        laitteet.push(json!({
            "id": id,
            "nimi": r.try_get::<String, _>("nimi")?,
            "tili": r.try_get::<String, _>("tili")?,
            "versio": versio,
            "versionCode": koodi,
            "automaattinen": koodi.is_some(),
            "ajanTasalla": ajan_tasalla,
            "versioIlmoitettu": rap.as_ref().and_then(|x| rfc3339(x.nahty)),
            "nahty": r.try_get::<OffsetDateTime, _>("last_seen_at").ok().and_then(rfc3339),
            "testi": tila.testilaitteet.contains(&id),
        }));
    }
    Ok(no_store(
        StatusCode::OK,
        json!({
            "paketti": paketti,
            "jakelu": j.dir.is_some(),
            "vakaa": tila.vakaa,
            "pysaytetty": tila.pysaytetty,
            "laitteet": laitteet,
        }),
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct JulkaiseReq {
    version_code: i64,
}

/// `POST /api/admin/tv/julkaise`: jaossa oleva versio kaikille televisioille.
pub async fn admin_julkaise(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Query(q): Query<LajiQuery>,
    Json(req): Json<JulkaiseReq>,
) -> AppResult<Response> {
    require_owner(&auth)?;
    let laji = q.laji;
    let Some(p) = jakelu(&state, laji).paketti().await else { return Err(AppError::Conflict("jakelukansiossa ei ole kelvollista pakettia")) };
    if p.version_code != req.version_code {
        return Err(AppError::Conflict("jaossa on eri versio kuin pyydetty"));
    }
    let mut t = lue_tila(&state, laji).await?;
    t.vakaa = Some(p.version_code);
    t.pysaytetty = false;
    tallenna_tila(&state, laji, &t).await?;
    let ev = if laji == Laji::Mobiili { "mobiili_julkaisu" } else { "tv_julkaisu" };
    db::audit(&state.db, Some(auth.account.id), auth.profile.as_ref().map(|x| x.id), ev, json!({ "versio": p.version_name, "koodi": p.version_code })).await;
    tracing::info!(laji = ?laji, versio = %p.version_name, "TV-jakelu: julkaistu kaikille");
    if laji == Laji::Tv {
        crate::etatoisto::kehota_paivitykseen(&state, None);
    }
    Ok(no_store(StatusCode::OK, json!({ "ok": true, "vakaa": t.vakaa })))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct PysaytaReq {
    pysaytetty: bool,
}

/// `POST /api/admin/tv/pysayta`: jakelu pois tai takaisin päälle (myös testitelevisioilta).
pub async fn admin_pysayta(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Query(q): Query<LajiQuery>,
    Json(req): Json<PysaytaReq>,
) -> AppResult<Response> {
    require_owner(&auth)?;
    let laji = q.laji;
    let mut t = lue_tila(&state, laji).await?;
    t.pysaytetty = req.pysaytetty;
    tallenna_tila(&state, laji, &t).await?;
    let ev = if laji == Laji::Mobiili { "mobiili_jakelu_pysaytys" } else { "tv_jakelu_pysaytys" };
    db::audit(&state.db, Some(auth.account.id), auth.profile.as_ref().map(|x| x.id), ev, json!({ "pysaytetty": req.pysaytetty })).await;
    tracing::info!(pysaytetty = req.pysaytetty, "TV-jakelu: tila muuttui");
    Ok(no_store(StatusCode::OK, json!({ "ok": true, "pysaytetty": t.pysaytetty })))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct TestilaiteReq {
    laite: Uuid,
    testi: bool,
}

/// `POST /api/admin/tv/testilaite`: televisio saa uudet versiot ennen muita.
pub async fn admin_testilaite(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Query(q): Query<LajiQuery>,
    Json(req): Json<TestilaiteReq>,
) -> AppResult<Response> {
    require_owner(&auth)?;
    let laji = q.laji;
    let on: Option<bool> = sqlx::query_scalar("select true from session where id = $1 and kind = 'laite' and expires_at > now()")
        .bind(req.laite)
        .fetch_optional(&state.db)
        .await?;
    if on.is_none() && req.testi {
        return Err(AppError::NotFound);
    }
    let mut t = lue_tila(&state, laji).await?;
    t.testilaitteet.retain(|x| *x != req.laite);
    if req.testi {
        t.testilaitteet.push(req.laite);
    }
    tallenna_tila(&state, laji, &t).await?;
    let ev = if laji == Laji::Mobiili { "mobiili_testilaite" } else { "tv_testilaite" };
    db::audit(&state.db, Some(auth.account.id), auth.profile.as_ref().map(|x| x.id), ev, json!({ "laite": req.laite, "testi": req.testi })).await;
    if req.testi && laji == Laji::Tv {
        crate::etatoisto::kehota_paivitykseen(&state, Some(req.laite));
    }
    Ok(no_store(StatusCode::OK, json!({ "ok": true, "testilaitteet": t.testilaitteet })))
}

/// Taustatehtävä: poistaa testilistalta televisiot, joiden istunto on päättynyt (kerran tunnissa).
pub async fn run(state: AppState) {
    loop {
        tokio::time::sleep(Duration::from_secs(3600)).await;
        for laji in [Laji::Tv, Laji::Mobiili] {
            siivoa_testilaitteet(&state, laji).await;
        }
    }
}

async fn siivoa_testilaitteet(state: &AppState, laji: Laji) {
    {
        let Ok(mut t) = lue_tila(state, laji).await else { return };
        if t.testilaitteet.is_empty() {
            return;
        }
        let elossa: Vec<Uuid> = sqlx::query_scalar("select id from session where kind = 'laite' and expires_at > now() and id = any($1)")
            .bind(&t.testilaitteet)
            .fetch_all(&state.db)
            .await
            .unwrap_or_default();
        if elossa.len() != t.testilaitteet.len() {
            t.testilaitteet.retain(|x| elossa.contains(x));
            let _ = tallenna_tila(state, laji, &t).await;
            tracing::info!(laji = ?laji, jaljella = t.testilaitteet.len(), "TV-jakelu: päättyneet testilaitteet poistettu");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(vc: i64) -> Paketti {
        Paketti { version_code: vc, version_name: format!("v{vc}"), sha256: "0".repeat(64), koko: 1 }
    }

    #[test]
    fn ua_versio() {
        assert_eq!(version_from_ua("MediaTV/0.1.0-beta.22 (Android 12; TPM191E)").as_deref(), Some("0.1.0-beta.22"));
        assert_eq!(version_from_ua("Mozilla/5.0"), None);
        assert_eq!(version_from_ua("MediaTV/"), None);
        assert_eq!(version_from_ua("MediaMobiili/0.1.0-alpha.5 (Android 14; Pixel)").as_deref(), Some("0.1.0-alpha.5"));
    }

    #[test]
    fn jakelusaannot() {
        let tv = Uuid::new_v4();
        let muu = Uuid::new_v4();
        let mut t = Tila { vakaa: None, testilaitteet: vec![tv], pysaytetty: false };
        assert!(t.sallii(&p(12), tv), "testitelevisio saa uuden version heti");
        assert!(!t.sallii(&p(12), muu), "muut vasta julkaisun jälkeen");
        t.vakaa = Some(12);
        assert!(t.sallii(&p(12), muu));
        assert!(!t.sallii(&p(13), muu), "uudempi paketti ei ole julkaistu");
        assert!(t.sallii(&p(13), tv));
        t.pysaytetty = true;
        assert!(!t.sallii(&p(13), tv), "pysäytys koskee myös testitelevisioita");
        assert!(!t.sallii(&p(12), muu));
    }

    #[test]
    fn tila_oletus_ja_json() {
        let t: Tila = serde_json::from_value(json!({})).unwrap();
        assert_eq!(t, Tila::default());
        let u: Tila = serde_json::from_value(json!({"vakaa": 12, "testilaitteet": [], "pysaytetty": false, "tuntematon": 1})).unwrap();
        assert_eq!(u.vakaa, Some(12));
    }

    #[tokio::test]
    async fn paketti_ja_tiiviste() {
        let d = std::env::temp_dir().join(format!("tvjakelu-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        let j = Jakelu::new(Some(d.clone()));
        assert_eq!(j.paketti().await, None, "tyhjä kansio");
        std::fs::write(d.join(Laji::Tv.apk()), b"apk-sisalto").unwrap();
        let h = hex(&crypto::sha256(b"apk-sisalto"));
        std::fs::write(d.join(Laji::Tv.manifest()), format!(r#"{{"versionCode":12,"versionName":"0.1.0-beta.23","sha256":"{h}"}}"#)).unwrap();
        let pk = j.paketti().await.expect("paketti");
        assert_eq!((pk.version_code, pk.koko), (12, 11));
        std::thread::sleep(std::time::Duration::from_millis(1100));
        std::fs::write(d.join(Laji::Tv.manifest()), format!(r#"{{"versionCode":12,"versionName":"x","sha256":"{}"}}"#, "a".repeat(64))).unwrap();
        assert_eq!(j.paketti().await, None, "väärä tiiviste hylätään");
        assert_eq!(Jakelu::new(None).paketti().await, None);
        std::fs::remove_dir_all(d).ok();
    }
}
