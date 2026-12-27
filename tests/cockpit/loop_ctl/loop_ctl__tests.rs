use super::*;

#[test]
fn loop_checkpoints_are_distinct_for_sessions_in_the_same_workspace() {
    let _lock = crate::tests::env_lock();
    let _file = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_FILE");
    let workspace = Path::new("/tmp/angel-shared-workspace");

    let alpha = store_path_for_session(Some(workspace), Some("session-alpha"));
    let beta = store_path_for_session(Some(workspace), Some("session-beta"));
    let legacy = store_path_for_session(Some(workspace), None);

    assert_ne!(alpha, beta, "concurrent shells must not share loop state");
    assert_ne!(alpha, legacy);
    assert_ne!(beta, legacy);
    assert_eq!(alpha.parent(), beta.parent());
}

#[test]
fn default_caps_are_unbounded_and_prompt_names_no_cap() {
    let _lock = crate::tests::env_lock();
    let _iters = crate::tests::TestEnvGuard::set("ANGEL_LOOP_MAX_ITERS", "");
    let _time = crate::tests::TestEnvGuard::set("ANGEL_LOOP_DEADLINE_SECS", "");
    let _tokens = crate::tests::TestEnvGuard::set("ANGEL_LOOP_TOKEN_BUDGET", "");
    let mut app = crate::seed_preview_app();
    app.loop_ctl = LoopState::configured_from_env();
    assert_eq!(
        (
            app.loop_ctl.max_iters,
            app.loop_ctl.deadline_secs,
            app.loop_ctl.token_budget
        ),
        (0, 0, 0)
    );
    app.loop_ctl.iteration = 100_000;
    app.loop_ctl.tokens_spent = usize::MAX;
    assert!(budget_tripped(&app.loop_ctl).is_none());
    let prompt = app
        .loop_iteration_convo()
        .pop()
        .unwrap()
        .content
        .to_string();
    let header = prompt
        .split("[files changed so far")
        .next()
        .unwrap_or(&prompt);
    assert!(header.contains("iteration 100000 · no cap"));
    assert!(!header.to_lowercase().contains("budget"), "{header}");
}

#[test]
fn max_zero_reports_other_operator_caps() {
    let _lock = crate::tests::env_lock();
    let mut app = crate::seed_preview_app();
    app.loop_ctl = LoopState {
        max_iters: 2,
        deadline_secs: 900,
        token_budget: 123,
        ..Default::default()
    };
    let message = app.loop_command(Some("max 0".into()));
    assert_eq!(app.loop_ctl.max_iters, 0);
    assert!(message.contains("deadline 900s"), "{message}");
    assert!(message.contains("tokens ~123"), "{message}");
}

#[test]
fn endless_clears_every_cap_and_resumes_in_one_command() {
    let _lock = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!("angel-l00-endless-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let _dir = crate::tests::TestEnvGuard::set(
        "ANGEL_LOOP_FILE",
        root.join("loop.json").to_str().unwrap(),
    );
    let _mirror = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_STATE_DIR");
    let mut app = crate::seed_preview_app();
    app.loop_ctl = LoopState {
        status: LoopStatus::Running,
        task: "improve".into(),
        workspace: Some(root.clone()),
        max_iters: 2,
        iteration: 2,
        deadline_secs: 900,
        token_budget: 100,
        operator_caps: true,
        ..Default::default()
    };
    let why = budget_tripped(&app.loop_ctl).unwrap();
    assert_eq!(why, "max iterations (2)");
    app.loop_pause_for_budget(&why);
    assert_eq!(app.loop_ctl.status, LoopStatus::Paused);
    assert!(
        app.messages
            .last()
            .unwrap()
            .text
            .contains("max iterations (2)")
    );
    let reply = app.loop_command(Some("endless".into()));
    assert!(reply.contains("resumed"), "{reply}");
    assert_eq!(app.loop_ctl.status, LoopStatus::Running);
    assert_eq!(app.loop_ctl.cap_summary(), "no cap");
    assert!(budget_tripped(&app.loop_ctl).is_none());
    let saved = load().unwrap();
    assert_eq!(saved.cap_summary(), "no cap");
    let mut legacy = serde_json::to_value(&saved).unwrap();
    legacy.as_object_mut().unwrap().remove("operator_caps");
    legacy["status"] = serde_json::json!("paused");
    legacy["deadline_secs"] = serde_json::json!(900);
    legacy["token_budget"] = serde_json::json!(2_000_000);
    std::fs::write(root.join("loop.json"), serde_json::to_vec(&legacy).unwrap()).unwrap();
    let migrated = load().unwrap();
    assert_eq!(migrated.cap_summary(), "no cap");
    assert!(migrated.paused_for_cap);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn openai_family_labels_are_recognized() {
    assert!(is_openai_family_label("openai"));
    assert!(is_openai_family_label("openai-gpt"));
    assert!(is_openai_family_label("codex"));
    assert!(is_openai_family_label("gpt-5.6-luna"));
    assert!(!is_openai_family_label("deepseek-v4-flash"));
    assert!(!is_openai_family_label("dsflash"));
    assert!(!is_openai_family_label("glm-5.2"));
    assert!(!is_openai_family_label("kimi-k3"));
}

#[test]
fn loop_sota_prefers_in_hand_deepseek_over_openai() {
    let labels = vec![
        "openai".into(),
        "deepseek-v4-flash".into(),
        "glm".into(),
        "practice".into(),
    ];
    let avail = vec![true, true, true, true];
    let pick = preferred_loop_sota_label("deepseek-v4-flash", &labels, &avail, false, None);
    assert_eq!(pick.as_deref(), Some("deepseek-v4-flash"));
}

#[test]
fn loop_sota_preserves_selected_api_route_under_default_policy() {
    let _g = crate::tests::env_lock();
    let _policy = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_SOTA_ALLOW_OPENAI");
    let labels = vec!["glm".into(), "openai-api".into()];
    assert!(loop_sota_allow_openai());
    let selected = preferred_loop_sota_label(
        "openai-api",
        &labels,
        &[true, true],
        loop_sota_allow_openai(),
        None,
    );
    assert_eq!(selected.as_deref(), Some("openai-api"));
}

#[test]
fn loop_sota_skips_openai_when_disallowed_even_if_first() {
    let labels = vec!["openai".into(), "glm".into(), "kimi".into()];
    let avail = vec![true, true, true];
    let pick = preferred_loop_sota_label("practice", &labels, &avail, false, None);
    assert_eq!(pick.as_deref(), Some("glm"));
    let pinned = preferred_loop_sota_label("practice", &labels, &avail, false, Some("openai"));
    assert_eq!(pinned.as_deref(), Some("openai"));
    let only_oai = preferred_loop_sota_label("practice", &["openai".into()], &[true], false, None);
    assert_eq!(only_oai, None);
}

#[test]
fn loop_initial_tier_honors_selected_oauth_model_and_explicit_override() {
    let labels = vec![
        "openai".into(),
        "qwen3.8-27b".into(),
        "tiny-1b".into(),
        "practice".into(),
    ];
    let avail = vec![true, true, true, true];
    let pick = preferred_loop_local_label("openai", &labels, &avail, None);
    assert_eq!(pick.as_deref(), Some("openai"));
    let pinned = preferred_loop_local_label("openai", &labels, &avail, Some("tiny-1b"));
    assert_eq!(pinned.as_deref(), Some("tiny-1b"));
    let already_local = preferred_loop_local_label("tiny-1b", &labels, &avail, None);
    assert_eq!(already_local.as_deref(), Some("tiny-1b"));
    let selected = preferred_loop_local_label(
        "openai",
        &["openai".into(), "practice".into()],
        &[true, true],
        None,
    );
    assert_eq!(selected.as_deref(), Some("openai"));
    for model in ["openai", "grok-4.6", "glm-5.3-flash"] {
        assert_eq!(
            preferred_loop_local_label(model, &["meta".into(), model.into()], &[true, true], None)
                .as_deref(),
            Some(model),
            "an incidental Meta route must not hijack the selected model"
        );
    }
    assert_eq!(
        preferred_loop_local_label(
            "practice",
            &["meta".into(), "practice".into()],
            &[true, true],
            None
        ),
        None,
        "Meta must never masquerade as a local fleet seat"
    );
}

#[test]
fn loop_club_preserves_selected_model_slot_and_cli_effort_when_labels_collide() {
    let _lock = crate::tests::env_lock();
    let _local_pin = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_LOCAL_CLUB");
    let _sota_pin = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_SOTA_CLUB");
    let _sota_on = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_SOTA");
    let _allow_oai = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_SOTA_ALLOW_OPENAI");

    struct SharedDriverSlot {
        model: String,
        levels: Vec<String>,
        effort: std::sync::Mutex<String>,
    }
    impl Club for SharedDriverSlot {
        fn respond(&self, _: &str) -> Result<String, String> {
            Ok(self.model.clone())
        }
        fn label(&self) -> &str {
            "openai"
        }
        fn live_model_name(&self) -> Option<String> {
            Some(self.model.clone())
        }
        fn supports_exact_launch_model(&self, model: &str) -> bool {
            self.model == model
        }
        fn reasoning_effort(&self) -> Option<String> {
            self.effort.lock().ok().map(|e| e.clone())
        }
        fn reasoning_levels(&self) -> &[String] {
            &self.levels
        }
        fn set_reasoning_effort(&self, requested: &str) -> Option<String> {
            let found = self
                .levels
                .iter()
                .find(|l| l.eq_ignore_ascii_case(requested))?
                .clone();
            *self.effort.lock().ok()? = found.clone();
            Some(found)
        }
    }

    let levels: Vec<String> = ["low", "medium", "high", "xhigh", "max"]
        .into_iter()
        .map(String::from)
        .collect();
    let sol: Arc<dyn Club> = Arc::new(SharedDriverSlot {
        model: "gpt-6.2-sol".into(),
        levels: levels.clone(),
        effort: std::sync::Mutex::new("low".into()),
    });
    let astra: Arc<dyn Club> = Arc::new(SharedDriverSlot {
        model: "gpt-6.2-astra".into(),
        levels,
        effort: std::sync::Mutex::new("low".into()),
    });

    let mut bag = crate::agent::club::Bag::for_render_test(&[(
        "openai",
        &[("gpt-6.2-sol", true), ("gpt-6.2-astra", true)],
    )]);
    assert!(bag.select_route(0, 0));
    bag.replace_in_hand_club_for_test(Arc::clone(&sol));
    assert!(bag.select_route(0, 1));
    bag.replace_in_hand_club_for_test(Arc::clone(&astra));
    assert_eq!(bag.set_reasoning_effort("max").as_deref(), Some("max"));

    let local = select_loop_local_club(&bag).expect("local loop club");
    assert_eq!(local.live_model_name().as_deref(), Some("gpt-6.2-astra"));
    assert_eq!(local.reasoning_effort().as_deref(), Some("max"));

    let sota = select_loop_sota_club(&bag).expect("sota loop club");
    assert_eq!(sota.live_model_name().as_deref(), Some("gpt-6.2-astra"));
    assert_eq!(sota.reasoning_effort().as_deref(), Some("max"));

    let bound_club =
        crate::agent::club::launch_effort(Arc::clone(&astra), "max", "cli").expect("cli effort");
    let binding = crate::app::launch::BoundRoute {
        club: bound_club,
        route: bag.in_hand_route_identity(),
        indices: bag.selected_route_indices(),
        workspace: std::env::temp_dir(),
        cli_effort: true,
    };

    let mut app = crate::seed_preview_app();
    app.bag = bag;
    app.launch_route = Some(binding);

    app.loop_ctl.tier = EscalationTier::Local;
    let club_local = app.loop_club();
    assert_eq!(
        club_local.live_model_name().as_deref(),
        Some("gpt-6.2-astra")
    );
    assert_eq!(club_local.reasoning_effort().as_deref(), Some("max"));
    assert_eq!(
        club_local.resolved_model_defaults()["reasoning_effort_source"],
        serde_json::json!("cli")
    );

    app.loop_ctl.tier = EscalationTier::Sota;
    let club_sota = app.loop_club();
    assert_eq!(
        club_sota.live_model_name().as_deref(),
        Some("gpt-6.2-astra")
    );
    assert_eq!(club_sota.reasoning_effort().as_deref(), Some("max"));
    assert_eq!(
        club_sota.resolved_model_defaults()["reasoning_effort_source"],
        serde_json::json!("cli")
    );
}

#[test]
fn provider_account_error_delays_retry_without_stall_or_swarm_escalation() {
    let _lock = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-provider-error-{}-{}",
        std::process::id(),
        now_ms()
    ));
    std::fs::create_dir(&root).unwrap();
    let _file = crate::tests::TestEnvGuard::set(
        "ANGEL_LOOP_FILE",
        root.join("loop.json").to_str().unwrap(),
    );
    let _mirror = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_STATE_DIR");
    for error in [
        r#"HTTP 402: {"error":{"code":"billing_not_configured","type":"billing_error"}}"#,
        "HTTP 401: Unauthorized",
        "HTTP 403: Forbidden",
        "HTTP 429: monthly quota exhausted",
    ] {
        let mut app = crate::seed_preview_app();
        app.loop_ctl = LoopState {
            status: LoopStatus::Running,
            awaiting_turn: true,
            stale_count: 3,
            task: "improve the candidate".into(),
            workspace: Some(root.clone()),
            podrace: true,
            ..Default::default()
        };
        app.loop_harvest_error_with_tools(error.into(), ToolStripSnapshot::default());
        assert_eq!(app.loop_ctl.status, LoopStatus::Running, "{error}");
        assert_eq!(app.loop_ctl.iteration, 1);
        assert_eq!(app.loop_ctl.tier, EscalationTier::Local);
        assert_eq!(app.loop_ctl.stale_count, 3);
        assert_eq!(app.loop_ctl.tool_calls_total, 0);
        assert_eq!(app.loop_ctl.last_error.as_deref(), Some(error));
        assert!(app.loop_ctl.wake_at.unwrap() > Instant::now() + Duration::from_secs(59));
        app.loop_arm();
        assert!(app.thinking.is_none(), "no immediate paid retry");
        assert!(!app.loop_ctl.awaiting_turn);
        assert!(app.loop_pending.is_none());
        let saved: LoopState =
            serde_json::from_slice(&std::fs::read(root.join("loop.json")).unwrap()).unwrap();
        assert_eq!(saved.status, LoopStatus::Running);
        assert_eq!(saved.last_error.as_deref(), Some(error));
    }
    for error in [
        "HTTP 429: Too Many Requests",
        "HTTP 503: temporarily unavailable",
        "transport timeout",
    ] {
        assert!(!crate::agent::club::error_requires_provider_action(error));
    }
    std::fs::remove_file(root.join("loop.json")).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn execution_blocker_pauses_once_without_retry_and_preserves_progress() {
    let _lock = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-execution-blocker-{}-{}",
        std::process::id(),
        now_ms()
    ));
    std::fs::create_dir(&root).unwrap();
    let _file = crate::tests::TestEnvGuard::set(
        "ANGEL_LOOP_FILE",
        root.join("loop.json").to_str().unwrap(),
    );
    let _mirror = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_STATE_DIR");
    let mut app = crate::seed_preview_app();
    app.loop_ctl = LoopState {
        status: LoopStatus::Running,
        awaiting_turn: true,
        stale_count: 2,
        task: "improve candidate".into(),
        workspace: Some(root.clone()),
        podrace: true,
        ..Default::default()
    };
    crate::agent::harness::exec::set_sandbox_receipt(Some(
        serde_json::json!({"helper_error": "Landlock unavailable; run angel --doctor", "helper_phase": "landlock", "helper_exit": 1}),
    ));
    let error = crate::agent::harness::execution_blocker(
        "shell",
        "tool error: shell command failed (exit 1)\nbwrap: setting up uid map: Permission denied",
    )
    .unwrap();
    app.loop_harvest_error_with_tools(
        error.clone(),
        ToolStripSnapshot {
            calls: 20,
            errors: 1,
            outcome_actions: vec!["new synthetic probe".into()],
            ..Default::default()
        },
    );
    assert_eq!(app.loop_ctl.status, LoopStatus::Paused);
    assert_eq!(app.loop_ctl.tier, EscalationTier::Local);
    assert_eq!(app.loop_ctl.stale_count, 2);
    assert!(app.loop_ctl.outcome_actions_seen.is_empty());
    assert!(app.loop_ctl.wake_at.is_none());
    assert!(!app.loop_ctl.retry_after_error);
    app.loop_arm();
    assert!(app.thinking.is_none());
    assert!(!app.loop_ctl.awaiting_turn);
    let saved: LoopState =
        serde_json::from_slice(&std::fs::read(root.join("loop.json")).unwrap()).unwrap();
    assert_eq!(saved.status, LoopStatus::Paused);
    assert_eq!(saved.execution_blocker.as_deref(), Some(error.as_str()));
    app.loop_ctl = saved;
    app.loop_command(Some("pause".into()));
    assert_eq!(app.loop_resume(), "loop resumed");
    assert!(app.loop_ctl.execution_blocker.is_none());
    assert_eq!(app.loop_ctl.last_setback.as_deref(), Some(error.as_str()));
    app.loop_harvest_error_with_tools(error, ToolStripSnapshot::default());
    assert_eq!(app.loop_ctl.status, LoopStatus::Paused);
    assert_eq!(app.loop_ctl.iteration, 2);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn podrace_submission_clock_steers_a_measured_but_unsubmitted_run() {
    let _lock = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-first-submission-{}-{}",
        std::process::id(),
        now_ms()
    ));
    std::fs::create_dir(&root).unwrap();
    let _file = crate::tests::TestEnvGuard::set(
        "ANGEL_LOOP_FILE",
        root.join("loop.json").to_str().unwrap(),
    );
    let _mirror = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_STATE_DIR");
    let podrace = || LoopState {
        status: LoopStatus::Running,
        task: "produce wins on the board".into(),
        workspace: Some(root.clone()),
        podrace: true,
        first_candidate_iters: 3,
        first_submission_iters: 2,
        ..Default::default()
    };
    let measured = |what: &str| ToolStripSnapshot {
        calls: 1,
        verified_outcome_actions: vec![format!("measured:shell:./benchmark.sh {what}:result=ab")],
        ..Default::default()
    };

    let mut app = crate::seed_preview_app();
    app.loop_ctl = podrace();
    app.terminal_focused = false;
    app.loop_harvest_with_tools("DIRECTION: measure the candidate".into(), measured("a"));
    assert_eq!(app.loop_ctl.first_measured_iteration, Some(1));
    app.loop_harvest("DIRECTION: tune".into());
    assert!(
        !app.loop_submission_overdue(),
        "one iteration since: not yet"
    );
    app.loop_harvest("DIRECTION: tune more".into());
    assert!(
        app.loop_submission_overdue(),
        "two iterations since the measurement"
    );
    assert_eq!(app.loop_ctl.status, LoopStatus::Running);
    let prompt = app
        .loop_iteration_convo()
        .pop()
        .expect("iteration prompt")
        .content
        .to_string();
    assert!(
        prompt.contains("⠳⠃ measured=1 submissions=0 iterations_since_first_measurement=2"),
        "{prompt}"
    );
    app.loop_harvest_with_tools("DIRECTION: measure another".into(), measured("b"));
    assert_eq!(
        app.loop_ctl.status,
        LoopStatus::Running,
        "three since: still directing"
    );
    app.loop_harvest("DIRECTION: tune yet again".into());
    assert_eq!(
        app.loop_ctl.status,
        LoopStatus::Running,
        "4 iterations since: continue with submission steering"
    );
    assert_eq!(
        app.loop_ctl.last_setback.as_deref(),
        Some(
            format!(
                "{} measured=2 since=4",
                crate::agent::harness::book::d45_iteration::SUBMIT_DUE
            )
            .as_str()
        )
    );
    assert!(app.loop_ctl.wake_at.is_some());
    assert!(!app.take_attention_request());

    let mut app = crate::seed_preview_app();
    app.loop_ctl = podrace();
    app.loop_harvest_with_tools("DIRECTION: measure".into(), measured("a"));
    app.loop_harvest_with_tools(
        "DIRECTION: submit".into(),
        ToolStripSnapshot {
            calls: 1,
            verified_outcome_actions: vec!["submitted:shell:board submit cand:result=cd".into()],
            ..Default::default()
        },
    );
    for i in 1..=6 {
        app.loop_harvest(format!("DIRECTION: next {i}"));
    }
    assert_eq!(app.loop_ctl.status, LoopStatus::Running);
    assert!(
        !app.loop_iteration_convo()
            .pop()
            .expect("iteration prompt")
            .content
            .to_string()
            .contains("SUBMISSION OVERDUE")
    );

    app.loop_harvest_with_tools("DIRECTION: new winner".into(), measured("c"));
    assert!(app.loop_ctl.first_measured_iteration.is_some(), "re-armed");
    assert!(!app.loop_submission_overdue());
    for i in 1..=4 {
        app.loop_harvest(format!("DIRECTION: sit {i}"));
    }
    assert!(
        app.loop_submission_overdue(),
        "unsent winner is overdue again"
    );
    assert_eq!(
        app.loop_ctl.status,
        LoopStatus::Running,
        "podrace never stops"
    );
    assert!(
        app.loop_ctl
            .last_setback
            .as_deref()
            .is_some_and(|s| s.starts_with(crate::agent::harness::book::d45_iteration::SUBMIT_DUE))
    );

    let mut app = crate::seed_preview_app();
    app.loop_ctl = podrace();
    app.loop_ctl.first_submission_iters = 0;
    app.loop_harvest_with_tools("DIRECTION: measure".into(), measured("a"));
    for i in 1..=6 {
        app.loop_harvest(format!("DIRECTION: drift {i}"));
    }
    assert_eq!(app.loop_ctl.status, LoopStatus::Running);
}

