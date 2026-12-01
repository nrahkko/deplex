//! PIN-koodit: Argon2id palvelimen pippurilla ja arvailusuoja.
//!
//! Pelkkä tiiviste ei riitä 4–6 numeron PIN-koodille, koska koko avaruus on
//! korkeintaan miljoona vaihtoehtoa: vuotanut tietokanta murtuisi minuuteissa.
//! Pippuri (Argon2:n `secret`) on Docker secret, joka ei ole tietokannassa.

use argon2::{
    Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version,
    password_hash::{SaltString, rand_core::OsRng},
};
use time::{Duration, OffsetDateTime};

pub const MAX_ATTEMPTS: i32 = 5;
const BASE_LOCK_MINUTES: i64 = 15;
const MAX_LOCK_MINUTES: i64 = 24 * 60;

pub fn is_valid_pin(pin: &str) -> bool {
    (4..=6).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
}

fn hasher(pepper: &[u8]) -> anyhow::Result<Argon2<'_>> {
    // OWASP:n suositus Argon2id:lle: 19 MiB, 2 kierrosta, 1 säie.
    let params = Params::new(19 * 1024, 2, 1, None).map_err(|e| anyhow::anyhow!("argon2-parametrit: {e}"))?;
    Argon2::new_with_secret(pepper, Algorithm::Argon2id, Version::V0x13, params)
        .map_err(|e| anyhow::anyhow!("argon2: {e}"))
}

pub fn hash_pin(pepper: &[u8], pin: &str) -> anyhow::Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    let hash = hasher(pepper)?
        .hash_password(pin.as_bytes(), &salt)
        .map_err(|e| anyhow::anyhow!("PIN-tiiviste: {e}"))?;
    Ok(hash.to_string())
}

pub fn verify_pin(pepper: &[u8], pin: &str, stored: &str) -> anyhow::Result<bool> {
    let parsed = PasswordHash::new(stored).map_err(|e| anyhow::anyhow!("tallennettu PIN-tiiviste: {e}"))?;
    Ok(hasher(pepper)?.verify_password(pin.as_bytes(), &parsed).is_ok())
}

/// Lukituksen kesto: 15 min, 30 min, 1 h, … enintään vuorokausi.
pub fn lock_duration(previous_lockouts: i32) -> Duration {
    let factor = 1i64 << previous_lockouts.clamp(0, 10);
    Duration::minutes((BASE_LOCK_MINUTES * factor).min(MAX_LOCK_MINUTES))
}

pub fn is_locked(locked_until: Option<OffsetDateTime>, now: OffsetDateTime) -> bool {
    locked_until.is_some_and(|t| t > now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_muoto() {
        assert!(is_valid_pin("1234"));
        assert!(is_valid_pin("123456"));
        assert!(!is_valid_pin("123"));
        assert!(!is_valid_pin("1234567"));
        assert!(!is_valid_pin("12a4"));
        assert!(!is_valid_pin("١٢٣٤")); // muut numeromerkit eivät kelpaa
    }

    #[test]
    fn pippuri_vaikuttaa() {
        let h = hash_pin(b"pippuri-a-32-tavua-xxxxxxxxxxxxx", "2468").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify_pin(b"pippuri-a-32-tavua-xxxxxxxxxxxxx", "2468", &h).unwrap());
        assert!(!verify_pin(b"pippuri-a-32-tavua-xxxxxxxxxxxxx", "2469", &h).unwrap());
        // Sama PIN ja tiiviste, mutta eri pippuri: ei saa kelvata.
        assert!(!verify_pin(b"pippuri-b-32-tavua-xxxxxxxxxxxxx", "2468", &h).unwrap());
    }

    #[test]
    fn lukitus_pitenee() {
        assert_eq!(lock_duration(0), Duration::minutes(15));
        assert_eq!(lock_duration(1), Duration::minutes(30));
        assert_eq!(lock_duration(2), Duration::minutes(60));
        assert_eq!(lock_duration(20), Duration::minutes(24 * 60));
    }
}
