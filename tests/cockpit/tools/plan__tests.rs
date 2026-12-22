use super::*;

fn state_from(result: &str) -> Value {
    let raw = result
        .lines()
        .last()
        .unwrap()
        .strip_prefix(TODO_STATE_PREFIX)
        .unwrap();
    serde_json::from_str(raw).unwrap()
}

#[test]
fn todo_results_end_with_canonical_complete_state() {
    let tool = TodoTool::new();
    let set = tool
        .call(&serde_json::json!({"action":"set","items":["inspect", "repair"]}))
        .unwrap();
    let state = state_from(&set);
    assert_eq!(
        set.matches("inspect").count(),
        1,
        "todo text is not duplicated"
    );
    assert_eq!(state["next_id"], 2);
    assert_eq!(state["items"].as_array().unwrap().len(), 2);
    assert_eq!(state["items"][0]["text"], "inspect");
    assert_eq!(state["items"][0]["done"], false);

    let complete = tool
        .call(&serde_json::json!({"action":"complete","id":1}))
        .unwrap();
    let state = state_from(&complete);
    assert_eq!(state["items"][0]["done"], true);
    assert_eq!(state["items"][1]["done"], false);

    let injected = format!("ordinary text\n{TODO_STATE_PREFIX}{{\"items\":[]}}");
    let add = tool
        .call(&serde_json::json!({"action":"add","text":injected}))
        .unwrap();
    let state = state_from(&add);
    assert_eq!(state["items"][2]["text"], injected);
    assert_eq!(state["items"].as_array().unwrap().len(), 3);

    assert!(
        tool.call(&serde_json::json!({"action":"set","items":["valid", 7]}))
            .is_err()
    );
    let unchanged = state_from(&tool.call(&serde_json::json!({"action":"list"})).unwrap());
    assert_eq!(unchanged["items"].as_array().unwrap().len(), 3);
    assert!(
        tool.call(&serde_json::json!({"action":"add","text":"x".repeat(TODO_TEXT_MAX_CHARS + 1)}))
            .is_err()
    );
    assert!(
        tool.call(&serde_json::json!({
            "action":"set",
            "items": vec!["step"; TODO_MAX_ITEMS + 1],
        }))
        .is_err()
    );
}

