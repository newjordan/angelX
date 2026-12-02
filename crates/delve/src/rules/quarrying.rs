//! Cutting stone below and carrying it up, before any machinery. A knight
//! swings at a claimed rock face and parts a rough block from it; a block is
//! heavy, so the knight who carries it walks slower and can pass it to a
//! friend beside them, and a party can chain one up the stair by hand. The
//! stair ends at the Delve's gate, where the stockyard stands; a knight who
//! reaches it sets the block down there (`stockyard`). The first stones in
//! the castle come up on someone's back.
use super::stir::{self, CHIPS, FACE_BLOCKS};
use super::*;
use crate::kingdom::catalog;

pub const JEWEL: u32 = 15;
pub const CUT_REACH: f32 = 3.4;
pub const PASS_REACH: f32 = 3.0;
pub const YARD_REACH: f32 = 3.2;
const WORD: &str = "BLOCK";

pub fn yard_spot() -> (f32, f32) {
    let (sx, sy) = crate::world::wishes::delve_stand();
    let (tx, ty) = if crate::world::plan::tabula() { (sx - 3, sy - 1) } else { (sx, sy + 2) };
    (tx as f32 * TILE_UNITS + TILE_UNITS / 2.0, ty as f32 * TILE_UNITS + TILE_UNITS / 2.0)
}

#[cfg(any(test, feature = "testing"))]
pub fn won_face_run() -> Run {
    use super::layout::{self, Pack};
    let mut run = Run::new(511, 7, None);
    run.dungeon = layout::floor(1, Pack::Cavern, &mut Rng::new(10));
    run.boss_gates = None;
    let room = (1..run.dungeon.rooms.len())
        .find(|&i| i % 3 == 1 && run.dungeon.rooms[i].kind == RoomKind::Fight)
        .expect("a fight room");
    run.enter(room, None);
    run.enemies.clear();
    run.waves = Default::default();
    run.dungeon.rooms[room].cleared = true;
    run.phase = Phase::Exploring;
    for y in 1..run.room().rows - 1 {
        for x in 1..run.room().cols - 1 {
            if matches!(run.room().tile(x as i32, y as i32), Tile::Block | Tile::Hazard | Tile::Bog) {
                run.dungeon.rooms[room].set(x, y, Tile::Floor);
            }
        }
    }
    let deposit = run.industry_deposits().into_iter().next().expect("a deposit");
    let hero = run.players.get_mut(&1).expect("a knight");
    (hero.x, hero.y) = (deposit.x, deposit.y);
    Run::found_in(&mut run.home.industry, run.seed);
    run.home.industry.discover(
        catalog(),
        deposit.id.clone(),
        crate::kingdom::Claim { resource: deposit.resource.into(), name: deposit.name.clone(), source: "the dev host".into(), secured: false, rate: deposit.seam.rate(), yields: deposit.seam.yields(), surface: false },
    );
    run.home.industry.secure(&deposit.id);
    run.kingdom.ore_sentries.remove(&deposit.id);
    run
}

impl Run {
    pub fn carry_block(&mut self, id: u32, stone: &str) -> Result<(), String> {
        if !geology::is_rough(stone) {
            return Err(format!("{stone} is not rough stone"));
        }
        let hero = self.players.get_mut(&id).ok_or("knight no longer exists")?;
        if hero.log.is_some() {
            return Err("their hands are full: a log on their shoulders".into());
        }
        hero.block.get_or_insert_with(|| stone.to_string());
        Ok(())
    }

    pub fn block_of(&self, id: u32) -> Option<&str> {
        self.players.get(&id)?.block.as_deref()
    }

    fn stone_name(stone: &str) -> String {
        super::geology::rock_name(stone).to_uppercase()
    }

