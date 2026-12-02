//! Haulage below: how ore gets from a mine head's pile to the pithead.
//!
//! A head's carts run its track between the head and its layer's landing
//! (the foot of the shaft above), and every shaft's lift raises what reaches
//! its landing one layer, until layer 0 hands it to the pithead. One shift
//! is worked out at once, in whole numbers, with nothing random: a cart's
//! round trip is set by its track's length, a lift's pace by its tier, and
//! what a lift cannot raise waits at its landing for the next shift.
//!
//! This file is pure: it takes what is built and returns what moves and
//! what held it back. `caves.rs` applies it to the kept strata.
use std::collections::BTreeMap;

pub const SHIFT_TICKS: u32 = 300;
pub const CART_LOAD: u32 = 4;
pub const CELL_TICKS: u32 = 6;
pub const BAY_TICKS: u32 = 24;
pub const CARTS_MOST: u8 = 4;
pub const LANDING_MOST: u32 = 96;
pub const LIFTS: [(u32, &str); 5] =
    [(2, "rope and basket"), (6, "windlass"), (16, "horse gin"), (40, "water engine"), (100, "ley lift")];

pub const ENGINE_REACH: [u16; 5] = [0, 5, 15, 40, u16::MAX];

pub fn lift_at(lifts: &BTreeMap<u16, u8>, engine: u8, layer: u16) -> u8 {
    let own = lifts.get(&layer).copied().unwrap_or(0);
    let reach = ENGINE_REACH[usize::from(engine).min(ENGINE_REACH.len() - 1)];
    if layer <= reach { own.max(engine.saturating_sub(1)) } else { own }
}

pub fn served(lifts: &BTreeMap<u16, u8>, engine: u8, layer: u16) -> bool {
    let reach = ENGINE_REACH[usize::from(engine).min(ENGINE_REACH.len() - 1)];
    lifts.get(&layer).is_some_and(|t| *t > 0) || (engine > 0 && layer <= reach)
}

pub fn working_lifts(lifts: &BTreeMap<u16, u8>, engine: u8, deepest: u16) -> BTreeMap<u16, u8> {
    (1..=deepest).filter_map(|d| {
        let t = lift_at(lifts, engine, d);
        (t > 0).then_some((d, t))
    }).collect()
}

pub fn lift_pace(tier: u8) -> u32 {
    LIFTS[usize::from(tier).min(LIFTS.len() - 1)].0
}

pub fn lift_name(tier: u8) -> &'static str {
    LIFTS[usize::from(tier).min(LIFTS.len() - 1)].1
}

pub fn trip_ticks(cells: usize) -> u32 {
    2 * cells as u32 * CELL_TICKS + 2 * BAY_TICKS
}

pub fn cart_pace(carts: u8, cells: usize) -> u32 {
    cart_pace_milli(carts, cells) / 1000
}

pub fn cart_pace_milli(carts: u8, cells: usize) -> u32 {
    if carts == 0 || cells == 0 {
        return 0;
    }
    u32::from(carts) * CART_LOAD * SHIFT_TICKS * 1000 / trip_ticks(cells)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    Flowing,
    NoTrack,
    NoCarts,
    Broken((i16, i16)),
    Carts,
    Lift(u16),
    Idle,
}

impl Held {
    pub fn words(self) -> String {
        match self {
            Held::Flowing => "FLOWING".into(),
            Held::NoTrack => "NO TRACK".into(),
            Held::NoCarts => "NO CARTS".into(),
            Held::Broken(_) => "TRACK BROKEN".into(),
            Held::Carts => "CARTS FULL".into(),
            Held::Lift(d) => format!("LIFT AT {d} FULL"),
            Held::Idle => "IDLE".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub layer: u16,
    pub good: String,
    pub pile: u32,
    pub carts: u8,
    pub track: usize,
    pub broken: Option<(i16, i16)>,
    pub credit: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shift {
    pub taken: Vec<u32>,
    pub held: Vec<Held>,
    pub credit: Vec<u32>,
    pub landings: BTreeMap<u16, BTreeMap<String, u32>>,
    pub raised: BTreeMap<String, u32>,
}

pub fn shift(nodes: &[Node], landings: &BTreeMap<u16, BTreeMap<String, u32>>, lifts: &BTreeMap<u16, u8>) -> Shift {
    let mut out = Shift { landings: landings.clone(), ..Shift::default() };
    for node in nodes {
        let mut credit = 0;
        let (took, held) = if node.track == 0 {
            (0, Held::NoTrack)
        } else if let Some(at) = node.broken {
            (0, Held::Broken(at))
        } else if node.carts == 0 {
            (0, Held::NoCarts)
        } else {
            let milli = node.credit.min(1000) + cart_pace_milli(node.carts, node.track);
            let pace = milli / 1000;
            credit = milli % 1000;
            let landing = out.landings.entry(node.layer).or_default();
            let held_there: u32 = landing.values().sum();
            let room = LANDING_MOST.saturating_sub(held_there);
            let took = node.pile.min(pace).min(room);
            if took > 0 {
                *landing.entry(node.good.clone()).or_default() += took;
            }
            if took < pace {
                credit = 0;
            }
            let held = if node.pile == 0 {
                Held::Idle
            } else if took == node.pile {
                Held::Flowing
            } else if took == room && room < pace {
                Held::Lift(node.layer)
            } else {
                Held::Carts
            };
            (took, held)
        };
        out.taken.push(took);
        out.held.push(held);
        out.credit.push(credit);
    }
    let deepest = out.landings.keys().copied().max().unwrap_or(0);
    for layer in (1..=deepest).rev() {
        let Some(waiting) = out.landings.get(&layer).cloned() else { continue };
        let mut pace = lift_pace(lifts.get(&layer).copied().unwrap_or(0));
        let mut left = waiting.clone();
        let mut order: Vec<String> = waiting.keys().cloned().collect();
        order.sort_by_key(|g| (!super::strata::is_ore(g), g.clone()));
        for good in order {
            if pace == 0 {
                break;
            }
            let n = waiting[&good].min(pace);
            if n == 0 {
                continue;
            }
            pace -= n;
            *left.get_mut(&good).unwrap() -= n;
            if layer == 1 {
                *out.raised.entry(good).or_default() += n;
            } else {
                let above = out.landings.entry(layer - 1).or_default();
                let room = LANDING_MOST.saturating_sub(above.values().sum());
                let up = n.min(room);
                *above.entry(good.clone()).or_default() += up;
                *left.get_mut(&good).unwrap() += n - up;
            }
        }
        left.retain(|_, n| *n > 0);
        if left.is_empty() {
            out.landings.remove(&layer);
        } else {
            out.landings.insert(layer, left);
        }
    }
    out
}

#[cfg(test)]
#[path = "../../../tests/rules/caves_haulage__tests.rs"]
mod tests;
