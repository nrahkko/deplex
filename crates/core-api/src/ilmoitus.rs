//! Vikailmoitukset (beta.12, päätös 26.10.2026).
//!
//! Käyttäjä ilmoittaa viasta tai korjausta vaativasta asiasta napilla: käyttäjävalikon
//! ylin kohta, elokuvasoittimen ja suoran TV:n ohjainrivi. Tarkoitus on saada korjaajalle
//! (ylläpitäjä ja Claude) tieto siitä, mikä meni vikaan ja missä tilassa sovellus oli.
//!
//! - Kuka tahansa kirjautunut voi ilmoittaa, myös televisio (laitteen istunto). Profiilia
//!   ei vaadita, koska vika voi koskea juuri profiilinvalintaa.
//! - Selain liittää halutessaan teknisiä tietoja (`context`): sivu, soittimen tila ja
//!   viimeisimmät virheet. Palvelin rajaa koon ja lisää itse version, tilin ja profiilin
//!   nimen sekä selaimen tunnisteen (vain, jos tekniset tiedot liitettiin).
//! - Viestin sisältöä ei kirjoiteta lokiin. Lokiin menee vain merkintä `tapahtuma="vikailmoitus"`
//!   tunnisteineen, jotta tarkistuslista voi laskea uudet ilmoitukset kuten `yle-vara`-merkinnät.
//! - Enintään 10 ilmoitusta tunnissa tiliä kohden.
//! - Ylläpitäjä (role-admin, vain selain) listaa ilmoitukset ja merkitsee niiden tilan.
//!
//! beta.13 (päätös 26.10.2026): valmiit valinnat (`category`). Valinta riittää ilman tekstiä,
//! koska televisiossa kirjoittaminen kaukosäätimellä on hankalaa; viestiksi tallentuu silloin
//! valinnan nimi. Jokainen valinta vastaa vianetsinnän haaraa (esim. `patkii`: verkko,
//! palvelimen muunnos vai laite), ja asiakas liittää sitä varten mittaamansa tiedot.
//! Palvelin lisää teknisiin tietoihin oman tilannekuvansa (`palvelin`): palvelimen kuorma ja
//! Jellyfinin näkemys juuri tämän laitteen toistosta (suora vai muunnos, muunnoksen nopeus
//! ja kiihdytys) sekä muiden muunnosten määrä. Muiden käyttäjien toistoista vain lukumäärä.

use std::time::Duration;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, header},
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    auth::session::{AdminAuth, Auth},
    db,
    error::{AppError, AppResult},
    state::AppState,
};

pub const MESSAGE_MAX: usize = 2000;
pub const NOTE_MAX: usize = 2000;
const CONTEXT_MAX_BYTES: usize = 16 * 1024;
const PAGE_MAX: usize = 300;
const ITEM_MAX: usize = 100;
const UA_MAX: usize = 300;
const PER_HOUR: i64 = 10;
const LIST_LIMIT: i64 = 200;

/// Ilmoituksen tilat. `uusi` ja `tutkitaan` ovat avoimia.
pub const STATUSES: [&str; 4] = ["uusi", "tutkitaan", "korjattu", "ei_korjata"];

/// Valmiit valinnat (beta.13): koodi ja nimi. Nimi on viesti, jos käyttäjä ei kirjoittanut
/// mitään. Sallitut arvot tarkistetaan täällä eikä tietokannassa, jotta uusi valinta ei vaadi
/// migraatiota. Asiakas näyttää tilanteeseen sopivat (soitin, suora TV, valikko).
pub const CATEGORIES: [(&str, &str); 15] = [
    ("ei_ala", "Toisto ei käynnisty"),
    ("patkii", "Pätkii tai jää lataamaan"),
    ("nykii", "Kuva nykii tai hyppii"),
    ("epatarkka", "Kuva epätarkka tai palikoita"),
    ("varit", "Värit väärin tai kuva liian tumma"),
    ("aani", "Ääni puuttuu, väärä tai rätisee"),
    ("tahdistus", "Ääni ja kuva eri tahdissa"),
    ("tekstitys", "Tekstitys puuttuu tai väärin"),
    ("kelaus", "Kelaus tai katselukohta"),
    ("kanava", "Kanava tai ohjelmaopas"),
    ("kaatuu", "Sovellus kaatuu tai jumittuu"),
    ("hidas", "Hidas tai ei reagoi"),
    ("puuttuu", "Jotain puuttuu"),
    ("kirjautuminen", "Kirjautuminen, profiili tai PIN"),
    ("muu", "Jokin muu"),
];