    pub(super) fn tick_quarry_face(&mut self, d: &industry::Deposit, inputs: &BTreeMap<u32, Input>) {
        if !self.active() || self.dungeon.depth == 0 {
            return;
        }
        let secured = self.home.industry.claims.get(&d.id).is_some_and(|c| c.secured);
        if !secured {
            return;
        }
        let tick = self.tick;
        let held_by_raid = self.kingdom.stir.raiding(&d.id);
        let stone = d.resource;
        let ids: Vec<u32> = self
            .players
            .iter()
            .filter(|(_, h)| {
                h.hp > 0
                    && !h.absent
                    && !h.stone
                    && h.sword
                    && h.swing == 8
                    && (h.x - d.x).hypot(h.y - d.y) < CUT_REACH
            })
            .map(|(&id, _)| id)
            .collect();
        for id in ids {
            if held_by_raid {
                self.found = Some((tick, id, "THE RAIDERS HOLD THE FACE".into()));
                continue;
            }
            let worked_out = self.kingdom.stir.cut.get(&d.id).copied().unwrap_or(0) >= FACE_BLOCKS;
            if worked_out {
                self.found = Some((tick, id, "WORKED OUT. DIG DEEPER".into()));
                continue;
            }
            if !Self::hands_free(&self.players[&id]) {
                self.found = Some((tick, id, "HANDS FULL. PASS IT ON [E]".into()));
                continue;
            }
            let seen = self.seen_tick(inputs, id);
            let cut = self.judge_swing(id, seen);
            let streak = self.streak(id, cut);
            self.kingdom.stir.struck = Some((d.id.clone(), tick));
            self.kingdom.stir.grade = cut as u8;
            if cut == super::timber::Cut::Miss {
                self.sounds.push("clang");
                continue;
            }
            self.sounds.push("rock_land");
            if cut == super::timber::Cut::Clean {
                self.sounds.push("hit_note");
            }
            self.fx.push(Fx::Shake(1));
            let chips = self.kingdom.stir.chips.entry(d.id.clone()).or_default();
            *chips = chips.saturating_add(cut as u8);
            if *chips < CHIPS {
                continue;
            }
            *chips = 0;
            *self.kingdom.stir.cut.entry(d.id.clone()).or_default() += 1;
            if let Some(h) = self.players.get_mut(&id) {
                h.block = Some(stone.to_string());
            }
            self.stir_up(stir::CUT);
            self.sounds.push("door_open");
            let line = format!("{} {WORD}", Self::stone_name(stone));
            self.found = Some((tick, id, format!("{line}. CARRY IT UP")));
            let roll = crate::ink::hash(d.x as i32, d.y as i32, (tick as u32) ^ 0x6e3);
            let sure = self.kingdom.woods.sure_due(id, streak);
            let lucky = streak < 3 && cut == super::timber::Cut::Clean && roll % 8 == 5;
            if (streak >= 3 && roll % 3 == 0) || sure || lucky {
                let jewel = (roll >> 8) % 6 == 0 || (sure && streak >= 3 * super::timber::SURE_FIND);
                let coin = if jewel { JEWEL + (roll >> 4) % 6 } else { 6 + (roll >> 12) % 4 };
                self.kingdom.woods.gems.insert(id, coin);
                self.sounds.push("relic_find");
                if jewel {
                    self.sounds.push("wish_land");
                }
                let line = match (jewel, lucky && !sure) {
                    (true, _) => "A BLUE JEWEL IN THE BLOCK! CARRY IT HOME TO THE STOCKYARD",
                    (false, true) => "LUCKY STRIKE! A GEM IN THE BLOCK: CARRY IT HOME",
                    (false, false) => "A GEM IN THE BLOCK! CARRY IT HOME TO THE STOCKYARD",
                };
                self.found = Some((tick, id, line.into()));
            }
            self.took.insert(id, (tick, line, Self::block_words(stone)));
        }
        self.tell_tap();
    }

    pub fn block_words(stone: &str) -> String {
        let rock = super::geology::rock_name(stone).to_lowercase();
        let masoned = crate::world::materials::Stone::of_rock(stone)
            .map_or_else(|| "cut stone for the wall".to_string(), |s| format!("{} ashlar for the wall", s.name()));
        format!(
            "A rough block of {rock}. Heavy: you walk slower, and E passes it to a friend beside you. Carry it up the stair to the stockyard, or to a mason's banker at the Keep, who cuts it into {masoned}."
        )
    }

