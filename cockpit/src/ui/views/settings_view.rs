//! `/settings` — Concept B Motherboard Dock control panel with Jordan's real
//! Frostmark (`brand/frostmark.png`) rendered as a translucent optical-glass
//! watermark backdrop, live 4-theme switcher (`Frost`, `Dark`, `Neon`, `Matrix`),
//! ambient lighting & thin-borderline motion preferences, and `"made by frosty40"`
//! maker signature along the bottom edge.

use crate::app::{App, WorldButton};
use crate::ui::hud::{
    VisualTheme, ambient_motion, border_bloom, glass_lighting, set_ambient_motion,
    set_border_bloom, set_glass_lighting, set_visual_theme, theme_accent_fg, theme_dim_fg,
    visual_theme,
};
use ratatui::{
    Frame,
    buffer::Buffer,
    crossterm::event::KeyCode,
    layout::Rect,
    style::{Color, Modifier, Style},
    widgets::{Clear, Widget},
};

#[cfg(feature = "glass")]
use std::sync::{Arc, OnceLock};

const MAX_COLS: u16 = 78;
const MIN_COLS: u16 = 54;
const INSET: u16 = 3;

const TEXT: Color = crate::ui::hud::HUD_TEXT;
const BRIGHT: Color = Color::Rgb(240, 248, 255);

/// Interactive `/settings` panel state (`focused`: 0 = Glass Lighting, 1 = Ambient Motion,
/// 2 = Border Bloom, 3 = Theme selector strip).
#[derive(Clone, Debug, Default)]
pub(crate) struct SettingsMenu {
    /// Focused section row: `0` = Theme buttons (default), `1` = Glass Lighting,
    /// `2` = Ambient Motion, `3` = Border Bloom.
    pub(crate) selected: usize,
}

impl SettingsMenu {
    pub(crate) fn new() -> Self {
        Self { selected: 0 }
    }
}

#[cfg(feature = "glass")]
const FROSTMARK_PNG: &[u8] = include_bytes!("../../../../brand/frostmark.png");

#[cfg(feature = "glass")]
const FROSTMARK_BASE_ID: u32 = angel_glass::LAYER_PICTURES + 0x0520;

