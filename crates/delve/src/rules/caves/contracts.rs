//! Contracts: the kingdom's orders on the strata.
//!
//! While the party has heads below, the kingdom offers three orders at the
//! delvers' bench: a quick one, a steady one and a great one, each so much
//! of an ore the heads cut, raised within so many shifts, for coin into the
//! camp's stock. The party takes one; left a while, the steward takes the
//! steady one. One order stands at a time. What the heads raise counts,
//! whichever cave it comes up. An order met pays and the next is a little
//! bigger and pays a little more (the streak); one missed lapses, the
//! streak is broken, and a new order is posted. Everything is from the
//! shift count and what is below, so every machine posts the same orders.
use super::strata;
use crate::rules::Run;
use serde::{Deserialize, Serialize};

pub const SHIFTS_LEAST: u32 = 18;
pub const COIN_PER: u32 = 2;
pub const STREAK_MOST: u32 = 10;
pub const OFFERS: usize = 3;
pub const TAKE_WITHIN: u64 = 6;
pub const KINDS: [&str; 3] = ["QUICK", "STEADY", "GREAT"];
pub const STREAK_GAIN: [u32; 3] = [0, 1, 2];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contract {
    pub good: String,
    pub want: u32,
    #[serde(default)]
    pub got: u32,
    pub due: u64,
    pub pay: u32,
    #[serde(default = "steady")]
    pub kind: u8,
}

