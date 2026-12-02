//! The knocking: a fight below, called from the delvers' bench.
//!
//! On the deepest layer the shafts reach, the party holds a small chamber
//! by the landing. The rest of the layer is the dark: rock no pick breaks,
//! and out of it, at its mouths, the knockers come. Every few knocked down
//! earn a piece of the dark to break open. Three are offered; the one
//! taken is laid where its knight faces, and what it opens is dug into the
//! layer for good.
//!
//! The pieces are the fight's shape. A hall is room to dodge and two more
//! mouths; a gallery is narrow, its one mouth at the far end; a spring's
//! water slows the knockers and mends a knight; lava from a vent is a line
//! they will not cross; a fungus bed burns under them; an ore pocket is
//! the layer's best ore in the walls; a powder cache is two charges. A
//! piece laid over a mouth closes it. Knock enough down and the knocking
//! stops: the knockers' hoard lies in the chamber.
//!
//! Kills pay: no magic comes back by itself in a knocking, only from a
//! knocker knocked down.

use super::{strata, world, Field, Seat, BURST_BLAST, BURST_CHIP, BURST_CRUMBLE};
use crate::ink::hash;
use crate::rules::{Input, Run};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

pub const STAKE: u8 = 1;
pub const PRIZE: u8 = 2;
pub const GRIT: u8 = 5;
pub const LEVELS: [u16; 6] = [3, 7, 12, 18, 25, 33];
pub const GUARDIAN_AT: u16 = 36;
pub const GUARDIAN_HP: u8 = 30;
pub const GUARDIAN_STEP: u8 = 16;
pub const GUARDIAN_EMERGE: u32 = 45;
pub const SLAM_WINDUP: u32 = 30;
pub const SLAM_EVERY: u32 = 100;
pub const SLAM_REACH: i32 = 2;
pub const SLAM_HURT: u8 = 2;
pub const CALL_EVERY: u32 = 240;
pub const CALLED: usize = 2;
pub const LAVA_ON_GUARDIAN: u8 = 4;
pub const BLAST_ON_GUARDIAN: u8 = 9;
pub const SPAWN_EVERY: [u32; 7] = [120, 105, 92, 82, 74, 66, 58];
pub const ALIVE_MOST: [usize; 7] = [3, 5, 6, 8, 9, 11, 12];
pub const SPAWN_GAP: [u32; 7] = [60, 50, 42, 36, 30, 26, 22];
pub const PARTY_GAP_PERCENT: [u32; 4] = [100, 60, 48, 40];
pub const PARTY_CROWD_MORE: [usize; 4] = [0, 4, 7, 10];
pub const PARTY_GUARDIAN_PERCENT: [u32; 4] = [100, 170, 220, 260];

fn party_of(n: usize) -> usize {
    n.clamp(1, 4) - 1
}

pub const KNOCKERS_MOST: usize = 24;
pub const EMERGE: u32 = 18;
pub const KNOCKER_STEP: u8 = 9;
pub const GNASHER_STEP: u8 = 13;
pub const BITE_EVERY: u32 = 32;
pub const BURN_EVERY: u32 = 10;
pub const MEND_EVERY: u32 = 90;
pub const PIECE_MENDS: u8 = 2;
pub const REST_MEND: u32 = 240;
pub const BOLT_REACH: i32 = 5;
pub const BOLT_COST: u8 = 4;
pub const BOLT_HURT: u8 = 3;
pub const KILL_MAGIC: u8 = 2;
pub const CACHE_CHARGES: u8 = 2;
pub const CHAMBER: (i32, i32) = (5, 3);
pub const LAY_REACH: i32 = 10;
pub const GUARDIAN_HP_BY_FLOOR: [u8; 4] = [30, 40, 50, 60];
pub const CAGE_HOLD: u32 = 30;

pub fn guardian_hp(floor: u8) -> u8 {
    GUARDIAN_HP_BY_FLOOR[usize::from(floor.max(1) - 1).min(GUARDIAN_HP_BY_FLOOR.len() - 1)]
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cage {
    pub x: i16,
    pub y: i16,
    pub floor: u8,
}

pub const ASKED_SHOWN: u32 = 150;
pub const FIGHT_NEAR: i32 = 4;
pub const ASKED_IN_FIGHT: u32 = 45;

pub const BOLT_SHOWN: u32 = 8;

pub const KNOCKER: u8 = 0;
pub const GNASHER: u8 = 1;
pub const GUARDIAN: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Piece {
    Chamber,
    Hall,
    Gallery,
    Spring,
    Vent,
    Ore,
    Powder,
    Fungus,
    Vault,
    Rail,
}

pub const POOL: [Piece; 9] =
    [Piece::Hall, Piece::Gallery, Piece::Spring, Piece::Vent, Piece::Ore, Piece::Powder, Piece::Fungus, Piece::Vault, Piece::Rail];

pub const RAIL_LEN: u8 = 13;
pub const CART_START: u32 = 150;
pub const CART_GAIN: u32 = 18;
pub const CART_MOST: u32 = 700;
pub const CART_ON_GUARDIAN: u8 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    Floor,
    Water,
    Lava,
    Fungus,
}

impl Piece {
    pub fn name(self) -> &'static str {
        match self {
            Piece::Chamber => "THE CHAMBER",
            Piece::Hall => "A HALL",
            Piece::Gallery => "A GALLERY",
            Piece::Spring => "A SPRING",
            Piece::Vent => "AN EMBER VENT",
            Piece::Ore => "AN ORE POCKET",
            Piece::Powder => "A POWDER CACHE",
            Piece::Fungus => "A FUNGUS BED",
            Piece::Vault => "A VAULT",
            Piece::Rail => "A MINE RAIL",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Piece::Chamber => "CHAMBER",
            Piece::Hall => "HALL",
            Piece::Gallery => "GALLERY",
            Piece::Spring => "SPRING",
            Piece::Vent => "EMBER VENT",
            Piece::Ore => "ORE POCKET",
            Piece::Powder => "POWDER",
            Piece::Fungus => "FUNGUS BED",
            Piece::Vault => "VAULT",
            Piece::Rail => "MINE RAIL",
        }
    }

    pub fn does(self) -> [&'static str; 2] {
        match self {
            Piece::Chamber => ["WHERE THE PARTY", "HOLDS"],
            Piece::Hall => ["ROOM TO DODGE,", "TWO MORE MOUTHS"],
            Piece::Gallery => ["NARROW: THEY COME", "ONE BY ONE"],
            Piece::Spring => ["WATER SLOWS THEM", "AND MENDS YOU"],
            Piece::Vent => ["LAVA THEY WILL NOT", "CROSS, ONE MOUTH"],
            Piece::Ore => ["THE LAYER'S BEST", "ORE IN ITS WALLS"],
            Piece::Powder => ["TWO CHARGES OF", "POWDER, ONE MOUTH"],
            Piece::Fungus => ["IT BURNS: SET IT", "ALIGHT UNDER THEM"],
            Piece::Vault => ["A CHEST TO OPEN,", "NO MOUTH"],
            Piece::Rail => ["SPACE RIDES THE CART:", "IT RUNS THEM DOWN"],
        }
    }

    pub fn floor(self) -> Vec<(i32, i32)> {
        let door = [(0, -1), (0, 0), (0, 1)];
        let mut out: Vec<(i32, i32)> = Vec::new();
        match self {
            Piece::Chamber => {}
            Piece::Hall => {
                out.extend(door);
                for f in 1..=7 {
                    for s in -4i32..=4 {
                        if (f == 1 || f == 7) && s.abs() == 4 {
                            continue;
                        }
                        out.push((f, s));
                    }
                }
            }
            Piece::Gallery => {
                for f in 0..=12 {
                    out.push((f, 0));
                    out.push((f, 1));
                }
            }
            Piece::Spring => {
                out.extend(door);
                for f in 1..=7 {
                    for s in -3i32..=3 {
                        let (df, ds) = (f - 4, s);
                        if df * df + ds * ds <= 10 {
                            out.push((f, s));
                        }
                    }
                }
            }
            Piece::Vent => {
                out.extend(door);
                for f in 1..=6 {
                    for s in -2..=2 {
                        out.push((f, s));
                    }
                }
            }
            Piece::Ore => {
                out.extend(door);
                for f in 1..=4 {
                    for s in -2..=2 {
                        out.push((f, s));
                    }
                }
            }
            Piece::Powder => {
                out.extend(door);
                for f in 1..=3 {
                    for s in -1..=1 {
                        out.push((f, s));
                    }
                }
            }
            Piece::Rail => {
                for f in 0..=i32::from(RAIL_LEN) {
                    out.push((f, 0));
                    out.push((f, 1));
                }
            }
            Piece::Vault => {
                out.extend(door);
                for f in 1..=4 {
                    for s in -2i32..=2 {
                        if f == 4 && s.abs() == 2 {
                            continue;
                        }
                        out.push((f, s));
                    }
                }
            }
            Piece::Fungus => {
                out.extend(door);
                for f in 1..=6 {
                    for s in -3i32..=3 {
                        if (f == 1 || f == 6) && s.abs() == 3 {
                            continue;
                        }
                        out.push((f, s));
                    }
                }
            }
        }
        out
    }

    pub fn feature(self, f: i32, s: i32) -> Feature {
        match self {
            Piece::Spring => {
                let (df, ds) = (f - 4, s);
                if df * df + ds * ds <= 2 {
                    Feature::Water
                } else {
                    Feature::Floor
                }
            }
            Piece::Vent if f == 6 && s.abs() <= 1 => Feature::Lava,
            Piece::Fungus if f >= 1 => Feature::Fungus,
            _ => Feature::Floor,
        }
    }

    pub fn mouths(self) -> &'static [(i32, i32)] {
        match self {
            Piece::Hall => &[(8, -3), (8, 3)],
            Piece::Gallery => &[(13, 0)],
            Piece::Vent => &[(3, 3)],
            Piece::Powder => &[(4, 0)],
            Piece::Fungus => &[(7, 0)],
            Piece::Rail => &[(RAIL_LEN as i32 + 1, 1)],
            Piece::Chamber | Piece::Spring | Piece::Ore | Piece::Vault => &[],
        }
    }

    pub fn chest(self, laid: &Laid) -> Option<(i32, i32)> {
        match self {
            Piece::Vault => Some((3, 0)),
            Piece::Hall if hash(i32::from(laid.x), i32::from(laid.y), 0x6368) % 3 == 0 => Some((6, 0)),
            _ => None,
        }
    }

    pub fn ways_in(self) -> usize {
        self.mouths().len()
    }
}

