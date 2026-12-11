//! `/loop` as an Arthurian-cyber Autonomous Run Console.
//!
//! In the Glass window it renders as a clear glass card (`angel_glass::card`)
//! crowned by bespoke Night-Watch procedural telemetry art: a moonlit Keep
//! silhouette beneath a sweeping phosphor orbital arc and an illuminated
//! Excalibur crest beside the objective, followed by three unmistakable budget
//! pickers (`ITERATIONS` / `ROLLS`, `TIME LIMIT`, `TOKEN CAP`), a live
//! run-envelope summary line, and `LAUNCH LOOP`. In a terminal it renders the
//! exact same layout inside angelX's steel-blue HUD box with crisp Braille
//! rendering of the same Night-Watch art. Once launched, the loop docks into a
//! cohesive orbital watch ticker beneath the shell header until it completes.

use crate::drive::loop_dialog::{
    LoopDialogAction, LoopDialogFocus, LoopDialogHit, LoopLaunchDialog, Picker,
};
use crate::ui::hud::{
    HUD_BLUE, HUD_DIM, HUD_GOLD, HUD_PHOSPHOR, HUD_TEXT, HUD_VERIFIED, modal_bg, pick_bg,
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    widgets::{Block, BorderType, Borders, Clear, Widget},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

const TEXT: Color = HUD_TEXT;
fn soft_fg() -> Color {
    crate::ui::hud::theme_dim_fg()
}
fn faint_fg() -> Color {
    match crate::ui::hud::visual_theme() {
        crate::ui::hud::VisualTheme::Matrix => Color::Rgb(42, 92, 62),
        crate::ui::hud::VisualTheme::Neon => Color::Rgb(84, 88, 128),
        _ => Color::Rgb(42, 74, 102),
    }
}
fn edge_fg() -> Color {
    match crate::ui::hud::visual_theme() {
        crate::ui::hud::VisualTheme::Matrix => Color::Rgb(54, 212, 126),
        crate::ui::hud::VisualTheme::Neon => Color::Rgb(118, 178, 255),
        _ => HUD_BLUE,
    }
}
const BRIGHT: Color = Color::Rgb(234, 246, 255);
fn accent_fg() -> Color {
    crate::ui::hud::theme_accent_fg()
}
const GOLD: Color = HUD_GOLD;
const READY: Color = HUD_VERIFIED;
const SOFT: Color = HUD_DIM;
const FAINT: Color = Color::Rgb(42, 74, 102);
const EDGE: Color = HUD_BLUE;

const MAX_COLS: u16 = 86;
const MIN_COLS: u16 = 60;
const INSET: u16 = 3;
const FILM_ROWS: u16 = 13;
const FILM_MIN_ROWS: u16 = 6;
const GOAL_ROWS: u16 = 6;
const GOAL_COLS: u16 = 26;
const VALUE_COLS: u16 = 9;
const CHRONO_ROWS: u16 = 8;

const CANCEL: &str = "CANCEL";

fn start_label(dialog: &LoopLaunchDialog) -> &'static str {
    if dialog.is_handoff_rl() {
        "LAUNCH RL"
    } else if dialog.is_podrace() {
        "LAUNCH MARATHON"
    } else {
        "LAUNCH LOOP"
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Plan {
    pub(crate) width: u16,
    pub(crate) film_rows: u16,
    pub(crate) goal_rows: u16,
}

impl Plan {
    pub(crate) fn height(&self, title_rows: u16) -> u16 {
        let film = if self.film_rows > 0 {
            self.film_rows + 1
        } else {
            0
        };
        if self.goal_rows == 0 && self.film_rows > 0 {
            // Modern Glass Chronometer layout:
            // objective(2) + chrono_dials(9) + summary(2) + buttons(2) + bottom_pad(1) = 16
            return title_rows + self.film_rows + 16;
        }
        let goal = if self.goal_rows > 0 {
            self.goal_rows + 1
        } else {
            3
        };
        // pickers(4) + summary(2) + buttons(2) + keys(1) + bottom border(1) = 10
        title_rows + film + goal + 10
    }
}

pub(crate) fn plan(root: Rect, title_rows: u16, pictures: bool, margin: u16) -> Option<Plan> {
    let width = root.width.saturating_sub(8).min(MAX_COLS);
    if width < MIN_COLS {
        return None;
    }
    let room = root.height.saturating_sub(margin);
    let fits = |p: Plan| p.height(title_rows) <= room;
    if pictures {
        for film_rows in (FILM_MIN_ROWS..=FILM_ROWS).rev() {
            let p = Plan {
                width,
                film_rows,
                goal_rows: GOAL_ROWS,
            };
            if fits(p) {
                return Some(p);
            }
        }
        let p = Plan {
            width,
            film_rows: 0,
            goal_rows: GOAL_ROWS,
        };
        if fits(p) {
            return Some(p);
        }
    }
    let p = Plan {
        width,
        film_rows: 0,
        goal_rows: 0,
    };
    fits(p).then_some(p)
}

pub(crate) fn glass_plan(root: Rect, title_rows: u16, margin: u16) -> Option<Plan> {
    let width = root.width.saturating_sub(8).min(MAX_COLS);
    if width < MIN_COLS {
        return None;
    }
    let room = root.height.saturating_sub(margin);
    let fits = |p: Plan| p.height(title_rows) <= room;
    for film_rows in (FILM_MIN_ROWS..=FILM_ROWS).rev() {
        let p = Plan {
            width,
            film_rows,
            goal_rows: 0,
        };
        if fits(p) {
            return Some(p);
        }
    }
    plan(root, title_rows, false, margin)
}

pub(crate) struct Composed {
    pub(crate) buffer: Buffer,
    pub(crate) cursor: Option<u16>,
    pub(crate) cursor_cols: Option<(u16, u16)>,
    pub(crate) hits: Vec<LoopDialogHit>,
    pub(crate) film: Option<Rect>,
    pub(crate) goal: Option<Rect>,
    pub(crate) lower_chamber: Option<Rect>,
    pub(crate) objective_strip: Option<Rect>,
    pub(crate) dials: Vec<angel_glass::card::CardDial>,
    pub(crate) buttons: Vec<angel_glass::card::CardButton>,
}

pub(crate) fn title(dialog: &LoopLaunchDialog) -> &'static str {
    match (dialog.is_handoff_rl(), dialog.is_podrace(), dialog.deli) {
        (true, true, _) => "Autonomous Handoff RL · 5-Day Marathon",
        (true, false, _) => "Autonomous Handoff RL",
        (false, true, _) => "Autonomous Loop · 5-Day Marathon",
        (false, false, true) => "Deli Deliberation Loop",
        (false, false, false) => "Autonomous Loop Console",
    }
}

fn iter_word(dialog: &LoopLaunchDialog) -> &'static str {
    if dialog.is_handoff_rl() {
        "ROLLS"
    } else {
        "ITERATIONS"
    }
}

fn objective(dialog: &LoopLaunchDialog) -> String {
    let task = dialog.task.split_whitespace().collect::<Vec<_>>().join(" ");
    if task.is_empty() {
        "the active goal".to_string()
    } else {
        task
    }
}

fn envelope_summary(dialog: &LoopLaunchDialog) -> String {
    let settings = dialog.settings();
    let mode = match (dialog.is_handoff_rl(), dialog.is_podrace(), dialog.deli) {
        (true, true, _) => "Handoff RL marathon",
        (true, false, _) => "Handoff RL",
        (false, true, _) => "5-day marathon",
        (false, false, true) => "Deli loop",
        (false, false, false) => "Autonomous loop",
    };
    let iters = if settings.max_iters == 0 {
        if dialog.is_handoff_rl() {
            "unbounded rolls".to_string()
        } else {
            "unbounded iters".to_string()
        }
    } else if dialog.is_handoff_rl() {
        format!("up to {} rolls", settings.max_iters)
    } else {
        format!("up to {} iters", settings.max_iters)
    };
    let time = if settings.deadline_secs == 0 {
        "no time limit".to_string()
    } else {
        format!("{} limit", duration_words(settings.deadline_secs))
    };
    let tokens = if settings.token_budget == 0 {
        "no token cap".to_string()
    } else {
        format!("{} token cap", fuel_words(settings.token_budget))
    };
    format!("◈ {mode} · {iters} · {time} · {tokens}")
}

fn duration_words(secs: u64) -> String {
    if secs % 86_400 == 0 && secs > 86_400 {
        format!("{}d", secs / 86_400)
    } else if secs % 3_600 == 0 && secs >= 3_600 {
        format!("{}h", secs / 3_600)
    } else if secs % 60 == 0 && secs >= 60 {
        format!("{}m", secs / 60)
    } else {
        ticker_clock(secs)
    }
}

fn wrap(text: &str, width: usize, most: usize) -> Vec<String> {
    if width == 0 || most == 0 {
        return Vec::new();
    }
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.width() + 1 + word.width() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        for ch in word.chars() {
            if line.width() + ch.width().unwrap_or(0) > width {
                lines.push(std::mem::take(&mut line));
            }
            line.push(ch);
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    if lines.len() > most {
        lines.truncate(most);
        if let Some(last) = lines.last_mut() {
            while last.width() + 1 > width {
                last.pop();
            }
            last.push('…');
        }
    }
    lines
}

fn fit(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_string();
    }
    let mut out = String::new();
    for ch in text.chars() {
        if out.width() + ch.width().unwrap_or(0) + 1 > width {
            break;
        }
        out.push(ch);
    }
    if width > 0 {
        out.push('…')
    }
    out
}

