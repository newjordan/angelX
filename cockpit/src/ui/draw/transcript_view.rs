//! Transcript work-surface renderer.
//!
//! This view owns viewport windowing, per-block roll-in, the live Tool Strip,
//! and incremental wrapped-height caching. Root layout remains in the parent
//! draw compositor.

use super::*;

pub(crate) fn transcript_text_and_rail(body: Rect) -> (Rect, Option<Rect>) {
    if body.width < 2 || body.height == 0 {
        return (body, None);
    }
    let text_width = body.width.saturating_sub(1);
    let text = Rect {
        width: text_width,
        ..body
    };
    let rail = Rect {
        x: text.x.saturating_add(text.width),
        width: 1,
        ..body
    };
    (text, Some(rail))
}

pub(crate) fn tool_strip_height(app: &App, inner_height: u16) -> u16 {
    let glass = crate::ui::glass::active();
    let strip_on = app.thinking.is_some()
        && app.transcript_mode == crate::app::TranscriptMode::Conversation
        && !app.tool_strip.is_empty();
    if inner_height == 0 {
        return 0;
    }
    if strip_on {
        let ledger = (app.tool_strip.ledger_height() as u16).min(inner_height / 2);
        // In Glass mode, `LoopBloom` renders directly along the composer top hairline
        // rather than consuming a blank text row below the docked tool action tab.
        let base: u16 = if glass { 1 } else { 2 };
        (base + u16::from(app.tool_strip.note().is_some()) + ledger).min(inner_height)
    } else if glass
        && app.transcript_mode == crate::app::TranscriptMode::Conversation
        && app.tool_strip.has_completed_pill()
    {
        let ledger = (app.tool_strip.completed_ledger_height() as u16).min(inner_height / 2);
        (1 + ledger).min(inner_height)
    } else {
        u16::from(app.transcript_mode == crate::app::TranscriptMode::Conversation)
    }
}

/// Compute the tool-strip target rect. In Glass mode, anchor the bottom row flush
/// onto `area.bottom() - 1` (directly adjoining the chat box top border `composer.y`)
/// while keeping 1 clean breathing row between transcript body and the tab/drawer.
fn tool_strip_rect(area: Rect, inner: Rect, strip_h: u16) -> Rect {
    if crate::ui::glass::active() {
        let y = area.bottom().saturating_sub(strip_h).max(inner.y);
        let height = area.bottom().saturating_sub(y);
        Rect {
            x: inner.x,
            y,
            width: inner.width,
            height,
        }
    } else {
        Rect {
            y: inner.y + inner.height.saturating_sub(strip_h),
            height: strip_h,
            ..inner
        }
    }
}

fn transcript_block(app: &App) -> Block<'static> {
    if crate::ui::glass::active() {
        // In Optical Glass mode, the transcript floats cleanly on the obsidian slab
        // with zero outer perimeter cage (eliminating double borders under the top bar
        // and beside the single center vertical divider) while keeping inner geometry
        // identical to `mouse::inner_border(area)` for exact copy-selection alignment.
        return Block::default()
            .borders(Borders::NONE)
            .padding(ratatui::widgets::Padding::uniform(1))
            .style(panel_style());
    }
    let block = hud_block(crate::ui::views::status_view::agent_shell_title());
    if app
        .module_host
        .focused()
        .is_some_and(|module| module.as_str() == "core")
    {
        block.border_style(HUD_BLUE_BORDER_STYLE)
    } else {
        block
    }
}

