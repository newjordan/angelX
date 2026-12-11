//! Canonical Realm/Scryglass Stage presentation.
//!
//! Routes and overlay state remain in `scryglass`; world semantics remain in
//! `world_viz`. This module owns their terminal-native Stage composition.

use super::*;

use angel_plug::stage::{
    ResearchEntry, ResearchRail, StageArt, StageCue, StageFacts, StagePlaces, StageTitles,
    StageWorld,
};
use crate::ui::viewer::Viewer;

fn titles(app: &App) -> &'static StageTitles {
    app.realm.stage_titles()
}

fn realm_quest_owns_pane(app: &App) -> bool {
    app.realm.quest_owns_pane()
}

fn realm_visiting_tower(app: &App) -> bool {
    app.realm.visiting_tower()
}

fn realm_inside_interior(app: &App) -> bool {
    app.realm.inside_interior()
}

fn realm_together_on(app: &App) -> bool {
    app.realm.together_on()
}

fn realm_no_active_work(app: &App) -> bool {
    app.realm.no_active_work()
}

fn realm_ambient_interior(app: &App) -> bool {
    app.realm.ambient_interior_visible()
}

fn realm_walk_shown(app: &App) -> bool {
    app.realm.walk_on_map(&app.realm_facts())
}

fn stage_facts(app: &App) -> StageFacts {
    StageFacts {
        motion: app.visual_motion,
        scenery_relaxed: app.scenery_relaxed(),
        compose_allowed: miniviz_expensive_compose_allowed(
            crate::ui::scryglass::StageSurface::WorldMap,
        ),
        comp_mode: crate::drive::comp_mode::enabled(),
        follow_agent: app.scryglass.follow_agent,
        look_yaw: app.scryglass.look_yaw,
        look_pitch: app.scryglass.look_pitch,
        fov: app.scryglass.fov,
        yaw_offset: app.world_yaw_offset,
        cue: match app.scryglass.controller.overlay() {
            Some(crate::ui::scryglass::StageOverlay::Arrival { destination }) => {
                StageCue::Arrival(<crate::app::control::realm::GameHost as StagePlaces>::place_id(
                    *destination,
                ))
            }
            Some(crate::ui::scryglass::StageOverlay::Journey { destination, .. }) => {
                StageCue::Journey(<crate::app::control::realm::GameHost as StagePlaces>::place_id(
                    *destination,
                ))
            }
            _ => StageCue::None,
        },
        occluders: app.image_occluders.clone(),
        workspace: app.tools.current_workspace().to_path_buf(),
    }
}

fn present_document_page(
    text: &str,
    scroll: u16,
    body: Rect,
    buffer: &mut ratatui::buffer::Buffer,
) -> bool {
    use ratatui::widgets::Widget as _;
    use std::hash::{Hash as _, Hasher as _};
    if body.width == 0 || body.height == 0 || !crate::ui::glass::active() {
        return false;
    }
    let mut scratch = ratatui::buffer::Buffer::empty(Rect::new(0, 0, body.width, body.height));
    Paragraph::new(text)
        .wrap(Wrap { trim: false })
        .scroll((scroll, 0))
        .render(scratch.area, &mut scratch);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut lines: Vec<String> = Vec::with_capacity(usize::from(body.height));
    for row in scratch.content().chunks(usize::from(body.width)) {
        let visible = row
            .iter()
            .rposition(|cell| cell.symbol() != " ")
            .map_or(0, |i| i + 1);
        let line: String = row[..visible].iter().map(|cell| cell.symbol()).collect();
        line.hash(&mut hasher);
        lines.push(line);
    }
    let ratatui::style::Color::Rgb(r, g, b) = crate::ui::hud::HUD_TEXT else {
        return false;
    };
    crate::ui::present::document_page(hasher.finish(), lines, body, buffer, [r, g, b])
}

pub(super) fn render_artifacts(frame: &mut Frame, app: &mut App, area: Rect) {
    app.object_dock.visible = false;
    app.object_dock.tiles.clear();
    if area.width == 0 || area.height == 0 {
        app.viewer.clear_still();
        return;
    }
    app.clear_expired_lifecycle_ceremony();

    app.scryglass.sync_arrival(app.realm.arrived_place());
    let media_is_video = app
        .scryglass
        .active_media()
        .and_then(|index| app.media.get(index))
        .is_some_and(Media::is_video);
    let media_fault = app.scryglass.active_error().is_some();
    let quest_owns_pane = realm_quest_owns_pane(app);
    let scene =
        app.scryglass
            .controller
            .resolved_scene(media_is_video, media_fault, quest_owns_pane);
    let scene = match scene {
        crate::ui::scryglass::StageSurface::Still(index)
            if app.media.get(index).is_some_and(|media| !media.is_visual()) =>
        {
            crate::ui::scryglass::StageSurface::Document(index)
        }
        scene => scene,
    };
    app.scryglass.surface = scene;
    if !matches!(scene, crate::ui::scryglass::StageSurface::Still(_)) {
        app.viewer.clear_still();
    }
    if app.top_overlay().takes_pointer() {
        app.viewer.inspector.drag = None;
    }

    match scene {
        crate::ui::scryglass::StageSurface::Research => render_research_stage(frame, app, area),
        crate::ui::scryglass::StageSurface::Workshop => render_workshop_stage(frame, app, area),
        crate::ui::scryglass::StageSurface::Lifecycle => render_lifecycle_stage(frame, app, area),
        crate::ui::scryglass::StageSurface::Moa => render_moa_deck(frame, app, area),
        crate::ui::scryglass::StageSurface::Raytrace => render_raytrace_stage(frame, app, area),
        crate::ui::scryglass::StageSurface::Loop => render_loop_stage(frame, app, area),
        crate::ui::scryglass::StageSurface::Observatory => {
            render_observatory_stage(frame, app, area)
        }
        crate::ui::scryglass::StageSurface::Reinforce => render_rl_stage(frame, app, area),
        crate::ui::scryglass::StageSurface::AgentGraph => {
            render_agent_graph_stage(frame, app, area)
        }
        crate::ui::scryglass::StageSurface::Quest => render_quest_stage(frame, app, area),
        crate::ui::scryglass::StageSurface::Assets => render_assets_stage(frame, app, area),
        crate::ui::scryglass::StageSurface::Vault => render_vault_stage(frame, app, area),
        crate::ui::scryglass::StageSurface::WorldFirstPerson
        | crate::ui::scryglass::StageSurface::WorldMap
        | crate::ui::scryglass::StageSurface::Lesson
        | crate::ui::scryglass::StageSurface::Catalog
        | crate::ui::scryglass::StageSurface::Arrival(_)
        | crate::ui::scryglass::StageSurface::Still(_)
        | crate::ui::scryglass::StageSurface::Document(_)
        | crate::ui::scryglass::StageSurface::Video(_)
        | crate::ui::scryglass::StageSurface::Fault => {
            render_scryglass(frame, app, area, scene);
        }
        crate::ui::scryglass::StageSurface::Hidden => {
            skip_hidden_stage_compose(app);
        }
    }
    if !matches!(scene, crate::ui::scryglass::StageSurface::Hidden) {
        render_spend_coin_overlay(frame, app, area);
    }
}

fn render_spend_coin_overlay(frame: &mut Frame, app: &mut App, stage: Rect) {
    let Some(coin) = app.spend_coin.as_ref() else {
        return;
    };
    let elapsed_secs = coin.started.elapsed().as_secs_f64();
    let coins = coin.coins;
    let motion = app.spend_coin_motion();
    if !crate::ui::viz::spend_viz::burst_active(elapsed_secs, coins, motion) {
        app.spend_coin = None;
        return;
    }
    let poses = crate::ui::viz::spend_viz::poses(stage, elapsed_secs, coins, motion);
    if !crate::ui::glass::spend_coins(&poses) {
        for pose in poses {
            crate::ui::viz::spend_viz::render_coin(frame, pose);
        }
    }
    if motion == crate::ui::viz::lifecycle_viz::MotionMode::Off && coins > 1 && !stage.is_empty() {
        frame.render_widget(
            Paragraph::new(format!("×{coins}"))
                .alignment(Alignment::Right)
                .style(Style::default().fg(ratatui::style::Color::Rgb(255, 208, 83))),
            Rect::new(stage.x, stage.bottom() - 1, stage.width, 1),
        );
    }
}

pub(crate) fn miniviz_expensive_compose_allowed(
    surface: crate::ui::scryglass::StageSurface,
) -> bool {
    if crate::drive::comp_mode::enabled() {
        return false;
    }
    !matches!(surface, crate::ui::scryglass::StageSurface::Hidden)
}

pub(crate) fn miniviz_dancer_paint_allowed(stage_visible: bool, loop_active: bool) -> bool {
    stage_visible && loop_active && !crate::drive::comp_mode::enabled()
}

pub(crate) fn scryglass_scene_body_allowed() -> bool {
    crate::drive::comp_mode::ambient_stage_sim_allowed()
}

pub(crate) fn scryglass_scene_accessories_allowed() -> bool {
    scryglass_scene_body_allowed()
}

pub(crate) fn scryglass_live_world_title_allowed() -> bool {
    scryglass_scene_accessories_allowed()
}

pub(crate) fn scryglass_route_title(kind: &str, live_realm: Option<&str>, queued: &str) -> String {
    let _ = (kind, live_realm);
    if queued.is_empty() {
        String::new()
    } else {
        format!(" {queued} ")
    }
}

pub(crate) fn stage_live_route_title_allowed() -> bool {
    scryglass_scene_accessories_allowed()
}

pub(crate) fn stage_route_title(prefix: &str, live: Option<&str>, suffix: &str) -> String {
    match live.filter(|part| !part.is_empty()) {
        Some(part) => format!("{prefix}{part}{suffix}"),
        None => format!("{prefix}{suffix}"),
    }
}

pub(crate) fn ambient_stage_column_steal_allowed() -> bool {
    crate::drive::comp_mode::ambient_stage_sim_allowed()
}

pub(crate) fn artifacts_pane_active(
    artifacts_module: bool,
    raytrace: bool,
    ceremony: bool,
    loop_visible: bool,
    reinforce: bool,
) -> bool {
    artifacts_module
        || raytrace
        || reinforce
        || (ambient_stage_column_steal_allowed() && (ceremony || loop_visible))
}

#[cfg(test)]
pub(crate) fn maybe_run_expensive_world_compose<F, T>(allowed: bool, compose: F) -> Option<T>
where
    F: FnOnce() -> T,
{
    if allowed { Some(compose()) } else { None }
}

#[cfg(test)]
pub(crate) fn maybe_paint_world_scene<F, T>(
    surface: crate::ui::scryglass::StageSurface,
    paint: F,
) -> Option<T>
where
    F: FnOnce() -> T,
{
    maybe_run_expensive_world_compose(miniviz_expensive_compose_allowed(surface), paint)
}

fn skip_hidden_stage_compose(app: &mut App) {
    app.world_pane_visible = false;
}

/// Paint the live borderless lower-right Orrery star labels into `area` and publish
/// `app.orrery_borderless_area` so the GPU subsurface Orrery & 3 composer->Core PCB
/// wires stay 100% intact underneath any open Wave 3 Stage C+D bay.
pub(super) fn render_borderless_orrery(frame: &mut Frame, app: &mut App, area: Rect) {
    let renderable = area.width >= 12 && area.height >= 5;
    app.scryglass.set_stage_visibility(true, renderable);
    app.world_pane_visible = renderable;
    app.orrery_borderless_area = Some(area);
    if renderable {
        render_world_map_surface(frame, app, area);
    }
}

struct StageGlassSlots {
    sub_row: Option<Rect>,
    content: Rect,
    footer: Option<Rect>,
}

