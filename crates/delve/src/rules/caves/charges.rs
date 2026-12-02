//! Charges and fuses: blasting below.
//!
//! Black powder is made at the delvers' bench (saltpetre, sulphur and
//! charcoal from the kingdom) three charges at a time. Below, X at a face
//! sets one: hold X to pay out a longer fuse, let go to light it, and run.
//! When the fuse burns down the charge breaks the rock round it, two cells
//! every way, and what breaks goes to the knight who set it as if dug.
//! Rock harder than the party's pick by more than a tier holds, and the
//! layer's rim always holds.
//!
//! The game in it: a **volley**. Charges that go up together (within
//! `VOLLEY_TICKS` of each other) each give one more of every ore they
//! break, so a party that times its fuses well brings down a face at once.
//! A charge caught in another's blast goes up with it. A knight standing in
//! a blast is thrown to the ladder and spills half their pack, as firedamp.
use super::strata;
use super::world;
use super::{BURST_BLAST, BURST_CRUMBLE, Field, mines};
use crate::rules::Run;
use serde::{Deserialize, Serialize};

pub const FUSE_SHORT: u32 = 45;
pub const FUSE_LONG: u32 = 180;
pub const FUSE_PER_TICK: u32 = 3;
pub const SET_MOST: usize = 8;
pub const CARRY_MOST: u8 = 24;
pub const REACH: i32 = 2;
pub const VOLLEY_TICKS: u32 = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Charge {
    pub x: i16,
    pub y: i16,
    pub lit: u32,
    pub blows: u32,
    pub by: u32,
}

impl Charge {
    pub fn left_milli(&self, tick: u32) -> u32 {
        let all = self.blows.saturating_sub(self.lit).max(1);
        self.blows.saturating_sub(tick) * 1000 / all
    }
}

pub fn fuse_for(held: u32) -> u32 {
    (held * FUSE_PER_TICK).clamp(FUSE_SHORT, FUSE_LONG)
}

pub fn reach_of(at: (i32, i32)) -> impl Iterator<Item = (i32, i32)> {
    (-REACH..=REACH).flat_map(move |dy| (-REACH..=REACH).map(move |dx| (dx, dy))).filter(|(dx, dy)| dx.abs() + dy.abs() <= REACH + 1).map(move |(dx, dy)| (at.0 + dx, at.1 + dy))
}

impl Field {
    pub fn charges_set(&self) -> &[Charge] {
        &self.charges
    }

    pub fn bomb_held(&self, id: u32) -> Option<u32> {
        self.bomb_hold.get(&id).copied()
    }
}

impl Run {
    pub(crate) fn tend_charge(&mut self, id: u32, bomb: bool, aim: (i32, i32)) {
        let was = self.caves.bomb_hold.get(&id).copied();
        if bomb {
            self.caves.bomb_hold.insert(id, was.unwrap_or(0).saturating_add(1));
            return;
        }
        let Some(held) = was else { return };
        self.caves.bomb_hold.remove(&id);
        self.set_charge(id, aim, fuse_for(held));
    }

    pub(crate) fn set_charge(&mut self, id: u32, at: (i32, i32), fuse: u32) {
        let Some(cell) = self.caves.cell(at.0, at.1) else { return };
        if !cell.wall() || (cell.hard() && !cell.loose()) {
            self.seat_notices.push((id, "A CHARGE GOES IN A FACE OF ROCK".into()));
            return;
        }
        if self.home.strata.charges == 0 {
            self.seat_notices.push((id, "NO CHARGES: MAKE POWDER AT THE BENCH".into()));
            return;
        }
        if self.caves.charges.len() >= SET_MOST {
            self.seat_notices.push((id, "ENOUGH CHARGES SET HERE".into()));
            return;
        }
        if self.caves.charges.iter().any(|c| (i32::from(c.x), i32::from(c.y)) == at) {
            return;
        }
        let tick = self.tick as u32;
        self.home.strata.charges -= 1;
        self.home.strata.rev += 1;
        self.caves.charges.push(Charge { x: at.0 as i16, y: at.1 as i16, lit: tick, blows: tick + fuse, by: id });
        self.sounds.push("door_open");
        let secs = fuse.div_ceil(30);
        self.seat_notices.push((id, format!("FUSE LIT: {secs}S · {} LEFT", self.home.strata.charges)));
    }

    pub(crate) fn tick_charges(&mut self) {
        if self.caves.charges.is_empty() {
            return;
        }
        let tick = self.tick as u32;
        let mut going: Vec<Charge> = Vec::new();
        self.caves.charges.retain(|c| {
            if c.blows <= tick {
                going.push(*c);
                false
            } else {
                true
            }
        });
        if going.is_empty() {
            return;
        }
        let mut i = 0;
        while i < going.len() {
            let at = (i32::from(going[i].x), i32::from(going[i].y));
            let caught: Vec<Charge> = self
                .caves
                .charges
                .iter()
                .copied()
                .filter(|c| reach_of(at).any(|r| r == (i32::from(c.x), i32::from(c.y))))
                .collect();
            self.caves.charges.retain(|c| !caught.contains(c));
            going.extend(caught.into_iter().map(|c| Charge { blows: tick, ..c }));
            i += 1;
        }
        self.caves.recent_blasts.retain(|t| tick.saturating_sub(*t) <= VOLLEY_TICKS);
        let volley = (self.caves.recent_blasts.len() + going.len()) as u32;
        for _ in &going {
            self.caves.recent_blasts.push(tick);
        }
        let bonus = u8::from(volley >= 2);
        let mut broke = 0u32;
        let mut ore = 0u32;
        for c in &going {
            let (b, o) = self.blow(*c, bonus);
            broke += b;
            ore += o;
        }
        self.sounds.push("hit_blast");
        self.fx.push(super::super::fx::Fx::Shake(12));
        let by = going[0].by;
        if volley >= 2 {
            self.honour("volley", "THE FIRST VOLLEY".into(), by);
        }
        let line = if volley >= 2 {
            format!("A VOLLEY OF {volley}! {broke} CELLS · {ore} ORE")
        } else {
            format!("BLAST: {broke} CELLS · {ore} ORE")
        };
        self.seat_notices.push((by, line));
    }

