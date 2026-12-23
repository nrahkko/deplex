//! Asetukset-sivun uudistus (beta.33, päätös 2.11.2026): "asetukset sivua tulee kehittää, ainakin luokat
//! media soitin, yleiset, jellyfin, tilastot ja jos jotain muita … media liitännäiset, live tv/dvr jne."
//!
//! * **Mediasoitin** (profiili, `profile_player`): ääniraidan ja tekstityksen kieli, tekstityksen tila,
//!   seuraava jakso (automaattisesti, laskurin pituus) ja tekstityksen ulkoasu (tausta, väri; koko on
//!   profiilin `subtitle_size`). Kielet viedään profiilin Jellyfin-käyttäjälle, joka valitsee niiden
//!   mukaan oletusraidat (verkko ja TV); suoraan toistettavassa tiedostossa toinen ääniraita vaatii
//!   uudelleenpaketoinnin (`playback::start`). Laatu on laitekohtainen (selain).
//! * **Suora TV ja tallenteet**, **Liitännäiset** ja **Jellyfinin tehtävät** (pääprofiili, ylläpitäjä):
//!   tila ja toiminnot. Päätös 2.11.: palvelimen asetuksia ei muokata selaimesta; ne pysyvät
//!   compose-tiedostossa versionhallinnan ja paluun piirissä.

use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{
    auth::session::{AdminAuth, Auth},
    error::{AppError, AppResult},
    state::AppState,
    toiveet::require_owner,
};

/// Valittavat kielet (ISO 639-2), samat kuin käyttöliittymän kielinimissä (`item.languages`).
pub const KIELET: &[&str] = &[
    "fin", "sme", "swe", "nor", "dan", "isl", "eng", "deu", "fra", "spa", "ita", "por", "rus", "pol", "est", "nld", "jpn",
    "kor", "zho", "hin", "tha", "tur", "ara",
];
const TILAT: &[&str] = &["smart", "always", "forced", "off"];
const TAUSTAT: &[&str] = &["none", "shadow", "box"];
const VARIT: &[&str] = &["white", "yellow"];
/// Tekstityksen nosto ylöspäin, prosenttia videon korkeudesta (beta.42): normaali, hieman, ylemmäs, paljon ylemmäs.
pub const NOSTOT: &[i16] = &[0, 8, 16, 24];
/// Laskurin vaihtoehdot käyttöliittymässä (kanta sallii 5–60 s).
pub const LASKURIT: &[i32] = &[5, 10, 15, 30];
/// beta.46: mainosten ja alkutunnusten ohitus (`ask` = Ohita-painike, `skip` = ohitetaan itsestään, `off` = ei mitään).
pub const OHITUKSET: &[&str] = &["ask", "skip", "off"];

/// Profiilin soitinasetukset. Oletukset = käytös ennen beta.33:a.
#[derive(Clone, Debug, PartialEq)]
pub struct Soitin {
    /// Ensimmäinen ääniraidan kieli. `None` = oletus suomi (beta.43.4), `orig` = tiedoston oma oletus.
    pub audio_lang: Option<String>,
    /// beta.43.4: toinen ääniraidan kieli. `None` = oletus englanti, `none` = ei toista kieltä.
    pub audio_lang2: Option<String>,
    pub subtitle_lang: String,
    pub subtitle_mode: String,
    pub autoplay_next: bool,
    pub next_countdown_s: i32,
    pub subtitle_bg: String,
    pub subtitle_color: String,
    pub subtitle_lift: i16,
    /// beta.46: mainoskatkot tallenteissa.
    pub skip_ads: String,
    /// beta.46: alkutunnukset ja lopputekstit (Jellyfinin segmentit).
    pub skip_intros: String,
    /// beta.48: alkuteema (`oletus`, `pois`, `valmis`, `satunnainen`, `video:<uuid>`; ks. `alkuteema.rs`).
    pub alkuteema: String,
    /// beta.48: ylläpitäjän tiedotekortit ennen elokuvaa.
    pub tiedotteet: bool,
}

impl Default for Soitin {
    fn default() -> Self {
        Self {
            audio_lang: None,
            audio_lang2: None,
            subtitle_lang: "fin".into(),
            subtitle_mode: "smart".into(),
            autoplay_next: true,
            next_countdown_s: 15,
            subtitle_bg: "box".into(),
            subtitle_color: "white".into(),
            subtitle_lift: 0,
            skip_ads: "ask".into(),
            skip_intros: "ask".into(),
            alkuteema: "oletus".into(),
            tiedotteet: true,
        }
    }
}

