//! Actual-App desired-contract controls. No provider or submission is invoked;
//! real correlated tool events simulate successful execution receipts.
use super::*;
use crate::agent::harness::{ExecutionOutcome, ToolEventId, ToolOutcome, VerificationOutcome};
use crate::drive::loop_ctl::{LoopState, LoopStatus};
use crate::ui::toolstrip::{ToolStrip, ToolStripSnapshot};

fn receipt(command: &str, result: &str) -> ToolStripSnapshot {
    let mut strip = ToolStrip::default();
    let id = ToolEventId("owned-simulated-execution".into());
    strip.call_event(id.clone(), "shell", command);
    strip.result_event(
        &id,
        "shell",
        result,
        ToolOutcome {
            execution: ExecutionOutcome::Succeeded,
            verification: VerificationOutcome::NotApplicable,
        },
    );
    strip.snapshot()
}

fn submit(id: usize) -> ToolStripSnapshot {
    receipt(
        "board submit candidate.c --note-file submission.md",
        &format!("submission {id} accepted"),
    )
}

fn with_loop(check: impl FnOnce(&mut App, &std::path::Path)) {
    let _lock = env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-receipt-novelty-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(root.clone());
    let workspace = root.join("workspace");
    std::fs::create_dir(&workspace).unwrap();
    assert!(
        std::process::Command::new("git")
            .args(["init", "--quiet"])
            .arg(&workspace)
            .status()
            .unwrap()
            .success()
    );
    std::fs::write(
        workspace.join("candidate.c"),
        "int kernel(void) { return 1; }\n",
    )
    .unwrap();
    std::fs::write(workspace.join("submission.md"), "fixed baseline\n").unwrap();
    let _file = TestEnvGuard::set("ANGEL_LOOP_FILE", root.join("loop.json").to_str().unwrap());
    let _goal = TestEnvGuard::set("ANGEL_GOAL_FILE", root.join("goal.json").to_str().unwrap());
    let _mirror = TestEnvGuard::unset("ANGEL_LOOP_STATE_DIR");
    let mut app = crate::seed_preview_app();
    app.terminal_focused = false;
    app.loop_ctl = LoopState {
        status: LoopStatus::Running,
        task: "improve measured kernel performance using a discriminating local check before official evaluation".into(),
        workspace: Some(workspace.clone()),
        podrace: true,
        stall_stop: 20,
        pivot: 20,
        ..Default::default()
    };
    check(&mut app, &workspace);
}

fn harvest(app: &mut App, tools: ToolStripSnapshot) {
    app.loop_harvest_with_tools("DIRECTION: evaluate the candidate".into(), tools);
}

#[test]
fn unchanged_candidate_new_submission_id_is_activity_without_stagnation_reset() {
    with_loop(|app, workspace| {
        let bytes = std::fs::read(workspace.join("candidate.c")).unwrap();
        harvest(app, submit(829));
        app.loop_ctl.stale_count = 2;
        let tier = app.loop_ctl.tier;
        harvest(app, submit(830));
        assert_eq!(std::fs::read(workspace.join("candidate.c")).unwrap(), bytes);
        assert!(!app.loop_ctl.log.last().unwrap().workspace_changed);
        assert_eq!(
            app.loop_ctl.submissions, 2,
            "both actual receipts remain accounted"
        );
        assert_eq!(
            app.loop_ctl.status,
            LoopStatus::Running,
            "useful work continues; no tool dispatch is exercised here"
        );
        assert_eq!(app.loop_ctl.tier, tier, "no automatic model escalation");
        let prompt = app
            .loop_iteration_convo()
            .pop()
            .unwrap()
            .content
            .to_string();
        assert!(
            prompt.contains(&crate::agent::harness::book::d45_iteration::RECEIPT.cells()),
            "next action must preserve the repeat ban and request a comparison: {prompt}"
        );
        assert_eq!(
            app.loop_ctl.stale_count, 3,
            "a new server ID does not establish productive novelty"
        );
    });
}

#[test]
fn same_receipt_replay_neither_double_counts_nor_resets_stagnation() {
    with_loop(|app, _| {
        harvest(app, submit(829));
        app.loop_ctl.stale_count = 2;
        harvest(app, submit(829));
        assert_eq!(app.loop_ctl.submissions, 1);
        assert_eq!(app.loop_ctl.stale_count, 3);
        assert_eq!(app.loop_ctl.status, LoopStatus::Running);
    });
}

