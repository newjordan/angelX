//! The living cave on the host's `Run`: seed plus changed cells, stepped on
//! the host's tick. Guests draw the same holes from that list.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

pub mod delving;
pub mod assay;
pub mod cartrun;
pub mod charges;
pub mod codex;
pub mod contracts;
pub mod haulage;
pub mod hazards;
pub mod kit;
pub mod nuggets;
mod bench;
pub use bench::ladder as kit_ladder;
pub mod pithead;
pub mod worldrails;
pub mod sites;
pub(crate) mod mines;
pub mod strata;
pub mod elevators;
pub mod handrails;
pub mod knocking;
pub mod plans;
pub mod cavefile;
pub mod strike;
pub mod world;

use super::world::{Dest, Entrance};
use super::{Hero, Input, Run, RoomKind, Tile, TILE_UNITS};
use world::Cave;

pub const YARD_MOUTH: Entrance = Entrance {
    id: "cave-yard",
    room: RoomKind::Gate,
    at: (2, 6, 2, 1),
    to: Dest::Cave,
    label: "A LIT MOUTH IN THE YARD",
    needs: None,
};

pub const FLOOR_MOUTH: Entrance = Entrance {
    id: "cave-floor",
    room: RoomKind::Start,
    at: (3, 11, 1, 1),
    to: Dest::Cave,
    label: "A LIT MOUTH IN THE FIRST FLOOR",
    needs: None,
};

pub fn spawn_cell(seed: u32) -> (i32, i32) {
    base(seed).spawn
}

pub(crate) fn grip_cell(seed: u32) -> (i32, i32) {
    boot_pair(seed).0
}

pub(crate) fn blades_cell(seed: u32) -> (i32, i32) {
    boot_pair(seed).1
}

fn boot_pair(seed: u32) -> ((i32, i32), (i32, i32)) {
    let kept = base(seed);
    (kept.grip, kept.blades)
}

fn place_boots(cave: &world::Cave, spawn: (i32, i32)) -> ((i32, i32), (i32, i32)) {
    let w = world::MAP_W;
    let h = world::MAP_H;
    let mut dist = vec![-1i32; (w * h) as usize];
    let mut q = Vec::new();
    let mut head = 0usize;
    let at = |x: i32, y: i32| -> Option<usize> {
        if x < 0 || y < 0 || x >= w || y >= h {
            None
        } else {
            Some((y * w + x) as usize)
        }
    };
    if let Some(i) = at(spawn.0, spawn.1) {
        dist[i] = 0;
        q.push(spawn);
    }
    while head < q.len() {
        let (x, y) = q[head];
        head += 1;
        let d = dist[at(x, y).unwrap()];
        for (dx, dy) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
            let (nx, ny) = (x + dx, y + dy);
            let Some(i) = at(nx, ny) else { continue };
            if dist[i] >= 0 {
                continue;
            }
            if !cave.at(nx, ny).is_some_and(|c| c.open()) {
                continue;
            }
            dist[i] = d + 1;
            q.push((nx, ny));
        }
    }
    let d_of = |x: i32, y: i32| at(x, y).map(|i| dist[i]).unwrap_or(-1);
    let mut first: Option<(i32, i32, i32)> = None;
    for &(x, y) in &q {
        let cell = cave.at(x, y).unwrap();
        if world::region_of(x, y).0 == 3 && cell.ice() {
            let cand = (d_of(x, y), y, x);
            if first.is_none_or(|b| cand < b) {
                first = Some(cand);
            }
        }
    }
    let (idist, iy, ix) = first.unwrap_or((0, spawn.1, spawn.0));
    let mut grip: Option<(i32, i32, i32, i32)> = None;
    for &(x, y) in &q {
        let d = d_of(x, y);
        if d < 0 || d >= idist {
            continue;
        }
        let cell = cave.at(x, y).unwrap();
        if cell.ice() || !cell.open() {
            continue;
        }
        let man = (x - ix).abs() + (y - iy).abs();
        if man > 8 {
            continue;
        }
        let cand = (man, -d, y, x);
        if grip.is_none_or(|b| cand < b) {
            grip = Some(cand);
        }
    }
    let grip = grip.map(|(_, _, y, x)| (x, y)).unwrap_or((ix.saturating_sub(1), iy));
    let mut blades: Option<(i32, i32, i32)> = None;
    for &(x, y) in &q {
        if world::region_of(x, y).0 != 3 {
            continue;
        }
        if (x, y) == (ix, iy) || (x, y) == grip {
            continue;
        }
        let d = d_of(x, y);
        if d <= idist {
            continue;
        }
        if !cave.at(x, y).is_some_and(|c| c.open()) {
            continue;
        }
        let past = if d >= idist + 6 { 0 } else { 1 };
        let cand = (past, y, x);
        if blades.is_none_or(|b| cand < b) {
            blades = Some(cand);
        }
    }
    let blades = blades.map(|(_, y, x)| (x, y)).unwrap_or((ix.saturating_add(1), iy));
    (grip, blades)
}

pub fn exit_cell(seed: u32) -> (i32, i32) {
    base(seed).exit
}

pub fn shaft_cell(seed: u32) -> (i32, i32) {
    base(seed).shaft
}

pub fn bench_cell(seed: u32) -> (i32, i32) {
    base(seed).bench
}

fn scan_bench(cave: &world::Cave, shaft: (i32, i32), keep_clear: &[(i32, i32)]) -> (i32, i32) {
    let dry = |x: i32, y: i32| cave.at(x, y).is_some_and(|c| c.open() && c.fluid == 0 && !c.ice());
    let clear = |x: i32, y: i32| keep_clear.iter().all(|&(cx, cy)| (cx - x).abs().max((cy - y).abs()) > 1);
    for r in 5..10 {
        for (dx, dy) in [(r, 0), (-r, 0), (0, r), (0, -r), (r, r), (-r, r), (r, -r), (-r, -r)] {
            let (x, y) = (shaft.0 + dx, shaft.1 + dy);
            if dry(x, y) && dry(x, y + 1) && clear(x, y) {
                return (x, y);
            }
        }
    }
    for r in 4..10i32 {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs().max(dy.abs()) != r {
                    continue;
                }
                let (x, y) = (shaft.0 + dx, shaft.1 + dy);
                if dry(x, y) && dry(x, y + 1) && clear(x, y) {
                    return (x, y);
                }
            }
        }
    }
    (shaft.0 + 5, shaft.1)
}

fn scan_shaft(cave: &world::Cave, spawn: (i32, i32), keep_clear: &[(i32, i32)]) -> (i32, i32) {
    let w = world::MAP_W;
    let h = world::MAP_H;
    let mut dist = vec![-1i32; (w * h) as usize];
    let mut q = std::collections::VecDeque::from([spawn]);
    dist[(spawn.1 * w + spawn.0) as usize] = 0;
    let mut nearest: Option<(i32, (i32, i32))> = None;
    let mut fallback = (0, spawn);
    while let Some((x, y)) = q.pop_front() {
        let d = dist[(y * w + x) as usize];
        let roomy = (-1..=1).all(|dy| (-1..=1).all(|dx| cave.at(x + dx, y + dy).is_some_and(|c| c.open() && c.fluid == 0)));
        let clear = keep_clear.iter().all(|&(cx, cy)| (cx - x).abs().max((cy - y).abs()) > 4)
            && (spawn.0 - x).abs().max((spawn.1 - y).abs()) >= 6
            && x >= 24 && x < w - 24 && y >= 14 && y < h - 14;
        if roomy && clear && !cave.at(x, y).is_some_and(|c| c.ice()) {
            if d >= 7 && nearest.is_none_or(|(bd, (bx, by))| (d, y, x) < (bd, by, bx)) {
                nearest = Some((d, (x, y)));
            }
            if (d, (-y, -x)) > (fallback.0, (-fallback.1.1, -fallback.1.0)) {
                fallback = (d, (x, y));
            }
        }
        for (nx, ny) in world::neighbors(x, y) {
            if nx < 0 || ny < 0 || nx >= w || ny >= h {
                continue;
            }
            let i = (ny * w + nx) as usize;
            if dist[i] < 0 && cave.at(nx, ny).is_some_and(|c| c.open()) {
                dist[i] = d + 1;
                q.push_back((nx, ny));
            }
        }
    }
    nearest.map(|(_, at)| at).unwrap_or(fallback.1)
}

pub(crate) enum Ground {
    Top(Arc<Base>),
    Deep(Arc<strata::Stratum>),
}

impl Ground {
    pub(crate) fn cave(&self) -> &Cave {
        match self {
            Ground::Top(b) => &b.cave,
            Ground::Deep(s) => &s.cave,
        }
    }

    pub(crate) fn landing(&self) -> (i32, i32) {
        match self {
            Ground::Top(b) => b.shaft,
            Ground::Deep(s) => s.arrival,
        }
    }

    pub(crate) fn way_down(&self) -> (i32, i32) {
        match self {
            Ground::Top(b) => b.shaft,
            Ground::Deep(s) => s.downcast,
        }
    }

    pub(crate) fn way_up(&self) -> (i32, i32) {
        match self {
            Ground::Top(b) => b.exit,
            Ground::Deep(s) => s.arrival,
        }
    }

    pub(crate) fn stratum(&self) -> Option<&strata::Stratum> {
        match self {
            Ground::Top(_) => None,
            Ground::Deep(s) => Some(s),
        }
    }
}

pub fn home_site(seed: u32) -> strata::Site {
    strata::Site { seed: seed.max(1), world_seed: seed.max(1).rotate_left(13) ^ 0x00a1_1ce5, tile: HOME_TILE }
}

pub const HOME_TILE: (i32, i32) = (144, 104);

pub(crate) struct Base {
    seed: u32,
    cave: Cave,
    spawn: (i32, i32),
    exit: (i32, i32),
    grip: (i32, i32),
    blades: (i32, i32),
    shaft: (i32, i32),
    bench: (i32, i32),
}

fn base(seed: u32) -> Arc<Base> {
    static KEPT: Mutex<Vec<Arc<Base>>> = Mutex::new(Vec::new());
    let seed = seed.max(1);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = kept.iter().find(|b| b.seed == seed) {
        return found.clone();
    }
    let cave = Cave::generate(seed);
    let spawn = scan_arrival(&cave);
    let exit = scan_exit(&cave, spawn.0, spawn.1);
    let (grip, blades) = place_boots(&cave, spawn);
    let shaft = scan_shaft(&cave, spawn, &[exit, grip, blades]);
    let bench = scan_bench(&cave, shaft, &[spawn, exit]);
    let made = Arc::new(Base { seed, cave, spawn, exit, grip, blades, shaft, bench });
    if kept.len() >= 4 {
        kept.remove(0);
    }
    kept.push(made.clone());
    made
}

fn mine_open(cave: &world::Cave, x: i32, y: i32) -> bool {
    world::region_of(x, y).0 == 0 && cave.at(x, y).is_some_and(|c| c.open())
}

fn largest_mine_mask(cave: &world::Cave) -> Vec<bool> {
    let w = world::MAP_W;
    let h = world::MAP_H;
    let n = (w * h) as usize;
    let mut seen = vec![false; n];
    let mut best_seed = (0, 0);
    let mut best_len = 0usize;
    let mut best_min = (h, w);
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if seen[i] || !mine_open(cave, x, y) {
                continue;
            }
            let mut len = 0usize;
            let mut min = (y, x);
            let mut q = vec![(x, y)];
            seen[i] = true;
            while let Some((cx, cy)) = q.pop() {
                len += 1;
                if (cy, cx) < min {
                    min = (cy, cx);
                }
                for (nx, ny) in [(cx + 1, cy), (cx - 1, cy), (cx, cy + 1), (cx, cy - 1)] {
                    if nx < 0 || ny < 0 || nx >= w || ny >= h {
                        continue;
                    }
                    let j = (ny * w + nx) as usize;
                    if !seen[j] && mine_open(cave, nx, ny) {
                        seen[j] = true;
                        q.push((nx, ny));
                    }
                }
            }
            if len > best_len || (len == best_len && min < best_min) {
                best_len = len;
                best_min = min;
                best_seed = (x, y);
            }
        }
    }
    let mut mask = vec![false; n];
    if best_len == 0 {
        return mask;
    }
    let mut q = vec![best_seed];
    if let Some(i) = cave.world.idx(best_seed.0, best_seed.1) {
        mask[i] = true;
    }
    while let Some((cx, cy)) = q.pop() {
        for (nx, ny) in [(cx + 1, cy), (cx - 1, cy), (cx, cy + 1), (cx, cy - 1)] {
            if nx < 0 || ny < 0 || nx >= w || ny >= h {
                continue;
            }
            let j = (ny * w + nx) as usize;
            if !mask[j] && mine_open(cave, nx, ny) {
                mask[j] = true;
                q.push((nx, ny));
            }
        }
    }
    mask
}

fn against_wall(cave: &world::Cave, x: i32, y: i32) -> bool {
    [(1, 0), (-1, 0), (0, 1), (0, -1)]
        .into_iter()
        .any(|(dx, dy)| cave.at(x + dx, y + dy).is_some_and(|c| c.wall()))
}

fn open_depth(cave: &world::Cave, x: i32, y: i32, dx: i32, dy: i32) -> i32 {
    let mut n = 0;
    let mut cx = x + dx;
    let mut cy = y + dy;
    while n < 3 && cave.at(cx, cy).is_some_and(|c| c.open()) {
        n += 1;
        cx += dx;
        cy += dy;
    }
    n
}

fn lamp_beside(cave: &world::Cave, x: i32, y: i32) -> bool {
    for dy in -2..=2i32 {
        for dx in -2..=2i32 {
            if dx.abs() + dy.abs() != 2 {
                continue;
            }
            let nx = x + dx;
            let ny = y + dy;
            if cave.at(nx, ny).is_some_and(|c| c.open()) && against_wall(cave, nx, ny) {
                return true;
            }
        }
    }
    false
}

fn arrival_site(cave: &world::Cave, mask: &[bool], x: i32, y: i32) -> bool {
    if x < 12 || y < 12 || x >= world::MAP_W - 12 || y >= world::MAP_H - 12 {
        return false;
    }
    let Some(i) = cave.world.idx(x, y) else {
        return false;
    };
    if !mask[i] || world::region_of(x, y).0 != 0 {
        return false;
    }
    [(1, 0), (-1, 0), (0, 1), (0, -1)]
        .into_iter()
        .all(|(dx, dy)| open_depth(cave, x, y, dx, dy) >= 3)
        && lamp_beside(cave, x, y)
}

fn scan_arrival(cave: &world::Cave) -> (i32, i32) {
    let mask = largest_mine_mask(cave);
    let mut best: Option<(i32, i32, i32)> = None;
    for y in 0..world::MAP_H {
        for x in 0..world::MAP_W {
            if !arrival_site(cave, &mask, x, y) {
                continue;
            }
            let centered = i32::from(
                x >= 24 && x < world::MAP_W - 24 && y >= 14 && y < world::MAP_H - 14,
            );
            let score = centered * 10000 - ((x - 40).abs() + (y - 40).abs());
            if best.is_none_or(|(s, _, _)| score > s) {
                best = Some((score, x, y));
            }
        }
    }
    if let Some((_, x, y)) = best {
        return (x, y);
    }
    let w = world::MAP_W;
    let mut fallback = (8, 36);
    for y in 0..world::MAP_H {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if mask[i] {
                fallback = (x, y);
                return fallback;
            }
        }
    }
    fallback
}

