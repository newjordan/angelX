//! `agy_delegate` — delegate a scoped task, review, or consultation to the
//! unmodified Google Antigravity CLI (`agy`) in headless mode (`agy -p`).
//!
//! Compliance boundaries enforced structurally:
//! - Always spawns the unmodified `agy` binary directly (never reads or touches
//!   Antigravity OAuth tokens/credentials; `agy` manages its own login).
//! - Never passes `--dangerously-skip-permissions`; `agy` always enforces its
//!   own configured permission rules, even when angelX `/yolo` is active.
//! - Accepts a self-contained `task` (plus optional `conversation_id` to resume
//!   an `agy` conversation), never raw message arrays or model-proxy state.
//! - Classified as an action-capsule operation in `harness::action_capsule`, so
//!   guarded turns require operator approval before spawning `agy`, while
//!   `/yolo` auto-runs it (still subject to `agy`'s own permission rules).

use crate::agent::club::ToolDef;
use crate::agent::harness::{
    HandleKind, ProcessStream, Tool, ToolOutputProgress, ToolRegistry, env_flag,
    maybe_offload_root_body,
};
use crate::agent::tools::solo::{allow_sota_consult, solo_mode_active};
use serde_json::Value;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

const DEFAULT_TIMEOUT_SECS: u64 = 300;
const MIN_TIMEOUT_SECS: u64 = 10;
const MAX_TIMEOUT_SECS: u64 = 1800;
const MAX_STDERR_BYTES: usize = 8 * 1024;
const MAX_TRACE_TOOLS: usize = 24;
const OFFLOAD_MIN_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AgyDelegateArgs {
    pub(crate) task: String,
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<String>,
    pub(crate) mode: Option<String>,
    pub(crate) conversation_id: Option<String>,
    pub(crate) agent: Option<String>,
    pub(crate) timeout_secs: u64,
    pub(crate) sandbox: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AgyUsage {
    pub(crate) input_tokens: u64,
    pub(crate) output_tokens: u64,
    pub(crate) thinking_tokens: u64,
    pub(crate) cache_read_tokens: u64,
    pub(crate) total_tokens: u64,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct AgyStreamAccumulator {
    pub(crate) conversation_id: Option<String>,
    pub(crate) model: Option<String>,
    pub(crate) permission_mode: Option<String>,
    pub(crate) streamed_text: String,
    pub(crate) final_response: Option<String>,
    pub(crate) status: Option<String>,
    pub(crate) error: Option<String>,
    pub(crate) duration_seconds: Option<f64>,
    pub(crate) num_turns: Option<u64>,
    pub(crate) usage: Option<AgyUsage>,
    pub(crate) tools_used: Vec<String>,
    pub(crate) saw_result: bool,
}

impl AgyStreamAccumulator {
    /// Parse a single NDJSON line from `agy --output-format stream-json`.
    /// Returns an optional human-readable progress snippet for live streaming.
    pub(crate) fn feed_line(&mut self, line: &str) -> Option<String> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            return None;
        };
        let event = val.get("event").and_then(Value::as_str).unwrap_or("");
        match event {
            "init" => {
                if let Some(cid) = val.get("conversation_id").and_then(Value::as_str)
                    && !cid.is_empty()
                {
                    self.conversation_id = Some(cid.to_string());
                }
                if let Some(init) = val.get("init") {
                    if let Some(model) = init.get("model").and_then(Value::as_str)
                        && !model.is_empty()
                    {
                        self.model = Some(model.to_string());
                    }
                    if let Some(pm) = init.get("permission_mode").and_then(Value::as_str)
                        && !pm.is_empty()
                    {
                        self.permission_mode = Some(pm.to_string());
                    }
                }
                let model_tag = self.model.as_deref().unwrap_or("default");
                Some(format!("[agy init] model={model_tag}\n"))
            }
            "step_update" => {
                let step = val.get("step_update")?;
                if self.conversation_id.is_none()
                    && let Some(cid) = step.get("conversation_id").and_then(Value::as_str)
                    && !cid.is_empty()
                {
                    self.conversation_id = Some(cid.to_string());
                }
                let step_type = step.get("step_type").and_then(Value::as_str).unwrap_or("");
                let state = step.get("state").and_then(Value::as_str).unwrap_or("");
                if step_type == "tool" {
                    let tool_name = step
                        .get("tool_name")
                        .and_then(Value::as_str)
                        .or_else(|| {
                            step.get("tool_info")
                                .and_then(|ti| ti.get("name"))
                                .and_then(Value::as_str)
                        })
                        .unwrap_or("tool");
                    if state == "DONE" && self.tools_used.len() < MAX_TRACE_TOOLS {
                        self.tools_used.push(tool_name.to_string());
                    }
                    if state == "ACTIVE" || state == "DONE" {
                        return Some(format!("[agy {state}] tool:{tool_name}\n"));
                    }
                } else if let Some(delta) = step.get("text_delta").and_then(Value::as_str)
                    && !delta.is_empty()
                {
                    self.streamed_text.push_str(delta);
                    return Some(delta.to_string());
                }
                None
            }
            "result" => {
                let res = val.get("result")?;
                self.saw_result = true;
                if let Some(cid) = res.get("conversation_id").and_then(Value::as_str)
                    && !cid.is_empty()
                {
                    self.conversation_id = Some(cid.to_string());
                }
                if let Some(status) = res.get("status").and_then(Value::as_str) {
                    self.status = Some(status.to_string());
                }
                if let Some(resp) = res.get("response").and_then(Value::as_str) {
                    self.final_response = Some(resp.to_string());
                }
                if let Some(err) = res.get("error").and_then(Value::as_str)
                    && !err.is_empty()
                {
                    self.error = Some(err.to_string());
                }
                if let Some(dur) = res.get("duration_seconds").and_then(Value::as_f64) {
                    self.duration_seconds = Some(dur);
                }
                if let Some(turns) = res.get("num_turns").and_then(Value::as_u64) {
                    self.num_turns = Some(turns);
                }
                if let Some(usage) = res.get("usage") {
                    self.usage = Some(AgyUsage {
                        input_tokens: usage
                            .get("input_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0),
                        output_tokens: usage
                            .get("output_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0),
                        thinking_tokens: usage
                            .get("thinking_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0),
                        cache_read_tokens: usage
                            .get("cache_read_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0),
                        total_tokens: usage
                            .get("total_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0),
                    });
                }
                None
            }
            _ => None,
        }
    }

    pub(crate) fn response_body(&self) -> &str {
        if let Some(resp) = self.final_response.as_deref()
            && !resp.is_empty()
        {
            return resp;
        }
        self.streamed_text.as_str()
    }
}

fn is_safe_flag_value(raw: &str) -> bool {
    !raw.is_empty()
        && !raw.starts_with('-')
        && raw.len() <= 128
        && !raw.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn is_safe_conversation_id(raw: &str) -> bool {
    !raw.is_empty()
        && !raw.starts_with('-')
        && raw.len() <= 128
        && raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn configured_default_model() -> Option<String> {
    let raw = std::env::var("ANGEL_AGY_MODEL").ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("default") || !is_safe_flag_value(trimmed)
    {
        return None;
    }
    Some(trimmed.to_string())
}

pub(crate) fn parse_args(args: &Value) -> Result<AgyDelegateArgs, String> {
    let task = args
        .get("task")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "agy_delegate: 'task' must be a non-empty string".to_string())?
        .to_string();

    let model = match args.get("model").and_then(Value::as_str).map(str::trim) {
        Some("") | None => configured_default_model(),
        Some(m) if m.eq_ignore_ascii_case("default") => None,
        Some(m) if is_safe_flag_value(m) => Some(m.to_string()),
        Some(m) => {
            return Err(format!(
                "agy_delegate: invalid model slug '{m}' (must not start with '-' or contain whitespace)"
            ));
        }
    };

    let effort = match args.get("effort").and_then(Value::as_str).map(str::trim) {
        Some("") | None => None,
        Some(e) => {
            let lower = e.to_ascii_lowercase();
            match lower.as_str() {
                "low" | "medium" | "high" | "xhigh" | "max" => Some(lower),
                _ => {
                    return Err(format!(
                        "agy_delegate: invalid effort '{e}' (expected low|medium|high|xhigh|max)"
                    ));
                }
            }
        }
    };

    let mode = match args.get("mode").and_then(Value::as_str).map(str::trim) {
        Some("") | None => None,
        Some(m) => {
            let lower = m.to_ascii_lowercase();
            match lower.as_str() {
                "plan" | "accept-edits" | "auto" => Some(lower),
                _ => {
                    return Err(format!(
                        "agy_delegate: invalid mode '{m}' (expected plan|accept-edits|auto)"
                    ));
                }
            }
        }
    };

    let conversation_id = match args
        .get("conversation_id")
        .and_then(Value::as_str)
        .map(str::trim)
    {
        Some("") | None => None,
        Some(cid) if is_safe_conversation_id(cid) => Some(cid.to_string()),
        Some(cid) => {
            return Err(format!(
                "agy_delegate: invalid conversation_id '{cid}' (expected alphanumeric, '-' or '_')"
            ));
        }
    };

    let agent = match args.get("agent").and_then(Value::as_str).map(str::trim) {
        Some("") | None => None,
        Some(a) if is_safe_flag_value(a) => Some(a.to_string()),
        Some(a) => {
            return Err(format!(
                "agy_delegate: invalid agent name '{a}' (must not start with '-' or contain whitespace)"
            ));
        }
    };

    let timeout_secs = args
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_TIMEOUT_SECS)
        .clamp(MIN_TIMEOUT_SECS, MAX_TIMEOUT_SECS);

    let sandbox = args
        .get("sandbox")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    Ok(AgyDelegateArgs {
        task,
        model,
        effort,
        mode,
        conversation_id,
        agent,
        timeout_secs,
        sandbox,
    })
}

/// Build the argv passed to the unmodified `agy` binary.
/// Never includes `--dangerously-skip-permissions`.
pub(crate) fn build_agy_argv(args: &AgyDelegateArgs) -> Vec<OsString> {
    let mut argv: Vec<OsString> = vec![
        OsString::from("-p"),
        OsString::from(&args.task),
        OsString::from("--output-format"),
        OsString::from("stream-json"),
        OsString::from("--print-timeout"),
        OsString::from(format!("{}s", args.timeout_secs)),
    ];
    if let Some(model) = &args.model {
        argv.push(OsString::from("--model"));
        argv.push(OsString::from(model));
    }
    if let Some(effort) = &args.effort {
        argv.push(OsString::from("--effort"));
        argv.push(OsString::from(effort));
    }
    if let Some(mode) = &args.mode {
        argv.push(OsString::from("--mode"));
        argv.push(OsString::from(mode));
    }
    if let Some(cid) = &args.conversation_id {
        argv.push(OsString::from("--conversation"));
        argv.push(OsString::from(cid));
    }
    if let Some(agent) = &args.agent {
        argv.push(OsString::from("--agent"));
        argv.push(OsString::from(agent));
    }
    if args.sandbox {
        argv.push(OsString::from("--sandbox"));
    }
    argv
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn which_bin(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Locate the unmodified `agy` binary (`ANGEL_AGY_BIN`, `PATH`, or common user shims).
pub(crate) fn resolve_agy_bin() -> Option<PathBuf> {
    if let Ok(raw) = std::env::var("ANGEL_AGY_BIN") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let direct = PathBuf::from(trimmed);
            if is_executable_file(&direct) {
                return Some(direct);
            }
            if let Some(found) = which_bin(trimmed) {
                return Some(found);
            }
            return None;
        }
    }
    if let Some(found) = which_bin("agy") {
        return Some(found);
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        for rel in [
            ".local/share/mise/shims/agy",
            ".local/share/mise/installs/antigravity-cli/latest/agy",
            ".local/bin/agy",
        ] {
            let candidate = home.join(rel);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn format_receipt(
    acc: &AgyStreamAccumulator,
    requested_model: Option<&str>,
    elapsed: Duration,
    stderr_note: &str,
) -> String {
    let status = acc.status.as_deref().unwrap_or("SUCCESS");
    let model = acc
        .model
        .as_deref()
        .or(requested_model)
        .unwrap_or("default");
    let cid = acc.conversation_id.as_deref().unwrap_or("-");
    let dur = acc
        .duration_seconds
        .unwrap_or_else(|| elapsed.as_secs_f64());
    let turns = acc.num_turns.unwrap_or(1);

    let mut header = format!(
        "[agy_delegate status={status} model={model} conversation_id={cid} duration={dur:.1}s turns={turns}"
    );
    if let Some(u) = &acc.usage {
        header.push_str(&format!(
            " tokens={} (in={} out={} think={} cache={})",
            u.total_tokens, u.input_tokens, u.output_tokens, u.thinking_tokens, u.cache_read_tokens
        ));
    }
    header.push(']');

    let mut out = header;
    if !acc.tools_used.is_empty() {
        out.push_str(&format!("\ntools: {}", acc.tools_used.join(", ")));
    }
    let body = acc.response_body().trim();
    if !body.is_empty() {
        out.push('\n');
        out.push_str(body);
    }
    if !stderr_note.trim().is_empty() {
        out.push_str("\n[agy stderr]\n");
        out.push_str(stderr_note.trim());
    }
    out
}

pub(crate) fn preview_scope(args: &Value) -> String {
    let model = args
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(configured_default_model)
        .unwrap_or_else(|| "default".to_string());
    let mode = args
        .get("mode")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("default");
    let task = args
        .get("task")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let compact: String = task.split_whitespace().collect::<Vec<_>>().join(" ");
    let snippet = if compact.chars().count() > 72 {
        let head: String = compact.chars().take(71).collect();
        format!("{head}…")
    } else {
        compact
    };
    format!("delegate to agy [model={model}, mode={mode}]: {snippet}")
}

pub(crate) struct AgyDelegateTool {
    workspace: PathBuf,
    bin_override: Option<PathBuf>,
}

impl AgyDelegateTool {
    pub(crate) fn new(workspace: PathBuf) -> Self {
        Self {
            workspace,
            bin_override: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_bin(workspace: PathBuf, bin: PathBuf) -> Self {
        Self {
            workspace,
            bin_override: Some(bin),
        }
    }

    fn resolve_bin(&self) -> Result<PathBuf, String> {
        if let Some(bin) = &self.bin_override {
            return Ok(bin.clone());
        }
        resolve_agy_bin().ok_or_else(|| {
            "agy_delegate: 'agy' CLI not found on PATH (or set ANGEL_AGY_BIN)".to_string()
        })
    }

    fn execute(
        &self,
        args: &Value,
        cancel: Option<&AtomicBool>,
        progress: Option<Arc<ToolOutputProgress>>,
    ) -> Result<String, String> {
        if solo_mode_active() {
            return Err(format!(
                "solo mode: refusing outbound agy_delegate call.\n{}",
                crate::agent::harness::book::d46_recovery::run(&[
                    crate::agent::harness::book::d56_replies::LOCAL_TOOLS,
                    crate::agent::harness::book::d56_replies::SOLO_OFF,
                ])
            ));
        }
        if !allow_sota_consult() {
            return Err(format!(
                "agy_delegate is blocked while ANGEL_ALLOW_SOTA_CONSULT disables remote delegation.\n{}",
                crate::agent::harness::book::d56_replies::PERMIT_CONSULT.cells()
            ));
        }
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            return Err("agy_delegate cancelled before dispatch".to_string());
        }

        let parsed = parse_args(args)?;
        let bin = self.resolve_bin()?;
        let argv = build_agy_argv(&parsed);
        let started = Instant::now();

        let mut child = Command::new(&bin)
            .args(&argv)
            .current_dir(&self.workspace)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("agy_delegate: failed to spawn {}: {e}", bin.display()))?;

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "agy_delegate: failed to capture stdout".to_string())?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| "agy_delegate: failed to capture stderr".to_string())?;

        let (line_tx, line_rx) = mpsc::channel::<String>();
        let stdout_thread = std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if line_tx.send(line).is_err() {
                    break;
                }
            }
        });

        let progress_stderr = progress.clone();
        let stderr_thread = std::thread::spawn(move || {
            let mut reader = stderr;
            let mut buf = [0u8; 1024];
            let mut collected = Vec::new();
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let chunk = &buf[..n];
                        if let Some(cb) = &progress_stderr {
                            cb(ProcessStream::Stderr, chunk);
                        }
                        if collected.len() < MAX_STDERR_BYTES {
                            let take = (MAX_STDERR_BYTES - collected.len()).min(n);
                            collected.extend_from_slice(&chunk[..take]);
                        }
                    }
                }
            }
            String::from_utf8_lossy(&collected).into_owned()
        });

        let mut acc = AgyStreamAccumulator::default();
        let deadline = started + Duration::from_secs(parsed.timeout_secs.saturating_add(15));
        let mut cancelled = false;
        let mut timed_out = false;

        loop {
            if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
                cancelled = true;
                let _ = child.kill();
                break;
            }
            if Instant::now() >= deadline {
                timed_out = true;
                let _ = child.kill();
                break;
            }
            match line_rx.recv_timeout(Duration::from_millis(50)) {
                Ok(line) => {
                    if let Some(snippet) = acc.feed_line(&line)
                        && let Some(cb) = &progress
                    {
                        cb(ProcessStream::Stdout, snippet.as_bytes());
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }

        let exit_status = child
            .wait()
            .map_err(|e| format!("agy_delegate: wait failed: {e}"))?;

        if cancelled {
            return Err("agy_delegate cancelled".to_string());
        }
        if timed_out {
            return Err(format!(
                "agy_delegate timed out after {}s",
                parsed.timeout_secs
            ));
        }

        let _ = stdout_thread.join();
        let stderr_text = stderr_thread.join().unwrap_or_default();

        if let Some(err) = &acc.error {
            return Err(format!(
                "agy_delegate ({}): {err}",
                acc.status.as_deref().unwrap_or("ERROR")
            ));
        }

        if !exit_status.success() {
            let detail = if !stderr_text.trim().is_empty() {
                stderr_text.trim().to_string()
            } else if !acc.response_body().trim().is_empty() {
                acc.response_body().trim().to_string()
            } else {
                format!("exit status {exit_status}")
            };
            return Err(format!("agy_delegate failed: {detail}"));
        }

        if let Some(status) = acc.status.as_deref()
            && !status.eq_ignore_ascii_case("SUCCESS")
        {
            return Err(format!(
                "agy_delegate finished with status={status}: {}",
                acc.response_body().trim()
            ));
        }

        let full = format_receipt(
            &acc,
            parsed.model.as_deref(),
            started.elapsed(),
            &stderr_text,
        );
        let identity = format!(
            "agy_delegate|{}|{}",
            acc.model
                .as_deref()
                .or(parsed.model.as_deref())
                .unwrap_or("default"),
            acc.conversation_id.as_deref().unwrap_or("ephemeral")
        );
        Ok(maybe_offload_root_body(
            &full,
            HandleKind::Subcall,
            "agy_delegate",
            &identity,
            OFFLOAD_MIN_BYTES,
        )
        .unwrap_or(full))
    }
}

impl Tool for AgyDelegateTool {
    fn name(&self) -> &str {
        "agy_delegate"
    }

    fn def(&self) -> ToolDef {
        ToolDef {
            name: "agy_delegate".to_string(),
            description: "Delegate a self-contained coding task, code review, or technical consultation \
                          to the unmodified Google Antigravity CLI (`agy`) in headless mode. `agy` runs \
                          its own agent loop and permissions in this workspace and returns the final \
                          result, token usage, and a resumable `conversation_id`. Pass `task` (required \
                          prompt), optional `model` (e.g. gemini-4-neon-high, gemini-4-neon-xhigh, \
                          gemini-4-hydrogen-high, gemini-4-carbon-high; defaults to ANGEL_AGY_MODEL), \
                          optional `effort` (low|medium|high|xhigh|max), optional `mode` \
                          (plan|accept-edits|auto), optional `conversation_id` to continue a prior call, \
                          optional `agent` name, optional `timeout_secs` (10..1800, default 300), and \
                          optional `sandbox` (boolean)."
                .to_string(),
            params: serde_json::json!({
                "type": "object",
                "properties": {
                    "task": {"type": "string"},
                    "model": {"type": "string"},
                    "effort": {
                        "type": "string",
                        "enum": ["low", "medium", "high", "xhigh", "max"]
                    },
                    "mode": {
                        "type": "string",
                        "enum": ["plan", "accept-edits", "auto"]
                    },
                    "conversation_id": {"type": "string"},
                    "agent": {"type": "string"},
                    "timeout_secs": {"type": "integer"},
                    "sandbox": {"type": "boolean"}
                },
                "required": ["task"]
            }),
        }
    }

    fn workspace_write_scope_is_opaque(&self, _args: &Value) -> bool {
        true
    }

    fn call(&self, args: &Value) -> Result<String, String> {
        self.execute(args, None, None)
    }

    fn call_with_cancel(
        &self,
        args: &Value,
        cancel: Option<&AtomicBool>,
    ) -> Result<String, String> {
        self.execute(args, cancel, None)
    }

    fn call_with_cancel_and_progress(
        &self,
        args: &Value,
        cancel: Option<&AtomicBool>,
        progress: Option<Arc<ToolOutputProgress>>,
    ) -> Result<String, String> {
        self.execute(args, cancel, progress)
    }
}

/// Register `agy_delegate` when `ANGEL_AGY_TOOL` is enabled (default true) and
/// the unmodified `agy` binary is present on this machine.
pub(crate) fn maybe_register_agy(r: &mut ToolRegistry, workspace: PathBuf) {
    if !env_flag("ANGEL_AGY_TOOL", true) {
        return;
    }
    if resolve_agy_bin().is_none() {
        return;
    }
    r.register(Box::new(AgyDelegateTool::new(workspace)));
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/tools/agy__tests.rs"]
mod tests;
