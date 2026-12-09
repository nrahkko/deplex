//! Omat arviot (Media 1.4, päätös 3.12.2026, suunnitelma 4.4): peukku alas, peukku ylös tai kaksi peukkua
//! ("rakastin") elokuvalle tai sarjalle. Oma lista (♡) pysyy ennallaan.
//!
//! - **Vain profiilille itselleen.** Arvio näkyy profiilin omalla kohteen sivulla ja vaikuttaa vain sen omiin
//!   suosituksiin (`suositukset`). Ylläpito ei näe arvioita, ja ne poistuvat profiilin mukana (`on delete cascade`).
//! - **Ei lokiin.** Rajapinnan polussa ei ole kohteen tunnistetta (`PUT /api/me/arvio`, tunniste rungossa), joten
//!   pyyntölokiin jää vain `PUT /api/me/arvio`. Arvioita ei kirjoiteta tapahtumalokiin eikä Jellyfiniin.
//! - **Teos, ei tiedosto.** Saman elokuvan versiot jakavat arvion (`avain`, sama kuin uutuuksissa: TMDb, TVDB tai
//!   IMDb). Uusi arvio korvaa teoksen muiden versioiden arviot.

use axum::{Json, extract::State};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{
    auth::session::Viewer,
    error::{AppError, AppResult},
    media::{self, check_id},
    state::AppState,
    versiot::norm,
};

/// Arvon merkitys: -1 = peukku alas, 1 = peukku ylös, 2 = rakastin.
pub fn kelpaa(arvo: i16) -> bool {
    matches!(arvo, -1 | 1 | 2)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct ArvioBody {
    item_id: String,
    /// -1, 1 tai 2; `null` poistaa arvion.
    arvo: Option<i16>,
}

/// Jellyfinin tyyppi → arvion laji. Vain elokuvat ja sarjat arvioidaan.
fn laji_of(tyyppi: Option<&str>) -> Option<&'static str> {
    match tyyppi? {
        "Movie" => Some("elokuva"),
        "Series" => Some("sarja"),
        _ => None,
    }
}

/// `PUT /api/me/arvio`: `{ "itemId": "…", "arvo": 2 }` tai `{ "itemId": "…", "arvo": null }`.
pub async fn aseta(State(state): State<AppState>, v: Viewer, Json(b): Json<ArvioBody>) -> AppResult<Json<Value>> {
    check_id(&b.item_id)?;
    if v.etatoisto.is_some() {
        return Err(AppError::Forbidden("etätoisto ei arvioi"));
    }
    if let Some(a) = b.arvo
        && !kelpaa(a)
    {
        return Err(AppError::BadRequest("arvo -1, 1 tai 2".into()));
    }
    let id = norm(&b.item_id);
    // Kohde profiilin omalla tunnuksella: näkyykö se profiilille (kirjastot, ikärajat) ja mikä se on.
    let i = media::call(&state, &v, Method::GET, &format!("/Items/{id}"), &[media::uid(&v), ("fields", "ProviderIds".into())], None).await?;
    let Some(laji) = laji_of(i["Type"].as_str()) else {
        return Err(AppError::BadRequest("arvioida voi elokuvan tai sarjan".into()));
    };
    let avain = crate::uutuudet::avain(&i);
    let mut tx = state.db.begin().await?;
    match b.arvo {
        Some(arvo) => {
            if let Some(k) = &avain {
                // Yksi arvio teosta kohden: saman teoksen muiden versioiden arviot pois.
                sqlx::query("delete from arvio where profile_id = $1 and avain = $2 and item_id <> $3")
                    .bind(v.profile.id)
                    .bind(k)
                    .bind(&id)
                    .execute(&mut *tx)
                    .await?;
            }
            sqlx::query(
                "insert into arvio (profile_id, item_id, avain, laji, arvo) values ($1, $2, $3, $4, $5)
                 on conflict (profile_id, item_id) do update set avain = excluded.avain, laji = excluded.laji,
                                                                 arvo = excluded.arvo, aika = now()",
            )
            .bind(v.profile.id)
            .bind(&id)
            .bind(&avain)
            .bind(laji)
            .bind(arvo)
            .execute(&mut *tx)
            .await?;
        }
        None => {
            sqlx::query("delete from arvio where profile_id = $1 and (item_id = $2 or (avain is not null and avain = $3))")
                .bind(v.profile.id)
                .bind(&id)
                .bind(&avain)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    crate::suositukset::unohda(v.profile.id);
    Ok(Json(json!({ "itemId": id, "arvo": b.arvo })))
}

/// Profiilin arvio kohteesta (kohteen sivu): sama tiedosto tai saman teoksen toinen versio. Virhe = ei arviota.
pub async fn oma(db: &PgPool, profile: Uuid, item_id: &str, avain: Option<&str>) -> Option<i16> {
    sqlx::query_scalar(
        "select arvo from arvio where profile_id = $1 and (item_id = $2 or (avain is not null and avain = $3))
          order by (item_id = $2) desc, aika desc limit 1",
    )
    .bind(profile)
    .bind(norm(item_id))
    .bind(avain)
    .fetch_optional(db)
    .await
    .ok()
    .flatten()
}

/// Profiilin arvio suosituksia varten.
#[derive(Debug, Clone)]
pub struct Arvio {
    pub item_id: String,
    pub avain: Option<String>,
    pub arvo: i16,
}

/// Kaikki profiilin arviot, uusin ensin.
pub async fn kaikki(db: &PgPool, profile: Uuid) -> sqlx::Result<Vec<Arvio>> {
    Ok(sqlx::query("select item_id, avain, arvo from arvio where profile_id = $1 order by aika desc")
        .bind(profile)
        .fetch_all(db)
        .await?
        .iter()
        .map(|r| Arvio { item_id: r.get("item_id"), avain: r.get("avain"), arvo: r.get("arvo") })
        .collect())
}

/// Arvioiden määrä (yksityisyysasetukset).
pub async fn maara(db: &PgPool, profile: Uuid) -> sqlx::Result<i64> {
    sqlx::query_scalar("select count(*) from arvio where profile_id = $1").bind(profile).fetch_one(db).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arvot() {
        assert!(kelpaa(-1) && kelpaa(1) && kelpaa(2));
        assert!(!kelpaa(0) && !kelpaa(3) && !kelpaa(-2));
        assert_eq!(laji_of(Some("Movie")), Some("elokuva"));
        assert_eq!(laji_of(Some("Series")), Some("sarja"));
        assert_eq!(laji_of(Some("Episode")), None);
        assert_eq!(laji_of(None), None);
    }
}
