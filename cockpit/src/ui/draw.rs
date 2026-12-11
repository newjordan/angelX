//! Root draw compositor for the cockpit TUI: shared layout/geometry helpers,
//! the `ui` entry point, and headless preview renderers backing `--dump-preview`
//! and draw-proof tests. Cohesive views live in nested modules under
//! `draw/`; all operate on `App` state through this parent module.

use crate::*;
use angel_plug::stage::{StageArt, StageWorld};

mod agent_panel_view;
mod route_caps;
pub(crate) use route_caps::{
    ContextPressure, compact_header_route_capability_line, context_pressure, context_usage_status,
    format_evidence_duration, format_evidence_tokens, model_capability_detail, route_context_badge,
};
mod brain_route_view;
pub(crate) mod stage_view;
mod transcript_view;

#[cfg(test)]
pub(crate) use agent_panel_view::portrait_active;
#[cfg(test)]
pub(crate) use agent_panel_view::{render_agent_bay, render_agent_controls};
pub(crate) use agent_panel_view::{render_agent_header_info, truncate_control_value};
#[cfg(test)]
pub(crate) use stage_view::render_vault_for_test;
#[cfg(test)]
pub(crate) use stage_view::{
    ambient_stage_column_steal_allowed, artifacts_pane_active, maybe_paint_world_scene,
    maybe_run_expensive_world_compose, miniviz_dancer_paint_allowed,
    miniviz_expensive_compose_allowed, scryglass_scene_body_allowed,
};
#[cfg(test)]
pub(crate) use stage_view::{
    scryglass_live_world_title_allowed, scryglass_route_title, scryglass_scene_accessories_allowed,
    stage_live_route_title_allowed, stage_route_title,
};
pub(crate) use transcript_view::render_transcript;
#[cfg(test)]
pub(crate) use transcript_view::{
    tool_strip_height, transcript_roll_in_allowed, transcript_text_and_rail,
};

fn cockpit_side_width(width: u16, policy: &angel_live::UiPolicy) -> u16 {
    let base = policy.side_width(width);
    if agent_info_header_enabled() && width >= 140 {
        base.max(64).min(width.saturating_sub(64))
    } else {
        base
    }
}

// reasoning_agent_height lives in `surfaces` (layout is role-aware).
/// The inter-panel gap to use for a terminal of the given size: the configured
/// [`PANEL_GAP`] when there's room, else 0 (contiguous) so tiny terminals never
/// lose a panel to spacer cells. Drives both the inter-panel spacing and the
/// outer screen margin, so a non-zero gap means every panel floats.
pub(crate) fn panel_gap(width: u16, height: u16) -> u16 {
    if width >= GAP_MIN_WIDTH && height >= GAP_MIN_HEIGHT {
        PANEL_GAP
    } else {
        0
    }
}

/// Draw a chrome strip's optional bordered box, publish its outer frame rect
/// (the Phase B hook), and return the content rect to render into. The 1-row
/// header/footer strips become their own floating boxes when `boxed` (a tall
/// enough terminal); otherwise they stay flat, spanning the whole rect. Either
/// way the frame rect is published so Phase B can attach a skin/scene to it.
pub(crate) fn frame_panel(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    boxed: bool,
    kind: panels::PanelKind,
) -> Rect {
    app.panel_frames.push(kind, area);
    if kind == panels::PanelKind::Header && crate::ui::glass::active() {
        // In `angel-glass`, the GPU `z = -15` machined beveled optical-glass bar
        // frames row 0 edge-to-edge with symmetric top/bottom glass padding,
        // leaving row 1 as the lower bevel zone so row 2 (Transcript top) sits
        // cleanly below the cyan specular seam with zero overlap.
        if area.height >= 2 {
            return Rect::new(area.x, area.y, area.width, 1);
        }
        return area;
    }
    if boxed && area.height >= 3 && area.width >= 2 {
        let block = hud_block("");
        let inner = block.inner(area);
        frame.render_widget(block, area);
        inner
    } else {
        area
    }
}

/// Route-control chrome shared by every rail of one frame. The bag's mode /
/// effort lookups take club locks (HTTP routes also read env), so `ui` snapshots
/// them once per frame and each rail renders from the same snapshot. Standalone
/// callers (tests) snapshot on entry via the frozen wrapper signatures.
/// Hit path is an `Arc` clone of the Bag snapshot — no per-frame String clones.
pub(crate) struct FrameChrome {
    inner: std::sync::Arc<club::InHandChrome>,
}

impl FrameChrome {
    pub(crate) fn compute(bag: &club::Bag) -> Self {
        Self {
            inner: bag.in_hand_chrome(),
        }
    }

    pub(crate) fn mode(&self) -> Option<&str> {
        self.inner.mode.as_deref()
    }

    pub(crate) fn effort(&self) -> Option<&str> {
        self.inner.effort.as_deref()
    }

    pub(crate) fn effort_selectable(&self) -> bool {
        self.inner.effort_selectable
    }
}

/// The role prefix tag and its style, shown before each message's first line.
pub(crate) fn render_header(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    include_mode: bool,
    chrome: &FrameChrome,
) {
    crate::ui::angelface::note_region(crate::ui::angelface::Region::Header, area);
    if area.width == 0 || area.height == 0 {
        return;
    }
    let _ = (include_mode, chrome);
    let version = env!("CARGO_PKG_VERSION");
    let mut spans = vec![
        Span::styled(
            "angelX",
            Style::new()
                .fg(match hud::visual_theme() {
                    hud::VisualTheme::Matrix => ratatui::style::Color::Rgb(58, 242, 142),
                    hud::VisualTheme::Neon => ratatui::style::Color::Rgb(103, 232, 249),
                    _ => HUD_BLUE,
                })
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!(" {version}"), Style::new().fg(HUD_DIM)),
    ];
    let save_degraded = matches!(
        app.session.save_status(),
        crate::knowledge::session::SessionSaveStatus::Failed(_)
    );
    if save_degraded {
        spans.push(Span::styled(
            "  SESSION SAVE DEGRADED",
            Style::new()
                .fg(hud::HUD_DANGER)
                .add_modifier(Modifier::BOLD),
        ));
    }
    let used: usize = spans.iter().map(|s| s.content.chars().count()).sum();
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(chrome_style()),
        area,
    );
    let context = header_workspace_context(app);
    if !context.is_empty() && usize::from(area.width) > used + context.chars().count() + 4 {
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled("▸ ", Style::new().fg(HUD_DIM)),
                Span::styled(context, Style::new().fg(hud::HUD_GOLD)),
            ]))
            .alignment(Alignment::Right),
            area,
        );
    }
}

/// Display the same workspace that the live tool registry actually uses.
pub(crate) fn header_workspace_context(app: &App) -> String {
    let workspace = app.tools.current_workspace();
    workspace
        .file_name()
        .unwrap_or(workspace.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// Concept J top-bar workspace path (abbreviating `$HOME` to `~/...` when under home).
pub(crate) fn header_workspace_display(app: &App) -> String {
    let workspace = app.tools.current_workspace();
    if let Some(home) = std::env::var_os("HOME") {
        let home_path = std::path::Path::new(&home);
        if let Ok(rel) = workspace.strip_prefix(home_path) {
            let rel_str = rel.to_string_lossy();
            if rel_str.is_empty() {
                return "~".to_string();
            }
            if rel_str.chars().count() <= 32 {
                return format!("~/{rel_str}");
            }
        }
    }
    header_workspace_context(app)
}

pub(crate) fn render_header_controls(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    chrome: &FrameChrome,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    agent_panel_view::render_agent_controls_in(frame, app, area, chrome);
}

/// Render the combined header box (Phase B header+footer merge): the status line
/// on the first content row and, when the box has a second row, the keybind
/// route controls beneath it. A single-row (flat) header keeps the exact route in
/// the status label because there is no room for the dropdown rail.
pub(crate) fn render_combined_header(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    chrome: &FrameChrome,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    if agent_panel_view::header_portrait_bar_fits(area) {
        agent_panel_view::render_header_portrait_bar(frame, app, area, chrome);
        return;
    }
    if area.height >= 2 {
        let [status_area, controls_area] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(area);
        render_header(frame, app, status_area, false, chrome);
        render_header_controls(frame, app, controls_area, chrome);
    } else {
        render_header(frame, app, area, true, chrome);
    }
}

/// Composer line with dim slash-completion ghost (suffix + alternate matches).
pub(crate) fn input_line_with_slash_ghost<'a>(
    input: &'a str,
    visible: &'a str,
    cursor: usize,
) -> Line<'a> {
    let Some(hint) = crate::ui::input::slash_inline_hint(input, cursor) else {
        return Line::from(visible);
    };
    let mut spans = vec![Span::raw(visible)];
    if !hint.suffix.is_empty() {
        spans.push(Span::styled(
            hint.suffix,
            Style::new().fg(HUD_DIM).add_modifier(Modifier::DIM),
        ));
    }
    if !hint.alternates.is_empty() {
        spans.push(Span::styled(
            hint.alternates,
            Style::new().fg(HUD_DIM).add_modifier(Modifier::DIM),
        ));
    }
    Line::from(spans)
}

/// Register the transcript clipboard hit-target: prose only, excluding the
/// scroll rail and the live tool-strip band (A6). Falls back to a full-inner
/// text half when the frame is too small for a plan copy rect.
fn register_transcript_copy_pane(app: &mut App, transcript_frame: Rect) {
    let inner = mouse::inner_border(transcript_frame);
    let strip_h = transcript_view::tool_strip_height(app, inner.height);
    if let Some(prose) = crate::ui::surfaces::transcript_live_copy_rect(transcript_frame, strip_h) {
        app.panes.push(mouse::PaneId::Transcript, prose);
        return;
    }
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let body = Rect {
        height: inner.height.saturating_sub(strip_h),
        ..inner
    };
    if body.height == 0 {
        return;
    }
    let (transcript_text, _) = transcript_view::transcript_text_and_rail(body);
    if transcript_text.width > 0 && transcript_text.height > 0 {
        app.panes.push(mouse::PaneId::Transcript, transcript_text);
    }
}

pub(crate) fn render_cockpit_with_agent_panels(
    frame: &mut Frame,
    app: &mut App,
    cockpit_area: Rect,
    chrome: &FrameChrome,
) {
    render_cockpit_with_agent_panels_and_composer(frame, app, cockpit_area, None, chrome);
}

