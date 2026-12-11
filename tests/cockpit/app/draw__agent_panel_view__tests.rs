use super::{render_agent_bay, speech_flow_split, treebeard_strip_label, truncate_control_value};
use crate::agent::harness::{HandleStoreStats, LastRootHiq};

#[test]
fn speech_flow_split_keeps_whole_words_in_flight() {
    assert_eq!(speech_flow_split("", 24), ("", ""));
    assert_eq!(
        speech_flow_split("first thought", 24),
        ("", "first thought")
    );
    let (settled, fresh) =
        speech_flow_split("the fleet topology needs a single tenant on the b70", 24);
    assert!(
        settled.ends_with(' '),
        "settled keeps the join space: {settled:?}"
    );
    assert!(
        fresh.chars().count() <= 24,
        "fresh stays in the window: {fresh:?}"
    );
    assert!(!fresh.starts_with(char::is_whitespace));
    assert!(
        fresh.split_whitespace().count() >= 1
            && format!("{settled}{fresh}") == "the fleet topology needs a single tenant on the b70"
    );
    let long = format!("prefix {}", "x".repeat(60));
    let (settled, fresh) = speech_flow_split(&long, 24);
    assert!(!fresh.is_empty() && fresh.chars().count() <= 24);
    assert_eq!(format!("{settled}{fresh}"), long);
    let uni = "думать 思考 penser réfléchir überlegen";
    let (settled, fresh) = speech_flow_split(uni, 10);
    assert_eq!(format!("{settled}{fresh}"), uni);
    let (_, fresh) = speech_flow_split("working downward\ntail marker", 24);
    assert_eq!(fresh, "tail marker");
    assert!(!fresh.contains('\n'));
}

#[test]
fn header_capability_paint_skips_full_route_metadata() {
    let src = include_str!("../../../cockpit/src/ui/draw/agent_panel_view.rs");
    let start = src
        .find("pub(crate) fn agent_route_capability_paint")
        .expect("agent_route_capability_paint present");
    let body = &src[start..];
    let end = body
        .find("\npub(crate) fn side_column_kitty_compose_allowed")
        .expect("side_column_kitty_compose_allowed follows paint");
    let body = &body[..end];
    assert!(
        body.contains("header_route_metadata") && !body.contains(".route_metadata()"),
        "header paint must not take HTTP output-budget locks:\n{body}"
    );
}

#[test]
fn comp_mode_skips_speech_flow_without_slowing_default() {
    use crate::tests::{TestEnvGuard, env_lock};

    let _lock = env_lock();
    let _off = TestEnvGuard::unset("ANGEL_COMP_MODE");
    let _turbo = TestEnvGuard::unset("ANGEL_TURBO");
    crate::drive::comp_mode::invalidate_cache();
    assert!(super::speech_flow_allowed());
    let text = "the fleet topology needs a single tenant on the b70";
    let (settled, fresh) = super::maybe_speech_flow_split(text, 24);
    assert!(
        !fresh.is_empty() && settled != text,
        "default still pours the tail from the portrait"
    );
    assert_eq!(format!("{settled}{fresh}"), text);

    let _on = TestEnvGuard::set("ANGEL_COMP_MODE", "1");
    crate::drive::comp_mode::invalidate_cache();
    assert!(!super::speech_flow_allowed());
    let (lean_settled, lean_fresh) = super::maybe_speech_flow_split(text, 24);
    assert_eq!(lean_settled, text);
    assert!(
        lean_fresh.is_empty(),
        "comp/lean must not split a decorative in-flight strip"
    );
}

#[test]
fn control_truncation_preserves_route_ends_within_terminal_cells() {
    let value = "模型/資料🧪/gpt-5.6-sol";
    let fitted = truncate_control_value(value, 18);
    assert!(
        unicode_width::UnicodeWidthStr::width(fitted.as_str()) <= 18,
        "wide route overflowed its control: {fitted}"
    );
    assert!(fitted.starts_with("模型"), "family prefix lost: {fitted}");
    assert!(
        fitted.ends_with("5.6-sol"),
        "route slug tail lost: {fitted}"
    );
    assert!(fitted.contains('…'));
    assert_eq!(truncate_control_value(value, 1), "…");
    assert_eq!(truncate_control_value(value, 0), "");
}

#[test]
fn treebeard_strip_shows_offload_or_handle_pulse() {
    let hiq = LastRootHiq {
        offload_ratio: 1.0,
        hiq_priority: 2.1875,
        handle_receipts: 2,
        aged_receipts: 0,
        bulk_tool_results: 0,
        strategy_token_n: 8,
    };
    let stats = HandleStoreStats {
        entries: 0,
        total_bytes: 0,
        puts: 0,
        discloses: 0,
        evictions: 0,
    };
    let s = treebeard_strip_label(Some(hiq), stats);
    assert!(s.contains("offload 100%"), "got: {s}");
    assert!(
        s.contains("hiq 2.19") || s.contains("hiq 2.1875"),
        "got: {s}"
    );
    assert_eq!(treebeard_strip_label(None, stats), "treebeard · Hi/Q");
    let pulse = HandleStoreStats {
        entries: 3,
        total_bytes: 4096,
        puts: 3,
        discloses: 0,
        evictions: 0,
    };
    assert_eq!(
        treebeard_strip_label(None, pulse),
        "treebeard · Hi/Q · hnd 3 / 4k"
    );
}

