//! The Orrery's pure geometry: panels, leans, segments, depth rows and
//! pulses, without a window. The layer assembly itself is glass-gated
//! and covered below when the feature runs.

use crate::agent::harness::{GraphFaninTruth, GraphNodePhase, GraphNodeSnap, GraphRunPhase, GraphSnapshot};
use crate::ui::orrery::{
    Grid, MAX_EDGES, MAX_LAYERS, MAX_NODES, Panel, leaned_point, node_depths, node_positions,
    phase_color, pulse_at, ribbon_points, segment_rect, tilted_rect,
};

fn node(id: &str, deps: &[&str], phase: GraphNodePhase) -> GraphNodeSnap {
    GraphNodeSnap {
        id: id.to_string(),
        deps: deps.iter().map(|d| d.to_string()).collect(),
        persona: "seeker".into(),
        club: "round".into(),
        grant: "none".into(),
        pool: None,
        pool_limit: None,
        lease_id: None,
        phase,
        elapsed_ms: 0,
        retries: 0,
        gate: None,
        output_chars: 0,
    }
}

fn snapshot(nodes: Vec<GraphNodeSnap>, phase: GraphRunPhase) -> GraphSnapshot {
    GraphSnapshot {
        episode_id: "e1".into(),
        workspace_key_sha256: String::new(),
        graph: "round".into(),
        task: "test the orrery".into(),
        phase,
        nodes,
        events: Vec::new(),
        final_answer: None,
        error: None,
        elapsed_ms: 0,
        fanin: GraphFaninTruth::default(),
        incomplete_reason: None,
    }
}

#[test]
fn the_panel_hides_on_small_grids_and_fits_large_ones() {
    assert_eq!(Panel::for_grid(Grid { width: 540, height: 1000 }), None);
    assert_eq!(Panel::for_grid(Grid { width: 1440, height: 525 }), None);
    let grid = Grid { width: 1440, height: 1000 };
    let panel = Panel::for_grid(grid).expect("a roomy window floats one");
    assert!((panel.x + panel.w - (1440.0 - 24.0)).abs() < 1e-4);
    assert!((panel.y - 110.0).abs() < 1e-4);
    assert!(panel.w <= 38.0 * 12.0 && panel.h <= 17.0 * 25.0);
    let content = panel.content();
    assert!(content.x > panel.x && content.y > panel.y);
    assert!(content.x + content.w < panel.x + panel.w);
    assert!(content.y + content.h < panel.y + panel.h);
}

#[test]
fn a_leaned_rect_keeps_its_size_and_turns_its_centre() {
    let centre = [50.0, 10.0];
    let rect = [46.0, 6.0, 8.0, 4.0];
    let ([x, y, w, h], angle) = tilted_rect(rect, centre);
    let want = leaned_point([rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0], centre);
    assert!((x + w / 2.0 - want[0]).abs() < 1e-4 && (y + h / 2.0 - want[1]).abs() < 1e-4);
    assert_eq!(angle, crate::ui::orrery::TILT);
    assert_eq!((w, h), (rect[2], rect[3]), "a lean never resizes a rect");
    let square = [centre[0] - 5.0, centre[1] - 5.0, 10.0, 10.0];
    let ([x, y, w, h], _) = tilted_rect(square, centre);
    assert!((x + w / 2.0 - centre[0]).abs() < 1e-4 && (y + h / 2.0 - centre[1]).abs() < 1e-4);
}

#[test]
fn a_lean_in_cells_turns_in_pixels() {
    let unit = (12.0, 25.0);
    let centre = [20.0, 10.0];
    let rect = [30.0, 12.0, 4.0, 2.0];
    let ([x, y, w, h], _) = crate::ui::orrery::tilted_rect_in(rect, centre, unit);
    let px = |r: [f32; 4]| [r[0] * unit.0, r[1] * unit.1, r[2] * unit.0, r[3] * unit.1];
    let (want, _) = tilted_rect(px(rect), [centre[0] * unit.0, centre[1] * unit.1]);
    let got = px([x, y, w, h]);
    for i in 0..4 {
        assert!((got[i] - want[i]).abs() < 1e-3, "{got:?} vs {want:?}");
    }
}

