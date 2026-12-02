use super::*;
use crate::agent::club::ToolCall;
use crate::agent::harness::ActionPreview;
use serde_json::json;
use std::sync::Mutex;

#[test]
fn parse_and_build_argv_never_skips_permissions() {
    let args = parse_args(&json!({
        "task": "Review src/lib.rs for race conditions",
        "model": "gemini-4-neon-high",
        "effort": "high",
        "mode": "plan",
        "conversation_id": "abc-123_def",
        "agent": "reviewer",
        "timeout_secs": 120,
        "sandbox": true
    }))
    .expect("valid args");

    let argv: Vec<String> = build_agy_argv(&args)
        .into_iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();

    assert_eq!(
        argv,
        vec![
            "-p",
            "Review src/lib.rs for race conditions",
            "--output-format",
            "stream-json",
            "--print-timeout",
            "120s",
            "--model",
            "gemini-4-neon-high",
            "--effort",
            "high",
            "--mode",
            "plan",
            "--conversation",
            "abc-123_def",
            "--agent",
            "reviewer",
            "--sandbox",
        ]
    );
    assert!(
        !argv
            .iter()
            .any(|a| a.contains("dangerously-skip-permissions")),
        "agy_delegate must NEVER pass --dangerously-skip-permissions"
    );
}

#[test]
fn parse_args_rejects_flag_injection_and_bad_enums() {
    assert!(parse_args(&json!({"task": ""})).is_err());
    assert!(parse_args(&json!({"task": "hi", "model": "--dangerously-skip-permissions"})).is_err());
    assert!(parse_args(&json!({"task": "hi", "effort": "turbo"})).is_err());
    assert!(parse_args(&json!({"task": "hi", "mode": "yolo"})).is_err());
    assert!(parse_args(&json!({"task": "hi", "conversation_id": "../escape"})).is_err());
    assert!(parse_args(&json!({"task": "hi", "agent": "-bad"})).is_err());

    let clamped_low = parse_args(&json!({"task": "hi", "timeout_secs": 1})).unwrap();
    assert_eq!(clamped_low.timeout_secs, MIN_TIMEOUT_SECS);
    let clamped_high = parse_args(&json!({"task": "hi", "timeout_secs": 99999})).unwrap();
    assert_eq!(clamped_high.timeout_secs, MAX_TIMEOUT_SECS);
}

#[test]
fn stream_accumulator_parses_init_steps_and_result() {
    let mut acc = AgyStreamAccumulator::default();

    let s1 = acc.feed_line(
        r#"{"event":"init","conversation_id":"cid-42","init":{"cwd":"/repo","model":"gemini-4-neon-high","permission_mode":"request-review"}}"#,
    );
    assert_eq!(s1.as_deref(), Some("[agy init] model=gemini-4-neon-high\n"));

    let s2 = acc.feed_line(
        r#"{"event":"step_update","step_update":{"conversation_id":"cid-42","step_index":1,"state":"DONE","step_type":"tool","tool_name":"read_file"}}"#,
    );
    assert_eq!(s2.as_deref(), Some("[agy DONE] tool:read_file\n"));

    let s3 = acc.feed_line(
        r#"{"event":"step_update","step_update":{"conversation_id":"cid-42","step_index":2,"state":"ACTIVE","step_type":"agent_response","text_delta":"Looks "}}"#,
    );
    assert_eq!(s3.as_deref(), Some("Looks "));

    let s4 = acc.feed_line(
        r#"{"event":"result","result":{"conversation_id":"cid-42","status":"SUCCESS","response":"Looks clean.","duration_seconds":3.5,"num_turns":1,"usage":{"input_tokens":100,"output_tokens":20,"thinking_tokens":10,"cache_read_tokens":50,"total_tokens":120}}}"#,
    );
    assert!(s4.is_none());
    assert!(acc.saw_result);
    assert_eq!(acc.conversation_id.as_deref(), Some("cid-42"));
    assert_eq!(acc.model.as_deref(), Some("gemini-4-neon-high"));
    assert_eq!(acc.tools_used, vec!["read_file"]);
    assert_eq!(acc.response_body(), "Looks clean.");
    let usage = acc.usage.as_ref().expect("usage parsed");
    assert_eq!(usage.total_tokens, 120);
    assert_eq!(usage.thinking_tokens, 10);
}

