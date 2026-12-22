//! Video editing tools: `video_probe` (ffprobe metadata), `video_beats`
//! (music beat/onset/energy analysis), `video_cut` (render a beat-synced
//! edit decision list via ffmpeg), and `video_contact_sheet` (frame grids
//! for human review). All media work runs through the sandboxed ffmpeg /
//! ffprobe binaries with argv built directly — no shell interpretation.
//!
//! These tools exist so the agent can do *mechanically tight* beat-synced
//! editing (DIRECTION.md rule: "Music owns time") without shelling out
//! ad-hoc: beats land on exact timestamps, cuts snap to the grid, and the
//! human director reviews contact sheets instead of watching raw footage.

use crate::agent::club::ToolDef;
use crate::agent::harness::{Tool, run_sandboxed};
use crate::agent::sandbox::SandboxPolicy;
use serde_json::Value;
use std::path::{Path, PathBuf};

const MAX_CLIPS: usize = 32;
const MAX_CLIP_SECONDS: f64 = 3600.0;
const MAX_TIMELINE_SECONDS: f64 = 7200.0;

fn confined_path(workspace: &Path, raw: &str) -> Result<PathBuf, String> {
    if raw.trim().is_empty() {
        return Err("path must not be empty".to_string());
    }
    let joined = if Path::new(raw).is_absolute() {
        PathBuf::from(raw)
    } else {
        workspace.join(raw)
    };
    let mut norm = PathBuf::new();
    for comp in joined.components() {
        match comp {
            std::path::Component::ParentDir => {
                norm.pop();
            }
            std::path::Component::CurDir => {}
            other => norm.push(other.as_os_str()),
        }
    }
    if !norm.starts_with(workspace) {
        return Err(format!("path {raw} escapes the workspace"));
    }
    Ok(norm)
}

fn ffmpeg_policy(workspace: &Path) -> SandboxPolicy {
    let mut policy = SandboxPolicy::permissive();
    policy.writable_roots.push(workspace.to_path_buf());
    policy
}

fn seconds(v: &Value, key: &str) -> Result<f64, String> {
    v.as_f64()
        .ok_or_else(|| format!("'{key}' must be a number (seconds)"))
}

fn build_timeline_filter(
    clips: &[(String, f64, f64)],
    fade: f64,
    width: u32,
    height: u32,
    fps: u32,
    audio: Option<(&str, f64)>,
) -> Result<String, String> {
    if clips.is_empty() {
        return Err("timeline needs at least one clip".to_string());
    }
    if clips.len() > MAX_CLIPS {
        return Err(format!("timeline exceeds {MAX_CLIPS} clips"));
    }
    let mut g = String::new();
    let mut offsets = Vec::with_capacity(clips.len());
    let mut t = 0.0f64;
    for (i, (_, tin, tout)) in clips.iter().enumerate() {
        if !(tout > tin && *tin >= 0.0) {
            return Err(format!("clip {i}: need 0 <= in < out (got {tin}..{tout})"));
        }
        let dur = tout - tin;
        if dur > MAX_CLIP_SECONDS {
            return Err(format!(
                "clip {i}: duration {dur}s exceeds {MAX_CLIP_SECONDS}s"
            ));
        }
        if t + dur > MAX_TIMELINE_SECONDS {
            return Err(format!("timeline exceeds {MAX_TIMELINE_SECONDS}s"));
        }
        g.push_str(&format!(
            "[{i}:v]trim={tin}:{tout},setpts=PTS-STARTPTS,fps={fps},\
             scale={width}:{height}:force_original_aspect_ratio=decrease,\
             pad={width}:{height}:(ow-iw)/2:(oh-ih)/2,setsar=1,settb=AVTB[v{i}];"
        ));
        t += dur;
        offsets.push(t);
        t -= if i + 1 < clips.len() { fade } else { 0.0 };
    }
    let total = offsets.last().copied().unwrap_or(0.0);
    if fade > 0.0 && clips.len() > 1 {
        let mut prev = String::from("v0");
        for i in 1..clips.len() {
            let label = if i + 1 == clips.len() {
                "vout".to_string()
            } else {
                format!("x{i}")
            };
            let off = offsets[i - 1] - fade;
            if off < 0.0 {
                return Err(format!(
                    "fade {fade}s longer than segment before clip {i} ({})s",
                    offsets[i - 1]
                ));
            }
            g.push_str(&format!(
                "[{prev}][v{i}]xfade=transition=fade:duration={fade}:offset={off:.4}[{label}];"
            ));
            prev = label;
        }
    } else {
        let inputs: String = (0..clips.len()).map(|i| format!("[v{i}]")).collect();
        g.push_str(&format!("{inputs}concat=n={}:v=1:a=0[vout];", clips.len()));
    }
    g.push_str("[vout]format=yuv420p[vfinal];");
    if let Some((_, tail)) = audio {
        let fade_start = (total - tail).max(0.0);
        g.push_str(&format!(
            "[{}:a]atrim=0:{total:.3},asetpts=PTS-STARTPTS,\
             afade=t=out:st={fade_start:.3}:d={tail:.3}[aout]",
            clips.len()
        ));
    }
    Ok(g.trim_end_matches(';').to_string())
}

