//! Track laid by hand: a roll of track made at the delvers' bench, carried
//! below and laid as a knight walks with E held, cell by cell behind them.
//! Letting go of E ends the line and sets a cart at its start. SPACE beside
//! the cart rides it, gathering speed, to the line's other end; if that end
//! is an elevator's top or foot, the elevator takes the rider on. Lines are
//! the cave's, kept with its strata; the track carried is the party's.
use super::{knocking, world};
use crate::rules::{Input, Run};
use serde::{Deserialize, Serialize};

pub const ROLL: u16 = 12;
pub const CARRY_MOST: u16 = 48;
pub const LINES_MOST: usize = 16;
pub const LINE_CELLS_MOST: usize = 96;
/// The most a hand line's cart can heap from a mine head's pile and carry
/// over the network: the cart run's load, so a line the head adopts moves
/// what its own carts move.
pub const LINE_LOAD: u16 = super::cartrun::RUN_LOAD;
/// Junctions a rider may be handed across in one cart run: enough to cross
/// a network of lines, and a hard stop on a closed loop of them.
pub const HOPS_MOST: u8 = 6;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandLine {
    pub layer: u16,
    pub cells: Vec<(i16, i16)>,
    #[serde(default)]
    pub far: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ride: Option<LineRide>,
    /// Ore heaped on this line's cart while it runs: taken from the pile of
    /// the head whose face the line starts at when boarded, carried across
    /// junctions, and delivered (or spilled) where the run ends. None while
    /// no cart is loaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<(String, u16)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineRide {
    pub by: u32,
    pub along: u32,
    pub speed: u32,
    /// Junctions a rider has already been handed across: capped so a
    /// closed loop of lines cannot carry a rider forever.
    #[serde(default)]
    pub hops: u8,
}

impl HandLine {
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

    pub fn cart_cell(&self) -> (i32, i32) {
        self.cell(((self.cart_milli() + 500) / 1000) as usize)
    }

    pub fn cart_px(&self) -> (i32, i32) {
        let m = self.cart_milli();
        let i = (m / 1000) as usize;
        let f = (m % 1000) as i32;
        let a = self.cell(i);
        let b = self.cell(i + 1);
        let pa = (a.0 * world::CELL + world::CELL / 2, a.1 * world::CELL + world::CELL / 2);
        let pb = (b.0 * world::CELL + world::CELL / 2, b.1 * world::CELL + world::CELL / 2);
        (pa.0 + (pb.0 - pa.0) * f / 1000, pa.1 + (pb.1 - pa.1) * f / 1000)
    }
}

fn beside4(a: (i32, i32), b: (i32, i32)) -> bool {
    (a.0 - b.0).abs() + (a.1 - b.1).abs() == 1
}

impl Run {
    /// Whether one cell of a hand line still carries a cart: closed or wet
    /// ground under rails laid by hand stops a cart there, the same
    /// standard a mine head's track is held to each shift.
    fn line_blocked_at(&self, layer: u16, cell: (i16, i16)) -> bool {
        let kept;
        let field = match (layer == self.caves.depth, self.caves.deep.get(&layer)) {
            (true, _) => &self.caves,
            (false, Some(f)) => f,
            (false, None) => {
                kept = self.caves.below(layer, self.home.strata.dug.get(&layer).cloned().unwrap_or_default());
                &kept
            }
        };
        !field.cell(i32::from(cell.0), i32::from(cell.1)).is_some_and(|c| c.open() && c.fluid == world::FLUID_NONE)
    }
}

pub fn sound_cells(cells: &[(i16, i16)]) -> bool {
    let on = |c: &(i16, i16)| c.0 >= 0 && c.1 >= 0 && i32::from(c.0) < world::MAP_W && i32::from(c.1) < world::MAP_H;
    (2..=LINE_CELLS_MOST).contains(&cells.len())
        && cells.iter().all(on)
        && cells.windows(2).all(|w| beside4((w[0].0.into(), w[0].1.into()), (w[1].0.into(), w[1].1.into())))
}

impl Run {
    fn line_at(&self, layer: u16, start: (i16, i16)) -> Option<usize> {
        self.home.strata.handlines.iter().position(|l| l.layer == layer && l.cells.first() == Some(&start))
    }