#[test]
fn blocked_approval_owns_the_bay_caption_and_sampler_precedence() {
    use crate::agent::harness::ToolEventId;
    use crate::app::{App, PendingApproval};
    use crate::ui::viewer::Viewer;
    use crate::ui::views::agent_view::{PortraitMarker, PortraitState};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use std::time::{Duration, Instant};

    let mut app = App::preview(Viewer::static_preview());
    assert_eq!(super::portrait_state(&app), PortraitState::Idle);
    app.portrait_turn_marker = Some((PortraitMarker::Victory, Instant::now()));
    assert_eq!(super::portrait_state(&app), PortraitState::Victory);
    if let Some(old) = Instant::now().checked_sub(Duration::from_secs(60)) {
        app.portrait_turn_marker = Some((PortraitMarker::Recovery, old));
        assert_eq!(super::portrait_state(&app), PortraitState::Idle);
    }
    app.portrait_turn_marker = Some((PortraitMarker::Victory, Instant::now()));
    app.tool_strip
        .call_event(ToolEventId("t1".into()), "shell", "cargo check");
    assert_eq!(super::portrait_state(&app), PortraitState::Tool);
    let (reply, _keep_rx) = std::sync::mpsc::channel();
    app.pending_approval = Some(PendingApproval {
        prompt: "swarm wants to phone a SOTA".into(),
        scope_label: None,
        reply,
    });
    assert_eq!(super::portrait_state(&app), PortraitState::Blocked);

    let mut terminal = Terminal::new(TestBackend::new(64, 16)).expect("test terminal");
    terminal
        .draw(|frame| render_agent_bay(frame, &mut app, frame.area()))
        .expect("render agent bay");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    // Concept E + J: frameless Agent Bay expresses blocked approval via Tension
    // Fantasia waveform in the left gutter (Braille) without boxy caption chrome.
    assert!(
        app.fantasia_gutter_area.is_some()
            && rendered.chars().any(|c| ('\u{2800}'..='\u{28FF}').contains(&c)),
        "blocked approval should drive the vertical Fantasia Tension waveform: {rendered}"
    );
}

#[test]
fn active_tool_updates_bay_title_and_renders_computer_subsystem_radar() {
    use crate::agent::harness::ToolEventId;
    use crate::app::App;
    use crate::tests::{TestEnvGuard, env_lock};
    use crate::ui::viewer::Viewer;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let _lock = env_lock();
    let _off = TestEnvGuard::unset("ANGEL_COMP_MODE");
    let _turbo = TestEnvGuard::unset("ANGEL_TURBO");
    let _backdrop = TestEnvGuard::unset("ANGEL_BACKDROP");
    crate::drive::comp_mode::invalidate_cache();
    crate::ui::surfaces::invalidate_backdrop_cache();

    let mut app = App::preview(Viewer::static_preview());
    app.tool_strip
        .call_event(ToolEventId("t-net".into()), "browser", "action=open, url=https://docs.rs");
    let mut terminal = Terminal::new(TestBackend::new(64, 18)).expect("test terminal");
    terminal
        .draw(|frame| render_agent_bay(frame, &mut app, frame.area()))
        .expect("render agent bay");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(
        app.fantasia_gutter_area.is_some()
            && rendered.chars().any(|c| ('\u{2800}'..='\u{28FF}').contains(&c)),
        "active browser tool should render the vertical Fantasia Reading wave: {rendered}"
    );
    assert!(
        !rendered.contains("◉ NET") && !rendered.contains("READ"),
        "subsystem radar slop must stay out of the clean agent bay: {rendered}"
    );
}

#[test]
fn active_stage_has_a_visible_round_table_card() {
    use crate::app::App;
    use crate::tests::{TestEnvGuard, env_lock};
    use crate::ui::viewer::Viewer;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let _lock = env_lock();
    let _off = TestEnvGuard::unset("ANGEL_COMP_MODE");
    let _turbo = TestEnvGuard::unset("ANGEL_TURBO");
    let _backdrop = TestEnvGuard::unset("ANGEL_BACKDROP");
    crate::drive::comp_mode::invalidate_cache();
    crate::ui::surfaces::invalidate_backdrop_cache();
    let mut app = App::preview(Viewer::static_preview());
    app.council = crate::ui::viz::council::Council::presentation_for_test("judge", 3);
    let mut terminal = Terminal::new(TestBackend::new(48, 16)).expect("test terminal");
    terminal
        .draw(|frame| render_agent_bay(frame, &mut app, frame.area()))
        .expect("render agent bay");
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(
        rendered.contains("Round Table · judge"),
        "Round Table title missing: {rendered}"
    );
    assert!(
        !rendered.contains("seats"),
        "the table shows its seats; the title is no spec line: {rendered}"
    );
    assert!(
        rendered.contains("the council gathers"),
        "the gathering line is missing: {rendered}"
    );
}

