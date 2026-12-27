//! Striimien välitys: `/stream/<allekirjoitus>/{videos|audio}/<id>/...` → Jellyfin.
//!
//! Allekirjoitus sitoo osoitteen istuntoon, profiiliin, kohteeseen ja
//! vanhenemisaikaan. Polku tarkistetaan sallittujen muotojen listaa vasten,
//! joten allekirjoituksella ei pääse mihinkään muuhun Jellyfinin rajapintaan.

use std::sync::LazyLock;
use std::time::Instant;

use axum::{
    body::Body,
    extract::{ConnectInfo, Path, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use regex::Regex;

use crate::{
    auth::session::decrypt_session_token,
    db,
    jellyfin::{UserCtx, auth_header},
    playback::{StreamClaims, normalize_id, strip_secrets, verify_stream_token},
    state::{AppState, StreamSession},
};

static ALLOWED: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"^(master|main|live)\.m3u8$",
        r"^stream(\.[a-z0-9]{1,5})?$",
        r"^hls1/[a-z0-9_-]{1,64}/-?[0-9]{1,7}\.(ts|mp4|m4s|aac|mp3|vtt)$",
        r"^hls/[a-z0-9_-]{1,64}/[a-z0-9_.-]{1,96}$",
        r"^[0-9a-f-]{32,36}/subtitles/[0-9]{1,3}/(-?[0-9]{1,20}/)?stream\.(vtt|srt|ass|ssa)$",
        r"^[0-9a-f-]{32,36}/subtitles/[0-9]{1,3}/subtitles\.m3u8$",
        // 0.17.0: MKV:n upotetut fontit selaimen ASS-piirrolle.
        r"^[0-9a-f-]{32,36}/attachments/[0-9]{1,3}$",
        // MicroDVD-tekstitys, jonka ydin muuntaa itse WebVTT:ksi (beta.16).
        r"^[0-9a-f-]{32,36}/subtitles/[0-9]{1,3}/microdvd/[0-9]{3,6}/stream\.vtt$",
    ]
    .iter()
    .map(|p| Regex::new(&format!("(?i){p}")).expect("kelvollinen lauseke"))
    .collect()
});

/// Musiikille riittää suora tiedosto, progressiivinen muunnos ja HLS-segmentit;
/// tekstitykset ja suoran lähetyksen polut ovat vain videoille.
static ALLOWED_AUDIO: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"^(master|main)\.m3u8$",
        r"^stream(\.[a-z0-9]{1,5})?$",
        r"^hls1/[a-z0-9_-]{1,64}/-?[0-9]{1,7}\.(ts|mp4|m4s|aac|mp3)$",
    ]
    .iter()
    .map(|p| Regex::new(&format!("(?i){p}")).expect("kelvollinen lauseke"))
    .collect()
});

const PASS_HEADERS: [header::HeaderName; 7] = [
    header::CONTENT_TYPE,
    header::CONTENT_LENGTH,
    header::CONTENT_RANGE,
    header::ACCEPT_RANGES,
    header::LAST_MODIFIED,
    header::ETAG,
    header::CONTENT_DISPOSITION,
];

/// Striimit haetaan myös televisiosta (Chromecastin vastaanotin toisesta originista):
/// osoite on itse valtuutus (allekirjoitus), joten CORS sallitaan kaikille.
fn cors(h: &mut HeaderMap) {
    h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    h.insert(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        HeaderValue::from_static("Content-Length, Content-Range, Accept-Ranges, Content-Type"),
    );
}

fn deny(status: StatusCode) -> Response {
    let mut r = (status, [(header::CACHE_CONTROL, "no-store")]).into_response();
    cors(r.headers_mut());
    r
}

/// CORS-esikysely (Chromecastin vastaanotin, Range-otsake). Myös yksityisverkon
/// esikysely hyväksytään: televisio hakee julkiselta sivulta lähiverkon osoitteeseen.
pub async fn preflight() -> Response {
    let mut r = StatusCode::NO_CONTENT.into_response();
    let h = r.headers_mut();
    cors(h);
    h.insert(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("GET, HEAD, OPTIONS"));
    h.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("Range, Content-Type"));
    h.insert(header::ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static("86400"));
    h.insert("access-control-allow-private-network", HeaderValue::from_static("true"));
    r
}

/// Läpivietävän lähetyksen sallittu polku lähteen hakemiston alla
/// (Yle: `yletv_video720p50/Seg_161443/yletv_video720p50_242165054.ts`).
/// beta.24: myös `=` (ORF III: `orf3-video=496400.m3u8`, Unified Streaming -palvelimen nimeämistapa).
static EXT_PATH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.~=-]{1,120}(/[A-Za-z0-9_.~=-]{1,120}){0,5}$").expect("kelvollinen lauseke"));

pub fn ext_upstream(source: &url::Url, path: &str, query: Option<&str>) -> Option<url::Url> {
    if !EXT_PATH.is_match(path) || path.split('/').any(|seg| seg == "." || seg == "..") {
        return None;
    }
    let ext = path.rsplit('.').next()?.to_ascii_lowercase();
    if !MEDIA_EXT.contains(&ext.as_str()) {
        return None;
    }
    let mut u = source.join(path).ok()?;
    let dir = source.path().rsplit_once('/').map(|(d, _)| format!("{d}/"))?;
    if u.host_str() != source.host_str() || u.scheme() != source.scheme() || !u.path().starts_with(&dir) {
        return None;
    }
    match query.filter(|q| !q.is_empty()) {
        Some(q) if query_ok(q) => u.set_query(Some(q)),
        Some(_) => return None,
        None => u.set_query(None),
    }
    Some(u)
}

