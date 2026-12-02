use super::*;
use crate::agent::approval::Decision;
use crate::agent::club::{ChatMsg, Club};
use crate::agent::harness::TurnEvent;
use serde_json::json;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;

#[test]
fn seat_structurally_refuses_raw_club_calls() {
    let seat = AgyAcpSeat::new(
        "gemini-4-neon",
        "gemini-4-neon",
        "Antigravity ACP",
        &["low", "medium", "high", "xhigh"],
        Some("high"),
    );

    let err_resp = seat.respond("hi").expect_err("respond must refuse");
    assert!(err_resp.contains("never as a raw Club backend"));

    let msg = vec![ChatMsg::user("hi")];
    let err_chat = seat.chat(&msg, &[]).expect_err("chat must refuse");
    assert!(err_chat.contains("never as a raw Club backend"));

    let cancel = AtomicBool::new(false);
    let err_stream = seat
        .chat_streaming(&msg, &[], &cancel, &mut |_| {})
        .expect_err("chat_streaming must refuse");
    assert!(err_stream.contains("never as a raw Club backend"));

    let err_effort = seat
        .chat_streaming_with_effort(&msg, &[], Some("high"), &cancel, &mut |_| {})
        .expect_err("chat_streaming_with_effort must refuse");
    assert!(err_effort.contains("never as a raw Club backend"));

    assert_eq!(seat.route_identity().driver, AGY_ACP_DRIVER);
    assert_eq!(
        seat.route_identity().model.as_deref(),
        Some("gemini-4-neon")
    );
    assert_eq!(seat.reasoning_effort().as_deref(), Some("high"));
    assert_eq!(seat.route_state_revision(), 0);
    assert_eq!(seat.set_reasoning_effort("xhigh").as_deref(), Some("xhigh"));
    assert_eq!(seat.route_state_revision(), 1);
    assert!(seat.set_reasoning_effort("turbo").is_none());

    assert!(seat.token_usage().is_none());
    seat.record_external_usage(1000, 200, 50, 400, 100);
    let u = seat.token_usage().expect("usage recorded");
    assert_eq!(u.turns, 1);
    assert_eq!(u.total_input, 1000);
    assert_eq!(u.total_output, 200);
    assert_eq!(u.total_reasoning, 50);
    let c = seat.cache_usage();
    assert_eq!(c.read_input_tokens, 400);
    assert_eq!(c.write_input_tokens, 100);
}

#[test]
fn resolve_model_id_and_extract_prompt() {
    assert_eq!(
        resolve_acp_model_id("gemini-4-neon", Some("high")),
        "gemini-4-neon-high"
    );
    assert_eq!(
        resolve_acp_model_id("gemini-4-neon", Some("XHIGH")),
        "gemini-4-neon-xhigh"
    );
    assert_eq!(
        resolve_acp_model_id("gemini-4-neon-high", Some("high")),
        "gemini-4-neon-high"
    );
    assert_eq!(
        resolve_acp_model_id("gemini-pro-orchestrator-neon", Some("high")),
        "gemini-pro-orchestrator-neon"
    );

    let history = vec![
        ChatMsg::system("sys"),
        ChatMsg::user("first question"),
        ChatMsg::assistant("first answer"),
        ChatMsg::user("  follow-up prompt  "),
    ];
    assert_eq!(
        extract_latest_user_prompt(&history).as_deref(),
        Some("follow-up prompt")
    );
}