#[test]
fn changed_candidate_submission_is_activity_without_proven_improvement() {
    with_loop(|app, workspace| {
        harvest(app, submit(829));
        app.loop_ctl.stale_count = 2;
        std::fs::write(
            workspace.join("candidate.c"),
            "int kernel(void) { return 2; }\n",
        )
        .unwrap();
        harvest(app, submit(830));
        assert!(app.loop_ctl.log.last().unwrap().workspace_changed);
        assert_eq!(app.loop_ctl.submissions, 2);
        assert_eq!(
            app.loop_ctl.stale_count, 3,
            "changed source and accepted submission are not proof of objective improvement"
        );
        assert_eq!(app.loop_ctl.status, LoopStatus::Running);
    });
}

#[test]
fn changing_only_submission_note_does_not_mint_candidate_progress() {
    with_loop(|app, workspace| {
        harvest(app, submit(829));
        app.loop_ctl.stale_count = 2;
        let bytes = std::fs::read(workspace.join("candidate.c")).unwrap();
        std::fs::write(
            workspace.join("submission.md"),
            "redraw unchanged frontier\n",
        )
        .unwrap();
        harvest(app, submit(830));
        assert_eq!(std::fs::read(workspace.join("candidate.c")).unwrap(), bytes);
        assert!(
            app.loop_ctl.log.last().unwrap().workspace_changed,
            "fixture catches the broader workspace-hash shortcut"
        );
        assert_eq!(app.loop_ctl.submissions, 2);
        assert_eq!(app.loop_ctl.stale_count, 3);
    });
}

#[test]
fn failed_turn_with_new_unchanged_submission_receipt_keeps_stagnation() {
    with_loop(|app, _| {
        harvest(app, submit(829));
        app.loop_ctl.stale_count = 2;
        app.loop_harvest_error_with_tools(
            "owned synthetic end-of-turn failure".into(),
            submit(830),
        );
        assert_eq!(app.loop_ctl.submissions, 2);
        assert_eq!(app.loop_ctl.status, LoopStatus::Running);
        assert_eq!(app.loop_ctl.stale_count, 3);
    });
}

#[test]
fn failed_turn_status_poll_is_activity_without_candidate_progress() {
    with_loop(|app, _| {
        harvest(app, submit(829));
        app.loop_ctl.stale_count = 2;
        let tools = receipt("board status 829", "submission 829 still queued");
        assert!(tools.verified_outcome_actions.is_empty());
        app.loop_harvest_error_with_tools("owned synthetic end-of-turn failure".into(), tools);
        assert_eq!(app.loop_ctl.submissions, 1);
        assert_eq!(app.loop_ctl.status, LoopStatus::Running);
        assert_eq!(app.loop_ctl.stale_count, 3);
    });
}

#[test]
fn failed_turn_successful_measurement_keeps_evidence_without_improvement_credit() {
    with_loop(|app, _| {
        harvest(app, submit(829));
        app.loop_ctl.stale_count = 2;
        app.loop_harvest_error_with_tools(
            "owned synthetic end-of-turn failure".into(),
            receipt("./benchmark.sh candidate.c", "score=1.25"),
        );
        assert_eq!(app.loop_ctl.measured_candidates, 1);
        assert_eq!(app.loop_ctl.stale_count, 3);
        assert_eq!(app.loop_ctl.status, LoopStatus::Running);
    });
}

#[test]
fn ordinary_loop_retains_non_competition_outcome_accounting() {
    with_loop(|app, _| {
        harvest(app, submit(829));
        app.loop_ctl.podrace = false;
        app.loop_ctl.stale_count = 2;
        app.loop_harvest_error_with_tools(
            "owned synthetic end-of-turn failure".into(),
            receipt("board status 829", "submission 829 still queued"),
        );
        assert_eq!(app.loop_ctl.stale_count, 0);
        assert_eq!(app.loop_ctl.status, LoopStatus::Running);
    });
}

#[test]
fn competitive_prompt_preserves_repeat_ban_before_first_receipt() {
    with_loop(|app, _| {
        let prompt = app
            .loop_iteration_convo()
            .pop()
            .unwrap()
            .content
            .to_string();
        let podrace = crate::agent::harness::book::er_loop::PODRACE;
        assert!(prompt.contains(&podrace.cells()), "{prompt}");
        let pages = podrace.sub().pages.join(" ");
        assert!(pages.contains("Never resubmit unchanged code"));
        assert!(
            pages.contains("Run only required checks"),
            "required validation remains explicit"
        );
        assert!(
            pages.contains("distinct validated submission"),
            "legitimate distinct submissions stay"
        );
    });
}

