//! High-resolution ordered 8×8 Bayer optical-glass dithering for native-pixel
//! `angel-glass` dotmax surfaces (Excalibur intro, Mountain/Wizard vista,
//! telemetry charts, and living optical-border flourishes).
//!
//! Unlike 1-bit 4×4 Braille dithering, every native display pixel is quantized
//! across 5 calibrated optical-glass tonal stops using the canonical 64-level
//! 8×8 Bayer threshold matrix — producing silky, crisp, zero-shimmer stippled
//! glass halftones that stay completely transparent over empty space.

use image::{GrayImage, Rgba, RgbaImage};

/// Canonical 8×8 ordered Bayer threshold matrix (`0..64`).
pub(crate) const BAYER_8X8: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

/// Normalized 8×8 Bayer threshold in `(0.0, 1.0)` at pixel `(x, y)`.
#[inline]
pub(crate) fn bayer8(x: u32, y: u32) -> f32 {
    (f32::from(BAYER_8X8[(y & 7) as usize][(x & 7) as usize]) + 0.5) / 64.0
}

/// Calibrated 5-stop optical-glass tint palettes for high-resolution dithering.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OpticalTint {
    /// Brushed glacial silver-ice with sapphire-slate shadows and diamond specular highlights (Frost).
    GlacialSilver,
    /// Deep OLED obsidian-steel shadow with crisp diamond ice-cyan highlights (Dark).
    ObsidianIce,
    /// Dual-pole `frost-glass.css` electric royal-violet shadow refracting into electric cyan steel (Neon).
    NeonPrism,
    /// Sleek obsidian-jade shadow rising through photonic emerald into luminous mint-white glints (Matrix).
    MatrixPhosphor,
    /// Cool optical teal-cyan for live telemetry waves and charts.
    GlacialTeal,
    /// Warm champagne-amber optical luminescence for ambient-fire accents.
    AmbientFire,
    /// Alchemical seafoam-mint for verified / launch highlights.
    VerifiedMint,
}

impl OpticalTint {
    /// Map the active cockpit visual theme to its calibrated 5-stop optical-glass dithering ramp.
    pub(crate) const fn for_theme(theme: crate::ui::hud::VisualTheme) -> Self {
        match theme {
            crate::ui::hud::VisualTheme::Frost => Self::GlacialSilver,
            crate::ui::hud::VisualTheme::DeepDark => Self::ObsidianIce,
            crate::ui::hud::VisualTheme::Neon => Self::NeonPrism,
            crate::ui::hud::VisualTheme::Matrix => Self::MatrixPhosphor,
        }
    }

    /// Five RGBA tonal stops from transparent void (`0`) to diamond specular (`4`).
    pub(crate) const fn stops(self) -> [[u8; 4]; 5] {
        match self {
            Self::GlacialSilver => [
                [0, 0, 0, 0],
                [38, 76, 104, 102],
                [92, 160, 196, 176],
                [164, 216, 238, 228],
                [232, 247, 255, 255],
            ],
            Self::ObsidianIce => [
                [0, 0, 0, 0],
                [28, 56, 78, 96],
                [78, 142, 176, 172],
                [152, 212, 236, 228],
                [230, 248, 255, 255],
            ],
            Self::NeonPrism => [
                [0, 0, 0, 0],
                [102, 58, 214, 108],
                [78, 134, 246, 182],
                [108, 214, 255, 232],
                [226, 248, 255, 255],
            ],
            Self::MatrixPhosphor => [
                [0, 0, 0, 0],
                [14, 88, 48, 104],
                [36, 174, 96, 180],
                [98, 238, 158, 232],
                [216, 255, 232, 255],
            ],
            Self::GlacialTeal => [
                [0, 0, 0, 0],
                [20, 72, 92, 96],
                [42, 152, 184, 178],
                [102, 220, 240, 230],
                [218, 248, 255, 255],
            ],
            Self::AmbientFire => [
                [0, 0, 0, 0],
                [82, 48, 22, 96],
                [184, 118, 48, 178],
                [244, 184, 90, 232],
                [255, 240, 200, 255],
            ],
            Self::VerifiedMint => [
                [0, 0, 0, 0],
                [22, 78, 66, 96],
                [48, 174, 140, 178],
                [104, 238, 188, 232],
                [224, 255, 242, 255],
            ],
        }
    }
}

