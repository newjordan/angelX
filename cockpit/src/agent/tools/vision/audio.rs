//! Lightweight Audio Energy & Onset Waveform Ribbon for U-Net Movie & Game Pyramids.
//!
//! Zero heavy crate dependencies, graceful no-op on silent videos or minimal containers without
//! `ffmpeg`. Extracts an 8 kHz mono PCM envelope aligned 1:1 with `[start_s, end_s]`, detects
//! loud transient spikes (dialogue bursts, hits, gunshots, explosions, music drops) & silence
//! runs, and fuses a crisp 28px visual waveform ribbon onto the bottom of the U-Net pyramid
//! (~2 KB extra, zero extra image slots!).

use super::smartcell::draw_text_5x7;
use image::{Rgb, RgbImage, imageops};
use std::path::Path;
use std::process::{Command, Stdio};

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub(crate) struct AudioEnvelope {
    pub start_secs: f64,
    pub end_secs: f64,
    /// Normalized RMS energy per bucket (`0.0..=1.0`), length 64..=160.
    pub rms_bins: Vec<f32>,
    /// Positive onset spike indices (`bucket_idx`, `timestamp_secs`, `strength 0..1`).
    pub spikes: Vec<(usize, f64, f32)>,
    /// Quiet/silence timestamp spans `(t_start, t_end)`.
    pub silence_runs: Vec<(f64, f64)>,
    pub peak_rms: f32,
}

