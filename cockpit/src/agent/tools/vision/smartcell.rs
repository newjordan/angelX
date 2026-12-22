//! Highlight/Prune SmartCell Grid, Perceptual Diff Cards, Coordinate Grid Probes,
//! and Rolling Linked-Cell Session Compression for all vision models.
//!
//! Core capabilities:
//! 1. **Prune noise/static cells**: collapses redundant/near-identical linked frames
//!    (`SSIMULACRA2 >= 93` & `L1 MAD < 1.8`) into compact range badges (`[#0..44 static x45, 99% conf]`).
//! 2. **Highlight salient cells**: non-occluding crisp bitmap HUD gutter above each cell with
//!    color-coded role badges (`ANCHOR`, `PEAK`, `DELTA`, `ZOOM`, `CONTEXT`) and optional ROI callout.
//! 3. **Auto-ROI Zoom & Perceptual Diff Cells**: injects Lanczos3 zoomed crops around active regions
//!    or amplified diff cards directly into the SmartCell strip.
//! 4. **Rolling Linked-Cell Session & Cache-Safe Compaction**: tracks linked cell fingerprints across
//!    hops to prevent duplicate re-uploads and supports compacting evicted older images into a single
//!    dense rolling summary strip without prematurely busting KV prefix cache.

use super::analyze::{
    GridDetection, ImageAnalysis, RoiBox, analyze_image, content_fingerprint, diff_rgb_pair,
};
use super::codec::{
    CropRect, EncodeProfile, EncodedResult, crop_and_zoom_rgb, encode_smart, fit_rgb, resize_rgb,
};
use crate::agent::club::{ChatMsg, ChatRole, Media};
use image::{Rgb, RgbImage, imageops};
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CellRole {
    Anchor,
    Peak,
    Delta,
    Zoom,
    Context,
}

impl CellRole {
    pub(crate) fn tag(self) -> &'static str {
        match self {
            Self::Anchor => "ANCHOR",
            Self::Peak => "PEAK",
            Self::Delta => "DELTA",
            Self::Zoom => "ZOOM",
            Self::Context => "CTX",
        }
    }

    pub(crate) fn color(self) -> Rgb<u8> {
        match self {
            Self::Anchor => Rgb([34, 197, 94]),    // emerald
            Self::Peak => Rgb([239, 68, 68]),      // crimson
            Self::Delta => Rgb([245, 158, 11]),    // amber
            Self::Zoom => Rgb([56, 189, 248]),     // cyan
            Self::Context => Rgb([100, 116, 139]), // slate
        }
    }

    pub(crate) fn from_str_hint(s: &str) -> Self {
        match s {
            "ANCHOR" => Self::Anchor,
            "PEAK" => Self::Peak,
            "DELTA" => Self::Delta,
            "ZOOM" => Self::Zoom,
            _ => Self::Context,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct SmartCellInput {
    pub label: String,
    pub image: RgbImage,
    pub role_hint: Option<CellRole>,
    pub roi_hint: Option<RoiBox>,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub(crate) struct SmartCellOutput {
    pub media: Vec<Media>,
    pub receipt: String,
    pub kept_count: usize,
    pub pruned_count: usize,
    pub total_wire_bytes: usize,
    pub avg_ssim2: Option<f64>,
}

/// Crisp 5x7 uppercase/numeric bitmap glyph drawing in a non-occluding gutter (zero font file deps).
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        '%' => [0x19, 0x19, 0x02, 0x04, 0x08, 0x13, 0x13],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        _ => [0x00; 7],
    }
}

pub(crate) fn draw_text_5x7(
    canvas: &mut RgbImage,
    mut x: u32,
    y: u32,
    text: &str,
    color: Rgb<u8>,
    scale: u32,
) {
    let scale = scale.max(1);
    let (cw, ch) = (canvas.width(), canvas.height());
    for ch_val in text.chars() {
        if x + 5 * scale >= cw {
            break;
        }
        let rows = glyph_5x7(ch_val);
        for (ry, bits) in rows.iter().enumerate() {
            for rx in 0..5u32 {
                if (bits & (16 >> rx)) != 0 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = x + rx * scale + sx;
                            let py = y + ry as u32 * scale + sy;
                            if px < cw && py < ch {
                                canvas.put_pixel(px, py, color);
                            }
                        }
                    }
                }
            }
        }
        x += 6 * scale;
    }
}

fn draw_rect_outline(
    canvas: &mut RgbImage,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    thickness: u32,
    color: Rgb<u8>,
) {
    let (cw, ch) = (canvas.width(), canvas.height());
    let x1 = (x + w).min(cw);
    let y1 = (y + h).min(ch);
    for t in 0..thickness {
        for px in x..x1 {
            if y + t < y1 {
                canvas.put_pixel(px, y + t, color);
            }
            if y1 > t + 1 && y1 - 1 - t >= y {
                canvas.put_pixel(px, y1 - 1 - t, color);
            }
        }
        for py in y..y1 {
            if x + t < x1 {
                canvas.put_pixel(x + t, py, color);
            }
            if x1 > t + 1 && x1 - 1 - t >= x {
                canvas.put_pixel(x1 - 1 - t, py, color);
            }
        }
    }
}

/// Render a crisp non-occluding outer `X / Y` pixel coordinate ruler gutter around any image
/// (`ruler=true`), touching ZERO source pixels! Eliminates 2-3 binary-search crop hops when a
/// vision model needs exact `(x, y)` pixel coordinates on UIs, diagrams, charts, or frames.
pub(crate) fn render_pixel_ruler_overlay(img: &RgbImage, orig_w: u32, orig_h: u32) -> RgbImage {
    let fitted = fit_rgb(img, 1280);
    let left_pad = 42u32;
    let top_pad = 24u32;
    let right_pad = 8u32;
    let bot_pad = 8u32;
    let raw_w = fitted.width() + left_pad + right_pad;
    let raw_h = fitted.height() + top_pad + bot_pad;
    let mut canvas = RgbImage::from_pixel(raw_w, raw_h, Rgb([20, 24, 32]));
    imageops::replace(&mut canvas, &fitted, left_pad as i64, top_pad as i64);

    // Choose clean human-readable tick step (50, 100, 200, 250, 400, 500px).
    let choose_step = |dim: u32| -> u32 {
        for &cand in &[50u32, 100, 200, 250, 400, 500, 1000] {
            if dim / cand <= 8 {
                return cand;
            }
        }
        1000
    };
    let step_x = choose_step(orig_w.max(1));
    let step_y = choose_step(orig_h.max(1));
    let sx = fitted.width() as f64 / orig_w.max(1) as f64;
    let sy = fitted.height() as f64 / orig_h.max(1) as f64;

    let tick_col = Rgb([148, 163, 184]);
    let lbl_col = Rgb([241, 245, 249]);
    let mut vx = 0u32;
    while vx <= orig_w {
        let px = left_pad + ((vx as f64 * sx).round() as u32).min(fitted.width().saturating_sub(1));
        for y in (top_pad.saturating_sub(6))..top_pad {
            canvas.put_pixel(px, y, tick_col);
        }
        let s = vx.to_string();
        draw_text_5x7(&mut canvas, px.saturating_sub(2), 5, &s, lbl_col, 1);
        vx += step_x;
    }
    let mut vy = 0u32;
    while vy <= orig_h {
        let py = top_pad + ((vy as f64 * sy).round() as u32).min(fitted.height().saturating_sub(1));
        for x in (left_pad.saturating_sub(6))..left_pad {
            canvas.put_pixel(x, py, tick_col);
        }
        let s = vy.to_string();
        draw_text_5x7(&mut canvas, 4, py.saturating_sub(3), &s, lbl_col, 1);
        vy += step_y;
    }
    snap_canvas_vit28(canvas)
}

/// Snap a SmartCell / U-Net sheet canvas cleanly to multiples of `28px` (the exact ViT patch
/// grid used across Qwen-VL, Kimi, Grok, Claude, Gemini, and GPT) so zero wasted partial-patch
/// visual tokens are emitted! Pads <=14px or trims down to the nearest multiple of 28 cleanly.
pub(crate) fn snap_canvas_vit28(canvas: RgbImage) -> RgbImage {
    let (w, h) = (canvas.width(), canvas.height());
    if w < 56 || h < 56 {
        return canvas;
    }
    let snap = |d: u32| -> u32 {
        let rem = d % 28;
        if rem == 0 {
            d
        } else if rem <= 10 && d >= 56 {
            d - rem
        } else {
            d + (28 - rem)
        }
    };
    let nw = snap(w).min(1568);
    let nh = snap(h).min(1568);
    if nw == w && nh == h {
        return canvas;
    }
    if nw >= w && nh >= h {
        let mut out = RgbImage::from_pixel(nw, nh, Rgb([18, 22, 29]));
        imageops::replace(&mut out, &canvas, 0, 0);
        out
    } else {
        resize_rgb(&canvas, nw, nh)
    }
}

