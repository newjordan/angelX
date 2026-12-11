//! The card: the window's one foreground dialog — `/setup` and the
//! approval ask. Clear glass like the showcase (a hairline round a faint
//! dim, no slab, no shadow), the squire riding its roof, and its words
//! native atlas text from a cell grid the cockpit inks.
//!
//! The cockpit hands over what the card says (`Host::set_card`) with each
//! frame; how it moves is the window's, a function of time since the card
//! came, since its page last changed and since it went: nothing the
//! cockpit has to tick. A first launch opens on a short title: the name
//! on a line that grows, the squire walking it, the line becoming the
//! card's top edge as the card unfolds under him.

use ratatui_core::{buffer::Buffer, layout::Rect};
use std::sync::Arc;

use crate::graphics::Picture;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "remote", derive(serde::Serialize, serde::Deserialize))]
pub enum Knight {
    #[default]
    Sit,
    Wave,
    Present,
    Busy,
    Oops,
    Cheer,
    Guard,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "remote", derive(serde::Serialize, serde::Deserialize))]
pub enum Entrance {
    #[default]
    Kick,
    Title,
    Pop,
}

#[derive(Clone, Debug)]
pub struct Film {
    pub sheet: Arc<Picture>,
    pub frame: (u32, u32),
    pub frames: u16,
    pub cols: u16,
    pub fps: f32,
    pub once: bool,
    pub at: Rect,
}

impl Film {
    pub fn frame_at(&self, t: f32) -> u16 {
        let frames = self.frames.max(1);
        if self.fps <= 0.0 || frames == 1 {
            return 0;
        }
        let n = (t.max(0.0) * self.fps) as u64;
        if self.once { n.min(u64::from(frames - 1)) as u16 } else { (n % u64::from(frames)) as u16 }
    }

    pub fn source(&self, n: u16) -> [f32; 4] {
        let cols = self.cols.max(1);
        let (w, h) = (self.frame.0 as f32, self.frame.1 as f32);
        [f32::from(n % cols) * w, f32::from(n / cols) * h, w, h]
    }
}

/// Reusable whisper-soft `sacred-grid.art` ambient background region on a glass card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardSacredBackdrop {
    /// Cell-relative rectangle inside the card (`0..area.width`, `0..area.height`).
    pub rect: Rect,
    pub color: [f32; 4],
    pub accent: [f32; 4],
    /// Whisper intensity (`0.0..=1.0`; `0.26..=0.34` = Whisper, `0.60` = Balanced).
    pub intensity: f32,
    /// Relative fractal scale (`~0.50` fits a card chamber cleanly).
    pub scale: f32,
    /// Normalized focal center `[u, v]` inside `rect` (`[0.5, 0.5]` = geometric center).
    pub center: [f32; 2],
    /// Bitmask clipping to Concept B stepped notches (`0` = none, `1` = top-right, `2` = bottom-left, `3` = both).
    pub notch_clip: u8,
}

/// Reusable GPU 270° Chronometer rotary sliding dial rendered inside a glass card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardDial {
    /// Cell-relative rectangle for the circular 270° arc gauge.
    pub rect: Rect,
    /// Cell-relative column bay rectangle for subtle top hairline / focus elevation.
    pub bay: Rect,
    /// Normalized progress `0.0..=1.0` along the 270° sweep.
    pub value: f32,
    pub focused: bool,
    pub gold: bool,
}

/// Reusable optical-glass material & electric light/shadow tokens for a Concept B card.
/// Inspired directly by `frost-glass.css` (directional top catchlights + colored shadow underglow).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardTheme {
    pub panel_rgb: [u8; 3],
    pub panel_alpha: f32,
    pub rim_rgb: [f32; 3],
    pub shadow_rgb: [f32; 3],
    pub shadow_strength: f32,
    pub accent_rgb: [f32; 3],
    pub wire_rgb: [f32; 3],
    pub veil_alpha: f32,
}

