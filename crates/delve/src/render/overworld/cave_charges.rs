//! Charges on screen: each set charge a powder keg in its face with its fuse
//! burning down as a spark travelling a line of fuse, the fuse being paid
//! out while X is held, and the charges the party carries.
use super::cave_paint;
use crate::ink::{self, Img};
use crate::rules::Run;
use crate::rules::caves::charges::{self, FUSE_LONG, FUSE_SHORT};
use crate::rules::caves::world::NATIVE_H;
use crate::rules::caves::{Field, Seat};

const KEG: &[&str] = &[" kkk ", "kpRpk", "kRoRk", "kgggk", "kRoRk", "kpRpk", " kkk "];

pub(crate) fn draw_charges(im: &mut Img, run: &Run, field: &Field, own: &Seat, focus: u32, cam: (i32, i32), tick: u32) {
    let keg = Img::from_rows(KEG);
    for c in field.charges_set() {
        let (px, py) = cave_paint::cell_px(i32::from(c.x), i32::from(c.y));
        let (x, y) = (px - cam.0, py - cam.1);
        im.stamp(&keg, x - keg.w / 2, y - keg.h / 2 + 2);
        let left = c.left_milli(tick) as i32;
        let len = 2 + left * 10 / 1000;
        im.line(x, y + 5, x + len / 2, y + 5 + len / 2, 'k');
        let spark = (x + len / 2, y + 5 + len / 2);
        let ch = if (tick / 3) % 2 == 0 { '6' } else { '@' };
        im.put(spark.0, spark.1, ch);
        im.put(spark.0 + 1, spark.1 - 1, 'a');
        if c.blows.saturating_sub(tick) < 30 && (tick / 4) % 2 == 0 {
            im.frame(x - keg.w / 2 - 1, y - keg.h / 2 + 1, keg.w + 2, keg.h + 2, '7');
        }
    }
    if let Some(held) = field.bomb_held(focus) {
        let fuse = charges::fuse_for(held);
        let (px, py) = cave_paint::cell_px(i32::from(own.x), i32::from(own.y));
        let (x, y) = (px - cam.0 - 20, py - cam.1 - 26);
        im.rect(x - 1, y - 1, 42, 6, 'k');
        let fill = (fuse - FUSE_SHORT) as i32 * 40 / (FUSE_LONG - FUSE_SHORT) as i32;
        im.rect(x, y, fill.max(1), 4, 'a');
        im.rect(x, y, fill.max(1), 1, '5');
        let word = format!("FUSE {}S", fuse.div_ceil(30));
        im.text(x + 21 - ink::text_width(&word) / 2, y - 9, &word, 'T');
    }
    let n = run.home.strata.charges;
    if n > 0 || !field.charges_set().is_empty() {
        let word = format!("X CHARGES {n}");
        let w = ink::text_width(&word) + 8;
        im.rect(3, NATIVE_H - 26, w, 10, 'k');
        im.frame(3, NATIVE_H - 26, w, 10, 'X');
        im.text(7, NATIVE_H - 24, &word, if n > 0 { 'o' } else { '7' });
    }
}
