//! Timber by hand: a knight fells a tree and carries the log to the chopping
//! block, and the block chunks it into timber for the camp.
//!
//!   standing tree -> swing x4 -> log on the shoulders -> the chopping block's
//!   pile ([`block_spot`]) -> swing x3 -> four timber -> the camp's stock
//!
//! The trees stand where the realm grows them: on the blank-slate map in the
//! hillside's four woods (`kingdom::hillside::WOODS`, the same woods the sim's
//! woodsmen fell), elsewhere on the old map's tree tiles, each tree's wood by
//! where it grows ([`tree_at`]). A log is heavy, like a quarried block
//! (`quarrying`): the knight who carries it walks slower, can pass it to a
//! friend with E (or set it down with E, and take it up again), and sets it
//! on the pile on reaching the chopping block ([`block_spot`]). The
//! timber goes where timber goes today: the kingdom's stock (`timber`, what
//! the sawpit, the shaft's windlass and the caves' props are paid in), and
//! waits at the block while the camp is not founded or its stores are full.
//!
//! What is cut this run (the stumps, the notches in a tree half felled, the
//! chops into the next log) is the run's own (`kingdom::State::woods`): the
//! woods grow back between runs, and the oldest stump grows back once the
//! party has felled [`STUMPS_MOST`]. The pile and the waiting timber are
//! goods, kept with the stockyard on the realm's home.
use super::*;
use crate::kingdom::catalog;
use crate::world::materials::Wood;

pub const FELL_CHOPS: u8 = 4;
pub const FELL_REACH: f32 = 3.0;
pub const LOG_PACE: f32 = 0.7;
pub const CHUNK_CHOPS: u8 = 3;
pub const TIMBER_PER_LOG: u32 = 4;
pub const BLOCK_REACH: f32 = super::quarrying::YARD_REACH;
pub const PILE_MOST: u32 = 12;
pub const TIMBER_WAITING: u32 = 400;
pub const STUMPS_MOST: usize = 64;
pub const NOTCHED_MOST: usize = 8;
const SALT: u32 = 0x7ee5_10a6;

const HILL_SPACING: u32 = 3;
const HILL_WOODS: [&[Wood]; 4] = [
    &[Wood::Oak, Wood::Oak, Wood::Ash],
    &[Wood::Oak, Wood::Birch, Wood::Ash],
    &[Wood::Pine, Wood::Pine, Wood::Yew],
    &[Wood::Pine, Wood::Birch],
];

const BIOME_WOODS: [&[Wood]; 11] = [
    &[Wood::Oak, Wood::Ash],
    &[Wood::Oak, Wood::Oak, Wood::Ash, Wood::Yew],
    &[Wood::Pine],
    &[Wood::Pine],
    &[Wood::Pine],
    &[Wood::Birch],
    &[Wood::Oak, Wood::Ash],
    &[Wood::Oak, Wood::Birch],
    &[Wood::Ash, Wood::Birch],
    &[Wood::Yew, Wood::Ash],
    &[Wood::Oak, Wood::Pine, Wood::Ash],
];

pub fn tree_at(x: i32, y: i32) -> Option<Wood> {
    if crate::world::plan::tabula() { hill_tree(x, y) } else { map_tree(x, y) }
}

pub fn hill_tree(x: i32, y: i32) -> Option<Wood> {
    let (i, _) = crate::kingdom::hillside::WOODS
        .iter()
        .enumerate()
        .find(|&(_, &(x0, y0, x1, y1))| x > i32::from(x0) && x < i32::from(x1) && y > i32::from(y0) && y < i32::from(y1))?;
    let h = crate::ink::hash(x, y, SALT);
    let kinds = HILL_WOODS[i];
    (h % HILL_SPACING == 0).then(|| kinds[(h >> 8) as usize % kinds.len()])
}

pub fn left_of(shares: &[u32; 4], at: (i16, i16)) -> bool {
    let (x, y) = (i32::from(at.0), i32::from(at.1));
    let Some(i) = hill_wood_of(x, y).filter(|_| crate::world::plan::tabula()) else { return true };
    let turn = (crate::ink::hash(x, y, SALT ^ 0xfe11) >> 4) % 1000;
    turn < shares[i]
}

pub fn hill_wood_of(x: i32, y: i32) -> Option<usize> {
    crate::kingdom::hillside::WOODS
        .iter()
        .position(|&(x0, y0, x1, y1)| x > i32::from(x0) && x < i32::from(x1) && y > i32::from(y0) && y < i32::from(y1))
}

pub fn map_tree(x: i32, y: i32) -> Option<Wood> {
    if crate::world::map::Realm::get().at(x, y) != b'T' {
        return None;
    }
    let h = crate::ink::hash(x, y, SALT);
    let kinds = BIOME_WOODS[usize::from(crate::world::biome::at(x, y).index())];
    Some(kinds[(h >> 8) as usize % kinds.len()])
}

pub fn tile_middle((x, y): (i16, i16)) -> (f32, f32) {
    ((f32::from(x) + 0.5) * TILE_UNITS, (f32::from(y) + 0.5) * TILE_UNITS)
}

pub fn block_spot() -> (f32, f32) {
    if crate::world::plan::tabula() {
        let (sx, sy) = crate::world::wishes::delve_stand();
        return tile_middle(((sx - 10) as i16, (sy + 9) as i16));
    }
    super::quarrying::yard_spot()
}

