//! The living land (docs/ECOLOGY.md): the hillside cut into glades, each with a
//! vitality the land gives back by: its grass and flowers, how many animals
//! live in it, how fast its bushes grow back, and (to come) the herbs, honey
//! and mana gathered from it. Felling more of a wood than grows back, building
//! over it and harm done to its animals lower a glade; time left alone heals
//! it; and a glade drifts toward its neighbours, so a harm spreads slowly, the
//! nature dying round it, and so does a healing.
//!
//! Kept by the rules (saved and sent), integer, worked once every
//! `EVERY` ticks, nothing random.

use super::*;
use serde::{Deserialize, Serialize};

pub const GLADE: i32 = 16;
pub const COLS: i32 = crate::world::map::MAP_W / GLADE;
pub const ROWS: i32 = crate::world::map::MAP_H / GLADE;
const _: () = assert!(COLS * ROWS <= 256);
pub const FULL: u16 = 1000;
pub const REST: u16 = 760;
pub const UNTOUCHED: u16 = 870;
pub const FADING: u16 = 420;
pub const DYING: u16 = 180;
pub const THRIVING: u16 = 820;
pub const EVERY: u64 = 5 * HZ as u64;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Land {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub vitality: Vec<u16>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub trust: Vec<u8>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub herds: Vec<[u8; 2]>,
    #[serde(default, skip_serializing_if = "crate::rules::runtime_state::omit", deserialize_with = "crate::rules::runtime_state::transient")]
    pub heard: BTreeMap<u32, u8>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub quarry: Vec<Quarry>,
    #[serde(skip_serializing_if = "is_zero_u16")]
    pub next_quarry: u16,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gifts: Vec<Gift>,
    #[serde(default, skip_serializing_if = "crate::rules::runtime_state::omit", deserialize_with = "crate::rules::runtime_state::transient")]
    pub startled: std::collections::BTreeSet<u32>,
    #[serde(default, skip_serializing_if = "crate::rules::runtime_state::omit", deserialize_with = "crate::rules::runtime_state::transient")]
    pub stood: BTreeMap<u32, (i32, i32)>,
    #[serde(default, skip_serializing_if = "crate::rules::runtime_state::omit", deserialize_with = "crate::rules::runtime_state::transient")]
    pub told: BTreeMap<u32, u8>,
}

pub const AREAS: usize = 12;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Species {
    Deer,
    Rabbit,
}
pub const SPECIES: [Species; 2] = [Species::Deer, Species::Rabbit];
pub const TOO_MANY: u8 = 130;
pub const HERD_EVERY: u64 = 12;

impl Species {
    pub fn plural(self) -> &'static str {
        match self {
            Species::Deer => "DEER",
            Species::Rabbit => "RABBITS",
        }
    }
}

pub fn area_of(x: i32, y: i32) -> usize {
    if let Some(w) = super::timber::hill_wood_of(x, y) {
        return w;
    }
    for (w, r) in crate::kingdom::hillside::WOODS.iter().enumerate() {
        if x >= i32::from(r.0) - 2 && x <= i32::from(r.2) + 2 && y >= i32::from(r.1) - 2 && y <= i32::from(r.3) + 2 {
            return w;
        }
    }
    area_of_meadow((x, y))
}

pub fn glade_area(gx: i32, gy: i32) -> usize {
    static AREAS_OF: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let all = AREAS_OF.get_or_init(|| {
        let mut out = Vec::with_capacity((COLS * ROWS) as usize);
        for gy in 0..ROWS {
            for gx in 0..COLS {
                let mut n = [0i32; 4];
                for y in gy * GLADE..gy * GLADE + GLADE {
                    for x in gx * GLADE..gx * GLADE + GLADE {
                        if let Some(w) = super::timber::hill_wood_of(x, y) {
                            n[w] += 1;
                        }
                    }
                }
                let best = (0..4).max_by_key(|&w| n[w]).unwrap_or(0);
                out.push(if n[best] * 4 >= GLADE * GLADE / 4 { best as u8 } else { area_of_meadow((gx * GLADE + GLADE / 2, gy * GLADE + GLADE / 2)) as u8 });
            }
        }
        out
    });
    all.get((gy * COLS + gx) as usize).map_or(4, |&a| usize::from(a))
}

pub fn area_name(area: usize) -> String {
    const WAYS: [&str; 8] = ["EAST", "SOUTH-EAST", "SOUTH", "SOUTH-WEST", "WEST", "NORTH-WEST", "NORTH", "NORTH-EAST"];
    if area < 4 {
        let w = crate::kingdom::hillside::WOODS[area];
        let mid = ((i32::from(w.0) + i32::from(w.2)) / 2, (i32::from(w.1) + i32::from(w.3)) / 2);
        let way = WAYS[(area_of_meadow(mid) - 4) % 8];
        format!("THE {way} WOOD")
    } else {
        format!("THE {} MEADOWS", WAYS[area - 4])
    }
}

