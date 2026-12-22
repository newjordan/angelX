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

pub(crate) mod analyze;
pub(crate) mod audio;
pub(crate) mod codec;
pub(crate) mod doc;
pub(crate) mod game;
pub(crate) mod movie;
pub(crate) mod sheet;
pub(crate) mod smartcell;
pub(crate) mod video_decode;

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

fn native_media_stash() -> &'static std::sync::Mutex<std::collections::HashMap<u64, Vec<Media>>> {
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

pub(crate) fn vision_smartcell_enabled() -> bool {
    env_flag("ANGEL_VISION_SMARTCELL", true)
}

fn parse_crop_arg(args: &Value) -> Result<Option<codec::CropRect>, String> {
    let Some(val) = args.get("crop") else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    let arr = val
        .as_array()
        .ok_or("'crop' must be an array [x, y, w, h] of 4 numbers")?;
    if arr.len() != 4 {
        return Err("'crop' must have exactly 4 numbers [x, y, w, h]".to_string());
    }
    let nums: Vec<f64> = arr
        .iter()
        .map(|v| {
            v.as_f64()
                .filter(|f| f.is_finite())
                .ok_or("'crop' values must be finite numbers")
        })
        .collect::<Result<_, _>>()?;
    if nums[2] <= 0.0 || nums[3] <= 0.0 {
        return Err("'crop' width and height must be positive".to_string());
    }
    Ok(Some(codec::CropRect {
        x: nums[0],
        y: nums[1],
        w: nums[2],
        h: nums[3],
    }))
}

fn parse_time_range_arg(args: &Value) -> Result<Option<(f64, f64)>, String> {
    let Some(val) = args.get("time_range") else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    let arr = val
        .as_array()
        .ok_or("'time_range' must be an array [start_sec, end_sec]")?;
    if arr.len() != 2 {
        return Err("'time_range' must have exactly 2 numbers [start_sec, end_sec]".to_string());
    }
    let s = arr[0]
        .as_f64()
        .filter(|f| f.is_finite() && *f >= 0.0)
        .ok_or("'time_range[0]' must be a nonnegative number")?;
    let e = arr[1]
        .as_f64()
        .filter(|f| f.is_finite() && *f > s)
        .ok_or("'time_range[1]' must be greater than start_sec")?;
    Ok(Some((s, e)))
}

fn load_vision_image_rgb(path: &Path) -> Result<(image::RgbImage, Vec<u8>, bool), String> {
    use std::io::Read as _;
    const MAX_RAW_BYTES: usize = 20 * 1024 * 1024;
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
    let (rgb, transformed) = codec::decode_to_rgb_with_meta(&raw)?;
    Ok((rgb, raw, transformed))
}

fn encode_single_vision_image(
    rgb: &image::RgbImage,
    label: &str,
    analysis: &analyze::ImageAnalysis,
    raw_fallback: Option<&[u8]>,
) -> Result<(Media, usize, Option<f64>, Option<String>), String> {
    // Preserve extra resolution (1568 = 56*28 exact ViT tile boundary) for dense text/UI/boards
    // so tiny monospace code characters & board pieces stay 100% razor-sharp!
    let max_dim: u32 = if analysis.is_synthetic { 1568 } else { 1280 };
    const REENCODE_BYTES: usize = 160 * 1024;
    let (w, h) = (rgb.width(), rgb.height());
    let mut upscale_note = None;
    let fitted = if w > max_dim || h > max_dim {
        codec::fit_rgb(rgb, max_dim)
    } else if let Some((up, factor)) = codec::upscale_tiny_rgb(rgb, 224) {
        let note = if factor > 0 {
            format!(
                "upscaled {factor}x ({w}x{h}->{}x{}) for crisp VLM patch reading",
                up.width(),
                up.height()
            )
        } else {
            format!(
                "upscaled ({w}x{h}->{}x{}) for crisp VLM patch reading",
                up.width(),
                up.height()
            )
        };
        upscale_note = Some(note);
        up
    } else {
        rgb.clone()
    };
    let profile = if analysis.is_synthetic {
        codec::EncodeProfile::SharpSynthetic
    } else {
        codec::EncodeProfile::HighDetailPhoto
    };
    if let Ok(enc) = codec::encode_smart(&fitted, profile) {
        let sz = enc.bytes.len();
        let ssim2 = enc.ssim2;
        let prefer_raw = upscale_note.is_none()
            && raw_fallback.is_some_and(|raw| {
                w <= max_dim && h <= max_dim && raw.len() <= REENCODE_BYTES && raw.len() <= sz
            });
        if !prefer_raw {
            return Ok((enc.into_media(label)?, sz, ssim2, upscale_note));
        }
    }
    if upscale_note.is_none()
        && let Some(raw) = raw_fallback
    {
        return Ok((
            Media::image_from_bytes(raw, label)?,
            raw.len(),
            Some(100.0),
            None,
        ));
    }
    let enc = codec::encode_smart(&fitted, profile)?;
    let sz = enc.bytes.len();
    let ssim2 = enc.ssim2;
    Ok((enc.into_media(label)?, sz, ssim2, upscale_note))
}