#[cfg(feature = "glass")]
fn frostmark_picture(theme: VisualTheme) -> Option<Arc<angel_glass::graphics::Picture>> {
    // Pre-extracted hollow thin-border alpha mask (`0.0..=1.0` per pixel) derived strictly from
    // the exact outer & inner silhouette contours of Jordan's `brand/frostmark.png` — ZERO solid
    // bar infill, purely crisp anti-aliased etched optical borderlines!
    static DECODED: OnceLock<Option<(u32, u32, Vec<f32>)>> = OnceLock::new();
    static CACHED: [OnceLock<Option<Arc<angel_glass::graphics::Picture>>>; 4] = [
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
    ];

    let slot = match theme {
        VisualTheme::Frost => 0,
        VisualTheme::DeepDark => 1,
        VisualTheme::Neon => 2,
        VisualTheme::Matrix => 3,
    };

    CACHED[slot]
        .get_or_init(|| {
            let (w, h, border_mask) = DECODED
                .get_or_init(|| {
                    let img = image::load_from_memory(FROSTMARK_PNG).ok()?.to_rgba8();
                    let (w, h) = img.dimensions();
                    let raw = img.into_raw();
                    let wu = w as usize;
                    let hu = h as usize;
                    let mut src_a = vec![0.0f32; wu * hu];
                    for i in 0..(wu * hu) {
                        src_a[i] = f32::from(raw[i * 4 + 3]) / 255.0;
                    }
                    // Extract a razor-thin uniform anti-aliased perimeter border (`radius = 2.0px`
                    // at 512x589 -> ~1.2px crisp etched optical hairline at display size) along
                    // EVERY outer and inner facet contour of the Frostmark with zero solid infill.
                    let radius = 2.0f32;
                    let r_ceil = 2i32;
                    let mut offsets: Vec<(i32, i32, f32)> = Vec::new();
                    for dy in -r_ceil..=r_ceil {
                        for dx in -r_ceil..=r_ceil {
                            let d = ((dx * dx + dy * dy) as f32).sqrt();
                            if d <= radius + 0.5 {
                                let w_d = ((radius + 0.4 - d) / 0.8).clamp(0.0, 1.0);
                                offsets.push((dx, dy, w_d));
                            }
                        }
                    }
                    let mut mask = vec![0.0f32; wu * hu];
                    for y in 0..hu {
                        for x in 0..wu {
                            let a0 = src_a[y * wu + x];
                            if a0 < 0.01 {
                                continue;
                            }
                            let mut min_eff = 1.0f32;
                            for &(dx, dy, w_d) in &offsets {
                                let nx = x as i32 + dx;
                                let ny = y as i32 + dy;
                                let na = if nx < 0 || ny < 0 || nx >= wu as i32 || ny >= hu as i32 {
                                    0.0
                                } else {
                                    src_a[ny as usize * wu + nx as usize]
                                };
                                let eff = 1.0 - (1.0 - na) * w_d;
                                if eff < min_eff {
                                    min_eff = eff;
                                }
                            }
                            mask[y * wu + x] = (a0 * (1.0 - min_eff)).clamp(0.0, 1.0);
                        }
                    }
                    Some((w, h, mask))
                })
                .as_ref()?;

            // Theme-matched dual-pole crystalline optical tinting for Jordan's exact Frostmark.
            let (top_rgb, mid_rgb, bot_rgb, spec_rgb) = match theme {
                VisualTheme::Frost => (
                    [150.0f32, 232.0, 255.0],
                    [92.0, 198.0, 236.0],
                    [56.0, 146.0, 206.0],
                    [236.0, 250.0, 255.0],
                ),
                VisualTheme::DeepDark => (
                    [146.0, 212.0, 236.0],
                    [92.0, 162.0, 196.0],
                    [54.0, 108.0, 144.0],
                    [216.0, 240.0, 252.0],
                ),
                // Signature `frost-glass.css` cyan -> electric blue -> royal violet refraction!
                VisualTheme::Neon => (
                    [72.0, 228.0, 255.0],
                    [96.0, 152.0, 255.0],
                    [164.0, 92.0, 255.0],
                    [224.0, 246.0, 255.0],
                ),
                VisualTheme::Matrix => (
                    [144.0, 255.0, 204.0],
                    [44.0, 234.0, 134.0],
                    [16.0, 164.0, 84.0],
                    [220.0, 255.0, 236.0],
                ),
            };

            let wf = (*w).max(1) as f32;
            let hf = (*h).max(1) as f32;
            let mut rgba = Vec::with_capacity((*w as usize) * (*h as usize) * 4);
            for y in 0..*h {
                let v = y as f32 / (hf - 1.0).max(1.0);
                let base_col = if v < 0.5 {
                    let k = v * 2.0;
                    [
                        top_rgb[0] + (mid_rgb[0] - top_rgb[0]) * k,
                        top_rgb[1] + (mid_rgb[1] - top_rgb[1]) * k,
                        top_rgb[2] + (mid_rgb[2] - top_rgb[2]) * k,
                    ]
                } else {
                    let k = (v - 0.5) * 2.0;
                    [
                        mid_rgb[0] + (bot_rgb[0] - mid_rgb[0]) * k,
                        mid_rgb[1] + (bot_rgb[1] - mid_rgb[1]) * k,
                        mid_rgb[2] + (bot_rgb[2] - mid_rgb[2]) * k,
                    ]
                };
                for x in 0..*w {
                    let ba = border_mask[(y * *w + x) as usize];
                    let a = (ba * 255.0).round().clamp(0.0, 255.0) as u8;
                    if a == 0 {
                        rgba.extend_from_slice(&[0, 0, 0, 0]);
                        continue;
                    }
                    let u = x as f32 / (wf - 1.0).max(1.0);
                    // Subtle 135° crystal specular catchlight gliding across the upper-left etched edges.
                    let d_spec = (u * 0.62 + v * 0.38) - 0.32;
                    let spec = (-d_spec * d_spec / 0.065).exp() * 0.44;
                    let r = (base_col[0] * (1.0 - spec) + spec_rgb[0] * spec)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    let g = (base_col[1] * (1.0 - spec) + spec_rgb[1] * spec)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    let b = (base_col[2] * (1.0 - spec) + spec_rgb[2] * spec)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    rgba.extend_from_slice(&[r, g, b, a]);
                }
            }
            Some(Arc::new(angel_glass::graphics::Picture {
                id: FROSTMARK_BASE_ID + slot as u32,
                width: *w,
                height: *h,
                rgba,
                cols: 0,
                rows: 0,
            }))
        })
        .clone()
}

