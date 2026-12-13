//! Varmuuskopio ylläpidosta ja palautus palvelimen komennolla (0.33.0, päätös 13.12.2026).
//!
//! Varmuuskopio on yksi `tar.gz`-tiedosto: tietokannan taulut (PostgreSQL:n COPY-tekstimuoto, yksi
//! tiedosto taulua kohti), `tiedot.json` (Deplexin versio, ajetut migraatiot, taulujen sarakkeet ja
//! rivimäärät, sekvenssit) ja ytimen data-kansion tiedostot (itse luodut avaimet). Mediamoottorin
//! kirjastotietokanta ja itse media eivät ole mukana.
//!
//! Ytimen levykuvassa ei ole `pg_dump`ia, joten kopio luetaan yhdessä lukutapahtumassa
//! (REPEATABLE READ), jolloin taulut ovat keskenään samasta hetkestä.
//!
//! Palautus (`deplex restore-backup <tiedosto> --yes`) tyhjentää kannan, ajaa migraatiot siihen
//! tilaan, jossa kopio otettiin, lataa taulut viiteavainten järjestyksessä ja ajaa lopuksi uudemmat
//! migraatiot. Vanhemman version kopio palautuu siis uudempaan Deplexiin, uudemman kopio vanhempaan ei.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};

use anyhow::{Context, bail};
use axum::{
    Json,
    extract::State,
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgConnection, PgPool, Row};
use time::OffsetDateTime;

use crate::{
    auth::session::AdminAuth,
    db,
    error::{AppError, AppResult},
    state::AppState,
};

