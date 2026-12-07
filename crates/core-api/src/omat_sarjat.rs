//! Sarjatallennus omille ja jaetuille kanaville (1.12.0, päätös 7.12.2026: A).
//!
//! Omien kanavien oppaissa (iptv-org) ei yleensä ole sarjatietoa, joten Jellyfinin sarja-ajastus ei toimi niillä.
//! Ydin pitää omaa sääntöä (`oma_sarjasaanto`): kanava + ohjelman nimi. Taustatyö käy säännöt läpi kymmenen
//! minuutin välein ja ajastaa Jellyfiniin jokaisen tulevan samannimisen lähetyksen yksittäisenä tallennuksena
//! (kahdeksan vuorokautta eteenpäin, kuten opas).
//!
//! - **Vain uudet** (oletus): sama jakso (nimi + kuvaus) tallennetaan kerran; uusinnat ohitetaan. Jos oppaassa
//!   ei ole kuvausta, jaksoja ei voi erottaa, ja kaikki lähetykset tallennetaan.
//! - Raja: säännöllä on kerrallaan enintään [`TULEVIA_MAX`] tulevaa ajastusta (FAST-kanavat toistavat samaa
//!   ohjelmaa monta kertaa päivässä).
//! - Sääntö kuuluu sen luoneelle tilille; tilin aikuiset näkevät ja poistavat sen. Poisto peruu säännön
//!   ajastamat tulevat tallennukset (ei muiden tekemiä).

use std::{collections::HashMap, time::Duration};

use reqwest::Method;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

use crate::{
    auth::session::Viewer,
    error::{AppError, AppResult},
    state::AppState,
    tallenne::avain as vertailu,
};

/// Säännön tulevat ajastukset kerrallaan.
pub const TULEVIA_MAX: i64 = 10;
/// Sääntöjä tiliä kohden.
pub const SAANTOJA_MAX: i64 = 100;
const KIERROS: Duration = Duration::from_secs(600);
const ALKU_TOLERANSSI: i64 = 90;

fn norm(id: &str) -> String {
    id.replace('-', "").to_ascii_lowercase()
}

/// Säännön tunniste käyttöliittymälle (`seriesTimerId`): `oma-<32 heksaa>`.
pub fn tunniste(id: Uuid) -> String {
    format!("oma-{}", id.simple())
}

pub fn tunnisteesta(s: &str) -> Option<Uuid> {
    let h = s.strip_prefix("oma-")?;
    (h.len() == 32 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| Uuid::try_parse(h).ok()).flatten()
}

/// Jakson tunniste uusintojen ohitukseen: nimi + kuvaus. Lyhyt tai puuttuva kuvaus ei erota jaksoja.
pub fn jakso_avain(otsikko: &str, kuvaus: Option<&str>) -> Option<String> {
    let k = vertailu(kuvaus.unwrap_or(""));
    if k.chars().count() < 20 {
        return None;
    }
    let mut h = Sha256::new();
    h.update(vertailu(otsikko).as_bytes());
    h.update(b"|");
    h.update(k.as_bytes());
    Some(hex::encode(&h.finalize()[..16]))
}

fn iso(t: OffsetDateTime) -> String {
    t.format(&Rfc3339).unwrap_or_default()
}

// ------------------------------------------------------------ Jellyfin (ylläpitäjän tunnisteella)

/// Jellyfinin ohjelma tallennuskanavalta samaan aikaan.
async fn jf_ohjelma(state: &AppState, jf_kanava: &str, alku: OffsetDateTime) -> Option<String> {
    let q = [
        ("channelIds", jf_kanava.to_string()),
        ("minStartDate", iso(alku - time::Duration::seconds(ALKU_TOLERANSSI))),
        ("maxStartDate", iso(alku + time::Duration::seconds(ALKU_TOLERANSSI))),
        ("minEndDate", iso(alku + time::Duration::seconds(1))),
        ("sortBy", "StartDate".into()),
        ("enableImages", "false".into()),
        ("enableUserData", "false".into()),
        ("limit", "10".into()),
    ];
    let r = state.jf.admin(Method::GET, "/LiveTv/Programs", &q, None).await.ok()?;
    r["Items"]
        .as_array()?
        .iter()
        .filter(|p| p["ChannelId"].as_str().map(norm).as_deref() == Some(jf_kanava))
        .filter_map(|p| {
            let a = p["StartDate"].as_str().and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())?;
            Some(((a - alku).whole_seconds().abs(), norm(p["Id"].as_str()?)))
        })
        .filter(|(d, _)| *d <= ALKU_TOLERANSSI)
        .min_by_key(|(d, _)| *d)
        .map(|(_, id)| id)
}

