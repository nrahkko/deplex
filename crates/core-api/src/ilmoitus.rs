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

/// 0.10.0: kehitysidean aihe (vapaaehtoinen). Englanninkielinen nimi välitykseen (GitHub-issuen otsikko).
pub const IDEA_TOPICS: [(&str, &str); 7] = [
    ("katselu", "Watching and the player"),
    ("suora_tv", "Live TV"),
    ("profiilit", "Profiles and family"),
    ("kirjastot", "Libraries and search"),
    ("sovellukset", "TV and phone apps"),
    ("yllapito", "Administration and installing"),
    ("muu", "Something else"),
];

/// Vikojen valintojen englanninkieliset nimet välitykseen (samat koodit kuin `CATEGORIES`).
const CATEGORY_EN: [(&str, &str); 15] = [
    ("ei_ala", "Playback does not start"),
    ("patkii", "Stutters or keeps loading"),
    ("nykii", "Picture judders or skips"),
    ("epatarkka", "Blurry or blocky picture"),
    ("varit", "Wrong colours or too dark"),
    ("aani", "Sound missing, wrong or crackling"),
    ("tahdistus", "Sound and picture out of sync"),
    ("tekstitys", "Subtitles missing or wrong"),
    ("kelaus", "Seeking or resume position"),
    ("kanava", "Channel or guide"),
    ("kaatuu", "App crashes or freezes"),
    ("hidas", "Slow or unresponsive"),
    ("puuttuu", "Something is missing"),
    ("kirjautuminen", "Sign-in, profile or PIN"),
    ("muu", "Something else"),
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
    /// 0.10.0: `vika` (oletus) tai `idea`.
    #[serde(default)]
    kind: Option<String>,
}

/// `POST /api/ilmoitukset`
pub async fn create(State(state): State<AppState>, auth: Auth, headers: HeaderMap, Json(mut body): Json<NewReport>) -> AppResult<Json<Value>> {
    let idea = match body.kind.as_deref().unwrap_or("vika") {
        "vika" => false,
        "idea" => true,
        _ => return Err(AppError::BadRequest("tuntematon laji".into())),
    };
    if idea {
        // Kehitysidea: teksti pakollinen, aihe vapaaehtoinen, ei teknisiä tietoja eikä sivua.
        let topic = clean_idea_topic(body.category.as_deref())?;
        let message = clean_message(body.message.as_deref().unwrap_or(""))?;
        body.page = None;
        body.item_id = None;
        body.context = None;
        return tallenna_idea(&state, &auth, &message, topic).await;
    }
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

/// Kehitysidean aihe: puuttuva tai tyhjä = ei aihetta; tuntematon koodi on virhe.
pub fn clean_idea_topic(raw: Option<&str>) -> AppResult<Option<&'static str>> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(c) => IDEA_TOPICS
            .iter()
            .find(|(code, _)| *code == c)
            .map(|(code, _)| Some(*code))
            .ok_or_else(|| AppError::BadRequest("tuntematon aihe".into())),
    }
}

async fn tallenna_idea(state: &AppState, auth: &Auth, message: &str, topic: Option<&str>) -> AppResult<Json<Value>> {
    let recent: i64 =
        sqlx::query_scalar("select count(*) from bug_report where account_id = $1 and created_at > now() - interval '1 hour'")
            .bind(auth.account.id)
            .fetch_one(&state.db)
            .await?;
    if recent >= PER_HOUR {
        return Err(AppError::TooMany("liian monta ilmoitusta tunnin sisällä"));
    }
    let id: Uuid = sqlx::query_scalar(
        r#"insert into bug_report (account_id, profile_id, account_name, profile_name, client_kind,
                                   message, app_version, category, kind)
           values ($1, $2, $3, $4, $5, $6, $7, $8, 'idea')
           returning id"#,
    )
    .bind(auth.account.id)
    .bind(auth.profile.as_ref().map(|p| p.id))
    .bind(&auth.account.display_name)
    .bind(auth.profile.as_ref().map(|p| p.name.clone()))
    .bind(if auth.is_device() { "laite" } else { "selain" })
    .bind(message)
    .bind(env!("CARGO_PKG_VERSION"))
    .bind(topic)
    .fetch_one(&state.db)
    .await?;
    tracing::info!(tapahtuma = "kehitysidea", ilmoitus = %id, aihe = topic.unwrap_or("-"), "kehitysidea vastaanotettu");
    Ok(Json(json!({ "id": id })))
}

