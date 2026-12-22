//! Pure-Rust deterministic image & sequence analyzer with calibrated `% confidence`
//! pre-tagging, grid/board structure detection, motion/foreground ROI tracking,
//! and static/noise duplicate scoring. Zero ML weights, zero Python/OpenCV needed.

use super::codec::{fit_rgb, is_monochrome_rgb, rgb_to_gray, ssim2_score};
use image::{GrayImage, Luma, RgbImage};
use imageproc::region_labelling::{Connectivity, connected_components};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PreTag {
    pub label: String,
    pub confidence_pct: u8,
    pub detail: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GridDetection {
    pub rows: u32,
    pub cols: u32,
    pub bounds: [u32; 4], // [x0, y0, x1, y1]
    pub confidence_pct: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RoiBox {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub area_pct: f32,
    pub bottom_y: u32,
    pub centroid: (u32, u32),
    pub confidence_pct: u8,
}

#[derive(Clone, Debug)]
pub(crate) struct SalientRegion {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub color_hint: &'static str,
    pub confidence_pct: u8,
}

#[derive(Clone, Debug)]
pub(crate) struct GridCellOccupancy {
    pub coord: String,
    pub color_hint: &'static str,
    pub fg_pct: u8,
    pub confidence_pct: u8,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub(crate) struct ImageAnalysis {
    pub width: u32,
    pub height: u32,
    pub is_monochrome: bool,
    pub is_synthetic: bool,
    pub unique_colors: usize,
    pub edge_density: f32,
    pub axis_edge_ratio: f32,
    pub flat_fraction: f32,
    pub sharpness: f32,
    pub mean_luma: f32,
    pub std_luma: f32,
    pub grid: Option<GridDetection>,
    pub salient: Vec<SalientRegion>,
    pub tags: Vec<PreTag>,
}

impl ImageAnalysis {
    /// Compact deterministic one-line pre-tag summary for VLM grounding.
    pub(crate) fn format_line(&self) -> String {
        let mut parts: Vec<String> = self
            .tags
            .iter()
            .map(|t| match &t.detail {
                Some(d) => format!("{}({d}, {}%)", t.label, t.confidence_pct),
                None => format!("{}({}%)", t.label, t.confidence_pct),
            })
            .collect();
        if let Some(g) = self.grid {
            parts.insert(
                0,
                format!(
                    "regular_grid({}x{}, bounds=[{},{},{},{}], {}%)",
                    g.cols,
                    g.rows,
                    g.bounds[0],
                    g.bounds[1],
                    g.bounds[2],
                    g.bounds[3],
                    g.confidence_pct
                ),
            );
        }
        let salient_s = if self.salient.is_empty() {
            String::new()
        } else {
            let items: Vec<String> = self
                .salient
                .iter()
                .take(4)
                .map(|r| {
                    format!(
                        "[{},{},{},{}]({} {}%)",
                        r.x, r.y, r.w, r.h, r.color_hint, r.confidence_pct
                    )
                })
                .collect();
            format!(" | salient_rois: {}", items.join(", "))
        };
        format!(
            "{}x{} [luma={:.0}±{:.0}, edge={:.1}%, sharp={:.0}] tags: {}{salient_s}",
            self.width,
            self.height,
            self.mean_luma,
            self.std_luma,
            self.edge_density * 100.0,
            self.sharpness,
            if parts.is_empty() {
                "general(75%)".to_string()
            } else {
                parts.join(", ")
            }
        )
    }
}

/// Classify average RGB into a simple human/VLM color hint (100% deterministic).
pub(crate) fn classify_rgb_color(r: u8, g: u8, b: u8) -> &'static str {
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    let sat = max_c.saturating_sub(min_c);
    if sat < 24 {
        if max_c < 55 {
            "dark"
        } else if min_c > 205 {
            "light"
        } else {
            "gray"
        }
    } else if r >= g.saturating_add(35) && r >= b.saturating_add(35) {
        if g > 130 { "orange" } else { "red" }
    } else if g >= r.saturating_add(25) && g >= b.saturating_add(25) {
        "green"
    } else if b >= r.saturating_add(30) && b >= g.saturating_add(20) {
        "blue"
    } else if r > 170 && g > 160 && b < 110 {
        "yellow"
    } else if r > 140 && b > 140 && g < 120 {
        "magenta"
    } else if g > 150 && b > 150 && r < 120 {
        "cyan"
    } else {
        "colored"
    }
}

/// Analyze a single `RgbImage` and emit calibrated deterministic `% confidence` pre-tags.
pub(crate) fn analyze_image(img: &RgbImage) -> ImageAnalysis {
    let (w, h) = (img.width(), img.height());
    let mono = is_monochrome_rgb(img);
    let work = fit_rgb(img, 384);
    let gray = rgb_to_gray(&work);
    let (ww, wh) = (gray.width(), gray.height());

    // Sample unique quantized colors (5-bit per channel) and flat-neighbor fraction.
    let mut colors: HashSet<u16> = HashSet::new();
    let raw = work.as_raw();
    let step_px = ((ww as usize * wh as usize) / 8192).max(1);
    for idx in (0..(ww as usize * wh as usize)).step_by(step_px) {
        let b = idx * 3;
        let q = (((raw[b] >> 3) as u16) << 10)
            | (((raw[b + 1] >> 3) as u16) << 5)
            | ((raw[b + 2] >> 3) as u16);
        colors.insert(q);
    }
    let unique_colors = colors.len();

    let graw = gray.as_raw();
    let n = graw.len().max(1);
    let sum: u64 = graw.iter().map(|&v| v as u64).sum();
    let mean = sum as f64 / n as f64;
    let var: f64 = graw
        .iter()
        .map(|&v| {
            let d = v as f64 - mean;
            d * d
        })
        .sum::<f64>()
        / n as f64;
    let std_luma = var.sqrt() as f32;

    // Fast Sobel-like gradient & axis-aligned ratio + flat-pixel fraction.
    let mut flat_cnt = 0u64;
    let mut strong_edges = 0u64;
    let mut axis_edges = 0u64;
    let mut total_inner = 0u64;
    let mut lap_sq_sum = 0f64;
    let mut col_energy = vec![0u64; ww as usize];
    let mut row_energy = vec![0u64; wh as usize];

    if ww >= 3 && wh >= 3 {
        let stride = ww as usize;
        for y in 1..(wh as usize - 1) {
            let row_off = y * stride;
            for x in 1..(ww as usize - 1) {
                let c = graw[row_off + x] as i32;
                let gx = (graw[row_off + x + 1] as i32 - graw[row_off + x - 1] as i32).abs();
                let gy =
                    (graw[row_off + stride + x] as i32 - graw[row_off - stride + x] as i32).abs();
                let lap = (4 * c
                    - graw[row_off + x - 1] as i32
                    - graw[row_off + x + 1] as i32
                    - graw[row_off - stride + x] as i32
                    - graw[row_off + stride + x] as i32) as f64;
                lap_sq_sum += lap * lap;
                let mag = gx + gy;
                total_inner += 1;
                if (c - graw[row_off + x - 1] as i32).abs() <= 2
                    && (c - graw[row_off - stride + x] as i32).abs() <= 2
                {
                    flat_cnt += 1;
                }
                if mag >= 36 {
                    strong_edges += 1;
                    if gx >= gy * 3 || gy >= gx * 3 {
                        axis_edges += 1;
                    }
                    col_energy[x] += gx as u64;
                    row_energy[y] += gy as u64;
                }
            }
        }
    }

    let denom = total_inner.max(1) as f32;
    let flat_fraction = flat_cnt as f32 / denom;
    let edge_density = strong_edges as f32 / denom;
    let sharpness = (lap_sq_sum / total_inner.max(1) as f64).sqrt() as f32;
    let axis_edge_ratio = if strong_edges > 20 {
        axis_edges as f32 / strong_edges as f32
    } else {
        0.0
    };

    // Detect regular N×M grids via strong periodic peaks in horizontal/vertical edge projections.
    let grid = detect_regular_grid(&gray, &col_energy, &row_energy, ww, wh, w, h);
    let salient = detect_salient_regions(&work, &gray, w, h, mean as f32, std_luma);

    // Heuristic synthetic/UI/crisp score vs photographic/natural score.
    let is_synthetic = flat_fraction >= 0.48
        || (unique_colors <= 160 && axis_edge_ratio >= 0.55)
        || grid.is_some();

    let mut tags = Vec::new();
    if std_luma < 4.5 && edge_density < 0.005 {
        let conf = (99.0 - std_luma * 2.0).clamp(80.0, 99.0) as u8;
        tags.push(PreTag {
            label: "low_info_blank".into(),
            confidence_pct: conf,
            detail: None,
        });
    } else {
        if mono {
            tags.push(PreTag {
                label: "monochrome".into(),
                confidence_pct: 99,
                detail: None,
            });
        }
        if is_synthetic {
            let synth_conf = (68.0
                + (flat_fraction.min(0.95) * 24.0)
                + (axis_edge_ratio * 10.0)
                + if unique_colors < 96 { 6.0 } else { 0.0 })
            .clamp(70.0, 98.0) as u8;
            if grid.is_some() {
                tags.push(PreTag {
                    label: "grid_or_board".into(),
                    confidence_pct: grid.unwrap().confidence_pct,
                    detail: None,
                });
            } else if flat_fraction >= 0.65 && edge_density >= 0.04 && axis_edge_ratio >= 0.45 {
                tags.push(PreTag {
                    label: "ui_or_document".into(),
                    confidence_pct: synth_conf,
                    detail: None,
                });
            } else {
                tags.push(PreTag {
                    label: "synthetic_crisp".into(),
                    confidence_pct: synth_conf,
                    detail: None,
                });
            }
        } else {
            let photo_conf = (65.0
                + ((1.0 - flat_fraction).min(0.9) * 25.0)
                + if unique_colors > 400 { 8.0 } else { 0.0 })
            .clamp(68.0, 97.0) as u8;
            tags.push(PreTag {
                label: "photo_or_video".into(),
                confidence_pct: photo_conf,
                detail: None,
            });
        }
        if edge_density >= 0.14 && flat_fraction >= 0.35 {
            let txt_conf = (72.0 + edge_density.min(0.4) * 55.0).clamp(74.0, 94.0) as u8;
            tags.push(PreTag {
                label: "fine_detail_or_text".into(),
                confidence_pct: txt_conf,
                detail: None,
            });
        }
    }

    ImageAnalysis {
        width: w,
        height: h,
        is_monochrome: mono,
        is_synthetic,
        unique_colors,
        edge_density,
        axis_edge_ratio,
        flat_fraction,
        sharpness,
        mean_luma: mean as f32,
        std_luma,
        grid,
        salient,
        tags,
    }
}

/// Detect top 1..=4 high-contrast / color-distinct salient regions on a single image so VLMs
/// immediately have exact pixel `[x, y, w, h]` coordinates for `crop` zoom on Hop 1.
fn detect_salient_regions(
    work: &RgbImage,
    gray: &GrayImage,
    orig_w: u32,
    orig_h: u32,
    mean_luma: f32,
    std_luma: f32,
) -> Vec<SalientRegion> {
    let (ww, wh) = (gray.width(), gray.height());
    let n = (ww as usize) * (wh as usize);
    if n < 64 || std_luma < 5.0 {
        return Vec::new();
    }
    // Estimate dominant background RGB from image border pixels.
    let wraw = work.as_raw();
    let mut bg_r = 0u64;
    let mut bg_g = 0u64;
    let mut bg_b = 0u64;
    let mut bcnt = 0u64;
    for x in 0..ww as usize {
        for &y in &[0usize, wh as usize - 1] {
            let o = (y * ww as usize + x) * 3;
            bg_r += wraw[o] as u64;
            bg_g += wraw[o + 1] as u64;
            bg_b += wraw[o + 2] as u64;
            bcnt += 1;
        }
    }
    let br = (bg_r / bcnt.max(1)) as i32;
    let bg = (bg_g / bcnt.max(1)) as i32;
    let bb = (bg_b / bcnt.max(1)) as i32;

    let luma_thresh = (std_luma * 1.4).clamp(28.0, 75.0);
    let mut mask = GrayImage::new(ww, wh);
    let mraw = mask.as_mut();
    let graw = gray.as_raw();
    for i in 0..n {
        let o = i * 3;
        let color_dist = (wraw[o] as i32 - br).abs()
            + (wraw[o + 1] as i32 - bg).abs()
            + (wraw[o + 2] as i32 - bb).abs();
        let luma_dist = (graw[i] as f32 - mean_luma).abs();
        if color_dist >= 135 || luma_dist >= luma_thresh * 1.35 {
            mraw[i] = 255;
        }
    }

    let cc = connected_components(&mask, Connectivity::Eight, Luma([0u8]));
    // tuple: (count, min_x, min_y, max_x, max_y, sum_r, sum_g, sum_b)
    let mut stats: Vec<(u32, u32, u32, u32, u32, u64, u64, u64)> = Vec::new();
    for y in 0..wh {
        for x in 0..ww {
            let lbl = cc.get_pixel(x, y)[0] as usize;
            if lbl == 0 {
                continue;
            }
            if lbl >= stats.len() {
                stats.resize(lbl + 1, (0, u32::MAX, u32::MAX, 0, 0, 0, 0, 0));
            }
            let s = &mut stats[lbl];
            let o = (y as usize * ww as usize + x as usize) * 3;
            s.0 += 1;
            s.1 = s.1.min(x);
            s.2 = s.2.min(y);
            s.3 = s.3.max(x);
            s.4 = s.4.max(y);
            s.5 += wraw[o] as u64;
            s.6 += wraw[o + 1] as u64;
            s.7 += wraw[o + 2] as u64;
        }
    }

    let sx = orig_w as f32 / ww.max(1) as f32;
    let sy = orig_h as f32 / wh.max(1) as f32;
    let min_px = (n / 800).max(16) as u32;
    let max_px = (n * 35 / 100) as u32;
    let mut cands: Vec<_> = stats
        .into_iter()
        .filter(|s| s.0 >= min_px && s.0 <= max_px)
        .collect();
    cands.sort_by(|a, b| b.0.cmp(&a.0));

    cands
        .into_iter()
        .take(4)
        .map(|(cnt, x0, y0, x1, y1, sr, sg, sb)| {
            let px0 = (x0 as f32 * sx).floor() as u32;
            let py0 = (y0 as f32 * sy).floor() as u32;
            let px1 = ((x1 + 1) as f32 * sx).ceil().min(orig_w as f32) as u32;
            let py1 = ((y1 + 1) as f32 * sy).ceil().min(orig_h as f32) as u32;
            let ar = (sr / cnt as u64) as u8;
            let ag = (sg / cnt as u64) as u8;
            let ab = (sb / cnt as u64) as u8;
            let fill = cnt as f32 / (((x1 - x0 + 1) * (y1 - y0 + 1)).max(1) as f32);
            let conf = (72.0 + fill * 22.0).clamp(72.0, 96.0) as u8;
            SalientRegion {
                x: px0,
                y: py0,
                w: px1.saturating_sub(px0).max(1),
                h: py1.saturating_sub(py0).max(1),
                color_hint: classify_rgb_color(ar, ag, ab),
                confidence_pct: conf,
            }
        })
        .collect()
}

/// Pure-Rust per-cell occupancy probe for any detected regular `N×M` grid (boards, tables,
/// matrices, icon grids): compares each cell's interior against its own outer cell margin
/// (works on alternating light/dark checkerboards AND uniform grids alike!).
pub(crate) fn probe_grid_cells(img: &RgbImage, grid: GridDetection) -> Vec<GridCellOccupancy> {
    if grid.rows == 0 || grid.cols == 0 || grid.rows * grid.cols > 256 {
        return Vec::new();
    }
    let bx0 = grid.bounds[0];
    let by0 = grid.bounds[1];
    let bw = grid.bounds[2].saturating_sub(bx0);
    let bh = grid.bounds[3].saturating_sub(by0);
    if bw < grid.cols * 8 || bh < grid.rows * 8 {
        return Vec::new();
    }
    let cw = bw as f64 / grid.cols as f64;
    let ch = bh as f64 / grid.rows as f64;
    let mut occupied = Vec::new();

    for r in 0..grid.rows {
        for c in 0..grid.cols {
            let x0 = (bx0 as f64 + c as f64 * cw).round() as u32;
            let y0 = (by0 as f64 + r as f64 * ch).round() as u32;
            let x1 = (bx0 as f64 + (c + 1) as f64 * cw)
                .round()
                .min(img.width() as f64) as u32;
            let y1 = (by0 as f64 + (r + 1) as f64 * ch)
                .round()
                .min(img.height() as f64) as u32;
            let w = x1.saturating_sub(x0);
            let h = y1.saturating_sub(y0);
            if w < 8 || h < 8 {
                continue;
            }
            // Estimate cell background color from median of its 4 inner corners (immune to a
            // single corner rank/file label like '8' or 'a' printed inside edge squares!).
            let mx = (w / 7).max(2);
            let my = (h / 7).max(2);
            let corner_pts = [
                (x0 + mx, y0 + my),
                (x1 - 1 - mx, y0 + my),
                (x0 + mx, y1 - 1 - my),
                (x1 - 1 - mx, y1 - 1 - my),
            ];
            let mut crs = [0i32; 4];
            let mut cgs = [0i32; 4];
            let mut cbs = [0i32; 4];
            for (ci, &(px, py)) in corner_pts.iter().enumerate() {
                let p = img.get_pixel(px, py);
                crs[ci] = p[0] as i32;
                cgs[ci] = p[1] as i32;
                cbs[ci] = p[2] as i32;
            }
            crs.sort_unstable();
            cgs.sort_unstable();
            cbs.sort_unstable();
            let cr = (crs[1] + crs[2]) / 2;
            let cg = (cgs[1] + cgs[2]) / 2;
            let cb = (cbs[1] + cbs[2]) / 2;

            // Scan inner [20%..80%] core of the cell (avoids grid borders and edge labels) so
            // both filled pieces and thin hollow outline glyphs are detected cleanly.
            let imx = (w / 5).max(2);
            let imy = (h / 5).max(2);
            let ix0 = x0 + imx;
            let iy0 = y0 + imy;
            let ix1 = x1.saturating_sub(imx);
            let iy1 = y1.saturating_sub(imy);
            let mut total = 0u32;
            let mut fg = 0u32;
            let mut fr = 0u64;
            let mut fgg = 0u64;
            let mut fb = 0u64;
            for y in iy0..iy1 {
                for x in ix0..ix1 {
                    let p = img.get_pixel(x, y);
                    let dist = (p[0] as i32 - cr).abs()
                        + (p[1] as i32 - cg).abs()
                        + (p[2] as i32 - cb).abs();
                    total += 1;
                    if dist >= 65 {
                        fg += 1;
                        fr += p[0] as u64;
                        fgg += p[1] as u64;
                        fb += p[2] as u64;
                    }
                }
            }
            if total == 0 {
                continue;
            }
            let fg_pct = ((fg as f32 / total as f32) * 100.0).round() as u8;
            if fg_pct >= 4 {
                let col_lbl = if grid.cols <= 26 {
                    ((b'a' + c as u8) as char).to_string()
                } else {
                    format!("c{c}")
                };
                let row_lbl = if grid.rows == 8 && grid.cols == 8 {
                    format!("{}", 8 - r)
                } else {
                    format!("{}", r + 1)
                };
                let ar = (fr / fg.max(1) as u64) as u8;
                let ag = (fgg / fg.max(1) as u64) as u8;
                let ab = (fb / fg.max(1) as u64) as u8;
                let conf = (74 + (fg_pct.min(45) / 2)).min(98);
                occupied.push(GridCellOccupancy {
                    coord: format!("{col_lbl}{row_lbl}"),
                    color_hint: classify_rgb_color(ar, ag, ab),
                    fg_pct,
                    confidence_pct: conf,
                });
            }
        }
    }
    occupied
}

/// Detect regular periodic grid lines (3..=20 cells per axis, e.g. 8x8 boards, tables, plots).
/// Supports BOTH bordered grids (solid outer margins, even when margin width == 1 cell!) and
/// full-bleed edge-to-edge grids (verifying perpendicular edge activity inside candidate edge cells).
fn detect_regular_grid(
    gray: &GrayImage,
    col_energy: &[u64],
    row_energy: &[u64],
    ww: u32,
    wh: u32,
    orig_w: u32,
    orig_h: u32,
) -> Option<GridDetection> {
    let (mut cols, mut x0, mut x1, med_x, tol_x, cx) = find_periodic_lines(col_energy)?;
    let (mut rows, mut y0, mut y1, med_y, tol_y, cy) = find_periodic_lines(row_energy)?;

    // Measure interior perpendicular edge density so we ONLY extend full-bleed outer cells
    // when perpendicular grid lines / alternating squares actually pass through that outer strip!
    let graw = gray.as_raw();
    let w_us = ww as usize;
    let h_us = wh as usize;
    let avg_gy = |xa: usize, xb: usize, ya: usize, yb: usize| -> f32 {
        let xa = xa.min(w_us);
        let xb = xb.min(w_us);
        let ya = ya.max(1).min(h_us.saturating_sub(1));
        let yb = yb.min(h_us.saturating_sub(1));
        if xb <= xa || yb <= ya {
            return 0.0;
        }
        let mut sum = 0u64;
        let mut cnt = 0u64;
        for y in ya..yb {
            for x in xa..xb {
                sum += (graw[(y + 1) * w_us + x] as i32 - graw[(y - 1) * w_us + x] as i32)
                    .unsigned_abs() as u64;
                cnt += 1;
            }
        }
        sum as f32 / cnt.max(1) as f32
    };
    let avg_gx = |xa: usize, xb: usize, ya: usize, yb: usize| -> f32 {
        let xa = xa.max(1).min(w_us.saturating_sub(1));
        let xb = xb.min(w_us.saturating_sub(1));
        let ya = ya.min(h_us);
        let yb = yb.min(h_us);
        if xb <= xa || yb <= ya {
            return 0.0;
        }
        let mut sum = 0u64;
        let mut cnt = 0u64;
        for y in ya..yb {
            let row = y * w_us;
            for x in xa..xb {
                sum += (graw[row + x + 1] as i32 - graw[row + x - 1] as i32).unsigned_abs() as u64;
                cnt += 1;
            }
        }
        sum as f32 / cnt.max(1) as f32
    };

    let inner_gy = avg_gy(x0 + 2, x1.saturating_sub(2), y0 + 2, y1.saturating_sub(2));
    let inner_gx = avg_gx(x0 + 2, x1.saturating_sub(2), y0 + 2, y1.saturating_sub(2));
    let edge_tol_x = tol_x.max(3.5);
    let edge_tol_y = tol_y.max(3.5);

    if inner_gy > 1.5 {
        if ((x0 as f32) - med_x as f32).abs() <= edge_tol_x
            && cols < 20
            && x0 >= 6
            && avg_gy(2, x0 - 2, y0 + 2, y1.saturating_sub(2)) >= inner_gy * 0.35
        {
            x0 = 0;
            cols += 1;
        }
        let rem_r = w_us.saturating_sub(x1);
        if ((rem_r as f32) - med_x as f32).abs() <= edge_tol_x
            && cols < 20
            && rem_r >= 6
            && avg_gy(x1 + 2, w_us - 2, y0 + 2, y1.saturating_sub(2)) >= inner_gy * 0.35
        {
            x1 = w_us;
            cols += 1;
        }
    }
    if inner_gx > 1.5 {
        if ((y0 as f32) - med_y as f32).abs() <= edge_tol_y
            && rows < 20
            && y0 >= 6
            && avg_gx(x0 + 2, x1.saturating_sub(2), 2, y0 - 2) >= inner_gx * 0.35
        {
            y0 = 0;
            rows += 1;
        }
        let rem_b = h_us.saturating_sub(y1);
        if ((rem_b as f32) - med_y as f32).abs() <= edge_tol_y
            && rows < 20
            && rem_b >= 6
            && avg_gx(x0 + 2, x1.saturating_sub(2), y1 + 2, h_us - 2) >= inner_gx * 0.35
        {
            y1 = h_us;
            rows += 1;
        }
    }

    if !(3..=20).contains(&cols) || !(3..=20).contains(&rows) {
        return None;
    }
    let sx = orig_w as f64 / ww.max(1) as f64;
    let sy = orig_h as f64 / wh.max(1) as f64;
    let conf = (((cx + cy) * 0.5).clamp(65.0, 98.0)) as u8;
    if conf < 72 {
        return None;
    }
    Some(GridDetection {
        rows,
        cols,
        bounds: [
            (x0 as f64 * sx).round() as u32,
            (y0 as f64 * sy).round() as u32,
            (x1 as f64 * sx).round().min(orig_w as f64) as u32,
            (y1 as f64 * sy).round().min(orig_h as f64) as u32,
        ],
        confidence_pct: conf,
    })
}

fn find_periodic_lines(profile: &[u64]) -> Option<(u32, usize, usize, usize, f32, f32)> {
    let len = profile.len();
    if len < 32 {
        return None;
    }
    let max_v = *profile.iter().max()?;
    if max_v == 0 {
        return None;
    }
    let avg = profile.iter().sum::<u64>() as f64 / len as f64;
    let thresh = ((max_v as f64 * 0.42).max(avg * 2.2)) as u64;
    if thresh == 0 {
        return None;
    }

    // Collect non-maximum-suppressed peak indices.
    let mut peaks = Vec::new();
    let min_gap = (len / 28).max(4);
    let mut i = 1;
    while i + 1 < len {
        if profile[i] >= thresh && profile[i] >= profile[i - 1] && profile[i] >= profile[i + 1] {
            if let Some(&prev) = peaks.last()
                && i - prev < min_gap
            {
                if profile[i] > profile[prev] {
                    *peaks.last_mut().unwrap() = i;
                }
            } else {
                peaks.push(i);
            }
        }
        i += 1;
    }
    if peaks.len() < 4 || peaks.len() > 25 {
        return None;
    }

    // Compute pairwise consecutive gaps and find the dominant spacing (median gap).
    let mut gaps: Vec<usize> = peaks.windows(2).map(|w| w[1] - w[0]).collect();
    gaps.sort_unstable();
    let med = gaps[gaps.len() / 2];
    if med < 6 {
        return None;
    }
    let tol = (med as f32 * 0.14).max(2.0);

    // Find longest contiguous chain of peaks with spacing ~ med.
    let mut best_start = 0usize;
    let mut best_len = 1usize;
    let mut cur_start = 0usize;
    let mut cur_len = 1usize;
    for k in 1..peaks.len() {
        let g = (peaks[k] - peaks[k - 1]) as f32;
        if (g - med as f32).abs() <= tol {
            cur_len += 1;
            if cur_len > best_len {
                best_len = cur_len;
                best_start = cur_start;
            }
        } else {
            cur_start = k;
            cur_len = 1;
        }
    }
    let cells = best_len.saturating_sub(1);
    if !(2..=20).contains(&cells) {
        return None;
    }
    let slice = &peaks[best_start..best_start + best_len];
    let start_px = *slice.first()?;
    let end_px = *slice.last()?;
    let inner_gaps = slice.len().saturating_sub(1).max(1);
    let mean_err: f32 = slice
        .windows(2)
        .map(|w| ((w[1] - w[0]) as f32 - med as f32).abs() / med as f32)
        .sum::<f32>()
        / inner_gaps as f32;
    let conf = (98.0 - mean_err * 220.0 + (cells.min(10) as f32 * 0.5)).clamp(60.0, 98.0);
    Some((cells as u32, start_px, end_px, med, tol, conf))
}

/// Fast coarse ±3px 2D translation alignment (cancels handheld/camera drift on videos)
/// before subtracting background.
fn best_luma_shift(cur: &[u8], bg: &[u8], w: usize, h: usize, max_shift: i32) -> (i32, i32) {
    if w < 24 || h < 24 || max_shift <= 0 {
        return (0, 0);
    }
    let margin = max_shift as usize + 2;
    let mut best = (0i32, 0i32);
    let mut best_sad = u64::MAX;
    for dy in -max_shift..=max_shift {
        for dx in -max_shift..=max_shift {
            let mut sad = 0u64;
            for y in (margin..(h - margin)).step_by(3) {
                let crow = y * w;
                let brow = ((y as i32 + dy) as usize) * w;
                for x in (margin..(w - margin)).step_by(3) {
                    let bx = (x as i32 + dx) as usize;
                    sad += (cur[crow + x] as i32 - bg[brow + bx] as i32).unsigned_abs() as u64;
                }
            }
            if sad < best_sad {
                best_sad = sad;
                best = (dx, dy);
            }
        }
    }
    best
}

/// Compute camera-drift-compensated, illumination-normalized foreground mask and largest connected
/// component ROI between two equal-sized luma images (`cur` vs `bg`).
#[allow(dead_code)]
pub(crate) fn foreground_motion_roi_luma(
    cur: &[u8],
    bg: &[u8],
    w: u32,
    h: u32,
    orig_w: u32,
    orig_h: u32,
) -> (f32, Option<RoiBox>) {
    let wu = w as usize;
    let hu = h as usize;
    let n = wu * hu;
    if n == 0 || cur.len() < n || bg.len() < n {
        return (0.0, None);
    }
    let (dx, dy) = best_luma_shift(cur, bg, wu, hu, 3);
    // Global illumination compensation (mean gain ratio).
    let cur_mean: f32 = cur[..n].iter().map(|&v| v as f32).sum::<f32>() / n as f32;
    let bg_mean: f32 = bg[..n].iter().map(|&v| v as f32).sum::<f32>() / n as f32;
    let gain = if bg_mean > 8.0 {
        (cur_mean / bg_mean).clamp(0.65, 1.55)
    } else {
        1.0
    };

    let mut diff_sum = 0u64;
    let mut mask = GrayImage::new(w, h);
    let mraw = mask.as_mut();
    let mut active_px = 0usize;
    let margin = 3usize;
    for y in 0..hu {
        let by = (y as i32 + dy).clamp(0, (hu - 1) as i32) as usize;
        let crow = y * wu;
        let brow = by * wu;
        let in_y = y >= margin && y + margin < hu;
        for x in 0..wu {
            let bx = (x as i32 + dx).clamp(0, (wu - 1) as i32) as usize;
            let exp_bg = (bg[brow + bx] as f32 * gain).clamp(0.0, 255.0);
            let d = (cur[crow + x] as f32 - exp_bg).abs();
            diff_sum += d as u64;
            if d >= 24.0 && in_y && x >= margin && x + margin < wu {
                mraw[crow + x] = 255;
                active_px += 1;
            }
        }
    }
    let mad = diff_sum as f32 / n as f32;
    if active_px < 12 {
        return (mad, None);
    }

    // Connected components via `imageproc` to isolate the dominant coherent moving subject.
    let cc = connected_components(&mask, Connectivity::Eight, Luma([0u8]));
    let mut stats: Vec<(u32, u32, u32, u32, u32, u64, u64)> = Vec::new();
    // tuple: (count, min_x, min_y, max_x, max_y, sum_x, sum_y)
    for y in 0..h {
        for x in 0..w {
            let lbl = cc.get_pixel(x, y)[0] as usize;
            if lbl == 0 {
                continue;
            }
            if lbl >= stats.len() {
                stats.resize(lbl + 1, (0, u32::MAX, u32::MAX, 0, 0, 0, 0));
            }
            let s = &mut stats[lbl];
            s.0 += 1;
            s.1 = s.1.min(x);
            s.2 = s.2.min(y);
            s.3 = s.3.max(x);
            s.4 = s.4.max(y);
            s.5 += x as u64;
            s.6 += y as u64;
        }
    }

    let Some(best) = stats.into_iter().filter(|s| s.0 >= 10).max_by_key(|s| s.0) else {
        return (mad, None);
    };
    let (cnt, min_x, min_y, max_x, max_y, sum_x, sum_y) = best;
    let sx = orig_w as f32 / w.max(1) as f32;
    let sy = orig_h as f32 / h.max(1) as f32;
    let x = (min_x as f32 * sx).floor() as u32;
    let y = (min_y as f32 * sy).floor() as u32;
    let x1 = ((max_x + 1) as f32 * sx).ceil().min(orig_w as f32) as u32;
    let y1 = ((max_y + 1) as f32 * sy).ceil().min(orig_h as f32) as u32;
    let rw = x1.saturating_sub(x).max(1);
    let rh = y1.saturating_sub(y).max(1);
    let area_pct = (cnt as f32 / n as f32) * 100.0;
    let cx = ((sum_x as f32 / cnt as f32) * sx).round() as u32;
    let cy = ((sum_y as f32 / cnt as f32) * sy).round() as u32;
    let coherence = cnt as f32 / active_px.max(1) as f32;
    let conf = (68.0 + coherence * 26.0 + (area_pct.min(10.0) * 0.5)).clamp(70.0, 98.0) as u8;
    (
        mad,
        Some(RoiBox {
            x,
            y,
            w: rw,
            h: rh,
            area_pct,
            bottom_y: y1,
            centroid: (cx, cy),
            confidence_pct: conf,
        }),
    )
}

/// Real-world outdoor/natural video foreground tracker (YUV420 + per-pixel temporal noise floor
/// + chroma-aware cast-shadow suppression + 3x3 morphological open + active-motion gating).
///
/// Eliminates the three classic outdoor-video failure modes:
/// 1. Swaying foliage / camera-edge wobble -> suppressed via per-pixel `bg_spread` (p80 - p20).
/// 2. Cast ground shadows fusing with feet -> rejected when luma drops cleanly while `|ΔU|+|ΔV| <= 10`.
/// 3. Tiny stationary background artifacts (`0.1%` area, zero inter-frame change) -> rejected via
///    `area_pct >= 0.30%` + local inter-frame motion weighting (`moving_px * 3 + cnt`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn foreground_motion_roi_yuv(
    cur_y: &[u8],
    cur_u: &[u8],
    cur_v: &[u8],
    prev_y: Option<&[u8]>,
    bg_y: &[u8],
    bg_u: &[u8],
    bg_v: &[u8],
    bg_spread: &[u8],
    w: u32,
    h: u32,
    orig_w: u32,
    orig_h: u32,
) -> (f32, Option<RoiBox>) {
    let wu = w as usize;
    let hu = h as usize;
    let n = wu * hu;
    if n == 0
        || cur_y.len() < n
        || cur_u.len() < n
        || cur_v.len() < n
        || bg_y.len() < n
        || bg_u.len() < n
        || bg_v.len() < n
        || bg_spread.len() < n
    {
        return (0.0, None);
    }
    let (dx, dy) = best_luma_shift(cur_y, bg_y, wu, hu, 3);
    let cur_mean: f32 = cur_y[..n].iter().map(|&v| v as f32).sum::<f32>() / n as f32;
    let bg_mean: f32 = bg_y[..n].iter().map(|&v| v as f32).sum::<f32>() / n as f32;
    let gain = if bg_mean > 8.0 {
        (cur_mean / bg_mean).clamp(0.65, 1.55)
    } else {
        1.0
    };

    let mut diff_sum = 0u64;
    let mut raw_mask = vec![0u8; n];
    let margin = 3usize;
    for y in 0..hu {
        let by = (y as i32 + dy).clamp(0, (hu - 1) as i32) as usize;
        let crow = y * wu;
        let brow = by * wu;
        let in_y = y >= margin && y + margin < hu;
        for x in 0..wu {
            let bx = (x as i32 + dx).clamp(0, (wu - 1) as i32) as usize;
            let ci = crow + x;
            let bi = brow + bx;
            let cy = cur_y[ci] as f32;
            let exp_bg = (bg_y[bi] as f32 * gain).clamp(0.0, 255.0);
            let dluma = (cy - exp_bg).abs();
            diff_sum += dluma as u64;
            if !in_y || x < margin || x + margin >= wu {
                continue;
            }
            let dchroma = (cur_u[ci] as i32 - bg_u[bi] as i32).abs()
                + (cur_v[ci] as i32 - bg_v[bi] as i32).abs();
            let adapt_thresh = (22.0 + bg_spread[bi] as f32 * 1.6).clamp(22.0, 72.0);
            // Cast shadow check: darker than background with steady chromaticity and moderate drop.
            let ratio = if exp_bg > 12.0 { cy / exp_bg } else { 1.0 };
            let is_cast_shadow =
                cy < exp_bg && (0.45..=0.93).contains(&ratio) && dchroma <= 10 && dluma < 52.0;
            if (dluma >= adapt_thresh && !is_cast_shadow) || dchroma >= 24 {
                raw_mask[ci] = 1;
            }
        }
    }
    let mad = diff_sum as f32 / n as f32;

    // Fast 3x3 morphological filter: kills 1px codec/foliage speckles (requires nbrs >= 4 for
    // stationary pixels) while preserving thin 1-2px articulated moving limbs/edges (nbrs >= 3
    // when inter-frame motion confirms active foreground!).
    let mut mask = GrayImage::new(w, h);
    let mraw = mask.as_mut();
    let mut active_px = 0usize;
    if wu >= 3 && hu >= 3 {
        for y in 1..(hu - 1) {
            let r0 = (y - 1) * wu;
            let r1 = y * wu;
            let r2 = (y + 1) * wu;
            for x in 1..(wu - 1) {
                let idx = r1 + x;
                if raw_mask[idx] == 0 {
                    continue;
                }
                let nbrs = raw_mask[r0 + x - 1]
                    + raw_mask[r0 + x]
                    + raw_mask[r0 + x + 1]
                    + raw_mask[r1 + x - 1]
                    + raw_mask[r1 + x]
                    + raw_mask[r1 + x + 1]
                    + raw_mask[r2 + x - 1]
                    + raw_mask[r2 + x]
                    + raw_mask[r2 + x + 1];
                let is_moving = prev_y.is_some_and(|py| {
                    idx < py.len() && (cur_y[idx] as i32 - py[idx] as i32).abs() >= 14
                });
                let min_nbrs = if is_moving { 3 } else { 4 };
                if nbrs >= min_nbrs {
                    mraw[idx] = 255;
                    active_px += 1;
                }
            }
        }
    }
    let min_px = ((n as f32 * 0.0028).round() as u32).max(16);
    if active_px < min_px as usize {
        return (mad, None);
    }

    let cc = connected_components(&mask, Connectivity::Eight, Luma([0u8]));
    // tuple: (count, moving_px, min_x, min_y, max_x, max_y, sum_x, sum_y)
    let mut stats: Vec<(u32, u32, u32, u32, u32, u32, u64, u64)> = Vec::new();
    for y in 0..h {
        let row = y as usize * wu;
        for x in 0..w {
            let lbl = cc.get_pixel(x, y)[0] as usize;
            if lbl == 0 {
                continue;
            }
            if lbl >= stats.len() {
                stats.resize(lbl + 1, (0, 0, u32::MAX, u32::MAX, 0, 0, 0, 0));
            }
            let s = &mut stats[lbl];
            s.0 += 1;
            if let Some(py) = prev_y {
                let idx = row + x as usize;
                if idx < py.len() && (cur_y[idx] as i32 - py[idx] as i32).abs() >= 14 {
                    s.1 += 1;
                }
            }
            s.2 = s.2.min(x);
            s.3 = s.3.min(y);
            s.4 = s.4.max(x);
            s.5 = s.5.max(y);
            s.6 += x as u64;
            s.7 += y as u64;
        }
    }

    // Filter out tiny static background artifacts and pick the primary moving subject seed!
    let best_idx = stats
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            if s.0 < min_px {
                return false;
            }
            let area_pct = (s.0 as f32 / n as f32) * 100.0;
            if prev_y.is_some() {
                let motion_ratio = s.1 as f32 / s.0.max(1) as f32;
                // Tiny static edge/cloud drift blobs (<0.8% area AND <6% moving pixels) are noise!
                if area_pct < 0.85 && motion_ratio < 0.06 {
                    return false;
                }
            }
            true
        })
        .max_by_key(|(_, s)| {
            if prev_y.is_some() {
                (s.1 as u64) * 3 + (s.0 as u64)
            } else {
                s.0 as u64
            }
        })
        .map(|(i, _)| i);

    let Some(seed_i) = best_idx else {
        return (mad, None);
    };
    let (mut cnt, mut moving_px, mut min_x, mut min_y, mut max_x, mut max_y, mut sum_x, mut sum_y) =
        stats[seed_i];

    // Multi-part articulated subject merge: re-attach nearby actively-moving limbs/shoes/wheels/
    // attachments that split from the torso across narrow joints or low-contrast clothing!
    // Strictly requires active motion (`s.1 >= 2`) + tight horizontal/vertical proximity so
    // unrelated background noise or distant actors are NEVER merged.
    let pad_x = (max_x.saturating_sub(min_x) + 1).max(w / 10).min(w / 4);
    let pad_y = (max_y.saturating_sub(min_y) * 2 + 1)
        .max(h / 4)
        .min((h * 2) / 5);
    let gx0 = min_x.saturating_sub(pad_x);
    let gx1 = (max_x + pad_x).min(w.saturating_sub(1));
    let gy0 = min_y.saturating_sub(pad_y / 2);
    let gy1 = (max_y + pad_y).min(h.saturating_sub(1));
    for (j, s) in stats.iter().enumerate() {
        if j == seed_i || s.0 < 3 {
            continue;
        }
        let actively_moving = prev_y.is_none() || (s.1 >= 2 && (s.1 as f32 / s.0 as f32) >= 0.25);
        if !actively_moving {
            continue;
        }
        let overlaps_gate = s.4 >= gx0 && s.2 <= gx1 && s.5 >= gy0 && s.3 <= gy1;
        if overlaps_gate {
            cnt += s.0;
            moving_px += s.1;
            min_x = min_x.min(s.2);
            min_y = min_y.min(s.3);
            max_x = max_x.max(s.4);
            max_y = max_y.max(s.5);
            sum_x += s.6;
            sum_y += s.7;
        }
    }
    let sx = orig_w as f32 / w.max(1) as f32;
    let sy = orig_h as f32 / h.max(1) as f32;
    let x = (min_x as f32 * sx).floor() as u32;
    let y = (min_y as f32 * sy).floor() as u32;
    let x1 = ((max_x + 1) as f32 * sx).ceil().min(orig_w as f32) as u32;
    let y1 = ((max_y + 1) as f32 * sy).ceil().min(orig_h as f32) as u32;
    let rw = x1.saturating_sub(x).max(1);
    let rh = y1.saturating_sub(y).max(1);
    let area_pct = (cnt as f32 / n as f32) * 100.0;
    let cx = ((sum_x as f32 / cnt as f32) * sx).round() as u32;
    let cy = ((sum_y as f32 / cnt as f32) * sy).round() as u32;
    let coherence = cnt as f32 / active_px.max(1) as f32;
    let motion_boost = if prev_y.is_some() {
        ((moving_px as f32 / cnt.max(1) as f32) * 10.0).min(8.0)
    } else {
        0.0
    };
    let conf = (68.0 + coherence * 22.0 + motion_boost + (area_pct.min(10.0) * 0.4))
        .clamp(70.0, 98.0) as u8;
    (
        mad,
        Some(RoiBox {
            x,
            y,
            w: rw,
            h: rh,
            area_pct,
            bottom_y: y1,
            centroid: (cx, cy),
            confidence_pct: conf,
        }),
    )
}