pub fn block_place() -> &'static str {
    if crate::world::plan::tabula() { "OUTSIDE THE SOUTH GATE" } else { "BY THE STOCKYARD" }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stump {
    pub at: (i16, i16),
    pub wood: Wood,
    pub fell: u64,
    #[serde(default)]
    pub dir: i8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Laid {
    pub at: (i16, i16),
    pub wood: Wood,
    pub tick: u64,
}

pub const LAID_MOST: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notch {
    pub at: (i16, i16),
    pub chops: u8,
    pub struck: u64,
    #[serde(default)]
    pub began: u64,
    #[serde(default)]
    pub grade: u8,
    #[serde(default)]
    pub by: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Woods {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stumps: Vec<Stump>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notches: Vec<Notch>,
    #[serde(skip_serializing_if = "is_zero")]
    pub chunk: u8,
    #[serde(skip_serializing_if = "is_zero_tick")]
    pub chopped: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub laid: Vec<Laid>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub streaks: BTreeMap<u32, (u16, u64)>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub rhythm: BTreeMap<u32, (u64, u64)>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub relay: BTreeMap<u32, (u16, u64, (i16, i16))>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub gems: BTreeMap<u32, u32>,
    #[serde(skip_serializing_if = "is_no_best")]
    pub best: (u16, String),
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub sure_at: BTreeMap<u32, u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record: Option<(u32, u64)>,
    #[serde(with = "tile_pairs", skip_serializing_if = "BTreeMap::is_empty")]
    pub bushes: BTreeMap<(i16, i16), (u64, u8)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duet: Option<((i16, i16), u64)>,
    #[serde(default, skip_serializing_if = "crate::rules::runtime_state::omit", deserialize_with = "crate::rules::runtime_state::transient")]
    pub swing_held: std::collections::BTreeSet<u32>,
    #[serde(default, skip_serializing_if = "crate::rules::runtime_state::omit", deserialize_with = "crate::rules::runtime_state::transient")]
    pub swing_pressed: BTreeMap<u32, u64>,
    #[serde(default, skip_serializing_if = "crate::rules::runtime_state::omit", deserialize_with = "crate::rules::runtime_state::transient")]
    pub told_tap: std::collections::BTreeSet<u32>,
    #[serde(default, skip_serializing_if = "crate::rules::runtime_state::omit", deserialize_with = "crate::rules::runtime_state::transient")]
    pub told_fade: std::collections::BTreeSet<u32>,
    #[serde(default, skip_serializing_if = "crate::rules::runtime_state::omit", deserialize_with = "crate::rules::runtime_state::transient")]
    pub capped_now: Option<u32>,
    #[serde(default, skip_serializing_if = "crate::rules::runtime_state::omit", deserialize_with = "crate::rules::runtime_state::transient")]
    pub held_run: BTreeMap<u32, u8>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub arrived: BTreeMap<u32, u64>,
    #[serde(skip_serializing_if = "is_zero_tick")]
    pub block_began: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub block_grade: u8,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub block_clean: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    Miss = 0,
    Good = 1,
    Clean = 2,
}

pub const FELL_BEAT: u64 = 21;
pub const CLEAN_WINDOW: u64 = 2;
pub const GOOD_WINDOW: u64 = 5;
pub const FLINCH_TICKS: u64 = 10;
pub const LOSE_AFTER: u64 = 3 * FELL_BEAT;
pub const RELAY_GAP: u64 = 3 * crate::rules::HZ as u64;
pub const RELAY_PAYS: u16 = 3;
pub const RELAY_STRIDE: i16 = 2;
pub const RELAY_MOST: u16 = 8;

mod tile_pairs {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::BTreeMap;
    pub fn serialize<S: Serializer, K: Serialize + Ord, V: Serialize>(map: &BTreeMap<K, V>, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(map.iter())
    }
    pub fn deserialize<'de, D: Deserializer<'de>, K: Deserialize<'de> + Ord, V: Deserialize<'de>>(d: D) -> Result<BTreeMap<K, V>, D::Error> {
        Ok(Vec::<(K, V)>::deserialize(d)?.into_iter().collect())
    }
}

pub const REGROW: u64 = 180 * crate::rules::HZ as u64;
pub const BUSHES_CUT_MOST: usize = 256;

pub fn bush_at(x: i32, y: i32) -> bool {
    use crate::kingdom::hillside as hs;
    if !crate::world::plan::tabula() {
        return false;
    }
    let near = |r: hs::Rect, m: i32| x >= i32::from(r.0) - m && x <= i32::from(r.2) + m && y >= i32::from(r.1) - m && y <= i32::from(r.3) + m;
    let keep = (i32::from(hs::KEEP_CENTRE.0), i32::from(hs::KEEP_CENTRE.1));
    if (x - keep.0).abs().max((y - keep.1).abs()) < 16 {
        return false;
    }
    if hs::WOODS.iter().any(|&w| near(w, 0)) || [hs::CLAY, hs::SAND_HOLLOW, hs::FIELDSTONE].iter().any(|&r| near(r, 2)) || hs::CAMP_GROUNDS.iter().any(|&g| near(g, 1)) {
        return false;
    }
    let edge = hs::WOODS.iter().any(|&w| near(w, 2));
    let h = crate::ink::hash(x, y, 0xb05_4e5);
    if h % if edge { 6 } else { 29 } != 0 {
        return false;
    }
    static NEAR: std::sync::OnceLock<(Vec<(i32, i32)>, Vec<(i32, i32)>)> = std::sync::OnceLock::new();
    let (camps, road) = NEAR.get_or_init(|| {
        (
            crate::world::plan::tabula::CAMPS.iter().map(|&c| crate::world::plan::tabula::camp_stand(c)).collect(),
            hs::shaft_road().into_iter().map(|(rx, ry)| (i32::from(rx), i32::from(ry))).collect(),
        )
    });
    camps.iter().all(|&(cx, cy)| (cx - x).abs().max((cy - y).abs()) > 5) && road.iter().all(|&(rx, ry)| (rx - x).abs().max((ry - y).abs()) > 1)
}

pub fn bush_gives(at: (i16, i16), tick: u64) -> BushGift {
    let roll = crate::ink::hash(i32::from(at.0), i32::from(at.1), (tick as u32) ^ 0x1eaf);
    match roll % 9 {
        0 | 1 => BushGift::Heart,
        2 => BushGift::Coin(1 + (roll >> 8) % 3),
        _ => BushGift::Leaves,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BushGift {
    Heart,
    Coin(u32),
    Leaves,
}

impl BushGift {
    pub fn code(self) -> u8 {
        match self {
            BushGift::Leaves => 0,
            BushGift::Heart => 1,
            BushGift::Coin(n) => (n.min(250) + 1) as u8,
        }
    }
    pub fn of_code(code: u8) -> BushGift {
        match code {
            0 => BushGift::Leaves,
            1 => BushGift::Heart,
            n => BushGift::Coin(u32::from(n) - 1),
        }
    }
}

pub const SURE_FIND: u16 = 5;
pub const LAG_ALLOWANCE: u64 = 12;
pub const STREAK_GAP: u64 = 4 * crate::rules::HZ as u64;
pub const FALL_TILES: i32 = 3;
pub const FALL_DAMAGE: u32 = 40;
pub const FALL_STUN: u32 = 2 * crate::rules::HZ;

pub fn seen_of(stamp: Option<u64>, tick: u64, last: u64) -> u64 {
    stamp.map(|s| s.clamp(tick.saturating_sub(LAG_ALLOWANCE), tick)).filter(|&s| s > last).unwrap_or(tick)
}

pub const PRESS_BUFFER: u64 = 4;

fn held_cap(woods: &mut Woods, id: u32, tick: u64, cut: Cut) -> Cut {
    woods.arrived.insert(id, tick);
    if pressed(woods, id, tick) {
        woods.held_run.remove(&id);
        return cut;
    }
    let run = woods.held_run.entry(id).or_insert(0);
    *run = run.saturating_add(1);
    if *run >= 3 || cut == Cut::Clean {
        woods.capped_now = Some(id);
    }
    if cut == Cut::Clean { Cut::Good } else { cut }
}

fn pressed(woods: &Woods, id: u32, tick: u64) -> bool {
    woods.swing_pressed.get(&id).is_some_and(|&t| tick.saturating_sub(t) <= PRESS_BUFFER)
}

pub fn judge(began: u64, last: u64, tick: u64) -> Cut {
    if began == 0 || last == 0 || tick.saturating_sub(last) > LOSE_AFTER {
        return Cut::Good;
    }
    if tick.saturating_sub(last) < FLINCH_TICKS {
        return Cut::Miss;
    }
    let r = tick.saturating_sub(began) % FELL_BEAT;
    let dev = r.min(FELL_BEAT - r);
    if dev <= CLEAN_WINDOW {
        Cut::Clean
    } else if dev <= GOOD_WINDOW {
        Cut::Good
    } else {
        Cut::Miss
    }
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}
fn is_no_best(b: &(u16, String)) -> bool {
    b.0 == 0
}
fn is_zero_tick(n: &u64) -> bool {
    *n == 0
}

impl Woods {
    pub fn sure_due(&mut self, id: u32, streak: u16) -> bool {
        let at = self.sure_at.get(&id).copied().unwrap_or(SURE_FIND);
        let sure = streak >= at;
        if sure {
            self.sure_at.insert(id, streak.saturating_add(SURE_FIND));
        }
        sure
    }

    pub fn next_sure(&self, id: u32) -> u16 {
        self.sure_at.get(&id).copied().unwrap_or(SURE_FIND)
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
    pub fn valid(&self) -> bool {
        self.stumps.len() <= STUMPS_MOST
            && self.notches.len() <= NOTCHED_MOST
            && self.notches.iter().all(|n| n.chops > 0 && n.chops < FELL_CHOPS)
            && self.chunk < CHUNK_CHOPS
            && self.laid.len() <= LAID_MOST
            && self.streaks.len() <= crate::rules::MAX_PLAYERS as usize
            && self.rhythm.len() <= crate::rules::MAX_PLAYERS as usize
            && self.relay.len() <= crate::rules::MAX_PLAYERS as usize
            && self.gems.len() <= crate::rules::MAX_PLAYERS as usize
            && self.best.1.len() <= 64
            && self.held_run.len() <= crate::rules::MAX_PLAYERS as usize
            && self.bushes.len() <= BUSHES_CUT_MOST
            && self.told_fade.len() <= crate::rules::MAX_PLAYERS as usize
            && self.sure_at.len() <= crate::rules::MAX_PLAYERS as usize
            && self.gems.values().all(|&g| g <= 1_000)
            && self.arrived.len() <= crate::rules::MAX_PLAYERS as usize
            && self.notches.iter().all(|n| n.grade <= Cut::Clean as u8)
            && self.block_grade <= Cut::Clean as u8
    }
    pub fn laid_near(&self, x: f32, y: f32) -> Option<Laid> {
        self.laid
            .iter()
            .map(|l| (*l, { let (lx, ly) = tile_middle(l.at); (lx - x).hypot(ly - y) }))
            .filter(|&(_, d)| d < super::quarrying::PASS_REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.tick.cmp(&b.0.tick)))
            .map(|(l, _)| l)
    }

    pub fn felled(&self, at: (i16, i16)) -> bool {
        self.stumps.iter().any(|s| s.at == at)
    }
    pub fn standing(&self, at: (i16, i16)) -> Option<Wood> {
        tree_at(i32::from(at.0), i32::from(at.1)).filter(|_| !self.felled(at))
    }
    pub fn chops(&self, at: (i16, i16)) -> u8 {
        self.notches.iter().find(|n| n.at == at).map_or(0, |n| n.chops)
    }
    pub fn tree_near(&self, x: f32, y: f32) -> Option<((i16, i16), Wood)> {
        self.tree_near_where(x, y, |_| true)
    }

    pub fn tree_near_where(&self, x: f32, y: f32, keep: impl Fn((i16, i16)) -> bool) -> Option<((i16, i16), Wood)> {
        let (tx, ty) = ((x / TILE_UNITS).floor() as i32, (y / TILE_UNITS).floor() as i32);
        let mut best: Option<(f32, (i16, i16), Wood)> = None;
        for dy in -2..=2 {
            for dx in -2..=2 {
                let at = ((tx + dx) as i16, (ty + dy) as i16);
                let Some(wood) = self.standing(at).filter(|_| keep(at)) else { continue };
                let (mx, my) = tile_middle(at);
                let d = (mx - x).hypot(my - y);
                if d < FELL_REACH && best.is_none_or(|(b, bat, _)| d < b || (d == b && (at.1, at.0) < (bat.1, bat.0))) {
                    best = Some((d, at, wood));
                }
            }
        }
        best.map(|(_, at, wood)| (at, wood))
    }
}

impl Run {
    pub(super) fn relay_pass(&mut self, from: u32, to: u32) {
        let tick = self.tick;
        let here = self.players.get(&to).map_or((0, 0), |h| ((h.x / TILE_UNITS).floor() as i16, (h.y / TILE_UNITS).floor() as i16));
        let log = self.players.get(&from).is_some_and(|h| h.log.is_some());
        let dest = if log { block_spot() } else { super::quarrying::yard_spot() };
        let dest = ((dest.0 / TILE_UNITS).floor() as i16, (dest.1 / TILE_UNITS).floor() as i16);
        let gap = |p: (i16, i16)| (i32::from(p.0) - i32::from(dest.0)).abs().max((i32::from(p.1) - i32::from(dest.1)).abs());
        let surface = self.dungeon.depth == 0 && self.room().kind == RoomKind::Kingdom;
        const NOWHERE: (i16, i16) = (i16::MIN, i16::MIN);
        let relay = &mut self.kingdom.woods.relay;
        let (n, best) = match relay.remove(&from) {
            Some((n, took, at)) if tick.saturating_sub(took) <= RELAY_GAP && surface && at != NOWHERE => {
                if gap(at) - gap(here) >= i32::from(RELAY_STRIDE) { (n.saturating_add(1).min(RELAY_MOST), here) } else { (n, if gap(here) < gap(at) { here } else { at }) }
            }
            Some((n, took, _)) if tick.saturating_sub(took) <= RELAY_GAP => (n, if surface { here } else { NOWHERE }),
            _ => (1, if surface { here } else { NOWHERE }),
        };
        relay.insert(to, (n, tick, best));
    }

    pub(super) fn gem_ends(&mut self, id: u32) {
        let Some(gem) = self.kingdom.woods.gems.remove(&id) else { return };
        let strides = u32::from(self.kingdom.woods.relay.get(&id).map_or(0, |r| r.0.saturating_sub(1)));
        let coin = gem * (2 + strides) / 2;
        self.home.stockyard.coin = self.home.stockyard.coin.saturating_add(coin).min(super::stockyard::COIN_WAITING);
        self.sounds.push("gold");
        let line = if strides >= 1 { format!("THE GEM, BROUGHT IN A RELAY: {coin} COIN FOR THE CAMP") } else { format!("THE GEM: {coin} COIN FOR THE CAMP") };
        self.found = Some((self.tick, id, line));
    }

    pub(super) fn relay_ends(&mut self, id: u32) {
        let Some((n, _, _)) = self.kingdom.woods.relay.remove(&id) else { return };
        if n < RELAY_PAYS {
            return;
        }
        let coin = u32::from(n) * 2;
        self.home.stockyard.coin = self.home.stockyard.coin.saturating_add(coin).min(super::stockyard::COIN_WAITING);
        self.sounds.push("gold");
        self.found = Some((self.tick, id, format!("RELAY X{n}! {coin} COIN FOR THE CAMP")));
    }

    pub fn tree_left(&self, at: (i16, i16)) -> bool {
        left_of(&self.wood_shares(), at)
    }

    pub fn wood_shares(&self) -> [u32; 4] {
        let mut shares = [1000u32; 4];
        if !crate::world::plan::tabula() {
            return shares;
        }
        for (i, share) in shares.iter_mut().enumerate() {
            let Some(&left) = self.home.industry.nature.get(&format!("wood-{i}")) else { continue };
            let (x0, y0, x1, y1) = crate::kingdom::hillside::WOODS[i];
            let cap = ((i32::from(x1) - i32::from(x0) + 1) * (i32::from(y1) - i32::from(y0) + 1)) as u32 * crate::kingdom::hillside::WOOD_DENSITY;
            *share = (u64::from(left.min(cap)) * 1000 / u64::from(cap.max(1))) as u32;
        }
        shares
    }

    pub fn bush_before(&self, id: u32) -> Option<(i16, i16)> {
        let h = self.players.get(&id)?;
        let aim = h.aim_x.hypot(h.aim_y);
        let (ax, ay) = if aim > 0.1 { (h.aim_x / aim, h.aim_y / aim) } else { (0.0, 1.0) };
        let (x, y) = (((h.x + ax * TILE_UNITS * 0.9) / TILE_UNITS).floor() as i32, ((h.y + ay * TILE_UNITS * 0.9) / TILE_UNITS).floor() as i32);
        let finds: Vec<(i32, i32)> = self.standing_finds().into_iter().map(|(_, f)| f.at).collect();
        (self.bush_grows(x, y, &finds) && !self.kingdom.woods.bushes.contains_key(&(x as i16, y as i16))).then_some((x as i16, y as i16))
    }

    pub fn bush_grows(&self, x: i32, y: i32, finds: &[(i32, i32)]) -> bool {
        bush_at(x, y)
            && self.room().tile(x, y) == Tile::Floor
            && !self.home.industry.roads.contains(&(x as i16, y as i16))
            && finds.iter().all(|&(fx, fy)| (fx - x).abs().max((fy - y).abs()) > 1)
    }

    fn cut_bush(&mut self, id: u32) -> bool {
        let Some(at) = self.bush_before(id) else { return false };
        let tick = self.tick;
        self.sounds.push("hit_blade");
        let gift = match bush_gives(at, tick) {
            BushGift::Heart => match self.players.get_mut(&id).filter(|h| h.hp < h.max_hp) {
                Some(h) => {
                    h.hp = (h.hp + h.max_hp.div_ceil(5)).min(h.max_hp);
                    self.sounds.push("potion");
                    BushGift::Heart
                }
                None => BushGift::Leaves,
            },
            BushGift::Coin(n) => {
                self.home.stockyard.coin = self.home.stockyard.coin.saturating_add(n).min(super::stockyard::COIN_WAITING);
                self.sounds.push("gold");
                BushGift::Coin(n)
            }
            BushGift::Leaves => BushGift::Leaves,
        };
        let woods = &mut self.kingdom.woods;
        woods.bushes.insert(at, (tick, gift.code()));
        while woods.bushes.len() > BUSHES_CUT_MOST {
            let Some((&oldest, _)) = woods.bushes.iter().min_by_key(|(_, v)| v.0) else { break };
            woods.bushes.remove(&oldest);
        }
        true
    }

    fn open_for_log(&self, at: (i16, i16)) -> bool {
        let (x, y) = (i32::from(at.0), i32::from(at.1));
        let room = self.room();
        x > 0
            && y > 0
            && x < room.cols as i32 - 1
            && y < room.rows as i32 - 1
            && room.tile(x, y) == Tile::Floor
            && !(tree_at(x, y).is_some() && self.tree_left(at))
            && !self.kingdom.woods.laid.iter().any(|l| l.at == at)
    }

    pub fn tree_in_reach(&self, x: f32, y: f32) -> Option<((i16, i16), Wood)> {
        let shares = self.wood_shares();
        self.kingdom.woods.tree_near_where(x, y, |at| left_of(&shares, at))
    }

    pub fn tree_for(&self, id: u32) -> Option<((i16, i16), Wood)> {
        let h = self.players.get(&id)?;
        let shares = self.wood_shares();
        self.kingdom.woods.tree_near_where(h.x, h.y, |at| left_of(&shares, at) && Self::faces(h, at))
    }

    pub fn log_of(&self, id: u32) -> Option<Wood> {
        self.players.get(&id)?.log
    }

    pub(super) fn hands_free(h: &Hero) -> bool {
        h.block.is_none() && h.log.is_none()
    }

    pub(super) fn tick_axes(&mut self, inputs: &BTreeMap<u32, Input>) {
        if !self.active() || self.dungeon.depth != 0 || self.room().kind != RoomKind::Kingdom {
            return;
        }
        self.tick_axes_inner(inputs);
        self.tell_tap();
    }

    fn tick_axes_inner(&mut self, inputs: &BTreeMap<u32, Input>) {
        let tick = self.tick;
        let (bx, by) = block_spot();
        let ids: Vec<u32> = self
            .players
            .iter()
            .filter(|(_, h)| h.hp > 0 && !h.absent && !h.stone && h.sword && h.swing == 8)
            .map(|(&id, _)| id)
            .collect();
        let here: Vec<u32> = self.players.keys().copied().collect();
        self.kingdom.woods.rhythm.retain(|id, _| here.contains(id));
        for id in ids {
            let (x, y, free) = {
                let h = &self.players[&id];
                (h.x, h.y, Self::hands_free(h))
            };
            let seen = self.seen_tick(inputs, id);
            let carrying_log = self.players[&id].log.is_some();
            if (free || carrying_log) && self.home.stockyard.log_count() > 0 && (x - bx).hypot(y - by) < BLOCK_REACH {
                self.chop_block(id, seen);
                continue;
            }
            if self.tree_for(id).is_none() && self.cut_bush(id) {
                continue;
            }
            let Some((at, wood)) = self.tree_for(id) else { continue };
            if !free {
                let line = if self.players[&id].log.is_some() { "HANDS FULL: TAKE THE LOG TO THE CHOPPING BLOCK" } else { "HANDS FULL: SET THE BLOCK DOWN FIRST" };
                self.found = Some((tick, id, line.into()));
                continue;
            }
            let woods = &mut self.kingdom.woods;
            let old = woods.notches.iter().find(|n| n.at == at).copied();
            let (began, last) = woods.rhythm.get(&id).copied().unwrap_or((0, 0));
            let joined = woods
                .notches
                .iter()
                .filter(|n| n.at == at && n.by != id)
                .find_map(|n| woods.rhythm.get(&n.by).filter(|&&(b, l)| b > 0 && tick.saturating_sub(l) <= LOSE_AFTER).map(|&(b, _)| b));
            let cut = judge(began, last, seen);
            let cut = held_cap(woods, id, tick, cut);
            let began = if began == 0 || seen.saturating_sub(last) > LOSE_AFTER { joined.unwrap_or(seen) } else { began };
            woods.rhythm.insert(id, (began, seen));
            let together = cut == Cut::Clean
                && old.is_some_and(|n| n.by != id && n.grade == Cut::Clean as u8 && woods.rhythm.get(&n.by).is_some_and(|r| r.1.abs_diff(seen) <= CLEAN_WINDOW + 1));
            let chops = old.map_or(0, |n| n.chops) + cut as u8 + u8::from(together);
            if together {
                woods.duet = Some((at, tick));
            }
            self.sounds.push(if cut == Cut::Miss { "clang" } else { "hit_axe" });
            if cut == Cut::Clean {
                self.sounds.push("hit_note");
            }
            let streak = self.streak(id, cut);
            let woods = &mut self.kingdom.woods;
            woods.notches.retain(|n| n.at != at);
            if chops < FELL_CHOPS {
                woods.notches.push(Notch { at, chops, struck: tick, began, grade: cut as u8, by: id });
                while woods.notches.len() > NOTCHED_MOST {
                    woods.notches.remove(0);
                }
                continue;
            }
            let dir: i8 = if x < tile_middle(at).0 { 1 } else { -1 };
            woods.stumps.push(Stump { at, wood, fell: tick, dir });
            while woods.stumps.len() > STUMPS_MOST {
                woods.stumps.remove(0);
            }
            if let Some(h) = self.players.get_mut(&id) {
                h.log = Some(wood);
            }
            self.sounds.push("crack_open");
            self.fx.push(Fx::Shake(3));
            let flattened = self.timber_falls(id, at, dir);
            let roll = crate::ink::hash(i32::from(at.0), i32::from(at.1), (tick as u32) ^ 0x4e57);
            let sure = self.kingdom.woods.sure_due(id, streak);
            let find = if (streak >= 3 && roll % 3 == 0) || sure {
                let two = sure && streak >= 2 * SURE_FIND;
                let d = i16::from(dir);
                let spots: Vec<(i16, i16)> = [(at.0 - d, at.1), (at.0, at.1 + 1), (at.0 - d, at.1 + 1), (at.0, at.1 - 1), (at.0 - d, at.1 - 1), (at.0 + d, at.1 + 1)]
                    .into_iter()
                    .filter(|&p| self.open_for_log(p))
                    .take(if two { 2 } else { 1 })
                    .collect();
                let spots = if spots.is_empty() { vec![(at.0 - d, at.1)] } else { spots };
                let woods = &mut self.kingdom.woods;
                for side in spots {
                    woods.laid.push(Laid { at: side, wood, tick });
                }
                while woods.laid.len() > LAID_MOST {
                    woods.laid.remove(0);
                }
                self.sounds.push("relic_find");
                Some(if two { "HEARTWOOD X2! TWO MORE LOGS BY THE STUMP" } else { "HEARTWOOD! A SECOND LOG BY THE STUMP" }.to_string())
            } else if roll % if streak >= 3 { 4 } else { 9 } == 1 {
                let coin = 3 + roll % 6;
                self.home.stockyard.coin = self.home.stockyard.coin.saturating_add(coin).min(super::stockyard::COIN_WAITING);
                self.sounds.push("gold");
                Some(format!("A BIRD'S NEST: {coin} COIN FOR THE CAMP"))
            } else {
                None
            };
            let line = match (find, flattened) {
                (Some(f), _) => f,
                (None, Some(what)) => format!("TIMBER! IT FELL ON {what}"),
                (None, None) if streak >= 2 => format!("TIMBER! {} LOG, STREAK {streak}", wood.word()),
                (None, None) => format!("TIMBER! {} LOG: CARRY IT TO THE CHOPPING BLOCK", wood.word()),
            };
            self.found = Some((tick, id, line));
            self.took.insert(
                id,
                (
                    tick,
                    format!("{} LOG", wood.word()),
                    format!(
                        "{} Heavy: you walk slower. Carry it to the chopping block {} and swing there to chunk it into timber. E sets it down; E beside it takes it up again.",
                        wood.says(),
                        block_place().to_lowercase()
                    ),
                ),
            );
        }
    }

    fn chop_block(&mut self, id: u32, seen: u64) {
        let tick = self.tick;
        let woods = &mut self.kingdom.woods;
        let (began, last) = woods.rhythm.get(&id).copied().unwrap_or((0, 0));
        let fresh = began == 0 || seen.saturating_sub(last) > LOSE_AFTER;
        let cut = judge(began, last, seen);
        let cut = held_cap(woods, id, tick, cut);
        woods.rhythm.insert(id, (if fresh { seen } else { began }, seen));
        if woods.chunk == 0 {
            woods.block_clean = true;
        }
        woods.block_began = if fresh { seen.max(1) } else { woods.block_began };
        woods.chopped = tick.max(1);
        woods.block_grade = cut as u8;
        self.sounds.push(if cut == Cut::Miss { "clang" } else { "hit_axe" });
        if cut == Cut::Clean {
            self.sounds.push("hit_note");
        }
        self.streak(id, cut);
        let woods = &mut self.kingdom.woods;
        if cut == Cut::Miss {
            woods.block_clean = false;
            return;
        }
        if !fresh && cut != Cut::Clean {
            woods.block_clean = false;
        }
        woods.chunk += 1;
        if woods.chunk < CHUNK_CHOPS {
            return;
        }
        let clean = woods.block_clean;
        woods.chunk = 0;
        woods.block_clean = false;
        let Some(wood) = self.next_log() else { return };
        let (good, base) = wood.yields();
        let n = if clean { base + base / 2 } else { base };
        let yard = &mut self.home.stockyard;
        if let Some(left) = yard.logs.get_mut(&wood) {
            *left -= 1;
        }
        yard.logs.retain(|_, n| *n > 0);
        yard.chunked = yard.chunked.saturating_add(1);
        if good == "pole" {
            yard.poles = (yard.poles + n).min(TIMBER_WAITING);
        } else {
            yard.timber = (yard.timber + n).min(TIMBER_WAITING);
        }
        yard.rev = yard.rev.saturating_add(1);
        let site = self.keep_live();
        let yard_before = site.map_or(0, |s| self.home.industry.yard_stock(s, "pole"));
        let taken = self.deliver_timber();
        let to_scaffold = site.map_or(0, |s| self.home.industry.yard_stock(s, "pole").saturating_sub(yard_before));
        self.sounds.push("spoil_pickup");
        let (did, what) = if good == "pole" { ("SPLIT", "SCAFFOLD POLES") } else { ("CHUNKED", "TIMBER") };
        let did = if clean { format!("CLEAN {did}") } else { did.to_string() };
        let line = if good == "pole" && to_scaffold > 0 {
            format!("{} LOG {did}: {to_scaffold} POLE{} TO THE KEEP'S SCAFFOLD", wood.word(), if to_scaffold == 1 { "" } else { "S" })
        } else if taken > 0 {
            format!("{} LOG {did}: {n} {what} FOR THE CAMP", wood.word())
        } else {
            format!("{} LOG {did}: {n} {what} WAIT AT THE BLOCK", wood.word())
        };
        self.found = Some((tick, id, line.clone()));
        let uses = if good == "pole" {
            "SCAFFOLD POLES: A CARPENTER STANDS THEM IN THE KEEP'S YARD, AND THE MASONS MAY CLIMB".to_string()
        } else {
            super::caves::codex::uses_of("timber").unwrap_or_else(|| "TIMBER: THE KINGDOM BUILDS WITH IT".into())
        };
        let waits = if taken > 0 {
            ""
        } else if self.home.industry.is_empty() {
            " They wait at the block until the camp is founded."
        } else {
            " They wait at the block: the camp's stores are full. Build a Store shed (twelve timber, sixty more of every good) or a Warehouse (a hundred more), joined by road to the camp."
        };
        self.took.insert(id, (tick, line, format!("{}.{waits}", sentence(&uses))));
    }

    pub(super) fn faces(h: &Hero, at: (i16, i16)) -> bool {
        let (tx, ty) = tile_middle(at);
        let (dx, dy) = (tx - h.x, ty - h.y);
        let (aim, d) = (h.aim_x.hypot(h.aim_y), dx.hypot(dy));
        aim < 0.1 || d < 0.5 || (dx * h.aim_x + dy * h.aim_y) / (aim * d) > 0.2
    }

    pub(super) fn seen_tick(&self, inputs: &BTreeMap<u32, Input>, id: u32) -> u64 {
        let last = self.kingdom.woods.rhythm.get(&id).map_or(0, |r| r.1);
        seen_of(inputs.get(&id).and_then(|i| i.latch_tick), self.tick, last)
    }

    pub(super) fn judge_swing(&mut self, id: u32, seen: u64) -> Cut {
        let tick = self.tick;
        let here: Vec<u32> = self.players.keys().copied().collect();
        let woods = &mut self.kingdom.woods;
        woods.rhythm.retain(|k, _| here.contains(k));
        let (began, last) = woods.rhythm.get(&id).copied().unwrap_or((0, 0));
        let cut = judge(began, last, seen);
        let cut = held_cap(woods, id, tick, cut);
        let began = if began == 0 || seen.saturating_sub(last) > LOSE_AFTER { seen } else { began };
        woods.rhythm.insert(id, (began, seen));
        cut
    }

    pub(super) fn tell_tap(&mut self) {
        if self.found.as_ref().is_some_and(|f| f.0 == self.tick) {
            return;
        }
        let Some(id) = self.kingdom.woods.capped_now.take() else { return };
        if self.kingdom.woods.told_tap.insert(id) {
            self.found = Some((self.tick, id, "TAP THE SWING ON THE BEAT: A HELD KEY IS NEVER CLEAN".into()));
        }
    }

    pub(super) fn note_swings(&mut self, inputs: &BTreeMap<u32, Input>) {
        let tick = self.tick;
        let down: std::collections::BTreeSet<u32> = inputs.iter().filter(|(_, i)| i.valid() && i.swing).map(|(&id, _)| id).collect();
        let players = &self.players;
        let woods = &mut self.kingdom.woods;
        woods.arrived.retain(|id, t| players.contains_key(id) && tick.saturating_sub(*t) <= LOSE_AFTER);
        woods.held_run.retain(|id, _| players.contains_key(id));
        woods.told_fade.retain(|id| players.contains_key(id));
        let rain = crate::world::weather::spell_at(tick, self.seed).wets();
        let land = &self.kingdom.land;
        let woods = &mut self.kingdom.woods;
        woods.bushes.retain(|&(x, y), v| {
            let vit = u64::from(land.at(i32::from(x), i32::from(y)).max(100));
            let limit = REGROW * u64::from(super::ecology::REST) / vit;
            tick.saturating_sub(v.0) < if rain { limit * 2 / 3 } else { limit }
        });
        woods.streaks.retain(|_, s| tick.saturating_sub(s.1) <= STREAK_GAP);
        woods.sure_at.retain(|k, _| woods.streaks.contains_key(k));
        if woods.record.is_some_and(|r| !woods.streaks.contains_key(&r.0)) {
            woods.record = None;
        }
        if tick % 3 != 0 {
            for (id, s) in woods.streaks.iter_mut() {
                if players.get(id).is_some_and(|h| (h.log.is_some() || h.block.is_some()) && h.hp > 0 && !h.absent) {
                    s.1 = s.1.saturating_add(1).min(tick);
                }
            }
        }
        for &id in down.difference(&woods.swing_held) {
            woods.swing_pressed.insert(id, tick);
        }
        woods.swing_pressed.retain(|_, t| tick.saturating_sub(*t) <= PRESS_BUFFER);
        woods.swing_held = down;
        let low = woods.streaks.iter().find(|&(id, &(n, last))| n >= 2 && tick.saturating_sub(last) * 10 >= STREAK_GAP * 7 && !woods.told_fade.contains(id)).map(|(&id, _)| id);
        if let Some(id) = low.filter(|_| self.found.as_ref().is_none_or(|f| f.0 != tick)) {
            self.kingdom.woods.told_fade.insert(id);
            self.found = Some((tick, id, "KEEP SWINGING OR CARRY ON: A STREAK FADES WITHOUT A SWING".into()));
        }
        let woods = &mut self.kingdom.woods;
        let knocks: Vec<u32> = woods
            .rhythm
            .iter()
            .filter(|&(id, &(began, last))| began > 0 && tick > began && tick.saturating_sub(last) <= LOSE_AFTER && (tick - began) % FELL_BEAT == 0 && !woods.swing_pressed.get(id).is_some_and(|t| tick.saturating_sub(*t) <= 2))
            .map(|(&id, _)| id)
            .collect();
        if !self.active() {
            return;
        }
        for id in knocks {
            self.seat_sounds.push((id, "beat_knock"));
        }
    }

    pub(super) fn streak(&mut self, id: u32, cut: Cut) -> u16 {
        let tick = self.tick;
        let before = self.kingdom.woods.streaks.get(&id).map_or(0, |s| s.0);
        let streaks = &mut self.kingdom.woods.streaks;
        streaks.retain(|_, (_, last)| tick.saturating_sub(*last) <= STREAK_GAP);
        let n = streaks.get(&id).map_or(0, |s| s.0);
        let n = match cut {
            Cut::Miss => 0,
            Cut::Good => n,
            Cut::Clean => n.saturating_add(1),
        };
        if n == 0 {
            streaks.remove(&id);
        } else {
            streaks.insert(id, (n, tick));
        }
        let woods = &mut self.kingdom.woods;
        if n < before || n == 0 {
            woods.sure_at.remove(&id);
            if woods.record.is_some_and(|r| r.0 == id) {
                woods.record = None;
            }
        }
        woods.sure_at.retain(|k, _| woods.streaks.contains_key(k));
        if woods.record.is_some_and(|r| !woods.streaks.contains_key(&r.0)) {
            woods.record = None;
        }
        if n > woods.best.0 {
            let name: String = self.players.get(&id).map_or_else(String::new, |h| h.name.chars().take(16).collect());
            if woods.record.map(|r| r.0) != Some(id) {
                let passed = woods.best.0 >= 3 && woods.record.is_none();
                woods.record = Some((id, if passed { tick } else { 0 }));
                if passed {
                    self.sounds.push("level_up");
                }
            }
            woods.best = (n, name);
        }
        n
    }

    fn timber_falls(&mut self, feller: u32, at: (i16, i16), dir: i8) -> Option<String> {
        let (tx, ty) = tile_middle(at);
        let span = (FALL_TILES as f32 + 0.5) * TILE_UNITS;
        let under = |x: f32, y: f32| {
            let along = (x - tx) * f32::from(dir);
            along > 0.0 && along < span && (y - ty).abs() < TILE_UNITS * 0.8
        };
        let mut hit: Option<String> = None;
        for e in self.enemies.iter_mut().filter(|e| e.hp > 0 && under(e.x, e.y)) {
            e.hp = e.hp.saturating_sub(FALL_DAMAGE);
            e.frozen = e.frozen.max(FALL_STUN);
            hit.get_or_insert_with(|| spaced(&format!("{:?}", e.kind)));
        }
        let room = self.room().clone();
        let open = |x: f32, y: f32| room.tile((x / TILE_UNITS).floor() as i32, (y / TILE_UNITS).floor() as i32) == Tile::Floor;
        for (&id, h) in self.players.iter_mut() {
            if id == feller || h.hp == 0 || h.absent || h.stone || !under(h.x, h.y) {
                continue;
            }
            let first = if h.y >= ty { 1.2 } else { -1.2 } * TILE_UNITS;
            if let Some(dy) = [first, -first].into_iter().find(|&dy| open(h.x, ty + dy)) {
                h.y = ty + dy;
                hit.get_or_insert_with(|| "A FRIEND (SHOVED CLEAR)".to_string());
            }
        }
        if hit.is_some() {
            self.fx.push(Fx::Shake(5));
            self.sounds.push("rock_land");
        }
        hit.map(|w| {
            if w.starts_with("A FRIEND") {
                w
            } else {
                let an = if w.starts_with(['A', 'E', 'I', 'O', 'U']) { "AN" } else { "A" };
                format!("{an} {w}")
            }
        })
    }

    pub fn next_log(&self) -> Option<Wood> {
        self.home.stockyard.logs.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))).map(|(w, _)| *w)
    }

    pub(super) fn pile_log(&mut self, id: u32) {
        let Some(wood) = self.players.get(&id).and_then(|h| h.log) else { return };
        if self.home.stockyard.log_count() >= PILE_MOST {
            const FULL: &str = "THE LOG PILE IS FULL: SWING AT THE BLOCK TO CHUNK ONE";
            if self.found.as_ref().is_none_or(|(_, who, line)| *who != id || line != FULL) {
                self.found = Some((self.tick, id, FULL.into()));
            }
            return;
        }
        if let Some(h) = self.players.get_mut(&id) {
            h.log = None;
        }
        self.relay_ends(id);
        let yard = &mut self.home.stockyard;
        *yard.logs.entry(wood).or_default() += 1;
        yard.rev = yard.rev.saturating_add(1);
        self.sounds.push("step_wood");
        let held = self.home.stockyard.log_count();
        let name = self.players.get(&id).map_or_else(String::new, |h| h.name.clone());
        self.notices.push(format!("{name} sets a log of {} on the pile. {held} to chunk.", wood.name()));
    }

    pub(super) fn deliver_timber(&mut self) -> u32 {
        if (self.home.stockyard.timber == 0 && self.home.stockyard.poles == 0) || self.home.industry.is_empty() {
            return 0;
        }
        let timber = self.home.industry.receive(catalog(), "timber", self.home.stockyard.timber);
        let mut poles = self.home.industry.receive(catalog(), "pole", self.home.stockyard.poles);
        if poles < self.home.stockyard.poles
            && let Some(site) = self.keep_live()
        {
            poles += self.home.industry.yard_poles(catalog(), site, self.home.stockyard.poles - poles);
        }
        if timber + poles > 0 {
            self.home.stockyard.timber -= timber;
            self.home.stockyard.poles -= poles;
            self.home.stockyard.rev = self.home.stockyard.rev.saturating_add(1);
        }
        timber + poles
    }

    pub fn timber_prompt(&self, id: u32) -> Option<String> {
        if self.dungeon.depth != 0 || self.room().kind != RoomKind::Kingdom {
            return None;
        }
        let h = self.players.get(&id).filter(|h| h.hp > 0 && !h.absent)?;
        if let Some(g) = self.gift_near(id) {
            return Some(format!("{}, LEFT FOR YOU: TAKE IT [E]", g.kind.words()));
        }
        let (bx, by) = block_spot();
        let at_block = (h.x - bx).hypot(h.y - by) < BLOCK_REACH;
        let pile = self.home.stockyard.log_count();
        if at_block && pile > 0 && (Self::hands_free(h) || h.log.is_some()) {
            let left = CHUNK_CHOPS - self.kingdom.woods.chunk;
            let next = self.next_log().unwrap_or(Wood::Oak);
            let into = if next.yields().0 == "pole" { "SPLIT IT INTO POLES" } else { "CHUNK IT INTO TIMBER" };
            return Some(format!("SWING [Q]: {} LOG, {into}, {left} MORE. {pile} ON THE PILE", next.word()));
        }
        let waiting = self.home.stockyard.timber + self.home.stockyard.poles;
        if at_block && pile == 0 && waiting > 0 && h.log.is_none() && !self.home.industry.is_empty() {
            return Some(format!("{waiting} WAIT HERE: THE CAMP IS FULL. BUILD A STORE SHED FOR ROOM"));
        }
        if at_block && pile == 0 && Self::hands_free(h) {
            return Some("THE CHOPPING BLOCK: FELL A TREE, BRING THE LOG, SWING [Q]".to_string());
        }
        if let Some(wood) = h.log {
            return Some(format!("{} LOG: CARRY IT TO THE CHOPPING BLOCK. E SETS IT DOWN", wood.word()));
        }
        if Self::hands_free(h)
            && let Some(l) = self.kingdom.woods.laid_near(h.x, h.y)
        {
            return Some(format!("E TAKES UP THE {} LOG", l.wood.word()));
        }
        let Some((at, wood)) = self.tree_for(id) else {
            if self.bush_before(id).is_some() {
                return Some("A BUSH: SWING [Q] TO CUT IT".to_string());
            }
            let (_, wood) = self.tree_in_reach(h.x, h.y)?;
            return Some(format!("{}: FACE IT AND SWING [Q] TO FELL IT", wood.word()));
        };
        if !Self::hands_free(h) {
            return Some(format!("{}: SET DOWN WHAT YOU CARRY TO FELL IT", wood.word()));
        }
        let left = FELL_CHOPS.saturating_sub(self.kingdom.woods.chops(at));
        let begun = self.kingdom.woods.notches.iter().any(|n| n.at == at && n.by == id);
        if begun && !self.kingdom.woods.streaks.get(&id).is_some_and(|s| self.tick.saturating_sub(s.1) <= STREAK_GAP) {
            return Some("SWING [Q] AS THE RING CLOSES: CLEAN CUTS COUNT TWICE".to_string());
        }
        Some(format!("{}: SWING [Q] TO FELL IT, {left} MORE", wood.word()))
    }
}

impl Run {
    pub(super) fn lay_or_lift_logs(&mut self, fresh: &[u32]) {
        if self.dungeon.depth != 0 || self.room().kind != RoomKind::Kingdom {
            return;
        }
        for &id in fresh {
            let Some(h) = self.players.get(&id).filter(|h| h.hp > 0 && !h.absent && !h.stone) else { continue };
            let (x, y) = (h.x, h.y);
            if let Some(wood) = h.log.filter(|_| h.block.is_none()) {
                let at = ((x / TILE_UNITS).floor() as i16, (y / TILE_UNITS).floor() as i16);
                if let Some(h) = self.players.get_mut(&id) {
                    h.log = None;
                }
                let woods = &mut self.kingdom.woods;
                woods.laid.push(Laid { at, wood, tick: self.tick });
                while woods.laid.len() > LAID_MOST {
                    woods.laid.remove(0);
                }
                self.sounds.push("step_wood");
                self.found = Some((self.tick, id, format!("{} LOG SET DOWN: E BESIDE IT TAKES IT UP", wood.word())));
            } else if Self::hands_free(h)
                && let Some(l) = self.kingdom.woods.laid_near(x, y)
            {
                if let Some(i) = self.kingdom.woods.laid.iter().position(|o| *o == l) {
                    self.kingdom.woods.laid.remove(i);
                }
                if let Some(h) = self.players.get_mut(&id) {
                    h.log = Some(l.wood);
                }
                self.sounds.push("step_wood");
                self.found = Some((self.tick, id, format!("TAKES UP THE {} LOG", l.wood.word())));
            }
        }
    }
}

fn spaced(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if i > 0 && c.is_uppercase() {
            out.push(' ');
        }
        out.extend(c.to_uppercase());
    }
    out
}

fn sentence(line: &str) -> String {
    let lower = line.to_lowercase();
    let mut chars = lower.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().collect::<String>() + chars.as_str())
}

#[cfg(test)]
#[path = "../../tests/rules/timber__tests.rs"]
mod tests;
