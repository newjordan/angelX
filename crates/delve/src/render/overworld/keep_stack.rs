//! The Keep stood back, as a pixel stack: the Works' own stones as they
//! stand (`world3d::stacked::works_stack`, the stones the 3D view lays) on
//! the kingdom's ground round it (grass, roads, woods, water and rock from
//! the land, `world3d::kingdom::land`), seen from a little off its corner and
//! swaying slowly, so the castle reads as a thing with sides and a top.
//!
//! One native pixel is three of the kingdom's (`stand_back::ZOOM`): the
//! castle's blocks are three pixels on a side and drawn one pixel each, the
//! ground's cells six and drawn two. Each angle is drawn once and kept while
//! the stones standing are the same, so the view costs nothing frame to
//! frame; a stone laid draws the castle again at the angle on screen.

use std::cell::RefCell;
use std::collections::HashMap;

use angel_stage::set::Kind;

use super::ink::Img;
use crate::render::stack::{Grain, Stack, View, outline_soft};
use crate::world::materials::Wood;
use crate::world::works::Castle;
use crate::world3d::chunks::Cover;
use crate::world3d::stacked::{falsework_into, works_stack_but};

const GLINT: u64 = crate::rules::HZ as u64;

pub const VOXEL: f32 = 3.0;
const CELL: f32 = 6.0;
const LAND: usize = 2;
const REACH: f32 = 960.0;
const YAW: f32 = 0.42;
const SWAY: f32 = 0.34;
const PITCH: f32 = 0.72;
const STEPS: u32 = 24;
const PERIOD: u64 = 48 * crate::rules::HZ as u64;

