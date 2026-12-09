//! beta.58 (päätös 10.11.2026, valinta B): profiilin avaus pääsyavaimella (WebAuthn) — Face ID, Touch ID,
//! Androidin sormenjälki tai muu laitteen biometria. PIN-koodi jää varalle.
//!
//! Rajaus:
//! - Vain selaimen istunnot (ei televisio eikä puhelinsovellus; puhelinsovellus avaa PIN-koodin omalla biometriallaan).
//! - Avaimen voi lisätä vain omalle, auki olevalle profiilille, kun PIN on syötetty äskettäin (`pin_is_fresh`).
//! - Avain on sidottu osoitteeseen (`rp_id` = `DEPLEX_PUBLIC_URL`:n nimi) ja profiiliin.
//! - Käyttäjän vahvistus (UV = biometria tai laitteen koodi) vaaditaan aina.
//!
//! Tarkistus tehdään `ring`-kirjastolla (ei OpenSSL:ää kuvaan): ES256 (P-256), EdDSA (Ed25519) ja RS256.
//! Rekisteröinnissä selain antaa julkisen avaimen SubjectPublicKeyInfo-muodossa (`getPublicKey()`), joten
//! CBOR-jäsennystä ei tarvita. Rekisteröinti tehdään tuoreella PIN-vahvistuksella suojatussa istunnossa, ja
//! `clientDataJSON` (tyyppi, haaste, alkuperä) sekä `authenticatorData` (rp_id-tiiviste, UP ja UV) tarkistetaan.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{Path, State},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    auth::session::Auth,
    crypto, db,
    error::{AppError, AppResult},
    state::AppState,
};

pub const ES256: i64 = -7;
pub const EDDSA: i64 = -8;
pub const RS256: i64 = -257;

const HAASTE_IKA: Duration = Duration::from_secs(120);
const HAASTEITA_ISTUNNOLLA: usize = 8;
const AVAIMIA_PROFIILILLA: i64 = 10;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Laji {
    Lisays,
    Avaus,
}

struct Haaste {
    istunto: Uuid,
    profiili: Uuid,
    laji: Laji,
    arvo: Vec<u8>,
    luotu: Instant,
}

static HAASTEET: LazyLock<Mutex<HashMap<String, Haaste>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn uusi_haaste(istunto: Uuid, profiili: Uuid, laji: Laji) -> AppResult<(String, Vec<u8>)> {
    let mut m = HAASTEET.lock().unwrap_or_else(|e| e.into_inner());
    // Uusi haaste korvaa saman istunnon, profiilin ja lajin aiemman: asetussivu ja profiilivalinta hakevat haasteen
    // valmiiksi joka kerta, kun ne avataan (Safari), joten raja ei saa täyttyä pelkästä sivujen selaamisesta.
    m.retain(|_, h| h.luotu.elapsed() < HAASTE_IKA && !(h.istunto == istunto && h.profiili == profiili && h.laji == laji));
    if m.values().filter(|h| h.istunto == istunto).count() >= HAASTEITA_ISTUNNOLLA {
        return Err(AppError::TooMany("liian monta avainpyyntöä, odota hetki"));
    }
    let id = crypto::random_token(18);
    let mut arvo = vec![0u8; 32];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut arvo);
    m.insert(id.clone(), Haaste { istunto, profiili, laji, arvo: arvo.clone(), luotu: Instant::now() });
    Ok((id, arvo))
}

/// Haaste käytetään kerran: se poistetaan heti, onnistui tarkistus tai ei.
fn ota_haaste(id: &str, istunto: Uuid, profiili: Uuid, laji: Laji) -> AppResult<Vec<u8>> {
    let mut m = HAASTEET.lock().unwrap_or_else(|e| e.into_inner());
    let h = m.remove(id).ok_or(AppError::Forbidden("avainpyyntö vanheni, yritä uudelleen"))?;
    if h.istunto != istunto || h.profiili != profiili || h.laji != laji || h.luotu.elapsed() >= HAASTE_IKA {
        return Err(AppError::Forbidden("avainpyyntö vanheni, yritä uudelleen"));
    }
    Ok(h.arvo)
}