    pub(super) fn tick_carry(&mut self, inputs: &BTreeMap<u32, Input>) {
        let down: std::collections::BTreeSet<u32> = inputs
            .iter()
            .filter(|(_, i)| i.valid() && (i.interact || i.take))
            .map(|(&id, _)| id)
            .collect();
        let fresh: Vec<u32> = down.difference(&self.kingdom.carry_held).copied().collect();
        self.kingdom.carry_held = down;
        for h in self.players.values_mut() {
            if (h.block.is_some() || h.log.is_some()) && (h.hp == 0 || self.phase == Phase::Wiped) {
                h.block = None;
                h.log = None;
            }
        }
        let empty: Vec<u32> = self.kingdom.woods.relay.keys().chain(self.kingdom.woods.gems.keys()).copied().filter(|id| self.players.get(id).is_none_or(Self::hands_free)).collect();
        for id in empty {
            let strides = self.kingdom.woods.relay.remove(&id).map_or(0, |r| u32::from(r.0.saturating_sub(1)));
            if let Some(worth) = self.kingdom.woods.gems.remove(&id).map(|g| g * (2 + strides) / 2) {
                self.sounds.push("mana_empty");
                self.found = Some((self.tick, id, format!("A GEM WORTH {worth} COIN IS LOST WITH THE BLOCK")));
            }
        }
        if self.players.values().all(Self::hands_free) && self.kingdom.woods.laid.is_empty() {
            return;
        }
        let mut passed: Vec<u32> = Vec::new();
        let takers: Vec<u32> = self
            .players
            .iter()
            .filter(|(id, h)| fresh.contains(id) && h.hp > 0 && !h.absent && !h.stone && Self::hands_free(h))
            .map(|(&id, _)| id)
            .collect();
        for taker in takers {
            let (tx, ty) = {
                let t = &self.players[&taker];
                (t.x, t.y)
            };
            let from = self
                .players
                .iter()
                .filter(|(id, h)| **id != taker && !Self::hands_free(h) && h.hp > 0 && !h.absent)
                .map(|(&id, h)| (id, (h.x - tx).hypot(h.y - ty)))
                .filter(|&(_, d)| d < PASS_REACH)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(id, _)| id);
            if let Some(from) = from {
                passed.extend([taker, from]);
                self.relay_pass(from, taker);
                if let Some(gem) = self.kingdom.woods.gems.remove(&from) {
                    self.kingdom.woods.gems.insert(taker, gem);
                }
                let (block, log) = self.players.get_mut(&from).map_or((None, None), |h| (h.block.take(), h.log.take()));
                let n = self.kingdom.woods.relay.get(&taker).map_or(1, |r| r.0);
                let what = match (log.is_some(), n) {
                    (true, n) if n >= 2 => format!("TAKES THE LOG: RELAY X{n}"),
                    (false, n) if n >= 2 => format!("TAKES THE BLOCK: RELAY X{n}"),
                    (true, _) => "TAKES THE LOG".to_string(),
                    (false, _) => "TAKES THE BLOCK".to_string(),
                };
                if let Some(h) = self.players.get_mut(&taker) {
                    h.block = block;
                    h.log = log;
                }
                self.sounds.push("clang");
                self.found = Some((self.tick, taker, what));
            }
        }
        let unmoved: Vec<u32> = fresh.iter().copied().filter(|id| !passed.contains(id)).collect();
        self.lay_or_lift_logs(&unmoved);
        if self.dungeon.depth == 0 && self.room().kind == RoomKind::Kingdom {
            let (yx, yy) = yard_spot();
            let at: Vec<u32> = self
                .players
                .iter()
                .filter(|(_, h)| {
                    h.block.is_some() && h.hp > 0 && !h.absent && (h.x - yx).hypot(h.y - yy) < YARD_REACH
                })
                .map(|(&id, _)| id)
                .collect();
            for id in at {
                self.stock_block(id);
            }
            let (bx, by) = super::timber::block_spot();
            let at: Vec<u32> = self
                .players
                .iter()
                .filter(|(_, h)| {
                    h.log.is_some() && h.hp > 0 && !h.absent && (h.x - bx).hypot(h.y - by) < super::timber::BLOCK_REACH
                })
                .map(|(&id, _)| id)
                .collect();
            for id in at {
                self.pile_log(id);
            }
        }
    }

    fn stock_block(&mut self, id: u32) {
        let Some(stone) = self.players.get(&id).and_then(|h| h.block.clone()) else {
            return;
        };
        if self.stock_rough(&stone, 1) == 0 {
            let up = self.home.stockyard.tier.next().map(|t| t.name().to_lowercase());
            self.found = Some((
                self.tick,
                id,
                match up {
                    Some(_) => "STOCKYARD FULL. RAISE THE SHAFT".into(),
                    None => "STOCKYARD FULL".into(),
                },
            ));
            return;
        }
        if let Some(h) = self.players.get_mut(&id) {
            h.block = None;
        }
        self.gem_ends(id);
        self.relay_ends(id);
        self.stir_up(stir::LIFT);
        self.sounds.push("rock_land");
        let held = self.yard_view().count(&stone);
        let name = self.players.get(&id).map_or_else(String::new, |h| h.name.clone());
        self.notices.push(format!(
            "{name} sets a block of {} in the stockyard. {held} waiting.",
            Self::stone_name(&stone).to_lowercase()
        ));
    }

    pub(super) fn stock_blocks_at_the_stair(&mut self) {
        let ids: Vec<u32> = self
            .players
            .iter()
            .filter(|(_, h)| !Self::hands_free(h))
            .map(|(&id, _)| id)
            .collect();
        for id in ids {
            self.kingdom.woods.relay.remove(&id);
            self.stock_block(id);
            self.pile_log(id);
            if self.players.get(&id).is_some_and(|h| h.log.is_some()) {
                self.found = Some((self.tick, id, "THE LOG PILE IS FULL: THE LOG IS LEFT AT THE STAIR".into()));
            }
            if let Some(h) = self.players.get_mut(&id) {
                h.block = None;
                h.log = None;
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/rules/quarrying__tests.rs"]
mod tests;