#[test]
fn periodic_soft_pivot_preserves_objective_staleness_and_continuation() {
    with_loop(|app, _| {
        app.loop_ctl.stall_stop = 3;
        app.loop_ctl.pivot = 3;
        let tier = app.loop_ctl.tier;
        app.loop_ctl.stale_count = 2;
        harvest(app, submit(829));
        assert_eq!(app.loop_ctl.stale_count, 3);
        assert_eq!(app.loop_ctl.status, LoopStatus::Running);
        assert_eq!(app.loop_ctl.tier, tier);
        assert!(app.loop_ctl.wake_at.is_some());
        assert_eq!(
            app.loop_ctl.loop_note,
            Some(crate::agent::harness::book::d45_iteration::PODRACE_STALL.cells())
        );
        harvest(app, submit(830));
        assert_eq!(app.loop_ctl.stale_count, 4);
        assert_eq!(
            app.loop_ctl.last_setback,
            Some(crate::agent::harness::book::d45_iteration::RECEIPT.cells()),
            "pivot must remain periodic, not fire on every later turn"
        );
    });
}

#[test]
fn podrace_repeated_dry_run_without_submit_fires_overdue_and_resets_on_submit() {
    with_loop(|app, _| {
        app.loop_ctl.dry_run_limit = 2;
        let dry = |n: usize| {
            receipt(
                "yukon submit --dry-run --dependencies-file deps.json --note-file note.md",
                &format!("preflight ok {n}"),
            )
        };
        harvest(app, dry(1));
        assert_eq!(app.loop_ctl.dry_runs_since_submission, 1);
        assert_eq!(app.loop_ctl.submissions, 0);
        let p1 = app.loop_iteration_convo().pop().unwrap().content.to_string();
        assert!(
            !p1.contains("Repeated submit --dry-run"),
            "single dry-run must not trigger stall: {p1}"
        );

        harvest(app, dry(2));
        assert_eq!(app.loop_ctl.dry_runs_since_submission, 2);
        assert!(
            app.loop_ctl
                .last_setback
                .as_deref()
                .is_some_and(|s| s.contains(crate::agent::harness::book::d45_iteration::SUBMIT_DUE)
                    && s.contains("dry_runs=2")),
            "second dry-run without submit must trigger SUBMIT_DUE setback: {:?}",
            app.loop_ctl.last_setback
        );
        let p2 = app.loop_iteration_convo().pop().unwrap().content.to_string();
        assert!(
            p2.contains(&crate::agent::harness::book::ou_checkpoints::OVERDUE.cells()),
            "OVERDUE checkpoint must ride on repeated dry-run: {p2}"
        );
        assert!(
            p2.contains("Repeated submit --dry-run (2x)"),
            "actionable dry-run directive must ride: {p2}"
        );

        harvest(app, submit(901));
        assert_eq!(app.loop_ctl.submissions, 1);
        assert_eq!(app.loop_ctl.dry_runs_since_submission, 0);
        let p3 = app.loop_iteration_convo().pop().unwrap().content.to_string();
        assert!(
            !p3.contains("Repeated submit --dry-run"),
            "real submission must clear dry-run stall: {p3}"
        );
    });
}

#[test]
fn podrace_wall_clock_submission_sla_fires_with_zero_local_measurements() {
    with_loop(|app, _| {
        app.loop_ctl.submission_sla_secs = 2_700;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        app.loop_ctl.started_ms = now.saturating_sub(3_000_000);
        app.loop_ctl.last_submission_ms = app.loop_ctl.started_ms;

        harvest(app, receipt("ssh mini swift build -c release", "Build complete"));
        assert_eq!(app.loop_ctl.measured_candidates, 0);
        assert_eq!(app.loop_ctl.submissions, 0);
        assert!(
            app.loop_ctl
                .last_setback
                .as_deref()
                .is_some_and(|s| s.contains(crate::agent::harness::book::d45_iteration::SUBMIT_DUE)
                    && s.contains("elapsed_min=")),
            "remote-scored track with 0 local measurements must still fire wall-clock SUBMIT_DUE: {:?}",
            app.loop_ctl.last_setback
        );
        let prompt = app.loop_iteration_convo().pop().unwrap().content.to_string();
        assert!(
            prompt.contains(&crate::agent::harness::book::ou_checkpoints::OVERDUE.cells()),
            "OVERDUE checkpoint must fire on wall-clock SLA: {prompt}"
        );
        assert!(
            prompt.contains("Wall-clock submission SLA reached"),
            "remote-scored SLA guidance must ride: {prompt}"
        );

        harvest(app, submit(902));
        assert_eq!(app.loop_ctl.submissions, 1);
        let after = app.loop_iteration_convo().pop().unwrap().content.to_string();
        assert!(
            !after.contains("Wall-clock submission SLA reached"),
            "live submission must re-arm the wall-clock SLA: {after}"
        );
    });
}