/// Jellyfinin tilannekuvan aikaraja: ilmoitus ei saa jäädä odottamaan hidasta moottoria.
const SNAPSHOT_TIMEOUT: Duration = Duration::from_secs(2);

/// Jellyfinin muunnostiedoista talteen otettavat kentät (TranscodingInfo).
const TRANSCODE_FIELDS: [&str; 13] = [
    "VideoCodec",
    "AudioCodec",
    "Container",
    "IsVideoDirect",
    "IsAudioDirect",
    "Bitrate",
    "Framerate",
    "CompletionPercentage",
    "Width",
    "Height",
    "AudioChannels",
    "HardwareAccelerationType",
    "TranscodeReasons",
];

// ------------------------------------------------------------------ apufunktiot

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// Viesti: rivinvaihdot säilyvät, muut ohjausmerkit pois, reunojen tyhjät pois.
pub fn clean_message(raw: &str) -> AppResult<String> {
    let s: String = raw
        .replace("\r\n", "\n")
        .chars()
        .map(|c| match c {
            '\n' => '\n',
            '\t' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let s = s.trim();
    let n = s.chars().count();
    if n == 0 {
        return Err(AppError::BadRequest("viesti puuttuu".into()));
    }
    if n > MESSAGE_MAX {
        return Err(AppError::BadRequest(format!("viesti on liian pitkä (enintään {MESSAGE_MAX} merkkiä)")));
    }
    Ok(s.to_string())
}

/// Sivun polku: vain oman sovelluksen polku (alkaa `/`), kysely ja ankkuri pois.
pub fn clean_page(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    let s = s.split(['?', '#']).next().unwrap_or("");
    if !s.starts_with('/') || s.starts_with("//") || s.chars().any(char::is_control) {
        return None;
    }
    Some(truncate(s, PAGE_MAX))
}

/// Kohteen tunniste (Jellyfinin tunniste tai kanavan tunniste): vain kirjaimia, numeroita, `-` ja `_`.
pub fn clean_item(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    let ok = !s.is_empty() && s.len() <= ITEM_MAX && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    ok.then(|| s.to_string())
}

/// Tekniset tiedot: vain JSON-olio, enintään 16 kt. Liian suuri korvataan merkinnällä.
pub fn clean_context(raw: Option<Value>) -> Value {
    match raw {
        Some(Value::Object(map)) => {
            let size = serde_json::to_vec(&map).map(|v| v.len()).unwrap_or(usize::MAX);
            if size > CONTEXT_MAX_BYTES {
                json!({ "katkaistu": true, "koko_tavua": size })
            } else {
                Value::Object(map)
            }
        }
        _ => Value::Object(Map::new()),
    }
}

/// Muistiinpano: tyhjä = ei muistiinpanoa.
pub fn clean_note(raw: &str) -> AppResult<Option<String>> {
    let s = raw.trim();
    if s.chars().count() > NOTE_MAX {
        return Err(AppError::BadRequest(format!("muistiinpano on liian pitkä (enintään {NOTE_MAX} merkkiä)")));
    }
    Ok((!s.is_empty()).then(|| s.to_string()))
}

pub fn valid_status(s: &str) -> bool {
    STATUSES.contains(&s)
}

/// Listan rajaus: `avoimet` (oletus), `kaikki` tai yksittäinen tila.
pub fn list_filter(raw: Option<&str>) -> AppResult<&'static str> {
    match raw.unwrap_or("avoimet") {
        "avoimet" => Ok("avoimet"),
        "kaikki" => Ok("kaikki"),
        s => STATUSES.iter().copied().find(|x| *x == s).ok_or_else(|| AppError::BadRequest("tuntematon rajaus".into())),
    }
}

pub fn category_label(code: &str) -> Option<&'static str> {
    CATEGORIES.iter().find(|(c, _)| *c == code).map(|(_, label)| *label)
}

