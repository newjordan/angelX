//! Unmodified Google Antigravity CLI (`agy acp`) Agent Client Protocol (ACP)
//! wrapper for `angelX`.
//!
//! When the operator selects an `agy:*` route in `/model`, `angelX` acts purely
//! as a thin interactive ACP UI client:
//! - Spawns the unmodified `agy acp` binary over stdio JSON-RPC (v1).
//! - Never reads or touches Antigravity credentials/OAuth tokens (`agy` manages
//!   its own sign-in).
//! - Never passes `--dangerously-skip-permissions`; ACP `session/request_permission`
//!   prompts are forwarded directly to `angelX`'s native human-approval modal.
//! - `AgyAcpSeat` implements `Club` ONLY as a UI route descriptor for `/model`,
//!   `/think`, and token/cache meters; its `respond`/`chat` methods always return
//!   an error so `angelX`'s native tool loop, MoA, compaction, or failover can
//!   never treat `agy` as a raw model proxy.

use crate::agent::approval::{self, ApprovalScope, Decision};
use crate::agent::club::{
    CacheUsage, CacheUsageCell, ChatMsg, ChatRole, Club, ClubReply, OutputBudgetPolicy,
    RouteIdentity, RouteMetadata, StreamDelta, TokenUsage, ToolDef, UsageCell,
};
use crate::agent::harness::{ExecutionOutcome, ToolEventId, ToolOutcome, TurnEvent, env_flag};
use crate::agent::tools::agy::resolve_agy_bin;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

pub(crate) const AGY_ACP_DRIVER: &str = "agy-acp";
const AGY_PROXY_FORBIDDEN_ERR: &str = "agy-acp seats run strictly through the unmodified 'agy acp' harness, never as a raw Club backend";
const INIT_TIMEOUT: Duration = Duration::from_secs(20);
const CANCEL_SETTLE_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_STDERR_BYTES: usize = 8 * 1024;
const GEMINI_4_CONTEXT_WINDOW: u64 = 1_048_576;

pub(crate) fn is_agy_acp_driver(driver: &str) -> bool {
    driver.eq_ignore_ascii_case(AGY_ACP_DRIVER)
}

/// Whether `agy acp` seats should be listed in `/model`.
/// Default on when the unmodified `agy` binary is installed; disable with `ANGEL_AGY_ACP=0`.
pub(crate) fn acp_enabled() -> bool {
    env_flag("ANGEL_AGY_ACP", true) && resolve_agy_bin().is_some()
}

/// Resolve the ACP `modelId` sent to `session/set_model` for a seat base model + effort.
pub(crate) fn resolve_acp_model_id(model_base: &str, effort: Option<&str>) -> String {
    let base = model_base.trim();
    if base.starts_with("gemini-pro-orchestrator") {
        return base.to_string();
    }
    match effort.map(str::trim).filter(|e| !e.is_empty()) {
        Some(level) => {
            let normalized = level.to_ascii_lowercase();
            let suffix = format!("-{normalized}");
            if base.ends_with(&suffix) {
                base.to_string()
            } else {
                format!("{base}-{normalized}")
            }
        }
        None => base.to_string(),
    }
}

