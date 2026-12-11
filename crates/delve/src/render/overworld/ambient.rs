//! The hillside's weather and seasons drawn (`world::weather`): the light on
//! the ground graded by the season and the sky (autumn's gold, winter's frost
//! and its snow lying, grey light under rain, the shadows of clouds drifting
//! with the wind, mist in the hollows), the wind running through the grass,
//! what falls and drifts (rain and its rings, snow, leaves and petals), and
//! the puddles a shower leaves.
//!
//! All of it is the picture's: worked out from the run's clock and seed and
//! the world's pixels, so every seat draws the same sky and nothing is saved
//! or sent. It is kept calm: the ground changes, never what stands on it, so
//! the knights, the finds and the prompts read as they always do; a storm is
//! a step darker and wet, never black.
//!
//! What it costs: the grade is one pass over the view's ground, a colour
//! table a pixel, skipped where a block of the view is all one grade the
//! land is drawn in (a clear summer day costs nothing); the fields it reads
//! (clouds, mist, the turning of a season) are worked at every eighth
//! pixel. The grass, the drops and the drifting things are sparse marks on
//! lattices.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::ink::{Img, Rgb, every_colour, ink, is_signal, rgb, vnoise};
use super::light::seam;
use crate::world::weather::{self, Season, Sky, Year};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Air {
    pub sky: Sky,
    pub year: Year,
    pub tick: u64,
    gusts: weather::Gusts,
}

impl Air {
    pub fn at(tick: u64, seed: u64) -> Air {
        let sky = weather::sky(tick, seed);
        Air { sky, year: weather::year(tick), tick, gusts: weather::Gusts::new(&sky, tick) }
    }

    pub fn of(run: &crate::rules::Run) -> Air {
        if on() { Air::at(run.tick, run.seed) } else { Air::still() }
    }

    pub fn still() -> Air {
        let sky = Sky::default();
        Air { sky, year: Year { season: Season::Summer, through: 0.5, turn: 0.0 }, tick: 0, gusts: weather::Gusts::new(&sky, 0) }
    }

    pub fn gust(&self, wx: i32, wy: i32) -> f32 {
        self.gusts.at((wx, wy))
    }

    pub fn downwind(&self) -> i32 {
        if self.sky.dir.cos() >= 0.0 { 1 } else { -1 }
    }

    pub fn lean(&self, wx: i32, wy: i32) -> i32 {
        let g = self.gust(wx, wy);
        self.downwind() * if g > 0.62 { 2 } else if g > 0.3 { 1 } else { 0 }
    }

    pub fn greyed(&self, wx: i32, wy: i32) -> bool {
        self.sky.grey > 0.25 && self.sky.grey > 0.25 + fields_at(wx.div_euclid(NODE), wy.div_euclid(NODE))[2] * 0.3
    }

    pub fn look(&self, wx: i32, wy: i32) -> Season {
        if self.year.turn <= 0.0 {
            return self.year.season;
        }
        self.year.look(fields_at(wx.div_euclid(NODE), wy.div_euclid(NODE))[1])
    }
}

#[cfg(test)]
std::thread_local! {
    static OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn on() -> bool {
    #[cfg(test)]
    return !OFF.with(|o| o.get());
    #[cfg(not(test))]
    true
}

#[cfg(test)]
pub fn without<R>(f: impl FnOnce() -> R) -> R {
    let was = OFF.with(|o| o.replace(true));
    let out = f();
    OFF.with(|o| o.set(was));
    out
}

pub fn turn_at(wx: i32, wy: i32) -> f32 {
    let n = vnoise(wx as f32 / 88.0, wy as f32 / 72.0, 0x7e4a);
    ((n - 0.5) * 2.2 + 0.5).clamp(0.02, 0.98)
}

pub fn failing_inks(air: &Air) -> (char, char) {
    if on() && air.year.season == Season::Autumn { ('P', 'X') } else { ('L', 'P') }
}

fn season_inks(s: Season) -> &'static [(char, char)] {
    match s {
        Season::Spring | Season::Summer => &[],
        Season::Autumn => &[('M', 'L'), ('m', 'N'), ('y', 'o'), ('Y', 'O'), ('A', 'L'), ('C', 'L')],
        Season::Winter => &[('M', 'U'), ('m', 'e'), ('l', 'E'), ('y', 'v'), ('Y', 'V'), ('A', 'e'), ('L', 'e'), ('N', 'E'), ('C', 'U')],
    }
}