fn scan_exit(cave: &world::Cave, sx: i32, sy: i32) -> (i32, i32) {
    let mut found: Option<(i32, i32, i32)> = None;
    for dy in -2..=2 {
        for dx in -2..=2 {
            if i32::abs(dx) + i32::abs(dy) != 2 {
                continue;
            }
            let ex = sx + dx;
            let ey = sy + dy;
            if cave.at(ex, ey).is_some_and(|c| c.open()) && against_wall(cave, ex, ey) {
                let cand_dx = dx;
                if found.is_none() || cand_dx < found.unwrap().0 {
                    found = Some((cand_dx, ex, ey));
                }
            }
        }
    }
    found.map(|(_, ex, ey)| (ex, ey)).unwrap_or((sx, sy))
}

/// Cave walk speed in cave units/sec (1 cave cell = `TILE_UNITS` = 8px, half a
/// room tile's 16px), matching the primary game's 104 px/sec screen pace.
pub const CAVE_SPEED: f32 = super::HERO_SPEED * 2.0;
pub const CAVE_ROLL_SPEED: f32 = CAVE_SPEED * (super::ROLL_SPEED / super::HERO_SPEED);
pub const CAVE_ROLL_TICKS: u8 = super::ROLL_TICKS as u8;
pub const CAVE_ROLL_REARM: u8 = super::ROLL_REARM as u8;
/// Collision half-extent in cave units (`~2.7px` inside an 8px cell) so knights
/// glide smoothly through narrow 1-cell tunnels with corner assist.
pub const CAVE_RADIUS: f32 = 0.34 * TILE_UNITS;
const CORNER_ASSIST: f32 = 0.44 * TILE_UNITS;

/// Ticks a knight below ground takes to cross one 8px cell at `CAVE_SPEED`.
pub const MOVE_EVERY: u8 = 3;

pub fn prove_at(cells: usize) -> u8 {
    (cells.min(usize::from(mines::PROVE_AT))) as u8
}

pub fn good_name(good: &str) -> String {
    crate::kingdom::catalog()
        .resources
        .get(good)
        .map(|r| r.name.to_ascii_uppercase())
        .unwrap_or_else(|| good.to_ascii_uppercase())
}

pub const SHIFT_SECONDS: u64 = 10;

const BANK_EVERY: u64 = 150;

pub const BUILD_HOLD: u32 = 30;
pub const TRACK_TIMBER: u32 = 1;

pub const PUMP_EVERY: u64 = 6;

pub fn cart_cost() -> crate::kingdom::Stock {
    crate::kingdom::Stock::from([("timber".to_string(), 10), ("plank".to_string(), 2)])
}

pub fn lift_cost(tier: u8) -> crate::kingdom::Stock {
    let plan = match tier {
        0 | 1 => "shaft-windlass",
        2 => "shaft-gin",
        3 => "shaft-water",
        _ => "shaft-ley",
    };
    crate::kingdom::catalog().plans.get(plan).map(|p| p.cost.clone()).unwrap_or_default()
}

pub const CLIMB_HOLD: u32 = 20;

pub fn sink_swings(layer: u16) -> u8 {
    8 + 2 * strata::tier_of(layer)
}
const SWING_EVERY: u8 = 6;
const BLAST_EVERY: u8 = 18;
const CHANGE_CAP: usize = 4096;

pub const BURST_CHIP: u8 = 0;
pub const BURST_CRUMBLE: u8 = 1;
pub const BURST_BLAST: u8 = 2;
const BURST_KEPT: u32 = 72;
const BURST_CAP: usize = 32;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Burst {
    pub at: u32,
    pub x: i16,
    pub y: i16,
    pub kind: u8,
}

const STONE_NAME: [&str; 4] = ["limestone", "flint", "basalt", "freestone"];

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Seat {
    pub x: i16,
    pub y: i16,
    #[serde(default = "half_cell")]
    pub fx: f32,
    #[serde(default = "half_cell")]
    pub fy: f32,
    pub face: u8,
    pub stone: [u8; 4],
    pub magic: u8,
    pub cool: u8,
    pub back_room: u16,
    pub back_x: i16,
    pub back_y: i16,
    pub from_yard: bool,
    #[serde(default)]
    pub slides: u32,
    #[serde(default)]
    coast: i8,
    #[serde(default)]
    coast_dx: i8,
    #[serde(default)]
    coast_dy: i8,
    #[serde(default)]
    footwear: u8,
    #[serde(default)]
    skid_x: i16,
    #[serde(default)]
    skid_y: i16,
    #[serde(default)]
    skid_dx: i8,
    #[serde(default)]
    skid_dy: i8,
    #[serde(default = "skid_none")]
    skid_age: u8,
    #[serde(default)]
    pub(crate) step_dx: i8,
    #[serde(default)]
    pub(crate) step_dy: i8,
    #[serde(default)]
    glide: bool,
    #[serde(default)]
    acted: u32,
    #[serde(default)]
    rest: u8,
    #[serde(default)]
    pub tool: u8,
    #[serde(default, skip_serializing_if = "haul_empty")]
    pub haul: [u8; strata::HAUL_SLOTS],
    #[serde(default)]
    pub pack_extra: u8,
    #[serde(default, skip_serializing_if = "u8_zero")]
    pub dash: u8,
    #[serde(default, skip_serializing_if = "u8_zero")]
    pub dash_cool: u8,
    #[serde(default, skip_serializing_if = "i8_zero")]
    pub dash_dx: i8,
    #[serde(default, skip_serializing_if = "i8_zero")]
    pub dash_dy: i8,
}

fn i8_zero(n: &i8) -> bool {
    *n == 0
}

fn haul_empty(h: &[u8; strata::HAUL_SLOTS]) -> bool {
    h.iter().all(|n| *n == 0)
}

fn half_cell() -> f32 {
    0.5 * TILE_UNITS
}

impl Seat {
    /// Set the occupied cell and the feet in it, together (used for spawns,
    /// teleports, layer moves and cart rides — never on ordinary walking).
    pub(crate) fn place(&mut self, x: i32, y: i32) {
        self.x = x as i16;
        self.y = y as i16;
        self.fx = (x as f32 + 0.5) * TILE_UNITS;
        self.fy = (y as f32 + 0.5) * TILE_UNITS;
    }

    /// Keep `fx, fy` aligned with `(x, y)` if a legacy save or test mutated
    /// `x`/`y` without setting float feet, without ever snapping normal walking.
    pub(crate) fn ensure_feet(&mut self) {
        let cx = (self.fx / TILE_UNITS).floor() as i32;
        let cy = (self.fy / TILE_UNITS).floor() as i32;
        if (cx - i32::from(self.x)).abs() > 1 || (cy - i32::from(self.y)).abs() > 1 {
            self.fx = (f32::from(self.x) + 0.5) * TILE_UNITS;
            self.fy = (f32::from(self.y) + 0.5) * TILE_UNITS;
        }
    }

    /// Derive the occupied cell from the continuous float feet without snapping.
    pub(crate) fn sync_cell(&mut self) {
        self.x = (self.fx / TILE_UNITS).floor() as i16;
        self.y = (self.fy / TILE_UNITS).floor() as i16;
    }

    pub(crate) fn rolling(&self) -> Option<u8> {
        (self.dash > 0).then_some(self.dash)
    }

    fn at(back_room: u16, back_x: f32, back_y: f32, from_yard: bool) -> Self {
        Self {
            x: 0,
            y: 0,
            fx: half_cell(),
            fy: half_cell(),
            face: 0,
            stone: [0; 4],
            magic: world::MAGIC_MAX,
            cool: 0,
            back_room,
            back_x: (back_x * 16.0) as i16,
            back_y: (back_y * 16.0) as i16,
            from_yard,
            slides: 0,
            coast: 0,
            coast_dx: 0,
            coast_dy: 0,
            footwear: 0,
            skid_x: 0,
            skid_y: 0,
            skid_dx: 0,
            skid_dy: 0,
            skid_age: 255,
            step_dx: 0,
            step_dy: 0,
            glide: false,
            acted: 0,
            rest: 0,
            tool: 0,
            haul: [0; strata::HAUL_SLOTS],
            pack_extra: 0,
            dash: 0,
            dash_cool: 0,
            dash_dx: 0,
            dash_dy: 0,
        }
    }

    pub fn hauled(&self) -> u8 {
        self.haul.iter().fold(0u8, |a, n| a.saturating_add(*n))
    }

    pub fn holds(&self) -> u8 {
        world::CARRY_LIMIT.saturating_add(self.pack_extra)
    }

    pub fn room(&self) -> u8 {
        self.holds().saturating_sub(self.stone.iter().sum::<u8>().saturating_add(self.hauled()))
    }

    pub(crate) fn stow(&mut self, good: &str, n: u8) -> u8 {
        let Some(i) = strata::good_index(good) else { return 0 };
        let mut got = 0;
        for _ in 0..n {
            if self.room() == 0 && strata::is_ore(good) {
                if let Some(j) = (0..strata::GOODS.len()).find(|&j| self.haul[j] > 0 && !strata::is_ore(strata::GOODS[j])) {
                    self.haul[j] -= 1;
                } else if let Some(k) = (0..4).find(|&k| self.stone[k] > 0) {
                    self.stone[k] -= 1;
                }
            }
            if self.room() == 0 {
                break;
            }
            self.haul[i] = self.haul[i].saturating_add(1);
            got += 1;
        }
        got
    }

    pub fn tool_tier(&self) -> u8 {
        self.tool.max(1)
    }

    pub(crate) fn stride(&self) -> (i32, i32) {
        let left = i32::from(self.cool.min(MOVE_EVERY));
        (-i32::from(self.step_dx) * left, -i32::from(self.step_dy) * left)
    }

    pub(crate) fn stepping(&self) -> bool {
        self.cool > 0 && (self.step_dx != 0 || self.step_dy != 0)
    }

    pub(crate) fn gliding(&self) -> bool {
        self.stepping() && self.glide
    }

    pub(crate) fn swinging(&self, tick: u32) -> Option<u32> {
        let age = (tick + 1).checked_sub(self.acted)?;
        (self.acted > 0 && age < u32::from(self.rest)).then_some(age)
    }

    pub(crate) fn digging(&self, tick: u32) -> Option<u32> {
        let age = self.swinging(tick)?;
        (self.rest == SWING_EVERY).then_some(age)
    }

    fn rested(&self, tick: u32) -> bool {
        self.swinging(tick).is_none()
    }

    fn act(&mut self, tick: u32, rest: u8) {
        self.acted = tick + 1;
        self.rest = rest;
    }

    #[cfg(test)]
    pub(crate) fn pose_north_dig(&mut self, tick: u32) {
        self.face = 3;
        self.acted = tick.max(1);
        self.rest = SWING_EVERY;
    }

    pub(crate) fn pack(&self) -> world::Pack {
        world::Pack {
            magic: self.magic,
            stone: self.stone,
            footwear: boots_of(self.footwear),
            others: self.hauled(),
            holds: self.holds(),
        }
    }

    pub(crate) fn skid(&self) -> Option<((i32, i32), (i32, i32), u8)> {
        if self.skid_age >= 15 || (self.skid_dx == 0 && self.skid_dy == 0) {
            return None;
        }
        Some((
            (i32::from(self.skid_x), i32::from(self.skid_y)),
            (i32::from(self.skid_dx), i32::from(self.skid_dy)),
            self.skid_age,
        ))
    }

    fn store_pack(&mut self, pack: &world::Pack) {
        self.magic = pack.magic;
        self.stone = pack.stone;
    }
}

fn skid_none() -> u8 {
    255
}

fn boots_of(n: u8) -> world::Footwear {
    match n {
        1 => world::Footwear::Grip,
        2 => world::Footwear::Blades,
        _ => world::Footwear::Plain,
    }
}

#[derive(Clone, Debug, Default)]
struct Diet {
    ready: bool,
    seed: u32,
    awake: Vec<u32>,
    sealed: Vec<u32>,
    stirred: Vec<u32>,
}

impl PartialEq for Diet {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Diet {}

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
pub struct Field {
    #[serde(default, skip_serializing_if = "u32_zero")]
    pub seed: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub changes: BTreeMap<u32, u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub seats: BTreeMap<u32, Seat>,
    #[serde(default, skip_serializing_if = "u16_zero")]
    pub depth: u16,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub deep: BTreeMap<u16, Field>,
    #[serde(default, skip_serializing_if = "u16_zero")]
    pub sunk: u16,
    #[serde(default, skip_serializing_if = "u8_zero")]
    pub sinking: u8,
    #[serde(skip)]
    moves: Vec<(u32, u16)>,
    #[serde(skip)]
    climb_hold: BTreeMap<u32, u32>,
    #[serde(skip)]
    build_hold: BTreeMap<u32, u32>,
    #[serde(skip)]
    pub(crate) works_why: BTreeMap<String, String>,
    #[serde(skip)]
    pub(crate) strata_told: std::collections::BTreeSet<u32>,
    #[serde(skip)]
    pub(crate) bench_held: BTreeMap<u32, kit::Line>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) mouth_stand: BTreeMap<u32, u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) stake_hold: BTreeMap<u32, u32>,
    /// Held-E ticks toward starting a world line on the map: the stake
    /// hold counter, kept on the field the surface tick already reads.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) world_hold: BTreeMap<u32, u32>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub(crate) mouth_left: std::collections::BTreeSet<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mouth: Option<(i16, i16)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_tile: Option<(i16, i16)>,
    #[serde(default, skip_serializing_if = "u32_zero")]
    pub world: u32,
    #[serde(skip)]
    pub(crate) bench_line: BTreeMap<u32, u8>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) gas: BTreeMap<u32, u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) breached: Vec<u8>,
    #[serde(skip)]
    pub(crate) warned: std::collections::BTreeSet<u32>,
    #[serde(skip)]
    pub(crate) flaring: BTreeMap<u32, u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) gauges: BTreeMap<u32, assay::Gauge>,
    #[serde(skip)]
    pub(crate) read_press: std::collections::BTreeSet<u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) rides: BTreeMap<u32, cartrun::Ride>,
    #[serde(skip)]
    pub(crate) dash_down: BTreeMap<u32, bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) charges: Vec<charges::Charge>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) bomb_hold: BTreeMap<u32, u32>,
    #[serde(skip)]
    pub(crate) recent_blasts: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nuggets: Vec<nuggets::Nugget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knock: Option<knocking::Knocking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cage: Option<knocking::Cage>,
    #[serde(skip)]
    pub(crate) cage_hold: BTreeMap<u32, u32>,
    #[serde(skip)]
    pub(crate) descents: Vec<(u16, u8, u32)>,
    #[serde(skip)]
    pub cave_exports: Vec<cavefile::CaveFile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cave_offers: Vec<cavefile::CaveCard>,
    #[serde(skip)]
    pub cave_wanted: Option<String>,
    #[serde(skip)]
    pub exports: Vec<plans::Plan>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub challenges: Vec<plans::Plan>,
    #[serde(skip)]
    pub(crate) said: BTreeMap<(u32, u64), u32>,
    #[serde(skip)]
    pub(crate) laying: BTreeMap<u32, (i16, i16)>,
    #[serde(skip)]
    pub(crate) feet: Vec<(u16, i32, i32)>,
    #[serde(skip)]
    pub(crate) lifts_to: Vec<(u32, u16, (i32, i32))>,
    #[serde(skip)]
    clock: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    fires: BTreeMap<u32, u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    steams: BTreeMap<u32, u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    acids: BTreeMap<u32, u8>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    melts: BTreeMap<u32, u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bursts: Vec<Burst>,
    #[serde(default, skip_serializing_if = "u32_zero")]
    pub grip_by: u32,
    #[serde(default, skip_serializing_if = "u32_zero")]
    pub blades_by: u32,
    #[serde(skip)]
    mouth_hold: BTreeMap<u32, u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub proven: Vec<(i32, i32)>,
    #[serde(skip)]
    interact_down: BTreeMap<u32, bool>,
    #[serde(skip)]
    diet: Diet,
}