pub const MUOTO: u32 = 1;
const TIEDOT: &str = "tiedot.json";
const MIGRAATIOTAULU: &str = "_sqlx_migrations";
/// Data-kansiosta otetaan vain pienet tiedostot (avaimet); suurempi ei ole ytimen kirjoittama.
const DATA_TIEDOSTO_KATTO: u64 = 1024 * 1024;
/// Kertakäyttöinen asennustunniste ei kuulu kopioon.
const DATA_OHITA: &[&str] = &["secrets/setup-token"];

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Taulu {
    pub nimi: String,
    pub sarakkeet: Vec<String>,
    pub rivit: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Sekvenssi {
    pub nimi: String,
    pub arvo: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Tiedot {
    pub muoto: u32,
    pub versio: String,
    pub luotu: String,
    /// Kopion hetkellä ajetut migraatiot (numerot eivät ole aikajärjestyksessä, joten koko joukko).
    pub migraatiot: Vec<i64>,
    pub taulut: Vec<Taulu>,
    pub sekvenssit: Vec<Sekvenssi>,
    /// Data-kansion tiedostot (polut kansion sisällä).
    pub tiedostot: Vec<String>,
}

fn nimi_kelpaa(n: &str) -> bool {
    !n.is_empty() && n.len() <= 63 && n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') && !n.as_bytes()[0].is_ascii_digit()
}

fn lainaa(n: &str) -> String {
    format!("\"{}\"", n.replace('"', "\"\""))
}

fn sarakelista(s: &[String]) -> String {
    s.iter().map(|c| lainaa(c)).collect::<Vec<_>>().join(", ")
}

/// Data-kansion pienet tiedostot (polku kansion sisällä, sisältö).
fn data_tiedostot(juuri: &Path) -> Vec<(String, Vec<u8>)> {
    fn kulje(juuri: &Path, kansio: &Path, ulos: &mut Vec<(String, Vec<u8>)>, syvyys: u8) {
        let Ok(lista) = std::fs::read_dir(kansio) else { return };
        let mut polut: Vec<PathBuf> = lista.filter_map(|e| e.ok().map(|e| e.path())).collect();
        polut.sort();
        for p in polut {
            let Ok(meta) = std::fs::symlink_metadata(&p) else { continue };
            if meta.is_dir() {
                if syvyys < 4 {
                    kulje(juuri, &p, ulos, syvyys + 1);
                }
            } else if meta.is_file() && meta.len() <= DATA_TIEDOSTO_KATTO {
                let Ok(suht) = p.strip_prefix(juuri) else { continue };
                let nimi = suht.to_string_lossy().replace('\\', "/");
                if DATA_OHITA.contains(&nimi.as_str()) {
                    continue;
                }
                if let Ok(sisalto) = std::fs::read(&p) {
                    ulos.push((nimi, sisalto));
                }
            }
        }
    }
    let mut ulos = Vec::new();
    kulje(juuri, juuri, &mut ulos, 0);
    ulos
}

async fn taulut(c: &mut PgConnection) -> anyhow::Result<Vec<String>> {
    let rivit = sqlx::query(
        "select c.relname::text from pg_class c join pg_namespace n on n.oid = c.relnamespace \
         where n.nspname = 'public' and c.relkind = 'r' and c.relname <> $1 order by 1",
    )
    .bind(MIGRAATIOTAULU)
    .fetch_all(&mut *c)
    .await?;
    Ok(rivit.iter().map(|r| r.get::<String, _>(0)).collect())
}

async fn sarakkeet(c: &mut PgConnection, taulu: &str) -> anyhow::Result<Vec<String>> {
    let rivit = sqlx::query(
        "select a.attname::text from pg_attribute a join pg_class c on c.oid = a.attrelid join pg_namespace n on n.oid = c.relnamespace \
         where n.nspname = 'public' and c.relname = $1 and a.attnum > 0 and not a.attisdropped and a.attgenerated = '' order by a.attnum",
    )
    .bind(taulu)
    .fetch_all(&mut *c)
    .await?;
    Ok(rivit.iter().map(|r| r.get::<String, _>(0)).collect())
}

async fn ajetut_migraatiot(c: &mut PgConnection) -> anyhow::Result<Vec<i64>> {
    let rivit = sqlx::query(&format!("select version from {MIGRAATIOTAULU} where success order by version")).fetch_all(&mut *c).await?;
    Ok(rivit.iter().map(|r| r.get::<i64, _>(0)).collect())
}

/// Luo varmuuskopion (tar.gz) muistiin. Ei muuta kantaa.
pub async fn luo(pool: &PgPool, data_dir: &Path) -> anyhow::Result<(Tiedot, Vec<u8>)> {
    let mut c = pool.acquire().await.context("tietokantayhteys")?;
    sqlx::query("begin transaction isolation level repeatable read read only").execute(&mut *c).await?;
    let tulos = lue_kanta(&mut c).await;
    // Lukutapahtuma päätetään aina, ettei yhteys palaa altaaseen tapahtuma auki.
    let _ = sqlx::query("rollback").execute(&mut *c).await;
    let (mut tiedot, sisallot) = tulos?;
    let data = data_tiedostot(data_dir);
    tiedot.tiedostot = data.iter().map(|(n, _)| n.clone()).collect();

    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default()));
    let aika = OffsetDateTime::now_utc().unix_timestamp().max(0) as u64;
    let mut lisaa = |nimi: &str, sisalto: &[u8]| -> anyhow::Result<()> {
        let mut h = tar::Header::new_gnu();
        h.set_size(sisalto.len() as u64);
        h.set_mode(0o600);
        h.set_mtime(aika);
        h.set_cksum();
        tar.append_data(&mut h, nimi, sisalto).with_context(|| format!("varmuuskopion osa {nimi}"))
    };
    lisaa(TIEDOT, &serde_json::to_vec_pretty(&tiedot)?)?;
    for (taulu, sisalto) in &sisallot {
        lisaa(&format!("kanta/{taulu}.copy"), sisalto)?;
    }
    for (nimi, sisalto) in &data {
        lisaa(&format!("data/{nimi}"), sisalto)?;
    }
    let gz = tar.into_inner().context("varmuuskopion kokoaminen")?;
    let tavut = gz.finish().context("varmuuskopion pakkaus")?;
    Ok((tiedot, tavut))
}

