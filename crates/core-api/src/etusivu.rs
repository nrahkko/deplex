//! Etusivun rivit profiileittain (beta.43, päätös 7.11.2026, vikailmoitus 7.11. klo 9.44).
//!
//! Profiili valitsee Asetukset → Yleiset → Etusivu, mitkä rivit etusivulla näkyvät ja missä
//! järjestyksessä: Jatka katselua, Seuraavaksi, Oma lista, Palvelut, kirjaston uusimmat,
//! lajityyppi (elokuvat tai sarjat), satunnaiset, katsomattomat ja Suora TV (valitut kanavat,
//! nyt menossa). Määritys on taulussa `profile_home` (migraatio 21); rivin puuttuminen = oletus,
//! joka on sama kuin beta.42:n kiinteä järjestys, joten päivitys ei muuta kenenkään etusivua.
//!
//! Rajapinta: `GET /api/me/etusivu` (määritys tai oletus + valikoima), `PUT /api/me/etusivu`
//! (koko lista), `DELETE /api/me/etusivu` (takaisin oletukseen). Ei vaadi PIN-koodia, kuten teema.
//! `GET /api/home` rakentaa rivit määrityksen mukaan (`media::home`).
//!
//! Vanhat asiakkaat (TV-sovellus beta.10–42) kutsuvat samaa `/api/home`-rajapintaa: ne saavat
//! uuden järjestyksen ja lajityyppi-, satunnais- ja katsomattomat-rivit sellaisinaan (tavallisia
//! elokuvia ja sarjoja, `title` mukana). `services`- ja `livetv`-riveillä ei ole `items`-kohteita,
//! ja TV-sovellus jättää tyhjät rivit pois (`KotiRuutu.kt`), joten ne eivät riko vanhaa sovellusta.

use axum::{Json, extract::State};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{
    auth::session::Viewer,
    db::Profile,
    error::{AppError, AppResult},
    media::{Kirjasto, valid_id},
    state::AppState,
};

/// Rivejä enintään; kanavia Suora TV -rivillä enintään.
pub const MAX_RIVIT: usize = 20;
pub const MAX_KANAVAT: usize = 12;

/// Yksi etusivun rivi. `kind` on sama kuin `/api/home`-vastauksen `kind`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields, rename = "EtusivuRivi"))]
pub enum Rivi {
    Resume,
    Nextup,
    Favorites,
    Services,
    /// 1.3: Uutta sinulle (katsomattomat uutuudet edellisen käynnin jälkeen; ks. `uutuudet::rivi`).
    Uutuudet,
    /// 1.4: Sinulle (suositukset arvioiden ja katselun perusteella; ks. `suositukset`).
    Sinulle,
    /// 1.4: Koska tykkäsit … (yhtä tykättyä tai katsottua muistuttavat; ks. `suositukset`).
    Koska,
    /// Kirjaston uusimmat (`library` = Jellyfinin kirjaston tunniste).
    Latest { library: String },
    /// Lajityypin uusimmat elokuvat tai sarjat.
    Genre {
        genre: String,
        #[serde(rename = "type")]
        kind: Tyyppi,
    },
    /// Satunnaisia elokuvia tai sarjoja (vaihtuu joka latauksella).
    Random {
        #[serde(rename = "type")]
        kind: Tyyppi,
    },
    /// Katsomattomia, uusin ensin.
    Unplayed {
        #[serde(rename = "type")]
        kind: Tyyppi,
    },
    /// Suora TV: valitut kanavat ja mitä niillä on nyt menossa. Selain hakee kanavat
    /// `/api/livetv/channels`-rajapinnasta; ydin antaa vain kanavaluettelon.
    Livetv { channels: Vec<String> },
    /// beta.44: pelit RomM:stä (`latest` uusimmat, `favorites` suosikit). Kaikille profiileille samat (P-PELI1 A);
    /// lapsiprofiilin pelitila rajaa (P-PELI2). Ei televisiossa.
    Games { list: crate::pelit::Lista },
    /// 1.10: kuvat Immichistä (pääprofiilille päivän muistot tai uusimmat, muille sallittujen albumien uusimmat;
    /// ks. `kuvat::rivi`). Näkyy vain, kun tilillä on Immich-avain. Ei televisiossa.
    Kuvat,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub enum Tyyppi {
    Movie,
    Series,
}

impl Tyyppi {
    pub fn jellyfin(self) -> &'static str {
        match self {
            Tyyppi::Movie => "Movie",
            Tyyppi::Series => "Series",
        }
    }
}

