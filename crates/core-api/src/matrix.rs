//! Matrix-ilmoitukset toiveista (beta.21, päätös 31.10.2026: MX1 = A, MX2 = a).
//!
//! Median oma bottitunnus (`@media:example.org`, MAS:n compat-tunnus ilman kirjautumissalasanaa) kertoo
//! tilin omistajalle hylkäyksestä ja kirjastoon tulosta, kuten Median etusivun ilmoitus:
//!
//! - **Yksi huone tiliä kohden**, jossa on vain botti ja tilin omistaja. Huone on salaamaton
//!   (`public_chat`-esiasetus: palvelimen oletussalaus koskee vain `private_chat`-huoneita), siihen
//!   pääsee vain kutsulla, se ei federoidu, ja vain botti voi kirjoittaa siihen.
//! - **Hylkäys** lähtee toivojan tilille, ellei hän päättänyt itse (oma tili) tai ellei toivoja ole
//!   ylläpitäjä ja hylkäys tehty Seerrissä. **Kirjastoon tulo** lähtee kaikille, myös ylläpitäjälle.
//! - Saman tilin useamman profiilin toiveet samasta elokuvasta = yksi viesti.
//! - Jos omistaja poistuu huoneesta tai hylkää kutsun, viestejä ei enää lähetetä eikä uutta huonetta
//!   luoda. Median ilmoitus toimii silti.
//! - Viesti yritetään uudelleen 10 minuutin välein seitsemän päivän ajan. Matrixin katko ei estä
//!   Median omaa ilmoitusta.
//! - Jos tilillä on Matrix-nimi mutta tunnusta ei vielä ole (ei kirjautunut Element X:llä), huonetta
//!   ei luoda; viesti odottaa.

use std::{collections::HashMap, time::Duration};

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    config::MatrixConfig,
    error::{AppError, AppResult},
    seerr::encode,
    state::AppState,
};

pub struct Matrix {
    http: reqwest::Client,
    base: String,
    token: String,
    server: String,
    /// Yksi lähetyskierros kerrallaan (taustatehtävä ja hylkäyksen jälkeinen kierros).
    lock: tokio::sync::Mutex<()>,
}

