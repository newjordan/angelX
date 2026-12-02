//! The knocking drawn (`rules::caves::knocking`): the dark past the
//! chamber, the mouths in its rock, the knockers, the bolts, the piece a
//! knight is about to lay traced on the dark ahead of them, and the three
//! pieces offered on a little scroll, as the genie offers wishes.

use super::cave_paint;
use crate::ink::{Img, bayer, hash, text_width};
use crate::rules::caves::knocking::{self, Feature, Knocker, Knocking, Laid, Piece};
use crate::rules::caves::world::{self, Cave, CELL, MAP_H, MAP_W, NATIVE_H, NATIVE_W};
use crate::rules::caves::Field;
use std::sync::OnceLock;

fn wash(im: &mut Img, x: i32, y: i32, ch: char, a: f32) {
    if bayer(x, y) < a {
        im.put(x, y, ch);
    }
}

pub(crate) fn darken(cave: &mut Cave, mask: &[u8]) {
    for y in 0..MAP_H {
        for x in 0..MAP_W {
            if mask[(y * MAP_W + x) as usize] != 0 {
                continue;
            }
            if let Some(c) = cave.at_mut(x, y) {
                c.flags = (c.flags & world::FL_SEEN) | world::FL_WALL | world::FL_HARD;
                c.fluid = world::FLUID_NONE;
                c.amount = 0;
                c.fire = 0;
                c.steam = 0;
            }
        }
    }
}

pub(crate) fn unsee(cave: &mut Cave, mask: &[u8]) {
    let mut near = vec![false; mask.len()];
    for y in 0..MAP_H {
        for x in 0..MAP_W {
            if mask[(y * MAP_W + x) as usize] == 0 {
                continue;
            }
            for dy in -2..=3 {
                for dx in -2..=2 {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx >= 0 && ny >= 0 && nx < MAP_W && ny < MAP_H {
                        near[(ny * MAP_W + nx) as usize] = true;
                    }
                }
            }
        }
    }
    for y in 0..MAP_H {
        for x in 0..MAP_W {
            let i = (y * MAP_W + x) as usize;
            if mask[i] == 0 && !near[i] {
                if let Some(c) = cave.at_mut(x, y) {
                    c.flags &= !world::FL_SEEN;
                }
            }
        }
    }
}

struct Sheet {
    frames: Vec<Vec<String>>,
}

fn parse(text: &str) -> Sheet {
    let mut frames = vec![Vec::new()];
    for line in text.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if line == "|" {
            frames.push(Vec::new());
            continue;
        }
        frames.last_mut().unwrap().push(line.to_string());
    }
    frames.retain(|f| !f.is_empty());
    Sheet { frames }
}

static KNOCKER: OnceLock<Sheet> = OnceLock::new();
static CHEST: OnceLock<Sheet> = OnceLock::new();
static CAGE: OnceLock<Sheet> = OnceLock::new();

pub(crate) fn stamp_elevators(im: &mut Img, elevators: &[crate::rules::caves::elevators::Elevator], depth: u16, near: Option<(i32, i32)>, cam: (i32, i32), tick: u32) {
    let s = CAGE.get_or_init(|| parse(include_str!("../../../assets/cave_props/cage-hand.ink")));
    let refs: Vec<&str> = s.frames[0].iter().map(String::as_str).collect();
    let pic = Img::from_rows(&refs);
    for e in elevators {
        let top = e.layer == depth;
        if !top && e.layer + 1 != depth {
            continue;
        }
        let (px, py) = cave_paint::cell_px(i32::from(e.x), i32::from(e.y));
        let (fx, fy) = (px - cam.0, py - cam.1 + 4);
        if top {
            im.rect(fx - 5, fy - 6, 11, 7, 'k');
            im.frame(fx - 6, fy - 7, 13, 9, 'B');
            im.rect(fx - 6, fy - 7, 13, 1, 'r');
            for y in fy - 5..fy + 1 {
                im.put(fx, y, 'j');
            }
            im.rect(fx - 7, fy - 30, 1, 23, 'B');
            im.rect(fx + 7, fy - 30, 1, 23, 'B');
            im.rect(fx - 8, fy - 31, 17, 2, 'r');
            im.put(fx, fy - 29, 'J');
            for y in fy - 28..fy - 6 {
                im.put(fx, y, if (y + (tick / 6) as i32) % 3 == 0 { 'J' } else { 'j' });
            }
        } else {
            for y in (fy - pic.h - 40).max(0)..fy - pic.h + 1 {
                im.put(fx, y, if (y + (tick / 6) as i32) % 3 == 0 { 'J' } else { 'j' });
            }
            for dx in -(pic.w / 2)..=(pic.w / 2) {
                wash(im, fx + dx, fy + 1, 'k', 0.5);
            }
            im.stamp(&pic, fx - pic.w / 2, fy - pic.h + 1);
        }
        if near.is_some_and(|at| (at.0 - i32::from(e.x)).abs().max((at.1 - i32::from(e.y)).abs()) <= 4) {
            let to = if top { e.layer + 1 } else { e.layer };
            let word = format!("SPACE: {} TO {to}", if top { "DOWN" } else { "UP" });
            let w = text_width(&word) + 6;
            let y = if top { fy - 42 } else { fy - pic.h - 10 };
            im.rect(fx - w / 2, y, w, 9, 'k');
            im.text(fx - w / 2 + 3, y + 1, &word, 'h');
        }
    }
}