fn u32_zero(n: &u32) -> bool {
    *n == 0
}

fn u16_zero(n: &u16) -> bool {
    *n == 0
}

fn u8_zero(n: &u8) -> bool {
    *n == 0
}

impl super::Surface for Field {
    fn tile(&self, x: f32, y: f32) -> Tile {
        self.tile_of((x / TILE_UNITS).floor() as i32, (y / TILE_UNITS).floor() as i32)
    }
}

impl Field {
    /// The tile a cell reads as to the shared mover (`rules::Grid::slide`):
    /// cave cells are one `TILE_UNITS` square each, so a knight below
    /// ground walks the very same slide the rooms use, continuously.
    pub(crate) fn tile_of(&self, x: i32, y: i32) -> Tile {
        if self.cell(x, y).is_some_and(|c| c.open()) {
            Tile::Floor
        } else {
            Tile::Wall
        }
    }

    /// Continuous float slide with wall sliding and smooth corner assist so
    /// knights glide through narrow 1-cell cave tunnels without snagging.
    pub(crate) fn slide_feet(&self, (x, y): (f32, f32), (dx, dy): (f32, f32)) -> (f32, f32) {
        let grid = super::Grid { surface: self, barred: true, bog: false };
        let r = CAVE_RADIUS;
        if !grid.clear(x, y, r, super::Mover::Hero) {
            let cx = (x / TILE_UNITS).floor() as i32;
            let cy = (y / TILE_UNITS).floor() as i32;
            let mut best: Option<(f32, f32, f32)> = None;
            for oy in -1..=1 {
                for ox in -1..=1 {
                    let (nx, ny) = (cx + ox, cy + oy);
                    if self.tile_of(nx, ny) == Tile::Floor {
                        let tx = (nx as f32 + 0.5) * TILE_UNITS;
                        let ty = (ny as f32 + 0.5) * TILE_UNITS;
                        let d = (tx - x).hypot(ty - y);
                        if best.is_none_or(|b| d < b.0) {
                            best = Some((d, tx, ty));
                        }
                    }
                }
            }
            if let Some((_, tx, ty)) = best {
                let step = dx.hypot(dy).max(CAVE_SPEED * super::DT);
                let (ux, uy) = super::unit(tx - x, ty - y);
                return (x + ux * step.min((tx - x).abs()), y + uy * step.min((ty - y).abs()));
            }
            return (x, y);
        }
        let mut nx = x;
        let mut ny = y;
        if dx != 0.0 {
            if grid.clear(nx + dx, ny, r, super::Mover::Hero) {
                nx += dx;
            } else if dy == 0.0 {
                // Exact lane-centering corner assist: never overshoots into the
                // opposite wall of a 1-cell tunnel, and carries leftover step
                // distance into the opened passage in the same tick.
                let step = dx.abs();
                let cy = (ny / TILE_UNITS).floor() as i32;
                let center_y = (cy as f32 + 0.5) * TILE_UNITS;
                let mut target_y = if grid.clear(nx + dx, center_y, r, super::Mover::Hero) {
                    Some(center_y)
                } else {
                    let up_c = ((cy - 1) as f32 + 0.5) * TILE_UNITS;
                    let dn_c = ((cy + 1) as f32 + 0.5) * TILE_UNITS;
                    let up = (ny - up_c).abs() <= TILE_UNITS + CORNER_ASSIST
                        && grid.clear(nx + dx, up_c, r, super::Mover::Hero);
                    let dn = (dn_c - ny).abs() <= TILE_UNITS + CORNER_ASSIST
                        && grid.clear(nx + dx, dn_c, r, super::Mover::Hero);
                    match (up, dn) {
                        (true, false) => Some(up_c),
                        (false, true) => Some(dn_c),
                        (true, true) => Some(if (ny - up_c).abs() <= (dn_c - ny).abs() { up_c } else { dn_c }),
                        (false, false) => None,
                    }
                };
                if let Some(ty) = target_y.take() {
                    let diff = ty - ny;
                    let nudge = diff.abs().min(step) * diff.signum();
                    if nudge != 0.0 && grid.clear(nx, ny + nudge, r, super::Mover::Hero) {
                        ny += nudge;
                        let rem = (step - nudge.abs()).max(0.0) * dx.signum();
                        if rem != 0.0 && grid.clear(nx + rem, ny, r, super::Mover::Hero) {
                            nx += rem;
                        }
                    }
                }
            }
        }
        if dy != 0.0 {
            if grid.clear(nx, ny + dy, r, super::Mover::Hero) {
                ny += dy;
            } else if dx == 0.0 {
                let step = dy.abs();
                let cx = (nx / TILE_UNITS).floor() as i32;
                let center_x = (cx as f32 + 0.5) * TILE_UNITS;
                let mut target_x = if grid.clear(center_x, ny + dy, r, super::Mover::Hero) {
                    Some(center_x)
                } else {
                    let lt_c = ((cx - 1) as f32 + 0.5) * TILE_UNITS;
                    let rt_c = ((cx + 1) as f32 + 0.5) * TILE_UNITS;
                    let lt = (nx - lt_c).abs() <= TILE_UNITS + CORNER_ASSIST
                        && grid.clear(lt_c, ny + dy, r, super::Mover::Hero);
                    let rt = (rt_c - nx).abs() <= TILE_UNITS + CORNER_ASSIST
                        && grid.clear(rt_c, ny + dy, r, super::Mover::Hero);
                    match (lt, rt) {
                        (true, false) => Some(lt_c),
                        (false, true) => Some(rt_c),
                        (true, true) => Some(if (nx - lt_c).abs() <= (rt_c - nx).abs() { lt_c } else { rt_c }),
                        (false, false) => None,
                    }
                };
                if let Some(tx) = target_x.take() {
                    let diff = tx - nx;
                    let nudge = diff.abs().min(step) * diff.signum();
                    if nudge != 0.0 && grid.clear(nx + nudge, ny, r, super::Mover::Hero) {
                        nx += nudge;
                        let rem = (step - nudge.abs()).max(0.0) * dy.signum();
                        if rem != 0.0 && grid.clear(nx, ny + rem, r, super::Mover::Hero) {
                            ny += rem;
                        }
                    }
                }
            }
        }
        (nx, ny)
    }

    /// Advance one seat's continuous movement, dodge roll, and ice coasting.
    /// Shared verbatim by host `tick_one_cave` and client `Run::predict_cave`.
    /// Returns `(crossed_cell, old_cell, started_roll)`.
    pub(crate) fn step_seat(&self, seat: &mut Seat, input: &Input, dash_edge: bool) -> (bool, (i16, i16), bool) {
        seat.ensure_feet();
        let old = (seat.x, seat.y);
        if seat.cool > 0 {
            seat.cool -= 1;
        }
        if seat.dash_cool > 0 {
            seat.dash_cool -= 1;
        }
        let (dx, dy) = facing(input);
        let mut started_roll = false;
        if dash_edge && seat.dash == 0 && seat.dash_cool == 0 {
            let (rx, ry) = if dx != 0 || dy != 0 { (dx, dy) } else { face_step(seat.face) };
            seat.dash = CAVE_ROLL_TICKS;
            seat.dash_cool = CAVE_ROLL_REARM;
            seat.dash_dx = rx as i8;
            seat.dash_dy = ry as i8;
            seat.coast = 0;
            seat.glide = false;
            seat.face = face_of(rx, ry);
            started_roll = true;
        }
        let prev_feet = (seat.fx, seat.fy);
        let mut moved = false;
        if seat.dash > 0 {
            let (ux, uy) = super::unit(f32::from(seat.dash_dx), f32::from(seat.dash_dy));
            let step = CAVE_ROLL_SPEED * super::DT;
            let (nx, ny) = self.slide_feet((seat.fx, seat.fy), (ux * step, uy * step));
            seat.fx = nx;
            seat.fy = ny;
            seat.dash -= 1;
            seat.step_dx = seat.dash_dx;
            seat.step_dy = seat.dash_dy;
            seat.glide = false;
            seat.cool = 2;
            moved = (nx - prev_feet.0).abs() + (ny - prev_feet.1).abs() > 1e-4;
        } else if dx != 0 || dy != 0 {
            let (ux, uy) = super::unit(dx as f32, dy as f32);
            let step = CAVE_SPEED * super::DT;
            let (nx, ny) = self.slide_feet((seat.fx, seat.fy), (ux * step, uy * step));
            seat.fx = nx;
            seat.fy = ny;
            seat.face = face_of(dx, dy);
            seat.glide = false;
            moved = (nx - prev_feet.0).abs() + (ny - prev_feet.1).abs() > 1e-4;
            if moved {
                seat.step_dx = dx as i8;
                seat.step_dy = dy as i8;
                seat.cool = 2;
            }
        } else if seat.coast > 0 {
            let cx = i32::from(seat.coast_dx);
            let cy = i32::from(seat.coast_dy);
            if cx != 0 || cy != 0 {
                let (ux, uy) = super::unit(cx as f32, cy as f32);
                let step = CAVE_SPEED * 1.15 * super::DT;
                let (nx, ny) = self.slide_feet((seat.fx, seat.fy), (ux * step, uy * step));
                let delta = (nx - prev_feet.0).abs() + (ny - prev_feet.1).abs();
                if delta > 1e-4 {
                    seat.fx = nx;
                    seat.fy = ny;
                    seat.step_dx = cx as i8;
                    seat.step_dy = cy as i8;
                    seat.glide = true;
                    seat.cool = 2;
                    moved = true;
                } else {
                    seat.coast = 0;
                    seat.glide = false;
                }
            } else {
                seat.coast = 0;
                seat.glide = false;
            }
        } else {
            seat.glide = false;
            if seat.cool == 0 {
                seat.step_dx = 0;
                seat.step_dy = 0;
            }
        }
        seat.sync_cell();
        let crossed = (seat.x, seat.y) != old;
        if crossed && seat.glide && seat.coast > 0 {
            seat.coast -= 1;
            seat.slides = seat.slides.saturating_add(1);
            if seat.coast == 0 {
                seat.glide = false;
            }
        }
        let _ = moved;
        (crossed, old, started_roll)
    }

    pub fn quiet(&self) -> bool {
        self.seed == 0 && self.changes.is_empty() && self.seats.is_empty() && self.deep.is_empty() && self.sunk == 0
    }

    pub fn open(&self) -> bool {
        !self.seats.is_empty() || self.deep.values().any(|f| !f.seats.is_empty())
    }

    pub fn inside(&self, id: u32) -> bool {
        self.seats.contains_key(&id) || self.deep.values().any(|f| f.seats.contains_key(&id))
    }

    pub fn depth_of(&self, id: u32) -> Option<u16> {
        if self.seats.contains_key(&id) {
            return Some(self.depth);
        }
        self.deep.iter().find(|(_, f)| f.seats.contains_key(&id)).map(|(d, _)| *d)
    }

    pub fn field_of(&self, id: u32) -> &Field {
        self.deep.values().find(|f| f.seats.contains_key(&id)).unwrap_or(self)
    }

    pub fn all_seats(&self) -> Vec<(u32, u16, Seat)> {
        let mut out: Vec<(u32, u16, Seat)> = self.seats.iter().map(|(id, s)| (*id, self.depth, *s)).collect();
        for (d, f) in &self.deep {
            out.extend(f.seats.iter().map(|(id, s)| (*id, *d, *s)));
        }
        out
    }

    pub(crate) fn ground(&self) -> Ground {
        if self.depth == 0 {
            Ground::Top(base(self.seed))
        } else {
            Ground::Deep(strata::stratum(&self.site(), self.depth))
        }
    }

    pub fn site(&self) -> strata::Site {
        match self.mouth {
            None => home_site(self.seed),
            Some(t) => {
                let t = self.at_tile.unwrap_or(t);
                strata::Site { seed: self.seed.max(1), world_seed: self.world, tile: (i32::from(t.0), i32::from(t.1)) }
            }
        }
    }

    pub(crate) fn below(&self, depth: u16, changes: BTreeMap<u32, u64>) -> Field {
        Field { seed: self.seed, depth, changes, mouth: self.mouth, at_tile: self.at_tile, world: self.world, ..Field::default() }
    }

    pub fn stratum(&self) -> Option<Arc<strata::Stratum>> {
        (self.depth > 0).then(|| strata::stratum(&self.site(), self.depth))
    }

    /// Take over what a layer left pending while it was ticked in the
    /// root's place (`Run::tick_caves`): every list the rest of the tick
    /// reads off the root. A new pending list is carried here, and only
    /// here, or the layer that left it would quietly lose it.
    pub(crate) fn carry_over(&mut self, from: &mut Field) {
        self.moves.append(&mut from.moves);
        self.descents.append(&mut from.descents);
        self.feet.append(&mut from.feet);
        self.exports.append(&mut from.exports);
        self.lifts_to.append(&mut from.lifts_to);
    }

    fn hold_tick(&mut self, id: u32) -> u32 {
        let n = self.build_hold.entry(id).or_default();
        *n = n.saturating_add(1);
        *n
    }

    fn climb_tick(&mut self, id: u32) -> u32 {
        let n = self.climb_hold.entry(id).or_default();
        *n = n.saturating_add(1);
        *n
    }

    fn step_off(&self, ladder: (i32, i32)) -> (i32, i32) {
        for r in 2..7 {
            for (dx, dy) in [(r, 0), (-r, 0), (r, 1), (-r, 1), (0, r), (r, r), (-r, r), (0, -r), (r, -r), (-r, -r)] {
                let at = (ladder.0 + dx, ladder.1 + dy);
                let taken = self.seats.values().any(|s| (i32::from(s.x), i32::from(s.y)) == at);
                if !taken && self.cell(at.0, at.1).is_some_and(|c| c.open() && c.fluid == world::FLUID_NONE) {
                    return at;
                }
            }
        }
        ladder
    }

    pub fn mouth_tick(&mut self, id: u32) -> u32 {
        let n = self.mouth_hold.entry(id).or_default();
        *n = n.saturating_add(1);
        *n
    }

    pub fn clear_mouth(&mut self, id: u32) {
        self.mouth_hold.remove(&id);
    }

    fn burst(&mut self, at: u32, x: i32, y: i32, kind: u8) {
        if self.bursts.len() >= BURST_CAP {
            self.bursts.remove(0);
        }
        self.bursts.push(Burst { at, x: x as i16, y: y as i16, kind });
    }

    fn drop_old_bursts(&mut self, tick: u32) {
        if !self.bursts.is_empty() {
            self.bursts.retain(|b| tick < b.at.saturating_add(BURST_KEPT));
        }
    }

    pub fn view_live(&self) -> world::Cave {
        let mut cave = self.view();
        self.wake_hot(&mut cave);
        cave
    }

