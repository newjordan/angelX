//! Pixel stacks drawn at runtime from any camera.
//!
//! A pixel stack is a small voxel model in the game's own inks: horizontal
//! layers of letter grids, each letter a block with a ramp of inks from dark
//! to light (`tools/propbake/stack.js` writes them from the propbake models;
//! `crates/delve/assets/stacks/*.stack`). Where the propbake sheets are baked
//! offline from one camera, a stack is drawn here at any yaw and pitch, so a
//! prop turns with the camera, and later the world with it.
//!
//! The draw is a painter's splat, nearest-pixel and palette-exact: every
//! block that shows a face is projected, sorted far to near, and painted as a
//! top face (the bright end of its ramp) over a side face lit by a light fixed
//! in the world, so the shading stays put while the camera goes round. It is
//! plain CPU work into an `Img`, so it draws the same natively and in a
//! browser seat.

use crate::render::overworld::ink::Img;

#[derive(Clone, Debug)]
pub struct Stack {
    pub name: String,
    pub x: usize,
    pub z: usize,
    pub y: usize,
    cells: Vec<u8>,
    ramps: Vec<(u8, Vec<char>)>,
    grains: Vec<(u8, Grain)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grain {
    Plain,
    Masonry,
    Mottle,
    Planks,
    Rows,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub yaw: f32,
    pub pitch: f32,
    pub scale: f32,
}

impl View {
    pub const FRONT: View = View { yaw: 0.0, pitch: 0.95, scale: 1.0 };
}

const LIGHT: [f32; 3] = [-0.5, 0.45, 0.74];

/// Where a lattice meets the screen: all that [`Stack::render`] works out
/// from a [`View`] and a lattice's size. Kept apart from the painting so a
/// caller can find a block in the picture with the very sums the painter
/// used (a label set beside a layer, a mark set on a block).
#[derive(Clone, Copy, Debug)]
pub struct Rig {
    sin_y: f32,
    cos_y: f32,
    sin_p: f32,
    cos_p: f32,
    s: f32,
    cx: f32,
    cz: f32,
    /// The lattice's middle on its floor, in the picture's pixels.
    pub origin: (i32, i32),
    /// The picture's size.
    pub size: (i32, i32),
    /// How wide a block's top face is drawn, how tall, and how tall its
    /// sides are.
    pub face: (i32, i32, i32),
}

impl Rig {
    fn new(x: usize, z: usize, y: usize, view: View) -> Rig {
        let snap = |v: f32| if v.abs() < 1e-4 { 0.0 } else if (v.abs() - 1.0).abs() < 1e-4 { v.signum() } else { v };
        let (sin_y, cos_y) = view.yaw.sin_cos();
        let (sin_y, cos_y) = (snap(sin_y), snap(cos_y));
        let pitch = view.pitch.clamp(0.0, std::f32::consts::FRAC_PI_2);
        let (sin_p, cos_p) = pitch.sin_cos();
        let s = view.scale.max(0.25);
        let (cx, cz) = (x as f32 / 2.0, z as f32 / 2.0);
        let reach = (cx * cx + cz * cz).sqrt();
        let fw = ((sin_y.abs() + cos_y.abs()) * s).ceil().max(1.0) as i32;
        let top_h = ((sin_y.abs() + cos_y.abs()) * s * sin_p).ceil().max(1.0) as i32;
        let side_h = (s * cos_p).ceil() as i32;
        let w = (2.0 * reach * s).ceil() as i32 + fw + 4;
        let h = (2.0 * reach * s * sin_p + y as f32 * s * cos_p).ceil() as i32 + top_h + side_h + 4;
        let origin = (w / 2, (reach * s * sin_p + y as f32 * s * cos_p).ceil() as i32 + top_h / 2 + 2);
        Rig { sin_y, cos_y, sin_p, cos_p, s, cx, cz, origin, size: (w, h), face: (fw, top_h, side_h) }
    }

