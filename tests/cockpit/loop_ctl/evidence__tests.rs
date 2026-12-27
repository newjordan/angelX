use super::super::DEFAULT_LOOP_MAX_ITERS;
use super::*;

fn block(dir: &str, findings: &[&str]) -> String {
    let mut s = format!("DIRECTION: {dir}\nFINDINGS:\n");
    for f in findings {
        s.push_str(&format!("- {f} [evidence: file:src/drive/loop_ctl.rs:1]\n"));
    }
    s
}

#[test]
fn submission_journal_preserves_attempts_without_counting_receipts_twice() {
    let _env = crate::tests::env_lock();
    let workspace = std::env::temp_dir().join(format!("angel-journal-{}", std::process::id()));
    std::fs::create_dir_all(&workspace).unwrap();
    let _owner =
        crate::agent::harness::run_identity::LiveTurnScope::enter(Some("journal-fixture".into()));
    let _model = crate::agent::harness::run_identity::LiveModelScope::enter(Some(
        "deepseek-v4-flash".into(),
    ));
    let _ = crate::agent::tools::submit_identity::drain_journal();
    for (exit, output) in [
        (2, "refused"),
        (0, "rejected"),
        (0, "not accepted"),
        (0, "Submission queued\n11111111-2222-3333-4444-555555555555"),
    ] {
        crate::agent::tools::submit_identity::journal_execution(
            "shell",
            "board submit",
            Some(&workspace),
            Some(exit),
            output,
        );
    }
    let mut st = LoopState::default();
    drain_submission_journal(&mut st);
    assert!(
        st.submissions_log.is_empty(),
        "unbound loops cannot claim evidence"
    );
    st.workspace = Some(workspace.clone());
    drain_submission_journal(&mut st);
    assert!(
        st.submissions_log.is_empty(),
        "another loop in the same checkout cannot claim evidence"
    );
    st.id = "journal-fixture".into();
    drain_submission_journal(&mut st);
    assert_eq!(st.submissions, 0);
    assert_eq!(
        st.submissions_log
            .iter()
            .map(|row| row.outcome.as_str())
            .collect::<Vec<_>>(),
        ["refused", "rejected", "unknown", "dispatched"]
    );
    let receipts = vec!["submitted:11111111-2222-3333-4444-555555555555".into()];
    assert_eq!(
        register_verified_outcome_actions(&mut st, &receipts),
        (1, 1)
    );
    drain_submission_journal(&mut st);
    assert_eq!(
        register_verified_outcome_actions(&mut st, &receipts),
        (0, 0)
    );
    assert_eq!(st.submissions, 1);
    assert_eq!(st.submissions_log.len(), 4);
}

#[test]
fn apply_reply_accumulates_distinct_and_tracks_stall() {
    let mut st = LoopState::default();
    assert_eq!(apply_reply(&mut st, &block("a", &["f1", "f2"])), 2);
    assert_eq!(apply_reply(&mut st, &block("b", &["f3"])), 1);
    assert_eq!(apply_reply(&mut st, &block("c", &["f1"])), 0);
    assert_eq!(st.findings.len(), 3);
    assert_eq!(st.iteration, 3);
    assert_eq!(st.stale_count, 1);
    assert_eq!(st.directions_tried, vec!["a", "b", "c"]);
}

#[test]
fn unsupported_novelty_is_a_hypothesis_not_progress() {
    let mut st = LoopState::default();
    let reply = "DIRECTION: speculate\nFINDINGS:\n- top competitors probably use a library call";
    assert_eq!(apply_reply(&mut st, reply), 0);
    assert!(st.findings.is_empty());
    assert_eq!(st.hypotheses.len(), 1);
    assert_eq!(st.stale_count, 1);
    assert_eq!(st.log[0].unverified_findings, 1);
    assert_eq!(
        st.last_setback.as_deref(),
        Some(
            format!(
                "{} unverified=1",
                crate::agent::harness::book::d45_iteration::UNVERIFIED
            )
            .as_str()
        )
    );
}