impl Matrix {
    pub fn new(cfg: &MatrixConfig) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("media-ydin/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self {
            http,
            base: cfg.url.as_str().trim_end_matches('/').to_string(),
            token: cfg.token.clone(),
            server: cfg.server_name.clone(),
            lock: tokio::sync::Mutex::new(()),
        })
    }

    pub fn user_id(&self, localpart: &str) -> String {
        format!("@{localpart}:{}", self.server)
    }

    async fn call(&self, method: Method, path: &str, body: Option<&Value>) -> AppResult<(StatusCode, Value)> {
        let mut rb = self.http.request(method, format!("{}/_matrix/client/v3{path}", self.base)).bearer_auth(&self.token);
        if let Some(b) = body {
            rb = rb.json(b);
        }
        let r = rb.send().await.map_err(|e| AppError::Upstream(format!("Matrix: {}", e.without_url())))?;
        let status = r.status();
        let bytes = r.bytes().await.map_err(|e| AppError::Upstream(format!("Matrix: {}", e.without_url())))?;
        Ok((status, serde_json::from_slice(&bytes).unwrap_or(Value::Null)))
    }

    fn fail(what: &str, status: StatusCode, v: &Value) -> AppError {
        let code = v.get("errcode").and_then(Value::as_str).unwrap_or("");
        AppError::Upstream(format!("Matrix {what}: {status} {code}"))
    }

    /// Bottitunnuksen oma Matrix-tunnus (käynnistyksen tarkistus).
    pub async fn whoami(&self) -> AppResult<String> {
        let (status, v) = self.call(Method::GET, "/account/whoami", None).await?;
        if !status.is_success() {
            return Err(Self::fail("whoami", status, &v));
        }
        Ok(v.get("user_id").and_then(Value::as_str).unwrap_or("").to_string())
    }

    /// Onko tunnus olemassa (profiili löytyy). Matrix-tunnus syntyy vasta ensimmäisestä kirjautumisesta
    /// Element X:llä, joten tilillä voi olla Matrix-nimi ilman tunnusta. Kutsu olemattomalle
    /// tunnukselle epäonnistuisi ja jättäisi huoneen, jossa on vain botti.
    pub async fn user_exists(&self, user: &str) -> AppResult<bool> {
        let (status, v) = self.call(Method::GET, &format!("/profile/{}", encode(user)), None).await?;
        if status.is_success() {
            return Ok(true);
        }
        if status == StatusCode::NOT_FOUND {
            return Ok(false);
        }
        Err(Self::fail("profiili", status, &v))
    }

    /// Uusi huone vain botille ja käyttäjälle `user`.
    pub async fn create_room(&self, user: &str) -> AppResult<String> {
        let (status, v) = self.call(Method::POST, "/createRoom", Some(&room_body(user))).await?;
        if !status.is_success() {
            return Err(Self::fail("createRoom", status, &v));
        }
        v.get("room_id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| AppError::Upstream("Matrix createRoom: ei room_id:tä".into()))
    }

    /// Käyttäjän jäsenyys huoneessa (`join`, `invite`, `leave`, `ban`); `None` = ei tietoa.
    pub async fn membership(&self, room: &str, user: &str) -> AppResult<Option<String>> {
        let path = format!("/rooms/{}/state/m.room.member/{}", encode(room), encode(user));
        let (status, v) = self.call(Method::GET, &path, None).await?;
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(Self::fail("jäsenyys", status, &v));
        }
        Ok(v.get("membership").and_then(Value::as_str).map(str::to_string))
    }

    /// Ilmoitus (`m.notice`). Sama `txn` = sama viesti, vaikka pyyntö toistuisi.
    pub async fn send_notice(&self, room: &str, txn: &str, text: &Message) -> AppResult<()> {
        let path = format!("/rooms/{}/send/m.room.message/{}", encode(room), encode(txn));
        let body = json!({
            "msgtype": "m.notice",
            "body": text.plain,
            "format": "org.matrix.custom.html",
            "formatted_body": text.html,
        });
        let (status, v) = self.call(Method::PUT, &path, Some(&body)).await?;
        if !status.is_success() {
            return Err(Self::fail("viesti", status, &v));
        }
        Ok(())
    }
}

/// Huoneen luonti: salaamaton (`public_chat`), mutta liittyminen vain kutsulla, ei federaatiota eikä
/// hakemistoa, ja vain botti voi kirjoittaa.
fn room_body(user: &str) -> Value {
    json!({
        "preset": "public_chat",
        "visibility": "private",
        "name": "Media",
        "topic": "Median ilmoitukset toiveistasi: hylkäys ja kirjastoon tulo. Viestit näkyvät myös Mediassa. Vastauksia ei lueta.",
        "invite": [user],
        "is_direct": true,
        "creation_content": { "m.federate": false },
        "initial_state": [
            { "type": "m.room.join_rules", "state_key": "", "content": { "join_rule": "invite" } },
            { "type": "m.room.history_visibility", "state_key": "", "content": { "history_visibility": "shared" } },
            { "type": "m.room.guest_access", "state_key": "", "content": { "guest_access": "forbidden" } }
        ],
        "power_level_content_override": { "events_default": 50, "invite": 100, "state_default": 100 }
    })
}

/// Authentikin väite `matrix_localpart` Matrix-nimeksi; tyhjä tai kelvoton = `None`.
pub fn localpart(claim: Option<&str>) -> Option<String> {
    let s = claim?.trim();
    let ok = !s.is_empty()
        && s.len() <= 64
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'=' | b'/' | b'+' | b'-'));
    ok.then(|| s.to_string())
}