pub(crate) fn stamp_cage(im: &mut Img, cage: &knocking::Cage, near: Option<(i32, i32)>, cam: (i32, i32), tick: u32) {
    let s = CAGE.get_or_init(|| parse(include_str!("../../../assets/cave_props/cage-hand.ink")));
    let refs: Vec<&str> = s.frames[0].iter().map(String::as_str).collect();
    let pic = Img::from_rows(&refs);
    let (px, py) = cave_paint::cell_px(i32::from(cage.x), i32::from(cage.y));
    let (fx, fy) = (px - cam.0, py - cam.1 + 4);
    for y in (fy - pic.h - 40).max(0)..fy - pic.h + 1 {
        im.put(fx, y, if (y + (tick / 6) as i32) % 3 == 0 { 'J' } else { 'j' });
    }
    for dx in -(pic.w / 2)..=(pic.w / 2) {
        wash(im, fx + dx, fy + 1, 'k', 0.5);
    }
    im.stamp(&pic, fx - pic.w / 2, fy - pic.h + 1);
    let swing = [0, 1, 1, 0, -1, -1][((tick / 8) % 6) as usize];
    im.put(fx + swing, fy - 9, '5');
    im.put(fx + swing, fy - 8, '4');
    let near = near.is_some_and(|at| (at.0 - i32::from(cage.x)).abs().max((at.1 - i32::from(cage.y)).abs()) <= 4);
    let word = format!("DOWN · FLOOR {}", cage.floor);
    let w = text_width(&word) + 6;
    im.rect(fx - w / 2, fy - pic.h - 10, w, 9, 'k');
    im.text(fx - w / 2 + 3, fy - pic.h - 9, &word, if near && (tick / 10) % 2 == 0 { '^' } else { ']' });
}

fn chest_img(open: bool) -> Img {
    let s = CHEST.get_or_init(|| parse(include_str!("../../../assets/cave_props/chest-hand.ink")));
    let rows = &s.frames[usize::from(open) % s.frames.len()];
    let refs: Vec<&str> = rows.iter().map(String::as_str).collect();
    Img::from_rows(&refs)
}

pub(crate) fn stamp_handlines(im: &mut Img, lines: &[crate::rules::caves::handrails::HandLine], depth: u16, laying: Option<(i16, i16)>, cam: (i32, i32), tick: u32) {
    for l in lines.iter().filter(|l| l.layer == depth) {
        let n = l.cells.len();
        for i in 0..n {
            let (x, y) = l.cell(i);
            let mut across = false;
            let mut up = false;
            for j in [i.checked_sub(1), Some(i + 1).filter(|j| *j < n)].into_iter().flatten() {
                let o = l.cell(j);
                if o.1 == y {
                    across = true;
                } else {
                    up = true;
                }
            }
            if !across && !up {
                across = true;
            }
            let (ox, oy) = (x * CELL - cam.0, y * CELL - cam.1);
            if across {
                for sx in [1, 4, 7] {
                    im.rect(ox + sx, oy + 1, 1, 6, 'B');
                }
                im.rect(ox, oy + 2, CELL, 1, 'J');
                im.rect(ox, oy + 5, CELL, 1, 'J');
            }
            if up {
                for sy in [1, 4, 7] {
                    im.rect(ox + 1, oy + sy, 6, 1, 'B');
                }
                im.rect(ox + 2, oy, 1, CELL, 'J');
                im.rect(ox + 5, oy, 1, CELL, 'J');
            }
        }
        if laying.is_some() && laying == l.cells.first().copied() && n > 0 {
            let (x, y) = l.cell(n - 1);
            if (tick / 6) % 2 == 0 {
                im.frame(x * CELL - cam.0 - 1, y * CELL - cam.1 - 1, CELL + 2, CELL + 2, 'T');
            }
        }
    }
}