fn load_vision_image(path: &Path) -> Result<Media, String> {
    let (rgb, raw, transformed) = load_vision_image_rgb(path)?;
    let analysis = analyze::analyze_image(&rgb);
    let raw_opt = (!transformed).then_some(raw.as_slice());
    let (media, _, _, _) =
        encode_single_vision_image(&rgb, &path.display().to_string(), &analysis, raw_opt)?;
    Ok(media)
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
        self.0.read().unwrap_or_else(|e| e.into_inner()).clone()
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
        return (
            Ok(Arc::new(HttpClub::new("vision", url, model, key))),
            false,
        );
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
        "glm-5.3-flash",
        "deepseek-v4.1-flash",
        "deepseek-flash",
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
    if let Ok(meta) = video_decode::probe_mp4_meta(path)
        && meta.duration_secs.is_finite()
        && meta.duration_secs > 0.0
    {
        return Some(meta.duration_secs);
    }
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

fn probe_duration_command_detailed(cmd: std::process::Command, timeout: Duration) -> ProbeOutcome {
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

    let native_attach = vision_native_enabled(backend);
    let smartcell_on = vision_smartcell_enabled();
    let raw_frames = args["raw_frames"].as_bool().unwrap_or(false);
    let mode = args["mode"]
        .as_str()
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| {
            if raw_frames {
                "raw".into()
            } else {
                "auto".into()
            }
        });
    let crop = parse_crop_arg(args)?;
    let time_range = parse_time_range_arg(args)?;
    let enhance = codec::EnhanceMode::parse(args["enhance"].as_str());
    let auto_zoom_roi = args["auto_zoom_roi"].as_bool().unwrap_or(false);
    let prune_noise = args["prune_noise"].as_bool().unwrap_or(true);
    let rolling_delta = args["rolling_delta"].as_bool().unwrap_or(false);
    let ruler = args["ruler"].as_bool().unwrap_or(false);

    let mut media = Vec::new();
    let mut sampling = String::new();
    let mut pretag_notes: Vec<String> = Vec::new();
    let mut smartcell_receipt: Option<String> = None;

    if let Some(arr) = args["paths"].as_array() {
        if arr.is_empty() {
            return Err("'paths' must not be empty".to_string());
        }
        let max_paths = if smartcell_on && !raw_frames { 32 } else { 8 };
        if arr.len() > max_paths {
            return Err(format!(
                "at most {max_paths} images per look (context budget)"
            ));
        }
        let mut loaded_cells: Vec<(String, image::RgbImage, Vec<u8>, bool)> =
            Vec::with_capacity(arr.len());
        for entry in arr {
            let raw_path = entry
                .as_str()
                .ok_or("each item in 'paths' must be a string path")?;
            let path = confined_path(workspace, raw_path)?;
            if !path.exists() {
                return Err(format!("no such file: {raw_path}"));
            }
            let (mut rgb, raw_bytes, transformed) = load_vision_image_rgb(&path)?;
            let mut label = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(raw_path)
                .to_string();
            if let Some(c) = crop
                && let Some((cropped, (cx, cy, cw, ch))) =
                    codec::crop_and_zoom_rgb(&rgb, c, 320, 1280)
            {
                rgb = cropped;
                label = format!("{label}[{cx},{cy},{cw}x{ch}]");
            }
            if enhance != codec::EnhanceMode::None {
                rgb = codec::enhance_rgb(&rgb, enhance);
            }
            loaded_cells.push((label, rgb, raw_bytes, transformed));
        }

        if mode == "diff" && loaded_cells.len() >= 2 {
            let (diff_media, receipt) = smartcell::build_diff_smartcell(
                &loaded_cells[0].0,
                &loaded_cells[0].1,
                &loaded_cells[1].0,
                &loaded_cells[1].1,
            )?;
            media.push(diff_media);
            smartcell_receipt = Some(receipt);
        } else if rolling_delta && smartcell_on && !raw_frames {
            // Rolling linked-cell delta mode across a multi-image `paths` batch:
            // skips identical previously-seen cells (0 tokens) and emits compact ROI-zoom + delta cards
            // for localized edits against earlier linked cells!
            let mut notes = Vec::new();
            let mut fresh_inputs = Vec::new();
            for (label, rgb, _, _) in loaded_cells {
                let analysis = analyze::analyze_image(&rgb);
                let line = analysis.format_line();
                match smartcell::check_or_register_linked_cell(
                    &label,
                    &rgb,
                    &line,
                    native_attach && crop.is_none(),
                ) {
                    smartcell::LinkedMatch::Identical {
                        cell_id,
                        cached_tags,
                        ssim2,
                    } => {
                        notes.push(format!(
                            "  {label}: [SmartCell linked identical to {cell_id} (SSIM2={ssim2:.1}, 99% conf — skipped, 0 tokens)] {cached_tags}"
                        ));
                    }
                    smartcell::LinkedMatch::LocalizedDelta {
                        cell_id,
                        parent_id,
                        ssim2,
                        l1_mad,
                        changed_roi,
                        velocity,
                        parent_thumb,
                    } => {
                        let (dm, dr) = smartcell::build_rolling_delta_card(
                            &cell_id,
                            &parent_id,
                            &rgb,
                            &parent_thumb,
                            changed_roi,
                            ssim2,
                            l1_mad,
                        )?;
                        let vel_s = velocity
                            .map_or_else(String::new, |(vx, vy)| format!(" vel=({vx:+},{vy:+})"));
                        media.push(dm);
                        notes.push(format!("  {label}: {dr}{vel_s}"));
                    }
                    smartcell::LinkedMatch::Fresh { cell_id } => {
                        fresh_inputs.push(smartcell::SmartCellInput {
                            label: format!("{cell_id}:{label}"),
                            image: rgb,
                            role_hint: None,
                            roi_hint: None,
                        });
                    }
                }
            }
            if !fresh_inputs.is_empty() {
                let packed =
                    smartcell::pack_smartcells(&fresh_inputs, prune_noise, auto_zoom_roi, 1440)?;
                media.extend(packed.media);
                notes.push(packed.receipt);
            }
            smartcell_receipt = Some(format!(
                "[SmartCell rolling_delta batch]\n{}",
                notes.join("\n")
            ));
        } else if mode == "doc" && !raw_frames {
            let pages: Vec<(String, image::RgbImage)> = loaded_cells
                .into_iter()
                .map(|(label, img, _, _)| (label, img))
                .collect();
            let d_out = doc::process_multipage_document("batch", &pages)?;
            media = d_out.media;
            smartcell_receipt = Some(d_out.receipt);
        } else if mode == "game" && !raw_frames {
            let seq: Vec<(String, usize, f64, image::RgbImage)> = loaded_cells
                .into_iter()
                .enumerate()
                .map(|(i, (label, img, _, _))| (label, i, i as f64, img))
                .collect();
            let g_out = game::process_game_sequence(None, &seq)?;
            media.push(g_out.media);
            smartcell_receipt = Some(g_out.receipt);
        } else if (mode == "pyramid" || (mode == "auto" && smartcell_on && loaded_cells.len() >= 9))
            && !raw_frames
        {
            let inputs: Vec<smartcell::SmartCellInput> = loaded_cells
                .into_iter()
                .map(|(label, image, _, _)| smartcell::SmartCellInput {
                    label,
                    image,
                    role_hint: None,
                    roi_hint: None,
                })
                .collect();
            let packed = smartcell::pack_unet_pyramid(&inputs, prune_noise, auto_zoom_roi, 1440)?;
            media = packed.media;
            smartcell_receipt = Some(packed.receipt);
        } else if (mode == "smartcell"
            || (mode == "auto" && smartcell_on && loaded_cells.len() >= 2))
            && !raw_frames
        {
            let inputs: Vec<smartcell::SmartCellInput> = loaded_cells
                .into_iter()
                .map(|(label, image, _, _)| smartcell::SmartCellInput {
                    label,
                    image,
                    role_hint: None,
                    roi_hint: None,
                })
                .collect();
            let packed = smartcell::pack_smartcells(&inputs, prune_noise, auto_zoom_roi, 1440)?;
            media = packed.media;
            smartcell_receipt = Some(packed.receipt);
        } else {
            for (label, rgb, raw_bytes, transformed) in loaded_cells {
                let analysis = analyze::analyze_image(&rgb);
                if smartcell_on {
                    pretag_notes.push(format!("  {label}: {}", analysis.format_line()));
                }
                let raw_opt =
                    if crop.is_none() && !transformed && enhance == codec::EnhanceMode::None {
                        Some(raw_bytes.as_slice())
                    } else {
                        None
                    };
                let (m, _, _, up_note) =
                    encode_single_vision_image(&rgb, &label, &analysis, raw_opt)?;
                if smartcell_on
                    && let Some(un) = up_note
                    && let Some(last) = pretag_notes.last_mut()
                {
                    last.push_str(&format!(" [{un}]"));
                }
                media.push(m);
            }
        }
    } else {
        let raw = args["path"].as_str().ok_or("missing 'path'")?;
        let path = confined_path(workspace, raw)?;
        if !path.exists() {
            return Err(format!("no such file: {raw}"));
        }

        let ext_l = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        let is_pdf = ext_l.as_deref() == Some("pdf");
        let is_animated_gif = ext_l.as_deref() == Some("gif")
            && smartcell_on
            && !raw_frames
            && video_decode::decode_animated_gif(&path, 4).is_ok();
        let is_image = !is_animated_gif
            && matches!(
                ext_l.as_deref(),
                Some("png")
                    | Some("jpg")
                    | Some("jpeg")
                    | Some("gif")
                    | Some("webp")
                    | Some("ppm")
                    | Some("pgm")
                    | Some("pbm")
                    | Some("pnm")
                    | Some("bmp")
                    | Some("tif")
                    | Some("tiff")
                    | Some("tga")
                    | Some("qoi")
                    | Some("ico")
            );

        if is_pdf {
            let page_idxs: Option<Vec<usize>> = args["frame_indices"].as_array().map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_u64().map(|u| u as usize))
                    .collect()
            });
            let max_p = args["frames"].as_u64().unwrap_or(12).clamp(1, 16) as usize;
            let pages = doc::render_pdf_pages(&path, page_idxs.as_deref(), max_p)?;
            let d_out = doc::process_multipage_document(raw, &pages)?;
            media = d_out.media;
            smartcell_receipt = Some(d_out.receipt);
        } else if is_image {
            let (mut rgb, raw_bytes, transformed) = load_vision_image_rgb(&path)?;
            let mut crop_note = String::new();
            let mut night_note = String::new();
            let mut effective_w = rgb.width();
            let mut effective_h = rgb.height();
            if let Some(c) = crop
                && let Some((cropped, (cx, cy, cw, ch))) =
                    codec::crop_and_zoom_rgb(&rgb, c, 360, 1280)
            {
                rgb = cropped;
                effective_w = cw;
                effective_h = ch;
                crop_note = format!(" crop=[{cx},{cy},{cw}x{ch}]");
            }
            if enhance != codec::EnhanceMode::None {
                rgb = codec::enhance_rgb(&rgb, enhance);
            }
            let mut analysis = analyze::analyze_image(&rgb);
            // Adaptive dark-scene recovery: lift dim low-light frames automatically when non-black
            // so shadow details survive compression without wasting extra retries!
            if smartcell_on
                && enhance == codec::EnhanceMode::None
                && !raw_frames
                && analysis.mean_luma >= 4.5
                && analysis.mean_luma < 28.0
                && analysis.std_luma < 20.0
            {
                rgb = codec::enhance_rgb(&rgb, codec::EnhanceMode::Night);
                analysis = analyze::analyze_image(&rgb);
                night_note = " | auto_night_lift".to_string();
            }
            let pretag_line = format!("{}{crop_note}{night_note}", analysis.format_line());

            if mode == "doc"
                || (smartcell_on
                    && mode == "auto"
                    && !raw_frames
                    && crop.is_none()
                    && !ruler
                    && rgb.height() > 1800
                    && rgb.height() > rgb.width().saturating_mul(2))
            {
                let d_out = doc::process_single_document(raw, &rgb)?;
                media = d_out.media;
                smartcell_receipt = Some(format!("{}\nPre-tags: {pretag_line}", d_out.receipt));
            } else if ruler {
                let ruled = smartcell::render_pixel_ruler_overlay(&rgb, effective_w, effective_h);
                let enc = codec::encode_smart(&ruled, codec::EncodeProfile::SharpSynthetic)?;
                let kb = enc.bytes.len().div_ceil(1024);
                media.push(enc.into_media(&format!("ruler:{raw}"))?);
                smartcell_receipt = Some(format!(
                    "[SmartCell ruler · {raw} ({effective_w}x{effective_h}) · {kb} KB outer X/Y pixel ruler gutter (0 occluded pixels)]\nPre-tags: {pretag_line}"
                ));
            } else if mode == "tiles" {
                let (tile_media, tile_receipt) = smartcell::build_tiled_smartcell(raw, &rgb)?;
                media.extend(tile_media);
                smartcell_receipt = Some(format!("{tile_receipt}\nPre-tags: {pretag_line}"));
            } else if let Some(grid) = analysis.grid
                && (mode == "grid_probe"
                    || (smartcell_on
                        && mode == "auto"
                        && !raw_frames
                        && crop.is_none()
                        && grid.confidence_pct >= 92
                        && grid.rows >= 4
                        && grid.cols >= 4))
            {
                let occupied = analyze::probe_grid_cells(&rgb, grid);
                let occ_str = if occupied.is_empty() {
                    "none".to_string()
                } else {
                    occupied
                        .iter()
                        .take(36)
                        .map(|o| {
                            format!(
                                "{}[{} fg={}% {}%]",
                                o.coord, o.color_hint, o.fg_pct, o.confidence_pct
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let probed = smartcell::render_grid_probe_overlay(&rgb, grid);
                let enc = codec::encode_smart(&probed, codec::EncodeProfile::SharpSynthetic)?;
                let kb = enc.bytes.len().div_ceil(1024);
                media.push(enc.into_media(&format!("grid-probe:{raw}"))?);
                smartcell_receipt = Some(format!(
                    "[SmartCell grid_probe · {}x{} grid ({}% conf) · bounds=[{},{},{},{}] · {kb} KB lossless ruler gutter]\nOccupied cells ({}): {occ_str}",
                    grid.cols,
                    grid.rows,
                    grid.confidence_pct,
                    grid.bounds[0],
                    grid.bounds[1],
                    grid.bounds[2],
                    grid.bounds[3],
                    occupied.len()
                ));
            } else {
                // Cross-hop rolling linked-cell session dedup & localized delta linking!
                let linked_note = if smartcell_on {
                    let allow_dedup = native_attach
                        && !raw_frames
                        && crop.is_none()
                        && enhance == codec::EnhanceMode::None
                        && mode == "auto";
                    match smartcell::check_or_register_linked_cell(
                        raw,
                        &rgb,
                        &pretag_line,
                        allow_dedup,
                    ) {
                        smartcell::LinkedMatch::Identical {
                            cell_id,
                            cached_tags,
                            ssim2,
                        } => {
                            return Ok(format!(
                                "[{tool_name} · SmartCell linked hit: identical to {cell_id} (SSIM2={ssim2:.1}, 99% conf — skipped duplicate pixels to save tokens; pass raw_frames=true or crop=[x,y,w,h] to re-attach)]\nPre-tags: {cached_tags}\nQuestion: {question}"
                            ));
                        }
                        smartcell::LinkedMatch::LocalizedDelta {
                            cell_id,
                            parent_id,
                            ssim2,
                            l1_mad,
                            changed_roi,
                            velocity,
                            parent_thumb,
                        } => {
                            let vel_s = velocity.map_or_else(String::new, |(vx, vy)| {
                                format!(" vel=({vx:+},{vy:+})")
                            });
                            if rolling_delta && !raw_frames {
                                let (delta_m, delta_r) = smartcell::build_rolling_delta_card(
                                    &cell_id,
                                    &parent_id,
                                    &rgb,
                                    &parent_thumb,
                                    changed_roi,
                                    ssim2,
                                    l1_mad,
                                )?;
                                media.push(delta_m);
                                smartcell_receipt =
                                    Some(format!("{delta_r}{vel_s}\nPre-tags: {pretag_line}"));
                                None
                            } else {
                                let ssim_s =
                                    ssim2.map_or_else(|| "n/a".into(), |s| format!("{s:.1}"));
                                Some(format!(
                                    " {cell_id} linked_to={parent_id} SSIM2={ssim_s} changed_roi=[{},{},{},{}]({}%){vel_s}",
                                    changed_roi.x,
                                    changed_roi.y,
                                    changed_roi.w,
                                    changed_roi.h,
                                    changed_roi.confidence_pct
                                ))
                            }
                        }
                        smartcell::LinkedMatch::Fresh { cell_id } => Some(format!(" {cell_id}")),
                    }
                } else {
                    None
                };
                if media.is_empty() {
                    let raw_opt = if crop.is_none()
                        && !transformed
                        && enhance == codec::EnhanceMode::None
                        && night_note.is_empty()
                    {
                        Some(raw_bytes.as_slice())
                    } else {
                        None
                    };
                    let (m, sz, ssim2, up_note) =
                        encode_single_vision_image(&rgb, raw, &analysis, raw_opt)?;
                    media.push(m);
                    if smartcell_on {
                        let ssim_s = ssim2.map_or_else(String::new, |s| format!(" SSIM2={s:.1}"));
                        let lnote = linked_note.unwrap_or_default();
                        let unote = up_note.map_or_else(String::new, |u| format!(" | {u}"));
                        pretag_notes.push(format!(
                            "  [SmartCell cell{lnote} {} KB{ssim_s}] {pretag_line}{unote}",
                            sz.div_ceil(1024)
                        ));
                    }
                }
            }
        } else if mode == "movie"
            || (smartcell_on
                && mode == "auto"
                && !raw_frames
                && args["frame_indices"].as_array().is_none()
                && args["timestamps"].as_array().is_none()
                && (time_range.is_some()
                    || is_animated_gif
                    || video_decode::probe_mp4_meta(&path)
                        .map_or(true, |m| m.duration_secs > 45.0 || m.frame_count > 1200)))
        {
            let max_samples = args["frames"].as_u64().unwrap_or(36).clamp(12, 64) as usize;
            let movie_out = movie::process_movie_mp4(&path, time_range, max_samples)?;
            media.push(movie_out.media);
            smartcell_receipt = Some(movie_out.receipt);
        } else if mode == "game"
            && args["frame_indices"].as_array().is_none()
            && args["timestamps"].as_array().is_none()
        {
            let max_samples = args["frames"].as_u64().unwrap_or(36).clamp(12, 64) as usize;
            let game_out = game::process_game_mp4(&path, time_range, max_samples)?;
            media.push(game_out.media);
            smartcell_receipt = Some(game_out.receipt);
        } else if mode == "motion_scan"
            || (smartcell_on
                && mode == "auto"
                && !raw_frames
                && args["frame_indices"].as_array().is_none()
                && args["timestamps"].as_array().is_none()
                && video_decode::probe_mp4_meta(&path).is_ok())
        {
            let max_sel = args["frames"].as_u64().unwrap_or(6).clamp(3, 12) as usize;
            let scan = video_decode::scan_mp4_motion(&path, max_sel)?;
            let report = video_decode::format_motion_report(&scan);
            let inputs: Vec<smartcell::SmartCellInput> = scan
                .selected_frames
                .into_iter()
                .map(|(fidx, ts, mut img, roi, role_s)| {
                    if let Some(c) = crop
                        && let Some((cropped, _)) = codec::crop_and_zoom_rgb(&img, c, 320, 1280)
                    {
                        img = cropped;
                    }
                    smartcell::SmartCellInput {
                        label: format!("f{fidx:03}({ts:.2}s)"),
                        image: img,
                        role_hint: Some(smartcell::CellRole::from_str_hint(role_s)),
                        roi_hint: roi,
                    }
                })
                .collect();
            let packed = smartcell::pack_smartcells(&inputs, false, true, 1440)?;
            media = packed.media;
            smartcell_receipt = Some(format!("{report}{}", packed.receipt));
        } else {
            // Video frame extraction: prefer exact integer `frame_indices`, then `timestamps`, then even `frames`.
            let explicit_indices: Option<Vec<usize>> =
                if let Some(arr) = args["frame_indices"].as_array() {
                    let idxs: Vec<usize> = arr
                        .iter()
                        .map(|v| {
                            v.as_u64()
                                .map(|u| u as usize)
                                .ok_or("frame_indices must be nonnegative integers")
                        })
                        .collect::<Result<_, _>>()?;
                    if idxs.is_empty() {
                        return Err("frame_indices must not be empty".to_string());
                    }
                    let max_req = if smartcell_on && !raw_frames { 32 } else { 8 };
                    if idxs.len() > max_req {
                        return Err(format!(
                            "at most {max_req} frame_indices per look (context budget)"
                        ));
                    }
                    Some(idxs)
                } else {
                    None
                };

            let pure_rust_frames: Option<(
                video_decode::VideoMeta,
                Vec<(usize, f64, image::RgbImage)>,
            )> = if let Some(ref idxs) = explicit_indices {
                video_decode::extract_mp4_frames_by_indices(&path, idxs).ok()
            } else if let Some(arr) = args["timestamps"].as_array() {
                let times: Vec<f64> = arr
                    .iter()
                    .map(|v| {
                        v.as_f64()
                            .filter(|t| t.is_finite() && *t >= 0.0)
                            .ok_or("timestamps must be nonnegative seconds")
                    })
                    .collect::<Result<_, _>>()?;
                if times.is_empty() {
                    return Err("no frames requested (empty timestamps)".to_string());
                }
                let max_req = if smartcell_on && !raw_frames { 32 } else { 8 };
                if times.len() > max_req {
                    return Err(format!(
                        "at most {max_req} frames per look (context budget)"
                    ));
                }
                video_decode::extract_mp4_frames_by_timestamps(&path, &times).ok()
            } else {
                let n = args["frames"]
                    .as_u64()
                    .unwrap_or(default_video_frames)
                    .clamp(1, if smartcell_on { 12 } else { 8 }) as usize;
                video_decode::probe_mp4_meta(&path).ok().and_then(|meta| {
                    let times = even_frame_times(meta.duration_secs, n)?;
                    video_decode::extract_mp4_frames_by_timestamps(&path, &times).ok()
                })
            };

            if mode == "track_zoom"
                && let Some(req_idxs) = explicit_indices.clone().or_else(|| {
                    args["timestamps"].as_array().and_then(|arr| {
                        let meta = video_decode::probe_mp4_meta(&path).ok()?;
                        let idxs: Vec<usize> = arr
                            .iter()
                            .filter_map(|v| v.as_f64().filter(|t| t.is_finite() && *t >= 0.0))
                            .map(|t| {
                                ((t * meta.fps).round() as usize)
                                    .min(meta.frame_count.saturating_sub(1))
                            })
                            .collect();
                        (!idxs.is_empty()).then_some(idxs)
                    })
                })
                && let Ok((meta, tracked)) =
                    video_decode::extract_mp4_tracked_frames(&path, &req_idxs)
            {
                let mut inputs = Vec::with_capacity(tracked.len());
                let mut track_notes = Vec::with_capacity(tracked.len());
                for (fidx, ts, mut img, roi) in tracked {
                    let mut crop_tag = String::new();
                    if let Some(r) = roi {
                        // Moving-camera auto-crop around this frame's full articulated foreground ROI
                        // (tight capped margin, >= 200px window) so subject extremities & contact stay huge and sharp!
                        let pad_x = (r.w as f64 * 0.28).clamp(32.0, 64.0);
                        let pad_y = (r.h as f64 * 0.22).clamp(36.0, 64.0);
                        let cw = (r.w as f64 + pad_x * 2.0).max(200.0);
                        let ch = (r.h as f64 + pad_y * 2.0).max(200.0);
                        let cx = (r.x as f64 + r.w as f64 * 0.5 - cw * 0.5)
                            .clamp(0.0, (meta.width as f64 - cw).max(0.0));
                        let cy = (r.y as f64 + r.h as f64 * 0.5 - ch * 0.5)
                            .clamp(0.0, (meta.height as f64 - ch).max(0.0));
                        if let Some((cropped, (px, py, pw, ph))) = codec::crop_and_zoom_rgb(
                            &img,
                            codec::CropRect {
                                x: cx,
                                y: cy,
                                w: cw,
                                h: ch,
                            },
                            360,
                            640,
                        ) {
                            img = cropped;
                            crop_tag = format!("[{px},{py},{pw}x{ph}]");
                            track_notes.push(format!(
                                "  f{fidx:03}({ts:.2}s): crop={crop_tag} roi=[{},{},{},{}] y_bot={}",
                                r.x, r.y, r.w, r.h, r.bottom_y
                            ));
                        }
                    } else {
                        track_notes.push(format!(
                            "  f{fidx:03}({ts:.2}s): full frame (no active ROI)"
                        ));
                    }
                    if enhance != codec::EnhanceMode::None {
                        img = codec::enhance_rgb(&img, enhance);
                    }
                    inputs.push(smartcell::SmartCellInput {
                        label: format!("f{fidx:03}{crop_tag}"),
                        image: img,
                        role_hint: Some(smartcell::CellRole::Zoom),
                        roi_hint: None,
                    });
                }
                let packed = smartcell::pack_smartcells(&inputs, false, false, 1440)?;
                media = packed.media;
                smartcell_receipt = Some(format!(
                    "[SmartCell track_zoom · {} moving-ROI close-ups · {}x{} {:.2}fps (pure-Rust H.264)]\n{}\n{}",
                    inputs.len(),
                    meta.width,
                    meta.height,
                    meta.fps,
                    track_notes.join("\n"),
                    packed.receipt
                ));
            } else if let Some((meta, frames)) = pure_rust_frames {
                let labels: Vec<String> = frames
                    .iter()
                    .map(|(fi, ts, _)| format!("f{fi}({ts:.2}s)"))
                    .collect();
                sampling = format!(
                    "\nDecoded {} frame(s) in pure Rust ({}x{}, {} total frames, {:.2} fps): {}",
                    frames.len(),
                    meta.width,
                    meta.height,
                    meta.frame_count,
                    meta.fps,
                    labels.join(", ")
                );
                let mut rgb_cells: Vec<(String, image::RgbImage, u32, u32)> = frames
                    .into_iter()
                    .map(|(fi, ts, mut img)| {
                        let (mut eff_w, mut eff_h) = (img.width(), img.height());
                        if let Some(c) = crop
                            && let Some((cropped, (_, _, cw, ch))) =
                                codec::crop_and_zoom_rgb(&img, c, 320, 1280)
                        {
                            img = cropped;
                            eff_w = cw;
                            eff_h = ch;
                        }
                        if enhance != codec::EnhanceMode::None {
                            img = codec::enhance_rgb(&img, enhance);
                        }
                        (format!("f{fi:03}({ts:.2}s)"), img, eff_w, eff_h)
                    })
                    .collect();

                if ruler && rgb_cells.len() == 1 {
                    let (lbl, img, eff_w, eff_h) = rgb_cells.remove(0);
                    let analysis = analyze::analyze_image(&img);
                    let ruled = smartcell::render_pixel_ruler_overlay(&img, eff_w, eff_h);
                    let enc = codec::encode_smart(&ruled, codec::EncodeProfile::SharpSynthetic)?;
                    let kb = enc.bytes.len().div_ceil(1024);
                    media.push(enc.into_media(&format!("ruler:{lbl}"))?);
                    smartcell_receipt = Some(format!(
                        "[SmartCell ruler · {lbl} ({eff_w}x{eff_h}) · {kb} KB outer X/Y pixel ruler gutter (0 occluded pixels)]\nPre-tags: {}",
                        analysis.format_line()
                    ));
                } else if mode == "diff" && rgb_cells.len() >= 2 {
                    let (diff_media, receipt) = smartcell::build_diff_smartcell(
                        &rgb_cells[0].0,
                        &rgb_cells[0].1,
                        &rgb_cells[1].0,
                        &rgb_cells[1].1,
                    )?;
                    media.push(diff_media);
                    smartcell_receipt = Some(receipt);
                } else if mode == "game" && !raw_frames {
                    let seq: Vec<(String, usize, f64, image::RgbImage)> = rgb_cells
                        .drain(..)
                        .enumerate()
                        .map(|(i, (lbl, img, _, _))| (lbl, i, i as f64 / meta.fps.max(1.0), img))
                        .collect();
                    let g_out = game::process_game_sequence(Some(&meta), &seq)?;
                    media.push(g_out.media);
                    smartcell_receipt = Some(g_out.receipt);
                } else if (mode == "pyramid"
                    || (mode == "auto" && smartcell_on && rgb_cells.len() >= 9))
                    && !raw_frames
                {
                    let inputs: Vec<smartcell::SmartCellInput> = rgb_cells
                        .drain(..)
                        .map(|(label, image, _, _)| smartcell::SmartCellInput {
                            label,
                            image,
                            role_hint: None,
                            roi_hint: None,
                        })
                        .collect();
                    let packed =
                        smartcell::pack_unet_pyramid(&inputs, prune_noise, auto_zoom_roi, 1440)?;
                    media = packed.media;
                    smartcell_receipt = Some(packed.receipt);
                } else if (mode == "smartcell"
                    || (mode == "auto" && smartcell_on && rgb_cells.len() >= 2))
                    && !raw_frames
                {
                    let inputs: Vec<smartcell::SmartCellInput> = rgb_cells
                        .drain(..)
                        .map(|(label, image, _, _)| smartcell::SmartCellInput {
                            label,
                            image,
                            role_hint: None,
                            roi_hint: None,
                        })
                        .collect();
                    let packed =
                        smartcell::pack_smartcells(&inputs, prune_noise, auto_zoom_roi, 1440)?;
                    media = packed.media;
                    smartcell_receipt = Some(packed.receipt);
                } else {
                    for (lbl, img, _, _) in rgb_cells {
                        let analysis = analyze::analyze_image(&img);
                        if smartcell_on {
                            pretag_notes.push(format!("  {lbl}: {}", analysis.format_line()));
                        }
                        let (m, _, _, _) = encode_single_vision_image(&img, &lbl, &analysis, None)?;
                        media.push(m);
                    }
                }
            } else {
                // Fallback for non-H.264 / non-MP4 videos (ffmpeg or python3 cv2).
                let times: Vec<f64> = if let Some(ref idxs) = explicit_indices {
                    let fps = 30.0;
                    idxs.iter().map(|&i| i as f64 / fps).collect()
                } else if let Some(arr) = args["timestamps"].as_array() {
                    arr.iter()
                        .map(|v| {
                            v.as_f64()
                                .filter(|t| t.is_finite() && *t >= 0.0)
                                .ok_or("timestamps must be nonnegative seconds")
                        })
                        .collect::<Result<_, _>>()?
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
                if env_flag("ANGEL_VISION_BATCH_SHEET", false) {
                    let labels = times
                        .iter()
                        .map(|t| format!("{t:.3}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    sampling = format!("\nRequested times (s), in image order: {labels}");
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
    }

    let n = media.len();
    let extra_meta = if let Some(r) = smartcell_receipt {
        format!("\n{r}")
    } else if !pretag_notes.is_empty() {
        format!("\nPre-tags:\n{}", pretag_notes.join("\n"))
    } else {
        String::new()
    };
    if native_attach {
        let token = stash_native_tool_media(media);
        return Ok(format!(
            "{NATIVE_MEDIA_PREFIX}{token}\n[{tool_name} · {n} image(s) attached natively]{sampling}{extra_meta}\nQuestion: {question}"
        ));
    }
    let (label, text) = describe_media_in(backend, media, question)?;
    Ok(format!(
        "[{tool_name} via {label} · {n} frame(s)]{extra_meta}\n{text}"
    ))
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
        let mut def = ToolDef {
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
        };
        if vision_smartcell_enabled() {
            def.description = "S-tier native Rust SmartCell vision inspector for images, PDFs, GIFs, movies & gameplay (all vision models). \
                Short videos: call `vision_look(path='video.mp4', question=...)` FIRST — auto `motion_scan` decodes H.264 in-process, \
                prunes static runs, reports active event windows + `y_bot` ROI trajectory, and returns a 1-sheet overview; then call \
                `mode='track_zoom', frame_indices=[...]` for cached moving-ROI close-ups (ZERO Python/cv2 frame-dumping scripts needed!). \
                Long/multi-shot videos/GIFs/WebM: `mode='movie'` (+ `time_range=[s,e]`) or `mode='game'` (HUD auto-segment + HUD zoom + audio spikes). \
                PDFs & tall docs: `mode='doc'` (auto margin-trim + line-safe U-Net slices). Images: auto % conf pre-tags, auto EXIF/RGBA/low-light fix, \
                `mode='grid_probe'` (auto on grids), `ruler=true` (outer X/Y pixel ticks), `mode='diff'`, `mode='tiles'`, `crop=[x,y,w,h]`. \
                Keep SmartCell packing on by default (ViT-28px aligned; maximizes KV cache); use `raw_frames=true` only if strictly required. ⠫⠛"
                .to_string();
            let props = &mut def.params["properties"];
            props["raw_frames"] = serde_json::json!({
                "type": "boolean",
                "description": "Bypass SmartCell packing and send separate images (use sparingly; prefer crop/auto_zoom_roi to preserve KV cache)."
            });
            props["frame_indices"] = serde_json::json!({
                "type": "array",
                "items": { "type": "integer", "minimum": 0 },
                "description": "Exact 0-indexed display-order video frames to decode in-process (pure Rust H.264/MP4)."
            });
            props["crop"] = serde_json::json!({
                "type": "array",
                "items": { "type": "number" },
                "minItems": 4,
                "maxItems": 4,
                "description": "Zoom ROI [x, y, w, h] in pixels or normalized 0..1 coordinates (SIMD Lanczos3/CatmullRom)."
            });
            props["mode"] = serde_json::json!({
                "type": "string",
                "enum": ["auto", "smartcell", "pyramid", "movie", "game", "doc", "motion_scan", "track_zoom", "diff", "grid_probe", "tiles", "raw"],
                "description": "auto=motion_scan on short H.264 / movie on long or non-H.264/GIF / doc on PDFs & tall scrolls / U-Net pyramid on >=9 frames / grid_probe on crisp grids; pyramid=U-Net multi-res SkipHi/Mid/SkipLo stack in 1 sheet; movie=O(1) IDR-seek shot-cut + audio waveform U-Net pyramid (pair with time_range); game=HUD auto-segment + HUD-gated 3D spin + IMPACT_FLASH/HUD_DELTA + audio ribbon + HUD-ZOOM U-Net pyramid; doc=whitespace-trimmed line-safe scroll/PDF U-Net processor; motion_scan=1-call short video motion+ROI scan; track_zoom=per-frame moving-ROI close-ups; diff=3-panel SSIM2 heatmap; grid_probe=outer coordinate ruler; tiles=overlapping 1:1 text tiles; raw=separate frames."
            });
            props["ruler"] = serde_json::json!({
                "type": "boolean",
                "description": "Attach a zero-occlusion outer X/Y pixel coordinate tick ruler around a single image or crop so exact pixel coordinates read in 1 hop."
            });
            props["time_range"] = serde_json::json!({
                "type": "array",
                "items": { "type": "number", "minimum": 0 },
                "minItems": 2,
                "maxItems": 2,
                "description": "Optional [start_sec, end_sec] chapter/window for mode='movie' or mode='game' (uses O(1) IDR keyframe seeking)."
            });
            props["auto_zoom_roi"] = serde_json::json!({
                "type": "boolean",
                "description": "Append zoomed Lanczos3 ROI close-up cell(s) beside peak/transition cells."
            });
            props["prune_noise"] = serde_json::json!({
                "type": "boolean",
                "description": "Delist static/near-duplicate cells (SSIM2>=93) into compact range badges (default true)."
            });
            props["enhance"] = serde_json::json!({
                "type": "string",
                "enum": ["none", "sharpen", "contrast", "edges", "night"],
                "description": "Optional pure-Rust enhancement (sharpen=unsharp mask, contrast=auto-levels, edges=Sobel highlight, night=low-light gamma+shadow lift)."
            });
            props["rolling_delta"] = serde_json::json!({
                "type": "boolean",
                "description": "When viewing an edited/linked image matching an earlier cell's dimensions, emit a compact 2-panel ROI-zoom + diff-heatmap card instead of the full frame."
            });
        } else if env_flag("ANGEL_VISION_BATCH_SHEET", false) {
            def.description.push_str(" Batch related frames via paths or timestamps: 2–8 native images may form one numbered overview if smaller. Recheck details with raw_frames=true.");
            def.params["properties"]["raw_frames"] = serde_json::json!({
                "type":"boolean", "description":"Keep separate images for fine detail, text or measurement."
            });
        }
        def
    }

    fn call(&self, args: &Value) -> Result<String, String> {
        let backend = self.backend.get();
        run_vision_look(
            &backend,
            &self.workspace,
            &self.policy,
            args,
            "vision_look",
            4,
        )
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
    r.register(Box::new(VisionLookTool::in_run(workspace, r.vision_slot())));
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