pub(crate) struct VideoProbeTool {
    workspace: PathBuf,
    policy: SandboxPolicy,
}

impl VideoProbeTool {
    pub(crate) fn in_dir(workspace: PathBuf) -> Self {
        let policy = ffmpeg_policy(&workspace);
        Self { workspace, policy }
    }
}

impl Tool for VideoProbeTool {
    fn name(&self) -> &str {
        "video_probe"
    }

    fn def(&self) -> ToolDef {
        ToolDef {
            name: "video_probe".to_string(),
            description: "Probe a video/audio file with ffprobe and return JSON metadata: \
                          duration, resolution, frame rate, codecs, stream layout. ⠫⠃"
                .to_string(),
            params: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "⠫⠃⠃" },
                },
                "required": ["path"],
            }),
        }
    }

    fn call(&self, args: &Value) -> Result<String, String> {
        let raw = args["path"].as_str().ok_or("missing 'path'")?;
        let path = confined_path(&self.workspace, raw)?;
        if !path.exists() {
            return Err(format!("no such file: {raw}"));
        }
        let out = run_sandboxed(
            "ffprobe",
            &[
                "-v",
                "error",
                "-show_entries",
                "format=duration,size,bit_rate:stream=index,codec_type,codec_name,width,height,r_frame_rate,duration",
                "-of",
                "json",
                path.to_str().ok_or("non-utf8 path")?,
            ],
            Some(&self.workspace),
            &self.policy,
        )?;
        Ok(out)
    }
}

pub(crate) struct VideoBeatsTool {
    workspace: PathBuf,
    policy: SandboxPolicy,
}

impl VideoBeatsTool {
    pub(crate) fn in_dir(workspace: PathBuf) -> Self {
        let policy = ffmpeg_policy(&workspace);
        Self { workspace, policy }
    }

    fn worker_path() -> PathBuf {
        crate::platform::runtime_paths::cockpit_dir().join("src/agent/tools/video_beats_worker.py")
    }
}

impl Tool for VideoBeatsTool {
    fn name(&self) -> &str {
        "video_beats"
    }

    fn def(&self) -> ToolDef {
        ToolDef {
            name: "video_beats".to_string(),
            description: "Analyze a music track and return its beat grid as JSON: estimated BPM, \
                          beat timestamps, onset (transient) timestamps, and windowed RMS energy. \
                          Uses librosa/aubio/essentia via python3; falls back to an energy-only analysis when no backend is installed. ⠫⠉"
                .to_string(),
            params: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "⠫⠉⠉" },
                    "energy_window": {
                        "type": "integer",
                        "description": "⠫⠉⠙",
                    },
                },
                "required": ["path"],
            }),
        }
    }

    fn call(&self, args: &Value) -> Result<String, String> {
        let raw = args["path"].as_str().ok_or("missing 'path'")?;
        let path = confined_path(&self.workspace, raw)?;
        if !path.exists() {
            return Err(format!("no such file: {raw}"));
        }
        let window = args["energy_window"].as_u64().unwrap_or(5).clamp(1, 60);
        let worker = Self::worker_path();
        run_sandboxed(
            "python3",
            &[
                worker.to_str().ok_or("non-utf8 worker path")?,
                path.to_str().ok_or("non-utf8 path")?,
                &window.to_string(),
            ],
            Some(&self.workspace),
            &self.policy,
        )
    }
}

pub(crate) struct VideoCutTool {
    workspace: PathBuf,
    policy: SandboxPolicy,
}

impl VideoCutTool {
    pub(crate) fn in_dir(workspace: PathBuf) -> Self {
        let policy = ffmpeg_policy(&workspace);
        Self { workspace, policy }
    }
}

impl Tool for VideoCutTool {
    fn name(&self) -> &str {
        "video_cut"
    }

