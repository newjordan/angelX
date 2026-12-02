//! The Keep's work by hand, drawn (the Works, `rules::hands`): Bomrekedan's
//! teachers in the bailey, the outcrop with its pile of rough blocks, the
//! mortar tub, the tracing floor, the pegged course with the stone about to
//! be set hanging over it, and over each knight at a job its gauge: the ring
//! closing on the beat, the plumb bob and the level's bubble. In the flat
//! view they are stamped on the ground's picture; in 3D they stand up as
//! figures among the stones.
//!
//! Also the trade plate in the view's corner: the knight's trade, how far
//! they are in it, what is here to do and the chain's stock.

use super::*;
use crate::rules::hands::{self, Carry, Grade, Meter};
use crate::rules::trades::{self, Rank, SCHOOLS, Trade};
use crate::world::works;

struct Put<'a> {
    over: &'a mut Img,
    figures: Option<&'a mut Vec<Figure>>,
    origin: (i32, i32),
    view: (i32, i32),
}

impl Put<'_> {
    fn seen(&self, (ax, ay): (i32, i32), slack: i32) -> bool {
        let (fx, fy) = (ax - self.origin.0, ay - self.origin.1);
        fx > -slack && fy > -slack - 60 && fx < self.view.0 + slack && fy < self.view.1 + slack + 60
    }

    fn stand(&mut self, im: &Img, (ax, ay): (i32, i32), shadow: bool, lift: i32, bias: f32) {
        if !self.seen((ax, ay), 40) {
            return;
        }
        let (fx, fy) = (ax - self.origin.0, ay - self.origin.1);
        match self.figures.as_deref_mut() {
            Some(figures) => {
                let mut img = Img::new(im.w + 4, im.h + 3);
                if shadow {
                    img.ellipse(img.w as f32 / 2.0, im.h as f32 - 0.5, im.w as f32 / 3.0, 1.6, 'k');
                }
                img.stamp(im, 2, 0);
                figures.push(Figure {
                    img,
                    x: ax - im.w / 2 - 2,
                    y: ay - im.h,
                    frac: (0.0, 0.0),
                    depth: ay as f32 / UNIT + bias,
                    height: lift as f32,
                    additive: false,
                    bodies: Vec::new(),
                    foe: false,
                    paints: Vec::new(),
                });
            }
            None => {
                if shadow {
                    self.over.ellipse(fx as f32, fy as f32, im.w as f32 / 3.0, 1.6, 'k');
                }
                self.over.stamp(im, fx - im.w / 2, fy - im.h + 1 - lift);
            }
        }
    }

    fn lay(&mut self, im: &Img, (ax, ay): (i32, i32)) {
        if self.seen((ax, ay), 60) {
            self.over.stamp(im, ax - self.origin.0, ay - self.origin.1);
        }
    }
}

fn teacher(q: &crate::rules::questline::Questline, cloak: char) -> Img {
    let body = kit::villager(0, false).recolor(&[('U', cloak)]);
    let rows: Vec<&str> = q.art.iter().map(String::as_str).collect();
    let icon = Img::from_rows(&rows);
    let (cloth_w, cloth_h) = (icon.w + 2, icon.h + 3);
    let pole = cloth_h + 9;
    let mut im = Img::new(body.w + cloth_w + 3, body.h.max(pole));
    im.stamp(&body, 0, im.h - body.h);
    let px = body.w + 1;
    im.rect(px, im.h - pole, 1, pole, 'r');
    im.rect(px + 1, im.h - pole, cloth_w, cloth_h, 'T');
    im.frame(px + 1, im.h - pole, cloth_w, cloth_h, 'o');
    im.stamp(&icon, px + 2, im.h - pole + 1);
    im
}

const CLOAKS: [char; 7] = ['S', 'R', 'g', '[', 'u', ']', 'C'];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum StonePic {
    Face,
    Bricks(crate::world::materials::Stone),
}