pub(crate) fn render_transcript(frame: &mut Frame, app: &mut App, area: Rect) {
    crate::ui::angelface::note_region(crate::ui::angelface::Region::Transcript, area);
    app.transcript_links.clear();
    if area.width == 0 || area.height == 0 {
        return;
    }
    if app.messages.is_empty() && app.partial.is_empty() {
        app.scroll = 0;
        app.transcript_last_bottom = 0;
        app.transcript_anchor_w = 0;
        app.transcript_rolling = false;
        let block = transcript_block(app);
        let inner = block.inner(area);
        frame.render_widget(Paragraph::new("").style(panel_style()).block(block), area);
        let strip_h = tool_strip_height(app, inner.height);
        let (body, _) = transcript_text_and_rail(Rect {
            height: inner.height.saturating_sub(strip_h),
            ..inner
        });
        let intro_area =
            crate::app::startup_intro::intro_band(body.inner(ratatui::layout::Margin::new(1, 0)));
        let geometry = app.viewer.dot_geometry(intro_area);
        app.startup_intro
            .render(frame, intro_area, geometry, app.visual_motion);
        if strip_h > 0 {
            place_tool_strip(frame, app, tool_strip_rect(area, inner, strip_h));
        }
        return;
    }
    let block = transcript_block(app);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let thinking = app.thinking.is_some();
    let strip_h = tool_strip_height(app, inner.height);
    let full_body = Rect {
        height: inner.height - strip_h,
        ..inner
    };
    let (body, scroll_rail) = transcript_text_and_rail(full_body);
    if body.width == 0 || body.height == 0 {
        app.transcript_rolling = false;
        if strip_h > 0 {
            place_tool_strip(frame, app, tool_strip_rect(area, inner, strip_h));
        }
        return;
    }
    let inner_w = body.width as usize;
    let inner_h = body.height;

    let old_width = app.transcript_heights_w;
    let reader_anchor = (app.scroll > 0).then(|| {
        let top = app.transcript_last_bottom.saturating_sub(app.scroll);
        let (message, intra, _) = transcript_window(
            &app.transcript_height_prefix,
            u32::from(top),
            1,
            app.messages.len(),
        );
        (message, intra as u32)
    });
    let hist_total = sync_transcript_heights(app, inner_w);
    let selected = app
        .selection
        .as_ref()
        .is_some_and(|selection| selection.pane == mouse::PaneId::Transcript);
    if selected && let Some(painted) = &app.transcript_layouts.painted {
        transcript::oversized::paint(painted, frame.buffer_mut(), body);
        if app.transcript_link_snapshot.0 == body {
            app.transcript_links
                .clone_from(&app.transcript_link_snapshot.1);
        }
        app.transcript_rolling = false;
        if strip_h > 0 {
            place_tool_strip(frame, app, tool_strip_rect(area, inner, strip_h));
        }
        return;
    }
    let oversized_partial =
        thinking && transcript::oversized_partial_window(&app.partial).is_some();
    let partial_h = if oversized_partial {
        app.transcript_layouts
            .partial_height(&app.partial, inner_w, app.scroll == 0)
    } else {
        app.transcript_layouts.clear_partial();
        transcript::partial_height_cached(
            &mut app.partial_height_cache,
            &app.partial,
            thinking,
            inner_w,
        )
    } as u32;
    let total = (hist_total + partial_h).min(u16::MAX as u32) as u16;

    let bottom = total.saturating_sub(inner_h);
    if old_width != 0
        && old_width != app.transcript_heights_w
        && let Some((message, intra)) = reader_anchor
    {
        let height = app
            .transcript_heights
            .get(message)
            .copied()
            .map(u32::from)
            .unwrap_or(partial_h);
        let top = app
            .transcript_height_prefix
            .get(message)
            .copied()
            .unwrap_or(hist_total)
            .saturating_add(intra.min(height.saturating_sub(1)));
        app.scroll = bottom.saturating_sub(top.min(u32::from(u16::MAX)) as u16);
    } else if app.scroll > 0 && app.transcript_anchor_w == body.width {
        let previous_top = app
            .transcript_last_bottom
            .saturating_sub(app.scroll.min(app.transcript_last_bottom));
        app.scroll = bottom.saturating_sub(previous_top);
    }
    app.scroll = app.scroll.min(bottom);
    app.transcript_last_bottom = bottom;
    app.transcript_anchor_w = body.width;
    let y = bottom - app.scroll;

    let (first, intra, end) = transcript_window(
        &app.transcript_height_prefix,
        y as u32,
        inner_h as u32,
        app.transcript_heights.len().min(app.messages.len()),
    );
    let at_bottom = end == app.messages.len();

    let now = app.started.elapsed().as_secs_f32();
    sync_transcript_spawns(app, now);
    let rolling = at_bottom
        && app.scroll == 0
        && app.partial.is_empty()
        && matches!(app.visual_motion, MotionMode::Full)
        && transcript_roll_in_allowed()
        && app.transcript_spawns[first..end]
            .iter()
            .any(|&spawn| now - spawn < ROLL_IN_SECS);
    app.transcript_rolling = rolling;

    let hidden_history = oversized_partial && app.scroll == 0 && at_bottom;
    if !hidden_history {
        let mut link_y = i32::from(body.y) - intra as i32;
        for index in first..end {
            let height = i32::from(app.transcript_heights[index]);
            let top = link_y.max(i32::from(body.y));
            let bottom = (link_y + height).min(i32::from(body.bottom()));
            if bottom > top && !transcript::oversized::needs_worker(&app.messages[index]) {
                crate::ui::transcript_links::record(
                    &mut app.transcript_links,
                    &app.messages[index],
                    inner_w,
                    Rect::new(body.x, top as u16, body.width, (bottom - top) as u16),
                    (top - link_y) as u16,
                );
            }
            link_y += height;
        }
        if at_bottom && !app.partial.is_empty() {
            let height = partial_h.min(i32::MAX as u32) as i32;
            let top = link_y.max(i32::from(body.y));
            let bottom = (link_y + height).min(i32::from(body.bottom()));
            if bottom > top {
                crate::ui::transcript_links::record_partial(
                    &mut app.transcript_links,
                    &app.partial,
                    inner_w,
                    Rect::new(body.x, top as u16, body.width, (bottom - top) as u16),
                    (top - link_y) as u16,
                );
            }
        }
    }

    if rolling
        || (oversized_partial && app.scroll > 0 && at_bottom)
        || (!(oversized_partial && app.scroll == 0 && at_bottom)
            && app.messages[first..end]
                .iter()
                .any(transcript::oversized::needs_worker))
    {
        render_rolling_blocks(frame, app, body, first, end, intra, now, thinking);
    } else {
        let mut md_renders: Vec<transcript::MdRender> = Vec::new();
        let pinned_partial_window = (at_bottom && app.scroll == 0)
            .then(|| transcript::oversized_partial_window(&app.partial))
            .flatten();
        let lines = if let Some(partial) = pinned_partial_window {
            transcript::plain_partial_lines(partial)
        } else {
            transcript::lines(
                &app.messages[first..end],
                if at_bottom { &app.partial } else { "" },
                thinking && at_bottom,
                inner_w,
                &mut md_renders,
            )
        };
        let visible_intra = pinned_partial_window.map_or(intra as u16, |partial| {
            transcript::plain_partial_height(partial, inner_w).saturating_sub(inner_h)
        });

        let para = Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .style(panel_style());
        frame.render_widget(para.scroll((visible_intra, 0)), body);
    }
    if app.transcript_heights.len() < app.messages.len() {
        let status = app
            .transcript_layouts
            .failure()
            .unwrap_or("Preparing transcript layout…");
        frame.render_widget(
            Paragraph::new(status).style(Style::new().fg(HUD_DIM)),
            Rect {
                y: body.y + body.height - 1,
                height: 1,
                ..body
            },
        );
    }
    if !selected {
        app.transcript_layouts.painted =
            Some(transcript::oversized::snapshot(frame.buffer_mut(), body));
        app.transcript_link_snapshot = (body, app.transcript_links.clone());
    }
    if let Some(scroll_rail) = scroll_rail.filter(|_| total > inner_h) {
        let mut sb = ScrollbarState::new(bottom as usize + 1)
            .viewport_content_length(inner_h as usize)
            .position(y as usize);
        let thumb_style = if app.scroll > 0 {
            Style::new().fg(hud::HUD_GOLD).add_modifier(Modifier::BOLD)
        } else if thinking {
            PHOSPHOR_STYLE.add_modifier(Modifier::BOLD)
        } else {
            HUD_BLUE_BORDER_STYLE.add_modifier(Modifier::BOLD)
        };
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None)
                .track_symbol(Some("·"))
                .track_style(Style::new().fg(HUD_DIM))
                .thumb_symbol("●")
                .thumb_style(thumb_style),
            scroll_rail,
            &mut sb,
        );
    }
    if strip_h > 0 {
        place_tool_strip(frame, app, tool_strip_rect(area, inner, strip_h));
    }
}

