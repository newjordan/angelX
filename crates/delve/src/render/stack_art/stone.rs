//! Stone as stacks, from the rock face to the brick: see `super`.
//!
//! Each of the five stones (`world::materials::Stone`) down its chain: the
//! outcrop as it stands in the hills, the quarry face cut into it, the rough
//! block lifted out, the dressed ashlar, the masoned bricks on their pallet,
//! the offcuts, a wall of them, and the mason's banker. Every piece is a pure
//! function of its stone and a seed: the same stack on every seat (no clock,
//! no thread's dice, nothing read from disk, no float function a platform
//! may round its own way), safe in a browser.
//!
//! The look is calm. Each stone has a ramp of eight inks picked by hand,
//! its shadows leaning cool (violet, slate blue) and its lights warm, and
//! every block takes one of five tones from it. The tone is light baked in:
//! a block deep in a hollow, under a ledge or near the ground is darker, a
//! block on a crest or an edge lighter, so a boulder reads round from any
//! side. Variety comes in clusters (a bed, a speckle, a patch of moss, a
//! lichen's rosette), never in a scatter of single blocks.

use crate::render::overworld::ink::{self, Img};
use crate::render::stack::Stack;
use crate::world::materials::Stone;

pub const CHAIN: [(&str, fn(Stone, u32) -> Stack); 8] = [
    ("outcrop", outcrop),
    ("quarry", quarry_face),
    ("rough", rough_block),
    ("ashlar", ashlar),
    ("bricks", bricks),
    ("rubble", rubble),
    ("wall", wall),
    ("banker", banker),
];

fn mix(mut v: u32) -> u32 {
    v ^= v >> 16;
    v = v.wrapping_mul(0x7feb_352d);
    v ^= v >> 15;
    v = v.wrapping_mul(0x846c_a68b);
    v ^ (v >> 16)
}

fn hash(seed: u32, x: i32, y: i32, z: i32) -> u32 {
    let a = mix((z as u32).wrapping_add(0x27d4_eb2f));
    let b = mix((y as u32).wrapping_mul(0x85eb_ca6b) ^ a);
    mix(seed ^ mix((x as u32).wrapping_mul(0x9e37_79b1) ^ b))
}

fn unit(seed: u32, x: i32, y: i32, z: i32) -> f32 {
    (hash(seed, x, y, z) >> 8) as f32 / 16_777_216.0
}

fn noise(seed: u32, x: f32, y: f32, z: f32, cell: f32) -> f32 {
    let (fx, fy, fz) = (x / cell, y / cell, z / cell);
    let (ix, iy, iz) = (fx.floor(), fy.floor(), fz.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (tx, ty, tz) = (ease(fx - ix), ease(fy - iy), ease(fz - iz));
    let (ix, iy, iz) = (ix as i32, iy as i32, iz as i32);
    let c = |dx: i32, dy: i32, dz: i32| unit(seed, ix + dx, iy + dy, iz + dz);
    let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
    l(
        l(l(c(0, 0, 0), c(1, 0, 0), tx), l(c(0, 1, 0), c(1, 1, 0), tx), ty),
        l(l(c(0, 0, 1), c(1, 0, 1), tx), l(c(0, 1, 1), c(1, 1, 1), tx), ty),
        tz,
    )
}

struct Dice(u32);

impl Dice {
    fn new(seed: u32, salt: u32) -> Dice {
        Dice(mix(seed ^ mix(salt.wrapping_mul(0x9e37_79b9))))
    }

    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        mix(self.0)
    }

    fn f(&mut self) -> f32 {
        (self.next() >> 8) as f32 / 16_777_216.0
    }

    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % ((hi - lo + 1).max(1) as u32)) as i32
    }

    fn between(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f()
    }

    fn chance(&mut self, p: f32) -> bool {
        self.f() < p
    }
}

