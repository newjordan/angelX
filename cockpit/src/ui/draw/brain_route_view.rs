//! Concept I2 Unified Model / Intelligence / Formation Frosted Dark-Glass Popover.
//!
//! Expands directly beneath the single top `[ ◈ <Model> ▾ ]` button with:
//! - **MODEL** primary selection list (with `▸` cursor + subtle cyan highlight + amber `●` active dot)
//! - **INTELLIGENCE** inline subcategory (`Low · Med · High · Max` / provider effort pills with warm gold `✦`)
//! - **FORMATION** inline subcategory (`Solo · Council · Swarm` pills with cool cyan `✦` + roster link)
//! - Full keyboard (`↑↓ select · ←→ tune · Enter apply · Esc close`) & mouse click-hit parity.

use super::*;
use crate::agent::formations::FormationId;
use crate::ui::agent_panel::controls::{AgentMenuAction, AgentMenuKind, AgentMenuSection};
use crate::ui::hud::{HUD_GOLD, HUD_TEXT};
use ratatui::style::Color;
use ratatui::widgets::BorderType;

const PILL_GOLD_BG: Color = Color::Rgb(44, 34, 16);
const PILL_CYAN_BG: Color = Color::Rgb(14, 44, 58);
const SECTION_LABEL_FG: Color = Color::Rgb(120, 144, 164);

/// Compact transport/host tag shown ONLY when it genuinely disambiguates a route
/// beyond `choice.model` itself — never repeats the model name or its prefix.
fn distinct_route_tag(choice: &crate::agent::club::RouteChoice) -> Option<String> {
    if choice.driver == "openai" {
        return Some("ChatGPT".to_string());
    }
    if choice.driver == "daybreak" {
        return Some("Daybreak".to_string());
    }
    if choice.agent == "agy" {
        return Some("agy".to_string());
    }
    if choice.agent == "local" {
        if choice.driver == "local" || choice.driver.eq_ignore_ascii_case(&choice.model) {
            return Some("local".to_string());
        }
        return Some(format!("local/{}", choice.driver));
    }
    let conn = crate::ui::agent_panel::controls::connection_label(choice);
    let conn_l = conn.trim().to_ascii_lowercase();
    let model_l = choice.model.trim().to_ascii_lowercase();
    if conn_l.is_empty()
        || conn_l == model_l
        || model_l.starts_with(&conn_l)
        || conn_l.starts_with(&model_l)
    {
        return None;
    }
    Some(conn)
}

fn format_effort_pill_label(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "none" | "off" => "Off".to_string(),
        "minimal" | "min" => "Min".to_string(),
        "low" => "Low".to_string(),
        "medium" | "med" => "Med".to_string(),
        "high" => "High".to_string(),
        "xhigh" | "extra_high" | "extra-high" => "XHigh".to_string(),
        "max" => "Max".to_string(),
        "ultra" => "Ultra".to_string(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => "Auto".to_string(),
            }
        }
    }
}

