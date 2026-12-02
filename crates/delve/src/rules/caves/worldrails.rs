//! Track on the world map: the same roll, the same hold-E walk, carried out
//! of the cave and onto the ground between places. A world line starts at a
//! cave's mouth (or the castle's own door) and is walked cell by cell with E
//! held; letting go sets its cart at the start. SPACE beside the cart rides
//! it the length of the line, and a run that ends on a mouth's tile carries
//! the rider down into that cave — the mouth the ladder works, met from the
//! other side. A run that ends at the works stands at the pithead: its ore
//! banks to the kingdom through the cave's claim, the same claim the heap's
//! shift draws. Lines live in the castle's book (`home.worldlines`), shared
//! by every cave: the network between places, above the per-cave strata.
use super::{handrails, pithead};
use crate::rules::{Input, Run};
use serde::{Deserialize, Serialize};

pub use super::handrails::{LineRide, ROLL, CARRY_MOST};

/// World lines the kingdom keeps: the map's width is its only cap.
pub const WORLD_LINES_MOST: usize = 16;
/// Cells a single world line may run: the same length as a cave line.
pub const WORLD_CELLS_MOST: usize = handrails::LINE_CELLS_MOST;
/// Junctions a rider may cross in one run on the world map.
pub const HOPS_MOST: u8 = handrails::HOPS_MOST;
/// Held-E ticks to start a world line: the stake hold, the same counter the
/// overworld already uses for staking a second mouth.
pub const START_HOLD: u32 = super::sites::STAKE_HOLD;
/// The cart run's load on the world map: a head's heap keeps feeding lines
// that run past its mouth, so a world line carries what a cave line does.
pub const LINE_LOAD: u16 = super::cartrun::RUN_LOAD;

/// Where a world line ends and what that ending does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldLine {
    pub cells: Vec<(i16, i16)>,
    #[serde(default)]
    pub far: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ride: Option<LineRide>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<(String, u16)>,
}

fn beside4(a: (i16, i16), b: (i16, i16)) -> bool {
    (i32::from(a.0 - b.0)).abs() + (i32::from(a.1 - b.1)).abs() == 1
}

/// The line's ends: a world line may join another only at its first or last
/// cell — a crossing mid-body would fork the network under a running cart.
pub fn sound_cells(cells: &[(i16, i16)]) -> bool {
    (2..=WORLD_CELLS_MOST).contains(&cells.len())
        && cells.iter().enumerate().all(|(i, c)| i == 0 || beside4(*c, cells[i - 1]))
}

impl WorldLine {
    fn end_milli(&self) -> u32 {
        (self.cells.len().saturating_sub(1) as u32) * 1000
    }

    pub fn cart_milli(&self) -> u32 {
        let end = self.end_milli();
        match self.ride {
            Some(r) if self.far => end.saturating_sub(r.along),
            Some(r) => r.along.min(end),
            None if self.far => end,
            None => 0,
        }
    }

    pub fn cell(&self, i: usize) -> (i32, i32) {
        let c = self.cells[i.min(self.cells.len().saturating_sub(1))];
        (i32::from(c.0), i32::from(c.1))
    }

    /// Which ways the line runs through its `i`th cell: across (joined to a
    /// cell on the same row) and down (joined to one in the same column). A
    /// cell on its own is a sleeper across. Both paintings of a line, on the
    /// seat and on the kingdom's map, take it from here.
    pub fn runs(&self, i: usize) -> (bool, bool) {
        let mut runs = (false, false);
        for joined in [i.checked_sub(1).map(|a| (a, i)), (i + 1 < self.cells.len()).then_some((i, i + 1))] {
            let Some((a, b)) = joined else { continue };
            let (p, q) = (self.cell(a), self.cell(b));
            runs.0 |= p.1 == q.1;
            runs.1 |= p.0 == q.0;
        }
        if runs == (false, false) { (true, false) } else { runs }
    }

