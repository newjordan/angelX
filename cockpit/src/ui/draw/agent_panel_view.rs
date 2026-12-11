//! Agent inspector and persistent route-control presentation.
//!
//! Agent state and input behavior remain on `App`; this module owns the
//! terminal-native identity, portrait, telemetry, feedback, and persistent
//! provider-exposed reasoning surfaces.

use super::*;
use crate::ui::hud::{HUD_GOLD, HUD_TEXT, HUD_VERIFIED};

use ratatui::buffer::CellWidth;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::collections::VecDeque;
use std::ops::Range;

fn extend_reasoning_range(into: &mut Option<Range<usize>>, range: Range<usize>) {
    match into {
        Some(current) => current.end = range.end,
        None => *into = Some(range),
    }
}

/// Index plain `trim: false` word wrapping using Ratatui's public grapheme
/// semantics. Ranges keep source clusters intact; only visible rows are painted.
fn reasoning_row_ranges(text: &str, width: u16) -> Vec<Range<usize>> {
    if text.is_empty() || width == 0 {
        return Vec::new();
    }
    let width = usize::from(width);
    let mut rows = Vec::new();
    for physical in text.lines() {
        let origin = physical.as_ptr() as usize - text.as_ptr() as usize;
        let before = rows.len();
        let mut line: Option<Range<usize>> = None;
        let mut word: Option<Range<usize>> = None;
        let mut whitespace: VecDeque<(Range<usize>, usize)> = VecDeque::new();
        let (mut line_width, mut word_width, mut whitespace_width) = (0, 0, 0);
        let mut previous_word = false;
        let source = Line::raw(physical);
        for glyph in source.styled_graphemes(Style::default()) {
            let cells = usize::from(glyph.symbol.cell_width());
            if cells > width {
                continue;
            }
            let start = glyph.symbol.as_ptr() as usize - text.as_ptr() as usize;
            let range = start..start + glyph.symbol.len();
            let is_whitespace = glyph.is_whitespace();
            let finished_word = previous_word && is_whitespace;
            let first_segment_overflow =
                line.is_none() && word_width + whitespace_width + cells > width;
            if finished_word || first_segment_overflow {
                for (range, _) in whitespace.drain(..) {
                    extend_reasoning_range(&mut line, range);
                }
                line_width += whitespace_width;
                if let Some(range) = word.take() {
                    extend_reasoning_range(&mut line, range);
                }
                line_width += word_width;
                whitespace_width = 0;
                word_width = 0;
            }
            let line_full = line_width >= width;
            // Include the incoming cluster's full width. Ratatui 0.30's
            // >= limit check can put a two-cell glyph in the final column.
            let pending_word_overflow =
                cells > 0 && line_width + whitespace_width + word_width + cells > width;
            if line_full || pending_word_overflow {
                let mut remaining = width.saturating_sub(line_width);
                rows.push(line.take().unwrap_or(origin..origin));
                line_width = 0;
                while let Some((_, cells)) = whitespace.front() {
                    if *cells > remaining {
                        break;
                    }
                    whitespace_width -= *cells;
                    remaining -= *cells;
                    whitespace.pop_front();
                }
                if is_whitespace && whitespace.is_empty() {
                    continue;
                }
            }
            if is_whitespace {
                whitespace_width += cells;
                whitespace.push_back((range, cells));
            } else {
                word_width += cells;
                extend_reasoning_range(&mut word, range);
            }
            previous_word = !is_whitespace;
        }
        for (range, _) in whitespace {
            extend_reasoning_range(&mut line, range);
        }
        if let Some(range) = word {
            extend_reasoning_range(&mut line, range);
        }
        if let Some(range) = line {
            rows.push(range);
        } else if rows.len() == before {
            rows.push(origin..origin);
        }
    }
    rows
}

fn reasoning_visible_rows<'a>(
    text: &'a str,
    rows: &[Range<usize>],
    start: usize,
    height: usize,
    width: u16,
) -> Vec<Line<'a>> {
    rows.iter()
        .skip(start)
        .take(height)
        .map(|range| {
            let source = Line::raw(&text[range.clone()]);
            Line::from(
                source
                    .styled_graphemes(Style::default())
                    .filter(|glyph| (1..=width).contains(&glyph.symbol.cell_width()))
                    .map(|glyph| {
                        let start = glyph.symbol.as_ptr() as usize - text.as_ptr() as usize;
                        Span::raw(&text[start..start + glyph.symbol.len()])
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .collect()
}

fn reasoning_flow_suffix_fits(settled: &str, fresh: &str, cells: usize) -> bool {
    // The decorative splitter counts chars. Keep uncertain cluster boundaries
    // and wider tails in the normal grapheme-safe paragraph instead.
    fresh.is_ascii()
        && fresh.len() <= cells
        && !fresh.contains(['\n', '\r'])
        && settled.chars().next_back().is_none_or(|ch| ch.is_ascii())
}

fn agent_profile_caption_label(app: &App) -> String {
    if let Some(preview) = app.agent_menu_profile_preview() {
        return format!("preview {preview}");
    }
    // Live checkpoint/mode — not the machine slug sitting next to "Sparky".
    if let Some(mode) = app.bag.in_hand_chrome().mode.clone() {
        return mode;
    }
    if let Some(thinking) = &app.thinking
        && let Some(model) = thinking.requested_route.model.as_deref()
    {
        return model.to_string();
    }
    String::new()
}

pub(crate) fn render_agent_header_info(frame: &mut Frame, app: &mut App, area: Rect) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let profile = app.active_profile();
    let active = portrait_active(app);
    let caption = agent_profile_caption_label(app);
    let mut profile_lines = bay_profile_lines(app, profile, &caption, active);
    let identity = profile_lines.remove(0);
    let state = profile_lines.remove(0);
    let mut detail = profile_lines.remove(0);
    // Treebeard / RLM lane is a process env policy — surface it so the operator
    // sees Hi/Q is active without digging into trajectories. Prefer last-turn
    // root offload_ratio (true LID mass); fall back to session handle pulse.
    if crate::agent::harness::is_treebeard() {
        detail
            .spans
            .push(Span::styled("  ·  ", Style::new().fg(HUD_DIM)));
        let label = treebeard_header_strip_label();
        detail.spans.push(Span::styled(
            label,
            Style::new().fg(HUD_PHOSPHOR).add_modifier(Modifier::BOLD),
        ));
    }
    let mut identity_and_state = identity.spans;
    identity_and_state.push(Span::styled("  ", Style::new().fg(HUD_DIM)));
    identity_and_state.extend(state.spans);

    let mut telemetry = Vec::new();
    if let Some(metrics) = agent_host_metrics_line(app, active) {
        telemetry.push(Span::raw(metrics));
    }
    if let Some(token_line) = agent_token_lines(app, area.width, 1).into_iter().next() {
        telemetry.push(Span::styled("  ", Style::new().fg(HUD_DIM)));
        telemetry.extend(token_line.spans);
    }

    let (context_pressure, capability_line) =
        agent_route_capability_paint(app, area.width as usize);
    let route_receipt = fresh_brain_route_receipt(app).map(|label| format!("route set · {label}"));
    let mut route = Vec::new();
    if let Some(receipt) = route_receipt {
        route.push(Span::styled(
            receipt,
            Style::new().fg(HUD_PHOSPHOR).add_modifier(Modifier::BOLD),
        ));
        if capability_line.is_some() {
            route.push(Span::styled("  ", Style::new().fg(HUD_DIM)));
        }
    }
    if let Some(capability) = capability_line {
        let capability_style = match context_pressure {
            ContextPressure::Normal => Style::new().fg(HUD_BLUE),
            ContextPressure::Warning(_) => Style::new()
                .fg(HUD_GOLD)
                .add_modifier(Modifier::BOLD),
            ContextPressure::Critical(_) => Style::new()
                .fg(crate::ui::hud::HUD_DANGER)
                .add_modifier(Modifier::BOLD),
        };
        route.push(Span::styled(capability, capability_style));
    }

    let lines = vec![
        Line::from(identity_and_state),
        detail,
        Line::from(telemetry),
        Line::from(route),
    ];
    frame.render_widget(Paragraph::new(lines).style(dim_panel_style()), area);
}

/// One env gate for the six-state portrait. `ANGEL_PORTRAIT_STATES=0` opts
/// out, restoring the legacy active/idle caption wrapper and the untinted
/// border. Read once per process — flipping it means a relaunch, exactly like
/// the other visual-motion knobs.
pub(crate) fn portrait_states_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("ANGEL_PORTRAIT_STATES").map_or(true, |v| v != "0"))
}

/// Fold live App signals into the six-state portrait. Sampling only — the
/// precedence ladder and marker expiry are the pure `agent_view` fns, so the
/// whole state machine tests without a terminal.
pub(crate) fn portrait_state(app: &App) -> crate::ui::views::agent_view::PortraitState {
    crate::ui::views::agent_view::portrait_state_from(
        app.pending_approval.is_some(),
        app.tool_strip.current().is_some_and(|entry| !entry.done),
        app.thinking.is_some(),
        app.portrait_turn_marker
            .map(|(marker, at)| (marker, at.elapsed())),
    )
}

/// Caption lines for the bay/header: six-state unless the operator opted out
/// (`ANGEL_PORTRAIT_STATES=0`), which keeps the legacy two-signal wrapper.
fn bay_profile_lines<'a>(
    app: &App,
    profile: AgentProfile,
    label: &'a str,
    active: bool,
) -> Vec<Line<'a>> {
    if portrait_states_enabled() {
        crate::ui::views::agent_view::compact_profile_lines_stateful(
            profile,
            label,
            portrait_state(app),
        )
    } else {
        crate::ui::views::agent_view::compact_profile_lines(profile, label, active)
    }
}