/// Render an outer non-occluding coordinate ruler gutter around a detected regular grid
/// (`A..`, `1..` or `0..N`), leaving every single source pixel 100% untouched!
pub(crate) fn render_grid_probe_overlay(img: &RgbImage, grid: GridDetection) -> RgbImage {
    let pad = 28u32;
    let fitted = fit_rgb(img, 1200);
    let sx = fitted.width() as f64 / img.width().max(1) as f64;
    let sy = fitted.height() as f64 / img.height().max(1) as f64;
    let mut canvas = RgbImage::from_pixel(
        fitted.width() + pad * 2,
        fitted.height() + pad * 2,
        Rgb([22, 26, 33]),
    );
    imageops::replace(&mut canvas, &fitted, pad as i64, pad as i64);

    let bx0 = (grid.bounds[0] as f64 * sx).round() as u32 + pad;
    let by0 = (grid.bounds[1] as f64 * sy).round() as u32 + pad;
    let bx1 = (grid.bounds[2] as f64 * sx).round() as u32 + pad;
    let by1 = (grid.bounds[3] as f64 * sy).round() as u32 + pad;
    let cell_w = (bx1.saturating_sub(bx0)) as f64 / grid.cols.max(1) as f64;
    let cell_h = (by1.saturating_sub(by0)) as f64 / grid.rows.max(1) as f64;

    let (canvas_w, canvas_h) = (canvas.width(), canvas.height());
    // Column labels in top & bottom outer gutters (A..Z for <=26 cols).
    for c in 0..grid.cols {
        let lbl = if grid.cols <= 26 {
            ((b'A' + c as u8) as char).to_string()
        } else {
            format!("{c}")
        };
        let cx = bx0 + ((c as f64 + 0.5) * cell_w) as u32;
        draw_text_5x7(
            &mut canvas,
            cx.saturating_sub(5),
            7,
            &lbl,
            Rgb([248, 250, 252]),
            2,
        );
        draw_text_5x7(
            &mut canvas,
            cx.saturating_sub(5),
            canvas_h.saturating_sub(21),
            &lbl,
            Rgb([248, 250, 252]),
            2,
        );
    }
    // Row labels in left & right outer gutters (8..1 when 8x8 standard board, else 1..rows).
    for r in 0..grid.rows {
        let lbl = if grid.rows == 8 && grid.cols == 8 {
            format!("{}", 8 - r)
        } else {
            format!("{}", r + 1)
        };
        let cy = by0 + ((r as f64 + 0.5) * cell_h) as u32;
        draw_text_5x7(
            &mut canvas,
            6,
            cy.saturating_sub(7),
            &lbl,
            Rgb([248, 250, 252]),
            2,
        );
        draw_text_5x7(
            &mut canvas,
            canvas_w.saturating_sub(22),
            cy.saturating_sub(7),
            &lbl,
            Rgb([248, 250, 252]),
            2,
        );
    }
    canvas
}

/// Build a 3-panel perceptual diff SmartCell (`BEFORE | AFTER | DIFF HEATMAP`) with exact metrics.
pub(crate) fn build_diff_smartcell(
    label_a: &str,
    img_a: &RgbImage,
    label_b: &str,
    img_b: &RgbImage,
) -> Result<(Media, String), String> {
    let b_aligned = if img_a.width() == img_b.width() && img_a.height() == img_b.height() {
        img_b.clone()
    } else {
        resize_rgb(img_b, img_a.width(), img_a.height())
    };
    let diff = diff_rgb_pair(img_a, &b_aligned);
    // Construct an amplified RGB change heatmap (grayscale base + crimson/amber glow on deltas).
    let base_a = fit_rgb(img_a, 512);
    let base_b = resize_rgb(&b_aligned, base_a.width(), base_a.height());
    let mut heat = RgbImage::new(base_a.width(), base_a.height());
    let ra = base_a.as_raw();
    let rb = base_b.as_raw();
    let rh = heat.as_mut();
    for i in 0..(base_a.width() as usize * base_a.height() as usize) {
        let o = i * 3;
        let dr = (ra[o] as i32 - rb[o] as i32).abs();
        let dg = (ra[o + 1] as i32 - rb[o + 1] as i32).abs();
        let db = (ra[o + 2] as i32 - rb[o + 2] as i32).abs();
        let d = ((dr + dg + db) / 3).min(255) as u8;
        let luma = ((ra[o] as u32 + ra[o + 1] as u32 + ra[o + 2] as u32) / 6) as u8; // dimmed context
        if d >= 18 {
            let amp = (d as u32 * 3).min(255) as u8;
            rh[o] = amp.max(180);
            rh[o + 1] = if d > 60 { 220 } else { 80 };
            rh[o + 2] = 30;
        } else {
            rh[o] = luma;
            rh[o + 1] = luma;
            rh[o + 2] = luma;
        }
    }
    let inputs = vec![
        SmartCellInput {
            label: format!("A:{label_a}"),
            image: img_a.clone(),
            role_hint: Some(CellRole::Anchor),
            roi_hint: None,
        },
        SmartCellInput {
            label: format!("B:{label_b}"),
            image: b_aligned,
            role_hint: Some(CellRole::Delta),
            roi_hint: diff.roi,
        },
        SmartCellInput {
            label: format!("DIFF MAD={:.1}", diff.l1_mad),
            image: heat,
            role_hint: Some(CellRole::Peak),
            roi_hint: None,
        },
    ];
    let packed = pack_smartcells(&inputs, false, false, 1440)?;
    let media = packed
        .media
        .into_iter()
        .next()
        .ok_or_else(|| "diff smartcell produced no image".to_string())?;
    let ssim_s = diff
        .ssim2
        .map_or_else(|| "n/a".into(), |s| format!("{s:.1}"));
    let roi_s = diff.roi.map_or_else(
        || "none".into(),
        |r| {
            format!(
                "[{},{},{},{}] area={:.1}% ({}% conf)",
                r.x, r.y, r.w, r.h, r.area_pct, r.confidence_pct
            )
        },
    );
    let receipt = format!(
        "[SmartCell diff · SSIMULACRA2={ssim_s} · L1_MAD={:.2} · changed_roi={roi_s} · {} bytes]",
        diff.l1_mad, packed.total_wire_bytes
    );
    Ok((media, receipt))
}