    pub(crate) fn start_line(&mut self, id: u32) -> bool {
        if self.home.strata.track == 0 || self.caves.knock.is_some() {
            return false;
        }
        let Some(seat) = self.caves.seats.get(&id).copied() else { return false };
        let at = (i32::from(seat.x), i32::from(seat.y));
        let depth = self.caves.depth;
        if !self.caves.cell(at.0, at.1).is_some_and(|c| c.open() && c.fluid == world::FLUID_NONE) {
            self.seat_notices.push((id, "TRACK GOES ON DRY OPEN FLOOR".into()));
            return true;
        }
        if self.home.strata.handlines.iter().any(|l| l.layer == depth && l.cells.contains(&(at.0 as i16, at.1 as i16))) {
            self.seat_notices.push((id, "TRACK LIES HERE ALREADY".into()));
            return true;
        }
        if self.home.strata.handlines.len() >= LINES_MOST {
            self.seat_notices.push((id, "THE CAVE KEEPS ALL THE LINES IT CAN".into()));
            return true;
        }
        let start = (at.0 as i16, at.1 as i16);
        self.home.strata.handlines.push(HandLine { layer: depth, cells: vec![start], far: false, ride: None, load: None });
        self.home.strata.track -= 1;
        self.home.strata.rev += 1;
        self.caves.laying.insert(id, start);
        self.sounds.push("step_wood");
        self.seat_notices.push((id, "LAYING TRACK: WALK WITH E HELD · LET GO TO END THE LINE".into()));
        true
    }

    pub(crate) fn tend_laying(&mut self, id: u32, input: &Input) {
        let Some(&start) = self.caves.laying.get(&id) else { return };
        let depth = self.caves.depth;
        let Some(li) = self.line_at(depth, start) else {
            self.caves.laying.remove(&id);
            return;
        };
        let Some(seat) = self.caves.seats.get(&id).copied() else {
            self.caves.laying.remove(&id);
            return;
        };
        let at = (i32::from(seat.x), i32::from(seat.y));
        let mut done = !input.interact;
        if !done {
            let line = &self.home.strata.handlines[li];
            let last = line.cell(line.cells.len() - 1);
            let dry = |c: (i32, i32)| self.caves.cell(c.0, c.1).is_some_and(|cell| cell.open() && cell.fluid == world::FLUID_NONE);
            let mut steps: Vec<(i32, i32)> = Vec::new();
            if at != last && dry(at) {
                if beside4(at, last) {
                    steps.push(at);
                } else if (at.0 - last.0).abs() == 1 && (at.1 - last.1).abs() == 1 {
                    if let Some(mid) = [(at.0, last.1), (last.0, at.1)].into_iter().find(|&c| dry(c) && !line.cells.contains(&(c.0 as i16, c.1 as i16))) {
                        steps.push(mid);
                        steps.push(at);
                    }
                }
            }
            for step in steps {
                let fresh = !self.home.strata.handlines[li].cells.contains(&(step.0 as i16, step.1 as i16));
                if !fresh {
                    continue;
                }
                if self.home.strata.track == 0 {
                    self.seat_notices.push((id, "OUT OF TRACK: THE LINE ENDS HERE".into()));
                    done = true;
                    break;
                }
                self.home.strata.handlines[li].cells.push((step.0 as i16, step.1 as i16));
                self.home.strata.track -= 1;
                self.home.strata.rev += 1;
                self.sounds.push("step_wood");
                if self.home.strata.handlines[li].cells.len() >= LINE_CELLS_MOST {
                    done = true;
                    break;
                }
            }
        }
        if !done {
            return;
        }
        self.caves.laying.remove(&id);
        let n = self.home.strata.handlines[li].cells.len();
        if n < 2 {
            self.home.strata.handlines.remove(li);
            self.home.strata.track = (self.home.strata.track + 1).min(CARRY_MOST);
            self.seat_notices.push((id, "WALK WITH E HELD TO LAY A LINE".into()));
            return;
        }
        self.home.strata.rev += 1;
        self.sounds.push("wall_up");
        let line = self.home.strata.handlines[li].clone();
        let taken = self.head_takes_line(&line);
        if let Some(k) = taken {
            self.home.strata.heads[k].track = line.cells.clone();
            self.home.strata.run_bests.remove(&(k as u16));
            self.home.strata.rev += 1;
            self.seat_notices.push((id, format!("THE HEAD'S TRACK: {n} CELLS · HOLD E THERE FOR A CART")));
            self.honour("track", "THE FIRST TRACK LAID".into(), id);
            return;
        }
        self.seat_notices.push((id, format!("A LINE OF {n} · SPACE BY ITS CART RIDES IT")));
        self.honour("handline", "THE FIRST LINE LAID BY HAND".into(), id);
        if self.home.strata.handlines[li].layer == 0 {
            self.honour("groundline", "THE FIRST LINE LAID ON THE GROUND".into(), id);
        }
    }