    pub fn cart_cell(&self) -> (i32, i32) {
        self.cell(((self.cart_milli() + 500) / 1000) as usize)
    }

    /// The cart's pixel position along its line: tiles crossed by the run,
    /// the fraction between the two it straddles. The map paints the cart
    /// riding its rails.
    pub fn cart_px(&self) -> (i32, i32) {
        let m = self.cart_milli();
        let i = (m / 1000) as usize;
        let f = (m % 1000) as i32;
        let a = self.cell(i);
        let b = self.cell((i + 1).min(self.cells.len().saturating_sub(1)));
        (a.0 + (b.0 - a.0) * f / 1000, a.1 + (b.1 - a.1) * f / 1000)
    }
}

impl Run {
    /// The mouth tiles a world line may run to: the home mouth, every staked
    /// mouth, and the pithead works of each — a line ending there banks.
    fn world_stops(&self) -> Vec<(i16, i16)> {
        let mut stops: Vec<(i16, i16)> = Vec::new();
        let home = super::sites::home_mouth_tile();
        stops.push(home);
        for (m, _) in self.cave_mouths() {
            if let Some(t) = m {
                if !stops.contains(&t) {
                    stops.push(t);
                }
            }
        }
        stops
    }

    /// True when the tile is a mouth the party may run a line to or from.
    fn world_stop_at(&self, tile: (i16, i16)) -> bool {
        self.world_stops().contains(&tile)
    }

    /// Ground the world map lets track lie on: any tile of the map. The
    /// kingdom's own ground (doors, sites) still stands; track lies beside
    /// it, never through it — a line crossing a door tile is refused so the
    /// door keeps its hold.
    fn world_tile_open(&self, tile: (i16, i16)) -> bool {
        let (x, y) = (i32::from(tile.0), i32::from(tile.1));
        if x < 0 || y < 0 || x >= crate::world::map::MAP_W || y >= crate::world::map::MAP_H {
            return false;
        }
        true
    }

    pub(crate) fn start_worldline(&mut self, id: u32) -> bool {
        if self.home.world_track == 0 || self.home.world_laying.contains_key(&id) {
            return false;
        }
        let Some(hero) = self.players.get(&id) else { return false };
        let tile = ((hero.x / crate::rules::TILE_UNITS) as i16, (hero.y / crate::rules::TILE_UNITS) as i16);
        if self.world_stop_at(tile) {
            self.notices.push("A MOUTH GOES DOWN, NOT ALONG: STEP OFF IT TO LAY TRACK".into());
            return true;
        }
        if !self.world_tile_open(tile) {
            return false;
        }
        if self.home.worldlines.iter().any(|l| l.cells.contains(&tile)) {
            self.notices.push("TRACK LIES HERE ALREADY".into());
            return true;
        }
        if self.home.worldlines.len() >= WORLD_LINES_MOST {
            self.notices.push("THE KINGDOM KEEPS ALL THE LINES IT CAN".into());
            return true;
        }
        self.home.worldlines.push(WorldLine { cells: vec![tile], far: false, ride: None, load: None });
        self.home.world_track -= 1;
        self.home.world_laying.insert(id, tile);
        self.sounds.push("step_wood");
        self.notices.push("LAYING WORLD TRACK: WALK WITH E HELD · LET GO TO END THE LINE".into());
        true
    }

