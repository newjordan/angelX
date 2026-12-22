//! S-tier pure-Rust SIMD resizing, zero-copy ROI cropping, and perceptual
//! SSIMULACRA2-guarded content-aware image encoding for all vision models.
//!
//! Uses only permissive pure-Rust crates (zero C dependencies):
//! - `fast_image_resize` (MIT/Apache-2.0): runtime-dispatched AVX2/AVX-512/SSE4.1/NEON Lanczos3/CatmullRom
//! - `png` (MIT/Apache-2.0): Chromium's SIMD PNG codec for crisp synthetic/UI/grid/mono images
//! - `mozjpeg-rs` (BSD-3-Clause): Mozilla trellis quantization + overshoot deringing + S444/S420
//! - `fast-ssim2` (BSD-2-Clause/MIT): SIMD SSIMULACRA2 perceptual quality verification

use crate::agent::club::Media;
use fast_image_resize::{
    FilterType as FirFilter, PixelType, ResizeAlg, ResizeOptions, Resizer,
    images::Image as FirImage,
};
use image::{DynamicImage, GrayImage, RgbImage};
use mozjpeg_rs::{Encoder as MozEncoder, Preset as MozPreset, Subsampling};

/// Normalized (`0.0..=1.0`) or pixel (`> 1.0`) crop rectangle `[x, y, w, h]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CropRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl CropRect {
    /// Resolve either normalized (`0.0..=1.0` when all four <= 1.0) or pixel coordinates
    /// into clamped integer pixel bounds `(x, y, w, h)` within `(img_w, img_h)`.
    pub(crate) fn resolve_pixels(self, img_w: u32, img_h: u32) -> Option<(u32, u32, u32, u32)> {
        if img_w == 0
            || img_h == 0
            || !self.x.is_finite()
            || !self.y.is_finite()
            || !self.w.is_finite()
            || !self.h.is_finite()
            || self.w <= 0.0
            || self.h <= 0.0
        {
            return None;
        }
        let normalized = self.x >= 0.0
            && self.y >= 0.0
            && self.x <= 1.0
            && self.y <= 1.0
            && self.w <= 1.0
            && self.h <= 1.0
            && (self.w < 1.0 || self.h < 1.0 || (self.x == 0.0 && self.y == 0.0));
        let (rx, ry, rw, rh) = if normalized {
            (
                (self.x * img_w as f64).round() as i64,
                (self.y * img_h as f64).round() as i64,
                (self.w * img_w as f64).round() as i64,
                (self.h * img_h as f64).round() as i64,
            )
        } else {
            (
                self.x.round() as i64,
                self.y.round() as i64,
                self.w.round() as i64,
                self.h.round() as i64,
            )
        };
        let x0 = rx.clamp(0, img_w.saturating_sub(1) as i64) as u32;
        let y0 = ry.clamp(0, img_h.saturating_sub(1) as i64) as u32;
        let max_w = img_w.saturating_sub(x0);
        let max_h = img_h.saturating_sub(y0);
        let w = (rw.max(1) as u32).min(max_w);
        let h = (rh.max(1) as u32).min(max_h);
        (w > 0 && h > 0).then_some((x0, y0, w, h))
    }
}

/// Target wire encoding profile tuned for VLM perceptual clarity vs token/byte cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EncodeProfile {
    /// Diagrams, UI screenshots, grids, boards, text, or monochrome sources.
    SharpSynthetic,
    /// Full-detail photographic frame or zoomed ROI crop.
    HighDetailPhoto,
    /// Multi-cell SmartCell overview sheet (balanced clarity + compact wire bytes).
    SmartCellSheet,
    /// Compact rolling history thumbnail strip.
    RollingCompact,
}

#[derive(Clone, Debug)]
pub(crate) struct EncodedResult {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub ssim2: Option<f64>,
    pub width: u32,
    pub height: u32,
}

impl EncodedResult {
    pub(crate) fn into_media(self, label: &str) -> Result<Media, String> {
        Media::image_from_bytes(&self.bytes, label)
    }
}