#[test]
fn podrace_embeds_live_search_wheel_and_comp_engineering_contract_from_shell_measurements() {
    with_loop(|app, _| {
        let p0 = app.loop_iteration_convo().pop().unwrap().content.to_string();
        assert!(
            p0.contains("## Search Wheel (Cycle #1 · BIG_LEAP_ARCHITECT"),
            "podrace must embed Search Wheel even before any Labyrinth map exists: {p0}"
        );
        assert!(
            p0.contains("## Competition engineering contract"),
            "podrace must embed the competition engineering contract: {p0}"
        );

        let mut snap = ToolStripSnapshot::default();
        let rec = "measured:yukon run:result=sha1".to_string();
        snap.verified_outcome_actions.push(rec.clone());
        snap.measurement_results
            .push(crate::ui::toolstrip::MeasurementResult {
                receipt: rec,
                excerpt: r#"{"score": 880077970, "qubits": 1226, "toffoli": 717845}"#.into(),
                elapsed_ms: Some(1400),
            });
        app.loop_harvest_with_tools("measured baseline".into(), snap);
        assert_eq!(
            app.loop_ctl.measured_candidates_log[0].local_score,
            Some(880_077_970.0),
            "measurement score must be auto-parsed from shell excerpt"
        );

        app.loop_ctl.stale_count = app.loop_ctl.pivot + 1;
        let p1 = app.loop_iteration_convo().pop().unwrap().content.to_string();
        assert!(
            p1.contains("best=880077970.000000"),
            "Search Wheel must reflect shell-measured best score: {p1}"
        );
        assert!(
            p1.contains("Recovery: Clean-slate structural sprint"),
            "stalled podrace must activate 4-stage clean-slate recovery: {p1}"
        );
    });
}

#[test]
fn comp_mode_enables_mid_turn_clock_checkpoints() {
    let _guard = crate::tests::env_lock();
    let _contract = crate::tests::TestEnvGuard::unset("ANGEL_TASK_ENGINEERING_CONTRACT");
    let prev = crate::drive::comp_mode::enabled();
    crate::drive::comp_mode::set(true);
    let mut idx = 0;
    let note = crate::agent::harness::elapsed_clock_checkpoint_note(900, false, &mut idx);
    crate::drive::comp_mode::set(prev);
    assert!(
        note.as_deref()
            .is_some_and(|n| n.contains("[clock: 15m elapsed") && n.contains("competition checkpoint")),
        "comp mode must emit mid-turn clock checkpoint at 15m: {note:?}"
    );
}

#[test]
fn compact_url_cooldown_suppresses_dead_endpoint_spam() {
    let _guard = crate::tests::env_lock();
    let _url = crate::tests::TestEnvGuard::set("ANGEL_COMPACT_URL", "http://127.0.0.1:1/v1");
    crate::agent::harness::note_compact_url_success();
    assert!(crate::agent::harness::compaction_summarizer().is_some());
    crate::agent::harness::note_compact_url_failure();
    assert!(
        crate::agent::harness::compaction_summarizer().is_none(),
        "failed ANGEL_COMPACT_URL must cool down instead of spamming every hop"
    );
    crate::agent::harness::note_compact_url_success();
    assert!(crate::agent::harness::compaction_summarizer().is_some());
}

#[test]
fn competition_closeout_gate_blocks_premature_handoff_and_unverified_edits() {
    let shrincs_handoff = "I wrote the Shrincs handoff. The candidate is 648 program bytes smaller \
        than the last confirmed leader, but Solution.lean still exports the baseline. \
        No verifier score, no upload, no win. I did not launch another build or submission.";
    assert!(
        crate::agent::harness::competition_closeout_block_reason(shrincs_handoff, false, false)
            .is_some(),
        "premature Shrincs handoff reply must be withheld in-turn"
    );
    assert!(
        crate::agent::harness::competition_closeout_block_reason(
            "Checked PackedHandoff lemma.",
            true,
            true
        )
        .is_some(),
        "unverified mid-candidate edits must be withheld in-turn rather than wiping context"
    );
    assert!(
        crate::agent::harness::competition_closeout_block_reason(
            "Verified 880,012,000 (9024/9024 shots pass) and submitted 89b33f7.",
            true,
            false
        )
        .is_none(),
        "verified and submitted completion must pass through"
    );
}

#[test]
fn response_replay_opaque_reasoning_marks_hop_as_reasoned() {
    let stub = crate::agent::openai_codex::ResponseReplay::test_stub();
    assert!(
        stub.has_reasoning(),
        "opaque encrypted_content reasoning item must count as reasoned so SilenceGuard does not spam Responses API seats"
    );
}