    /// A finished line becomes a mine head's track when it starts at that
    /// head's face: the head's carts then run it, and the cave's haulage
    /// flows along what was laid by hand.
    fn head_takes_line(&self, line: &HandLine) -> Option<usize> {
        let depth = self.caves.depth;
        let face = *line.cells.first()?;
        self.home
            .strata
            .heads
            .iter()
            .position(|h| h.layer == depth && h.front == face && sound_cells(&line.cells))
    }

    /// The inverse of laying: hold E on a line's own track and the line is
    /// taken up, its cells back on the shoulder as carried track (the
    /// cave's line slots open again). A cart on it must finish first; a
    /// head's adopted track is its own copy and keeps running.
    pub(crate) fn tear_line(&mut self, id: u32) -> bool {
        if self.caves.laying.contains_key(&id) {
            return false;
        }
        let Some(seat) = self.caves.seats.get(&id).copied() else { return false };
        let at = (i32::from(seat.x), i32::from(seat.y));
        let depth = self.caves.depth;
        let Some(li) = self
            .home
            .strata
            .handlines
            .iter()
            .position(|l| l.layer == depth && l.cells.contains(&(at.0 as i16, at.1 as i16)))
        else {
            return false;
        };
        if self.home.strata.handlines[li].ride.is_some() {
            self.seat_notices.push((id, "A CART IS ON IT: LET IT FINISH FIRST".into()));
            return true;
        }
        let n = self.home.strata.handlines[li].cells.len() as u16;
        self.home.strata.handlines.remove(li);
        self.home.strata.track = (self.home.strata.track + n).min(CARRY_MOST);
        self.home.strata.rev += 1;
        self.sounds.push("wall_up");
        self.seat_notices.push((id, format!("THE LINE IS TAKEN UP: {n} TRACK BACK ON THE SHOULDER")));
        true
    }

    pub(crate) fn board_line(&mut self, id: u32) -> bool {
        let Some(seat) = self.caves.seats.get(&id).copied() else { return false };
        let here = (i32::from(seat.x), i32::from(seat.y));
        let depth = self.caves.depth;
        if self.caves.laying.contains_key(&id) {
            return false;
        }
        let Some(li) = self
            .home
            .strata
            .handlines
            .iter()
            .position(|l| l.layer == depth && l.ride.is_none() && l.cells.len() >= 2 && super::mines::chebyshev(l.cart_cell(), here) <= 1)
        else {
            return false;
        };
        // A knight standing ON a line's own rails boards its cart even at a
        // head's face: on the rails the hand line has precedence over the
        // head's cart run, so a line laid from the face can be loaded and
        // ridden without stepping off its first cell.
        if self.head_here(id).is_some() {
            let on_rails = self.home.strata.handlines[li].cells.contains(&(here.0 as i16, here.1 as i16));
            if !on_rails {
                return false;
            }
        }
        let cart = self.home.strata.handlines[li].cart_cell();
        if self.line_blocked_at(depth, (cart.0 as i16, cart.1 as i16)) {
            self.seat_notices.push((id, "THE LINE WILL NOT CARRY: ITS GROUND IS CLOSED OR WET".into()));
            return false;
        }
        // A line that starts at a head's face heaps its cart from that
        // head's pile — the same load a cart run takes — and carries it to
        // the end of the network. An empty pile still rides (the knight may
        // want the trip) but carries nothing.
        let load = match self.head_face_of(&self.home.strata.handlines[li]) {
            Some(k) if self.home.strata.heads[k].pile > 0 => {
                let good = self.home.strata.heads[k].good.clone();
                let n = self.home.strata.heads[k].pile.min(LINE_LOAD);
                self.home.strata.heads[k].pile -= n;
                self.home.strata.rev += 1;
                Some((good, n))
            }
            _ => None,
        };
        self.home.strata.handlines[li].load = load;
        self.home.strata.handlines[li].ride = Some(LineRide { by: id, along: 0, speed: knocking::CART_START, hops: 0 });
        let at = self.home.strata.handlines[li].cart_cell();
        if let Some(s) = self.caves.seats.get_mut(&id) {
            s.place(at.0, at.1);
            s.cool = 2;
        }
        self.sounds.push("wheel_spin");
        true
    }

