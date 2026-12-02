//! A whole cave carried out of one realm and into another: its strata (the
//! layers dug, the shafts sunk, its heads, track, lifts, pumps, props and
//! hung elevators) and the site its rock was made from, so the same rock
//! lies under the same digging wherever it is taken in.
//!
//! What is the party's or the realm's stays behind (the kit, the powder,
//! the vault, the Codex, the kingdom's orders), and so do loose goods (the
//! heap, the pithead, the landings, the heads' piles): a cave taken in is
//! a place to work, not a store. A file is versioned, size-capped and
//! checked as the live game checks a cave before anything is taken in.
//!
//! The bench says it: EXPORT THIS CAVE writes the open cave out; a native
//! host (`plans::disk`) writes it to `~/.angelX/caves/<name>.cave`, reads
//! the folder back as the bench's TAKE IN lines (cards only, so the wire
//! stays light) and, when one is asked for, reads that file whole and
//! hands it to `take_in_cave`, which stakes it a mouth on the realm's map.
use super::delving::{Delving, Kept, CAVES_MOST};
use super::sites;
use crate::rules::Run;
use serde::{Deserialize, Serialize};

pub const CAVE_V: u8 = 1;
pub const CAVE_FILE_MOST: u64 = 4 * 1024 * 1024;
pub const OFFERS_MOST: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaveFile {
    pub v: u8,
    pub name: String,
    pub by: String,
    pub seed: u32,
    pub world: u32,
    pub tile: (i16, i16),
    pub strata: Delving,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaveCard {
    pub key: String,
    pub name: String,
    pub by: String,
    pub sunk: u16,
    pub heads: u16,
}

pub fn clean(mut d: Delving) -> Delving {
    d.rev = 0;
    d.kit = Default::default();
    d.charges = 0;
    d.vault.clear();
    d.codex = Default::default();
    d.book = Default::default();
    d.strike = None;
    d.strike_best = 0;
    d.knock_best = 0;
    d.cages = 0;
    d.track = 0;
    d.elsewhere.clear();
    d.heap.clear();
    d.pithead.clear();
    d.landings.clear();
    d.run_bests.clear();
    d.mouth = None;
    d.site_seed = 0;
    d.site = None;
    for h in &mut d.heads {
        h.pile = 0;
        h.credit = 0;
        h.held.clear();
    }
    d
}

impl CaveFile {
    pub fn valid(&self) -> bool {
        let plain = |s: &str| s.len() <= 40 && s.chars().all(|c| c.is_ascii_graphic() || c == ' ');
        self.v == CAVE_V && plain(&self.name) && plain(&self.by) && self.seed != 0 && self.strata.valid() && self.strata == clean(self.strata.clone())
    }

    pub fn card(&self, key: &str) -> CaveCard {
        CaveCard { key: key.chars().take(64).collect(), name: self.name.clone(), by: self.by.clone(), sunk: self.strata.sunk, heads: self.strata.heads.len() as u16 }
    }
}

impl Run {
    pub fn cave_file(&mut self, by: &str) -> CaveFile {
        self.bank_strata();
        let site = self.caves.site();
        let strata = clean(self.home.strata.clone());
        CaveFile {
            v: CAVE_V,
            name: sites::cave_name(site.seed),
            by: by.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(32).collect::<String>().to_uppercase(),
            seed: site.seed,
            world: site.world_seed,
            tile: (site.tile.0 as i16, site.tile.1 as i16),
            strata,
        }
    }

    pub(crate) fn export_cave(&mut self, id: u32) {
        if self.caves.cave_exports.len() >= 2 {
            return;
        }
        let who = self.players.get(&id).map(|h| if h.name.trim().is_empty() { h.shown_name() } else { h.name.clone() }).unwrap_or_default();
        let file = self.cave_file(&who);
        let line = format!("{} WRITTEN OUT · {} LAYERS · {} HEADS", file.name, file.strata.sunk, file.strata.heads.len());
        self.caves.cave_exports.push(file);
        self.sounds.push("level_up");
        self.seat_notices.push((id, line));
    }

    pub(crate) fn ask_cave(&mut self, id: u32, i: usize) {
        let Some(card) = self.caves.cave_offers.get(i).cloned() else { return };
        if self.home.strata.elsewhere.len() + 1 >= CAVES_MOST {
            self.seat_notices.push((id, format!("THE REALM KEEPS {CAVES_MOST} CAVES AT MOST")));
            return;
        }
        self.caves.cave_wanted = Some(card.key.clone());
        self.seat_notices.push((id, format!("TAKING IN {} BY {}", card.name, card.by)));
    }

    pub fn take_in_cave(&mut self, file: CaveFile) -> Result<(i16, i16), String> {
        if !file.valid() {
            return Err("THAT CAVE FILE IS NOT SOUND".into());
        }
        if self.home.strata.elsewhere.len() + 1 >= CAVES_MOST {
            return Err(format!("THE REALM KEEPS {CAVES_MOST} CAVES AT MOST"));
        }
        let home = sites::home_mouth_tile();
        let mut tile = None;
        'rings: for r in (sites::MOUTHS_APART as i16)..60 {
            for (dx, dy) in [(r, 0), (-r, 0), (0, r), (0, -r), (r, r), (-r, r), (r, -r), (-r, -r)] {
                let t = (home.0 + dx, home.1 + dy);
                let why = self.stake_refused(t);
                if why.as_deref().is_none_or(|w| w.starts_with("A MOUTH WANTS") || w.starts_with("FOUND THE KINGDOM")) {
                    tile = Some(t);
                    break 'rings;
                }
            }
        }
        let Some(tile) = tile else { return Err("NO GROUND CLEAR FOR ANOTHER MOUTH".into()) };
        let mut strata = file.strata;
        strata.site = Some((file.world, file.tile.0, file.tile.1));
        self.home.strata.elsewhere.push(Kept { mouth: Some(tile), seed: file.seed, strata });
        self.home.strata.rev += 1;
        let ids: Vec<u32> = self.players.keys().copied().collect();
        for p in ids {
            self.seat_notices.push((p, format!("{} BY {} TAKEN IN · ITS MOUTH IS ON THE MAP", file.name, file.by)));
        }
        Ok(tile)
    }
}