pub(crate) fn stamp_line_carts(im: &mut Img, lines: &[crate::rules::caves::handrails::HandLine], depth: u16, cam: (i32, i32), tick: u32) {
    for l in lines.iter().filter(|l| l.layer == depth && l.cells.len() >= 2) {
        let (px, py) = l.cart_px();
        let i = (l.cart_milli() / 1000) as usize;
        let a = l.cell(i);
        let b = l.cell((i + 1).min(l.cells.len() - 1));
        let across = a.1 == b.1;
        let pic = super::cave_props::cart(across, None);
        let bob = if l.ride.is_some() && (tick / 2) % 2 == 0 { -1 } else { 0 };
        im.stamp(&pic, px - cam.0 - pic.w / 2, py - cam.1 + 4 - pic.h + 2 + bob);
    }
}

pub(crate) fn stamp_rails(im: &mut Img, k: &Knocking, cam: (i32, i32)) {
    for r in &k.rails {
        let across = r.dir % 2 == 1;
        for i in 0..knocking::RAIL_LEN {
            let (x, y) = r.cell(i);
            let (ox, oy) = (x * CELL - cam.0, y * CELL - cam.1);
            if across {
                for sx in [1, 4, 7] {
                    im.rect(ox + sx, oy + 1, 1, 6, 'B');
                }
                im.rect(ox, oy + 2, CELL, 1, 'J');
                im.rect(ox, oy + 5, CELL, 1, 'J');
            } else {
                for sy in [1, 4, 7] {
                    im.rect(ox + 1, oy + sy, 6, 1, 'B');
                }
                im.rect(ox + 2, oy, 1, CELL, 'J');
                im.rect(ox + 5, oy, 1, CELL, 'J');
            }
        }
    }
}

pub(crate) fn stamp_carts(im: &mut Img, k: &Knocking, cam: (i32, i32), tick: u32) {
    for r in &k.rails {
        let across = r.dir % 2 == 1;
        let pic = super::cave_props::cart(across, None);
        let m = r.cart_milli() as i32;
        let (x0, y0) = cave_paint::cell_px(r.cell(0).0, r.cell(0).1);
        let (ax, ay) = knocking::ahead(r.dir);
        let (px, py) = (x0 + ax * m * CELL / 1000 - cam.0, y0 + ay * m * CELL / 1000 - cam.1 + 4);
        let riding = r.ride.is_some();
        let bob = if riding && (tick / 2) % 2 == 0 { -1 } else { 0 };
        if riding {
            let going = if r.far { -1 } else { 1 };
            for i in 1..8 {
                let (sx, sy) = (px - ax * going * (i * 3), py - ay * going * (i * 3) - 3);
                im.put(sx, sy, if i < 4 { 'J' } else { 'j' });
                im.put(sx + ay, sy + ax, 'j');
            }
            for i in 0..3 {
                let h = hash(i, tick as i32, u32::from(r.x as u16));
                im.put(px - ax * going * 6 + (h % 5) as i32 - 2, py + 1 - (h >> 4) as i32 % 3, if i == 0 { '5' } else { 'T' });
            }
        }
        im.stamp(&pic, px - pic.w / 2, py - pic.h + 2 + bob);
    }
}

pub(crate) fn stamp_chests(im: &mut Img, k: &Knocking, near: Option<(i32, i32)>, cam: (i32, i32), tick: u32) {
    for c in &k.chests {
        let (px, py) = cave_paint::cell_px(i32::from(c.x), i32::from(c.y));
        let (fx, fy) = (px - cam.0, py - cam.1 + 4);
        let open = c.opened != 0;
        let pic = chest_img(open);
        for dx in -(pic.w / 2)..=(pic.w / 2) {
            wash(im, fx + dx, fy + 1, 'k', 0.5);
        }
        im.stamp(&pic, fx - pic.w / 2, fy - pic.h + 1);
        if open {
            let age = tick.saturating_sub(c.opened);
            if age < 45 {
                for i in 0..8 {
                    let h = hash(i, i32::from(c.x), u32::from(c.y as u16));
                    let a = (h % 628) as f32 / 100.0;
                    let r = (age as f32) * 0.6 + (h >> 10) as f32 % 4.0;
                    let x = fx + (a.cos() * r) as i32;
                    let y = fy - 8 + (a.sin() * r * 0.6) as i32 - (age as i32) / 3;
                    im.put(x, y, if age < 20 { 'T' } else { 'O' });
                }
            }
        } else {
            if (tick + u32::from(c.x as u16) * 7) % 60 < 4 {
                im.put(fx - 3, fy - 8, 'T');
                im.put(fx - 2, fy - 9, 'O');
            }
            if near.is_some_and(|at| (at.0 - i32::from(c.x)).abs().max((at.1 - i32::from(c.y)).abs()) <= 3) {
                let word = "E: OPEN";
                let w = text_width(word) + 6;
                im.rect(fx - w / 2, fy - pic.h - 11, w, 9, 'k');
                im.text(fx - w / 2 + 3, fy - pic.h - 10, word, 'T');
            }
        }
    }
}
static GNASHER: OnceLock<Sheet> = OnceLock::new();
static GUARDIAN: OnceLock<Sheet> = OnceLock::new();