/// Wave 3 Concept C+D borderless Stage chrome in Glass mode:
/// - Zero ASCII `hud_block` box borders and zero rounded frames.
/// - Clean top optical header row (`STAGE · ...`) + quiet `×` close trigger.
/// - Inner viewport padded for 4 GPU 45°-notched optical corner mounts.
/// - Optional single centered photonic filename chip flanked by clickable `◂` / `▸`
///   R/L stepper capsules above the Orrery (zero interference with main Orrery circuits).
#[allow(clippy::too_many_arguments)]
fn render_stage_glass_chrome(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    kind: u8,
    title: &str,
    right_meta: &str,
    show_sub_row: bool,
    chip_spec: Option<(usize, usize, &str, WorldButton)>,
) -> StageGlassSlots {
    use ratatui::style::Color;

    app.world_buttons.clear();
    if area.width < 8 || area.height < 4 {
        return StageGlassSlots {
            sub_row: None,
            content: area,
            footer: None,
        };
    }

    let ice_title = Style::new()
        .fg(match crate::ui::hud::visual_theme() {
            crate::ui::hud::VisualTheme::Matrix => Color::Rgb(148, 246, 186),
            crate::ui::hud::VisualTheme::Neon => Color::Rgb(166, 224, 255),
            _ => Color::Rgb(178, 222, 240),
        })
        .add_modifier(Modifier::BOLD);
    let dim_meta = Style::new().fg(crate::ui::hud::theme_dim_fg());
    let close_style = Style::new().fg(Color::Rgb(148, 178, 200));

    // Row 0: Optical header bar inside GPU 45°-chamfered header crown rail.
    let hdr_x = area.x.saturating_add(1);
    let hdr_w = area.width.saturating_sub(2);
    if hdr_w >= 8 {
        let close_w: u16 = 3; // " × "
        let meta_clean = right_meta.trim();
        let meta_w = unicode_width::UnicodeWidthStr::width(meta_clean) as u16;
        let reserve_r = close_w
            .saturating_add(if meta_w > 0 { meta_w.saturating_add(2) } else { 0 })
            .min(hdr_w.saturating_sub(4));
        let title_budget = hdr_w.saturating_sub(reserve_r).saturating_sub(1) as usize;
        let left_text = truncate_control_value(title.trim(), title_budget);
        let left_w = unicode_width::UnicodeWidthStr::width(left_text.as_str()) as u16;
        let right_text = if meta_w > 0 && reserve_r > close_w + 2 {
            format!("{meta_clean}  ×")
        } else {
            "×".to_string()
        };
        let right_w = unicode_width::UnicodeWidthStr::width(right_text.as_str()) as u16;
        let pad = usize::from(hdr_w.saturating_sub(left_w.saturating_add(right_w)));
        let mut spans = vec![
            Span::styled(left_text, ice_title),
            Span::raw(" ".repeat(pad)),
        ];
        if meta_w > 0 && reserve_r > close_w + 2 {
            spans.push(Span::styled(format!("{meta_clean}  "), dim_meta));
        }
        spans.push(Span::styled("×", close_style));
        frame.render_widget(
            Paragraph::new(Line::from(spans)),
            Rect::new(hdr_x, area.y, hdr_w, 1),
        );
        app.world_buttons.push((
            Rect::new(hdr_x.saturating_add(hdr_w).saturating_sub(3), area.y, 3, 1),
            WorldButton::Back,
        ));
    }

    let has_sub = show_sub_row && area.height >= 9;
    let sub_row = has_sub.then(|| Rect::new(hdr_x, area.y.saturating_add(1), hdr_w, 1));

    // Bottom single photonic filename chip + flanking ◂ / ▸ R/L stepper capsules.
    let mut chip_rect: Option<Rect> = None;
    let mut chip_prev: Option<Rect> = None;
    let mut chip_next: Option<Rect> = None;
    let mut item_count: usize = 0;
    let mut item_index: usize = 0;

    if let Some((idx_zero, total, label, chip_action)) = chip_spec
        && total > 0
        && area.height >= 12
        && area.width >= 26
    {
        item_count = total;
        item_index = (idx_zero + 1).min(total);
        let chip_y = area.bottom().saturating_sub(3);
        let step_w: u16 = 3;
        let gap: u16 = 1;
        let max_chip_w = area
            .width
            .saturating_sub(step_w * 2 + gap * 2 + 4)
            .clamp(16, 44);
        let total_w = step_w + gap + max_chip_w + gap + step_w;
        let start_x = area.x + area.width.saturating_sub(total_w) / 2;

        let prev_r = Rect::new(start_x, chip_y, step_w, 3);
        let mid_r = Rect::new(start_x + step_w + gap, chip_y, max_chip_w, 3);
        let next_r = Rect::new(start_x + step_w + gap + max_chip_w + gap, chip_y, step_w, 3);

        let multi = total > 1;
        let arrow_style = if multi {
            Style::new()
                .fg(crate::ui::hud::theme_accent_fg())
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(crate::ui::hud::theme_dim_fg())
        };
        frame.render_widget(
            Paragraph::new("◂")
                .alignment(Alignment::Center)
                .style(arrow_style),
            Rect::new(prev_r.x, chip_y + 1, prev_r.width, 1),
        );
        frame.render_widget(
            Paragraph::new("▸")
                .alignment(Alignment::Center)
                .style(arrow_style),
            Rect::new(next_r.x, chip_y + 1, next_r.width, 1),
        );
        if multi {
            app.world_buttons.push((prev_r, WorldButton::ScryglassPrev));
            app.world_buttons.push((next_r, WorldButton::ScryglassNext));
        }

        let inner_x = mid_r.x.saturating_add(2);
        let inner_w = mid_r.width.saturating_sub(4);
        if inner_w >= 8 {
            let num_prefix = format!("{:02} · ", item_index);
            let counter = format!("{item_index}/{total}");
            let num_w = unicode_width::UnicodeWidthStr::width(num_prefix.as_str()) as u16;
            let cnt_w = unicode_width::UnicodeWidthStr::width(counter.as_str()) as u16;
            let name_budget = inner_w
                .saturating_sub(num_w.saturating_add(cnt_w).saturating_add(2))
                as usize;
            let clean_name = label.trim();
            let short_name = truncate_control_value(clean_name, name_budget.max(4));
            let name_w = unicode_width::UnicodeWidthStr::width(short_name.as_str()) as u16;
            let spacer = usize::from(
                inner_w.saturating_sub(num_w.saturating_add(name_w).saturating_add(cnt_w)),
            );
            let line = Line::from(vec![
                Span::styled(num_prefix, Style::new().fg(crate::ui::hud::theme_accent_fg())),
                Span::styled(
                    short_name,
                    Style::new()
                        .fg(Color::Rgb(232, 246, 252))
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(" ".repeat(spacer)),
                Span::styled(counter, Style::new().fg(crate::ui::hud::theme_dim_fg())),
            ]);
            frame.render_widget(
                Paragraph::new(line),
                Rect::new(inner_x, chip_y + 1, inner_w, 1),
            );
        }
        app.world_buttons.push((mid_r, chip_action));
        chip_rect = Some(mid_r);
        chip_prev = Some(prev_r);
        chip_next = Some(next_r);
    }

    let vp_top = area.y.saturating_add(if has_sub { 2 } else { 1 });
    let bottom_reserve: u16 = if chip_rect.is_some() { 4 } else { 1 };
    let vp_h = area
        .bottom()
        .saturating_sub(vp_top)
        .saturating_sub(bottom_reserve);
    let viewport = (area.width >= 10 && vp_h >= 4).then(|| {
        Rect::new(
            area.x.saturating_add(1),
            vp_top,
            area.width.saturating_sub(2),
            vp_h,
        )
    });
    let content = viewport
        .map(|vp| {
            Rect::new(
                vp.x.saturating_add(1),
                vp.y.saturating_add(1),
                vp.width.saturating_sub(2),
                vp.height.saturating_sub(2),
            )
        })
        .unwrap_or_else(|| {
            Rect::new(
                area.x.saturating_add(1),
                vp_top,
                area.width.saturating_sub(2),
                area.bottom().saturating_sub(vp_top).saturating_sub(1),
            )
        });
    let footer = (chip_rect.is_none() && area.height >= 6).then(|| {
        Rect::new(
            area.x.saturating_add(1),
            area.bottom().saturating_sub(1),
            area.width.saturating_sub(2),
            1,
        )
    });

    app.stage_panel_geom = Some(crate::ui::behavior_state::StagePanelGeom {
        panel: area,
        viewport,
        chip: chip_rect,
        chip_prev,
        chip_next,
        kind,
        item_count: item_count.min(usize::from(u16::MAX)) as u16,
        item_index: item_index.min(usize::from(u16::MAX)) as u16,
        chip_active: chip_rect.is_some() && item_count > 0,
    });

    StageGlassSlots {
        sub_row,
        content,
        footer,
    }
}

/// Quiet borderless inline action bar (no retro `[brackets]`) for Glass Stage sub-headers/footers.
fn render_glass_inline_actions(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    left_hint: &str,
    actions: &[(&str, WorldButton)],
) {
    use ratatui::style::Color;
    if area.width < 6 || area.height == 0 {
        return;
    }
    let sep = " · ";
    let mut fitted: Vec<(&str, WorldButton, u16)> = Vec::new();
    let mut right_w: u16 = 0;
    for &(label, btn) in actions {
        let lw = unicode_width::UnicodeWidthStr::width(label) as u16;
        let add = lw + if fitted.is_empty() { 0 } else { 3 };
        if right_w.saturating_add(add) <= area.width {
            right_w = right_w.saturating_add(add);
            fitted.push((label, btn, lw));
        }
    }
    let left_budget = area.width.saturating_sub(right_w.saturating_add(2)) as usize;
    let hint_w = unicode_width::UnicodeWidthStr::width(left_hint);
    let left_text = if !left_hint.is_empty() && hint_w <= left_budget {
        left_hint.to_string()
    } else {
        String::new()
    };
    let left_w = unicode_width::UnicodeWidthStr::width(left_text.as_str()) as u16;
    let gap = usize::from(area.width.saturating_sub(left_w.saturating_add(right_w)));

    let mut spans = Vec::new();
    if !left_text.is_empty() {
        spans.push(Span::styled(
            left_text,
            Style::new().fg(Color::Rgb(106, 134, 156)),
        ));
    }
    if gap > 0 {
        spans.push(Span::raw(" ".repeat(gap)));
    }
    let mut x = area.x.saturating_add(left_w).saturating_add(gap as u16);
    for (idx, (label, btn, lw)) in fitted.into_iter().enumerate() {
        if idx > 0 {
            spans.push(Span::styled(sep, Style::new().fg(Color::Rgb(68, 92, 110))));
            x = x.saturating_add(3);
        }
        spans.push(Span::styled(
            label,
            Style::new().fg(Color::Rgb(152, 206, 228)),
        ));
        app.world_buttons
            .push((Rect::new(x, area.y, lw, 1), btn));
        x = x.saturating_add(lw);
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn render_glass_rl_view_tabs(frame: &mut Frame, app: &mut App, area: Rect) {
    use ratatui::style::Color;
    let mut spans = Vec::new();
    let mut x = area.x;
    for (index, view) in crate::ui::viz::rl_viz::RlView::ALL
        .iter()
        .copied()
        .enumerate()
    {
        let label = format!("{} {}", index + 1, view.label());
        let width = label.chars().count() as u16;
        let sep_w: u16 = if index > 0 { 3 } else { 0 };
        if x.saturating_add(sep_w).saturating_add(width) > area.right() {
            break;
        }
        if index > 0 {
            spans.push(Span::styled(
                " · ",
                Style::new().fg(Color::Rgb(68, 92, 110)),
            ));
            x = x.saturating_add(sep_w);
        }
        let selected = view == app.rl_view;
        let style = if selected {
            Style::new()
                .fg(Color::Rgb(245, 200, 108))
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(Color::Rgb(136, 164, 186))
        };
        app.world_buttons
            .push((Rect::new(x, area.y, width, 1), WorldButton::RlView(view)));
        spans.push(Span::styled(label, style));
        x = x.saturating_add(width);
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn render_workshop_stage(frame: &mut Frame, app: &mut App, area: Rect) {
    if crate::ui::glass::active() {
        // Keep the lower-right Orrery completely borderless behind the Concept B `/loop` card
        // (zero stray `hud_block` box bleeding behind `/loop`'s right-side PCB buses!).
        app.world_buttons.clear();
        let canvas = if area.width > 2 {
            Rect::new(area.x + 1, area.y, area.width - 1, area.height)
        } else {
            area
        };
        let renderable = canvas.width >= 12 && canvas.height >= 5;
        app.scryglass.set_stage_visibility(true, renderable);
        app.world_pane_visible = renderable;
        app.orrery_borderless_area = Some(canvas);
        if renderable {
            render_world_map_surface(frame, app, canvas);
        }
        return;
    }
    let block = hud_block(titles(app).smithy);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width > 0 && inner.height > 0 {
        app.world_pane_visible = true;
        render_world_map_surface(frame, app, inner);
    }
}

fn render_research_plotline(frame: &mut Frame, app: &mut App, area: Rect) {
    use crate::ui::viz::research_plot;
    let dim = Style::new().fg(crate::ui::hud::HUD_DIM);
    let st = &app.loop_ctl;
    if st.started_ms == 0 {
        frame.render_widget(
            Paragraph::new("no research run yet: /loop starts one").style(dim),
            Rect { height: 1, ..area },
        );
        return;
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let until = if app.loop_active() {
        now_ms
    } else {
        st.updated_ms.max(st.started_ms)
    };
    let elapsed = until.saturating_sub(st.started_ms);
    let discoveries = research_plot::discoveries(st);
    let run = st.id.clone();
    let reveal = app.research_plot.observe(
        &run,
        discoveries.len(),
        std::time::Instant::now(),
        app.visual_motion,
    );
    let art = Rect {
        height: area.height.saturating_sub(1),
        ..area
    };
    let (columns, rows) = match app.viewer.dot_geometry(art) {
        Some(geometry) => (geometry.grid_width, geometry.grid_height),
        None => (usize::from(art.width), usize::from(art.height)),
    };
    let image = std::sync::Arc::new(research_plot::compose(
        &discoveries,
        elapsed,
        columns,
        rows,
        reveal,
    ));
    use std::hash::{Hash, Hasher};
    let mut tag = std::collections::hash_map::DefaultHasher::new();
    ("research-plotline", &run).hash(&mut tag);
    paint_dot_frame(frame, app, art, &image, tag.finish());
    let start = research_plot::offset_label(0);
    let frontier = research_plot::offset_label(elapsed);
    let gap = usize::from(area.width).saturating_sub(start.len() + frontier.len());
    frame.render_widget(
        Paragraph::new(format!("{start}{}{frontier}", " ".repeat(gap))).style(dim),
        Rect::new(area.x, art.bottom(), area.width, 1),
    );
}

fn render_research_stage(frame: &mut Frame, app: &mut App, area: Rect) {
    use crate::drive::research_workspace::{Action, Place};
    let glass = crate::ui::glass::active();
    let inner = if glass {
        let slots = render_stage_glass_chrome(
            frame,
            app,
            area,
            3,
            "STAGE · RESEARCH",
            if app.research.expanded {
                "expanded · z"
            } else {
                "z expand"
            },
            false,
            None,
        );
        slots.content
    } else {
        let block = hud_block(" Research · Realm workspace ");
        let inner = block.inner(area);
        frame.render_widget(block, area);
        inner
    };
    let context = app.refresh_research();
    let map_width = if glass {
        0
    } else {
        app.realm.research_rail_width(inner)
    };
    let mut body = Rect::new(
        inner.x,
        inner.y,
        inner.width.saturating_sub(map_width),
        inner.height,
    );
    if body.height >= 16 && body.width >= 30 {
        let plot_h = (body.height * 2 / 5).clamp(7, 16);
        render_research_plotline(
            frame,
            app,
            Rect {
                height: plot_h,
                ..body
            },
        );
        body.y += plot_h;
        body.height -= plot_h;
    }
    let hits =
        crate::drive::research_workspace::view::render(frame, &mut app.research, body, &context);
    app.world_buttons.extend(
        hits.into_iter()
            .map(|(rect, action)| (rect, WorldButton::Research(action))),
    );
    if map_width > 0 {
        let map = Rect::new(
            body.right() + 1,
            inner.y + 1,
            map_width - 1,
            12.min(inner.height.saturating_sub(2)),
        );
        app.world_pane_visible = true;
        render_world_map_surface(frame, app, map);
        let rail = ResearchRail {
            selected: app.research.place as usize,
            active: app.research.active_places,
            entry: app.research.selected_entry().map(|entry| ResearchEntry {
                state: entry.state.label(),
                color: crate::drive::research_workspace::view::state_color(entry.state),
                title: entry.title.clone(),
                summary: entry.summary.clone(),
            }),
        };
        let hits = app
            .realm
            .draw_research_rail(frame, map, inner.bottom(), &rail);
        app.world_buttons.extend(hits.places.into_iter().map(|(rect, index)| {
            (
                rect,
                WorldButton::Research(Action::Place(Place::ALL[index])),
            )
        }));
        if let Some(inspect) = hits.inspect {
            app.world_buttons
                .push((inspect, WorldButton::Research(Action::Inspect)));
        }
    }
}

fn render_world_map_surface(frame: &mut Frame, app: &mut App, area: Rect) {
    let adventure = app.realm.live_adventure_view();
    let facts = stage_facts(app);
    if app
        .realm
        .draw_world_map(frame, area, &facts, &mut app.viewer)
    {
        if !adventure {
            render_hammertime_mascot(frame, app, area);
        }
    } else {
        crate::ui::viz::cartridge_viz::shelf(frame, area, app);
    }
}

fn render_hammertime_mascot(_frame: &mut Frame, _app: &mut App, _area: Rect) {
    // Legacy Hammertime sprite overlays are retired from the Glass UI.
}

fn render_hammertime_one(frame: &mut Frame, app: &mut App, area: Rect, right_lead: bool) {
    let t = app.started.elapsed().as_secs_f32();
    let side = crate::ui::viz::loop_viz::hammertime_plate_side(area.width, area.height);
    let x = if right_lead {
        area.x + area.width.saturating_sub(side.saturating_add(1))
    } else {
        area.x.saturating_add(1)
    };
    let y = area.y + area.height.saturating_sub(side.saturating_add(1));
    let box_area = Rect::new(x, y, side, side);
    paint_lead_hammer(frame, app, box_area, t);
}

fn paint_lead_hammer(frame: &mut Frame, app: &mut App, box_area: Rect, t: f32) {
    if let Some(frame_path) = crate::ui::viz::loop_viz::mascot_frame(t)
        && paint_world_overlay_dots(frame, box_area, frame_path)
    {
        return;
    }
    paint_static_hammer(frame, app, box_area, t, false);
}

fn paint_static_hammer(frame: &mut Frame, _app: &mut App, box_area: Rect, t: f32, twin: bool) {
    let asset = if twin {
        crate::ui::viz::loop_viz::hammertime_twin_asset(t)
    } else {
        crate::ui::viz::loop_viz::hammertime_asset(t)
    };
    let path = crate::platform::runtime_paths::cockpit_dir().join(asset);
    let _ = paint_world_overlay_dots(frame, box_area, &path);
}

fn paint_world_overlay_dots(frame: &mut Frame, area: Rect, path: &std::path::Path) -> bool {
    if area.width == 0 || area.height == 0 {
        return false;
    }
    let Some(image) = crate::ui::term::art::colored_image_braille(
        path,
        area.width as usize,
        area.height as usize,
    ) else {
        return false;
    };
    crate::ui::scryglass::Scryglass::paint_image(frame, area, &image);
    true
}

fn paint_dot_frame(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    image: &std::sync::Arc<crate::ui::term::art::ColoredBrailleImage>,
    scene_tag: u64,
) {
    paint_dot_image(
        frame,
        &mut app.viewer,
        app.tools.current_workspace(),
        app.realm.interior_tag(),
        area,
        image,
        scene_tag,
    );
}

pub(crate) fn paint_dot_image(
    frame: &mut Frame,
    viewer: &mut Viewer,
    workspace: &std::path::Path,
    interior: Option<u8>,
    area: Rect,
    image: &std::sync::Arc<crate::ui::term::art::ColoredBrailleImage>,
    scene_tag: u64,
) {
    if let Some(geometry) = viewer.dot_geometry(area) {
        use std::hash::{Hash, Hasher};
        let mut scene = std::collections::hash_map::DefaultHasher::new();
        scene_tag.hash(&mut scene);
        workspace.hash(&mut scene);
        interior.hash(&mut scene);
        if viewer.render_world_dots(
            frame,
            area,
            scene.finish(),
            geometry,
            std::sync::Arc::clone(image),
        ) {
            return;
        }
    }
    let bg = ratatui::style::Color::Rgb(5, 8, 12);
    let buf = frame.buffer_mut();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_bg(bg);
            }
        }
    }
    if image.width > usize::from(area.width) || image.height > usize::from(area.height) {
        let width = usize::from(area.width);
        let height = usize::from(area.height);
        let cells = (0..height)
            .flat_map(|y| {
                (0..width).map(move |x| {
                    image
                        .cell(x * image.width / width, y * image.height / height)
                        .unwrap_or_default()
                })
            })
            .collect();
        let coarse = crate::ui::term::art::ColoredBrailleImage {
            width,
            height,
            cells,
        };
        crate::ui::scryglass::Scryglass::paint_image(frame, area, &coarse);
    } else {
        crate::ui::scryglass::Scryglass::paint_image(frame, area, image);
    }
}

fn render_lifecycle_stage(frame: &mut Frame, app: &mut App, area: Rect) {
    let Some((kind, label, started)) = app
        .lifecycle_ceremony
        .as_ref()
        .map(|ceremony| (ceremony.kind, ceremony.label.clone(), ceremony.started))
    else {
        return;
    };
    let block = hud_block(kind.title());
    let inner = block.inner(area);
    let (scene_area, footer_area) = visual_panel_body(inner);
    frame.render_widget(block, area);
    if scene_area.width > 0
        && scene_area.height > 0
        && crate::drive::comp_mode::ambient_stage_sim_allowed()
    {
        let mut fine = false;
        let art_area = Rect {
            height: scene_area.height.saturating_sub(2),
            ..scene_area
        };
        if let Some(geometry) = app.viewer.dot_geometry(art_area)
            && let Some(status) =
                crate::ui::viz::lifecycle_viz::journey_status_rows(kind, &label, scene_area.width)
            && let Some(image) = crate::stage::knight_journey::try_image(
                kind,
                &label,
                started.elapsed().as_secs_f32(),
                geometry.grid_width,
                geometry.grid_height,
                app.visual_motion,
            )
        {
            use std::hash::{Hash, Hasher};
            let mut tag = std::collections::hash_map::DefaultHasher::new();
            ("journey", kind as u8, &label).hash(&mut tag);
            paint_dot_frame(frame, app, art_area, &image, tag.finish());
            let status_area = Rect::new(scene_area.x, art_area.bottom(), scene_area.width, 2);
            frame.render_widget(Paragraph::new(status), status_area);
            fine = true;
        }
        if !fine {
            let scene = crate::ui::viz::lifecycle_viz::render(
                kind,
                &label,
                started.elapsed().as_secs_f32(),
                scene_area.width,
                scene_area.height,
                app.visual_motion,
            );
            frame.render_widget(Paragraph::new(scene), scene_area);
        }
        render_hammertime_mascot(frame, app, scene_area);
    }
    if let Some(footer_area) = footer_area {
        render_panel_back(frame, app, footer_area);
    }
}

fn render_raytrace_stage(frame: &mut Frame, app: &mut App, area: Rect) {
    if crate::ui::glass::active() {
        app.world_buttons.clear();
        let canvas = if area.width > 2 {
            Rect::new(area.x + 1, area.y, area.width - 1, area.height)
        } else {
            area
        };
        render_borderless_orrery(frame, app, canvas);
        return;
    }
    let block = hud_block(titles(app).raytrace);
    let inner = block.inner(area);
    let (scene_area, footer_area) = visual_panel_body(inner);
    frame.render_widget(block, area);
    if scene_area.width > 0
        && scene_area.height > 0
        && crate::drive::comp_mode::ambient_stage_sim_allowed()
    {
        let scene = raytrace::render(
            app.started.elapsed().as_secs_f32(),
            scene_area.width,
            scene_area.height,
        );
        frame.render_widget(Paragraph::new(scene), scene_area);
    }
    if let Some(footer_area) = footer_area {
        render_panel_back(frame, app, footer_area);
    }
}

fn render_loop_stage(frame: &mut Frame, app: &mut App, area: Rect) {
    // Legacy green Braille trench-run & Hammertime stage is retired: keep the
    // borderless lower-right Orrery unobstructed while a loop runs.
    app.world_buttons.clear();
    let canvas = if area.width > 2 {
        Rect::new(area.x + 1, area.y, area.width - 1, area.height)
    } else {
        area
    };
    let renderable = canvas.width >= 12 && canvas.height >= 5;
    app.scryglass.set_stage_visibility(true, renderable);
    app.world_pane_visible = renderable;
    app.orrery_borderless_area = Some(canvas);
    if renderable {
        render_world_map_surface(frame, app, canvas);
    }
}

fn render_rl_stage(frame: &mut Frame, app: &mut App, area: Rect) {
    let live =
        stage_live_route_title_allowed().then(|| crate::ui::viz::rl_viz::title(&app.tools.rl()));
    if crate::ui::glass::active() {
        let meta = live
            .as_deref()
            .map(str::trim)
            .and_then(|s| s.strip_prefix("reinforce · ").or(Some(s)))
            .unwrap_or("idle");
        let slots = render_stage_glass_chrome(
            frame,
            app,
            area,
            5,
            "STAGE · REINFORCE",
            meta,
            true,
            None,
        );
        if let Some(sub) = slots.sub_row {
            render_glass_rl_view_tabs(frame, app, sub);
        }
        if slots.content.width > 0 && slots.content.height > 0 {
            let scene = crate::ui::viz::rl_viz::render_view(
                &app.tools.rl(),
                app.rl_view,
                app.started.elapsed().as_secs_f32(),
                slots.content.width,
                slots.content.height,
            );
            frame.render_widget(Paragraph::new(scene).style(panel_style()), slots.content);
        }
        if let Some(footer) = slots.footer {
            render_glass_inline_actions(
                frame,
                app,
                footer,
                "1/2/3 views · ←/→",
                &[("Close", WorldButton::Back)],
            );
        }
        return;
    }
    let title = stage_route_title(
        titles(app).reinforce_prefix,
        live.as_deref().map(str::trim),
        titles(app).reinforce_suffix,
    );
    let block = hud_block(title.as_str());
    let inner = block.inner(area);
    let (scene_area, footer_area) = visual_panel_body(inner);
    frame.render_widget(block, area);
    let (tabs_area, evidence_area) = if scene_area.height >= 2 {
        let rows = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).split(scene_area);
        (Some(rows[0]), rows[1])
    } else {
        (None, scene_area)
    };
    if let Some(tabs_area) = tabs_area {
        render_rl_view_tabs(frame, app, tabs_area);
    }
    if evidence_area.width > 0 && evidence_area.height > 0 {
        let scene = crate::ui::viz::rl_viz::render_view(
            &app.tools.rl(),
            app.rl_view,
            app.started.elapsed().as_secs_f32(),
            evidence_area.width,
            evidence_area.height,
        );
        frame.render_widget(Paragraph::new(scene).style(panel_style()), evidence_area);
    }
    if let Some(footer_area) = footer_area {
        render_scene_caption(
            frame,
            app,
            footer_area,
            Line::from(Span::styled(
                "1 branch · 2 research · 3 sankey · ←/→",
                Style::new().fg(crate::ui::hud::HUD_DIM),
            )),
            &[("Back", WorldButton::Back)],
        );
    }
}

fn render_rl_view_tabs(frame: &mut Frame, app: &mut App, area: Rect) {
    let mut spans = Vec::new();
    let mut x = area.x;
    for (index, view) in crate::ui::viz::rl_viz::RlView::ALL
        .iter()
        .copied()
        .enumerate()
    {
        let label = format!("{} {}", index + 1, view.label());
        let width = label.chars().count().saturating_add(2) as u16;
        let gap = u16::from(index > 0);
        if x.saturating_add(gap).saturating_add(width) > area.x + area.width {
            break;
        }
        if gap > 0 {
            spans.push(Span::raw(" "));
            x = x.saturating_add(1);
        }
        let selected = view == app.rl_view;
        let bracket = if selected {
            Style::new().fg(crate::ui::hud::HUD_PHOSPHOR)
        } else {
            Style::new().fg(crate::ui::hud::HUD_DIM)
        };
        let text = if selected {
            Style::new()
                .fg(crate::ui::hud::HUD_PHOSPHOR)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(crate::ui::hud::HUD_TEXT)
        };
        app.world_buttons.push((
            Rect {
                x,
                y: area.y,
                width,
                height: 1,
            },
            WorldButton::RlView(view),
        ));
        spans.push(Span::styled("[", bracket));
        spans.push(Span::styled(label, text));
        spans.push(Span::styled("]", bracket));
        x = x.saturating_add(width);
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn render_agent_graph_stage(frame: &mut Frame, app: &mut App, area: Rect) {
    let live = stage_live_route_title_allowed().then(crate::ui::viz::graph_viz::title);
    if crate::ui::glass::active() {
        let meta = live
            .as_deref()
            .map(str::trim)
            .and_then(|s| s.strip_prefix("round table · ").or(Some(s)))
            .unwrap_or("idle");
        let slots = render_stage_glass_chrome(
            frame,
            app,
            area,
            6,
            "STAGE · GRAPH",
            meta,
            false,
            None,
        );
        if slots.content.width > 0
            && slots.content.height > 0
            && crate::drive::comp_mode::ambient_stage_sim_allowed()
        {
            let scene = crate::ui::viz::graph_viz::render(
                app.started.elapsed().as_secs_f32(),
                slots.content.width,
                slots.content.height,
            );
            frame.render_widget(Paragraph::new(scene).style(panel_style()), slots.content);
        }
        if let Some(footer) = slots.footer {
            render_glass_inline_actions(
                frame,
                app,
                footer,
                "/graph list · /graph run",
                &[("Close", WorldButton::Back)],
            );
        }
        return;
    }
    let title = stage_route_title(
        titles(app).roundtable_prefix,
        live.as_deref().map(str::trim),
        titles(app).dynamic_suffix,
    );
    let block = hud_block(title.as_str());
    let inner = block.inner(area);
    let (scene_area, footer_area) = visual_panel_body(inner);
    frame.render_widget(block, area);
    if scene_area.width > 0
        && scene_area.height > 0
        && crate::drive::comp_mode::ambient_stage_sim_allowed()
    {
        let scene = crate::ui::viz::graph_viz::render(
            app.started.elapsed().as_secs_f32(),
            scene_area.width,
            scene_area.height,
        );
        frame.render_widget(Paragraph::new(scene).style(panel_style()), scene_area);
    }
    if let Some(footer_area) = footer_area {
        render_panel_back(frame, app, footer_area);
    }
}

fn render_observatory_stage(frame: &mut Frame, app: &mut App, area: Rect) {
    let live = stage_live_route_title_allowed().then(|| app.observatory.title());
    let glass = crate::ui::glass::active();
    let inner = if glass {
        let meta = live
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.contains("cannot read"))
            .unwrap_or("telemetry");
        let slots = render_stage_glass_chrome(
            frame,
            app,
            area,
            4,
            "STAGE · OBSERVATORY",
            meta,
            false,
            None,
        );
        if let Some(footer) = slots.footer {
            render_glass_inline_actions(
                frame,
                app,
                footer,
                "/observatory campaign · open",
                &[("Close", WorldButton::Back)],
            );
        }
        slots.content
    } else {
        let title = stage_route_title(
            titles(app).observatory_prefix,
            live.as_deref().map(str::trim),
            titles(app).dynamic_suffix,
        );
        let block = hud_block(title.as_str());
        let inner = block.inner(area);
        frame.render_widget(block, area);
        inner
    };
    if !crate::drive::comp_mode::ambient_stage_sim_allowed() {
        return;
    }
    let mut catalog_area = inner;
    if inner.height >= 10 && inner.width >= 38 {
        let rows = Layout::vertical([Constraint::Length(4), Constraint::Min(1)]).split(inner);
        let backplane = app.tools.backplane();
        let surfaces = backplane.surfaces();
        let routes = backplane.routes();
        let leases = backplane.leases();
        let clerk = app.tools.clerk().status();
        let resolved = app
            .last_turn_outcome
            .as_ref()
            .and_then(|outcome| outcome.resolved_model_revision.as_ref())
            .map(|revision| short_backplane_id(&revision.0))
            .unwrap_or_else(|| "none".to_string());
        let sources = app
            .last_turn_outcome
            .as_ref()
            .map(|outcome| {
                outcome
                    .context_source_ids
                    .iter()
                    .take(3)
                    .map(|source| short_backplane_id(source))
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .filter(|sources| !sources.is_empty())
            .unwrap_or_else(|| "none".to_string());
        let review = app.atlas.status().review_count;
        let text = format!(
            "BACKPLANE  surfaces {} · routes {} · leases {}\n\
             BINDING    model {resolved} · context {sources}\n\
             GROWTH     /rl policy · /conductor adapters · review {review} · clerk {} q{}",
            surfaces.len(),
            routes.len(),
            leases.len(),
            clerk.health.label(),
            clerk.queue_depth,
        );
        let header_para = Paragraph::new(text).style(dim_panel_style());
        if glass {
            frame.render_widget(header_para, rows[0]);
        } else {
            frame.render_widget(
                header_para.block(Block::default().borders(Borders::BOTTOM)),
                rows[0],
            );
        }
        catalog_area = rows[1];
    }
    crate::app::observatory::render(
        frame,
        &mut app.observatory,
        catalog_area,
        app.started.elapsed().as_secs_f32(),
    );
}

fn short_backplane_id(value: &str) -> String {
    let mut chars = value.chars();
    let head = chars.by_ref().take(18).collect::<String>();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn render_quest_stage(frame: &mut Frame, app: &mut App, area: Rect) {
    if crate::ui::glass::active() {
        app.world_buttons.clear();
        let canvas = if area.width > 2 {
            Rect::new(area.x + 1, area.y, area.width - 1, area.height)
        } else {
            area
        };
        render_borderless_orrery(frame, app, canvas);
        return;
    }
    let block = hud_block(titles(app).quest_board);
    let inner = block.inner(area);
    let (body, footer) = visual_panel_body(inner);
    frame.render_widget(block, area);
    if !crate::drive::comp_mode::ambient_stage_sim_allowed() {
        if let Some(footer) = footer {
            render_panel_back(frame, app, footer);
        }
        return;
    }
    let source = app.quest_stage.as_ref();
    let goal = app
        .goal
        .as_ref()
        .map(|goal| {
            goal.text
                .chars()
                .take(body.width.saturating_sub(7) as usize)
                .collect::<String>()
        })
        .unwrap_or_else(|| "none".to_string());
    let status = format!("goal · {goal}   loop · {:?}", app.loop_ctl.status);
    let content = source.map_or_else(
        || "No quest trace is open. Use /quest sample or /quest after a thinking turn.".to_string(),
        |quest| {
            let width = body.width.max(20) as usize;
            let chart = if quest.lexicon {
                crate::stage::questmap::render_lexicon(&quest.label, &quest.trace, width)
            } else {
                crate::stage::questmap::render_trace(
                    &quest.label,
                    &quest.trace,
                    quest.theme.as_deref(),
                    width,
                )
            };
            format!("{status}\n{chart}")
        },
    );
    frame.render_widget(Paragraph::new(content).style(panel_style()), body);
    if let Some(footer) = footer {
        render_panel_back(frame, app, footer);
    }
}

fn render_assets_stage(frame: &mut Frame, app: &mut App, area: Rect) {
    use crate::ui::hud::{HUD_DIM, HUD_GOLD, HUD_TEXT};
    use crate::ui::scryglass::StageCopyTarget;

    app.world_buttons.clear();
    let selected = app.scryglass.selected_media(&app.media);
    if crate::ui::glass::active() {
        let chip_label = selected.map(|index| app.media[index].label().to_string());
        let chip_spec = selected.and_then(|index| {
            chip_label
                .as_deref()
                .map(|lbl| (index, app.media.len(), lbl, WorldButton::AssetSelect(index)))
        });
        let meta = if app.media.is_empty() {
            "0 items".to_string()
        } else {
            format!("{} indexed", app.media.len())
        };
        let slots = render_stage_glass_chrome(
            frame,
            app,
            area,
            7,
            "PALANTIR · ARTIFACTS",
            &meta,
            selected.is_some(),
            chip_spec,
        );
        let body = slots.content;
        app.scryglass
            .set_stage_visibility(true, body.width > 0 && body.height > 0);
        if body.width == 0 || body.height == 0 {
            return;
        }
        let Some(selected) = selected else {
            frame.render_widget(
                Paragraph::new(vec![
                    Line::from(Span::styled(
                        "◈ No staged artifacts yet.",
                        Style::new().fg(ratatui::style::Color::Rgb(158, 214, 236)),
                    )),
                    Line::from(""),
                    Line::from("Images, diagrams, videos, and documents gather here."),
                    Line::from("Use /open <path> or /show <path> to mount an artifact."),
                ])
                .style(dim_panel_style())
                .wrap(Wrap { trim: false }),
                body,
            );
            return;
        };
        if let Some(sub) = slots.sub_row {
            let card = &app.media[selected];
            let (copy_label, target) = if card.is_image() && card.source().is_some() {
                ("Copy image", StageCopyTarget::Image)
            } else if card.is_video() {
                ("Copy path", StageCopyTarget::Location)
            } else if card.local_path().is_some() {
                ("Copy text", StageCopyTarget::Text)
            } else {
                ("Copy URL", StageCopyTarget::Location)
            };
            let mut actions = vec![
                ("View", WorldButton::AssetSelect(selected)),
                (copy_label, WorldButton::AssetCopy(target)),
            ];
            if target != StageCopyTarget::Location {
                actions.push(("Path", WorldButton::AssetCopy(StageCopyTarget::Location)));
            }
            actions.push(("Open", WorldButton::AssetOpenExternal));
            render_glass_inline_actions(frame, app, sub, "↑↓ select", &actions);
        }
        let row_height = if body.height >= 4 { 2 } else { 1 };
        let visible = (body.height / row_height).max(1) as usize;
        let start = selected
            .saturating_sub(visible / 2)
            .min(app.media.len().saturating_sub(visible));
        for (offset, card) in app.media.iter().skip(start).take(visible).enumerate() {
            let index = start + offset;
            let row = Rect::new(
                body.x,
                body.y + offset as u16 * row_height,
                body.width,
                row_height.min(body.height.saturating_sub(offset as u16 * row_height)),
            );
            let is_selected = index == selected;
            let prefix_style = if is_selected {
                Style::new()
                    .fg(ratatui::style::Color::Rgb(126, 224, 246))
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(HUD_DIM)
            };
            let name_style = if is_selected {
                Style::new()
                    .fg(ratatui::style::Color::Rgb(236, 248, 255))
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(HUD_TEXT)
            };
            let head = truncate_control_value(
                &format!("{} · {}", card.kind_label(), card.label()),
                row.width.saturating_sub(6) as usize,
            );
            let mut lines = vec![Line::from(vec![
                Span::styled(
                    format!("{} {:02} ", if is_selected { "▸" } else { " " }, index + 1),
                    prefix_style,
                ),
                Span::styled(head, name_style),
            ])];
            if row.height > 1 {
                lines.push(Line::from(Span::styled(
                    truncate_control_value(
                        &format!("     {}", card.location_label()),
                        row.width as usize,
                    ),
                    Style::new().fg(HUD_DIM),
                )));
            }
            frame.render_widget(Paragraph::new(lines), row);
            app.world_buttons
                .push((row, WorldButton::AssetSelect(index)));
        }
        return;
    }
    let title = match selected {
        Some(index) => format!(
            " Wizard's Tower · Assets {}/{} ",
            index + 1,
            app.media.len()
        ),
        None => " Wizard's Tower · Assets ".into(),
    };
    let title = truncate_control_value(&title, area.width.saturating_sub(2) as usize);
    let block = hud_block(title.as_str());
    let inner = block.inner(area);
    let (body, footer) = visual_panel_body(inner);
    frame.render_widget(block, area);
    app.scryglass
        .set_stage_visibility(true, body.width > 0 && body.height > 0);

    if let Some(footer) = footer {
        render_scene_caption(
            frame,
            app,
            footer,
            Line::from(Span::styled(
                "↑↓ select · Enter view",
                Style::new().fg(HUD_DIM),
            )),
            &[("Tower", WorldButton::Tower), ("Back", WorldButton::Back)],
        );
    }
    if body.width == 0 || body.height == 0 {
        return;
    }
    let Some(selected) = selected else {
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(Span::styled(
                    "◉ The palantir is quiet.",
                    Style::new().fg(HUD_GOLD),
                )),
                Line::from(""),
                Line::from("Images, graphs, videos and reports gather here."),
                Line::from("Open an asset to inspect, copy or share it."),
                Line::from(""),
                Line::from("Use /show <path> to add a local file."),
            ])
            .style(dim_panel_style())
            .wrap(Wrap { trim: false }),
            body,
        );
        return;
    };

    let header_height = u16::from(body.height >= 4);
    let action_height = u16::from(body.height >= 2);
    let regions = Layout::vertical([
        Constraint::Length(header_height),
        Constraint::Min(1),
        Constraint::Length(action_height),
    ])
    .split(body);
    if header_height > 0 {
        frame.render_widget(
            Paragraph::new("◉ PALANTIR · choose a vision to bring into focus")
                .style(Style::new().fg(HUD_GOLD)),
            regions[0],
        );
    }
    let list = regions[1];
    let row_height = if list.height >= 4 { 2 } else { 1 };
    let visible = (list.height / row_height).max(1) as usize;
    let start = selected
        .saturating_sub(visible / 2)
        .min(app.media.len().saturating_sub(visible));
    for (offset, card) in app.media.iter().skip(start).take(visible).enumerate() {
        let index = start + offset;
        let row = Rect::new(
            list.x,
            list.y + offset as u16 * row_height,
            list.width,
            row_height.min(list.height.saturating_sub(offset as u16 * row_height)),
        );
        let is_selected = index == selected;
        let style = if is_selected {
            Style::new().fg(HUD_GOLD).add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(HUD_TEXT)
        };
        let label = format!(
            "{} {} · {}",
            if is_selected { "▸" } else { " " },
            card.kind_label(),
            card.label()
        );
        let mut lines = vec![Line::from(Span::styled(
            truncate_control_value(&label, row.width as usize),
            style,
        ))];
        if row.height > 1 {
            lines.push(Line::from(Span::styled(
                truncate_control_value(&format!("  {}", card.location_label()), row.width as usize),
                Style::new().fg(HUD_DIM),
            )));
        }
        frame.render_widget(Paragraph::new(lines), row);
        app.world_buttons
            .push((row, WorldButton::AssetSelect(index)));
    }
    if action_height > 0 {
        let card = &app.media[selected];
        let (copy_label, target) = if card.is_image() && card.source().is_some() {
            ("Copy image", StageCopyTarget::Image)
        } else if card.is_video() {
            ("Copy path", StageCopyTarget::Location)
        } else if card.local_path().is_some() {
            ("Copy text", StageCopyTarget::Text)
        } else {
            ("Copy URL", StageCopyTarget::Location)
        };
        let copy_label =
            if unicode_width::UnicodeWidthStr::width(copy_label) + 4 > regions[2].width as usize {
                "Copy"
            } else {
                copy_label
            };
        let actions = [
            (copy_label, WorldButton::AssetCopy(target)),
            ("Path", WorldButton::AssetCopy(StageCopyTarget::Location)),
            ("Open", WorldButton::AssetOpenExternal),
        ];
        let mut used = 1usize;
        let shown = actions
            .into_iter()
            .filter(|(label, _)| *label != "Path" || target != StageCopyTarget::Location)
            .take_while(|(label, _)| {
                used += unicode_width::UnicodeWidthStr::width(*label) + 3;
                used <= regions[2].width as usize
            })
            .collect::<Vec<_>>();
        render_scene_caption(frame, app, regions[2], Line::from(""), &shown);
    }
}

fn render_vault_stage(frame: &mut Frame, app: &mut App, area: Rect) {
    let glass = crate::ui::glass::active();
    if !app.atlas.enabled() {
        let (body, footer) = if glass {
            let sel = app.scryglass.selected_media(&app.media);
            let chip_label = sel.map(|idx| app.media[idx].label().to_string());
            let chip_spec = sel.and_then(|idx| {
                chip_label
                    .as_deref()
                    .map(|lbl| (idx, app.media.len(), lbl, WorldButton::AssetSelect(idx)))
            });
            let slots = render_stage_glass_chrome(
                frame,
                app,
                area,
                2,
                "STAGE · VAULT · ARTIFACTS",
                &format!("{} items", app.media.len()),
                false,
                chip_spec,
            );
            (slots.content, None)
        } else {
            let title = titles(app).vault;
            let block = hud_block(title);
            let inner = block.inner(area);
            let (body, footer) = visual_panel_body(inner);
            frame.render_widget(block, area);
            (body, footer)
        };
        if !crate::drive::comp_mode::ambient_stage_sim_allowed() {
            if let Some(footer) = footer {
                render_panel_back(frame, app, footer);
            }
            return;
        }
        if app.media.is_empty() {
            frame.render_widget(
                Paragraph::new(crate::ui::views::status_view::empty_artifacts_text())
                    .style(dim_panel_style()),
                body,
            );
        } else {
            let lines = crate::ui::views::artifacts_view::artifact_lines(
                &app.media,
                app.media_scroll,
                body.height,
            );
            frame.render_widget(Paragraph::new(lines).style(panel_style()), body);
        }
        if let Some(footer) = footer {
            render_panel_back(frame, app, footer);
        }
        return;
    }

    let status = app.atlas.status();
    if glass {
        let show_chip = app.atlas_view.lane == crate::knowledge::atlas::AtlasLane::Artifacts
            && !app.media.is_empty();
        let sel = show_chip
            .then(|| app.scryglass.selected_media(&app.media))
            .flatten();
        let chip_label = sel.map(|idx| app.media[idx].label().to_string());
        let chip_spec = sel.and_then(|idx| {
            chip_label
                .as_deref()
                .map(|lbl| (idx, app.media.len(), lbl, WorldButton::AssetSelect(idx)))
        });
        let meta = format!("{} · {} review", status.health.label(), status.review_count);
        let slots = render_stage_glass_chrome(
            frame,
            app,
            area,
            2,
            "LIVING ATLAS",
            &meta,
            true,
            chip_spec,
        );
        if !crate::drive::comp_mode::ambient_stage_sim_allowed() {
            return;
        }
        if let Some(sub) = slots.sub_row {
            let tabs = crate::knowledge::atlas::AtlasLane::ALL
                .iter()
                .enumerate()
                .flat_map(|(index, lane)| {
                    let selected = *lane == app.atlas_view.lane;
                    let style = if selected {
                        Style::new()
                            .fg(ratatui::style::Color::Rgb(245, 200, 108))
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::new().fg(ratatui::style::Color::Rgb(132, 160, 182))
                    };
                    let mut spans = vec![Span::styled(lane.label(), style)];
                    if index + 1 < crate::knowledge::atlas::AtlasLane::ALL.len() {
                        spans.push(Span::styled(
                            " · ",
                            Style::new().fg(ratatui::style::Color::Rgb(68, 92, 110)),
                        ));
                    }
                    spans
                })
                .collect::<Vec<_>>();
            frame.render_widget(Paragraph::new(Line::from(tabs)), sub);
        }
        if slots.content.width > 0 && slots.content.height > 0 {
            render_atlas_content(frame, app, slots.content);
        }
        if let Some(footer) = slots.footer {
            render_glass_inline_actions(
                frame,
                app,
                footer,
                "←→ lane · ↑↓ item · Esc close",
                &[("Close", WorldButton::Back)],
            );
        }
        return;
    }

    let title = format!(
        " Realm / Living Atlas · {} · Review {} ",
        status.health.label(),
        status.review_count
    );
    let block = hud_block(title);
    let inner = block.inner(area);
    let (body, footer) = visual_panel_body(inner);
    frame.render_widget(block, area);
    if !crate::drive::comp_mode::ambient_stage_sim_allowed() {
        if let Some(footer) = footer {
            render_panel_back(frame, app, footer);
        }
        return;
    }

    if body.width > 0 && body.height > 0 {
        let rows = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).split(body);
        let tabs = crate::knowledge::atlas::AtlasLane::ALL
            .iter()
            .enumerate()
            .flat_map(|(index, lane)| {
                let selected = *lane == app.atlas_view.lane;
                let style = if selected {
                    Style::new()
                        .fg(crate::ui::hud::HUD_GOLD)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::new().fg(crate::ui::hud::HUD_DIM)
                };
                let mut spans = vec![Span::styled(format!(" {} ", lane.label()), style)];
                if index + 1 < crate::knowledge::atlas::AtlasLane::ALL.len() {
                    spans.push(Span::styled("│", Style::new().fg(crate::ui::hud::HUD_DIM)));
                }
                spans
            })
            .collect::<Vec<_>>();
        frame.render_widget(Paragraph::new(Line::from(tabs)), rows[0]);
        render_atlas_content(frame, app, rows[1]);
    }
    if let Some(footer) = footer {
        render_panel_back(frame, app, footer);
    }
}

#[cfg(test)]
pub(crate) fn render_vault_for_test(frame: &mut Frame, app: &mut App, area: Rect) {
    render_vault_stage(frame, app, area);
}

fn render_atlas_content(frame: &mut Frame, app: &mut App, area: Rect) {
    if app.atlas_view.lane == crate::knowledge::atlas::AtlasLane::Artifacts {
        if app.media.is_empty() {
            frame.render_widget(
                Paragraph::new(crate::ui::views::status_view::empty_artifacts_text())
                    .style(dim_panel_style()),
                area,
            );
        } else {
            let lines = crate::ui::views::artifacts_view::artifact_lines(
                &app.media,
                app.media_scroll,
                area.height,
            );
            frame.render_widget(Paragraph::new(lines).style(panel_style()), area);
        }
        return;
    }

    let query = (!app.atlas_view.query.is_empty()).then_some(app.atlas_view.query.as_str());
    let items = app.atlas.list(app.atlas_view.lane, query);
    if items.is_empty() {
        let message = match app.atlas_view.lane {
            crate::knowledge::atlas::AtlasLane::Review => {
                "Review is clear.\nModel proposals remain inert until accepted."
            }
            crate::knowledge::atlas::AtlasLane::Shared => {
                "No explicitly promoted shared knowledge.\nSharing is never automatic."
            }
            _ if query.is_some() => "No Atlas items match this search.",
            _ => "No reviewed Atlas knowledge in this lane.",
        };
        frame.render_widget(
            Paragraph::new(message)
                .style(dim_panel_style())
                .wrap(Wrap { trim: false }),
            area,
        );
        return;
    }
    app.atlas_view.selected = app.atlas_view.selected.min(items.len().saturating_sub(1));
    let selected = app.atlas_view.selected;
    let list = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let marker = if index == selected { "▸" } else { " " };
            let state = format!("{:?}", item.lifecycle).to_ascii_lowercase();
            let content = truncate_control_value(
                &item.content.replace('\n', " "),
                area.width.saturating_sub(20) as usize,
            );
            Line::from(vec![
                Span::styled(
                    format!("{marker} {:<11}", item.kind.label()),
                    if index == selected {
                        Style::new()
                            .fg(crate::ui::hud::HUD_BLUE)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::new().fg(crate::ui::hud::HUD_DIM)
                    },
                ),
                Span::raw(content),
                Span::styled(
                    format!(" · {state}"),
                    Style::new().fg(crate::ui::hud::HUD_DIM),
                ),
            ])
        })
        .collect::<Vec<_>>();
    let detail = atlas_detail_lines(&items[selected], query);

    if area.height < 7 {
        frame.render_widget(Paragraph::new(list).style(panel_style()), area);
    } else if area.width >= 70 {
        let columns = Layout::horizontal([Constraint::Percentage(43), Constraint::Percentage(57)])
            .split(area);
        if crate::ui::glass::active() {
            let left_col = Rect::new(
                columns[0].x,
                columns[0].y,
                columns[0].width.saturating_sub(1),
                columns[0].height,
            );
            let right_col = Rect::new(
                columns[1].x.saturating_add(1),
                columns[1].y,
                columns[1].width.saturating_sub(1),
                columns[1].height,
            );
            frame.render_widget(Paragraph::new(list).style(panel_style()), left_col);
            frame.render_widget(
                Paragraph::new(detail)
                    .style(panel_style())
                    .wrap(Wrap { trim: false }),
                right_col,
            );
        } else {
            frame.render_widget(
                Paragraph::new(list)
                    .block(hud_block(" Index "))
                    .style(panel_style()),
                columns[0],
            );
            frame.render_widget(
                Paragraph::new(detail)
                    .block(hud_block(" Evidence & policy "))
                    .style(panel_style())
                    .wrap(Wrap { trim: false }),
                columns[1],
            );
        }
    } else {
        let list_height = (area.height / 2).max(3);
        let rows =
            Layout::vertical([Constraint::Length(list_height), Constraint::Min(0)]).split(area);
        frame.render_widget(Paragraph::new(list).style(panel_style()), rows[0]);
        frame.render_widget(
            Paragraph::new(detail)
                .style(panel_style())
                .wrap(Wrap { trim: false }),
            rows[1],
        );
    }
}

