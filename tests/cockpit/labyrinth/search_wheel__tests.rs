use super::*;
use crate::drive::labyrinth::{self, initialize, load, observe_iteration, observe_measurement};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn eval_point(id: &str, score: f64, comps: &[(&str, f64)]) -> EvalPoint {
    let mut components = BTreeMap::new();
    for &(k, v) in comps {
        components.insert(k.to_string(), v);
    }
    EvalPoint {
        id: id.to_string(),
        score,
        components,
        idea: format!("idea-{id}"),
        evidence_sha256: Some("a".repeat(64)),
        elapsed_ms: Some(1200),
        passed: true,
    }
}

fn scratch_workspace() -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "angel-search-wheel-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn wheel_transitions_across_clock_budget_requests_plateau_and_cycles() {
    let cfg = WheelConfig::default();
    let baseline = [eval_point(
        "e01",
        1500.0,
        &[("work", 1000.0), ("width", 150.0)],
    )];
    let refs: Vec<&EvalPoint> = baseline.iter().collect();

    // Even without a recorded local best yet, elapsed clock still rotates off Stance 1
    // instead of trapping remote-scored or proof-bound runs in BIG_LEAP_ARCHITECT forever.
    let no_best_early = decide_wheel(
        false,
        &[],
        &[],
        Direction::Lower,
        &WheelQuery {
            elapsed_secs: Some(900.0),
            ..Default::default()
        },
        cfg,
    );
    assert_eq!(no_best_early.stance, 1);
    assert_eq!(no_best_early.stance_name, "BIG_LEAP_ARCHITECT");

    let no_best_late = decide_wheel(
        false,
        &[],
        &[],
        Direction::Lower,
        &WheelQuery {
            elapsed_secs: Some(5000.0),
            ..Default::default()
        },
        cfg,
    );
    assert_eq!(no_best_late.stance, 2);
    assert_eq!(no_best_late.stance_name, "PARETO_COMPOUNDER");
    assert!(no_best_late.secs_to_next > 0.0);

    let no_best_finisher = decide_wheel(
        false,
        &[],
        &[],
        Direction::Lower,
        &WheelQuery {
            elapsed_secs: Some(8000.0),
            ..Default::default()
        },
        cfg,
    );
    assert_eq!(no_best_finisher.stance, 3);
    assert_eq!(no_best_finisher.stance_name, "SOLO_REPLAY_FINISHER");

    let rendered = render_podrace_directive(&analyze_series(
        &[],
        Direction::Lower,
        &WheelQuery {
            elapsed_secs: Some(900.0),
            ..Default::default()
        },
        cfg,
    ));
    assert!(
        !rendered.contains("1.5%"),
        "rendered podrace directive must never inject a hardcoded 1.5% gain floor: {rendered}"
    );

    // Leg 1 (< 3600s, ample budget & requests) -> Stance 1.
    let leg1 = decide_wheel(
        true,
        &refs,
        &[],
        Direction::Lower,
        &WheelQuery {
            elapsed_secs: Some(900.0),
            budget_left_pct: Some(0.85),
            req_left_pct: Some(0.80),
            req_left: Some(400),
            ..Default::default()
        },
        cfg,
    );
    assert_eq!(leg1.stance, 1);
    assert_eq!(leg1.cycle, 1);
    assert!(!leg1.early_plateau_promoted);

    // Unified min(usd_left_pct, req_left_pct) triggers Stance 2 when request quota crosses 65%.
    let req_s2 = decide_wheel(
        true,
        &refs,
        &[],
        Direction::Lower,
        &WheelQuery {
            elapsed_secs: Some(1200.0),
            budget_left_pct: Some(0.90),
            req_left_pct: Some(0.60),
            req_left: Some(300),
            ..Default::default()
        },
        cfg,
    );
    assert_eq!(req_s2.stance, 2);
    assert_eq!(req_s2.stance_name, "PARETO_COMPOUNDER");
    assert_eq!(req_s2.min_bank_gain_pct, 0.2);

    // Remaining requests <= solo_final_reqs (115) triggers Stance 3 Solo Replay Finisher.
    let req_s3 = decide_wheel(
        true,
        &refs,
        &[],
        Direction::Lower,
        &WheelQuery {
            elapsed_secs: Some(4200.0),
            budget_left_pct: Some(0.45),
            req_left_pct: Some(0.23),
            req_left: Some(110),
            ..Default::default()
        },
        cfg,
    );
    assert_eq!(req_s3.stance, 3);
    assert_eq!(req_s3.stance_name, "SOLO_REPLAY_FINISHER");
    assert!(req_s3.is_finite_last_cycle);

    // Cycle 2 rollover resets cleanly back to Stance 1.
    let cycle2 = decide_wheel(
        true,
        &refs,
        &[],
        Direction::Lower,
        &WheelQuery {
            elapsed_secs: Some(11_100.0),
            ..Default::default()
        },
        cfg,
    );
    assert_eq!(cycle2.cycle, 2);
    assert_eq!(cycle2.stance, 1);
}

