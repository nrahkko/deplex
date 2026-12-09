//! Jaetut omat kanavat (beta.37, päätös 2.11.2026: P1 A, P2 A).
//!
//! Tilin pääprofiili voi julkaista oman kanavansa kaikille tileille. Omistaja ehdottaa (`odottaa`),
//! ylläpitäjä hyväksyy (`jaettu`) Asetukset → Kanavalähteet -näkymässä; ylläpitäjän omat kanavat jaetaan
//! heti. Jaettu kanava näkyy muiden tilien aikuisprofiileille ryhmässä *Jaetut kanavat* numerolla
//! 700–799 (yhteinen alue, jotta TV:n numeronäppäimet toimivat kaikilla tileillä samoin) omistajan
//! nimen kanssa, ei koskaan lapsen profiilille. Opasvalinta seuraa kanavaa. Yksityistä kanavaa ei voi
//! jakaa; jaon peruutus tai kanavan muuttaminen yksityiseksi poistaa sen muilta heti. Toisto kulkee
//! samaa läpivientiä kuin omistajalla (palvelinhyväksyntä ennallaan).

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    auth::session::{AdminAuth, Viewer},
    error::{AppError, AppResult},
    state::AppState,
};

/// Jaettujen kanavien numerot (omat 500–699, muut kanavat 100–199, varakanavat 900–).
pub const NUMERO_ALKU: i32 = 700;
pub const NUMERO_LOPPU: i32 = 799;

fn iso(t: OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339).unwrap_or_default()
}