    fn def(&self) -> ToolDef {
        ToolDef {
            name: "video_cut".to_string(),
            description: "Render an edit decision list to a finished mp4. This tool renders \
                          exactly what you specify. Optional music bed is trimmed to the timeline \
                          with an audio fade-out tail. Mixed-res sources are letterboxed to \
                          width x height. ⠫⠙"
                .to_string(),
            params: serde_json::json!({
                "type": "object",
                "properties": {
                    "clips": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "path": { "type": "string" },
                                "in": { "type": "number", "description": "⠫⠙⠉" },
                                "out": { "type": "number", "description": "⠫⠙⠙" },
                            },
                            "required": ["path", "in", "out"],
                        },
                    },
                    "output": { "type": "string", "description": "⠫⠙⠑" },
                    "music": { "type": "string", "description": "⠫⠙⠋" },
                    "music_start": { "type": "number", "description": "⠫⠙⠛" },
                    "fade": { "type": "number", "description": "⠫⠙⠓" },
                    "audio_tail": { "type": "number", "description": "⠫⠙⠊" },
                    "width": { "type": "integer", "description": "⠫⠙⠚" },
                    "height": { "type": "integer", "description": "⠮⠓⠁" },
                    "fps": { "type": "integer", "description": "⠮⠓⠃" },
                },
                "required": ["clips", "output"],
            }),
        }
    }

    fn call(&self, args: &Value) -> Result<String, String> {
        let clips_v = args["clips"].as_array().ok_or("'clips' must be an array")?;
        let mut clips = Vec::with_capacity(clips_v.len());
        for (i, c) in clips_v.iter().enumerate() {
            let raw = c["path"]
                .as_str()
                .ok_or_else(|| format!("clip {i}: missing 'path'"))?;
            let path = confined_path(&self.workspace, raw)?;
            if !path.exists() {
                return Err(format!("clip {i}: no such file: {raw}"));
            }
            let tin = seconds(&c["in"], "in")?;
            let tout = seconds(&c["out"], "out")?;
            clips.push((path.to_str().ok_or("non-utf8 path")?.to_string(), tin, tout));
        }
        if clips.is_empty() {
            return Err("timeline needs at least one clip".to_string());
        }
        let out_raw = args["output"].as_str().ok_or("missing 'output'")?;
        let output = confined_path(&self.workspace, out_raw)?;
        if let Some(parent) = output.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("output dir: {e}"))?;
        }
        let fade = args["fade"].as_f64().unwrap_or(0.0);
        if !(0.0..=2.0).contains(&fade) {
            return Err("'fade' must be 0..=2.0 seconds".to_string());
        }
        let fps = args["fps"].as_u64().unwrap_or(24).clamp(1, 120) as u32;
        let tail = args["audio_tail"].as_f64().unwrap_or(1.0).clamp(0.0, 10.0);
        let music_start = args["music_start"].as_f64().unwrap_or(0.0).max(0.0);

        let music = match args["music"].as_str() {
            Some(raw) => {
                let p = confined_path(&self.workspace, raw)?;
                if !p.exists() {
                    return Err(format!("no such music file: {raw}"));
                }
                Some(p.to_str().ok_or("non-utf8 path")?.to_string())
            }
            None => None,
        };

        let (mut w, mut h) = (
            args["width"].as_u64().unwrap_or(0) as u32,
            args["height"].as_u64().unwrap_or(0) as u32,
        );
        if w == 0 || h == 0 {
            let probe = run_sandboxed(
                "ffprobe",
                &[
                    "-v",
                    "error",
                    "-select_streams",
                    "v:0",
                    "-show_entries",
                    "stream=width,height",
                    "-of",
                    "csv=p=0",
                    &clips[0].0,
                ],
                Some(&self.workspace),
                &self.policy,
            )?;
            let mut it = probe.trim().split(',');
            w = it.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
            h = it.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
            if w == 0 || h == 0 {
                return Err("could not determine output size; pass width/height".to_string());
            }
        }
        w &= !1;
        h &= !1;

        let filter = build_timeline_filter(
            &clips,
            fade,
            w,
            h,
            fps,
            music.as_deref().map(|_| ("music", tail)),
        )?;

        let mut argv: Vec<String> = vec!["-y".into(), "-v".into(), "error".into()];
        for (p, _, _) in &clips {
            argv.push("-i".into());
            argv.push(p.clone());
        }
        if let Some(m) = &music {
            argv.push("-ss".into());
            argv.push(format!("{music_start:.3}"));
            argv.push("-i".into());
            argv.push(m.clone());
        }
        argv.push("-filter_complex".into());
        argv.push(filter);
        argv.push("-map".into());
        argv.push("[vfinal]".into());
        if music.is_some() {
            argv.push("-map".into());
            argv.push("[aout]".into());
        }
        argv.extend([
            "-c:v".into(),
            "libx264".into(),
            "-crf".into(),
            "18".into(),
            "-preset".into(),
            "medium".into(),
        ]);
        if music.is_some() {
            argv.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "192k".into()]);
        }
        argv.push(output.to_str().ok_or("non-utf8 path")?.to_string());

        let refs: Vec<&str> = argv.iter().map(String::as_str).collect();
        let run = run_sandboxed("ffmpeg", &refs, Some(&self.workspace), &self.policy)?;
        let verify = run_sandboxed(
            "ffprobe",
            &[
                "-v",
                "error",
                "-show_entries",
                "format=duration",
                "-of",
                "csv=p=0",
                output.to_str().ok_or("non-utf8 path")?,
            ],
            Some(&self.workspace),
            &self.policy,
        )
        .unwrap_or_default();
        Ok(format!("rendered {out_raw} ({}s)\n{}", verify.trim(), run))
    }
}