    /// A block's place in the picture: how near the eye it is (far is
    /// small), and the centre of its top face.
    fn place(&self, x: i32, y: i32, z: i32) -> (f32, i32, i32) {
        let (dx, dz) = (x as f32 + 0.5 - self.cx, z as f32 + 0.5 - self.cz);
        let rx = dx * self.cos_y - dz * self.sin_y;
        let rz = dx * self.sin_y + dz * self.cos_y;
        let sx = self.origin.0 as f32 + rx * self.s;
        let sy = self.origin.1 as f32 + rz * self.s * self.sin_p - (y as f32 + 1.0) * self.s * self.cos_p;
        let near = rz * self.cos_p + y as f32 * self.sin_p;
        (near, sx.round() as i32, sy.round() as i32)
    }
}

impl Stack {
    /// Where a block is in the picture [`Stack::render`] draws with this
    /// view: the centre of its top face, from the picture's top left corner.
    pub fn screen_of(&self, view: View, x: i32, y: i32, z: i32) -> (i32, i32) {
        let (_, sx, sy) = Rig::new(self.x, self.z, self.y, view).place(x, y, z);
        (sx, sy)
    }

    pub fn parse(text: &str) -> Result<Stack, String> {
        let mut name = String::new();
        let (mut sx, mut sz, mut sy) = (0, 0, 0);
        let mut ramps = Vec::new();
        let mut cells: Vec<u8> = Vec::new();
        let mut layer: Option<usize> = None;
        let mut row = 0;
        for line in text.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let mut words = line.split_whitespace();
            let directive = if line.contains(' ') { words.next() } else { None };
            match directive {
                Some("stack") => name = words.next().unwrap_or("").to_string(),
                Some("size") => {
                    let mut n = || words.next().and_then(|w| w.parse::<usize>().ok()).ok_or("size wants three numbers");
                    (sx, sz, sy) = (n()?, n()?, n()?);
                    cells = vec![0; sx * sz * sy];
                }
                Some("key") => {
                    let letter = words.next().and_then(|w| w.bytes().next()).ok_or("key wants a letter")?;
                    let ramp: Vec<char> = words.next().ok_or("key wants a ramp")?.chars().collect();
                    if ramp.is_empty() {
                        return Err(format!("key {} has no ramp", letter as char));
                    }
                    ramps.push((letter, ramp));
                }
                Some("layer") => {
                    layer = Some(words.next().and_then(|w| w.parse().ok()).ok_or("layer wants a number")?);
                    row = 0;
                }
                _ => {
                    let y = layer.ok_or("a row before any layer")?;
                    if y >= sy || row >= sz || line.len() > sx {
                        return Err(format!("row {row} of layer {y} is outside the size"));
                    }
                    for (x, b) in line.bytes().enumerate() {
                        if b != b'.' {
                            cells[(y * sz + row) * sx + x] = b;
                        }
                    }
                    row += 1;
                }
            }
        }
        if cells.is_empty() {
            return Err("no size".into());
        }
        if let Some(&b) = cells.iter().find(|&&b| b != 0 && !ramps.iter().any(|(l, _)| *l == b)) {
            return Err(format!("letter {} has no key", b as char));
        }
        Ok(Stack { name, x: sx, z: sz, y: sy, cells, ramps, grains: Vec::new() })
    }

    pub fn new(name: &str, x: usize, z: usize, y: usize) -> Stack {
        Stack { name: name.to_string(), x, z, y, cells: vec![0; x * z * y], ramps: Vec::new(), grains: Vec::new() }
    }

    pub fn set(&mut self, x: usize, y: usize, z: usize, letter: u8) {
        if x < self.x && y < self.y && z < self.z {
            self.cells[(y * self.z + z) * self.x + x] = letter;
        }
    }

    pub fn with_ramp(&self, letter: u8, ramp: Vec<char>) -> Stack {
        let mut out = self.clone();
        out.set_ramp(letter, ramp);
        out
    }

    pub fn set_grain(&mut self, letter: u8, grain: Grain) {
        match self.grains.iter_mut().find(|(l, _)| *l == letter) {
            Some((_, g)) => *g = grain,
            None => self.grains.push((letter, grain)),
        }
    }

