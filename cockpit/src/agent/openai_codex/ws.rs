//! Persistent OpenAI Responses WebSocket transport (`responses_websockets=2026-02-06`)
//! with incremental `previous_response_id` chaining and sticky cookie capture.
//!
//! Keeps one `wss://` connection pinned to the same ChatGPT/Codex backend replica
//! across hops in a session, avoiding per-hop TLS + Cloudflare reconnect overhead
//! and preserving prompt-cache locality (~90%+ hit rate). Falls back cleanly to
//! HTTP SSE (with captured sticky cookies) on any handshake or pre-output failure.

use super::events::{ParsedResponsesLine, ResponseEvent, ResponseToolCalls};
use super::{CodexClub, ORIGINATOR, RESPONSES_URL, attempts, observe_responses_event, observe_responses_line, replay};
use crate::agent::club::{
    ClubReply, STREAM_INTERRUPTED_SUFFIX, StreamDelta, ToolCall, ToolDef, mark_stream_interrupted,
    mark_truncated,
};
use angel_serve::client::{Trust, WsClient};
use angel_serve::ws::{Message, PING, code};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const WS_BETA_HEADER: &str = "responses_websockets=2026-02-06";
const WS_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const WS_RECV_SLICE: Duration = Duration::from_millis(200);
const WS_MAX_MESSAGE_BYTES: usize = 32 * 1024 * 1024;
const WS_IDLE_RECONNECT_SECS: u64 = 240;
const WS_MAX_CONN_AGE_SECS: u64 = 45 * 60;
const WS_PING_INTERVAL: Duration = Duration::from_secs(20);
const WS_MAX_MISSED_PONGS: u32 = 3;
#[cfg(target_os = "linux")]
const WS_TCP_KEEPIDLE_SECS: libc::c_int = 20;
#[cfg(target_os = "linux")]
const WS_TCP_KEEPINTVL_SECS: libc::c_int = 10;
#[cfg(target_os = "linux")]
const WS_TCP_KEEPCNT: libc::c_int = 3;
#[cfg(target_os = "linux")]
const WS_TCP_USER_TIMEOUT_MS: libc::c_int = 45_000;

pub(super) struct WsSession {
    url: String,
    client: WsClient,
    created_at: Instant,
    last_activity: Instant,
    pong_supported: bool,
    chain: Option<WsChainState>,
}

fn should_drop_cached_session(
    existing_url: &str,
    ws_url: &str,
    idle: Duration,
    age: Duration,
) -> bool {
    let idle_limit = crate::agent::club::env_secs("ANGEL_OPENAI_WS_IDLE_SECS", WS_IDLE_RECONNECT_SECS);
    let max_age = crate::agent::club::env_secs("ANGEL_OPENAI_WS_MAX_AGE_SECS", WS_MAX_CONN_AGE_SECS);
    existing_url != ws_url
        || (!idle_limit.is_zero() && idle >= idle_limit)
        || (!max_age.is_zero() && age >= max_age)
}

struct WsKeepalive {
    interval: Duration,
    max_missed_pongs: u32,
    last_rx: Instant,
    last_ping_sent: Option<Instant>,
    unanswered_pings: u32,
    ping_seq: u64,
}

#[derive(Debug, PartialEq, Eq)]
enum KeepaliveAction {
    Wait,
    SendPing(u64),
    Dead(u32),
}

impl WsKeepalive {
    fn new(now: Instant, interval: Duration, max_missed_pongs: u32) -> Self {
        Self {
            interval,
            max_missed_pongs,
            last_rx: now,
            last_ping_sent: None,
            unanswered_pings: 0,
            ping_seq: 0,
        }
    }

    fn note_rx(&mut self, now: Instant) {
        self.last_rx = now;
        self.last_ping_sent = None;
        self.unanswered_pings = 0;
    }

    fn poll_idle(&mut self, now: Instant, pong_supported: bool) -> KeepaliveAction {
        if now.saturating_duration_since(self.last_rx) < self.interval {
            return KeepaliveAction::Wait;
        }
        if self
            .last_ping_sent
            .is_some_and(|sent| now.saturating_duration_since(sent) < self.interval)
        {
            return KeepaliveAction::Wait;
        }
        if pong_supported && self.unanswered_pings >= self.max_missed_pongs {
            return KeepaliveAction::Dead(self.unanswered_pings);
        }
        self.ping_seq = self.ping_seq.wrapping_add(1);
        self.last_ping_sent = Some(now);
        self.unanswered_pings = self.unanswered_pings.saturating_add(1);
        KeepaliveAction::SendPing(self.ping_seq)
    }
}