    fn blow(&mut self, c: Charge, bonus: u8) -> (u32, u32) {
        let tick = self.tick as u32;
        let at = (i32::from(c.x), i32::from(c.y));
        let Some(st) = self.caves.stratum() else { return (0, 0) };
        let cuts = self.home.strata.kit.tool_tier() + 1;
        let mut won: Vec<(&'static str, u8)> = Vec::new();
        let mut broke = 0;
        for (x, y) in reach_of(at) {
            let Some(cell) = self.caves.cell(x, y) else { continue };
            if !cell.wall() || (cell.hard() && !cell.loose()) || st.tier_at(x, y) > cuts {
                continue;
            }
            let kind = cell.stone;
            let spent = cell.rubble();
            self.caves.edit(x, y, |cave| {
                if let Some(cell) = cave.at_mut(x, y) {
                    cell.flags &= !(world::FL_WALL | world::FL_BRICK | world::FL_HARD | world::FL_LOOSE | world::FL_SEALED);
                    cell.flags |= world::FL_RUBBLE;
                    cell.swings = world::SHOVEL_SWINGS;
                    cell.integrity = 0;
                }
            });
            broke += 1;
            if (x + y) % 3 == 0 {
                self.caves.burst(tick, x, y, BURST_CRUMBLE);
            }
            let good = st.palette.get(usize::from(kind)).copied().unwrap_or(st.palette[0]);
            let rich = st.deposit_at(x, y).map(|d| d.richness).unwrap_or(0);
            let n = if strata::is_ore(good) { 1 + u8::from(rich >= 3) + bonus } else { 1 };
            if !spent {
                won.push((good, n));
            }
            self.after_break(c.by, x, y, false);
        }
        self.after_break(c.by, at.0, at.1, true);
        self.caves.burst(tick, at.0, at.1, BURST_BLAST);
        let mut ore = 0u32;
        if let Some(mut seat) = self.caves.seats.get(&c.by).copied() {
            let mut firsts = Vec::new();
            let mut over: Vec<(&'static str, u32)> = Vec::new();
            for (good, n) in &won {
                let got = seat.stow(good, *n);
                if strata::is_ore(good) {
                    ore += u32::from(got);
                    if got < *n {
                        over.push((good, u32::from(*n - got)));
                    }
                }
                if got > 0 {
                    firsts.push(*good);
                }
            }
            self.caves.seats.insert(c.by, seat);
            self.strike_score(c.by, ore);
            self.scatter(at, &over);
            for good in firsts {
                self.honour_good(c.by, good);
            }
        }
        if !self.caves.seats.contains_key(&c.by) {
            let over: Vec<(&'static str, u32)> = won.iter().filter(|(g, _)| strata::is_ore(g)).map(|(g, n)| (*g, u32::from(*n))).collect();
            self.muck_to_landing(&over);
        }
        self.knock_blast(at, c.by);
        let ladder = self.caves.ground().landing();
        let ids: Vec<u32> = self.caves.seats.keys().copied().collect();
        for id in ids {
            let Some(mut seat) = self.caves.seats.get(&id).copied() else { continue };
            let here = (i32::from(seat.x), i32::from(seat.y));
            if mines::chebyshev(here, at) > REACH {
                continue;
            }
            for n in seat.haul.iter_mut() {
                *n /= 2;
            }
            let spot = self.caves.step_off(ladder);
            seat.place(spot.0, spot.1);
            seat.cool = 0;
            seat.coast = 0;
            seat.step_dx = 0;
            seat.step_dy = 0;
            self.caves.seats.insert(id, seat);
            self.seat_notices.push((id, "CAUGHT IN THE BLAST: THROWN TO THE LADDER".into()));
        }
        (broke, ore)
    }

    pub(crate) fn muck_to_landing(&mut self, over: &[(&'static str, u32)]) {
        if over.is_empty() {
            return;
        }
        let depth = self.caves.depth;
        let landing = self.home.strata.landings.entry(depth).or_default();
        for (good, n) in over {
            let room = super::haulage::LANDING_MOST.saturating_sub(landing.values().sum());
            let n = (*n).min(room);
            if n > 0 {
                *landing.entry((*good).to_string()).or_default() += n;
            }
        }
        landing.retain(|_, n| *n > 0);
        if landing.is_empty() {
            self.home.strata.landings.remove(&depth);
        }
        self.home.strata.rev += 1;
    }
}