/// Lay out the left transcript column alongside the right Fantasia/Orrery column.
/// When `left_composer_h` is `Some(h)`, the left transcript stops above the bottom-left
/// prompt composer (`spacing(-1)`) while the right borderless Orrery extends all the way
/// down beside the composer's right edge (Concept J physical composer → Core wiring!).
fn render_cockpit_with_agent_panels_and_composer(
    frame: &mut Frame,
    app: &mut App,
    cockpit_area: Rect,
    left_composer_h: Option<u16>,
    chrome: &FrameChrome,
) -> Option<Rect> {
    // Modular surface plan: text-critical transcript vs backdrop bay/scryglass.
    // `ANGEL_BACKDROP=off` expands transcript full-width (speed path) and skips
    // side-column activity probes (raytrace/RL/loop/ceremony) entirely.
    // `ANGEL_SURFACE_GAPS=1` isolates columns so selection cannot straddle.
    let backdrop = crate::ui::surfaces::BackdropMode::from_env();
    let join = crate::ui::surfaces::SurfaceJoin::from_env();

    // A2 lean path: no side-column layout, paint, or hit-test when backdrops are off.
    if !app.scryglass_enabled || !backdrop.shows_side_column() {
        let plan =
            crate::ui::surfaces::plan_cockpit_surfaces(crate::ui::surfaces::CockpitLayoutInput {
                area: cockpit_area,
                agent_active: false,
                artifacts_active: false,
                reasoning_visible: false,
                side_width: 0,
                idle_agent_height_cap: 0,
                backdrop,
                join,
            });
        let left_area = plan.transcript_frame().unwrap_or(cockpit_area);
        app.panel_frames
            .push(panels::PanelKind::Transcript, left_area);
        app.module_host.set_rect("core", left_area);
        render_transcript(frame, app, left_area);
        register_transcript_copy_pane(app, left_area);
        debug_assert!(
            plan.agent_frame().is_none() && plan.artifacts_frame().is_none(),
            "ANGEL_BACKDROP=off must not allocate side-column frames"
        );
        return None;
    }

    let policy = std::sync::Arc::clone(&app.live_modules.ui);
    let agent_active = app.module_host.is_running("agent") && policy.show_agent;
    let raytrace_active =
        app.scryglass.controller.route() == crate::ui::scryglass::StageRoute::Raytrace;
    // The Reinforce stage holds the column while routed-to, and a live RL run
    // keeps it alive even after the operator navigates elsewhere (like /loop).
    let reinforce_active = app.scryglass.controller.route()
        == crate::ui::scryglass::StageRoute::Reinforce
        || app.tools.rl().running();
    let artifacts_active = policy.show_artifacts
        && stage_view::artifacts_pane_active(
            app.module_host.is_running("artifacts"),
            raytrace_active,
            app.lifecycle_ceremony_active(),
            false,
            reinforce_active,
        );

    // Expand the trace pane when it has content (live or previous-turn, or a
    // background job), up to 80% of the column. Empty traces stay capped so a
    // useful miniviz remains.
    let reasoning_visible = !app.reasoning.is_empty()
        || app
            .bg_job
            .as_ref()
            .and_then(control::BackgroundJob::live_output)
            .is_some_and(|output| !output.trim().is_empty());
    let resolved_stage = app.scryglass.controller.resolved_scene(
        app.lifecycle_ceremony_active(),
        false,
        app.realm.quest_owns_pane(),
    );
    let rich_stage_open = artifacts_active
        && (app.scryglass.active_media().is_some()
            || matches!(
                resolved_stage,
                crate::ui::scryglass::StageSurface::Research
                    | crate::ui::scryglass::StageSurface::Observatory
                    | crate::ui::scryglass::StageSurface::Reinforce
                    | crate::ui::scryglass::StageSurface::AgentGraph
                    | crate::ui::scryglass::StageSurface::Assets
                    | crate::ui::scryglass::StageSurface::Vault
                    | crate::ui::scryglass::StageSurface::Still(_)
                    | crate::ui::scryglass::StageSurface::Document(_)
                    | crate::ui::scryglass::StageSurface::Video(_)
                    | crate::ui::scryglass::StageSurface::Fault
            ));
    let glass_active = crate::ui::glass::active();
    let stage_over_orrery = rich_stage_open && glass_active;
    let base_side_w = cockpit_side_width(cockpit_area.width, &policy);
    let side_w = if rich_stage_open {
        let rich_target = ((u32::from(cockpit_area.width) * 42) / 100).clamp(46, 74) as u16;
        let max_side = cockpit_area.width.saturating_sub(62);
        base_side_w.max(rich_target.min(max_side))
    } else {
        base_side_w
    };
    let idle_agent_cap = policy.band(cockpit_area.width).idle_agent_height;
    let layout_input = crate::ui::surfaces::CockpitLayoutInput {
        area: cockpit_area,
        // When a Wave 3 Stage C+D bay is open in Glass mode, give the full upper/mid
        // right column to the Stage above the persistent live Orrery (zero empty void
        // and zero orphaned Fantasia stub above the panel).
        agent_active: agent_active && !stage_over_orrery,
        artifacts_active,
        reasoning_visible: reasoning_visible && !stage_over_orrery,
        side_width: side_w,
        idle_agent_height_cap: idle_agent_cap,
        backdrop,
        join,
    };
    let target_plan =
        crate::ui::surfaces::plan_cockpit_surfaces_with_policy(layout_input, None, &policy);
    let target_height = target_plan.agent_frame().map_or(0, |r| r.height);
    let animate = target_plan.agent_frame().is_some()
        && target_plan.artifacts_frame().is_some()
        && App::side_column_visuals_allowed()
        && app.terminal_focused
        && app.selection.is_none()
        && app.last_resize_at.elapsed() >= std::time::Duration::from_millis(180);
    let height = app.divider_motion.height(
        target_height,
        cockpit_area.height,
        Instant::now(),
        app.visual_motion,
        animate,
    );
    let plan =
        crate::ui::surfaces::plan_cockpit_surfaces_with_policy(layout_input, Some(height), &policy);

    let full_left_area = plan.transcript_frame().unwrap_or(cockpit_area);
    let agent_area = plan.agent_frame();
    let artifacts_area = plan.artifacts_frame();
    let (left_area, left_message_area) = match left_composer_h {
        Some(comp_h)
            if (agent_area.is_some() || artifacts_area.is_some())
                && full_left_area.height > comp_h.saturating_add(2) =>
        {
            let [tx_area, comp_area] = Layout::vertical([
                Constraint::Min(3),
                Constraint::Length(comp_h),
            ])
            .spacing(if glass_active { 0 } else { -1 })
            .areas(full_left_area);
            let comp_rect = if glass_active && comp_area.width >= 16 {
                // Clean 1-cell margin from the left window edge and from the single center
                // vertical divider so there is zero double-border stack against the divider
                // and the 3 straight PCB bus lines bridge cleanly from the chat box right rail.
                Rect::new(
                    comp_area.x.saturating_add(1),
                    comp_area.y,
                    comp_area.width.saturating_sub(2),
                    comp_area.height,
                )
            } else {
                comp_area
            };
            (tx_area, Some(comp_rect))
        }
        _ => (full_left_area, None),
    };

    // Register each panel's outer framed rect before rendering its contents.
    app.panel_frames
        .push(panels::PanelKind::Transcript, left_area);
    app.module_host.set_rect("core", left_area);
    if let Some(area) = agent_area {
        app.panel_frames.push(panels::PanelKind::AgentBay, area);
        app.module_host.set_rect("agent", area);
    }
    if let Some(area) = artifacts_area {
        app.panel_frames.push(panels::PanelKind::Artifacts, area);
        app.module_host.set_rect(
            if raytrace_active {
                "graph"
            } else {
                "artifacts"
            },
            area,
        );
    }

    // Side column first, transcript LAST: when panels share a border column the
    // transcript owns the final paint of that junction. Backdrop paint is
    // skipped entirely when `ANGEL_BACKDROP=off` (handled by the lean path above).
    let mut active_stage_rect: Option<Rect> = None;
    if plan.backdrop_mode.paints_in_process() {
        if let Some(area) = agent_area {
            agent_panel_view::render_agent_bay_in(frame, app, area, chrome);
        }
        if let Some(area) = artifacts_area {
            if stage_over_orrery && area.height >= 20 && area.width >= 20 {
                // Wave 3 Stage C+D Mashup: keep the live borderless Orrery anchored in
                // the exact bottom 15-row constellation band (preserving Core + all 3
                // composer->Core PCB wires) and dock the Stage bay cleanly above it,
                // shifted right of the center vertical divider seam.
                let orrery_h: u16 = 15.min(area.height / 3).max(11);
                let stage_h = area.height.saturating_sub(orrery_h);
                let orrery_rect = Rect::new(
                    area.x.saturating_add(1),
                    area.y.saturating_add(stage_h),
                    area.width.saturating_sub(1),
                    orrery_h,
                );
                let inset_l: u16 = if area.width >= 36 { 2 } else { 1 };
                let inset_r: u16 = if area.width >= 36 { 1 } else { 0 };
                let inset_t: u16 = u16::from(stage_h >= 12);
                let stage_area = Rect::new(
                    area.x.saturating_add(inset_l),
                    area.y.saturating_add(inset_t),
                    area.width.saturating_sub(inset_l + inset_r),
                    stage_h.saturating_sub(inset_t),
                );
                stage_view::render_borderless_orrery(frame, app, orrery_rect);
                stage_view::render_artifacts(frame, app, stage_area);
                active_stage_rect = Some(stage_area);
            } else {
                stage_view::render_artifacts(frame, app, area);
            }
        }
    }
    render_transcript(frame, app, left_area);
    // Clipboard source: live prose only (rail + tool-strip excluded; never
    // side-column cells). AgentBay registers its own text-only viewport.
    register_transcript_copy_pane(app, left_area);
    if plan.backdrop_mode.paints_in_process()
        && let Some(area) = artifacts_area
    {
        let pane_rect = active_stage_rect
            .or(app.orrery_borderless_area)
            .unwrap_or_else(|| mouse::inner_border(area));
        app.panes.push(mouse::PaneId::Artifacts, pane_rect);
    }
    left_message_area
}

pub(crate) fn render_selection_and_approval_overlays(frame: &mut Frame, app: &mut App) {
    if app.top_overlay() != Overlay::Approval {
        // The originating pane owns selection even when the pointer crosses a
        // panel boundary. Rebind only to its CURRENT text viewport: the AgentBay
        // registration excludes portraits/controls, and transcript excludes its
        // rail/tool strip. Missing or disjoint viewports cancel, never fall back
        // to another pane or to a stale rect.
        app.selection = app.selection.take().and_then(|mut sel| {
            if !crate::ui::surfaces::pane_accepts_clipboard(sel.pane) {
                return None;
            }
            let live = app.panes.rect_of(sel.pane)?;
            sel.rebind(live).then_some(sel)
        });
        if let Some(sel) = app.selection {
            let clip = sel.rect;
            if app.copy_requested {
                // Copy and highlight use the same freshly rebound text rect.
                let text = mouse::extract_text_in(frame.buffer_mut(), &sel, clip);
                if text.is_empty() {
                    app.pending_quick_lookup = None;
                    app.pending_clipboard = None;
                } else {
                    // Ordinary copying never starts tutoring.
                    app.pending_clipboard = Some(text);
                }
                app.copy_requested = false;
            }
            if std::mem::take(&mut app.explain_requested) {
                let text = mouse::extract_text_in(frame.buffer_mut(), &sel, clip);
                if !text.trim().is_empty() {
                    app.pending_tutor_selection = Some(text.chars().take(4000).collect());
                }
            }
            if let Some(sel) = app.selection.as_ref() {
                mouse::highlight_in(frame.buffer_mut(), sel, clip);
            }
        } else {
            app.copy_requested = false;
            if std::mem::take(&mut app.explain_requested) {
                app.system_msg(
                    "Select text, then press Ctrl-Alt-E to ask the tutor about it.".to_string(),
                );
            }
        }
        brain_route_view::render_agent_control_menu(frame, app);
        // The loop card paints first and the `/browser` picker over it, the
        // order `top_overlay` serves keys in. Match it in the final compositor
        // pass, independent of Stage route, media overlays, focus, and the
        // side column's available height.
        crate::ui::views::loop_view::render(frame, app);
        if app.settings_menu.is_some() {
            crate::ui::views::settings_view::render(frame, app);
        }
        if app.browser_picker.is_some() {
            render_browser_picker(frame, app);
        }
    }

    app.approval_hits.clear();
    let choice = app.approval_choice();
    #[cfg(feature = "glass")]
    if let Some(pa) = &app.pending_approval
        && crate::ui::glass::active()
        && let Some((card, hits)) = crate::ui::views::approval_view::card(
            frame.area(),
            &pa.prompt,
            pa.scope_label.as_deref(),
            choice,
        )
    {
        app.approval_hits = hits;
        crate::ui::glass::set_card(Some(card));
        return;
    }
    if let Some(pa) = &app.pending_approval {
        let root = frame.area();
        app.approval_hits = crate::ui::views::approval_view::paint_terminal(
            frame.buffer_mut(),
            root,
            &pa.prompt,
            pa.scope_label.as_deref(),
            choice,
        );
    }
}

fn agent_menu_area(
    root: Rect,
    anchor: Option<Rect>,
    desired_width: u16,
    desired_height: u16,
) -> Rect {
    let width = desired_width.min(root.width.saturating_sub(2)).max(1);
    let height = desired_height.min(root.height.saturating_sub(2)).max(1);
    let max_x = root.x + root.width.saturating_sub(width);
    let max_y = root.y + root.height.saturating_sub(height);
    let x = anchor
        .map(|area| area.x.min(max_x))
        .unwrap_or_else(|| root.x + root.width.saturating_sub(width) / 2);
    let y = anchor
        .map(|area| {
            let below = area.y.saturating_add(area.height);
            if below.saturating_add(height) <= root.y.saturating_add(root.height) {
                below
            } else {
                area.y.saturating_sub(height).max(root.y)
            }
        })
        .unwrap_or_else(|| root.y + root.height.saturating_sub(height) / 2)
        .min(max_y);
    Rect::new(x, y, width, height)
}

/// Opaque floating deck anchored to the MODEL/THINK rail. It is intentionally
/// terminal-native: exact runtime routes, exact model-supported effort levels,
/// disabled offline rows, and full keyboard parity.
/// `ANGEL_AGENT_INFO_HEADER` is launch config: read once per process. Tests
/// toggle it at runtime, so the test build keeps the live read (same rule as
/// `media::web_port`).
#[cfg(not(test))]
fn agent_info_header_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(env_agent_info_header)
}

#[cfg(test)]
fn agent_info_header_enabled() -> bool {
    env_agent_info_header()
}

fn env_agent_info_header() -> bool {
    std::env::var("ANGEL_AGENT_INFO_HEADER")
        .is_ok_and(|v| !matches!(v.trim(), "" | "0" | "off" | "false" | "no"))
}