/// How the living land's flowers (`crate::world::bloom`) turn with the year.
/// Spring and summer leave them as they stand; autumn takes the bloom to
/// seed-head and hip (the buttercups to straw, the blues to dull purple, the
/// pinks to dry rose, the whites to seed) and the stems to straw; winter
/// leaves a few dry stems and buries the rest. The grasses the flowers'
/// stems borrow are turned by [`season_inks`] first, so they are not here.
fn flower_inks(s: Season) -> &'static [(char, char)] {
    match s {
        Season::Spring | Season::Summer => &[],
        Season::Autumn => &[('t', 'o'), ('Y', 'O'), ('y', 'o'), ('v', 'S'), ('O', 'o'), ('R', 'p'), (')', '('), (']', ')'), ('[', '('), ('%', '?'), ('+', 'c'), ('^', ']')],
        Season::Winter => &[('t', 'P'), ('Y', 'P'), ('y', 'P'), ('v', 'W'), ('O', 'W'), ('R', 'B'), (')', 'P'), (']', 'P'), ('[', 'P'), ('%', 'P'), ('+', 'W'), ('^', 'P')],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Grade {
    season: Season,
    dark: u8,
    mist: u8,
    snow: bool,
}

const MIST: [f32; 3] = [168.0, 182.0, 184.0];

fn lum(c: Rgb) -> f32 {
    0.299 * f32::from(c[0]) + 0.587 * f32::from(c[1]) + 0.114 * f32::from(c[2])
}

fn dim(c: Rgb) -> Rgb {
    within(c, c.map(|v| f32::from(v) * 0.8), true)
}

fn within(c: Rgb, target: [f32; 3], darker: bool) -> Rgb {
    let Some(bank) = super::ink::bank_of(c) else { return c };
    let l0 = lum(c);
    super::ink::bank_colours(bank)
        .iter()
        .map(|&v| rgb(v))
        .filter(|&p| !darker || lum(p) < l0 - 1.0)
        .min_by(|a, b| {
            let d = |p: &Rgb| (0..3).map(|i| (f32::from(p[i]) - target[i]).powi(2)).sum::<f32>();
            d(a).total_cmp(&d(b))
        })
        .unwrap_or(c)
}

fn graded(g: Grade, c: Rgb) -> Rgb {
    if is_signal(c) {
        return c;
    }
    let drawn = c;
    let mut c = season_inks(g.season).iter().find(|(from, _)| ink(*from) == Some(c)).and_then(|(_, to)| ink(*to)).unwrap_or(c);
    if g.season != Season::Summer && !super::ink::is_signal(drawn) {
        c = flower_inks(g.season).iter().find(|(from, _)| ink(*from) == Some(c)).and_then(|(_, to)| ink(*to)).unwrap_or(c);
    }
    if g.snow {
        let tuft = [ink('y'), ink('Y')].contains(&Some(drawn));
        let l = lum(drawn);
        c = ink(if tuft { 'U' } else if l > 95.0 { 'W' } else if l > 70.0 { 'V' } else { 'v' }).unwrap_or(c);
    }
    for _ in 0..g.dark {
        c = dim(c);
    }
    if g.mist > 0 {
        c = within(c, [0, 1, 2].map(|i| f32::from(c[i]) + (MIST[i] - f32::from(c[i])) * 0.3), false);
    }
    c
}

struct Lut {
    keys: Vec<u32>,
    vals: Vec<u32>,
    same: bool,
}

const LUT_BITS: u32 = 9;

#[inline]
fn slot(p: u32) -> usize {
    (p.wrapping_mul(0x9e37_79b1) >> (32 - LUT_BITS)) as usize
}

#[inline]
fn pack(c: Rgb) -> u32 {
    0xff00_0000 | (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2])
}

impl Lut {
    fn of(f: impl Fn(Rgb) -> Rgb) -> Lut {
        let n = 1usize << LUT_BITS;
        let mut lut = Lut { keys: vec![0; n], vals: vec![0; n], same: true };
        for v in every_colour() {
            let c = rgb(v);
            let (k, out) = (pack(c), pack(f(c)));
            lut.same &= k == out;
            let mut i = slot(k);
            while lut.keys[i] != 0 && lut.keys[i] != k {
                i = (i + 1) & (n - 1);
            }
            lut.keys[i] = k;
            lut.vals[i] = out;
        }
        lut
    }

    #[inline]
    fn map(&self, p: u32) -> u32 {
        let mut i = slot(p);
        loop {
            let k = self.keys[i];
            if k == p {
                return self.vals[i];
            }
            if k == 0 {
                return p;
            }
            i = (i + 1) & ((1 << LUT_BITS) - 1);
        }
    }
}

fn lut(g: Grade) -> Rc<Lut> {
    thread_local! {
        static LUTS: RefCell<HashMap<Grade, Rc<Lut>>> = RefCell::new(HashMap::new());
    }
    LUTS.with(|l| Rc::clone(l.borrow_mut().entry(g).or_insert_with(|| Rc::new(Lut::of(|c| graded(g, c))))))
}