fn stone_pic(p: StonePic) -> Img {
    use crate::render::stack_art::stone;
    use crate::world::materials::Stone;
    thread_local! {
        static PICS: std::cell::RefCell<std::collections::HashMap<StonePic, Img>> = std::cell::RefCell::new(std::collections::HashMap::new());
    }
    PICS.with(|pics| {
        pics.borrow_mut()
            .entry(p)
            .or_insert_with(|| {
                let stack = match p {
                    StonePic::Face => stone::quarry_face(Stone::Limestone, 1),
                    StonePic::Bricks(s) => stone::bricks(s, 1),
                };
                let (mut im, _) = stack.render(crate::render::stack::View { yaw: 0.0, pitch: 0.8, scale: 1.0 });
                stone::soft_outline(&mut im);
                im
            })
            .clone()
    })
}

fn tub(fill: u32) -> Img {
    let mut im = Img::new(14, 14);
    im.rect(1, 4, 12, 9, 'r');
    im.rect(1, 4, 12, 1, 'o');
    im.rect(1, 8, 12, 1, 'B');
    im.rect(1, 12, 12, 1, 'B');
    im.rect(2, 3, 10, 2, 'g');
    let level = (fill * 5 / hands::TUB_MAX.max(1)) as i32;
    im.rect(2, 4 - level.min(3), 10, 2 + level.min(3), 'h');
    im
}

fn tracing_floor() -> Img {
    let mut im = Img::new(42, 28);
    im.rect(0, 0, 42, 28, 'P');
    for y in (4..28).step_by(5) {
        im.line(0, y, 41, y, 'B');
    }
    im.frame(0, 0, 42, 28, 'b');
    for k in 0..17 {
        let a = k as f32 / 16.0 * std::f32::consts::PI;
        im.put(21 + (a.cos() * 14.0) as i32, 22 - (a.sin() * 12.0) as i32, 'c');
        im.put(21 + (a.cos() * 10.0) as i32, 22 - (a.sin() * 8.5) as i32, 'c');
    }
    for k in 0..9 {
        let a = k as f32 / 8.0 * std::f32::consts::PI;
        im.line(21 + (a.cos() * 10.0) as i32, 22 - (a.sin() * 8.5) as i32, 21 + (a.cos() * 14.0) as i32, 22 - (a.sin() * 12.0) as i32, 'c');
    }
    im
}

fn peg() -> Img {
    Img::from_rows(&["..66", ".66.", "66..", "6...", "o...", "o...", "o...", "B..."])
}

fn stone() -> Img {
    let mut im = Img::new(13, 8);
    im.rect(0, 0, 13, 6, 'U');
    im.rect(0, 0, 13, 2, 'V');
    im.rect(0, 5, 13, 1, 'u');
    im.rect(1, 6, 11, 2, 'g');
    im
}

fn gauge(meter: Meter, now: u64) -> Img {
    match meter {
        Meter::Beat { off, hits, need, .. } => {
            let mut im = Img::new(19, 25);
            let (cx, cy) = (9.0, 9.0);
            let near = off < 0.16 || off > 0.84;
            im.ellipse(cx, cy, 8.0, 8.0, 'K');
            for k in 0..28 {
                let a = k as f32 / 28.0 * std::f32::consts::TAU;
                im.put((cx + a.cos() * 8.0) as i32, (cy + a.sin() * 8.0) as i32, 'j');
                let r = 3.0 + 5.0 * off.min(1.0);
                im.put((cx + a.cos() * r) as i32, (cy + a.sin() * r) as i32, if near { '6' } else { 'y' });
            }
            for k in 0..12 {
                let a = k as f32 / 12.0 * std::f32::consts::TAU;
                im.put((cx + a.cos() * 3.0) as i32, (cy + a.sin() * 3.0) as i32, 'W');
            }
            let w = i32::from(need) * 3;
            let x0 = 9 - w / 2;
            for k in 0..i32::from(need) {
                im.rect(x0 + k * 3, 20, 2, 2, if k < i32::from(hits) { '6' } else { 'j' });
            }
            let _ = now;
            im
        }
        Meter::Hold { frac } => {
            let mut im = Img::new(26, 7);
            im.rect(0, 0, 26, 7, 'K');
            im.frame(0, 0, 26, 7, 'j');
            im.rect(2, 2, (frac * 22.0).round() as i32, 3, '6');
            im
        }
        Meter::Set { bob, bubble, plumb, level, landed } => {
            let mut im = Img::new(50, 31);
            im.rect(0, 0, 50, 31, 'K');
            im.frame(0, 0, 50, 31, 'j');
            let tone = |g: Option<Grade>, live: char| match g {
                Some(Grade::Perfect) => '6',
                Some(Grade::Good) => 'y',
                Some(Grade::Off) => '7',
                None => live,
            };
            im.text(3, 2, "PLUMB", tone(plumb, 'h'));
            im.line(4, 12, 46, 12, 'g');
            im.rect(24, 10, 2, 5, 'C');
            let bx = 25 + (bob * 20.0).round() as i32;
            if plumb.is_none() {
                im.line(bx, 10, bx, 13, 'o');
                im.rect(bx - 1, 13, 3, 3, 'O');
            } else {
                im.rect(24, 13, 3, 3, tone(plumb, 'h'));
            }
            im.text(3, 17, "LEVEL", tone(level, 'h'));
            im.frame(4, 25, 42, 4, 'j');
            im.rect(24, 24, 2, 6, 'C');
            if let Some(b) = bubble.filter(|_| level.is_none()) {
                let lx = 25 + (b * 19.0).round() as i32;
                im.rect(lx - 2, 25, 5, 4, 'W');
            } else if level.is_some() {
                im.rect(23, 25, 5, 4, tone(level, 'h'));
            }
            if landed {
                im.text(32, 17, "SET", '6');
            }
            let _ = now;
            im
        }
    }
}

