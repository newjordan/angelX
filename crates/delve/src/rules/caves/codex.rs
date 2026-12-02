//! The Codex of Strata: the realm's ledger of firsts below.
//!
//! Every band first entered, every good first won, every depth and haul
//! passed, every first volley and true assay is an **honour**: announced to
//! the party with a fanfare, kept with the strata, and read at the bench.
//! It is the long road a realm walks down: ten bands, twenty-six goods,
//! five critical ores, a thousand layers.
use super::strata::{self, BANDS, GOODS};
use crate::rules::Run;
use serde::{Deserialize, Serialize};

pub const DEPTHS: [u16; 9] = [10, 25, 50, 75, 100, 150, 250, 500, 1000];
pub const HAULS: [u64; 5] = [100, 1_000, 5_000, 25_000, 100_000];
pub const HONOURS_MOST: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Honour {
    pub key: String,
    pub words: String,
    pub tick: u64,
    pub who: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Codex {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub honours: Vec<Honour>,
}

impl Codex {
    pub fn has(&self, key: &str) -> bool {
        self.honours.iter().any(|h| h.key == key)
    }

    pub fn is_empty(&self) -> bool {
        self.honours.is_empty()
    }

    pub fn valid(&self) -> bool {
        self.honours.len() <= HONOURS_MOST
    }

    pub fn all() -> usize {
        BANDS.len() + GOODS.len() + DEPTHS.len() + HAULS.len() + 16 + usize::from(strata::DEEPEST / 100)
    }
}

impl Run {
    pub(crate) fn honour(&mut self, key: &str, words: String, who: u32) {
        let codex = &mut self.home.strata.codex;
        if codex.has(key) || codex.honours.len() >= HONOURS_MOST {
            return;
        }
        codex.honours.push(Honour { key: key.into(), words: words.clone(), tick: self.tick, who });
        self.home.strata.rev += 1;
        self.sounds.push("level_up");
        let n = self.home.strata.codex.honours.len();
        let line = format!("HONOUR {n}/{}: {words}", Codex::all());
        let ids: Vec<u32> = self.players.keys().copied().collect();
        for pid in ids {
            self.seat_notices.push((pid, line.clone()));
        }
    }

    pub(crate) fn honour_depth(&mut self, id: u32, depth: u16) {
        if depth == 0 {
            return;
        }
        let band = strata::band_of(depth);
        self.honour(&format!("band:{}", band.short()), format!("FIRST INTO {}", band.name().to_ascii_uppercase()), id);
        for d in DEPTHS {
            if depth >= d {
                self.honour(&format!("depth:{d}"), format!("LAYER {d} REACHED"), id);
            }
        }
    }

    pub(crate) fn tend_cache(&mut self, id: u32) {
        let depth = self.caves.depth;
        if depth < 100 || depth % 100 != 0 || self.home.strata.codex.has(&format!("cache:{depth}")) {
            return;
        }
        let Some(st) = self.caves.stratum() else { return };
        let Some(at) = cache_cell(&st) else { return };
        let Some(seat) = self.caves.seats.get(&id) else { return };
        if super::mines::chebyshev((i32::from(seat.x), i32::from(seat.y)), at) <= 1 {
            self.sounds.push("door_open");
            self.century_cache(id, depth);
        }
    }

    pub(crate) fn century_cache(&mut self, id: u32, depth: u16) {
        if depth < 100 || depth % 100 != 0 {
            return;
        }
        let key = format!("cache:{depth}");
        if self.home.strata.codex.has(&key) {
            return;
        }
        let c = depth / 100;
        let what = strata::CRITICALS[usize::from(c - 1) % strata::CRITICALS.len()];
        let n = u32::from(c) * 3;
        self.honour(&key, format!("THE DELVERS' CACHE AT LAYER {depth}: {n} {} AND POWDER", what.name().to_ascii_uppercase()), id);
        if !self.home.strata.codex.has(&key) {
            return;
        }
        let s = &mut self.home.strata;
        let v = s.vault.entry(what.id().to_string()).or_default();
        *v = (*v + n).min(super::delving::PITHEAD_MOST);
        s.charges = (s.charges + 3).min(super::charges::CARRY_MOST);
    }

    pub(crate) fn honour_good(&mut self, id: u32, good: &str) {
        let key = format!("good:{good}");
        let first = !self.home.strata.codex.has(&key);
        let words = if strata::is_critical(good) {
            format!("THE FIRST {}: A CRITICAL ORE", super::good_name(good))
        } else {
            format!("THE FIRST {}", super::good_name(good))
        };
        self.honour(&key, words, id);
        if first && self.home.strata.codex.has(&key) {
            if let Some(line) = uses_of(good) {
                let ids: Vec<u32> = self.players.keys().copied().collect();
                for pid in ids {
                    self.seat_notices.push((pid, line.clone()));
                }
            }
        }
    }

    pub(crate) fn honour_hauls(&mut self) {
        let mut raised: u64 = self.home.strata.raised.iter().filter(|(g, _)| strata::is_ore(g)).map(|(_, n)| *n).sum();
        for k in &self.home.strata.elsewhere {
            raised += k.strata.raised.iter().filter(|(g, _)| strata::is_ore(g)).map(|(_, n)| *n).sum::<u64>();
        }
        for mark in HAULS {
            if raised >= mark {
                self.honour(&format!("haul:{mark}"), format!("{mark} ORE RAISED"), 0);
            }
        }
    }
}

impl Run {
    pub fn next_step(&self, depth: u16) -> Option<&'static str> {
        let c = &self.home.strata.codex;
        let s = &self.home.strata;
        if c.has("banked") {
            return if s.book.met == 0 && s.book.open.is_none() && !s.book.offers.is_empty() {
                Some("NEXT: TAKE ONE OF THE KINGDOM'S ORDERS AT THE BENCH")
            } else if s.book.met == 0 && s.book.open.is_some() {
                Some("NEXT: MEET THE ORDER: KEEP THE HEADS FLOWING")
            } else if s.kit.pick == 0 {
                Some("NEXT: AT THE BENCH, MAKE A BETTER PICK")
            } else {
                None
            };
        }
        Some(if s.deepest == 0 && depth == 0 {
            "NEXT: FOLLOW WAY DOWN TO THE OLD SHAFT, STAND STILL ON IT"
        } else if s.heads.is_empty() && depth > 0 {
            "NEXT: WALK A VEIN IN YOUR LAMP'S LIGHT, THEN HOLD E UNDER IT"
        } else if s.heads.is_empty() {
            "NEXT: GO DOWN AND FIND A VEIN OF ORE"
        } else if !s.heads.iter().any(|h| !h.track.is_empty()) {
            "NEXT: HOLD E AT THE HEAD TO LAY TRACK TO THE LADDER"
        } else if !s.heads.iter().any(|h| h.carts > 0) {
            "NEXT: HOLD E AT THE HEAD AGAIN FOR A CART"
        } else if self.home.industry.is_empty() {
            "NEXT: FOUND THE KINGDOM: ITS CREWS WORK THE PITHEAD"
        } else {
            "NEXT: THE CARTS AND LIFTS BRING ORE UP EACH SHIFT"
        })
    }
}