/// Kanavan tunniste: Jellyfinin tunniste tai oman kanavan tunniste (`oma-…`), vain turvalliset merkit.
fn kanava_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Tarkistaa määrityksen. Virhe = selkokielinen syy (400).
pub fn tarkista(rivit: &[Rivi], profile: &Profile) -> Result<(), String> {
    if rivit.is_empty() {
        return Err("etusivulla on oltava vähintään yksi rivi".into());
    }
    if rivit.len() > MAX_RIVIT {
        return Err(format!("enintään {MAX_RIVIT} riviä"));
    }
    for r in rivit {
        match r {
            Rivi::Latest { library } => {
                if !valid_id(library) {
                    return Err("virheellinen kirjaston tunniste".into());
                }
            }
            Rivi::Genre { genre, .. } => {
                let g = genre.trim();
                if g.is_empty() || g.chars().count() > 60 || g.chars().any(char::is_control) {
                    return Err("lajityypin nimi 1–60 merkkiä".into());
                }
            }
            Rivi::Livetv { channels } => {
                if !profile.live_tv_allowed() {
                    return Err("suora TV ei ole käytössä tällä profiililla".into());
                }
                if channels.is_empty() || channels.len() > MAX_KANAVAT {
                    return Err(format!("valitse 1–{MAX_KANAVAT} kanavaa"));
                }
                if channels.iter().any(|c| !kanava_ok(c)) {
                    return Err("virheellinen kanavan tunniste".into());
                }
            }
            Rivi::Resume
            | Rivi::Nextup
            | Rivi::Favorites
            | Rivi::Services
            | Rivi::Uutuudet
            | Rivi::Sinulle
            | Rivi::Koska
            | Rivi::Random { .. }
            | Rivi::Unplayed { .. }
            | Rivi::Games { .. }
            | Rivi::Kuvat => {}
        }
    }
    // Samaa kiinteää riviä ei kahdesti (kirjasto- ja lajityyppirivit saavat toistua eri parametrein).
    for (i, a) in rivit.iter().enumerate() {
        if rivit[..i].contains(a) {
            return Err("sama rivi on listalla kahdesti".into());
        }
    }
    Ok(())
}

/// Profiilin määritys tai `None` = oletus. Kannan virhe ei kaada etusivua: silloin oletus.
pub async fn lue(db: &PgPool, profile: Uuid) -> Option<Vec<Rivi>> {
    let r = sqlx::query("select rows from profile_home where profile_id = $1").bind(profile).fetch_optional(db).await;
    match r {
        Ok(Some(row)) => {
            let v: Value = row.try_get("rows").ok()?;
            match serde_json::from_value::<Vec<Rivi>>(v) {
                Ok(rivit) if !rivit.is_empty() => Some(rivit),
                Ok(_) => None,
                Err(e) => {
                    tracing::warn!(virhe = %e, profiili = %profile, "etusivun määritys ei kelpaa, käytetään oletusta");
                    None
                }
            }
        }
        Ok(None) => None,
        Err(e) => {
            tracing::warn!(virhe = %e, "etusivun määrityksen luku");
            None
        }
    }
}

/// Oletusjärjestys = beta.42: Palvelut ennen rivejä; kirjastot Jellyfinin järjestyksessä.
/// Oletusrivit. beta.44: pelirivit (uusimmat, suosikit) kirjastojen jälkeen, kun pelivirta on käytössä profiilille.
/// 1.10: kuvarivi Seuraavaksi-rivin perään, kun Kuvat on profiilille käytössä.
pub fn oletus(kirjastot: &[Kirjasto], pelit: bool, kuvat: bool) -> Vec<Rivi> {
    // 1.4: Sinulle Uutta sinulle -rivin perään, Koska tykkäsit … Oma listan perään (näkyvät vain, kun on suositeltavaa).
    let mut v = vec![Rivi::Services, Rivi::Resume, Rivi::Nextup];
    if kuvat {
        v.push(Rivi::Kuvat);
    }
    v.extend([Rivi::Uutuudet, Rivi::Sinulle, Rivi::Favorites, Rivi::Koska]);
    v.extend(kirjastot.iter().map(|k| Rivi::Latest { library: k.id.clone() }));
    if pelit {
        v.push(Rivi::Games { list: crate::pelit::Lista::Latest });
        v.push(Rivi::Games { list: crate::pelit::Lista::Favorites });
    }
    v
}

