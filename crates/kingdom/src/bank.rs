//! Banked claims: a seam that gives only what the game has raised to it.
//!
//! A cave's pithead is such a claim. The strata below cut and haul ore up
//! their own shafts; what comes out at the top is put in the claim's bank,
//! and the works linked to it (a crew of quarrymen at the pithead) draw it
//! out batch by batch, as any extractor works its seam: staffed, fed, housed
//! and carted like every other post. A claim's yields follow its bank, so
//! the kingdom's carters know what to fetch.
use crate::*;

pub const BANK_MOST: u32 = 4096;
pub const BANK_KINDS: usize = 32;
pub const BANKS_MOST: usize = 12;
pub const BANK_RATE: u32 = 8;

impl Kingdom {
    pub fn bank_claim(&mut self, c: &Catalog, id: &str, good: &str, n: u32) -> u32 {
        if n == 0 || !self.claims.contains_key(id) || !c.resources.contains_key(good) {
            return 0;
        }
        if !self.banks.contains_key(id) && self.banks.len() >= BANKS_MOST {
            return 0;
        }
        let bank = self.banks.entry(id.to_string()).or_default();
        if !bank.contains_key(good) && bank.len() >= BANK_KINDS {
            return 0;
        }
        let held = bank.entry(good.to_string()).or_default();
        let took = n.min(BANK_MOST - *held);
        *held += took;
        if took > 0 {
            self.bank_yields(id);
            self.rev = self.rev.saturating_add(1);
        }
        took
    }

    pub fn bank(&self, id: &str) -> Option<&Stock> {
        self.banks.get(id)
    }

    fn bank_yields(&mut self, id: &str) {
        let Some(bank) = self.banks.get(id) else { return };
        let mut goods: Vec<(&String, &u32)> = bank.iter().filter(|(_, n)| **n > 0).collect();
        if goods.is_empty() {
            return;
        }
        goods.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        let yields: Stock = goods.iter().take(8).map(|(g, _)| ((*g).clone(), BANK_RATE)).collect();
        let first = goods[0].0.clone();
        if let Some(q) = self.claims.get_mut(id) {
            q.resource = first;
            q.rate = BANK_RATE;
            q.yields = yields;
        }
    }

    pub(crate) fn bank_limit(&self, id: &str, output: Stock) -> Stock {
        let Some(bank) = self.banks.get(id) else { return output };
        output
            .into_iter()
            .filter_map(|(g, n)| {
                let n = n.min(bank.get(&g).copied().unwrap_or(0));
                (n > 0).then_some((g, n))
            })
            .collect()
    }

    pub(crate) fn bank_covers(&self, building: u32, output: &Stock) -> bool {
        let Some(bank) = self.buildings.get(&building).and_then(|b| b.claim.as_ref()).and_then(|q| self.banks.get(q)) else {
            return true;
        };
        output.iter().all(|(g, n)| bank.get(g).copied().unwrap_or(0) >= *n)
    }

    pub(crate) fn bank_spend(&mut self, building: u32, output: &Stock) {
        let Some(id) = self.buildings.get(&building).and_then(|b| b.claim.clone()) else { return };
        let Some(bank) = self.banks.get_mut(&id) else { return };
        for (g, n) in output {
            if let Some(held) = bank.get_mut(g) {
                *held = held.saturating_sub(*n);
            }
        }
        bank.retain(|_, n| *n > 0);
        self.bank_yields(&id);
    }

    pub(crate) fn banks_valid(&self, c: &Catalog) -> bool {
        self.banks.len() <= BANKS_MOST
            && self.banks.iter().all(|(id, bank)| {
                self.claims.contains_key(id)
                    && bank.len() <= BANK_KINDS
                    && bank.iter().all(|(g, n)| c.resources.contains_key(g) && *n <= BANK_MOST)
            })
    }
}

#[cfg(test)]
#[path = "bank_tests.rs"]
mod tests;
