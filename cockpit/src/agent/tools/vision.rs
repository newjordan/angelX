//! Unified image and video inspection (`vision_look`, `video_look`, `/see`).
//!
//! Resolution order (strictly no silent cross-provider billing):
//! 1. Explicit `ANGEL_VISION_URL` + `ANGEL_VISION_MODEL` (+ optional `ANGEL_VISION_KEY`)
//!    sidecar VLM.
//! 2. The active in-hand driver itself whenever its route accepts image input.
//!    By default (`ANGEL_VISION_NATIVE`, default on), `vision_look` and `video_look`
//!    attach normalized images directly into the active turn's tool output (zero
//!    extra out-of-band API round-trip, prompt cache preserved). Setting
//!    `ANGEL_VISION_NATIVE=0` falls back to a tool-free single-shot call on the
//!    same driver.
//! 3. Opt-in Codex fallback ONLY when `ANGEL_VISION_CODEX_FALLBACK=1` is explicitly
//!    set. Kimi is never a fallback vision route for other drivers.
//!
//! When the active driver is text-only and an explicit sidecar is configured,
//! `/see` attachments are described before hop 1 so text-only models never
//! receive bare `image_url` parts.

use crate::agent::club::{ChatMsg, ChatRole, Club, ClubReply, HttpClub, Media, ToolDef};
use crate::agent::harness::{Tool, env_flag};
use crate::agent::sandbox::SandboxPolicy;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const MEDIA_DURATION_PROBE_TIMEOUT: Duration = Duration::from_secs(5);
static VISION_FRAME_CALL_SEQ: AtomicU64 = AtomicU64::new(0);
const NATIVE_MEDIA_PREFIX: &str = "\u{001e}ANGEL_VISION_NATIVE_MEDIA:";
static NATIVE_MEDIA_SEQ: AtomicU64 = AtomicU64::new(1);

fn native_media_stash()
-> &'static std::sync::Mutex<std::collections::HashMap<u64, Vec<Media>>> {
    static STASH: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<u64, Vec<Media>>>,
    > = std::sync::OnceLock::new();
    STASH.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

pub(crate) fn vision_native_enabled(backend: &VisionBackend) -> bool {
    backend.1 && env_flag("ANGEL_VISION_NATIVE", true) && !vision_sidecar_forced()
}

pub(crate) fn vision_codex_fallback_enabled() -> bool {
    env_flag("ANGEL_VISION_CODEX_FALLBACK", false)
}

fn load_vision_image(path: &Path) -> Result<Media, String> {
    use std::io::Read as _;
    const MAX_RAW_BYTES: usize = 20 * 1024 * 1024;
    const MAX_DIM: u32 = 1280;
    const REENCODE_BYTES: usize = 160 * 1024;
    let file = std::fs::File::open(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut raw = Vec::new();
    file.take(MAX_RAW_BYTES as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    if raw.is_empty() {
        return Err(format!("{} is empty", path.display()));
    }
    if raw.len() > MAX_RAW_BYTES {
        return Err(format!("{} exceeds the 20 MiB image limit", path.display()));
    }
    if let Ok(img) = image::load_from_memory(&raw) {
        let (w, h) = (img.width(), img.height());
        if w > MAX_DIM || h > MAX_DIM || raw.len() > REENCODE_BYTES {
            let fitted = if w > MAX_DIM || h > MAX_DIM {
                img.resize(MAX_DIM, MAX_DIM, image::imageops::FilterType::Triangle)
            } else {
                img
            };
            let rgb = fitted.to_rgb8();
            let mut buf = Vec::new();
            if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 85)
                .encode_image(&rgb)
                .is_ok()
                && !buf.is_empty()
                && (buf.len() < raw.len() || w > MAX_DIM || h > MAX_DIM)
            {
                return Media::image_from_bytes(&buf, &path.display().to_string());
            }
        }
    }
    Media::image_from_bytes(&raw, &path.display().to_string())
}

fn stash_native_tool_media(media: Vec<Media>) -> u64 {
    let token = NATIVE_MEDIA_SEQ.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut map) = native_media_stash().lock() {
        map.insert(token, media);
    }
    token
}