#[test]
fn hidden_comp_skips_agent_token_meter_without_slowing_default() {
    use crate::app::App;
    use crate::tests::{TestEnvGuard, env_lock};
    use crate::ui::viewer::Viewer;

    let _lock = env_lock();
    let _off = TestEnvGuard::unset("ANGEL_COMP_MODE");
    let _turbo = TestEnvGuard::unset("ANGEL_TURBO");
    let _backdrop = TestEnvGuard::unset("ANGEL_BACKDROP");
    crate::drive::comp_mode::invalidate_cache();
    crate::ui::surfaces::invalidate_backdrop_cache();
    assert!(
        super::agent_token_meter_allowed(),
        "default bay still builds token meters"
    );

    let _on = TestEnvGuard::set("ANGEL_COMP_MODE", "1");
    crate::drive::comp_mode::invalidate_cache();
    assert!(
        !super::agent_token_meter_allowed(),
        "comp/lean must not read the MoA token ledger or build tok meters"
    );
    let app = App::preview(Viewer::static_preview());
    assert!(
        super::agent_token_lines(&app, 48, 5).is_empty(),
        "comp/lean must skip agent_token_lines"
    );

    drop(_on);
    crate::drive::comp_mode::invalidate_cache();
    assert!(
        super::agent_token_meter_allowed(),
        "default cockpit must not stay gated after /comp off"
    );

    let _hidden = TestEnvGuard::set("ANGEL_BACKDROP", "off");
    crate::ui::surfaces::invalidate_backdrop_cache();
    assert!(
        !super::agent_token_meter_allowed(),
        "backdrop-off must not build invisible token meters"
    );
}

#[test]
fn hidden_comp_skips_agent_host_metrics_without_slowing_default() {
    use crate::app::App;
    use crate::tests::{TestEnvGuard, env_lock};
    use crate::ui::viewer::Viewer;

    let _lock = env_lock();
    let _off = TestEnvGuard::unset("ANGEL_COMP_MODE");
    let _turbo = TestEnvGuard::unset("ANGEL_TURBO");
    let _backdrop = TestEnvGuard::unset("ANGEL_BACKDROP");
    crate::drive::comp_mode::invalidate_cache();
    crate::ui::surfaces::invalidate_backdrop_cache();
    assert!(
        super::agent_host_metrics_allowed(),
        "default bay still paints CPU/mem/gpu"
    );
    let app = App::preview(Viewer::static_preview());
    assert!(
        super::agent_host_metrics_line(&app, false).is_some(),
        "default still formats the host-metrics line"
    );

    let _on = TestEnvGuard::set("ANGEL_COMP_MODE", "1");
    crate::drive::comp_mode::invalidate_cache();
    assert!(
        !super::agent_host_metrics_allowed(),
        "comp/lean must not format the bay host-metrics strip"
    );
    assert!(
        super::agent_host_metrics_line(&app, false).is_none(),
        "comp/lean must skip the host-metrics string"
    );

    drop(_on);
    crate::drive::comp_mode::invalidate_cache();
    assert!(
        super::agent_host_metrics_allowed(),
        "default cockpit must not stay gated after /comp off"
    );

    let _hidden = TestEnvGuard::set("ANGEL_BACKDROP", "off");
    crate::ui::surfaces::invalidate_backdrop_cache();
    assert!(
        !super::agent_host_metrics_allowed(),
        "backdrop-off must not build invisible host metrics"
    );
    assert!(super::agent_host_metrics_line(&app, false).is_none());
}

#[test]
fn hidden_comp_skips_agent_route_capability_without_slowing_default() {
    use crate::agent::club::RouteMetadata;
    use crate::app::App;
    use crate::tests::{TestEnvGuard, env_lock};
    use crate::ui::viewer::Viewer;

    let _lock = env_lock();
    let _off = TestEnvGuard::unset("ANGEL_COMP_MODE");
    let _turbo = TestEnvGuard::unset("ANGEL_TURBO");
    let _backdrop = TestEnvGuard::unset("ANGEL_BACKDROP");
    crate::drive::comp_mode::invalidate_cache();
    crate::ui::surfaces::invalidate_backdrop_cache();
    assert!(
        super::agent_route_capability_allowed(),
        "default bay still paints ctx/speed capability"
    );
    let meta = RouteMetadata {
        context_window: Some(128_000),
        ..RouteMetadata::default()
    };
    assert!(
        super::compact_header_route_capability_line(&meta, 1_024, 48)
            .is_some_and(|line| line.contains("ctx")),
        "default capability essay still names ctx"
    );
    let app = App::preview(Viewer::static_preview());
    let (_pressure, default_line) = super::agent_route_capability_paint(&app, 48);
    let _ = default_line;

    let _on = TestEnvGuard::set("ANGEL_COMP_MODE", "1");
    crate::drive::comp_mode::invalidate_cache();
    assert!(
        !super::agent_route_capability_allowed(),
        "comp/lean must not walk route metadata for the capability essay"
    );
    let (pressure, line) = super::agent_route_capability_paint(&app, 48);
    assert_eq!(pressure, super::ContextPressure::Normal);
    assert!(
        line.is_none(),
        "comp/lean must skip the capability string build"
    );

    drop(_on);
    crate::drive::comp_mode::invalidate_cache();
    assert!(
        super::agent_route_capability_allowed(),
        "default cockpit must not stay gated after /comp off"
    );

    let _hidden = TestEnvGuard::set("ANGEL_BACKDROP", "off");
    crate::ui::surfaces::invalidate_backdrop_cache();
    assert!(
        !super::agent_route_capability_allowed(),
        "backdrop-off must not build an invisible capability essay"
    );
    assert!(super::agent_route_capability_paint(&app, 48).1.is_none());
}