fn plate(lines: &[(String, char)]) -> Img {
    let w = lines.iter().map(|(t, _)| crate::render::overworld::ink::text_width(t)).max().unwrap_or(0) + 6;
    let h = lines.len() as i32 * 9 + 3;
    let mut im = Img::new(w, h);
    im.rect(0, 0, w, h, 'K');
    im.frame(0, 0, w, h, 'g');
    for (k, (t, ink)) in lines.iter().enumerate() {
        im.text(3, 2 + k as i32 * 9, t, *ink);
    }
    im
}

pub(super) fn props(over: &mut Img, run: &Run, origin: (i32, i32), view: (i32, i32), figures: Option<&mut Vec<Figure>>) {
    if !works::on_map() || run.room().kind != RoomKind::Kingdom {
        return;
    }
    let Some(site) = run.sites.keep() else { return };
    let Some(castle) = site.castle() else { return };
    let mut put = Put { over, figures, origin, view };
    let place = |p: [f32; 2]| {
        let w = castle.world([p[0], p[1], 0.0]);
        (w[0].round() as i32, w[2].round() as i32)
    };
    let y = &run.hands.yard;
    {
        let at = place(hands::FLOOR);
        let im = tracing_floor();
        put.lay(&im, (at.0 - im.w / 2, at.1 - im.h / 2));
    }
    if run.hands.seats.values().any(|h| h.trade == Some(Trade::Carpenter))
        && let Some(bay) = hands::next_bay(castle, y, run.site_shown(site))
    {
        let at = place(bay.at);
        put.lay(&Img::from_rows(&["c...c", ".c.c.", "..c..", ".c.c.", "c...c"]), (at.0 - 2, at.1 - 2));
    }
    put.stand(&stone_pic(StonePic::Face), place(hands::QUARRY), true, 0, -0.2);
    for (k, (&stone, _)) in y.bricks.iter().enumerate().take(5) {
        let at = place([crate::world::works_life::YARD[0] + 1.2 * k as f32, crate::world::works_life::YARD[1] + 1.4]);
        put.stand(&stone_pic(StonePic::Bricks(stone)), at, true, 0, 0.0);
    }
    put.stand(&tub(y.tub), place(hands::TUB), true, 0, 0.0);
    for (k, school) in SCHOOLS.iter().enumerate() {
        let Some(q) = crate::rules::questline::book().get(school.power) else { continue };
        let fig = teacher(q, CLOAKS[k % CLOAKS.len()]);
        put.stand(&fig, place(school.at), true, 0, 0.0);
    }
    let (x0, x1) = SCHOOLS.iter().fold((f32::MAX, f32::MIN), |(a, b), s| (a.min(s.at[0]), b.max(s.at[0])));
    let south = SCHOOLS.iter().map(|s| s.at[1]).fold(f32::MAX, f32::min);
    if run.kingdom.woods.best.0 >= 3 {
        put.stand(&best_plate(&run.kingdom.woods.best), place([(x0 + x1) / 2.0, south - 4.6]), false, 0, 0.0);
    }
}

