//! The woods on the kingdom's map, as pixel stacks (`render::stack_art::wood`):
//! a tree on every tile the rules grow one (`rules::timber::tree_at`, the same
//! on every machine), each of its own wood; a tree with axe notches in it
//! shakes and throws chips when struck; a felled tree lies a moment by its
//! stump, then the stump stands; the chopping block in its clearing
//! (`timber::block_spot`) with the log pile beside it; logs set down where
//! they lie; a log on the shoulders of the knight who carries one.
//!
//! Each picture is drawn once from its stack and kept: four of each wood,
//! picked by the tile, so a wood is varied and still the same every frame.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::ink::Img;
use crate::render::stack::View;
use crate::render::stack_art::wood;
use crate::rules::Run;
use crate::rules::timber::{self, Stump};
use crate::world::materials::Wood;

const VIEW: View = View { yaw: 0.0, pitch: 0.8, scale: 1.0 };
const VARIANTS: u32 = 4;
const LIES: u64 = 3 * crate::rules::HZ as u64;
const SHAKES: u64 = 10;
const FALLS: u64 = 24;
const DRIFTS: u64 = 40;
const TILE: i32 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Leaf {
    Spring,
    Summer,
    Autumn,
    Winter,
    Snowed,
}

impl Leaf {
    fn season(self) -> crate::world::weather::Season {
        use crate::world::weather::Season;
        match self {
            Leaf::Spring => Season::Spring,
            Leaf::Summer => Season::Summer,
            Leaf::Autumn => Season::Autumn,
            Leaf::Winter | Leaf::Snowed => Season::Winter,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Pic {
    Tree(Wood, u32),
    Dressed(Wood, u32, Leaf, i8, bool),
    Stump(Wood, u32),
    OldStump(Wood, u32),
    Felled(Wood),
    Log(Wood),
    Pile(Wood),
    Block,
}

type Drawn = Rc<(Img, (i32, i32))>;

thread_local! {
    static PICS: RefCell<HashMap<Pic, Drawn>> = RefCell::new(HashMap::new());
}

fn make(p: Pic) -> Drawn {
    match p {
        Pic::Dressed(w, v, leaf, lean, true) => {
            let lit = pic(Pic::Dressed(w, v, leaf, lean, false));
            return Rc::new((super::ambient::dimmed(&lit.0), lit.1));
        }
        Pic::Dressed(w, v, Leaf::Summer, 0, false) => return pic(Pic::Tree(w, v)),
        Pic::Dressed(w, v, leaf, lean, false) if lean != 0 => {
            let up = pic(Pic::Dressed(w, v, leaf, 0, false));
            return Rc::new(sheared(&up.0, up.1, lean));
        }
        _ => {}
    }
    let stack = match p {
        Pic::Tree(w, v) => wood::tree(w, v * 7_919 + 1, 1.0),
        Pic::Dressed(w, v, leaf, _, _) => wood::tree_in(w, v * 7_919 + 1, 1.0, leaf.season(), bright(v)),
        Pic::Stump(w, v) | Pic::OldStump(w, v) => wood::stump(w, v * 104_729 + 3),
        Pic::Felled(w) => wood::felled(w, 11),
        Pic::Log(w) => wood::log(w, 5),
        Pic::Pile(w) => wood::log_pile(w, 2),
        Pic::Block => wood::stump(Wood::Oak, 77),
    };
    let (mut im, origin) = stack.render(VIEW);
    if let Pic::OldStump(_, v) = p {
        moss(&mut im, v);
    }
    wood::soft_outline(&mut im);
    if let Pic::Dressed(_, v, Leaf::Snowed, _, _) = p {
        snow_on(&mut im, origin, v);
    }
    Rc::new((im, origin))
}

fn bright(v: u32) -> bool {
    v % 4 == 1
}

fn snow_on(im: &mut Img, (_, foot): (i32, i32), v: u32) {
    let white = super::ink::ink('W');
    let pale = super::ink::ink('V');
    let tops: Vec<(i32, i32)> = (1..im.h).flat_map(|y| (0..im.w).map(move |x| (x, y))).filter(|&(x, y)| im.solid(x, y) && !im.solid(x, y - 1) && y < foot - 2).collect();
    for (x, y) in tops {
        let h = crate::ink::hash(x, y, 0x5e0 ^ v);
        if h % 7 == 0 {
            continue;
        }
        if let Some(c) = if h % 3 == 0 { pale } else { white } {
            im.set(x, y, c);
        }
        if (h >> 4) % 3 == 0 && im.solid(x - 1, y) && im.solid(x + 1, y) && im.solid(x, y + 1) {
            if let Some(c) = pale {
                im.set(x, y + 1, c);
            }
        }
    }
}

fn sheared(im: &Img, (ox, oy): (i32, i32), lean: i8) -> (Img, (i32, i32)) {
    const PAD: i32 = 2;
    let mut out = Img::new(im.w + 2 * PAD, im.h);
    for y in 0..im.h {
        let up = ((oy - y) as f32 / oy.max(1) as f32).clamp(0.0, 1.0);
        let shift = (f32::from(lean) * up * up).round() as i32;
        for x in 0..im.w {
            if let Some(c) = im.get(x, y) {
                out.set(x + PAD + shift, y, c);
            }
        }
    }
    (out, (ox + PAD, oy))
}

fn dressed(air: &super::ambient::Air, kind: Wood, v: u32, (tx, ty): (i32, i32), (px, py): (i32, i32)) -> Pic {
    use crate::world::weather::Season;
    let h = crate::ink::hash(tx, ty, 0x7ee5);
    let jitter = (h % 1000) as f32 / 1000.0 * 0.16 - 0.08;
    let leaf = match air.year.look((super::ambient::turn_at(px, py) + jitter).clamp(0.0, 1.0)) {
        Season::Spring => Leaf::Spring,
        Season::Summer => Leaf::Summer,
        Season::Autumn => Leaf::Autumn,
        Season::Winter => {
            if air.sky.lying > 0.15 + ((h >> 10) % 100) as f32 / 100.0 * 0.4 { Leaf::Snowed } else { Leaf::Winter }
        }
    };
    let leaf = match (kind, leaf) {
        (Wood::Pine | Wood::Yew, Leaf::Spring | Leaf::Autumn | Leaf::Winter) => Leaf::Summer,
        _ => leaf,
    };
    let lean = air.lean(px, py - 24).clamp(-2, 2) as i8;
    Pic::Dressed(kind, v, leaf, lean, air.greyed(px, py))
}

fn moss(im: &mut Img, v: u32) {
    let rows: Vec<i32> = (0..im.h).filter(|&y| (0..im.w).any(|x| im.solid(x, y))).collect();
    let (Some(&y0), Some(&y1)) = (rows.first(), rows.last()) else { return };
    let top = y0 + (y1 - y0) * 2 / 5;
    for y in y0..=top {
        for x in 0..im.w {
            if !im.solid(x, y) {
                continue;
            }
            let h = crate::ink::hash(x, y, 0x0d55 ^ v) % 10;
            if h < if y < y0 + 2 { 6 } else { 3 } {
                if let Some(c) = super::ink::ink(if h % 2 == 0 { 'l' } else { 'y' }) {
                    im.set(x, y, c);
                }
            }
        }
    }
}

fn pic(p: Pic) -> Drawn {
    if let Some(d) = PICS.with(|pics| pics.borrow().get(&p).cloned()) {
        return d;
    }
    let d = make(p);
    PICS.with(|pics| pics.borrow_mut().insert(p, Rc::clone(&d)));
    d
}

fn warm_one(air: &super::ambient::Air) {
    let leaves = |s: crate::world::weather::Season| {
        use crate::world::weather::Season;
        match s {
            Season::Spring => [Leaf::Spring, Leaf::Spring],
            Season::Summer => [Leaf::Summer, Leaf::Summer],
            Season::Autumn => [Leaf::Autumn, Leaf::Autumn],
            Season::Winter => [Leaf::Winter, Leaf::Snowed],
        }
    };
    let now = leaves(air.year.season);
    let next = leaves(if air.year.turn > 0.0 { air.year.season.next() } else { air.year.season });
    PICS.with(|pics| {
        let mut pics = pics.borrow_mut();
        if pics.len() > 480 {
            pics.retain(|p, _| !matches!(p, Pic::Dressed(_, _, leaf, ..) if !now.contains(leaf) && !next.contains(leaf)));
        }
    });
    let missing = PICS.with(|pics| {
        let pics = pics.borrow();
        let all = Wood::ALL.iter().flat_map(|&w| (0..VARIANTS).map(move |v| Pic::Tree(w, v))).chain(Wood::ALL.iter().map(|&w| Pic::Log(w))).chain(Wood::ALL.iter().flat_map(|&w| (0..VARIANTS).flat_map(move |v| [Pic::Stump(w, v), Pic::OldStump(w, v)]))).chain(Wood::ALL.iter().flat_map(|&w| [Pic::Felled(w), Pic::Pile(w)])).chain([Pic::Block]);
        let dressed = now.into_iter().chain(next).flat_map(|leaf| Wood::ALL.iter().flat_map(move |&w| (0..VARIANTS).map(move |v| Pic::Dressed(w, v, leaf, 0, false))));
        all.into_iter().chain(dressed).find(|p| !pics.contains_key(p))
    });
    if let Some(p) = missing {
        pic(p);
    }
}

fn variant(x: i32, y: i32) -> u32 {
    crate::ink::hash(x, y, 0x5eed_7ee5) % VARIANTS
}

pub fn carried(wood: Wood) -> Img {
    pic(Pic::Log(wood)).0.clone()
}

pub fn paint(run: &Run, origin: (i32, i32), (w, h): (i32, i32), feet: f32, knights: &[(i32, i32)], focus: Option<u32>) -> Option<(Img, Img)> {
    paint_in(run, origin, (w, h), feet, knights, focus, &super::ambient::Air::still())
}

pub fn paint_in(run: &Run, origin: (i32, i32), (w, h): (i32, i32), feet: f32, knights: &[(i32, i32)], focus: Option<u32>, air: &super::ambient::Air) -> Option<(Img, Img)> {
    warm_one(air);
    let tick = run.tick;
    let woods = &run.kingdom.woods;
    let (tx0, tx1) = (origin.0.div_euclid(TILE) - 2, (origin.0 + w).div_euclid(TILE) + 2);
    let (ty0, ty1) = (origin.1.div_euclid(TILE) - 1, (origin.1 + h).div_euclid(TILE) + 5);
    let (ux, uy) = timber::block_spot();
    let (bx, by) = ((ux * super::arena::UNIT) as i32, (uy * super::arena::UNIT) as i32);
    let shares = run.wood_shares();
    let (sx, sy) = crate::world::wishes::delve_stand();
    let (px0, py0) = ((sx - 10) * TILE - 8, (sy + 6) * TILE - 8);
    let (px1, py1) = ((sx - 6) * TILE + 8, (sy + 13) * TILE + 8);
    let path_seen = px1 > origin.0 && px0 < origin.0 + w && py1 > origin.1 && py0 < origin.1 + h + 40;
    let block_seen = bx > origin.0 - 60 && bx < origin.0 + w + 60 && by > origin.1 - 20 && by < origin.1 + h + 60;
    let places: Vec<(i32, i32, Wood, bool)> = (ty0..=ty1)
        .flat_map(|ty| (tx0..=tx1).map(move |tx| (tx, ty)))
        .filter_map(|(tx, ty)| timber::tree_at(tx, ty).map(|k| (tx, ty, k, timber::left_of(&shares, (tx as i16, ty as i16)))))
        .collect();
    let trees: Vec<(i32, i32, Wood)> = places.iter().filter(|p| p.3).map(|&(x, y, k, _)| (x, y, k)).collect();
    let taken: Vec<(i32, i32, Wood)> = places.iter().filter(|p| !p.3 && crate::ink::hash(p.0, p.1, 0x57b9) % 3 != 0).map(|&(x, y, k, _)| (x, y, k)).collect();
    let laid: Vec<_> = woods.laid.iter().filter(|l| (tx0..=tx1).contains(&i32::from(l.at.0)) && (ty0..=ty1).contains(&i32::from(l.at.1))).collect();
    if trees.is_empty() && taken.is_empty() && laid.is_empty() && !block_seen && !path_seen {
        return None;
    }
    let (mut back, mut front) = (Img::new(w, h), Img::new(w, h));
    let mut pops: Vec<(i32, i32, u64, &'static str, char)> = Vec::new();
    if path_seen && crate::world::plan::tabula() {
        for &(x, y, ink) in path_pixels((bx, by)).iter() {
            back.put(x - origin.0, y - origin.1, ink);
        }
    }
    fn layer<'a>(back: &'a mut Img, front: &'a mut Img, row: i32, feet: f32) -> &'a mut Img {
        if row as f32 <= feet + 2.0 { back } else { front }
    }
    let stamp = |back: &mut Img, front: &mut Img, base_row: i32, d: &Drawn, (x, y): (i32, i32)| {
        let (im, o) = &**d;
        layer(back, front, base_row, feet).stamp(im, x - o.0 - origin.0, y - o.1 - origin.1);
    };
    for &(tx, ty, kind) in &taken {
        let (px, py) = (tx * TILE + TILE / 2, ty * TILE + TILE - 3);
        stamp(&mut back, &mut front, py, &pic(Pic::OldStump(kind, variant(tx, ty))), (px, py));
    }
    for (tx, ty, kind) in trees {
        let at = (tx as i16, ty as i16);
        let (px, py) = (tx * TILE + TILE / 2, ty * TILE + TILE - 3);
        let v = variant(tx, ty);
        if let Some(Stump { fell, .. }) = woods.stumps.iter().rev().find(|s| s.at == at) {
            stamp(&mut back, &mut front, py, &pic(Pic::Stump(kind, v)), (px, py));
            let since = tick.saturating_sub(*fell);
            if since < LIES {
                pops.push((px - origin.0, py - origin.1 - 30, since, "TIMBER!", '5'));
            }
            if let Some((_, t)) = woods.duet.filter(|d| d.0 == at && tick.saturating_sub(d.1) < POPS * 2) {
                pops.push((px - origin.0, py - origin.1 - 42, tick.saturating_sub(t) / 2, "TOGETHER!", 'C'));
            }
            if since < FALLS {
                let tree = match dressed(air, kind, v, (tx, ty), (px, py)) {
                    Pic::Dressed(w, v, leaf, _, dim) => pic(Pic::Dressed(w, v, leaf, 0, dim)),
                    p => pic(p),
                };
                let t = (since as f32 + 1.0) / FALLS as f32;
                let dir = woods.stumps.iter().rev().find(|s| s.at == at).map_or(1, |s| if s.dir < 0 { -1 } else { 1 });
                let fallen = toppled(&tree.0, tree.1, f32::from(dir as i8) * t * t * std::f32::consts::FRAC_PI_2);
                let to = layer(&mut back, &mut front, py, feet);
                to.stamp(&fallen.0, px - fallen.1.0 - origin.0, py - fallen.1.1 - origin.1);
                continue;
            }
            if since < LIES {
                let felled = pic(Pic::Felled(kind));
                let half = felled.0.w / 2;
                let dir = woods.stumps.iter().rev().find(|s| s.at == at).map_or(1, |s| if s.dir < 0 { -1 } else { 1 });
                let felled = if dir < 0 { Rc::new((felled.0.flip_h(), (felled.0.w - 1 - felled.1.0, felled.1.1))) } else { felled };
                stamp(&mut back, &mut front, py + 1, &felled, (px + dir * (half - 2), py + 1));
            }

            continue;
        }
        let struck = woods.notches.iter().find(|n| n.at == at && n.grade > 0).map(|n| n.struck).filter(|&s| tick.saturating_sub(s) < SHAKES);
        let shake = struck.map_or(0, |s| if (tick - s) % 4 < 2 { 1 } else { -1 });
        let look = match dressed(air, kind, v, (tx, ty), (px, py)) {
            Pic::Dressed(w, v, leaf, _, dim) if struck.is_some() => Pic::Dressed(w, v, leaf, 0, dim),
            p => p,
        };
        stamp(&mut back, &mut front, py, &pic(look), (px + shake, py));
        if let Some(n) = woods.notches.iter().find(|n| n.at == at).filter(|n| tick.saturating_sub(n.struck) < POPS) {
            let (word, ink) = grade_word(n.grade);
            pops.push((px - origin.0, py - origin.1 - 24, tick - n.struck, word, ink));
        }
        if let Some((_, t)) = woods.duet.filter(|d| d.0 == at && tick.saturating_sub(d.1) < POPS * 2) {
            pops.push((px - origin.0, py - origin.1 - 36, tick.saturating_sub(t) / 2, "TOGETHER!", 'C'));
        }
        if let Some(s) = struck {
            let age = (tick - s) as i32;
            let to = layer(&mut back, &mut front, py, feet);
            for k in 0..4i32 {
                let (cx, cy) = (px - origin.0 + (k - 2) * (age / 2 + 1), py - origin.1 - 6 - age + (k % 2) * age / 2);
                to.put(cx, cy, if k % 2 == 0 { 'O' } else { 'o' });
            }
        }
        if let Some(s) = woods.notches.iter().find(|n| n.at == at && n.grade > 0).map(|n| n.struck).filter(|&s| tick.saturating_sub(s) < DRIFTS) {
            let age = (tick - s) as i32;
            let tree = pic(Pic::Tree(kind, v));
            let crown = py - tree.1.1 + 6;
            let inks = match dressed(air, kind, v, (tx, ty), (px, py)) {
                Pic::Dressed(Wood::Oak, _, Leaf::Autumn, ..) => ('R', 'o'),
                Pic::Dressed(_, _, Leaf::Autumn, ..) => ('O', 't'),
                Pic::Dressed(_, _, Leaf::Winter | Leaf::Snowed, ..) => ('W', 'V'),
                _ => ('M', 'y'),
            };
            let to = layer(&mut back, &mut front, py, feet);
            for k in 0..5i32 {
                let sway = ((age as f32 * 0.25 + k as f32 * 1.7).sin() * 3.0) as i32;
                let (lx, ly) = (px - origin.0 + (k - 2) * 5 + sway, crown - origin.1 + age * (2 + k % 2) / 3 + k * 2);
                to.put(lx, ly, if k % 2 == 0 { inks.0 } else { inks.1 });
            }
        }
    }
    for l in laid {
        let (px, py) = (i32::from(l.at.0) * TILE + TILE / 2, i32::from(l.at.1) * TILE + TILE - 4);
        stamp(&mut back, &mut front, py, &pic(Pic::Log(l.wood)), (px, py));
        let age = tick.saturating_sub(l.tick);
        if age < 4 * crate::rules::HZ as u64 && (age / 5) % 2 == 0 {
            let to = layer(&mut back, &mut front, py, feet);
            let (gx, gy) = (px - origin.0 + 3, py - origin.1 - 7);
            to.put(gx, gy - 1, 'w');
            to.put(gx - 1, gy, '6');
            to.put(gx + 1, gy, '6');
            to.put(gx, gy + 1, '6');
        }
    }
    if block_seen {
        stamp(&mut back, &mut front, by, &pic(Pic::Block), (bx, by));
        let yard = &run.home.stockyard;
        if let Some((&most, _)) = yard.logs.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))) {
            let pile = pic(Pic::Pile(most));
            stamp(&mut back, &mut front, by - 2, &pile, (bx + 16, by - 2));
            if yard.log_count() > 6 {
                stamp(&mut back, &mut front, by - 1, &pile, (bx + 28, by - 1));
            }
        }
        if woods.chopped > 0 && tick.saturating_sub(woods.chopped) < SHAKES && woods.block_grade > 0 {
            let age = (tick - woods.chopped) as i32;
            let to = layer(&mut back, &mut front, by, feet);
            for k in 0..5i32 {
                to.put(bx - origin.0 + (k - 2) * (age / 2 + 1), by - origin.1 - 7 - age + (k % 2) * 2, if k % 2 == 0 { 'O' } else { 't' });
            }
        }
    }
    for &(kx, ky) in knights {
        open_round(&mut front, kx, ky);
    }
    if let Some(h) = focus.and_then(|id| run.players.get(&id))
        && let Some((at, _)) = run.tree_for(focus.unwrap_or(0))
        && woods.notches.iter().any(|n| n.at == at && n.chops + 2 >= timber::FELL_CHOPS)
    {
        let (mx, my) = timber::tile_middle(at);
        let dir = if h.x < mx { 1 } else { -1 };
        let (sx, sy) = ((mx * super::arena::UNIT) as i32 - origin.0, (my * super::arena::UNIT) as i32 - origin.1 + 4);
        let len = timber::FALL_TILES * TILE;
        for k in (6..len).filter(|k| (k / 2) % 2 == 0) {
            front.put(sx + dir * k, sy - 3, 'T');
            front.put(sx + dir * k, sy + 3, 'T');
        }
        for dy in (-3..=3).filter(|d| d % 2 == 0) {
            front.put(sx + dir * len, sy + dy, 'T');
        }
    }
    if let Some(h) = focus.and_then(|id| run.players.get(&id)) {
        let id = focus.unwrap_or(0);
        let beat = woods.rhythm.get(&id).copied().filter(|&(began, last)| began > 0 && tick.saturating_sub(last) <= timber::LOSE_AFTER);
        let at_block = (h.x - ux).hypot(h.y - uy) < timber::BLOCK_REACH;
        let chops = at_block && run.home.stockyard.log_count() > 0 && h.block.is_none();
        let at_work = (!chops)
            .then(|| run.tree_for(id))
            .flatten()
            .map(|(at, _)| (at, woods.notches.iter().find(|n| n.at == at && n.by == id).map_or(0, |n| n.struck)))
            .map(|(at, arrived)| {
                let (mx, my) = timber::tile_middle(at);
                ((mx * super::arena::UNIT) as i32, (my * super::arena::UNIT) as i32 - 6, arrived)
            })
            .or_else(|| at_block.then_some((bx, by - 4, woods.arrived.get(&id).copied().unwrap_or(0))));
        if let (Some((began, last)), Some((rx, ry, arrived))) = (beat, at_work) {
            beat_ring(&mut front, rx - origin.0, ry - origin.1, tick, began, last, Some(arrived));
            for (&other, _) in run.players.iter().filter(|(k, f)| **k != id && f.hp > 0 && !f.absent && !f.stone && !run.caves.inside(**k) && (f.x - h.x).hypot(f.y - h.y) < 3.0 * crate::rules::TILE_UNITS) {
                let Some(&(fb, _)) = woods.rhythm.get(&other).filter(|&&(b, l)| b > 0 && tick.saturating_sub(l) <= timber::LOSE_AFTER) else { continue };
                let r = tick.saturating_sub(fb) % timber::FELL_BEAT;
                let to_next = (timber::FELL_BEAT - r) % timber::FELL_BEAT;
                let rad = 5.0 + to_next as f32 * 0.9;
                let (cx, cy) = ((rx - origin.0) as f32, (ry - origin.1) as f32);
                for (dx, dy) in [(1.0f32, 0.0f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                    front.put((cx + dx * rad).round() as i32, (cy + dy * rad * 0.6).round() as i32, 'C');
                }
            }
        }
    }
    if block_seen && woods.chopped > 0 && tick.saturating_sub(woods.chopped) < POPS {
        let (word, ink) = grade_word(woods.block_grade);
        pops.push((bx - origin.0, by - origin.1 - 22, tick - woods.chopped, word, ink));
    }
    for (x, y, age, word, ink) in pops {
        pop(&mut front, x, y, age, word, ink);
    }
    Some((back, front))
}

fn toppled(im: &Img, o: (i32, i32), angle: f32) -> (Img, (i32, i32)) {
    let (s, c) = angle.sin_cos();
    let reach = (im.w.max(im.h) as f32 * 1.5) as i32 + 2;
    let mut out = Img::new(2 * reach, 2 * reach);
    for y in 0..out.h {
        for x in 0..out.w {
            let (dx, dy) = ((x - reach) as f32, (y - reach) as f32);
            let (ux, uy) = (dx * c + dy * s, -dx * s + dy * c);
            let (sx, sy) = ((ux + o.0 as f32).round() as i32, (uy + o.1 as f32).round() as i32);
            if let Some(px) = im.get(sx, sy).filter(|_| im.solid(sx, sy)) {
                out.set(x, y, px);
            }
        }
    }
    (out, (reach, reach))
}

pub fn work_feedback(im: &mut Img, run: &Run, focus: Option<u32>, (x, y): (i32, i32), at: (f32, f32), reach: f32, struck_age: Option<u64>, grade: u8) {
    let tick = run.tick;
    if let Some(h) = focus.and_then(|id| run.players.get(&id)).filter(|h| (h.x - at.0).hypot(h.y - at.1) < reach)
        && let Some(&(began, last)) = run.kingdom.woods.rhythm.get(&focus.unwrap_or(0)).filter(|&&(b, l)| b > 0 && tick.saturating_sub(l) <= timber::LOSE_AFTER)
    {
        let _ = h;
        let arrived = struck_age.map(|a| tick.saturating_sub(a));
        beat_ring(im, x, y, tick, began, last, arrived);
    }
    if let Some(age) = struck_age.filter(|&a| a < POPS) {
        let (word, ink) = grade_word(grade);
        pop(im, x, y - 18, age, word, ink);
    }
}

pub fn badges(im: &mut Img, run: &Run, origin: (i32, i32), focus: Option<u32>) {
    let tick = run.tick;
    let woods = &run.kingdom.woods;
    let Some(id) = focus else { return };
    let Some(h) = run.players.get(&id) else { return };
    let (kx, ky) = ((h.x * super::arena::UNIT) as i32 - origin.0, (h.y * super::arena::UNIT) as i32 - origin.1);
    if let Some((who, t)) = woods.record.filter(|r| r.1 > 0 && tick.saturating_sub(r.1) < POPS * 2) {
        if let Some(f) = run.players.get(&who).filter(|f| f.hp > 0 && !f.absent && !run.caves.inside(who)) {
            let (fx, fy) = ((f.x * super::arena::UNIT) as i32 - origin.0, (f.y * super::arena::UNIT) as i32 - origin.1);
            pop(im, fx, fy - 56, tick.saturating_sub(t) / 2, "NEW BEST!", '6');
        }
    }
    if let Some(&(n, last)) = woods.streaks.get(&id).filter(|s| s.0 >= 2 && tick.saturating_sub(s.1) <= timber::STREAK_GAP) {
        let next = woods.next_sure(id);
        let sure = n >= next;
        let best = woods.best.0;
        let word = if sure {
            format!("STREAK X{n}  FIND!")
        } else if best > n && best < next {
            format!("STREAK X{n}  BEST X{best}")
        } else {
            format!("STREAK X{n}  FIND AT {next}")
        };
        let tw = super::ink::text_width(&word);
        im.rect(kx - tw / 2 - 2, ky - 46, tw + 4, 9, if sure { 'a' } else { 'k' });
        im.text(kx - tw / 2, ky - 45, &word, if sure { '6' } else if n >= 3 { '5' } else { 'h' });
        let left = timber::STREAK_GAP.saturating_sub(tick.saturating_sub(last));
        let bw = ((tw + 4) as u64 * left / timber::STREAK_GAP.max(1)) as i32;
        let low = left * 10 < timber::STREAK_GAP * 3;
        im.rect(kx - tw / 2 - 2, ky - 37, tw + 4, 2, 'k');
        if bw > 0 && (!low || (tick / 9) % 2 == 0) {
            im.rect(kx - tw / 2 - 2, ky - 37, bw, 1, if low { 'j' } else if sure { '6' } else { '5' });
        }
        if sure && (tick / 4) % 3 == 0 {
            let gx = kx + tw / 2 + 2;
            im.put(gx, ky - 47, 'w');
            im.put(gx - 1, ky - 46, '6');
            im.put(gx + 1, ky - 46, '6');
            im.put(gx, ky - 45, '6');
        }
    }
    for (&other, f) in run.players.iter().filter(|(k, f)| **k != id && f.hp > 0 && !f.absent && !f.stone && !run.caves.inside(**k)) {
        if let Some(&(n, _)) = woods.streaks.get(&other).filter(|s| s.0 >= 3 && tick.saturating_sub(s.1) <= timber::STREAK_GAP) {
            let word = format!("X{n}");
            let (fx, fy) = ((f.x * super::arena::UNIT) as i32 - origin.0, (f.y * super::arena::UNIT) as i32 - origin.1);
            let tw = super::ink::text_width(&word);
            im.rect(fx - tw / 2 - 1, fy - 44, tw + 2, 8, 'k');
            im.text(fx - tw / 2, fy - 43, &word, if n >= woods.next_sure(other) { '6' } else { '5' });
        }
    }
    let gem = woods.gems.contains_key(&id);
    let relay = woods.relay.get(&id).copied().or(gem.then_some((1, 0, (0, 0))));
    if let Some((n, _, _)) = relay.filter(|r| r.0 >= 2 || gem) {
        let strides = u32::from(n.saturating_sub(1));
        let base = woods.gems.get(&id).copied().unwrap_or(0);
        let worth = base * (2 + strides) / 2;
        let jewel = base >= JEWEL;
        let what = if jewel { "JEWEL" } else { "GEM" };
        let word = match (gem, n >= 2) {
            (true, true) => format!("RELAY X{n}  {what} {worth}"),
            (true, false) => format!("{what} {worth}"),
            (false, _) => format!("RELAY X{n}"),
        };
        let tw = super::ink::text_width(&word);
        im.rect(kx - tw / 2 - 2, ky - 56, tw + 4, 9, 'k');
        im.text(kx - tw / 2, ky - 55, &word, if jewel { '3' } else if n >= timber::RELAY_PAYS { '5' } else { 'h' });
    }
}

pub const JEWEL: u32 = crate::rules::quarrying::JEWEL;

pub fn gem_glint(im: &mut Img, (gx, gy): (i32, i32), worth: u32, tick: u64) {
    if (tick / 5) % 3 == 0 {
        return;
    }
    let jewel = worth >= JEWEL;
    let ink = if jewel { '3' } else { '6' };
    im.put(gx, gy, 'w');
    im.put(gx - 1, gy + 1, ink);
    im.put(gx + 1, gy + 1, ink);
    im.put(gx, gy + 2, ink);
    if jewel && (tick / 5) % 6 == 1 {
        for (dx, dy) in [(-3, 1), (3, 1), (0, -2), (0, 4)] {
            im.put(gx + dx, gy + dy, 'w');
        }
    }
}

fn path_pixels((bx, by): (i32, i32)) -> Rc<Vec<(i32, i32, char)>> {
    thread_local! {
        static PATH: RefCell<Option<((i32, i32), Rc<Vec<(i32, i32, char)>>)>> = const { RefCell::new(None) };
    }
    PATH.with(|p| {
        let mut p = p.borrow_mut();
        if let Some((at, px)) = p.as_ref().filter(|(at, _)| *at == (bx, by)) {
            let _ = at;
            return Rc::clone(px);
        }
        let (sx, sy) = crate::world::wishes::delve_stand();
        let mid = |t: (i32, i32)| (t.0 * TILE + TILE / 2, t.1 * TILE + TILE / 2);
        let points = [mid((sx - 7, sy + 6)), mid((sx - 9, sy + 8)), (bx, by), mid((sx - 10, sy + 12))];
        let mut out = std::collections::BTreeMap::new();
        for pair in points.windows(2) {
            let ((ax, ay), (cx, cy)) = (pair[0], pair[1]);
            let steps = (cx - ax).abs().max((cy - ay).abs()).max(1);
            for k in 0..=steps {
                let (px, py) = (ax + (cx - ax) * k / steps, ay + (cy - ay) * k / steps);
                for dy in -5..=5i32 {
                    for dx in -5..=5i32 {
                        let (x, y) = (px + dx, py + dy);
                        let r = dx * dx + dy * dy;
                        let rag = crate::ink::hash(x, y, 0x9a7) % 7;
                        let ink = if r <= 5 {
                            if rag == 0 { 'o' } else if rag == 1 { 'I' } else { 'P' }
                        } else if r <= 14 || (r <= 24 && rag < 3) {
                            if rag < 2 { 'P' } else { 'N' }
                        } else {
                            continue;
                        };
                        let rank = if r <= 5 { 2 } else { 1 };
                        let e = out.entry((x, y)).or_insert((0u8, ink));
                        if rank > e.0 {
                            *e = (rank, ink);
                        }
                    }
                }
            }
        }
        let px: Rc<Vec<(i32, i32, char)>> = Rc::new(out.into_iter().map(|((x, y), (_, ink))| (x, y, ink)).collect());
        *p = Some(((bx, by), Rc::clone(&px)));
        px
    })
}

const POPS: u64 = 18;

fn grade_word(grade: u8) -> (&'static str, char) {
    match grade {
        2 => ("CLEAN!", '5'),
        1 => ("GOOD", 'h'),
        _ => ("MISS", 'j'),
    }
}

fn pop(im: &mut Img, x: i32, y: i32, age: u64, word: &str, ink: char) {
    let rise = (age as i32) / 2;
    let tw = super::ink::text_width(word);
    let (x0, y0) = (x - tw / 2, y - rise);
    im.rect(x0 - 2, y0 - 1, tw + 4, 9, 'k');
    im.text(x0, y0, word, ink);
}

fn ring(im: &mut Img, cx: f32, cy: f32, rx: f32, ry: f32, ch: char) {
    let steps = ((rx + ry) * 4.0) as i32 + 8;
    for k in 0..steps {
        let a = k as f32 / steps as f32 * std::f32::consts::TAU;
        im.put((cx + a.cos() * rx).round() as i32, (cy + a.sin() * ry).round() as i32, ch);
    }
}

fn beat_ring(im: &mut Img, x: i32, y: i32, tick: u64, began: u64, last: u64, arrived: Option<u64>) {
    let r = tick.saturating_sub(began) % timber::FELL_BEAT;
    let to_next = (timber::FELL_BEAT - r) % timber::FELL_BEAT;
    let dev = r.min(timber::FELL_BEAT - r);
    let flinch = tick.saturating_sub(last) < timber::FLINCH_TICKS;
    let ink = if flinch { 'j' } else if dev <= timber::CLEAN_WINDOW { '5' } else if dev <= timber::GOOD_WINDOW { 'H' } else { 'j' };
    ring(im, x as f32, y as f32, 6.0, 4.0, 'k');
    ring(im, x as f32, y as f32, 5.0, 3.0, ink);
    let wide = 5.0 + to_next as f32 * 0.9;
    if to_next > 0 && wide > 5.5 {
        ring(im, x as f32, y as f32, wide, wide * 0.6, ink);
    }
    if last > began && arrived.is_some_and(|a| tick.saturating_sub(a) < GHOST) {
        let r = last.saturating_sub(began) % timber::FELL_BEAT;
        let (ghost, ink) = if r == 0 {
            (5.0, 'w')
        } else if r > timber::FELL_BEAT / 2 {
            (5.0 + (timber::FELL_BEAT - r) as f32 * 0.9, 'v')
        } else {
            ((5.0 - r as f32 * 0.6).max(1.5), 'o')
        };
        let steps = ((ghost * 1.6) * 4.0) as i32 + 8;
        for k in (0..steps).step_by(2) {
            let a = k as f32 / steps as f32 * std::f32::consts::TAU;
            im.put((x as f32 + a.cos() * ghost).round() as i32, (y as f32 + a.sin() * ghost * 0.6).round() as i32, ink);
        }
    }
}

const GHOST: u64 = 14;

fn open_round(front: &mut Img, kx: i32, ky: i32) {
    let (x0, x1) = ((kx - 20).max(0), (kx + 20).min(front.w));
    let (y0, y1) = ((ky - 34).max(0), (ky + 8).min(front.h));
    for y in y0..y1 {
        for x in x0..x1 {
            if !front.solid(x, y) {
                continue;
            }
            let r = (((x - kx) as f32) / 17.0).hypot(((y - (ky - 11)) as f32) / 23.0);
            if r < 0.65 || (r < 1.0 && super::ink::bayer(x, y) < (1.0 - r) / 0.35) {
                front.clear(x, y);
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/render/overworld__woods_art_tests.rs"]
mod tests;
