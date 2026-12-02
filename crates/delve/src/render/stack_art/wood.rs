//! Wood as stacks, from the living tree to the board: see `super`.
//!
//! Every piece is grown in code from a wood and a seed, the same each time
//! and everywhere: no clock, no thread's dice, and no sine from the
//! platform's maths library (a series of our own), so a seat in a browser
//! and a seat at home grow the same tree.
//!
//! The light is baked as well as drawn. `render::stack` lights a block's
//! faces by which way they face; that alone draws a voxel crown flat. So
//! each block here takes a *tone*, chosen from where its surface faces the
//! sun (the renderer's own light, upper left and in front), how open it is
//! to the sky and whether something above shades it: a crown reads as soft
//! clumps lit on their tops and deep inside, a trunk as round, a branch as
//! dappled under its leaves. Each tone is its own block letter, a ramp
//! picked by hand from the inks, cool in its shadows and warm in its
//! lights.
//!
//! The chain: `tree` (a species' own shape, `growth` from sapling to
//! mature), `stump`, `felled` (the trunk on the ground, its cut end showing
//! heart, sap and bark), `log` and `log_pile`, `split_logs`, `beam`,
//! `planks`. `soft_outline` is the outline these are drawn with: each edge
//! pixel a deep ink of the colour it borders, not one black.

use crate::render::overworld::ink::{ink, Img, Rgb};
use crate::render::stack::Stack;
use crate::world::materials::Wood;

fn mix(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^ (h >> 16)
}

fn hash(seed: u32, a: i32, b: i32, c: i32) -> u32 {
    mix(seed.wrapping_mul(0x9e37_79b9) ^ mix((a as u32).wrapping_mul(0x85eb_ca6b) ^ mix((b as u32).wrapping_mul(0xc2b2_ae35) ^ mix(c as u32 ^ 0x27d4_eb2d))))
}

fn unit(seed: u32, a: i32, b: i32, c: i32) -> f32 {
    (hash(seed, a, b, c) >> 8) as f32 / 16_777_216.0
}

struct Dice(u32);

impl Dice {
    fn new(seed: u32, salt: u32) -> Dice {
        Dice(mix(seed ^ mix(salt.wrapping_add(0x51ed_270b))))
    }

    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9);
        mix(self.0)
    }

    fn unit(&mut self) -> f32 {
        (self.next() >> 8) as f32 / 16_777_216.0
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.unit()
    }

    fn below(&mut self, n: u32) -> u32 {
        self.next() % n.max(1)
    }
}

const TAU: f32 = std::f32::consts::TAU;
const PI: f32 = std::f32::consts::PI;
const GOLDEN: f32 = 2.399_963;

