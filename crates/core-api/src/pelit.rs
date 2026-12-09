//! Pelivirta (beta.44, päätös 7.11.2026): etusivun rivit *Uusimmat pelit* ja *Suosikkipelit* RomM:stä.
//!
//! Päätökset: **P-PELI1 = A** — rivit ovat kaikille profiileille samat (RomM:llä on yksi käyttäjä; suosikit = avaimen
//! omistajan ♡-merkinnät RomM:ssä). **P-PELI2** — lapsiprofiilille asetus *kyllä / ei / iän mukaan* (`profile_pelit`,
//! migraatio 23; puuttuva rivi = iän mukaan). Iän mukaan: pelin ikäraja RomM:n metatiedoista (`metadatum.age_ratings`,
//! IGDB:n ESRB/PEGI/USK/CERO/…); tiukin luokitus ratkaisee, ja peli ilman luokitusta jää pois.
//!
//! Selain ei puhu RomM:lle: ydin hakee listat RomM:n asiakasavaimella (vain lukuoikeudet, `DEPLEX_ROMM_TOKEN_FILE`)
//! ja välittää kansikuvat (`/pelikuva/{id}`), kuten Jellyfinin kanssa. Peli avautuu RomM:ssä (`url`) uuteen
//! välilehteen — RomM vaatii oman Authentik-kirjautumisensa. Television istunnoille rivejä ei anneta (RomM ei
//! toimi televisiossa). Jos RomM ei vastaa 2,5 s:ssa, rivi jää pois eikä etusivu hidastu.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::Result;
use axum::{
    body::Body,
    extract::{Path, State},
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::{
    auth::session::Auth,
    config::RommConfig,
    db::Profile,
    error::{AppError, AppResult},
    state::AppState,
};

/// Listan välimuisti: RomM:n kirjasto muuttuu harvoin, ja etusivu ladataan usein.
const VALIMUISTI: Duration = Duration::from_secs(300);
/// Kortteja riviä kohden (suodatuksen jälkeen enintään tämä).
const RIVILLA: usize = 24;
/// RomM:ltä haetaan enemmän kuin näytetään, jotta ikärajasuodatuksen jälkeen jää rivi täyteen.
const HAETAAN: usize = 96;
/// Kansikuvan enimmäiskoko.
const KANSI_MAX: usize = 5 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub enum Lista {
    Latest,
    Favorites,
}

#[derive(Debug, Clone)]
pub struct Peli {
    pub id: u64,
    pub nimi: String,
    pub alusta: String,
    /// RomM:n polku (`/assets/romm/resources/…`), ydin välittää.
    pub kansi: Option<String>,
    pub ika: Option<u8>,
}

pub struct Romm {
    http: reqwest::Client,
    base: String,
    /// Selaimen osoite (pelin avaus); sama kuin `base`, ellei `DEPLEX_ROMM_PUBLIC_URL` ole annettu.
    public: String,
    token: String,
    listat: Mutex<HashMap<Lista, (Instant, Arc<Vec<Peli>>)>>,
}

/// Lapsiprofiilin pelitila (P-PELI2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tila {
    Kaikki,
    Ei,
    /// Vain pelit, joiden ikäraja on enintään tämä.
    Ika(u8),
}