impl Run {
    pub fn upgrade_next(&self) -> Option<String> {
        let s = &self.home.strata;
        let hd = s.heads.iter().filter(|h| !h.worked_out() && !h.held.is_empty() && h.held != "IDLE").max_by_key(|h| (h.pile, std::cmp::Reverse(h.layer)))?;
        let l = hd.layer;
        let held = hd.held.as_str();
        Some(if held.starts_with("FLOODED") {
            if s.cold.contains(&l) { "CHARCOAL FOR THE PUMPS".to_string() } else { format!("A PUMP AT L{l}'S LANDING") }
        } else if held == "NO TRACK" {
            format!("TRACK AT L{l}: HOLD E AT ITS HEAD")
        } else if held == "NO CARTS" || held == "CARTS FULL" {
            format!("MORE CARTS AT L{l}: HOLD E AT ITS HEAD")
        } else if held == "TRACK BROKEN" {
            format!("MEND THE TRACK AT L{l}")
        } else if let Some(d) = held.strip_prefix("LIFT AT ").and_then(|r| r.strip_suffix(" FULL")) {
            format!("A BETTER LIFT AT L{d}: HOLD E AT ITS SHAFT")
        } else {
            return None;
        })
    }
}

pub fn cache_cell(st: &strata::Stratum) -> Option<(i32, i32)> {
    if st.depth < 100 || st.depth % 100 != 0 {
        return None;
    }
    let dry = |x: i32, y: i32| st.cave.at(x, y).is_some_and(|c| c.open() && c.fluid == 0 && !c.ice());
    let a = st.arrival;
    for r in 6..12 {
        for (dx, dy) in [(r, 0), (-r, 0), (0, r), (0, -r), (r, r), (-r, r), (r, -r), (-r, -r)] {
            let (x, y) = (a.0 + dx, a.1 + dy);
            if dry(x, y) && dry(x, y + 1) && (x, y) != st.downcast {
                return Some((x, y));
            }
        }
    }
    Some((a.0 + 2, a.1))
}

pub fn uses_of(good: &str) -> Option<String> {
    let c = crate::kingdom::catalog();
    let name = super::good_name(good);
    for plan in c.plans.values() {
        for r in plan.recipes.iter().filter_map(|r| c.recipes.get(r)) {
            if r.inputs.contains_key(good) {
                let mut outs: Vec<(&String, &u32)> = r.outputs.iter().collect();
                outs.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
                let out: Vec<String> = outs.into_iter().take(2).map(|(g, _)| super::good_name(g).to_string()).collect();
                if !out.is_empty() {
                    return Some(format!("{name}: THE {} MAKES {} FROM IT", plan.name.to_ascii_uppercase(), out.join(" AND ")));
                }
            }
        }
    }
    if let Some(p) = c.plans.values().find(|p| p.cost.contains_key(good)) {
        return Some(format!("{name}: THE KINGDOM BUILDS THE {} WITH IT", p.name.to_ascii_uppercase()));
    }
    let bench = super::kit::LINES
        .iter()
        .flat_map(|l| l.steps().iter())
        .chain(std::iter::once(&super::kit::POWDER))
        .find(|step| step.cost.iter().any(|(g, _)| *g == good));
    if let Some(step) = bench {
        return Some(format!("{name}: THE DELVERS' BENCH MAKES {} WITH IT", step.name));
    }
    strata::is_ore(good).then(|| format!("{name}: THE KINGDOM'S ORDERS PAY COIN FOR IT"))
}
