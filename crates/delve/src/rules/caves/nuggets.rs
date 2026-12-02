//! Loose ore on a layer's floor: what a blast threw past the setter's pack
//! and what a cart spilled off the rails. It lies where it fell, glinting,
//! until a knight walks over it and takes it up, as far as their pack holds.
//! A floor holds so much; past that the rest is mucked out to the landing
//! (as far as the landing has room). Spilt ore was won once already: taking
//! it up again is no strike score.
use super::{mines, strata};
use crate::rules::Run;
use serde::{Deserialize, Serialize};

pub const NUGGETS_MOST: usize = 48;
pub const HEAP_MOST: u8 = 2;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nugget {
    pub x: i16,
    pub y: i16,
    pub good: String,
    pub n: u8,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub spilt: bool,
}

const WALK_ROOM: i32 = 6;

fn ring(at: (i32, i32)) -> impl Iterator<Item = (i32, i32)> {
    (0..5).flat_map(move |r: i32| {
        (-r..=r).flat_map(move |dy| (-r..=r).map(move |dx| (dx, dy))).filter(move |(dx, dy)| dx.abs().max(dy.abs()) == r).map(move |(dx, dy)| (at.0 + dx, at.1 + dy))
    })
}

impl Run {
    pub(crate) fn scatter(&mut self, at: (i32, i32), over: &[(&str, u32)]) {
        self.scatter_as(at, over, false);
    }

    pub(crate) fn scatter_as(&mut self, at: (i32, i32), over: &[(&str, u32)], spilt: bool) {
        let mut left: Vec<(String, u32)> = over.iter().filter(|(_, n)| *n > 0).map(|(g, n)| ((*g).to_string(), *n)).collect();
        if left.is_empty() {
            return;
        }
        let walk = self.walk_from(at);
        let cells: Vec<(i32, i32)> = ring(at)
            .filter(|c| walk.contains(c))
            .filter(|&(x, y)| self.caves.cell(x, y).is_some_and(|c| c.open() && c.fluid == 0))
            .filter(|&(x, y)| !self.caves.nuggets.iter().any(|g| (i32::from(g.x), i32::from(g.y)) == (x, y)))
            .collect();
        let mut cells = cells.into_iter();
        while let Some((good, n)) = left.first_mut() {
            if self.caves.nuggets.len() >= NUGGETS_MOST {
                break;
            }
            let Some((x, y)) = cells.next() else { break };
            let take = (*n).min(u32::from(HEAP_MOST)) as u8;
            self.caves.nuggets.push(Nugget { x: x as i16, y: y as i16, good: good.clone(), n: take, spilt });
            *n -= u32::from(take);
            if *n == 0 {
                left.remove(0);
            }
        }
        let rest: Vec<(&'static str, u32)> =
            left.iter().filter_map(|(g, n)| strata::good_index(g).map(|i| (strata::GOODS[i], *n))).collect();
        self.muck_to_landing(&rest);
    }

    fn walk_from(&self, at: (i32, i32)) -> std::collections::BTreeSet<(i32, i32)> {
        let mut seen = std::collections::BTreeSet::from([at]);
        let mut queue = std::collections::VecDeque::from([at]);
        while let Some((x, y)) = queue.pop_front() {
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                let next = (x + dx, y + dy);
                if mines::chebyshev(next, at) > WALK_ROOM || seen.contains(&next) {
                    continue;
                }
                if self.caves.cell(next.0, next.1).is_some_and(|c| !c.wall()) {
                    seen.insert(next);
                    queue.push_back(next);
                }
            }
        }
        seen
    }

    pub(crate) fn tend_nuggets(&mut self, id: u32) {
        if self.caves.nuggets.is_empty() {
            return;
        }
        let Some(mut seat) = self.caves.seats.get(&id).copied() else { return };
        let here = (i32::from(seat.x), i32::from(seat.y));
        let mut took = 0u32;
        let mut firsts = Vec::new();
        for g in self.caves.nuggets.iter_mut().filter(|g| mines::chebyshev(here, (i32::from(g.x), i32::from(g.y))) <= 1) {
            let got = seat.stow(&g.good, g.n);
            g.n -= got;
            if got > 0 {
                if strata::is_ore(&g.good) && !g.spilt {
                    took += u32::from(got);
                }
                firsts.push(g.good.clone());
            }
        }
        if firsts.is_empty() {
            return;
        }
        self.caves.nuggets.retain(|g| g.n > 0);
        self.caves.seats.insert(id, seat);
        self.sounds.push("spoil_pickup");
        self.strike_score(id, took);
        firsts.dedup();
        for good in firsts {
            self.honour_good(id, &good);
        }
    }
}
