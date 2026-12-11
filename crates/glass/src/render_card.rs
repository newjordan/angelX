use crate::card::{self, Card, CardTheme, Entrance, Film, Knight, TITLE_ROWS};
use crate::layer::{LayerKind, Placement};
use crate::squire;

const CARD_FRAME: u32 = crate::layer::LAYER_PICTURES + 0xC0;
const CARD_TITLES: [u32; 2] = [crate::layer::LAYER_PICTURES + 0xC1, crate::layer::LAYER_PICTURES + 0xC2];
const CARD_NAME: u32 = crate::layer::LAYER_PICTURES + 0xC3;
pub(crate) const CARD_SQUIRE: u32 = crate::layer::LAYER_PICTURES + 0xC4;

const CARD_PANEL: [u8; 3] = [7, 13, 22];
const CARD_GLASS: f32 = 0.96;
const CARD_EDGE: f32 = 0.38;
const CARD_EDGE_RGB: [f32; 3] = [108.0, 188.0, 220.0];
const CARD_TOP_SPEC_RGB: [f32; 3] = [174.0, 232.0, 250.0];
const CARD_INK: [u8; 3] = [224, 238, 248];
const CARD_MIDDLE: u32 = 4;
const LEAVE: f32 = 0.12;
const FILM_IN: f32 = 0.35;

struct CardPulse {
    started_at: Instant,
    /// Frozen wire geometry & color captured on the pulse's launch frame so rapidly
    /// clicking another button never cancels or teleports an in-flight comet!
    route: Vec<[f32; 2]>,
    rgb: [f32; 3],
    junction: Option<[f32; 2]>,
}

pub(crate) struct CardShow {
    card: Arc<Card>,
    came: Instant,
    changed: Instant,
    page_at: Instant,
    last: Option<(Arc<Card>, Instant)>,
    went: Option<Instant>,
    pill: Option<[(f32, f32); 3]>,
    films: Vec<(u32, Instant)>,
    stepped: Instant,
    place: ([f32; 4], [f32; 4], Instant),
    titles: Vec<(u32, (u32, u32), Instant)>,
    title: String,
    knight: (Knight, Instant),
    pulse_seq: u64,
    pulses: Vec<CardPulse>,
}

#[derive(Default)]
pub(crate) struct CardArt {
    scale: f32,
    panel_rgb: [u8; 3],
    frame: Option<graphics::Picture>,
    squire: Option<graphics::Picture>,
    name: Option<graphics::Picture>,
    titles: [Option<graphics::Picture>; 2],
    pager: Option<(u32, crate::page::Pager)>,
    name_pager: Option<(u32, crate::page::Pager)>,
    films: Vec<Arc<graphics::Picture>>,
    watermark: Option<Arc<graphics::Picture>>,
}

impl Renderer {
    pub(crate) fn set_card_squire_clip(
        &mut self,
        resource: Option<&(
            crate::ShowcaseClipIdentity,
            std::sync::Arc<crate::ShowcaseSquireClip>,
        )>,
    ) {
        let identity = resource.map(|(identity, _)| identity);
        if self.card_squire_identity.as_ref() == identity {
            return;
        }
        self.card_squire_identity = identity.cloned();
        self.card_squire_clip = resource.map(|(_, clip)| std::sync::Arc::clone(clip));
        self.card_art.squire = resource.map(|(_, clip)| card_squire_picture(clip));
        if let Some(picture) = self.card_art.squire.clone() {
            self.apply(vec![picture]);
        } else {
            self.core.free_picture(CARD_SQUIRE);
        }
    }

    fn card_update(&mut self, incoming: Option<&Arc<Card>>, now: Instant) {
        match (incoming, self.card_show.as_mut()) {
            (Some(card), Some(show)) => {
                let was_closing = show.went.is_some();
                show.went = None;
                if Arc::ptr_eq(card, &show.card) {
                    return;
                }
                if was_closing {
                    self.card_show = Some(CardShow {
                        card: Arc::clone(card),
                        came: now,
                        changed: now,
                        page_at: now,
                        last: None,
                        went: None,
                        pill: None,
                        films: Vec::new(),
                        stepped: now,
                        place: (cells(card.area), cells(card.area), now),
                        titles: Vec::new(),
                        title: String::new(),
                        knight: (card.knight, now),
                        pulse_seq: card.pulse_seq,
                        pulses: Vec::new(),
                    });
                    return;
                }
                if card.pulse_seq != show.pulse_seq && card.pulse_seq != 0 {
                    show.pulse_seq = card.pulse_seq;
                    show.pulses.retain(|p| now.saturating_duration_since(p.started_at).as_secs_f32() < card::PULSE);
                    if show.pulses.len() >= 8 {
                        show.pulses.remove(0);
                    }
                    show.pulses.push(CardPulse {
                        started_at: now,
                        route: Vec::new(),
                        rgb: [0.0; 3],
                        junction: None,
                    });
                }
                let t = now.saturating_duration_since(show.came).as_secs_f32();
                if card.serial != show.card.serial {
                    if show.card.entrance == Entrance::Title && t < card::entrance_end(Entrance::Title) {
                        show.came = now.checked_sub(std::time::Duration::from_secs_f32(card::entrance_end(Entrance::Title))).unwrap_or(show.came);
                    }
                    show.last = Some((Arc::clone(&show.card), now));
                    show.changed = now;
                    show.page_at = now + std::time::Duration::from_secs_f32(LEAVE * 0.6);
                }
                let to = cells(card.area);
                if to != show.place.1 {
                    show.place = (card_place(show, now), to, now);
                }
                if card.knight != show.knight.0 {
                    show.knight = (card.knight, now);
                }
                show.card = Arc::clone(card);
            }
            (Some(card), _) => {
                self.card_show = Some(CardShow {
                    card: Arc::clone(card),
                    came: now,
                    changed: now,
                    page_at: now,
                    last: None,
                    went: None,
                    pill: None,
                    films: Vec::new(),
                    stepped: now,
                    place: (cells(card.area), cells(card.area), now),
                    titles: Vec::new(),
                    title: String::new(),
                    knight: (card.knight, now),
                    pulse_seq: card.pulse_seq,
                    pulses: Vec::new(),
                });
            }
            (None, Some(show)) => {
                let went = *show.went.get_or_insert(now);
                if now.saturating_duration_since(went).as_secs_f32() >= card::close_duration(show.card.entrance) {
                    self.card_show = None;
                }
            }
            (None, None) => {}
        }
    }

    fn card_wait_for_window(&mut self, now: Instant) {
        let assembling = self.transition.is_some_and(|t| !t.finished(now));
        if let Some(show) = self.card_show.as_mut()
            && assembling
            && show.went.is_none()
            && now.saturating_duration_since(show.came).as_secs_f32() < 0.1
        {
            show.came = now;
            show.page_at = now;
            show.changed = now;
        }
    }

    pub(crate) fn card_animating(&self) -> bool {
        let Some(show) = self.card_show.as_ref() else {
            return false;
        };
        if show.went.is_some() || show.card.busy {
            return true;
        }
        let now = Instant::now();
        let t = now.saturating_duration_since(show.came).as_secs_f32();
        if t < card::entrance_end(show.card.entrance) + 0.02 {
            return true;
        }
        if show.card.entrance != Entrance::Pop && t < 0.37 {
            return true;
        }
        if now.saturating_duration_since(show.place.2).as_secs_f32() < card::RESIZE + 0.02 {
            return true;
        }
        if show
            .pulses
            .iter()
            .any(|p| now.saturating_duration_since(p.started_at).as_secs_f32() < card::PULSE + 0.02)
        {
            return true;
        }
        if let Some((_, at)) = show.last.as_ref()
            && now.saturating_duration_since(*at).as_secs_f32() < LEAVE + 0.02
        {
            return true;
        }
        let words_t = signed(now, words_start(show));
        let max_row = show.card.area.height.saturating_sub(TITLE_ROWS + 1);
        let rows_end = if show.card.entrance == Entrance::Pop {
            card::pop_rows_end(max_row)
        } else {
            card::ROW_IN + card::ROW_DELAY * f32::from(max_row)
        };
        if words_t < rows_end + 0.02 {
            return true;
        }
        let title_dur = if show.card.entrance == Entrance::Pop { 0.22 } else { 0.34 };
        for (i, (_, _, since)) in show.titles.iter().enumerate() {
            let leaving = i > 0 || show.title.trim().is_empty();
            if leaving {
                if now.saturating_duration_since(show.changed).as_secs_f32() < LEAVE + 0.02 {
                    return true;
                }
            } else if signed(now, *since) < title_dur + 0.02 {
                return true;
            }
        }
        if let Some(pill) = show.pill {
            if pill.iter().any(|&(_, speed)| speed.abs() > 0.01) {
                return true;
            }
            if show.card.buttons.is_empty()
                && let Some(row) = show.card.cursor.filter(|r| *r < show.card.area.height)
            {
                let target_y = f32::from(row) * self.fonts.cell.height as f32;
                if (pill[0].0 - target_y).abs() >= 0.05 {
                    return true;
                }
            }
        }
        for film in &show.card.films {
            let elapsed = show
                .films
                .iter()
                .find(|(id, _)| *id == film.sheet.id)
                .map_or(0.0, |(_, at)| now.saturating_duration_since(*at).as_secs_f32());
            if !film.once && elapsed < FILM_IN + 0.02 {
                return true;
            }
            if film.frames > 1 && film.fps > 0.0 {
                if !film.once {
                    return true;
                }
                let dur = f32::from(film.frames - 1) / film.fps;
                if elapsed < dur + 0.02 {
                    return true;
                }
            }
        }
        if show
            .pulses
            .iter()
            .any(|p| now.saturating_duration_since(p.started_at).as_secs_f32() < card::PULSE + 0.02)
        {
            return true;
        }
        if self.card_squire_identity.is_some() && card_squire_enabled() {
            return true;
        }
        false
    }

    fn card_art(&mut self) {
        let Some(show) = self.card_show.as_mut() else {
            return;
        };
        let s = self.scale.max(0.5);
        let panel = show
            .card
            .theme
            .map(|ct| ct.panel_rgb)
            .or(show.card.panel_rgb)
            .unwrap_or(CARD_PANEL);
        let art = &mut self.card_art;
        if (art.scale - s).abs() > 0.001 || art.frame.is_none() || art.panel_rgb != panel {
            let scale_changed = (art.scale - s).abs() > 0.001;
            art.scale = s;
            art.panel_rgb = panel;
            let frame = card_frame_picture(s, panel);
            art.frame = Some(frame.clone());
            self.core.upload(frame);
            if scale_changed {
                art.name = None;
                show.titles.clear();
                show.title.clear();
            }
        }
        let cell_h = self.fonts.cell.height as f32;
        if show.card.title != show.title {
            show.title = show.card.title.clone();
            let height = (cell_h * 1.7).round().max(8.0) as u32;
            if art.pager.as_ref().is_none_or(|(h, _)| *h != height) {
                art.pager = crate::page::Pager::load(&self.font_family, height).map(|p| (height, p));
            }
            let id = match show.titles.first() {
                Some((id, ..)) if *id == CARD_TITLES[0] => CARD_TITLES[1],
                _ => CARD_TITLES[0],
            };
            let words: String = show.title.chars().filter(|c| !c.is_control()).take(80).collect();
            let picture = art.pager.as_mut().and_then(|(_, pager)| {
                if words.trim().is_empty() {
                    return None;
                }
                let (width, height, rgba) = pager.render(&[words.as_str()], crate::page::PLAIN, CARD_INK, [0, 0, 0, 0])?;
                Some(graphics::Picture { id, width, height, rgba, cols: 0, rows: 0 })
            });
            let since = words_start(show);
            show.titles.retain(|(held, ..)| *held != id);
            if let Some(picture) = picture {
                show.titles.insert(0, (id, (picture.width, picture.height), since));
                art.titles[usize::from(id == CARD_TITLES[1])] = Some(picture.clone());
                self.core.upload(picture);
            }
            show.titles.truncate(2);
        }
        if show.card.entrance == Entrance::Title && art.name.is_none() {
            let height = (cell_h * 2.6).round().max(12.0) as u32;
            if art.name_pager.as_ref().is_none_or(|(h, _)| *h != height) {
                art.name_pager = crate::page::Pager::load(&self.font_family, height).map(|p| (height, p));
            }
            art.name = art.name_pager.as_mut().and_then(|(_, pager)| {
                let (width, height, rgba) = pager.render(&["angelX"], crate::page::PLAIN, CARD_INK, [0, 0, 0, 0])?;
                Some(graphics::Picture { id: CARD_NAME, width, height, rgba, cols: 0, rows: 0 })
            });
            if let Some(name) = art.name.clone() {
                self.core.upload(name);
            }
        }
        for film in &show.card.films {
            let id = film.sheet.id;
            let held = art.films.iter().position(|p| p.id == id);
            let fresh = held.is_none_or(|i| !Arc::ptr_eq(&art.films[i], &film.sheet));
            if fresh || self.core.use_picture(id).is_none() {
                self.core.upload((*film.sheet).clone());
                match held {
                    Some(i) => art.films[i] = Arc::clone(&film.sheet),
                    None => art.films.push(Arc::clone(&film.sheet)),
                }
            }
        }
        art.films.retain(|p| show.card.films.iter().any(|f| f.sheet.id == p.id) || show.last.as_ref().is_some_and(|(l, _)| l.films.iter().any(|f| f.sheet.id == p.id)));
        if let Some(wm) = show.card.watermark.as_ref() {
            let fresh = art.watermark.as_ref().is_none_or(|p| !Arc::ptr_eq(p, wm));
            if fresh || self.core.use_picture(wm.id).is_none() {
                self.core.upload((**wm).clone());
                art.watermark = Some(Arc::clone(wm));
            }
        } else {
            art.watermark = None;
        }
        let art = &self.card_art;
        let kept: Vec<graphics::Picture> = [art.frame.as_ref(), art.squire.as_ref(), art.name.as_ref(), art.titles[0].as_ref(), art.titles[1].as_ref()]
            .into_iter()
            .flatten()
            .filter(|p| self.core.use_picture(p.id).is_none())
            .cloned()
            .collect();
        for picture in kept {
            self.core.upload(picture);
        }
    }

    fn card_parts(&mut self, origin: (f32, f32), time: f64) -> Vec<(Draw, Vec<Instance>)> {
        let now = Instant::now();
        self.card_art();
        let Some(mut show) = self.card_show.take() else {
            return Vec::new();
        };
        let parts = self.card_draw(&mut show, origin, time, now);
        self.card_show = Some(show);
        parts
    }