/// beta.43.4: oletusjärjestys kaikille profiileille (päätös 7.11.2026).
/// 0.41.0: oletus tiedoston oma ääni (ennen suomi → englanti). Testaajan palaute 19.12.2026: suomi oletuksena
/// vaihtoi alkuperäisen äänen toiseen raitaan, vaikka profiili ei ollut sitä valinnut.
pub const OLETUS_AANI: &str = "orig";
pub const OLETUS_AANI2: &str = "eng";

impl Soitin {
    /// Ensimmäinen kieli sellaisenaan asetuksiin: kieli, `orig` tai oletus `fin`.
    pub fn aani1(&self) -> &str {
        self.audio_lang.as_deref().unwrap_or(OLETUS_AANI)
    }

    /// Toinen kieli sellaisenaan asetuksiin: kieli, `none` tai oletus `eng`.
    pub fn aani2(&self) -> &str {
        self.audio_lang2.as_deref().unwrap_or(OLETUS_AANI2)
    }

    /// beta.43.4: ääniraidan kielet valintajärjestyksessä (0–2 kpl). Tyhjä = tiedoston oletus.
    pub fn aanikielet(&self) -> Vec<String> {
        let a = self.aani1();
        if a == "orig" {
            return Vec::new();
        }
        let mut v = vec![a.to_string()];
        let b = self.aani2();
        if b != "none" && b != a {
            v.push(b.to_string());
        }
        v
    }

    /// Jellyfinin `SubtitleMode`.
    pub fn jellyfin_subtitle_mode(&self) -> &'static str {
        match self.subtitle_mode.as_str() {
            "always" => "Always",
            "forced" => "OnlyForced",
            "off" => "None",
            _ => "Smart",
        }
    }

    pub fn json(&self, subtitle_size: &str) -> Value {
        json!({
            // beta.43.4: tehokkaat arvot (oletus suomi → englanti); `orig` = tiedoston oletus, `none` = ei toista kieltä.
            "audioLanguage": self.aani1(),
            "audioLanguage2": self.aani2(),
            "subtitleLanguage": self.subtitle_lang,
            "subtitleMode": self.subtitle_mode,
            "autoplayNext": self.autoplay_next,
            "nextCountdown": self.next_countdown_s,
            "subtitleBackground": self.subtitle_bg,
            "subtitleColor": self.subtitle_color,
            "subtitleLift": self.subtitle_lift,
            "subtitleSize": subtitle_size,
            "skipAds": self.skip_ads,
            "skipIntros": self.skip_intros,
            "alkuteema": self.alkuteema,
            "tiedotteet": self.tiedotteet,
        })
    }

    /// Tarkistaa käyttäjän antamat arvot.
    pub fn tarkista(&self) -> Result<(), &'static str> {
        if self.audio_lang.as_deref().is_some_and(|l| l != "orig" && !KIELET.contains(&l)) {
            return Err("tuntematon ääniraidan kieli");
        }
        if self.audio_lang2.as_deref().is_some_and(|l| l != "none" && !KIELET.contains(&l)) {
            return Err("tuntematon toinen ääniraidan kieli");
        }
        if !KIELET.contains(&self.subtitle_lang.as_str()) {
            return Err("tuntematon tekstityksen kieli");
        }
        if !TILAT.contains(&self.subtitle_mode.as_str()) {
            return Err("tekstityksen tila smart, always, forced tai off");
        }
        if !(5..=60).contains(&self.next_countdown_s) {
            return Err("laskuri 5–60 sekuntia");
        }
        if !TAUSTAT.contains(&self.subtitle_bg.as_str()) {
            return Err("tekstityksen tausta none, shadow tai box");
        }
        if !VARIT.contains(&self.subtitle_color.as_str()) {
            return Err("tekstityksen väri white tai yellow");
        }
        if !NOSTOT.contains(&self.subtitle_lift) {
            return Err("tekstityksen korkeus 0, 8, 16 tai 24");
        }
        if !OHITUKSET.contains(&self.skip_ads.as_str()) || !OHITUKSET.contains(&self.skip_intros.as_str()) {
            return Err("ohitus ask, skip tai off");
        }
        if !crate::alkuteema::kelpo_valinta(&self.alkuteema, true) {
            return Err("alkuteema oletus, pois, valmis, satunnainen tai video:<tunniste>");
        }
        Ok(())
    }
}