pub(crate) fn take_native_tool_media(content: String) -> (String, Vec<Media>) {
    let Some(rest) = content.strip_prefix(NATIVE_MEDIA_PREFIX) else {
        return (content, Vec::new());
    };
    let Some((tok_str, body)) = rest.split_once('\n') else {
        return (content, Vec::new());
    };
    let Ok(token) = tok_str.trim().parse::<u64>() else {
        return (content, Vec::new());
    };
    let media = native_media_stash()
        .lock()
        .ok()
        .and_then(|mut map| map.remove(&token))
        .unwrap_or_default();
    (body.to_string(), media)
}

#[derive(Clone)]
pub(crate) struct VisionBackend(pub Result<Arc<dyn Club>, String>, pub(crate) bool);

/// Shared mutable handle so vision/video tools dynamically track the active
/// driver across interactive `/model` or `Tab` switches without rebuilding the
/// entire `ToolRegistry`.
#[derive(Clone)]
pub(crate) struct VisionSlot(Arc<std::sync::RwLock<VisionBackend>>);

impl VisionSlot {
    pub(crate) fn new(backend: VisionBackend) -> Self {
        Self(Arc::new(std::sync::RwLock::new(backend)))
    }

    pub(crate) fn get(&self) -> VisionBackend {
        self.0
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub(crate) fn set(&self, backend: VisionBackend) {
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = backend;
    }
}

impl VisionBackend {
    pub(crate) fn new(run: Option<&crate::agent::codex_startup::CodexStartup>) -> Self {
        Self::for_driver(run, None)
    }

    pub(crate) fn for_driver(
        run: Option<&crate::agent::codex_startup::CodexStartup>,
        in_hand: Option<&Arc<dyn Club>>,
    ) -> Self {
        let (club, native_in_hand) = resolve_vision_club_in(run, in_hand);
        Self(club, native_in_hand)
    }
    pub(crate) fn configured(&self) -> bool {
        self.0.is_ok()
    }
}

fn resolve_vision_club_in(
    run: Option<&crate::agent::codex_startup::CodexStartup>,
    in_hand: Option<&Arc<dyn Club>>,
) -> (Result<Arc<dyn Club>, String>, bool) {
    if let (Some(url), Some(model)) = (
        std::env::var("ANGEL_VISION_URL")
            .ok()
            .filter(|v| !v.trim().is_empty()),
        std::env::var("ANGEL_VISION_MODEL")
            .ok()
            .filter(|v| !v.trim().is_empty()),
    ) {
        let key = std::env::var("ANGEL_VISION_KEY")
            .ok()
            .filter(|v| !v.trim().is_empty());
        return (Ok(Arc::new(HttpClub::new("vision", url, model, key))), false);
    }
    if let Some(club) = in_hand.filter(|club| club_can_read_images(club.as_ref())) {
        return (Ok(Arc::clone(club)), true);
    }
    if !vision_codex_fallback_enabled() {
        let driver = in_hand
            .map(|club| format!(" for text-only driver '{}'", club.label()))
            .unwrap_or_default();
        return (
            Err(format!(
                "no vision backend configured{driver}: set ANGEL_VISION_URL + ANGEL_VISION_MODEL (or ANGEL_VISION_CODEX_FALLBACK=1)"
            )),
            false,
        );
    }
    let club = run
        .ok_or_else(|| "no vision backend configured: no run Codex context".to_string())
        .and_then(|r| {
            r.vision_club()
                .map_err(|e| format!("no vision backend configured ({e})"))
        });
    (club, false)
}

fn vision_sidecar_enabled_in(backend: &VisionBackend) -> bool {
    env_flag("ANGEL_VISION_SIDECAR", true) && backend.configured()
}

pub(crate) fn club_is_text_only_for_vision(club: &dyn Club) -> bool {
    let meta = club.route_metadata();
    if !meta.input_modalities.is_empty() {
        return !meta
            .input_modalities
            .iter()
            .any(|m| m.eq_ignore_ascii_case("image"));
    }
    let label = club.label().to_ascii_lowercase();
    let model = club
        .model_identity()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let hay = format!("{label} {model}");
    if vision_capable_name(&hay) {
        return false;
    }
    text_only_name(&hay)
}

pub(crate) fn club_can_read_images(club: &dyn Club) -> bool {
    let meta = club.route_metadata();
    if !meta.input_modalities.is_empty() {
        return meta
            .input_modalities
            .iter()
            .any(|m| m.eq_ignore_ascii_case("image"));
    }
    let label = club.label().to_ascii_lowercase();
    let model = club
        .model_identity()
        .unwrap_or_default()
        .to_ascii_lowercase();
    vision_capable_name(&format!("{label} {model}"))
}

fn has_model_token(hay: &str, token: &str) -> bool {
    hay.split(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | ':' | ','))
        .any(|part| {
            part == token
                || part
                    .strip_prefix(token)
                    .is_some_and(|rest| rest.starts_with('-') || rest.starts_with('.'))
        })
}