/// Compute perceptual + full-color RGB pixel difference between two images (`prev` -> `cur`).
/// Detects isoluminant hue flips (e.g. blue <-> red or green <-> orange) AND refines the
/// changed bounding box to exact 1-pixel precision when `prev` and `cur` share dimensions!
#[derive(Clone, Debug)]
pub(crate) struct PairDiff {
    pub l1_mad: f32,
    pub ssim2: Option<f64>,
    pub roi: Option<RoiBox>,
    pub change_pct: f32,
}

pub(crate) fn diff_rgb_pair(prev: &RgbImage, cur: &RgbImage) -> PairDiff {
    let p_small = fit_rgb(prev, 256);
    let c_small = if prev.width() == cur.width() && prev.height() == cur.height() {
        fit_rgb(cur, 256)
    } else {
        super::codec::resize_rgb(cur, p_small.width(), p_small.height())
    };
    let (sw, sh) = (c_small.width(), c_small.height());
    let n = (sw as usize) * (sh as usize);
    let pr = p_small.as_raw();
    let cr = c_small.as_raw();

    let mut diff_sum = 0u64;
    let mut mask = GrayImage::new(sw, sh);
    let mraw = mask.as_mut();
    let mut active_px = 0usize;
    for i in 0..n {
        let o = i * 3;
        let dr = (cr[o] as i32 - pr[o] as i32).abs();
        let dg = (cr[o + 1] as i32 - pr[o + 1] as i32).abs();
        let db = (cr[o + 2] as i32 - pr[o + 2] as i32).abs();
        let avg_d = (dr + dg + db) / 3;
        let max_d = dr.max(dg).max(db);
        diff_sum += avg_d as u64;
        if max_d >= 26 || avg_d >= 20 {
            mraw[i] = 255;
            active_px += 1;
        }
    }
    let mad = diff_sum as f32 / n.max(1) as f32;

    let mut roi = if active_px >= 4 {
        let cc = connected_components(&mask, Connectivity::Eight, Luma([0u8]));
        let mut stats: Vec<(u32, u32, u32, u32, u32, u64, u64)> = Vec::new();
        for y in 0..sh {
            for x in 0..sw {
                let lbl = cc.get_pixel(x, y)[0] as usize;
                if lbl == 0 {
                    continue;
                }
                if lbl >= stats.len() {
                    stats.resize(lbl + 1, (0, u32::MAX, u32::MAX, 0, 0, 0, 0));
                }
                let s = &mut stats[lbl];
                s.0 += 1;
                s.1 = s.1.min(x);
                s.2 = s.2.min(y);
                s.3 = s.3.max(x);
                s.4 = s.4.max(y);
                s.5 += x as u64;
                s.6 += y as u64;
            }
        }
        stats
            .into_iter()
            .filter(|s| s.0 >= 4)
            .max_by_key(|s| s.0)
            .map(|(cnt, min_x, min_y, max_x, max_y, sum_x, sum_y)| {
                let sx = cur.width() as f32 / sw.max(1) as f32;
                let sy = cur.height() as f32 / sh.max(1) as f32;
                let x = (min_x as f32 * sx).floor() as u32;
                let y = (min_y as f32 * sy).floor() as u32;
                let x1 = ((max_x + 1) as f32 * sx).ceil().min(cur.width() as f32) as u32;
                let y1 = ((max_y + 1) as f32 * sy).ceil().min(cur.height() as f32) as u32;
                let area_pct = (cnt as f32 / n.max(1) as f32) * 100.0;
                let coherence = cnt as f32 / active_px.max(1) as f32;
                let conf = (72.0 + coherence * 24.0).clamp(72.0, 99.0) as u8;
                RoiBox {
                    x,
                    y,
                    w: x1.saturating_sub(x).max(1),
                    h: y1.saturating_sub(y).max(1),
                    area_pct,
                    bottom_y: y1,
                    centroid: (
                        ((sum_x as f32 / cnt as f32) * sx).round() as u32,
                        ((sum_y as f32 / cnt as f32) * sy).round() as u32,
                    ),
                    confidence_pct: conf,
                }
            })
    } else {
        None
    };

    // Exact 1-pixel full-resolution bounding-box refinement when dimensions match!
    if prev.width() == cur.width()
        && prev.height() == cur.height()
        && let Some(ref mut r) = roi
        && r.area_pct <= 45.0
    {
        let pad = 16u32;
        let sx0 = r.x.saturating_sub(pad);
        let sy0 = r.y.saturating_sub(pad);
        let sx1 = (r.x + r.w + pad).min(cur.width());
        let sy1 = (r.y + r.h + pad).min(cur.height());
        let (mut fx0, mut fy0, mut fx1, mut fy1) = (u32::MAX, u32::MAX, 0u32, 0u32);
        let mut fcnt = 0u64;
        for y in sy0..sy1 {
            for x in sx0..sx1 {
                let pa = prev.get_pixel(x, y);
                let pb = cur.get_pixel(x, y);
                let max_d = (pa[0] as i32 - pb[0] as i32)
                    .abs()
                    .max((pa[1] as i32 - pb[1] as i32).abs())
                    .max((pa[2] as i32 - pb[2] as i32).abs());
                if max_d >= 24 {
                    fx0 = fx0.min(x);
                    fy0 = fy0.min(y);
                    fx1 = fx1.max(x);
                    fy1 = fy1.max(y);
                    fcnt += 1;
                }
            }
        }
        if fcnt >= 4 && fx1 >= fx0 && fy1 >= fy0 {
            r.x = fx0;
            r.y = fy0;
            r.w = fx1 - fx0 + 1;
            r.h = fy1 - fy0 + 1;
            r.bottom_y = fy1 + 1;
            r.centroid = (r.x + r.w / 2, r.y + r.h / 2);
            r.area_pct =
                (fcnt as f32 / ((cur.width() as f32 * cur.height() as f32).max(1.0))) * 100.0;
        }
    }

    let ssim2 = ssim2_score(&p_small, &c_small, 256);
    let change_pct = roi.map_or(0.0, |r| r.area_pct);
    PairDiff {
        l1_mad: mad,
        ssim2,
        roi,
        change_pct,
    }
}