fn area_of_meadow((x, y): (i32, i32)) -> usize {
    let keep = crate::kingdom::hillside::KEEP_CENTRE;
    let (dx, dy) = (x - i32::from(keep.0), y - i32::from(keep.1));
    let a = (dy as f32).atan2(dx as f32).to_degrees();
    4 + (((a + 22.5).rem_euclid(360.0)) / 45.0) as usize % 8
}

pub const QUARRY_MOST: usize = 6;
pub const CULL: u8 = 12;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quarry {
    pub id: u16,
    pub species: Species,
    pub area: u8,
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub fleeing: bool,
    #[serde(default)]
    pub east: bool,
    #[serde(default)]
    pub leaving: bool,
}

pub const TRUST_START: u8 = 30;
pub const TRUST_GIFTS: u8 = 60;
pub const GIFTS_MOST: usize = 32;
pub const GIFT_LASTS: u64 = 600 * HZ as u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gift {
    pub glade: u8,
    pub kind: GiftKind,
    pub left: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GiftKind {
    Antler,
    Feather,
}

impl GiftKind {
    pub fn good(self) -> &'static str {
        match self {
            GiftKind::Antler => "antler",
            GiftKind::Feather => "feather",
        }
    }
    pub fn words(self) -> &'static str {
        match self {
            GiftKind::Antler => "A SHED ANTLER",
            GiftKind::Feather => "A FEATHER",
        }
    }
}

impl Gift {
    pub fn at(&self) -> (i32, i32) {
        let (gx, gy) = (i32::from(self.glade) % COLS, i32::from(self.glade) / COLS);
        let h = crate::ink::hash(gx, gy, (self.left as u32) ^ 0x61f7 ^ self.kind as u32);
        (gx * GLADE + 2 + (h % 12) as i32, gy * GLADE + 2 + ((h >> 4) % 12) as i32)
    }
}

fn is_zero_u16(n: &u16) -> bool {
    *n == 0
}

pub fn glade_of(x: i32, y: i32) -> Option<usize> {
    let (gx, gy) = (x.div_euclid(GLADE), y.div_euclid(GLADE));
    ((0..COLS).contains(&gx) && (0..ROWS).contains(&gy)).then(|| (gy * COLS + gx) as usize)
}

impl Land {
    pub fn is_empty(&self) -> bool {
        self.vitality.is_empty()
    }

    pub fn valid(&self) -> bool {
        let n = (COLS * ROWS) as usize;
        (self.vitality.is_empty() || self.vitality.len() == n)
            && self.vitality.iter().all(|&v| v <= FULL)
            && (self.trust.is_empty() || self.trust.len() == n)
            && self.trust.iter().all(|&t| t <= 100)
            && self.gifts.len() <= GIFTS_MOST
            && self.gifts.iter().all(|g| usize::from(g.glade) < n)
            && self.told.len() <= crate::rules::MAX_PLAYERS as usize
            && self.stood.len() <= crate::rules::MAX_PLAYERS as usize
            && self.startled.len() <= crate::rules::MAX_PLAYERS as usize
            && self.heard.len() <= crate::rules::MAX_PLAYERS as usize
            && self.quarry.len() <= QUARRY_MOST
            && self.quarry.iter().all(|q| usize::from(q.area) < AREAS && q.x.is_finite() && q.y.is_finite())
            && self.herds.iter().all(|h| h.iter().all(|&n| n <= 200))
            && (self.herds.is_empty() || self.herds.len() == AREAS)
    }

    pub fn herd(&self, area: usize, s: Species) -> u8 {
        self.herds.get(area).map_or(100, |h| h[s as usize])
    }

    pub fn too_many(&self, area: usize) -> Option<Species> {
        SPECIES.into_iter().filter(|&s| self.herd(area, s) > TOO_MANY).max_by_key(|&s| self.herd(area, s))
    }

    fn herds_grid(&mut self) -> &mut Vec<[u8; 2]> {
        if self.herds.is_empty() {
            self.herds = vec![[100; 2]; AREAS];
        }
        &mut self.herds
    }

    pub fn trust_at(&self, x: i32, y: i32) -> u8 {
        glade_of(x, y).and_then(|g| self.trust.get(g).copied()).unwrap_or(TRUST_START)
    }