/// beta.34: kyselyosan enimmäispituus. Pluton soittolistojen kysely on uudelleenohjauksen jälkeen
/// noin 2 400 merkkiä (luotain 2.11.2026); ennen 512.
const QUERY_MAX: usize = 4096;

fn query_ok(q: &str) -> bool {
    q.len() <= QUERY_MAX && q.bytes().all(|b| b.is_ascii_alphanumeric() || b"=&._~%-:,+".contains(&b))
}

/// beta.34: myös `key` (AES-128-avain, 16 tavua; Pluton palat on salattu avoimella avaimella, ei DRM).
const MEDIA_EXT: [&str; 10] = ["m3u8", "ts", "aac", "m4s", "mp4", "m4a", "mp3", "vtt", "webvtt", "key"];

/// beta.34: palvelimen nimi (pienet kirjaimet, valinnainen portti) liittyvän palvelimen reitissä.
static REL_HOST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?(\.[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?)*(:[0-9]{1,5})?$").expect("kelvollinen lauseke")
});
/// Liittyvän palvelimen polku: syvempi kuin lähteen hakemistossa (Pluto 11 tasoa). beta.34.2: myös
/// sulut ja koodattu kauttaviiva (Pluton äänipalat: `/v1/jit/rev(1)/c(ts)/…/p(%2F651_pluto%2F…)/…`).
static REL_PATH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.~=,+!$@%()-]{1,200}(/[A-Za-z0-9_.~=,+!$@%()-]{1,200}){0,15}$").expect("kelvollinen lauseke"));

/// beta.34 (päätös 2.11.2026, A): liittyvän palvelimen reitti `_/<http|https>/<palvelin[:portti]>/<polku>`.
/// Uudelleenohjauksen kohde tai palat toisella palvelimella (Pluto: jmp2.uk → ipv4.pluto.tv, palat
/// siloh-ns1.plutotv.net) tai lähteen palvelimella toisessa hakemistossa. Palvelimen sallii
/// [`crate::omat::kohde_sallittu`]; tämä tarkistaa vain muodon.
pub fn ext_related(route: &str, query: Option<&str>) -> Option<url::Url> {
    let rest = route.strip_prefix("_/")?;
    let (scheme, rest) = rest.split_once('/')?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let (host, path) = rest.split_once('/')?;
    if !REL_HOST.is_match(host) || !REL_PATH.is_match(path) || path.split('/').any(|s| s == "." || s == "..") {
        return None;
    }
    // Koodattu piste voisi muuttua `..`:ksi; koodattu kauttaviiva ei avaa mitään uutta (koko hyväksytty
    // palvelin on joka tapauksessa sallittu), joten se kelpaa.
    let low = path.to_ascii_lowercase();
    if low.contains("%2e") || low.contains("%00") {
        return None;
    }
    let ext = path.rsplit('/').next()?.rsplit_once('.')?.1.to_ascii_lowercase();
    if !MEDIA_EXT.contains(&ext.as_str()) {
        return None;
    }
    let mut u = url::Url::parse(&format!("{scheme}://{host}/{path}")).ok()?;
    if u.path() != format!("/{path}") || u.host_str() != host.split(':').next() {
        return None;
    }
    match query.filter(|q| !q.is_empty()) {
        Some(q) if query_ok(q) => u.set_query(Some(q)),
        Some(_) => return None,
        None => u.set_query(None),
    }
    Some(u)
}

/// beta.34: kohteen reitti läpiviennissä (`ext/<kanava>/` jälkeen): lähteen hakemistossa suhteellinen
/// polku kuten ennen, muuten `_/…`. `None`, jos osoitetta ei voi viedä läpi (merkit, pääte, pituus).
pub fn lapi_reitti(source: &url::Url, target: &url::Url) -> Option<String> {
    let mut t = target.clone();
    t.set_fragment(None);
    let q = t.query().filter(|q| !q.is_empty());
    let with_q = |p: String| match q {
        Some(q) => format!("{p}?{q}"),
        None => p,
    };
    if t.scheme() == source.scheme() && t.host_str() == source.host_str() && t.port_or_known_default() == source.port_or_known_default() {
        let dir = source.path().rsplit_once('/').map(|(d, _)| format!("{d}/"))?;
        if let Some(rel) = t.path().strip_prefix(&dir)
            && ext_upstream(source, rel, q).is_some_and(|u| u.as_str() == t.as_str())
        {
            return Some(with_q(rel.to_string()));
        }
    }
    let host = match t.port() {
        Some(p) => format!("{}:{p}", t.host_str()?),
        None => t.host_str()?.to_string(),
    };
    let route = format!("_/{}/{}{}", t.scheme(), host, t.path());
    ext_related(&route, q).filter(|u| u.as_str() == t.as_str())?;
    Some(with_q(route))
}

