//! Avaimet ja salausapuvälineet.
//!
//! Yhdestä istuntoavaimesta johdetaan HKDF:llä erilliset avaimet eri
//! käyttötarkoituksiin, jotta esimerkiksi striimin allekirjoitusavain ei koskaan
//! ole sama kuin evästeen salausavain.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, KeyInit, Payload},
};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use rand::RngCore;
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone)]
pub struct Keys {
    cookie: [u8; 32],
    at_rest: [u8; 32],
    stream: [u8; 32],
}

impl Keys {
    pub fn derive(master: &[u8]) -> Self {
        // HKDF-suola on osa avainjohtoa: "media-ydin/v1" säilyy tahallaan (muuten istunnot ja PIN-tarkistukset
        // vanhoissa asennuksissa lakkaisivat toimimasta). Nimi ei näy ulos.
        let hk = Hkdf::<Sha256>::new(Some(b"media-ydin/v1"), master);
        let mut cookie = [0u8; 32];
        let mut at_rest = [0u8; 32];
        let mut stream = [0u8; 32];
        hk.expand(b"evaste", &mut cookie).expect("32 tavua mahtuu HKDF:ään");
        hk.expand(b"tallennus", &mut at_rest).expect("32 tavua mahtuu HKDF:ään");
        hk.expand(b"striimi", &mut stream).expect("32 tavua mahtuu HKDF:ään");
        Self { cookie, at_rest, stream }
    }

    /// Salaa evästeen sisällön. `purpose` sidotaan lisätietona, jolloin yhden
    /// evästeen salakirjoitusta ei voi siirtää toisen evästeen paikalle.
    pub fn seal_cookie(&self, purpose: &str, plaintext: &[u8]) -> String {
        URL_SAFE_NO_PAD.encode(seal(&self.cookie, purpose.as_bytes(), plaintext))
    }

    pub fn open_cookie(&self, purpose: &str, value: &str) -> Option<Vec<u8>> {
        let data = URL_SAFE_NO_PAD.decode(value).ok()?;
        open(&self.cookie, purpose.as_bytes(), &data)
    }

    /// Salaa tietokantaan tallennettavan arvon (esim. Jellyfin-salasana).
    pub fn seal_at_rest(&self, purpose: &str, plaintext: &[u8]) -> Vec<u8> {
        seal(&self.at_rest, purpose.as_bytes(), plaintext)
    }

    pub fn open_at_rest(&self, purpose: &str, data: &[u8]) -> Option<Vec<u8>> {
        open(&self.at_rest, purpose.as_bytes(), data)
    }

    pub fn sign_stream(&self, data: &[u8]) -> [u8; 32] {
        let mut mac = <HmacSha256 as Mac>::new_from_slice(&self.stream).expect("HMAC hyväksyy minkä tahansa avaimen");
        mac.update(data);
        mac.finalize().into_bytes().into()
    }

    pub fn verify_stream(&self, data: &[u8], tag: &[u8]) -> bool {
        let mut mac = <HmacSha256 as Mac>::new_from_slice(&self.stream).expect("HMAC hyväksyy minkä tahansa avaimen");
        mac.update(data);
        mac.verify_slice(tag).is_ok()
    }
}

fn seal(key: &[u8; 32], aad: &[u8], plaintext: &[u8]) -> Vec<u8> {
    let cipher = XChaCha20Poly1305::new(key.into());
    let mut nonce = [0u8; 24];
    rand::rngs::OsRng.fill_bytes(&mut nonce);
    let ct = cipher
        .encrypt(&XNonce::from(nonce), Payload { msg: plaintext, aad })
        .expect("XChaCha20-Poly1305-salaus ei epäonnistu");
    let mut out = Vec::with_capacity(24 + ct.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    out
}

fn open(key: &[u8; 32], aad: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 24 + 16 {
        return None;
    }
    let cipher = XChaCha20Poly1305::new(key.into());
    let (nonce, ct) = data.split_at(24);
    let nonce: [u8; 24] = nonce.try_into().ok()?;
    cipher.decrypt(&XNonce::from(nonce), Payload { msg: ct, aad }).ok()
}

/// Satunnainen tunniste base64url-muodossa (`bytes` tavua entropiaa).
pub fn random_token(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::rngs::OsRng.fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

pub fn sha256(data: &[u8]) -> Vec<u8> {
    Sha256::digest(data).to_vec()
}

/// PKCE S256: base64url(sha256(verifier)).
pub fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    use subtle::ConstantTimeEq;
    a.len() == b.len() && bool::from(a.ct_eq(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eväste_aukeaa_vain_samalla_tarkoituksella() {
        let k = Keys::derive(&[7u8; 32]);
        let c = k.seal_cookie("oidc", b"salaisuus");
        assert_eq!(k.open_cookie("oidc", &c).unwrap(), b"salaisuus");
        assert!(k.open_cookie("istunto", &c).is_none());
        let toinen = Keys::derive(&[8u8; 32]);
        assert!(toinen.open_cookie("oidc", &c).is_none());
    }

    #[test]
    fn muokattu_salakirjoitus_hylätään() {
        let k = Keys::derive(&[1u8; 32]);
        let mut data = k.seal_at_rest("jf", b"abc");
        let last = data.len() - 1;
        data[last] ^= 1;
        assert!(k.open_at_rest("jf", &data).is_none());
    }

    #[test]
    fn allekirjoitus() {
        let k = Keys::derive(&[3u8; 32]);
        let tag = k.sign_stream(b"data");
        assert!(k.verify_stream(b"data", &tag));
        assert!(!k.verify_stream(b"datb", &tag));
    }

    #[test]
    fn pkce_rfc7636_esimerkki() {
        // RFC 7636, liite B.
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }
}