fn best_plate(best: &(u16, String)) -> std::rc::Rc<Img> {
    thread_local! {
        static PLATE: std::cell::RefCell<Option<((u16, String), std::rc::Rc<Img>)>> = const { std::cell::RefCell::new(None) };
    }
    PLATE.with(|p| {
        let mut p = p.borrow_mut();
        if let Some((k, im)) = p.as_ref().filter(|(k, _)| k == best) {
            let _ = k;
            return std::rc::Rc::clone(im);
        }
        let line = format!("BEST STREAK X{} {}", best.0, best.1.to_uppercase());
        let w = crate::render::overworld::ink::text_width(&line) + 6;
        let mut im = Img::new(w, 9);
        im.rect(0, 0, w, 9, 'k');
        im.text(3, 1, &line, '5');
        let im = std::rc::Rc::new(im);
        *p = Some((best.clone(), std::rc::Rc::clone(&im)));
        im
    })
}

pub const WORD_TICKS: u64 = 90;
const WORD_LETTERS: usize = 30;
const FLOAT_ABOVE: i32 = 44;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Floating {
    Gauge,
    Word,
}

pub struct Float {
    pub what: Floating,
    pub img: Img,
    pub at: (i32, i32),
}

impl Float {
    pub fn rect(&self) -> (i32, i32, i32, i32) {
        (self.at.0, self.at.1, self.img.w, self.img.h)
    }
}

pub fn touches(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32), gap: i32) -> bool {
    a.0 < b.0 + b.2 + gap && b.0 < a.0 + a.2 + gap && a.1 < b.1 + b.3 + gap && b.1 < a.1 + a.3 + gap
}

pub fn short_word(line: &str) -> String {
    let head = line.split(':').next().unwrap_or("").trim();
    let mut out = String::new();
    for word in head.split_whitespace() {
        let next = if out.is_empty() { word.to_string() } else { format!("{out} {word}") };
        if next.chars().count() > WORD_LETTERS {
            break;
        }
        out = next;
    }
    if out.is_empty() { head.chars().take(WORD_LETTERS).collect() } else { out }
}

pub fn floats(run: &Run, focus: Option<u32>, avoid: &[(i32, i32, i32, i32)]) -> Vec<Float> {
    let Some(id) = focus.or_else(|| run.players.keys().next().copied()) else { return Vec::new() };
    let Some(hero) = run.players.get(&id).filter(|h| h.hp > 0) else { return Vec::new() };
    let Some(hand) = run.hands.seats.get(&id) else { return Vec::new() };
    let (what, img) = if let Some(m) = hand.meter(run.tick) {
        (Floating::Gauge, gauge(m, run.tick))
    } else if let Some((_, line)) = hand.said.as_ref().filter(|(t, _)| run.tick.saturating_sub(*t) < WORD_TICKS) {
        (Floating::Word, plate(&[(short_word(line), 'H')]))
    } else {
        return Vec::new();
    };
    let feet = ((hero.x * UNIT).round() as i32, (hero.y * UNIT).round() as i32);
    let (w, h) = (img.w, img.h);
    let mut tries = vec![(0, 0)];
    tries.extend([(0, -12), (0, -24), (w / 2 + 14, 0), (-(w / 2 + 14), 0), (0, 18)]);
    let mut at = (feet.0 - w / 2, feet.1 - FLOAT_ABOVE - h);
    for (dx, dy) in tries {
        let cand = (feet.0 - w / 2 + dx, feet.1 - FLOAT_ABOVE - h + dy);
        at = cand;
        if !avoid.iter().any(|&r| touches((cand.0, cand.1, w, h), r, 1)) {
            break;
        }
    }
    vec![Float { what, img, at }]
}