    /// True when the knight stands on a cell of a hand line on this layer:
    /// on the rails a line's cart takes precedence over a head's cart run.
    pub(crate) fn on_handline(&self, id: u32) -> bool {
        let depth = self.caves.depth;
        self.caves
            .seats
            .get(&id)
            .is_some_and(|s| self.home.strata.handlines.iter().any(|l| l.layer == depth && l.cells.contains(&(s.x, s.y))))
    }

    fn head_face_of(&self, line: &HandLine) -> Option<usize> {
        let depth = self.caves.depth;
        let face = *line.cells.first()?;
        self.home.strata.heads.iter().position(|h| h.layer == depth && h.front == face)
    }

    pub(crate) fn run_lines(&mut self) {
        let depth = self.caves.depth;
        let mut exits: Vec<(u32, i32, i32)> = Vec::new();
        for li in 0..self.home.strata.handlines.len() {
            let line = &self.home.strata.handlines[li];
            if line.layer != depth {
                continue;
            }
            let Some(mut ride) = line.ride else { continue };
            if !self.caves.seats.contains_key(&ride.by) {
                self.home.strata.handlines[li].ride = None;
                continue;
            }
            let end = line.end_milli();
            ride.speed = (ride.speed + knocking::CART_GAIN).min(knocking::CART_MOST);
            let was = ride.along;
            ride.along = (ride.along + ride.speed).min(end);
            let far = line.far;
            // The ground under a hand line can close while its cart runs:
            // the cart halts on the last sound cell before the break in
            // the span it crossed this tick, and the rider steps off
            // there — the same standard a mine head's track is held to
            // each shift. Clearing the cell resumes the line.
            let crossed = |i: usize| if far { line.cells.len() - 1 - i } else { i };
            let from = (was / 1000) as usize;
            let to = (ride.along / 1000) as usize;
            let halt = (from..=to)
                .find(|&i| {
                    let c = line.cell(crossed(i));
                    self.line_blocked_at(line.layer, (c.0 as i16, c.1 as i16))
                })
                .map(|i| crossed(i).saturating_sub(1));
            if let Some(stop_i) = halt {
                let stop = line.cell(stop_i);
                self.home.strata.handlines[li].ride = None;
                self.spill_load(li, (stop.0, stop.1));
                if let Some(s) = self.caves.seats.get_mut(&ride.by) {
                    s.place(stop.0, stop.1);
                    s.cool = 2;
                }
                self.sounds.push("wheel_land");
                self.seat_notices.push((ride.by, "THE LINE IS BLOCKED: THE CART STOPS HERE".into()));
                self.home.strata.rev += 1;
                continue;
            }
            let i = (ride.along / 1000) as usize;
            let idx = if far { line.cells.len() - 1 - i } else { i };
            let at = line.cell(idx);
            if let Some(s) = self.caves.seats.get_mut(&ride.by) {
                s.place(at.0, at.1);
                s.cool = 2;
                s.step_dx = 0;
                s.step_dy = 0;
            }
            if ride.along < end {
                self.home.strata.handlines[li].ride = Some(ride);
                continue;
            }
            self.home.strata.handlines[li].ride = None;
            self.home.strata.handlines[li].far = !far;
            // A finished run hands its rider to the next line whose body
            // crosses this end cell: hand-laid lines join into one network
            // a cart runs line to line. Hops cap a closed loop of lines.
            let end_cell = (at.0 as i16, at.1 as i16);
            let junction = if ride.hops >= HOPS_MOST {
                None
            } else {
                self.home.strata.handlines.iter().position(|l| {
                    l.layer == depth
                        && l.cells.first() != self.home.strata.handlines[li].cells.first()
                        && l.ride.is_none()
                        && l.cells.len() >= 2
                        && l.cells.contains(&end_cell)
                })
            };
            match junction {
                Some(j) => {
                    let upto = self.home.strata.handlines[j].cells.iter().position(|&c| c == end_cell).unwrap_or(0) as u32;
                    self.home.strata.handlines[j].load = self.home.strata.handlines[li].load.take();
                    self.home.strata.handlines[j].ride =
                        Some(LineRide { by: ride.by, along: upto * 1000, speed: ride.speed, hops: ride.hops + 1 });
                    self.home.strata.handlines[j].far = upto != 0;
                    self.sounds.push("wheel_spin");
                }
                None => {
                    self.deliver_load(li, (i32::from(end_cell.0), i32::from(end_cell.1)), ride.by);
                    self.sounds.push("wheel_land");
                    let to = if let Some(e) = self.elevator_top(depth, at) {
                        Some(e.layer + 1)
                    } else {
                        self.elevator_foot(depth, at).map(|e| e.layer)
                    };
                    if let Some(to) = to {
                        self.caves.lifts_to.push((ride.by, to, at));
                        self.seat_notices.push((ride.by, format!("THE CART RUNS INTO THE ELEVATOR · LAYER {to}")));
                    } else if depth == 0 && at == self.caves.ground().way_up() {
                        // The rails work the mouth's own door: a line run home to the
                        // exit carries its rider out of the cave, the same way out the
                        // ladder gives — the cart, the ore and the rider all leave.
                        exits.push((ride.by, at.0, at.1));
                        self.seat_notices.push((ride.by, "THE CART RUNS OUT OF THE MOUTH: THE CAVE IS BEHIND YOU".into()));
                    }
                }
            }
        }
        for (by, _, _) in exits {
            self.leave_cave(by);
        }
    }

