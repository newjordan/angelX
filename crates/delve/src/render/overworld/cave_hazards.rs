//! The deep bands' dangers on screen, and their answers: firedamp drifting
//! as a sickly haze, timber props holding the roof, the pump nodding at a
//! wet layer's landing, water standing at a drowned head, and the tags on
//! the depth plate saying what the layer asks and whether the kit answers.
use super::cave_paint::{self, Light};
use crate::ink::{self, Img};
use crate::rules::Run;
use crate::rules::caves::strata::{Hazard, Stratum};
use crate::rules::caves::world::{CELL, NATIVE_H, NATIVE_W};
use crate::rules::caves::{Field, hazards};

fn hash(x: i32, y: i32, t: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA6B) ^ t.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^ (h >> 12)
}

pub(crate) fn stamp_gas(im: &mut Img, field: &Field, light: &Light, cam: (i32, i32), tick: u32) {
    if field.gas.is_empty() {
        return;
    }
    let drift = tick / 6;
    for ((cx, cy), n) in field.gas_cells() {
        if !light.lit_cell(cx, cy) {
            continue;
        }
        let (px, py) = cave_paint::cell_px(cx, cy);
        let (sx, sy) = (px - CELL / 2 - cam.0, py - CELL / 2 - cam.1);
        for dy in 0..CELL {
            for dx in 0..CELL {
                let h = hash(px + dx + (drift as i32 % 5), py + dy + (drift as i32 / 2), drift / 4) % 30;
                if h < u32::from(n) {
                    let ch = if h < u32::from(n) / 3 { 'H' } else { 'h' };
                    im.put(sx + dx, sy + dy - 2, ch);
                }
            }
        }
    }
}

const PROP: &[&str] = &[
    "kkkkkkkkk",
    "kpoOtOopk",
    "kkkkRkkkk",
    "   kRk   ",
    "   kok   ",
    "   kRk   ",
    "   kRk   ",
    "   kok   ",
    "   kRk   ",
    "   kRk   ",
    "  kkpkk  ",
    "  kbbbk  ",
    "  kkkkk  ",
];

pub(crate) fn stamp_props(im: &mut Img, run: &Run, field: &Field, light: &Light, cam: (i32, i32)) {
    let Some(props) = run.home.strata.props.get(&field.depth) else { return };
    let pic = Img::from_rows(PROP);
    for p in props {
        let (cx, cy) = (i32::from(p.0), i32::from(p.1));
        if !light.lit_cell(cx, cy) {
            continue;
        }
        let (px, py) = cave_paint::cell_px(cx, cy);
        im.stamp(&pic, px - cam.0 - pic.w / 2, py + CELL / 2 - cam.1 - pic.h + 1);
    }
}

pub(crate) fn stamp_pump(im: &mut Img, run: &Run, field: &Field, st: &Stratum, cam: (i32, i32), tick: u32) {
    if !run.home.strata.pumps.contains_key(&field.depth) {
        return;
    }
    let at = pump_cell(field, st);
    let (px, py) = cave_paint::cell_px(at.0, at.1);
    let (x, y) = (px - cam.0, py + CELL / 2 - cam.1);
    im.rect(x - 6, y - 7, 12, 7, 'k');
    im.rect(x - 5, y - 6, 10, 5, 'R');
    im.rect(x - 5, y - 6, 10, 1, 'o');
    im.rect(x - 5, y - 3, 10, 1, 'p');
    im.rect(x - 4, y - 5, 8, 1, 'q');
    im.rect(x - 2, y - 15, 4, 9, 'k');
    im.rect(x - 1, y - 14, 2, 8, 'g');
    im.put(x - 1, y - 14, 'J');
    im.rect(x + 1, y - 11, 4, 2, 'k');
    im.put(x + 2, y - 10, 'g');
    im.put(x + 3, y - 10, 'g');
    if (tick / 10) % 3 == 0 {
        im.put(x + 4, y - 8, 'z');
    }
    let up = (tick / 15) % 2 == 0;
    let tip = if up { (x - 8, y - 19) } else { (x - 8, y - 12) };
    im.line(x, y - 15, tip.0, tip.1, 'k');
    im.line(x, y - 16, tip.0, tip.1 - 1, 'J');
    im.put(tip.0, tip.1 - 1, 'O');
}

pub(crate) fn pump_cell(field: &Field, st: &Stratum) -> (i32, i32) {
    for (dx, dy) in [(-2, 0), (2, 0), (-2, 1), (2, 1), (0, 2)] {
        let c = (st.arrival.0 + dx, st.arrival.1 + dy);
        if field.cell(c.0, c.1).is_some_and(|c| c.open()) {
            return c;
        }
    }
    (st.arrival.0 - 1, st.arrival.1)
}

pub(crate) fn stamp_wet(im: &mut Img, run: &Run, field: &Field, light: &Light, cam: (i32, i32), tick: u32) {
    for h in run.home.strata.heads.iter().filter(|h| h.layer == field.depth && h.water > 0) {
        let (cx, cy) = (i32::from(h.front.0), i32::from(h.front.1));
        if !light.lit_cell(cx, cy) {
            continue;
        }
        let (px, py) = cave_paint::cell_px(cx, cy);
        let w = 4 + i32::from(h.water) * 3;
        let (x, y) = (px - cam.0 - w / 2, py - cam.1 + 1);
        im.rect(x, y, w, 3, '1');
        im.rect(x + 1, y, w - 2, 1, '2');
        let g = (tick / 8) as i32 % w.max(1);
        im.put(x + g, y, '3');
    }
}

pub(crate) fn draw_hazard_tags(im: &mut Img, run: &Run, st: &Stratum) {
    let kit = run.home.strata.kit;
    let cold = run.home.strata.cold.contains(&st.depth);
    let pumped = run.home.strata.pumps.contains_key(&st.depth) && !cold;
    let tags: Vec<(&str, bool)> = crate::rules::caves::strata::hazards_of(st.depth)
        .iter()
        .filter_map(|h| match h {
            Hazard::Seep => None,
            Hazard::Firedamp => Some(("GAS", kit.lamp >= 1)),
            Hazard::Flood if cold => Some(("PUMP COLD", false)),
            Hazard::Flood => Some(("WATER", pumped)),
            Hazard::Collapse => Some(("ROOF", false)),
            Hazard::Heat => Some(("HEAT", kit.ward >= 1)),
            Hazard::Dark => Some(("DARK", kit.lamp >= 2)),
        })
        .collect();
    let mut x = NATIVE_W - 3;
    let y = NATIVE_H - 26;
    for (word, answered) in tags.into_iter().rev() {
        let w = ink::text_width(word) + 6;
        x -= w;
        im.rect(x, y, w, 10, 'k');
        im.frame(x, y, w, 10, if answered { 'X' } else { '7' });
        im.text(x + 3, y + 2, word, if answered { 'J' } else { '9' });
        x -= 2;
    }
}

pub(crate) fn dark_here(run: &Run, st: Option<&Stratum>) -> bool {
    st.is_some_and(|st| hazards::has(st, Hazard::Dark)) && run.home.strata.kit.lamp < 2
}