/// Resize an `RgbImage` using SIMD-accelerated Lanczos3 (downscale) or CatmullRom (upscale).
pub(crate) fn resize_rgb(src: &RgbImage, dst_w: u32, dst_h: u32) -> RgbImage {
    let dst_w = dst_w.max(1);
    let dst_h = dst_h.max(1);
    if src.width() == dst_w && src.height() == dst_h {
        return src.clone();
    }
    let src_view = match fast_image_resize::images::ImageRef::new(
        src.width(),
        src.height(),
        src.as_raw(),
        PixelType::U8x3,
    ) {
        Ok(v) => v,
        Err(_) => {
            return image::imageops::resize(
                src,
                dst_w,
                dst_h,
                image::imageops::FilterType::Lanczos3,
            );
        }
    };
    let mut dst_img = FirImage::new(dst_w, dst_h, PixelType::U8x3);
    let filter = if dst_w > src.width() || dst_h > src.height() {
        FirFilter::CatmullRom
    } else {
        FirFilter::Lanczos3
    };
    let opts = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(filter));
    let mut resizer = Resizer::new();
    if resizer.resize(&src_view, &mut dst_img, Some(&opts)).is_ok()
        && let Some(rgb) = RgbImage::from_raw(dst_w, dst_h, dst_img.into_vec())
    {
        return rgb;
    }
    image::imageops::resize(src, dst_w, dst_h, image::imageops::FilterType::Lanczos3)
}

/// Fit an `RgbImage` within `max_dim × max_dim` preserving aspect ratio (never upscales).
pub(crate) fn fit_rgb(src: &RgbImage, max_dim: u32) -> RgbImage {
    let (w, h) = (src.width(), src.height());
    let longest = w.max(h);
    if longest <= max_dim || max_dim == 0 {
        return src.clone();
    }
    let scale = max_dim as f64 / longest as f64;
    let nw = ((w as f64 * scale).round() as u32).max(1);
    let nh = ((h as f64 * scale).round() as u32).max(1);
    resize_rgb(src, nw, nh)
}

/// Cleanly upscale tiny raster images (`longest < 160`, e.g. 28x28 digits, 32x32 sprites,
/// small glyphs/badges) so ViT patch encoders (14-28px patches) receive crisp structure instead
/// of 1-4 smeared patches. Uses exact integer nearest-neighbor for `<= 64px` (zero ringing)
/// and SIMD CatmullRom for `65..159px`. Returns `(upscaled_image, integer_factor_or_0)`.
pub(crate) fn upscale_tiny_rgb(src: &RgbImage, target_min_dim: u32) -> Option<(RgbImage, u32)> {
    let (w, h) = (src.width(), src.height());
    let longest = w.max(h);
    if longest == 0 || longest >= 160 || target_min_dim <= longest {
        return None;
    }
    if longest <= 64 {
        let factor = (target_min_dim / longest).clamp(2, 8);
        let nw = w * factor;
        let nh = h * factor;
        let sraw = src.as_raw();
        let mut dst = vec![0u8; (nw as usize) * (nh as usize) * 3];
        for y in 0..nh as usize {
            let sy = y / factor as usize;
            let srow = sy * w as usize * 3;
            let drow = y * nw as usize * 3;
            for x in 0..nw as usize {
                let sx = x / factor as usize;
                let so = srow + sx * 3;
                let doff = drow + x * 3;
                dst[doff] = sraw[so];
                dst[doff + 1] = sraw[so + 1];
                dst[doff + 2] = sraw[so + 2];
            }
        }
        let img = RgbImage::from_raw(nw, nh, dst)?;
        Some((img, factor))
    } else {
        let scale = target_min_dim as f64 / longest as f64;
        let nw = ((w as f64 * scale).round() as u32).max(1);
        let nh = ((h as f64 * scale).round() as u32).max(1);
        Some((resize_rgb(src, nw, nh), 0))
    }
}