    /// A load comes off where its run ends. The cart run delivers a head's
    /// load to the layer's landing; a hand network's end stands in for the
    /// ladder. On layer 0 the heap at the cave's mouth takes ore — the
    /// surface terminus: what the lifts raise, the same bank the pithead
    /// works. Above, the layer's landing takes it and the lifts carry on.
    /// A line that ends nowhere in particular spills its load where it
    /// stops, to be picked up by hand.
    fn deliver_load(&mut self, li: usize, end_cell: (i32, i32), by: u32) {
        let Some((good, n)) = self.home.strata.handlines[li].load.clone() else { return };
        let layer = self.home.strata.handlines[li].layer;
        let mut ore = u32::from(n);
        let mut said = String::new();
        if layer == 0 {
            // A surface line run home to the cave's landing ends at the
            // mouth's own face: ore there is at the pithead works, not on
            // the heap — it banks straight to the kingdom, skipping the
            // shift boundary that draws the heap. The works stands or the
            // claim is a stranger: the heap takes it as before.
            let g = self.caves.ground();
            let claim = super::pithead::claim_for(self.home.strata.mouth);
            if end_cell == g.landing() && self.home.industry.claims.contains_key(&claim) {
                let took = self
                    .home
                    .industry
                    .bank_claim(crate::kingdom::catalog(), &claim, &good, ore.min(super::pithead::BANK_SHIFT));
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
        } else {
            let landing = self.home.strata.landings.entry(layer).or_default();
            let room = super::haulage::LANDING_MOST.saturating_sub(landing.values().sum::<u32>());
            let put = ore.min(room);
            if put > 0 {
                *landing.entry(good.clone()).or_default() += put;
                ore -= put;
                said = format!("{} {} TO THE LANDING", put, super::good_name(&good).to_ascii_uppercase());
            }
            if landing.is_empty() {
                self.home.strata.landings.remove(&layer);
            }
        }
        if ore > 0 {
            // Nowhere to put it: it spills where the cart stands, to be
            // picked up like any other nugget.
            self.home.strata.handlines[li].load = Some((good, ore as u16));
            self.spill_load(li, end_cell);
            return;
        }
        self.home.strata.handlines[li].load = None;
        self.home.strata.rev += 1;
        self.seat_notices.push((by, said));
    }

    /// Ore the cart could not carry home lies where it stopped, to be
    /// taken up by hand.
    fn spill_load(&mut self, li: usize, at: (i32, i32)) {
        let Some((good, n)) = self.home.strata.handlines[li].load.take() else { return };
        if n == 0 {
            return;
        }
        self.scatter_as(at, &[(good.as_str(), u32::from(n))], true);
        self.home.strata.rev += 1;
    }
}