#[cfg(unix)]
fn configure_ws_tcp_keepalive(stream: &std::net::TcpStream) {
    use std::os::fd::AsRawFd;
    let fd = stream.as_raw_fd();
    unsafe {
        let on: libc::c_int = 1;
        let _ = libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_KEEPALIVE,
            (&raw const on).cast(),
            std::mem::size_of_val(&on) as libc::socklen_t,
        );
        #[cfg(target_os = "linux")]
        {
            let idle = WS_TCP_KEEPIDLE_SECS;
            let intvl = WS_TCP_KEEPINTVL_SECS;
            let cnt = WS_TCP_KEEPCNT;
            let user_timeout = WS_TCP_USER_TIMEOUT_MS;
            let _ = libc::setsockopt(
                fd,
                libc::IPPROTO_TCP,
                libc::TCP_KEEPIDLE,
                (&raw const idle).cast(),
                std::mem::size_of_val(&idle) as libc::socklen_t,
            );
            let _ = libc::setsockopt(
                fd,
                libc::IPPROTO_TCP,
                libc::TCP_KEEPINTVL,
                (&raw const intvl).cast(),
                std::mem::size_of_val(&intvl) as libc::socklen_t,
            );
            let _ = libc::setsockopt(
                fd,
                libc::IPPROTO_TCP,
                libc::TCP_KEEPCNT,
                (&raw const cnt).cast(),
                std::mem::size_of_val(&cnt) as libc::socklen_t,
            );
            let _ = libc::setsockopt(
                fd,
                libc::IPPROTO_TCP,
                libc::TCP_USER_TIMEOUT,
                (&raw const user_timeout).cast(),
                std::mem::size_of_val(&user_timeout) as libc::socklen_t,
            );
        }
    }
}

#[cfg(not(unix))]
fn configure_ws_tcp_keepalive(_stream: &std::net::TcpStream) {}

struct WsChainState {
    response_id: String,
    header_hash: [u8; 32],
    input_hashes: Vec<[u8; 32]>,
    emitted_call_ids: Vec<String>,
    emitted_has_text: bool,
}

pub(super) enum WsOutcome {
    Reply(ClubReply),
    Error(String),
    Fallback(String),
}

const CODEX_CACHE_BASE_INSTRUCTIONS: &str =
    "Be concise, fast, and exact. Emit no narration between tool calls.";

/// On ChatGPT OAuth `chatgpt.com/backend-api/codex/responses`, large custom
/// top-level `instructions` strings do not prefix-cache (`0%` cached on every
/// hop), whereas placing them in `input[0]` as `role: "developer"` with a short
/// constant `instructions` caches at ~90%+ across hops.
pub(super) fn promote_codex_instructions_for_cache(body: &mut Value) {
    let Some(obj) = body.as_object_mut() else {
        return;
    };
    let Some(instr) = obj.get("instructions").and_then(Value::as_str) else {
        return;
    };
    if instr.len() <= 128 {
        return;
    }
    let dev_text = instr.to_string();
    obj.insert(
        "instructions".to_string(),
        Value::String(CODEX_CACHE_BASE_INSTRUCTIONS.to_string()),
    );
    let dev_item = serde_json::json!({
        "type": "message",
        "role": "developer",
        "content": [{
            "type": "input_text",
            "text": dev_text,
        }],
    });
    if let Some(arr) = obj.get_mut("input").and_then(Value::as_array_mut) {
        arr.insert(0, dev_item);
    } else {
        obj.insert("input".to_string(), Value::Array(vec![dev_item]));
    }
}

pub(super) fn should_promote_developer_cache(club: &CodexClub, responses_url: &str) -> bool {
    club.api_key.is_none()
        && crate::agent::harness::env_flag("ANGEL_OPENAI_DEVELOPER_CACHE", true)
        && (responses_url == RESPONSES_URL
            || responses_url.starts_with("https://chatgpt.com/")
            || responses_url.starts_with("wss://chatgpt.com/"))
}

pub(super) fn should_use_ws(club: &CodexClub, responses_url: &str) -> bool {
    if responses_url.starts_with("wss://") || responses_url.starts_with("ws://") {
        return true;
    }
    if club.api_key.is_some() {
        return false;
    }
    if !crate::agent::harness::env_flag("ANGEL_OPENAI_WS", true) {
        return false;
    }
    responses_url == RESPONSES_URL
        || responses_url.starts_with("https://chatgpt.com/")
        || crate::agent::harness::env_flag("ANGEL_OPENAI_WS_FORCE", false)
}