/// Deplex: tehollinen osoite (ympäristö tai selaimessa asetettu; ilman niitä ympäristön oletus).
fn osoite(state: &AppState) -> url::Url {
    state.public_url().unwrap_or_else(|| state.cfg.public_url.clone())
}

fn rp_id(state: &AppState) -> String {
    osoite(state).host_str().unwrap_or("localhost").to_string()
}

fn alkupera(state: &AppState) -> String {
    osoite(state).origin().ascii_serialization()
}

fn b64(d: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(d)
}

fn pura(s: &str, mika: &str) -> AppResult<Vec<u8>> {
    // Selaimet antavat base64url-muodon; hyväksytään myös täyte (=).
    URL_SAFE_NO_PAD
        .decode(s.trim().trim_end_matches('='))
        .map_err(|_| AppError::BadRequest(format!("{mika}: virheellinen base64url")))
}

fn vain_selain(auth: &Auth) -> AppResult<()> {
    if auth.is_device() {
        return Err(AppError::Forbidden("pääsyavaimet ovat vain selaimessa"));
    }
    Ok(())
}

// ------------------------------------------------------------------ tarkistukset (puhtaat funktiot)

/// `clientDataJSON`: tyyppi, haaste ja alkuperä. Ristikkäistä alkuperää ei hyväksytä.
pub fn tarkista_client_data(raaka: &[u8], tyyppi: &str, haaste: &[u8], origin: &str) -> Result<(), &'static str> {
    let v: Value = serde_json::from_slice(raaka).map_err(|_| "clientDataJSON ei ole JSONia")?;
    if v.get("type").and_then(Value::as_str) != Some(tyyppi) {
        return Err("väärä tyyppi");
    }
    let c = v.get("challenge").and_then(Value::as_str).ok_or("haaste puuttuu")?;
    let c = URL_SAFE_NO_PAD.decode(c.trim_end_matches('=')).map_err(|_| "haaste ei ole base64url")?;
    if !crypto::ct_eq(&c, haaste) {
        return Err("väärä haaste");
    }
    if v.get("origin").and_then(Value::as_str) != Some(origin) {
        return Err("väärä alkuperä");
    }
    if v.get("crossOrigin").and_then(Value::as_bool) == Some(true) {
        return Err("ristikkäinen alkuperä");
    }
    Ok(())
}

/// `authenticatorData`: rp_id-tiiviste, käyttäjä paikalla (UP) ja vahvistettu (UV). Palauttaa laskurin.
pub fn tarkista_auth_data(ad: &[u8], rp_id: &str) -> Result<u32, &'static str> {
    if ad.len() < 37 {
        return Err("authenticatorData liian lyhyt");
    }
    if !crypto::ct_eq(&ad[..32], &crypto::sha256(rp_id.as_bytes())) {
        return Err("väärä rp_id");
    }
    let liput = ad[32];
    if liput & 0x01 == 0 {
        return Err("käyttäjä ei ollut paikalla");
    }
    if liput & 0x04 == 0 {
        return Err("käyttäjää ei vahvistettu (biometria tai laitteen koodi)");
    }
    Ok(u32::from_be_bytes([ad[33], ad[34], ad[35], ad[36]]))
}

/// DER: (tunniste, sisältö, loput). Vain määrämittaiset pituudet (≤ 4 tavua).
fn der(buf: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = buf.split_first()?;
    let (&l0, rest) = rest.split_first()?;
    let (len, rest) = if l0 < 0x80 {
        (l0 as usize, rest)
    } else {
        let n = (l0 & 0x7f) as usize;
        if n == 0 || n > 4 || rest.len() < n {
            return None;
        }
        let len = rest[..n].iter().fold(0usize, |a, b| (a << 8) | *b as usize);
        (len, &rest[n..])
    };
    if rest.len() < len {
        return None;
    }
    Some((tag, &rest[..len], &rest[len..]))
}