pub(crate) fn transcript_roll_in_allowed() -> bool {
    crate::drive::comp_mode::ambient_stage_sim_allowed()
}

const ROLL_IN_SECS: f32 = 0.16;
const ROLL_STAGGER_SECS: f32 = 0.0;
const ROLL_DIM_UNTIL: f32 = 0.5;

fn sync_transcript_spawns(app: &mut App, now: f32) {
    if app.transcript_spawns.len() > app.messages.len() {
        app.transcript_spawns.clear();
    }
    let missing = app.messages.len() - app.transcript_spawns.len();
    if missing == 0 {
        return;
    }
    if app.transcript_spawns.is_empty() && missing > 3 {
        app.settle_transcript_spawns();
        return;
    }
    for burst_index in 0..missing {
        let index = app.transcript_spawns.len();
        let spawn = if matches!(app.messages[index].role, Role::User) {
            f32::NEG_INFINITY
        } else {
            now + burst_index as f32 * ROLL_STAGGER_SECS
        };
        app.transcript_spawns.push(spawn);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_rolling_blocks(
    frame: &mut Frame,
    app: &mut App,
    body: Rect,
    first: usize,
    end: usize,
    intra: usize,
    now: f32,
    thinking: bool,
) {
    let inner_w = body.width as usize;
    let body_top = i32::from(body.y);
    let body_bottom = body_top + i32::from(body.height);
    let mut cursor = body_top - intra as i32;
    for index in first..end {
        let height = i32::from(app.transcript_heights[index]);
        let final_top = cursor;
        cursor += height;
        if height == 0 {
            continue;
        }
        let age = now - app.transcript_spawns[index];
        let progress = if app.transcript_rolling {
            (age / ROLL_IN_SECS).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let draw_top = final_top.max(body_top);
        let draw_bottom = (final_top + height).min(body_bottom);
        if draw_bottom <= draw_top {
            continue;
        }
        let skip = (draw_top - final_top).max(0) as u16;
        let rect = Rect {
            x: body.x,
            y: draw_top as u16,
            width: body.width,
            height: (draw_bottom - draw_top) as u16,
        };
        if transcript::oversized::needs_worker(&app.messages[index]) {
            if let Some(buffer) = app.transcript_layouts.view(
                &app.messages[index],
                body.width,
                skip,
                rect.height,
                panel_style(),
            ) {
                transcript::oversized::paint(&buffer, frame.buffer_mut(), rect);
            } else {
                frame.render_widget(
                    Paragraph::new(
                        app.transcript_layouts
                            .failure()
                            .unwrap_or("Preparing message viewport…"),
                    )
                    .style(Style::new().fg(HUD_DIM)),
                    rect,
                );
            }
        } else {
            let mut md_render: Vec<transcript::MdRender> = Vec::new();
            let block_lines = transcript::lines(
                &app.messages[index..index + 1],
                "",
                false,
                inner_w,
                &mut md_render,
            );
            frame.render_widget(
                Paragraph::new(block_lines)
                    .wrap(Wrap { trim: false })
                    .style(panel_style())
                    .scroll((skip, 0)),
                rect,
            );
        }
        if progress < ROLL_DIM_UNTIL {
            frame
                .buffer_mut()
                .set_style(rect, Style::new().add_modifier(Modifier::DIM));
        }
    }
    if thinking && cursor < body_bottom {
        let draw_top = cursor.max(body_top);
        let rect = Rect {
            x: body.x,
            y: draw_top as u16,
            width: body.width,
            height: (body_bottom - draw_top) as u16,
        };
        if transcript::oversized_partial_window(&app.partial).is_some() {
            if app.scroll == 0 {
                let tail = transcript::oversized_partial_window(&app.partial).unwrap();
                let top =
                    transcript::plain_partial_height(tail, inner_w).saturating_sub(rect.height);
                frame.render_widget(
                    Paragraph::new(transcript::plain_partial_lines(tail))
                        .wrap(Wrap { trim: false })
                        .style(panel_style())
                        .scroll((top, 0)),
                    rect,
                );
            } else if let Some(buffer) = app.transcript_layouts.partial_view(
                body.width,
                (draw_top - cursor).max(0) as u16,
                rect.height,
                panel_style(),
            ) {
                transcript::oversized::paint(&buffer, frame.buffer_mut(), rect);
            } else {
                frame.render_widget(
                    Paragraph::new("Preparing streamed viewport…").style(Style::new().fg(HUD_DIM)),
                    rect,
                );
            }
        } else {
            let mut md_render: Vec<transcript::MdRender> = Vec::new();
            let partial_lines = transcript::lines(&[], &app.partial, true, inner_w, &mut md_render);
            frame.render_widget(
                Paragraph::new(partial_lines)
                    .wrap(Wrap { trim: false })
                    .style(panel_style()),
                rect,
            );
        }
    }
}

const STATUS_ROW_SPACES: &str = concat!(
    "                                ",
    "                                ",
    "                                ",
    "                                ",
    "                                ",
    "                                ",
    "                                ",
    "                                ",
);

fn push_space_pad(spans: &mut Vec<Span<'_>>, n: usize, style: Style) {
    let mut remaining = n;
    while remaining > 0 {
        let take = remaining.min(STATUS_ROW_SPACES.len());
        spans.push(Span::styled(&STATUS_ROW_SPACES[..take], style));
        remaining -= take;
    }
}

fn render_tool_strip(frame: &mut Frame, app: &App, area: Rect) {
    let _ = render_tool_strip_impl(frame, app, area, std::time::Instant::now());
}

#[derive(Default)]
struct ToolStripPlacement {
    rail: Option<(Rect, u8, u8, u8)>,
    pill: Option<Rect>,
    ledger: Option<Rect>,
}

fn place_tool_strip(frame: &mut Frame, app: &mut App, area: Rect) {
    if crate::ui::glass::active()
        && app.thinking.is_none()
        && app.tool_strip.has_completed_pill()
    {
        render_completed_tool_pill(frame, app, area);
        return;
    }
    let placed = render_tool_strip_impl(frame, app, area, std::time::Instant::now());
    if let Some((rail_rect, mode, intensity, progress)) = placed.rail {
        app.dotmax_rail_area = Some(rail_rect);
        app.dotmax_rail_mode = mode;
        app.dotmax_rail_intensity = intensity;
        app.dotmax_rail_progress = progress;
    }
    if crate::ui::glass::active() {
        if let Some(pill_rect) = placed.pill {
            let hit_w = pill_rect
                .width
                .saturating_add(2)
                .min(area.right().saturating_sub(pill_rect.x));
            app.tool_herald_area = Some(Rect {
                width: hit_w,
                ..pill_rect
            });
            app.tool_pill_area = Some(pill_rect);
            app.tool_pill_tone = toolstrip::ToolStrip::pill_tone(app.tool_strip.live_state());
            app.tool_pill_ledger_area = placed.ledger;
        }
        return;
    }
    let herald =
        (area.height >= 2 && app.tool_strip.count() > 0).then_some(Rect { height: 1, ..area });
    app.tool_herald_area = herald;
}

fn render_completed_tool_pill(frame: &mut Frame, app: &mut App, area: Rect) {
    if area.width < 6 || area.height == 0 {
        return;
    }
    let Some((headline, state, _count)) = app.tool_strip.completed_pill() else {
        return;
    };
    let (mark, mark_style) = match state {
        toolstrip::ToolState::Passed => (
            "\u{2713}",
            Style::new()
                .fg(hud::HUD_VERIFIED)
                .add_modifier(Modifier::BOLD),
        ),
        toolstrip::ToolState::Failed => (
            "\u{2717}",
            Style::new()
                .fg(hud::HUD_DANGER)
                .add_modifier(Modifier::BOLD),
        ),
        toolstrip::ToolState::Running => (
            "\u{25b8}",
            PHOSPHOR_STYLE.add_modifier(Modifier::BOLD),
        ),
        toolstrip::ToolState::NotStarted | toolstrip::ToolState::Inconclusive => (
            "\u{25cc}",
            Style::new()
                .fg(hud::HUD_GOLD)
                .add_modifier(Modifier::BOLD),
        ),
    };
    // Chevron signals upward expansion out of the chat-box-adjoining top-left dock tab.
    let chevron = if app.tool_strip.ledger_open() {
        "\u{25be}"
    } else {
        "\u{25b4}"
    };
    let max_body = usize::from(area.width).saturating_sub(9);
    let label: String = if headline.chars().count() > max_body && max_body > 1 {
        let mut s: String = headline.chars().take(max_body - 1).collect();
        s.push('\u{2026}');
        s
    } else {
        headline.to_string()
    };
    let tab_y = area.bottom().saturating_sub(1);
    let pill_text_w = (6 + label.chars().count()).min(usize::from(area.width)) as u16;
    let pill_rect = Rect {
        x: area.x,
        y: tab_y,
        width: pill_text_w,
        height: 1,
    };

    let ledger_budget = usize::from(area.height.saturating_sub(1));
    let drawer_w = area
        .width
        .min(72)
        .max(pill_text_w.saturating_add(6))
        .min(area.width);
    let ledger_inner_w = usize::from(drawer_w.saturating_sub(4)).max(12);
    let ledger_rows = app
        .tool_strip
        .completed_ledger_rows(ledger_inner_w, ledger_budget);
    let ledger_drawn = ledger_rows.len() as u16;

    // Expand UPWARD directly above the stationary docked tab at `tab_y`.
    let mut lines = Vec::with_capacity(usize::from(ledger_drawn) + 1);
    for row in ledger_rows {
        let mut spans = Vec::with_capacity(9);
        spans.push(Span::raw("  "));
        spans.push(Span::styled(row.branch, dim_panel_style()));
        if let Some(st) = row.state {
            spans.push(Span::styled(row.mark, ledger_mark_style(st)));
            spans.push(Span::styled(" ", dim_panel_style()));
            spans.push(Span::styled(row.call, panel_style()));
        } else {
            spans.push(Span::styled(row.call, dim_panel_style()));
        }
        spans.push(Span::styled(row.args, dim_panel_style()));
        push_space_pad(&mut spans, row.padding, dim_panel_style());
        if let Some(st) = row.state.filter(|_| !row.note.is_empty()) {
            spans.push(Span::styled(row.note, ledger_mark_style(st)));
        }
        spans.push(Span::styled(row.age, dim_panel_style()));
        lines.push(Line::from(spans));
    }

    let label_fg = match hud::visual_theme() {
        hud::VisualTheme::Matrix => ratatui::style::Color::Rgb(196, 240, 212),
        _ => ratatui::style::Color::Rgb(210, 226, 236),
    };
    let chev_fg = match hud::visual_theme() {
        hud::VisualTheme::Matrix => ratatui::style::Color::Rgb(92, 186, 132),
        _ => ratatui::style::Color::Rgb(124, 162, 184),
    };
    lines.push(Line::from(vec![
        Span::raw(" "),
        Span::styled(mark, mark_style),
        Span::raw(" "),
        Span::styled(label, Style::new().fg(label_fg)),
        Span::raw(" "),
        Span::styled(chevron, Style::new().fg(chev_fg)),
        Span::raw(" "),
    ]));

    let render_rect = Rect {
        x: area.x,
        y: tab_y.saturating_sub(ledger_drawn),
        width: area.width,
        height: ledger_drawn.saturating_add(1),
    };
    frame.render_widget(Paragraph::new(lines), render_rect);
    let hit_w = pill_text_w.saturating_add(2).min(area.width);
    app.tool_herald_area = Some(Rect {
        width: hit_w,
        ..pill_rect
    });
    app.tool_pill_area = Some(pill_rect);
    app.tool_pill_tone = toolstrip::ToolStrip::pill_tone(state);
    app.tool_pill_ledger_area = (ledger_drawn > 0).then_some(Rect {
        x: area.x,
        y: tab_y.saturating_sub(ledger_drawn),
        width: drawer_w,
        height: ledger_drawn,
    });
}

#[cfg_attr(not(test), allow(dead_code))]
fn render_tool_strip_at(frame: &mut Frame, app: &App, area: Rect, now: std::time::Instant) {
    let _ = render_tool_strip_impl(frame, app, area, now);
}

fn render_tool_strip_impl(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    now: std::time::Instant,
) -> ToolStripPlacement {
    if area.width == 0 || area.height == 0 {
        return ToolStripPlacement::default();
    }
    let w = area.width as usize;
    let paused = app.scroll > 0
        || app.selection.is_some()
        || app.composer_selection_range().is_some()
        || app.tool_strip.reading_paused();
    let child = app
        .thinking
        .as_ref()
        .filter(|_| app.tool_strip.has_running_calls())
        .and_then(|thinking| {
            crate::agent::harness::owned_child_snapshot(
                std::sync::Arc::as_ptr(&thinking.cancel) as usize
            )
        });
    let delegate = app
        .thinking
        .as_ref()
        .filter(|_| app.tool_strip.has_running_calls())
        .and_then(|thinking| {
            crate::agent::harness::owned_delegate_snapshot(
                std::sync::Arc::as_ptr(&thinking.cancel) as usize
            )
        });
    let stall = app.thinking.as_ref().and_then(|thinking| {
        if let Some(child) = &child {
            let quiet = toolstrip::child_quiet_secs(child);
            return (!child.setting_up && quiet >= 30).then(|| toolstrip::StallReadout {
                text: format!("· no CPU/output {quiet}s"),
                severity: toolstrip::StallSeverity::Warn,
            });
        }
        if let Some(delegate) = &delegate {
            let quiet = toolstrip::delegate_quiet_secs(delegate);
            return (quiet >= 30).then(|| toolstrip::StallReadout {
                text: format!("· no delegate progress {quiet}s"),
                severity: toolstrip::StallSeverity::Warn,
            });
        }
        toolstrip::effective_stall_readout(
            &app.tool_strip,
            thinking.last_stream_at.elapsed().as_secs(),
            toolstrip::configured_stall_pulse_secs(),
            thinking.idle_timeout_secs,
        )
    });
    let stall_severity = stall.as_ref().map(|readout| readout.severity);
    let status = child
        .as_ref()
        .map(|child| toolstrip::worker_status_row(child, app.tool_strip.current_herald(), w))
        .or_else(|| {
            delegate.as_ref().map(|delegate| {
                toolstrip::delegate_status_row(delegate, app.tool_strip.current_herald(), w)
            })
        })
        .or_else(|| toolstrip::status_row_parts_with_silence(&app.tool_strip, w, stall));
    let waiting_on_agents =
        child.is_none() && delegate.is_none() && app.tool_strip.is_waiting_on_agents();
    let state_style = match status.as_ref().map(|row| row.state) {
        Some(toolstrip::ToolState::Running) if waiting_on_agents => {
            Style::new().fg(hud::HUD_GOLD).add_modifier(Modifier::BOLD)
        }
        Some(toolstrip::ToolState::Running) => PHOSPHOR_STYLE.add_modifier(Modifier::BOLD),
        Some(toolstrip::ToolState::Passed) => Style::new()
            .fg(hud::HUD_VERIFIED)
            .add_modifier(Modifier::BOLD),
        Some(toolstrip::ToolState::Failed) => Style::new()
            .fg(hud::HUD_DANGER)
            .add_modifier(Modifier::BOLD),
        Some(toolstrip::ToolState::NotStarted) => {
            Style::new().fg(hud::HUD_GOLD).add_modifier(Modifier::BOLD)
        }
        Some(toolstrip::ToolState::Inconclusive) => Style::new().fg(hud::HUD_GOLD),
        None => dim_panel_style(),
    };
    let idle = app.thinking.is_none();
    let quiet = idle
        || (!app.tool_strip.is_empty() && app.tool_strip.bar_is_quiet(stall_severity.is_some()));
    let glass_rail = crate::ui::glass::active();
    if glass_rail {
        let tab_y = area.bottom().saturating_sub(1);
        let rail_placement = if quiet {
            if area.width >= 4 {
                let (mode, intensity) = if idle {
                    (0u8, 128u8)
                } else if stall_severity.is_some() {
                    (6u8, 216u8)
                } else {
                    (7u8, 168u8)
                };
                Some((Rect::new(area.x, tab_y, area.width, 1), mode, intensity, 0))
            } else {
                None
            }
        } else {
            app.tool_strip
                .ambient_row(0, now, app.visual_motion, paused);
            let burst_progress = app.momentum_burst_started.and_then(|started| {
                let secs = now.saturating_duration_since(started).as_secs_f32();
                (secs < 1.8).then_some((secs / 1.8).clamp(0.0, 1.0))
            });
            let (mode, intensity, progress, _tone) = toolstrip::glass_rail_spec(
                &app.tool_strip,
                stall_severity.is_some(),
                &app.momentum,
                burst_progress,
            );
            (w >= 4).then_some((
                Rect::new(area.x, tab_y, w as u16, 1),
                mode,
                (intensity * 255.0).round().clamp(0.0, 255.0) as u8,
                (progress * 255.0).round().clamp(0.0, 255.0) as u8,
            ))
        };
        if app.tool_strip.count() == 0 {
            return ToolStripPlacement {
                rail: rail_placement,
                pill: None,
                ledger: None,
            };
        }
        let Some(row) = status.as_ref() else {
            return ToolStripPlacement {
                rail: rail_placement,
                pill: None,
                ledger: None,
            };
        };

        // Compact docked live sci-fi tab seated directly adjoining the top-left of the chat box.
        let marker_len = row.left.chars().next().map(char::len_utf8).unwrap_or(0);
        let (marker, body) = row.left.split_at(marker_len);
        let mut lead = row.lead.saturating_sub(marker_len).min(body.len());
        while !body.is_char_boundary(lead) {
            lead -= 1;
        }
        let (verb, object) = body.split_at(lead);
        let verdict_style = if row.verifier {
            state_style
        } else {
            dim_panel_style()
        };
        let chevron = if app.tool_strip.ledger_open() {
            "\u{25be}"
        } else {
            "\u{25b4}"
        };
        let chev_fg = match hud::visual_theme() {
            hud::VisualTheme::Matrix => ratatui::style::Color::Rgb(92, 186, 132),
            _ => ratatui::style::Color::Rgb(124, 162, 184),
        };
        let right_text = row.right.trim();
        let stall_text = row.stall.as_ref().map(|s| s.text.as_str()).unwrap_or("");
        let suffix_len = (if right_text.is_empty() { 0 } else { 3 + right_text.chars().count() })
            + (if stall_text.is_empty() { 0 } else { 1 + stall_text.chars().count() });
        // Leave 2 cells for the 45° right shoulder plus leading/trailing spaces & chevron.
        let max_tab_chars = usize::from(area.width).saturating_sub(3).max(8);
        let max_left_chars = max_tab_chars
            .saturating_sub(4 + suffix_len)
            .min(50)
            .max(6);
        let verb_chars = verb.chars().count();
        let obj_budget = max_left_chars.saturating_sub(marker.chars().count() + verb_chars);
        let object_clipped: String = if object.chars().count() > obj_budget {
            if obj_budget > 1 {
                let mut s: String = object.chars().take(obj_budget - 1).collect();
                s.push('\u{2026}');
                s
            } else {
                String::new()
            }
        } else {
            object.to_string()
        };
        let mut tab_spans = Vec::with_capacity(9);
        tab_spans.push(Span::raw(" "));
        tab_spans.push(Span::styled(marker, state_style));
        tab_spans.push(Span::styled(verb, panel_style()));
        if !object_clipped.is_empty() {
            tab_spans.push(Span::styled(object_clipped.clone(), dim_panel_style()));
        }
        if !right_text.is_empty() {
            tab_spans.push(Span::styled(" · ", dim_panel_style()));
            tab_spans.push(Span::styled(right_text, verdict_style));
        }
        if let Some(stall) = row.stall.as_ref() {
            let style = stall_style(stall.severity);
            tab_spans.push(Span::styled(" ", style));
            tab_spans.push(Span::styled(stall.text.as_str(), style));
        }
        tab_spans.push(Span::raw(" "));
        tab_spans.push(Span::styled(chevron, Style::new().fg(chev_fg)));
        tab_spans.push(Span::raw(" "));
        let pill_text_w = tab_spans
            .iter()
            .map(|s| s.content.chars().count())
            .sum::<usize>()
            .min(usize::from(area.width)) as u16;
        let pill_rect = Rect {
            x: area.x,
            y: tab_y,
            width: pill_text_w,
            height: 1,
        };

        let note_row = area.height >= 2 && app.tool_strip.note().is_some();
        let ledger_budget = usize::from(area.height.saturating_sub(1 + u16::from(note_row)));
        let drawer_w = area
            .width
            .min(72)
            .max(pill_text_w.saturating_add(6))
            .min(area.width);
        let ledger_inner_w = usize::from(drawer_w.saturating_sub(4)).max(12);
        let ledger_rows = app.tool_strip.ledger_rows(ledger_inner_w, ledger_budget);

        // Expand UPWARD directly above the stationary docked tab at `tab_y`.
        let mut lines = Vec::with_capacity(ledger_rows.len() + usize::from(note_row) + 1);
        for lrow in ledger_rows {
            let mut spans = Vec::with_capacity(9);
            spans.push(Span::raw("  "));
            spans.push(Span::styled(lrow.branch, dim_panel_style()));
            if let Some(state) = lrow.state {
                spans.push(Span::styled(lrow.mark, ledger_mark_style(state)));
                spans.push(Span::styled(" ", dim_panel_style()));
                spans.push(Span::styled(lrow.call, panel_style()));
            } else {
                spans.push(Span::styled(lrow.call, dim_panel_style()));
            }
            spans.push(Span::styled(lrow.args, dim_panel_style()));
            push_space_pad(&mut spans, lrow.padding, dim_panel_style());
            if let Some(state) = lrow.state.filter(|_| !lrow.note.is_empty()) {
                spans.push(Span::styled(lrow.note, ledger_mark_style(state)));
            }
            spans.push(Span::styled(lrow.age, dim_panel_style()));
            lines.push(Line::from(spans));
        }
        if note_row {
            lines.push(Line::from(vec![
                Span::raw(" "),
                Span::styled(
                    app.tool_strip.rolling_note(
                        ledger_inner_w,
                        now,
                        matches!(app.visual_motion, MotionMode::Full),
                        paused,
                    ),
                    dim_panel_style(),
                ),
            ]));
        }
        let above_rows = lines.len() as u16;
        lines.push(Line::from(tab_spans));

        let render_rect = Rect {
            x: area.x,
            y: tab_y.saturating_sub(above_rows),
            width: area.width,
            height: above_rows.saturating_add(1),
        };
        frame.render_widget(Paragraph::new(lines), render_rect);
        return ToolStripPlacement {
            rail: rail_placement,
            pill: Some(pill_rect),
            ledger: (above_rows > 0).then_some(Rect {
                x: area.x,
                y: tab_y.saturating_sub(above_rows),
                width: drawer_w,
                height: above_rows,
            }),
        };
    }

    let mut lines = Vec::with_capacity(3);
    if area.height >= 2 {
        let status_line = status.as_ref().map_or_else(Line::default, |row| {
            let marker_len = row.left.chars().next().map(char::len_utf8).unwrap_or(0);
            let (marker, body) = row.left.split_at(marker_len);
            let mut lead = row.lead.saturating_sub(marker_len).min(body.len());
            while !body.is_char_boundary(lead) {
                lead -= 1;
            }
            let (verb, object) = body.split_at(lead);
            let verdict_style = if row.verifier {
                state_style
            } else {
                dim_panel_style()
            };
            let mut spans = Vec::with_capacity(7);
            spans.push(Span::styled(marker, state_style));
            spans.push(Span::styled(verb, panel_style()));
            spans.push(Span::styled(object, dim_panel_style()));
            let show_disclosure =
                app.tool_strip.count() > 0 && row.stall.is_none() && row.padding >= 2;
            let pad = if show_disclosure {
                row.padding.saturating_sub(2)
            } else {
                row.padding
            };
            push_space_pad(&mut spans, pad, dim_panel_style());
            if show_disclosure {
                let chevron = if app.tool_strip.ledger_open() {
                    "▾ "
                } else {
                    "▸ "
                };
                spans.push(Span::styled(chevron, dim_panel_style()));
            }
            if !row.right.is_empty() {
                spans.push(Span::styled(row.right.as_str(), verdict_style));
            }
            if let Some(stall) = row.stall.as_ref() {
                let style = stall_style(stall.severity);
                spans.push(Span::styled(" ", style));
                spans.push(Span::styled(stall.text.as_str(), style));
            }
            Line::from(spans)
        });
        lines.push(status_line);
    }
    let note_row = area.height >= 3 && app.tool_strip.note().is_some();
    let ledger_budget = (area.height as usize).saturating_sub(2 + usize::from(note_row));
    for row in app.tool_strip.ledger_rows(w, ledger_budget) {
        let mut spans = Vec::with_capacity(7);
        spans.push(Span::styled(row.branch, dim_panel_style()));
        if let Some(state) = row.state {
            spans.push(Span::styled(row.mark, ledger_mark_style(state)));
            spans.push(Span::styled(" ", dim_panel_style()));
            spans.push(Span::styled(row.call, panel_style()));
        } else {
            spans.push(Span::styled(row.call, dim_panel_style()));
        }
        spans.push(Span::styled(row.args, dim_panel_style()));
        push_space_pad(&mut spans, row.padding, dim_panel_style());
        if let Some(state) = row.state.filter(|_| !row.note.is_empty()) {
            spans.push(Span::styled(row.note, ledger_mark_style(state)));
        }
        spans.push(Span::styled(row.age, dim_panel_style()));
        lines.push(Line::from(spans));
    }
    if note_row {
        lines.push(Line::from(Span::styled(
            app.tool_strip.rolling_note(
                w,
                now,
                matches!(app.visual_motion, MotionMode::Full),
                paused,
            ),
            dim_panel_style(),
        )));
    }
    let reduced = !matches!(app.visual_motion, MotionMode::Full);
    let time = if matches!(app.visual_motion, MotionMode::Off) {
        0.0
    } else {
        app.tool_strip
            .warp_time_at(now, reduced, paused || stall_severity.is_some())
    };
    let bar_style = match stall_severity {
        Some(toolstrip::StallSeverity::Watchdog) => {
            Style::new().fg(hud::HUD_DANGER).add_modifier(Modifier::DIM)
        }
        Some(toolstrip::StallSeverity::Warn) => dim_panel_style(),
        None => match status.as_ref().map(|row| row.state) {
            Some(toolstrip::ToolState::Failed) => Style::new().fg(hud::HUD_DANGER),
            Some(toolstrip::ToolState::Passed) => Style::new().fg(hud::HUD_VERIFIED),
            Some(toolstrip::ToolState::NotStarted) => Style::new().fg(hud::HUD_GOLD),
            Some(toolstrip::ToolState::Inconclusive) => Style::new().fg(hud::HUD_GOLD),
            Some(toolstrip::ToolState::Running) if waiting_on_agents => {
                Style::new().fg(hud::HUD_GOLD)
            }
            Some(toolstrip::ToolState::Running) | None => PHOSPHOR_STYLE,
        },
    };
    let _ = area.y.saturating_add(lines.len() as u16);
    if quiet {
        let marker = if idle {
            String::new()
        } else if stall_severity.is_some() {
            "! ".chars().take(w).collect()
        } else {
            let mut marker = toolstrip::bar_row_with_silence(&app.tool_strip, 1, 0.0, false);
            if w > 1 {
                marker.push(' ');
            }
            marker
        };
        let row = app.tool_strip.ambient_row(
            w.saturating_sub(marker.chars().count()),
            now,
            app.visual_motion,
            paused,
        );
        lines.push(Line::from(vec![
            Span::styled(marker, bar_style),
            Span::styled(
                row.to_string(),
                Style::new().fg(ratatui::style::Color::Rgb(58, 85, 94)),
            ),
        ]));
    } else {
        app.tool_strip
            .ambient_row(0, now, app.visual_motion, paused);
        let burst_progress = app.momentum_burst_started.and_then(|started| {
            let secs = now.saturating_duration_since(started).as_secs_f32();
            (secs < 1.8).then_some((secs / 1.8).clamp(0.0, 1.0))
        });
        let badge = app.momentum.hud_tag();
        let badge_w = if !badge.is_empty() && w >= badge.chars().count() + 10 {
            badge.chars().count() + 2
        } else {
            0
        };
        let bar_w = w.saturating_sub(badge_w);
        let (bar_text, tone) = toolstrip::bar_row_with_momentum(
            &app.tool_strip,
            bar_w,
            time,
            stall_severity.is_some(),
            &app.momentum,
            burst_progress,
        );
        let active_bar_style = match tone {
            toolstrip::BarTone::Breakthrough => Style::new()
                .fg(hud::HUD_VERIFIED)
                .add_modifier(Modifier::BOLD),
            toolstrip::BarTone::Heat => Style::new()
                .fg(hud::HUD_DANGER)
                .add_modifier(Modifier::BOLD),
            toolstrip::BarTone::Momentum(tier) => match tier {
                crate::agent::harness::MomentumTier::Overdrive => Style::new()
                    .fg(hud::HUD_GOLD)
                    .add_modifier(Modifier::BOLD),
                crate::agent::harness::MomentumTier::OnFire => Style::new().fg(hud::HUD_GOLD),
                crate::agent::harness::MomentumTier::LockedIn => Style::new().fg(hud::HUD_BLUE),
                _ => bar_style,
            },
            toolstrip::BarTone::Thinking => PHOSPHOR_STYLE,
            toolstrip::BarTone::Default => bar_style,
        };
        if badge_w > 0 {
            let badge_style = match tone {
                toolstrip::BarTone::Breakthrough => Style::new()
                    .fg(hud::HUD_VERIFIED)
                    .add_modifier(Modifier::BOLD),
                toolstrip::BarTone::Heat => Style::new()
                    .fg(hud::HUD_DANGER)
                    .add_modifier(Modifier::BOLD),
                toolstrip::BarTone::Momentum(crate::agent::harness::MomentumTier::Overdrive)
                | toolstrip::BarTone::Momentum(crate::agent::harness::MomentumTier::OnFire) => {
                    Style::new().fg(hud::HUD_GOLD).add_modifier(Modifier::BOLD)
                }
                _ => Style::new().fg(hud::HUD_PHOSPHOR),
            };
            lines.push(Line::from(vec![
                Span::styled(bar_text, active_bar_style),
                Span::styled("  ", dim_panel_style()),
                Span::styled(badge, badge_style),
            ]));
        } else {
            lines.push(Line::from(Span::styled(bar_text, active_bar_style)));
        }
    }
    frame.render_widget(Paragraph::new(lines), area);
    ToolStripPlacement::default()
}

#[cfg(test)]
fn strip_note_row_text(note: &str, count: usize, prefixes: &[String]) -> String {
    toolstrip::note_row_text(note, count, prefixes)
}

fn ledger_mark_style(state: toolstrip::ToolState) -> Style {
    match state {
        toolstrip::ToolState::Running => PHOSPHOR_STYLE,
        toolstrip::ToolState::Passed => Style::new().fg(hud::HUD_VERIFIED),
        toolstrip::ToolState::Failed => Style::new().fg(hud::HUD_DANGER),
        toolstrip::ToolState::NotStarted | toolstrip::ToolState::Inconclusive => {
            Style::new().fg(hud::HUD_GOLD)
        }
    }
}

fn stall_style(severity: toolstrip::StallSeverity) -> Style {
    match severity {
        toolstrip::StallSeverity::Warn => Style::new().fg(hud::HUD_GOLD),
        toolstrip::StallSeverity::Watchdog => Style::new()
            .fg(hud::HUD_DANGER)
            .add_modifier(Modifier::BOLD),
    }
}

pub(crate) fn sync_transcript_heights(app: &mut App, inner_w: usize) -> u32 {
    let mut started = None;
    sync_transcript_heights_budgeted(app, inner_w, 64, || {
        started.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(2)
    })
}

fn sync_transcript_heights_budgeted(
    app: &mut App,
    inner_w: usize,
    max_messages: usize,
    mut should_yield: impl FnMut() -> bool,
) -> u32 {
    let w = inner_w as u16;
    app.transcript_layouts.poll(&app.messages);
    if app.transcript_heights.len() > app.messages.len() {
        app.invalidate_transcript_layout();
    }
    repair_transcript_prefix(&app.transcript_heights, &mut app.transcript_height_prefix);
    if app.transcript_heights.is_empty() {
        app.transcript_heights_w = w;
        app.pending_transcript_reflow = None;
    }
    let published_width = usize::from(app.transcript_heights_w);
    extend_transcript_heights(
        &app.messages,
        published_width,
        &mut app.transcript_heights,
        &mut app.transcript_height_prefix,
        &mut app.transcript_layouts,
        max_messages,
        &mut should_yield,
    );
    if app.transcript_heights_w == w {
        app.pending_transcript_reflow = None;
    } else {
        if app
            .pending_transcript_reflow
            .as_ref()
            .is_some_and(|work| work.width != w)
        {
            app.pending_transcript_reflow = None;
        }
        if app.last_resize_at.elapsed() >= RESIZE_SETTLE {
            let work = app
                .pending_transcript_reflow
                .get_or_insert_with(|| transcript::reflow::PendingReflow::new(w));
            work.advance(
                &app.messages,
                max_messages,
                &mut should_yield,
                |message, width| app.transcript_layouts.height(message, width),
            );
            let selected = app
                .selection
                .as_ref()
                .is_some_and(|selection| selection.pane == mouse::PaneId::Transcript);
            if work.ready(app.messages.len()) && !selected {
                let work = app.pending_transcript_reflow.take().unwrap();
                app.transcript_heights = work.heights;
                app.transcript_height_prefix = work.prefix;
                app.transcript_heights_w = work.width;
            }
        }
    }
    app.transcript_height_prefix.last().copied().unwrap_or(0)
}

fn extend_transcript_heights(
    messages: &[Message],
    inner_w: usize,
    heights: &mut Vec<u16>,
    prefix: &mut Vec<u32>,
    layouts: &mut transcript::oversized::Layouts,
    max_messages: usize,
    mut should_yield: impl FnMut() -> bool,
) {
    for message in messages.iter().skip(heights.len()).take(max_messages) {
        if should_yield() {
            break;
        }
        let Some(height) = layouts.height(message, inner_w) else {
            break;
        };
        heights.push(height);
        let total = prefix.last().copied().unwrap_or(0);
        prefix.push(total.saturating_add(u32::from(height)));
    }
}

fn repair_transcript_prefix(heights: &[u16], prefix: &mut Vec<u32>) {
    if prefix.len() == heights.len().saturating_add(1) && prefix.first() == Some(&0) {
        return;
    }
    prefix.clear();
    prefix.push(0);
    for &height in heights {
        let total = prefix.last().copied().unwrap_or(0);
        prefix.push(total.saturating_add(u32::from(height)));
    }
}

fn transcript_window(
    prefix: &[u32],
    y: u32,
    viewport_height: u32,
    message_len: usize,
) -> (usize, usize, usize) {
    if prefix.is_empty() || message_len == 0 {
        return (0, 0, 0);
    }
    let first = prefix
        .partition_point(|&offset| offset <= y)
        .saturating_sub(1)
        .min(message_len);
    let first_offset = prefix.get(first).copied().unwrap_or(y);
    let intra = y.saturating_sub(first_offset) as usize;
    let end_offset = y.saturating_add(viewport_height);
    let end = prefix
        .partition_point(|&offset| offset < end_offset)
        .min(message_len)
        .max(first);
    (first, intra, end)
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/app/draw__transcript_view__tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../tests/cockpit/app/draw__transcript_view__reflow_tests.rs"]
mod reflow_tests;

#[cfg(test)]
#[path = "../../../../tests/cockpit/app/draw__transcript_view__async_tests.rs"]
mod async_tests;