fn scripted_verifier_failure(command: &str, output: &str) -> ToolStripSnapshot {
    let mut strip = crate::ui::toolstrip::ToolStrip::default();
    let id = crate::agent::harness::ToolEventId("blocked-fixture".into());
    let args = crate::agent::harness::summarize_args(&serde_json::json!({"command": command}));
    strip.call_event(id.clone(), "shell", &args);
    strip.result_event(
        &id,
        "shell",
        output,
        crate::agent::harness::ToolOutcome {
            execution: crate::agent::harness::ExecutionOutcome::Failed,
            verification: crate::agent::harness::VerificationOutcome::NotApplicable,
        },
    );
    strip.snapshot()
}

#[test]
fn loop_ctl_blocked_tail_redaction_and_stable_digest() {
    let _lock = crate::tests::env_lock();
    let _secret =
        crate::tests::TestEnvGuard::set("ANGEL_T_BLOCKED_SECRET", "fixture-credential-123456");
    let command = "./benchmark.sh --token fixture-credential-123456 --golden fixture.json";
    let snap = scripted_verifier_failure(
        command,
        "tool error: shell command failed (exit 1)\nold stdout\n[stderr] missing golden\n[stderr] fixture-credential-123456\nlast stdout",
    );
    let failure = &snap.verifier_failure_details[0];
    assert_eq!(failure.exit_code, "1");
    assert!(failure.tail.starts_with("[stderr] missing golden"));
    assert!(failure.tail.ends_with("last stdout"));
    assert!(!failure.diagnostic().contains("fixture-credential-123456"));
    assert!(failure.diagnostic().contains("redacted"));
    assert!(failure.command.ends_with("--golden fixture.json"));
    assert!(failure.diagnostic().contains("failure_digest:"));
    let lines = crate::ui::toolstrip::VerifierFailure::new(
        "./benchmark.sh",
        "shell command failed (exit 1)\n0\n1\n2\n3\n4\n5\n6\n7",
    );
    assert_eq!(lines.tail, "2\n3\n4\n5\n6\n7");
    let same = scripted_verifier_failure(
        command,
        "tool error: shell command failed (exit 1)\nold   stdout\n[stderr] missing   golden\n[stderr] fixture-credential-123456\nlast stdout",
    );
    assert_eq!(
        failure.failure_digest,
        same.verifier_failure_details[0].failure_digest
    );
    let long = crate::ui::toolstrip::VerifierFailure::new(
        &"é".repeat(250),
        &format!("shell command failed (exit 2)\n{}\nend", "é".repeat(500)),
    );
    assert!(long.command.chars().count() <= 200);
    assert!(long.tail.len() <= 600);
    assert!(long.tail.ends_with("end"));
    assert!(long.tail.lines().count() <= 6);
    let empty = crate::ui::toolstrip::VerifierFailure::new(
        "./benchmark.sh",
        "shell command failed (exit 1)",
    );
    assert!(empty.tail.contains("no output captured"));
}

#[test]
fn loop_ctl_blocked_repeat_escalates_and_continues_by_default() {
    let _lock = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-loop-blocked-default-{}-{}",
        std::process::id(),
        now_ms()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let _file = crate::tests::TestEnvGuard::set(
        "ANGEL_LOOP_FILE",
        root.join("loop.json").to_str().unwrap(),
    );
    let _mirror = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_STATE_DIR");
    let _limit = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_BLOCKED_REPEAT_LIMIT");
    let mut app = crate::seed_preview_app();
    app.loop_ctl = LoopState {
        status: LoopStatus::Running,
        task: "benchmark candidate".into(),
        podrace: true,
        workspace: Some(root.clone()),
        ..Default::default()
    };
    let failed = scripted_verifier_failure(
        "./benchmark.sh --golden fixture.json",
        "tool error: shell command failed (exit 1)\n[stderr] missing fixture.json",
    );
    app.loop_harvest_with_tools("VERIFY blocked".into(), failed.clone());
    app.loop_ctl.blocked_prompt_digest =
        Some(failed.verifier_failure_details[0].failure_digest.clone());
    app.loop_harvest_error_with_tools("fixture tool failed".into(), failed.clone());
    app.loop_harvest("VERIFY blocked: please restore it".into());
    assert_ne!(app.loop_ctl.status, LoopStatus::Paused);
    assert_eq!(app.loop_ctl.escalations.len(), 1);
    assert_eq!(
        app.loop_ctl.escalations[0]["kind"],
        "verifier_blocked_repeat"
    );
    assert_eq!(app.loop_ctl.blocked_repeat_count, 0);
    let setback = app.loop_ctl.last_setback.clone().unwrap_or_default();
    let blocked = crate::agent::harness::book::l_loops::BLOCKED_REPEAT.cells();
    assert!(
        setback.starts_with(&format!("{blocked} count=3\n")),
        "{setback}"
    );
    assert!(setback.contains("missing fixture.json"), "{setback}");
}