/// Profiilin asetukset; rivi puuttuu tai kanta ei vastaa = oletukset (toisto ei saa kaatua tähän).
pub async fn lue(db: &PgPool, profile: Uuid) -> Soitin {
    let r = sqlx::query(
        "select audio_lang, audio_lang2, subtitle_lang, subtitle_mode, autoplay_next, next_countdown_s, subtitle_bg, subtitle_color, subtitle_lift,
                skip_ads, skip_intros, alkuteema, tiedotteet
           from profile_player where profile_id = $1",
    )
    .bind(profile)
    .fetch_optional(db)
    .await;
    match r {
        Ok(Some(r)) => Soitin {
            audio_lang: r.try_get("audio_lang").ok().flatten(),
            audio_lang2: r.try_get("audio_lang2").ok().flatten(),
            subtitle_lang: r.try_get("subtitle_lang").unwrap_or_else(|_| "fin".into()),
            subtitle_mode: r.try_get("subtitle_mode").unwrap_or_else(|_| "smart".into()),
            autoplay_next: r.try_get("autoplay_next").unwrap_or(true),
            next_countdown_s: r.try_get("next_countdown_s").unwrap_or(15),
            subtitle_bg: r.try_get("subtitle_bg").unwrap_or_else(|_| "box".into()),
            subtitle_color: r.try_get("subtitle_color").unwrap_or_else(|_| "white".into()),
            subtitle_lift: r.try_get("subtitle_lift").unwrap_or(0),
            skip_ads: r.try_get("skip_ads").unwrap_or_else(|_| "ask".into()),
            skip_intros: r.try_get("skip_intros").unwrap_or_else(|_| "ask".into()),
            alkuteema: r.try_get("alkuteema").unwrap_or_else(|_| "oletus".into()),
            tiedotteet: r.try_get("tiedotteet").unwrap_or(true),
        },
        Ok(None) => Soitin::default(),
        Err(e) => {
            tracing::warn!(virhe = %e, "soitinasetusten luku");
            Soitin::default()
        }
    }
}

async fn vastaus(state: &AppState, p: &crate::db::Profile, s: &Soitin) -> Value {
    let mut v = s.json(&p.subtitle_size);
    // beta.48: profiilille sallitut omat videot ja ylläpitäjän oletus tälle profiilityypille.
    let (videot, oletus) = crate::alkuteema::valinnat(state, p).await;
    v["options"] = json!({
        "languages": KIELET, "countdowns": LASKURIT, "lifts": NOSTOT, "skips": OHITUKSET,
        "alkuteemat": videot, "alkuteemaOletus": oletus,
    });
    v
}

/// `GET /api/me/soitin`: aktiivisen profiilin soitinasetukset (verkko ja TV-sovellus).
/// beta.58: etätoistossa (`X-Media-Etatoisto`) lähettäjän profiilin asetukset; televisiolla ei tarvitse olla omaa profiilia.
pub async fn hae(State(state): State<AppState>, auth: Auth, otsakkeet: axum::http::HeaderMap) -> AppResult<Json<Value>> {
    let p = match otsakkeet.get(crate::etatoisto::HEADER) {
        Some(h) => {
            let h = h.to_str().map_err(|_| AppError::Forbidden("etätoiston tunniste ei kelpaa"))?;
            crate::etatoisto::viewer(&state, auth, h, "/me/soitin")?.profile
        }
        None => auth.profile.clone().ok_or(AppError::ProfileRequired)?,
    };
    let s = lue(&state.db, p.id).await;
    Ok(Json(vastaus(&state, &p, &s).await))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields, rename = "AsetuksetMuutos"))]
pub struct Muutos {
    audio_language: Option<String>,
    /// beta.43.4; puuttuva = ennallaan (vanhat asiakkaat).
    audio_language2: Option<String>,
    subtitle_language: String,
    subtitle_mode: String,
    autoplay_next: bool,
    next_countdown: i32,
    subtitle_background: String,
    subtitle_color: String,
    /// beta.42; puuttuva = ennallaan (vanhat asiakkaat, esim. TV-sovellus, eivät lähetä sitä).
    subtitle_lift: Option<i16>,
    /// beta.46; puuttuva = ennallaan.
    skip_ads: Option<String>,
    skip_intros: Option<String>,
    /// beta.48; puuttuva = ennallaan.
    alkuteema: Option<String>,
    tiedotteet: Option<bool>,
}