    fn trust_grid(&mut self) -> &mut Vec<u8> {
        if self.trust.is_empty() {
            self.trust = vec![TRUST_START; (COLS * ROWS) as usize];
        }
        &mut self.trust
    }

    pub fn sway(&mut self, x: i32, y: i32, by: i8) {
        let Some(g) = glade_of(x, y) else { return };
        let t = &mut self.trust_grid()[g];
        *t = (i16::from(*t) + i16::from(by)).clamp(0, 100) as u8;
    }

    pub fn at(&self, x: i32, y: i32) -> u16 {
        glade_of(x, y).and_then(|g| self.vitality.get(g).copied()).unwrap_or(REST)
    }

    /// What land no one has ever worked reads: the blank-slate realm starts
    /// with an empty grid, and that virgin country is `UNTOUCHED`, so the
    /// living land (`render::overworld::ambient::dressing`) blooms in full
    /// on it and thins only where something has really been built or felled.
    /// The old realm's resting land is `REST`.
    pub fn resting() -> u16 {
        if crate::world::plan::tabula() {
            UNTOUCHED
        } else {
            REST
        }
    }

    pub fn smooth(&self, x: i32, y: i32) -> u16 {
        if self.vitality.is_empty() {
            return Self::resting();
        }
        let (fx, fy) = ((x as f32 + 0.5) / GLADE as f32 - 0.5, (y as f32 + 0.5) / GLADE as f32 - 0.5);
        let (gx, gy) = (fx.floor() as i32, fy.floor() as i32);
        let (ax, ay) = (fx - gx as f32, fy - gy as f32);
        let v = |gx: i32, gy: i32| -> f32 {
            let (gx, gy) = (gx.clamp(0, COLS - 1), gy.clamp(0, ROWS - 1));
            f32::from(self.vitality[(gy * COLS + gx) as usize])
        };
        let top = v(gx, gy) * (1.0 - ax) + v(gx + 1, gy) * ax;
        let bottom = v(gx, gy + 1) * (1.0 - ax) + v(gx + 1, gy + 1) * ax;
        (top * (1.0 - ay) + bottom * ay).round() as u16
    }

    fn grid(&mut self) -> &mut Vec<u16> {
        if self.vitality.is_empty() {
            self.vitality = vec![REST; (COLS * ROWS) as usize];
        }
        &mut self.vitality
    }

    pub fn harm(&mut self, x: i32, y: i32, amount: u16) {
        let Some(g) = glade_of(x, y) else { return };
        let (gx, gy) = ((g as i32) % COLS, (g as i32) / COLS);
        let grid = self.grid();
        grid[g] = grid[g].saturating_sub(amount);
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (nx, ny) = (gx + dx, gy + dy);
            if (0..COLS).contains(&nx) && (0..ROWS).contains(&ny) {
                let n = (ny * COLS + nx) as usize;
                grid[n] = grid[n].saturating_sub(amount / 4);
            }
        }
    }

    pub fn work(&mut self, ceiling: &dyn Fn(i32, i32) -> u16) {
        self.work_with(ceiling, &|_, _| false);
    }

    pub fn work_with(&mut self, ceiling: &dyn Fn(i32, i32) -> u16, rested: &dyn Fn(i32, i32) -> bool) {
        let grid = self.grid();
        let mut next = grid.clone();
        for gy in 0..ROWS {
            for gx in 0..COLS {
                let g = (gy * COLS + gx) as usize;
                let (v, cap) = (i32::from(grid[g]), i32::from(ceiling(gx, gy)));
                let heal = if rested(gx, gy) { 20 } else { 40 };
                let moved = if v < cap { v + ((cap - v) / heal).max(1) } else { v - ((v - cap) / 8).max(i32::from(v > cap)) };
                let mut sum = 0i32;
                let mut n = 0i32;
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (nx, ny) = (gx + dx, gy + dy);
                    if (0..COLS).contains(&nx) && (0..ROWS).contains(&ny) {
                        sum += i32::from(grid[(ny * COLS + nx) as usize]);
                        n += 1;
                    }
                }
                let mean = if n > 0 { sum / n } else { moved };
                next[g] = (moved + (mean - moved) / 32).clamp(0, i32::from(FULL)) as u16;
            }
        }
        *grid = next;
    }
}

impl Run {
    pub(super) fn tick_land(&mut self, inputs: &BTreeMap<u32, Input>) {
        if !self.hill_world() {
            return;
        }
        self.note_startles(inputs);
        self.tend_quarry();
        self.first_snow();
        if !self.tick.is_multiple_of(EVERY) {
            return;
        }
        let ceilings = self.ceilings();
        let rested = self.rested_glades();
        self.kingdom.land.work_with(&|gx, gy| ceilings[(gy * COLS + gx) as usize], &|gx, gy| rested[(gy * COLS + gx) as usize]);
        self.tend_trust();
        self.ripen_gifts();
        if (self.tick / EVERY).is_multiple_of(HERD_EVERY) {
            self.tend_herds();
        }
        self.tell_the_land();
    }

