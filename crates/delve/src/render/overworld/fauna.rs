//! The kingdom's wild things: rabbits in the meadows, deer at the woods'
//! edges, small birds pecking in the grass, butterflies over it. They are
//! the picture's, not the rules': each lives round a home fixed by the map
//! (one chance in a few in each patch of open ground), drifts about it on
//! the run's clock, and starts away from the nearest knight, so every seat
//! that draws the same run draws them in the same places, and nothing about
//! them is saved or sent.
//!
//! What they do near a knight: a rabbit bolts, and close to dives into its
//! burrow; a deer lifts its head, then bounds off; a bird takes wing and
//! is gone; a butterfly only drifts.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::ink::Img;

const TILE: i32 = 16;
const PATCH: i32 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Rabbit,
    Deer,
    Bird,
    Butterfly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pose {
    Easy,
    Alert,
    Fleeing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beast {
    pub id: u32,
    pub kind: Kind,
    pub x: f32,
    pub y: f32,
    pub lift: f32,
    pub pose: Pose,
    pub east: bool,
    pub step: u32,
}

fn hash(x: i32, y: i32, salt: u32) -> u32 {
    crate::ink::hash(x, y, salt)
}

pub fn beasts(
    (tx0, ty0, tx1, ty1): (i32, i32, i32, i32),
    tick: u64,
    knights: &[(f32, f32)],
    open: &dyn Fn(i32, i32) -> bool,
    wooded: &dyn Fn(i32, i32) -> bool,
) -> Vec<Beast> {
    beasts_in((tx0, ty0, tx1, ty1), tick, knights, open, wooded, &|_, _| crate::rules::ecology::REST, &|_, _| 0, &|_, _, _| 100)
}

pub fn beasts_in(
    (tx0, ty0, tx1, ty1): (i32, i32, i32, i32),
    tick: u64,
    knights: &[(f32, f32)],
    open: &dyn Fn(i32, i32) -> bool,
    wooded: &dyn Fn(i32, i32) -> bool,
    vital: &dyn Fn(i32, i32) -> u16,
    calm: &dyn Fn(i32, i32) -> u8,
    herd: &dyn Fn(Kind, i32, i32) -> u8,
) -> Vec<Beast> {
    let mut out = Vec::new();
    for py in ty0.div_euclid(PATCH)..=ty1.div_euclid(PATCH) {
        for px in tx0.div_euclid(PATCH)..=tx1.div_euclid(PATCH) {
            let h = hash(px, py, 0xfa_0a);
            if h % 3 == 0 {
                continue;
            }
            let (hx, hy) = (px * PATCH + (h >> 4) as i32 % PATCH, py * PATCH + (h >> 9) as i32 % PATCH);
            if !open(hx, hy) {
                continue;
            }
            let v = u32::from(vital(hx, hy));
            if v < u32::from(crate::rules::ecology::DYING) || (v < u32::from(crate::rules::ecology::FADING) && (h >> 20) % 420 >= v) {
                continue;
            }
            let by_wood = [(-2, 0), (2, 0), (0, -2), (0, 2), (-3, -1), (3, 1), (1, -3), (-1, 3)].iter().any(|&(dx, dy)| wooded(hx + dx, hy + dy));
            let kind = match ((h >> 14) % 6, by_wood) {
                (0..=3, true) => Kind::Deer,
                (0 | 1, _) => Kind::Rabbit,
                (2 | 3, _) => Kind::Bird,
                _ => Kind::Butterfly,
            };
            let many = match kind {
                Kind::Deer => 1 + (h >> 20) % 2,
                Kind::Bird => 3 + (h >> 20) % 3,
                Kind::Rabbit => 1 + (h >> 20) % 2,
                Kind::Butterfly => 2,
            };
            let share = u32::from(herd(kind, hx, hy));
            if share < 100 && hash(hx, hy, 0x7b1d) % 100 >= share {
                continue;
            }
            let many = many + if share > u32::from(crate::rules::ecology::TOO_MANY) { 1 + (share - 130) / 25 } else { 0 };
            for k in 0..many {
                let seed = hash(hx, hy, 0xbea5 ^ k);
                if let Some(b) = one(kind, (hx, hy), seed, tick, knights, calm(hx, hy)).filter(|b| open((b.x / TILE as f32).floor() as i32, (b.y / TILE as f32).floor() as i32)) {
                    out.push(b);
                }
            }
        }
    }
    out.sort_by(|a, b| a.y.total_cmp(&b.y));
    out
}

fn one(kind: Kind, home: (i32, i32), seed: u32, tick: u64, knights: &[(f32, f32)], trust: u8) -> Option<Beast> {
    let (cx, cy) = ((home.0 * TILE + TILE / 2) as f32, (home.1 * TILE + TILE / 2) as f32);
    let phase = (seed % 1000) as f32 / 1000.0 * std::f32::consts::TAU;
    let t = tick as f32 / crate::rules::HZ as f32;
    let (reach, pace) = match kind {
        Kind::Deer => (22.0, 0.05),
        Kind::Rabbit => (16.0, 0.09),
        Kind::Bird => (14.0, 0.12),
        Kind::Butterfly => (20.0, 0.35),
    };
    let spread = ((seed >> 10) % 24) as f32 - 12.0;
    let wx = cx + spread + reach * (t * pace + phase).sin();
    let wy = cy + spread * 0.5 + reach * 0.6 * (t * pace * 1.3 + phase * 0.7).sin();
    let (alert, flee, gone): (f32, f32, f32) = match kind {
        Kind::Deer => (110.0, 70.0, 22.0),
        Kind::Rabbit => (60.0, 44.0, 14.0),
        Kind::Bird => (52.0, 40.0, 10.0),
        Kind::Butterfly => (0.0, 18.0, 0.0),
    };
    let wary = 1.0 - f32::from(trust.min(100)) / 125.0;
    let (alert, flee, gone) = (alert * wary, flee * wary, gone * wary);
    let mut b = Beast { id: seed, kind, x: wx, y: wy, lift: 0.0, pose: Pose::Easy, east: (t * pace + phase).cos() > 0.0, step: (tick / 6) as u32 + seed % 7 };
    let mut nearest = f32::MAX;
    let mut toward = 0.0f32;
    for &(kx, ky) in knights {
        let d = (kx - wx).hypot(ky - wy);
        if d < nearest {
            nearest = d;
            toward = kx - wx;
        }
        if d < flee {
            let (ax, ay) = ((wx - kx) / d.max(1.0), (wy - ky) / d.max(1.0));
            let push = (flee - d) * if kind == Kind::Deer { 2.4 } else { 1.8 };
            b.x += ax * push;
            b.y += ay * push;
        }
    }
    if nearest < gone {
        return None;
    }
    if nearest < flee * 0.5 {
        b.pose = Pose::Fleeing;
        b.east = toward < 0.0;
        b.step = (tick / 3) as u32 + seed % 5;
        match kind {
            Kind::Bird => b.lift = (flee - nearest) * 1.4,
            Kind::Butterfly => b.lift = 6.0 + (flee - nearest),
            _ => {}
        }
    } else if nearest < alert.max(flee) {
        b.pose = Pose::Alert;
        b.east = toward > 0.0;
    }
    if kind == Kind::Butterfly {
        b.lift = b.lift.max(5.0 + 3.0 * (t * 2.3 + phase).sin());
    }
    Some(b)
}

fn picture(b: &Beast) -> Rc<(Img, (i32, i32))> {
    let frame = match (b.kind, b.pose) {
        (Kind::Rabbit, Pose::Fleeing) => 1 + b.step % 2,
        (Kind::Rabbit, _) => 0,
        (Kind::Deer, Pose::Easy) => 0,
        (Kind::Deer, Pose::Alert) => 1,
        (Kind::Deer, Pose::Fleeing) => 2 + b.step % 2,
        (Kind::Bird, Pose::Fleeing) => 1 + b.step % 2,
        (Kind::Bird, _) => if b.step % 9 < 2 { 3 } else { 0 },
        (Kind::Butterfly, _) => b.step % 2 + 2 * (b.id % 3),
    };
    thread_local! {
        static MADE: RefCell<HashMap<(Kind, u32, bool), Rc<(Img, (i32, i32))>>> = RefCell::new(HashMap::new());
    }
    MADE.with(|m| {
        Rc::clone(m.borrow_mut().entry((b.kind, frame, b.east)).or_insert_with(|| {
            let rows = rows(b.kind, frame);
            let im = Img::from_rows(rows);
            let im = if b.east { im } else { im.flip_h() };
            let foot = (im.w / 2, im.h - 1);
            Rc::new((im, foot))
        }))
    })
}

fn rows(kind: Kind, frame: u32) -> &'static [&'static str] {
    match (kind, frame) {
        (Kind::Rabbit, 0) => &[
            "....o.",
            "....oo",
            "..ooko",
            ".ooooo",
            "Wooooo",
            ".o..o.",
        ],
        (Kind::Rabbit, 1) => &[
            "......",
            ".....o",
            "...ooko",
            "Woooooo",
            ".o...o.",
            "o.....o",
        ],
        (Kind::Rabbit, _) => &[
            "......",
            ".....o",
            "..ooooko",
            "Wooooooo",
            "..o..o..",
            "........",
        ],
        (Kind::Deer, 0) => &[
            "...........",
            "...........",
            ".RRRRRRR...",
            "WRRRRRRRR..",
            "WRTTTTTRRR.",
            ".p..p.p.Rok",
            ".p..p.p..p.",
            ".p..p.p..p.",
        ],
        (Kind::Deer, 1) => &[
            "........P.P",
            "........RR.",
            ".RRRRRRRRRk",
            "WRRRRRRRR..",
            "WRTTTTTR...",
            ".p..p.p....",
            ".p..p.p....",
            ".p..p.p....",
        ],
        (Kind::Deer, 2) => &[
            "........P.P",
            "........RR.",
            ".RRRRRRRRRk",
            "WRRRRRRRR..",
            "WRTTTTTR...",
            "p....p.p...",
            ".p....p..p.",
            "..........p",
        ],
        (Kind::Deer, _) => &[
            "...........",
            ".......P.P.",
            ".RRRRRRRRR.",
            "WRRRRRRRRRk",
            "WRTTTTTR...",
            ".pp...pp...",
            "...........",
            "...........",
        ],
        (Kind::Bird, 0) => &[
            "..XX.",
            ".XrXk",
            "XXgg.",
            "..o..",
        ],
        (Kind::Bird, 3) => &[
            ".....",
            "...XX",
            ".XrXk",
            "XXgo.",
        ],
        (Kind::Bird, 1) => &[
            "X...X",
            ".XrX.",
            "..g..",
            ".....",
        ],
        (Kind::Bird, _) => &[
            ".....",
            "XXrXX",
            "..g..",
            ".....",
        ],
        (Kind::Butterfly, 0) => &["T.T", "TkT", ".k."],
        (Kind::Butterfly, 1) => &[".T.", ".k.", ".k."],
        (Kind::Butterfly, 2) => &["W.W", "WkW", ".k."],
        (Kind::Butterfly, 3) => &[".W.", ".k.", ".k."],
        (Kind::Butterfly, 4) => &["V.V", "VkV", ".k."],
        (Kind::Butterfly, _) => &[".V.", ".k.", ".k."],
    }
}