/// `PUT /api/me/soitin`: koko asetusolio. Ei vaadi PIN-koodia (kuten teema ja tekstityksen koko).
pub async fn aseta(State(state): State<AppState>, auth: Auth, Json(b): Json<Muutos>) -> AppResult<Json<Value>> {
    let p = auth.profile.clone().ok_or(AppError::ProfileRequired)?;
    let vanha = lue(&state.db, p.id).await;
    let s = Soitin {
        audio_lang: b.audio_language.filter(|l| !l.is_empty()),
        audio_lang2: match b.audio_language2 {
            Some(l) if !l.is_empty() => Some(l),
            Some(_) => None,
            None => vanha.audio_lang2.clone(),
        },
        subtitle_lang: b.subtitle_language,
        subtitle_mode: b.subtitle_mode,
        autoplay_next: b.autoplay_next,
        next_countdown_s: b.next_countdown,
        subtitle_bg: b.subtitle_background,
        subtitle_color: b.subtitle_color,
        subtitle_lift: b.subtitle_lift.unwrap_or(vanha.subtitle_lift),
        skip_ads: b.skip_ads.unwrap_or(vanha.skip_ads.clone()),
        skip_intros: b.skip_intros.unwrap_or(vanha.skip_intros.clone()),
        alkuteema: b.alkuteema.unwrap_or(vanha.alkuteema.clone()),
        tiedotteet: b.tiedotteet.unwrap_or(vanha.tiedotteet),
    };
    s.tarkista().map_err(|m| AppError::BadRequest(m.into()))?;
    sqlx::query(
        r#"insert into profile_player (profile_id, audio_lang, subtitle_lang, subtitle_mode, autoplay_next, next_countdown_s,
                                       subtitle_bg, subtitle_color, subtitle_lift, audio_lang2, skip_ads, skip_intros,
                                       alkuteema, tiedotteet)
           values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)
           on conflict (profile_id) do update set audio_lang = excluded.audio_lang, audio_lang2 = excluded.audio_lang2,
               subtitle_lang = excluded.subtitle_lang,
               subtitle_mode = excluded.subtitle_mode, autoplay_next = excluded.autoplay_next,
               next_countdown_s = excluded.next_countdown_s, subtitle_bg = excluded.subtitle_bg,
               subtitle_color = excluded.subtitle_color, subtitle_lift = excluded.subtitle_lift,
               skip_ads = excluded.skip_ads, skip_intros = excluded.skip_intros,
               alkuteema = excluded.alkuteema, tiedotteet = excluded.tiedotteet, updated_at = now()"#,
    )
    .bind(p.id)
    .bind(&s.audio_lang)
    .bind(&s.subtitle_lang)
    .bind(&s.subtitle_mode)
    .bind(s.autoplay_next)
    .bind(s.next_countdown_s)
    .bind(&s.subtitle_bg)
    .bind(&s.subtitle_color)
    .bind(s.subtitle_lift)
    .bind(&s.audio_lang2)
    .bind(&s.skip_ads)
    .bind(&s.skip_intros)
    .bind(&s.alkuteema)
    .bind(s.tiedotteet)
    .execute(&state.db)
    .await?;
    // Kielet Jellyfin-käyttäjälle (oletusraidat). Profiililla ei ehkä vielä ole käyttäjää: se luodaan
    // ensimmäisessä toistossa samoilla asetuksilla (`ensure_jf_user`).
    let kielet_muuttuivat =
        (&vanha.audio_lang, &vanha.subtitle_lang, &vanha.subtitle_mode) != (&s.audio_lang, &s.subtitle_lang, &s.subtitle_mode);
    if kielet_muuttuivat && let Some(uid) = &p.jf_user_id {
        if let Err(e) = state.jf.apply_user_configuration(uid, &s).await {
            tracing::warn!(virhe = %e, profiili = %p.id, "soitinasetusten vienti Jellyfiniin epäonnistui");
            return Err(AppError::Upstream("kieliasetukset eivät tallentuneet mediamoottoriin: yritä hetken kuluttua uudelleen".into()));
        }
    }
    // 0.9.0: samat kielet yksityisten kirjastojen käyttäjälle, jos profiililla on sellainen.
    if kielet_muuttuivat {
        crate::yksityinen::kielet(&state, p.id, &s).await;
    }
    tracing::info!(tapahtuma = "soitinasetukset", profiili = %p.id, kielet = kielet_muuttuivat, "profiilin soitinasetukset tallennettu");
    Ok(Json(vastaus(&state, &p, &s).await))
}

// ------------------------------------------------------------ ylläpito: tilat ja toiminnot

fn task_json(t: &Value) -> Value {
    json!({
        "key": t.get("Key"),
        "name": t.get("Name"),
        "category": t.get("Category"),
        "state": t.get("State"),
        "progress": t.get("CurrentProgressPercentage"),
        "lastStart": t.get("LastExecutionResult").and_then(|r| r.get("StartTimeUtc")),
        "lastEnd": t.get("LastExecutionResult").and_then(|r| r.get("EndTimeUtc")),
        "lastStatus": t.get("LastExecutionResult").and_then(|r| r.get("Status")),
        "schedule": daily_schedule(&t["Triggers"]),
    })
}

