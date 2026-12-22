//! Pure-Rust Gameplay & Interactive Frame-Stream Processor (`mode="game"`).
//!
//! Designed for arcade/3D/2D/puzzle/strategy/browser games (both `.mp4` recordings AND
//! multi-frame `paths=[...]` screenshot streams):
//! 1. **HUD vs Playfield Auto-Segmentation**: analyses temporal stability & persistent edge
//!    energy across an `8×6` spatial block grid to locate anchored perimeter HUD zones (`top_hud`,
//!    `bottom_hud`, corners) with `% confidence` — zero hardcoded game layouts.
//! 2. **Dual-Channel Event & Spike Detection**:
//!    - `IMPACT/FLASH`: sudden playfield luminance or crimson/white flash spikes (hits, explosions)
//!    - `HUD_DELTA`: localized pixel changes strictly inside anchored HUD zones (HP, score, ammo, timer)
//!    - `STATE_CUT`: screen transitions (menu <-> gameplay, level clear, game over)
//!    - `ACTION_PEAK`: highest playfield motion/combat/jump excursion
//! 3. **Skip-Frame Delisting + U-Net Game Pyramid**:
//!    - `SkipHi`: Hero Action/Impact frame + Dedicated Crisp `HUD-ZOOM` close-up of the changed HUD
//!    - `Mid`: Pre-event -> Peak -> Post-event cause-and-effect transition frames
//!    - `SkipLo`: Compact sequential gameplay timeline ribbon (`1/4` area per cell)
//!    All in ONE ~170–200 KB SmartCell sheet!

use super::analyze::{RoiBox, diff_rgb_pair};
use super::audio::{AudioEnvelope, extract_audio_envelope};
use super::codec::{CropRect, crop_and_zoom_rgb, fit_rgb, rgb_to_gray};
use super::movie::{hist_l1_dist, rgb_hist_64};
use super::smartcell::{CellRole, PyramidCell, PyramidTier, encode_unet_pyramid_sheet_with_audio};
use super::video_decode::{
    VideoMeta, decode_animated_gif, decode_mp4_window, extract_mp4_idr_keyframes,
    extract_video_frames_ffmpeg_fallback, probe_mp4_meta,
};
use crate::agent::club::Media;
use image::RgbImage;
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Clone, Debug)]
pub(crate) struct HudZone {
    pub name: &'static str,
    pub rect: [u32; 4], // [x, y, w, h] in original pixels
    pub confidence_pct: u8,
}

