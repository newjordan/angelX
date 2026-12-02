//! Elevators hung by hand: a lift cage made at the delvers' bench, carried
//! below, and hung on any open floor of a layer with a layer under it. It
//! joins the two where it hangs: the rock under it on the layer below is
//! broken into a landing pocket, and SPACE in the cage rides it down, or up
//! from its foot. A party carries a few; a cave keeps so many.
use super::{strata, world};
use crate::rules::Run;
use serde::{Deserialize, Serialize};

pub const CARRY_MOST: u8 = 3;
pub const ELEVATORS_MOST: usize = 12;
pub const APART: i32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Elevator {
    pub layer: u16,
    pub x: i16,
    pub y: i16,
}

impl Elevator {
    pub fn at(&self) -> (i32, i32) {
        (i32::from(self.x), i32::from(self.y))
    }
}

impl Run {
    pub fn elevator_top(&self, layer: u16, at: (i32, i32)) -> Option<Elevator> {
        self.home.strata.elevators.iter().copied().find(|e| e.layer == layer && e.at() == at)
    }

    pub fn elevator_foot(&self, layer: u16, at: (i32, i32)) -> Option<Elevator> {
        self.home.strata.elevators.iter().copied().find(|e| e.layer + 1 == layer && e.at() == at)
    }

    pub(crate) fn hang_cage(&mut self, id: u32) -> bool {
        if self.home.strata.cages == 0 {
            return false;
        }
        let Some(seat) = self.caves.seats.get(&id).copied() else { return false };
        let at = (i32::from(seat.x), i32::from(seat.y));
        let depth = self.caves.depth;
        let say = |run: &mut Run, line: &str| run.seat_notices.push((id, line.to_string()));
        if depth == 0 || self.caves.knock.is_some() {
            return false;
        }
        let below = depth + 1;
        if below > strata::DEEPEST || below > self.caves.sunk.max(1) {
            say(self, "NO LAYER UNDER THIS ONE YET: SINK ITS SHAFT FIRST");
            return true;
        }
        if !self.caves.cell(at.0, at.1).is_some_and(|c| c.open() && c.fluid == world::FLUID_NONE) {
            say(self, "A CAGE HANGS OVER DRY OPEN FLOOR");
            return true;
        }
        let ground = self.caves.ground();
        let crowded = [ground.landing(), ground.way_down()].iter().any(|p| super::mines::chebyshev(*p, at) < APART)
            || self.home.strata.elevators.iter().any(|e| (e.layer == depth || e.layer + 1 == depth) && super::mines::chebyshev(e.at(), at) < APART);
        if crowded {
            say(self, "TOO NEAR ANOTHER WAY UP OR DOWN");
            return true;
        }
        if self.home.strata.elevators.len() >= ELEVATORS_MOST {
            say(self, "THE CAVE KEEPS ALL THE ELEVATORS IT CAN");
            return true;
        }
        self.home.strata.cages -= 1;
        self.home.strata.elevators.push(Elevator { layer: depth, x: at.0 as i16, y: at.1 as i16 });
        self.home.strata.rev += 1;
        self.caves.feet.push((below, at.0, at.1));
        self.sounds.push("wall_up");
        self.cues.push("cave-elevator".into());
        self.seat_notices.push((id, format!("A CAGE HUNG · SPACE IN IT RIDES DOWN TO LAYER {below}")));
        self.honour("elevator", "THE FIRST CAGE HUNG BY HAND".into(), id);
        true
    }

    pub(crate) fn ride_elevator(&mut self, id: u32) -> bool {
        let Some(seat) = self.caves.seats.get(&id).copied() else { return false };
        let at = (i32::from(seat.x), i32::from(seat.y));
        let depth = self.caves.depth;
        let to = if let Some(e) = self.elevator_top(depth, at) {
            e.layer + 1
        } else if let Some(e) = self.elevator_foot(depth, at) {
            e.layer
        } else {
            return false;
        };
        self.caves.lifts_to.push((id, to, at));
        self.sounds.push("descend");
        true
    }

    pub(crate) fn tend_elevators(&mut self) {
        let feet = std::mem::take(&mut self.caves.feet);
        for (layer, x, y) in feet {
            let kept = self.home.strata.dug.get(&layer).cloned().unwrap_or_default();
            let made = self.caves.below(layer, kept);
            let field = self.caves.deep.entry(layer).or_insert(made);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let (cx, cy) = (x + dx, y + dy);
                    if cx < 2 || cy < 2 || cx >= world::MAP_W - 2 || cy >= world::MAP_H - 2 {
                        continue;
                    }
                    let Some(mut c) = field.cell(cx, cy) else { continue };
                    if !(c.wall() || c.rubble()) && c.fluid == world::FLUID_NONE {
                        continue;
                    }
                    c.flags &= !(world::FL_WALL | world::FL_BRICK | world::FL_HARD | world::FL_LOOSE | world::FL_SEALED | world::FL_WOOD | world::FL_RUBBLE);
                    c.flags |= world::FL_FRESH;
                    c.fluid = world::FLUID_NONE;
                    c.amount = 0;
                    c.integrity = 0;
                    c.swings = 0;
                    field.record(cx, cy, &c);
                }
            }
        }
        let rides = std::mem::take(&mut self.caves.lifts_to);
        for (id, to, at) in rides {
            self.move_to_layer(id, to);
            if self.caves.depth_of(id) != Some(to) {
                continue;
            }
            let field = if to == 0 { &mut self.caves } else { self.caves.deep.get_mut(&to).expect("the layer just moved to") };
            if field.cell(at.0, at.1).is_some_and(|c| c.open()) {
                if let Some(s) = field.seats.get_mut(&id) {
                    s.place(at.0, at.1);
                    s.cool = 0;
                }
            }
            field.dash_down.insert(id, true);
        }
    }
}