/// Valinta: puuttuva tai tyhjä = ei valintaa; tuntematon koodi on virhe.
pub fn clean_category(raw: Option<&str>) -> AppResult<Option<&'static str>> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(c) => CATEGORIES
            .iter()
            .find(|(code, _)| *code == c)
            .map(|(code, _)| Some(*code))
            .ok_or_else(|| AppError::BadRequest("tuntematon valinta".into())),
    }
}

/// Tallennettava viesti: käyttäjän teksti, tai valinnan nimi, jos tekstiä ei ole.
pub fn report_message(raw: Option<&str>, category: Option<&str>) -> AppResult<String> {
    match raw.filter(|m| !m.trim().is_empty()) {
        Some(m) => clean_message(m),
        None => category
            .and_then(category_label)
            .map(str::to_string)
            .ok_or_else(|| AppError::BadRequest("viesti tai valinta puuttuu".into())),
    }
}

/// `/proc/loadavg`: 1, 5 ja 15 minuutin kuorma. Kontissa luku on isäntäkoneen (palvelin).
pub fn parse_loadavg(s: &str) -> Option<[f64; 3]> {
    let mut it = s.split_whitespace().map(|x| x.parse::<f64>().ok());
    Some([it.next()??, it.next()??, it.next()??])
}

/// Jellyfinin `/Sessions`-vastauksesta: tämän laitteen toisto ja muiden muunnosten määrä.
/// Muista istunnoista ei oteta mitään muuta (kenen, mitä katsotaan).
pub fn summarize_sessions(sessions: &Value, device_id: Option<&str>) -> Value {
    let list = sessions.as_array().map(Vec::as_slice).unwrap_or(&[]);
    let own_ix = device_id.and_then(|d| list.iter().position(|s| s["DeviceId"].as_str() == Some(d)));
    let own = own_ix.map(|i| &list[i]);
    let others = list
        .iter()
        .enumerate()
        .filter(|(i, s)| Some(*i) != own_ix && s.get("TranscodingInfo").is_some_and(Value::is_object))
        .count();
    let mut out = Map::new();
    out.insert("muita_muunnoksia".into(), json!(others));
    match own {
        None => {
            out.insert("tama_laite".into(), json!(if device_id.is_some() { "ei toistoa" } else { "ei tunnistetta" }));
        }
        Some(s) => {
            let ps = &s["PlayState"];
            let mut me = Map::new();
            me.insert("toistotapa".into(), ps["PlayMethod"].clone());
            me.insert("tauolla".into(), ps["IsPaused"].clone());
            if let Some(t) = ps["PositionTicks"].as_i64() {
                me.insert("kohta_s".into(), json!(t / 10_000_000));
            }
            me.insert("kohde".into(), s["NowPlayingItem"]["Id"].clone());
            if let Some(ti) = s.get("TranscodingInfo").and_then(Value::as_object) {
                let mut t = Map::new();
                for f in TRANSCODE_FIELDS {
                    if let Some(v) = ti.get(f) {
                        t.insert(f.to_string(), v.clone());
                    }
                }
                // Jellyfinin kenttien nimet voivat muuttua versiossa: tuntemattomat nimet näkyviin.
                let unknown: Vec<&String> = ti.keys().filter(|k| !TRANSCODE_FIELDS.contains(&k.as_str())).collect();
                if !unknown.is_empty() {
                    t.insert("muut_kentat".into(), json!(unknown));
                }
                me.insert("muunnos".into(), Value::Object(t));
            }
            out.insert("tama_laite".into(), Value::Object(me));
        }
    }
    Value::Object(out)
}

