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
    HUD_BLUE, HUD_DIM, HUD_GOLD, HUD_MODAL_BG, HUD_PHOSPHOR, HUD_PICK_BG, HUD_TEXT, HUD_VERIFIED,
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    widgets::{Block, BorderType, Borders, Clear, Widget},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

const TEXT: Color = HUD_TEXT;
const SOFT: Color = HUD_DIM;
const FAINT: Color = Color::Rgb(42, 74, 102);
const BRIGHT: Color = Color::Rgb(234, 246, 255);
const ACCENT: Color = HUD_PHOSPHOR;
const GOLD: Color = HUD_GOLD;
const READY: Color = HUD_VERIFIED;
const EDGE: Color = HUD_BLUE;
const PICK_BG: Color = HUD_PICK_BG;
const MODAL_BG: Color = HUD_MODAL_BG;

const MAX_COLS: u16 = 86;
const MIN_COLS: u16 = 60;
const INSET: u16 = 3;
const FILM_ROWS: u16 = 10;
const FILM_MIN_ROWS: u16 = 5;
const GOAL_ROWS: u16 = 6;
const GOAL_COLS: u16 = 26;
const VALUE_COLS: u16 = 9;

const CANCEL: &str = "cancel";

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

pub(crate) struct Composed {
    pub(crate) buffer: Buffer,
    pub(crate) cursor: Option<u16>,
    pub(crate) cursor_cols: Option<(u16, u16)>,
    pub(crate) hits: Vec<LoopDialogHit>,
    pub(crate) film: Option<Rect>,
    pub(crate) goal: Option<Rect>,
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
    if secs % 86_400 == 0 && secs >= 86_400 {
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
    let width = plan.width;
    let height = plan.height(title_rows);
    let mut buffer = Buffer::empty(Rect::new(0, 0, width, height));
    let mut hits = Vec::new();
    let right = width.saturating_sub(INSET);
    let mut y = title_rows;

    let film =
        (plan.film_rows > 0).then(|| Rect::new(2, y, width.saturating_sub(4), plan.film_rows));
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
                .fg(if focused { ACCENT } else { SOFT })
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
    let shade = |on: bool, style: Style| {
        if on && !glass {
            style.bg(PICK_BG)
        } else {
            style
        }
    };
    let start_style = if start_focused {
        Style::new().fg(READY).add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(ACCENT).add_modifier(Modifier::BOLD)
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
                    Style::new().bg(PICK_BG),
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
                Style::new().fg(ACCENT),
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
    if focused && !glass {
        buffer.set_stringn(
            x,
            y,
            " ".repeat(usize::from(span)),
            usize::from(span),
            Style::new().bg(PICK_BG),
        );
    }
    let bg = |style: Style| {
        if focused && !glass {
            style.bg(PICK_BG)
        } else {
            style
        }
    };
    let arrow = bg(Style::new().fg(if focused { ACCENT } else { FAINT }));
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
            Style::new().fg(if picker.entry { GOLD } else { ACCENT })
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
    let Some(plan) = plan(root, BOX_TITLE_ROWS, true, 6) else {
        Clear.render(area, buf);
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_bg(MODAL_BG);
                }
            }
        }
        Block::default()
            .borders(Borders::ALL)
            .border_type(if crate::ui::glyphs::ascii_chrome_enabled() {
                BorderType::Plain
            } else {
                BorderType::Rounded
            })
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
                Style::new().fg(SOFT).bg(MODAL_BG),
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
                cell.set_bg(MODAL_BG);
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
                    cell.set_bg(MODAL_BG);
                }
            }
        }
    }
    let border_color = if dialog.is_podrace() { GOLD } else { EDGE };
    Block::default()
        .borders(Borders::ALL)
        .border_type(if crate::ui::glyphs::ascii_chrome_enabled() {
            BorderType::Plain
        } else {
            BorderType::Rounded
        })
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
                Style::new().fg(border_color).bg(MODAL_BG),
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
            .bg(MODAL_BG)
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
            Style::new().fg(ACCENT).add_modifier(Modifier::BOLD),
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
                ("━", if race.complete { READY } else { ACCENT })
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