    fn card_draw(&mut self, show: &mut CardShow, origin: (f32, f32), time: f64, now: Instant) -> Vec<(Draw, Vec<Instance>)> {
        let (cw, ch) = (self.fonts.cell.width as f32, self.fonts.cell.height as f32);
        let s = self.scale.max(0.5);
        let window = (self.config.width as f32, self.config.height as f32);
        let card = Arc::clone(&show.card);
        let t = now.saturating_duration_since(show.came).as_secs_f32();
        let gone = show.went.map(|w| now.saturating_duration_since(w).as_secs_f32());
        let at = card_place(show, now);
        let rect = [origin.0 + at[0] * cw, origin.1 + at[1] * ch, at[2] * cw, at[3] * ch];
        let entrance = card.entrance;
        let is_pop = entrance == Entrance::Pop;
        let choreo = PopChoreo::evaluate(entrance, gone, t, s, rect);
        let scale = choreo.scale;
        let k = choreo.frame_alpha;
        let unfold = choreo.unfold;
        let dx = choreo.dx;
        let dy_px = choreo.dy_px;
        let pivot = choreo.pivot;
        let placed = {
            let [x, y, w, h] = rect;
            let uh = (h * unfold).max(0.0);
            let uy = if is_pop { y + (h - uh) * 0.5 } else { y };
            [
                pivot[0] + (x - pivot[0]) * scale + dx,
                pivot[1] + (uy - pivot[1]) * scale + dy_px,
                w * scale,
                uh * scale,
            ]
        };
        let content_rect = [rect[0], rect[1] + dy_px, rect[2], rect[3]];
        let veil = choreo.veil;
        let mut parts: Vec<(Draw, Vec<Instance>)> = Vec::new();
        let deep = if entrance == Entrance::Title && gone.is_none() {
            0.42 * card::ease_out(t / 0.5) * (1.0 - card::ease_in_out(card::span(t, card::UNFOLD)))
        } else {
            0.0
        };
        let ct = card
            .theme
            .unwrap_or_else(|| CardTheme::from_legacy_panel(card.panel_rgb));
        let veil_strength = ct.veil_alpha;
        let panel = ct.panel_rgb;
        let card_shadow = [ct.shadow_rgb[0], ct.shadow_rgb[1], ct.shadow_rgb[2], ct.shadow_strength];
        // Exact match to `orrery.rs`'s top beveled glass bar bottom (`header_bottom`)
        // so both the modal backdrop scrim and the top-right 3-wire spine bus dock
        // pixel-flush against the header bevel with ZERO overshoot!
        let header_bottom_px = (origin.1 + ch + origin.1.clamp(10.0, 22.0))
            .min(origin.1 + ch * 1.90)
            .clamp(ch + 10.0, window.1 * 0.14)
            .round();
        let scrim_y = if placed[1] > header_bottom_px + 8.0 { header_bottom_px } else { 0.0 };
        let mut under = vec![Instance::solid(
            0.0,
            scrim_y,
            window.0,
            (window.1 - scrim_y).max(0.0),
            [0.0, 0.0, 0.0, veil_strength * veil + deep],
        )];

        let mut layers: Vec<Layer> = Vec::new();
        let line_y = rect[1];
        if entrance == Entrance::Title && gone.is_none() && t < card::UNFOLD.1 {
            let grow = card::ease_out(card::span(t, card::LINE_GROW));
            let fade = 1.0 - card::span(t, (card::UNFOLD.0, card::UNFOLD.0 + 0.2));
            let half = rect[2] / 2.0 * grow;
            let mid = rect[0] + rect[2] / 2.0;
            under.push(Instance::solid(mid - half, line_y.round(), half * 2.0, s.round().max(1.0), [0.3 * fade, 0.3 * fade, 0.3 * fade, 0.3 * fade]));
            if let Some(name) = self.card_art.name.as_ref() {
                let (nw, nh) = (name.width as f32, name.height as f32);
                let into = card::ease_out(card::span(t, card::NAME_IN));
                let out = card::ease_in_out(card::span(t, card::NAME_OUT));
                let rise = (1.0 - into) * 10.0 * s + out * 18.0 * s;
                let gap = squire::size(squire::pixel(s))[1] + 22.0 * s;
                let mut layer = Layer::new(0, 0, Placement::Pixels([(mid - nw / 2.0).round(), (line_y - gap - nh - rise).round(), nw, nh]), LayerKind::Picture(CARD_NAME));
                layer.opacity = into * (1.0 - out);
                layers.push(layer);
            }
        }
        parts.push((Draw::Atlas, under));

        let pad_x = (14.0 * s).round().max(11.0);
        let pad_y = (11.0 * s).round().max(9.0);
        let notch_px = (13.0 * s).round().clamp(9.0, 18.0);
        let outer = [
            placed[0] - pad_x,
            placed[1] - pad_y * unfold.clamp(0.18, 1.0),
            placed[2] + 2.0 * pad_x,
            placed[3] + 2.0 * pad_y * unfold.clamp(0.18, 1.0),
        ];
        // Sleek expanding / compressing thin-borderline twin specular seams during Pop transitions:
        // on open, a razor-thin centerline optical slit splits vertically outward into the chamber;
        // on close, the chamber compresses smoothly back into twin converging seams that contract
        // cleanly into a single vanishing hairline spark along `center_y`.
        if is_pop && unfold < 0.96 && (k > 0.004 || choreo.ext_alpha > 0.04 || gone.is_some()) {
            let close_fade = gone.map_or(1.0, |g| {
                (1.0 - card::ease_in_cubic(card::span(g, (0.15, card::POP_CLOSE)))).clamp(0.0, 1.0)
            });
            let seam_a = ((1.0 - unfold) * 1.38).clamp(0.0, 1.0)
                * if gone.is_some() { close_fade } else { choreo.ext_alpha.max(k) };
            if seam_a > 0.01 {
                let width_env = if let Some(g) = gone {
                    1.0 - 0.88 * card::ease_in_cubic(card::span(g, (0.13, card::POP_CLOSE)))
                } else {
                    0.26 + 0.74 * card::ease_out(unfold * 2.4)
                };
                let seam_w = (outer[2] * width_env).max(10.0);
                let sx = (outer[0] + (outer[2] - seam_w) * 0.5).round();
                let top_y = outer[1].round();
                let bot_y = (outer[1] + outer[3]).round();
                for sy in [top_y, bot_y] {
                    let mut seam = Layer::new(
                        layers.len() as u64,
                        0,
                        Placement::Pixels([sx, sy - 1.0, seam_w, 2.0]),
                        LayerKind::GlassTrace {
                            color: [ct.accent_rgb[0], ct.accent_rgb[1], ct.accent_rgb[2], 0.94],
                            width: [1.35, 1.35],
                            ramp: [0.20, 0.20],
                            glow: 2.35,
                            pulse: -1.0,
                        },
                    );
                    seam.opacity = seam_a;
                    seam.additive = true;
                    layers.push(seam);
                }
            }
        }
        if placed[3] > 1.0 && k > 0.002 {
            let panel_f = [
                f32::from(panel[0]) / 255.0,
                f32::from(panel[1]) / 255.0,
                f32::from(panel[2]) / 255.0,
                ct.panel_alpha,
            ];
            let border_f = [ct.rim_rgb[0], ct.rim_rgb[1], ct.rim_rgb[2], 0.94];
            let mut housing = Layer::new(
                layers.len() as u64,
                0,
                Placement::Pixels(outer),
                LayerKind::NotchedFrame {
                    color: panel_f,
                    border: border_f,
                    shadow: card_shadow,
                    notch_px: notch_px * unfold.clamp(0.0, 1.0),
                    style: 0, // Concept B: CNC-filleted 45° stepped-notch Motherboard Dock + corner via sockets
                },
            );
            housing.opacity = k;
            layers.push(housing);
        }
        let words_t = signed(now, words_start(show));
        let visible = if is_pop {
            content_rect[1] + content_rect[3] + pad_y
        } else {
            placed[1] + placed[3]
        };
        let row_arrival = |row: u16| -> f32 {
            if is_pop {
                card::pop_row_in(words_t, row)
            } else {
                card::row_in(words_t, row)
            }
        };

        // Reusable whisper-soft `sacred-grid.art` 2x fractal 6x-ring hexagonal backdrop
        // clipped pixel-exact inside Concept B's stepped-notch glass perimeter.
        if let Some(sb) = card.sacred_backdrop
            && sb.rect.width > 0
            && sb.rect.height > 0
            && choreo.sacred_alpha > 0.005
        {
            let full_card = sb.rect.x == 0
                && sb.rect.y == 0
                && sb.rect.width == card.area.width
                && sb.rect.height == card.area.height;
            let (sx, sy, sw, sh) = if full_card {
                (outer[0], outer[1], outer[2], outer[3])
            } else {
                let x0 = (content_rect[0] + f32::from(sb.rect.x) * cw).min(outer[0] + 1.0);
                let y0 = content_rect[1] + f32::from(sb.rect.y) * ch;
                let w0 = outer[2];
                let h0 = (outer[1] + outer[3] - y0).max(0.0);
                (x0, y0, w0, h0)
            };
            if sw > 4.0 && sh > 4.0 {
                let mut layer = Layer::new(
                    layers.len() as u64,
                    0,
                    Placement::Pixels([sx, sy, sw, sh]),
                    LayerKind::SacredLattice {
                        color: sb.color,
                        accent: sb.accent,
                        phase: time as f32,
                        intensity: sb.intensity,
                        scale: sb.scale,
                        center: sb.center,
                        notch_clip: sb.notch_clip,
                    },
                );
                layer.opacity = choreo.sacred_alpha;
                layers.push(layer);
            }
        }

        // Optional translucent background watermark emblem (e.g. Jordan's Frostmark on `/settings`),
        // framed cleanly inside the middle optical chamber below the title rail and above the footer.
        if let Some(wm) = card.watermark.as_ref()
            && card.watermark_opacity > 0.004
            && choreo.sacred_alpha > 0.005
            && wm.width > 0
            && wm.height > 0
        {
            let avail_w = (outer[2] - 56.0 * s).max(24.0);
            let top_guard = (TITLE_ROWS as f32 * ch + 18.0 * s).min(outer[3] * 0.24);
            let bot_guard = (36.0 * s).min(outer[3] * 0.16);
            let avail_h = (outer[3] - top_guard - bot_guard).max(24.0);
            let aspect = wm.width as f32 / wm.height as f32;
            let mut draw_h = avail_h * 0.86;
            let mut draw_w = draw_h * aspect;
            if draw_w > avail_w * 0.72 {
                draw_w = avail_w * 0.72;
                draw_h = draw_w / aspect;
            }
            if draw_w > 12.0 && draw_h > 12.0 {
                let wx = outer[0] + (outer[2] - draw_w) * 0.5;
                let wy = outer[1] + top_guard + (avail_h - draw_h) * 0.48;
                let mut wm_layer = Layer::new(
                    layers.len() as u64,
                    0,
                    Placement::Pixels([wx.round(), wy.round(), draw_w.round(), draw_h.round()]),
                    LayerKind::PicturePart(wm.id, [0.0, 0.0, wm.width as f32, wm.height as f32]),
                );
                wm_layer.opacity = (choreo.sacred_alpha * card.watermark_opacity).clamp(0.0, 1.0);
                layers.push(wm_layer);
            }
        }

        show.films.retain(|(id, _)| card.films.iter().any(|f| f.sheet.id == *id));
        for film in &card.films {
            let since = match show.films.iter().find(|(id, _)| *id == film.sheet.id) {
                Some((_, at)) => *at,
                None => {
                    show.films.push((film.sheet.id, now));
                    now
                }
            };
            let p = row_arrival(film.at.y.saturating_sub(TITLE_ROWS));
            if let Some(layer) = film_layer(
                film,
                layers.len() as u64,
                content_rect,
                (cw, ch),
                p,
                choreo.ctrl_alpha,
                visible,
                now.saturating_duration_since(since).as_secs_f32(),
            ) {
                layers.push(layer);
            }
        }

        // GPU SDF 270° Chronometer rotary sliding dials rendered crisply beneath centered readout glyphs.
        for dial in &card.dials {
            let dx = content_rect[0] + f32::from(dial.rect.x) * cw;
            let dy = content_rect[1] + f32::from(dial.rect.y) * ch;
            let dw = f32::from(dial.rect.width) * cw;
            let dh = f32::from(dial.rect.height) * ch;
            if dy + dh <= visible + 2.0 && dw > 8.0 && dh > 8.0 && choreo.ctrl_alpha > 0.005 {
                let p = row_arrival(dial.rect.y.saturating_sub(TITLE_ROWS));
                let a = p * choreo.ctrl_alpha;
                if a > 0.005 {
                    let (col, acc) = if dial.gold {
                        ([0.92, 0.74, 0.42, a], [1.0, 0.88, 0.62, 1.0])
                    } else {
                        (
                            [ct.accent_rgb[0], ct.accent_rgb[1], ct.accent_rgb[2], a],
                            [
                                (ct.accent_rgb[0] * 0.5 + 0.5).min(1.0),
                                (ct.accent_rgb[1] * 0.5 + 0.5).min(1.0),
                                (ct.accent_rgb[2] * 0.5 + 0.5).min(1.0),
                                1.0,
                            ],
                        )
                    };
                    let mut layer = Layer::new(
                        layers.len() as u64,
                        0,
                        Placement::Pixels([dx, dy, dw, dh]),
                        LayerKind::ChronoArc {
                            color: col,
                            accent: acc,
                            value: dial.value * choreo.dial_sweep,
                            focused: if dial.focused { 1.0 } else { 0.0 },
                            phase: time as f32,
                        },
                    );
                    layer.opacity = a;
                    layers.push(layer);
                }
            }
        }

        // =========================================================================
        // CONCEPT B — "MOTHERBOARD DOCK" COHERENT MULTI-WIRE PCB CIRCUIT ENGINE
        // 1. 4 External 3-wire parallel 45°-chamfered PCB buses drawing anchor -> bezel
        // 2. Top-right vertical 3-wire spine tap welded pixel-exact to `divider_x`
        // 3. Double-branch header breakout sub-traces + solder pads under title rail
        // 4. Continuous 3-wire differential wall bridges feeding SCOPE / OBJECTIVE
        // 5. Live 45°-chamfered focused-button signal trace + sibling T-taps +
        //    bold 3-wire parallel highway docking onto Fantasia or Chat-box risers!
        // =========================================================================
        if placed[3] > 3.5 * ch
            && (choreo.ext_alpha > 0.005 || choreo.inner_alpha > 0.005 || choreo.focus_alpha > 0.005)
        {
            let frame_l = outer[0].round();
            let frame_r = (outer[0] + outer[2]).round();
            let frame_t = outer[1].round();
            let frame_b = (outer[1] + outer[3]).round();
            let wr = ct.wire_rgb;
            let trace_ext = [wr[0] * 0.88, wr[1] * 0.90, wr[2] * 0.92, 0.52];
            let trace_dim = [wr[0], wr[1], wr[2], 0.64];
            let trace_sub = [wr[0] * 0.78, wr[1] * 0.82, wr[2] * 0.86, 0.36];
            let via_col = [
                (ct.accent_rgb[0] * 0.65 + 0.35).min(1.0),
                (ct.accent_rgb[1] * 0.65 + 0.35).min(1.0),
                (ct.accent_rgb[2] * 0.65 + 0.35).min(1.0),
                0.86,
            ];
            let glint_cyan = ct.accent_rgb;

            let push_seg_ramp = |layers: &mut Vec<Layer>,
                                 a: [f32; 2],
                                 b: [f32; 2],
                                 color: [f32; 4],
                                 w: f32,
                                 ramp: [f32; 2],
                                 glow: f32,
                                 additive: bool,
                                 alpha: f32| {
                if alpha <= 0.002 {
                    return;
                }
                let dx = b[0] - a[0];
                let dy = b[1] - a[1];
                let len = dx.hypot(dy);
                if len < 0.75 {
                    return;
                }
                let mut layer = Layer::new(
                    layers.len() as u64,
                    0,
                    Placement::Pixels([
                        (a[0] + b[0]) * 0.5 - len * 0.5,
                        (a[1] + b[1]) * 0.5 - w * 0.5,
                        len,
                        w,
                    ]),
                    LayerKind::GlassTrace {
                        color,
                        width: [w, w],
                        ramp,
                        glow,
                        pulse: -1.0,
                    },
                );
                layer.angle = dy.atan2(dx).rem_euclid(std::f32::consts::TAU);
                layer.opacity = alpha.clamp(0.0, 1.0);
                layer.additive = additive;
                layers.push(layer);
            };
            let push_via = |layers: &mut Vec<Layer>, pt: [f32; 2], col: [f32; 4], r: f32, alpha: f32| {
                if alpha <= 0.002 {
                    return;
                }
                let mut g = Layer::new(
                    layers.len() as u64,
                    0,
                    Placement::Pixels([pt[0] - r, pt[1] - r, r * 2.0, r * 2.0]),
                    LayerKind::Glow(col),
                );
                g.opacity = alpha.clamp(0.0, 1.0);
                g.additive = true;
                layers.push(g);
            };
            let push_glint = |layers: &mut Vec<Layer>, pt: [f32; 2], rgb: [f32; 3], strength: f32| {
                if strength <= 0.01 {
                    return;
                }
                push_via(layers, pt, [rgb[0], rgb[1], rgb[2], 0.54], 5.4 * s, strength);
                push_via(layers, pt, [0.92, 0.99, 1.0, 0.90], 2.0 * s, strength);
            };
            // Progressive arc-length clipped chain of segments ordered START (anchor) -> END (destination).
            // At `progress >= 0.999`, emits every segment identically with zero extra geometry.
            let push_chained_segs = |layers: &mut Vec<Layer>,
                                     segs: &[([f32; 2], [f32; 2], [f32; 2])],
                                     color: [f32; 4],
                                     w: f32,
                                     glow: f32,
                                     additive: bool,
                                     alpha: f32,
                                     progress: f32| -> Option<[f32; 2]> {
                if alpha <= 0.002 || progress <= 0.001 || segs.is_empty() {
                    return None;
                }
                let prog = progress.clamp(0.0, 1.0);
                if prog >= 0.999 {
                    for &(a, b, r) in segs {
                        push_seg_ramp(layers, a, b, color, w, r, glow, additive, alpha);
                    }
                    return None;
                }
                let total: f32 = segs
                    .iter()
                    .map(|&(a, b, _)| (b[0] - a[0]).hypot(b[1] - a[1]))
                    .sum();
                if total < 0.75 {
                    return None;
                }
                let target = total * prog;
                let mut acc = 0.0f32;
                for &(a, b, r) in segs {
                    let dx = b[0] - a[0];
                    let dy = b[1] - a[1];
                    let len = dx.hypot(dy);
                    if len < 0.75 {
                        acc += len;
                        continue;
                    }
                    if acc >= target {
                        break;
                    }
                    if acc + len <= target {
                        push_seg_ramp(layers, a, b, color, w, r, glow, additive, alpha);
                        acc += len;
                    } else {
                        let frac = ((target - acc) / len).clamp(0.0, 1.0);
                        let tip = [a[0] + dx * frac, a[1] + dy * frac];
                        let r_tip = r[0] + (r[1] - r[0]) * frac;
                        push_seg_ramp(layers, a, tip, color, w, [r[0], r_tip], glow, additive, alpha);
                        return Some(tip);
                    }
                }
                None
            };
            // Progressive polyline with smooth linear alpha ramp `[ramp[0] -> ramp[1]]` from `pts[0]` to `pts[last]`.
            let push_poly_progress = |layers: &mut Vec<Layer>,
                                      pts: &[[f32; 2]],
                                      col: [f32; 4],
                                      w: f32,
                                      ramp: [f32; 2],
                                      glow: f32,
                                      additive: bool,
                                      alpha: f32,
                                      progress: f32| -> Option<[f32; 2]> {
                if alpha <= 0.002 || progress <= 0.001 || pts.len() < 2 {
                    return None;
                }
                let total: f32 = pts
                    .windows(2)
                    .map(|seg| (seg[1][0] - seg[0][0]).hypot(seg[1][1] - seg[0][1]))
                    .sum();
                if total < 0.75 {
                    return None;
                }
                let prog = progress.clamp(0.0, 1.0);
                let target = total * prog;
                let mut acc = 0.0f32;
                for seg in pts.windows(2) {
                    let dx = seg[1][0] - seg[0][0];
                    let dy = seg[1][1] - seg[0][1];
                    let len = dx.hypot(dy);
                    if len < 0.75 {
                        acc += len;
                        continue;
                    }
                    if prog < 0.999 && acc >= target {
                        break;
                    }
                    let u0 = acc / total;
                    if prog < 0.999 && acc + len > target {
                        let frac = ((target - acc) / len).clamp(0.0, 1.0);
                        let tip = [seg[0][0] + dx * frac, seg[0][1] + dy * frac];
                        let u_tip = (target / total).clamp(0.0, 1.0);
                        let r0 = ramp[0] + (ramp[1] - ramp[0]) * u0;
                        let r1 = ramp[0] + (ramp[1] - ramp[0]) * u_tip;
                        push_seg_ramp(layers, seg[0], tip, col, w, [r0, r1], glow, additive, alpha);
                        return Some(tip);
                    }
                    let u1 = ((acc + len) / total).clamp(0.0, 1.0);
                    let r0 = ramp[0] + (ramp[1] - ramp[0]) * u0;
                    let r1 = ramp[0] + (ramp[1] - ramp[0]) * u1;
                    push_seg_ramp(layers, seg[0], seg[1], col, w, [r0, r1], glow, additive, alpha);
                    acc += len;
                }
                None
            };

            let ext_draw = choreo.ext_draw;
            let ext_a = choreo.ext_alpha;
            let ext_glint = choreo.ext_glint;
            let anchor_via_a = ext_a * card::ease_out(card::span(ext_draw, (0.0, 0.16)));
            let bezel_via_a = ext_a * card::ease_out(card::span(ext_draw, (0.82, 1.0)));
            let inner_draw = choreo.inner_draw;
            let inner_a = choreo.inner_alpha;
            let inner_via_a = inner_a * card::ease_out(card::span(inner_draw, (0.72, 1.0)));
            let focus_draw = choreo.focus_draw;
            let focus_a = choreo.focus_alpha;

            // Exact right-window perimeter border loopline X matching `orrery.rs` (`window.0 - 10px`).
            let rail_r_x = (window.0 - 10.0 * s)
                .max(frame_r + 56.0 * s)
                .min(window.0 - 4.0)
                .round();
            let ghost_col = [wr[0] * 0.92, wr[1] * 0.90, wr[2] * 0.94, 0.42];
            let ghost_via = [
                (ct.accent_rgb[0] * 0.65 + 0.35).min(1.0),
                (ct.accent_rgb[1] * 0.65 + 0.35).min(1.0),
                (ct.accent_rgb[2] * 0.65 + 0.35).min(1.0),
                0.56,
            ];
            let read_px = card.read_anchor.map(|[rx, ry]| [origin.0 + rx * cw, origin.1 + ry * ch]);
            let verify_px = card.verify_anchor.map(|[vx, vy]| [origin.0 + vx * cw, origin.1 + vy * ch]);

            // 1. Upper-right 3-wire motherboard shoulder anchored at 45° cleanly onto the RIGHT
            //    BORDER LOOPLINE (`rail_r_x`), plus Concept B's twin 45° internal breakout forks!
            let rule_y = (content_rect[1] + 3.05 * ch).round();
            if !card.title.trim().is_empty() && rule_y > frame_t + notch_px + 10.0 && rule_y < frame_b - 24.0 {
                let sp = 5.0 * s;
                let miter = 0.41421356;
                let run1 = 28.0 * s;
                let diag = 26.0 * s;
                for idx in [-1i32, 0, 1] {
                    let off = idx as f32 * sp;
                    let y0 = rule_y + off;
                    let x1 = frame_r + run1 + off * miter;
                    let x2 = x1 + diag;
                    let y2 = y0 - diag;
                    let col = if idx == 0 { trace_dim } else { trace_ext };
                    let w = if idx == 0 { 1.02 * s } else { 0.84 * s };
                    if idx == 0 && rail_r_x > x2 + 24.0 * s {
                        // Ground the upper track at 45° cleanly onto the right border loopline
                        // and glide smoothly down the border perimeter as a whisper-ghost trace!
                        let join = (18.0 * s).min((rail_r_x - x2 - 8.0 * s).max(6.0));
                        let drop_end_y = (y2 + join + 190.0 * s).min(window.1 - 36.0);
                        let pts_steady = [
                            [x2, y2],
                            [rail_r_x - join, y2],
                            [rail_r_x, y2 + join],
                            [rail_r_x, drop_end_y],
                        ];
                        if ext_draw >= 0.999 {
                            push_seg_ramp(&mut layers, [frame_r, y0], [x1, y0], col, w, [0.92, 0.86], 0.70, false, ext_a);
                            push_seg_ramp(&mut layers, [x1, y0], [x2, y2], col, w, [0.86, 0.74], 0.62, false, ext_a);
                            let _ = push_poly_progress(&mut layers, &pts_steady, ghost_col, 0.76 * s, [0.96, 0.0], 0.48, false, ext_a, 1.0);
                        } else if ext_draw > 0.001 {
                            // Draw smoothly FROM border anchor `[rail_r_x, y2 + join]` leftward into card bezel `[frame_r, y0]`,
                            // while simultaneously streaming the downward border fade tail from the anchor.
                            let total_ghost: f32 = pts_steady
                                .windows(2)
                                .map(|sg| (sg[1][0] - sg[0][0]).hypot(sg[1][1] - sg[0][1]))
                                .sum();
                            let len_to_anchor = ((rail_r_x - join - x2).abs()) + (join * std::f32::consts::SQRT_2);
                            let r_at_anchor = if total_ghost > 1.0 {
                                0.96 * (1.0 - (len_to_anchor / total_ghost).clamp(0.0, 1.0))
                            } else {
                                0.55
                            };
                            let sh_len = (x2 - x1).hypot(y2 - y0) + (x1 - frame_r).abs();
                            let to_bezel_total = (len_to_anchor + sh_len).max(1.0);
                            let split = (len_to_anchor / to_bezel_total).clamp(0.15, 0.85);
                            let g_prog = (ext_draw / split).clamp(0.0, 1.0);
                            let s_prog = ((ext_draw - split) / (1.0 - split)).clamp(0.0, 1.0);
                            // Downward border whisper tail fanning off anchor
                            let _ = push_poly_progress(
                                &mut layers,
                                &[[rail_r_x, y2 + join], [rail_r_x, drop_end_y]],
                                ghost_col,
                                0.76 * s,
                                [r_at_anchor, 0.0],
                                0.48,
                                false,
                                ext_a,
                                ext_draw,
                            );
                            let tip_g = push_poly_progress(
                                &mut layers,
                                &[[rail_r_x, y2 + join], [rail_r_x - join, y2], [x2, y2]],
                                ghost_col,
                                0.76 * s,
                                [r_at_anchor, 0.96],
                                0.48,
                                false,
                                ext_a,
                                g_prog,
                            );
                            let tip_s = push_chained_segs(
                                &mut layers,
                                &[
                                    ([x2, y2], [x1, y0], [0.74, 0.86]),
                                    ([x1, y0], [frame_r, y0], [0.86, 0.92]),
                                ],
                                col,
                                w,
                                0.68,
                                false,
                                ext_a,
                                s_prog,
                            );
                            if let Some(tip) = tip_s.or(tip_g) {
                                push_glint(&mut layers, tip, glint_cyan, ext_glint);
                            }
                        }
                        push_via(&mut layers, [rail_r_x, y2 + join], ghost_via, 2.0 * s, anchor_via_a);
                    } else {
                        // Flanking companion wires draw smoothly inward from outer taper tip -> bezel.
                        let x3 = (x2 + 64.0 * s).min(rail_r_x - 24.0 * s);
                        if ext_draw >= 0.999 {
                            push_seg_ramp(&mut layers, [frame_r, y0], [x1, y0], col, w, [0.92, 0.86], 0.70, false, ext_a);
                            push_seg_ramp(&mut layers, [x1, y0], [x2, y2], col, w, [0.86, 0.74], 0.62, false, ext_a);
                            if x3 > x2 + 4.0 {
                                push_seg_ramp(&mut layers, [x2, y2], [x3, y2], col, w, [0.70, 0.0], 0.45, false, ext_a);
                            }
                        } else if x3 > x2 + 4.0 {
                            let _ = push_chained_segs(
                                &mut layers,
                                &[
                                    ([x3, y2], [x2, y2], [0.0, 0.70]),
                                    ([x2, y2], [x1, y0], [0.74, 0.86]),
                                    ([x1, y0], [frame_r, y0], [0.86, 0.92]),
                                ],
                                col,
                                w,
                                0.60,
                                false,
                                ext_a,
                                ext_draw,
                            );
                        } else {
                            let _ = push_chained_segs(
                                &mut layers,
                                &[
                                    ([x2, y2], [x1, y0], [0.74, 0.86]),
                                    ([x1, y0], [frame_r, y0], [0.86, 0.92]),
                                ],
                                col,
                                w,
                                0.64,
                                false,
                                ext_a,
                                ext_draw,
                            );
                        }
                    }
                }
                // Internal title rail + twin 45° breakout forks (Stage 3 energization)
                let in_l = frame_l + 8.0 * s;
                let in_r = frame_r - 8.0 * s;
                if inner_draw >= 0.999 {
                    push_seg_ramp(&mut layers, [in_l, rule_y], [frame_r, rule_y], trace_dim, 0.96 * s, [0.92, 0.92], 0.72, false, inner_a);
                } else {
                    let _ = push_chained_segs(
                        &mut layers,
                        &[([frame_r, rule_y], [in_l, rule_y], [0.92, 0.92])],
                        trace_dim,
                        0.96 * s,
                        0.72,
                        false,
                        inner_a,
                        inner_draw,
                    );
                }
                let fork_draw = card::ease_out(card::span(inner_draw, (0.25, 1.0)));
                for (end_x, dir) in [(in_l, 1.0f32), (in_r, -1.0f32)] {
                    // Upper breakout branch terminating in crisp glowing solder pad
                    let a1 = [end_x + dir * 10.0 * s, rule_y];
                    let a2 = [end_x + dir * 20.0 * s, rule_y + 10.0 * s];
                    let a3 = [end_x + dir * 44.0 * s, rule_y + 10.0 * s];
                    let _ = push_chained_segs(
                        &mut layers,
                        &[(a1, a2, [0.88, 0.88]), (a2, a3, [0.88, 0.88])],
                        trace_dim,
                        0.86 * s,
                        0.55,
                        false,
                        inner_a,
                        fork_draw,
                    );
                    push_via(&mut layers, a3, via_col, 2.8 * s, inner_via_a);
                    // Lower staggered companion breakout branch terminating in second solder pad
                    let b1 = [end_x + dir * 1.0 * s, rule_y + 5.0 * s];
                    let b2 = [end_x + dir * 13.0 * s, rule_y + 17.0 * s];
                    let b3 = [end_x + dir * 30.0 * s, rule_y + 17.0 * s];
                    let _ = push_chained_segs(
                        &mut layers,
                        &[(b1, b2, [0.84, 0.84]), (b2, b3, [0.84, 0.84])],
                        trace_sub,
                        0.78 * s,
                        0.45,
                        false,
                        inner_a,
                        fork_draw,
                    );
                    push_via(&mut layers, b3, via_col, 2.3 * s, inner_via_a);
                    push_via(&mut layers, [end_x, rule_y], via_col, 2.5 * s, inner_via_a);
                }
            }

            // 2. Top-right stepped notch vertical 3-wire spine bus:
            //    welds pixel-exact to the live cockpit vertical divider (`divider_x`) and draws
            //    down from the top beveled glass header bar onto the card's stepped notch shelf!
            let tr_shelf_l = frame_l + outer[2] * 0.665 + notch_px + 14.0 * s;
            let tr_shelf_r = frame_r - 22.0 * s;
            if tr_shelf_r > tr_shelf_l + 14.0 * s {
                let div_px = card.divider_col.map(|c| (origin.0 + c * cw).round());
                let spine_x = div_px
                    .filter(|&dx| dx >= tr_shelf_l && dx <= tr_shelf_r)
                    .unwrap_or_else(|| (tr_shelf_l + (tr_shelf_r - tr_shelf_l) * 0.42).round());
                let shelf_y = frame_t + notch_px;
                let hdr_y = header_bottom_px;
                let sp = 5.0 * s;
                if shelf_y > hdr_y + 8.0 {
                    for idx in [-1i32, 0, 1] {
                        let x = spine_x + idx as f32 * sp;
                        let col = if idx == 0 { trace_dim } else { trace_ext };
                        let w = if idx == 0 { 1.0 * s } else { 0.84 * s };
                        // Center wire climbs full height right up to `header_bottom_px`;
                        // flanking wires rise smoothly beside it and fade cleanly below the header.
                        let top_y = if idx == 0 {
                            hdr_y
                        } else {
                            (hdr_y + (shelf_y - hdr_y) * 0.16).max(hdr_y)
                        };
                        if ext_draw >= 0.999 {
                            push_seg_ramp(
                                &mut layers,
                                [x, shelf_y],
                                [x, top_y],
                                col,
                                w,
                                if idx == 0 { [0.90, 0.62] } else { [0.85, 0.0] },
                                0.65,
                                false,
                                ext_a,
                            );
                        } else {
                            let tip = push_chained_segs(
                                &mut layers,
                                &[([x, top_y], [x, shelf_y], if idx == 0 { [0.62, 0.90] } else { [0.0, 0.85] })],
                                col,
                                w,
                                0.65,
                                false,
                                ext_a,
                                ext_draw,
                            );
                            if idx == 0
                                && let Some(pt) = tip
                            {
                                push_glint(&mut layers, pt, glint_cyan, ext_glint);
                            }
                        }
                        push_via(&mut layers, [x, shelf_y], via_col, if idx == 0 { 1.8 * s } else { 1.4 * s }, bezel_via_a * 0.48);
                    }
                }
            }

            // 3. SCOPE / OBJECTIVE 3-wire internal wall bridges + grounded lower-right PCB shoulder
            //    splitting cleanly into a connected ghost DUAL SPLIT targeting `READ` and `VERIFY`!
            if let Some(strip) = card.objective_strip
                && strip.width > 0
                && strip.height > 0
            {
                let sx = (content_rect[0] + f32::from(strip.x) * cw).round();
                let sy = (content_rect[1] + f32::from(strip.y) * ch - 0.32 * ch).round();
                let sw = (f32::from(strip.width) * cw).round();
                let sh = (f32::from(strip.height) * ch + 0.64 * ch).round();
                let smid_y = (sy + sh * 0.5).round();
                let sr = sx + sw;
                if smid_y > frame_t + notch_px + 12.0 && smid_y < frame_b - notch_px - 12.0 {
                    let sp = 5.0 * s;
                    let miter = 0.41421356;
                    let run1 = 24.0 * s;
                    let diag = 24.0 * s;
                    let x2_center = frame_r + run1 + diag;
                    let x2_bot = frame_r + run1 - sp * miter + diag;
                    let y_center = smid_y + diag;
                    let y_bot = smid_y + sp + diag;

                    let has_read_split = matches!(
                        read_px,
                        Some([rx, ry]) if ry > y_bot + 26.0 * s && rx > frame_r + 12.0 * s
                    );
                    let has_verify_split = matches!(
                        verify_px,
                        Some([vx, vy]) if vy > y_center + 26.0 * s && vx > frame_r + 64.0 * s
                    );

                    // Precompute ghost split anchor polylines (ordered bezel-side -> Orrery node)
                    let mut read_col_used = x2_bot;
                    let read_pts_opt = if has_read_split
                        && let Some([rx, ry]) = read_px
                    {
                        let vx_cap = verify_px.map_or(rail_r_x - 32.0 * s, |[vx, _]| vx - 76.0 * s);
                        let r_col = (rx + 36.0 * s)
                            .max(x2_bot + 16.0 * s)
                            .min(vx_cap)
                            .round();
                        read_col_used = r_col;
                        let r_j = (12.0 * s).min((r_col - x2_bot - 4.0).max(4.0));
                        Some((
                            [
                                [x2_bot, y_bot],
                                [r_col - r_j, y_bot],
                                [r_col, y_bot + r_j],
                                [r_col, (ry - 12.0 * s).max(y_bot + r_j + 4.0)],
                                [(r_col - 12.0 * s).max(rx + 6.0 * s), ry],
                                [rx + 5.0 * s, ry],
                            ],
                            [rx + 5.0 * s, ry],
                        ))
                    } else {
                        None
                    };
                    let verify_pts_opt = if has_verify_split
                        && let Some([vx, vy]) = verify_px
                    {
                        // Leave ~12px clean breathing room to the left of the "VERIFY" label.
                        let v_col = (vx - 58.0 * s)
                            .max(if has_read_split { read_col_used + 24.0 * s } else { x2_center + 18.0 * s })
                            .round();
                        let v_j = (12.0 * s).min((v_col - x2_center - 4.0).max(4.0));
                        let v_clear_y = (vy - 12.0 * s).max(y_center + v_j + 16.0 * s);
                        let v_turn_y = (v_clear_y - 12.0 * s).max(y_center + v_j + 4.0);
                        let v_diag = (v_clear_y - v_turn_y).max(4.0);
                        Some((
                            [
                                [x2_center, y_center],
                                [v_col - v_j, y_center],
                                [v_col, y_center + v_j],
                                [v_col, v_turn_y],
                                [v_col + v_diag, v_clear_y],
                                [(vx - 12.0 * s).max(v_col + v_diag + 4.0), v_clear_y],
                                [vx - 4.0 * s, vy - 4.0 * s],
                            ],
                            [vx - 4.0 * s, vy - 4.0 * s],
                        ))
                    } else {
                        None
                    };

                    for idx in [-1i32, 0, 1] {
                        let off = idx as f32 * sp;
                        let y0 = smid_y + off;
                        let x1 = frame_r + run1 - off * miter;
                        let x2 = x1 + diag;
                        let y2 = y0 + diag;
                        let col = if idx == 0 { trace_dim } else { trace_ext };
                        let w = if idx == 0 { 1.02 * s } else { 0.84 * s };
                        let keeps_going = (idx == 0 && verify_pts_opt.is_some()) || (idx == 1 && read_pts_opt.is_some());

                        if ext_draw >= 0.999 {
                            push_seg_ramp(&mut layers, [frame_r, y0], [x1, y0], col, w, [0.92, 0.86], 0.70, false, ext_a);
                            push_seg_ramp(&mut layers, [x1, y0], [x2, y2], col, w, [0.86, 0.74], 0.62, false, ext_a);
                            if !keeps_going {
                                let x3 = (x2 + 48.0 * s).min(rail_r_x - 24.0 * s);
                                if x3 > x2 + 4.0 {
                                    push_seg_ramp(&mut layers, [x2, y2], [x3, y2], col, w, [0.68, 0.0], 0.44, false, ext_a);
                                }
                            }
                        } else if idx == 0
                            && let Some((ref v_pts, _)) = verify_pts_opt
                        {
                            // Draw smoothly FROM VERIFY anchor -> shoulder -> card bezel!
                            let mut rev = *v_pts;
                            rev.reverse();
                            let len_g: f32 = rev.windows(2).map(|sg| (sg[1][0] - sg[0][0]).hypot(sg[1][1] - sg[0][1])).sum();
                            let len_s = (x2 - x1).hypot(y2 - y0) + (x1 - frame_r).abs();
                            let split = (len_g / (len_g + len_s).max(1.0)).clamp(0.2, 0.85);
                            let g_prog = (ext_draw / split).clamp(0.0, 1.0);
                            let s_prog = ((ext_draw - split) / (1.0 - split)).clamp(0.0, 1.0);
                            let tip_g = push_poly_progress(&mut layers, &rev, ghost_col, 0.74 * s, [0.48, 0.94], 0.48, false, ext_a, g_prog);
                            let tip_s = push_chained_segs(
                                &mut layers,
                                &[([x2, y2], [x1, y0], [0.74, 0.86]), ([x1, y0], [frame_r, y0], [0.86, 0.92])],
                                col,
                                w,
                                0.68,
                                false,
                                ext_a,
                                s_prog,
                            );
                            if let Some(tip) = tip_s.or(tip_g) {
                                push_glint(&mut layers, tip, glint_cyan, ext_glint * 0.85);
                            }
                        } else if idx == 1
                            && let Some((ref r_pts, _)) = read_pts_opt
                        {
                            // Draw smoothly FROM READ anchor -> shoulder -> card bezel!
                            let mut rev = *r_pts;
                            rev.reverse();
                            let len_g: f32 = rev.windows(2).map(|sg| (sg[1][0] - sg[0][0]).hypot(sg[1][1] - sg[0][1])).sum();
                            let len_s = (x2 - x1).hypot(y2 - y0) + (x1 - frame_r).abs();
                            let split = (len_g / (len_g + len_s).max(1.0)).clamp(0.2, 0.85);
                            let g_prog = (ext_draw / split).clamp(0.0, 1.0);
                            let s_prog = ((ext_draw - split) / (1.0 - split)).clamp(0.0, 1.0);
                            let tip_g = push_poly_progress(&mut layers, &rev, ghost_col, 0.72 * s, [0.44, 0.92], 0.48, false, ext_a, g_prog);
                            let tip_s = push_chained_segs(
                                &mut layers,
                                &[([x2, y2], [x1, y0], [0.74, 0.86]), ([x1, y0], [frame_r, y0], [0.86, 0.92])],
                                col,
                                w,
                                0.64,
                                false,
                                ext_a,
                                s_prog,
                            );
                            if let Some(tip) = tip_s.or(tip_g) {
                                push_glint(&mut layers, tip, glint_cyan, ext_glint * 0.72);
                            }
                        } else {
                            let x3 = (x2 + 48.0 * s).min(rail_r_x - 24.0 * s);
                            if x3 > x2 + 4.0 {
                                let _ = push_chained_segs(
                                    &mut layers,
                                    &[
                                        ([x3, y2], [x2, y2], [0.0, 0.68]),
                                        ([x2, y2], [x1, y0], [0.74, 0.86]),
                                        ([x1, y0], [frame_r, y0], [0.86, 0.92]),
                                    ],
                                    col,
                                    w,
                                    0.60,
                                    false,
                                    ext_a,
                                    ext_draw,
                                );
                            } else {
                                let _ = push_chained_segs(
                                    &mut layers,
                                    &[([x2, y2], [x1, y0], [0.74, 0.86]), ([x1, y0], [frame_r, y0], [0.86, 0.92])],
                                    col,
                                    w,
                                    0.64,
                                    false,
                                    ext_a,
                                    ext_draw,
                                );
                            }
                        }
                    }

                    // Connected Ghost Dual Split steady-state segments + anchor vias:
                    if let Some((ref r_pts, r_via)) = read_pts_opt {
                        if ext_draw >= 0.999 {
                            let _ = push_poly_progress(&mut layers, r_pts, ghost_col, 0.72 * s, [0.92, 0.44], 0.48, false, ext_a, 1.0);
                        }
                        push_via(&mut layers, r_via, ghost_via, 1.9 * s, anchor_via_a);
                    }
                    if let Some((ref v_pts, v_via)) = verify_pts_opt {
                        if ext_draw >= 0.999 {
                            let _ = push_poly_progress(&mut layers, v_pts, ghost_col, 0.74 * s, [0.94, 0.48], 0.48, false, ext_a, 1.0);
                        }
                        push_via(&mut layers, v_via, ghost_via, 2.0 * s, anchor_via_a);
                    }

                    // Continuous 3-wire differential wall bridges inside the frame feeding SCOPE/OBJECTIVE
                    let in_l = frame_l + 8.0 * s;
                    for idx in [-1i32, 0, 1] {
                        let y_w = smid_y + idx as f32 * sp;
                        let col = if idx == 0 { trace_dim } else { trace_ext };
                        let w = if idx == 0 { 0.96 * s } else { 0.80 * s };
                        if sx > in_l + 2.0 {
                            let _ = push_chained_segs(
                                &mut layers,
                                &[([in_l, y_w], [sx, y_w], [0.90, 0.90])],
                                col,
                                w,
                                0.55,
                                false,
                                inner_a,
                                inner_draw,
                            );
                        }
                        if frame_r > sr + 2.0 {
                            let _ = push_chained_segs(
                                &mut layers,
                                &[([frame_r, y_w], [sr, y_w], [0.90, 0.90])],
                                col,
                                w,
                                0.55,
                                false,
                                inner_a,
                                inner_draw,
                            );
                        }
                    }
                    push_via(&mut layers, [in_l, smid_y], via_col, 2.3 * s, inner_via_a);
                    push_via(&mut layers, [frame_r - 8.0 * s, smid_y], via_col, 2.3 * s, inner_via_a);
                }
            }

            // 4. Bottom-right 3-Wire Motherboard Dock Highway -> Fantasia / Chat-box risers +
            //    Live 45°-Chamfered Focused-Button Signal Trace + Quiet Sibling Button T-Taps!
            if !card.buttons.is_empty() {
                let mut bot_y = 0.0f32;
                let mut focused_btn: Option<(f32, f32, f32, f32, [f32; 4])> = None;
                for btn in &card.buttons {
                    let bx = (content_rect[0] + f32::from(btn.rect.x) * cw).round();
                    let by = (content_rect[1] + f32::from(btn.rect.y) * ch - 0.34 * ch).round();
                    let bw = (f32::from(btn.rect.width) * cw).round();
                    let bh = (f32::from(btn.rect.height) * ch + 0.68 * ch).round().max(34.0 * s);
                    bot_y = bot_y.max(by + bh);
                    if btn.focused {
                        let col = if btn.danger {
                            [0.96, 0.44, 0.48, 0.96]
                        } else if btn.gold {
                            [1.0, 0.82, 0.40, 0.96]
                        } else {
                            [
                                (ct.accent_rgb[0] * 0.78 + 0.22).min(1.0),
                                (ct.accent_rgb[1] * 0.78 + 0.22).min(1.0),
                                (ct.accent_rgb[2] * 0.78 + 0.22).min(1.0),
                                0.96,
                            ]
                        };
                        focused_btn = Some(((bx + bw * 0.5).round(), by + bh, bx, bx + bw, col));
                    }
                }

                // Compute the exact lower Fantasia line geometry (`f_cx`, `f_bot`, `p_step_l`)
                // matching `orrery.rs` pixel-for-pixel so Concept B's bottom-right 3-wire live bus
                // branches cleanly off the LOWER PART OF THE FANTASIA LINE (NEVER exiting Core!).
                let core_px = card.core_anchor.map(|[cx, cy]| [origin.0 + cx * cw, origin.1 + cy * ch]);
                let fantasia_branch = card.fantasia_gutter.map(|gutter| {
                    let g_x = origin.0 + f32::from(gutter.x) * cw;
                    let g_y = origin.1 + f32::from(gutter.y) * ch;
                    let g_w = f32::from(gutter.width) * cw;
                    let g_h = f32::from(gutter.height) * ch;
                    let f_cx = g_x + g_w * 0.50;
                    let y_top = (g_y + ch * 0.35).max(header_bottom_px + 8.0);
                    let gutter_bot = (g_y + g_h - ch * 0.15).max(y_top + 28.0);
                    if let Some([core_x, core_y]) = core_px {
                        let p_core = [core_x - 11.5, core_y - 11.5];
                        let dx = (p_core[0] - f_cx).max(0.0);
                        let h_step = if dx > 28.0 { (dx * 0.30).clamp(12.0, 26.0) } else { 0.0 };
                        let diag_total = (dx - h_step).max(0.0);
                        let d2 = diag_total * 0.52;
                        let d1 = diag_total - d2;
                        let p_step_r = [p_core[0] - d2, p_core[1] - d2];
                        let p_step_l = [p_step_r[0] - h_step, p_step_r[1]];
                        let raw_bend_y = p_step_l[1] - d1;
                        let bend_y = raw_bend_y.clamp(y_top + 80.0, (core_y - 28.0).max(y_top + 80.0));
                        let f_bot = bend_y.max(gutter_bot);
                        (f_cx, f_bot, p_step_l)
                    } else {
                        (f_cx, gutter_bot, [f_cx + 36.0, gutter_bot + 36.0])
                    }
                });

                // Detect when a tall Concept B console (like `/loop`) sits raised cleanly above
                // the chat box (`comp_top > frame_b + 8px`) so its bottom circuit border starts
                // straight off the top border of the chat box with zero hanging overflow!
                let composer_dock = card.composer_rect.and_then(|comp| {
                    let comp_top = (origin.1 + (f32::from(comp.y) + 0.5) * ch).round();
                    let comp_mid_y =
                        (origin.1 + (f32::from(comp.y) + f32::from(comp.height) * 0.5) * ch).round();
                    let comp_left = (origin.0 + (f32::from(comp.x) + 0.5) * cw).round();
                    let comp_right =
                        (origin.0 + (f32::from(comp.x + comp.width) - 0.5) * cw).round();
                    let gap = comp_top - frame_b;
                    (gap >= 8.0 * s
                        && gap <= 96.0 * s
                        && comp_right > frame_l + 96.0 * s
                        && comp_left < frame_r - 96.0 * s)
                        .then_some((comp_left, comp_right, comp_top, comp_mid_y))
                });

                // Place bottom exit tightly beside the vertical Fantasia line (`f_cx - 12px`) so
                // ALL 3 equidistant parallel wires branch cleanly onto the UPPER-MIDDLE of the
                // STRAIGHT VERTICAL lower Fantasia stem well ABOVE the `p_bend` elbow!
                // For tall consoles docked above the chat box (`/loop`), anchor the exit cleanly
                // inside the chat box's right span so the 3-wire dock welds flush onto `comp_top`.
                let bl_step_x = frame_l + outer[2] * 0.32 + 16.0 * s;
                let div_px = card.divider_col.map(|c| (origin.0 + c * cw).round());
                let exit_x = if let Some((f_cx, f_bot, _)) = fantasia_branch
                    && f_bot > frame_b + 18.0 * s
                {
                    let max_dx = ((f_bot - frame_b) * 0.36).clamp(11.0 * s, 13.0 * s);
                    let want_x = (f_cx - max_dx).round();
                    if want_x >= bl_step_x + 14.0 * s && want_x <= frame_r - 28.0 * s {
                        want_x
                    } else {
                        div_px
                            .filter(|&dx| dx >= bl_step_x + 24.0 * s && dx <= frame_r - 36.0 * s)
                            .unwrap_or_else(|| (frame_r - 58.0 * s).max(bl_step_x).round())
                    }
                } else if let Some((_, comp_right, _, _)) = composer_dock {
                    (comp_right - 68.0 * s)
                        .clamp(bl_step_x + 36.0 * s, frame_r - 36.0 * s)
                        .round()
                } else {
                    div_px
                        .filter(|&dx| dx >= bl_step_x + 24.0 * s && dx <= frame_r - 36.0 * s)
                        .unwrap_or_else(|| (frame_r - 58.0 * s).max(bl_step_x).round())
                };
                // Hug closely below the button row so the rail never collides with `← → choose` below!
                let rail_y = (bot_y + 10.0 * s).min(frame_b - 12.0 * s).round();
                let has_inner_rail = focused_btn.is_some() && bot_y + 16.0 * s < frame_b;

                // Quiet 45°-chamfered tap pins from unfocused sibling buttons ONLY when an
                // inner horizontal signal rail has room below the button row (e.g. /approvals).
                if has_inner_rail {
                    for btn in &card.buttons {
                        if btn.focused {
                            continue;
                        }
                        let bx = (content_rect[0] + f32::from(btn.rect.x) * cw).round();
                        let by = (content_rect[1] + f32::from(btn.rect.y) * ch - 0.34 * ch).round();
                        let bw = (f32::from(btn.rect.width) * cw).round();
                        let bh = (f32::from(btn.rect.height) * ch + 0.68 * ch).round().max(34.0 * s);
                        let cx = (bx + bw * 0.5).round();
                        let b_bot = by + bh;
                        if rail_y > b_bot + 3.0 {
                            let c_drop = (rail_y - b_bot - 4.0 * s).max(2.0);
                            let dir = if exit_x >= cx { 1.0f32 } else { -1.0f32 };
                            let _ = push_chained_segs(
                                &mut layers,
                                &[
                                    ([cx, b_bot], [cx, b_bot + c_drop], [0.85, 0.85]),
                                    ([cx, b_bot + c_drop], [cx + dir * 4.0 * s, rail_y], [0.85, 0.85]),
                                ],
                                trace_sub,
                                0.80 * s,
                                0.45,
                                false,
                                inner_a,
                                inner_draw,
                            );
                            push_via(&mut layers, [cx, b_bot], trace_dim, 2.0 * s, inner_via_a);
                        }
                    }
                }

                // Live 45°-chamfered illuminated signal path from focused button -> horizontal bus rail -> bottom exit port!
                let btn_live = focused_btn.is_some();
                let live_col = focused_btn.map_or(trace_dim, |(_, _, _, _, c)| c);
                let live_rgb = [live_col[0], live_col[1], live_col[2]];
                let mut pulse_route: Vec<[f32; 2]> = Vec::with_capacity(12);
                let live_flank = if btn_live {
                    [
                        live_col[0] * 0.72 + 0.14,
                        live_col[1] * 0.84 + 0.08,
                        live_col[2] * 0.90 + 0.06,
                        0.48,
                    ]
                } else {
                    trace_ext
                };
                if let Some((fcx, fbot, _, _, col)) = focused_btn
                    && has_inner_rail
                {
                    let chamfer = ((rail_y - fbot) * 0.55).clamp(4.0 * s, 7.0 * s);
                    let elbow_y = (rail_y - chamfer).max(fbot + 2.0);
                    let dir = if exit_x >= fcx { 1.0f32 } else { -1.0f32 };
                    let x_after_c1 = fcx + dir * (rail_y - elbow_y);
                    let exit_chamfer = (frame_b - rail_y).min(12.0 * s).max(5.0 * s);
                    let x_before_c2 = exit_x - dir * exit_chamfer;
                    let y_after_c2 = (rail_y + exit_chamfer).min(frame_b);

                    // Crisp 45° drop from focused button -> horizontal rail -> 45° turn down through bottom bezel
                    let mut f_segs: Vec<([f32; 2], [f32; 2], [f32; 2])> = Vec::with_capacity(5);
                    f_segs.push(([fcx, fbot], [fcx, elbow_y], [0.88, 0.88]));
                    if (exit_x - fcx).abs() > chamfer + exit_chamfer + 4.0 {
                        f_segs.push(([fcx, elbow_y], [x_after_c1, rail_y], [0.88, 0.88]));
                        f_segs.push(([x_after_c1, rail_y], [x_before_c2, rail_y], [0.88, 0.88]));
                        f_segs.push(([x_before_c2, rail_y], [exit_x, y_after_c2], [0.88, 0.88]));
                    } else {
                        f_segs.push(([fcx, elbow_y], [exit_x, y_after_c2], [0.88, 0.88]));
                    }
                    if frame_b > y_after_c2 + 0.5 {
                        f_segs.push(([exit_x, y_after_c2], [exit_x, frame_b], [0.88, 0.88]));
                    }
                    for &(a, b, _) in &f_segs {
                        if pulse_route.is_empty() {
                            pulse_route.push(a);
                        }
                        pulse_route.push(b);
                    }
                    // Polished sitting position: sleek non-additive optical trace at rest (glows brightly ONLY when pulsing!).
                    let rest_col = [col[0], col[1], col[2], (col[3] * 0.60).min(0.58)];
                    let tip_f = push_chained_segs(&mut layers, &f_segs, rest_col, 1.00 * s, 0.62, false, focus_a, focus_draw);
                    if let Some(tip) = tip_f {
                        let g_str = (focus_draw * std::f32::consts::PI).sin().max(0.0) * focus_a;
                        push_glint(&mut layers, tip, live_rgb, g_str * 0.72);
                    }
                    let start_via_a = focus_a * card::ease_out(card::span(focus_draw, (0.0, 0.25)));
                    let end_via_a = focus_a * card::ease_out(card::span(focus_draw, (0.78, 1.0)));
                    push_via(&mut layers, [fcx, fbot], rest_col, 1.7 * s, start_via_a * 0.46);
                    push_via(&mut layers, [exit_x, frame_b], rest_col, 1.8 * s, end_via_a * 0.46);
                } else if let Some((fcx, fbot, bl, br, col)) = focused_btn {
                    // Compact bottom row (e.g. /loop when LAUNCH LOOP is focused): tap cleanly straight
                    // down into `exit_x` when it spans the button, or directly from button center.
                    let tap_x = if exit_x >= bl + 12.0 * s && exit_x <= br - 12.0 * s {
                        exit_x
                    } else {
                        fcx
                    };
                    pulse_route.push([tap_x, fbot]);
                    pulse_route.push([tap_x, frame_b]);
                    let rest_col = [col[0], col[1], col[2], (col[3] * 0.60).min(0.58)];
                    let _ = push_chained_segs(
                        &mut layers,
                        &[([tap_x, fbot], [tap_x, frame_b], [0.88, 0.88])],
                        rest_col,
                        1.00 * s,
                        0.62,
                        false,
                        focus_a,
                        focus_draw,
                    );
                    let end_via_a = focus_a * card::ease_out(card::span(focus_draw, (0.72, 1.0)));
                    push_via(&mut layers, [tap_x, frame_b], rest_col, 1.8 * s, end_via_a * 0.46);
                } else {
                    // Settings row or dial change without a focused bottom button: pulse launches
                    // cleanly out of the bottom center dock exit port (`[exit_x, frame_b]`).
                    pulse_route.push([exit_x, (frame_b - 18.0 * s).max(frame_t + 24.0 * s)]);
                    pulse_route.push([exit_x, frame_b]);
                }

                // 3-Wire Parallel Motherboard Dock Bus -> Branches cleanly from the LOWER FANTASIA LINE
                // up-left into the bottom bezel (or rises up from the chat box top border for `/loop`)!
                let sp = 4.2 * s;
                let miter = 0.41421356;
                let mut dock_junction_pt: Option<[f32; 2]> = None;
                if let Some((f_cx, f_bot, p_step_l)) = fantasia_branch
                    && f_bot > frame_b + 18.0 * s
                    && f_cx > exit_x + sp + 4.0 * s
                {
                    let dx_c = f_cx - exit_x;
                    // Keep the center weld high on the vertical stem (~17px below frame_b) and even
                    // the lowest companion wire ~9px strictly ABOVE `f_bot` (`p_bend`) so you see a
                    // clear straight glowing Fantasia segment above the 45° elbow!
                    let avail = (f_bot - frame_b) - dx_c - sp * 1.6;
                    let v_drop_c = avail.clamp(3.0 * s, 5.5 * s);
                    let dock_y_c = frame_b + v_drop_c + dx_c;

                    for idx in [-1i32, 0, 1] {
                        let off = idx as f32 * sp;
                        let is_live = idx == 0 && btn_live;
                        let col = if idx == 0 {
                            [live_col[0], live_col[1], live_col[2], (live_col[3] * 0.58).min(0.56)]
                        } else {
                            live_flank
                        };
                        let w = if idx == 0 { 1.00 * s } else { 0.82 * s };
                        let glow = if is_live { 0.64 } else { 0.52 };
                        let x0 = exit_x + off;
                        let bend_y = (frame_b + v_drop_c - off * miter).max(frame_b + 2.0);
                        let dx_wire = (f_cx - x0).max(3.0);
                        let y_hit = (bend_y + dx_wire).min(f_bot - 1.0);
                        let diag_eff = (y_hit - bend_y).max(2.0);
                        let p1 = [x0, bend_y];
                        let p2 = [x0 + diag_eff, y_hit];
                        if idx == 0 {
                            pulse_route.push(p1);
                            pulse_route.push(p2);
                            if f_cx - p2[0] > 1.0 {
                                pulse_route.push([f_cx, y_hit]);
                            }
                            pulse_route.push([f_cx, f_bot]);
                        }
                        if ext_draw >= 0.999 {
                            push_seg_ramp(&mut layers, [x0, frame_b], p1, col, w, [0.90, 0.88], glow, false, ext_a);
                            push_seg_ramp(&mut layers, p1, p2, col, w, [0.88, 0.90], glow, false, ext_a);
                            if f_cx - p2[0] > 1.0 {
                                push_seg_ramp(&mut layers, p2, [f_cx, y_hit], col, w, [0.88, 0.90], glow, false, ext_a);
                            }
                        } else {
                            // Draw smoothly FROM Fantasia stem anchor `[f_cx, y_hit]` up-left into `[x0, frame_b]`!
                            let mut segs: Vec<([f32; 2], [f32; 2], [f32; 2])> = Vec::with_capacity(3);
                            if f_cx - p2[0] > 1.0 {
                                segs.push(([f_cx, y_hit], p2, [0.90, 0.88]));
                            }
                            segs.push((p2, p1, [0.90, 0.88]));
                            segs.push((p1, [x0, frame_b], [0.88, 0.90]));
                            let tip = push_chained_segs(&mut layers, &segs, col, w, glow, false, ext_a, ext_draw);
                            if idx == 0
                                && let Some(pt) = tip
                            {
                                push_glint(&mut layers, pt, live_rgb, ext_glint * 0.78);
                            }
                        }
                        push_via(&mut layers, [f_cx, y_hit], col, if idx == 0 { 1.7 * s } else { 1.3 * s }, anchor_via_a * 0.44);
                    }
                    // Polished sitting position on the vertical lower Fantasia stem:
                    // restrained precision micro-via pad at rest (NO blown-out 9.5px white flare!),
                    // blooming brightly ONLY when a reactive pulse streams through into Core!
                    let node_y = dock_y_c.min(f_bot - 4.0);
                    dock_junction_pt = Some([f_cx, node_y]);
                    push_via(&mut layers, [f_cx, node_y], live_col, 2.8 * s, anchor_via_a * 0.24);
                    push_via(&mut layers, [f_cx, node_y], [0.90, 0.98, 1.0, 0.72], 1.4 * s, anchor_via_a * 0.44);
                    let stem_col = [ct.rim_rgb[0], ct.rim_rgb[1], ct.rim_rgb[2], 0.40];
                    if ext_draw >= 0.999 {
                        push_seg_ramp(&mut layers, [f_cx, frame_b], [f_cx, f_bot], stem_col, 0.88 * s, [0.36, 0.80], 0.55, false, ext_a);
                    } else {
                        let _ = push_chained_segs(
                            &mut layers,
                            &[([f_cx, f_bot], [f_cx, frame_b], [0.80, 0.36])],
                            stem_col,
                            0.88 * s,
                            0.55,
                            false,
                            ext_a,
                            ext_draw,
                        );
                    }
                    if f_bot > node_y + 1.0 {
                        push_seg_ramp(&mut layers, [f_cx, node_y], [f_cx, f_bot], [live_col[0], live_col[1], live_col[2], 0.38], 0.92 * s, [0.80, 0.62], 0.62, false, anchor_via_a);
                    }
                    let wake_end = [
                        f_cx + (p_step_l[0] - f_cx) * 0.64,
                        f_bot + (p_step_l[1] - f_bot) * 0.64,
                    ];
                    push_seg_ramp(&mut layers, [f_cx, f_bot], wake_end, [live_col[0], live_col[1], live_col[2], 0.32], 0.86 * s, [0.62, 0.0], 0.54, false, anchor_via_a);
                } else if let Some((comp_left, comp_right, comp_top, comp_mid_y)) = composer_dock {
                    // Tall console raised cleanly above the chat box (e.g. `/loop`):
                    // The circuit border starts directly from the top border of the chat box
                    // (`y = comp_top`) with twin 3-wire 45°-chamfered PCB risers (left shelf +
                    // right live dock bus) joined by a subtle continuous optical bus bar along
                    // `y = comp_top` extending cleanly to the chat box's right corner toward Core!
                    let sp_c = 4.6 * s;
                    let y_shelf = frame_b - notch_px;
                    let left_top_x = (frame_l + outer[2] * 0.16)
                        .clamp(comp_left + 48.0 * s, (bl_step_x - 32.0 * s).max(comp_left + 48.0 * s))
                        .round();
                    let gap_l = (comp_top - y_shelf).max(8.0 * s);
                    let diag_l = (gap_l * 0.46).clamp(8.0 * s, 18.0 * s);
                    let mut left_foot_c = left_top_x - diag_l;
                    let mut left_foot_outer = left_foot_c;
                    let riser_draw = if ext_draw >= 0.999 {
                        1.0
                    } else {
                        card::ease_out(card::span(ext_draw, (0.14, 1.0)))
                    };
                    let bar_draw = if ext_draw >= 0.999 {
                        1.0
                    } else {
                        card::ease_out(card::span(ext_draw, (0.0, 0.42)))
                    };
                    for idx in [-1i32, 0, 1] {
                        let off = idx as f32 * sp_c;
                        let col = if idx == 0 { trace_dim } else { trace_ext };
                        let w = if idx == 0 { 1.04 * s } else { 0.86 * s };
                        let x_top = left_top_x + off;
                        // Exact equidistant down-left 45° miter (`+ off * tan(22.5°)`).
                        let y_bend = (comp_top - diag_l + off * miter).max(y_shelf + 3.0);
                        let diag_eff = (comp_top - y_bend).max(2.0);
                        let x_foot = (x_top - diag_eff).max(comp_left + 6.0 * s);
                        if riser_draw >= 0.999 {
                            push_seg_ramp(&mut layers, [x_top, y_shelf], [x_top, y_bend], col, w, [0.92, 0.90], 0.72, false, ext_a);
                            push_seg_ramp(&mut layers, [x_top, y_bend], [x_foot, comp_top], col, w, [0.90, 0.92], 0.72, false, ext_a);
                        } else {
                            let tip = push_chained_segs(
                                &mut layers,
                                &[
                                    ([x_foot, comp_top], [x_top, y_bend], [0.92, 0.90]),
                                    ([x_top, y_bend], [x_top, y_shelf], [0.90, 0.92]),
                                ],
                                col,
                                w,
                                0.72,
                                false,
                                ext_a,
                                riser_draw,
                            );
                            if idx == 0
                                && let Some(pt) = tip
                            {
                                push_glint(&mut layers, pt, glint_cyan, ext_glint * 0.85);
                            }
                        }
                        push_via(&mut layers, [x_top, y_shelf], via_col, if idx == 0 { 1.8 * s } else { 1.4 * s }, bezel_via_a * 0.48);
                        push_via(&mut layers, [x_foot, comp_top], via_col, if idx == 0 { 1.8 * s } else { 1.4 * s }, anchor_via_a * 0.46);
                        if idx == 0 {
                            left_foot_c = x_foot;
                        }
                        if idx == -1 {
                            left_foot_outer = x_foot;
                        }
                    }
                    // Subtle lead-in trace hugging the chat box top border to the left of the left riser.
                    let lead_l = (left_foot_outer - 72.0 * s).max(comp_left + 4.0 * s);
                    if left_foot_outer > lead_l + 4.0 {
                        let _ = push_chained_segs(
                            &mut layers,
                            &[([left_foot_outer, comp_top], [lead_l, comp_top], [0.86, 0.0])],
                            trace_dim,
                            0.96 * s,
                            0.65,
                            false,
                            ext_a,
                            bar_draw,
                        );
                    }

                    // Right 3-wire parallel live dock bus rising from `comp_top` at 45° up-left onto `frame_b`.
                    let gap_r = (comp_top - frame_b).max(8.0 * s);
                    let diag_r = (gap_r * 0.56).clamp(7.0 * s, 16.0 * s);
                    let mut right_foot_c = exit_x + diag_r;
                    let mut right_foot_outer = right_foot_c;
                    for idx in [-1i32, 0, 1] {
                        let off = idx as f32 * sp_c;
                        let is_live = idx == 0 && btn_live;
                        let col = if idx == 0 {
                            [live_col[0], live_col[1], live_col[2], (live_col[3] * 0.58).min(0.56)]
                        } else {
                            live_flank
                        };
                        let w = if idx == 0 {
                            if btn_live { 1.00 * s } else { 0.94 * s }
                        } else {
                            0.80 * s
                        };
                        let glow = if is_live { 0.64 } else { 0.52 };
                        let x_top = exit_x + off;
                        // Exact equidistant down-right 45° miter (`- off * tan(22.5°)`).
                        let y_bend = (comp_top - diag_r - off * miter).max(frame_b + 3.0);
                        let diag_eff = (comp_top - y_bend).max(2.0);
                        let x_foot = (x_top + diag_eff).min(comp_right - 4.0 * s);
                        if idx == 0 {
                            pulse_route.push([x_top, y_bend]);
                            pulse_route.push([x_foot, comp_top]);
                            if comp_right > x_foot + 3.0 {
                                pulse_route.push([comp_right, comp_top]);
                            }
                            if comp_mid_y > comp_top + 2.0 {
                                pulse_route.push([comp_right, comp_mid_y]);
                            }
                        }
                        if riser_draw >= 0.999 {
                            push_seg_ramp(&mut layers, [x_top, frame_b], [x_top, y_bend], col, w, [0.90, 0.88], glow, false, ext_a);
                            push_seg_ramp(&mut layers, [x_top, y_bend], [x_foot, comp_top], col, w, [0.88, 0.90], glow, false, ext_a);
                        } else {
                            let tip = push_chained_segs(
                                &mut layers,
                                &[
                                    ([x_foot, comp_top], [x_top, y_bend], [0.90, 0.88]),
                                    ([x_top, y_bend], [x_top, frame_b], [0.88, 0.90]),
                                ],
                                col,
                                w,
                                glow,
                                false,
                                ext_a,
                                riser_draw,
                            );
                            if idx == 0
                                && let Some(pt) = tip
                            {
                                push_glint(&mut layers, pt, live_rgb, ext_glint * 0.76);
                            }
                        }
                        push_via(&mut layers, [x_top, frame_b], if is_live { col } else { via_col }, if idx == 0 { 1.7 * s } else { 1.3 * s }, bezel_via_a * 0.44);
                        push_via(&mut layers, [x_foot, comp_top], if is_live { col } else { via_col }, if idx == 0 { 1.8 * s } else { 1.3 * s }, anchor_via_a * 0.44);
                        if idx == 0 {
                            right_foot_c = x_foot;
                        }
                        if idx == 1 {
                            right_foot_outer = x_foot;
                        }
                    }

                    // Continuous understated optical bus bar along the top border of the chat box
                    // (`y = comp_top`) bridging the left riser foot and right dock foot, then extending
                    // cleanly to the chat box's right edge (`comp_right`) toward the Orrery composer wires!
                    let bus_bar_col = [wr[0], wr[1], wr[2], 0.48];
                    if right_foot_c > left_foot_c + 4.0 {
                        let mid_x = (left_foot_c + right_foot_c) * 0.5;
                        if bar_draw >= 0.999 {
                            push_seg_ramp(
                                &mut layers,
                                [left_foot_c, comp_top],
                                [right_foot_c, comp_top],
                                bus_bar_col,
                                0.90 * s,
                                [0.82, 0.82],
                                0.55,
                                false,
                                ext_a,
                            );
                        } else {
                            let _ = push_chained_segs(
                                &mut layers,
                                &[([mid_x, comp_top], [left_foot_c, comp_top], [0.82, 0.82])],
                                bus_bar_col,
                                0.90 * s,
                                0.55,
                                false,
                                ext_a,
                                bar_draw,
                            );
                            let _ = push_chained_segs(
                                &mut layers,
                                &[([mid_x, comp_top], [right_foot_c, comp_top], [0.82, 0.82])],
                                bus_bar_col,
                                0.90 * s,
                                0.55,
                                false,
                                ext_a,
                                bar_draw,
                            );
                        }
                    }
                    if comp_right > right_foot_outer + 3.0 {
                        let _ = push_chained_segs(
                            &mut layers,
                            &[([right_foot_outer, comp_top], [comp_right, comp_top], [0.80, 0.34])],
                            [live_col[0], live_col[1], live_col[2], 0.48],
                            0.92 * s,
                            0.58,
                            false,
                            ext_a,
                            bar_draw,
                        );
                    }
                    // Polished sitting position at the composer dock junction (`[right_foot_c, comp_top]`):
                    // sleek micro-pad at rest (NO blown-out 7.5px white flare!), blooming smoothly ONLY
                    // when a reactive setting/dial pulse passes through toward Core!
                    dock_junction_pt = Some([right_foot_c, comp_top]);
                    if btn_live {
                        push_via(&mut layers, [right_foot_c, comp_top], live_col, 2.8 * s, anchor_via_a * 0.22);
                        push_via(&mut layers, [right_foot_c, comp_top], [0.90, 0.98, 1.0, 0.72], 1.4 * s, anchor_via_a * 0.42);
                    }
                } else {
                    // Fallback tall card when no composer is present: quiet 3-wire 45° fading exit.
                    for idx in [-1i32, 0, 1] {
                        let off = idx as f32 * sp;
                        let is_live = idx == 0 && btn_live;
                        let col = if idx == 0 {
                            [live_col[0], live_col[1], live_col[2], (live_col[3] * 0.78).min(0.78)]
                        } else {
                            live_flank
                        };
                        let w = if idx == 0 {
                            if btn_live { 1.12 * s } else { 0.98 * s }
                        } else {
                            0.84 * s
                        };
                        let x0 = exit_x + off;
                        let y1 = frame_b + 20.0 * s - off * miter;
                        let x2 = x0 + 54.0 * s;
                        let y2 = y1 + 54.0 * s;
                        if idx == 0 {
                            pulse_route.push([x0, y1]);
                            pulse_route.push([x2, y2]);
                        }
                        if ext_draw >= 0.999 {
                            push_seg_ramp(&mut layers, [x0, frame_b], [x0, y1], col, w, [0.88, 0.80], if is_live { 0.88 } else { 0.62 }, false, ext_a);
                            push_seg_ramp(&mut layers, [x0, y1], [x2, y2], col, w, [0.80, 0.0], if is_live { 0.78 } else { 0.50 }, false, ext_a);
                        } else {
                            let tip = push_chained_segs(
                                &mut layers,
                                &[
                                    ([x2, y2], [x0, y1], [0.0, 0.80]),
                                    ([x0, y1], [x0, frame_b], [0.80, 0.88]),
                                ],
                                col,
                                w,
                                if is_live { 0.82 } else { 0.55 },
                                false,
                                ext_a,
                                ext_draw,
                            );
                            if idx == 0
                                && let Some(pt) = tip
                            {
                                push_glint(&mut layers, pt, live_rgb, ext_glint * 0.76);
                            }
                        }
                    }
                }

                // Independent concurrent reactive photonic comets: every control change freezes its
                // own launch path & color so rapid clicks/switches flow together without ever cancelling
                // or teleporting an earlier in-flight comet!
                show.pulses.retain(|p| now.saturating_duration_since(p.started_at).as_secs_f32() < card::PULSE);
                if !show.pulses.is_empty() && ext_a > 0.10 {
                    let launch_rgb = if btn_live { live_rgb } else { ct.accent_rgb };
                    for pulse in &mut show.pulses {
                        if pulse.route.is_empty() && pulse_route.len() >= 2 {
                            pulse.route = pulse_route.clone();
                            pulse.rgb = launch_rgb;
                            pulse.junction = dock_junction_pt;
                        }
                        let route = if pulse.route.len() >= 2 {
                            &pulse.route
                        } else {
                            &pulse_route
                        };
                        if route.len() < 2 {
                            continue;
                        }
                        let u = (now.saturating_duration_since(pulse.started_at).as_secs_f32() / card::PULSE)
                            .clamp(0.0, 1.0);
                        let total_len: f32 = route
                            .windows(2)
                            .map(|sg| (sg[1][0] - sg[0][0]).hypot(sg[1][1] - sg[0][1]))
                            .sum();
                        if total_len <= 2.0 {
                            continue;
                        }
                        let head_s = card::ease_out(u) * total_len;
                        let tail_px = (total_len * 0.42).clamp(48.0 * s, 140.0 * s);
                        let env = ((u / 0.10).min(1.0) * ((1.0 - u) / 0.20).min(1.0)).clamp(0.0, 1.0);
                        let comet_rgb = pulse.rgb;
                        let mut acc = 0.0f32;
                        let mut head_pt = route[0];
                        for sg in route.windows(2) {
                            let dx = sg[1][0] - sg[0][0];
                            let dy = sg[1][1] - sg[0][1];
                            let len = dx.hypot(dy);
                            if len < 0.75 {
                                acc += len;
                                continue;
                            }
                            let s0 = acc;
                            let s1 = acc + len;
                            if head_s >= s0 && head_s <= s1 + 0.5 {
                                let f = ((head_s - s0) / len).clamp(0.0, 1.0);
                                head_pt = [sg[0][0] + dx * f, sg[0][1] + dy * f];
                            }
                            let c0 = s0.max(head_s - tail_px);
                            let c1 = s1.min(head_s);
                            if c1 > c0 + 0.5 {
                                let f0 = ((c0 - s0) / len).clamp(0.0, 1.0);
                                let f1 = ((c1 - s0) / len).clamp(0.0, 1.0);
                                let pa = [sg[0][0] + dx * f0, sg[0][1] + dy * f0];
                                let pb = [sg[0][0] + dx * f1, sg[0][1] + dy * f1];
                                let r0 = (1.0 - (head_s - c0) / tail_px).clamp(0.0, 1.0).powf(1.5);
                                let r1 = (1.0 - (head_s - c1) / tail_px).clamp(0.0, 1.0).powf(1.5);
                                push_seg_ramp(
                                    &mut layers,
                                    pa,
                                    pb,
                                    [comet_rgb[0], comet_rgb[1], comet_rgb[2], 0.96],
                                    1.45 * s,
                                    [r0, r1],
                                    2.1,
                                    true,
                                    env * ext_a,
                                );
                            }
                            acc += len;
                        }
                        push_glint(&mut layers, head_pt, comet_rgb, env * 0.95 * ext_a);
                        if let Some(jpt) = pulse.junction {
                            let dist = (head_pt[0] - jpt[0]).hypot(head_pt[1] - jpt[1]);
                            let span = 34.0 * s;
                            if dist < span {
                                let jb = (1.0 - dist / span).powi(2) * env * ext_a;
                                push_via(&mut layers, jpt, [comet_rgb[0], comet_rgb[1], comet_rgb[2], 0.62], (4.2 + 4.4 * jb) * s, jb);
                                push_via(&mut layers, jpt, [0.94, 0.99, 1.0, 0.90], (1.8 + 1.4 * jb) * s, jb);
                            }
                        }
                    }
                }
            }
        }

        // Concept B Rounded Frosted Optical-Glass Containers (`style: 2`):
        // 1. Complete 4-sided rounded SCOPE / OBJECTIVE pill bar (plugs flush into left & right 3-wire bridges)
        if let Some(strip) = card.objective_strip
            && strip.width > 0
            && strip.height > 0
            && choreo.ctrl_alpha > 0.005
        {
            let a = row_arrival(strip.y.saturating_sub(TITLE_ROWS)) * choreo.ctrl_alpha;
            let sx = (content_rect[0] + f32::from(strip.x) * cw - 1.5).round();
            let sy = (content_rect[1] + f32::from(strip.y) * ch - 0.34 * ch - 1.5).round();
            let sw = (f32::from(strip.width) * cw + 3.0).round();
            let sh = (f32::from(strip.height) * ch + 0.68 * ch + 3.0).round();
            if sy + sh < visible + 2.0 && a > 0.005 {
                let mut strip_layer = Layer::new(
                    layers.len() as u64,
                    0,
                    Placement::Pixels([sx, sy, sw, sh]),
                    LayerKind::NotchedFrame {
                        color: [
                            (f32::from(panel[0]) / 255.0 + 0.016).min(1.0),
                            (f32::from(panel[1]) / 255.0 + 0.028).min(1.0),
                            (f32::from(panel[2]) / 255.0 + 0.040).min(1.0),
                            0.84,
                        ],
                        border: [ct.rim_rgb[0], ct.rim_rgb[1], ct.rim_rgb[2], 0.74],
                        shadow: [
                            ct.shadow_rgb[0],
                            ct.shadow_rgb[1],
                            ct.shadow_rgb[2],
                            ct.shadow_strength * 0.78,
                        ],
                        notch_px: 5.5 * s,
                        style: 2,
                    },
                );
                strip_layer.opacity = a;
                layers.push(strip_layer);
            }
        }

        // 2. Rounded Frosted Smoked-Glass Buttons matching Concept B's exact tactile hardware pills
        //    (smoked icy-cyan Approve / Launch, warm smoked-amber Allow, deep smoked-garnet Deny, smoked slate Cancel)
        for btn in &card.buttons {
            let a = row_arrival(btn.rect.y.saturating_sub(TITLE_ROWS)) * choreo.ctrl_alpha;
            let bx = (content_rect[0] + f32::from(btn.rect.x) * cw - 1.5).round();
            let by = (content_rect[1] + f32::from(btn.rect.y) * ch - 0.38 * ch - 1.5).round();
            let bw = (f32::from(btn.rect.width) * cw + 3.0).round();
            let bh = (f32::from(btn.rect.height) * ch + 0.76 * ch + 3.0).round().max(37.0 * s);
            if by + bh < visible + 4.0 && a > 0.005 {
                let (fill, rim, btn_shadow) = if btn.danger {
                    (
                        if btn.focused {
                            [0.195, 0.058, 0.074, 0.94]
                        } else {
                            [0.118, 0.042, 0.054, 0.90]
                        },
                        if btn.focused {
                            [0.96, 0.44, 0.50, 0.96]
                        } else {
                            [0.80, 0.36, 0.42, 0.74]
                        },
                        [0.86, 0.16, 0.24, if btn.focused { (0.45 + ct.shadow_strength * 0.45).min(0.95) } else { ct.shadow_strength * 0.35 }],
                    )
                } else if btn.gold {
                    (
                        if btn.focused {
                            [0.180, 0.132, 0.054, 0.94]
                        } else {
                            [0.108, 0.082, 0.038, 0.90]
                        },
                        if btn.focused {
                            [0.98, 0.80, 0.40, 0.96]
                        } else {
                            [0.82, 0.64, 0.34, 0.74]
                        },
                        [0.84, 0.56, 0.16, if btn.focused { (0.42 + ct.shadow_strength * 0.45).min(0.92) } else { ct.shadow_strength * 0.32 }],
                    )
                } else if btn.primary {
                    (
                        if btn.focused {
                            [
                                (f32::from(panel[0]) / 255.0 * 0.55 + ct.accent_rgb[0] * 0.22).min(1.0),
                                (f32::from(panel[1]) / 255.0 * 0.55 + ct.accent_rgb[1] * 0.22).min(1.0),
                                (f32::from(panel[2]) / 255.0 * 0.55 + ct.accent_rgb[2] * 0.22).min(1.0),
                                0.95,
                            ]
                        } else {
                            [
                                (f32::from(panel[0]) / 255.0 * 0.70 + ct.accent_rgb[0] * 0.12).min(1.0),
                                (f32::from(panel[1]) / 255.0 * 0.70 + ct.accent_rgb[1] * 0.12).min(1.0),
                                (f32::from(panel[2]) / 255.0 * 0.70 + ct.accent_rgb[2] * 0.12).min(1.0),
                                0.90,
                            ]
                        },
                        if btn.focused {
                            [
                                (ct.accent_rgb[0] * 0.75 + 0.25).min(1.0),
                                (ct.accent_rgb[1] * 0.75 + 0.25).min(1.0),
                                (ct.accent_rgb[2] * 0.75 + 0.25).min(1.0),
                                0.98,
                            ]
                        } else {
                            [ct.rim_rgb[0], ct.rim_rgb[1], ct.rim_rgb[2], 0.74]
                        },
                        [
                            ct.shadow_rgb[0],
                            ct.shadow_rgb[1],
                            ct.shadow_rgb[2],
                            if btn.focused { (0.46 + ct.shadow_strength * 0.50).min(0.98) } else { ct.shadow_strength * 0.58 },
                        ],
                    )
                } else {
                    (
                        if btn.focused {
                            [
                                (f32::from(panel[0]) / 255.0 + 0.032).min(1.0),
                                (f32::from(panel[1]) / 255.0 + 0.044).min(1.0),
                                (f32::from(panel[2]) / 255.0 + 0.058).min(1.0),
                                0.94,
                            ]
                        } else {
                            [
                                (f32::from(panel[0]) / 255.0 + 0.014).min(1.0),
                                (f32::from(panel[1]) / 255.0 + 0.020).min(1.0),
                                (f32::from(panel[2]) / 255.0 + 0.028).min(1.0),
                                0.90,
                            ]
                        },
                        if btn.focused {
                            [ct.rim_rgb[0], ct.rim_rgb[1], ct.rim_rgb[2], 0.90]
                        } else {
                            [ct.rim_rgb[0] * 0.80, ct.rim_rgb[1] * 0.80, ct.rim_rgb[2] * 0.80, 0.58]
                        },
                        [
                            ct.shadow_rgb[0],
                            ct.shadow_rgb[1],
                            ct.shadow_rgb[2],
                            if btn.focused { (0.34 + ct.shadow_strength * 0.45).min(0.90) } else { ct.shadow_strength * 0.42 },
                        ],
                    )
                };
                let mut pill = Layer::new(
                    layers.len() as u64,
                    0,
                    Placement::Pixels([bx, by, bw, bh]),
                    LayerKind::NotchedFrame {
                        color: fill,
                        border: rim,
                        shadow: btn_shadow,
                        notch_px: 5.0 * s,
                        style: 2,
                    },
                );
                pill.opacity = a;
                layers.push(pill);
            }
        }

        parts.extend(self.core.layer_parts(layers.iter(), origin, cw, ch, None, time));
        layers.clear();

        let mut text = Vec::new();
        let mut glass = Vec::new();
        if let Some((last, at)) = show.last.as_ref() {
            let u = now.saturating_duration_since(*at).as_secs_f32() / LEAVE;
            if u < 1.0 {
                let a = (1.0 - card::ease_out(u)) * choreo.ctrl_alpha;
                let lift = -card::ease_out(u) * 0.3 * ch;
                self.card_cells(last, content_rect, (cw, ch), |_| (a, lift), visible, &mut text);
            }
        }
        let first = TITLE_ROWS;
        let arrival = |row: u16| row_arrival(row.saturating_sub(first));
        let row_rise = if is_pop { card::POP_ROW_RISE } else { card::ROW_RISE };
        self.card_cells(&card, content_rect, (cw, ch), |row| {
            let p = arrival(row);
            (p * choreo.ctrl_alpha, (1.0 - p) * row_rise * ch)
        }, visible, &mut text);

        if card.buttons.is_empty()
            && let Some(row) = card.cursor.filter(|r| *r < card.area.height)
        {
            let inset = 2.0 * cw;
            let (left, width) = match card.cursor_cols {
                Some((col, cols)) => (f32::from(col) * cw - 0.75 * cw, f32::from(cols) * cw + 1.5 * cw),
                None => (inset - 0.75 * cw, content_rect[2] - 2.0 * inset + 1.5 * cw),
            };
            let target = [f32::from(row) * ch, left, width];
            let dt = now.saturating_duration_since(show.stepped).as_secs_f32();
            let pill = match show.pill {
                Some(was) => std::array::from_fn(|i| card::glide(was[i].0, was[i].1, target[i], dt)),
                None => target.map(|at| (at, 0.0)),
            };
            show.pill = Some(pill);
            let [(at, _), (left, _), (width, _)] = pill;
            let p = arrival(row);
            let a = p * choreo.ctrl_alpha;
            let (x, w) = (content_rect[0] + left, width);
            let y = content_rect[1] + at - 0.1 * ch;
            if y + ch < visible && a > 0.005 {
                let h_pill = ch * 1.2;
                let line_px = s.round().max(1.0);
                let ar = ct.accent_rgb;
                let sr = ct.shadow_rgb;
                // Theme-harmonized frosted glass focus pill + dual-pole top catchlight / bottom shadow hairline.
                glass.push(Instance::solid(x, y, w, h_pill, [ar[0] * 0.12 * a, ar[1] * 0.12 * a, ar[2] * 0.12 * a, 0.28 * a]));
                glass.push(Instance::solid(x, y, w, line_px, [ar[0] * 0.82 * a, ar[1] * 0.82 * a, ar[2] * 0.82 * a, 0.38 * a]));
                glass.push(Instance::solid(x, (y + h_pill - line_px).round(), w, line_px, [sr[0] * 0.85 * a, sr[1] * 0.85 * a, sr[2] * 0.85 * a, (0.24 + 0.26 * ct.shadow_strength) * a]));
                let bar = (2.0 * s).round().max(2.0);
                glass.push(Instance::solid(x, y + 0.12 * ch, bar, h_pill - 0.24 * ch, [ar[0] * 0.94 * a, ar[1] * 0.94 * a, ar[2] * 0.94 * a, 0.94 * a]));
            }
        } else {
            show.pill = None;
        }
        show.stepped = now;

        // Title rule is now drawn seamlessly as part of the Concept B Motherboard Dock
        // GPU layer above (continuous with the external 3-wire buses & manifold forks).

        // SCOPE / OBJECTIVE rounded optical-glass bar & Concept B rounded frosted buttons
        // are now rendered as GPU SDF `NotchedFrame { style: 2 }` layers above so every corner
        // is silk-smooth antialiased and 4-sided complete!

        // Subtle optical bay header/footer hairlines & focus specular glow for Chronometer dials
        // (zero interior fill over the Chronometer Arc so the GPU dial glows unobstructed).
        for dial in &card.dials {
            let a = arrival(dial.bay.y) * choreo.ctrl_alpha;
            let bx = (content_rect[0] + f32::from(dial.bay.x) * cw).round();
            let by = (content_rect[1] + f32::from(dial.bay.y) * ch - 0.18 * ch).round();
            let bw = (f32::from(dial.bay.width) * cw).round();
            let bh = (f32::from(dial.bay.height) * ch + 0.36 * ch).round();
            let line_px = s.round().max(1.0);
            if by + bh < visible && a > 0.005 {
                let ar = ct.accent_rgb;
                let rr = ct.rim_rgb;
                if dial.focused {
                    glass.push(Instance::solid(bx, by, bw, line_px, [ar[0] * a, ar[1] * a, ar[2] * a, 0.84 * a]));
                    glass.push(Instance::solid(bx, by + bh - line_px, bw, line_px, [ct.shadow_rgb[0] * a, ct.shadow_rgb[1] * a, ct.shadow_rgb[2] * a, (0.34 + 0.24 * ct.shadow_strength) * a]));
                } else {
                    glass.push(Instance::solid(bx, by, bw, line_px, [rr[0] * 0.65 * a, rr[1] * 0.65 * a, rr[2] * 0.65 * a, 0.24 * a]));
                    glass.push(Instance::solid(bx, by + bh - line_px, bw, line_px, [rr[0] * 0.56 * a, rr[1] * 0.56 * a, rr[2] * 0.56 * a, 0.14 * a]));
                }
            }
        }

        if let Some(row) = card.field.filter(|r| *r < card.area.height) {
            let a = arrival(row) * choreo.ctrl_alpha;
            let y = (content_rect[1] + (f32::from(row) + 1.15) * ch).round();
            if y < visible && a > 0.005 {
                let fx0 = (content_rect[0] + 3.0 * cw).round();
                let fw = (content_rect[2] - 6.0 * cw).max(0.0);
                let fh = s.round().max(1.0);
                let pin = (2.0 * s).round().max(2.0);
                let rr = ct.rim_rgb;
                let ar = ct.accent_rgb;
                glass.push(Instance::solid(fx0, y, fw, fh, [rr[0] * 0.74 * a, rr[1] * 0.74 * a, rr[2] * 0.74 * a, 0.38 * a]));
                glass.push(Instance::solid(fx0, (y - (pin - fh) * 0.5).round(), pin, pin, [ar[0] * a, ar[1] * a, ar[2] * a, 0.56 * a]));
                glass.push(Instance::solid((fx0 + fw - pin).max(fx0), (y - (pin - fh) * 0.5).round(), pin, pin, [ar[0] * a, ar[1] * a, ar[2] * a, 0.56 * a]));
            }
        }

        if card.busy && gone.is_none() {
            let span = placed[2] * 0.22;
            let travel = placed[2] - 2.0 * card_tile(s).0 as f32;
            let u = (t / 1.6).fract();
            let head = placed[0] + card_tile(s).0 as f32 + card::ease_in_out(u) * travel;
            let y = (placed[1] + placed[3]).round();
            for i in 0..24 {
                let f = i as f32 / 24.0;
                let x = head - span * f;
                if x < placed[0] + card_tile(s).0 as f32 {
                    break;
                }
                let a = (1.0 - f).powi(2) * 0.85 * k;
                glass.push(Instance::solid(x, y, span / 24.0 + 0.5, s.round().max(1.0), [ct.accent_rgb[0] * a, ct.accent_rgb[1] * a, ct.accent_rgb[2] * a, a]));
            }
        }
        parts.push((Draw::Atlas, glass));
        parts.push((Draw::Atlas, text));

        let title_dur = if is_pop { 0.22 } else { 0.34 };
        let title_slide_px = if is_pop { 6.0 * s } else { 12.0 * s };
        for (i, (id, (w, h), since)) in show.titles.iter().enumerate() {
            let (w, h) = (*w as f32, *h as f32);
            let raw_u = now.saturating_duration_since(*since).as_secs_f32() / title_dur;
            let u = if is_pop { card::ease_out_quint(raw_u) } else { card::ease_out(raw_u) };
            let leaving = i > 0 || show.title.trim().is_empty();
            let (a, slide) = if leaving {
                (1.0 - card::ease_out(now.saturating_duration_since(show.changed).as_secs_f32() / LEAVE), 0.0)
            } else {
                (u, (1.0 - u) * title_slide_px)
            };
            if a <= 0.0 || (!leaving && signed(now, *since) < 0.0) {
                continue;
            }
            let x = content_rect[0] + 3.0 * cw + slide;
            let y = content_rect[1] + 1.15 * ch;
            if y + h > visible {
                continue;
            }
            let room = content_rect[2] - 6.0 * cw;
            let mut layer = Layer::new(layers.len() as u64, 0, Placement::Pixels([x.round(), y.round(), w.min(room), h]), LayerKind::PicturePart(*id, [0.0, 0.0, w.min(room), h]));
            layer.opacity = a * choreo.ctrl_alpha;
            if layer.opacity > 0.005 {
                layers.push(layer);
            }
        }

        let px = squire::pixel(s);
        let [sw, sh] = squire::size(px);
        let seat_x = (rect[2] - sw - 5.0 * cw).max(0.0);
        let settled = [rect[0], rect[1], rect[2], rect[3]];
        let pose = match (entrance, gone) {
            (_, Some(g)) => Some(squire::exit(g, [placed[0], placed[1], placed[2], placed[3]], seat_x + g * 300.0 * s, px)),
            (Entrance::Kick, None) if t < squire::INTRO_END => Some(squire::follow(t, settled, seat_x, px, s, 0)),
            (Entrance::Title, None) if t < card::WALK.0 => None,
            (Entrance::Title, None) if t < card::WALK.1 => {
                let u = card::ease_in_out(card::span(t, card::WALK));
                let from = rect[0] - sw;
                let step = if ((t / 0.08) as u32) % 2 == 0 { squire::Frame::StepA } else { squire::Frame::StepB };
                Some(squire::Pose { at: [from + (rect[0] + seat_x - from) * u, line_y - sh], frame: step, left: false })
            }
            (Entrance::Title, None) if t < card::UNFOLD.0 + 0.15 => {
                Some(squire::Pose { at: squire::roof_stand(settled, seat_x, px), frame: squire::Frame::Stand, left: true })
            }
            _ => Some(card_knight(
                show.knight,
                now,
                settled,
                seat_x,
                px,
                s,
                self.card_squire_clip.as_deref(),
            )),
        };
        if self.card_squire_identity.is_some() && card_squire_enabled() {
            if let Some(pose) = pose {
                let close_dur = card::close_duration(entrance);
                let opacity = gone.map_or(1.0, |g| 1.0 - card::span(g, (0.0, close_dur)));
                let mut layer = squire::layer(layers.len() as u64, CARD_SQUIRE, pose, px, opacity);
                layer.id = layers.len() as u64;
                layers.push(layer);
            }
        }
        parts.extend(self.core.layer_parts(layers.iter(), origin, cw, ch, None, time));
        parts
    }