pub fn paint(
    im: &mut Img,
    origin: (i32, i32),
    (w, h): (i32, i32),
    tick: u64,
    knights: &[(f32, f32)],
    open: &dyn Fn(i32, i32) -> bool,
    wooded: &dyn Fn(i32, i32) -> bool,
    vital: &dyn Fn(i32, i32) -> u16,
    calm: &dyn Fn(i32, i32) -> u8,
    herd: &dyn Fn(Kind, i32, i32) -> u8,
) {
    let view = (origin.0.div_euclid(TILE) - 4, origin.1.div_euclid(TILE) - 4, (origin.0 + w).div_euclid(TILE) + 4, (origin.1 + h).div_euclid(TILE) + 4);
    for b in beasts_in(view, tick, knights, open, wooded, vital, calm, herd) {
        let (x, y) = (b.x.round() as i32 - origin.0, b.y.round() as i32 - origin.1);
        if x < -16 || y < -16 || x > w + 16 || y > h + 24 {
            continue;
        }
        let pic = picture(&b);
        let (pim, foot) = &*pic;
        let sw = if b.lift > 2.0 { 1 } else { pim.w / 2 - 1 };
        for dx in -sw..=sw {
            im.put(x + dx, y + 1, 'F');
        }
        im.stamp(pim, x - foot.0, y - foot.1 - b.lift.round() as i32);
    }
}

