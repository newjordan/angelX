//! What the deep bands ask of a party, live: each has a danger you can
//! read on the screen and an answer you can make.
//!
//! - **Firedamp** (the Ironfold, the Ember Measures): pockets of gas in
//!   the rock. Break into one and the gas spills into the halls, drifting
//!   and thinning. An open lamp walked into it lights it: a blast throws
//!   the knight back to the ladder and spills half their pack. The safety
//!   lamp burns blue in it and lights nothing.
//! - **Flood** (the Brine, Blackwater): a mine head takes water every
//!   shift and stops when it is drowned. A pump at the layer's landing
//!   keeps every head on the layer dry.
//! - **Collapse** (the Karst Choir, the Verdant, the Fault): dig a wide
//!   hall and the roof comes down on it, back into rubble. A timber prop
//!   holds the roof round it.
//! - **Heat** (the Ember Measures, the Fault, the Unwritten): the pick
//!   swings slower without the ember ward.
//! - **Dark** (the Prism, Blackwater, the Unwritten): the lamp reaches
//!   half as far without the sunstone lamp (drawn by the painter; here the
//!   proving sight is halved to match).
use super::strata::{self, Hazard, Stratum};
use super::world;
use super::{BURST_BLAST, BURST_CRUMBLE, Field, key, mines};
use crate::rules::Run;
use std::collections::BTreeMap;

pub const POCKETS: usize = 8;
pub const SPILL: u8 = 9;
pub const GAS_MOST: usize = 384;
pub const DRIFT_EVERY: u64 = 12;
pub const THIN_EVERY: u64 = 150;
pub const LIGHTS_AT: u8 = 3;
pub const FLARE_TICKS: u32 = 40;
pub const DROWNED: u8 = 5;
pub const WIDE_HALL: usize = 15;
pub const PROP_REACH: i32 = 3;
pub const PROPS_MOST: usize = 64;
pub const PROP_TIMBER: u32 = 2;
pub const PUMP_REACH: i32 = 2;

pub fn has(st: &Stratum, h: Hazard) -> bool {
    st.depth > 0 && strata::hazards_of(st.depth).contains(&h)
}

pub fn pockets(st: &Stratum) -> Vec<(i32, i32)> {
    if !has(st, Hazard::Firedamp) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut h = u64::from(st.depth).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x6A09_E667_F3BC_C909;
    let mut tries = 0;
    while out.len() < POCKETS && tries < 4000 {
        tries += 1;
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 29;
        let x = 3 + (h % (world::MAP_W as u64 - 6)) as i32;
        let y = 3 + ((h >> 20) % (world::MAP_H as u64 - 6)) as i32;
        let Some(c) = st.cave.at(x, y) else { continue };
        if !c.wall() || c.hard() {
            continue;
        }
        if !world::neighbors(x, y).any(|(nx, ny)| st.cave.at(nx, ny).is_some_and(|n| n.open())) {
            continue;
        }
        if mines::chebyshev((x, y), st.arrival) < 10 || mines::chebyshev((x, y), st.downcast) < 6 {
            continue;
        }
        if out.iter().any(|p| mines::chebyshev(*p, (x, y)) < 12) {
            continue;
        }
        out.push((x, y));
    }
    out
}

fn unkey(k: u32) -> (i32, i32) {
    ((k & 0x0fff) as i32, ((k >> 12) & 0x0fff) as i32)
}

impl Field {
    pub fn gas_at(&self, x: i32, y: i32) -> u8 {
        self.gas.get(&key(x, y)).copied().unwrap_or(0)
    }

