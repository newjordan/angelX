//! The hillside's year and its weather: what season it is, what the sky is
//! doing and how the wind blows, as pure functions of the run's clock and
//! seed (`Run::tick`, `Run::seed`, both sent). Every seat works the same sky
//! out for itself from what it already has, so nothing of it is saved or
//! sent and no seat can see a different sky from the host's. Nothing here
//! draws (`render::overworld::ambient` does).
//!
//! The year is an hour of play: four seasons of fifteen minutes, each turning
//! into the next over its last three, so a night with friends sees the land
//! go round more than once. The weather comes in spells of four minutes, each
//! drawn from its season's own odds by the run's seed and eased into from the
//! last over half a minute; a run's first two spells are fair, so a new
//! knight's first walk is under a clear sky. Rain wets the ground and its
//! puddles dry after it; snow lies, and melts.

use crate::ink::hash;

const HZ: u64 = crate::rules::HZ as u64;
pub const SEASON: u64 = 15 * 60 * HZ;
pub const YEAR: u64 = 4 * SEASON;
pub const TURNING: u64 = 3 * 60 * HZ;
pub const SPELL: u64 = 4 * 60 * HZ;
pub const EASE: u64 = 30 * HZ;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Season {
    Spring,
    Summer,
    Autumn,
    Winter,
}

impl Season {
    pub const ALL: [Season; 4] = [Season::Spring, Season::Summer, Season::Autumn, Season::Winter];

    pub fn next(self) -> Season {
        Season::ALL[(self as usize + 1) % 4]
    }