    fn first_snow(&mut self) {
        use crate::world::weather::{season_at, spell, Season, Weather, EASE, SPELL};
        if self.tick % SPELL != EASE / 2 {
            return;
        }
        let k = self.tick / SPELL;
        let winter = |j: u64| season_at(j * SPELL + SPELL / 2) == Season::Winter;
        if spell(k, self.seed) != Weather::Snow || !winter(k) {
            return;
        }
        let mut j = k;
        while j > 0 {
            j -= 1;
            if !winter(j) {
                break;
            }
            if spell(j, self.seed) == Weather::Snow {
                return;
            }
        }
        self.notices.push("THE FIRST SNOW OF WINTER: THE LAND RESTS, AND HEALS WHERE IT IS LEFT ALONE".into());
    }

    pub(crate) fn rested_glades(&self) -> Vec<bool> {
        use crate::world::weather::{season_at, Season};
        let n = (COLS * ROWS) as usize;
        if season_at(self.tick) != Season::Winter {
            return vec![false; n];
        }
        let mut rested = vec![true; n];
        let woods = &self.kingdom.woods;
        for &(x, y) in woods.bushes.keys() {
            if let Some(g) = glade_of(i32::from(x), i32::from(y)) {
                rested[g] = false;
            }
        }
        for s in woods.stumps.iter().filter(|s| self.tick.saturating_sub(s.fell) < 180 * u64::from(HZ)) {
            if let Some(g) = glade_of(i32::from(s.at.0), i32::from(s.at.1)) {
                rested[g] = false;
            }
        }
        rested
    }

    #[cfg(test)]
    pub(crate) fn tend_herds_for_test(&mut self) {
        self.tend_herds();
    }

    fn tend_herds(&mut self) {
        let turn = (self.tick / EVERY / HERD_EVERY) as u32;
        let mut sum = [0u32; AREAS];
        let mut n = [0u32; AREAS];
        for gy in 0..ROWS {
            for gx in 0..COLS {
                let a = glade_area(gx, gy);
                sum[a] += u32::from(self.kingdom.land.at(gx * GLADE, gy * GLADE));
                n[a] += 1;
            }
        }
        let herds = self.kingdom.land.herds_grid();
        for (a, h) in herds.iter_mut().enumerate() {
            let land = if n[a] > 0 { sum[a] / n[a] } else { u32::from(REST) };
            let carry = (land * 100 / u32::from(REST)).clamp(10, 120) as i32;
            for s in SPECIES {
                let v = i32::from(h[s as usize]);
                let next = if v < carry { v + 2 } else if v > carry { v - 1 } else { v };
                h[s as usize] = next.clamp(0, 200) as u8;
            }
        }
        let roll = crate::ink::hash(turn as i32, 0, 0x7e1f);
        if roll % 15 == 0 {
            let a = (roll >> 4) as usize % AREAS;
            let s = SPECIES[(roll >> 9) as usize % SPECIES.len()];
            if !(s == Species::Rabbit && a < 4) {
                let h = &mut self.kingdom.land.herds_grid()[a];
                h[s as usize] = h[s as usize].max(150 + (roll >> 12) as u8 % 30);
            }
        }
    }

    fn quarry_ground(&self, x: i32, y: i32) -> bool {
        use crate::kingdom::hillside as hs;
        let keep = (i32::from(hs::KEEP_CENTRE.0), i32::from(hs::KEEP_CENTRE.1));
        let t = (x as i16, y as i16);
        self.room().tile(x, y) == Tile::Floor
            && !self.home.industry.roads.contains(&t)
            && (x - keep.0).abs().max((y - keep.1).abs()) >= 16
            && !hs::CAMP_GROUNDS.iter().any(|&g| hs::in_rect(t, g))
    }

