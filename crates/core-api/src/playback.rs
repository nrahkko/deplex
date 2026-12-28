//! Toistopäätös ja toiston raportointi.
//!
//! Selain kertoo, mitä se osaa toistaa; ydin muodostaa siitä Jellyfinin
//! laiteprofiilin. Jellyfin päättää suoran toiston, uudelleenpaketoinnin tai
//! transkoodauksen, ja ydin antaa selaimelle lyhytikäisen allekirjoitetun
//! osoitteen, joka ei paljasta Jellyfinin tunnistetta.

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    auth::session::Viewer,
    error::{AppError, AppResult},
    media::{call, check_id},
    state::AppState,
};

/// Allekirjoitettu striimiosoite on voimassa kahdeksan tuntia.
const STREAM_TTL_SECS: i64 = 8 * 3600;
const DEFAULT_MAX_BITRATE: i64 = 120_000_000;
/// Suoran toiston (tiedosto sellaisenaan) yläraja, kun laatua ei rajata.
const UNLIMITED_STATIC_BITRATE: i64 = 200_000_000;

/// Kodin ulkopuolelta tulevan toiston oletusraja (beta.14). Mitattu 28.10.2026:
/// Thor (4K HDR, 49 Mbit/s) muunnettiin lähteen nopeuteen 51,7 Mbit/s, ja kodin
/// yhteydestä mahtui ulos enintään 47 Mbit/s, joten toisto pätki. Päätös tehdään
/// palvelimella, joten raja koskee myös TV-sovellusta.
pub const REMOTE_MAX_BITRATE: i64 = 8_000_000;
const P720_MAX_BITRATE: i64 = 4_000_000;
const P480_MAX_BITRATE: i64 = 1_500_000;

/// Toiston laatuvalinta. Selain tallentaa valinnan laitteelle; TV-sovellus ei
/// lähetä sitä, jolloin käytetään automaattista.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Quality {
    /// Kotiverkossa ja meshissä alkuperäinen, muualla 1080p ja 8 Mbit/s.
    #[default]
    Auto,
    Original,
    P1080,
    P720,
    /// 0.43.0: enintään 854×480 ja 1,5 Mbit/s.
    P480,
}

impl Quality {
    pub fn parse(s: Option<&str>) -> Quality {
        match s.map(str::trim) {
            Some("original") => Quality::Original,
            Some("1080p") => Quality::P1080,
            Some("720p") => Quality::P720,
            Some("480p") => Quality::P480,
            _ => Quality::Auto,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Quality::Auto => "auto",
            Quality::Original => "original",
            Quality::P1080 => "1080p",
            Quality::P720 => "720p",
            Quality::P480 => "480p",
        }
    }
}

/// Toistolle sovellettava raja.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limit {
    pub max_bitrate: i64,
    /// Muunnetun kuvan enimmäiskoko (leveys, korkeus). Ei koske kuvaa, joka
    /// kulkee muuntamatta (suora toisto tai uudelleenpaketointi).
    pub max_size: Option<(u32, u32)>,
    /// Suoran toiston yläraja (Jellyfinin `MaxStaticBitrate`).
    pub max_static_bitrate: i64,
    /// Käyttöliittymälle: mikä taso on käytössä (`original`, `1080p`, `720p`, `480p`).
    pub label: &'static str,
}

/// Laatuvalinnasta, sijainnista ja asiakkaan omasta ylärajasta toiston raja.
pub fn limit(q: Quality, at_home: bool, client_max: Option<i64>) -> Limit {
    let (max, size, label) = match q {
        Quality::Original => (DEFAULT_MAX_BITRATE, None, "original"),
        Quality::Auto if at_home => (DEFAULT_MAX_BITRATE, None, "original"),
        Quality::Auto | Quality::P1080 => (REMOTE_MAX_BITRATE, Some((1920, 1080)), "1080p"),
        Quality::P720 => (P720_MAX_BITRATE, Some((1280, 720)), "720p"),
        Quality::P480 => (P480_MAX_BITRATE, Some((854, 480)), "480p"),
    };
    let max_bitrate = client_max.map_or(max, |c| c.min(max)).clamp(500_000, 200_000_000);
    let max_static_bitrate = if size.is_some() || max_bitrate < DEFAULT_MAX_BITRATE { max_bitrate } else { UNLIMITED_STATIC_BITRATE };
    Limit { max_bitrate, max_size: size, max_static_bitrate, label }
}

/// 0.44.0: seuraava pienempi laatutaso hitaalle yhteydelle: ensimmäinen, joka todella vähentää siirrettävää dataa. Esimerkiksi
/// 3 Mbit/s tiedosto ei kevene 1080p- eikä 720p-rajalla. `None` = pienempää ei ole.
pub fn alempi_taso(taso: &str, bittinopeus: Option<i64>) -> Option<&'static str> {
    let alku = match taso {
        "original" => 0,
        "1080p" => 1,
        "720p" => 2,
        _ => return None,
    };
    [Quality::P1080, Quality::P720, Quality::P480][alku..]
        .iter()
        .find(|q| bittinopeus.is_none_or(|b| limit(**q, false, None).max_bitrate < b))
        .map(|q| q.as_str())
}

/// Pakottaako jokin Jellyfinin syy kuvan muuntamisen. Pelkkä säiliö, ääni tai tekstitys ei:
/// silloin Jellyfin kopioi kuvan, ja kokoraja pakottaisi turhan muunnoksen (28.10.2026
/// tuotannossa: Doctor Strange iPhonella `ContainerNotSupported,AudioChannelsNotSupported`,
/// HEVC 6,1 Mbit/s mahtuu rajaan sellaisenaan).
pub fn video_must_transcode(reasons: &[&str]) -> bool {
    reasons.iter().any(|r| {
        r.starts_with("Video")
            || matches!(
                *r,
                "ContainerBitrateExceedsLimit"
                    | "RefFramesNotSupported"
                    | "AnamorphicVideoNotSupported"
                    | "InterlacedVideoNotSupported"
                    | "UnknownVideoStreamInfo"
                    | "DirectPlayError"
            )
    })
}

/// 0.42.3: asettaa muunnososoitteen kyselyparametrin (kirjainkoosta riippumatta), korvaten aiemman arvon.
pub fn aseta_parametri(rest: &str, nimi: &str, arvo: &str) -> String {
    let (polku, kysely) = rest.split_once('?').unwrap_or((rest, ""));
    let mut osat: Vec<String> = kysely
        .split('&')
        .filter(|o| !o.is_empty() && !o.split('=').next().unwrap_or("").eq_ignore_ascii_case(nimi))
        .map(String::from)
        .collect();
    osat.push(format!("{nimi}={arvo}"));
    format!("{polku}?{}", osat.join("&"))
}

/// Muunnososoitteen kyselyparametrin arvo (kirjainkoosta riippumatta).
pub fn parametri(rest: &str, nimi: &str) -> Option<String> {
    let kysely = rest.split_once('?')?.1;
    url::form_urlencoded::parse(kysely.as_bytes()).find(|(k, _)| k.eq_ignore_ascii_case(nimi)).map(|(_, v)| v.into_owned())
}

/// 0.42.3: varmistaa, että muunnoksen osoite pyytää valitun ääniraidan ja kuvaan poltettavan tekstityksen. Jellyfin
/// rakentaa osoitteen itse, kun pyynnössä on lähde (`MediaSourceId`); tämä on varmistus, ettei soi väärä raita.
pub fn varmista_raidat(rest: &str, aani: Option<i64>, poltettava: Option<i64>) -> String {
    let mut out = rest.to_string();
    for (nimi, toivottu) in [("AudioStreamIndex", aani), ("SubtitleStreamIndex", poltettava)] {
        let Some(t) = toivottu.map(|t| t.to_string()) else { continue };
        let nyt = parametri(&out, nimi);
        if nyt.as_deref() != Some(t.as_str()) {
            tracing::warn!(raita = nimi, pyydetty = %t, osoitteessa = ?nyt, "toisto: Jellyfinin muunnososoitteessa eri raita, korjattu");
            out = aseta_parametri(&out, nimi, &t);
            if nimi == "SubtitleStreamIndex" {
                out = aseta_parametri(&out, "SubtitleMethod", "Encode");
            }
        }
    }
    out
}

/// Lisää muunnososoitteeseen kuvan enimmäiskoon, ellei se ole jo mukana.
/// Jellyfin skaalaa kuvan vain, jos osoite sitä pyytää (28.10.2026: 4K-lähde
/// muunnettiin 4K-kokoisena puhelimelle).
pub fn with_max_size(rest: &str, size: (u32, u32)) -> String {
    let lower = rest.to_ascii_lowercase();
    if lower.contains("maxwidth=") || lower.contains("maxheight=") {
        return rest.to_string();
    }
    let sep = if rest.contains('?') { '&' } else { '?' };
    format!("{rest}{sep}MaxWidth={}&MaxHeight={}", size.0, size.1)
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct Caps {
    pub hevc: bool,
    pub av1: bool,
    pub vp9: bool,
    pub mkv: bool,
    pub webm: bool,
    pub ac3: bool,
    pub eac3: bool,
    pub opus: bool,
    pub flac: bool,
    pub hls_native: bool,
    /// 0.21.3: näyttääkö laite HDR10/HLG-kuvan oikein (selain päättelee, kuten jellyfin-web). `None` = laite ei
    /// kerro (TV- ja puhelinsovellukset, vanha selainversio): Jellyfinille ei ilmoiteta kuvan dynamiikka-aluetta,
    /// kuten ennen 0.21.3:a.
    pub hdr: Option<bool>,
    /// Dolby Vision -profiili 5 (pelkkä DV, ei HDR10-pohjaa) ja profiili 8 (HDR10/HLG/SDR-pohja).
    pub dovi5: bool,
    pub dovi8: bool,
    /// 0.22.0: natiivisoitin (työpöytäsovelluksen mpv), joka toistaa minkä tahansa säiliön, koodekin ja tekstityksen
    /// sellaisenaan. Kotona tiedosto toistetaan suoraan; laatu- ja kaistarajat pätevät yhä (kodin ulkopuolella muunnos).
    pub natiivi: bool,
    /// 0.44.0: soitin (Android TV:n Media3) näyttää tiedoston omat kuvatekstitykset (PGS, VobSub, DVB) itse, kun tiedosto
    /// toistetaan suoraan. Muuten ne piirretään palvelimella kuvaan, mikä muuntaa koko videon.
    pub kuvatekstit: bool,
    /// 0.44.0: soitin (Android TV:n Media3) valitsee ääniraidan itse suoraan toistetusta tiedostosta. Muuten muu kuin
    /// tiedoston oletusraita paketoidaan palvelimella uudelleen, jolloin ääni muuttuu stereo-AAC:ksi.
    pub aaniraidat: bool,
}

/// 0.21.3 (palaute 9.12.2026: 61 Gt:n UHD-remux Dolby Vision profiili 7 FEL ei toistunut selaimessa): koodekin
/// sallimat dynamiikka-alueet Jellyfinin `VideoRangeType`-ehtoon, sama logiikka kuin jellyfin-webissä. Kun ehto on
/// mukana, Jellyfin poistaa profiilin 7 parannuskerroksen ja DV-metatiedon kopioidessaan kuvaa (HDR10 säilyy,
/// kuvaa ei koodata uudelleen), ja muuntaa HDR:n SDR:ksi laitteelle, joka ei näytä HDR:ää. Ilman ehtoa Jellyfin
/// oletti kaiken kelpaavan ja lähetti selaimelle DV-kerroksineen kuvan, jota selain ei osannut toistaa.
pub fn range_types(c: &Caps, codec: &str) -> Option<String> {
    let hdr = c.hdr?;
    let mut t = vec!["SDR"];
    if codec == "h264" {
        return Some(t.join("|"));
    }
    if hdr {
        t.extend(["HDR10", "HDR10Plus", "HLG"]);
    }
    if codec != "vp9" {
        if c.dovi5 {
            t.push("DOVI");
        }
        if c.dovi8 {
            t.extend(["DOVIWithHDR10", "DOVIWithHLG", "DOVIWithSDR", "DOVIWithHDR10Plus"]);
        }
    }
    Some(t.join("|"))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields, rename = "PlaybackStartBody"))]