/// Extract the latest user turn text from `angelX`'s conversation history so we
/// send only the operator's new prompt to `agy acp` (which owns its own history).
pub(crate) fn extract_latest_user_prompt(history: &[ChatMsg]) -> Option<String> {
    history
        .iter()
        .rev()
        .find(|m| m.role == ChatRole::User)
        .map(|m| m.content.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// UI route descriptor for an `agy acp` model seat in `Bag` / `/model`.
/// Structurally refuses raw `Club::respond` / `Club::chat` calls.
pub(crate) struct AgyAcpSeat {
    slot_label: String,
    model_base: String,
    description: String,
    effort_levels: Vec<String>,
    effort: Mutex<Option<String>>,
    revision: AtomicU64,
    usage: UsageCell,
    cache: CacheUsageCell,
}

impl AgyAcpSeat {
    pub(crate) fn new(
        slot_label: impl Into<String>,
        model_base: impl Into<String>,
        description: impl Into<String>,
        effort_levels: &[&str],
        default_effort: Option<&str>,
    ) -> Self {
        Self {
            slot_label: slot_label.into(),
            model_base: model_base.into(),
            description: description.into(),
            effort_levels: effort_levels.iter().map(|s| (*s).to_string()).collect(),
            effort: Mutex::new(default_effort.map(str::to_string)),
            revision: AtomicU64::new(0),
            usage: UsageCell::default(),
            cache: CacheUsageCell::default(),
        }
    }
}

impl Club for AgyAcpSeat {
    fn respond(&self, _prompt: &str) -> Result<String, String> {
        Err(AGY_PROXY_FORBIDDEN_ERR.to_string())
    }

    fn chat(&self, _messages: &[ChatMsg], _tools: &[ToolDef]) -> Result<ClubReply, String> {
        Err(AGY_PROXY_FORBIDDEN_ERR.to_string())
    }

    fn chat_streaming(
        &self,
        _messages: &[ChatMsg],
        _tools: &[ToolDef],
        _cancel: &AtomicBool,
        _on_delta: &mut dyn FnMut(StreamDelta),
    ) -> Result<ClubReply, String> {
        Err(AGY_PROXY_FORBIDDEN_ERR.to_string())
    }

    fn chat_streaming_with_effort(
        &self,
        _messages: &[ChatMsg],
        _tools: &[ToolDef],
        _effort: Option<&str>,
        _cancel: &AtomicBool,
        _on_delta: &mut dyn FnMut(StreamDelta),
    ) -> Result<ClubReply, String> {
        Err(AGY_PROXY_FORBIDDEN_ERR.to_string())
    }

    fn label(&self) -> &str {
        &self.slot_label
    }

    fn is_available(&self) -> bool {
        resolve_agy_bin().is_some()
    }

    fn model_identity(&self) -> Option<String> {
        Some(self.model_base.clone())
    }

    fn route_identity(&self) -> RouteIdentity {
        RouteIdentity {
            driver: AGY_ACP_DRIVER.to_string(),
            model: Some(self.model_base.clone()),
            reasoning_effort: self.reasoning_effort(),
        }
    }

    fn route_metadata(&self) -> RouteMetadata {
        RouteMetadata {
            description: Some(self.description.clone()),
            context_window: Some(GEMINI_4_CONTEXT_WINDOW),
            input_modalities: vec!["text".to_string(), "image".to_string()],
            speed_tiers: Vec::new(),
            reasoning_descriptions: Vec::new(),
            output_budget: OutputBudgetPolicy::ProviderNative,
            output_budget_provenance: Some("agy acp".to_string()),
        }
    }

    fn route_state_revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    fn reasoning_effort(&self) -> Option<String> {
        self.effort
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    fn reasoning_levels(&self) -> &[String] {
        &self.effort_levels
    }

    fn set_reasoning_effort(&self, effort: &str) -> Option<String> {
        let wanted = effort.trim();
        let matched = self
            .effort_levels
            .iter()
            .find(|l| l.eq_ignore_ascii_case(wanted))?
            .clone();
        *self.effort.lock().unwrap_or_else(|p| p.into_inner()) = Some(matched.clone());
        self.revision.fetch_add(1, Ordering::AcqRel);
        Some(matched)
    }

    fn token_usage(&self) -> Option<TokenUsage> {
        let u = self.usage.load();
        (u.turns > 0).then_some(u)
    }

    fn cache_usage(&self) -> CacheUsage {
        self.cache.load()
    }

    fn record_external_usage(
        &self,
        input: u64,
        output: u64,
        reasoning: u64,
        cached_read: u64,
        cached_write: u64,
    ) {
        self.usage.record_turn(input, output, reasoning);
        if cached_read > 0 {
            self.cache.add_read(cached_read);
        }
        if cached_write > 0 {
            self.cache.add_write(cached_write);
        }
    }
}

/// Build the `agy` agent seats exposed in `/model` when `agy` is installed.
pub(crate) fn agy_acp_seats() -> Vec<(String, Arc<dyn Club>, Arc<AtomicBool>)> {
    if !acp_enabled() {
        return Vec::new();
    }
    let seats: Vec<(&str, &str, &str, &[&str], Option<&str>)> = vec![
        (
            "agy:gemini-4-neon",
            "gemini-4-neon",
            "Antigravity ACP (unmodified `agy acp`) · Gemini 4 Neon",
            &["low", "medium", "high", "xhigh"],
            Some("high"),
        ),
        (
            "agy:gemini-4-hydrogen",
            "gemini-4-hydrogen",
            "Antigravity ACP (unmodified `agy acp`) · Gemini 4 Hydrogen",
            &["low", "medium", "high", "xhigh"],
            Some("high"),
        ),
        (
            "agy:gemini-4-carbon",
            "gemini-4-carbon",
            "Antigravity ACP (unmodified `agy acp`) · Gemini 4 Carbon",
            &["low", "medium", "high"],
            Some("medium"),
        ),
        (
            "agy:orchestrator-neon",
            "gemini-pro-orchestrator-neon",
            "Antigravity ACP (unmodified `agy acp`) · Orchestrator (Neon)",
            &[],
            None,
        ),
    ];

    seats
        .into_iter()
        .map(|(label, base, desc, levels, def_effort)| {
            let club: Arc<dyn Club> =
                Arc::new(AgyAcpSeat::new(label, base, desc, levels, def_effort));
            (label.to_string(), club, Arc::new(AtomicBool::new(true)))
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AcpTurnUsage {
    pub(crate) input_tokens: u64,
    pub(crate) output_tokens: u64,
    pub(crate) thought_tokens: u64,
    pub(crate) cached_read_tokens: u64,
    pub(crate) cached_write_tokens: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct AcpTurnOutput {
    pub(crate) reply: String,
    pub(crate) stop_reason: String,
    pub(crate) usage: AcpTurnUsage,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) session_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AcpUpdateAction {
    Token(String),
    Reasoning(String),
    ToolCall {
        id: String,
        name: String,
        summary: String,
    },
    ToolResult {
        id: String,
        name: String,
        summary: String,
        succeeded: bool,
    },
    Heartbeat,
}

/// Parse an ACP `session/update` params object into a UI action.
pub(crate) fn parse_acp_update(params: &Value) -> Option<AcpUpdateAction> {
    let update = params.get("update")?;
    let kind = update.get("sessionUpdate").and_then(Value::as_str)?;
    match kind {
        "agent_message_chunk" => {
            let text = update
                .get("content")
                .and_then(|c| c.get("text"))
                .and_then(Value::as_str)?;
            (!text.is_empty()).then(|| AcpUpdateAction::Token(text.to_string()))
        }
        "agent_thought_chunk" => {
            let text = update
                .get("content")
                .and_then(|c| c.get("text"))
                .and_then(Value::as_str)?;
            (!text.is_empty()).then(|| AcpUpdateAction::Reasoning(text.to_string()))
        }
        "tool_call" => {
            let id = update
                .get("toolCallId")
                .and_then(Value::as_str)
                .unwrap_or("agy_call")
                .to_string();
            let name = update
                .get("name")
                .and_then(Value::as_str)
                .or_else(|| update.get("kind").and_then(Value::as_str))
                .unwrap_or("agy_tool")
                .to_string();
            let summary = update
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| name.clone());
            Some(AcpUpdateAction::ToolCall { id, name, summary })
        }
        "tool_call_update" => {
            let status = update.get("status").and_then(Value::as_str).unwrap_or("");
            if !matches!(status, "completed" | "failed" | "cancelled") {
                return Some(AcpUpdateAction::Heartbeat);
            }
            let id = update
                .get("toolCallId")
                .and_then(Value::as_str)
                .unwrap_or("agy_call")
                .to_string();
            let name = update
                .get("name")
                .and_then(Value::as_str)
                .or_else(|| update.get("kind").and_then(Value::as_str))
                .unwrap_or("agy_tool")
                .to_string();
            let title = update
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&name);
            let output_snippet = update
                .get("rawOutput")
                .and_then(|o| {
                    o.get("output")
                        .and_then(Value::as_str)
                        .or_else(|| o.as_str())
                })
                .or_else(|| {
                    update
                        .get("content")
                        .and_then(Value::as_array)
                        .and_then(|arr| arr.first())
                        .and_then(|item| {
                            item.get("content")
                                .and_then(|c| c.get("text"))
                                .and_then(Value::as_str)
                                .or_else(|| item.get("text").and_then(Value::as_str))
                        })
                })
                .map(str::trim)
                .unwrap_or("");
            let summary = if output_snippet.is_empty() {
                format!("{title} ({status})")
            } else {
                let first_line = output_snippet.lines().next().unwrap_or("");
                let clipped: String = first_line.chars().take(120).collect();
                format!("{title} · {clipped}")
            };
            Some(AcpUpdateAction::ToolResult {
                id,
                name,
                summary,
                succeeded: status == "completed",
            })
        }
        "usage_update"
        | "session_info_update"
        | "plan"
        | "config_option_update"
        | "available_commands_update" => Some(AcpUpdateAction::Heartbeat),
        _ => None,
    }
}

/// Choose the ACP `optionId` matching an operator's `approval::Decision`.
pub(crate) fn choose_permission_option(params: &Value, decision: Decision) -> Option<String> {
    let options = params.get("options")?.as_array()?;
    let find_kind = |wanted: &[&str]| {
        wanted.iter().find_map(|w| {
            options.iter().find_map(|opt| {
                let kind = opt.get("kind").and_then(Value::as_str).unwrap_or("");
                let id = opt.get("optionId").and_then(Value::as_str)?;
                kind.eq_ignore_ascii_case(w).then(|| id.to_string())
            })
        })
    };
    match decision {
        Decision::Approve => find_kind(&["allow_once", "allow_always"]),
        Decision::ApproveAll => find_kind(&["allow_always", "allow_once"]),
        Decision::Deny => find_kind(&["reject_once", "reject_always"]),
    }
}

fn format_permission_prompt(params: &Value) -> (String, String) {
    let tc = params.get("toolCall");
    let name = tc
        .and_then(|t| t.get("name").and_then(Value::as_str))
        .or_else(|| tc.and_then(|t| t.get("kind").and_then(Value::as_str)))
        .unwrap_or("agy_action");
    let title = tc
        .and_then(|t| t.get("title").and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(name);
    let prompt = format!("agy acp requests permission · {name}: {title}");
    let scope = format!("agy-acp:{name}");
    (prompt, scope)
}

fn parse_acp_usage(result: &Value) -> AcpTurnUsage {
    let Some(u) = result.get("usage") else {
        return AcpTurnUsage::default();
    };
    AcpTurnUsage {
        input_tokens: u.get("inputTokens").and_then(Value::as_u64).unwrap_or(0),
        output_tokens: u.get("outputTokens").and_then(Value::as_u64).unwrap_or(0),
        thought_tokens: u.get("thoughtTokens").and_then(Value::as_u64).unwrap_or(0),
        cached_read_tokens: u
            .get("cachedReadTokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        cached_write_tokens: u
            .get("cachedWriteTokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
    }
}

struct LiveAcpProcess {
    workspace: PathBuf,
    child: Child,
    stdin: ChildStdin,
    line_rx: mpsc::Receiver<String>,
    stderr_buf: Arc<Mutex<String>>,
    next_id: u64,
    session_id: String,
    current_model_id: Option<String>,
}

impl LiveAcpProcess {
    fn spawn(bin: &Path, workspace: &Path) -> Result<Self, String> {
        let mut child = Command::new(bin)
            .arg("acp")
            .current_dir(workspace)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("agy acp: failed to spawn {}: {e}", bin.display()))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "agy acp: failed to capture stdin".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "agy acp: failed to capture stdout".to_string())?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| "agy acp: failed to capture stderr".to_string())?;

        let (line_tx, line_rx) = mpsc::channel::<String>();
        let _ = std::thread::Builder::new()
            .name("agy-acp-stdout".into())
            .spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    if line_tx.send(line).is_err() {
                        break;
                    }
                }
            });

        let stderr_buf = Arc::new(Mutex::new(String::new()));
        let stderr_clone = Arc::clone(&stderr_buf);
        let _ = std::thread::Builder::new()
            .name("agy-acp-stderr".into())
            .spawn(move || {
                let mut reader = stderr;
                let mut chunk = [0u8; 1024];
                loop {
                    match reader.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let text = String::from_utf8_lossy(&chunk[..n]);
                            let mut guard = stderr_clone.lock().unwrap_or_else(|p| p.into_inner());
                            if guard.len() < MAX_STDERR_BYTES {
                                let room = MAX_STDERR_BYTES - guard.len();
                                guard.push_str(&text[..text.len().min(room)]);
                            }
                        }
                    }
                }
            });

        let mut proc = Self {
            workspace: workspace.to_path_buf(),
            child,
            stdin,
            line_rx,
            stderr_buf,
            next_id: 1,
            session_id: String::new(),
            current_model_id: None,
        };

        proc.handshake()?;
        Ok(proc)
    }

    fn send_json(&mut self, msg: &Value) -> Result<(), String> {
        let mut line = serde_json::to_string(msg)
            .map_err(|e| format!("agy acp: serialize jsonrpc failed: {e}"))?;
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|()| self.stdin.flush())
            .map_err(|e| format!("agy acp: write stdin failed: {e}"))
    }

    fn next_request_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    fn stderr_snippet(&self) -> String {
        self.stderr_buf
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .trim()
            .to_string()
    }

    fn call_simple(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        let req_id = self.next_request_id();
        self.send_json(&json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": method,
            "params": params,
        }))?;

        let deadline = Instant::now() + timeout;
        loop {
            let now = Instant::now();
            if now >= deadline {
                return Err(format!(
                    "agy acp: {method} timed out after {}s",
                    timeout.as_secs()
                ));
            }
            let wait = (deadline - now).min(Duration::from_millis(100));
            match self.line_rx.recv_timeout(wait) {
                Ok(line) => {
                    let Ok(msg) = serde_json::from_str::<Value>(line.trim()) else {
                        continue;
                    };
                    if msg.get("id").and_then(Value::as_u64) == Some(req_id) {
                        if let Some(err) = msg.get("error") {
                            let code = err.get("code").and_then(Value::as_i64).unwrap_or(-1);
                            let message = err
                                .get("message")
                                .and_then(Value::as_str)
                                .unwrap_or("unknown ACP error");
                            if code == -32000 {
                                return Err(format!(
                                    "agy acp authentication required: {message}. Sign in once with `agy` or `agy acp --login`."
                                ));
                            }
                            return Err(format!("agy acp {method} error ({code}): {message}"));
                        }
                        return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    let err = self.stderr_snippet();
                    return Err(if err.is_empty() {
                        format!("agy acp exited during {method}")
                    } else {
                        format!("agy acp exited during {method}: {err}")
                    });
                }
            }
        }
    }

    fn handshake(&mut self) -> Result<(), String> {
        let _init = self.call_simple(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {},
                "clientInfo": {
                    "name": "angelX",
                    "version": env!("CARGO_PKG_VERSION"),
                }
            }),
            INIT_TIMEOUT,
        )?;

        let session = self.call_simple(
            "session/new",
            json!({
                "cwd": self.workspace.to_string_lossy(),
                "mcpServers": [],
            }),
            INIT_TIMEOUT,
        )?;

        let sid = session
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "agy acp: session/new response missing sessionId".to_string())?
            .to_string();
        self.session_id = sid;
        self.current_model_id = session
            .get("models")
            .and_then(|m| m.get("currentModelId"))
            .and_then(Value::as_str)
            .map(str::to_string);
        Ok(())
    }

    fn ensure_model(&mut self, model_id: &str) -> Result<(), String> {
        if self.current_model_id.as_deref() == Some(model_id) {
            return Ok(());
        }
        self.call_simple(
            "session/set_model",
            json!({
                "sessionId": self.session_id,
                "modelId": model_id,
            }),
            INIT_TIMEOUT,
        )?;
        self.current_model_id = Some(model_id.to_string());
        Ok(())
    }

    fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn run_prompt(
        &mut self,
        model_id: &str,
        prompt: &str,
        cancel: &AtomicBool,
        events: &mpsc::Sender<TurnEvent>,
    ) -> Result<AcpTurnOutput, String> {
        self.ensure_model(model_id)?;

        let req_id = self.next_request_id();
        self.send_json(&json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": "session/prompt",
            "params": {
                "sessionId": self.session_id,
                "prompt": [{"type": "text", "text": prompt}],
            }
        }))?;

        let mut answer = String::new();
        let mut completed_tools: HashSet<String> = HashSet::new();
        let mut cancel_sent_at: Option<Instant> = None;

        loop {
            if cancel.load(Ordering::Acquire) {
                if cancel_sent_at.is_none() {
                    let _ = self.send_json(&json!({
                        "jsonrpc": "2.0",
                        "method": "session/cancel",
                        "params": {"sessionId": self.session_id},
                    }));
                    cancel_sent_at = Some(Instant::now());
                } else if let Some(sent) = cancel_sent_at
                    && sent.elapsed() >= CANCEL_SETTLE_TIMEOUT
                {
                    return Err("agy acp turn cancelled".to_string());
                }
            }

            match self.line_rx.recv_timeout(Duration::from_millis(50)) {
                Ok(line) => {
                    let Ok(msg) = serde_json::from_str::<Value>(line.trim()) else {
                        continue;
                    };

                    // Final response to our session/prompt request.
                    if msg.get("id").and_then(Value::as_u64) == Some(req_id) {
                        if let Some(err) = msg.get("error") {
                            let code = err.get("code").and_then(Value::as_i64).unwrap_or(-1);
                            let message = err
                                .get("message")
                                .and_then(Value::as_str)
                                .unwrap_or("unknown ACP error");
                            return Err(format!("agy acp error ({code}): {message}"));
                        }
                        let result = msg.get("result").cloned().unwrap_or(Value::Null);
                        let stop_reason = result
                            .get("stopReason")
                            .and_then(Value::as_str)
                            .unwrap_or("end_turn")
                            .to_string();
                        let usage = parse_acp_usage(&result);
                        return Ok(AcpTurnOutput {
                            reply: answer,
                            stop_reason,
                            usage,
                            session_id: self.session_id.clone(),
                        });
                    }

                    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
                    match method {
                        "session/update" => {
                            if let Some(params) = msg.get("params")
                                && let Some(action) = parse_acp_update(params)
                            {
                                match action {
                                    AcpUpdateAction::Token(text) => {
                                        answer.push_str(&text);
                                        let _ = events.send(TurnEvent::Token(text));
                                    }
                                    AcpUpdateAction::Reasoning(text) => {
                                        let _ = events.send(TurnEvent::Reasoning(text));
                                    }
                                    AcpUpdateAction::ToolCall { id, name, summary } => {
                                        let _ = events.send(TurnEvent::ToolCall {
                                            id: ToolEventId(id),
                                            name,
                                            args_summary: summary,
                                        });
                                    }
                                    AcpUpdateAction::ToolResult {
                                        id,
                                        name,
                                        summary,
                                        succeeded,
                                    } => {
                                        if completed_tools.insert(id.clone()) {
                                            let outcome = ToolOutcome {
                                                execution: if succeeded {
                                                    ExecutionOutcome::Succeeded
                                                } else {
                                                    ExecutionOutcome::Failed
                                                },
                                                verification:
                                                    crate::telemetry::VerificationOutcome::NotApplicable,
                                            };
                                            let _ = events.send(TurnEvent::ToolResult {
                                                id: ToolEventId(id),
                                                name,
                                                summary,
                                                outcome,
                                            });
                                        }
                                    }
                                    AcpUpdateAction::Heartbeat => {
                                        let _ = events.send(TurnEvent::Heartbeat);
                                    }
                                }
                            }
                        }
                        "session/request_permission" => {
                            let Some(perm_id) = msg.get("id").cloned() else {
                                continue;
                            };
                            let params = msg.get("params").cloned().unwrap_or(Value::Null);
                            let response = if cancel.load(Ordering::Acquire) {
                                json!({
                                    "jsonrpc": "2.0",
                                    "id": perm_id,
                                    "result": {"outcome": {"outcome": "cancelled"}}
                                })
                            } else {
                                let (prompt_text, scope_key) = format_permission_prompt(&params);
                                let _ = events.send(TurnEvent::Notice(prompt_text.clone()));
                                let decision = approval::ask(
                                    ApprovalScope::ActionBatch(scope_key),
                                    &prompt_text,
                                );
                                if cancel.load(Ordering::Acquire) {
                                    json!({
                                        "jsonrpc": "2.0",
                                        "id": perm_id,
                                        "result": {"outcome": {"outcome": "cancelled"}}
                                    })
                                } else {
                                    match choose_permission_option(&params, decision) {
                                        Some(option_id) => json!({
                                            "jsonrpc": "2.0",
                                            "id": perm_id,
                                            "result": {
                                                "outcome": {
                                                    "outcome": "selected",
                                                    "optionId": option_id,
                                                }
                                            }
                                        }),
                                        None => json!({
                                            "jsonrpc": "2.0",
                                            "id": perm_id,
                                            "result": {"outcome": {"outcome": "cancelled"}}
                                        }),
                                    }
                                }
                            };
                            self.send_json(&response)?;
                        }
                        _ => {}
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    let err = self.stderr_snippet();
                    return Err(if err.is_empty() {
                        "agy acp process exited unexpectedly".to_string()
                    } else {
                        format!("agy acp process exited unexpectedly: {err}")
                    });
                }
            }
        }
    }
}

