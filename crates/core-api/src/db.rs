//! PostgreSQL: yhteyspooli, migraatiot ja kyselyt.
//!
//! Kyselyt tarkistetaan käännösaikana (`sqlx::query!`). Offline-käännöstä
//! varten metatiedot ovat hakemistossa `.sqlx/`.

use std::time::Duration;

use anyhow::Context;
use serde::Serialize;
use sqlx::{
    PgPool, Postgres, Transaction,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::config::Config;

pub async fn connect(cfg: &Config) -> anyhow::Result<PgPool> {
    let opts = PgConnectOptions::new()
        .host(&cfg.db_host)
        .port(cfg.db_port)
        .database(&cfg.db_name)
        .username(&cfg.db_user)
        .password(&cfg.db_password)
        .application_name("media-ydin");
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with(opts)
        .await
        .context("PostgreSQL-yhteys")?;
    sqlx::migrate!("./migrations").run(&pool).await.context("migraatiot")?;
    Ok(pool)
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Account {
    pub id: Uuid,
    pub oidc_sub: String,
    pub display_name: String,
    pub email: Option<String>,
    pub roles: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct Profile {
    pub id: Uuid,
    #[serde(skip)]
    pub account_id: Uuid,
    pub name: String,
    pub kind: String,
    pub avatar_color: String,
    #[serde(skip)]
    pub pin_hash: Option<String>,
    #[serde(skip)]
    pub failed_pin_attempts: i32,
    #[serde(with = "time::serde::rfc3339::option")]
    pub pin_locked_until: Option<OffsetDateTime>,
    #[serde(skip)]
    pub lockout_count: i32,
    pub max_rating: Option<String>,
    pub allowed_libraries: Vec<String>,
    pub theme: String,
    pub subtitle_size: String,
    /// Suora TV: null = profiilityypin oletus (ks. `Profile::live_tv_allowed`).
    pub live_tv: Option<bool>,
    #[serde(skip)]
    pub jf_user_id: Option<String>,
    #[serde(skip)]
    pub jf_secret: Option<Vec<u8>>,
}

impl Profile {
    pub fn is_owner(&self) -> bool {
        self.kind == "owner"
    }
    pub fn has_pin(&self) -> bool {
        self.pin_hash.is_some()
    }
    /// Saako profiili katsoa suoraa lähetystä. Lapsiprofiili vain, jos se on
    /// erikseen sallittu (päätös 19.10.2026).
    pub fn live_tv_allowed(&self) -> bool {
        match self.kind.as_str() {
            "child" => self.live_tv == Some(true),
            _ => self.live_tv != Some(false),
        }
    }
    /// Saako profiili ajastaa ja poistaa tallennuksia. Vain pää- ja aikuisprofiilit.
    pub fn live_tv_manage(&self) -> bool {
        self.kind != "child" && self.live_tv_allowed()
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Session {
    pub id: Uuid,
    pub account_id: Uuid,
    pub active_profile_id: Option<Uuid>,
    pub csrf_token: String,
    pub pin_verified_at: Option<OffsetDateTime>,
    pub auth_time: OffsetDateTime,
    pub via_reauth: bool,
    pub oidc_sid: Option<String>,
    pub last_seen_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    pub jf_token: Option<Vec<u8>>,
    pub jf_device_id: Option<String>,
    /// `selain` (eväste + CSRF) tai `laite` (Bearer, beta.10).
    pub kind: String,
}

impl Session {
    pub fn is_device(&self) -> bool {
        self.kind == KIND_DEVICE
    }
}

pub const KIND_BROWSER: &str = "selain";
pub const KIND_DEVICE: &str = "laite";

// ---------------------------------------------------------------- tilit

pub async fn upsert_account(
    pool: &PgPool,
    sub: &str,
    name: &str,
    email: Option<&str>,
    roles: &[String],
) -> sqlx::Result<Account> {
    sqlx::query_as!(
        Account,
        r#"insert into account (oidc_sub, display_name, email, roles, last_login_at)
           values ($1, $2, $3, $4, now())
           on conflict (oidc_sub) do update
              set display_name = excluded.display_name,
                  email = excluded.email,
                  roles = excluded.roles,
                  last_login_at = now()
           returning id, oidc_sub, display_name, email, roles"#,
        sub,
        name,
        email,
        roles
    )
    .fetch_one(pool)
    .await
}

pub async fn account_by_sub(pool: &PgPool, sub: &str) -> sqlx::Result<Option<Account>> {
    sqlx::query_as!(
        Account,
        "select id, oidc_sub, display_name, email, roles from account where oidc_sub = $1",
        sub
    )
    .fetch_optional(pool)
    .await
}

// ---------------------------------------------------------------- profiilit

pub async fn list_profiles(pool: &PgPool, account_id: Uuid) -> sqlx::Result<Vec<Profile>> {
    sqlx::query_as!(
        Profile,
        r#"select id, account_id, name, kind, avatar_color, pin_hash, failed_pin_attempts,
                  pin_locked_until, lockout_count, max_rating, allowed_libraries, theme, subtitle_size, live_tv,
                  jf_user_id, jf_secret
           from profile where account_id = $1
           order by (kind = 'owner') desc, created_at"#,
        account_id
    )
    .fetch_all(pool)
    .await
}

pub async fn get_profile(pool: &PgPool, account_id: Uuid, profile_id: Uuid) -> sqlx::Result<Option<Profile>> {
    sqlx::query_as!(
        Profile,
        r#"select id, account_id, name, kind, avatar_color, pin_hash, failed_pin_attempts,
                  pin_locked_until, lockout_count, max_rating, allowed_libraries, theme, subtitle_size, live_tv,
                  jf_user_id, jf_secret
           from profile where id = $1 and account_id = $2"#,
        profile_id,
        account_id
    )
    .fetch_optional(pool)
    .await
}

/// beta.43.2 (T3): kuvareitin rajaustieto ilman tiliä: lapsiprofiili tai ikäraja → rajattu, ja profiilin
/// Jellyfin-käyttäjä näkyvyystarkistukseen. Ajonaikainen kysely (ei `query!`), jotta .sqlx-välimuistia ei tarvitse
/// päivittää tätä yhtä kyselyä varten.
pub async fn profile_gate(pool: &PgPool, profile_id: Uuid) -> sqlx::Result<Option<crate::state::ProfileGate>> {
    let row: Option<(String, Option<String>, Option<String>)> =
        sqlx::query_as("select kind, max_rating, jf_user_id from profile where id = $1").bind(profile_id).fetch_optional(pool).await?;
    Ok(row.map(|(kind, max_rating, jf_user_id)| crate::state::ProfileGate { restricted: kind == "child" || max_rating.is_some(), jf_user_id }))
}

/// Lukitsee profiilirivin transaktion ajaksi, jotta rinnakkaiset PIN-yritykset
/// eivät ohita yrityslaskuria.
pub async fn lock_profile(
    tx: &mut Transaction<'_, Postgres>,
    account_id: Uuid,
    profile_id: Uuid,
) -> sqlx::Result<Option<Profile>> {
    sqlx::query_as!(
        Profile,
        r#"select id, account_id, name, kind, avatar_color, pin_hash, failed_pin_attempts,
                  pin_locked_until, lockout_count, max_rating, allowed_libraries, theme, subtitle_size, live_tv,
                  jf_user_id, jf_secret
           from profile where id = $1 and account_id = $2 for update"#,
        profile_id,
        account_id
    )
    .fetch_optional(&mut **tx)
    .await
}

pub async fn owner_profile(pool: &PgPool, account_id: Uuid) -> sqlx::Result<Option<Profile>> {
    sqlx::query_as!(
        Profile,
        r#"select id, account_id, name, kind, avatar_color, pin_hash, failed_pin_attempts,
                  pin_locked_until, lockout_count, max_rating, allowed_libraries, theme, subtitle_size, live_tv,
                  jf_user_id, jf_secret
           from profile where account_id = $1 and kind = 'owner'"#,
        account_id
    )
    .fetch_optional(pool)
    .await
}

/// Kaikki profiilit, joilla on Jellyfin-käyttäjä: käyttäjäpolitiikat päivitetään
/// käynnistyksessä, jotta uuden version rajaukset koskevat myös vanhoja profiileja.
pub async fn profiles_with_jellyfin(pool: &PgPool) -> sqlx::Result<Vec<Profile>> {
    sqlx::query_as!(
        Profile,
        r#"select id, account_id, name, kind, avatar_color, pin_hash, failed_pin_attempts,
                  pin_locked_until, lockout_count, max_rating, allowed_libraries, theme, subtitle_size, live_tv,
                  jf_user_id, jf_secret
           from profile where jf_user_id is not null order by created_at"#
    )
    .fetch_all(pool)
    .await
}

/// Yhdistetty kirjasto: profiilien kirjastovalinnoissa vanha tunniste korvataan uudella
/// (kaksoiskappaleet poistetaan). Palauttaa muutettujen profiilien määrän.
pub async fn replace_library(pool: &PgPool, from: &str, to: &str) -> sqlx::Result<u64> {
    let r = sqlx::query(
        r#"update profile
              set allowed_libraries = (select coalesce(array_agg(distinct x order by x), '{}')
                                         from unnest(array_replace(allowed_libraries, $1, $2)) as x)
            where $1 = any(allowed_libraries)"#,
    )
    .bind(from)
    .bind(to)
    .execute(pool)
    .await?;
    Ok(r.rows_affected())
}

// Profiilikuvat (beta.8). Ajonaikaiset kyselyt: taulu on oma, eikä profiilin kyselyihin kosketa.

/// Tilin profiilien kuvien versiot (muutoshetki millisekunteina) osoitteita varten.
pub async fn avatar_versions(pool: &PgPool, account_id: Uuid) -> sqlx::Result<Vec<(Uuid, i64)>> {
    sqlx::query_as(
        r#"select a.profile_id, (extract(epoch from a.updated_at) * 1000)::bigint
             from profile_avatar a join profile p on p.id = a.profile_id
            where p.account_id = $1"#,
    )
    .bind(account_id)
    .fetch_all(pool)
    .await
}

/// Kuva ja sen versio; vain saman tilin profiilille.
pub async fn get_avatar(pool: &PgPool, account_id: Uuid, profile_id: Uuid) -> sqlx::Result<Option<(Vec<u8>, i64)>> {
    sqlx::query_as(
        r#"select a.image, (extract(epoch from a.updated_at) * 1000)::bigint
             from profile_avatar a join profile p on p.id = a.profile_id
            where p.account_id = $1 and a.profile_id = $2"#,
    )
    .bind(account_id)
    .bind(profile_id)
    .fetch_optional(pool)
    .await
}

pub async fn set_avatar(pool: &PgPool, profile_id: Uuid, image: &[u8]) -> sqlx::Result<()> {
    sqlx::query(
        r#"insert into profile_avatar (profile_id, image) values ($1, $2)
           on conflict (profile_id) do update set image = excluded.image, updated_at = now()"#,
    )
    .bind(profile_id)
    .bind(image)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn delete_avatar(pool: &PgPool, profile_id: Uuid) -> sqlx::Result<bool> {
    let r = sqlx::query("delete from profile_avatar where profile_id = $1").bind(profile_id).execute(pool).await?;
    Ok(r.rows_affected() > 0)
}

pub async fn ensure_owner_profile(pool: &PgPool, account_id: Uuid, name: &str) -> sqlx::Result<Profile> {
    if let Some(p) = owner_profile(pool, account_id).await? {
        return Ok(p);
    }
    let name: String = name.chars().take(40).collect();
    let name = if name.trim().is_empty() { "Pääprofiili".to_string() } else { name };
    sqlx::query!(
        "insert into profile (account_id, name, kind) values ($1, $2, 'owner') on conflict do nothing",
        account_id,
        name
    )
    .execute(pool)
    .await?;
    owner_profile(pool, account_id).await?.ok_or(sqlx::Error::RowNotFound)
}

pub struct NewProfile<'a> {
    pub name: &'a str,
    pub kind: &'a str,
    pub avatar_color: &'a str,
    pub max_rating: Option<&'a str>,
    pub allowed_libraries: &'a [String],
    pub live_tv: Option<bool>,
}

pub async fn insert_profile(pool: &PgPool, account_id: Uuid, p: NewProfile<'_>) -> sqlx::Result<Profile> {
    sqlx::query_as!(
        Profile,
        r#"insert into profile (account_id, name, kind, avatar_color, max_rating, allowed_libraries, live_tv)
           values ($1, $2, $3, $4, $5, $6, $7)
           returning id, account_id, name, kind, avatar_color, pin_hash, failed_pin_attempts,
                     pin_locked_until, lockout_count, max_rating, allowed_libraries, theme, subtitle_size, live_tv,
                     jf_user_id, jf_secret"#,
        account_id,
        p.name,
        p.kind,
        p.avatar_color,
        p.max_rating,
        p.allowed_libraries,
        p.live_tv
    )
    .fetch_one(pool)
    .await
}

pub struct ProfileUpdate<'a> {
    pub name: &'a str,
    pub avatar_color: &'a str,
    pub max_rating: Option<&'a str>,
    pub allowed_libraries: &'a [String],
    pub live_tv: Option<bool>,
}

pub async fn update_profile(pool: &PgPool, profile_id: Uuid, u: ProfileUpdate<'_>) -> sqlx::Result<()> {
    sqlx::query!(
        r#"update profile set name = $2, avatar_color = $3, max_rating = $4, allowed_libraries = $5,
                  live_tv = $6, updated_at = now()
           where id = $1"#,
        profile_id,
        u.name,
        u.avatar_color,
        u.max_rating,
        u.allowed_libraries,
        u.live_tv
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn update_prefs(pool: &PgPool, profile_id: Uuid, theme: &str, subtitle_size: &str) -> sqlx::Result<()> {
    sqlx::query!(
        "update profile set theme = $2, subtitle_size = $3, updated_at = now() where id = $1",
        profile_id,
        theme,
        subtitle_size
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn delete_profile(pool: &PgPool, account_id: Uuid, profile_id: Uuid) -> sqlx::Result<bool> {
    let r = sqlx::query!(
        "delete from profile where id = $1 and account_id = $2 and kind <> 'owner'",
        profile_id,
        account_id
    )
    .execute(pool)
    .await?;
    Ok(r.rows_affected() == 1)
}

pub async fn set_pin(pool: &PgPool, profile_id: Uuid, hash: Option<&str>) -> sqlx::Result<()> {
    sqlx::query!(
        r#"update profile set pin_hash = $2, failed_pin_attempts = 0, pin_locked_until = null,
                  lockout_count = 0, updated_at = now()
           where id = $1"#,
        profile_id,
        hash
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn record_pin_failure(
    tx: &mut Transaction<'_, Postgres>,
    profile_id: Uuid,
    failed: i32,
    locked_until: Option<OffsetDateTime>,
    lockout_count: i32,
) -> sqlx::Result<()> {
    sqlx::query!(
        r#"update profile set failed_pin_attempts = $2, pin_locked_until = $3, lockout_count = $4
           where id = $1"#,
        profile_id,
        failed,
        locked_until,
        lockout_count
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn reset_pin_failures(tx: &mut Transaction<'_, Postgres>, profile_id: Uuid) -> sqlx::Result<()> {
    sqlx::query!(
        r#"update profile set failed_pin_attempts = 0, pin_locked_until = null, lockout_count = 0
           where id = $1"#,
        profile_id
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn set_profile_jellyfin(
    pool: &PgPool,
    profile_id: Uuid,
    jf_user_id: &str,
    jf_secret: &[u8],
) -> sqlx::Result<()> {
    sqlx::query!(
        "update profile set jf_user_id = $2, jf_secret = $3, updated_at = now() where id = $1",
        profile_id,
        jf_user_id,
        jf_secret
    )
    .execute(pool)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------- istunnot

pub struct NewSession<'a> {
    pub token_hash: &'a [u8],
    pub account_id: Uuid,
    pub csrf_token: &'a str,
    pub auth_time: OffsetDateTime,
    pub via_reauth: bool,
    pub oidc_sid: Option<&'a str>,
    pub user_agent: Option<&'a str>,
    pub expires_at: OffsetDateTime,
    pub kind: &'a str,
    pub device_name: Option<&'a str>,
}

pub async fn create_session(pool: &PgPool, s: NewSession<'_>) -> sqlx::Result<Session> {
    sqlx::query_as!(
        Session,
        r#"insert into session (token_hash, account_id, csrf_token, auth_time, via_reauth, oidc_sid, user_agent, expires_at,
                                kind, device_name)
           values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
           returning id, account_id, active_profile_id, csrf_token, pin_verified_at, auth_time, via_reauth, oidc_sid,
                     last_seen_at, expires_at, jf_token, jf_device_id, kind"#,
        s.token_hash,
        s.account_id,
        s.csrf_token,
        s.auth_time,
        s.via_reauth,
        s.oidc_sid,
        s.user_agent,
        s.expires_at,
        s.kind,
        s.device_name
    )
    .fetch_one(pool)
    .await
}

pub async fn find_session(pool: &PgPool, token_hash: &[u8]) -> sqlx::Result<Option<(Session, Account)>> {
    let row = sqlx::query!(
        r#"select s.id, s.account_id, s.active_profile_id, s.csrf_token, s.pin_verified_at, s.auth_time,
                  s.via_reauth, s.oidc_sid, s.last_seen_at, s.expires_at, s.jf_token, s.jf_device_id, s.kind,
                  a.oidc_sub, a.display_name, a.email, a.roles
           from session s join account a on a.id = s.account_id
           where s.token_hash = $1 and s.expires_at > now()"#,
        token_hash
    )
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| {
        (
            Session {
                id: r.id,
                account_id: r.account_id,
                active_profile_id: r.active_profile_id,
                csrf_token: r.csrf_token,
                pin_verified_at: r.pin_verified_at,
                auth_time: r.auth_time,
                via_reauth: r.via_reauth,
                oidc_sid: r.oidc_sid,
                last_seen_at: r.last_seen_at,
                expires_at: r.expires_at,
                jf_token: r.jf_token,
                jf_device_id: r.jf_device_id,
                kind: r.kind,
            },
            Account {
                id: r.account_id,
                oidc_sub: r.oidc_sub,
                display_name: r.display_name,
                email: r.email,
                roles: r.roles,
            },
        )
    }))
}

pub async fn session_by_id(pool: &PgPool, id: Uuid) -> sqlx::Result<Option<Session>> {
    sqlx::query_as!(
        Session,
        r#"select id, account_id, active_profile_id, csrf_token, pin_verified_at, auth_time, via_reauth, oidc_sid,
                  last_seen_at, expires_at, jf_token, jf_device_id, kind
           from session where id = $1 and expires_at > now()"#,
        id
    )
    .fetch_optional(pool)
    .await
}

pub async fn touch_session(pool: &PgPool, id: Uuid) -> sqlx::Result<()> {
    sqlx::query!("update session set last_seen_at = now() where id = $1", id).execute(pool).await?;
    Ok(())
}

pub async fn set_session_profile(
    pool: &PgPool,
    session_id: Uuid,
    profile_id: Option<Uuid>,
    pin_verified_at: Option<OffsetDateTime>,
    jf_token: Option<&[u8]>,
    jf_device_id: Option<&str>,
) -> sqlx::Result<()> {
    sqlx::query!(
        r#"update session set active_profile_id = $2, pin_verified_at = $3, jf_token = $4, jf_device_id = $5
           where id = $1"#,
        session_id,
        profile_id,
        pin_verified_at,
        jf_token,
        jf_device_id
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn set_pin_verified(pool: &PgPool, session_id: Uuid, at: OffsetDateTime) -> sqlx::Result<()> {
    sqlx::query!("update session set pin_verified_at = $2 where id = $1", session_id, at)
        .execute(pool)
        .await?;
    Ok(())
}


/// B15 (beta.43.6): Jellyfin-tunniste talteen vain, jos istunnon aktiivinen profiili on yhä sama. `false` = profiili
/// vaihtui (tai istunto päättyi) kirjautumisen aikana. Ajonaikainen kysely: ei vaadi kantaa käännösaikana.
pub async fn set_session_jf_token_for_profile(
    pool: &PgPool,
    session_id: Uuid,
    profile_id: Uuid,
    jf_token: &[u8],
    jf_device_id: &str,
) -> sqlx::Result<bool> {
    let r = sqlx::query("update session set jf_token = $3, jf_device_id = $4 where id = $1 and active_profile_id = $2")
        .bind(session_id)
        .bind(profile_id)
        .bind(jf_token)
        .bind(jf_device_id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() == 1)
}

pub struct EndedSession {
    pub id: Uuid,
    pub jf_token: Option<Vec<u8>>,
    pub jf_device_id: Option<String>,
}

pub async fn delete_session(pool: &PgPool, id: Uuid) -> sqlx::Result<Option<EndedSession>> {
    sqlx::query_as!(
        EndedSession,
        "delete from session where id = $1 returning id, jf_token, jf_device_id",
        id
    )
    .fetch_optional(pool)
    .await
}

pub async fn delete_sessions_by_sid(pool: &PgPool, sid: &str) -> sqlx::Result<Vec<EndedSession>> {
    sqlx::query_as!(
        EndedSession,
        "delete from session where oidc_sid = $1 returning id, jf_token, jf_device_id",
        sid
    )
    .fetch_all(pool)
    .await
}

pub async fn delete_sessions_by_account(pool: &PgPool, account_id: Uuid) -> sqlx::Result<Vec<EndedSession>> {
    sqlx::query_as!(
        EndedSession,
        "delete from session where account_id = $1 returning id, jf_token, jf_device_id",
        account_id
    )
    .fetch_all(pool)
    .await
}

/// Poistaa vanhentuneet ja tyhjäkäynnille jääneet istunnot.
pub async fn prune_sessions(pool: &PgPool, idle: Duration, device_idle: Duration) -> sqlx::Result<Vec<EndedSession>> {
    let idle_secs = idle.as_secs() as f64;
    let device_idle_secs = device_idle.as_secs() as f64;
    sqlx::query_as!(
        EndedSession,
        r#"delete from session
           where expires_at < now()
              or (kind = 'selain' and last_seen_at < now() - make_interval(secs => $1))
              or (kind = 'laite' and last_seen_at < now() - make_interval(secs => $2))
           returning id, jf_token, jf_device_id"#,
        idle_secs,
        device_idle_secs
    )
    .fetch_all(pool)
    .await
}

/// Profiilin istunnot, joilla on Jellyfin-tunniste (profiilin poistoa varten).
pub async fn sessions_with_profile(pool: &PgPool, profile_id: Uuid) -> sqlx::Result<Vec<EndedSession>> {
    sqlx::query_as!(
        EndedSession,
        "select id, jf_token, jf_device_id from session where active_profile_id = $1",
        profile_id
    )
    .fetch_all(pool)
    .await
}

// ---------------------------------------------------------------- muut

pub async fn audit(
    pool: &PgPool,
    account_id: Option<Uuid>,
    profile_id: Option<Uuid>,
    event: &str,
    detail: serde_json::Value,
) {
    let r = sqlx::query!(
        "insert into audit_log (account_id, profile_id, event, detail) values ($1, $2, $3, $4)",
        account_id,
        profile_id,
        event,
        detail
    )
    .execute(pool)
    .await;
    if let Err(e) = r {
        tracing::warn!(virhe = %e, tapahtuma = event, "audit-lokin kirjoitus epäonnistui");
    }
}

// ---------------------------------------------------------------- laitteet (beta.10)

pub struct NewPairing<'a> {
    pub code_hash: &'a [u8],
    pub poll_hash: &'a [u8],
    pub device_name: &'a str,
    pub client_ip: Option<&'a str>,
    pub expires_at: OffsetDateTime,
}

/// Avoimet (noutamattomat, voimassa olevat) pariliitokset: osoitteelta ja yhteensä.
pub async fn open_pairings(pool: &PgPool, client_ip: Option<&str>) -> sqlx::Result<(i64, i64)> {
    let r = sqlx::query!(
        r#"select count(*) filter (where client_ip is not distinct from $1) as "from_ip!",
                  count(*) as "total!"
           from device_pairing
           where expires_at > now() and fetched_at is null and rejected_at is null"#,
        client_ip
    )
    .fetch_one(pool)
    .await?;
    Ok((r.from_ip, r.total))
}

/// Uusi pariliitos. `None`, jos koodi tai kyselysalaisuus osui jo käytössä olevaan
/// (kutsuja arpoo uudet).
pub async fn insert_pairing(pool: &PgPool, p: NewPairing<'_>) -> sqlx::Result<Option<Uuid>> {
    sqlx::query_scalar!(
        r#"insert into device_pairing (code_hash, poll_hash, device_name, client_ip, expires_at)
           values ($1, $2, $3, $4, $5)
           on conflict do nothing
           returning id"#,
        p.code_hash,
        p.poll_hash,
        p.device_name,
        p.client_ip,
        p.expires_at
    )
    .fetch_optional(pool)
    .await
}

#[derive(Debug, Clone)]
pub struct Pairing {
    pub id: Uuid,
    pub device_name: String,
    pub expires_at: OffsetDateTime,
    pub approved_by: Option<Uuid>,
    pub approved_at: Option<OffsetDateTime>,
    pub rejected_at: Option<OffsetDateTime>,
    pub fetched_at: Option<OffsetDateTime>,
    /// Pyytäjän osoite (televisio) ja beta.52:n kioskimerkintä; beta.57: kioskikoodin hyväksyntä samasta verkosta.
    pub client_ip: Option<String>,
    pub kioski_istunto: Option<Uuid>,
}

pub async fn pairing_by_code(pool: &PgPool, code_hash: &[u8]) -> sqlx::Result<Option<Pairing>> {
    sqlx::query_as!(
        Pairing,
        r#"select id, device_name, expires_at, approved_by, approved_at, rejected_at, fetched_at, client_ip, kioski_istunto
           from device_pairing where code_hash = $1"#,
        code_hash
    )
    .fetch_optional(pool)
    .await
}

pub async fn pairing_by_poll(pool: &PgPool, poll_hash: &[u8]) -> sqlx::Result<Option<Pairing>> {
    sqlx::query_as!(
        Pairing,
        r#"select id, device_name, expires_at, approved_by, approved_at, rejected_at, fetched_at, client_ip, kioski_istunto
           from device_pairing where poll_hash = $1"#,
        poll_hash
    )
    .fetch_optional(pool)
    .await
}

/// Hyväksyntä tai hylkäys. Vain voimassa olevalle, ratkaisemattomalle pariliitokselle;
/// palauttaa false, jos tila ehti muuttua.
pub async fn decide_pairing(pool: &PgPool, id: Uuid, account_id: Uuid, approve: bool, name: &str) -> sqlx::Result<bool> {
    let r = sqlx::query!(
        r#"update device_pairing
           set approved_by = case when $3::bool then $2::uuid else null end,
               approved_at = case when $3::bool then now() else null end,
               rejected_at = case when $3::bool then null else now() end,
               device_name = $4
           where id = $1 and expires_at > now() and approved_at is null and rejected_at is null"#,
        id,
        account_id,
        approve,
        name
    )
    .execute(pool)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// Tunnisteen nouto: merkitsee pariliitoksen noudetuksi ja luo laitteen istunnon
/// samassa transaktiossa. Onnistuu vain kerran.
pub async fn claim_pairing(pool: &PgPool, id: Uuid, s: NewSession<'_>) -> sqlx::Result<Option<Session>> {
    let mut tx = pool.begin().await?;
    let claimed = sqlx::query_scalar!(
        r#"update device_pairing set fetched_at = now()
           where id = $1 and approved_by = $2 and approved_at is not null and fetched_at is null and expires_at > now()
           returning id"#,
        id,
        s.account_id
    )
    .fetch_optional(&mut *tx)
    .await?;
    if claimed.is_none() {
        tx.rollback().await?;
        return Ok(None);
    }
    let session = sqlx::query_as!(
        Session,
        r#"insert into session (token_hash, account_id, csrf_token, auth_time, via_reauth, oidc_sid, user_agent, expires_at,
                                kind, device_name)
           values ($1, $2, $3, $4, false, null, $5, $6, $7, $8)
           returning id, account_id, active_profile_id, csrf_token, pin_verified_at, auth_time, via_reauth, oidc_sid,
                     last_seen_at, expires_at, jf_token, jf_device_id, kind"#,
        s.token_hash,
        s.account_id,
        s.csrf_token,
        s.auth_time,
        s.user_agent,
        s.expires_at,
        s.kind,
        s.device_name
    )
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query!("update device_pairing set session_id = $2 where id = $1", id, session.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Some(session))
}

pub async fn delete_device(pool: &PgPool, account_id: Uuid, id: Uuid) -> sqlx::Result<Option<EndedSession>> {
    sqlx::query_as!(
        EndedSession,
        "delete from session where id = $1 and account_id = $2 and kind = 'laite' returning id, jf_token, jf_device_id",
        id,
        account_id
    )
    .fetch_optional(pool)
    .await
}

pub async fn delete_devices(pool: &PgPool, account_id: Uuid) -> sqlx::Result<Vec<EndedSession>> {
    sqlx::query_as!(
        EndedSession,
        "delete from session where account_id = $1 and kind = 'laite' returning id, jf_token, jf_device_id",
        account_id
    )
    .fetch_all(pool)
    .await
}

/// Vanhat pariliitokset pois vuorokauden kuluttua vanhenemisesta.
pub async fn prune_pairings(pool: &PgPool) -> sqlx::Result<u64> {
    let r = sqlx::query!("delete from device_pairing where expires_at < now() - interval '1 day'")
        .execute(pool)
        .await?;
    Ok(r.rows_affected())
}