pub(crate) fn portrait_active(app: &App) -> bool {
    if app.thinking.is_some() {
        return true;
    }
    if !app.reasoning_roll_pending() {
        return false;
    }
    // A finished turn may keep rolling its reasoning after the answer lands.
    // Keep that portrait energized only while the selected visual identity is
    // still the one that produced the answer; switching routes must not make a
    // fresh portrait glow from the previous model's private trace.
    app.last_completed_route.as_ref().is_some_and(|last| {
        profile_for(&last.route.driver).key == profile_for(app.bag.in_hand_label()).key
    })
}

pub(crate) fn label_has_moa(label: &str) -> bool {
    label
        .as_bytes()
        .windows(3)
        .any(|window| window.eq_ignore_ascii_case(b"moa"))
}

fn active_agent_is_moa(app: &App, mode: Option<&str>) -> bool {
    if let Some(thinking) = &app.thinking {
        return label_has_moa(&thinking.club_label)
            || thinking
                .club
                .as_ref()
                .is_some_and(|c| label_has_moa(c.label()));
    }
    label_has_moa(app.bag.in_hand_label()) || mode.is_some_and(label_has_moa)
}

/// Token meters and MoA ledger reports. Comp / lean and backdrop-off skip
/// the filesystem read and string build; default bay still paints them.
pub(crate) fn agent_token_meter_allowed() -> bool {
    crate::App::side_column_visuals_allowed()
}

/// Bay/header-info CPU/mem/gpu strip. Comp / lean and backdrop-off skip
/// the format; the main header still paints host load. Default bay still
/// paints the duplicate strip.
pub(crate) fn agent_host_metrics_allowed() -> bool {
    crate::App::side_column_visuals_allowed()
}

/// Optional host-metrics line. Hidden / comp-mode return None without
/// formatting percents.
pub(crate) fn agent_host_metrics_line(
    app: &App,
    active: bool,
) -> Option<std::borrow::Cow<'static, str>> {
    if !agent_host_metrics_allowed() {
        return None;
    }
    Some(crate::ui::views::status_view::agent_metrics_line(
        app.overwatch.snapshot.cpu_pct,
        app.overwatch.snapshot.mem_pct,
        app.overwatch.snapshot.gpu_pct,
        active,
    ))
}

/// Ctx/speed capability essay. Comp / lean and backdrop-off skip the
/// club-lock metadata walk and string build; default bay still paints it.
pub(crate) fn agent_route_capability_allowed() -> bool {
    crate::App::side_column_visuals_allowed()
}

/// Bay/header capability line. Hidden / comp-mode return None without
/// taking a club lock.
pub(crate) fn agent_route_capability_paint(
    app: &App,
    width: usize,
) -> (ContextPressure, Option<String>) {
    if !agent_route_capability_allowed() {
        return (ContextPressure::Normal, None);
    }
    let context_used = app
        .tools
        .gauge
        .used_tokens
        .load(std::sync::atomic::Ordering::Relaxed);
    let route_metadata = app.bag.in_hand().header_route_metadata();
    (
        context_pressure(&route_metadata, context_used),
        compact_header_route_capability_line(&route_metadata, context_used, width),
    )
}

pub(crate) fn agent_token_lines(app: &App, width: u16, max_lines: usize) -> Vec<Line<'static>> {
    if max_lines == 0 || !agent_token_meter_allowed() {
        return Vec::new();
    }
    // One chrome snapshot for the idle MoA/SOTA checks. The thinking path
    // already has club_label; do not clone in-hand mode twice per meter frame.
    let idle_chrome = (app.thinking.is_none()).then(|| app.bag.in_hand_chrome());
    let idle_mode = idle_chrome
        .as_ref()
        .and_then(|chrome| chrome.mode.as_deref());
    if active_agent_is_moa(app, idle_mode)
        && let Some(report) =
            crate::agent::swarm::ledger::token_report(app.tools.current_workspace())
    {
        let lines =
            crate::ui::views::status_view::moa_token_report_lines(&report, width, max_lines);
        if !lines.is_empty() {
            return lines;
        }
    }

    let usage_and_sota = if let Some(thinking) = &app.thinking {
        let usage = thinking.club.as_ref().and_then(|c| c.token_usage());
        let is_sota = thinking
            .club
            .as_ref()
            .is_some_and(|c| club::is_sota_label(c.label()))
            || club::is_sota_label(&thinking.club_label)
            || usage.is_some();
        (usage, is_sota)
    } else {
        let in_hand = app.bag.in_hand();
        let usage = in_hand.token_usage();
        let is_sota = club::is_sota_label(in_hand.label())
            || club::is_sota_label(app.bag.in_hand_label())
            || idle_mode.is_some_and(club::is_sota_label)
            || usage.is_some();
        (usage, is_sota)
    };
    if usage_and_sota.1 {
        vec![Line::from(
            crate::ui::views::status_view::token_usage_meter(usage_and_sota.0),
        )]
    } else {
        Vec::new()
    }
}

/// Kitty portraits and the Round Table are side-column compose.
/// Comp / lean and backdrop-off skip the encode; default bay still paints.
pub(crate) fn side_column_kitty_compose_allowed() -> bool {
    crate::App::side_column_visuals_allowed()
}

/// Skip Kitty encode when the side column is hidden or Comp / lean is armed.
pub(crate) fn maybe_paint_side_column_kitty<F, T>(paint: F) -> Option<T>
where
    F: FnOnce() -> T,
{
    if side_column_kitty_compose_allowed() {
        Some(paint())
    } else {
        None
    }
}

fn render_terminal_agent_portrait(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    profile: AgentProfile,
    chrome: &FrameChrome,
) -> bool {
    // The intro stays black paper: portraits paint in greys until the
    // session starts, then in colour.
    app.viewer.set_portrait_mono(!app.startup_intro.dismissed());
    maybe_paint_side_column_kitty(|| {
        if portrait_states_enabled()
            && let Some(sheet) = crate::ui::helm::sheet(profile.key)
        {
            let state = portrait_state(app);
            let long_context = !matches!(
                agent_route_capability_paint(app, 1).0,
                ContextPressure::Normal
            );
            let pose = crate::ui::helm::pose(
                state,
                long_context,
                app.visual_motion,
                app.started.elapsed(),
            );
            let path = crate::platform::runtime_paths::cockpit_dir().join(sheet);
            let rendered = app.viewer.render_helm(frame, area, &path, pose as u8);
            // Warm the next real idle pose without changing the visible state.
            let next = if state == crate::ui::views::agent_view::PortraitState::Idle
                && app.visual_motion == crate::ui::viz::lifecycle_viz::MotionMode::Full
            {
                crate::ui::helm::pose(
                    state,
                    false,
                    app.visual_motion,
                    app.started.elapsed() + Duration::from_secs(2),
                )
            } else {
                crate::ui::helm::Pose::Idle
            };
            app.viewer.prefetch_helm(area, &path, next as u8);
            return rendered;
        }
        let high_effort = portrait_uses_high_effort(chrome.effort());
        let Some(asset) = profile.asset(high_effort) else {
            return false;
        };
        let path = crate::platform::runtime_paths::cockpit_dir().join(asset);
        let rendered = app.viewer.render_portrait(frame, area, &path);
        if let Some(opposite) = profile
            .asset(!high_effort)
            .filter(|opposite| *opposite != asset)
        {
            let opposite = crate::platform::runtime_paths::cockpit_dir().join(opposite);
            app.viewer.prefetch_portrait(area, &opposite);
        }
        rendered
    })
    .unwrap_or(false)
}