pub(crate) fn handle_key(app: &mut App, code: KeyCode) -> bool {
    let Some(menu) = app.settings_menu.as_mut() else {
        return false;
    };
    match code {
        KeyCode::Esc | KeyCode::Char('q') => {
            app.settings_menu = None;
            app.request_redraw("settings closed");
            true
        }
        KeyCode::Up | KeyCode::Char('k') => {
            menu.selected = if menu.selected == 0 { 3 } else { menu.selected - 1 };
            true
        }
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => {
            menu.selected = (menu.selected + 1) % 4;
            true
        }
        KeyCode::BackTab => {
            menu.selected = if menu.selected == 0 { 3 } else { menu.selected - 1 };
            true
        }
        KeyCode::Char('1') => {
            apply_theme(app, VisualTheme::Frost);
            true
        }
        KeyCode::Char('2') => {
            apply_theme(app, VisualTheme::DeepDark);
            true
        }
        KeyCode::Char('3') => {
            apply_theme(app, VisualTheme::Neon);
            true
        }
        KeyCode::Char('4') => {
            apply_theme(app, VisualTheme::Matrix);
            true
        }
        KeyCode::Left | KeyCode::Char('h') => {
            let row = menu.selected;
            step_row(app, row, false);
            true
        }
        KeyCode::Right | KeyCode::Char('l') | KeyCode::Enter | KeyCode::Char(' ') => {
            let row = menu.selected;
            step_row(app, row, true);
            true
        }
        _ => true,
    }
}

pub(crate) fn apply_theme(app: &mut App, theme: VisualTheme) {
    let _ = set_visual_theme(theme, true);
    if let Some(menu) = app.settings_menu.as_mut() {
        menu.selected = 0;
    }
    crate::ui::behavior_state::note_panel_pulse(
        crate::ui::behavior_state::PanelPulseRoute::ComposerBus,
    );
    app.request_redraw(&format!("theme: {}", theme.label()));
}

pub(crate) fn step_row(app: &mut App, row: usize, forward: bool) {
    match row {
        0 => {
            let cur = visual_theme();
            let next = if forward { cur.next() } else { cur.prev() };
            let _ = set_visual_theme(next, true);
            crate::ui::behavior_state::note_panel_pulse(
                crate::ui::behavior_state::PanelPulseRoute::ComposerBus,
            );
            app.request_redraw(&format!("theme: {}", next.label()));
        }
        1 => {
            let cur = glass_lighting();
            let next = if forward { cur.next() } else { cur.prev() };
            let _ = set_glass_lighting(next, true);
            crate::ui::behavior_state::note_panel_pulse(
                crate::ui::behavior_state::PanelPulseRoute::ComposerBus,
            );
            app.request_redraw(&format!("glass lighting: {}", next.label()));
        }
        2 => {
            let cur = ambient_motion();
            let next = if forward { cur.next() } else { cur.prev() };
            let _ = set_ambient_motion(next, true);
            crate::ui::behavior_state::note_panel_pulse(
                crate::ui::behavior_state::PanelPulseRoute::ComposerBus,
            );
            app.request_redraw(&format!("ambient motion: {}", next.label()));
        }
        3 => {
            let next = border_bloom().toggled();
            let _ = set_border_bloom(next, true);
            crate::ui::behavior_state::note_panel_pulse(
                crate::ui::behavior_state::PanelPulseRoute::ComposerBus,
            );
            app.request_redraw(&format!("border bloom: {}", next.label()));
        }
        _ => {}
    }
}