async fn lue_kanta(c: &mut PgConnection) -> anyhow::Result<(Tiedot, Vec<(String, Vec<u8>)>)> {
    let migraatiot = ajetut_migraatiot(c).await.context("ajetut migraatiot")?;
    let mut kuvaukset = Vec::new();
    let mut sisallot = Vec::new();
    for taulu in taulut(c).await? {
        let sar = sarakkeet(c, &taulu).await?;
        let mut tavut = Vec::new();
        {
            let mut virta = c.copy_out_raw(&format!("copy public.{} ({}) to stdout", lainaa(&taulu), sarakelista(&sar))).await?;
            while let Some(pala) = virta.try_next().await? {
                tavut.extend_from_slice(&pala);
            }
        }
        // Tekstimuodossa rivinvaihto datan sisällä on \n-merkintä, joten jokainen 0x0A päättää rivin.
        let rivit = tavut.iter().filter(|b| **b == b'\n').count() as u64;
        kuvaukset.push(Taulu { nimi: taulu.clone(), sarakkeet: sar, rivit });
        sisallot.push((taulu, tavut));
    }
    let sekv = sqlx::query("select sequencename::text, last_value from pg_sequences where schemaname = 'public' and last_value is not null order by 1")
        .fetch_all(&mut *c)
        .await?;
    let sekvenssit = sekv.iter().map(|r| Sekvenssi { nimi: r.get(0), arvo: r.get(1) }).collect();
    let luotu = OffsetDateTime::now_utc().format(&time::format_description::well_known::Rfc3339).unwrap_or_default();
    Ok((Tiedot { muoto: MUOTO, versio: env!("CARGO_PKG_VERSION").to_string(), luotu, migraatiot, taulut: kuvaukset, sekvenssit, tiedostot: Vec::new() }, sisallot))
}

/// Purettu varmuuskopio: tiedot ja osat nimen mukaan.
pub struct Purettu {
    pub tiedot: Tiedot,
    osat: BTreeMap<String, Vec<u8>>,
}

fn data_polku_kelpaa(n: &str) -> bool {
    !n.is_empty() && Path::new(n).components().all(|k| matches!(k, Component::Normal(_)))
}

/// Purkaa ja tarkistaa varmuuskopion koskematta mihinkään.
pub fn pura(tavut: &[u8]) -> anyhow::Result<Purettu> {
    let mut arkisto = tar::Archive::new(flate2::read::GzDecoder::new(tavut));
    let mut osat = BTreeMap::new();
    for osa in arkisto.entries().context("tiedosto ei ole Deplexin varmuuskopio (tar.gz)")? {
        let mut osa = osa.context("varmuuskopio on vioittunut")?;
        if !osa.header().entry_type().is_file() {
            continue;
        }
        let nimi = osa.path().context("varmuuskopion osan nimi")?.to_string_lossy().into_owned();
        let mut sisalto = Vec::new();
        osa.read_to_end(&mut sisalto).context("varmuuskopio on vioittunut")?;
        osat.insert(nimi, sisalto);
    }
    let tiedot: Tiedot = serde_json::from_slice(osat.get(TIEDOT).context("varmuuskopiosta puuttuu tiedot.json")?).context("tiedot.json ei aukea")?;
    if tiedot.muoto != MUOTO {
        bail!("varmuuskopion muoto {} ei ole tämän version tuntema (Deplex {})", tiedot.muoto, tiedot.versio);
    }
    for t in &tiedot.taulut {
        if !nimi_kelpaa(&t.nimi) || t.sarakkeet.is_empty() || !t.sarakkeet.iter().all(|s| nimi_kelpaa(s)) {
            bail!("varmuuskopion taulun nimi tai sarake ei kelpaa: {}", t.nimi);
        }
        let sisalto = osat.get(&format!("kanta/{}.copy", t.nimi)).with_context(|| format!("varmuuskopiosta puuttuu taulu {}", t.nimi))?;
        let rivit = sisalto.iter().filter(|b| **b == b'\n').count() as u64;
        if rivit != t.rivit {
            bail!("taulun {} rivimäärä ei täsmää ({} / {}): varmuuskopio on vioittunut", t.nimi, rivit, t.rivit);
        }
    }
    for s in &tiedot.sekvenssit {
        if !nimi_kelpaa(&s.nimi) {
            bail!("varmuuskopion sekvenssin nimi ei kelpaa: {}", s.nimi);
        }
    }
    for n in &tiedot.tiedostot {
        if !data_polku_kelpaa(n) || !osat.contains_key(&format!("data/{n}")) {
            bail!("varmuuskopion tiedosto ei kelpaa tai puuttuu: {n}");
        }
    }
    Ok(Purettu { tiedot, osat })
}