/// Outer header box height (borders included) for the thin identity/chip strip.
pub(crate) const HEADER_PORTRAIT_BOX_H: u16 = 3;
const HEADER_PORTRAIT_MIN_INNER_W: u16 = 24;
const HEADER_PORTRAIT_MIN_INNER_H: u16 = 1;

pub(crate) fn header_portrait_bar_fits(area: Rect) -> bool {
    area.width >= HEADER_PORTRAIT_MIN_INNER_W && area.height == HEADER_PORTRAIT_MIN_INNER_H
}

/// Concept J top beveled glass bar content:
/// Left: `angelX <version>` + ONE single model button (`◈ <Model> ▾`).
/// Right: muted warm-gold workspace path (`▸ ~/angelX`).
pub(crate) fn render_header_portrait_bar(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    chrome: &FrameChrome,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let version = env!("CARGO_PKG_VERSION");
    let save_degraded = matches!(
        app.session.save_status(),
        crate::knowledge::session::SessionSaveStatus::Failed(_)
    );
    let ident = if save_degraded {
        "SESSION SAVE DEGRADED".to_string()
    } else {
        format!(" angelX {version}")
    };
    let mut ident_w = control_width_u16(&ident).saturating_add(2);
    let context = super::header_workspace_display(app);
    let mut context_w = if context.is_empty() {
        0
    } else {
        control_width_u16(&context).saturating_add(3)
    };
    // Keep the single top Model button clickable; shrink workspace then identity if narrow.
    let route = app
        .moa_armed()
        .map(|engagement| crate::agent::formations::formation(engagement.formation).name)
        .or(chrome.mode())
        .unwrap_or_else(|| app.bag.in_hand_label());
    let min_chips = (control_width(route) + 8).min(usize::from(area.width)) as u16;
    let chrome_w = ident_w.saturating_add(context_w);
    if chrome_w.saturating_add(min_chips) > area.width {
        let overflow = chrome_w.saturating_add(min_chips) - area.width;
        let drop_context = context_w.min(overflow);
        context_w -= drop_context;
        ident_w = ident_w
            .saturating_sub(overflow - drop_context)
            .max(6.min(area.width));
    }
    let chips_w = area.width.saturating_sub(ident_w.saturating_add(context_w));
    let ident_area = Rect {
        width: ident_w,
        ..area
    };
    let chips_area = Rect {
        x: area.x.saturating_add(ident_w),
        y: area.y,
        width: chips_w,
        height: area.height,
    };
    let context_area = Rect {
        x: area.x.saturating_add(ident_w).saturating_add(chips_w),
        y: area.y,
        width: context_w,
        height: area.height,
    };

    let ident_spans = if save_degraded {
        vec![Span::styled(
            ident,
            Style::new()
                .fg(hud::HUD_DANGER)
                .add_modifier(Modifier::BOLD),
        )]
    } else {
        vec![
            Span::styled(
                " angelX",
                Style::new()
                    .fg(ratatui::style::Color::Rgb(226, 236, 244))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(" {version}"),
                Style::new().fg(ratatui::style::Color::Rgb(132, 152, 170)),
            ),
        ]
    };
    frame.render_widget(
        Paragraph::new(Line::from(ident_spans)).style(chrome_style()),
        ident_area,
    );
    render_agent_controls_in(frame, app, chips_area, chrome);
    if context_w > 0 {
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled("▸ ", Style::new().fg(hud::HUD_GOLD)),
                Span::styled(
                    context,
                    Style::new().fg(ratatui::style::Color::Rgb(214, 182, 118)),
                ),
                Span::raw(" "),
            ]))
            .alignment(Alignment::Right)
            .style(chrome_style()),
            context_area,
        );
    }
}

pub(crate) fn truncate_control_value(value: &str, max_cells: usize) -> String {
    if unicode_width::UnicodeWidthStr::width(value) <= max_cells {
        return value.to_string();
    }
    if max_cells == 0 {
        return String::new();
    }
    if max_cells == 1 {
        return "…".to_string();
    }
    // Preserve both the route's family and differentiating slug tail. A simple
    // right ellipsis made gpt-5.6-sol / terra / luna identical in narrow panes.
    let keep = max_cells - 1;
    let head_budget = keep / 2;
    let tail_budget = keep - head_budget;
    let mut head = String::new();
    let mut head_cells = 0usize;
    for ch in value.chars() {
        let width = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if head_cells.saturating_add(width) > head_budget {
            break;
        }
        head.push(ch);
        head_cells += width;
    }
    let mut tail = Vec::new();
    let mut tail_cells = 0usize;
    for ch in value.chars().rev() {
        let width = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if tail_cells.saturating_add(width) > tail_budget {
            break;
        }
        tail.push(ch);
        tail_cells += width;
    }
    tail.reverse();
    let mut out = head;
    out.push('…');
    out.extend(tail);
    out
}

fn control_width(value: &str) -> usize {
    unicode_width::UnicodeWidthStr::width(value)
}

fn control_width_u16(value: &str) -> u16 {
    control_width(value).min(u16::MAX as usize) as u16
}

/// The top `[+ useful] [- miss]` rating rail is strictly private-dev tooling
/// (`ANGEL_DEV_FEEDBACK=1`); public UI keeps the top glass bay unobstructed.
fn private_dev_feedback_bar_enabled() -> bool {
    std::env::var("ANGEL_DEV_FEEDBACK")
        .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

fn pending_feedback_route(app: &App) -> Option<String> {
    if !private_dev_feedback_bar_enabled() {
        return None;
    }
    let last = app
        .last_completed_route
        .as_ref()
        .filter(|last| last.verdict.is_none())?;
    let mut label = last
        .route
        .model
        .clone()
        .unwrap_or_else(|| last.route.driver.clone());
    if let Some(effort) = last.route.reasoning_effort.as_deref() {
        label.push('@');
        label.push_str(effort);
    }
    Some(label)
}

const BRAIN_ROUTE_RECEIPT_LIFETIME: Duration = Duration::from_secs(3);

fn brain_route_receipt_is_fresh(app: &mut App) -> bool {
    let Some(receipt) = app.brain_route_receipt.as_ref() else {
        return false;
    };
    if receipt.applied_at.elapsed() < BRAIN_ROUTE_RECEIPT_LIFETIME {
        return true;
    }
    app.brain_route_receipt = None;
    false
}

fn fresh_brain_route_receipt(app: &mut App) -> Option<String> {
    brain_route_receipt_is_fresh(app)
        .then(|| {
            app.brain_route_receipt
                .as_ref()
                .map(|receipt| receipt.label.clone())
        })
        .flatten()
}

/// Persistent pilot-console rail. These labels describe the actual Bag route
/// and the backend-owned effort; clicks are registered only while changing that
/// state is safe. During a turn the route is locked and labelled RUN.
///
/// Test-frozen entry: standalone callers snapshot the chrome themselves. The
/// live frame path shares `ui`'s one snapshot via [`render_agent_controls_in`].
#[cfg(test)]
pub(crate) fn render_agent_controls(frame: &mut Frame, app: &mut App, area: Rect) {
    let chrome = FrameChrome::compute(&app.bag);
    render_agent_controls_in(frame, app, area, &chrome);
}

pub(crate) fn render_agent_controls_in(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    chrome: &FrameChrome,
) {
    if area.width < 8 || area.height == 0 {
        return;
    }
    let busy = app.flight_owner().is_agent_busy();
    let route_just_set = brain_route_receipt_is_fresh(app);
    let engaged_formation = app
        .moa_armed()
        .map(|engagement| crate::agent::formations::formation(engagement.formation).name);
    let route = engaged_formation
        .or(chrome.mode())
        .unwrap_or_else(|| app.bag.in_hand_label());
    let effort_selectable = chrome.effort_selectable();
    let route_inspectable = app.bag.has_route_choices();
    let fallback_armed = crate::agent::club::fallback_armed();
    let (moa_scope, moa_formation) = moa_chip_identity(app);
    let model_enabled = !busy && route_inspectable;
    let busy_formation_editable = busy && (app.moa_armed().is_some() || app.moa_deck.is_some());
    let pill_clickable = model_enabled || busy_formation_editable;
    let glass_active = crate::ui::glass::active();

    let cache_hit = app.agent_control_chips.as_ref().is_some_and(|cache| {
        cache.width == area.width
            && cache.height == area.height
            && cache.busy == busy
            && cache.route_just_set == route_just_set
            && cache.fallback_armed == fallback_armed
            && cache.effort_selectable == effort_selectable
            && cache.mode.as_deref() == chrome.mode()
            && cache.effort.as_deref() == chrome.effort()
            && cache.route == route
            && cache.has_route_choices == route_inspectable
            && cache.moa_scope == moa_scope
            && cache.moa_formation == moa_formation
    });
    if !cache_hit {
        let drop_caret = if pill_clickable { " ▾" } else { "" };
        // Concept J + I2: ONE unified top model button (`◈ <Model> ▾`).
        // In Glass mode, the GPU `z = -12` machined pill supplies the border;
        // in plain terminals, crisp square brackets frame the clickable pill.
        let shell = if glass_active { 4 } else { 6 } + control_width(drop_caret);
        let value_budget = (area.width as usize).saturating_sub(shell).max(1);
        let value = truncate_control_value(route, value_budget);
        let model_text = if glass_active {
            format!(" ◈ {value}{drop_caret} ")
        } else {
            format!("[◈ {value}{drop_caret}]")
        };
        let moa_label = app.moa_formation_chip_label();
        let moa_text = if busy {
            format!("[{moa_label}:EDIT ▾]")
        } else {
            format!("[{moa_label} ▾]")
        };
        app.agent_control_chips = Some(crate::app::AgentControlChipCache {
            width: area.width,
            height: area.height,
            busy,
            route_just_set,
            fallback_armed,
            effort_selectable,
            mode: chrome.mode().map(str::to_string),
            effort: chrome.effort().map(str::to_string),
            route: route.to_string(),
            has_route_choices: route_inspectable,
            moa_scope,
            moa_formation,
            stacked: false,
            include_think: false,
            include_moa: false,
            model_text,
            think_text: String::new(),
            moa_text,
        });
    }
    let model_text = app
        .agent_control_chips
        .as_ref()
        .expect("agent control chips filled")
        .model_text
        .clone();

    let model_width = control_width_u16(&model_text).min(area.width);
    let btn_rect = Rect::new(area.x, area.y, model_width, 1);
    if app.agent_control_area.is_none() {
        app.agent_control_area = Some(btn_rect);
    }
    if app.model_button_area.is_none() {
        app.model_button_area = Some(btn_rect);
    }

    let menu_open = app.agent_menu.is_some();
    let style = if route_just_set && !busy {
        Style::new()
            .fg(ratatui::style::Color::Black)
            .bg(HUD_PHOSPHOR)
            .add_modifier(Modifier::BOLD)
    } else if menu_open {
        Style::new()
            .fg(HUD_PHOSPHOR)
            .add_modifier(Modifier::BOLD)
    } else if model_enabled {
        Style::new()
            .fg(ratatui::style::Color::Rgb(216, 228, 238))
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(HUD_DIM)
    };

    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(model_text, style))).style(dim_panel_style()),
        btn_rect,
    );
    if model_enabled {
        app.agent_buttons.push((btn_rect, AgentButton::Model));
    } else if busy_formation_editable {
        app.agent_buttons.push((btn_rect, AgentButton::MoaDeck));
    }
}