    fn card_cells(
        &mut self,
        card: &Card,
        rect: [f32; 4],
        (cw, ch): (f32, f32),
        place: impl Fn(u16) -> (f32, f32),
        visible: f32,
        out: &mut Vec<Instance>,
    ) {
        let area = card.area;
        for row in 0..area.height {
            let (alpha, dy) = place(row);
            if alpha <= 0.002 {
                continue;
            }
            let yy = rect[1] + f32::from(row) * ch + dy;
            if yy + ch > visible + 0.5 {
                continue;
            }
            let mut col = 0;
            while col < area.width {
                let cell = &card.buffer[(col, row)];
                let span = crate::backend::symbol_width(cell.symbol()).clamp(1, 2).min(usize::from(area.width - col));
                let xx = rect[0] + f32::from(col) * cw;
                if let Color::Rgb(..) = cell.bg {
                    let bg = self.rgb(cell.bg, card.theme.map(|ct| ct.panel_rgb).or(card.panel_rgb).unwrap_or(CARD_PANEL));
                    out.push(Instance::solid(xx, yy, span as f32 * cw, ch, premultiply(bg, 0.9 * alpha)));
                }
                if !cell.symbol().trim().is_empty() && !cell.modifier.contains(Modifier::HIDDEN) {
                    let mut style = 0;
                    if cell.modifier.contains(Modifier::BOLD) {
                        style |= BOLD;
                    }
                    if cell.modifier.contains(Modifier::ITALIC) {
                        style |= ITALIC;
                    }
                    let fg = self.rgb(cell.fg, [176, 180, 188]);
                    let sym = cell.symbol();
                    let sb = sym.as_bytes();
                    let sblen = sb.len();
                    let sb0 = if sblen == 0 { 0 } else { sb[0] };
                    if let Some(entry) = self.glyph(sym, style, span as u8, sblen, sb0) {
                        let dim = if cell.modifier.contains(Modifier::DIM) { 0.6 } else { 1.0 };
                        out.push(Instance {
                            rect: [xx + entry.left, yy + entry.top, entry.uv[2], entry.uv[3]],
                            uv: entry.uv,
                            color: premultiply(fg, dim * alpha),
                            kind: if entry.colored { COLOR } else { MASK },
                            ..Zeroable::zeroed()
                        });
                    }
                }
                col += span as u16;
            }
        }
    }
}

