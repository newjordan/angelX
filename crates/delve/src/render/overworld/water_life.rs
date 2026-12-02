//! Water drawn living (`world::weather`, `ambient`): the Keep's moat, and
//! the puddles a shower leaves. The surface takes the sky: slate with blue
//! glancing off it under a clear sky, a sparkle of sun, grey and darker
//! under rain; the far bank's shadow lies in it; little waves lap the near
//! shore; light runs over it in drifting dashes with the wind; rain rings
//! it. In spring and summer lily pads float in its quiet edges, in autumn
//! fallen leaves drift on it, and in winter it freezes over, pale, with
//! snow on the ice.
//!
//! A pure function of the world pixel, the tick and the air, so every seat
//! draws the same water; nothing of it is kept.

use super::ambient::Air;
use super::ink::{Img, Rgb, hash, ink};
use crate::world::weather::Season;

const HZ: f64 = crate::rules::HZ as f64;

pub struct Water {
    air: Air,
    t: f64,
    drift: f64,
    clear: bool,
    grey: bool,
    inks: Inks,
    pads: std::cell::Cell<(i32, i32, u32)>,
    dashes: std::cell::Cell<(i32, i32, u32)>,
    leaves: std::cell::Cell<(i32, i32, u32)>,
}

struct Inks {
    deep: Rgb,
    surface: Rgb,
    shade: Rgb,
    light: Rgb,
    sky: Rgb,
    pale: Rgb,
    glint: Rgb,
    ice: Rgb,
    ice_light: Rgb,
    ice_crack: Rgb,
    snow: Rgb,
    pad: Rgb,
    pad_light: Rgb,
    lily: Rgb,
    blush: Rgb,
    leaf: [Rgb; 3],
}