/// Jellyfinin ajastukset: ohjelma → ajastus.
async fn jf_ajastukset(state: &AppState) -> Option<HashMap<String, String>> {
    let r = state.jf.admin(Method::GET, "/LiveTv/Timers", &[], None).await.ok()?;
    Some(
        r["Items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| t["Status"] != "Cancelled")
            .filter_map(|t| Some((norm(t["ProgramId"].as_str()?), norm(t["Id"].as_str()?))))
            .collect(),
    )
}

/// Luo ajastuksen ja palauttaa sen tunnisteen.
async fn jf_ajasta(state: &AppState, ohjelma: &str) -> Option<String> {
    let oletukset = state.jf.admin(Method::GET, "/LiveTv/Timers/Defaults", &[("programId", ohjelma.to_string())], None).await.ok()?;
    if let Err(e) = state.jf.admin(Method::POST, "/LiveTv/Timers", &[], Some(&oletukset)).await {
        tracing::warn!(virhe = %e, "sarjatallennus: ajastus epäonnistui");
        return None;
    }
    let p = state.jf.admin(Method::GET, &format!("/LiveTv/Programs/{ohjelma}"), &[], None).await.ok()?;
    p["TimerId"].as_str().map(norm)
}

// ------------------------------------------------------------ ajastus

struct Saanto {
    id: Uuid,
    kanava: Uuid,
    avain: String,
    opas: String,
    vain_uudet: bool,
}

/// Käy säännöt läpi (kaikki tai yksi) ja ajastaa tulevat lähetykset. Palauttaa uusien ajastusten määrän.
pub async fn ajasta(state: &AppState, vain: Option<Uuid>) -> usize {
    if !crate::omat_tallennus::kaytossa(state) {
        return 0;
    }
    let rows = sqlx::query(
        r#"select s.id, s.kanava_id, s.otsikko_avain, s.vain_uudet, o.avain as opas
             from oma_sarjasaanto s join oma_opas o on o.kanava_id = s.kanava_id
            where $1::uuid is null or s.id = $1"#,
    )
    .bind(vain)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let saannot: Vec<Saanto> = rows
        .iter()
        .filter_map(|r| {
            Some(Saanto {
                id: r.try_get("id").ok()?,
                kanava: r.try_get("kanava_id").ok()?,
                avain: r.try_get("otsikko_avain").ok()?,
                opas: r.try_get("opas").ok()?,
                vain_uudet: r.try_get("vain_uudet").ok()?,
            })
        })
        .collect();
    if saannot.is_empty() {
        return 0;
    }
    let tallennettavat: std::collections::HashSet<Uuid> =
        crate::omat_tallennus::tallennettavat(state).await.unwrap_or_default().into_iter().map(|k| k.id).collect();
    let Some(mut ajastukset) = jf_ajastukset(state).await else { return 0 };
    let mut uusia = 0;
    for s in saannot.iter().filter(|s| tallennettavat.contains(&s.kanava)) {
        let Some(jf) = crate::omat_tallennus::jf_kanava_omalle(state, s.kanava).await else { continue };
        let ohjelmat = sqlx::query(
            "select alku, otsikko, kuvaus from oma_ohjelma where avain = $1 and alku > now() + interval '1 minute' and alku < now() + interval '8 days' order by alku",
        )
        .bind(&s.opas)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
        let tehdyt = sqlx::query("select alku, jakso_avain, tila from oma_sarjasaanto_ajastus where saanto_id = $1")
            .bind(s.id)
            .fetch_all(&state.db)
            .await
            .unwrap_or_default();
        let mut tehty: Vec<(OffsetDateTime, Option<String>, String)> =
            tehdyt.iter().filter_map(|r| Some((r.try_get("alku").ok()?, r.try_get("jakso_avain").ok()?, r.try_get("tila").ok()?))).collect();
        let nyt = OffsetDateTime::now_utc();
        let mut tulevia = tehty.iter().filter(|(a, _, t)| *a > nyt && t == "ajastettu").count() as i64;
        for r in &ohjelmat {
            let (Ok(alku), Ok(otsikko)) = (r.try_get::<OffsetDateTime, _>("alku"), r.try_get::<String, _>("otsikko")) else { continue };
            if vertailu(&otsikko) != s.avain || tehty.iter().any(|(a, _, _)| *a == alku) {
                continue;
            }
            if tulevia >= TULEVIA_MAX {
                break;
            }
            let jakso = jakso_avain(&otsikko, r.try_get::<Option<String>, _>("kuvaus").ok().flatten().as_deref());
            let uusinta = s.vain_uudet && jakso.as_ref().is_some_and(|j| tehty.iter().any(|(a, k, t)| k.as_ref() == Some(j) && *a < alku && t == "ajastettu"));
            if uusinta {
                let _ = sqlx::query("insert into oma_sarjasaanto_ajastus (saanto_id, alku, jakso_avain, tila) values ($1, $2, $3, 'uusinta') on conflict do nothing")
                    .bind(s.id)
                    .bind(alku)
                    .bind(&jakso)
                    .execute(&state.db)
                    .await;
                tehty.push((alku, jakso, "uusinta".into()));
                continue;
            }
            // Jellyfin ei ehkä ole vielä lukenut ohjelmaa: yritetään seuraavalla kierroksella.
            let Some(ohjelma) = jf_ohjelma(state, &jf, alku).await else { continue };
            let (ajastus, oma) = match ajastukset.get(&ohjelma) {
                // Joku ajasti jo saman lähetyksen: ei luoda toista eikä peruta sitä säännön poistossa.
                Some(t) => (Some(t.clone()), false),
                None => match jf_ajasta(state, &ohjelma).await {
                    Some(t) => (Some(t), true),
                    None => continue,
                },
            };
            if let Some(t) = &ajastus {
                ajastukset.insert(ohjelma.clone(), t.clone());
            }
            let _ = sqlx::query(
                "insert into oma_sarjasaanto_ajastus (saanto_id, alku, jakso_avain, jf_ohjelma, jf_ajastus) values ($1, $2, $3, $4, $5) on conflict do nothing",
            )
            .bind(s.id)
            .bind(alku)
            .bind(&jakso)
            .bind(&ohjelma)
            .bind(if oma { ajastus.as_deref() } else { None })
            .execute(&state.db)
            .await;
            tehty.push((alku, jakso, "ajastettu".into()));
            tulevia += 1;
            if oma {
                uusia += 1;
                tracing::info!(saanto = %s.id, alku = %iso(alku), "sarjatallennus: lähetys ajastettu");
            }
        }
    }
    // Menneet rivit säilyvät 30 vuorokautta (uusintojen tunnistus).
    let _ = sqlx::query("delete from oma_sarjasaanto_ajastus where alku < now() - interval '30 days'").execute(&state.db).await;
    uusia
}

pub async fn run(state: AppState) {
    if !crate::omat_tallennus::kaytossa(&state) {
        return;
    }
    tokio::time::sleep(Duration::from_secs(60)).await;
    loop {
        if state.jf.status().await.ready {
            let n = ajasta(&state, None).await;
            if n > 0 {
                tracing::info!(ajastuksia = n, "sarjatallennus: uudet lähetykset ajastettu");
            }
        }
        tokio::time::sleep(KIERROS).await;
    }
}

// ------------------------------------------------------------ rajapinta

fn vaadi(state: &AppState, v: &Viewer) -> AppResult<()> {
    if !crate::omat_tallennus::kaytossa(state) {
        return Err(AppError::NotFound);
    }
    if !v.profile.live_tv_manage() || !crate::omat::saa_katsoa(state, v) {
        return Err(AppError::Forbidden("tallennuksia hallitsevat aikuisten profiilit"));
    }
    Ok(())
}

/// Uusi sääntö oman ohjelman perusteella (`POST /api/livetv/series-timers` omalle ohjelmalle).
pub async fn luo(state: &AppState, v: &Viewer, kanava: &str, ohjelma: &str) -> AppResult<Value> {
    vaadi(state, v)?;
    let alku = crate::omat_tallennus::ohjelman_alku(ohjelma).ok_or_else(|| AppError::BadRequest("tuntematon ohjelma".into()))?;
    let kanava = Uuid::try_parse(kanava).map_err(|_| AppError::BadRequest("kanava puuttuu".into()))?;
    let r = crate::omat_tallennus::rajaus(state, v).await;
    if !crate::omat_tallennus::tallennettavat_katsojalle(state, v, &r).await.contains_key(&kanava) {
        return Err(AppError::BadRequest("tätä kanavaa ei voi tallentaa".into()));
    }
    let otsikko: Option<String> = sqlx::query_scalar(
        "select p.otsikko from oma_ohjelma p join oma_opas o on o.avain = p.avain where o.kanava_id = $1 and p.alku = $2",
    )
    .bind(kanava)
    .bind(alku)
    .fetch_optional(&state.db)
    .await?;
    let otsikko = otsikko.ok_or_else(|| AppError::BadRequest("ohjelmaa ei ole oppaassa".into()))?;
    let avain = vertailu(&otsikko);
    if avain.is_empty() {
        return Err(AppError::BadRequest("ohjelman nimellä ei voi tallentaa sarjaa".into()));
    }
    let maara: i64 = sqlx::query_scalar("select count(*) from oma_sarjasaanto where account_id = $1").bind(v.auth.account.id).fetch_one(&state.db).await?;
    if maara >= SAANTOJA_MAX {
        return Err(AppError::TooMany("sarjatallennuksia on enintään 100"));
    }
    let id: Uuid = sqlx::query_scalar(
        r#"insert into oma_sarjasaanto (kanava_id, account_id, otsikko, otsikko_avain, created_by) values ($1, $2, $3, $4, $5)
           on conflict (kanava_id, account_id, otsikko_avain) do update set otsikko = oma_sarjasaanto.otsikko
           returning id"#,
    )
    .bind(kanava)
    .bind(v.auth.account.id)
    .bind(otsikko.chars().take(300).collect::<String>())
    .bind(avain.chars().take(300).collect::<String>())
    .bind(v.profile.id)
    .fetch_one(&state.db)
    .await?;
    crate::db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "oma_sarjasaanto", json!({ "kanava": kanava, "otsikko": otsikko })).await;
    tracing::info!(saanto = %id, "sarjatallennus: sääntö luotu");
    ajasta(state, Some(id)).await;
    let ajastus: Option<String> = sqlx::query_scalar("select jf_ajastus from oma_sarjasaanto_ajastus where saanto_id = $1 and alku = $2")
        .bind(id)
        .bind(alku)
        .fetch_optional(&state.db)
        .await?
        .flatten();
    Ok(json!({ "id": ohjelma, "seriesTimerId": tunniste(id), "timerId": ajastus, "recordable": true }))
}