fn atlas_detail_lines(
    item: &crate::knowledge::atlas::AtlasItem,
    query: Option<&str>,
) -> Vec<Line<'static>> {
    let age_days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis().saturating_sub(item.updated_ms as u128) / 86_400_000)
        .unwrap_or(0);
    let trust = format!(
        "{:?} / {:?}{}{}",
        item.authority,
        item.epistemic,
        if item.contested { " / contested" } else { "" },
        if item.stale { " / stale" } else { "" }
    )
    .to_ascii_lowercase();
    let sources = if item.sources.is_empty() {
        "none".to_string()
    } else {
        item.sources
            .iter()
            .map(|source| {
                format!(
                    "{}:{}{}",
                    source.kind,
                    source.id,
                    if source.independent {
                        ""
                    } else {
                        " (influenced/non-independent)"
                    }
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let relationships = if item.links.is_empty() {
        "none".to_string()
    } else {
        item.links
            .iter()
            .map(|link| format!("{:?}→{}", link.kind, link.target_id))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let why = query
        .map(|query| format!("matched search {:?}", query))
        .unwrap_or_else(|| {
            format!(
                "selected from {} lane",
                format!("{:?}", item.scope).to_ascii_lowercase()
            )
        });
    vec![
        Line::from(Span::styled(
            item.content.clone(),
            Style::new()
                .fg(crate::ui::hud::HUD_TEXT)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(format!("id       {}", item.id)),
        Line::from(format!("scope    {:?} · kind {:?}", item.scope, item.kind)),
        Line::from(format!("trust    {trust}")),
        Line::from(format!("fresh    updated {age_days}d ago")),
        Line::from(format!("source   {sources}")),
        Line::from(format!("links    {relationships}")),
        Line::from(format!(
            "inject   {:?} (confidence ranks only: {})",
            item.injection,
            item.confidence
                .map(|value| format!("{value:.2}"))
                .unwrap_or_else(|| "n/a".to_string())
        )),
        Line::from(format!("why      {why}")),
    ]
}

fn render_scryglass(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    resolved: crate::ui::scryglass::StageSurface,
) {
    crate::ui::angelface::note_panel(area);
    let active_index = app.scryglass.active_media();
    let live_title = scryglass_live_world_title_allowed();

    let focused = app
        .module_host
        .focused()
        .is_some_and(|id| id.as_str() == "artifacts");
    let route_kind = match resolved {
        crate::ui::scryglass::StageSurface::Lesson => "TEACHING WINDOW",
        crate::ui::scryglass::StageSurface::Catalog => "LIVING CATALOG",
        crate::ui::scryglass::StageSurface::Arrival(_) => titles(app).arrival,
        crate::ui::scryglass::StageSurface::WorldFirstPerson
        | crate::ui::scryglass::StageSurface::WorldMap
            if realm_quest_owns_pane(app) =>
        {
            titles(app).quest
        }
        crate::ui::scryglass::StageSurface::WorldFirstPerson => titles(app).explore,
        _ => titles(app).realm,
    };
    let (kind, media_label, is_video) = if active_index.is_some() {
        active_index
            .and_then(|index| {
                app.media.get(index).map(|media| {
                    (
                        media.kind_label(),
                        Some(media.label().to_string()),
                        media.is_video(),
                    )
                })
            })
            .unwrap_or((route_kind, None, false))
    } else {
        (route_kind, None, false)
    };
    let queued = if live_title {
        match app.scryglass.pending_count() {
            0 => String::new(),
            count => format!(" · Q{count}"),
        }
    } else {
        String::new()
    };
    let memory_warning = matches!(
        resolved,
        crate::ui::scryglass::StageSurface::WorldMap
            | crate::ui::scryglass::StageSurface::WorldFirstPerson
    ) && app.realm.memory_degraded();
    let live_world_activity = (matches!(
        resolved,
        crate::ui::scryglass::StageSurface::WorldMap
            | crate::ui::scryglass::StageSurface::WorldFirstPerson
    ) && active_index.is_none()
        && live_title)
        .then(|| {
            app.tool_strip
                .current()
                .filter(|entry| !entry.done)
                .map(|entry| {
                    crate::ui::views::agent_view::classify_computer_activity(
                        &entry.name,
                        &entry.args,
                    )
                })
        })
        .flatten();
    let title = if memory_warning {
        " Memory degraded ".to_string()
    } else if let crate::ui::scryglass::StageSurface::Lesson = resolved {
        let term = app
            .scryglass
            .lesson()
            .map(crate::ui::term::lookup::QuickLookup::term)
            .unwrap_or("concept");
        format!(" {term} ")
    } else if matches!(resolved, crate::ui::scryglass::StageSurface::Catalog) {
        String::new()
    } else if let Some(index) = active_index {
        format!(
            " Scryglass · {} {}/{} · {} ",
            kind,
            index + 1,
            app.media.len(),
            media_label.as_deref().unwrap_or("Asset").escape_debug()
        )
    } else if realm_visiting_tower(app) {
        " Wizard’s Tower · Scryglass ".to_string()
    } else if let Some(act) = live_world_activity {
        format!(" {} · {}{queued} ", act.world_badge, act.landmark)
    } else {
        scryglass_route_title(kind, None, &queued)
    };
    let title = truncate_control_value(&title, area.width.saturating_sub(2) as usize);
    let world_pane = matches!(
        resolved,
        crate::ui::scryglass::StageSurface::WorldMap
            | crate::ui::scryglass::StageSurface::WorldFirstPerson
    );
    // Concept J + G: Lower-right Orrery sits COMPLETELY BORDERLESS on the
    // frozen-lake glass slab in default core behavior mode (no box cage, no
    // title chrome, no mountain intro covering the subsurface stars).
    let borderless_orrery = world_pane
        && active_index.is_none()
        && !realm_inside_interior(app)
        && !realm_quest_owns_pane(app)
        && !realm_together_on(app)
        && !realm_visiting_tower(app)
        && !app.object_dock.open
        && !crate::app::control::realm::HAS_DELVE_HOST;
    if borderless_orrery
        || (crate::ui::glass::active()
            && matches!(
                resolved,
                crate::ui::scryglass::StageSurface::Lesson
                    | crate::ui::scryglass::StageSurface::Catalog
            ))
    {
        app.world_buttons.clear();
        // Leave column `area.x` to the center vertical divider owned by the left column.
        let canvas = if area.width > 2 {
            Rect::new(area.x + 1, area.y, area.width - 1, area.height)
        } else {
            area
        };
        let renderable = canvas.width >= 12 && canvas.height >= 5;
        app.scryglass.set_stage_visibility(true, renderable);
        app.world_pane_visible = renderable;
        app.orrery_borderless_area = Some(canvas);
        if renderable {
            render_world_map_surface(frame, app, canvas);
        }
        if scryglass_scene_accessories_allowed() {
            app.scryglass.tick_visible(Instant::now(), false, false);
        }
        return;
    }

    let glass_media_stage = crate::ui::glass::active() && active_index.is_some();
    let (inner, scene_rect, footer_h, footer_rect, formation_rect, object_dock) =
        if glass_media_stage {
            let idx = active_index.unwrap_or(0);
            let clean_name = media_label
                .as_deref()
                .unwrap_or("Asset")
                .escape_debug()
                .to_string();
            let header_title = format!(
                "STAGE · SCRYGLASS · {}",
                if matches!(resolved, crate::ui::scryglass::StageSurface::Document(_)) {
                    "DOCUMENT"
                } else if is_video {
                    "VIDEO"
                } else {
                    "IMAGE"
                }
            );
            let status_meta = if matches!(resolved, crate::ui::scryglass::StageSurface::Document(_)) {
                "DOC".to_string()
            } else if is_video {
                "VIDEO".to_string()
            } else if app.scryglass.active_error().is_some() {
                "FAULT".to_string()
            } else {
                app.viewer.inspector.status_label()
            };
            let slots = render_stage_glass_chrome(
                frame,
                app,
                area,
                1,
                &header_title,
                &status_meta,
                true,
                Some((idx, app.media.len(), &clean_name, WorldButton::Assets)),
            );
            if let Some(sub) = slots.sub_row
                && let Some(media) = app.media.get(idx)
            {
                use crate::ui::scryglass::StageCopyTarget;
                let (copy_label, copy_target) = if media.is_video() && media.source().is_some() {
                    ("Copy frame", StageCopyTarget::Image)
                } else if media.is_visual() && media.source().is_some() {
                    ("Copy", StageCopyTarget::Image)
                } else if media.source().is_some() {
                    ("Copy", StageCopyTarget::Text)
                } else {
                    ("Copy", StageCopyTarget::Location)
                };
                let mut actions: Vec<(&str, WorldButton)> = vec![
                    (copy_label, WorldButton::AssetCopy(copy_target)),
                    ("Path", WorldButton::AssetCopy(StageCopyTarget::Location)),
                    ("Open", WorldButton::AssetOpenExternal),
                    ("Shelf", WorldButton::Assets),
                ];
                if !is_video && !matches!(resolved, crate::ui::scryglass::StageSurface::Document(_))
                {
                    actions.push((
                        "−",
                        WorldButton::Still(crate::ui::still_inspector::Action::ZoomOut),
                    ));
                    actions.push((
                        "+",
                        WorldButton::Still(crate::ui::still_inspector::Action::ZoomIn),
                    ));
                    actions.push((
                        "Fit",
                        WorldButton::Still(crate::ui::still_inspector::Action::Fit),
                    ));
                }
                let hint = if matches!(resolved, crate::ui::scryglass::StageSurface::Document(_)) {
                    "↑↓ scroll"
                } else {
                    "←→ cycle"
                };
                render_glass_inline_actions(frame, app, sub, hint, &actions);
            }
            (
                slots.content,
                slots.content,
                0u16,
                Rect::default(),
                None,
                false,
            )
        } else {
            let _media_caption = media_label.is_some();
            let camera_title = (world_pane && app.realm.has_world()).then(|| {
                match app.realm.camera_label() {
                    Some(place)
                        if matches!(resolved, crate::ui::scryglass::StageSurface::WorldMap) =>
                    {
                        let place = truncate_control_value(
                            &place,
                            area.width.saturating_sub(14) as usize,
                        );
                        format!(" {place} [Follow] ")
                    }
                    _ => " [Follow] ".to_string(),
                }
            });
            let title_budget = area.width.saturating_sub(
                camera_title
                    .as_ref()
                    .map_or(2, |label| label.len() as u16 + 6),
            );
            let title = if world_pane
                && unicode_width::UnicodeWidthStr::width(title.as_str()) > usize::from(title_budget)
            {
                scryglass_route_title(kind, None, &queued)
            } else {
                title
            };
            let title = truncate_control_value(&title, usize::from(title_budget));
            let mut block = hud_block(title);
            if let Some(label) = &camera_title {
                block = block.title_top(Line::from(label.clone()).alignment(Alignment::Right));
            }
            let quest_tint = world_pane
                .then(|| {
                    app.realm.quest_border_style().or_else(|| {
                        live_world_activity.map(|act| Style::new().fg(act.subsystem.color()))
                    })
                })
                .flatten();
            match (focused, quest_tint) {
                (true, Some(style)) => {
                    block = block.border_style(style.add_modifier(Modifier::BOLD));
                }
                (true, None) => block = block.border_style(HUD_BLUE_BORDER_STYLE),
                (false, Some(style)) => block = block.border_style(style),
                (false, None) => {}
            }
            let inner = block.inner(area);
            frame.render_widget(block, area);
            app.world_buttons.clear();
            if let Some(label) = &camera_title
                && area.width >= label.len() as u16 + 2
                && area.height >= 2
            {
                app.world_buttons.push((
                    Rect::new(area.right() - 10, area.y, 8, 1),
                    WorldButton::ScryglassFollow,
                ));
            }

            if inner.width == 0 || inner.height == 0 {
                app.scryglass.set_stage_visibility(true, false);
                app.viewer.clear_still();
                return;
            }
            let formation_h = 0;
            let object_dock = app.realm.has_world()
                && world_pane
                && active_index.is_none()
                && matches!(
                    resolved,
                    crate::ui::scryglass::StageSurface::WorldMap
                        | crate::ui::scryglass::StageSurface::WorldFirstPerson
                )
                && !realm_inside_interior(app)
                && !realm_together_on(app);
            let footer_h = u16::from(inner.height >= 2);
            let scene_h = inner.height.saturating_sub(formation_h + footer_h);
            let mut scene_rect = Rect::new(inner.x, inner.y, inner.width, scene_h);
            if let Some(media) = active_index.and_then(|index| app.media.get(index)) {
                use crate::ui::scryglass::StageCopyTarget;
                let source = media.location_label().escape_debug().to_string();
                let (copy_label, copy_target) = if media.is_video() && media.source().is_some() {
                    ("Copy frame", StageCopyTarget::Image)
                } else if media.is_visual() && media.source().is_some() {
                    ("Copy image", StageCopyTarget::Image)
                } else if media.source().is_some() {
                    ("Copy text", StageCopyTarget::Text)
                } else {
                    ("Copy link", StageCopyTarget::Location)
                };
                let identity_height = scene_rect.height.min(2);
                if identity_height > 0 {
                    frame.render_widget(
                        Paragraph::new(truncate_control_value(&source, scene_rect.width as usize))
                            .style(Style::new().fg(crate::ui::hud::HUD_DIM)),
                        Rect::new(scene_rect.x, scene_rect.y, scene_rect.width, 1),
                    );
                }
                if identity_height > 1 {
                    let mut controls = vec![
                        (copy_label, WorldButton::AssetCopy(copy_target)),
                        ("Path", WorldButton::AssetCopy(StageCopyTarget::Location)),
                        ("Open", WorldButton::AssetOpenExternal),
                        ("Assets", WorldButton::Assets),
                    ];
                    if fitted_scene_verbs(scene_rect.width, &controls).0.len() != controls.len() {
                        controls.remove(2);
                    }
                    if fitted_scene_verbs(scene_rect.width, &controls).0.len() != controls.len() {
                        controls[0].0 = "Copy";
                    }
                    if fitted_scene_verbs(scene_rect.width, &controls).0.len() != controls.len() {
                        controls.remove(1);
                    }
                    render_scene_caption(
                        frame,
                        app,
                        Rect::new(scene_rect.x, scene_rect.y + 1, scene_rect.width, 1),
                        Line::from("c copy · p path"),
                        &controls,
                    );
                }
                scene_rect.y += identity_height;
                scene_rect.height = scene_rect.height.saturating_sub(identity_height);
            }
            let footer_rect = Rect::new(inner.x, inner.y + scene_h, inner.width, footer_h);
            let formation_rect = (formation_h > 0)
                .then(|| Rect::new(inner.x, footer_rect.y + footer_h, inner.width, 1));
            (
                inner,
                scene_rect,
                footer_h,
                footer_rect,
                formation_rect,
                object_dock,
            )
        };
    if inner.width == 0 || inner.height == 0 {
        app.scryglass.set_stage_visibility(true, false);
        app.viewer.clear_still();
        return;
    }
    let renderable =
        scene_rect.width >= 20 && scene_rect.height >= if active_index.is_some() { 3 } else { 7 };
    app.scryglass.set_stage_visibility(true, renderable);
    app.world_pane_visible = renderable;
    let mut lesson_scroll_max = 0u16;

    let mut video_ended = false;
    let mut video_paused = false;
    let mut visual_loading = false;
    let mut video_position = Duration::ZERO;
    let mut video_duration = None;
    if !renderable {
        app.viewer.clear_still();
        frame.render_widget(
            Paragraph::new("Scryglass needs 20×7 cells\nF4 opens the full stage")
                .style(dim_panel_style()),
            scene_rect,
        );
    } else if !scryglass_scene_body_allowed()
        && active_index.is_none()
        && !realm_visiting_tower(app)
        && (!world_pane || crate::app::control::realm::HAS_DELVE_HOST)
    {
    } else if world_pane && realm_together_on(app) && active_index.is_none() {
        app.viewer.clear_still();
        app.world_pane_visible = false;
        app.realm.draw_together(frame, scene_rect);
    } else if world_pane
        && !realm_inside_interior(app)
        && !realm_quest_owns_pane(app)
        && realm_no_active_work(app)
        && app.startup_intro.render_miniviz(
            frame,
            scene_rect,
            app.viewer.dot_geometry(scene_rect),
            app.visual_motion,
        )
    {
        app.world_pane_visible = false;
    } else if matches!(resolved, crate::ui::scryglass::StageSurface::Lesson) {
        app.world_pane_visible = true;
        if app.scryglass.lesson().is_some() {
            let lesson_block = Block::default()
                .borders(Borders::ALL)
                .border_style(HUD_BLUE_BORDER_STYLE)
                .title(
                    Line::from(" WORLD LESSON · STEM / COMPUTING ")
                        .style(Style::new().fg(crate::ui::hud::HUD_BLUE)),
                );
            let lesson_inner = lesson_block.inner(scene_rect);
            frame.render_widget(lesson_block, scene_rect);
            if lesson_inner.width > 0 && lesson_inner.height > 0 {
                const WRAP_TRIM: bool = false;
                let wrap_width = lesson_inner.width;
                let total_rows = {
                    let lesson_text = app
                        .scryglass
                        .lesson()
                        .map(crate::ui::term::lookup::QuickLookup::visible_text)
                        .unwrap_or("");
                    app.lesson_wrap
                        .wrapped_lines(wrap_width, WRAP_TRIM, lesson_text, || {
                            Paragraph::new(lesson_text)
                                .wrap(Wrap { trim: WRAP_TRIM })
                                .line_count(wrap_width)
                                .min(u16::MAX as usize) as u16
                        })
                };
                lesson_scroll_max = total_rows.saturating_sub(lesson_inner.height);
                let lesson_scroll = app.scryglass.clamp_lesson_scroll(lesson_scroll_max);
                if let Some(lesson_text) = app
                    .scryglass
                    .lesson()
                    .map(crate::ui::term::lookup::QuickLookup::visible_text)
                {
                    frame.render_widget(
                        Paragraph::new(lesson_text)
                            .wrap(Wrap { trim: WRAP_TRIM })
                            .style(PHOSPHOR_BOLD_STYLE)
                            .scroll((lesson_scroll, 0)),
                        lesson_inner,
                    );
                }
            }
        }
    } else if matches!(resolved, crate::ui::scryglass::StageSurface::Catalog) {
        app.world_pane_visible = true;
        let catalog_block = Block::default()
            .borders(Borders::ALL)
            .border_style(HUD_BLUE_BORDER_STYLE)
            .title(
                Line::from(" SCRIPTORIUM CATALOG · RESIDENTS / SHELVES ")
                    .style(Style::new().fg(crate::ui::hud::HUD_BLUE)),
            );
        let catalog_inner = catalog_block.inner(scene_rect);
        frame.render_widget(catalog_block, scene_rect);
        if catalog_inner.width > 0 && catalog_inner.height > 0 {
            let selected = app.scryglass.catalog_selection();
            let shelf = app.scryglass.selected_shelf();
            let tutor = crate::knowledge::library::tutor_for(shelf.discipline);
            if catalog_inner.width >= 68 && catalog_inner.height >= 8 {
                let columns =
                    Layout::horizontal([Constraint::Percentage(42), Constraint::Percentage(58)])
                        .split(catalog_inner);
                let list_area = columns[0];
                let detail_area = columns[1];
                let visible = list_area.height as usize;
                let start = selected.saturating_sub(visible / 2).min(
                    crate::knowledge::library::catalog_shelves()
                        .len()
                        .saturating_sub(visible),
                );
                let lines = crate::knowledge::library::catalog_shelves()
                    .iter()
                    .enumerate()
                    .skip(start)
                    .take(visible)
                    .map(|(index, item)| {
                        let active = index == selected;
                        Line::from(vec![
                            Span::styled(
                                if active { "› " } else { "  " },
                                Style::new().fg(if active {
                                    crate::ui::hud::HUD_BLUE
                                } else {
                                    crate::ui::hud::HUD_DIM
                                }),
                            ),
                            Span::styled(
                                format!("{:02} · {}", index + 1, item.title),
                                Style::new()
                                    .fg(if active {
                                        crate::ui::hud::HUD_TEXT
                                    } else {
                                        crate::ui::hud::HUD_DIM
                                    })
                                    .add_modifier(if active {
                                        Modifier::BOLD
                                    } else {
                                        Modifier::empty()
                                    }),
                            ),
                        ])
                    })
                    .collect::<Vec<_>>();
                frame.render_widget(Paragraph::new(lines), list_area);

                let detail = vec![
                    Line::from(Span::styled(
                        shelf.title,
                        Style::new()
                            .fg(crate::ui::hud::HUD_TEXT)
                            .add_modifier(Modifier::BOLD),
                    )),
                    Line::from(Span::styled(
                        crate::knowledge::library::discipline_label(shelf.discipline),
                        Style::new().fg(crate::ui::hud::HUD_BLUE),
                    )),
                    Line::from(""),
                    Line::from(vec![
                        Span::styled("RESIDENT  ", Style::new().fg(crate::ui::hud::HUD_BLUE)),
                        Span::styled(tutor.name, Style::new().fg(crate::ui::hud::HUD_TEXT)),
                    ]),
                    Line::from(Span::styled(
                        tutor.role,
                        Style::new().fg(crate::ui::hud::HUD_DIM),
                    )),
                    Line::from(""),
                    Line::from(vec![
                        Span::styled("METHOD    ", Style::new().fg(crate::ui::hud::HUD_GOLD)),
                        Span::styled(tutor.method, Style::new().fg(crate::ui::hud::HUD_TEXT)),
                    ]),
                    Line::from(""),
                    Line::from(vec![
                        Span::styled("SOURCE    ", Style::new().fg(crate::ui::hud::HUD_GOLD)),
                        Span::styled(shelf.source, Style::new().fg(crate::ui::hud::HUD_TEXT)),
                    ]),
                    Line::from(Span::styled(
                        shelf.url,
                        Style::new().fg(crate::ui::hud::HUD_DIM),
                    )),
                    Line::from(""),
                    Line::from(vec![
                        Span::styled("TRAIL     ", Style::new().fg(crate::ui::hud::HUD_BLUE)),
                        Span::styled(
                            shelf.arc.join(" → "),
                            Style::new().fg(crate::ui::hud::HUD_TEXT),
                        ),
                    ]),
                ];
                frame.render_widget(
                    Paragraph::new(detail).wrap(Wrap { trim: false }),
                    detail_area,
                );
            } else {
                let detail = format!(
                    "{:02}/{:02} · {}\n{}\n\nResident · {} — {}\nMethod · {}\n\nSuggested curriculum · {}\nCourse · {}\nTrail · {}\n\n↑/↓ choose · Enter study",
                    selected + 1,
                    crate::knowledge::library::catalog_shelves().len(),
                    shelf.title,
                    crate::knowledge::library::discipline_label(shelf.discipline),
                    tutor.name,
                    tutor.role,
                    tutor.method,
                    shelf.source,
                    shelf.url,
                    shelf.arc.join(" → ")
                );
                frame.render_widget(
                    Paragraph::new(detail)
                        .wrap(Wrap { trim: false })
                        .style(PHOSPHOR_BOLD_STYLE),
                    catalog_inner,
                );
            }
        }
    } else if let crate::ui::scryglass::StageSurface::Document(index) = resolved {
        match app.scryglass.document_frame(&app.media[index]) {
            Ok(Some(document)) => {
                let receipt_rect = Rect::new(scene_rect.x, scene_rect.y, scene_rect.width, 1);
                frame.render_widget(
                    Paragraph::new(document.receipt.as_str()).style(dim_panel_style()),
                    receipt_rect,
                );
                let body = Rect::new(
                    scene_rect.x,
                    scene_rect.y + 1,
                    scene_rect.width,
                    scene_rect.height.saturating_sub(1),
                );
                let paragraph = Paragraph::new(document.text.as_str()).wrap(Wrap { trim: false });
                let scroll = app
                    .scryglass
                    .document_scroll(body.width, body.height, || paragraph.line_count(body.width));
                if !present_document_page(document.text.as_str(), scroll, body, frame.buffer_mut())
                    && !crate::ui::present::document(
                        &document.receipt,
                        &document.text,
                        scroll,
                        scene_rect,
                        frame.buffer_mut(),
                    )
                {
                    frame.render_widget(
                        paragraph
                            .scroll((scroll, 0))
                            .style(Style::new().fg(crate::ui::hud::HUD_TEXT)),
                        body,
                    );
                }
                app.scryglass.note_media_painted();
            }
            Ok(None) => frame.render_widget(
                Paragraph::new("Loading requested document…").style(dim_panel_style()),
                scene_rect,
            ),
            Err(error) => {
                app.scryglass.note_media_fault(error.clone());
                frame.render_widget(
                    Paragraph::new(error)
                        .wrap(Wrap { trim: false })
                        .style(Style::new().fg(crate::ui::hud::HUD_DANGER)),
                    scene_rect,
                );
            }
        }
    } else if matches!(
        resolved,
        crate::ui::scryglass::StageSurface::Still(_)
            | crate::ui::scryglass::StageSurface::Video(_)
            | crate::ui::scryglass::StageSurface::Fault
    ) {
        let Some(index) = active_index else {
            return;
        };
        if let Some(error) = app.scryglass.active_error().map(str::to_string) {
            app.scryglass.surface = crate::ui::scryglass::StageSurface::Fault;
            frame.render_widget(
                Paragraph::new(vec![
                    Line::from(Span::styled(
                        "REQUESTED ARTIFACT UNAVAILABLE",
                        Style::new().fg(crate::ui::hud::HUD_GOLD),
                    )),
                    Line::from(Span::styled(
                        error,
                        Style::new().fg(crate::ui::hud::HUD_DANGER),
                    )),
                ])
                .wrap(Wrap { trim: false }),
                scene_rect,
            );
        } else if is_video {
            app.scryglass.surface = crate::ui::scryglass::StageSurface::Video(index);
            let in_window = crate::ui::glass::active();
            let (decode_width, decode_height) = if in_window {
                crate::ui::stereopticon::decode_viewport(
                    scene_rect,
                    crate::ui::glass::cell_pixels().unwrap_or((8, 16)),
                )
            } else {
                app.viewer.video_decode_viewport(scene_rect)
            };
            let result = {
                let media = &app.media[index];
                app.scryglass.video_frame(
                    media,
                    decode_width,
                    decode_height,
                    crate::ui::scryglass::video_fps_cap(app.visual_motion),
                    app.visual_motion != crate::ui::viz::lifecycle_viz::MotionMode::Off,
                )
            };
            match result {
                Ok((Some(image), position, duration, paused, ended)) => {
                    video_position = position;
                    video_duration = duration;
                    video_paused = paused;
                    video_ended = ended;
                    if in_window {
                        crate::ui::stereopticon::note_ended(ended);
                        match crate::ui::stereopticon::present(
                            &image,
                            position,
                            duration,
                            paused,
                            scene_rect,
                            frame.buffer_mut(),
                        ) {
                            crate::ui::stereopticon::Played::Shown => {
                                app.scryglass.note_media_painted();
                            }
                            crate::ui::stereopticon::Played::Restarting => {
                                app.scryglass.restart_video();
                            }
                            crate::ui::stereopticon::Played::Hidden => {
                                visual_loading = true;
                                crate::ui::scryglass::Scryglass::paint_loading(
                                    frame,
                                    scene_rect,
                                    app.started.elapsed().as_millis() as u64 / 90,
                                );
                            }
                        }
                    } else {
                        match app.viewer.render_video(frame, scene_rect, image) {
                            Ok(true) => app.scryglass.note_media_painted(),
                            Ok(false) => {
                                visual_loading = true;
                                crate::ui::scryglass::Scryglass::paint_loading(
                                    frame,
                                    scene_rect,
                                    app.started.elapsed().as_millis() as u64 / 90,
                                );
                            }
                            Err(error) => app.scryglass.note_media_fault(error),
                        }
                    }
                }
                Ok((None, position, duration, paused, ended)) => {
                    visual_loading = true;
                    video_position = position;
                    video_duration = duration;
                    video_paused = paused;
                    video_ended = ended;
                    let warmed = in_window && {
                        crate::ui::stereopticon::note_ended(ended);
                        crate::ui::stereopticon::warming(
                            scene_rect,
                            frame.buffer_mut(),
                            app.started.elapsed().as_secs_f32(),
                        )
                    };
                    if !warmed {
                        crate::ui::scryglass::Scryglass::paint_loading(
                            frame,
                            scene_rect,
                            app.started.elapsed().as_millis() as u64 / 90,
                        );
                    }
                }
                Err(error) => app.scryglass.note_media_fault(error),
            }
        } else {
            let result = app.media[index]
                .source()
                .ok_or_else(|| "requested image has no local source".to_string())
                .and_then(|source| {
                    app.viewer.render_artifact(
                        frame,
                        scene_rect,
                        source,
                        app.scryglass.media_request_id(),
                    )
                });
            match result {
                Ok(true) => {
                    app.scryglass.surface = crate::ui::scryglass::StageSurface::Still(index);
                    app.scryglass.note_media_painted();
                }
                Ok(false) => {
                    visual_loading = true;
                    app.scryglass.surface = crate::ui::scryglass::StageSurface::Still(index);
                    if app.viewer.inspector.viewport.is_none() {
                        crate::ui::scryglass::Scryglass::paint_loading(
                            frame,
                            scene_rect,
                            app.started.elapsed().as_millis() as u64 / 90,
                        );
                    }
                }
                Err(error) => {
                    app.viewer.clear_still();
                    app.scryglass.note_media_fault(error);
                }
            }
        }
    } else if realm_ambient_interior(app)
        && matches!(
            resolved,
            crate::ui::scryglass::StageSurface::WorldMap
                | crate::ui::scryglass::StageSurface::WorldFirstPerson
                | crate::ui::scryglass::StageSurface::Arrival(_)
        )
    {
        app.world_pane_visible = true;
        let facts = stage_facts(app);
        app.realm
            .draw_interior(frame, scene_rect, &facts, &mut app.viewer);
        if app.realm.interior_is_observatory() {
            app.world_buttons.push((
                Rect::new(
                    scene_rect.x + scene_rect.width / 3,
                    scene_rect.y + scene_rect.height / 4,
                    scene_rect.width / 3,
                    scene_rect.height / 2,
                ),
                WorldButton::Assets,
            ));
        }
    } else if let crate::ui::scryglass::StageSurface::Arrival(building) = resolved {
        app.scryglass.surface = crate::ui::scryglass::StageSurface::Arrival(building);
        let facts = stage_facts(app);
        app.realm
            .draw_arrival(frame, scene_rect, &facts, &mut app.viewer);
    } else {
        app.world_pane_visible = true;
        match resolved {
            crate::ui::scryglass::StageSurface::WorldMap => {
                render_world_map_surface(frame, app, scene_rect);
            }
            crate::ui::scryglass::StageSurface::WorldFirstPerson => {
                let facts = stage_facts(app);
                if !app
                    .realm
                    .draw_first_person(frame, scene_rect, &facts, &mut app.viewer)
                {
                    render_world_map_surface(frame, app, scene_rect);
                }
            }
            _ => {}
        }
    }

    if footer_h > 0
        && (scryglass_scene_accessories_allowed()
            || active_index.is_some()
            || realm_visiting_tower(app))
    {
        let mut dock_offer: Option<Vec<WorldButton>> = None;
        let (caption, mut controls): (Line<'static>, Vec<(&'static str, WorldButton)>) =
            if world_pane && realm_together_on(app) && active_index.is_none() {
                (
                    Line::from("Together · /together help · /together off returns to realm"),
                    Vec::new(),
                )
            } else if matches!(resolved, crate::ui::scryglass::StageSurface::Lesson) {
                let lesson_status = if lesson_scroll_max > 0 {
                    "↕ scroll · not model reasoning"
                } else {
                    "local · not model reasoning"
                };
                (
                    Line::from(vec![
                        Span::styled("◈ ", Style::new().fg(crate::ui::hud::HUD_BLUE)),
                        Span::styled(lesson_status, Style::new().fg(crate::ui::hud::HUD_TEXT)),
                    ]),
                    vec![
                        ("Ask Tutor", WorldButton::ScryglassAskTutor),
                        ("Source", WorldButton::ScryglassCopySource),
                        ("Back", WorldButton::Back),
                    ],
                )
            } else if matches!(resolved, crate::ui::scryglass::StageSurface::Catalog) {
                let catalog_status = format!(
                    "{:02}/{:02} · {} residents · arrows choose · Enter study",
                    app.scryglass.catalog_selection() + 1,
                    crate::knowledge::library::catalog_shelves().len(),
                    crate::knowledge::library::catalog_tutors().len()
                );
                (
                    Line::from(vec![
                        Span::styled("⌂ ", Style::new().fg(crate::ui::hud::HUD_GOLD)),
                        Span::styled(catalog_status, Style::new().fg(crate::ui::hud::HUD_TEXT)),
                    ]),
                    vec![
                        ("Study", WorldButton::ScryglassStudy),
                        ("Ask Tutor", WorldButton::ScryglassAskTutor),
                        ("Back", WorldButton::Back),
                    ],
                )
            } else if let Some(_label) = media_label {
                let video_meta = is_video.then(|| {
                    format!(
                        "  {} / {}",
                        compact_media_time(video_position),
                        video_duration
                            .map(compact_media_time)
                            .unwrap_or_else(|| "--:--".to_string())
                    )
                });
                let mut spans = vec![
                    Span::styled("▌ ", Style::new().fg(crate::ui::hud::HUD_GOLD)),
                    Span::styled(
                        if matches!(resolved, crate::ui::scryglass::StageSurface::Document(_)) {
                            "↑↓ PgUp/PgDn scroll".to_string()
                        } else if app.scryglass.active_error().is_some() {
                            "Unavailable".to_string()
                        } else if !is_video && app.viewer.inspector.viewport.is_some() {
                            app.viewer.inspector.status_label()
                        } else if visual_loading || !app.scryglass.media_ready() {
                            "Loading".to_string()
                        } else if is_video {
                            if video_ended {
                                "Ended · r restart"
                            } else if video_paused {
                                "Paused"
                            } else {
                                "Playing"
                            }
                            .to_string()
                        } else {
                            app.viewer.inspector.status_label()
                        },
                        Style::new()
                            .fg(crate::ui::hud::HUD_TEXT)
                            .add_modifier(Modifier::BOLD),
                    ),
                ];
                if let Some(meta) = video_meta {
                    spans.push(Span::styled(meta, Style::new().fg(crate::ui::hud::HUD_DIM)));
                }
                let controls = if is_video {
                    vec![
                        ("-5", WorldButton::ScryglassVideoBack),
                        (
                            if video_ended {
                                "Replay"
                            } else if video_paused {
                                "Play"
                            } else {
                                "Pause"
                            },
                            WorldButton::ScryglassVideoToggle,
                        ),
                        ("+5", WorldButton::ScryglassVideoForward),
                        ("World", WorldButton::ScryglassWorld),
                        ("Back", WorldButton::Back),
                    ]
                } else if matches!(resolved, crate::ui::scryglass::StageSurface::Document(_)) {
                    vec![
                        ("Prev", WorldButton::ScryglassPrev),
                        ("Next", WorldButton::ScryglassNext),
                        ("Back", WorldButton::Back),
                    ]
                } else {
                    vec![
                        ("Prev", WorldButton::ScryglassPrev),
                        ("Next", WorldButton::ScryglassNext),
                        (
                            "-",
                            WorldButton::Still(crate::ui::still_inspector::Action::ZoomOut),
                        ),
                        (
                            "+",
                            WorldButton::Still(crate::ui::still_inspector::Action::ZoomIn),
                        ),
                        (
                            "Fit",
                            WorldButton::Still(crate::ui::still_inspector::Action::Fit),
                        ),
                        ("Back", WorldButton::Back),
                    ]
                };
                (Line::from(spans), controls)
            } else if realm_walk_shown(app) {
                walk_caption(app)
            } else if realm_inside_interior(app) {
                let mut controls = Vec::new();
                if app.realm.interior_is_scriptorium() {
                    controls.push(("Catalog", WorldButton::ScryglassCatalog));
                }
                if app.realm.interior_is_observatory() {
                    controls.push(("Assets", WorldButton::Assets));
                }
                controls.extend([
                    ("Leave", WorldButton::ScryglassLeave),
                    ("Back", WorldButton::Back),
                ]);
                (live_world_caption(app, live_world_activity), controls)
            } else if app.scryglass.arrival().is_some() {
                let mut controls = Vec::new();
                if app.realm.has_authored_interior() {
                    controls.push(("Enter", WorldButton::ScryglassEnter));
                }
                controls.extend([
                    ("Explore", WorldButton::ScryglassMap),
                    ("Back", WorldButton::Back),
                ]);
                dock_offer = Some(controls.iter().map(|(_, button)| *button).collect());
                (live_world_caption(app, live_world_activity), controls)
            } else {
                let row = app.realm.realm_row(
                    matches!(
                        resolved,
                        crate::ui::scryglass::StageSurface::WorldFirstPerson
                    ),
                    footer_rect.width >= 96,
                );
                let mut controls = Vec::new();
                if row.enter {
                    controls.push(("Enter", WorldButton::ScryglassEnter));
                }
                if let Some(view) = row.view {
                    controls.push((view, WorldButton::ScryglassMap));
                }
                if row.tower {
                    controls.push(("Tower", WorldButton::Tower));
                }
                controls.extend([
                    ("Assets", WorldButton::Assets),
                    ("Vault", WorldButton::ScryglassVault),
                    ("Back", WorldButton::Back),
                ]);
                dock_offer = Some(controls.iter().map(|(_, button)| *button).collect());
                if row.research {
                    controls.insert(
                        controls.len() - 1,
                        (
                            "Research",
                            WorldButton::Research(crate::drive::research_workspace::Action::Place(
                                crate::drive::research_workspace::Place::Keep,
                            )),
                        ),
                    );
                }
                if fitted_scene_verbs(footer_rect.width, &controls).0.len() != controls.len() {
                    controls.retain(|(_, button)| {
                        matches!(
                            button,
                            WorldButton::ScryglassEnter
                                | WorldButton::ScryglassMap
                                | WorldButton::Assets
                                | WorldButton::Tower
                                | WorldButton::ScryglassFollow
                                | WorldButton::Research(_)
                                | WorldButton::Back
                        )
                    });
                }
                if fitted_scene_verbs(footer_rect.width, &controls).0.len() != controls.len() {
                    controls.retain(|(_, button)| {
                        matches!(
                            button,
                            WorldButton::Assets | WorldButton::Tower | WorldButton::Back
                        )
                    });
                }
                (live_world_caption(app, live_world_activity), controls)
            };
        if active_index.is_some()
            && fitted_scene_verbs(footer_rect.width, &controls).0.len() != controls.len()
        {
            controls.retain(|(_, button)| {
                !matches!(
                    button,
                    WorldButton::ScryglassPrev | WorldButton::ScryglassNext
                )
            });
        }
        let dock_offer = dock_offer.filter(|_| object_dock && inner.width >= crate::ui::object_dock::MIN_WIDTH);
        if let Some(offered) = dock_offer {
            let dock_height = inner.height.saturating_sub(1).clamp(1, 5);
            let dock_area = Rect::new(inner.x, inner.bottom() - dock_height, inner.width, dock_height);
            crate::ui::object_dock::prepare(app, dock_area,
                resolved == crate::ui::scryglass::StageSurface::WorldFirstPerson, offered);
        } else {
            render_scene_caption(frame, app, footer_rect, caption, &controls);
        }
    }
    if let Some(formation_rect) = formation_rect
        && scryglass_scene_accessories_allowed()
    {
        let line = formation_status_bar(app, formation_rect);
        frame.render_widget(Paragraph::new(line), formation_rect);
    }
    if scryglass_scene_accessories_allowed() || active_index.is_some() {
        app.scryglass
            .tick_visible(Instant::now(), is_video, video_ended);
    }
}

fn live_world_caption(
    app: &App,
    live_world_activity: Option<crate::ui::views::agent_view::ComputerActivity>,
) -> Line<'static> {
    live_world_activity
        .map(|act| {
            let detail = app
                .tool_strip
                .current_herald()
                .map(|h| {
                    let raw = h.text(false);
                    raw.split_once(' ')
                        .map_or(raw, |(_, rest)| rest)
                        .to_string()
                })
                .unwrap_or_else(|| act.bay_verb.to_string());
            Line::from(vec![
                Span::styled(
                    "▶ ",
                    Style::new()
                        .fg(act.subsystem.color())
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(detail, Style::new().fg(crate::ui::hud::HUD_TEXT)),
            ])
        })
        .unwrap_or_else(|| Line::from(""))
}

fn walk_caption(app: &App) -> (Line<'static>, Vec<(&'static str, WorldButton)>) {
    let (line, opens) = app.realm.walk_caption();
    let mut controls = Vec::new();
    if opens {
        controls.push(("Go in", WorldButton::WalkIn));
    }
    controls.push(("Leave", WorldButton::WalkLeave));
    (line, controls)
}

fn compact_media_time(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/app/draw__stage_view__artifact_stage_tests.rs"]
mod artifact_stage_tests;

#[cfg(test)]
#[path = "../../../../tests/cockpit/app/draw__stage_view__tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../tests/cockpit/app/draw__stage_view__world_presentation_regressions.rs"]
mod world_presentation_regressions;
