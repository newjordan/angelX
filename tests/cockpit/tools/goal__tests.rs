use super::*;

#[test]
fn goal_tool_set_show_clear_roundtrip() {
    let _guard = crate::tests::env_lock();
    let file = std::env::temp_dir().join(format!("angel_goal_tool_{}.json", std::process::id()));
    let _goal_file = crate::tests::TestEnvGuard::set(
        "ANGEL_GOAL_FILE",
        file.to_str().expect("temp path is utf8"),
    );
    let workspace = std::env::temp_dir().join(format!("angel_goal_tool_ws_{}", std::process::id()));
    std::fs::create_dir_all(&workspace).unwrap();
    let tool = GoalTool::new(&workspace);

    assert_eq!(
        tool.call(&serde_json::json!({"action": "show"})).unwrap(),
        "(no goal set)"
    );

    let set = tool
        .call(&serde_json::json!({
            "action": "set",
            "text": "harden the harness",
            "accept_cmd": "cargo test",
            "criteria": ["tests green"]
        }))
        .unwrap();
    assert!(set.contains("harden the harness"), "set: {set}");

    let stored = crate::drive::goal::load_for(&workspace).expect("goal persisted");
    assert_eq!(stored.text, "harden the harness");
    assert_eq!(stored.accept_cmd.as_deref(), Some("cargo test"));
    assert_eq!(stored.acceptance, vec!["tests green".to_string()]);

    let shown = tool.call(&serde_json::json!({"action": "show"})).unwrap();
    assert!(shown.contains("harden the harness"), "show: {shown}");
    assert!(shown.contains("cargo test"), "show: {shown}");
    assert!(
        shown.starts_with(
            "⠗⠃⠊ status=Active harden the harness\n⠗⠃⠉\n- tests green\n⠗⠃⠙ cargo test"
        ),
        "show: {shown}"
    );
    assert!(!shown.contains("acceptance criteria"), "show: {shown}");

    let cleared = tool.call(&serde_json::json!({"action": "clear"})).unwrap();
    assert!(cleared.contains("cleared"), "clear: {cleared}");
    assert!(crate::drive::goal::load_for(&workspace).is_none());

    std::fs::remove_dir_all(&workspace).ok();
}

#[test]
fn goal_tool_set_requires_text() {
    let _guard = crate::tests::env_lock();
    let file = std::env::temp_dir().join(format!(
        "angel_goal_tool_missing_{}.json",
        std::process::id()
    ));
    let _goal_file = crate::tests::TestEnvGuard::set(
        "ANGEL_GOAL_FILE",
        file.to_str().expect("temp path is utf8"),
    );
    let workspace =
        std::env::temp_dir().join(format!("angel_goal_tool_missing_ws_{}", std::process::id()));
    std::fs::create_dir_all(&workspace).unwrap();
    let tool = GoalTool::new(&workspace);
    let err = tool
        .call(&serde_json::json!({"action": "set"}))
        .expect_err("set without text must fail");
    assert!(err.contains("missing 'text'"), "err: {err}");
    std::fs::remove_dir_all(&workspace).ok();
}

#[test]
fn goal_tool_live_loop_roundtrip() {
    use serde_json::json;
    let _guard = crate::tests::env_lock();
    let dir = std::env::temp_dir().join(format!("angel-live-goal-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let _goal =
        crate::tests::TestEnvGuard::set("ANGEL_GOAL_FILE", dir.join("goal.json").to_str().unwrap());
    let _loop =
        crate::tests::TestEnvGuard::set("ANGEL_LOOP_FILE", dir.join("loop.json").to_str().unwrap());
    let mut app = crate::seed_preview_app();
    let tool = GoalTool::live(
        app.tools.current_workspace(),
        app.tools.goal_control.clone(),
    );
    assert!(
        tool.def().params["properties"]["action"]["enum"]
            .as_array()
            .unwrap()
            .contains(&json!("reload"))
    );
    let run = |app: &mut crate::App, args: Value| {
        std::thread::scope(|s| {
            let job = s.spawn(|| tool.call(&args));
            while !job.is_finished() {
                app.advance_goal_control();
                std::thread::yield_now();
            }
            job.join().unwrap()
        })
    };
    tool.call(&json!({"action":"set","text":"first","criteria":["green"]}))
        .unwrap();
    assert!(run(&mut app, json!({"action":"start","text":"endless test"})).is_err());
    assert!(run(&mut app, json!({"action":"start","max_iters":0})).is_err());
    run(&mut app, json!({"action":"start","max_iters":4})).unwrap();
    assert!(app.loop_active());
    assert_eq!(app.loop_task_text(), "first");
    let id = app.loop_ctl.id.clone();
    run(&mut app, json!({"action":"retarget","text":"second"})).unwrap();
    assert_eq!(app.loop_task_text(), "second");
    tool.call(&json!({"action":"update","text":"third"}))
        .unwrap();
    run(&mut app, json!({"action":"reload"})).unwrap();
    assert_eq!(app.loop_task_text(), "third");
    assert_eq!(app.goal.as_ref().unwrap().acceptance, ["green"]);
    run(&mut app, json!({"action":"pause"})).unwrap();
    assert!(!app.loop_active());
    run(&mut app, json!({"action":"resume"})).unwrap();
    assert!(app.loop_active());
    assert_eq!(app.loop_ctl.id, id);
    assert_eq!(app.loop_ctl.max_iters, 4);
    run(&mut app, json!({"action":"stop"})).unwrap();
    assert!(!app.loop_active());
    std::fs::remove_dir_all(dir).unwrap();
}