fn ramps() -> [(u8, &'static [char], Grain); 16] {
    [
        (b't', &['l', 'm', 'M', 'y', 'Y'], Grain::Plain),
        (b'1', &['?', ';', '%', '+'], Grain::Plain),
        (b'2', &['a', '4', '5', '6'], Grain::Plain),
        (b'a', &['e', 'l', 'm', 'M', 'y', 'Y'], Grain::Plain),
        (b'b', &['e', 'l', 'm', 'A', 'y'], Grain::Plain),
        (b'c', &['F', 'e', 'l', 'm', 'M'], Grain::Plain),
        (b'r', &['X', 'j', 'J', 'h', '$'], Grain::Mottle),
        (b'p', &['I', 'P', 'o', 'O', 't'], Grain::Plain),
        (b's', &['P', 'o', 'O', 't', 'T'], Grain::Plain),
        (b'w', &['s', 'q', 'Q', 'z', 'V'], Grain::Plain),
        (b'f', &['f', 'D', 'F', 'E', 'l', 'm'], Grain::Plain),
        (b'k', &['x', 'g', 'j', 'G', 'J', 'h'], Grain::Masonry),
        (b'o', &['N', 'L', 'M', 'Y', '6'], Grain::Rows),
        (b'm', &['n', 'b', 'I', 'P'], Grain::Plain),
        (b'e', &['X', 'b', 'I', 'P', 'r'], Grain::Plain),
        (b'h', &['D', 'F', 'E', 'l'], Grain::Plain),
    ]
}

fn hash(x: i32, z: i32, salt: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (z as u32).wrapping_mul(0x85EB_CA6B) ^ salt.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^ (h >> 13)
}

fn soft(x: f32, z: f32, salt: u32) -> f32 {
    let (x0, z0) = (x.floor(), z.floor());
    let (fx, fz) = (x - x0, z - z0);
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let at = |i: i32, j: i32| (hash(x0 as i32 + i, z0 as i32 + j, salt) & 0xffff) as f32 / 65535.0;
    let (a, b) = (at(0, 0) + (at(1, 0) - at(0, 0)) * ease(fx), at(0, 1) + (at(1, 1) - at(0, 1)) * ease(fx));
    a + (b - a) * ease(fz)
}

fn ground(centre: [f32; 2]) -> Stack {
    let land = crate::world3d::kingdom::land();
    let n = (2.0 * REACH / CELL).ceil() as usize & !1;
    let corner = [centre[0] - n as f32 * CELL / 2.0, centre[1] - n as f32 * CELL / 2.0];
    let mut stack = Stack::new("ground", n, n, LAND + 6);
    for (l, ramp, grain) in ramps() {
        stack.set_ramp(l, ramp.to_vec());
        stack.set_grain(l, grain);
    }
    for z in 0..n {
        for x in 0..n {
            let (wx, wz) = (corner[0] + (x as f32 + 0.5) * CELL, corner[1] + (z as f32 + 0.5) * CELL);
            let (tx, ty) = ((wx / 16.0).floor() as i32, (wz / 16.0).floor() as i32);
            let (xi, zi) = (x as i32, z as i32);
            let tone = soft(x as f32 / 11.0, z as f32 / 11.0, 1) * 0.65 + soft(x as f32 / 4.5, z as f32 / 4.5, 2) * 0.35;
            let grass = if tone < 0.36 { b'c' } else if tone < 0.64 { b'a' } else { b'b' };
            let speck = hash(xi, zi, 11) % 600;
            let (top, high) = match land.cover(tx, ty) {
                Cover::Water | Cover::Bridge => (b'w', LAND - 1),
                Cover::Lava => (b'p', LAND - 1),
                Cover::Woods => (b'f', LAND + 2 + (hash(xi / 2, zi / 2, 3) % 3) as usize + usize::from(hash(xi, zi, 5) % 4 == 0)),
                Cover::DeadTree => (b'e', LAND + 1),
                Cover::Rock => (b'k', LAND + 1 + (hash(xi / 2, zi / 2, 9) % 2) as usize),
                Cover::Hedge => (b'h', LAND + 1),
                Cover::Open => (
                    match land.ground(tx, ty).0 {
                        Kind::Road => b'r',
                        Kind::Path | Kind::Wood | Kind::Floor => b'p',
                        Kind::Sand => b's',
                        Kind::Mud => b'm',
                        Kind::Crop => b'o',
                        Kind::Ground => b'e',
                        Kind::Rock | Kind::Stone => b'k',
                        Kind::Water => b'w',
                        _ => grass,
                    },
                    LAND,
                ),
            };
            let (top, high) = match (top, speck) {
                (b'a' | b'b' | b'c', 0..=7) => (b't', high + 1),
                (b'a' | b'b' | b'c', 8..=9) => (b'1', high),
                (b'a' | b'b' | b'c', 10..=11) => (b'2', high),
                _ => (top, high),
            };
            for y in 0..high {
                stack.set(x, y, z, if y + 1 == high { top } else if top == b'f' && y >= LAND { b'f' } else { b'e' });
            }
        }
    }
    stack
}

type Drawn = (Img, (i32, i32));

thread_local! {
    static KEPT: RefCell<Kept> = RefCell::new(Kept::default());
}

#[derive(Default)]
struct Kept {
    ground: Option<([i32; 4], Stack, HashMap<u32, Img>)>,
    castle: Option<((&'static str, u32, u64), Stack, f32, HashMap<u32, Drawn>)>,
    made: u64,
    seen: (u32, u64),
    trees: Option<([i32; 2], Vec<((i16, i16), Wood)>)>,
}

fn tree_pic(wood: Wood) -> (Img, (i32, i32)) {
    thread_local! {
        static TREES: RefCell<HashMap<Wood, (Img, (i32, i32))>> = RefCell::new(HashMap::new());
    }
    TREES.with(|t| {
        t.borrow_mut()
            .entry(wood)
            .or_insert_with(|| {
                let (mut im, o) = crate::render::stack_art::wood::tree(wood, 3, 1.0).render(View { yaw: 0.0, pitch: PITCH, scale: 1.0 / VOXEL });
                outline_soft(&mut im);
                (im, o)
            })
            .clone()
    })
}

const REMAKE: u64 = crate::rules::HZ as u64 / 4;

fn middle(castle: &Castle) -> [f32; 2] {
    let [bx0, by0, _, bx1, by1, _] = castle.bounds;
    let a = castle.world([bx0, by1, 0.0]);
    let b = castle.world([bx1, by0, 0.0]);
    let (x0, z0) = (a[0].min(b[0]), a[2].min(b[2]));
    let (nx, nz) = (((a[0] - b[0]).abs() / VOXEL).ceil(), ((a[2] - b[2]).abs() / VOXEL).ceil());
    [x0 + nx * VOXEL / 2.0, z0 + nz * VOXEL / 2.0]
}

fn angle(tick: u64) -> (u32, f32) {
    let phase = (tick % PERIOD) as f32 / PERIOD as f32 * std::f32::consts::TAU;
    let step = (((phase.sin() + 1.0) / 2.0) * (STEPS - 1) as f32).round() as u32;
    (step, YAW - SWAY + 2.0 * SWAY * step as f32 / (STEPS - 1) as f32)
}

fn anchor(w: i32, h: i32) -> (i32, i32) {
    (w / 2 + 24, h * 58 / 100)
}

pub struct Diorama {
    pub ground: Img,
    pub castle: Img,
    pub before: Img,
    pub lens: Lens,
}

#[derive(Clone, Copy, Debug)]
pub struct Lens {
    centre: [f32; 2],
    yaw: f32,
    at: (i32, i32),
    foot: [f32; 4],
}

impl Lens {
    pub fn project(&self, [x, up, z]: [f32; 3]) -> (i32, i32) {
        let (px, py) = self.place(x, z);
        (px, py - (up / VOXEL * PITCH.cos()).round() as i32)
    }

    pub fn place(&self, x: f32, z: f32) -> (i32, i32) {
        let (dx, dz) = ((x - self.centre[0]) / VOXEL, (z - self.centre[1]) / VOXEL);
        let (s, c) = self.yaw.sin_cos();
        let (rx, rz) = (dx * c - dz * s, dx * s + dz * c);
        (self.at.0 + rx.round() as i32, self.at.1 + (rz * PITCH.sin()).round() as i32)
    }

    pub fn hidden(&self, castle: &Img, x: f32, z: f32) -> bool {
        let [x0, _, x1, z1] = self.foot;
        let behind = z < z1 && x > x0 && x < x1;
        let (px, py) = self.place(x, z);
        behind && castle.solid(px, py - 2)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn diorama(castle: &'static Castle, laid: u32, built: u32, lost: &[u32], tick: u64, crane_seconds: f32, woods: &crate::rules::timber::Woods, left: &dyn Fn((i16, i16)) -> bool, (w, h): (i32, i32)) -> Diorama {
    let centre = middle(castle);
    let (step, yaw) = angle(tick);
    let key = (castle.id.as_str(), laid, {
        let mut k = 0xcbf2_9ce4_8422_2325u64 ^ u64::from(built.max(laid)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        for &s in lost {
            k = (k ^ u64::from(s)).wrapping_mul(0x100_0000_01b3);
        }
        k
    });
    let at = anchor(w, h);
    let foot = {
        let [bx0, by0, _, bx1, by1, _] = castle.bounds;
        let (a, b) = (castle.world([bx0, by1, 0.0]), castle.world([bx1, by0, 0.0]));
        [a[0].min(b[0]), a[2].min(b[2]), a[0].max(b[0]), a[2].max(b[2])]
    };
    let lens = Lens { centre, yaw, at, foot };
    KEPT.with(|kept| {
        let mut kept = kept.borrow_mut();
        let gkey = [centre[0] as i32, centre[1] as i32, w, h];
        if kept.ground.as_ref().is_none_or(|(k, _, _)| *k != gkey) {
            kept.ground = Some((gkey, ground(centre), HashMap::new()));
        }
        let stale = kept.castle.as_ref().is_none_or(|(k, _, _, _)| *k != key);
        let due = kept.castle.is_none() || tick < kept.made || tick - kept.made >= REMAKE || laid == 0;
        if stale && due {
            kept.made = tick;
            let (mut stack, _) = works_stack_but(castle, laid, lost, VOXEL);
            falsework_into(&mut stack, castle, laid, built, VOXEL);
            let foot = castle.world([castle.bounds[0], castle.bounds[1], castle.bounds[2]])[1];
            kept.castle = Some((key, stack, foot, HashMap::new()));
        }
        let view = |scale: f32| View { yaw, pitch: PITCH, scale };
        let (_, gstack, gdrawn) = kept.ground.as_mut().expect("made");
        let ground_view = gdrawn
            .entry(step)
            .or_insert_with(|| {
                let (im, o) = gstack.render(view(CELL / VOXEL));
                let mut cut = Img::new(w, h);
                cut.rect(0, 0, w, h, 'e');
                cut.stamp(&im, at.0 - o.0, at.1 - o.1 + (LAND as f32 * CELL / VOXEL * PITCH.cos()) as i32);
                cut
            })
            .clone();
        let (_, cstack, cfoot, cdrawn) = kept.castle.as_mut().expect("made");
        let up = (*cfoot / VOXEL * PITCH.cos()).round() as i32;
        let (cimg, corigin) = cdrawn.entry(step).or_insert_with(|| {
            let (mut im, o) = cstack.render(view(1.0));
            outline_soft(&mut im);
            (im, o)
        });
        let mut castle_view = Img::new(w, h);
        castle_view.stamp(cimg, at.0 - corigin.0, at.1 - corigin.1 - up);
        crane(&mut castle_view, &lens, castle, laid, crane_seconds);
        if laid > kept.seen.0 {
            kept.seen = (laid, tick);
        } else if laid < kept.seen.0 {
            kept.seen = (laid, 0);
        }
        let age = tick.saturating_sub(kept.seen.1);
        if laid > 0 && kept.seen.1 > 0 && age < GLINT {
            let c = castle.stones[(laid - 1) as usize].corners();
            let mid = [0, 1, 2].map(|k| c.iter().map(|p| p[k]).sum::<f32>() / 8.0);
            let (gx, gy) = lens.project(castle.world(mid));
            let ink = if age < GLINT / 3 { 'w' } else if age < GLINT * 2 / 3 { 'H' } else { 'i' };
            castle_view.rect(gx - 1, gy - 1, 3, 3, ink);
            if age < GLINT / 2 {
                for (dx, dy) in [(-3, 0), (3, 0), (0, -3), (0, 3)] {
                    castle_view.put(gx + dx, gy + dy, 'H');
                }
            }
        }
        let tkey = [centre[0] as i32, centre[1] as i32];
        if kept.trees.as_ref().is_none_or(|(k, _)| *k != tkey) {
            let r = (REACH / 16.0) as i32;
            let (cx, cy) = ((centre[0] / 16.0) as i32, (centre[1] / 16.0) as i32);
            let mut found: Vec<((i16, i16), Wood)> = (cy - r..cy + r)
                .flat_map(|y| (cx - r..cx + r).map(move |x| (x, y)))
                .filter_map(|(x, y)| crate::rules::timber::tree_at(x, y).map(|w| ((x as i16, y as i16), w)))
                .collect();
            found.sort_by_key(|&(at, _)| (at.1, at.0));
            kept.trees = Some((tkey, found));
        }
        let mut ground_view = ground_view;
        let mut before_view = Img::new(w, h);
        let mut placed: Vec<(i32, i32, Wood, bool, bool)> = Vec::new();
        for &(at, wood) in &kept.trees.as_ref().expect("found").1 {
            let (wx, wz) = (f32::from(at.0) * 16.0 + 8.0, f32::from(at.1) * 16.0 + 12.0);
            let (px, py) = lens.place(wx, wz);
            if px < -12 || px > w + 12 || py < -4 || py > h + 24 {
                continue;
            }
            if !left(at) {
                continue;
            }
            let felled = woods.stumps.iter().any(|s| s.at == at);
            placed.push((py, px, wood, felled, wz > foot[3]));
        }
        placed.sort_by_key(|p| (p.0, p.1));
        for (py, px, wood, felled, before) in placed {
            let to = if before { &mut before_view } else { &mut ground_view };
            if felled {
                to.rect(px - 1, py - 1, 2, 1, 'P');
                continue;
            }
            let (im, o) = tree_pic(wood);
            to.stamp(&im, px - o.0, py - o.1);
        }
        Diorama { ground: ground_view, castle: castle_view, before: before_view, lens }
    })
}

fn crane(im: &mut Img, lens: &Lens, castle: &Castle, laid: u32, seconds: f32) {
    let Some(c) = crate::world::works_life::crane(castle, laid, seconds) else { return };
    let p = |m: [f32; 3]| lens.project(castle.world(m));
    let (foot, top) = (p([c.at[0], c.at[1], 0.0]), p([c.at[0], c.at[1], c.top]));
    let tip = p([c.at[0] + c.reach * c.yaw.cos(), c.at[1] + c.reach * c.yaw.sin(), c.top]);
    let stone = p(c.stone);
    im.line(foot.0, foot.1, top.0, top.1, 'P');
    im.line(foot.0 + 1, foot.1, top.0 + 1, top.1, 'b');
    im.line(top.0, top.1, tip.0, tip.1, 'o');
    im.line(top.0, top.1 + 1, tip.0, tip.1 + 1, 'I');
    im.line(tip.0, tip.1, stone.0, stone.1 - 1, 'X');
    im.rect(stone.0 - 1, stone.1 - 1, 3, 2, 'i');
    im.rect(stone.0 - 1, stone.1 - 1, 3, 1, 'H');
}

#[cfg(test)]
#[path = "../../../tests/render/overworld__keep_stack_tests.rs"]
mod tests;
