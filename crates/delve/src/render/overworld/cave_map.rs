//! The cave's map: a small chart in the view's top right corner of what this
//! seat's lamps have lit on the layer (`cave_paint::seen_ring`: the seat's
//! own memory, kept since it came down; a page reloaded starts it blank),
//! with the way up, the way down once lit, the layer's mine heads and the
//! party on it. A picture only: no rule reads it.
use std::cell::RefCell;

use crate::ink::Img;
use crate::rules::caves::world::{MAP_H, MAP_W};

const SCALE: i32 = 2;

pub(crate) const SIZE: (i32, i32) = (MAP_W / SCALE, MAP_H / SCALE);

pub(crate) struct Marks<'a> {
    pub own: (i32, i32),
    pub others: &'a [(i32, i32)],
    pub heads: &'a [(i32, i32)],
    pub up: (i32, i32),
    pub down: Option<(i32, i32)>,
    pub caption: &'a str,
}

thread_local! {
    static CHART: RefCell<Option<((u32, u32), Img)>> = const { RefCell::new(None) };
}

fn chart(seed: u32, ring: &[u8], generation: u32) -> Img {
    CHART.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some((key, img)) = slot.as_ref()
            && *key == (seed, generation)
        {
            return img.clone();
        }
        let (w, h) = SIZE;
        let mut im = Img::new(w, h);
        for my in 0..h {
            for mx in 0..w {
                let (mut floor, mut rock) = (false, false);
                for dy in 0..SCALE {
                    for dx in 0..SCALE {
                        match ring.get(((my * SCALE + dy) * MAP_W + mx * SCALE + dx) as usize) {
                            Some(1) => floor = true,
                            Some(2) => rock = true,
                            _ => {}
                        }
                    }
                }
                if floor {
                    im.put(mx, my, 'J');
                } else if rock {
                    im.put(mx, my, 'g');
                }
            }
        }
        *slot = Some(((seed, generation), im.clone()));
        im
    })
}

pub(crate) fn paint(im: &mut Img, seed: u32, marks: &Marks, (x0, y0): (i32, i32), tick: u32) {
    let Some(base) = super::cave_paint::seen_ring(seed, |ring, generation| chart(seed, ring, generation)) else {
        return;
    };
    let (w, h) = SIZE;
    im.rect(x0 - 2, y0 - 2, w + 4, h + 4, 'k');
    im.frame(x0 - 2, y0 - 2, w + 4, h + 4, 'g');
    im.stamp(&base, x0, y0);
    let dot = |im: &mut Img, (cx, cy): (i32, i32), ch: char| {
        let (px, py) = (x0 + (cx / SCALE).clamp(0, w - 1), y0 + (cy / SCALE).clamp(0, h - 1));
        im.rect(px - 1, py - 1, 2, 2, ch);
    };
    dot(im, marks.up, 'h');
    for &head in marks.heads {
        dot(im, head, 'o');
    }
    if let Some(down) = marks.down {
        dot(im, down, if (tick / 10) % 2 == 0 { 'Q' } else { 'q' });
    }
    for &k in marks.others {
        dot(im, k, 'T');
    }
    if (tick / 8) % 3 != 0 {
        dot(im, marks.own, '5');
    }
    let caption: String = marks.caption.chars().take(18).collect();
    im.text(x0, y0 + h + 4, &caption, 'J');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layer_this_seat_holds_no_memory_of_charts_nothing() {
        let mut im = Img::new(200, 120);
        let before = im.clone();
        let marks = Marks { own: (5, 5), others: &[], heads: &[], up: (1, 1), down: None, caption: "LAYER 3" };
        paint(&mut im, 0xfeed_beef, &marks, (10, 10), 0);
        assert!(im == before, "no memory, no map");
    }

    #[test]
    fn the_chart_shows_lit_floor_pale_and_lit_rock_dark_and_the_dark_as_nothing() {
        let mut ring = vec![0u8; (MAP_W * MAP_H) as usize];
        ring[(10 * MAP_W + 10) as usize] = 1;
        ring[(10 * MAP_W + 20) as usize] = 2;
        let im = chart(1, &ring, 1);
        assert_eq!(im.get(5, 5), Img::from_rows(&["J"]).get(0, 0), "floor pale");
        assert_eq!(im.get(10, 5), Img::from_rows(&["g"]).get(0, 0), "rock dark");
        assert_eq!(im.get(30, 20), Img::new(1, 1).get(0, 0), "the unlit is nothing");
    }
}