pub fn dimmed(im: &Img) -> Img {
    thread_local! {
        static DIM: Rc<Lut> = Rc::new(Lut::of(dim));
    }
    let lut = DIM.with(Rc::clone);
    let mut out = im.clone();
    for p in out.words_mut() {
        if *p >> 24 != 0 {
            *p = lut.map(*p);
        }
    }
    out
}

const NODE: i32 = 8;
const JITTER: f32 = 0.1;

fn fields_at(nx: i32, ny: i32) -> [f32; 4] {
    let (wx, wy) = (nx * NODE, ny * NODE);
    let work = || {
        let hill = super::ground::hill(wx, wy);
        let patch = vnoise(wx as f32 / 61.0, wy as f32 / 53.0, 0x9e1a);
        let drift = vnoise(wx as f32 / 37.0, wy as f32 / 29.0, 0x5a0f);
        let fine = vnoise(wx as f32 / 15.0, wy as f32 / 11.0, 0x5a10);
        [hill, turn_at(wx, wy), patch, (fine * 0.5 + drift * 0.25 + (1.0 - hill) * 0.25).clamp(0.0, 1.0)]
    };
    let (cols, rows) = (crate::world::map::MAP_W * 16 / NODE + 1, crate::world::map::MAP_H * 16 / NODE + 1);
    if nx < 0 || ny < 0 || nx >= cols || ny >= rows {
        return work();
    }
    thread_local! {
        static KEPT: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    }
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        if k.is_empty() {
            k.resize((cols * rows) as usize, 0);
        }
        let i = (ny * cols + nx) as usize;
        if k[i] == 0 {
            let f = work();
            let q = |v: f32| (v.clamp(0.0, 1.0) * 127.0).round() as u32;
            k[i] = 1 << 31 | q(f[0]) | q(f[1]) << 7 | q(f[2]) << 14 | q(f[3]) << 21;
        }
        let w = k[i];
        [0, 7, 14, 21].map(|s| ((w >> s) & 127) as f32 / 127.0)
    })
}

type Node = [f32; 5];

struct Thresholds {
    turn: f32,
    grey: f32,
    cloud: f32,
    mist: f32,
    snow: f32,
}

fn index(next: bool, dark: u8, mist: u8, snow: bool) -> usize {
    usize::from(next) * 18 + usize::from(dark.min(2)) * 6 + usize::from(mist.min(2)) * 2 + usize::from(snow)
}

