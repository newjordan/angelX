//! The cart run: riding a loaded cart down a head's track to the ladder.
//!
//! At a head with track and carts, dash jumps into a cart heaped from the
//! pile. The cart gathers speed down the track; every bend flashes BRAKE,
//! and dash in the moments before it (the window) checks the cart round
//! it. Take a bend too fast and the cart jumps the rails: the knight is
//! thrown off there and the load spills back onto the track's foot. Bring
//! it home and the load lands at the ladder with a bonus for a clean run,
//! and the knight is at the ladder: the fastest way back up a long gallery.
use super::delving;
use crate::rules::Run;
use serde::{Deserialize, Serialize};

pub const SPEED_START: u32 = 120;
pub const SPEED_MOST: u32 = 900;
pub const ACCEL: u32 = 12;
pub const SAFE_BEND: u32 = 420;
pub const BRAKED: u32 = 250;
pub const WINDOW_CELLS: u32 = 3;
pub const RUN_LOAD: u16 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ride {
    pub head: u16,
    pub along: u32,
    pub speed: u32,
    pub load: u16,
    pub bends: u8,
    pub braked: bool,
    #[serde(default)]
    pub checked: u8,
    #[serde(default)]
    pub ticks: u32,
}

pub fn bends(track: &[(i16, i16)]) -> Vec<usize> {
    (1..track.len().saturating_sub(1))
        .filter(|&i| {
            let a = (track[i].0 - track[i - 1].0, track[i].1 - track[i - 1].1);
            let b = (track[i + 1].0 - track[i].0, track[i + 1].1 - track[i].1);
            a != b
        })
        .collect()
}

impl Ride {
    pub fn cell(&self) -> usize {
        (self.along / 1000) as usize
    }

    pub fn bend_ahead(&self, track: &[(i16, i16)]) -> Option<(usize, u32)> {
        let here = self.cell();
        bends(track).into_iter().find(|&b| b >= here).map(|b| (b, (b - here) as u32))
    }
}

impl Run {
    pub(crate) fn start_ride(&mut self, id: u32) {
        if self.caves.rides.contains_key(&id) {
            return;
        }
        let Some(k) = self.head_here(id) else { return };
        let h = &self.home.strata.heads[k];
        if h.track.len() < 2 || h.carts == 0 {
            self.seat_notices.push((id, "A CART RUN WANTS TRACK AND A CART".into()));
            return;
        }
        if h.pile == 0 {
            self.seat_notices.push((id, "NOTHING TO RIDE OUT: THE PILE IS EMPTY".into()));
            return;
        }
        let load = h.pile.min(RUN_LOAD);
        self.home.strata.heads[k].pile -= load;
        self.home.strata.rev += 1;
        self.caves.rides.insert(id, Ride { head: k as u16, along: 0, speed: SPEED_START, load, bends: 0, braked: false, checked: 0, ticks: 0 });
        self.sounds.push("door_open");
        self.seat_notices.push((id, "THE CART RUN: DASH BEFORE EACH BEND TO BRAKE".into()));
    }

    pub(crate) fn tend_ride(&mut self, id: u32, dash: bool) {
        let Some(mut ride) = self.caves.rides.get(&id).copied() else { return };
        let Some(head) = self.home.strata.heads.get(usize::from(ride.head)).cloned() else {
            self.caves.rides.remove(&id);
            return;
        };
        if head.track.len() < 2 {
            self.caves.rides.remove(&id);
            return;
        }
        let track = head.track.clone();
        let last = (track.len() - 1) as u32 * 1000;
        if let Some((_, off)) = ride.bend_ahead(&track) {
            if dash && off <= WINDOW_CELLS && !ride.braked {
                ride.braked = true;
                ride.speed = ride.speed.min(BRAKED);
                self.sounds.push("rock_land");
            }
        }
        let before = ride.cell();
        ride.ticks = ride.ticks.saturating_add(1);
        ride.speed = (ride.speed + ACCEL).min(SPEED_MOST);
        ride.along = (ride.along + ride.speed).min(last);
        let now = ride.cell();
        for b in bends(&track).into_iter().filter(|&b| b > before && b <= now) {
            if ride.speed > SAFE_BEND && !ride.braked {
                self.derail(id, &head, ride, b);
                return;
            }
            ride.bends = ride.bends.saturating_add(1);
            if ride.braked {
                ride.checked = ride.checked.saturating_add(1);
            }
            ride.braked = false;
        }
        if let Some(seat) = self.caves.seats.get_mut(&id) {
            let c = track[now.min(track.len() - 1)];
            seat.place(i32::from(c.0), i32::from(c.1));
            seat.cool = 0;
            seat.coast = 0;
        }
        if ride.along >= last {
            self.caves.rides.remove(&id);
            self.ride_home(id, &head, ride);
            return;
        }
        self.caves.rides.insert(id, ride);
    }