// ------------------------------------------------------------------ ylläpito

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    tila: Option<String>,
    /// 0.10.0: `vika` (oletus) tai `idea`.
    #[serde(default)]
    laji: Option<String>,
}

/// `GET /api/admin/ilmoitukset?tila=avoimet|kaikki|<tila>`
pub async fn list(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Query(q): Query<ListQuery>) -> AppResult<Json<Value>> {
    // beta.20: vain pääprofiili (ylläpitäjätilin lapsiprofiili ei näe eikä muuta ilmoituksia).
    crate::toiveet::require_owner(&auth)?;
    let filter = list_filter(q.tila.as_deref())?;
    let laji = match q.laji.as_deref().unwrap_or("vika") {
        "vika" => "vika",
        "idea" => "idea",
        _ => return Err(AppError::BadRequest("tuntematon laji".into())),
    };
    let rows = sqlx::query(
        r#"select id, created_at, account_name, profile_name, client_kind, message, page, item_id,
                  app_version, user_agent, context, status, note, handled_at, category, kind, forwarded_at
             from bug_report
            where kind = $3
              and ($1 = 'kaikki'
                   or ($1 = 'avoimet' and status in ('uusi', 'tutkitaan'))
                   or status = $1)
            order by created_at desc
            limit $2"#,
    )
    .bind(filter)
    .bind(LIST_LIMIT)
    .bind(laji)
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
        let kind: String = r.try_get("kind")?;
        let forwarded: Option<OffsetDateTime> = r.try_get("forwarded_at")?;
        reports.push(json!({
            "kind": kind,
            "forwardedAt": forwarded.and_then(rfc3339),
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

    let counts: Vec<(String, i64)> = sqlx::query_as("select status, count(*) from bug_report where kind = $1 group by status")
        .bind(laji)
        .fetch_all(&state.db)
        .await?;
    let mut by_status = Map::new();
    for s in STATUSES {
        let n = counts.iter().find(|(k, _)| k == s).map(|(_, n)| *n).unwrap_or(0);
        by_status.insert(s.to_string(), json!(n));
    }
    // Avoimet lajeittain välilehtiä varten.
    let open: Vec<(String, String, i64)> =
        sqlx::query_as("select kind, status, count(*) from bug_report where status in ('uusi', 'tutkitaan') group by kind, status")
            .fetch_all(&state.db)
            .await?;
    let avoimet = |k: &str| open.iter().filter(|(x, _, _)| x == k).map(|(_, _, n)| *n).sum::<i64>();
    let uudet = |k: &str| open.iter().filter(|(x, st, _)| x == k && st == "uusi").map(|(_, _, n)| *n).sum::<i64>();
    Ok(Json(json!({
        "reports": reports,
        "counts": by_status,
        "open": { "vika": avoimet("vika"), "idea": avoimet("idea") },
        "new": { "vika": uudet("vika"), "idea": uudet("idea") },
        "limit": LIST_LIMIT,
        "feedback": state.cfg.feedback_repo.is_some(),
    })))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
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

// ------------------------------------------------------------------ välitys kehittäjille (0.10.0)

/// Tekniset tiedot, jotka saa välittää: vain nämä ylimmän tason avaimet (ei sivun polkua, kohdetta,
/// aikavyöhykettä, teemaa eikä nimiä).
const VALITETTAVAT: [&str; 11] =
    ["versio", "reitti", "naytto", "kieli", "verkossa", "istunto", "profiilityyppi", "laite", "soitin", "tapahtumat", "palvelin"];
/// Avaimet, jotka poistetaan kaikilta tasoilta (nimet, nimikkeet, osoitteet, tunnisteet).
const POISTETTAVAT: [&str; 18] = [
    "nimi", "name", "title", "otsikko", "kohde", "item", "itemid", "seriesname", "kanava", "channel", "channelname",
    "url", "osoite", "ip", "kayttaja", "user", "polku", "path",
];
const VALITYS_TEKSTI_MAX: usize = 1500;
const VALITYS_TIEDOT_MAX: usize = 2500;

pub fn peita_merkkijono(s: &str) -> String {
    use std::sync::LazyLock;
    static URL: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?i)\b(?:https?|wss?)://[^\s\x22]+").expect("regex"));
    static UUID: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)\b[0-9a-f]{8}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{12}\b").expect("regex"));
    static IP: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"\b\d{1,3}(?:\.\d{1,3}){3}\b").expect("regex"));
    let s = URL.replace_all(s, "<url>");
    let s = UUID.replace_all(&s, "<id>");
    IP.replace_all(&s, "<ip>").into_owned()
}