pub(crate) struct VideoContactSheetTool {
    workspace: PathBuf,
    policy: SandboxPolicy,
}

impl VideoContactSheetTool {
    pub(crate) fn in_dir(workspace: PathBuf) -> Self {
        let policy = ffmpeg_policy(&workspace);
        Self { workspace, policy }
    }
}

impl Tool for VideoContactSheetTool {
    fn name(&self) -> &str {
        "video_contact_sheet"
    }

    fn def(&self) -> ToolDef {
        ToolDef {
            name: "video_contact_sheet".to_string(),
            description: "Extract a tiled grid of frames (with timestamps burned in) from a video \
                          for take review. ⠫⠑"
                .to_string(),
            params: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "⠫⠑⠃" },
                    "output": { "type": "string", "description": "⠫⠑⠉" },
                    "frames": { "type": "integer", "description": "⠫⠑⠙" },
                    "columns": { "type": "integer", "description": "⠫⠑⠑" },
                },
                "required": ["path", "output"],
            }),
        }
    }

    fn call(&self, args: &Value) -> Result<String, String> {
        let raw = args["path"].as_str().ok_or("missing 'path'")?;
        let path = confined_path(&self.workspace, raw)?;
        if !path.exists() {
            return Err(format!("no such file: {raw}"));
        }
        let out_raw = args["output"].as_str().ok_or("missing 'output'")?;
        let output = confined_path(&self.workspace, out_raw)?;
        if let Some(parent) = output.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("output dir: {e}"))?;
        }
        let frames = args["frames"].as_u64().unwrap_or(12).clamp(1, 64);
        let cols = args["columns"].as_u64().unwrap_or(4).clamp(1, 8);
        let rows = frames.div_ceil(cols);
        let probe = run_sandboxed(
            "ffprobe",
            &[
                "-v",
                "error",
                "-show_entries",
                "format=duration",
                "-of",
                "csv=p=0",
                path.to_str().ok_or("non-utf8 path")?,
            ],
            Some(&self.workspace),
            &self.policy,
        )
        .unwrap_or_default();
        let dur: f64 = probe.trim().parse().unwrap_or(0.0);
        if dur <= 0.0 {
            return Err(format!("could not probe duration of {raw}"));
        }
        let filter = format!(
            "fps={frames}/{dur:.3},\
             drawtext=text='%{{pts\\:hms}}':x=8:y=8:fontsize=20:fontcolor=white:box=1:boxcolor=black@0.6,\
             scale=320:-2,tile={cols}x{rows}"
        );
        let out = run_sandboxed(
            "ffmpeg",
            &[
                "-y",
                "-v",
                "error",
                "-i",
                path.to_str().ok_or("non-utf8 path")?,
                "-filter_complex",
                &filter,
                "-frames:v",
                "1",
                output.to_str().ok_or("non-utf8 path")?,
            ],
            Some(&self.workspace),
            &self.policy,
        )?;
        let _ = out;
        Ok(format!(
            "contact sheet written to {out_raw} — present() it for review"
        ))
    }
}