fn salt(stone: Stone) -> u32 {
    match stone {
        Stone::Limestone => 0x11,
        Stone::Granite => 0x23,
        Stone::Sandstone => 0x35,
        Stone::Slate => 0x47,
        Stone::Basalt => 0x59,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mat {
    Rock = 1,
    Fresh,
    Fleck,
    Vein,
    Crack,
    Margin,
    Moss,
    Lichen,
    Rosette,
    Grass,
    Fern,
    Wood,
    Iron,
    Mortar,
}

const MATS: [Mat; 14] = [
    Mat::Rock,
    Mat::Fresh,
    Mat::Fleck,
    Mat::Vein,
    Mat::Crack,
    Mat::Margin,
    Mat::Moss,
    Mat::Lichen,
    Mat::Rosette,
    Mat::Grass,
    Mat::Fern,
    Mat::Wood,
    Mat::Iron,
    Mat::Mortar,
];

impl Mat {
    fn of(b: u8) -> Option<Mat> {
        MATS.get(usize::from(b).checked_sub(1)?).copied()
    }

    fn stone(self) -> bool {
        matches!(self, Mat::Rock | Mat::Fresh | Mat::Fleck | Mat::Vein | Mat::Crack | Mat::Margin)
    }
}

const TONES: u8 = 5;

fn letter(mat: Mat, tone: u8) -> u8 {
    b'!' + (mat as u8 - 1) * TONES + tone.min(TONES - 1)
}

struct Inks {
    lift: i32,
    rock: &'static str,
    fresh: &'static str,
    fleck: &'static str,
    vein: &'static str,
    lichen: &'static str,
    rosette: &'static str,
}

fn inks(stone: Stone) -> Inks {
    match stone {
        Stone::Limestone => Inks {
            lift: 0,
            rock: "XuUviHTT",
            fresh: "uUvhiHTW",
            fleck: "X)GJhiHT",
            vein: ")JhiHTTT",
            lichen: "nbIBrRoO",
            rosette: "bIBrRoOt",
        },
        Stone::Granite => Inks {
            lift: 0,
            rock: "X)[JhiHW",
            fresh: "X)[JhiHW",
            fleck: "X)[]^+++",
            vein: "kK(Xg)jG",
            lichen: "FElmAMyy",
            rosette: "ElmAyYYH",
        },
        Stone::Sandstone => Inks {
            lift: 0,
            rock: "()P[oOtT",
            fresh: ")P[oOtTT",
            fleck: "(?)PRoOt",
            vein: ")P[oOtTT",
            lichen: "gjGJhiHH",
            rosette: "jGJhiHHW",
        },
        Stone::Slate => Inks {
            lift: 0,
            rock: "d(xSuUvV",
            fresh: "sxSuQUvV",
            fleck: "sxSuUvVW",
            vein: "d(xSuQUV",
            lichen: "FElmAMyy",
            rosette: "jGJhiHHW",
        },
        Stone::Basalt => Inks {
            lift: 0,
            rock: "ksx)SuUv",
            fresh: "kdsxSuUv",
            fleck: "kdXg)jGJ",
            vein: "kdXg)jGJ",
            lichen: "nbIBrRoO",
            rosette: "bIBrRoOt",
        },
    }
}

const MOSS: &str = "DFElmAMy";
const GRASS: &str = "DFEllAMy";
const FERN: &str = "fDFEeCCy";
const WOOD: &str = "bIBPPrRo";
const IRON: &str = "kKXgjGJh";
const MORTAR: &str = "gjGJhiHH";

fn master(stone: Stone, mat: Mat) -> (&'static str, i32) {
    let k = inks(stone);
    match mat {
        Mat::Rock => (k.rock, k.lift),
        Mat::Fresh => (k.fresh, k.lift),
        Mat::Fleck => (k.fleck, k.lift),
        Mat::Vein => (k.vein, k.lift),
        Mat::Crack => (k.rock, k.lift - 2),
        Mat::Margin => (k.fresh, k.lift + 1),
        Mat::Moss => (MOSS, 0),
        Mat::Lichen => (k.lichen, 0),
        Mat::Rosette => (k.rosette, 0),
        Mat::Grass => (GRASS, 0),
        Mat::Fern => (FERN, 0),
        Mat::Wood => (WOOD, 0),
        Mat::Iron => (IRON, 0),
        Mat::Mortar => (MORTAR, -1),
    }
}

fn lookup(master: &str, start: i32) -> Vec<char> {
    let m: Vec<char> = master.chars().collect();
    let at = |i: i32| m[i.clamp(0, m.len() as i32 - 1) as usize];
    let (occ, shade, lit, top, rim) = (at(start), at(start + 1), at(start + 3), at(start + 4), at(start + 5));
    vec![occ, occ, shade, shade, shade, lit, lit, top, rim]
}

#[derive(Clone, Copy, Debug)]
struct Light {
    cavity: f32,
    rise: f32,
    patch: f32,
    shadow: f32,
}

const WILD: Light = Light { cavity: 1.0, rise: 1.3, patch: 0.6, shadow: 1.0 };
const WORKED: Light = Light { cavity: 1.0, rise: 0.0, patch: 0.0, shadow: 1.0 };

const SUN: (f32, f32, f32) = (-0.5, 0.74, 0.45);

struct Grid {
    w: i32,
    d: i32,
    h: i32,
    mat: Vec<u8>,
    bias: Vec<i8>,
}

impl Grid {
    fn new(w: i32, d: i32, h: i32) -> Grid {
        let n = (w.max(1) * d.max(1) * h.max(1)) as usize;
        Grid { w: w.max(1), d: d.max(1), h: h.max(1), mat: vec![0; n], bias: vec![0; n] }
    }

    fn index(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        (x >= 0 && y >= 0 && z >= 0 && x < self.w && y < self.h && z < self.d).then(|| ((y * self.d + z) * self.w + x) as usize)
    }

    fn get(&self, x: i32, y: i32, z: i32) -> Option<Mat> {
        self.index(x, y, z).and_then(|i| Mat::of(self.mat[i]))
    }

    fn full(&self, x: i32, y: i32, z: i32) -> bool {
        self.get(x, y, z).is_some()
    }

    fn held(&self, x: i32, y: i32, z: i32) -> bool {
        y < 0 || self.full(x, y, z)
    }

    fn set(&mut self, x: i32, y: i32, z: i32, mat: Mat) {
        if let Some(i) = self.index(x, y, z) {
            self.mat[i] = mat as u8;
        }
    }

    fn clear(&mut self, x: i32, y: i32, z: i32) {
        if let Some(i) = self.index(x, y, z) {
            self.mat[i] = 0;
            self.bias[i] = 0;
        }
    }

    fn paint(&mut self, x: i32, y: i32, z: i32, mat: Mat) {
        if self.full(x, y, z) {
            self.set(x, y, z, mat);
        }
    }

    fn nudge(&mut self, x: i32, y: i32, z: i32, by: i8) {
        if let Some(i) = self.index(x, y, z) {
            self.bias[i] = self.bias[i].saturating_add(by);
        }
    }

    fn fill(&mut self, (x0, y0, z0): (i32, i32, i32), (x1, y1, z1): (i32, i32, i32), mat: Mat) {
        for y in y0..y1 {
            for z in z0..z1 {
                for x in x0..x1 {
                    self.set(x, y, z, mat);
                }
            }
        }
    }

    fn exposed(&self, x: i32, y: i32, z: i32) -> bool {
        self.full(x, y, z) && SIDES.iter().chain([(0, 1, 0)].iter()).any(|&(dx, dy, dz)| !self.full(x + dx, y + dy, z + dz))
    }

    fn open_top(&self, x: i32, y: i32, z: i32) -> bool {
        self.full(x, y, z) && !self.full(x, y + 1, z)
    }

    fn each(&self) -> impl Iterator<Item = (i32, i32, i32)> + use<> {
        let (w, d, h) = (self.w, self.d, self.h);
        (0..h).flat_map(move |y| (0..d).flat_map(move |z| (0..w).map(move |x| (x, y, z))))
    }

    fn enclosed(&self, x: i32, y: i32, z: i32) -> f32 {
        let mut held = 0;
        for dy in -2..=2 {
            for dz in -2..=2 {
                for dx in -2..=2 {
                    if (dx, dy, dz) != (0, 0, 0) && self.held(x + dx, y + dy, z + dz) {
                        held += 1;
                    }
                }
            }
        }
        held as f32 / 124.0
    }

    fn shadowed(&self, x: i32, y: i32, z: i32) -> bool {
        let (fx, fy, fz) = (x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5);
        let from = if !self.full(x, y + 1, z) {
            (fx, fy + 0.5, fz)
        } else if !self.full(x - 1, y, z) {
            (fx - 0.5, fy, fz)
        } else if !self.full(x, y, z + 1) {
            (fx, fy, fz + 0.5)
        } else {
            return false;
        };
        (1..=16).any(|k| {
            let t = k as f32 * 0.6;
            let p = ((from.0 + SUN.0 * t).floor() as i32, (from.1 + SUN.1 * t).floor() as i32, (from.2 + SUN.2 * t).floor() as i32);
            p != (x, y, z) && self.full(p.0, p.1, p.2)
        })
    }

    fn tone(&self, x: i32, y: i32, z: i32, top: i32, seed: u32, light: Light) -> u8 {
        let i = self.index(x, y, z).unwrap_or(0);
        if !self.exposed(x, y, z) {
            return 2;
        }
        let shut = self.enclosed(x, y, z);
        let sunward = !self.full(x - 1, y, z) || !self.full(x, y, z + 1);
        let cavity = if shut > 0.74 { -1.0 } else if shut < 0.3 && sunward { 1.0 } else { 0.0 };
        let rise = y as f32 / (top - 1).max(1) as f32 - 0.5;
        let rise = if rise < 0.0 { rise * 1.5 } else { rise * 0.6 };
        let patch = noise(seed ^ 0x5bd1_e995, x as f32, y as f32 * 1.5, z as f32, 6.0) - 0.5;
        let shadow = if self.shadowed(x, y, z) { 1.0 } else { 0.0 };
        let v = 2.0 + cavity * light.cavity + rise * light.rise + patch * light.patch - shadow * light.shadow + f32::from(self.bias[i]);
        (v + 0.5).floor().clamp(0.0, f32::from(TONES - 1)) as u8
    }

    fn bake(&self, name: &str, stone: Stone, seed: u32, light: Light) -> Stack {
        let mut out = Stack::new(name, self.w as usize, self.d as usize, self.h as usize);
        let top = (0..self.h).rev().find(|&y| (0..self.d).any(|z| (0..self.w).any(|x| self.full(x, y, z)))).map_or(1, |y| y + 1);
        let mut used = [false; MATS.len()];
        for (x, y, z) in self.each() {
            if let Some(mat) = self.get(x, y, z) {
                used[mat as usize - 1] = true;
                out.set(x as usize, y as usize, z as usize, letter(mat, self.tone(x, y, z, top, seed, light)));
            }
        }
        for mat in MATS.iter().copied().filter(|m| used[*m as usize - 1]) {
            let (m, at) = master(stone, mat);
            for t in 0..TONES {
                out.set_ramp(letter(mat, t), lookup(m, at + i32::from(t) - 1));
            }
        }
        out
    }
}

const SIDES: [(i32, i32, i32); 4] = [(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1)];

pub fn outcrop(stone: Stone, seed: u32) -> Stack {
    let s = mix(seed ^ salt(stone));
    let mut g = match stone {
        Stone::Limestone => limestone_tor(s),
        Stone::Granite => granite_tor(s),
        Stone::Sandstone => sandstone_butte(s),
        Stone::Slate => slate_plates(s),
        Stone::Basalt => basalt_columns(s),
    };
    let (moss, lichens) = match stone {
        Stone::Limestone => (0.5, 4),
        Stone::Granite => (0.56, 5),
        Stone::Sandstone => (0.66, 3),
        Stone::Slate => (0.56, 4),
        Stone::Basalt => (0.54, 4),
    };
    weather(&mut g, s, moss, lichens);
    foot(&mut g, s);
    g.bake(&format!("{}-outcrop", stone.name()), stone, s, WILD)
}

fn squircle(dx: f32, dz: f32) -> f32 {
    let (a, b) = (dx * dx, dz * dz);
    0.5 * (a + b) + 0.5 * (a * a + b * b).sqrt()
}

fn limestone_tor(seed: u32) -> Grid {
    let mut d = Dice::new(seed, 1);
    let (w, dp, h) = (d.range(20, 24), d.range(15, 18), d.range(10, 13));
    let mut g = Grid::new(w, dp, h);
    let (fw, fd, fh) = (w as f32, dp as f32, h as f32);
    let mut beds = Vec::new();
    let mut y = 0;
    let mut k = 0;
    while y < h {
        let t = d.range(2, 3).min(h - y);
        let reach = 1.0 - 0.11 * k as f32 + d.between(-0.04, 0.04);
        beds.push((y, y + t, reach, d.between(-0.9, 0.9), d.between(-0.6, 0.6)));
        y += t;
        k += 1;
    }
    let masses = [
        (fw * 0.44 + d.between(-1.0, 1.0), fd * 0.46, fw * 0.36, fd * 0.36, fh),
        (fw * 0.70 + d.between(-1.0, 0.5), fd * 0.56, fw * 0.24, fd * 0.3, fh * d.between(0.5, 0.65)),
        (fw * 0.25 + d.between(-0.5, 0.5), fd * 0.62, fw * 0.17, fd * 0.24, fh * d.between(0.25, 0.4)),
    ];
    for (x, y, z) in g.each() {
        let Some(&(_, b1, reach, ox, oz)) = beds.iter().find(|b| b.0 <= y && y < b.1) else { continue };
        let lip = if y == b1 - 1 { 0.9 } else { 1.0 };
        let n = noise(seed, x as f32, y as f32, z as f32, 5.0) - 0.5;
        let inside = masses.iter().any(|&(cx, cz, rx, rz, mh)| {
            let dx = (x as f32 + 0.5 - cx - ox) / (rx * reach);
            let dz = (z as f32 + 0.5 - cz - oz) / (rz * reach);
            (y as f32) < mh && squircle(dx, dz) <= lip * (1.0 + 0.22 * n)
        });
        if inside {
            g.set(x, y, z, Mat::Rock);
        }
    }
    for &(y0, ..) in beds.iter().skip(1) {
        for z in 0..dp {
            for x in 0..w {
                if g.full(x, y0, z) && SIDES.iter().any(|&(dx, _, dz)| !g.full(x + dx, y0, z + dz)) {
                    g.nudge(x, y0, z, -1);
                }
            }
        }
    }
    let n = beds.len();
    if n > 2 {
        let pick = beds[d.range(1, n as i32 - 2) as usize];
        let mat = if d.chance(0.5) { Mat::Vein } else { Mat::Fleck };
        for (x, y, z) in g.each().filter(|&(_, y, _)| y >= pick.0 && y < pick.1) {
            g.paint(x, y, z, mat);
        }
    }
    for _ in 0..d.range(1, 2) {
        let along_x = d.chance(0.5);
        let at = if along_x { d.range(dp / 3, dp * 2 / 3) } else { d.range(w * 2 / 5, w * 3 / 5) };
        let from = beds[(n / 2).max(1).min(n - 1)].0;
        for y in from..h {
            for i in 0..w.max(dp) {
                let (x, z) = if along_x { (i, at) } else { (at, i) };
                g.clear(x, y, z);
            }
        }
    }
    g
}

fn granite_tor(seed: u32) -> Grid {
    let mut d = Dice::new(seed, 2);
    let (w, dp, h) = (d.range(20, 24), d.range(15, 18), d.range(12, 15));
    let mut g = Grid::new(w, dp, h);
    let mut owner = vec![0u8; (w * dp * h) as usize];
    let mut cushions: Vec<[f32; 6]> = Vec::new();
    let (fw, fd) = (w as f32, dp as f32);
    let n_base = d.range(2, 3);
    let span = fw - 4.0;
    for i in 0..n_base {
        let rx = span / n_base as f32 / 2.0 + d.between(0.6, 1.4);
        let cx = 2.0 + span * (i as f32 + 0.5) / n_base as f32 + d.between(-0.5, 0.5);
        cushions.push([cx, 0.0, fd * 0.5 + d.between(-1.2, 1.2), rx, d.between(2.6, 3.2), fd * d.between(0.32, 0.4)]);
    }
    let base_top = cushions.iter().map(|c| 2.0 * c[4]).fold(0.0, f32::max) - 0.8;
    let n_mid = d.range(1, 2);
    for i in 0..n_mid {
        let cx = fw * (0.36 + 0.28 * i as f32 / n_mid.max(1) as f32) + d.between(-1.5, 1.5);
        cushions.push([cx, base_top, fd * 0.48 + d.between(-1.0, 1.0), d.between(3.8, 5.0), d.between(2.0, 2.5), fd * d.between(0.24, 0.3)]);
    }
    let mid_top = base_top + 2.0 * cushions.last().map_or(2.0, |c| c[4]) - 0.6;
    if mid_top + 3.0 < h as f32 {
        cushions.push([fw * d.between(0.4, 0.58), mid_top, fd * 0.46 + d.between(-0.8, 0.8), d.between(2.6, 3.2), d.between(1.5, 1.9), d.between(2.4, 3.0)]);
    }
    for (x, y, z) in g.each() {
        let n = noise(seed, x as f32, y as f32, z as f32, 4.0) - 0.5;
        for (k, c) in cushions.iter().enumerate() {
            let dx = (x as f32 + 0.5 - c[0]) / c[3];
            let dy = (y as f32 + 0.5 - c[1] - c[4]) / c[4];
            let dz = (z as f32 + 0.5 - c[2]) / c[5];
            let (a, b, e) = (dx * dx, dy * dy, dz * dz);
            if 0.3 * (a + b + e) + 0.7 * (a * a + b * b + e * e) <= 1.0 + 0.22 * n {
                g.set(x, y, z, Mat::Rock);
                owner[((y * dp + z) * w + x) as usize] = k as u8 + 1;
                break;
            }
        }
    }
    let own = |x: i32, y: i32, z: i32| if x < 0 || y < 0 || z < 0 || x >= w || y >= h || z >= dp { 0 } else { owner[((y * dp + z) * w + x) as usize] };
    let joints: Vec<(i32, i32, i32)> = g
        .each()
        .filter(|&(x, y, z)| {
            let o = own(x, y, z);
            o != 0
                && g.exposed(x, y, z)
                && [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)].iter().any(|&(dx, dy, dz)| {
                    let p = own(x + dx, y + dy, z + dz);
                    p != 0 && p < o
                })
        })
        .collect();
    for (x, y, z) in joints {
        g.set(x, y, z, Mat::Crack);
    }
    speckle(&mut g, &mut d, Mat::Fleck, 15, 3);
    speckle(&mut g, &mut d, Mat::Vein, 7, 2);
    g
}

fn speckle(g: &mut Grid, d: &mut Dice, mat: Mat, count: usize, size: i32) {
    let skin: Vec<(i32, i32, i32)> = g.each().filter(|&(x, y, z)| g.exposed(x, y, z) && g.get(x, y, z) == Some(Mat::Rock)).collect();
    if skin.is_empty() {
        return;
    }
    for _ in 0..count {
        let (mut x, mut y, mut z) = skin[d.next() as usize % skin.len()];
        for _ in 0..d.range(2, size.max(2)) {
            if g.get(x, y, z) == Some(Mat::Rock) {
                g.set(x, y, z, mat);
            }
            let steps = [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)];
            let (dx, dy, dz) = steps[d.next() as usize % steps.len()];
            if g.exposed(x + dx, y + dy, z + dz) {
                (x, y, z) = (x + dx, y + dy, z + dz);
            }
        }
    }
}

