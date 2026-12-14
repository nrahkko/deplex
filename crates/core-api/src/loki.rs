//! 0.35.0 (Niilan valinta B, 15.12.2026): ylläpitäjän lokinäkymä.
//!
//! - **Deplex:** ytimen omat lokitapahtumat (sama suodatin kuin `docker logs`, oletuksena info ja vakavammat)
//!   kerätään muistiin rengaspuskuriin, viimeiset [`KAPASITEETTI`]. Mitään ei kirjoiteta levylle; uudelleenkäynnistys
//!   tyhjentää puskurin (pysyvä loki: `DEPLEX_LOG_DIR`).
//! - **Jellyfin:** luetaan Jellyfinin omasta rajapinnasta (`/System/Logs`) ytimen ylläpitotunnisteella, joten
//!   Deplex ei tarvitse pääsyä Dockeriin. Tiedostosta palautetaan viimeiset [`JF_RIVEJA`] riviä.
//!
//! Kummastakin peitetään salaisuudet ([`peita`]): avaimet, tunnisteet, salasanat ja striimien allekirjoitukset.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::{LazyLock, Mutex};

use axum::{
    Json,
    extract::{Query, State},
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tracing::field::{Field, Visit};
use tracing_subscriber::{
    layer::{Context, Layer},
    registry::LookupSpan,
};

use crate::{
    auth::session::AdminAuth,
    error::{AppError, AppResult},
    state::AppState,
};

/// Montako ytimen lokiriviä muistissa pidetään.
pub const KAPASITEETTI: usize = 3000;
/// Montako riviä Jellyfinin lokitiedoston lopusta palautetaan.
pub const JF_RIVEJA: usize = 3000;
/// Yhden rivin enimmäispituus (merkkeinä); pidemmät katkaistaan.
const RIVI_MAX: usize = 4000;

#[derive(Clone, Serialize)]
pub struct Rivi {
    /// Juokseva numero: sivu hakee vain uudet (`jalkeen`).
    pub n: u64,
    pub aika: String,
    pub taso: &'static str,
    pub kohde: String,
    pub viesti: String,
    /// HTTP-pyynnön vastausrivi (`vastaus tila=… kesto_ms=…`): sivu piilottaa nämä oletuksena.
    pub pyynto: bool,
}

struct Puskuri {
    rivit: VecDeque<Rivi>,
    seuraava: u64,
}

static PUSKURI: LazyLock<Mutex<Puskuri>> =
    LazyLock::new(|| Mutex::new(Puskuri { rivit: VecDeque::with_capacity(KAPASITEETTI), seuraava: 1 }));

/// `tracing`-kerros, joka kopioi jokaisen (suodattimen läpäisseen) tapahtuman puskuriin.
pub struct Kerros;

#[derive(Default)]
struct Kentat {
    viesti: String,
    muut: String,
}

impl Visit for Kentat {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.viesti, "{value:?}");
        } else {
            let _ = write!(self.muut, " {}={:?}", field.name(), value);
        }
    }
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.viesti.push_str(value);
        } else {
            let _ = write!(self.muut, " {}={}", field.name(), value);
        }
    }
}

/// Spanin kentät tekstinä (esim. pyynnön `metodi` ja `polku`), tallennetaan spanin laajennuksiin.
struct SpanKentat(String);

impl<S> Layer<S> for Kerros
where
    S: tracing::Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, attrs: &tracing::span::Attributes<'_>, id: &tracing::span::Id, ctx: Context<'_, S>) {
        let mut k = Kentat::default();
        attrs.record(&mut k);
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(SpanKentat(k.muut.trim_start().to_string()));
        }
    }

    fn on_event(&self, event: &tracing::Event<'_>, ctx: Context<'_, S>) {
        let meta = event.metadata();
        let mut konteksti = String::new();
        if let Some(scope) = ctx.event_scope(event) {
            for span in scope.from_root() {
                if let Some(SpanKentat(k)) = span.extensions().get::<SpanKentat>()
                    && !k.is_empty()
                {
                    konteksti.push_str(k);
                    konteksti.push(' ');
                }
            }
        }
        // Lokisivun oma kysely (3 s välein seurattaessa) ei täytä puskuria.
        if konteksti.contains("polku=/api/admin/loki") {
            return;
        }
        let mut k = Kentat::default();
        event.record(&mut k);
        let pyynto = k.viesti == "vastaus" && konteksti.contains("polku=");
        let mut viesti = konteksti;
        viesti.push_str(&k.viesti);
        viesti.push_str(&k.muut);
        let rivi_aika = time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default();
        lisaa(meta.level().as_str(), meta.target(), &viesti, rivi_aika, pyynto);
    }
}