pub(super) fn to_ws_url(url: &str) -> Option<String> {
    if url.starts_with("wss://") || url.starts_with("ws://") {
        Some(url.to_string())
    } else if let Some(rest) = url.strip_prefix("https://") {
        Some(format!("wss://{rest}"))
    } else if let Some(rest) = url.strip_prefix("http://") {
        Some(format!("ws://{rest}"))
    } else {
        None
    }
}

pub(super) fn absorb_set_cookie_value(jar: &mut BTreeMap<String, String>, raw: &str) {
    let pair = raw.split(';').next().unwrap_or("").trim();
    let Some((name, value)) = pair.split_once('=') else {
        return;
    };
    let name = name.trim();
    let value = value.trim();
    if name.is_empty() || name.contains(['\r', '\n']) || value.contains(['\r', '\n']) {
        return;
    }
    if value.is_empty() {
        jar.remove(name);
    } else {
        jar.insert(name.to_string(), value.to_string());
    }
}

pub(super) fn cookie_header(jar: &BTreeMap<String, String>) -> Option<String> {
    if jar.is_empty() {
        return None;
    }
    let mut out = String::new();
    for (idx, (k, v)) in jar.iter().enumerate() {
        if idx > 0 {
            out.push_str("; ");
        }
        out.push_str(k);
        out.push('=');
        out.push_str(v);
    }
    Some(out)
}

fn sha256_json(value: &Value) -> [u8; 32] {
    struct HashWriter(ring::digest::Context);
    impl std::io::Write for HashWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut w = HashWriter(ring::digest::Context::new(&ring::digest::SHA256));
    let _ = serde_json::to_writer(&mut w, value);
    w.0.finish().as_ref().try_into().unwrap()
}

fn compute_header_hash(body: &Value) -> [u8; 32] {
    let mut header = body.clone();
    if let Some(obj) = header.as_object_mut() {
        obj.remove("input");
        obj.remove("stream");
        obj.remove("type");
        obj.remove("previous_response_id");
    }
    sha256_json(&header)
}

fn compute_input_hashes(body: &Value) -> Vec<[u8; 32]> {
    body.get("input")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().map(sha256_json).collect())
        .unwrap_or_default()
}

/// If `body` is a clean single-hop continuation of `chain`, returns the slice of
/// trailing client-side items (`function_call_output` / new `user` messages) that
/// should be sent alongside `previous_response_id`.
fn incremental_delta<'a>(
    chain: &WsChainState,
    header_hash: &[u8; 32],
    input: &'a [Value],
    input_hashes: &[[u8; 32]],
) -> Option<&'a [Value]> {
    if chain.header_hash != *header_hash {
        return None;
    }
    let prefix_len = chain.input_hashes.len();
    if input_hashes.len() <= prefix_len || input_hashes[..prefix_len] != chain.input_hashes[..] {
        return None;
    }
    let mut idx = prefix_len;
    while idx < input.len()
        && matches!(
            input[idx].get("type").and_then(Value::as_str),
            Some("reasoning" | "compaction")
        )
    {
        idx += 1;
    }
    if chain.emitted_has_text {
        if idx < input.len()
            && input[idx].get("type").and_then(Value::as_str) == Some("message")
            && input[idx].get("role").and_then(Value::as_str) == Some("assistant")
        {
            idx += 1;
        } else {
            return None;
        }
    }
    for expected_id in &chain.emitted_call_ids {
        let item = input.get(idx)?;
        if item.get("type").and_then(Value::as_str) != Some("function_call")
            || item.get("call_id").and_then(Value::as_str) != Some(expected_id.as_str())
        {
            return None;
        }
        idx += 1;
    }
    if idx >= input.len() {
        return None;
    }
    // Every trailing item must be a new client-side input (tool output or user message).
    for item in &input[idx..] {
        let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
        let role = item.get("role").and_then(Value::as_str).unwrap_or("");
        if kind == "function_call" || (kind == "message" && role == "assistant") {
            return None;
        }
    }
    Some(&input[idx..])
}