pub struct Message {
    pub plain: String,
    pub html: String,
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Viestin teksti. `profiles` = toivoneet profiilit, `link` = Median kohde (kirjastoon tulo).
pub fn message(status: &str, title: &str, year: Option<i32>, profiles: &[String], reason: Option<&str>, link: Option<&str>) -> Message {
    let name = match year {
        Some(y) => format!("{title} ({y})"),
        None => title.to_string(),
    };
    let who = profiles.join(", ");
    if status == "hylatty" {
        let reason = reason.unwrap_or("ei kerrottu");
        Message {
            plain: format!("Toive hylättiin: {name}\nToivoja: {who}\nSyy: {reason}"),
            html: format!(
                "Toive hylättiin: <b>{}</b><br>Toivoja: {}<br>Syy: {}",
                esc(&name),
                esc(&who),
                esc(reason).replace('\n', "<br>")
            ),
        }
    } else {
        let (plain_link, html_link) = match link {
            Some(l) => (format!("\nKatso: {l}"), format!("<br><a href=\"{}\">Katso Mediassa</a>", esc(l))),
            None => (String::new(), String::new()),
        };
        Message {
            plain: format!("Nyt katsottavissa: {name}\nToivoja: {who}{plain_link}"),
            html: format!("Nyt katsottavissa: <b>{}</b><br>Toivoja: {}{html_link}", esc(&name), esc(&who)),
        }
    }
}

struct Pending {
    ids: Vec<Uuid>,
    account: Uuid,
    status: String,
    title: String,
    year: Option<i32>,
    profiles: Vec<String>,
    reason: Option<String>,
    item: Option<String>,
    skip_own: bool,
    wait_item: bool,
    localpart: Option<String>,
}

async fn mark(state: &AppState, ids: &[Uuid], status: &str) {
    if let Err(e) = sqlx::query("update toive set matrix_sent_status = $2, matrix_sent_at = now() where id = any($1)")
        .bind(ids)
        .bind(status)
        .execute(&state.db)
        .await
    {
        tracing::warn!(virhe = %e, "Matrix-ilmoituksen kirjaus");
    }
}

/// Lähettämättömät hylkäykset ja kirjastoon tulot. Virheet kirjataan; seuraava kierros yrittää uudelleen.
pub async fn deliver(state: &AppState) {
    let Some(m) = state.matrix.as_ref() else {
        return;
    };
    let _vuoro = m.lock.lock().await;
    // beta.22.1: kirjastoon tulo odottaa Jellyfinin kohdetta (Katso-linkki) enintään `ITEM_WAIT_SQL`
    // (ennen 1 h). Toiveiden synkronointi käynnistää skannauksen, joten kohde löytyy yleensä minuuteissa.
    let rows = match sqlx::query(&format!(
        r#"select t.id, t.account_id, t.kind, t.tmdb_id, t.title, t.year, t.profile_name, t.status, t.reason, t.item_id,
                  coalesce(t.decided_by = t.account_id, false) as own_decision,
                  (t.decided_by is null) as no_decider,
                  ('admin' = any(a.roles)) as admin,
                  a.matrix_localpart,
                  (t.status = 'kirjastossa' and t.item_id is null and t.available_at > now() - interval '{wait}') as wait_item
             from toive t
             join account a on a.id = t.account_id
            where t.status in ('hylatty', 'kirjastossa')
              and t.matrix_sent_status is distinct from t.status
              and coalesce(t.available_at, t.decided_at, t.created_at) > now() - interval '7 days'
            order by coalesce(t.available_at, t.decided_at, t.created_at), t.created_at
            limit 200"#,
        wait = crate::toiveet::ITEM_WAIT_SQL
    ))
    .fetch_all(&state.db)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "Matrix-ilmoitukset: kanta");
            return;
        }
    };
    // Ryhmät (tili, media, tila) saapumisjärjestyksessä.
    let mut order: Vec<(Uuid, String, i32, String)> = Vec::new();
    let mut groups: HashMap<(Uuid, String, i32, String), Pending> = HashMap::new();
    for r in &rows {
        let (Ok(id), Ok(account), Ok(kind), Ok(tmdb), Ok(status)) = (
            r.try_get::<Uuid, _>("id"),
            r.try_get::<Uuid, _>("account_id"),
            r.try_get::<String, _>("kind"),
            r.try_get::<i32, _>("tmdb_id"),
            r.try_get::<String, _>("status"),
        ) else {
            continue;
        };
        let profile: String = r.try_get("profile_name").unwrap_or_default();
        let key = (account, kind, tmdb, status.clone());
        if let Some(g) = groups.get_mut(&key) {
            g.ids.push(id);
            if !g.profiles.contains(&profile) {
                g.profiles.push(profile);
            }
            continue;
        }
        let own: bool = r.try_get("own_decision").unwrap_or(false);
        let no_decider: bool = r.try_get("no_decider").unwrap_or(false);
        let admin: bool = r.try_get("admin").unwrap_or(false);
        order.push(key.clone());
        groups.insert(
            key,
            Pending {
                ids: vec![id],
                account,
                skip_own: status == "hylatty" && (own || (no_decider && admin)),
                status,
                title: r.try_get("title").unwrap_or_default(),
                year: r.try_get("year").unwrap_or(None),
                profiles: vec![profile],
                reason: r.try_get("reason").unwrap_or(None),
                item: r.try_get("item_id").unwrap_or(None),
                wait_item: r.try_get("wait_item").unwrap_or(false),
                localpart: r.try_get("matrix_localpart").unwrap_or(None),
            },
        );
    }
    let mut sent = 0usize;
    for key in order {
        let Some(g) = groups.remove(&key) else { continue };
        if g.skip_own {
            mark(state, &g.ids, &g.status).await;
            continue;
        }
        // Tilillä ei (vielä) Matrix-nimeä: odotetaan seuraavaa kirjautumista (enintään 7 vrk).
        let Some(lp) = g.localpart.as_deref() else { continue };
        if g.wait_item {
            continue; // Katso-linkki puuttuu vielä: Jellyfin ei ole ehtinyt löytää kohdetta.
        }
        let user = m.user_id(lp);
        let room = match room_for(state, m, g.account, &user).await {
            Ok(Room::Ready(r)) => r,
            Ok(Room::Closed) => {
                mark(state, &g.ids, &g.status).await;
                continue;
            }
            // Tunnus syntyy ensimmäisestä Matrix-kirjautumisesta; viesti odottaa (enintään 7 vrk).
            Ok(Room::NoUser) => continue,
            Err(e) => {
                tracing::warn!(virhe = %e, "Matrix-huone");
                if is_auth_error(&e) {
                    return;
                }
                continue;
            }
        };
        let link = g.item.as_deref().map(|i| format!("{}/kohde/{i}", state.cfg.public_origin()));
        let text = message(&g.status, &g.title, g.year, &g.profiles, g.reason.as_deref(), link.as_deref());
        let txn = format!("toive-{}-{}", g.ids[0].simple(), g.status);
        match m.send_notice(&room, &txn, &text).await {
            Ok(()) => {
                mark(state, &g.ids, &g.status).await;
                sent += 1;
                tracing::info!(tapahtuma = "matrix_ilmoitus", tila = %g.status, toiveita = g.ids.len(), "Matrix-ilmoitus lähetetty");
            }
            Err(e) => {
                tracing::warn!(virhe = %e, "Matrix-ilmoitus");
                if is_auth_error(&e) {
                    return;
                }
            }
        }
    }
    if sent > 0 {
        tracing::debug!(lahetetty = sent, "Matrix-ilmoituskierros");
    }
}