#[test]
fn a_segment_spans_its_endpoints_at_its_slope() {
    let (rect, angle) = segment_rect([10.0, 5.0], [20.0, 5.0], 0.07);
    assert!((rect[2] - 10.0).abs() < 1e-4, "length across");
    assert!((rect[3] - 0.07).abs() < 1e-4, "thickness across");
    assert!((rect[0] + rect[2] / 2.0 - 15.0).abs() < 1e-4, "midway");
    assert!(angle.abs() < 1e-4, "flat");
    let (rect, angle) = segment_rect([0.0, 0.0], [0.0, 8.0], 0.07);
    assert!((angle - std::f32::consts::FRAC_PI_2).abs() < 1e-4, "plumb");
    assert!((rect[2] - 8.0).abs() < 1e-4 && (rect[3] - 0.07).abs() < 1e-4);
}

#[test]
fn a_pulse_travels_its_edge_end_to_end() {
    let (a, b) = ([4.0, 6.0], [10.0, 14.0]);
    let at = pulse_at(a, b, 0.0);
    assert!((at[0] - a[0]).abs() < 1e-4 && (at[1] - a[1]).abs() < 1e-4);
    let at = pulse_at(a, b, 1.0);
    assert!((at[0] - b[0]).abs() < 1e-4 && (at[1] - b[1]).abs() < 1e-4);
    let at = pulse_at(a, b, 0.5);
    assert!((at[0] - 7.0).abs() < 1e-4 && (at[1] - 10.0).abs() < 1e-4);
}

#[test]
fn depths_follow_chains_ignore_outsiders_and_survive_cycles() {
    let nodes = vec![
        node("a", &[], GraphNodePhase::Done),
        node("b", &["a"], GraphNodePhase::Running),
        node("c", &["b", "a"], GraphNodePhase::Pending),
        node("d", &["ghost"], GraphNodePhase::Pending),
    ];
    assert_eq!(node_depths(&nodes), vec![0, 1, 2, 0]);
    let cycle = vec![
        node("x", &["y"], GraphNodePhase::Running),
        node("y", &["x"], GraphNodePhase::Running),
    ];
    let depths = node_depths(&cycle);
    assert_eq!(depths.len(), 2);
    let crowd: Vec<GraphNodeSnap> = (0..MAX_NODES + 3)
        .map(|i| node(&format!("n{i}"), &[], GraphNodePhase::Pending))
        .collect();
    assert_eq!(node_depths(&crowd).len(), MAX_NODES);
}

#[test]
fn positions_stay_inside_content_and_rows_spread() {
    let content = Panel { x: 700.0, y: 90.0, w: 360.0, h: 240.0 };
    let nodes = vec![
        node("a", &[], GraphNodePhase::Done),
        node("b", &[], GraphNodePhase::Done),
        node("c", &["a", "b"], GraphNodePhase::Running),
    ];
    let at = node_positions(&nodes, content);
    assert_eq!(at.len(), 3);
    for p in &at {
        assert!(
            content.contains(*p, 1e-4),
            "inside the content: {p:?}"
        );
    }
    assert!((at[0][1] - at[1][1]).abs() < 1e-4, "same row");
    assert!(at[2][1] > at[0][1] + 10.0, "below");
    assert!(at[0][0] < at[1][0], "spread across the row");
    assert_eq!(node_positions(&nodes, content), at);
}

#[test]
fn the_idle_ribbon_keeps_to_the_content() {
    let content = Panel { x: 700.0, y: 90.0, w: 360.0, h: 240.0 };
    for t in [0.0f32, 2.7, 91.3] {
        let points = ribbon_points(content, t);
        assert_eq!(points.len(), 22);
        assert_eq!(points[0][0], content.x);
        assert!((points[21][0] - (content.x + content.w)).abs() < 1e-4);
        for p in &points {
            assert!(
                p[1] >= content.y - 1.0 && p[1] <= content.y + content.h + 1.0,
                "wave inside: {p:?}"
            );
        }
    }
}