    pub(crate) fn step_fluids_scan(&mut self) {
        if self.seats.is_empty() {
            return;
        }
        let before = self.view_live();
        let mut after = before.clone();
        for y in 0..world::MAP_H {
            for x in 0..world::MAP_W {
                if after.at(x, y).is_some_and(|c| c.fluid != 0 || c.melt > 0 || c.fire > 0 || c.steam > 0) {
                    after.wake(x, y);
                }
            }
        }
        after.step_sim();
        self.clock = self.clock.saturating_add(1);
        for y in 0..world::MAP_H {
            for x in 0..world::MAP_W {
                let a = after.at(x, y).unwrap();
                let b = before.at(x, y).unwrap();
                if a != b {
                    self.absorb(x, y, b, a);
                }
            }
        }
    }

    pub fn step_fluids(&mut self) {
        if self.seats.is_empty() {
            return;
        }
        self.prepare_diet();
        let touch: Vec<usize> = self.diet.awake.iter().map(|i| *i as usize).collect();
        let sealed: Vec<usize> = self.diet.sealed.iter().map(|i| *i as usize).collect();
        if touch.is_empty() && sealed.is_empty() {
            return;
        }
        let after = {
            let field = &*self;
            world::react_touch(world::MAP_W, world::MAP_H, 0, |i| field.cell_live_idx(i), &touch, &sealed)
        };
        self.store_react(&after);
        self.retarget_awake(&after);
    }

    fn store_react(&mut self, after: &[(usize, world::Cell)]) {
        let before: Vec<world::Cell> = after.iter().map(|&(i, _)| self.cell_live_idx(i)).collect();
        self.clock = self.clock.saturating_add(1);
        for (n, &(i, a)) in after.iter().enumerate() {
            let x = (i as i32) % world::MAP_W;
            let y = (i as i32) / world::MAP_W;
            if before[n] != a {
                self.absorb(x, y, &before[n], &a);
            }
        }
    }

    fn cell_live_idx(&self, i: usize) -> world::Cell {
        let x = (i as i32) % world::MAP_W;
        let y = (i as i32) / world::MAP_W;
        let cell = self.cell(x, y).unwrap_or(world::Cell {
            flags: 0,
            fire: 0,
            fluid: 0,
            amount: 0,
            integrity: 0,
            steam: 0,
            height: y as u8,
            stone: 0,
            melt: 0,
            swings: 0,
        });
        cell
    }

    fn prepare_diet(&mut self) {
        if !self.diet.ready || self.diet.seed != self.seed {
            self.seed_diet();
        }
        let stirred = std::mem::take(&mut self.diet.stirred);
        self.note_awake(stirred);
    }

    fn seed_diet(&mut self) {
        let ground = self.ground();
        let mut awake = Vec::new();
        let mut sealed = Vec::new();
        for (i, c) in ground.cave().world.cells.iter().enumerate() {
            if c.fluid != world::FLUID_NONE || c.melt > 0 || c.fire > 0 || c.steam > 0 {
                awake.push(i as u32);
            }
            if c.sealed() {
                sealed.push(i as u32);
            }
        }
        for &k in self
            .changes
            .keys()
            .chain(self.melts.keys())
            .chain(self.fires.keys())
            .chain(self.steams.keys())
            .chain(self.acids.keys())
        {
            let x = (k & 0x0fff) as i32;
            let y = ((k >> 12) & 0x0fff) as i32;
            if let Some(i) = index_of(x, y) {
                awake.push(i);
            }
        }
        self.diet.awake.clear();
        self.diet.sealed = sealed;
        self.diet.seed = self.seed;
        self.diet.ready = true;
        self.note_awake(awake);
        let sealed = std::mem::take(&mut self.diet.sealed);
        self.diet.sealed = sealed.into_iter().filter(|&i| self.cell_live_idx(i as usize).sealed()).collect();
    }

    fn note_awake(&mut self, extra: Vec<u32>) {
        let w = world::MAP_W;
        let h = world::MAP_H;
        let seeds = extra.clone();
        self.diet.awake.extend(extra);
        for i in seeds {
            let x = (i as i32) % w;
            let y = (i as i32) / w;
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                let nx = x + dx;
                let ny = y + dy;
                if nx < 0 || ny < 0 || nx >= w || ny >= h {
                    continue;
                }
                self.diet.awake.push((ny * w + nx) as u32);
            }
        }
        self.diet.awake.sort_unstable();
        self.diet.awake.dedup();
    }

    fn retarget_awake(&mut self, after: &[(usize, world::Cell)]) {
        let mut next = Vec::new();
        for &(i, c) in after {
            if c.fluid != world::FLUID_NONE || c.melt > 0 || c.fire > 0 || c.steam > 0 {
                next.push(i as u32);
            }
        }
        next.extend(std::mem::take(&mut self.diet.stirred));
        self.diet.awake.clear();
        self.note_awake(next);
        let sealed = std::mem::take(&mut self.diet.sealed);
        self.diet.sealed = sealed
            .into_iter()
            .filter(|&i| self.cell_live_idx(i as usize).sealed())
            .collect();
    }

    fn stir(&mut self, x: i32, y: i32) {
        if let Some(i) = index_of(x, y) {
            self.diet.stirred.push(i);
        }
    }


    fn wake_hot(&self, cave: &mut world::Cave) {
        let mut keys: Vec<u32> = self
            .fires
            .keys()
            .chain(self.steams.keys())
            .chain(self.melts.keys())
            .copied()
            .collect();
        keys.sort_unstable();
        keys.dedup();
        for key in keys {
            let x = (key & 0x0fff) as i32;
            let y = ((key >> 12) & 0x0fff) as i32;
            if cave.at(x, y).is_some_and(|c| c.fire > 0 || c.steam > 0 || c.melt > 0) {
                cave.wake(x, y);
            }
        }
    }

    fn paint_hot(&self, cave: &mut world::Cave) {
        let mut keys: Vec<u32> = self
            .fires
            .keys()
            .chain(self.steams.keys())
            .chain(self.acids.keys())
            .chain(self.melts.keys())
            .copied()
            .collect();
        keys.sort_unstable();
        keys.dedup();
        for key in keys {
            let x = (key & 0x0fff) as i32;
            let y = ((key >> 12) & 0x0fff) as i32;
            if let Some(cell) = cave.at_mut(x, y) {
                self.paint_cell(key, cell);
            }
        }
    }

    fn paint_cell(&self, key: u32, cell: &mut world::Cell) {
        let now = self.clock;
        if let Some(&caught) = self.fires.get(&key) {
            cell.fire = fire_left(caught, now);
        }
        if let Some(&end) = self.steams.get(&key) {
            cell.steam = ticks_left(end, now);
        }
        if let Some(&left) = self.acids.get(&key) {
            if cell.wall() {
                cell.integrity = left;
            }
        }
        if let Some(&at) = self.melts.get(&key) {
            cell.melt = ticks_left(at, now);
        }
    }

    fn absorb(&mut self, x: i32, y: i32, before: &world::Cell, after: &world::Cell) {
        if !same_pack(before, after) {
            let packed = key(x, y);
            if self.changes.len() < CHANGE_CAP || self.changes.contains_key(&packed) {
                self.changes.insert(packed, pack_cell(x, y, after));
                self.stir(x, y);
            }
        }
        self.keep_ephemeral(x, y, after);
    }

    fn keep_ephemeral(&mut self, x: i32, y: i32, cell: &world::Cell) {
        let k = key(x, y);
        self.keep_fire(k, cell.fire);
        Self::keep_until(&mut self.steams, self.clock, k, cell.steam);
        Self::keep_until(&mut self.melts, self.clock, k, cell.melt);
        self.keep_acid(x, y, cell);
    }

    fn keep_fire(&mut self, k: u32, fire: u8) {
        let now = self.clock;
        let predicted = self.fires.get(&k).copied().map(|c| fire_left(c, now)).unwrap_or(0);
        if fire == predicted {
            if fire == 0 {
                self.fires.remove(&k);
            }
            return;
        }
        if fire == 0 {
            self.fires.remove(&k);
            return;
        }
        let age = u32::from(world::FIRE_LIFE.saturating_sub(fire));
        self.fires.insert(k, now.saturating_sub(age));
    }

fn keep_until(map: &mut BTreeMap<u32, u32>, now: u32, k: u32, left: u8) {
        let predicted = map.get(&k).copied().map(|end| ticks_left(end, now)).unwrap_or(0);
        if left == predicted {
            if left == 0 {
                map.remove(&k);
            }
            return;
        }
        if left == 0 {
            map.remove(&k);
        } else {
            map.insert(k, now.saturating_add(u32::from(left)));
        }
    }

    fn keep_acid(&mut self, x: i32, y: i32, cell: &world::Cell) {
        let k = key(x, y);
        if !cell.wall() || cell.integrity == 0 {
            self.acids.remove(&k);
            return;
        }
        let born = world::cell_from(world::terrain(self.seed, x, y), x, y).integrity;
        if cell.integrity == born {
            self.acids.remove(&k);
        } else if self.acids.get(&k) != Some(&cell.integrity) {
            self.acids.insert(k, cell.integrity);
        }
    }

    pub fn soft_aim(&self) -> Option<(i16, i16, i8, i8)> {
        let cave = self.view();
        for y in 1..world::MAP_H - 1 {
            for x in 1..world::MAP_W - 1 {
                let Some(cell) = cave.at(x, y) else { continue };
                if !(cell.wall() && !cell.hard() && !cell.ice()) {
                    continue;
                }
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let ox = x - dx;
                    let oy = y - dy;
                    if cave.at(ox, oy).is_some_and(|c| c.open() && !c.wall()) {
                        return Some((ox as i16, oy as i16, dx as i8, dy as i8));
                    }
                }
            }
        }
        None
    }

    pub fn fingerprint(&self) -> u64 {
        let mut n = u64::from(self.seed);
        for (k, v) in &self.changes {
            n = n.wrapping_mul(0x100000001b3).wrapping_add(u64::from(*k));
            n = n.wrapping_mul(0x100000001b3).wrapping_add(*v);
        }
        for (k, v) in &self.fires {
            n = n.wrapping_mul(0x100000001b3).wrapping_add(u64::from(*k));
            n = n.wrapping_mul(0x100000001b3).wrapping_add(u64::from(*v));
        }
        for (k, v) in &self.steams {
            n = n.wrapping_mul(0x100000001b3).wrapping_add(u64::from(*k) ^ 0x51);
            n = n.wrapping_mul(0x100000001b3).wrapping_add(u64::from(*v));
        }
        for (k, v) in &self.acids {
            n = n.wrapping_mul(0x100000001b3).wrapping_add(u64::from(*k) ^ 0xa3);
            n = n.wrapping_mul(0x100000001b3).wrapping_add(u64::from(*v));
        }
        for (k, v) in &self.melts {
            n = n.wrapping_mul(0x100000001b3).wrapping_add(u64::from(*k) ^ 0x1d);
            n = n.wrapping_mul(0x100000001b3).wrapping_add(u64::from(*v));
        }
        n = n.wrapping_mul(0x100000001b3).wrapping_add(u64::from(self.depth) << 32 | u64::from(self.sunk) << 8 | u64::from(self.sinking));
        for (d, f) in &self.deep {
            n = n.wrapping_mul(0x100000001b3).wrapping_add(u64::from(*d) ^ f.fingerprint());
        }
        n
    }

    pub fn view(&self) -> Cave {
        if self.depth > 0 {
            let mut cave = self.ground().cave().clone();
            for (key, packed) in &self.changes {
                apply(&mut cave, *key, *packed);
            }
            self.paint_hot(&mut cave);
            return cave;
        }
        self.view_as(self.seed)
    }

    pub(crate) fn view_as(&self, seed: u32) -> Cave {
        let mut cave = base(seed).cave.clone();
        for (key, packed) in &self.changes {
            apply(&mut cave, *key, *packed);
        }
        self.paint_hot(&mut cave);
        cave
    }

    pub(crate) fn cell(&self, x: i32, y: i32) -> Option<world::Cell> {
        let ground = self.ground();
        let mut cell = *ground.cave().at(x, y)?;
        if let Some(packed) = self.changes.get(&key(x, y)) {
            lay(&mut cell, *packed);
        }
        self.paint_cell(key(x, y), &mut cell);
        Some(cell)
    }

    fn edit(&mut self, x: i32, y: i32, f: impl FnOnce(&mut Cave)) {
        let mut cave = self.view();
        f(&mut cave);
        if let Some(cell) = cave.at(x, y).copied() {
            self.record(x, y, &cell);
        }
    }

    fn record(&mut self, x: i32, y: i32, cell: &world::Cell) {
        let k = key(x, y);
        if self.changes.len() >= CHANGE_CAP && !self.changes.contains_key(&k) {
            if let Some(drop) = self.changes.keys().copied().find(|key| *key != k) {
                self.changes.remove(&drop);
            }
        }
        self.changes.insert(k, pack_cell(x, y, cell));
        self.keep_ephemeral(x, y, cell);
        self.stir(x, y);
    }
}

fn key(x: i32, y: i32) -> u32 {
    ((x as u32) & 0x0fff) | (((y as u32) & 0x0fff) << 12)
}

fn index_of(x: i32, y: i32) -> Option<u32> {
    if x < 0 || y < 0 || x >= world::MAP_W || y >= world::MAP_H {
        None
    } else {
        Some((y * world::MAP_W + x) as u32)
    }
}


fn fire_left(caught: u32, now: u32) -> u8 {
    let age = now.saturating_sub(caught);
    if age < u32::from(world::FIRE_LIFE) {
        (u32::from(world::FIRE_LIFE) - age) as u8
    } else {
        0
    }
}

fn ticks_left(end: u32, now: u32) -> u8 {
    if end > now {
        (end - now).min(255) as u8
    } else {
        0
    }
}

fn same_pack(a: &world::Cell, b: &world::Cell) -> bool {
    a.flags == b.flags
        && a.fluid == b.fluid
        && a.amount == b.amount
        && a.stone == b.stone
        && a.swings == b.swings
}

fn pack_cell(x: i32, y: i32, cell: &world::Cell) -> u64 {
    let flags = cell.flags as u64;
    let fluid = u64::from(cell.fluid);
    let amount = u64::from(cell.amount);
    let stone = u64::from(cell.stone);
    (u64::from(key(x, y)))
        | (flags << 24)
        | (fluid << 40)
        | (amount << 48)
        | (stone << 56)
        | (u64::from(cell.swings & 0x0f) << 60)
}

fn apply(cave: &mut Cave, key: u32, packed: u64) {
    let x = (key & 0x0fff) as i32;
    let y = ((key >> 12) & 0x0fff) as i32;
    if let Some(cell) = cave.at_mut(x, y) {
        lay(cell, packed);
    }
}

fn lay(cell: &mut world::Cell, packed: u64) {
    cell.flags = ((packed >> 24) & 0xffff) as u16;
    cell.fluid = ((packed >> 40) & 0xff) as u8;
    cell.amount = ((packed >> 48) & 0xff) as u8;
    cell.stone = ((packed >> 56) & 0x0f) as u8;
    cell.swings = ((packed >> 60) & 0x0f) as u8;
    cell.integrity = 0;
}

impl Run {
    pub fn stamp_cave_mouth(&mut self) {
        if self.dungeon.depth != 1 {
            return;
        }
        let at = self.at;
        let Some(room) = self.dungeon.rooms.get_mut(at) else {
            return;
        };
        if room.kind != RoomKind::Start {
            return;
        }
        let (col, row, _, _) = FLOOR_MOUTH.at;
        if col >= 0 && row >= 0 {
            room.set(col as usize, row as usize, Tile::Stairs);
        }
    }

    pub(crate) fn cave_seed(&self) -> u32 {
        if self.caves.seed != 0 {
            return self.caves.seed;
        }
        let seed = self.seed as u32;
        if seed == 0 { world::DEMO_SEED } else { seed }
    }