#[test]
fn parse_updates_and_permission_choices() {
    assert_eq!(
        parse_acp_update(&json!({
            "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "hello"}}
        })),
        Some(AcpUpdateAction::Token("hello".into()))
    );
    assert_eq!(
        parse_acp_update(&json!({
            "update": {"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "thinking"}}
        })),
        Some(AcpUpdateAction::Reasoning("thinking".into()))
    );
    assert_eq!(
        parse_acp_update(&json!({
            "update": {"sessionUpdate": "tool_call", "toolCallId": "c1", "name": "run_command", "title": "cargo test"}
        })),
        Some(AcpUpdateAction::ToolCall {
            id: "c1".into(),
            name: "run_command".into(),
            summary: "cargo test".into(),
        })
    );
    assert_eq!(
        parse_acp_update(&json!({
            "update": {
                "sessionUpdate": "tool_call_update",
                "toolCallId": "c1",
                "name": "run_command",
                "title": "cargo test",
                "status": "completed",
                "rawOutput": {"output": "ok\n"}
            }
        })),
        Some(AcpUpdateAction::ToolResult {
            id: "c1".into(),
            name: "run_command".into(),
            summary: "cargo test · ok".into(),
            succeeded: true,
        })
    );

    let perm_params = json!({
        "options": [
            {"optionId": "opt_allow_once", "kind": "allow_once", "name": "Allow once"},
            {"optionId": "opt_allow_always", "kind": "allow_always", "name": "Always allow"},
            {"optionId": "opt_reject_once", "kind": "reject_once", "name": "Deny"}
        ]
    });
    assert_eq!(
        choose_permission_option(&perm_params, Decision::Approve).as_deref(),
        Some("opt_allow_once")
    );
    assert_eq!(
        choose_permission_option(&perm_params, Decision::ApproveAll).as_deref(),
        Some("opt_allow_always")
    );
    assert_eq!(
        choose_permission_option(&perm_params, Decision::Deny).as_deref(),
        Some("opt_reject_once")
    );
}

#[cfg(unix)]
#[test]
fn end_to_end_fake_acp_server_streams_reuses_and_resets() {
    use std::os::unix::fs::PermissionsExt;

    let dir = std::env::temp_dir().join(format!(
        "angelx-agy-acp-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("fake-agy");
    std::fs::write(
        &script,
        r#"#!/usr/bin/env python3
import sys, json, os

assert sys.argv[1:] == ["acp"], f"unexpected args: {sys.argv[1:]}"
sid = f"sid-{os.getpid()}"
model = "gemini-4-neon-high"

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    m = msg.get("method")
    mid = msg.get("id")
    params = msg.get("params", {})
    if m == "initialize":
        send({"jsonrpc": "2.0", "id": mid, "result": {"protocolVersion": 1, "agentInfo": {"name": "Fake ACP"}}})
    elif m == "session/new":
        send({"jsonrpc": "2.0", "id": mid, "result": {"sessionId": sid, "models": {"currentModelId": model}}})
    elif m == "session/set_model":
        model = params["modelId"]
        send({"jsonrpc": "2.0", "id": mid, "result": {}})
    elif m == "session/prompt":
        text = params["prompt"][0]["text"]
        send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "checking"}}}})
        send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call", "toolCallId": "tc1", "name": "read_file", "title": "README.md"}}})
        send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call_update", "toolCallId": "tc1", "name": "read_file", "title": "README.md", "status": "completed", "rawOutput": {"output": "ok"}}}})
        send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": f"[{model}] echo:{text}"}}}})
        send({"jsonrpc": "2.0", "id": mid, "result": {"stopReason": "end_turn", "usage": {"inputTokens": 42, "outputTokens": 7, "thoughtTokens": 3, "cachedReadTokens": 10, "cachedWriteTokens": 0}}})
"#,
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let session = AgyAcpSession::with_bin(script);
    let cancel = AtomicBool::new(false);
    let (tx, rx) = mpsc::channel();

    let out1 = session
        .run_turn(&dir, "gemini-4-neon-xhigh", "hello", &cancel, &tx)
        .expect("turn 1 succeeds");
    assert_eq!(out1.reply, "[gemini-4-neon-xhigh] echo:hello");
    assert_eq!(out1.usage.input_tokens, 42);
    assert_eq!(out1.usage.cached_read_tokens, 10);

    let events: Vec<TurnEvent> = rx.try_iter().collect();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, TurnEvent::Reasoning(r) if r == "checking"))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, TurnEvent::ToolCall { name, .. } if name == "read_file"))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, TurnEvent::ToolResult { name, .. } if name == "read_file"))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, TurnEvent::Token(t) if t.contains("echo:hello")))
    );

    // Second turn reuses the same live ACP sessionId.
    let (tx2, _rx2) = mpsc::channel();
    let out2 = session
        .run_turn(&dir, "gemini-4-neon-xhigh", "again", &cancel, &tx2)
        .expect("turn 2 succeeds");
    assert_eq!(out2.session_id, out1.session_id);
    assert_eq!(out2.reply, "[gemini-4-neon-xhigh] echo:again");

    // Resetting spawns a fresh sessionId.
    session.reset();
    let (tx3, _rx3) = mpsc::channel();
    let out3 = session
        .run_turn(&dir, "gemini-4-neon-low", "fresh", &cancel, &tx3)
        .expect("turn 3 succeeds");
    assert_ne!(out3.session_id, out1.session_id);
    assert_eq!(out3.reply, "[gemini-4-neon-low] echo:fresh");

    let _ = std::fs::remove_dir_all(&dir);
}