/// Quantize a single continuous luminance value `luma` (`0.0..=1.0`) at `(x, y)`
/// into a crisp 5-stop 8×8 Bayer dithered optical-glass RGBA pixel.
#[inline]
pub(crate) fn dither_pixel(x: u32, y: u32, luma: f32, tint: OpticalTint) -> [u8; 4] {
    let v = luma.clamp(0.0, 1.0);
    if v <= 0.008 {
        return [0, 0, 0, 0];
    }
    let stops = tint.stops();
    let scaled = v * 4.0;
    let lo = (scaled.floor() as usize).min(3);
    let frac = scaled - lo as f32;
    let idx = if frac > bayer8(x, y) { lo + 1 } else { lo };
    stops[idx]
}

/// Convert a native-resolution grayscale luminance field into a razor-crisp
/// multi-stop 8×8 Bayer ordered-dithered optical-glass RGBA image.
///
/// Empty (`0`) background pixels stay 100% transparent (`alpha == 0`) so the
/// frozen-lake optical backdrop shines cleanly underneath. `opacity` (`0..=255`)
/// dissolves dots smoothly without random shimmer.
pub(crate) fn dither_gray_to_rgba(
    gray: &GrayImage,
    opacity: u8,
    tint: OpticalTint,
) -> RgbaImage {
    let (w, h) = gray.dimensions();
    let mut out = RgbaImage::new(w, h);
    if opacity == 0 || w == 0 || h == 0 {
        return out;
    }
    let stops = tint.stops();
    let op = f32::from(opacity) / 255.0;
    let src = gray.as_raw();
    let dst = out.as_mut();
    for y in 0..h {
        let row_bayer = &BAYER_8X8[(y & 7) as usize];
        let row_off = (y * w) as usize;
        for x in 0..w {
            let level = src[row_off + x as usize];
            if level == 0 {
                continue;
            }
            // Lift dark-midtones gracefully while fading cleanly as `opacity` falls.
            let v = (f32::from(level) / 255.0) * op;
            if v <= 0.012 {
                continue;
            }
            let scaled = v * 4.0;
            let lo = (scaled.floor() as usize).min(3);
            let frac = scaled - lo as f32;
            let thresh = (f32::from(row_bayer[(x & 7) as usize]) + 0.5) / 64.0;
            let px = stops[if frac > thresh { lo + 1 } else { lo }];
            if px[3] > 0 {
                let o = (row_off + x as usize) * 4;
                dst[o..o + 4].copy_from_slice(&px);
            }
        }
    }
    out
}

