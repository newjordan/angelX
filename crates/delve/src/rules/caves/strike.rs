//! The strike: a race to win ore, started at the delvers' bench.
//!
//! A strike is staked with a charge of powder. For a minute every knight
//! below scores each ore they win, by the pick or by the blast. When the
//! minute is up the most wins: named to the party, an honour, and three
//! charges back. Alone it is a race against the party's best: only a new
//! best pays, so the strike is never a free powder mill.
use crate::rules::Run;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const STRIKE_TICKS: u64 = 60 * 30;
pub const PRIZE: u8 = 3;
pub const STAKE: u8 = 1;
pub const FLOOR: u32 = 10;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Strike {
    pub ends: u64,
    #[serde(default)]
    pub scores: BTreeMap<u32, u32>,
}

impl Run {
    pub(crate) fn start_strike(&mut self, id: u32) {
        if self.home.strata.strike.is_some() {
            return;
        }
        if self.home.strata.charges < STAKE {
            self.seat_notices.push((id, "A STRIKE IS STAKED WITH A CHARGE OF POWDER".into()));
            return;
        }
        self.home.strata.charges -= STAKE;
        let below: Vec<u32> = self.players.keys().copied().filter(|p| self.caves.inside(*p)).collect();
        let scores = below.iter().map(|p| (*p, 0)).collect();
        self.home.strata.strike = Some(Strike { ends: self.tick + STRIKE_TICKS, scores });
        self.sounds.push("level_up");
        let words = if below.len() > 1 { "A STRIKE! A MINUTE: MOST ORE WINS" } else { "A STRIKE! A MINUTE AGAINST THE PARTY'S BEST" };
        for p in below {
            self.seat_notices.push((p, words.into()));
        }
    }

    pub(crate) fn strike_score(&mut self, id: u32, n: u32) {
        if let Some(s) = self.home.strata.strike.as_mut() {
            *s.scores.entry(id).or_default() += n;
        }
    }

    pub(crate) fn tend_strike(&mut self) {
        let Some(s) = self.home.strata.strike.as_ref() else { return };
        if self.tick < s.ends {
            return;
        }
        let s = self.home.strata.strike.take().unwrap();
        let best = s.scores.iter().max_by_key(|(id, n)| (**n, std::cmp::Reverse(**id))).map(|(id, n)| (*id, *n));
        let ids: Vec<u32> = s.scores.keys().copied().collect();
        let alone = s.scores.len() < 2;
        let line = match best {
            Some((_, 0)) | None => "THE STRIKE IS CALLED: NO ORE WON".to_string(),
            Some((_, n)) if alone && n <= self.home.strata.strike_best => {
                format!("THE STRIKE IS CALLED: {n} ORE · THE BEST STANDS AT {}", self.home.strata.strike_best)
            }
            Some((_, n)) if n < FLOOR => format!("THE STRIKE IS CALLED: {n} ORE IS NO STRIKE · {FLOOR} WINS IT"),
            Some((who, n)) => {
                let name = self.players.get(&who).map(|h| h.shown_name().to_uppercase()).unwrap_or_else(|| "A KNIGHT".into());
                self.home.strata.charges = (self.home.strata.charges + PRIZE).min(super::charges::CARRY_MOST);
                let record = n > self.home.strata.strike_best;
                self.home.strata.strike_best = self.home.strata.strike_best.max(n);
                self.honour("strike", "A STRIKE WON".into(), who);
                if record {
                    format!("{name} WINS THE STRIKE: {n} ORE · A NEW BEST · {PRIZE} CHARGES")
                } else {
                    format!("{name} WINS THE STRIKE: {n} ORE · {PRIZE} CHARGES")
                }
            }
        };
        self.home.strata.rev += 1;
        self.sounds.push("level_up");
        for p in ids {
            self.seat_notices.push((p, line.clone()));
        }
    }
}