pub(crate) fn ui(frame: &mut Frame, app: &mut App) {
    app.startup_intro.begin_frame(
        !app.messages.is_empty()
            || !app.partial.is_empty()
            || app.thinking.is_some()
            || app.pending_turn.is_some()
            || !App::side_column_visuals_allowed(),
        !app.input.is_empty(),
        app.visual_motion,
    );
    app.overwatch.set_peer_activity(
        if app.thinking.is_some() || app.pending_turn.is_some() {
            "turn"
        } else {
            "idle"
        },
    );
    app.overwatch.refresh();
    // The sleeping giant in the realm mirrors the same peer scan.
    let peer_now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    app.realm.note_peers(&app.overwatch.peers, peer_now_ms);
    // Peer transitions belong to the ambient world, not the conversation.
    // Drain them into diagnostics so routine activity never adds chat rows.
    for event in app.overwatch.peer_events.drain(..) {
        tracing::debug!("{}", event.notice_text());
    }
    let root = frame.area();
    // Name this frame's dialogs before any pane paints: a Kitty image
    // re-sends whole placeholder rows whenever it changes, repainting over a
    // dialog's unchanged cells, so image panes under a dialog draw in plain
    // cells instead. The model menu keeps last frame's box; it does not move.
    app.image_occluders.clear();
    crate::ui::views::setup_view::register_image_occlusion(root, app);
    if let Some(area) = crate::ui::views::loop_view::occluder(root, app) {
        app.image_occluders.push(area);
    }
    // The window's approval card is drawn over its pictures; only the
    // terminal modal needs the panes under it downgraded.
    if let Some(pa) = &app.pending_approval
        && !crate::ui::glass::active()
    {
        app.image_occluders
            .push(crate::ui::views::approval_view::terminal_area(
                root,
                &pa.prompt,
                pa.scope_label.as_deref(),
            ));
    }
    if app.agent_menu.is_some()
        && let Some(menu) = app.agent_menu_area
    {
        app.image_occluders.push(menu);
    }
    if app.moa_deck_owns_input() {
        app.image_occluders.push(root);
    }
    // Visual panes re-earn visibility every frame. Reset before the zero-area
    // return too: a resize, shell, image, or compact Core frame must pause
    // hidden reveal lifetime and cannot retain the preceding fast tick.
    app.world_pane_visible = false;
    app.realm.begin_stage_frame();
    app.scryglass.begin_frame();
    app.panes.clear();
    #[cfg(feature = "glass")]
    crate::ui::glass::set_card(None);
    if root.width == 0 || root.height == 0 {
        app.scryglass_drag = None;
        app.scryglass.finish_frame();
        app.viewer.clear_still();
        return;
    }
    // The render paths register their selectable content rects as they lay them out.
    app.agent_buttons.clear();
    app.agent_menu_hits.clear();
    app.agent_menu_area = None;
    app.agent_control_area = None;
    app.model_button_area = None;
    app.fantasia_gutter_area = None;
    app.orrery_borderless_area = None;
    app.stage_panel_geom = None;
    app.header_portrait_area = None;
    app.header_card_area = None;
    app.bay_portrait_area = None;
    app.agent_info_area = None;
    // Likewise rebuild the panel-frame registry used for border repair.
    app.panel_frames.clear();
    // Button hitboxes are frame-local. In particular, a focused game surface
    // must not inherit a stale Scryglass action from the preceding draw.
    app.world_buttons.clear();
    app.transcript_links.clear();
    app.object_dock.visible = false;
    app.tool_herald_area = None;
    app.tool_pill_area = None;
    app.tool_pill_ledger_area = None;
    app.tool_pill_tone = 0;
    app.dotmax_rail_area = None;
    app.dotmax_rail_mode = 0;
    app.dotmax_rail_intensity = 0;
    app.dotmax_rail_progress = 0;
    app.loop_dialog_hits.clear();
    crate::ui::glass::game_surface(app.dungeon_view_active());
    if let Some(index) = app.cart_on_screen() {
        app.image_occluders.push(root);
        app.viewer.clear_still();
        let harness = app.dungeon_harness_status();
        crate::ui::viz::cartridge_viz::render(frame, root, app.games.carts[index].as_mut(), &harness);
        crate::ui::views::setup_view::render(frame, root, app);
        render_selection_and_approval_overlays(frame, app);
        if let Some(pending) = app.pending_turn.as_mut() {
            pending.echo_drawn = true;
        }
        app.scryglass.finish_frame();
        app.settle_walk();
        return;
    }
    // Setup is a foreground object; the ordinary workspace keeps painting.
    if app.dungeon_view_active() {
        let harness = app.dungeon_harness_status();
        let facts = app.realm_facts();
        app.with_realm(|realm, cx| realm.prepare_game(cx));
        app.image_occluders.push(root);
        app.realm
            .draw_game(frame, root, &facts, &harness, &mut app.viewer);
        crate::ui::views::setup_view::render(frame, root, app);
        render_selection_and_approval_overlays(frame, app);
        if let Some(pending) = app.pending_turn.as_mut() {
            pending.echo_drawn = true;
        }
        app.scryglass.finish_frame();
        // The delve has the screen: no map to walk.
        app.settle_walk();
        // A friend's delve frame goes out to Kitty with this draw.
        app.viewer.flush_dot_upload(frame);
        return;
    }
    // One route-control snapshot serves every rail this frame (header strip,
    // header rail, agent bay) instead of re-taking club locks per rail.
    let chrome = FrameChrome::compute(&app.bag);
    if app.last_root_area != Some(root) {
        app.last_root_area = Some(root);
        app.last_resize_at = Instant::now();
    }
    // Condensed chrome: panels overlap by one cell so neighbors SHARE a single
    // border line (no gaps, no outer margin, no double borders). The junction
    // pass at the end of this fn repairs the shared corners into ├ ┤ ┬ ┴ ┼.
    let gap = panel_gap(root.width, root.height);
    let framed = root;
    // The header and footer are ONE combined box. With vertical room the header
    // is a bordered box holding the status line + keybind legend; its bottom
    // border is shared with the cockpit body below. On short terminals it is a
    // flat status row whose second row IS the body's top border (header_h = 2
    // keeps the row budget identical to the old flat strip).
    let box_chrome = gap > 0 && framed.height >= CHROME_BOX_MIN_HEIGHT;
    // Off by default (2026-07-22 operator request): the 6-row host/telemetry
    // info header never earned its space — the bay caption carries identity and
    // the bay footer carries telemetry. ANGEL_AGENT_INFO_HEADER=1 restores it.
    // A2: when ANGEL_BACKDROP=off the side bay is gone — do not spend layout or
    // paint on a side-column header plate that only mirrors that bay.
    let agent_info_header = box_chrome
        && framed.width >= 100
        && framed.height >= 30
        && app.module_host.is_running("agent")
        && app.live_modules.ui.show_agent
        && app.scryglass_enabled
        && agent_info_header_enabled()
        && crate::ui::surfaces::BackdropMode::from_env().shows_side_column();
    // Thin default: one content row (angelX/version, route chips, workspace).
    // The retired 6-row info header (`ANGEL_AGENT_INFO_HEADER=1`) keeps its split.
    let header_h = if box_chrome {
        if agent_info_header {
            6
        } else {
            agent_panel_view::HEADER_PORTRAIT_BOX_H
        }
    } else {
        2
    };
    // A running loop docks as a subheader strip between the header and the
    // body, sharing a border rule with each. It reserves its rows in the
    // layout — nothing floats over the transcript or the composer.
    let ticker_h = crate::ui::views::loop_view::ticker_rows(app, framed);
    let backdrop = crate::ui::surfaces::BackdropMode::from_env();
    let research_expanded = app.scryglass_enabled
        && app.research.expanded
        && app
            .scryglass
            .controller
            .resolved_scene(false, false, app.realm.quest_owns_pane())
            == crate::ui::scryglass::StageSurface::Research
        && app
            .module_host
            .focused()
            .is_some_and(|id| id.as_str() == "artifacts")
        && backdrop.paints_in_process();
    let agent_active_top = app.module_host.is_running("agent") && app.live_modules.ui.show_agent;
    let artifacts_active_top = app.live_modules.ui.show_artifacts
        && stage_view::artifacts_pane_active(
            app.module_host.is_running("artifacts"),
            app.scryglass.controller.route() == crate::ui::scryglass::StageRoute::Raytrace,
            app.lifecycle_ceremony_active(),
            false,
            app.scryglass.controller.route() == crate::ui::scryglass::StageRoute::Reinforce
                || app.tools.rl().running(),
        );
    let dual_column_composer = !(app.shell_focused && app.shell.is_some())
        && !app.viewer.has_image()
        && !research_expanded
        && app.focused_live_surface().is_none()
        && !app.moa_deck_owns_input()
        && root.width >= 100
        && root.height >= 30
        && app.scryglass_enabled
        && backdrop.shows_side_column()
        && (agent_active_top || artifacts_active_top);

    let (header_area, ticker_area, cockpit_area, mut message_area, left_composer_h) =
        if dual_column_composer {
            let mut section_constraints = vec![Constraint::Length(header_h)];
            if ticker_h > 0 {
                section_constraints.push(Constraint::Length(ticker_h));
            }
            section_constraints.push(Constraint::Min(1));
            let sections = Layout::vertical(section_constraints)
                .spacing(-1)
                .split(framed);
            let header_area = sections[0];
            let (ticker_area, body_area) = if ticker_h > 0 {
                (Some(sections[1]), sections[2])
            } else {
                (None, sections[1])
            };
            let side_w = cockpit_side_width(body_area.width, &app.live_modules.ui);
            let left_w = body_area
                .width
                .saturating_sub(side_w.saturating_sub(1))
                .max(24);
            let comp_h = crate::ui::views::status_view::composer_height(
                &app.input,
                left_w,
                body_area.height,
            );
            let fallback_msg = Rect::new(
                body_area.x,
                body_area.bottom().saturating_sub(comp_h),
                left_w.min(body_area.width),
                comp_h.min(body_area.height),
            );
            (header_area, ticker_area, body_area, fallback_msg, Some(comp_h))
        } else {
            let mut section_constraints = vec![Constraint::Length(header_h)];
            if ticker_h > 0 {
                section_constraints.push(Constraint::Length(ticker_h));
            }
            section_constraints.push(Constraint::Min(1));
            section_constraints.push(Constraint::Length(
                crate::ui::views::status_view::composer_height(
                    &app.input,
                    framed.width,
                    framed.height.saturating_sub(header_h + ticker_h),
                ),
            ));
            let sections = Layout::vertical(section_constraints)
                .spacing(if crate::ui::glass::active() { 0 } else { -1 })
                .split(framed);
            let header_area = sections[0];
            let (ticker_area, cockpit_area, raw_msg) = if ticker_h > 0 {
                (Some(sections[1]), sections[2], sections[3])
            } else {
                (None, sections[1], sections[2])
            };
            let message_area =
                if crate::ui::glass::active() && !app.shell_focused && raw_msg.width >= 16 {
                    Rect::new(
                        raw_msg.x.saturating_add(1),
                        raw_msg.y,
                        raw_msg.width.saturating_sub(2),
                        raw_msg.height,
                    )
                } else {
                    raw_msg
                };
            (header_area, ticker_area, cockpit_area, message_area, None)
        };

    let header_inner = frame_panel(
        frame,
        app,
        header_area,
        box_chrome,
        panels::PanelKind::Header,
    );
    app.module_host.set_rect("core", cockpit_area);
    if let Some(area) = ticker_area {
        app.panel_frames.push(panels::PanelKind::LoopTicker, area);
    }
    if agent_info_header {
        let side_w = cockpit_side_width(cockpit_area.width, &app.live_modules.ui);
        let divider_x = header_area.x + header_area.width.saturating_sub(side_w);
        let header_right = header_inner.x + header_inner.width;
        let left_area = Rect::new(
            header_inner.x,
            header_inner.y,
            divider_x.saturating_sub(header_inner.x),
            header_inner.height,
        );
        let info_area = Rect::new(
            divider_x.saturating_add(1),
            header_inner.y,
            header_right.saturating_sub(divider_x.saturating_add(1)),
            header_inner.height,
        );
        render_combined_header(frame, app, left_area, &chrome);
        app.agent_info_area = Some(info_area);
        render_agent_header_info(frame, app, info_area);
        frame.render_widget(
            Paragraph::new(
                (0..header_inner.height)
                    .map(|_| Line::from("│"))
                    .collect::<Vec<_>>(),
            )
            .style(Style::new().fg(HUD_DIM)),
            Rect::new(divider_x, header_inner.y, 1, header_inner.height),
        );
    } else {
        render_combined_header(frame, app, header_inner, &chrome);
    }

    if app.shell_focused && app.shell.is_some() {
        // The shell owns the whole cockpit body — borderless Stage C+D optical specimen plate
        // in Glass mode (zero legacy ASCII double-box frames), classic boxed pane in terminals.
        app.panel_frames
            .push(panels::PanelKind::Shell, cockpit_area);
        app.module_host.set_rect("shell", cockpit_area);
        let inner = if crate::ui::glass::active()
            && cockpit_area.width >= 16
            && cockpit_area.height >= 8
        {
            use ratatui::style::Color;
            let shell_area = Rect::new(
                cockpit_area.x.saturating_add(2),
                cockpit_area.y.saturating_add(1),
                cockpit_area.width.saturating_sub(4),
                cockpit_area.height.saturating_sub(1),
            );
            let hdr_x = shell_area.x.saturating_add(1);
            let hdr_w = shell_area.width.saturating_sub(2);
            let left_label = "STAGE · SHELL";
            let right_label = "^G return to chat";
            let pad = usize::from(
                hdr_w.saturating_sub((left_label.len() + right_label.len()) as u16),
            );
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(
                        left_label,
                        Style::new()
                            .fg(Color::Rgb(178, 222, 240))
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::raw(" ".repeat(pad)),
                    Span::styled(right_label, Style::new().fg(Color::Rgb(124, 152, 174))),
                ])),
                Rect::new(hdr_x, shell_area.y, hdr_w, 1),
            );
            let vp = Rect::new(
                shell_area.x.saturating_add(1),
                shell_area.y.saturating_add(1),
                shell_area.width.saturating_sub(2),
                shell_area.height.saturating_sub(2),
            );
            app.stage_panel_geom = Some(crate::ui::behavior_state::StagePanelGeom {
                panel: shell_area,
                viewport: Some(vp),
                chip: None,
                chip_prev: None,
                chip_next: None,
                kind: 8,
                item_count: 0,
                item_index: 0,
                chip_active: false,
            });
            Rect::new(
                vp.x.saturating_add(1),
                vp.y.saturating_add(1),
                vp.width.saturating_sub(2),
                vp.height.saturating_sub(2),
            )
        } else {
            let block = Block::default()
                .borders(Borders::ALL)
                .style(panel_style())
                .border_style(HUD_BLUE_BORDER_STYLE)
                .title(crate::ui::views::status_view::shell_focus_title());
            let inner = block.inner(cockpit_area);
            frame.render_widget(block, cockpit_area);
            inner
        };
        app.resize_shell_to_area(inner);
        if let Some(shell) = app.shell.as_ref() {
            shell.render(frame, inner);
        }
        // The shell's content rect is selectable too (used only when the PTY
        // program isn't tracking the mouse — see `on_mouse`).
        app.panes.push(mouse::PaneId::Shell, inner);
    } else if app.viewer.has_image() {
        // `/show` loaded an image → full-area view until `/hide`.
        app.panel_frames
            .push(panels::PanelKind::Image, cockpit_area);
        app.module_host.set_rect("image", cockpit_area);
        let inner = {
            let title = app.image_viewer_title();
            let block = Block::default()
                .borders(Borders::ALL)
                .style(panel_style())
                .border_style(HUD_BLUE_BORDER_STYLE)
                .title(title.as_ref());
            let inner = block.inner(cockpit_area);
            frame.render_widget(block, cockpit_area);
            inner
        };
        app.viewer.render(frame, inner);
    } else if app.scryglass_enabled
        && app.research.expanded
        && app
            .scryglass
            .controller
            .resolved_scene(false, false, app.realm.quest_owns_pane())
            == crate::ui::scryglass::StageSurface::Research
        && app
            .module_host
            .focused()
            .is_some_and(|id| id.as_str() == "artifacts")
        && crate::ui::surfaces::BackdropMode::from_env().paints_in_process()
    {
        let expanded_area = if crate::ui::glass::active()
            && cockpit_area.width >= 20
            && cockpit_area.height >= 12
        {
            Rect::new(
                cockpit_area.x.saturating_add(2),
                cockpit_area.y.saturating_add(1),
                cockpit_area.width.saturating_sub(4),
                cockpit_area.height.saturating_sub(2),
            )
        } else {
            cockpit_area
        };
        app.panel_frames
            .push(panels::PanelKind::Artifacts, expanded_area);
        app.module_host.set_rect("artifacts", expanded_area);
        stage_view::render_artifacts(frame, app, expanded_area);
        app.panes.push(mouse::PaneId::Artifacts, expanded_area);
    } else if let Some((id, surface)) = app.focused_live_surface() {
        let block = hud_block(surface.title.as_str());
        let lines = surface.lines.iter().cloned().map(Line::from).collect::<Vec<_>>();
        frame.render_widget(Paragraph::new(lines).block(block).wrap(Wrap { trim: false }), cockpit_area);
        app.module_host.set_rect(&id, cockpit_area);
    } else if root.width < 100 || root.height < 30 {
        // On compact terminals F3/F4 become true full-body focus modes. This
        // keeps the portrait and Scryglass useful instead of leaving the focus
        // key pointed at a side column the layout has collapsed away.
        // A2: ANGEL_BACKDROP=off still means no backdrop paint — even on compact
        // agent/artifacts focus, so the text path stays lean and consistent.
        let paint_backdrops = app.scryglass_enabled
            && crate::ui::surfaces::BackdropMode::from_env().paints_in_process();
        let glass_idle_stage = crate::ui::glass::active() && !app.has_open_stage();
        match app.module_host.focused().map(|id| id.as_str()) {
            Some("artifacts")
                if paint_backdrops && app.live_modules.ui.show_artifacts && !glass_idle_stage =>
            {
                app.panel_frames
                    .push(panels::PanelKind::Artifacts, cockpit_area);
                app.module_host.set_rect("artifacts", cockpit_area);
                stage_view::render_artifacts(frame, app, cockpit_area);
                app.panes
                    .push(mouse::PaneId::Artifacts, mouse::inner_border(cockpit_area));
            }
            Some("agent") if paint_backdrops && app.live_modules.ui.show_agent => {
                app.panel_frames
                    .push(panels::PanelKind::AgentBay, cockpit_area);
                app.module_host.set_rect("agent", cockpit_area);
                agent_panel_view::render_agent_bay_in(frame, app, cockpit_area, &chrome);
            }
            _ => {
                app.panel_frames
                    .push(panels::PanelKind::Transcript, cockpit_area);
                app.module_host.set_rect("core", cockpit_area);
                render_transcript(frame, app, cockpit_area);
                // A6: compact Core must register the same prose-only copy rect as
                // the wide path (exclude scroll rail + live tool strip). Full
                // inner_border used to let selection sample chrome cells.
                register_transcript_copy_pane(app, cockpit_area);
            }
        }
    } else {
        if let Some(left_msg) = render_cockpit_with_agent_panels_and_composer(
            frame,
            app,
            cockpit_area,
            left_composer_h,
            &chrome,
        ) {
            message_area = left_msg;
        }
    }

    // Re-publish the exact resolved Input frame rect (especially in dual-column
    // Concept J mode where the composer sits at the bottom of the left column).
    app.panel_frames
        .push(panels::PanelKind::Input, message_area);

    // The bottom strip (input / working metrics / shell hint) is its own floating
    // box. Register its chrome-free content rect for mouse hit-testing now that
    // the body has laid out.
    app.panes
        .push(mouse::PaneId::Input, mouse::inner_border(message_area));

    if app.shell_focused {
        if crate::ui::glass::active() {
            let hint_area = Rect::new(
                message_area.x.saturating_add(3),
                message_area.y.saturating_add(message_area.height / 2),
                message_area.width.saturating_sub(6),
                1,
            );
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(
                        "$> ",
                        Style::new().fg(ratatui::style::Color::Rgb(116, 204, 232)),
                    ),
                    Span::styled(
                        "shell focused · keys go to the shell · ^G return to chat",
                        Style::new().fg(ratatui::style::Color::Rgb(118, 146, 168)),
                    ),
                ])),
                hint_area,
            );
        } else {
            let hint = Paragraph::new(crate::ui::views::status_view::shell_hint())
                .style(dim_panel_style())
                .block(hud_block(" shell "));
            frame.render_widget(hint, message_area);
        }
    } else {
        render_message_composer(frame, app, message_area);
    }

    merge_frame_borders(frame, app, box_chrome);
    // In Optical Glass mode, seamlessly weld the chat box's top-left corner into a
    // clean `├` T-junction whenever the integrated sci-fi tool action tab is docked
    // directly adjoining `message_area.y` above it.
    if crate::ui::glass::active()
        && !app.shell_focused
        && let Some(pill) = app.tool_pill_area
        && pill.x == message_area.x
        && pill.bottom() == message_area.y
        && let Some(cell) = frame.buffer_mut().cell_mut((message_area.x, message_area.y))
        && cell.symbol() == "┌"
    {
        cell.set_symbol("├");
    }
    // Formation is an operator control surface, not a Stage route that a
    // resident image can cover. Paint it after every body pane and rebuild
    // hit targets for the visible board rather than the covered world.
    if app.moa_deck_owns_input() {
        app.world_pane_visible = false;
        app.realm.clear_map_view();
        app.scryglass.begin_frame();
        app.scryglass.surface = crate::ui::scryglass::StageSurface::Moa;
        app.agent_buttons
            .retain(|(rect, _)| !rect.intersects(cockpit_area));
        app.world_buttons.clear();
        app.panes.clear();
        if crate::ui::glass::active() {
            app.fantasia_gutter_area = None;
            app.orrery_borderless_area = None;
            app.dotmax_rail_area = None;
        }
        let moa_area = if crate::ui::glass::active()
            && cockpit_area.width >= 32
            && cockpit_area.height >= 12
        {
            Rect::new(
                cockpit_area.x.saturating_add(3),
                cockpit_area.y.saturating_add(1),
                cockpit_area.width.saturating_sub(6),
                cockpit_area.height.saturating_sub(2),
            )
        } else {
            cockpit_area
        };
        app.panes
            .push(mouse::PaneId::Artifacts, mouse::inner_border(moa_area));
        app.module_host.set_rect("artifacts", moa_area);
        frame.render_widget(Clear, cockpit_area);
        render_moa_deck(frame, app, moa_area);
    }
    crate::ui::object_dock::render_overlay(frame, app);
    crate::ui::views::setup_view::render(frame, root, app);
    render_selection_and_approval_overlays(frame, app);
    publish_behavior_frame_snapshot(app, root, header_area, message_area);
    // The frame that carries a just-submitted turn's echo has now been built;
    // `advance` may launch the deferred pre-flight on the next tick.
    if let Some(pending) = app.pending_turn.as_mut() {
        pending.echo_drawn = true;
    }
    app.scryglass.finish_frame();
    // Validate against the completed frame registry, not halfway through
    // layout while panes have been cleared but not yet re-registered.
    if !app.scryglass.visible
        || !app.scryglass.renderable
        || app.scryglass_drag.is_some_and(|drag| {
            Some(drag.rect) != app.panes.rect_of(mouse::PaneId::Artifacts)
                || drag.surface != app.scryglass.surface
                || app
                    .module_host
                    .focused()
                    .is_none_or(|id| id.as_str() != "artifacts")
        })
    {
        app.scryglass_drag = None;
    }
    // Walk mode lasts while the map it walks is on screen and in focus.
    app.settle_walk();
    if !app.still_active() {
        app.viewer.clear_still();
    }
    app.viewer.flush_dot_upload(frame);
    app.startup_intro.flush_upload(frame);
}