    pub fn name(self) -> &'static str {
        match self {
            Season::Spring => "SPRING",
            Season::Summer => "SUMMER",
            Season::Autumn => "AUTUMN",
            Season::Winter => "WINTER",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Year {
    pub season: Season,
    pub through: f32,
    pub turn: f32,
}

impl Year {
    pub fn look(&self, at: f32) -> Season {
        if at < self.turn { self.season.next() } else { self.season }
    }
}

pub fn season_at(tick: u64) -> Season {
    Season::ALL[((tick % YEAR) / SEASON) as usize]
}

pub fn until_next(tick: u64) -> u64 {
    SEASON - tick % SEASON
}

pub fn year(tick: u64) -> Year {
    let t = tick % YEAR;
    let into = t % SEASON;
    Year {
        season: Season::ALL[(t / SEASON) as usize],
        through: into as f32 / SEASON as f32,
        turn: into.saturating_sub(SEASON - TURNING) as f32 / TURNING as f32,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weather {
    Clear,
    Fair,
    Overcast,
    Mist,
    Drizzle,
    Rain,
    Storm,
    Snow,
}

impl Weather {
    pub const ALL: [Weather; 8] = [Weather::Clear, Weather::Fair, Weather::Overcast, Weather::Mist, Weather::Drizzle, Weather::Rain, Weather::Storm, Weather::Snow];

    pub fn name(self) -> &'static str {
        match self {
            Weather::Clear => "CLEAR",
            Weather::Fair => "FAIR",
            Weather::Overcast => "OVERCAST",
            Weather::Mist => "MIST",
            Weather::Drizzle => "DRIZZLE",
            Weather::Rain => "RAIN",
            Weather::Storm => "STORM",
            Weather::Snow => "SNOW",
        }
    }

    pub fn wets(self) -> bool {
        matches!(self, Weather::Drizzle | Weather::Rain | Weather::Storm)
    }

    fn air(self) -> Sky {
        let s = |cloud, grey, rain, snow, mist, wind| Sky { weather: self, cloud, grey, rain, snow, mist, wind, ..Sky::default() };
        match self {
            Weather::Clear => s(0.0, 0.0, 0.0, 0.0, 0.0, 0.25),
            Weather::Fair => s(0.42, 0.0, 0.0, 0.0, 0.0, 0.4),
            Weather::Overcast => s(0.0, 0.5, 0.0, 0.0, 0.0, 0.35),
            Weather::Mist => s(0.0, 0.25, 0.0, 0.0, 0.85, 0.05),
            Weather::Drizzle => s(0.0, 0.5, 0.3, 0.0, 0.1, 0.3),
            Weather::Rain => s(0.0, 0.75, 0.7, 0.0, 0.0, 0.55),
            Weather::Storm => s(0.5, 1.0, 1.0, 0.0, 0.0, 1.0),
            Weather::Snow => s(0.0, 0.4, 0.55, 1.0, 0.15, 0.3),
        }
    }

    pub fn falls(self) -> bool {
        matches!(self, Weather::Drizzle | Weather::Rain | Weather::Storm | Weather::Snow)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sky {
    pub weather: Weather,
    pub cloud: f32,
    pub grey: f32,
    pub rain: f32,
    pub snow: f32,
    pub mist: f32,
    pub wind: f32,
    pub dir: f32,
    pub wet: f32,
    pub lying: f32,
}

impl Default for Sky {
    fn default() -> Sky {
        Sky { weather: Weather::Clear, cloud: 0.0, grey: 0.0, rain: 0.0, snow: 0.0, mist: 0.0, wind: 0.0, dir: 0.0, wet: 0.0, lying: 0.0 }
    }
}

fn salt(seed: u64) -> i32 {
    (seed ^ (seed >> 32)) as i32
}

pub fn spell(k: u64, seed: u64) -> Weather {
    match k {
        0 => return Weather::Clear,
        1 => return Weather::Fair,
        _ => {}
    }
    let season = year(k * SPELL + SPELL / 2).season;
    use Weather::*;
    let odds: [u32; 8] = match season {
        Season::Spring => [24, 28, 10, 12, 14, 12, 0, 0],
        Season::Summer => [38, 30, 6, 2, 6, 10, 8, 0],
        Season::Autumn => [14, 24, 18, 16, 10, 14, 4, 0],
        Season::Winter => [22, 18, 18, 12, 0, 0, 0, 30],
    };
    let mut roll = hash(k as i32, salt(seed), 0x5ce1) % 100;
    for (w, &n) in [Clear, Fair, Overcast, Mist, Drizzle, Rain, Storm, Snow].iter().zip(&odds) {
        if roll < n {
            return *w;
        }
        roll -= n;
    }
    Clear
}

fn heading(k: u64, seed: u64) -> f32 {
    let h = hash(k as i32, salt(seed), 0x3e57);
    let off = ((h >> 8) % 1000) as f32 / 1000.0 - 0.5;
    if h % 10 < 7 { off * 1.1 } else { std::f32::consts::PI + off * 1.1 }
}

pub fn spell_at(tick: u64, seed: u64) -> Weather {
    let (k, into) = (tick / SPELL, tick % SPELL);
    if k > 0 && into * 2 < EASE { spell(k - 1, seed) } else { spell(k, seed) }
}

pub fn sky(tick: u64, seed: u64) -> Sky {
    let k = tick / SPELL;
    let into = tick % SPELL;
    let now = spell(k, seed).air();
    let before = if k == 0 { now } else { spell(k - 1, seed).air() };
    let t = (into as f32 / EASE as f32).min(1.0);
    let t = t * t * (3.0 - 2.0 * t);
    let mix = |a: f32, b: f32| a + (b - a) * t;
    let (d0, d1) = (if k == 0 { heading(0, seed) } else { heading(k - 1, seed) }, heading(k, seed));
    let turn = (d1 - d0 + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    let mut sky = Sky {
        weather: spell_at(tick, seed),
        cloud: mix(before.cloud, now.cloud),
        grey: mix(before.grey, now.grey),
        rain: mix(before.rain, now.rain),
        snow: mix(before.snow, now.snow),
        mist: mix(before.mist, now.mist),
        wind: mix(before.wind, now.wind),
        dir: d0 + turn * t,
        wet: 0.0,
        lying: 0.0,
    };
    sky.wet = lying_water(tick, seed);
    sky.lying = lying_snow(tick, seed);
    if !sky.weather.falls() {
        sky.mist = sky.mist.max(sky.wet * 0.45);
    }
    sky
}

fn lies(tick: u64, brings: &dyn Fn(u64) -> f32, fill: f32, dry: &dyn Fn(u64) -> f32) -> f32 {
    let k = tick / SPELL;
    let first = k.saturating_sub(3);
    let mut level = 0.0f32;
    for s in first..=k {
        let span = if s == k { tick % SPELL } else { SPELL } as f32;
        let to = brings(s);
        let tau = if to > level { fill } else { dry(s * SPELL) };
        level = to + (level - to) * (-span / tau).exp();
    }
    level.clamp(0.0, 1.0)
}

fn lying_water(tick: u64, seed: u64) -> f32 {
    let rain = |s: u64| {
        let w = spell(s, seed);
        if w == Weather::Snow { 0.0 } else { w.air().rain }
    };
    lies(tick, &rain, 60.0 * HZ as f32, &|_| 120.0 * HZ as f32)
}

fn lying_snow(tick: u64, seed: u64) -> f32 {
    let snow = |s: u64| if spell(s, seed) == Weather::Snow { 1.0 } else { 0.0 };
    let melt = |at: u64| if year(at).season == Season::Winter { 240.0 * HZ as f32 } else { 70.0 * HZ as f32 };
    lies(tick, &snow, 120.0 * HZ as f32, &melt)
}

fn wrapped_noise(x: f64, y: f32, period: i64, salt: u32) -> f32 {
    let x0 = x.floor();
    let fx = (x - x0) as f32;
    let ix = (x0 as i64).rem_euclid(period) as i32;
    let ix1 = ((x0 as i64 + 1).rem_euclid(period)) as i32;
    let y0 = y.floor();
    let fy = y - y0;
    let iy = y0 as i32;
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let g = |a: i32, b: i32| (hash(a, b, salt) & 0xffff) as f32 / 65535.0;
    let top = g(ix, iy) + (g(ix1, iy) - g(ix, iy)) * sx;
    let bot = g(ix, iy + 1) + (g(ix1, iy + 1) - g(ix, iy + 1)) * sx;
    top + (bot - top) * sy
}

const GUST_CELL: f64 = 72.0;

pub fn gust(sky: &Sky, at: (i32, i32), tick: u64) -> f32 {
    Gusts::new(sky, tick).at(at)
}

const GUST_SPEED: f64 = 55.0;
const CLOUD_SPEED: f64 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gusts {
    sin: f32,
    cos: f32,
    run: f64,
    floor: f32,
    strength: f32,
}

impl Gusts {
    pub fn new(sky: &Sky, tick: u64) -> Gusts {
        let (sin, cos) = sky.dir.sin_cos();
        let speed = GUST_SPEED;
        Gusts {
            sin,
            cos,
            run: tick as f64 / HZ as f64 * speed,
            floor: 0.8 - 0.42 * sky.wind,
            strength: 0.5 + 0.5 * sky.wind.min(1.0),
        }
    }

    pub fn at(&self, (wx, wy): (i32, i32)) -> f32 {
        let along = f64::from(wx as f32 * self.cos + wy as f32 * self.sin);
        let across = -wx as f32 * self.sin + wy as f32 * self.cos;
        let n = wrapped_noise((along - self.run) / GUST_CELL, across / 110.0, 1 << 20, 0x6057);
        ((n - self.floor) / (1.0 - self.floor)).clamp(0.0, 1.0) * self.strength
    }
}

pub fn cloud(sky: &Sky, (wx, wy): (i32, i32), tick: u64) -> f32 {
    let (s, c) = sky.dir.sin_cos();
    let along = f64::from(wx as f32 * c + wy as f32 * s);
    let across = -wx as f32 * s + wy as f32 * c;
    let run = tick as f64 / HZ as f64 * CLOUD_SPEED;
    let big = wrapped_noise((along - run) / 150.0, across / 110.0, 1 << 20, 0xc10d);
    let small = wrapped_noise((along - run) / 47.0, across / 39.0, 1 << 20, 0xc10e);
    big * 0.72 + small * 0.28
}

#[cfg(test)]
#[path = "../../tests/world/weather__tests.rs"]
mod tests;