fn k(ch: char) -> Rgb {
    ink(ch).unwrap_or([0, 0, 0])
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shore {
    pub below_bank: u8,
    pub above_bank: bool,
}

impl Water {
    pub fn new(air: &Air) -> Water {
        let secs = air.tick as f64 / HZ;
        let sky = &air.sky;
        let push = 1.0;
        Water {
            air: *air,
            t: secs % 86_400.0,
            drift: (secs * 5.0 * push) % 1_000_000.0,
            clear: sky.grey < 0.3 && sky.cloud < 0.3 && sky.mist < 0.4,
            grey: sky.grey > 0.6,
            inks: Inks {
                deep: k('x'),
                surface: k('S'),
                shade: k('s'),
                light: k('u'),
                sky: k('Q'),
                pale: k('v'),
                glint: k('W'),
                ice: k('U'),
                ice_light: k('v'),
                ice_crack: k('u'),
                snow: k('W'),
                pad: k('l'),
                pad_light: k('y'),
                lily: k('W'),
                blush: k('+'),
                leaf: [k('o'), k('R'), k('O')],
            },
            pads: std::cell::Cell::new((i32::MIN, 0, 0)),
            dashes: std::cell::Cell::new((i32::MIN, 0, 0)),
            leaves: std::cell::Cell::new((i32::MIN, 0, 0)),
        }
    }

    fn cell_hash(memo: &std::cell::Cell<(i32, i32, u32)>, cx: i32, cy: i32, salt: u32) -> u32 {
        let (mx, my, h) = memo.get();
        if (mx, my) == (cx, cy) {
            return h;
        }
        let h = hash(cx, cy, salt);
        memo.set((cx, cy, h));
        h
    }

    pub fn frozen(&self, wx: i32, wy: i32) -> bool {
        let y = &self.air.year;
        match self.air.look(wx, wy) {
            Season::Winter => y.season != Season::Winter || y.through > 0.08,
            _ => false,
        }
    }

    pub fn surface(&self, wx: i32, wy: i32, shore: Shore) -> Rgb {
        let i = &self.inks;
        if self.frozen(wx, wy) {
            return self.ice(wx, wy, shore);
        }
        match shore.below_bank {
            0 => return i.shade,
            1 => return if hash(wx, wy, 0x5ab) % 5 == 0 { i.shade } else { i.deep },
            _ => {}
        }
        let t = self.t;
        if shore.above_bank {
            let lap = (f64::from(wx) * 0.23 - t * 1.9).sin() + 0.6 * (f64::from(wx) * 0.071 + t * 0.7).sin();
            return if lap > 0.95 { i.pale } else if lap > 0.35 { i.light } else { i.surface };
        }
        let season = self.air.look(wx, wy);
        if matches!(season, Season::Spring | Season::Summer)
            && let Some(c) = self.pad(wx, wy, season)
        {
            return c;
        }
        if wy % 2 == 0 {
            let x = f64::from(wx) - self.drift;
            let cell = (x / 7.0).floor() as i32;
            let within = x - f64::from(cell) * 7.0;
            let h = Self::cell_hash(&self.dashes, cell, wy >> 1, 0x5e1f);
            let round = t * 0.45 + f64::from(h % 1000) / 1000.0;
            let lit = (h >> 10) % 100 < if self.grey { 16 } else { 22 } && round.fract() < 0.45;
            if lit && within < 3.0 {
                return if self.clear && (h >> 17) % 3 == 0 { i.sky } else if (h >> 20) % 9 == 0 && self.clear { i.pale } else { i.light };
            }
        }
        if self.clear && wy % 2 == 0 {
            let h = self.dashes.get().2;
            if (h >> 3) % 23 == 0 && (wx + (self.air.tick / 6) as i32).rem_euclid(17) == 0 {
                return i.glint;
            }
        }
        if season == Season::Autumn {
            let x = f64::from(wx) - self.drift * 0.35;
            let cell = (x / 11.0).floor() as i32;
            let h = Self::cell_hash(&self.leaves, cell, wy / 5, 0x1eaf);
            let at = f64::from(cell) * 11.0 + f64::from(h % 9);
            if h % 23 == 0 && (x - at).abs() < 1.0 && wy % 5 == ((h >> 8) % 5) as i32 {
                return i.leaf[(h >> 12) as usize % 3];
            }
        }
        if self.grey { i.deep } else { i.surface }
    }

    fn pad(&self, wx: i32, wy: i32, season: Season) -> Option<Rgb> {
        let (cx, cy) = (wx.div_euclid(26), wy.div_euclid(13));
        let h = Self::cell_hash(&self.pads, cx, cy, 0x1111);
        if h % 4 != 0 {
            return None;
        }
        let bob = i32::from((self.t * 0.6 + f64::from(h % 100) / 17.0).sin() > 0.8);
        let (px, py) = (cx * 26 + 4 + (h >> 4) as i32 % 18 + bob, cy * 13 + 3 + (h >> 9) as i32 % 7);
        let (dx, dy) = (wx - px, wy - py);
        let i = &self.inks;
        match dy {
            0 if (-1..=1).contains(&dx) => {
                if season == Season::Summer && dx == 0 && (h >> 13) % 3 == 0 {
                    Some(if (h >> 15) % 2 == 0 { i.lily } else { i.blush })
                } else {
                    Some(i.pad)
                }
            }
            1 if (-2..=1).contains(&dx) => Some(if dx == -1 { i.pad_light } else { i.pad }),
            _ => None,
        }
    }

    fn ice(&self, wx: i32, wy: i32, shore: Shore) -> Rgb {
        let i = &self.inks;
        if shore.below_bank == 0 || shore.above_bank {
            return i.ice_crack;
        }
        let lying = self.air.sky.lying;
        if lying > 0.1 && super::ink::vnoise(wx as f32 / 13.0, wy as f32 / 7.0, 0x5a0e) < lying * 0.9 {
            return i.snow;
        }
        let streak = (wx + wy * 3).rem_euclid(23);
        if streak < 2 && hash(wx / 9, wy, 0x1ce) % 3 == 0 {
            return i.ice_light;
        }
        let (cx, cy) = (wx.div_euclid(19), wy.div_euclid(9));
        let h = hash(cx, cy, 0xc4a);
        if h % 3 == 0 {
            let (lx, ly) = (wx - cx * 19 - (h >> 4) as i32 % 8, wy - cy * 9);
            if lx >= 0 && lx < 6 && ly == lx / 2 + ((h >> 8) % 3) as i32 {
                return i.ice_crack;
            }
        }
        i.ice
    }
}

pub fn rings(im: &mut Img, origin: (i32, i32), air: &Air, wet: &dyn Fn(i32, i32) -> bool) {
    let sky = &air.sky;
    let rain = sky.rain * (1.0 - sky.snow);
    if rain < 0.05 {
        return;
    }
    const CELL: (i32, i32) = (9, 6);
    const LIFE: u64 = 10;
    let (w, h) = (im.w, im.h);
    let ring = ink('u').unwrap_or([0, 0, 0]);
    let pale = ink('v').unwrap_or([0, 0, 0]);
    let share = (rain * 26.0) as u32;
    for cy in origin.1.div_euclid(CELL.1)..=(origin.1 + h).div_euclid(CELL.1) {
        for cx in origin.0.div_euclid(CELL.0)..=(origin.0 + w).div_euclid(CELL.0) {
            let hh = hash(cx, cy, 0x7a1d);
            let at = air.tick + u64::from(hh % 97);
            let round = at / LIFE;
            let age = (at % LIFE) as i32;
            if hash(cx, cy, round as u32) % 100 >= share {
                continue;
            }
            let (wx, wy) = (cx * CELL.0 + (hh >> 8) as i32 % CELL.0, cy * CELL.1 + (hh >> 12) as i32 % CELL.1);
            if !wet(wx, wy) {
                continue;
            }
            let (x, y) = (wx - origin.0, wy - origin.1);
            let r = age / 3;
            let ink = if age < 3 { pale } else { ring };
            let marks: &[(i32, i32)] = match r {
                0 => &[(0, 0)],
                1 => &[(-1, 0), (1, 0)],
                2 => &[(-2, 0), (2, 0), (-1, -1), (0, -1), (1, -1), (-1, 1), (0, 1), (1, 1)],
                _ => &[(-3, 0), (3, 0), (-2, -1), (-1, -1), (0, -1), (1, -1), (2, -1), (-2, 1), (-1, 1), (0, 1), (1, 1), (2, 1)],
            };
            for &(dx, dy) in marks {
                if wet(wx + dx, wy + dy) {
                    im.set(x + dx, y + dy, ink);
                }
            }
        }
    }
}