    fn tend_quarry(&mut self) {
        let tick = self.tick;
        let knights: Vec<(u32, f32, f32)> = self.players.iter().filter(|(id, h)| h.hp > 0 && !h.absent && !h.away && !self.caves.inside(**id)).map(|(&id, h)| (id, h.x, h.y)).collect();
        let any_over = knights.iter().any(|&(_, x, y)| self.kingdom.land.too_many(area_of((x / TILE_UNITS) as i32, (y / TILE_UNITS) as i32)).is_some());
        if self.kingdom.land.quarry.is_empty() && !any_over {
            return;
        }
        let near_any = |x: f32, y: f32, tiles: f32| knights.iter().any(|&(_, kx, ky)| (kx - x).hypot(ky - y) < tiles * TILE_UNITS);
        let mut quarry = std::mem::take(&mut self.kingdom.land.quarry);
        for q in quarry.iter_mut() {
            if self.kingdom.land.herd(usize::from(q.area), q.species) <= TOO_MANY {
                q.leaving = true;
            }
        }
        quarry.retain(|q| near_any(q.x, q.y, if q.leaving { 14.0 } else { 30.0 }));
        if tick.is_multiple_of(u64::from(HZ)) {
            for &(id, x, y) in &knights {
                let (tx, ty) = ((x / TILE_UNITS) as i32, (y / TILE_UNITS) as i32);
                let area = area_of(tx, ty);
                let Some(s) = self.kingdom.land.too_many(area) else { continue };
                let here = quarry.iter().filter(|q| usize::from(q.area) == area && !q.leaving).count();
                if here >= 3 || quarry.len() >= QUARRY_MOST {
                    continue;
                }
                let h = crate::ink::hash(id as i32, (tick / u64::from(HZ)) as i32, 0x9a77);
                let a = (h % 360) as f32 * std::f32::consts::PI / 180.0;
                let r = 15.0 + (h >> 9) as f32 % 4.0;
                let (qx, qy) = (tx + (a.cos() * r) as i32, ty + (a.sin() * r) as i32);
                if area_of(qx, qy) != area || !self.quarry_ground(qx, qy) || near_any((qx as f32 + 0.5) * TILE_UNITS, (qy as f32 + 0.5) * TILE_UNITS, 13.0) {
                    continue;
                }
                let land = &mut self.kingdom.land;
                land.next_quarry = land.next_quarry.wrapping_add(1);
                quarry.push(Quarry { id: land.next_quarry, species: s, area: area as u8, x: (qx as f32 + 0.5) * TILE_UNITS, y: (qy as f32 + 0.5) * TILE_UNITS, fleeing: false, east: h % 2 == 0, leaving: false });
            }
        }
        for q in quarry.iter_mut() {
            let near = knights.iter().map(|&(_, x, y)| (x, y, (x - q.x).hypot(y - q.y))).min_by(|a, b| a.2.total_cmp(&b.2));
            let shot = self.projectiles.iter().filter(|p| !p.hostile && p.ttl > 0).map(|p| (p.x, p.y, (p.x - q.x).hypot(p.y - q.y))).find(|p| p.2 < 3.0 * TILE_UNITS);
            let from = shot.or(near.filter(|n| n.2 < 6.0 * TILE_UNITS || q.leaving));
            let (dx, dy) = match from {
                Some((fx, fy, d)) => {
                    let pace = 0.12 * TILE_UNITS;
                    q.fleeing = true;
                    ((q.x - fx) / d.max(1.0) * pace, (q.y - fy) / d.max(1.0) * pace)
                }
                None => {
                    q.fleeing = false;
                    if (tick / 30 + u64::from(q.id)) % 3 != 0 {
                        continue;
                    }
                    let a = ((tick / 90) as u32 ^ u32::from(q.id)).wrapping_mul(2654435761) % 628;
                    let a = a as f32 / 100.0;
                    (a.cos() * 0.03 * TILE_UNITS, a.sin() * 0.03 * TILE_UNITS)
                }
            };
            let ok = |x: f32, y: f32| self.quarry_ground((x / TILE_UNITS) as i32, (y / TILE_UNITS) as i32);
            if ok(q.x + dx, q.y + dy) {
                (q.x, q.y) = (q.x + dx, q.y + dy);
            } else if ok(q.x + dx, q.y) {
                q.x += dx;
            } else if ok(q.x, q.y + dy) {
                q.y += dy;
            }
            if dx.abs() > 0.001 {
                q.east = dx > 0.0;
            }
        }
        let mut taken: Vec<(usize, u32)> = Vec::new();
        for (qi, q) in quarry.iter().enumerate() {
            if q.leaving {
                continue;
            }
            let sword = self.players.iter().find(|(id, h)| {
                h.hp > 0 && h.sword && h.swing == 8 && !self.caves.inside(**id) && {
                    let (dx, dy) = (q.x - h.x, q.y - h.y);
                    let d = dx.hypot(dy);
                    d < 1.7 * TILE_UNITS && (d < 0.5 * TILE_UNITS || (dx * h.aim_x + dy * h.aim_y) > 0.0)
                }
            });
            if let Some((&id, _)) = sword {
                taken.push((qi, id));
                continue;
            }
            if let Some(p) = self.projectiles.iter_mut().find(|p| !p.hostile && p.ttl > 0 && (p.x - q.x).hypot(p.y - q.y) < 0.7 * TILE_UNITS) {
                p.ttl = 0;
                let id = knights.iter().min_by(|a, b| (a.1 - q.x).hypot(a.2 - q.y).total_cmp(&(b.1 - q.x).hypot(b.2 - q.y))).map_or(0, |k| k.0);
                taken.push((qi, id));
            }
        }
        for &(qi, id) in taken.iter().rev() {
            let q = quarry.remove(qi);
            let area = usize::from(q.area);
            let share = self.kingdom.land.herd(area, q.species);
            let h = &mut self.kingdom.land.herds_grid()[area];
            h[q.species as usize] = share.saturating_sub(CULL).max(100);
            let c = crate::kingdom::catalog();
            let meat = self.home.industry.receive(c, "meat", 2);
            let hide = self.home.industry.receive(c, "hide", 1);
            self.sounds.push("hit_flesh_light");
            let left = self.kingdom.land.herd(area, q.species);
            let line = if left > TOO_MANY {
                let more = (left - TOO_MANY).div_ceil(CULL);
                format!("A CULL: {} MORE TO BRING THE {} OF {} TO BALANCE{}", more, q.species.plural(), area_name(area), if meat + hide > 0 { ". MEAT AND A HIDE FOR THE CAMP" } else { "" })
            } else {
                let (tx, ty) = ((q.x / TILE_UNITS) as i32, (q.y / TILE_UNITS) as i32);
                self.kingdom.land.sway(tx, ty, 10);
                format!("THE {} OF {} ARE IN BALANCE NOW: THE LAND WILL HEAL", q.species.plural(), area_name(area))
            };
            self.found = Some((tick, id, line));
        }
        self.kingdom.land.quarry = quarry;
    }