/// beta.34: soittolistan osoitteet läpiviennin reiteiksi (`prefix` = `/stream/<tunniste>/ext/<kanava>/`).
/// Suhteelliset osoitteet lähteen hakemistossa jäävät ennalleen, kun asiakkaan polku vastaa lähteen
/// polkua (`kaikki = false`); ohjauksen jälkeen ja `_/…`-reitillä kaikki muutetaan. Muut palvelimet
/// muutetaan `_/…`-reiteiksi; palauttaa ne, joita `sallittu` ei vielä hyväksy (pyydetään hyväksyntää).
pub fn muunna_soittolista(
    body: &str,
    eff: &url::Url,
    source: &url::Url,
    prefix: &str,
    kaikki: bool,
    sallittu: &dyn Fn(&url::Url) -> bool,
) -> (String, Vec<String>) {
    let mut uudet: Vec<String> = Vec::new();
    let mut muunna = |x: &str| -> Option<String> {
        let x = x.trim();
        if x.is_empty() {
            return None;
        }
        let suhteellinen = !x.contains("://") && !x.starts_with('/');
        let t = eff.join(x).ok()?;
        if !matches!(t.scheme(), "http" | "https") {
            return None;
        }
        let r = lapi_reitti(source, &t)?;
        let liittyva = r.starts_with("_/");
        if suhteellinen && !kaikki && !liittyva {
            return None;
        }
        if liittyva && !sallittu(&t) {
            let h = t.host_str().unwrap_or("").to_ascii_lowercase();
            if !h.is_empty() && !uudet.contains(&h) {
                uudet.push(h);
            }
        }
        Some(format!("{prefix}{r}"))
    };
    let mut out = String::with_capacity(body.len() + 512);
    for line in body.split_inclusive('\n') {
        let (content, nl) = match line.strip_suffix("\r\n") {
            Some(c) => (c, "\r\n"),
            None => match line.strip_suffix('\n') {
                Some(c) => (c, "\n"),
                None => (line, ""),
            },
        };
        let t = content.trim();
        if t.is_empty() {
            out.push_str(line);
            continue;
        }
        if t.starts_with('#') {
            // URI="…" (EXT-X-MEDIA, EXT-X-MAP, EXT-X-I-FRAME-STREAM-INF …)
            let mut rest = content;
            while let Some(i) = rest.find("URI=\"") {
                let (alku, loppu) = rest.split_at(i + 5);
                out.push_str(alku);
                match loppu.find('"') {
                    Some(j) => {
                        let arvo = &loppu[..j];
                        out.push_str(&muunna(arvo).unwrap_or_else(|| arvo.to_string()));
                        rest = &loppu[j..];
                    }
                    None => {
                        rest = loppu;
                        break;
                    }
                }
            }
            out.push_str(rest);
        } else {
            match muunna(t) {
                Some(n) => out.push_str(&n),
                None => out.push_str(content),
            }
        }
        out.push_str(nl);
    }
    (out, uudet)
}

/// Läpivietävän soittolistan enimmäiskoko.
const PLAYLIST_MAX: usize = 4 * 1024 * 1024;

/// Lukee vastauksen muistiin, jos se mahtuu rajaan.
pub(crate) async fn read_limited(resp: reqwest::Response, max: usize) -> Option<Vec<u8>> {
    use futures_util::StreamExt;
    if resp.content_length().is_some_and(|n| n > max as u64) {
        return None;
    }
    let mut out = Vec::new();
    let mut s = resp.bytes_stream();
    while let Some(chunk) = s.next().await {
        let chunk = chunk.ok()?;
        if out.len() + chunk.len() > max {
            return None;
        }
        out.extend_from_slice(&chunk);
    }
    Some(out)
}

/// Laji (`videos` tai `audio`) ja polku kohteen jälkeen, jos se on sallittu:
/// `<laji>/<id>/<loppu>`.
pub fn allowed_tail<'a>(rest: &'a str, item_id: &str) -> Option<(&'static str, &'a str)> {
    let (first, tail) = rest.split_once('/')?;
    let kind = if first.eq_ignore_ascii_case("videos") {
        "videos"
    } else if first.eq_ignore_ascii_case("audio") {
        "audio"
    } else {
        return None;
    };
    let (id, tail) = tail.split_once('/')?;
    if normalize_id(id) != item_id {
        return None;
    }
    if tail.contains("..") || tail.contains("//") || tail.contains('\\') {
        return None;
    }
    let rules = if kind == "audio" { &ALLOWED_AUDIO } else { &ALLOWED };
    rules.iter().any(|r| r.is_match(tail)).then_some((kind, tail))
}

pub(crate) async fn stream_session(state: &AppState, session_id: uuid::Uuid) -> Option<StreamSession> {
    if let Some(s) = state.cache.stream_session(session_id) {
        return Some(s);
    }
    let s = db::session_by_id(&state.db, session_id).await.ok()??;
    let token = s.jf_token.as_ref().and_then(|enc| decrypt_session_token(state, s.id, enc));
    let entry = StreamSession {
        active_profile_id: s.active_profile_id,
        jf_token: token,
        jf_device_id: s.jf_device_id.clone(),
        fetched: Instant::now(),
    };
    state.cache.remember_stream_session(session_id, entry.clone());
    Some(entry)
}

/// Istunto, jonka nimissä striimi haetaan: selaimen istunto tai cast-istunto.
async fn authorize(state: &AppState, claims: &StreamClaims) -> Option<UserCtx> {
    if let Some(cast_id) = claims.c {
        // Televisio: cast-istunnon oma tunniste niin kauan kuin istunto on voimassa.
        if let Some(s) = state.cast.session(cast_id) {
            return (s.profile_id == claims.p).then(|| s.jf.clone());
        }
        // beta.23: Media TV:n etätoisto pyytäjän profiililla.
        let s = state.etatoisto.session(cast_id)?;
        return (s.profile.id == claims.p).then(|| s.jf.clone());
    }
    let session = stream_session(state, claims.s).await?;
    if session.active_profile_id != Some(claims.p) {
        // Profiili vaihtui tai lukittui: vanhat striimiosoitteet lakkaavat toimimasta.
        return None;
    }
    if claims.y {
        // 0.9.0: yksityinen tila; lukitus katkaisee toiston.
        return crate::yksityinen::muistista(state, claims.s, claims.p);
    }
    let (Some(token), Some(device_id)) = (session.jf_token, session.jf_device_id) else {
        return None;
    };
    Some(UserCtx { user_id: String::new(), token, device_id })
}