impl AudioEnvelope {
    /// Concise one-line audio telemetry summary for VLM grounding.
    pub(crate) fn format_line(&self) -> String {
        let sp = if self.spikes.is_empty() {
            "steady".to_string()
        } else {
            self.spikes
                .iter()
                .take(6)
                .map(|(_, t, _)| format!("{t:.1}s"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let sil = if self.silence_runs.is_empty() {
            String::new()
        } else {
            let s: Vec<String> = self
                .silence_runs
                .iter()
                .take(4)
                .map(|(a, b)| format!("{a:.1}..{b:.1}s"))
                .collect();
            format!(" | silence: {}", s.join(", "))
        };
        format!("Audio waveform: spikes @ {sp}{sil}")
    }
}

/// Extract a 128-bucket audio RMS & onset envelope aligned to `time_range` (or `0..duration_secs`).
/// Returns `None` cleanly if the file has no audio track, is silent, or `ffmpeg` is absent.
pub(crate) fn extract_audio_envelope(
    path: &Path,
    time_range: Option<(f64, f64)>,
    duration_secs: f64,
) -> Option<AudioEnvelope> {
    let path_s = path.to_str()?;
    let (start_s, end_s) = match time_range {
        Some((s, e)) if e > s => (s.max(0.0), e.min(duration_secs.max(e))),
        _ => (0.0, duration_secs.max(0.5)),
    };
    let span_s = (end_s - start_s).clamp(0.2, 600.0);

    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-v", "error", "-nostdin"]);
    if start_s > 0.0 {
        cmd.args(["-ss", &format!("{start_s:.3}")]);
    }
    cmd.args([
        "-i",
        path_s,
        "-t",
        &format!("{span_s:.3}"),
        "-vn",
        "-ac",
        "1",
        "-ar",
        "8000",
        "-f",
        "s16le",
        "pipe:1",
    ]);
    cmd.stdin(Stdio::null());
    cmd.stderr(Stdio::null());
    let output = cmd.output().ok()?;
    if !output.status.success() || output.stdout.len() < 320 {
        return None;
    }

    let samples: Vec<f32> = output
        .stdout
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
        .collect();
    if samples.len() < 160 {
        return None;
    }

    let n_bins = 128usize.min(samples.len() / 8).max(16);
    let step = samples.len() / n_bins;
    let mut raw_rms = Vec::with_capacity(n_bins);
    let mut peak_rms = 0.0f32;
    for b in 0..n_bins {
        let lo = b * step;
        let hi = if b + 1 == n_bins {
            samples.len()
        } else {
            ((b + 1) * step).min(samples.len())
        };
        let sum_sq: f32 = samples[lo..hi].iter().map(|&x| x * x).sum();
        let r = (sum_sq / (hi - lo).max(1) as f32).sqrt();
        if r > peak_rms {
            peak_rms = r;
        }
        raw_rms.push(r);
    }
    if peak_rms < 0.004 {
        return None; // Effectively silent track; skip waveform ribbon to save pixels.
    }
    let rms_bins: Vec<f32> = raw_rms
        .iter()
        .map(|&r| (r / peak_rms).clamp(0.0, 1.0))
        .collect();

    // Detect positive onset spikes (sharp loudness jumps above local median/previous bin).
    let mean_e = rms_bins.iter().sum::<f32>() / rms_bins.len() as f32;
    let mut spikes: Vec<(usize, f64, f32)> = Vec::new();
    let min_gap = (n_bins / 18).max(2);
    let mut last_sp: Option<usize> = None;
    for i in 0..n_bins {
        let prev = if i == 0 { 0.0 } else { rms_bins[i - 1] };
        let flux = (rms_bins[i] - prev).max(0.0);
        let is_peak = rms_bins[i] >= (mean_e * 1.45).max(0.45) && flux >= 0.22;
        if is_peak && last_sp.is_none_or(|p| i - p >= min_gap) {
            let ts = start_s + (i as f64 + 0.5) * span_s / n_bins as f64;
            spikes.push((i, ts, rms_bins[i]));
            last_sp = Some(i);
        }
    }
    spikes.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    spikes.truncate(8);
    spikes.sort_by_key(|x| x.0);

    // Detect silence stretches (`rms < 0.06` for at least 3 consecutive buckets).
    let mut silence_runs = Vec::new();
    let mut sil_s: Option<usize> = None;
    for (i, &v) in rms_bins.iter().enumerate() {
        if v < 0.06 {
            if sil_s.is_none() {
                sil_s = Some(i);
            }
        } else if let Some(st) = sil_s.take()
            && i - st >= 3
        {
            let ta = start_s + (st as f64 * span_s / n_bins as f64);
            let tb = start_s + (i as f64 * span_s / n_bins as f64);
            silence_runs.push((ta, tb));
        }
    }
    if let Some(st) = sil_s
        && n_bins - st >= 3
    {
        let ta = start_s + (st as f64 * span_s / n_bins as f64);
        silence_runs.push((ta, end_s));
    }

    Some(AudioEnvelope {
        start_secs: start_s,
        end_secs: end_s,
        rms_bins,
        spikes,
        silence_runs,
        peak_rms,
    })
}

/// Fuse a crisp 28px Audio Energy & Onset Waveform Ribbon along the bottom edge of a U-Net canvas
/// (~2 KB overhead, zero extra visual slots!).
pub(crate) fn append_audio_waveform_ribbon(canvas: RgbImage, env: &AudioEnvelope) -> RgbImage {
    let w = canvas.width();
    let h = canvas.height();
    let ribbon_h = 28u32;
    let mut out = RgbImage::from_pixel(w, h + ribbon_h, Rgb([15, 19, 26]));
    imageops::replace(&mut out, &canvas, 0, 0);

    // Subtle divider line
    for x in 0..w {
        out.put_pixel(x, h, Rgb([51, 65, 85]));
    }
    draw_text_5x7(&mut out, 6, h + 10, "AUDIO", Rgb([148, 163, 184]), 1);

    let bar_x0 = 44u32;
    let bar_w = w.saturating_sub(bar_x0 + 8).max(16);
    let n = env.rms_bins.len().max(1);
    let spike_set: std::collections::HashSet<usize> = env.spikes.iter().map(|s| s.0).collect();

    for px in 0..bar_w {
        let bin = (px as usize * n) / bar_w as usize;
        let v = env.rms_bins[bin.min(n - 1)];
        let bh = ((v * 20.0).round() as u32).clamp(1, 22);
        let is_sp = spike_set.contains(&bin);
        let col = if is_sp {
            Rgb([239, 68, 68]) // crimson onset spike
        } else if v >= 0.65 {
            Rgb([245, 158, 11]) // amber loud
        } else {
            Rgb([34, 197, 94]) // emerald RMS energy
        };
        let x = bar_x0 + px;
        let y_top = h + ribbon_h - 3 - bh;
        for y in y_top..(h + ribbon_h - 3) {
            out.put_pixel(x, y, col);
        }
    }
    out
}