#[test]
fn comp_mode_skips_side_column_kitty_compose_without_slowing_default() {
    use crate::app::App;
    use crate::tests::{TestEnvGuard, env_lock};
    use crate::ui::viewer::Viewer;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let _lock = env_lock();
    let _off = TestEnvGuard::unset("ANGEL_COMP_MODE");
    let _turbo = TestEnvGuard::unset("ANGEL_TURBO");
    let _backdrop = TestEnvGuard::unset("ANGEL_BACKDROP");
    crate::drive::comp_mode::invalidate_cache();
    crate::ui::surfaces::invalidate_backdrop_cache();

    assert!(
        super::side_column_kitty_compose_allowed(),
        "default bay still encodes Kitty portraits and the Round Table"
    );
    let mut composed = 0usize;
    assert_eq!(
        super::maybe_paint_side_column_kitty(|| {
            composed += 1;
            "pixels"
        }),
        Some("pixels")
    );
    assert_eq!(composed, 1);

    let mut app = App::preview(Viewer::static_preview());
    app.council = crate::ui::viz::council::Council::presentation_for_test("judge", 3);
    let mut terminal = Terminal::new(TestBackend::new(48, 16)).expect("test terminal");
    terminal
        .draw(|frame| render_agent_bay(frame, &mut app, frame.area()))
        .expect("render default agent bay");
    let standard = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(
        standard.contains("Round Table") && standard.contains("the council gathers"),
        "default visible bay still paints the Round Table card\n{standard}"
    );

    let _on = TestEnvGuard::set("ANGEL_COMP_MODE", "1");
    crate::drive::comp_mode::invalidate_cache();
    assert!(!super::side_column_kitty_compose_allowed());
    let mut skipped = 0usize;
    assert!(
        super::maybe_paint_side_column_kitty(|| {
            skipped += 1;
            "pixels"
        })
        .is_none()
    );
    assert_eq!(skipped, 0, "comp/lean must not invoke Kitty compose");

    let mut armed = App::preview(Viewer::static_preview());
    armed.council = crate::ui::viz::council::Council::presentation_for_test("judge", 3);
    let mut lean = Terminal::new(TestBackend::new(48, 16)).expect("test terminal");
    lean.draw(|frame| render_agent_bay(frame, &mut armed, frame.area()))
        .expect("render lean agent bay");
    let lean_text = lean
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(
        app.fantasia_gutter_area.is_some() && lean_text.contains("◈"),
        "comp-mode keeps frameless Fantasia bay and route button\n{lean_text}"
    );
    assert!(
        !lean_text.contains("Round Table") && !lean_text.contains("the council gathers"),
        "comp-mode must not compose the Round Table card\n{lean_text}"
    );

    drop(_on);
    crate::drive::comp_mode::invalidate_cache();
    let _hidden = TestEnvGuard::set("ANGEL_BACKDROP", "off");
    crate::ui::surfaces::invalidate_backdrop_cache();
    assert!(
        !super::side_column_kitty_compose_allowed(),
        "backdrop-off must not encode an invisible side column"
    );
    assert!(super::maybe_paint_side_column_kitty(|| "pixels").is_none());
}

#[test]
fn host_metrics_spans_keep_borrowed_idle_cow() {
    let src = include_str!("../../../cockpit/src/ui/draw/agent_panel_view.rs");
    let prod = src
        .split("fn host_metrics_spans_keep_borrowed_idle_cow")
        .next()
        .expect("prod");
    assert!(
        !prod.contains(concat!("metrics.", "into_owned()")),
        "idle host metrics must keep the borrowed Cow on the span"
    );
    assert!(
        prod.contains("telemetry.push(Span::raw(metrics))"),
        "header telemetry must span the Cow directly"
    );
    assert!(
        !prod.contains("Line::from(Span::raw(metrics))"),
        "idle agent bay body must stay uncluttered without host metrics dump"
    );
}

#[test]
fn frame_chrome_snapshot_matches_live_bag_and_paints_identically() {
    use super::{FrameChrome, render_agent_controls, render_agent_controls_in};
    use crate::agent::club::Bag;
    use crate::app::App;
    use crate::ui::viewer::Viewer;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let mut app = App::preview(Viewer::static_preview());
    app.bag = Bag::for_reasoning_render_test();
    let chrome = FrameChrome::compute(&app.bag);
    assert_eq!(chrome.mode(), app.bag.in_hand_mode().as_deref());
    assert_eq!(chrome.effort(), app.bag.reasoning_effort().as_deref());
    assert_eq!(
        chrome.effort_selectable(),
        !app.bag.reasoning_levels().is_empty()
    );

    let mut wrapper = Terminal::new(TestBackend::new(64, 2)).expect("test terminal");
    wrapper
        .draw(|frame| render_agent_controls(frame, &mut app, frame.area()))
        .expect("wrapper render");
    app.agent_control_area = None;
    app.agent_buttons.clear();
    let mut shared = Terminal::new(TestBackend::new(64, 2)).expect("test terminal");
    shared
        .draw(|frame| render_agent_controls_in(frame, &mut app, frame.area(), &chrome))
        .expect("shared render");
    assert_eq!(
        wrapper.backend().buffer(),
        shared.backend().buffer(),
        "wrapper and shared-chrome renders must be byte-identical"
    );
}