/// Taulut viiteavainten järjestykseen: viitattu taulu ennen viittaavaa.
fn latausjarjestys(taulut: &[String], viitteet: &[(String, String)]) -> anyhow::Result<Vec<String>> {
    let mut jaljella: BTreeSet<&str> = taulut.iter().map(String::as_str).collect();
    let mut ulos = Vec::with_capacity(taulut.len());
    while !jaljella.is_empty() {
        let valmiit: Vec<&str> = jaljella
            .iter()
            .copied()
            .filter(|t| !viitteet.iter().any(|(lapsi, vanhempi)| lapsi == t && vanhempi != t && jaljella.contains(vanhempi.as_str())))
            .collect();
        if valmiit.is_empty() {
            bail!("taulujen viiteavaimet muodostavat kehän: {:?}", jaljella);
        }
        for t in valmiit {
            jaljella.remove(t);
            ulos.push(t.to_string());
        }
    }
    Ok(ulos)
}

/// Palauttaa varmuuskopion kantaan ja data-kansioon. Tyhjentää kannan. Palauttaa ladatut rivit.
pub async fn palauta(pool: &PgPool, data_dir: &Path, purettu: &Purettu) -> anyhow::Result<u64> {
    let tiedot = &purettu.tiedot;
    let kaikki = sqlx::migrate!("./migrations");
    let tunnetut: BTreeSet<i64> = kaikki.iter().map(|m| m.version).collect();
    let puuttuvat: Vec<i64> = tiedot.migraatiot.iter().copied().filter(|v| !tunnetut.contains(v)).collect();
    if !puuttuvat.is_empty() {
        bail!(
            "varmuuskopio on uudemmasta Deplexistä ({}) kuin tämä ({}). Asenna vähintään sama versio ja palauta sitten.",
            tiedot.versio,
            env!("CARGO_PKG_VERSION")
        );
    }

    // 1. Tyhjä kanta: taulut ja sekvenssit pois (migraatiot eivät luo muuta).
    let mut c = pool.acquire().await.context("tietokantayhteys")?;
    let vanhat = sqlx::query("select c.relname::text, c.relkind::text from pg_class c join pg_namespace n on n.oid = c.relnamespace where n.nspname = 'public' and c.relkind in ('r', 'S') order by c.relkind desc")
        .fetch_all(&mut *c)
        .await?;
    for r in &vanhat {
        let (nimi, laji): (String, String) = (r.get(0), r.get(1));
        let lause = if laji == "r" { format!("drop table if exists public.{} cascade", lainaa(&nimi)) } else { format!("drop sequence if exists public.{} cascade", lainaa(&nimi)) };
        sqlx::query(&lause).execute(&mut *c).await.with_context(|| format!("vanhan kannan tyhjennys ({nimi})"))?;
    }
    drop(c);

    // 2. Kanta siihen tilaan, jossa kopio otettiin.
    let kopion: BTreeSet<i64> = tiedot.migraatiot.iter().copied().collect();
    let osa = sqlx::migrate::Migrator {
        migrations: std::borrow::Cow::Owned(kaikki.iter().filter(|m| kopion.contains(&m.version)).cloned().collect()),
        ignore_missing: kaikki.ignore_missing,
        locking: kaikki.locking,
        no_tx: kaikki.no_tx,
    };
    osa.run(pool).await.context("migraatiot kopion tilaan")?;

    // 3. Taulut yhdessä tapahtumassa viiteavainten järjestyksessä.
    let mut tx = pool.begin().await?;
    let kannan = taulut(&mut tx).await?;
    for t in &tiedot.taulut {
        if !kannan.contains(&t.nimi) {
            bail!("kannassa ei ole varmuuskopion taulua {}", t.nimi);
        }
    }
    let viiterivit = sqlx::query(
        "select c.conrelid::regclass::text, c.confrelid::regclass::text from pg_constraint c join pg_namespace n on n.oid = c.connamespace where c.contype = 'f' and n.nspname = 'public'",
    )
    .fetch_all(&mut *tx)
    .await?;
    let viitteet: Vec<(String, String)> = viiterivit.iter().map(|r| (r.get::<String, _>(0), r.get::<String, _>(1))).collect();
    if !kannan.is_empty() {
        // Migraatioiden lisäämät oletusrivit pois: kopio tuo omansa.
        let lista = kannan.iter().map(|t| format!("public.{}", lainaa(t))).collect::<Vec<_>>().join(", ");
        sqlx::query(&format!("truncate {lista} cascade")).execute(&mut *tx).await.context("taulujen tyhjennys")?;
    }
    let mut yhteensa = 0u64;
    for nimi in latausjarjestys(&kannan, &viitteet)? {
        let Some(t) = tiedot.taulut.iter().find(|t| t.nimi == nimi) else { continue };
        let sisalto = &purettu.osat[&format!("kanta/{}.copy", t.nimi)];
        let mut sisaan = tx.copy_in_raw(&format!("copy public.{} ({}) from stdin", lainaa(&t.nimi), sarakelista(&t.sarakkeet))).await.with_context(|| format!("taulun {} lataus", t.nimi))?;
        // Paloina: yksi viesti ei saa kasvaa rajatta.
        for pala in sisalto.chunks(256 * 1024) {
            sisaan.send(pala).await.with_context(|| format!("taulun {} lataus", t.nimi))?;
        }
        let rivit = sisaan.finish().await.with_context(|| format!("taulun {} lataus", t.nimi))?;
        if rivit != t.rivit {
            bail!("taulun {} riveistä latautui {} / {}", t.nimi, rivit, t.rivit);
        }
        yhteensa += rivit;
    }
    for s in &tiedot.sekvenssit {
        sqlx::query("select setval($1::regclass, $2, true)").bind(format!("public.{}", lainaa(&s.nimi))).bind(s.arvo).execute(&mut *tx).await.with_context(|| format!("sekvenssi {}", s.nimi))?;
    }
    tx.commit().await.context("palautuksen vahvistus")?;

    // 4. Kanta tämän version tilaan.
    kaikki.run(pool).await.context("migraatiot nykyiseen versioon")?;

    // 5. Avaimet data-kansioon.
    for n in &tiedot.tiedostot {
        let kohde = data_dir.join(n);
        if let Some(k) = kohde.parent() {
            luo_kansio(k)?;
        }
        kirjoita_yksityinen(&kohde, &purettu.osat[&format!("data/{n}")])?;
    }
    Ok(yhteensa)
}