fn build_ws_create_frame(body: &Value, prev_id: Option<&str>, delta: Option<&[Value]>) -> Value {
    let mut frame = body.clone();
    if let Some(obj) = frame.as_object_mut() {
        obj.remove("stream");
        obj.insert("type".to_string(), Value::String("response.create".to_string()));
        if let (Some(rid), Some(delta_items)) = (prev_id, delta) {
            obj.insert(
                "previous_response_id".to_string(),
                Value::String(rid.to_string()),
            );
            obj.insert("input".to_string(), Value::Array(delta_items.to_vec()));
        }
    }
    frame
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_ws_request(
    club: &CodexClub,
    responses_url: &str,
    token: &str,
    account: &str,
    turn_key: Option<[u8; 32]>,
    sticky_turn_state: Option<&str>,
    body: &Value,
    messages: &[crate::agent::club::ChatMsg],
    tools: &[ToolDef],
    wire_output_cap: Option<u64>,
    wire_output_budget: crate::agent::club::OutputBudgetPolicy,
    attempt: &mut attempts::Attempt<'_>,
    cancel: &AtomicBool,
    on_delta: &mut dyn FnMut(StreamDelta),
    wire: &crate::agent::club::wire_log::WireCall,
) -> WsOutcome {
    let Some(ws_url) = to_ws_url(responses_url) else {
        return WsOutcome::Fallback("non-http/ws responses url".into());
    };
    let Ok(mut session_guard) = club.ws_session.lock() else {
        return WsOutcome::Fallback("ws session mutex poisoned".into());
    };
    // Drop stale, aged (before 60m server cap), or wrong-url connections proactively.
    if let Some(existing) = session_guard.as_ref()
        && should_drop_cached_session(
            &existing.url,
            &ws_url,
            existing.last_activity.elapsed(),
            existing.created_at.elapsed(),
        )
    {
        if let Some(mut old) = session_guard.take() {
            old.client.close(code::NORMAL);
        }
    }

    let header_hash = compute_header_hash(body);
    let input_hashes = compute_input_hashes(body);
    let input_slice = body
        .get("input")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    // Allow at most 2 attempts inside WS: (1) incremental/reused socket,
    // (2) fresh socket or full-input retry if previous_response_id was rejected before any output.
    for ws_try in 0..2 {
        if cancel.load(Ordering::Relaxed) {
            attempt.outcome("cancelled");
            return WsOutcome::Reply(ClubReply::Text(String::new()));
        }
        let mut sess = match session_guard.take() {
            Some(sess) => sess,
            None => match connect_ws(club, &ws_url, token, account, turn_key, sticky_turn_state) {
                Ok(sess) => {
                    wire.note("ws_connect", &format!("connected {ws_url}"));
                    sess
                }
                Err(err) => {
                    wire.note("ws_fallback", &format!("connect failed: {err}"));
                    return WsOutcome::Fallback(err);
                }
            },
        };
        let (used_prev_id, frame) = if let Some(chain) = sess.chain.as_ref()
            && let Some(delta) = incremental_delta(chain, &header_hash, input_slice, &input_hashes)
        {
            wire.note(
                "ws_chain",
                &format!(
                    "previous_response_id={} delta_items={}/{}",
                    chain.response_id,
                    delta.len(),
                    input_slice.len()
                ),
            );
            (
                true,
                build_ws_create_frame(body, Some(&chain.response_id), Some(delta)),
            )
        } else {
            (false, build_ws_create_frame(body, None, None))
        };

        let frame_text = match serde_json::to_string(&frame) {
            Ok(s) => s,
            Err(e) => {
                *session_guard = Some(sess);
                return WsOutcome::Fallback(format!("encode ws frame: {e}"));
            }
        };
        if let Err(err) = sess.client.send_text(&frame_text) {
            wire.note("ws_send_err", &format!("{err}"));
            sess.client.close(code::GOING_AWAY);
            if ws_try == 0 {
                continue;
            }
            return WsOutcome::Fallback(format!("ws send failed: {err}"));
        }
        sess.last_activity = Instant::now();
        wire.phase("streaming");
        attempt.outcome("interrupted");

        let mut content = String::new();
        let mut emitted_any = false;
        let mut tool_calls = ResponseToolCalls::default();
        let mut replay_items = replay::ReplayItems::default();
        let mut saw_done = false;
        let mut completed_response_id: Option<String> = None;
        let mut last_meaningful = Instant::now();
        let mut keepalive = WsKeepalive::new(Instant::now(), WS_PING_INTERVAL, WS_MAX_MISSED_PONGS);
        let mut retry_ws_full = false;
        let mut transport_broken: Option<String> = None;

        loop {
            if cancel.load(Ordering::Relaxed) {
                attempt.outcome("cancelled");
                // Close socket so cancelled server response doesn't pollute next hop.
                sess.client.close(code::NORMAL);
                return WsOutcome::Reply(ClubReply::Text(content));
            }
            if club.api_controls.is_some()
                && crate::agent::harness::formation_budget::request_wall_remaining()
                    .is_some_and(|remaining| remaining.is_zero())
            {
                sess.client.close(code::NORMAL);
                return WsOutcome::Error("graph request deadline reached".into());
            }
            if club.stream_stall_secs > 0
                && last_meaningful.elapsed() >= Duration::from_secs(club.stream_stall_secs)
            {
                attempt.outcome("stalled");
                sess.client.close(code::GOING_AWAY);
                return WsOutcome::Error(format!(
                    "stream stalled: no progress for {}s on {}",
                    club.stream_stall_secs, club.model
                ));
            }

            let msg = match sess.client.recv(WS_RECV_SLICE) {
                Ok(Some(m)) => {
                    let now = Instant::now();
                    sess.last_activity = now;
                    keepalive.note_rx(now);
                    m
                }
                Ok(None) => {
                    match keepalive.poll_idle(Instant::now(), sess.pong_supported) {
                        KeepaliveAction::Wait => continue,
                        KeepaliveAction::SendPing(seq) => {
                            if let Err(err) = sess.client.send_frame(PING, &seq.to_le_bytes()) {
                                transport_broken = Some(format!("ws ping send error: {err}"));
                                break;
                            }
                            continue;
                        }
                        KeepaliveAction::Dead(missed) => {
                            let msg = format!("no pong after {missed} consecutive pings");
                            wire.note("ws_ping_timeout", &msg);
                            transport_broken = Some(format!("ws ping timeout: {msg}"));
                            break;
                        }
                    }
                }
                Err(err) => {
                    transport_broken = Some(format!("ws recv error: {err}"));
                    break;
                }
            };
            let line = match msg {
                Message::Text(text) => text,
                Message::Close(c) => {
                    transport_broken = Some(format!("ws closed by server ({c:?})"));
                    break;
                }
                Message::Pong(_) => {
                    if !sess.pong_supported {
                        sess.pong_supported = true;
                        wire.note("ws_pong", "peer answered keepalive ping");
                    }
                    continue;
                }
                Message::Ping(_) | Message::Binary(_) => continue,
            };

            wire.bytes(line.len() + 1);
            attempt.add_response_bytes(line.len() + 1);
            let parsed = ParsedResponsesLine::new_ws(&line);

            // Capture metadata headers (`x-codex-turn-state`) and `response.id` from WS frames.
            if let Some(v) = parsed.value.as_ref() {
                let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
                if kind == "codex.response.metadata" {
                    if let Some(key) = turn_key
                        && let Some(state) = v
                            .pointer("/headers/x-codex-turn-state")
                            .or_else(|| v.pointer("/turn_state"))
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        && let Ok(mut guard) = club.turn_state.lock()
                    {
                        *guard = Some((key, state.to_string()));
                    }
                } else if matches!(kind, "response.created" | "response.completed") {
                    if let Some(rid) = v
                        .pointer("/response/id")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        completed_response_id = Some(rid.to_string());
                    }
                }
            }

            if club.replay_enabled {
                replay_items.observe_parsed(&parsed);
            }
            observe_responses_line(wire, &parsed);
            let cancelled = cancel.load(Ordering::Relaxed);
            let event = attempt.receive_parsed(&parsed, cancelled);
            observe_responses_event(wire, &event);
            if cancelled {
                sess.client.close(code::NORMAL);
                return WsOutcome::Reply(ClubReply::Text(content));
            }
            if !matches!(event, ResponseEvent::Ignore | ResponseEvent::Usage(_)) {
                last_meaningful = Instant::now();
            }
            match event {
                ResponseEvent::Text(d) => {
                    emitted_any = true;
                    content.push_str(&d);
                    on_delta(StreamDelta::Content(&d));
                }
                ResponseEvent::Reasoning(r) => {
                    emitted_any = true;
                    on_delta(StreamDelta::Reasoning(&r));
                }
                ResponseEvent::ReasoningSummary(r) => {
                    emitted_any = true;
                    on_delta(StreamDelta::Reasoning(&r));
                }
                ResponseEvent::ToolCallStart { key, call_id, name } => {
                    emitted_any = true;
                    tool_calls.start(key, call_id, name);
                }
                ResponseEvent::ToolArgumentsDelta { key, delta } => {
                    emitted_any = true;
                    tool_calls.push_args(&key, &delta);
                }
                ResponseEvent::ToolArgumentsDone { key, arguments } => {
                    emitted_any = true;
                    tool_calls.set_args(&key, arguments);
                }
                ResponseEvent::ToolCallDone { key, call } => {
                    emitted_any = true;
                    tool_calls.done(key, call);
                }
                ResponseEvent::Failed(msg, _) => {
                    if used_prev_id && !emitted_any && ws_try == 0 {
                        wire.note(
                            "ws_chain_reset",
                            &format!("previous_response_id failed ({msg}); retrying full input"),
                        );
                        sess.chain = None;
                        retry_ws_full = true;
                        break;
                    }
                    // Reset chain on any failed turn so next hop starts clean.
                    sess.chain = None;
                    *session_guard = Some(sess);
                    return WsOutcome::Error(format!("{}: {msg}", club.provider_label()));
                }
                ResponseEvent::Incomplete(mut msg, _) => {
                    sess.chain = None;
                    *session_guard = Some(sess);
                    if club.api_controls.is_some() && msg.contains("max_output_tokens") {
                        msg = wire_output_cap.map_or_else(
                            || club.output_budget_policy().0.incomplete_message(),
                            |tokens| {
                                format!(
                                    "response incomplete: request max_output_tokens was {tokens} tokens"
                                )
                            },
                        );
                    }
                    if club.keep_truncated && !content.trim().is_empty() && !tool_calls.pending() {
                        return WsOutcome::Reply(ClubReply::Text(mark_truncated(
                            &content,
                            wire_output_budget,
                        )));
                    }
                    return WsOutcome::Error(format!("{}: {msg}", club.provider_label()));
                }
                ResponseEvent::Done(_) => {
                    saw_done = true;
                    break;
                }
                ResponseEvent::Ignore | ResponseEvent::Usage(_) => continue,
            }
        }

        if retry_ws_full {
            *session_guard = Some(sess);
            continue;
        }
        if let Some(err) = transport_broken {
            sess.client.close(code::GOING_AWAY);
            if !emitted_any && !saw_done {
                wire.note("ws_transport_retry", &err);
                if ws_try == 0 {
                    continue;
                }
                return WsOutcome::Fallback(err);
            }
            if !saw_done {
                if tool_calls.pending() {
                    return WsOutcome::Error(format!(
                        "{}: openai ws stream ended before response.completed; incomplete tool call discarded",
                        crate::agent::club::INCOMPLETE_STREAM_ERR
                    ));
                }
                if !content.is_empty() {
                    on_delta(StreamDelta::Content(STREAM_INTERRUPTED_SUFFIX));
                    return WsOutcome::Reply(ClubReply::Text(mark_stream_interrupted(&content)));
                }
                return WsOutcome::Error(format!(
                    "{}: openai ws stream ended before response.completed ({err})",
                    crate::agent::club::INCOMPLETE_STREAM_ERR
                ));
            }
        }

        if !saw_done {
            sess.client.close(code::GOING_AWAY);
            if !emitted_any {
                return WsOutcome::Fallback("ws ended cleanly without response.completed".into());
            }
            if tool_calls.pending() {
                return WsOutcome::Error(format!(
                    "{}: openai ws stream ended before response.completed; incomplete tool call discarded",
                    crate::agent::club::INCOMPLETE_STREAM_ERR
                ));
            }
            if content.is_empty() {
                return WsOutcome::Error(format!(
                    "{}: openai ws stream ended before response.completed",
                    crate::agent::club::INCOMPLETE_STREAM_ERR
                ));
            }
            on_delta(StreamDelta::Content(STREAM_INTERRUPTED_SUFFIX));
            return WsOutcome::Reply(ClubReply::Text(mark_stream_interrupted(&content)));
        }

        let (calls, notes) = tool_calls.into_calls_with_notes();
        for (kind, message) in &notes {
            wire.note(kind, message);
        }

        // Record successful chain state for the next hop's incremental `previous_response_id`.
        if let Some(rid) = completed_response_id {
            let emitted_call_ids: Vec<String> = calls.iter().map(|c: &ToolCall| c.id.clone()).collect();
            let emitted_has_text = !content.trim().is_empty();
            sess.chain = Some(WsChainState {
                response_id: rid,
                header_hash,
                input_hashes,
                emitted_call_ids,
                emitted_has_text,
            });
        } else {
            sess.chain = None;
        }
        *session_guard = Some(sess);

        if !calls.is_empty() {
            let normalized_content = (!content.trim().is_empty()).then_some(content);
            if club.replay_enabled {
                let items = replay_items.finish();
                let replay_text = normalized_content.as_deref().unwrap_or("");
                let replay =
                    super::ResponseReplay::new(&club.session_id, messages, &calls, replay_text, items);
                crate::agent::club::set_pending_responses_replay(replay);
            }
            crate::agent::club::set_pending_tool_content(normalized_content);
            return WsOutcome::Reply(ClubReply::Calls(calls));
        } else if tools.is_empty() {
            return WsOutcome::Reply(ClubReply::Text(content));
        } else {
            let recovered = crate::agent::club::extract_prose_tool_calls(&content);
            if recovered.is_empty() {
                return WsOutcome::Reply(ClubReply::Text(content));
            } else {
                return WsOutcome::Reply(ClubReply::Calls(recovered));
            }
        }
    }

    WsOutcome::Fallback("ws retries exhausted".into())
}