#[test]
fn agent_control_rail_reuses_chip_strings_across_unchanged_frames() {
    use super::{FrameChrome, render_agent_controls};
    use crate::agent::club::Bag;
    use crate::app::App;
    use crate::ui::viewer::Viewer;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let src = include_str!("../../../cockpit/src/ui/draw/agent_panel_view.rs");
    let start = src
        .find("pub(crate) fn render_agent_controls_in")
        .expect("render_agent_controls_in present");
    let body = &src[start..];
    let end = body
        .find("\nfn moa_chip_identity")
        .expect("moa_chip_identity follows render_agent_controls_in");
    let body = &body[..end];
    assert!(
        body.contains("agent_control_chips") && body.contains("cache_hit"),
        "draw must reuse MODEL/THINK/FORMATION strings across frames:\n{body}"
    );

    let mut app = App::preview(Viewer::static_preview());
    app.bag = Bag::for_reasoning_render_test();
    let mut first = Terminal::new(TestBackend::new(64, 2)).expect("test terminal");
    first
        .draw(|frame| render_agent_controls(frame, &mut app, frame.area()))
        .expect("first render");
    let cached = app
        .agent_control_chips
        .as_ref()
        .expect("first draw fills the chip cache")
        .clone();
    app.agent_control_area = None;
    app.agent_buttons.clear();
    let mut second = Terminal::new(TestBackend::new(64, 2)).expect("test terminal");
    second
        .draw(|frame| render_agent_controls(frame, &mut app, frame.area()))
        .expect("second render");
    let again = app
        .agent_control_chips
        .as_ref()
        .expect("second draw keeps the chip cache");
    assert_eq!(cached.model_text, again.model_text);
    assert_eq!(cached.think_text, again.think_text);
    assert_eq!(cached.moa_text, again.moa_text);
    assert_eq!(
        first.backend().buffer(),
        second.backend().buffer(),
        "cached chip strings must paint the same rail"
    );
    let chrome = FrameChrome::compute(&app.bag);
    assert_eq!(cached.mode.as_deref(), chrome.mode());
    assert_eq!(cached.effort.as_deref(), chrome.effort());
}

#[test]
fn formation_chip_follows_a_one_shot_through_its_turn() {
    use super::render_agent_controls;
    use crate::agent::club::Bag;
    use crate::agent::formations::{FormationId, FormationRoster, MoaEngagement};
    use crate::app::App;
    use crate::ui::viewer::Viewer;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let _guard = crate::tests::env_lock();
    let mut app = App::preview(Viewer::static_preview());
    app.bag = Bag::for_render_test(&[
        ("alpha", &[("model-a", true)]),
        ("beta", &[("model-b", true)]),
    ]);
    let roster = FormationRoster::new(FormationId::Duel, &app.bag.moa_model_choices());
    app.moa_one_shot = MoaEngagement::new(FormationId::Duel, roster);
    let chip = |app: &mut App| {
        let mut terminal = Terminal::new(TestBackend::new(96, 2)).expect("test terminal");
        terminal
            .draw(|frame| render_agent_controls(frame, app, frame.area()))
            .expect("render");
        app.agent_control_chips
            .as_ref()
            .expect("the draw fills the chip cache")
            .moa_text
            .clone()
    };
    let armed = chip(&mut app);
    assert!(armed.contains("/next"), "armed for the next turn: {armed}");

    assert!(app.apply_armed_moa_to_turn());
    let engaged = chip(&mut app);
    assert!(
        engaged.contains("/live"),
        "a formation is running the turn: {engaged}"
    );

    app.restore_moa_after_turn();
    let settled = chip(&mut app);
    assert!(
        settled.contains("[FORMATION ▾]"),
        "the worker settled, the chip is plain again: {settled}"
    );
}

#[test]
fn the_avatar_block_is_a_quarter_of_the_bay_wide_and_as_tall_as_its_portrait() {
    use ratatui::layout::Rect;
    let bay = Rect::new(1, 1, 64, 28);
    let body = Rect::new(1, 3, 64, 26);
    let (flow, block) = super::agent_bay_flow_layout(body, bay, true, Some(0.45));
    let block = block.expect("avatar block");
    assert_eq!(block.width, 64 / 4);
    assert_eq!(block.height, 7 + 1, "the image rows plus the gutter row");
    assert_eq!((block.right(), block.bottom()), (bay.right(), bay.bottom()));
    assert_eq!(flow.bottom(), block.y);
    let (_, block) = super::agent_bay_flow_layout(body, bay, true, None);
    assert_eq!(block.unwrap().height, 28 / 3);
    let (flow, block) = super::agent_bay_flow_layout(body, bay, true, Some(4.0));
    assert!(flow.height >= 2);
    let block = block.unwrap();
    assert_eq!(block.height, 28 / 2);
    assert_eq!(block.bottom(), bay.bottom());

    let _guard = crate::tests::env_lock();
    let mut app = crate::seed_preview_app();
    app.viewer = crate::ui::viewer::Viewer::portrait_preview();
    let (width, height) = (66u16, 30u16);
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| render_agent_bay(frame, &mut app, frame.area()))
        .unwrap();
    let block = app.bay_portrait_area.expect("avatar block drawn");
    let buffer = terminal.backend().buffer();
    assert_eq!(block.width, (width - 2) / 4);
    assert_eq!(buffer[(block.x, block.y)].symbol(), " ");
    assert_eq!(buffer[(block.x + 1, block.y)].symbol(), " ");
    assert_eq!(buffer[(block.x, block.y + 1)].symbol(), " ");
    assert_eq!(
        buffer[(width - 1, block.y)].symbol(),
        "│",
        "right border unbroken"
    );
    assert_eq!(
        buffer[(block.x, height - 1)].symbol(),
        "─",
        "bottom border unbroken"
    );
    assert_eq!((block.right(), block.bottom()), (width - 1, height - 1));
}