#[test]
fn plateau_early_promotes_stance1_to_stance2_only_after_maturation() {
    let cfg = WheelConfig::default();
    let series = [
        eval_point("e01", 1000.0, &[("work", 1000.0), ("width", 100.0)]),
        eval_point("e02", 995.0, &[("work", 995.0), ("width", 100.0)]),
        eval_point("e03", 990.0, &[("work", 990.0), ("width", 100.0)]),
        eval_point("e04", 986.0, &[("work", 986.0), ("width", 100.0)]),
        eval_point("e05", 983.0, &[("work", 983.0), ("width", 100.0)]),
    ];
    let refs: Vec<&EvalPoint> = series.iter().collect();
    let lagging = find_lagging_factors(&refs, Direction::Lower, Some(983.0), cfg);
    assert!(
        lagging
            .iter()
            .any(|f| f.component == "width" && f.kind == "stagnant"),
        "width stayed flat at 100 across 5 evals: {lagging:?}"
    );

    // Too early (10m elapsed, 10% spent) -> stays in Stance 1 to mature.
    let premature = decide_wheel(
        true,
        &refs,
        &lagging,
        Direction::Lower,
        &WheelQuery {
            elapsed_secs: Some(600.0),
            budget_left_pct: Some(0.90),
            ..Default::default()
        },
        cfg,
    );
    assert_eq!(premature.stance, 1);
    assert!(!premature.early_plateau_promoted);

    // Matured (46m elapsed >= 45m) -> promotes early into Stance 2.
    let promoted = decide_wheel(
        true,
        &refs,
        &lagging,
        Direction::Lower,
        &WheelQuery {
            elapsed_secs: Some(2760.0),
            budget_left_pct: Some(0.80),
            ..Default::default()
        },
        cfg,
    );
    assert_eq!(promoted.stance, 2);
    assert!(promoted.early_plateau_promoted);
}

#[test]
fn pareto_frontier_detects_unfused_competitive_component_wins_and_ignores_outliers() {
    let cfg = WheelConfig::default();
    let series = vec![
        // Global champion: 1369M = 1063k * 1288
        eval_point(
            "e01",
            1_369_400_312.0,
            &[("avg_toffoli", 1_063_199.0), ("peak_qubits", 1288.0)],
        ),
        // Competitive Pareto win on peak_qubits (1.015x overall score, 1260 < 1288!)
        eval_point(
            "e02",
            1_390_000_000.0,
            &[("avg_toffoli", 1_103_174.0), ("peak_qubits", 1260.0)],
        ),
        // Non-competitive outlier (1.25x overall score) must NOT pollute live Pareto frontier.
        eval_point(
            "e03",
            1_715_000_000.0,
            &[("avg_toffoli", 1_715_000.0), ("peak_qubits", 1000.0)],
        ),
    ];
    let report = analyze_series(&series, Direction::Lower, &WheelQuery::default(), cfg);
    assert_eq!(report.best.as_ref().unwrap().id, "e01");
    assert_eq!(report.unfused_pareto.len(), 1);
    assert_eq!(report.unfused_pareto[0].component, "peak_qubits");
    assert_eq!(report.unfused_pareto[0].eval_id, "e02");
    assert!((report.unfused_pareto[0].value - 1260.0).abs() < 1e-6);
    assert!(
        report
            .pareto_frontier
            .iter()
            .all(|rec| rec.eval_id != "e03"),
        "non-competitive outlier leaked into live Pareto frontier: {:?}",
        report.pareto_frontier
    );
}

