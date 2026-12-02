//! The 3D world's pieces as pixel stacks.
//!
//! The realm stands its castles and places as set pieces (`realm_mono`):
//! boxes, pyramids and cones of a kind, in kingdom pixels. Filled into a
//! block grid, the same pieces are a pixel stack (`render::stack`), drawn in
//! the game's inks from any camera: the 2D map's castle is the 3D castle,
//! not a picture of it drawn apart. Each kind keeps one letter and a ramp
//! made from its capture colour, dark to light, every step the nearest ink.

use angel_stage::set::Kind;

use super::realm_mono::Piece;
use crate::render::overworld::ink;
use crate::render::stack::{Grain, Stack};

pub fn grain(kind: Kind) -> Grain {
    match kind {
        Kind::Stone | Kind::Brick | Kind::Rock => Grain::Masonry,
        Kind::Wood | Kind::Door | Kind::Trunk => Grain::Planks,
        Kind::Roof | Kind::Thatch | Kind::Slate => Grain::Rows,
        Kind::Window | Kind::Fire | Kind::Metal => Grain::Plain,
        _ => Grain::Mottle,
    }
}

fn inks() -> &'static [(char, [f32; 3])] {
    static INKS: std::sync::OnceLock<Vec<(char, [f32; 3])>> = std::sync::OnceLock::new();
    INKS.get_or_init(|| {
        (33u8..127)
            .map(char::from)
            .filter_map(|c| ink::ink(c).filter(|rgb| !ink::is_signal(*rgb)).map(|rgb| (c, [f32::from(rgb[0]), f32::from(rgb[1]), f32::from(rgb[2])])))
            .collect()
    })
}

fn nearest(c: [f32; 3]) -> char {
    let d = |p: [f32; 3]| {
        let r = (c[0] + p[0]) / 2.0;
        let (dr, dg, db) = (c[0] - p[0], c[1] - p[1], c[2] - p[2]);
        (2.0 + r / 256.0) * dr * dr + 4.0 * dg * dg + (2.0 + (255.0 - r) / 256.0) * db * db
    };
    inks().iter().min_by(|a, b| d(a.1).total_cmp(&d(b.1))).map_or('k', |i| i.0)
}

pub fn ramp(kind: Kind) -> Vec<char> {
    let [r, g, b] = kind.capture();
    let levels: &[f32] = match kind {
        Kind::Window | Kind::Fire => &[0.9, 1.1, 1.3],
        _ => &[0.35, 0.5, 0.65, 0.8, 0.95, 1.1, 1.25],
    };
    let mut out: Vec<char> = Vec::new();
    for &l in levels {
        let c = nearest([(f32::from(r) * l).min(255.0), (f32::from(g) * l).min(255.0), (f32::from(b) * l).min(255.0)]);
        if out.last() != Some(&c) {
            out.push(c);
        }
    }
    out
}

fn inside(p: &Piece, x: f32, y: f32, z: f32) -> bool {
    let t = (y - p.at[1]) / p.size[1].max(1e-3);
    if !(0.0..=1.0).contains(&t) {
        return false;
    }
    let (s, c) = (-p.turn).to_radians().sin_cos();
    let (dx, dz) = (x - p.at[0], z - p.at[2]);
    let (lx, lz) = (dx * c + dz * s, -dx * s + dz * c);
    let (hx, hz) = (p.size[0] / 2.0, p.size[2] / 2.0);
    match p.shape {
        "pyramid" => lx.abs() <= hx * (1.0 - t) && lz.abs() <= hz * (1.0 - t),
        s if s.starts_with("cone") => {
            let (rx, rz) = (hx * (1.0 - t), hz * (1.0 - t));
            rx > 0.0 && rz > 0.0 && (lx / rx).powi(2) + (lz / rz).powi(2) <= 1.0
        }
        _ => lx.abs() <= hx && lz.abs() <= hz,
    }
}