/// Rekursiivinen siivous: poistettavat avaimet pois, merkkijonoista osoitteet ja tunnisteet pois.
fn siivoa(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(k, _)| !POISTETTAVAT.contains(&k.to_lowercase().as_str()))
                .map(|(k, v)| (k.clone(), siivoa(v)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(siivoa).collect()),
        Value::String(s) => Value::String(peita_merkkijono(s)),
        x => x.clone(),
    }
}

/// Välitettävät tekniset tiedot ilman henkilötietoja (luettavana JSONina, katkaistuna).
pub fn valitettavat_tiedot(context: &Value) -> String {
    let mut out = Map::new();
    if let Value::Object(m) = context {
        for k in VALITETTAVAT {
            if let Some(v) = m.get(k) {
                out.insert(k.to_string(), siivoa(v));
            }
        }
    }
    if out.is_empty() {
        return String::new();
    }
    let s = serde_json::to_string_pretty(&Value::Object(out)).unwrap_or_default();
    if s.chars().count() > VALITYS_TIEDOT_MAX { format!("{}\n…", truncate(&s, VALITYS_TIEDOT_MAX)) } else { s }
}

fn kentta(s: &str, max: usize) -> String {
    let s = peita_merkkijono(s);
    if s.chars().count() > max { format!("{}…", truncate(&s, max)) } else { s }
}