#[test]
fn loop_ctl_blocked_repeat_pause_ledger_and_gauge() {
    let _lock = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-loop-blocked-{}-{}",
        std::process::id(),
        now_ms()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let _file = crate::tests::TestEnvGuard::set(
        "ANGEL_LOOP_FILE",
        root.join("loop.json").to_str().unwrap(),
    );
    let _mirror = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_STATE_DIR");
    let _limit = crate::tests::TestEnvGuard::set("ANGEL_LOOP_BLOCKED_REPEAT_LIMIT", "3");
    let mut app = crate::seed_preview_app();
    app.loop_ctl = LoopState {
        status: LoopStatus::Running,
        task: "benchmark candidate".into(),
        podrace: true,
        workspace: Some(root.clone()),
        ..Default::default()
    };
    let failed = scripted_verifier_failure(
        "./benchmark.sh --golden fixture.json",
        "tool error: shell command failed (exit 1)\n[stderr] missing fixture.json",
    );
    app.loop_harvest_with_tools("VERIFY blocked".into(), failed.clone());
    assert_eq!(app.loop_ctl.status, LoopStatus::Running);
    assert_eq!(app.loop_ctl.blocked_repeat_count, 1);
    let prompt = app.loop_iteration_convo();
    assert!(prompt.last().unwrap().content.to_string().contains("⠳⠁"));
    app.loop_ctl.blocked_prompt_digest =
        Some(failed.verifier_failure_details[0].failure_digest.clone());
    let same_digest = scripted_verifier_failure(
        "./benchmark.sh --golden fixture.json",
        "tool error: shell command failed (exit 1)\n[stderr] missing   fixture.json",
    );
    app.loop_harvest_error_with_tools("fixture tool failed".into(), same_digest);
    assert_eq!(app.loop_ctl.status, LoopStatus::Running);
    assert_eq!(app.loop_ctl.blocked_repeat_count, 2);
    assert!(
        !app.loop_iteration_convo()
            .last()
            .unwrap()
            .content
            .to_string()
            .contains("⠳⠁")
    );
    app.loop_harvest("VERIFY blocked: please restore it".into());
    assert_eq!(app.loop_ctl.status, LoopStatus::Paused);
    assert!(app.loop_ctl.wake_at.is_none());
    let rows: Vec<_> = app
        .messages
        .iter()
        .filter(|m| matches!(m.role, Role::Activity) && m.text.contains("verification blocked —"))
        .collect();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].text.ends_with("×3"));
    assert_eq!(app.loop_ctl.escalations.len(), 1);
    let entry = &app.loop_ctl.escalations[0];
    assert_eq!(entry["kind"], "verifier_blocked_repeat");
    assert_eq!(entry["iteration_start"], 1);
    assert_eq!(entry["iteration_end"], 3);
    let reason = entry["diagnostic"].as_str().unwrap();
    assert!(reason.contains("exit code: 1"));
    assert!(reason.contains("missing fixture.json"));
    assert!(reason.contains(&format!(
        "run ./benchmark.sh --golden fixture.json in {}; /loop resume after it exits 0",
        root.display()
    )));
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("loop.json")).unwrap()).unwrap();
    assert_eq!(saved["escalations"][0], *entry);
    let status = app.loop_status_text();
    assert!(
        status.contains("escalated 1× · last verifier_blocked_repeat (iterations 1–3)"),
        "{status}"
    );
    assert!(
        crate::agent::harness::progress_ledger_snapshot()["escalations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "verifier_blocked_repeat")
    );
    assert_eq!(app.loop_ctl.log.len(), 3);
    assert_eq!(app.loop_resume(), "loop resumed");
    assert_eq!(app.loop_ctl.blocked_repeat_count, 0);
    assert!(app.loop_ctl.blocked_prompt_digest.is_none());
    let _two = crate::tests::TestEnvGuard::set("ANGEL_LOOP_BLOCKED_REPEAT_LIMIT", "2");
    app.loop_harvest_with_tools("VERIFY blocked".into(), failed.clone());
    assert_eq!(app.loop_ctl.status, LoopStatus::Running);
    app.loop_harvest_with_tools("VERIFY blocked".into(), failed);
    assert_eq!(app.loop_ctl.status, LoopStatus::Paused);
    assert_eq!(app.loop_ctl.escalations.len(), 2);
    assert_eq!(app.loop_ctl.escalations[1]["iteration_start"], 4);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn loop_ctl_blocked_changed_failure_reset_verified_clear_and_opt_out() {
    let _lock = crate::tests::env_lock();
    let _limit = crate::tests::TestEnvGuard::set("ANGEL_LOOP_BLOCKED_REPEAT_LIMIT", "0");
    let mut app = crate::seed_preview_app();
    app.loop_ctl = LoopState {
        status: LoopStatus::Running,
        task: "benchmark candidate".into(),
        podrace: true,
        ..Default::default()
    };
    let a = scripted_verifier_failure(
        "./benchmark.sh",
        "shell command failed (exit 1)\n[stderr] missing fixture",
    );
    for _ in 0..4 {
        app.loop_harvest_with_tools("VERIFY blocked".into(), a.clone());
    }
    assert_eq!(app.loop_ctl.status, LoopStatus::Running);
    assert_eq!(app.loop_ctl.blocked_repeat_count, 4);
    assert!(app.loop_ctl.escalations.is_empty());
    let b = scripted_verifier_failure(
        "./benchmark.sh",
        "shell command failed (exit 2)\n[stderr] invalid fixture",
    );
    app.loop_harvest_with_tools("VERIFY blocked".into(), b);
    assert_eq!(app.loop_ctl.blocked_repeat_count, 1);
    assert_eq!(app.loop_ctl.blocked_first_iteration, 5);
    app.loop_harvest_with_tools(
        "DIRECTION: verified".into(),
        ToolStripSnapshot {
            verified_outcome_actions: vec!["measured:shell:./benchmark.sh:result=ok".into()],
            ..Default::default()
        },
    );
    assert!(app.loop_ctl.verifier_blocked.is_none());
    assert!(app.loop_ctl.verifier_failure.is_none());
    assert_eq!(app.loop_ctl.blocked_repeat_count, 0);
}

#[test]
fn blocked_verifier_rides_first_in_the_iteration_prompt() {
    let mut app = crate::seed_preview_app();
    app.loop_ctl = LoopState {
        status: LoopStatus::Running,
        task: "win the kernel podrace".into(),
        podrace: true,
        verifier_blocked: Some("benchctl measure-job: missing required --golden".into()),
        steer_notes: vec!["keep the ledger current".into()],
        ..Default::default()
    };
    let prompt = app
        .loop_iteration_convo()
        .pop()
        .expect("iteration prompt")
        .content
        .to_string();
    let blocked_at = prompt
        .find("⠳⠁")
        .expect("the blocked block rides the prompt");
    let blocked_pages = crate::agent::harness::book::ou_checkpoints::BLOCKED
        .sub()
        .pages
        .join(" ");
    assert!(blocked_pages.contains("Do not propose a new optimization direction"));
    assert!(blocked_pages.contains("Notes in the repository are not a blocker; missing inputs that a script in the repository can fetch are not a blocker"));
    assert!(
        !prompt.contains("Do not propose a new optimization direction"),
        "{prompt}"
    );
    let steer_at = prompt
        .find("⠪⠙")
        .or_else(|| prompt.find("⠪⠉"))
        .expect("steer block present for ordering");
    assert!(
        blocked_at < steer_at,
        "the blocked block must precede the steering block"
    );

    app.loop_ctl.verifier_blocked = None;
    let clean = app
        .loop_iteration_convo()
        .pop()
        .expect("iteration prompt")
        .content
        .to_string();
    assert!(!clean.contains("⠳⠁"));
}

#[test]
fn podrace_first_candidate_clock_steers_unmeasured_runs() {
    let _lock = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-first-candidate-{}-{}",
        std::process::id(),
        now_ms()
    ));
    std::fs::create_dir(&root).unwrap();
    let _file = crate::tests::TestEnvGuard::set(
        "ANGEL_LOOP_FILE",
        root.join("loop.json").to_str().unwrap(),
    );
    let _mirror = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_STATE_DIR");
    let podrace = || LoopState {
        status: LoopStatus::Running,
        task: "improve the kernel".into(),
        workspace: Some(root.clone()),
        podrace: true,
        first_candidate_iters: 3,
        ..Default::default()
    };

    let mut app = crate::seed_preview_app();
    app.loop_ctl = podrace();
    app.terminal_focused = false;
    app.loop_harvest("DIRECTION: explore micro-opt 1".into());
    app.loop_harvest("DIRECTION: explore micro-opt 2".into());
    assert_eq!(
        app.loop_ctl.status,
        LoopStatus::Running,
        "the clock arms at 3, not 2"
    );
    app.loop_harvest("DIRECTION: explore micro-opt 3".into());
    assert_eq!(app.loop_ctl.status, LoopStatus::Running);
    let note = app.loop_ctl.loop_note.clone().unwrap_or_default();
    assert_eq!(
        note,
        format!(
            "{} iterations=3",
            crate::agent::harness::book::d45_iteration::NO_CANDIDATE
        )
    );
    assert!(
        app.loop_ctl.last_setback.is_none(),
        "the clock informs; it does not set back"
    );
    assert!(app.messages.iter().any(|m| {
        matches!(m.role, Role::System)
            && m.text
                .contains("no measured candidate yet after 3 iterations")
    }));
    assert!(app.loop_ctl.wake_at.is_some());
    assert!(!app.take_attention_request());

    let mut app = crate::seed_preview_app();
    app.loop_ctl = podrace();
    app.loop_ctl.verifier_blocked = Some("benchctl measure-job: missing required --golden".into());
    app.loop_ctl.iteration = 2;
    app.loop_harvest("DIRECTION: explore micro-opt 3".into());
    assert_eq!(app.loop_ctl.status, LoopStatus::Running);
    assert!(
        app.loop_ctl
            .loop_note
            .as_deref()
            .unwrap_or_default()
            .contains("missing required --golden")
    );

    let mut app = crate::seed_preview_app();
    app.loop_ctl = podrace();
    app.loop_harvest_with_tools(
        "DIRECTION: measure locally".into(),
        ToolStripSnapshot {
            calls: 1,
            verified_outcome_actions: vec![
                "measured:shell:./benchmark.sh --local-iterate:result=ab".into(),
            ],
            ..Default::default()
        },
    );
    app.loop_harvest("DIRECTION: tune the kernel".into());
    app.loop_harvest("DIRECTION: tune again".into());
    assert_eq!(app.loop_ctl.status, LoopStatus::Running);
    assert_eq!(app.loop_ctl.measured_candidates, 1);
    assert!(app.loop_ctl.wake_at.is_some(), "continuation armed");

    let mut app = crate::seed_preview_app();
    app.loop_ctl = podrace();
    app.loop_ctl.first_candidate_iters = 0;
    for i in 1..=5 {
        app.loop_harvest(format!("DIRECTION: drift {i}"));
    }
    assert_eq!(app.loop_ctl.status, LoopStatus::Running);

    let mut app = crate::seed_preview_app();
    app.loop_ctl = podrace();
    app.loop_ctl.podrace = false;
    for i in 1..=5 {
        app.loop_harvest(format!("DIRECTION: build {i}"));
    }
    assert_eq!(app.loop_ctl.status, LoopStatus::Running);

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn parse_interval_units() {
    assert_eq!(parse_interval("30s"), Some(30));
    assert_eq!(parse_interval("5m"), Some(300));
    assert_eq!(parse_interval("2h"), Some(7200));
    assert_eq!(parse_interval("90"), Some(90));
    assert_eq!(parse_interval("ship"), None);
}

#[test]
fn split_interval_separates_cadence_from_task() {
    assert_eq!(
        split_interval("5m fix the bug"),
        (300, "fix the bug".to_string())
    );
    assert_eq!(split_interval("just do it"), (0, "just do it".to_string()));
    assert_eq!(split_interval("30s"), (30, String::new()));
    assert_eq!(split_interval("ship"), (0, "ship".to_string()));
}

#[test]
fn loop_start_options_parse_iteration_ghost_and_endless() {
    assert_eq!(
        parse_loop_start_options("[iterations=25] harden the harness"),
        ("harden the harness".to_string(), Some(25))
    );
    assert_eq!(
        parse_loop_start_options("iterations=7 ship it"),
        ("ship it".to_string(), Some(7))
    );
    assert_eq!(
        parse_loop_start_options("endless keep improving"),
        ("keep improving".to_string(), Some(0))
    );
    assert_eq!(
        parse_loop_start_options("[iterations=endless] keep improving"),
        ("keep improving".to_string(), Some(0))
    );
    assert_eq!(
        parse_loop_start_options("max=∞ keep improving"),
        ("keep improving".to_string(), Some(0))
    );
}

#[test]
fn parse_usize_or_endless_accepts_infinite_aliases() {
    assert_eq!(parse_usize_or_endless("25"), Some(25));
    assert_eq!(parse_usize_or_endless("0"), Some(0));
    assert_eq!(parse_usize_or_endless("endless"), Some(0));
    assert_eq!(parse_usize_or_endless("infinity"), Some(0));
    assert_eq!(parse_usize_or_endless("no_limit"), Some(0));
    assert_eq!(parse_usize_or_endless("nope"), None);
}

#[test]
fn cycle_elapsed_is_runtime_only() {
    let mut st = LoopState {
        status: LoopStatus::Running,
        wake_at: Some(Instant::now() + Duration::from_secs(10)),
        cycle_started_ms: None,
        ..Default::default()
    };
    assert_eq!(cycle_elapsed_secs(&st), None);
    st.wake_at = None;
    st.cycle_started_ms = Some(now_ms().saturating_sub(2_000));
    assert!(cycle_elapsed_secs(&st).is_some_and(|secs| secs <= 3));
}

#[test]
fn persisted_active_podrace_and_ordinary_loops_rearm_after_restart() {
    let path = std::env::temp_dir().join(format!(
        "angel-loop-podrace-resume-{}-{}.json",
        std::process::id(),
        now_ms()
    ));
    let write = |state: &LoopState| {
        std::fs::write(&path, serde_json::to_vec(state).unwrap()).unwrap();
    };

    write(&LoopState {
        status: LoopStatus::Running,
        podrace: true,
        ..Default::default()
    });
    let resumed = load_from_path(path.clone()).unwrap();
    assert_eq!(resumed.status, LoopStatus::Running);
    assert!(resumed.wake_at.is_some());

    write(&LoopState {
        status: LoopStatus::Running,
        ..Default::default()
    });
    let ordinary = load_from_path(path.clone()).unwrap();
    assert_eq!(ordinary.status, LoopStatus::Running);
    assert!(ordinary.wake_at.is_some());

    let _ = std::fs::remove_file(path);
}