pub async fn proxy(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
    method: Method,
    Path((token, rest)): Path<(String, String)>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let Some(claims) = verify_stream_token(&state, &token) else {
        return deny(StatusCode::FORBIDDEN);
    };
    if rest.starts_with("ext/") {
        // beta.34.2: polku sellaisenaan (axum purkaa `Path`-osan %-koodauksen: Pluton `%2F` muuttuisi
        // kauttaviivaksi ja lähde vastaisi 404).
        let raw = uri.path().strip_prefix("/stream/").and_then(|p| p.split_once('/')).map_or(rest.as_str(), |(_, r)| r);
        let ext = raw.strip_prefix("ext/").unwrap_or_default();
        return passthrough(&state, &claims, &token, ext, uri.query(), method, &headers, peer.ip()).await;
    }
    if claims.t.is_some() {
        // 1.11.0: tallennuksen allekirjoitus kelpaa vain läpivientiin.
        return deny(StatusCode::FORBIDDEN);
    }
    if let Some(kind) = rest.strip_prefix("kuva/") {
        return cast_image(&state, &claims, kind).await;
    }
    let Some((kind, tail)) = allowed_tail(&rest, &claims.i) else {
        return deny(StatusCode::NOT_FOUND);
    };
    let Some(ctx) = authorize(&state, &claims).await else {
        return deny(StatusCode::FORBIDDEN);
    };
    // beta.52: kioskitelevision antennilähetys pysyy varattuna niin kauan kuin striimiä haetaan.
    state.kioski.kosketa(claims.s);
    // 0.42.3: istunnon antennilähetykset ovat katselussa (katsomattomat suljetaan, virittimet.rs).
    state.virittimet.kosketa(claims.s);

    // 1.6: `siirto=<ms>` ei mene Jellyfinille; se siirtää WebVTT-tekstityksen ajoitusta (tekstisiirto.rs).
    let (kysely, siirto) = crate::tekstisiirto::erota(&uri.query().map(strip_secrets).unwrap_or_default());
    if let Some((source, index, fps)) = crate::microdvd::parse_tail(tail) {
        return microdvd_subtitle(&state, &ctx, &claims.i, &source, index, fps, siirto, method).await;
    }
    if let Some(ms) = siirto.filter(|_| tail.to_ascii_lowercase().ends_with("/stream.vtt")) {
        let mut url = format!("{}/{}/{}/{}", state.jf.base(), kind, claims.i, tail);
        if !kysely.is_empty() {
            url.push('?');
            url.push_str(&kysely);
        }
        return siirretty_tekstitys(&state, &ctx, &url, ms, method).await;
    }

    // beta.50: `lataus=<tiedostonimi>` ei mene Jellyfinille; se pyytää tiedostolatausta (Content-Disposition).
    let (query, lataus) = crate::lataus::erota_lataus(&kysely);
    // beta.69: lataus puhelimeen ei ole toisto Live-tilanteessa (tavut lasketaan datavirtaan).
    let on_lataus = lataus.is_some();
    let mut url = format!("{}/{}/{}/{}", state.jf.base(), kind, claims.i, tail);
    if !query.is_empty() {
        url.push('?');
        url.push_str(&query);
    }
    let upstream_method = if method == Method::HEAD { reqwest::Method::HEAD } else { reqwest::Method::GET };
    let mut req = state
        .jf
        .stream_client()
        .request(upstream_method, &url)
        .header("Authorization", auth_header("Media-selain", &ctx.device_id, Some(&ctx.token)))
        .header(header::ACCEPT_ENCODING, "identity");
    if let Some(r) = headers.get(header::RANGE) {
        req = req.header(header::RANGE, r);
    }
    if let Some(r) = headers.get(header::IF_RANGE) {
        req = req.header(header::IF_RANGE, r);
    }
    let resp = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "striimi: Jellyfin ei vastannut");
            return deny(StatusCode::BAD_GATEWAY);
        }
    };
    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        // Jellyfin-tunniste vanheni: seuraava toistopyyntö hakee uuden.
        state.cache.invalidate(claims.s);
        return deny(StatusCode::FORBIDDEN);
    }
    let mut out = Response::builder().status(status);
    let h = out.headers_mut().expect("rakentaja on kunnossa");
    for name in PASS_HEADERS {
        if let Some(v) = resp.headers().get(name.as_str()) {
            if let Ok(v) = HeaderValue::from_bytes(v.as_bytes()) {
                h.insert(name.clone(), v);
            }
        }
    }
    let playlist = tail.to_ascii_lowercase().ends_with(".m3u8");
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(if playlist { "no-store" } else { "private, max-age=3600" }),
    );
    cors(h);
    if let Some(n) = lataus.filter(|_| matches!(status, StatusCode::OK | StatusCode::PARTIAL_CONTENT)) {
        if let Ok(v) = HeaderValue::from_str(&crate::lataus::otsake(&n)) {
            h.insert(header::CONTENT_DISPOSITION, v);
        }
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    }
    if method == Method::HEAD {
        return out.body(Body::empty()).unwrap_or_else(|_| deny(StatusCode::BAD_GATEWAY));
    }
    // beta.69: Live-tilanne laskee tavut (kotiverkko / internet) ja pitää toiston elossa striimin liikenteestä.
    let koti = crate::modules::kotona_laatuun(&headers, &state.cfg.home_networks);
    let runko = crate::live::laske(&state, claims.s, &claims.i, koti, !on_lataus, resp.bytes_stream());
    out.body(Body::from_stream(runko)).unwrap_or_else(|_| deny(StatusCode::BAD_GATEWAY))
}