/// Valmis GitHub-lomake: (otsikko, kentät). Kenttien tunnisteet ovat `.github/ISSUE_TEMPLATE/*.yml`:n `id`:t.
pub fn valitys(kind: &str, category: Option<&str>, message: &str, version: &str, client: &str, context: &Value) -> (String, String, Vec<(&'static str, String)>) {
    let ensimmainen = message.lines().next().unwrap_or("").trim();
    let otsikon_teksti = |taulu: &[(&str, &str)]| -> String {
        category
            .and_then(|c| taulu.iter().find(|(k, _)| *k == c).map(|(_, en)| en.to_string()))
            .unwrap_or_else(|| kentta(ensimmainen, 70))
    };
    if kind == "idea" {
        let aihe = category.and_then(|c| IDEA_TOPICS.iter().find(|(k, _)| *k == c).map(|(_, en)| *en)).unwrap_or("");
        let otsikko = format!("[Idea] {}", kentta(ensimmainen, 70));
        let otsikko = if ensimmainen.is_empty() { format!("[Idea] {}", otsikon_teksti(&IDEA_TOPICS)) } else { otsikko };
        let kentat = vec![("idea", kentta(message, VALITYS_TEKSTI_MAX)), ("area", aihe.to_string()), ("version", version.to_string())];
        (otsikko, "idea.yml".into(), kentat)
    } else {
        let otsikko = format!("[Bug] {}", otsikon_teksti(&CATEGORY_EN));
        let mut tiedot = format!("Client: {}", if client == "laite" { "TV app" } else { "browser" });
        let tekniset = valitettavat_tiedot(context);
        if !tekniset.is_empty() {
            tiedot.push_str("\n\n```json\n");
            tiedot.push_str(&tekniset);
            tiedot.push_str("\n```");
        }
        let kentat = vec![("what", kentta(message, VALITYS_TEKSTI_MAX)), ("details", tiedot), ("version", version.to_string())];
        (otsikko, "bug.yml".into(), kentat)
    }
}

/// `GET /api/admin/ilmoitukset/{id}/kehittajille`: esikatselu ja GitHub-osoite. Ei lähetä mitään:
/// ylläpitäjä tarkistaa ja lähettää itse omalla GitHub-tunnuksellaan.
pub async fn kehittajille(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    crate::toiveet::require_owner(&auth)?;
    let repo = state.cfg.feedback_repo.clone().ok_or(AppError::NotFound)?;
    let r = sqlx::query("select kind, category, message, app_version, client_kind, context from bug_report where id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    let kind: String = r.try_get("kind")?;
    let category: Option<String> = r.try_get("category")?;
    let message: String = r.try_get("message")?;
    let version: String = r.try_get("app_version")?;
    let client: String = r.try_get("client_kind")?;
    let context: Value = r.try_get("context")?;
    let (title, template, fields) = valitys(&kind, category.as_deref(), &message, &version, &client, &context);
    let url = lomake(&repo, &template, &title, &fields)?;
    let fields: Vec<Value> = fields.into_iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| json!({ "id": k, "value": v })).collect();
    Ok(Json(json!({ "url": url, "title": title, "fields": fields, "repo": repo })))
}

/// Valmiiksi täytetyn GitHub-lomakkeen osoite (`.github/ISSUE_TEMPLATE/`).
pub fn lomake(repo: &str, template: &str, title: &str, fields: &[(&'static str, String)]) -> AppResult<String> {
    let mut url = reqwest::Url::parse(&format!("{repo}/issues/new")).map_err(|e| AppError::Internal(e.into()))?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("template", template);
        q.append_pair("title", title);
        for (k, v) in fields {
            if !v.is_empty() {
                q.append_pair(k, v);
            }
        }
    }
    Ok(url.into())
}

/// `POST /api/admin/ilmoitukset/{id}/kehittajille`: merkintä, että lomake avattiin.
pub async fn merkitse_valitetyksi(State(state): State<AppState>, AdminAuth(auth): AdminAuth, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    crate::toiveet::require_owner(&auth)?;
    let r = sqlx::query("update bug_report set forwarded_at = coalesce(forwarded_at, now()) where id = $1").bind(id).execute(&state.db).await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    db::audit(&state.db, Some(auth.account.id), None, "bug_report_forward", json!({ "id": id })).await;
    Ok(Json(json!({ "ok": true })))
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

    #[test]
    fn valitys_ilman_henkilotietoja() {
        let ctx = json!({
            "versio": "0.10.0",
            "reitti": "/katso/[id]",
            "aikavyohyke": "Europe/Helsinki",
            "teema": "tumma",
            "soitin": { "nimi": "Muumipeikko ja pyrstötähti", "virhe": "GET https://media.example.org/api/x failed", "kohde": "abc",
                        "itemId": "0123456789abcdef0123456789abcdef", "koodekki": "hevc", "lahde": "192.168.1.20 vastasi" },
            "tapahtumat": [{ "viesti": "id 3f2504e0-4f89-11d3-9a0c-0305e82c3301 ei löytynyt" }],
        });
        let (otsikko, pohja, kentat) = valitys("vika", Some("patkii"), "Pätkii illalla", "0.10.0", "selain", &ctx);
        assert_eq!(otsikko, "[Bug] Stutters or keeps loading");
        assert_eq!(pohja, "bug.yml");
        let tiedot = &kentat.iter().find(|(k, _)| *k == "details").unwrap().1;
        for kielletty in ["Muumipeikko", "Helsinki", "tumma", "media.example.org", "0123456789abcdef", "3f2504e0", "192.168.1.20", "\"abc\""] {
            assert!(!tiedot.contains(kielletty), "{kielletty} vuoti: {tiedot}");
        }
        assert!(tiedot.contains("hevc") && tiedot.contains("/katso/[id]") && tiedot.contains("<url>") && tiedot.contains("<ip>"), "{tiedot}");
    }

    #[test]
    fn idean_valitys() {
        let (otsikko, pohja, kentat) = valitys("idea", Some("suora_tv"), "Kanavalle oma järjestys\nperustelu", "0.10.0", "selain", &json!({}));
        assert_eq!(otsikko, "[Idea] Kanavalle oma järjestys");
        assert_eq!(pohja, "idea.yml");
        assert!(kentat.iter().any(|(k, v)| *k == "area" && v == "Live TV"));
        assert!(clean_idea_topic(Some("eiole")).is_err());
        assert_eq!(clean_idea_topic(Some(" ")).unwrap(), None);
    }

    #[test]
    fn palauterepo() {
        use crate::config::parse_feedback_repo;
        assert_eq!(parse_feedback_repo(None).as_deref(), Some("https://github.com/nrahkko/deplex"));
        assert_eq!(parse_feedback_repo(Some("")), None);
        assert_eq!(parse_feedback_repo(Some("https://github.com/joku/haara/")).as_deref(), Some("https://github.com/joku/haara"));
        assert_eq!(parse_feedback_repo(Some("https://evil.example/joku/haara")), None);
        assert_eq!(parse_feedback_repo(Some("https://github.com/a/b/c")), None);
    }

}