fn moa_chip_identity(app: &App) -> (u8, u64) {
    use crate::app::control::MoaPhase;
    let armed = app
        .moa_armed()
        .map_or(0, |engagement| engagement.formation.cache_key());
    match app.moa_phase() {
        MoaPhase::NextTurn => (1, armed),
        MoaPhase::Session => (2, armed),
        MoaPhase::Engaged => (4, 0),
        MoaPhase::Staging => match app.moa_deck.as_ref().map(|deck| deck.selected()) {
            Some(formation) if !formation.is_resting() => (3, formation.id.cache_key()),
            _ => (0, 0),
        },
        MoaPhase::Idle => (0, 0),
    }
}

fn render_agent_feedback_controls(frame: &mut Frame, app: &mut App, area: Rect) {
    let Some(route) = pending_feedback_route(app) else {
        return;
    };
    if area.width == 0 || area.height == 0 {
        return;
    }
    let useful = "[+ useful]";
    let miss = "[- miss]";
    let useful_style = Style::new().fg(HUD_PHOSPHOR).add_modifier(Modifier::BOLD);
    let enabled_style = Style::new().fg(HUD_BLUE).add_modifier(Modifier::BOLD);
    let disabled_style = Style::new().fg(HUD_DIM);
    let mut feedback = vec![
        Span::styled(useful, useful_style),
        Span::raw(" "),
        Span::styled(miss, enabled_style),
    ];
    let useful_width = control_width_u16(useful);
    let miss_width = control_width_u16(miss);
    let used = usize::from(useful_width) + 1 + usize::from(miss_width);
    if area.width as usize > used + 3 {
        let max_route = area.width as usize - used - 3;
        feedback.push(Span::styled(
            format!(" · {}", truncate_control_value(&route, max_route)),
            disabled_style,
        ));
    }
    app.agent_buttons.push((
        Rect::new(area.x, area.y, useful_width.min(area.width), 1),
        AgentButton::RateUseful,
    ));
    app.agent_buttons.push((
        Rect::new(
            area.x.saturating_add(useful_width).saturating_add(1),
            area.y,
            miss_width.min(area.width.saturating_sub(useful_width.saturating_add(1))),
            1,
        ),
        AgentButton::RateMiss,
    ));
    frame.render_widget(
        Paragraph::new(Line::from(feedback)).style(dim_panel_style()),
        area,
    );
}

fn render_round_table_card(frame: &mut Frame, app: &mut App, area: Rect) -> Rect {
    if !side_column_kitty_compose_allowed() {
        return area;
    }
    if area.width < 30 || area.height < 9 {
        return area;
    }
    let Some(presentation) = app
        .council
        .presentation()
        .or_else(|| app.table_council_presentation())
    else {
        return area;
    };
    let table_height = area.height.saturating_sub(3).min(8);
    if table_height < 5 {
        return area;
    }
    let [table_card, remainder] =
        Layout::vertical([Constraint::Length(table_height), Constraint::Min(3)]).areas(area);
    // The table itself shows who sits and who has answered; the title names
    // the place and what it is doing, and only the seats the table cannot fit.
    let beyond = if presentation.omitted_seats > 0 {
        format!(" · {} more", presentation.omitted_seats)
    } else {
        String::new()
    };
    let title = truncate_control_value(
        &format!(" Round Table · {}{beyond} ", presentation.stage),
        table_card.width.saturating_sub(2) as usize,
    );
    let block = Block::default()
        .borders(Borders::ALL)
        .style(panel_style())
        .border_style(Style::new().fg(HUD_DIM))
        .title(title);
    let inner = block.inner(table_card);
    frame.render_widget(block, table_card);

    if !render_painted_council(frame, app, inner, &presentation) {
        frame.render_widget(
            Paragraph::new("the council gathers…")
                .alignment(Alignment::Center)
                .style(dim_panel_style()),
            inner,
        );
    }
    remainder
}

/// The painted station table, lit by the council, with the seats named
/// beside it when the card has the room. False until the first picture is
/// on screen, so the card keeps its gathering line meanwhile.
fn render_painted_council(
    frame: &mut Frame,
    app: &mut App,
    inner: Rect,
    presentation: &crate::ui::viz::council::CouncilPresentation,
) -> bool {
    use crate::ui::viz::agentviz::SeatState;
    use crate::ui::viz::council_table;
    if inner.width == 0 || inner.height == 0 {
        return false;
    }
    let cols =
        council_table::columns_for(inner.height, app.viewer.map_cell_pixels()).min(inner.width);
    // The roll beside the table: room for a mark, a space and a short name.
    let roll_width = inner.width.saturating_sub(cols + 2);
    let table_area = if roll_width >= 8 {
        Rect::new(inner.x + 1, inner.y, cols, inner.height)
    } else {
        Rect::new(
            inner.x + (inner.width - cols) / 2,
            inner.y,
            cols,
            inner.height,
        )
    };
    let states: Vec<SeatState> = presentation.seats.iter().map(|seat| seat.state).collect();
    let deed = presentation.deed;
    let picture = council_table::picture_key(&states, deed);
    let shown = app
        .viewer
        .render_council_table(frame, table_area, picture, move || {
            council_table::compose(&states, deed)
        });
    if !shown {
        return false;
    }
    if roll_width >= 8 {
        let roll_area = Rect::new(
            table_area.right() + 2,
            inner.y,
            inner.right().saturating_sub(table_area.right() + 2),
            inner.height,
        );
        frame.render_widget(
            Paragraph::new(council_roll(presentation, roll_area)).style(panel_style()),
            roll_area,
        );
    }
    true
}