/// MicroDVD-tekstitys WebVTT:ksi: Jellyfin antaa tiedoston sellaisenaan (`Stream.sub`),
/// mutta ei osaa muuntaa sitä (`Unsupported format: sub`, Itse ilkimys 29.10.2026).
async fn microdvd_subtitle(
    state: &AppState,
    ctx: &UserCtx,
    item: &str,
    source: &str,
    index: u32,
    fps_milli: u32,
    siirto: Option<i64>,
    method: Method,
) -> Response {
    let url = format!("{}/videos/{item}/{source}/Subtitles/{index}/0/Stream.sub", state.jf.base());
    let resp = match state
        .jf
        .stream_client()
        .get(&url)
        .header("Authorization", auth_header("Media-selain", &ctx.device_id, Some(&ctx.token)))
        .header(header::ACCEPT_ENCODING, "identity")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "tekstitys: Jellyfin ei vastannut");
            return deny(StatusCode::BAD_GATEWAY);
        }
    };
    if !resp.status().is_success() {
        tracing::warn!(tila = resp.status().as_u16(), "tekstitys: MicroDVD-tiedostoa ei saatu");
        return deny(StatusCode::BAD_GATEWAY);
    }
    let Some(raw) = read_limited(resp, crate::microdvd::MAX_BYTES).await else {
        tracing::warn!("tekstitys: MicroDVD-tiedosto liian suuri tai katkesi");
        return deny(StatusCode::BAD_GATEWAY);
    };
    let vtt = crate::microdvd::to_vtt(&crate::microdvd::decode(&raw), fps_milli);
    let vtt = match siirto {
        Some(ms) => crate::tekstisiirto::siirra(&vtt, ms),
        None => vtt,
    };
    vtt_vastaus(vtt, method)
}

fn vtt_vastaus(vtt: String, method: Method) -> Response {
    let mut out = Response::builder().status(StatusCode::OK);
    let h = out.headers_mut().expect("rakentaja on kunnossa");
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/vtt; charset=utf-8"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=3600"));
    cors(h);
    if method == Method::HEAD {
        return out.body(Body::empty()).unwrap_or_else(|_| deny(StatusCode::BAD_GATEWAY));
    }
    out.body(Body::from(vtt)).unwrap_or_else(|_| deny(StatusCode::BAD_GATEWAY))
}

/// 1.6: tekstitys Jellyfinistä kokonaan muistiin ja ajat siirrettynä (`siirto=<ms>`). Vain WebVTT (`Stream.vtt`).
async fn siirretty_tekstitys(state: &AppState, ctx: &UserCtx, url: &str, siirto: i64, method: Method) -> Response {
    let resp = match state
        .jf
        .stream_client()
        .get(url)
        .header("Authorization", auth_header("Media-selain", &ctx.device_id, Some(&ctx.token)))
        .header(header::ACCEPT_ENCODING, "identity")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(virhe = %e, "tekstitys: Jellyfin ei vastannut");
            return deny(StatusCode::BAD_GATEWAY);
        }
    };
    if !resp.status().is_success() {
        let tila = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
        return deny(if tila == StatusCode::NOT_FOUND { tila } else { StatusCode::BAD_GATEWAY });
    }
    let Some(raw) = read_limited(resp, crate::tekstisiirto::MAX_BYTES).await else {
        tracing::warn!("tekstitys: siirrettävä tiedosto liian suuri tai katkesi");
        return deny(StatusCode::BAD_GATEWAY);
    };
    vtt_vastaus(crate::tekstisiirto::siirra(&String::from_utf8_lossy(&raw), siirto), method)
}

