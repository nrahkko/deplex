//! MicroDVD-tekstitykset (`.sub`, `{alku}{loppu}teksti`) WebVTT:ksi.
//!
//! Jellyfin ei osaa muuntaa ulkoista MicroDVD-tiedostoa (`Unsupported format: sub`,
//! 31.10.2026: 31 tiedostoa, esim. Itse ilkimys), mutta antaa sen sellaisenaan
//! (`Subtitles/<n>/0/Stream.sub`). Ydin muuntaa sen itse: kuvanumerot ajoiksi
//! tiedoston oman kuvanopeuden (`{1}{1}29.970`) tai videon kuvanopeuden mukaan.

use std::sync::LazyLock;

use regex::Regex;

/// Muunnetun tiedoston enimmäiskoko (Itse ilkimys 31 kt).
pub const MAX_BYTES: usize = 2 * 1024 * 1024;
/// Kuvanopeus, jos videolta ei saada omaa (tuhannesosina).
pub const DEFAULT_FPS_MILLI: u32 = 25_000;

pub fn is_microdvd(codec: &str) -> bool {
    codec.eq_ignore_ascii_case("microdvd")
}

/// Videon kuvanopeus tuhannesosina Jellyfinin virroista (`RealFrameRate` tai `AverageFrameRate`).
pub fn video_fps_milli(streams: &[serde_json::Value]) -> u32 {
    streams
        .iter()
        .filter(|s| s["Type"] == "Video")
        .find_map(|s| s["RealFrameRate"].as_f64().or_else(|| s["AverageFrameRate"].as_f64()))
        .filter(|f| (1.0..=240.0).contains(f))
        .map(|f| (f * 1000.0).round() as u32)
        .unwrap_or(DEFAULT_FPS_MILLI)
}

static DELIVERY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(videos/[0-9a-f]{32}/[0-9a-f-]{32,36}/subtitles/[0-9]{1,3}/)(?:-?[0-9]{1,20}/)?stream\.[a-z]{2,6}(?:\?.*)?$")
        .expect("kelvollinen lauseke")
});

static TAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^([0-9a-f-]{32,36})/subtitles/([0-9]{1,3})/microdvd/([0-9]{3,6})/stream\.vtt$").expect("kelvollinen lauseke")
});

/// Jellyfinin tekstitysosoite (`videos/<id>/<lähde>/Subtitles/<n>/0/Stream.vtt`) ytimen
/// muunnosreitiksi `…/Subtitles/<n>/microdvd/<fps×1000>/Stream.vtt`.
pub fn delivery_rest(rest: &str, fps_milli: u32) -> Option<String> {
    let c = DELIVERY.captures(rest)?;
    Some(format!("{}microdvd/{}/Stream.vtt", &c[1], fps_milli.clamp(1_000, 240_000)))
}

/// Muunnosreitin osat: lähteen tunniste, virran numero ja kuvanopeus.
pub fn parse_tail(tail: &str) -> Option<(String, u32, u32)> {
    let c = TAIL.captures(tail)?;
    Some((c[1].to_string(), c[2].parse().ok()?, c[3].parse::<u32>().ok()?.clamp(1_000, 240_000)))
}

/// UTF-8 (myös BOM:lla) sellaisenaan, muuten Windows-1252 (vanhat suomennokset).
pub fn decode(bytes: &[u8]) -> String {
    let b = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    if let Ok(s) = std::str::from_utf8(b) {
        return s.to_string();
    }
    const HIGH: [char; 32] = [
        '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{02C6}', '\u{2030}',
        '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}', '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}',
        '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{009D}',
        '\u{017E}', '\u{0178}',
    ];
    b.iter()
        .map(|&c| match c {
            0x80..=0x9F => HIGH[(c - 0x80) as usize],
            _ => c as char,
        })
        .collect()
}

static CUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\{(\d{1,9})\}\{(\d{0,9})\}(.*)$").expect("kelvollinen lauseke"));
static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{([A-Za-z]):([^}]*)\}").expect("kelvollinen lauseke"));