#[test]
fn labyrinth_map_hunt_and_context_surface_recorded_measurements_cleanly() {
    let root = scratch_workspace();
    initialize(&root).unwrap();
    let task = "optimize coupled circuit metric";
    let route = json!({"harness": "angel-test", "model": "gpt-6.2-sol"});

    let rows = [
        ("r1", 1400.0, 1000.0, 140.0, true),
        ("r2", 1360.0, 970.0, 140.2, true),
        ("r3", 1380.0, 1030.0, 134.0, true), // competitive Pareto win on width (134 < 140.2)
        ("r4", 1350.0, 960.0, 140.6, true),  // new champion, but width regressed > 2% vs 134!
        ("r5", 900.0, 500.0, 90.0, false),   // failed eval must be ignored for best/pareto
    ];
    for (idx, (id, score, work, width, passed)) in rows.into_iter().enumerate() {
        let receipt_sha = format!("{:0>64x}", idx + 1);
        let obs = json!({
            "id": id,
            "task": task,
            "idea": format!("prototype {id}"),
            "approach": "benchmark-local",
            "passed": passed,
            "source_sha256": "b".repeat(64),
            "receipt_sha256": receipt_sha,
            "evidence_sha256": "c".repeat(64),
            "benchmark_receipt": {
                "direction": "lower",
                "elapsed_ms": 500,
                "report": {
                    "score": score,
                    "components": {
                        "work": work,
                        "width": width
                    }
                }
            }
        });
        observe_measurement(&root, &obs, &route).unwrap();
    }

    let map = load(&root).unwrap().unwrap();
    let hunt = map.hunt(
        Some(task),
        &WheelQuery {
            lane: Some(3),
            elapsed_secs: Some(4000.0),
            ..Default::default()
        },
    );
    assert_eq!(hunt["valid_evaluations"], 4);
    assert_eq!(hunt["evaluations_total"], 5);
    assert_eq!(hunt["best"]["id"], "r4");
    assert_eq!(hunt["wheel"]["stance_name"], "PARETO_COMPOUNDER");
    assert!(
        hunt["unfused_pareto"]
            .as_array()
            .unwrap()
            .iter()
            .any(|u| u["component"] == "width" && u["eval_id"] == "r3"),
        "expected unfused width win from r3: {hunt}"
    );
    assert!(
        hunt["lagging_factors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["component"] == "width" && f["kind"] == "regressed"),
        "expected width regression alert vs r3: {hunt}"
    );
    assert!(
        hunt["lane_charter"]
            .as_str()
            .unwrap()
            .contains("CROSS-LANE SYNTHESIZER")
    );

    // Plan embeds the hunt block automatically when measured evals exist.
    let plan = map.plan(Some(task), 4);
    assert!(plan["selection"].is_null() && plan["authority"].is_null());
    assert_eq!(plan["hunt"]["best"]["id"], "r4");

    // Context injects compact hunt_signals when unfused Pareto / lagging alerts exist.
    observe_iteration(&root, "loop", task, &["baseline measured".into()], &[]).unwrap();
    let ctx = labyrinth::context(&root, task);
    assert!(
        ctx.contains("hunt_signals"),
        "expected hunt_signals in context: {ctx}"
    );
    assert!(ctx.contains("width"));

    // Command surface `/labyrinth hunt` works end-to-end.
    let cli_out = labyrinth::command(&root, Some("hunt --lane 2 --elapsed-secs 4000")).unwrap();
    let cli_json: Value = serde_json::from_str(&cli_out).unwrap();
    assert_eq!(cli_json["wheel"]["stance_name"], "PARETO_COMPOUNDER");
    assert_eq!(cli_json["lane"], 2);

    // LabyrinthTool `"hunt"` action works end-to-end.
    let tool = crate::agent::tools::labyrinth::LabyrinthTool::new(root.clone());
    let tool_out = crate::agent::harness::Tool::call(
        &tool,
        &json!({"action": "hunt", "task": task, "lane": 3, "req_left": 90}),
    )
    .unwrap();
    let tool_json: Value = serde_json::from_str(&tool_out).unwrap();
    assert_eq!(tool_json["wheel"]["stance_name"], "SOLO_REPLAY_FINISHER");
    assert_eq!(tool_json["best"]["id"], "r4");

    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn builder_solving_rhythm_cycles_three_phases_and_rotates_four_breakout_stages() {
    // Cycle 1: Opening Anchor -> Build & Compound -> Verify, Ship & Graduate.
    let s1 = render_builder_solving_rhythm(BuilderRhythmState {
        iteration: 0,
        pivot: 2,
        tunnel_warn: 4,
        hold_warn: 2,
        ..Default::default()
    });
    assert!(
        s1.contains("Cycle #1 · Phase 1/3: BIG_LEAP / ARCHITECTURE · step 1/6"),
        "{s1}"
    );
    assert!(s1.contains("Opening Anchor"), "{s1}");
    assert!(!s1.contains("breakout"), "{s1}");

    let s2 = render_builder_solving_rhythm(BuilderRhythmState {
        iteration: 2,
        pivot: 2,
        ..Default::default()
    });
    assert!(
        s2.contains("Cycle #1 · Phase 2/3: BUILD & COMPOUND · step 3/6"),
        "{s2}"
    );

    let s3 = render_builder_solving_rhythm(BuilderRhythmState {
        iteration: 4,
        pivot: 2,
        ..Default::default()
    });
    assert!(
        s3.contains("Cycle #1 · Phase 3/3: VERIFY, SHIP & GRADUATE · step 5/6"),
        "{s3}"
    );
    assert!(s3.contains("GRADUATE"), "{s3}");

    // Cycle 2 rolls cleanly into Cycle Structural Reset instead of repeating Opening Anchor.
    let c2 = render_builder_solving_rhythm(BuilderRhythmState {
        iteration: 6,
        pivot: 2,
        ..Default::default()
    });
    assert!(
        c2.contains("Cycle #2 · Phase 1/3: BIG_LEAP / ARCHITECTURE · step 1/6"),
        "{c2}"
    );
    assert!(c2.contains("Cycle Structural Reset"), "{c2}");

    // Breakout rotates deterministically across all 4 structural stages on stall/tunnel/hold.
    let stages: Vec<String> = (1..=4)
        .map(|k| {
            render_builder_solving_rhythm(BuilderRhythmState {
                iteration: 12,
                stall_pivots: k,
                pivot: 2,
                tunnel_warn: 4,
                hold_warn: 2,
                ..Default::default()
            })
        })
        .collect();
    assert!(stages[0].contains("stage 1/4") && stages[0].contains("DECOMPOSE & GAP AUDIT"));
    assert!(stages[1].contains("stage 2/4") && stages[1].contains("CLEAN-SLATE REDESIGN"));
    assert!(stages[2].contains("stage 3/4") && stages[2].contains("CORE SUBSYSTEM UPGRADE"));
    assert!(stages[3].contains("stage 4/4") && stages[3].contains("INTEGRATE, SHIP & GRADUATE"));
    assert!(
        stages
            .iter()
            .all(|s| s.contains("Clean-slate structural breakout"))
    );
}
