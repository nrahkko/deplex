//! Käyttöliittymän (SvelteKit SPA) tarjoilu ja tietoturvaotsakkeet.
//!
//! SPA tarjoillaan samasta originista kuin rajapinta, joten CORSia ei tarvita.
//! Sisällön turvakäytäntö (CSP) lasketaan käynnistyksessä index.html:n
//! sisäisten skriptien tiivisteistä: muuta skriptiä ei suoriteta.

use std::path::Path;

use axum::{
    body::Body,
    extract::{Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use bytes::Bytes;
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use tower_http::services::ServeDir;

use crate::state::AppState;

pub struct WebAssets {
    index: Option<Bytes>,
    csp: HeaderValue,
    serve: ServeDir,
}

fn inline_hashes(html: &str, tag: &str) -> Vec<String> {
    let mut out = Vec::new();
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut rest = html;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start..];
        let Some(gt) = after.find('>') else { break };
        let attrs = &after[..gt];
        let body_start = start + gt + 1;
        let Some(end) = rest[body_start..].find(&close) else { break };
        let body = &rest[body_start..body_start + end];
        if !attrs.contains("src=") && !body.trim().is_empty() {
            out.push(format!("'sha256-{}'", STANDARD.encode(Sha256::digest(body.as_bytes()))));
        }
        rest = &rest[body_start + end + close.len()..];
    }
    out
}

/// `connect_extra`: muut alkuperät, joihin selain saa ottaa yhteyttä (beta.26: osoitepalvelu).
pub fn build_csp(index_html: Option<&str>, connect_extra: &[String]) -> String {
    // 0.17.0: 'wasm-unsafe-eval' sallii vain WebAssemblyn kääntämisen (ASS-tekstitysten piirto, JASSUB), ei evalia.
    let mut scripts = vec!["'self'".to_string(), "'wasm-unsafe-eval'".to_string()];
    let mut styles = vec!["'self'".to_string()];
    if let Some(h) = index_html {
        scripts.extend(inline_hashes(h, "script"));
        styles.extend(inline_hashes(h, "style"));
    }
    [
        "default-src 'self'".to_string(),
        format!("script-src {}", scripts.join(" ")),
        format!("style-src {}", styles.join(" ")),
        "style-src-attr 'unsafe-inline'".to_string(),
        "img-src 'self' data: blob:".to_string(),
        // data: hls.js:n tekstitysraidoille (<track src="data:,WEBVTT">, hls.js 1.7).
        "media-src 'self' blob: data:".to_string(),
        "worker-src 'self' blob:".to_string(),
        // Trailerit (beta.18): YouTuben evästeetön upotus vasta, kun käyttäjä avaa trailerin.
        "frame-src https://www.youtube-nocookie.com".to_string(),
        std::iter::once("connect-src 'self'".to_string()).chain(connect_extra.iter().cloned()).collect::<Vec<_>>().join(" "),
        "font-src 'self'".to_string(),
        "manifest-src 'self'".to_string(),
        "object-src 'none'".to_string(),
        "base-uri 'none'".to_string(),
        "frame-ancestors 'none'".to_string(),
        "form-action 'self'".to_string(),
    ]
    .join("; ")
}

impl WebAssets {
    pub fn load(dir: &Path, connect_extra: &[String]) -> Self {
        let index = std::fs::read(dir.join("index.html")).ok().map(Bytes::from);
        if index.is_none() {
            tracing::warn!(hakemisto = %dir.display(), "käyttöliittymää ei löytynyt (index.html puuttuu)");
        }
        let html = index.as_ref().and_then(|b| std::str::from_utf8(b).ok());
        let csp = HeaderValue::from_str(&build_csp(html, connect_extra)).expect("CSP on ASCIIa");
        let serve = ServeDir::new(dir).precompressed_br().precompressed_gzip().append_index_html_on_directories(false);
        Self { index, csp, serve }
    }

    fn index_response(&self) -> Response {
        match &self.index {
            Some(html) => (
                StatusCode::OK,
                [(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")],
                Body::from(html.clone()),
            )
                .into_response(),
            None => (StatusCode::SERVICE_UNAVAILABLE, "käyttöliittymä puuttuu").into_response(),
        }
    }
}

/// Kaikki muu kuin rajapinta: staattinen tiedosto tai SPA:n index.html.
pub async fn spa(State(state): State<AppState>, req: Request) -> Response {
    let path = req.uri().path().to_string();
    for prefix in ["/api/", "/auth/", "/stream/", "/img/"] {
        if path.starts_with(prefix) {
            return (StatusCode::NOT_FOUND, axum::Json(serde_json::json!({ "error": "not_found" }))).into_response();
        }
    }
    if !matches!(*req.method(), Method::GET | Method::HEAD) {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let rel = path.trim_start_matches('/');
    let looks_like_file = rel.rsplit('/').next().is_some_and(|last| last.contains('.'));
    if rel.is_empty() || rel == "index.html" || !looks_like_file || rel.contains("..") {
        return state.web.index_response();
    }
    let res = match state.web.serve.clone().oneshot(req).await {
        Ok(r) => r,
        Err(never) => match never {},
    };
    if res.status() == StatusCode::NOT_FOUND {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut res = res.map(Body::new);
    let cache = if rel.starts_with("_app/immutable/") {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=3600"
    };
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    res
}

/// Tietoturvaotsakkeet kaikkiin vastauksiin.
pub async fn security_headers(State(state): State<AppState>, req: Request, next: Next) -> Response {
    // beta.43.1: rajapintavastauksia ei välimuistiteta (/api/me sisältää CSRF-tunnisteen); reitti saa
    // asettaa oman otsakkeensa (esim. pariliitoksen `no_store`), joten lisätään vain jos puuttuu.
    let api = req.uri().path().starts_with("/api/");
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    if api && !h.contains_key(header::CACHE_CONTROL) {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert("cross-origin-opener-policy", HeaderValue::from_static("same-origin"));
    h.insert(
        "permissions-policy",
        HeaderValue::from_static("camera=(), microphone=(), geolocation=(), payment=(), usb=(), interest-cohort=()"),
    );
    if state.cookie_secure() {
        h.insert(header::STRICT_TRANSPORT_SECURITY, HeaderValue::from_static("max-age=31536000"));
    }
    if !h.contains_key(header::CONTENT_SECURITY_POLICY) {
        h.insert(header::CONTENT_SECURITY_POLICY, state.web.csp.clone());
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skriptien_tiivisteet() {
        let html = r#"<html><head><script type="module" src="/a.js"></script></head>
            <body><script>console.log(1)</script><style>a{}</style></body></html>"#;
        let csp = build_csp(Some(html), &[]);
        let expected = format!("'sha256-{}'", STANDARD.encode(Sha256::digest(b"console.log(1)")));
        assert!(csp.contains(&expected), "{csp}");
        assert!(csp.contains("style-src 'self' 'sha256-"));
        // JavaScriptin eval pysyy kiellettynä; vain WebAssemblyn kääntäminen on sallittu (0.17.0).
        assert!(!csp.contains("'unsafe-eval'"));
        assert!(csp.contains("script-src 'self' 'wasm-unsafe-eval' 'sha256-"));
        assert!(csp.contains("frame-ancestors 'none'"));
        assert!(csp.contains("connect-src 'self';"));
        let csp = build_csp(None, &["https://osoite.example.org".into()]);
        assert!(csp.contains("connect-src 'self' https://osoite.example.org;"), "{csp}");
    }
}