/// Ilmoitus tilin omistajalle tämän huoneeseen (beta.27: ylläpitäjälle uudesta kanavapalvelimesta).
/// `Ok(true)` = lähetetty; `Ok(false)` = huone suljettu tai Matrix-tunnusta ei vielä ole.
pub(crate) async fn notice_account(state: &AppState, account: Uuid, localpart: &str, txn: &str, text: &Message) -> AppResult<bool> {
    let Some(m) = state.matrix.as_ref() else {
        return Ok(false);
    };
    let _vuoro = m.lock.lock().await;
    let user = m.user_id(localpart);
    match room_for(state, m, account, &user).await? {
        Room::Ready(room) => {
            m.send_notice(&room, txn, text).await?;
            Ok(true)
        }
        Room::Closed | Room::NoUser => Ok(false),
    }
}

fn is_auth_error(e: &AppError) -> bool {
    matches!(e, AppError::Upstream(s) if s.contains("401") || s.contains("M_UNKNOWN_TOKEN"))
}

enum Room {
    Ready(String),
    /// Omistaja poistui huoneesta tai hylkäsi kutsun: ei viestejä.
    Closed,
    /// Matrix-tunnusta ei (vielä) ole: odotetaan.
    NoUser,
}

/// Tilin huone: olemassa oleva (jos omistaja ei ole poistunut) tai uusi.
async fn room_for(state: &AppState, m: &Matrix, account: Uuid, user: &str) -> AppResult<Room> {
    let row = sqlx::query("select matrix_user, room_id, closed_at is not null as closed from matrix_huone where account_id = $1")
        .bind(account)
        .fetch_optional(&state.db)
        .await?;
    if let Some(r) = row {
        let old_user: String = r.try_get("matrix_user")?;
        let room: String = r.try_get("room_id")?;
        let closed: bool = r.try_get("closed")?;
        if old_user == user {
            if closed {
                return Ok(Room::Closed);
            }
            match m.membership(&room, user).await?.as_deref() {
                Some("leave") | Some("ban") => {
                    sqlx::query("update matrix_huone set closed_at = now() where account_id = $1")
                        .bind(account)
                        .execute(&state.db)
                        .await?;
                    tracing::info!(huone = %room, "Matrix: omistaja poistui huoneesta, ilmoitukset loppuvat");
                    return Ok(Room::Closed);
                }
                _ => return Ok(Room::Ready(room)),
            }
        }
        // Tilin Matrix-nimi vaihtui: uusi huone uudelle tunnukselle.
    }
    if !m.user_exists(user).await? {
        return Ok(Room::NoUser);
    }
    let room = m.create_room(user).await?;
    sqlx::query(
        r#"insert into matrix_huone (account_id, matrix_user, room_id) values ($1, $2, $3)
           on conflict (account_id) do update set matrix_user = excluded.matrix_user, room_id = excluded.room_id,
                                                  created_at = now(), closed_at = null"#,
    )
    .bind(account)
    .bind(user)
    .bind(&room)
    .execute(&state.db)
    .await?;
    tracing::info!(huone = %room, kayttaja = %user, "Matrix-huone luotu");
    Ok(Room::Ready(room))
}