impl Romm {
    pub fn new(cfg: &RommConfig) -> Result<Self> {
        let http = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_millis(2500))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("deplex/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self {
            http,
            base: cfg.url.as_str().trim_end_matches('/').to_string(),
            public: cfg.public_url.as_ref().unwrap_or(&cfg.url).as_str().trim_end_matches('/').to_string(),
            token: cfg.token.clone(),
            listat: Mutex::new(HashMap::new()),
        })
    }

    /// Pelin avausosoite RomM:ssä.
    pub fn url(&self, id: u64) -> String {
        format!("{}/rom/{id}", self.public)
    }

    pub fn julkinen(&self) -> &str {
        &self.public
    }

    /// Lista RomM:stä (välimuistista, jos alle 5 min vanha). Virhe = rivi jää pois.
    pub async fn lista(&self, lista: Lista) -> Result<Arc<Vec<Peli>>, String> {
        if let Some((t, v)) = self.listat.lock().await.get(&lista) {
            if t.elapsed() < VALIMUISTI {
                return Ok(v.clone());
            }
        }
        let haetaan = HAETAAN.to_string();
        let q: Vec<(&str, &str)> = match lista {
            Lista::Latest => vec![("order_by", "created_at"), ("order_dir", "desc"), ("limit", &haetaan)],
            Lista::Favorites => vec![("favorite", "true"), ("order_by", "name"), ("order_dir", "asc"), ("limit", &haetaan)],
        };
        let resp = self
            .http
            .get(format!("{}/api/roms", self.base))
            .bearer_auth(&self.token)
            .query(&q)
            .send()
            .await
            .map_err(|e| format!("RomM ei vastannut: {}", e.without_url()))?;
        if !resp.status().is_success() {
            return Err(format!("RomM vastasi {}", resp.status().as_u16()));
        }
        let v: Value = resp.json().await.map_err(|e| format!("RomM: vastaus ei ole JSONia: {}", e.without_url()))?;
        let pelit: Vec<Peli> = v["items"].as_array().map(|a| a.iter().filter_map(peli).collect()).unwrap_or_default();
        let pelit = Arc::new(pelit);
        self.listat.lock().await.insert(lista, (Instant::now(), pelit.clone()));
        Ok(pelit)
    }

    /// Kansikuva välimuistissa olevan pelin tiedoista. `None` = ei kuvaa tai RomM ei vastannut.
    async fn kansi(&self, polku: &str) -> Option<(bytes::Bytes, String)> {
        if !polku.starts_with('/') || polku.contains("..") {
            return None;
        }
        let resp = self.http.get(format!("{}{polku}", self.base)).bearer_auth(&self.token).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let ctype = resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        if !ctype.starts_with("image/") {
            return None;
        }
        if resp.content_length().is_some_and(|n| n as usize > KANSI_MAX) {
            return None;
        }
        let b = resp.bytes().await.ok()?;
        (b.len() <= KANSI_MAX).then_some((b, ctype))
    }

    /// Pelin tiedot jommastakummasta listasta (kansikuvareitti hyväksyy vain listoilla näkyviä pelejä).
    async fn loyda(&self, id: u64) -> Option<Peli> {
        for l in [Lista::Latest, Lista::Favorites] {
            if let Ok(v) = self.lista(l).await {
                if let Some(p) = v.iter().find(|p| p.id == id) {
                    return Some(p.clone());
                }
            }
        }
        None
    }
}