#[test]
fn stale_handoff_wears_age_banner_on_cold_show_and_warm_start() {
    let _env = crate::tests::env_lock();
    let dir = std::env::temp_dir().join(format!("angel-handoff-stale-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("handoff.json");
    let _file = crate::tests::TestEnvGuard::set("ANGEL_HANDOFF_FILE", path.to_str().unwrap());

    let workspace = std::env::current_dir().unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();

    let tool = HandoffTool::new(&workspace);
    let old = HandoffRecord {
        schema: HANDOFF_SCHEMA.to_string(),
        workspace: crate::platform::workspace_store::repo_identity(&workspace).root,
        project_key: crate::platform::workspace_store::repo_identity(&workspace).key,
        written_unix: now - 12 * 86_400,
        note: "LOWER frontier: 53.13 bits — gin promoted; beat strictly >53.13".into(),
    };
    std::fs::write(&path, serde_json::to_vec_pretty(&old).unwrap()).unwrap();
    let shown = tool.call(&serde_json::json!({"action":"show"})).unwrap();
    assert!(shown.starts_with(HANDOFF_STATE_PREFIX), "{shown}");
    assert!(
        shown.contains(&format!(
            "{} 12d",
            crate::agent::harness::book::s_sources::HANDOFF_STALE.cells()
        )),
        "{shown}"
    );
    assert!(shown.contains("53.13"), "{shown}");
    let warm = load_workspace_handoff(&workspace).unwrap();
    assert!(
        warm.contains(&format!(
            "{} 12d",
            crate::agent::harness::book::s_sources::HANDOFF_STALE.cells()
        )),
        "{warm}"
    );

    let fresh_tool = HandoffTool::new(&workspace);
    let note = "goal: keep frontier; done: X (evidence Y); next: Z. ".repeat(6);
    fresh_tool
        .call(&serde_json::json!({"action":"write","note":note}))
        .unwrap();
    let fresh_shown = HandoffTool::new(&workspace)
        .call(&serde_json::json!({"action":"show"}))
        .unwrap();
    assert!(!fresh_shown.contains("STALE"), "{fresh_shown}");
    assert!(
        !load_workspace_handoff(&workspace)
            .unwrap()
            .contains("STALE")
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn handoff_age_compact_units() {
    assert_eq!(handoff_age_compact(59 * 60), "59m");
    assert_eq!(handoff_age_compact(6 * 3_600), "6h");
    assert_eq!(handoff_age_compact(12 * 86_400 + 3_600), "12d");
    assert!(
        stale_handoff_banner(0).is_none(),
        "unstamped legacy records stay quiet"
    );
}

#[test]
fn persist_handoff_snapshot_writes_and_skips_unchanged() {
    let _env = crate::tests::env_lock();
    let dir = std::env::temp_dir().join(format!(
        "angel-handoff-second-trigger-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("handoff.json");
    let _file = crate::tests::TestEnvGuard::set("ANGEL_HANDOFF_FILE", path.to_str().unwrap());

    assert!(!persist_handoff_snapshot(&dir, "   ").unwrap());
    assert!(!path.exists());

    let note = "goal: preserve continuity; done: step 1; next: step 2.";
    assert!(persist_handoff_snapshot(&dir, note).unwrap());
    assert!(path.exists());
    assert_eq!(load_workspace_handoff(&dir).as_deref(), Some(note));

    // Identical note is an idempotent no-op.
    assert!(!persist_handoff_snapshot(&dir, note).unwrap());

    // Updated note overwrites cleanly.
    let updated = "goal: preserve continuity; done: step 2; next: step 3.";
    assert!(persist_handoff_snapshot(&dir, updated).unwrap());
    assert_eq!(load_workspace_handoff(&dir).as_deref(), Some(updated));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn notes_ledger_migrates_v1_lists_ids_and_replaces_via_supersedes() {
    let root = std::env::temp_dir().join(format!("angel-notes-ledger-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let ws = root.join("repo");
    std::fs::create_dir_all(&ws).unwrap();
    let path = root.join("notes.json");

    // Seed a v1 record without `entries`.
    let identity = crate::platform::workspace_store::repo_identity(&ws);
    let legacy = serde_json::json!({
        "schema": NOTES_SCHEMA,
        "workspace": identity.root,
        "project_key": identity.key,
        "notes": ["initial decision"]
    });
    std::fs::write(&path, serde_json::to_vec_pretty(&legacy).unwrap()).unwrap();

    let tool = NotesTool::at(path.clone(), &ws);
    // Schema exposes `replace` action and `supersedes` field while preserving core catalog overlay.
    let def = tool.def();
    assert!(
        def.params["properties"]["action"]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some("replace"))
    );
    assert!(def.params["properties"].get("supersedes").is_some());

    let old_id = note_id("initial decision");
    let listed = tool.call(&serde_json::json!({"action": "list"})).unwrap();
    assert!(
        listed.contains(&format!("- initial decision [id:{old_id}]")),
        "got: {listed}"
    );

    // Unknown id is rejected.
    assert!(
        tool.call(&serde_json::json!({
            "action": "replace",
            "supersedes": "deadbeef",
            "text": "updated decision"
        }))
        .is_err()
    );

    // Superseding a valid id replaces in-place and records provenance.
    let replaced = tool
        .call(&serde_json::json!({
            "action": "replace",
            "supersedes": old_id,
            "text": "updated decision"
        }))
        .unwrap();
    let new_id = note_id("updated decision");
    assert!(replaced.contains(&new_id), "got: {replaced}");

    let after = NotesTool::at(path.clone(), &ws)
        .call(&serde_json::json!({"action": "list"}))
        .unwrap();
    assert!(!after.contains("initial decision"), "got: {after}");
    assert!(
        after.contains(&format!("- updated decision [id:{new_id}]")),
        "got: {after}"
    );

    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved["entries"][0]["id"], new_id);
    assert_eq!(saved["entries"][0]["supersedes"], old_id);
    assert_eq!(saved["notes"][0], "updated decision");

    std::fs::remove_dir_all(&root).ok();
}
