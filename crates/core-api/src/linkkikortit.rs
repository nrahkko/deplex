//! 0.36.0 (Niila 15.12.2026): linkkikorttien lisääminen ja muokkaaminen ylläpidossa — kuka saa käyttää, kuvake,
//! väri, kuvaus, vain kotiverkossa. Kortit näkyvät etusivun Palvelut-osiossa ja yläpalkin sovellusvalikossa samoin
//! kuin ympäristön `DEPLEX_MODULES`-kortit (jotka pysyvät ympäristössä ja näkyvät ylläpidossa lukittuina).
//!
//! Näkyvyys on käyttöliittymän rajaus, ei pääsynhallinta: linkin takana oleva palvelu tarkistaa kirjautumisen itse.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use time::OffsetDateTime;
use url::Url;
use uuid::Uuid;

use crate::{
    auth::session::AdminAuth,
    config::{ModuleSpec, Visibility},
    error::{AppError, AppResult},
    state::AppState,
};

/// Kuvakkeet, joita kortille voi valita (Icon.svelte:n nimiä).
pub const KUVAKKEET: &[&str] = &[
    "grid", "kuvat", "pilvi", "tekoaly", "pelit", "musiikki", "tv", "film", "series", "home", "chart", "users", "matka", "palvelin",
    "kilpi", "lock", "bell", "guide", "record", "live", "download", "heart", "user", "idea",
];

const NAKYVYYDET: &[&str] = &["kaikki", "aikuiset", "paaprofiili", "valitut"];

fn nakyvyys(s: &str) -> Visibility {
    match s {
        "aikuiset" => Visibility::Aikuiset,
        "paaprofiili" => Visibility::Paaprofiili,
        "valitut" => Visibility::Valitut,
        _ => Visibility::Kaikki,
    }
}

struct Kortti {
    id: Uuid,
    nimi: String,
    osoite: String,
    terveys: Option<String>,
    kuvaus: Option<String>,
    kuvake: String,
    vari: Option<String>,
    nakyvyys: String,
    profiilit: Vec<Uuid>,
    vain_koti: bool,
    poissa_viesti: Option<String>,
    jarjestys: i32,
    muokattu: OffsetDateTime,
}

async fn lue_kaikki(db: &sqlx::PgPool) -> Result<Vec<Kortti>, sqlx::Error> {
    // Poistetut profiilit jäävät pois valinnoista.
    let rivit = sqlx::query(
        r#"select k.id, k.nimi, k.osoite, k.terveys, k.kuvaus, k.kuvake, k.vari, k.nakyvyys,
                  coalesce((select array_agg(p.id) from profile p where p.id = any(k.profiilit)), '{}') as profiilit,
                  k.vain_koti, k.poissa_viesti, k.jarjestys, k.muokattu
             from linkkikortti k order by k.jarjestys, k.luotu"#,
    )
    .fetch_all(db)
    .await?;
    Ok(rivit
        .into_iter()
        .map(|r| Kortti {
            id: r.get("id"),
            nimi: r.get("nimi"),
            osoite: r.get("osoite"),
            terveys: r.get("terveys"),
            kuvaus: r.get("kuvaus"),
            kuvake: r.get("kuvake"),
            vari: r.get("vari"),
            nakyvyys: r.get("nakyvyys"),
            profiilit: r.get("profiilit"),
            vain_koti: r.get("vain_koti"),
            poissa_viesti: r.get("poissa_viesti"),
            jarjestys: r.get("jarjestys"),
            muokattu: r.get("muokattu"),
        })
        .collect())
}

fn spec(k: &Kortti) -> ModuleSpec {
    ModuleSpec {
        id: format!("kortti-{}", k.id.simple()),
        label: k.nimi.clone(),
        public_url: k.osoite.clone(),
        health_url: k.terveys.clone().unwrap_or_default(),
        visibility: nakyvyys(&k.nakyvyys),
        home_only: k.vain_koti,
        away_message: k.poissa_viesti.clone(),
        kind: "linkki".into(),
        key_file: None,
        key: None,
        icon: Some(k.kuvake.clone()),
        color: k.vari.clone(),
        description: k.kuvaus.clone(),
        profiles: k.profiilit.clone(),
        editable: true,
    }
}

/// Kannan kortit liitännäisiksi (jarjestelma::paivita_liitannaiset). Virhe kirjataan; kortit jäävät pois.
pub async fn specit(state: &AppState) -> Vec<ModuleSpec> {
    match lue_kaikki(&state.db).await {
        Ok(k) => k.iter().map(spec).collect(),
        Err(e) => {
            tracing::warn!(virhe = %e, "linkkikortteja ei voitu lukea");
            Vec::new()
        }
    }
}