/// Enimmäismäärä vihjeitä (pitkässäkin elokuvassa alle 3 000).
const MAX_CUES: usize = 20_000;
/// Jos loppukuva puuttuu, vihje näkyy enintään näin kauan (ms) tai seuraavan alkuun.
const DEFAULT_CUE_MS: u64 = 3_000;

fn timestamp(ms: u64) -> String {
    format!("{:02}:{:02}:{:02}.{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Yksi tekstirivi: muotoilukoodit pois (`{y:i}` = kursiivi tälle riville, `{Y:i}`
/// koko vihjeelle), alussa oleva `/` = kursiivi (yleinen suomennoksissa).
fn line(raw: &str, cue_italic: bool) -> Option<String> {
    let mut italic = cue_italic;
    for c in CODE.captures_iter(raw) {
        if c[1].eq_ignore_ascii_case("y") && c[2].to_ascii_lowercase().contains('i') {
            italic = true;
        }
    }
    let mut text = CODE.replace_all(raw, "").trim().to_string();
    if let Some(rest) = text.strip_prefix('/') {
        italic = true;
        text = rest.trim_start().to_string();
    }
    if text.is_empty() {
        return None;
    }
    let text = escape(&text);
    Some(if italic { format!("<i>{text}</i>") } else { text })
}

/// MicroDVD → WebVTT. `fps_milli` on videon kuvanopeus; tiedoston oma otsake
/// (`{1}{1}23.976` tai `{0}{0}25`) menee sen edelle.
pub fn to_vtt(text: &str, fps_milli: u32) -> String {
    let mut fps = f64::from(fps_milli.clamp(1_000, 240_000)) / 1000.0;
    let mut cues: Vec<(u64, Option<u64>, String)> = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let raw = raw.trim();
        let Some(c) = CUE.captures(raw) else { continue };
        let start: u64 = c[1].parse().unwrap_or(0);
        let end: Option<u64> = c[2].parse().ok();
        let body = c[3].trim();
        if cues.is_empty() && start <= 1 && end.unwrap_or(0) <= 1 {
            if let Ok(f) = body.replace(',', ".").parse::<f64>() {
                if (1.0..=240.0).contains(&f) {
                    fps = f;
                    continue;
                }
            }
        }
        let cue_italic = CODE.captures_iter(body).any(|k| &k[1] == "Y" && k[2].to_ascii_lowercase().contains('i'));
        let lines: Vec<String> = body.split('|').filter_map(|l| line(l, cue_italic)).collect();
        if lines.is_empty() || n > 200_000 {
            continue;
        }
        cues.push((start, end, lines.join("\n")));
        if cues.len() >= MAX_CUES {
            break;
        }
    }
    let ms = |frame: u64| (frame as f64 * 1000.0 / fps).round() as u64;
    let mut out = String::from("WEBVTT\n\n");
    let mut n = 0;
    for (i, (start, end, body)) in cues.iter().enumerate() {
        let a = ms(*start);
        let next = cues.get(i + 1).map(|c| ms(c.0));
        let b = match end {
            Some(e) if *e > *start => ms(*e),
            _ => next.filter(|&x| x > a).map_or(a + DEFAULT_CUE_MS, |x| x.min(a + DEFAULT_CUE_MS)),
        };
        n += 1;
        out.push_str(&format!("{n}\n{} --> {}\n{body}\n\n", timestamp(a), timestamp(b)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "b74694fd885d0f71a384d3fc84691397";

    #[test]
    fn itse_ilkimys_latin1_ja_otsakkeen_kuvanopeus() {
        // Tuotannon tiedoston alku (Windows-1252, CRLF, otsake 29.970, video 25 fps).
        let raw = b"{1}{1}29.970\r\n{2}{82}Tekstityksen versionumero: 1.1|P\xe4iv\xe4ys: 04.09.2010\r\n{342}{479}ITSE ILKIMYS\r\n";
        let vtt = to_vtt(&decode(raw), 25_000);
        assert!(vtt.starts_with("WEBVTT\n\n1\n00:00:00.067 --> 00:00:02.736\nTekstityksen versionumero: 1.1\nPäiväys: 04.09.2010\n\n"));
        // 342 / 29,97 = 11,411 s; 479 / 29,97 = 15,983 s.
        assert!(vtt.contains("2\n00:00:11.411 --> 00:00:15.983\nITSE ILKIMYS\n"));
    }

    #[test]
    fn ilman_otsaketta_videon_kuvanopeus() {
        let vtt = to_vtt("{250}{300}Hei", 25_000);
        assert!(vtt.contains("00:00:10.000 --> 00:00:12.000\nHei"));
        let vtt = to_vtt("{0}{0}23.976\n{24}{48}Hei", 25_000);
        assert!(vtt.contains("00:00:01.001 --> 00:00:02.002\nHei"));
    }

    #[test]
    fn muotoilu_kursiivi_ja_merkit() {
        let vtt = to_vtt("{1}{1}25\n{25}{50}{y:i}Kursiivi|tavallinen\n{75}{100}{Y:i}koko|vihje\n{125}{150}/viiva <ja> & {c:$0000FF}väri", 25_000);
        assert!(vtt.contains("<i>Kursiivi</i>\ntavallinen\n"));
        assert!(vtt.contains("<i>koko</i>\n<i>vihje</i>\n"));
        assert!(vtt.contains("<i>viiva &lt;ja&gt; &amp; väri</i>\n"));
    }

    #[test]
    fn puuttuva_loppu_ja_roskarivit() {
        let vtt = to_vtt("roskaa\n{25}{}Eka\n\n{50}{75}Toka\n{100}{90}Kolmas\n{125}{150}|", 25_000);
        assert!(vtt.contains("1\n00:00:01.000 --> 00:00:02.000\nEka\n"));
        assert!(vtt.contains("2\n00:00:02.000 --> 00:00:03.000\nToka\n"));
        assert!(vtt.contains("3\n00:00:04.000 --> 00:00:07.000\nKolmas\n"));
        assert!(!vtt.contains("\n4\n"));
    }

    #[test]
    fn utf8_ja_bom() {
        assert_eq!(decode("\u{feff}Päivä".as_bytes()), "Päivä");
        assert_eq!(decode(b"\x80 \x96 \xe4"), "€ – ä");
    }

    #[test]
    fn osoitteet() {
        let rest = format!("videos/{ID}/{ID}/Subtitles/0/0/Stream.vtt");
        let r = delivery_rest(&rest, 25_000).unwrap();
        assert_eq!(r, format!("videos/{ID}/{ID}/Subtitles/0/microdvd/25000/Stream.vtt"));
        assert_eq!(delivery_rest(&format!("videos/{ID}/{ID}/Subtitles/12/Stream.vtt?x=1"), 23_976).unwrap(), format!("videos/{ID}/{ID}/Subtitles/12/microdvd/23976/Stream.vtt"));
        assert!(delivery_rest(&format!("videos/{ID}/master.m3u8"), 25_000).is_none());
        let tail = r.split_once(&format!("videos/{ID}/")).unwrap().1;
        assert_eq!(parse_tail(tail), Some((ID.to_string(), 0, 25_000)));
        assert!(parse_tail(&format!("{ID}/Subtitles/0/microdvd/25000/Stream.srt")).is_none());
        assert!(parse_tail(&format!("{ID}/Subtitles/0/microdvd/9999999/Stream.vtt")).is_none());
    }

    /// Oikea tiedosto: `MICRODVD=<polku> cargo test -- --ignored todellinen --nocapture`.
    #[test]
    #[ignore]
    fn todellinen_tiedosto() {
        let p = std::env::var("MICRODVD").expect("MICRODVD=<polku>");
        let vtt = to_vtt(&decode(&std::fs::read(p).unwrap()), 25_000);
        std::fs::write("/tmp/microdvd_tulos.vtt", &vtt).unwrap();
        println!("vihjeitä {}", vtt.matches(" --> ").count());
    }

    #[test]
    fn kuvanopeus_virroista() {
        let s = vec![serde_json::json!({"Type": "Subtitle"}), serde_json::json!({"Type": "Video", "RealFrameRate": 23.976025})];
        assert_eq!(video_fps_milli(&s), 23_976);
        assert_eq!(video_fps_milli(&[]), DEFAULT_FPS_MILLI);
    }
}
