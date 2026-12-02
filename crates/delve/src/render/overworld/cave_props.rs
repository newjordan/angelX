//! Props for the strata, baked offline as lit pixel stacks
//! (`tools/propbake`, ink-studio's `kl-vox`): the windlass over a working
//! shaft and the carts on a head's track. Each sheet is ink letters, so it
//! is read straight into sprites with no image decoding.

use crate::ink::Img;
use std::sync::OnceLock;

struct Sheet {
    frames: Vec<Vec<String>>,
}

fn parse(text: &str) -> Sheet {
    let mut frames = vec![Vec::new()];
    for line in text.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if line == "|" {
            frames.push(Vec::new());
            continue;
        }
        frames.last_mut().unwrap().push(line.to_string());
    }
    frames.retain(|f| !f.is_empty());
    Sheet { frames }
}

fn sheet(cell: &'static OnceLock<Sheet>, text: &'static str) -> &'static Sheet {
    cell.get_or_init(|| parse(text))
}

fn frame(sheet: &Sheet, n: usize) -> Img {
    let rows = &sheet.frames[n % sheet.frames.len()];
    let refs: Vec<&str> = rows.iter().map(String::as_str).collect();
    Img::from_rows(&refs)
}

static WINDLASS: OnceLock<Sheet> = OnceLock::new();

pub(crate) fn windlass(turn: usize) -> Img {
    frame(sheet(&WINDLASS, include_str!("../../../assets/cave_props/windlass-turning.ink")), turn)
}

static CART: OnceLock<Sheet> = OnceLock::new();

pub(crate) fn cart(across: bool, ore: Option<[char; 4]>) -> Img {
    let s = sheet(&CART, include_str!("../../../assets/cave_props/minecart-hand.ink"));
    let n = usize::from(!across) * 2 + usize::from(ore.is_some());
    let rows = &s.frames[n % s.frames.len()];
    let inks = ore.unwrap_or(['R', 'R', 'O', 'O']);
    let recoloured: Vec<String> = rows.iter().map(|r| r.chars().map(|c| match c {
        '@' => inks[1],
        '#' => inks[3],
        c => c,
    }).collect()).collect();
    let refs: Vec<&str> = recoloured.iter().map(String::as_str).collect();
    Img::from_rows(&refs)
}

static BENCH: OnceLock<Sheet> = OnceLock::new();

pub(crate) fn bench(flicker: usize) -> Img {
    frame(sheet(&BENCH, include_str!("../../../assets/cave_props/bench-idle.ink")), flicker)
}

static HEAP: OnceLock<Sheet> = OnceLock::new();

pub(crate) fn oreheap(size: usize, inks: [char; 4], glint: bool) -> Img {
    let s = sheet(&HEAP, include_str!("../../../assets/cave_props/oreheap-hand.ink"));
    let rows = &s.frames[size.min(s.frames.len() - 1)];
    let recoloured: Vec<String> = rows
        .iter()
        .map(|r| {
            r.chars()
                .map(|c| match c {
                    '@' => inks[0],
                    '#' => inks[1],
                    '%' => inks[2],
                    '*' => if glint { inks[1] } else { inks[3] },
                    c => c,
                })
                .collect()
        })
        .collect();
    let refs: Vec<&str> = recoloured.iter().map(String::as_str).collect();
    Img::from_rows(&refs)
}

static CACHE: OnceLock<Sheet> = OnceLock::new();

pub(crate) fn cache(opened: bool, glint: bool) -> Img {
    let n = if opened { 2 } else { usize::from(glint) };
    frame(sheet(&CACHE, include_str!("../../../assets/cave_props/cache-hand.ink")), n)
}

pub(crate) fn cart_stack(yaw: f32, ore: Option<[char; 4]>) -> (Img, (i32, i32)) {
    use crate::render::stack::{Stack, View};
    use std::cell::RefCell;
    use std::collections::HashMap;
    static EMPTY: OnceLock<Stack> = OnceLock::new();
    static LOADED: OnceLock<Stack> = OnceLock::new();
    thread_local! {
        static DRAWN: RefCell<HashMap<(u8, Option<[char; 4]>), (Img, (i32, i32))>> = RefCell::new(HashMap::new());
    }
    let steps = 32.0;
    let turn = yaw.rem_euclid(std::f32::consts::TAU);
    let step = ((turn / std::f32::consts::TAU * steps).round() as u8) % steps as u8;
    DRAWN.with(|drawn| {
        if let Some(hit) = drawn.borrow().get(&(step, ore)) {
            return hit.clone();
        }
        let base = match ore {
            None => EMPTY.get_or_init(|| Stack::parse(include_str!("../../../assets/stacks/minecart-empty-0.stack")).expect("the empty cart's stack")),
            Some(_) => LOADED.get_or_init(|| Stack::parse(include_str!("../../../assets/stacks/minecart-loaded-0.stack")).expect("the loaded cart's stack")),
        };
        let mut stack = base.without(b"si");
        if let Some([main, light, shade, fleck]) = ore {
            stack = stack.with_ramp(b'o', vec![shade, main, light]).with_ramp(b'g', vec![main, light, fleck]);
        }
        let yaw = step as f32 / steps * std::f32::consts::TAU;
        let out = stack.render(View { yaw, ..View::FRONT });
        let mut cache = drawn.borrow_mut();
        if cache.len() > 512 {
            cache.clear();
        }
        cache.insert((step, ore), out.clone());
        out
    })
}