pub(crate) fn compose(
    dialog: &LoopLaunchDialog,
    plan: Plan,
    title_rows: u16,
    glass: bool,
) -> Composed {
    if glass && plan.film_rows > 0 && plan.goal_rows == 0 {
        return compose_glass_chronometer(dialog, plan, title_rows);
    }
    let width = plan.width;
    let height = plan.height(title_rows);
    let mut buffer = Buffer::empty(Rect::new(0, 0, width, height));
    let mut hits = Vec::new();
    let right = width.saturating_sub(INSET);
    let mut y = title_rows;

    let film = (plan.film_rows > 0).then(|| {
        if glass {
            Rect::new(0, y, width, plan.film_rows)
        } else {
            Rect::new(2, y, width.saturating_sub(4), plan.film_rows)
        }
    });
    if film.is_some() {
        y += plan.film_rows + 1;
    }

    let label = if dialog.is_handoff_rl() {
        "CAMPAIGN"
    } else {
        "OBJECTIVE"
    };
    let goal = (plan.goal_rows > 0).then(|| Rect::new(INSET, y, GOAL_COLS, plan.goal_rows));
    if let Some(goal) = goal {
        let x = goal.right() + 3;
        let room = usize::from(right.saturating_sub(x)).max(1);
        let lines = wrap(
            &objective(dialog),
            room,
            usize::from(plan.goal_rows.saturating_sub(2)).max(1),
        );
        let top = y + (plan.goal_rows.saturating_sub(lines.len() as u16 + 1)) / 2;
        buffer.set_stringn(
            x,
            top,
            label,
            room,
            Style::new().fg(EDGE).add_modifier(Modifier::BOLD),
        );
        for (i, line) in lines.iter().enumerate() {
            let ink = if i == 0 { BRIGHT } else { TEXT };
            buffer.set_stringn(x, top + 1 + i as u16, line, room, Style::new().fg(ink));
        }
        y += plan.goal_rows + 1;
    } else {
        let x = INSET + label.len() as u16 + 2;
        let room = usize::from(right.saturating_sub(x)).max(1);
        buffer.set_stringn(
            INSET,
            y,
            label,
            usize::from(right - INSET),
            Style::new().fg(EDGE).add_modifier(Modifier::BOLD),
        );
        for (i, line) in wrap(&objective(dialog), room, 2).iter().enumerate() {
            let ink = if i == 0 { BRIGHT } else { TEXT };
            buffer.set_stringn(x, y + i as u16, line, room, Style::new().fg(ink));
        }
        y += 3;
    }

    let column = (width.saturating_sub(2 * INSET)) / 3;
    let pickers = dialog.pickers();
    let focus = dialog.focus();
    let mut cursor = None;
    let mut cursor_cols = None;
    for (i, picker) in pickers.iter().enumerate() {
        let x = INSET + i as u16 * column;
        let focused = picker.focus == focus;
        let name = match picker.focus {
            LoopDialogFocus::Iterations => iter_word(dialog),
            LoopDialogFocus::Duration => "TIME LIMIT",
            _ => "TOKEN CAP",
        };
        buffer.set_stringn(
            x,
            y,
            name,
            usize::from(column),
            Style::new()
                .fg(if focused { accent_fg() } else { SOFT })
                .add_modifier(if focused {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
        );
        let span = picker_value(
            &mut buffer,
            x,
            y + 1,
            column.saturating_sub(2),
            picker,
            focused,
            glass,
        );
        hits.push(LoopDialogHit {
            rect: Rect::new(x, y + 1, 2, 1),
            action: picker.step(false),
        });
        hits.push(LoopDialogHit {
            rect: Rect::new(x + span - 2, y + 1, 2, 1),
            action: picker.step(true),
        });
        strip(
            &mut buffer,
            x,
            y + 2,
            column.saturating_sub(2),
            picker,
            &mut hits,
        );
        if focused {
            cursor = Some(y + 1);
            cursor_cols = Some((x, span));
        }
    }
    y += 4;

    // Live run-envelope summary bar so limits are unmistakable before launch.
    let summary = fit(&envelope_summary(dialog), usize::from(right - INSET));
    let summary_style = if dialog.is_podrace() {
        Style::new().fg(GOLD)
    } else {
        Style::new().fg(EDGE)
    };
    buffer.set_stringn(
        INSET,
        y,
        &summary,
        usize::from(right - INSET),
        summary_style,
    );
    y += 2;

    let start_word = start_label(dialog);
    let gap = 6;
    let total = start_word.len() as u16 + gap + CANCEL.len() as u16;
    let sx = (width.saturating_sub(total)) / 2;
    let cx = sx + start_word.len() as u16 + gap;
    let start_focused = focus == LoopDialogFocus::Start;
    let cancel_focused = focus == LoopDialogFocus::Cancel;
    let pick = pick_bg();
    let shade = |on: bool, style: Style| {
        if on && !glass {
            style.bg(pick)
        } else {
            style
        }
    };
    let start_style = if start_focused {
        Style::new().fg(READY).add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(accent_fg()).add_modifier(Modifier::BOLD)
    };
    let cancel_style = if cancel_focused {
        Style::new().fg(BRIGHT).add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(SOFT)
    };
    if !glass {
        for (on, x, w) in [
            (start_focused, sx, start_word.len() as u16),
            (cancel_focused, cx, CANCEL.len() as u16),
        ] {
            if on {
                buffer.set_stringn(
                    x - 1,
                    y,
                    " ".repeat(usize::from(w) + 2),
                    usize::from(w) + 2,
                    Style::new().bg(pick),
                );
            }
        }
    }
    buffer.set_stringn(
        sx,
        y,
        start_word,
        start_word.len(),
        shade(start_focused, start_style),
    );
    buffer.set_stringn(
        cx,
        y,
        CANCEL,
        CANCEL.len(),
        shade(cancel_focused, cancel_style),
    );
    hits.push(LoopDialogHit {
        rect: Rect::new(sx - 1, y, start_word.len() as u16 + 2, 1),
        action: LoopDialogAction::Start,
    });
    hits.push(LoopDialogHit {
        rect: Rect::new(cx - 1, y, CANCEL.len() as u16 + 2, 1),
        action: LoopDialogAction::Cancel,
    });
    if start_focused || cancel_focused {
        cursor = Some(y);
        cursor_cols = Some(if start_focused {
            (sx, start_word.len() as u16)
        } else {
            (cx, CANCEL.len() as u16)
        });
    }
    y += 2;

    let keys: &[(&str, &str)] = if dialog.custom_entry_active() {
        if dialog.is_handoff_rl() {
            &[
                ("0-9", "rolls"),
                ("⌫", "edit"),
                ("Enter", "set"),
                ("Esc", "drop it"),
            ]
        } else {
            &[
                ("0-9", "iters"),
                ("⌫", "edit"),
                ("Enter", "set"),
                ("Esc", "drop it"),
            ]
        }
    } else {
        &[
            ("Tab", "next"),
            ("← →", "adjust"),
            ("Enter", "launch"),
            ("Esc", "cancel"),
        ]
    };
    let mut x = INSET;
    let words_width: usize = keys
        .iter()
        .map(|(key, word)| key.width() + 1 + word.width())
        .sum();
    let gap = (usize::from(right - INSET).saturating_sub(words_width) / (keys.len() - 1)).min(5);
    for (key, word) in keys {
        x = buffer
            .set_stringn(
                x,
                y,
                key,
                usize::from(right.saturating_sub(x)),
                Style::new().fg(accent_fg()),
            )
            .0;
        x = buffer
            .set_stringn(
                x,
                y,
                format!(" {word}{}", " ".repeat(gap)),
                usize::from(right.saturating_sub(x)),
                Style::new().fg(SOFT),
            )
            .0;
    }
    Composed {
        buffer,
        cursor,
        cursor_cols,
        hits,
        film,
        goal,
        lower_chamber: None,
        objective_strip: None,
        dials: Vec::new(),
        buttons: Vec::new(),
    }
}

/// Modern Glass `/loop` Acceptance Card (locked Concept B):
/// - Zoomed-in distance-modulated Bayer dither Camelot Citadel + single angled PCB border
/// - Reusable Whisper `sacred-grid.art` 2x6 hexagonal Flower-of-Life lower chamber backdrop
/// - Unobstructed thin-line Objective strip (zero primitive circle/linework)
/// - Three GPU 270° Chronometer Rotary Arc Dials (`250/∞`, `24h/∞`, `250M/∞`)
/// - Modern expanded optical-glass `CANCEL` and `◈ LAUNCH LOOP` buttons
fn compose_glass_chronometer(
    dialog: &LoopLaunchDialog,
    plan: Plan,
    title_rows: u16,
) -> Composed {
    let width = plan.width;
    let height = plan.height(title_rows);
    let mut buffer = Buffer::empty(Rect::new(0, 0, width, height));
    let mut hits = Vec::new();
    let mut dials = Vec::new();
    let mut buttons = Vec::new();
    let right = width.saturating_sub(INSET);
    let inner_w = right.saturating_sub(INSET);
    let mut y = title_rows;

    // 1. Zoomed Camelot banner + single angled PCB chamfer border at bottom edge.
    let film = Some(Rect::new(0, y, width, plan.film_rows));
    y += plan.film_rows;

    // 2. Lower chamber hosts the whisper `sacred-grid.art` 2x6 hexagonal Flower-of-Life backdrop.
    let lower_chamber = Some(Rect::new(0, y, width, height.saturating_sub(y)));
    y += 1;

    // 3. Unobstructed thin-line Objective strip (zero primitive circle/linework).
    let objective_strip = Some(Rect::new(INSET, y, inner_w, 1));
    let label = if dialog.is_handoff_rl() {
        "CAMPAIGN"
    } else {
        "OBJECTIVE"
    };
    let mut ox = INSET + 2;
    ox = buffer
        .set_stringn(
            ox,
            y,
            label,
            usize::from(right.saturating_sub(ox)),
            Style::new().fg(accent_fg()).add_modifier(Modifier::BOLD),
        )
        .0;
    ox = buffer
        .set_stringn(
            ox,
            y,
            "  │  ",
            usize::from(right.saturating_sub(ox)),
            Style::new().fg(faint_fg()),
        )
        .0;
    let obj_room = usize::from(right.saturating_sub(ox).saturating_sub(1)).max(1);
    let obj_text = fit(&objective(dialog), obj_room);
    buffer.set_stringn(ox, y, &obj_text, obj_room, Style::new().fg(BRIGHT));
    y += 2;

    // 4. Three GPU 270° Chronometer Rotary Arc Dials (`ITERATIONS`, `TIME LIMIT`, `TOKEN CAP`).
    let pickers = dialog.pickers();
    let focus = dialog.focus();
    let col_gap: u16 = 2;
    let col_w = (inner_w.saturating_sub(col_gap * 2)) / 3;
    let total_dials_w = col_w * 3 + col_gap * 2;
    let base_x = INSET + (inner_w.saturating_sub(total_dials_w)) / 2;
    let dial_top = y;

    for (i, picker) in pickers.iter().enumerate() {
        let bx = base_x + i as u16 * (col_w + col_gap);
        let focused = picker.focus == focus;
        let (name, unit) = match picker.focus {
            LoopDialogFocus::Iterations => (
                iter_word(dialog),
                if dialog.is_handoff_rl() { "ROLLS" } else { "ITERS" },
            ),
            LoopDialogFocus::Duration => ("TIME LIMIT", "CLOCK"),
            _ => ("TOKEN CAP", "TOKENS"),
        };

        // Centered dial title on top row of the bay.
        let title_x = bx + col_w.saturating_sub(name.width() as u16) / 2;
        buffer.set_stringn(
            title_x,
            dial_top,
            name,
            usize::from(col_w),
            Style::new()
                .fg(if focused { accent_fg() } else { soft_fg() })
                .add_modifier(if focused {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
        );

        // Compute normalized arc progress `0.0..=1.0` across the discrete stops.
        // For Iterations, ignore the trailing "custom" slot when computing preset arc position
        // unless custom is actively selected.
        let visible_stops = if matches!(picker.focus, LoopDialogFocus::Iterations) && !picker.entry && picker.selected < picker.choices.len().saturating_sub(1) {
            picker.choices.len().saturating_sub(1)
        } else {
            picker.choices.len()
        };
        let denom = visible_stops.saturating_sub(1).max(1) as f32;
        let arc_val = (picker.selected.min(visible_stops.saturating_sub(1)) as f32 / denom).clamp(0.0, 1.0);

        // Centered 270° GPU Chronometer Arc rect spanning rows `dial_top + 1 .. dial_top + 7` (6 rows ~150px!).
        let arc_w = col_w.min(18);
        let arc_x = bx + (col_w.saturating_sub(arc_w)) / 2;
        let arc_rect = Rect::new(arc_x, dial_top + 1, arc_w, 6);
        let bay_rect = Rect::new(bx, dial_top, col_w, CHRONO_ROWS);
        dials.push(angel_glass::card::CardDial {
            rect: arc_rect,
            bay: bay_rect,
            value: arc_val,
            focused,
            gold: dialog.is_podrace() && matches!(picker.focus, LoopDialogFocus::Duration),
        });

        // Centered crisp readout inside the Chronometer inner disc.
        let is_endless = picker.value == "endless" || picker.value == "∞";
        let display_val = if is_endless {
            "∞".to_string()
        } else {
            fit(&picker.value, usize::from(arc_w.saturating_sub(4)))
        };
        let val_x = bx + col_w.saturating_sub(display_val.width() as u16) / 2;
        buffer.set_stringn(
            val_x,
            dial_top + 3,
            &display_val,
            usize::from(col_w),
            Style::new()
                .fg(if is_endless { accent_fg() } else { BRIGHT })
                .add_modifier(Modifier::BOLD),
        );
        let sub_label = if is_endless { "ENDLESS" } else { unit };
        let sub_x = bx + col_w.saturating_sub(sub_label.width() as u16) / 2;
        buffer.set_stringn(
            sub_x,
            dial_top + 4,
            sub_label,
            usize::from(col_w),
            Style::new().fg(soft_fg()),
        );

        // Left half of the Chronometer dial steps down; right half steps up (tactile sweep clicks).
        let half_w = col_w / 2;
        hits.push(LoopDialogHit {
            rect: Rect::new(bx, dial_top, half_w, CHRONO_ROWS.saturating_sub(1)),
            action: picker.step(false),
        });
        hits.push(LoopDialogHit {
            rect: Rect::new(bx + half_w, dial_top, col_w.saturating_sub(half_w), CHRONO_ROWS.saturating_sub(1)),
            action: picker.step(true),
        });

        // Centered clickable preset stop marks along the bottom row of each Chronometer bay.
        let stop_choices: Vec<(usize, String)> = picker
            .choices
            .iter()
            .enumerate()
            .filter(|(idx, c)| {
                !(matches!(picker.focus, LoopDialogFocus::Iterations)
                    && *idx == picker.choices.len().saturating_sub(1)
                    && c.as_str() == "custom"
                    && !picker.entry)
            })
            .map(|(idx, c)| (idx, c.clone()))
            .collect();
        let gap: u16 = 2;
        let stops_w: u16 = stop_choices
            .iter()
            .map(|(_, c)| c.width() as u16)
            .sum::<u16>()
            + gap * stop_choices.len().saturating_sub(1) as u16;
        let stop_gap = if stops_w <= col_w { gap } else { 1 };
        let total_w: u16 = stop_choices
            .iter()
            .map(|(_, c)| c.width() as u16)
            .sum::<u16>()
            + stop_gap * stop_choices.len().saturating_sub(1) as u16;
        let mut sx = bx + col_w.saturating_sub(total_w) / 2;
        let sy = dial_top + CHRONO_ROWS - 1;
        for (orig_idx, label) in stop_choices {
            let lw = label.width() as u16;
            if sx + lw > bx + col_w {
                break;
            }
            let chosen = orig_idx == picker.selected;
            let st = if chosen {
                Style::new()
                    .fg(if picker.entry { GOLD } else { accent_fg() })
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(faint_fg())
            };
            buffer.set_stringn(sx, sy, &label, usize::from(lw), st);
            hits.push(LoopDialogHit {
                rect: Rect::new(sx, sy, lw, 1),
                action: (picker.action)(orig_idx),
            });
            sx += lw + stop_gap;
        }
    }
    y += CHRONO_ROWS + 1;

    // 5. Clean run-envelope telemetry summary line.
    let summary = fit(&envelope_summary(dialog), usize::from(inner_w));
    let summary_style = if dialog.is_podrace() {
        Style::new().fg(GOLD)
    } else {
        Style::new().fg(edge_fg())
    };
    buffer.set_stringn(INSET, y, &summary, usize::from(inner_w), summary_style);
    y += 2;

    // 6. Modern expanded optical-glass buttons anchored cleanly on the right + quiet key hints on left.
    let start_word = format!("◈ {}", start_label(dialog));
    let launch_w: u16 = 24.min(inner_w / 2);
    let cancel_w: u16 = 16.min(inner_w / 4);
    let btn_gap: u16 = 2;
    let launch_x = right.saturating_sub(launch_w);
    let cancel_x = launch_x.saturating_sub(btn_gap + cancel_w);
    let start_focused = focus == LoopDialogFocus::Start;
    let cancel_focused = focus == LoopDialogFocus::Cancel;

    buttons.push(angel_glass::card::CardButton {
        rect: Rect::new(cancel_x, y, cancel_w, 1),
        primary: false,
        focused: cancel_focused,
        gold: false,
        danger: false,
    });
    buttons.push(angel_glass::card::CardButton {
        rect: Rect::new(launch_x, y, launch_w, 1),
        primary: true,
        focused: start_focused,
        gold: dialog.is_podrace(),
        danger: false,
    });

    let c_text_x = cancel_x + cancel_w.saturating_sub(CANCEL.width() as u16) / 2;
    buffer.set_stringn(
        c_text_x,
        y,
        CANCEL,
        usize::from(cancel_w),
        Style::new()
            .fg(if cancel_focused { BRIGHT } else { TEXT })
            .add_modifier(Modifier::BOLD),
    );
    let l_text_x = launch_x + launch_w.saturating_sub(start_word.width() as u16) / 2;
    buffer.set_stringn(
        l_text_x,
        y,
        &start_word,
        usize::from(launch_w),
        Style::new()
            .fg(if start_focused { BRIGHT } else { Color::Rgb(240, 251, 255) })
            .add_modifier(Modifier::BOLD),
    );
    hits.push(LoopDialogHit {
        rect: Rect::new(cancel_x, y.saturating_sub(1), cancel_w, 3),
        action: LoopDialogAction::Cancel,
    });
    hits.push(LoopDialogHit {
        rect: Rect::new(launch_x, y.saturating_sub(1), launch_w, 3),
        action: LoopDialogAction::Start,
    });

    // Quiet keyboard hints tucked cleanly on the far left of the footer row.
    let hints: &[(&str, &str)] = if dialog.custom_entry_active() {
        &[("0-9", "iters"), ("Enter", "set"), ("Esc", "drop")]
    } else {
        &[("Tab", "focus"), ("← →", "sweep"), ("Esc", "cancel")]
    };
    let hint_limit = cancel_x.saturating_sub(2);
    let mut hx = INSET;
    for (key, word) in hints {
        let seg_w = (key.width() + 1 + word.width() + 2) as u16;
        if hx + seg_w > hint_limit {
            break;
        }
        hx = buffer
            .set_stringn(
                hx,
                y,
                key,
                usize::from(hint_limit.saturating_sub(hx)),
                Style::new().fg(accent_fg()),
            )
            .0;
        hx = buffer
            .set_stringn(
                hx,
                y,
                format!(" {word}  "),
                usize::from(hint_limit.saturating_sub(hx)),
                Style::new().fg(soft_fg()),
            )
            .0;
    }

    Composed {
        buffer,
        cursor: None,
        cursor_cols: None,
        hits,
        film,
        goal: None,
        lower_chamber,
        objective_strip,
        dials,
        buttons,
    }
}

fn picker_value(
    buffer: &mut Buffer,
    x: u16,
    y: u16,
    room: u16,
    picker: &Picker,
    focused: bool,
    glass: bool,
) -> u16 {
    let value_cols = VALUE_COLS
        .max(picker.value.width() as u16)
        .min(room.saturating_sub(4));
    let span = value_cols + 4;
    let pick = pick_bg();
    if focused && !glass {
        buffer.set_stringn(
            x,
            y,
            " ".repeat(usize::from(span)),
            usize::from(span),
            Style::new().bg(pick),
        );
    }
    let bg = |style: Style| {
        if focused && !glass {
            style.bg(pick)
        } else {
            style
        }
    };
    let arrow = bg(Style::new().fg(if focused { accent_fg() } else { FAINT }));
    let value = fit(&picker.value, usize::from(value_cols));
    let pad = (usize::from(value_cols) - value.width()) / 2;
    let ink = if focused {
        Style::new().fg(BRIGHT).add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(TEXT)
    };
    buffer.set_stringn(x, y, "‹", 1, arrow);
    buffer.set_stringn(
        x + 2 + pad as u16,
        y,
        &value,
        usize::from(value_cols),
        bg(ink),
    );
    buffer.set_stringn(x + span - 1, y, "›", 1, arrow);
    span
}

fn strip(
    buffer: &mut Buffer,
    x: u16,
    y: u16,
    room: u16,
    picker: &Picker,
    hits: &mut Vec<LoopDialogHit>,
) {
    let widths: Vec<u16> = picker
        .choices
        .iter()
        .map(|c| (c.width() as u16).min(room))
        .collect();
    let width = |gap: u16, from: usize, to: usize| {
        widths[from..=to].iter().sum::<u16>() + gap * (to - from) as u16
    };
    let gap = if width(2, 0, widths.len() - 1) <= room {
        2
    } else {
        1
    };
    let fits = |from: usize, to: usize| width(gap, from, to) <= room;
    let mut first = 0;
    while first < picker.selected && !fits(first, picker.selected) {
        first += 1;
    }
    let mut at = x;
    for (i, choice) in picker.choices.iter().enumerate().skip(first) {
        let w = widths[i];
        if at + w > x + room {
            break;
        }
        let chosen = i == picker.selected;
        let style = if chosen {
            Style::new().fg(if picker.entry { GOLD } else { accent_fg() })
        } else {
            Style::new().fg(FAINT)
        };
        buffer.set_stringn(at, y, fit(choice, usize::from(w)), usize::from(w), style);
        hits.push(LoopDialogHit {
            rect: Rect::new(at, y, w, 1),
            action: (picker.action)(i),
        });
        at += w + gap;
    }
}

fn centred(root: Rect, width: u16, height: u16) -> Rect {
    let (width, height) = (width.min(root.width), height.min(root.height));
    Rect::new(
        root.x + root.width.saturating_sub(width) / 2,
        root.y + root.height.saturating_sub(height) / 2,
        width,
        height,
    )
}

fn offset(hits: Vec<LoopDialogHit>, area: Rect) -> Vec<LoopDialogHit> {
    hits.into_iter()
        .map(|hit| LoopDialogHit {
            rect: Rect {
                x: hit.rect.x + area.x,
                y: hit.rect.y + area.y,
                ..hit.rect
            },
            ..hit
        })
        .collect()
}

const BOX_TITLE_ROWS: u16 = 4;

pub(crate) fn terminal_area(root: Rect) -> Rect {
    match plan(root, BOX_TITLE_ROWS, true, 6) {
        Some(plan) => centred(root, plan.width, plan.height(BOX_TITLE_ROWS)),
        None => centred(root, root.width.min(44), root.height.min(4)),
    }
}

pub(crate) fn render_terminal(
    buf: &mut Buffer,
    root: Rect,
    dialog: &LoopLaunchDialog,
) -> Vec<LoopDialogHit> {
    let area = terminal_area(root);
    if area.width == 0 || area.height == 0 {
        return Vec::new();
    }
    let modal = modal_bg();
    let Some(plan) = plan(root, BOX_TITLE_ROWS, true, 6) else {
        Clear.render(area, buf);
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_bg(modal);
                }
            }
        }
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Plain)
            .border_style(Style::new().fg(EDGE))
            .render(area, buf);
        let words = if dialog.is_handoff_rl() {
            "handoff RL: make the window larger"
        } else {
            "loop: make the window larger"
        };
        if area.width > 4 && area.height > 2 {
            buf.set_stringn(
                area.x + 2,
                area.y + 1,
                words,
                usize::from(area.width.saturating_sub(4)),
                Style::new().fg(SOFT).bg(modal),
            );
        }
        return Vec::new();
    };
    let mut composed = compose(dialog, plan, BOX_TITLE_ROWS, false);
    terminal_scenes(&mut composed, plan);
    Clear.render(area, buf);
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_bg(modal);
            }
        }
    }
    for y in 0..area.height.min(composed.buffer.area.height) {
        for x in 0..area.width.min(composed.buffer.area.width) {
            let from = &composed.buffer[(x, y)];
            if let Some(cell) = buf.cell_mut((area.x + x, area.y + y))
                && (from.symbol() != " " || from.bg != Color::Reset)
            {
                *cell = from.clone();
                if cell.bg == Color::Reset {
                    cell.set_bg(modal);
                }
            }
        }
    }
    let border_color = if dialog.is_podrace() { GOLD } else { EDGE };
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(Style::new().fg(border_color))
        .render(area, buf);
    let cap = crate::ui::hud::title_cap();
    let mut tx = area.x + INSET;
    let room = usize::from(area.width.saturating_sub(2 * INSET));
    if room > 3 {
        tx = buf
            .set_stringn(
                tx,
                area.y + 1,
                format!("{cap} "),
                room,
                Style::new().fg(border_color).bg(modal),
            )
            .0;
    }
    buf.set_stringn(
        tx,
        area.y + 1,
        title(dialog),
        usize::from(area.right().saturating_sub(INSET).saturating_sub(tx)),
        Style::new()
            .fg(BRIGHT)
            .bg(modal)
            .add_modifier(Modifier::BOLD),
    );
    offset(composed.hits, area)
}