fn vision_capable_name(hay: &str) -> bool {
    [
        "vision",
        "-vl",
        "vl-",
        "vlava",
        "llava",
        "gemma-3",
        "gemma3",
        "gemma-4",
        "gemma4",
        "gpt-4o",
        "gpt-4.1",
        "gpt-5",
        "gpt-6",
        "claude-3",
        "claude-4",
        "claude-5",
        "claude-opus",
        "claude-sonnet",
        "claude-haiku",
        "claude-fable",
        "gemini",
        "grok-4",
        "pixtral",
        "qwen2.5-vl",
        "qwen2-vl",
        "qwen3-vl",
        "qwen-vl",
        "kimi-k3",
        "muse-spark",
        "muse-wonder",
    ]
    .iter()
    .any(|needle| hay.contains(needle))
        || has_model_token(hay, "qwen4")
        || has_model_token(hay, "o3")
        || has_model_token(hay, "o4")
        || has_model_token(hay, "k3")
}

fn text_only_name(hay: &str) -> bool {
    [
        "deepseek-v4-flash",
        "deepseek-v4-pro",
        "deepseek-chat",
        "deepseek-reasoner",
        "longcat",
        "ling-",
        "ring-",
        "gpt-oss",
        "nemotron",
    ]
    .iter()
    .any(|needle| hay.contains(needle))
}

pub(crate) fn vision_sidecar_forced() -> bool {
    matches!(
        std::env::var("ANGEL_VISION_SIDECAR")
            .ok()
            .as_deref()
            .map(str::trim)
            .map(|v| v.to_ascii_lowercase()),
        Some(v) if v == "force" || v == "always"
    )
}

pub(crate) fn should_apply_vision_sidecar_in(
    backend: &VisionBackend,
    club: &dyn Club,
    msg: &ChatMsg,
) -> bool {
    if !vision_sidecar_enabled_in(backend) && !vision_sidecar_forced() {
        return false;
    }
    if !backend.configured() {
        return false;
    }
    let has_image = msg
        .attachments
        .iter()
        .any(|m| matches!(m, Media::Image { .. }));
    if !has_image {
        return false;
    }
    if vision_sidecar_forced() {
        return true;
    }
    club_is_text_only_for_vision(club)
}

pub(crate) fn describe_media_in(
    backend: &VisionBackend,
    media: Vec<Media>,
    question: &str,
) -> Result<(String, String), String> {
    #[cfg(test)]
    DESCRIBE_MEDIA_CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if media.is_empty() {
        return Err("no media to describe".to_string());
    }
    let question = question.trim();
    if question.is_empty() {
        return Err("question cannot be empty".to_string());
    }
    let club = vision_describe_club(backend)?;
    let msg = ChatMsg::user_with_media(question, media);
    let reply = club
        .chat(&[msg], &[])
        .map_err(|e| format!("vision sidecar ({}): {e}", club.label()))?;
    let text = match reply {
        ClubReply::Text(t) => t,
        ClubReply::Calls(_) => {
            "vision club answered with tool calls (unsupported for sidecar)".to_string()
        }
    };
    Ok((club.label().to_string(), text.trim().to_string()))
}