/// Säännön poisto; säännön ajastamat tulevat tallennukset perutaan.
pub async fn poista(state: &AppState, v: &Viewer, tunnus: &str) -> AppResult<()> {
    vaadi(state, v)?;
    let id = tunnisteesta(tunnus).ok_or(AppError::NotFound)?;
    let oma: Option<Uuid> = sqlx::query_scalar("select account_id from oma_sarjasaanto where id = $1").bind(id).fetch_optional(&state.db).await?;
    if oma != Some(v.auth.account.id) {
        return Err(AppError::NotFound);
    }
    let ajastukset: Vec<String> =
        sqlx::query_scalar("select jf_ajastus from oma_sarjasaanto_ajastus where saanto_id = $1 and alku > now() and jf_ajastus is not null")
            .bind(id)
            .fetch_all(&state.db)
            .await?;
    for t in &ajastukset {
        if let Err(e) = state.jf.admin(Method::DELETE, &format!("/LiveTv/Timers/{t}"), &[], None).await {
            tracing::warn!(virhe = %e, "sarjatallennus: ajastuksen peruutus epäonnistui");
        }
    }
    sqlx::query("delete from oma_sarjasaanto where id = $1").bind(id).execute(&state.db).await?;
    crate::db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "oma_sarjasaanto_poisto", json!({ "saanto": id, "peruttu": ajastukset.len() })).await;
    tracing::info!(saanto = %id, peruttu = ajastukset.len(), "sarjatallennus: sääntö poistettu");
    Ok(())
}

