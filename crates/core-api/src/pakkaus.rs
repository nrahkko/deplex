//! 0.35.1: rajapinnan isojen JSON-vastausten gzip-pakkaus (kirjastolistat, etusivu, haku, opas). Esimerkiksi
//! 60 kohteen kirjastosivu ~65 kt → ~8 kt, mikä näkyy etäyhteydellä ja puhelimella suoraan latausaikana.
//!
//! Vain sallitut sisältöreitit pakataan: vastaukset, joissa on salaisuuksia (CSRF-tunniste, kutsu- ja
//! palautuslinkit, avaimet) eivät ole listalla, jottei pakkaus vuoda niitä BREACH-tyyppisesti. Striimejä, kuvia
//! ja tiedostoja ei pakata (ne eivät ole JSONia).

use axum::{extract::Request, http::header, middleware::Next, response::Response};
use tower_http::compression::{CompressionLayer, Predicate, predicate::SizeAbove};

/// Merkintä vastauksessa: tämä reitti saa pakata.
#[derive(Clone, Copy)]
struct Pakattava;

/// Reitit (polku `/api`-osan jälkeen), joiden vastaukset ovat isoja eivätkä sisällä salaisuuksia.
fn sallittu(polku: &str) -> bool {
    const ALUT: &[&str] = &[
        "/home",
        "/items",
        "/shows/",
        "/search",
        "/genres",
        "/suodattimet",
        "/kokoelmat",
        "/music/",
        "/people/",
        "/libraries",
        "/me/etusivu",
        "/me/uutuudet",
        "/livetv/guide",
        "/livetv/channels",
        "/livetv/recordings",
        "/livetv/omat/opas/haku",
        "/radio/opas",
        "/radio/podcastit",
        "/kuvat/aikajana",
        "/kuvat/albumit",
        "/kuvat/muistot",
        "/toiveet/haku",
        "/julkaisutiedot",
        "/admin/loki",
        "/admin/tilastot",
    ];
    // Latauslinkit ja matkaversiot sisältävät allekirjoitettuja osoitteita: ei pakata.
    if polku.ends_with("/lataus") || polku.ends_with("/matka") {
        return false;
    }
    ALUT.iter().any(|a| match a.strip_suffix('/') {
        Some(juuri) => polku.starts_with(a) && polku.len() > juuri.len() + 1,
        None => polku == *a || polku.strip_prefix(a).is_some_and(|loppu| loppu.starts_with('/')),
    })
}

/// Ajetaan `/api`-reitittimen sisällä (polku ilman `/api`-etuliitettä).
pub async fn merkitse(req: Request, next: Next) -> Response {
    let ok = sallittu(req.uri().path());
    let mut res = next.run(req).await;
    if ok {
        res.extensions_mut().insert(Pakattava);
    }
    res
}

#[derive(Clone, Copy)]
pub struct Ehto;

impl Predicate for Ehto {
    fn should_compress<B: axum::body::HttpBody>(&self, res: &axum::http::Response<B>) -> bool {
        res.extensions().get::<Pakattava>().is_some()
            && res.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|t| t.starts_with("application/json"))
            && SizeAbove::new(1024).should_compress(res)
    }
}

pub fn kerros() -> CompressionLayer<Ehto> {
    CompressionLayer::new().gzip(true).no_br().no_deflate().no_zstd().compress_when(Ehto)
}

#[cfg(test)]
mod tests {
    use super::sallittu;

    #[test]
    fn vain_sisaltoreitit() {
        for p in ["/home", "/items", "/items/abc", "/shows/x/episodes", "/search", "/me/etusivu", "/livetv/guide", "/admin/loki"] {
            assert!(sallittu(p), "{p}");
        }
        for p in ["/me", "/me/prefs", "/auth/local/login", "/setup/status", "/invite/x", "/session/profile", "/profiles/x/avaimet", "/laite/pariliitos", "/homex", "/items/x/lataus", "/items/x/matka"] {
            assert!(!sallittu(p), "{p}");
        }
    }
}