const OID_EC: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];
const OID_P256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];
const OID_ED25519: &[u8] = &[0x2b, 0x65, 0x70];
const OID_RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];

/// SubjectPublicKeyInfo → (algoritmin OID-tiedot, avaimen bitit). Tarkistaa, että avain vastaa algoritmia.
pub fn avain_spki(spki: &[u8], alg: i64) -> Result<Vec<u8>, &'static str> {
    let (t, seq, loput) = der(spki).ok_or("julkinen avain ei ole DER")?;
    if t != 0x30 || !loput.is_empty() {
        return Err("julkinen avain ei ole SubjectPublicKeyInfo");
    }
    let (t, algid, rest) = der(seq).ok_or("algoritmi puuttuu")?;
    if t != 0x30 {
        return Err("algoritmi puuttuu");
    }
    let (t, bits, rest) = der(rest).ok_or("avain puuttuu")?;
    if t != 0x03 || !rest.is_empty() || bits.first() != Some(&0) {
        return Err("avain puuttuu");
    }
    let bits = &bits[1..];
    let (t, oid, params) = der(algid).ok_or("algoritmi puuttuu")?;
    if t != 0x06 {
        return Err("algoritmi puuttuu");
    }
    match alg {
        ES256 => {
            let (t, curve, _) = der(params).ok_or("käyrä puuttuu")?;
            if oid != OID_EC || t != 0x06 || curve != OID_P256 || bits.len() != 65 || bits[0] != 0x04 {
                return Err("avain ei ole P-256");
            }
        }
        EDDSA => {
            if oid != OID_ED25519 || bits.len() != 32 {
                return Err("avain ei ole Ed25519");
            }
        }
        RS256 => {
            if oid != OID_RSA || bits.len() < 200 {
                return Err("avain ei ole RSA");
            }
        }
        _ => return Err("algoritmia ei tueta"),
    }
    Ok(bits.to_vec())
}

/// Allekirjoitus `authenticatorData || sha256(clientDataJSON)`.
pub fn tarkista_allekirjoitus(alg: i64, spki: &[u8], viesti: &[u8], allekirjoitus: &[u8]) -> bool {
    use ring::signature;
    let Ok(avain) = avain_spki(spki, alg) else { return false };
    let algo: &dyn signature::VerificationAlgorithm = match alg {
        ES256 => &signature::ECDSA_P256_SHA256_ASN1,
        EDDSA => &signature::ED25519,
        RS256 => &signature::RSA_PKCS1_2048_8192_SHA256,
        _ => return false,
    };
    signature::UnparsedPublicKey::new(algo, &avain).verify(viesti, allekirjoitus).is_ok()
}

// ------------------------------------------------------------------ rajapinta: avaimen lisäys ja hallinta

/// Avaimen lisäys ja poisto: oma auki oleva profiili, jolla on PIN ja PIN syötetty äskettäin.
fn oma_tuore(auth: &Auth, profiili: Uuid) -> AppResult<()> {
    vain_selain(auth)?;
    let p = auth.profile.as_ref().ok_or(AppError::ProfileRequired)?;
    if p.id != profiili {
        return Err(AppError::Forbidden("pääsyavaimen voi lisätä vain omalle, auki olevalle profiilille"));
    }
    if !p.has_pin() {
        return Err(AppError::BadRequest("aseta profiilille ensin PIN-koodi".into()));
    }
    if !auth.pin_is_fresh() {
        return Err(AppError::PinRequired);
    }
    Ok(())
}