fn sheet(kind: u8) -> &'static Sheet {
    if kind == knocking::GUARDIAN {
        GUARDIAN.get_or_init(|| parse(include_str!("../../../assets/cave_props/guardian-hand.ink")))
    } else if kind == knocking::GNASHER {
        GNASHER.get_or_init(|| parse(include_str!("../../../assets/cave_props/gnasher-hand.ink")))
    } else {
        KNOCKER.get_or_init(|| parse(include_str!("../../../assets/cave_props/knocker-hand.ink")))
    }
}

fn frame_rows(kind: u8, n: usize) -> &'static [String] {
    let s = sheet(kind);
    &s.frames[n % s.frames.len()]
}

fn figure(n: &Knocker, tick: u32) -> Img {
    let moving = n.cool > 0;
    let step = usize::from(moving && (tick / 5) % 2 == 1);
    let (idx, flip) = if n.kind == knocking::GUARDIAN {
        let state = if n.windup > 0 {
            2
        } else if n.bit > 0 && tick < n.bit + 10 {
            3
        } else {
            usize::from((tick / 14) % 2 == 1)
        };
        (state, n.dx < 0)
    } else {
        match (n.dx, n.dy) {
            (1, _) => (3, false),
            (-1, _) => (3, true),
            (_, -1) => (2, false),
            _ => (step, false),
        }
    };
    let rows = frame_rows(n.kind, idx);
    let hurt = tick < n.hurt + 4 && n.hurt > 0;
    let rows: Vec<String> = if hurt {
        rows.iter().map(|r| r.chars().map(|c| if c == ' ' { ' ' } else if c == 'k' { 'k' } else { 'H' }).collect()).collect()
    } else {
        rows.to_vec()
    };
    let refs: Vec<&str> = rows.iter().map(String::as_str).collect();
    let im = Img::from_rows(&refs);
    if flip { im.flip_h() } else { im }
}

fn feet(n: &Knocker, cam: (i32, i32)) -> (i32, i32) {
    let (px, py) = cave_paint::cell_px(i32::from(n.x), i32::from(n.y));
    let (sx, sy) = n.stride();
    (px + sx - cam.0, py + sy - cam.1 + 3)
}

pub(crate) fn stamp_knockers(im: &mut Img, k: &Knocking, cam: (i32, i32), tick: u32) {
    let mut order: Vec<&Knocker> = k.knockers.iter().collect();
    order.sort_by_key(|n| (feet(n, cam).1, n.id));
    for n in order {
        let mut fig = figure(n, tick);
        let (mut fx, fy) = feet(n, cam);
        if tick < n.bit + 6 && n.bit > 0 {
            fx += i32::from(n.dx) * 2;
        }
        let lunge_y = if tick < n.bit + 6 && n.bit > 0 { i32::from(n.dy) * 2 } else { 0 };
        let age = tick.saturating_sub(n.born);
        if n.kind == knocking::GUARDIAN {
            stamp_slam_ring(im, n, (fx, fy), tick);
        }
        if age < n.emerge() {
            let shown = (fig.h * (age as i32 + 2) / (n.emerge() as i32 + 2)).clamp(1, fig.h);
            let mut part = Img::new(fig.w, fig.h);
            for y in fig.h - shown..fig.h {
                for x in 0..fig.w {
                    if let Some(c) = fig.get(x, y - (fig.h - shown)) {
                        part.set(x, y, c);
                    }
                }
            }
            fig = part;
            for i in 0..4 {
                let h = hash(i, age as i32, u32::from(n.id));
                let gx = fx - 5 + (h % 11) as i32;
                let gy = fy - 1 - ((h >> 8) % 4) as i32 - (age as i32 % 3);
                im.put(gx, gy, if i % 2 == 0 { 'j' } else { ')' });
            }
        }
        for dx in -(fig.w / 2 - 1)..=(fig.w / 2 - 1) {
            wash(im, fx + dx, fy, 'k', 0.45);
        }
        im.stamp(&fig, fx - fig.w / 2, fy - fig.h + 1 + lunge_y);
        if n.kind == knocking::GNASHER && n.hp <= 2 && (tick / 4) % 2 == 0 {
            im.put(fx, fy - fig.h - 1, '%');
        }
    }
}

