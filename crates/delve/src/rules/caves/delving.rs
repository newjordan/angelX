//! What the realm keeps of the strata: how deep the shafts go, how deep a
//! knight has stood, and every cell dug, burnt or flooded on each layer
//! below. A run takes it up when a knight goes in and writes it back as the
//! party works, so a mine dug over many evenings is still there.
//!
//! The authored cave (layer 0) is not kept here: it is a new cave each run,
//! as it always was. Its mines are kept on the home beside this.
use super::strata::DEEPEST;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const LAYER_CAP: usize = 4096;
pub const LAYERS_KEPT: usize = 256;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delving {
    #[serde(default, skip_serializing_if = "u64_zero")]
    pub rev: u64,
    #[serde(default, skip_serializing_if = "u16_zero")]
    pub sunk: u16,
    #[serde(default, skip_serializing_if = "u16_zero")]
    pub deepest: u16,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dug: BTreeMap<u16, BTreeMap<u32, u64>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pithead: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub heads: Vec<Head>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub lifts: BTreeMap<u16, u8>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub landings: BTreeMap<u16, BTreeMap<String, u32>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub raised: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub heap: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub vault: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "super::kit::Kit::is_plain")]
    pub kit: super::kit::Kit,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub props: BTreeMap<u16, Vec<(i16, i16)>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pumps: BTreeMap<u16, u8>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub cold: std::collections::BTreeSet<u16>,
    #[serde(default, skip_serializing_if = "u8_zero")]
    pub engine: u8,
    #[serde(default, skip_serializing_if = "u8_zero")]
    pub charges: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mouth: Option<(i16, i16)>,
    #[serde(default, skip_serializing_if = "u32_zero")]
    pub site_seed: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elsewhere: Vec<Kept>,
    #[serde(default, skip_serializing_if = "super::codex::Codex::is_empty")]
    pub codex: super::codex::Codex,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strike: Option<super::strike::Strike>,
    #[serde(default, skip_serializing_if = "u32_zero")]
    pub strike_best: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<(u32, i16, i16)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elevators: Vec<super::elevators::Elevator>,
    #[serde(default, skip_serializing_if = "u8_zero")]
    pub cages: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub handlines: Vec<super::handrails::HandLine>,
    #[serde(default, skip_serializing_if = "u16_zero")]
    pub track: u16,
    #[serde(default, skip_serializing_if = "u8_zero")]
    pub knock_best: u8,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub run_bests: BTreeMap<u16, u32>,
    #[serde(default, skip_serializing_if = "super::contracts::Book::is_empty")]
    pub book: super::contracts::Book,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mouth: Option<(i16, i16)>,
    #[serde(default, skip_serializing_if = "u32_zero")]
    pub seed: u32,
    pub strata: Delving,
}

pub const CAVES_MOST: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Head {
    pub layer: u16,
    pub body: u8,
    pub face: (i16, i16),
    pub front: (i16, i16),
    pub good: String,
    pub richness: u8,
    #[serde(default)]
    pub pile: u16,
    pub left: u32,
    #[serde(default)]
    pub who: u32,
    #[serde(default)]
    pub built: u64,
    #[serde(default, skip_serializing_if = "u8_zero")]
    pub carts: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub track: Vec<(i16, i16)>,
    #[serde(default, skip_serializing_if = "u32_zero")]
    pub credit: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub held: String,
    #[serde(default, skip_serializing_if = "u8_zero")]
    pub water: u8,
    #[serde(default, skip_serializing_if = "u8_zero")]
    pub assay: u8,
}

fn u8_zero(n: &u8) -> bool {
    *n == 0
}

pub const TRACK_MOST: usize = 400;

pub const HEADS_MOST: usize = 48;
pub const PILE_MOST: u16 = 48;
pub const ORE_PER_CELL: u32 = 24;

impl Head {
    pub fn cut(&self, rate: u32) -> u32 {
        (rate * (1 + u32::from(self.richness)) / 2).clamp(1, 8) + u32::from(self.assay.min(2))
    }

    pub fn worked_out(&self) -> bool {
        self.left == 0
    }
}

pub const PITHEAD_KINDS: usize = 64;
pub const PITHEAD_MOST: u32 = 1_000_000;

fn u64_zero(n: &u64) -> bool {
    *n == 0
}