fn card_squire_picture(clip: &crate::ShowcaseSquireClip) -> graphics::Picture {
    clip.picture(None, CARD_SQUIRE)
}

#[cfg(test)]
mod squire_clip_tests {
    use super::*;

    #[test]
    fn card_sheet_uses_the_live_resource_pixels() {
        let mut palette = vec![[0, 0, 0]; 12];
        palette[1] = [71, 113, 197];
        let clip = crate::ShowcaseSquireClip {
            palette,
            frames: (0..9).map(|_| vec![1; 320]).collect(),
            idle: vec![crate::ShowcaseClipStep { frame: 5, millis: 4_500 }],
            wave: vec![crate::ShowcaseClipStep { frame: 8, millis: 1_000 }],
            card: None,
        };
        let picture = card_squire_picture(&clip);
        assert_eq!(picture.id, CARD_SQUIRE);
        assert_eq!((picture.width, picture.height), (144, 40));
        assert!(picture.rgba.chunks_exact(4).any(|pixel| pixel == [71, 113, 197, 255]));
    }

    #[test]
    fn card_idle_and_wave_frames_follow_the_module_clip() {
        let mut clip = crate::ShowcaseSquireClip {
            palette: vec![[0, 0, 0]; 12],
            frames: (0..9).map(|_| vec![0; 320]).collect(),
            idle: vec![crate::ShowcaseClipStep { frame: 2, millis: 90 }],
            wave: vec![crate::ShowcaseClipStep { frame: 8, millis: 90 }],
            card: None,
        };
        assert_eq!(clip_frame(Some(&clip), false, 0.0), squire::Frame::StepB);
        assert_eq!(clip_frame(Some(&clip), true, 0.0), squire::Frame::SitWave);
        clip.idle[0].frame = 7;
        assert_eq!(clip_frame(Some(&clip), false, 0.0), squire::Frame::SitSwing);
    }
    #[test]
    fn pop_choreography_stages_sequence_and_settle_identically_to_steady_state() {
        let rect = [200.0, 150.0, 720.0, 360.0];
        // Early Stage 1 (t = 0.04s): external circuits drawing in, glass housing not yet visible.
        let s1 = PopChoreo::evaluate(Entrance::Pop, None, 0.04, 1.0, rect);
        assert!(s1.ext_draw > 0.3 && s1.ext_draw < 0.9);
        assert!(s1.ext_alpha > 0.7);
        assert!(s1.ext_glint > 0.2);
        assert_eq!(s1.frame_alpha, 0.0);
        assert_eq!(s1.ctrl_alpha, 0.0);
        assert_eq!(s1.dial_sweep, 0.0);

        // Mid Stage 2 (t = 0.13s): housing expanding outward from thin borderline, sacred lattice blooming.
        let s2 = PopChoreo::evaluate(Entrance::Pop, None, 0.13, 1.0, rect);
        assert!(s2.ext_draw > 0.95);
        assert!(s2.frame_alpha > 0.7 && s2.scale > 0.985 && s2.scale < 1.0);
        assert!(s2.unfold > 0.15 && s2.unfold < 0.85);
        assert!(s2.sacred_alpha > 0.0 && s2.sacred_alpha < 0.5);
        assert!(s2.inner_draw > 0.0 && s2.inner_draw < 0.7);

        // Stage 3 (t = 0.22s): dials actively sweeping, focus trace energizing.
        let s3 = PopChoreo::evaluate(Entrance::Pop, None, 0.22, 1.0, rect);
        assert_eq!(s3.ext_draw, 1.0);
        assert_eq!(s3.ext_glint, 0.0);
        assert!(s3.dial_sweep > 0.5 && s3.dial_sweep < 0.99);
        assert!(s3.focus_draw > 0.5 && s3.focus_draw < 1.0);

        // Settled steady state (t >= POP): EVERY parameter strictly at steady-state unity!
        let settled = PopChoreo::evaluate(Entrance::Pop, None, card::POP, 1.0, rect);
        assert_eq!(settled.scale, 1.0);
        assert_eq!(settled.dy_px, 0.0);
        assert_eq!(settled.veil, 1.0);
        assert_eq!(settled.ext_draw, 1.0);
        assert_eq!(settled.ext_alpha, 1.0);
        assert_eq!(settled.ext_glint, 0.0);
        assert_eq!(settled.frame_alpha, 1.0);
        assert_eq!(settled.sacred_alpha, 1.0);
        assert_eq!(settled.inner_draw, 1.0);
        assert_eq!(settled.inner_alpha, 1.0);
        assert_eq!(settled.ctrl_alpha, 1.0);
        assert_eq!(settled.dial_sweep, 1.0);
        assert_eq!(settled.focus_draw, 1.0);
        assert_eq!(settled.focus_alpha, 1.0);

        // Pop-out start (g = 0.0): seamless continuity from settled.
        let o0 = PopChoreo::evaluate(Entrance::Pop, Some(0.0), 1.0, 1.0, rect);
        assert_eq!(o0.scale, 1.0);
        assert_eq!(o0.frame_alpha, 1.0);
        assert_eq!(o0.ext_draw, 1.0);

        // Pop-out early (g = 0.045s): external PCB dock buses smoothly retract BEFORE frame collapses.
        let oearly = PopChoreo::evaluate(Entrance::Pop, Some(0.045), 1.0, 1.0, rect);
        assert!(oearly.ext_draw > 0.2 && oearly.ext_draw < 0.85);
        assert!(oearly.ext_alpha > 0.7);
        assert!(oearly.unfold > 0.95);

        // Pop-out mid (g = 0.12s): controls & wires cleared cleanly, housing compressing into razor borderline.
        let omid = PopChoreo::evaluate(Entrance::Pop, Some(0.12), 1.0, 1.0, rect);
        assert_eq!(omid.ctrl_alpha, 0.0);
        assert_eq!(omid.ext_alpha, 0.0);
        assert!(omid.frame_alpha > 0.15 && omid.frame_alpha < 0.75);
        assert!(omid.scale < 1.0 && omid.scale > 0.974);
        assert!(omid.unfold > 0.04 && omid.unfold < 0.85);

        // Pop-out end (g = POP_CLOSE): fully extinguished and compressed to borderline.
        let oend = PopChoreo::evaluate(Entrance::Pop, Some(card::POP_CLOSE), 1.0, 1.0, rect);
        assert_eq!(oend.frame_alpha, 0.0);
        assert!(oend.unfold <= 0.04);
        assert_eq!(oend.ext_draw, 0.0);
        assert_eq!(oend.ext_alpha, 0.0);
        assert_eq!(oend.veil, 0.0);
    }
}

