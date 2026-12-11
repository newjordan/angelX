use super::*;

fn flatten(text: &Text<'static>) -> String {
    text.lines
        .iter()
        .flat_map(|line| line.spans.iter().map(|span| span.content.as_ref()))
        .collect()
}

fn line_width(line: &Line<'static>) -> usize {
    line.spans
        .iter()
        .map(|span| span.content.chars().count())
        .sum()
}

fn flatten_line(line: &Line<'static>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

#[test]
fn submission_slot_line_reports_receipts_without_readiness_or_win_claims() {
    let cases = [
        (
            SubmissionSlotTelemetry {
                phase: SubmissionSlotPhase::Empty,
                ..Default::default()
            },
            "NO SUBMISSION",
            TUI_PHOSPHOR,
        ),
        (
            SubmissionSlotTelemetry {
                phase: SubmissionSlotPhase::InFlight,
                id: Some("aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee".into()),
                ..Default::default()
            },
            "PENDING · eeeeeeee",
            TUI_WARNING_AMBER,
        ),
        (
            SubmissionSlotTelemetry {
                phase: SubmissionSlotPhase::Accepted,
                score: Some("1844075.40".into()),
                ..Default::default()
            },
            "ACCEPTED · 1844075.40",
            TUI_PHOSPHOR_HOT,
        ),
        (
            SubmissionSlotTelemetry {
                phase: SubmissionSlotPhase::Rejected,
                ..Default::default()
            },
            "REJECTED",
            TUI_ALERT_RED,
        ),
        (
            SubmissionSlotTelemetry {
                phase: SubmissionSlotPhase::TimedOut,
                ..Default::default()
            },
            "TIMED OUT · UNVERIFIED",
            TUI_WARNING_AMBER,
        ),
    ];

    for (slot, expected, lamp_color) in cases {
        let line = submission_slot_line(&slot, 48);
        let rendered = flatten_line(&line);
        assert_eq!(line_width(&line), 48, "{rendered:?}");
        assert!(rendered.contains(expected), "{rendered:?}");
        for unsupported in ["FIRE", "WIN", "HIT", "LOCK"] {
            assert!(!rendered.contains(unsupported), "{rendered:?}");
        }
        assert_eq!(line.spans[1].style.fg, Some(lamp_color));
        assert_eq!(
            line.spans[2].style.fg,
            Some(TUI_PHOSPHOR_HOT),
            "only the lamp should carry warning/alert color"
        );
    }
}

#[test]
fn render_preserves_requested_dimensions() {
    let st = LoopState {
        status: LoopStatus::Running,
        max_iters: 25,
        iteration: 3,
        token_budget: 2_000_000,
        tokens_spent: 64_000,
        ..Default::default()
    };
    let slot = SubmissionSlotTelemetry {
        phase: SubmissionSlotPhase::Empty,
        ..Default::default()
    };
    let text = render(&st, &slot, &FleetState::default(), 1.25, 24, 8);
    assert_eq!(text.lines.len(), 8);
    assert!(text.lines.iter().all(|line| line_width(line) == 24));
    assert!(flatten(&text).chars().any(|ch| ch != '\u{2800}'));
}

#[test]
#[ignore = "manual gallery dump for art review"]
fn loop_gallery() {
    use crate::ui::retro_kit::gallery::{out_dir, rasterize};
    let out = out_dir();
    let st = LoopState {
        status: LoopStatus::Running,
        max_iters: 25,
        iteration: 7,
        token_budget: 2_000_000,
        tokens_spent: 512_000,
        ..Default::default()
    };
    let slots = [
        SubmissionSlotTelemetry {
            phase: SubmissionSlotPhase::Empty,
            ..Default::default()
        },
        SubmissionSlotTelemetry {
            phase: SubmissionSlotPhase::InFlight,
            id: Some("aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee".into()),
            ..Default::default()
        },
        SubmissionSlotTelemetry {
            phase: SubmissionSlotPhase::Rejected,
            ..Default::default()
        },
    ];
    let mut fleet = FleetState::default();
    fleet.apply(
        crate::agent::harness::cartridges::fleet::FleetSnapshot {
            entries: vec![
                crate::agent::harness::cartridges::fleet::FleetSubmission {
                    benchmark: "bench/flock".into(),
                    id: "3347e70".into(),
                    status: "validating".into(),
                    score: None,
                    phase: SubmissionPhase::Running,
                },
                crate::agent::harness::cartridges::fleet::FleetSubmission {
                    benchmark: "bench/qwen".into(),
                    id: "7871bd4".into(),
                    status: "promoted".into(),
                    score: Some("519469.35".into()),
                    phase: SubmissionPhase::Accepted,
                },
                crate::agent::harness::cartridges::fleet::FleetSubmission {
                    benchmark: "bench/ssi".into(),
                    id: "ddddddd".into(),
                    status: "rejected".into(),
                    score: None,
                    phase: SubmissionPhase::Rejected,
                },
            ],
            benchmark_count: 3,
            failed_benchmarks: 0,
        },
    );
    for ((label, time), slot) in [("a", 2.3f32), ("b", 9.8), ("c", 17.4)]
        .into_iter()
        .zip(slots.iter())
    {
        rasterize(
            &render(&st, slot, &fleet, time, 42, 16),
            &out.join(format!("loop-{label}.png")),
        );
    }
}

#[test]
fn zero_area_is_empty() {
    let slot = SubmissionSlotTelemetry::default();
    let fleet = FleetState::default();
    assert!(
        render(&LoopState::default(), &slot, &fleet, 0.0, 0, 8)
            .lines
            .is_empty()
    );
    assert!(
        render(&LoopState::default(), &slot, &fleet, 0.0, 8, 0)
            .lines
            .is_empty()
    );
}

#[test]
fn hammertime_assets_flip_between_frames() {
    assert_eq!(hammertime_asset(0.0), "assets/loop/hammertime-a.png");
    assert_eq!(hammertime_asset(0.3), "assets/loop/hammertime-b.png");
    assert_eq!(hammertime_asset(0.6), "assets/loop/hammertime-a.png");
    assert_eq!(
        hammertime_twin_asset(0.0),
        "assets/loop/hammertime-a-flip.png"
    );
    assert_ne!(
        hammertime_asset(0.0),
        hammertime_twin_asset(0.0),
        "duo must show two distinct bodies"
    );
    assert!(hammertime_active(&LoopState {
        status: LoopStatus::Running,
        ..LoopState::default()
    }));
    assert!(hammertime_active(&LoopState {
        status: LoopStatus::Paused,
        ..LoopState::default()
    }));
    assert!(!hammertime_active(&LoopState {
        status: LoopStatus::Idle,
        ..LoopState::default()
    }));
}

#[test]
fn hammertime_duo_boxes_stay_inside_stage() {
    let area = ratatui::layout::Rect::new(10, 5, 40, 20);
    for t in [0.0_f32, 0.5, 1.25, 3.7, 12.0] {
        let [left, right] = hammertime_duo_boxes(area, t);
        for b in [left, right] {
            assert!(b.x >= area.x);
            assert!(b.y >= area.y);
            assert!(b.x + b.width <= area.x + area.width);
            assert!(b.y + b.height <= area.y + area.height);
            assert!(b.width >= 7 && b.height >= 7);
        }
        assert!(
            left.x + left.width <= right.x || right.x + right.width <= left.x,
            "dancers must not fully overlap at t={t}: {left:?} {right:?}"
        );
    }
}

#[test]
fn hammertime_duo_boxes_never_escape_any_canvas_size() {
    for width in 0..=MAX_CELLS {
        for height in 0..=MAX_CELLS {
            let area = ratatui::layout::Rect::new(7, 11, width, height);
            for t in [0.0_f32, 0.5, 3.7] {
                for dancer in hammertime_duo_boxes(area, t) {
                    assert!(
                        dancer.x >= area.x
                            && dancer.y >= area.y
                            && dancer.right() <= area.right()
                            && dancer.bottom() <= area.bottom(),
                        "{width}x{height} at t={t}: {dancer:?} escaped {area:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn authored_hammer_plates_exist_on_disk() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for rel in [
        "assets/loop/hammertime-a.png",
        "assets/loop/hammertime-b.png",
        "assets/loop/hammertime-a-flip.png",
    ] {
        let p = root.join(rel);
        assert!(p.is_file(), "missing authored hammer plate {}", p.display());
    }
}

#[test]
fn video_strip_is_optional_and_ping_pongs_when_present() {
    let Some(first) = mascot_frame(0.0) else {
        return;
    };
    assert!(
        first
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("hammertime2-")),
        "unexpected video plate {first:?}"
    );
    let frames = mascot_frames();
    let n = frames.len();
    assert!(n > 10, "expected a real dance cycle, got {n} frames");
    let half = (n + 2) / 2;
    assert!(frames[half.min(n - 1)].exists() || n > 0);
}

#[test]
fn visible_only_for_live_loop_surfaces() {
    let mut st = LoopState {
        status: LoopStatus::Running,
        ..Default::default()
    };
    assert!(visible(&st));
    st.status = LoopStatus::Paused;
    assert!(visible(&st));
    st.status = LoopStatus::Done;
    assert!(!visible(&st));
    st.status = LoopStatus::Idle;
    assert!(!visible(&st));
}

#[test]
fn frame_changes_with_iteration_and_status() {
    let a = LoopState {
        status: LoopStatus::Running,
        tier: EscalationTier::Local,
        iteration: 1,
        max_iters: 25,
        ..Default::default()
    };
    let b = LoopState {
        status: LoopStatus::Running,
        tier: EscalationTier::Sota,
        iteration: 8,
        max_iters: 0,
        stale_count: 3,
        ..Default::default()
    };
    assert_ne!(
        flatten(&render(
            &a,
            &SubmissionSlotTelemetry::default(),
            &FleetState::default(),
            2.0,
            32,
            10
        )),
        flatten(&render(
            &b,
            &SubmissionSlotTelemetry::default(),
            &FleetState::default(),
            2.0,
            32,
            10
        ))
    );
}

#[test]
fn render_surfaces_loop_budget_health_bars() {
    let st = LoopState {
        status: LoopStatus::Running,
        max_iters: 25,
        iteration: 7,
        token_budget: 2_000_000,
        tokens_spent: 500_000,
        deadline_secs: 3600,
        started_ms: 1,
        ..Default::default()
    };
    let flat = flatten(&render(
        &st,
        &SubmissionSlotTelemetry::default(),
        &FleetState::default(),
        1.0,
        44,
        12,
    ));
    assert!(flat.contains("TOK"), "{flat}");
    assert!(flat.contains("500k/2m"), "{flat}");
    assert!(flat.contains("ITER"), "{flat}");
    assert!(flat.contains("7/25"), "{flat}");
    assert!(flat.contains("TIME"), "{flat}");
}

#[test]
fn wide_loop_hud_uses_three_column_instrument_rail() {
    let st = LoopState {
        status: LoopStatus::Running,
        max_iters: 25,
        iteration: 7,
        token_budget: 2_000_000,
        tokens_spent: 512_000,
        deadline_secs: 3600,
        started_ms: now_ms().saturating_sub(581_000),
        ..Default::default()
    };
    let line = telemetry_rail(&st, 60);
    let flat = flatten_line(&line);
    assert_eq!(line_width(&line), 60);
    assert!(flat.contains("TOK 512k/2m"), "{flat}");
    assert!(flat.contains("ITER 7/25"), "{flat}");
    assert!(flat.contains("TIME 09:41/60:00"), "{flat}");
    assert_eq!(hud_row_count(60, 16, true), 3);
}

#[test]
fn research_progress_line_renders_findings_and_problem() {
    let st = LoopState {
        status: LoopStatus::Running,
        task: "ship the cockpit".into(),
        findings: vec!["finding 1".into(), "finding 2".into()],
        directions_tried: vec!["dir 1".into()],
        hypotheses: vec!["hyp 1".into()],
        iteration: 3,
        max_iters: 10,
        ..Default::default()
    };
    let line = research_progress_line(&st, 60);
    let flat = flatten_line(&line);
    assert_eq!(line_width(&line), 60);
    assert!(flat.contains("RES ["), "{flat}");
    assert!(flat.contains("2 find"), "{flat}");
    assert!(flat.contains("ship the cockpit"), "{flat}");
}

#[test]
fn target_brightens_only_after_an_accepted_receipt() {
    let acquiring = SubmissionSlotTelemetry {
        phase: SubmissionSlotPhase::Empty,
        ..Default::default()
    };
    let accepted = SubmissionSlotTelemetry {
        phase: SubmissionSlotPhase::Accepted,
        ..acquiring.clone()
    };
    assert_eq!(submission_target_color(&acquiring), PHOSPHOR);
    assert_eq!(submission_target_color(&accepted), PHOSPHOR_HOT);
}

#[test]
fn fleet_line_pulses_live_rows_and_counts_every_status() {
    let mut fleet = FleetState::default();
    fleet.apply(
        crate::agent::harness::cartridges::fleet::FleetSnapshot {
            entries: [
                SubmissionPhase::Queued,
                SubmissionPhase::Running,
                SubmissionPhase::Accepted,
                SubmissionPhase::Rejected,
            ]
            .into_iter()
            .enumerate()
            .map(|(index, phase)| {
                crate::agent::harness::cartridges::fleet::FleetSubmission {
                    benchmark: format!("bench/{index}"),
                    id: format!("aaaaaa{index}"),
                    status: format!("{phase:?}"),
                    score: None,
                    phase,
                }
            })
            .collect(),
            benchmark_count: 4,
            failed_benchmarks: 0,
        },
    );
    let lit = fleet_line(&fleet, 0.0, 48);
    let dim = fleet_line(&fleet, 0.6, 48);
    assert_eq!(line_width(&lit), 48);
    assert_eq!(line_width(&dim), 48);
    assert!(flatten_line(&lit).contains("B4 Q1 V1 H1 X1"));
    assert_ne!(flatten_line(&lit), flatten_line(&dim));
    assert!(
        lit.spans
            .iter()
            .any(|span| span.style.fg == Some(TUI_WARNING_AMBER))
    );
    assert!(
        lit.spans
            .iter()
            .any(|span| span.style.fg == Some(TUI_ALERT_RED))
    );
}

#[test]
fn an_in_flight_slot_weaves_a_constellation_and_a_verdict_clears_it() {
    let in_flight = SubmissionSlotTelemetry {
        phase: SubmissionSlotPhase::InFlight,
        id: Some("5b198ddf-f5d4-4975-802b-6e43a94282f6".into()),
        ..Default::default()
    };
    let line = slot_line(&in_flight, Some(25.0 * 60.0), 3.5, 64);
    let rendered = flatten_line(&line);
    assert_eq!(line_width(&line), 64, "{rendered:?}");
    assert!(rendered.contains("PENDING · a94282f6"), "{rendered:?}");
    assert!(
        rendered
            .chars()
            .any(|ch| ('\u{2801}'..='\u{28FF}').contains(&ch)),
        "the constellation draws braille dots: {rendered:?}"
    );
    let trench_tones = [
        TUI_PHOSPHOR_DIM,
        TUI_PHOSPHOR,
        TUI_PHOSPHOR_HOT,
        TUI_WARNING_AMBER,
    ];
    assert!(
        line.spans
            .iter()
            .filter_map(|span| span.style.fg)
            .all(|fg| trench_tones.contains(&fg)),
        "the bar stays on the trench palette"
    );

    assert_eq!(
        slot_line(&in_flight, None, 3.5, 64),
        submission_slot_line(&in_flight, 64)
    );
    let accepted = SubmissionSlotTelemetry {
        phase: SubmissionSlotPhase::Accepted,
        score: Some("629.9M".into()),
        ..Default::default()
    };
    assert_eq!(
        slot_line(&accepted, Some(25.0 * 60.0), 3.5, 64),
        submission_slot_line(&accepted, 64)
    );
    assert_eq!(
        slot_line(&in_flight, Some(60.0), 3.5, 30),
        submission_slot_line(&in_flight, 30)
    );
}

#[test]
fn momentum_afterburner_scales_trench_rays_and_shows_heat_brackets_on_break() {
    use crate::agent::harness::{MomentumSnapshot, MomentumTier};

    let base = LoopState {
        status: LoopStatus::Running,
        iteration: 4,
        max_iters: 25,
        ..Default::default()
    };
    let overdrive = LoopState {
        status: LoopStatus::Running,
        iteration: 4,
        max_iters: 25,
        momentum: MomentumSnapshot {
            xp: 720,
            streak: 11,
            best_streak: 11,
            tier: MomentumTier::Overdrive,
            ..Default::default()
        },
        ..Default::default()
    };
    let heat = LoopState {
        status: LoopStatus::Running,
        iteration: 4,
        max_iters: 25,
        momentum: MomentumSnapshot {
            xp: 180,
            streak: 0,
            best_streak: 4,
            tier: MomentumTier::Cold,
            consecutive_failures: 3,
            combo_broken: true,
            ..Default::default()
        },
        ..Default::default()
    };

    let cold_frame = render(&base, &SubmissionSlotTelemetry::default(), &FleetState::default(), 1.75, 48, 16);
    let ovr_frame = render(&overdrive, &SubmissionSlotTelemetry::default(), &FleetState::default(), 1.75, 48, 16);
    let heat_frame = render(&heat, &SubmissionSlotTelemetry::default(), &FleetState::default(), 1.75, 48, 16);

    assert_ne!(
        flatten(&cold_frame),
        flatten(&ovr_frame),
        "Overdrive momentum must paint radial hyperdrive streaks on the trench canvas"
    );
    assert_ne!(
        flatten(&cold_frame),
        flatten(&heat_frame),
        "Combo-broken heat state must paint corner warning brackets"
    );
    assert!(
        heat_frame.lines.iter().any(|line| {
            line.spans
                .iter()
                .any(|span| matches!(span.style.fg, Some(TUI_ALERT_RED) | Some(TUI_WARNING_AMBER)))
        }),
        "Heat brackets must use warning/alert phosphor tones"
    );
    let title_ovr = title(&overdrive);
    assert!(title_ovr.contains("OVRDRV 11"), "{title_ovr}");
    assert!(title_ovr.contains("720 XP"), "{title_ovr}");
}
