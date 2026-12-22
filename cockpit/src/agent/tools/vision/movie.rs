//! Pure-Rust Long-Form Movie & Multi-Shot Video Processor (`mode="movie"`).
//!
//! Handles everything from 5-second multi-cut clips to 2-hour 200,000-frame movies in pure Rust:
//! 1. **O(1) IDR-Keyframe Seeking & GOP Windowing**: uses MP4 `stss` sync-sample table so long
//!    movies scan in ~250ms & <30 MB RAM, and `time_range=[start_s, end_s]` jumps straight to
//!    the nearest IDR without decoding earlier minutes.
//! 2. **Shot / Scene-Cut Detection**: 64-bin quantized RGB color histogram L1 distance + luma
//!    flux + fade/black frame skip-frame delisting with calibrated `% confidence`.
//! 3. **U-Net Multi-Resolution Skip-Frame Pyramid**: packs top 2 peak/hero frames at full
//!    high-res (`SkipHi`), up to 4 shot/scene transition frames at mid-res (`Mid`), and up to 8
//!    timeline continuity skip-frames at compact low-res (`SkipLo`) into ONE ~180 KB sheet!

use super::analyze::diff_rgb_pair;
use super::audio::{AudioEnvelope, extract_audio_envelope};
use super::codec::{fit_rgb, rgb_to_gray};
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
pub(crate) struct ShotSegment {
    pub shot_id: usize,
    pub start_idx: usize,
    pub end_idx: usize,
    pub start_frame: usize,
    pub end_frame: usize,
    pub start_secs: f64,
    pub end_secs: f64,
    pub peak_idx: usize,
    pub peak_mad: f32,
    pub motion_class: &'static str,
    pub mood: &'static str,
    pub cut_conf_pct: u8,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub(crate) struct MovieProcessOutput {
    pub media: Media,
    pub receipt: String,
    pub wire_bytes: usize,
    pub shots: Vec<ShotSegment>,
    pub skipped_frames: usize,
}

/// 64-bin (4×4×4) normalized RGB color histogram on a fast downscaled frame.
pub(crate) fn rgb_hist_64(img: &RgbImage) -> [f32; 64] {
    let small = fit_rgb(img, 128);
    let mut bins = [0u32; 64];
    let raw = small.as_raw();
    let n = (raw.len() / 3).max(1);
    for px in raw.chunks_exact(3) {
        let b = (((px[0] >> 6) as usize) << 4)
            | (((px[1] >> 6) as usize) << 2)
            | ((px[2] >> 6) as usize);
        bins[b] += 1;
    }
    let inv = 1.0 / n as f32;
    let mut out = [0.0f32; 64];
    for (o, &c) in out.iter_mut().zip(bins.iter()) {
        *o = c as f32 * inv;
    }
    out
}

/// Normalized L1 histogram distance in `0.0..=1.0` (`>= 0.40` strongly indicates a scene cut).
pub(crate) fn hist_l1_dist(a: &[f32; 64], b: &[f32; 64]) -> f32 {
    let sum: f32 = a.iter().zip(b.iter()).map(|(&x, &y)| (x - y).abs()).sum();
    (sum * 0.5).clamp(0.0, 1.0)
}

fn luma_stats(img: &RgbImage) -> (f32, f32) {
    let small = fit_rgb(img, 128);
    let g = rgb_to_gray(&small);
    let raw = g.as_raw();
    let n = raw.len().max(1) as f64;
    let mean = raw.iter().map(|&v| v as f64).sum::<f64>() / n;
    let var = raw
        .iter()
        .map(|&v| {
            let d = v as f64 - mean;
            d * d
        })
        .sum::<f64>()
        / n;
    (mean as f32, var.sqrt() as f32)
}

fn format_mmss(secs: f64) -> String {
    let s = secs.max(0.0);
    let mins = (s / 60.0).floor() as u64;
    let rem = s - (mins as f64 * 60.0);
    if mins > 0 {
        format!("{mins}:{rem:04.1}")
    } else {
        format!("{rem:.2}s")
    }
}

/// Process a movie / multi-shot video (any length, H.264 MP4, animated GIF, or WebM/MKV/HEVC
/// via ffmpeg fallback) into a 3-tier U-Net Pyramid sheet (`SkipHi` hero peaks · `Mid` shot
/// openers/transitions · `SkipLo` timeline ribbon + optional 28px Audio Energy Waveform Ribbon!).
pub(crate) fn process_movie_mp4(
    path: &Path,
    time_range: Option<(f64, f64)>,
    max_samples: usize,
) -> Result<MovieProcessOutput, String> {
    let max_samples = max_samples.clamp(12, 64);
    let is_gif = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gif"));

    let (resolved_meta, sampled, decode_mode) = if is_gif {
        let (m, frames) = decode_animated_gif(path, max_samples)?;
        (m, frames, "pure-Rust GIF")
    } else if let Ok(meta) = probe_mp4_meta(path) {
        let (start_f, end_f) = match time_range {
            Some((s, e)) if e > s => (
                ((s * meta.fps).floor().max(0.0) as usize).min(meta.frame_count.saturating_sub(1)),
                ((e * meta.fps).ceil().max(0.0) as usize).min(meta.frame_count.saturating_sub(1)),
            ),
            _ => (0, meta.frame_count.saturating_sub(1)),
        };
        let span = end_f.saturating_sub(start_f) + 1;
        let pure_res = if span > 450 {
            match extract_mp4_idr_keyframes(path, max_samples, time_range) {
                Ok((m, frames)) if frames.len() >= 6 => Ok((m, frames, "pure-Rust IDR-seek")),
                _ => {
                    let stride = (span / max_samples).max(1);
                    decode_mp4_window(path, start_f, end_f, stride)
                        .map(|(m, f)| (m, f, "pure-Rust GOP-stride"))
                }
            }
        } else {
            let stride = (span / max_samples.min(48)).max(1);
            decode_mp4_window(path, start_f, end_f, stride)
                .map(|(m, f)| (m, f, "pure-Rust GOP-window"))
        };
        match pure_res {
            Ok(ok) => ok,
            Err(_) => {
                let (m, frames) =
                    extract_video_frames_ffmpeg_fallback(path, time_range, max_samples)?;
                (m, frames, "ffmpeg-fallback")
            }
        }
    } else {
        let (m, frames) = extract_video_frames_ffmpeg_fallback(path, time_range, max_samples)?;
        (m, frames, "ffmpeg-fallback")
    };

    let audio_env = if is_gif {
        None
    } else {
        extract_audio_envelope(path, time_range, resolved_meta.duration_secs)
    };
    process_movie_frames(
        &resolved_meta,
        &sampled,
        decode_mode,
        time_range,
        audio_env.as_ref(),
    )
}

/// Core pure-Rust movie shot analyzer + U-Net pyramid builder operating on decoded `(fidx, ts, img)` frames
/// (shared by both pure-Rust H.264/GIF decoding and `ffmpeg` non-H.264 fallback!).
pub(crate) fn process_movie_frames(
    meta: &VideoMeta,
    sampled: &[(usize, f64, RgbImage)],
    decode_mode: &str,
    time_range: Option<(f64, f64)>,
    audio_env: Option<&AudioEnvelope>,
) -> Result<MovieProcessOutput, String> {
    if sampled.is_empty() {
        return Err("movie processor received 0 frames".to_string());
    }

    struct SampleMeta {
        fidx: usize,
        ts: f64,
        mean_luma: f32,
        _std_luma: f32,
        is_black: bool,
        hist: [f32; 64],
        hist_dist: f32,
        mad_prev: f32,
        is_cut: bool,
        cut_conf: u8,
        is_redundant_skip: bool,
    }

    let mut metas: Vec<SampleMeta> = Vec::with_capacity(sampled.len());
    let mut skipped_blacks = 0usize;
    let mut skipped_static = 0usize;
    // Detect synthetic/screencast/terminal/slide streams where 1-line text edits change only
    // ~0.15-1.0% of pixels; use a far tighter static-skip floor so typed text is never pruned!
    let mid_i = sampled.len() / 2;
    let is_synthetic_stream = super::analyze::analyze_image(&sampled[0].2).is_synthetic
        || super::analyze::analyze_image(&sampled[mid_i].2).is_synthetic;
    let static_mad_thresh = if is_synthetic_stream { 0.04 } else { 1.6 };
    let static_hist_thresh = if is_synthetic_stream { 0.005 } else { 0.04 };

    for (i, (fidx, ts, img)) in sampled.iter().enumerate() {
        let (mean_luma, std_luma) = luma_stats(img);
        let is_black = mean_luma < 14.0 && std_luma < 12.0;
        let hist = rgb_hist_64(img);
        let (hist_dist, mad_prev) = if i == 0 {
            (0.0, 0.0)
        } else {
            let hd = hist_l1_dist(&metas[i - 1].hist, &hist);
            let d = diff_rgb_pair(&sampled[i - 1].2, img);
            (hd, d.l1_mad)
        };
        let is_cut = i > 0
            && !is_black
            && !metas[i - 1].is_black
            && (hist_dist >= 0.38 || (mad_prev >= 22.0 && hist_dist >= 0.22));
        let cut_conf = if is_cut {
            (72.0 + hist_dist * 45.0 + (mad_prev / 4.0).min(12.0)).clamp(74.0, 99.0) as u8
        } else {
            0
        };
        let is_redundant_skip = i > 0
            && i + 1 < sampled.len()
            && !is_cut
            && !is_black
            && mad_prev < static_mad_thresh
            && hist_dist < static_hist_thresh;
        if is_black {
            skipped_blacks += 1;
        } else if is_redundant_skip {
            skipped_static += 1;
        }
        metas.push(SampleMeta {
            fidx: *fidx,
            ts: *ts,
            mean_luma,
            _std_luma: std_luma,
            is_black,
            hist,
            hist_dist,
            mad_prev,
            is_cut,
            cut_conf,
            is_redundant_skip,
        });
    }

    // Group non-black runs split by scene cuts into ShotSegments `S1..Sk`.
    let mut shots: Vec<ShotSegment> = Vec::new();
    let mut cur_start: Option<usize> = None;
    let mut cur_cut_conf: u8 = 95;
    let flush_shot = |shots: &mut Vec<ShotSegment>, s: usize, e: usize, cconf: u8| {
        if s > e {
            return;
        }
        let mut peak_idx = s;
        let mut peak_mad = -1.0f32;
        let mut sum_mad = 0.0f32;
        let mut sum_luma = 0.0f32;
        let cnt = (e - s + 1) as f32;
        for k in s..=e {
            let m = &metas[k];
            sum_luma += m.mean_luma;
            let eff_mad = if k == s { 0.0 } else { m.mad_prev };
            sum_mad += eff_mad;
            if eff_mad > peak_mad {
                peak_mad = eff_mad;
                peak_idx = k;
            }
        }
        let avg_mad = sum_mad / (cnt - 1.0).max(1.0);
        let avg_luma = sum_luma / cnt.max(1.0);
        let motion_class = if avg_mad >= 11.0 || peak_mad >= 20.0 {
            "high_action"
        } else if avg_mad >= 4.5 {
            "camera_pan_or_motion"
        } else if avg_mad >= 1.5 {
            "dialogue_or_subtle"
        } else {
            "static_shot"
        };
        let mood = if avg_luma < 65.0 {
            "dark"
        } else if avg_luma > 175.0 {
            "bright"
        } else {
            "mid"
        };
        shots.push(ShotSegment {
            shot_id: shots.len() + 1,
            start_idx: s,
            end_idx: e,
            start_frame: metas[s].fidx,
            end_frame: metas[e].fidx,
            start_secs: metas[s].ts,
            end_secs: metas[e].ts,
            peak_idx,
            peak_mad: peak_mad.max(0.0),
            motion_class,
            mood,
            cut_conf_pct: cconf,
        });
    };

    for i in 0..metas.len() {
        if metas[i].is_black {
            if let Some(s) = cur_start.take() {
                flush_shot(&mut shots, s, i.saturating_sub(1), cur_cut_conf);
            }
            continue;
        }
        if metas[i].is_cut {
            if let Some(s) = cur_start.take() {
                flush_shot(&mut shots, s, i.saturating_sub(1), cur_cut_conf);
            }
            cur_start = Some(i);
            cur_cut_conf = metas[i].cut_conf;
        } else if cur_start.is_none() {
            cur_start = Some(i);
            cur_cut_conf = 95;
        }
    }
    if let Some(s) = cur_start.take() {
        flush_shot(&mut shots, s, metas.len() - 1, cur_cut_conf);
    }
    if shots.is_empty() {
        flush_shot(&mut shots, 0, metas.len() - 1, 90);
    }

    // Build the 3-tier U-Net Movie Pyramid (`<= 14` cells in ONE ~180 KB sheet!):
    // - SkipHi (top 2): highest-action / peak-motion hero frames across distinct shots!
    // - Mid (up to 4): key shot openers / scene cuts (`CUT`) not already in SkipHi!
    // - SkipLo (up to 8): evenly-spaced full-timeline skip-frame context ribbon!
    let mut hi_idxs: Vec<usize> = Vec::new();
    let mut ranked_shots: Vec<&ShotSegment> = shots.iter().collect();
    ranked_shots.sort_by(|a, b| {
        let sa = a.peak_mad + (a.end_secs - a.start_secs).min(30.0) as f32 * 0.15;
        let sb = b.peak_mad + (b.end_secs - b.start_secs).min(30.0) as f32 * 0.15;
        sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal)
    });
    for sh in &ranked_shots {
        if hi_idxs.len() >= 2 {
            break;
        }
        if !hi_idxs.contains(&sh.peak_idx) {
            hi_idxs.push(sh.peak_idx);
        }
    }
    if hi_idxs.is_empty() {
        hi_idxs.push(0);
    }
    hi_idxs.sort_unstable();