/// beta.49: ensimmäinen päivittäinen ajastus muodossa `{"time": "02:00", "maxHours": 5}` (palvelimen paikallista aikaa).
pub fn daily_schedule(triggers: &Value) -> Value {
    const TICKS_MIN: i64 = 600_000_000;
    let Some(t) = triggers.as_array().and_then(|a| a.iter().find(|t| t["Type"].as_str() == Some("DailyTrigger"))) else {
        return Value::Null;
    };
    let Some(min) = t["TimeOfDayTicks"].as_i64().map(|x| x / TICKS_MIN).filter(|m| (0..24 * 60).contains(m)) else {
        return Value::Null;
    };
    let max = t.get("MaxRuntimeTicks").and_then(Value::as_i64).filter(|m| *m > 0).map(|m| (m as f64 / (60.0 * TICKS_MIN as f64) * 10.0).round() / 10.0);
    json!({ "time": format!("{:02}:{:02}", min / 60, min % 60), "maxHours": max })
}

fn count_of(v: &AppResult<Value>) -> Option<i64> {
    v.as_ref().ok().and_then(|v| {
        v.get("TotalRecordCount").and_then(Value::as_i64).or_else(|| v.get("Items").and_then(Value::as_array).map(|a| a.len() as i64))
    })
}

/// `GET /api/admin/livetv`: virittimet, opas, tallenteet, varakanavat, läpivienti ja omat kanavat.
pub async fn admin_livetv(State(state): State<AppState>, AdminAuth(auth): AdminAuth) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let lt = &state.cfg.livetv;
    let tuners: Vec<Value> = lt.tuners.iter().map(|t| json!({ "name": t.name, "kind": t.kind, "count": t.count })).collect();
    let fallback: Vec<Value> = lt.fallback.iter().map(|(c, b)| json!({ "channel": c, "backup": b })).collect();
    let mut guide = json!({ "configured": lt.guide_path.is_some(), "task": null });
    let mut recordings = json!({ "configured": lt.recording_path.is_some(), "count": null, "timers": null, "seriesTimers": null });
    let mut services: Vec<Value> = Vec::new();
    let engine = state.jf.status().await;
    if lt.enabled() && engine.ready {
        let hidden = [("isHidden", "false".to_string())];
        let none: [(&str, String); 0] = [];
        let rec_q = [("limit", "0".to_string()), ("enableTotalRecordCount", "true".to_string())];
        let (tasks, info, recs, timers, series) = tokio::join!(
            state.jf.admin(Method::GET, "/ScheduledTasks", &hidden, None),
            state.jf.admin(Method::GET, "/LiveTv/Info", &none, None),
            state.jf.admin(Method::GET, "/LiveTv/Recordings", &rec_q, None),
            state.jf.admin(Method::GET, "/LiveTv/Timers", &none, None),
            state.jf.admin(Method::GET, "/LiveTv/SeriesTimers", &none, None),
        );
        let tasks: Result<Value, AppError> = tasks.map_err(Into::into);
        if let Some(t) = tasks.as_ref().ok().and_then(|t| t.as_array()).and_then(|a| a.iter().find(|x| x["Key"] == "RefreshGuide")) {
            guide["task"] = task_json(t);
        }
        if let Ok(i) = info {
            services = i
                .get("Services")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .map(|s| json!({ "name": s.get("Name"), "status": s.get("Status"), "message": s.get("StatusMessage") }))
                        .collect()
                })
                .unwrap_or_default();
        }
        recordings["count"] = json!(count_of(&recs.map_err(Into::into)));
        recordings["timers"] = json!(count_of(&timers.map_err(Into::into)));
        recordings["seriesTimers"] = json!(count_of(&series.map_err(Into::into)));
    }
    let omat = if lt.omat {
        let r = sqlx::query(
            r#"select (select count(distinct account_id) from oma_kanava) as tileja,
                      (select count(*) from oma_kanava) as kanavia,
                      (select count(*) from oma_kanava where yksityinen) as yksityisia,
                      (select count(*) from oma_kanava where toimii = false) as ei_toistu,
                      (select count(*) from oma_palvelin where tila = 'odottaa') as odottaa,
                      (select count(*) from oma_palvelin where tila = 'hyvaksytty') as hyvaksytty"#,
        )
        .fetch_one(&state.db)
        .await?;
        // beta.35: opas (haun ikä ja virhe) ylläpidon tilaan.
        let opas = crate::omat_opas::admin_json(&state).await;
        json!({
            "enabled": true,
            "guide": { "enabled": opas["enabled"], "fetched": opas["haettu"], "ageHours": opas["ikaTunteina"], "programs": opas["ohjelmia"], "error": opas["virhe"], "channels": opas["channelsKanavia"] },
            "accounts": r.try_get::<i64, _>("tileja").unwrap_or(0),
            "channels": r.try_get::<i64, _>("kanavia").unwrap_or(0),
            "private": r.try_get::<i64, _>("yksityisia").unwrap_or(0),
            "notWorking": r.try_get::<i64, _>("ei_toistu").unwrap_or(0),
            "pendingServers": r.try_get::<i64, _>("odottaa").unwrap_or(0),
            "approvedServers": r.try_get::<i64, _>("hyvaksytty").unwrap_or(0),
        })
    } else {
        json!({ "enabled": false })
    };
    Ok(Json(json!({
        "enabled": lt.enabled(),
        "engineReady": engine.ready,
        "tuners": tuners,
        "services": services,
        "guide": guide,
        "recordings": recordings,
        "fallback": fallback,
        "passthroughHosts": lt.passthrough_hosts,
        "ownChannels": omat,
    })))
}