/// RomM:n `SimpleRomSchema` → `Peli`. Tunnistamaton tai tiedostoton peli ohitetaan.
fn peli(v: &Value) -> Option<Peli> {
    let id = v["id"].as_u64()?;
    if v["missing_from_fs"].as_bool() == Some(true) {
        return None;
    }
    let nimi = v["name"].as_str().filter(|s| !s.is_empty()).or_else(|| v["fs_name_no_tags"].as_str())?.to_string();
    let alusta = v["platform_custom_name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| v["platform_display_name"].as_str())
        .unwrap_or("")
        .to_string();
    let kansi = v["path_cover_small"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| v["path_cover_large"].as_str().filter(|s| !s.is_empty()))
        // RomM 5.4.1 lisää perään `?ts=2026-10-20 04:07:17` (välimuistinestäjä, välilyönti mukana): pois.
        .map(|s| s.split('?').next().unwrap_or(s))
        .filter(|s| !s.is_empty())
        .map(|s| if s.starts_with('/') { s.to_string() } else { format!("/assets/romm/resources/{s}") });
    Some(Peli { id, nimi, alusta, kansi, ika: ikaraja(&v["metadatum"]["age_ratings"]) })
}

/// Pelin ikäraja luokituksista (tiukin ratkaisee). `None` = ei tunnistettavaa luokitusta.
///
/// RomM (IGDB) antaa luokitukset merkkijonoina tai olioina (`{"rating": "E", "category": "ESRB"}`), eri lautakunnilta:
/// ESRB (EC, E, E10+, T, M, AO), PEGI (3, 7, 12, 16, 18 tai THREE…EIGHTEEN), USK (0, 6, 12, 16, 18), CERO (A, B, C,
/// D, Z), ACB (G, PG, M, MA15+, R18+), ClassInd (L, 10, 12, 14, 16, 18), GRAC (ALL, 12, 15, 18). "RP" (odottaa) ohitetaan.
pub fn ikaraja(v: &Value) -> Option<u8> {
    let a = v.as_array()?;
    a.iter()
        .filter_map(|r| match r {
            Value::String(s) => yksi(s),
            Value::Object(o) => o.get("rating").and_then(Value::as_str).and_then(|s| {
                let lauta = o.get("category").and_then(Value::as_str).unwrap_or("");
                yksi(&format!("{lauta} {s}"))
            }),
            _ => None,
        })
        .max()
}

fn yksi(raw: &str) -> Option<u8> {
    let s = raw.trim().to_ascii_uppercase().replace(['_', '-'], " ");
    // Lautakunnan etuliite pois (PEGI 12 → 12, ESRB E10+ → E10+); CERO-kirjaimet tulkitaan vain etuliitteen kanssa.
    let (lauta, arvo) = match s.split_once(' ') {
        Some((l, a)) if ["PEGI", "ESRB", "USK", "CERO", "ACB", "CLASS", "CLASSIND", "GRAC"].contains(&l) => (l, a.trim()),
        _ => ("", s.as_str()),
    };
    let arvo = arvo.trim_start_matches("IND ").trim();
    if lauta == "CERO" {
        return match arvo {
            "A" => Some(0),
            "B" => Some(12),
            "C" => Some(15),
            "D" => Some(17),
            "Z" => Some(18),
            _ => None,
        };
    }
    match arvo {
        "RP" | "" => None,
        "EC" => Some(3),
        "E" => Some(6),
        "E10" | "E10+" => Some(10),
        "T" => Some(13),
        "M" => Some(17),
        "AO" => Some(18),
        "G" | "L" | "ALL" | "0" => Some(0),
        "PG" => Some(8),
        "MA15" | "MA15+" => Some(15),
        "R18" | "R18+" | "X18" | "X18+" => Some(18),
        "THREE" => Some(3),
        "SEVEN" => Some(7),
        "TEN" => Some(10),
        "TWELVE" => Some(12),
        "FOURTEEN" => Some(14),
        "FIFTEEN" => Some(15),
        "SIXTEEN" => Some(16),
        "EIGHTEEN" => Some(18),
        n => n.trim_end_matches('+').parse::<u8>().ok().filter(|n| *n <= 21),
    }
}

/// Profiilin ikäraja (`max_rating`: S = 0, muuten luku). Lapsiprofiilin oletus 7.
fn raja(p: &Profile) -> u8 {
    match p.max_rating.as_deref() {
        Some("S") => 0,
        Some(n) => n.parse().unwrap_or(7),
        None => 7,
    }
}

/// Profiilin pelitila. Aikuiset ja pääprofiili näkevät kaikki pelit (RomM aukeaa heille muutenkin).
pub async fn tila(db: &PgPool, p: &Profile) -> Tila {
    if p.kind != "child" {
        return Tila::Kaikki;
    }
    let t: Option<String> = sqlx::query_scalar("select tila from profile_pelit where profile_id = $1")
        .bind(p.id)
        .fetch_optional(db)
        .await
        .ok()
        .flatten();
    match t.as_deref() {
        Some("kylla") => Tila::Kaikki,
        Some("ei") => Tila::Ei,
        _ => Tila::Ika(raja(p)),
    }
}

/// Lapsiprofiilin tallennettu tila rajapintaan: `yes` / `no` / `age` (puuttuu = `age`).
pub async fn tila_nimi(db: &PgPool, profile_id: Uuid) -> &'static str {
    let t: Option<String> = sqlx::query_scalar("select tila from profile_pelit where profile_id = $1")
        .bind(profile_id)
        .fetch_optional(db)
        .await
        .ok()
        .flatten();
    match t.as_deref() {
        Some("kylla") => "yes",
        Some("ei") => "no",
        _ => "age",
    }
}