/// One line per seat: a lit candle for a sitting seat, a mark for an
/// answer, a cross for a failure, a dim dot for a cut seat.
fn council_roll(
    presentation: &crate::ui::viz::council::CouncilPresentation,
    area: Rect,
) -> Vec<Line<'static>> {
    use crate::ui::viz::agentviz::SeatState;
    let rows = area.height as usize;
    let seats = &presentation.seats;
    let shown = if seats.len() > rows {
        rows.saturating_sub(1)
    } else {
        seats.len()
    };
    let name_cells = area.width.saturating_sub(2) as usize;
    let mut lines: Vec<Line<'static>> = seats
        .iter()
        .take(shown)
        .map(|seat| {
            let (mark, ink) = match seat.state {
                SeatState::Running => ("●", HUD_GOLD),
                SeatState::Returned => ("✓", HUD_VERIFIED),
                SeatState::Failed => ("✗", crate::ui::hud::HUD_DANGER),
                SeatState::Cut => ("·", HUD_DIM),
            };
            let name_ink = if seat.state == SeatState::Cut {
                HUD_DIM
            } else {
                HUD_TEXT
            };
            Line::from(vec![
                Span::styled(format!("{mark} "), Style::new().fg(ink)),
                Span::styled(
                    truncate_control_value(&seat.label, name_cells),
                    Style::new().fg(name_ink),
                ),
            ])
        })
        .collect();
    let rest = seats.len() - shown + presentation.omitted_seats;
    if rest > 0 {
        lines.push(Line::styled(
            format!("+{rest} more"),
            Style::new().fg(HUD_DIM),
        ));
    }
    lines
}

/// Test-frozen entry — see [`render_agent_controls`] for the wrapper rule.
#[cfg(test)]
pub(crate) fn render_agent_bay(frame: &mut Frame, app: &mut App, area: Rect) {
    let chrome = FrameChrome::compute(&app.bag);
    render_agent_bay_in(frame, app, area, &chrome);
}

/// Keep the stream rectangular and full-width. The compact portrait owns only
/// a bottom band, never a column alongside long text. Tiny bays spend every
/// available cell on reasoning rather than squeezing it around an avatar.
///
/// The trace strip at the top of the bay is guaranteed this many rows at every
/// size (operator request 2026-09-16: the trace must be accessible at all
/// times, even when the canvas is compressed).
const MIN_TRACE_ROWS: u16 = 2;

/// The bay's reasoning flow and the avatar's block. Operator definition
/// (2026-09-24): the block is a quarter of the bay's inner width (`bay`,
/// stable while rows come and go), and that width defines the avatar. Its
/// height is what the portrait needs to fill the width (`rows_per_column`:
/// the image's height over width in cells, at the real cell size), plus the
/// gutter row above it, up to half the bay's height (a short bay keeps its text; the
/// image then fits the height instead). Without a portrait image, or until
/// its shape is known, it takes a third of the bay's height. The block stands
/// in the lower-right corner of `area`, the body below the controls, and
/// never takes the trace strip above it.
fn agent_bay_flow_layout(
    area: Rect,
    bay: Rect,
    with_portrait: bool,
    rows_per_column: Option<f32>,
) -> (Rect, Option<Rect>) {
    // Operator request 2026-09-16: the agent trace must be accessible at all
    // bay sizes. Even the smallest bays keep a guaranteed trace strip at the
    // top and stack the portrait vertically beneath it — no size class drops
    // the trace or the portrait entirely.
    if !with_portrait || area.width < 20 || area.height < 4 {
        return (area, None);
    }
    let block_w = (bay.width / 4).clamp(4, area.width);
    // A one-cell gutter on the left and top (where the L's edges were drawn)
    // keeps the image in its spot; the image fills the rest in width and is
    // given every row it needs (rounded up), plus the gutter row.
    let fitted = rows_per_column
        .filter(|rows| rows.is_finite() && *rows > 0.0)
        .map(|rows| ((f32::from(block_w - 1) * rows).ceil() as u16 + 1).min(bay.height / 2));
    let block_h = fitted
        .unwrap_or(bay.height / 3)
        .max(2)
        .min(area.height.saturating_sub(MIN_TRACE_ROWS));
    let flow = Rect {
        height: area.height - block_h,
        ..area
    };
    let block = Rect::new(
        area.right() - block_w,
        area.bottom() - block_h,
        block_w,
        block_h,
    );
    (flow, Some(block))
}

/// The avatar's height over width in cells, from the helm sheet's frame size
/// and the cell size its canvas is built for. `None` until the sheet is
/// decoded (the live cockpit decodes on a worker; previews decode here).
fn avatar_rows_per_column(app: &App, profile: AgentProfile) -> Option<f32> {
    // Only a portrait image has a shape to fit; the compact identity text
    // takes the fixed third.
    if !portrait_states_enabled()
        || !app.viewer.portraits_enabled()
        || !side_column_kitty_compose_allowed()
    {
        return None;
    }
    let path =
        crate::platform::runtime_paths::cockpit_dir().join(crate::ui::helm::sheet(profile.key)?);
    let (w, h) = crate::ui::helm::frame_size(&path, app.viewer.portrait_synchronous())?;
    let (cell_w, cell_h) = app.viewer.portrait_cell_pixels();
    (w > 0 && h > 0).then(|| (h as f32 / w as f32) * (f32::from(cell_w) / f32::from(cell_h)))
}

/// Draw the avatar block, borderless, in the bay's lower-right corner. The
/// portrait, or the compact identity without image support, fills the block
/// less a one-cell gutter on its left and top, anchored to the bay's corner
/// (operator request 2026-09-24: no frame lines, same spot).
fn render_avatar_frame(
    frame: &mut Frame,
    app: &mut App,
    block: Rect,
    profile: AgentProfile,
    chrome: &FrameChrome,
    caption: &str,
    active: bool,
) {
    app.bay_portrait_area = Some(block);
    if block.width < 2 || block.height < 2 {
        return;
    }
    let inner = Rect::new(block.x + 1, block.y + 1, block.width - 1, block.height - 1);
    if !render_terminal_agent_portrait(frame, app, inner, profile, chrome) {
        frame.render_widget(
            Paragraph::new(bay_profile_lines(app, profile, caption, active))
                .style(dim_panel_style()),
            inner,
        );
    }
}

fn active_computer_activity(
    app: &App,
) -> Option<crate::ui::views::agent_view::ComputerActivity> {
    app.tool_strip
        .current()
        .filter(|entry| !entry.done)
        .map(|entry| {
            crate::ui::views::agent_view::classify_computer_activity(&entry.name, &entry.args)
        })
}

/// Compute the frameless vertical Fantasia gutter width (5–7 cells when the
/// upper-right bay has room beside unobstructed streaming CoT).
pub(crate) fn fantasia_gutter_width(bay_inner_width: u16) -> u16 {
    crate::ui::behavior_state::fantasia_gutter_width(bay_inner_width)
}

fn legacy_bay_portrait_mode(app: &App) -> bool {
    app.viewer.portrait_synchronous()
        || std::env::var("ANGEL_BAY_PORTRAIT").is_ok_and(|v| v == "1")
}