/// `POST /api/profiles/{id}/avaimet/alku`: luontiasetukset selaimen `navigator.credentials.create`:lle.
pub async fn lisays_alku(State(state): State<AppState>, auth: Auth, Path(profiili): Path<Uuid>) -> AppResult<Json<Value>> {
    oma_tuore(&auth, profiili)?;
    let p = auth.profile.as_ref().ok_or(AppError::ProfileRequired)?;
    let olemassa = sqlx::query("select credential_id from profile_passkey where profile_id = $1")
        .bind(profiili)
        .fetch_all(&state.db)
        .await?;
    if olemassa.len() as i64 >= AVAIMIA_PROFIILILLA {
        return Err(AppError::Conflict("profiililla on jo enimmäismäärä pääsyavaimia"));
    }
    let (id, haaste) = uusi_haaste(auth.session.id, profiili, Laji::Lisays)?;
    let poissulje: Vec<Value> = olemassa
        .iter()
        .filter_map(|r| r.try_get::<Vec<u8>, _>("credential_id").ok())
        .map(|c| json!({ "type": "public-key", "id": b64(&c) }))
        .collect();
    Ok(Json(json!({
        "haaste": id,
        "publicKey": {
            "rp": { "id": rp_id(&state), "name": state.cfg.app_name },
            "user": {
                "id": b64(profiili.as_bytes()),
                "name": format!("{} · {}", state.cfg.app_name, p.name),
                "displayName": p.name,
            },
            "challenge": b64(&haaste),
            "pubKeyCredParams": [
                { "type": "public-key", "alg": ES256 },
                { "type": "public-key", "alg": EDDSA },
                { "type": "public-key", "alg": RS256 },
            ],
            "timeout": 60000,
            "attestation": "none",
            "authenticatorSelection": { "userVerification": "required", "residentKey": "preferred" },
            "excludeCredentials": poissulje,
        }
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct LisaysBody {
    haaste: String,
    credential_id: String,
    client_data_json: String,
    authenticator_data: String,
    public_key: String,
    alg: i64,
    nimi: Option<String>,
}

/// `POST /api/profiles/{id}/avaimet`: tallentaa selaimen luoman avaimen.
pub async fn lisaa(
    State(state): State<AppState>,
    auth: Auth,
    Path(profiili): Path<Uuid>,
    Json(b): Json<LisaysBody>,
) -> AppResult<Json<Value>> {
    oma_tuore(&auth, profiili)?;
    let haaste = ota_haaste(&b.haaste, auth.session.id, profiili, Laji::Lisays)?;
    let cd = pura(&b.client_data_json, "clientDataJSON")?;
    let ad = pura(&b.authenticator_data, "authenticatorData")?;
    let spki = pura(&b.public_key, "publicKey")?;
    let cred = pura(&b.credential_id, "credentialId")?;
    if cred.is_empty() || cred.len() > 1023 {
        return Err(AppError::BadRequest("credentialId: virheellinen pituus".into()));
    }
    let virhe = |m: &'static str| AppError::BadRequest(format!("pääsyavain: {m}"));
    tarkista_client_data(&cd, "webauthn.create", &haaste, &alkupera(&state)).map_err(virhe)?;
    let laskuri = tarkista_auth_data(&ad, &rp_id(&state)).map_err(virhe)?;
    avain_spki(&spki, b.alg).map_err(virhe)?;
    let nimi: String = b.nimi.unwrap_or_default().trim().chars().take(60).collect();
    let nimi = if nimi.is_empty() { "Pääsyavain".to_string() } else { nimi };
    let id = Uuid::new_v4();
    let r = sqlx::query(
        "insert into profile_passkey (id, account_id, profile_id, credential_id, public_key, alg, sign_count, name)
         values ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(id)
    .bind(auth.account.id)
    .bind(profiili)
    .bind(&cred)
    .bind(&spki)
    .bind(b.alg as i32)
    .bind(laskuri as i64)
    .bind(&nimi)
    .execute(&state.db)
    .await;
    if let Err(sqlx::Error::Database(e)) = &r {
        if e.is_unique_violation() {
            return Err(AppError::Conflict("tämä pääsyavain on jo lisätty"));
        }
    }
    r?;
    db::audit(&state.db, Some(auth.account.id), Some(profiili), "passkey_add", json!({ "alg": b.alg, "nimi": nimi })).await;
    Ok(Json(json!({ "id": id, "nimi": nimi })))
}

/// `GET /api/profiles/{id}/avaimet`: oman auki olevan profiilin avaimet (ei vaadi tuoretta PIN-koodia).
pub async fn lista(State(state): State<AppState>, auth: Auth, Path(profiili): Path<Uuid>) -> AppResult<Json<Value>> {
    vain_selain(&auth)?;
    if auth.profile.as_ref().map(|p| p.id) != Some(profiili) {
        return Err(AppError::Forbidden("vain oman profiilin pääsyavaimet"));
    }
    let rivit = sqlx::query(
        "select id, name, created_at, last_used_at from profile_passkey where profile_id = $1 order by created_at",
    )
    .bind(profiili)
    .fetch_all(&state.db)
    .await?;
    let avaimet: Vec<Value> = rivit
        .iter()
        .map(|r| {
            let aika = |k: &str| {
                r.try_get::<Option<OffsetDateTime>, _>(k)
                    .ok()
                    .flatten()
                    .and_then(|t| t.format(&time::format_description::well_known::Rfc3339).ok())
            };
            json!({
                "id": r.try_get::<Uuid, _>("id").ok(),
                "nimi": r.try_get::<String, _>("name").unwrap_or_default(),
                "luotu": aika("created_at"),
                "kaytetty": aika("last_used_at"),
            })
        })
        .collect();
    Ok(Json(json!({ "avaimet": avaimet })))
}

/// `DELETE /api/profiles/{id}/avaimet/{avain}`: oma profiili tuoreella PIN-koodilla, tai pääprofiili tuoreella
/// PIN-koodilla minkä tahansa saman tilin profiilin avaimelle (esim. kadonnut puhelin).
pub async fn poista(
    State(state): State<AppState>,
    auth: Auth,
    Path((profiili, avain)): Path<(Uuid, Uuid)>,
) -> AppResult<Json<Value>> {
    vain_selain(&auth)?;
    let oma = auth.profile.as_ref().map(|p| p.id) == Some(profiili) && auth.pin_is_fresh();
    let paa = auth.profile.as_ref().is_some_and(|p| p.is_owner()) && auth.pin_is_fresh();
    if !oma && !paa {
        return Err(AppError::PinRequired);
    }
    let n = sqlx::query("delete from profile_passkey where id = $1 and profile_id = $2 and account_id = $3")
        .bind(avain)
        .bind(profiili)
        .bind(auth.account.id)
        .execute(&state.db)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(AppError::NotFound);
    }
    db::audit(&state.db, Some(auth.account.id), Some(profiili), "passkey_remove", json!({ "avain": avain })).await;
    Ok(Json(json!({ "ok": true })))
}

/// Profiilit, joilla on vähintään yksi avain (profiilivalinnan "Avaa Face ID:llä" -painike).
pub async fn profiilit_joilla_avain(state: &AppState, tili: Uuid) -> Vec<Uuid> {
    sqlx::query("select distinct profile_id from profile_passkey where account_id = $1")
        .bind(tili)
        .fetch_all(&state.db)
        .await
        .map(|v| v.iter().filter_map(|r| r.try_get::<Uuid, _>("profile_id").ok()).collect())
        .unwrap_or_default()
}

// ------------------------------------------------------------------ rajapinta: avaus

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct AvausAlku {
    profile_id: Uuid,
}

/// `POST /api/session/profile/avain`: haaste profiilin avaukseen pääsyavaimella.
pub async fn avaus_alku(State(state): State<AppState>, auth: Auth, Json(b): Json<AvausAlku>) -> AppResult<Json<Value>> {
    vain_selain(&auth)?;
    // Profiilin pitää kuulua tälle tilille; muuten sama vastaus kuin olemattomalle.
    db::get_profile(&state.db, auth.account.id, b.profile_id).await?.ok_or(AppError::NotFound)?;
    let rivit = sqlx::query("select credential_id from profile_passkey where profile_id = $1 and account_id = $2")
        .bind(b.profile_id)
        .bind(auth.account.id)
        .fetch_all(&state.db)
        .await?;
    if rivit.is_empty() {
        return Err(AppError::NotFound);
    }
    let (id, haaste) = uusi_haaste(auth.session.id, b.profile_id, Laji::Avaus)?;
    let sallitut: Vec<Value> = rivit
        .iter()
        .filter_map(|r| r.try_get::<Vec<u8>, _>("credential_id").ok())
        .map(|c| json!({ "type": "public-key", "id": b64(&c) }))
        .collect();
    Ok(Json(json!({
        "haaste": id,
        "publicKey": {
            "challenge": b64(&haaste),
            "rpId": rp_id(&state),
            "allowCredentials": sallitut,
            "userVerification": "required",
            "timeout": 60000,
        }
    })))
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct Vahvistus {
    haaste: String,
    credential_id: String,
    client_data_json: String,
    authenticator_data: String,
    signature: String,
}

/// Tarkistaa avauksen (profiilin valinta tai PIN-vahvistuksen korvaaja). Onnistunut avaus nollaa väärät
/// PIN-yritykset ja ohittaa PIN-lukituksen (lukitus suojaa arvailulta; avain ei ole arvattavissa).
pub async fn tarkista_avaus(state: &AppState, auth: &Auth, profiili: Uuid, v: &Vahvistus) -> AppResult<()> {
    vain_selain(auth)?;
    let haaste = ota_haaste(&v.haaste, auth.session.id, profiili, Laji::Avaus)?;
    let cred = pura(&v.credential_id, "credentialId")?;
    let cd = pura(&v.client_data_json, "clientDataJSON")?;
    let ad = pura(&v.authenticator_data, "authenticatorData")?;
    let sig = pura(&v.signature, "signature")?;
    let kielto = || AppError::Forbidden("pääsyavain ei kelpaa tälle profiilille");
    let r = sqlx::query(
        "select id, public_key, alg, sign_count from profile_passkey where credential_id = $1 and profile_id = $2 and account_id = $3",
    )
    .bind(&cred)
    .bind(profiili)
    .bind(auth.account.id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(kielto)?;
    let avain_id: Uuid = r.try_get("id")?;
    let spki: Vec<u8> = r.try_get("public_key")?;
    let alg: i32 = r.try_get("alg")?;
    let vanha: i64 = r.try_get("sign_count")?;

    let syy = |m: &'static str| {
        tracing::warn!(profiili = %profiili, syy = m, "pääsyavaimen tarkistus epäonnistui");
        kielto()
    };
    tarkista_client_data(&cd, "webauthn.get", &haaste, &alkupera(state)).map_err(syy)?;
    let laskuri = tarkista_auth_data(&ad, &rp_id(state)).map_err(syy)? as i64;
    let mut viesti = ad.clone();
    viesti.extend_from_slice(&crypto::sha256(&cd));
    if !tarkista_allekirjoitus(alg as i64, &spki, &viesti, &sig) {
        return Err(syy("allekirjoitus ei täsmää"));
    }
    // Laskuri: synkronoituvat avaimet (Apple, Google) antavat aina 0. Muuten pitää kasvaa (kloonatun avaimen tunnistus).
    if (laskuri != 0 || vanha != 0) && laskuri <= vanha {
        return Err(syy("laskuri ei kasvanut"));
    }
    sqlx::query("update profile_passkey set sign_count = $2, last_used_at = now() where id = $1")
        .bind(avain_id)
        .bind(laskuri)
        .execute(&state.db)
        .await?;
    let mut tx = state.db.begin().await?;
    db::reset_pin_failures(&mut tx, profiili).await?;
    tx.commit().await?;
    db::audit(&state.db, Some(auth.account.id), Some(profiili), "passkey_unlock", json!({ "avain": avain_id })).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::{
        rand::SystemRandom,
        signature::{ECDSA_P256_SHA256_ASN1_SIGNING, Ed25519KeyPair, EcdsaKeyPair, KeyPair},
    };

    fn p256_spki(piste: &[u8]) -> Vec<u8> {
        let mut v = hex::decode("3059301306072a8648ce3d020106082a8648ce3d030107034200").unwrap();
        v.extend_from_slice(piste);
        v
    }

    fn ed_spki(piste: &[u8]) -> Vec<u8> {
        let mut v = hex::decode("302a300506032b6570032100").unwrap();
        v.extend_from_slice(piste);
        v
    }

    fn auth_data(rp: &str, liput: u8, laskuri: u32) -> Vec<u8> {
        let mut v = crypto::sha256(rp.as_bytes());
        v.push(liput);
        v.extend_from_slice(&laskuri.to_be_bytes());
        v
    }

    #[test]
    fn es256_allekirjoitus() {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
        let kp = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng).unwrap();
        let spki = p256_spki(kp.public_key().as_ref());
        let viesti = b"authdata||hash";
        let sig = kp.sign(&rng, viesti).unwrap();
        assert!(tarkista_allekirjoitus(ES256, &spki, viesti, sig.as_ref()));
        assert!(!tarkista_allekirjoitus(ES256, &spki, b"muu viesti", sig.as_ref()));
        // Väärä algoritmi samalle avaimelle ei kelpaa.
        assert!(!tarkista_allekirjoitus(EDDSA, &spki, viesti, sig.as_ref()));
        assert!(!tarkista_allekirjoitus(RS256, &spki, viesti, sig.as_ref()));
    }

    #[test]
    fn eddsa_allekirjoitus() {
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let spki = ed_spki(kp.public_key().as_ref());
        let sig = kp.sign(b"x");
        assert!(tarkista_allekirjoitus(EDDSA, &spki, b"x", sig.as_ref()));
        assert!(!tarkista_allekirjoitus(EDDSA, &spki, b"y", sig.as_ref()));
        assert!(!tarkista_allekirjoitus(ES256, &spki, b"x", sig.as_ref()));
    }

    #[test]
    fn spki_tarkistus() {
        assert!(avain_spki(&p256_spki(&[4u8; 65]), ES256).is_ok());
        assert!(avain_spki(&p256_spki(&[2u8; 65]), ES256).is_err()); // pakattu piste ei kelpaa
        assert!(avain_spki(&p256_spki(&[4u8; 64]), ES256).is_err());
        assert!(avain_spki(&ed_spki(&[1u8; 32]), EDDSA).is_ok());
        assert!(avain_spki(&ed_spki(&[1u8; 32]), ES256).is_err());
        assert!(avain_spki(b"\x30\x00", ES256).is_err());
        assert!(avain_spki(&[], ES256).is_err());
        let mut pitka = p256_spki(&[4u8; 65]);
        pitka.push(0);
        assert!(avain_spki(&pitka, ES256).is_err()); // ylimääräistä perässä
        assert!(avain_spki(&p256_spki(&[4u8; 65]), -35).is_err());
    }

    #[test]
    fn client_data() {
        let h = [7u8; 32];
        let ok = format!(r#"{{"type":"webauthn.get","challenge":"{}","origin":"https://media.example.org"}}"#, b64(&h));
        assert!(tarkista_client_data(ok.as_bytes(), "webauthn.get", &h, "https://media.example.org").is_ok());
        assert_eq!(tarkista_client_data(ok.as_bytes(), "webauthn.create", &h, "https://media.example.org"), Err("väärä tyyppi"));
        assert_eq!(tarkista_client_data(ok.as_bytes(), "webauthn.get", &[8u8; 32], "https://media.example.org"), Err("väärä haaste"));
        assert_eq!(tarkista_client_data(ok.as_bytes(), "webauthn.get", &h, "https://evil.example"), Err("väärä alkuperä"));
        let risti = format!(
            r#"{{"type":"webauthn.get","challenge":"{}","origin":"https://media.example.org","crossOrigin":true}}"#,
            b64(&h)
        );
        assert_eq!(tarkista_client_data(risti.as_bytes(), "webauthn.get", &h, "https://media.example.org"), Err("ristikkäinen alkuperä"));
        assert!(tarkista_client_data(b"ei json", "webauthn.get", &h, "x").is_err());
    }

    #[test]
    fn auth_data_liput() {
        assert_eq!(tarkista_auth_data(&auth_data("media.example.org", 0x05, 3), "media.example.org"), Ok(3));
        assert_eq!(tarkista_auth_data(&auth_data("media.example.org", 0x01, 0), "media.example.org"), Err("käyttäjää ei vahvistettu (biometria tai laitteen koodi)"));
        assert_eq!(tarkista_auth_data(&auth_data("media.example.org", 0x04, 0), "media.example.org"), Err("käyttäjä ei ollut paikalla"));
        assert_eq!(tarkista_auth_data(&auth_data("kirjaudu.example.org", 0x05, 0), "media.example.org"), Err("väärä rp_id"));
        assert!(tarkista_auth_data(&[0u8; 36], "media.example.org").is_err());
    }

    #[test]
    fn haaste_kerran() {
        let s = Uuid::new_v4();
        let p = Uuid::new_v4();
        let (id, arvo) = uusi_haaste(s, p, Laji::Avaus).unwrap();
        // Väärä laji, istunto tai profiili kuluttaa haasteen silti.
        assert!(ota_haaste(&id, s, p, Laji::Lisays).is_err());
        assert!(ota_haaste(&id, s, p, Laji::Avaus).is_err());
        let (id, arvo2) = uusi_haaste(s, p, Laji::Avaus).unwrap();
        assert_ne!(arvo, arvo2);
        assert!(ota_haaste(&id, Uuid::new_v4(), p, Laji::Avaus).is_err());
        let (id, arvo3) = uusi_haaste(s, p, Laji::Avaus).unwrap();
        assert_eq!(ota_haaste(&id, s, p, Laji::Avaus).unwrap(), arvo3);
        assert!(ota_haaste(&id, s, p, Laji::Avaus).is_err());
    }

    #[test]
    fn uusi_haaste_korvaa_edellisen() {
        let s = Uuid::new_v4();
        let p = Uuid::new_v4();
        let (vanha, _) = uusi_haaste(s, p, Laji::Lisays).unwrap();
        // Sivun avaaminen uudelleen monta kertaa ei täytä rajaa.
        for _ in 0..(HAASTEITA_ISTUNNOLLA * 3) {
            uusi_haaste(s, p, Laji::Lisays).unwrap();
        }
        let (uusin, arvo) = uusi_haaste(s, p, Laji::Lisays).unwrap();
        assert!(ota_haaste(&vanha, s, p, Laji::Lisays).is_err());
        // Eri laji samalle profiilille säilyy rinnalla.
        let (avaus, _) = uusi_haaste(s, p, Laji::Avaus).unwrap();
        assert_eq!(ota_haaste(&uusin, s, p, Laji::Lisays).unwrap(), arvo);
        assert!(ota_haaste(&avaus, s, p, Laji::Avaus).is_ok());
    }

    #[test]
    fn haasteiden_raja() {
        let s = Uuid::new_v4();
        for _ in 0..HAASTEITA_ISTUNNOLLA {
            uusi_haaste(s, Uuid::new_v4(), Laji::Avaus).unwrap();
        }
        assert!(uusi_haaste(s, Uuid::new_v4(), Laji::Avaus).is_err());
        assert!(uusi_haaste(Uuid::new_v4(), Uuid::new_v4(), Laji::Avaus).is_ok());
    }
}