fn stamp_slam_ring(im: &mut Img, n: &Knocker, (fx, fy): (i32, i32), tick: u32) {
    let reach = (knocking::SLAM_REACH * CELL + CELL / 2) as f32;
    let ring = |im: &mut Img, r: f32, ch: char, dashed: bool| {
        let steps = (r * 6.0) as i32;
        for i in 0..steps {
            let a = i as f32 / steps as f32 * std::f32::consts::TAU;
            if dashed && (i / 3 + (tick / 3) as i32) % 2 == 0 {
                continue;
            }
            im.put(fx + (a.cos() * r) as i32, fy - 2 + (a.sin() * r * 0.62) as i32, ch);
        }
    };
    if n.windup > 0 {
        let left = n.windup.saturating_sub(tick) as f32;
        let filled = 1.0 - left / knocking::SLAM_WINDUP as f32;
        let rr = reach as i32;
        for dy in -rr..=rr {
            for dx in -rr..=rr {
                let d = ((dx * dx) as f32 + ((dy as f32) / 0.62).powi(2)).sqrt();
                if d <= reach && d <= reach * filled.max(0.15) {
                    wash(im, fx + dx, fy - 2 + dy, '8', 0.35 + 0.3 * filled);
                }
            }
        }
        ring(im, reach, if (tick / 4) % 2 == 0 { '7' } else { '%' }, true);
    } else if n.bit > 0 && tick < n.bit + 12 {
        let age = (tick - n.bit) as f32;
        ring(im, reach * (0.4 + age / 10.0), if age < 5.0 { 'T' } else { 'o' }, false);
        ring(im, reach * (0.2 + age / 14.0), 'j', false);
    }
}

pub(crate) fn stamp_mouths(im: &mut Img, k: &Knocking, cave: &Cave, cam: (i32, i32), tick: u32) {
    for m in &k.mouths {
        let at = (i32::from(m.x), i32::from(m.y));
        let drawn = cave_paint::cell_drawn(cave, at, cam);
        if m.stopped > 0 {
            stamp_stopped(im, m, drawn.face.unwrap_or(drawn.top), tick);
            continue;
        }
        let left = m.next.saturating_sub(tick);
        let soon = left < 45;
        let breath = (tick / 5 + u32::from(m.x as u16)) % 6;
        let r = drawn.face.unwrap_or(drawn.top);
        let (cx, cy) = (r.x + r.w / 2, r.y + r.h / 2);
        let half = (r.h / 2).max(3);
        for dy in -half..=half {
            let y = cy + dy;
            let jag = ((hash(at.0, y, 0x6d6f) % 3) as i32) - 1;
            let open = (half - dy.abs()).clamp(0, 2) + i32::from(soon && dy.abs() < half - 1);
            im.put(cx + jag - open - 1, y, 'k');
            im.put(cx + jag + open + 1, y, 'k');
            for x in cx + jag - open..=cx + jag + open {
                let core = (x - (cx + jag)).abs() == 0;
                let ch = match (soon, core) {
                    (true, true) => '^',
                    (true, false) => ']',
                    (false, true) => if breath < 3 { ']' } else { '[' },
                    (false, false) => ')',
                };
                im.put(x, y, ch);
            }
        }
        let glow = if soon { 0.45 } else { 0.2 };
        for dy in -half - 3..=half + 3 {
            for dx in -6i32..=6 {
                let d = dx.abs() + dy.abs() / 2;
                if d > 2 && d < 7 {
                    wash(im, cx + dx, cy + dy, ')', glow * (7 - d) as f32 / 5.0);
                }
            }
        }
        let motes = if soon { 5 } else { 2 };
        for i in 0..motes {
            let h = hash(i, at.0 * 7 + at.1, 0x6d74);
            let life = 24 + (h % 16);
            let age = (tick + h) % life;
            let (gx, gy) = cave_paint::cell_px(i32::from(m.gx), i32::from(m.gy));
            let dir = ((i32::from(m.gx) - at.0), (i32::from(m.gy) - at.1));
            let x = cx + dir.0 * (age as i32) / 3 + ((h >> 4) % 5) as i32 - 2;
            let y = cy + dir.1 * (age as i32) / 3 - (age as i32) / 4 + ((h >> 8) % 5) as i32 - 2;
            let _ = (gx, gy);
            im.put(x, y, if age < life / 2 { '^' } else { '[' });
        }
        let (gx, gy) = cave_paint::cell_px(i32::from(m.gx), i32::from(m.gy));
        let (gx, gy) = (gx - cam.0, gy - cam.1);
        let reach: i32 = if soon { 6 } else { 4 };
        for dy in -3i32..=3 {
            for dx in -reach..=reach {
                let d = dx.abs() + dy.abs() * 2;
                if d <= reach {
                    wash(im, gx + dx, gy + dy, if soon { '[' } else { ')' }, if soon { 0.6 } else { 0.35 } * (reach - d + 1) as f32 / reach as f32);
                }
            }
        }
    }
}

