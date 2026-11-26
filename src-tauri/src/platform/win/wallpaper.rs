//! Wallpaper-sampling material (docs/04 §3, 方案 4).
//!
//! Native blur cannot coexist with the per-pixel transparency a floating card
//! needs (see `backdrop.rs`), so the frost is synthesised instead: crop the
//! wallpaper where the card sits, downscale, blur, tint, and hand the WebView a
//! PNG data URL to use as the card background.
//!
//! The decoded wallpaper is cached: re-cropping on every drag settle must not
//! re-decode a 4K JPEG.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use anyhow::{anyhow, Context, Result};
use base64::Engine as _;
use image::{imageops, DynamicImage};
use serde::Serialize;

use super::monitor::MonitorInfo;
use super::registry;

/// Target longest edge of the sampled texture, in pixels. The card is at most
/// 360 logical px wide, so half resolution + blur is indistinguishable from full.
const MAX_EDGE: u32 = 640;

/// Blur radius on the downscaled crop. Comparable to ~20px at 1:1.
const BLUR_SIGMA: f32 = 5.0;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    pub data_url: String,
    pub took_ms: u64,
    pub width: u32,
    pub height: u32,
    pub source: String,
    /// Mean perceived luminance (0..1) of the tinted crop. The frontend uses it
    /// to flip the text colour, so the card can stay see-through on dark paper.
    pub luminance: f32,
}

struct Cache {
    path: PathBuf,
    /// Modification time, so a wallpaper change invalidates the cache.
    stamp: Option<std::time::SystemTime>,
    image: DynamicImage,
}

static CACHE: OnceLock<Mutex<Option<Cache>>> = OnceLock::new();

/// Current wallpaper file. `IDesktopWallpaper` would also cover slideshows and
/// per-monitor pictures; the registry value handles the common single-image case.
pub fn wallpaper_path() -> Option<PathBuf> {
    if let Some(raw) = registry::read_string(r"Control Panel\Desktop", "WallPaper") {
        let candidate = PathBuf::from(raw);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    // What Windows writes when the source image is a slideshow/theme asset.
    let transcoded = std::env::var_os("APPDATA").map(|base| {
        PathBuf::from(base).join(r"Microsoft\Windows\Themes\TranscodedWallpaper")
    })?;
    transcoded.is_file().then_some(transcoded)
}

fn load(path: &PathBuf) -> Result<DynamicImage> {
    let stamp = std::fs::metadata(path).and_then(|meta| meta.modified()).ok();
    let cache = CACHE.get_or_init(|| Mutex::new(None));

    {
        let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cached) = guard.as_ref() {
            if &cached.path == path && cached.stamp == stamp {
                return Ok(cached.image.clone());
            }
        }
    }

    // `image::open` infers the format from the file extension, and Windows'
    // `TranscodedWallpaper` has none — sniff the header instead.
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let image = image::load_from_memory(&bytes).with_context(|| format!("decode {}", path.display()))?;
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(Cache {
        path: path.clone(),
        stamp,
        image: image.clone(),
    });
    Ok(image)
}