thread_local! {
    // Junction repair walks a handful of panel boxes every frame. Keep the
    // filtered Rect list in TLS so a steady draw does not heap-allocate it.
    static MERGE_RECTS: std::cell::RefCell<Vec<Rect>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

fn publish_behavior_frame_snapshot(
    app: &App,
    root: Rect,
    header_area: Rect,
    message_area: Rect,
) {
    let active_entry = app.tool_strip.current().filter(|entry| !entry.done);
    let active_node_hint = active_entry.map(|entry| {
        let act = crate::ui::views::agent_view::classify_computer_activity(&entry.name, &entry.args);
        crate::ui::behavior_state::OrreryNode::from_subsystem(
            act.subsystem,
            act.bay_verb,
            &entry.args,
        )
    });
    let just_verified = app.portrait_turn_marker.is_some_and(|(marker, at)| {
        matches!(
            marker,
            crate::ui::views::agent_view::PortraitMarker::Victory
                | crate::ui::views::agent_view::PortraitMarker::Recovery
        ) && at.elapsed() < std::time::Duration::from_secs(2)
    });
    let full_body_overlay = app.shell_focused || app.moa_deck_owns_input();
    let rects = crate::ui::behavior_state::PaneRects {
        root,
        header: Some(header_area),
        loop_ticker: app.panel_frames.get(panels::PanelKind::LoopTicker),
        model_button: app.model_button_area,
        model_menu: app.agent_menu_area,
        menu_geom: app.agent_menu_geom,
        transcript: (!full_body_overlay)
            .then(|| app.panel_frames.get(panels::PanelKind::Transcript))
            .flatten(),
        composer: (!app.shell_focused).then_some(message_area),
        agent_bay: (!full_body_overlay)
            .then(|| app.panel_frames.get(panels::PanelKind::AgentBay))
            .flatten(),
        fantasia_gutter: (!full_body_overlay).then_some(app.fantasia_gutter_area).flatten(),
        orrery_canvas: (!full_body_overlay)
            .then(|| {
                app.orrery_borderless_area
                    .or_else(|| app.panel_frames.get(panels::PanelKind::Artifacts))
            })
            .flatten(),
        orrery_borderless: app.orrery_borderless_area.is_some()
            && !full_body_overlay
            && !app.viewer.has_image(),
        stage_panel: app.stage_panel_geom,
        menu_open: app.agent_menu.is_some(),
        tool_pill: (!full_body_overlay).then_some(app.tool_pill_area).flatten(),
        tool_pill_ledger: (!full_body_overlay)
            .then_some(app.tool_pill_ledger_area)
            .flatten(),
        tool_pill_tone: app.tool_pill_tone,
        tool_pill_open: app.tool_strip.ledger_open(),
        dotmax_rail: (!full_body_overlay).then_some(app.dotmax_rail_area).flatten(),
        dotmax_rail_mode: app.dotmax_rail_mode,
        dotmax_rail_intensity: app.dotmax_rail_intensity,
        dotmax_rail_progress: app.dotmax_rail_progress,
    };
    crate::ui::behavior_state::publish_frame(
        rects,
        app.thinking.is_some() || app.bg_job.is_some(),
        active_entry.is_some(),
        active_node_hint,
        app.pending_approval.is_some(),
        just_verified,
    );
}

/// Run the collapsed-border junction repair over this frame's panel boxes.
/// Borderless surfaces (Glass header bar, frameless Fantasia bay, borderless
/// Orrery) are excluded so they never inject phantom junction arms.
fn merge_frame_borders(frame: &mut Frame, app: &App, header_boxed: bool) {
    let glass_active = crate::ui::glass::active();
    let header_bordered = header_boxed && !glass_active;
    let orrery_borderless =
        app.orrery_borderless_area.is_some() || app.stage_panel_geom.is_some();
    let fantasia_frameless = app.fantasia_gutter_area.is_some();
    MERGE_RECTS.with(|scratch| {
        let mut rects = scratch.borrow_mut();
        rects.clear();
        rects.extend(
            app.panel_frames
                .iter()
                .filter(|(kind, _)| {
                    (header_bordered || *kind != panels::PanelKind::Header)
                        && (!glass_active || *kind != panels::PanelKind::LoopTicker)
                        && (!glass_active || *kind != panels::PanelKind::Transcript)
                        && (!glass_active || *kind != panels::PanelKind::Shell)
                        && (!orrery_borderless || *kind != panels::PanelKind::Artifacts)
                        && (!fantasia_frameless || *kind != panels::PanelKind::AgentBay)
                })
                .map(|(_, r)| r),
        );
        hud::merge_panel_borders(frame.buffer_mut(), &rects);
    });
}

pub(crate) fn render_message_composer(frame: &mut Frame, app: &mut App, area: Rect) {
    crate::ui::angelface::note_region(crate::ui::angelface::Region::Composer, area);
    let intent = crate::ui::views::status_view::composer_intent(&app.input);
    let busy = app.flight_owner().is_agent_busy();
    let steerable = matches!(
        intent,
        crate::ui::views::status_view::ComposerIntent::Empty
            | crate::ui::views::status_view::ComposerIntent::Message
    );
    let composer_selection = app.composer_selection_range();
    // Staged Ctrl-V screenshots ride the composer title. The removal hint holds
    // only while Esc has no interrupt or cancel to make (that is when Esc
    // removes them).
    let attachment_chip = app.clipboard_paste.chip(!busy);
    // Steer hint rides the title while a turn/bg job holds the slot (steer.rs).
    let mut title = crate::ui::views::status_view::composer_frame_title(
        intent,
        area.width.saturating_sub(2) as usize,
        crate::ui::views::status_view::ComposerTitleState {
            busy,
            steerable,
            vim_normal: app.vim_mode.then_some(app.vim_normal),
            selection_len: composer_selection.map(|(start, end)| end - start),
            steer_queued: app.steer_queue.len(),
            moa_chip: app.moa_arm_chip().as_deref(),
            attachment_chip: attachment_chip.as_deref(),
        },
    );
    if let Some(draft) = &app.tutor_draft {
        title = format!(" Tutor · {} · Esc returns to work ", draft.name).into();
    }
    // A live response can push a transcript acknowledgement off screen. Keep
    // operator cancellation visible in the fixed composer chrome while the
    // worker settles, without changing the worker's drain semantics.
    if let Some(thinking) = app.thinking.as_ref()
        && thinking.cancel.load(std::sync::atomic::Ordering::Relaxed)
    {
        let acknowledgement = if thinking.is_draining() {
            "hard-stopped"
        } else {
            "interrupting"
        };
        let existing = title.trim().strip_prefix("A> ").unwrap_or(title.trim());
        title = if existing.is_empty() {
            format!(" A> {acknowledgement} ").into()
        } else {
            format!(" A> {acknowledgement} · {existing} ").into()
        };
    }
    let inner_w = area.width.saturating_sub(2) as usize;
    let inner_h = area.height.saturating_sub(2);
    let cursor = app.cursor;
    let input = app.input.as_str();
    let mut composer: crate::ui::views::status_view::ComposerView<'_> =
        crate::ui::views::status_view::composer_view_with_selection(
            input,
            inner_w,
            inner_h,
            cursor,
            composer_selection,
        );
    let cursor_position = composer_cursor_position(app, area, &composer);
    // Dim ghost completion while composing a bare slash command (Tab still
    // commits). Also covers the old /loop and /handoff-rl usage ghosts.
    if app.tutor_draft.is_none()
        && input.starts_with('/')
        && cursor == input.chars().count()
        && !input.chars().any(char::is_whitespace)
    {
        if let Some(first) = composer.lines.get_mut(0) {
            *first = input_line_with_slash_ghost(input, input, cursor);
        }
    } else if intent == crate::ui::views::status_view::ComposerIntent::Empty {
        if composer.lines.is_empty() {
            composer.lines.push(if app.tutor_draft.is_some() {
                Line::from(Span::styled("Ask a question…", Style::new().fg(HUD_DIM)))
            } else {
                crate::ui::views::status_view::live_composer_placeholder(
                    busy,
                    inner_w,
                    &app.live_modules.ui,
                )
            });
        } else if let Some(first) = composer.lines.get_mut(0) {
            *first = if app.tutor_draft.is_some() {
                Line::from(Span::styled("Ask a question…", Style::new().fg(HUD_DIM)))
            } else {
                crate::ui::views::status_view::live_composer_placeholder(
                    busy,
                    inner_w,
                    &app.live_modules.ui,
                )
            };
        }
        // Empty drafts only need the placeholder row; drop any residual rows so
        // a previously multi-line ghost cannot keep a second bright line.
        composer.lines.truncate(1);
    }
    // Full-width pad: short lines must rewrite every cell. Without this, a
    // cleared draft leaves the right half of a prior long message glowing in
    // the composer (bright teal residue under the dim "Add guidance…" hint).
    crate::ui::views::status_view::pad_composer_lines(&mut composer.lines, inner_w);
    // Fill unused rows of the composer pane with blank padded lines so a
    // multi-line draft that shrinks cannot leave lower-row ghosts either.
    while composer.lines.len() < inner_h as usize {
        composer.lines.push(Line::from(Span::styled(
            crate::ui::views::status_view::pad_composer_row("", inner_w),
            Style::new().fg(crate::ui::hud::HUD_TEXT),
        )));
    }

    // The composer frame is a state rail: blue means a message is ready, gold
    // means a local command, coral asks for a deliberate second look, and live
    // phosphor means Enter will steer the running agent. Critical emphasis uses
    // opacity only and settles completely when motion is reduced or disabled.
    let glass_active = crate::ui::glass::active();
    let vt = hud::visual_theme();
    let (mut border_style, mut title_style) = match intent {
        crate::ui::views::status_view::ComposerIntent::Empty => (
            Style::new().fg(if glass_active {
                match vt {
                    hud::VisualTheme::Neon => ratatui::style::Color::Rgb(92, 74, 158),
                    hud::VisualTheme::Matrix => ratatui::style::Color::Rgb(28, 102, 62),
                    _ => ratatui::style::Color::Rgb(54, 78, 98),
                }
            } else {
                HUD_DIM
            }),
            Style::new().fg(hud::theme_accent_fg()).add_modifier(Modifier::BOLD),
        ),
        crate::ui::views::status_view::ComposerIntent::Message => (
            if glass_active {
                Style::new().fg(match vt {
                    hud::VisualTheme::Neon => ratatui::style::Color::Rgb(86, 174, 248),
                    hud::VisualTheme::Matrix => ratatui::style::Color::Rgb(42, 198, 114),
                    _ => ratatui::style::Color::Rgb(84, 146, 194),
                })
            } else {
                HUD_BLUE_BORDER_STYLE
            },
            Style::new().fg(hud::theme_accent_fg()).add_modifier(Modifier::BOLD),
        ),
        crate::ui::views::status_view::ComposerIntent::Command => (
            Style::new().fg(hud::HUD_GOLD),
            Style::new().fg(hud::HUD_GOLD).add_modifier(Modifier::BOLD),
        ),
        crate::ui::views::status_view::ComposerIntent::CriticalCommand => (
            Style::new().fg(hud::HUD_DANGER),
            Style::new()
                .fg(hud::HUD_DANGER)
                .add_modifier(Modifier::BOLD),
        ),
    };
    if busy && intent != crate::ui::views::status_view::ComposerIntent::CriticalCommand {
        border_style = Style::new().fg(hud::theme_accent_fg());
        title_style = Style::new()
            .fg(hud::theme_accent_fg())
            .add_modifier(Modifier::BOLD);
    }
    if intent == crate::ui::views::status_view::ComposerIntent::CriticalCommand
        && app.visual_motion == crate::ui::viz::lifecycle_viz::MotionMode::Full
        && (app
            .visual_motion
            .chrome_elapsed(app.started, app.started)
            .as_millis()
            / 450)
            .is_multiple_of(2)
    {
        border_style = border_style.add_modifier(Modifier::DIM);
        title_style = title_style.add_modifier(Modifier::DIM);
    }
    let mut block = hud_block(title.as_ref())
        .border_style(border_style)
        .title_style(title_style);
    if title.trim().is_empty() {
        block = hud_block("")
            .border_style(border_style)
            .title_style(title_style);
    } else if glass_active && app.tool_pill_area.is_some() {
        // Keep the top-left of the chat box clear for the integrated sci-fi tool action tab.
        block = block.title_alignment(ratatui::layout::Alignment::Right);
    }
    let input = Paragraph::new(composer.lines)
        .style(panel_style())
        .block(block);
    frame.render_widget(input, area);
    if cursor_position.is_some()
        && app.tutor_draft.is_none()
        && app.input.starts_with('/')
        && cursor == app.input.chars().count()
        && !app.input.chars().any(char::is_whitespace)
    {
        render_slash_palette(
            frame,
            area,
            app.input.as_str(),
            app.slash_palette_cursor.unwrap_or(0),
        );
    }
    if let Some(position) = cursor_position {
        frame.set_cursor_position(position);
    }
}

/// Floating slash-command palette anchored cleanly above the composer while
/// typing a bare `/...` prefix. Uses the unified modal HUD palette and yields
/// naturally to any higher z-order modal (setup, loop console, approval).
pub(crate) fn render_slash_palette(
    frame: &mut Frame,
    composer_area: Rect,
    input: &str,
    selected_idx: usize,
) {
    use crate::ui::hud::{HUD_TEXT, hud_modal_block, modal_bg, pick_bg, popover_border_fg};
    let modal_bg = modal_bg();
    let pick_bg = pick_bg();
    let entries = crate::ui::input::slash_palette_entries(input, 6);
    if entries.is_empty() || composer_area.width < 40 || composer_area.y < 8 {
        return;
    }
    let max_rows = (composer_area.y.saturating_sub(4) as usize).min(entries.len());
    if max_rows == 0 {
        return;
    }
    let height = (max_rows + 3) as u16; // borders + rows + footer hint
    let width = composer_area.width.min(72);
    let popup = Rect {
        x: composer_area.x,
        y: composer_area.y.saturating_sub(height),
        width,
        height,
    };
    let inner_w = width.saturating_sub(2) as usize;
    let total_matches = crate::ui::input::slash_command_matches(input).len();
    let typed = input.trim_start_matches('/');
    let count_suffix = if total_matches > max_rows {
        format!(" ({max_rows} of {total_matches})")
    } else {
        String::new()
    };
    let title = if typed.is_empty() {
        format!(" Commands{count_suffix} ")
    } else {
        format!(" Commands · /{typed}{count_suffix} ")
    };
    let cmd_col = entries[..max_rows]
        .iter()
        .map(|(name, _)| name.len() + 2)
        .max()
        .unwrap_or(10)
        .clamp(10, 18);
    let selected_row = selected_idx.min(max_rows.saturating_sub(1));
    let mut lines: Vec<Line<'static>> = Vec::with_capacity(max_rows + 1);
    for (idx, (name, desc)) in entries.into_iter().take(max_rows).enumerate() {
        let selected = idx == selected_row;
        let cmd_text = format!("/{name:<w$}", w = cmd_col.saturating_sub(1));
        let prefix = if selected { " ▸ " } else { "   " };
        let desc_budget = inner_w.saturating_sub(prefix.chars().count() + cmd_text.chars().count() + 1);
        let desc_clipped: String = if desc.chars().count() > desc_budget && desc_budget > 1 {
            format!("{}…", desc.chars().take(desc_budget - 1).collect::<String>())
        } else {
            desc.chars().take(desc_budget).collect()
        };
        let row_bg = if selected { pick_bg } else { modal_bg };
        let used = prefix.chars().count() + cmd_text.chars().count() + desc_clipped.chars().count();
        let pad = " ".repeat(inner_w.saturating_sub(used));
        lines.push(Line::from(vec![
            Span::styled(
                prefix,
                Style::new()
                    .fg(if selected { HUD_PHOSPHOR } else { HUD_DIM })
                    .bg(row_bg)
                    .add_modifier(if selected { Modifier::BOLD } else { Modifier::empty() }),
            ),
            Span::styled(
                cmd_text,
                Style::new()
                    .fg(if selected { HUD_TEXT } else { HUD_BLUE })
                    .bg(row_bg)
                    .add_modifier(if selected { Modifier::BOLD } else { Modifier::empty() }),
            ),
            Span::styled(
                format!("{desc_clipped}{pad}"),
                Style::new().fg(HUD_DIM).bg(row_bg),
            ),
        ]));
    }
    let footer = " ↑↓ select · Tab complete · Enter run · /help all";
    let footer_clipped: String = footer.chars().take(inner_w).collect();
    let footer_pad = " ".repeat(inner_w.saturating_sub(footer_clipped.chars().count()));
    lines.push(Line::from(Span::styled(
        format!("{footer_clipped}{footer_pad}"),
        Style::new().fg(HUD_DIM).bg(modal_bg),
    )));
    frame.render_widget(Clear, popup);
    let block = hud_modal_block(title).border_style(Style::new().fg(popover_border_fg()));
    frame.render_widget(
        Paragraph::new(lines)
            .style(Style::new().fg(HUD_TEXT).bg(modal_bg))
            .block(block),
        popup,
    );
}

/// Publish a caret only while the composer owns text input. Ratatui hides the
/// terminal cursor when a frame does not set a position, so modal surfaces and
/// an empty focused Stage deliberately return `None`.
pub(crate) fn composer_cursor_position(
    app: &App,
    area: Rect,
    composer: &crate::ui::views::status_view::ComposerView<'_>,
) -> Option<ratatui::layout::Position> {
    let inner_width = area.width.saturating_sub(2);
    let inner_height = area.height.saturating_sub(2);
    if inner_width == 0 || inner_height == 0 || !app.terminal_focused {
        return None;
    }
    if app.top_overlay() != Overlay::None || app.shell_focused {
        return None;
    }
    let stage_focused = app
        .module_host
        .focused()
        .is_some_and(|id| id.as_str() == "artifacts");
    if stage_focused && app.input.is_empty() {
        return None;
    }

    let (cursor_col, cursor_row) = if composer.cursor_col >= inner_width
        && composer.cursor_row.saturating_add(1) < inner_height
    {
        // An insertion point immediately after an exact-width row belongs at
        // the start of the next row. Clamping it onto the last occupied cell
        // makes the caret visibly cover the final character.
        (0, composer.cursor_row + 1)
    } else {
        (
            composer.cursor_col.min(inner_width - 1),
            composer.cursor_row.min(inner_height - 1),
        )
    };
    Some(ratatui::layout::Position::new(
        area.x.saturating_add(1).saturating_add(cursor_col),
        area.y.saturating_add(1).saturating_add(cursor_row),
    ))
}

/// Reserve one row for a persistent escape hatch on visual/game surfaces.
/// Keeping the footer outside the scene prevents a back label from painting
/// over braille art or a progress line.
fn visual_panel_body(inner: Rect) -> (Rect, Option<Rect>) {
    if inner.height < 2 {
        return (inner, None);
    }
    let body = Rect {
        height: inner.height - 1,
        ..inner
    };
    let footer = Rect {
        y: inner.y + inner.height - 1,
        height: 1,
        ..inner
    };
    (body, Some(footer))
}

fn render_panel_back(frame: &mut Frame, app: &mut App, footer: Rect) {
    render_scene_caption(
        frame,
        app,
        footer,
        Line::from(""),
        &[("Back", WorldButton::Back)],
    );
}

pub(crate) fn test_backend_text(backend: &TestBackend) -> String {
    let buffer = backend.buffer();
    let area = *buffer.area();
    let width = area.width as usize;
    let height = area.height as usize;
    let mut out = String::with_capacity((width + 1) * height);
    for row in buffer.content().chunks(width) {
        let visible = row
            .iter()
            .rposition(|cell| cell.symbol() != " ")
            .map(|idx| idx + 1)
            .unwrap_or(0);
        if visible == 0 {
            out.push('\n');
            continue;
        }
        for cell in &row[..visible] {
            out.push_str(cell.symbol());
        }
        out.push('\n');
    }
    out
}

fn render_preview_with_viewer(width: u16, height: u16, viewer: Viewer) -> std::io::Result<String> {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).expect("TestBackend is infallible");
    let mut app = App::preview(viewer);
    terminal
        .draw(|frame| ui(frame, &mut app))
        .expect("TestBackend is infallible");
    Ok(test_backend_text(terminal.backend()))
}

