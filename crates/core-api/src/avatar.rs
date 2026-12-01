//! Profiilikuvat (beta.8, pyyntö 20.10.2026: "oma kuva siihen pyöreään, joka näkyy kun
//! kirjautuu sisään ja oikeassa ylänurkassa").
//!
//! Selain rajaa ja pienentää kuvan jo ennen lähetystä, mutta ydin ei luota siihen: kuva
//! puretaan rajoitetusti (koko, muisti), käännetään EXIF-suunnan mukaan, rajataan neliöksi,
//! pienennetään 256 × 256:een ja koodataan uudelleen JPEGiksi. Talteen jää vain uusi kuva,
//! ei alkuperäistä tiedostoa eikä sen metatietoja. Kuvat näkyvät vain saman tilin profiileille.

use std::{collections::HashMap, io::Cursor};

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, Rgb, RgbImage, codecs::jpeg::JpegEncoder,
    imageops::FilterType,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    auth::session::Auth,
    db::{self, Profile},
    error::{AppError, AppResult},
    state::AppState,
};

/// Tallennettavan kuvan sivun pituus pikseleinä.
pub const SIZE: u32 = 256;
const MIN_SIDE: u32 = 64;
const MAX_SIDE: u32 = 6000;

/// Profiilin kuvan osoite; versio vaihtuu, kun kuva vaihtuu (pitkä välimuisti).
pub fn url(profile_id: Uuid, version: i64) -> String {
    format!("/api/profiles/{profile_id}/avatar?v={version}")
}

/// Profiili JSONina kuvan osoitteen kanssa (`avatar`: osoite tai null).
pub fn profile_json(p: &Profile, version: Option<i64>) -> Value {
    let mut v = serde_json::to_value(p).expect("profiili on JSONia");
    v["avatar"] = json!(version.map(|ver| url(p.id, ver)));
    v
}

pub async fn versions(state: &AppState, account_id: Uuid) -> HashMap<Uuid, i64> {
    match db::avatar_versions(&state.db, account_id).await {
        Ok(rows) => rows.into_iter().collect(),
        Err(e) => {
            tracing::warn!(virhe = %e, "profiilikuvien versioita ei saatu");
            HashMap::new()
        }
    }
}

/// Kuva tallennettavaan muotoon. Virhe on käyttäjälle näytettävä syy.
pub fn normalize(bytes: &[u8]) -> Result<Vec<u8>, &'static str> {
    const UNREADABLE: &str = "kuvaa ei voitu lukea";
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|_| UNREADABLE)?;
    if !matches!(reader.format(), Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP)) {
        return Err("kuvan pitää olla JPEG, PNG tai WebP");
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(160 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| UNREADABLE)?;
    let (w, h) = decoder.dimensions();
    if w < MIN_SIDE || h < MIN_SIDE {
        return Err("kuva on liian pieni (vähintään 64 × 64 pikseliä)");
    }
    if w > MAX_SIDE || h > MAX_SIDE {
        return Err("kuva on liian suuri");
    }
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder).map_err(|_| UNREADABLE)?;
    img.apply_orientation(orientation);
    let (w, h) = (img.width(), img.height());
    let side = w.min(h);
    let square = img.crop_imm((w - side) / 2, (h - side) / 2, side, side);
    let small = square.resize_exact(SIZE, SIZE, FilterType::Lanczos3).to_rgba8();
    // Läpinäkyvät kohdat valkoista taustaa vasten (JPEGissä ei ole läpinäkyvyyttä).
    let rgb = RgbImage::from_fn(SIZE, SIZE, |x, y| {
        let p = small.get_pixel(x, y).0;
        let a = u32::from(p[3]);
        let mix = |c: u8| ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
        Rgb([mix(p[0]), mix(p[1]), mix(p[2])])
    });
    let mut out = Vec::with_capacity(32 * 1024);
    JpegEncoder::new_with_quality(&mut out, 85).encode_image(&rgb).map_err(|_| UNREADABLE)?;
    Ok(out)
}

/// Saako kirjautunut muuttaa profiilin kuvaa: pääprofiili (PIN tuore) kaikille profiileille,
/// aikuinen omalleen. Lapsen kuvan vaihtaa pääprofiili.
fn may_edit(auth: &Auth, target: &Profile) -> AppResult<()> {
    match &auth.profile {
        Some(p) if p.id == target.id && p.kind != "child" => Ok(()),
        _ => auth.require_owner_fresh().map(|_| ()),
    }
}