    pub fn enter_cave(&mut self, from_yard: bool) {
        self.keep_cave_seed();
        let ids: Vec<u32> = self
            .players
            .iter()
            .filter(|(_, h)| h.hp > 0 && !h.stone)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.enter_one(id, from_yard);
        }
        self.cues.push("entrance:cave".to_string());
    }

    pub fn enter_one(&mut self, id: u32, from_yard: bool) {
        if self.players.get(&id).is_none_or(|h| h.hp == 0 || h.stone) || self.caves.inside(id) {
            return;
        }
        self.keep_cave_seed();
        let back_room = self.at as u16;
        let (x, y) = self.players.get(&id).map(|h| (h.x, h.y)).unwrap_or((0.0, 0.0));
        let (sx, sy) = self.arrival_for_next();
        let seat = self
            .caves
            .seats
            .entry(id)
            .or_insert_with(|| Seat::at(back_room, x, y, from_yard));
        seat.place(sx, sy);
        seat.magic = world::MAGIC_MAX;
        let kit = self.home.strata.kit;
        seat.tool = kit.tool_tier();
        seat.pack_extra = kit.pack * kit::PACK_STEP;
        seat.from_yard = from_yard;
        if seat.footwear == 0 && id == self.caves.grip_by {
            seat.footwear = 1;
        } else if seat.footwear == 0 && id == self.caves.blades_by {
            seat.footwear = 2;
        }
        if let Some(hero) = self.players.get_mut(&id) {
            if from_yard {
                hero.x = (YARD_MOUTH.at.0 as f32 + 3.0) * TILE_UNITS;
                hero.y = YARD_MOUTH.at.1 as f32 * TILE_UNITS;
            } else {
                hero.x = (FLOOR_MOUTH.at.0 as f32) * TILE_UNITS;
                hero.y = (FLOOR_MOUTH.at.1 as f32 - 1.0) * TILE_UNITS;
            }
        }
        self.caves.clear_mouth(id);
    }

    fn arrival_for_next(&self) -> (i32, i32) {
        let seed = self.caves.seed.max(1);
        let (sx, sy) = spawn_cell(seed);
        let exit = exit_cell(seed);
        for (dx, dy) in [(0, 0), (2, 0), (0, 2), (2, 2), (-2, 0), (0, -2)] {
            let at = (sx + dx, sy + dy);
            let taken = self.caves.seats.values().any(|s| (i32::from(s.x), i32::from(s.y)) == at);
            if at != exit && !taken && self.caves.cell(at.0, at.1).is_some_and(|c| c.open()) {
                return at;
            }
        }
        (sx, sy)
    }

    pub(crate) fn stands_on_cave_mouth(&self, id: u32) -> bool {
        if self.caves.inside(id) {
            return false;
        }
        let Some(hero) = self.players.get(&id) else {
            return false;
        };
        if hero.hp == 0 || hero.stone {
            return false;
        }
        if self.caves.mouth_hold.get(&id).copied().unwrap_or(0) > 0 {
            return true;
        }
        let col = (hero.x / super::TILE_UNITS) as i32;
        let row = (hero.y / super::TILE_UNITS) as i32;
        if self.room().tile(col, row) != Tile::Stairs {
            return false;
        }
        let kind = self.room().kind;
        floor_mouth(kind, col, row).is_some()
            || (kind == RoomKind::Gate
                && col >= YARD_MOUTH.at.0
                && col < YARD_MOUTH.at.0 + YARD_MOUTH.at.2
                && row >= YARD_MOUTH.at.1
                && row < YARD_MOUTH.at.1 + YARD_MOUTH.at.3)
    }

    pub(super) fn offer_cave_mouth(&mut self) {
        let depth = self.dungeon.depth;
        let kind = self.room().kind;
        let ids: Vec<u32> = self.players.keys().copied().collect();
        let mut ready = Vec::new();
        for id in ids {
            let Some(hero) = self.players.get(&id) else { continue };
            if hero.hp == 0 || hero.stone || hero.absent || self.caves.inside(id) {
                self.caves.clear_mouth(id);
                continue;
            }
            let col = (hero.x / super::TILE_UNITS) as i32;
            let row = (hero.y / super::TILE_UNITS) as i32;
            let gate = if depth == 1 && self.room().tile(col, row) == super::Tile::Stairs {
                floor_mouth(kind, col, row)
            } else {
                None
            };
            let Some(gate) = gate else {
                self.caves.clear_mouth(id);
                continue;
            };
            if self.caves.mouth_tick(id) >= super::home::DESCEND_HOLD {
                ready.push((id, gate.room == super::RoomKind::Gate));
            }
        }
        for (id, from_yard) in ready {
            self.caves.clear_mouth(id);
            self.enter_one(id, from_yard);
        }
    }
    pub(super) fn cave_mouth_holds(
        &mut self,
        on_stairs: &BTreeMap<u32, Option<&str>>,
        gate: Option<&str>,
        from_yard: bool,
    ) {
        let standing: Vec<u32> = on_stairs
            .iter()
            .filter(|(_, g)| **g == gate)
            .map(|(id, _)| *id)
            .collect();
        let outside: Vec<u32> = self
            .players
            .iter()
            .filter(|(id, h)| h.hp > 0 && !h.stone && !self.caves.inside(**id))
            .map(|(id, _)| *id)
            .collect();
        for id in outside {
            if !standing.contains(&id) {
                self.caves.clear_mouth(id);
            }
        }
        let ready: Vec<u32> = standing
            .into_iter()
            .filter(|id| self.caves.mouth_tick(*id) >= super::home::DESCEND_HOLD)
            .collect();
        for id in ready {
            self.enter_one(id, from_yard);
        }
    }

    pub fn tick_caves(&mut self, inputs: &BTreeMap<u32, Input>) {
        self.tend_strike();
        if !self.caves.open() {
            return;
        }
        self.tick_layer(inputs);
        let below: Vec<u16> = self.caves.deep.iter().filter(|(_, f)| !f.seats.is_empty()).map(|(d, _)| *d).collect();
        for d in below {
            let Some(mut field) = self.caves.deep.remove(&d) else { continue };
            field.sunk = self.caves.sunk;
            field.mouth = self.caves.mouth;
            field.at_tile = self.caves.at_tile;
            field.world = self.caves.world;
            std::mem::swap(&mut self.caves, &mut field);
            self.tick_layer(inputs);
            std::mem::swap(&mut self.caves, &mut field);
            self.caves.sunk = self.caves.sunk.max(field.sunk);
            self.caves.carry_over(&mut field);
            self.caves.deep.insert(d, field);
        }
        let moves = std::mem::take(&mut self.caves.moves);
        let moved = !moves.is_empty();
        for (id, to) in moves {
            self.move_to_layer(id, to);
        }
        self.open_descents();
        self.tend_elevators();
        self.quiet_knockings();
        let sunk_more = self.caves.sunk > self.home.strata.sunk;
        if moved || sunk_more || self.tick % BANK_EVERY == 0 {
            self.bank_strata();
        }
    }

    fn tick_layer(&mut self, inputs: &BTreeMap<u32, Input>) {
        if self.caves.seats.is_empty() {
            return;
        }
        let tick = self.tick as u32;
        self.caves.drop_old_bursts(tick);
        let ids: Vec<u32> = self.caves.seats.keys().copied().collect();
        for id in ids {
            let Some(input) = inputs.get(&id).cloned().or_else(|| self.players.get(&id).map(|_| Input::default())) else {
                continue;
            };
            self.tick_one_cave(id, &input);
        }
        self.caves.step_fluids();
        self.tick_hazards();
        self.tick_charges();
        self.tick_knocking();
        self.tend_cage();
        self.run_lines();
    }

    fn tick_one_cave(&mut self, id: u32, input: &Input) {
        let Some(mut seat) = self.caves.seats.get(&id).copied() else {
            return;
        };
        let dash_was = self.caves.dash_down.insert(id, input.dash).unwrap_or(false);
        if self.caves.rides.contains_key(&id) {
            self.tend_ride(id, input.dash && !dash_was);
            return;
        }
        if self.caves.depth > 0 && input.dash && !dash_was && self.caves.knock.is_none() && self.head_here(id).is_some() && !self.on_handline(id) {
            self.start_ride(id);
            return;
        }
        if self.caves.knock.is_some() && input.dash && !dash_was && self.board_cart(id) {
            return;
        }
        if input.dash && !dash_was && self.board_line(id) {
            return;
        }
        if input.dash && !dash_was && self.ride_elevator(id) {
            return;
        }
        if input.dash && !dash_was && self.ride_lift(id) {
            return;
        }
        let tick = self.tick as u32;
        if let Some(k) = self.caves.knock.as_mut() {
            seat.magic = seat.magic.saturating_add(k.take_pay(id)).min(world::MAGIC_MAX);
        } else if self.tick > 0 && self.tick.is_multiple_of(8) && seat.magic < world::MAGIC_MAX {
            seat.magic = seat.magic.saturating_add(1);
        }
        let (dx, dy) = facing(input);
        let dash_edge = input.dash && !dash_was;
        let (crossed, old, started_roll) = self.caves.step_seat(&mut seat, input, dash_edge);
        if started_roll {
            self.sounds.push("roll");
        }
        if crossed {
            self.take_boots(id, &mut seat);
            if !seat.glide && (dx != 0 || dy != 0) {
                self.note_ice(&mut seat, old, dx, dy);
            }
        }
        if seat.coast > 0 {
            seat.skid_x = seat.x;
            seat.skid_y = seat.y;
            seat.skid_dx = seat.coast_dx;
            seat.skid_dy = seat.coast_dy;
            seat.skid_age = 0;
        } else if seat.skid_age < 255 {
            seat.skid_age = seat.skid_age.saturating_add(1);
        }
        let hero = self.players.get(&id).cloned();
        let mut pack = seat.pack();
        let (fx, fy) = if dx == 0 && dy == 0 { face_step(seat.face) } else { (dx, dy) };
        let (tx, ty) = aim_cell(seat.x as i32, seat.y as i32, input, fx, fy);
        let auto_aim = (input.aim_x != 0 || input.aim_y != 0) && input.cast == 0 && input.play == 0;
        if (input.fire || input.swing || auto_aim) && seat.dash == 0 && seat.rested(tick) {
            let before: u8 = pack.stone.iter().sum();
            if self.knock_strike(id, &seat, (tx, ty)) || self.knock_holds((tx, ty)) {
                seat.act(tick, self.swing_pace(SWING_EVERY));
                seat.face = face_of(tx - i32::from(seat.x), ty - i32::from(seat.y));
            } else if self.fire_at(&mut pack, &mut seat, id, tx, ty) {
                seat.act(tick, self.swing_pace(SWING_EVERY));
                seat.face = face_of(tx - i32::from(seat.x), ty - i32::from(seat.y));
            }
            if pack.stone.iter().sum::<u8>() > before {
                self.seat_notices.push((id, "+1 STONE".to_string()));
            }
        }
        if (input.cast != 0 || input.play != 0) && seat.rested(tick) {
            let element = hero.as_ref().map(|h| element_of(h, input.cast)).unwrap_or(0);
            let here = (i32::from(seat.x), i32::from(seat.y));
            if self.knock_bolt(id, &mut pack, here, (tx - here.0, ty - here.1)) {
                seat.act(tick, BLAST_EVERY);
                seat.face = face_of(tx - here.0, ty - here.1);
            } else if self.magic_at(&mut pack, &mut seat, id, tx, ty, element) {
                seat.act(tick, BLAST_EVERY);
                seat.face = face_of(tx - i32::from(seat.x), ty - i32::from(seat.y));
            }
        }
        seat.store_pack(&pack);
        if self.caves.seats.contains_key(&id) {
            self.caves.seats.insert(id, seat);
            if self.caves.depth > 0 {
                self.tend_charge(id, input.bomb, (tx, ty));
            }
            if self.caves.depth == 0 && self.at_bench(id) {
                self.work_bench(id, input);
            } else if self.caves.depth == 0 {
                // The surface works like the layers below for track: a held E
                // (for as long as a build hold) may take a finished line up,
                // and with a roll carried may start one from the cave's mouth
                // toward the heap and the works. Sinking and vein-marking run
                // every tick as before.
                self.sink_on_press(id, input);
                self.mark_veins_seen(id);
                if input.interact && self.caves.hold_tick(id) == BUILD_HOLD && !self.tear_line(id) {
                    self.start_line(id);
                }
                self.tend_laying(id, input);
            } else {
                self.prove_below(id);
                if !self.work_offer(id, input) {
                    self.work_below(id, input);
                }
                self.tend_laying(id, input);
                self.tend_cache(id);
            }
            self.tend_nuggets(id);
            self.climb_or_sink(id, input);
        }
        if self.caves.depth == 0 && (i32::from(seat.x), i32::from(seat.y)) == exit_cell(self.caves.seed) {
            self.leave_cave(id);
        }
    }

    fn climb_or_sink(&mut self, id: u32, input: &Input) {
        let Some(mut seat) = self.caves.seats.get(&id).copied() else { return };
        let at = (i32::from(seat.x), i32::from(seat.y));
        let ground = self.caves.ground();
        let depth = self.caves.depth;
        let tick = self.tick as u32;
        let fighting = self.caves.knock.is_some() && (input.fire || input.swing || input.cast != 0 || input.play != 0 || input.bomb || seat.swinging(tick).is_some());
        let still = !seat.stepping() && facing(input) == (0, 0) && !fighting;
        let on_down = at == ground.way_down();
        let on_up = depth > 0 && at == ground.way_up();
        if on_down && depth < strata::DEEPEST {
            let below = depth + 1;
            if below <= self.caves.sunk.max(1) {
                if input.interact {
                    self.caves.climb_hold.remove(&id);
                    if self.caves.hold_tick(id) == BUILD_HOLD {
                        self.upgrade_lift(id, below);
                    }
                    return;
                }
                let held = self.caves.build_hold.remove(&id).unwrap_or(0);
                if held > 0 && held < BUILD_HOLD && self.caves.knock.is_none() && !self.caves.laying.contains_key(&id) {
                    self.caves.climb_hold.remove(&id);
                    self.lift_hint(id, depth, true);
                    self.caves.moves.push((id, below));
                    return;
                }
                if still && self.caves.climb_tick(id) >= CLIMB_HOLD {
                    self.caves.climb_hold.remove(&id);
                    self.lift_hint(id, depth, true);
                    self.caves.moves.push((id, below));
                }
                return;
            }
            if !input.interact || !seat.rested(tick) {
                return;
            }
            let need = strata::tier_of(below);
            if seat.tool_tier() < need {
                seat.act(tick, SWING_EVERY);
                self.caves.seats.insert(id, seat);
                self.caves.burst(tick, at.0, at.1, BURST_CHIP);
                self.sounds.push("rock_land");
                let line = format!("THE ROCK BELOW RINGS: IT WANTS A TIER {need} PICK");
                if !self.seat_notices.iter().any(|(who, l)| *who == id && *l == line) {
                    self.seat_notices.push((id, line));
                }
                return;
            }
            seat.act(tick, SWING_EVERY);
            self.caves.seats.insert(id, seat);
            self.caves.sinking = self.caves.sinking.saturating_add(1);
            self.caves.burst(tick, at.0, at.1, BURST_CRUMBLE);
            self.sounds.push("hit");
            let swings = sink_swings(below);
            if self.caves.sinking < swings {
                return;
            }
            self.caves.sinking = 0;
            self.caves.sunk = self.caves.sunk.max(below);
            self.caves.burst(tick, at.0, at.1, BURST_BLAST);
            self.sounds.push("hit_blast");
            self.cues.push("cave-shaft-sunk".to_string());
            let band = strata::band_of(below);
            let line = format!("A SHAFT GOES DOWN TO LAYER {below}: {}", band.name().to_ascii_uppercase());
            let ids: Vec<u32> = self.players.keys().copied().collect();
            for pid in ids {
                self.seat_notices.push((pid, line.clone()));
            }
        } else if on_up {
            let free = self.caves.knock.is_none() && !self.caves.laying.contains_key(&id) && self.head_here(id).is_none() && self.vein_here(id).is_none();
            if free && input.interact && self.caves.build_hold.get(&id).copied().unwrap_or(0) == 1 {
                self.caves.climb_hold.remove(&id);
                self.caves.build_hold.remove(&id);
                self.lift_hint(id, depth, false);
                self.caves.moves.push((id, depth - 1));
                return;
            }
            if still && !input.interact && self.caves.climb_tick(id) >= CLIMB_HOLD {
                self.caves.climb_hold.remove(&id);
                self.lift_hint(id, depth, false);
                self.caves.moves.push((id, depth - 1));
            }
        } else {
            self.caves.climb_hold.remove(&id);
        }
    }

    fn ride_lift(&mut self, id: u32) -> bool {
        let Some(seat) = self.caves.seats.get(&id) else { return false };
        let at = (i32::from(seat.x), i32::from(seat.y));
        let ground = self.caves.ground();
        let depth = self.caves.depth;
        let down = if at == ground.way_down() && depth < strata::DEEPEST && depth < self.caves.sunk.max(1) {
            true
        } else if depth > 0 && at == ground.way_up() {
            false
        } else {
            return false;
        };
        let to = self.ride_to(depth, down);
        let step = if down { depth + 1 } else { depth - 1 };
        if to == step {
            return false;
        }
        let word = match to {
            0 => "THE LIFT TAKES YOU UP TO THE LIVING CAVE".to_string(),
            t if down => format!("THE LIFT TAKES YOU DOWN TO LAYER {t}"),
            t => format!("THE LIFT TAKES YOU UP TO LAYER {t}"),
        };
        self.seat_notices.push((id, word));
        self.sounds.push("door_open");
        self.caves.climb_hold.remove(&id);
        self.caves.moves.push((id, to));
        true
    }

    fn lift_hint(&mut self, id: u32, depth: u16, down: bool) {
        let to = self.ride_to(depth, down);
        let step = if down { depth + 1 } else { depth.saturating_sub(1) };
        if to != step && self.lift_told.insert(id) {
            let line = if to == 0 {
                "BY LADDER · DASH HERE TO RIDE THE LIFT UP TO THE LIVING CAVE".to_string()
            } else {
                format!("BY LADDER · DASH HERE TO RIDE THE LIFT TO LAYER {to}")
            };
            self.seat_notices.push((id, line));
        }
    }

    pub(crate) fn ride_to(&self, from: u16, down: bool) -> u16 {
        let (lifts, engine) = (&self.home.strata.lifts, self.home.strata.engine);
        let served = |d: u16| haulage::served(lifts, engine, d);
        let station = |d: u16| d == 0 || self.home.strata.heads.iter().any(|h| h.layer == d);
        let mut at = from;
        loop {
            let (next, lift) = if down { (at + 1, at + 1) } else { (at - 1, at) };
            if down && next > self.caves.sunk.max(1) {
                break;
            }
            let first = at == from;
            if !first && !served(lift) {
                break;
            }
            if first && !served(lift) {
                return next;
            }
            at = next;
            if station(at) || (!down && at == 0) {
                break;
            }
        }
        at
    }

    pub fn move_to_layer(&mut self, id: u32, to: u16) {
        let to = to.min(strata::DEEPEST);
        if to > self.caves.sunk.max(1) {
            return;
        }
        let Some(from) = self.caves.depth_of(id) else { return };
        if from == to {
            return;
        }
        let seat = if from == 0 {
            self.caves.seats.remove(&id)
        } else {
            self.caves.deep.get_mut(&from).and_then(|f| f.seats.remove(&id))
        };
        let Some(mut seat) = seat else { return };
        if from > 0 && self.caves.deep.get(&from).is_some_and(|f| f.seats.is_empty()) {
            if let Some(f) = self.caves.deep.get_mut(&from) {
                f.climb_hold.clear();
            }
        }
        let target = if to == 0 {
            &mut self.caves
        } else {
            {
                let kept = self.home.strata.dug.get(&to).cloned().unwrap_or_default();
                let made = self.caves.below(to, kept);
                self.caves.deep.entry(to).or_insert(made)
            }
        };
        let ground = target.ground();
        let ladder = if to > from { ground.landing() } else { ground.way_down() };
        let spot = target.step_off(ladder);
        seat.place(spot.0, spot.1);
        seat.cool = 0;
        seat.coast = 0;
        seat.dash = 0;
        seat.dash_cool = 0;
        seat.step_dx = 0;
        seat.step_dy = 0;
        seat.glide = false;
        seat.skid_age = 255;
        target.seats.insert(id, seat);
        target.climb_hold.remove(&id);
        self.cues.push(if to > from { "cave-descend" } else { "cave-ascend" }.to_string());
        let line = if to == 0 {
            "THE LIVING CAVE".to_string()
        } else {
            let st = strata::stratum(&self.caves.site(), to);
            format!("LAYER {to} · {} · {}", st.band.name().to_ascii_uppercase(), st.province.name().to_ascii_uppercase())
        };
        self.seat_notices.push((id, line));
        if to > from && to > 0 {
            let st = strata::stratum(&self.caves.site(), to);
            for word in self.hazard_words(&st) {
                self.seat_notices.push((id, word));
            }
        }
        let has_head = self.home.strata.heads.iter().any(|h| h.who == id) || self.home.strata.elsewhere.iter().any(|k| k.strata.heads.iter().any(|h| h.who == id));
        let knocking = self.caves.deep.get(&to).is_some_and(|f| f.knock.is_some());
        if to == 1 && from == 0 && !has_head && !knocking && self.caves.strata_told.insert(id) {
            self.seat_notices.push((id, "THE STRATA: FIND A VEIN · HOLD E UNDER IT FOR A MINE HEAD".into()));
            self.seat_notices.push((id, "ITS CARTS CARRY ORE UP · THE KINGDOM BUILDS WITH IT".into()));
        }
        self.honour_depth(id, to);
        if to >= 100 && to % 100 == 0 && !self.home.strata.codex.has(&format!("cache:{to}")) {
            self.seat_notices.push((id, "AN OLD DELVERS' CACHE LIES NEAR THE LANDING".into()));
        }
    }

    fn take_boots(&mut self, id: u32, seat: &mut Seat) {
        let seed = self.caves.seed;
        if seed == 0 {
            return;
        }
        let at = (i32::from(seat.x), i32::from(seat.y));
        let (grip, blades) = boot_pair(seed);
        if at == grip && self.caves.grip_by == 0 {
            self.caves.grip_by = id;
            seat.footwear = 1;
        } else if at == blades && self.caves.blades_by == 0 {
            self.caves.blades_by = id;
            seat.footwear = 2;
        }
    }

    fn note_ice(&mut self, seat: &mut Seat, old: (i16, i16), dx: i32, dy: i32) {
        let was = self.caves.cell(i32::from(old.0), i32::from(old.1)).is_some_and(|c| c.ice());
        let here = self.caves.cell(i32::from(seat.x), i32::from(seat.y));
        let now = here.is_some_and(|c| c.ice());
        let flags = here.map(|c| c.flags).unwrap_or(0);
        let boots = boots_of(seat.footwear);
        let slip = world::slippery(flags, boots);
        if now && was && slip {
            seat.slides = seat.slides.saturating_add(1);
        }
        if now && slip {
            let n = world::coast_cells(flags, boots);
            seat.coast = n.clamp(0, 8) as i8;
            seat.coast_dx = dx as i8;
            seat.coast_dy = dy as i8;
            seat.skid_x = seat.x;
            seat.skid_y = seat.y;
            seat.skid_dx = dx as i8;
            seat.skid_dy = dy as i8;
            seat.skid_age = 0;
        } else if now {
            seat.coast = 0;
        }
    }

    fn fire_at(&mut self, pack: &mut world::Pack, seat: &mut Seat, id: u32, x: i32, y: i32) -> bool {
        let Some(cell) = self.caves.cell(x, y) else {
            return false;
        };
        let tick = self.tick as u32;
        if cell.ice() && !cell.wall() {
            self.caves.burst(tick, x, y, BURST_CHIP);
            self.sounds.push("rock_land");
            return true;
        }
        if cell.thin() && !cell.wall() {
            self.caves.edit(x, y, |cave| cave.melt_ice(x, y));
            return true;
        }
        if !cell.wall() {
            return false;
        }
        if self.caves.depth > 0 {
            return self.dig_below(pack, seat, id, x, y);
        }
        let mut dig = world::Dig::Miss;
        self.caves.edit(x, y, |cave| dig = cave.shovel(pack, x, y));
        match dig {
            world::Dig::Miss => return false,
            world::Dig::Broke { .. } => self.caves.burst(tick, x, y, BURST_CRUMBLE),
            world::Dig::Swing(_) | world::Dig::Ring => self.caves.burst(tick, x, y, BURST_CHIP),
        }
        self.sounds.push("hit");
        true
    }

    fn dig_below(&mut self, pack: &mut world::Pack, seat: &mut Seat, id: u32, x: i32, y: i32) -> bool {
        let tick = self.tick as u32;
        let Some(st) = self.caves.stratum() else { return false };
        let Some(cell) = self.caves.cell(x, y) else { return false };
        if !cell.wall() {
            return false;
        }
        if cell.hard() && !cell.loose() {
            self.caves.burst(tick, x, y, BURST_CHIP);
            self.sounds.push("rock_land");
            return true;
        }
        let need = st.tier_at(x, y);
        let have = seat.tool_tier();
        if have < need {
            self.caves.burst(tick, x, y, BURST_CHIP);
            self.sounds.push("rock_land");
            let line = format!("THIS ROCK WANTS A TIER {need} PICK");
            if !self.seat_notices.iter().any(|(who, l)| *who == id && *l == line) {
                self.seat_notices.push((id, line));
            }
            return true;
        }
        let extra = have - need;
        let spent = cell.wall() && cell.rubble();
        let kept = pack.stone;
        let mut dig = world::Dig::Miss;
        self.caves.edit(x, y, |cave| {
            dig = cave.shovel(pack, x, y);
            for _ in 0..extra {
                if let world::Dig::Swing(_) = dig {
                    dig = cave.shovel(pack, x, y);
                }
            }
        });
        pack.stone = kept;
        match dig {
            world::Dig::Miss => return false,
            world::Dig::Swing(_) | world::Dig::Ring => self.caves.burst(tick, x, y, BURST_CHIP),
            world::Dig::Broke { kind, .. } => {
                self.caves.burst(tick, x, y, BURST_CRUMBLE);
                let good = st.palette.get(usize::from(kind)).copied().unwrap_or(st.palette[0]);
                let rich = st.deposit_at(x, y).map(|d| d.richness).unwrap_or(0);
                let n = if strata::is_ore(good) && rich >= 3 { 2 } else { 1 };
                if !spent {
                    self.credit(seat, id, good, n);
                }
                pack.others = seat.hauled();
                self.after_break(id, x, y, true);
            }
        }
        self.sounds.push("hit");
        true
    }

    fn credit(&mut self, seat: &mut Seat, id: u32, good: &'static str, n: u8) {
        let got = seat.stow(good, n);
        if got > 0 {
            self.honour_good(id, good);
            if strata::is_ore(good) {
                self.strike_score(id, u32::from(got));
            }
        }
        if !strata::is_ore(good) {
            return;
        }
        let name = good_name(good);
        if got == 0 {
            let line = "THE PACK IS FULL OF ORE".to_string();
            if !self.seat_notices.iter().any(|(who, l)| *who == id && *l == line) {
                self.seat_notices.push((id, line));
            }
            return;
        }
        if strata::Critical::from_id(good).is_some() {
            self.cues.push(format!("cave-critical:{good}"));
            self.sounds.push("level_up");
            self.seat_notices.push((id, format!("{name}! +{got}")));
        } else {
            self.seat_notices.push((id, format!("+{got} {name}")));
        }
    }

    fn magic_at(&mut self, pack: &mut world::Pack, seat: &mut Seat, id: u32, x: i32, y: i32, element: u8) -> bool {
        let Some(cell) = self.caves.cell(x, y) else {
            return false;
        };
        if element == 1 && (cell.ice() || cell.thin()) {
            self.caves.edit(x, y, |cave| cave.melt_ice(x, y));
            return true;
        }
        if element == 2 && cell.fluid == world::FLUID_WATER && cell.amount > 0 {
            let mut froze = false;
            self.caves.edit(x, y, |cave| froze = cave.frost_bridge(pack, x, y));
            return froze;
        }
        if (cell.wall() || cell.hard() || cell.rubble()) && self.blast_at(pack, seat, id, x, y) {
            self.sounds.push("hit");
            self.fx.push(super::fx::Fx::Shake(8));
            return true;
        }
        false
    }

    fn blast_at(&mut self, pack: &mut world::Pack, seat: &mut Seat, id: u32, x: i32, y: i32) -> bool {
        let mut cave = self.caves.view();
        let before: Vec<world::Cell> = cave.world.cells.clone();
        let kept = pack.stone;
        if !cave.blast(pack, x, y) {
            return false;
        }
        let below = self.caves.stratum();
        if below.is_some() {
            pack.stone = kept;
        }
        let tick = self.tick as u32;
        self.caves.burst(tick, x, y, BURST_BLAST);
        let w = world::MAP_W;
        let mut freed: Vec<&'static str> = Vec::new();
        for (i, cell) in cave.world.cells.iter().enumerate() {
            if cell.flags == before[i].flags {
                continue;
            }
            let cx = (i as i32) % w;
            let cy = (i as i32) / w;
            if let Some(st) = &below {
                let rim = cx < 2 || cy < 2 || cx >= world::MAP_W - 2 || cy >= world::MAP_H - 2;
                let broke = before[i].wall() && !cell.wall();
                if rim || (broke && st.tier_at(cx, cy) > seat.tool_tier() + 1) {
                    continue;
                }
                if broke {
                    let good = st.palette.get(usize::from(before[i].stone)).copied().unwrap_or(st.palette[0]);
                    freed.push(good);
                }
            }
            self.caves.record(cx, cy, cell);
            if before[i].wall() && !cell.wall() {
                let late = if (cx, cy) == (x, y) { 0 } else { 2 };
                self.caves.burst(tick + late, cx, cy, BURST_CRUMBLE);
            }
        }
        freed.sort_by_key(|g| !strata::is_ore(g));
        for good in freed {
            self.credit(seat, id, good, 1);
        }
        pack.others = seat.hauled();
        true
    }

    fn keep_cave_seed(&mut self) {
        if self.home.cave_seed == 0 {
            let today = if self.caves.seed != 0 {
                self.caves.seed
            } else {
                let seed = self.seed as u32;
                if seed == 0 { world::DEMO_SEED } else { seed }
            };
            self.home.cave_seed = u64::from(today);
        }
        let home_seed = self.home.cave_seed as u32;
        self.caves.seed = if self.home.strata.site_seed != 0 { self.home.strata.site_seed } else { home_seed };
        self.caves.mouth = self.home.strata.mouth;
        self.caves.world = if self.caves.mouth.is_some() { home_site(home_seed).world_seed } else { 0 };
        self.caves.at_tile = None;
        if let Some((world, tx, ty)) = self.home.strata.site.filter(|_| self.caves.mouth.is_some()) {
            self.caves.world = world;
            self.caves.at_tile = Some((tx, ty));
        }
        self.caves.sunk = self.caves.sunk.max(self.home.strata.sunk);
    }

    fn unload_haul(&mut self, id: u32, seat: &Seat) {
        if seat.hauled() == 0 {
            return;
        }
        let mut ore = 0u32;
        for (i, n) in seat.haul.iter().enumerate() {
            // The haul has more slots than there are goods (a seat read back
            // from a save may count in any of them): a slot past the goods
            // is nothing to unload.
            let (Some(&good), true) = (strata::GOODS.get(i), *n != 0) else { continue };
            let to = if strata::is_critical(good) { &mut self.home.strata.vault } else { &mut self.home.strata.pithead };
            let slot = to.entry(good.to_string()).or_default();
            *slot = (*slot + u32::from(*n)).min(delving::PITHEAD_MOST);
            if strata::is_ore(good) {
                ore += u32::from(*n);
            }
        }
        self.home.strata.rev += 1;
        if ore > 0 {
            self.seat_notices.push((id, format!("{ore} ORE TO THE PITHEAD")));
        }
        self.drain_pithead();
    }

    pub(crate) fn drain_pithead(&mut self) {
        if self.home.strata.pithead.is_empty() {
            return;
        }
        let waiting: Vec<(String, u32)> = self.home.strata.pithead.iter().map(|(g, n)| (g.clone(), *n)).collect();
        let mut moved = false;
        for (good, n) in waiting {
            let took = if super::geology::is_rough(&good) {
                self.stock_rough(&good, n)
            } else {
                self.home.industry.receive(crate::kingdom::catalog(), &good, n)
            };
            if took > 0 {
                moved = true;
                let left = n - took.min(n);
                if left == 0 {
                    self.home.strata.pithead.remove(&good);
                } else {
                    self.home.strata.pithead.insert(good, left);
                }
            }
        }
        if moved {
            self.home.strata.rev += 1;
        }
    }

    pub(crate) fn bank_strata(&mut self) {
        let mut next = self.home.strata.clone();
        next.sunk = next.sunk.max(self.caves.sunk);
        next.rev = self.home.strata.rev;
        for (d, f) in &self.caves.deep {
            if !f.seats.is_empty() {
                next.deepest = next.deepest.max(*d);
            }
            if !f.changes.is_empty() && *d <= next.sunk.max(1) {
                next.dug.insert(*d, f.changes.clone());
            }
        }
        while next.dug.len() > delving::LAYERS_KEPT {
            let first = *next.dug.keys().next().unwrap();
            next.dug.remove(&first);
        }
        if next.valid() {
            self.home.strata.take(next);
        }
    }

    fn mark_veins_seen(&mut self, id: u32) {
        let Some(seat) = self.caves.seats.get(&id).copied() else { return };
        let at = (i32::from(seat.x), i32::from(seat.y));
        let laid = mines::bodies(self.caves.seed);
        let mut extra = Vec::new();
        for body in &laid.bodies {
            for &cell in &body.cells {
                if mines::chebyshev(at, cell) > mines::SIGHT {
                    continue;
                }
                if self.caves.proven.binary_search(&cell).is_ok() {
                    continue;
                }
                if self.caves.cell(cell.0, cell.1).is_none() {
                    continue;
                }
                extra.push(cell);
            }
        }
        for cell in extra {
            if let Err(at) = self.caves.proven.binary_search(&cell) {
                self.caves.proven.insert(at, cell);
            }
        }
    }

    fn prove_below(&mut self, id: u32) {
        let Some(seat) = self.caves.seats.get(&id).copied() else { return };
        let Some(st) = self.caves.stratum() else { return };
        let at = (i32::from(seat.x), i32::from(seat.y));
        let sight = self.sight_below();
        let mut extra = Vec::new();
        for body in &st.deposits {
            if mines::chebyshev(at, body.head) > sight + 6 {
                continue;
            }
            for &cell in &body.cells {
                if mines::chebyshev(at, cell) <= sight && self.caves.proven.binary_search(&cell).is_err() {
                    extra.push(cell);
                }
            }
        }
        for cell in extra {
            if let Err(i) = self.caves.proven.binary_search(&cell) {
                self.caves.proven.insert(i, cell);
            }
        }
    }

    fn work_below(&mut self, id: u32, input: &Input) {
        let was = self.caves.interact_down.get(&id).copied().unwrap_or(false);
        self.caves.interact_down.insert(id, input.interact);
        if self.tend_gauge(id, input.interact && !was) {
            return;
        }
        let Some(seat) = self.caves.seats.get(&id).copied() else { return };
        let Some(st) = self.caves.stratum() else { return };
        let at = (i32::from(seat.x), i32::from(seat.y));
        if at == st.downcast {
            return;
        }
        if input.interact {
            if self.caves.hold_tick(id) == BUILD_HOLD {
                self.build_below(id);
            }
            return;
        }
        let held = self.caves.build_hold.remove(&id).unwrap_or(0);
        let read = self.caves.read_press.remove(&id);
        if was && held < BUILD_HOLD && !read {
            self.tap_below(id);
        }
    }

    pub(crate) fn head_here(&self, id: u32) -> Option<usize> {
        let seat = self.caves.seats.get(&id)?;
        let at = (i32::from(seat.x), i32::from(seat.y));
        let depth = self.caves.depth;
        self.home
            .strata
            .heads
            .iter()
            .position(|h| h.layer == depth && mines::chebyshev(at, (i32::from(h.front.0), i32::from(h.front.1))) <= 1)
    }

    fn tap_below(&mut self, id: u32) {
        let Some(mut seat) = self.caves.seats.get(&id).copied() else { return };
        let Some(k) = self.head_here(id) else {
            if self.vein_here(id).is_some() {
                self.seat_notices.push((id, "HOLD E TO TIMBER A MINE HEAD HERE".to_string()));
            }
            return;
        };
        let Some(good) = strata::GOODS.iter().copied().find(|g| *g == self.home.strata.heads[k].good) else { return };
        let pile = self.home.strata.heads[k].pile;
        if pile == 0 {
            let line = if self.home.strata.heads[k].worked_out() { "THIS BODY IS WORKED OUT" } else { "THE PILE IS EMPTY: THE HEAD IS CUTTING" };
            self.seat_notices.push((id, line.to_string()));
            return;
        }
        let got = seat.stow(good, pile.min(u16::from(u8::MAX)) as u8);
        self.home.strata.heads[k].pile -= u16::from(got);
        self.home.strata.rev += 1;
        self.caves.seats.insert(id, seat);
        if got > 0 {
            self.seat_notices.push((id, format!("+{got} {} FROM THE HEAD", good_name(good))));
            self.sounds.push("spoil_pickup");
        } else {
            self.seat_notices.push((id, "THE PACK IS FULL OF ORE".to_string()));
        }
    }

    fn vein_here(&self, id: u32) -> Option<(strata::Deposit, (i32, i32))> {
        let seat = self.caves.seats.get(&id)?;
        let st = self.caves.stratum()?;
        let face = (i32::from(seat.x), i32::from(seat.y) - 1);
        let depth = self.caves.depth;
        let body = st
            .deposits
            .iter()
            .find(|b| b.cells.contains(&face) && !self.home.strata.heads.iter().any(|h| h.layer == depth && h.body == b.index))?;
        if !strata::is_ore(st.palette[usize::from(body.ore)]) || !self.caves.cell(face.0, face.1).is_some_and(|c| c.wall()) {
            return None;
        }
        Some((body.clone(), face))
    }

    pub(crate) fn pay_below(&mut self, id: u32, what: &str, cost: &crate::kingdom::Stock) -> bool {
        if self.home.industry.is_empty() {
            self.seat_notices.push((id, format!("FOUND THE KINGDOM: ITS STORES BUILD {what}")));
            return false;
        }
        if self.home.industry.spend(crate::kingdom::catalog(), cost).is_err() {
            let wants: Vec<String> = cost.iter().map(|(r, n)| format!("{n} {}", good_name(r))).collect();
            self.seat_notices.push((id, format!("{what} WANTS {}", wants.join(", "))));
            return false;
        }
        true
    }

    fn build_below(&mut self, id: u32) {
        if let Some(k) = self.head_here(id) {
            if self.caves.laying.contains_key(&id) {
                return;
            }
            let broken = self.track_broken(&self.home.strata.heads[k].clone()).is_some();
            if self.home.strata.heads[k].track.is_empty() || broken {
                self.start_track(id, k);
            } else if self.home.strata.heads[k].carts < haulage::CARTS_MOST {
                if self.pay_below(id, "A CART", &cart_cost()) {
                    self.home.strata.heads[k].carts += 1;
                    self.home.strata.rev += 1;
                    self.sounds.push("door_open");
                    let n = self.home.strata.heads[k].carts;
                    self.seat_notices.push((id, format!("A CART ON THE TRACK: {n} OF {}", haulage::CARTS_MOST)));
                    self.honour("cart", "THE FIRST CART ON THE RAILS".into(), id);
                }
            } else {
                self.seat_notices.push((id, "THIS HEAD RUNS ALL THE CARTS IT CAN".to_string()));
            }
            return;
        }
        let Some((body, face)) = self.vein_here(id) else {
            self.build_against(id);
            return;
        };
        let Some(seat) = self.caves.seats.get(&id).copied() else { return };
        let Some(st) = self.caves.stratum() else { return };
        let at = (i32::from(seat.x), i32::from(seat.y));
        let depth = self.caves.depth;
        let good = st.palette[usize::from(body.ore)];
        let need = prove_at(body.cells.len());
        let seen = body.cells.iter().filter(|c| self.caves.proven.binary_search(c).is_ok()).count() as u8;
        if seen < need {
            self.seat_notices.push((id, format!("PROVE THE VEIN FIRST: {seen} OF {need} SEEN")));
            return;
        }
        if self.home.strata.heads.len() >= delving::HEADS_MOST {
            self.seat_notices.push((id, "THE CAVE HAS ALL THE HEADS IT CAN KEEP".to_string()));
            return;
        }
        let cost = crate::kingdom::catalog().plans.get("mine").map(|p| p.cost.clone()).unwrap_or_default();
        if !self.pay_below(id, "A MINE HEAD", &cost) {
            return;
        }
        let left = body.cells.len() as u32 * u32::from(body.richness) * delving::ORE_PER_CELL;
        self.home.strata.heads.push(delving::Head {
            layer: depth,
            body: body.index,
            face: (face.0 as i16, face.1 as i16),
            front: (at.0 as i16, at.1 as i16),
            good: good.to_string(),
            richness: body.richness,
            pile: 0,
            left,
            who: id,
            built: self.tick,
            carts: 0,
            track: Vec::new(),
            credit: 0,
            held: String::new(),
            water: 0,
            assay: 0,
        });
        let built = self.home.strata.heads.len() - 1;
        self.raise_gauge(id, built);
        self.honour("head", "THE FIRST MINE HEAD BELOW".into(), id);
        self.home.strata.rev += 1;
        self.cues.push("cave-head-built".to_string());
        self.sounds.push("door_open");
        let line = format!("A MINE HEAD ON {} · LAYER {depth}", good_name(good));
        let ids: Vec<u32> = self.players.keys().copied().collect();
        for pid in ids {
            self.seat_notices.push((pid, line.clone()));
        }
    }

    /// A head's track is no longer laid in one paid sweep. Tapping E at the
    /// face while a roll of track is carried starts a line by hand (the
    /// cave's own laying system); walking with E held lays it a cell at a
    /// time, and letting go hands the finished line to the head as its
    /// track, which its carts then run. Holding E with the line already
    /// whole buys the next cart.
    fn lay_track(&mut self, id: u32, k: usize) {
        if self.start_line(id) {
            return;
        }
        if self.home.strata.track > 0 {
            // A line is wanted but the tap did not start one (standing on
            // existing track, or the cave keeps all its lines): say so.
            return;
        }
        self.seat_notices.push((id, "A TRACK WANTS A ROLL LAID BY HAND: MAKE ONE AT THE BENCH".to_string()));
    }

    fn start_track(&mut self, id: u32, k: usize) {
        self.lay_track(id, k);
    }

    fn upgrade_lift(&mut self, id: u32, below: u16) {
        if below == 1 {
            self.upgrade_engine(id);
            return;
        }
        let tier = self.home.strata.lifts.get(&below).copied().unwrap_or(0);
        if usize::from(tier) + 1 >= haulage::LIFTS.len() {
            self.seat_notices.push((id, format!("THIS SHAFT HAS A {}", haulage::lift_name(tier).to_ascii_uppercase())));
            return;
        }
        let next = tier + 1;
        let name = haulage::lift_name(next).to_ascii_uppercase();
        if !self.pay_below(id, &format!("A {name}"), &lift_cost(next)) {
            return;
        }
        self.home.strata.lifts.insert(below, next);
        self.home.strata.rev += 1;
        self.sounds.push("door_open");
        self.cues.push("cave-lift-built".to_string());
        self.seat_notices.push((id, format!("A {name} OVER THE SHAFT: {} A SHIFT", haulage::lift_pace(next))));
    }

    fn stoke_pumps(&mut self) {
        if self.home.industry.is_empty() {
            let warm = self.home.strata.cold.is_empty() && self.home.strata.elsewhere.iter().all(|k| k.strata.cold.is_empty());
            if !warm {
                self.home.strata.cold.clear();
                for k in &mut self.home.strata.elsewhere {
                    k.strata.cold.clear();
                }
                self.home.strata.rev += 1;
            }
            return;
        }
        let due = (self.home.strata.book.shift + 1).is_multiple_of(PUMP_EVERY);
        let mut told = Vec::new();
        let mut changed = false;
        let catalog = crate::kingdom::catalog();
        let industry = &mut self.home.industry;
        let mut stoke = |strata: &mut delving::Delving, cave: usize| {
            let layers: Vec<u16> = strata.pumps.keys().copied().filter(|d| due || strata.cold.contains(d)).collect();
            for d in layers {
                let fuel = crate::kingdom::Stock::from([("charcoal".to_string(), 1)]);
                let lit = industry.spend(catalog, &fuel).is_ok();
                let was_cold = strata.cold.contains(&d);
                if lit && was_cold {
                    strata.cold.remove(&d);
                    changed = true;
                } else if !lit && !was_cold {
                    strata.cold.insert(d);
                    changed = true;
                    told.push((cave, d));
                }
            }
        };
        stoke(&mut self.home.strata, 0);
        for (i, k) in self.home.strata.elsewhere.iter_mut().enumerate() {
            stoke(&mut k.strata, i + 1);
        }
        if changed {
            self.home.strata.rev += 1;
        }
        for (cave, d) in told {
            let line = if cave == 0 {
                format!("THE PUMP ON LAYER {d} IS COLD: THE KINGDOM HAS NO CHARCOAL")
            } else {
                format!("A PUMP IN ANOTHER CAVE IS COLD (LAYER {d}): THE KINGDOM HAS NO CHARCOAL")
            };
            let ids: Vec<u32> = self.players.keys().copied().collect();
            for pid in ids {
                self.seat_notices.push((pid, line.clone()));
            }
        }
    }

    fn upgrade_engine(&mut self, id: u32) {
        let tier = self.home.strata.engine;
        if usize::from(tier) + 1 >= haulage::LIFTS.len() {
            self.seat_notices.push((id, "THE CAVE'S WINDING ENGINE IS A LEY LIFT: IT SERVES EVERY SHAFT".into()));
            return;
        }
        let next = tier + 1;
        let name = haulage::lift_name(next).to_ascii_uppercase();
        let cost: crate::kingdom::Stock = lift_cost(next).into_iter().map(|(g, n)| (g, n * 2)).collect();
        if !self.pay_below(id, &format!("A WINDING ENGINE ({name})"), &cost) {
            return;
        }
        self.home.strata.engine = next;
        self.home.strata.rev += 1;
        self.sounds.push("level_up");
        self.cues.push("cave-lift-built".to_string());
        let reach = haulage::ENGINE_REACH[usize::from(next)];
        let words = if reach == u16::MAX {
            format!("THE WINDING ENGINE IS A {name}: DASH AT ANY SHAFT TO RIDE, ORE {} A SHIFT", haulage::lift_pace(next - 1))
        } else {
            format!("THE WINDING ENGINE IS A {name}: RIDE SHAFTS TO LAYER {reach}, ORE {} A SHIFT", haulage::lift_pace(next - 1))
        };
        self.seat_notices.push((id, words));
    }

    fn track_broken(&self, head: &delving::Head) -> Option<(i16, i16)> {
        let kept;
        let field = match (head.layer == self.caves.depth, self.caves.deep.get(&head.layer)) {
            (true, _) => &self.caves,
            (false, Some(f)) => f,
            (false, None) => {
                kept = self.caves.below(head.layer, self.home.strata.dug.get(&head.layer).cloned().unwrap_or_default());
                &kept
            }
        };
        head.track
            .iter()
            .copied()
            .find(|&(x, y)| !field.cell(i32::from(x), i32::from(y)).is_some_and(|c| c.open() && c.fluid == world::FLUID_NONE))
    }

    pub(crate) fn cut_heads(&mut self) {
        if self.caves.seed == 0 {
            self.keep_cave_seed();
        }
        self.stoke_pumps();
        let mut up: BTreeMap<String, u32> = BTreeMap::new();
        let mut add = |m: BTreeMap<String, u32>| {
            for (g, n) in m {
                *up.entry(g).or_default() += n;
            }
        };
        if !(self.home.strata.heads.is_empty() && self.home.strata.landings.is_empty()) {
            let broken: Vec<Option<(i16, i16)>> =
                self.home.strata.heads.iter().map(|h| if h.track.is_empty() { None } else { self.track_broken(h) }).collect();
            add(work_shift(&mut self.home.strata, &broken));
        }
        let mut found: Vec<(String, u32)> = Vec::new();
        for kept in &mut self.home.strata.elsewhere {
            if !(kept.strata.heads.is_empty() && kept.strata.landings.is_empty()) {
                let none = vec![None; kept.strata.heads.len()];
                add(work_shift(&mut kept.strata, &none));
                found.extend(std::mem::take(&mut kept.strata.vault));
            }
        }
        if self.home.strata.elsewhere.iter().any(|k| k.strata.rev > 0) {
            let moved: u64 = self.home.strata.elsewhere.iter_mut().map(|k| std::mem::take(&mut k.strata.rev)).sum();
            self.home.strata.rev += moved.min(1);
        }
        for (g, n) in found {
            let v = self.home.strata.vault.entry(g).or_default();
            *v = (*v + n).min(delving::PITHEAD_MOST);
        }
        self.honour_hauls();
        let any_heads = !self.home.strata.heads.is_empty() || self.home.strata.elsewhere.iter().any(|k| !k.strata.heads.is_empty());
        if any_heads {
            self.tend_contract(&up);
        }
    }

    fn sink_on_press(&mut self, id: u32, input: &Input) {
        let was = self.caves.interact_down.get(&id).copied().unwrap_or(false);
        self.caves.interact_down.insert(id, input.interact);
        if !input.interact || was {
            return;
        }
        if self.home.strata.mouth.is_some() {
            return;
        }
        let Some(seat) = self.caves.seats.get(&id).copied() else { return };
        let at = (i32::from(seat.x), i32::from(seat.y));
        let seed = self.caves.seed;
        let laid = mines::bodies(seed);
        let Some(body) = laid.bodies.iter().find(|b| mines::beside(at, b.head) && !self.home.mines.contains_key(&b.index)) else {
            return;
        };
        if mines::proven(&self.caves, body) < mines::PROVE_AT {
            return;
        }
        let claim_id = format!("cave-{seed}-{}", body.index);
        let stone = mines::stone_name(body.region);
        let seam = crate::rules::geology::seam_at(mines::pack_of(body.region), u32::from(body.depth));
        Run::found_in(&mut self.home.industry, self.seed);
        self.home.industry.discover(
            crate::kingdom::catalog(),
            claim_id.clone(),
            crate::kingdom::Claim {
                resource: stone.to_ascii_lowercase(),
                name: format!("{stone} node {}", body.depth),
                source: "the caves".into(),
                secured: false,
                rate: seam.rate(),
                yields: seam.yields(),
                surface: true,
            },
        );
        self.home.industry.secure(&claim_id);
        let site = mines::SURFACE_SITE[usize::from(body.index)];
        match self.raise_quarry(site, &claim_id) {
            Ok(()) => {
                self.home.mines.insert(
                    body.index,
                    mines::SunkMine {
                        region: body.region,
                        head_x: body.head.0,
                        head_y: body.head.1,
                        who: id,
                        tick: self.tick,
                        claim: claim_id,
                    },
                );
                let line = format!("A MINE IS SUNK: {} NODE {}", stone.to_ascii_uppercase(), body.depth);
                let ids: Vec<u32> = self.players.keys().copied().collect();
                for pid in ids {
                    self.seat_notices.push((pid, line.clone()));
                }
            }
            Err(why) => {
                let wait = format!("THE QUARRY WAITS: {why}");
                let ids: Vec<u32> = self.players.keys().copied().collect();
                for pid in ids {
                    self.seat_notices.push((pid, wait.clone()));
                }
            }
        }
    }

    fn raise_quarry(&mut self, site: (i32, i32), claim: &str) -> Result<(), String> {
        use crate::kingdom::{Command, catalog};
        let k = &mut self.home.industry;
        let before: std::collections::BTreeSet<u32> = k.buildings.keys().copied().collect();
        k.apply(catalog(), Command::Build { plan: "claim-quarry".into(), tile: (site.0 as i16, site.1 as i16) })?;
        let id = k
            .buildings
            .keys()
            .copied()
            .find(|id| !before.contains(id))
            .ok_or_else(|| "the quarry was not raised".to_string())?;
        if let Err(why) = k
            .apply(catalog(), Command::Link { building: id, claim: claim.into() })
            .and_then(|_| k.apply(catalog(), Command::Connect(id)))
        {
            k.buildings.remove(&id);
            return Err(why);
        }
        Ok(())
    }

    fn leave_cave(&mut self, id: u32) {
        let Some(seat) = self.caves.seats.remove(&id) else {
            return;
        };
        self.bank_strata();
        for (i, name) in STONE_NAME.iter().enumerate() {
            let n = u32::from(seat.stone[i]);
            if n > 0 {
                let _ = self.home.stockyard.stack(name, n);
            }
        }
        self.unload_haul(id, &seat);
        if seat.from_yard {
            self.raise_home_world();
            if let Some(gate) = super::world::room_of(&self.dungeon, RoomKind::Gate) {
                let at = ((YARD_MOUTH.at.0 + 3) as f32, YARD_MOUTH.at.1 as f32);
                self.arrive(gate, at);
            }
        } else if let Some(hero) = self.players.get_mut(&id) {
            hero.x = f32::from(seat.back_x) / 16.0;
            hero.y = f32::from(seat.back_y) / 16.0;
            self.caves.mouth_stand.remove(&id);
            self.caves.mouth_left.insert(id);
        }
        self.cues.push("cave-leave".to_string());
    }
}