/// `POST /api/admin/livetv/opas`: Jellyfin päivittää ohjelmaoppaan nyt (muuten kerran vuorokaudessa).
pub async fn admin_opas(State(state): State<AppState>, AdminAuth(auth): AdminAuth) -> AppResult<StatusCode> {
    require_owner(&auth)?;
    if !state.cfg.livetv.enabled() {
        return Err(AppError::NotFound);
    }
    state.jf.run_task("RefreshGuide").await?;
    crate::db::audit(&state.db, Some(auth.account.id), auth.profile.as_ref().map(|p| p.id), "opas_paivitys", json!({})).await;
    tracing::info!(tapahtuma = "opas_paivitys", "ylläpitäjä käynnisti oppaan päivityksen");
    Ok(StatusCode::ACCEPTED)
}

/// `GET /api/admin/tehtavat`: Jellyfinin ajastetut tehtävät (Asetukset → Jellyfin, vain luku).
pub async fn admin_tehtavat(State(state): State<AppState>, AdminAuth(auth): AdminAuth) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    Ok(Json(tehtavat(&state).await?))
}

/// Ajastetut tehtävät (ylläpito ja tekoälyavustajan `get_tasks`).
pub async fn tehtavat(state: &AppState) -> AppResult<Value> {
    // beta.49.2: kun moottori ei ole valmis, kerrotaan se (`engineReady: false`) tyhjän listan sijaan.
    if !state.jf.status().await.ready {
        return Ok(json!({ "tasks": [], "engineReady": false }));
    }
    let tasks = state.jf.admin(Method::GET, "/ScheduledTasks", &[("isHidden", "false".to_string())], None).await?;
    let mut out: Vec<Value> = tasks.as_array().map(|a| a.iter().map(task_json).collect()).unwrap_or_default();
    // beta.49: esikatselukuvien tehtävän voi käynnistää ja pysäyttää täältä (koeajo, Asetukset → Jellyfin).
    for t in out.iter_mut() {
        t["controls"] = json!(state.cfg.trickplay && t["key"].as_str() == Some(crate::jellyfin::TRICKPLAY_TASK));
    }
    out.sort_by(|a, b| a["category"].as_str().cmp(&b["category"].as_str()).then(a["name"].as_str().cmp(&b["name"].as_str())));
    Ok(json!({ "tasks": out, "engineReady": true }))
}

/// Deplexin luomien Jellyfin-avainten sovellusnimen alku (Jellyfinin Keys-listassa näkyvä nimi).
const AVAIN_ALKU: &str = "Deplex-";

fn avaimen_nimi(app: &str) -> AppResult<String> {
    let app = app.trim();
    if app.is_empty() || app.len() > 40 || !app.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == ' ') {
        return Err(AppError::BadRequest("sovelluksen nimi: 1–40 merkkiä a–z, 0–9, välilyönti tai viiva".into()));
    }
    Ok(format!("{AVAIN_ALKU}{app}"))
}