async fn target(state: &AppState, auth: &Auth, profile_id: Uuid) -> AppResult<Profile> {
    db::get_profile(&state.db, auth.account.id, profile_id).await?.ok_or(AppError::NotFound)
}

pub async fn get(State(state): State<AppState>, auth: Auth, Path(profile_id): Path<Uuid>) -> AppResult<Response> {
    let (image, _) = db::get_avatar(&state.db, auth.account.id, profile_id).await?.ok_or(AppError::NotFound)?;
    let mut res = (StatusCode::OK, image).into_response();
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
    // Osoitteessa on versio: kuvan vaihtuessa osoite vaihtuu.
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=31536000, immutable"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Ok(res)
}

pub async fn put(
    State(state): State<AppState>,
    auth: Auth,
    Path(profile_id): Path<Uuid>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let p = target(&state, &auth, profile_id).await?;
    may_edit(&auth, &p)?;
    let ctype = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("");
    if !matches!(ctype.split(';').next().map(str::trim), Some("image/jpeg" | "image/png" | "image/webp")) {
        return Err(AppError::BadRequest("kuvan pitää olla JPEG, PNG tai WebP".into()));
    }
    let image = tokio::task::spawn_blocking(move || normalize(&body))
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("kuvan käsittely keskeytyi: {e}")))?
        .map_err(|m| AppError::BadRequest(m.into()))?;
    db::set_avatar(&state.db, p.id, &image).await?;
    db::audit(&state.db, Some(auth.account.id), Some(p.id), "profile_avatar", json!({ "bytes": image.len() })).await;
    let version = db::get_avatar(&state.db, auth.account.id, p.id).await?.map(|(_, v)| v);
    Ok(Json(profile_json(&p, version)))
}

pub async fn delete(State(state): State<AppState>, auth: Auth, Path(profile_id): Path<Uuid>) -> AppResult<Json<Value>> {
    let p = target(&state, &auth, profile_id).await?;
    may_edit(&auth, &p)?;
    if db::delete_avatar(&state.db, p.id).await? {
        db::audit(&state.db, Some(auth.account.id), Some(p.id), "profile_avatar_delete", json!({})).await;
    }
    Ok(Json(profile_json(&p, None)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba, RgbaImage};

    fn png(w: u32, h: u32, f: impl Fn(u32, u32) -> Rgba<u8>) -> Vec<u8> {
        let img: RgbaImage = ImageBuffer::from_fn(w, h, f);
        let mut out = Vec::new();
        DynamicImage::ImageRgba8(img).write_to(&mut Cursor::new(&mut out), ImageFormat::Png).unwrap();
        out
    }

    #[test]
    fn profiilikuva() {
        // Leveä kuva: vasen puoli punainen, oikea sininen, keskellä läpinäkyvä raita.
        let src = png(600, 300, |x, _| match x {
            0..290 => Rgba([200, 30, 30, 255]),
            290..310 => Rgba([0, 0, 0, 0]),
            _ => Rgba([30, 30, 200, 255]),
        });
        let out = normalize(&src).unwrap();
        assert_eq!(&out[..2], &[0xFF, 0xD8], "JPEG");
        let img = image::load_from_memory_with_format(&out, ImageFormat::Jpeg).unwrap().to_rgb8();
        assert_eq!(img.dimensions(), (SIZE, SIZE));
        // Keskeltä rajattu neliö (x 150–450): vasen reuna punainen, oikea sininen, keskellä valkoinen.
        let l = img.get_pixel(10, 128).0;
        let r = img.get_pixel(SIZE - 10, 128).0;
        let c = img.get_pixel(SIZE / 2, 128).0;
        assert!(l[0] > 150 && l[2] < 90, "{l:?}");
        assert!(r[2] > 150 && r[0] < 90, "{r:?}");
        assert!(c.iter().all(|&v| v > 200), "{c:?}");
        assert!(out.len() < 64 * 1024);
    }

    #[test]
    fn profiilikuva_hylataan() {
        assert!(normalize(b"ei kuva").is_err());
        assert_eq!(normalize(&png(32, 32, |_, _| Rgba([1, 2, 3, 255]))), Err("kuva on liian pieni (vähintään 64 × 64 pikseliä)"));
        // GIF ei kelpaa, vaikka se olisi kuva (tunnistetaan alkutavuista).
        assert_eq!(normalize(b"GIF89a\x50\x00\x50\x00\x00\x00\x00;"), Err("kuvan pitää olla JPEG, PNG tai WebP"));
        assert_eq!(url(Uuid::nil(), 5), "/api/profiles/00000000-0000-0000-0000-000000000000/avatar?v=5");
    }
}