pub fn land(im: &mut Img, origin: (i32, i32), wh: (i32, i32), vital: &dyn Fn(i32, i32) -> u16, open: &dyn Fn(i32, i32) -> bool) {
    land_in(im, origin, wh, vital, open, ('L', 'P'));
}

pub fn land_in(im: &mut Img, origin: (i32, i32), (w, h): (i32, i32), vital: &dyn Fn(i32, i32) -> u16, open: &dyn Fn(i32, i32) -> bool, failing: (char, char)) {
    use crate::rules::ecology::{DYING, FADING, THRIVING};
    let (tx0, ty0) = (origin.0.div_euclid(TILE), origin.1.div_euclid(TILE));
    let (tx1, ty1) = ((origin.0 + w).div_euclid(TILE), (origin.1 + h).div_euclid(TILE));
    for ty in ty0..=ty1 {
        for tx in tx0..=tx1 {
            let v = vital(tx, ty);
            if (FADING..=THRIVING).contains(&v) || !open(tx, ty) {
                continue;
            }
            let (px, py) = (tx * TILE - origin.0, ty * TILE - origin.1);
            if v > THRIVING {
                let hsh = hash(tx, ty, 0xf10e);
                if hsh % 4 == 0 {
                    let ink = ['T', 'W', 'V', 'O'][(hsh >> 4) as usize % 4];
                    let (fx, fy) = (px + 3 + (hsh >> 8) as i32 % 10, py + 3 + (hsh >> 12) as i32 % 10);
                    for (dx, dy) in [(0, 0), (2, 1), (-1, 2)] {
                        im.put(fx + dx, fy + dy, ink);
                        im.put(fx + dx, fy + dy + 1, 'E');
                    }
                }
                continue;
            }
            let thick = if v < DYING { 3 } else { 1 + u32::from(v < (FADING + DYING) / 2) };
            let ink = if v < DYING { failing.1 } else { failing.0 };
            for y in 0..TILE {
                for x in 0..TILE {
                    let (wx, wy) = (px + x + origin.0, py + y + origin.1);
                    if (wx + wy * 3).rem_euclid(5) == 0 && hash(wx, wy, 0x1a4d) % 4 < thick {
                        im.put(px + x, py + y, ink);
                    }
                }
            }
        }
    }
}