/// Palvelimen tilannekuva ilmoitushetkellä (vain, jos tekniset tiedot liitettiin).
async fn server_snapshot(state: &AppState, device_id: Option<&str>) -> Value {
    let mut out = Map::new();
    out.insert("versio".into(), json!(env!("CARGO_PKG_VERSION")));
    if let Some(l) = tokio::fs::read_to_string("/proc/loadavg").await.ok().as_deref().and_then(parse_loadavg) {
        out.insert("kuorma".into(), json!(l));
    }
    if let Ok(n) = std::thread::available_parallelism() {
        out.insert("ytimia".into(), json!(n.get()));
    }
    let q = [("activeWithinSeconds", "300".to_string())];
    let jf = match tokio::time::timeout(SNAPSHOT_TIMEOUT, state.jf.admin(Method::GET, "/Sessions", &q, None)).await {
        Ok(Ok(v)) => summarize_sessions(&v, device_id),
        Ok(Err(e)) => json!({ "virhe": truncate(&e.to_string(), 200) }),
        Err(_) => json!({ "virhe": "aikakatkaisu" }),
    };
    out.insert("jellyfin".into(), jf);
    Value::Object(out)
}

fn rfc3339(t: OffsetDateTime) -> Option<String> {
    t.format(&time::format_description::well_known::Rfc3339).ok()
}

// ------------------------------------------------------------------ ilmoitus

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewReport {
    /// Valinnainen, jos valinta on annettu (beta.13).
    #[serde(default)]
    message: Option<String>,
    /// Valmis valinta (beta.13), ks. `CATEGORIES`.
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    page: Option<String>,
    #[serde(default)]
    item_id: Option<String>,
    /// Puuttuu, jos käyttäjä ei halunnut liittää teknisiä tietoja.
    #[serde(default)]
    context: Option<Value>,
}

/// `POST /api/ilmoitukset`
pub async fn create(State(state): State<AppState>, auth: Auth, headers: HeaderMap, Json(body): Json<NewReport>) -> AppResult<Json<Value>> {
    let category = clean_category(body.category.as_deref())?;
    let message = report_message(body.message.as_deref(), category)?;
    // Tekniset tiedot liitetty = asiakas lähetti JSON-olion. Muu muoto ohitetaan kuten ennenkin
    // (eikä silloin lisätä palvelimen tilannekuvaa eikä selaimen tunnistetta).
    let technical = matches!(body.context, Some(Value::Object(_)));
    let page = clean_page(body.page.as_deref());
    let item = clean_item(body.item_id.as_deref());
    let mut context = clean_context(body.context);
    let ua = if technical {
        headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).map(|s| truncate(s, UA_MAX))
    } else {
        None
    };

    let recent: i64 =
        sqlx::query_scalar("select count(*) from bug_report where account_id = $1 and created_at > now() - interval '1 hour'")
            .bind(auth.account.id)
            .fetch_one(&state.db)
            .await?;
    if recent >= PER_HOUR {
        return Err(AppError::TooMany("liian monta ilmoitusta tunnin sisällä"));
    }

    // beta.32: yksityisen oman kanavan nimi ei tallennu ilmoitukseen (ylläpitäjä näkee ilmoitukset).
    crate::omat::peita_yksityinen(&state, auth.account.id, &mut context).await;

    // Palvelimen puoli samalta hetkeltä: vain, jos käyttäjä liitti tekniset tiedot.
    if technical && let Value::Object(map) = &mut context {
        let snap = server_snapshot(&state, auth.session.jf_device_id.as_deref()).await;
        map.insert("palvelin".into(), snap);
    }

    let id: Uuid = sqlx::query_scalar(
        r#"insert into bug_report (account_id, profile_id, account_name, profile_name, client_kind,
                                   message, page, item_id, app_version, user_agent, context, category)
           values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
           returning id"#,
    )
    .bind(auth.account.id)
    .bind(auth.profile.as_ref().map(|p| p.id))
    .bind(&auth.account.display_name)
    .bind(auth.profile.as_ref().map(|p| p.name.clone()))
    .bind(if auth.is_device() { "laite" } else { "selain" })
    .bind(&message)
    .bind(page.as_deref())
    .bind(item.as_deref())
    .bind(env!("CARGO_PKG_VERSION"))
    .bind(ua.as_deref())
    .bind(&context)
    .bind(category)
    .fetch_one(&state.db)
    .await?;

    // Tarkistuslista lukee ilmoitukset tietokannasta (26.10.2026); lokimerkintä jää jäljitystä
    // varten. Viesti ei mene lokiin.
    tracing::info!(
        tapahtuma = "vikailmoitus",
        ilmoitus = %id,
        valinta = category.unwrap_or("-"),
        sivu = page.as_deref().unwrap_or("-"),
        laite = auth.is_device(),
        tekniset = technical,
        "vikailmoitus vastaanotettu"
    );
    Ok(Json(json!({ "id": id })))
}

