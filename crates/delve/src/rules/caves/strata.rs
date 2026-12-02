//! Strata: the cave goes down.
//!
//! Layer 0 is the authored living cave (`world::Cave::generate`). Every layer
//! below it is generated here from three things and nothing else:
//!
//! - the cave's **seed**, so a cave is the same on every machine;
//! - its **depth**, which sets the band: how hard the rock is, how open the
//!   caverns are, what floods and what burns;
//! - its **site** on the surface, which sets the **province**: the country
//!   rock and the ores each band holds. A cave sunk in the Ironroot hills digs
//!   iron and coal all the way down; one in the Rift digs basalt, sulphur and
//!   ember. Like a real planet, where you dig decides what you find.
//!
//! On top of the provinces lie a few **lodes** of the critical resources
//! (mithril, adamant, starmetal, deepglass, sunstone), scattered over the world
//! from its seed. A cave whose mouth stands near one finds it below a certain
//! depth, richer the nearer it is. Finding them is the point of exploring.
//!
//! A generated layer is an ordinary `world::Cave` of the same size, so the
//! cell rules (digging, water, fire, lava, ice) and the painters work on it
//! unchanged. Its `Cell::stone` is an index into the layer's `palette`: 0 is
//! the country rock, every other entry an ore the layer holds.
use super::world::{self, Cave, Cell, World, MAP_H, MAP_W};
use crate::ink::hash;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

pub const DEEPEST: u16 = 1000;
pub const PALETTE_MAX: usize = 16;
pub const LODE_REACH: i32 = 40;
pub const WORLD_W: i32 = crate::world::map::MAP_W;
pub const WORLD_H: i32 = crate::world::map::MAP_H;
const PLATE: i32 = 36;
const RIM: i32 = 2;

pub const GOODS: [&str; 26] = [
    "limestone", "freestone", "flint", "basalt", "tufa", "voidstone", "earth", "clay", "rubble", "sand",
    "peat", "bog-iron", "iron-ore", "coal", "copper-ore", "galena", "crystal", "ember", "sulphur",
    "saltpetre", "slate-block", "mithril", "adamant", "starmetal", "deepglass", "sunstone",
];

pub const HAUL_SLOTS: usize = 32;

pub fn is_critical(id: &str) -> bool {
    matches!(id, "mithril" | "adamant" | "starmetal" | "deepglass" | "sunstone")
}

pub fn good_index(id: &str) -> Option<usize> {
    GOODS.iter().position(|g| *g == id)
}