/// Samples the wallpaper region behind a card.
///
/// `card` is the card rectangle in physical screen pixels: `(left, top, right, bottom)`.
pub fn sample(card: (i32, i32, i32, i32), monitor: &MonitorInfo, dark: bool) -> Result<Sample> {
    let started = std::time::Instant::now();

    let path = wallpaper_path().ok_or_else(|| anyhow!("no wallpaper configured"))?;
    let image = load(&path)?;
    let source = path.display().to_string();

    let img_w = image.width() as f64;
    let img_h = image.height() as f64;
    let mon_w = monitor.width().max(1) as f64;
    let mon_h = monitor.height().max(1) as f64;

    // Windows' default "fill" fit: scale to cover, centre, crop the overflow.
    let cover = (img_w / mon_w).max(img_h / mon_h);
    let disp_w = img_w / cover;
    let disp_h = img_h / cover;
    let offset_x = (mon_w - disp_w) / 2.0;
    let offset_y = (mon_h - disp_h) / 2.0;

    let (left, top, right, bottom) = card;
    let card_x = (left - monitor.left) as f64;
    let card_y = (top - monitor.top) as f64;
    let card_w = (right - left).max(1) as f64;
    let card_h = (bottom - top).max(1) as f64;

    let src_x = ((card_x - offset_x) * cover).max(0.0);
    let src_y = ((card_y - offset_y) * cover).max(0.0);
    let src_w = (card_w * cover).min(img_w - src_x).max(1.0);
    let src_h = (card_h * cover).min(img_h - src_y).max(1.0);

    let cropped = imageops::crop_imm(
        &image,
        src_x as u32,
        src_y as u32,
        src_w as u32,
        src_h as u32,
    )
    .to_image();

    // Half-resolution target: the blur hides the downsample completely, so a
    // nearest-neighbour resize is fine and much cheaper than a triangle filter.
    let target_w = ((card_w / 2.0) as u32).clamp(32, MAX_EDGE);
    let target_h = ((card_h / 2.0) as u32).clamp(32, MAX_EDGE);
    let resized = imageops::resize(&cropped, target_w, target_h, imageops::FilterType::Nearest);
    let blurred = imageops::blur(&resized, BLUR_SIGMA);
    let tinted = tint(blurred, dark);
    let luminance = mean_luminance(&tinted);

    // The texture is blurred, so compression ratio matters more than quality.
    let mut png: Vec<u8> = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new_with_quality(
        std::io::Cursor::new(&mut png),
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Sub,
    );
    tinted
        .write_with_encoder(encoder)
        .context("encode wallpaper crop")?;

    let encoded = base64::engine::general_purpose::STANDARD.encode(&png);
    let took_ms = started.elapsed().as_millis() as u64;

    tracing::debug!(
        took_ms,
        bytes = png.len(),
        size = format!("{target_w}x{target_h}"),
        "wallpaper sample"
    );

    Ok(Sample {
        data_url: format!("data:image/png;base64,{encoded}"),
        took_ms,
        width: target_w,
        height: target_h,
        source,
        luminance,
    })
}

/// Rec. 709 luma over a subsampled grid — good enough to pick text contrast.
fn mean_luminance(image: &image::RgbaImage) -> f32 {
    let mut sum = 0f32;
    let mut count = 0u32;
    for pixel in image.pixels().step_by(7) {
        let r = pixel[0] as f32;
        let g = pixel[1] as f32;
        let b = pixel[2] as f32;
        sum += (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0;
        count += 1;
    }
    if count == 0 {
        0.5
    } else {
        sum / count as f32
    }
}

/// Lifts (light theme) or sinks (dark theme) the crop so text stays readable,
/// and bakes in the glass grain.
///
/// The grain used to be a tiled `feTurbulence` SVG in CSS. That filter is
/// rasterised on the CPU every time the card repaints, which costs far more than
/// it looks: a 1 Hz text tick made DWM/WebView re-raster ~93k pixels of noise.
/// Baking it into the (already blurred) texture is free at render time.
fn tint(mut image: image::RgbaImage, dark: bool) -> image::RgbaImage {
    let (tr, tg, tb, strength) = if dark {
        (10.0f32, 10.0, 12.0, 0.10f32)
    } else {
        (255.0f32, 255.0, 255.0, 0.03f32)
    };
    let keep = 1.0 - strength;
    let grain = if dark { 9.0f32 } else { 7.0f32 };

    // Cheap deterministic noise: no dependency, stable across samples so a card
    // does not shimmer when its crop is re-taken after a drag.
    let mut seed: u32 = 0x9E37_79B9;

    for pixel in image.pixels_mut() {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let noise = ((seed >> 8) & 0xFF) as f32 / 255.0 - 0.5;

        let r = pixel[0] as f32 * keep + tr * strength + noise * grain;
        let g = pixel[1] as f32 * keep + tg * strength + noise * grain;
        let b = pixel[2] as f32 * keep + tb * strength + noise * grain;
        pixel[0] = r.clamp(0.0, 255.0) as u8;
        pixel[1] = g.clamp(0.0, 255.0) as u8;
        pixel[2] = b.clamp(0.0, 255.0) as u8;
        pixel[3] = 255;
    }
    image
}