fn sandstone_butte(seed: u32) -> Grid {
    let mut d = Dice::new(seed, 3);
    let (w, dp, h) = (d.range(20, 24), d.range(14, 17), d.range(11, 14));
    let mut g = Grid::new(w, dp, h);
    let mut bands = Vec::new();
    let mut y = 0;
    let mut hard = d.chance(0.5);
    while y < h + 2 {
        let t = if hard { d.range(2, 3) } else { d.range(1, 2) };
        bands.push((y, hard, !hard && d.chance(0.35)));
        y += t;
        hard = !hard;
    }
    let (fw, fd, fh) = (w as f32, dp as f32, h as f32);
    let mut soft = Vec::new();
    let left = d.chance(0.5);
    let (bx, px) = if left { (fw * 0.6, fw * 0.2) } else { (fw * 0.4, fw * 0.8) };
    let masses = [
        (bx + d.between(-0.8, 0.8), fd * 0.44, fw * 0.28, fd * 0.33, fh * d.between(0.78, 0.9)),
        (px, fd * 0.4 + d.between(-1.0, 1.0), 2.7, 2.6, fh),
        (fw * 0.5, fd * 0.7, fw * 0.36, fd * 0.2, fh * 0.28),
    ];
    for (x, y, z) in g.each() {
        let wave = ((noise(seed ^ 0x33, x as f32, 0.0, z as f32, 7.0) - 0.5) * 2.0).round() as i32;
        let band = bands.iter().rev().find(|b| b.0 <= y + wave).copied().unwrap_or((0, true, false));
        let reach = if band.1 { 1.08 } else { 0.86 };
        let n = noise(seed, x as f32, y as f32 * 2.0, z as f32, 5.0) - 0.5;
        let inside = masses.iter().any(|&(cx, cz, rx, rz, mh)| {
            let t = (y as f32 + 0.5) / mh;
            let dx = (x as f32 + 0.5 - cx) / (rx * reach);
            let dz = (z as f32 + 0.5 - cz) / (rz * reach);
            let t5 = t * t * t * t * t;
            t < 1.0 && squircle(dx, dz) <= (1.0 - t5 * t5) * (1.0 + 0.14 * n)
        });
        if inside {
            g.set(x, y, z, if band.2 { Mat::Fleck } else if band.1 { Mat::Vein } else { Mat::Rock });
            if !band.1 {
                soft.push((x, y, z));
            }
        }
    }
    for _ in 0..d.range(1, 3) {
        let (cx, cy) = (d.between(fw * 0.25, fw * 0.75), d.between(3.5, fh * 0.6));
        let r = d.between(1.5, 2.2);
        let mut gone = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let Some(face) = (0..dp).rev().find(|&zz| g.full(x, y, zz)) else { continue };
                let (along, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let reach = r * r - along * along - dy * dy * 1.6;
                if reach > 0.0 {
                    let depth = (reach / r).min(r * 0.8) as i32;
                    for z in (face - depth)..=face {
                        gone.push((x, y, z));
                    }
                }
            }
        }
        for (x, y, z) in gone {
            g.clear(x, y, z);
        }
    }
    for _ in 0..2 {
        let caps: Vec<(i32, i32, i32)> = g
            .each()
            .filter(|&(x, y, z)| {
                g.open_top(x, y, z) && g.full(x, y - 1, z) && (-2..=2).flat_map(|dz| (-2..=2).map(move |dx| (dx, dz))).filter(|&(dx, dz)| g.full(x + dx, y, z + dz)).count() < 10
            })
            .collect();
        for (x, y, z) in caps {
            g.clear(x, y, z);
        }
    }
    for (x, y, z) in soft {
        if g.full(x, y, z) && !g.open_top(x, y, z) && SIDES.iter().any(|&(dx, _, dz)| !g.full(x + dx, y, z + dz)) {
            g.nudge(x, y, z, -1);
        }
    }
    let crust: Vec<(i32, i32, i32)> = g.each().filter(|&(x, y, z)| g.open_top(x, y, z)).collect();
    for (x, y, z) in crust {
        g.set(x, y, z, Mat::Vein);
        if let Some(i) = g.index(x, y, z) {
            g.bias[i] = 0;
        }
    }
    g
}