#[test]
fn toolstrip_unwraps_timeout_nice_taskset_time_and_env_wrappers() {
    let mut strip = ToolStrip::default();
    for (id, cmd, out) in [
        ("c1", "timeout 120s ./benchmark.sh", "score: 880077970"),
        ("c2", "nice -n 10 ./benchmark.sh", "score: 1147.35"),
        (
            "c3",
            "/usr/bin/time -f '%es' nice -n 10 ./benchmark.sh",
            "score: 1148.10",
        ),
        ("c4", "taskset -c 0-9 ./benchmark.sh", "score: 188710147328"),
        ("c5", "env FOO=1 ./benchmark.sh", "score: 1.4317"),
        (
            "c6",
            "timeout 60 yukon submit --dry-run --track full",
            "Submission dry run passed",
        ),
        (
            "c7",
            "timeout 120 yukon submit --track full",
            "Submission queued",
        ),
    ] {
        let tid = ToolEventId(id.into());
        strip.call_event(tid.clone(), "shell", cmd);
        strip.result_event(
            &tid,
            "shell",
            out,
            ToolOutcome {
                execution: ExecutionOutcome::Succeeded,
                verification: VerificationOutcome::NotApplicable,
            },
        );
    }
    let snap = strip.snapshot();
    assert_eq!(
        snap.dry_run_submissions, 1,
        "timeout-wrapped dry-run submit must increment dry_run_submissions"
    );
    assert!(
        snap.verified_outcome_actions
            .iter()
            .filter(|a| a.starts_with("measured:"))
            .count()
            >= 5,
        "wrapped ./benchmark.sh runs must all count as measured receipts: {:?}",
        snap.verified_outcome_actions
    );
    assert!(
        snap.verified_outcome_actions
            .iter()
            .any(|a| a.starts_with("submitted:")),
        "timeout-wrapped live submit must count as a submitted receipt: {:?}",
        snap.verified_outcome_actions
    );
}

#[test]
fn compact_url_cooldown_single_flight_probe_on_expiry() {
    let _guard = crate::tests::env_lock();
    let _url = crate::tests::TestEnvGuard::set("ANGEL_COMPACT_URL", "http://127.0.0.1:1/v1");
    crate::agent::harness::arm_compact_url_expired_for_test();
    assert!(
        crate::agent::harness::compaction_summarizer().is_some(),
        "first caller after cooldown expiry must claim the single-flight probe lease"
    );
    assert!(
        crate::agent::harness::compaction_summarizer().is_none(),
        "concurrent peers must stay on fallback while the single-flight probe lease is active"
    );
    crate::agent::harness::note_compact_url_success();
    assert!(crate::agent::harness::compaction_summarizer().is_some());
}

#[test]
fn momentum_engine_tracks_tiers_bounties_fast_pivot_and_clean_ship() {
    let _guard = crate::tests::env_lock();
    let _fb = crate::tests::TestEnvGuard::unset("ANGEL_REWARD_FEEDBACK");
    let mut eng = crate::agent::harness::MomentumEngine::new();
    assert_eq!(eng.snapshot().tier, crate::agent::harness::MomentumTier::Cold);
    assert!(eng.snapshot().hud_tag().is_empty());

    // First mutation unlocks FIRST_STRIKE and enters Spark.
    assert!(eng.observe_mutation().is_none());
    assert!(eng.snapshot().bounties.contains(&"FIRST_STRIKE".to_string()));
    assert_eq!(eng.snapshot().tier, crate::agent::harness::MomentumTier::Spark);

    // First passing verifier unlocks VERIFIED_GREEN and bumps breakthrough_seq.
    let before_seq = eng.snapshot().breakthrough_seq;
    let cue = eng.observe_verifier(true);
    assert!(
        cue.as_deref()
            .is_some_and(|s| s.contains("VERIFIED_GREEN") && s.contains("LOCKED IN")),
        "first green verifier must announce VERIFIED_GREEN and tier transition: {cue:?}"
    );
    assert!(eng.snapshot().breakthrough_seq > before_seq);
    assert_eq!(
        eng.snapshot().tier,
        crate::agent::harness::MomentumTier::LockedIn
    );

    // Two consecutive failures reset streak and emit a sharp pivot cue once.
    assert!(eng.observe_verifier(false).is_none());
    let reset = eng.observe_verifier(false);
    assert!(
        reset
            .as_deref()
            .is_some_and(|s| s.contains("STREAK RESET") && s.contains("FAST_PIVOT")),
        "two consecutive failures must emit STREAK RESET pivot cue: {reset:?}"
    );
    assert!(eng.snapshot().combo_broken);
    assert!(eng.snapshot().hud_tag().contains("HEAT"));

    // Editing cleanly after <=2 red failures awards FAST_PIVOT.
    let pivot = eng.observe_mutation();
    assert!(
        pivot
            .as_deref()
            .is_some_and(|s| s.contains("FAST_PIVOT")),
        "targeted edit after red run must award FAST_PIVOT: {pivot:?}"
    );

    // Passing after red awards CLEAN_RECOVERY and restores streak.
    let rec = eng.observe_verifier(true);
    assert!(
        rec.as_deref()
            .is_some_and(|s| s.contains("CLEAN_RECOVERY")),
        "red->green recovery must unlock CLEAN_RECOVERY: {rec:?}"
    );
    assert!(!eng.snapshot().combo_broken);
    assert_eq!(eng.snapshot().recoveries, 1);

    // Clean ship unlocks CLEAN_SHIP once.
    assert!(eng.observe_clean_ship());
    assert!(!eng.observe_clean_ship());
    assert!(eng.snapshot().bounties.contains(&"CLEAN_SHIP".to_string()));
}

