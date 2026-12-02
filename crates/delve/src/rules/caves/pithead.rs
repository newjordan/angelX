//! The pithead works: where the strata meet the kingdom.
//!
//! Ore the lifts bring to the top of the old shaft lies on the heap. The
//! kingdom works it out through a claim of its own, the cave's pithead
//! claim, banked (`kingdom::bank`): it gives only what has been raised, and
//! only while a crew of quarrymen is at the works, housed and fed, like
//! every other post. Their batches are carted off by the kingdom's carters
//! to the smelters and the yards: the road from the caves to the castle.
//!
//! The works are raised the first time ore reaches the heap, paid as any
//! claim's works are, on the first free ground by the cave's mouth.
use super::{delving, mines};
use crate::kingdom::{Command, catalog};
use crate::rules::Run;

pub const CLAIM: &str = "strata-pithead";
pub const WORKS: &str = "claim-quarry";
pub const BANK_SHIFT: u32 = 64;
pub const WORKS_MOST: usize = 3;
pub const MORE_WORKS_AT: u32 = 200;
pub const BACKLOG: u32 = 1024;

pub fn claims_for(mouth: Option<(i16, i16)>) -> Vec<String> {
    let first = claim_for(mouth);
    (0..WORKS_MOST).map(|i| if i == 0 { first.clone() } else { format!("{first}~{}", i + 1) }).collect()
}

pub fn claim_for(mouth: Option<(i16, i16)>) -> String {
    match mouth {
        None => CLAIM.to_string(),
        Some(t) => format!("{CLAIM}-{}-{}", t.0, t.1),
    }
}