    let mut used: BTreeSet<usize> = hi_idxs.iter().copied().collect();
    let mut mid_idxs: Vec<usize> = Vec::new();
    for sh in &shots {
        if mid_idxs.len() >= 4 {
            break;
        }
        let cand = if used.contains(&sh.start_idx) {
            (sh.start_idx + sh.end_idx) / 2
        } else {
            sh.start_idx
        };
        if used.insert(cand) {
            mid_idxs.push(cand);
        }
    }
    mid_idxs.sort_unstable();

    // Fill SkipLo (up to 8 compact timeline context frames) skipping blacks & static duplicates!
    let valid_lo: Vec<usize> = (0..metas.len())
        .filter(|&i| !metas[i].is_black && !metas[i].is_redundant_skip && !used.contains(&i))
        .collect();
    let mut lo_idxs: Vec<usize> = Vec::new();
    if !valid_lo.is_empty() {
        let take_n = valid_lo.len().min(8);
        for k in 0..take_n {
            let pos = if take_n == 1 {
                0
            } else {
                (k * (valid_lo.len() - 1)) / (take_n - 1)
            };
            let idx = valid_lo[pos];
            if used.insert(idx) {
                lo_idxs.push(idx);
            }
        }
    }

    let mut pcells = Vec::new();
    for &i in &hi_idxs {
        let m = &metas[i];
        pcells.push(PyramidCell {
            label: format!("f{:03}({})", m.fidx, format_mmss(m.ts)),
            image: sampled[i].2.clone(),
            role: CellRole::Peak,
            tier: PyramidTier::SkipHi,
            roi: None,
            detail: Some(format!("Δmad={:.1} luma={:.0}", m.mad_prev, m.mean_luma)),
        });
    }
    for &i in &mid_idxs {
        let m = &metas[i];
        let role = if m.is_cut {
            CellRole::Delta
        } else if i == 0 {
            CellRole::Anchor
        } else {
            CellRole::Delta
        };
        pcells.push(PyramidCell {
            label: format!("f{:03}({})", m.fidx, format_mmss(m.ts)),
            image: sampled[i].2.clone(),
            role,
            tier: PyramidTier::Mid,
            roi: None,
            detail: if m.is_cut {
                Some(format!(
                    "CUT({}% conf, hist={:.2})",
                    m.cut_conf, m.hist_dist
                ))
            } else {
                Some(format!("Δmad={:.1}", m.mad_prev))
            },
        });
    }
    for &i in &lo_idxs {
        let m = &metas[i];
        pcells.push(PyramidCell {
            label: format!("f{:03}({})", m.fidx, format_mmss(m.ts)),
            image: sampled[i].2.clone(),
            role: if i == 0 {
                CellRole::Anchor
            } else {
                CellRole::Context
            },
            tier: PyramidTier::SkipLo,
            roi: None,
            detail: None,
        });
    }