/// Core Highlight / Prune SmartCell packer:
/// - Evaluates pairwise perceptual similarity (`SSIMULACRA2` + `L1 MAD`) across linked cells
/// - Prunes static/noise duplicate cells when `prune_noise` is enabled (preserving Anchor + boundaries)
/// - Highlights peak/transition cells with crisp gutter HUD headers & color-coded borders
/// - Optionally appends zoomed Lanczos3 ROI crops (`auto_zoom_roi`) for peak cells
/// - Packs into balanced `<= 8`-cell high-clarity SIMD Lanczos3 sheets using `encode_smart`.
pub(crate) fn pack_smartcells(
    inputs: &[SmartCellInput],
    prune_noise: bool,
    auto_zoom_roi: bool,
    max_sheet_dim: u32,
) -> Result<SmartCellOutput, String> {
    if inputs.is_empty() {
        return Err("pack_smartcells requires at least one image".to_string());
    }

    struct KeptCell {
        orig_idx: usize,
        label: String,
        image: RgbImage,
        role: CellRole,
        conf_pct: u8,
        roi: Option<RoiBox>,
        analysis: ImageAnalysis,
        delta_mad: Option<f32>,
    }

    let mut kept: Vec<KeptCell> = Vec::new();
    let mut pruned_ranges: Vec<(usize, usize, f64)> = Vec::new();
    let mut cur_pruned_start: Option<(usize, f64)> = None;
    let mut pruned_count = 0usize;

    let mut max_mad = 0.0f32;
    let mut max_mad_kept_pos: Option<usize> = None;

    for (idx, item) in inputs.iter().enumerate() {
        let mut delta_mad = None;
        let mut pair_roi = item.roi_hint;
        let mut ssim_vs_prev = None;

        if let Some(prev) = kept.last()
            && !(prev.role == CellRole::Zoom && item.role_hint == Some(CellRole::Zoom))
        {
            let diff = diff_rgb_pair(&prev.image, &item.image);
            delta_mad = Some(diff.l1_mad);
            ssim_vs_prev = diff.ssim2;
            if pair_roi.is_none() {
                pair_roi = diff.roi;
            }
            let is_redundant = prune_noise
                && inputs.len() >= 3
                && idx + 1 < inputs.len()
                && item.role_hint != Some(CellRole::Peak)
                && item.role_hint != Some(CellRole::Zoom)
                && diff.l1_mad < 1.8
                && diff.ssim2.is_none_or(|s| s >= 93.0);

            if is_redundant {
                pruned_count += 1;
                if cur_pruned_start.is_none() {
                    cur_pruned_start = Some((idx, diff.ssim2.unwrap_or(99.0)));
                }
                continue;
            }
        }
        if let Some((ps, ps_ssim)) = cur_pruned_start.take() {
            pruned_ranges.push((ps, idx - 1, ps_ssim));
        }

        let analysis = analyze_image(&item.image);
        let role = item.role_hint.unwrap_or_else(|| {
            if idx == 0 {
                CellRole::Anchor
            } else if delta_mad.is_some_and(|m| m >= 4.0) || ssim_vs_prev.is_some_and(|s| s < 75.0)
            {
                CellRole::Delta
            } else {
                CellRole::Context
            }
        });
        let conf_pct = if let Some(r) = pair_roi {
            r.confidence_pct
        } else if let Some(t) = analysis.tags.first() {
            t.confidence_pct
        } else {
            85
        };

        if let Some(m) = delta_mad
            && m > max_mad
            && item.role_hint.is_none()
        {
            max_mad = m;
            max_mad_kept_pos = Some(kept.len());
        }
        kept.push(KeptCell {
            orig_idx: idx,
            label: item.label.clone(),
            image: item.image.clone(),
            role,
            conf_pct,
            roi: pair_roi,
            analysis,
            delta_mad,
        });
    }
    if let Some((ps, ps_ssim)) = cur_pruned_start.take() {
        pruned_ranges.push((ps, inputs.len() - 1, ps_ssim));
    }
    if let Some(pidx) = max_mad_kept_pos
        && (max_mad >= 2.0 || kept[pidx].roi.is_some())
        && kept[pidx].role != CellRole::Anchor
    {
        kept[pidx].role = CellRole::Peak;
    }

    // Hard visual-token budget guard: if a large burst (e.g. 20..32 requested frames) still has
    // > 16 non-static cells after noise pruning, keep Anchor + tail + the top 14 highest-delta
    // Peak/Delta cells in chronological order so delivery NEVER exceeds 2 crisp SmartCell sheets!
    let mut auto_budget_dropped = 0usize;
    if kept.len() > 16 {
        let mut keep_flags = vec![false; kept.len()];
        keep_flags[0] = true;
        keep_flags[kept.len() - 1] = true;
        let mut scored: Vec<(usize, f32)> = (1..kept.len() - 1)
            .map(|i| {
                let role_bonus = match kept[i].role {
                    CellRole::Peak => 100.0,
                    CellRole::Delta => 20.0,
                    CellRole::Zoom => 50.0,
                    _ => 0.0,
                };
                (i, role_bonus + kept[i].delta_mad.unwrap_or(0.0))
            })
            .collect();
        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        for &(idx, _) in scored.iter().take(14) {
            keep_flags[idx] = true;
        }
        auto_budget_dropped = kept.len() - 16;
        let mut idx = 0usize;
        kept.retain(|_| {
            let k = keep_flags[idx];
            idx += 1;
            k
        });
    }
    let _ = auto_budget_dropped;

    // Optional Auto-ROI Zoom: inject a crisp Lanczos3 close-up cell for the top localized Peak/Delta!
    if auto_zoom_roi {
        let mut zooms_to_insert: Vec<(usize, KeptCell)> = Vec::new();
        for (pos, cell) in kept.iter().enumerate() {
            if matches!(cell.role, CellRole::Peak | CellRole::Delta)
                && let Some(r) = cell.roi
                && r.area_pct > 0.2
                && r.area_pct < 38.0
            {
                // Pad ROI slightly (+30%) so surrounding contact context (e.g. ground/edges) is visible.
                let pad_x = (r.w as f64 * 0.35).max(16.0);
                let pad_y = (r.h as f64 * 0.35).max(16.0);
                let rect = CropRect {
                    x: (r.x as f64 - pad_x).max(0.0),
                    y: (r.y as f64 - pad_y).max(0.0),
                    w: r.w as f64 + pad_x * 2.0,
                    h: r.h as f64 + pad_y * 2.0,
                };
                if let Some((zoom_img, _)) = crop_and_zoom_rgb(&cell.image, rect, 320, 640) {
                    let za = analyze_image(&zoom_img);
                    zooms_to_insert.push((
                        pos + 1,
                        KeptCell {
                            orig_idx: cell.orig_idx,
                            label: format!("ZOOM {}", cell.label),
                            image: zoom_img,
                            role: CellRole::Zoom,
                            conf_pct: r.confidence_pct,
                            roi: None,
                            analysis: za,
                            delta_mad: None,
                        },
                    ));
                    if zooms_to_insert.len() >= 2 {
                        break;
                    }
                }
            }
        }
        for (offset, (ins_pos, zcell)) in zooms_to_insert.into_iter().enumerate() {
            kept.insert(ins_pos + offset, zcell);
        }
    }

    // Chunk into balanced sheets of at most 8 cells each.
    let total_kept = kept.len();
    let num_sheets = total_kept.div_ceil(8);
    let per_sheet = total_kept.div_ceil(num_sheets).clamp(1, 8);
    // Compact receipts for homogeneous linked strips (3+ frames sharing dimensions) so we emit
    // the shared scene pre-tags ONCE instead of repeating background tags on every single cell!
    let uniform_non_zoom = kept
        .iter()
        .filter(|c| c.role != CellRole::Zoom)
        .collect::<Vec<_>>();
    let compact_cells = kept.iter().all(|c| c.role == CellRole::Zoom)
        || (uniform_non_zoom.len() >= 3
            && uniform_non_zoom.iter().all(|c| {
                c.analysis.width == uniform_non_zoom[0].analysis.width
                    && c.analysis.height == uniform_non_zoom[0].analysis.height
            }));
    let compact_scene_header = if uniform_non_zoom.len() >= 3
        && uniform_non_zoom.iter().all(|c| {
            c.analysis.width == uniform_non_zoom[0].analysis.width
                && c.analysis.height == uniform_non_zoom[0].analysis.height
        }) {
        Some(uniform_non_zoom[0].analysis.format_line())
    } else {
        None
    };

    let mut media_out = Vec::with_capacity(num_sheets);
    let mut total_wire_bytes = 0usize;
    let mut ssim_scores = Vec::new();
    let mut cell_lines = Vec::with_capacity(total_kept);

    let mut global_cell_num = 1usize;
    for (sheet_i, chunk) in kept.chunks(per_sheet).enumerate() {
        let sheet_canvas = render_smartcell_grid(
            chunk
                .iter()
                .enumerate()
                .map(|(local_i, c)| {
                    let clean_lbl = if c.role == CellRole::Zoom {
                        c.label.strip_prefix("ZOOM ").unwrap_or(&c.label)
                    } else {
                        c.label.as_str()
                    };
                    let hdr = format!(
                        "#{} {} {}",
                        global_cell_num + local_i,
                        clean_lbl,
                        c.role.tag()
                    );
                    (hdr, &c.image, c.role, c.roi)
                })
                .collect::<Vec<_>>()
                .as_slice(),
            max_sheet_dim.clamp(640, 1600),
        );
        let any_synth = chunk.iter().all(|c| c.analysis.is_synthetic);
        let profile = if any_synth {
            EncodeProfile::SharpSynthetic
        } else {
            EncodeProfile::SmartCellSheet
        };
        let encoded: EncodedResult = encode_smart(&sheet_canvas, profile)?;
        total_wire_bytes += encoded.bytes.len();
        if let Some(s) = encoded.ssim2 {
            ssim_scores.push(s);
        }
        let mime = encoded.mime;
        let sw = encoded.width;
        let sh = encoded.height;
        media_out.push(encoded.into_media(&format!("smartcell-sheet-{}", sheet_i + 1))?);

        for c in chunk {
            let roi_s = c.roi.map_or_else(String::new, |r| {
                format!(
                    " roi=[{},{},{},{}] bot_y={}",
                    r.x, r.y, r.w, r.h, r.bottom_y
                )
            });
            let d_s = c
                .delta_mad
                .map_or_else(String::new, |m| format!(" Δmad={m:.1}"));
            if compact_cells {
                cell_lines.push(format!(
                    "  #{global_cell_num} [S{} {} {}%] {}{d_s}{roi_s}",
                    sheet_i + 1,
                    c.role.tag(),
                    c.conf_pct,
                    c.label
                ));
            } else {
                cell_lines.push(format!(
                    "  #{global_cell_num} [S{} {} {}%] {} ({}{d_s}{roi_s})",
                    sheet_i + 1,
                    c.role.tag(),
                    c.conf_pct,
                    c.label,
                    c.analysis.format_line()
                ));
            }
            global_cell_num += 1;
        }
        if num_sheets > 1 {
            cell_lines.push(format!("  (Sheet S{}: {sw}x{sh} {mime})", sheet_i + 1));
        }
    }

    let avg_ssim2 = if ssim_scores.is_empty() {
        None
    } else {
        Some(ssim_scores.iter().sum::<f64>() / ssim_scores.len() as f64)
    };
    let ssim_tag = avg_ssim2.map_or_else(String::new, |s| format!(" · SSIM2={s:.1}"));
    let mut receipt = format!(
        "[SmartCell · {total_kept} cell(s) in {num_sheets} sheet(s) · pruned {pruned_count} noise/static · {} KB{ssim_tag}]\n",
        total_wire_bytes.div_ceil(1024)
    );
    if let Some(ref scene) = compact_scene_header {
        receipt.push_str(&format!("Scene: {scene}\n"));
    }
    if !pruned_ranges.is_empty() {
        let pr: Vec<String> = pruned_ranges
            .iter()
            .map(|(s, e, ss)| format!("#{s}..{e} static x{} (SSIM2={ss:.1}, 99% conf)", e - s + 1))
            .collect();
        receipt.push_str(&format!("Pruned noise: {}\n", pr.join(", ")));
    }
    receipt.push_str(&cell_lines.join("\n"));

    Ok(SmartCellOutput {
        media: media_out,
        receipt,
        kept_count: total_kept,
        pruned_count,
        total_wire_bytes,
        avg_ssim2,
    })
}