pub fn quarry(im: &mut Img, origin: (i32, i32), (w, h): (i32, i32), tick: u64, quarry: &[crate::rules::ecology::Quarry]) {
    use crate::rules::ecology::Species;
    let unit = super::arena::UNIT;
    for q in quarry {
        let (x, y) = ((q.x * unit) as i32 - origin.0, (q.y * unit) as i32 - origin.1);
        if x < -16 || y < -16 || x > w + 16 || y > h + 24 {
            continue;
        }
        let b = Beast {
            id: u32::from(q.id),
            kind: match q.species {
                Species::Deer => Kind::Deer,
                Species::Rabbit => Kind::Rabbit,
            },
            x: (x + origin.0) as f32,
            y: (y + origin.1) as f32,
            lift: 0.0,
            pose: if q.fleeing { Pose::Fleeing } else { Pose::Easy },
            east: q.east,
            step: if q.fleeing { (tick / 3) as u32 } else { (tick / 6) as u32 },
        };
        let pic = picture(&b);
        let (pim, foot) = &*pic;
        for dx in -(pim.w / 2 - 1)..=(pim.w / 2 - 1) {
            im.put(x + dx, y + 1, 'F');
        }
        im.stamp(pim, x - foot.0, y - foot.1);
        if !q.leaving {
            let my = y - foot.1 - 4 - ((tick / 8) % 2) as i32;
            im.put(x, my, 'W');
            im.put(x, my + 1, 'V');
        }
    }
}