pub(crate) fn render_preview_text(width: u16, height: u16) -> std::io::Result<String> {
    render_preview_with_viewer(width, height, Viewer::static_preview())
}

pub(crate) fn render_portrait_preview_text(width: u16, height: u16) -> std::io::Result<String> {
    render_preview_with_viewer(width, height, Viewer::portrait_preview())
}

/// Headless screenshot aid for the three Reinforce evidence lenses. The
/// deterministic record is visibly marked illustrative in every non-branch
/// view and must never be presented as benchmark evidence.
pub(crate) fn render_rl_preview_text(
    view: crate::ui::viz::rl_viz::RlView,
    width: u16,
    height: u16,
) -> std::io::Result<String> {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).expect("TestBackend is infallible");
    let mut app = App::preview(Viewer::static_preview());
    let _ = app
        .module_host
        .focus(&crate::platform::runtime::ModuleId::new("artifacts"));
    app.scryglass
        .navigate(crate::ui::scryglass::StageRoute::Reinforce);
    app.rl_view = view;
    app.tools.rl().mode = crate::drive::rl_ctl::RlMode::Campaign;
    {
        let rl = app.tools.rl();
        let mut progress = rl.progress.lock().unwrap_or_else(|lock| lock.into_inner());
        progress.planned_attempts = 81;
        progress.replace_points(
            (0..=80)
                .map(|index| {
                    let phase = index as f32 / 80.0;
                    let reward =
                        (0.14 + phase * 0.78 + (phase * 28.0).sin() * 0.035).clamp(0.0, 1.0);
                    crate::drive::rl_ctl::RunPoint {
                        step: index * 5,
                        reward,
                        latency_ms: 4_000 + (index as u64 * 37) % 900,
                    }
                })
                .collect(),
        );
        progress.outcome = Some(Ok(crate::drive::rl_ctl::CampaignOutcome {
            attempted: 81,
            passed: 74,
            red: 7,
            rounds: 1,
            promoted_rounds: 1,
            policy_version: 1,
            decision: "promoted".to_string(),
            mean_delta: Some(0.50),
            validated: true,
            audit_supplied: true,
            release_sha256: Some("0".repeat(64)),
            solve_rate: Some(0.90),
            advantage_variance: Some(0.0625),
            reflection: true,
            accepted_entry: Some("rl-policy".to_string()),
            accepted_event: Some("preview".to_string()),
            report_path: "illustrative://reinforce/panel.json".to_string(),
            route: crate::agent::club::RouteIdentity {
                driver: "illustrative".to_string(),
                model: None,
                reasoning_effort: None,
            },
            wall_s: 184.0,
        }));
        progress
            .log_tail
            .push_back("ILLUSTRATIVE RL PANEL · replace with a live /rl record".to_string());
    }
    app.statusline =
        Some("ILLUSTRATIVE RL PANEL · use measured /rl evidence for external claims".to_string());
    terminal
        .draw(|frame| ui(frame, &mut app))
        .expect("TestBackend is infallible");
    Ok(test_backend_text(terminal.backend()))
}

