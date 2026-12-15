//! Profiilin ulkoasu (beta.45, päätös 7.11.2026, P-ILME A): oma teema ja kaikkiin teemoihin pätevät säädöt.
//!
//! - **Oma teema** (`theme = 'oma'`): korostusväri (valmis tai vapaa `#rrggbb`) ja pohja tumma / vaalea /
//!   laitteen mukaan. Käyttöliittymä laskee korostuksesta riittävän kontrastin pohjaa vasten (WCAG 4,5:1).
//! - **Tekstin koko** (normaali / suuri / suurin) ja **korttien tiheys** (väljä / tiivis) pätevät kaikissa teemoissa.
//!
//! Taulu `profile_ilme` (migraatio 24); rivin puuttuminen = oletukset. Ei vaadi PIN-koodia (kuten teema).

use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::{AppError, AppResult};

pub const OLETUSKOROSTUS: &str = "#e0bc68";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ilme {
    pub korostus: String,
    pub pohja: String,
    pub koko: String,
    pub tiheys: String,
    /// 0.37.0: ulkoasu (skin), ks. `ulkoasut.rs`.
    pub ulkoasu: String,
}

impl Default for Ilme {
    fn default() -> Self {
        Self { korostus: OLETUSKOROSTUS.into(), pohja: "tumma".into(), koko: "normaali".into(), tiheys: "valja".into(), ulkoasu: crate::ulkoasut::OLETUS.into() }
    }
}

/// Rajapinnan nimet ↔ kannan arvot.
const POHJAT: [(&str, &str); 3] = [("dark", "tumma"), ("light", "vaalea"), ("system", "jarjestelma")];
const KOOT: [(&str, &str); 3] = [("normal", "normaali"), ("large", "suuri"), ("larger", "suurin")];
const TIHEYDET: [(&str, &str); 2] = [("comfortable", "valja"), ("compact", "tiivis")];

fn ulos(taulu: &[(&'static str, &'static str)], kanta: &str) -> &'static str {
    taulu.iter().find(|(_, k)| *k == kanta).map_or(taulu[0].0, |(a, _)| a)
}

fn sisaan(taulu: &[(&'static str, &'static str)], api: &str, mika: &str) -> AppResult<&'static str> {
    taulu.iter().find(|(a, _)| *a == api).map(|(_, k)| *k).ok_or_else(|| {
        let sallitut: Vec<&str> = taulu.iter().map(|(a, _)| *a).collect();
        AppError::BadRequest(format!("{mika}: {}", sallitut.join(", ")))
    })
}

pub fn kelpo_vari(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

impl Ilme {
    pub fn json(&self) -> Value {
        json!({
            "accent": self.korostus,
            "base": ulos(&POHJAT, &self.pohja),
            "textSize": ulos(&KOOT, &self.koko),
            "density": ulos(&TIHEYDET, &self.tiheys),
            "skin": self.ulkoasu,
        })
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct IlmeBody {
    pub accent: Option<String>,
    pub base: Option<String>,
    pub text_size: Option<String>,
    pub density: Option<String>,
    /// 0.37.0: ulkoasun tunniste (sisäänrakennettu tai asennettu paketti).
    pub skin: Option<String>,
}

/// Uusi ulkoasu: vanha + muutokset. Virhe = 400 ilman kannan muutosta.
pub fn yhdista(vanha: &Ilme, b: &IlmeBody) -> AppResult<Ilme> {
    let mut u = vanha.clone();
    if let Some(a) = &b.accent {
        if !kelpo_vari(a) {
            return Err(AppError::BadRequest("korostusväri muodossa #rrggbb".into()));
        }
        u.korostus = a.to_ascii_lowercase();
    }
    if let Some(x) = &b.base {
        u.pohja = sisaan(&POHJAT, x, "pohja")?.into();
    }
    if let Some(x) = &b.text_size {
        u.koko = sisaan(&KOOT, x, "tekstin koko")?.into();
    }
    if let Some(x) = &b.density {
        u.tiheys = sisaan(&TIHEYDET, x, "tiheys")?.into();
    }
    if let Some(x) = &b.skin {
        if !crate::ulkoasut::olemassa(x) {
            return Err(AppError::BadRequest("tuntematon ulkoasu".into()));
        }
        u.ulkoasu = x.clone();
    }
    Ok(u)
}

pub async fn hae(db: &PgPool, profile_id: Uuid) -> Ilme {
    let r: Option<(String, String, String, String, String)> =
        sqlx::query_as("select korostus, pohja, koko, tiheys, ulkoasu from profile_ilme where profile_id = $1")
            .bind(profile_id)
            .fetch_optional(db)
            .await
            .unwrap_or_else(|e| {
                tracing::warn!(virhe = %e, "ulkoasua ei saatu; käytetään oletusta");
                None
            });
    r.map_or_else(Ilme::default, |(korostus, pohja, koko, tiheys, ulkoasu)| {
        // Poistettu paketti (esim. kansio siirretty käsin): Deplex-ulkoasu.
        let ulkoasu = if crate::ulkoasut::olemassa(&ulkoasu) { ulkoasu } else { crate::ulkoasut::OLETUS.into() };
        Ilme { korostus, pohja, koko, tiheys, ulkoasu }
    })
}

pub async fn tallenna(db: &PgPool, profile_id: Uuid, i: &Ilme) -> AppResult<()> {
    sqlx::query(
        "insert into profile_ilme (profile_id, korostus, pohja, koko, tiheys, ulkoasu) values ($1, $2, $3, $4, $5, $6)
         on conflict (profile_id) do update set korostus = excluded.korostus, pohja = excluded.pohja,
             koko = excluded.koko, tiheys = excluded.tiheys, ulkoasu = excluded.ulkoasu, updated_at = now()",
    )
    .bind(profile_id)
    .bind(&i.korostus)
    .bind(&i.pohja)
    .bind(&i.koko)
    .bind(&i.tiheys)
    .bind(&i.ulkoasu)
    .execute(db)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oletus_ja_json() {
        let v = Ilme::default().json();
        assert_eq!(v, json!({"accent": "#e0bc68", "base": "dark", "textSize": "normal", "density": "comfortable", "skin": "deplex"}));
    }

    #[test]
    fn yhdistaminen() {
        let b = IlmeBody { accent: Some("#2C6FB5".into()), base: Some("system".into()), ..Default::default() };
        let u = yhdista(&Ilme::default(), &b).unwrap();
        assert_eq!((u.korostus.as_str(), u.pohja.as_str(), u.koko.as_str()), ("#2c6fb5", "jarjestelma", "normaali"));
        let b = IlmeBody { text_size: Some("larger".into()), density: Some("compact".into()), ..Default::default() };
        let u2 = yhdista(&u, &b).unwrap();
        assert_eq!(u2.json()["textSize"], "larger");
        assert_eq!(u2.json()["density"], "compact");
        assert_eq!(u2.korostus, "#2c6fb5", "muuttamaton säilyy");
    }

    #[test]
    fn virheet() {
        for b in [
            IlmeBody { accent: Some("red".into()), ..Default::default() },
            IlmeBody { accent: Some("#12345".into()), ..Default::default() },
            IlmeBody { accent: Some("#gggggg".into()), ..Default::default() },
            IlmeBody { base: Some("tumma".into()), ..Default::default() },
            IlmeBody { text_size: Some("huge".into()), ..Default::default() },
            IlmeBody { density: Some("".into()), ..Default::default() },
        ] {
            assert!(yhdista(&Ilme::default(), &b).is_err(), "{b:?}");
        }
    }
}