/// Vapaa jaettu numero: pienin käyttämätön väliltä 700–799.
async fn vapaa_numero(state: &AppState) -> AppResult<i32> {
    let kaytossa: Vec<i32> = sqlx::query_scalar("select jaettu_numero from oma_kanava where jaettu_numero is not null")
        .fetch_all(&state.db)
        .await?;
    (NUMERO_ALKU..=NUMERO_LOPPU)
        .find(|n| !kaytossa.contains(n))
        .ok_or(AppError::Conflict("jaettujen kanavien enimmäismäärä (100) on täynnä"))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct JakoPyynto {
    pub jaa: bool,
}

/// `PUT /api/livetv/omat/kanavat/{id}/jako`: omistaja ehdottaa jakoa tai peruu sen. Ylläpitäjän oma
/// kanava jaetaan heti. Vastaus: omien kanavien yhteenveto.
pub async fn aseta(State(state): State<AppState>, v: Viewer, Path(id): Path<Uuid>, Json(b): Json<JakoPyynto>) -> AppResult<Json<Value>> {
    crate::omat::vaadi_hallinta(&state, &v).await?;
    let r = sqlx::query("select yksityinen, jaettu from oma_kanava where id = $1 and account_id = $2")
        .bind(id)
        .bind(v.auth.account.id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    let yksityinen: bool = r.try_get("yksityinen")?;
    let tila: String = r.try_get("jaettu")?;
    if b.jaa {
        if yksityinen {
            return Err(AppError::BadRequest("yksityistä kanavaa ei voi jakaa".into()));
        }
        if tila == "jaettu" || tila == "odottaa" {
            return Ok(Json(crate::omat::yhteenveto_json(&state, &v).await?));
        }
        if v.auth.is_admin() {
            let numero = vapaa_numero(&state).await?;
            sqlx::query(
                "update oma_kanava set jaettu = 'jaettu', jaettu_numero = $3, jaettu_pyydetty_at = now(), jaettu_kasitelty_at = now(), jaettu_kasittelija = $2, jaettu_syy = null where id = $1 and account_id = $2",
            )
            .bind(id)
            .bind(v.auth.account.id)
            .bind(numero)
            .execute(&state.db)
            .await?;
            tracing::info!(tapahtuma = "oma_kanava_jako", kanava = %id, numero, "omat kanavat: ylläpitäjän kanava jaettu kaikille");
        } else {
            sqlx::query(
                "update oma_kanava set jaettu = 'odottaa', jaettu_numero = null, jaettu_pyydetty_at = now(), jaettu_kasitelty_at = null, jaettu_kasittelija = null, jaettu_syy = null, jaettu_matrix_ilmoitettu_at = null where id = $1 and account_id = $2",
            )
            .bind(id)
            .bind(v.auth.account.id)
            .execute(&state.db)
            .await?;
            tracing::info!(tapahtuma = "oma_kanava_jako", kanava = %id, "omat kanavat: jakoa ehdotettu");
            let st = state.clone();
            tokio::spawn(async move { ilmoita(&st).await });
        }
        crate::db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "oma_kanava_jako", json!({ "jaa": true })).await;
    } else {
        if tila == "ei" {
            return Ok(Json(crate::omat::yhteenveto_json(&state, &v).await?));
        }
        peru(&state, id).await?;
        crate::db::audit(&state.db, Some(v.auth.account.id), Some(v.profile.id), "oma_kanava_jako", json!({ "jaa": false })).await;
        tracing::info!(tapahtuma = "oma_kanava_jako", kanava = %id, "omat kanavat: jako peruttu");
    }
    Ok(Json(crate::omat::yhteenveto_json(&state, &v).await?))
}

/// Jako pois (omistaja perui, ylläpitäjä hylkäsi tai kanava muuttui yksityiseksi): numero vapautuu heti.
pub async fn peru(state: &AppState, id: Uuid) -> AppResult<()> {
    sqlx::query("update oma_kanava set jaettu = 'ei', jaettu_numero = null, jaettu_kasitelty_at = now() where id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(())
}

/// Muiden tilien jaetut kanavat katsojan kanavalistaan (`/api/livetv/channels`). Katsojan omat kanavat
/// ovat omassa ryhmässään omilla numeroillaan. Palvelimen on oltava hyväksytty.
pub async fn kanavat_listaan(state: &AppState, v: &Viewer) -> Vec<Value> {
    if !crate::omat::saa_katsoa(state, v) {
        return Vec::new();
    }
    let rows = match sqlx::query(
        r#"select k.id, k.nimi, k.palvelin, k.jaettu_numero, k.toimii, k.syy, a.display_name as omistaja
             from oma_kanava k join account a on a.id = k.account_id
            where k.jaettu = 'jaettu' and not k.yksityinen and k.account_id <> $1
            order by k.jaettu_numero"#,
    )
    .bind(v.auth.account.id)
    .fetch_all(&state.db)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "jaetut kanavat: luku");
            return Vec::new();
        }
    };
    rows.iter()
        .filter_map(|r| {
            let palvelin: String = r.try_get("palvelin").ok()?;
            if !crate::omat::palvelin_sallittu(state, &palvelin) {
                return None;
            }
            let id: Uuid = r.try_get("id").ok()?;
            let numero: i32 = r.try_get("jaettu_numero").ok()?;
            let mut c = json!({
                "id": id.simple().to_string(),
                "name": r.try_get::<String, _>("nimi").ok()?,
                "number": numero.to_string(),
                "image": Value::Null,
                "other": true,
                "own": true,
                "shared": true,
                "owner": r.try_get::<String, _>("omistaja").ok(),
                "now": Value::Null,
                "upcoming": [],
            });
            if r.try_get::<Option<bool>, _>("toimii").ok().flatten() == Some(false) {
                c["works"] = json!(false);
                c["problem"] = json!(r.try_get::<Option<String>, _>("syy").ok().flatten());
            }
            Some(c)
        })
        .collect()
}