pub(crate) fn render_research_preview_text(
    lens: crate::drive::research_workspace::Lens,
    width: u16,
    height: u16,
) -> std::io::Result<String> {
    use crate::agent::harness::{ExecutionOutcome, ToolEventId, ToolOutcome, VerificationOutcome};
    let mut app = App::preview(Viewer::static_preview());
    app.open_research(None);
    app.research.expanded = true;
    app.research.illustrative = true;
    let operations = [
        (
            "read_file",
            "TASK.md · establish the optimization target",
            "Baseline and supported shapes inspected",
            VerificationOutcome::NotApplicable,
        ),
        (
            "delegate",
            "Council · compare memory-layout hypotheses",
            "Three approaches returned with tradeoffs",
            VerificationOutcome::NotApplicable,
        ),
        (
            "apply_patch",
            "candidate_a.cu · coalesced loads",
            "Candidate A written",
            VerificationOutcome::NotApplicable,
        ),
        (
            "run_tests",
            "candidate_a.cu · correctness suite",
            "64 cases passed",
            VerificationOutcome::Passed,
        ),
        (
            "run_tests",
            "candidate_b.cu · boundary shapes",
            "Shape 4097 failed numerical tolerance",
            VerificationOutcome::Failed,
        ),
        (
            "shell",
            "benchmark candidate_a.cu",
            "Illustrative timing: 18.2 µs baseline → 15.7 µs candidate",
            VerificationOutcome::NotApplicable,
        ),
        (
            "research",
            "Review candidate A measurements",
            "Compare repeated observations before selecting an incumbent",
            VerificationOutcome::NotApplicable,
        ),
    ];
    for (index, (name, args, result, verification)) in operations.into_iter().enumerate() {
        let id = ToolEventId(format!("illustrative-{index}"));
        app.research.start(&id, name, args);
        app.research.result(
            &id,
            name,
            result,
            ToolOutcome {
                execution: ExecutionOutcome::Succeeded,
                verification,
            },
        );
    }
    app.research.start(
        &ToolEventId("illustrative-active".into()),
        "cargo",
        "Validate candidate C · alternative tile layout",
    );
    app.refresh_research();
    app.research
        .action(crate::drive::research_workspace::Action::Lens(lens));
    app.research.following = false;
    app.research.selected = app.research.visible.first().map(|entry| entry.id.clone());
    app.statusline = Some("ILLUSTRATIVE RESEARCH WORKSPACE · no benchmark claim".into());
    let mut terminal =
        Terminal::new(TestBackend::new(width, height)).expect("TestBackend is infallible");
    terminal
        .draw(|frame| ui(frame, &mut app))
        .expect("TestBackend is infallible");
    Ok(test_backend_text(terminal.backend()))
}

pub(crate) fn render_scryglass_preview_text(
    path: &str,
    width: u16,
    height: u16,
) -> std::io::Result<String> {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).expect("TestBackend is infallible");
    let mut app = App::preview(Viewer::portrait_preview());
    let _ = app
        .module_host
        .focus(&crate::platform::runtime::ModuleId::new("artifacts"));
    let card = crate::ui::media::visual_from_path(path)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidInput, error))?;
    app.media.push(card);
    app.scryglass.reveal_media(0, true);
    for _ in 0..80 {
        terminal
            .draw(|frame| ui(frame, &mut app))
            .expect("TestBackend is infallible");
        if app.scryglass.media_ready() {
            app.scryglass.settle_reveal_for_preview();
            terminal
                .draw(|frame| ui(frame, &mut app))
                .expect("TestBackend is infallible");
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(test_backend_text(terminal.backend()))
}

/// One noir caption row: the scene caption on the left, right-aligned verb
/// buttons (brackets dim, words bright) with hitboxes registered on
/// `app.world_buttons`.
fn fitted_scene_verbs<'a>(
    width: u16,
    verbs: &[(&'a str, WorldButton)],
) -> (Vec<(&'a str, WorldButton)>, u16) {
    let verb_width = |label: &str| {
        unicode_width::UnicodeWidthStr::width(label)
            .saturating_add(2)
            .min(u16::MAX as usize) as u16
    };
    let total = verbs
        .iter()
        .map(|(label, _)| verb_width(label))
        .sum::<u16>()
        + verbs.len().saturating_sub(1).min(u16::MAX as usize) as u16;
    let verbs_fit = total.saturating_add(2) <= width;
    let back = verbs
        .iter()
        .rev()
        .find(|(label, _)| *label == "Back")
        .copied();
    let back_total = back.map(|(label, _)| verb_width(label)).unwrap_or(0);
    let back_only = !verbs_fit && back.is_some() && back_total.saturating_add(2) <= width;
    let shown = if verbs_fit {
        verbs.to_vec()
    } else if back_only {
        vec![back.expect("back_only guarantees a back verb")]
    } else {
        Vec::new()
    };
    let shown_total = shown
        .iter()
        .map(|(label, _)| verb_width(label))
        .sum::<u16>()
        + shown.len().saturating_sub(1).min(u16::MAX as usize) as u16;
    (shown, shown_total)
}

fn scene_caption_budget(width: u16, verbs: &[(&str, WorldButton)]) -> usize {
    let (shown, shown_total) = fitted_scene_verbs(width, verbs);
    if shown.is_empty() {
        width as usize
    } else {
        width.saturating_sub(shown_total).saturating_sub(1) as usize
    }
}

fn render_scene_caption(
    frame: &mut Frame,
    app: &mut App,
    caption_rect: Rect,
    caption: Line<'static>,
    verbs: &[(&str, WorldButton)],
) {
    use crate::ui::hud::{HUD_DIM, HUD_TEXT};
    // On a narrow game pane, keep the escape hatch even when the richer verb
    // set cannot fit. Without this fallback the caption row silently drops all
    // hitboxes—the exact state that leaves a mouse user trapped in the panel.
    let (shown_verbs, shown_total) = fitted_scene_verbs(caption_rect.width, verbs);
    // The verbs are painted over the right end of this same row: clip the
    // caption to the space left of them (one-column gap, dim ellipsis) or a
    // long caption gets overwritten mid-word by the action rail.
    let caption_max = scene_caption_budget(caption_rect.width, verbs);
    frame.render_widget(
        Paragraph::new(clip_caption(caption, caption_max)),
        caption_rect,
    );
    if shown_verbs.is_empty() {
        return;
    }
    let mut x = caption_rect.x + caption_rect.width - shown_total;
    let mut spans: Vec<Span<'static>> = Vec::new();
    for (index, &(label, button)) in shown_verbs.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw(" "));
            x += 1;
        }
        let width = unicode_width::UnicodeWidthStr::width(label)
            .saturating_add(2)
            .min(u16::MAX as usize) as u16;
        app.world_buttons.push((
            Rect {
                x,
                y: caption_rect.y,
                width,
                height: 1,
            },
            button,
        ));
        spans.push(Span::styled("[", Style::new().fg(HUD_DIM)));
        spans.push(Span::styled(label.to_string(), Style::new().fg(HUD_TEXT)));
        spans.push(Span::styled("]", Style::new().fg(HUD_DIM)));
        x += width;
    }
    let verbs_rect = Rect {
        x: caption_rect.x + caption_rect.width - shown_total,
        width: shown_total,
        ..caption_rect
    };
    frame.render_widget(Paragraph::new(Line::from(spans)), verbs_rect);
}

/// Truncate a styled line to `max` display columns, ending in a dim `…` when
/// anything was cut. Span styles survive the cut.
fn clip_caption(line: Line<'static>, max: usize) -> Line<'static> {
    let width: usize = line
        .spans
        .iter()
        .map(|span| unicode_width::UnicodeWidthStr::width(span.content.as_ref()))
        .sum();
    if width <= max {
        return line;
    }
    let keep = max.saturating_sub(1);
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut used = 0usize;
    for span in line.spans {
        if used >= keep {
            break;
        }
        let mut text = String::new();
        for ch in span.content.chars() {
            text.push(ch);
            if used + unicode_width::UnicodeWidthStr::width(text.as_str()) > keep {
                text.pop();
                break;
            }
        }
        if text.is_empty() {
            break;
        }
        used += unicode_width::UnicodeWidthStr::width(text.as_str());
        spans.push(Span::styled(text, span.style));
    }
    if max > 0 {
        spans.push(Span::styled(
            crate::ui::glyphs::chrome_ellipsis(),
            Style::new().fg(crate::ui::hud::HUD_DIM),
        ));
    }
    Line::from(spans)
}

/// One operational status row beneath the living world. Formation is the sole
/// visible swarm control; the obsolete preset/quorum strip no longer competes
/// with the richer deck or masquerades as game navigation.
fn formation_status_bar(app: &mut App, bar: Rect) -> Line<'static> {
    use crate::ui::hud::{HUD_BLUE, HUD_DIM, HUD_PHOSPHOR};

    let busy = app.flight_owner().is_agent_busy();
    let button = if busy {
        "[Formation:edit]"
    } else {
        "[Formation]"
    };
    let mut spans = vec![Span::styled("◇ ", Style::new().fg(HUD_DIM))];
    spans.push(Span::styled(button, Style::new().fg(HUD_BLUE)));
    spans.push(Span::styled(
        format!(" · {}", app.moa_arm_status()),
        Style::new().fg(if app.moa_phase().is_live() {
            HUD_PHOSPHOR
        } else {
            HUD_DIM
        }),
    ));
    app.world_buttons.push((
        Rect {
            x: bar.x + 2,
            y: bar.y,
            width: button.chars().count() as u16,
            height: 1,
        },
        WorldButton::FormationDeck,
    ));
    Line::from(spans)
}

/// Formation list + roster graph. Comp / lean keeps chrome; default still paints.
pub(crate) fn moa_deck_body_allowed() -> bool {
    crate::drive::comp_mode::ambient_stage_sim_allowed()
}

fn render_moa_deck(frame: &mut Frame, app: &mut App, area: Rect) {
    let glass = crate::ui::glass::active();
    let (content_area, footer_area) = if glass && area.width >= 24 && area.height >= 10 {
        use ratatui::style::Color;
        let hdr_x = area.x.saturating_add(1);
        let hdr_w = area.width.saturating_sub(2);
        let left_title = "STAGE · FORMATION DECK";
        let status = app.moa_arm_status();
        let right_meta = format!("{status}  ×");
        let pad = usize::from(
            hdr_w.saturating_sub((left_title.len() + right_meta.len()) as u16),
        );
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(
                    left_title,
                    Style::new()
                        .fg(Color::Rgb(178, 222, 240))
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(" ".repeat(pad)),
                Span::styled(format!("{status}  "), Style::new().fg(Color::Rgb(124, 152, 174))),
                Span::styled("×", Style::new().fg(Color::Rgb(148, 178, 200))),
            ])),
            Rect::new(hdr_x, area.y, hdr_w, 1),
        );
        app.world_buttons.push((
            Rect::new(hdr_x.saturating_add(hdr_w).saturating_sub(3), area.y, 3, 1),
            WorldButton::Back,
        ));
        let vp = Rect::new(
            area.x.saturating_add(1),
            area.y.saturating_add(1),
            area.width.saturating_sub(2),
            area.height.saturating_sub(3),
        );
        app.stage_panel_geom = Some(crate::ui::behavior_state::StagePanelGeom {
            panel: area,
            viewport: Some(vp),
            chip: None,
            chip_prev: None,
            chip_next: None,
            kind: 9,
            item_count: 0,
            item_index: 0,
            chip_active: false,
        });
        let content = Rect::new(
            vp.x.saturating_add(2),
            vp.y.saturating_add(1),
            vp.width.saturating_sub(4),
            vp.height.saturating_sub(2),
        );
        let footer = Rect::new(
            area.x.saturating_add(2),
            area.bottom().saturating_sub(1),
            area.width.saturating_sub(4),
            1,
        );
        (content, Some(footer))
    } else {
        let title = format!(" Agent Formation · {} ", app.moa_arm_status());
        let block = hud_block(title.as_str());
        let inner = block.inner(area);
        let (content_area, footer_area) = visual_panel_body(inner);
        frame.render_widget(block, area);
        (content_area, footer_area)
    };
    if content_area.width < 20 || content_area.height < 5 || !moa_deck_body_allowed() {
        if let Some(footer_area) = footer_area
            && !glass
        {
            render_panel_back(frame, app, footer_area);
        }
        return;
    }

    let selected_idx = app
        .moa_deck
        .as_ref()
        .map(|deck| deck.selected_index())
        .unwrap_or(0);
    let deck = crate::agent::formations::built_in_deck();
    let selected = deck[selected_idx.min(deck.len().saturating_sub(1))];
    let (list_area, detail_area) = if content_area.width >= 58 {
        let [list_area, detail_area] =
            Layout::horizontal([Constraint::Length(if glass { 24 } else { 22 }), Constraint::Min(24)])
                .spacing(if glass { 3 } else { 1 })
                .areas(content_area);
        (list_area, detail_area)
    } else {
        let list_h = (deck.len() as u16 + 1).min(content_area.height.saturating_sub(3).max(1));
        let [list_area, detail_area] =
            Layout::vertical([Constraint::Length(list_h), Constraint::Min(1)]).areas(content_area);
        (list_area, detail_area)
    };

    render_moa_deck_list(frame, app, list_area, selected_idx);
    render_moa_deck_detail(frame, app, detail_area, selected);
    if let Some(footer_area) = footer_area {
        if glass {
            use ratatui::style::Color;
            let actions = [
                ("Engage next", WorldButton::ArmFormationTurn),
                ("Engage session", WorldButton::ArmFormationSession),
                ("Clear", WorldButton::ClearFormation),
                ("Close", WorldButton::Back),
            ];
            let hint = "↑↓ formation · Tab roster · Enter next · S session";
            let sep = " · ";
            let right_w: u16 = actions
                .iter()
                .enumerate()
                .map(|(i, (l, _))| l.len() as u16 + if i > 0 { 3 } else { 0 })
                .sum();
            let left_budget = footer_area.width.saturating_sub(right_w.saturating_add(2)) as usize;
            let show_hint = hint.len() <= left_budget;
            let left_w: u16 = if show_hint { hint.len() as u16 } else { 0 };
            let gap = usize::from(footer_area.width.saturating_sub(left_w.saturating_add(right_w)));
            let mut spans = Vec::new();
            if show_hint {
                spans.push(Span::styled(hint, Style::new().fg(Color::Rgb(106, 134, 156))));
            }
            if gap > 0 {
                spans.push(Span::raw(" ".repeat(gap)));
            }
            let mut x = footer_area.x.saturating_add(left_w).saturating_add(gap as u16);
            for (idx, (label, btn)) in actions.into_iter().enumerate() {
                if idx > 0 {
                    spans.push(Span::styled(sep, Style::new().fg(Color::Rgb(68, 92, 110))));
                    x = x.saturating_add(3);
                }
                let style = if idx == 0 {
                    Style::new()
                        .fg(Color::Rgb(138, 224, 246))
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::new().fg(Color::Rgb(152, 200, 222))
                };
                spans.push(Span::styled(label, style));
                let lw = label.len() as u16;
                app.world_buttons
                    .push((Rect::new(x, footer_area.y, lw, 1), btn));
                x = x.saturating_add(lw);
            }
            frame.render_widget(Paragraph::new(Line::from(spans)), footer_area);
        } else {
            render_scene_caption(
                frame,
                app,
                footer_area,
                Line::from(""),
                &[
                    ("Engage next", WorldButton::ArmFormationTurn),
                    ("Engage session", WorldButton::ArmFormationSession),
                    ("Clear", WorldButton::ClearFormation),
                    ("Back", WorldButton::Back),
                ],
            );
        }
    }
}

