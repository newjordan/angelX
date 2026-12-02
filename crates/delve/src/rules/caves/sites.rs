//! New caves: prospect the realm, stake a mouth where the needle trembles,
//! and go down it.
//!
//! The realm's own cave lies under the Delve. Others are staked on the
//! realm's map, a few at most, each with its own seed and strata, so what
//! a cave holds is where it is: a mouth over a mithril lode finds mithril.
//! One cave is open at a time (the one a knight last went down); the rest
//! are kept as they were left, and their mine heads, carts and lifts work
//! on every shift, so a realm can run several mines at once.
use super::delving::{CAVES_MOST, Delving, Kept};
use super::strata::{self, Critical};
use super::{Field, HOME_TILE, home_site};
use crate::rules::Run;

pub const MOUTHS_APART: i32 = 16;
pub const STAKE_COST: [(&str, u32); 2] = [("timber", 20), ("plank", 10)];
pub const STAKE_HOLD: u32 = 60;

pub fn cave_look(seed: u32) -> u8 {
    ((seed >> 7) % 3) as u8
}

pub fn cave_name(seed: u32) -> String {
    const NAMES: [[&str; 5]; 3] = [
        ["AMBER", "HONEYSTONE", "DUNE", "OCHRE", "SUNSTONE"],
        ["MOSS", "FERNDEEP", "LICHEN", "GREENWATER", "WILLOW"],
        ["GLOAM", "CINDER", "EMBER", "NIGHTJAR", "SOOT"],
    ];
    let look = usize::from(cave_look(seed));
    format!("{} CAVE", NAMES[look][((seed >> 11) % 5) as usize])
}

pub fn seed_at(tile: (i16, i16), world: u32) -> u32 {
    let mut h = (tile.0 as u32).wrapping_mul(0x9E37_79B1) ^ (tile.1 as u32).wrapping_mul(0x85EB_CA6B) ^ world;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    (h ^ (h >> 12)).max(2)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub what: Critical,
    pub far: i32,
    pub toward: Option<u8>,
    pub rich: u8,
}

pub fn needle(world: u32, tile: (i32, i32)) -> Option<Reading> {
    let lode = strata::lodes(world)
        .into_iter()
        .map(|l| (l, (l.tile.0 - tile.0).abs().max((l.tile.1 - tile.1).abs())))
        .filter(|(_, d)| *d <= strata::LODE_REACH * 2)
        .min_by_key(|(l, d)| (*d, l.what))?;
    let (l, far) = lode;
    let (dx, dy) = (l.tile.0 - tile.0, l.tile.1 - tile.1);
    let toward = if far <= 2 {
        None
    } else {
        let a = (dx as f32).atan2(-(dy as f32));
        Some(((a / std::f32::consts::FRAC_PI_4).round() as i32).rem_euclid(8) as u8)
    };
    Some(Reading { what: l.what, far, toward, rich: strata::lode_richness(&l, tile) })
}

pub fn home_mouth_tile() -> (i16, i16) {
    static AT: std::sync::OnceLock<(i16, i16)> = std::sync::OnceLock::new();
    *AT.get_or_init(|| {
        let (sx, sy) = crate::world::wishes::delve_stand();
        let g = crate::world::wishes::delve_gate();
        let (yx, yy) = crate::rules::quarrying::yard_spot();
        let yard = ((yx / crate::rules::TILE_UNITS) as i32, (yy / crate::rules::TILE_UNITS) as i32);
        let clear = |x: i32, y: i32| {
            let in_gate = x >= g.tx - 1 && x <= g.tx + g.tw && y >= g.ty - 1 && y <= g.ty + g.th;
            let by_stand = (x - sx).abs() <= 4 && (y - sy).abs() <= 2;
            let by_yard = (x - yard.0).abs() <= 2 && (y - yard.1).abs() <= 1;
            !in_gate && !by_stand && !by_yard && (-1..=1).all(|dx| crate::world::kingdom::step_cost(x + dx, y).is_some())
        };
        for r in 5..16 {
            for (dx, dy) in [(r, 0), (r, 1), (r, -1), (-r, 0), (-r, 1), (0, r), (r, r), (-r, r)] {
                if clear(sx + dx, sy + dy) {
                    return ((sx + dx) as i16, (sy + dy) as i16);
                }
            }
        }
        ((sx + 4) as i16, (sy + 1) as i16)
    })
}

pub const POINTS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];

impl Run {
    pub fn world_seed(&self) -> u32 {
        home_site((self.home.cave_seed as u32).max(1)).world_seed
    }

    pub fn seed_of_mouth(&self, m: (i16, i16)) -> Option<u32> {
        if self.home.strata.mouth == Some(m) {
            return Some(self.home.strata.site_seed).filter(|&s| s != 0);
        }
        self.home.strata.elsewhere.iter().find(|k| k.mouth == Some(m)).map(|k| k.seed).filter(|&s| s != 0)
    }