fn vastaus(rivit: Option<&[Rivi]>, kirjastot: &[Kirjasto], profile: &Profile, pelit: bool, kuvat: bool) -> Value {
    let custom = rivit.is_some();
    let rows = rivit.map(|r| r.to_vec()).unwrap_or_else(|| oletus(kirjastot, pelit, kuvat));
    json!({
        "custom": custom,
        "rows": rows,
        "options": {
            "libraries": kirjastot.iter().map(|k| json!({ "id": k.id, "name": k.name, "type": k.kind })).collect::<Vec<_>>(),
            "liveTv": profile.live_tv_allowed(),
            "games": pelit,
            "photos": kuvat,
            "maxRows": MAX_RIVIT,
            "maxChannels": MAX_KANAVAT,
        }
    })
}

async fn kirjastot(state: &AppState, v: &Viewer) -> Vec<Kirjasto> {
    // Kirjastot profiilin näkymästä (samat kuin etusivulla). Virhe = tyhjä lista, ei 500: asetussivu toimii silti.
    match crate::media::home_libraries(state, v).await {
        Ok(l) => l,
        Err(e) => {
            tracing::debug!(virhe = %e, "kirjastolista etusivun asetuksiin jäi tyhjäksi");
            Vec::new()
        }
    }
}

/// `GET /api/me/etusivu`
pub async fn hae(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    // 0.9.0: yksityisessä näkymässä vain yksityiset kirjastot oletusjärjestyksessä (ei palveluita eikä pelejä).
    if v.yksityinen {
        let libs = kirjastot(&state, &v).await;
        let mut rivit = oletus(&libs, false, false);
        rivit.retain(|r| !matches!(r, Rivi::Services));
        let mut out = vastaus(Some(&rivit), &libs, &v.profile, false, false);
        out["custom"] = json!(false);
        out["options"]["liveTv"] = json!(false);
        return Ok(Json(out));
    }
    let rivit = lue(&state.db, v.profile.id).await;
    let libs = kirjastot(&state, &v).await;
    let pelit = crate::pelit::kaytossa(&state, &v.auth, &v.profile).await;
    let kuvat = crate::kuvat::kaytossa(&state, &v.auth, &v.profile).await;
    Ok(Json(vastaus(rivit.as_deref(), &libs, &v.profile, pelit, kuvat)))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields, rename = "EtusivuMuutos"))]
pub struct Muutos {
    rows: Vec<Rivi>,
}

/// `PUT /api/me/etusivu`: koko lista järjestyksessä.
pub async fn aseta(State(state): State<AppState>, v: Viewer, Json(b): Json<Muutos>) -> AppResult<Json<Value>> {
    if v.yksityinen {
        return Err(AppError::Forbidden("etusivua ei muokata yksityisessä näkymässä"));
    }
    let p = &v.profile;
    let rivit: Vec<Rivi> = b
        .rows
        .into_iter()
        .map(|r| match r {
            Rivi::Genre { genre, kind } => Rivi::Genre { genre: genre.trim().to_string(), kind },
            r => r,
        })
        .collect();
    tarkista(&rivit, p).map_err(AppError::BadRequest)?;
    let pelit = crate::pelit::kaytossa(&state, &v.auth, p).await;
    if !pelit && rivit.iter().any(|r| matches!(r, Rivi::Games { .. })) {
        return Err(AppError::BadRequest("pelirivit eivät ole käytössä tällä profiililla".into()));
    }
    let kuvat = crate::kuvat::kaytossa(&state, &v.auth, p).await;
    if !kuvat && rivit.contains(&Rivi::Kuvat) {
        return Err(AppError::BadRequest("kuvat eivät ole käytössä tällä profiililla".into()));
    }
    sqlx::query(
        "insert into profile_home (profile_id, rows) values ($1, $2)
         on conflict (profile_id) do update set rows = excluded.rows, updated_at = now()",
    )
    .bind(p.id)
    .bind(json!(rivit))
    .execute(&state.db)
    .await?;
    tracing::info!(tapahtuma = "etusivu", profiili = %p.id, riveja = rivit.len(), "etusivun rivit tallennettu");
    let libs = kirjastot(&state, &v).await;
    Ok(Json(vastaus(Some(&rivit), &libs, p, pelit, kuvat)))
}