pub fn stack_of(name: &str, pieces: &[Piece], voxel: f32) -> Stack {
    let v = voxel.max(0.5);
    let feet: Vec<[f32; 4]> = pieces.iter().map(Piece::footprint).collect();
    let x0 = feet.iter().map(|f| f[0]).fold(f32::INFINITY, f32::min);
    let z0 = feet.iter().map(|f| f[1]).fold(f32::INFINITY, f32::min);
    let x1 = feet.iter().map(|f| f[2]).fold(f32::NEG_INFINITY, f32::max);
    let z1 = feet.iter().map(|f| f[3]).fold(f32::NEG_INFINITY, f32::max);
    let y0 = pieces.iter().map(|p| p.at[1]).fold(f32::INFINITY, f32::min);
    let y1 = pieces.iter().map(Piece::top).fold(f32::NEG_INFINITY, f32::max);
    if !(x1 > x0 && z1 > z0 && y1 > y0) {
        return Stack::new(name, 1, 1, 1);
    }
    let (nx, nz, ny) = (((x1 - x0) / v).ceil() as usize, ((z1 - z0) / v).ceil() as usize, ((y1 - y0) / v).ceil() as usize);
    let mut stack = Stack::new(name, nx, nz, ny);
    let mut letters: Vec<(Kind, u8)> = Vec::new();
    for (p, f) in pieces.iter().zip(&feet) {
        let letter = match letters.iter().find(|(k, _)| *k == p.kind) {
            Some((_, l)) => *l,
            None => {
                let l = b'A' + letters.len() as u8;
                letters.push((p.kind, l));
                stack.set_ramp(l, ramp(p.kind));
                stack.set_grain(l, grain(p.kind));
                l
            }
        };
        let bx = (((f[0] - x0) / v).floor().max(0.0) as usize, (((f[2] - x0) / v).ceil() as usize).min(nx));
        let bz = (((f[1] - z0) / v).floor().max(0.0) as usize, (((f[3] - z0) / v).ceil() as usize).min(nz));
        let by = (((p.at[1] - y0) / v).floor().max(0.0) as usize, (((p.top() - y0) / v).ceil() as usize).min(ny));
        for y in by.0..by.1 {
            for z in bz.0..bz.1 {
                for x in bx.0..bx.1 {
                    let (px, py, pz) = (x0 + (x as f32 + 0.5) * v, y0 + (y as f32 + 0.5) * v, z0 + (z as f32 + 0.5) * v);
                    if inside(p, px, py, pz) {
                        stack.set(x, y, z, letter);
                    }
                }
            }
        }
    }
    stack
}

pub fn ramp_of(c: [f32; 3]) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    for l in [0.3f32, 0.42, 0.55, 0.68, 0.8, 0.92, 1.04, 1.15] {
        let ch = nearest([(c[0] * 255.0 * l).min(255.0), (c[1] * 255.0 * l).min(255.0), (c[2] * 255.0 * l).min(255.0)]);
        if out.last() != Some(&ch) {
            out.push(ch);
        }
    }
    out
}

pub fn works_ramp(material: &str) -> Vec<char> {
    works_ramp_str(material).chars().collect()
}

pub fn works_ramp_str(material: &str) -> &'static str {
    match material {
        "lead" => "xSuUvV",
        "slate" => "d(xSuUvV",
        "iron" => "kKXgjG",
        m if crate::render::overworld::keep_flat::material_colour(m).is_none() => "nbIPrRo",
        _ => "XuUviHTT",
    }
}

pub fn works_stack(castle: &crate::world::works::Castle, laid: u32, voxel: f32) -> (Stack, [f32; 2]) {
    works_stack_but(castle, laid, &[], voxel)
}