pub struct StartBody {
    #[serde(default)]
    caps: Caps,
    media_source_id: Option<String>,
    audio_index: Option<i32>,
    subtitle_index: Option<i32>,
    start_ticks: Option<i64>,
    max_bitrate: Option<i64>,
    /// `auto` (oletus), `original`, `1080p` tai `720p`.
    quality: Option<String>,
    /// beta.33: laitteen oletuslaatu kotona ja kodin ulkopuolella (Asetukset → Mediasoitin); ydin
    /// valitsee sijainnin mukaan. Soittimessa juuri valittu `quality` menee näiden edelle.
    quality_home: Option<String>,
    quality_away: Option<String>,
    /// 0.41.0: profiili valitsi ääniraidan itse (soittimen valikko tai kohteen sivu). Valinta muistetaan sarjalle
    /// tai elokuvalle; laadun tai tekstityksen vaihdon uusi pyyntö ei merkitse sitä.
    audio_chosen: Option<bool>,
}

#[derive(Serialize, Deserialize)]
pub struct StreamClaims {
    /// istunto
    pub s: Uuid,
    /// profiili
    pub p: Uuid,
    /// Jellyfin-kohde (pienillä kirjaimilla, ilman väliviivoja)
    pub i: String,
    /// vanhenee (unix-aika)
    pub e: i64,
    /// Läpivietävän suoran lähetyksen lähde (vain `ext/`-polut, suora TV).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub u: Option<String>,
    /// Cast-istunto: televisio toistaa osoitetta tämän istunnon ajan riippumatta
    /// siitä, mitä selaimessa tehdään (profiilin vaihto ei katkaise toistoa).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub c: Option<Uuid>,
    /// 0.9.0: yksityinen tila: striimi haetaan profiilin yksityisten kirjastojen käyttäjällä, kun tila on auki.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub y: bool,
    /// 1.11.0: omien kanavien tallennus (Jellyfinin DVR). Ei istuntoa: hyväksytään vain Jellyfin-kontista.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t: Option<bool>,
}

/// Allekirjoituksen lisätiedot: läpivienti tai cast-istunto.
#[derive(Default)]
pub struct StreamExtra {
    pub upstream: Option<String>,
    pub cast: Option<Uuid>,
}

pub fn normalize_id(id: &str) -> String {
    id.replace('-', "").to_ascii_lowercase()
}

/// `/stream/v1.<payload>.<mac>/<polku>`: allekirjoitus on polussa, joten HLS-
/// soittolistojen suhteelliset osoitteet perivät sen ilman evästettä.
pub fn sign_stream(state: &AppState, v: &Viewer, item_id: &str, rest: &str) -> String {
    sign_stream_with(state, v, item_id, rest, StreamExtra::default())
}

pub fn sign_stream_with(state: &AppState, v: &Viewer, item_id: &str, rest: &str, extra: StreamExtra) -> String {
    let claims = StreamClaims {
        s: v.auth.session.id,
        p: v.profile.id,
        i: normalize_id(item_id),
        e: OffsetDateTime::now_utc().unix_timestamp() + STREAM_TTL_SECS,
        u: extra.upstream,
        // beta.23: etätoisto sitoo osoitteen etätoistoon (kuten Chromecastin cast-istunto).
        c: extra.cast.or(v.etatoisto),
        y: v.yksityinen,
        t: None,
    };
    sign_claims(state, &claims, rest)
}

pub fn sign_claims(state: &AppState, claims: &StreamClaims, rest: &str) -> String {
    let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).expect("väitteet ovat JSONia"));
    let mac = URL_SAFE_NO_PAD.encode(state.keys.sign_stream(payload.as_bytes()));
    format!("/stream/v1.{payload}.{mac}/{}", rest.trim_start_matches('/'))
}

pub fn stream_ttl_secs() -> i64 {
    STREAM_TTL_SECS
}

pub fn verify_stream_token(state: &AppState, token: &str) -> Option<StreamClaims> {
    let rest = token.strip_prefix("v1.")?;
    let (payload, mac) = rest.split_once('.')?;
    let mac = URL_SAFE_NO_PAD.decode(mac).ok()?;
    if !state.keys.verify_stream(payload.as_bytes(), &mac) {
        return None;
    }
    let claims: StreamClaims = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).ok()?).ok()?;
    if claims.e < OffsetDateTime::now_utc().unix_timestamp() {
        return None;
    }
    Some(claims)
}

/// Poistaa Jellyfinin tunnisteen kyselyparametreista.
pub fn strip_secrets(query: &str) -> String {
    let pairs = url::form_urlencoded::parse(query.as_bytes()).filter(|(k, _)| {
        let k = k.to_ascii_lowercase();
        !matches!(k.as_str(), "api_key" | "apikey" | "x-emby-token" | "x-mediabrowser-token" | "token")
    });
    url::form_urlencoded::Serializer::new(String::new()).extend_pairs(pairs).finish()
}

/// Jellyfinin osoitteesta (`/videos/<id>/master.m3u8?...` tai `/audio/<id>/stream.mp3?...`)
/// polku kohteen alta. Jellyfin 12 kirjoittaa tunnisteen väliviivallisena GUIDina,
/// aiemmat ilman; molemmat kelpaavat, ja tulos käyttää aina väliviivatonta muotoa.
pub fn rest_after_item(url: &str, item_id: &str) -> Option<String> {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let lower = path.to_ascii_lowercase();
    let (kind, start) = ["videos", "audio"]
        .iter()
        .filter_map(|k| lower.find(&format!("/{k}/")).map(|i| (*k, i + k.len() + 2)))
        .min_by_key(|(_, i)| *i)?;
    let (id_part, tail) = path.get(start..)?.split_once('/')?;
    let id = normalize_id(item_id);
    if normalize_id(id_part) != id || tail.is_empty() {
        return None;
    }
    let query = strip_secrets(query);
    Some(if query.is_empty() { format!("{kind}/{id}/{tail}") } else { format!("{kind}/{id}/{tail}?{query}") })
}

/// Laiteprofiilin rajat ja muunnostavat.
#[derive(Debug, Clone, Copy)]
pub struct ProfileOpts {
    pub max_bitrate: i64,
    pub max_static_bitrate: i64,
    /// HEVC:tä osaava laite saa HEVC-kuvan HLS:ssä muuntamatta (vain uudelleenpaketointi).
    /// Suora TV käyttää yhä pelkkiä H.264-ts-paloja.
    pub hevc_hls: bool,
    /// HEVC-palat fMP4:nä (selain: Safari vaatii fMP4:n HEVC:lle). TV-sovellus saa ts-palat:
    /// Jellyfin kirjoittaa alusta alkavan muunnoksen ensimmäiseen fMP4-palaan negatiivisen
    /// äänen `tfdt`:n (AAC:n alkuviive, `-avoid_negative_ts disabled`), ja Media3 kaatuu siihen
    /// (`Top bit not zero: -2048`, Itse ilkimys Philipsillä 29.10. ja 31.10.2026).
    pub fmp4: bool,
}

/// Äänikoodekit, jotka laite toistaa sellaisenaan (laiteprofiilin suora toisto).
pub fn audio_codecs(c: &Caps) -> Vec<&'static str> {
    let mut audio = vec!["aac", "mp3"];
    if c.opus {
        audio.push("opus");
    }
    if c.flac {
        audio.push("flac");
    }
    if c.ac3 {
        audio.push("ac3");
    }
    if c.eac3 {
        audio.push("eac3");
    }
    audio
}

/// beta.69: soiko raidan koodekki laitteella sellaisenaan (sama lista kuin laiteprofiilissa; WebM:n Vorbis/Opus
/// kuten sen suoran toiston profiilissa). Tuntematon raita tai koodekki = ei tarkisteta (Jellyfin päättää).
pub fn aani_tuettu(c: &Caps, streams: &[Value], index: i64) -> bool {
    let Some(s) = streams.iter().find(|s| s["Type"] == "Audio" && s["Index"].as_i64() == Some(index)) else {
        return true;
    };
    let Some(codec) = s["Codec"].as_str().map(str::to_ascii_lowercase) else {
        return true;
    };
    if c.natiivi {
        return true;
    }
    audio_codecs(c).contains(&codec.as_str()) || (c.webm && matches!(codec.as_str(), "vorbis" | "opus"))
}

/// Suoran TV:n ja vanhojen kutsujen profiili: ts-palat, ei suoran toiston rajaa.
pub fn device_profile(c: &Caps, max_bitrate: i64) -> Value {
    device_profile_with(c, &ProfileOpts { max_bitrate, max_static_bitrate: UNLIMITED_STATIC_BITRATE, hevc_hls: false, fmp4: false })
}

pub fn device_profile_with(c: &Caps, o: &ProfileOpts) -> Value {
    if c.natiivi {
        return natiivi_profiili(o);
    }
    let max_bitrate = o.max_bitrate;
    let mut video = vec!["h264"];
    if c.hevc {
        video.push("hevc");
    }
    if c.av1 {
        video.push("av1");
    }
    if c.vp9 {
        video.push("vp9");
    }
    let v = video.join(",");
    let a = audio_codecs(c).join(",");
    let mut direct = vec![json!({ "Container": "mp4,m4v,mov", "Type": "Video", "VideoCodec": v, "AudioCodec": a })];
    if c.mkv {
        direct.push(json!({ "Container": "mkv", "Type": "Video", "VideoCodec": v, "AudioCodec": a }));
    }
    if c.webm {
        direct.push(json!({ "Container": "webm", "Type": "Video", "VideoCodec": "vp8,vp9,av1", "AudioCodec": "vorbis,opus" }));
    }
    // Musiikki: mitä selain toistaa sellaisenaan. Muut (esim. ALAC, WMA) muunnetaan mp3:ksi.
    direct.push(json!({ "Container": "mp3", "Type": "Audio", "AudioCodec": "mp3" }));
    direct.push(json!({ "Container": "aac,m4a,m4b,mp4,mov", "Type": "Audio", "AudioCodec": "aac" }));
    direct.push(json!({ "Container": "wav", "Type": "Audio" }));
    if c.flac {
        direct.push(json!({ "Container": "flac", "Type": "Audio", "AudioCodec": "flac" }));
    }
    if c.opus {
        direct.push(json!({ "Container": "ogg,oga,opus,webm,webma", "Type": "Audio", "AudioCodec": "opus,vorbis" }));
    }
    // 0.17.0: ASS/SSA ulkoisena, ei poltettuna. Poltto pakotti koko videon muunnoksen (4K HEVC + animen ASS-
    // tekstitys jumitti, palaute 6.12.2026). Selain piirtää ASS:n itse (JASSUB), muut saavat WebVTT-muunnoksen.
    let subtitle_profiles = json!([
        { "Format": "ass", "Method": "External" },
        { "Format": "ssa", "Method": "External" },
        { "Format": "vtt", "Method": "External" },
        { "Format": "pgssub", "Method": "Encode" },
        { "Format": "pgs", "Method": "Encode" },
        { "Format": "dvdsub", "Method": "Encode" },
        { "Format": "dvbsub", "Method": "Encode" },
        { "Format": "vobsub", "Method": "Encode" },
        { "Format": "sub", "Method": "Encode" }
    ]);
    // Jellyfin käyttää ensimmäistä sopivaa videon muunnosprofiilia. HEVC:tä osaavalle
    // laitteelle fMP4-palat: HEVC-kuva saa kulkea muuntamatta (Doctor Strange 6,1 Mbit/s
    // muunnettiin 28.10.2026 turhaan H.264:ksi 12,1 Mbit/s:iin). Muunnettaessa kohde on
    // H.264 (h264 ensin; palvelin ei koodaa HEVC:tä, AllowHevcEncoding = false).
    let mut transcoding = Vec::new();
    if o.hevc_hls && c.hevc {
        transcoding.push(json!({
            "Container": if o.fmp4 { "mp4" } else { "ts" }, "Type": "Video", "VideoCodec": "h264,hevc", "AudioCodec": "aac",
            "Protocol": "hls", "Context": "Streaming", "MaxAudioChannels": "2",
            "MinSegments": 1, "BreakOnNonKeyFrames": true
        }));
    }
    transcoding.push(json!({
        "Container": "ts", "Type": "Video", "VideoCodec": "h264", "AudioCodec": "aac",
        "Protocol": "hls", "Context": "Streaming", "MaxAudioChannels": "2",
        "MinSegments": 1, "BreakOnNonKeyFrames": true
    }));
    transcoding.push(json!({ "Container": "mp3", "Type": "Audio", "AudioCodec": "mp3", "Protocol": "http", "Context": "Streaming", "MaxAudioChannels": "2" }));
    let mut p = json!({
        "Name": "Deplex selain",
        "MaxStreamingBitrate": max_bitrate,
        "MaxStaticBitrate": o.max_static_bitrate,
        "MusicStreamingTranscodingBitrate": 384_000,
        "DirectPlayProfiles": direct,
        "TranscodingProfiles": transcoding,
        "ContainerProfiles": [],
        "CodecProfiles": [
            {
                "Type": "Video", "Codec": "h264",
                "Conditions": [
                    { "Condition": "EqualsAny", "Property": "VideoProfile", "Value": "high|main|baseline|constrained baseline", "IsRequired": false },
                    { "Condition": "LessThanEqual", "Property": "VideoLevel", "Value": "52", "IsRequired": false },
                    { "Condition": "LessThanEqual", "Property": "VideoBitDepth", "Value": "8", "IsRequired": false }
                ]
            },
            {
                "Type": "Video", "Codec": "hevc",
                "Conditions": [
                    { "Condition": "EqualsAny", "Property": "VideoProfile", "Value": "main|main 10", "IsRequired": false }
                ]
            }
        ],
        "SubtitleProfiles": subtitle_profiles
    });
    // 0.21.3: dynamiikka-alue, kun laite kertoo HDR-kykynsä (selain). AV1 ja VP9 saavat oman profiilinsa vain tätä varten.
    if c.hdr.is_some() {
        let profiles = p["CodecProfiles"].as_array_mut().expect("CodecProfiles");
        for prof in profiles.iter_mut() {
            let codec = prof["Codec"].as_str().unwrap_or("").to_string();
            if let (Some(conds), Some(r)) = (prof["Conditions"].as_array_mut(), range_types(c, &codec)) {
                conds.push(json!({ "Condition": "EqualsAny", "Property": "VideoRangeType", "Value": r, "IsRequired": false }));
            }
        }
        for codec in ["av1", "vp9"] {
            if let Some(r) = range_types(c, codec) {
                profiles.push(json!({ "Type": "Video", "Codec": codec, "Conditions": [
                    { "Condition": "EqualsAny", "Property": "VideoRangeType", "Value": r, "IsRequired": false }
                ] }));
            }
        }
    }
    p
}