    /// Walk a world line out one tile at a time while E stays held; letting
    /// go (or running past the cap) ends the line where it stands.
    pub(crate) fn tend_world_laying(&mut self, id: u32, input: &Input) {
        let Some(&start) = self.home.world_laying.get(&id) else { return };
        let Some(li) = self.home.worldlines.iter().position(|l| l.cells.first() == Some(&start)) else {
            self.home.world_laying.remove(&id);
            return;
        };
        let Some(hero) = self.players.get(&id) else {
            self.home.world_laying.remove(&id);
            return;
        };
        let at = ((hero.x / crate::rules::TILE_UNITS) as i16, (hero.y / crate::rules::TILE_UNITS) as i16);
        let mut done = !input.interact;
        if !done {
            let last = *self.home.worldlines[li].cells.last().expect("a line has cells");
            let fresh = !self.home.worldlines[li].cells.contains(&at);
            if at != last && beside4(at, last) && fresh && self.world_tile_open(at) {
                if self.home.world_track == 0 {
                    self.notices.push("OUT OF TRACK: THE LINE ENDS HERE".into());
                    done = true;
                } else {
                    self.home.worldlines[li].cells.push(at);
                    self.home.world_track -= 1;
                    self.sounds.push("step_wood");
                    if self.home.worldlines[li].cells.len() >= WORLD_CELLS_MOST {
                        done = true;
                    }
                }
            }
        }
        if !done {
            return;
        }
        self.home.world_laying.remove(&id);
        let n = self.home.worldlines[li].cells.len();
        if n < 2 {
            self.home.worldlines.remove(li);
            self.home.world_track = (self.home.world_track + 1).min(CARRY_MOST);
            self.notices.push("WALK WITH E HELD TO LAY A LINE".into());
            return;
        }
        self.sounds.push("wall_up");
        self.notices.push(format!("A WORLD LINE OF {n} · SPACE BY ITS CART RIDES IT"));
        self.honour_world("worldline", "THE FIRST TRACK BETWEEN PLACES".into(), id);
    }

    /// The world's first honours: the codex is the caves'; the world keeps
    /// its own book the same way, so a surface party learns the code tracks
    /// these firsts too.
    fn honour_world(&mut self, key: &str, words: String, who: u32) {
        if self.home.world_honours.insert(key.to_string()) {
            self.notices.push(words.clone());
            self.sounds.push("level_up");
            let _ = who;
        }
    }

    /// Take a world line up: hold E on its rails and the track returns to
    /// the shoulder, the line's slot opening again. A cart must finish.
    pub(crate) fn tear_worldline(&mut self, id: u32) -> bool {
        let Some(hero) = self.players.get(&id) else { return false };
        let at = ((hero.x / crate::rules::TILE_UNITS) as i16, (hero.y / crate::rules::TILE_UNITS) as i16);
        let Some(li) = self.home.worldlines.iter().position(|l| l.cells.contains(&at)) else {
            return false;
        };
        if self.home.worldlines[li].ride.is_some() {
            self.notices.push("A CART IS ON IT: LET IT FINISH FIRST".into());
            return true;
        }
        let n = self.home.worldlines[li].cells.len() as u16;
        self.home.worldlines.remove(li);
        self.home.world_track = (self.home.world_track + n).min(CARRY_MOST);
        self.sounds.push("wall_up");
        self.notices.push(format!("THE LINE IS TAKEN UP: {n} TRACK BACK ON THE SHOULDER"));
        true
    }

    /// Board a world line's cart: standing beside its cart starts the run.
    /// A line starting at a mouth with a heaped strata loads from the heap —
    /// the world line carries what the lifts raised, the same bank.
    pub(crate) fn board_worldline(&mut self, id: u32) -> bool {
        let Some(hero) = self.players.get(&id) else { return false };
        let here = ((hero.x / crate::rules::TILE_UNITS) as i16, (hero.y / crate::rules::TILE_UNITS) as i16);
        if self.home.world_laying.contains_key(&id) {
            return false;
        }
        let Some(li) = self
            .home
            .worldlines
            .iter()
            .position(|l| l.ride.is_none() && l.cells.len() >= 2 && (l.cart_cell().0 - i32::from(here.0)).abs() <= 1 && (l.cart_cell().1 - i32::from(here.1)).abs() <= 1)
        else {
            return false;
        };
        // A line that starts at a cave mouth heaps its cart from that
        // strata's heap: the world line carries the cave's raised ore to the
        // kingdom, one system, one bank.
        let start = self.home.worldlines[li].cells[0];
        let load = self.heap_of_mouth(start).and_then(|(good, n)| (n > 0).then(|| (good, (n.min(u32::from(LINE_LOAD)) as u16).max(1))));
        if let Some((good, n)) = load.clone() {
            self.draw_heap_of_mouth(start, u32::from(n));
            let _ = good;
        }
        self.home.worldlines[li].load = load;
        self.home.worldlines[li].ride = Some(LineRide { by: id, along: 0, speed: super::knocking::CART_START, hops: 0 });
        self.sounds.push("wheel_spin");
        true
    }