pub(super) fn work(over: &mut Img, run: &Run, origin: (i32, i32), view: (i32, i32), figures: Option<&mut Vec<Figure>>, focus: Option<u32>) {
    if !works::on_map() || run.room().kind != RoomKind::Kingdom {
        return;
    }
    let Some(site) = run.sites.keep() else { return };
    let Some(castle) = site.castle() else { return };
    let mut put = Put { over, figures, origin, view };
    let shown = run.site_shown(site);
    let place = |p: [f32; 2]| {
        let w = castle.world([p[0], p[1], 0.0]);
        (w[0].round() as i32, w[2].round() as i32)
    };
    if focus.is_some() {
        let mut avoid = vec![crew::board_rect(run, site)];
        avoid.extend(corner_boxes(run, focus, origin));
        for f in floats(run, focus, &avoid) {
            let (x, y, w, h) = f.rect();
            put.stand(&f.img, (x + w / 2, y + h), false, 0, 4.0);
        }
    }
    let now = run.tick;
    let mut hung = false;
    for hand in run.hands.seats.values() {
        let Some(hands::Work::Set { index, began, plumb, tapped, lands, .. }) = hand.work else { continue };
        if index >= castle.len() {
            continue;
        }
        let b = castle.stones[index as usize].aabb().map(|v| f32::from(v) / 100.0);
        let (cx, cy) = ((b[0] + b[3]) / 2.0, (b[1] + b[4]) / 2.0);
        let held = 0.9f32;
        let up = if lands != 0 {
            let t = now.saturating_sub(lands.saturating_sub(hands::SETTLE)) as f32 / hands::SETTLE as f32;
            0.25 * (1.0 - t.clamp(0.0, 1.0))
        } else if plumb.is_some() {
            let t = now.saturating_sub(tapped) as f32 / 45.0;
            0.25 + (held - 0.25) * (1.0 - t.clamp(0.0, 1.0)) * 0.45
        } else {
            let t = now.saturating_sub(began) as f32 / 12.0;
            held * t.clamp(0.0, 1.0)
        };
        let lift = (b[2] + up) * works::PX_PER_M;
        put.stand(&stone(), place([cx, cy]), false, lift.round() as i32, 2.0);
        hung = true;
    }
    if let Some((index, at)) = run.hands.yard.settled
        && now.saturating_sub(at) < 14
        && index < castle.len()
    {
        let age = now.saturating_sub(at) as f32;
        let b = castle.stones[index as usize].aabb().map(|v| f32::from(v) / 100.0);
        let mut ring = Img::new(30, 18);
        let (rx, ry) = (4.0 + age * 0.9, 2.0 + age * 0.5);
        for k in 0..32 {
            let a = k as f32 / 32.0 * std::f32::consts::TAU;
            ring.put((15.0 + a.cos() * rx) as i32, (9.0 + a.sin() * ry) as i32, if age < 5.0 { 'W' } else { 'i' });
        }
        put.stand(&ring, place([(b[0] + b[3]) / 2.0, (b[1] + b[4]) / 2.0]), false, (b[5] * works::PX_PER_M).round() as i32, 2.5);
    }
    let setters = run.hands.seats.values().any(|h| h.trade == Some(Trade::Setter));
    if setters && !hung && shown < castle.len() {
        let [cx, cy] = hands::stone_at(castle, shown);
        let at = place([cx, cy]);
        put.stand(&peg(), at, false, 0, 1.0);
        if (run.tick / 12) % 2 == 0 {
            put.lay(&Img::from_rows(&["6..6", ".66.", ".66.", "6..6"]), (at.0 - 2, at.1 - 2));
        }
    }
}

pub(crate) fn hud(into: &mut Img, run: &Run, focus: Option<u32>) {
    if focus.is_some_and(|id| crate::rules::hillside::building(run, id)) {
        return;
    }
    let lines = hud_lines(run, focus);
    if lines.is_empty() {
        return;
    }
    let p = plate(&lines);
    super::hud_log::note("trade", (5, into.h - p.h - 4, p.w, p.h));
    into.stamp(&p, 5, into.h - p.h - 4);
}

pub(crate) fn corner_boxes(run: &Run, focus: Option<u32>, origin: (i32, i32)) -> Vec<(i32, i32, i32, i32)> {
    let (x, y, w, h) = super::super::stand_back::corner_rect(run, focus);
    let mut out = vec![(origin.0 + x, origin.1 + y, w, h)];
    let lines = hud_lines(run, focus);
    if !lines.is_empty() {
        let p = plate(&lines);
        out.push((origin.0 + 5, origin.1 + NATIVE_H - p.h - 4, p.w, p.h));
    }
    out
}