fn render_moa_deck_list(frame: &mut Frame, app: &mut App, area: Rect, selected_idx: usize) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let deck = crate::agent::formations::built_in_deck();
    // Keep the engage hint on the last row when possible, and scroll the
    // formation window so the selected card (including the last Grok War seat)
    // always lands inside the clickable region.
    let hint_rows = usize::from(area.height > 1);
    let list_rows = (area.height as usize)
        .saturating_sub(hint_rows)
        .max(1)
        .min(deck.len().max(1));
    let max_scroll = deck.len().saturating_sub(list_rows);
    let scroll = selected_idx
        .saturating_sub(list_rows.saturating_sub(1))
        .min(max_scroll);
    let lines = moa_deck_list_lines(selected_idx, scroll, list_rows, hint_rows > 0);
    frame.render_widget(Paragraph::new(lines), area);
    for (row, formation) in deck.iter().skip(scroll).take(list_rows).enumerate() {
        app.world_buttons.push((
            Rect {
                x: area.x,
                y: area.y + row as u16,
                width: area.width,
                height: 1,
            },
            WorldButton::SelectFormation(formation.id),
        ));
    }
}

fn moa_deck_list_lines(
    selected_idx: usize,
    scroll: usize,
    list_rows: usize,
    show_hint: bool,
) -> Vec<Line<'static>> {
    use ratatui::style::Color;

    let glass = crate::ui::glass::active();
    let deck = crate::agent::formations::built_in_deck();
    let mut lines = Vec::new();
    for (offset, formation) in deck.iter().skip(scroll).take(list_rows).enumerate() {
        let idx = scroll + offset;
        let selected = idx == selected_idx;
        if glass {
            let row_bg = Color::Rgb(16, 44, 60);
            let marker = if selected { "▸ " } else { "  " };
            let marker_style = if selected {
                Style::new()
                    .fg(Color::Rgb(126, 224, 246))
                    .bg(row_bg)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(HUD_DIM)
            };
            let name_style = if selected {
                Style::new()
                    .fg(Color::Rgb(236, 248, 255))
                    .bg(row_bg)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(HUD_BLUE)
            };
            let cost_style = if selected {
                Style::new().fg(Color::Rgb(152, 214, 236)).bg(row_bg)
            } else {
                Style::new().fg(HUD_DIM)
            };
            lines.push(Line::from(vec![
                Span::styled(marker, marker_style),
                Span::styled(format!("{:<14}", formation.name), name_style),
                Span::styled(format!(" {:>3} ", formation.est_cost_label()), cost_style),
            ]));
        } else {
            let style = if selected {
                Style::new().fg(Color::Black).bg(HUD_PHOSPHOR)
            } else {
                Style::new().fg(HUD_BLUE)
            };
            let marker = if selected { "> " } else { "  " };
            lines.push(Line::from(vec![
                Span::styled(marker, style),
                Span::styled(format!("{:<12}", formation.name), style),
                Span::styled(
                    format!(" {}", formation.est_cost_label()),
                    if selected {
                        style
                    } else {
                        Style::new().fg(HUD_DIM)
                    },
                ),
            ]));
        }
    }
    if show_hint && !glass {
        lines.push(Line::from(Span::styled(
            "↑↓ · Tab roster · Enter/N next · S session",
            Style::new().fg(HUD_DIM),
        )));
    }
    lines
}

fn render_moa_deck_detail(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    formation: crate::agent::formations::Formation,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let App {
        moa_deck,
        world_buttons,
        ..
    } = app;
    let Some(deck) = moa_deck.as_ref() else {
        return;
    };
    let roster = deck.selected_roster();
    let focus = deck.focus();
    let selected_slot = deck.selected_slot_index();
    let selected_model = deck.selected_model_index();
    let models = deck.models();
    let selected_effort = deck.selected_effort_index();
    let efforts = deck.effort_options();
    let roster_online = deck.selected_roster_online();
    let readiness = if formation.is_resting() {
        "COORDINATOR ONLY".to_string()
    } else if roster.is_ready() && !roster_online {
        "ROUTE OFFLINE".to_string()
    } else if roster.is_ready() {
        format!("READY {}/{}", roster.assigned_count(), roster.slot_count())
    } else {
        format!("NEEDS {}/{}", roster.assigned_count(), roster.slot_count())
    };
    let header = vec![
        Line::from(vec![
            Span::styled(formation.name, PHOSPHOR_BOLD_STYLE),
            Span::styled(
                format!("  {readiness}"),
                Style::new().fg(if roster.is_ready() && roster_online {
                    HUD_PHOSPHOR
                } else {
                    crate::ui::hud::HUD_GOLD
                }),
            ),
        ]),
        Line::from(Span::styled(formation.flavor, Style::new().fg(HUD_DIM))),
        Line::from(vec![
            Span::styled("SPEND  ", Style::new().fg(HUD_DIM)),
            Span::styled(
                format!(
                    "adaptive input · native output · {}",
                    formation.est_cost_label()
                ),
                Style::new().fg(crate::ui::hud::HUD_GOLD),
            ),
            Span::styled(
                format!(
                    " · {} metered/remote · {} local",
                    roster.metered_count(),
                    roster.local_count()
                ),
                Style::new().fg(HUD_DIM),
            ),
        ]),
        Line::from(Span::styled(
            format!("FLOW   {}", formation.stage_summary()),
            Style::new().fg(HUD_BLUE),
        )),
    ];
    let header_h = (header.len() as u16).min(area.height);
    frame.render_widget(
        Paragraph::new(header)
            .wrap(Wrap { trim: false })
            .style(panel_style()),
        Rect::new(area.x, area.y, area.width, header_h),
    );
    let graph_area = Rect::new(
        area.x,
        area.y.saturating_add(header_h),
        area.width,
        area.height.saturating_sub(header_h),
    );
    render_moa_roster_graph(
        frame,
        world_buttons,
        graph_area,
        formation,
        roster,
        selected_slot,
        focus,
    );
    if focus == crate::agent::formations::MoaDeckFocus::Models {
        render_moa_model_picker(
            frame,
            world_buttons,
            graph_area,
            formation,
            selected_slot,
            models,
            selected_model,
        );
    } else if focus == crate::agent::formations::MoaDeckFocus::Efforts {
        render_moa_effort_picker(
            frame,
            world_buttons,
            graph_area,
            formation,
            selected_slot,
            efforts,
            selected_effort,
        );
    }
}

fn render_moa_roster_graph(
    frame: &mut Frame,
    world_buttons: &mut Vec<(Rect, WorldButton)>,
    area: Rect,
    formation: crate::agent::formations::Formation,
    roster: &crate::agent::formations::FormationRoster,
    selected_slot: usize,
    focus: crate::agent::formations::MoaDeckFocus,
) {
    use crate::agent::formations::FormationRole;

    if area.width == 0 || area.height == 0 {
        return;
    }
    let slots = formation.slots();
    if slots.is_empty() {
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(""),
                Line::from(Span::styled(
                    "Coordinator route only — no MoA seats consume project budget.",
                    Style::new().fg(HUD_DIM),
                )),
                Line::from(Span::styled(
                    "Choose Recon, Duel, Council, All-In, Grok War, or Tag Team to draft a roster.",
                    Style::new().fg(HUD_BLUE),
                )),
            ]),
            area,
        );
        return;
    }

    let roles = [
        FormationRole::Scout,
        FormationRole::Propose,
        FormationRole::Judge,
        FormationRole::Verify,
        FormationRole::Aggregate,
    ];
    let node_width = if area.width >= 82 {
        20usize
    } else if area.width >= 56 {
        16
    } else {
        12
    };
    let prefix_width = 9usize.min(area.width as usize);
    let usable = (area.width as usize).saturating_sub(prefix_width);
    let per_row = (usable / (node_width + 1)).max(1);
    let active_roles = roles
        .into_iter()
        .filter(|role| slots.iter().any(|slot| slot.role == *role))
        .collect::<Vec<_>>();
    let mut y = area.y;
    for (role_index, role) in active_roles.iter().enumerate() {
        let role_slots = slots
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.role == *role)
            .collect::<Vec<_>>();
        for (chunk_index, chunk) in role_slots.chunks(per_row).enumerate() {
            if y >= area.y + area.height {
                return;
            }
            let prefix = if chunk_index == 0 {
                format!("{:<8} ", role.label())
            } else {
                " ".repeat(prefix_width)
            };
            let mut spans = vec![Span::styled(prefix, Style::new().fg(HUD_DIM))];
            let mut x = area.x.saturating_add(prefix_width as u16);
            for (position, (slot_index, slot)) in chunk.iter().enumerate() {
                if position > 0 {
                    spans.push(Span::raw(" "));
                    x = x.saturating_add(1);
                }
                let model = roster.assignment(*slot_index);
                let model_label = model
                    .map(|model| model.display_label())
                    .unwrap_or_else(|| "UNASSIGNED".to_string());
                // Staged THINK effort is role-wide (one SeatEfforts seat per
                // role), so every seat of the role wears it.
                let think = roster
                    .role_effort(slot.role)
                    .map(|effort| format!(" ~{effort}"))
                    .unwrap_or_default();
                let label_room = node_width
                    .saturating_sub(slot.graph_label().chars().count() + 4 + think.chars().count());
                let node = truncate_control_value(
                    &format!(
                        "[{} {}{think}]",
                        slot.graph_label(),
                        truncate_control_value(&model_label, label_room.max(1))
                    ),
                    node_width,
                );
                let selected = *slot_index == selected_slot;
                let style = if selected && focus == crate::agent::formations::MoaDeckFocus::Slots {
                    if crate::ui::glass::active() {
                        Style::new()
                            .fg(ratatui::style::Color::Rgb(236, 248, 255))
                            .bg(ratatui::style::Color::Rgb(18, 52, 70))
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::new()
                            .fg(ratatui::style::Color::Black)
                            .bg(HUD_PHOSPHOR)
                            .add_modifier(Modifier::BOLD)
                    }
                } else if model.is_none() || model.is_some_and(|model| model.metered) {
                    Style::new().fg(crate::ui::hud::HUD_GOLD)
                } else {
                    Style::new().fg(HUD_BLUE)
                };
                spans.push(Span::styled(format!("{node:<node_width$}"), style));
                if focus != crate::agent::formations::MoaDeckFocus::Models {
                    world_buttons.push((
                        Rect::new(x, y, node_width.min(u16::MAX as usize) as u16, 1),
                        WorldButton::SelectFormationSlot(*slot_index),
                    ));
                }
                x = x.saturating_add(node_width as u16);
            }
            // Clickable THINK chip per role row: opens the picker on the
            // chunk's first seat (staged effort is role-wide).
            if focus != crate::agent::formations::MoaDeckFocus::Models
                && let Some((first_index, _)) = chunk.first()
            {
                let chip = match roster.role_effort(*role) {
                    Some(effort) => format!(" [~{effort}]"),
                    None => " [~env]".to_string(),
                };
                let chip_width = chip.chars().count() as u16;
                if x.saturating_add(chip_width) <= area.x.saturating_add(area.width) {
                    spans.push(Span::styled(
                        chip,
                        Style::new().fg(crate::ui::hud::HUD_GOLD),
                    ));
                    world_buttons.push((
                        Rect::new(x, y, chip_width, 1),
                        WorldButton::StageFormationSeatThink(*first_index),
                    ));
                    x = x.saturating_add(chip_width);
                }
            }
            frame.render_widget(
                Paragraph::new(Line::from(spans)),
                Rect::new(area.x, y, area.width, 1),
            );
            y = y.saturating_add(1);
        }
        if role_index + 1 < active_roles.len() && y < area.y + area.height {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    format!("{:>8} ", "│"),
                    Style::new().fg(HUD_DIM),
                ))),
                Rect::new(area.x, y, area.width, 1),
            );
            y = y.saturating_add(1);
        }
    }
    if y < area.y + area.height {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "Tab/←→ focus · ↑↓ seat · Enter/M choose model · T think · N next · S session",
                Style::new().fg(HUD_DIM),
            ))),
            Rect::new(area.x, y, area.width, 1),
        );
    }
}

