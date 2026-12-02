//! The hillside's bushes (`rules::timber::bush_at`): round and leafy where
//! they grow, stubble where a knight has slashed one (`Woods::bushes`), the
//! leaves flying a moment after the cut and a word for what it gave (a
//! heart, a few coin) rising off it. All read from the run, so every seat
//! draws the same.

use std::cell::RefCell;
use std::rc::Rc;

use super::ink::Img;
use crate::rules::Run;
use crate::rules::timber::{self, BushGift};

const TILE: i32 = 16;
const BURST: u64 = 16;
const WORD: u64 = 36;

fn pics() -> (Rc<Img>, Rc<Img>) {
    thread_local! {
        static PICS: RefCell<Option<(Rc<Img>, Rc<Img>)>> = const { RefCell::new(None) };
    }
    PICS.with(|p| {
        let mut p = p.borrow_mut();
        let (whole, cut) = p.get_or_insert_with(made);
        (Rc::clone(whole), Rc::clone(cut))
    })
}

fn made() -> (Rc<Img>, Rc<Img>) {
    let whole = Img::from_rows(&[
        "....yyMM....",
        "..yYyMMMmm..",
        ".yYMMMmmmmE.",
        "yYMMMpmmmmEE",
        "yMMmmmmmpmEE",
        "MMmmpmmmmEEF",
        ".mmmmmmmEEF.",
        "..mEEEEEFF..",
        "...FFFFFF...",
    ]);
    let cut = Img::from_rows(&[
        "..L..N..L...",
        ".NL.LN.NL.N.",
        "..FFFFFFFF..",
    ]);
    (Rc::new(whole), Rc::new(cut))
}

fn dressed(look: crate::render::overworld::woods_art::Leaf, lean: i8, dim: bool) -> Rc<Img> {
    use crate::render::overworld::woods_art::Leaf;
    thread_local! {
        static DRESSED: RefCell<std::collections::HashMap<(Leaf, i8, bool), Rc<Img>>> = RefCell::new(std::collections::HashMap::new());
    }
    if let Some(im) = DRESSED.with(|d| d.borrow().get(&(look, lean, dim)).cloned()) {
        return im;
    }
    if dim {
        let lit = dressed(look, lean, false);
        let im = Rc::new(super::ambient::dimmed(&lit));
        DRESSED.with(|d| d.borrow_mut().insert((look, lean, dim), Rc::clone(&im)));
        return im;
    }
    let (whole, _) = pics();
    let mut im = match look {
        Leaf::Summer => (*whole).clone(),
        Leaf::Spring => {
            let mut im = (*whole).clone();
            for (x, y, ch) in [(3, 1, '+'), (6, 0, 'W'), (2, 3, '%'), (5, 2, '+'), (8, 2, 'W'), (1, 4, '+'), (7, 4, '%'), (4, 5, 'W'), (9, 3, '+')] {
                if im.solid(x, y) {
                    im.put(x, y, ch);
                }
            }
            im
        }
        Leaf::Autumn => whole.recolor(&[('y', 'o'), ('Y', 'O'), ('M', 'L'), ('m', 'r'), ('E', 'N'), ('F', 'I')]),
        Leaf::Winter | Leaf::Snowed => whole.recolor(&[('y', 'e'), ('Y', 'C'), ('M', 'e'), ('m', 'E'), ('E', 'F'), ('F', 'D')]),
    };
    if look == Leaf::Snowed {
        for x in 0..im.w {
            if let Some(y) = (0..im.h).find(|&y| im.solid(x, y)) {
                im.put(x, y, 'W');
                if x > 1 && x < im.w - 3 && im.solid(x, y + 1) {
                    im.put(x, y + 1, if x % 3 == 0 { 'V' } else { 'W' });
                }
            }
        }
    }
    if lean != 0 {
        let mut leaned = Img::new(im.w + 2, im.h);
        for y in 0..im.h {
            let shift = if y < 3 { i32::from(lean) } else if y < 5 && lean.abs() > 1 { i32::from(lean.signum()) } else { 0 };
            for x in 0..im.w {
                if let Some(c) = im.get(x, y) {
                    leaned.set(x + 1 + shift.clamp(-1, 1), y, c);
                }
            }
        }
        im = leaned;
    }
    let im = Rc::new(im);
    DRESSED.with(|d| d.borrow_mut().insert((look, lean, dim), Rc::clone(&im)));
    im
}