pub fn grade(im: &mut Img, origin: (i32, i32), air: &Air) {
    let (sky, year) = (&air.sky, &air.year);
    let off = f32::MAX;
    let th = Thresholds {
        turn: if year.turn > 0.0 { year.turn } else { -off },
        grey: if sky.grey > 0.25 { sky.grey } else { -off },
        cloud: if sky.cloud > 0.02 { 0.5 + (0.5 - sky.cloud) * 0.62 } else { off },
        mist: if sky.mist > 0.3 { 0.42 } else { off },
        snow: if sky.lying > 0.04 { sky.lying * 1.15 - 0.08 } else { -off },
    };
    let base = Grade { season: year.season, dark: 0, mist: 0, snow: false };
    let nothing = th.turn < 0.0 && th.grey < 0.0 && th.cloud == off && th.mist == off && th.snow < 0.0;
    if nothing && lut(base).same {
        return;
    }
    let (w, h) = (im.w, im.h);
    let (nx0, ny0) = (origin.0.div_euclid(NODE), origin.1.div_euclid(NODE));
    let (nx1, ny1) = ((origin.0 + w).div_euclid(NODE) + 1, (origin.1 + h).div_euclid(NODE) + 1);
    let cols = (nx1 - nx0 + 1) as usize;
    let mut nodes: Vec<Node> = Vec::with_capacity(cols * (ny1 - ny0 + 1) as usize);
    for ny in ny0..=ny1 {
        for nx in nx0..=nx1 {
            let s = fields_at(nx, ny);
            let (wx, wy) = (nx * NODE, ny * NODE);
            let cloud = if th.cloud != off { weather::cloud(sky, (wx, wy), air.tick) } else { 0.0 };
            let mist = if th.mist != off {
                let t = (air.tick % (1 << 22)) as f32 / crate::rules::HZ as f32;
                let band = vnoise(wx as f32 / 84.0 - t * 0.04, wy as f32 / 15.0, 0x3157);
                sky.mist * ((1.0 - s[0]) * 0.6 + band * 0.62 - 0.3)
            } else {
                0.0
            };
            nodes.push([s[1], 0.25 + s[2] * 0.3, cloud, mist, s[3]]);
        }
    }
    let can = |on: bool, most: u8| if on { most } else { 0 };
    let (dark_most, mist_most) = (can(th.grey >= 0.0, 1) + can(th.cloud != off, 1), can(th.mist != off, 1));
    let mut tables: Vec<Option<Rc<Lut>>> = vec![None; 36];
    for next in [false, true].into_iter().filter(|&n| !n || th.turn >= 0.0) {
        for dark in 0..=dark_most {
            for mist in 0..=mist_most {
                for snow in [false, true].into_iter().filter(|&s| !s || th.snow >= 0.0) {
                    let season = if next { year.season.next() } else { year.season };
                    tables[index(next, dark, mist, snow)] = Some(lut(Grade { season, dark, mist, snow }));
                }
            }
        }
    }
    let table = |(n, d, m, s): (bool, u8, u8, bool)| -> &Lut { tables[index(n, d, m, s)].as_deref().expect("made above") };
    let decide = |f: &Node, j: f32| -> (bool, u8, u8, bool) {
        let next = f[0] + j < th.turn;
        let dark = u8::from(th.grey > f[1] + j) + u8::from(f[2] + j > th.cloud);
        let mist = u8::from(f[3] + j > th.mist);
        let snow = f[4] + j < th.snow;
        (next, dark, mist, snow)
    };
    let words = im.words_mut();
    for by in ny0..ny1 {
        for bx in nx0..nx1 {
            let (x0, x1) = ((bx * NODE - origin.0).max(0), ((bx + 1) * NODE - origin.0).min(w));
            let (y0, y1) = ((by * NODE - origin.1).max(0), ((by + 1) * NODE - origin.1).min(h));
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            let at = |dx: i32, dy: i32| &nodes[(by - ny0 + dy) as usize * cols + (bx - nx0 + dx) as usize];
            let (a, b, c, d) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
            let lo = decide(a, -JITTER);
            let one = [a, b, c, d].iter().all(|f| decide(f, -JITTER) == lo && decide(f, JITTER) == lo);
            if one {
                let t = table(lo);
                if t.same {
                    continue;
                }
                for y in y0..y1 {
                    let row = (y * w) as usize;
                    for p in &mut words[row + x0 as usize..row + x1 as usize] {
                        if *p >> 24 != 0 {
                            *p = t.map(*p);
                        }
                    }
                }
                continue;
            }
            for y in y0..y1 {
                let fy = ((y + origin.1) - by * NODE) as f32 / NODE as f32;
                let row = (y * w) as usize;
                for x in x0..x1 {
                    let p = words[row + x as usize];
                    if p >> 24 == 0 {
                        continue;
                    }
                    let fx = ((x + origin.0) - bx * NODE) as f32 / NODE as f32;
                    let f: Node = std::array::from_fn(|k| {
                        let top = a[k] + (b[k] - a[k]) * fx;
                        let bot = c[k] + (d[k] - c[k]) * fx;
                        top + (bot - top) * fy
                    });
                    let j = (seam(x + origin.0, y + origin.1) - 0.5) * 2.0 * JITTER;
                    words[row + x as usize] = table(decide(&f, j)).map(p);
                }
            }
        }
    }
}

fn lighter(c: Rgb) -> Rgb {
    let Some(bank) = super::ink::bank_of(c) else { return c };
    if bank == super::ink::SIGNAL_BANK {
        return c;
    }
    let target = c.map(|v| (f32::from(v) * 1.22).min(255.0));
    let l0 = lum(c);
    super::ink::bank_colours(bank)
        .iter()
        .map(|&v| rgb(v))
        .filter(|&p| lum(p) > l0 + 1.0)
        .min_by(|a, b| {
            let d = |p: &Rgb| (0..3).map(|i| (f32::from(p[i]) - target[i]).powi(2)).sum::<f32>();
            d(a).total_cmp(&d(b))
        })
        .unwrap_or(c)
}

fn lighter_lut() -> Rc<Lut> {
    thread_local! {
        static LIGHT: Rc<Lut> = Rc::new(Lut::of(lighter));
    }
    LIGHT.with(Rc::clone)
}