fn luo_kansio(k: &Path) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(k).with_context(|| format!("kansio {}", k.display()))
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(k).with_context(|| format!("kansio {}", k.display()))
    }
}

fn kirjoita_yksityinen(polku: &Path, sisalto: &[u8]) -> anyhow::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(polku).with_context(|| format!("tiedosto {}", polku.display()))?;
    f.write_all(sisalto).with_context(|| format!("tiedosto {}", polku.display()))
}

/// `GET /api/admin/backup`: milloin varmuuskopio on viimeksi ladattu ja kuinka suuri kanta on.
pub async fn tila(State(state): State<AppState>, AdminAuth(_auth): AdminAuth) -> AppResult<Response> {
    let viimeisin: Option<OffsetDateTime> = sqlx::query_scalar("select max(at) from audit_log where event = 'backup_download'").fetch_one(&state.db).await?;
    let koko: i64 = sqlx::query_scalar("select pg_database_size(current_database())").fetch_one(&state.db).await?;
    Ok(Json(json!({
        "last": viimeisin.and_then(|t| t.format(&time::format_description::well_known::Rfc3339).ok()),
        "dbBytes": koko,
    }))
    .into_response())
}

/// `POST /api/admin/backup`: lataa varmuuskopion (ylläpitäjä, tuore kirjautuminen: tiedostossa on palvelimen avaimet).
pub async fn lataa(State(state): State<AppState>, AdminAuth(auth): AdminAuth) -> AppResult<Response> {
    if !auth.auth_is_fresh() {
        return Err(AppError::ReauthRequired);
    }
    let (tiedot, tavut) = luo(&state.db, &state.cfg.data_dir).await?;
    let rivit: u64 = tiedot.taulut.iter().map(|t| t.rivit).sum();
    db::audit(&state.db, Some(auth.account.id), None, "backup_download", json!({ "tables": tiedot.taulut.len(), "rows": rivit, "bytes": tavut.len() })).await;
    let paiva = tiedot.luotu.get(..10).unwrap_or("").to_string();
    let nimi = format!("attachment; filename=\"deplex-backup-{paiva}.tar.gz\"");
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_static("application/gzip")),
            (header::CONTENT_DISPOSITION, HeaderValue::from_str(&nimi).unwrap_or(HeaderValue::from_static("attachment"))),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        tavut,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nimet() {
        assert!(nimi_kelpaa("account"));
        assert!(nimi_kelpaa("oma_kanava_tallennus_nro"));
        assert!(!nimi_kelpaa("a\"; drop table account; --"));
        assert!(!nimi_kelpaa("Account"));
        assert!(!nimi_kelpaa("1taulu"));
        assert!(!nimi_kelpaa(""));
        assert!(data_polku_kelpaa("secrets/session_key"));
        assert!(!data_polku_kelpaa("../etc/passwd"));
        assert!(!data_polku_kelpaa("/etc/passwd"));
        assert!(!data_polku_kelpaa("secrets/../../x"));
    }

    #[test]
    fn jarjestys_viitteiden_mukaan() {
        let t: Vec<String> = ["session", "profile", "account", "audit_log"].iter().map(|s| s.to_string()).collect();
        let v = vec![
            ("profile".to_string(), "account".to_string()),
            ("session".to_string(), "account".to_string()),
            ("session".to_string(), "profile".to_string()),
            ("account".to_string(), "account".to_string()),
        ];
        let j = latausjarjestys(&t, &v).unwrap();
        let p = |n: &str| j.iter().position(|x| x == n).unwrap();
        assert!(p("account") < p("profile") && p("profile") < p("session"));
        assert_eq!(j.len(), 4);
        let keha = vec![("a".to_string(), "b".to_string()), ("b".to_string(), "a".to_string())];
        assert!(latausjarjestys(&["a".to_string(), "b".to_string()], &keha).is_err());
    }

    #[test]
    fn purku_hylkaa_vieraan_tiedoston() {
        assert!(pura(b"ei ole tar.gz").is_err());
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default()));
        let tiedot = Tiedot {
            muoto: MUOTO,
            versio: "0.33.0".into(),
            luotu: "2026-12-13T00:00:00Z".into(),
            migraatiot: vec![1],
            taulut: vec![Taulu { nimi: "account".into(), sarakkeet: vec!["id".into()], rivit: 2 }],
            sekvenssit: vec![],
            tiedostot: vec![],
        };
        let mut lisaa = |nimi: &str, s: &[u8]| {
            let mut h = tar::Header::new_gnu();
            h.set_size(s.len() as u64);
            h.set_mode(0o600);
            h.set_cksum();
            tar.append_data(&mut h, nimi, s).unwrap();
        };
        lisaa(TIEDOT, &serde_json::to_vec(&tiedot).unwrap());
        lisaa("kanta/account.copy", b"a\n");
        let tavut = tar.into_inner().unwrap().finish().unwrap();
        // Rivimäärä ei täsmää (1 / 2): vioittunut kopio ei kelpaa.
        assert!(pura(&tavut).is_err());
    }
}