fn terminal_scenes(composed: &mut Composed, plan: Plan) {
    use std::sync::{Mutex, OnceLock};
    static SCENES: OnceLock<Mutex<Option<(Plan, Buffer)>>> = OnceLock::new();
    if composed.film.is_none() && composed.goal.is_none() {
        return;
    }
    let mut cache = SCENES
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if cache.as_ref().is_none_or(|(p, _)| *p != plan) {
        let mut buf = Buffer::empty(composed.buffer.area);
        if let Some(at) = composed.film {
            let (w, h) = (u32::from(at.width) * 2, u32::from(at.height) * 4);
            let rgba = night_watch::render_banner_frame(w, h, 0.32, false);
            night_watch::paint_braille(&mut buf, at, w, h, &rgba);
        }
        if let Some(at) = composed.goal {
            let (w, h) = (u32::from(at.width) * 2, u32::from(at.height) * 4);
            let rgba = night_watch::render_crest_frame(w, h, 0.25);
            night_watch::paint_braille(&mut buf, at, w, h, &rgba);
        }
        *cache = Some((plan, buf));
    }
    if let Some((_, buf)) = cache.as_ref() {
        for at in [composed.film, composed.goal].into_iter().flatten() {
            for y in at.top()..at.bottom() {
                for x in at.left()..at.right() {
                    composed.buffer[(x, y)] = buf[(x, y)].clone();
                }
            }
        }
    }
}

pub(crate) fn ticker_racer_rect(area: Rect) -> Rect {
    let width = if area.width >= 52 { 12 } else { 9 };
    Rect::new(
        area.x.saturating_add(1),
        area.y.saturating_add(1),
        width.min(area.width.saturating_sub(2)),
        2.min(area.height.saturating_sub(2).max(1)),
    )
}