fn u32_zero(n: &u32) -> bool {
    *n == 0
}

fn u16_zero(n: &u16) -> bool {
    *n == 0
}

impl Delving {
    pub fn is_empty(&self) -> bool {
        self.rev == 0
            && self.sunk == 0
            && self.deepest == 0
            && self.dug.is_empty()
            && self.pithead.is_empty()
            && self.heads.is_empty()
            && self.lifts.is_empty()
            && self.landings.is_empty()
            && self.raised.is_empty()
            && self.heap.is_empty()
            && self.vault.is_empty()
            && self.kit.is_plain()
            && self.props.is_empty()
            && self.pumps.is_empty()
            && self.cold.is_empty()
            && self.charges == 0
            && self.mouth.is_none()
            && self.site_seed == 0
            && self.elsewhere.is_empty()
            && self.codex.is_empty()
            && self.book.is_empty()
            && self.strike.is_none()
            && self.strike_best == 0
            && self.run_bests.is_empty()
    }

    pub fn valid(&self) -> bool {
        self.sunk <= DEEPEST
            && self.deepest <= self.sunk.max(1)
            && self.dug.len() <= LAYERS_KEPT
            && self.dug.iter().all(|(d, cells)| *d >= 1 && *d <= self.sunk.max(1) && cells.len() <= LAYER_CAP)
            && self.pithead.len() <= PITHEAD_KINDS
            && self.pithead.values().all(|n| *n <= PITHEAD_MOST)
            && self.heap.len() <= PITHEAD_KINDS
            && self.heap.values().all(|n| *n <= PITHEAD_MOST)
            && self.vault.keys().all(|g| super::strata::is_critical(g))
            && self.vault.values().all(|n| *n <= PITHEAD_MOST)
            && self.kit.valid()
            && self.charges <= super::charges::CARRY_MOST
            && usize::from(self.engine) < super::haulage::LIFTS.len()
            && self.codex.valid()
            && self.book.valid()
            && self.elsewhere.len() < CAVES_MOST
            && self.elsewhere.iter().all(|k| k.strata.elsewhere.is_empty() && k.strata.valid())
            && self.mouth.is_none() == (self.site_seed == 0)
            && self.props.iter().all(|(d, p)| *d >= 1 && *d <= self.sunk.max(1) && p.len() <= super::hazards::PROPS_MOST)
            && self.pumps.iter().all(|(d, t)| *d >= 1 && *d <= self.sunk.max(1) && *t >= 1 && *t <= 3)
            && self.heads.iter().all(|h| h.water <= super::hazards::DROWNED && h.assay <= 2)
            && self.heads.len() <= HEADS_MOST
            && self.heads.iter().all(|h| {
                h.layer >= 1
                    && h.layer <= self.sunk.max(1)
                    && h.pile <= PILE_MOST
                    && (1..=3).contains(&h.richness)
                    && h.carts <= super::haulage::CARTS_MOST
                    && h.track.len() <= TRACK_MOST
            })
            && self.lifts.iter().all(|(d, t)| *d >= 1 && *d <= self.sunk.max(1) && usize::from(*t) < super::haulage::LIFTS.len())
            && self.landings.iter().all(|(d, l)| *d >= 1 && l.values().sum::<u32>() <= super::haulage::LANDING_MOST)
            && self.cages <= super::elevators::CARRY_MOST
            && self.track <= super::handrails::CARRY_MOST
            && self.handlines.len() <= super::handrails::LINES_MOST
            && self.handlines.iter().all(|l| l.layer <= self.sunk.max(1) && l.ride.is_none() && super::handrails::sound_cells(&l.cells))
            && self.elevators.len() <= super::elevators::ELEVATORS_MOST
            && self.elevators.iter().all(|e| e.layer >= 1 && e.layer < self.sunk.max(1) && e.x >= 2 && e.y >= 2 && i32::from(e.x) < super::world::MAP_W - 2 && i32::from(e.y) < super::world::MAP_H - 2)
    }

    pub fn meet(&mut self, other: &Delving) {
        if other.rev > self.rev && other.valid() {
            *self = other.clone();
        }
    }

    pub fn take(&mut self, mut next: Delving) -> bool {
        next.rev = self.rev;
        if next == *self {
            return false;
        }
        next.rev = self.rev + 1;
        *self = next;
        true
    }
}