#[cfg(test)]
fn draw_council_until_painted(
    app: &mut crate::app::App,
    width: u16,
    height: u16,
) -> Vec<ratatui::buffer::Buffer> {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test terminal");
    let mut frames = Vec::new();
    for _ in 0..400 {
        terminal
            .draw(|frame| render_agent_bay(frame, app, frame.area()))
            .expect("render agent bay");
        let buffer = terminal.backend().buffer().clone();
        let placed = buffer
            .content()
            .iter()
            .any(|cell| cell.symbol().contains('\u{10EEEE}'));
        frames.push(buffer);
        if placed {
            return frames;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    frames
}

#[test]
fn round_table_paints_the_station_table_with_the_council_on_kitty() {
    use crate::app::App;
    use crate::tests::{TestEnvGuard, env_lock};
    use crate::ui::viewer::Viewer;
    use crate::ui::viz::agentviz::SeatState;

    let _lock = env_lock();
    let _off = TestEnvGuard::unset("ANGEL_COMP_MODE");
    let _turbo = TestEnvGuard::unset("ANGEL_TURBO");
    let _backdrop = TestEnvGuard::unset("ANGEL_BACKDROP");
    crate::drive::comp_mode::invalidate_cache();
    crate::ui::surfaces::invalidate_backdrop_cache();
    let mut app = App::preview(Viewer::kitty_for_test());
    app.council = crate::ui::viz::council::Council::council_for_test(
        "judge",
        &[SeatState::Running, SeatState::Returned, SeatState::Failed],
    );
    let shown = app.council.presentation().expect("council presents");
    assert_eq!(shown.deed, crate::ui::viz::council_table::Deed::Judge);

    let frames = draw_council_until_painted(&mut app, 48, 16);
    let last = frames.last().expect("drew");
    let text = |buffer: &ratatui::buffer::Buffer| {
        buffer
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
    };
    let rendered = text(last);
    assert!(
        rendered.contains('\u{10EEEE}'),
        "the station table is placed through Kitty: {rendered}"
    );
    assert!(
        frames.iter().any(|f| text(f).contains("\x1b_G")),
        "the table picture is transmitted"
    );
    assert!(rendered.contains("Round Table · judge"), "{rendered}");
    for mark in ["● seat 1", "✓ seat 2", "✗ seat 3"] {
        assert!(rendered.contains(mark), "{mark} missing: {rendered}");
    }
    assert!(!rendered.contains("the council gathers"));

    app.council = crate::ui::viz::council::Council::council_for_test(
        "judge",
        &[SeatState::Returned, SeatState::Returned, SeatState::Failed],
    );
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(48, 16)).expect("terminal");
    terminal
        .draw(|frame| render_agent_bay(frame, &mut app, frame.area()))
        .expect("redraw");
    let next = text(terminal.backend().buffer());
    assert!(
        next.contains('\u{10EEEE}') && next.contains("✓ seat 1"),
        "{next}"
    );
}

#[derive(Clone, Default)]
struct Sink(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn write_council_panel_shots() {
    use crate::app::App;
    use crate::tests::{TestEnvGuard, env_lock};
    use crate::ui::viewer::Viewer;
    use crate::ui::viz::agentviz::SeatState;
    let Some(dir) = std::env::var_os("ANGEL_COUNCIL_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let _lock = env_lock();
    let _off = TestEnvGuard::unset("ANGEL_COMP_MODE");
    let _turbo = TestEnvGuard::unset("ANGEL_TURBO");
    let _backdrop = TestEnvGuard::unset("ANGEL_BACKDROP");
    crate::drive::comp_mode::invalidate_cache();
    crate::ui::surfaces::invalidate_backdrop_cache();
    use SeatState::{Cut, Failed, Returned, Running};
    let scenes: [(&str, &str, Vec<SeatState>); 3] = [
        (
            "judge",
            "judge",
            vec![Running, Returned, Failed, Running, Returned],
        ),
        ("wave", "proposer wave 2", vec![Running, Running, Returned]),
        (
            "synthesis",
            "synthesis",
            vec![
                Returned, Returned, Returned, Cut, Returned, Returned, Running, Returned, Returned,
                Running,
            ],
        ),
    ];
    for (name, stage, states) in scenes {
        for ((width, height), cell) in [
            ((34u16, 14u16), (12u16, 25u16)),
            ((48, 14), (12, 25)),
            ((60, 14), (12, 25)),
            ((48, 14), (10, 20)),
        ] {
            let mut app = App::preview(Viewer::kitty_cells_for_test(cell));
            app.council = crate::ui::viz::council::Council::council_for_test(stage, &states);
            let sink = Sink::default();
            let mut terminal = ratatui::Terminal::with_options(
                ratatui::backend::CrosstermBackend::new(sink.clone()),
                ratatui::TerminalOptions {
                    viewport: ratatui::Viewport::Fixed(ratatui::layout::Rect::new(
                        0, 0, width, height,
                    )),
                },
            )
            .unwrap();
            for _ in 0..400 {
                let done = terminal
                    .draw(|frame| render_agent_bay(frame, &mut app, frame.area()))
                    .unwrap()
                    .buffer
                    .content()
                    .iter()
                    .any(|cell| cell.symbol().contains('\u{10EEEE}'));
                if done {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            terminal
                .draw(|frame| render_agent_bay(frame, &mut app, frame.area()))
                .unwrap();
            terminal.set_cursor_position((0, height)).unwrap();
            drop(terminal);
            std::fs::write(
                dir.join(format!(
                    "panel-{name}-{width}x{height}-cell{}x{}.ans",
                    cell.0, cell.1
                )),
                sink.0.lock().unwrap().as_slice(),
            )
            .unwrap();
        }
    }
}

#[test]
fn pareto_ui_surfaces_render_cleanly_and_dump_when_requested() {
    use crate::app::App;
    use crate::ui::viewer::Viewer;
    use ratatui::backend::TestBackend;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use ratatui::Terminal;

    fn color_rgb(c: Color, default: [u8; 3]) -> [u8; 3] {
        match c {
            Color::Rgb(r, g, b) => [r, g, b],
            Color::Black => [10, 12, 16],
            Color::White => [232, 236, 240],
            Color::Gray => [160, 170, 180],
            Color::DarkGray => [100, 110, 120],
            Color::Red | Color::LightRed => [225, 108, 108],
            Color::Green | Color::LightGreen => [124, 210, 152],
            Color::Yellow | Color::LightYellow => [238, 198, 112],
            Color::Blue | Color::LightBlue => [104, 170, 235],
            Color::Cyan | Color::LightCyan => [86, 224, 188],
            Color::Magenta | Color::LightMagenta => [198, 146, 236],
            _ => default,
        }
    }

    fn dump_buf(name: &str, buf: &ratatui::buffer::Buffer) {
        let Ok(dir) = std::env::var("ANGEL_PARETO_VISUAL_DUMP_DIR") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let area = buf.area;
        let mut rows = Vec::with_capacity(area.height as usize);
        for y in area.y..area.y + area.height {
            let mut row = Vec::with_capacity(area.width as usize);
            for x in area.x..area.x + area.width {
                let cell = &buf[(x, y)];
                let fg = color_rgb(cell.fg, [224, 226, 230]);
                let bg = color_rgb(cell.bg, [12, 15, 22]);
                let bold = cell.modifier.contains(ratatui::style::Modifier::BOLD);
                let dim = cell.modifier.contains(ratatui::style::Modifier::DIM);
                row.push(serde_json::json!([cell.symbol(), fg, bg, bold, dim]));
            }
            rows.push(row);
        }
        let payload = serde_json::json!({
            "name": name,
            "width": area.width,
            "height": area.height,
            "rows": rows,
        });
        std::fs::write(
            dir.join(format!("{name}.json")),
            serde_json::to_vec(&payload).unwrap(),
        )
        .unwrap();
    }

    fn buf_text(buf: &ratatui::buffer::Buffer) -> String {
        let mut out = String::new();
        for y in buf.area.y..buf.area.y + buf.area.height {
            for x in buf.area.x..buf.area.x + buf.area.width {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    // 1. Autonomous Loop Console (/loop) + Running Orbital Watch Ticker
    {
        let mut terminal = Terminal::new(TestBackend::new(104, 34)).unwrap();
        let dialog = crate::drive::loop_dialog::LoopLaunchDialog::new(
            "harden cache-stable dispatch and verify every gate",
            25,
            false,
        );
        terminal
            .draw(|f| {
                let area = f.area();
                crate::ui::loop_card::render_terminal(f.buffer_mut(), area, &dialog);
            })
            .unwrap();
        let text = buf_text(terminal.backend().buffer());
        assert!(text.contains("ITERATIONS"), "missing ITERATIONS:\n{text}");
        assert!(text.contains("TIME LIMIT"), "missing TIME LIMIT:\n{text}");
        assert!(text.contains("TOKEN CAP"), "missing TOKEN CAP:\n{text}");
        assert!(text.contains("LAUNCH LOOP"), "missing LAUNCH LOOP:\n{text}");
        assert!(text.contains("Autonomous loop"), "missing envelope:\n{text}");
        dump_buf("loop_console", terminal.backend().buffer());
    }
    {
        let mut terminal = Terminal::new(TestBackend::new(104, 4)).unwrap();
        let race = crate::ui::loop_card::Race {
            laps_done: 7,
            laps: 25,
            clock: Some((3180, 3600)),
            fuel: Some((816_000, 1_000_000)),
            rolls: false,
            paused: false,
            complete: false,
            task: "harden cache-stable dispatch and verify every gate".to_string(),
        };
        terminal
            .draw(|f| {
                let area = f.area();
                crate::ui::loop_card::render_terminal_ticker(
                    f.buffer_mut(),
                    area,
                    &race,
                    Some(0.38),
                    0.35,
                );
            })
            .unwrap();
        let text = buf_text(terminal.backend().buffer());
        assert!(text.contains("L08/25"), "missing iteration ratio:\n{text}");
        dump_buf("loop_ticker", terminal.backend().buffer());
    }

    // 2. Action Approval Card (semantic emerald/gold/crimson)
    {
        let mut terminal = Terminal::new(TestBackend::new(92, 22)).unwrap();
        terminal
            .draw(|f| {
                let area = f.area();
                crate::ui::views::approval_view::paint_terminal(
                    f.buffer_mut(),
                    area,
                    "Write cockpit/src/agent/harness/compact.rs (+108 lines)\nAdd cache-safe tail inspection dedup",
                    Some("allow write_file for this turn"),
                    0,
                );
            })
            .unwrap();
        let text = buf_text(terminal.backend().buffer());
        assert!(text.contains("Approval needed"), "missing title:\n{text}");
        assert!(text.contains("Approve"), "missing Approve:\n{text}");
        assert!(text.contains("Deny"), "missing Deny:\n{text}");
        dump_buf("approval_card", terminal.backend().buffer());
    }

    // 3. Floating Slash Command Palette above Composer
    {
        let mut terminal = Terminal::new(TestBackend::new(96, 18)).unwrap();
        terminal
            .draw(|f| {
                let composer_area = Rect::new(2, 13, 88, 4);
                let block = crate::ui::hud::hud_block(" A> command ");
                f.render_widget(
                    ratatui::widgets::Paragraph::new("/lo").block(block),
                    composer_area,
                );
                crate::ui::draw::render_slash_palette(f, composer_area, "/lo", 1);
            })
            .unwrap();
        let text = buf_text(terminal.backend().buffer());
        assert!(text.contains("Commands"), "missing palette title:\n{text}");
        assert!(text.contains("/loop"), "missing /loop match:\n{text}");
        assert!(text.contains("Tab complete"), "missing footer:\n{text}");
        dump_buf("slash_palette", terminal.backend().buffer());
    }

    // 4. Agent Bay + Model's Computer Subsystem Radar (Online & Build states)
    for (slug, tool_name, tool_arg, expected_lamp) in [
        (
            "agent_bay_online",
            "web_fetch",
            "https://docs.rs/ratatui",
            "NET",
        ),
        (
            "agent_bay_build",
            "shell",
            "cargo test --workspace",
            "BUILD",
        ),
    ] {
        let mut terminal = Terminal::new(TestBackend::new(48, 16)).unwrap();
        let mut app = App::preview(Viewer::static_preview());
        app.tool_strip.call_event(
            crate::agent::harness::ToolEventId("visual-1".into()),
            tool_name,
            tool_arg,
        );
        terminal
            .draw(|f| {
                render_agent_bay(f, &mut app, f.area());
            })
            .unwrap();
        let text = buf_text(terminal.backend().buffer());
        assert!(
            !text.contains(expected_lamp) && !text.contains("READ") && !text.contains("C>"),
            "agent bay must stay clean without radar or host-metrics clutter in {slug}:\n{text}"
        );
        dump_buf(slug, terminal.backend().buffer());
    }
}

#[test]
fn interactive_slash_palette_moves_with_arrows_and_commits_on_tab() {
    use crate::app::App;
    use crate::ui::viewer::Viewer;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    let mut app = App::preview(Viewer::static_preview());
    for ch in "/lo".chars() {
        app.on_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
    }
    assert_eq!(app.input, "/lo");
    assert_eq!(app.slash_palette_cursor, None);

    // Down selects row 1 (/loop), Tab commits /loop and clears cursor.
    app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    assert_eq!(app.slash_palette_cursor, Some(1));
    app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    assert_eq!(app.input, "/loop");
    assert_eq!(app.slash_palette_cursor, None);

    // Typing resets palette selection cleanly.
    app.on_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
    assert!(app.slash_palette_cursor.is_some());
    app.on_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
    assert_eq!(app.slash_palette_cursor, None);

    // Pressing Enter on an incomplete prefix (`/st`) commits the highlighted row 0
    // (`/status`) instead of sending literal `/st` to the model.
    app.input.clear();
    app.cursor = 0;
    for ch in "/st".chars() {
        app.on_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
    }
    assert_eq!(app.input, "/st");
    let before_msgs = app.messages.len();
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(
        !app.messages[before_msgs..]
            .iter()
            .any(|m| m.text.as_ref() == "/st"),
        "incomplete /st must commit the palette row rather than submitting literal /st as chat"
    );
}

#[test]
fn semantic_diff_transcript_and_palette_count_render_cleanly() {
    use crate::ui::hud::{HUD_BLUE, HUD_DANGER, HUD_GOLD, HUD_VERIFIED};
    use crate::ui::transcript::{Message, Role};

    let diff_msg = Message::new(
        Role::System,
        "diff --git a/src/lib.rs b/src/lib.rs\n--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1,3 +1,3 @@\n-let slow = true;\n+let fast = true;\n context",
    );
    let msgs = [diff_msg];
    let mut renders = Vec::new();
    let lines = crate::ui::transcript::lines(&msgs, "", false, 80, &mut renders);
    assert_eq!(lines[0].spans[1].style.fg, Some(HUD_BLUE));
    assert_eq!(lines[3].spans[0].style.fg, Some(HUD_GOLD));
    assert_eq!(lines[4].spans[0].style.fg, Some(HUD_DANGER));
    assert_eq!(lines[5].spans[0].style.fg, Some(HUD_VERIFIED));

    // Bare `/` palette shows total match count `(6 of N)` in title.
    use ratatui::{Terminal, backend::TestBackend, layout::Rect};
    let mut terminal = Terminal::new(TestBackend::new(100, 18)).unwrap();
    terminal
        .draw(|f| {
            let composer = Rect::new(2, 14, 72, 3);
            crate::ui::draw::render_slash_palette(f, composer, "/", 0);
        })
        .unwrap();
    let buf = terminal.backend().buffer();
    let mut text = String::new();
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            text.push_str(buf[(x, y)].symbol());
        }
        text.push('\n');
    }
    assert!(
        text.contains("Commands (6 of "),
        "expected truncated match count in palette title:\n{text}"
    );
}