pub fn works_stack_but(castle: &crate::world::works::Castle, laid: u32, lost: &[u32], voxel: f32) -> (Stack, [f32; 2]) {
    let v = voxel.max(0.5);
    let stones: Vec<&crate::world::works::Stone> = castle.stones[..(laid as usize).min(castle.stones.len())]
        .iter()
        .enumerate()
        .filter(|(i, _)| lost.binary_search(&(*i as u32)).is_err())
        .map(|(_, s)| s)
        .collect();
    let world = |p: [f32; 3]| castle.world(p);
    let all: Vec<[[f32; 3]; 8]> = stones.iter().map(|s| s.corners().map(world)).collect();
    let [bx0, by0, bz0, bx1, by1, bz1] = castle.bounds;
    let lo = world([bx0, by1, bz0]);
    let hi = world([bx1, by0, bz1]);
    let (x0, y0, z0) = (lo[0].min(hi[0]), lo[1].min(hi[1]), lo[2].min(hi[2]));
    let (x1, y1, z1) = (lo[0].max(hi[0]), lo[1].max(hi[1]), lo[2].max(hi[2]));
    let (nx, ny, nz) = (((x1 - x0) / v).ceil().max(1.0) as usize, ((y1 - y0) / v).ceil().max(1.0) as usize, ((z1 - z0) / v).ceil().max(1.0) as usize);
    let mut stack = Stack::new(&castle.id, nx, nz, ny);
    let mut keyed: Vec<u8> = Vec::new();
    for (&stone, corners) in stones.iter().zip(&all) {
        let m = stone.mat;
        let face = b'!' + (m % 45) * 2;
        let joint = face + 1;
        if !keyed.contains(&m) {
            keyed.push(m);
            let name = castle.materials.get(usize::from(m)).map_or("", String::as_str);
            let r = works_ramp(name);
            let dark: Vec<char> = std::iter::once(r[0]).chain(r.iter().copied().take(r.len().saturating_sub(1))).collect();
            stack.set_ramp(face, r);
            stack.set_ramp(joint, dark);
        }
        let lo3 = [0, 1, 2].map(|k| corners.iter().map(|c| c[k]).fold(f32::INFINITY, f32::min));
        let hi3 = [0, 1, 2].map(|k| corners.iter().map(|c| c[k]).fold(f32::NEG_INFINITY, f32::max));
        let boxy = matches!(stone.shape, crate::world::works::Shape::Box(_));
        let planes = if boxy { Vec::new() } else { hull(corners) };
        let range = |a: f32, b: f32, o: f32, n: usize| (((a - o) / v).round().max(0.0) as usize, (((b - o) / v).round() as usize).min(n));
        let (rx, ry, rz) = (range(lo3[0], hi3[0], x0, nx), range(lo3[1], hi3[1], y0, ny), range(lo3[2], hi3[2], z0, nz));
        let rx = if rx.1 <= rx.0 { (rx.0.min(nx - 1), rx.0.min(nx - 1) + 1) } else { rx };
        let ry = if ry.1 <= ry.0 { (ry.0.min(ny - 1), ry.0.min(ny - 1) + 1) } else { ry };
        let rz = if rz.1 <= rz.0 { (rz.0.min(nz - 1), rz.0.min(nz - 1) + 1) } else { rz };
        for y in ry.0..ry.1 {
            for z in rz.0..rz.1 {
                for x in rx.0..rx.1 {
                    if !boxy {
                        let p = [x0 + (x as f32 + 0.5) * v, y0 + (y as f32 + 0.5) * v, z0 + (z as f32 + 0.5) * v];
                        if planes.iter().any(|(n, d)| n[0] * p[0] + n[1] * p[1] + n[2] * p[2] > d + v * 0.5) {
                            continue;
                        }
                    }
                    let edge = (y == ry.0 && ry.1 - ry.0 >= 2) || (x == rx.0 && rx.1 - rx.0 >= 3) || (z == rz.0 && rz.1 - rz.0 >= 3);
                    stack.set(x, y, z, if edge { joint } else { face });
                }
            }
        }
    }
    (stack, [x0, z0])
}