pub fn paint(im: &mut Img, run: &Run, origin: (i32, i32), size: (i32, i32), finds: &[(i32, i32)]) {
    paint_in(im, run, origin, size, finds, &super::ambient::Air::still());
}

pub fn paint_in(im: &mut Img, run: &Run, origin: (i32, i32), (w, h): (i32, i32), finds: &[(i32, i32)], air: &super::ambient::Air) {
    use crate::render::overworld::woods_art::Leaf;
    use crate::world::weather::Season;
    if !crate::world::plan::tabula() {
        return;
    }
    let tick = run.tick;
    let cut = &run.kingdom.woods.bushes;
    let (tx0, ty0) = (origin.0.div_euclid(TILE) - 1, origin.1.div_euclid(TILE) - 1);
    let (tx1, ty1) = ((origin.0 + w).div_euclid(TILE) + 1, (origin.1 + h).div_euclid(TILE) + 1);
    let (whole, stub) = pics();
    for ty in ty0..=ty1 {
        for tx in tx0..=tx1 {
            if !run.bush_grows(tx, ty, finds) {
                continue;
            }
            let (fx, fy) = (tx * TILE + TILE / 2 - origin.0, ty * TILE + TILE - 2 - origin.1);
            match cut.get(&(tx as i16, ty as i16)) {
                None => {
                    let (wx, wy) = (fx + origin.0, fy + origin.1);
                    let at = (super::ambient::turn_at(wx, wy) + (crate::ink::hash(tx, ty, 0xb5) % 100) as f32 / 1000.0).clamp(0.0, 1.0);
                    let look = match air.year.look(at) {
                        Season::Spring => Leaf::Spring,
                        Season::Summer => Leaf::Summer,
                        Season::Autumn => Leaf::Autumn,
                        Season::Winter if air.sky.lying > 0.2 => Leaf::Snowed,
                        Season::Winter => Leaf::Winter,
                    };
                    let lean = air.lean(wx, wy - 6).clamp(-2, 2) as i8;
                    let dim = air.greyed(wx, wy);
                    if look == Leaf::Summer && lean == 0 && !dim {
                        im.stamp(&whole, fx - whole.w / 2, fy - whole.h + 1);
                    } else {
                        let pic = dressed(look, lean, dim);
                        im.stamp(&pic, fx - pic.w / 2, fy - pic.h + 1);
                    }
                }
                Some(&(at, gave)) => {
                    im.stamp(&stub, fx - stub.w / 2, fy - stub.h + 1);
                    let age = tick.saturating_sub(at);
                    if age < BURST {
                        let a = age as i32;
                        for k in 0..6i32 {
                            let dx = (k - 3) * (a / 2 + 1);
                            let dy = -8 - a + (a * a) / 10 + (k % 2) * 2;
                            im.put(fx + dx, fy + dy, if k % 2 == 0 { 'M' } else { 'y' });
                        }
                    }
                    if age < WORD {
                        let word = match BushGift::of_code(gave) {
                            BushGift::Heart => Some(("HEART".to_string(), 'C')),
                            BushGift::Coin(n) => Some((format!("+{n} COIN"), '5')),
                            BushGift::Leaves => None,
                        };
                        if let Some((word, ink)) = word {
                            let tw = super::ink::text_width(&word);
                            let y = fy - 20 - (age as i32) / 3;
                            im.rect(fx - tw / 2 - 2, y - 1, tw + 4, 9, 'k');
                            im.text(fx - tw / 2, y, &word, ink);
                        }
                    }
                }
            }
        }
    }
}