/// Crop `rect` from `src` and optionally zoom/fit so the longest edge lands in
/// `[min_zoom_dim, max_dim]` (capped at `4x` upscale to avoid blocky artifacts).
pub(crate) fn crop_and_zoom_rgb(
    src: &RgbImage,
    rect: CropRect,
    min_zoom_dim: u32,
    max_dim: u32,
) -> Option<(RgbImage, (u32, u32, u32, u32))> {
    let (x, y, w, h) = rect.resolve_pixels(src.width(), src.height())?;
    let cropped = image::imageops::crop_imm(src, x, y, w, h).to_image();
    let longest = w.max(h);
    let target_longest = if longest > max_dim && max_dim > 0 {
        max_dim
    } else if min_zoom_dim > 0 && longest < min_zoom_dim {
        min_zoom_dim.min(longest.saturating_mul(4))
    } else {
        longest
    };
    let out = if target_longest == longest {
        cropped
    } else {
        let scale = target_longest as f64 / longest as f64;
        let nw = ((w as f64 * scale).round() as u32).max(1);
        let nh = ((h as f64 * scale).round() as u32).max(1);
        resize_rgb(&cropped, nw, nh)
    };
    Some((out, (x, y, w, h)))
}

/// Parse standard JPEG APP1/Exif IFD0 Orientation tag (`0x0112`, values `1..=8`) in pure Rust
/// with zero external crates so phone photos NEVER arrive sideways or upside-down!
fn parse_jpeg_exif_orientation(raw: &[u8]) -> u16 {
    if raw.len() < 16 || raw[0] != 0xFF || raw[1] != 0xD8 {
        return 1;
    }
    let mut pos = 2usize;
    while pos + 4 <= raw.len() {
        if raw[pos] != 0xFF {
            break;
        }
        while pos < raw.len() && raw[pos] == 0xFF {
            pos += 1;
        }
        if pos >= raw.len() {
            break;
        }
        let marker = raw[pos];
        pos += 1;
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if pos + 2 > raw.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([raw[pos], raw[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > raw.len() {
            break;
        }
        if marker == 0xE1 && seg_len >= 16 && &raw[pos + 2..pos + 8] == b"Exif\0\0" {
            let tiff = &raw[pos + 8..pos + seg_len];
            if tiff.len() < 12 {
                return 1;
            }
            let le = match &tiff[0..2] {
                b"II" => true,
                b"MM" => false,
                _ => return 1,
            };
            let rd16 = |o: usize| -> u16 {
                if le {
                    u16::from_le_bytes([tiff[o], tiff[o + 1]])
                } else {
                    u16::from_be_bytes([tiff[o], tiff[o + 1]])
                }
            };
            let rd32 = |o: usize| -> u32 {
                if le {
                    u32::from_le_bytes([tiff[o], tiff[o + 1], tiff[o + 2], tiff[o + 3]])
                } else {
                    u32::from_be_bytes([tiff[o], tiff[o + 1], tiff[o + 2], tiff[o + 3]])
                }
            };
            let ifd0 = rd32(4) as usize;
            if ifd0 + 2 > tiff.len() {
                return 1;
            }
            let count = rd16(ifd0) as usize;
            for i in 0..count {
                let ent = ifd0 + 2 + i * 12;
                if ent + 12 > tiff.len() {
                    break;
                }
                if rd16(ent) == 0x0112 {
                    return rd16(ent + 8);
                }
            }
            return 1;
        }
        pos += seg_len;
    }
    1
}

/// Apply EXIF orientation `1..=8` cleanly onto an `RgbImage`.
fn apply_exif_orientation(img: RgbImage, orient: u16) -> RgbImage {
    match orient {
        2 => image::imageops::flip_horizontal(&img),
        3 => image::imageops::rotate180(&img),
        4 => image::imageops::flip_vertical(&img),
        5 => image::imageops::flip_horizontal(&image::imageops::rotate90(&img)),
        6 => image::imageops::rotate90(&img),
        7 => image::imageops::flip_horizontal(&image::imageops::rotate270(&img)),
        8 => image::imageops::rotate270(&img),
        _ => img,
    }
}

/// Decode bytes from disk/memory to `RgbImage` cleanly (handling PNG/JPEG/WebP/GIF via
/// `image` + `zune-jpeg` SIMD + `png 0.18`), with TWO critical real-world protections:
/// 1. **RGBA Adaptive Contrasting Matte**: prevents transparent PNGs with dark text/icons
///    stored over `(0,0,0,0)` from turning solid black-on-black!
/// 2. **EXIF Orientation Auto-Rotate**: ensures portrait phone JPEGs never arrive sideways!
/// Returns `(rgb, transformed)` where `transformed == true` if matte compositing or EXIF
/// rotation modified the pixels (so callers MUST NOT bypass re-encoding with raw disk bytes!).
pub(crate) fn decode_to_rgb_with_meta(raw: &[u8]) -> Result<(RgbImage, bool), String> {
    let dyn_img: DynamicImage =
        image::load_from_memory(raw).map_err(|e| format!("image decode failed: {e}"))?;
    let wire_safe_magic = raw.starts_with(b"\x89PNG\r\n\x1a\n")
        || raw.starts_with(b"\xFF\xD8\xFF")
        || (raw.len() >= 12 && &raw[0..4] == b"RIFF" && &raw[8..12] == b"WEBP")
        || raw.starts_with(b"GIF8");
    let mut transformed = !wire_safe_magic;
    let rgb = if dyn_img.color().has_alpha() {
        let rgba = dyn_img.to_rgba8();
        let bytes = rgba.as_raw();
        let mut has_trans = false;
        let mut op_luma_sum = 0u64;
        let mut op_cnt = 0u64;
        for px in bytes.chunks_exact(4) {
            let a = px[3];
            if a < 245 {
                has_trans = true;
            }
            if a >= 32 {
                let y = (54 * px[0] as u32 + 183 * px[1] as u32 + 19 * px[2] as u32) >> 8;
                op_luma_sum += y as u64;
                op_cnt += 1;
            }
        }
        if !has_trans {
            dyn_img.to_rgb8()
        } else {
            transformed = true;
            // Pick a contrasting matte: crisp white for dark foregrounds (text/LaTeX/icons),
            // dark slate for bright/white foregrounds!
            let mean_op = if op_cnt > 0 { op_luma_sum / op_cnt } else { 0 };
            let (mr, mg, mb): (u32, u32, u32) = if mean_op < 140 {
                (255, 255, 255)
            } else {
                (24, 28, 36)
            };
            let mut out =
                Vec::with_capacity((rgba.width() as usize) * (rgba.height() as usize) * 3);
            for px in bytes.chunks_exact(4) {
                let a = px[3] as u32;
                let inv = 255 - a;
                out.push(((px[0] as u32 * a + mr * inv + 127) / 255) as u8);
                out.push(((px[1] as u32 * a + mg * inv + 127) / 255) as u8);
                out.push(((px[2] as u32 * a + mb * inv + 127) / 255) as u8);
            }
            RgbImage::from_raw(rgba.width(), rgba.height(), out)
                .unwrap_or_else(|| dyn_img.to_rgb8())
        }
    } else {
        dyn_img.to_rgb8()
    };
    let orient = parse_jpeg_exif_orientation(raw);
    if orient > 1 && orient <= 8 {
        transformed = true;
        Ok((apply_exif_orientation(rgb, orient), transformed))
    } else {
        Ok((rgb, transformed))
    }
}

pub(crate) fn decode_to_rgb(raw: &[u8]) -> Result<RgbImage, String> {
    decode_to_rgb_with_meta(raw).map(|(rgb, _)| rgb)
}

/// True when every sampled pixel has `R == G == B`.
pub(crate) fn is_monochrome_rgb(img: &RgbImage) -> bool {
    let raw = img.as_raw();
    let step = (raw.len() / 3 / 4096).max(1) * 3;
    let mut i = 0;
    while i + 2 < raw.len() {
        if raw[i] != raw[i + 1] || raw[i + 1] != raw[i + 2] {
            return false;
        }
        i += step;
    }
    true
}

/// Compute perceptual SSIMULACRA2 score (`<= 100.0`, higher = closer to identical)
/// between two equal-sized `RgbImage`s using SIMD `fast-ssim2`.
/// Downscales large inputs to `<= max_side` so scoring completes in a few ms.
pub(crate) fn ssim2_score(a: &RgbImage, b: &RgbImage, max_side: u32) -> Option<f64> {
    if a.width() != b.width() || a.height() != b.height() || a.width() < 8 || a.height() < 8 {
        return None;
    }
    let (a_ref, b_ref);
    let (img_a, img_b) = if max_side > 0 && a.width().max(a.height()) > max_side {
        a_ref = fit_rgb(a, max_side);
        b_ref = fit_rgb(b, max_side);
        (&a_ref, &b_ref)
    } else {
        (a, b)
    };
    if img_a.width() < 8 || img_a.height() < 8 {
        return None;
    }
    let stride = img_a.width() as usize * 3;
    let va = fast_ssim2::PixelView::new(
        img_a.as_raw(),
        img_a.width(),
        img_a.height(),
        stride,
        fast_ssim2::PixelFormat::RGB8_SRGB,
    )
    .ok()?;
    let vb = fast_ssim2::PixelView::new(
        img_b.as_raw(),
        img_b.width(),
        img_b.height(),
        stride,
        fast_ssim2::PixelFormat::RGB8_SRGB,
    )
    .ok()?;
    fast_ssim2::compute_ssimulacra2(&va, &vb).ok()
}

/// Encode `RgbImage` as fast SIMD PNG (8-bit Gray when monochrome, RGB otherwise).
pub(crate) fn encode_png(img: &RgbImage, monochrome: bool) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, img.width(), img.height());
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Balanced);
    encoder.set_filter(png::Filter::Adaptive);
    if monochrome {
        encoder.set_color(png::ColorType::Grayscale);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("png header: {e}"))?;
        let gray: Vec<u8> = img.pixels().map(|p| p[0]).collect();
        writer
            .write_image_data(&gray)
            .map_err(|e| format!("png write: {e}"))?;
    } else {
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("png header: {e}"))?;
        writer
            .write_image_data(img.as_raw())
            .map_err(|e| format!("png write: {e}"))?;
    }
    Ok(out)
}