#[derive(Clone, Copy, Debug)]
struct PopChoreo {
    scale: f32,
    dy_px: f32,
    unfold: f32,
    dx: f32,
    pivot: [f32; 2],
    veil: f32,
    ext_draw: f32,
    ext_alpha: f32,
    ext_glint: f32,
    frame_alpha: f32,
    sacred_alpha: f32,
    inner_draw: f32,
    inner_alpha: f32,
    ctrl_alpha: f32,
    dial_sweep: f32,
    focus_draw: f32,
    focus_alpha: f32,
}

impl PopChoreo {
    fn evaluate(entrance: Entrance, gone: Option<f32>, t: f32, s: f32, rect: [f32; 4]) -> Self {
        let center = [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0];
        if entrance == Entrance::Pop {
            if let Some(g) = gone {
                // Stage 1 close (0.00..0.09s): controls & live signal wire extinguish + external
                // motherboard buses retract cleanly BEFORE the optical chamber begins collapsing,
                // guaranteeing zero stray wire stubs peeking off the shrinking bottom bezel!
                let focus_u = card::span(g, (0.00, 0.065));
                let ret_u = card::span(g, (0.00, 0.085));
                let ext_draw = 1.0 - card::ease_in_out(ret_u);
                // Stage 2 close (0.04..0.19s): smoked glass chamber compresses symmetrically down
                // into a razor-thin horizontal centerline borderline (`unfold: 1.0 -> 0.03`), then
                // fades cleanly out along the horizontal horizon seam (`0.15..POP_CLOSE`).
                let compress_u = card::ease_in_out(card::span(g, (0.04, 0.19)));
                let frame_u = card::ease_in_out(card::span(g, (0.06, 0.20)));
                return Self {
                    scale: 1.0 - 0.018 * compress_u,
                    dy_px: 0.0,
                    unfold: (1.0 - 0.97 * compress_u).clamp(0.03, 1.0),
                    dx: 0.0,
                    pivot: center,
                    veil: 1.0 - card::ease_in_out(card::span(g, (0.02, card::POP_CLOSE))),
                    ext_draw,
                    ext_alpha: (1.0 - card::span(g, (0.06, 0.095))).clamp(0.0, 1.0),
                    ext_glint: (ret_u * std::f32::consts::PI).sin().max(0.0) * 0.65,
                    frame_alpha: 1.0 - frame_u,
                    sacred_alpha: 1.0 - card::ease_out(card::span(g, (0.01, 0.095))),
                    inner_draw: 1.0,
                    inner_alpha: 1.0 - card::ease_out(card::span(g, (0.00, 0.075))),
                    ctrl_alpha: 1.0 - card::ease_out(card::span(g, (0.00, 0.075))),
                    dial_sweep: 1.0 - 0.22 * card::ease_in_cubic(card::span(g, (0.00, 0.08))),
                    focus_draw: 1.0 - 0.45 * card::ease_in_cubic(focus_u),
                    focus_alpha: 1.0 - card::ease_out(focus_u),
                };
            }
            if t >= card::POP {
                return Self {
                    scale: 1.0,
                    dy_px: 0.0,
                    unfold: 1.0,
                    dx: 0.0,
                    pivot: center,
                    veil: 1.0,
                    ext_draw: 1.0,
                    ext_alpha: 1.0,
                    ext_glint: 0.0,
                    frame_alpha: 1.0,
                    sacred_alpha: 1.0,
                    inner_draw: 1.0,
                    inner_alpha: 1.0,
                    ctrl_alpha: 1.0,
                    dial_sweep: 1.0,
                    focus_draw: 1.0,
                    focus_alpha: 1.0,
                };
            }
            let ext_u = card::span(t, (0.00, 0.15));
            let glass_e = card::ease_in_out(card::span(t, (0.05, 0.26)));
            return Self {
                scale: 0.982 + 0.018 * glass_e,
                dy_px: 0.0,
                // Sleek optical expansion outward from a razor-thin luminous borderline.
                unfold: (0.035 + 0.965 * glass_e).clamp(0.035, 1.0),
                dx: 0.0,
                pivot: center,
                veil: card::ease_out_quint(card::span(t, (0.00, 0.22))),
                ext_draw: card::ease_out_quint(ext_u),
                ext_alpha: card::ease_out(card::span(t, (0.00, 0.05))),
                ext_glint: (ext_u * std::f32::consts::PI).sin().max(0.0)
                    * (1.0 - card::span(t, (0.13, 0.18))),
                frame_alpha: card::ease_out(card::span(t, (0.05, 0.17))),
                sacred_alpha: card::ease_in_out(card::span(t, (0.10, 0.30))),
                inner_draw: card::ease_out_quint(card::span(t, (0.12, 0.28))),
                inner_alpha: card::ease_out(card::span(t, (0.12, 0.22))),
                ctrl_alpha: card::ease_out(card::span(t, (0.12, 0.26))),
                dial_sweep: card::ease_out_quint(card::span(t, (0.15, 0.35))),
                focus_draw: card::ease_out_quint(card::span(t, (0.16, 0.33))),
                focus_alpha: card::ease_out(card::span(t, (0.16, 0.25))),
            };
        }

        let (scale, k, unfold, dx, pivot) = match (entrance, gone) {
            (_, Some(g)) => {
                let u = card::ease_out(g / card::CLOSE);
                (1.0 - 0.015 * u, 1.0 - u, 1.0, 0.0, center)
            }
            (Entrance::Kick, None) if t < squire::IMPACT => {
                (0.9, 0.3 * (t / 0.15).min(1.0), 1.0, 0.0, [rect[0], rect[1] + rect[3]])
            }
            (Entrance::Kick, None) => {
                let u = ((t - squire::IMPACT) / 0.3).min(1.0);
                let shake = 3.0 * s * (u * 45.0).sin() * (1.0 - u) * (1.0 - u);
                (0.9 + 0.1 * card::ease_out_back(u), 0.3 + 0.7 * (u * 2.5).min(1.0), 1.0, shake, [rect[0], rect[1] + rect[3]])
            }
            (Entrance::Title, None) => {
                let u = card::span(t, card::UNFOLD);
                (1.0, (u * 3.0).min(1.0), card::ease_in_out(u), 0.0, [rect[0], rect[1]])
            }
            (Entrance::Pop, None) => unreachable!(),
        };
        let veil = match gone {
            Some(g) => 1.0 - card::span(g, (0.0, card::CLOSE)),
            None => card::ease_out(t / 0.35),
        };
        Self {
            scale,
            dy_px: 0.0,
            unfold,
            dx,
            pivot,
            veil,
            ext_draw: 1.0,
            ext_alpha: k,
            ext_glint: 0.0,
            frame_alpha: k,
            sacred_alpha: k,
            inner_draw: 1.0,
            inner_alpha: k,
            ctrl_alpha: k,
            dial_sweep: 1.0,
            focus_draw: 1.0,
            focus_alpha: k,
        }
    }
}