/// Render 1..=8 cells onto a crisp SIMD Lanczos3 **adaptive priority-weighted mosaic**
/// with non-occluding header gutters, color-coded role borders, and ZERO dead empty slots:
/// - 3 cells: 1 wide hero row + 2 cells below (or 3 across if ultra-wide)
/// - 5 cells: 2 larger priority cells on row 1 + 3 compact cells on row 2 (zero empty slot!)
/// - 7 cells: 3 priority cells on row 1 + 4 compact cells on row 2 (zero empty slot!)
/// - 1, 2, 4, 6, 8 cells: balanced exact grid.
fn render_smartcell_grid(
    cells: &[(String, &RgbImage, CellRole, Option<RoiBox>)],
    max_dim: u32,
) -> RgbImage {
    let n = cells.len();
    if n == 0 {
        return RgbImage::from_pixel(1, 1, Rgb([20, 24, 31]));
    }
    let gutter_h = 26u32;
    let border = 3u32;
    let pad = 4u32;

    // Partition into rows with zero empty slots, giving row 0 higher pixel budget when rows differ!
    let row_counts: Vec<usize> = match n {
        1 => vec![1],
        2 => vec![2],
        3 => {
            // If first cell is Anchor/Peak/Zoom, give it a wide hero row on top and 2 below;
            // if it's a 3-panel diff card (A|B|DIFF), keep 3 side-by-side!
            if cells[2].0.contains("DIFF") {
                vec![3]
            } else {
                vec![1, 2]
            }
        }
        4 => vec![2, 2],
        5 => vec![2, 3],
        6 => vec![3, 3],
        7 => vec![3, 4],
        _ => vec![4, n.saturating_sub(4).max(1)],
    };

    // Sort/promote PEAK/ZOOM cells into row 0 ONLY if row sizes differ AND caller hasn't fixed order?
    // Preserve exact cell numbering (#1..#N) left-to-right, top-to-bottom so text receipt matches 1:1!
    let num_rows = row_counts.len() as u32;
    let max_row_h = (max_dim / num_rows).clamp(160, max_dim);

    // Precompute per-row layout so every row spans the exact same canvas width `canvas_w` cleanly.
    let natural_max_w = cells
        .iter()
        .map(|c| c.1.width())
        .max()
        .unwrap_or(320)
        .max(64);
    let max_cols = *row_counts.iter().max().unwrap_or(&1) as u32;
    let canvas_w = (natural_max_w.saturating_add(pad * 2 + border * 2) * max_cols)
        .min(max_dim)
        .max(320);

    let mut row_slices: Vec<(usize, usize, u32)> = Vec::with_capacity(row_counts.len());
    let mut cursor = 0usize;
    let mut total_h = 0u32;
    for &rc in &row_counts {
        let end = (cursor + rc).min(n);
        let slot_w = (canvas_w / rc.max(1) as u32).max(64);
        let inner_w = slot_w.saturating_sub(pad * 2 + border * 2).max(16);
        let mut row_inner_h = 48u32;
        for c in &cells[cursor..end] {
            let sx = inner_w as f64 / c.1.width().max(1) as f64;
            let scaled_h = ((c.1.height() as f64 * sx.min(1.0)).round() as u32).max(24);
            row_inner_h = row_inner_h.max(scaled_h);
        }
        let row_h = (row_inner_h + gutter_h + pad * 2 + border * 2).min(max_row_h);
        row_slices.push((cursor, end, row_h));
        total_h += row_h;
        cursor = end;
    }

    let mut canvas = RgbImage::from_pixel(canvas_w, total_h.max(1), Rgb([20, 24, 31]));
    let mut cy = 0u32;

    for (start, end, row_h) in row_slices {
        let rc = (end - start).max(1) as u32;
        let slot_w = canvas_w / rc;
        let inner_h = row_h
            .saturating_sub(gutter_h + pad * 2 + border * 2)
            .max(16);

        for (local_i, (header, img, role, roi)) in cells[start..end].iter().enumerate() {
            let cx = local_i as u32 * slot_w;
            let this_slot_w = if local_i as u32 + 1 == rc {
                canvas_w.saturating_sub(cx)
            } else {
                slot_w
            };
            let this_inner_w = this_slot_w.saturating_sub(pad * 2 + border * 2).max(16);

            draw_rect_outline(
                &mut canvas,
                cx + 1,
                cy + 1,
                this_slot_w.saturating_sub(2),
                row_h.saturating_sub(2),
                border,
                role.color(),
            );
            let text_scale = if this_inner_w >= 280 { 2 } else { 1 };
            let ty = cy + border + if text_scale == 2 { 6 } else { 9 };
            draw_text_5x7(
                &mut canvas,
                cx + border + 6,
                ty,
                header,
                Rgb([248, 250, 252]),
                text_scale,
            );

            let sx = this_inner_w as f64 / img.width().max(1) as f64;
            let sy = inner_h as f64 / img.height().max(1) as f64;
            let scale = sx.min(sy).min(1.0);
            let tw = ((img.width() as f64 * scale).round() as u32).clamp(1, this_inner_w);
            let th = ((img.height() as f64 * scale).round() as u32).clamp(1, inner_h);
            let tile = resize_rgb(img, tw, th);
            let ox = cx + border + pad + (this_inner_w - tw) / 2;
            let oy = cy + border + gutter_h + pad + (inner_h - th) / 2;
            imageops::replace(&mut canvas, &tile, ox as i64, oy as i64);

            if matches!(role, CellRole::Peak | CellRole::Delta)
                && let Some(r) = roi
                && r.area_pct < 45.0
            {
                let rx = ox + ((r.x as f64 * scale).round() as u32).min(tw.saturating_sub(1));
                let ry = oy + ((r.y as f64 * scale).round() as u32).min(th.saturating_sub(1));
                let rw = ((r.w as f64 * scale).round() as u32).clamp(2, tw.saturating_sub(rx - ox));
                let rh = ((r.h as f64 * scale).round() as u32).clamp(2, th.saturating_sub(ry - oy));
                draw_rect_outline(&mut canvas, rx, ry, rw, rh, 1, role.color());
            }
        }
        cy += row_h;
    }
    snap_canvas_vit28(canvas)
}

/// Cross-hop Rolling Linked-Cell Session Ledger:
/// Tracks previously attached images by content fingerprint, compact 256px reference thumb,
/// and last localized-change centroid so repeat views skip duplicate uploads AND consecutive
/// live-gameplay / UI hops report `SSIMULACRA2`, `changed_roi`, and `velocity=(Δx, Δy)` at
/// ZERO extra image tokens!
#[allow(dead_code)]
#[derive(Clone)]
struct LedgerEntry {
    cell_id: String,
    source_key: String,
    pretag_line: String,
    orig_w: u32,
    orig_h: u32,
    thumb: RgbImage,
    last_centroid: Option<(u32, u32)>,
}

#[derive(Clone, Debug)]
pub(crate) enum LinkedMatch {
    /// Identical image already delivered in this session (skip re-upload -> 0 visual tokens).
    Identical {
        cell_id: String,
        cached_tags: String,
        ssim2: f64,
    },
    /// Same dimensions / linked source with a localized edit (can emit compact delta card or link note).
    LocalizedDelta {
        cell_id: String,
        parent_id: String,
        ssim2: Option<f64>,
        l1_mad: f32,
        changed_roi: RoiBox,
        velocity: Option<(i32, i32)>,
        parent_thumb: RgbImage,
    },
    /// Fresh unlinked cell registered as `cell_id`.
    Fresh { cell_id: String },
}

#[derive(Default)]
struct SmartCellLedger {
    next_id: usize,
    by_fingerprint: HashMap<u64, LedgerEntry>,
    recent: Vec<LedgerEntry>,
}

fn ledger() -> &'static Mutex<SmartCellLedger> {
    static LEDGER: std::sync::OnceLock<Mutex<SmartCellLedger>> = std::sync::OnceLock::new();
    LEDGER.get_or_init(|| Mutex::new(SmartCellLedger::default()))
}

pub(crate) fn reset_session_ledger() {
    if let Ok(mut g) = ledger().lock() {
        g.next_id = 0;
        g.by_fingerprint.clear();
        g.recent.clear();
    }
    super::video_decode::reset_video_cache();
}