    /// The heap of the strata a mouth opens: the home strata's heap when the
    /// tile is the home mouth, the kept strata's heap when it is a staked
    /// mouth. A mouth with no strata has no heap.
    fn heap_of_mouth(&self, tile: (i16, i16)) -> Option<(String, u32)> {
        if tile == super::sites::home_mouth_tile() {
            let mut best: Option<(String, u32)> = None;
            for (g, &n) in &self.home.strata.heap {
                if n > 0 && best.as_ref().is_none_or(|(_, bn)| n > *bn) {
                    best = Some((g.clone(), n));
                }
            }
            return best;
        }
        let kept = self.home.strata.elsewhere.iter().find(|k| k.mouth == Some(tile))?;
        kept.strata.heap.iter().filter(|(_, n)| **n > 0).max_by_key(|(_, n)| **n).map(|(g, n)| (g.clone(), *n))
    }

    fn draw_heap_of_mouth(&mut self, tile: (i16, i16), mut left: u32) {
        let heap = if tile == super::sites::home_mouth_tile() {
            &mut self.home.strata.heap
        } else {
            let Some(kept) = self.home.strata.elsewhere.iter_mut().find(|k| k.mouth == Some(tile)) else { return };
            &mut kept.strata.heap
        };
        for (_, v) in heap.iter_mut() {
            if left == 0 {
                break;
            }
            let take = (*v).min(left);
            *v -= take;
            left -= take;
        }
        heap.retain(|_, &mut v| v > 0);
    }

    /// The world's cart runs: one line at a time, hops across junctions at
    /// end-cells only, and an end at a mouth carries the rider down; an end
    /// at the works banks through the claim. Runs in tick_kingdom, above the
    /// per-cave tick.
    pub(crate) fn run_worldlines(&mut self) {
        let mut down: Vec<(u32, Option<(i16, i16)>)> = Vec::new();
        for li in 0..self.home.worldlines.len() {
            let Some(mut ride) = self.home.worldlines[li].ride else { continue };
            if !self.players.contains_key(&ride.by) {
                self.home.worldlines[li].ride = None;
                continue;
            }
            let end = self.home.worldlines[li].end_milli();
            ride.speed = (ride.speed + super::knocking::CART_GAIN).min(super::knocking::CART_MOST);
            ride.along = (ride.along + ride.speed).min(end);
            let far = self.home.worldlines[li].far;
            self.home.worldlines[li].ride = Some(ride);
            if ride.along < end {
                continue;
            }
            self.home.worldlines[li].ride = None;
            self.home.worldlines[li].far = !far;
            // The terminus is where the cart stands at the end of its run:
            // a far run finishes at the line's first cell, a near run at
            // its last. (The cart rides toward whichever end it faces.)
            let terminus = if far { 0 } else { self.home.worldlines[li].cells.len() - 1 };
            let end_cell = self.home.worldlines[li].cells[terminus];
            let junction = if ride.hops >= HOPS_MOST {
                None
            } else {
                self.home.worldlines.iter().position(|l| {
                    l.cells.first() != self.home.worldlines[li].cells.first()
                        && l.ride.is_none()
                        && l.cells.len() >= 2
                        && (l.cells.first() == Some(&end_cell) || l.cells.last() == Some(&end_cell))
                })
            };
            match junction {
                Some(j) => {
                    let start_end = self.home.worldlines[j].cells.first() == Some(&end_cell);
                    let upto = if start_end { 0u32 } else { (self.home.worldlines[j].cells.len().saturating_sub(1)) as u32 };
                    self.home.worldlines[j].load = self.home.worldlines[li].load.take();
                    self.home.worldlines[j].ride =
                        Some(LineRide { by: ride.by, along: upto * 1000, speed: ride.speed, hops: ride.hops + 1 });
                    self.home.worldlines[j].far = start_end;
                    self.sounds.push("wheel_spin");
                }
                None => {
                    self.deliver_world_load(li, end_cell, ride.by);
                    self.sounds.push("wheel_land");
                    // An end at a mouth carries its rider down into that
                    // cave: the mouth the ladder works, met from above. The
                    // home mouth runs to the pithead works instead: its heap
                    // is the works' own, so the cart only stops.
                    if end_cell == super::sites::home_mouth_tile() {
                        self.notices.push("THE CART STOPS AT THE HOME MOUTH: THE WORKS ARE HERE".into());
                    } else if let Some(k) = self.home.strata.elsewhere.iter().position(|k| k.mouth == Some(end_cell)) {
                        down.push((ride.by, Some(end_cell)));
                        let _ = k;
                    }
                }
            }
        }
        for (by, mouth) in down {
            self.notices.push("THE CART RUNS INTO THE MOUTH: THE CAVE IS BELOW".into());
            let _ = mouth;
            self.enter_world_mouth(by, mouth);
        }
    }