    fn grain_at(&self, letter: u8, x: i32, y: i32, z: i32, top: bool) -> i32 {
        let grain = self.grains.iter().find(|(l, _)| *l == letter).map_or(Grain::Plain, |(_, g)| *g);
        let h = {
            let mut v = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA6B) ^ (z as u32).wrapping_mul(0xC2B2_AE35);
            v ^= v >> 15;
            v.wrapping_mul(0x2C1B_3C6D) >> 24
        };
        match grain {
            Grain::Plain => 0,
            Grain::Masonry if top => if h % 9 == 0 { -1 } else { 0 },
            Grain::Masonry => {
                let course = y.div_euclid(3);
                if y.rem_euclid(3) == 0 {
                    -1
                } else if (x + z + course * 2).rem_euclid(5) == 0 {
                    -1
                } else if h % 13 == 0 {
                    1
                } else {
                    0
                }
            }
            Grain::Mottle => if h % 17 == 0 { -1 } else if h % 23 == 0 { 1 } else { 0 },
            Grain::Planks if top => 0,
            Grain::Planks => if (x + z).rem_euclid(3) == 0 { -1 } else { 0 },
            Grain::Rows => if y.rem_euclid(2) == 0 { -1 } else { 0 },
        }
    }

    pub fn set_ramp(&mut self, letter: u8, ramp: Vec<char>) {
        if ramp.is_empty() {
            return;
        }
        match self.ramps.iter_mut().find(|(l, _)| *l == letter) {
            Some((_, r)) => *r = ramp,
            None => self.ramps.push((letter, ramp)),
        }
    }

    pub fn without(&self, letters: &[u8]) -> Stack {
        let mut out = self.clone();
        for c in out.cells.iter_mut() {
            if letters.contains(c) {
                *c = 0;
            }
        }
        out
    }

    pub fn at(&self, x: i32, y: i32, z: i32) -> u8 {
        if x < 0 || y < 0 || z < 0 || x as usize >= self.x || y as usize >= self.y || z as usize >= self.z {
            return 0;
        }
        self.cells[(y as usize * self.z + z as usize) * self.x + x as usize]
    }

    fn ramp(&self, letter: u8) -> Option<&[char]> {
        self.ramps.iter().find(|(l, _)| *l == letter).map(|(_, r)| r.as_slice())
    }

    fn shell(&self) -> Vec<(i32, i32, i32, u8)> {
        let mut out = Vec::new();
        for y in 0..self.y as i32 {
            for z in 0..self.z as i32 {
                for x in 0..self.x as i32 {
                    let b = self.at(x, y, z);
                    if b == 0 {
                        continue;
                    }
                    let open = [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)]
                        .iter()
                        .any(|(dx, dy, dz)| self.at(x + dx, y + dy, z + dz) == 0);
                    if open {
                        out.push((x, y, z, b));
                    }
                }
            }
        }
        out
    }

    pub fn render(&self, view: View) -> (Img, (i32, i32)) {
        let rig = Rig::new(self.x, self.z, self.y, view);
        let Rig { sin_y, cos_y, origin, face: (fw, top_h, side_h), .. } = rig;
        let (w, h) = rig.size;
        let toward = (sin_y, cos_y);
        let across = |n: (f32, f32)| n.0 * cos_y - n.1 * sin_y;
        let sides = [(1.0f32, 0.0f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)];
        let lit = |n: (f32, f32), up: f32| -> f32 {
            let d = n.0 * LIGHT[0] + n.1 * LIGHT[1] + up * LIGHT[2];
            (0.12 + 0.88 * (d * 0.5 + 0.5)).clamp(0.0, 1.0)
        };
        let seen: Vec<(f32, f32)> = sides.iter().copied().filter(|n| n.0 * toward.0 + n.1 * toward.1 > 1e-3).collect();
        let left_face = seen.iter().copied().filter(|n| across(*n) <= 1e-3).max_by(|a, b| (a.0 * toward.0 + a.1 * toward.1).total_cmp(&(b.0 * toward.0 + b.1 * toward.1)));
        let right_face = seen.iter().copied().filter(|n| across(*n) > 1e-3).max_by(|a, b| (a.0 * toward.0 + a.1 * toward.1).total_cmp(&(b.0 * toward.0 + b.1 * toward.1)));
        let mut blocks: Vec<(f32, i32, i32, u8, i32, i32, i32)> = self
            .shell()
            .into_iter()
            .map(|(x, y, z, b)| {
                let (near, sx, sy) = rig.place(x, y, z);
                (near, sx, sy, b, x, y, z)
            })
            .collect();
        blocks.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut im = Img::new(w, h);
        for (_, sx, sy, b, x, y, z) in blocks {
            let Some(ramp) = self.ramp(b).filter(|r| !r.is_empty()) else { continue };
            let last = ramp.len() as i32 - 1;
            let step = |level: f32, by: i32| ramp[((level * last as f32).round() as i32 + by).clamp(0, last) as usize];
            let side_grain = self.grain_at(b, x, y, z, false);
            let open = |n: (f32, f32)| self.at(x + n.0 as i32, y, z + n.1 as i32) == 0;
            let foot = |n: (f32, f32)| y > 0 && self.at(x + n.0 as i32, y - 1, z + n.1 as i32) != 0;
            let shade = |n: (f32, f32)| if open(n) { step(lit(n, 0.0), side_grain - i32::from(foot(n))) } else { ramp[0] };
            let left = sx - fw / 2;
            let top = sy - top_h / 2;
            if side_h > 0 {
                match (left_face, right_face) {
                    (Some(l), Some(r)) => {
                        let half = (fw + 1) / 2;
                        im.rect(left, top + top_h, half, side_h, shade(l));
                        im.rect(left + half, top + top_h, fw - half, side_h, shade(r));
                    }
                    (Some(n), None) | (None, Some(n)) => im.rect(left, top + top_h, fw, side_h, shade(n)),
                    (None, None) => {}
                }
            }
            let top_open = self.at(x, y + 1, z) == 0;
            let rim = seen.iter().any(|n| open(*n) && self.at(x + n.0 as i32, y + 1, z + n.1 as i32) == 0);
            let walls = sides.iter().filter(|n| self.at(x + n.0 as i32, y + 1, z + n.1 as i32) != 0).count() as i32;
            let face = if top_open { step(lit((0.0, 0.0), 1.0), self.grain_at(b, x, y, z, true) + i32::from(rim && walls == 0) - walls.min(2)) } else { ramp[0] };
            im.rect(left, top, fw, top_h, face);
        }
        (im, origin)
    }
}