/// Fast full-color content fingerprint for linked-cell deduplication (FNV-1a 64-bit over
/// 64x64 quantized RGB + original dimensions — catches isoluminant hue flips & small badges!).
pub(crate) fn content_fingerprint(img: &RgbImage) -> u64 {
    let thumb = super::codec::resize_rgb(img, 64, 64);
    let mut h: u64 = 0xcbf29ce484222325;
    for byte in img
        .width()
        .to_le_bytes()
        .into_iter()
        .chain(img.height().to_le_bytes())
    {
        h ^= byte as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    for &b in thumb.as_raw() {
        // Quantize to top 5 bits so insignificant 1-LSB re-encode noise hashes identically.
        h ^= (b >> 3) as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn analyze_detects_8x8_regular_grid_with_high_confidence() {
        let mut img = RgbImage::from_pixel(320, 320, Rgb([220, 220, 220]));
        let off = 32u32;
        let sq = 32u32;
        for r in 0..8u32 {
            for c in 0..8u32 {
                let col = if (r + c) % 2 == 0 {
                    Rgb([240, 217, 181])
                } else {
                    Rgb([181, 136, 99])
                };
                for y in (off + r * sq)..(off + (r + 1) * sq) {
                    for x in (off + c * sq)..(off + (c + 1) * sq) {
                        img.put_pixel(x, y, col);
                    }
                }
            }
        }
        let info = analyze_image(&img);
        assert!(info.is_synthetic);
        let g = info.grid.expect("must detect 8x8 board grid");
        assert_eq!((g.cols, g.rows), (8, 8));
        assert!(g.confidence_pct >= 85, "got conf={}", g.confidence_pct);
    }

    #[test]
    fn analyze_tracks_moving_foreground_roi_and_ignores_gain_drift() {
        let bg = vec![100u8; 160 * 120];
        let mut cur = vec![115u8; 160 * 120]; // +15% brightness drift across whole frame
        // Place a bright 20x30 moving subject at (60..80, 40..70)
        for y in 40..70 {
            for x in 60..80 {
                cur[y * 160 + x] = 240;
            }
        }
        let (_mad, roi) = foreground_motion_roi_luma(&cur, &bg, 160, 120, 320, 240);
        let r = roi.expect("must detect moving subject despite brightness drift");
        assert!((r.x as i32 - 120).abs() <= 4);
        assert!((r.bottom_y as i32 - 140).abs() <= 4);
        assert!(r.confidence_pct >= 80);
    }

    #[test]
    fn analyze_detects_full_bleed_8x8_grid_without_margin() {
        let mut img = RgbImage::new(640, 640);
        for r in 0..8u32 {
            for c in 0..8u32 {
                let col = if (r + c) % 2 == 0 {
                    Rgb([240, 217, 181])
                } else {
                    Rgb([181, 136, 99])
                };
                for y in (r * 80)..((r + 1) * 80) {
                    for x in (c * 80)..((c + 1) * 80) {
                        img.put_pixel(x, y, col);
                    }
                }
            }
        }
        let info = analyze_image(&img);
        let g = info.grid.expect("must detect full-bleed 8x8 board");
        assert_eq!((g.cols, g.rows), (8, 8));
        assert_eq!(g.bounds, [0, 0, 640, 640]);
    }

    #[test]
    fn analyze_diff_rgb_detects_isoluminant_flip_with_1px_bbox() {
        let a = RgbImage::from_pixel(640, 360, Rgb([40, 40, 40]));
        let mut b = a.clone();
        // Isoluminant blue -> red pill at exact [420, 210, 64, 24]
        let mut a2 = a.clone();
        for y in 210..234 {
            for x in 420..484 {
                a2.put_pixel(x, y, Rgb([40, 100, 230]));
                b.put_pixel(x, y, Rgb([210, 65, 50]));
            }
        }
        let d = diff_rgb_pair(&a2, &b);
        let r = d.roi.expect("must detect isoluminant blue->red flip");
        assert_eq!((r.x, r.y, r.w, r.h), (420, 210, 64, 24));
    }
}