/// 0.22.0: natiivisoittimen (mpv) profiili: kaikki säiliöt, koodekit ja tekstitykset suoraan, ei dynamiikka-alueen
/// rajausta (mpv sävyttää HDR:n ja Dolby Visionin itse). Muunnos (kodin ulkopuolella tai kaistaraja) on H.264/AAC
/// HLS:nä kuten selaimella; tekstitykset kulkevat silloin erillisinä.
fn natiivi_profiili(o: &ProfileOpts) -> Value {
    let mut subs = Vec::new();
    for f in ["ass", "ssa", "subrip", "srt", "vtt", "webvtt", "mov_text", "pgssub", "pgs", "dvdsub", "dvbsub", "vobsub", "sub", "smi", "ttml"] {
        subs.push(json!({ "Format": f, "Method": "Embed" }));
        subs.push(json!({ "Format": f, "Method": "External" }));
    }
    json!({
        "Name": "Deplex natiivi",
        "MaxStreamingBitrate": o.max_bitrate,
        "MaxStaticBitrate": o.max_static_bitrate,
        "MusicStreamingTranscodingBitrate": 384_000,
        "DirectPlayProfiles": [ { "Type": "Video" }, { "Type": "Audio" } ],
        "TranscodingProfiles": [
            { "Container": "ts", "Type": "Video", "VideoCodec": "h264", "AudioCodec": "aac", "Protocol": "hls",
              "Context": "Streaming", "MaxAudioChannels": "6", "MinSegments": 1, "BreakOnNonKeyFrames": true },
            { "Container": "mp3", "Type": "Audio", "AudioCodec": "mp3", "Protocol": "http", "Context": "Streaming", "MaxAudioChannels": "2" }
        ],
        "ContainerProfiles": [],
        "CodecProfiles": [],
        "SubtitleProfiles": subs
    })
}

/// beta.43.3: ääniraidan laji raidan otsikosta. Jellyfin ei välitä MKV:n `visual_impaired`/`commentary`-lippuja,
/// mutta julkaisut nimeävät raidat ("Descriptive", "Audio Description", "Commentary"; suomeksi "kuvailutulkkaus").
/// `main` = tavallinen ääniraita.
pub fn audio_kind(s: &Value) -> &'static str {
    let t = format!("{} {}", s["Title"].as_str().unwrap_or(""), s["DisplayTitle"].as_str().unwrap_or("")).to_lowercase();
    let words: Vec<&str> = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    const DESC: [&str; 9] = ["descriptive", "described", "kuvailutulkkaus", "kuvailutulkattu", "syntolkning", "synstolkning", "audiodeskription", "audiodescription", "audiodescripción"];
    if words.iter().any(|w| DESC.contains(w))
        || t.contains("audio description")
        || t.contains("audio-description")
        || t.contains("hörfilm")
        // "AD" vain raidan omassa otsikossa ("English AD"), ei Jellyfinin koostamassa nimessä.
        || s["Title"].as_str().is_some_and(|x| x.split(|c: char| !c.is_alphanumeric()).any(|w| w == "AD"))
    {
        return "descriptive";
    }
    if words.iter().any(|w| matches!(*w, "commentary" | "kommentaari" | "kommentaariraita" | "kommentar" | "commentaire" | "comentario")) {
        return "commentary";
    }
    "main"
}

/// beta.43.3: oletusraidaksi ei valita kuvailutulkkausta eikä kommenttiraitaa, jos samalla kielellä on tavallinen
/// raita. `base` = Jellyfinin tai tiedoston oletus. Palauttaa valittavan raidan indeksin.
pub fn better_default(audio: &[&Value], base: Option<i64>) -> Option<i64> {
    let b = audio.iter().find(|s| s["Index"].as_i64() == base).or(audio.first())?;
    if audio_kind(b) == "main" {
        return b["Index"].as_i64();
    }
    let lang = b["Language"].as_str();
    audio
        .iter()
        .find(|s| audio_kind(s) == "main" && s["Language"].as_str() == lang)
        .or_else(|| if lang.is_none() { audio.iter().find(|s| audio_kind(s) == "main") } else { None })
        .and_then(|s| s["Index"].as_i64())
        .or_else(|| b["Index"].as_i64())
}

/// beta.43.4: kielikoodien vertailu. Jellyfin antaa yleensä ISO 639-2/T -koodin (`fin`), mutta tiedostoissa on myös
/// kaksikirjaimisia (`fi`) ja bibliografisia (`ger`, `fre`, `chi`, `dut`) koodeja.
pub fn kielikoodi(l: &str) -> String {
    let l = l.trim().to_ascii_lowercase();
    let t = match l.as_str() {
        "fi" => "fin",
        "se" => "sme",
        "sv" => "swe",
        "no" | "nb" | "nob" | "nn" | "nno" => "nor",
        "da" => "dan",
        "is" | "ice" => "isl",
        "en" => "eng",
        "de" | "ger" => "deu",
        "fr" | "fre" => "fra",
        "es" => "spa",
        "it" => "ita",
        "pt" => "por",
        "ru" => "rus",
        "pl" => "pol",
        "et" => "est",
        "nl" | "dut" => "nld",
        "ja" => "jpn",
        "ko" => "kor",
        "zh" | "chi" | "cmn" => "zho",
        "hi" => "hin",
        "th" => "tha",
        "tr" => "tur",
        "ar" => "ara",
        _ => return l,
    };
    t.to_string()
}

pub fn sama_kieli(a: &str, b: &str) -> bool {
    kielikoodi(a) == kielikoodi(b)
}

/// beta.43.4: ensimmäinen tavallinen raita kielijärjestyksessä; ei osumaa → `better_default` (tiedoston oletus,
/// kuvailutulkkaus ohitetaan saman kielen tavallisen raidan hyväksi).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AaniValinta {
    audio_index: i32,
}