/// Tallentaa lapsiprofiilin tilan (`yes` / `no` / `age`). Tuntematon arvo = virhe.
pub async fn aseta_tila(db: &PgPool, profile_id: Uuid, arvo: &str) -> AppResult<()> {
    let t = match arvo {
        "yes" => "kylla",
        "no" => "ei",
        "age" => "ika",
        _ => return Err(AppError::BadRequest("pelirivit: yes, no tai age".into())),
    };
    sqlx::query(
        "insert into profile_pelit (profile_id, tila) values ($1, $2)
         on conflict (profile_id) do update set tila = excluded.tila, updated_at = now()",
    )
    .bind(profile_id)
    .bind(t)
    .execute(db)
    .await?;
    Ok(())
}

pub fn sallittu(t: Tila, p: &Peli) -> bool {
    match t {
        Tila::Kaikki => true,
        Tila::Ei => false,
        Tila::Ika(raja) => p.ika.is_some_and(|a| a <= raja),
    }
}

/// Onko pelivirta käytössä tälle istunnolle ja profiilille (asetusnäkymän valikoima).
pub async fn kaytossa(state: &AppState, auth: &Auth, p: &Profile) -> bool {
    state.romm.is_some() && !auth.is_device() && tila(&state.db, p).await != Tila::Ei
}

/// Etusivun rivi. `Err` = rivi jää pois (syy kirjataan asetusnäkymään).
pub async fn rivi(state: &AppState, auth: &Auth, p: &Profile, lista: Lista) -> AppResult<Value> {
    let Some(romm) = state.romm.get() else {
        return Err(AppError::NotFound);
    };
    if auth.is_device() {
        // Televisio: RomM ei aukea televisiossa, ja vanha TV-sovellus näyttäisi pelit elokuvina.
        return Err(AppError::NotFound);
    }
    let t = tila(&state.db, p).await;
    if t == Tila::Ei {
        return Err(AppError::Forbidden("pelirivit eivät ole käytössä tällä profiililla"));
    }
    let pelit = romm.lista(lista).await.map_err(AppError::Upstream)?;
    let items: Vec<Value> = pelit
        .iter()
        .filter(|g| sallittu(t, g))
        .take(RIVILLA)
        .map(|g| {
            json!({
                "id": g.id.to_string(),
                "name": g.nimi,
                "platform": g.alusta,
                "image": g.kansi.as_ref().map(|_| format!("/pelikuva/{}", g.id)),
                "url": romm.url(g.id),
            })
        })
        .collect();
    let (id, title) = match lista {
        Lista::Latest => ("games-latest", "Uusimmat pelit"),
        Lista::Favorites => ("games-favorites", "Suosikkipelit"),
    };
    Ok(json!({ "id": id, "kind": "games", "list": lista, "title": title, "moreUrl": romm.julkinen(), "items": items }))
}