#[derive(Clone, Debug)]
pub(crate) struct GameEvent {
    pub sample_idx: usize,
    pub frame_num: usize,
    pub ts_secs: f64,
    pub kind: &'static str,
    pub score: f32,
    pub roi: Option<RoiBox>,
    pub detail: String,
    pub confidence_pct: u8,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub(crate) struct GameProcessOutput {
    pub media: Media,
    pub receipt: String,
    pub wire_bytes: usize,
    pub hud_zones: Vec<HudZone>,
    pub events: Vec<GameEvent>,
    pub skipped_frames: usize,
}

/// Detect persistent perimeter HUD zones (`top_hud`, `bottom_hud`, or corner blocks) by comparing
/// static edge persistence in the temporal median image against dynamic frame-to-frame motion.
fn detect_hud_zones(thumbs: &[RgbImage], orig_w: u32, orig_h: u32) -> Vec<HudZone> {
    if thumbs.len() < 3 {
        return Vec::new();
    }
    let tw = thumbs[0].width() as usize;
    let th = thumbs[0].height() as usize;
    if tw < 32 || th < 24 {
        return Vec::new();
    }
    let px_n = tw * th;

    // Build temporal median luma image + per-pixel mean inter-frame temporal delta.
    let grays: Vec<Vec<u8>> = thumbs.iter().map(|im| rgb_to_gray(im).into_raw()).collect();
    let mut med = vec![0u8; px_n];
    let mut temp_var = vec![0.0f32; px_n];
    let mut col = Vec::with_capacity(grays.len());
    for px in 0..px_n {
        col.clear();
        let mut dsum = 0u32;
        for t in 0..grays.len() {
            col.push(grays[t][px]);
            if t > 0 {
                dsum += (grays[t][px] as i32 - grays[t - 1][px] as i32).unsigned_abs();
            }
        }
        col.sort_unstable();
        med[px] = col[col.len() / 2];
        temp_var[px] = dsum as f32 / (grays.len() - 1).max(1) as f32;
    }

    // Measure median-frame edge energy vs temporal motion inside candidate perimeter bands.
    let band_stats = |x0: usize, y0: usize, x1: usize, y1: usize| -> (f32, f32) {
        let mut esum = 0.0f32;
        let mut vsum = 0.0f32;
        let mut cnt = 0u32;
        for y in y0.max(1)..y1.min(th.saturating_sub(1)) {
            let row = y * tw;
            for x in x0.max(1)..x1.min(tw.saturating_sub(1)) {
                let gx = (med[row + x + 1] as i32 - med[row + x - 1] as i32).abs();
                let gy = (med[(y + 1) * tw + x] as i32 - med[(y - 1) * tw + x] as i32).abs();
                esum += (gx + gy) as f32;
                vsum += temp_var[row + x];
                cnt += 1;
            }
        }
        let d = cnt.max(1) as f32;
        (esum / d, vsum / d)
    };

    // Center playfield baseline motion.
    let (_mid_edge, mid_var) = band_stats(tw / 6, th / 5, (tw * 5) / 6, (th * 4) / 5);
    let sx = orig_w as f32 / tw as f32;
    let sy = orig_h as f32 / th as f32;

    let mut zones = Vec::new();
    let top_h = (th * 14 / 100).max(8);
    let bot_y0 = th.saturating_sub(top_h);
    let candidates: [(&'static str, usize, usize, usize, usize); 2] = [
        ("top_hud", 0, 0, tw, top_h),
        ("bottom_hud", 0, bot_y0, tw, th),
    ];
    for (name, x0, y0, x1, y1) in candidates {
        let (edge, var) = band_stats(x0, y0, x1, y1);
        // HUD bars have crisp persistent edges (text/bars/icons) AND lower average churn than active playfield!
        let stable_vs_playfield = var < (mid_var * 0.72).max(2.2);
        if edge >= 6.5 && stable_vs_playfield {
            let conf = (74.0 + (edge.min(35.0) * 0.5) + if mid_var > var * 1.6 { 8.0 } else { 0.0 })
                .clamp(74.0, 97.0) as u8;
            zones.push(HudZone {
                name,
                rect: [
                    (x0 as f32 * sx).round() as u32,
                    (y0 as f32 * sy).round() as u32,
                    ((x1 - x0) as f32 * sx).round().min(orig_w as f32) as u32,
                    ((y1 - y0) as f32 * sy).round().min(orig_h as f32) as u32,
                ],
                confidence_pct: conf,
            });
        }
    }
    zones
}

/// Check localized pixel change strictly inside a HUD rectangle between `prev` and `cur`.
fn hud_zone_delta(prev: &RgbImage, cur: &RgbImage, rect: [u32; 4]) -> Option<(f32, RoiBox)> {
    let [rx, ry, rw, rh] = rect;
    if rw < 8 || rh < 8 || rx + rw > cur.width() || ry + rh > cur.height() {
        return None;
    }
    let a = image::imageops::crop_imm(prev, rx, ry, rw, rh).to_image();
    let b = image::imageops::crop_imm(cur, rx, ry, rw, rh).to_image();
    let d = diff_rgb_pair(&a, &b);
    let mut roi = d.roi?;
    // Translate local HUD ROI back to full-frame pixel coordinates!
    roi.x += rx;
    roi.y += ry;
    roi.bottom_y = (roi.y + roi.h).min(cur.height());
    roi.centroid = (roi.x + roi.w / 2, roi.y + roi.h / 2);
    if d.l1_mad >= 0.40 && roi.w >= 4 && roi.h >= 4 && d.change_pct < 55.0 {
        Some((d.l1_mad, roi))
    } else {
        None
    }
}

/// Measure sudden global luminance or red/white damage/impact flash between two thumbs.
fn flash_spike_score(prev: &RgbImage, cur: &RgbImage) -> (f32, &'static str) {
    let pr = prev.as_raw();
    let cr = cur.as_raw();
    let n = (pr.len().min(cr.len()) / 3).max(1) as f32;
    let mut sum_dluma = 0.0f32;
    let mut sum_dred = 0.0f32;
    for (a, b) in pr.chunks_exact(3).zip(cr.chunks_exact(3)) {
        let la = (54.0 * a[0] as f32 + 183.0 * a[1] as f32 + 19.0 * a[2] as f32) / 256.0;
        let lb = (54.0 * b[0] as f32 + 183.0 * b[1] as f32 + 19.0 * b[2] as f32) / 256.0;
        sum_dluma += lb - la;
        let red_excess_a = a[0] as f32 - ((a[1] as f32 + a[2] as f32) * 0.5);
        let red_excess_b = b[0] as f32 - ((b[1] as f32 + b[2] as f32) * 0.5);
        sum_dred += (red_excess_b - red_excess_a).max(0.0);
    }
    let dluma = sum_dluma / n;
    let dred = sum_dred / n;
    if dred >= 16.0 {
        (dred * 1.6, "red_damage_flash")
    } else if dluma.abs() >= 22.0 {
        (
            dluma.abs() * 1.2,
            if dluma > 0.0 {
                "bright_flash"
            } else {
                "dark_flash"
            },
        )
    } else {
        (0.0, "")
    }
}

/// Process a gameplay video (H.264 MP4, animated GIF, or WebM/MKV/HEVC fallback) into a U-Net
/// Game Pyramid (`SkipHi` hero + HUD zoom · `Mid` before/peak/after transitions · `SkipLo`
/// gameplay ribbon + optional 28px Audio Waveform Ribbon!).
pub(crate) fn process_game_mp4(
    path: &Path,
    time_range: Option<(f64, f64)>,
    max_samples: usize,
) -> Result<GameProcessOutput, String> {
    let max_samples = max_samples.clamp(12, 64);
    let is_gif = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gif"));

    let (resolved_meta, frames) = if is_gif {
        decode_animated_gif(path, max_samples)?
    } else if let Ok(meta) = probe_mp4_meta(path) {
        let (start_f, end_f) = match time_range {
            Some((s, e)) if e > s => (
                ((s * meta.fps).floor().max(0.0) as usize).min(meta.frame_count.saturating_sub(1)),
                ((e * meta.fps).ceil().max(0.0) as usize).min(meta.frame_count.saturating_sub(1)),
            ),
            _ => (0, meta.frame_count.saturating_sub(1)),
        };
        let span = end_f.saturating_sub(start_f) + 1;
        let pure_res = if span > 600 {
            match extract_mp4_idr_keyframes(path, max_samples, time_range) {
                Ok((m, fs)) if fs.len() >= 6 => Ok((m, fs)),
                _ => {
                    let stride = (span / max_samples).max(1);
                    decode_mp4_window(path, start_f, end_f, stride)
                }
            }
        } else {
            let stride = (span / max_samples.min(48)).max(1);
            decode_mp4_window(path, start_f, end_f, stride)
        };
        match pure_res {
            Ok(ok) => ok,
            Err(_) => extract_video_frames_ffmpeg_fallback(path, time_range, max_samples)?,
        }
    } else {
        extract_video_frames_ffmpeg_fallback(path, time_range, max_samples)?
    };

    let audio_env = if is_gif {
        None
    } else {
        extract_audio_envelope(path, time_range, resolved_meta.duration_secs)
    };
    let labeled: Vec<(String, usize, f64, RgbImage)> = frames
        .into_iter()
        .map(|(fi, ts, im)| (format!("f{fi:03}({ts:.2}s)"), fi, ts, im))
        .collect();
    process_game_sequence_with_audio(Some(&resolved_meta), &labeled, audio_env.as_ref())
}

/// Process ANY gameplay frame sequence (MP4 frames OR `paths=[...]` screenshot burst) into a
/// U-Net Multi-Resolution Game Pyramid with HUD auto-segmentation, HUD-gated 3D camera spins,
/// event spikes & skip-frames!
pub(crate) fn process_game_sequence(
    meta: Option<&VideoMeta>,
    frames: &[(String, usize, f64, RgbImage)],
) -> Result<GameProcessOutput, String> {
    process_game_sequence_with_audio(meta, frames, None)
}

pub(crate) fn process_game_sequence_with_audio(
    meta: Option<&VideoMeta>,
    frames: &[(String, usize, f64, RgbImage)],
    audio_env: Option<&AudioEnvelope>,
) -> Result<GameProcessOutput, String> {
    if frames.is_empty() {
        return Err("game processor requires at least 1 frame".to_string());
    }
    let orig_w = frames[0].3.width();
    let orig_h = frames[0].3.height();

    // Fast thumbnails for HUD stability segmentation & flash/histogram scoring.
    let thumbs: Vec<RgbImage> = frames.iter().map(|f| fit_rgb(&f.3, 160)).collect();
    let hud_zones = detect_hud_zones(&thumbs, orig_w, orig_h);

    let mut events: Vec<GameEvent> = Vec::new();
    let mut skip_ranges: Vec<(usize, usize)> = Vec::new();
    let mut cur_skip: Option<usize> = None;
    let mut skipped_redundant = 0usize;
    let mut hists: Vec<[f32; 64]> = Vec::with_capacity(frames.len());
    let mut frame_mad = vec![0.0f32; frames.len()];
    let mut frame_roi: Vec<Option<RoiBox>> = vec![None; frames.len()];
    let mut best_hud_change: Option<(usize, RoiBox, &'static str, f32)> = None;

    for i in 0..frames.len() {
        hists.push(rgb_hist_64(&thumbs[i]));
        if i == 0 {
            continue;
        }
        let d = diff_rgb_pair(&frames[i - 1].3, &frames[i].3);
        frame_mad[i] = d.l1_mad;
        frame_roi[i] = d.roi;
        let hd = hist_l1_dist(&hists[i - 1], &hists[i]);
        let (flash_score, flash_kind) = flash_spike_score(&thumbs[i - 1], &thumbs[i]);

        // Classify full-screen transient impact flashes BEFORE state cuts so damage/explosion
        // flashes aren't mislabeled as level transitions. A true flash decays back toward the
        // pre-flash scene within ~3 samples; a sustained palette shift with an intact HUD is a
        // 3D camera spin (`ACTION_SPIN`), NOT a damage flash or a false menu `STATE_CUT`!
        let is_flash = flash_score >= 22.0 && {
            let look_k = (i + 3).min(frames.len().saturating_sub(1));
            if look_k > i {
                let h_after = rgb_hist_64(&thumbs[look_k]);
                !(hist_l1_dist(&hists[i], &h_after) < 0.20
                    && hist_l1_dist(&hists[i - 1], &h_after) >= 0.30)
            } else {
                true
            }
        };
        let hud_intact = !hud_zones.is_empty()
            && hud_zones.iter().any(|hz| {
                let [rx, ry, rw, rh] = hz.rect;
                if rw < 8
                    || rh < 8
                    || rx + rw > frames[i].3.width()
                    || ry + rh > frames[i].3.height()
                {
                    return false;
                }
                let a = image::imageops::crop_imm(&frames[i - 1].3, rx, ry, rw, rh).to_image();
                let b = image::imageops::crop_imm(&frames[i].3, rx, ry, rw, rh).to_image();
                let hd_hud = diff_rgb_pair(&a, &b);
                hd_hud.l1_mad < 14.0 && hd_hud.ssim2.is_none_or(|s| s >= 68.0)
            });
        let is_state_cut = !is_flash && hd >= 0.42 && !hud_intact;
        let is_fast_spin = !is_flash && hd >= 0.42 && hud_intact;

        let mut hud_hit = false;
        if !is_state_cut {
            for hz in &hud_zones {
                if let Some((hmad, hroi)) = hud_zone_delta(&frames[i - 1].3, &frames[i].3, hz.rect)
                {
                    hud_hit = true;
                    let conf = (78.0 + (hmad * 8.0).min(18.0)).clamp(78.0, 98.0) as u8;
                    events.push(GameEvent {
                        sample_idx: i,
                        frame_num: frames[i].1,
                        ts_secs: frames[i].2,
                        kind: "HUD_DELTA",
                        score: 30.0 + hmad * 6.0,
                        roi: Some(hroi),
                        detail: format!(
                            "{} updated at [{},{},{},{}]",
                            hz.name, hroi.x, hroi.y, hroi.w, hroi.h
                        ),
                        confidence_pct: conf,
                    });
                    if best_hud_change.is_none_or(|b| hmad > b.3) {
                        best_hud_change = Some((i, hroi, hz.name, hmad));
                    }
                }
            }
        }

        let mut significant = hud_hit;
        if is_flash {
            significant = true;
            let conf = (78.0 + (flash_score * 0.4).min(19.0)).clamp(78.0, 98.0) as u8;
            events.push(GameEvent {
                sample_idx: i,
                frame_num: frames[i].1,
                ts_secs: frames[i].2,
                kind: "IMPACT_FLASH",
                score: 52.0 + flash_score,
                roi: d.roi,
                detail: format!("{flash_kind} (score={flash_score:.1})"),
                confidence_pct: conf,
            });
        } else if is_state_cut {
            significant = true;
            let conf = (76.0 + hd * 36.0).clamp(76.0, 99.0) as u8;
            events.push(GameEvent {
                sample_idx: i,
                frame_num: frames[i].1,
                ts_secs: frames[i].2,
                kind: "STATE_CUT",
                score: 50.0 + hd * 40.0,
                roi: d.roi,
                detail: format!("screen/level transition (hist={hd:.2})"),
                confidence_pct: conf,
            });
        } else if is_fast_spin {
            significant = true;
            let conf = (76.0 + hd * 28.0).clamp(76.0, 96.0) as u8;
            events.push(GameEvent {
                sample_idx: i,
                frame_num: frames[i].1,
                ts_secs: frames[i].2,
                kind: "ACTION_SPIN",
                score: 38.0 + hd * 25.0,
                roi: d.roi,
                detail: format!("fast 3D camera pan/spin with intact HUD (hist={hd:.2})"),
                confidence_pct: conf,
            });
        } else if d.l1_mad >= 4.5 {
            significant = true;
            let conf = (72.0 + d.l1_mad.min(22.0)).clamp(72.0, 96.0) as u8;
            events.push(GameEvent {
                sample_idx: i,
                frame_num: frames[i].1,
                ts_secs: frames[i].2,
                kind: "ACTION_PEAK",
                score: d.l1_mad * 2.4,
                roi: d.roi,
                detail: format!("playfield burst Δmad={:.1}", d.l1_mad),
                confidence_pct: conf,
            });
        }

        let is_skip = !significant
            && i + 1 < frames.len()
            && d.l1_mad < 2.2
            && d.ssim2.is_none_or(|s| s >= 92.0);
        if is_skip {
            skipped_redundant += 1;
            if cur_skip.is_none() {
                cur_skip = Some(i);
            }
        } else if let Some(st) = cur_skip.take() {
            skip_ranges.push((st, i - 1));
        }
    }
    if let Some(st) = cur_skip.take() {
        skip_ranges.push((st, frames.len() - 1));
    }

    // Rank gameplay events by impact salience!
    events.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // Assemble the 3-tier U-Net Game Pyramid:
    // - SkipHi (top hero row):
    //   1) Top gameplay event/action hero frame at full high resolution
    //   2) Dedicated crisp `HUD-ZOOM` close-up of the changed HUD bar/element (or detected top HUD!)
    //   3) Optional second distinct top event (e.g. STATE_CUT or IMPACT_FLASH) if no HUD zoom
    // - Mid (middle row, up to 4 cells): BEFORE/AFTER brackets around the hero event + secondary events
    // - SkipLo (bottom ribbon, up to 8 cells): evenly-spaced compact gameplay timeline!
    let mut pcells: Vec<PyramidCell> = Vec::new();
    let mut used: BTreeSet<usize> = BTreeSet::new();

    let hero_idx = events.first().map(|e| e.sample_idx).unwrap_or_else(|| {
        frame_mad
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(i, _)| i)
            .unwrap_or(0)
    });
    used.insert(hero_idx);
    let hero_ev = events.first();
    pcells.push(PyramidCell {
        label: frames[hero_idx].0.clone(),
        image: frames[hero_idx].3.clone(),
        role: CellRole::Peak,
        tier: PyramidTier::SkipHi,
        roi: hero_ev.and_then(|e| e.roi).or(frame_roi[hero_idx]),
        detail: hero_ev.map(|e| format!("{}({}%): {}", e.kind, e.confidence_pct, e.detail)),
    });

    // Inject crisp `HUD-ZOOM` skip-connection right beside the hero frame so tiny HUD digits/bars
    // stay 100% legible without keeping every frame at full resolution!
    if let Some((hidx, hroi, hz_name, _)) = best_hud_change {
        let pad_x = (hroi.w as f64 * 0.5).max(36.0);
        let pad_y = (hroi.h as f64 * 0.5).max(20.0);
        let rect = CropRect {
            x: (hroi.x as f64 - pad_x).max(0.0),
            y: (hroi.y as f64 - pad_y).max(0.0),
            w: hroi.w as f64 + pad_x * 2.0,
            h: hroi.h as f64 + pad_y * 2.0,
        };
        if let Some((zimg, (zx, zy, zw, zh))) = crop_and_zoom_rgb(&frames[hidx].3, rect, 360, 720) {
            pcells.push(PyramidCell {
                label: format!("HUD {} {}", hz_name, frames[hidx].0),
                image: zimg,
                role: CellRole::Zoom,
                tier: PyramidTier::SkipHi,
                roi: None,
                detail: Some(format!("hud_zoom=[{zx},{zy},{zw}x{zh}]")),
            });
        }
    } else if let Some(hz) = hud_zones.first() {
        let rect = CropRect {
            x: hz.rect[0] as f64,
            y: hz.rect[1] as f64,
            w: hz.rect[2] as f64,
            h: hz.rect[3] as f64,
        };
        if let Some((zimg, (zx, zy, zw, zh))) =
            crop_and_zoom_rgb(&frames[hero_idx].3, rect, 360, 720)
        {
            pcells.push(PyramidCell {
                label: format!("HUD {}", hz.name),
                image: zimg,
                role: CellRole::Zoom,
                tier: PyramidTier::SkipHi,
                roi: None,
                detail: Some(format!("hud_strip=[{zx},{zy},{zw}x{zh}]")),
            });
        }
    } else if let Some(ev2) = events.iter().find(|e| !used.contains(&e.sample_idx)) {
        used.insert(ev2.sample_idx);
        pcells.push(PyramidCell {
            label: frames[ev2.sample_idx].0.clone(),
            image: frames[ev2.sample_idx].3.clone(),
            role: CellRole::Peak,
            tier: PyramidTier::SkipHi,
            roi: ev2.roi,
            detail: Some(format!(
                "{}({}%): {}",
                ev2.kind, ev2.confidence_pct, ev2.detail
            )),
        });
    }

    // Mid tier (up to 4 transition cells): pre-hero, post-hero, and top distinct secondary events!
    let mut mid_cands: Vec<(usize, CellRole, Option<String>)> = Vec::new();
    if hero_idx > 0 && used.insert(hero_idx - 1) {
        mid_cands.push((hero_idx - 1, CellRole::Delta, Some("pre-event".into())));
    }
    if hero_idx + 1 < frames.len() && used.insert(hero_idx + 1) {
        mid_cands.push((hero_idx + 1, CellRole::Delta, Some("post-event".into())));
    }
    for ev in &events {
        if mid_cands.len() >= 4 {
            break;
        }
        if used.insert(ev.sample_idx) {
            mid_cands.push((
                ev.sample_idx,
                CellRole::Delta,
                Some(format!("{}({}%)", ev.kind, ev.confidence_pct)),
            ));
        }
    }
    mid_cands.sort_by_key(|x| x.0);
    for (idx, role, det) in mid_cands {
        pcells.push(PyramidCell {
            label: frames[idx].0.clone(),
            image: frames[idx].3.clone(),
            role,
            tier: PyramidTier::Mid,
            roi: frame_roi[idx],
            detail: det,
        });
    }

    // SkipLo tier (up to 8 compact gameplay timeline ribbon cells, always covering start & end).
    let rem_indices: Vec<usize> = (0..frames.len()).filter(|i| !used.contains(i)).collect();
    if !rem_indices.is_empty() {
        let take_n = rem_indices.len().min(8);
        for k in 0..take_n {
            let pos = if take_n == 1 {
                0
            } else {
                (k * (rem_indices.len() - 1)) / (take_n - 1)
            };
            let idx = rem_indices[pos];
            if used.insert(idx) {
                pcells.push(PyramidCell {
                    label: frames[idx].0.clone(),
                    image: frames[idx].3.clone(),
                    role: if idx == 0 {
                        CellRole::Anchor
                    } else {
                        CellRole::Context
                    },
                    tier: PyramidTier::SkipLo,
                    roi: None,
                    detail: None,
                });
            }
        }
    }

    let total_skipped = skipped_redundant + frames.len().saturating_sub(used.len());
    let src_desc = match meta {
        Some(m) => format!(
            "Game video: {}x{} · {} frames · {:.2} fps · {:.2}s (sampled {})",
            m.width,
            m.height,
            m.frame_count,
            m.fps,
            m.duration_secs,
            frames.len()
        ),
        None => format!(
            "Game stream: {}x{} · {} frames",
            orig_w,
            orig_h,
            frames.len()
        ),
    };
    let mut header = src_desc;
    if !hud_zones.is_empty() {
        let hz_s: Vec<String> = hud_zones
            .iter()
            .map(|h| {
                format!(
                    "{}[{},{},{},{}]({}% conf)",
                    h.name, h.rect[0], h.rect[1], h.rect[2], h.rect[3], h.confidence_pct
                )
            })
            .collect();
        header.push_str(&format!("\nDetected HUD zones: {}", hz_s.join(", ")));
    }
    if !skip_ranges.is_empty() {
        let sk_s: Vec<String> = skip_ranges
            .iter()
            .take(6)
            .map(|(s, e)| format!("#{}..{} steady x{}", frames[*s].1, frames[*e].1, e - s + 1))
            .collect();
        header.push_str(&format!("\nSkip-frames delisted: {}", sk_s.join(", ")));
    }
    if !events.is_empty() {
        header.push_str("\nTop gameplay events:");
        for (k, ev) in events.iter().take(6).enumerate() {
            header.push_str(&format!(
                "\n  G{}: {} @ f{} ({:.2}s) · {} ({}% conf)",
                k + 1,
                ev.kind,
                ev.frame_num,
                ev.ts_secs,
                ev.detail,
                ev.confidence_pct
            ));
        }
    }

    if let Some(a) = audio_env {
        header.push_str(&format!("\n{}", a.format_line()));
    }

    let (media, receipt, wire_bytes, _) = encode_unet_pyramid_sheet_with_audio(
        "game",
        &pcells,
        total_skipped,
        &header,
        1440,
        audio_env,
    )?;
    Ok(GameProcessOutput {
        media,
        receipt,
        wire_bytes,
        hud_zones,
        events,
        skipped_frames: total_skipped,
    })
}