fn stamp_stopped(im: &mut Img, m: &knocking::Mouth, r: cave_paint::ScreenRect, tick: u32) {
    let (cx, cy) = (r.x + r.w / 2, r.y + r.h / 2);
    let half = (r.h / 2).max(3);
    for dy in -half..=half {
        for dx in -3..=3 {
            let course = (dy + half) / 3;
            let joint = (dx + course * 2).rem_euclid(4) == 0 || (dy + half) % 3 == 0;
            let ch = if joint { 'k' } else if (dx + dy) % 3 == 0 { 'J' } else { 'G' };
            im.put(cx + dx, cy + dy, ch);
        }
    }
    let gnawed = i32::from(knocking::STOP_HOLDS - m.stopped.min(knocking::STOP_HOLDS));
    for c in 0..gnawed {
        let x = cx - 2 + c * 2;
        for dy in -half + 1..=half - 1 {
            let jag = ((hash(x, cy + dy, 0x6372) % 3) as i32) - 1;
            im.put(x + jag, cy + dy, if (tick / 6 + c as u32) % 3 == 0 { ']' } else { ')' });
        }
    }
}

pub(crate) fn stamp_bolts(im: &mut Img, k: &Knocking, cam: (i32, i32), tick: u32) {
    for b in &k.bolts {
        let age = tick.saturating_sub(b.at);
        if age >= knocking::BOLT_SHOWN {
            continue;
        }
        let (x0, y0) = cave_paint::cell_px(b.from.0.into(), b.from.1.into());
        let (x1, y1) = cave_paint::cell_px(b.to.0.into(), b.to.1.into());
        let (x0, y0, x1, y1) = (x0 - cam.0, y0 - cam.1 - 6, x1 - cam.0, y1 - cam.1 - 4);
        let steps = ((x1 - x0).abs().max((y1 - y0).abs())).max(1);
        let core = if age < 3 { '^' } else { ']' };
        for i in 0..=steps {
            let x = x0 + (x1 - x0) * i / steps;
            let y = y0 + (y1 - y0) * i / steps;
            let jit = (hash(i, age as i32, u32::from(b.at as u16)) % 3) as i32 - 1;
            let (jx, jy) = if (x1 - x0).abs() > (y1 - y0).abs() { (0, jit) } else { (jit, 0) };
            im.put(x + jx, y + jy, core);
            if age < 4 {
                im.put(x + jx, y + jy - 1, '[');
            }
        }
        if age < 5 {
            for (dx, dy) in [(0, -3), (3, 0), (0, 3), (-3, 0), (2, 2), (-2, -2), (2, -2), (-2, 2)] {
                im.put(x1 + dx * (age as i32 + 1) / 3, y1 + dy * (age as i32 + 1) / 3, if age < 2 { '^' } else { '[' });
            }
        }
    }
}

pub(crate) fn stamp_ghost(im: &mut Img, field: &Field, k: &Knocking, mask: &[u8], focus: u32, cam: (i32, i32), tick: u32) {
    let Some(seat) = field.seats.get(&focus) else { return };
    let Some(offer) = k.offer(field.seed, field.depth) else { return };
    let looking = usize::from(k.looking.get(&focus).copied().unwrap_or(0)) % 3;
    let piece = offer[looking];
    let asked = k.asked.get(&focus).is_some_and(|at| tick < at + knocking::ASKED_SHOWN);
    let laid = match k.place(mask, seat, piece) {
        Ok(laid) => laid,
        Err(_) if !asked => return,
        Err(why) => {
            let (fx, fy) = cave_paint::cell_px(seat.x.into(), seat.y.into());
            let w = text_width(why) + 6;
            let (x, y) = (fx - cam.0 - w / 2, fy - cam.1 - 36);
            im.rect(x, y, w, 9, 'k');
            im.text(x + 3, y + 1, why, '%');
            return;
        }
    };
    trace(im, &laid, cam, tick);
}

fn trace(im: &mut Img, laid: &Laid, cam: (i32, i32), tick: u32) {
    let cells = laid.cells();
    let set: std::collections::BTreeSet<(i32, i32)> = cells.iter().map(|(at, _)| *at).collect();
    let march = (tick / 3) as i32;
    for ((x, y), feature) in &cells {
        let (px, py) = (x * CELL - cam.0, y * CELL - cam.1);
        let fill = match feature {
            Feature::Water => Some('z'),
            Feature::Lava => Some('R'),
            Feature::Fungus => Some('m'),
            Feature::Floor => None,
        };
        if let Some(ch) = fill {
            for dy in 0..CELL {
                for dx in 0..CELL {
                    if (dx + dy + march) % 3 == 0 {
                        wash(im, px + dx, py + dy, ch, 0.5);
                    }
                }
            }
        }
        let edges = [((0, -1), (0, 0, CELL, 1)), ((0, 1), (0, CELL - 1, CELL, 1)), ((-1, 0), (0, 0, 1, CELL)), ((1, 0), (CELL - 1, 0, 1, CELL))];
        for ((dx, dy), (ex, ey, ew, eh)) in edges {
            if set.contains(&(x + dx, y + dy)) {
                continue;
            }
            for i in 0..ew.max(eh) {
                let (qx, qy) = if ew > 1 { (px + ex + i, py + ey) } else { (px + ex, py + ey + i) };
                if (qx + qy + march) % 4 < 2 {
                    im.put(qx, qy, '^');
                } else {
                    wash(im, qx, qy, '[', 0.6);
                }
            }
        }
    }
    for (mx, my) in laid.mouth_cells() {
        let (px, py) = (mx * CELL - cam.0, my * CELL - cam.1);
        let on = (tick / 8) % 2 == 0;
        for i in 1..CELL - 1 {
            im.put(px + i, py + i, if on { '%' } else { ';' });
            im.put(px + CELL - 1 - i, py + i, if on { '%' } else { ';' });
        }
    }
}