// ------------------------------------------------------------------ ylläpito

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    tila: Option<String>,
}

/// `GET /api/admin/ilmoitukset?tila=avoimet|kaikki|<tila>`
pub async fn list(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Query(q): Query<ListQuery>) -> AppResult<Json<Value>> {
    // beta.20: vain pääprofiili (ylläpitäjätilin lapsiprofiili ei näe eikä muuta ilmoituksia).
    crate::toiveet::require_owner(&auth)?;
    let filter = list_filter(q.tila.as_deref())?;
    let rows = sqlx::query(
        r#"select id, created_at, account_name, profile_name, client_kind, message, page, item_id,
                  app_version, user_agent, context, status, note, handled_at, category
             from bug_report
            where $1 = 'kaikki'
               or ($1 = 'avoimet' and status in ('uusi', 'tutkitaan'))
               or status = $1
            order by created_at desc
            limit $2"#,
    )
    .bind(filter)
    .bind(LIST_LIMIT)
    .fetch_all(&state.db)
    .await?;

    let mut reports = Vec::with_capacity(rows.len());
    for r in rows {
        // Arvot ensin muuttujiin: json!-makro jakaisi tyyppiparametrien pilkut kentiksi.
        let id: Uuid = r.try_get("id")?;
        let created: OffsetDateTime = r.try_get("created_at")?;
        let account_name: String = r.try_get("account_name")?;
        let profile_name: Option<String> = r.try_get("profile_name")?;
        let client_kind: String = r.try_get("client_kind")?;
        let message: String = r.try_get("message")?;
        let page: Option<String> = r.try_get("page")?;
        let item_id: Option<String> = r.try_get("item_id")?;
        let app_version: String = r.try_get("app_version")?;
        let user_agent: Option<String> = r.try_get("user_agent")?;
        let context: Value = r.try_get("context")?;
        let status: String = r.try_get("status")?;
        let note: Option<String> = r.try_get("note")?;
        let handled: Option<OffsetDateTime> = r.try_get("handled_at")?;
        let category: Option<String> = r.try_get("category")?;
        reports.push(json!({
            "category": category,
            "id": id,
            "createdAt": rfc3339(created),
            "accountName": account_name,
            "profileName": profile_name,
            "clientKind": client_kind,
            "message": message,
            "page": page,
            "itemId": item_id,
            "appVersion": app_version,
            "userAgent": user_agent,
            "context": context,
            "status": status,
            "note": note,
            "handledAt": handled.and_then(rfc3339),
        }));
    }

    let counts: Vec<(String, i64)> = sqlx::query_as("select status, count(*) from bug_report group by status")
        .fetch_all(&state.db)
        .await?;
    let mut by_status = Map::new();
    for s in STATUSES {
        let n = counts.iter().find(|(k, _)| k == s).map(|(_, n)| *n).unwrap_or(0);
        by_status.insert(s.to_string(), json!(n));
    }
    Ok(Json(json!({ "reports": reports, "counts": by_status, "limit": LIST_LIMIT })))
}

#[derive(Deserialize)]
pub struct StatusUpdate {
    status: String,
    /// Puuttuu = muistiinpano ennallaan; tyhjä merkkijono = muistiinpano pois.
    #[serde(default)]
    note: Option<String>,
}