#[test]
fn the_panel_recedes_above_its_centre() {
    let centre = [50.0, 12.0];
    let at = crate::ui::orrery::deep_point(centre, centre);
    assert!((at[0] - centre[0]).abs() < 1e-4 && (at[1] - centre[1]).abs() < 1e-4);
    let above = [50.0, 5.0];
    let deep = crate::ui::orrery::deep_point(above, centre);
    let lean = crate::ui::orrery::leaned_point(above, centre);
    assert!(deep[1] > lean[1], "drawn lower: closer to the eye's middle");
    let below = [50.0, 19.0];
    let deep_below = crate::ui::orrery::deep_point(below, centre);
    let lean_below = crate::ui::orrery::leaned_point(below, centre);
    assert!(deep_below[1] > lean_below[1], "drawn lower still: nearer");
    let (high, _) = crate::ui::orrery::deep_rect([46.0, 2.0, 8.0, 4.0], centre);
    let (low, _) = crate::ui::orrery::deep_rect([46.0, 18.0, 8.0, 4.0], centre);
    assert!(low[2] > high[2] && low[3] > high[3], "nearer rows draw larger");
}

#[test]
fn every_phase_color_is_a_straight_rgba() {
    for phase in [
        GraphNodePhase::Pending,
        GraphNodePhase::Running,
        GraphNodePhase::Done,
        GraphNodePhase::Failed,
        GraphNodePhase::Skipped,
    ] {
        for v in phase_color(phase) {
            assert!((0.0..=1.0).contains(&v), "straight rgba in range");
        }
    }
}

#[cfg(feature = "glass")]
mod glass {
    use super::*;
    use crate::ui::orrery::layers;

    fn busy_snapshot() -> GraphSnapshot {
        let mut nodes = vec![
            node("a", &[], GraphNodePhase::Done),
            node("b", &["a"], GraphNodePhase::Done),
            node("c", &["a"], GraphNodePhase::Failed),
            node("d", &["b", "c"], GraphNodePhase::Running),
        ];
        for i in 0..MAX_NODES + 10 {
            nodes.push(node(&format!("n{i}"), &["a", "b", "c"], GraphNodePhase::Pending));
        }
        snapshot(nodes, GraphRunPhase::Running)
    }

    #[test]
    fn the_panel_is_sound_bounded_and_deterministic() {
        let busy = busy_snapshot();
        let grid = Grid { width: 1440, height: 1000 };
        let drawn = layers(1.0, grid, Some(&busy));
        assert!(drawn.len() > 60, "a busy graph draws its lights: {}", drawn.len());
        assert!(drawn.len() <= MAX_LAYERS, "{}", drawn.len());
        for layer in &drawn {
            assert!(layer.clone().sanitized().is_some(), "sound: {:?}", layer.id);
        }
        assert_eq!(layers(1.0, grid, Some(&busy)), drawn);
        let idle = layers(1.0, grid, None);
        assert!(!idle.is_empty() && idle.len() <= MAX_LAYERS);
        for layer in &idle {
            assert!(layer.clone().sanitized().is_some());
        }
        assert!(layers(1.0, Grid { width: 480, height: 500 }, Some(&busy)).is_empty());
        let beams = drawn
            .iter()
            .filter(|l| matches!(l.kind, angel_glass::LayerKind::Solid([_, _, _, a]) if l.z == 5 && a < 0.6))
            .count();
        assert_eq!(beams, MAX_EDGES, "edges stop at the cap");
    }

    #[test]
    fn running_lights_lift_and_breathe() {
        let busy = busy_snapshot();
        let drawn = layers(0.0, Grid { width: 1440, height: 1000 }, Some(&busy));
        let lifting = drawn
            .iter()
            .filter(|l| l.height > 0.0 && l.breathe > 0.0 && l.flicker > 0.0)
            .count();
        assert!(lifting >= 1, "the running node flickers, lifts and breathes");
        for layer in &drawn {
            assert!(layer.height >= 0.0 && layer.height <= 6.0, "a small lift");
        }
    }