fn connect_ws(
    club: &CodexClub,
    ws_url: &str,
    token: &str,
    account: &str,
    turn_key: Option<[u8; 32]>,
    sticky_turn_state: Option<&str>,
) -> Result<WsSession, String> {
    let auth_val = format!("Bearer {token}");
    let ua_val = concat!("angelX-cockpit/", env!("CARGO_PKG_VERSION"));
    let cookie_val = club
        .cookies
        .lock()
        .ok()
        .and_then(|jar| cookie_header(&jar));

    let mut headers: Vec<(&str, &str)> = vec![
        ("Authorization", auth_val.as_str()),
        ("OpenAI-Beta", WS_BETA_HEADER),
        ("originator", ORIGINATOR),
        ("conversation_id", club.session_id.as_str()),
        ("session_id", club.session_id.as_str()),
        ("session-id", club.session_id.as_str()),
        ("thread-id", club.session_id.as_str()),
        ("User-Agent", ua_val),
    ];
    if !account.is_empty() {
        headers.push(("ChatGPT-Account-Id", account));
    }
    if let Some(state) = sticky_turn_state {
        headers.push(("x-codex-turn-state", state));
    }
    if let Some(cookie) = cookie_val.as_deref() {
        headers.push(("Cookie", cookie));
    }

    let (client, resp_headers) = WsClient::connect_with_headers(
        ws_url,
        WS_CONNECT_TIMEOUT,
        &Trust::Public,
        &headers,
        WS_MAX_MESSAGE_BYTES,
        true,
    )
    .map_err(|e| format!("{e}"))?;
    configure_ws_tcp_keepalive(client.stream());

    if let Ok(mut jar) = club.cookies.lock() {
        for (name, val) in &resp_headers {
            if name.eq_ignore_ascii_case("set-cookie") {
                absorb_set_cookie_value(&mut jar, val);
            }
        }
    }
    if let Some(key) = turn_key
        && let Some((_, state)) = resp_headers
            .iter()
            .find(|(n, v)| n.eq_ignore_ascii_case("x-codex-turn-state") && !v.trim().is_empty())
        && let Ok(mut guard) = club.turn_state.lock()
    {
        *guard = Some((key, state.trim().to_string()));
    }

    Ok(WsSession {
        url: ws_url.to_string(),
        client,
        created_at: Instant::now(),
        last_activity: Instant::now(),
        pong_supported: false,
        chain: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn incremental_delta_matches_exact_hop_and_rejects_prefix_mutation() {
        let hop1 = json!({
            "model": "gpt-6.2-sol",
            "instructions": "be concise",
            "stream": true,
            "store": false,
            "input": [
                {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "hi"}]}
            ]
        });
        let chain = WsChainState {
            response_id: "resp_1".to_string(),
            header_hash: compute_header_hash(&hop1),
            input_hashes: compute_input_hashes(&hop1),
            emitted_call_ids: vec!["call_1".to_string()],
            emitted_has_text: false,
        };

        let hop2 = json!({
            "model": "gpt-6.2-sol",
            "instructions": "be concise",
            "stream": true,
            "store": false,
            "input": [
                {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "hi"}]},
                {"type": "function_call", "call_id": "call_1", "name": "shell", "arguments": "{\"cmd\":\"ls\"}"},
                {"type": "function_call_output", "call_id": "call_1", "output": "ok\n"}
            ]
        });
        let h2 = compute_header_hash(&hop2);
        let ih2 = compute_input_hashes(&hop2);
        let arr2 = hop2["input"].as_array().unwrap();
        let delta = incremental_delta(&chain, &h2, arr2, &ih2).expect("incremental delta");
        assert_eq!(delta.len(), 1);
        assert_eq!(delta[0]["type"], "function_call_output");
        assert_eq!(delta[0]["call_id"], "call_1");

        // Changing instructions invalidates the chain.
        let mut mutated = hop2.clone();
        mutated["instructions"] = json!("different");
        assert!(incremental_delta(&chain, &compute_header_hash(&mutated), arr2, &ih2).is_none());

        // Compacting/mutating earlier input invalidates the chain.
        let mut compacted = hop2.clone();
        compacted["input"][0]["content"][0]["text"] = json!("rewritten");
        let arr_c = compacted["input"].as_array().unwrap();
        let ih_c = compute_input_hashes(&compacted);
        assert!(incremental_delta(&chain, &h2, arr_c, &ih_c).is_none());
    }

    #[test]
    fn cookie_jar_parses_and_merges_set_cookie_values() {
        let mut jar = BTreeMap::new();
        absorb_set_cookie_value(&mut jar, "__oailb=abc123; Path=/; HttpOnly; Secure");
        absorb_set_cookie_value(&mut jar, "__cflb=xyz789; SameSite=None");
        assert_eq!(
            cookie_header(&jar).as_deref(),
            Some("__cflb=xyz789; __oailb=abc123")
        );
        absorb_set_cookie_value(&mut jar, "__oailb=new456; Path=/");
        assert_eq!(
            cookie_header(&jar).as_deref(),
            Some("__cflb=xyz789; __oailb=new456")
        );
    }

    #[test]
    fn promote_codex_instructions_moves_large_system_prompt_to_developer_input() {
        let long_sys = "Rule: verify every output.\n".repeat(20);
        let mut body = json!({
            "model": "gpt-6.2-sol",
            "instructions": long_sys,
            "input": [{"type": "message", "role": "user", "content": [{"type": "input_text", "text": "go"}]}],
        });
        promote_codex_instructions_for_cache(&mut body);
        assert_eq!(body["instructions"], CODEX_CACHE_BASE_INSTRUCTIONS);
        let arr = body["input"].as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["role"], "developer");
        assert_eq!(arr[0]["content"][0]["text"], long_sys);
        assert_eq!(arr[1]["role"], "user");
    }

    #[test]
    fn keepalive_never_cuts_live_ponging_stream_and_catches_dead_peer() {
        let t0 = Instant::now();
        let interval = Duration::from_secs(20);
        let mut ka = WsKeepalive::new(t0, interval, 3);

        // Live thinking stream with pongs every 20s stays alive past 10 minutes.
        let mut now = t0;
        for step in 1..=30u64 {
            now += interval;
            assert_eq!(ka.poll_idle(now, step > 1), KeepaliveAction::SendPing(step));
            now += Duration::from_millis(50);
            ka.note_rx(now);
        }

        // Peer stops answering after pong support was proven: 3 missed pings -> Dead.
        now += interval;
        assert_eq!(ka.poll_idle(now, true), KeepaliveAction::SendPing(31));
        assert_eq!(
            ka.poll_idle(now + Duration::from_secs(5), true),
            KeepaliveAction::Wait
        );
        now += interval;
        assert_eq!(ka.poll_idle(now, true), KeepaliveAction::SendPing(32));
        now += interval;
        assert_eq!(ka.poll_idle(now, true), KeepaliveAction::SendPing(33));
        now += interval;
        assert_eq!(ka.poll_idle(now, true), KeepaliveAction::Dead(3));
    }

    #[test]
    fn keepalive_never_false_kills_peer_that_never_proved_pong() {
        let t0 = Instant::now();
        let interval = Duration::from_secs(20);
        let mut ka = WsKeepalive::new(t0, interval, 3);
        let mut now = t0;
        for step in 1..=10u64 {
            now += interval;
            assert_eq!(ka.poll_idle(now, false), KeepaliveAction::SendPing(step));
        }
    }

    #[cfg(unix)]
    #[test]
    fn configure_ws_tcp_keepalive_enables_so_keepalive() {
        use std::net::{TcpListener, TcpStream};
        use std::os::fd::AsRawFd;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let stream = TcpStream::connect(addr).expect("connect");
        configure_ws_tcp_keepalive(&stream);

        let mut val: libc::c_int = 0;
        let mut len: libc::socklen_t = std::mem::size_of_val(&val) as libc::socklen_t;
        let rc = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_KEEPALIVE,
                (&raw mut val).cast(),
                &raw mut len,
            )
        };
        assert_eq!(rc, 0);
        assert_ne!(val, 0);
    }
}