#[test]
fn headless_deferral_gate_catches_user_prompts_without_blocking_real_answers() {
    let crack_7z = "`secrets.7z` is encrypted. I didn\u{2019}t create `/app/solution.txt`. \
        Provide the archive password or the extracted file so I can write the word.";
    assert!(
        crate::agent::harness::headless_deferral_block_reason(crack_7z).is_some(),
        "asking an absent user for the password in headless task mode must be caught"
    );
    assert!(
        crate::agent::harness::headless_deferral_block_reason(
            "Extracted secrets/secret_file.txt and wrote the verified password to /app/solution.txt."
        )
        .is_none(),
        "completed factual summary must not be blocked"
    );
}

#[test]
fn unattended_loop_normalization_avoids_interactive_loop_card_exit() {
    assert_eq!(
        crate::drive::unattended::normalize_unattended_loop_start("endless optimize kernels"),
        "now optimize kernels"
    );
    assert_eq!(
        crate::drive::unattended::normalize_unattended_loop_start("podrace win shrincs"),
        "podrace now win shrincs"
    );
    assert_eq!(
        crate::drive::unattended::normalize_unattended_loop_start("podrace now win shrincs"),
        "podrace now win shrincs"
    );
    assert_eq!(
        crate::drive::unattended::normalize_unattended_loop_start("fix all tests"),
        "now fix all tests"
    );
}

#[test]
fn dotmax_momentum_shaders_render_nonempty_braille_for_all_states() {
    let mut strip = ToolStrip::default();
    let mut snap = crate::agent::harness::MomentumSnapshot::default();

    // Thinking uses QuantumLoom
    let (think_row, think_tone) =
        crate::ui::toolstrip::bar_row_with_momentum(&strip, 24, 1.5, false, &snap, None);
    assert_eq!(think_tone, crate::ui::toolstrip::BarTone::Thinking);
    assert_eq!(think_row.chars().count(), 24);
    assert!(think_row.chars().any(|c| ('\u{2800}'..='\u{28FF}').contains(&c)));

    // BreakthroughBurst overrides with celebratory shockwave
    let (burst_row, burst_tone) =
        crate::ui::toolstrip::bar_row_with_momentum(&strip, 24, 2.0, false, &snap, Some(0.45));
    assert_eq!(burst_tone, crate::ui::toolstrip::BarTone::Breakthrough);
    assert_eq!(burst_row.chars().count(), 24);
    assert!(burst_row.chars().any(|c| c != '\u{2800}'));

    // HeatPulse activates on combo_broken + >=2 failures
    snap.combo_broken = true;
    snap.consecutive_failures = 2;
    let (heat_row, heat_tone) =
        crate::ui::toolstrip::bar_row_with_momentum(&strip, 24, 2.5, false, &snap, None);
    assert_eq!(heat_tone, crate::ui::toolstrip::BarTone::Heat);
    assert_eq!(heat_row.chars().count(), 24);

    // StreakSurge activates when working at LockedIn+ momentum
    snap.combo_broken = false;
    snap.consecutive_failures = 0;
    snap.streak = 7;
    snap.tier = crate::agent::harness::MomentumTier::OnFire;
    let tid = ToolEventId("work-1".into());
    strip.call_event(tid, "shell", "cargo build --release");
    let (surge_row, surge_tone) =
        crate::ui::toolstrip::bar_row_with_momentum(&strip, 24, 3.0, false, &snap, None);
    assert_eq!(
        surge_tone,
        crate::ui::toolstrip::BarTone::Momentum(crate::agent::harness::MomentumTier::OnFire)
    );
    assert_eq!(surge_row.chars().count(), 24);
}