fn lisaa(taso: &'static str, kohde: &str, viesti: &str, aika: String, pyynto: bool) {
    let viesti = katkaise(&peita(viesti));
    let Ok(mut p) = PUSKURI.lock() else { return };
    let n = p.seuraava;
    p.seuraava += 1;
    if p.rivit.len() >= KAPASITEETTI {
        p.rivit.pop_front();
    }
    p.rivit.push_back(Rivi { n, aika, taso, kohde: kohde.to_string(), viesti, pyynto });
}

fn katkaise(s: &str) -> String {
    if s.chars().count() <= RIVI_MAX {
        return s.to_string();
    }
    let mut t: String = s.chars().take(RIVI_MAX).collect();
    t.push_str(" …");
    t
}

/// Peittää salaisuudet: `api_key=…`, `token=…`, `Token="…"`, `Bearer …`, `password=…`, `sig=…` ym.
/// Arvo korvataan merkillä `***`; nimi jää näkyviin, jotta rivistä näkee, mitä siinä oli.
pub fn peita(s: &str) -> String {
    static AVAIN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?i)\b((?:api[_-]?key|apikey|access[_-]?token|refresh[_-]?token|token|x-emby-token|x-mediabrowser-token|x-api-key|password|passwd|pw|secret|client[_-]?secret|sig|signature|auth|authorization)["']?\s*[=:]\s*["']?)([^\s"'&,;}\])]+)"#,
        )
        .expect("regex")
    });
    static BEARER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(bearer|basic)\s+[A-Za-z0-9._~+/=-]{8,}").expect("regex"));
    static STREAM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(/stream/)[A-Za-z0-9._~-]{16,}").expect("regex"));
    let s = AVAIN.replace_all(s, "${1}***");
    let s = BEARER.replace_all(&s, "$1 ***");
    STREAM.replace_all(&s, "${1}***").into_owned()
}

#[derive(Deserialize)]
pub struct Kysely {
    /// `deplex` (oletus) tai `jellyfin`.
    lahde: Option<String>,
    /// Deplex: palauta vain tätä numeroa uudemmat rivit.
    jalkeen: Option<u64>,
    /// Jellyfin: tiedoston nimi listasta (oletus uusin palvelimen loki).
    tiedosto: Option<String>,
}

/// `GET /api/admin/loki`
pub async fn admin_loki(State(state): State<AppState>, AdminAuth(_auth): AdminAuth, Query(q): Query<Kysely>) -> AppResult<Json<Value>> {
    match q.lahde.as_deref().unwrap_or("deplex") {
        "jellyfin" => jellyfin(&state, q.tiedosto.as_deref()).await,
        "deplex" => {
            let p = PUSKURI.lock().map_err(|_| AppError::Internal(anyhow::anyhow!("lokipuskuri lukossa")))?;
            let jalkeen = q.jalkeen.unwrap_or(0);
            let rivit: Vec<&Rivi> = p.rivit.iter().filter(|r| r.n > jalkeen).collect();
            Ok(Json(json!({
                "lahde": "deplex",
                "kapasiteetti": KAPASITEETTI,
                "viimeisin": p.seuraava.saturating_sub(1),
                "rivit": rivit,
            })))
        }
        _ => Err(AppError::BadRequest("lahde".into())),
    }
}

#[derive(Serialize)]
struct JfTiedosto {
    nimi: String,
    koko: u64,
    muokattu: String,
}