fn hud_lines(run: &Run, focus: Option<u32>) -> Vec<(String, char)> {
    let Some(id) = focus.or_else(|| run.players.keys().next().copied()) else { return Vec::new() };
    let Some(hero) = run.players.get(&id) else { return Vec::new() };
    let key = crate::rules::home::Home::profile_key(hero);
    let reading = run.trades();
    let mut lines: Vec<(String, char)> = Vec::new();
    let hand = run.hands.seats.get(&id);
    let (ox, oz) = works::origin_px();
    let near_yard = (hero.x * UNIT - ox).hypot(hero.y * UNIT - oz) <= 14.0 * 16.0;
    let carrying = hand.is_some_and(|h| !matches!(h.carry, Carry::Nothing)) || hero.block.is_some() || hero.log.is_some();
    if let Some(p) = run.hand_prompt(id).or_else(|| run.timber_prompt(id)) {
        lines.push((p, 'H'));
    }
    if (near_yard || carrying)
        && let Some(t) = hand.and_then(|h| h.trade)
    {
        let deeds = reading.deeds(&key, t);
        let rank = Rank::of(deeds).unwrap_or(Rank::Apprentice);
        let next = Rank::next_at(deeds).map_or(String::new(), |n| format!("/{n}"));
        let load = match hand.map(|h| h.carry) {
            Some(Carry::Stone) => " · STONE",
            Some(Carry::Mortar) => " · MORTAR",
            _ => "",
        };
        lines.push((format!("{} {} {}{}{}", t.name(), rank.name(), deeds, next, load), 'o'));
    }
    if near_yard && carrying {
        let y = &run.hands.yard;
        lines.push((format!("ROUGH {} CUT {} WALL {} MORTAR {}", run.yard_view().held(), y.cut, y.course, y.mortar), 'G'));
    }
    if near_yard
        && reading.holds(&key, Trade::ClerkOfWorks)
        && let Some(castle) = run.sites.keep().and_then(|s| s.castle())
    {
        lines.push((run.clerk_line(castle), 'y'));
    }
    let _ = trades::MASTER;
    if super::super::stand_back::on() {
        lines.truncate(1);
    }
    lines.into_iter().flat_map(|(t, ink)| wrap(&t, HUD_WIDTH).into_iter().map(move |l| (l, ink))).collect()
}

const HUD_WIDTH: i32 = NATIVE_W - 20;