fn slate_plates(seed: u32) -> Grid {
    let mut d = Dice::new(seed, 4);
    let (w, dp, h) = (d.range(20, 24), d.range(13, 16), d.range(12, 14));
    let mut g = Grid::new(w, dp, h);
    let (fw, fd, fh) = (w as f32, dp as f32, h as f32);
    let thick = 4;
    let plates = (2 * w + h) / thick + 2;
    let mut shape = Vec::new();
    let mut tall = 0.5f32;
    let mut packet = 0;
    let mut left = 0;
    for _ in 0..plates {
        if left == 0 {
            packet += 1;
            left = d.range(2, 3);
        }
        left -= 1;
        tall = (tall + d.between(-1.8, 1.8)).clamp(-2.0, 1.5);
        let front = if d.chance(0.25) { d.range(-1, 0) } else { 0 };
        let back = 0;
        shape.push((tall, front, back, packet));
    }
    let odd: Vec<bool> = (0..=packet).map(|_| d.chance(0.25)).collect();
    for (x, y, z) in g.each() {
        let q = 2 * x - y + h;
        let p = (q / thick) as usize;
        let Some(&(tall, front, back, packet)) = shape.get(p) else { continue };
        let qm = (p as i32 * thick) as f32 + thick as f32 * 0.5 - h as f32;
        let mid_x = (qm + fh * 0.5) * 0.5;
        let u = (mid_x - fw * 0.47) / (fw * 0.44);
        if u.abs() >= 1.0 {
            continue;
        }
        let zc = fd * 0.5;
        let half = fd * 0.38 * (1.0 - u * u * 0.3);
        let (zb, zf) = (zc - half - back as f32, zc + half + front as f32);
        let zz = z as f32 + 0.5;
        if zz < zb || zz > zf {
            continue;
        }
        let tip = (fh - 1.0) * (1.0 - u * u * 0.75) + tall - (zz - zb) / (zf - zb).max(1.0) * 2.0;
        if (x as f32 + 0.5) + 2.0 * (y as f32 + 0.5) <= qm * 0.5 + 2.5 * tip {
            let first = p == 0 || shape[p - 1].3 != packet;
            let parting = first && q % thick <= 1;
            g.set(x, y, z, if parting { Mat::Crack } else if odd[packet] { Mat::Vein } else { Mat::Rock });
        }
    }
    for _ in 0..d.range(1, 2) {
        let (sw, sd) = (d.range(3, 5), d.range(2, 3));
        let x0 = d.range(1, w - sw - 1);
        let z0 = dp - sd - d.range(0, 1);
        if (x0..x0 + sw).all(|x| (z0..z0 + sd).all(|z| !g.full(x, 0, z) && !g.full(x, 0, z - 1))) {
            g.fill((x0, 0, z0), (x0 + sw, 1, z0 + sd), Mat::Fleck);
        }
    }
    g
}