fn acceptance_memo_workspace(tag: &str) -> (PathBuf, PathBuf) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "angel-loop-red-memo-{tag}-{}-{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let workspace = root.join("workspace");
    std::fs::create_dir_all(&workspace).unwrap();
    let git = |args: &[&str]| {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(&workspace)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    git(&["init", "-q"]);
    git(&["config", "user.email", "angel@example.invalid"]);
    git(&["config", "user.name", "Angel Test"]);
    std::fs::write(workspace.join("candidate.txt"), "one\n").unwrap();
    std::fs::write(workspace.join(".gitignore"), ".gate-runs.txt\n").unwrap();
    git(&["add", "candidate.txt", ".gitignore"]);
    git(&["commit", "-q", "-m", "seed"]);
    (root, workspace)
}

fn shell_single_quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\"'\"'"))
}

fn red_sentinel_command(sentinel: &Path, marker: &str) -> String {
    format!(
        "printf '{marker}\\n' >> {}; printf 'acceptance red\\n'; exit 7",
        shell_single_quote(sentinel)
    )
}

fn execute_acceptance_plan_for_test(
    state: &mut LoopState,
    command: &str,
    workspace: &Path,
) -> (VerifyResult, bool) {
    match prepare_acceptance_gate(state, command, workspace) {
        AcceptanceGatePlan::Replay(result) => (result, false),
        AcceptanceGatePlan::Execute(run) => {
            let output = std::process::Command::new("sh")
                .arg("-c")
                .arg(command)
                .current_dir(workspace)
                .output()
                .unwrap();
            let combined = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let result = VerifyResult {
                passed: output.status.success(),
                summary: format!("sentinel exit {:?}", output.status.code()),
                detail: failure_detail(&combined),
                receipt: None,
            };
            record_acceptance_result(state, run, &result, workspace);
            (result, true)
        }
    }
}