/// Saako katsoja toistaa toisen tilin kanavan: jaettu, ei yksityinen, katsoja aikuinen.
pub async fn saa_toistaa(state: &AppState, v: &Viewer, id: Uuid) -> bool {
    if !crate::omat::saa_katsoa(state, v) {
        return false;
    }
    sqlx::query_scalar::<_, bool>("select jaettu = 'jaettu' and not yksityinen from oma_kanava where id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .unwrap_or(false)
}

/// Omistajan yhteenvetoon: kanavan jakotila.
pub fn jako_json(r: &sqlx::postgres::PgRow) -> Value {
    json!({
        "tila": r.try_get::<String, _>("jaettu").unwrap_or_else(|_| "ei".into()),
        "numero": r.try_get::<Option<i32>, _>("jaettu_numero").ok().flatten(),
        "syy": r.try_get::<Option<String>, _>("jaettu_syy").ok().flatten(),
        "pyydetty": r.try_get::<Option<OffsetDateTime>, _>("jaettu_pyydetty_at").ok().flatten().map(iso),
    })
}

// ------------------------------------------------------------ ylläpito

/// Ylläpidolle (`/api/admin/kanavalahteet` → `jaot`): odottavat ja jaetut kanavat omistajineen.
pub async fn admin_json(state: &AppState) -> Value {
    let rows = sqlx::query(
        r#"select k.id, k.nimi, k.palvelin, k.numero, k.jaettu, k.jaettu_numero, k.jaettu_pyydetty_at, k.jaettu_kasitelty_at, k.jaettu_syy,
                  k.toimii, a.display_name as omistaja, d.display_name as kasittelija, p.tila as palvelin_tila
             from oma_kanava k join account a on a.id = k.account_id
             left join account d on d.id = k.jaettu_kasittelija
             left join oma_palvelin p on p.palvelin = k.palvelin
            where k.jaettu <> 'ei'
            order by (k.jaettu = 'odottaa') desc, k.jaettu_numero, k.jaettu_pyydetty_at desc"#,
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let jaot: Vec<Value> = rows
        .iter()
        .map(|r| {
            let palvelin: String = r.try_get("palvelin").unwrap_or_default();
            let palvelin_tila = if state.cfg.livetv.passthrough_hosts.contains(&palvelin) {
                "hyvaksytty".to_string()
            } else {
                r.try_get::<Option<String>, _>("palvelin_tila").ok().flatten().unwrap_or_else(|| "odottaa".into())
            };
            json!({
                "id": r.try_get::<Uuid, _>("id").ok().map(|u| u.simple().to_string()),
                "nimi": r.try_get::<String, _>("nimi").ok(),
                "omistaja": r.try_get::<String, _>("omistaja").ok(),
                "palvelin": palvelin,
                "palvelinTila": palvelin_tila,
                "toimii": r.try_get::<Option<bool>, _>("toimii").ok().flatten(),
                "tila": r.try_get::<String, _>("jaettu").ok(),
                "numero": r.try_get::<Option<i32>, _>("jaettu_numero").ok().flatten(),
                "omaNumero": r.try_get::<i32, _>("numero").ok(),
                "pyydetty": r.try_get::<Option<OffsetDateTime>, _>("jaettu_pyydetty_at").ok().flatten().map(iso),
                "kasitelty": r.try_get::<Option<OffsetDateTime>, _>("jaettu_kasitelty_at").ok().flatten().map(iso),
                "kasittelija": r.try_get::<Option<String>, _>("kasittelija").ok().flatten(),
                "syy": r.try_get::<Option<String>, _>("jaettu_syy").ok().flatten(),
            })
        })
        .collect();
    let odottaa = jaot.iter().filter(|j| j["tila"] == "odottaa").count();
    json!({ "kanavat": jaot, "odottaa": odottaa, "numerot": { "alku": NUMERO_ALKU, "loppu": NUMERO_LOPPU } })
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields, rename = "OmatJakoPaatos"))]
pub struct Paatos {
    syy: Option<String>,
}

async fn paata(state: &AppState, auth: &crate::auth::session::Auth, id: Uuid, hyvaksy: bool, syy: Option<String>) -> AppResult<StatusCode> {
    crate::toiveet::require_owner(auth)?;
    let r = sqlx::query("select jaettu, yksityinen from oma_kanava where id = $1").bind(id).fetch_optional(&state.db).await?.ok_or(AppError::NotFound)?;
    let tila: String = r.try_get("jaettu")?;
    let yksityinen: bool = r.try_get("yksityinen")?;
    if hyvaksy {
        if yksityinen {
            return Err(AppError::BadRequest("yksityistä kanavaa ei voi jakaa".into()));
        }
        if tila == "jaettu" {
            return Ok(StatusCode::NO_CONTENT);
        }
        let numero = vapaa_numero(state).await?;
        sqlx::query("update oma_kanava set jaettu = 'jaettu', jaettu_numero = $2, jaettu_kasitelty_at = now(), jaettu_kasittelija = $3, jaettu_syy = null where id = $1")
            .bind(id)
            .bind(numero)
            .bind(auth.account.id)
            .execute(&state.db)
            .await?;
    } else {
        let syy = syy.map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect::<String>()).filter(|s| !s.is_empty());
        sqlx::query("update oma_kanava set jaettu = 'hylatty', jaettu_numero = null, jaettu_kasitelty_at = now(), jaettu_kasittelija = $2, jaettu_syy = $3 where id = $1")
            .bind(id)
            .bind(auth.account.id)
            .bind(&syy)
            .execute(&state.db)
            .await?;
    }
    crate::db::audit(&state.db, Some(auth.account.id), auth.profile.as_ref().map(|p| p.id), "oma_kanava_jako_paatos", json!({ "kanava": id, "hyvaksytty": hyvaksy })).await;
    tracing::info!(tapahtuma = "oma_kanava_jako", kanava = %id, hyvaksytty = hyvaksy, "jaetut kanavat: ylläpitäjän päätös");
    Ok(StatusCode::NO_CONTENT)
}