fn basalt_columns(seed: u32) -> Grid {
    let mut d = Dice::new(seed, 5);
    let (w, dp, h) = (d.range(20, 24), d.range(15, 18), d.range(12, 15));
    let mut g = Grid::new(w, dp, h);
    let (fw, fd, fh) = (w as f32, dp as f32, h as f32);
    let (sx, sz) = (5.0f32, 4.33f32);
    let mut cols: Vec<(f32, f32, i32)> = Vec::new();
    let rows = (fd / sz) as i32 + 2;
    let per = (fw / sx) as i32 + 2;
    let (hx, hz) = (d.between(0.25, 0.45), d.between(0.15, 0.3));
    for j in -1..rows {
        for i in -1..per {
            let cx = i as f32 * sx + if j % 2 == 0 { 0.0 } else { sx * 0.5 } + d.between(0.5, 1.5);
            let cz = j as f32 * sz + 1.5;
            let u = (cx - fw * hx) / (fw * 0.6);
            let v = (cz - fd * hz) / (fd * 0.8);
            let fall = (u * u + v * v).min(1.2);
            let tall = (fh * (1.0 - fall * 0.85)).round() as i32 + d.range(-2, 1);
            cols.push((cx, cz, tall.max(1)));
        }
    }
    let foot = |x: f32, z: f32| {
        let u = (x - fw * 0.5) / (fw * 0.47);
        let v = (z - fd * 0.5) / (fd * 0.45);
        squircle(u, v) <= 1.0
    };
    for (x, y, z) in g.each() {
        let (px, pz) = (x as f32 + 0.5, z as f32 + 0.5);
        if !foot(px, pz) {
            continue;
        }
        let mut best = (f32::MAX, 0usize);
        let mut second = (f32::MAX, 0usize);
        for (k, c) in cols.iter().enumerate() {
            let (dx, dz) = (px - c.0, (pz - c.1) * 1.15);
            let dd = dx * dx + dz * dz;
            if dd < best.0 {
                second = best;
                best = (dd, k);
            } else if dd < second.0 {
                second = (dd, k);
            }
        }
        let tall = cols[best.1].2;
        let seam = second.0.sqrt() - best.0.sqrt() < 0.6 && cols[second.1].2 >= tall;
        if y < tall.min(h) {
            g.set(x, y, z, if seam { Mat::Crack } else { Mat::Rock });
        }
    }
    g
}

fn weather(g: &mut Grid, seed: u32, moss: f32, lichens: usize) {
    let mut d = Dice::new(seed, 9);
    let mut mossy = Vec::new();
    for (x, y, z) in g.each() {
        let Some(m) = g.get(x, y, z) else { continue };
        if !m.stone() || !g.open_top(x, y, z) {
            continue;
        }
        let n = noise(seed ^ 0x9a1, x as f32, y as f32, z as f32, 3.0);
        let hollow = g.enclosed(x, y, z) > 0.66;
        let north = y <= 1 && (z as f32) < g.d as f32 * 0.45;
        if (hollow && n > moss) || (north && n > moss + 0.06) {
            mossy.push((x, y, z));
        }
    }
    for (x, y, z) in mossy {
        g.set(x, y, z, Mat::Moss);
    }
    let skin: Vec<(i32, i32, i32)> = g
        .each()
        .filter(|&(x, y, z)| {
            g.get(x, y, z).is_some_and(Mat::stone) && y >= g.h / 3 && (g.open_top(x, y, z) || !g.full(x - 1, y, z) || !g.full(x, y, z + 1))
        })
        .collect();
    if skin.is_empty() {
        return;
    }
    for _ in 0..lichens {
        let (x, y, z) = skin[d.next() as usize % skin.len()];
        for (dx, dy, dz) in [(0, 0, 0), (1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, 1, 0), (0, -1, 0)] {
            let (px, py, pz) = (x + dx, y + dy, z + dz);
            let heart = (dx, dy, dz) == (0, 0, 0);
            let grows = heart || d.chance(0.35);
            if grows && g.get(px, py, pz).is_some_and(Mat::stone) && g.exposed(px, py, pz) {
                g.set(px, py, pz, if heart { Mat::Rosette } else { Mat::Lichen });
            }
        }
    }
}

fn foot(g: &mut Grid, seed: u32) {
    let mut d = Dice::new(seed, 10);
    let mut ring = Vec::new();
    for z in 0..g.d {
        for x in 0..g.w {
            if !g.full(x, 0, z) && SIDES.iter().any(|&(dx, _, dz)| g.get(x + dx, 0, z + dz).is_some_and(Mat::stone)) {
                ring.push((x, z));
            }
        }
    }
    if ring.is_empty() {
        return;
    }
    let mut tufts: Vec<(i32, i32)> = Vec::new();
    for _ in 0..40 {
        if tufts.len() >= 7 {
            break;
        }
        let (x, z) = ring[d.next() as usize % ring.len()];
        if tufts.iter().any(|&(tx, tz)| (tx - x).abs() <= 2 && (tz - z).abs() <= 2) {
            continue;
        }
        tufts.push((x, z));
        g.set(x, 0, z, Mat::Grass);
        if d.chance(0.6) {
            g.set(x, 1, z, Mat::Grass);
        }
        let (dx, _, dz) = SIDES[d.next() as usize % 4];
        if !g.full(x + dx, 0, z + dz) {
            g.set(x + dx, 0, z + dz, Mat::Grass);
        }
    }
    let lit: Vec<(i32, i32)> = ring
        .iter()
        .copied()
        .filter(|&(x, z)| (x as f32) < g.w as f32 * 0.5 && z as f32 > g.d as f32 * 0.55 && !g.full(x, 1, z))
        .collect();
    if !lit.is_empty() {
        let (x, z) = lit[d.next() as usize % lit.len()];
        fern(g, x, z);
    }
    for _ in 0..d.range(1, 2) {
        let (x, z) = ring[d.next() as usize % ring.len()];
        let (dx, _, dz) = SIDES[d.next() as usize % 4];
        if !g.full(x + dx, 0, z + dz) && g.index(x + dx, 0, z + dz).is_some() {
            g.set(x + dx, 0, z + dz, Mat::Fleck);
        }
    }
}