#[test]
fn unchanged_red_acceptance_executes_once_and_survives_state_reload() {
    let _lock = crate::tests::env_lock();
    let _threshold = crate::tests::TestEnvGuard::set("ANGEL_LOOP_VERIFY_THRESHOLD", "1");
    let (root, workspace) = acceptance_memo_workspace("unchanged");
    let sentinel = workspace.join(".gate-runs.txt");
    let command = red_sentinel_command(&sentinel, "same");
    let mut state = LoopState {
        workspace: Some(workspace.clone()),
        accept_cmd: Some(command.clone()),
        status: LoopStatus::Paused,
        ..Default::default()
    };

    let (first, first_executed) =
        execute_acceptance_plan_for_test(&mut state, &command, &workspace);
    assert!(first_executed);
    assert!(!first.passed);
    assert_eq!(state.last_failed_acceptance.as_ref().unwrap().attempts, 1);
    assert_eq!(
        std::fs::read_to_string(&sentinel).unwrap().lines().count(),
        1
    );

    let state_file = root.join("state.json");
    std::fs::write(&state_file, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut reloaded = load_from_path(state_file).expect("memoized loop state reloads");
    let (replayed, second_executed) =
        execute_acceptance_plan_for_test(&mut reloaded, &command, &workspace);
    assert!(!second_executed, "unchanged red must not spawn a process");
    assert!(!replayed.passed);
    assert!(
        replayed.summary.contains("process skipped"),
        "{}",
        replayed.summary
    );
    assert_eq!(
        reloaded.last_failed_acceptance.as_ref().unwrap().attempts,
        2
    );
    assert_eq!(
        std::fs::read_to_string(&sentinel).unwrap().lines().count(),
        1,
        "the process sentinel proves the unchanged red ran only once"
    );

    reloaded.last_failed_acceptance.as_mut().unwrap().attempts = ACCEPTANCE_RED_MEMO_MAX_ATTEMPTS;
    let (_, capped_executed) =
        execute_acceptance_plan_for_test(&mut reloaded, &command, &workspace);
    assert!(!capped_executed);
    assert_eq!(
        reloaded.last_failed_acceptance.as_ref().unwrap().attempts,
        ACCEPTANCE_RED_MEMO_MAX_ATTEMPTS,
        "unchanged-red attempt accounting must saturate at its persisted cap"
    );
    assert_eq!(
        std::fs::read_to_string(&sentinel).unwrap().lines().count(),
        1
    );

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn changed_workspace_command_or_config_reexecutes_red_acceptance() {
    let _lock = crate::tests::env_lock();
    let _threshold = crate::tests::TestEnvGuard::set("ANGEL_LOOP_VERIFY_THRESHOLD", "1");
    let (root, workspace) = acceptance_memo_workspace("invalidate");
    let sentinel = workspace.join(".gate-runs.txt");
    let first_command = red_sentinel_command(&sentinel, "first-command");
    let mut state = LoopState {
        workspace: Some(workspace.clone()),
        accept_cmd: Some(first_command.clone()),
        status: LoopStatus::Paused,
        ..Default::default()
    };

    assert!(execute_acceptance_plan_for_test(&mut state, &first_command, &workspace).1);
    assert!(!execute_acceptance_plan_for_test(&mut state, &first_command, &workspace).1);

    std::fs::write(workspace.join("candidate.txt"), "two\n").unwrap();
    assert!(
        execute_acceptance_plan_for_test(&mut state, &first_command, &workspace).1,
        "tracked workspace mutation must force a fresh process"
    );
    assert_eq!(state.last_failed_acceptance.as_ref().unwrap().attempts, 1);

    let second_command = red_sentinel_command(&sentinel, "second-command");
    state.accept_cmd = Some(second_command.clone());
    assert!(
        execute_acceptance_plan_for_test(&mut state, &second_command, &workspace).1,
        "an exact command change must force a fresh process"
    );
    assert_eq!(state.last_failed_acceptance.as_ref().unwrap().attempts, 1);

    state.baseline_passed = Some(9);
    assert!(
        execute_acceptance_plan_for_test(&mut state, &second_command, &workspace).1,
        "a verifier configuration change must force a fresh process"
    );
    assert_eq!(state.last_failed_acceptance.as_ref().unwrap().attempts, 1);
    assert_eq!(
        std::fs::read_to_string(&sentinel).unwrap().lines().count(),
        4,
        "initial, changed-workspace, changed-command, and changed-config executions only"
    );

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn ambiguous_workspace_fingerprint_never_reuses_red_acceptance() {
    let _lock = crate::tests::env_lock();
    let _threshold = crate::tests::TestEnvGuard::set("ANGEL_LOOP_VERIFY_THRESHOLD", "1");
    let root = std::env::temp_dir().join(format!(
        "angel-loop-red-memo-ambiguous-{}-{}",
        std::process::id(),
        now_ms()
    ));
    let workspace = root.join("not-a-git-workspace");
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::write(workspace.join(".git"), "invalid fixture git marker\n").unwrap();
    let sentinel = workspace.join("gate-runs.txt");
    let command = red_sentinel_command(&sentinel, "ambiguous");
    let mut state = LoopState {
        workspace: Some(workspace.clone()),
        accept_cmd: Some(command.clone()),
        ..Default::default()
    };

    assert!(execute_acceptance_plan_for_test(&mut state, &command, &workspace).1);
    assert!(state.last_failed_acceptance.is_none());
    assert!(execute_acceptance_plan_for_test(&mut state, &command, &workspace).1);
    assert_eq!(
        std::fs::read_to_string(&sentinel).unwrap().lines().count(),
        2
    );

    let _ = std::fs::remove_dir_all(root);
}

struct AcceptanceFixture(PathBuf, PathBuf);

impl AcceptanceFixture {
    fn new(tag: &str) -> Self {
        let (root, workspace) = acceptance_memo_workspace(tag);
        Self(root, workspace)
    }

    fn workspace(&self) -> &Path {
        &self.1
    }
}

impl Drop for AcceptanceFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn run_accept_cmd_judges_exit_status() {
    let fixture = AcceptanceFixture::new("exit-status");
    let ws = fixture.workspace();
    assert!(run_accept_cmd("exit 0", None, ws, "loop-test").passed);
    assert!(!run_accept_cmd("exit 3", None, ws, "loop-test").passed);
    assert!(!run_accept_cmd("false", None, ws, "loop-test").passed);
    assert!(run_accept_cmd("true", None, ws, "loop-test").passed);
}

#[test]
fn run_accept_cmd_rejects_capped_exit_only_receipts() {
    let _env = crate::tests::env_lock();
    let fixture = AcceptanceFixture::new("capped-exit-only");
    for stream in [1, 2] {
        let command =
            format!("/usr/bin/python3 -c 'import os; os.write({stream}, b\"x\" * 1048577)'");
        let result = run_accept_cmd(&command, None, fixture.workspace(), "loop-test");
        assert!(!result.passed, "{stream}: {}", result.summary);
        assert!(
            result.summary.contains("REJECTED EVIDENCE"),
            "{}",
            result.summary
        );
        assert!(
            result.summary.contains("complete-capture limit"),
            "{}",
            result.summary
        );
        assert!(!result.detail.is_empty(), "retained diagnostics missing");
        assert!(
            result.detail.chars().count() <= 3000,
            "failure detail not bounded"
        );
        assert!(
            result.receipt.is_some(),
            "actual execution receipt discarded"
        );
    }
}

#[test]
fn run_accept_cmd_zero_threshold_cannot_accept_capped_green_prefix() {
    let _env = crate::tests::env_lock();
    let _threshold = crate::tests::TestEnvGuard::set("ANGEL_LOOP_VERIFY_THRESHOLD", "0");
    let fixture = AcceptanceFixture::new("capped-zero-threshold");
    for stream in [1, 2] {
        let command = format!(
            "/usr/bin/python3 -c 'import os; os.write(1, b\"test result: ok. 9 passed; 0 failed; 0 ignored;\\n\"); os.write({stream}, b\"x\" * 1048577)'"
        );
        let result = run_accept_cmd(&command, Some(9), fixture.workspace(), "loop-test");
        assert!(!result.passed, "{stream}: {}", result.summary);
        assert!(
            result.summary.contains("REJECTED EVIDENCE"),
            "{}",
            result.summary
        );
        assert!(result.receipt.is_some());
    }
}

#[test]
fn run_accept_cmd_zero_threshold_rejects_invalid_reward_evidence() {
    let _env = crate::tests::env_lock();
    let _threshold = crate::tests::TestEnvGuard::set("ANGEL_LOOP_VERIFY_THRESHOLD", "0");
    let fixture = AcceptanceFixture::new("invalid-zero-threshold");
    for command in [
        "/usr/bin/printf 'test result: ok. 9 passed; 0 failed; 0 ignored;\\n'; exit 17",
        "/usr/bin/printf 'test result: ok. 9 passed; 0 failed; -1 ignored;\\n'",
    ] {
        let result = run_accept_cmd(command, Some(9), fixture.workspace(), "loop-test");
        assert!(!result.passed, "{}", result.summary);
        assert!(
            result.summary.contains("REJECTED EVIDENCE"),
            "{}",
            result.summary
        );
        assert!(!result.detail.is_empty());
        assert!(result.receipt.is_some());
    }
}

#[test]
fn run_accept_cmd_zero_threshold_preserves_valid_green_and_partial_rewards() {
    let _env = crate::tests::env_lock();
    let _threshold = crate::tests::TestEnvGuard::set("ANGEL_LOOP_VERIFY_THRESHOLD", "0");
    let fixture = AcceptanceFixture::new("valid-zero-threshold");
    for (command, baseline, reward) in [
        (
            "/usr/bin/printf 'test result: ok. 9 passed; 0 failed; 0 ignored;\\n'",
            9,
            "1.00",
        ),
        (
            "/usr/bin/printf 'test result: FAILED. 3 passed; 1 failed; 0 ignored;\\n'",
            3,
            "0.75",
        ),
    ] {
        let result = run_accept_cmd(command, Some(baseline), fixture.workspace(), "loop-test");
        assert!(result.passed, "{}", result.summary);
        assert!(result.summary.contains(&format!("RLVR reward {reward}")));
        assert!(result.detail.is_empty());
        assert!(result.receipt.is_some());
    }
}

#[test]
fn run_accept_cmd_scores_test_output_via_rlvr() {
    let fixture = AcceptanceFixture::new("rlvr");
    let green = run_accept_cmd(
        "echo 'test result: ok. 5 passed; 0 failed; 0 ignored;'",
        None,
        fixture.workspace(),
        "loop-test",
    );
    assert!(
        green.passed,
        "all-green RLVR reward is a pass: {}",
        green.summary
    );
    assert!(green.summary.contains("RLVR reward"));

    let red = run_accept_cmd(
        "echo 'test result: FAILED. 3 passed; 2 failed; 0 ignored;'",
        None,
        fixture.workspace(),
        "loop-test",
    );
    assert!(!red.passed, "partial reward is not a pass: {}", red.summary);

    let forged_green = run_accept_cmd(
        "echo 'test result: ok. 5 passed; 0 failed; 0 ignored;'; exit 1",
        None,
        fixture.workspace(),
        "loop-test",
    );
    assert!(
        !forged_green.passed,
        "green-looking output from a failing verifier is rejected: {}",
        forged_green.summary
    );

    let empty = run_accept_cmd(
        "echo 'test result: ok. 0 passed; 0 failed; 0 ignored;'",
        None,
        fixture.workspace(),
        "loop-test",
    );
    assert!(
        !empty.passed,
        "zero-test green is rejected: {}",
        empty.summary
    );
}

#[test]
fn run_accept_cmd_rejects_count_regression() {
    let fixture = AcceptanceFixture::new("count-regression");
    let regressed = run_accept_cmd(
        "echo 'test result: ok. 3 passed; 0 failed; 0 ignored;'",
        Some(5),
        fixture.workspace(),
        "loop-test",
    );
    assert!(
        !regressed.passed,
        "pass-count regression is rejected: {}",
        regressed.summary
    );
    assert!(regressed.summary.contains("REJECTED"));
    let ok = run_accept_cmd(
        "echo 'test result: ok. 5 passed; 0 failed; 0 ignored;'",
        Some(5),
        fixture.workspace(),
        "loop-test",
    );
    assert!(ok.passed, "no regression → pass: {}", ok.summary);
}

#[test]
fn count_passed_parses_summary_in_dir() {
    let _lock = crate::tests::env_lock();
    assert_eq!(
        count_passed_in(
            "echo 'test result: ok. 7 passed; 0 failed; 0 ignored;'",
            Path::new(".")
        ),
        7
    );
    assert_eq!(count_passed_in("echo 'no tests here'", Path::new(".")), 0);
    assert_eq!(
        count_passed_in(
            "[ -e Cargo.toml ] && echo 'test result: ok. 1 passed; 0 failed;'",
            Path::new(env!("CARGO_MANIFEST_DIR"))
        ),
        1
    );
}

#[test]
fn count_passed_does_not_pin_a_partial_green_prefix_as_the_baseline() {
    let _lock = crate::tests::env_lock();
    for stream in [1, 2] {
        let command = format!(
            "python3 -c 'import os; os.write(1, b\"test result: ok. 7 passed; 0 failed;\\n\"); os.write({stream}, b\"x\" * (1024 * 1024 + 1))'"
        );
        assert_eq!(
            count_passed_in(&command, Path::new(".")),
            0,
            "stream {stream}"
        );
    }
    assert_eq!(
        count_passed_in(
            "printf 'test result: FAILED. 7 passed; 2 failed;\\n'; exit 1",
            Path::new(".")
        ),
        7
    );
}

#[cfg(target_os = "linux")]
#[test]
fn count_passed_drains_noisy_stderr_before_the_summary() {
    let _lock = crate::tests::env_lock();
    assert_eq!(
        count_passed_in(
            "i=0; while [ \"$i\" -lt 8000 ]; do printf 'noise-%05d-xxxxxxxxxxxxxxxxxxxxxxxx\\n' \"$i\" >&2; i=$((i + 1)); done; printf 'test result: ok. 9 passed; 0 failed; 0 ignored;\\n'",
            Path::new("."),
        ),
        9
    );
}

#[cfg(target_os = "linux")]
#[test]
fn count_passed_timeout_returns_zero_instead_of_sticking_baselining() {
    let _lock = crate::tests::env_lock();
    let _yolo = crate::tests::TestEnvGuard::set("ANGEL_YOLO", "0");
    let _timeout = crate::tests::TestEnvGuard::set("ANGEL_TOOL_TIMEOUT", "1");
    let started = Instant::now();
    assert_eq!(count_passed_in("sleep 30", Path::new(".")), 0);
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "a timed-out baseline must return control to the loop"
    );
}

#[test]
fn steer_notes_persist_and_default() {
    let mut st = LoopState::configured_from_env();
    st.steer_notes.push("focus the parser".to_string());
    st.status = LoopStatus::Running;
    let json = serde_json::to_string(&st).unwrap();
    let back: LoopState = serde_json::from_str(&json).unwrap();
    assert_eq!(back.steer_notes, vec!["focus the parser".to_string()]);

    let v = serde_json::to_value(LoopState::default()).unwrap();
    assert!(
        v.get("steer_notes").is_none(),
        "empty notes are skipped on disk"
    );
    let legacy: LoopState = serde_json::from_value(v).unwrap();
    assert!(legacy.steer_notes.is_empty());
}

#[test]
fn acceptance_red_memo_is_backward_compatible() {
    let value = serde_json::to_value(LoopState::default()).unwrap();
    assert!(
        value.get("last_failed_acceptance").is_none(),
        "empty memo stays absent from the persisted schema"
    );
    let legacy: LoopState = serde_json::from_value(value).unwrap();
    assert!(legacy.last_failed_acceptance.is_none());
    assert!(legacy.pending_acceptance.is_none());
}

#[test]
fn deli_flag_persists_and_loads() {
    let mut st = LoopState::configured_from_env();
    st.deli = true;
    st.status = LoopStatus::Running;
    let json = serde_json::to_string(&st).unwrap();
    let back: LoopState = serde_json::from_str(&json).unwrap();
    assert!(back.deli);
}

#[test]
fn self_run_fields_persist_and_default() {
    let mut st = LoopState::configured_from_env();
    st.self_edit = true;
    st.self_branch = Some("angel/self-42".to_string());
    st.self_root = Some(PathBuf::from("/repo/cockpit"));
    st.self_prev_workspace = Some(PathBuf::from("/home/user/project"));
    st.status = LoopStatus::Running;
    let json = serde_json::to_string(&st).unwrap();
    let back: LoopState = serde_json::from_str(&json).unwrap();
    assert!(back.self_edit);
    assert_eq!(back.self_branch.as_deref(), Some("angel/self-42"));
    assert_eq!(back.self_root.as_deref(), Some(Path::new("/repo/cockpit")));
    assert_eq!(
        back.self_prev_workspace.as_deref(),
        Some(Path::new("/home/user/project"))
    );
    let mut v = serde_json::to_value(LoopState::default()).unwrap();
    let obj = v.as_object_mut().unwrap();
    obj.remove("self_edit");
    assert!(obj.get("self_branch").is_none(), "None options are skipped");
    let legacy: LoopState = serde_json::from_value(v).unwrap();
    assert!(!legacy.self_edit);
    assert!(legacy.self_branch.is_none());
}

#[test]
fn linked_worktree_state_survives_recreated_link_path() {
    let _guard = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!("angel-loop-worktree-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let main = root.join("main");
    let linked = root.join("linked");
    std::fs::create_dir_all(&main).unwrap();
    let git = |cwd: &Path, args: &[&str]| {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(cwd)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    git(&main, &["init", "-q"]);
    git(&main, &["config", "user.email", "angel@example.invalid"]);
    git(&main, &["config", "user.name", "Angel Test"]);
    std::fs::write(main.join("seed"), "one").unwrap();
    git(&main, &["add", "seed"]);
    git(&main, &["commit", "-q", "-m", "seed"]);
    git(&main, &["worktree", "add", "-q", linked.to_str().unwrap()]);

    let loop_file = root.join("loop.json");
    let prior = std::env::var_os("ANGEL_LOOP_FILE");
    unsafe { std::env::set_var("ANGEL_LOOP_FILE", &loop_file) };
    let mut state = LoopState {
        workspace: Some(linked.clone()),
        status: LoopStatus::Paused,
        ..LoopState::default()
    };
    state.steer_notes.push("retain identity".into());
    save(&state);
    assert!(
        load_for(&main).is_some(),
        "linked and main paths share a repository identity"
    );

    git(
        &main,
        &["worktree", "remove", "--force", linked.to_str().unwrap()],
    );
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(linked.join("unrelated"), "replacement path").unwrap();
    let loaded = load_for(&main).expect("stored canonical identity survives path recreation");
    assert_eq!(loaded.steer_notes, vec!["retain identity"]);

    match prior {
        Some(value) => unsafe { std::env::set_var("ANGEL_LOOP_FILE", value) },
        None => unsafe { std::env::remove_var("ANGEL_LOOP_FILE") },
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(feature = "delve")]
#[test]
fn adventure_quest_walks_the_regions_end_to_end() {
    let mut app = crate::seed_preview_app();
    assert_eq!(
        app.realm.world.quest().region(),
        crate::delve::world_viz::Region::CastleTown
    );

    app.loop_ctl = LoopState {
        status: LoopStatus::Running,
        task: "optimize the kernel benchmark and submit".into(),
        podrace: true,
        pivot: 1,
        ..Default::default()
    };
    app.adventure_mirror_drain();
    assert_eq!(
        app.realm.world.quest().region(),
        crate::delve::world_viz::Region::TheMines
    );

    for n in 1..=3 {
        app.loop_harvest(format!("DIRECTION: drift {n}"));
    }
    app.adventure_mirror_drain();
    assert_eq!(
        app.realm.world.quest().region(),
        crate::delve::world_viz::Region::Swamp
    );

    app.loop_harvest_with_tools(
        "DIRECTION: tuned the pipeline — improved latency".into(),
        ToolStripSnapshot {
            calls: 1,
            verified_outcome_actions: vec!["measured:shell:./bench.sh --a:result=1".into()],
            ..Default::default()
        },
    );
    app.adventure_mirror_drain();
    assert_eq!(
        app.realm.world.quest().region(),
        crate::delve::world_viz::Region::TheMines
    );
    assert_eq!(app.realm.world.quest().treasures(), 0);

    app.loop_harvest_with_tools(
        "DIRECTION: submit the best candidate".into(),
        ToolStripSnapshot {
            calls: 1,
            verified_outcome_actions: vec!["submitted:shell:board submit cand:result=2".into()],
            ..Default::default()
        },
    );
    app.adventure_mirror_drain();
    assert_eq!(
        app.realm.world.quest().region(),
        crate::delve::world_viz::Region::DragonKeep
    );

    app.loop_finish(LoopStatus::Done, "findings goal met");
    app.adventure_mirror_drain();
    assert_eq!(
        app.realm.world.quest().region(),
        crate::delve::world_viz::Region::Homecoming
    );
    for _ in 0..120 {
        app.realm.world.tick();
    }
    assert_eq!(
        app.realm.world.quest().region(),
        crate::delve::world_viz::Region::CastleTown
    );
}

fn research_fixture(tag: &str, test: impl FnOnce(&Path)) {
    let _lock = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-research-{tag}-{}-{}",
        std::process::id(),
        now_ms()
    ));
    std::fs::create_dir(&root).unwrap();
    let _file = crate::tests::TestEnvGuard::set(
        "ANGEL_LOOP_FILE",
        root.join("loop.json").to_str().unwrap(),
    );
    let _mirror = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_STATE_DIR");
    test(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_project_brief_rides_the_system_message() {
    research_fixture("brief-system", |root| {
        let mut app = crate::seed_preview_app();
        app.loop_ctl = LoopState {
            status: LoopStatus::Running,
            task: "speed up the kernel".into(),
            workspace: Some(root.to_path_buf()),
            brief: Some("machine:\n- GPU 0: Test GPU, 24576 MiB".into()),
            brief_ms: now_ms(),
            ..Default::default()
        };
        let convo = app.loop_iteration_convo();
        let system = convo[0].content.to_string();
        assert!(system.contains("⠻⠋ just now"), "{system}");
        assert!(system.contains("- GPU 0: Test GPU, 24576 MiB"), "{system}");
        let user = convo[1].content.to_string();
        assert!(
            !user.contains("GPU 0"),
            "the brief is not repeated in the task"
        );
    });
}

#[test]
fn findings_carry_when_they_were_found() {
    research_fixture("stamps", |root| {
        let mut app = crate::seed_preview_app();
        app.loop_ctl = LoopState {
            status: LoopStatus::Running,
            task: "speed up the kernel".into(),
            workspace: Some(root.to_path_buf()),
            findings: vec!["legacy finding".into(), "fresh finding".into()],
            finding_stamps: vec![
                FindingStamp::default(),
                FindingStamp {
                    at_ms: now_ms(),
                    iteration: 2,
                },
            ],
            ..Default::default()
        };
        let prompt = app
            .loop_iteration_convo()
            .pop()
            .unwrap()
            .content
            .to_string();
        assert!(prompt.contains("1. legacy finding\n"), "{prompt}");
        assert!(
            prompt.contains("2. fresh finding (iteration 2, just now)"),
            "{prompt}"
        );
    });
}

#[test]
fn admitted_findings_are_stamped_index_aligned() {
    let mut st = LoopState {
        findings: vec!["old".into()],
        ..Default::default()
    };
    st.seen.insert(normalize("old"));
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let cited = format!(
        "DIRECTION: read the manifest\nFINDINGS:\n- the crate has a manifest [evidence: file:{}:1]",
        manifest.display()
    );
    let tools = ToolStripSnapshot {
        calls: 1,
        ..Default::default()
    };
    evidence::apply_reply_with_tools(&mut st, &cited, &tools);
    assert_eq!(st.findings.len(), 2, "{:?}", st.findings);
    assert_eq!(st.finding_stamps.len(), 2);
    assert_eq!(
        st.finding_stamps[0],
        FindingStamp::default(),
        "legacy row unstamped"
    );
    assert_eq!(st.finding_stamps[1].iteration, 1);
    assert!(st.finding_stamps[1].at_ms > 0);
}

#[test]
fn measurements_come_back_with_their_results() {
    research_fixture("ledger", |root| {
        let mut app = crate::seed_preview_app();
        app.loop_ctl = LoopState {
            status: LoopStatus::Running,
            task: "speed up the kernel".into(),
            workspace: Some(root.to_path_buf()),
            podrace: true,
            ..Default::default()
        };
        app.terminal_focused = false;
        let receipt = "measured:shell:./benchmark.sh pinning:result=ab12".to_string();
        app.loop_harvest_with_tools(
            "DIRECTION: measure the baseline".into(),
            ToolStripSnapshot {
                calls: 1,
                verified_outcome_actions: vec![receipt.clone()],
                measurement_results: vec![crate::ui::toolstrip::MeasurementResult {
                    receipt,
                    excerpt: "verified 812 hits | score 1.5e9 candidates/s".into(),
                    elapsed_ms: Some(3_400),
                }],
                ..Default::default()
            },
        );
        assert_eq!(app.loop_ctl.measured_candidates, 1);
        let row = &app.loop_ctl.measured_candidates_log[0];
        assert_eq!(
            row.result.as_deref(),
            Some("verified 812 hits | score 1.5e9 candidates/s")
        );
        let prompt = app
            .loop_iteration_convo()
            .pop()
            .unwrap()
            .content
            .to_string();
        assert!(prompt.contains("⠪⠃"), "{prompt}");
        assert!(
            prompt.contains(
                "- iteration 1, just now: measured `shell:./benchmark.sh pinning`, took 3s → \
                 verified 812 hits | score 1.5e9 candidates/s"
            ),
            "{prompt}"
        );
        app.loop_harvest_with_tools(
            "DIRECTION: look again".into(),
            ToolStripSnapshot {
                calls: 1,
                verified_outcome_actions: vec![
                    "measured:shell:./benchmark.sh pinning:result=ab12".into(),
                ],
                ..Default::default()
            },
        );
        assert_eq!(app.loop_ctl.measured_candidates_log.len(), 1);
    });
}

#[test]
fn the_first_iteration_waits_for_its_brief_and_refreshes_never_wait() {
    research_fixture("brief-gather", |root| {
        let _on = crate::tests::TestEnvGuard::set("ANGEL_LOOP_BRIEF", "1");
        std::fs::write(root.join("NOTES.md"), "# notes\n").unwrap();
        let mut app = crate::seed_preview_app();
        app.loop_ctl = LoopState {
            id: "brief-run".into(),
            status: LoopStatus::Running,
            task: "speed up the kernel".into(),
            workspace: Some(root.to_path_buf()),
            ..Default::default()
        };
        assert!(
            !app.loop_brief_ready(),
            "the first iteration holds for the brief"
        );
        let deadline = Instant::now() + Duration::from_secs(brief::BRIEF_WAIT_SECS + 5);
        while !app.loop_brief_ready() {
            assert!(Instant::now() < deadline, "released within the wait bound");
            std::thread::sleep(Duration::from_millis(50));
        }
        let text = app.loop_ctl.brief.clone().expect("brief gathered");
        assert!(text.contains("⠘⠛⠁\n"), "{text}");
        assert!(text.contains("NOTES.md (8 B, just now)"), "{text}");
        app.loop_ctl.brief_ms = 1;
        assert!(app.loop_brief_ready());
        assert!(app.loop_brief_job.is_some());
    });
}

#[test]
fn a_steer_is_answered_once_then_rides_as_standing_guidance() {
    research_fixture("steer-once", |root| {
        let mut app = crate::seed_preview_app();
        app.loop_ctl = LoopState {
            status: LoopStatus::Running,
            task: "speed up the kernel".into(),
            workspace: Some(root.to_path_buf()),
            steer_notes: vec!["get a submission in and wrap up".into()],
            ..Default::default()
        };
        let prompt = app
            .loop_iteration_convo()
            .pop()
            .unwrap()
            .content
            .to_string();
        assert!(prompt.contains("⠪⠙"), "{prompt}");
        assert!(!prompt.contains("⠪⠉"), "{prompt}");
        app.terminal_focused = false;
        app.loop_harvest_with_tools(
            "Submitted; the slot is validating.".into(),
            ToolStripSnapshot {
                calls: 20,
                ..Default::default()
            },
        );
        assert_eq!(app.loop_ctl.steer_answered, 1);
        let prompt = app
            .loop_iteration_convo()
            .pop()
            .unwrap()
            .content
            .to_string();
        assert!(
            prompt.contains("⠪⠉\n- get a submission in and wrap up"),
            "{prompt}"
        );
        assert!(!prompt.contains("⠪⠙"), "{prompt}");
        app.loop_ctl.status = LoopStatus::Running;
        app.loop_note_steer("now look at the leader");
        let prompt = app
            .loop_iteration_convo()
            .pop()
            .unwrap()
            .content
            .to_string();
        assert!(prompt.contains("⠪⠙\n- now look at the leader"), "{prompt}");
        assert!(prompt.contains("⠪⠉\n- get a submission in"), "{prompt}");
    });
}

#[test]
fn an_idle_iteration_waits_and_a_steer_wakes_it() {
    research_fixture("idle-wait", |root| {
        let mut app = crate::seed_preview_app();
        app.loop_ctl = LoopState {
            status: LoopStatus::Running,
            task: "speed up the kernel".into(),
            workspace: Some(root.to_path_buf()),
            stall_stop: 99,
            ..Default::default()
        };
        app.terminal_focused = false;
        let before = Instant::now();
        app.loop_harvest_with_tools(
            "Yes. The slot is still validating.".into(),
            ToolStripSnapshot {
                calls: 5,
                ..Default::default()
            },
        );
        let wake = app.loop_ctl.wake_at.expect("scheduled");
        assert!(
            wake >= before + Duration::from_secs(LOOP_IDLE_WAIT_SECS),
            "idle iterations wait"
        );
        app.loop_note_steer("the result is in, go");
        assert!(app.loop_ctl.wake_at.unwrap() <= Instant::now());
        app.loop_ctl.status = LoopStatus::Running;
        app.loop_harvest_with_tools(
            "DIRECTION: measure the fold".into(),
            ToolStripSnapshot {
                calls: 40,
                ..Default::default()
            },
        );
        assert!(app.loop_ctl.wake_at.unwrap() <= Instant::now() + Duration::from_secs(1));
    });
}

#[test]
fn a_message_typed_while_a_podrace_loop_waits_steers_the_loop() {
    research_fixture("typed-while-waiting", |root| {
        let mut app = crate::seed_preview_app();
        app.loop_ctl = LoopState {
            status: LoopStatus::Running,
            task: "speed up the kernel".into(),
            workspace: Some(root.to_path_buf()),
            podrace: true,
            stall_stop: 99,
            ..Default::default()
        };
        app.terminal_focused = false;
        app.loop_ctl.wake_at = Some(Instant::now() + Duration::from_secs(LOOP_IDLE_WAIT_SECS));
        assert!(app.loop_waiting_for_next_iteration());

        app.input = "the result is in, go".to_string();
        app.submit();
        assert!(app.thinking.is_none(), "no side conversation is started");
        assert_eq!(
            app.loop_ctl.steer_notes,
            vec!["the result is in, go".to_string()],
            "the message is the loop's guidance"
        );
        assert!(
            app.loop_ctl.wake_at.unwrap() <= Instant::now(),
            "a loop sitting out its idle wait is woken"
        );
        assert!(app.input.is_empty());

        app.loop_ctl.wake_at = Some(Instant::now() + Duration::from_secs(LOOP_IDLE_WAIT_SECS));
        app.input = "the result is in, go".to_string();
        app.submit();
        assert_eq!(app.loop_ctl.steer_notes.len(), 1);
        assert!(app.loop_ctl.wake_at.unwrap() <= Instant::now());
        assert!(app.thinking.is_none());

        app.loop_ctl.awaiting_turn = true;
        assert!(!app.loop_waiting_for_next_iteration());
        app.loop_ctl.awaiting_turn = false;
        app.loop_ctl.podrace = false;
        assert!(!app.loop_waiting_for_next_iteration());
        app.loop_ctl.podrace = true;
        app.loop_ctl.status = LoopStatus::Paused;
        assert!(!app.loop_waiting_for_next_iteration());
    });
}

#[test]
fn a_resumed_loop_keeps_its_identity_and_the_conversation_it_carried() {
    use crate::agent::club::ChatMsg;
    research_fixture("resume-carry", |root| {
        let _mode = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_CARRY");
        let _limit = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_CARRY_TOKENS");
        let mut app = crate::seed_preview_app();
        app.loop_ctl = LoopState {
            id: "loop-resume".into(),
            status: LoopStatus::Paused,
            task: "speed up the kernel".into(),
            workspace: Some(root.to_path_buf()),
            podrace: true,
            stall_stop: 99,
            ..Default::default()
        };
        app.terminal_focused = false;
        crate::drive::loop_carry::keep(
            "loop-resume",
            true,
            vec![
                ChatMsg::system("first system"),
                ChatMsg::user("iteration one"),
                ChatMsg::assistant("profiled the kernel and cut 5%"),
            ],
        );

        assert_eq!(app.loop_command(Some("resume".into())), "loop resumed");
        assert_eq!(
            app.loop_ctl.id, "loop-resume",
            "a resumed loop is the same loop"
        );
        assert_eq!(app.loop_ctl.status, LoopStatus::Running);
        assert!(
            app.loop_ctl.wake_at.unwrap() <= Instant::now(),
            "its next iteration is due at once"
        );

        let fresh: std::sync::Arc<[ChatMsg]> = std::sync::Arc::from(vec![
            ChatMsg::system("fresh system"),
            ChatMsg::user("iteration two state"),
        ]);
        let next = crate::drive::loop_carry::next_conversation(Some(&app.loop_ctl.id), fresh);
        assert_eq!(
            next.len(),
            4,
            "the kept conversation, then the loop's update"
        );
        assert_eq!(&*next[0].content, "first system");
        assert!(next[3].content.ends_with("iteration two state"));
        crate::drive::loop_carry::clear();
    });
}

#[test]
fn an_operator_wrap_up_lets_the_loop_end_without_an_acceptance_command() {
    research_fixture("wrap-up", |root| {
        let running = || LoopState {
            status: LoopStatus::Running,
            task: "put wins on the board".into(),
            workspace: Some(root.to_path_buf()),
            ..Default::default()
        };
        let mut app = crate::seed_preview_app();
        app.loop_ctl = running();
        app.terminal_focused = false;
        app.loop_harvest("All done.\nLOOP_DONE".into());
        assert_eq!(app.loop_ctl.status, LoopStatus::Running);
        let mut app = crate::seed_preview_app();
        app.loop_ctl = running();
        app.loop_ctl.steer_notes = vec![
            "you can rent a cheap rig on vast for a little while so you dont have conflict".into(),
        ];
        app.terminal_focused = false;
        app.loop_harvest("Stopped after the one verifier as requested.\nLOOP_DONE".into());
        assert_eq!(app.loop_ctl.status, LoopStatus::Running);
        let mut app = crate::seed_preview_app();
        app.loop_ctl = running();
        app.loop_ctl.steer_notes = vec!["ok get a submission in and wrap up please".into()];
        app.terminal_focused = false;
        let prompt = app
            .loop_iteration_convo()
            .pop()
            .unwrap()
            .content
            .to_string();
        assert!(prompt.contains("⠳⠓"), "{prompt}");
        app.loop_harvest("Submitted; wrapping up.\nLOOP_DONE".into());
        assert_eq!(app.loop_ctl.status, LoopStatus::Stopped);
        assert!(
            app.messages
                .iter()
                .any(|m| m.text.contains("wrapped up at the operator's request"))
        );
    });
}

#[test]
fn heartbeat_keeps_loop_state_live_during_a_long_iteration() {
    let _lock = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!("angel-l00-heartbeat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let _file = crate::tests::TestEnvGuard::set(
        "ANGEL_LOOP_FILE",
        root.join("loop.json").to_str().unwrap(),
    );
    let _mirror = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_STATE_DIR");
    let mut app = crate::seed_preview_app();
    app.loop_ctl = LoopState {
        status: LoopStatus::Running,
        task: "improve".into(),
        workspace: Some(root.clone()),
        awaiting_turn: true,
        tool_calls_total: 7,
        updated_ms: now_ms().saturating_sub(61_000),
        ..Default::default()
    };
    app.tool_strip.call_event(
        crate::agent::harness::ToolEventId("hb-1".into()),
        "shell",
        "sleep 900",
    );

    app.loop_heartbeat();
    let saved = load().expect("heartbeat persists the loop file");
    assert!(
        now_ms().saturating_sub(saved.updated_ms) < 5_000,
        "heartbeat refreshed updated_ms: {}",
        saved.updated_ms
    );
    assert_eq!(saved.tool_calls_total, 8);
    assert_eq!(app.loop_ctl.tool_calls_total, 7);

    app.loop_heartbeat();
    assert_eq!(load().unwrap().updated_ms, saved.updated_ms);

    app.loop_ctl.awaiting_turn = false;
    app.loop_ctl.updated_ms = now_ms().saturating_sub(120_000);
    app.loop_heartbeat();
    assert_eq!(load().unwrap().updated_ms, saved.updated_ms);

    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn provider_spend_replaces_the_iteration_estimates() {
    let mut st = LoopState {
        tokens_spent: 4_000,
        tokens: LoopTokenSplit {
            paid_input: 4_000,
            total: 4_000,
            ..Default::default()
        },
        iteration_input_estimate: 4_000,
        ..Default::default()
    };
    st.settle_turn_spend(9_000_000, 8_000_000, 60_000);
    let settled = LoopTokenSplit {
        paid_input: 1_000_000,
        cached_input: 8_000_000,
        output: 60_000,
        total: 9_060_000,
    };
    assert_eq!(st.tokens, settled);
    assert_eq!(st.tokens_spent, 9_060_000);
    evidence::apply_reply_with_tools(
        &mut st,
        "DIRECTION: carrier loader\nFINDING: a correct loader is a wash",
        &ToolStripSnapshot::default(),
    );
    assert_eq!(st.tokens, settled);
    assert_eq!(st.tokens_spent, 9_060_000);

    let mut separate = LoopState::default();
    separate.settle_turn_spend(2_000, 50_000, 500);
    assert_eq!(
        separate.tokens,
        LoopTokenSplit {
            paid_input: 2_000,
            cached_input: 50_000,
            output: 500,
            total: 52_500,
        }
    );

    let mut unreported = LoopState::default();
    evidence::apply_reply_with_tools(
        &mut unreported,
        "no provider usage",
        &ToolStripSnapshot::default(),
    );
    assert!(unreported.tokens.output > 0 && unreported.tokens_spent > 0);
}

#[test]
fn an_unknown_cartridge_is_named_at_loop_start() {
    let _guard = crate::tests::env_lock();
    let tmp = std::env::temp_dir().join(format!("angel_loop_pkg_{}.json", std::process::id()));
    let _file = crate::tests::TestEnvGuard::set("ANGEL_LOOP_FILE", tmp.to_str().unwrap());
    let _pkg = crate::tests::TestEnvGuard::set("ANGEL_CARTRIDGE", "no-such-family");
    let mut app = crate::seed_preview_app();
    let started = app.loop_start_immediate("probe the package".into(), 0, false, false);
    assert!(
        started.contains("unknown cartridge `no-such-family`; using `board`"),
        "{started}"
    );
    app.loop_command(Some("stop".into()));
    let _ = std::fs::remove_file(tmp);
}

#[test]
fn each_harvest_records_the_direction_its_verdict_observes() {
    let _guard = crate::tests::env_lock();
    let tmp = std::env::temp_dir().join(format!("angel_loop_dir_{}.json", std::process::id()));
    let _file = crate::tests::TestEnvGuard::set("ANGEL_LOOP_FILE", tmp.to_str().unwrap());
    let mut app = crate::seed_preview_app();
    app.loop_ctl.status = LoopStatus::Running;
    app.loop_ctl.accept_cmd = None;
    app.loop_harvest("DIRECTION: cache the parsed manifest".into());
    assert_eq!(
        app.loop_ctl.iteration_direction.as_deref(),
        Some("cache the parsed manifest")
    );
    app.loop_harvest("DIRECTION: cache the parsed manifest".into());
    assert_eq!(
        app.loop_ctl.iteration_direction.as_deref(),
        Some("cache the parsed manifest")
    );
    assert_eq!(app.loop_ctl.directions_tried.len(), 1);
    app.loop_harvest("FINDING: nothing new".into());
    assert!(app.loop_ctl.iteration_direction.is_none());
    let _ = std::fs::remove_file(tmp);
}

#[test]
fn stop_and_pause_report_checkpoint_publication_failures() {
    let _lock = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-loop-checkpoint-failure-{}",
        std::process::id()
    ));
    let workspace = root.join("workspace");
    std::fs::create_dir_all(&workspace).unwrap();

    let stop_parent = root.join("blocked-stop-parent");
    std::fs::write(&stop_parent, "not a directory").unwrap();
    let stop_file = stop_parent.join("loop.json");
    let _stop_path =
        crate::tests::TestEnvGuard::set("ANGEL_LOOP_FILE", stop_file.to_str().unwrap());
    let mut stop_app = crate::seed_preview_app();
    stop_app.loop_ctl = LoopState {
        status: LoopStatus::Running,
        task: "stop fixture".into(),
        workspace: Some(workspace.clone()),
        ..Default::default()
    };
    let stop_message = stop_app.loop_command(Some("stop".into()));
    assert!(stop_message.contains("checkpoint failed"), "{stop_message}");
    assert_eq!(stop_app.loop_ctl.status, LoopStatus::Stopped);
    drop(_stop_path);

    let pause_parent = root.join("blocked-pause-parent");
    std::fs::write(&pause_parent, "not a directory").unwrap();
    let pause_file = pause_parent.join("loop.json");
    let _pause_path =
        crate::tests::TestEnvGuard::set("ANGEL_LOOP_FILE", pause_file.to_str().unwrap());
    let mut pause_app = crate::seed_preview_app();
    pause_app.loop_ctl = LoopState {
        status: LoopStatus::Running,
        task: "pause fixture".into(),
        workspace: Some(workspace),
        ..Default::default()
    };
    let pause_message = pause_app.loop_command(Some("pause".into()));
    assert!(
        pause_message.contains("checkpoint failed"),
        "{pause_message}"
    );
    assert_eq!(pause_app.loop_ctl.status, LoopStatus::Paused);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn truncated_loop_checkpoint_is_an_error_not_absent() {
    let _lock = crate::tests::env_lock();
    let dir = std::env::temp_dir().join(format!("angel-loop-trunc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("loop.json");
    let truncated = br#"{"status":"Paused","task":"keep this""#;
    std::fs::write(&path, truncated).unwrap();
    let _file = crate::tests::TestEnvGuard::set("ANGEL_LOOP_FILE", path.to_str().unwrap());
    let error = load_for_session(Path::new("/tmp/angel-loop-trunc-ws"), "session").unwrap_err();
    let aside = sole_corrupt_aside(&dir, "loop.json");
    assert!(error.contains("unreadable"), "{error}");
    assert!(error.contains("set aside at"), "{error}");
    assert!(
        error.contains(&aside.display().to_string()),
        "{error} missing {}",
        aside.display()
    );
    assert!(
        !error.contains("does not belong"),
        "a parse failure must not be reported as a project mismatch: {error}"
    );
    assert!(
        !path.exists(),
        "the corrupt file must not keep wedging the checkpoint path"
    );
    assert_eq!(std::fs::read(&aside).unwrap(), truncated);
    let startup = format!("saved loop checkpoint unreadable: {error}");
    assert!(startup.contains(&aside.display().to_string()), "{startup}");
    assert!(
        load_for_session(Path::new("/tmp/angel-loop-trunc-ws"), "session")
            .unwrap()
            .is_none(),
        "a second load carries on as if no checkpoint exists"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn malformed_loop_checkpoint_is_not_another_project() {
    let _lock = crate::tests::env_lock();
    let dir = std::env::temp_dir().join(format!("angel-loop-bad-json-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("loop.json");
    let raw = b"{not json";
    std::fs::write(&path, raw).unwrap();
    let _file = crate::tests::TestEnvGuard::set("ANGEL_LOOP_FILE", path.to_str().unwrap());
    let mut state = LoopState::default();
    state.status = LoopStatus::Paused;
    state.workspace = Some(dir.clone());
    state.task = "do not clobber".into();
    let notice = save_checkpoint(&state)
        .unwrap()
        .expect("corrupt checkpoint is set aside, then the new state is saved");
    assert!(notice.contains("set aside at"), "{notice}");
    assert!(
        !notice.contains("does not belong"),
        "a parse failure must not be reported as a project mismatch: {notice}"
    );
    let aside = sole_corrupt_aside(&dir, "loop.json");
    assert!(notice.contains(&aside.display().to_string()), "{notice}");
    assert_eq!(std::fs::read(&aside).unwrap(), raw);
    assert_ne!(std::fs::read(&path).unwrap(), raw);
    let loaded = load_for_session(&dir, "session")
        .unwrap()
        .expect("the replacement checkpoint loads");
    assert_eq!(loaded.task, "do not clobber");
    let cleared = clear_file_for(Some(&dir), Some("session")).unwrap();
    assert!(cleared.is_none(), "{cleared:?}");
    assert_eq!(
        std::fs::read(&aside).unwrap(),
        raw,
        "clearing the replacement must not delete the set-aside bytes"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn non_utf8_loop_checkpoint_is_an_error_not_absent() {
    let _lock = crate::tests::env_lock();
    let dir = std::env::temp_dir().join(format!("angel-loop-utf8-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("loop.json");
    let raw = [0xff, 0xfe, b'{', b'"'];
    std::fs::write(&path, raw).unwrap();
    let _file = crate::tests::TestEnvGuard::set("ANGEL_LOOP_FILE", path.to_str().unwrap());
    let error = load_for_session(Path::new("/tmp/angel-loop-utf8-ws"), "session").unwrap_err();
    let aside = sole_corrupt_aside(&dir, "loop.json");
    assert!(error.contains("set aside at"), "{error}");
    assert!(error.contains(&aside.display().to_string()), "{error}");
    assert!(!error.contains("truncated or malformed"), "{error}");
    assert!(!path.exists());
    assert_eq!(std::fs::read(&aside).unwrap(), raw);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn missing_loop_checkpoint_stays_absent() {
    let _lock = crate::tests::env_lock();
    let path = std::env::temp_dir().join(format!("angel-loop-missing-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let _file = crate::tests::TestEnvGuard::set("ANGEL_LOOP_FILE", path.to_str().unwrap());
    assert!(
        load_for_session(Path::new("/tmp/angel-loop-missing-ws"), "session")
            .unwrap()
            .is_none()
    );
}

#[test]
fn resume_on_corrupt_checkpoint_reports_set_aside_path() {
    let _lock = crate::tests::env_lock();
    let dir = std::env::temp_dir().join(format!("angel-loop-resume-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("loop.json");
    let truncated = br#"{"status":"Paused","task":"keep this""#;
    std::fs::write(&path, truncated).unwrap();
    let _file = crate::tests::TestEnvGuard::set("ANGEL_LOOP_FILE", path.to_str().unwrap());
    let mut app = crate::seed_preview_app();
    let message = app.loop_command(Some("resume".into()));
    let aside = sole_corrupt_aside(&dir, "loop.json");
    assert!(message.contains("unreadable"), "{message}");
    assert!(message.contains("set aside at"), "{message}");
    assert!(message.contains(&aside.display().to_string()), "{message}");
    assert!(message.contains("no paused loop to resume"), "{message}");
    assert!(!message.contains("loop resume refused"), "{message}");
    assert!(!path.exists());
    assert_eq!(std::fs::read(&aside).unwrap(), truncated);
    assert_eq!(app.loop_ctl.status, LoopStatus::Idle);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn clear_reports_set_aside_checkpoint() {
    let _lock = crate::tests::env_lock();
    let dir = std::env::temp_dir().join(format!("angel-loop-clear-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("loop.json");
    let raw = b"{not json";
    std::fs::write(&path, raw).unwrap();
    let _file = crate::tests::TestEnvGuard::set("ANGEL_LOOP_FILE", path.to_str().unwrap());
    let mut app = crate::seed_preview_app();
    let message = app.loop_command(Some("clear".into()));
    let aside = sole_corrupt_aside(&dir, "loop.json");
    assert!(message.contains("set aside at"), "{message}");
    assert!(message.contains(&aside.display().to_string()), "{message}");
    assert!(!path.exists());
    assert_eq!(std::fs::read(&aside).unwrap(), raw);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn start_message_reports_set_aside_checkpoint() {
    let _lock = crate::tests::env_lock();
    let dir = std::env::temp_dir().join(format!("angel-loop-start-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("loop.json");
    let raw = b"{not json";
    std::fs::write(&path, raw).unwrap();
    let _file = crate::tests::TestEnvGuard::set("ANGEL_LOOP_FILE", path.to_str().unwrap());
    let mut app = crate::seed_preview_app();
    let message = app.loop_start_immediate("keep going".into(), 30, false, false);
    let aside = sole_corrupt_aside(&dir, "loop.json");
    assert!(message.contains("set aside at"), "{message}");
    assert!(message.contains(&aside.display().to_string()), "{message}");
    assert!(!message.contains("checkpoint failed"), "{message}");
    assert_eq!(std::fs::read(&aside).unwrap(), raw);
    let workspace = app
        .loop_ctl
        .workspace
        .clone()
        .expect("start records a workspace");
    let loaded = load_for_session(&workspace, "session")
        .unwrap()
        .expect("the new checkpoint loads after the corrupt file is set aside");
    assert_eq!(loaded.task, "keep going");
    let _ = app.loop_command(Some("stop".into()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn corrupt_checkpoint_rename_failure_refuses_without_overwrite() {
    let _lock = crate::tests::env_lock();
    let dir = std::env::temp_dir().join(format!("angel-loop-ro-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("loop.json");
    let raw = b"{not json";
    std::fs::write(&path, raw).unwrap();
    let _file = crate::tests::TestEnvGuard::set("ANGEL_LOOP_FILE", path.to_str().unwrap());
    let _mode = DirModeGuard::readonly(&dir);
    let mut state = LoopState::default();
    state.status = LoopStatus::Paused;
    state.workspace = Some(dir.clone());
    state.task = "must not clobber".into();
    let error = save_checkpoint(&state).unwrap_err();
    assert!(error.contains("truncated or malformed"), "{error}");
    assert!(!error.contains("set aside at"), "{error}");
    assert_eq!(std::fs::read(&path).unwrap(), raw);
    assert!(
        corrupt_asides(&dir, "loop.json").is_empty(),
        "a failed rename must leave the corrupt file in place"
    );
    let mut app = crate::seed_preview_app();
    let resume = app.loop_command(Some("resume".into()));
    assert!(resume.contains("loop resume refused"), "{resume}");
    assert!(resume.contains("truncated or malformed"), "{resume}");
    assert!(!resume.contains("set aside at"), "{resume}");
    assert_eq!(std::fs::read(&path).unwrap(), raw);
    let started = app.loop_start_immediate("fresh".into(), 30, false, false);
    assert!(started.contains("checkpoint failed"), "{started}");
    assert!(!started.contains("set aside at"), "{started}");
    assert_eq!(std::fs::read(&path).unwrap(), raw);
    drop(_mode);
    let _ = std::fs::remove_dir_all(dir);
}

fn sole_corrupt_aside(dir: &Path, file_name: &str) -> PathBuf {
    let found = corrupt_asides(dir, file_name);
    assert_eq!(
        found.len(),
        1,
        "expected one set-aside checkpoint, found {found:?}"
    );
    found.into_iter().next().unwrap()
}

fn corrupt_asides(dir: &Path, file_name: &str) -> Vec<PathBuf> {
    let prefix = format!("{file_name}.corrupt-");
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(stamp) = name.strip_prefix(&prefix) else {
            continue;
        };
        assert!(
            !stamp.is_empty() && stamp.chars().all(|c| c.is_ascii_digit()),
            "aside name must be {prefix}<unix_ms>, got {name}"
        );
        found.push(path);
    }
    found
}

struct DirModeGuard {
    path: PathBuf,
    mode: u32,
}

impl DirModeGuard {
    fn readonly(path: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(path).unwrap().permissions().mode();
        let mut perms = std::fs::metadata(path).unwrap().permissions();
        perms.set_mode(0o555);
        std::fs::set_permissions(path, perms).unwrap();
        Self {
            path: path.to_path_buf(),
            mode,
        }
    }
}

impl Drop for DirModeGuard {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(&self.path) {
            let mut perms = meta.permissions();
            perms.set_mode(self.mode);
            let _ = std::fs::set_permissions(&self.path, perms);
        }
    }
}

#[test]
fn plain_loop_in_wrapper_workspace_keeps_explicit_mode_surfaces_nested_diff_and_fires_antispin() {
    let _env = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-loop-nested-antispin-{}-{}",
        std::process::id(),
        now_ms()
    ));
    let repo = root.join("bench-target");
    let solver_dir = repo.join("solvers/gpu-track");
    let mem_dir = solver_dir.join("memory");
    std::fs::create_dir_all(&mem_dir).unwrap();
    std::fs::write(
        repo.join("benchmark.json"),
        r#"{"name":"bench-target","tracks":[{"name":"gpu-track","editablePaths":["solvers/gpu-track"]}]}"#,
    )
    .unwrap();
    std::fs::write(solver_dir.join("solver.cu"), "// baseline\n").unwrap();
    std::fs::write(mem_dir.join("README.md"), "# notes\n").unwrap();

    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&repo)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?} failed");
    };
    git(&["init", "-q"]);
    git(&["config", "user.email", "test@example.com"]);
    git(&["config", "user.name", "Test"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "seed"]);

    let _loop_file = crate::tests::TestEnvGuard::set(
        "ANGEL_LOOP_FILE",
        root.join("loop.json").to_str().unwrap(),
    );
    let mut app = crate::seed_preview_app();
    app.tools = Arc::new(crate::agent::harness::ToolRegistry::with_team(
        root.clone(),
        Vec::new(),
    ));
    let msg = app.loop_start_immediate(
        "do not let anyone beat you on the board".into(),
        0,
        false,
        false,
    );
    assert!(
        !app.loop_ctl.podrace,
        "plain loop must NEVER silently switch modes based on folder or keywords: {msg}"
    );
    assert!(app.loop_ctl.start_rev.is_some());
    assert!(app.loop_ctl.last_candidate_fingerprint.is_some());

    // Simulate 3 iterations of pure notes/scratch churn (no solver.cu edits).
    for i in 1..=3 {
        std::fs::write(mem_dir.join("README.md"), format!("# notes\niter {i}\n")).unwrap();
        std::fs::write(root.join(format!("proof_{i}.cpp")), format!("// {i}\n")).unwrap();
        app.loop_harvest_with_tools(
            format!("DIRECTION: offline proof {i}"),
            ToolStripSnapshot {
                calls: 4,
                ..ToolStripSnapshot::default()
            },
        );
    }

    assert_eq!(
        app.loop_ctl.stale_count, 3,
        "plain loop must accrue staleness on pure notes/scratch churn"
    );
    let prompt = app
        .loop_iteration_convo()
        .into_iter()
        .find(|m| m.role == crate::agent::club::ChatRole::User)
        .unwrap()
        .content
        .to_string();
    assert!(
        prompt.contains("[bench-target/]"),
        "nested repo git diff stat must be surfaced in iteration prompt:\n{prompt}"
    );
    assert!(
        prompt.contains("solvers/gpu-track/memory/README.md"),
        "nested repo dirty notes file must be visible in diff:\n{prompt}"
    );
    assert!(
        prompt.contains("[LOOP ANTI-SPIN BREAKER]"),
        "3 iterations with zero target source edits must trigger anti-spin breaker in plain /loop too:\n{prompt}"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn anti_churn_breakers_scope_audit_operator_steer_and_hold_autopause() {
    let _lock = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-loop-antichurn-{}-{}",
        std::process::id(),
        now_ms()
    ));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("engine.js"), "// live\n").unwrap();
    let _loop_file = crate::tests::TestEnvGuard::set(
        "ANGEL_LOOP_FILE",
        root.join("loop.json").to_str().unwrap(),
    );
    let _mirror = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_STATE_DIR");

    let mut app = crate::seed_preview_app();
    app.tools = Arc::new(crate::agent::harness::ToolRegistry::with_team(
        root.clone(),
        Vec::new(),
    ));
    app.loop_ctl = LoopState {
        status: LoopStatus::Running,
        task: "Build five distinct landmarks across the world".into(),
        workspace: Some(root.clone()),
        pivot: 2,
        max_hold_streak: 4,
        max_tunnel_streak: 8,
        iteration: 14,
        ..Default::default()
    };

    // Iteration 15 must include the mandatory scope & milestone graduation audit.
    let review_prompt = app
        .loop_iteration_convo()
        .into_iter()
        .find(|m| m.role == crate::agent::club::ChatRole::User)
        .unwrap()
        .content
        .to_string();
    assert!(
        review_prompt.contains("[SCOPE & MILESTONE GRADUATION AUDIT]"),
        "15-iteration review must audit scope graduation against original goal:\n{review_prompt}"
    );

    // Operator steer flagging micro-tweaks breaks momentum, arms pivot, and overrides STATE.md.
    let mut eng = crate::agent::harness::MomentumEngine::new();
    for _ in 0..15 {
        let _ = eng.observe_tool(true);
    }
    app.loop_ctl.momentum = eng.snapshot();
    app.loop_note_steer("stop micro-tweaking to avoid real work and move to the next milestone");
    assert_eq!(app.loop_ctl.momentum.streak, 0);
    assert!(app.loop_ctl.stale_count >= 2);
    let steer_prompt = app
        .loop_iteration_convo()
        .into_iter()
        .find(|m| m.role == crate::agent::club::ChatRole::User)
        .unwrap()
        .content
        .to_string();
    assert!(
        steer_prompt
            .contains("[OPERATOR SCOPE CORRECTION — OVERRIDES STATE.md / HANDOFF NEXT-STEPS]"),
        "fresh avoidance steer must inject explicit override directive:\n{steer_prompt}"
    );

    // Repeated HOLD / nothing deployed iterations warn at streak 2 and auto-pause at max_hold_streak (4).
    let tools = ToolStripSnapshot {
        calls: 2,
        ..ToolStripSnapshot::default()
    };
    for i in 1..=3 {
        app.loop_harvest_with_tools(
            format!(
                "DIRECTION: refine offline draft {i}\nFINDINGS:\n- Candidate {i} remains HOLD, unpreviewed. Nothing deployed. [evidence: file:engine.js:1]"
            ),
            tools.clone(),
        );
        assert_eq!(app.loop_ctl.status, LoopStatus::Running);
    }
    let warn_prompt = app
        .loop_iteration_convo()
        .into_iter()
        .find(|m| m.role == crate::agent::club::ChatRole::User)
        .unwrap()
        .content
        .to_string();
    assert!(
        warn_prompt.contains("[LOOP ANTI-HIDING BREAKER — UNDEPLOYED HOLD SPIRAL]"),
        "HOLD streak >= 2 must fire anti-hiding breaker:\n{warn_prompt}"
    );

    // 4th consecutive HOLD iteration trips auto-pause.
    app.loop_harvest_with_tools(
        "DIRECTION: refine offline draft 4\nFINDINGS:\n- Candidate 4 remains HOLD, unpreviewed. Nothing deployed. [evidence: file:engine.js:1]".into(),
        tools,
    );
    assert_eq!(
        app.loop_ctl.status,
        LoopStatus::Paused,
        "max_hold_streak must auto-pause loop instead of burning tokens forever"
    );
    assert!(
        app.loop_ctl
            .last_error
            .as_deref()
            .unwrap_or("")
            .contains("4 consecutive undeployed/HOLD")
    );

    // Explicit /loop resume clears hold/tunnel streaks so the operator can continue cleanly.
    let msg = app.loop_resume();
    assert_eq!(msg, "loop resumed");
    assert_eq!(app.loop_ctl.hold_streak, 0);
    assert_eq!(app.loop_ctl.tunnel_streak, 0);
    assert_eq!(app.loop_ctl.status, LoopStatus::Running);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn non_podrace_delivery_contract_two_iter_antispin_clean_slate_and_stall_pivot_autopause() {
    let _lock = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-nonpodrace-overhaul-{}-{}",
        std::process::id(),
        now_ms()
    ));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join("roam/notes")).unwrap();
    std::fs::write(root.join("src/game.js"), "// v1\n").unwrap();
    for args in [
        &["init", "-q"][..],
        &["config", "user.email", "test@example.com"],
        &["config", "user.name", "Test"],
        &["add", "."],
        &["commit", "-q", "-m", "seed"],
    ] {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?} failed");
    }
    let _loop_file = crate::tests::TestEnvGuard::set(
        "ANGEL_LOOP_FILE",
        root.join("loop.json").to_str().unwrap(),
    );
    let _mirror = crate::tests::TestEnvGuard::unset("ANGEL_LOOP_STATE_DIR");

    let mut app = crate::seed_preview_app();
    app.tools = Arc::new(crate::agent::harness::ToolRegistry::with_team(
        root.clone(),
        Vec::new(),
    ));
    app.loop_ctl = LoopState {
        status: LoopStatus::Running,
        task: "Build five distinct game worlds and ship them into src/game.js".into(),
        workspace: Some(root.clone()),
        podrace: false,
        pivot: 2,
        stall_stop: 2,
        max_stall_pivots: 2,
        last_workspace_fingerprint: crate::agent::harness::workspace_activity_fingerprint(&root),
        last_candidate_fingerprint: crate::agent::harness::candidate_source_fingerprint(&root),
        ..Default::default()
    };

    // Non-podrace builder prompt must include the OpenRSI solving rhythm and delivery contract.
    let initial_prompt = app
        .loop_iteration_convo()
        .into_iter()
        .find(|m| m.role == crate::agent::club::ChatRole::User)
        .unwrap()
        .content
        .to_string();
    assert!(
        initial_prompt.contains("## Solving Rhythm (Cycle #1 · Phase 1/3: BIG_LEAP / ARCHITECTURE"),
        "non-podrace builder loops must receive the 3-phase solving rhythm:\n{initial_prompt}"
    );
    assert!(
        initial_prompt.contains("## Autonomous delivery contract"),
        "non-podrace builder loops must receive the delivery contract:\n{initial_prompt}"
    );

    // Seed 12 prior directions so we can verify clean-slate breakout trims the trail to <=6.
    app.loop_ctl.directions_tried = (1..=12)
        .map(|n| format!("old micro direction number {n}"))
        .collect();

    // 3 zero-code iterations (1 allowed recon + 2 passive/scratch) -> 1st stall pivot!
    for i in 1..=3 {
        std::fs::write(
            root.join(format!("roam/notes/draft_{i}.py")),
            format!("# {i}\n"),
        )
        .unwrap();
        app.loop_harvest_with_tools(
            format!(
                "DIRECTION: inspect layout {i}\nFINDINGS:\n- checked file line {i} [evidence: file:src/game.js:1]"
            ),
            ToolStripSnapshot {
                calls: 2,
                outcome_actions: vec![format!("mutation:write_file:result=draft{i}")],
                ..Default::default()
            },
        );
    }
    assert_eq!(app.loop_ctl.status, LoopStatus::Running);
    assert_eq!(app.loop_ctl.stall_pivots, 1);
    assert_eq!(
        app.loop_ctl.stale_count, 0,
        "fresh pivot window on same tier"
    );
    assert_eq!(
        app.loop_ctl.tier,
        EscalationTier::Local,
        "solving rhythms must never escalate model tier or cost"
    );

    let pivot_prompt = app
        .loop_iteration_convo()
        .into_iter()
        .find(|m| m.role == crate::agent::club::ChatRole::User)
        .unwrap()
        .content
        .to_string();
    assert!(
        pivot_prompt.contains("Clean-slate structural breakout (stage 1/4"),
        "stall pivot must activate rotating 4-stage structural breakout:\n{pivot_prompt}"
    );
    assert!(
        !pivot_prompt.contains("old micro direction number 1\n"),
        "clean-slate breakout must trim long micro-direction tails:\n{pivot_prompt}"
    );
    assert!(
        pivot_prompt.contains("[LOOP ANTI-SPIN BREAKER]"),
        "non-podrace anti-spin breaker must fire after >=2 zero-code iterations:\n{pivot_prompt}"
    );
    assert!(
        pivot_prompt.contains("[LOOP STALL RECOVERY — CLEAN-SLATE RE-ANCHOR]"),
        "non-podrace loop after stall pivot must inject clean-slate re-anchor:\n{pivot_prompt}"
    );
    let status = app.loop_status_text();
    assert!(
        status.contains("stall_pivots 1/2"),
        "/loop status must expose active guard counters:\n{status}"
    );

    // 2 more passive zero-code iterations -> 2nd consecutive stall pivot -> auto-pause!
    for i in 4..=5 {
        std::fs::write(
            root.join(format!("roam/notes/draft_{i}.py")),
            format!("# {i}\n"),
        )
        .unwrap();
        app.loop_harvest_with_tools(
            format!(
                "DIRECTION: inspect layout {i}\nFINDINGS:\n- checked file again {i} [evidence: file:src/game.js:1]"
            ),
            ToolStripSnapshot {
                calls: 2,
                outcome_actions: vec![format!("mutation:write_file:result=draft{i}")],
                ..Default::default()
            },
        );
    }
    assert_eq!(app.loop_ctl.stall_pivots, 2);
    assert_eq!(
        app.loop_ctl.status,
        LoopStatus::Paused,
        "non-podrace loop must auto-pause after max_stall_pivots consecutive stall cycles"
    );
    assert!(
        app.loop_ctl
            .last_error
            .as_deref()
            .unwrap_or("")
            .contains("stalled across 2 consecutive pivot cycles")
    );

    // Explicit /loop resume clears stall_pivots cleanly.
    assert_eq!(app.loop_resume(), "loop resumed");
    assert_eq!(app.loop_ctl.stall_pivots, 0);
    assert_eq!(app.loop_ctl.status, LoopStatus::Running);

    let _ = std::fs::remove_dir_all(&root);
}