pub fn grass(over: &mut Img, ground: &Img, origin: (i32, i32), air: &Air, meadow: &dyn Fn(i32, i32) -> bool) {
    if !crate::world::plan::tabula() || air.sky.wind < 0.12 {
        return;
    }
    let (cw, ch) = super::ground::TUFT_CELL;
    let (w, h) = (over.w, over.h);
    let d = air.downwind();
    let up = lighter_lut();
    for cy in origin.1.div_euclid(ch)..=(origin.1 + h).div_euclid(ch) {
        for cx in origin.0.div_euclid(cw)..=(origin.0 + w).div_euclid(cw) {
            let g = air.gust(cx * cw + 3, cy * ch + 3);
            if g < 0.3 {
                continue;
            }
            let Some((ox, oy, _)) = super::ground::tuft(cx, cy) else { continue };
            let (wx, wy) = (cx * cw + ox, cy * ch + oy);
            if !meadow(wx.div_euclid(16), wy.div_euclid(16)) {
                continue;
            }
            let (x, y) = (wx - origin.0, wy - origin.1);
            if x < 1 || y < 0 || x + 4 >= w || y + 1 >= h {
                continue;
            }
            let (Some(tip), Some(between)) = (ground.get(x, y), ground.get(x + 1, y)) else { continue };
            if tip == between || ground.get(x + 2, y) != Some(tip) {
                continue;
            }
            let hard = g > 0.62;
            let reach = if hard { 2 } else { 1 };
            if (-1..=3 + reach).any(|k| over.get(x + k, y).is_some()) {
                continue;
            }
            let bright = super::ink::rgb(up.map(pack(tip)) & 0xff_ffff);
            over.set(x, y, between);
            over.set(x + 2, y, between);
            over.set(x + d, y, bright);
            over.set(x + 2 + d, y, bright);
            if hard {
                over.set(x + 2 + 2 * d, y, tip);
            }
        }
    }
}

pub fn dressing(over: &mut Img, origin: (i32, i32), air: &Air, open: &dyn Fn(i32, i32) -> bool, vital: &dyn Fn(i32, i32) -> u16) {
    use crate::rules::ecology::{FADING, THRIVING};
    const CELL: (i32, i32) = (13, 11);
    let (w, h) = (over.w, over.h);
    for cy in origin.1.div_euclid(CELL.1)..=(origin.1 + h).div_euclid(CELL.1) {
        for cx in origin.0.div_euclid(CELL.0)..=(origin.0 + w).div_euclid(CELL.0) {
            let hh = super::ink::hash(cx, cy, 0xd1e5);
            let (wx, wy) = (cx * CELL.0 + (hh >> 4) as i32 % (CELL.0 - 2) + 1, cy * CELL.1 + (hh >> 9) as i32 % (CELL.1 - 3) + 1);
            let season = air.look(wx, wy);
            let (tx, ty) = (wx.div_euclid(16), wy.div_euclid(16));
            // The country the spot stands in chooses how thick its dressing
            // is and which silhouettes it favours (`world::bloom`); the old
            // realm keeps one meadow everywhere.
            let sector = crate::world::bloom::on().then(|| crate::world::bloom::at(tx, ty));
            let share = match (sector, season) {
                (Some(s), season) => s.dressing_share(season),
                (None, Season::Spring) => 42,
                (None, Season::Summer) => 16,
                (None, Season::Autumn) => 30,
                (None, Season::Winter) => 0,
            };
            if hh % 100 >= share {
                continue;
            }
            if !open(tx, ty) {
                continue;
            }
            let v = vital(tx, ty);
            if v < FADING {
                continue;
            }
            if matches!(season, Season::Spring | Season::Summer) && v < THRIVING && hh % 100 >= share * 2 / 3 {
                continue;
            }
            let (x, y) = (wx - origin.0, wy - origin.1);
            if x < 2 || y < 2 || x + 3 >= w || y + 3 >= h {
                continue;
            }
            let pick = (hh >> 16) as usize;
            // Two cells in three take one of the country's own rows.
            let pick = match sector.map(|s| s.dressing_rows(season)).filter(|rows| !rows.is_empty()) {
                Some(rows) if pick % 3 != 0 => rows[pick / 3 % rows.len()],
                _ => pick,
            };
            let marks: &[(i32, i32, char)] = match season {
                Season::Spring => match pick % 6 {
                    0 => &[(0, 0, '+'), (2, 0, '%'), (1, 1, '+'), (0, 1, 'E'), (2, 1, 'E'), (1, 2, 'E')],
                    1 => &[(0, 0, 'W'), (2, 1, 'W'), (1, -1, 'W'), (0, 1, 'E'), (2, 2, 'E')],
                    2 => &[(0, 0, 'T'), (1, 0, 't'), (2, 1, 'T'), (0, 1, 'E'), (2, 2, 'E')],
                    3 => &[(0, 0, ']'), (1, 0, '^'), (1, 1, ']'), (0, 1, 'E'), (1, 2, 'E')],
                    4 => &[(0, 0, '%'), (1, 0, '+'), (0, 1, 'E')],
                    _ => &[(0, 0, 'W'), (1, 0, 'T'), (0, 1, 'E'), (1, 1, 'E')],
                },
                Season::Summer => match pick % 4 {
                    0 => &[(0, 0, '?'), (1, 0, ';'), (0, 1, 'E')],
                    1 => &[(0, 0, 'W'), (1, 0, 'T'), (0, 1, 'E')],
                    2 => &[(0, 0, ']'), (0, 1, 'l')],
                    _ => &[(0, 0, 'T'), (0, 1, 'E')],
                },
                Season::Autumn => match pick % 9 {
                    0 if (hh >> 24) % 3 == 0 => &[(0, 0, 'R'), (1, 0, 'R'), (-1, 0, 'p'), (0, 1, 'T')],
                    0..=2 => &[(0, 0, 'o'), (1, 0, 'R')],
                    3 | 4 => &[(0, 0, 'O'), (1, 1, 'o')],
                    5 | 6 => &[(0, 0, 'R'), (0, 1, 'r')],
                    _ => &[(0, 0, 't'), (1, 0, 'o')],
                },
                Season::Winter => &[],
            };
            if marks.iter().any(|&(dx, dy, _)| over.get(x + dx, y + dy).is_some()) {
                continue;
            }
            let nod = if season == Season::Autumn { 0 } else { air.lean(wx, wy).signum() };
            for &(dx, dy, ch) in marks {
                let stem = matches!(ch, 'E' | 'l') || season == Season::Autumn;
                over.put(x + dx + if stem { 0 } else { nod }, y + dy, ch);
            }
            if season == Season::Spring && v > THRIVING && air.sky.grey < 0.2 && air.sky.wind < 0.45 && (air.tick / 6 + u64::from(hh >> 20)) % 47 == 0 {
                over.put(x + nod, y - 2, 'W');
            }
        }
    }
}