fn fern(g: &mut Grid, x: i32, z: i32) {
    for (dx, dy, dz) in [(0, 0, 0), (0, 1, 0), (1, 1, 0), (-1, 1, 0), (0, 1, 1), (0, 2, 0), (2, 0, 0), (-2, 0, 0), (0, 0, 2), (1, 1, 1), (-1, 1, 1)] {
        if !g.full(x + dx, dy, z + dz) {
            g.set(x + dx, dy, z + dz, Mat::Fern);
        }
    }
}

const ROUGH: Light = Light { cavity: 1.0, rise: 0.0, patch: 0.7, shadow: 1.0 };

pub fn quarry_face(stone: Stone, seed: u32) -> Stack {
    let s = mix(seed ^ salt(stone) ^ 0x0a);
    let mut d = Dice::new(s, 11);
    let (w, dp, h) = (d.range(21, 24), d.range(15, 17), d.range(12, 14));
    let mut g = Grid::new(w, dp, h);
    let (fw, fd, fh) = (w as f32, dp as f32, h as f32);
    for (x, y, z) in g.each() {
        let u = (x as f32 + 0.5 - fw * 0.5) / (fw * 0.5);
        let v = (z as f32 + 0.5) / fd;
        let n = noise(s, x as f32, 0.0, z as f32, 4.0) - 0.5;
        let crown = fh * (1.0 - u * u * u * u * 0.6) * (1.0 - v * v * 0.75) + n * 2.5;
        if squircle(u * 1.02, (v - 0.5) * 2.05) <= 1.0 && (y as f32) < crown {
            g.set(x, y, z, Mat::Rock);
        }
    }
    let (x0, x1) = (d.range(3, 4), w - d.range(3, 4));
    let low = d.range(1, 2);
    let mid = low + d.range(4, 5);
    let (z_low, z_mid) = ((fd * 0.62) as i32, (fd * 0.34) as i32);
    for (x, y, z) in g.each() {
        if x < x0 || x >= x1 || !g.full(x, y, z) {
            continue;
        }
        let floor = if z >= z_low { low } else if z >= z_mid { mid } else { continue };
        if y >= floor {
            g.clear(x, y, z);
        }
    }
    let fresh: Vec<(i32, i32, i32)> = g
        .each()
        .filter(|&(x, y, z)| {
            g.full(x, y, z)
                && [(0, 1, 0), (0, 0, 1), (1, 0, 0), (-1, 0, 0)].iter().any(|&(dx, dy, dz)| {
                    let (px, py, pz) = (x + dx, y + dy, z + dz);
                    px >= x0 && px < x1 && pz >= z_mid && py < h && !g.full(px, py, pz) && py >= low
                })
        })
        .collect();
    for (x, y, z) in fresh {
        g.set(x, y, z, Mat::Fresh);
    }
    for (face_z, top, foot) in [(z_mid - 1, (fh * 0.9) as i32, mid), (z_low - 1, mid, low)] {
        for x in (x0 + 1..x1 - 1).step_by(3) {
            let crown = (foot..h).rev().find(|&y| g.full(x, y, face_z)).unwrap_or(foot);
            for y in (crown - 2).max(foot)..=crown.min(top) {
                if g.full(x, y, face_z) && !g.full(x, y, face_z + 1) {
                    g.set(x, y, face_z, Mat::Crack);
                }
            }
        }
    }
    let bw = d.range(5, 6);
    let bx = d.range(x0 + 1, (x1 - bw - 1).max(x0 + 1));
    let bh = d.range(3, 4);
    g.fill((bx, low, z_low), (bx + bw, low + bh, z_low + 4), Mat::Fresh);
    for x in bx..bx + bw {
        for y in low + 1..low + bh {
            g.clear(x, y, z_low);
        }
        g.set(x, low, z_low, Mat::Crack);
    }
    for x in (bx + 1..bx + bw).step_by(2) {
        g.set(x, low + bh - 1, z_low, Mat::Iron);
        g.set(x, low + bh, z_low, Mat::Iron);
    }
    for _ in 0..d.range(4, 7) {
        let (x, z) = (d.range(x0, x1 - 1), d.range(z_low, dp - 1));
        let y = (0..h).find(|&y| !g.full(x, y, z)).unwrap_or(h);
        if y <= low + 1 {
            g.set(x, y, z, Mat::Fresh);
        }
    }
    weather_crown(&mut g, s);
    foot(&mut g, s);
    g.bake(&format!("{}-quarry", stone.name()), stone, s, WILD)
}

fn weather_crown(g: &mut Grid, seed: u32) {
    let mut d = Dice::new(seed, 12);
    let tops: Vec<(i32, i32, i32)> = g.each().filter(|&(x, y, z)| g.get(x, y, z) == Some(Mat::Rock) && g.open_top(x, y, z)).collect();
    for &(x, y, z) in &tops {
        if noise(seed ^ 0x9a1, x as f32, y as f32, z as f32, 3.0) > 0.66 {
            g.set(x, y, z, Mat::Moss);
        }
    }
    for _ in 0..3 {
        if tops.is_empty() {
            break;
        }
        let (x, y, z) = tops[d.next() as usize % tops.len()];
        if g.get(x, y, z) == Some(Mat::Rock) {
            g.set(x, y, z, Mat::Rosette);
            for (dx, dz) in [(1, 0), (0, 1)] {
                if g.get(x + dx, y, z + dz) == Some(Mat::Rock) && g.open_top(x + dx, y, z + dz) {
                    g.set(x + dx, y, z + dz, Mat::Lichen);
                }
            }
        }
    }
}

pub fn rough_block(stone: Stone, seed: u32) -> Stack {
    let s = mix(seed ^ salt(stone) ^ 0x0b);
    let mut g = Grid::new(10, 8, 6);
    rough(&mut g, s, (2, 0, 2), (6, 4, 4), Mat::Fresh);
    let mut d = Dice::new(s, 13);
    for _ in 0..d.range(2, 3) {
        let (dx, _, dz) = SIDES[d.next() as usize % 4];
        let (x, z) = (5 + dx * 4 + d.range(-2, 2) * dz.abs(), 4 + dz * 3 + d.range(-2, 2) * dx.abs());
        if !g.full(x, 0, z) {
            g.set(x, 0, z, Mat::Fresh);
        }
    }
    g.bake(&format!("{}-rough", stone.name()), stone, s, ROUGH)
}