pub fn is_ore(id: &str) -> bool {
    !matches!(id, "limestone" | "freestone" | "flint" | "basalt" | "tufa" | "voidstone" | "earth" | "rubble")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Province {
    Karst,
    Ironroot,
    CoalMeasures,
    Rift,
    SaltBasin,
    CrystalMassif,
    Granite,
}

pub const PROVINCES: [Province; 7] = [
    Province::Karst,
    Province::Ironroot,
    Province::CoalMeasures,
    Province::Rift,
    Province::SaltBasin,
    Province::CrystalMassif,
    Province::Granite,
];

impl Province {
    pub fn short(self) -> &'static str {
        match self {
            Province::Karst => "KARST",
            Province::Ironroot => "IRONROOT",
            Province::CoalMeasures => "COAL",
            Province::Rift => "RIFT",
            Province::SaltBasin => "SALT",
            Province::CrystalMassif => "CRYSTAL",
            Province::Granite => "GRANITE",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Province::Karst => "Karst",
            Province::Ironroot => "Ironroot Hills",
            Province::CoalMeasures => "Coal Measures",
            Province::Rift => "The Rift",
            Province::SaltBasin => "Salt Basin",
            Province::CrystalMassif => "Crystal Massif",
            Province::Granite => "Granite Shield",
        }
    }

    pub fn rock(self, reach: Reach) -> &'static str {
        use Reach::*;
        use Province::*;
        match (self, reach) {
            (Karst, Shallow | Upper) => "limestone",
            (Karst, _) => "freestone",
            (Ironroot, Shallow) => "earth",
            (Ironroot, Upper | Middle) => "flint",
            (Ironroot, _) => "basalt",
            (CoalMeasures, Shallow) => "clay",
            (CoalMeasures, Upper | Middle) => "flint",
            (CoalMeasures, _) => "basalt",
            (Rift, _) => "basalt",
            (SaltBasin, Shallow | Upper) => "tufa",
            (SaltBasin, _) => "limestone",
            (CrystalMassif, Shallow) => "freestone",
            (CrystalMassif, Upper | Middle) => "freestone",
            (CrystalMassif, _) => "voidstone",
            (Granite, Shallow) => "rubble",
            (Granite, _) => "freestone",
        }
    }

    pub fn column(self, reach: Reach) -> &'static [(&'static str, u16)] {
        use Reach::*;
        use Province::*;
        match (self, reach) {
            (Karst, Shallow) => &[("clay", 6), ("sand", 3), ("peat", 2)],
            (Karst, Upper) => &[("galena", 5), ("clay", 2), ("iron-ore", 2)],
            (Karst, Middle) => &[("galena", 5), ("crystal", 2), ("iron-ore", 3)],
            (Karst, Deep) => &[("crystal", 4), ("galena", 3), ("ember", 1)],
            (Karst, Abyssal) => &[("crystal", 5), ("ember", 2)],

            (Ironroot, Shallow) => &[("bog-iron", 6), ("peat", 3), ("clay", 1)],
            (Ironroot, Upper) => &[("iron-ore", 6), ("coal", 3)],
            (Ironroot, Middle) => &[("iron-ore", 6), ("coal", 4), ("copper-ore", 1)],
            (Ironroot, Deep) => &[("iron-ore", 5), ("ember", 2), ("copper-ore", 2)],
            (Ironroot, Abyssal) => &[("iron-ore", 4), ("ember", 3)],

            (CoalMeasures, Shallow) => &[("peat", 5), ("clay", 4)],
            (CoalMeasures, Upper) => &[("coal", 7), ("bog-iron", 2)],
            (CoalMeasures, Middle) => &[("coal", 6), ("sulphur", 2), ("iron-ore", 2)],
            (CoalMeasures, Deep) => &[("coal", 3), ("sulphur", 4), ("ember", 2)],
            (CoalMeasures, Abyssal) => &[("ember", 4), ("sulphur", 3)],

            (Rift, Shallow) => &[("sulphur", 4), ("rubble", 3)],
            (Rift, Upper) => &[("sulphur", 5), ("ember", 2), ("iron-ore", 2)],
            (Rift, Middle) => &[("ember", 5), ("sulphur", 3), ("copper-ore", 2)],
            (Rift, Deep) => &[("ember", 6), ("crystal", 1)],
            (Rift, Abyssal) => &[("ember", 6), ("crystal", 2)],

            (SaltBasin, Shallow) => &[("saltpetre", 5), ("sand", 4), ("clay", 2)],
            (SaltBasin, Upper) => &[("saltpetre", 6), ("sulphur", 2)],
            (SaltBasin, Middle) => &[("saltpetre", 4), ("sulphur", 4), ("galena", 1)],
            (SaltBasin, Deep) => &[("sulphur", 5), ("crystal", 2)],
            (SaltBasin, Abyssal) => &[("crystal", 4), ("sulphur", 3)],

            (CrystalMassif, Shallow) => &[("slate-block", 5), ("sand", 2)],
            (CrystalMassif, Upper) => &[("slate-block", 4), ("crystal", 3)],
            (CrystalMassif, Middle) => &[("crystal", 6), ("slate-block", 2)],
            (CrystalMassif, Deep) => &[("crystal", 6), ("galena", 1)],
            (CrystalMassif, Abyssal) => &[("crystal", 7)],

            (Granite, Shallow) => &[("sand", 4), ("clay", 2)],
            (Granite, Upper) => &[("copper-ore", 5), ("galena", 3)],
            (Granite, Middle) => &[("copper-ore", 5), ("galena", 3), ("iron-ore", 2)],
            (Granite, Deep) => &[("copper-ore", 3), ("crystal", 3), ("ember", 1)],
            (Granite, Abyssal) => &[("crystal", 4), ("copper-ore", 3)],
        }
    }

    fn hot_fluid(self) -> u8 {
        match self {
            Province::Rift => world::FLUID_LAVA,
            Province::SaltBasin => world::FLUID_ACID,
            _ => world::FLUID_WATER,
        }
    }
}