fn sites(mouth: Option<(i16, i16)>) -> Vec<(i16, i16)> {
    let centre = mouth.map_or((150, 92), |m| (m.0 + 3, m.1 + 2));
    let near: Vec<(i16, i16)> = if mouth.is_none() { mines::SURFACE_SITE.iter().rev().map(|&(x, y)| (x as i16, y as i16)).collect() } else { Vec::new() };
    let far = (1..6i16).flat_map(move |r| {
        (-r..=r).flat_map(move |dy| (-r..=r).map(move |dx| (dx, dy))).filter(move |(dx, dy)| dx.abs().max(dy.abs()) == r).map(move |(dx, dy)| (centre.0 + 3 * dx, centre.1 + 3 * dy))
    });
    near.into_iter().chain(far).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Works {
    NoKingdom,
    None,
    Building,
    Crewed(u32, u32),
}

impl Run {
    pub(crate) fn works_id(&self) -> Option<u32> {
        self.works_of(&claim_for(self.home.strata.mouth))
    }

    pub(crate) fn works_of(&self, claim: &str) -> Option<u32> {
        self.home.industry.buildings.iter().find(|(_, b)| b.claim.as_deref() == Some(claim)).map(|(&id, _)| id)
    }

    fn short_handed(&self, ids: &[u32]) -> bool {
        let k = &self.home.industry;
        let report = k.population.report_with(&k.settlement_sites(catalog()), &crate::kingdom::population::Rules::of(catalog(), true));
        ids.iter().any(|id| {
            let Some(b) = k.buildings.get(id) else { return true };
            b.construction > 0 || report.assigned.get(id).copied().unwrap_or(0) < catalog().plans[&b.plan].workers
        })
    }

    fn banked(&self, q: &str) -> u32 {
        self.home.industry.bank(q).map(|b| b.values().sum()).unwrap_or(0)
    }

    fn say_why(&mut self, claim: &str, line: String) {
        if self.caves.works_why.get(claim) != Some(&line) {
            self.caves.works_why.insert(claim.to_string(), line.clone());
            self.tell_all(line);
        }
    }

    pub(crate) fn works(&self) -> Works {
        let k = &self.home.industry;
        if k.is_empty() || !k.world.is_hillside() {
            return Works::NoKingdom;
        }
        let Some(id) = self.works_id() else { return Works::None };
        let b = &k.buildings[&id];
        if b.construction > 0 {
            return Works::Building;
        }
        let want = catalog().plans[&b.plan].workers;
        let report = k.population.report_with(&k.settlement_sites(catalog()), &crate::kingdom::population::Rules::of(catalog(), true));
        let at = u32::from(report.assigned.get(&id).copied().unwrap_or(0));
        Works::Crewed(at, u32::from(want))
    }

    pub(crate) fn feed_works(&mut self) {
        if matches!(self.works(), Works::NoKingdom) {
            return;
        }
        let mut caves: Vec<Option<(i16, i16)>> = vec![self.home.strata.mouth];
        caves.extend(self.home.strata.elsewhere.iter().map(|k| k.mouth));
        for (k, mouth) in caves.into_iter().enumerate() {
            let heap = if k == 0 { &self.home.strata.heap } else { &self.home.strata.elsewhere[k - 1].strata.heap };
            if heap.is_empty() {
                continue;
            }
            let first = heap.keys().next().cloned().unwrap_or_else(|| "stone".into());
            let claim = claim_for(mouth);
            if self.works_of(&claim).is_none() {
                match self.raise_works(&claim, mouth, &first) {
                    Ok(()) => {
                        self.caves.works_why.remove(&claim);
                        self.tell_all("THE PITHEAD WORKS ARE STAKED OUT: QUARRYMEN WILL WORK THE HEAP".into());
                    }
                    Err(why) => {
                        self.say_why(&claim, format!("THE HEAP WAITS FOR ITS WORKS: {}", why.to_ascii_uppercase()));
                        continue;
                    }
                }
            }
            let total: u32 = (if k == 0 { &self.home.strata.heap } else { &self.home.strata.elsewhere[k - 1].strata.heap }).values().sum();
            let all = claims_for(mouth);
            let standing: Vec<(String, u32)> = all.iter().filter_map(|q| self.works_of(q).map(|id| (q.clone(), id))).collect();
            let free = all.iter().find(|q| self.works_of(q).is_none()).cloned();
            let backed_up = total > MORE_WORKS_AT || standing.iter().all(|(q, _)| self.banked(q) >= BACKLOG);
            if let Some(next) = free.filter(|_| backed_up) {
                let ids: Vec<u32> = standing.iter().map(|(_, id)| *id).collect();
                if !self.short_handed(&ids) {
                    match self.raise_works(&next, mouth, &first) {
                        Ok(()) => {
                            self.caves.works_why.remove(&claim);
                            let n = ["", "SECOND", "THIRD"][standing.len().min(2)];
                            self.tell_all(format!("THE ORE OUTRUNS ITS CREW: A {n} PITHEAD WORKS IS STAKED OUT"));
                        }
                        Err(why) => self.say_why(&claim, format!("THE PITHEAD WANTS ANOTHER WORKS: {}", why.to_ascii_uppercase())),
                    }
                }
            }
            let c = catalog();
            let mut moved = false;
            let mut banked_good: Option<String> = None;
            let mut worked: Vec<String> = all.iter().filter(|q| self.works_of(q).is_some()).cloned().collect();
            worked.sort_by_key(|q| self.banked(q));
            for q in &worked {
                let heap = if k == 0 { &self.home.strata.heap } else { &self.home.strata.elsewhere[k - 1].strata.heap };
                let goods: Vec<(String, u32)> = heap.iter().map(|(g, n)| (g.clone(), *n)).collect();
                for (good, n) in goods {
                    let took = self.home.industry.bank_claim(c, q, &good, n.min(BANK_SHIFT));
                    if took == 0 {
                        continue;
                    }
                    moved = true;
                    banked_good.get_or_insert_with(|| good.clone());
                    let heap = if k == 0 { &mut self.home.strata.heap } else { &mut self.home.strata.elsewhere[k - 1].strata.heap };
                    let left = n - took;
                    if left == 0 {
                        heap.remove(&good);
                    } else {
                        heap.insert(good, left);
                    }
                }
            }
            if moved {
                self.home.strata.rev += 1;
                let first = !self.home.strata.codex.has("banked");
                self.honour("banked", "THE FIRST ORE BANKED TO THE KINGDOM".into(), 0);
                if let Some(g) = banked_good.filter(|_| first) {
                    let line = super::codex::uses_of(&g).unwrap_or_else(|| format!("{}: THE KINGDOM'S STOCK GROWS", super::good_name(&g)));
                    self.tell_all(format!("IN THE KINGDOM NOW · {line}"));
                }
            }
        }
    }

    fn raise_works(&mut self, claim: &str, mouth: Option<(i16, i16)>, first: &str) -> Result<(), String> {
        let c = catalog();
        let k = &mut self.home.industry;
        if !k.claims.contains_key(claim) {
            k.discover(
                c,
                claim.into(),
                crate::kingdom::Claim {
                    resource: first.into(),
                    name: if mouth.is_none() { "The pithead".into() } else { "A far pithead".into() },
                    source: "the strata".into(),
                    secured: false,
                    rate: 1,
                    yields: Default::default(),
                    surface: true,
                },
            );
            if !k.claims.contains_key(claim) {
                return Err("the claims ledger is full".into());
            }
        }
        k.secure(claim);
        let cost = c.plans[WORKS].cost.clone();
        if let Some((g, n)) = cost.iter().find(|(g, n)| k.amount(g) < **n) {
            return Err(format!("need {n} {g}"));
        }
        let mut last = String::from("no ground by the cave's mouth");
        for tile in sites(mouth) {
            let before: std::collections::BTreeSet<u32> = k.buildings.keys().copied().collect();
            if let Err(why) = k.apply(c, Command::Build { plan: WORKS.into(), tile }) {
                if why.starts_with("need ") || why.starts_with("research ") || why == "building limit" {
                    return Err(why);
                }
                last = why;
                continue;
            }
            let Some(id) = k.buildings.keys().copied().find(|id| !before.contains(id)) else { continue };
            if let Err(why) = k.apply(c, Command::Link { building: id, claim: claim.into() }).and_then(|_| k.apply(c, Command::Connect(id))) {
                k.buildings.remove(&id);
                for (g, n) in &cost {
                    let _ = k.receive(c, g, *n);
                }
                last = why;
                continue;
            }
            return Ok(());
        }
        Err(last)
    }

    fn tell_all(&mut self, line: String) {
        let ids: Vec<u32> = self.players.keys().copied().collect();
        for pid in ids {
            self.seat_notices.push((pid, line.clone()));
        }
    }
}

pub fn waiting(run: &Run) -> u32 {
    let heap: u32 = run.home.strata.heap.values().sum();
    let bank: u32 = run.home.industry.bank(&claim_for(run.home.strata.mouth)).map_or(0, |b| b.values().sum());
    heap + bank
}

#[allow(dead_code)]
const _: () = assert!(BANK_SHIFT <= delving::PITHEAD_MOST);