/// Bespoke Arthurian-cyber Night-Watch procedural renderer shared by both Glass
/// RGBA films and Terminal Braille views. Palette harmonizes directly with
/// angelX's steel-blue (`#5bbeff`), phosphor (`#56e8ff`), sovereign-gold
/// (`#ffcf5c`), and alchemical-emerald (`#63f1a9`) HUD chrome.
mod night_watch {
    use ratatui::{buffer::Buffer, layout::Rect, style::Color};

    fn blend(dst: &mut [u8], r: u8, g: u8, b: u8, a: f32) {
        let a = a.clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let inv = 1.0 - a;
        dst[0] = (dst[0] as f32 * inv + r as f32 * a).round().clamp(0.0, 255.0) as u8;
        dst[1] = (dst[1] as f32 * inv + g as f32 * a).round().clamp(0.0, 255.0) as u8;
        dst[2] = (dst[2] as f32 * inv + b as f32 * a).round().clamp(0.0, 255.0) as u8;
        dst[3] = ((dst[3] as f32 / 255.0 + a * (1.0 - dst[3] as f32 / 255.0)) * 255.0)
            .round()
            .clamp(0.0, 255.0) as u8;
    }

    fn set_px(rgba: &mut [u8], w: u32, h: u32, x: i32, y: i32, r: u8, g: u8, b: u8, a: f32) {
        if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
            return;
        }
        let o = ((y as u32 * w + x as u32) * 4) as usize;
        blend(&mut rgba[o..o + 4], r, g, b, a);
    }

    fn draw_glow(rgba: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, radius: f32, rgb: [u8; 3], peak: f32) {
        let x0 = (cx - radius).floor().max(0.0) as i32;
        let x1 = (cx + radius).ceil().min(w as f32 - 1.0) as i32;
        let y0 = (cy - radius).floor().max(0.0) as i32;
        let y1 = (cy + radius).ceil().min(h as f32 - 1.0) as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let d = ((x as f32 - cx).hypot(y as f32 - cy)) / radius.max(1.0);
                if d < 1.0 {
                    let falloff = (1.0 - d * d).powi(2) * peak;
                    set_px(rgba, w, h, x, y, rgb[0], rgb[1], rgb[2], falloff);
                }
            }
        }
    }

    fn draw_rect(rgba: &mut [u8], w: u32, h: u32, x0: i32, y0: i32, x1: i32, y1: i32, rgb: [u8; 3], a: f32) {
        for y in y0.max(0)..y1.min(h as i32) {
            for x in x0.max(0)..x1.min(w as i32) {
                set_px(rgba, w, h, x, y, rgb[0], rgb[1], rgb[2], a);
            }
        }
    }

    const CAMELOT_PNG: &[u8] = include_bytes!("../../assets/loop/camelot-banner.png");

    fn camelot_plate() -> Option<&'static (u32, u32, Vec<u8>)> {
        static PLATE: std::sync::OnceLock<Option<(u32, u32, Vec<u8>)>> = std::sync::OnceLock::new();
        PLATE
            .get_or_init(|| {
                let img = image::load_from_memory(CAMELOT_PNG).ok()?.to_rgba8();
                Some((img.width(), img.height(), img.into_raw()))
            })
            .as_ref()
    }

    fn is_open_sky(rgba: &[u8], w: u32, h: u32, x: i32, y: i32) -> bool {
        if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
            return false;
        }
        let o = ((y as u32 * w + x as u32) * 4) as usize;
        rgba[o] == 0 && rgba[o + 1] == 0 && rgba[o + 2] == 0
    }

    /// Plot a crisp 2x2 Macbeth logical pixel block snapped to the 2px grid (no blurry glow blobs).
    fn set_macbeth_dot(rgba: &mut [u8], w: u32, h: u32, lx: i32, ly: i32, rgb: [u8; 3]) {
        let px = lx * 2;
        let py = ly * 2;
        for dy in 0..2 {
            for dx in 0..2 {
                let x = px + dx;
                let y = py + dy;
                if x >= 0 && y >= 0 && x < w as i32 && y < h as i32 {
                    let o = ((y as u32 * w + x as u32) * 4) as usize;
                    rgba[o] = rgb[0];
                    rgba[o + 1] = rgb[1];
                    rgba[o + 2] = rgb[2];
                    rgba[o + 3] = 255;
                }
            }
        }
    }

    /// Render one frame of the panoramic Night-Watch banner: pure 1-bit Macbeth
    /// technical Camelot plate on `#000000` black with slow, meditative 1-bit
    /// instrumentation — quiet celestial reticle gliding along the outer astrolabe,
    /// subtle golden candlelight breath, slow ocean shimmer, and calm coordinate stars.
    pub(super) fn render_banner_frame(w: u32, h: u32, phase: f32, launching: bool) -> Vec<u8> {
        let (w, h) = (w.max(8), h.max(8));
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let wf = w as f32;
        let hf = h as f32;

        // 1. Base layer: crisp nearest-neighbor blit of the 4-color 1-bit Macbeth Camelot plate
        //    so every 2x2 dither pixel stays razor-sharp on pure #000000 void.
        if let Some((sw, sh, src)) = camelot_plate() {
            let sw = *sw;
            let sh = *sh;
            let scale_y = sh as f32 / hf;
            let src_vis_w = (wf * scale_y).min(sw as f32);
            let src_x0 = (sw as f32 - src_vis_w) * 0.5;
            for y in 0..h {
                let sy = (((y as f32 + 0.5) * scale_y).floor() as u32).min(sh - 1);
                for x in 0..w {
                    let sx = ((src_x0 + (x as f32 + 0.5) * (src_vis_w / wf)).floor() as u32)
                        .min(sw - 1);
                    let so = ((sy * sw + sx) * 4) as usize;
                    let do_ = ((y * w + x) * 4) as usize;
                    rgba[do_..do_ + 4].copy_from_slice(&src[so..so + 4]);
                }
            }
        } else {
            for px in rgba.chunks_exact_mut(4) {
                px.copy_from_slice(&[0, 0, 0, 255]);
            }
        }

        let lw = (w / 2).max(4) as i32;
        let lh = (h / 2).max(4) as i32;
        let lwf = lw as f32;
        let lhf = lh as f32;
        let tau = phase * std::f32::consts::TAU;

        // 2. Subtle, calm monochrome 1-bit breathing on rose-window filigree & outer ocean shimmer.
        for ly in 0..lh {
            let yn = ly as f32 / lhf;
            for lx in 0..lw {
                let xn = lx as f32 / lwf;
                let o = (((ly * 2) as u32 * w + (lx * 2) as u32) * 4) as usize;
                let (r, g, b) = (rgba[o], rgba[o + 1], rgba[o + 2]);
                // Delicate slow 1-bit moonlight shimmer on left ocean blocks.
                if xn < 0.34 && yn > 0.56 && r > 180 && g > 180 && b > 180 {
                    let s = (tau + xn * 19.0 + yn * 41.0).sin();
                    if s > 0.88 {
                        set_macbeth_dot(&mut rgba, w, h, lx, ly, [130, 152, 174]);
                    }
                }
            }
        }

        // 3. Quiet monochrome 1-bit coordinate stars breathing slowly strictly inside open #000000 sky.
        let sky_max_y = (lhf * 0.56) as u32;
        for i in 0..18u32 {
            let hash = i.wrapping_mul(2_654_435_761);
            let lx = (8 + ((hash >> 8) % (lw as u32).saturating_sub(16).max(1))) as i32;
            let ly = (6 + ((hash >> 16) % sky_max_y.saturating_sub(6).max(1))) as i32;
            if !is_open_sky(&rgba, w, h, lx * 2, ly * 2) {
                continue;
            }
            let b = (tau + i as f32 * 1.17).sin();
            if b > 0.42 {
                let col = if i % 4 == 0 {
                    [232, 238, 244]
                } else {
                    [112, 134, 156]
                };
                set_macbeth_dot(&mut rgba, w, h, lx, ly, col);
            }
        }

        // 4. Meditative slow celestial transit along the middle Metatron astrolabe ring
        //    (100% inside the frame from horizon to horizon — pure monochrome 1-bit reticle,
        //    shifting to crisp emerald only when LAUNCH LOOP is triggered).
        let cx = lwf * 0.50;
        let cy = lhf * 0.62;
        let mid_r = (lhf * 0.66).min(lwf * 0.20);
        let u = if launching {
            (0.12 + phase * 0.76).clamp(0.0, 0.96)
        } else {
            (phase.fract() + 1.0).fract()
        };
        let deg = 200.0 + u * 140.0;
        let ang = deg.to_radians();
        let rx = (cx + ang.cos() * mid_r).round() as i32;
        let ry = (cy + ang.sin() * mid_r * 0.78).round() as i32;

        let reticle_col = if launching { [112, 244, 178] } else { [232, 238, 244] };
        let wake_col = if launching { [64, 168, 128] } else { [108, 130, 154] };

        // Quiet 4-dot stippled trailing pulse behind the reticle (pure 1-bit monochrome dots).
        for step in 1..=4 {
            let td = deg - step as f32 * 3.8;
            if td < 200.0 {
                continue;
            }
            let ta = td.to_radians();
            let tx = (cx + ta.cos() * mid_r).round() as i32;
            let ty = (cy + ta.sin() * mid_r * 0.78).round() as i32;
            if tx >= 6 && tx < lw - 6 && ty >= 5 && ty < lh - 5 && is_open_sky(&rgba, w, h, tx * 2, ty * 2) {
                set_macbeth_dot(&mut rgba, w, h, tx, ty, if step == 1 { reticle_col } else { wake_col });
            }
        }

        // Crisp 1-bit diamond reticle + subtle crosshair.
        if rx >= 8 && rx < lw - 8 && ry >= 6 && ry < lh - 6 {
            set_macbeth_dot(&mut rgba, w, h, rx, ry, [255, 255, 255]);
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                set_macbeth_dot(&mut rgba, w, h, rx + dx, ry + dy, reticle_col);
            }
            for (dx, dy) in [(-3, 0), (3, 0), (0, -3), (0, 3)] {
                if is_open_sky(&rgba, w, h, (rx + dx) * 2, (ry + dy) * 2) {
                    set_macbeth_dot(&mut rgba, w, h, rx + dx, ry + dy, wake_col);
                }
            }
        }

        // 5. Quiet activation of the 6 Metatron astrolabe nodes as the reticle passes each azimuth.
        for &ndeg in &[202.0f32, 224.0, 248.0, 292.0, 316.0, 338.0] {
            let dist_deg = (deg - ndeg).abs();
            if dist_deg < 22.0 {
                let na = ndeg.to_radians();
                let nx = (cx + na.cos() * mid_r).round() as i32;
                let ny = (cy + na.sin() * mid_r * 0.78).round() as i32;
                let col = if dist_deg < 9.0 { [255, 255, 255] } else { reticle_col };
                set_macbeth_dot(&mut rgba, w, h, nx, ny, col);
            }
        }

        // 6. Subtle 1-bit silver spire glint atop Camelot's tallest spire tip (slow breathing pulse).
        let spire_lx = (lwf * 0.519).round() as i32;
        let spire_ly = (lhf * 0.088).round() as i32;
        if tau.sin() > 0.10 || launching {
            set_macbeth_dot(&mut rgba, w, h, spire_lx, spire_ly, [255, 255, 255]);
            if tau.sin() > 0.65 || launching {
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    set_macbeth_dot(&mut rgba, w, h, spire_lx + dx, spire_ly + dy, reticle_col);
                }
            }
        }

        rgba
    }

    /// Render the illuminated Excalibur & Orbital Ring objective emblem.
    pub(super) fn render_crest_frame(w: u32, h: u32, phase: f32) -> Vec<u8> {
        let (w, h) = (w.max(8), h.max(8));
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let cx = w as f32 * 0.5;
        let cy = h as f32 * 0.52;
        let r = w.min(h) as f32 * 0.40;

        // Soft midnight circular vignette.
        for y in 0..h {
            for x in 0..w {
                let d = (x as f32 - cx).hypot(y as f32 - cy) / (w.max(h) as f32 * 0.65);
                let o = ((y * w + x) * 4) as usize;
                let a = (1.0 - d * d).clamp(0.15, 0.92);
                rgba[o..o + 4].copy_from_slice(&[6, 15, 26, (a * 255.0) as u8]);
            }
        }

        // Glowing steel-blue / phosphor compass ring.
        let pulse = 0.72 + 0.28 * (phase * std::f32::consts::TAU).sin();
        draw_glow(&mut rgba, w, h, cx, cy, r * 1.15, [86, 232, 255], 0.22 * pulse);
        for deg in 0..180 {
            let ang = (deg as f32 * 2.0).to_radians();
            let px = cx + ang.cos() * r;
            let py = cy + ang.sin() * r;
            set_px(&mut rgba, w, h, px.round() as i32, py.round() as i32, 91, 190, 255, 0.75);
        }
        // Orbiting gold bead on the crest ring.
        let orb_ang = phase * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        draw_glow(
            &mut rgba,
            w,
            h,
            cx + orb_ang.cos() * r,
            cy + orb_ang.sin() * r,
            (r * 0.28).max(2.0),
            [255, 207, 92],
            0.95,
        );

        // Silver sword blade rising vertically through the center.
        let blade_top = (cy - r * 0.72) as i32;
        let blade_bot = (cy + r * 0.58) as i32;
        let guard_y = (cy + r * 0.22) as i32;
        let cx_i = cx.round() as i32;
        draw_rect(&mut rgba, w, h, cx_i - 1, blade_top, cx_i + 2, guard_y, [220, 240, 255], 0.95);
        // Crossguard in sovereign gold.
        let guard_half = (r * 0.36).max(3.0) as i32;
        draw_rect(&mut rgba, w, h, cx_i - guard_half, guard_y, cx_i + guard_half + 1, guard_y + 2, [255, 207, 92], 0.95);
        // Hilt & pommel.
        draw_rect(&mut rgba, w, h, cx_i - 1, guard_y + 2, cx_i + 2, blade_bot, [91, 190, 255], 0.9);
        draw_glow(&mut rgba, w, h, cx, blade_top as f32, (r * 0.22).max(2.0), [86, 232, 255], 0.85);
        rgba
    }

    /// Render the docked running-loop orbital beacon emblem (transparent outer corners).
    pub(super) fn render_ticker_beacon(w: u32, h: u32, phase: f32, active: bool) -> Vec<u8> {
        let (w, h) = (w.max(8), h.max(8));
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let cx = w as f32 * 0.50;
        let cy = h as f32 * 0.52;
        let rx = w as f32 * 0.38;
        let ry = h as f32 * 0.34;
        // Elliptical orbital ring.
        for deg in 0..120 {
            let ang = (deg as f32 * 3.0).to_radians();
            let px = cx + ang.cos() * rx;
            let py = cy + ang.sin() * ry;
            set_px(&mut rgba, w, h, px.round() as i32, py.round() as i32, 91, 190, 255, 0.8);
        }
        // Central emerald/cyan core diamond.
        let core_col = if active { [86, 232, 255] } else { [99, 241, 169] };
        draw_glow(&mut rgba, w, h, cx, cy, (h as f32 * 0.30).max(2.0), core_col, 0.92);
        // Orbiting gold sentinel node.
        let ang = phase * std::f32::consts::TAU;
        let bx = cx + ang.cos() * rx;
        let by = cy + ang.sin() * ry;
        let node_col = if active { [255, 207, 92] } else { [184, 228, 255] };
        draw_glow(&mut rgba, w, h, bx, by, (h as f32 * 0.24).max(2.0), node_col, 0.95);
        // Keep exact corner transparent for clean alpha framing.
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
    const MOST_FILM_PX: u32 = 960;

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
        let (gw, gh) = px(key.goal);
        let idle_frames = (0..32)
            .map(|i| night_watch::render_banner_frame(fw, fh, i as f32 / 32.0, false))
            .collect();
        let launch_frames = (0..16)
            .map(|i| night_watch::render_banner_frame(fw, fh, i as f32 / 15.0, true))
            .collect();
        let goal_frames = (0..12)
            .map(|i| night_watch::render_crest_frame(gw, gh, i as f32 / 12.0))
            .collect();
        Some(Art {
            key,
            idle: pack_sheet(IDLE, fw, fh, idle_frames, 4.0),
            launch: pack_sheet(LAUNCH, fw, fh, launch_frames, 8.0),
            goal: pack_sheet(GOAL, gw, gh, goal_frames, 6.0),
        })
    }

    pub(crate) fn art_key(plan: Plan, cell: (u16, u16)) -> ArtKey {
        ArtKey {
            cell,
            film: (
                plan.width.saturating_sub(4),
                plan.film_rows.max(FILM_MIN_ROWS),
            ),
            goal: (GOAL_COLS, GOAL_ROWS),
        }
    }

    pub(crate) fn card_plan(root: Rect) -> Option<Plan> {
        plan(root, TITLE_ROWS, true, 6)
    }

    pub(crate) fn card(
        root: Rect,
        dialog: &LoopLaunchDialog,
        art: Option<&Art>,
        phase: Phase,
    ) -> Option<(Card, Vec<LoopDialogHit>)> {
        let plan = card_plan(root)?;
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
        let area = Rect {
            y: area.y.max(root.y + 3.min(root.height)),
            ..area
        };
        let shade = text_shade(&composed);
        let mut card = Card::new(area, composed.buffer)?;
        card.title = title(dialog).to_string();
        card.serial = serial(dialog);
        card.entrance = Entrance::Kick;
        card.films.push(shade);
        if let Some(art) = art {
            if let Some(at) = composed.film {
                card.films.push(match phase {
                    Phase::Open => art.idle.film(at, false),
                    Phase::Launch => art.launch.film(at, true),
                });
            }
            if let Some(at) = composed.goal {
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
                        rgba[o..o + 3].copy_from_slice(&[4, 10, 18]);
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
        let slot = ticker_racer_rect(area);
        if slot.width == 0 || slot.height == 0 {
            return Vec::new();
        }
        let bob = if race.paused || race.complete {
            0.0
        } else {
            (phase * std::f32::consts::TAU * 0.9).sin() * 0.045
        };
        let picture = if race.paused || race.complete {
            TICKER_RACER_IDLE
        } else {
            TICKER_RACER_RUN
        };
        let mut knight = Layer::new(
            2,
            1,
            Placement::Cells([
                f32::from(slot.x),
                f32::from(slot.y) - 0.08 + bob,
                f32::from(slot.width),
                f32::from(slot.height) + 0.16,
            ]),
            LayerKind::Picture(picture),
        );
        knight.opacity = fade.clamp(0.0, 1.0);
        vec![knight]
    }
}

#[cfg(test)]
#[path = "../../../tests/cockpit/app/loop_card__tests.rs"]
mod tests;