pub(crate) fn render_terminal_ticker(
    buf: &mut Buffer,
    area: Rect,
    race: &Race,
    s: Option<f32>,
    phase: f32,
) {
    render_ticker(buf, area, race, s, phase, true);
}

pub(crate) fn render_ticker(
    buf: &mut Buffer,
    area: Rect,
    race: &Race,
    s: Option<f32>,
    phase: f32,
    paint_racer_cells: bool,
) {
    if area.width < TICKER_MIN_COLS || area.height < 3 {
        return;
    }

    // In the Glass window (`!paint_racer_cells`), render posh borderless floating
    // typography cleanly over the seamless `LayerKind::LoopBloom` living-border
    // breakout — ZERO boxy `│` walls, ZERO ASCII `━ ┄ ◈` road, ZERO bobbing icons.
    if !paint_racer_cells {
        let text_y = area.y.saturating_add(1).min(area.bottom().saturating_sub(1));
        let mut x = area.x.saturating_add(2);
        let right_lim = area.right().saturating_sub(2);

        let (state_glyph, state_ink) = if race.complete {
            ("✓", READY)
        } else if race.paused {
            ("❚❚", GOLD)
        } else {
            ("●", accent_fg())
        };
        let label = if race.rolls { "◈ RL" } else { "◈ LOOP" };
        x = buf
            .set_stringn(
                x,
                text_y,
                label,
                usize::from(right_lim.saturating_sub(x)),
                Style::new().fg(accent_fg()).add_modifier(Modifier::BOLD),
            )
            .0;
        x = buf
            .set_stringn(
                x,
                text_y,
                format!(" {state_glyph} "),
                usize::from(right_lim.saturating_sub(x)),
                Style::new().fg(state_ink).add_modifier(Modifier::BOLD),
            )
            .0;

        let current = if race.complete {
            race.laps_done.max(1)
        } else {
            race.laps_done.saturating_add(1)
        };
        let current = if race.laps > 0 {
            current.min(race.laps)
        } else {
            current
        };
        let lap = format!("{}{current:02}", if race.rolls { 'R' } else { 'L' });
        let mut lap_end = buf
            .set_stringn(
                x,
                text_y,
                &lap,
                usize::from(right_lim.saturating_sub(x)),
                Style::new().fg(BRIGHT).add_modifier(Modifier::BOLD),
            )
            .0;
        if race.laps > 0 && area.width >= 52 {
            lap_end = buf
                .set_stringn(
                    lap_end,
                    text_y,
                    format!("/{}", race.laps),
                    usize::from(right_lim.saturating_sub(lap_end)),
                    Style::new().fg(SOFT),
                )
                .0;
        }

        let clock = race.clock.map(|(left, _)| ticker_clock(left));
        let fuel = race.fuel.map(|(left, _)| fuel_words(left));
        let mut right = match (clock, fuel) {
            (Some(clock), Some(fuel)) => format!("{clock}  {fuel}"),
            (Some(clock), None) => format!("{clock}  ∞"),
            (None, Some(fuel)) => format!("∞  {fuel}"),
            (None, None) => "∞".to_string(),
        };
        if race.complete {
            right = format!("✓ {right}");
        } else if race.paused {
            right.push_str(" ❚❚");
        }
        let mut right_x = right_lim.saturating_sub(right.width() as u16);
        if right_x <= lap_end.saturating_add(3) {
            right = race
                .clock
                .map(|(left, _)| ticker_clock(left))
                .unwrap_or_else(|| "∞".to_string());
            right_x = right_lim.saturating_sub(right.width() as u16);
        }
        if right_x > lap_end {
            buf.set_stringn(
                right_x,
                text_y,
                &right,
                usize::from(right_lim.saturating_sub(right_x)),
                Style::new().fg(TEXT),
            );
        }

        let task_start = lap_end.saturating_add(2);
        let task_room = right_x.saturating_sub(task_start.saturating_add(2));
        if task_room >= 12 && !race.task.trim().is_empty() {
            let task_clip = fit(race.task.trim(), usize::from(task_room.saturating_sub(2)));
            buf.set_stringn(
                task_start,
                text_y,
                format!("· {task_clip}"),
                usize::from(task_room),
                Style::new().fg(SOFT),
            );
        }
        return;
    }

    let top = area.y.saturating_add(1);
    let bottom = area.bottom().saturating_sub(1);
    for y in top..bottom {
        for x in [area.left(), area.right().saturating_sub(1)] {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_char('│');
                cell.set_fg(EDGE);
            }
        }
    }

    let (state, state_ink) = if race.complete {
        ("✓", READY)
    } else if race.paused {
        ("❚❚", GOLD)
    } else {
        ("●", READY)
    };
    let tab = if race.rolls { " RL " } else { " LOOP " };
    let tab_x = area.x.saturating_add(2);
    let after_tab = buf
        .set_stringn(
            tab_x,
            area.y,
            tab,
            usize::from(area.width),
            Style::new().fg(accent_fg()).add_modifier(Modifier::BOLD),
        )
        .0;
    let after_state = buf
        .set_stringn(
            after_tab,
            area.y,
            state,
            2,
            Style::new().fg(state_ink).add_modifier(Modifier::BOLD),
        )
        .0;
    buf.set_stringn(after_state, area.y, " ", 1, Style::new());

    let beacon = ticker_racer_rect(area);
    if paint_racer_cells && beacon.width > 0 && beacon.height > 0 {
        let (w, h) = (u32::from(beacon.width) * 2, u32::from(beacon.height) * 4);
        let t = if race.paused || race.complete {
            0.0
        } else {
            (phase * 0.5).fract()
        };
        let rgba = night_watch::render_ticker_beacon(w, h, t, !race.paused && !race.complete);
        night_watch::paint_braille_transparent(buf, beacon, w, h, &rgba);
    }

    let text_y = top;
    let current = if race.complete {
        race.laps_done.max(1)
    } else {
        race.laps_done.saturating_add(1)
    };
    let current = if race.laps > 0 {
        current.min(race.laps)
    } else {
        current
    };
    let lap = format!("{}{current:02}", if race.rolls { 'R' } else { 'L' });
    let lap_x = beacon.right().saturating_add(1);
    let mut lap_end = buf
        .set_stringn(
            lap_x,
            text_y,
            &lap,
            usize::from(area.right().saturating_sub(lap_x)),
            Style::new().fg(BRIGHT).add_modifier(Modifier::BOLD),
        )
        .0;
    if race.laps > 0 && area.width >= 58 {
        lap_end = buf
            .set_stringn(
                lap_end,
                text_y,
                format!("/{}", race.laps),
                usize::from(area.right().saturating_sub(lap_end)),
                Style::new().fg(SOFT),
            )
            .0;
    }

    let clock = race.clock.map(|(left, _)| ticker_clock(left));
    let fuel = race.fuel.map(|(left, _)| fuel_words(left));
    let mut right = match (clock, fuel) {
        (Some(clock), Some(fuel)) => format!("{clock}  {fuel}"),
        (Some(clock), None) => format!("{clock}  ∞"),
        (None, Some(fuel)) => format!("∞  {fuel}"),
        (None, None) => "∞".to_string(),
    };
    if race.complete {
        right = format!("✓ {right}");
    } else if race.paused {
        right.push_str(" ❚❚");
    }
    let right_w = right.width() as u16;
    let mut right_x = area.right().saturating_sub(1).saturating_sub(right_w);
    if right_x <= lap_end.saturating_add(3) {
        right = race
            .clock
            .map(|(left, _)| ticker_clock(left))
            .unwrap_or_else(|| "∞".to_string());
        right_x = area
            .right()
            .saturating_sub(1)
            .saturating_sub(right.width() as u16);
    }
    if right_x > lap_end {
        buf.set_stringn(
            right_x,
            text_y,
            &right,
            usize::from(area.right().saturating_sub(right_x)),
            Style::new().fg(TEXT).add_modifier(Modifier::BOLD),
        );
    }
    // Show concise live objective between iteration counter and remaining budget when wide.
    let task_start = lap_end.saturating_add(2);
    let task_room = right_x.saturating_sub(task_start.saturating_add(2));
    if area.height >= 4 && task_room >= 12 && !race.task.trim().is_empty() {
        let task_clip = fit(race.task.trim(), usize::from(task_room));
        buf.set_stringn(
            task_start,
            text_y,
            &task_clip,
            usize::from(task_room),
            Style::new().fg(SOFT),
        );
    }

    let road_y = if area.height >= 4 {
        top.saturating_add(1)
    } else {
        text_y
    };
    let road_start = if area.height >= 4 {
        lap_x
    } else {
        lap_end.saturating_add(2)
    };
    let road_end = right_x.saturating_sub(2);
    if road_end > road_start && road_y < bottom {
        let len = usize::from(road_end - road_start);
        let (clock_left, _) = race.left();
        let progress = if race.complete {
            1.0
        } else if race.laps > 0 {
            race.laps_done as f32 / race.laps as f32
        } else if let Some(left) = clock_left {
            1.0 - left
        } else {
            0.0
        }
        .clamp(0.0, 1.0);
        for i in (0..len).step_by(2) {
            let frac = if len > 1 {
                i as f32 / (len - 1) as f32
            } else {
                0.0
            };
            let (mark, ink) = if frac <= progress {
                ("━", if race.complete { READY } else { accent_fg() })
            } else {
                ("┄", FAINT)
            };
            buf.set_stringn(
                road_start + i as u16,
                road_y,
                mark,
                1,
                Style::new().fg(ink),
            );
        }
        if race.complete && len >= 2 {
            buf.set_stringn(
                road_end.saturating_sub(1),
                road_y,
                "✦",
                1,
                Style::new().fg(READY).add_modifier(Modifier::BOLD),
            );
        } else if !race.paused && len > 2 {
            let head = match s {
                Some(s) => (s.clamp(0.0, 1.0) * (len - 1) as f32) as usize,
                None => (phase * 7.0) as usize % len,
            };
            let head = head - head % 2;
            buf.set_stringn(
                road_start + head as u16,
                road_y,
                "◈",
                1,
                Style::new().fg(GOLD).add_modifier(Modifier::BOLD),
            );
        }
    }
}