fn rough(g: &mut Grid, seed: u32, at: (i32, i32, i32), size: (i32, i32, i32), mat: Mat) {
    let (ax, ay, az) = at;
    let (sw, sh, sd) = size;
    g.fill(at, (ax + sw, ay + sh, az + sd), mat);
    let mut d = Dice::new(seed, 14);
    for &(cx, cz) in &[(ax, az), (ax + sw - 1, az), (ax, az + sd - 1), (ax + sw - 1, az + sd - 1)] {
        if d.chance(0.75) {
            g.clear(cx, ay + sh - 1, cz);
        }
        if d.chance(0.35) {
            g.clear(cx, ay, cz);
        }
    }
    for _ in 0..d.range(1, 2) {
        let along_x = d.chance(0.5);
        let side = if d.chance(0.5) { 0 } else { 1 };
        let run = d.range(2, 3);
        let from = if along_x { d.range(ax + 1, ax + sw - run - 1) } else { d.range(az + 1, az + sd - run - 1) };
        for i in from..from + run {
            let (x, z) = if along_x { (i, az + side * (sd - 1)) } else { (ax + side * (sw - 1), i) };
            g.clear(x, ay + sh - 1, z);
        }
    }
    let skin: Vec<(i32, i32, i32, i32, i32, i32)> = g
        .each()
        .filter(|&(x, y, z)| g.get(x, y, z) == Some(mat) && y >= ay && y < ay + sh)
        .flat_map(|(x, y, z)| [(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, 1, 0)].into_iter().map(move |(dx, dy, dz)| (x, y, z, dx, dy, dz)))
        .filter(|&(x, y, z, dx, dy, dz)| !g.full(x + dx, y + dy, z + dz) && y + dy < ay + sh + 1 && y + dy > ay)
        .collect();
    for (x, y, z, dx, dy, dz) in skin {
        let edge = [(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, 1, 0)]
            .iter()
            .filter(|&&(ex, ey, ez)| (ex, ey, ez) != (dx, dy, dz))
            .any(|&(ex, ey, ez)| !g.full(x + ex, y + ey, z + ez));
        if !edge && noise(seed ^ 0x2b, (x + dx) as f32, (y + dy) as f32, (z + dz) as f32, 2.0) > 0.7 {
            g.set(x + dx, y + dy, z + dz, mat);
        }
    }
}

pub fn ashlar(stone: Stone, seed: u32) -> Stack {
    let s = mix(seed ^ salt(stone) ^ 0x0c);
    let mut g = Grid::new(6, 4, 4);
    dress(&mut g, (0, 0, 0), (6, 4, 4));
    g.bake(&format!("{}-ashlar", stone.name()), stone, s, WORKED)
}

fn dress(g: &mut Grid, at: (i32, i32, i32), size: (i32, i32, i32)) {
    let (ax, ay, az) = at;
    let (sw, sh, sd) = size;
    for y in ay..ay + sh {
        for z in az..az + sd {
            for x in ax..ax + sw {
                let ends = [x == ax || x == ax + sw - 1, y == ay || y == ay + sh - 1, z == az || z == az + sd - 1];
                let on = ends.iter().filter(|&&e| e).count();
                if on >= 2 {
                    g.set(x, y, z, Mat::Margin);
                } else {
                    g.set(x, y, z, Mat::Fresh);
                    let stroke = if ends[1] { (z - az) % 2 == 1 } else if ends[2] { (x - ax) % 2 == 1 } else { (z - az) % 2 == 1 };
                    if on == 1 && stroke {
                        g.nudge(x, y, z, -1);
                    }
                }
            }
        }
    }
}

pub fn bricks(stone: Stone, seed: u32) -> Stack {
    let s = mix(seed ^ salt(stone) ^ 0x0d);
    let mut d = Dice::new(s, 15);
    let (w, dp) = (11, 8);
    let courses = d.range(2, 3);
    let mut g = Grid::new(w, dp, 2 + courses * 2);
    pallet(&mut g, w, dp);
    for c in 0..courses {
        let y = 2 + c * 2;
        let top = c == courses - 1;
        let (bw, bd) = if c % 2 == 0 { (3, 2) } else { (2, 3) };
        let z0 = if c % 2 == 0 { 0 } else { (dp - (2 * bd + 1)) / 2 };
        let across = ((w + 1) / (bw + 1)) * (bw + 1) - 1;
        let deep = ((dp - z0 + 1) / (bd + 1)) * (bd + 1) - 1;
        g.fill((0, y, z0), (across, y + 1, z0 + deep), Mat::Crack);
        for bz in (z0..=dp - bd).step_by((bd + 1) as usize) {
            for bx in (0..=w - bw).step_by((bw + 1) as usize) {
                if top && d.chance(0.2) {
                    continue;
                }
                g.fill((bx, y, bz), (bx + bw, y + 2, bz + bd), Mat::Fresh);
                let shade = match hash(s, bx, y, bz) % 6 {
                    0 => -1,
                    1 => 1,
                    _ => 0,
                };
                for yy in y..y + 2 {
                    for zz in bz..bz + bd {
                        for xx in bx..bx + bw {
                            g.nudge(xx, yy, zz, shade);
                        }
                    }
                }
            }
        }
    }
    g.bake(&format!("{}-bricks", stone.name()), stone, s, WORKED)
}

fn pallet(g: &mut Grid, w: i32, d: i32) {
    for z in [0, d / 2, d - 1] {
        for x in 0..w {
            g.set(x, 0, z, Mat::Wood);
            g.nudge(x, 0, z, -1);
        }
    }
    for x in 0..w {
        let seam = x % 3 == 2;
        for z in 0..d {
            g.set(x, 1, z, Mat::Wood);
            if seam {
                g.nudge(x, 1, z, -1);
            }
        }
    }
}

pub fn rubble(stone: Stone, seed: u32) -> Stack {
    let s = mix(seed ^ salt(stone) ^ 0x0e);
    let mut d = Dice::new(s, 16);
    let (w, dp, h) = (12, 10, 6);
    let mut g = Grid::new(w, dp, h);
    let (cx, cz) = (w as f32 * 0.5, dp as f32 * 0.5);
    for i in 0..d.range(22, 26) {
        let (sw, sd, sh) = match (stone, i < 8) {
            (Stone::Slate, true) => (d.range(2, 4), d.range(2, 3), 1),
            (Stone::Slate, false) => (d.range(1, 3), d.range(1, 2), 1),
            (_, true) => (d.range(2, 3), d.range(2, 3), d.range(1, 2)),
            (_, false) => (d.range(1, 2), d.range(1, 2), 1),
        };
        let spread = (3.8 - i as f32 * 0.08).max(1.8);
        let x = (cx + (d.f() + d.f() - 1.0) * spread - sw as f32 * 0.5).round() as i32;
        let z = (cz + (d.f() + d.f() - 1.0) * spread * 0.8 - sd as f32 * 0.5).round() as i32;
        let x = x.clamp(1, w - sw - 1);
        let z = z.clamp(1, dp - sd - 1);
        let rest = (x..x + sw).flat_map(|xx| (z..z + sd).map(move |zz| (xx, zz))).map(|(xx, zz)| (0..h).find(|&y| !g.full(xx, y, zz)).unwrap_or(h)).max().unwrap_or(0);
        if rest >= 4 || rest + sh > h {
            continue;
        }
        let mat = if d.chance(0.3) { Mat::Rock } else { Mat::Fresh };
        g.fill((x, rest, z), (x + sw, rest + sh, z + sd), mat);
        if sw > 1 && sd > 1 && d.chance(0.6) {
            g.clear(x + (sw - 1) * d.range(0, 1), rest + sh - 1, z + (sd - 1) * d.range(0, 1));
        }
        let shade = d.range(-1, 1) as i8;
        for yy in rest..rest + sh {
            for zz in z..z + sd {
                for xx in x..x + sw {
                    g.nudge(xx, yy, zz, shade);
                }
            }
        }
    }
    for _ in 0..d.range(12, 16) {
        let (x, z) = (d.range(0, w - 1), d.range(0, dp - 1));
        let (u, v) = ((x as f32 + 0.5 - cx) / cx, (z as f32 + 0.5 - cz) / cz);
        if u * u + v * v > 0.3 && u * u + v * v < 0.9 && !g.full(x, 0, z) {
            g.set(x, 0, z, Mat::Fresh);
        }
    }
    g.bake(&format!("{}-rubble", stone.name()), stone, s, ROUGH)
}