/// 0.41.0: `PUT /api/items/{id}/aanivalinta` — sovelluksen ikkunatoisto (mpv) vaihtaa raitaa itse, joten valinta kerrotaan
/// erikseen. Muistetaan kuten soittimen valikosta valittu raita (sarjalle tai elokuvalle).
pub async fn muista_aanivalinta(State(state): State<AppState>, v: Viewer, Path(id): Path<String>, Json(b): Json<AaniValinta>) -> AppResult<axum::http::StatusCode> {
    check_id(&id)?;
    // Lista `ids`-rajauksella: tuo raidat `fields`-kentällä samalla tavalla Jellyfinin eri versioissa.
    let q = [("userId", v.jf.user_id.clone()), ("ids", id.clone()), ("fields", "MediaStreams".to_string())];
    let lista = call(&state, &v, Method::GET, "/Items", &q, None).await?;
    let Some(item) = lista["Items"].as_array().and_then(|a| a.first()).cloned() else {
        return Err(AppError::NotFound);
    };
    let virrat = item["MediaStreams"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let Some(s) = virrat.iter().find(|s| s["Type"] == "Audio" && s["Index"].as_i64() == Some(i64::from(b.audio_index))) else {
        return Err(AppError::BadRequest("kohteella ei ole tätä ääniraitaa".into()));
    };
    let kohde = item.get("SeriesId").and_then(Value::as_str).map(normalize_id).unwrap_or_else(|| normalize_id(&id));
    muista_aani(&state, v.profile.id, &kohde, s).await;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

/// 0.41.0: tallentaa profiilin valitseman ääniraidan sarjalle tai kohteelle (kieli ja laji; kieletön raita numerona).
async fn muista_aani(state: &AppState, profiili: uuid::Uuid, kohde: &str, s: &Value) {
    let kieli = s["Language"].as_str().map(str::to_ascii_lowercase).filter(|l| !l.is_empty() && l != "und");
    let raita = if kieli.is_none() { s["Index"].as_i64().map(|i| i as i32) } else { None };
    let r = sqlx::query(
        "insert into aanivalinta (profile_id, kohde, kieli, laji, raita) values ($1, $2, $3, $4, $5)
         on conflict (profile_id, kohde) do update set kieli = excluded.kieli, laji = excluded.laji, raita = excluded.raita, paivitetty = now()",
    )
    .bind(profiili)
    .bind(kohde)
    .bind(&kieli)
    .bind(audio_kind(s))
    .bind(raita)
    .execute(&state.db)
    .await;
    if let Err(e) = r {
        tracing::warn!(virhe = %e, "ääniraidan valintaa ei tallennettu");
    }
}

/// Muistettu ääniraita tästä tiedostosta: sama kieli ja laji, muuten sama kieli; kieletön valinta raidan numerolla.
async fn muistettu_aani(state: &AppState, profiili: uuid::Uuid, kohde: &str, audio: &[&Value]) -> Option<i64> {
    let (kieli, laji, raita): (Option<String>, String, Option<i32>) =
        sqlx::query_as("select kieli, laji, raita from aanivalinta where profile_id = $1 and kohde = $2")
            .bind(profiili)
            .bind(kohde)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()?;
    valitse_muistettu(audio, kieli.as_deref(), &laji, raita)
}

pub fn valitse_muistettu(audio: &[&Value], kieli: Option<&str>, laji: &str, raita: Option<i32>) -> Option<i64> {
    match kieli {
        Some(k) => {
            let kielella = |s: &&&Value| s["Language"].as_str().is_some_and(|l| sama_kieli(k, l));
            audio
                .iter()
                .find(|s| kielella(s) && audio_kind(s) == laji)
                .or_else(|| audio.iter().find(|s| kielella(s) && audio_kind(s) == "main"))
                .or_else(|| audio.iter().find(kielella))
                .and_then(|s| s["Index"].as_i64())
        }
        None => raita.map(i64::from).filter(|r| audio.iter().any(|s| s["Index"].as_i64() == Some(*r))),
    }
}

pub fn valitse_raita(audio: &[&Value], kielet: &[String], file_default: Option<i64>) -> Option<i64> {
    for k in kielet {
        let osuma = audio.iter().find(|s| audio_kind(s) == "main" && s["Language"].as_str().is_some_and(|l| sama_kieli(k, l)));
        if let Some(s) = osuma {
            return s["Index"].as_i64();
        }
    }
    better_default(audio, file_default)
}

/// 0.44.0: tiedoston oma kuvatekstitys, jonka Jellyfin muuten piirtäisi kuvaan (ei erillinen tiedosto).
pub fn tiedoston_kuvateksti(src: &Value, index: i64) -> bool {
    src["MediaStreams"].as_array().is_some_and(|l| l.iter().any(|s| s["Index"].as_i64() == Some(index) && kuvateksti_tiedostossa(s)))
}

fn kuvateksti_tiedostossa(s: &Value) -> bool {
    s["Type"] == "Subtitle"
        && s["IsExternal"] != true
        && s["DeliveryMethod"] == "Encode"
        && s["Codec"].as_str().is_some_and(|c| matches!(subtitle_format(&c.to_ascii_lowercase()), "pgs" | "vobsub" | "dvb"))
}

/// Raidat soittimelle. `upotetut`: soitin näyttää tiedoston omat kuvatekstitykset itse (`kind: "embed"`, ei osoitetta).
pub fn tracks(src: &Value, state: &AppState, v: &Viewer, item_id: &str, upotetut: bool) -> (Vec<Value>, Vec<Value>) {
    let streams = src.get("MediaStreams").and_then(Value::as_array).cloned().unwrap_or_default();
    let audio = streams
        .iter()
        .filter(|s| s["Type"] == "Audio")
        .map(|s| {
            json!({
                "index": s.get("Index"),
                "language": s.get("Language"),
                "title": s.get("DisplayTitle"),
                "codec": s.get("Codec"),
                "channels": s.get("Channels"),
                "isDefault": s.get("IsDefault"),
                "kind": audio_kind(s),
            })
        })
        .collect();
    let fps = crate::microdvd::video_fps_milli(&streams);
    let subtitles = streams
        .iter()
        .filter(|s| s["Type"] == "Subtitle")
        .filter_map(|s| {
            let method = s["DeliveryMethod"].as_str().unwrap_or("");
            let codec = s["Codec"].as_str().unwrap_or("").to_ascii_lowercase();
            let mut ass_url = Value::Null;
            let (kind, url) = match method {
                "External" => {
                    let rest = subtitle_rest(s, item_id, fps)?;
                    // 0.17.0: ASS/SSA: `url` on Jellyfinin WebVTT-muunnos (sovellukset ja varapiirto), `assUrl`
                    // alkuperäinen, jonka selain piirtää tyyleineen ja sijainteineen.
                    match ass_vtt_rest(&rest, &codec) {
                        Some(vtt) => {
                            ass_url = json!(sign_stream(state, v, item_id, &rest));
                            ("text", json!(sign_stream(state, v, item_id, &vtt)))
                        }
                        None => ("text", json!(sign_stream(state, v, item_id, &rest))),
                    }
                }
                "Encode" if upotetut && kuvateksti_tiedostossa(s) => ("embed", Value::Null),
                "Encode" => ("burn", Value::Null),
                _ => return None,
            };
            Some(json!({
                "index": s.get("Index"),
                "language": s.get("Language"),
                "title": s.get("DisplayTitle"),
                // 0.17.0: raidan oma nimi ("Signs", "Full Subtitle") ja muoto valikkoon (palaute 6.12.2026).
                "name": s.get("Title"),
                "format": if codec.is_empty() { Value::Null } else { json!(subtitle_format(&codec)) },
                "isDefault": s.get("IsDefault"),
                "isForced": s.get("IsForced"),
                "isExternal": s.get("IsExternal"),
                "isHearingImpaired": s.get("IsHearingImpaired"),
                "kind": kind,
                "url": url,
                "assUrl": ass_url,
            }))
        })
        .collect();
    (audio, subtitles)
}

/// 0.42.3 (Median 1.16.3:sta): valittu tekstitys mpv:n raitanumeroksi. mpv numeroi tiedoston omat tekstitykset
/// järjestyksessä 1, 2, … ja erikseen annetut tiedostot (`--sub-file`) niiden perään (työpöytäsovellus antaa ne
/// `subtitles`-listan järjestyksessä). Muunnetussa striimissä (`suora` = false) tiedoston omia tekstityksiä ei ole.
/// -1 ja kuvaan poltettu → "no". Ei valintaa tai tuntematon raita → null (mpv:n oma valinta).
fn mpv_tekstitys(src: &Value, subtitles: &[Value], valittu: Option<i64>, suora: bool) -> Value {
    let Some(v) = valittu else { return Value::Null };
    if v < 0 || subtitles.iter().any(|s| s["kind"] == "burn" && s["index"].as_i64() == Some(v)) {
        return json!("no");
    }
    let ulkoiset: Vec<i64> = subtitles.iter().filter(|s| s["kind"] == "text" && s["url"].is_string()).filter_map(|s| s["index"].as_i64()).collect();
    let mut omat: Vec<i64> = src["MediaStreams"]
        .as_array()
        .map(|a| a.iter().filter(|s| suora && s["Type"] == "Subtitle" && s["IsExternal"] != true).filter_map(|s| s["Index"].as_i64()).collect())
        .unwrap_or_default();
    omat.sort_unstable();
    if let Some(p) = ulkoiset.iter().position(|&i| i == v) {
        return json!(omat.len() + p + 1);
    }
    omat.iter().position(|&i| i == v).map_or(Value::Null, |p| json!(p + 1))
}

/// 0.17.0: ASS/SSA-raidan WebVTT-muunnoksen polku (`…/Stream.ass` → `…/Stream.vtt`); muille `None`.
pub fn ass_vtt_rest(rest: &str, codec: &str) -> Option<String> {
    if !matches!(codec, "ass" | "ssa") {
        return None;
    }
    let (path, query) = rest.split_once('?').map_or((rest, None), |(p, q)| (p, Some(q)));
    let dot = path.rfind('.')?;
    if !path[dot + 1..].eq_ignore_ascii_case("ass") && !path[dot + 1..].eq_ignore_ascii_case("ssa") {
        return None;
    }
    let vtt = format!("{}.vtt", &path[..dot]);
    Some(match query {
        Some(q) => format!("{vtt}?{q}"),
        None => vtt,
    })
}

/// 0.17.0: tekstitysmuodon lyhyt nimi valikkoon (Jellyfinin koodekki → tuttu nimi).
pub fn subtitle_format(codec: &str) -> &str {
    match codec {
        "subrip" => "srt",
        "webvtt" => "vtt",
        "pgssub" | "hdmv_pgs_subtitle" => "pgs",
        "dvd_subtitle" | "dvdsub" => "vobsub",
        "dvb_subtitle" | "dvbsub" => "dvb",
        "mov_text" => "tx3g",
        c => c,
    }
}

/// 0.17.0: kohteen fonttiliitteet (MKV:n upotetut fontit) selaimen ASS-piirrolle allekirjoitettuina osoitteina.
pub fn font_urls(src: &Value, state: &AppState, v: &Viewer, item_id: &str) -> Vec<Value> {
    let Some(list) = src.get("MediaAttachments").and_then(Value::as_array) else { return Vec::new() };
    list.iter()
        .filter(|a| {
            let mime = a["MimeType"].as_str().unwrap_or("").to_ascii_lowercase();
            let name = a["FileName"].as_str().unwrap_or("").to_ascii_lowercase();
            mime.contains("font") || [".ttf", ".otf", ".ttc", ".woff", ".woff2"].iter().any(|e| name.ends_with(e))
        })
        .filter_map(|a| rest_after_item(a["DeliveryUrl"].as_str()?, item_id))
        .take(64)
        .map(|rest| json!(sign_stream(state, v, item_id, &rest)))
        .collect()
}

/// Ulkoisen tekstityksen osoite kohteen jälkeen. MicroDVD (`.sub`) ohjataan ytimen
/// omaan muunnokseen, koska Jellyfin ei osaa muuntaa sitä WebVTT:ksi.
pub fn subtitle_rest(s: &Value, item_id: &str, fps_milli: u32) -> Option<String> {
    let rest = rest_after_item(s["DeliveryUrl"].as_str()?, item_id)?;
    if crate::microdvd::is_microdvd(s["Codec"].as_str().unwrap_or("")) {
        return crate::microdvd::delivery_rest(&rest, fps_milli);
    }
    Some(rest)
}

pub async fn start(
    State(state): State<AppState>,
    v: Viewer,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(b): Json<StartBody>,
) -> AppResult<Json<Value>> {
    check_id(&id)?;
    let at_home = crate::modules::kotona_laatuun(&headers, &state.cfg.home_networks);
    // Soittimessa tällä kertaa valittu laatu ensin, sitten laitteen oletus sijainnin mukaan (beta.33).
    let quality = Quality::parse(b.quality.as_deref().or(if at_home { b.quality_home.as_deref() } else { b.quality_away.as_deref() }));
    let lim = limit(quality, at_home, b.max_bitrate);
    let max_bitrate = lim.max_bitrate;
    let opts = ProfileOpts { max_bitrate, max_static_bitrate: lim.max_static_bitrate, hevc_hls: true, fmp4: !v.auth.is_device() };
    let mut body = json!({
        "UserId": v.jf.user_id,
        "DeviceProfile": device_profile_with(&b.caps, &opts),
        "MaxStreamingBitrate": max_bitrate,
        "StartTimeTicks": b.start_ticks.unwrap_or(0).max(0),
        "EnableDirectPlay": true,
        "EnableDirectStream": true,
        "EnableTranscoding": true,
        "AllowVideoStreamCopy": true,
        "AllowAudioStreamCopy": true,
        "AutoOpenLiveStream": true,
        "AlwaysBurnInSubtitleWhenTranscoding": false,
    });
    if let Some(ms) = &b.media_source_id {
        check_id(ms)?;
        body["MediaSourceId"] = json!(ms);
    }
    if let Some(a) = b.audio_index {
        body["AudioStreamIndex"] = json!(a);
    }
    if let Some(s) = b.subtitle_index {
        body["SubtitleStreamIndex"] = json!(s);
    }
    let q = [("userId", v.jf.user_id.clone())];
    // Kohteen tyyppi ratkaisee osoitteen: Jellyfin tarjoaa musiikin polusta /Audio, videot /Videos.
    let item_path = format!("/Items/{id}");
    let info_path = format!("/Items/{id}/PlaybackInfo");
    let (item, first) = tokio::join!(
        call(&state, &v, Method::GET, &item_path, &q, None),
        call(&state, &v, Method::POST, &info_path, &q, Some(&body)),
    );
    let item = item?;
    let is_audio = item.get("MediaType").and_then(Value::as_str) == Some("Audio");
    let first = first?;
    // 0.41.0: muistettu ääniraita koskee koko sarjaa (jaksot) tai kohdetta itseään.
    let muisti_kohde = item.get("SeriesId").and_then(Value::as_str).map(normalize_id).unwrap_or_else(|| normalize_id(&id));

    // beta.33: profiilin ääniraidan kieli (Asetukset → Mediasoitin). Jellyfin valitsee oletusraidan
    // asetuksen mukaan, mutta suoraan toistettava tiedosto soi omalla oletusraidallaan: jos ne eroavat,
    // pyydetään valittu raita uudelleenpaketoituna (verkko ja TV).
    // beta.43.3–43.4: ydin valitsee ääniraidan profiilin kielijärjestyksen mukaan (oletus suomi → englanti),
    // tavallinen raita ennen kuvailutulkkausta ja kommenttiraitaa; muuten tiedoston oletus.
    let src0 = &first["MediaSources"][0];
    let streams0 = src0["MediaStreams"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let audio0: Vec<&Value> = streams0.iter().filter(|s| s["Type"] == "Audio").collect();
    let file_default = audio0.iter().find(|s| s["IsDefault"] == true).or(audio0.first()).and_then(|s| s["Index"].as_i64());
    let jf_default = src0["DefaultAudioStreamIndex"].as_i64().or(file_default);
    let mut pref_audio: Option<i64> = None;
    let mut audio_notice = Value::Null;
    if b.audio_chosen == Some(true)
        && !is_audio
        && let Some(s) = b.audio_index.and_then(|a| audio0.iter().find(|s| s["Index"].as_i64() == Some(i64::from(a))))
    {
        muista_aani(&state, v.profile.id, &muisti_kohde, s).await;
    }
    if b.audio_index.is_none() && !is_audio && !audio0.is_empty() {
        let muistettu = muistettu_aani(&state, v.profile.id, &muisti_kohde, &audio0).await;
        let kielet = if muistettu.is_some() { Vec::new() } else { crate::asetukset::lue(&state.db, v.profile.id).await.aanikielet() };
        let pick = muistettu.or_else(|| valitse_raita(&audio0, &kielet, file_default));
        // Raita pyydetään erikseen, jos se eroaa tiedoston tai Jellyfinin oletuksesta.
        pref_audio = pick.filter(|p| Some(*p) != file_default || Some(*p) != jf_default);
        // Ei yhtään toivottua kieltä: soitin kertoo kielen ja tarjoaa tekstityshakua (päätös 7.11.2026, B1).
        let lang = pick.and_then(|p| audio0.iter().find(|s| s["Index"].as_i64() == Some(p))).and_then(|s| s["Language"].as_str());
        if !kielet.is_empty() && !kielet.iter().any(|k| lang.is_some_and(|l| sama_kieli(k, l))) {
            audio_notice = json!({ "language": lang, "wanted": kielet });
        }
    }
    let only_descriptive = !audio0.is_empty() && audio0.iter().all(|s| audio_kind(s) != "main") && audio0.iter().any(|s| audio_kind(s) == "descriptive");
    if let Some(a) = pref_audio {
        body["AudioStreamIndex"] = json!(a);
    }
    // Selain ei osaa vaihtaa suoraan toistetun tiedoston ääniraitaa eikä polttaa
    // kuvatekstitystä: silloin pyydetään uusi päätös ilman suoraa toistoa.
    // 0.41.0: verrataan tiedoston omaan oletusraitaan, jota suoraan toistettu tiedosto soittaa.
    let toivottu_aani = if is_audio { None } else { b.audio_index.map(i64::from).or(pref_audio) };
    let wants_other_audio = toivottu_aani.is_some_and(|a| Some(a) != file_default);
    let poltetaan = |i: i64| streams0.iter().any(|s| s["Type"] == "Subtitle" && s["Index"].as_i64() == Some(i) && s["DeliveryMethod"] == "Encode");
    let toivottu_teksti = b.subtitle_index.map(i64::from);
    let poltettavissa = toivottu_teksti.is_some_and(poltetaan);
    let direct = src0["SupportsDirectPlay"] == true;
    // beta.69 (vikailmoitus 93a14056, Siilo K3J5 30.11.2026): Jellyfin 12.4 lupaa suoran toiston ja
    // uudelleenpaketoinnin tiedostolle, jota käyttäjä ei ole vielä katsonut, vaikka soivan raidan koodekki
    // (E-AC-3) ei ole laiteprofiilissa: kuva näkyi, ääntä ei kuulunut, ja seuraava jakso alkoi aina äänettömänä.
    // Mitattu 1.12.2026 Jellyfinistä: katsomattomat jaksot SupportsDirectPlay true (myös raita nimettynä), katsotut
    // AudioCodecNotSupported. Ydin tarkistaa soivan raidan itse; jos laite ei osaa sitä, suora toisto ja
    // uudelleenpaketointi kielletään, jolloin Jellyfin muuntaa äänen ja kopioi kuvan.
    let soiva = if is_audio { None } else { toivottu_aani.or(file_default) };
    let aani_ok = soiva.is_none_or(|i| aani_tuettu(&b.caps, streams0, i));
    let aani_muunnettava = !aani_ok && (direct || src0["SupportsDirectStream"] == true);
    if aani_muunnettava {
        tracing::info!(kohde = %id, raita = ?soiva, "toisto: Jellyfin lupasi suoran toiston äänelle, jota laite ei osaa; pyydetään muunnos");
    }
    // 0.44.0: soitin näyttää tiedoston oman kuvatekstityksen itse (`kuvatekstit`). Jellyfin kieltää suoran toiston, kun
    // sellainen on päällä, joten kysytään ilman tekstitystä, kelpaako tiedosto muuten sellaisenaan. Ellei kelpaa,
    // tekstitys piirretään kuvaan kuten ennen.
    let kuvateksti = if b.caps.kuvatekstit && !is_audio {
        toivottu_teksti.or_else(|| src0["DefaultSubtitleStreamIndex"].as_i64()).filter(|t| tiedoston_kuvateksti(src0, *t))
    } else {
        None
    };
    let mut oma_kuvateksti = kuvateksti.filter(|_| direct);
    let mut suoraan = None;
    if let (Some(_), Some(lahde)) = (kuvateksti, src0["Id"].as_str())
        && !direct
        && aani_ok
        && (!wants_other_audio || b.caps.aaniraidat)
    {
        let mut ilman = body.clone();
        ilman["MediaSourceId"] = json!(lahde);
        ilman["SubtitleStreamIndex"] = json!(-1);
        let r = call(&state, &v, Method::POST, &info_path, &q, Some(&ilman)).await?;
        if r["MediaSources"][0]["SupportsDirectPlay"] == true {
            oma_kuvateksti = kuvateksti;
            suoraan = Some(r);
        }
    }
    let wants_burn = poltettavissa && oma_kuvateksti.is_none();
    // Muunnoksen osoite rakennettiin ensimmäisessä pyynnössä Jellyfinin omilla raidoilla (beta.43.3: esim.
    // kuvailutulkkaus). Tekstityksellä on väliä vain, jos jompikumpi poltetaan kuvaan.
    let jf_teksti = src0["DefaultSubtitleStreamIndex"].as_i64().unwrap_or(-1);
    let raidat_eri = !direct
        && (toivottu_aani.is_some_and(|a| Some(a) != src0["DefaultAudioStreamIndex"].as_i64())
            || toivottu_teksti.is_some_and(|t| t != jf_teksti && (poltetaan(t) || poltetaan(jf_teksti))));
    // 0.22.0: natiivisoitin (mpv) valitsee raidan itse suoraan toistetusta tiedostosta. 0.44.0: samoin Android TV, jos se
    // osaa raidan koodekin (`aani_muunnettava`).
    let suora_kielto = ((wants_other_audio && !b.caps.aaniraidat) || wants_burn) && direct;
    let info = if let Some(r) = suoraan {
        r
    } else if (b.caps.natiivi && direct) || !(suora_kielto || aani_muunnettava || raidat_eri) {
        first
    } else {
        // 0.42.3: Jellyfin ottaa pyydetyn ääniraidan ja tekstityksen huomioon vain, kun lähde on nimetty
        // (`MediaSourceId`). Ilman sitä muunnos soitti tiedoston oletusraitaa eikä polttanut valittua tekstitystä.
        if let Some(lahde) = src0["Id"].as_str() {
            body["MediaSourceId"] = json!(lahde);
        }
        if suora_kielto || aani_muunnettava {
            body["EnableDirectPlay"] = json!(false);
        }
        if aani_muunnettava {
            body["EnableDirectStream"] = json!(false);
        }
        let uusi = call(&state, &v, Method::POST, &info_path, &q, Some(&body)).await?;
        // Oletuksena poltettava tekstitys esti suoran toiston, ja se valittiin pois samalla kun ääniraita vaihtui:
        // nyt tiedosto kelpaisi suoraan, mutta silloin soisi sen oma oletusraita.
        if wants_other_audio && !b.caps.natiivi && !b.caps.aaniraidat && body["EnableDirectPlay"] == true && uusi["MediaSources"][0]["SupportsDirectPlay"] == true {
            body["EnableDirectPlay"] = json!(false);
            call(&state, &v, Method::POST, &info_path, &q, Some(&body)).await?
        } else {
            uusi
        }
    };

    if let Some(code) = info.get("ErrorCode").and_then(Value::as_str) {
        return Err(AppError::BadRequest(format!("toisto ei onnistu: {code}")));
    }
    let src = info["MediaSources"]
        .as_array()
        .and_then(|a| a.first())
        .ok_or_else(|| AppError::BadRequest("kohteella ei ole toistettavaa lähdettä".into()))?;
    let media_source_id = src["Id"].as_str().unwrap_or(&id).to_string();
    let play_session_id = info["PlaySessionId"].as_str().unwrap_or("").to_string();

    let (kind, url, play_method, reasons) = if src["SupportsDirectPlay"] == true && body["EnableDirectPlay"] == true {
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        query.append_pair("static", "true").append_pair("mediaSourceId", &media_source_id);
        if let Some(tag) = src["ETag"].as_str() {
            query.append_pair("Tag", tag);
        }
        let kind_path = if is_audio { "audio" } else { "videos" };
        let rest = format!("{kind_path}/{}/stream?{}", normalize_id(&id), query.finish());
        ("direct", sign_stream(&state, &v, &id, &rest), "DirectPlay", Value::Null)
    } else if let Some(t) = src["TranscodingUrl"].as_str() {
        let mut rest = rest_after_item(t, &id).ok_or_else(|| AppError::Upstream(format!("odottamaton transkoodausosoite {}", strip_secrets(t))))?;
        let reasons = url::form_urlencoded::parse(t.split_once('?').map(|(_, q)| q).unwrap_or("").as_bytes())
            .find(|(k, _)| k.eq_ignore_ascii_case("TranscodeReasons"))
            .map(|(_, v)| json!(v.split(',').map(String::from).collect::<Vec<_>>()))
            .unwrap_or(Value::Null);
        let kind = if src["TranscodingSubProtocol"] == "hls" || t.contains(".m3u8") { "hls" } else { "progressive" };
        // SupportsDirectStream = kuva ja ääni mahtuvat rajaan sellaisinaan, vain säiliö
        // vaihtuu. Kokoraja lisätään vain, kun jokin syy pakottaa kuvan muuntamisen.
        let remux = src["SupportsDirectStream"] == true;
        let reason_list: Vec<&str> = reasons.as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        if !is_audio {
            rest = varmista_raidat(&rest, toivottu_aani, toivottu_teksti.filter(|_| poltettavissa));
        }
        // Kuvaan poltettava tekstitys muuntaa kuvan aina, vaikka se ei näy Jellyfinin syissä kuvan syynä.
        let poltto = parametri(&rest, "SubtitleMethod").is_some_and(|m| m.eq_ignore_ascii_case("Encode"));
        if let (false, false, true, Some(size)) = (is_audio, remux, poltto || video_must_transcode(&reason_list), lim.max_size) {
            rest = with_max_size(&rest, size);
        }
        let method = if remux { "DirectStream" } else { "Transcode" };
        (kind, sign_stream(&state, &v, &id, &rest), method, reasons)
    } else {
        return Err(AppError::BadRequest("tälle laitteelle ei löytynyt toistotapaa".into()));
    };

    // Tiedoston omat kuvatekstitykset näyttää soitin itse vain suorassa toistossa; muunnoksessa ne piirretään kuvaan.
    let suora = play_method == "DirectPlay";
    let (audio, subtitles) = tracks(src, &state, &v, &id, suora && b.caps.kuvatekstit);
    // Pyydetty tekstitys (-1 = ei tekstitystä) sellaisenaan, muuten Jellyfinin valinta profiilin asetuksista.
    let valittu_teksti = b
        .subtitle_index
        .map(i64::from)
        .or(oma_kuvateksti.filter(|_| suora))
        .or_else(|| src.get("DefaultSubtitleStreamIndex").and_then(Value::as_i64));
    if let Some(et) = v.etatoisto {
        // 1.7: raidat ja valinnat kaukosäätimelle.
        let raidat = crate::etatoisto::Raidat {
            audio: &audio,
            subtitles: &subtitles,
            audio_index: toivottu_aani.or_else(|| src.get("DefaultAudioStreamIndex").and_then(Value::as_i64)),
            subtitle_index: valittu_teksti,
        };
        crate::etatoisto::started(&state, et, src.get("RunTimeTicks").and_then(Value::as_i64), &play_session_id, &media_source_id, raidat);
    }
    Ok(Json(json!({
        "kind": kind,
        "url": url,
        "playMethod": play_method,
        "playSessionId": play_session_id,
        "mediaSourceId": media_source_id,
        "container": src.get("Container"),
        // 0.44.0: tiedoston bittinopeus (bittiä sekunnissa) soittimen puskurin mitoitukseen.
        "bitrate": src.get("Bitrate"),
        "durationTicks": src.get("RunTimeTicks"),
        "startTicks": b.start_ticks.unwrap_or(0),
        "audioTracks": audio,
        "subtitles": subtitles,
        "fonts": font_urls(src, &state, &v, &id),
        // beta.43.3: valittu raita (pyydetty tai ytimen valitsema), muuten Jellyfinin oletus.
        "defaultAudioIndex": toivottu_aani.map(Value::from).or_else(|| src.get("DefaultAudioStreamIndex").cloned()),
        "onlyDescriptive": only_descriptive,
        // beta.43.4: ääni ei ole millään profiilin kielistä → `{ language, wanted }`, muuten null.
        "audioNotice": audio_notice,
        // 0.42.3: pyydetty tekstitys (-1 = ei) palautetaan sellaisenaan, kuten ääniraita; muuten Jellyfinin oletus.
        "defaultSubtitleIndex": valittu_teksti,
        // 0.42.3: työpöytäsovelluksen mpv:n tekstitysraita (`--sid`) valitulle tekstitykselle, muuten profiilin asetuksen
        // mukaiselle. Ilman kumpaakaan mpv valitsee itse, kuten ennen.
        "mpvTekstitys": if b.caps.natiivi {
            let oletus = src["DefaultSubtitleStreamIndex"].as_i64().filter(|i| *i >= 0);
            mpv_tekstitys(src, &subtitles, toivottu_teksti.or(oletus), play_method == "DirectPlay")
        } else {
            Value::Null
        },
        "transcodeReasons": reasons,
        "quality": {
            "setting": quality.as_str(),
            "applied": lim.label,
            "remote": !at_home,
            "maxBitrate": max_bitrate,
            // 0.44.0: taso, johon televisio siirtyy, jos yhteys ei riitä (null = pienempi ei auta).
            "lower": alempi_taso(lim.label, src["Bitrate"].as_i64().map(|b| if play_method == "Transcode" { b.min(max_bitrate) } else { b })),
        },
    })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct ReportBody {
    event: String,
    item_id: String,
    media_source_id: Option<String>,
    play_session_id: Option<String>,
    position_ticks: Option<i64>,
    is_paused: Option<bool>,
    audio_index: Option<i32>,
    subtitle_index: Option<i32>,
    play_method: Option<String>,
    failed: Option<bool>,
    /// beta.38: selaimen etätoisto (Remote Playback API): "Cast" tai "AirPlay". Tilastoihin
    /// laitteeksi kirjataan lähetyskohde selaimen sijaan.
    etalaite: Option<String>,
    /// 1.7: etätoiston `stop`, jonka jälkeen televisio aloittaa saman kohteen heti uudelleen (tekstityksen tai
    /// ääniraidan vaihto). Etätoisto ei pääty.
    jatkuu: Option<bool>,
    /// 0.43.0: TV-sovellus laski laatua kesken toiston (hidas yhteys). Vain lokiin.
    laatu_laski: Option<LaatuLaski>,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct LaatuLaski {
    mista: String,
    mihin: String,
    syy: Option<String>,
}

/// Laadun laskun lokirivi: vain tunnetut tasot ja lyhyt syy, ettei asiakas voi kirjoittaa lokiin mitä tahansa.
fn laatu_laski_rivi(l: &LaatuLaski) -> Option<(&'static str, &'static str, String)> {
    let taso = |s: &str| match s {
        "original" => Some("original"),
        "1080p" => Some("1080p"),
        "720p" => Some("720p"),
        "480p" => Some("480p"),
        _ => None,
    };
    let syy: String = l
        .syy
        .as_deref()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | ',' | '.' | '-' | ':'))
        .take(80)
        .collect();
    Some((taso(&l.mista)?, taso(&l.mihin)?, syy))
}

pub async fn report(State(state): State<AppState>, v: Viewer, headers: HeaderMap, Json(b): Json<ReportBody>) -> AppResult<StatusCode> {
    check_id(&b.item_id)?;
    if let Some(et) = v.etatoisto {
        crate::etatoisto::check_report_item(&state, et, &b.item_id)?;
    }
    let path = match b.event.as_str() {
        "start" => "/Sessions/Playing",
        "progress" => "/Sessions/Playing/Progress",
        "stop" => "/Sessions/Playing/Stopped",
        _ => return Err(AppError::BadRequest("tapahtuma start, progress tai stop".into())),
    };
    let play_method = match b.play_method.as_deref() {
        Some(m @ ("DirectPlay" | "DirectStream" | "Transcode")) => m,
        _ => "Transcode",
    };
    let body = json!({
        "ItemId": b.item_id,
        "MediaSourceId": b.media_source_id,
        "PlaySessionId": b.play_session_id,
        "PositionTicks": b.position_ticks.unwrap_or(0).max(0),
        "IsPaused": b.is_paused.unwrap_or(false),
        "CanSeek": true,
        "PlayMethod": play_method,
        "AudioStreamIndex": b.audio_index,
        "SubtitleStreamIndex": b.subtitle_index,
        "Failed": b.failed.unwrap_or(false),
    });
    call(&state, &v, Method::POST, path, &[], Some(&body)).await?;
    // beta.69: Live-tilanne (käynnissä / tauolla / muunnettu; vain määrät näkyvät).
    if let Some(tapahtuma) = crate::tilastot::Tapahtuma::parse(&b.event) {
        state.live.raportti(v.auth.session.id, &b.item_id, tapahtuma, b.is_paused.unwrap_or(false), Some(play_method == "Transcode"));
    }
    if let Some((mista, mihin, syy)) = b.laatu_laski.as_ref().and_then(laatu_laski_rivi) {
        let laite = headers.get(axum::http::header::USER_AGENT).and_then(|h| h.to_str().ok()).map(crate::tilastot::browser_name).unwrap_or_default();
        tracing::info!(target: "laatu", "laatu laski {mista} → {mihin} ({laite}, {syy}), kohde {}", b.item_id);
    }
    // beta.22: katseluloki (tilastot). Taustalla, ei hidasta vastausta.
    crate::tilastot::kirjaa_toisto(&state, &v, &headers, &b.event, &b.item_id, b.position_ticks, b.is_paused.unwrap_or(false), b.etalaite.as_deref());
    if b.event == "stop" {
        // Pysäytetään transkoodaus heti; Jellyfin tekisi sen muutenkin viiveellä.
        if let Some(ps) = &b.play_session_id {
            let q = [("deviceId", v.jf.device_id.clone()), ("playSessionId", ps.clone())];
            let _ = call(&state, &v, Method::DELETE, "/Videos/ActiveEncodings", &q, None).await;
        }
    }
    if let Some(et) = v.etatoisto {
        // beta.23: tila puhelimen kaukosäätimelle; stop päättää etätoiston (tunniste mitätöidään).
        crate::etatoisto::reported(&state, et, &b.event, b.position_ticks, b.is_paused.unwrap_or(false), b.jatkuu.unwrap_or(false));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    #[test]
    fn muistettu_aaniraita() {
        let a = [
            json!({"Index": 1, "Language": "eng", "Title": "English"}),
            json!({"Index": 2, "Language": "fin", "Title": "Suomi"}),
            json!({"Index": 3, "Language": "eng", "Title": "Commentary"}),
            json!({"Index": 4, "Title": "Stereo"}),
        ];
        let r: Vec<&Value> = a.iter().collect();
        assert_eq!(valitse_muistettu(&r, Some("fin"), "main", None), Some(2));
        assert_eq!(valitse_muistettu(&r, Some("en"), "commentary", None), Some(3), "ISO 639-1 ja laji");
        assert_eq!(valitse_muistettu(&r, Some("eng"), "descriptive", None), Some(1), "lajia ei ole: saman kielen tavallinen");
        assert_eq!(valitse_muistettu(&r, Some("swe"), "main", None), None);
        assert_eq!(valitse_muistettu(&r, None, "main", Some(4)), Some(4));
        assert_eq!(valitse_muistettu(&r, None, "main", Some(9)), None);
    }

    use super::*;

    #[test]
    fn mpv_tekstitysraita() {
        let src = json!({ "MediaStreams": [
            { "Type": "Video", "Index": 0 },
            { "Type": "Audio", "Index": 1 },
            { "Type": "Subtitle", "Index": 8, "IsExternal": false },
            { "Type": "Subtitle", "Index": 9, "IsExternal": false },
            { "Type": "Subtitle", "Index": 16, "IsExternal": false },
            { "Type": "Subtitle", "Index": 17, "IsExternal": true }
        ]});
        let subs = vec![json!({ "index": 17, "kind": "text", "url": "/s/17.vtt" })];
        assert_eq!(mpv_tekstitys(&src, &subs, None, true), Value::Null);
        assert_eq!(mpv_tekstitys(&src, &subs, Some(-1), true), json!("no"));
        assert_eq!(mpv_tekstitys(&src, &subs, Some(8), true), json!(1));
        assert_eq!(mpv_tekstitys(&src, &subs, Some(16), true), json!(3));
        assert_eq!(mpv_tekstitys(&src, &subs, Some(17), true), json!(4));
        assert_eq!(mpv_tekstitys(&src, &subs, Some(5), true), Value::Null);
        // Muunnettu striimi (kodin ulkopuolella): vain erikseen annetut tekstitykset, poltettu on jo kuvassa.
        let subs = vec![
            json!({ "index": 8, "kind": "text", "url": "/s/8.vtt" }),
            json!({ "index": 9, "kind": "burn", "url": null }),
            json!({ "index": 17, "kind": "text", "url": "/s/17.vtt" }),
        ];
        assert_eq!(mpv_tekstitys(&src, &subs, Some(8), false), json!(1));
        assert_eq!(mpv_tekstitys(&src, &subs, Some(17), false), json!(2));
        assert_eq!(mpv_tekstitys(&src, &subs, Some(9), false), json!("no"));
    }

    #[test]
    fn raidat_muunnoksen_osoitteessa() {
        let r = "videos/x/master.m3u8?MediaSourceId=a&audioStreamIndex=1&VideoCodec=h264";
        assert_eq!(parametri(r, "AudioStreamIndex").as_deref(), Some("1"));
        // Oikea raita jo osoitteessa: ei muutosta.
        assert_eq!(varmista_raidat(r, Some(1), None), r);
        assert_eq!(varmista_raidat(r, None, None), r);
        // Väärä raita korvataan, muut parametrit säilyvät.
        let u = varmista_raidat(r, Some(7), None);
        assert_eq!(parametri(&u, "AudioStreamIndex").as_deref(), Some("7"));
        assert!(!u.contains("audioStreamIndex=1"));
        assert!(u.starts_with("videos/x/master.m3u8?MediaSourceId=a&VideoCodec=h264"));
        // Poltettava tekstitys mukaan, jos se puuttuu.
        let u = varmista_raidat(r, Some(1), Some(5));
        assert_eq!(parametri(&u, "SubtitleStreamIndex").as_deref(), Some("5"));
        assert_eq!(parametri(&u, "SubtitleMethod").as_deref(), Some("Encode"));
        assert_eq!(aseta_parametri("videos/x/main.m3u8", "AudioStreamIndex", "3"), "videos/x/main.m3u8?AudioStreamIndex=3");
    }

    #[test]
    fn aaniraidan_laji_ja_oletus() {
        let a = |i: i64, lang: &str, title: &str, disp: &str| json!({ "Index": i, "Language": lang, "Title": title, "DisplayTitle": disp, "Type": "Audio" });
        let d = a(1, "eng", "Descriptive", "Descriptive - English - Dolby Digital Plus + Dolby Atmos - 5.1 - Oletus");
        let e = a(2, "eng", "", "English - Dolby Digital Plus - 5.1");
        let c = a(3, "eng", "Director's Commentary", "Director's Commentary - English - AAC - Stereo");
        let p = a(4, "por", "", "Portuguese (Brazil) - Dolby Digital Plus + Dolby Atmos - 5.1 - Oletus");
        let ad = a(5, "fin", "Suomi AD", "Suomi AD - Finnish - AAC - Stereo");
        let k = a(6, "fin", "Kuvailutulkkaus", "Kuvailutulkkaus - Finnish - AAC");
        let lead = a(7, "eng", "", "English - Dolby Digital - 5.1 - Oletus"); // "Dolby Digital" ei ole AD
        assert_eq!(audio_kind(&d), "descriptive");
        assert_eq!(audio_kind(&e), "main");
        assert_eq!(audio_kind(&c), "commentary");
        assert_eq!(audio_kind(&p), "main");
        assert_eq!(audio_kind(&ad), "descriptive");
        assert_eq!(audio_kind(&k), "descriptive");
        assert_eq!(audio_kind(&lead), "main");
        // Oletus kuvailutulkkaus → saman kielen tavallinen raita.
        assert_eq!(better_default(&[&d, &e, &c], Some(1)), Some(2));
        // Oletus kommenttiraita → tavallinen.
        assert_eq!(better_default(&[&c, &e], Some(3)), Some(2));
        // Tavallinen oletus pysyy (portugali on tiedoston oletus; kielivalinta on profiilin asetus).
        assert_eq!(better_default(&[&p, &e], Some(4)), Some(4));
        // Ainoa raita kuvailutulkattu → pysyy (ei vaihdeta kieltä).
        assert_eq!(better_default(&[&d, &p], Some(1)), Some(1));
        assert_eq!(better_default(&[&d], Some(1)), Some(1));
        // beta.43.4: kielijärjestys suomi → englanti.
        let fi = a(8, "fi", "", "Suomi - AAC");
        let k = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(valitse_raita(&[&p, &e, &fi], &k(&["fin", "eng"]), Some(4)), Some(8), "suomi ensin (koodi fi)");
        assert_eq!(valitse_raita(&[&p, &e], &k(&["fin", "eng"]), Some(4)), Some(2), "ei suomea → englanti");
        assert_eq!(valitse_raita(&[&d, &e], &k(&["fin", "eng"]), Some(1)), Some(2), "englanti tavallinen ennen kuvailua");
        assert_eq!(valitse_raita(&[&p], &k(&["fin", "eng"]), Some(4)), Some(4), "ei kumpaakaan → tiedoston oletus");
        assert_eq!(valitse_raita(&[&p, &e], &[], Some(4)), Some(4), "orig → tiedoston oletus");
        assert!(sama_kieli("ger", "deu") && sama_kieli("eng", "EN") && !sama_kieli("fin", "swe"));
    }

    #[test]
    fn aanen_tuki_laitteella() {
        // beta.69 (vikailmoitus 93a14056): Siilo K3 = HEVC + E-AC-3 5.1; Chrome Windowsilla ei pura E-AC-3:a.
        let s = vec![
            json!({ "Index": 0, "Type": "Video", "Codec": "hevc" }),
            json!({ "Index": 1, "Type": "Audio", "Codec": "eac3" }),
            json!({ "Index": 2, "Type": "Audio", "Codec": "AAC" }),
            json!({ "Index": 3, "Type": "Audio", "Codec": "vorbis" }),
        ];
        let chrome = Caps { hevc: true, mkv: true, webm: true, opus: true, ..Default::default() };
        assert!(!aani_tuettu(&chrome, &s, 1), "E-AC-3 ei selaimessa");
        assert!(aani_tuettu(&chrome, &s, 2), "AAC isoilla kirjaimilla");
        assert!(aani_tuettu(&chrome, &s, 3), "Vorbis WebM:ssä");
        assert!(aani_tuettu(&chrome, &s, 9), "tuntematon raita: ei tarkisteta");
        assert!(aani_tuettu(&Caps { eac3: true, ..Default::default() }, &s, 1), "televisio, joka osaa E-AC-3:n");
        assert!(!aani_tuettu(&Caps::default(), &s, 3), "Vorbis vain WebM:ää osaavalle");
    }

    #[test]
    fn tiedoston_omat_kuvatekstitykset() {
        // 0.44.0: Android TV näyttää itse vain tiedoston sisäiset kuvamuotoiset raidat.
        let raita = |i: i64, codec: &str, tapa: &str, ulkoinen: bool| json!({ "Index": i, "Type": "Subtitle", "Codec": codec, "DeliveryMethod": tapa, "IsExternal": ulkoinen });
        let src = json!({ "MediaStreams": [
            json!({ "Index": 0, "Type": "Video", "Codec": "hevc" }),
            raita(2, "PGSSUB", "Encode", false),
            raita(3, "DVDSUB", "Encode", false),
            raita(4, "DVBSUB", "Encode", false),
            raita(5, "subrip", "External", false),
            raita(6, "PGSSUB", "Encode", true),
            raita(7, "ass", "Encode", false),
        ] });
        let omat: Vec<i64> = (0..9).filter(|i| tiedoston_kuvateksti(&src, *i)).collect();
        assert_eq!(omat, [2, 3, 4], "ei tekstimuotoisia eikä erillisiä tiedostoja");
        assert_eq!(subtitle_format("dvbsub"), "dvb");
    }

    #[test]
    fn suoran_tv_n_muunnos_ts_paloina() {
        // beta.20: TV-sovellus (Media3) toistaa antennikanavat; fMP4:n negatiivinen aikaleima kaataisi sen.
        let c = Caps { hevc: true, ..Default::default() };
        let p = device_profile(&c, 20_000_000);
        let tps: Vec<&Value> = p["TranscodingProfiles"].as_array().unwrap().iter().filter(|t| t["Type"] == "Video").collect();
        assert!(!tps.is_empty());
        assert!(tps.iter().all(|t| t["Container"] == "ts"), "{tps:?}");
    }

    #[test]
    fn tunniste_poistetaan_kyselysta() {
        let q = strip_secrets("DeviceId=x&api_key=SALAINEN&MediaSourceId=abc&ApiKey=toinen&Tag=1");
        assert!(!q.to_ascii_lowercase().contains("salainen"));
        assert!(!q.contains("toinen"));
        assert!(q.contains("MediaSourceId=abc"));
        assert!(q.contains("DeviceId=x"));
    }

    #[test]
    fn transkoodausosoitteen_polku() {
        let id = "0123456789abcdef0123456789abcdef";
        let r = rest_after_item(&format!("/videos/{id}/master.m3u8?api_key=s&VideoCodec=h264"), id).unwrap();
        assert_eq!(r, format!("videos/{id}/master.m3u8?VideoCodec=h264"));
        let r = rest_after_item(&format!("/Videos/{}/abc/Subtitles/3/0/Stream.vtt?api_key=s", id.to_uppercase()), id).unwrap();
        assert_eq!(r, format!("videos/{id}/abc/Subtitles/3/0/Stream.vtt"));
        assert!(rest_after_item("/videos/muu/master.m3u8", id).is_none());
    }

    #[test]
    fn jellyfin12_kirjoittaa_guidin_valiviivoin() {
        // Jellyfin 12.2 (tuotanto 18.10.2026): TranscodingUrl ja DeliveryUrl
        // käyttävät väliviivallista GUIDia, vaikka kohteen Id on ilman.
        let id = "13228d0ec9e9dfff90ff15cdf99befc4";
        let url = "/videos/13228d0e-c9e9-dfff-90ff-15cdf99befc4/master.m3u8?DeviceId=d&MediaSourceId=13228d0ec9e9dfff90ff15cdf99befc4&api_key=s";
        let r = rest_after_item(url, id).unwrap();
        assert_eq!(r, format!("videos/{id}/master.m3u8?DeviceId=d&MediaSourceId={id}"));
        let sub = "/Videos/13228D0E-C9E9-DFFF-90FF-15CDF99BEFC4/13228d0ec9e9dfff90ff15cdf99befc4/Subtitles/3/0/Stream.vtt?api_key=s";
        assert_eq!(rest_after_item(sub, id).unwrap(), format!("videos/{id}/{id}/Subtitles/3/0/Stream.vtt"));
        assert!(rest_after_item("/videos/13228d0e-c9e9-dfff-90ff-15cdf99befc5/master.m3u8", id).is_none());
        assert!(rest_after_item("/videos/13228d0e-c9e9-dfff-90ff-15cdf99befc4/", id).is_none());
    }

    #[test]
    fn musiikin_muunnososoite() {
        // Jellyfin muuntaa musiikin polkuun /audio/<GUID>/stream.mp3 (http, ei HLS).
        let id = "13228d0ec9e9dfff90ff15cdf99befc4";
        let url = "/audio/13228d0e-c9e9-dfff-90ff-15cdf99befc4/stream.mp3?DeviceId=d&AudioCodec=mp3&api_key=s";
        assert_eq!(rest_after_item(url, id).unwrap(), format!("audio/{id}/stream.mp3?DeviceId=d&AudioCodec=mp3"));
        // Polussa ensimmäisenä esiintyvä laji ratkaisee.
        let odd = format!("/Audio/{id}/videos/x");
        assert_eq!(rest_after_item(&odd, id).unwrap(), format!("audio/{id}/videos/x"));
    }

    #[test]
    fn laiteprofiili_kattaa_musiikin() {
        let s = device_profile(&Caps { flac: true, opus: true, ..Default::default() }, 1).to_string();
        assert!(s.contains("\"flac\""));
        assert!(s.contains("opus,vorbis"));
        let s = device_profile(&Caps::default(), 1).to_string();
        assert!(!s.contains("\"flac\""), "FLAC vain jos selain osaa");
        assert!(s.contains("\"mp3\""));
    }

    #[test]
    fn laiteprofiili_seuraa_kykyja() {
        let p = device_profile(&Caps { mkv: true, ac3: true, ..Default::default() }, 1);
        let s = p.to_string();
        assert!(s.contains("\"mkv\""));
        assert!(s.contains("aac,mp3,ac3"));
        assert!(!s.contains("hevc,"));
        let p = device_profile(&Caps::default(), 1).to_string();
        assert!(!p.contains("\"mkv\""));
    }
    #[test]
    fn laadun_lasku_lokiin_vain_tunnettuna() {
        let l = LaatuLaski { mista: "1080p".into(), mihin: "720p".into(), syy: Some("2 pysähdystä\n<x>".into()) };
        assert_eq!(laatu_laski_rivi(&l), Some(("1080p", "720p", "2 pysähdystäx".to_string())));
        let l = LaatuLaski { mista: "8k".into(), mihin: "720p".into(), syy: None };
        assert_eq!(laatu_laski_rivi(&l), None);
    }

    #[test]
    fn laatu_ja_raja() {
        assert_eq!(Quality::parse(None), Quality::Auto);
        assert_eq!(Quality::parse(Some("1080p")), Quality::P1080);
        assert_eq!(Quality::parse(Some("720p")), Quality::P720);
        assert_eq!(Quality::parse(Some("480p")), Quality::P480);
        assert_eq!(Quality::parse(Some("original")), Quality::Original);
        assert_eq!(Quality::parse(Some("8k")), Quality::Auto);
        // Kotona automaattinen = ei rajaa.
        let l = limit(Quality::Auto, true, None);
        assert_eq!((l.max_bitrate, l.max_size, l.max_static_bitrate, l.label), (120_000_000, None, 200_000_000, "original"));
        // Kodin ulkopuolella automaattinen = 1080p ja 8 Mbit/s, myös suoralle toistolle.
        let l = limit(Quality::Auto, false, None);
        assert_eq!((l.max_bitrate, l.max_size, l.max_static_bitrate, l.label), (8_000_000, Some((1920, 1080)), 8_000_000, "1080p"));
        // Käyttäjän valinta voittaa sijainnin.
        let l = limit(Quality::Original, false, None);
        assert_eq!((l.max_bitrate, l.max_size, l.label), (120_000_000, None, "original"));
        let l = limit(Quality::P720, true, None);
        assert_eq!((l.max_bitrate, l.max_size, l.max_static_bitrate), (4_000_000, Some((1280, 720)), 4_000_000));
        let l = limit(Quality::P480, false, None);
        assert_eq!((l.max_bitrate, l.max_size, l.max_static_bitrate, l.label), (1_500_000, Some((854, 480)), 1_500_000, "480p"));
        // Asiakkaan oma yläraja vain laskee.
        assert_eq!(alempi_taso("original", Some(25_000_000)), Some("1080p"));
        assert_eq!(alempi_taso("original", Some(6_000_000)), Some("720p"), "1080p-raja ei keventäisi");
        assert_eq!(alempi_taso("1080p", Some(3_000_000)), Some("480p"));
        assert_eq!(alempi_taso("original", Some(1_200_000)), None, "tiedosto on jo kevyempi kuin pienin taso");
        assert_eq!(alempi_taso("original", None), Some("1080p"), "bittinopeus ei tiedossa");
        assert_eq!(alempi_taso("480p", None), None);
        assert_eq!(limit(Quality::Auto, false, Some(3_000_000)).max_bitrate, 3_000_000);
        assert_eq!(limit(Quality::Auto, false, Some(50_000_000)).max_bitrate, 8_000_000);
        assert_eq!(limit(Quality::Auto, true, Some(10_000_000)).max_static_bitrate, 10_000_000);
        assert_eq!(limit(Quality::Auto, true, Some(1)).max_bitrate, 500_000);
    }

    #[test]
    fn kuvan_muunnoksen_syyt() {
        // Tuotannon päätökset 28.10.2026 (Jellyfin 12.3, beta.14:n profiili).
        assert!(!video_must_transcode(&["ContainerNotSupported", "AudioChannelsNotSupported"])); // Strange, iPhone
        assert!(video_must_transcode(&["AudioCodecNotSupported", "ContainerBitrateExceedsLimit"])); // Thor, internet
        assert!(!video_must_transcode(&["ContainerNotSupported", "AudioCodecNotSupported", "SubtitleCodecNotSupported"])); // Thor, kotona
        assert!(video_must_transcode(&["ContainerNotSupported", "VideoCodecNotSupported"]));
        assert!(video_must_transcode(&["VideoRangeTypeNotSupported"]));
        assert!(!video_must_transcode(&[]));
    }

    #[test]
    fn kokoraja_osoitteeseen() {
        assert_eq!(ass_vtt_rest("abc/Subtitles/3/0/Stream.ass?A=1", "ass").as_deref(), Some("abc/Subtitles/3/0/Stream.vtt?A=1"));
        assert_eq!(ass_vtt_rest("abc/Subtitles/3/Stream.SSA", "ssa").as_deref(), Some("abc/Subtitles/3/Stream.vtt"));
        assert_eq!(ass_vtt_rest("abc/Subtitles/3/0/Stream.vtt", "ass"), None);
        assert_eq!(ass_vtt_rest("abc/Subtitles/3/0/Stream.srt", "subrip"), None);
        assert_eq!(subtitle_format("subrip"), "srt");
        assert_eq!(subtitle_format("ass"), "ass");
        assert_eq!(with_max_size("videos/x/master.m3u8?A=1", (1920, 1080)), "videos/x/master.m3u8?A=1&MaxWidth=1920&MaxHeight=1080");
        assert_eq!(with_max_size("videos/x/master.m3u8", (1280, 720)), "videos/x/master.m3u8?MaxWidth=1280&MaxHeight=720");
        assert_eq!(with_max_size("videos/x/master.m3u8?maxWidth=640", (1920, 1080)), "videos/x/master.m3u8?maxWidth=640");
    }

    #[test]
    fn natiivisoitin_toistaa_kaiken() {
        let c = Caps { natiivi: true, ..Default::default() };
        let o = ProfileOpts { max_bitrate: 120_000_000, max_static_bitrate: 120_000_000, hevc_hls: true, fmp4: true };
        let p = device_profile_with(&c, &o);
        assert_eq!(p["DirectPlayProfiles"][0], json!({ "Type": "Video" }), "mikä tahansa säiliö ja koodekki");
        assert!(p["CodecProfiles"].as_array().unwrap().is_empty(), "ei dynamiikka-alueen eikä profiilin rajaa");
        assert!(p["SubtitleProfiles"].as_array().unwrap().iter().any(|s| s["Format"] == "pgssub" && s["Method"] == "Embed"));
        let s = vec![json!({ "Index": 1, "Type": "Audio", "Codec": "truehd" })];
        assert!(aani_tuettu(&c, &s, 1), "TrueHD suoraan");
        assert!(!aani_tuettu(&Caps::default(), &s, 1));
        let c: Caps = serde_json::from_str(r#"{"natiivi":true}"#).unwrap();
        assert!(c.natiivi);
    }

    #[test]
    fn dynamiikka_alue_selaimelle() {
        let rt = |p: &Value, codec: &str| -> Option<String> {
            p["CodecProfiles"].as_array().unwrap().iter().find(|x| x["Codec"] == codec).and_then(|x| {
                x["Conditions"].as_array().unwrap().iter().find(|c| c["Property"] == "VideoRangeType").map(|c| c["Value"].as_str().unwrap().to_string())
            })
        };
        // Chrome työpöydällä: HDR10 kyllä, Dolby Vision ei -> profiili 7 (DOVIWithEL) ei kelpaa sellaisenaan,
        // jolloin Jellyfin poistaa DV-kerroksen kopioidessaan kuvan.
        let chrome = Caps { hevc: true, mkv: true, hdr: Some(true), ..Default::default() };
        let p = device_profile(&chrome, 120_000_000);
        let hevc = rt(&p, "hevc").unwrap();
        assert_eq!(hevc, "SDR|HDR10|HDR10Plus|HLG");
        assert!(!hevc.contains("DOVIWithEL"));
        assert_eq!(rt(&p, "h264").unwrap(), "SDR");
        assert_eq!(rt(&p, "av1").unwrap(), "SDR|HDR10|HDR10Plus|HLG");
        // Firefox Windowsilla: ei HDR:ää -> vain SDR (Jellyfin muuntaa sävyt).
        let ff = Caps { mkv: true, hdr: Some(false), ..Default::default() };
        assert_eq!(rt(&device_profile(&ff, 1), "hevc").unwrap(), "SDR");
        // Safari: DV profiilit 5 ja 8.
        let safari = Caps { hevc: true, hdr: Some(true), dovi5: true, dovi8: true, ..Default::default() };
        let s = rt(&device_profile(&safari, 1), "hevc").unwrap();
        assert!(s.contains("|DOVI|") && s.contains("DOVIWithHDR10") && !s.contains("DOVIWithEL"));
        assert_eq!(rt(&device_profile(&safari, 1), "vp9").unwrap(), "SDR|HDR10|HDR10Plus|HLG");
        // Sovellus, joka ei kerro HDR-kykyä: ei ehtoa (ennallaan).
        let tv = Caps { hevc: true, ..Default::default() };
        let p = device_profile(&tv, 1);
        assert!(rt(&p, "hevc").is_none() && rt(&p, "h264").is_none());
        assert_eq!(p["CodecProfiles"].as_array().unwrap().len(), 2);
        // Kyvyt tulevat selaimelta camelCase-nimillä.
        let c: Caps = serde_json::from_str(r#"{"hevc":true,"hdr":true,"dovi8":true}"#).unwrap();
        assert_eq!((c.hdr, c.dovi8, c.dovi5), (Some(true), true, false));
    }

    #[test]
    fn hevc_hls_profiili() {
        let caps = Caps { hevc: true, ..Caps::default() };
        let o = ProfileOpts { max_bitrate: 8_000_000, max_static_bitrate: 8_000_000, hevc_hls: true, fmp4: true };
        let p = device_profile_with(&caps, &o);
        let t = p["TranscodingProfiles"].as_array().unwrap();
        assert_eq!(t[0]["Container"], "mp4");
        assert_eq!(t[0]["VideoCodec"], "h264,hevc");
        assert_eq!(t[0]["Protocol"], "hls");
        assert_eq!(t[1]["Container"], "ts");
        assert_eq!(p["MaxStaticBitrate"], 8_000_000);
        assert_eq!(p["MaxStreamingBitrate"], 8_000_000);
        // Ilman HEVC-tukea tai suoralle TV:lle: ts ensin kuten ennen.
        let p = device_profile_with(&Caps::default(), &o);
        assert_eq!(p["TranscodingProfiles"][0]["Container"], "ts");
        let p = device_profile(&caps, 20_000_000);
        assert_eq!(p["TranscodingProfiles"][0]["Container"], "ts");
        assert_eq!(p["MaxStaticBitrate"], 200_000_000);
    }

    #[test]
    fn tv_sovellus_saa_ts_palat_myos_hevcille() {
        // Media3 ei hyväksy fMP4-palan negatiivista tfdt:tä (Itse ilkimys alusta, 31.10.2026).
        let caps = Caps { hevc: true, ..Caps::default() };
        let o = ProfileOpts { max_bitrate: 8_000_000, max_static_bitrate: 8_000_000, hevc_hls: true, fmp4: false };
        let p = device_profile_with(&caps, &o);
        let t = p["TranscodingProfiles"].as_array().unwrap();
        assert_eq!(t[0]["Container"], "ts");
        assert_eq!(t[0]["VideoCodec"], "h264,hevc");
        assert_eq!(t[1]["Container"], "ts");
        assert_eq!(t[1]["VideoCodec"], "h264");
        assert!(t.iter().all(|x| x["Container"] != "mp4"));
    }

    #[test]
    fn microdvd_tekstitys_ytimen_muunnokseen() {
        let id = "b74694fd885d0f71a384d3fc84691397";
        let url = format!("/Videos/{id}/{id}/Subtitles/0/0/Stream.vtt?api_key=s");
        let md = json!({ "Type": "Subtitle", "Codec": "microdvd", "IsExternal": true, "DeliveryUrl": url });
        assert_eq!(subtitle_rest(&md, id, 25_000).unwrap(), format!("videos/{id}/{id}/Subtitles/0/microdvd/25000/Stream.vtt"));
        let srt = json!({ "Type": "Subtitle", "Codec": "subrip", "IsExternal": true, "DeliveryUrl": url });
        assert_eq!(subtitle_rest(&srt, id, 25_000).unwrap(), format!("videos/{id}/{id}/Subtitles/0/0/Stream.vtt"));
        // Muunnosreitti kelpaa välityspalvelimelle.
        let rest = subtitle_rest(&md, id, 25_000).unwrap();
        assert!(crate::stream::allowed_tail(&rest, id).is_some());
    }
}