pub(crate) fn ticker_clock(secs: u64) -> String {
    match secs {
        s if s >= 86_400 => format!("{}d {:02}h", s / 86_400, s % 86_400 / 3_600),
        s if s >= 3_600 => format!("{}:{:02}:{:02}", s / 3_600, s % 3_600 / 60, s % 60),
        s => format!("{:02}:{:02}", s / 60, s % 60),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Race {
    pub(crate) laps_done: usize,
    pub(crate) laps: usize,
    pub(crate) clock: Option<(u64, u64)>,
    pub(crate) fuel: Option<(usize, usize)>,
    pub(crate) rolls: bool,
    pub(crate) paused: bool,
    pub(crate) complete: bool,
    pub(crate) task: String,
}

impl Race {
    pub(crate) fn left(&self) -> (Option<f32>, Option<f32>) {
        let part = |left: f64, of: f64| {
            if of > 0.0 {
                (left / of).clamp(0.0, 1.0) as f32
            } else {
                0.0
            }
        };
        (
            self.clock.map(|(l, of)| part(l as f64, of as f64)),
            self.fuel.map(|(l, of)| part(l as f64, of as f64)),
        )
    }
}

pub(crate) const TICKER_ROWS: u16 = 4;
pub(crate) const TICKER_MIN_COLS: u16 = 34;

pub(crate) fn fuel_words(tokens: usize) -> String {
    match tokens {
        t if t >= 1_000_000 => format!("{:.1}M", t as f64 / 1e6).replace(".0M", "M"),
        t if t >= 1_000 => format!("{}K", t / 1_000),
        t => t.to_string(),
    }
}

pub(crate) const LAP_RUN: f32 = 2.4;

pub(crate) fn lap_run(t: f32) -> Option<f32> {
    (0.0..LAP_RUN).contains(&t).then(|| {
        let u = t / LAP_RUN;
        if u < 0.5 {
            2.0 * u * u
        } else {
            1.0 - (-2.0 * u + 2.0).powi(2) / 2.0
        }
    })
}

/// Optical Living-Line & Mathematical Swirl procedural renderer for the Loop
/// Acceptance Menu banner, Objective Medallion, and terminal Braille fallback.
///
/// Built in the exact visual language of angelX's frozen-lake optical tablet:
/// razor-thin etched silver-teal circuit lines breaking into hypnotic sea-coral /
/// ambient-fire mathematical silk curves, dual counter-rotating Maurer-rose &
/// epicycloid swirls, and canonical 8×8 Bayer micro-dot luminescence.
mod night_watch {
    use crate::ui::dots::hires::bayer8;
    use ratatui::{buffer::Buffer, layout::Rect, style::Color};
    use std::f32::consts::{PI, TAU};
    use std::sync::OnceLock;

    const CAMELOT_PNG: &[u8] = include_bytes!("../../assets/loop/camelot-banner.png");

    struct CamelotPlate {
        w: u32,
        h: u32,
        /// Pre-converted linear premultiplied RGBA `[r, g, b, a]` in `0.0..=1.0`
        /// so bilinear blitting onto `LightCanvas` is both fast and dark-fringe-free.
        premul: Vec<[f32; 4]>,
    }

    fn camelot_plate() -> Option<&'static CamelotPlate> {
        static PLATE: OnceLock<Option<CamelotPlate>> = OnceLock::new();
        PLATE
            .get_or_init(|| {
                let img = image::load_from_memory_with_format(CAMELOT_PNG, image::ImageFormat::Png)
                    .ok()?
                    .into_rgba8();
                let (w, h) = img.dimensions();
                let raw = img.into_raw();
                let mut premul = Vec::with_capacity((w * h) as usize);
                for px in raw.chunks_exact(4) {
                    let a = f32::from(px[3]) / 255.0;
                    premul.push([
                        (f32::from(px[0]) / 255.0) * a,
                        (f32::from(px[1]) / 255.0) * a,
                        (f32::from(px[2]) / 255.0) * a,
                        a,
                    ]);
                }
                Some(CamelotPlate { w, h, premul })
            })
            .as_ref()
    }

    impl CamelotPlate {
        #[inline]
        fn sample_bilinear(&self, u: f32, v: f32) -> [f32; 4] {
            let fx = (u * (self.w.saturating_sub(1)) as f32).clamp(0.0, (self.w - 1) as f32);
            let fy = (v * (self.h.saturating_sub(1)) as f32).clamp(0.0, (self.h - 1) as f32);
            let x0 = fx.floor() as u32;
            let y0 = fy.floor() as u32;
            let x1 = (x0 + 1).min(self.w - 1);
            let y1 = (y0 + 1).min(self.h - 1);
            let tx = fx - x0 as f32;
            let ty = fy - y0 as f32;
            let p00 = self.premul[(y0 * self.w + x0) as usize];
            let p10 = self.premul[(y0 * self.w + x1) as usize];
            let p01 = self.premul[(y1 * self.w + x0) as usize];
            let p11 = self.premul[(y1 * self.w + x1) as usize];
            let w00 = (1.0 - tx) * (1.0 - ty);
            let w10 = tx * (1.0 - ty);
            let w01 = (1.0 - tx) * ty;
            let w11 = tx * ty;
            [
                p00[0] * w00 + p10[0] * w10 + p01[0] * w01 + p11[0] * w11,
                p00[1] * w00 + p10[1] * w10 + p01[1] * w01 + p11[1] * w11,
                p00[2] * w00 + p10[2] * w10 + p01[2] * w01 + p11[2] * w11,
                p00[3] * w00 + p10[3] * w10 + p01[3] * w01 + p11[3] * w11,
            ]
        }
    }

    /// Linear optical light canvas that converts cleanly to straight (unpremultiplied)
    /// RGBA on finalization so `angel-gpu`'s `premultiply_in_place` preserves exact
    /// luminous teal & ambient-fire intensity without double-attenuation.
    struct LightCanvas {
        w: u32,
        h: u32,
        rgb: Vec<[f32; 3]>,
        alpha: Vec<f32>,
    }

    impl LightCanvas {
        fn new(w: u32, h: u32) -> Self {
            let n = (w * h) as usize;
            Self {
                w,
                h,
                rgb: vec![[0.0; 3]; n],
                alpha: vec![0.0; n],
            }
        }

        #[inline]
        fn add(&mut self, x: i32, y: i32, rgb: [f32; 3], a: f32) {
            if a <= 0.002 || x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
                return;
            }
            let i = (y as u32 * self.w + x as u32) as usize;
            let a = a.clamp(0.0, 1.0);
            self.rgb[i][0] += rgb[0] * a;
            self.rgb[i][1] += rgb[1] * a;
            self.rgb[i][2] += rgb[2] * a;
            self.alpha[i] = (self.alpha[i] + a * (1.0 - self.alpha[i] * 0.5)).min(1.0);
        }

        fn into_straight_rgba(self) -> Vec<u8> {
            let mut out = vec![0u8; (self.w * self.h * 4) as usize];
            for (i, (c, a0)) in self.rgb.into_iter().zip(self.alpha).enumerate() {
                let peak = c[0].max(c[1]).max(c[2]);
                let a = a0.max(peak).clamp(0.0, 1.0);
                if a <= 0.003 {
                    continue;
                }
                let inv = 1.0 / a;
                let o = i * 4;
                out[o] = ((c[0] * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
                out[o + 1] = ((c[1] * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
                out[o + 2] = ((c[2] * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
                out[o + 3] = (a * 255.0).round() as u8;
            }
            out
        }
    }

    #[inline]
    fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
        let t = t.clamp(0.0, 1.0);
        [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
        ]
    }

    #[inline]
    fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
        let t = ((x - edge0) / (edge1 - edge0).max(1e-6)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// Stamp a razor-crisp sub-pixel optical silk segment with dual Gaussian
    /// core + delicate atmospheric halo (uniform perpendicular thickness!).
    fn draw_silk_segment(
        canvas: &mut LightCanvas,
        a: (f32, f32),
        b: (f32, f32),
        core_sigma: f32,
        halo_sigma: f32,
        core_rgb: [f32; 3],
        halo_rgb: [f32; 3],
        core_gain: f32,
        halo_gain: f32,
    ) {
        let reach = (halo_sigma * 2.4).max(core_sigma * 2.5).ceil() as i32;
        let x0 = (a.0.min(b.0).floor() as i32 - reach).max(0);
        let x1 = (a.0.max(b.0).ceil() as i32 + reach).min(canvas.w as i32 - 1);
        let y0 = (a.1.min(b.1).floor() as i32 - reach).max(0);
        let y1 = (a.1.max(b.1).ceil() as i32 + reach).min(canvas.h as i32 - 1);
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let len2 = (dx * dx + dy * dy).max(1e-6);
        let inv_core = 1.0 / (core_sigma * core_sigma).max(0.05);
        let inv_halo = 1.0 / (halo_sigma * halo_sigma).max(0.25);

        for y in y0..=y1 {
            let yf = y as f32;
            for x in x0..=x1 {
                let xf = x as f32;
                let t = (((xf - a.0) * dx + (yf - a.1) * dy) / len2).clamp(0.0, 1.0);
                let d2 = (xf - (a.0 + dx * t)).powi(2) + (yf - (a.1 + dy * t)).powi(2);
                let h_val = (-d2 * inv_halo).exp() * halo_gain;
                let c_val = (-d2 * inv_core).exp() * core_gain;
                let tot = c_val + h_val;
                if tot > 0.008 {
                    let norm = 1.0 / tot;
                    let rgb = [
                        (core_rgb[0] * c_val + halo_rgb[0] * h_val) * norm,
                        (core_rgb[1] * c_val + halo_rgb[1] * h_val) * norm,
                        (core_rgb[2] * c_val + halo_rgb[2] * h_val) * norm,
                    ];
                    canvas.add(x, y, rgb, tot.min(1.0));
                }
            }
        }
    }

    /// Stamp a delicate 4-point crystalline diffraction star glint (Concept J language).
    fn draw_star_glint(
        canvas: &mut LightCanvas,
        cx: f32,
        cy: f32,
        arm: f32,
        rgb: [f32; 3],
        gain: f32,
    ) {
        let reach = (arm * 1.4).ceil() as i32;
        let x0 = (cx.floor() as i32 - reach).max(0);
        let x1 = (cx.ceil() as i32 + reach).min(canvas.w as i32 - 1);
        let y0 = (cy.floor() as i32 - reach).max(0);
        let y1 = (cy.ceil() as i32 + reach).min(canvas.h as i32 - 1);
        for y in y0..=y1 {
            let dy = (y as f32 - cy).abs();
            for x in x0..=x1 {
                let dx = (x as f32 - cx).abs();
                let r = dx.hypot(dy);
                let core = (-r * r / (arm * 0.24).powi(2).max(0.4)).exp();
                let spike_h = (-(dy * dy) / 0.52).exp() * (-dx / arm.max(1.0)).exp();
                let spike_v = (-(dx * dx) / 0.52).exp() * (-dy / arm.max(1.0)).exp();
                let s = (core * 0.92 + (spike_h + spike_v) * 0.54) * gain;
                if s > 0.015 {
                    let hi = lerp3(rgb, [0.95, 0.99, 1.0], (core * 0.72).clamp(0.0, 1.0));
                    canvas.add(x, y, hi, s.min(1.0));
                }
            }
        }
    }

    /// Stamp a crisp etched optical via dot.
    fn draw_via(canvas: &mut LightCanvas, cx: f32, cy: f32, rgb: [f32; 3], gain: f32) {
        for dy in -3..=3i32 {
            for dx in -3..=3i32 {
                let r = (dx as f32).hypot(dy as f32);
                let c = (-r * r / 1.45).exp() * gain;
                if c > 0.02 {
                    canvas.add(
                        cx.round() as i32 + dx,
                        cy.round() as i32 + dy,
                        lerp3(rgb, [0.94, 0.99, 1.0], c * 0.55),
                        c,
                    );
                }
            }
        }
    }

    /// Draw a silky, artifact-free horizontal etched optical hairline with optional
    /// smooth left/right cross-dissolve spans (zero segment-join dot artifacts!).
    #[allow(clippy::too_many_arguments)]
    fn draw_horizontal_hairline(
        canvas: &mut LightCanvas,
        x0: f32,
        x1: f32,
        y: f32,
        fade_in_px: f32,
        fade_out_px: f32,
        core_rgb: [f32; 3],
        halo_rgb: [f32; 3],
        core_gain: f32,
        halo_gain: f32,
    ) {
        let ix0 = x0.floor().max(0.0) as i32;
        let ix1 = x1.ceil().min((canvas.w as f32) - 1.0) as i32;
        let iy0 = (y.floor() as i32 - 3).max(0);
        let iy1 = (y.ceil() as i32 + 3).min(canvas.h as i32 - 1);
        for py in iy0..=iy1 {
            let dy = py as f32 - y;
            let c_y = (-dy * dy / 0.34).exp() * core_gain;
            let h_y = (-dy * dy / 2.6).exp() * halo_gain;
            if c_y + h_y <= 0.004 {
                continue;
            }
            for px in ix0..=ix1 {
                let xf = px as f32;
                let fl = if fade_in_px > 0.5 {
                    smoothstep(x0, x0 + fade_in_px, xf)
                } else {
                    1.0
                };
                let fr = if fade_out_px > 0.5 {
                    1.0 - smoothstep(x1 - fade_out_px, x1, xf)
                } else {
                    1.0
                };
                let w_end = fl * fr;
                let c = c_y * w_end;
                let h = h_y * w_end;
                let tot = c + h;
                if tot > 0.005 {
                    let inv = 1.0 / tot;
                    let rgb = [
                        (core_rgb[0] * c + halo_rgb[0] * h) * inv,
                        (core_rgb[1] * c + halo_rgb[1] * h) * inv,
                        (core_rgb[2] * c + halo_rgb[2] * h) * inv,
                    ];
                    canvas.add(px, py, rgb, tot.min(1.0));
                }
            }
        }
    }

    /// Soft localized radial luminescence (used strictly for the cathedral rose window
    /// and viaduct water ambient-fire breath).
    fn draw_soft_glow(
        canvas: &mut LightCanvas,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        rgb: [f32; 3],
        gain: f32,
    ) {
        if gain <= 0.005 || rx <= 0.5 || ry <= 0.5 {
            return;
        }
        let reach_x = (rx * 2.2).ceil() as i32;
        let reach_y = (ry * 2.2).ceil() as i32;
        let x0 = (cx.floor() as i32 - reach_x).max(0);
        let x1 = (cx.ceil() as i32 + reach_x).min(canvas.w as i32 - 1);
        let y0 = (cy.floor() as i32 - reach_y).max(0);
        let y1 = (cy.ceil() as i32 + reach_y).min(canvas.h as i32 - 1);
        for y in y0..=y1 {
            let ny = (y as f32 - cy) / ry;
            for x in x0..=x1 {
                let nx = (x as f32 - cx) / rx;
                let d2 = nx * nx + ny * ny;
                if d2 < 4.8 {
                    let g = (-d2 * 1.15).exp() * gain;
                    if g > 0.004 {
                        canvas.add(x, y, rgb, g);
                    }
                }
            }
        }
    }

    /// Evaluate a point at normalized arc-length `u ∈ [0, 1]` along a piecewise-linear path.
    fn sample_polyline(pts: &[(f32, f32)], u: f32) -> (f32, f32) {
        let mut total = 0.0f32;
        for seg in pts.windows(2) {
            total += (seg[1].0 - seg[0].0).hypot(seg[1].1 - seg[0].1);
        }
        if total <= 1e-4 {
            return pts[0];
        }
        let mut target = u.clamp(0.0, 1.0) * total;
        for seg in pts.windows(2) {
            let len = (seg[1].0 - seg[0].0).hypot(seg[1].1 - seg[0].1);
            if target <= len || len <= 1e-4 {
                let t = (target / len.max(1e-4)).clamp(0.0, 1.0);
                return (
                    seg[0].0 + (seg[1].0 - seg[0].0) * t,
                    seg[0].1 + (seg[1].1 - seg[0].1) * t,
                );
            }
            target -= len;
        }
        *pts.last().unwrap_or(&pts[0])
    }

    /// Render one frame of the redesigned Camelot Citadel Loop Acceptance banner:
    /// embeds the Nano Banana 3 etched optical-glass Camelot engraving seamlessly onto
    /// transparent obsidian glass, welds its left & right chamfered PCB circuit rails
    /// straight into the Glass card perimeter walls with whisper-subtle living wing silk,
    /// and layers calibrated live optical micro-effects strictly aligned to the middle
    /// astrolabe star arc, 6 crystalline star nodes, warm cathedral rose window, and
    /// continuous bottom circuit baseline.
    pub(super) fn render_banner_frame(w: u32, h: u32, phase: f32, launching: bool) -> Vec<u8> {
        let (w, h) = (w.max(16), h.max(12));
        let mut canvas = LightCanvas::new(w, h);
        let wf = w as f32;
        let hf = h as f32;
        let tau = phase * TAU;

        let hairline = [0.44, 0.72, 0.84];
        let teal_deep = [0.12, 0.48, 0.66];
        let teal_mid = [0.26, 0.82, 0.96];
        let ice_core = [0.90, 0.99, 1.00];
        let arc_core = if launching {
            [0.36, 0.96, 0.76]
        } else {
            [0.44, 0.90, 0.99]
        };
        let _arc_halo = if launching {
            [0.12, 0.70, 0.54]
        } else {
            [0.14, 0.52, 0.72]
        };
        let ember_warm = [0.98, 0.72, 0.34];

        // 1. True edge-to-edge panoramic optical blit of the distance-modulated Bayer
        //    dithered Camelot Citadel (`1140x420`): ocean horizon sweeps cleanly to the
        //    left card edge and mountain ridges sweep to the right edge (zero edge wipe
        //    or letterbox pillars), framed right down to the bottom angled PCB rail.
        let y_rail = (hf - (hf * 0.095).clamp(16.0, 28.0)).clamp(6.0, hf - 10.0);
        let y_base = (hf - 3.5).clamp(y_rail + 6.0, hf - 2.0);
        let edge_pad = 1.5f32;
        let knee_l = (wf * 0.245).max(edge_pad + 24.0);
        let base_l = (wf * 0.278).max(knee_l + 10.0);
        let base_r = (wf * 0.722).min(wf - edge_pad - 34.0);
        let knee_r = (wf * 0.755).min(wf - edge_pad - 24.0);

        let chamfer_y = |xf: f32| -> f32 {
            if xf <= knee_l || xf >= knee_r {
                y_rail
            } else if xf < base_l {
                let t = ((xf - knee_l) / (base_l - knee_l).max(1.0)).clamp(0.0, 1.0);
                y_rail + (y_base - y_rail) * t
            } else if xf > base_r {
                let t = ((knee_r - xf) / (knee_r - base_r).max(1.0)).clamp(0.0, 1.0);
                y_rail + (y_base - y_rail) * t
            } else {
                y_base
            }
        };

        let pad_top = (hf * 0.010).clamp(1.0, 3.0);
        let avail_h = (y_base - pad_top).max(8.0);
        let (ox, oy, draw_w, draw_h) = if let Some(plate) = camelot_plate() {
            let plate_aspect = plate.w as f32 / plate.h.max(1) as f32;
            // Stretch strictly edge-to-edge across the full card width (`0..wf`), keeping
            // vertical proportions faithful (gentle cover clamp so spires and bridge never clip).
            let dw = wf;
            let dh = (dw / plate_aspect).clamp(avail_h * 0.96, avail_h * 1.12);
            let ox = 0.0f32;
            // Anchor spires right below the top seam while seating cliffs/bridge into the chamfer cradle.
            let oy = pad_top - (dh - avail_h).max(0.0) * 0.42;

            for y in 0..h {
                let yf = y as f32 + 0.5;
                let v = (yf - oy) / dh;
                if !(0.0..=1.0).contains(&v) {
                    continue;
                }
                let sy = ((v * plate.h as f32).floor() as u32).min(plate.h.saturating_sub(1));
                for x in 0..w {
                    let xf = x as f32 + 0.5;
                    let cy_lim = chamfer_y(xf);
                    if yf > cy_lim - 0.5 {
                        continue;
                    }
                    let u = ((xf - ox) / dw).clamp(0.0, 1.0);
                    // Crisp nearest-neighbor sampling preserves 1px..3px distance-modulated Bayer dots razor-sharp!
                    let sx = ((u * plate.w as f32).floor() as u32).min(plate.w.saturating_sub(1));
                    let s = plate.premul[(sy * plate.w + sx) as usize];
                    if s[3] > 0.004 {
                        // Gentle 2.5px feather right where the landscape meets the angled PCB chamfer rail.
                        let rail_feath = ((cy_lim - 0.5 - yf) / 2.5).clamp(0.0, 1.0);
                        let i = (y * w + x) as usize;
                        let boost = if launching { 1.08 } else { 1.0 };
                        canvas.rgb[i] = [
                            s[0] * if launching { 0.94 } else { 1.0 } * rail_feath,
                            s[1] * boost * rail_feath,
                            s[2] * boost * rail_feath,
                        ];
                        canvas.alpha[i] = s[3] * rail_feath;
                    }
                }
            }
            (ox, oy, dw, dh)
        } else {
            (0.0, pad_top, wf, avail_h)
        };

        // 2. Single razor-crisp angled PCB chamfer circuit border hugging Camelot's rocky
        //    cliffs & viaduct bridge and welding cleanly into the left & right card perimeter walls.

        let circuit_path = [
            (edge_pad, y_rail),
            (knee_l, y_rail),
            (base_l, y_base),
            (base_r, y_base),
            (knee_r, y_rail),
            (wf - edge_pad, y_rail),
        ];
        for seg in circuit_path.windows(2) {
            draw_silk_segment(
                &mut canvas,
                seg[0],
                seg[1],
                0.72,
                2.2,
                hairline,
                teal_deep,
                0.78,
                0.14,
            );
        }
        // Subtle parallel inner micro-trace cradling the angled chamfer
        let sub_y_rail = (y_rail + 5.0).min(y_base - 2.0);
        let sub_y_base = (y_base + 3.0).min(hf - 1.0);
        let sub_path = [
            ((knee_l - wf * 0.056).max(edge_pad + 8.0), sub_y_rail),
            (knee_l - 6.0, sub_y_rail),
            (base_l - 4.0, sub_y_base),
            (base_r + 4.0, sub_y_base),
            (knee_r + 6.0, sub_y_rail),
            ((knee_r + wf * 0.056).min(wf - edge_pad - 8.0), sub_y_rail),
        ];
        for seg in sub_path.windows(2) {
            draw_silk_segment(
                &mut canvas,
                seg[0],
                seg[1],
                0.48,
                1.4,
                hairline,
                teal_deep,
                0.34,
                0.06,
            );
        }
        // Crisp perimeter & knee circuit weld nodes
        draw_via(&mut canvas, edge_pad + 0.5, y_rail, ice_core, 0.72);
        draw_via(&mut canvas, wf - edge_pad - 0.5, y_rail, ice_core, 0.72);
        draw_via(&mut canvas, knee_l, y_rail, arc_core, 0.70);
        draw_via(&mut canvas, knee_r, y_rail, arc_core, 0.70);
        draw_via(&mut canvas, sub_path[0].0, sub_y_rail, hairline, 0.56);
        draw_via(&mut canvas, sub_path[5].0, sub_y_rail, hairline, 0.56);

        // 3. Restrained crystalline star glints strictly on the 6 measured orbital star nodes
        //    of the edge-to-edge panoramic Camelot plate (`1140x420`).
        const STAR_NODES: [(f32, f32); 6] = [
            (0.2325, 0.4405),
            (0.2860, 0.2595),
            (0.3912, 0.0929),
            (0.6079, 0.0929),
            (0.7070, 0.2762),
            (0.7667, 0.4714),
        ];
        let head_u = if launching {
            (0.04 + phase * 0.92).clamp(0.0, 1.0)
        } else {
            (phase.fract() + 1.0).fract()
        };
        for (idx, &(su, sv)) in STAR_NODES.iter().enumerate() {
            let sx = ox + su * draw_w;
            let sy = oy + sv * draw_h;
            let node_u = idx as f32 / 5.0;
            let mut d = (head_u - node_u).abs();
            if !launching {
                d = d.min(1.0 - d);
            }
            let wake = (-d * d / 0.012).exp();
            let breath = 0.5 + 0.5 * (tau + idx as f32 * 1.05).sin();
            let gain = 0.14 + 0.18 * breath + wake * if launching { 0.58 } else { 0.40 };
            let arm = (draw_h * (0.018 + 0.014 * wake)).clamp(2.2, 7.5);
            let col = lerp3(teal_mid, if launching { arc_core } else { ice_core }, 0.38 + 0.52 * wake);
            draw_star_glint(&mut canvas, sx, sy, arm, col, gain);
        }

        // 4. Restrained warm champagne-amber candlelight breath strictly over the
        //    measured panoramic cathedral rose window (`u = 0.5050, v = 0.5809`).
        let rose_breath = 0.5 + 0.5 * (tau - 0.6).sin();
        let rose_x = ox + 0.5050 * draw_w;
        let rose_y = oy + 0.5809 * draw_h;
        draw_soft_glow(
            &mut canvas,
            rose_x,
            rose_y,
            (draw_h * 0.048).max(3.0),
            (draw_h * 0.064).max(4.0),
            ember_warm,
            0.12 + 0.14 * rose_breath,
        );

        // 5. Single restrained optical phase pinpoint gliding along the continuous
        //    chamfered bottom PCB circuit path from left card edge → base → right card edge.
        let rail_u = if launching {
            (0.05 + phase * 0.90).clamp(0.0, 1.0)
        } else {
            ((phase + 0.5).fract() + 1.0).fract()
        };
        let (gx, gy) = sample_polyline(&circuit_path, rail_u);
        draw_star_glint(
            &mut canvas,
            gx,
            gy,
            (hf * 0.022).clamp(2.2, 4.8),
            if launching { arc_core } else { ice_core },
            if launching { 0.68 } else { 0.48 },
        );

        canvas.into_straight_rgba()
    }

    /// Render the minimal, posh Objective Medallion: a single whisper-thin etched
    /// silver-teal bezel circle with a clean circuit lead toward `OBJECTIVE`,
    /// enclosing ONE smooth cool-teal mathematical silk orbital swirl + ONE
    /// whisper-fine warm ambient-fire companion curve, tons of quiet dark glass.
    pub(super) fn render_crest_frame(w: u32, h: u32, phase: f32) -> Vec<u8> {
        let (w, h) = (w.max(12), h.max(12));
        let mut canvas = LightCanvas::new(w, h);
        let wf = w as f32;
        let hf = h as f32;
        let cx = wf * 0.45;
        let cy = hf * 0.50;
        let r = (wf * 0.35).min(hf * 0.42).max(6.0);
        let tau = phase * TAU;

        let hairline = [0.46, 0.76, 0.88];
        let teal_deep = [0.12, 0.48, 0.66];
        let teal_mid = [0.22, 0.80, 0.95];
        let ice_core = [0.90, 0.99, 1.00];
        let ember_deep = [0.78, 0.46, 0.16];
        let ember_tip = [0.98, 0.74, 0.34];

        // 1. Whisper-delicate 8×8 Bayer shimmer strictly along the inner orbital swirl halo.
        for y in 0..h {
            let dy = y as f32 - cy;
            for x in 0..w {
                let dx = x as f32 - cx;
                let rn = dx.hypot(dy) / r.max(1.0);
                if rn > 1.02 {
                    continue;
                }
                let ang = dy.atan2(dx);
                let swirl_band = (-(rn - 0.56).powi(2) / 0.085).exp()
                    * (0.5 + 0.5 * (2.0 * ang - rn * 3.8 - tau).sin());
                if (x & 1) == 0 && (y & 1) == 0 && swirl_band > 0.16 {
                    let q = ((swirl_band * 2.2 + bayer8(x / 2, y / 2)).floor() / 4.0).clamp(0.0, 1.0);
                    if q > 0.01 {
                        let col = lerp3(teal_mid, ember_tip, (1.0 - rn).clamp(0.0, 1.0) * 0.42);
                        canvas.add(x as i32, y as i32, col, q * 0.18);
                    }
                }
            }
        }

        // 2. Single razor-thin etched optical bezel circle + clean right circuit lead to OBJECTIVE.
        let ring_steps = 128usize;
        for i in 0..ring_steps {
            let a0 = i as f32 / ring_steps as f32 * TAU;
            let a1 = (i + 1) as f32 / ring_steps as f32 * TAU;
            let shimmer = 0.38 + 0.24 * (a0 - tau).cos().max(0.0);
            draw_silk_segment(
                &mut canvas,
                (cx + a0.cos() * r, cy + a0.sin() * r),
                (cx + a1.cos() * r, cy + a1.sin() * r),
                0.50,
                1.7,
                hairline,
                teal_deep,
                shimmer,
                0.08,
            );
        }
        let lead_x0 = cx + r + 1.0;
        let lead_x1 = (wf - 4.0).max(lead_x0 + 3.0);
        if lead_x1 > lead_x0 + 3.0 {
            draw_silk_segment(&mut canvas, (lead_x0, cy), (lead_x1, cy), 0.50, 1.7, hairline, teal_deep, 0.46, 0.08);
            draw_via(&mut canvas, lead_x0, cy, ice_core, 0.56);
            draw_via(&mut canvas, lead_x1, cy, hairline, 0.52);
        }

        // 3. Two ultra-smooth, razor-thin interwoven mathematical silk curves inside the circle
        //    (gentle continuous harmonic curvature — ZERO sharp pinch cusps!).
        let swirl_steps = 220usize;
        let mut prev_a: Option<(f32, f32)> = None;
        let mut prev_b: Option<(f32, f32)> = None;
        for i in 0..=swirl_steps {
            let theta = i as f32 / swirl_steps as f32 * TAU;

            // Curve A: silky 3-lobe cool-teal orbital wave (smooth rounded curvature).
            let ra = r * (0.58 + 0.18 * (3.0 * theta - tau).cos());
            let ang_a = theta + 0.12 * (3.0 * theta - tau).sin() + tau * 0.5;
            let pa = (cx + ang_a.cos() * ra, cy + ang_a.sin() * ra);
            if let Some(p0) = prev_a {
                let crest = ((ra / r - 0.40) / 0.36).clamp(0.0, 1.0);
                let col = lerp3(teal_mid, ice_core, 0.24 + 0.64 * crest);
                draw_silk_segment(&mut canvas, p0, pa, 0.52, 2.2, col, teal_deep, 0.54 + 0.22 * crest, 0.16);
            }
            prev_a = Some(pa);

            // Curve B: silky counter-rotating warm ambient-fire 2-lobe harmonic ellipse-curl.
            let rb = r * (0.48 + 0.17 * (2.0 * theta + tau).sin());
            let ang_b = -theta + 0.10 * (2.0 * theta + tau).cos() - tau * 0.5;
            let pb = (cx + ang_b.cos() * rb, cy + ang_b.sin() * rb);
            if let Some(p0) = prev_b {
                let heat = ((rb / r - 0.31) / 0.34).clamp(0.0, 1.0);
                let col = lerp3(teal_mid, ember_tip, 0.45 + 0.52 * heat);
                draw_silk_segment(&mut canvas, p0, pb, 0.46, 2.1, col, ember_deep, 0.44 + 0.24 * heat, 0.15);
            }
            prev_b = Some(pb);
        }

        // 4. Single restrained pinpoint bead gliding silently around the outer bezel.
        let orb_ang = tau - PI * 0.5;
        draw_star_glint(
            &mut canvas,
            cx + orb_ang.cos() * r,
            cy + orb_ang.sin() * r,
            (r * 0.12).clamp(2.5, 6.0),
            ember_tip,
            0.76,
        );

        canvas.into_straight_rgba()
    }

    /// Render the miniature harmonic swirl emblem for terminal Braille fallback
    /// and window picture compatibility (transparent outer corners).
    pub(super) fn render_ticker_beacon(w: u32, h: u32, phase: f32, active: bool) -> Vec<u8> {
        let (w, h) = (w.max(8), h.max(8));
        let mut canvas = LightCanvas::new(w, h);
        let wf = w as f32;
        let hf = h as f32;
        let cy = hf * 0.52;
        let tau = phase * TAU;

        let base_rgb = if active {
            [0.24, 0.82, 0.96]
        } else {
            [0.34, 0.88, 0.72]
        };
        let accent_rgb = if active {
            [0.96, 0.72, 0.34]
        } else {
            [0.78, 0.95, 1.00]
        };

        let steps = (w as usize).clamp(24, 120);
        let mut prev_a = None;
        let mut prev_b = None;
        for i in 0..=steps {
            let u = i as f32 / steps as f32;
            let bell = (u * PI).sin().max(0.0);
            let x = 2.0 + u * (wf - 4.0);
            let ya = cy + (u * TAU * 1.5 - tau).sin() * hf * 0.28 * bell;
            let yb = cy + (u * TAU * 2.0 + tau).cos() * hf * 0.22 * bell;
            if let Some(p0) = prev_a {
                draw_silk_segment(&mut canvas, p0, (x, ya), 0.64, 2.0, base_rgb, base_rgb, 0.80, 0.22);
            }
            if let Some(p0) = prev_b {
                draw_silk_segment(&mut canvas, p0, (x, yb), 0.52, 1.7, accent_rgb, accent_rgb, 0.60, 0.16);
            }
            prev_a = Some((x, ya));
            prev_b = Some((x, yb));
        }
        draw_star_glint(&mut canvas, wf * 0.5, cy, (hf * 0.20).max(2.5), accent_rgb, 0.84);
        let mut rgba = canvas.into_straight_rgba();
        rgba[3] = 0;
        rgba
    }

    fn braille_cells(at: Rect, w: u32, h: u32, rgba: &[u8]) -> Vec<(char, Color, bool)> {
        const BITS: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];
        let mut out = Vec::with_capacity(usize::from(at.width) * usize::from(at.height));
        for cy in 0..at.height {
            for cx in 0..at.width {
                let mut mask = 0u8;
                let mut sum = [0u32; 3];
                let mut lit = 0u32;
                let mut max_luma = 0u32;
                for dy in 0..4u32 {
                    for dx in 0..2u32 {
                        let px = (u32::from(cx) * 2 + dx).min(w.saturating_sub(1));
                        let py = (u32::from(cy) * 4 + dy).min(h.saturating_sub(1));
                        let o = ((py * w + px) * 4) as usize;
                        if o + 3 >= rgba.len() {
                            continue;
                        }
                        let a = u32::from(rgba[o + 3]);
                        if a < 48 {
                            continue;
                        }
                        let r = u32::from(rgba[o]) * a / 255;
                        let g = u32::from(rgba[o + 1]) * a / 255;
                        let b = u32::from(rgba[o + 2]) * a / 255;
                        let luma = (r * 3 + g * 6 + b) / 10;
                        max_luma = max_luma.max(luma);
                        if luma >= 34 {
                            mask |= BITS[dy as usize][dx as usize];
                            sum[0] += r;
                            sum[1] += g;
                            sum[2] += b;
                            lit += 1;
                        }
                    }
                }
                if lit > 0 {
                    let glyph = char::from_u32(0x2800 + u32::from(mask)).unwrap_or(' ');
                    let color = Color::Rgb(
                        (sum[0] / lit).min(255) as u8,
                        (sum[1] / lit).min(255) as u8,
                        (sum[2] / lit).min(255) as u8,
                    );
                    out.push((glyph, color, true));
                } else {
                    out.push((' ', Color::Rgb(6, 14, 24), false));
                }
            }
        }
        out
    }

    pub(super) fn paint_braille(buf: &mut Buffer, at: Rect, w: u32, h: u32, rgba: &[u8]) {
        let cells = braille_cells(at, w, h, rgba);
        for (i, &(glyph, fg, _)) in cells.iter().enumerate() {
            let x = at.x + (i as u16 % at.width);
            let y = at.y + (i as u16 / at.width);
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_char(glyph).set_fg(fg);
            }
        }
    }

    pub(super) fn paint_braille_transparent(buf: &mut Buffer, at: Rect, w: u32, h: u32, rgba: &[u8]) {
        let cells = braille_cells(at, w, h, rgba);
        for (i, &(glyph, fg, lit)) in cells.iter().enumerate() {
            if !lit {
                continue;
            }
            let x = at.x + (i as u16 % at.width);
            let y = at.y + (i as u16 / at.width);
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_char(glyph).set_fg(fg);
            }
        }
    }
}

#[cfg(feature = "glass")]
pub(crate) use window::*;

#[cfg(feature = "glass")]
mod window {
    use super::*;
    use angel_glass::Layer;
    use angel_glass::card::{Card, Entrance, Film, Knight, TITLE_ROWS};
    use angel_glass::graphics::Picture;
    use angel_glass::{LayerKind, Placement};
    use std::sync::{Arc, Mutex, OnceLock};

    pub(crate) use angel_plug::loop_art::ArtKey;

    const BASE: u32 = angel_glass::LAYER_PICTURES + 0x4C4F_0000;
    const IDLE: u32 = BASE + 1;
    const LAUNCH: u32 = BASE + 2;
    const GOAL: u32 = BASE + 3;
    pub(crate) const TICKER_RACER_RUN: u32 = BASE + 5;
    pub(crate) const TICKER_RACER_IDLE: u32 = BASE + 6;
    const TEXT_SHADE: u32 = BASE + 7;
    const MOST_FILM_PX: u32 = 1040;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Phase {
        Open,
        Launch,
    }

    pub(crate) struct Art {
        pub(crate) key: ArtKey,
        idle: Reel,
        launch: Reel,
        goal: Reel,
    }

    #[derive(Clone)]
    pub(crate) struct Reel {
        pub(crate) sheet: Arc<Picture>,
        pub(crate) frame: (u32, u32),
        pub(crate) frames: u16,
        pub(crate) cols: u16,
        pub(crate) fps: f32,
    }

    impl Reel {
        fn film(&self, at: Rect, once: bool) -> Film {
            Film {
                sheet: Arc::clone(&self.sheet),
                frame: self.frame,
                frames: self.frames,
                cols: self.cols,
                fps: self.fps,
                once,
                at,
            }
        }
    }

    #[derive(Default)]
    struct Slot {
        ready: Option<Arc<Art>>,
        making: Option<ArtKey>,
    }

    static ART: OnceLock<Mutex<Slot>> = OnceLock::new();

    pub(crate) fn art(key: ArtKey) -> Option<Arc<Art>> {
        let slot = ART.get_or_init(Default::default);
        let mut held = slot.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(art) = held.ready.as_ref().filter(|a| a.key == key) {
            return Some(Arc::clone(art));
        }
        if held.making.is_none() {
            held.making = Some(key);
            let spawned = std::thread::Builder::new()
                .name("loop-card-art".into())
                .spawn(move || {
                    let art = make(key).map(Arc::new);
                    let mut held = ART
                        .get_or_init(Default::default)
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    if held.making == Some(key) {
                        if art.is_some() {
                            held.ready = art;
                        }
                        held.making = None;
                    }
                });
            if spawned.is_err() {
                held.making = None;
            }
        }
        held.ready.as_ref().map(Arc::clone)
    }

    fn pack_sheet(id: u32, frame_w: u32, frame_h: u32, frames: Vec<Vec<u8>>, fps: f32) -> Reel {
        let count = frames.len().max(1);
        let cols = (8192 / frame_w.max(1)).clamp(1, count as u32) as usize;
        let rows = count.div_ceil(cols);
        let sheet_w = frame_w * cols as u32;
        let sheet_h = frame_h * rows as u32;
        let mut rgba = vec![0u8; (sheet_w * sheet_h * 4) as usize];
        for (i, frame) in frames.iter().enumerate() {
            let col = (i % cols) as u32;
            let row = (i / cols) as u32;
            for y in 0..frame_h {
                let src_off = (y * frame_w * 4) as usize;
                let dst_off = (((row * frame_h + y) * sheet_w + col * frame_w) * 4) as usize;
                let bytes = (frame_w * 4) as usize;
                if src_off + bytes <= frame.len() && dst_off + bytes <= rgba.len() {
                    rgba[dst_off..dst_off + bytes]
                        .copy_from_slice(&frame[src_off..src_off + bytes]);
                }
            }
        }
        Reel {
            sheet: Arc::new(Picture {
                id,
                width: sheet_w,
                height: sheet_h,
                rgba,
                cols: 0,
                rows: 0,
            }),
            frame: (frame_w, frame_h),
            frames: count as u16,
            cols: cols as u16,
            fps,
        }
    }

    pub(crate) fn make(key: ArtKey) -> Option<Art> {
        let px = |(cols, rows): (u16, u16)| {
            let (w, h) = (
                u32::from(cols) * u32::from(key.cell.0.max(1)),
                u32::from(rows) * u32::from(key.cell.1.max(1)),
            );
            let k = (MOST_FILM_PX as f32 / w.max(1) as f32).min(1.0);
            (
                ((w as f32 * k) as u32).max(16),
                ((h as f32 * k) as u32).max(8),
            )
        };
        let (fw, fh) = px(key.film);
        let idle_frames = (0..24)
            .map(|i| night_watch::render_banner_frame(fw, fh, i as f32 / 24.0, false))
            .collect();
        let launch_frames = (0..16)
            .map(|i| night_watch::render_banner_frame(fw, fh, i as f32 / 15.0, true))
            .collect();
        // Primitive objective crest retired; keep a 1x1 transparent sentinel reel for Art ABI.
        let goal_frames = vec![vec![0u8; 4]];
        Some(Art {
            key,
            idle: pack_sheet(IDLE, fw, fh, idle_frames, 10.0),
            launch: pack_sheet(LAUNCH, fw, fh, launch_frames, 12.0),
            goal: pack_sheet(GOAL, 1, 1, goal_frames, 1.0),
        })
    }

    pub(crate) fn art_key(plan: Plan, cell: (u16, u16)) -> ArtKey {
        ArtKey {
            cell,
            film: (plan.width, plan.film_rows.max(FILM_MIN_ROWS)),
            goal: (GOAL_COLS, GOAL_ROWS),
        }
    }

    pub(crate) fn card_plan(root: Rect) -> Option<Plan> {
        card_plan_above(root, None)
    }

    pub(crate) fn card_plan_above(root: Rect, composer_y: Option<u16>) -> Option<Plan> {
        // When the chat composer is live below the workspace, fit `/loop` cleanly ABOVE
        // `composer_y` (leaving a 1-row docking collar so its bottom circuit border rises
        // directly from the top border of the chat box without overlapping `Write a message...`).
        if let Some(cy) = composer_y
            && cy > root.y + 18
        {
            let band_h = cy.saturating_sub(root.y).saturating_sub(1);
            let band = Rect::new(root.x, root.y, root.width, band_h);
            let margin = if band_h >= 28 { 3 } else { 2 };
            if let Some(plan) = glass_plan(band, TITLE_ROWS, margin) {
                return Some(plan);
            }
        }
        glass_plan(root, TITLE_ROWS, 4)
    }

    pub(crate) fn card(
        root: Rect,
        dialog: &LoopLaunchDialog,
        art: Option<&Art>,
        phase: Phase,
    ) -> Option<(Card, Vec<LoopDialogHit>)> {
        card_above(root, None, dialog, art, phase)
    }

    pub(crate) fn card_above(
        root: Rect,
        composer_y: Option<u16>,
        dialog: &LoopLaunchDialog,
        art: Option<&Art>,
        phase: Phase,
    ) -> Option<(Card, Vec<LoopDialogHit>)> {
        let plan = card_plan_above(root, composer_y)?;
        let mut pressed;
        let dialog = if phase == Phase::Launch {
            pressed = dialog.clone();
            pressed.apply(LoopDialogAction::Start);
            &pressed
        } else {
            dialog
        };
        let composed = compose(dialog, plan, TITLE_ROWS, true);
        let height = composed.buffer.area.height;
        let area = centred(root, plan.width, height);
        let y = if let Some(cy) = composer_y
            && cy > root.y + height + 2
        {
            // Sit cleanly raised directly above the chat box (`composer_y - 1`) so the bottom
            // circuit dock bridges tightly across a crisp ~24-37px collar onto `comp_top`!
            cy.saturating_sub(1 + height)
                .max(root.y + 2.min(root.height))
        } else {
            area.y.max(root.y + 2.min(root.height))
        };
        let area = Rect { y, ..area };
        let has_modern = composed.lower_chamber.is_some();
        let shade = (!has_modern).then(|| text_shade(&composed));
        let mut card = Card::new(area, composed.buffer)?;
        card.title = title(dialog).to_string();
        card.serial = serial(dialog);
        card.entrance = Entrance::Pop;
        if let Some(shade) = shade {
            card.films.push(shade);
        }
        if let Some(chamber) = composed.lower_chamber {
            // Lock the SacredLattice lotus center pixel-exact onto the middle Chronometer dial
            // (`TIME LIMIT` / `ENDLESS`), whose GPU arc center is `(0.5, 0.52)` inside `mid.rect`.
            let center = composed.dials.get(1).map_or([0.5, 0.42], |mid| {
                let cx = (f32::from(mid.rect.x) + f32::from(mid.rect.width) * 0.5
                    - f32::from(chamber.x))
                    / f32::from(chamber.width).max(1.0);
                let cy = (f32::from(mid.rect.y) + f32::from(mid.rect.height) * 0.52
                    - f32::from(chamber.y))
                    / f32::from(chamber.height).max(1.0);
                [cx.clamp(0.05, 0.95), cy.clamp(0.05, 0.95)]
            });
            card.sacred_backdrop = Some(angel_glass::card::CardSacredBackdrop {
                rect: chamber,
                color: [0.24, 0.68, 0.80, 0.82],
                accent: [0.36, 0.84, 0.94, 1.0],
                intensity: 0.44, // Calibrated whisper full-coverage Flower-of-Life centered on ENDLESS dial
                scale: 0.50,
                center,
                notch_clip: 2, // Clip cleanly to Concept B bottom-left stepped notch
            });
        }
        card.objective_strip = composed.objective_strip;
        card.dials = composed.dials;
        card.buttons = composed.buttons;
        if let Some(art) = art {
            if let Some(at) = composed.film {
                card.films.push(match phase {
                    Phase::Open => art.idle.film(at, false),
                    Phase::Launch => art.launch.film(at, true),
                });
            }
            if !has_modern
                && let Some(at) = composed.goal
            {
                card.films.push(art.goal.film(at, false));
            }
        }
        card.cursor = composed.cursor;
        card.cursor_cols = composed.cursor_cols;
        card.knight = match phase {
            Phase::Open => Knight::Present,
            Phase::Launch => Knight::Cheer,
        };
        Some((card, offset(composed.hits, area)))
    }

    fn text_shade(composed: &Composed) -> Film {
        struct Shade {
            area: Rect,
            rows: Vec<Rect>,
            sheet: Arc<Picture>,
        }
        static SHADE: OnceLock<Mutex<Option<Shade>>> = OnceLock::new();
        let buffer = &composed.buffer;
        let area = buffer.area;
        let mut rows = vec![Rect::new(INSET, 1, area.width - 2 * INSET, 2)];
        for y in TITLE_ROWS..area.height {
            let written = (0..area.width).any(|x| {
                let cell = &buffer[(x, y)];
                !cell.symbol().trim().is_empty() && !cell.modifier.contains(Modifier::HIDDEN)
            });
            if written {
                let left = composed
                    .goal
                    .filter(|goal| y >= goal.y && y < goal.bottom())
                    .map_or(INSET, |goal| goal.right() + 3);
                rows.push(Rect::new(left, y, area.width - INSET - left, 1));
            }
        }
        let mut held = SHADE
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if held
            .as_ref()
            .is_none_or(|s| s.area != area || s.rows != rows)
        {
            let (cw, ch) = (8, 16);
            let (w, h) = (u32::from(area.width) * cw, u32::from(area.height) * ch);
            let mut rgba = vec![0; (w * h * 4) as usize];
            let (fx, fy) = (cw as f32, ch as f32 * 0.375);
            for row in &rows {
                let (left, top) = (u32::from(row.x) * cw, u32::from(row.y) * ch);
                let (right, bottom) = (u32::from(row.right()) * cw, u32::from(row.bottom()) * ch);
                for y in top.saturating_sub(fy as u32)..(bottom + fy as u32).min(h) {
                    for x in left.saturating_sub(fx as u32)..(right + fx as u32).min(w) {
                        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                        let dx = (left as f32 - px).max(px - right as f32).max(0.0) / fx;
                        let dy = (top as f32 - py).max(py - bottom as f32).max(0.0) / fy;
                        let d = dx.hypot(dy).min(1.0);
                        let a = ((1.0 - d * d * (3.0 - 2.0 * d)) * 255.0).round() as u8;
                        let o = ((y * w + x) * 4) as usize;
                        rgba[o..o + 3].copy_from_slice(&[7, 13, 22]);
                        rgba[o + 3] = rgba[o + 3].max(a);
                    }
                }
            }
            *held = Some(Shade {
                area,
                rows,
                sheet: Arc::new(Picture {
                    id: TEXT_SHADE,
                    width: w,
                    height: h,
                    rgba,
                    cols: 0,
                    rows: 0,
                }),
            });
        }
        let sheet = Arc::clone(&held.as_ref().unwrap().sheet);
        Film {
            frame: (sheet.width, sheet.height),
            sheet,
            frames: 1,
            cols: 1,
            fps: 0.0,
            once: false,
            at: area,
        }
    }

    fn serial(dialog: &LoopLaunchDialog) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        "loop-card".hash(&mut hasher);
        title(dialog).hash(&mut hasher);
        dialog.task.hash(&mut hasher);
        hasher.finish()
    }

    pub(crate) fn ticker_pictures(cell: (u16, u16)) -> [Picture; 2] {
        let (cw, ch) = (u32::from(cell.0.max(1)), u32::from(cell.1.max(1)));
        let (w, h) = (12 * cw, 2 * ch);
        let picture = |id: u32, phase: f32, active: bool| Picture {
            id,
            width: w,
            height: h,
            rgba: night_watch::render_ticker_beacon(w, h, phase, active),
            cols: 0,
            rows: 0,
        };
        [
            picture(TICKER_RACER_RUN, 0.2, true),
            picture(TICKER_RACER_IDLE, 0.0, false),
        ]
    }

    pub(crate) fn ticker_layers(race: &Race, area: Rect, phase: f32, fade: f32) -> Vec<Layer> {
        if area.width < TICKER_MIN_COLS || area.height < 2 {
            return Vec::new();
        }
        let (clock_left, _) = race.left();
        let progress = if race.complete {
            1.0
        } else if race.laps > 0 {
            race.laps_done as f32 / race.laps as f32
        } else if let Some(left) = clock_left {
            1.0 - left
        } else {
            0.0
        }
        .clamp(0.0, 1.0);

        // Top-bar silky wave action has been moved down onto the chat composer's active
        // border (`orrery.rs` composer breakout), keeping the top loop strip razor-clean,
        // calm, and architectural: only subtle quiet typography + flat bottom circuit seam.
        let _ = (race, area, phase, fade, progress);
        Vec::new()
    }
}

#[cfg(test)]
#[path = "../../../tests/cockpit/app/loop_card__tests.rs"]
mod tests;