pub async fn admin_hyvaksy(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    paata(&state, &auth, id, true, None).await
}

pub async fn admin_hylkaa(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Path(id): Path<Uuid>, Json(b): Json<Paatos>) -> AppResult<StatusCode> {
    paata(&state, &auth, id, false, b.syy).await
}

/// Matrix-ilmoitus ylläpitäjille odottavista jaoista (kutsutaan omat::run-silmukasta 10 min välein).
pub async fn ilmoita(state: &AppState) {
    if state.matrix.is_none() {
        return;
    }
    let odottavat = match sqlx::query(
        r#"select k.id, k.nimi, k.palvelin, coalesce(a.display_name, '–') as omistaja
             from oma_kanava k left join account a on a.id = k.account_id
            where k.jaettu = 'odottaa' and k.jaettu_matrix_ilmoitettu_at is null and k.jaettu_pyydetty_at > now() - interval '7 days'
            order by k.jaettu_pyydetty_at limit 20"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "jaetut kanavat: odottavien luku");
            return;
        }
    };
    if odottavat.is_empty() {
        return;
    }
    let yllapitajat = sqlx::query("select id, matrix_localpart from account where 'admin' = any(roles) and matrix_localpart is not null")
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
    let linkki = format!("{}/asetukset#kanavalahteet", state.link_origin());
    for k in &odottavat {
        let Ok(id) = k.try_get::<Uuid, _>("id") else { continue };
        let nimi: String = k.try_get("nimi").unwrap_or_default();
        let palvelin: String = k.try_get("palvelin").unwrap_or_default();
        let omistaja: String = k.try_get("omistaja").unwrap_or_default();
        let m = viesti(&nimi, &omistaja, &palvelin, &linkki);
        let mut lahti = false;
        for a in &yllapitajat {
            let (Ok(aid), Ok(lp)) = (a.try_get::<Uuid, _>("id"), a.try_get::<String, _>("matrix_localpart")) else { continue };
            let txn = format!("jako-{}-{}", id.simple(), aid.simple());
            match crate::matrix::notice_account(state, aid, &lp, &txn, &m).await {
                Ok(true) => lahti = true,
                Ok(false) => {}
                Err(e) => tracing::warn!(virhe = %e, "jaetut kanavat: Matrix-ilmoitus"),
            }
        }
        if lahti {
            let _ = sqlx::query("update oma_kanava set jaettu_matrix_ilmoitettu_at = now() where id = $1").bind(id).execute(&state.db).await;
            tracing::info!(tapahtuma = "matrix_ilmoitus", kanava = %id, "jaetut kanavat: ylläpitäjille ilmoitettu");
        }
    }
}

pub fn viesti(nimi: &str, omistaja: &str, palvelin: &str, linkki: &str) -> crate::matrix::Message {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    crate::matrix::Message {
        plain: format!("Kanavan jakoa kaikille ehdotetaan: {nimi}\nOmistaja: {omistaja}\nPalvelin: {palvelin}\nHyväksy tai hylkää: {linkki}"),
        html: format!(
            "Kanavan jakoa kaikille ehdotetaan: <b>{}</b><br>Omistaja: {}<br>Palvelin: {}<br><a href=\"{}\">Hyväksy tai hylkää Mediassa</a>",
            esc(nimi),
            esc(omistaja),
            esc(palvelin),
            esc(linkki)
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_viesti() {
        let m = viesti("NHL <Network>", "Onni & co", "cdn.example", "https://media.example/asetukset#kanavalahteet");
        assert!(m.plain.contains("NHL <Network>") && m.plain.contains("Omistaja: Onni & co"));
        assert!(m.html.contains("<b>NHL &lt;Network&gt;</b>") && m.html.contains("Onni &amp; co"));
        assert_eq!(NUMERO_LOPPU - NUMERO_ALKU + 1, 100);
    }
}