const PUDDLE: (i32, i32) = (34, 23);

fn puddle(cx: i32, cy: i32, wet: f32) -> Option<(i32, i32, i32, i32)> {
    if wet < 0.12 {
        return None;
    }
    let hh = super::ink::hash(cx, cy, 0xd00d);
    if hh % 5 != 0 {
        return None;
    }
    let (mx, my) = (cx * PUDDLE.0 + 6 + (hh >> 4) as i32 % (PUDDLE.0 - 12), cy * PUDDLE.1 + 4 + (hh >> 10) as i32 % (PUDDLE.1 - 8));
    let low = 0.46 - fields_at(mx.div_euclid(NODE), my.div_euclid(NODE))[0];
    if low <= 0.0 {
        return None;
    }
    let size = (wet - 0.12) * (low / 0.46).sqrt() * (0.6 + ((hh >> 16) % 100) as f32 / 100.0 * 0.6);
    let rx = (size * 7.0).round() as i32;
    (rx >= 2).then_some((mx, my, rx, (rx / 2).max(1)))
}

fn in_puddle((mx, my, rx, ry): (i32, i32, i32, i32), wx: i32, wy: i32) -> bool {
    let (dx, dy) = ((wx - mx) as f32 / (rx as f32 + 0.5), (wy - my) as f32 / (ry as f32 + 0.5));
    dx * dx + dy * dy < 1.0 - (super::ink::hash(wx, wy, 0x9d1) % 4) as f32 * 0.04
}

pub fn puddle_at(air: &Air, wx: i32, wy: i32) -> bool {
    let (cx, cy) = (wx.div_euclid(PUDDLE.0), wy.div_euclid(PUDDLE.1));
    puddle(cx, cy, air.sky.wet).is_some_and(|p| in_puddle(p, wx, wy))
}

pub fn puddles(over: &mut Img, origin: (i32, i32), air: &Air, open: &dyn Fn(i32, i32) -> bool) {
    let wet = air.sky.wet;
    if wet < 0.12 {
        return;
    }
    let (w, h) = (over.w, over.h);
    let water = super::water_life::Water::new(air);
    let inks = ['S', 'u', 'U', 'Q', 'u', 'v', 'V'].map(|c| ink(c).unwrap_or([0, 0, 0]));
    let [rim, surface, light, sky, deep, ice, ice_light] = inks;
    let clear = air.sky.grey < 0.3;
    for cy in origin.1.div_euclid(PUDDLE.1) - 1..=(origin.1 + h).div_euclid(PUDDLE.1) + 1 {
        for cx in origin.0.div_euclid(PUDDLE.0) - 1..=(origin.0 + w).div_euclid(PUDDLE.0) + 1 {
            let Some(p @ (mx, my, rx, ry)) = puddle(cx, cy, wet) else { continue };
            if !open(mx.div_euclid(16), my.div_euclid(16)) || !open((mx - rx).div_euclid(16), my.div_euclid(16)) || !open((mx + rx).div_euclid(16), my.div_euclid(16)) {
                continue;
            }
            let frozen = water.frozen(mx, my);
            for wy in my - ry..=my + ry {
                for wx in mx - rx..=mx + rx {
                    if !in_puddle(p, wx, wy) {
                        continue;
                    }
                    let (x, y) = (wx - origin.0, wy - origin.1);
                    if x < 0 || y < 0 || x >= w || y >= h || over.get(x, y).is_some() {
                        continue;
                    }
                    let top = !in_puddle(p, wx, wy - 1);
                    let c = if frozen {
                        if (wx + wy) % 5 == 0 { ice_light } else { ice }
                    } else if top {
                        rim
                    } else if wy == my - ry + 1 && (wx - mx).abs() < rx / 2 {
                        if clear { sky } else { light }
                    } else if air.sky.grey > 0.6 {
                        deep
                    } else {
                        surface
                    };
                    over.set(x, y, c);
                }
            }
        }
    }
    super::water_life::rings(over, origin, air, &|x, y| puddle_at(air, x, y) && !water.frozen(x, y));
}