pub fn gifts(im: &mut Img, origin: (i32, i32), (w, h): (i32, i32), tick: u64, gifts: &[crate::rules::ecology::Gift]) {
    use crate::rules::ecology::GiftKind;
    for g in gifts {
        let (tx, ty) = g.at();
        let (x, y) = (tx * TILE + TILE / 2 - origin.0, ty * TILE + TILE - 4 - origin.1);
        if x < -8 || y < -8 || x > w + 8 || y > h + 8 {
            continue;
        }
        let rows: &[&str] = match g.kind {
            GiftKind::Antler => &["T..T.T", ".T.TT.", "..TO..", "..Oo.."],
            GiftKind::Feather => &["....W", "...WV", "..WV.", ".WV..", "h...."],
        };
        let pad = ".".repeat(rows[0].len() + 2);
        let padded: Vec<String> = std::iter::once(pad.clone()).chain(rows.iter().map(|r| format!(".{r}."))).chain(std::iter::once(pad)).collect();
        let mut pic = Img::from_rows(&padded.iter().map(String::as_str).collect::<Vec<_>>());
        pic.outline_outside('k');
        im.stamp(&pic, x - pic.w / 2, y - pic.h + 2);
        if (tick + u64::from(g.glade) * 7) % 60 < 8 {
            let gy = y - pic.h - 2;
            im.put(x, gy - 1, 'W');
            im.put(x, gy + 1, 'W');
            im.put(x - 1, gy, 'W');
            im.put(x + 1, gy, 'W');
            im.put(x, gy, '6');
        }
    }
}

fn dove(up: bool) -> Rc<Img> {
    thread_local! {
        static DOVES: RefCell<Option<(Rc<Img>, Rc<Img>)>> = const { RefCell::new(None) };
    }
    DOVES.with(|d| {
        let mut d = d.borrow_mut();
        let (a, b) = d.get_or_insert_with(|| {
            (Rc::new(Img::from_rows(&["W...W", ".WVW.", "..h.."])), Rc::new(Img::from_rows(&[".....", "WWVWW", "..h.."])))
        });
        Rc::clone(if up { a } else { b })
    })
}

pub fn guides(im: &mut Img, origin: (i32, i32), (w, h): (i32, i32), tick: u64, unfound: &[(i32, i32)]) {
    let t = tick as f32 / crate::rules::HZ as f32;
    for &(fx, fy) in unfound {
        let (cx, cy) = ((fx * TILE + TILE / 2 - origin.0) as f32, (fy * TILE + TILE / 2 - origin.1) as f32);
        if cx < -40.0 || cy < -40.0 || cx > (w + 40) as f32 || cy > (h + 80) as f32 {
            continue;
        }
        for k in 0..3 {
            let a = t * 0.55 + k as f32 * std::f32::consts::TAU / 3.0 + (fx * 7 + fy) as f32 * 0.1;
            let r = 12.0 + 3.0 * (t * 0.3 + k as f32).sin();
            let (bx, by) = (cx + a.cos() * r, cy - 38.0 + a.sin() * r * 0.45);
            let up = ((tick / 5) as u32 + k) % 2 == 0;
            let bird = dove(up);
            im.stamp(&bird, bx.round() as i32 - 2, by.round() as i32 - 1);
            im.put((cx + a.cos() * r).round() as i32, (cy + a.sin() * r * 0.3).round() as i32, 'F');
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/render/overworld__fauna_tests.rs"]
mod tests;