pub(crate) fn render_agent_bay_in(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    chrome: &FrameChrome,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    if !legacy_bay_portrait_mode(app) {
        render_frameless_fantasia_bay(frame, app, area, chrome);
        return;
    }
    let profile = app.active_profile();
    let active = portrait_active(app);
    let _header_owns_card = app.header_card_area.is_some();
    let live_activity = active_computer_activity(app);
    let title = if app.pending_approval.is_some() {
        format!(" {} · Approval needed ", profile.name)
    } else if let Some(act) = live_activity {
        format!(" {} · {} ", profile.name, act.bay_verb)
    } else if app.bg_job.is_some() {
        format!(" {} · Working ", profile.name)
    } else if app.thinking.is_some() {
        format!(" {} · Thinking ", profile.name)
    } else if !app.reasoning.is_empty() {
        format!(" {} · Previous turn ", profile.name)
    } else {
        format!(" {} ", profile.name)
    };
    let focused = app
        .module_host
        .focused()
        .is_some_and(|module| module.as_str() == "agent");
    let mut border = if focused {
        HUD_BLUE_BORDER_STYLE
    } else {
        Style::new().fg(HUD_DIM)
    };
    // Six-state border tint: the portrait state paints the bay frame. Blocked
    // outranks the focus tint (a missed approval modal must read from across
    // the room); the other states tint only an unfocused bay so the focus
    // indicator stays legible. Idle keeps the default chrome.
    if portrait_states_enabled() {
        let state = portrait_state(app);
        if let Some(tint) = state.border_tint()
            && (state == crate::ui::views::agent_view::PortraitState::Blocked || !focused)
        {
            border = Style::new().fg(tint);
        }
    }
    let block = transparent_hud_block(title.as_str()).border_style(border);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let header_owns_route_controls = app.agent_control_area.is_some();
    let base_controls_h = if header_owns_route_controls {
        0
    } else if inner.height >= 6 && (20..38).contains(&inner.width) {
        2
    } else {
        u16::from(inner.height >= 6 && inner.width >= 20)
    };
    let feedback_h =
        u16::from(inner.height >= 6 && inner.width >= 20 && pending_feedback_route(app).is_some());
    let sections = Layout::vertical([
        Constraint::Length(base_controls_h),
        Constraint::Length(feedback_h),
        Constraint::Min(2),
    ])
    .split(inner);
    if base_controls_h > 0 {
        render_agent_controls_in(frame, app, sections[0], chrome);
    }
    if feedback_h > 0 {
        render_agent_feedback_controls(frame, app, sections[1]);
    }
    let body_area = render_round_table_card(frame, app, sections[2]);

    // Provider-exposed text persists after a turn and does not depend on focus.
    // Identity stays below it so long lines can use the entire bay width.
    let show_reasoning_body = !app.reasoning.is_empty()
        || app.bg_job.is_some()
        || app.thinking.is_some()
        || app.header_card_area.is_some()
        || app.agent_info_area.is_some()
        || body_area.height < 6;
    let header_owns_portrait = app.header_portrait_area.is_some();
    if show_reasoning_body {
        let shape = avatar_rows_per_column(app, profile);
        let (flow_area, avatar_area) =
            agent_bay_flow_layout(body_area, inner, !header_owns_portrait, shape);
        render_reasoning_body(frame, app, flow_area);
        // Without image support the compact identity still occupies the
        // same framed slot, never the reasoning hit rectangle.
        if let Some(avatar_area) = avatar_area {
            let caption = agent_profile_caption_label(app);
            render_avatar_frame(frame, app, avatar_area, profile, chrome, &caption, active);
        }
        return;
    }

    let route_receipt = fresh_brain_route_receipt(app).map(|label| format!("route set · {label}"));
    let (context_pressure, pressure_alert) = if body_area.height >= 8 {
        let (p, line) = agent_route_capability_paint(app, body_area.width as usize);
        if matches!(p, ContextPressure::Warning(_) | ContextPressure::Critical(_)) {
            (p, line)
        } else {
            (ContextPressure::Normal, None)
        }
    } else {
        (ContextPressure::Normal, None)
    };
    let footer_h = if body_area.height >= 6 {
        u16::from(route_receipt.is_some()) + u16::from(pressure_alert.is_some())
    } else {
        0
    };
    let shape = avatar_rows_per_column(app, profile);
    let (upper_area, avatar_area) =
        agent_bay_flow_layout(body_area, inner, !header_owns_portrait, shape);
    let [notice_area, footer_area] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(footer_h)]).areas(upper_area);
    render_reasoning_body(frame, app, notice_area);
    let label = agent_profile_caption_label(app);
    if let Some(avatar_area) = avatar_area {
        render_avatar_frame(frame, app, avatar_area, profile, chrome, &label, active);
    }

    if footer_h > 0 {
        let mut lines = Vec::new();
        if let Some(receipt) = route_receipt {
            lines.push(Line::from(Span::styled(
                truncate_control_value(&receipt, footer_area.width as usize),
                Style::new().fg(HUD_PHOSPHOR).add_modifier(Modifier::BOLD),
            )));
        }
        if let Some(alert) = pressure_alert {
            let style = match context_pressure {
                ContextPressure::Critical(_) => Style::new()
                    .fg(crate::ui::hud::HUD_DANGER)
                    .add_modifier(Modifier::BOLD),
                _ => Style::new().fg(HUD_GOLD).add_modifier(Modifier::BOLD),
            };
            lines.push(Line::from(Span::styled(
                truncate_control_value(&alert, footer_area.width as usize),
                style,
            )));
        }
        frame.render_widget(Paragraph::new(lines).style(dim_panel_style()), footer_area);
    }
}

fn live_fantasia_state_for_terminal(app: &App) -> (crate::ui::behavior_state::FantasiaState, f32) {
    let snap = crate::ui::behavior_state::snapshot();
    let now = Instant::now();
    let active_act = active_computer_activity(app);
    let node_hint = active_act.map(|act| {
        let target = app
            .tool_strip
            .current()
            .map(|e| e.args.as_str())
            .unwrap_or("");
        crate::ui::behavior_state::OrreryNode::from_subsystem(act.subsystem, act.bay_verb, target)
    });
    let turn_running = app.thinking.is_some() || app.bg_job.is_some() || snap.turn_running;
    let active_tool = active_act.is_some() || snap.active_tool;
    let bloom = snap.breakthrough_progress(now);
    let state = if let Some(node) = node_hint {
        crate::ui::behavior_state::derive_fantasia_state(
            turn_running,
            active_tool,
            node,
            false,
            app.pending_approval.is_some(),
            false,
            bloom.is_some(),
        )
    } else if app.pending_approval.is_some() {
        crate::ui::behavior_state::FantasiaState::Tension
    } else if turn_running && snap.effective_fantasia(now).is_idle() {
        crate::ui::behavior_state::FantasiaState::Thinking
    } else {
        snap.effective_fantasia(now)
    };
    (state, bloom.unwrap_or(0.0))
}

/// Concept J + E frameless upper-right bay:
/// - No boxy outer/inner frame borders so the vertical circuit conduit rises
///   unbroken from `Core` straight into the vertical Fantasia living line.
/// - Left frameless gutter (5–7 cells): vertical Fantasia optical soundtrack
///   (GPU `z = -8` in `angel-glass`; `dotmax` 2×4 Braille in plain terminals).
/// - Right unobstructed pane: streaming Chain of Thought (`render_reasoning_body`),
///   100% copy-selectable with `PaneId::AgentBay` strictly excluding the gutter.
fn render_frameless_fantasia_bay(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    chrome: &FrameChrome,
) {
    // Leave left column `area.x` to the center vertical divider seam, 1 row at
    // top beneath the beveled glass bar, 1 col right margin for clean rail
    // breathing room, and 1 row bottom margin so the collapsed-border overlap
    // (`spacing(-1)`) never intersects the borderless Orrery pane below.
    let left_inset = u16::from(area.width > 3);
    let right_inset = u16::from(area.width > 3);
    let top_inset = u16::from(area.height > 2);
    let bottom_inset = u16::from(area.height > 2);
    let inner = Rect::new(
        area.x.saturating_add(left_inset),
        area.y.saturating_add(top_inset),
        area.width.saturating_sub(left_inset + right_inset),
        area.height.saturating_sub(top_inset + bottom_inset),
    );
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let header_owns_route_controls = app.agent_control_area.is_some();
    let base_controls_h = if header_owns_route_controls {
        0
    } else {
        u16::from(inner.height >= 6 && inner.width >= 20)
    };
    let feedback_h =
        u16::from(inner.height >= 6 && inner.width >= 20 && pending_feedback_route(app).is_some());
    let sections = Layout::vertical([
        Constraint::Length(base_controls_h),
        Constraint::Length(feedback_h),
        Constraint::Min(2),
    ])
    .split(inner);
    if base_controls_h > 0 {
        render_agent_controls_in(frame, app, sections[0], chrome);
    }
    if feedback_h > 0 {
        render_agent_feedback_controls(frame, app, sections[1]);
    }
    let body_area = render_round_table_card(frame, app, sections[2]);
    if body_area.width == 0 || body_area.height == 0 {
        return;
    }

    let gutter_w = fantasia_gutter_width(body_area.width);
    let (gutter_rect, cot_area) = if gutter_w > 0 && body_area.width > gutter_w + 6 {
        let gap = 1u16;
        let gutter = Rect::new(body_area.x, body_area.y, gutter_w, body_area.height);
        let right_x = body_area.x.saturating_add(gutter_w + gap);
        let right_w = body_area.width.saturating_sub(gutter_w + gap);
        (Some(gutter), Rect::new(right_x, body_area.y, right_w, body_area.height))
    } else {
        (None, body_area)
    };

    app.fantasia_gutter_area = gutter_rect;
    if let Some(gutter) = gutter_rect
        && !crate::ui::glass::active()
    {
        let (state, bloom_decay) = live_fantasia_state_for_terminal(app);
        let t = if state.is_idle()
            || app.visual_motion == crate::ui::viz::lifecycle_viz::MotionMode::Off
        {
            0.0
        } else {
            app.started.elapsed().as_secs_f32()
        };
        crate::ui::behavior_state::render_fantasia_braille(frame, gutter, state, t, bloom_decay);
    }

    let route_receipt = fresh_brain_route_receipt(app).map(|label| format!("route set · {label}"));
    let (context_pressure, pressure_alert) = if cot_area.height >= 5 {
        let (p, line) = agent_route_capability_paint(app, cot_area.width as usize);
        match p {
            ContextPressure::Warning(pct) => {
                let compact = if cot_area.width < 38 {
                    Some(format!("~{pct}% · compact soon"))
                } else {
                    line.or_else(|| Some(format!("~{pct}% · compact soon")))
                };
                (p, compact)
            }
            ContextPressure::Critical(pct) => {
                let compact = if cot_area.width < 38 {
                    Some(format!("~{pct}% · /compact now"))
                } else {
                    line.or_else(|| Some(format!("~{pct}% · /compact now")))
                };
                (p, compact)
            }
            ContextPressure::Normal => (ContextPressure::Normal, None),
        }
    } else {
        (ContextPressure::Normal, None)
    };
    let footer_h = if cot_area.height >= 5 {
        u16::from(route_receipt.is_some()) + u16::from(pressure_alert.is_some())
    } else {
        0
    };
    let [reasoning_area, footer_area] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(footer_h)]).areas(cot_area);
    let has_reasoning_or_job = !app.reasoning.is_empty() || app.bg_job.is_some();
    if has_reasoning_or_job {
        render_reasoning_body(frame, app, reasoning_area);
    } else {
        // Release any large prior-turn reasoning wrap index and keep cache metadata
        // aligned with the now-empty reasoning buffer.
        if app.reasoning_wrap.rows.capacity() >= 1000 {
            app.reasoning_wrap.rows = Vec::new();
        } else {
            app.reasoning_wrap.rows.clear();
        }
        app.reasoning_wrap.lines = 0;
        app.reasoning_wrap.fresh_row = false;
        app.reasoning_wrap.viewport_height = usize::from(reasoning_area.height);
        app.reasoning_wrap.observed.clear();
        app.reasoning_wrap.key = Some(crate::app::ReasoningWrapKey {
            width: reasoning_area.width.saturating_sub(1).max(1),
            streaming: false,
            wrap_trim: false,
            shown: 0,
            reasoning_len: 0,
            live_thinking: app.thinking.is_some(),
            bg_job: false,
        });
        app.reasoning_scroll = 0;
        render_live_execution_spine(frame, app, reasoning_area, chrome);
    }

    if footer_h > 0 {
        let mut lines = Vec::new();
        if let Some(receipt) = route_receipt {
            lines.push(Line::from(Span::styled(
                truncate_control_value(&receipt, footer_area.width as usize),
                Style::new().fg(HUD_PHOSPHOR).add_modifier(Modifier::BOLD),
            )));
        }
        if let Some(alert) = pressure_alert {
            let style = match context_pressure {
                ContextPressure::Critical(_) => Style::new()
                    .fg(crate::ui::hud::HUD_DANGER)
                    .add_modifier(Modifier::BOLD),
                _ => Style::new().fg(HUD_GOLD).add_modifier(Modifier::BOLD),
            };
            lines.push(Line::from(Span::styled(
                truncate_control_value(&alert, footer_area.width as usize),
                style,
            )));
        }
        frame.render_widget(Paragraph::new(lines).style(dim_panel_style()), footer_area);
    }
}