/// Slice a dense high-resolution document, code screenshot, chart, or ultra-wide/tall image into
/// overlapping near-1:1 SmartCell tiles with exact pixel coordinates so tiny text stays razor-sharp.
pub(crate) fn build_tiled_smartcell(
    label: &str,
    img: &RgbImage,
) -> Result<(Vec<Media>, String), String> {
    let (w, h) = (img.width(), img.height());
    let (cols, rows) = if h > (w * 3) / 2 {
        (1u32, 3u32)
    } else if w > (h * 9) / 5 {
        (3u32, 1u32)
    } else {
        (2u32, 2u32)
    };
    let overlap_x = (w / 14).min(64);
    let overlap_y = (h / 14).min(64);
    let step_w = w.div_ceil(cols);
    let step_h = h.div_ceil(rows);
    let analysis = analyze_image(img);
    let profile = if analysis.is_synthetic {
        EncodeProfile::SharpSynthetic
    } else {
        EncodeProfile::HighDetailPhoto
    };

    let mut media_out = Vec::with_capacity((cols * rows) as usize);
    let mut lines = Vec::new();
    let mut total_bytes = 0usize;
    let mut tile_idx = 0usize;

    for r in 0..rows {
        for c in 0..cols {
            tile_idx += 1;
            let x0 = (c * step_w).saturating_sub(if c > 0 { overlap_x } else { 0 });
            let y0 = (r * step_h).saturating_sub(if r > 0 { overlap_y } else { 0 });
            let x1 = ((c + 1) * step_w + if c + 1 < cols { overlap_x } else { 0 }).min(w);
            let y1 = ((r + 1) * step_h + if r + 1 < rows { overlap_y } else { 0 }).min(h);
            let tw = x1.saturating_sub(x0).max(1);
            let th = y1.saturating_sub(y0).max(1);
            let sub = image::imageops::crop_imm(img, x0, y0, tw, th).to_image();
            let fitted = fit_rgb(&sub, 1280);
            let enc = encode_smart(&fitted, profile)?;
            total_bytes += enc.bytes.len();
            media_out.push(enc.into_media(&format!("{label}-tile-{tile_idx}"))?);
            lines.push(format!(
                "  T{tile_idx}: [{x0},{y0},{tw}x{th}] ({}x{}px delivered)",
                fitted.width(),
                fitted.height()
            ));
        }
    }
    let receipt = format!(
        "[SmartCell tiles · {label} ({w}x{h}) -> {cols}x{rows} overlapping tiles · {} KB]\n{}",
        total_bytes.div_ceil(1024),
        lines.join("\n")
    );
    Ok((media_out, receipt))
}

/// Register a cell image in the rolling session ledger, checking both exact duplicate
/// fingerprints and localized cross-hop edits against prior linked cells of matching dimensions.
pub(crate) fn check_or_register_linked_cell(
    source_key: &str,
    img: &RgbImage,
    pretag_line: &str,
    allow_dedup: bool,
) -> LinkedMatch {
    let fp = content_fingerprint(img);
    let thumb = fit_rgb(img, 256);
    if let Ok(mut g) = ledger().lock() {
        if allow_dedup && let Some(entry) = g.by_fingerprint.get(&fp) {
            return LinkedMatch::Identical {
                cell_id: entry.cell_id.clone(),
                cached_tags: entry.pretag_line.clone(),
                ssim2: 99.9,
            };
        }

        // Check recent cells of identical dimensions for perceptual duplicate OR localized edit.
        let mut best_delta: Option<(
            String,
            Option<f64>,
            f32,
            RoiBox,
            Option<(i32, i32)>,
            RgbImage,
        )> = None;
        for prev in g.recent.iter().rev().take(8) {
            if prev.orig_w != img.width() || prev.orig_h != img.height() {
                continue;
            }
            let diff = diff_rgb_pair(&prev.thumb, &thumb);
            if allow_dedup && diff.l1_mad < 0.6 && diff.ssim2.is_some_and(|s| s >= 98.5) {
                return LinkedMatch::Identical {
                    cell_id: prev.cell_id.clone(),
                    cached_tags: prev.pretag_line.clone(),
                    ssim2: diff.ssim2.unwrap_or(99.0),
                };
            }
            if let Some(mut r) = diff.roi
                && r.area_pct > 0.05
                && r.area_pct <= 35.0
                && (diff.ssim2.is_none_or(|s| s >= 45.0)
                    || (r.area_pct <= 15.0 && diff.l1_mad <= 18.0))
            {
                // Rescale ROI from thumb space back to original image pixels!
                let sx = img.width() as f32 / thumb.width().max(1) as f32;
                let sy = img.height() as f32 / thumb.height().max(1) as f32;
                r.x = (r.x as f32 * sx).floor() as u32;
                r.y = (r.y as f32 * sy).floor() as u32;
                r.w = ((r.w as f32 * sx).ceil() as u32)
                    .max(1)
                    .min(img.width().saturating_sub(r.x));
                r.h = ((r.h as f32 * sy).ceil() as u32)
                    .max(1)
                    .min(img.height().saturating_sub(r.y));
                r.bottom_y = (r.y + r.h).min(img.height());
                r.centroid = (r.x + r.w / 2, r.y + r.h / 2);
                let vel = prev.last_centroid.map(|(px, py)| {
                    (
                        r.centroid.0 as i32 - px as i32,
                        r.centroid.1 as i32 - py as i32,
                    )
                });
                best_delta = Some((
                    prev.cell_id.clone(),
                    diff.ssim2,
                    diff.l1_mad,
                    r,
                    vel,
                    prev.thumb.clone(),
                ));
                break;
            }
        }

        g.next_id += 1;
        let cid = format!("C{}", g.next_id);
        let cur_centroid = best_delta.as_ref().map(|d| d.3.centroid);
        let entry = LedgerEntry {
            cell_id: cid.clone(),
            source_key: source_key.to_string(),
            pretag_line: pretag_line.to_string(),
            orig_w: img.width(),
            orig_h: img.height(),
            thumb,
            last_centroid: cur_centroid,
        };
        g.by_fingerprint.insert(fp, entry.clone());
        g.recent.push(entry);
        if g.recent.len() > 24 {
            g.recent.remove(0);
        }

        if let Some((parent_id, ssim2, l1_mad, changed_roi, velocity, parent_thumb)) = best_delta {
            return LinkedMatch::LocalizedDelta {
                cell_id: cid,
                parent_id,
                ssim2,
                l1_mad,
                changed_roi,
                velocity,
                parent_thumb,
            };
        }
        return LinkedMatch::Fresh { cell_id: cid };
    }
    LinkedMatch::Fresh {
        cell_id: "C0".to_string(),
    }
}

/// Build a compact 2-panel Rolling Delta SmartCell (`CHANGED ROI ZOOM | DIFF HEATMAP`) against
/// a prior linked cell so multi-hop UI/render edits cost ~75% fewer visual tokens!
pub(crate) fn build_rolling_delta_card(
    cell_id: &str,
    parent_id: &str,
    cur_img: &RgbImage,
    parent_thumb: &RgbImage,
    changed_roi: RoiBox,
    ssim2: Option<f64>,
    l1_mad: f32,
) -> Result<(Media, String), String> {
    let pad_x = (changed_roi.w as f64 * 0.4).max(24.0);
    let pad_y = (changed_roi.h as f64 * 0.4).max(24.0);
    let rect = CropRect {
        x: (changed_roi.x as f64 - pad_x).max(0.0),
        y: (changed_roi.y as f64 - pad_y).max(0.0),
        w: changed_roi.w as f64 + pad_x * 2.0,
        h: changed_roi.h as f64 + pad_y * 2.0,
    };
    let (zoom_img, (zx, zy, zw, zh)) = crop_and_zoom_rgb(cur_img, rect, 360, 720)
        .ok_or_else(|| "delta crop failed".to_string())?;
    let cur_thumb = resize_rgb(cur_img, parent_thumb.width(), parent_thumb.height());
    let mut heat = RgbImage::new(parent_thumb.width(), parent_thumb.height());
    let ra = parent_thumb.as_raw();
    let rb = cur_thumb.as_raw();
    let rh = heat.as_mut();
    for i in 0..(parent_thumb.width() as usize * parent_thumb.height() as usize) {
        let o = i * 3;
        let d = (((ra[o] as i32 - rb[o] as i32).abs()
            + (ra[o + 1] as i32 - rb[o + 1] as i32).abs()
            + (ra[o + 2] as i32 - rb[o + 2] as i32).abs())
            / 3)
        .min(255) as u8;
        let luma = ((ra[o] as u32 + ra[o + 1] as u32 + ra[o + 2] as u32) / 6) as u8;
        if d >= 18 {
            rh[o] = (d as u32 * 3).min(255).max(185) as u8;
            rh[o + 1] = if d > 60 { 220 } else { 80 };
            rh[o + 2] = 30;
        } else {
            rh[o] = luma;
            rh[o + 1] = luma;
            rh[o + 2] = luma;
        }
    }
    let inputs = vec![
        SmartCellInput {
            label: format!("{cell_id} ROI [{zx},{zy},{zw}x{zh}]"),
            image: zoom_img,
            role_hint: Some(CellRole::Zoom),
            roi_hint: None,
        },
        SmartCellInput {
            label: format!("DELTA vs {parent_id}"),
            image: heat,
            role_hint: Some(CellRole::Peak),
            roi_hint: None,
        },
    ];
    let packed = pack_smartcells(&inputs, false, false, 1200)?;
    let media = packed
        .media
        .into_iter()
        .next()
        .ok_or_else(|| "rolling delta produced no image".to_string())?;
    let ssim_s = ssim2.map_or_else(|| "n/a".into(), |s| format!("{s:.1}"));
    let receipt = format!(
        "[SmartCell rolling_delta {cell_id} linked_to={parent_id} · SSIM2={ssim_s} · MAD={l1_mad:.2} · changed_roi=[{},{},{},{}] ({}% conf) · {} KB]",
        changed_roi.x,
        changed_roi.y,
        changed_roi.w,
        changed_roi.h,
        changed_roi.confidence_pct,
        packed.total_wire_bytes.div_ceil(1024)
    );
    Ok((media, receipt))
}