fn vision_describe_club(backend: &VisionBackend) -> Result<Arc<dyn Club>, String> {
    #[cfg(test)]
    {
        if let Some(club) = test_vision_club_slot()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Ok(club);
        }
    }
    backend.0.clone()
}

pub(crate) fn image_cli(mut args: impl Iterator<Item = std::ffi::OsString>) -> std::io::Result<()> {
    let invalid = |message| std::io::Error::new(std::io::ErrorKind::InvalidInput, message);
    let usage = "usage: angel --look-image IMAGE QUESTION";
    let path = args.next().ok_or_else(|| invalid(usage))?;
    let question = args
        .next()
        .ok_or_else(|| invalid(usage))?
        .into_string()
        .map_err(|_| invalid("question must be UTF-8"))?;
    if args.next().is_some() || question.trim().is_empty() {
        return Err(invalid(usage));
    }
    let media = Media::image_from_path(Path::new(&path))
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidInput, error))?;
    let (backend, description) = describe_media_in(
        &VisionBackend::new(Some(&crate::agent::codex_startup::CodexStartup::load())),
        vec![media],
        &question,
    )
    .map_err(std::io::Error::other)?;
    println!("[vision_look via {backend} · 1 image]\n{description}");
    Ok(())
}

pub(crate) fn sidecar_question(operator: &str) -> String {
    use crate::agent::harness::book::{d3_roles::pages, d456_knowledge::VISION};
    if operator.is_empty() {
        pages(VISION, [1, 2])
    } else {
        format!(
            "{}\n{operator}\n\n{}",
            pages(VISION, [3]),
            pages(VISION, [4])
        )
    }
}

pub(crate) fn sidecar_body(backend: &str, n: usize, description: &str, operator: &str) -> String {
    use crate::agent::harness::book::{d3_roles::pages, d456_knowledge::VISION};
    let mut body = format!("{} {backend} · {n}\n{description}", pages(VISION, [5]));
    if !operator.is_empty() {
        body.push_str(&format!("\n\n{} ", pages(VISION, [7])));
        body.push_str(operator);
    }
    body
}

fn apply_vision_sidecar_in(
    backend: &VisionBackend,
    club: &dyn Club,
    msg: &mut ChatMsg,
) -> Result<Option<String>, String> {
    if !should_apply_vision_sidecar_in(backend, club, msg) {
        return Ok(None);
    }
    let images: Vec<Media> = msg
        .attachments
        .iter()
        .filter(|m| matches!(m, Media::Image { .. }))
        .cloned()
        .collect();
    if images.is_empty() {
        return Ok(None);
    }
    let n = images.len();
    let question = sidecar_question(msg.content.trim());
    let (backend, description) = describe_media_in(backend, images, &question)?;
    let body = sidecar_body(&backend, n, &description, msg.content.trim());
    let remaining: Vec<Media> = msg
        .attachments
        .iter()
        .filter(|m| !matches!(m, Media::Image { .. }))
        .cloned()
        .collect();
    msg.content = body.into();
    msg.attachments = remaining.into();
    Ok(Some(format!(
        "vision sidecar via {backend}: described {n} image(s) for text-only {}",
        club.label()
    )))
}

pub(crate) fn drop_images_if_text_only(club: &dyn Club, msg: &mut ChatMsg) {
    if !club_is_text_only_for_vision(club) {
        return;
    }
    if !msg
        .attachments
        .iter()
        .any(|media| matches!(media, Media::Image { .. }))
    {
        return;
    }
    let remaining: Vec<Media> = msg
        .attachments
        .iter()
        .filter(|media| !matches!(media, Media::Image { .. }))
        .cloned()
        .collect();
    let note = format!(
        "{}\n\n{}",
        msg.content.trim(),
        crate::agent::harness::book::d3_roles::pages(
            crate::agent::harness::book::d456_knowledge::VISION,
            [6]
        )
    );
    msg.content = note.into();
    msg.attachments = remaining.into();
}