#[test]
fn action_capsule_previews_agy_delegate() {
    let call = ToolCall {
        id: "c1".into(),
        name: "agy_delegate".into(),
        args: json!({
            "task": "Audit the ACP handshake logic",
            "model": "gemini-4-neon-high",
            "mode": "plan"
        }),
    };
    let preview = ActionPreview::from_call(&call).expect("agy_delegate requires action capsule");
    assert_eq!(preview.tool, "agy_delegate");
    assert!(preview.scope.contains("gemini-4-neon-high"));
    assert!(preview.scope.contains("mode=plan"));
    assert!(preview.scope.contains("Audit the ACP handshake logic"));
}

#[cfg(unix)]
#[test]
fn execute_streams_progress_and_formats_receipt() {
    use std::os::unix::fs::PermissionsExt;

    let dir = std::env::temp_dir().join(format!(
        "angelx-agy-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("fake-agy");
    std::fs::write(
        &script,
        r#"#!/bin/sh
echo '{"event":"init","conversation_id":"conv-fake-1","init":{"model":"gemini-4-neon-high","permission_mode":"request-review"}}'
echo '{"event":"step_update","step_update":{"conversation_id":"conv-fake-1","step_index":1,"state":"DONE","step_type":"tool","tool_name":"grep_search"}}'
echo '{"event":"step_update","step_update":{"conversation_id":"conv-fake-1","step_index":2,"state":"DONE","step_type":"agent_response","text_delta":"All checks green."}}'
echo '{"event":"result","result":{"conversation_id":"conv-fake-1","status":"SUCCESS","response":"All checks green.","duration_seconds":1.2,"num_turns":1,"usage":{"input_tokens":50,"output_tokens":10,"thinking_tokens":5,"cache_read_tokens":20,"total_tokens":60}}}'
"#,
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let tool = AgyDelegateTool::with_bin(dir.clone(), script);
    let captured = Arc::new(Mutex::new(String::new()));
    let captured_cb = Arc::clone(&captured);
    let progress: Arc<ToolOutputProgress> = Arc::new(move |_stream, bytes| {
        captured_cb
            .lock()
            .unwrap()
            .push_str(&String::from_utf8_lossy(bytes));
    });

    let out = tool
        .call_with_cancel_and_progress(
            &json!({"task": "check repo", "model": "gemini-4-neon-high"}),
            None,
            Some(progress),
        )
        .expect("fake agy run succeeds");

    assert!(out.contains("status=SUCCESS"));
    assert!(out.contains("model=gemini-4-neon-high"));
    assert!(out.contains("conversation_id=conv-fake-1"));
    assert!(out.contains("tools: grep_search"));
    assert!(out.contains("All checks green."));

    let streamed = captured.lock().unwrap();
    assert!(streamed.contains("tool:grep_search"));
    assert!(streamed.contains("All checks green."));

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn execute_cancels_running_subprocess() {
    use std::os::unix::fs::PermissionsExt;

    let dir = std::env::temp_dir().join(format!(
        "angelx-agy-cancel-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("slow-agy");
    std::fs::write(&script, "#!/bin/sh\nexec sleep 30\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let tool = AgyDelegateTool::with_bin(dir.clone(), script);
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_bg = Arc::clone(&cancel);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(120));
        cancel_bg.store(true, Ordering::Release);
    });

    let started = Instant::now();
    let err = tool
        .call_with_cancel(&json!({"task": "sleep"}), Some(&cancel))
        .expect_err("should cancel");
    assert!(err.contains("cancelled"), "unexpected error: {err}");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "cancellation took too long: {:?}",
        started.elapsed()
    );

    let _ = std::fs::remove_dir_all(&dir);
}