pub fn outline_soft(im: &mut Img) {
    let (w, h) = (im.w, im.h);
    let px: Vec<Option<crate::render::overworld::ink::Rgb>> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| im.get(x, y)).collect();
    let at = |x: i32, y: i32| if x >= 0 && y >= 0 && x < w && y < h { px[(y * w + x) as usize] } else { None };
    for y in 0..h {
        for x in 0..w {
            if at(x, y).is_some() {
                continue;
            }
            let Some(c) = at(x, y + 1).or(at(x - 1, y)).or(at(x + 1, y)).or(at(x, y - 1)) else { continue };
            let deep = [f32::from(c[0]) * 0.34 + 6.0, f32::from(c[1]) * 0.34 + 7.0, f32::from(c[2]) * 0.34 + 16.0];
            im.set(x, y, crate::render::overworld::ink::nearest_plain(deep));
        }
    }
}

pub fn outline(im: &mut Img, ink: char) {
    let (w, h) = (im.w, im.h);
    let drawn: Vec<bool> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| im.get(x, y).is_some()).collect();
    let at = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && drawn[(y * w + x) as usize];
    for y in 0..h {
        for x in 0..w {
            if !at(x, y) && (at(x - 1, y) || at(x + 1, y) || at(x, y - 1) || at(x, y + 1)) {
                im.put(x, y, ink);
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/render/stack__tests.rs"]
mod tests;