/// High-signal Live Execution Spine rendered beside the vertical Fantasia line
/// whenever no Chain-of-Thought text is streaming (e.g. non-CoT / direct models).
/// Zero filler noise: when idle with no live/recent execution steps, leaves the
/// obsidian glass beside the dormant hairline clean and unobstructed.
fn render_live_execution_spine(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    _chrome: &FrameChrome,
) {
    use crate::ui::behavior_state::OrreryNode;
    use ratatui::style::Color;

    if area.height == 0 || area.width == 0 {
        return;
    }
    let body = if area.width > 1 {
        Rect {
            width: area.width.saturating_sub(1),
            ..area
        }
    } else {
        area
    };
    app.panes.push(mouse::PaneId::AgentBay, body);
    if body.width < 10 || body.height < 2 {
        return;
    }

    let snap = crate::ui::behavior_state::snapshot();
    let mut lines: Vec<Line<'static>> = Vec::with_capacity(usize::from(body.height));
    let max_w = usize::from(body.width);

    // Node-synced color helper (matches Orrery stars 1:1).
    let node_color = |node: OrreryNode| match node {
        OrreryNode::Core => HUD_PHOSPHOR,
        OrreryNode::Read => HUD_BLUE,
        OrreryNode::Build => HUD_GOLD,
        OrreryNode::Verify => crate::ui::hud::HUD_VERIFIED,
        OrreryNode::Net => Color::Rgb(104, 176, 255),
        OrreryNode::Mem => Color::Rgb(166, 148, 245),
    };

    // Priority alert if approval is pending.
    if app.pending_approval.is_some() && lines.len() < usize::from(body.height) {
        lines.push(Line::from(Span::styled(
            truncate_control_value("awaiting approval", max_w),
            Style::new()
                .fg(crate::ui::hud::HUD_DANGER)
                .add_modifier(Modifier::BOLD),
        )));
    }

    // Live execution spine steps (from live tool_strip + MiniStage recent_steps),
    // rendered with natural lowercase verbs color-synced 1:1 with Orrery star nodes.
    let mut step_rows_added = 0usize;
    let remaining_for_steps = usize::from(body.height).saturating_sub(lines.len());
    if remaining_for_steps > 0 {
        if let Some(entry) = app.tool_strip.current().filter(|e| !e.done) {
            let act = crate::ui::views::agent_view::classify_computer_activity(
                &entry.name,
                &entry.args,
            );
            let node = OrreryNode::from_subsystem(act.subsystem, act.bay_verb, &entry.args);
            let verb = act.bay_verb.to_ascii_lowercase();
            let target_budget = max_w.saturating_sub(verb.len() + 3);
            let target = truncate_control_value(&entry.name, target_budget);
            lines.push(Line::from(vec![
                Span::styled(
                    format!("▸ {verb} "),
                    Style::new().fg(node_color(node)).add_modifier(Modifier::BOLD),
                ),
                Span::styled(target, Style::new().fg(Color::Rgb(218, 234, 246))),
            ]));
            step_rows_added += 1;
        }
        for step in &snap.recent_steps {
            if lines.len() >= usize::from(body.height) {
                break;
            }
            if step.active && step_rows_added > 0 {
                continue;
            }
            let (glyph, glyph_fg) = if step.active {
                ("▸", node_color(step.node))
            } else if step.ok {
                ("✓", crate::ui::hud::HUD_VERIFIED)
            } else {
                ("×", crate::ui::hud::HUD_DANGER)
            };
            let verb = if step.verb.is_empty() {
                step.node.label().to_ascii_lowercase()
            } else {
                step.verb.to_ascii_lowercase()
            };
            let target_budget = max_w.saturating_sub(verb.len() + 3);
            let short_target = step
                .target
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or(step.target.as_str());
            let target = truncate_control_value(short_target, target_budget);
            lines.push(Line::from(vec![
                Span::styled(format!("{glyph} "), Style::new().fg(glyph_fg)),
                Span::styled(
                    format!("{verb} "),
                    Style::new().fg(if step.active {
                        node_color(step.node)
                    } else {
                        Color::Rgb(118, 142, 162)
                    }),
                ),
                Span::styled(
                    target,
                    Style::new().fg(if step.active {
                        Color::Rgb(218, 234, 246)
                    } else {
                        Color::Rgb(136, 154, 170)
                    }),
                ),
            ]));
            step_rows_added += 1;
        }
    }

    // Active non-CoT turn with no tool call yet: single minimal live pulse readout.
    if step_rows_added == 0
        && lines.len() < usize::from(body.height)
        && let Some(thinking) = &app.thinking
    {
        let secs = thinking.started.elapsed().as_secs_f32();
        let label = format!("▸ working · {secs:.1}s");
        lines.push(Line::from(Span::styled(
            truncate_control_value(&label, max_w),
            Style::new().fg(HUD_PHOSPHOR),
        )));
    }

    if !lines.is_empty() {
        frame.render_widget(Paragraph::new(lines), body);
    }
}