fn card_squire_enabled() -> bool {
    static SHOW_CARD_SQUIRE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    cfg!(test)
        || *SHOW_CARD_SQUIRE.get_or_init(|| {
            std::env::var("ANGEL_CARD_SQUIRE").is_ok_and(|v| v == "1")
        })
}

#[allow(clippy::too_many_arguments)]
fn film_layer(film: &Film, id: u64, rect: [f32; 4], (cw, ch): (f32, f32), p: f32, k: f32, visible: f32, t: f32) -> Option<Layer> {
    let a = p * k * if film.once { 1.0 } else { card::ease_out(t / FILM_IN) };
    if a <= 0.002 {
        return None;
    }
    let at = film.at;
    let x = rect[0] + f32::from(at.x) * cw;
    let y = rect[1] + f32::from(at.y) * ch + (1.0 - p) * card::ROW_RISE * ch;
    let (w, h) = (f32::from(at.width) * cw, f32::from(at.height) * ch);
    let shown = (visible - y).min(h);
    if shown < 1.0 || w < 1.0 {
        return None;
    }
    let [sx, sy, sw, sh] = film.source(film.frame_at(t));
    let source = [sx, sy, sw, sh * shown / h];
    let mut layer = Layer::new(id, 0, Placement::Pixels([x.round(), y.round(), w.round(), shown.round()]), LayerKind::PicturePart(film.sheet.id, source));
    layer.opacity = a;
    Some(layer)
}