/// Encode `RgbImage` with pure-Rust `mozjpeg-rs` (trellis quantization + overshoot deringing).
pub(crate) fn encode_mozjpeg(
    img: &RgbImage,
    quality: u8,
    subsampling: Subsampling,
    progressive: bool,
) -> Result<Vec<u8>, String> {
    let preset = if progressive {
        MozPreset::ProgressiveSmallest
    } else {
        MozPreset::BaselineFastest
    };
    MozEncoder::new(preset)
        .quality(quality)
        .subsampling(subsampling)
        .encode_rgb(img.as_raw(), img.width(), img.height())
        .map_err(|e| format!("mozjpeg encode: {e}"))
}

/// Encode `RgbImage` using content-aware PNG vs MozJPEG S444/S420 with SSIMULACRA2 quality guard.
///
/// Respects optional `ANGEL_VISION_FORMAT=png|jpeg|auto` (default `auto`).
/// Every returned payload is standard `image/png` or `image/jpeg`, 100% universally
/// compatible with all vision APIs (Kimi, DeepSeek, GLM, Meta, OpenAI, Anthropic, Gemini, vLLM).
pub(crate) fn encode_smart(
    img: &RgbImage,
    profile: EncodeProfile,
) -> Result<EncodedResult, String> {
    let mono = is_monochrome_rgb(img);
    let force_fmt = std::env::var("ANGEL_VISION_FORMAT")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();

    if force_fmt == "png" {
        let bytes = encode_png(img, mono)?;
        return Ok(EncodedResult {
            bytes,
            mime: "image/png",
            ssim2: Some(100.0),
            width: img.width(),
            height: img.height(),
        });
    }

    let (init_q, min_q, target_bytes, ssim_floor, subsampling, try_png_first) = match profile {
        EncodeProfile::SharpSynthetic => (90u8, 84u8, 220 * 1024, 86.0f64, Subsampling::S444, true),
        EncodeProfile::HighDetailPhoto => {
            (86u8, 78u8, 180 * 1024, 83.0f64, Subsampling::S444, false)
        }
        EncodeProfile::SmartCellSheet => (84u8, 74u8, 200 * 1024, 78.0f64, Subsampling::S444, mono),
        EncodeProfile::RollingCompact => (76u8, 68u8, 70 * 1024, 70.0f64, Subsampling::S420, false),
    };

    let sub = if mono { Subsampling::Gray } else { subsampling };

    if force_fmt != "jpeg" && try_png_first {
        if let Ok(png_bytes) = encode_png(img, mono) {
            if png_bytes.len() <= target_bytes {
                return Ok(EncodedResult {
                    bytes: png_bytes,
                    mime: "image/png",
                    ssim2: Some(100.0),
                    width: img.width(),
                    height: img.height(),
                });
            }
            // Large synthetic image: only switch to 4:4:4 MozJPEG if substantially smaller
            // AND perceptually clean under SSIMULACRA2.
            if let Ok(jpg) = encode_mozjpeg(img, init_q, sub, true)
                && jpg.len() * 100 < png_bytes.len() * 68
                && let Ok(decoded) = decode_to_rgb(&jpg)
            {
                let score = ssim2_score(img, &decoded, 512);
                if score.is_none_or(|s| s >= ssim_floor) {
                    return Ok(EncodedResult {
                        bytes: jpg,
                        mime: "image/jpeg",
                        ssim2: score,
                        width: img.width(),
                        height: img.height(),
                    });
                }
            }
            return Ok(EncodedResult {
                bytes: png_bytes,
                mime: "image/png",
                ssim2: Some(100.0),
                width: img.width(),
                height: img.height(),
            });
        }
    }

    // Photographic / SmartCell JPEG path with SSIMULACRA2 verification and adaptive size floor.
    let mut best_bytes = encode_mozjpeg(img, init_q, sub, true)?;
    let mut best_score = decode_to_rgb(&best_bytes)
        .ok()
        .and_then(|d| ssim2_score(img, &d, 512));

    // If still above target byte budget and quality has headroom, step down once and verify SSIM2.
    if best_bytes.len() > target_bytes && init_q > min_q {
        let lower_q = ((init_q as u16 + min_q as u16) / 2) as u8;
        if let Ok(cand) = encode_mozjpeg(img, lower_q, sub, true)
            && cand.len() < best_bytes.len()
            && let Ok(decoded) = decode_to_rgb(&cand)
        {
            let cand_score = ssim2_score(img, &decoded, 512);
            if cand_score.is_none_or(|s| s >= ssim_floor) {
                best_bytes = cand;
                best_score = cand_score;
            }
        }
    }

    // Small images can actually be smaller AND lossless as PNG; check when under 96 KB.
    if force_fmt != "jpeg"
        && best_bytes.len() < 96 * 1024
        && img.width().max(img.height()) <= 640
        && let Ok(png_bytes) = encode_png(img, mono)
        && png_bytes.len() <= best_bytes.len()
    {
        return Ok(EncodedResult {
            bytes: png_bytes,
            mime: "image/png",
            ssim2: Some(100.0),
            width: img.width(),
            height: img.height(),
        });
    }

    Ok(EncodedResult {
        bytes: best_bytes,
        mime: "image/jpeg",
        ssim2: best_score,
        width: img.width(),
        height: img.height(),
    })
}