/// `GET /api/admin/jellyfin-avaimet`: Deplexin kautta luodut Jellyfin-avaimet (vain nimi ja aika, ei avainta).
pub async fn admin_jellyfin_avaimet(State(state): State<AppState>, AdminAuth(auth): AdminAuth) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    // Jellyfin alhaalla = tyhjä lista (sivu näyttää silti luontilomakkeen; luonti kertoo virheen).
    let keys: Vec<Value> = state
        .jf
        .api_keys(AVAIN_ALKU)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|(app, created, _)| json!({ "app": app.trim_start_matches(AVAIN_ALKU), "created": created }))
        .collect();
    Ok(Json(json!({ "keys": keys })))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct AvainPyynto {
    app: String,
}

/// `POST /api/admin/jellyfin-avaimet` `{ "app": "Sonarr" }`: luo Jellyfin-avaimen esim. Sonarrin tai Radarrin
/// "Emby / Jellyfin" -yhteydelle (`compose.arr.yaml`). Avain näytetään vain tässä vastauksessa; sama nimi korvaa
/// vanhan avaimen. Jellyfinillä ei ole omaa käyttöliittymää ulospäin, joten avain luodaan ytimen kautta.
pub async fn admin_luo_jellyfin_avain(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Json(req): Json<AvainPyynto>,
) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let nimi = avaimen_nimi(&req.app)?;
    for (app, _, token) in state.jf.api_keys(&nimi).await? {
        if app == nimi {
            state.jf.revoke_api_key(&token).await?;
        }
    }
    let key = state.jf.create_api_key(&nimi).await?;
    crate::db::audit(&state.db, Some(auth.account.id), auth.profile.as_ref().map(|p| p.id), "jellyfin_avain_luotu", json!({ "app": nimi })).await;
    tracing::info!(tapahtuma = "jellyfin_avain_luotu", sovellus = %nimi, "ylläpitäjä loi Jellyfin-avaimen");
    Ok(Json(json!({ "app": req.app.trim(), "key": key })))
}