    fn note_startles(&mut self, inputs: &BTreeMap<u32, Input>) {
        let (bx, by) = super::timber::block_spot();
        let mut startled = Vec::new();
        for (&id, h) in self.players.iter().filter(|(id, h)| h.hp > 0 && !h.absent && !h.away && !self.caves.inside(**id)) {
            let swung = h.sword && h.swing == 8;
            let shot = inputs.get(&id).is_some_and(|i| i.valid() && i.fire);
            if !swung && !shot {
                continue;
            }
            let foe_near = self.enemies.iter().any(|e| e.hp > 0 && (e.x - h.x).hypot(e.y - h.y) < 10.0 * TILE_UNITS);
            let hunting = self.kingdom.land.too_many(area_of((h.x / TILE_UNITS) as i32, (h.y / TILE_UNITS) as i32)).is_some();
            if hunting {
                continue;
            }
            let working = swung && (self.tree_for(id).is_some() || self.bush_before(id).is_some() || (h.x - bx).hypot(h.y - by) < super::timber::BLOCK_REACH);
            if !foe_near && !working {
                startled.push(id);
            }
        }
        self.kingdom.land.startled.extend(startled);
    }

    fn tend_trust(&mut self) {
        let here: Vec<(u32, (i32, i32))> = self
            .players
            .iter()
            .filter(|(id, h)| h.hp > 0 && !h.absent && !h.away && !self.caves.inside(**id))
            .map(|(&id, h)| (id, ((h.x / TILE_UNITS) as i32, (h.y / TILE_UNITS) as i32)))
            .collect();
        let land = &mut self.kingdom.land;
        let startled = std::mem::take(&mut land.startled);
        let mut earned: Vec<usize> = Vec::new();
        for &(id, at) in &here {
            let still = land.stood.insert(id, at) == Some(at);
            if startled.contains(&id) {
                land.sway(at.0, at.1, -8);
            } else if still && land.at(at.0, at.1) >= FADING {
                if let Some(g) = glade_of(at.0, at.1)
                    && !earned.contains(&g)
                {
                    earned.push(g);
                    land.sway(at.0, at.1, 3);
                }
            }
        }
        land.stood.retain(|id, _| here.iter().any(|h| h.0 == *id));
        if !land.trust.is_empty() {
            let visited: Vec<usize> = here.iter().filter_map(|&(_, (x, y))| glade_of(x, y)).collect();
            for (g, t) in land.trust.iter_mut().enumerate() {
                if visited.contains(&g) {
                    continue;
                }
                if *t > TRUST_START {
                    *t -= 1;
                } else if *t < TRUST_START {
                    *t += 1;
                }
            }
        }
    }