impl Default for CardTheme {
    fn default() -> Self {
        Self {
            panel_rgb: [7, 13, 22],
            panel_alpha: 0.948,
            rim_rgb: [0.46, 0.80, 0.94],
            shadow_rgb: [0.12, 0.34, 0.56],
            shadow_strength: 0.28,
            accent_rgb: [0.29, 0.84, 0.94],
            wire_rgb: [0.46, 0.80, 0.94],
            veil_alpha: 0.56,
        }
    }
}

impl CardTheme {
    pub fn from_legacy_panel(panel_rgb: Option<[u8; 3]>) -> Self {
        match panel_rgb {
            Some(rgb) => Self {
                panel_rgb: rgb,
                panel_alpha: 0.962,
                veil_alpha: 0.62,
                shadow_strength: 0.24,
                ..Self::default()
            },
            None => Self::default(),
        }
    }
}

/// Reusable modern optical-glass filled button rendered inside a glass card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardButton {
    /// Cell-relative rectangle for the button body.
    pub rect: Rect,
    pub primary: bool,
    pub focused: bool,
    pub gold: bool,
    pub danger: bool,
}

#[derive(Clone, Debug)]
pub struct Card {
    pub area: Rect,
    pub buffer: Buffer,
    pub title: String,
    pub serial: u64,
    pub cursor: Option<u16>,
    pub cursor_cols: Option<(u16, u16)>,
    pub films: Vec<Film>,
    pub field: Option<u16>,
    pub knight: Knight,
    pub busy: bool,
    pub entrance: Entrance,
    pub sacred_backdrop: Option<CardSacredBackdrop>,
    pub objective_strip: Option<Rect>,
    pub dials: Vec<CardDial>,
    pub buttons: Vec<CardButton>,
    pub panel_rgb: Option<[u8; 3]>,
    pub theme: Option<CardTheme>,
    /// Optional translucent centered background emblem (e.g. Jordan's Frostmark on `/settings`)
    /// drawn strictly behind text & controls inside the Concept B stepped-notch housing.
    pub watermark: Option<Arc<Picture>>,
    pub watermark_opacity: f32,
    /// Live Orrery `Core`, `READ`, and `VERIFY` anchors in terminal cell coordinates `(col, row)`.
    pub core_anchor: Option<[f32; 2]>,
    pub read_anchor: Option<[f32; 2]>,
    pub verify_anchor: Option<[f32; 2]>,
    /// Live vertical cockpit divider column (cell X) so Concept B's top-right 3-wire spine
    /// tap welds directly into the cockpit spine running up to the top glass bar.
    pub divider_col: Option<f32>,
    /// Live Fantasia vertical gutter cell rect so Concept B's bottom-right live bus branches
    /// cleanly off the lower part of the Fantasia line rather than exiting directly from `Core`.
    pub fantasia_gutter: Option<Rect>,
    /// Live chat composer cell rect so tall Concept B consoles (like `/loop`) can raise above
    /// the chat box and anchor their bottom circuit border directly onto the composer's top rail.
    pub composer_rect: Option<Rect>,
    /// Monotonic reactive signal pulse counter incremented whenever a setting, dial, or option
    /// changes inside this card — sends a crisp photonic comet down the active dock line toward Core.
    pub pulse_seq: u64,
}

pub const TITLE_ROWS: u16 = 4;

impl Card {
    pub fn new(area: Rect, buffer: Buffer) -> Option<Self> {
        (area.width > 0
            && area.height > TITLE_ROWS
            && area.width <= 160
            && area.height <= 64
            && buffer.area == Rect::new(0, 0, area.width, area.height))
        .then_some(Self {
            area,
            buffer,
            title: String::new(),
            serial: 0,
            cursor: None,
            cursor_cols: None,
            films: Vec::new(),
            field: None,
            knight: Knight::Sit,
            busy: false,
            entrance: Entrance::Kick,
            sacred_backdrop: None,
            objective_strip: None,
            dials: Vec::new(),
            buttons: Vec::new(),
            panel_rgb: None,
            theme: None,
            watermark: None,
            watermark_opacity: 0.0,
            core_anchor: None,
            read_anchor: None,
            verify_anchor: None,
            divider_col: None,
            fantasia_gutter: None,
            composer_rect: None,
            pulse_seq: 0,
        })
    }