#[cfg(test)]
pub(crate) fn check_or_register_cell(
    img: &RgbImage,
    pretag_line: &str,
    allow_dedup: bool,
) -> (String, Option<(String, String)>) {
    match check_or_register_linked_cell("test", img, pretag_line, allow_dedup) {
        LinkedMatch::Identical {
            cell_id,
            cached_tags,
            ..
        } => (cell_id.clone(), Some((cell_id, cached_tags))),
        LinkedMatch::LocalizedDelta { cell_id, .. } | LinkedMatch::Fresh { cell_id } => {
            (cell_id, None)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PyramidTier {
    /// High-resolution skip-connection hero cell (Peak action, HUD zoom, impact, decision frame).
    SkipHi,
    /// Medium-resolution transition cell (before/after brackets, shot openers, HUD deltas).
    Mid,
    /// Compact low-resolution skip-frame context ribbon (broad temporal movie/game continuity).
    SkipLo,
}

impl PyramidTier {
    pub(crate) fn badge(self) -> &'static str {
        match self {
            Self::SkipHi => "HI",
            Self::Mid => "MID",
            Self::SkipLo => "LO",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PyramidCell {
    pub label: String,
    pub image: RgbImage,
    pub role: CellRole,
    pub tier: PyramidTier,
    pub roi: Option<RoiBox>,
    pub detail: Option<String>,
}

/// Render a 3-tier **U-Net Multi-Resolution Skip-Frame Pyramid** onto a single crisp canvas:
/// - **Top row (`SkipHi`)**: 1..=3 high-resolution hero / peak / HUD-zoom skip connections (~2.5x–4x area)
/// - **Middle row (`Mid`)**: 2..=4 medium-resolution transition / shot-cut cells (~1x area)
/// - **Bottom row (`SkipLo`)**: 4..=8 compact skip-frame context timeline cells (~0.25x area)
///
/// Packs 10–14 linked movie/game frames into ONE ~160–210 KB sheet while giving the critical
/// peak & HUD cells 3× more pixels than a flat equal-resolution grid!
pub(crate) fn render_unet_pyramid(cells: &[PyramidCell], max_dim: u32) -> RgbImage {
    let max_dim = max_dim.clamp(640, 1600);
    let hi: Vec<&PyramidCell> = cells
        .iter()
        .filter(|c| c.tier == PyramidTier::SkipHi)
        .collect();
    let mid: Vec<&PyramidCell> = cells
        .iter()
        .filter(|c| c.tier == PyramidTier::Mid)
        .collect();
    let lo: Vec<&PyramidCell> = cells
        .iter()
        .filter(|c| c.tier == PyramidTier::SkipLo)
        .collect();

    let mut rows: Vec<(PyramidTier, Vec<&PyramidCell>, u32)> = Vec::new();
    let w_hi = if hi.is_empty() { 0u32 } else { 48 };
    let w_mid = if mid.is_empty() { 0u32 } else { 30 };
    let w_lo = if lo.is_empty() { 0u32 } else { 22 };
    let w_tot = (w_hi + w_mid + w_lo).max(1);
    if !hi.is_empty() {
        rows.push((PyramidTier::SkipHi, hi, (max_dim * w_hi / w_tot).max(180)));
    }
    if !mid.is_empty() {
        rows.push((PyramidTier::Mid, mid, (max_dim * w_mid / w_tot).max(140)));
    }
    if !lo.is_empty() {
        rows.push((PyramidTier::SkipLo, lo, (max_dim * w_lo / w_tot).max(104)));
    }
    if rows.is_empty() {
        return RgbImage::from_pixel(1, 1, Rgb([20, 24, 31]));
    }

    let canvas_w = max_dim;
    let pad = 3u32;
    let border = 2u32;

    // Measure exact height for each tier row so zero dead letterbox space is wasted.
    let mut measured_rows: Vec<(PyramidTier, Vec<&PyramidCell>, u32, u32)> =
        Vec::with_capacity(rows.len());
    let mut total_h = 0u32;
    for (tier, items, row_h_cap) in rows {
        let gutter_h = match tier {
            PyramidTier::SkipLo => 18u32,
            _ => 24u32,
        };
        let n = items.len().max(1) as u32;
        let slot_w = (canvas_w / n).max(48);
        let inner_w = slot_w.saturating_sub(pad * 2 + border * 2).max(16);
        let mut needed_inner_h = 40u32;
        for c in &items {
            let sx = inner_w as f64 / c.image.width().max(1) as f64;
            let sh = ((c.image.height() as f64 * sx.min(1.0)).round() as u32).max(24);
            needed_inner_h = needed_inner_h.max(sh);
        }
        let row_h = (needed_inner_h + gutter_h + pad * 2 + border * 2).min(row_h_cap);
        total_h += row_h;
        measured_rows.push((tier, items, row_h, gutter_h));
    }

    let mut canvas = RgbImage::from_pixel(canvas_w, total_h.max(1), Rgb([18, 22, 29]));
    let mut cy = 0u32;
    let mut cell_num = 1usize;

    for (tier, items, row_h, gutter_h) in measured_rows {
        let n = items.len().max(1) as u32;
        let slot_w = canvas_w / n;
        let inner_h = row_h
            .saturating_sub(gutter_h + pad * 2 + border * 2)
            .max(16);

        for (i, c) in items.iter().enumerate() {
            let cx = i as u32 * slot_w;
            let this_slot_w = if i as u32 + 1 == n {
                canvas_w.saturating_sub(cx)
            } else {
                slot_w
            };
            let this_inner_w = this_slot_w.saturating_sub(pad * 2 + border * 2).max(16);
            let bthick = if tier == PyramidTier::SkipHi {
                3
            } else {
                border
            };

            draw_rect_outline(
                &mut canvas,
                cx + 1,
                cy + 1,
                this_slot_w.saturating_sub(2),
                row_h.saturating_sub(2),
                bthick,
                c.role.color(),
            );
            let text_scale = if tier == PyramidTier::SkipHi && this_inner_w >= 260 {
                2
            } else {
                1
            };
            let hdr = if tier == PyramidTier::SkipLo {
                format!("#{cell_num} {}", c.label)
            } else {
                format!("#{cell_num} {} {} {}", tier.badge(), c.label, c.role.tag())
            };
            let ty = cy + bthick + if text_scale == 2 { 5 } else { 5 };
            draw_text_5x7(
                &mut canvas,
                cx + bthick + 5,
                ty,
                &hdr,
                Rgb([248, 250, 252]),
                text_scale,
            );

            let sx = this_inner_w as f64 / c.image.width().max(1) as f64;
            let sy = inner_h as f64 / c.image.height().max(1) as f64;
            let scale = sx.min(sy).min(1.0);
            let tw = ((c.image.width() as f64 * scale).round() as u32).clamp(1, this_inner_w);
            let th = ((c.image.height() as f64 * scale).round() as u32).clamp(1, inner_h);
            let tile = resize_rgb(&c.image, tw, th);
            let ox = cx + bthick + pad + (this_inner_w - tw) / 2;
            let oy = cy + bthick + gutter_h + pad + (inner_h - th) / 2;
            imageops::replace(&mut canvas, &tile, ox as i64, oy as i64);

            if matches!(c.role, CellRole::Peak | CellRole::Delta)
                && tier != PyramidTier::SkipLo
                && let Some(r) = c.roi
                && r.area_pct < 45.0
            {
                let rx = ox + ((r.x as f64 * scale).round() as u32).min(tw.saturating_sub(1));
                let ry = oy + ((r.y as f64 * scale).round() as u32).min(th.saturating_sub(1));
                let rw = ((r.w as f64 * scale).round() as u32).clamp(2, tw.saturating_sub(rx - ox));
                let rh = ((r.h as f64 * scale).round() as u32).clamp(2, th.saturating_sub(ry - oy));
                draw_rect_outline(&mut canvas, rx, ry, rw, rh, 1, c.role.color());
            }
            cell_num += 1;
        }
        cy += row_h;
    }
    snap_canvas_vit28(canvas)
}

/// Encode a built U-Net pyramid canvas (with optional 26px Audio Energy & Onset Waveform Ribbon
/// fused cleanly along the bottom edge before ViT 28px snapping!) and format a compact receipt.
pub(crate) fn encode_unet_pyramid_sheet_with_audio(
    title: &str,
    cells: &[PyramidCell],
    skipped_count: usize,
    extra_header: &str,
    max_dim: u32,
    audio_strip: Option<&super::audio::AudioEnvelope>,
) -> Result<(Media, String, usize, Option<f64>), String> {
    if cells.is_empty() {
        return Err("unet pyramid requires at least 1 cell".to_string());
    }
    let mut canvas = render_unet_pyramid(cells, max_dim);
    if let Some(env) = audio_strip {
        canvas = super::audio::append_audio_waveform_ribbon(canvas, env);
        canvas = snap_canvas_vit28(canvas);
    }
    let hi_n = cells
        .iter()
        .filter(|c| c.tier == PyramidTier::SkipHi)
        .count();
    let mid_n = cells.iter().filter(|c| c.tier == PyramidTier::Mid).count();
    let lo_n = cells
        .iter()
        .filter(|c| c.tier == PyramidTier::SkipLo)
        .count();

    let all_synth = cells
        .iter()
        .take(4)
        .all(|c| analyze_image(&c.image).is_synthetic);
    let profile = if all_synth {
        EncodeProfile::SharpSynthetic
    } else {
        EncodeProfile::SmartCellSheet
    };
    let enc = encode_smart(&canvas, profile)?;
    let wire_bytes = enc.bytes.len();
    let ssim2 = enc.ssim2;
    let cw = enc.width;
    let ch = enc.height;
    let mime = enc.mime;
    let media = enc.into_media(&format!("smartcell-unet-{title}"))?;

    // Number cells in exact visual render order: SkipHi -> Mid -> SkipLo!
    let mut lines = Vec::with_capacity(cells.len());
    let mut num = 1usize;
    for tier in [PyramidTier::SkipHi, PyramidTier::Mid, PyramidTier::SkipLo] {
        for c in cells.iter().filter(|x| x.tier == tier) {
            let det = c
                .detail
                .as_deref()
                .map_or_else(String::new, |d| format!(" {d}"));
            let roi_s = c.roi.map_or_else(String::new, |r| {
                format!(" roi=[{},{},{},{}]", r.x, r.y, r.w, r.h)
            });
            lines.push(format!(
                "  #{num} [{} {}] {}{det}{roi_s}",
                tier.badge(),
                c.role.tag(),
                c.label
            ));
            num += 1;
        }
    }
    let ssim_s = ssim2.map_or_else(String::new, |s| format!(" · SSIM2={s:.1}"));
    let hdr = if extra_header.is_empty() {
        String::new()
    } else {
        format!("{extra_header}\n")
    };
    let receipt = format!(
        "[SmartCell unet_{title} · {} cells ({hi_n} SkipHi · {mid_n} Mid · {lo_n} SkipLo) · skipped {skipped_count} redundant · {cw}x{ch} {mime} {} KB{ssim_s}]\n{hdr}{}",
        cells.len(),
        wire_bytes.div_ceil(1024),
        lines.join("\n")
    );
    Ok((media, receipt, wire_bytes, ssim2))
}

/// Convenience wrapper without an audio waveform ribbon.
pub(crate) fn encode_unet_pyramid_sheet(
    title: &str,
    cells: &[PyramidCell],
    skipped_count: usize,
    extra_header: &str,
    max_dim: u32,
) -> Result<(Media, String, usize, Option<f64>), String> {
    encode_unet_pyramid_sheet_with_audio(title, cells, skipped_count, extra_header, max_dim, None)
}

/// General-purpose U-Net Multi-Resolution Skip-Frame Pyramid packer (`mode="pyramid"`):
/// Takes ANY sequence of up to 32 linked images/frames, prunes static/redundant skip-frames,
/// scores salience (`delta_mad + roi`), promotes top 1..=2 peaks (+ optional ROI zoom) to `SkipHi`,
/// next 2..=4 transitions to `Mid`, and remaining context frames (up to 8) to `SkipLo` -> 1 sheet!
pub(crate) fn pack_unet_pyramid(
    inputs: &[SmartCellInput],
    prune_noise: bool,
    auto_zoom_roi: bool,
    max_dim: u32,
) -> Result<SmartCellOutput, String> {
    if inputs.is_empty() {
        return Err("pack_unet_pyramid requires at least one image".to_string());
    }
    #[allow(dead_code)]
    struct Scored {
        orig_idx: usize,
        label: String,
        image: RgbImage,
        role: CellRole,
        roi: Option<RoiBox>,
        mad: f32,
        salience: f32,
    }
    let mut kept: Vec<Scored> = Vec::new();
    let mut pruned_ranges: Vec<(usize, usize)> = Vec::new();
    let mut cur_pruned: Option<usize> = None;
    let mut pruned_count = 0usize;

    for (idx, item) in inputs.iter().enumerate() {
        let mut mad = 0.0f32;
        let mut roi = item.roi_hint;
        if let Some(prev) = kept.last()
            && !(prev.role == CellRole::Zoom && item.role_hint == Some(CellRole::Zoom))
        {
            let diff = diff_rgb_pair(&prev.image, &item.image);
            mad = diff.l1_mad;
            if roi.is_none() {
                roi = diff.roi;
            }
            let redundant = prune_noise
                && inputs.len() >= 4
                && idx + 1 < inputs.len()
                && item.role_hint != Some(CellRole::Peak)
                && item.role_hint != Some(CellRole::Zoom)
                && diff.l1_mad < 1.8
                && diff.ssim2.is_none_or(|s| s >= 93.0);
            if redundant {
                pruned_count += 1;
                if cur_pruned.is_none() {
                    cur_pruned = Some(idx);
                }
                continue;
            }
        }
        if let Some(ps) = cur_pruned.take() {
            pruned_ranges.push((ps, idx - 1));
        }
        let role = item.role_hint.unwrap_or_else(|| {
            if idx == 0 {
                CellRole::Anchor
            } else if mad >= 4.0 {
                CellRole::Delta
            } else {
                CellRole::Context
            }
        });
        let role_bonus = match role {
            CellRole::Peak => 35.0,
            CellRole::Zoom => 30.0,
            CellRole::Delta => 10.0,
            _ => 0.0,
        };
        let roi_bonus = roi.map_or(0.0, |r| if r.area_pct < 38.0 { 12.0 } else { 3.0 });
        kept.push(Scored {
            orig_idx: idx,
            label: item.label.clone(),
            image: item.image.clone(),
            role,
            roi,
            mad,
            salience: mad * 2.5 + role_bonus + roi_bonus,
        });
    }
    if let Some(ps) = cur_pruned.take() {
        pruned_ranges.push((ps, inputs.len() - 1));
    }

    // Rank non-anchor cells by salience to assign SkipHi (top 2), Mid (next 3..4), SkipLo (up to 8)!
    let mut order: Vec<usize> = (0..kept.len()).collect();
    order.sort_by(|&a, &b| {
        kept[b]
            .salience
            .partial_cmp(&kept[a].salience)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let hi_slots = if kept.len() <= 2 {
        kept.len()
    } else if auto_zoom_roi {
        1
    } else {
        2
    };
    let mid_slots = if kept.len() <= 4 {
        kept.len().saturating_sub(hi_slots)
    } else {
        4
    };

    let mut assigned = vec![PyramidTier::SkipLo; kept.len()];
    let mut hi_picked = Vec::new();
    for &i in &order {
        if hi_picked.len() < hi_slots {
            assigned[i] = PyramidTier::SkipHi;
            if kept[i].role == CellRole::Delta || kept[i].role == CellRole::Context {
                kept[i].role = CellRole::Peak;
            }
            hi_picked.push(i);
        }
    }
    let mut mid_picked = 0usize;
    for &i in &order {
        if assigned[i] == PyramidTier::SkipLo && mid_picked < mid_slots {
            assigned[i] = PyramidTier::Mid;
            mid_picked += 1;
        }
    }

    // Cap SkipLo to at most 8 evenly-spaced context cells (always keeping Anchor #0 & last frame).
    let lo_indices: Vec<usize> = (0..kept.len())
        .filter(|&i| assigned[i] == PyramidTier::SkipLo)
        .collect();
    let keep_lo: std::collections::HashSet<usize> = if lo_indices.len() <= 8 {
        lo_indices.into_iter().collect()
    } else {
        let mut set = std::collections::HashSet::new();
        for k in 0..8 {
            let pos = (k * (lo_indices.len() - 1)) / 7;
            set.insert(lo_indices[pos]);
        }
        pruned_count += lo_indices.len().saturating_sub(set.len());
        set
    };

    let mut pcells: Vec<PyramidCell> = Vec::new();
    // Optional Auto-ROI Zoom sits right beside the SkipHi hero cell!
    for (i, item) in kept.iter().enumerate() {
        let tier = assigned[i];
        if tier == PyramidTier::SkipLo && !keep_lo.contains(&i) {
            continue;
        }
        pcells.push(PyramidCell {
            label: item.label.clone(),
            image: item.image.clone(),
            role: item.role,
            tier,
            roi: item.roi,
            detail: (item.mad > 0.1).then(|| format!("Δmad={:.1}", item.mad)),
        });
        if auto_zoom_roi
            && tier == PyramidTier::SkipHi
            && let Some(r) = item.roi
            && r.area_pct > 0.2
            && r.area_pct < 38.0
        {
            let pad_x = (r.w as f64 * 0.35).max(16.0);
            let pad_y = (r.h as f64 * 0.35).max(16.0);
            let rect = CropRect {
                x: (r.x as f64 - pad_x).max(0.0),
                y: (r.y as f64 - pad_y).max(0.0),
                w: r.w as f64 + pad_x * 2.0,
                h: r.h as f64 + pad_y * 2.0,
            };
            if let Some((zimg, (zx, zy, zw, zh))) = crop_and_zoom_rgb(&item.image, rect, 360, 720) {
                pcells.push(PyramidCell {
                    label: format!("ZOOM {}", item.label),
                    image: zimg,
                    role: CellRole::Zoom,
                    tier: PyramidTier::SkipHi,
                    roi: None,
                    detail: Some(format!("crop=[{zx},{zy},{zw}x{zh}]")),
                });
            }
        }
    }

    let skip_hdr = if pruned_ranges.is_empty() {
        String::new()
    } else {
        let rs: Vec<String> = pruned_ranges
            .iter()
            .take(6)
            .map(|(s, e)| format!("#{s}..{e} skip x{}", e - s + 1))
            .collect();
        format!("Skip-frames delisted: {}", rs.join(", "))
    };
    let kept_count = pcells.len();
    let (media, receipt, total_wire_bytes, avg_ssim2) =
        encode_unet_pyramid_sheet("pyramid", &pcells, pruned_count, &skip_hdr, max_dim)?;
    Ok(SmartCellOutput {
        media: vec![media],
        receipt,
        kept_count,
        pruned_count,
        total_wire_bytes,
        avg_ssim2,
    })
}

/// Rolling Multi-Hop U-Net Pyramid History Compaction:
/// When historical tool images stack up past `keep_recent`, instead of erasing old frames OR
/// keeping them all at flat full resolution, compresses overflow history down the U-Net pyramid:
/// - **SkipHi**: the most recent / highest-delta evicted frame (`2x` area)
/// - **Mid**: key intermediate transition frames (`1x` area)
/// - **SkipLo**: oldest deduplicated anchor context frames (`0.25x` area)
/// Packed into ONE compact `RollingCompact` pyramid sheet (~30–65 KB)!
pub(crate) fn compact_rolling_tool_images(history: &mut [ChatMsg], keep_recent: usize) -> usize {
    let total_imgs: usize = history
        .iter()
        .filter(|m| m.role == ChatRole::Tool)
        .map(|m| m.attachments.len())
        .sum();
    if total_imgs <= keep_recent {
        return 0;
    }

    let mut overflow = total_imgs - keep_recent;
    let mut evicted_thumbs: Vec<(String, RgbImage)> = Vec::new();
    let mut last_evicted_msg_idx: Option<usize> = None;
    let mut evicted_count = 0usize;

    for (msg_idx, msg) in history.iter_mut().enumerate() {
        if overflow == 0 {
            break;
        }
        if msg.role != ChatRole::Tool || msg.attachments.is_empty() {
            continue;
        }
        let n = msg.attachments.len();
        if n <= overflow {
            for (k, media) in msg.attachments.iter().enumerate() {
                if let Media::Image { b64, .. } = media
                    && let Ok(raw) =
                        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, b64)
                    && let Ok(rgb) = super::codec::decode_to_rgb(&raw)
                {
                    evicted_thumbs.push((format!("H{msg_idx}#{k}"), fit_rgb(&rgb, 384)));
                }
            }
            msg.attachments = [].into();
            msg.content = format!(
                "{}\n[SmartCell rolling U-Net pyramid compressed {n} earlier image(s)]",
                msg.content
            )
            .into();
            overflow -= n;
            evicted_count += n;
            last_evicted_msg_idx = Some(msg_idx);
        }
    }

    if let Some(target_idx) = last_evicted_msg_idx
        && !evicted_thumbs.is_empty()
        && keep_recent >= 2
    {
        let mut selected: Vec<(String, RgbImage, CellRole, f32)> = Vec::new();
        for (i, (lbl, img)) in evicted_thumbs.iter().enumerate() {
            if i == 0 {
                selected.push((lbl.clone(), img.clone(), CellRole::Anchor, 0.0));
            } else {
                let prev = &selected.last().unwrap().1;
                let d = diff_rgb_pair(prev, img);
                let is_last = i + 1 == evicted_thumbs.len();
                if is_last || d.l1_mad >= 2.0 || d.ssim2.is_some_and(|s| s < 91.0) {
                    let role = if d.l1_mad >= 6.0 {
                        CellRole::Peak
                    } else {
                        CellRole::Delta
                    };
                    selected.push((lbl.clone(), img.clone(), role, d.l1_mad));
                }
            }
        }
        // Assign U-Net tiers across temporal age: newest + top peak -> SkipHi, mid -> Mid, oldest -> SkipLo!
        let n = selected.len();
        let best_peak_idx = selected
            .iter()
            .enumerate()
            .max_by(|a, b| {
                a.1.3
                    .partial_cmp(&b.1.3)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(i, _)| i)
            .unwrap_or(n.saturating_sub(1));
        let mut pcells = Vec::new();
        for (i, (lbl, img, role, _)) in selected.into_iter().enumerate() {
            let tier = if i + 1 == n || i == best_peak_idx {
                PyramidTier::SkipHi
            } else if i * 2 >= n {
                PyramidTier::Mid
            } else {
                PyramidTier::SkipLo
            };
            pcells.push(PyramidCell {
                label: lbl,
                image: img,
                role,
                tier,
                roi: None,
                detail: None,
            });
        }
        let strip = render_unet_pyramid(&pcells, 896);
        if let Ok(enc) = encode_smart(&strip, EncodeProfile::RollingCompact)
            && let Ok(media) = enc.into_media("rolling-unet-pyramid")
        {
            history[target_idx].attachments = [media].into();
        }
    }

    evicted_count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smartcell_prunes_static_noise_and_highlights_peak_with_zoom() {
        let base = RgbImage::from_pixel(240, 180, Rgb([90, 95, 100]));
        let mut peak = base.clone();
        // Localized moving subject at (100..130, 60..110)
        for y in 60..110 {
            for x in 100..130 {
                peak.put_pixel(x, y, Rgb([235, 60, 45]));
            }
        }
        let inputs = vec![
            SmartCellInput {
                label: "f000".into(),
                image: base.clone(),
                role_hint: None,
                roi_hint: None,
            },
            SmartCellInput {
                label: "f001".into(),
                image: base.clone(),
                role_hint: None,
                roi_hint: None,
            },
            SmartCellInput {
                label: "f002".into(),
                image: base.clone(),
                role_hint: None,
                roi_hint: None,
            },
            SmartCellInput {
                label: "f003".into(),
                image: base.clone(),
                role_hint: None,
                roi_hint: None,
            },
            SmartCellInput {
                label: "f004".into(),
                image: peak.clone(),
                role_hint: None,
                roi_hint: None,
            },
            SmartCellInput {
                label: "f005".into(),
                image: base.clone(),
                role_hint: None,
                roi_hint: None,
            },
        ];
        let out = pack_smartcells(&inputs, true, true, 1280).expect("pack");
        assert_eq!(out.pruned_count, 3, "must prune 3 static noise frames");
        assert!(
            out.kept_count >= 4,
            "must keep anchor, peak, tail, and injected ROI zoom"
        );
        assert!(out.receipt.contains("Pruned noise:"));
        assert!(out.receipt.contains("PEAK"));
        assert!(out.receipt.contains("ZOOM"));
        assert_eq!(out.media.len(), 1);
    }

    #[test]
    fn smartcell_diff_card_detects_change_and_ssim2() {
        let a = RgbImage::from_pixel(160, 120, Rgb([120, 120, 120]));
        let mut b = a.clone();
        for y in 40..80 {
            for x in 50..100 {
                b.put_pixel(x, y, Rgb([240, 30, 30]));
            }
        }
        let (media, receipt) = build_diff_smartcell("before", &a, "after", &b).expect("diff");
        assert!(matches!(media, Media::Image { .. }));
        assert!(receipt.contains("SSIMULACRA2="));
        assert!(receipt.contains("changed_roi=["));
    }

    #[test]
    fn smartcell_rolling_session_dedupes_identical_cells() {
        reset_session_ledger();
        let img = RgbImage::from_pixel(64, 64, Rgb([42, 84, 126]));
        let (id1, hit1) = check_or_register_cell(&img, "64x64", true);
        assert!(hit1.is_none());
        let (id2, hit2) = check_or_register_cell(&img, "64x64", true);
        assert_eq!(id1, id2);
        assert!(hit2.is_some());
    }
}