/// Katsojan tilin säännöt kanavilla, joita katsoja saa katsoa (ajastuslista, `seriesTimers`).
pub async fn saannot(state: &AppState, v: &Viewer) -> Vec<Value> {
    if !crate::omat_tallennus::kaytossa(state) || !crate::omat::saa_katsoa(state, v) || v.auth.kioski.on() {
        return Vec::new();
    }
    let rows = sqlx::query(
        r#"select s.id, s.otsikko, s.kanava_id, s.vain_uudet, k.nimi,
                  (select count(*) from oma_sarjasaanto_ajastus a where a.saanto_id = s.id and a.alku > now() and a.tila = 'ajastettu') as tulevia
             from oma_sarjasaanto s join oma_kanava k on k.id = s.kanava_id
            where s.account_id = $1 and (k.account_id = $1 or (k.jaettu = 'jaettu' and not k.yksityinen))
            order by s.otsikko"#,
    )
    .bind(v.auth.account.id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    rows.iter()
        .filter_map(|r| {
            let id: Uuid = r.try_get("id").ok()?;
            let kanava: Uuid = r.try_get("kanava_id").ok()?;
            Some(json!({
                "id": tunniste(id),
                "name": r.try_get::<String, _>("otsikko").ok()?,
                "channelId": kanava.simple().to_string(),
                "channelName": r.try_get::<String, _>("nimi").ok()?,
                "own": true,
                "onlyNew": r.try_get::<bool, _>("vain_uudet").unwrap_or(true),
                "upcoming": r.try_get::<i64, _>("tulevia").unwrap_or(0),
            }))
        })
        .collect()
}

/// Katsojan tilin säännöt: (kanava, nimen vertailumuoto) → säännön tunniste (oppaan `seriesTimerId`).
pub async fn saantokartta(state: &AppState, v: &Viewer) -> HashMap<(Uuid, String), String> {
    let rows = sqlx::query("select id, kanava_id, otsikko_avain from oma_sarjasaanto where account_id = $1")
        .bind(v.auth.account.id)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
    rows.iter()
        .filter_map(|r| Some(((r.try_get("kanava_id").ok()?, r.try_get("otsikko_avain").ok()?), tunniste(r.try_get("id").ok()?))))
        .collect()
}

/// Tunnistuksen vihje: onko tallenne sarjasäännön tallentama (kanava + nimi).
pub async fn on_sarja(state: &AppState, jf_kanava: Option<&str>, nimi: &str) -> bool {
    let Some(jf) = jf_kanava.map(norm) else { return false };
    let kanava: Option<Uuid> = sqlx::query_scalar("select kanava_id from oma_tallennus_kanava where jf_kanava = $1").bind(&jf).fetch_optional(&state.db).await.ok().flatten();
    let Some(kanava) = kanava else { return false };
    let avaimet = [vertailu(nimi), vertailu(&crate::tallenne::puhdista(nimi))];
    sqlx::query_scalar::<_, bool>("select exists (select 1 from oma_sarjasaanto where kanava_id = $1 and otsikko_avain = any($2))")
        .bind(kanava)
        .bind(&avaimet[..])
        .fetch_one(&state.db)
        .await
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tunniste_menee_ja_palaa() {
        let id = Uuid::parse_str("0b6f1d38-0f2e-4c1e-9d6d-1d2b3c4d5e6f").unwrap();
        assert_eq!(tunniste(id), "oma-0b6f1d380f2e4c1e9d6d1d2b3c4d5e6f");
        assert_eq!(tunnisteesta(&tunniste(id)), Some(id));
        assert!(tunnisteesta("oma-xyz").is_none());
        assert!(tunnisteesta("0b6f1d380f2e4c1e9d6d1d2b3c4d5e6f").is_none());
    }

    #[test]
    fn jakso_vaatii_kuvauksen() {
        assert!(jakso_avain("How It's Made", None).is_none());
        assert!(jakso_avain("How It's Made", Some("Lyhyt")).is_none());
        let a = jakso_avain("How It's Made", Some("Kuinka tehdään kitaroita ja purjeveneitä."));
        let b = jakso_avain("how its made", Some("Kuinka tehdään kitaroita, ja purjeveneitä!"));
        let c = jakso_avain("How It's Made", Some("Kuinka tehdään polkupyöriä ja kelloja."));
        assert!(a.is_some() && a == b && a != c);
    }
}