pub(crate) fn draw_plate(im: &mut Img, k: &Knocking, focus: u32, tick: u32, y0: i32) {
    let guardian = k.guardian().copied();
    let title = if guardian.is_some() { "THE OLD KNOCKER" } else { "THE KNOCKING" };
    let tally = if guardian.is_some() {
        String::new()
    } else if k.guardian_came {
        format!("{} DOWN", k.kills)
    } else if k.floor() > 1 {
        format!("F{} {}/{}", k.floor(), k.kills, knocking::GUARDIAN_AT)
    } else {
        format!("{}/{}", k.kills, knocking::GUARDIAN_AT)
    };
    let w = 176;
    let x0 = NATIVE_W / 2 - w / 2;
    im.rect(x0, y0, w, 19, 'k');
    im.frame(x0, y0, w, 19, if k.owed() > 0 && (tick / 10) % 2 == 0 { '^' } else { ')' });
    im.text(x0 + 5, y0 + 3, title, '^');
    im.text(x0 + w - 5 - text_width(&tally), y0 + 3, &tally, 'T');
    let grit = k.grit.get(&focus).copied().unwrap_or(knocking::GRIT);
    let flash = k.bitten.get(&focus).is_some_and(|t| tick < t + 8);
    let gx = x0 + 5 + text_width(title) + 8;
    for i in 0..i32::from(knocking::GRIT) {
        let on = i < i32::from(grit);
        let ch = if !on { 'X' } else if flash { 'H' } else { '7' };
        im.rect(gx + i * 6, y0 + 4, 4, 4, ch);
        im.put(gx + i * 6 + 1, y0 + 3, ch);
        im.put(gx + i * 6 + 2, y0 + 3, if on { '%' } else { 'X' });
    }
    let (from, to) = match k.next_level() {
        Some(next) => {
            let prev = knocking::LEVELS.iter().copied().filter(|n| *n < next).max().unwrap_or(0);
            (prev, next)
        }
        None => (knocking::LEVELS[knocking::LEVELS.len() - 1], knocking::GUARDIAN_AT),
    };
    let span = i32::from(to.saturating_sub(from)).max(1);
    let got = i32::from(k.kills.saturating_sub(from)).min(span);
    let bw = w - 10;
    if let Some(g) = guardian {
        im.rect(x0 + 5, y0 + 12, bw, 3, '8');
        let most = if k.guardian_most > 0 { k.guardian_most } else { knocking::guardian_hp(k.floor()) };
        im.rect(x0 + 5, y0 + 12, bw * i32::from(g.hp.min(most)) / i32::from(most.max(1)), 3, if tick < g.hurt + 4 { 'H' } else { '7' });
    } else {
        im.rect(x0 + 5, y0 + 13, bw, 2, 'd');
        im.rect(x0 + 5, y0 + 13, bw * got / span, 2, if k.next_level().is_some() { ']' } else { '5' });
    }
    if k.owed() > 0 {
        let word = if k.owed() > 1 { format!("{} PIECES OWED", k.owed()) } else { "A PIECE OWED".to_string() };
        let ww = text_width(&word) + 8;
        im.rect(NATIVE_W / 2 - ww / 2, y0 + 19, ww, 9, 'k');
        im.text(NATIVE_W / 2 - ww / 2 + 4, y0 + 20, &word, if (tick / 10) % 2 == 0 { '^' } else { ']' });
    }
}

const PAPER: char = 'T';
const INK: char = 'n';
const INK_SOFT: char = 'P';

