//! Valmiin reunan suojauskortti (0.8.0, päätös 4.12.2026: A — vain tilan näyttö, ei kirjoittavia toimintoja).
//!
//! Kun Deplex on julkaistu valmiin reunan kautta (`deploy/compose.edge.yaml`: Traefik ja CrowdSec), ylläpidon
//! *Tila*-osio näyttää
//! * varmenteen: myöntäjän, voimassaolon ja onko se selainten luottama (tarkistetaan TLS-yhteydellä reunaan
//!   sisäverkossa julkisella nimellä);
//! * CrowdSecin: vastaako se ja montako osoitetta on estetty (Deplexin oma bouncer-avain, joka voi vain lukea).
//!
//! Ydin ei muuta reunan asetuksia eikä estoja: avaimella ei voi kirjoittaa, eikä Traefik ole ytimen ulottuvilla.

use std::{sync::Arc, time::Duration};

use axum::{Json, extract::State};
use rustls::{
    DigitallySignedStruct, RootCertStore, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use x509_cert::{Certificate, der::Decode};

use crate::{auth::session::AdminAuth, config::EdgeConfig, error::AppResult, state::AppState};

const AIKA: Duration = Duration::from_secs(5);

/// Hyväksyy minkä tahansa varmenteen (allekirjoitukset tarkistetaan), jotta myös vanhentunut tai testivarmenne
/// voidaan näyttää. Luottamus tarkistetaan erikseen selainten juurivarmenteilla.
#[derive(Debug)]
struct KaikkiKelpaa(Arc<CryptoProvider>);

impl ServerCertVerifier for KaikkiKelpaa {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

async fn kattely(osoite: &str, nimi: &str, luota_kaikkiin: bool) -> Result<Vec<CertificateDer<'static>>, String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let rakentaja = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?;
    let config = if luota_kaikkiin {
        rakentaja.dangerous().with_custom_certificate_verifier(Arc::new(KaikkiKelpaa(provider))).with_no_client_auth()
    } else {
        let juuret = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        rakentaja.with_root_certificates(juuret).with_no_client_auth()
    };
    let tcp = tokio::time::timeout(AIKA, TcpStream::connect(osoite))
        .await
        .map_err(|_| "reuna ei vastannut".to_string())?
        .map_err(|e| format!("reunaan ei saatu yhteyttä: {e}"))?;
    let nimi = ServerName::try_from(nimi.to_string()).map_err(|_| "virheellinen verkkotunnus".to_string())?;
    let tls = tokio::time::timeout(AIKA, TlsConnector::from(Arc::new(config)).connect(nimi, tcp))
        .await
        .map_err(|_| "TLS-kättely aikakatkaistiin".to_string())?
        .map_err(|e| e.to_string())?;
    Ok(tls.get_ref().1.peer_certificates().map(|c| c.iter().map(|c| c.clone().into_owned()).collect()).unwrap_or_default())
}

/// Myöntäjän luettava nimi: organisaatio ja nimi (esim. "Let's Encrypt R11").
fn myontaja(cert: &Certificate) -> String {
    let mut o = None;
    let mut cn = None;
    for rdn in cert.tbs_certificate.issuer.0.iter() {
        for atv in rdn.0.iter() {
            let arvo = atv.value.decode_as::<String>().ok().or_else(|| atv.value.decode_as::<x509_cert::der::asn1::PrintableStringRef<'_>>().ok().map(|s| s.to_string()));
            match atv.oid.to_string().as_str() {
                "2.5.4.10" => o = arvo,
                "2.5.4.3" => cn = arvo,
                _ => {}
            }
        }
    }
    match (o, cn) {
        (Some(o), Some(cn)) if !cn.contains(&o) => format!("{o} {cn}"),
        (_, Some(cn)) => cn,
        (Some(o), None) => o,
        _ => cert.tbs_certificate.issuer.to_string(),
    }
}

pub(crate) fn varmenteen_tiedot(der: &[u8], nyt: OffsetDateTime) -> Result<(String, OffsetDateTime, i64), String> {
    let cert = Certificate::from_der(der).map_err(|e| format!("varmennetta ei voitu lukea: {e}"))?;
    let loppu = cert.tbs_certificate.validity.not_after.to_unix_duration();
    let loppu = OffsetDateTime::from_unix_timestamp(loppu.as_secs() as i64).map_err(|e| e.to_string())?;
    Ok((myontaja(&cert), loppu, (loppu - nyt).whole_days()))
}

async fn varmenne(e: &EdgeConfig) -> Value {
    match kattely(&e.tls, &e.host, true).await {
        Err(virhe) => json!({ "ok": false, "virhe": virhe }),
        Ok(ketju) => {
            let Some(lehti) = ketju.first() else {
                return json!({ "ok": false, "virhe": "reuna ei antanut varmennetta" });
            };
            match varmenteen_tiedot(lehti.as_ref(), OffsetDateTime::now_utc()) {
                Err(virhe) => json!({ "ok": false, "virhe": virhe }),
                Ok((myontaja, loppu, paivia)) => {
                    let luotettu = kattely(&e.tls, &e.host, false).await.is_ok();
                    json!({
                        "ok": luotettu && paivia >= 0,
                        "luotettu": luotettu,
                        "myontaja": myontaja,
                        "voimassaAsti": loppu.format(&time::format_description::well_known::Rfc3339).unwrap_or_default(),
                        "paivia": paivia,
                    })
                }
            }
        }
    }
}

async fn crowdsec(e: &EdgeConfig) -> Value {
    let Ok(url) = e.crowdsec_url.join("v1/decisions") else {
        return json!({ "ok": false, "virhe": "virheellinen osoite" });
    };
    let Ok(http) = reqwest::Client::builder().timeout(AIKA).build() else {
        return json!({ "ok": false, "virhe": "HTTP-asiakas" });
    };
    let vastaus = http.get(url).query(&[("type", "ban")]).header("X-Api-Key", &e.crowdsec_key).send().await;
    match vastaus {
        Err(_) => json!({ "ok": false, "virhe": "CrowdSec ei vastaa" }),
        Ok(r) if r.status() == reqwest::StatusCode::FORBIDDEN || r.status() == reqwest::StatusCode::UNAUTHORIZED => {
            json!({ "ok": false, "virhe": "CrowdSec ei hyväksy Deplexin avainta (DEPLEX_EDGE_READ_KEY)" })
        }
        Ok(r) if !r.status().is_success() => json!({ "ok": false, "virhe": format!("CrowdSec vastasi {}", r.status()) }),
        Ok(r) => {
            // Ei estoja = `null`.
            let estot = r.json::<Value>().await.ok().and_then(|v| v.as_array().map(Vec::len)).unwrap_or(0);
            json!({ "ok": true, "estetyt": estot })
        }
    }
}

/// `GET /api/admin/reuna`: valmiin reunan tila (vain ylläpitäjälle).
pub async fn tila(State(state): State<AppState>, AdminAuth(_): AdminAuth) -> AppResult<Json<Value>> {
    let Some(e) = state.cfg.edge.clone() else {
        return Ok(Json(json!({ "kaytossa": false })));
    };
    let (v, c) = tokio::join!(varmenne(&e), crowdsec(&e));
    Ok(Json(json!({ "kaytossa": true, "verkkotunnus": e.host, "varmenne": v, "crowdsec": c })))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Virheellinen syöte ei kaada; oikea varmenne tarkistetaan reunan kokonaistestissä (tools/testi/reuna_testi.sh).
    #[test]
    fn virheellinen_varmenne() {
        assert!(varmenteen_tiedot(b"ei varmenne", OffsetDateTime::now_utc()).is_err());
    }

    /// Itse allekirjoitettu testivarmenne: O=Testi Oy, CN=Testi R1, voimassa 4.3.2027 07:48:53 UTC asti.
    #[test]
    fn varmenteen_myontaja_ja_paivat() {
        use base64::Engine;
        let der = base64::engine::general_purpose::STANDARD.decode(include_str!("../../../tools/testi/reuna/testi_varmenne.b64").trim()).unwrap();
        let nyt = time::macros::datetime!(2027-02-02 07:48:53 UTC);
        let (myontaja, loppu, paivia) = varmenteen_tiedot(&der, nyt).unwrap();
        assert_eq!(myontaja, "Testi Oy Testi R1");
        assert_eq!(loppu, time::macros::datetime!(2027-03-04 07:48:53 UTC));
        assert_eq!(paivia, 30);
        assert!(varmenteen_tiedot(&der, time::macros::datetime!(2027-04-01 00:00 UTC)).unwrap().2 < 0, "vanhentunut");
    }

    /// Kortti oikeaa TLS-palvelinta ja CrowdSecin kaltaista rajapintaa vasten: myöntäjä, ei luotettu (itse
    /// allekirjoitettu), estojen määrä, `null` = ei estoja, väärä avain.
    #[tokio::test]
    async fn kortti_palvelimia_vasten() {
        use base64::Engine;
        use tokio::io::AsyncWriteExt;
        let b64 = base64::engine::general_purpose::STANDARD;
        let cert = CertificateDer::from(b64.decode(include_str!("../../../tools/testi/reuna/testi_varmenne.b64").trim()).unwrap());
        // Vain tätä testiä varten luotu kertakäyttöinen avain itse allekirjoitetulle testivarmenteelle.
        let key = rustls::pki_types::PrivateKeyDer::Pkcs8(b64.decode("MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgUxVFkJJbQtzsvwVk8xbjmWpeiHz0Mvf2gIVu2zJagAehRANCAARI/PKYFFzOdU2Lq3Gu+F7Jdfoivgwpsmu8SKdSMjl3LzRHzUa0WZVD0/4S1cYPY77zAz/Z8D2PSbZInaVlnpse").unwrap().into());
        let palvelin = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .unwrap();
        let tls = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let tls_osoite = tls.local_addr().unwrap();
        let hyvaksyja = tokio_rustls::TlsAcceptor::from(Arc::new(palvelin));
        tokio::spawn(async move {
            loop {
                let (s, _) = tls.accept().await.unwrap();
                let h = hyvaksyja.clone();
                tokio::spawn(async move {
                    if let Ok(mut t) = h.accept(s).await {
                        let _ = t.shutdown().await;
                    }
                });
            }
        });
        let api = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api_osoite = api.local_addr().unwrap();
        let reitit = axum::Router::new().route(
            "/v1/decisions",
            axum::routing::get(|h: axum::http::HeaderMap| async move {
                match h.get("X-Api-Key").and_then(|v| v.to_str().ok()) {
                    Some("kaksi") => (axum::http::StatusCode::OK, r#"[{"value":"203.0.113.7"},{"value":"198.51.100.9"}]"#),
                    Some("tyhja") => (axum::http::StatusCode::OK, "null"),
                    _ => (axum::http::StatusCode::FORBIDDEN, r#"{"message":"access forbidden"}"#),
                }
            }),
        );
        tokio::spawn(async move { axum::serve(api, reitit).await.unwrap() });
        let e = |avain: &str| EdgeConfig {
            host: "media.example.org".into(),
            tls: tls_osoite.to_string(),
            crowdsec_url: url::Url::parse(&format!("http://{api_osoite}/")).unwrap(),
            crowdsec_key: avain.into(),
        };
        let v = varmenne(&e("kaksi")).await;
        assert_eq!(v["myontaja"], "Testi Oy Testi R1", "{v}");
        assert_eq!(v["luotettu"], false, "itse allekirjoitettu ei ole selainten luottama");
        assert_eq!(v["ok"], false);
        assert!(v["paivia"].as_i64().unwrap() <= 90);
        assert_eq!(crowdsec(&e("kaksi")).await, json!({ "ok": true, "estetyt": 2 }));
        assert_eq!(crowdsec(&e("tyhja")).await, json!({ "ok": true, "estetyt": 0 }));
        assert_eq!(crowdsec(&e("vaara")).await["ok"], false);
        let suljettu = EdgeConfig { tls: "127.0.0.1:9".into(), crowdsec_url: url::Url::parse("http://127.0.0.1:9/").unwrap(), ..e("x") };
        assert_eq!(varmenne(&suljettu).await["ok"], false);
        assert_eq!(crowdsec(&suljettu).await["virhe"], "CrowdSec ei vastaa");
    }
}