struct Drift {
    cell: i32,
    life: u64,
    speed: f32,
    fall: f32,
    sway: f32,
    share: u32,
    salt: u32,
}

fn drifting(origin: (i32, i32), (w, h): (i32, i32), air: &Air, d: &Drift, mut each: impl FnMut(i32, i32, u64, u32)) {
    if d.share == 0 {
        return;
    }
    let (sin, cos) = air.sky.dir.sin_cos();
    let push = d.speed * (0.4 + air.sky.wind);
    let (vx, vy) = (cos * push, sin * push * 0.5 + d.fall);
    let secs = d.life as f32 / crate::rules::HZ as f32;
    let (dx, dy) = (vx * secs, vy * secs);
    let m = d.sway as i32 + 4;
    let (x0, x1) = (origin.0 - m + (-dx).min(0.0) as i32, origin.0 + w + m + (-dx).max(0.0) as i32);
    let (y0, y1) = (origin.1 - m + (-dy).min(0.0) as i32, origin.1 + h + m + (-dy).max(0.0) as i32);
    for cy in y0.div_euclid(d.cell)..=y1.div_euclid(d.cell) {
        for cx in x0.div_euclid(d.cell)..=x1.div_euclid(d.cell) {
            let own = super::ink::hash(cx, cy, d.salt);
            let at = air.tick + u64::from(own % 4099);
            let (round, age) = (at / d.life, at % d.life);
            let hh = super::ink::hash(cx, cy, d.salt ^ (round as u32).wrapping_mul(0x9e37_79b9));
            if hh % 1000 >= d.share {
                continue;
            }
            let (sx, sy) = ((cx * d.cell) as f32 + (hh >> 10) as f32 % d.cell as f32, (cy * d.cell) as f32 + (hh >> 20) as f32 % d.cell as f32);
            let t = age as f32 / crate::rules::HZ as f32;
            let swing = (t * 2.1 + (hh % 628) as f32 / 100.0).sin() * d.sway;
            let (x, y) = ((sx + vx * t + swing) as i32 - origin.0, (sy + vy * t) as i32 - origin.1);
            if x >= 0 && y >= 0 && x < w && y < h {
                each(x, y, age, hh);
            }
        }
    }
}

