//! Stone as stacks: the same from the same seed, each stone its own, each
//! piece its size; and the contact sheets an artist looks at.

use super::*;
use crate::render::overworld::ink::{Img, is_signal};
use crate::render::stack::View;

fn bounds(im: &Img) -> (i32, i32, i32, i32) {
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for y in 0..im.h {
        for x in 0..im.w {
            if im.get(x, y).is_some() {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
    }
    if x1 < x0 { (0, 0, 0, 0) } else { (x0, y0, x1 - x0 + 1, y1 - y0 + 1) }
}

fn standing(s: &Stack) -> (i32, i32) {
    let (_, _, w, h) = bounds(&s.render(View { yaw: 0.0, pitch: 0.0, scale: 1.0 }).0);
    (w, h - 1)
}

fn standing_above_foot(s: &Stack) -> i32 {
    let im = s.render(View { yaw: 0.0, pitch: 0.0, scale: 1.0 }).0;
    let (_, y0, _, h) = bounds(&im);
    let mut cut = Img::new(im.w, im.h);
    for y in y0..y0 + h - 2 {
        for x in 0..im.w {
            if let Some(c) = im.get(x, y) {
                cut.set(x, y, c);
            }
        }
    }
    bounds(&cut).2
}

#[test]
fn every_piece_is_the_same_from_the_same_seed() {
    for (name, make) in CHAIN {
        for stone in Stone::ALL {
            for seed in [0, 7, 0xdead_beef] {
                assert_eq!(format!("{:?}", make(stone, seed)), format!("{:?}", make(stone, seed)), "{name} of {}", stone.name());
            }
        }
    }
}

#[test]
fn each_stone_is_its_own() {
    for (name, make) in CHAIN {
        let pics: Vec<Vec<u8>> = Stone::ALL.iter().map(|&s| make(s, 1).render(View::FRONT).0.rgb_bytes()).collect();
        for i in 0..pics.len() {
            for j in i + 1..pics.len() {
                assert_ne!(pics[i], pics[j], "{name}: {} and {} drawn alike", Stone::ALL[i].name(), Stone::ALL[j].name());
            }
        }
    }
}

#[test]
fn a_seed_turns_up_another_outcrop() {
    for stone in Stone::ALL {
        let a = outcrop(stone, 1).render(View::FRONT).0.rgb_bytes();
        let b = outcrop(stone, 2).render(View::FRONT).0.rgb_bytes();
        assert_ne!(a, b, "{}", stone.name());
    }
}

#[test]
fn an_outcrop_is_the_size_of_a_rock_in_the_hills() {
    for stone in Stone::ALL {
        for seed in 0..16 {
            let s = outcrop(stone, seed);
            let (across, high) = standing(&s);
            assert!((16..=26).contains(&across), "{} {seed}: {across} across", stone.name());
            assert!((8..=16).contains(&high), "{} {seed}: {high} high", stone.name());
            assert!(s.x <= 26 && s.z <= 26 && s.y <= 16, "{} {seed}: {}x{}x{}", stone.name(), s.x, s.z, s.y);
        }
    }
}

#[test]
fn the_worked_pieces_are_their_sizes() {
    for stone in Stone::ALL {
        for seed in 0..8 {
            let rough = rough_block(stone, seed);
            let ((_, h), w) = (standing(&rough), standing_above_foot(&rough));
            assert!((5..=8).contains(&w) && (3..=6).contains(&h), "{} rough block {w}x{h}", stone.name());
            let a = ashlar(stone, seed);
            assert_eq!(standing(&a), (6, 4), "{} ashlar", stone.name());
            for (name, make) in CHAIN {
                let s = make(stone, seed);
                assert!(s.x <= 26 && s.z <= 26 && s.y <= 16, "{name} of {}: {}x{}x{}", stone.name(), s.x, s.z, s.y);
                assert!(standing(&s).0 > 0, "{name} of {} draws", stone.name());
            }
        }
    }
}

#[test]
fn no_stone_glows() {
    for (name, make) in CHAIN {
        for stone in Stone::ALL {
            let s = make(stone, 3);
            for yaw in [0.0f32, 1.0, 2.5, 4.0] {
                let im = s.render(View { yaw, ..View::FRONT }).0;
                assert!(im.pixels().all(|c| c == crate::render::overworld::ink::BLACK || !is_signal(c)), "{name} of {} at {yaw}", stone.name());
            }
        }
    }
}

const YAWS: [f32; 4] = [0.0, -0.75, 0.75, 3.8];

fn shot(s: &Stack, yaw: f32, scale: f32) -> Img {
    let mut im = s.render(View { yaw, pitch: 0.95, scale }).0;
    soft_outline(&mut im);
    let (x, y, w, h) = bounds(&im);
    let mut out = Img::new(w, h);
    for yy in 0..h {
        for xx in 0..w {
            if let Some(c) = im.get(x + xx, y + yy) {
                out.set(xx, yy, c);
            }
        }
    }
    out
}

fn sheet(rows: &[(String, Vec<Img>)]) -> Img {
    let pad = 6;
    let head = 10;
    let w = rows.iter().map(|(_, r)| r.iter().map(|i| i.w + pad).sum::<i32>() + pad).max().unwrap_or(1);
    let h: i32 = rows.iter().map(|(_, r)| r.iter().map(|i| i.h).max().unwrap_or(0) + pad + head).sum::<i32>() + pad;
    let mut out = Img::new(w, h);
    out.rect(0, 0, w, h, 's');
    let mut y = pad;
    for (label, row) in rows {
        out.text(pad, y, label, 'U');
        let tall = row.iter().map(|i| i.h).max().unwrap_or(0);
        let mut x = pad;
        for im in row {
            out.stamp(im, x, y + head + tall - im.h);
            x += im.w + pad;
        }
        y += tall + pad + head;
    }
    out
}

fn save(im: &Img, k: i32, path: &std::path::Path) {
    let mut big = Img::new(im.w * k, im.h * k);
    big.stamp_times(im, 0, 0, k);
    image::RgbImage::from_raw(big.w as u32, big.h as u32, big.rgb_bytes()).unwrap().save(path).unwrap();
}

#[test]
#[ignore = "writes the stone contact sheets: ANGEL_DESCENT_STILLS=<dir>"]
fn write_stone_sheets() {
    let Ok(dir) = std::env::var("ANGEL_DESCENT_STILLS").map(std::path::PathBuf::from) else {
        eprintln!("write_stone_sheets: set ANGEL_DESCENT_STILLS=<dir> to write the sheets");
        return;
    };
    let seed: u32 = std::env::var("STONE_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    let only = std::env::var("STONE_PIECE").ok();
    for (name, make) in CHAIN {
        if only.as_deref().is_some_and(|o| o != name) {
            continue;
        }
        let rows: Vec<(String, Vec<Img>)> = Stone::ALL
            .iter()
            .map(|&stone| {
                let s = make(stone, seed);
                let mut cells: Vec<Img> = YAWS.iter().map(|&yaw| shot(&s, yaw, 1.0)).collect();
                cells.push(shot(&s, -0.75, 2.0));
                cells.push(shot(&s, 0.75, 3.0));
                (format!("{} {name}", stone.name()).to_uppercase(), cells)
            })
            .collect();
        let im = sheet(&rows);
        save(&im, 1, &dir.join(format!("stone-{name}.png")));
        save(&im, 3, &dir.join(format!("stone-{name}-x3.png")));
        if std::env::var("STONE_DETAIL").is_ok() {
            for stone in Stone::ALL {
                let s = make(stone, seed);
                let im = sheet(&[(stone.name().to_uppercase(), vec![shot(&s, -0.75, 3.0), shot(&s, 0.75, 3.0), shot(&s, 3.8, 3.0)])]);
                save(&im, 4, &dir.join(format!("detail-{name}-{}.png", stone.name())));
            }
        }
    }
    let rows: Vec<(String, Vec<Img>)> = Stone::ALL
        .iter()
        .map(|&stone| (stone.name().to_uppercase(), CHAIN.iter().map(|(_, make)| shot(&make(stone, seed), -0.75, 2.0)).collect()))
        .collect();
    let im = sheet(&rows);
    save(&im, 1, &dir.join("stone-chain.png"));
    save(&im, 2, &dir.join("stone-chain-x2.png"));
    let rows: Vec<(String, Vec<Img>)> = Stone::ALL
        .iter()
        .map(|&stone| (format!("{} seeds", stone.name()).to_uppercase(), (0..6).map(|k| shot(&outcrop(stone, k), -0.75, 2.0)).collect()))
        .collect();
    let im = sheet(&rows);
    save(&im, 2, &dir.join("stone-seeds-x2.png"));
}