fn render_moa_model_picker(
    frame: &mut Frame,
    world_buttons: &mut Vec<(Rect, WorldButton)>,
    area: Rect,
    formation: crate::agent::formations::Formation,
    selected_slot: usize,
    models: &[crate::agent::formations::MoaModelChoice],
    selected_model: usize,
) {
    if area.width < 12 || area.height < 5 {
        return;
    }
    let slot_label = formation
        .slots()
        .get(selected_slot)
        .map(|slot| slot.graph_label())
        .unwrap_or_else(|| "seat".to_string());
    let width = area.width.min(72);
    let height = area
        .height
        .min((models.len() as u16).saturating_add(4).max(7));
    let popup = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    );
    let block = crate::ui::hud::hud_modal_block(format!(" Assign model · {slot_label} "));
    let inner = block.inner(popup);
    frame.render_widget(Clear, popup);
    frame.render_widget(block, popup);
    if inner.height == 0 {
        return;
    }
    if models.is_empty() {
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(Span::styled(
                    "No concrete model routes are available.",
                    Style::new().fg(crate::ui::hud::HUD_GOLD),
                )),
                Line::from(Span::styled(
                    "Bring a model online, then reopen Formation.",
                    Style::new().fg(HUD_DIM),
                )),
            ]),
            inner,
        );
        return;
    }
    let visible = inner.height.saturating_sub(1) as usize;
    let selected_model = selected_model.min(models.len().saturating_sub(1));
    let start = selected_model
        .saturating_sub(visible / 2)
        .min(models.len().saturating_sub(visible));
    for (row, model_index) in (start..models.len().min(start + visible)).enumerate() {
        let choice = &models[model_index];
        let selected = model_index == selected_model;
        let cost = if choice.route.metered {
            "REMOTE"
        } else {
            "LOCAL"
        };
        let status = if choice.available { cost } else { "OFFLINE" };
        let suffix_width = status.chars().count() + 3;
        let label = truncate_control_value(
            &choice.route.display_label(),
            inner.width.saturating_sub(suffix_width as u16) as usize,
        );
        let text = format!(
            "{:<width$} {status}",
            label,
            width = inner.width.saturating_sub(suffix_width as u16) as usize
        );
        let style = if selected {
            Style::new()
                .fg(ratatui::style::Color::Black)
                .bg(HUD_PHOSPHOR)
                .add_modifier(Modifier::BOLD)
        } else if !choice.available {
            Style::new().fg(HUD_DIM)
        } else if choice.route.metered {
            Style::new().fg(crate::ui::hud::HUD_GOLD)
        } else {
            Style::new().fg(HUD_BLUE)
        };
        let row_area = Rect::new(inner.x, inner.y + row as u16, inner.width, 1);
        frame.render_widget(Paragraph::new(text).style(style), row_area);
        if choice.available {
            world_buttons.push((row_area, WorldButton::AssignFormationModel(model_index)));
        }
    }
    let footer = Rect::new(
        inner.x,
        inner.y + inner.height.saturating_sub(1),
        inner.width,
        1,
    );
    frame.render_widget(
        Paragraph::new(truncate_control_value(
            "↑↓ route · Enter assign · Esc back",
            inner.width as usize,
        ))
        .style(Style::new().fg(HUD_DIM)),
        footer,
    );
}

/// Rows for the THINK picker. Capability truth: a route that declares no
/// reasoning ladder gets the explicit n/a line — never an invented ladder —
/// leaving the env-default clear as the only actionable row.
fn moa_effort_picker_lines(efforts: &[String], selected_effort: usize) -> Vec<Line<'static>> {
    let selected_style = Style::new()
        .fg(ratatui::style::Color::Black)
        .bg(HUD_PHOSPHOR)
        .add_modifier(Modifier::BOLD);
    let mut lines = Vec::new();
    if efforts.is_empty() {
        lines.push(Line::from(Span::styled(
            "effort: n/a (route declares none)".to_string(),
            Style::new().fg(crate::ui::hud::HUD_GOLD),
        )));
    }
    for (index, level) in efforts.iter().enumerate() {
        let style = if index == selected_effort {
            selected_style
        } else {
            Style::new().fg(HUD_BLUE)
        };
        lines.push(Line::from(Span::styled(format!("  {level}"), style)));
    }
    let clear_style = if selected_effort >= efforts.len() {
        selected_style
    } else {
        Style::new().fg(HUD_DIM)
    };
    lines.push(Line::from(Span::styled(
        "  env default (clear)".to_string(),
        clear_style,
    )));
    lines
}

/// The THINK picker: the focused seat's route-declared reasoning ladder plus
/// the env-default (clear) row. Keys (T · ↑↓ · Enter) drive it; the picker's
/// mouse rows land with the Formation WorldButton wave.
fn render_moa_effort_picker(
    frame: &mut Frame,
    world_buttons: &mut Vec<(Rect, WorldButton)>,
    area: Rect,
    formation: crate::agent::formations::Formation,
    selected_slot: usize,
    efforts: &[String],
    selected_effort: usize,
) {
    if area.width < 12 || area.height < 5 {
        return;
    }
    let slot_label = formation
        .slots()
        .get(selected_slot)
        .map(|slot| slot.graph_label())
        .unwrap_or_else(|| "seat".to_string());
    let lines = moa_effort_picker_lines(efforts, selected_effort);
    let width = area.width.min(46);
    let height = area
        .height
        .min((lines.len() as u16).saturating_add(3).max(6));
    let popup = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    );
    let block = crate::ui::hud::hud_modal_block(format!(" THINK · {slot_label} "));
    let inner = block.inner(popup);
    frame.render_widget(Clear, popup);
    frame.render_widget(block, popup);
    if inner.height == 0 {
        return;
    }
    let visible = inner.height.saturating_sub(1) as usize;
    // Rows map onto picker option indices; the n/a note line on ladder-less
    // routes offsets them by 1 and is not clickable.
    let note_rows = usize::from(efforts.is_empty());
    let focused_line = selected_effort
        .min(efforts.len())
        .saturating_add(note_rows)
        .min(lines.len().saturating_sub(1));
    let start = focused_line
        .saturating_sub(visible / 2)
        .min(lines.len().saturating_sub(visible));
    for (row, (line_index, line)) in lines
        .into_iter()
        .enumerate()
        .skip(start)
        .take(visible)
        .enumerate()
    {
        let row_area = Rect::new(inner.x, inner.y + row as u16, inner.width, 1);
        frame.render_widget(Paragraph::new(line), row_area);
        if line_index >= note_rows {
            world_buttons.push((
                row_area,
                WorldButton::StageFormationEffort(line_index - note_rows),
            ));
        }
    }
    let footer = Rect::new(
        inner.x,
        inner.y + inner.height.saturating_sub(1),
        inner.width,
        1,
    );
    frame.render_widget(
        Paragraph::new(truncate_control_value(
            "↑↓ level · Enter stage · Esc back",
            inner.width as usize,
        ))
        .style(Style::new().fg(HUD_DIM)),
        footer,
    );
}

/// The `/browser` chooser: a centered popup in the THINK picker's house
/// style. Detected browsers in preference order, `●` on the one the harness
/// launches today, Auto last. Keys (↑↓ · digits · Enter · Esc) and mouse
/// rows both commit through `App::commit_browser_pick`.
fn render_browser_picker(frame: &mut Frame, app: &mut App) {
    let Some(picker) = app.browser_picker.as_ref() else {
        return;
    };
    let area = frame.area();
    if area.width < 24 || area.height < 7 {
        return;
    }

    #[cfg(feature = "glass")]
    if crate::ui::glass::active() && area.width >= 44 && area.height >= 12 {
        use angel_glass::card::{Card, CardSacredBackdrop, Entrance, Knight, TITLE_ROWS};
        use crate::ui::views::setup_view::{ACCENT, BRIGHT, INSET, SOFT, TEXT};
        use ratatui::buffer::Buffer;

        let width = area.width.saturating_sub(8).min(74);
        let room = usize::from(width.saturating_sub(2 * INSET)).max(1);
        let visible = picker
            .rows
            .len()
            .min(usize::from(area.height.saturating_sub(TITLE_ROWS + 9)).max(3))
            .min(10);
        // TITLE_ROWS + pad(1) + intro(1) + gap(1) + rows + gap(1) + footer(1) + bottom pad(1)
        let height = (TITLE_ROWS + 6 + visible as u16).min(area.height.saturating_sub(4));
        let card_area = Rect::new(
            area.x + area.width.saturating_sub(width) / 2,
            (area.y + area.height.saturating_sub(height) / 2)
                .max(area.y + 3.min(area.height)),
            width,
            height,
        );
        let mut buffer = Buffer::empty(Rect::new(0, 0, width, height));
        let intro_y = TITLE_ROWS + 1;
        buffer.set_stringn(
            INSET,
            intro_y,
            "Which browser should angelX drive?  ● = active browser",
            room,
            Style::new().fg(TEXT),
        );

        let focused = picker.selected.min(picker.rows.len().saturating_sub(1));
        let start = focused
            .saturating_sub(visible / 2)
            .min(picker.rows.len().saturating_sub(visible));
        let mut cursor_row: Option<u16> = None;
        let mut hits: Vec<(Rect, usize)> = Vec::new();
        let list_y = intro_y + 2;
        for (row_offset, (index, row)) in picker
            .rows
            .iter()
            .enumerate()
            .skip(start)
            .take(visible)
            .enumerate()
        {
            let y = list_y + row_offset as u16;
            if y + 2 >= height {
                break;
            }
            let picked = index == picker.selected;
            if picked {
                cursor_row = Some(y);
            }
            let marker = if row.current { "●" } else { "○" };
            let marker_style = if row.current && row.label.eq_ignore_ascii_case("Auto") {
                Style::new()
                    .fg(crate::ui::hud::HUD_GOLD)
                    .add_modifier(Modifier::BOLD)
            } else if row.current {
                Style::new()
                    .fg(crate::ui::hud::HUD_VERIFIED)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(SOFT)
            };
            let num_style = Style::new().fg(if picked { ACCENT } else { SOFT });
            let label_style = if picked {
                Style::new().fg(BRIGHT).add_modifier(Modifier::BOLD)
            } else if row.current {
                Style::new()
                    .fg(crate::ui::hud::HUD_GOLD)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(TEXT)
            };
            let right = width.saturating_sub(INSET);
            let mut x = INSET;
            x = buffer
                .set_stringn(x, y, format!("{marker} "), usize::from(right.saturating_sub(x)), marker_style)
                .0;
            x = buffer
                .set_stringn(x, y, format!("{}  ", index + 1), usize::from(right.saturating_sub(x)), num_style)
                .0;
            let label_text = truncate_control_value(
                &format!("{} — {}", row.label, row.detail),
                usize::from(right.saturating_sub(x)),
            );
            buffer.set_stringn(x, y, label_text, usize::from(right.saturating_sub(x)), label_style);
            hits.push((
                Rect::new(
                    card_area.x + INSET.saturating_sub(1),
                    card_area.y + y,
                    width.saturating_sub(2 * INSET - 2),
                    1,
                ),
                index,
            ));
        }

        let bar_y = height.saturating_sub(2);
        let keys = [("↑↓", "choose"), ("1-9", "pick"), ("Enter", "use"), ("Esc", "cancel")];
        let right = width.saturating_sub(INSET);
        let mut kx = INSET;
        for (key, word) in keys {
            kx = buffer
                .set_stringn(kx, bar_y, key, usize::from(right.saturating_sub(kx)), Style::new().fg(ACCENT))
                .0;
            kx = buffer
                .set_stringn(kx, bar_y, format!(" {word}"), usize::from(right.saturating_sub(kx)), Style::new().fg(SOFT))
                .0;
            kx = kx.saturating_add(4).min(right);
        }

        if let Some(mut card) = Card::new(card_area, buffer) {
            card.title = "Browser".into();
            card.serial = 0xB805_E801;
            card.cursor = cursor_row;
            card.knight = Knight::Guard;
            card.entrance = Entrance::Pop;
            card.sacred_backdrop = Some(CardSacredBackdrop {
                rect: Rect::new(0, 0, card_area.width, card_area.height),
                color: [0.24, 0.68, 0.80, 0.72],
                accent: [0.36, 0.82, 0.92, 1.0],
                intensity: 0.36,
                scale: 0.48,
                center: [0.5, 0.5],
                notch_clip: 3,
            });
            crate::ui::glass::set_card(Some(card));
            app.world_buttons
                .retain(|(_, button)| !matches!(button, WorldButton::BrowserPick(_)));
            for (rect, index) in hits {
                app.world_buttons
                    .push((rect, WorldButton::BrowserPick(index)));
            }
            return;
        }
    }

    let selected_style = Style::new()
        .fg(ratatui::style::Color::Black)
        .bg(HUD_PHOSPHOR)
        .add_modifier(Modifier::BOLD);
    let width = area.width.min(68);
    // border(2) + intro + one row per browser + footer.
    let height = area
        .height
        .min((picker.rows.len() as u16).saturating_add(5).max(8));
    let popup = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    );
    let block = crate::ui::hud::hud_modal_block(" BROWSER · choose ");
    let inner = block.inner(popup);
    frame.render_widget(Clear, popup);
    frame.render_widget(block, popup);
    if inner.height < 3 {
        return;
    }
    let intro = Rect::new(inner.x, inner.y, inner.width, 1);
    frame.render_widget(
        Paragraph::new(truncate_control_value(
            "Which browser should angel drive?  ● = active browser",
            inner.width as usize,
        ))
        .style(Style::new().fg(HUD_DIM)),
        intro,
    );
    let visible = inner.height.saturating_sub(2) as usize;
    let focused = picker.selected.min(picker.rows.len().saturating_sub(1));
    let start = focused
        .saturating_sub(visible / 2)
        .min(picker.rows.len().saturating_sub(visible));
    let mut hits: Vec<(Rect, usize)> = Vec::new();
    for (row_offset, (index, row)) in picker
        .rows
        .iter()
        .enumerate()
        .skip(start)
        .take(visible)
        .enumerate()
    {
        let y = inner.y + 1 + row_offset as u16;
        let marker = if row.current { "●" } else { "○" };
        let text = truncate_control_value(
            &format!(" {marker} {} {} — {}", index + 1, row.label, row.detail),
            inner.width as usize,
        );
        let style = if index == picker.selected {
            selected_style
        } else if row.current {
            Style::new()
                .fg(crate::ui::hud::HUD_GOLD)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(HUD_BLUE)
        };
        let row_area = Rect::new(inner.x, y, inner.width, 1);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(text, style))),
            row_area,
        );
        hits.push((row_area, index));
    }
    let footer = Rect::new(
        inner.x,
        inner.y + inner.height.saturating_sub(1),
        inner.width,
        1,
    );
    frame.render_widget(
        Paragraph::new(truncate_control_value(
            "↑↓ choose · 1-9 pick · Enter use · Esc cancel",
            inner.width as usize,
        ))
        .style(Style::new().fg(HUD_DIM)),
        footer,
    );
    for (row_area, index) in hits {
        app.world_buttons
            .push((row_area, WorldButton::BrowserPick(index)));
    }
}

#[cfg(test)]
#[path = "../../../tests/cockpit/app/draw__moa_think_tests.rs"]
mod moa_think_tests;

#[cfg(test)]
#[path = "../../../tests/cockpit/app/draw__caption_tests.rs"]
mod caption_tests;

#[cfg(test)]
#[path = "../../../tests/cockpit/app/draw__merge_frame_tests.rs"]
mod merge_frame_tests;

#[cfg(test)]
#[path = "../../../tests/cockpit/app/frames__capture_tests.rs"]
mod frames_capture_tests;
#[cfg(all(test, feature = "delve"))]
#[path = "../../../tests/cockpit/app/golden_frames__tests.rs"]
mod golden_frames;

#[cfg(test)]
#[path = "../../../tests/cockpit/app/frames__teaser_tests.rs"]
mod frames_teaser_tests;