    #[test]
    fn concept_j_backdrop_is_strictly_negative_z_and_zero_animation_at_idle() {
        use crate::ui::behavior_state::{BehaviorSnapshot, FantasiaState, OrreryNode, PaneRects};
        use crate::ui::orrery::{BACKDROP_MAX_LAYERS, WindowMetrics, backdrop_layers};
        use ratatui::layout::Rect;
        use std::time::Instant;

        let win = WindowMetrics::new(1920.0, 1080.0, 160, 48, 12.0, 22.0);
        let rects = PaneRects {
            root: Rect::new(0, 0, 160, 48),
            header: Some(Rect::new(0, 0, 160, 3)),
            model_button: Some(Rect::new(16, 1, 18, 1)),
            model_menu: Some(Rect::new(16, 2, 48, 18)),
            transcript: Some(Rect::new(0, 2, 82, 41)),
            composer: Some(Rect::new(0, 42, 82, 6)),
            agent_bay: Some(Rect::new(81, 2, 79, 20)),
            fantasia_gutter: Some(Rect::new(82, 3, 7, 19)),
            orrery_canvas: Some(Rect::new(82, 22, 78, 26)),
            orrery_borderless: true,
            menu_open: false,
            tool_pill: None,
            tool_pill_ledger: None,
            tool_pill_tone: 0,
            tool_pill_open: false,
            ..PaneRects::default()
        };
        let now = Instant::now();
        let idle_snap = BehaviorSnapshot {
            rects,
            ..BehaviorSnapshot::default()
        };
        let idle_layers = backdrop_layers(0.0, now, win, &idle_snap, None);
        assert!(!idle_layers.is_empty() && idle_layers.len() <= BACKDROP_MAX_LAYERS);
        for layer in &idle_layers {
            assert!(layer.z < 0, "all backdrop layers must stay behind text (z < 0): id={} z={}", layer.id, layer.z);
            assert!(!layer.animating(), "idle backdrop layer must never animate: id={}", layer.id);
            assert!(layer.clone().sanitized().is_some(), "sound layer: id={}", layer.id);
        }
        assert!(
            idle_layers.iter().any(|l| l.z == -40 && matches!(l.kind, angel_glass::LayerKind::FrostSlab { .. })),
            "missing z = -40 obsidian lake bed"
        );
        assert!(
            idle_layers.iter().any(|l| l.z == -20 && matches!(l.kind, angel_glass::LayerKind::FrostSlab { .. })),
            "missing z = -20 frozen ice diffuser slab"
        );
        assert!(
            idle_layers.iter().any(|l| l.z == -15 && matches!(l.kind, angel_glass::LayerKind::GlassBar { .. })),
            "missing z = -15 top beveled optical glass bar"
        );
        assert!(
            idle_layers.iter().any(|l| l.z == -10 && matches!(l.kind, angel_glass::LayerKind::GlassTrace { .. })),
            "missing z = -10 gradient-ramped etched PCB circuit traces"
        );
        assert!(
            idle_layers.iter().any(|l| l.z == -8
                && matches!(l.kind, angel_glass::LayerKind::FantasiaLine { state: 0, energy, .. } if energy == 0.0)),
            "missing z = -8 idle Rest FantasiaLine"
        );

        // Active BUILD -> VERIFY + prompt submit pulse + expanded Concept I2 popover
        let mut active_snap = idle_snap;
        active_snap.rects.menu_open = true;
        active_snap.fantasia = FantasiaState::Building;
        active_snap.active_node = OrreryNode::Verify;
        active_snap.prev_node = OrreryNode::Build;
        active_snap.turn_running = true;
        active_snap.active_tool = true;
        active_snap.submit_pulse_at = Some(now);
        let active_layers = backdrop_layers(1.25, now, win, &active_snap, None);
        assert!(active_layers.len() > idle_layers.len());
        assert!(active_layers.len() <= BACKDROP_MAX_LAYERS);
        assert!(
            active_layers.iter().all(|l| l.z < 0 && l.clone().sanitized().is_some()),
            "all active backdrop layers remain strictly negative-z and sound"
        );
        assert!(
            active_layers.iter().any(|l| l.z == -8
                && matches!(l.kind, angel_glass::LayerKind::FantasiaLine { state: 3, color, energy, .. } if energy > 0.9 && color[0] >= 2.0)),
            "active Building state emits phase-synced FantasiaLine at z = -8"
        );
        assert!(
            active_layers.iter().any(|l| l.z == -8
                && matches!(l.kind, angel_glass::LayerKind::GlassTrace { pulse, .. } if pulse <= -1.9)),
            "active Core -> Fantasia S-conduit emits continuous slow ambient flow"
        );
        assert!(
            active_layers.iter().any(|l| l.z == -5 && matches!(l.kind, angel_glass::LayerKind::NotchedFrame { style: 1, .. })),
            "expanded Concept D popover renders notched optical-glass frame at z = -5"
        );

        // Single-column focused AgentBay (no transcript pane) must NOT emit a vertical divider
        // and must feather the bottom Fantasia tip (`color[0] == 0.0`) when no Orrery sits below.
        let mut single_col = BehaviorSnapshot::default();
        single_col.rects = PaneRects {
            root: Rect::new(0, 0, 80, 48),
            header: Some(Rect::new(0, 0, 80, 3)),
            transcript: None,
            composer: Some(Rect::new(0, 42, 80, 6)),
            agent_bay: Some(Rect::new(0, 2, 80, 40)),
            fantasia_gutter: Some(Rect::new(1, 3, 5, 38)),
            orrery_canvas: None,
            ..PaneRects::default()
        };
        let single_layers = backdrop_layers(0.0, now, WindowMetrics::new(800.0, 1000.0, 80, 48, 10.0, 20.0), &single_col, None);
        assert!(
            !single_layers.iter().any(|l| l.z == -14 && matches!(l.kind, angel_glass::LayerKind::Stroke(_))),
            "single-column AgentBay must not draw a phantom vertical column divider"
        );
        assert!(
            single_layers.iter().any(|l| l.z == -8
                && matches!(l.kind, angel_glass::LayerKind::FantasiaLine { color, .. } if color[0] == 0.0)),
            "floating single-column FantasiaLine should feather its bottom tip (bottom_weld = 0.0)"
        );

        // FantasiaDirector: debounce micro-blips, enforce minimum dwell, smoothly crossfade
        // without 1-frame snaps, conserve base_w == 1.0, and settle to 0% idle CPU.
        use crate::ui::orrery::{FantasiaDirector, backdrop_layers_with_visual};
        use std::time::Duration;

        let t0 = Instant::now();
        let mut dir = FantasiaDirector::new(t0);
        let v_idle = dir.advance(FantasiaState::Rest, 0.0, t0);
        assert_eq!(v_idle.current, FantasiaState::Rest);
        assert!(!v_idle.is_animating(), "settled Rest must not animate");

        // Wake Rest -> Thinking: debounces 120ms, then blooms smoothly from energy 0.0 -> 1.0.
        let v_pre = dir.advance(FantasiaState::Thinking, 1.0, t0 + Duration::from_millis(60));
        assert_eq!(v_pre.current, FantasiaState::Rest);
        assert!(v_pre.is_animating(), "pending wake stays animating until commit");

        let t_wake = t0 + Duration::from_millis(200);
        let v_wake0 = dir.advance(FantasiaState::Thinking, 1.0, t_wake);
        assert_eq!(v_wake0.current, FantasiaState::Thinking);
        assert!(
            v_wake0.current_energy < 0.02,
            "Rest -> Thinking must bloom smoothly from 0.0, never snap: {}",
            v_wake0.current_energy
        );
        let v_wake_mid = dir.advance(FantasiaState::Thinking, 1.0, t_wake + Duration::from_millis(425));
        assert!(v_wake_mid.current_energy > 0.40 && v_wake_mid.current_energy < 0.60);
        let t_settled = t_wake + Duration::from_millis(950);
        let v_settled = dir.advance(FantasiaState::Thinking, 1.0, t_settled);
        assert!((v_settled.current_energy - 1.0).abs() < 1e-4);
        assert!(v_settled.outgoing.is_none());

        // Short micro tool-call blips (< 480ms) must NOT trigger twitchy style swaps.
        let _ = dir.advance(FantasiaState::Reading, 1.0, t_settled + Duration::from_millis(100));
        let v_blip = dir.advance(FantasiaState::Reading, 1.0, t_settled + Duration::from_millis(320));
        assert_eq!(v_blip.current, FantasiaState::Thinking, "short 220ms Reading blip must not swap styles");
        let v_back = dir.advance(FantasiaState::Thinking, 1.0, t_settled + Duration::from_millis(360));
        assert_eq!(v_back.current, FantasiaState::Thinking);
        assert!(!v_back.transitioning);

        // Sustained Building (> 480ms debounce + > 1.45s dwell) smoothly crossfades Thinking -> Building.
        let t_build_start = t_wake + Duration::from_millis(1500);
        let _ = dir.advance(FantasiaState::Building, 1.0, t_build_start);
        let t_build_commit = t_build_start + Duration::from_millis(500);
        let v_cf0 = dir.advance(FantasiaState::Building, 1.0, t_build_commit);
        assert_eq!(v_cf0.current, FantasiaState::Building);
        assert!(v_cf0.current_energy < 0.02, "incoming Building starts at 0 energy");
        let (out_s, out_e, out_w) = v_cf0.outgoing.expect("Thinking must crossfade out, never vanish");
        assert_eq!(out_s, FantasiaState::Thinking);
        assert!(out_e > 0.98 && (out_w + v_cf0.current_base_w - 1.0).abs() < 1e-4);

        let v_cf_mid = dir.advance(
            FantasiaState::Building,
            1.0,
            t_build_commit + Duration::from_millis(550),
        );
        let (mid_s, mid_e, mid_w) = v_cf_mid.outgoing.expect("mid-crossfade keeps outgoing layer");
        assert_eq!(mid_s, FantasiaState::Thinking);
        assert!(mid_e > 0.35 && mid_e < 0.65);
        assert!(v_cf_mid.current_energy > 0.35 && v_cf_mid.current_energy < 0.65);
        assert!((mid_w + v_cf_mid.current_base_w - 1.0).abs() < 1e-4, "base hairline weight conserved");

        let cf_layers = backdrop_layers_with_visual(1.5, now, win, &active_snap, None, v_cf_mid);
        let fantasia_count = cf_layers
            .iter()
            .filter(|l| l.z == -8 && matches!(l.kind, angel_glass::LayerKind::FantasiaLine { .. }))
            .count();
        assert_eq!(fantasia_count, 2, "crossfade emits both outgoing and incoming FantasiaLine layers");

        let t_build_done = t_build_commit + Duration::from_millis(1200);
        let v_build_done = dir.advance(FantasiaState::Building, 1.0, t_build_done);
        assert_eq!(v_build_done.current, FantasiaState::Building);
        assert!(v_build_done.outgoing.is_none());
        assert!((v_build_done.current_energy - 1.0).abs() < 1e-4);

        // Active -> Rest exhales smoothly and settles cleanly to 0% idle CPU.
        let _ = dir.advance(FantasiaState::Rest, 0.0, t_build_done + Duration::from_millis(10));
        let t_rest_commit = t_build_done + Duration::from_millis(600);
        let v_exhale0 = dir.advance(FantasiaState::Rest, 0.0, t_rest_commit);
        assert_eq!(v_exhale0.current, FantasiaState::Building);
        assert!(v_exhale0.current_energy > 0.98);
        let v_exhale_mid = dir.advance(FantasiaState::Rest, 0.0, t_rest_commit + Duration::from_millis(575));
        assert_eq!(v_exhale_mid.current, FantasiaState::Building);
        assert!(v_exhale_mid.current_energy > 0.35 && v_exhale_mid.current_energy < 0.65);
        assert!(v_exhale_mid.is_animating());

        let v_rest_done = dir.advance(FantasiaState::Rest, 0.0, t_rest_commit + Duration::from_millis(1300));
        assert_eq!(v_rest_done.current, FantasiaState::Rest);
        assert_eq!(v_rest_done.current_energy, 0.0);
        assert!(!v_rest_done.is_animating(), "settled Rest parks at 0% idle CPU");

        // Integrated top-left sci-fi tool action dock tab (`style == 3`, fused directly onto
        // `comp_top`) + upward-expanding thin-bordered sci-fi action drawer (`style == 4`)!
        let mut pill_snap = active_snap;
        let comp = pill_snap.rects.composer.expect("composer rect present");
        pill_snap.rects.tool_pill = Some(Rect::new(comp.x, comp.y - 1, 26, 1));
        pill_snap.rects.tool_pill_ledger = Some(Rect::new(comp.x, comp.y - 4, 64, 3));
        pill_snap.rects.tool_pill_tone = 2;
        pill_snap.rects.tool_pill_open = true;
        let pill_layers = backdrop_layers(0.0, now, win, &pill_snap, None);
        let tab_layer = pill_layers
            .iter()
            .find(|l| {
                l.z == -12
                    && matches!(
                        l.kind,
                        angel_glass::LayerKind::NotchedFrame { style: 3, .. }
                    )
            })
            .expect("integrated tool dock tab renders NotchedFrame style 3 at z = -12");
        let drawer_layer = pill_layers
            .iter()
            .find(|l| {
                l.z == -11
                    && matches!(
                        l.kind,
                        angel_glass::LayerKind::NotchedFrame { style: 4, .. }
                    )
            })
            .expect("upward-expanding tool ledger renders NotchedFrame style 4 at z = -11");
        if let (
            angel_glass::Placement::Pixels(tbox),
            angel_glass::Placement::Pixels(dbox),
        ) = (&tab_layer.placement, &drawer_layer.placement)
        {
            let cpx = win.rect_px(comp);
            let comp_left = cpx[0] + win.cell_w * 0.5;
            let comp_top = cpx[1] + win.cell_h * 0.5;
            assert!(
                ((tbox[0] + 0.75) - comp_left).abs() < 0.05,
                "docked tab left hairline must align collinearly with chat box left rail"
            );
            assert!(
                ((tbox[1] + tbox[3]) - comp_top).abs() < 0.05,
                "docked tab bottom must fuse directly onto chat box top border"
            );
            assert!(
                dbox[1] < tbox[1] && ((dbox[1] + dbox[3]) - (tbox[1] + 1.5)).abs() < 0.05,
                "action drawer must expand UPWARD directly from the docked tab's top seam"
            );
        } else {
            panic!("expected pixel placement for tool dock tab and drawer");
        }

        // Verify upward expand animation progresses smoothly upward and settles cleanly at 0% idle CPU.
        let mut anim_snap = pill_snap.clone();
        anim_snap.tool_ledger_opened_at = Some(now);
        let early_layers = backdrop_layers(
            0.0,
            now + Duration::from_millis(45),
            win,
            &anim_snap,
            None,
        );
        let late_layers = backdrop_layers(
            0.0,
            now + Duration::from_millis(160),
            win,
            &anim_snap,
            None,
        );
        let early_h = early_layers
            .iter()
            .find_map(|l| match (l.z, &l.placement, &l.kind) {
                (-11, angel_glass::Placement::Pixels(b), angel_glass::LayerKind::NotchedFrame { style: 4, .. }) => Some(b[3]),
                _ => None,
            })
            .expect("early upward drawer frame");
        let late_h = late_layers
            .iter()
            .find_map(|l| match (l.z, &l.placement, &l.kind) {
                (-11, angel_glass::Placement::Pixels(b), angel_glass::LayerKind::NotchedFrame { style: 4, .. }) => Some(b[3]),
                _ => None,
            })
            .expect("late upward drawer frame");
        assert!(late_h > early_h, "drawer height grows upward cleanly over time ({early_h} -> {late_h})");
        assert!(anim_snap.tool_ledger_open_animating(now + Duration::from_millis(50)).is_some());
        assert!(anim_snap.tool_ledger_open_animating(now + Duration::from_millis(260)).is_none());
    }
}