/// `GET /pelikuva/{id}`: pelin kansikuva RomM:stä. Vain kirjautuneelle profiilille ja vain peleille, jotka profiili
/// näkee etusivun listoilla (lapsiprofiili ei saa ikärajansa ylittävän pelin kuvaa arvaamalla tunnisteen).
pub async fn kansikuva(State(state): State<AppState>, auth: Auth, Path(id): Path<String>) -> AppResult<Response> {
    let p = auth.profile.clone().ok_or(AppError::ProfileRequired)?;
    let romm = state.romm.get().ok_or(AppError::NotFound)?;
    let id: u64 = id.parse().map_err(|_| AppError::NotFound)?;
    let peli = romm.loyda(id).await.ok_or(AppError::NotFound)?;
    if !sallittu(tila(&state.db, &p).await, &peli) {
        return Err(AppError::NotFound);
    }
    let polku = peli.kansi.as_deref().ok_or(AppError::NotFound)?;
    let (b, ctype) = romm.kansi(polku).await.ok_or(AppError::NotFound)?;
    let mut r = Response::new(Body::from(b));
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_str(&ctype).unwrap_or(HeaderValue::from_static("image/jpeg")));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=86400"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Ok(r.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ikarajat() {
        assert_eq!(ikaraja(&json!(["E"])), Some(6));
        assert_eq!(ikaraja(&json!(["E10+", "PEGI 7"])), Some(10), "tiukin ratkaisee");
        assert_eq!(ikaraja(&json!(["PEGI 3"])), Some(3));
        assert_eq!(ikaraja(&json!(["THREE"])), Some(3));
        assert_eq!(ikaraja(&json!([{"rating": "M", "category": "ESRB"}])), Some(17));
        assert_eq!(ikaraja(&json!([{"rating": "A", "category": "CERO"}])), Some(0));
        assert_eq!(ikaraja(&json!(["CERO_Z"])), Some(18));
        assert_eq!(ikaraja(&json!(["USK 12", "T"])), Some(13));
        assert_eq!(ikaraja(&json!(["RP"])), None, "odottaa luokitusta");
        assert_eq!(ikaraja(&json!([])), None);
        assert_eq!(ikaraja(&Value::Null), None);
        assert_eq!(ikaraja(&json!(["A"])), None, "CERO-kirjain ilman etuliitettä ei ole luokitus");
        assert_eq!(ikaraja(&json!(["MA15+"])), Some(15));
        // Oikean RomM:n muodot 7.11.2026 (400 uusinta): "Not Rated" 222, [] 147, E 22, T 3, M 3, "0", ["18","M"], "L".
        assert_eq!(ikaraja(&json!(["Not Rated"])), None, "luokittelematon");
        assert_eq!(ikaraja(&json!(["0"])), Some(0));
        assert_eq!(ikaraja(&json!(["L"])), Some(0));
        assert_eq!(ikaraja(&json!(["18", "M"])), Some(18));
    }

    #[test]
    fn suodatus() {
        let p = |ika| Peli { id: 1, nimi: "x".into(), alusta: "nes".into(), kansi: None, ika };
        assert!(sallittu(Tila::Kaikki, &p(None)));
        assert!(!sallittu(Tila::Ei, &p(Some(3))));
        assert!(sallittu(Tila::Ika(7), &p(Some(6))));
        assert!(!sallittu(Tila::Ika(7), &p(Some(10))));
        assert!(!sallittu(Tila::Ika(18), &p(None)), "luokittelematon peli jää pois iän mukaan -tilassa");
    }

    #[test]
    fn rom_jasennys() {
        let v = json!({"id": 5, "name": "Super Mario Bros.", "platform_display_name": "NES", "path_cover_small": "/assets/romm/resources/roms/1/5/cover/small.png",
                       "metadatum": {"age_ratings": ["E"]}, "missing_from_fs": false});
        let g = peli(&v).unwrap();
        assert_eq!((g.id, g.nimi.as_str(), g.alusta.as_str(), g.ika), (5, "Super Mario Bros.", "NES", Some(6)));
        assert!(peli(&json!({"id": 6, "name": "Poissa", "missing_from_fs": true})).is_none());
        let s = json!({"id": 7, "name": "Suhteellinen", "path_cover_small": "roms/1/7/cover/small.png"});
        assert_eq!(peli(&s).unwrap().kansi.as_deref(), Some("/assets/romm/resources/roms/1/7/cover/small.png"));
        let t = json!({"id": 8, "name": "Aikaleima", "path_cover_small": "/assets/romm/resources/roms/3/8/cover/small.png?ts=2026-10-20 04:07:17"});
        assert_eq!(peli(&t).unwrap().kansi.as_deref(), Some("/assets/romm/resources/roms/3/8/cover/small.png"));
        let tyhja = json!({"id": 9, "name": "Ei kantta", "path_cover_small": "", "path_cover_large": ""});
        assert_eq!(peli(&tyhja).unwrap().kansi, None);
    }
}