fn signed(now: Instant, at: Instant) -> f32 {
    now.saturating_duration_since(at).as_secs_f32() - at.saturating_duration_since(now).as_secs_f32()
}

fn words_start(show: &CardShow) -> Instant {
    let entered = show.came + std::time::Duration::from_secs_f32(card::words_from(show.card.entrance));
    entered.max(show.page_at)
}

fn cells(area: ratatui_core::layout::Rect) -> [f32; 4] {
    [f32::from(area.x), f32::from(area.y), f32::from(area.width), f32::from(area.height)]
}

fn card_place(show: &CardShow, now: Instant) -> [f32; 4] {
    let (from, to, at) = show.place;
    let u = card::ease_in_out(now.saturating_duration_since(at).as_secs_f32() / card::RESIZE);
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * u)
}

fn card_knight(
    knight: (Knight, Instant),
    now: Instant,
    rect: [f32; 4],
    seat_x: f32,
    px: f32,
    s: f32,
    clip: Option<&crate::ShowcaseSquireClip>,
) -> squire::Pose {
    let (mood, since) = knight;
    let t = now.saturating_duration_since(since).as_secs_f32();
    let state = match mood {
        Knight::Sit => "sit",
        Knight::Wave => "wave",
        Knight::Present => "present",
        Knight::Guard => "guard",
        Knight::Busy => "busy",
        Knight::Oops => "oops",
        Knight::Cheer => "cheer",
    };
    if let Some(clip) = clip
        && let Some(motion) = &clip.card
        && let Some(sample) = motion.sample(state, t, &clip.idle, &clip.wave)
    {
        let anchor = match sample.anchor {
            crate::card_motion::Anchor::Seat => squire::seat(rect, seat_x, px),
            crate::card_motion::Anchor::Stand => squire::roof_stand(rect, seat_x, px),
        };
        return squire::Pose {
            at: [
                anchor[0] + sample.offset[0] * s,
                anchor[1] + sample.offset[1] * s,
            ],
            frame: squire::Frame::from_index(sample.frame),
            left: sample.left,
        };
    }
    squire::Pose {
        at: squire::seat(rect, seat_x, px),
        frame: clip_frame(clip, mood == Knight::Wave, t),
        left: false,
    }
}