#[test]
fn chamfer_and_fantasia_curves_satisfy_boundary_invariants() {
    use crate::ui::behavior_state::FantasiaState;
    use crate::ui::orrery::{chamfer_45, fantasia_displacement, polyline_point_at};

    let pts = chamfer_45([0.0, 100.0], [120.0, 40.0]);
    assert_eq!(pts.first(), Some(&[0.0, 100.0]));
    assert_eq!(pts.last(), Some(&[120.0, 40.0]));
    let start = polyline_point_at(&pts, 0.0);
    let end = polyline_point_at(&pts, 1.0);
    assert!((start[0] - 0.0).abs() < 1e-4 && (start[1] - 100.0).abs() < 1e-4);
    assert!((end[0] - 120.0).abs() < 1e-4 && (end[1] - 40.0).abs() < 1e-4);

    for state in [
        FantasiaState::Rest,
        FantasiaState::Thinking,
        FantasiaState::Reading,
        FantasiaState::Building,
        FantasiaState::Verified,
        FantasiaState::Tension,
    ] {
        // Every Fantasia wave smoothly joins the etched vertical hairline at both endpoints.
        assert!(fantasia_displacement(state, 0.0, 1.5, 0, 0.1).abs() < 1e-5);
        assert!(fantasia_displacement(state, 1.0, 1.5, 0, 0.1).abs() < 1e-5);
    }
    assert_eq!(fantasia_displacement(FantasiaState::Rest, 0.5, 2.0, 0, 0.0), 0.0);
}