pub fn province_at(world_seed: u32, tile: (i32, i32)) -> Province {
    let (tx, ty) = tile;
    let px = tx.div_euclid(PLATE);
    let py = ty.div_euclid(PLATE);
    let mut best = (i64::MAX, Province::Karst);
    for gy in py - 1..=py + 1 {
        for gx in px - 1..=px + 1 {
            let h = hash(gx, gy, world_seed ^ 0x5eed_9e01);
            let cx = gx * PLATE + (h % PLATE as u32) as i32;
            let cy = gy * PLATE + ((h >> 8) % PLATE as u32) as i32;
            let d = i64::from(tx - cx).pow(2) + i64::from(ty - cy).pow(2);
            let kind = PROVINCES[(hash(gx, gy, world_seed ^ 0x0b0c_1a55) % PROVINCES.len() as u32) as usize];
            if d < best.0 {
                best = (d, kind);
            }
        }
    }
    best.1
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Reach {
    Shallow,
    Upper,
    Middle,
    Deep,
    Abyssal,
}

pub const REACHES: [Reach; 5] = [Reach::Shallow, Reach::Upper, Reach::Middle, Reach::Deep, Reach::Abyssal];

impl Reach {
    pub fn name(self) -> &'static str {
        match self {
            Reach::Shallow => "Shallow",
            Reach::Upper => "Upper",
            Reach::Middle => "Middle",
            Reach::Deep => "Deep",
            Reach::Abyssal => "Abyssal",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Band {
    Rootbound,
    Ironfold,
    KarstChoir,
    Brine,
    EmberMeasures,
    Verdant,
    Prism,
    Blackwater,
    Fault,
    Unwritten,
}

pub const BANDS: [Band; 10] = [
    Band::Rootbound,
    Band::Ironfold,
    Band::KarstChoir,
    Band::Brine,
    Band::EmberMeasures,
    Band::Verdant,
    Band::Prism,
    Band::Blackwater,
    Band::Fault,
    Band::Unwritten,
];

impl Band {
    pub fn name(self) -> &'static str {
        match self {
            Band::Rootbound => "The Rootbound March",
            Band::Ironfold => "The Ironfold",
            Band::KarstChoir => "The Karst Choir",
            Band::Brine => "The Brine Principalities",
            Band::EmberMeasures => "The Ember Measures",
            Band::Verdant => "The Verdant Pressure",
            Band::Prism => "The Prism Reach",
            Band::Blackwater => "Blackwater Roads",
            Band::Fault => "The Fault Kingdoms",
            Band::Unwritten => "The Unwritten Deeps",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Band::Rootbound => "ROOTBOUND",
            Band::Ironfold => "IRONFOLD",
            Band::KarstChoir => "KARST CHOIR",
            Band::Brine => "BRINE",
            Band::EmberMeasures => "EMBER",
            Band::Verdant => "VERDANT",
            Band::Prism => "PRISM",
            Band::Blackwater => "BLACKWATER",
            Band::Fault => "FAULT",
            Band::Unwritten => "UNWRITTEN",
        }
    }

    fn index(self) -> usize {
        BANDS.iter().position(|b| *b == self).unwrap_or(0)
    }

    pub fn top(self) -> u16 {
        self.index() as u16 * 10 + 1
    }

    pub fn tier(self) -> u8 {
        match self {
            Band::Rootbound => 1,
            Band::Ironfold | Band::KarstChoir => 2,
            Band::Brine | Band::EmberMeasures => 3,
            Band::Verdant | Band::Prism => 4,
            _ => 5,
        }
    }

    pub fn reach(self) -> Reach {
        match self {
            Band::Rootbound => Reach::Shallow,
            Band::Ironfold | Band::KarstChoir => Reach::Upper,
            Band::Brine | Band::EmberMeasures => Reach::Middle,
            Band::Verdant | Band::Prism => Reach::Deep,
            _ => Reach::Abyssal,
        }
    }

    fn open_pct(self) -> u32 {
        match self {
            Band::Rootbound => 36,
            Band::Ironfold => 34,
            Band::KarstChoir => 40,
            Band::Brine => 37,
            Band::EmberMeasures => 33,
            Band::Verdant => 38,
            Band::Prism => 35,
            Band::Blackwater => 41,
            Band::Fault => 32,
            Band::Unwritten => 40,
        }
    }

    fn bodies(self) -> usize {
        6 + self.index().min(6)
    }

    fn pools(self) -> (u32, bool) {
        match self {
            Band::Rootbound => (3, false),
            Band::Ironfold => (3, false),
            Band::KarstChoir => (6, false),
            Band::Brine => (9, false),
            Band::EmberMeasures => (4, true),
            Band::Verdant => (5, false),
            Band::Prism => (3, true),
            Band::Blackwater => (10, false),
            Band::Fault => (5, true),
            Band::Unwritten => (5, true),
        }
    }

    pub fn rate(self) -> u32 {
        2 + self.tier() as u32
    }

    pub fn hazards(self) -> &'static [Hazard] {
        match self {
            Band::Rootbound => &[Hazard::Seep],
            Band::Ironfold => &[Hazard::Firedamp],
            Band::KarstChoir => &[Hazard::Collapse],
            Band::Brine => &[Hazard::Flood],
            Band::EmberMeasures => &[Hazard::Firedamp, Hazard::Heat],
            Band::Verdant => &[Hazard::Seep, Hazard::Collapse],
            Band::Prism => &[Hazard::Dark],
            Band::Blackwater => &[Hazard::Flood, Hazard::Dark],
            Band::Fault => &[Hazard::Collapse, Hazard::Heat],
            Band::Unwritten => &[Hazard::Heat, Hazard::Dark],
        }
    }
}

pub fn century(depth: u16) -> u16 {
    depth.max(1).saturating_sub(1) / 100
}

pub fn hazards_of(depth: u16) -> Vec<Hazard> {
    let mut out: Vec<Hazard> = band_of(depth).hazards().to_vec();
    let extra = [Hazard::Firedamp, Hazard::Flood, Hazard::Collapse, Hazard::Heat, Hazard::Dark];
    let c = usize::from(century(depth));
    for k in 0..c.min(extra.len()) {
        let h = extra[(c + k) % extra.len()];
        if !out.contains(&h) {
            out.push(h);
        }
    }
    out
}

pub fn band_of(depth: u16) -> Band {
    let d = depth.max(1) - 1;
    if d < 100 {
        BANDS[usize::from(d / 10)]
    } else {
        BANDS[1 + usize::from((d - 100) / 10) % 9]
    }
}

pub fn tier_of(depth: u16) -> u8 {
    if depth > 100 { 5 } else { band_of(depth).tier() }
}

pub fn reach_of(depth: u16) -> Reach {
    if depth > 100 { Reach::Abyssal } else { band_of(depth).reach() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Hazard {
    Seep,
    Flood,
    Firedamp,
    Heat,
    Collapse,
    Dark,
}

impl Hazard {
    pub fn name(self) -> &'static str {
        match self {
            Hazard::Seep => "seeping water",
            Hazard::Flood => "the water table",
            Hazard::Firedamp => "firedamp",
            Hazard::Heat => "hot rock",
            Hazard::Collapse => "a heavy roof",
            Hazard::Dark => "the deep dark",
        }
    }

    pub fn answer(self) -> &'static str {
        match self {
            Hazard::Seep => "nothing: it only pools",
            Hazard::Flood => "a pump at the mine head",
            Hazard::Firedamp => "a safety lamp",
            Hazard::Heat => "an ember ward",
            Hazard::Collapse => "timber props",
            Hazard::Dark => "a sunstone lantern",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Critical {
    Mithril,
    Adamant,
    Starmetal,
    Deepglass,
    Sunstone,
}

pub const CRITICALS: [Critical; 5] =
    [Critical::Mithril, Critical::Adamant, Critical::Starmetal, Critical::Deepglass, Critical::Sunstone];

impl Critical {
    pub fn id(self) -> &'static str {
        match self {
            Critical::Mithril => "mithril",
            Critical::Adamant => "adamant",
            Critical::Starmetal => "starmetal",
            Critical::Deepglass => "deepglass",
            Critical::Sunstone => "sunstone",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Critical::Mithril => "Mithril",
            Critical::Adamant => "Adamant",
            Critical::Starmetal => "Starmetal",
            Critical::Deepglass => "Deepglass",
            Critical::Sunstone => "Sunstone",
        }
    }

    pub fn from_depth(self) -> u16 {
        match self {
            Critical::Starmetal => 6,
            Critical::Sunstone => 14,
            Critical::Mithril => 25,
            Critical::Deepglass => 45,
            Critical::Adamant => 75,
        }
    }

    fn lodes(self) -> usize {
        match self {
            Critical::Starmetal => 3,
            Critical::Sunstone => 3,
            Critical::Mithril => 2,
            Critical::Deepglass => 2,
            Critical::Adamant => 2,
        }
    }

    pub fn from_id(id: &str) -> Option<Critical> {
        CRITICALS.into_iter().find(|c| c.id() == id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lode {
    pub what: Critical,
    pub tile: (i32, i32),
}

pub fn lodes(world_seed: u32) -> Vec<Lode> {
    let mut out = Vec::new();
    for (k, what) in CRITICALS.into_iter().enumerate() {
        for n in 0..what.lodes() {
            let h = hash(k as i32 * 31 + n as i32, 0x10de, world_seed);
            let h2 = hash(n as i32, k as i32 * 17 + 3, world_seed ^ 0x10de_10de);
            let x = 8 + (h % (WORLD_W - 16) as u32) as i32;
            let y = 8 + (h2 % (WORLD_H - 16) as u32) as i32;
            out.push(Lode { what, tile: (x, y) });
        }
    }
    out
}

pub fn lode_richness(lode: &Lode, tile: (i32, i32)) -> u8 {
    let dx = (lode.tile.0 - tile.0).abs();
    let dy = (lode.tile.1 - tile.1).abs();
    let d = dx.max(dy);
    if d > LODE_REACH {
        0
    } else if d > LODE_REACH * 2 / 3 {
        1
    } else if d > LODE_REACH / 3 {
        2
    } else {
        3
    }
}

pub fn sense(world_seed: u32, tile: (i32, i32)) -> Vec<(Critical, i32, u8)> {
    let mut out: Vec<(Critical, i32, u8)> = lodes(world_seed)
        .iter()
        .filter_map(|l| {
            let d = (l.tile.0 - tile.0).abs().max((l.tile.1 - tile.1).abs());
            (d <= LODE_REACH * 2).then(|| (l.what, d, lode_richness(l, tile)))
        })
        .collect();
    out.sort_by_key(|(c, d, _)| (*d, *c));
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Site {
    pub seed: u32,
    pub world_seed: u32,
    pub tile: (i32, i32),
}

impl Site {
    pub fn province(&self) -> Province {
        province_at(self.world_seed, self.tile)
    }

    pub fn criticals(&self) -> Vec<(Critical, u8)> {
        let mut best: Vec<(Critical, u8)> = Vec::new();
        for l in lodes(self.world_seed) {
            let r = lode_richness(&l, self.tile);
            if r == 0 {
                continue;
            }
            match best.iter_mut().find(|(c, _)| *c == l.what) {
                Some(slot) => slot.1 = slot.1.max(r),
                None => best.push((l.what, r)),
            }
        }
        best.sort();
        best
    }

    fn layer_seed(&self, depth: u16) -> u32 {
        hash(i32::from(depth), self.seed as i32, self.world_seed ^ 0x57a7_a000)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deposit {
    pub index: u8,
    pub ore: u8,
    pub cells: Vec<(i32, i32)>,
    pub head: (i32, i32),
    pub richness: u8,
}

pub struct Stratum {
    pub depth: u16,
    pub band: Band,
    pub reach: Reach,
    pub tier: u8,
    pub province: Province,
    pub cave: Cave,
    pub palette: Vec<&'static str>,
    pub deposits: Vec<Deposit>,
    pub arrival: (i32, i32),
    pub downcast: (i32, i32),
    at: Vec<Option<u8>>,
}

impl Stratum {
    pub fn deposit_at(&self, x: i32, y: i32) -> Option<&Deposit> {
        let i = idx(x, y)?;
        let d = self.at[i]?;
        self.deposits.get(usize::from(d))
    }

    pub fn yield_at(&self, x: i32, y: i32) -> Option<&'static str> {
        let cell = self.cave.at(x, y)?;
        if !cell.wall() {
            return None;
        }
        self.palette.get(usize::from(cell.stone)).copied()
    }

    pub fn tier_at(&self, x: i32, y: i32) -> u8 {
        let base = self.tier;
        match self.deposit_at(x, y) {
            Some(d) if Critical::from_id(self.palette[usize::from(d.ore)]).is_some() => (base + 1).min(6),
            _ => base,
        }
    }

    pub fn open_cells(&self) -> usize {
        self.cave.world.cells.iter().filter(|c| c.open()).count()
    }
}

fn idx(x: i32, y: i32) -> Option<usize> {
    (x >= 0 && y >= 0 && x < MAP_W && y < MAP_H).then(|| (y * MAP_W + x) as usize)
}

type Kept = Vec<((Site, u16), Arc<Stratum>)>;
static KEPT: Mutex<Kept> = Mutex::new(Vec::new());

/// The stratum for a layer already made and still kept, without making it:
/// for a drawing that may show a layer's halls only where making them costs
/// nothing (a layer nobody has reached is never made for a picture).
pub fn kept(site: &Site, depth: u16) -> Option<Arc<Stratum>> {
    let depth = depth.clamp(1, DEEPEST);
    let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    kept.iter().find(|(k, _)| *k == (*site, depth)).map(|(_, s)| s.clone())
}

pub fn stratum(site: &Site, depth: u16) -> Arc<Stratum> {
    let depth = depth.clamp(1, DEEPEST);
    let key = (*site, depth);
    if let Some(s) = kept(site, depth) {
        return s;
    }
    let made = Arc::new(generate(site, depth));
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if kept.len() >= 12 {
        kept.remove(0);
    }
    kept.push((key, made.clone()));
    made
}

pub fn generate(site: &Site, depth: u16) -> Stratum {
    let depth = depth.clamp(1, DEEPEST);
    let band = band_of(depth);
    let reach = reach_of(depth);
    let tier = tier_of(depth);
    let province = site.province();
    let seed = site.layer_seed(depth);
    let w = MAP_W;
    let h = MAP_H;

    let want = band.open_pct() as f32 / 100.0;
    let (mut lo, mut hi) = (250u32, 600u32);
    let mut open = settle(seed, (lo + hi) / 2);
    for _ in 0..7 {
        let mid = (lo + hi) / 2;
        open = settle(seed, mid);
        let got = open.iter().filter(|o| **o).count() as f32 / open.len() as f32;
        if (got - want).abs() < 0.02 {
            break;
        }
        if got < want {
            lo = mid;
        } else {
            hi = mid;
        }
    }

    let arrival = (
        w / 6 + (hash(1, 2, seed) % 12) as i32,
        h / 2 + (hash(3, 4, seed) % 16) as i32 - 8,
    );
    let downcast = (
        w - w / 6 - (hash(5, 6, seed) % 12) as i32,
        h / 2 + (hash(7, 8, seed) % 24) as i32 - 12,
    );
    chamber(&mut open, arrival, 3, 2);
    chamber(&mut open, downcast, 2, 2);

    join_caverns(&mut open, arrival, downcast, seed);

    let rock_stone = 0u8;
    let mut cells = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let mut cell = Cell {
                flags: 0,
                fire: 0,
                fluid: world::FLUID_NONE,
                amount: 0,
                integrity: 255,
                steam: 0,
                height: y as u8,
                stone: rock_stone,
                melt: 0,
                swings: 0,
            };
            if !open[i] {
                cell.flags |= world::FL_WALL;
                if x < RIM || y < RIM || x >= w - RIM || y >= h - RIM {
                    cell.flags |= world::FL_HARD;
                } else {
                    cell.flags |= world::FL_LOOSE;
                    cell.swings = swings_for(tier);
                }
            } else {
                match (province, reach) {
                    (Province::Karst | Province::CoalMeasures, Reach::Shallow | Reach::Upper)
                        if hash(x / 3, y / 3, seed ^ 0xf0f0) % 9 == 0 =>
                    {
                        cell.flags |= world::FL_FUNGUS
                    }
                    (Province::CrystalMassif, _) | (_, Reach::Abyssal) => cell.flags |= world::FL_SMOOTH,
                    (_, Reach::Upper | Reach::Middle) if hash(x, y, seed ^ 0x3055) % 6 == 0 => {
                        cell.flags |= world::FL_MOSS
                    }
                    _ => {}
                }
            }
            cells.push(cell);
        }
    }
    let mut world = World { w, h, cells, awake: vec![false; (w * h) as usize], steps: 0 };

    for y in 0..h {
        for x in 0..w {
            world.cells[(y * w + x) as usize].height = lie(x, y, seed);
        }
    }
    let (lakes, hot) = band.pools();
    let fluid = if hot { province.hot_fluid() } else { world::FLUID_WATER };
    let mut filled = 0;
    for k in 0..lakes as i32 * 6 {
        if filled >= lakes {
            break;
        }
        let x = RIM + 1 + (hash(k, 41, seed ^ 0x1a4e) % (w - 2 * RIM - 2) as u32) as i32;
        let y = RIM + 1 + (hash(41, k, seed ^ 0x4e1a) % (h - 2 * RIM - 2) as u32) as i32;
        let Some(bottom) = basin_floor(&world, (x, y)) else { continue };
        if near(arrival, bottom, 7) || near(downcast, bottom, 6) {
            continue;
        }
        let rise = 2 + (hash(k, 5, seed) % 5) as u8;
        let cells = basin(&world, bottom, rise, 48);
        if cells.len() < 4 || cells.iter().any(|&c| near(arrival, c, 5) || near(downcast, c, 4)) {
            continue;
        }
        let level = cells.iter().map(|&(cx, cy)| world.cells[(cy * w + cx) as usize].height).max().unwrap_or(0);
        for (cx, cy) in cells {
            let i = (cy * w + cx) as usize;
            let c = &mut world.cells[i];
            c.height = level;
            c.fluid = fluid;
            c.amount = if fluid == world::FLUID_LAVA { 5 } else { 4 };
            c.flags &= !(world::FL_FUNGUS | world::FL_MOSS);
            world.awake[i] = true;
        }
        filled += 1;
    }

    let mut palette: Vec<&'static str> = vec![province.rock(reach)];
    let mut deposits: Vec<Deposit> = Vec::new();
    let mut at = vec![None; (w * h) as usize];
    let column = province.column(reach);
    let total: u32 = column.iter().map(|(_, n)| u32::from(*n)).sum();
    let mut wanted: Vec<(&'static str, u8)> = Vec::new();
    let deep = century(depth);
    for b in 0..band.bodies() + usize::from(deep.min(4)) {
        let mut pick = hash(b as i32, i32::from(depth), seed ^ 0x0e0e) % total.max(1);
        let mut ore = column[0].0;
        for (id, n) in column {
            if pick < u32::from(*n) {
                ore = id;
                break;
            }
            pick -= u32::from(*n);
        }
        let richness = (1 + (hash(b as i32, 7, seed) % 3) as u8 + deep.min(2) as u8).min(3);
        wanted.push((ore, richness));
    }
    for (what, rich) in site.criticals() {
        if depth >= what.from_depth() {
            wanted.insert(0, (what.id(), rich));
            if rich == 3 && hash(i32::from(depth), 99, seed) % 3 != 0 {
                wanted.insert(1, (what.id(), rich));
            }
        }
    }
    let mut taken = vec![false; (w * h) as usize];
    for (n, (ore, richness)) in wanted.into_iter().enumerate() {
        if deposits.len() >= 255 {
            break;
        }
        let Some(start) = body_seed(&world, &taken, &deposits, arrival, downcast, seed, n as i32) else {
            continue;
        };
        let size = 10 + usize::from(richness) * 4 + (hash(n as i32, 5, seed) % 5) as usize;
        let body = grow_body(&world, &taken, start, size, seed ^ n as u32);
        if body.len() < 6 {
            continue;
        }
        let pi = match palette.iter().position(|p| *p == ore) {
            Some(i) => i,
            None if palette.len() < PALETTE_MAX => {
                palette.push(ore);
                palette.len() - 1
            }
            None => continue,
        };
        let index = deposits.len() as u8;
        for &(x, y) in &body {
            let i = (y * w + x) as usize;
            taken[i] = true;
            at[i] = Some(index);
            world.cells[i].stone = pi as u8;
        }
        deposits.push(Deposit { index, ore: pi as u8, head: start, cells: body, richness });
    }

    Stratum {
        depth,
        band,
        reach,
        tier,
        province,
        cave: Cave { seed, world },
        palette,
        deposits,
        arrival,
        downcast,
        at,
    }
}

fn lie(x: i32, y: i32, seed: u32) -> u8 {
    const S: i32 = 16;
    let (gx, gy) = (x.div_euclid(S), y.div_euclid(S));
    let fx = (x.rem_euclid(S)) as f32 / S as f32;
    let fy = (y.rem_euclid(S)) as f32 / S as f32;
    let at = |a: i32, b: i32| (hash(a, b, seed ^ 0x11e5) % 1000) as f32 / 1000.0;
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);
    let top = at(gx, gy) + (at(gx + 1, gy) - at(gx, gy)) * sx;
    let bot = at(gx, gy + 1) + (at(gx + 1, gy + 1) - at(gx, gy + 1)) * sx;
    ((top + (bot - top) * sy) * 250.0) as u8
}

fn basin_floor(world: &World, from: (i32, i32)) -> Option<(i32, i32)> {
    let mut at = from;
    if !world.cells[idx(at.0, at.1)?].open() {
        return None;
    }
    for _ in 0..400 {
        let i = idx(at.0, at.1)?;
        match world::downhill(&world.cells, world.w, world.h, at.0, at.1) {
            Some(j) if j != i => at = ((j as i32) % world.w, (j as i32) / world.w),
            _ => return Some(at),
        }
    }
    None
}

fn basin(world: &World, floor: (i32, i32), rise: u8, most: usize) -> Vec<(i32, i32)> {
    let Some(i0) = idx(floor.0, floor.1) else { return Vec::new() };
    let level = world.cells[i0].height.saturating_add(rise);
    let mut out = vec![floor];
    let mut seen = vec![i0];
    let mut q = VecDeque::from([floor]);
    while let Some((x, y)) = q.pop_front() {
        for (nx, ny) in world::neighbors(x, y) {
            let Some(j) = idx(nx, ny) else { return Vec::new() };
            if seen.contains(&j) {
                continue;
            }
            seen.push(j);
            let c = world.cells[j];
            if !c.open() || c.height > level {
                continue;
            }
            if nx <= RIM || ny <= RIM || nx >= MAP_W - RIM - 1 || ny >= MAP_H - RIM - 1 {
                return Vec::new();
            }
            out.push((nx, ny));
            if out.len() > most {
                return Vec::new();
            }
            q.push_back((nx, ny));
        }
    }
    out
}

pub fn swings_for(tier: u8) -> u8 {
    match tier {
        0 | 1 => 2,
        2 | 3 => 3,
        _ => 4,
    }
}

fn settle(seed: u32, per_mille: u32) -> Vec<bool> {
    let w = MAP_W;
    let h = MAP_H;
    let mut open = vec![false; (w * h) as usize];
    for y in RIM..h - RIM {
        for x in RIM..w - RIM {
            open[(y * w + x) as usize] = hash(x, y, seed) % 1000 < per_mille;
        }
    }
    for pass in 0..6 {
        let mut next = open.clone();
        for y in RIM..h - RIM {
            for x in RIM..w - RIM {
                let mut rock = 0;
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        if (dx, dy) != (0, 0) && !open[((y + dy) * w + x + dx) as usize] {
                            rock += 1;
                        }
                    }
                }
                let i = (y * w + x) as usize;
                let far_rock = if pass < 2 { rock_within(&open, x, y, 2) } else { 99 };
                next[i] = rock < 5 && far_rock > 2;
            }
        }
        open = next;
    }
    for _ in 0..2 {
        let mut next = open.clone();
        for y in RIM..h - RIM {
            for x in RIM..w - RIM {
                let i = (y * w + x) as usize;
                if open[i] {
                    continue;
                }
                let sides = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .iter()
                    .filter(|(dx, dy)| open[((y + dy) * w + x + dx) as usize])
                    .count();
                if sides >= 3 {
                    next[i] = true;
                }
            }
        }
        open = next;
    }
    open
}

fn rock_within(open: &[bool], x: i32, y: i32, r: i32) -> u32 {
    let mut n = 0;
    for dy in -r..=r {
        for dx in -r..=r {
            match idx(x + dx, y + dy) {
                Some(i) if open[i] => {}
                _ => n += 1,
            }
        }
    }
    n
}

fn near(a: (i32, i32), b: (i32, i32), r: i32) -> bool {
    (a.0 - b.0).abs() <= r && (a.1 - b.1).abs() <= r
}

fn chamber(open: &mut [bool], at: (i32, i32), rx: i32, ry: i32) {
    for y in at.1 - ry..=at.1 + ry {
        for x in at.0 - rx..=at.0 + rx {
            if x >= RIM && y >= RIM && x < MAP_W - RIM && y < MAP_H - RIM {
                open[(y * MAP_W + x) as usize] = true;
            }
        }
    }
}

fn join_caverns(open: &mut [bool], arrival: (i32, i32), downcast: (i32, i32), seed: u32) {
    const KEEP: usize = 30;
    let w = MAP_W;
    let h = MAP_H;
    let n = (w * h) as usize;
    let mut label = vec![u32::MAX; n];
    let mut sizes: Vec<usize> = Vec::new();
    let mut cells_of: Vec<Vec<(i32, i32)>> = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if !open[i] || label[i] != u32::MAX {
                continue;
            }
            let id = sizes.len() as u32;
            let mut q = VecDeque::from([(x, y)]);
            label[i] = id;
            let mut members = Vec::new();
            while let Some((cx, cy)) = q.pop_front() {
                members.push((cx, cy));
                for (nx, ny) in world::neighbors(cx, cy) {
                    if let Some(j) = idx(nx, ny) {
                        if open[j] && label[j] == u32::MAX {
                            label[j] = id;
                            q.push_back((nx, ny));
                        }
                    }
                }
            }
            sizes.push(members.len());
            cells_of.push(members);
        }
    }
    let Some(home) = idx(arrival.0, arrival.1).map(|i| label[i]) else { return };
    let mut joined: Vec<(i32, i32)> = cells_of[home as usize].clone();
    let far = idx(downcast.0, downcast.1).map(|i| label[i]).unwrap_or(home);
    let mut rest: Vec<usize> =
        (0..sizes.len()).filter(|&k| k as u32 != home && (sizes[k] >= KEEP || k as u32 == far)).collect();
    while !rest.is_empty() {
        let mut best = (i64::MAX, 0usize, (0, 0), (0, 0));
        for (r, &k) in rest.iter().enumerate() {
            let step = (cells_of[k].len() / 24).max(1);
            for &a in cells_of[k].iter().step_by(step) {
                let jstep = (joined.len() / 48).max(1);
                for &b in joined.iter().step_by(jstep) {
                    let d = i64::from(a.0 - b.0).pow(2) + i64::from(a.1 - b.1).pow(2);
                    if d < best.0 {
                        best = (d, r, a, b);
                    }
                }
            }
        }
        let (_, r, a, b) = best;
        let k = rest.swap_remove(r);
        tunnel(open, a, b, seed ^ k as u32);
        joined.extend_from_slice(&cells_of[k]);
    }
    let mut seen = vec![false; n];
    let mut q = VecDeque::new();
    if let Some(i) = idx(arrival.0, arrival.1) {
        seen[i] = true;
        q.push_back(arrival);
    }
    while let Some((x, y)) = q.pop_front() {
        for (nx, ny) in world::neighbors(x, y) {
            if let Some(j) = idx(nx, ny) {
                if open[j] && !seen[j] {
                    seen[j] = true;
                    q.push_back((nx, ny));
                }
            }
        }
    }
    for i in 0..n {
        if open[i] && !seen[i] {
            open[i] = false;
        }
    }
}

fn tunnel(open: &mut [bool], a: (i32, i32), b: (i32, i32), seed: u32) {
    let (mut x, mut y) = a;
    let mut guard = 0;
    while (x, y) != b && guard < 2000 {
        guard += 1;
        for (ox, oy) in [(0, 0), (1, 0), (0, 1)] {
            let (cx, cy) = (x + ox, y + oy);
            if cx >= RIM && cy >= RIM && cx < MAP_W - RIM && cy < MAP_H - RIM {
                open[(cy * MAP_W + cx) as usize] = true;
            }
        }
        let wander = hash(x, y, seed) % 5 == 0;
        let horizontal = (b.0 - x).abs() > (b.1 - y).abs();
        if horizontal != wander && x != b.0 || y == b.1 {
            x += (b.0 - x).signum();
        } else {
            y += (b.1 - y).signum();
        }
    }
}

fn body_seed(
    world: &World,
    taken: &[bool],
    deposits: &[Deposit],
    arrival: (i32, i32),
    downcast: (i32, i32),
    seed: u32,
    n: i32,
) -> Option<(i32, i32)> {
    let w = world.w;
    let h = world.h;
    let mut best: Option<(u32, (i32, i32))> = None;
    for k in 0..400 {
        let x = RIM + 2 + (hash(k, n, seed ^ 0xb0d1) % (w - 2 * RIM - 4) as u32) as i32;
        let y = RIM + 2 + (hash(n, k, seed ^ 0xd1b0) % (h - 2 * RIM - 4) as u32) as i32;
        let i = (y * w + x) as usize;
        let c = world.cells[i];
        if !c.wall() || c.hard() || taken[i] {
            continue;
        }
        if near(arrival, (x, y), 7) || near(downcast, (x, y), 6) {
            continue;
        }
        if !world::neighbors(x, y).any(|(nx, ny)| idx(nx, ny).is_some_and(|j| world.cells[j].open())) {
            continue;
        }
        if deposits.iter().any(|d| near(d.head, (x, y), 10)) {
            continue;
        }
        let score = hash(x, y, seed ^ 0x5c0e);
        if best.is_none_or(|(s, _)| score < s) {
            best = Some((score, (x, y)));
        }
        if k > 60 && best.is_some() {
            break;
        }
    }
    best.map(|(_, at)| at)
}

fn grow_body(world: &World, taken: &[bool], start: (i32, i32), size: usize, seed: u32) -> Vec<(i32, i32)> {
    let mut out = vec![start];
    let mut seen = vec![start];
    let mut frontier = VecDeque::from([start]);
    while let Some((x, y)) = frontier.pop_front() {
        if out.len() >= size {
            break;
        }
        let mut next: Vec<(i32, i32)> = world::neighbors(x, y).collect();
        next.sort_by_key(|&(nx, ny)| hash(nx, ny, seed));
        for (nx, ny) in next {
            if out.len() >= size || seen.contains(&(nx, ny)) {
                continue;
            }
            seen.push((nx, ny));
            let Some(i) = idx(nx, ny) else { continue };
            let c = world.cells[i];
            if !c.wall() || c.hard() || taken[i] {
                continue;
            }
            if (nx - start.0).abs() > 5 || (ny - start.1).abs() > 4 {
                continue;
            }
            out.push((nx, ny));
            frontier.push_back((nx, ny));
        }
    }
    out
}

#[cfg(test)]
#[path = "../../../tests/rules/caves_strata__tests.rs"]
mod tests;