fn sin_cos(t: f32) -> (f32, f32) {
    fn sin_pi(x: f32) -> f32 {
        let x = if x > PI / 2.0 {
            PI - x
        } else if x < -PI / 2.0 {
            -PI - x
        } else {
            x
        };
        let x2 = x * x;
        x * (1.0 - x2 / 6.0 * (1.0 - x2 / 20.0 * (1.0 - x2 / 42.0 * (1.0 - x2 / 72.0))))
    }
    let wrap = |v: f32| v - TAU * (v / TAU).round();
    let r = wrap(t);
    (sin_pi(r), sin_pi(wrap(r + PI / 2.0)))
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn noise(seed: u32, x: f32, y: f32, z: f32) -> f32 {
    let (fx, fy, fz) = (x.floor(), y.floor(), z.floor());
    let (ix, iy, iz) = (fx as i32, fy as i32, fz as i32);
    let (tx, ty, tz) = (smooth(x - fx), smooth(y - fy), smooth(z - fz));
    let c = |dx: i32, dy: i32, dz: i32| unit(seed, ix + dx, iy + dy, iz + dz);
    let x00 = lerp(c(0, 0, 0), c(1, 0, 0), tx);
    let x10 = lerp(c(0, 1, 0), c(1, 1, 0), tx);
    let x01 = lerp(c(0, 0, 1), c(1, 0, 1), tx);
    let x11 = lerp(c(0, 1, 1), c(1, 1, 1), tx);
    lerp(lerp(x00, x10, ty), lerp(x01, x11, ty), tz)
}

fn round_angle(c: f32, s: f32) -> f32 {
    let q = if s >= 0.0 {
        if c >= 0.0 {
            s / (c + s).max(1e-6)
        } else {
            1.0 - c / (-c + s).max(1e-6)
        }
    } else if c < 0.0 {
        2.0 - s / (-c - s).max(1e-6)
    } else {
        3.0 + c / (c - s).max(1e-6)
    };
    (q / 4.0).rem_euclid(1.0)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct V3 {
    x: f32,
    y: f32,
    z: f32,
}

const fn v3(x: f32, y: f32, z: f32) -> V3 {
    V3 { x, y, z }
}

impl std::ops::Add for V3 {
    type Output = V3;
    fn add(self, o: V3) -> V3 {
        v3(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl std::ops::Sub for V3 {
    type Output = V3;
    fn sub(self, o: V3) -> V3 {
        v3(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl std::ops::Mul<f32> for V3 {
    type Output = V3;
    fn mul(self, k: f32) -> V3 {
        v3(self.x * k, self.y * k, self.z * k)
    }
}

impl V3 {
    fn dot(self, o: V3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    fn cross(self, o: V3) -> V3 {
        v3(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }

    fn len(self) -> f32 {
        self.dot(self).sqrt()
    }

    fn norm(self) -> V3 {
        let l = self.len();
        if l > 1e-6 {
            self * (1.0 / l)
        } else {
            UP
        }
    }

    fn scale(self, o: V3) -> V3 {
        v3(self.x * o.x, self.y * o.y, self.z * o.z)
    }
}

const UP: V3 = v3(0.0, 1.0, 0.0);
const EAST: V3 = v3(1.0, 0.0, 0.0);
const SOUTH: V3 = v3(0.0, 0.0, 1.0);
const SUN: V3 = v3(-0.5, 0.74, 0.45);

fn block_at(p: V3) -> (i32, i32, i32) {
    ((p.x + 0.5).floor() as i32, p.y.floor() as i32, (p.z + 0.5).floor() as i32)
}

fn middle(x: i32, y: i32, z: i32) -> V3 {
    v3(x as f32, y as f32 + 0.5, z as f32)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Mat {
    #[default]
    Air,
    Bark,
    Mark,
    Moss,
    Lichen,
    Leaf,
    Litter,
    Berry,
    End,
    Grain,
}

const END_PITH: u8 = 0;
const END_RING: u8 = 1;
const END_HEART: u8 = 2;
const END_SAP_RING: u8 = 3;
const END_SAP: u8 = 4;

struct Look {
    bark: &'static str,
    mark: &'static str,
    moss: &'static str,
    lichen: &'static str,
    leaf: &'static str,
    litter: &'static str,
    berry: &'static str,
    end: [(char, char); 5],
    grain: &'static str,
    moss_amount: f32,
    lichen_amount: f32,
    sap: f32,
    leaf_bias: f32,
    sprays: f32,
}

fn look(wood: Wood) -> Look {
    match wood {
        Wood::Oak => Look {
            bark: "dXgPGJ",
            mark: "dXgj",
            moss: "DFENm",
            lichen: "gjGU",
            leaf: "sFelmAy",
            litter: "bPNmr",
            berry: "IPo",
            end: [('r', 'P'), ('o', 'r'), ('O', 'o'), ('O', 'o'), ('t', 'O')],
            grain: "IProOt",
            moss_amount: 1.0,
            lichen_amount: 0.8,
            sap: 0.2,
            leaf_bias: 0.07,
            sprays: 0.14,
        },
        Wood::Pine => Look {
            bark: "dbIrRo",
            mark: "dbI",
            moss: "DFENm",
            lichen: "gjGU",
            leaf: "sxSelm",
            litter: "bIPr",
            berry: "bPr",
            end: [('o', 'r'), ('o', 'r'), ('t', 'O'), ('O', 'o'), ('T', 't')],
            grain: "roOtT",
            moss_amount: 0.4,
            lichen_amount: 0.3,
            sap: 0.32,
            leaf_bias: 0.17,
            sprays: 0.08,
        },
        Wood::Birch => Look {
            bark: "uUvVHW",
            mark: "dXgjG",
            moss: "DFENm",
            lichen: "gjGU",
            leaf: "SemAMyY",
            litter: "INLm",
            berry: "IPo",
            end: [('O', 'o'), ('t', 'O'), ('T', 't'), ('t', 'O'), ('H', 'i')],
            grain: "OtTHW",
            moss_amount: 0.25,
            lichen_amount: 0.4,
            sap: 0.4,
            leaf_bias: 0.0,
            sprays: 0.14,
        },
        Wood::Ash => Look {
            bark: "sxjGJh",
            mark: "sxj",
            moss: "DFENm",
            lichen: "jGUv",
            leaf: "sSelmMy",
            litter: "INmL",
            berry: "IPo",
            end: [('J', 'G'), ('O', 'o'), ('i', 'h'), ('h', 'J'), ('H', 'i')],
            grain: "GJhiH",
            moss_amount: 0.6,
            lichen_amount: 1.0,
            sap: 0.28,
            leaf_bias: 0.04,
            sprays: 0.14,
        },
        Wood::Yew => Look {
            bark: "!?BpRo",
            mark: "d!?",
            moss: "DFENm",
            lichen: "gjGU",
            leaf: "sxFEel",
            litter: "bBpr",
            berry: "!?;%",
            end: [('p', 'B'), ('p', 'B'), ('R', 'p'), ('t', 'O'), ('T', 't')],
            grain: "!BpRo",
            moss_amount: 0.7,
            lichen_amount: 0.3,
            sap: 0.22,
            leaf_bias: 0.0,
            sprays: 0.14,
        },
    }
}

fn face(look: &Look, mat: Mat, tone: u8) -> [char; 4] {
    let t = i32::from(tone);
    let from = |ramp: &str, spread: [i32; 4]| {
        let r = ramp.as_bytes();
        let last = r.len() as i32 - 1;
        spread.map(|o| r[(t + o).clamp(0, last) as usize] as char)
    };
    const BAKED: [i32; 4] = [-1, 0, 0, 0];
    match mat {
        Mat::Air => ['k'; 4],
        Mat::Bark => from(look.bark, BAKED),
        Mat::Mark => from(look.mark, BAKED),
        Mat::Moss => from(look.moss, BAKED),
        Mat::Lichen => from(look.lichen, BAKED),
        Mat::Leaf => from(look.leaf, BAKED),
        Mat::Litter => from(look.litter, [-1, -1, 0, 0]),
        Mat::Berry => from(look.berry, BAKED),
        Mat::End => {
            let (lit, shaded) = look.end[(tone as usize).min(4)];
            [shaded, shaded, lit, lit]
        }
        Mat::Grain => from(look.grain, [-2, -1, 0, 1]),
    }
}

const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!$%&*+-/:;<=>?@^_~()[]{}|',`";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Cell {
    mat: Mat,
    tone: u8,
}

struct Sculpt {
    mx: i32,
    mz: i32,
    h: i32,
    cells: Vec<Cell>,
    tag: Vec<u16>,
    depth: Vec<f32>,
}

impl Sculpt {
    fn new(mx: i32, mz: i32, h: i32) -> Sculpt {
        let n = ((2 * mx + 1) * (2 * mz + 1) * h.max(1)) as usize;
        Sculpt { mx, mz, h: h.max(1), cells: vec![Cell::default(); n], tag: vec![0; n], depth: vec![0.0; n] }
    }

    fn index(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        if x.abs() > self.mx || z.abs() > self.mz || y < 0 || y >= self.h {
            return None;
        }
        let (w, d) = (2 * self.mx + 1, 2 * self.mz + 1);
        Some(((y * d + (z + self.mz)) * w + (x + self.mx)) as usize)
    }

    fn get(&self, x: i32, y: i32, z: i32) -> Cell {
        self.index(x, y, z).map_or(Cell::default(), |i| self.cells[i])
    }

    fn set(&mut self, x: i32, y: i32, z: i32, c: Cell) {
        if let Some(i) = self.index(x, y, z) {
            self.cells[i] = c;
        }
    }

    fn solid(&self, x: i32, y: i32, z: i32) -> bool {
        self.get(x, y, z).mat != Mat::Air
    }

    fn shell(&self, x: i32, y: i32, z: i32) -> bool {
        [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, 0, 1), (0, 0, -1)].iter().any(|(dx, dy, dz)| !self.solid(x + dx, y + dy, z + dz)) || (y > 0 && !self.solid(x, y - 1, z))
    }

    fn places(&self) -> impl Iterator<Item = (i32, i32, i32)> {
        let (mx, mz, h) = (self.mx, self.mz, self.h);
        (0..h).flat_map(move |y| (-mz..=mz).flat_map(move |z| (-mx..=mx).map(move |x| (x, y, z))))
    }

    fn made_normal(&self, x: i32, y: i32, z: i32) -> V3 {
        let mut n = v3(0.0, 0.0, 0.0);
        for dy in -2..=2 {
            for dz in -2..=2 {
                for dx in -2..=2 {
                    if (dx, dy, dz) != (0, 0, 0) && self.solid(x + dx, y + dy, z + dz) {
                        let o = v3(dx as f32, dy as f32, dz as f32);
                        n = n - o * (1.0 / o.dot(o));
                    }
                }
            }
        }
        n.norm()
    }

    fn shaded(&self, p: V3, from: f32, steps: i32, by: impl Fn(Mat) -> bool) -> f32 {
        let mut hits = 0;
        for s in 0..steps {
            let (x, y, z) = block_at(p + SUN * (from + s as f32));
            if y >= self.h {
                break;
            }
            if by(self.get(x, y, z).mat) {
                hits += 1;
            }
        }
        (hits as f32 / 3.0).min(1.0)
    }

    fn finish(&self, name: &str, look: &Look) -> Stack {
        let (mut ex, mut ez, mut ey) = (0, 0, 1);
        let mut keys: Vec<(Mat, u8)> = Vec::new();
        for (x, y, z) in self.places() {
            let c = self.get(x, y, z);
            if c.mat == Mat::Air {
                continue;
            }
            ex = ex.max(x.abs());
            ez = ez.max(z.abs());
            ey = ey.max(y + 1);
            keys.push((c.mat, c.tone));
        }
        keys.sort();
        keys.dedup();
        let mut stack = Stack::new(name, (2 * ex + 1) as usize, (2 * ez + 1) as usize, ey as usize);
        let letter_of = |c: Cell| keys.binary_search(&(c.mat, c.tone)).map_or(LETTERS[0], |i| LETTERS[i.min(LETTERS.len() - 1)]);
        for (i, &(mat, tone)) in keys.iter().enumerate() {
            stack.set_ramp(LETTERS[i.min(LETTERS.len() - 1)], face(look, mat, tone).to_vec());
        }
        for (x, y, z) in self.places() {
            let c = self.get(x, y, z);
            if c.mat != Mat::Air {
                stack.set((x + ex) as usize, y as usize, (z + ez) as usize, letter_of(c));
            }
        }
        stack
    }
}

#[derive(Clone, Copy, Debug)]
struct Limb {
    a: V3,
    b: V3,
    ra: f32,
    rb: f32,
    u0: f32,
}

#[derive(Clone, Copy, Debug)]
struct Clump {
    c: V3,
    ax: V3,
    side: V3,
    upv: V3,
    r: [f32; 3],
    rough: f32,
    tint: f32,
    skirt: Option<Skirt>,
    freq: f32,
}

#[derive(Clone, Copy, Debug)]
struct Skirt {
    droop: f32,
    thick: f32,
    lobes: f32,
    phase: f32,
}

impl Clump {
    fn round(c: V3, r: f32, squash: f32) -> Clump {
        Clump { c, ax: EAST, side: SOUTH, upv: UP, r: [r, r, r * squash], rough: 0.22, tint: 0.0, skirt: None, freq: 0.42 }
    }

    fn ellipsoid(c: V3, rx: f32, ry: f32, rz: f32) -> Clump {
        Clump { c, ax: EAST, side: SOUTH, upv: UP, r: [rx.max(0.8), rz.max(0.8), ry.max(0.8)], rough: 0.22, tint: 0.0, skirt: None, freq: 0.42 }
    }

    fn along(c: V3, dir: V3, along: f32, across: f32, thick: f32) -> Clump {
        let ax = dir.norm();
        let side = if ax.y.abs() > 0.95 { SOUTH } else { UP.cross(ax).norm() };
        let upv = ax.cross(side).norm();
        Clump { c, ax, side, upv, r: [along, across, thick], rough: 0.2, tint: 0.0, skirt: None, freq: 0.42 }
    }

    fn skirt(c: V3, r: f32, droop: f32, thick: f32, lobes: f32, phase: f32) -> Clump {
        let mut cl = Clump::round(c, r.max(1.0), 1.0);
        cl.skirt = Some(Skirt { droop, thick, lobes, phase });
        cl.rough = 0.12;
        cl
    }

    fn skirt_at(&self, k: &Skirt, rho: f32) -> (f32, f32) {
        let rn = rho / self.r[0];
        (-rho * k.droop - 1.6 * rn * rn * rn, k.thick * (1.0 - 0.45 * rn.min(1.0)))
    }

    fn inside(&self, p: V3, wobble: f32) -> Option<f32> {
        match &self.skirt {
            None => {
                let dist = self.local(p).len();
                let lim = 1.0 + self.rough * wobble;
                (dist <= lim).then(|| (lim - dist) * self.r[0].min(self.r[1]).min(self.r[2]))
            }
            Some(k) => {
                let q = p - self.c;
                let rho = (q.x * q.x + q.z * q.z).sqrt();
                let (_, scallop) = sin_cos(TAU * k.lobes * round_angle(q.x, q.z) + k.phase);
                let rim = self.r[0] * (0.8 + 0.1 * (scallop + 1.0)) * (1.0 + 0.5 * self.rough * wobble);
                if rho > rim {
                    return None;
                }
                let (mid, half) = self.skirt_at(k, rho);
                let dy = (q.y - mid).abs();
                (dy <= half).then(|| (half - dy).min(rim - rho))
            }
        }
    }

    fn bounds(&self) -> (V3, V3) {
        match &self.skirt {
            None => {
                let k = self.reach();
                (self.c - v3(k, k, k), self.c + v3(k, k, k))
            }
            Some(s) => {
                let r = self.r[0] * (1.0 + self.rough) + 1.0;
                let drop = self.r[0] * s.droop + 1.6 + s.thick + 1.0;
                (self.c - v3(r, drop, r), self.c + v3(r, s.thick + 1.0, r))
            }
        }
    }

    fn rough(mut self, rough: f32) -> Clump {
        self.rough = rough;
        self
    }

    fn local(&self, p: V3) -> V3 {
        let q = p - self.c;
        v3(q.dot(self.ax) / self.r[0], q.dot(self.side) / self.r[1], q.dot(self.upv) / self.r[2])
    }

    fn normal(&self, p: V3) -> V3 {
        if let Some(k) = &self.skirt {
            let q = p - self.c;
            let rho = (q.x * q.x + q.z * q.z).sqrt().max(0.01);
            let out = v3(q.x / rho, 0.0, q.z / rho);
            let rn = rho / self.r[0];
            let slope = k.droop + 4.8 * rn * rn / self.r[0];
            let (mid, _) = self.skirt_at(k, rho);
            let side = if q.y >= mid { 1.0 } else { -1.0 };
            let edge = ((rn - 0.75) * 4.0).max(0.0);
            return (out * (slope * side + edge) + UP * side).norm();
        }
        let l = self.local(p);
        (self.ax * (l.x / self.r[0]) + self.side * (l.y / self.r[1]) + self.upv * (l.z / self.r[2])).norm()
    }

    fn reach(&self) -> f32 {
        self.r[0].max(self.r[1]).max(self.r[2]) * (1.0 + self.rough) + 1.0
    }
}

#[derive(Default)]
struct Plan {
    limbs: Vec<Limb>,
    clumps: Vec<Clump>,
    crown: (V3, V3),
    size: f32,
    litter: (f32, f32),
}

impl Plan {
    fn limb(&mut self, a: V3, b: V3, ra: f32, rb: f32) {
        let u0 = match self.limbs.last() {
            Some(l) if (l.b - a).len() < 0.01 => l.u0 + (l.b - l.a).len(),
            _ => (self.limbs.len() as f32) * 7.3,
        };
        self.limbs.push(Limb { a, b, ra: ra.max(0.55), rb: rb.max(0.5), u0 });
    }

    fn clump(&mut self, c: Clump, d: &mut Dice) {
        let mut c = c;
        c.tint = d.range(-0.05, 0.05);
        self.clumps.push(c);
    }

    fn flare(&mut self, d: &mut Dice, rt: f32, n: usize, reach: f32) {
        self.limb(v3(0.0, -1.0, 0.0), v3(0.0, rt * 0.9 + 0.5, 0.0), rt + 0.9 * reach / 3.0, rt);
        let phase = d.range(0.0, TAU);
        for i in 0..n {
            let (s, c) = sin_cos(phase + TAU * i as f32 / n as f32 + d.range(-0.3, 0.3));
            let out = v3(c, 0.0, s);
            let far = rt + reach * d.range(0.7, 1.1);
            self.limb(out * (rt * 0.5) + UP * (rt * 0.6 + 0.3), out * far, rt * 0.42, 0.55);
        }
    }

    fn twigs(&mut self, from: std::ops::RangeTo<usize>, r: f32) {
        let limbs: Vec<Limb> = self.limbs[..from.end.min(self.limbs.len())].to_vec();
        for c in self.clumps.clone() {
            let near = limbs
                .iter()
                .map(|l| {
                    let ax = l.b - l.a;
                    let t = ((c.c - l.a).dot(ax) / ax.dot(ax).max(1e-3)).clamp(0.0, 1.0);
                    l.a + ax * t
                })
                .min_by(|a, b| (*a - c.c).len().total_cmp(&(*b - c.c).len()));
            if let Some(q) = near {
                if (q - c.c).len() > 1.5 {
                    self.limb(q, c.c, r, 0.55);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn dome(&mut self, d: &mut Dice, c: V3, radii: V3, count: usize, r: (f32, f32), low: f32, squash: f32) {
        let phase = d.range(0.0, TAU);
        for k in 0..count {
            let t = (k as f32 + 0.5) / count as f32;
            let yy = 1.0 - t * (1.0 - low);
            let rr = (1.0 - yy * yy).max(0.0).sqrt();
            let (s, co) = sin_cos(phase + k as f32 * GOLDEN);
            let dir = v3(co * rr, yy, s * rr);
            let at = c + dir.scale(radii) * d.range(0.82, 1.0);
            let cl = Clump::round(at, d.range(r.0, r.1), squash);
            self.clump(cl, d);
        }
    }
}

fn axis_at(limbs: &[Limb], y: f32) -> V3 {
    for l in limbs {
        if y >= l.a.y && y <= l.b.y && l.b.y > l.a.y {
            let t = (y - l.a.y) / (l.b.y - l.a.y);
            return l.a + (l.b - l.a) * t;
        }
    }
    limbs.last().map_or(v3(0.0, y, 0.0), |l| v3(l.b.x, y, l.b.z))
}

fn grown(growth: f32) -> (f32, f32) {
    let g = clamp_growth(growth);
    (0.2 + 0.8 * g, 0.22 + 0.78 * g)
}

fn clamp_growth(growth: f32) -> f32 {
    if growth.is_finite() {
        growth.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

fn plan_oak(seed: u32, growth: f32) -> Plan {
    let mut d = Dice::new(seed, 0x0a4);
    let (s, girth) = grown(growth);
    let h = (41.0 + d.range(-1.5, 1.5)) * s;
    let rc = (13.0 + d.range(-0.5, 0.5)) * s;
    let rt = 3.2 * girth;
    let fork = h * d.range(0.33, 0.37);
    let mut p = Plan { size: s, ..Plan::default() };
    let lean = v3(d.range(-1.2, 1.2), 0.0, d.range(-1.2, 1.2)) * s;
    let mid = v3(lean.x * 0.3 + d.range(-0.7, 0.7) * s, fork * 0.5, lean.z * 0.3 + d.range(-0.5, 0.5) * s);
    let top = v3(lean.x, fork, lean.z);
    p.limb(v3(0.0, -1.0, 0.0), mid, rt, rt * 0.88);
    p.limb(mid, top, rt * 0.88, rt * 0.72);
    let trunk = p.limbs.len();
    let lobe = (5.0 * s).max(1.6);
    let env_c = v3(lean.x, fork + (h - fork) * 0.52, lean.z);
    let env_r = v3(rc - lobe * 0.8, ((h - fork) * 0.38 - lobe * 0.6).max(0.5), rc - lobe * 0.8);
    p.crown = (env_c, v3(rc, (h - fork) * 0.4, rc));
    let n = if growth < 0.35 { 3 } else { 6 };
    let phase = d.range(0.0, TAU);
    for i in 0..n {
        let ang = phase + TAU * i as f32 / n as f32 + d.range(-0.3, 0.3);
        let (sa, ca) = sin_cos(ang);
        let yy = d.range(-0.25, 0.05);
        let rr = (1.0 - yy * yy).sqrt();
        let end = env_c + v3(ca * rr, yy, sa * rr).scale(env_r);
        let (sk, ck) = sin_cos(ang + d.range(-0.7, 0.7));
        let elbow = top + v3(ck, 0.0, sk) * ((end - top).len() * 0.42) + UP * ((end.y - top.y) * 0.15);
        p.limb(top, elbow, rt * 0.52, rt * 0.36);
        p.limb(elbow, end, rt * 0.36, rt * 0.2);
        p.clump(Clump::round(end, lobe * d.range(0.95, 1.1), 0.7).rough(0.3), &mut d);
    }
    p.dome(&mut d, env_c, env_r, if growth < 0.35 { 3 } else { 6 }, (lobe * 0.95, lobe * 1.15), 0.3, 0.7);
    for c in p.clumps.iter_mut() {
        c.rough = 0.3;
    }
    p.clump(Clump::ellipsoid(env_c - UP * (lobe * 0.2), env_r.x * 0.8, env_r.y * 0.75 + lobe * 0.3, env_r.z * 0.8).rough(0.15), &mut d);
    p.twigs(..trunk + 2 * n, 0.8);
    p.flare(&mut d, rt, 6, 2.6 * s);
    p.litter = (rt + 1.5, rt + 6.0 * s);
    p
}

fn plan_pine(seed: u32, growth: f32) -> Plan {
    let mut d = Dice::new(seed, 0x914e);
    let (s, girth) = grown(growth);
    let h = (56.0 + d.range(-4.0, 4.0)) * s;
    let rt = 1.9 * girth;
    let lean = v3(d.range(-0.8, 0.8), 0.0, d.range(-0.8, 0.8)) * s;
    let mut p = Plan { size: s, ..Plan::default() };
    let tip = v3(lean.x, h * 0.76, lean.z);
    let half = v3(lean.x * 0.5, h * 0.5, lean.z * 0.5);
    p.limb(v3(0.0, -1.0, 0.0), half, rt, rt * 0.62);
    p.limb(half, tip, rt * 0.62, 0.5);
    let trunk = p.limbs.clone();
    let base = h * d.range(0.28, 0.32);
    let rmax = (9.6 + d.range(-0.6, 0.6)) * s;
    let tiers = (2.0 + 3.0 * clamp_growth(growth)).round() as usize;
    p.crown = (v3(lean.x, (base + h) * 0.5, lean.z), v3(rmax, (h - base) * 0.5, rmax));
    let phase = d.range(0.0, TAU);
    let summit = h - 6.0 * s;
    for k in 0..tiers {
        let f = k as f32 / tiers as f32;
        let y = base + (summit - base) * f * (1.12 - 0.12 * f);
        let r = rmax * (1.0 - f * 0.84) + 1.2 * s;
        let at = axis_at(&trunk, y);
        let lobes = (5 + d.below(3)) as f32 + (r / 4.0).floor();
        let thick = (0.9 + 0.05 * r) * s.max(0.6);
        p.clump(Clump::skirt(at, r, d.range(0.7, 0.8), thick, lobes, phase + k as f32 * 1.3), &mut d);
    }
    let spire = axis_at(&trunk, h - 4.5 * s);
    p.clump(Clump::along(spire, UP, (4.5 * s).max(1.5), (1.5 * s).max(0.9), (1.5 * s).max(0.9)).rough(0.15), &mut d);
    p.flare(&mut d, rt, 4, 2.2 * s);
    p.litter = (rt + 1.5, rt + 5.0 * s);
    p
}

fn plan_birch(seed: u32, growth: f32) -> Plan {
    let mut d = Dice::new(seed, 0xb1c);
    let (s, girth) = grown(growth);
    let h = (48.0 + d.range(-4.0, 4.0)) * s;
    let rt = 1.35 * girth;
    let mut p = Plan { size: s, ..Plan::default() };
    let ph = d.range(0.0, TAU);
    let sway = d.range(0.6, 1.2) * s;
    let pts: Vec<V3> = [0.0f32, 0.3, 0.55, 0.8, 0.97]
        .iter()
        .enumerate()
        .map(|(i, &f)| {
            let (sn, cs) = sin_cos(ph + i as f32 * 1.4);
            let k = if i == 0 { 0.0 } else { sway };
            v3(sn * k, if i == 0 { -1.0 } else { h * f }, cs * k * 0.6)
        })
        .collect();
    let radii = [rt, rt * 0.85, rt * 0.7, rt * 0.52, 0.5];
    for i in 0..4 {
        p.limb(pts[i], pts[i + 1], radii[i], radii[i + 1]);
    }
    let mut stems = vec![p.limbs.clone()];
    if growth > 0.3 && d.unit() < 0.45 {
        let (sn, cs) = sin_cos(d.range(0.0, TAU));
        let out = v3(cs, 0.0, sn);
        let a = out * (rt * 0.5);
        let m = out * (2.5 * s) + UP * (h * 0.4);
        let b = out * (4.0 * s) + UP * (h * 0.76);
        p.limb(a, m, rt * 0.75, rt * 0.55);
        p.limb(m, b, rt * 0.55, 0.5);
        let n = p.limbs.len();
        stems.push(p.limbs[n - 2..].to_vec());
    }
    let crown_c = v3(pts[3].x, h * 0.66, pts[3].z);
    p.crown = (crown_c, v3(8.0 * s, h * 0.32, 8.0 * s));
    let cr = |k: f32| (k * s).max(1.2);
    for (si, stem) in stems.iter().enumerate() {
        let top_y = stem.last().map_or(h, |l| l.b.y);
        let count = ((5.0 + 6.0 * clamp_growth(growth)) * if si == 0 { 1.0 } else { 0.6 }).round() as usize;
        for k in 0..count {
            let f = k as f32 / (count.max(2) - 1) as f32;
            let y = top_y * (0.4 + 0.52 * f);
            let at = axis_at(stem, y);
            let (sa, ca) = sin_cos(ph + k as f32 * GOLDEN + si as f32);
            let out = v3(ca, 0.0, sa);
            let len = (3.0 + 5.5 * (1.0 - (f - 0.3).abs() * 1.4)).max(2.0) * s * d.range(0.85, 1.1);
            let end = at + out * (len * 0.85) + UP * (len * d.range(0.5, 0.75));
            p.limb(at, end, 0.75, 0.55);
            p.clump(Clump::round(end, cr(d.range(2.0, 2.6)), 0.85).rough(0.32), &mut d);
            if len > 4.0 * s {
                p.clump(Clump::round(at + (end - at) * 0.5 + UP * (0.8 * s), cr(d.range(1.6, 2.1)), 0.85).rough(0.32), &mut d);
            }
            let hang = end + out * (1.4 * s) - UP * (2.6 * s);
            p.limb(end, hang + UP * (1.0 * s), 0.6, 0.5);
            p.clump(Clump::along(hang, UP, cr(2.1), cr(1.1), cr(1.1)).rough(0.3), &mut d);
        }
        let top = stem.last().map_or(v3(0.0, h, 0.0), |l| l.b);
        p.clump(Clump::round(top, cr(2.4), 0.95).rough(0.3), &mut d);
    }
    for c in p.clumps.iter_mut() {
        c.freq = 0.55;
    }
    p.flare(&mut d, rt, 4, 1.6 * s);
    p.litter = (rt + 1.0, rt + 4.0 * s);
    p
}

fn plan_ash(seed: u32, growth: f32) -> Plan {
    let mut d = Dice::new(seed, 0xa54);
    let (s, girth) = grown(growth);
    let h = (54.0 + d.range(-4.0, 4.0)) * s;
    let rt = 2.1 * girth;
    let fork = h * d.range(0.34, 0.38);
    let mut p = Plan { size: s, ..Plan::default() };
    let lean = v3(d.range(-0.8, 0.8), 0.0, d.range(-0.8, 0.8)) * s;
    let top = v3(lean.x, fork, lean.z);
    p.limb(v3(0.0, -1.0, 0.0), top, rt, rt * 0.8);
    let rc = (11.5 + d.range(-0.5, 0.5)) * s;
    let lobe = (3.6 * s).max(1.4);
    let env_c = v3(lean.x, fork + (h - fork) * 0.56, lean.z);
    let env_r = v3(rc - lobe * 0.7, ((h - fork) * 0.44 - lobe * 0.6).max(0.5), rc - lobe * 0.7);
    p.crown = (env_c, v3(rc, (h - fork) * 0.44, rc));
    let n = if growth < 0.3 { 2 } else { 3 };
    let phase = d.range(0.0, TAU);
    for i in 0..n {
        let ang = phase + TAU * i as f32 / n as f32 + d.range(-0.3, 0.3);
        let (sa, ca) = sin_cos(ang);
        let out = v3(ca, 0.0, sa);
        let tilt = d.range(0.55, 0.72);
        let l1 = top + (out * tilt + UP).norm() * ((h - fork) * 0.4);
        p.limb(top, l1, rt * 0.55, rt * 0.4);
        for side in [-1.0f32, 1.0] {
            let (sb, cb) = sin_cos(ang + side * d.range(0.35, 0.7));
            let l2 = l1 + (v3(cb, 0.0, sb) * (tilt * 0.55) + UP).norm() * ((h - fork) * 0.24);
            p.limb(l1, l2, rt * 0.36, rt * 0.24);
            p.clump(Clump::round(l2, lobe * d.range(0.8, 1.0), 0.72), &mut d);
        }
    }
    let limbs = p.limbs.len();
    let count = (3.0 + 5.0 * clamp_growth(growth)).round() as usize;
    p.dome(&mut d, env_c, env_r, count, (lobe * 0.88, lobe * 1.12), -0.2, 0.72);
    for c in p.clumps.iter_mut() {
        c.rough = 0.36;
        c.freq = 0.6;
        c.tint *= 2.0;
    }
    p.twigs(..limbs, 0.75);
    p.flare(&mut d, rt, 5, 2.4 * s);
    p.litter = (rt + 1.0, rt + 5.0 * s);
    p
}

fn plan_yew(seed: u32, growth: f32) -> Plan {
    let mut d = Dice::new(seed, 0x4e1);
    let (s, girth) = grown(growth);
    let h = (35.5 + d.range(-0.5, 1.0)) * s;
    let rc = (14.0 + d.range(-0.6, 0.6)) * s;
    let rt = 3.0 * girth;
    let mut p = Plan { size: s, ..Plan::default() };
    p.limb(v3(0.0, -1.0, 0.0), v3(0.0, 6.0 * s, 0.0), rt, rt * 0.9);
    let phase = d.range(0.0, TAU);
    let stems = if growth < 0.3 { 1 } else { 3 };
    for i in 0..stems {
        let (sa, ca) = sin_cos(phase + TAU * i as f32 / stems as f32 + d.range(-0.3, 0.3));
        let out = v3(ca, 0.0, sa);
        let a = v3(0.0, 4.0 * s, 0.0) + out * (rt * 0.3);
        let b = out * (rc * 0.35) + UP * (h * 0.5);
        p.limb(a, b, rt * 0.6, rt * 0.35);
        p.limb(b, b + out * (rc * 0.25) + UP * (h * 0.22), rt * 0.35, 0.6);
    }
    let lobe = (5.4 * s).max(1.5);
    let crown_c = v3(0.0, h * 0.57, 0.0);
    let env_r = v3(rc - lobe * 0.8, h * 0.42 - lobe * 0.7, rc - lobe * 0.8);
    p.crown = (crown_c, v3(rc, h * 0.46, rc));
    p.clump(Clump::ellipsoid(crown_c, env_r.x, env_r.y, env_r.z).rough(0.12), &mut d);
    let count = (8.0 + 14.0 * clamp_growth(growth)).round() as usize;
    p.dome(&mut d, crown_c, env_r, count, (lobe * 0.9, lobe * 1.1), -0.3, 0.72);
    p.flare(&mut d, rt, 4, 2.2 * s);
    p.litter = (rt + 1.5, rt + 6.0 * s);
    p
}

fn sunlight(n: V3) -> f32 {
    ((0.5 + 0.5 * n.dot(SUN) - 0.2) / 0.65).clamp(0.0, 1.0)
}

fn ramp_len(r: &str) -> i32 {
    r.len() as i32
}

#[allow(clippy::too_many_arguments)]
fn bark_cell(wood: Wood, look: &Look, seed: u32, limb: &Limb, round: f32, u: f32, r: f32, p: V3, n: V3, size: f32, standing: bool) -> Cell {
    let lit = sunlight(n);
    let top = ramp_len(look.bark) - 1;
    let base = 1 + (lit * (top - 2) as f32).round() as i32;
    let col = round * TAU * r.max(1.0);
    let twig = limb.ra < 0.9;
    let mut mat = Mat::Bark;
    let delta = match wood {
        Wood::Oak => {
            let f = (col / 2.4 + 0.9 * noise(seed, col * 0.3, u * 0.22, 0.0)).rem_euclid(1.0);
            if twig {
                0
            } else if f < 0.22 {
                -2
            } else if f < 0.34 {
                -1
            } else if f > 0.8 {
                1
            } else {
                0
            }
        }
        Wood::Pine => {
            let cw = 2.6;
            let cf = col / cw;
            let ci = cf.floor() as i32;
            let rf = (u + unit(seed, ci, 0, 7) * 4.0) / 3.4;
            let ri = rf.floor() as i32;
            let upper = standing && p.y > 0.55 * 56.0 * size;
            if twig {
                0
            } else if upper {
                if noise(seed, col * 0.4, u * 0.3, 1.0) < 0.3 {
                    0
                } else {
                    1
                }
            } else if cf.fract() < 0.28 || rf.fract() < 0.22 {
                -2
            } else if unit(seed, ci, ri, 3) < 0.4 {
                1
            } else {
                0
            }
        }
        Wood::Birch => {
            let foot = if standing { (2.0 + 3.0 * noise(seed, col * 0.3, 0.0, 2.0)) * size } else { -1.0 };
            if twig {
                mat = Mat::Mark;
                0
            } else if p.y < foot {
                mat = Mat::Mark;
                if noise(seed, col * 0.6, u * 0.4, 3.0) < 0.4 {
                    -1
                } else {
                    0
                }
            } else {
                let row = (u / 2.3).floor() as i32;
                let shifted = col + row as f32 * 1.7;
                let cell = (shifted / 3.4).floor() as i32;
                if (u / 2.3).fract() < 0.45 && (shifted / 3.4).fract() < 0.6 && unit(seed, row, cell, 5) < 0.42 {
                    mat = Mat::Mark;
                    0
                } else {
                    1
                }
            }
        }
        Wood::Ash => {
            let a = ((col + u * 0.45) / 3.0).rem_euclid(1.0);
            let b = ((col - u * 0.45) / 3.0).rem_euclid(1.0);
            if twig || size < 0.4 {
                0
            } else if a < 0.2 || b < 0.2 {
                -1
            } else {
                0
            }
        }
        Wood::Yew => {
            let k = noise(seed, col * 0.35, u * 0.2, 4.0);
            let flute = (round * 5.0 + noise(seed, u * 0.1, 0.0, 5.0) * 0.6).rem_euclid(1.0) < 0.16;
            if twig {
                0
            } else if flute {
                -1
            } else if k > 0.64 {
                2
            } else if k > 0.5 {
                1
            } else if k < 0.3 {
                -1
            } else {
                0
            }
        }
    };
    let knot = if !twig && limb.ra >= 1.5 && wood != Wood::Birch {
        let (kc, ku) = ((col / 4.0).floor(), (u / 7.0).floor());
        if unit(seed ^ 0x4e07, kc as i32, ku as i32, 0) < 0.07 {
            let (dc, du) = (col - (kc + 0.5) * 4.0, u - (ku + 0.5) * 7.0);
            let k = (dc * dc + du * du * 0.6).sqrt();
            if k < 0.7 {
                -2
            } else if k < 1.5 {
                1
            } else {
                0
            }
        } else {
            0
        }
    } else {
        0
    };
    let delta = if knot != 0 { knot } else { delta };
    if mat == Mat::Mark {
        let mt = ramp_len(look.mark) - 1;
        let tone = (1 + (lit * (mt - 1) as f32).round() as i32 + delta).clamp(0, mt);
        return Cell { mat, tone: tone as u8 };
    }
    let ground = standing && p.y < 2.5 * size.max(0.5) && n.y > 0.45 && n.z < 0.2 && noise(seed ^ 0x3053, p.x * 0.4, p.y * 0.4, p.z * 0.4) > 0.66;
    let north = standing && n.z < -0.2 && p.y < look.moss_amount * (3.0 + 7.0 * noise(seed ^ 0x3054, col * 0.25, p.y * 0.12, 0.0)) * size;
    if !twig && (north || (ground && look.moss_amount > 0.3)) {
        let mt = ramp_len(look.moss) - 1;
        let tone = (1 + (lit * (mt - 3) as f32).round() as i32 + i32::from(noise(seed ^ 0x3055, p.x * 0.5, p.y * 0.5, p.z * 0.5) > 0.6)).clamp(0, mt);
        return Cell { mat: Mat::Moss, tone: tone as u8 };
    }
    if !twig && delta >= 0 && noise(seed ^ 0x11c4, p.x * 0.6, p.y * 0.6, p.z * 0.6) > 1.0 - 0.13 * look.lichen_amount {
        let lt = ramp_len(look.lichen) - 1;
        let tone = (1 + (lit * (lt - 1) as f32).round() as i32).clamp(0, lt);
        return Cell { mat: Mat::Lichen, tone: tone as u8 };
    }
    let foot = i32::from(p.y < 1.5);
    Cell { mat: Mat::Bark, tone: (base + delta - foot).clamp(0, top) as u8 }
}

fn raster_clumps(sc: &mut Sculpt, clumps: &[Clump], seed: u32) {
    for (ci, cl) in clumps.iter().enumerate() {
        let (lo, hi) = cl.bounds();
        let (x0, x1) = (lo.x.floor() as i32, hi.x.ceil() as i32);
        let (y0, y1) = (lo.y.floor() as i32, hi.y.ceil() as i32);
        let (z0, z1) = (lo.z.floor() as i32, hi.z.ceil() as i32);
        for y in y0.max(0)..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let Some(i) = sc.index(x, y, z) else { continue };
                    let p = middle(x, y, z);
                    if cl.skirt.is_none() && cl.local(p).len() > 1.0 + cl.rough {
                        continue;
                    }
                    let wobble = noise(seed ^ 0x1eaf, p.x * cl.freq, p.y * cl.freq, p.z * cl.freq) * 2.0 - 1.0;
                    let Some(depth) = cl.inside(p, wobble) else { continue };
                    let c = sc.cells[i];
                    if c.mat == Mat::Air || (c.mat == Mat::Leaf && depth < sc.depth[i]) {
                        sc.cells[i] = Cell { mat: Mat::Leaf, tone: 0 };
                        sc.tag[i] = ci as u16;
                        sc.depth[i] = depth;
                    }
                }
            }
        }
    }
}

fn raster_limbs(sc: &mut Sculpt, plan: &Plan, wood: Wood, look: &Look, seed: u32) {
    for limb in &plan.limbs {
        let axis = limb.b - limb.a;
        let len = axis.len().max(1e-3);
        let dir = axis * (1.0 / len);
        let refv = if dir.y.abs() > 0.9 { EAST } else { UP };
        let e1 = dir.cross(refv).norm();
        let e2 = dir.cross(e1);
        let k = limb.ra.max(limb.rb) + 1.0;
        let lo = v3(limb.a.x.min(limb.b.x) - k, limb.a.y.min(limb.b.y) - k, limb.a.z.min(limb.b.z) - k);
        let hi = v3(limb.a.x.max(limb.b.x) + k, limb.a.y.max(limb.b.y) + k, limb.a.z.max(limb.b.z) + k);
        let thick = limb.ra >= 1.2;
        for y in (lo.y.floor() as i32).max(0)..=hi.y.ceil() as i32 {
            for z in lo.z.floor() as i32..=hi.z.ceil() as i32 {
                for x in lo.x.floor() as i32..=hi.x.ceil() as i32 {
                    let Some(i) = sc.index(x, y, z) else { continue };
                    let p = middle(x, y, z);
                    let t = ((p - limb.a).dot(axis) / (len * len)).clamp(0.0, 1.0);
                    let q = limb.a + axis * t;
                    let r = lerp(limb.ra, limb.rb, t);
                    let dv = p - q;
                    let dist = dv.len();
                    if dist > r {
                        continue;
                    }
                    let depth = r - dist + 1.0;
                    let c = sc.cells[i];
                    let wins = match c.mat {
                        Mat::Air => true,
                        Mat::Leaf => thick,
                        Mat::Bark | Mat::Mark | Mat::Moss | Mat::Lichen => depth > sc.depth[i],
                        _ => false,
                    };
                    if !wins {
                        continue;
                    }
                    let n = if dist > 0.35 { dv * (1.0 / dist) } else { (SUN - dir * SUN.dot(dir)).norm() };
                    let round = round_angle(n.dot(e1), n.dot(e2));
                    let u = limb.u0 + t * len;
                    sc.cells[i] = bark_cell(wood, look, seed, limb, round, u, r, p, n, plan.size, true);
                    sc.depth[i] = depth;
                }
            }
        }
    }
}

const AROUND: [(i32, i32, i32); 26] = {
    let mut out = [(0, 0, 0); 26];
    let mut i = 0;
    let mut k = 0;
    while k < 27 {
        let (dx, dy, dz) = (k % 3 - 1, k / 3 % 3 - 1, k / 9 - 1);
        if dx != 0 || dy != 0 || dz != 0 {
            out[i] = (dx, dy, dz);
            i += 1;
        }
        k += 1;
    }
    out
};

fn light_leaves(sc: &mut Sculpt, plan: &Plan, look: &Look, seed: u32) {
    let top = ramp_len(look.leaf) - 1;
    let (cc, cr) = plan.crown;
    let (low, high) = (cc.y - cr.y, cc.y + cr.y);
    let places: Vec<(i32, i32, i32)> = sc.places().filter(|&(x, y, z)| sc.get(x, y, z).mat == Mat::Leaf).collect();
    let mut light = vec![f32::NAN; sc.cells.len()];
    for &(x, y, z) in &places {
        if !sc.shell(x, y, z) {
            continue;
        }
        let i = sc.index(x, y, z).unwrap_or(0);
        let p = middle(x, y, z);
        let cl = &plan.clumps[sc.tag[i] as usize % plan.clumps.len().max(1)];
        let mine = cl.normal(p);
        let whole = (p - cc).scale(v3(1.0 / cr.x.max(1.0), 1.0 / cr.y.max(1.0), 1.0 / cr.z.max(1.0))).norm();
        let made = sc.made_normal(x, y, z);
        let n = (made * 0.35 + mine * 0.5 + whole * 0.15).norm();
        let mut empty = 0;
        for &(dx, dy, dz) in &AROUND {
            for k in 1..=3 {
                if !sc.solid(x + dx * k, y + dy * k, z + dz * k) {
                    empty += 1;
                }
            }
        }
        let open = empty as f32 / (AROUND.len() * 3) as f32;
        let shade = sc.shaded(p, 2.0, 12, |m| m == Mat::Leaf);
        let height = ((p.y - low) / (high - low).max(1.0)).clamp(0.0, 1.0);
        let sprays = noise(seed ^ 0x5e11, p.x * 0.4, p.y * 0.4, p.z * 0.4) - 0.5;
        let lam = 0.5 + 0.5 * n.dot(SUN);
        let fringe = cl.skirt.map_or(0.0, |_| {
            let q = p - cl.c;
            let rn = (q.x * q.x + q.z * q.z).sqrt() / cl.r[0];
            ((rn - 0.6) / 0.3).clamp(0.0, 1.0)
        });
        light[i] = -0.36 * fringe + 0.04 + look.leaf_bias + 0.68 * lam + 0.6 * (open - 0.5) - 0.28 * shade + 0.1 * (height - 0.5) + cl.tint + look.sprays * sprays;
    }
    for &(x, y, z) in &places {
        let Some(i) = sc.index(x, y, z) else { continue };
        let tone = if light[i].is_nan() {
            0
        } else {
            let (mut sum, mut weight) = (light[i] * 2.0, 2.0);
            for &(dx, dy, dz) in &[(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)] {
                if let Some(j) = sc.index(x + dx, y + dy, z + dz) {
                    if !light[j].is_nan() && sc.tag[j] == sc.tag[i] {
                        sum += light[j];
                        weight += 1.0;
                    }
                }
            }
            ((sum / weight) * top as f32).round().clamp(0.0, top as f32) as u8
        };
        sc.cells[i] = Cell { mat: Mat::Leaf, tone };
    }
}

fn shade_wood(sc: &mut Sculpt) {
    let places: Vec<(i32, i32, i32)> = sc
        .places()
        .filter(|&(x, y, z)| matches!(sc.get(x, y, z).mat, Mat::Bark | Mat::Mark | Mat::Moss | Mat::Lichen) && sc.shell(x, y, z))
        .collect();
    let dim: Vec<u8> = places
        .iter()
        .map(|&(x, y, z)| {
            let shaded = sc.shaded(middle(x, y, z), 1.5, 16, |m| m == Mat::Leaf) >= 0.66;
            let leaves = AROUND.iter().filter(|&&(dx, dy, dz)| sc.get(x + 2 * dx, y + 2 * dy, z + 2 * dz).mat == Mat::Leaf).count();
            u8::from(shaded) + u8::from(leaves >= 8)
        })
        .collect();
    for (&(x, y, z), &d) in places.iter().zip(&dim) {
        let mut c = sc.get(x, y, z);
        c.tone = c.tone.saturating_sub(d);
        sc.set(x, y, z, c);
    }
}

fn litter(sc: &mut Sculpt, look: &Look, seed: u32, inner: f32, outer: f32, count: usize) {
    let mut d = Dice::new(seed, 0x1177);
    let top = ramp_len(look.litter) as u32;
    for _ in 0..count {
        let (s, c) = sin_cos(d.range(0.0, TAU));
        let rr = d.range(inner, outer.max(inner + 1.0));
        let (x, z) = ((c * rr).round() as i32, (s * rr).round() as i32);
        let tone = (1 + d.below(top - 1)) as u8;
        let n = 1 + d.below(3) as usize;
        for &(dx, dz) in [(0, 0), (1, 0), (0, 1), (-1, 0)].iter().take(n) {
            if !sc.solid(x + dx, 0, z + dz) && sc.index(x + dx, 0, z + dz).is_some() {
                sc.set(x + dx, 0, z + dz, Cell { mat: Mat::Litter, tone });
            }
        }
    }
}

fn plan_of(wood: Wood, seed: u32, growth: f32) -> Plan {
    match wood {
        Wood::Oak => plan_oak(seed, growth),
        Wood::Pine => plan_pine(seed, growth),
        Wood::Birch => plan_birch(seed, growth),
        Wood::Ash => plan_ash(seed, growth),
        Wood::Yew => plan_yew(seed, growth),
    }
}

fn sculpt_for(plan: &Plan) -> Sculpt {
    let mut m: f32 = plan.litter.1 + 2.0;
    let mut top: f32 = 1.0;
    for l in &plan.limbs {
        let r = l.ra.max(l.rb);
        m = m.max(l.a.x.abs().max(l.a.z.abs()).max(l.b.x.abs()).max(l.b.z.abs()) + r + 1.0);
        top = top.max(l.a.y.max(l.b.y) + r + 1.0);
    }
    for c in &plan.clumps {
        let (lo, hi) = c.bounds();
        m = m.max(lo.x.abs().max(hi.x.abs()).max(lo.z.abs()).max(hi.z.abs()));
        top = top.max(hi.y);
    }
    let m = m.ceil() as i32 + 1;
    Sculpt::new(m, m, top.ceil() as i32 + 2)
}

pub fn tree(wood: Wood, seed: u32, growth: f32) -> Stack {
    let look = look(wood);
    let plan = plan_of(wood, seed, clamp_growth(growth));
    let mut sc = sculpt_for(&plan);
    raster_clumps(&mut sc, &plan.clumps, seed);
    raster_limbs(&mut sc, &plan, wood, &look, seed);
    light_leaves(&mut sc, &plan, &look, seed);
    shade_wood(&mut sc);
    let count = (3.0 + 5.0 * plan.size) as usize;
    litter(&mut sc, &look, seed, plan.litter.0, plan.litter.1, count);
    if wood == Wood::Yew && plan.size > 0.5 {
        arils(&mut sc, seed);
    }
    sc.finish(&format!("{}-tree", wood.name()), &look)
}

pub fn tree_in(wood: Wood, seed: u32, growth: f32, season: crate::world::weather::Season, blossom: bool) -> Stack {
    use crate::world::weather::Season;
    let evergreen = matches!(wood, Wood::Pine | Wood::Yew);
    if evergreen || season == Season::Summer {
        return tree(wood, seed, growth);
    }
    let mut look = look(wood);
    look.leaf = match (season, wood) {
        (Season::Spring, Wood::Oak) => "FelmAyY",
        (Season::Spring, Wood::Birch) => "emAMyYY",
        (Season::Spring, _) => "SelmMyY",
        (Season::Autumn, Wood::Oak) if blossom => "IBrRoOt",
        (Season::Autumn, Wood::Oak) => "bIBprRo",
        (Season::Autumn, Wood::Birch) => "IBroOtT",
        (Season::Autumn, _) => "ENLAoOt",
        (Season::Winter, Wood::Oak) => "nbIBpPr",
        (Season::Winter, Wood::Birch) => "XgjGJhi",
        (Season::Winter, _) => "sxjGJhi",
        _ => look.leaf,
    };
    if season == Season::Spring && blossom {
        look.berry = ";%++";
    }
    let plan = plan_of(wood, seed, clamp_growth(growth));
    let mut sc = sculpt_for(&plan);
    raster_clumps(&mut sc, &plan.clumps, seed);
    raster_limbs(&mut sc, &plan, wood, &look, seed);
    light_leaves(&mut sc, &plan, &look, seed);
    if season == Season::Winter {
        let leaves: Vec<(i32, i32, i32)> = sc.places().filter(|&(x, y, z)| sc.get(x, y, z).mat == Mat::Leaf).collect();
        for (x, y, z) in leaves {
            if unit(seed ^ 0x7a19, x, y, z) > 0.16 {
                sc.set(x, y, z, Cell { mat: Mat::Air, tone: 0 });
            }
        }
    }
    shade_wood(&mut sc);
    let count = (3.0 + 5.0 * plan.size) as usize;
    litter(&mut sc, &look, seed, plan.litter.0, plan.litter.1, count);
    if season == Season::Spring && blossom {
        flowers(&mut sc, seed);
    }
    sc.finish(&format!("{}-tree-{season:?}", wood.name()), &look)
}

fn flowers(sc: &mut Sculpt, seed: u32) {
    let spots: Vec<(i32, i32, i32)> = sc
        .places()
        .filter(|&(x, y, z)| {
            let c = sc.get(x, y, z);
            c.mat == Mat::Leaf && c.tone >= 2 && sc.shell(x, y, z) && unit(seed ^ 0xb105, x, y, z) < 0.16
        })
        .collect();
    for (x, y, z) in spots {
        let tone = (unit(seed ^ 0xb106, x, y, z) * 3.99) as u8;
        sc.set(x, y, z, Cell { mat: Mat::Berry, tone });
    }
}

fn arils(sc: &mut Sculpt, seed: u32) {
    let spots: Vec<(i32, i32, i32)> = sc
        .places()
        .filter(|&(x, y, z)| {
            let c = sc.get(x, y, z);
            c.mat == Mat::Leaf && c.tone >= 3 && sc.shell(x, y, z) && unit(seed ^ 0xa411, x, y, z) < 0.005
        })
        .collect();
    for (x, y, z) in spots {
        sc.set(x, y, z, Cell { mat: Mat::Berry, tone: 1 });
    }
}

fn girth_of(wood: Wood) -> f32 {
    match wood {
        Wood::Oak => 3.2,
        Wood::Pine => 2.4,
        Wood::Birch => 1.8,
        Wood::Ash => 2.4,
        Wood::Yew => 3.0,
    }
}

fn cut_cell(_wood: Wood, look: &Look, seed: u32, dist: f32, r: f32, round: f32, bark: bool) -> Cell {
    let out = (r - 0.3).round().max(1.0) as i32;
    let at = dist.round() as i32;
    let band = |b: u8| Cell { mat: Mat::End, tone: b };
    if bark && at >= out {
        let top = ramp_len(look.bark) - 1;
        return Cell { mat: Mat::Bark, tone: (top - 2).max(0) as u8 };
    }
    if out >= 4 && at == 0 {
        return band(END_PITH);
    }
    if out >= 5 {
        let check = unit(seed, 31, 0, 0);
        let off = (round - check).rem_euclid(1.0);
        if off.min(1.0 - off) * TAU * dist < 0.5 && at >= 1 && at <= out - 2 {
            return band(END_PITH);
        }
    }
    let sap_bands = ((look.sap * out as f32).round() as i32).max(1);
    let sap = bark && at >= out - sap_bands;
    let ring = (out - at) % 2 == 0;
    match (sap, ring) {
        (true, true) => band(END_SAP_RING),
        (true, false) => band(END_SAP),
        (false, true) => band(END_RING),
        (false, false) => band(END_HEART),
    }
}

pub fn stump(wood: Wood, seed: u32) -> Stack {
    let look = look(wood);
    let mut d = Dice::new(seed, 0x57);
    let r = girth_of(wood) + 1.0 + d.range(-0.2, 0.2);
    let cut = 5;
    let mut plan = Plan { size: 0.8, ..Plan::default() };
    plan.limb(v3(0.0, -1.0, 0.0), v3(0.0, cut as f32 + 2.0, 0.0), r + 0.25, r);
    plan.flare(&mut d, r, 3, 1.8);
    let m = (r + 6.0).ceil() as i32;
    let mut sc = Sculpt::new(m, m, cut + 2);
    raster_limbs(&mut sc, &plan, wood, &look, seed);
    let pith = v3(d.range(-0.4, 0.4), 0.0, d.range(-0.4, 0.4));
    for (x, y, z) in sc.places().collect::<Vec<_>>() {
        if y >= cut {
            sc.set(x, y, z, Cell::default());
        } else if y == cut - 1 && sc.solid(x, y, z) {
            let dv = v3(x as f32 - pith.x, 0.0, z as f32 - pith.z);
            let dist = dv.len();
            let ring_r = r + 0.15 - pith.len() * 0.5;
            if dist < ring_r - 0.95 {
                sc.set(x, y, z, cut_cell(wood, &look, seed, dist, ring_r, round_angle(dv.x, dv.z), true));
            }
        }
    }
    chips(&mut sc, &look, seed, v3(0.0, 0.0, 0.0), r + 1.5, r + 3.0, 3);
    sc.finish(&format!("{}-stump", wood.name()), &look)
}

fn chips(sc: &mut Sculpt, look: &Look, seed: u32, at: V3, inner: f32, outer: f32, count: usize) {
    let mut d = Dice::new(seed, 0xc41b);
    let top = ramp_len(look.grain) - 1;
    for _ in 0..count {
        let (s, c) = sin_cos(d.range(0.0, TAU));
        let rr = d.range(inner, outer);
        let (x, z) = ((at.x + c * rr).round() as i32, (at.z + s * rr).round() as i32);
        if !sc.solid(x, 0, z) && sc.index(x, 0, z).is_some() {
            sc.set(x, 0, z, Cell { mat: Mat::Grain, tone: (top - 1 - d.below(2) as i32).max(0) as u8 });
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lie {
    X,
    Z,
}

#[allow(clippy::too_many_arguments)]
fn lay_stem(sc: &mut Sculpt, wood: Wood, look: &Look, seed: u32, lie: Lie, across: f32, from: i32, to: i32, r0: f32, r1: f32, cut: (bool, bool), moss: bool) {
    let limb = Limb { a: v3(0.0, 0.0, 0.0), b: v3(1.0, 0.0, 0.0), ra: r0, rb: r1, u0: (seed % 97) as f32 };
    let span = (to - from).max(1) as f32;
    let reach = r0.max(r1).ceil() as i32 + 1;
    for along in from..=to {
        let t = (along - from) as f32 / span;
        let r = lerp(r0, r1, t);
        let cy = r;
        for y in 0..=(2.0 * r).ceil() as i32 + 1 {
            for off in -reach..=reach {
                let (x, z) = match lie {
                    Lie::X => (along, across.round() as i32 + off),
                    Lie::Z => (across.round() as i32 + off, along),
                };
                let dc = match lie {
                    Lie::X => z as f32 - across,
                    Lie::Z => x as f32 - across,
                };
                let dy = y as f32 + 0.5 - cy;
                let dist = (dc * dc + dy * dy).sqrt();
                if dist > r {
                    continue;
                }
                let round = round_angle(dc, -dy);
                let end = (along == from && cut.0) || (along == to && cut.1);
                let cell = if end && dist < r - 0.05 {
                    cut_cell(wood, look, seed ^ (along as u32).wrapping_mul(31), dist, r, round, true)
                } else {
                    let n = match lie {
                        Lie::X => v3(0.0, dy, dc),
                        Lie::Z => v3(dc, dy, 0.0),
                    }
                    .norm();
                    let p = middle(x, y, z);
                    let u = (along - from) as f32;
                    let mut c = bark_cell(wood, look, seed, &limb, round, u, r, p, n, 1.0, false);
                    if c.mat == Mat::Moss && (n.y < 0.3 || !moss) {
                        c = Cell { mat: Mat::Bark, tone: (1 + (sunlight(n) * (ramp_len(look.bark) - 3) as f32).round() as i32) as u8 };
                    }
                    if moss && n.y > 0.55 && noise(seed ^ 0x3056, p.x * 0.3, 0.0, p.z * 0.3) > 1.0 - 0.3 * look.moss_amount {
                        let mt = ramp_len(look.moss) - 1;
                        c = Cell { mat: Mat::Moss, tone: (1 + (sunlight(n) * (mt - 2) as f32).round() as i32).clamp(0, mt) as u8 };
                    }
                    c
                };
                sc.set(x, y, z, cell);
            }
        }
    }
}

pub fn felled(wood: Wood, seed: u32) -> Stack {
    let look = look(wood);
    let mut d = Dice::new(seed, 0xfe1);
    let r = girth_of(wood) * d.range(0.92, 1.05);
    let len = match wood {
        Wood::Oak => 24.0,
        Wood::Pine => 34.0,
        Wood::Birch => 26.0,
        Wood::Ash => 30.0,
        Wood::Yew => 18.0,
    } + d.range(-2.0, 2.0);
    let x0 = -(len / 2.0).round() as i32;
    let x1 = x0 + len as i32;
    let r1 = (r * 0.6).max(1.2);
    let m = (len / 2.0).ceil() as i32 + 9;
    let mut sc = Sculpt::new(m, 9 + r.ceil() as i32, (2.0 * r).ceil() as i32 + 8);
    lay_stem(&mut sc, wood, &look, seed, Lie::X, 0.0, x0, x1, r, r1, (true, false), true);
    let mut plan = Plan { size: 1.0, ..Plan::default() };
    let tip = v3(x1 as f32, r1, 0.0);
    let (s1, c1) = sin_cos(d.range(0.3, 0.8));
    plan.limb(tip, tip + v3(c1 * 6.0, 1.5 + s1 * 1.5, s1 * 4.0), r1 * 0.8, 0.6);
    plan.limb(tip, tip + v3(6.0, 0.4, -d.range(2.5, 4.5)), r1 * 0.7, 0.6);
    let ends: Vec<V3> = plan.limbs.iter().map(|l| l.b).collect();
    let stubs = 2 + d.below(3);
    for k in 0..stubs {
        let x = lerp(x0 as f32 + 5.0, x1 as f32 - 3.0, (k as f32 + d.range(0.2, 0.8)) / stubs as f32);
        let rr = lerp(r, r1, (x - x0 as f32) / len);
        let (s, c) = sin_cos(d.range(-1.2, 1.2) + if k % 2 == 0 { 0.0 } else { PI });
        let out = v3(0.0, c.abs() * 0.8 + 0.2, s).norm();
        let at = v3(x, rr, 0.0);
        plan.limb(at, at + out * (rr + d.range(1.5, 2.8)) + EAST * d.range(0.5, 1.5), 0.85, 0.75);
    }
    plan.clump(Clump::round(ends[0], d.range(1.5, 1.9), 0.8).rough(0.3), &mut d);
    plan.crown = (v3(x1 as f32 + 4.0, r1 + 1.0, 0.0), v3(4.0, 2.0, 4.0));
    raster_clumps(&mut sc, &plan.clumps, seed);
    raster_limbs(&mut sc, &plan, wood, &look, seed);
    light_leaves(&mut sc, &plan, &look, seed);
    chips(&mut sc, &look, seed, v3(x0 as f32, 0.0, 0.0), r + 0.5, r + 3.5, 7);
    sc.finish(&format!("{}-felled", wood.name()), &look)
}

fn log_radius(wood: Wood) -> f32 {
    match wood {
        Wood::Oak => 2.8,
        Wood::Pine => 2.5,
        Wood::Birch => 2.4,
        Wood::Ash => 2.5,
        Wood::Yew => 2.7,
    }
}

pub fn log(wood: Wood, seed: u32) -> Stack {
    let look = look(wood);
    let mut d = Dice::new(seed, 0x109);
    let len = 12 + d.below(5) as i32;
    let r = (log_radius(wood) + d.range(-0.2, 0.2)).clamp(2.3, 3.0);
    let x0 = -len / 2;
    let x1 = x0 + len - 1;
    let mut sc = Sculpt::new(len / 2 + 2, r.ceil() as i32 + 2, (2.0 * r).ceil() as i32 + 2);
    lay_stem(&mut sc, wood, &look, seed, Lie::X, 0.0, x0, x1, r, r * 0.94, (true, true), false);
    knot(&mut sc, &look, seed, x0 + 3 + d.below((len - 6).max(1) as u32) as i32, r);
    sc.finish(&format!("{}-log", wood.name()), &look)
}

fn knot(sc: &mut Sculpt, look: &Look, seed: u32, x: i32, r: f32) {
    let y = (r + 0.2).floor() as i32;
    let z = (0..=r.ceil() as i32 + 1).rev().find(|&z| sc.solid(x, y, z));
    let Some(z) = z else { return };
    let top = ramp_len(look.bark) - 1;
    sc.set(x, y, z, Cell { mat: Mat::Bark, tone: 0 });
    for (dx, dy) in [(-1, 0), (1, 0), (0, 1)] {
        if sc.solid(x + dx, y + dy, z) && unit(seed, dx, dy, 9) < 0.8 {
            sc.set(x + dx, y + dy, z, Cell { mat: Mat::Bark, tone: (top - 1) as u8 });
        }
    }
}

pub fn log_pile(wood: Wood, seed: u32) -> Stack {
    let look = look(wood);
    let mut d = Dice::new(seed, 0x9113);
    let r = log_radius(wood).min(2.6);
    let rows: &[usize] = if d.below(2) == 0 { &[3, 2, 1] } else { &[4, 3, 2] };
    let len = 12 + d.below(3) as i32;
    let pitch = 2.0 * r;
    let mx = ((rows[0] as f32) * r + 2.0).ceil() as i32;
    let mz = len / 2 + 3;
    let height = (r * 2.0 + (rows.len() as f32 - 1.0) * r * 1.74).ceil() as i32 + 2;
    let mut sc = Sculpt::new(mx, mz, height);
    for (j, &count) in rows.iter().enumerate() {
        for i in 0..count {
            let x = (i as f32 - (count as f32 - 1.0) / 2.0) * pitch;
            let lift = j as f32 * r * 1.74;
            let front = len / 2 - d.below(2) as i32;
            let back = front - len + 1 + d.below(2) as i32;
            let rr = r * d.range(0.9, 1.04);
            let s = seed.wrapping_add((j * 7 + i) as u32 * 0x9e37);
            let mut one = Sculpt::new(mx, mz, height);
            lay_stem(&mut one, wood, &look, s, Lie::Z, x, back, front, rr, rr, (true, true), false);
            let dy = (lift + r - rr).round() as i32;
            for (px, py, pz) in one.places().collect::<Vec<_>>() {
                let c = one.get(px, py, pz);
                if c.mat != Mat::Air && !sc.solid(px, py + dy, pz) {
                    sc.set(px, py + dy, pz, c);
                }
            }
        }
    }
    sc.finish(&format!("{}-log-pile", wood.name()), &look)
}

pub fn beam(wood: Wood) -> Stack {
    let look = look(wood);
    let seed = 0xbea3 ^ wood as u32;
    let (len, half, high) = (8, 2, 4);
    let mut sc = Sculpt::new(len, half, high);
    let gt = ramp_len(look.grain) - 2;
    for y in 0..high {
        for z in -half..=half {
            for x in -len..=len {
                let cell = if x.abs() == len {
                    let dv = v3(0.0, y as f32 + 0.5 - 2.3, z as f32 + 0.3);
                    cut_cell(wood, &look, seed, dv.len(), 6.0, round_angle(dv.z, -dv.y), false)
                } else {
                    let run = (x + (unit(seed, y, z, 1) * 6.0) as i32).div_euclid(5);
                    let streak = unit(seed, y, z, run) < 0.22;
                    let adze = y == high - 1 && (x + 40).rem_euclid(4) == 0 && unit(seed, x, z, 2) < 0.5;
                    Cell { mat: Mat::Grain, tone: (gt - 1 - i32::from(streak) - i32::from(adze)).max(0) as u8 }
                };
                sc.set(x, y, z, cell);
            }
        }
    }
    sc.finish(&format!("{}-beam", wood.name()), &look)
}

pub fn planks(wood: Wood) -> Stack {
    let look = look(wood);
    let seed = 0x91a2 ^ wood as u32;
    let (len, boards, courses, width) = (11, 3, 5, 3);
    let half = (boards * (width + 1) - 1) / 2;
    let mut sc = Sculpt::new(len, half + 1, 1 + courses * 2);
    let gt = ramp_len(look.grain) - 2;
    let sticker = Cell { mat: Mat::Grain, tone: (gt - 2).max(0) as u8 };
    let across = [-len + 2, 0, len - 2];
    let mut y = 0;
    for c in 0..courses {
        for &x in &across {
            for z in -half..=half {
                sc.set(x, y, z, sticker);
            }
        }
        y += 1;
        let on = if c + 1 == courses { boards - 1 } else { boards };
        for b in 0..on {
            let z0 = -half + b * (width + 1);
            let tone = gt - 1 + if (b + c) % 2 == 0 { 0 } else { -1 };
            let sapwood = wood == Wood::Yew && unit(seed, b, c, 5) < 0.4;
            let (x0, x1) = (-len + unit(seed, b, c, 6).lt(&0.5) as i32, len - unit(seed, b, c, 7).lt(&0.5) as i32);
            for z in z0..z0 + width {
                for x in x0..=x1 {
                    let cell = if x == x0 || x == x1 {
                        let band = if sapwood && z == z0 {
                            END_SAP
                        } else if (z + c).rem_euclid(3) == 0 {
                            END_RING
                        } else {
                            END_HEART
                        };
                        Cell { mat: Mat::End, tone: band }
                    } else {
                        let run = (x + (unit(seed, z, c, 1) * 7.0) as i32).div_euclid(6);
                        let streak = unit(seed, z * 7 + c, b, run) < 0.25;
                        let knot = unit(seed, x, z, c) < 0.008;
                        let t = tone - i32::from(streak) - 2 * i32::from(knot) + i32::from(sapwood && z == z0);
                        Cell { mat: Mat::Grain, tone: t.max(0) as u8 }
                    };
                    sc.set(x, y, z, cell);
                }
            }
        }
        y += 1;
    }
    sc.finish(&format!("{}-planks", wood.name()), &look)
}

pub fn split_logs(wood: Wood, seed: u32) -> Stack {
    let look = look(wood);
    let mut d = Dice::new(seed, 0x5917);
    let (m, h) = (8, 10);
    let mut sc = Sculpt::new(m, m, h);
    let crib = [(Lie::Z, -3.4, 0.5), (Lie::Z, 3.4, 0.5), (Lie::X, -3.0, 0.25), (Lie::X, 3.0, 0.5), (Lie::Z, 0.0, 0.25), (Lie::Z, -4.0, 0.25)];
    for (k, &(lie, across, span)) in crib.iter().enumerate() {
        let r = d.range(2.6, 3.0);
        let a0 = if span > 0.3 { 0.5 } else { 0.625 } + d.range(-0.03, 0.03);
        let len = 9 + d.below(3) as i32;
        let hi = len / 2 - d.below(2) as i32;
        let lo = hi - len + 1;
        let s = seed.wrapping_add(k as u32 * 0x5bd1);
        let mut cells: Vec<(i32, i32, f32, f32)> = Vec::new();
        let reach = r.ceil() as i32;
        for dy in -reach..=reach {
            for dc in -reach..=reach {
                let (fc, fy) = (dc as f32, dy as f32);
                let dist = (fc * fc + fy * fy).sqrt();
                let ang = round_angle(fc, fy);
                if dist <= r && ((ang - a0).rem_euclid(1.0) <= span || dist < 0.5) {
                    cells.push((dc, dy, dist, ang));
                }
            }
        }
        let low = cells.iter().map(|c| c.1).min().unwrap_or(0);
        let ac = (across as f32 + d.range(-0.4, 0.4)).round() as i32;
        let at = |along: i32, dc: i32, y: i32| match lie {
            Lie::X => (along, y, ac + dc),
            Lie::Z => (ac + dc, y, along),
        };
        let fits = |sc: &Sculpt, lift: i32| {
            cells.iter().all(|&(dc, dy, _, _)| {
                (lo..=hi).all(|a| {
                    let (x, y, z) = at(a, dc, dy - low + lift);
                    sc.index(x, y, z).is_some() && !sc.solid(x, y, z)
                })
            })
        };
        let Some(lift) = (0..h).find(|&lift| fits(&sc, lift)) else { continue };
        let gt = ramp_len(look.grain) - 1;
        for &(dc, dy, dist, ang) in &cells {
            for a in lo..=hi {
                let (x, y, z) = at(a, dc, dy - low + lift);
                let cell = if a == lo || a == hi {
                    cut_cell(wood, &look, s, dist, r, ang, true)
                } else if r - dist < 0.8 {
                    let n = match lie {
                        Lie::X => v3(0.0, dy as f32, dc as f32),
                        Lie::Z => v3(dc as f32, dy as f32, 0.0),
                    }
                    .norm();
                    let limb = Limb { a: v3(0.0, 0.0, 0.0), b: SOUTH, ra: r, rb: r, u0: k as f32 * 5.0 };
                    match bark_cell(wood, &look, s, &limb, ang, a as f32, r, middle(x, y, z), n, 1.0, false) {
                        c if c.mat == Mat::Moss => Cell { mat: Mat::Bark, tone: 2 },
                        c => c,
                    }
                } else {
                    let streak = unit(s, dc, dy, (a + 40).div_euclid(3)) < 0.3;
                    Cell { mat: Mat::Grain, tone: (gt - 1 - i32::from(streak)).max(0) as u8 }
                };
                sc.set(x, y, z, cell);
            }
        }
    }
    chips(&mut sc, &look, seed, v3(0.0, 0.0, 0.0), 6.0, 7.8, 6);
    sc.finish(&format!("{}-split", wood.name()), &look)
}

const DEEP: &[char] = &['k', 'K', 'Z', 'X', 'g', 'f', 'D', 'F', 'n', 'b', 'I', 's', 'x', 'S', 'd', '(', '!'];

pub fn soft_outline(im: &mut Img) {
    let deep: Vec<Rgb> = DEEP.iter().filter_map(|&c| ink(c)).collect();
    let (w, h) = (im.w, im.h);
    let mut out = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if im.get(x, y).is_some() {
                continue;
            }
            let near = [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]
                .iter()
                .filter_map(|&(a, b)| im.get(a, b))
                .min_by_key(|c| u32::from(c[0]) + u32::from(c[1]) + u32::from(c[2]));
            if let Some(c) = near {
                let want = [f32::from(c[0]) * 0.42, f32::from(c[1]) * 0.42, f32::from(c[2]) * 0.42];
                let dist = |a: &Rgb| -> f32 { (0..3).map(|i| (f32::from(a[i]) - want[i]) * (f32::from(a[i]) - want[i])).sum() };
                if let Some(b) = deep.iter().copied().min_by(|a, b| dist(a).total_cmp(&dist(b))) {
                    out.push((x, y, b));
                }
            }
        }
    }
    for (x, y, c) in out {
        im.set(x, y, c);
    }
}

#[cfg(test)]
#[path = "../../../tests/render/stack_art_wood__tests.rs"]
mod tests;