pub(crate) fn render_reasoning_body(frame: &mut Frame, app: &mut App, area: Rect) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let bg_cancel_text = app
        .bg_job
        .as_ref()
        .map(|job| format!("{} · Esc cancels", job.operation()));
    let (cancel_area, body) = if let Some(ref label) = bg_cancel_text
        && area.height >= 2
    {
        let label_cols = unicode_width::UnicodeWidthStr::width(label.as_str());
        let cancel_h = if area.height >= 3 && label_cols > usize::from(area.width) {
            2
        } else {
            1
        };
        let [cancel, body] =
            Layout::vertical([Constraint::Length(cancel_h), Constraint::Min(1)]).areas(area);
        (Some(cancel), body)
    } else {
        (None, area)
    };
    // The bar must never overwrite a final text cell or the fresh tail.
    let scroll_area = body;
    let body = Rect {
        width: body.width.saturating_sub(1).max(1),
        ..body
    };
    // This is the exact text viewport after the scrollbar gutter. Portrait
    // cells stay outside this rect so they cannot enter the copy selection.
    app.panes.push(mouse::PaneId::AgentBay, body);
    if let (Some(cancel_area), Some(label)) = (cancel_area, bg_cancel_text) {
        frame.render_widget(
            Paragraph::new(label)
                .wrap(Wrap { trim: false })
                .style(Style::new().fg(HUD_DIM)),
            cancel_area,
        );
    }
    let background_output = app
        .bg_job
        .as_ref()
        .and_then(control::BackgroundJob::live_output);
    let shown = app.reasoning_shown.min(app.reasoning.len());
    let visible = if app.bg_job.is_some() {
        background_output
            .as_deref()
            .unwrap_or("Waiting for process output…")
    } else if app.reasoning.is_empty() {
        ""
    } else {
        &app.reasoning[..shown]
    };
    // While streaming, the fresh tail aligns with the portrait's right edge
    // below the text viewport. Settled text wraps full-width above it; overflow
    // follows the bottom unless the reader has scrolled to an earlier anchor.
    let streaming = app.bg_job.is_none()
        && !app.reasoning.is_empty()
        && (app.thinking.is_some() || shown < app.reasoning.len());
    let (settled, fresh) = if streaming {
        maybe_speech_flow_split(visible, usize::from(body.width).min(24))
    } else {
        (visible, "")
    };
    let reasoning_style = if app.bg_job.is_none() && app.reasoning.is_empty() {
        Style::new().fg(HUD_DIM)
    } else {
        PHOSPHOR_BOLD_STYLE
    };
    // Wrap key: body width, streaming vs settled, `trim: false`, shown-range
    // into `app.reasoning`, thinking/bg_job presence, and exact settled content.
    const WRAP_TRIM: bool = false;
    let wrap_width = body.width.max(1);
    let viewport_height = usize::from(body.height);
    let previous_total = app
        .reasoning_wrap
        .lines
        .saturating_add(usize::from(app.reasoning_wrap.fresh_row));
    let previous_bottom = previous_total.saturating_sub(app.reasoning_wrap.viewport_height);
    let previous_y = previous_bottom.saturating_sub(app.reasoning_scroll);
    let anchor = (app.reasoning_scroll > 0)
        .then(|| app.reasoning_wrap.rows.get(previous_y).map(|row| row.start))
        .flatten();
    let mut replacement_rows = None;
    let settled_lines = app.reasoning_wrap.settled_lines(
        crate::app::ReasoningWrapKey {
            width: wrap_width,
            streaming,
            wrap_trim: WRAP_TRIM,
            shown,
            reasoning_len: app.reasoning.len(),
            live_thinking: app.thinking.is_some(),
            bg_job: app.bg_job.is_some(),
        },
        settled,
        || {
            let rows = reasoning_row_ranges(settled, wrap_width);
            let count = rows.len();
            replacement_rows = Some(rows);
            count
        },
    );
    if let Some(rows) = replacement_rows {
        app.reasoning_wrap.rows = rows;
    }
    let total = settled_lines.saturating_add(usize::from(!fresh.is_empty()));
    let bottom = total.saturating_sub(viewport_height);
    if let Some(anchor) = anchor {
        let row = app
            .reasoning_wrap
            .rows
            .partition_point(|row| row.start <= anchor)
            .saturating_sub(1);
        app.reasoning_scroll = bottom.saturating_sub(row);
    }
    app.reasoning_scroll = app.reasoning_scroll.min(bottom);
    let y = bottom - app.reasoning_scroll;
    app.reasoning_wrap.viewport_height = viewport_height;
    app.reasoning_wrap.fresh_row = !fresh.is_empty();
    let visible_rows = reasoning_visible_rows(
        settled,
        &app.reasoning_wrap.rows,
        y,
        viewport_height,
        wrap_width,
    );
    frame.render_widget(Paragraph::new(visible_rows).style(reasoning_style), body);
    if !fresh.is_empty() {
        let row = settled_lines.saturating_sub(y);
        if row < viewport_height {
            let fresh_area = Rect {
                x: body.x,
                y: body.y.saturating_add(row as u16),
                width: body.width,
                height: 1,
            };
            // The fresh tail ends above the bottom-right portrait.
            let align = ratatui::layout::Alignment::Right;
            frame.render_widget(
                Paragraph::new(fresh)
                    .alignment(align)
                    .style(Style::new().fg(HUD_PHOSPHOR).add_modifier(Modifier::ITALIC)),
                fresh_area,
            );
        }
    }
    if total > viewport_height && scroll_area.width > 1 {
        let mut sb = ScrollbarState::new(total)
            .viewport_content_length(body.height as usize)
            .position(y);
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None)
                .track_symbol(Some("·"))
                .thumb_symbol("●")
                .track_style(Style::new().fg(HUD_DIM))
                .thumb_style(Style::new().fg(HUD_GOLD)),
            scroll_area,
            &mut sb,
        );
    }
}

/// Decorative right-align of the last words. Comp / lean paints settled
/// think text; default still pours from the portrait edge.
pub(crate) fn speech_flow_allowed() -> bool {
    crate::drive::comp_mode::ambient_stage_sim_allowed()
}

/// Comp / lean skip the split; default still hangs the tail at the portrait.
pub(crate) fn maybe_speech_flow_split(text: &str, max_fresh: usize) -> (&str, &str) {
    if speech_flow_allowed() {
        let (settled, fresh) = speech_flow_split(text, max_fresh);
        if reasoning_flow_suffix_fits(settled, fresh, max_fresh) {
            (settled, fresh)
        } else {
            (text, "")
        }
    } else {
        (text, "")
    }
}

/// Split revealed reasoning into (settled, fresh) for the speech-flow render:
/// `fresh` is the trailing whole-word run (at most `max_fresh` chars) still
/// "in flight" at the portrait edge; `settled` is everything already merged
/// into the wrapped paragraph. The very start of a stream is entirely fresh —
/// the first words appear at the portrait before any paragraph exists. A
/// whitespace-free window (one long token) splits mid-token rather than
/// holding the whole tail hostage.
pub(crate) fn speech_flow_split(text: &str, max_fresh: usize) -> (&str, &str) {
    if text.is_empty() {
        return ("", "");
    }
    let mut window_start = text.len();
    for (count, (idx, _)) in text.char_indices().rev().enumerate() {
        window_start = idx;
        if count + 1 >= max_fresh {
            break;
        }
    }
    if window_start == 0 {
        return ("", text.trim_end());
    }
    let window = &text[window_start..];
    // Fresh renders in a ONE-row right-aligned strip, so it must never carry a
    // newline: prefer the tail after the window's last explicit line break.
    let fresh_start = if let Some(nl) = window.rfind('\n') {
        window[nl..]
            .char_indices()
            .find(|(_, c)| !c.is_whitespace())
            .map(|(i, _)| window_start + nl + i)
            .unwrap_or(text.len())
    } else {
        match window.find(char::is_whitespace) {
            Some(ws) => window[ws..]
                .char_indices()
                .find(|(_, c)| !c.is_whitespace())
                .map(|(i, _)| window_start + ws + i)
                .unwrap_or(text.len()),
            None => window_start,
        }
    };
    (&text[..fresh_start], text[fresh_start..].trim_end())
}

/// Treebeard lane strip for the agent bay header.
fn treebeard_header_strip_label() -> String {
    treebeard_strip_label(
        crate::agent::harness::last_root_hiq(),
        crate::agent::harness::session_stats(),
    )
}

/// Pure Treebeard strip: last-turn root offload when known, else the session
/// handle pulse.
pub(crate) fn treebeard_strip_label(
    hiq: Option<crate::agent::harness::LastRootHiq>,
    stats: crate::agent::harness::HandleStoreStats,
) -> String {
    if let Some(hiq) = hiq {
        format!(
            "treebeard · offload {:.0}% · hiq {:.2}",
            hiq.offload_ratio * 100.0,
            hiq.hiq_priority
        )
    } else if stats.entries > 0 || stats.puts > 0 {
        let kb = stats.total_bytes / 1024;
        format!(
            "treebeard · Hi/Q · hnd {} / {}k",
            stats.entries,
            kb.max(if stats.total_bytes > 0 { 1 } else { 0 })
        )
    } else {
        "treebeard · Hi/Q".into()
    }
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/app/draw__agent_panel_view__tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../tests/cockpit/app/draw__agent_panel_view__reasoning_rows_tests.rs"]
mod reasoning_rows_tests;