/// Optional deterministic image enhancement for dark, blurry, or faint-detail crops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EnhanceMode {
    None,
    Sharpen,
    Contrast,
    Edges,
    Night,
}

impl EnhanceMode {
    pub(crate) fn parse(s: Option<&str>) -> Self {
        match s.unwrap_or("").trim().to_ascii_lowercase().as_str() {
            "sharpen" => Self::Sharpen,
            "contrast" | "auto" | "clahe" => Self::Contrast,
            "edges" | "edge" => Self::Edges,
            "night" | "lowlight" | "dark" => Self::Night,
            _ => Self::None,
        }
    }
}

/// Apply pure-Rust enhancement to an `RgbImage` (unsharp mask, 2nd–98th percentile contrast stretch,
/// Sobel edge highlight overlay, or smooth low-light gamma lift).
pub(crate) fn enhance_rgb(src: &RgbImage, mode: EnhanceMode) -> RgbImage {
    match mode {
        EnhanceMode::None => src.clone(),
        EnhanceMode::Night => {
            // Smooth gamma lift (0.55) + gentle shadow-safe stretch for dark movies/horror games/dim UIs.
            let mut lut = [0u8; 256];
            for (i, slot) in lut.iter_mut().enumerate() {
                let norm = i as f32 / 255.0;
                *slot = (norm.powf(0.55) * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            let out: Vec<u8> = src.as_raw().iter().map(|&b| lut[b as usize]).collect();
            let lifted =
                RgbImage::from_raw(src.width(), src.height(), out).unwrap_or_else(|| src.clone());
            enhance_rgb(&lifted, EnhanceMode::Contrast)
        }
        EnhanceMode::Contrast => {
            let mut hist = [0u64; 256];
            let raw = src.as_raw();
            let px_n = (src.width() as u64) * (src.height() as u64);
            if px_n == 0 {
                return src.clone();
            }
            for chunk in raw.chunks_exact(3) {
                let y = ((54 * chunk[0] as u32 + 183 * chunk[1] as u32 + 19 * chunk[2] as u32) >> 8)
                    as usize;
                hist[y.min(255)] += 1;
            }
            let lo_target = (px_n / 50).max(1);
            let hi_target = px_n.saturating_sub(lo_target);
            let mut acc = 0u64;
            let mut lo = 0u8;
            let mut hi = 255u8;
            let mut set_lo = false;
            for (v, &c) in hist.iter().enumerate() {
                acc += c;
                if !set_lo && acc >= lo_target {
                    lo = v as u8;
                    set_lo = true;
                }
                if acc >= hi_target {
                    hi = v as u8;
                    break;
                }
            }
            if hi <= lo.saturating_add(8) {
                return src.clone();
            }
            let scale = 255.0 / (hi - lo) as f32;
            let mut out = raw.to_vec();
            for b in &mut out {
                *b = ((*b as f32 - lo as f32) * scale).clamp(0.0, 255.0) as u8;
            }
            RgbImage::from_raw(src.width(), src.height(), out).unwrap_or_else(|| src.clone())
        }
        EnhanceMode::Sharpen => {
            let (w, h) = (src.width() as usize, src.height() as usize);
            if w < 3 || h < 3 {
                return src.clone();
            }
            let raw = src.as_raw();
            let mut out = raw.to_vec();
            let stride = w * 3;
            for y in 1..(h - 1) {
                for x in 1..(w - 1) {
                    let o = y * stride + x * 3;
                    for c in 0..3 {
                        let center = raw[o + c] as i32;
                        let blur = (raw[o - stride + c] as i32
                            + raw[o + stride + c] as i32
                            + raw[o - 3 + c] as i32
                            + raw[o + 3 + c] as i32)
                            / 4;
                        let sharp = center + ((center - blur) * 6) / 5;
                        out[o + c] = sharp.clamp(0, 255) as u8;
                    }
                }
            }
            RgbImage::from_raw(src.width(), src.height(), out).unwrap_or_else(|| src.clone())
        }
        EnhanceMode::Edges => {
            let (w, h) = (src.width() as usize, src.height() as usize);
            if w < 3 || h < 3 {
                return src.clone();
            }
            let gray = rgb_to_gray(src);
            let graw = gray.as_raw();
            let raw = src.as_raw();
            let mut out = raw.to_vec();
            for y in 1..(h - 1) {
                for x in 1..(w - 1) {
                    let gx = (graw[y * w + x + 1] as i32 - graw[y * w + x - 1] as i32).abs();
                    let gy = (graw[(y + 1) * w + x] as i32 - graw[(y - 1) * w + x] as i32).abs();
                    let mag = (gx + gy).min(255);
                    let o = (y * w + x) * 3;
                    if mag >= 40 {
                        // Crisp cyan edge accent blended onto dimmed source for structural reading.
                        out[o] = ((raw[o] as i32) / 3).min(255) as u8;
                        out[o + 1] = ((raw[o + 1] as i32 / 2) + (mag * 3 / 4)).min(255) as u8;
                        out[o + 2] = ((raw[o + 2] as i32 / 2) + mag).min(255) as u8;
                    } else {
                        out[o] = (raw[o] as u16 * 3 / 4) as u8;
                        out[o + 1] = (raw[o + 1] as u16 * 3 / 4) as u8;
                        out[o + 2] = (raw[o + 2] as u16 * 3 / 4) as u8;
                    }
                }
            }
            RgbImage::from_raw(src.width(), src.height(), out).unwrap_or_else(|| src.clone())
        }
    }
}

/// Convert `RgbImage` to `GrayImage` using standard Rec.709 integer luma weights.
pub(crate) fn rgb_to_gray(img: &RgbImage) -> GrayImage {
    let mut out = GrayImage::new(img.width(), img.height());
    let src = img.as_raw();
    let dst = out.as_mut();
    for (i, px) in dst.iter_mut().enumerate() {
        let b = i * 3;
        let r = src[b] as u32;
        let g = src[b + 1] as u32;
        let bl = src[b + 2] as u32;
        *px = ((54 * r + 183 * g + 19 * bl) >> 8) as u8;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn codec_simd_resize_and_crop_roundtrip() {
        let mut img = RgbImage::new(160, 120);
        for y in 0..120 {
            for x in 0..160 {
                let c = if ((x / 20) + (y / 20)) % 2 == 0 {
                    240
                } else {
                    30
                };
                img.put_pixel(x, y, Rgb([c, c, c]));
            }
        }
        let down = resize_rgb(&img, 80, 60);
        assert_eq!((down.width(), down.height()), (80, 60));

        let (zoom, box_px) = crop_and_zoom_rgb(
            &img,
            CropRect {
                x: 0.25,
                y: 0.25,
                w: 0.5,
                h: 0.5,
            },
            160,
            512,
        )
        .expect("crop");
        assert_eq!(box_px, (40, 30, 80, 60));
        assert_eq!(zoom.width(), 160);
        assert_eq!(zoom.height(), 120);

        let enc = encode_smart(&img, EncodeProfile::SharpSynthetic).expect("encode");
        assert_eq!(enc.mime, "image/png");
        assert_eq!(enc.ssim2, Some(100.0));
    }

    #[test]
    fn codec_mozjpeg_photo_hits_ssim2_guard() {
        let mut img = RgbImage::new(256, 256);
        for y in 0..256u32 {
            for x in 0..256u32 {
                let r = ((x.wrapping_mul(3) ^ y.wrapping_mul(5)) & 0xff) as u8;
                let g = ((x + y) / 2) as u8;
                let b = (255 - y) as u8;
                img.put_pixel(x, y, Rgb([r, g, b]));
            }
        }
        let enc = encode_smart(&img, EncodeProfile::HighDetailPhoto).expect("encode");
        assert!(!enc.bytes.is_empty());
        if let Some(s) = enc.ssim2 {
            assert!(s >= 80.0, "expected SSIMULACRA2 >= 80, got {s}");
        }
    }

    #[test]
    fn codec_upscales_tiny_raster_cleanly_without_blur() {
        let mut tiny = RgbImage::from_pixel(28, 28, Rgb([0, 0, 0]));
        for y in 6..22 {
            tiny.put_pixel(14, y, Rgb([255, 255, 255]));
        }
        let (up, factor) = upscale_tiny_rgb(&tiny, 224).expect("upscale 28x28");
        assert_eq!(factor, 8);
        assert_eq!((up.width(), up.height()), (224, 224));
        assert_eq!(up.get_pixel(14 * 8 + 4, 10 * 8 + 4), &Rgb([255, 255, 255]));
        let enc = encode_smart(&up, EncodeProfile::SharpSynthetic).expect("encode");
        assert_eq!(enc.mime, "image/png");
        assert!(
            enc.bytes.len() < 4096,
            "tiny upscaled PNG should stay tiny, got {}",
            enc.bytes.len()
        );
    }
}