/// Suoran lähetyksen läpivienti (Ylen nettilähetys, omat kanavat): lähde allekirjoituksessa, polut
/// sen hakemiston alla. Selain saa kaikki laadut, ääniraidat ja tekstitykset. beta.34: myös
/// uudelleenohjaus ja liittyvät palvelimet (`_/…`), jos [`crate::omat::kohde_sallittu`] sallii.
async fn passthrough(
    state: &AppState,
    claims: &StreamClaims,
    token: &str,
    ext: &str,
    query: Option<&str>,
    method: Method,
    headers: &HeaderMap,
    peer: std::net::IpAddr,
) -> Response {
    let Some(source) = claims.u.as_deref().and_then(|u| crate::livetv::passthrough_source(state, u)) else {
        return deny(StatusCode::FORBIDDEN);
    };
    let Some((channel, path)) = ext.split_once('/') else {
        return deny(StatusCode::NOT_FOUND);
    };
    if normalize_id(channel) != claims.i {
        return deny(StatusCode::NOT_FOUND);
    }
    // 1.11.0: omien kanavien tallennus — ei istuntoa; vain Jellyfin-kontista ja vain kun tallennus on päällä.
    let tallennus = claims.t == Some(true);
    if tallennus {
        if !crate::omat_tallennus::kaytossa(state) || !state.omat_tallennus.jellyfinilta(peer).await {
            tracing::warn!(vertainen = %peer, "läpivienti: tallennuksen osoitetta käytettiin muualta kuin Jellyfinistä");
            return deny(StatusCode::FORBIDDEN);
        }
    } else if authorize(state, claims).await.is_none() {
        return deny(StatusCode::FORBIDDEN);
    }
    let liittyva = path.starts_with("_/");
    let upstream = if liittyva { ext_related(path, query) } else { ext_upstream(&source, path, query) };
    let Some(upstream) = upstream else {
        return deny(StatusCode::NOT_FOUND);
    };
    if liittyva && !crate::omat::kohde_sallittu(state, &source, &upstream) {
        crate::omat::havaittu(state, &source, claims.s, vec![crate::omat::palvelin_of(&upstream)]);
        return deny(StatusCode::FORBIDDEN);
    }
    let playlist = upstream.path().to_ascii_lowercase().ends_with(".m3u8");
    let upstream_method = if method == Method::HEAD { reqwest::Method::HEAD } else { reqwest::Method::GET };
    let (resp, eff) = match hae_ohjauksin(state, &source, upstream.clone(), upstream_method, headers.get(header::RANGE), claims.s).await {
        Ok(x) => x,
        Err(code) => return deny(code),
    };
    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut out = Response::builder().status(status);
    let h = out.headers_mut().expect("rakentaja on kunnossa");
    for name in [header::CONTENT_TYPE, header::CONTENT_RANGE, header::ACCEPT_RANGES] {
        if let Some(v) = resp.headers().get(name.as_str()).and_then(|v| HeaderValue::from_bytes(v.as_bytes()).ok()) {
            h.insert(name, v);
        }
    }
    // beta.34: vastaus tulee Median osoitteesta, joten lähteen sisältötyyppiin ei luoteta
    // (HTML tai skripti ei saa suoritua media.example.org:n nimissä).
    let tyyppi = h.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    if playlist {
        h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/vnd.apple.mpegurl"));
    } else if ["html", "script", "xml", "svg"].iter().any(|x| tyyppi.contains(x)) {
        h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    }
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; sandbox"));
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(if playlist { "no-store" } else { "private, max-age=300" }),
    );
    cors(h);
    if method == Method::HEAD || !status.is_success() {
        return out.body(Body::empty()).unwrap_or_else(|_| deny(StatusCode::BAD_GATEWAY));
    }
    if playlist {
        // Soittolista on pieni (Ylellä ~250 kt neljän tunnin aikasiirrolla): luetaan
        // kokonaan, mutta enintään PLAYLIST_MAX tavua.
        let Some(raw) = read_limited(resp, PLAYLIST_MAX).await else {
            tracing::warn!("läpivienti: soittolista liian suuri tai katkesi");
            return deny(StatusCode::BAD_GATEWAY);
        };
        let Ok(text) = String::from_utf8(raw) else {
            return deny(StatusCode::BAD_GATEWAY);
        };
        // 1.11.0: tallennukseen yksi laatu (paras enintään 1080p).
        let text = if tallennus { crate::omat_tallennus::paras_variantti(&text) } else { text };
        let prefix = format!("/stream/{token}/ext/{channel}/");
        let kaikki = liittyva || eff != upstream;
        let (body, uudet) =
            muunna_soittolista(&text, &eff, &source, &prefix, kaikki, &|t| crate::omat::kohde_sallittu(state, &source, t));
        if !uudet.is_empty() {
            crate::omat::havaittu(state, &source, claims.s, uudet);
        }
        return out.body(Body::from(body)).unwrap_or_else(|_| deny(StatusCode::BAD_GATEWAY));
    }
    if let Some(len) = resp.headers().get(header::CONTENT_LENGTH).and_then(|v| HeaderValue::from_bytes(v.as_bytes()).ok()) {
        h.insert(header::CONTENT_LENGTH, len);
    }
    if tallennus {
        // Tallennus ei ole katselua (ei tilastoja eikä toistotilaa).
        return out.body(Body::from_stream(resp.bytes_stream())).unwrap_or_else(|_| deny(StatusCode::BAD_GATEWAY));
    }
    // beta.69: suoran lähetyksen palat datavirtaan; striimin liikenne pitää kanavan toistona (ei raportteja).
    let koti = crate::modules::kotona_laatuun(headers, &state.cfg.home_networks);
    let runko = crate::live::laske(state, claims.s, &claims.i, koti, true, resp.bytes_stream());
    out.body(Body::from_stream(runko)).unwrap_or_else(|_| deny(StatusCode::BAD_GATEWAY))
}

/// beta.34: haku, joka seuraa enintään kolme uudelleenohjausta sallituille palvelimille
/// (omien kanavien asiakas ei seuraa ohjauksia itse). Palauttaa vastauksen ja lopullisen osoitteen.
async fn hae_ohjauksin(
    state: &AppState,
    source: &url::Url,
    mut url: url::Url,
    method: reqwest::Method,
    range: Option<&HeaderValue>,
    istunto: uuid::Uuid,
) -> Result<(reqwest::Response, url::Url), StatusCode> {
    for _ in 0..=3 {
        let mut req = crate::livetv::http_for(state, &url).request(method.clone(), url.as_str());
        if let Some(r) = range {
            req = req.header(header::RANGE, r);
        }
        let resp = req.send().await.map_err(|e| {
            tracing::warn!(virhe = %e, "läpivienti: lähde ei vastannut");
            StatusCode::BAD_GATEWAY
        })?;
        if !resp.status().is_redirection() {
            let eff = resp.url().clone();
            return Ok((resp, eff));
        }
        let Some(next) = resp.headers().get(header::LOCATION).and_then(|v| v.to_str().ok()).and_then(|l| url.join(l).ok()) else {
            return Err(StatusCode::BAD_GATEWAY);
        };
        if lapi_reitti(source, &next).is_none() {
            tracing::warn!(kohde = %crate::omat::palvelin_of(&next), "läpivienti: ohjauksen kohde ei kelpaa");
            return Err(StatusCode::BAD_GATEWAY);
        }
        if !crate::omat::kohde_sallittu(state, source, &next) {
            crate::omat::havaittu(state, source, istunto, vec![crate::omat::palvelin_of(&next)]);
            return Err(StatusCode::BAD_GATEWAY);
        }
        url = next;
    }
    Err(StatusCode::BAD_GATEWAY)
}