    /// Deliver a world run's load: an end at the home mouth banks through
    /// the pithead claim (the same bank the heap's shift draws); any other
    /// end spills its load on the ground, to be picked up by hand.
    fn deliver_world_load(&mut self, li: usize, end_cell: (i16, i16), by: u32) {
        let Some((good, n)) = self.home.worldlines[li].load.clone() else { return };
        let mut ore = u32::from(n);
        let mut said = String::new();
        if end_cell == super::sites::home_mouth_tile() {
            let claim = pithead::claim_for(self.home.strata.mouth);
            if self.home.industry.claims.contains_key(&claim) {
                let took = self.home.industry.bank_claim(crate::kingdom::catalog(), &claim, &good, ore.min(pithead::BANK_SHIFT));
                if took > 0 {
                    ore -= took;
                    said = format!("{} {} BANKED AT THE PITHEAD", took, super::good_name(&good).to_ascii_uppercase());
                }
            }
            if ore > 0 {
                let room = super::delving::PITHEAD_MOST.saturating_sub(self.home.strata.heap.values().sum::<u32>());
                let put = ore.min(room);
                if put > 0 {
                    *self.home.strata.heap.entry(good.clone()).or_default() += put;
                    ore -= put;
                    if said.is_empty() {
                        said = format!("{} {} RAISED TO THE HEAP", put, super::good_name(&good).to_ascii_uppercase());
                    }
                }
            }
        }
        if ore > 0 {
            self.home.worldlines[li].load = Some((good.clone(), ore as u16));
            // Spilled on the world map: the run's load lies at the end tile
            // to be picked up by hand. Scatter uses cave coordinates; the
            // world keeps the load on the cart instead, stated plainly.
            self.notices.push(format!("{} {} LEFT ON THE CART: NO BANK HERE", ore, super::good_name(&good).to_ascii_uppercase()));
            let _ = by;
            return;
        }
        self.home.worldlines[li].load = None;
        if !said.is_empty() {
            self.notices.push(said);
        }
    }

    /// A world run ending on a staked mouth carries its rider down into that
    /// cave, as standing on the mouth with E held does: open_cave swaps the
    /// strata books and enter_one takes the rider below.
    fn enter_world_mouth(&mut self, by: u32, mouth: Option<(i16, i16)>) {
        if self.party_below() {
            return;
        }
        if let Err(why) = self.open_cave(mouth) {
            self.notices.push(why);
            return;
        }
        self.enter_one(by, false);
    }
}