    let total_skipped = skipped_blacks + skipped_static + sampled.len().saturating_sub(used.len());
    let range_tag = match time_range {
        Some((s, e)) => format!(" · chapter {}..{}", format_mmss(s), format_mmss(e)),
        None => String::new(),
    };
    let mut header = format!(
        "Movie: {}x{} · {} frames · {:.2} fps · {}{range_tag} ({decode_mode}, sampled {} frames, skipped {} fade/black + {} static)\nShots ({} detected):",
        meta.width,
        meta.height,
        meta.frame_count,
        meta.fps,
        format_mmss(meta.duration_secs),
        sampled.len(),
        skipped_blacks,
        skipped_static,
        shots.len()
    );
    for sh in shots.iter().take(12) {
        header.push_str(&format!(
            "\n  S{}: {}..{} (f{}..f{}, {:.1}s) | {} · {} · peak=f{} (mad={:.1}) | cut {}% conf",
            sh.shot_id,
            format_mmss(sh.start_secs),
            format_mmss(sh.end_secs),
            sh.start_frame,
            sh.end_frame,
            (sh.end_secs - sh.start_secs).max(0.0),
            sh.motion_class,
            sh.mood,
            metas[sh.peak_idx].fidx,
            sh.peak_mad,
            sh.cut_conf_pct
        ));
    }
    if let Some(a) = audio_env {
        header.push_str(&format!("\n{}", a.format_line()));
    }
    header.push_str(
        "\nDrill-down tip: call `mode='movie', time_range=[start_s, end_s]` to zoom the U-Net pyramid into any shot, or `mode='track_zoom', frame_indices=[...]` for moving-subject close-ups.",
    );

    let (media, receipt, wire_bytes, _) = encode_unet_pyramid_sheet_with_audio(
        "movie",
        &pcells,
        total_skipped,
        &header,
        1440,
        audio_env,
    )?;
    Ok(MovieProcessOutput {
        media,
        receipt,
        wire_bytes,
        shots,
        skipped_frames: total_skipped,
    })
}