/// `PATCH /api/admin/ilmoitukset/{id}`
pub async fn update(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Path(id): Path<Uuid>,
    Json(body): Json<StatusUpdate>,
) -> AppResult<Json<Value>> {
    crate::toiveet::require_owner(&auth)?;
    if !valid_status(&body.status) {
        return Err(AppError::BadRequest("tuntematon tila".into()));
    }
    let set_note = body.note.is_some();
    let note = match body.note.as_deref() {
        Some(n) => clean_note(n)?,
        None => None,
    };
    let r = sqlx::query(
        r#"update bug_report
              set status = $2,
                  note = case when $3 then $4 else note end,
                  handled_at = case when $2 in ('korjattu', 'ei_korjata') then coalesce(handled_at, now()) else null end,
                  handled_by = case when $2 in ('korjattu', 'ei_korjata') then $5 else null end
            where id = $1"#,
    )
    .bind(id)
    .bind(&body.status)
    .bind(set_note)
    .bind(note.as_deref())
    .bind(auth.account.id)
    .execute(&state.db)
    .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    db::audit(&state.db, Some(auth.account.id), None, "bug_report_status", json!({ "id": id, "status": body.status })).await;
    Ok(Json(json!({ "id": id, "status": body.status })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viesti_siistitaan() {
        assert_eq!(clean_message("  Kuva jäätyi\r\nkohdassa 45 min \t ").unwrap(), "Kuva jäätyi\nkohdassa 45 min");
        assert_eq!(clean_message("a\u{0007}b").unwrap(), "a b", "ohjausmerkki välilyönniksi");
        assert!(clean_message("   \n\t ").is_err(), "tyhjä");
        assert!(clean_message(&"ä".repeat(MESSAGE_MAX)).is_ok(), "raja merkkeinä, ei tavuina");
        assert!(clean_message(&"ä".repeat(MESSAGE_MAX + 1)).is_err(), "liian pitkä");
    }

    #[test]
    fn sivun_polku() {
        assert_eq!(clean_page(Some("/katso/abc?alusta=1#x")).as_deref(), Some("/katso/abc"));
        assert_eq!(clean_page(Some("/")).as_deref(), Some("/"));
        assert_eq!(clean_page(Some("https://muu.example/x")), None, "vain oma polku");
        assert_eq!(clean_page(Some("//muu.example/x")), None, "protokollaton osoite");
        assert_eq!(clean_page(Some("/a\nb")), None);
        assert_eq!(clean_page(None), None);
        assert_eq!(clean_page(Some(format!("/{}", "x".repeat(400)).as_str())).unwrap().chars().count(), PAGE_MAX);
    }

    #[test]
    fn kohteen_tunniste() {
        assert_eq!(clean_item(Some("4f0c2a9e-1b2c")).as_deref(), Some("4f0c2a9e-1b2c"));
        assert_eq!(clean_item(Some("a_b")).as_deref(), Some("a_b"));
        assert_eq!(clean_item(Some("../etc")), None);
        assert_eq!(clean_item(Some("")), None);
        assert_eq!(clean_item(Some("a".repeat(ITEM_MAX + 1).as_str())), None);
    }

    #[test]
    fn tekniset_tiedot() {
        assert_eq!(clean_context(None), json!({}));
        assert_eq!(clean_context(Some(json!([1, 2]))), json!({}), "vain olio kelpaa");
        assert_eq!(clean_context(Some(json!("teksti"))), json!({}));
        let ok = json!({ "soitin": { "kohta_s": 12 } });
        assert_eq!(clean_context(Some(ok.clone())), ok);
        let big = json!({ "x": "a".repeat(CONTEXT_MAX_BYTES) });
        let cut = clean_context(Some(big));
        assert_eq!(cut["katkaistu"], json!(true));
    }

    #[test]
    fn tilat_ja_rajaus() {
        assert!(valid_status("uusi") && valid_status("korjattu") && valid_status("ei_korjata"));
        assert!(!valid_status("valmis") && !valid_status(""));
        assert_eq!(list_filter(None).unwrap(), "avoimet");
        assert_eq!(list_filter(Some("kaikki")).unwrap(), "kaikki");
        assert_eq!(list_filter(Some("tutkitaan")).unwrap(), "tutkitaan");
        assert!(list_filter(Some("'; drop table bug_report; --")).is_err());
    }

    #[test]
    fn valinnat() {
        assert_eq!(clean_category(None).unwrap(), None);
        assert_eq!(clean_category(Some("  ")).unwrap(), None, "tyhjä = ei valintaa");
        assert_eq!(clean_category(Some("patkii")).unwrap(), Some("patkii"));
        assert_eq!(clean_category(Some(" varit ")).unwrap(), Some("varit"));
        assert!(clean_category(Some("Patkii")).is_err(), "koodi, ei nimi");
        assert!(clean_category(Some("'; drop")).is_err());
        let codes: Vec<&str> = CATEGORIES.iter().map(|(c, _)| *c).collect();
        let mut uniq = codes.clone();
        uniq.sort();
        uniq.dedup();
        assert_eq!(uniq.len(), codes.len(), "koodit yksilöllisiä");
        assert!(codes.iter().all(|c| c.len() <= 40 && c.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')));
    }

    #[test]
    fn viesti_tai_valinta() {
        assert_eq!(report_message(Some(" Pysähtyi 45 min kohdalla "), Some("patkii")).unwrap(), "Pysähtyi 45 min kohdalla");
        assert_eq!(report_message(None, Some("patkii")).unwrap(), "Pätkii tai jää lataamaan");
        assert_eq!(report_message(Some("   "), Some("tekstitys")).unwrap(), "Tekstitys puuttuu tai väärin");
        assert!(report_message(None, None).is_err());
        assert!(report_message(Some(" "), None).is_err());
        assert!(report_message(Some(&"x".repeat(MESSAGE_MAX + 1)), Some("muu")).is_err(), "liian pitkä teksti ei muutu valinnaksi");
    }

    #[test]
    fn kuorma() {
        assert_eq!(parse_loadavg("1.19 1.37 1.33 2/1234 5678\n"), Some([1.19, 1.37, 1.33]));
        assert_eq!(parse_loadavg("1.0 x 2.0"), None);
        assert_eq!(parse_loadavg(""), None);
    }

    #[test]
    fn jellyfinin_istunnot() {
        let s = json!([
            { "DeviceId": "muu-laite", "TranscodingInfo": { "Framerate": 80.0 }, "NowPlayingItem": { "Id": "salainen", "Name": "Toisen elokuva" } },
            { "DeviceId": "oma", "PlayState": { "PlayMethod": "Transcode", "IsPaused": false, "PositionTicks": 27_000_000_000_i64 },
              "NowPlayingItem": { "Id": "abc" },
              "TranscodingInfo": { "Framerate": 18.5, "HardwareAccelerationType": "nvenc", "TranscodeReasons": ["VideoCodecNotSupported"], "UusiKentta": 1 } },
            { "DeviceId": "kolmas" }
        ]);
        let v = summarize_sessions(&s, Some("oma"));
        assert_eq!(v["muita_muunnoksia"], json!(1));
        assert_eq!(v["tama_laite"]["toistotapa"], json!("Transcode"));
        assert_eq!(v["tama_laite"]["kohta_s"], json!(2700));
        assert_eq!(v["tama_laite"]["kohde"], json!("abc"));
        assert_eq!(v["tama_laite"]["muunnos"]["Framerate"], json!(18.5));
        assert_eq!(v["tama_laite"]["muunnos"]["HardwareAccelerationType"], json!("nvenc"));
        assert_eq!(v["tama_laite"]["muunnos"]["muut_kentat"], json!(["UusiKentta"]));
        let text = v.to_string();
        assert!(!text.contains("salainen") && !text.contains("Toisen"), "muiden toistoista vain määrä");

        let none = summarize_sessions(&s, Some("ei-ole"));
        assert_eq!(none["tama_laite"], json!("ei toistoa"));
        assert_eq!(none["muita_muunnoksia"], json!(2), "oma laite ei toista: kaikki muunnokset ovat muiden");
        assert_eq!(summarize_sessions(&s, None)["tama_laite"], json!("ei tunnistetta"));
        assert_eq!(summarize_sessions(&json!({"virhe": 1}), Some("oma"))["muita_muunnoksia"], json!(0), "ei taulukko");
    }

    #[test]
    fn muistiinpano() {
        assert_eq!(clean_note("  ").unwrap(), None);
        assert_eq!(clean_note(" korjattu beta.12:ssa ").unwrap().as_deref(), Some("korjattu beta.12:ssa"));
        assert!(clean_note(&"x".repeat(NOTE_MAX + 1)).is_err());
    }
}