#[test]
fn loop_binary_identity_resolves_real_executable_sha256_outside_git() {
    let id = crate::drive::loop_ctl::loop_binary_identity();
    assert_eq!(
        id.sha256.len(),
        64,
        "loop_binary_identity must resolve a real 64-hex executable sha256 instead of 'unbound': {:?}",
        id
    );
    assert!(id.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
}

#[test]
fn podrace_submission_unlocks_frontier_breakthrough_and_surfaces_in_search_wheel() {
    with_loop(|app, _| {
        let mut snap = ToolStripSnapshot::default();
        snap.verified_outcome_actions
            .push("submitted:yukon submit:result=win1".into());
        app.loop_harvest_with_tools("shipped candidate".into(), snap);
        assert!(
            app.loop_ctl
                .momentum
                .bounties
                .contains(&"FRONTIER_BREAKTHROUGH".to_string()),
            "novel submission must unlock FRONTIER_BREAKTHROUGH: {:?}",
            app.loop_ctl.momentum
        );
        assert!(app.loop_ctl.momentum.xp >= 150);
        let prompt = app.loop_iteration_convo().pop().unwrap().content.to_string();
        assert!(
            prompt.contains("Momentum:") && prompt.contains("FRONTIER_BREAKTHROUGH"),
            "Search Wheel prompt must carry persistent loop momentum across iterations: {prompt}"
        );
    });
}

#[test]
fn non_git_workspace_activity_fingerprint_detects_shell_writes_without_breaking_git_fingerprint() {
    let dir = std::env::temp_dir().join(format!(
        "angel-nongit-activity-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(crate::agent::harness::workspace_fingerprint(&dir), None);
    let before = crate::agent::harness::workspace_activity_fingerprint(&dir)
        .expect("non-git workspace must still produce a fast activity fingerprint");
    std::fs::write(dir.join("solution.txt"), "cracked-secret\n").unwrap();
    let after = crate::agent::harness::workspace_activity_fingerprint(&dir).unwrap();
    assert_ne!(
        before, after,
        "creating a file in a non-git container must advance workspace_activity_fingerprint"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn momentum_engine_avoids_spam_and_respects_reward_feedback_killswitch() {
    let _guard = crate::tests::env_lock();
    let _fb = crate::tests::TestEnvGuard::unset("ANGEL_REWARD_FEEDBACK");

    let mut eng = crate::agent::harness::MomentumEngine::new();
    // Repeated mundane tool calls must stay silent until crossing OnFire (streak 6) and Overdrive (streak 10).
    let mut emitted = 0usize;
    for _ in 0..12 {
        if eng.observe_tool(true).is_some() {
            emitted += 1;
        }
    }
    assert_eq!(
        emitted, 2,
        "12 routine successful tool calls must emit at most 2 milestone cues (OnFire + Overdrive)"
    );
    // Repeated consecutive failures must emit HEAT/RESET only once, not nag every failure.
    assert!(eng.observe_tool(false).is_none());
    assert!(eng.observe_tool(false).is_some());
    assert!(eng.observe_tool(false).is_none());
    assert!(eng.observe_tool(false).is_none());

    // Setting ANGEL_REWARD_FEEDBACK=0 silences model cues while preserving live UI telemetry.
    let _off = crate::tests::TestEnvGuard::set("ANGEL_REWARD_FEEDBACK", "0");
    let mut muted = crate::agent::harness::MomentumEngine::new();
    assert!(muted.observe_mutation().is_none());
    assert!(muted.observe_verifier(true).is_none());
    assert!(muted.observe_breakthrough("new leader").is_none());
    assert!(
        !muted.clean_ship_gate_message().contains("CLEAN_SHIP"),
        "muted clean_ship_gate_message must omit gamified XP phrasing"
    );
    let snap = muted.snapshot();
    assert!(snap.xp > 0 && snap.streak >= 5);
    assert!(
        !snap.hud_tag().is_empty(),
        "UI momentum telemetry must stay live even when model cues are muted"
    );
    assert_eq!(snap.spark_gauge().chars().count(), 5);
    let max_snap = crate::agent::harness::MomentumSnapshot {
        xp: 900,
        streak: 10,
        tier: crate::agent::harness::MomentumTier::Overdrive,
        ..Default::default()
    };
    assert_eq!(max_snap.spark_gauge(), "⣿⣿⣿⣿⣿");
    let heat_snap = crate::agent::harness::MomentumSnapshot {
        xp: 120,
        consecutive_failures: 2,
        combo_broken: true,
        ..Default::default()
    };
    assert_eq!(heat_snap.spark_gauge(), "⠛⠒⠛⠒⠛");
}

#[test]
fn podrace_no_edit_breaker_fires_after_two_zero_mutation_iterations() {
    with_loop(|app, _| {
        let empty = ToolStripSnapshot::default();
        app.loop_harvest_with_tools("checked organizer tests".into(), empty.clone());
        let after_one = app.loop_iteration_convo().pop().unwrap().content.to_string();
        assert!(
            !after_one.contains("[PODRACE NO-EDIT BREAKER]"),
            "single audit iteration must not prematurely trip no-edit breaker"
        );
        app.loop_harvest_with_tools("checked fixture tests again".into(), empty);
        let after_two = app.loop_iteration_convo().pop().unwrap().content.to_string();
        assert!(
            after_two.contains("[PODRACE NO-EDIT BREAKER]"),
            "two consecutive zero-edit/zero-measurement competition iterations must inject no-edit breaker: {after_two}"
        );
    });
}

#[test]
fn podrace_novel_outcome_actions_prevent_false_no_edit_breaker_and_omit_hardcoded_1_5_pct() {
    with_loop(|app, _| {
        let mut active = ToolStripSnapshot {
            calls: 2,
            ..Default::default()
        };
        active
            .outcome_actions
            .push("outcome:shell:ssh casper compile.sh:result=abc1".into());
        app.loop_harvest_with_tools("checked NativeFourth6410 on casper".into(), active);

        let mut active2 = ToolStripSnapshot {
            calls: 2,
            ..Default::default()
        };
        active2
            .outcome_actions
            .push("outcome:shell:ssh casper compile.sh:result=def2".into());
        app.loop_harvest_with_tools("checked NativeFourthSupply6410 on casper".into(), active2);

        let prompt = app.loop_iteration_convo().pop().unwrap().content.to_string();
        assert!(
            !prompt.contains("[PODRACE NO-EDIT BREAKER]"),
            "iterations with novel build/check outcomes must not trip no-edit breaker: {prompt}"
        );
        assert!(
            !prompt.contains("1.5%"),
            "podrace prompt must not inject a hardcoded 1.5% gain floor: {prompt}"
        );
    });
}

#[test]
fn nested_git_wrapper_workspace_fingerprint_detects_child_repo_edits() {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let wrapper = std::env::temp_dir().join(format!(
        "angel-nested-git-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&wrapper);
    let child = wrapper.join("proximity-prize");
    let deep = child.join("a/b/c/d/e");
    std::fs::create_dir_all(&deep).unwrap();
    let status = std::process::Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(&child)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .status()
        .unwrap();
    assert!(status.success());

    // Wrapper itself is not a git repo, so git-only fingerprint is None,
    // while workspace_activity_fingerprint tracks edits inside the nested child repo.
    assert_eq!(crate::agent::harness::workspace_fingerprint(&wrapper), None);
    let before = crate::agent::harness::workspace_activity_fingerprint(&wrapper)
        .expect("nested git wrapper must produce an activity fingerprint");
    std::fs::write(deep.join("Theorem.lean"), "theorem t : True := trivial\n").unwrap();
    let after = crate::agent::harness::workspace_activity_fingerprint(&wrapper).unwrap();
    assert_ne!(
        before, after,
        "editing a deep file inside a nested git repo must advance workspace_activity_fingerprint"
    );
    let _ = std::fs::remove_dir_all(&wrapper);
}

#[test]
fn toolstrip_recognizes_ssh_wrapped_replay_evaluate_leanchecker_and_run_mode_verifiers() {
    let mut strip = ToolStrip::default();
    for (id, cmd, out) in [
        (
            "m1",
            "timeout 600 ssh -o BatchMode=yes casper 'cd ~/comps/snarks && bash reports/replay-binary-hermite.sh src.tar p.diff out'",
            r#"{"score": 106.24}"#,
        ),
        (
            "m2",
            "python3 /usr/local/bin/evaluate --json /tmp/e013",
            r#"{"score": 121821456}"#,
        ),
        (
            "m3",
            "ssh casper 'cd ~/comps/snarks && leanchecker ProximityPrize.SubmissionBinaryLower'",
            "score: 64.10",
        ),
        (
            "m4",
            "bash scripts/eval.sh --strict",
            "score: 64.10",
        ),
        (
            "m5",
            "python3 scripts/run.py --mode dev --out .work/iter72",
            r#"{"status":"completed","score":121821456}"#,
        ),
        (
            "m6",
            "eval 'echo hello'",
            "hello",
        ),
        (
            "m7",
            "python3 scripts/run.py --help",
            "usage: run.py",
        ),
    ] {
        let tid = ToolEventId(id.into());
        strip.call_event(tid.clone(), "shell", cmd);
        strip.result_event(
            &tid,
            "shell",
            out,
            ToolOutcome {
                execution: ExecutionOutcome::Succeeded,
                verification: VerificationOutcome::NotApplicable,
            },
        );
    }
    let snap = strip.snapshot();
    let measured_count = snap
        .verified_outcome_actions
        .iter()
        .filter(|a| a.starts_with("measured:"))
        .count();
    assert_eq!(
        measured_count, 5,
        "timeout+ssh replay, evaluate, leanchecker, eval.sh, and scripts/run.py --mode must count as measured (while bare `eval` and `--help` must not): {:?}",
        snap.verified_outcome_actions
    );
}