pub(crate) fn work_shift(strata: &mut delving::Delving, broken: &[Option<(i16, i16)>]) -> BTreeMap<String, u32> {
    let pumps: BTreeMap<u16, u8> = strata.pumps.iter().filter(|(d, _)| !strata.cold.contains(d)).map(|(d, t)| (*d, *t)).collect();
    let before_heads = strata.heads.clone();
    let before_landings = strata.landings.clone();
    for h in &mut strata.heads {
        let flood = strata::hazards_of(h.layer).contains(&strata::Hazard::Flood);
        if flood || h.water > 0 {
            h.water = if flood { hazards::flood_step(h.water, pumps.contains_key(&h.layer)) } else { 0 };
        }
        if h.water >= hazards::DROWNED || h.worked_out() || h.pile >= delving::PILE_MOST {
            continue;
        }
        let rate = strata::band_of(h.layer).rate();
        let cut = h.cut(rate).min(h.left).min(u32::from(delving::PILE_MOST - h.pile));
        h.pile += cut as u16;
        h.left -= cut;
    }
    let nodes: Vec<haulage::Node> = strata
        .heads
        .iter()
        .enumerate()
        .map(|(k, h)| haulage::Node {
            layer: h.layer,
            good: h.good.clone(),
            pile: u32::from(h.pile),
            carts: h.carts,
            track: h.track.len(),
            broken: broken.get(k).copied().flatten(),
            credit: h.credit,
        })
        .collect();
    let deepest = strata.landings.keys().chain(strata.heads.iter().map(|h| &h.layer)).copied().max().unwrap_or(0);
    let working = haulage::working_lifts(&strata.lifts, strata.engine, deepest);
    let shift = haulage::shift(&nodes, &strata.landings, &working);
    for (k, h) in strata.heads.iter_mut().enumerate() {
        h.pile -= shift.taken[k] as u16;
        h.credit = shift.credit[k];
        h.held = match shift.held[k] {
            _ if h.water >= hazards::DROWNED => "FLOODED: PUMP THE LANDING".to_string(),
            haulage::Held::Flowing | haulage::Held::Idle => String::new(),
            other => other.words(),
        };
    }
    strata.landings = shift.landings;
    let mut up: BTreeMap<String, u32> = BTreeMap::new();
    for (good, n) in shift.raised {
        let to = if strata::is_critical(&good) {
            &mut strata.vault
        } else if strata::is_ore(&good) {
            &mut strata.heap
        } else {
            &mut strata.pithead
        };
        let slot = to.entry(good.clone()).or_default();
        *slot = (*slot + n).min(delving::PITHEAD_MOST);
        *strata.raised.entry(good.clone()).or_default() += u64::from(n);
        *up.entry(good).or_default() += n;
    }
    if strata.heads != before_heads || strata.landings != before_landings || !up.is_empty() {
        strata.rev += 1;
    }
    up
}