pub fn wall(stone: Stone, seed: u32) -> Stack {
    let s = mix(seed ^ salt(stone) ^ 0x0f);
    let mut d = Dice::new(s, 17);
    let (len, course, mortar) = match stone {
        Stone::Limestone => (5, 2, true),
        Stone::Granite => (4, 2, true),
        Stone::Sandstone => (4, 2, true),
        Stone::Slate => (5, 1, false),
        Stone::Basalt => (3, 2, true),
    };
    let joint = if mortar { Mat::Mortar } else { Mat::Crack };
    let (w, dp, h) = (16, 5, 10);
    let mut g = Grid::new(w, dp, h);
    g.fill((0, 0, 0), (w, 1, dp), Mat::Fresh);
    for (x, _, z) in g.each().filter(|&(_, y, _)| y == 0) {
        if x % 6 == 5 {
            g.set(x, 0, z, joint);
        } else {
            g.nudge(x, 0, z, -1);
        }
    }
    let unit = len + i32::from(mortar);
    let step = course + i32::from(mortar);
    let rows = (h - 2) / step;
    let (racked, back) = if course == 1 { (4, 2) } else { (2, len / 2 + 1) };
    let end_of = |r: i32| w - (r + racked - rows).max(0) * back;
    for r in 0..rows {
        let y = 1 + r * step;
        let end = end_of(r);
        let offset = if r % 2 == 0 { 0 } else { unit / 2 + 1 };
        for x in 0..end {
            let k = (x + offset) % unit;
            let head = if mortar { k == len } else { k == 0 && x > 0 };
            let brick = (x + offset) / unit;
            let shade = match hash(s, brick, r, 0) % 5 {
                0 => -1,
                1 => 1,
                _ => 0,
            } - if !mortar && r % 2 == 1 { 1 } else { 0 };
            for yy in y..y + course {
                for z in 1..dp - 1 {
                    g.set(x, yy, z, if head { joint } else { Mat::Fresh });
                    if !head {
                        g.nudge(x, yy, z, shade);
                    }
                }
            }
        }
        if mortar && r + 1 < rows {
            for x in 0..end_of(r + 1) {
                for z in 1..dp - 1 {
                    g.set(x, y + course, z, Mat::Mortar);
                }
            }
        }
    }
    let cap = 1 + rows * step - i32::from(mortar);
    let span = end_of(rows - 1) - back;
    if cap < h && span > 2 {
        for x in 0..span {
            for z in 0..dp {
                g.set(x, cap, z, if x % 4 == 3 { joint } else { Mat::Fresh });
            }
        }
    }
    for _ in 0..d.range(2, 3) {
        let x = d.range(0, w - 1);
        let z = if d.chance(0.5) { 0 } else { dp - 1 };
        if g.full(x, 0, z) && !g.full(x, 1, z) {
            g.set(x, 1, z, Mat::Grass);
        }
    }
    g.bake(&format!("{}-wall", stone.name()), stone, s, WORKED)
}

pub fn banker(stone: Stone, seed: u32) -> Stack {
    let s = mix(seed ^ salt(stone) ^ 0x10);
    let mut d = Dice::new(s, 18);
    let (w, dp, h) = (12, 8, 8);
    let mut g = Grid::new(w, dp, h);
    let (x0, x1, z0, z1) = (1, w - 2, 1, dp - 2);
    for (x, z) in [(x0, z0), (x1, z0), (x0, z1), (x1, z1)] {
        for y in 0..3 {
            g.set(x, y, z, Mat::Wood);
            g.nudge(x, y, z, -1);
        }
    }
    for x in x0..=x1 {
        g.set(x, 1, z0, Mat::Wood);
        g.set(x, 1, z1, Mat::Wood);
    }
    for z in z0..=z1 {
        for x in x0 - 1..=x1 + 1 {
            g.set(x, 3, z, Mat::Wood);
            if (z - z0) % 2 == 1 {
                g.nudge(x, 3, z, -1);
            }
        }
    }
    let (bx, bz, bw) = (2, 2, 6);
    rough(&mut g, s, (bx, 4, bz), (bw, 3, 4), Mat::Rock);
    for (x, y, z) in g.each() {
        if y >= 4 && g.get(x, y, z).is_some_and(Mat::stone) {
            if x >= bx + bw / 2 {
                g.clear(x, y, z);
            } else {
                g.nudge(x, y, z, -1);
            }
        }
    }
    dress(&mut g, (bx + bw / 2, 4, bz), (bw - bw / 2, 3, 4));
    let (mx, mz) = (w - 3, z0);
    for (y, z) in [(4, mz), (4, mz + 1), (5, mz), (5, mz + 1)] {
        g.set(mx, y, z, Mat::Iron);
    }
    for z in mz + 2..mz + 5 {
        g.set(mx, 4, z, Mat::Wood);
        g.nudge(mx, 4, z, 2);
    }
    g.set(w - 2, 4, z1 - 1, Mat::Wood);
    g.nudge(w - 2, 4, z1 - 1, 2);
    for x in w - 4..w - 2 {
        g.set(x, 4, z1 - 1, Mat::Iron);
        g.nudge(x, 4, z1 - 1, 1);
    }
    for _ in 0..d.range(6, 9) {
        let (x, z) = (d.range(0, w - 1), d.range(0, dp - 1));
        if !g.full(x, 0, z) {
            g.set(x, 0, z, Mat::Fresh);
        }
    }
    for _ in 0..d.range(1, 2) {
        let (x, z) = (bx + d.range(0, bw - 1), z1);
        if !g.full(x, 4, z) {
            g.set(x, 4, z, Mat::Fresh);
        }
    }
    g.bake(&format!("{}-banker", stone.name()), stone, s, WORKED)
}

pub fn soft_outline(im: &mut Img) {
    let (w, h) = (im.w, im.h);
    let mut ring = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if im.get(x, y).is_some() {
                continue;
            }
            let by = [(0, 1), (-1, 0), (1, 0), (0, -1)].iter().find_map(|&(dx, dy)| im.get(x + dx, y + dy));
            if let Some(c) = by {
                ring.push((x, y, ink::shade(c, 0.42)));
            }
        }
    }
    for (x, y, c) in ring {
        im.set(x, y, c);
    }
}

#[cfg(test)]
#[path = "../../../tests/render/stack_art_stone__tests.rs"]
mod tests;