pub fn motes(over: &mut Img, origin: (i32, i32), air: &Air) {
    let sky = &air.sky;
    let (w, h) = (over.w, over.h);
    let rain = sky.rain * (1.0 - sky.snow);
    if rain > 0.04 {
        streaks(over, origin, air, rain);
    }
    let snow = sky.rain * sky.snow;
    if snow > 0.04 {
        let flakes = Drift { cell: 22, life: 7 * crate::rules::HZ as u64, speed: 14.0, fall: 11.0, sway: 3.0, share: (snow * 520.0) as u32, salt: 0x5a0f1 };
        drifting(origin, (w, h), air, &flakes, |x, y, _, hh| {
            over.put(x, y, if hh % 4 == 0 { 'V' } else { 'W' });
            if hh % 9 == 0 {
                over.put(x + 1, y, 'V');
            }
        });
    }
    if sky.mist > 0.25 {
        let wisps = Drift { cell: 70, life: 40 * crate::rules::HZ as u64, speed: 5.0, fall: 0.0, sway: 2.0, share: (sky.mist * 700.0) as u32, salt: 0x3157 };
        drifting(origin, (w, h), air, &wisps, |x, y, age, hh| wisp(over, x, y, age, hh, sky.mist));
    }
    let season = air.look(origin.0 + w / 2, origin.1 + h / 2);
    let gusty = (0.4 + sky.wind).min(1.2);
    match season {
        Season::Autumn => {
            let leaves = Drift { cell: 46, life: 8 * crate::rules::HZ as u64, speed: 34.0, fall: 6.0, sway: 4.0, share: (55.0 * gusty) as u32, salt: 0x1ea5 };
            drifting(origin, (w, h), air, &leaves, |x, y, age, hh| {
                let ink = ['o', 'R', 'O', 't'][(hh >> 3) as usize % 4];
                if (age / 5 + u64::from(hh % 3)) % 2 == 0 {
                    over.put(x, y, ink);
                    over.put(x + 1, y, ink);
                } else {
                    over.put(x, y, ink);
                    over.put(x, y + 1, 'r');
                }
            });
        }
        Season::Spring => {
            let petals = Drift { cell: 50, life: 9 * crate::rules::HZ as u64, speed: 24.0, fall: 4.0, sway: 5.0, share: (40.0 * gusty) as u32, salt: 0xbe7a };
            drifting(origin, (w, h), air, &petals, |x, y, age, hh| {
                let ink = ['+', '%', 'W', '+'][(hh >> 3) as usize % 4];
                over.put(x, y, ink);
                if (age / 6) % 3 == 0 {
                    over.put(x + 1, y, ink);
                }
            });
        }
        Season::Summer if sky.rain < 0.1 => {
            let down = Drift { cell: 64, life: 12 * crate::rules::HZ as u64, speed: 12.0, fall: -1.5, sway: 6.0, share: 30, salt: 0xd0e1 };
            drifting(origin, (w, h), air, &down, |x, y, _, _| over.put(x, y, 'T'));
        }
        _ => {}
    }
}

fn wisp(over: &mut Img, x: i32, y: i32, age: u64, hh: u32, thick: f32) {
    let life = 40.0 * crate::rules::HZ as f32;
    let a = age as f32 / life;
    let fade = (a * 8.0).min((1.0 - a) * 8.0).min(1.0) * thick;
    let len = (22.0 + (hh % 30) as f32) * fade;
    let rows = 3 + (hh >> 5) as i32 % 3;
    for r in 0..rows {
        let mid = (rows - 1) as f32 / 2.0;
        let half = (len * (1.0 - ((r as f32 - mid).abs() / (mid + 1.0)).powi(2)) / 2.0) as i32;
        let off = ((hh >> (8 + r)) % 5) as i32 - 2;
        for dx in -half..=half {
            let edge = dx.abs() * 3 > half * 2;
            if (edge && (dx + r).rem_euclid(2) == 0) || (x + dx + y + r).rem_euclid(7) == 0 {
                continue;
            }
            let (px, py) = (x + dx + off, y + r * 2);
            if over.get(px, py).is_none() {
                over.put(px, py, if edge || r == 0 || r == rows - 1 { 'U' } else { 'v' });
            }
        }
    }
}

fn streaks(over: &mut Img, origin: (i32, i32), air: &Air, rain: f32) {
    const CELL: (i32, i32) = (20, 16);
    const LIFE: u64 = 8;
    const DROP: i32 = 7;
    let slant = air.sky.dir.cos() * air.sky.wind * 3.0;
    let (w, h) = (over.w, over.h);
    let share = (rain * 280.0) as u32;
    let high = DROP * LIFE as i32;
    for cy in origin.1.div_euclid(CELL.1)..=(origin.1 + h + high).div_euclid(CELL.1) {
        for cx in (origin.0 - 30).div_euclid(CELL.0)..=(origin.0 + w + 30).div_euclid(CELL.0) {
            for k in 0..2u32 {
                let own = super::ink::hash(cx, cy, 0x4a1 + k);
                let at = air.tick + u64::from(own % 97);
                let (round, age) = (at / LIFE, (at % LIFE) as i32);
                let hh = super::ink::hash(cx, cy, (round as u32).wrapping_mul(0x2545_f491) ^ k);
                if hh % 1000 >= share {
                    continue;
                }
                let (gx, gy) = (cx * CELL.0 + (hh >> 10) as i32 % CELL.0 - origin.0, cy * CELL.1 + (hh >> 20) as i32 % CELL.1 - origin.1);
                let up = (LIFE as i32 - 1 - age) as f32;
                let (x, y) = (gx - (slant * up) as i32, gy - DROP * up as i32);
                if age as u64 == LIFE - 1 {
                    over.put(gx - 1, gy, 'v');
                    over.put(gx + 1, gy, 'v');
                    continue;
                }
                if y < -4 || y >= h || x < -4 || x >= w + 4 {
                    continue;
                }
                for s in 0..4 {
                    let (px, py) = (x - (slant * s as f32 / 6.0).round() as i32, y - s);
                    over.put(px, py, if s == 0 { 'v' } else { 'U' });
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/render/overworld__ambient_tests.rs"]
mod tests;