fn face_step(face: u8) -> (i32, i32) {
    match face {
        1 => (-1, 0),
        2 => (1, 0),
        3 => (0, -1),
        _ => (0, 1),
    }
}

fn facing(input: &Input) -> (i32, i32) {
    let dx = if input.move_x > 0 {
        1
    } else if input.move_x < 0 {
        -1
    } else {
        0
    };
    let dy = if input.move_y > 0 {
        1
    } else if input.move_y < 0 {
        -1
    } else {
        0
    };
    (dx, dy)
}

fn face_of(dx: i32, dy: i32) -> u8 {
    if dx < 0 {
        1
    } else if dx > 0 {
        2
    } else if dy < 0 {
        3
    } else {
        0
    }
}

fn aim_cell(x: i32, y: i32, input: &Input, dx: i32, dy: i32) -> (i32, i32) {
    let aimed = input.aim_x != 0 || input.aim_y != 0;
    let ax = if aimed { i32::from(input.aim_x) } else { dx };
    let ay = if aimed { i32::from(input.aim_y) } else { dy };
    if ax == 0 && ay == 0 {
        return (x, y + 1);
    }
    let (sx, sy) = if ax.abs() >= ay.abs() {
        (ax.signum(), 0)
    } else {
        (0, ay.signum())
    };
    (x + sx, y + sy)
}