fn steady() -> u8 {
    1
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Book {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<Contract>,
    #[serde(default)]
    pub streak: u32,
    #[serde(default)]
    pub shift: u64,
    #[serde(default)]
    pub met: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<Contract>,
    #[serde(default)]
    pub offered: u64,
}

impl Book {
    pub fn is_empty(&self) -> bool {
        *self == Book::default()
    }

    pub fn valid(&self) -> bool {
        let ok = |c: &Contract| c.got <= c.want && c.want <= 10_000 && usize::from(c.kind) < KINDS.len() && strata::good_index(&c.good).is_some();
        self.streak <= STREAK_MOST && self.open.as_ref().is_none_or(ok) && (self.offers.is_empty() || self.offers.len() == OFFERS) && self.offers.iter().all(ok)
    }
}

pub fn post(goods: &[String], shift: u64, streak: u32) -> Option<Contract> {
    if goods.is_empty() {
        return None;
    }
    let h = (shift.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 17) as usize;
    let good = goods[h % goods.len()].clone();
    let rare = strata::is_critical(&good);
    let base = if rare { 12 } else { 40 };
    let want = base + base * streak.min(STREAK_MOST) / 4;
    let shifts = SHIFTS_LEAST + want / 3;
    let pay = want * COIN_PER * if rare { 4 } else { 1 } * (4 + streak.min(STREAK_MOST)) / 4;
    Some(Contract { good, want, got: 0, due: shift + u64::from(shifts), pay, kind: 1 })
}

pub fn offers(goods: &[String], shift: u64, streak: u32) -> Vec<Contract> {
    let Some(steady) = post(goods, shift, streak) else { return Vec::new() };
    let steady = Contract { due: steady.due - shift, ..steady };
    let pick = |k: u64| {
        let h = ((shift + k * 7919).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 17) as usize;
        goods[h % goods.len()].clone()
    };
    let pay = |good: &str, want: u32, num: u32, den: u32| {
        want * COIN_PER * if strata::is_critical(good) { 4 } else { 1 } * (4 + streak.min(STREAK_MOST)) * num / (4 * den)
    };
    let quick = {
        let good = pick(1);
        let want = (if strata::is_critical(&good) { 12 } else { 40 } * (4 + streak.min(STREAK_MOST)) / 4 / 2).max(4);
        Contract { pay: pay(&good, want, 1, 1), due: u64::from(SHIFTS_LEAST / 2 + want / 3), good, want, got: 0, kind: 0 }
    };
    let great = {
        let good = pick(2);
        let want = if strata::is_critical(&good) { 12 } else { 40 } * (4 + streak.min(STREAK_MOST)) / 4 * 2;
        Contract { pay: pay(&good, want, 3, 2), due: u64::from(SHIFTS_LEAST + want / 4), good, want, got: 0, kind: 2 }
    };
    vec![quick, steady, great]
}

pub fn order_words(c: &Contract) -> String {
    format!("{} {} {} · {} SHIFTS · {} COIN", c.want, super::good_name(&c.good), KINDS[usize::from(c.kind).min(2)], c.due, c.pay)
}

impl Run {
    pub(crate) fn tend_contract(&mut self, raised: &std::collections::BTreeMap<String, u32>) {
        let was = self.home.strata.book.clone();
        let book = &mut self.home.strata.book;
        book.shift += 1;
        let shift = book.shift;
        let mut line = None;
        if let Some(c) = book.open.as_mut() {
            c.got = (c.got + raised.get(&c.good).copied().unwrap_or(0)).min(c.want);
            if c.got >= c.want {
                let c = book.open.take().unwrap();
                book.streak = (book.streak + STREAK_GAIN[usize::from(c.kind).min(2)]).min(STREAK_MOST);
                book.met += 1;
                line = Some((format!("CONTRACT MET: {} {} · {} COIN · STREAK {}", c.want, super::good_name(&c.good), c.pay, book.streak), Some(c.pay)));
            } else if shift >= c.due {
                let c = book.open.take().unwrap();
                book.streak = 0;
                line = Some((format!("THE CONTRACT FOR {} LAPSED: {} OF {}", super::good_name(&c.good), c.got, c.want), None));
            }
        }
        if let Some((words, pay)) = line {
            if let Some(coin) = pay {
                let took = self.home.industry.receive(crate::kingdom::catalog(), "coin", coin);
                if took < coin {
                    self.tell_party(format!("THE CAMP'S CHEST HELD {took} OF THE {coin} COIN"));
                }
                self.sounds.push("level_up");
                if self.home.strata.book.met >= 5 {
                    self.honour("contracts", "FIVE CONTRACTS MET".into(), 0);
                }
            }
            self.tell_party(words);
        }
        if self.home.strata.book.open.is_none() {
            let book = &self.home.strata.book;
            if book.offers.is_empty() {
                let flowing = |h: &&super::delving::Head| !h.worked_out() && !h.track.is_empty() && h.carts > 0 && h.water < super::hazards::DROWNED;
                let mut goods: Vec<String> = self.home.strata.heads.iter().filter(flowing).map(|h| h.good.clone()).collect();
                goods.extend(self.home.strata.elsewhere.iter().flat_map(|k| k.strata.heads.iter().filter(flowing).map(|h| h.good.clone())));
                goods.sort();
                goods.dedup();
                let offered = offers(&goods, shift, book.streak);
                if !offered.is_empty() {
                    let book = &mut self.home.strata.book;
                    book.offers = offered;
                    book.offered = shift;
                    self.tell_party("THREE ORDERS AT THE DELVERS' BENCH: TAKE ONE".into());
                }
            } else if shift >= book.offered + TAKE_WITHIN {
                self.tell_party("NO ORDER TAKEN: THE STEWARD TAKES THE STEADY ONE".into());
                self.take_order(1);
            }
        }
        let now = &self.home.strata.book;
        if now.open != was.open || now.streak != was.streak || now.met != was.met || now.offers != was.offers {
            self.home.strata.rev += 1;
        }
    }

    pub(crate) fn take_order(&mut self, i: usize) {
        let book = &mut self.home.strata.book;
        if book.open.is_some() || i >= book.offers.len() {
            return;
        }
        let mut c = book.offers.swap_remove(i);
        book.offers.clear();
        c.due += book.shift;
        let words = format!("A CONTRACT: {} {} IN {} SHIFTS · {} COIN", c.want, super::good_name(&c.good), c.due - book.shift, c.pay);
        book.open = Some(c);
        self.home.strata.rev += 1;
        self.sounds.push("door_open");
        self.tell_party(words);
    }

    fn tell_party(&mut self, line: String) {
        let ids: Vec<u32> = self.players.keys().copied().collect();
        for pid in ids {
            self.seat_notices.push((pid, line.clone()));
        }
    }
}