    fn derail(&mut self, id: u32, head: &delving::Head, ride: Ride, at: usize) {
        self.caves.rides.remove(&id);
        let c = head.track[at];
        let spilt = ride.load / 3;
        if let Some(h) = self.home.strata.heads.get_mut(usize::from(ride.head)) {
            h.pile = (h.pile + ride.load - spilt).min(delving::PILE_MOST);
        }
        let good = head.good.clone();
        self.scatter_as((i32::from(c.0), i32::from(c.1)), &[(good.as_str(), u32::from(spilt))], true);
        let spot = self.caves.step_off((i32::from(c.0), i32::from(c.1)));
        if let Some(seat) = self.caves.seats.get_mut(&id) {
            seat.place(spot.0, spot.1);
        }
        let tick = self.tick as u32;
        self.caves.burst(tick, i32::from(c.0), i32::from(c.1), super::BURST_CRUMBLE);
        self.sounds.push("hit_blast");
        self.seat_notices.push((id, "OFF THE RAILS! TOO FAST INTO THE BEND".into()));
    }

    fn ride_home(&mut self, id: u32, head: &delving::Head, ride: Ride) {
        let all = super::cartrun::bends(&head.track).len() as u8;
        let clean = all > 0 && ride.bends >= all;
        let bonus = (u16::from(ride.checked) * 2).min(ride.load / 2);
        let n = u32::from(ride.load + bonus);
        let landing = self.home.strata.landings.entry(head.layer).or_default();
        let room = super::haulage::LANDING_MOST.saturating_sub(landing.values().sum());
        let put = n.min(room);
        if put > 0 {
            *landing.entry(head.good.clone()).or_default() += put;
        }
        if landing.is_empty() {
            self.home.strata.landings.remove(&head.layer);
        }
        let back = u32::from(ride.load).saturating_sub(put) as u16;
        if back > 0 {
            if let Some(h) = self.home.strata.heads.get_mut(usize::from(ride.head)) {
                h.pile = (h.pile + back).min(delving::PILE_MOST);
            }
        }
        self.home.strata.rev += 1;
        let ladder = self.caves.ground().landing();
        let spot = self.caves.step_off(ladder);
        if let Some(seat) = self.caves.seats.get_mut(&id) {
            seat.place(spot.0, spot.1);
        }
        self.sounds.push(if clean { "level_up" } else { "spoil_pickup" });
        let secs = |t: u32| format!("{}.{}S", t / 30, t % 30 / 3);
        let best = self.home.strata.run_bests.get(&ride.head).copied();
        let record = clean && best.is_none_or(|b| ride.ticks < b);
        if record {
            self.home.strata.run_bests.insert(ride.head, ride.ticks);
        }
        let line = if record && best.is_some() {
            format!("A NEW BEST RUN: {} · {put} {} TO THE LANDING", secs(ride.ticks), super::good_name(&head.good))
        } else if clean {
            format!("A CLEAN RUN IN {}: {put} {} TO THE LANDING", secs(ride.ticks), super::good_name(&head.good))
        } else {
            format!("HOME: {put} {} TO THE LANDING", super::good_name(&head.good))
        };
        self.seat_notices.push((id, line));
        if clean && all >= 2 {
            self.honour("cartrun", "A CLEAN CART RUN".into(), id);
        }
    }
}