    pub fn gas_cells(&self) -> impl Iterator<Item = ((i32, i32), u8)> + '_ {
        self.gas.iter().map(|(k, n)| (unkey(*k), *n))
    }

    fn open_dry(&self, x: i32, y: i32) -> bool {
        self.cell(x, y).is_some_and(|c| c.open() && !c.wall())
    }

    fn spill(&mut self, at: (i32, i32)) {
        for dy in -2..=2 {
            for dx in -2..=2 {
                let (x, y) = (at.0 + dx, at.1 + dy);
                if self.open_dry(x, y) && self.gas.len() < GAS_MOST {
                    let thick = SPILL - (dx.abs().max(dy.abs()) as u8) * 2;
                    let g = self.gas.entry(key(x, y)).or_default();
                    *g = (*g).max(thick);
                }
            }
        }
    }

    fn drift(&mut self, thin: bool) {
        if self.gas.is_empty() {
            return;
        }
        let mut next: BTreeMap<u32, u8> = BTreeMap::new();
        for (k, n) in &self.gas {
            let (x, y) = unkey(*k);
            let n = if thin { n.saturating_sub(1) } else { *n };
            if n == 0 || !self.open_dry(x, y) {
                continue;
            }
            let e = next.entry(*k).or_default();
            *e = (*e).max(n);
            if n >= 3 {
                for (nx, ny) in world::neighbors(x, y) {
                    if self.open_dry(nx, ny) {
                        let e = next.entry(key(nx, ny)).or_default();
                        *e = (*e).max(n - 2);
                    }
                }
            }
        }
        while next.len() > GAS_MOST {
            let thinnest = next.iter().min_by_key(|(k, n)| (**n, **k)).map(|(k, _)| *k).unwrap();
            next.remove(&thinnest);
        }
        self.gas = next;
    }
}

impl Run {
    pub(crate) fn after_break(&mut self, id: u32, x: i32, y: i32, roof: bool) {
        let Some(st) = self.caves.stratum() else { return };
        if has(&st, Hazard::Firedamp) {
            for (i, p) in pockets(&st).into_iter().enumerate() {
                let i = i as u8;
                if mines::chebyshev(p, (x, y)) <= 1 && !self.caves.breached.contains(&i) {
                    self.caves.breached.push(i);
                    self.caves.spill((x, y));
                    self.sounds.push("door_open");
                    self.seat_notices.push((id, "A HISS FROM THE ROCK: FIREDAMP".into()));
                }
            }
        }
        if roof && has(&st, Hazard::Collapse) {
            self.roof_at(id, x, y);
        }
    }