fn element_of(hero: &Hero, cast: u8) -> u8 {
    let slot = usize::from(cast.saturating_sub(1));
    let Some(name) = hero.spells.get(slot).and_then(|s| s.as_deref()) else {
        return 0;
    };
    let n = name.to_ascii_lowercase();
    if n.contains("fire") || n.contains("flame") || n.contains("burn") || n.contains("ember") {
        return 1;
    }
    if n.contains("frost") || n.contains("ice") || n.contains("chill") || n.contains("cold") {
        return 2;
    }
    0
}

pub fn yard_mouth(kind: RoomKind, col: i32, row: i32) -> Option<&'static Entrance> {
    let (x, y, w, h) = YARD_MOUTH.at;
    (kind == RoomKind::Gate && col >= x && col < x + w && row >= y && row < y + h).then_some(&YARD_MOUTH)
}

pub fn floor_mouth(kind: RoomKind, col: i32, row: i32) -> Option<&'static Entrance> {
    let (x, y, w, h) = FLOOR_MOUTH.at;
    (kind == RoomKind::Start && col >= x && col < x + w && row >= y && row < y + h).then_some(&FLOOR_MOUTH)
}

#[cfg(test)]
#[path = "../../tests/rules/caves__tests.rs"]
mod tests;

#[cfg(test)]
mod proven_set {
    use super::*;

    #[test]
    fn proving_writes_the_set_and_spends_nothing_from_the_change_log() {
        let mut run = crate::rules::Run::new(11, 1, Some("Ash"));
        run.enter_one(1, false);
        let body = mines::bodies(run.caves.seed).bodies[0].clone();
        let (x, y) = body.cells[0];
        let seat = run.caves.seats.get_mut(&1).unwrap();
        seat.place(x, y);
        let flags = run.caves.cell(x, y).unwrap().flags;
        let changes = run.caves.changes.clone();
        run.mark_veins_seen(1);
        assert_eq!(run.caves.cell(x, y).unwrap().flags, flags);
        assert_eq!(run.caves.changes, changes);
        assert!(run.caves.proven.binary_search(&(x, y)).is_ok());
        let back: Field = serde_json::from_value(serde_json::to_value(&run.caves).unwrap()).unwrap();
        assert_eq!(back.proven, run.caves.proven);
    }
}

#[cfg(test)]
#[path = "../../tests/rules/caves_mines__tests.rs"]
mod mines_tests;

#[cfg(test)]
#[path = "../../tests/rules/caves_mt1__tests.rs"]
mod mt1_tests;

#[cfg(test)]
#[path = "../../tests/rules/caves_mt3__tests.rs"]
mod mt3_tests;

#[cfg(test)]
#[path = "../../tests/rules/caves_descent__tests.rs"]
mod descent_tests;

#[cfg(test)]
#[path = "../../tests/rules/caves_yields__tests.rs"]
mod yields_tests;

#[cfg(test)]
#[path = "../../tests/rules/caves_kit__tests.rs"]
mod kit_tests;

#[cfg(test)]
#[path = "../../tests/rules/caves_hazards__tests.rs"]
mod hazards_tests;

#[cfg(test)]
#[path = "../../tests/rules/caves_charges__tests.rs"]
mod charges_tests;

#[cfg(test)]
#[path = "../../tests/rules/caves_knocking__tests.rs"]
mod knocking_tests;

#[cfg(test)]
#[path = "../../tests/rules/caves_sites__tests.rs"]
mod sites_tests;

#[cfg(test)]
#[path = "../../tests/rules/caves_codex__tests.rs"]
mod codex_tests;