#[test]
fn showcase_mode_cycles_all_six_ribbon_states_and_parses_single_states() {
    use crate::ui::behavior_state::{BehaviorSnapshot, FantasiaState, OrreryNode};
    use crate::ui::orrery::ShowcaseMode;
    use std::time::Instant;

    assert_eq!(ShowcaseMode::parse(""), None);
    assert_eq!(ShowcaseMode::parse("0"), None);
    assert_eq!(ShowcaseMode::parse("1"), Some(ShowcaseMode::Cycle));
    assert_eq!(ShowcaseMode::parse("cycle"), Some(ShowcaseMode::Cycle));
    assert_eq!(
        ShowcaseMode::parse("verified"),
        Some(ShowcaseMode::Fixed(FantasiaState::Verified))
    );
    assert_eq!(
        ShowcaseMode::parse("building"),
        Some(ShowcaseMode::Fixed(FantasiaState::Building))
    );

    let now = Instant::now();
    let mut snap = BehaviorSnapshot::default();
    let expected = [
        (0.5f32, FantasiaState::Rest, OrreryNode::Core, 0.0f32),
        (3.2, FantasiaState::Thinking, OrreryNode::Core, 1.0),
        (7.0, FantasiaState::Reading, OrreryNode::Read, 1.0),
        (10.5, FantasiaState::Building, OrreryNode::Build, 1.0),
        (14.0, FantasiaState::Verified, OrreryNode::Verify, 1.0),
        (18.0, FantasiaState::Tension, OrreryNode::Core, 1.0),
    ];
    for (elapsed, want_state, want_node, want_cap) in expected {
        let (st, cap) = ShowcaseMode::Cycle.apply(&mut snap, elapsed, now);
        assert_eq!(st, want_state);
        assert_eq!(snap.active_node, want_node);
        assert!((cap - want_cap).abs() < 1e-5);
    }
}