pub(crate) fn maybe_register_video_tools(
    r: &mut crate::agent::harness::ToolRegistry,
    workspace: PathBuf,
) {
    if crate::agent::harness::env_flag("ANGEL_VIDEO_TOOLS", true) {
        r.register(Box::new(VideoProbeTool::in_dir(workspace.clone())));
        r.register(Box::new(VideoBeatsTool::in_dir(workspace.clone())));
        r.register(Box::new(VideoCutTool::in_dir(workspace.clone())));
        r.register(Box::new(VideoContactSheetTool::in_dir(workspace.clone())));
        r.register(Box::new(VideoLookTool::in_run(workspace, r.vision_slot())));
    }
}

#[cfg(test)]
use crate::agent::tools::vision::even_frame_times;

pub(crate) struct VideoLookTool {
    backend: crate::agent::tools::vision::VisionSlot,
    workspace: PathBuf,
    policy: SandboxPolicy,
}

impl VideoLookTool {
    fn in_run(workspace: PathBuf, backend: crate::agent::tools::vision::VisionSlot) -> Self {
        let mut policy = SandboxPolicy::permissive();
        policy.writable_roots.push(workspace.clone());
        Self {
            workspace,
            policy,
            backend,
        }
    }
}

impl Tool for VideoLookTool {
    fn name(&self) -> &str {
        "video_look"
    }

    fn def(&self) -> ToolDef {
        let mut def = ToolDef {
            name: "video_look".to_string(),
            description: "Machine eyes for the edit suite: inspect frames from a video, an \
                          image (e.g. a contact sheet), or up to 8 images (paths). Image-capable \
                          drivers view frames directly in-thread by default; text-only drivers \
                          require an explicit ANGEL_VISION_URL/ANGEL_VISION_MODEL sidecar. ⠫⠋"
                .to_string(),
            params: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "⠫⠋⠃"
                    },
                    "paths": {
                        "type": "array",
                        "items": { "type": "string" }
                    },
                    "question": {
                        "type": "string",
                        "description": "⠫⠋⠉"
                    },
                    "frames": {
                        "type": "integer",
                        "description": "⠫⠋⠙"
                    },
                    "timestamps": {
                        "type": "array",
                        "items": { "type": "number" },
                        "description": "⠫⠋⠑"
                    }
                },
                "required": ["question"],
            }),
        };
        if crate::agent::tools::vision::vision_smartcell_enabled() {
            def.description.push_str(
                " S-tier native Rust SmartCell engine active: supports exact 0-indexed `frame_indices`, SIMD Lanczos3 `crop=[x,y,w,h]`, `mode='motion_scan'` (1-call pure-Rust H.264/MP4 motion+ROI scan+keyframe strip), `mode='diff'` (SSIMULACRA2 heatmap), `auto_zoom_roi`, `prune_noise`, and `raw_frames`."
            );
            let props = &mut def.params["properties"];
            props["frame_indices"] = serde_json::json!({
                "type": "array",
                "items": { "type": "integer", "minimum": 0 },
                "description": "Exact 0-indexed display-order video frames (pure Rust H.264/MP4)."
            });
            props["crop"] = serde_json::json!({
                "type": "array",
                "items": { "type": "number" },
                "minItems": 4,
                "maxItems": 4,
                "description": "Zoom ROI [x, y, w, h] in pixels or normalized 0..1 coordinates."
            });
            props["mode"] = serde_json::json!({
                "type": "string",
                "enum": ["auto", "smartcell", "pyramid", "movie", "game", "doc", "motion_scan", "track_zoom", "diff", "grid_probe", "tiles", "raw"],
                "description": "SmartCell inspection mode."
            });
            props["ruler"] = serde_json::json!({ "type": "boolean" });
            props["time_range"] = serde_json::json!({
                "type": "array",
                "items": { "type": "number", "minimum": 0 },
                "minItems": 2,
                "maxItems": 2,
                "description": "Optional [start_sec, end_sec] chapter/window for mode='movie' or mode='game'."
            });
            props["auto_zoom_roi"] = serde_json::json!({ "type": "boolean" });
            props["prune_noise"] = serde_json::json!({ "type": "boolean" });
            props["raw_frames"] = serde_json::json!({ "type": "boolean" });
            props["enhance"] = serde_json::json!({
                "type": "string",
                "enum": ["none", "sharpen", "contrast", "edges", "night"]
            });
            props["rolling_delta"] = serde_json::json!({ "type": "boolean" });
        }
        def
    }

    fn call(&self, args: &Value) -> Result<String, String> {
        let backend = self.backend.get();
        crate::agent::tools::vision::run_vision_look(
            &backend,
            &self.workspace,
            &self.policy,
            args,
            "video_look",
            6,
        )
    }
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/tools/video__tests.rs"]
mod tests;