/// Kansikuva televisiolle (vain cast-istunnon osoitteilla; selain käyttää `/img/`).
async fn cast_image(state: &AppState, claims: &StreamClaims, kind: &str) -> Response {
    if claims.c.is_none() || !matches!(kind, "Primary" | "Backdrop" | "Thumb") {
        return deny(StatusCode::NOT_FOUND);
    }
    if authorize(state, claims).await.is_none() {
        return deny(StatusCode::FORBIDDEN);
    }
    let mut r = crate::images::fetch(state, &claims.i, kind, &[("format", "Jpg".into()), ("quality", "85".into()), ("maxWidth", "1280".into())]).await;
    cors(r.headers_mut());
    r
}

#[cfg(test)]
mod tests {
    use super::{allowed_tail, ext_related, ext_upstream, lapi_reitti, muunna_soittolista};

    const ID: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn sallitut_polut() {
        for ok in [
            "master.m3u8",
            "main.m3u8",
            "stream",
            "stream.mkv",
            "hls1/main/0.ts",
            "hls1/main/-1.mp4",
            "0123456789abcdef0123456789abcdef/Subtitles/3/0/Stream.vtt",
            "0123456789abcdef0123456789abcdef/Subtitles/12/Stream.vtt",
            "0123456789abcdef0123456789abcdef/Attachments/4",
            "0123456789abcdef0123456789abcdef/Subtitles/3/0/Stream.ass",
        ] {
            assert_eq!(allowed_tail(&format!("videos/{ID}/{ok}"), ID).map(|(k, _)| k), Some("videos"), "{ok}");
        }
    }

    #[test]
    fn musiikin_polut() {
        let dashed = "01234567-89ab-cdef-0123-456789abcdef";
        for ok in ["stream", "stream.mp3", "stream.flac", "master.m3u8", "hls1/main/3.mp3"] {
            assert_eq!(allowed_tail(&format!("audio/{ID}/{ok}"), ID), Some(("audio", ok)), "{ok}");
            assert_eq!(allowed_tail(&format!("Audio/{dashed}/{ok}"), ID), Some(("audio", ok)), "{ok}");
        }
        for bad in [
            format!("audio/{ID}/{ID}/Subtitles/3/0/Stream.vtt"),
            format!("audio/{ID}/hls/abc/x.ts"),
            format!("audio/{ID}/live.m3u8"),
            format!("audio/{ID}/Lyrics"),
            format!("audio/fedcba9876543210fedcba9876543210/stream.mp3"),
            format!("audios/{ID}/stream.mp3"),
        ] {
            assert!(allowed_tail(&bad, ID).is_none(), "{bad}");
        }
    }

    #[test]
    fn lapivienti_pysyy_lahteen_hakemistossa() {
        let src = url::Url::parse("https://yletv.akamaized.net/hls/live/622365/yletv1fin/playlist.m3u8").unwrap();
        let ok = ext_upstream(&src, "yletv_video720p50/Seg_161443/yletv_video720p50_242165054.ts", None).unwrap();
        assert_eq!(
            ok.as_str(),
            "https://yletv.akamaized.net/hls/live/622365/yletv1fin/yletv_video720p50/Seg_161443/yletv_video720p50_242165054.ts"
        );
        assert!(ext_upstream(&src, "yletv_audio1.m3u8", None).is_some());
        assert!(ext_upstream(&src, "playlist.m3u8", Some("a=1&b=2")).unwrap().as_str().ends_with("?a=1&b=2"));
        for bad in ["../622366/yletv2fin/playlist.m3u8", "a/../../x.ts", "x.php", "/etc/passwd", "a//b.ts", "https:x.ts", "%2e%2e/x.ts"] {
            assert!(ext_upstream(&src, bad, None).is_none(), "{bad}");
        }
        assert!(ext_upstream(&src, "x.ts", Some("a=<script>")).is_none());
        // beta.24: ORF III:n nimeämistapa (`=` polussa).
        let orf = url::Url::parse("https://orf3.mdn.ors.at/orf/orf3/qxa/manifest.m3u8").unwrap();
        assert_eq!(
            ext_upstream(&orf, "orf3-video=496400.m3u8", None).unwrap().as_str(),
            "https://orf3.mdn.ors.at/orf/orf3/qxa/orf3-video=496400.m3u8"
        );
        assert!(ext_upstream(&orf, "orf3-audio_206101_ger=206000-182.aac", None).is_some());
        for bad in ["=/../x.ts", "a=b/../../x.ts", "x=y.php"] {
            assert!(ext_upstream(&orf, bad, None).is_none(), "{bad}");
        }
    }

    #[test]
    fn soittolistan_osoitteet() {
        let src = url::Url::parse("https://yle.example/hls/kanava/playlist.m3u8").unwrap();
        let p = "/stream/T/ext/C/";
        let body = "#EXTM3U\nhttps://yle.example/hls/kanava/a.ts\nb.ts\nhttps://muu.example/c.ts\n../toinen/d.ts\nrtmp://x/y\n";
        let (out, uudet) = muunna_soittolista(body, &src, &src, p, false, &|_| false);
        assert_eq!(
            out,
            "#EXTM3U\n/stream/T/ext/C/a.ts\nb.ts\n/stream/T/ext/C/_/https/muu.example/c.ts\n/stream/T/ext/C/_/https/yle.example/hls/toinen/d.ts\nrtmp://x/y\n"
        );
        assert_eq!(uudet, vec!["muu.example".to_string(), "yle.example".to_string()]);
        // Ohjauksen jälkeen myös suhteelliset (asiakkaan polku ei vastaa lähdettä).
        let (out, _) = muunna_soittolista("b.ts\r\n", &src, &src, p, true, &|_| true);
        assert_eq!(out, "/stream/T/ext/C/b.ts\r\n");
    }