/// Käynnistyksen tarkistus lokiin: kenen nimissä viestit lähtevät.
pub async fn check(state: AppState) {
    let Some(m) = state.matrix.as_ref() else {
        return;
    };
    match m.whoami().await {
        Ok(me) => tracing::info!(botti = %me, "Matrix-ilmoitukset käytössä"),
        Err(e) => tracing::warn!(virhe = %e, "Matrix-ilmoitukset: bottitunnus ei kelpaa"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_nimi_vaitteesta() {
        assert_eq!(localpart(Some("aino")).as_deref(), Some("aino"));
        assert_eq!(localpart(Some(" onni ")).as_deref(), Some("onni"));
        assert_eq!(localpart(Some("")), None);
        assert_eq!(localpart(None), None);
        assert_eq!(localpart(Some("Aino")), None);
        assert_eq!(localpart(Some("@aino:example.org")), None);
        assert_eq!(localpart(Some(&"a".repeat(65))), None);
    }

    #[test]
    fn viestin_teksti() {
        let p = vec!["Lapset".to_string(), "Aino".to_string()];
        let m = message("hylatty", "Saw <X>", Some(2004), &p, Some("Ei sovi\nikärajaan"), None);
        assert_eq!(m.plain, "Toive hylättiin: Saw <X> (2004)\nToivoja: Lapset, Aino\nSyy: Ei sovi\nikärajaan");
        assert!(m.html.contains("<b>Saw &lt;X&gt; (2004)</b>"));
        assert!(m.html.contains("Ei sovi<br>ikärajaan"));
        let m = message("kirjastossa", "Bambi", None, &p[..1], None, Some("https://media.example/kohde/ab\"c"));
        assert_eq!(m.plain, "Nyt katsottavissa: Bambi\nToivoja: Lapset\nKatso: https://media.example/kohde/ab\"c");
        assert!(m.html.contains("href=\"https://media.example/kohde/ab&quot;c\""));
        let m = message("kirjastossa", "Bambi", None, &p[..1], None, None);
        assert!(!m.plain.contains("Katso"));
    }

    #[test]
    fn huone_salaamaton_ja_suljettu() {
        let b = room_body("@aino:example.org");
        assert_eq!(b["preset"], "public_chat");
        assert_eq!(b["creation_content"]["m.federate"], false);
        assert_eq!(b["initial_state"][0]["content"]["join_rule"], "invite");
        assert_eq!(b["invite"][0], "@aino:example.org");
        assert_eq!(b["power_level_content_override"]["events_default"], 50);
    }
}