fn kortti_json(k: &Kortti) -> Value {
    json!({
        "id": k.id, "nimi": k.nimi, "osoite": k.osoite, "terveys": k.terveys, "kuvaus": k.kuvaus, "kuvake": k.kuvake,
        "vari": k.vari, "nakyvyys": k.nakyvyys, "profiilit": k.profiilit, "vainKoti": k.vain_koti,
        "poissaViesti": k.poissa_viesti, "jarjestys": k.jarjestys,
        "muokattu": k.muokattu.format(&time::format_description::well_known::Rfc3339).unwrap_or_default(),
    })
}

/// `GET /api/admin/linkkikortit`: muokattavat kortit, lukitut (ympäristön ja palveluasetusten) kortit, tilat,
/// valittavat kuvakkeet ja profiilit.
pub async fn lista(State(state): State<AppState>, AdminAuth(_a): AdminAuth) -> AppResult<Json<Value>> {
    let kortit = lue_kaikki(&state.db).await.map_err(|e| AppError::Internal(e.into()))?;
    let tilat = state.modules.snapshot().await;
    let tila = |id: &str| tilat.iter().find(|m| m.id == id).map(|m| json!({ "available": m.available, "checkedAt": m.checked_at }));
    let muokattavat: Vec<Value> = kortit
        .iter()
        .map(|k| {
            let mut v = kortti_json(k);
            v["tila"] = tila(&format!("kortti-{}", k.id.simple())).unwrap_or(Value::Null);
            v
        })
        .collect();
    let lukitut: Vec<Value> = tilat
        .iter()
        .filter(|m| !m.editable)
        .map(|m| json!({ "id": m.id, "nimi": m.label, "osoite": m.url, "nakyvyys": m.visibility, "kind": m.kind, "available": m.available }))
        .collect();
    let profiilit = sqlx::query(
        r#"select p.id, p.name, p.kind, a.display_name from profile p join account a on a.id = p.account_id
            order by a.display_name, (p.kind = 'owner') desc, p.created_at"#,
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| AppError::Internal(e.into()))?
    .into_iter()
    .map(|r| json!({ "id": r.get::<Uuid, _>("id"), "nimi": r.get::<String, _>("name"), "laji": r.get::<String, _>("kind"), "tili": r.get::<String, _>("display_name") }))
    .collect::<Vec<_>>();
    Ok(Json(json!({ "kortit": muokattavat, "lukitut": lukitut, "kuvakkeet": KUVAKKEET, "profiilit": profiilit })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Syote {
    nimi: String,
    osoite: String,
    #[serde(default)]
    terveys: Option<String>,
    #[serde(default)]
    kuvaus: Option<String>,
    #[serde(default)]
    kuvake: Option<String>,
    #[serde(default)]
    vari: Option<String>,
    #[serde(default)]
    nakyvyys: Option<String>,
    #[serde(default)]
    profiilit: Vec<Uuid>,
    #[serde(default)]
    vain_koti: bool,
    #[serde(default)]
    poissa_viesti: Option<String>,
}

struct Tarkistettu {
    nimi: String,
    osoite: String,
    terveys: Option<String>,
    kuvaus: Option<String>,
    kuvake: String,
    vari: Option<String>,
    nakyvyys: String,
    profiilit: Vec<Uuid>,
    vain_koti: bool,
    poissa_viesti: Option<String>,
}

fn http_osoite(raw: &str, nimi: &str) -> AppResult<String> {
    let u = Url::parse(raw.trim()).map_err(|_| AppError::BadRequest(format!("{nimi}: virheellinen osoite")))?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        return Err(AppError::BadRequest(format!("{nimi}: http- tai https-osoite")));
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err(AppError::BadRequest(format!("{nimi}: ei tunnuksia osoitteessa")));
    }
    Ok(u.to_string())
}

fn tyhja_pois(s: Option<String>) -> Option<String> {
    s.map(|x| x.trim().to_string()).filter(|x| !x.is_empty())
}

fn tarkista(b: Syote) -> AppResult<Tarkistettu> {
    let nimi = b.nimi.trim().to_string();
    if nimi.is_empty() || nimi.chars().count() > 60 {
        return Err(AppError::BadRequest("nimi: 1–60 merkkiä".into()));
    }
    let osoite = http_osoite(&b.osoite, "osoite")?;
    let terveys = tyhja_pois(b.terveys).map(|t| http_osoite(&t, "terveysosoite")).transpose()?;
    let kuvaus = tyhja_pois(b.kuvaus);
    if kuvaus.as_ref().is_some_and(|k| k.chars().count() > 120) {
        return Err(AppError::BadRequest("kuvaus: enintään 120 merkkiä".into()));
    }
    let kuvake = tyhja_pois(b.kuvake).unwrap_or_else(|| "grid".into());
    if !KUVAKKEET.contains(&kuvake.as_str()) {
        return Err(AppError::BadRequest("tuntematon kuvake".into()));
    }
    let vari = tyhja_pois(b.vari).map(|v| v.to_ascii_lowercase());
    if vari.as_ref().is_some_and(|v| v.len() != 7 || !v.starts_with('#') || !v[1..].bytes().all(|c| c.is_ascii_hexdigit())) {
        return Err(AppError::BadRequest("väri: muodossa #rrggbb".into()));
    }
    let nakyvyys = tyhja_pois(b.nakyvyys).unwrap_or_else(|| "kaikki".into());
    if !NAKYVYYDET.contains(&nakyvyys.as_str()) {
        return Err(AppError::BadRequest("näkyvyys: kaikki, aikuiset, paaprofiili tai valitut".into()));
    }
    let mut profiilit = if nakyvyys == "valitut" { b.profiilit } else { Vec::new() };
    profiilit.sort();
    profiilit.dedup();
    if nakyvyys == "valitut" && profiilit.is_empty() {
        return Err(AppError::BadRequest("valitse vähintään yksi profiili".into()));
    }
    if profiilit.len() > 200 {
        return Err(AppError::BadRequest("liian monta profiilia".into()));
    }
    let poissa_viesti = tyhja_pois(b.poissa_viesti).filter(|_| b.vain_koti);
    if poissa_viesti.as_ref().is_some_and(|k| k.chars().count() > 160) {
        return Err(AppError::BadRequest("viesti kodin ulkopuolelle: enintään 160 merkkiä".into()));
    }
    Ok(Tarkistettu { nimi, osoite, terveys, kuvaus, kuvake, vari, nakyvyys, profiilit, vain_koti: b.vain_koti, poissa_viesti })
}

async fn profiilit_olemassa(db: &sqlx::PgPool, ids: &[Uuid]) -> AppResult<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let n: i64 = sqlx::query_scalar("select count(*) from profile where id = any($1)")
        .bind(ids)
        .fetch_one(db)
        .await
        .map_err(|e| AppError::Internal(e.into()))?;
    if n as usize != ids.len() {
        return Err(AppError::BadRequest("tuntematon profiili".into()));
    }
    Ok(())
}

/// `POST /api/admin/linkkikortit`
/// Kortit päättävät, mitä lapsiprofiilit näkevät, joten muutokset vain ylläpitäjätilin pääprofiililta.
fn vain_paaprofiili(a: &crate::auth::session::Auth) -> AppResult<()> {
    match &a.profile {
        Some(p) if p.is_owner() => Ok(()),
        _ => Err(AppError::Forbidden("linkkikortteja muokataan pääprofiililla")),
    }
}

pub async fn lisaa(State(state): State<AppState>, AdminAuth(a): AdminAuth, Json(b): Json<Syote>) -> AppResult<(StatusCode, Json<Value>)> {
    vain_paaprofiili(&a)?;
    let k = tarkista(b)?;
    profiilit_olemassa(&state.db, &k.profiilit).await?;
    let maara: i64 = sqlx::query_scalar("select count(*) from linkkikortti").fetch_one(&state.db).await.map_err(|e| AppError::Internal(e.into()))?;
    if maara >= 100 {
        return Err(AppError::BadRequest("enintään 100 linkkikorttia".into()));
    }
    let id: Uuid = sqlx::query_scalar(
        r#"insert into linkkikortti (nimi, osoite, terveys, kuvaus, kuvake, vari, nakyvyys, profiilit, vain_koti, poissa_viesti, jarjestys)
           values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, coalesce((select max(jarjestys) + 1 from linkkikortti), 0)) returning id"#,
    )
    .bind(&k.nimi)
    .bind(&k.osoite)
    .bind(&k.terveys)
    .bind(&k.kuvaus)
    .bind(&k.kuvake)
    .bind(&k.vari)
    .bind(&k.nakyvyys)
    .bind(&k.profiilit)
    .bind(k.vain_koti)
    .bind(&k.poissa_viesti)
    .fetch_one(&state.db)
    .await
    .map_err(|e| AppError::Internal(e.into()))?;
    crate::db::audit(&state.db, Some(a.account.id), None, "linkkikortti_lisays", json!({ "id": id, "nimi": k.nimi })).await;
    crate::jarjestelma::paivita_kortit(&state).await;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

/// `PUT /api/admin/linkkikortit/{id}`
pub async fn muuta(State(state): State<AppState>, AdminAuth(a): AdminAuth, Path(id): Path<Uuid>, Json(b): Json<Syote>) -> AppResult<StatusCode> {
    vain_paaprofiili(&a)?;
    let k = tarkista(b)?;
    profiilit_olemassa(&state.db, &k.profiilit).await?;
    let r = sqlx::query(
        r#"update linkkikortti set nimi = $2, osoite = $3, terveys = $4, kuvaus = $5, kuvake = $6, vari = $7, nakyvyys = $8,
                  profiilit = $9, vain_koti = $10, poissa_viesti = $11, muokattu = now() where id = $1"#,
    )
    .bind(id)
    .bind(&k.nimi)
    .bind(&k.osoite)
    .bind(&k.terveys)
    .bind(&k.kuvaus)
    .bind(&k.kuvake)
    .bind(&k.vari)
    .bind(&k.nakyvyys)
    .bind(&k.profiilit)
    .bind(k.vain_koti)
    .bind(&k.poissa_viesti)
    .execute(&state.db)
    .await
    .map_err(|e| AppError::Internal(e.into()))?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    crate::db::audit(&state.db, Some(a.account.id), None, "linkkikortti_muutos", json!({ "id": id, "nimi": k.nimi })).await;
    crate::jarjestelma::paivita_kortit(&state).await;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /api/admin/linkkikortit/{id}`
pub async fn poista(State(state): State<AppState>, AdminAuth(a): AdminAuth, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    vain_paaprofiili(&a)?;
    let nimi: Option<String> = sqlx::query_scalar("delete from linkkikortti where id = $1 returning nimi")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| AppError::Internal(e.into()))?;
    let Some(nimi) = nimi else { return Err(AppError::NotFound) };
    crate::db::audit(&state.db, Some(a.account.id), None, "linkkikortti_poisto", json!({ "id": id, "nimi": nimi })).await;
    crate::jarjestelma::paivita_kortit(&state).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Jarjestys {
    ids: Vec<Uuid>,
}

/// `PUT /api/admin/linkkikortit/jarjestys`: korttien järjestys (kaikki tunnisteet uudessa järjestyksessä).
pub async fn jarjesta(State(state): State<AppState>, AdminAuth(a): AdminAuth, Json(b): Json<Jarjestys>) -> AppResult<StatusCode> {
    vain_paaprofiili(&a)?;
    if b.ids.len() > 100 {
        return Err(AppError::BadRequest("liian monta".into()));
    }
    let mut tx = state.db.begin().await.map_err(|e| AppError::Internal(e.into()))?;
    for (i, id) in b.ids.iter().enumerate() {
        sqlx::query("update linkkikortti set jarjestys = $2 where id = $1")
            .bind(id)
            .bind(i as i32)
            .execute(&mut *tx)
            .await
            .map_err(|e| AppError::Internal(e.into()))?;
    }
    tx.commit().await.map_err(|e| AppError::Internal(e.into()))?;
    crate::jarjestelma::paivita_kortit(&state).await;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn syote(nimi: &str, osoite: &str) -> Syote {
        Syote {
            nimi: nimi.into(),
            osoite: osoite.into(),
            terveys: None,
            kuvaus: None,
            kuvake: None,
            vari: None,
            nakyvyys: None,
            profiilit: Vec::new(),
            vain_koti: false,
            poissa_viesti: Some("ohitetaan".into()),
        }
    }

    #[test]
    fn tarkistus() {
        let k = tarkista(syote(" Home Assistant ", "https://ha.example/")).unwrap();
        assert_eq!(k.nimi, "Home Assistant");
        assert_eq!(k.kuvake, "grid");
        assert_eq!(k.nakyvyys, "kaikki");
        assert!(k.poissa_viesti.is_none(), "viesti vain kotiverkon korteille");
        assert!(tarkista(syote("", "https://x.example")).is_err());
        assert!(tarkista(syote("X", "javascript:alert(1)")).is_err());
        assert!(tarkista(syote("X", "ftp://x.example")).is_err());
        assert!(tarkista(syote("X", "https://user:pw@x.example")).is_err());
        let mut s = syote("X", "http://192.168.1.5:8123");
        s.vari = Some("#A1B2C3".into());
        s.kuvake = Some("pelit".into());
        let k = tarkista(s).unwrap();
        assert_eq!(k.vari.as_deref(), Some("#a1b2c3"));
        let mut s = syote("X", "http://x.example");
        s.vari = Some("red".into());
        assert!(tarkista(s).is_err());
        let mut s = syote("X", "http://x.example");
        s.kuvake = Some("<svg>".into());
        assert!(tarkista(s).is_err());
        let mut s = syote("X", "http://x.example");
        s.nakyvyys = Some("valitut".into());
        assert!(tarkista(s).is_err(), "valitut ilman profiileja");
        let mut s = syote("X", "http://x.example");
        s.nakyvyys = Some("kaikki".into());
        s.profiilit = vec![Uuid::new_v4()];
        assert!(tarkista(s).unwrap().profiilit.is_empty(), "profiilit vain valituille");
    }
}