    fn gift_ground(&self, x: i32, y: i32) -> bool {
        use crate::kingdom::hillside as hs;
        let keep = (i32::from(hs::KEEP_CENTRE.0), i32::from(hs::KEEP_CENTRE.1));
        let t = (x as i16, y as i16);
        self.room().tile(x, y) == Tile::Floor
            && !self.home.industry.roads.contains(&t)
            && !(super::timber::tree_at(x, y).is_some() && self.tree_left(t))
            && (x - keep.0).abs().max((y - keep.1).abs()) >= 16
            && !hs::CAMP_GROUNDS.iter().any(|&g| hs::in_rect(t, g))
            && ![hs::CLAY, hs::SAND_HOLLOW, hs::FIELDSTONE].iter().any(|&r| hs::in_rect(t, r))
            && self.standing_finds().iter().all(|(_, f)| (f.at.0 - x).abs().max((f.at.1 - y).abs()) >= 2)
            && !(super::timber::bush_at(x, y) && self.bush_grows(x, y, &[]))
    }

    fn ripen_gifts(&mut self) {
        let tick = self.tick;
        self.kingdom.land.gifts.retain(|g| tick.saturating_sub(g.left) < GIFT_LASTS);
        let open: Vec<bool> = self.kingdom.land.gifts.iter().map(|g| { let (x, y) = g.at(); self.gift_ground(x, y) }).collect();
        let mut open = open.into_iter();
        self.kingdom.land.gifts.retain(|_| open.next().unwrap_or(true));
        if self.kingdom.land.trust.is_empty() {
            return;
        }
        let mut new: Vec<Gift> = Vec::new();
        let mut reach: Option<Vec<bool>> = None;
        let n = (COLS * ROWS) as usize;
        let start = ((tick / EVERY) as usize * 7) % n;
        for g in (0..n).map(|k| (start + k) % n) {
            let land = &self.kingdom.land;
            if land.gifts.len() + new.len() >= GIFTS_MOST {
                break;
            }
            if land.trust[g] < TRUST_GIFTS || land.vitality.get(g).copied().unwrap_or(REST) < FADING || land.gifts.iter().any(|x| usize::from(x.glade) == g) {
                continue;
            }
            if crate::ink::hash(g as i32, 0, (tick / EVERY) as u32 ^ 0x9f17) % 12 != 0 {
                continue;
            }
            let (gx, gy) = ((g as i32) % COLS, (g as i32) / COLS);
            let by_wood = (gy * GLADE..gy * GLADE + GLADE).any(|y| (gx * GLADE..gx * GLADE + GLADE).step_by(4).any(|x| super::timber::hill_wood_of(x, y).is_some()));
            let gift = Gift { glade: g as u8, kind: if by_wood { GiftKind::Antler } else { GiftKind::Feather }, left: tick };
            let (x, y) = gift.at();
            if self.gift_ground(x, y) {
                let room = self.room();
                let reach = reach.get_or_insert_with(|| super::spoils::walkable_from(room, &self.feet_in(self.at)));
                if reach.get((y as usize) * room.cols + x as usize).copied().unwrap_or(false) {
                    new.push(gift);
                }
            }
        }
        self.kingdom.land.gifts.extend(new);
    }

    pub(super) fn take_gift(&mut self, id: u32) -> bool {
        let Some(gift) = self.gift_near(id) else { return false };
        let tick = self.tick;
        let took = self.home.industry.receive(crate::kingdom::catalog(), gift.kind.good(), 1);
        let line = if took > 0 {
            self.kingdom.land.gifts.retain(|g| *g != gift);
            self.sounds.push("relic_find");
            let (x, y) = gift.at();
            self.kingdom.land.sway(x, y, -10);
            format!("{}, LEFT FOR YOU: FOR THE CAMP", gift.kind.words())
        } else {
            self.found = Some((tick, id, format!("{}: THE CAMP HAS NO ROOM FOR IT YET", gift.kind.words())));
            return false;
        };
        self.found = Some((tick, id, line));
        true
    }

    pub fn gift_near(&self, id: u32) -> Option<Gift> {
        if self.caves.inside(id) || self.room().kind != RoomKind::Kingdom {
            return None;
        }
        let h = self.players.get(&id)?;
        let (hx, hy) = (h.x / TILE_UNITS, h.y / TILE_UNITS);
        self.kingdom.land.gifts.iter().copied().find(|g| {
            let (x, y) = g.at();
            (x as f32 + 0.5 - hx).hypot(y as f32 + 0.5 - hy) < 1.6
        })
    }