fn wrap(text: &str, width: i32) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match out.last_mut() {
            Some(line) if crate::render::overworld::ink::text_width(&format!("{line} {word}")) <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => out.push(word.to_string()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Input;
    use std::collections::BTreeMap;

    #[test]
    fn the_gauges_and_props_draw() {
        let face = stone_pic(StonePic::Face);
        let drawn = (0..face.h).flat_map(|y| (0..face.w).map(move |x| (x, y))).filter(|&(x, y)| face.solid(x, y)).count();
        assert!(face.w >= 12 && face.h >= 10 && drawn > 100, "{}x{} {drawn}", face.w, face.h);
        assert!(tub(9).solid(5, 8));
        assert!(tracing_floor().solid(3, 3));
        assert!(stone().solid(4, 2));
        let beat = gauge(Meter::Beat { job: hands::Job::Bench, off: 0.5, hits: 2, need: 4 }, 0);
        assert!(beat.solid(9, 9) || beat.solid(9, 2));
        let set = gauge(Meter::Set { bob: 0.3, bubble: None, plumb: None, level: None, landed: false }, 0);
        assert!(set.w >= 50);
    }

    fn three_at_the_wall() -> Run {
        let laid = 1_837;
        let castle = works::castle(works::KEEP).expect("the great tower");
        let spots: Vec<[f32; 2]> = (0..3).map(|k| {
            let stone = hands::stone_at(castle, laid + k);
            [stone[0] + k as f32 * 1.2 - 1.2, stone[1] - 2.6]
        }).collect();
        let mut run = crate::world3d::kingdom::proof_run(&[[0.0; 2], [0.0; 2], [0.0; 2]]);
        run.lay_to("great-tower", laid);
        run.hands.yard.timber = 4_000;
        for (k, p) in spots.iter().enumerate() {
            let id = k as u32 + 1;
            let h = run.players.get_mut(&id).expect("a seat");
            (h.x, h.y) = hands::units(*p);
            h.camera = Some((h.x, h.y - 1.0));
            h.stone = false;
            h.idle = false;
            run.teach_trade(id, Trade::Setter, 34);
        }
        run.hands.yard.course = 12;
        run.hands.yard.mortar = 30;
        run
    }

    #[test]
    #[ignore = "needs the blank-slate plan standing: ANGEL_REALM_PLAN=tabula cargo test -p angel-delve --lib hands_art -- --include-ignored"]
    fn a_party_at_work_floats_one_small_thing_apiece_and_nothing_lies_on_anything() {
        let mut run = three_at_the_wall();
        let site = run.sites.keep().expect("a site").clone();
        let mut seen = [0usize; 3];
        let mut words = std::collections::BTreeSet::new();
        for t in 0..1_500u64 {
            let inputs: BTreeMap<u32, Input> = (1..=3u32)
                .map(|id| (id, Input { swing: (t + 11 * u64::from(id)) % (7 + u64::from(id)) == 0, interact: t % 97 < 4, ..Default::default() }))
                .collect();
            run.hands.yard.course = run.hands.yard.course.max(6);
            run.hands.yard.mortar = run.hands.yard.mortar.max(12);
            run.step(&inputs);
            for focus in 1..=3u32 {
                let origin = camera(&run, Some(focus));
                let mut avoid = vec![crew::board_rect(&run, &site)];
                avoid.extend(corner_boxes(&run, Some(focus), origin));
                let floating = floats(&run, Some(focus), &avoid);
                assert!(floating.len() <= 1, "tick {t}: {} marks float over knight {focus}", floating.len());
                for f in &floating {
                    seen[focus as usize - 1] += 1;
                    if f.what == Floating::Word {
                        words.insert(short_word(&run.hands.seats[&focus].said.as_ref().expect("a word").1));
                    }
                    let (most_w, most_h) = if f.what == Floating::Gauge { (52, 33) } else { (170, 14) };
                    assert!(f.img.w <= most_w && f.img.h <= most_h, "a floating {:?} is small: {}x{}", f.what, f.img.w, f.img.h);
                    for r in &avoid {
                        assert!(!touches(f.rect(), *r, 0), "tick {t}: knight {focus}'s {:?} {:?} lies on {r:?}", f.what, f.rect());
                    }
                }
            }
        }
        assert!(seen.iter().all(|&n| n > 50), "every knight's gauge and words were shown: {seen:?}");
        assert!(words.len() >= 2, "the words said were several: {words:?}");
        assert!(words.iter().all(|w| w.chars().count() <= WORD_LETTERS), "{words:?}");
    }

    #[test]
    #[ignore = "needs the blank-slate plan standing: ANGEL_REALM_PLAN=tabula cargo test -p angel-delve --lib hands_art -- --include-ignored"]
    fn a_mark_beside_the_tally_board_and_the_corner_plates_moves_clear_of_them() {
        let mut run = three_at_the_wall();
        let site = run.sites.keep().expect("a site").clone();
        run.teach_trade(1, Trade::ClerkOfWorks, 12);
        let h = run.players.get_mut(&1).expect("a seat");
        (h.x, h.y) = hands::units([hands::BOARD[0], hands::BOARD[1] - 4.4]);
        run.hands.seats.get_mut(&1).expect("hands").said = Some((run.tick, "THE LEDGER READS".to_string()));
        let origin = camera(&run, Some(1));
        let mut avoid = vec![crew::board_rect(&run, &site)];
        avoid.extend(corner_boxes(&run, Some(1), origin));
        let floating = floats(&run, Some(1), &[]);
        assert!(touches(floating[0].rect(), avoid[0], 0), "the board is under the knight's word: {:?} {:?}", floating[0].rect(), avoid[0]);
        let floating = floats(&run, Some(1), &avoid);
        assert!(avoid.iter().all(|r| !touches(floating[0].rect(), *r, 0)), "{:?} lies on {avoid:?}", floating[0].rect());
    }

    #[test]
    fn a_word_is_what_comes_before_the_colon_and_short() {
        assert_eq!(short_word("A PERFECT SET: THE STONE IS TRUE"), "A PERFECT SET");
        assert_eq!(short_word("WAITING ON THE CARPENTER: THE BAY IS NOT RAISED"), "WAITING ON THE CARPENTER");
        assert_eq!(short_word("A VERY LONG LINE WITHOUT ANY COLON IN IT AT ALL"), "A VERY LONG LINE WITHOUT ANY");
    }
}