pub(super) fn render_agent_control_menu(frame: &mut Frame, app: &mut App) {
    app.agent_menu_hits.clear();
    app.agent_menu_area = None;
    app.agent_menu_geom = crate::ui::behavior_state::MenuGeometry::default();
    let Some(menu) = app.agent_menu else {
        return;
    };
    if app.flight_owner().is_agent_busy() {
        app.agent_menu = None;
        app.agent_menu_search = None;
        return;
    }
    let root = frame.area();
    if root.width < 18 || root.height < 11 {
        app.agent_menu = None;
        app.agent_menu_search = None;
        return;
    }

    let route_choices = app.bag.route_choices();
    let context_used = app
        .tools
        .gauge
        .used_tokens
        .load(std::sync::atomic::Ordering::Relaxed);
    let thinking_route_index = menu.route_target.and_then(|target| {
        route_choices
            .iter()
            .position(|choice| choice.agent_index == target.0 && choice.slot_index == target.1)
    });
    let query = app.agent_menu_search.as_deref().unwrap_or_default();
    let matching_indices = app.agent_menu_indices(menu, false);
    if query.is_empty()
        && match menu.kind {
            AgentMenuKind::Model => route_choices.is_empty(),
            AgentMenuKind::Thinking => thinking_route_index
                .and_then(|i| route_choices.get(i))
                .is_none_or(|c| c.reasoning_levels.is_empty()),
        }
    {
        app.agent_menu = None;
        app.agent_menu_search = None;
        return;
    }

    let no_matches = matching_indices.is_empty();
    let count = matching_indices.len().max(1);
    let glass_active = crate::ui::glass::active();
    let accent_fg = crate::ui::hud::theme_accent_fg();
    let row_selected_bg = crate::ui::hud::pick_bg();
    let pill_idle_bg = crate::ui::hud::pill_idle_bg();
    let hairline_fg = crate::ui::hud::popover_hairline_fg();
    let border_fg = crate::ui::hud::popover_border_fg();
    let bg = if glass_active {
        Color::Reset
    } else {
        crate::ui::hud::modal_bg()
    };

    // Reserve rows for:
    // - MODEL header (1) + list (visible)
    // - Divider (1) + INTELLIGENCE header (1) + pills (1)
    // - Divider (1) + FORMATION header (1) + pills (1)
    // - Optional details / confirmation (0..3)
    // - Divider (1) + Footer hint (1)
    // - Top/Bottom border (2)
    let details_rows = if app.agent_menu_details { 2u16 } else { 0 };
    let confirm_rows = u16::from(menu.confirm_target.is_some());
    let static_rows = 1 + 3 + 3 + details_rows + confirm_rows + 2 + 2;
    // Show ALL models that fit cleanly in the window (no artificial 8-row cap!)
    // so every provider in the user's fleet (openai, daybreak, sota, agy, etc.) is visible.
    // Reserve clean clearance above the bottom composer rail in Glass mode so Concept D's
    // FORMATION pills & parallel down-right 3-wire spine buses sit completely above the chat box
    // (while still showing 20+ models + sleek scroll rail!).
    let bottom_guard = if glass_active && root.height >= 28 {
        6
    } else if glass_active && root.height >= 24 {
        3
    } else {
        2
    };
    let max_list_rows = root
        .height
        .saturating_sub(static_rows + bottom_guard)
        .max(1) as usize;
    let visible = count.min(max_list_rows);

    let selected_index = matching_indices
        .iter()
        .copied()
        .find(|index| *index == menu.selected)
        .or_else(|| matching_indices.first().copied());
    let selected_position = selected_index
        .and_then(|selected| matching_indices.iter().position(|index| *index == selected))
        .unwrap_or(0);
    let start = selected_position
        .saturating_sub(visible / 2)
        .min(count.saturating_sub(visible));

    let max_row_width = if menu.kind == AgentMenuKind::Model && !no_matches {
        matching_indices
            .iter()
            .filter_map(|&idx| route_choices.get(idx))
            .map(|choice| {
                let model_w = unicode_width::UnicodeWidthStr::width(choice.model.as_str());
                let conn_w = distinct_route_tag(choice)
                    .map(|c| unicode_width::UnicodeWidthStr::width(c.as_str()).min(18) + 2)
                    .unwrap_or(0);
                // border(2) + padding(2) + prefix(2) + model + gap(2) + conn + mark(1) + rail(2)
                (model_w + conn_w + 11) as u16
            })
            .max()
            .unwrap_or(48)
            .clamp(46, 74)
    } else {
        48u16
    };
    let desired_width = if app.agent_menu_details {
        96u16
    } else {
        max_row_width
    }
    .min(root.width.saturating_sub(2))
    .max(32.min(root.width.saturating_sub(2)));
    let desired_height = visible as u16 + static_rows;
    let header_bottom = app
        .panel_frames
        .get(panels::PanelKind::Header)
        .map(|h| {
            if glass_active && h.height >= 2 {
                // Leave 1 clean terminal row (~20px) beneath the top glass header bar so
                // Concept D's 5-wire parallel top bus collar docks visibly from `[ ◈ Model ▾ ]`.
                h.y.saturating_add(if root.height >= 24 { 3 } else { 2 })
            } else {
                h.bottom()
            }
        });
    let anchor = app.model_button_area.or(app.agent_control_area).map(|a| {
        if let Some(hb) = header_bottom
            && a.y < hb
        {
            Rect::new(a.x, a.y, a.width, hb.saturating_sub(a.y))
        } else {
            a
        }
    });
    let area = agent_menu_area(root, anchor, desired_width, desired_height);
    app.agent_menu_area = Some(area);

    // Gently recede background transcript text behind Concept D's floating optical popover
    // & 4-wire MODEL highway (keeps header bar, composer, Orrery stars/labels, and popover crisp!).
    if glass_active
        && let Some(tr) = app.panel_frames.get(panels::PanelKind::Transcript)
    {
        let buf = frame.buffer_mut();
        let x0 = tr.x.max(buf.area.x);
        let y0 = tr.y.max(buf.area.y);
        let x1 = tr.right().min(buf.area.right());
        let y1 = tr.bottom().min(buf.area.bottom());
        for cy in y0..y1 {
            for cx in x0..x1 {
                if let Some(cell) = buf.cell_mut((cx, cy)) {
                    match cell.fg {
                        Color::Rgb(r, g, b) => {
                            cell.set_fg(Color::Rgb(
                                (u16::from(r) * 15 / 100) as u8,
                                (u16::from(g) * 15 / 100) as u8,
                                (u16::from(b) * 17 / 100) as u8,
                            ));
                        }
                        Color::Reset => {}
                        _ => {
                            cell.set_fg(Color::Rgb(18, 28, 36));
                        }
                    }
                }
            }
        }
    }

    // Clear terminal cells underneath so the popover never leaks transcript text;
    // in Glass mode the GPU `z = -5` Concept D `NotchedFrame` renders cleanly beneath
    // without an ASCII double-border collision (while preserving exact inner cell geometry).
    frame.render_widget(Clear, area);
    let block = if glass_active {
        Block::default()
            .borders(Borders::NONE)
            .padding(ratatui::widgets::Padding::uniform(1))
            .style(Style::new().fg(HUD_TEXT).bg(bg))
    } else {
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Plain)
            .style(Style::new().fg(HUD_TEXT).bg(bg))
            .border_style(Style::new().fg(border_fg).bg(bg))
    };
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 6 || inner.height < 6 {
        return;
    }

    let mut y = inner.y;
    let max_y = inner.bottom();
    let pad_x = inner.x.saturating_add(1);
    let pad_w = inner.width.saturating_sub(2).max(1);
    let hairline = "─".repeat(usize::from(inner.width));

    // =========================================================================
    // Section 1: MODEL (or INTELLIGENCE when opened directly via `/think`)
    // =========================================================================
    let active_route_choice = match menu.kind {
        AgentMenuKind::Model => selected_index
            .and_then(|idx| route_choices.get(idx))
            .or_else(|| route_choices.iter().find(|c| c.selected)),
        AgentMenuKind::Thinking => thinking_route_index.and_then(|idx| route_choices.get(idx)),
    };
    let ops_pick = if app.agent_menu_details {
        match menu.kind {
            AgentMenuKind::Model => {
                crate::knowledge::route_intelligence::operational_pick_for_context(
                    &app.route_evidence,
                    &route_choices,
                    context_used,
                )
            }
            AgentMenuKind::Thinking => active_route_choice.and_then(|c| {
                crate::knowledge::route_intelligence::operational_effort_pick(
                    &app.route_evidence,
                    c,
                    &c.reasoning_levels,
                )
            }),
        }
    } else {
        None
    };
    let quality_pick = if app.agent_menu_details {
        match menu.kind {
            AgentMenuKind::Model => {
                crate::knowledge::route_intelligence::quality_pick_for_context(
                    &app.route_evidence,
                    &route_choices,
                    context_used,
                )
            }
            AgentMenuKind::Thinking => active_route_choice.and_then(|c| {
                crate::knowledge::route_intelligence::quality_effort_pick(
                    &app.route_evidence,
                    c,
                    &c.reasoning_levels,
                )
            }),
        }
    } else {
        None
    };

    if y < max_y {
        let model_focused = app.agent_menu_section == AgentMenuSection::Model;
        let offline_suffix = if menu.kind == AgentMenuKind::Thinking
            && active_route_choice.is_some_and(|c| !c.available)
        {
            " · OFFLINE"
        } else {
            ""
        };
        let count_suffix = if !no_matches && count > visible {
            format!("  {}–{}/{count}", start + 1, start + visible)
        } else if !no_matches && menu.kind == AgentMenuKind::Model && count > 1 {
            format!("  ({count})")
        } else {
            String::new()
        };
        let heading_owned = match (menu.kind, &app.agent_menu_search) {
            (AgentMenuKind::Thinking, Some(q)) => {
                format!("INTELLIGENCE  /{}{offline_suffix}", truncate_control_value(q, 18))
            }
            (AgentMenuKind::Thinking, None) => format!("INTELLIGENCE{offline_suffix}{count_suffix}"),
            (AgentMenuKind::Model, Some(q)) => {
                format!("MODEL  /{}", truncate_control_value(q, 20))
            }
            (AgentMenuKind::Model, None) => format!("MODEL{count_suffix}"),
        };
        let heading = heading_owned.as_str();
        let mut spans = vec![Span::styled(
            heading.to_string(),
            Style::new()
                .fg(if !offline_suffix.is_empty() {
                    crate::ui::hud::HUD_DANGER
                } else if model_focused {
                    accent_fg
                } else {
                    SECTION_LABEL_FG
                })
                .bg(bg)
                .add_modifier(if model_focused || !offline_suffix.is_empty() {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
        )];
        // Right-side compact toggles (`d` details / `a` all) on header row
        let unavailable = route_choices.iter().filter(|c| !c.available).count();
        if app.agent_menu_search.is_none() && pad_w >= 26 {
            let toggle_label = if app.agent_menu_details {
                "[d less]"
            } else {
                "[d info]"
            };
            let all_owned = if menu.kind == AgentMenuKind::Model && unavailable > 0 {
                if app.agent_menu_show_unavailable {
                    " [a ready]".to_string()
                } else {
                    format!(" [a +{unavailable} off]")
                }
            } else {
                String::new()
            };
            let all_label = all_owned.as_str();
            let heading_w = unicode_width::UnicodeWidthStr::width(heading);
            let show_both = usize::from(pad_w) > heading_w + toggle_label.len() + all_label.len() + 2;
            let show_all_only =
                !show_both && !all_label.is_empty() && usize::from(pad_w) > heading_w + all_label.trim().len() + 2;
            if show_both {
                let used = heading_w + toggle_label.len() + all_label.len();
                let gap = usize::from(pad_w) - used;
                spans.push(Span::styled(" ".repeat(gap), Style::new().bg(bg)));
                let tx = pad_x + (heading_w + gap) as u16;
                spans.push(Span::styled(
                    toggle_label,
                    Style::new().fg(SECTION_LABEL_FG).bg(bg),
                ));
                app.agent_menu_hits.push((
                    Rect::new(tx, y, toggle_label.len() as u16, 1),
                    AgentMenuAction::ToggleDetails,
                ));
                if !all_label.is_empty() {
                    let ax = tx + toggle_label.len() as u16 + 1;
                    spans.push(Span::styled(
                        all_owned.clone(),
                        Style::new().fg(SECTION_LABEL_FG).bg(bg),
                    ));
                    app.agent_menu_hits.push((
                        Rect::new(ax, y, all_label.trim().len() as u16, 1),
                        AgentMenuAction::ToggleUnavailable,
                    ));
                }
            } else if show_all_only {
                let trimmed = all_label.trim();
                let gap = usize::from(pad_w) - (heading_w + trimmed.len());
                spans.push(Span::styled(" ".repeat(gap), Style::new().bg(bg)));
                let ax = pad_x + (heading_w + gap) as u16;
                spans.push(Span::styled(
                    trimmed.to_string(),
                    Style::new().fg(SECTION_LABEL_FG).bg(bg),
                ));
                app.agent_menu_hits.push((
                    Rect::new(ax, y, trimmed.len() as u16, 1),
                    AgentMenuAction::ToggleUnavailable,
                ));
            }
        }
        frame.render_widget(
            Paragraph::new(Line::from(spans)).style(Style::new().bg(bg)),
            Rect::new(pad_x, y, pad_w, 1),
        );
        y = y.saturating_add(1);
    }

    // List rows (+ subtle right-edge scroll rail when total models exceed visible height)
    let scrollable = !no_matches && count > visible;
    let list_w = if scrollable && pad_w > 12 {
        pad_w.saturating_sub(2)
    } else {
        pad_w
    };
    let thumb_h = if scrollable {
        ((visible * visible) / count.max(1)).clamp(1, visible)
    } else {
        0
    };
    let thumb_top = if scrollable && count > visible {
        (start * visible.saturating_sub(thumb_h)) / count.saturating_sub(visible).max(1)
    } else {
        0
    };

    for (vis_idx, position) in (start..start + visible).enumerate() {
        if y >= max_y {
            break;
        }
        let row_rect = Rect::new(pad_x, y, list_w, 1);
        if no_matches {
            let empty = if query.is_empty() {
                "  No models ready · press a for all".to_string()
            } else {
                format!("  no routes match /{query}")
            };
            frame.render_widget(
                Paragraph::new(truncate_control_value(&empty, usize::from(list_w)))
                    .style(Style::new().fg(HUD_DIM).bg(bg)),
                row_rect,
            );
            y = y.saturating_add(1);
            continue;
        }
        let index = matching_indices[position];
        let cursor = selected_index == Some(index);
        if cursor {
            app.agent_menu_geom.selected_row = Some(y);
        }
        match menu.kind {
            AgentMenuKind::Model => {
                let choice = &route_choices[index];
                let enabled = choice.available;
                let row_bg = if cursor && enabled {
                    row_selected_bg
                } else {
                    bg
                };
                let prefix = if cursor { "▸ " } else { "  " };
                let right_mark = if choice.selected {
                    "●"
                } else if !choice.available {
                    "×"
                } else {
                    " "
                };
                let status = if !choice.available { " · off" } else { "" };
                let pick_badge = match (ops_pick == Some(index), quality_pick == Some(index)) {
                    (true, true) => " ★◆",
                    (true, false) => " ★",
                    (false, true) => " ◆",
                    (false, false) => "",
                };
                let ctx_badge = if app.agent_menu_details {
                    route_context_badge(&choice.metadata, context_used)
                } else {
                    String::new()
                };
                let provider_tag = if usize::from(list_w) >= 34 {
                    distinct_route_tag(choice)
                        .map(|tag| truncate_control_value(&tag, 18))
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                let provider_cols = if provider_tag.is_empty() {
                    0
                } else {
                    unicode_width::UnicodeWidthStr::width(provider_tag.as_str()) + 2
                };
                let name_budget = usize::from(list_w).saturating_sub(4 + provider_cols);
                let label_raw = format!("{}{pick_badge}{status}{ctx_badge}", choice.model);
                let label = truncate_control_value(&label_raw, name_budget);
                let label_cols = unicode_width::UnicodeWidthStr::width(label.as_str());
                let pad_spaces = usize::from(list_w)
                    .saturating_sub(2 + label_cols + provider_cols + 1);
                let text_fg = if cursor && enabled {
                    Color::Rgb(234, 246, 255)
                } else if !enabled {
                    HUD_DIM
                } else {
                    match context_pressure(&choice.metadata, context_used) {
                        ContextPressure::Normal => Color::Rgb(196, 212, 224),
                        ContextPressure::Warning(_) => HUD_GOLD,
                        ContextPressure::Critical(_) => crate::ui::hud::HUD_DANGER,
                    }
                };
                let provider_fg = if cursor && enabled {
                    Color::Rgb(138, 174, 198)
                } else {
                    Color::Rgb(88, 110, 128)
                };
                let mark_fg = if choice.selected {
                    HUD_GOLD
                } else {
                    HUD_DIM
                };
                let mut row_spans = vec![
                    Span::styled(
                        prefix,
                        Style::new()
                            .fg(if cursor { accent_fg } else { HUD_DIM })
                            .bg(row_bg)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        label,
                        Style::new()
                            .fg(text_fg)
                            .bg(row_bg)
                            .add_modifier(if cursor {
                                Modifier::BOLD
                            } else {
                                Modifier::empty()
                            }),
                    ),
                    Span::styled(" ".repeat(pad_spaces), Style::new().bg(row_bg)),
                ];
                if !provider_tag.is_empty() {
                    row_spans.push(Span::styled(
                        format!("{provider_tag}  "),
                        Style::new().fg(provider_fg).bg(row_bg),
                    ));
                }
                row_spans.push(Span::styled(right_mark, Style::new().fg(mark_fg).bg(row_bg)));
                frame.render_widget(Paragraph::new(Line::from(row_spans)), row_rect);
                if enabled {
                    app.agent_menu_hits.push((
                        row_rect,
                        AgentMenuAction::SelectRoute {
                            agent_index: choice.agent_index,
                            slot_index: choice.slot_index,
                        },
                    ));
                }
            }
            AgentMenuKind::Thinking => {
                if let Some(choice) = active_route_choice
                    && let Some(level) = choice.reasoning_levels.get(index)
                {
                    let current = choice
                        .reasoning_effort
                        .as_deref()
                        .is_some_and(|e| e.eq_ignore_ascii_case(level));
                    let row_bg = if cursor { row_selected_bg } else { bg };
                    let prefix = if cursor { "▸ " } else { "  " };
                    let pick_badge = match (ops_pick == Some(index), quality_pick == Some(index)) {
                        (true, true) => " ★◆",
                        (true, false) => " ★",
                        (false, true) => " ◆",
                        (false, false) => "",
                    };
                    let label = format!("{}{pick_badge}", format_effort_pill_label(level));
                    let mark = if current { "✦" } else { " " };
                    let pad_spaces = usize::from(list_w)
                        .saturating_sub(2 + unicode_width::UnicodeWidthStr::width(label.as_str()) + 1);
                    frame.render_widget(
                        Paragraph::new(Line::from(vec![
                            Span::styled(prefix, Style::new().fg(HUD_GOLD).bg(row_bg)),
                            Span::styled(
                                label,
                                Style::new()
                                    .fg(if cursor { HUD_GOLD } else { HUD_TEXT })
                                    .bg(row_bg),
                            ),
                            Span::styled(" ".repeat(pad_spaces), Style::new().bg(row_bg)),
                            Span::styled(mark, Style::new().fg(HUD_GOLD).bg(row_bg)),
                        ])),
                        row_rect,
                    );
                    if choice.available {
                        app.agent_menu_hits.push((
                            row_rect,
                            AgentMenuAction::SelectEffort {
                                agent_index: choice.agent_index,
                                slot_index: choice.slot_index,
                                effort: level.clone(),
                            },
                        ));
                    }
                }
            }
        }
        if scrollable && pad_w > 12 {
            let in_thumb = vis_idx >= thumb_top && vis_idx < thumb_top + thumb_h;
            let bar_ch = if in_thumb { "▎" } else { "│" };
            let bar_fg = if in_thumb { accent_fg } else { hairline_fg };
            frame.render_widget(
                Paragraph::new(bar_ch).style(Style::new().fg(bar_fg).bg(bg)),
                Rect::new(pad_x + pad_w.saturating_sub(1), y, 1, 1),
            );
        }
        y = y.saturating_add(1);
    }

    // =========================================================================
    // Section 2: INTELLIGENCE inline subcategory (Concept I2)
    // =========================================================================
    if y + 2 < max_y {
        frame.render_widget(
            Paragraph::new(hairline.as_str()).style(Style::new().fg(hairline_fg).bg(bg)),
            Rect::new(inner.x, y, inner.width, 1),
        );
        y = y.saturating_add(1);

        let intel_focused = app.agent_menu_section == AgentMenuSection::Intelligence;
        frame.render_widget(
            Paragraph::new("INTELLIGENCE").style(
                Style::new()
                    .fg(if intel_focused {
                        HUD_GOLD
                    } else {
                        SECTION_LABEL_FG
                    })
                    .bg(bg)
                    .add_modifier(if intel_focused {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
            Rect::new(pad_x, y, pad_w, 1),
        );
        y = y.saturating_add(1);

        app.agent_menu_geom.intel_row = Some(y);
        let mut x = pad_x;
        let right = pad_x.saturating_add(pad_w);
        if let Some(choice) = active_route_choice
            && !choice.reasoning_levels.is_empty()
        {
            let active_effort = choice.reasoning_effort.as_deref();
            let mut seen_labels: Vec<String> = Vec::new();
            for level in choice.reasoning_levels.iter() {
                let short = format_effort_pill_label(level);
                if seen_labels.iter().any(|s| s == &short) {
                    continue;
                }
                seen_labels.push(short.clone());
                let is_active =
                    active_effort.is_some_and(|e| e.eq_ignore_ascii_case(level.as_str()));
                let pill = if is_active {
                    format!(" {short} ✦ ")
                } else {
                    format!(" {short} ")
                };
                let pw = unicode_width::UnicodeWidthStr::width(pill.as_str()) as u16;
                if x.saturating_add(pw) > right {
                    break;
                }
                let pill_rect = Rect::new(x, y, pw, 1);
                app.agent_menu_geom
                    .push_pill(pill_rect, if is_active { 1 } else { 0 });
                let pill_style = if is_active {
                    Style::new()
                        .fg(HUD_GOLD)
                        .bg(if glass_active { Color::Reset } else { PILL_GOLD_BG })
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::new()
                        .fg(Color::Rgb(176, 194, 210))
                        .bg(if glass_active { Color::Reset } else { pill_idle_bg })
                };
                frame.render_widget(Paragraph::new(pill).style(pill_style), pill_rect);
                if choice.available && !no_matches {
                    app.agent_menu_hits.push((
                        pill_rect,
                        AgentMenuAction::SelectEffort {
                            agent_index: choice.agent_index,
                            slot_index: choice.slot_index,
                            effort: level.clone(),
                        },
                    ));
                }
                x = x.saturating_add(pw).saturating_add(1);
            }
        } else {
            let native_label = active_route_choice
                .and_then(|c| c.reasoning_effort.as_deref())
                .map(|e| format!(" {} · fixed ", format_effort_pill_label(e)))
                .unwrap_or_else(|| " Native ✦ ".to_string());
            let nw = (unicode_width::UnicodeWidthStr::width(native_label.as_str()) as u16)
                .min(pad_w);
            let pill_rect = Rect::new(x, y, nw, 1);
            app.agent_menu_geom.push_pill(pill_rect, 1);
            frame.render_widget(
                Paragraph::new(native_label).style(
                    Style::new()
                        .fg(HUD_GOLD)
                        .bg(if glass_active { Color::Reset } else { PILL_GOLD_BG }),
                ),
                pill_rect,
            );
        }
        y = y.saturating_add(1);
    }

    // =========================================================================
    // Section 3: FORMATION inline subcategory (Concept I2)
    // =========================================================================
    if y + 2 < max_y {
        frame.render_widget(
            Paragraph::new(hairline.as_str()).style(Style::new().fg(hairline_fg).bg(bg)),
            Rect::new(inner.x, y, inner.width, 1),
        );
        y = y.saturating_add(1);

        let form_focused = app.agent_menu_section == AgentMenuSection::Formation;
        frame.render_widget(
            Paragraph::new("FORMATION").style(
                Style::new()
                    .fg(if form_focused {
                        accent_fg
                    } else {
                        SECTION_LABEL_FG
                    })
                    .bg(bg)
                    .add_modifier(if form_focused {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
            Rect::new(pad_x, y, pad_w, 1),
        );
        y = y.saturating_add(1);

        app.agent_menu_geom.form_row = Some(y);
        let active_form = app.active_quick_formation();
        let presets = [
            ("Solo", FormationId::SoloStrike),
            ("Council", FormationId::Council),
            ("Swarm", FormationId::AllIn),
        ];
        let mut x = pad_x;
        let right = pad_x.saturating_add(pad_w);
        for (name, id) in presets {
            let is_active = id == active_form;
            let pill = if is_active {
                format!(" {name} ✦ ")
            } else {
                format!(" {name} ")
            };
            let pw = unicode_width::UnicodeWidthStr::width(pill.as_str()) as u16;
            if x.saturating_add(pw) > right {
                break;
            }
            let pill_rect = Rect::new(x, y, pw, 1);
            app.agent_menu_geom
                .push_pill(pill_rect, if is_active { 2 } else { 0 });
            let pill_style = if is_active {
                Style::new()
                    .fg(accent_fg)
                    .bg(if glass_active { Color::Reset } else { PILL_CYAN_BG })
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::new()
                    .fg(Color::Rgb(176, 194, 210))
                    .bg(if glass_active { Color::Reset } else { pill_idle_bg })
            };
            frame.render_widget(Paragraph::new(pill).style(pill_style), pill_rect);
            app.agent_menu_hits
                .push((pill_rect, AgentMenuAction::SelectFormation(id)));
            x = x.saturating_add(pw).saturating_add(1);
        }
        let roster_pill = " Roster ▸ ";
        let rw = unicode_width::UnicodeWidthStr::width(roster_pill) as u16;
        if right.saturating_sub(x) >= rw {
            let rx = right.saturating_sub(rw);
            let r_rect = Rect::new(rx, y, rw, 1);
            app.agent_menu_geom.push_pill(r_rect, 3);
            frame.render_widget(
                Paragraph::new(roster_pill)
                    .style(Style::new().fg(Color::Rgb(152, 178, 198)).bg(bg)),
                r_rect,
            );
            app.agent_menu_hits
                .push((r_rect, AgentMenuAction::OpenFormationDeck));
        }
        y = y.saturating_add(1);
    }

    // Optional context confirmation or `[d info]` details
    if menu.confirm_target.is_some() && y < max_y {
        let pct_msg = active_route_choice
            .and_then(|c| match context_pressure(&c.metadata, context_used) {
                ContextPressure::Critical(p) | ContextPressure::Warning(p) => {
                    Some(format!("ctx ~{p}% full · Enter to confirm · /compact"))
                }
                ContextPressure::Normal => None,
            })
            .unwrap_or_else(|| "FULL CONTEXT · Enter to confirm · /compact".to_string());
        frame.render_widget(
            Paragraph::new(truncate_control_value(&pct_msg, usize::from(pad_w))).style(
                Style::new()
                    .fg(crate::ui::hud::HUD_DANGER)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Rect::new(pad_x, y, pad_w, 1),
        );
        y = y.saturating_add(1);
    }
    if app.agent_menu_details
        && let Some(choice) = active_route_choice
    {
        if y < max_y {
            let conn = format!(
                "via {} · {}",
                crate::ui::agent_panel::controls::connection_label(choice),
                model_capability_detail(&choice.metadata)
            );
            let max_cols = usize::from(pad_w);
            let fitted = if conn.chars().count() > max_cols {
                let take = max_cols.saturating_sub(1);
                let mut s: String = conn.chars().take(take).collect();
                s.push('…');
                s
            } else {
                conn
            };
            frame.render_widget(
                Paragraph::new(fitted).style(Style::new().fg(HUD_DIM).bg(bg)),
                Rect::new(pad_x, y, pad_w, 1),
            );
            y = y.saturating_add(1);
        }
        if y < max_y {
            let ev = app.route_evidence.find(
                &choice.driver,
                &choice.model,
                choice.reasoning_effort.as_deref(),
            );
            let ops = ev
                .filter(|e| e.samples > 0 || e.user_quality_samples() > 0)
                .map_or_else(
                    || {
                        if quality_pick.is_some() {
                            "ops: cold start · ◆ explicit user labels".to_string()
                        } else {
                            "ops: cold start".to_string()
                        }
                    },
                    |e| {
                        let mut parts = Vec::new();
                        if e.samples > 0 {
                            parts.push(format!(
                                "ops: n{} · clean {}% · p50 {}",
                                e.samples,
                                e.clean_percent(),
                                format_evidence_duration(e.p50_latency_ms),
                            ));
                            if e.recovered_answers > 0 {
                                parts.push(format!("rec {}", e.recovered_answers));
                            }
                            if e.mean_tokens > 0 {
                                parts.push(format!(
                                    "avg {} tok",
                                    format_evidence_tokens(e.mean_tokens)
                                ));
                            }
                        }
                        if e.user_quality_samples() > 0 {
                            parts.push(format!(
                                "explicit user labels {}% ({})",
                                e.useful_percent(),
                                e.user_quality_samples()
                            ));
                        }
                        parts.join(" · ")
                    },
                );
            frame.render_widget(
                Paragraph::new(truncate_control_value(&ops, usize::from(pad_w)))
                    .style(Style::new().fg(HUD_DIM).bg(bg)),
                Rect::new(pad_x, y, pad_w, 1),
            );
            y = y.saturating_add(1);
        }
    }

    // =========================================================================
    // Bottom Footer Hint (Concept I2)
    // =========================================================================
    if max_y > y {
        let footer_y = max_y.saturating_sub(1);
        if footer_y > y {
            frame.render_widget(
                Paragraph::new(hairline.as_str()).style(Style::new().fg(hairline_fg).bg(bg)),
                Rect::new(inner.x, footer_y - 1, inner.width, 1),
            );
        }
        let hint = if app.agent_menu_search.is_some() {
            if pad_w >= 44 {
                "type filter · ↑↓ move · Enter · Esc clear"
            } else {
                "filter · ↑↓ · Enter · Esc"
            }
        } else if pad_w >= 54 {
            "/ search · ↑↓ select · ←→ tune · Enter · Esc"
        } else if pad_w >= 41 {
            "/ search · ↑↓ move · ←→ tune · Enter · Esc"
        } else {
            "/ search · ↑↓ · ←→ · Enter · Esc"
        };
        frame.render_widget(
            Paragraph::new(truncate_control_value(hint, usize::from(pad_w)))
                .style(Style::new().fg(SECTION_LABEL_FG).bg(bg)),
            Rect::new(pad_x, footer_y, pad_w, 1),
        );
    }
}