    pub fn ceilings(&self) -> Vec<u16> {
        let shares = self.wood_shares();
        let room = self.room();
        let roads = &self.home.industry.roads;
        let base = crate::world::kingdom::geography(&self.kingdom.wishes);
        let camp = crate::kingdom::hillside::HILL_CAMP;
        let at_camp = |x: i32, y: i32| (x - i32::from(camp.0)).abs().max((y - i32::from(camp.1)).abs()) <= 3;
        let mut out = Vec::with_capacity((COLS * ROWS) as usize);
        for gy in 0..ROWS {
            for gx in 0..COLS {
                let (x0, y0) = (gx * GLADE, gy * GLADE);
                let (mut built, mut wooded) = (0i32, [0i32; 4]);
                for y in y0..y0 + GLADE {
                    for x in x0..x0 + GLADE {
                        let taken = room.tile(x, y) != Tile::Floor && base.room.tile(x, y) == Tile::Floor && !at_camp(x, y);
                        if taken || roads.contains(&(x as i16, y as i16)) {
                            built += 1;
                        }
                        if let Some(w) = super::timber::hill_wood_of(x, y) {
                            wooded[w] += 1;
                        }
                    }
                }
                let mut cap = i32::from(UNTOUCHED);
                for (w, &n) in wooded.iter().enumerate() {
                    let share = shares[w] as i32;
                    if n > 0 && share < 500 {
                        let felled = cap - cap * (share + 250) / 750;
                        cap -= felled * (n * 4).min(GLADE * GLADE) / (GLADE * GLADE);
                    }
                }
                cap -= built * 1600 / (GLADE * GLADE);
                let area = glade_area(gx, gy);
                for s in SPECIES {
                    let n = i32::from(self.kingdom.land.herd(area, s));
                    if n > i32::from(TOO_MANY) {
                        cap -= (n - i32::from(TOO_MANY)) * 10;
                    }
                }
                out.push(cap.clamp(i32::from(DYING) / 2, i32::from(FULL)) as u16);
            }
        }
        out
    }

    fn tell_the_land(&mut self) {
        let tick = self.tick;
        let mut lines: Vec<(u32, String, Option<u8>, Option<u8>)> = Vec::new();
        for (&id, h) in self.players.iter().filter(|(id, h)| h.hp > 0 && !h.absent && !h.away && !self.caves.inside(**id)) {
            let (x, y) = ((h.x / TILE_UNITS) as i32, (h.y / TILE_UNITS) as i32);
            let v = self.kingdom.land.at(x, y);
            let band = if v < DYING { 3 } else if v < FADING { 2 } else if v > THRIVING { 1 } else { 0 };
            let area = area_of(x, y);
            let over = self.kingdom.land.too_many(area);
            let mark = if over.is_some() { area as u8 + 1 } else { 0 };
            if self.kingdom.land.heard.get(&id).copied().unwrap_or(0) != mark {
                match over {
                    Some(s) => {
                        let does = match s {
                            Species::Deer => "THE MEADOW IS GRAZED THIN",
                            Species::Rabbit => "THE BUSHES ARE STRIPPED",
                        };
                        lines.push((id, format!("THE {} ARE TOO MANY IN {}: {does}", s.plural(), area_name(area)), None, Some(mark)));
                        continue;
                    }
                    None => {
                        self.kingdom.land.heard.insert(id, 0);
                    }
                }
            }
            if self.kingdom.land.told.get(&id).copied().unwrap_or(0) != band {
                if band == 0 {
                    self.kingdom.land.told.insert(id, 0);
                    continue;
                }
                let line = match band {
                    1 => "THE LAND HERE THRIVES: FLOWERS, BIRDSONG, THE ANIMALS AT EASE",
                    2 => "THE LAND HERE IS FAILING: TOO MUCH CUT OR BUILT. IT HEALS IF LEFT",
                    _ => "THE LAND HERE IS DYING: THE ANIMALS HAVE GONE",
                };
                lines.push((id, line.to_string(), Some(band), None));
            }
        }
        if self.found.as_ref().is_some_and(|f| f.0 == tick) {
            return;
        }
        let turn = (tick / EVERY) as usize;
        if !lines.is_empty() {
            let (id, line, band, mark) = lines.swap_remove(turn % lines.len());
            if let Some(b) = band {
                self.kingdom.land.told.insert(id, b);
            }
            if let Some(m) = mark {
                self.kingdom.land.heard.insert(id, m);
            }
            self.found = Some((tick, id, line));
        }
        let here: Vec<u32> = self.players.keys().copied().collect();
        self.kingdom.land.told.retain(|id, _| here.contains(id));
        self.kingdom.land.heard.retain(|id, _| here.contains(id));
    }

}

#[cfg(test)]
#[path = "../../tests/rules/ecology__tests.rs"]
mod tests;