pub(crate) fn render(frame: &mut Frame, app: &mut App) {
    let Some(menu) = app.settings_menu.as_ref() else {
        return;
    };
    let selected = menu.selected;
    let area = frame.area();
    let theme = visual_theme();
    let lighting = glass_lighting();
    let motion = ambient_motion();
    let bloom = border_bloom();
    let accent = theme_accent_fg();
    let soft = theme_dim_fg();

    #[cfg(feature = "glass")]
    if crate::ui::glass::active() && area.width >= MIN_COLS + 6 && area.height >= 24 {
        use angel_glass::card::{Card, CardButton, Entrance, Knight, TITLE_ROWS};

        let width = area.width.saturating_sub(8).min(MAX_COLS).max(MIN_COLS);
        let height: u16 = 25.min(area.height.saturating_sub(4));
        let card_area = Rect::new(
            area.x + area.width.saturating_sub(width) / 2,
            (area.y + area.height.saturating_sub(height) / 2)
                .max(area.y + 3.min(area.height)),
            width,
            height,
        );
        let mut buffer = Buffer::empty(Rect::new(0, 0, width, height));
        let right = width.saturating_sub(INSET);
        let room = usize::from(right.saturating_sub(INSET)).max(1);

        // Row 5: Rounded optical-glass active theme summary strip (`objective_strip`),
        // plugged directly into Concept B's left & right 3-wire wall bridges.
        let strip_y = TITLE_ROWS + 1;
        let strip_rect = Rect::new(INSET, strip_y, right.saturating_sub(INSET), 1);
        let mut sx = INSET + 1;
        if selected == 0 {
            sx = buffer
                .set_stringn(
                    sx,
                    strip_y,
                    "▸ ",
                    usize::from(right.saturating_sub(sx)),
                    Style::new().fg(accent).add_modifier(Modifier::BOLD),
                )
                .0;
        }
        sx = buffer
            .set_stringn(
                sx,
                strip_y,
                "THEME",
                usize::from(right.saturating_sub(sx)),
                Style::new().fg(accent).add_modifier(Modifier::BOLD),
            )
            .0;
        sx = buffer
            .set_stringn(
                sx,
                strip_y,
                format!(" · {}  —  ", theme.short_name()),
                usize::from(right.saturating_sub(sx)),
                Style::new().fg(BRIGHT).add_modifier(Modifier::BOLD),
            )
            .0;
        buffer.set_stringn(
            sx,
            strip_y,
            theme.tagline(),
            usize::from(right.saturating_sub(sx + 1)),
            Style::new().fg(soft),
        );

        // Optical preferences chamber (rows 8..=15) floating cleanly over Jordan's Frostmark.
        let sec_y = strip_y + 2;
        buffer.set_stringn(
            INSET,
            sec_y,
            "OPTICAL LIGHTING & MOTION",
            room,
            Style::new().fg(soft).add_modifier(Modifier::BOLD),
        );

        let rows: [(&str, &str, &str, usize); 3] = [
            ("Glass Lighting", lighting.label(), lighting.hint(), 1),
            ("Ambient Motion", motion.label(), motion.hint(), 2),
            ("Border Bloom", bloom.label(), bloom.hint(), 3),
        ];
        let mut hits: Vec<(Rect, WorldButton)> = Vec::new();
        for (idx, (name, value, hint, row_id)) in rows.into_iter().enumerate() {
            let y = sec_y + 2 + (idx as u16) * 3;
            if y + 4 >= height {
                break;
            }
            let focused = selected == row_id;
            let lead = if focused { "▸ " } else { "  " };
            let name_style = if focused {
                Style::new().fg(BRIGHT).add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(TEXT)
            };
            let val_text = format!("◂  {value}  ▸");
            let val_w = val_text.chars().count() as u16;
            let val_x = right.saturating_sub(val_w);
            let mut x = INSET;
            x = buffer
                .set_stringn(x, y, lead, usize::from(val_x.saturating_sub(x)), Style::new().fg(accent).add_modifier(Modifier::BOLD))
                .0;
            buffer.set_stringn(x, y, name, usize::from(val_x.saturating_sub(x)), name_style);
            if focused {
                buffer.set_stringn(
                    val_x,
                    y,
                    &val_text,
                    usize::from(right.saturating_sub(val_x)),
                    Style::new().fg(accent).add_modifier(Modifier::BOLD),
                );
            } else {
                let mut vx = val_x;
                vx = buffer
                    .set_stringn(vx, y, "◂  ", usize::from(right.saturating_sub(vx)), Style::new().fg(soft))
                    .0;
                vx = buffer
                    .set_stringn(vx, y, value, usize::from(right.saturating_sub(vx)), Style::new().fg(TEXT))
                    .0;
                buffer.set_stringn(vx, y, "  ▸", usize::from(right.saturating_sub(vx)), Style::new().fg(soft));
            }
            buffer.set_stringn(
                INSET + 2,
                y + 1,
                hint,
                room.saturating_sub(2),
                Style::new().fg(soft).add_modifier(Modifier::ITALIC),
            );
            hits.push((
                Rect::new(card_area.x + INSET, card_area.y + y, right.saturating_sub(INSET), 2),
                WorldButton::SettingsRow(row_id),
            ));
        }

        // Lower hardware button bay: 4 tactile GPU SDF `NotchedFrame { style: 2 }` theme buttons.
        // Active theme lights up with `frost-glass.css` top catchlight + colored shadow underglow
        // and drives Concept B's live 45°-chamfered signal bus straight into the Fantasia rail!
        let btn_y = height.saturating_sub(6);
        let gap: u16 = 2;
        let total_w = right.saturating_sub(INSET);
        let btn_w = total_w.saturating_sub(gap * 3) / 4;
        let mut buttons: Vec<CardButton> = Vec::with_capacity(4);
        for (i, candidate) in VisualTheme::ALL.into_iter().enumerate() {
            let bx = INSET + (i as u16) * (btn_w + gap);
            let bw = if i == 3 {
                right.saturating_sub(bx)
            } else {
                btn_w
            };
            let is_active = candidate == theme;
            let is_focused = selected == 0 && is_active;
            buttons.push(CardButton {
                rect: Rect::new(bx, btn_y, bw, 1),
                primary: is_active,
                focused: is_focused,
                gold: false,
                danger: false,
            });
            let dot = if is_active { "●" } else { "○" };
            let label = format!("{dot} {} {}", i + 1, candidate.short_name());
            let label_w = label.chars().count() as u16;
            let tx = bx + bw.saturating_sub(label_w) / 2;
            let style = if is_active {
                Style::new().fg(BRIGHT).add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(TEXT)
            };
            buffer.set_stringn(tx, btn_y, &label, usize::from(bw), style);
            hits.push((
                Rect::new(card_area.x + bx, card_area.y + btn_y.saturating_sub(1), bw, 3),
                WorldButton::SettingsTheme(candidate),
            ));
        }

        // Keybind hint row (`height - 3`) + iconic centered `"❄ made by frosty40"` footer (`height - 2`).
        let keys_y = height.saturating_sub(3);
        let keys = [("↑↓", "select"), ("←→", "change"), ("1-4", "theme"), ("Esc", "close")];
        let mut kx = INSET;
        for (key, word) in keys {
            kx = buffer
                .set_stringn(kx, keys_y, key, usize::from(right.saturating_sub(kx)), Style::new().fg(accent))
                .0;
            kx = buffer
                .set_stringn(kx, keys_y, format!(" {word}"), usize::from(right.saturating_sub(kx)), Style::new().fg(soft))
                .0;
            kx = kx.saturating_add(4).min(right);
        }

        let sig_y = height.saturating_sub(2);
        let sig = "◈  made by frosty40";
        let sig_w = sig.chars().count() as u16;
        let sig_x = width.saturating_sub(sig_w) / 2;
        buffer.set_stringn(
            sig_x,
            sig_y,
            "◈",
            2,
            Style::new().fg(accent),
        );
        buffer.set_stringn(
            sig_x + 3,
            sig_y,
            "made by frosty40",
            usize::from(width.saturating_sub(sig_x + 3)),
            Style::new().fg(soft).add_modifier(Modifier::ITALIC),
        );

        if let Some(mut card) = Card::new(card_area, buffer) {
            card.title = "Settings".into();
            card.serial = 0x5E77_1A65;
            card.knight = Knight::Present;
            card.entrance = Entrance::Pop;
            card.objective_strip = Some(strip_rect);
            card.buttons = buttons;
            card.watermark = frostmark_picture(theme);
            card.watermark_opacity = 0.15;
            crate::ui::glass::set_card(Some(card));
            app.world_buttons.retain(|(_, button)| {
                !matches!(
                    button,
                    WorldButton::SettingsTheme(_) | WorldButton::SettingsRow(_)
                )
            });
            app.world_buttons.extend(hits);
            return;
        }
    }

    // Non-glass terminal fallback (crisp framed modal with all 4 themes & `"made by frosty40"`).
    let width = area.width.min(68).max(40);
    let height = area.height.min(18).max(12);
    let popup = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    );
    let mut card = Buffer::empty(Rect::new(0, 0, width, height));
    let right = width.saturating_sub(INSET);
    let room = usize::from(right.saturating_sub(INSET)).max(1);
    let theme_line = VisualTheme::ALL
        .into_iter()
        .enumerate()
        .map(|(i, t)| {
            if t == theme {
                format!("[● {} {}]", i + 1, t.short_name())
            } else {
                format!(" {} {} ", i + 1, t.short_name())
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    card.set_stringn(INSET, 3, &theme_line, room, Style::new().fg(accent).add_modifier(Modifier::BOLD));
    card.set_stringn(INSET, 4, theme.tagline(), room, Style::new().fg(soft));
    let opts = [
        ("Glass Lighting", lighting.label(), 1usize),
        ("Ambient Motion", motion.label(), 2usize),
        ("Border Bloom", bloom.label(), 3usize),
    ];
    for (i, (label, val, id)) in opts.into_iter().enumerate() {
        let y = 6 + (i as u16) * 2;
        if y + 3 >= height {
            break;
        }
        let mark = if selected == id { "▸ " } else { "  " };
        card.set_stringn(
            INSET,
            y,
            format!("{mark}{label}: ◂ {val} ▸"),
            room,
            if selected == id {
                Style::new().fg(BRIGHT).add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(TEXT)
            },
        );
    }
    let sig = "◈ made by frosty40";
    let sig_x = width.saturating_sub(sig.chars().count() as u16) / 2;
    card.set_stringn(
        sig_x,
        height.saturating_sub(2),
        sig,
        room,
        Style::new().fg(soft),
    );
    Clear.render(popup, frame.buffer_mut());
    crate::ui::views::setup_view::paint_box_tinted(
        frame.buffer_mut(),
        popup,
        "Settings",
        &card,
        accent,
    );
}