    fn roof_at(&mut self, id: u32, x: i32, y: i32) {
        let depth = self.caves.depth;
        let props = self.home.strata.props.get(&depth).cloned().unwrap_or_default();
        if props.iter().any(|p| mines::chebyshev((i32::from(p.0), i32::from(p.1)), (x, y)) <= PROP_REACH) {
            return;
        }
        let dug = |f: &Field, cx: i32, cy: i32| f.changes.contains_key(&key(cx, cy)) && f.open_dry(cx, cy);
        let mut wide = 0;
        for dy in -2..=2 {
            for dx in -2..=2 {
                if dug(&self.caves, x + dx, y + dy) {
                    wide += 1;
                }
            }
        }
        if wide < WIDE_HALL {
            return;
        }
        let Some(st) = self.caves.stratum() else { return };
        let keep_clear: Vec<(i32, i32)> = self
            .caves
            .seats
            .values()
            .map(|s| (i32::from(s.x), i32::from(s.y)))
            .chain([st.arrival, st.downcast])
            .chain(self.home.strata.heads.iter().filter(|h| h.layer == depth).flat_map(|h| {
                std::iter::once((i32::from(h.front.0), i32::from(h.front.1))).chain(h.track.iter().map(|c| (i32::from(c.0), i32::from(c.1))))
            }))
            .collect();
        let mut fell = Vec::new();
        let mut h = (self.tick ^ (u64::from(key(x, y)) << 17)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        for dy in -2..=2 {
            for dx in -2..=2 {
                let c = (x + dx, y + dy);
                h ^= h >> 31;
                h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
                if fell.len() >= 6 || h % 3 != 0 || !dug(&self.caves, c.0, c.1) {
                    continue;
                }
                if keep_clear.iter().any(|k| mines::chebyshev(*k, c) <= 1) {
                    continue;
                }
                fell.push(c);
            }
        }
        if fell.is_empty() {
            return;
        }
        let tick = self.tick as u32;
        for (cx, cy) in &fell {
            let (cx, cy) = (*cx, *cy);
            self.caves.edit(cx, cy, |cave| {
                if let Some(c) = cave.at_mut(cx, cy) {
                    c.flags = (c.flags | world::FL_WALL | world::FL_LOOSE | world::FL_RUBBLE) & !world::FL_FRESH;
                    c.fluid = world::FLUID_NONE;
                    c.amount = 0;
                    c.swings = 0;
                }
            });
            self.caves.burst(tick, cx, cy, BURST_CRUMBLE);
        }
        self.sounds.push("rock_land");
        let ids: Vec<u32> = self.caves.seats.keys().copied().collect();
        for pid in ids {
            let line = if pid == id { "THE ROOF COMES DOWN: PROP A WIDE HALL (HOLD E)" } else { "THE ROOF COMES DOWN NEARBY" };
            self.seat_notices.push((pid, line.into()));
        }
    }

    pub(crate) fn tick_hazards(&mut self) {
        if self.caves.depth == 0 || self.caves.gas.is_empty() {
            return;
        }
        if self.tick.is_multiple_of(DRIFT_EVERY) {
            let thin = self.tick.is_multiple_of(THIN_EVERY);
            self.caves.drift(thin);
        }
        let safe = self.home.strata.kit.lamp >= 1;
        let ids: Vec<u32> = self.caves.seats.keys().copied().collect();
        for id in ids {
            let Some(seat) = self.caves.seats.get(&id).copied() else { continue };
            let at = (i32::from(seat.x), i32::from(seat.y));
            if self.caves.gas_at(at.0, at.1) < LIGHTS_AT {
                self.caves.flaring.remove(&id);
                continue;
            }
            if safe {
                if self.caves.warned.insert(id) {
                    self.seat_notices.push((id, "THE SAFETY LAMP BURNS BLUE: FIREDAMP HERE".into()));
                }
                continue;
            }
            let n = self.caves.flaring.entry(id).or_default();
            *n += 1;
            if *n == 1 {
                self.seat_notices.push((id, "THE LAMP FLARES: FIREDAMP! GET OUT".into()));
                self.sounds.push("door_open");
            }
            if *n >= FLARE_TICKS {
                self.caves.flaring.remove(&id);
                self.firedamp_blast(at);
            }
        }
    }

    fn firedamp_blast(&mut self, at: (i32, i32)) {
        let tick = self.tick as u32;
        let burning: Vec<(i32, i32)> = self.caves.gas_cells().filter(|(c, _)| mines::chebyshev(*c, at) <= 6).map(|(c, _)| c).collect();
        for (n, c) in burning.iter().enumerate() {
            self.caves.gas.remove(&key(c.0, c.1));
            if n % 3 == 0 {
                self.caves.burst(tick, c.0, c.1, BURST_BLAST);
            }
        }
        self.sounds.push("hit_blast");
        let ladder = self.caves.ground().landing();
        let ids: Vec<u32> = self.caves.seats.keys().copied().collect();
        for id in ids {
            let Some(mut seat) = self.caves.seats.get(&id).copied() else { continue };
            let here = (i32::from(seat.x), i32::from(seat.y));
            if !burning.iter().any(|c| mines::chebyshev(*c, here) <= 1) {
                continue;
            }
            let mut lost = 0u32;
            for n in seat.haul.iter_mut() {
                lost += u32::from(*n - *n / 2);
                *n /= 2;
            }
            let spot = self.caves.step_off(ladder);
            seat.place(spot.0, spot.1);
            seat.cool = 0;
            seat.coast = 0;
            seat.step_dx = 0;
            seat.step_dy = 0;
            seat.act(tick, 45);
            self.caves.seats.insert(id, seat);
            let line = if lost > 0 {
                format!("FIREDAMP! THE OPEN LAMP LIT IT: THROWN TO THE LADDER, {lost} LOST")
            } else {
                "FIREDAMP! THE OPEN LAMP LIT IT: THROWN TO THE LADDER".into()
            };
            self.seat_notices.push((id, line));
        }
    }

    pub(crate) fn build_against(&mut self, id: u32) {
        if self.hang_cage(id) {
            return;
        }
        if self.tear_line(id) {
            return;
        }
        if self.start_line(id) {
            return;
        }
        let Some(seat) = self.caves.seats.get(&id).copied() else { return };
        let Some(st) = self.caves.stratum() else { return };
        let at = (i32::from(seat.x), i32::from(seat.y));
        let depth = self.caves.depth;
        if has(&st, Hazard::Flood) && mines::chebyshev(at, st.arrival) <= PUMP_REACH {
            if self.home.strata.pumps.contains_key(&depth) {
                self.seat_notices.push((id, "THE PUMP IS WORKING: EVERY HEAD ON THIS LAYER STAYS DRY".into()));
                return;
            }
            let cost = crate::kingdom::catalog().plans.get("swape").map(|p| p.cost.clone()).unwrap_or_default();
            if !self.pay_below(id, "A PUMP", &cost) {
                return;
            }
            self.home.strata.pumps.insert(depth, 1);
            self.home.strata.rev += 1;
            self.sounds.push("door_open");
            self.seat_notices.push((id, "A PUMP AT THE LANDING: THE WATER IS KEPT DOWN".into()));
            return;
        }
        if has(&st, Hazard::Collapse) {
            if !self.caves.changes.contains_key(&key(at.0, at.1)) {
                self.seat_notices.push((id, "PROPS GO IN DUG HALLS: THE CAVE'S OWN ROOF HOLDS".into()));
                return;
            }
            let props = self.home.strata.props.entry(depth).or_default();
            if props.iter().any(|p| mines::chebyshev((i32::from(p.0), i32::from(p.1)), at) <= 1) {
                self.seat_notices.push((id, "A PROP STANDS HERE ALREADY".into()));
                return;
            }
            if props.len() >= PROPS_MOST {
                self.seat_notices.push((id, "THIS LAYER HAS ALL THE PROPS IT CAN KEEP".into()));
                return;
            }
            let cost = crate::kingdom::Stock::from([("timber".to_string(), PROP_TIMBER)]);
            if !self.pay_below(id, "A PROP", &cost) {
                return;
            }
            self.home.strata.props.entry(depth).or_default().push((at.0 as i16, at.1 as i16));
            self.home.strata.rev += 1;
            self.sounds.push("door_open");
            self.seat_notices.push((id, format!("A PROP: THE ROOF HOLDS {PROP_REACH} CELLS ROUND IT")));
        }
    }

    pub(crate) fn swing_pace(&self, base: u8) -> u8 {
        match self.caves.stratum() {
            Some(st) if has(&st, Hazard::Heat) && self.home.strata.kit.ward == 0 => base + base / 2,
            _ => base,
        }
    }

    pub(crate) fn sight_below(&self) -> i32 {
        match self.caves.stratum() {
            Some(st) if has(&st, Hazard::Dark) && self.home.strata.kit.lamp < 2 => mines::SIGHT / 2,
            _ => mines::SIGHT,
        }
    }

    pub(crate) fn hazard_words(&self, st: &Stratum) -> Vec<String> {
        let kit = self.home.strata.kit;
        let pumped = self.home.strata.pumps.contains_key(&st.depth);
        let cold = self.home.strata.cold.contains(&st.depth);
        strata::hazards_of(st.depth)
            .iter()
            .filter_map(|h| {
                Some(match h {
                    Hazard::Seep => return None,
                    Hazard::Firedamp if kit.lamp >= 1 => "FIREDAMP: THE SAFETY LAMP KEEPS YOU".into(),
                    Hazard::Firedamp => "FIREDAMP: AN OPEN LAMP WILL LIGHT IT".into(),
                    Hazard::Flood if pumped && cold => "THE WATER TABLE: THE PUMP IS COLD, IT WANTS CHARCOAL".into(),
                    Hazard::Flood if pumped => "THE WATER TABLE: THE PUMP KEEPS IT DOWN".into(),
                    Hazard::Flood => "THE WATER TABLE: HEADS DROWN WITHOUT A PUMP AT THE LANDING".into(),
                    Hazard::Collapse => "A HEAVY ROOF: PROP WIDE HALLS".into(),
                    Hazard::Heat if kit.ward >= 1 => "HOT ROCK: THE EMBER WARD KEEPS YOU".into(),
                    Hazard::Heat => "HOT ROCK: YOUR PICK SLOWS WITHOUT AN EMBER WARD".into(),
                    Hazard::Dark if kit.lamp >= 2 => "THE DEEP DARK: THE SUNSTONE LAMP SEES".into(),
                    Hazard::Dark => "THE DEEP DARK: YOUR LAMP SEES HALF AS FAR".into(),
                })
            })
            .collect()
    }
}

pub fn flood_step(wet: u8, pumped: bool) -> u8 {
    if pumped { wet.saturating_sub(2) } else { (wet + 1).min(DROWNED) }
}