fn clip_frame(clip: Option<&crate::ShowcaseSquireClip>, waving: bool, elapsed: f32) -> squire::Frame {
    let Some(clip) = clip else { return squire::Frame::Sit };
    let steps = if waving { &clip.wave } else { &clip.idle };
    let (frame, _) = crate::ShowcaseSquireClip::frame_at(steps, elapsed, true);
    squire::Frame::from_index(frame)
}

fn card_tile(s: f32) -> (u32, u32) {
    // Crisp architectural square-cornered optical glass frame (zero rounded bloat)
    // matching angelX's Concept J / Omarchy tiled glass tablet grammar.
    let corner_span = (8.0 * s).round().max(6.0);
    let shadow = (2.0 * s).round().max(2.0);
    let corner = (shadow + corner_span) as u32;
    (corner, 2 * corner + CARD_MIDDLE)
}

fn card_frame_picture(s: f32, panel: [u8; 3]) -> graphics::Picture {
    let shadow = (2.0 * s).round().max(2.0);
    let (_, side) = card_tile(s);
    let n = side as usize;
    let mut rgba = vec![0u8; n * n * 4];
    let min_i = shadow as usize;
    let max_i = n.saturating_sub(min_i + 1);
    let tick_len = (5.0 * s).round().max(4.0) as usize;

    for py in 0..n {
        for px in 0..n {
            let inside = px >= min_i && px <= max_i && py >= min_i && py <= max_i;
            if !inside {
                continue;
            }
            let d_left = px - min_i;
            let d_right = max_i - px;
            let d_top = py - min_i;
            let d_bot = max_i - py;
            let on_edge = d_left == 0 || d_right == 0 || d_top == 0 || d_bot == 0;
            let on_inner = (d_left == 1 || d_right == 1 || d_top == 1 || d_bot == 1) && !on_edge;
            let near_corner = (d_left <= tick_len || d_right <= tick_len)
                && (d_top <= tick_len || d_bot <= tick_len);

            let (edge_rgb, edge_a) = if on_edge {
                if d_top == 0 {
                    // Machined top-edge optical glass specular catchlight.
                    (CARD_TOP_SPEC_RGB, if near_corner { 0.66 } else { 0.50 })
                } else if near_corner {
                    // Delicate architectural corner registration ticks.
                    (CARD_TOP_SPEC_RGB, 0.56)
                } else {
                    (CARD_EDGE_RGB, CARD_EDGE)
                }
            } else if on_inner && d_top == 1 {
                // Subtle inner optical bevel refraction just inside the top rim.
                (CARD_EDGE_RGB, 0.14)
            } else {
                (CARD_EDGE_RGB, 0.0)
            };

            let fill = if panel[2] < 10 { 0.975 } else { CARD_GLASS };
            let a = edge_a + fill * (1.0 - edge_a);
            let o = (py * n + px) * 4;
            if a > 0.0 {
                for c in 0..3 {
                    let v = (edge_rgb[c] * edge_a + f32::from(panel[c]) * fill * (1.0 - edge_a)) / a;
                    rgba[o + c] = v.round().clamp(0.0, 255.0) as u8;
                }
                rgba[o + 3] = (a * 255.0).round() as u8;
            }
        }
    }
    graphics::Picture { id: CARD_FRAME, width: side, height: side, rgba, cols: 0, rows: 0 }
}

#[cfg(test)]
mod card_motion_tests {
    use super::*;
    include!("card_motion_tests.rs");
}