pub(crate) fn draw_cards(im: &mut Img, k: &Knocking, field: &Field, mask: &[u8], focus: u32, tick: u32) {
    let Some(offer) = k.offer(field.seed, field.depth) else { return };
    let looking = usize::from(k.looking.get(&focus).copied().unwrap_or(0)) % 3;
    if !field.seats.get(&focus).is_some_and(|s| k.scroll_up(mask, s, offer[looking], focus, tick)) {
        let word = if k.owed() > 1 { "THE PIECES: FACE THE DARK OR TAP E" } else { "THE PIECE: FACE THE DARK OR TAP E" }.to_string();
        let w = text_width(&word) + 12;
        let (x0, y0) = ((NATIVE_W - w) / 2, NATIVE_H - 44);
        crate::render::genie::paper(im, x0, y0, w, 12, 0x6b6e);
        im.text(x0 + 6, y0 + 2, &word, INK);
        return;
    }
    let w = NATIVE_W - 40;
    let h = 58;
    let x0 = (NATIVE_W - w) / 2;
    let y0 = NATIVE_H - 30 - h;
    crate::render::genie::paper(im, x0, y0 + 5, w, h - 5, 0x6b6e);
    crate::render::genie::roll(im, x0, y0, w);
    let cw = (w - 12) / 3;
    for (i, piece) in offer.iter().enumerate() {
        card(im, x0 + 6 + i as i32 * cw, y0 + 13, cw - 6, i, *piece, i == looking);
    }
    let [a, b] = offer[looking].does();
    let does = format!("{a} {b}");
    crate::render::genie::bold(im, x0 + (w - text_width(&does)) / 2, y0 + 38, &does, INK);
    let keys = "TAP E: NEXT    HOLD E: BREAK IT OPEN AHEAD";
    im.text(x0 + (w - text_width(keys)) / 2, y0 + 48, keys, INK_SOFT);
}

fn card(im: &mut Img, x: i32, y: i32, w: i32, i: usize, piece: Piece, on: bool) {
    let h = 21;
    if on {
        im.rect(x - 2, y - 2, w + 4, h + 4, PAPER);
        im.frame(x - 2, y - 2, w + 4, h + 4, INK);
        im.frame(x - 1, y - 1, w + 2, h + 2, 'o');
    }
    crate::render::genie::seal(im, x, y + 4, i, false);
    crate::render::genie::bold(im, x + 15, y + 7, piece.short(), if on { INK } else { INK_SOFT });
    let shape = Laid { piece, x: 0, y: 0, dir: 1 };
    let floor = piece.floor();
    let mouths = piece.mouths();
    let (mut lo, mut hi) = ((i32::MAX, i32::MAX), (i32::MIN, i32::MIN));
    for (f, s) in floor.iter().chain(mouths.iter()) {
        let (px, py) = shape.at(*f, *s);
        lo = (lo.0.min(px), lo.1.min(py));
        hi = (hi.0.max(px), hi.1.max(py));
    }
    let scale = 2;
    let pw = (hi.0 - lo.0 + 1) * scale;
    let ph = (hi.1 - lo.1 + 1) * scale;
    let (bx, by) = (x + w - pw - 1, y + (h - ph) / 2);
    for (f, s) in &floor {
        let (px, py) = shape.at(*f, *s);
        let ch = match piece.feature(*f, *s) {
            Feature::Water => 'z',
            Feature::Lava => 'R',
            Feature::Fungus => 'm',
            Feature::Floor => if on { 'P' } else { 'o' },
        };
        im.rect(bx + (px - lo.0) * scale, by + (py - lo.1) * scale, scale, scale, ch);
    }
    for (f, s) in mouths {
        let (px, py) = shape.at(*f, *s);
        im.rect(bx + (px - lo.0) * scale, by + (py - lo.1) * scale, scale, scale, '7');
    }
    if piece == Piece::Rail {
        for i in 1..=i32::from(knocking::RAIL_LEN) {
            let (px, py) = shape.at(i, 0);
            im.rect(bx + (px - lo.0) * scale, by + (py - lo.1) * scale, scale, 1, 'n');
        }
    }
    if piece == Piece::Vault {
        let (px, py) = shape.at(3, 0);
        im.rect(bx + (px - lo.0) * scale - 1, by + (py - lo.1) * scale - 1, scale + 2, scale + 2, 'R');
        im.rect(bx + (px - lo.0) * scale, by + (py - lo.1) * scale, scale, scale, 'T');
    }
}

pub(crate) fn draw_bitten(im: &mut Img, k: &Knocking, focus: u32, tick: u32) {
    let Some(at) = k.bitten.get(&focus) else { return };
    let age = tick.saturating_sub(*at);
    if age >= 8 {
        return;
    }
    let deep = 4 - (age as i32) / 2;
    for d in 0..deep {
        let ch = if d == 0 { '7' } else { '8' };
        for x in 0..NATIVE_W {
            wash(im, x, d, ch, 0.8 - d as f32 * 0.2);
            wash(im, x, NATIVE_H - 1 - d, ch, 0.8 - d as f32 * 0.2);
        }
        for y in 0..NATIVE_H {
            wash(im, d, y, ch, 0.8 - d as f32 * 0.2);
            wash(im, NATIVE_W - 1 - d, y, ch, 0.8 - d as f32 * 0.2);
        }
    }
}