pub fn ahead(dir: u8) -> (i32, i32) {
    match dir & 3 {
        0 => (0, -1),
        1 => (1, 0),
        2 => (0, 1),
        _ => (-1, 0),
    }
}

pub fn beside(dir: u8) -> (i32, i32) {
    ahead(dir.wrapping_add(1))
}

pub fn dir_of_face(face: u8) -> u8 {
    match face {
        1 => 3,
        2 => 1,
        3 => 0,
        _ => 2,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Laid {
    pub piece: Piece,
    pub x: i16,
    pub y: i16,
    #[serde(default)]
    pub dir: u8,
}

impl Laid {
    pub fn at(&self, f: i32, s: i32) -> (i32, i32) {
        let (ax, ay) = ahead(self.dir);
        let (bx, by) = beside(self.dir);
        (i32::from(self.x) + ax * f + bx * s, i32::from(self.y) + ay * f + by * s)
    }

    pub fn cells(&self) -> Vec<((i32, i32), Feature)> {
        if self.piece == Piece::Chamber {
            let (hw, hh) = CHAMBER;
            let mut out = Vec::new();
            for dy in -hh..=hh {
                for dx in -hw..=hw {
                    let at = (i32::from(self.x) + dx, i32::from(self.y) + dy);
                    if inside(at) {
                        out.push((at, Feature::Floor));
                    }
                }
            }
            return out;
        }
        self.piece
            .floor()
            .into_iter()
            .map(|(f, s)| (self.at(f, s), self.piece.feature(f, s)))
            .filter(|(at, _)| inside(*at))
            .collect()
    }

    pub fn mouth_cells(&self) -> Vec<(i32, i32)> {
        if self.piece == Piece::Chamber {
            let (hw, _) = CHAMBER;
            let east = (i32::from(self.x) + hw + 1, i32::from(self.y));
            let west = (i32::from(self.x) - hw - 1, i32::from(self.y));
            return vec![if inside(east) { east } else { west }];
        }
        self.piece.mouths().iter().map(|(f, s)| self.at(*f, *s)).filter(|at| inside(*at)).collect()
    }
}

pub fn inside((x, y): (i32, i32)) -> bool {
    x >= 2 && y >= 2 && x < world::MAP_W - 2 && y < world::MAP_H - 2
}

fn idx((x, y): (i32, i32)) -> Option<usize> {
    (x >= 0 && y >= 0 && x < world::MAP_W && y < world::MAP_H).then(|| (y * world::MAP_W + x) as usize)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mouth {
    pub x: i16,
    pub y: i16,
    pub gx: i16,
    pub gy: i16,
    pub next: u32,
    #[serde(default, skip_serializing_if = "u8_zero")]
    pub stopped: u8,
}

fn u8_zero(n: &u8) -> bool {
    *n == 0
}

pub const STOP_STONE: u8 = 3;
pub const STOP_HOLDS: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Knocker {
    pub id: u16,
    pub x: i16,
    pub y: i16,
    pub kind: u8,
    pub hp: u8,
    pub born: u32,
    #[serde(default)]
    pub cool: u8,
    #[serde(default)]
    pub dx: i8,
    #[serde(default)]
    pub dy: i8,
    #[serde(default)]
    pub pace: u8,
    #[serde(default)]
    pub bite: u32,
    #[serde(default)]
    pub bit: u32,
    #[serde(default)]
    pub hurt: u32,
    #[serde(default)]
    pub burnt: u32,
    #[serde(default, skip_serializing_if = "u32_zero")]
    pub windup: u32,
}

fn u32_zero(n: &u32) -> bool {
    *n == 0
}

impl Knocker {
    pub fn out(&self, tick: u32) -> bool {
        tick >= self.born + self.emerge()
    }

    pub fn emerge(&self) -> u32 {
        if self.kind == GUARDIAN { GUARDIAN_EMERGE } else { EMERGE }
    }

    pub fn most_hp(&self) -> u8 {
        match self.kind {
            GUARDIAN => GUARDIAN_HP,
            GNASHER => 3,
            _ => 1,
        }
    }

    pub fn stride(&self) -> (i32, i32) {
        let left = i32::from(self.cool) * world::CELL / i32::from(self.pace.max(1));
        (-i32::from(self.dx) * left, -i32::from(self.dy) * left)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bolt {
    pub at: u32,
    pub from: (i16, i16),
    pub to: (i16, i16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rail {
    pub x: i16,
    pub y: i16,
    pub dir: u8,
    #[serde(default)]
    pub far: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ride: Option<RailRide>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RailRide {
    pub by: u32,
    pub along: u32,
    pub speed: u32,
    #[serde(default)]
    pub downed: u16,
    #[serde(default)]
    pub struck: bool,
}

impl Rail {
    pub fn cell(&self, i: u8) -> (i32, i32) {
        let (ax, ay) = ahead(self.dir);
        (i32::from(self.x) + ax * i32::from(i), i32::from(self.y) + ay * i32::from(i))
    }

    pub fn lane(&self, i: u8) -> (i32, i32) {
        let (bx, by) = beside(self.dir);
        let (x, y) = self.cell(i);
        (x + bx, y + by)
    }

    pub fn cart_milli(&self) -> u32 {
        let end = u32::from(RAIL_LEN - 1) * 1000;
        match self.ride {
            Some(r) if self.far => end.saturating_sub(r.along),
            Some(r) => r.along.min(end),
            None if self.far => end,
            None => 0,
        }
    }

    pub fn cart_cell(&self) -> (i32, i32) {
        self.cell(((self.cart_milli() + 500) / 1000) as u8)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Following {
    pub name: String,
    pub by: String,
    pub ticks: u32,
}

pub fn clock(ticks: u32) -> String {
    let s = ticks / 30;
    format!("{}:{:02}", s / 60, s % 60)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chest {
    pub x: i16,
    pub y: i16,
    #[serde(default)]
    pub opened: u32,
}

pub const CHEST_ORE: u32 = 6;
pub const CHEST_COIN: u32 = 30;
pub const CHEST_CRITICAL: u32 = 2;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Knocking {
    pub began: u32,
    #[serde(default)]
    pub kills: u16,
    #[serde(default)]
    pub laid: Vec<Laid>,
    #[serde(default)]
    pub mouths: Vec<Mouth>,
    #[serde(default)]
    pub knockers: Vec<Knocker>,
    #[serde(default)]
    pub grit: BTreeMap<u32, u8>,
    #[serde(default)]
    pub bitten: BTreeMap<u32, u32>,
    #[serde(default)]
    pub looking: BTreeMap<u32, u8>,
    #[serde(default)]
    pub bolts: Vec<Bolt>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chests: Vec<Chest>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rails: Vec<Rail>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub asked: BTreeMap<u32, u32>,
    #[serde(default)]
    pub floor: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub following: Option<Following>,
    #[serde(default)]
    pub guardian_came: bool,
    #[serde(default)]
    pub guardian_most: u8,
    #[serde(default)]
    pub last_out: u32,
    #[serde(default)]
    pub call: u32,
    #[serde(default)]
    pub felled: bool,
    #[serde(default)]
    pub by: u32,
    #[serde(default)]
    next_id: u16,
    #[serde(skip)]
    mended: BTreeMap<u32, u32>,
    #[serde(skip)]
    pay: BTreeMap<u32, u8>,
    #[serde(skip)]
    unfolded: std::collections::BTreeSet<u32>,
}

impl Knocking {
    pub fn begin(tick: u32, landing: (i32, i32), by: u32) -> Knocking {
        let (hw, hh) = CHAMBER;
        let cx = landing.0.clamp(2 + hw, world::MAP_W - 3 - hw);
        let cy = landing.1.clamp(2 + hh, world::MAP_H - 3 - hh);
        let chamber = Laid { piece: Piece::Chamber, x: cx as i16, y: cy as i16, dir: 0 };
        let mut k = Knocking { began: tick, by, ..Knocking::default() };
        k.laid.push(chamber);
        k.open_mouths(&chamber, tick + SPAWN_EVERY[0] / 2);
        k
    }

    pub fn mask(&self) -> Vec<u8> {
        let mut m = vec![0u8; (world::MAP_W * world::MAP_H) as usize];
        for laid in &self.laid {
            for (at, _) in laid.cells() {
                if let Some(i) = idx(at) {
                    m[i] = 2;
                }
            }
        }
        let floors: Vec<usize> = m.iter().enumerate().filter(|(_, v)| **v == 2).map(|(i, _)| i).collect();
        for i in floors {
            let (x, y) = ((i as i32) % world::MAP_W, (i as i32) / world::MAP_W);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if let Some(j) = idx((x + dx, y + dy)) {
                        if m[j] == 0 && inside((x + dx, y + dy)) {
                            m[j] = 1;
                        }
                    }
                }
            }
        }
        m
    }

    pub fn earned(&self) -> u8 {
        LEVELS.iter().filter(|n| self.kills >= **n).count() as u8
    }

    pub fn taken(&self) -> u8 {
        self.laid.iter().filter(|l| l.piece != Piece::Chamber).count() as u8
    }

    pub fn owed(&self) -> u8 {
        self.earned().saturating_sub(self.taken())
    }

    pub fn next_level(&self) -> Option<u16> {
        LEVELS.iter().copied().find(|n| self.kills < *n)
    }

    pub fn offer(&self, seed: u32, depth: u16) -> Option<[Piece; 3]> {
        (self.owed() > 0).then(|| offer_for(seed, depth, self.taken()))
    }

    pub fn scroll_up(&self, mask: &[u8], seat: &Seat, piece: Piece, id: u32, tick: u32) -> bool {
        let since = self.asked.get(&id).map(|at| tick.saturating_sub(*at));
        if since.is_some_and(|t| t < ASKED_IN_FIGHT) {
            return true;
        }
        let here = (i32::from(seat.x), i32::from(seat.y));
        let pressed = self.knockers.iter().any(|n| n.out(tick) && (i32::from(n.x) - here.0).abs().max((i32::from(n.y) - here.1).abs()) <= FIGHT_NEAR);
        !pressed && (since.is_some_and(|t| t < ASKED_SHOWN) || self.place(mask, seat, piece).is_ok())
    }

    pub fn place(&self, mask: &[u8], seat: &Seat, piece: Piece) -> Result<Laid, &'static str> {
        let dir = dir_of_face(seat.face);
        let (ax, ay) = ahead(dir);
        let mut at = (i32::from(seat.x), i32::from(seat.y));
        let mut door = None;
        for _ in 0..LAY_REACH {
            at = (at.0 + ax, at.1 + ay);
            match idx(at).map(|i| mask[i]) {
                Some(2) => continue,
                Some(_) => {
                    door = Some(at);
                    break;
                }
                None => break,
            }
        }
        let Some(door) = door else { return Err("FACE THE DARK, NEARER ITS EDGE") };
        if !inside(door) {
            return Err("THE LAYER'S RIM: NO ROOM THIS WAY");
        }
        let laid = Laid { piece, x: door.0 as i16, y: door.1 as i16, dir };
        let all = piece.floor().len();
        let fits = laid.cells().len();
        if fits * 3 < all * 2 {
            return Err("NO ROOM THIS WAY: TURN");
        }
        let new = laid.cells().iter().filter(|(at, _)| idx(*at).is_some_and(|i| mask[i] < 2)).count();
        if new * 3 < all {
            return Err("THAT WAY IS OPEN ALREADY: TURN");
        }
        Ok(laid)
    }

    fn open_mouths(&mut self, laid: &Laid, first: u32) {
        let mask = self.mask();
        self.mouths.retain(|m| idx((i32::from(m.x), i32::from(m.y))).is_some_and(|i| mask[i] != 2));
        let floor: Vec<(i32, i32)> = laid.cells().into_iter().map(|(at, _)| at).collect();
        for (n, at) in laid.mouth_cells().into_iter().enumerate() {
            if idx(at).is_none_or(|i| mask[i] == 2) {
                continue;
            }
            if self.mouths.iter().any(|m| (i32::from(m.x), i32::from(m.y)) == at) {
                continue;
            }
            let gate = [(0, 1), (0, -1), (1, 0), (-1, 0)]
                .iter()
                .map(|(dx, dy)| (at.0 + dx, at.1 + dy))
                .find(|g| floor.contains(g));
            let Some(gate) = gate else { continue };
            self.mouths.push(Mouth {
                x: at.0 as i16,
                y: at.1 as i16,
                gx: gate.0 as i16,
                gy: gate.1 as i16,
                next: first + n as u32 * 37,
                stopped: 0,
            });
        }
    }

    pub fn floor(&self) -> u8 {
        self.floor.max(1)
    }

    fn tier(&self) -> usize {
        usize::from(self.earned() + self.floor() - 1).min(SPAWN_EVERY.len() - 1)
    }

    pub fn mouth_by(&self, at: (i32, i32)) -> Option<usize> {
        self.mouths.iter().position(|m| {
            m.stopped == 0
                && (super::mines::chebyshev((i32::from(m.x), i32::from(m.y)), at) <= 1 || (i32::from(m.gx), i32::from(m.gy)) == at)
        })
    }

    pub fn chest_by(&self, at: (i32, i32)) -> Option<usize> {
        self.chests.iter().position(|c| c.opened == 0 && (i32::from(c.x) - at.0).abs().max((i32::from(c.y) - at.1).abs()) <= 1)
    }

    pub(crate) fn take_pay(&mut self, id: u32) -> u8 {
        self.pay.remove(&id).unwrap_or(0)
    }

    pub fn guardian(&self) -> Option<&Knocker> {
        self.knockers.iter().find(|n| n.kind == GUARDIAN)
    }

    pub fn knocker_at(&self, at: (i32, i32)) -> Option<usize> {
        self.knockers.iter().position(|k| (i32::from(k.x), i32::from(k.y)) == at)
    }
}

pub fn offer_for(seed: u32, depth: u16, n: u8) -> [Piece; 3] {
    let mut pool: Vec<Piece> = POOL.to_vec();
    let mut out = [Piece::Hall; 3];
    for (i, slot) in out.iter_mut().enumerate() {
        let from: Vec<Piece> = if n == 0 && i == 0 {
            pool.iter().copied().filter(|p| matches!(p, Piece::Hall | Piece::Gallery)).collect()
        } else {
            pool.clone()
        };
        let h = hash(i32::from(depth) * 31 + i as i32, i32::from(n), seed ^ 0x6b6e_6f63);
        let pick = from[(h as usize) % from.len()];
        pool.retain(|p| *p != pick);
        *slot = pick;
    }
    out
}

fn walkable(field: &Field, mask: &[u8], at: (i32, i32)) -> bool {
    let Some(i) = idx(at) else { return false };
    if mask[i] == 0 {
        return false;
    }
    let Some(c) = field.cell(at.0, at.1) else { return false };
    c.open() && c.fire == 0 && c.fluid != world::FLUID_LAVA && c.fluid != world::FLUID_ACID
}

fn distances(field: &Field, mask: &[u8]) -> Vec<u16> {
    let mut dist = vec![u16::MAX; (world::MAP_W * world::MAP_H) as usize];
    let mut q = VecDeque::new();
    for s in field.seats.values() {
        let at = (i32::from(s.x), i32::from(s.y));
        if let Some(i) = idx(at) {
            dist[i] = 0;
            q.push_back(at);
        }
    }
    while let Some((x, y)) = q.pop_front() {
        let d = dist[idx((x, y)).unwrap()];
        for (dx, dy) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
            let n = (x + dx, y + dy);
            let Some(j) = idx(n) else { continue };
            if dist[j] != u16::MAX || !walkable(field, mask, n) {
                continue;
            }
            dist[j] = d + 1;
            q.push_back(n);
        }
    }
    dist
}

pub fn best_ore(st: &strata::Stratum) -> Option<(u8, &'static str)> {
    let good_of = |kind: u8| st.palette.get(usize::from(kind)).copied().filter(|g| strata::is_ore(g));
    let rich = st
        .deposits
        .iter()
        .filter(|d| good_of(d.ore).is_some())
        .max_by_key(|d| (d.richness, std::cmp::Reverse(d.ore)))
        .map(|d| d.ore);
    let kind = rich.or_else(|| st.palette.iter().position(|g| strata::is_ore(g)).map(|i| i as u8))?;
    good_of(kind).map(|good| (kind, good))
}

impl Field {
    pub fn knock_mask(&self) -> Option<Vec<u8>> {
        self.knock.as_ref().map(Knocking::mask)
    }

    fn break_open(&mut self, laid: &Laid, tick: u32) {
        let ore = self.stratum().as_deref().and_then(best_ore);
        let landing = self.ground().landing();
        let way_down = self.ground().way_down();
        let cells = laid.cells();
        for (at, feature) in &cells {
            let (x, y) = *at;
            if *at == landing || *at == way_down {
                continue;
            }
            let Some(mut c) = self.cell(x, y) else { continue };
            let was_rock = c.wall() || c.wood() || c.sealed() || c.rubble();
            if !was_rock {
                continue;
            }
            c.flags &= !(world::FL_WALL | world::FL_BRICK | world::FL_HARD | world::FL_LOOSE | world::FL_SEALED | world::FL_WOOD | world::FL_RUBBLE);
            c.flags |= world::FL_FRESH;
            c.integrity = 0;
            c.swings = 0;
            c.fire = 0;
            c.fluid = world::FLUID_NONE;
            c.amount = 0;
            match feature {
                Feature::Floor => {}
                Feature::Water => {
                    c.fluid = world::FLUID_WATER;
                    c.amount = 4;
                    c.height = 0;
                }
                Feature::Lava => {
                    c.fluid = world::FLUID_LAVA;
                    c.amount = 5;
                    c.height = 0;
                }
                Feature::Fungus => c.flags |= world::FL_FUNGUS,
            }
            self.record(x, y, &c);
            if (x + y) % 3 == 0 {
                self.burst(tick + ((x * 7 + y * 3).rem_euclid(5)) as u32, x, y, BURST_CRUMBLE);
            }
        }
        if laid.piece == Piece::Ore {
            if let Some((kind, _)) = ore {
                let floor: Vec<(i32, i32)> = cells.iter().map(|(at, _)| *at).collect();
                for (fx, fy) in &floor {
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            let at = (fx + dx, fy + dy);
                            if floor.contains(&at) || !inside(at) {
                                continue;
                            }
                            let Some(mut c) = self.cell(at.0, at.1) else { continue };
                            if !c.wall() || c.stone == kind {
                                continue;
                            }
                            c.stone = kind;
                            c.flags &= !(world::FL_HARD | world::FL_RUBBLE);
                            self.record(at.0, at.1, &c);
                        }
                    }
                }
            }
        }
        self.burst(tick, laid.x.into(), laid.y.into(), BURST_BLAST);
    }

    fn spot_near(&self, k: &Knocking, mask: &[u8], to: (i32, i32)) -> (i32, i32) {
        let mut best: Option<(i32, (i32, i32))> = None;
        for laid in &k.laid {
            for (at, _) in laid.cells() {
                if idx(at).is_none_or(|i| mask[i] != 2) {
                    continue;
                }
                let Some(c) = self.cell(at.0, at.1) else { continue };
                if !c.open() || c.fluid != world::FLUID_NONE {
                    continue;
                }
                if self.seats.values().any(|s| (i32::from(s.x), i32::from(s.y)) == at) || k.knocker_at(at).is_some() {
                    continue;
                }
                let d = (at.0 - to.0).abs() + (at.1 - to.1).abs();
                if best.is_none_or(|(bd, bat)| (d, at) < (bd, bat)) {
                    best = Some((d, at));
                }
            }
        }
        best.map(|(_, at)| at).unwrap_or(to)
    }
}

impl Run {
    pub fn knocking_layer(&self) -> Option<u16> {
        self.caves.deep.iter().find(|(_, f)| f.knock.is_some()).map(|(d, _)| *d)
    }

    pub(crate) fn knock_say(&mut self, id: u32, line: String, within: u32) {
        let tick = self.tick as u32;
        let key = (id, line.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)));
        if self.caves.said.get(&key).is_some_and(|at| tick < at + within) {
            return;
        }
        if self.caves.said.len() > 256 {
            self.caves.said.retain(|_, at| tick < *at + 900);
        }
        self.caves.said.insert(key, tick);
        self.seat_notices.push((id, line));
    }

    fn teach_knocking(&mut self, layer: u16) {
        if !self.first_knocking_free() {
            return;
        }
        let ids: Vec<u32> = self.caves.deep.get(&layer).map(|f| f.seats.keys().copied().collect()).unwrap_or_default();
        for id in ids {
            self.seat_notices.push((id, "F STRIKES THEM · 1 A BOLT · X A CHARGE AT A WALL".into()));
            self.seat_notices.push((id, "THEY CRAWL FROM THE CRACKS · KNOCK THEM DOWN FOR PIECES".into()));
        }
    }

    pub fn first_knocking_free(&self) -> bool {
        self.home.strata.knock_best == 0 && !self.home.strata.codex.has("knock")
    }

    pub(crate) fn start_knocking(&mut self, id: u32) {
        if let Some(layer) = self.knocking_layer() {
            self.seat_notices.push((id, format!("THE KNOCKING IS ON LAYER {layer}: DOWN YOU GO")));
            self.move_to_layer(id, layer);
            self.into_chamber(layer);
            return;
        }
        let free = self.first_knocking_free();
        if !free && self.home.strata.charges < STAKE {
            self.seat_notices.push((id, "A CHARGE OF POWDER OPENS THE WAY TO THE KNOCKING".into()));
            return;
        }
        let layer = self.caves.sunk.max(1);
        if !free {
            self.home.strata.charges -= STAKE;
        }
        self.home.strata.rev += 1;
        self.open_knocking(layer, 1, id);
        self.move_to_layer(id, layer);
        self.into_chamber(layer);
        let ids: Vec<u32> = self.players.keys().copied().collect();
        for p in ids {
            let line = if p == id {
                format!("THE KNOCKING · LAYER {layer} · HOLD THE CHAMBER")
            } else {
                format!("A KNOCKING ON LAYER {layer}: THE BENCH TAKES YOU DOWN")
            };
            self.seat_notices.push((p, line));
        }
        self.seat_notices.push((id, format!("KNOCK {} DOWN FOR A PIECE OF THE DARK", LEVELS[0])));
        self.teach_knocking(layer);
    }

    fn open_knocking(&mut self, layer: u16, floor: u8, by: u32) {
        let tick = self.tick as u32;
        let kept = self.home.strata.dug.get(&layer).cloned().unwrap_or_default();
        let made = self.caves.below(layer, kept);
        let field = self.caves.deep.entry(layer).or_insert(made);
        let landing = field.ground().landing();
        let mut k = Knocking::begin(tick, landing, by);
        k.floor = floor;
        let chamber = k.laid[0];
        field.rides.clear();
        field.cage = None;
        field.break_open(&chamber, tick);
        field.knock = Some(k);
        self.sounds.push("circle_toll");
        self.fx.push(crate::rules::fx::Fx::Shake(10));
    }

    pub(crate) fn follow_plan(&mut self, id: u32, i: usize) {
        if let Some(layer) = self.knocking_layer() {
            self.seat_notices.push((id, format!("THE KNOCKING IS ON LAYER {layer}: DOWN YOU GO")));
            self.move_to_layer(id, layer);
            self.into_chamber(layer);
            return;
        }
        let Some(plan) = self.caves.challenges.get(i).cloned().filter(super::plans::Plan::valid) else { return };
        let free = self.first_knocking_free();
        if !free && self.home.strata.charges < STAKE {
            self.seat_notices.push((id, "A CHARGE OF POWDER OPENS THE WAY TO THE KNOCKING".into()));
            return;
        }
        let layer = self.caves.sunk.max(1);
        if !free {
            self.home.strata.charges -= STAKE;
        }
        self.home.strata.rev += 1;
        self.open_knocking(layer, 1, id);
        let tick = self.tick as u32;
        if let Some(field) = self.caves.deep.get_mut(&layer) {
            if let Some(mut k) = field.knock.take() {
                let centre = (i32::from(k.laid[0].x), i32::from(k.laid[0].y));
                for (n, laid) in plan.laid_round(centre).into_iter().enumerate() {
                    if laid.cells().is_empty() {
                        continue;
                    }
                    k.laid.push(laid);
                    field.break_open(&laid, tick);
                    if let Some((f, s)) = laid.piece.chest(&laid) {
                        let at = laid.at(f, s);
                        if inside(at) {
                            k.chests.push(Chest { x: at.0 as i16, y: at.1 as i16, opened: 0 });
                        }
                    }
                    if laid.piece == Piece::Rail {
                        let start = laid.at(1, 0);
                        k.rails.push(Rail { x: start.0 as i16, y: start.1 as i16, dir: laid.dir, far: false, ride: None });
                    }
                    k.open_mouths(&laid, tick + SPAWN_EVERY[0] / 2 + n as u32 * 23);
                }
                k.following = Some(Following { name: plan.name.clone(), by: plan.by.clone(), ticks: plan.ticks });
                field.knock = Some(k);
            }
        }
        self.move_to_layer(id, layer);
        self.into_chamber(layer);
        let ids: Vec<u32> = self.players.keys().copied().collect();
        for p in ids {
            self.seat_notices.push((p, format!("{} BY {} · {} PIECES · STILLED IN {}: BEAT IT", plan.name, plan.by, plan.pieces.len(), clock(plan.ticks))));
        }
    }

    pub(crate) fn tend_cage(&mut self) {
        let Some(cage) = self.caves.cage else { return };
        let at = (i32::from(cage.x), i32::from(cage.y));
        let depth = self.caves.depth;
        let below = depth + 1;
        if below > strata::DEEPEST {
            return;
        }
        let ids: Vec<u32> = self.caves.seats.keys().copied().collect();
        for id in ids {
            let Some(seat) = self.caves.seats.get(&id).copied() else { continue };
            if (i32::from(seat.x), i32::from(seat.y)) != at || seat.stepping() {
                self.caves.cage_hold.remove(&id);
                continue;
            }
            let n = self.caves.cage_hold.entry(id).or_insert(0);
            *n += 1;
            if *n < CAGE_HOLD {
                continue;
            }
            self.caves.cage_hold.remove(&id);
            self.caves.sunk = self.caves.sunk.max(below);
            self.caves.moves.push((id, below));
            self.caves.descents.push((below, cage.floor, id));
            self.sounds.push("descend");
            self.fx.push(crate::rules::fx::Fx::Shake(6));
            self.seat_notices.push((id, format!("DOWN IN THE CAGE · FLOOR {} OF THE RUN", cage.floor)));
        }
    }

    pub(crate) fn open_descents(&mut self) {
        let descents = std::mem::take(&mut self.caves.descents);
        for (layer, floor, by) in descents {
            if self.caves.deep.get(&layer).is_none_or(|f| f.knock.is_none()) {
                self.open_knocking(layer, floor, by);
                let ids: Vec<u32> = self.caves.deep.get(&layer).map(|f| f.seats.keys().copied().collect()).unwrap_or_default();
                for p in ids {
                    self.seat_notices.push((p, format!("THE KNOCKING · FLOOR {floor} · LAYER {layer} · THEY COME FASTER")));
                }
            }
            self.into_chamber(layer);
        }
    }

    fn into_chamber(&mut self, layer: u16) {
        let Some(field) = self.caves.deep.get_mut(&layer) else { return };
        let Some(k) = field.knock.take() else { return };
        let mask = k.mask();
        let landing = field.ground().landing();
        let ids: Vec<u32> = field.seats.keys().copied().collect();
        for id in ids {
            let Some(mut seat) = field.seats.get(&id).copied() else { continue };
            let here = (i32::from(seat.x), i32::from(seat.y));
            let stands = idx(here).is_some_and(|i| mask[i] == 2) && field.cell(here.0, here.1).is_some_and(|c| c.open());
            if stands {
                continue;
            }
            let spot = field.spot_near(&k, &mask, landing);
            seat.place(spot.0, spot.1);
            seat.cool = 0;
            seat.step_dx = 0;
            seat.step_dy = 0;
            field.seats.insert(id, seat);
        }
        field.knock = Some(k);
    }

    pub(crate) fn tick_knocking(&mut self) {
        let Some(mut k) = self.caves.knock.take() else { return };
        let tick = self.tick as u32;
        let depth = self.caves.depth;
        let mask = k.mask();
        k.bolts.retain(|b| tick < b.at + BOLT_SHOWN);
        let landing = self.caves.ground().landing();
        let ids: Vec<u32> = self.caves.seats.keys().copied().collect();
        for id in &ids {
            k.grit.entry(*id).or_insert(GRIT);
            let Some(mut seat) = self.caves.seats.get(id).copied() else { continue };
            let here = (i32::from(seat.x), i32::from(seat.y));
            if idx(here).is_none_or(|i| mask[i] == 0) {
                let spot = self.caves.spot_near(&k, &mask, landing);
                seat.place(spot.0, spot.1);
                seat.cool = 0;
                seat.step_dx = 0;
                seat.step_dy = 0;
                self.caves.seats.insert(*id, seat);
            }
            let wet = self.caves.cell(here.0, here.1).is_some_and(|c| c.fluid == world::FLUID_WATER && c.amount > 0);
            if wet && k.grit.get(id).is_some_and(|g| *g < GRIT) {
                let last = k.mended.get(id).copied().unwrap_or(0);
                if tick >= last + MEND_EVERY {
                    if last > 0 {
                        *k.grit.entry(*id).or_insert(GRIT) += 1;
                        self.sounds.push("potion");
                        self.knock_say(*id, "THE SPRING MENDS A BITE".into(), 450);
                    }
                    k.mended.insert(*id, tick);
                }
            } else {
                k.mended.remove(id);
                let last = k.bitten.get(id).copied().unwrap_or(k.began);
                if k.grit.get(id).is_some_and(|g| *g < GRIT) && tick > last + REST_MEND {
                    *k.grit.entry(*id).or_insert(GRIT) += 1;
                    k.bitten.insert(*id, tick.saturating_sub(REST_MEND / 2));
                }
            }
        }
        k.grit.retain(|id, _| ids.contains(id));
        k.looking.retain(|id, _| ids.contains(id));
        k.asked.retain(|id, at| ids.contains(id) && tick < *at + ASKED_SHOWN);
        if !k.guardian_came && k.kills >= GUARDIAN_AT {
            self.guardian_comes(&mut k, &mask, tick);
        }
        self.spawn_knockers(&mut k, &mask, tick, depth);
        self.burn_knockers(&mut k, tick);
        self.step_knockers(&mut k, &mask, tick);
        self.run_carts(&mut k, &mask, tick);
        let stilled = k.felled;
        self.caves.knock = Some(k);
        if stilled {
            self.still_knocking();
        }
    }

    fn guardian_comes(&mut self, k: &mut Knocking, mask: &[u8], tick: u32) {
        let chamber_mouth = k.laid.first().and_then(|l| l.mouth_cells().first().copied());
        let mouth = k
            .mouths
            .iter()
            .find(|m| Some((i32::from(m.x), i32::from(m.y))) == chamber_mouth)
            .or_else(|| k.mouths.first())
            .copied();
        let landing = self.caves.ground().landing();
        let at = match mouth {
            Some(m) => (i32::from(m.gx), i32::from(m.gy)),
            None => {
                let mut best: Option<(i32, (i32, i32))> = None;
                for laid in &k.laid {
                    for (at, _) in laid.cells() {
                        if !walkable(&self.caves, mask, at) || k.knocker_at(at).is_some() || self.caves.seats.values().any(|s| (i32::from(s.x), i32::from(s.y)) == at) {
                            continue;
                        }
                        let d = (at.0 - landing.0).abs() + (at.1 - landing.1).abs();
                        if best.is_none_or(|(bd, bat)| (d, at) > (bd, bat)) {
                            best = Some((d, at));
                        }
                    }
                }
                best.map(|(_, at)| at).unwrap_or(landing)
            }
        };
        k.knockers.retain(|n| (i32::from(n.x), i32::from(n.y)) != at);
        for m in k.mouths.iter_mut() {
            m.stopped = 0;
        }
        k.next_id = k.next_id.wrapping_add(1);
        let party = party_of(self.caves.seats.len());
        let hp = (u32::from(guardian_hp(k.floor())) * PARTY_GUARDIAN_PERCENT[party] / 100).min(250) as u8;
        let mut n = Knocker { id: k.next_id, x: at.0 as i16, y: at.1 as i16, kind: GUARDIAN, hp, born: tick, cool: 0, dx: 0, dy: 1, pace: GUARDIAN_STEP, bite: tick + GUARDIAN_EMERGE + 20, bit: 0, hurt: 0, burnt: 0, windup: 0 };
        if let Some(m) = mouth {
            n.dx = (m.gx - m.x).signum() as i8;
            n.dy = (m.gy - m.y).signum() as i8;
        }
        k.knockers.push(n);
        k.guardian_came = true;
        k.guardian_most = hp;
        k.call = tick + GUARDIAN_EMERGE + CALL_EVERY;
        if let Some(m) = mouth {
            for r in 0..3 {
                self.caves.burst(tick + r * 6, m.x.into(), m.y.into(), BURST_CRUMBLE);
            }
        }
        self.sounds.push("boss_rise");
        self.sounds.push("boss_roar");
        self.fx.push(crate::rules::fx::Fx::Shake(14));
        self.cues.push("cave-guardian".into());
        let ids: Vec<u32> = self.caves.seats.keys().copied().collect();
        for p in ids {
            self.seat_notices.push((p, "THE OLD KNOCKER COMES · FELL IT TO STILL THE KNOCKING".into()));
        }
    }

    fn spawn_knockers(&mut self, k: &mut Knocking, mask: &[u8], tick: u32, depth: u16) {
        if let Some(g) = k.guardian().copied().filter(|g| g.out(tick)) {
            if tick >= k.call {
                k.call = tick + CALL_EVERY;
                let mut gates: Vec<(i32, i32)> = k.mouths.iter().map(|m| (i32::from(m.gx), i32::from(m.gy))).collect();
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    gates.push((i32::from(g.x) + dx, i32::from(g.y) + dy));
                }
                let mut came = 0;
                let most = (ALIVE_MOST[k.tier()] + PARTY_CROWD_MORE[party_of(self.caves.seats.len())]).min(KNOCKERS_MOST);
                for gate in gates {
                    if came >= CALLED || k.knockers.len() >= most {
                        break;
                    }
                    let free = walkable(&self.caves, mask, gate)
                        && k.knocker_at(gate).is_none()
                        && !self.caves.seats.values().any(|s| (i32::from(s.x), i32::from(s.y)) == gate);
                    if !free {
                        continue;
                    }
                    k.next_id = k.next_id.wrapping_add(1);
                    let mut n = Knocker { id: k.next_id, x: gate.0 as i16, y: gate.1 as i16, kind: KNOCKER, hp: 0, born: tick, cool: 0, dx: 0, dy: 1, pace: KNOCKER_STEP, bite: tick + EMERGE + 6, bit: 0, hurt: 0, burnt: 0, windup: 0 };
                    n.hp = n.most_hp();
                    k.knockers.push(n);
                    came += 1;
                }
                if let Some(gi) = k.knockers.iter().position(|n| n.kind == GUARDIAN) {
                    k.knockers[gi].bit = tick;
                }
                self.cues.push("cave-knock".into());
                self.fx.push(crate::rules::fx::Fx::Shake(5));
                let ids: Vec<u32> = self.caves.seats.keys().copied().collect();
                for p in ids {
                    self.knock_say(p, "THE OLD KNOCKER KNOCKS · THEY ANSWER".into(), 900);
                }
            }
        }
        if k.guardian().is_some() {
            return;
        }
        let tier = k.tier();
        let party = party_of(self.caves.seats.len());
        let most = (ALIVE_MOST[tier] + PARTY_CROWD_MORE[party]).min(KNOCKERS_MOST);
        let every = SPAWN_EVERY[tier] * PARTY_GAP_PERCENT[party] / 100;
        let gap = SPAWN_GAP[tier] * PARTY_GAP_PERCENT[party] / 100;
        for i in 0..k.mouths.len() {
            let m = k.mouths[i];
            if tick < m.next {
                continue;
            }
            if m.stopped == 0 && tick < k.last_out + gap {
                continue;
            }
            k.mouths[i].next = tick + every;
            if m.stopped > 0 {
                k.mouths[i].stopped -= 1;
                self.caves.burst(tick, m.x.into(), m.y.into(), BURST_CHIP);
                self.cues.push("cave-knock".into());
                self.sounds.push("rock_land");
                if k.mouths[i].stopped == 0 {
                    self.sounds.push("crack_open");
                    let ids: Vec<u32> = self.caves.seats.keys().copied().collect();
                    for p in ids {
                        self.knock_say(p, "THEY GNAW THROUGH A STOPPED MOUTH".into(), 300);
                    }
                }
                continue;
            }
            if k.knockers.len() >= most {
                continue;
            }
            let gate = (i32::from(m.gx), i32::from(m.gy));
            let free = walkable(&self.caves, mask, gate)
                && k.knocker_at(gate).is_none()
                && !self.caves.seats.values().any(|s| (i32::from(s.x), i32::from(s.y)) == gate);
            if !free {
                k.mouths[i].next = tick + 20;
                continue;
            }
            let roll = hash(i32::from(k.next_id), i32::from(depth), self.caves.seed ^ 0x6763);
            let kind = if (tier >= 4 && roll % 4 == 0) || (tier >= 2 && roll % 5 == 0) { GNASHER } else { KNOCKER };
            k.next_id = k.next_id.wrapping_add(1);
            let mut n = Knocker { id: k.next_id, x: m.gx, y: m.gy, kind, hp: 0, born: tick, cool: 0, dx: 0, dy: 0, pace: KNOCKER_STEP, bite: tick + EMERGE + 6, bit: 0, hurt: 0, burnt: 0, windup: 0 };
            n.hp = n.most_hp();
            n.dx = (m.gx - m.x).signum() as i8;
            n.dy = (m.gy - m.y).signum() as i8;
            k.knockers.push(n);
            k.last_out = tick;
            self.caves.burst(tick, m.x.into(), m.y.into(), BURST_CHIP);
            self.cues.push("cave-knock".into());
            self.sounds.push("crack_open");
        }
    }

    fn burn_knockers(&mut self, k: &mut Knocking, tick: u32) {
        let mut gone = Vec::new();
        for (i, n) in k.knockers.iter_mut().enumerate() {
            let Some(c) = self.caves.cell(n.x.into(), n.y.into()) else { continue };
            if c.fluid == world::FLUID_LAVA && c.amount > 0 {
                if n.kind != GUARDIAN {
                    gone.push(i);
                } else if tick >= n.burnt + BURN_EVERY {
                    n.burnt = tick;
                    n.hurt = tick;
                    n.hp = n.hp.saturating_sub(LAVA_ON_GUARDIAN);
                    if n.hp == 0 {
                        gone.push(i);
                    }
                }
                continue;
            }
            let bites = c.fire > 0 || (c.fluid == world::FLUID_ACID && c.amount > 0);
            if bites && tick >= n.burnt + BURN_EVERY {
                n.burnt = tick;
                n.hurt = tick;
                n.hp = n.hp.saturating_sub(1);
                if n.hp == 0 {
                    gone.push(i);
                }
            }
        }
        for i in gone.into_iter().rev() {
            let n = k.knockers.remove(i);
            self.knocked_down(k, n, None, tick);
        }
    }

    fn step_knockers(&mut self, k: &mut Knocking, mask: &[u8], tick: u32) {
        if k.knockers.is_empty() {
            return;
        }
        let ready = k.knockers.iter().any(|n| n.out(tick) && n.cool <= 1);
        let dist = if ready { distances(&self.caves, mask) } else { Vec::new() };
        let seats: Vec<(u32, (i32, i32))> = self.caves.seats.iter().map(|(id, s)| (*id, (i32::from(s.x), i32::from(s.y)))).collect();
        for i in 0..k.knockers.len() {
            let mut n = k.knockers[i];
            if n.cool > 0 {
                n.cool -= 1;
            }
            if !n.out(tick) || n.cool > 0 {
                k.knockers[i] = n;
                continue;
            }
            let here = (i32::from(n.x), i32::from(n.y));
            if n.kind == GUARDIAN {
                if n.windup > 0 {
                    if tick >= n.windup {
                        n.windup = 0;
                        n.bit = tick;
                        k.knockers[i] = n;
                        self.guardian_slam(k, here, tick);
                    } else {
                        k.knockers[i] = n;
                    }
                    continue;
                }
                let near = seats.iter().filter(|(_, at)| super::mines::chebyshev(*at, here) <= SLAM_REACH).map(|(_, at)| *at).next();
                if let Some(at) = near {
                    if tick >= n.bite {
                        n.windup = tick + SLAM_WINDUP;
                        n.bite = tick + SLAM_EVERY;
                        let (dx, dy) = (at.0 - here.0, at.1 - here.1);
                        if dx.abs() >= dy.abs() && dx != 0 {
                            n.dx = dx.signum() as i8;
                            n.dy = 0;
                        } else if dy != 0 {
                            n.dx = 0;
                            n.dy = dy.signum() as i8;
                        }
                        k.knockers[i] = n;
                        self.sounds.push("boss_rage");
                        continue;
                    }
                }
            }
            let prey = seats.iter().find(|(_, at)| (at.0 - here.0).abs() + (at.1 - here.1).abs() == 1).copied();
            if let Some((who, at)) = prey.filter(|_| n.kind != GUARDIAN) {
                n.dx = (at.0 - here.0) as i8;
                n.dy = (at.1 - here.1) as i8;
                if tick >= n.bite {
                    n.bite = tick + BITE_EVERY;
                    n.bit = tick;
                    k.knockers[i] = n;
                    self.bite(k, who, 1, tick);
                    continue;
                }
                k.knockers[i] = n;
                continue;
            }
            if dist.is_empty() {
                k.knockers[i] = n;
                continue;
            }
            let own = idx(here).map(|j| dist[j]).unwrap_or(u16::MAX);
            let mut order = vec![(i32::from(n.dx), i32::from(n.dy))];
            order.extend([(0, -1), (1, 0), (0, 1), (-1, 0)]);
            let mut best: Option<(u16, (i32, i32))> = None;
            for (dx, dy) in order {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let to = (here.0 + dx, here.1 + dy);
                let Some(j) = idx(to) else { continue };
                let d = dist[j];
                if d == u16::MAX || d >= own {
                    continue;
                }
                if k.knockers.iter().any(|o| o.id != n.id && (i32::from(o.x), i32::from(o.y)) == to) {
                    continue;
                }
                if seats.iter().any(|(_, at)| *at == to) {
                    continue;
                }
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, (dx, dy)));
                }
            }
            if let Some((_, (dx, dy))) = best {
                let to = (here.0 + dx, here.1 + dy);
                let wading = self.caves.cell(to.0, to.1).is_some_and(|c| c.fluid == world::FLUID_WATER && c.amount > 0);
                let base = match n.kind {
                    GUARDIAN => GUARDIAN_STEP,
                    GNASHER => GNASHER_STEP,
                    _ => KNOCKER_STEP,
                };
                let pace = if wading { base * 2 } else { base };
                n.x = to.0 as i16;
                n.y = to.1 as i16;
                n.dx = dx as i8;
                n.dy = dy as i8;
                n.pace = pace;
                n.cool = pace;
            }
            k.knockers[i] = n;
        }
    }

    pub(crate) fn board_cart(&mut self, id: u32) -> bool {
        let Some(seat) = self.caves.seats.get(&id).copied() else { return false };
        let here = (i32::from(seat.x), i32::from(seat.y));
        let Some(k) = self.caves.knock.as_mut() else { return false };
        if k.rails.iter().any(|r| r.ride.is_some_and(|ride| ride.by == id)) {
            return false;
        }
        let Some(r) = k.rails.iter_mut().find(|r| r.ride.is_none() && super::mines::chebyshev(r.cart_cell(), here) <= 1) else { return false };
        r.ride = Some(RailRide { by: id, along: 0, speed: CART_START, downed: 0, struck: false });
        let at = r.cart_cell();
        if let Some(s) = self.caves.seats.get_mut(&id) {
            s.place(at.0, at.1);
            s.cool = 2;
        }
        self.sounds.push("wheel_spin");
        true
    }

    fn run_carts(&mut self, k: &mut Knocking, mask: &[u8], tick: u32) {
        for ri in 0..k.rails.len() {
            let r = k.rails[ri];
            let Some(mut ride) = r.ride else { continue };
            if !self.caves.seats.contains_key(&ride.by) {
                k.rails[ri].ride = None;
                continue;
            }
            let end = u32::from(RAIL_LEN - 1) * 1000;
            let from_cell = ride.along / 1000;
            ride.speed = (ride.speed + CART_GAIN).min(CART_MOST);
            ride.along = (ride.along + ride.speed).min(end);
            let to_cell = ride.along / 1000;
            let idx = |c: u32| if r.far { (RAIL_LEN as u32 - 1 - c) as u8 } else { c as u8 };
            for c in from_cell..=to_cell {
                for at in [r.cell(idx(c)), r.lane(idx(c))] {
                    let Some(i) = k.knocker_at(at) else { continue };
                    let mut n = k.knockers[i];
                    if n.kind == GUARDIAN {
                        if !ride.struck {
                            ride.struck = true;
                            n.hp = n.hp.saturating_sub(CART_ON_GUARDIAN);
                            n.hurt = tick;
                            k.knockers[i] = n;
                            if n.hp == 0 {
                                k.knockers.remove(i);
                                self.knocked_down(k, n, Some(ride.by), tick);
                            }
                        }
                        continue;
                    }
                    k.knockers.remove(i);
                    ride.downed += 1;
                    self.knocked_down(k, n, Some(ride.by), tick);
                }
            }
            let at = r.cell(idx(to_cell));
            if let Some(s) = self.caves.seats.get_mut(&ride.by) {
                s.place(at.0, at.1);
                s.cool = 2;
                s.step_dx = 0;
                s.step_dy = 0;
            }
            if ride.along >= end {
                k.rails[ri].far = !r.far;
                k.rails[ri].ride = None;
                let off = r.lane(idx(to_cell));
                if walkable(&self.caves, mask, off) && k.knocker_at(off).is_none() {
                    if let Some(s) = self.caves.seats.get_mut(&ride.by) {
                        s.place(off.0, off.1);
                    }
                }
                self.caves.burst(tick, at.0, at.1, BURST_CHIP);
                self.sounds.push("wheel_land");
                if ride.downed > 0 {
                    self.seat_notices.push((ride.by, format!("THE CART RAN DOWN {}", ride.downed)));
                }
                continue;
            }
            k.rails[ri].ride = Some(ride);
        }
    }

    fn guardian_slam(&mut self, k: &mut Knocking, at: (i32, i32), tick: u32) {
        let mask = k.mask();
        let hit: Vec<(u32, (i32, i32))> = self
            .caves
            .seats
            .iter()
            .map(|(id, s)| (*id, (i32::from(s.x), i32::from(s.y))))
            .filter(|(_, p)| super::mines::chebyshev(*p, at) <= SLAM_REACH)
            .collect();
        for (who, p) in hit {
            let (dx, dy) = ((p.0 - at.0).signum(), (p.1 - at.1).signum());
            let mut to = p;
            for _ in 0..2 {
                let next = (to.0 + dx, to.1 + dy);
                if (dx, dy) == (0, 0) || !walkable(&self.caves, &mask, next) || k.knocker_at(next).is_some() {
                    break;
                }
                to = next;
            }
            if let Some(mut s) = self.caves.seats.get(&who).copied() {
                s.place(to.0, to.1);
                s.cool = 0;
                s.step_dx = 0;
                s.step_dy = 0;
                self.caves.seats.insert(who, s);
            }
            self.bite(k, who, SLAM_HURT, tick);
        }
        for (dx, dy) in [(2, 0), (-2, 0), (0, 2), (0, -2), (1, 1), (-1, -1), (1, -1), (-1, 1)] {
            self.caves.burst(tick, at.0 + dx, at.1 + dy, BURST_CHIP);
        }
        self.sounds.push("hit_blast");
        self.fx.push(crate::rules::fx::Fx::Shake(12));
    }

    fn bite(&mut self, k: &mut Knocking, who: u32, hurt: u8, tick: u32) {
        if self.caves.seats.get(&who).is_some_and(|s| s.dash > 0) {
            return;
        }
        let grit = k.grit.entry(who).or_insert(GRIT);
        *grit = grit.saturating_sub(hurt);
        k.bitten.insert(who, tick);
        self.sounds.push(if hurt >= 2 { "knight_hit_big" } else { "knight_hit" });
        self.fx.push(crate::rules::fx::Fx::Shake(4));
        if *grit > 0 {
            return;
        }
        k.grit.remove(&who);
        k.bitten.remove(&who);
        if let Some(mut seat) = self.caves.seats.get(&who).copied() {
            for n in seat.haul.iter_mut() {
                *n /= 2;
            }
            self.caves.seats.insert(who, seat);
        }
        let depth = self.caves.depth;
        self.caves.moves.push((who, depth.saturating_sub(1)));
        self.seat_notices.push((who, "THE KNOCKERS DRIVE YOU UP THE LADDER: HALF THE PACK SPILT".into()));
        let name = self.players.get(&who).map(|h| h.shown_name().to_uppercase()).unwrap_or_else(|| "A KNIGHT".into());
        let others: Vec<u32> = self.caves.seats.keys().copied().filter(|id| *id != who).collect();
        for p in others {
            self.seat_notices.push((p, format!("{name} IS DRIVEN UP THE LADDER")));
        }
    }

    fn knocked_down(&mut self, k: &mut Knocking, n: Knocker, by: Option<u32>, tick: u32) {
        let before = k.earned();
        k.kills = k.kills.saturating_add(1);
        self.caves.burst(tick, n.x.into(), n.y.into(), BURST_CRUMBLE);
        self.sounds.push("kill");
        if let Some(id) = by {
            let owed = k.pay.entry(id).or_insert(0);
            *owed = owed.saturating_add(KILL_MAGIC);
        }
        if n.kind == GUARDIAN {
            k.felled = true;
            for r in 0..4 {
                self.caves.burst(tick + r * 4, i32::from(n.x) + (r as i32 % 2), n.y.into(), BURST_BLAST);
            }
            self.fx.push(crate::rules::fx::Fx::Shake(18));
            self.sounds.push("boss_death");
            let ids: Vec<u32> = self.caves.seats.keys().copied().collect();
            for p in ids {
                self.seat_notices.push((p, "THE OLD KNOCKER FALLS".into()));
            }
            if let Some(id) = by.or_else(|| self.caves.seats.keys().next().copied()) {
                self.honour("knock:guardian", "THE OLD KNOCKER FELLED".into(), id);
            }
        }
        if k.earned() > before && !k.guardian_came {
            self.sounds.push("rung_up");
            let ids: Vec<u32> = self.caves.seats.keys().copied().collect();
            for p in &ids {
                let g = k.grit.entry(*p).or_insert(GRIT);
                *g = (*g + PIECE_MENDS).min(GRIT);
            }
            for p in ids {
                self.seat_notices.push((p, "A PIECE OF THE DARK: FACE IT, HOLD E".into()));
            }
        }
    }

    pub(crate) fn knock_strike(&mut self, id: u32, seat: &Seat, at: (i32, i32)) -> bool {
        let Some(k) = self.caves.knock.as_ref() else { return false };
        let here = (i32::from(seat.x), i32::from(seat.y));
        let (dx, dy) = (at.0 - here.0, at.1 - here.1);
        let arc = [at, (at.0 + dy, at.1 + dx), (at.0 - dy, at.1 - dx)];
        if !arc.iter().any(|c| k.knocker_at(*c).is_some()) {
            return false;
        }
        for (n, c) in arc.into_iter().enumerate() {
            self.strike_one(id, seat, c, (dx, dy), n == 0);
        }
        true
    }

    fn strike_one(&mut self, id: u32, seat: &Seat, at: (i32, i32), (dx, dy): (i32, i32), aimed: bool) {
        let Some(mut k) = self.caves.knock.take() else { return };
        let tick = self.tick as u32;
        let Some(i) = k.knocker_at(at) else {
            self.caves.knock = Some(k);
            return;
        };
        let tier = seat.tool_tier();
        let hurt = 1 + u8::from(tier >= 3) + u8::from(tier >= 6);
        let mut n = k.knockers[i];
        n.hp = n.hp.saturating_sub(hurt);
        n.hurt = tick;
        if aimed {
            self.sounds.push("hit_axe");
        }
        if n.hp == 0 {
            k.knockers.remove(i);
            self.knocked_down(&mut k, n, Some(id), tick);
        } else if n.kind == GUARDIAN {
            k.knockers[i] = n;
        } else {
            let back = (at.0 + dx, at.1 + dy);
            let mask = k.mask();
            if walkable(&self.caves, &mask, back) && k.knocker_at(back).is_none() {
                n.x = back.0 as i16;
                n.y = back.1 as i16;
                n.dx = dx as i8;
                n.dy = dy as i8;
                n.pace = 4;
                n.cool = 4;
            }
            n.bite = n.bite.max(tick + BITE_EVERY / 2);
            k.knockers[i] = n;
        }
        self.caves.knock = Some(k);
    }

    pub(crate) fn knock_bolt(&mut self, id: u32, pack: &mut world::Pack, from: (i32, i32), (dx, dy): (i32, i32)) -> bool {
        let Some(mut k) = self.caves.knock.take() else { return false };
        let tick = self.tick as u32;
        let mask = k.mask();
        let mut hit = None;
        let mut end = from;
        for r in 1..=BOLT_REACH {
            let at = (from.0 + dx * r, from.1 + dy * r);
            if idx(at).is_none_or(|i| mask[i] == 0) || self.caves.cell(at.0, at.1).is_none_or(|c| !c.open()) {
                break;
            }
            end = at;
            if let Some(i) = k.knocker_at(at) {
                hit = Some(i);
                break;
            }
        }
        let Some(i) = hit else {
            self.caves.knock = Some(k);
            return false;
        };
        if pack.magic < BOLT_COST {
            self.knock_say(id, "NO MAGIC: KNOCK ONE DOWN FOR MORE".into(), 150);
            self.caves.knock = Some(k);
            return true;
        }
        pack.magic -= BOLT_COST;
        k.bolts.push(Bolt { at: tick, from: (from.0 as i16, from.1 as i16), to: (end.0 as i16, end.1 as i16) });
        let mut n = k.knockers[i];
        n.hp = n.hp.saturating_sub(BOLT_HURT);
        n.hurt = tick;
        self.sounds.push("shot_arcane");
        self.sounds.push("hit_magic");
        self.fx.push(crate::rules::fx::Fx::Shake(3));
        if n.hp == 0 {
            k.knockers.remove(i);
            self.knocked_down(&mut k, n, Some(id), tick);
        } else {
            k.knockers[i] = n;
        }
        self.caves.knock = Some(k);
        true
    }

    pub(crate) fn knock_blast(&mut self, at: (i32, i32), by: u32) {
        let Some(mut k) = self.caves.knock.take() else { return };
        let tick = self.tick as u32;
        let reach = super::charges::REACH + 1;
        let mut gone = Vec::new();
        let mut kept = Vec::new();
        for mut n in k.knockers.iter().copied() {
            if super::mines::chebyshev((n.x.into(), n.y.into()), at) > reach {
                kept.push(n);
            } else if n.kind == GUARDIAN && n.hp > BLAST_ON_GUARDIAN {
                n.hp -= BLAST_ON_GUARDIAN;
                n.hurt = tick;
                kept.push(n);
            } else {
                gone.push(n);
            }
        }
        k.knockers = kept;
        let who = self.caves.seats.contains_key(&by).then_some(by);
        for n in gone {
            self.knocked_down(&mut k, n, who, tick);
        }
        let stilled = k.felled;
        self.caves.knock = Some(k);
        if stilled {
            self.still_knocking();
        }
    }

    pub(crate) fn knock_holds(&mut self, at: (i32, i32)) -> bool {
        let Some(k) = self.caves.knock.as_ref() else { return false };
        let mask = k.mask();
        if idx(at).is_some_and(|i| mask[i] != 0) {
            return false;
        }
        let tick = self.tick as u32;
        self.caves.burst(tick, at.0, at.1, BURST_CHIP);
        self.sounds.push("rock_land");
        true
    }

    pub(crate) fn work_offer(&mut self, id: u32, input: &Input) -> bool {
        let Some(k) = self.caves.knock.as_ref() else { return false };
        let here = self.caves.seats.get(&id).map(|s| (i32::from(s.x), i32::from(s.y)));
        if let Some(c) = here.and_then(|at| k.chest_by(at)) {
            let was = self.caves.interact_down.get(&id).copied().unwrap_or(false);
            self.caves.interact_down.insert(id, input.interact);
            if input.interact && !was {
                self.open_chest(c, Some(id));
            }
            return true;
        }
        if let Some(mi) = here.and_then(|at| k.mouth_by(at)) {
            let was = self.caves.interact_down.get(&id).copied().unwrap_or(false);
            self.caves.interact_down.insert(id, input.interact);
            if input.interact {
                if self.caves.hold_tick(id) == super::BUILD_HOLD {
                    self.stop_mouth(id, mi);
                }
            } else {
                self.caves.build_hold.remove(&id);
                let _ = was;
            }
            return true;
        }
        let Some(offer) = k.offer(self.caves.seed, self.caves.depth) else { return false };
        let looking = usize::from(k.looking.get(&id).copied().unwrap_or(0)) % 3;
        let was = self.caves.interact_down.get(&id).copied().unwrap_or(false);
        self.caves.interact_down.insert(id, input.interact);
        if input.interact && !was {
            let tick = self.tick as u32;
            let seat = self.caves.seats.get(&id).copied();
            if let Some(k) = self.caves.knock.as_mut() {
                let open = seat.is_some_and(|s| k.scroll_up(&k.mask(), &s, offer[looking], id, tick));
                if !open {
                    k.unfolded.insert(id);
                }
                k.asked.insert(id, tick);
            }
        }
        if input.interact {
            if self.caves.hold_tick(id) == super::BUILD_HOLD {
                self.lay_offered(id, offer[looking]);
            }
            return true;
        }
        let held = self.caves.build_hold.remove(&id).unwrap_or(0);
        let unfolding = self.caves.knock.as_mut().is_some_and(|k| k.unfolded.remove(&id));
        if was && held < super::BUILD_HOLD && !unfolding {
            if let Some(k) = self.caves.knock.as_mut() {
                let at = k.looking.entry(id).or_insert(0);
                *at = (*at + 1) % 3;
                self.sounds.push("hit");
            }
        }
        true
    }

    pub fn rock_carried(seat: &Seat) -> u8 {
        (0..strata::GOODS.len()).filter(|&j| !strata::is_ore(strata::GOODS[j])).map(|j| seat.haul[j]).fold(0u8, |a, n| a.saturating_add(n))
    }

    fn stop_mouth(&mut self, id: u32, mi: usize) {
        let Some(mut seat) = self.caves.seats.get(&id).copied() else { return };
        if Self::rock_carried(&seat) < STOP_STONE {
            self.knock_say(id, format!("A MOUTH IS STOPPED WITH {STOP_STONE} ROCK FROM THE PACK: DIG SOME"), 150);
            self.sounds.push("rock_land");
            return;
        }
        let mut left = STOP_STONE;
        for j in 0..strata::GOODS.len() {
            if left == 0 {
                break;
            }
            if strata::is_ore(strata::GOODS[j]) {
                continue;
            }
            let take = seat.haul[j].min(left);
            seat.haul[j] -= take;
            left -= take;
        }
        self.caves.seats.insert(id, seat);
        let tick = self.tick as u32;
        let Some(k) = self.caves.knock.as_mut() else { return };
        let Some(m) = k.mouths.get_mut(mi) else { return };
        m.stopped = STOP_HOLDS;
        let at = (i32::from(m.x), i32::from(m.y));
        self.caves.burst(tick, at.0, at.1, BURST_CRUMBLE);
        self.sounds.push("wall_up");
        self.seat_notices.push((id, format!("THE MOUTH IS STOPPED · IT HOLDS {STOP_HOLDS} KNOCKS")));
    }

    pub(crate) fn lay_offered(&mut self, id: u32, piece: Piece) {
        let Some(seat) = self.caves.seats.get(&id).copied() else { return };
        let Some(mut k) = self.caves.knock.take() else { return };
        let mask = k.mask();
        let laid = match k.place(&mask, &seat, piece) {
            Ok(laid) => laid,
            Err(why) => {
                self.knock_say(id, why.into(), 90);
                self.sounds.push("rock_land");
                self.caves.knock = Some(k);
                return;
            }
        };
        let tick = self.tick as u32;
        k.laid.push(laid);
        k.looking.clear();
        self.caves.break_open(&laid, tick);
        if piece == Piece::Rail {
            let start = laid.at(1, 0);
            k.rails.push(Rail { x: start.0 as i16, y: start.1 as i16, dir: laid.dir, far: false, ride: None });
        }
        if let Some((f, s)) = piece.chest(&laid) {
            let at = laid.at(f, s);
            if inside(at) {
                k.chests.push(Chest { x: at.0 as i16, y: at.1 as i16, opened: 0 });
            }
        }
        let first = tick + SPAWN_EVERY[k.tier()] / 2;
        k.open_mouths(&laid, first);
        if piece == Piece::Powder {
            self.home.strata.charges = (self.home.strata.charges + CACHE_CHARGES).min(super::charges::CARRY_MOST);
            self.home.strata.rev += 1;
        }
        self.caves.knock = Some(k);
        self.sounds.push("crack_open");
        self.fx.push(crate::rules::fx::Fx::Shake(8));
        let name = self.players.get(&id).map(|h| h.shown_name().to_uppercase()).unwrap_or_else(|| "A KNIGHT".into());
        let line = format!("{} BROKEN OPEN BY {name}", piece.name());
        let ids: Vec<u32> = self.caves.seats.keys().copied().collect();
        for p in ids {
            self.seat_notices.push((p, line.clone()));
        }
        if piece == Piece::Powder {
            self.seat_notices.push((id, format!("+{CACHE_CHARGES} CHARGES OF POWDER")));
        }
    }

    pub(crate) fn open_chest(&mut self, c: usize, by: Option<u32>) {
        let tick = self.tick as u32;
        let depth = self.caves.depth;
        let seed = self.caves.seed;
        let Some(chest) = self.caves.knock.as_mut().and_then(|k| k.chests.get_mut(c)) else { return };
        if chest.opened != 0 {
            return;
        }
        chest.opened = tick.max(1);
        let at = (i32::from(chest.x), i32::from(chest.y));
        let roll = hash(at.0 * 31 + i32::from(depth), at.1, seed ^ 0x6c6f);
        let mut said: Vec<String> = Vec::new();
        if let Some((_, good)) = self.caves.stratum().as_deref().and_then(best_ore) {
            self.scatter(at, &[(good, CHEST_ORE)]);
            said.push(format!("{CHEST_ORE} {}", super::good_name(good)));
        }
        if !self.home.industry.is_empty() {
            let took = self.home.industry.receive(crate::kingdom::catalog(), "coin", CHEST_COIN);
            if took > 0 {
                said.push(format!("{took} COIN"));
            }
        }
        if roll % 3 == 0 {
            self.home.strata.charges = (self.home.strata.charges + 1).min(super::charges::CARRY_MOST);
            said.push("A CHARGE".into());
        }
        if roll % 6 == 1 {
            let crit = strata::CRITICALS[(roll as usize / 6) % strata::CRITICALS.len()];
            *self.home.strata.vault.entry(crit.id().to_string()).or_default() += CHEST_CRITICAL;
            said.push(format!("{CHEST_CRITICAL} {}", super::good_name(crit.id())));
            self.cues.push(format!("cave-critical:{}", crit.id()));
        }
        self.home.strata.rev += 1;
        self.caves.burst(tick, at.0, at.1, BURST_CHIP);
        self.sounds.push("chest_open");
        self.sounds.push("gold");
        let line = format!("THE CHEST HELD {}", said.join(" · "));
        let ids: Vec<u32> = self.caves.seats.keys().copied().collect();
        for p in ids {
            self.seat_notices.push((p, line.clone()));
        }
        if let Some(id) = by {
            self.honour("knock:chest", "A KNOCKERS' CHEST OPENED".into(), id);
        }
    }

    fn still_knocking(&mut self) {
        let shut: Vec<usize> = self.caves.knock.as_ref().map(|k| (0..k.chests.len()).filter(|i| k.chests[*i].opened == 0).collect()).unwrap_or_default();
        for c in shut {
            self.open_chest(c, None);
        }
        let Some(k) = self.caves.knock.take() else { return };
        let tick = self.tick as u32;
        for n in &k.knockers {
            self.caves.burst(tick, n.x.into(), n.y.into(), BURST_CRUMBLE);
        }
        self.home.strata.knock_best = self.home.strata.knock_best.max(k.floor());
        let took = tick.saturating_sub(k.began);
        if let Some(f) = &k.following {
            let line = if took <= f.ticks {
                format!("STILLED IN {} · {} TOOK {} · BEATEN", clock(took), f.by, clock(f.ticks))
            } else {
                format!("STILLED IN {} · {} TOOK {} · NOT BEATEN YET", clock(took), f.by, clock(f.ticks))
            };
            let ids: Vec<u32> = self.caves.seats.keys().copied().collect();
            for p in ids {
                self.seat_notices.push((p, line.clone()));
            }
        } else {
            let who = self.players.get(&k.by).map(|h| if h.name.trim().is_empty() { h.shown_name() } else { h.name.clone() }.to_uppercase()).unwrap_or_else(|| "A KNIGHT".into());
            let plan = super::plans::Plan::of(&k, &who, self.caves.depth, tick);
            let ids: Vec<u32> = self.caves.seats.keys().copied().collect();
            for p in ids {
                self.seat_notices.push((p, format!("KEPT AS {}: OTHERS CAN FOLLOW IT", plan.name)));
            }
            self.caves.exports.push(plan);
        }
        if self.caves.depth < strata::DEEPEST {
            let landing = self.caves.ground().landing();
            let mask = k.mask();
            let spot = self.caves.spot_near(&k, &mask, (landing.0 + 3, landing.1));
            if spot != landing {
                self.caves.cage = Some(Cage { x: spot.0 as i16, y: spot.1 as i16, floor: k.floor() + 1 });
                let ids: Vec<u32> = self.caves.seats.keys().copied().collect();
                for p in ids {
                    self.seat_notices.push((p, format!("A CAGE HANGS IN THE CHAMBER · STAND IN IT FOR FLOOR {}", k.floor() + 1)));
                }
            }
        }
        let depth = self.caves.depth;
        let chamber = k.laid.first().map(|l| (i32::from(l.x), i32::from(l.y))).unwrap_or(self.caves.ground().landing());
        let hoard = 8 + u32::from(depth / 5).min(16);
        if let Some((_, good)) = self.caves.stratum().as_deref().and_then(best_ore) {
            self.scatter(chamber, &[(good, hoard)]);
        }
        self.home.strata.charges = (self.home.strata.charges + PRIZE).min(super::charges::CARRY_MOST);
        self.home.strata.rev += 1;
        self.sounds.push("level_up");
        self.fx.push(crate::rules::fx::Fx::Shake(12));
        let ids: Vec<u32> = self.caves.seats.keys().copied().collect();
        for p in &ids {
            self.seat_notices.push((*p, format!("THE KNOCKING STOPS · THEIR HOARD LIES IN THE CHAMBER · {PRIZE} CHARGES")));
        }
        let who = if ids.contains(&k.by) { k.by } else { ids.first().copied().unwrap_or(k.by) };
        self.honour("knock", "A KNOCKING STILLED".into(), who);
    }

    pub(crate) fn quiet_knockings(&mut self) {
        let quiet: Vec<u16> = self.caves.deep.iter().filter(|(_, f)| f.knock.is_some() && f.seats.is_empty()).map(|(d, _)| *d).collect();
        for d in quiet {
            let floor = self.caves.deep.get_mut(&d).and_then(|f| f.knock.take()).map_or(1, |k| k.floor());
            let above = d - 1;
            let field = if above == 0 { Some(&mut self.caves) } else { self.caves.deep.get_mut(&above) };
            let hauled = match field {
                Some(f) if f.cage.is_some_and(|c| c.floor == floor) => {
                    f.cage = None;
                    f.cage_hold.clear();
                    true
                }
                _ => false,
            };
            let line = if hauled {
                self.sounds.push("rock_land");
                format!("THE CAGE IS HAULED UP · THE RUN ENDS ON FLOOR {floor}")
            } else {
                format!("THE KNOCKING ON LAYER {d} GOES QUIET: THE DARK KEEPS ITS HOARD")
            };
            let ids: Vec<u32> = self.players.keys().copied().collect();
            for p in ids {
                self.seat_notices.push((p, line.clone()));
            }
        }
    }
}