async fn jellyfin(state: &AppState, pyydetty: Option<&str>) -> AppResult<Json<Value>> {
    let lista = match state.jf.admin(reqwest::Method::GET, "/System/Logs", &[], None).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(tapahtuma = "loki_jellyfin", virhe = %e, "Jellyfinin lokilistaa ei saatu");
            return Ok(Json(json!({ "lahde": "jellyfin", "virhe": "unreachable", "tiedostot": [], "rivit": [] })));
        }
    };
    let mut tiedostot: Vec<JfTiedosto> = lista
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|f| {
                    Some(JfTiedosto {
                        nimi: f["Name"].as_str()?.to_string(),
                        koko: f["Size"].as_u64().unwrap_or(0),
                        muokattu: f["DateModified"].as_str().unwrap_or_default().to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    tiedostot.sort_by(|a, b| b.muokattu.cmp(&a.muokattu));
    // Vain listassa oleva nimi kelpaa (ei polkuja käyttäjältä Jellyfinille).
    let valittu = match pyydetty {
        Some(n) => tiedostot.iter().find(|t| t.nimi == n).map(|t| t.nimi.clone()),
        None => tiedostot.iter().find(|t| t.nimi.starts_with("log_")).or(tiedostot.first()).map(|t| t.nimi.clone()),
    };
    let Some(valittu) = valittu else {
        return Ok(Json(json!({ "lahde": "jellyfin", "tiedostot": tiedostot, "rivit": [] })));
    };
    let teksti = match state.jf.admin_text("/System/Logs/Log", &[("name", valittu.clone())]).await {
        Ok(t) => t,
        Err(e) => {
            tracing::warn!(tapahtuma = "loki_jellyfin", virhe = %e, tiedosto = %valittu, "Jellyfinin lokitiedostoa ei saatu");
            return Ok(Json(json!({ "lahde": "jellyfin", "virhe": "unreachable", "tiedostot": tiedostot, "tiedosto": valittu, "rivit": [] })));
        }
    };
    let (rivit, katkaistu) = hanta(&teksti, JF_RIVEJA);
    Ok(Json(json!({
        "lahde": "jellyfin",
        "tiedostot": tiedostot,
        "tiedosto": valittu,
        "katkaistu": katkaistu,
        "rivit": rivit,
    })))
}

/// Tekstin viimeiset `n` riviä peitettyinä. Palauttaa myös tiedon, jäikö alusta rivejä pois.
fn hanta(teksti: &str, n: usize) -> (Vec<String>, bool) {
    let kaikki: Vec<&str> = teksti.lines().collect();
    let alku = kaikki.len().saturating_sub(n);
    (kaikki[alku..].iter().map(|r| katkaise(&peita(r))).collect(), alku > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peittaa_salaisuudet() {
        let s = peita("GET /Items?api_key=abcdef123456&x=1 Authorization: MediaBrowser Client=\"x\", Token=\"deadbeef99\"");
        assert!(!s.contains("abcdef123456"), "{s}");
        assert!(!s.contains("deadbeef99"), "{s}");
        assert!(s.contains("api_key=***"), "{s}");
        assert!(s.contains("x=1"), "{s}");
        let s = peita("Bearer eyJhbGciOiJIUzI1NiJ9.abc password=hunter2 /stream/AbCdEfGhIjKlMnOpQrSt.mp4 sig=0123456789");
        assert!(!s.contains("eyJhbGci") && !s.contains("hunter2") && !s.contains("AbCdEfGhIjKlMnOp") && !s.contains("0123456789"), "{s}");
        // Tavallinen teksti säilyy.
        assert_eq!(peita("kirjasto Elokuvat skannattu, 12 uutta"), "kirjasto Elokuvat skannattu, 12 uutta");
        assert_eq!(peita("tokens: 5"), "tokens: 5");
    }

    #[test]
    fn hanta_ja_katkaisu() {
        let t = (1..=10).map(|i| format!("rivi {i}")).collect::<Vec<_>>().join("\n");
        let (r, k) = hanta(&t, 3);
        assert_eq!(r, vec!["rivi 8", "rivi 9", "rivi 10"]);
        assert!(k);
        let (r, k) = hanta(&t, 30);
        assert_eq!(r.len(), 10);
        assert!(!k);
        assert!(katkaise(&"x".repeat(RIVI_MAX + 10)).ends_with(" …"));
    }

    #[test]
    fn puskuri_pyorii() {
        for i in 0..(KAPASITEETTI + 5) {
            lisaa("INFO", "testi", &format!("viesti {i} token=salainen"), String::new(), false);
        }
        let p = PUSKURI.lock().unwrap();
        assert_eq!(p.rivit.len(), KAPASITEETTI);
        assert!(p.rivit.back().unwrap().viesti.ends_with("token=***"));
        assert!(p.rivit.front().unwrap().n < p.rivit.back().unwrap().n);
    }
}