pub(crate) fn fold_vision_sidecar_into_convo_in(
    backend: &VisionBackend,
    club: &dyn Club,
    convo: &mut [ChatMsg],
) -> Vec<String> {
    let mut notices = Vec::new();
    for msg in convo.iter_mut() {
        if msg.role != ChatRole::User {
            continue;
        }
        match apply_vision_sidecar_in(backend, club, msg) {
            Ok(Some(notice)) => notices.push(notice),
            Ok(None) => {}
            Err(error) => {
                notices.push(format!("vision sidecar failed: {error}"));
                drop_images_if_text_only(club, msg);
            }
        }
    }
    notices
}

pub(crate) fn vision_sidecar_prompt_hint_in(
    backend: &VisionBackend,
    club: &dyn Club,
) -> Option<String> {
    if !backend.configured() {
        return None;
    }
    if !club_is_text_only_for_vision(club) && !vision_sidecar_forced() {
        return None;
    }
    Some(crate::agent::harness::book::n_environment::VISION.cells())
}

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
    if !crate::platform::yolo::enabled() && !norm.starts_with(workspace) {
        return Err(format!("path {raw} escapes the workspace"));
    }
    Ok(norm)
}

pub(super) fn even_frame_times(dur: f64, n: usize) -> Option<Vec<f64>> {
    if dur <= 0.5 || n == 0 {
        return None;
    }
    let span = (dur - 0.5).max(0.1);
    Some(
        (0..n)
            .map(|i| 0.25 + span * (i as f64 + 0.5) / n as f64)
            .collect(),
    )
}

pub(super) fn probe_duration(path: &Path) -> Option<f64> {
    probe_duration_with_timeout(path, MEDIA_DURATION_PROBE_TIMEOUT)
}

fn probe_duration_with_timeout(path: &Path, timeout: Duration) -> Option<f64> {
    let path_s = path.to_str()?;
    let mut cmd = std::process::Command::new("ffprobe");
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "format=duration",
        "-of",
        "csv=p=0",
        path_s,
    ]);
    match probe_duration_command_detailed(cmd, timeout) {
        ProbeOutcome::Duration(d) => Some(d),
        ProbeOutcome::TimedOut => None,
        ProbeOutcome::Unavailable => {
            // Fallback for containers with OpenCV (python3 + cv2) but without ffprobe.
            let mut py = std::process::Command::new("python3");
            py.args([
                "-c",
                "import sys, cv2\n\
                 cap = cv2.VideoCapture(sys.argv[1])\n\
                 fps = cap.get(cv2.CAP_PROP_FPS) or 0.0\n\
                 cnt = cap.get(cv2.CAP_PROP_FRAME_COUNT) or 0.0\n\
                 cap.release()\n\
                 assert fps > 0 and cnt > 0\n\
                 print(f'{cnt / fps:.6f}')",
                path_s,
            ]);
            probe_duration_command_with_timeout(py, timeout)
        }
    }
}

enum ProbeOutcome {
    Duration(f64),
    TimedOut,
    Unavailable,
}

fn probe_duration_command_detailed(
    cmd: std::process::Command,
    timeout: Duration,
) -> ProbeOutcome {
    let Ok(capture) = crate::agent::harness::output_timed_fixed_captured(cmd, timeout) else {
        return ProbeOutcome::Unavailable;
    };
    if capture.timed_out || capture.cancelled {
        return ProbeOutcome::TimedOut;
    }
    if !capture.output_complete() || !capture.output.status.success() {
        return ProbeOutcome::Unavailable;
    }
    match String::from_utf8_lossy(&capture.output.stdout)
        .trim()
        .parse::<f64>()
    {
        Ok(d) if d.is_finite() && d > 0.0 => ProbeOutcome::Duration(d),
        _ => ProbeOutcome::Unavailable,
    }
}

fn probe_duration_command_with_timeout(
    cmd: std::process::Command,
    timeout: Duration,
) -> Option<f64> {
    match probe_duration_command_detailed(cmd, timeout) {
        ProbeOutcome::Duration(d) => Some(d),
        ProbeOutcome::TimedOut | ProbeOutcome::Unavailable => None,
    }
}