impl Drop for LiveAcpProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Shared handle to the live unmodified `agy acp` subprocess owned by the cockpit.
#[derive(Clone, Default)]
pub(crate) struct AgyAcpSession {
    inner: Arc<Mutex<Option<LiveAcpProcess>>>,
    bin_override: Option<PathBuf>,
}

impl AgyAcpSession {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    #[cfg(test)]
    pub(crate) fn with_bin(bin: PathBuf) -> Self {
        Self {
            inner: Arc::new(Mutex::new(None)),
            bin_override: Some(bin),
        }
    }

    /// Close and reap any active `agy acp` session (called on `/new`, `/clear`, `/cd`).
    pub(crate) fn reset(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            *guard = None;
        }
    }

    fn resolve_bin(&self) -> Result<PathBuf, String> {
        if let Some(bin) = &self.bin_override {
            return Ok(bin.clone());
        }
        resolve_agy_bin().ok_or_else(|| {
            "agy acp: 'agy' CLI not found on PATH (or set ANGEL_AGY_BIN)".to_string()
        })
    }

    pub(crate) fn run_turn(
        &self,
        workspace: &Path,
        model_id: &str,
        prompt: &str,
        cancel: &AtomicBool,
        events: &mpsc::Sender<TurnEvent>,
    ) -> Result<AcpTurnOutput, String> {
        let mut guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let needs_respawn = match guard.as_mut() {
            None => true,
            Some(proc) => proc.workspace != workspace || !proc.is_alive(),
        };
        if needs_respawn {
            *guard = None;
            let bin = self.resolve_bin()?;
            let _ = events.send(TurnEvent::Notice(format!(
                "starting unmodified agy acp session ({model_id})…"
            )));
            *guard = Some(LiveAcpProcess::spawn(&bin, workspace)?);
        }

        let proc = guard.as_mut().expect("live agy acp process");
        let result = proc.run_prompt(model_id, prompt, cancel, events);
        if result.is_err() && !proc.is_alive() {
            *guard = None;
        }
        result
    }
}

#[cfg(test)]
#[path = "../../../tests/cockpit/agent/agy_acp__tests.rs"]
mod tests;