    pub fn cave_mouths(&self) -> Vec<(Option<(i16, i16)>, bool)> {
        let mut out = vec![(self.home.strata.mouth, true)];
        out.extend(self.home.strata.elsewhere.iter().map(|k| (k.mouth, false)));
        out
    }

    pub(crate) fn party_below(&self) -> bool {
        !self.caves.seats.is_empty() || self.caves.deep.values().any(|f| !f.seats.is_empty())
    }

    pub fn stake_refused(&self, tile: (i16, i16)) -> Option<String> {
        if self.home.strata.elsewhere.len() + 1 >= CAVES_MOST {
            return Some(format!("THE REALM KEEPS {CAVES_MOST} CAVES AT MOST"));
        }
        let t = (i32::from(tile.0), i32::from(tile.1));
        let near = |m: (i32, i32)| (m.0 - t.0).abs().max((m.1 - t.1).abs()) < MOUTHS_APART;
        let mouths = self.cave_mouths();
        let home = home_mouth_tile();
        if mouths.iter().any(|(m, _)| near(m.map_or(HOME_TILE, |m| (i32::from(m.0), i32::from(m.1))))) || near(HOME_TILE) || near((i32::from(home.0), i32::from(home.1))) {
            return Some("TOO NEAR ANOTHER CAVE'S MOUTH".into());
        }
        if self.home.industry.is_empty() {
            return Some("FOUND THE KINGDOM: ITS STORES TIMBER A MOUTH".into());
        }
        let lack: Vec<String> = STAKE_COST
            .iter()
            .filter(|(g, n)| self.home.industry.amount(g) < *n)
            .map(|(g, n)| format!("{n} {}", super::good_name(g)))
            .collect();
        (!lack.is_empty()).then(|| format!("A MOUTH WANTS {}", lack.join(", ")))
    }

    pub fn stake_mouth(&mut self, tile: (i16, i16)) -> Result<(), String> {
        if let Some(why) = self.stake_refused(tile) {
            return Err(why);
        }
        let cost: crate::kingdom::Stock = STAKE_COST.iter().map(|(g, n)| ((*g).to_string(), *n)).collect();
        self.home.industry.spend(crate::kingdom::catalog(), &cost).map_err(|e| e.to_string())?;
        let seed = seed_at(tile, self.world_seed());
        self.home.strata.elsewhere.push(Kept { mouth: Some(tile), seed, strata: Delving::default() });
        self.home.strata.rev += 1;
        self.honour("mouth", "A SECOND CAVE STAKED".into(), 0);
        Ok(())
    }

    pub fn open_cave(&mut self, mouth: Option<(i16, i16)>) -> Result<(), String> {
        if self.home.strata.mouth == mouth {
            return Ok(());
        }
        let Some(at) = self.home.strata.elsewhere.iter().position(|k| k.mouth == mouth) else {
            return Err("NO CAVE THERE".into());
        };
        if self.party_below() {
            return Err("THE PARTY IS BELOW IN ANOTHER CAVE".into());
        }
        self.bank_strata();
        let lit = self.caves.charges.len() + self.caves.deep.values().map(|f| f.charges.len()).sum::<usize>();
        if lit > 0 {
            self.home.strata.charges = (self.home.strata.charges + lit as u8).min(super::charges::CARRY_MOST);
        }
        let rev = self.home.strata.rev;
        let mut cur = std::mem::take(&mut self.home.strata);
        let mut others = std::mem::take(&mut cur.elsewhere);
        let target = others.remove(at);
        let put = Kept { mouth: cur.mouth.take(), seed: std::mem::take(&mut cur.site_seed), strata: cur };
        others.push(put);
        let mut next = target.strata;
        let put = others.last_mut().expect("just put");
        next.kit = std::mem::take(&mut put.strata.kit);
        next.charges = std::mem::take(&mut put.strata.charges);
        next.codex = std::mem::take(&mut put.strata.codex);
        next.book = std::mem::take(&mut put.strata.book);
        next.strike = put.strata.strike.take();
        next.strike_best = std::mem::take(&mut put.strata.strike_best).max(next.strike_best);
        next.cages = std::mem::take(&mut put.strata.cages);
        next.track = std::mem::take(&mut put.strata.track);
        next.knock_best = std::mem::take(&mut put.strata.knock_best).max(next.knock_best);
        let vault = std::mem::take(&mut put.strata.vault);
        for (g, n) in vault {
            *next.vault.entry(g).or_default() += n;
        }
        next.mouth = target.mouth;
        next.site_seed = target.seed;
        next.elsewhere = others;
        next.rev = rev + 1;
        self.home.strata = next;
        self.caves = Field::default();
        self.keep_cave_seed();
        Ok(())
    }
}