/// `DELETE /api/admin/jellyfin-avaimet/{app}`: poistaa Deplexin kautta luodun avaimen.
pub async fn admin_poista_jellyfin_avain(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    axum::extract::Path(app): axum::extract::Path<String>,
) -> AppResult<StatusCode> {
    require_owner(&auth)?;
    let nimi = avaimen_nimi(&app)?;
    let mut poistettu = false;
    for (name, _, token) in state.jf.api_keys(&nimi).await? {
        if name == nimi {
            state.jf.revoke_api_key(&token).await?;
            poistettu = true;
        }
    }
    if !poistettu {
        return Err(AppError::NotFound);
    }
    crate::db::audit(&state.db, Some(auth.account.id), auth.profile.as_ref().map(|p| p.id), "jellyfin_avain_poistettu", json!({ "app": nimi })).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct LiitannaisetKysely {
    tarkista: bool,
}

/// `GET /api/admin/liitannaiset`: Mediaan kytketyt palvelut (Kuvat, Pilvi, Pelit, Toiveet/Seerr, Matrix,
/// telkkarit, osoitepalvelu, TV-sovelluksen jakelu). `?tarkista=true` kysyy telkkarien tilan nyt.
pub async fn admin_liitannaiset(
    State(state): State<AppState>,
    AdminAuth(auth): AdminAuth,
    Query(q): Query<LiitannaisetKysely>,
) -> AppResult<Json<Value>> {
    require_owner(&auth)?;
    let modules = serde_json::to_value(state.modules.snapshot().await).unwrap_or(Value::Array(Vec::new()));
    let seerr = match state.seerr.get() {
        None => json!({ "configured": false }),
        Some(s) => {
            let v = s.version().await;
            json!({ "configured": true, "reachable": v.is_some(), "version": v, "publicUrl": s.public_url() })
        }
    };
    let matrix = match &state.matrix {
        None => json!({ "configured": false }),
        Some(m) => {
            let bot = m.whoami().await.ok();
            let linked: i64 = sqlx::query_scalar("select count(*) from account where matrix_localpart is not null")
                .fetch_one(&state.db)
                .await
                .unwrap_or(0);
            json!({ "configured": true, "reachable": bot.is_some(), "bot": bot, "linkedAccounts": linked })
        }
    };
    let romm = match state.romm.get() {
        None => json!({ "configured": false }),
        Some(r) => {
            let tila = r.lista(crate::pelit::Lista::Latest).await;
            json!({ "configured": true, "reachable": tila.is_ok(), "games": tila.as_ref().map(|l| l.len()).ok(), "error": tila.err(), "url": r.julkinen() })
        }
    };
    let cast = state.cast.yhteenveto(&state, q.tarkista, auth.account.id).await;
    let jakelu = match state.tv_jakelu.paketti().await {
        Some(p) => json!({ "configured": true, "versionName": p.version_name, "versionCode": p.version_code }),
        None => json!({ "configured": state.cfg.tv_jakelu.is_some(), "versionName": null, "versionCode": null }),
    };
    Ok(Json(json!({
        "modules": modules,
        "seerr": seerr,
        "romm": romm,
        "matrix": matrix,
        "cast": cast,
        "osoitepalvelu": { "configured": state.osoite.url().is_some(), "homeKnown": state.osoite.home().is_some() },
        "tvJakelu": jakelu,
        "subtitles": crate::tekstitys::admin_tila(&state).await,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paivittainen_ajastus_kayttoliittymalle() {
        let h = 36_000_000_000i64;
        let t = json!([{ "Type": "IntervalTrigger", "IntervalTicks": 12 * h }, { "Type": "DailyTrigger", "TimeOfDayTicks": 2 * h, "MaxRuntimeTicks": 5 * h }]);
        assert_eq!(daily_schedule(&t), json!({ "time": "02:00", "maxHours": 5.0 }));
        let t = json!([{ "Type": "DailyTrigger", "TimeOfDayTicks": 4 * h + h / 2, "MaxRuntimeTicks": null }]);
        assert_eq!(daily_schedule(&t), json!({ "time": "04:30", "maxHours": null }));
        assert_eq!(daily_schedule(&json!([{ "Type": "IntervalTrigger", "IntervalTicks": h }])), Value::Null);
        assert_eq!(daily_schedule(&json!([{ "Type": "DailyTrigger", "TimeOfDayTicks": 30 * h }])), Value::Null);
        assert_eq!(daily_schedule(&Value::Null), Value::Null);
    }

    #[test]
    fn oletukset_ja_tarkistus() {
        let d = Soitin::default();
        assert!(d.tarkista().is_ok());
        assert_eq!(d.jellyfin_subtitle_mode(), "Smart");
        let mut s = d.clone();
        s.audio_lang = Some("sme".into());
        s.subtitle_mode = "off".into();
        assert!(s.tarkista().is_ok());
        assert_eq!(s.jellyfin_subtitle_mode(), "None");
        for (kentta, arvo) in [("audio", "xx"), ("sub", "suomi"), ("mode", "joskus"), ("bg", "red"), ("color", "blue")] {
            let mut x = d.clone();
            match kentta {
                "audio" => x.audio_lang = Some(arvo.into()),
                "sub" => x.subtitle_lang = arvo.into(),
                "mode" => x.subtitle_mode = arvo.into(),
                "bg" => x.subtitle_bg = arvo.into(),
                _ => x.subtitle_color = arvo.into(),
            }
            assert!(x.tarkista().is_err(), "{kentta}");
        }
        for ok in NOSTOT {
            let mut x = d.clone();
            x.subtitle_lift = *ok;
            assert!(x.tarkista().is_ok(), "nosto {ok}");
        }
        for huono in [-1, 5, 25, 100] {
            let mut x = d.clone();
            x.subtitle_lift = huono;
            assert!(x.tarkista().is_err(), "nosto {huono}");
        }
        let mut x = d.clone();
        x.next_countdown_s = 4;
        assert!(x.tarkista().is_err());
        x.next_countdown_s = 61;
        assert!(x.tarkista().is_err());
        let j = d.json("m");
        assert_eq!(j["subtitleMode"], "smart");
        // 0.41.0: oletus tiedoston oma ääni (orig); toinen kieli englanti, jos ensimmäiseksi valitaan kieli.
        assert_eq!(j["audioLanguage"], "orig");
        assert_eq!(j["audioLanguage2"], "eng");
        assert!(d.aanikielet().is_empty());
        let mut y = d.clone();
        y.audio_lang = Some("fin".into());
        assert_eq!(y.aanikielet(), vec!["fin".to_string(), "eng".to_string()]);
        let mut x = d.clone();
        x.audio_lang = Some("eng".into());
        assert_eq!(x.aanikielet(), vec!["eng".to_string()], "sama kieli kahdesti → yksi");
        x.audio_lang = Some("orig".into());
        assert!(x.tarkista().is_ok() && x.aanikielet().is_empty());
        x.audio_lang = Some("swe".into());
        x.audio_lang2 = Some("none".into());
        assert!(x.tarkista().is_ok());
        assert_eq!(x.aanikielet(), vec!["swe".to_string()]);
        x.audio_lang2 = Some("xx".into());
        assert!(x.tarkista().is_err());
        assert_eq!(j["subtitleSize"], "m");
        assert_eq!(j["subtitleLift"], 0, "oletus: ei nostoa");
    }
}