    pub fn hit(&self, col: u16, row: u16) -> Option<(u16, u16)> {
        let inside = col >= self.area.x
            && col < self.area.right()
            && row >= self.area.y
            && row < self.area.bottom();
        inside.then_some((col, row))
    }
}

pub(crate) const NAME_IN: (f32, f32) = (0.10, 0.75);
pub(crate) const LINE_GROW: (f32, f32) = (0.30, 1.05);
pub(crate) const WALK: (f32, f32) = (0.70, 1.75);
pub(crate) const NAME_OUT: (f32, f32) = (1.85, 2.25);
pub(crate) const UNFOLD: (f32, f32) = (2.00, 2.55);
pub(crate) const POP: f32 = 0.36;
pub(crate) const POP_CLOSE: f32 = 0.22;
pub(crate) const PULSE: f32 = 0.52;
pub(crate) const CLOSE: f32 = 0.32;
pub(crate) const ROW_DELAY: f32 = 0.022;
pub(crate) const ROW_IN: f32 = 0.30;
pub(crate) const ROW_RISE: f32 = 0.45;
pub(crate) const POP_ROW_DELAY: f32 = 0.0045;
pub(crate) const POP_ROW_MAX_DELAY: f32 = 0.068;
pub(crate) const POP_ROW_IN: f32 = 0.15;
pub(crate) const POP_ROW_RISE: f32 = 0.16;
pub(crate) const RESIZE: f32 = 0.26;

pub(crate) fn span(t: f32, (from, to): (f32, f32)) -> f32 {
    ((t - from) / (to - from).max(1e-6)).clamp(0.0, 1.0)
}

pub(crate) fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

pub(crate) fn ease_out_quint(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv * inv * inv
}

pub(crate) fn ease_in_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t
}

pub(crate) fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

pub(crate) fn ease_out_back(t: f32) -> f32 {
    let (c1, t) = (1.2, t.clamp(0.0, 1.0) - 1.0);
    1.0 + (c1 + 1.0) * t.powi(3) + c1 * t.powi(2)
}

pub(crate) fn words_from(entrance: Entrance) -> f32 {
    match entrance {
        Entrance::Kick => crate::squire::IMPACT + 0.08,
        Entrance::Title => UNFOLD.0 + 0.22,
        Entrance::Pop => 0.09,
    }
}

pub(crate) fn entrance_end(entrance: Entrance) -> f32 {
    match entrance {
        Entrance::Kick => crate::squire::INTRO_END,
        Entrance::Title => UNFOLD.1 + 0.1,
        Entrance::Pop => POP,
    }
}

pub(crate) fn close_duration(entrance: Entrance) -> f32 {
    match entrance {
        Entrance::Pop => POP_CLOSE,
        Entrance::Kick | Entrance::Title => CLOSE,
    }
}

pub(crate) fn row_in(t: f32, row: u16) -> f32 {
    ease_out(span(t - ROW_DELAY * f32::from(row), (0.0, ROW_IN)))
}

pub(crate) fn pop_row_in(t: f32, row: u16) -> f32 {
    let delay = (POP_ROW_DELAY * f32::from(row)).min(POP_ROW_MAX_DELAY);
    ease_out_quint(span(t - delay, (0.0, POP_ROW_IN)))
}

pub(crate) fn pop_rows_end(max_row: u16) -> f32 {
    (POP_ROW_DELAY * f32::from(max_row)).min(POP_ROW_MAX_DELAY) + POP_ROW_IN
}