#[test]
fn loop_labyrinth_keeps_unsupported_findings_as_hunches_without_progress_credit() {
    let root = std::env::temp_dir().join(format!("angel-loop-labyrinth-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    crate::drive::labyrinth::initialize(&root).unwrap();
    let mut st = LoopState {
        task: "testable objective".into(),
        workspace: Some(root.clone()),
        ..LoopState::default()
    };
    let reply = "DIRECTION: explore\nFINDINGS:\n- maybe this corridor reaches the goal";
    assert_eq!(apply_reply(&mut st, reply), 0);
    assert_eq!(st.stale_count, 1);
    let map = crate::drive::labyrinth::load(&root).unwrap().unwrap();
    let frontier = map.frontier(Some(&st.task), 12);
    assert!(
        frontier
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["tier"] == "T6")
    );
    assert!(
        !frontier
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["tier"] == "T4")
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn file_evidence_must_exist_and_prefix_matching_is_case_insensitive() {
    let mut st = LoopState::default();
    assert_eq!(
        apply_reply(
            &mut st,
            "DIRECTION: fake source\nFINDINGS:\n- claim [evidence: file:no-such-evidence.txt:1]",
        ),
        0
    );
    assert!(st.findings.is_empty());

    let mut st = LoopState::default();
    assert_eq!(
        apply_reply(
            &mut st,
            "DIRECTION: real source\nFINDINGS:\n- claim [evidence: File:src/drive/loop_ctl.rs:1]",
        ),
        1
    );
    assert_eq!(st.findings.len(), 1);
}

#[test]
fn coordinator_fallback_is_never_admitted_as_a_finding() {
    let mut st = LoopState::default();
    let reply =
        "Turbo driver is not reachable: club returned an empty reply (no text and no tool calls)";
    assert_eq!(apply_reply(&mut st, reply), 0);
    assert!(st.findings.is_empty());
    assert!(st.hypotheses.is_empty());
    assert_eq!(st.stale_count, 1);
    assert!(
        st.last_error
            .as_deref()
            .unwrap_or("")
            .contains("not reachable")
    );
}

#[test]
fn error_heavy_tool_chain_cannot_reset_stall_with_fresh_prose() {
    let mut st = LoopState::default();
    let tools = ToolStripSnapshot {
        calls: 4,
        errors: 1,
        incomplete: 0,
        diagnostics: 0,
        costly_actions: Vec::new(),
        outcome_actions: Vec::new(),
        ..Default::default()
    };
    let reply = block("claim after errors", &["a source-backed fact"]);
    assert_eq!(apply_reply_with_tools(&mut st, &reply, &tools), 0);
    assert_eq!(st.findings.len(), 1, "fact remains in the evidence ledger");
    assert_eq!(st.stale_count, 1, "tool churn cannot manufacture progress");
    assert_eq!(st.log[0].tool_errors, 1);
}

#[test]
fn repeated_costly_action_is_persisted_for_the_next_iteration() {
    let mut st = LoopState::default();
    let tools = ToolStripSnapshot {
        calls: 1,
        errors: 0,
        incomplete: 0,
        diagnostics: 0,
        costly_actions: vec!["shell:popcorn submit --mode benchmark candidate.py".into()],
        outcome_actions: vec!["shell:popcorn submit --mode benchmark candidate.py".into()],
        ..Default::default()
    };
    assert_eq!(
        apply_reply_with_tools(&mut st, &block("first", &["m1"]), &tools),
        1
    );
    assert_eq!(
        apply_reply_with_tools(&mut st, &block("repeat", &["m2"]), &tools),
        1
    );
    assert_eq!(st.log[1].duplicate_costly_actions, 1);
    assert_eq!(
        st.last_setback.as_deref(),
        Some(
            format!(
                "{} duplicate_costly_actions=1",
                crate::agent::harness::book::l_loops::COSTLY_REPEAT
            )
            .as_str()
        )
    );
}

#[test]
fn podrace_receipts_record_execution_without_objective_progress() {
    let mut st = LoopState {
        podrace: true,
        stale_count: 2,
        ..Default::default()
    };
    let prose_only = ToolStripSnapshot::default();
    assert_eq!(
        apply_reply_with_tools(
            &mut st,
            &block("more reading", &["novel fact"]),
            &prose_only
        ),
        1
    );
    assert_eq!(
        st.stale_count, 3,
        "source-backed prose is not competition progress"
    );

    let polling = ToolStripSnapshot {
        calls: 1,
        outcome_actions: vec!["outcome:shell:git status:result=aa".into()],
        ..Default::default()
    };
    apply_reply_with_tools(&mut st, "DIRECTION: poll status", &polling);
    assert_eq!(st.stale_count, 4, "polling is not competition progress");

    let submitted = ToolStripSnapshot {
        calls: 1,
        verified_outcome_actions: vec![
            "submitted:shell:board submit cand.py:result=deadbeef".into(),
        ],
        ..Default::default()
    };
    apply_reply_with_tools(&mut st, "DIRECTION: submit candidate", &submitted);
    assert_eq!(st.stale_count, 5);
    assert_eq!(st.submissions, 1);
    assert_eq!(
        st.measured_candidates, 0,
        "a submit is a submission, not a local measurement"
    );
    assert_eq!(st.log.last().unwrap().verified_outcome_actions, 1);

    apply_reply_with_tools(&mut st, "DIRECTION: submit again", &submitted);
    assert_eq!(st.stale_count, 6, "a repeated receipt is not new progress");
    assert_eq!(st.submissions, 1);
}

#[test]
fn podrace_stall_climbs_through_findings_workspace_change_and_status_polls() {
    use std::path::PathBuf;
    let mut st = LoopState {
        podrace: true,
        workspace: Some(PathBuf::from(env!("CARGO_MANIFEST_DIR"))),
        ..Default::default()
    };
    apply_reply_with_tools(&mut st, &block("seed", &[]), &ToolStripSnapshot::default());
    let current = st.last_workspace_fingerprint;
    st.last_workspace_fingerprint = current.map(|f| f.wrapping_add(1));

    let mut tools = ToolStripSnapshot {
        calls: 1,
        ..Default::default()
    };
    tools.outcome_actions = vec!["outcome:shell:git status --short:result=bb".into()];
    let reply = block(
        "micro-optimization direction",
        &["f1", "f2", "f3", "f4", "f5"],
    );
    assert_eq!(apply_reply_with_tools(&mut st, &reply, &tools), 5);
    assert!(
        st.log.last().unwrap().workspace_changed,
        "fixture must force a change"
    );
    assert_eq!(
        st.stale_count, 2,
        "findings, workspace edits, and status polls are not measured candidates"
    );

    let bench = ToolStripSnapshot {
        calls: 1,
        verified_outcome_actions: vec![
            "measured:shell:./benchmark.sh --local-iterate:result=cafe".into(),
        ],
        ..Default::default()
    };
    apply_reply_with_tools(&mut st, "DIRECTION: measure locally", &bench);
    assert_eq!(st.stale_count, 3);
    assert_eq!(st.measured_candidates, 1);
}

#[test]
fn measured_candidate_row_and_state_round_trip() {
    let mut st = LoopState {
        podrace: true,
        ..Default::default()
    };
    let bench = ToolStripSnapshot {
        calls: 1,
        verified_outcome_actions: vec![
            "measured:shell:./benchmark.sh --local-iterate:result=cafe".into(),
        ],
        ..Default::default()
    };
    apply_reply_with_tools(&mut st, "DIRECTION: measure locally", &bench);
    assert_eq!(st.measured_candidates, 1);
    assert_eq!(st.measured_candidates_n, 1);
    assert_eq!(st.measured_candidates_log.len(), 1);
    assert!(
        st.measured_candidates_log[0]
            .verifier
            .command
            .contains("benchmark.sh")
    );
    let json = serde_json::to_string(&st).expect("ser");
    let back: LoopState = serde_json::from_str(&json).expect("de");
    assert_eq!(back.measured_candidates, 1);
    assert_eq!(back.measured_candidates_log.len(), 1);
    let mut bare = serde_json::to_value(LoopState::default()).expect("default");
    bare["measured_candidates"] = serde_json::json!(3);
    bare["tokens_spent"] = serde_json::json!(7);
    if let Some(obj) = bare.as_object_mut() {
        obj.remove("measured_candidates_log");
        obj.remove("measured_candidates_n");
        obj.remove("submissions_log");
        obj.remove("binary");
        obj.remove("tokens");
    }
    let loaded: LoopState = serde_json::from_value(bare).expect("old shape");
    assert_eq!(loaded.measured_candidates, 3);
    assert!(loaded.measured_candidates_log.is_empty());
    assert_eq!(loaded.tokens_spent, 7);
    assert_eq!(loaded.tokens.total, 0);
}

#[test]
fn verifier_blocked_set_by_failure_and_checkpoint_cleared_by_receipt() {
    let failed = ToolStripSnapshot {
        calls: 1,
        errors: 1,
        verifier_failures: vec![(
            "shell:./benchmark.sh".into(),
            "benchctl measure-job: missing required --golden".into(),
        )],
        ..Default::default()
    };
    let mut st = LoopState {
        podrace: true,
        ..Default::default()
    };
    apply_reply_with_tools(&mut st, "DIRECTION: preflight", &failed);
    assert_eq!(
        st.verifier_blocked.as_deref(),
        Some("benchctl measure-job: missing required --golden")
    );

    apply_reply_with_tools(
        &mut st,
        &block("explore a new kernel direction", &["novel fact"]),
        &ToolStripSnapshot::default(),
    );
    assert_eq!(
        st.verifier_blocked.as_deref(),
        Some("benchctl measure-job: missing required --golden")
    );

    apply_reply_with_tools(
        &mut st,
        "DIRECTION: report\nDECISION blocked: organizer must reconcile",
        &ToolStripSnapshot::default(),
    );
    assert_eq!(
        st.verifier_blocked.as_deref(),
        Some("blocked: organizer must reconcile")
    );
    apply_reply_with_tools(
        &mut st,
        "VERIFY blocked · benchctl requires --golden\nDIRECTION: x",
        &ToolStripSnapshot::default(),
    );
    assert_eq!(
        st.verifier_blocked.as_deref(),
        Some("blocked · benchctl requires --golden")
    );

    let ok = ToolStripSnapshot {
        calls: 1,
        verified_outcome_actions: vec![
            "measured:shell:./benchmark.sh --local-iterate:result=11".into(),
        ],
        ..Default::default()
    };
    apply_reply_with_tools(&mut st, "DIRECTION: local benchmark", &ok);
    assert!(st.verifier_blocked.is_none());
    assert_eq!(st.measured_candidates, 1);

    let mut ordinary = LoopState::default();
    apply_reply_with_tools(&mut ordinary, "DIRECTION: preflight", &failed);
    assert!(ordinary.verifier_blocked.is_none());
}

#[test]
fn ordinary_loop_credits_novel_tool_outcomes_but_repeated_polling_stays_stale() {
    let mut st = LoopState {
        stale_count: 3,
        stall_stop: 4,
        ..Default::default()
    };
    let outcome = ToolStripSnapshot {
        calls: 69,
        errors: 5,
        outcome_actions: vec!["outcome:status:submission 829".into()],
        ..Default::default()
    };

    apply_reply_with_tools(&mut st, "DIRECTION: inspect terminal score", &outcome);
    assert_eq!(st.stale_count, 0, "a new successful outcome is progress");
    assert_eq!(st.log[0].outcome_progress, 1);
    assert_eq!(st.log[0].novel_outcome_actions, 1);

    apply_reply_with_tools(&mut st, "DIRECTION: inspect terminal score", &outcome);
    assert_eq!(
        st.stale_count, 1,
        "replaying the identical status receipt must not mask a stall"
    );
    assert_eq!(st.log[1].outcome_progress, 1);
    assert_eq!(st.log[1].novel_outcome_actions, 0);
}

#[test]
fn budget_trips_on_iters_and_tokens() {
    let mut st = LoopState {
        max_iters: 2,
        ..Default::default()
    };
    st.iteration = 1;
    assert!(budget_tripped(&st).is_none());
    st.iteration = 2;
    assert!(budget_tripped(&st).is_some(), "max iters trips");

    let st2 = LoopState {
        token_budget: 100,
        tokens_spent: 100,
        ..Default::default()
    };
    assert!(budget_tripped(&st2).is_some(), "token budget trips");

    let past = LoopState {
        deadline_secs: 1,
        started_ms: 0,
        ..Default::default()
    };
    assert!(
        budget_tripped(&past).is_some(),
        "elapsed past deadline trips"
    );
    let fresh = LoopState {
        deadline_secs: 100_000,
        started_ms: now_ms(),
        ..Default::default()
    };
    assert!(budget_tripped(&fresh).is_none());
}

#[test]
fn default_loop_has_no_iteration_cap() {
    assert_eq!(
        DEFAULT_LOOP_MAX_ITERS, 0,
        "default loop should not have a hard 25-iteration cap"
    );
}

#[test]
fn yolo_preserves_explicit_loop_runaway_budgets() {
    let _lock = crate::tests::env_lock();
    let _yolo = crate::tests::TestEnvGuard::set("ANGEL_YOLO", "1");
    let _iters = crate::tests::TestEnvGuard::set("ANGEL_LOOP_MAX_ITERS", "7");
    let _deadline = crate::tests::TestEnvGuard::set("ANGEL_LOOP_DEADLINE_SECS", "123");
    let _tokens = crate::tests::TestEnvGuard::set("ANGEL_LOOP_TOKEN_BUDGET", "456");
    let _stall = crate::tests::TestEnvGuard::set("ANGEL_LOOP_STALL_STOP", "3");
    let _first = crate::tests::TestEnvGuard::set("ANGEL_LOOP_FIRST_CANDIDATE_ITERS", "9");

    let mut configured = LoopState::configured_from_env();
    assert_eq!(configured.max_iters, 7);
    assert_eq!(configured.deadline_secs, 123);
    assert_eq!(configured.token_budget, 456);
    assert_eq!(configured.stall_stop, 3);
    assert_eq!(configured.first_candidate_iters, 9);

    configured.iteration = 7;
    assert_eq!(
        budget_tripped(&configured).as_deref(),
        Some("max iterations (7)")
    );
    configured.iteration = 0;
    configured.tokens_spent = 456;
    assert_eq!(
        budget_tripped(&configured).as_deref(),
        Some("token budget (~456)")
    );
    configured.tokens_spent = 0;
    configured.started_ms = 0;
    assert_eq!(
        budget_tripped(&configured).as_deref(),
        Some("deadline (123s)")
    );
    configured.stale_count = 3;
    assert!(stall_limit_reached(&configured));
}

#[test]
fn says_done_is_tolerant_but_anchored() {
    assert!(says_done("work done\nLOOP_DONE"));
    assert!(says_done("**LOOP_DONE**"));
    assert!(says_done("- LOOP_DONE."));
    assert!(says_done("loopdone"));
    assert!(!says_done("I will write LOOP_DONE when finished"));
    assert!(!says_done("not finished yet"));
}

#[test]
fn only_a_wrap_up_note_lets_a_done_claim_end_the_run() {
    for note in [
        "get a submission in and wrap up",
        "ok wrap it up",
        "wrap-up time",
        "stop",
        "ok stop now",
        "submit what you have, then stop.",
        "stop the loop after this one",
        "stop looping",
        "end the run",
        "Stop here please",
    ] {
        assert!(asks_wrap_up(note), "{note}");
    }
    for note in [
        "you can rent a cheap rig on vast for a little while so you dont have conflict",
        "from operator: stop the S5247 research and stop probe submissions",
        "don't stop until the frontier moves",
        "never stop",
        "Sweep intermediate DFlash depths. whatever he did here to hit a 100% increase, find it for the mlx.",
        "the stop condition in the kernel is wrong",
        "wrap the kernel in a guard",
        "",
    ] {
        assert!(!asks_wrap_up(note), "{note}");
    }
}

#[test]
fn a_repeated_reply_does_not_reset_staleness_even_with_churn() {
    let _env = crate::tests::env_lock();
    let workspace = std::env::temp_dir().join(format!("angel-restate-{}", std::process::id()));
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::write(workspace.join("a.rs"), "fn main() {}\n").unwrap();
    let mut st = LoopState {
        workspace: Some(workspace.clone()),
        ..LoopState::default()
    };
    let plan = "DIRECTION: submit the carrier and delegate a moonshot\n\
                FINDINGS:\n\
                - the subset slot is free [evidence: file:a.rs:1]";
    let mut tools = ToolStripSnapshot {
        calls: 2,
        ..ToolStripSnapshot::default()
    };
    tools
        .outcome_actions
        .push("measure: cargo bench -p carrier".into());
    apply_reply_with_tools(&mut st, plan, &tools);
    assert_eq!(st.stale_count, 0, "first statement is not stale");
    let mut tools2 = ToolStripSnapshot {
        calls: 2,
        ..ToolStripSnapshot::default()
    };
    tools2
        .outcome_actions
        .push("measure: cargo bench -p carrier --bench inverse".into());
    apply_reply_with_tools(&mut st, plan, &tools2);
    let mut tools3 = ToolStripSnapshot {
        calls: 2,
        ..ToolStripSnapshot::default()
    };
    tools3
        .outcome_actions
        .push("status: board submissions".into());
    apply_reply_with_tools(&mut st, plan, &tools3);
    assert!(
        st.stale_count >= 2,
        "verbatim restatements must accrue staleness despite receipt churn, got {}",
        st.stale_count
    );
    let _ = std::fs::remove_dir_all(&workspace);
}

#[test]
fn a_changed_reply_with_fresh_findings_still_resets_staleness() {
    let _env = crate::tests::env_lock();
    let workspace =
        std::env::temp_dir().join(format!("angel-restate-fresh-{}", std::process::id()));
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::write(workspace.join("a.rs"), "fn a() {}\n").unwrap();
    std::fs::write(workspace.join("b.rs"), "fn b() {}\n").unwrap();
    let mut st = LoopState {
        workspace: Some(workspace.clone()),
        ..LoopState::default()
    };
    let tools = ToolStripSnapshot {
        calls: 1,
        ..ToolStripSnapshot::default()
    };
    apply_reply_with_tools(
        &mut st,
        "DIRECTION: submit the carrier\nFINDINGS:\n- carrier built [evidence: file:a.rs:1]",
        &tools,
    );
    st.stale_count = 2;
    apply_reply_with_tools(
        &mut st,
        "DIRECTION: measure the inverse limb next\nFINDINGS:\n- inverse fused [evidence: file:b.rs:1]",
        &tools,
    );
    assert_eq!(
        st.stale_count, 0,
        "a new direction with a fresh finding is progress, not restatement"
    );
    let _ = std::fs::remove_dir_all(&workspace);
}

#[test]
fn plain_loop_tracks_nested_candidate_code_accrues_stall_and_breaks_fake_momentum() {
    let _env = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-wrapper-antispin-{}-{}",
        std::process::id(),
        now_ms()
    ));
    let repo = root.join("bench-target");
    let solver_dir = repo.join("solvers/gpu-track");
    let mem_dir = solver_dir.join("memory");
    let ops_dir = root.join("ops");
    std::fs::create_dir_all(&mem_dir).unwrap();
    std::fs::create_dir_all(&ops_dir).unwrap();
    std::fs::write(
        repo.join("benchmark.json"),
        r#"{"name":"bench-target","tracks":[{"name":"gpu-track","editablePaths":["solvers/gpu-track"]}]}"#,
    )
    .unwrap();
    std::fs::write(solver_dir.join("solver.cu"), "// v1\n").unwrap();
    std::fs::write(mem_dir.join("README.md"), "# notes\n").unwrap();

    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&repo)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "-q"]);
    git(&["config", "user.email", "test@example.com"]);
    git(&["config", "user.name", "Test"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "seed"]);

    assert!(
        crate::drive::loop_ctl::git_head(Some(&root)).is_some(),
        "git_head should resolve nested repo HEAD"
    );

    // Plain (non-podrace) loop must still accrue staleness and break momentum
    // when only notes/HANDOFF/ops scratch churn changes.
    let mut st = LoopState {
        podrace: false,
        pivot: 2,
        workspace: Some(root.clone()),
        last_workspace_fingerprint: crate::agent::harness::workspace_activity_fingerprint(&root),
        last_candidate_fingerprint: crate::agent::harness::candidate_source_fingerprint(&root),
        ..LoopState::default()
    };
    assert!(st.last_candidate_fingerprint.is_some());

    // Simulate fake overdrive momentum carried from tool calls that exit 0.
    let mut eng = crate::agent::harness::MomentumEngine::new();
    for _ in 0..25 {
        let _ = eng.observe_tool(true);
    }
    st.momentum = eng.snapshot();
    assert!(st.momentum.streak >= 25);

    for i in 1..=3 {
        std::fs::write(
            ops_dir.join(format!("proof_{i}.cpp")),
            format!("// proof {i}\n"),
        )
        .unwrap();
        std::fs::write(root.join("HANDOFF.md"), format!("handoff {i}\n")).unwrap();
        std::fs::write(mem_dir.join("README.md"), format!("# notes\niter {i}\n")).unwrap();
        apply_reply_with_tools(
            &mut st,
            &format!("DIRECTION: offline proof {i}"),
            &ToolStripSnapshot {
                calls: 5,
                ..ToolStripSnapshot::default()
            },
        );
        let row = st.log.last().unwrap();
        assert!(
            row.workspace_changed,
            "scratch churn flips workspace_changed"
        );
        assert!(
            !row.candidate_code_changed,
            "notes/memory/ops churn must NOT count as candidate_code_changed"
        );
    }
    assert_eq!(
        st.stale_count, 3,
        "plain loop must accrue staleness when only notes/scratch change"
    );
    assert_eq!(
        st.momentum.streak, 0,
        "stalled zero-code iterations must break fake momentum streaks in every loop mode"
    );

    // Editing actual target source code flips candidate_code_changed to true and resets stale_count.
    std::fs::write(solver_dir.join("solver.cu"), "// v2 structural rewrite\n").unwrap();
    apply_reply_with_tools(
        &mut st,
        "DIRECTION: rewrite kernel tile",
        &ToolStripSnapshot {
            calls: 2,
            ..ToolStripSnapshot::default()
        },
    );
    assert!(
        st.log.last().unwrap().candidate_code_changed,
        "editing solvers/gpu-track/solver.cu must register candidate_code_changed"
    );
    assert_eq!(
        st.stale_count, 0,
        "real target source edit resets staleness in a normal loop"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn self_authored_ledger_citations_do_not_reset_staleness() {
    let _env = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-ledger-farming-{}-{}",
        std::process::id(),
        now_ms()
    ));
    let docs = root.join("docs/apprenticeship");
    let roam = root.join("roam/drafts");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::create_dir_all(&roam).unwrap();
    std::fs::write(docs.join("STATE.md"), "# state\n").unwrap();
    std::fs::write(roam.join("CHECKPOINT.md"), "# checkpoint\n").unwrap();
    std::fs::write(root.join("README.md"), "# readme\n").unwrap();
    std::fs::write(root.join("RUNBOARD.md"), "# runboard\n").unwrap();

    let mut st = LoopState {
        workspace: Some(root.clone()),
        ..LoopState::default()
    };
    let tools = ToolStripSnapshot {
        calls: 2,
        ..ToolStripSnapshot::default()
    };

    for (i, cite) in [
        "file:docs/apprenticeship/STATE.md:1",
        "file:roam/drafts/CHECKPOINT.md:1",
        "file:README.md:1",
        "file:RUNBOARD.md:1",
    ]
    .into_iter()
    .enumerate()
    {
        let reply = format!(
            "DIRECTION: write status note {i}\nFINDINGS:\n- logged progress update {i} [evidence: {cite}]"
        );
        assert_eq!(
            apply_reply_with_tools(&mut st, &reply, &tools),
            0,
            "self-authored ledger citation {cite} must not earn substantive progress credit"
        );
    }
    assert_eq!(st.findings.len(), 4, "notes still preserved in ledger");
    assert_eq!(st.ledger_only_streak, 4);
    assert_eq!(
        st.stale_count, 4,
        "self-authored ledger citations must accrue staleness instead of resetting it"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn undeployed_hold_spiral_accrues_stall_breaks_momentum_and_triggers_pause_reason() {
    let _env = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-hold-spiral-{}-{}",
        std::process::id(),
        now_ms()
    ));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("engine.js"), "// live\n").unwrap();

    let mut st = LoopState {
        workspace: Some(root.clone()),
        max_hold_streak: 5,
        ..LoopState::default()
    };
    let mut eng = crate::agent::harness::MomentumEngine::new();
    for _ in 0..20 {
        let _ = eng.observe_tool(true);
    }
    st.momentum = eng.snapshot();
    assert!(st.momentum.streak >= 20);

    let tools = ToolStripSnapshot {
        calls: 3,
        ..ToolStripSnapshot::default()
    };
    for i in 1..=5 {
        let reply = format!(
            "DIRECTION: refine offline canyon candidate {i}\nFINDINGS:\n- Candidate {i} remains HOLD pending clearance. Nothing deployed; offline math passed. [evidence: file:engine.js:1]"
        );
        apply_reply_with_tools(&mut st, &reply, &tools);
        assert_eq!(st.hold_streak, i);
        if i >= 2 {
            assert!(
                st.stale_count >= i - 1,
                "HOLD streak >= 2 must accrue staleness despite file citations"
            );
            assert_eq!(
                st.momentum.streak, 0,
                "HOLD spiral must break fake momentum streak"
            );
        }
    }
    let why = anti_churn_pause_reason(&st).expect("5 consecutive HOLD iterations must pause");
    assert!(why.contains("5 consecutive undeployed/HOLD"), "{why}");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn micro_tweak_doorstep_tunnel_accrues_stall_and_breaks_momentum_without_false_positives() {
    let _env = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-micro-tunnel-{}-{}",
        std::process::id(),
        now_ms()
    ));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("arrival.py"), "# code\n").unwrap();

    let mut st = LoopState {
        workspace: Some(root.clone()),
        max_tunnel_streak: 8,
        ..LoopState::default()
    };
    let mut eng = crate::agent::harness::MomentumEngine::new();
    for _ in 0..18 {
        let _ = eng.observe_tool(true);
    }
    st.momentum = eng.snapshot();
    let tools = ToolStripSnapshot {
        calls: 4,
        ..ToolStripSnapshot::default()
    };

    // Warm up 3 distinct iterations on the same narrow entity, then spiral into sub-mm tweaks.
    let directions = [
        "Seed frame geometry and terrace arrival",
        "Check apron stone and terrace footing",
        "Measure threshold lip and terrace grade",
        "Shift terrace return 2.7 mm toward deck under ±5 mm placement tolerance",
        "Measure terrace spill at 160.2 mm and 54.32 cm³ retained volume",
        "Check terrace 0.988 µm root gap and 2.981 mm vs 2.982 mm water sheet",
        "Test terrace 20.2 mm vs 20.1 mm sliding stop clearance on v109",
        "Adjust terrace lip clearance by 0.5 mm under ±1 mm setback tolerance",
        "Recheck terrace return lap 5.1 mm with 1.2 mm shoulder clearance",
        "Verify terrace apron tolerance 0.3 mm across v111 probe",
        "Tune terrace sliding stop setback 19.9 mm under ±2 mm drift",
    ];
    for (idx, dir) in directions.iter().enumerate() {
        let reply = format!(
            "DIRECTION: {dir}\nFINDINGS:\n- Measured {idx}.5 mm clearance and ±1 mm tolerance on probe_v{n}.py [evidence: file:arrival.py:1]",
            n = 100 + idx
        );
        apply_reply_with_tools(&mut st, &reply, &tools);
    }
    assert!(
        st.tunnel_streak >= 8,
        "micro-tweak tunnel must climb, got {}",
        st.tunnel_streak
    );
    assert!(
        st.stale_count >= 5,
        "tunnel streak >= 4 must accrue staleness instead of resetting to 0, got {}",
        st.stale_count
    );
    assert_eq!(st.momentum.streak, 0, "micro-tunnel must break momentum");
    let why = anti_churn_pause_reason(&st).expect("8 consecutive tunnel iterations must pause");
    assert!(why.contains("micro-tweak/tunnel"), "{why}");

    // Macro breakthrough on an unrelated milestone resets tunnel_streak cleanly.
    apply_reply_with_tools(
        &mut st,
        "DIRECTION: Construct Venetian waterfront canal foundation and bridge network\nFINDINGS:\n- Implemented canal pile generator and bridge spans [evidence: file:arrival.py:1]",
        &tools,
    );
    assert_eq!(st.tunnel_streak, 0);
    assert_eq!(st.stale_count, 0);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn roam_and_apprenticeship_scratch_churn_does_not_count_as_candidate_code() {
    let _env = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-roam-scratch-{}-{}",
        std::process::id(),
        now_ms()
    ));
    let lab = root.join("arch-lab");
    let other = root.join("other-repo");
    std::fs::create_dir_all(lab.join("core")).unwrap();
    std::fs::create_dir_all(lab.join("roam/drafts/trial-120")).unwrap();
    std::fs::create_dir_all(lab.join("build/apprenticeship/trial-111")).unwrap();
    std::fs::create_dir_all(other.join("src")).unwrap();
    std::fs::write(lab.join("core/arch.py"), "# v1\n").unwrap();
    std::fs::write(other.join("src/lib.rs"), "// other\n").unwrap();

    for repo in [&lab, &other] {
        for args in [
            &["init", "-q"][..],
            &["config", "user.email", "test@example.com"],
            &["config", "user.name", "Test"],
            &["add", "."],
            &["commit", "-q", "-m", "seed"],
        ] {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(repo)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?} failed");
        }
    }

    let task = "Every iteration work only in arch-lab on real architecture";
    let fp1 = crate::agent::harness::candidate_source_fingerprint_for_task(&root, task)
        .expect("multi-repo parent should resolve named child repo arch-lab");

    // Writing roam/ and build/apprenticeship/ scratch scripts must NOT change candidate fingerprint.
    std::fs::write(lab.join("roam/drafts/trial-120/study.py"), "# scratch\n").unwrap();
    std::fs::write(
        lab.join("build/apprenticeship/trial-111/audit111.py"),
        "# scratch\n",
    )
    .unwrap();
    let fp2 = crate::agent::harness::candidate_source_fingerprint_for_task(&root, task).unwrap();
    assert_eq!(
        fp1, fp2,
        "roam/ and apprenticeship/ scratch files must not flip candidate_source_fingerprint"
    );

    // Editing real source in arch-lab/core/arch.py MUST change candidate fingerprint.
    std::fs::write(lab.join("core/arch.py"), "# v2 real vault\n").unwrap();
    let fp3 = crate::agent::harness::candidate_source_fingerprint_for_task(&root, task).unwrap();
    assert_ne!(fp2, fp3, "real source edit must flip candidate fingerprint");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn non_podrace_code_repo_blocks_scratch_mutation_spoofing_and_consecutive_passive_prose() {
    let _env = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-nonpodrace-passive-{}-{}",
        std::process::id(),
        now_ms()
    ));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join("roam/drafts")).unwrap();
    std::fs::write(root.join("src/engine.py"), "# v1\n").unwrap();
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

    let mut st = LoopState {
        podrace: false,
        workspace: Some(root.clone()),
        last_workspace_fingerprint: crate::agent::harness::workspace_activity_fingerprint(&root),
        last_candidate_fingerprint: crate::agent::harness::candidate_source_fingerprint(&root),
        ..LoopState::default()
    };
    assert!(st.last_candidate_fingerprint.is_some());

    // Iter 1: one recon/read-only iteration is permitted.
    apply_reply_with_tools(
        &mut st,
        "DIRECTION: inspect engine entry\nFINDINGS:\n- engine starts at line 1 [evidence: file:src/engine.py:1]",
        &ToolStripSnapshot {
            calls: 2,
            ..Default::default()
        },
    );
    assert_eq!(
        st.stale_count, 0,
        "single initial recon iteration is allowed"
    );

    // Seed fake OVERDRIVE momentum, then write ONLY to roam/ (scratch) + emit fresh file prose
    // + a `mutation:write_file` outcome action. None of those may reset staleness on iter 2+.
    let mut eng = crate::agent::harness::MomentumEngine::new();
    for _ in 0..18 {
        let _ = eng.observe_tool(true);
    }
    st.momentum = eng.snapshot();
    std::fs::write(root.join("roam/drafts/study.py"), "# offline draft 1\n").unwrap();
    apply_reply_with_tools(
        &mut st,
        "DIRECTION: audit second angle\nFINDINGS:\n- engine still clean on line 1 [evidence: file:src/engine.py:1]",
        &ToolStripSnapshot {
            calls: 3,
            outcome_actions: vec!["mutation:write_file:result=scratch1".into()],
            ..Default::default()
        },
    );
    assert_eq!(
        st.log.last().unwrap().novel_outcome_actions,
        0,
        "mutation:* actions with zero target code edits must not be credited"
    );
    assert_eq!(
        st.stale_count, 1,
        "consecutive passive reading + scratch writes must accrue staleness in non-podrace repos"
    );
    assert_eq!(
        st.momentum.streak, 0,
        "consecutive passive reading must break fake momentum"
    );

    // Iter 3: another passive iteration with a status poll still accrues staleness.
    std::fs::write(root.join("roam/drafts/study2.py"), "# offline draft 2\n").unwrap();
    apply_reply_with_tools(
        &mut st,
        "DIRECTION: audit third angle\nFINDINGS:\n- noticed another comment [evidence: file:src/engine.py:1]",
        &ToolStripSnapshot {
            calls: 3,
            outcome_actions: vec![
                "mutation:write_file:result=scratch2".into(),
                "outcome:shell:git status:result=abc".into(),
            ],
            ..Default::default()
        },
    );
    assert_eq!(st.stale_count, 2);

    // Iter 4: editing real target source resets staleness and stall_pivots.
    st.stall_pivots = 1;
    std::fs::write(root.join("src/engine.py"), "# v2 real feature\n").unwrap();
    apply_reply_with_tools(
        &mut st,
        "DIRECTION: ship real engine update\nFINDINGS:\n- added real feature [evidence: file:src/engine.py:1]",
        &ToolStripSnapshot {
            calls: 2,
            ..Default::default()
        },
    );
    assert!(st.log.last().unwrap().candidate_code_changed);
    assert_eq!(st.stale_count, 0);
    assert_eq!(st.stall_pivots, 0);

    let _ = std::fs::remove_dir_all(&root);
}