pub fn falsework_into(stack: &mut Stack, castle: &crate::world::works::Castle, laid: u32, built: u32, voxel: f32) {
    use crate::world::works::Work;
    let v = voxel.max(0.5);
    let [bx0, by0, bz0, bx1, by1, _] = castle.bounds;
    let lo = castle.world([bx0, by1, bz0]);
    let hi = castle.world([bx1, by0, bz0]);
    let (x0, y0, z0) = (lo[0].min(hi[0]), lo[1], lo[2].min(hi[2]));
    const POLE: u8 = 200;
    const DECK: u8 = 201;
    stack.set_ramp(POLE, vec!['b', 'I', 'P', 'r']);
    stack.set_ramp(DECK, vec!['I', 'P', 'r', 'o', 'O']);
    stack.set_grain(DECK, Grain::Planks);
    let cell = |p: [f32; 3]| {
        let q = castle.world(p);
        (((q[0] - x0) / v).floor() as i32, ((q[1] - y0) / v).floor() as i32, ((q[2] - z0) / v).floor() as i32)
    };
    let put = |stack: &mut Stack, (x, y, z): (i32, i32, i32), l: u8| {
        if x >= 0 && y >= 0 && z >= 0 && (x as usize) < stack.x && (y as usize) < stack.y && (z as usize) < stack.z && stack.at(x, y, z) == 0 {
            stack.set(x as usize, y as usize, z as usize, l);
        }
    };
    for f in castle.falsework.iter().filter(|f| f.appears <= built.max(laid) && laid < f.gone) {
        if !matches!(f.kind, Work::Scaffold | Work::Centring) {
            continue;
        }
        let [fx0, fy0, fz0, fx1, fy1, fz1] = f.bx.map(|c| f32::from(c) / 100.0);
        let (a, b) = (cell([fx0, fy1, fz0]), cell([fx1, fy0, fz1]));
        let (xa, xb) = (a.0.min(b.0), a.0.max(b.0));
        let (za, zb) = (a.2.min(b.2), a.2.max(b.2));
        let (ya, yb) = (a.1.min(b.1), a.1.max(b.1).max(a.1.min(b.1) + 1));
        for (x, z) in [(xa, za), (xb, za), (xa, zb), (xb, zb)] {
            for y in ya..=yb {
                put(stack, (x, y, z), POLE);
            }
        }
        let mut decks = vec![yb];
        if yb - ya > 6 {
            decks.push((ya + yb) / 2);
        }
        for y in decks {
            for z in za..=zb {
                for x in xa..=xb {
                    put(stack, (x, y, z), DECK);
                }
            }
        }
    }
}

fn hull(c: &[[f32; 3]; 8]) -> Vec<([f32; 3], f32)> {
    let mid = [0, 1, 2].map(|k| c.iter().map(|p| p[k]).sum::<f32>() / 8.0);
    let faces = [[0, 1, 2, 3], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]];
    let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let mut out = Vec::new();
    for f in faces {
        let q = f.map(|i| c[i]);
        let mut n = [0.0; 3];
        for (a, b, d) in [(0, 1, 2), (0, 1, 3), (0, 2, 3), (1, 2, 3)] {
            let m = cross(sub(q[b], q[a]), sub(q[d], q[a]));
            if dot(m, m) > dot(n, n) {
                n = m;
            }
        }
        let len = dot(n, n).sqrt();
        if len < 1e-6 {
            continue;
        }
        let mut n = [n[0] / len, n[1] / len, n[2] / len];
        let mut d = dot(n, q[0]);
        if dot(n, mid) > d {
            n = [-n[0], -n[1], -n[2]];
            d = -d;
        }
        out.push((n, d));
    }
    out
}

#[cfg(test)]
#[path = "../../tests/world3d/stacked__tests.rs"]
mod tests;
