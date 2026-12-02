//! The flask: every knight's own draught, carried from the first floor to
//! the last and never picked up. The red potions no longer lie about the
//! floors; a knight's flask fills instead.
//!
//!  - **It fills.** A drop a tick on its own (`DRIP`: empty to full in two
//!    minutes), a gulp for each monster the knight fells (`KILL`), a sip
//!    for each a friend fells in the same room (`FRIEND_KILL`), and half a
//!    flask when a guardian falls (`GUARDIAN`). A potion the knight is
//!    given (the rack, the still, the peddler, a lost pack) is poured in
//!    (`POUR`).
//!  - **It drinks.** The flask key (`hud::Keys::flask`, B) drinks all of it
//!    at once, once it holds at least a quarter (`SIP`): it mends in
//!    proportion to what it held, and a full flask mends more (`FULL_HEAL`
//!    against `HEAL`), so waiting for the gold rim is worth it. It mends as
//!    a draught does (`stakes::Mend::Potion`), cut by the moment like any
//!    other.
//!  - **Old potions.** A potion already in a hand (an old save's) is still a
//!    card, and the quaff key still drinks it.
//!
//! The charge rides on the knight (`Hero::flask`), so every seat reads it
//! from the snapshot for its HUD.

use super::*;

pub const FULL: u32 = 3600;
pub const DRIP: u32 = 1;
pub const KILL: u32 = 180;
pub const FRIEND_KILL: u32 = 45;
pub const GUARDIAN: u32 = FULL / 2;
pub const SIP: u32 = FULL / 4;
pub const HEAL: u32 = 40;
pub const FULL_HEAL: u32 = 50;
pub const POTION: &str = "potion";
pub const POUR: u32 = FULL / 2;

pub fn full() -> u32 {
    FULL
}

impl Hero {
    pub fn flask_share(&self) -> f32 {
        self.flask.min(FULL) as f32 / FULL as f32
    }

    pub fn flask_full(&self) -> bool {
        self.flask >= FULL
    }

    pub fn flask_ready(&self) -> bool {
        self.flask >= SIP
    }

    pub fn flask_draught(&self) -> u32 {
        if self.flask_full() {
            FULL_HEAL
        } else if self.flask_ready() {
            (HEAL * self.flask / FULL).max(1)
        } else {
            0
        }
    }

    pub fn fill_flask(&mut self, drops: u32) {
        self.flask = self.flask.saturating_add(drops).min(FULL);
    }

    pub fn pour_potion(&mut self) -> bool {
        let room = self.flask < FULL;
        self.fill_flask(POUR);
        room
    }

    pub(super) fn drink_flask(&mut self) -> Result<u32, Refusal> {
        if self.hp == 0 {
            return Err(Refusal::Fallen);
        }
        if !self.flask_ready() {
            return Err(Refusal::Dry);
        }
        if self.hp >= self.max_hp {
            return Err(Refusal::Whole);
        }
        let draught = self.flask_draught();
        self.flask = 0;
        Ok(self.mend(draught, stakes::Mend::Potion))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Fallen,
    Dry,
    Whole,
}

impl Run {
    pub(super) fn tend_flasks(&mut self) {
        for hero in self.players.values_mut() {
            if hero.hp > 0 && !hero.stone && !hero.absent {
                hero.fill_flask(DRIP);
            }
        }
    }

    pub(super) fn credit_flasks(&mut self, slain: &[gore::Slain]) {
        for dead in slain.iter().filter(|s| !matches!(s.kind, EnemyKind::Dummy | EnemyKind::Ward)) {
            for (&id, hero) in self.players.iter_mut().filter(|(_, h)| h.hp > 0 && !h.stone && !h.absent) {
                let drops = if dead.boss {
                    GUARDIAN
                } else if id == dead.foe {
                    KILL
                } else if dead.foe > 0 {
                    FRIEND_KILL
                } else {
                    0
                };
                hero.fill_flask(drops);
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/rules/flask__tests.rs"]
mod tests;