    #[test]
    fn pluton_ohjaus_ja_palat() {
        let src = url::Url::parse("https://jmp2.uk/plu-5ddbf866.m3u8").unwrap();
        let eff = url::Url::parse("https://ipv4.pluto.tv/v2/stitch/hls/channel/5ddbf866/master.m3u8?sid=a-b_c&deviceId=1").unwrap();
        let body = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",URI=\"audio/a.m3u8?x=1\",NAME=\"fi\"\n#EXT-X-STREAM-INF:BANDWIDTH=1\nplaylist.m3u8?sid=a-b_c\n";
        let (out, uudet) = muunna_soittolista(body, &eff, &src, "/s/", true, &|u| u.host_str() == Some("ipv4.pluto.tv"));
        assert_eq!(
            out,
            "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",URI=\"/s/_/https/ipv4.pluto.tv/v2/stitch/hls/channel/5ddbf866/audio/a.m3u8?x=1\",NAME=\"fi\"\n#EXT-X-STREAM-INF:BANDWIDTH=1\n/s/_/https/ipv4.pluto.tv/v2/stitch/hls/channel/5ddbf866/playlist.m3u8?sid=a-b_c\n"
        );
        assert!(uudet.is_empty());
        let pala = url::Url::parse("https://siloh-ns1.plutotv.net/lilo/production/x/1/2/3/4/5/6/seg_00001-abc.ts").unwrap();
        let r = lapi_reitti(&src, &pala).unwrap();
        assert_eq!(r, "_/https/siloh-ns1.plutotv.net/lilo/production/x/1/2/3/4/5/6/seg_00001-abc.ts");
        assert_eq!(ext_related(&r, None).unwrap(), pala);
        let pitka = "a=".to_string() + &"x".repeat(3000);
        assert!(ext_related("_/https/ipv4.pluto.tv/v2/x/playlist.m3u8", Some(&pitka)).is_some());
        assert!(ext_upstream(&src, "plu-5ddbf866.m3u8", Some(&pitka)).is_some());
    }

    #[test]
    fn liittyvan_reitin_rajat() {
        for bad in [
            "_/ftp/x.example/a.ts",
            "_/https/X.example/a.ts",
            "_/https/x.example/../a.ts",
            "_/https/x.example/a/%2e%2e/b.ts",
            "_/https/x.example/a/%00/b.ts",
            "_/https/x.example/a.php",
            "_/https/x.example/a",
            "_/https/x.example/a b.ts",
            "_/https/x.example//a.ts",
            "_/https/user@x.example/a.ts",
            "_/https/x.example:99999999/a.ts",
            "_/https//a.ts",
            "x.example/a.ts",
        ] {
            assert!(ext_related(bad, None).is_none(), "{bad}");
        }
        assert!(ext_related("_/https/x.example/a.ts", Some("a=<b>")).is_none());
        assert!(ext_related("_/http/cdn.testi:9700/cdn/seg0.ts", None).is_some());
        // beta.34.2: Pluton äänipalan polku (sulut, koodattu kauttaviiva, base64-allekirjoitus).
        let aani = url::Url::parse(
            "https://siloh-ns1.plutotv.net/v1/jit/rev(1)/c(ts)/h(default)/stream(a)/schm(aes)/iv(0x1f)/key(hls_300_keyfile_11.key)/p(%2F651_pluto%2Fclip%2Fab%2Fhls)/sign/v1/OSYBuoHT-x_y=/hls_300-00071.ts",
        )
        .unwrap();
        let pluto = url::Url::parse("https://jmp2.uk/plu-1.m3u8").unwrap();
        let r = lapi_reitti(&pluto, &aani).unwrap();
        assert!(r.starts_with("_/https/siloh-ns1.plutotv.net/v1/jit/rev(1)/c(ts)/"));
        assert_eq!(ext_related(&r, None).unwrap(), aani);
        let src = url::Url::parse("https://x.example/live/a.m3u8").unwrap();
        // Lähteen hakemistossa entinen suhteellinen polku.
        assert_eq!(lapi_reitti(&src, &url::Url::parse("https://x.example/live/v/b.ts?t=1").unwrap()).unwrap(), "v/b.ts?t=1");
        assert_eq!(lapi_reitti(&src, &url::Url::parse("https://x.example/live/b.key").unwrap()).unwrap(), "b.key");
        assert!(lapi_reitti(&src, &url::Url::parse("https://x.example/live/b.bin").unwrap()).is_none());
        // AES-128-avain toisella palvelimella (Pluto): URI-attribuutti muutetaan.
        let (out, _) = muunna_soittolista(
            "#EXT-X-KEY:METHOD=AES-128,URI=\"https://k.example/a/k_1.key\",IV=0x1\nseg.ts\n",
            &src,
            &src,
            "/s/",
            false,
            &|_| true,
        );
        assert_eq!(out, "#EXT-X-KEY:METHOD=AES-128,URI=\"/s/_/https/k.example/a/k_1.key\",IV=0x1\nseg.ts\n");
    }

    #[test]
    fn kielletyt_polut() {
        let other = "fedcba9876543210fedcba9876543210";
        for bad in [
            format!("videos/{other}/master.m3u8"),
            format!("videos/{ID}/../../Users"),
            format!("videos/{ID}/hls1/main/../../x.ts"),
            format!("videos/{ID}/Images/Primary"),
            format!("Users/{ID}/master.m3u8"),
            format!("videos/{ID}/master.m3u8/../x"),
            format!("videos/{ID}"),
        ] {
            assert!(allowed_tail(&bad, ID).is_none(), "{bad}");
        }
    }
}