fn extract_video_frame_cv2(
    path_s: &str,
    t: f64,
    out_s: &str,
    workspace: &Path,
    policy: &SandboxPolicy,
) -> Result<(), String> {
    crate::agent::harness::run_sandboxed(
        "python3",
        &[
            "-c",
            "import sys, cv2\n\
             cap = cv2.VideoCapture(sys.argv[1])\n\
             cap.set(cv2.CAP_PROP_POS_MSEC, float(sys.argv[2]) * 1000.0)\n\
             ok, frame = cap.read()\n\
             cap.release()\n\
             assert ok and frame is not None and cv2.imwrite(sys.argv[3], frame)",
            path_s,
            &format!("{t:.3}"),
            out_s,
        ],
        Some(workspace),
        policy,
    )
    .map(|_| ())
}

pub(crate) fn run_vision_look(
    backend: &VisionBackend,
    workspace: &Path,
    policy: &SandboxPolicy,
    args: &Value,
    tool_name: &str,
    default_video_frames: u64,
) -> Result<String, String> {
    let question = args["question"]
        .as_str()
        .ok_or("missing 'question'")?
        .trim();
    if question.is_empty() {
        return Err("'question' cannot be empty".to_string());
    }

    if !backend.configured() {
        return Err(match &backend.0 {
            Err(error) => format!("{tool_name}: {error}"),
            Ok(_) => unreachable!(),
        });
    }

    let mut media = Vec::new();
    if let Some(arr) = args["paths"].as_array() {
        if arr.is_empty() {
            return Err("'paths' must not be empty".to_string());
        }
        if arr.len() > 8 {
            return Err("at most 8 images per look (context budget)".to_string());
        }
        for entry in arr {
            let raw = entry
                .as_str()
                .ok_or("each item in 'paths' must be a string path")?;
            let path = confined_path(workspace, raw)?;
            if !path.exists() {
                return Err(format!("no such file: {raw}"));
            }
            media.push(load_vision_image(&path)?);
        }
    } else {
        let raw = args["path"].as_str().ok_or("missing 'path'")?;
        let path = confined_path(workspace, raw)?;
        if !path.exists() {
            return Err(format!("no such file: {raw}"));
        }

        let is_image = matches!(
            path.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .as_deref(),
            Some("png") | Some("jpg") | Some("jpeg") | Some("gif") | Some("webp")
        );

        if is_image {
            media.push(load_vision_image(&path)?);
        } else {
            let times: Vec<f64> = if let Some(arr) = args["timestamps"].as_array() {
                arr.iter().filter_map(|v| v.as_f64()).collect()
            } else {
                let n = args["frames"]
                    .as_u64()
                    .unwrap_or(default_video_frames)
                    .clamp(1, 8) as usize;
                let dur = probe_duration(&path).unwrap_or(0.0);
                even_frame_times(dur, n).ok_or_else(|| {
                    format!("could not determine duration of {raw}; pass explicit timestamps")
                })?
            };
            if times.is_empty() {
                return Err("no frames requested (empty timestamps)".to_string());
            }
            if times.len() > 8 {
                return Err("at most 8 frames per look (context budget)".to_string());
            }
            let path_s = path.to_str().ok_or("non-utf8 path")?;
            let call_seq = VISION_FRAME_CALL_SEQ.fetch_add(1, Ordering::Relaxed);
            for (i, t) in times.iter().enumerate() {
                let out = workspace.join(format!(
                    ".angel-vision-frame-{call_seq}-{i}-{}.jpg",
                    std::process::id()
                ));
                let out_s = out.to_str().ok_or("non-utf8 path")?;
                let ffmpeg_res = crate::agent::harness::run_sandboxed(
                    "ffmpeg",
                    &[
                        "-y",
                        "-v",
                        "error",
                        "-ss",
                        &format!("{t:.3}"),
                        "-i",
                        path_s,
                        "-frames:v",
                        "1",
                        "-q:v",
                        "3",
                        out_s,
                    ],
                    Some(workspace),
                    policy,
                );
                if ffmpeg_res.is_err() || !out.exists() {
                    extract_video_frame_cv2(path_s, *t, out_s, workspace, policy).map_err(
                        |cv_err| match ffmpeg_res {
                            Err(ff_err) => {
                                format!(
                                    "ffmpeg failed ({ff_err}) and cv2 fallback failed ({cv_err})"
                                )
                            }
                            Ok(_) => format!(
                                "ffmpeg produced no frame at {t:.3}s and cv2 fallback failed ({cv_err})"
                            ),
                        },
                    )?;
                }
                let img = load_vision_image(&out);
                let _ = std::fs::remove_file(&out);
                media.push(img?);
            }
        }
    }

    let n = media.len();
    if vision_native_enabled(backend) {
        let token = stash_native_tool_media(media);
        return Ok(format!(
            "{NATIVE_MEDIA_PREFIX}{token}\n[{tool_name} · {n} image(s) attached natively]\nQuestion: {question}"
        ));
    }
    let (label, text) = describe_media_in(backend, media, question)?;
    Ok(format!("[{tool_name} via {label} · {n} frame(s)]\n{text}"))
}