/// `DELETE /api/me/etusivu`: takaisin oletukseen.
pub async fn palauta(State(state): State<AppState>, v: Viewer) -> AppResult<Json<Value>> {
    if v.yksityinen {
        return Err(AppError::Forbidden("etusivua ei muokata yksityisessä näkymässä"));
    }
    let p = &v.profile;
    sqlx::query("delete from profile_home where profile_id = $1").bind(p.id).execute(&state.db).await?;
    tracing::info!(tapahtuma = "etusivu", profiili = %p.id, "etusivun rivit palautettu oletukseen");
    let libs = kirjastot(&state, &v).await;
    let pelit = crate::pelit::kaytossa(&state, &v.auth, p).await;
    let kuvat = crate::kuvat::kaytossa(&state, &v.auth, p).await;
    Ok(Json(vastaus(None, &libs, p, pelit, kuvat)))
}

/// 1.10 (päätös 6.12.2026): kun Kuvat tulee profiilille käyttöön (avain liitetään tai albumit sallitaan), kuvarivi
/// lisätään myös omaan etusivumääritykseen Seuraavaksi-rivin perään (tai alkuun). Oletusta käyttävä profiili saa
/// rivin oletuksesta. Rivin saa pois *Muokkaa etusivua* -kohdasta; sitä ei lisätä uudelleen, ellei avainta tai
/// albumeja liitetä uudelleen. Virhe ei kaada liitosta.
pub async fn lisaa_kuvarivi(db: &PgPool, profile: Uuid) {
    let Some(mut rivit) = lue(db, profile).await else { return };
    if rivit.contains(&Rivi::Kuvat) || rivit.len() >= MAX_RIVIT {
        return;
    }
    let kohta = rivit
        .iter()
        .position(|r| *r == Rivi::Nextup)
        .or_else(|| rivit.iter().position(|r| *r == Rivi::Resume))
        .map(|i| i + 1)
        .unwrap_or(0);
    rivit.insert(kohta, Rivi::Kuvat);
    if let Err(e) = sqlx::query("update profile_home set rows = $2, updated_at = now() where profile_id = $1")
        .bind(profile)
        .bind(json!(rivit))
        .execute(db)
        .await
    {
        tracing::warn!(virhe = %e, "kuvarivin lisäys etusivulle");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profiili(kind: &str, live: Option<bool>) -> Profile {
        Profile {
            id: Uuid::nil(),
            account_id: Uuid::nil(),
            name: "T".into(),
            kind: kind.into(),
            avatar_color: "a".into(),
            pin_hash: None,
            failed_pin_attempts: 0,
            pin_locked_until: None,
            lockout_count: 0,
            max_rating: None,
            allowed_libraries: vec![],
            theme: "yo".into(),
            subtitle_size: "m".into(),
            live_tv: live,
            jf_user_id: None,
            jf_secret: None,
        }
    }

    #[test]
    fn json_muoto() {
        let v: Vec<Rivi> = serde_json::from_value(json!([
            {"kind":"resume"},
            {"kind":"latest","library":"0123456789abcdef0123456789abcdef"},
            {"kind":"genre","genre":"Komedia","type":"movie"},
            {"kind":"random","type":"series"},
            {"kind":"livetv","channels":["abc","oma-1"]}
        ]))
        .unwrap();
        assert_eq!(v.len(), 5);
        assert_eq!(json!(v[2]), json!({"kind":"genre","genre":"Komedia","type":"movie"}));
        assert!(serde_json::from_value::<Vec<Rivi>>(json!([{"kind":"pelit"}])).is_err(), "tuntematon tyyppi hylätään");
    }

    #[test]
    fn tarkistus() {
        let aikuinen = profiili("adult", None);
        let lapsi = profiili("child", None);
        let lib = "0123456789abcdef0123456789abcdef".to_string();
        assert!(tarkista(&[], &aikuinen).is_err());
        assert!(tarkista(&[Rivi::Resume, Rivi::Latest { library: lib.clone() }], &aikuinen).is_ok());
        assert!(tarkista(&[Rivi::Latest { library: "x".into() }], &aikuinen).is_err());
        assert!(tarkista(&[Rivi::Resume, Rivi::Resume], &aikuinen).is_err(), "sama rivi kahdesti");
        assert!(tarkista(&[Rivi::Genre { genre: " ".into(), kind: Tyyppi::Movie }], &aikuinen).is_err());
        let tv = Rivi::Livetv { channels: vec!["abc".into()] };
        assert!(tarkista(std::slice::from_ref(&tv), &aikuinen).is_ok());
        assert!(tarkista(std::slice::from_ref(&tv), &lapsi).is_err(), "lapsi ilman lupaa ei saa Suora TV -riviä");
        assert!(tarkista(std::slice::from_ref(&tv), &profiili("child", Some(true))).is_ok());
        assert!(tarkista(&[Rivi::Livetv { channels: vec![] }], &aikuinen).is_err());
        assert!(tarkista(&[Rivi::Livetv { channels: vec!["a b".into()] }], &aikuinen).is_err());
        let liikaa: Vec<Rivi> = (0..MAX_RIVIT + 1).map(|i| Rivi::Genre { genre: format!("g{i}"), kind: Tyyppi::Movie }).collect();
        assert!(tarkista(&liikaa, &aikuinen).is_err());
    }

    #[test]
    fn oletus_on_beta42() {
        let libs = vec![
            Kirjasto { id: "a".into(), name: "Elokuvat".into(), kind: "movies".into() },
            Kirjasto { id: "b".into(), name: "Sarjat".into(), kind: "tvshows".into() },
        ];
        let o = oletus(&libs, false, false);
        assert_eq!(o[0], Rivi::Services);
        assert_eq!(o[1], Rivi::Resume);
        assert_eq!(o[2], Rivi::Nextup);
        // 1.3: Uutta sinulle Seuraavaksi-rivin perään.
        assert_eq!(o[3], Rivi::Uutuudet);
        assert_eq!(serde_json::to_value(&o[3]).unwrap(), json!({"kind": "uutuudet"}));
        // 1.4: Sinulle Uutta sinulle -rivin perään, Koska tykkäsit … Oma listan perään.
        assert_eq!(o[4], Rivi::Sinulle);
        assert_eq!(serde_json::to_value(&o[4]).unwrap(), json!({"kind": "sinulle"}));
        assert_eq!(o[5], Rivi::Favorites);
        assert_eq!(o[6], Rivi::Koska);
        assert_eq!(serde_json::to_value(&o[6]).unwrap(), json!({"kind": "koska"}));
        assert_eq!(o[7], Rivi::Latest { library: "a".into() });
        assert_eq!(o.len(), 9);
        // beta.44: pelirivit kirjastojen jälkeen, kun pelivirta on käytössä.
        let p = oletus(&libs, true, false);
        assert_eq!(&p[..9], &o[..]);
        assert_eq!(p[9], Rivi::Games { list: crate::pelit::Lista::Latest });
        assert_eq!(p[10], Rivi::Games { list: crate::pelit::Lista::Favorites });
        let j = serde_json::to_value(&p[9]).unwrap();
        assert_eq!(j, json!({"kind": "games", "list": "latest"}));
        // 1.10: kuvarivi Seuraavaksi-rivin perään, kun Kuvat on käytössä; muuten järjestys ennallaan.
        let k = oletus(&libs, false, true);
        assert_eq!(k[3], Rivi::Kuvat);
        assert_eq!(serde_json::to_value(&k[3]).unwrap(), json!({"kind": "kuvat"}));
        assert_eq!(&k[4..], &o[3..]);
    }
}