pub(crate) fn glide(at: f32, speed: f32, target: f32, dt: f32) -> (f32, f32) {
    const OMEGA: f32 = 26.0;
    let dt = dt.clamp(0.0, 0.05);
    let mut at = at;
    let mut speed = speed;
    let steps = (dt / (1.0 / 240.0)).ceil().max(1.0) as u32;
    let h = dt / steps as f32;
    for _ in 0..steps {
        let force = -OMEGA * OMEGA * (at - target) - 2.0 * OMEGA * speed;
        speed += force * h;
        at += speed * h;
    }
    if (at - target).abs() < 0.05 && speed.abs() < 0.5 {
        (target, 0.0)
    } else {
        (at, speed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_is_bounded_and_hits_its_own_cells() {
        let area = Rect::new(10, 5, 80, 20);
        let card = Card::new(area, Buffer::empty(Rect::new(0, 0, 80, 20))).unwrap();
        assert_eq!(card.hit(10, 5), Some((10, 5)));
        assert_eq!(card.hit(89, 24), Some((89, 24)));
        assert_eq!(card.hit(90, 10), None);
        assert_eq!(card.hit(9, 10), None);
        assert!(Card::new(area, Buffer::empty(Rect::new(0, 0, 79, 20))).is_none());
        assert!(Card::new(Rect::new(0, 0, 161, 20), Buffer::empty(Rect::new(0, 0, 161, 20))).is_none());
        assert!(Card::new(Rect::new(0, 0, 40, TITLE_ROWS), Buffer::empty(Rect::new(0, 0, 40, TITLE_ROWS))).is_none());
    }

    #[test]
    fn a_film_loops_or_holds_and_finds_its_frames_in_the_sheet() {
        let sheet = Arc::new(Picture { id: 1, width: 40, height: 20, rgba: vec![0; 40 * 20 * 4], cols: 0, rows: 0 });
        let mut film = Film { sheet, frame: (10, 10), frames: 6, cols: 4, fps: 10.0, once: false, at: Rect::new(0, 0, 4, 2) };
        assert_eq!(film.frame_at(0.0), 0);
        assert_eq!(film.frame_at(0.55), 5);
        assert_eq!(film.frame_at(0.65), 0, "a loop comes round");
        assert_eq!(film.source(5), [10.0, 10.0, 10.0, 10.0], "the second of the second row");
        film.once = true;
        assert_eq!(film.frame_at(9.0), 5, "once holds the last frame");
        film.fps = 0.0;
        assert_eq!(film.frame_at(9.0), 0, "a still holds its first");
    }

    #[test]
    fn rows_arrive_in_order_and_all_arrive() {
        assert_eq!(row_in(0.0, 0), 0.0);
        assert!(row_in(0.1, 0) > row_in(0.1, 3));
        assert_eq!(row_in(ROW_IN + ROW_DELAY * 30.0, 30), 1.0);
    }

    #[test]
    fn the_pill_settles_on_its_row_at_any_display_rate() {
        for dt in [1.0 / 30.0, 1.0 / 60.0, 1.0 / 144.0] {
            let (mut at, mut speed) = (0.0, 0.0);
            let mut overshoot: f32 = 0.0;
            for _ in 0..(1.0 / dt) as u32 {
                (at, speed) = glide(at, speed, 100.0, dt);
                overshoot = overshoot.max(at - 100.0);
            }
            assert_eq!((at, speed), (100.0, 0.0), "dt {dt}");
            assert!(overshoot < 0.5, "critically damped: no swing past the row");
        }
        let (at, _) = glide(0.0, 0.0, 100.0, 5.0);
        assert!(at.is_finite() && at <= 100.0);
    }

    #[test]
    fn the_title_unfolds_the_card_after_the_walk() {
        assert!(WALK.1 <= UNFOLD.0 + 0.01 && NAME_IN.1 < NAME_OUT.0);
        assert!(words_from(Entrance::Title) > UNFOLD.0);
        assert!(words_from(Entrance::Pop) < words_from(Entrance::Kick));
        for e in [Entrance::Kick, Entrance::Title, Entrance::Pop] {
            assert!(entrance_end(e) >= words_from(e) - 0.1);
        }
    }

    #[test]
    fn pop_easing_and_rows_settle_cleanly_within_pop_window() {
        assert_eq!(ease_out_quint(0.0), 0.0);
        assert_eq!(ease_out_quint(1.0), 1.0);
        assert!(ease_out_quint(0.5) > ease_out(0.5), "quintic ease-out lands faster and smoother");
        assert_eq!(pop_row_in(0.0, 0), 0.0);
        assert_eq!(pop_row_in(pop_rows_end(24), 24), 1.0);
        assert!(words_from(Entrance::Pop) + pop_rows_end(24) <= POP);
        assert_eq!(close_duration(Entrance::Pop), POP_CLOSE);
        assert_eq!(close_duration(Entrance::Kick), CLOSE);
    }
}