/// Render a high-resolution native-pixel telemetry line chart with an anti-aliased
/// luminous optical curve, 8×8 Bayer ordered-dithered vertical area gradient,
/// subtle dotted guide rails, and crisp diamond vertex nodes.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn render_hires_line_chart(
    series: &[f32],
    width_px: u32,
    height_px: u32,
    tint: OpticalTint,
) -> RgbaImage {
    let (w, h) = (width_px.max(16), height_px.max(12));
    let mut out = RgbaImage::new(w, h);
    if series.len() < 2 {
        return out;
    }
    let lo = series.iter().copied().fold(f32::INFINITY, f32::min);
    let hi = series.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    if !lo.is_finite() || !hi.is_finite() {
        return out;
    }
    let span = (hi - lo).max(1e-6);
    let pad_x = 4.0f32;
    let pad_y = 4.0f32;
    let plot_w = (w as f32 - pad_x * 2.0).max(2.0);
    let plot_h = (h as f32 - pad_y * 2.0).max(2.0);
    let n = series.len();

    // Precompute smooth per-pixel curve y-values via piecewise Catmull-Rom interpolation.
    let sample_y = |x_px: u32| -> f32 {
        let u = ((x_px as f32 - pad_x) / plot_w).clamp(0.0, 1.0);
        let pos = u * (n - 1) as f32;
        let i1 = (pos.floor() as usize).min(n - 2);
        let t = pos - i1 as f32;
        let i0 = i1.saturating_sub(1);
        let i2 = (i1 + 1).min(n - 1);
        let i3 = (i1 + 2).min(n - 1);
        let (p0, p1, p2, p3) = (series[i0], series[i1], series[i2], series[i3]);
        let t2 = t * t;
        let t3 = t2 * t;
        let interp = 0.5
            * ((2.0 * p1)
                + (-p0 + p2) * t
                + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
                + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3);
        let frac = ((interp - lo) / span).clamp(0.0, 1.0);
        pad_y + (1.0 - frac) * plot_h
    };

    let curve_y: Vec<f32> = (0..w).map(sample_y).collect();
    let stops = tint.stops();

    // Subtle horizontal dotted optical reference guides (25%, 50%, 75%).
    for &frac in &[0.25f32, 0.50, 0.75] {
        let gy = (pad_y + frac * plot_h).round() as u32;
        if gy < h {
            for x in (pad_x as u32..(w.saturating_sub(pad_x as u32))).step_by(4) {
                out.put_pixel(x, gy, Rgba([54, 96, 122, 68]));
            }
        }
    }

    // Fill area below curve with silky 8×8 Bayer dithered vertical optical veil,
    // plus crisp perpendicular-distance anti-aliased optical filament along the curve.
    let base_y = pad_y + plot_h;
    for x in (pad_x as u32)..(w.saturating_sub(pad_x as u32)) {
        let cy = curve_y[x as usize];
        let cy_prev = curve_y[x.saturating_sub(1) as usize];
        let cy_next = curve_y[(x + 1).min(w - 1) as usize];
        let slope = (cy_next - cy_prev) * 0.5;
        let inv_norm = 1.0 / (1.0 + slope * slope).sqrt();

        for y in 0..h {
            let yf = y as f32;
            let d = (yf - cy).abs() * inv_norm;
            let mut luma = 0.0f32;
            // Ordered Bayer area fill under the spline.
            if yf >= cy && yf <= base_y {
                let depth = ((yf - cy) / (base_y - cy).max(1.0)).clamp(0.0, 1.0);
                luma = luma.max((1.0 - depth).powf(1.6) * 0.52);
            }
            // Crisp glowing filament core + soft halo.
            if d < 5.5 {
                let core = (-d * d / 0.85).exp() * 0.96;
                let halo = (-d * d / 6.5).exp() * 0.34;
                luma = luma.max(core).max(halo);
            }
            if luma > 0.015 {
                let px = dither_pixel(x, y, luma, tint);
                if px[3] > 0 {
                    out.put_pixel(x, y, Rgba(px));
                }
            }
        }
    }

    // Crisp diamond highlight node at the newest data point (rightmost vertex).
    let last_x = (pad_x + plot_w).round().clamp(1.0, (w - 2) as f32) as i32;
    let last_y = curve_y[last_x as usize].round().clamp(1.0, (h - 2) as f32) as i32;
    for dy in -2i32..=2 {
        for dx in -2i32..=2 {
            let manhattan = dx.abs() + dy.abs();
            if manhattan <= 2 {
                let px = if manhattan == 0 { stops[4] } else { stops[3] };
                out.put_pixel((last_x + dx) as u32, (last_y + dy) as u32, Rgba(px));
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bayer8_covers_all_64_distinct_thresholds_uniformly() {
        let mut seen = [false; 64];
        for row in BAYER_8X8 {
            for v in row {
                seen[usize::from(v)] = true;
            }
        }
        assert!(seen.iter().all(|&ok| ok), "all 64 Bayer levels present");
        for y in 0..8 {
            for x in 0..8 {
                let t = bayer8(x, y);
                assert!(t > 0.0 && t < 1.0);
            }
        }
    }

    #[test]
    fn dither_gray_preserves_transparency_and_multi_stop_gradation() {
        let mut gray = GrayImage::new(64, 16);
        for y in 0..16u32 {
            for x in 0..64u32 {
                let v = if x < 8 { 0 } else { ((x - 8) * 255 / 55) as u8 };
                gray.put_pixel(x, y, image::Luma([v]));
            }
        }
        let rgba = dither_gray_to_rgba(&gray, 255, OpticalTint::GlacialSilver);
        for y in 0..16u32 {
            for x in 0..8u32 {
                assert_eq!(rgba.get_pixel(x, y).0[3], 0, "empty background stays clear");
            }
        }
        let mut distinct_alphas = std::collections::HashSet::new();
        for px in rgba.pixels() {
            if px.0[3] > 0 {
                distinct_alphas.insert(px.0[3]);
            }
        }
        assert!(
            distinct_alphas.len() >= 3,
            "multi-stop dithering must emit multiple optical alpha stops, got {distinct_alphas:?}"
        );
        let faded = dither_gray_to_rgba(&gray, 0, OpticalTint::GlacialSilver);
        assert!(faded.pixels().all(|p| p.0[3] == 0));
    }

    #[test]
    fn hires_line_chart_renders_non_empty_transparent_canvas() {
        let series = [0.1, 0.25, 0.22, 0.48, 0.62, 0.58, 0.85, 0.94];
        let img = render_hires_line_chart(&series, 240, 80, OpticalTint::GlacialTeal);
        assert_eq!(img.dimensions(), (240, 80));
        assert_eq!(img.get_pixel(0, 0).0[3], 0, "top-left corner stays clear");
        let lit = img.pixels().filter(|p| p.0[3] > 0).count();
        assert!(lit > 400, "chart should render curve + dithered veil, got {lit} px");
    }
}