impl Run {
    pub(crate) fn tick_prospect(&mut self, inputs: &std::collections::BTreeMap<u32, crate::rules::Input>, door: impl Fn(f32, f32) -> bool) {
        let ids: Vec<u32> = self.players.keys().copied().collect();
        for id in ids {
            let Some(hero) = self.players.get(&id) else { continue };
            if hero.hp == 0 || hero.stone || self.caves.inside(id) {
                self.caves.mouth_stand.remove(&id);
                self.caves.stake_hold.remove(&id);
                continue;
            }
            let Some(input) = inputs.get(&id).copied() else {
                self.caves.mouth_stand.remove(&id);
                self.caves.stake_hold.remove(&id);
                continue;
            };
            let (hx, hy) = (hero.x, hero.y);
            let tile = ((hx / crate::rules::TILE_UNITS) as i16, (hy / crate::rules::TILE_UNITS) as i16);
            let still = input.move_x == 0 && input.move_y == 0;
            // SPACE beside a world line's cart boards it, the cave's own
            // rule on the map: the same key, the same reach.
            let dash_was = self.caves.dash_down.insert(id, input.dash).unwrap_or(false);
            if input.dash && !dash_was && self.board_worldline(id) {
                continue;
            }
            let mut mouths: Vec<((i16, i16), Option<(i16, i16)>)> =
                self.home.strata.elsewhere.iter().filter_map(|k| k.mouth).chain(self.home.strata.mouth).map(|m| (m, Some(m))).collect();
            mouths.push((home_mouth_tile(), None));
            let on_mouth = mouths.into_iter().find(|(m, _)| (m.0 - tile.0).abs() <= 1 && m.1 == tile.1).map(|(_, cave)| cave);
            if on_mouth.is_some() && self.caves.mouth_left.contains(&id) {
                self.caves.mouth_stand.remove(&id);
                continue;
            }
            self.caves.mouth_left.remove(&id);
            if let Some(cave) = on_mouth.filter(|_| still || input.interact) {
                let n = self.caves.mouth_stand.entry(id).or_default();
                if input.interact && *n < super::super::home::DESCEND_HOLD {
                    *n = super::super::home::DESCEND_HOLD;
                } else {
                    *n += 1;
                }
                if *n == super::super::home::DESCEND_HOLD {
                    match self.open_cave(cave) {
                        Ok(()) => {
                            let at = self.players.get(&id).map(|h| (h.x, h.y));
                            self.enter_one(id, false);
                            if let (Some((x, y)), Some(h)) = (at, self.players.get_mut(&id)) {
                                h.x = x;
                                h.y = y;
                            }
                        }
                        Err(why) => self.notices.push(why),
                    }
                }
                if let Some(n) = self.caves.mouth_stand.get_mut(&id) {
                    *n = (*n).min(super::super::home::DESCEND_HOLD + 1);
                }
                continue;
            }
            self.caves.mouth_stand.remove(&id);
            // World track: a line being walked is tended first, whatever
            // tile its walker crosses (a mouth included — the walk takes
            // precedence over the descent while E is held). Rails already
            // down take a hold as a tear, the cave's own rule on the map.
            if self.home.world_laying.contains_key(&id) {
                self.tend_world_laying(id, &input);
                self.caves.stake_hold.remove(&id);
                self.caves.world_hold.remove(&id);
                continue;
            }
            if self.home.worldlines.iter().any(|l| l.cells.contains(&tile)) && input.interact && still && self.tear_worldline(id) {
                self.caves.stake_hold.remove(&id);
                self.caves.world_hold.remove(&id);
                continue;
            }
            if input.interact && still && !door(hx, hy) {
                let n = self.caves.stake_hold.entry(id).or_default();
                *n = (*n + 1).min(STAKE_HOLD + 1);
                if *n == STAKE_HOLD {
                    let line = match self.stake_mouth(tile) {
                        Ok(()) => {
                            let here = needle(self.world_seed(), (i32::from(tile.0), i32::from(tile.1)));
                            match here.filter(|r| r.rich > 0) {
                                Some(r) => format!("A CAVE'S MOUTH IS STAKED OVER {}: STAND ON IT TO GO DOWN", r.what.name().to_ascii_uppercase()),
                                None => "A CAVE'S MOUTH IS STAKED: STAND ON IT TO GO DOWN".into(),
                            }
                        }
                        Err(why) => why,
                    };
                    self.notices.push(line);
                    self.sounds.push("door_open");
                }
                // With a roll of world track carried, a hold on open
                // ground lays rail instead of staking a mouth: the track in
                // the shoulder claims the verb, and the stake waits until it
                // is spent or carried below.
                if self.home.world_track > 0 {
                    let n = self.caves.world_hold.entry(id).or_default();
                    *n = (*n + 1).min(super::worldrails::START_HOLD + 1);
                    if *n == super::worldrails::START_HOLD {
                        self.start_worldline(id);
                    }
                }
            } else {
                self.caves.stake_hold.remove(&id);
                self.caves.world_hold.remove(&id);
            }
        }
    }

    pub fn stake_held(&self, id: u32) -> u32 {
        self.caves.stake_hold.get(&id).copied().unwrap_or(0)
    }
}