pub(crate) struct VisionLookTool {
    backend: VisionSlot,
    workspace: PathBuf,
    policy: SandboxPolicy,
}

impl VisionLookTool {
    fn in_run(workspace: PathBuf, backend: VisionSlot) -> Self {
        let mut policy = SandboxPolicy::permissive();
        policy.writable_roots.push(workspace.clone());
        Self {
            workspace,
            policy,
            backend,
        }
    }
}

impl Tool for VisionLookTool {
    fn name(&self) -> &str {
        "vision_look"
    }

    fn def(&self) -> ToolDef {
        ToolDef {
            name: "vision_look".to_string(),
            description: "Inspect one image (path), up to 8 images (paths), or sampled frames \
                          from a video. Image-capable drivers view the pixels directly in-thread \
                          by default (ANGEL_VISION_NATIVE=0 or ANGEL_VISION_URL/ANGEL_VISION_MODEL \
                          uses a text description instead). ⠫⠛"
                .to_string(),
            params: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "⠫⠛⠃" },
                    "paths": { "type": "array", "items": { "type": "string" } },
                    "question": { "type": "string", "description": "⠫⠛⠉" },
                    "frames": { "type": "integer", "description": "⠫⠛⠙" },
                    "timestamps": {
                        "type": "array",
                        "items": { "type": "number" },
                        "description": "⠫⠛⠑"
                    }
                },
                "required": ["question"]
            }),
        }
    }

    fn call(&self, args: &Value) -> Result<String, String> {
        let backend = self.backend.get();
        run_vision_look(&backend, &self.workspace, &self.policy, args, "vision_look", 4)
    }
}

pub(crate) fn maybe_register_vision_tools(
    r: &mut crate::agent::harness::ToolRegistry,
    workspace: PathBuf,
) {
    if !env_flag("ANGEL_VISION_TOOLS", true) {
        return;
    }
    if !r.vision.configured() && !r.roster_has_vision_capable_club() {
        return;
    }
    r.register(Box::new(VisionLookTool::in_run(
        workspace,
        r.vision_slot(),
    )));
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/tools/vision_catalog_compat.rs"]
mod catalog_compat;
#[cfg(test)]
use catalog_compat::*;

#[cfg(test)]
static DESCRIBE_MEDIA_CALLS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
fn test_vision_club_slot() -> &'static std::sync::Mutex<Option<Arc<dyn Club>>> {
    static SLOT: std::sync::OnceLock<std::sync::Mutex<Option<Arc<dyn Club>>>> =
        std::sync::OnceLock::new();
    SLOT.get_or_init(|| std::sync::Mutex::new(None))
}

#[cfg(test)]
struct LabelOnlyClub {
    label: &'static str,
    modalities: Vec<String>,
}

#[cfg(test)]
impl Club for LabelOnlyClub {
    fn respond(&self, _prompt: &str) -> Result<String, String> {
        Ok(String::new())
    }
    fn label(&self) -> &str {
        self.label
    }
    fn route_metadata(&self) -> crate::agent::club::RouteMetadata {
        crate::agent::club::RouteMetadata {
            input_modalities: self.modalities.clone(),
            ..Default::default()
        }
    }
    fn chat(&self, _messages: &[ChatMsg], _tools: &[ToolDef]) -> Result<ClubReply, String> {
        Ok(ClubReply::Text(String::new()))
    }
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/tools/vision__tests.rs"]
mod tests;
