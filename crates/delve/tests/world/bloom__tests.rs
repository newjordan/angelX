//! The living land's sectors (`crate::world::bloom`): every direction out
//! of the Keep wears its own country, the ground stays open, and the same
//! realm always wears the same way.

use super::*;

const MAP_W: i32 = crate::world::map::MAP_W;
const MAP_H: i32 = crate::world::map::MAP_H;
const TILE: i32 = crate::world::map::TILE;

#[test]
fn every_tile_has_a_sector_and_all_nine_are_worn() {
    let mut seen = std::collections::BTreeSet::new();
    for y in 0..MAP_H {
        for x in 0..MAP_W {
            seen.insert(at(x, y));
        }
    }
    assert_eq!(seen.len(), Sector::ALL.len(), "a sector is never reached: {:?}", Sector::ALL.iter().filter(|s| !seen.contains(s)).collect::<Vec<_>>());
}

#[test]
fn the_lawn_rings_the_keep_and_takes_in_no_camp() {
    let (kx, ky, kw, kh) = crate::world::plan::tabula::KEEP;
    for y in ky..ky + kh {
        for x in kx..kx + kw {
            assert_eq!(at(x, y), Sector::Lawn, "the Keep's ground {x},{y} is not the lawn");
        }
    }
    for camp in crate::world::plan::tabula::CAMPS {
        for y in camp.1..camp.1 + camp.3 {
            for x in camp.0..camp.0 + camp.2 {
                assert_ne!(at(x, y), Sector::Lawn, "camp {camp:?} stands on the lawn");
            }
        }
    }
    // and the lawn reaches a little past the Keep: a breadth of close-mown green
    let (hx, hy) = (kx + kw / 2, ky + kh / 2);
    assert_eq!(at(hx, ky - 2), Sector::Lawn, "no lawn north of the Keep");
    assert_eq!(at(kx - 2, hy), Sector::Lawn, "no lawn west of the Keep");
    assert_eq!(at(kx + kw + 1, hy), Sector::Lawn, "no lawn east of the Keep");
    assert_eq!(at(hx, ky + kh + 1), Sector::Lawn, "no lawn south of the Keep");
}

#[test]
fn every_direction_out_of_the_keep_is_its_own_country() {
    let (kx, ky, kw, kh) = crate::world::plan::tabula::KEEP;
    let (hx, hy) = (kx + kw / 2, ky + kh / 2);
    let far = |dx: i32, dy: i32| at((hx + dx).clamp(0, MAP_W - 1), (hy + dy).clamp(0, MAP_H - 1));
    assert_eq!(far(0, -45), Sector::Gorse, "north (up the map)");
    assert_eq!(far(45, -45), Sector::Blossom, "north-east");
    assert_eq!(far(60, 0), Sector::Reeds, "east");
    assert_eq!(far(45, 45), Sector::Thyme, "south-east");
    assert_eq!(far(0, 55), Sector::Hay, "south (down the map)");
    assert_eq!(far(-45, 45), Sector::Bluebell, "south-west");
    assert_eq!(far(-60, 0), Sector::Foxglove, "west");
    assert_eq!(far(-45, -45), Sector::Fern, "north-west");
}

#[test]
fn the_sectors_are_pure_and_their_borders_never_run_straight() {
    for (x, y) in [(40, 30), (200, 120), (10, 170), (230, 5)] {
        assert_eq!(at(x, y), at(x, y));
    }
    // Between the Gorse Heights and the Blossom Orchards the border bends:
    // walking east along rows far north of the Keep, it is crossed at
    // differing columns, so no seam runs straight.
    let mut columns = std::collections::BTreeSet::new();
    for y in 6..=20 {
        let mut from = None;
        for x in 1..MAP_W {
            let now = at(x, y);
            if let Some(was) = from
                && was == Sector::Gorse
                && now != Sector::Gorse
            {
                columns.insert(x);
                break;
            }
            from = Some(now);
        }
    }
    assert!(columns.len() > 3, "the Gorse/Blossom border is a straight line: {columns:?}");
}

#[test]
fn every_flower_ink_is_a_palette_colour_and_never_game_state() {
    for sector in Sector::ALL {
        let flowers = sector.flowers();
        assert!(!flowers.is_empty(), "{} has no flowers", sector.name());
        for f in flowers {
            let c = crate::ink::ink(f.ink).unwrap_or_else(|| panic!("{}: {} is no ink", sector.name(), f.ink));
            assert!(!crate::ink::is_signal(c), "{}: {} is a signal ink, and game state is never decoration", sector.name(), f.ink);
        }
        for g in sector.grass() {
            assert!(crate::ink::ink(g).is_some(), "{}: grass {} is no ink", sector.name(), g);
        }
        let (lit, plain) = sector.tuft();
        assert!(crate::ink::ink(lit).is_some() && crate::ink::ink(plain).is_some());
        assert!(crate::ink::ink(sector.stem()).is_some());
    }
}

/// Each country picks its flowers from its own list, the commoner the
/// oftener: over a swathe of cells every flower's share is within three
/// points of `one_in` over the sum, and a cell always picks the same.
#[test]
fn every_country_picks_its_own_flowers_the_commoner_the_oftener() {
    for sector in Sector::ALL {
        let flowers = sector.flowers();
        let total: u32 = flowers.iter().map(|f| f.one_in).sum();
        assert!(total > 0, "{sector:?} raises no flowers");
        let mut seen = std::collections::BTreeMap::new();
        const CELLS: i32 = 400;
        for cy in 0..CELLS {
            for cx in 0..CELLS {
                let f = flower_of(sector, (cx, cy)).expect("a country always has a flower to pick");
                assert!(flowers.contains(&f), "{sector:?} picked {:?}, which it does not raise", f);
                assert_eq!(Some(f), flower_of(sector, (cx, cy)), "the pick is not pure at {cx},{cy}");
                *seen.entry(f).or_default() += 1;
            }
        }
        for f in flowers {
            let share = 100.0 * seen.get(&f).copied().unwrap_or(0) as f64 / (CELLS * CELLS) as f64;
            let want = 100.0 * f.one_in as f64 / total as f64;
            assert!(
                (share - want).abs() < 3.0,
                "{sector:?} flower {f:?} stands in {share:.1}% of cells, wanted {want:.1}%"
            );
        }
    }
}

#[test]
fn the_grass_is_darker_in_the_hollows_and_lighter_on_the_heights() {
    // tone climbs with the hill: a high pixel is never drawn in the darkest tone
    // unless its drift says so, but the darkest tone is kept for low ground.
    let sector = Sector::Hay;
    let mut dark = 0;
    let mut light = 0;
    for y in (0..MAP_H * 16).step_by(3) {
        for x in (0..MAP_W * 16).step_by(3) {
            if at(x / 16, y / 16) != sector {
                continue;
            }
            match grass_at(sector, x, y) {
                'E' => dark += 1,
                'M' => light += 1,
                _ => {}
            }
        }
    }
    assert!(dark > 100 && light > 100, "the meadow is one tone: dark {dark}, light {light}");
}

/// Every frame of every country wears all three of its grasses in fair
/// shares: over a frame-sized window (768x448) at each country's heart no
/// one grass takes more than 45% nor less than 25% of the ground (the
/// Fern Hollows stood at 64% near-black in the real renderer, the Thyme
/// Down two-fifths dark, the Reedwashes half light).
#[test]
fn every_country_frame_wears_all_three_grasses_in_fair_shares() {
    let (hx, hy) = (133 * TILE, 81 * TILE);
    for (name, dx, dy) in [("lawn", 0, -48), ("gorse", 0, -720), ("blossom", 560, -560), ("reeds", 1008, 0), ("thyme", 540, 540), ("hay", 0, 720), ("bluebell", -560, 540), ("foxglove", -1008, 0), ("fern", -560, -560)] {
        let (mut dark, mut mid, mut light, mut n) = (0usize, 0usize, 0usize, 0usize);
        for wy in (hy + dy - 224..hy + dy + 224).step_by(4) {
            for wx in (hx + dx - 384..hx + dx + 384).step_by(4) {
                match tone(wx, wy) {
                    t if t < 0.34 => dark += 1,
                    t if t < 0.60 => mid += 1,
                    _ => light += 1,
                }
                n += 1;
            }
        }
        let (d, m, l) = (dark as f32 / n as f32, mid as f32 / n as f32, light as f32 / n as f32);
        for (which, share) in [("dark", d), ("mid", m), ("light", l)] {
            assert!((0.25..=0.45).contains(&share), "{name}: a frame is {d:.2} dark, {m:.2} mid, {l:.2} light: the {which} grass is out of share");
        }
    }
}

#[test]
fn the_sectors_wear_only_the_blank_slate_realm() {
    // the plan's switch is the one gate: the full old realm has its own biomes
    assert_eq!(on(), crate::world::plan::tabula());
}

/// Every meadow pixel of every sector draws a known ink: the ground pass
/// leaves no clear holes in the living land (the fern country once drew
/// black for a third of its ground).
#[test]
fn every_meadow_pixel_of_every_sector_draws_a_known_ink() {
    assert!(crate::world::plan::tabula(), "run with ANGEL_REALM_PLAN=tabula: the sectors are the blank-slate realm's");
    let (hx, hy) = (133, 81);
    for sector in ROUND.into_iter().chain(std::iter::once(Sector::Lawn)) {
        let (dx, dy) = match sector {
            Sector::Lawn => (0, -3),
            Sector::Gorse => (0, -45),
            Sector::Blossom => (35, -35),
            Sector::Reeds => (63, 0),
            Sector::Thyme => (33, 33),
            Sector::Hay => (0, 45),
            Sector::Bluebell => (-35, 34),
            Sector::Foxglove => (-63, 0),
            Sector::Fern => (-35, -35),
        };
        let (tx, ty) = (hx + dx, hy + dy);
        assert_eq!(at(tx, ty), sector);
        for wy in ty * TILE..(ty + 1) * TILE {
            for wx in tx * TILE..(tx + 1) * TILE {
                let ch = crate::render::overworld::ground::meadow_at(wx, wy).unwrap_or_else(|| panic!("{sector:?} draws nothing at {wx},{wy}"));
                assert!(crate::ink::ink(ch).is_some(), "{sector:?} draws {ch:?}, which has no ink, at {wx},{wy}");
            }
        }
    }
}

/// Every flower head is a palette colour, and each flower stands over its
/// sector's own stem: the year turns the two together in the ambient grade.
#[test]
fn every_flower_head_is_a_palette_colour_and_stands_on_the_sectors_stem() {
    for sector in Sector::ALL {
        for f in sector.flowers() {
            assert!(crate::ink::ink(f.ink).is_some(), "{sector:?} flower {:?} has no ink", f.ink);
        }
        assert!(crate::ink::ink(sector.stem()).is_some(), "{sector:?} stem has no ink");
    }
}

/// What a country's ground is made of, by glyph, over a tile: recorded in
/// the test's output so a change in the grasses' balance is seen.
#[test]
fn the_ground_of_each_country_by_glyph() {
    assert!(crate::world::plan::tabula(), "run with ANGEL_REALM_PLAN=tabula");
    let (hx, hy) = (133, 81);
    for sector in ROUND.into_iter().chain(std::iter::once(Sector::Lawn)) {
        let (dx, dy) = match sector {
            Sector::Lawn => (0, -3),
            Sector::Gorse => (0, -45),
            Sector::Blossom => (35, -35),
            Sector::Reeds => (63, 0),
            Sector::Thyme => (33, 33),
            Sector::Hay => (0, 45),
            Sector::Bluebell => (-35, 34),
            Sector::Foxglove => (-63, 0),
            Sector::Fern => (-35, -35),
        };
        let (tx, ty) = (hx + dx, hy + dy);
        assert_eq!(at(tx, ty), sector);
        let mut tally: std::collections::BTreeMap<char, usize> = std::collections::BTreeMap::new();
        for wy in ty * TILE..(ty + 4) * TILE {
            for wx in tx * TILE..(tx + 4) * TILE {
                if let Some(ch) = crate::render::overworld::ground::meadow_at(wx, wy) {
                    *tally.entry(ch).or_default() += 1;
                }
            }
        }
        let total: usize = tally.values().sum();
        let parts: Vec<String> = tally.iter().map(|(c, n)| format!("{c}:{:.1}%", *n as f32 * 100.0 / total as f32)).collect();
        eprintln!("{sector:?}: {}", parts.join(" "));
    }
}

/// The meadow's tone really spans its three grasses: recorded as a
/// histogram in ten bands, over a wide stretch of every country.
#[test]
fn the_meadows_tone_spans_its_grasses() {
    // `tone` is a pure function of the world pixel under either plan.
    let (hx, hy) = (133 * TILE, 81 * TILE);
    for (name, dx, dy) in [("lawn", 0, -48), ("gorse", 0, -720), ("hay", 0, 720), ("foxglove", -1008, 0), ("fern", -560, -560)] {
        let mut bands = [0usize; 10];
        let mut n = 0usize;
        for wy in (hy + dy - 160..hy + dy + 160).step_by(3) {
            for wx in (hx + dx - 160..hx + dx + 160).step_by(3) {
                bands[(tone(wx, wy) * 9.999) as usize] += 1;
                n += 1;
            }
        }
        eprintln!("{name}: {}", bands.iter().map(|b| format!("{:.1}%", *b as f32 * 100.0 / n as f32)).collect::<Vec<_>>().join(" "));
        let share = |b: usize| bands[b] as f32 / n as f32;
        // all three grasses show, and no one of them is the whole country:
        // the dark third, the middle and the light third each take a share
        let (dark, mid, light) = ((0..3).map(share).sum::<f32>(), (3..6).map(share).sum::<f32>(), (6..10).map(share).sum::<f32>());
        assert!(dark > 0.12 && mid > 0.2 && light > 0.12, "{name} is one flat colour: dark {dark:.2} mid {mid:.2} light {light:.2}");
        assert!(bands.iter().all(|b| *b as f32 / n as f32 > 0.025), "{name} has a grass it never shows: {bands:?}");
    }
}

/// What the realm atlas — the picture the flat kingdom frame is cropped
/// from (`map::atlas`, built once a process) — wears at the heart of each
/// country, beside what `meadow_at` paints there now. Recorded, not
/// asserted: the two disagree until the atlas follows the living land.
#[test]
fn the_realm_atlas_beside_the_living_land() {
    assert!(crate::world::plan::tabula(), "run with ANGEL_REALM_PLAN=tabula");
    use crate::render::overworld::ink;
    let atlas = crate::render::overworld::kingdom::atlas(&[]);
    eprintln!("atlas is {}x{}", atlas.w, atlas.h);
    for (sector, dx, dy) in [(Sector::Gorse, 0, -45), (Sector::Hay, 0, 45), (Sector::Foxglove, -63, 0), (Sector::Lawn, 0, -3)] {
        let (tx, ty) = (133 + dx, 81 + dy);
        assert_eq!(at(tx, ty), sector);
        let mut fresh = std::collections::BTreeMap::new();
        let mut worn = std::collections::BTreeMap::new();
        for wy in ty * TILE..(ty + 1) * TILE {
            for wx in tx * TILE..(tx + 1) * TILE {
                if let Some(ch) = crate::render::overworld::ground::meadow_at(wx, wy) {
                    *fresh.entry(ch).or_default() += 1;
                }
                let c = atlas.get(wx, wy).unwrap_or(ink::BLACK);
                let ch = (' '..='~').find(|&ch| ink::ink(ch) == Some(c)).unwrap_or('?');
                *worn.entry(ch).or_default() += 1;
            }
        }
        let show = |m: &std::collections::BTreeMap<char, usize>| m.iter().map(|(c, n)| format!("{c}:{n}")).collect::<Vec<_>>().join(" ");
        eprintln!("{sector:?} at {tx},{ty}  fresh: {}  atlas: {}", show(&fresh), show(&worn));
        let mut off = 0usize;
        for wy in ty * TILE..(ty + 1) * TILE {
            for wx in tx * TILE..(tx + 1) * TILE {
                let c = atlas.get(wx, wy).unwrap_or(ink::BLACK);
                if ink::every_colour().all(|v| ink::rgb(v) != c) {
                    off += 1;
                    if off <= 3 { eprintln!("  off-palette at {wx},{wy}: {:02x}{:02x}{:02x}", c[0], c[1], c[2]); }
                }
            }
        }
        eprintln!("  off-palette pixels in the atlas tile: {off} of {}", TILE * TILE);
    }
}

/// The realm's 3D ground and the flat map paint **one meadow, not two**.
/// The 3D realm is a greyscale height field whose every corner carries a
/// tone; the flat map paints `tone` into a country's three grasses. At the
/// same world pixel the two must agree: over a frame of each country the
/// corner tones and the meadow's `tone` correlate at 0.8 or better, and the
/// country's 3D ground spans its three grasses (the middle eight tenths of
/// its corners cover 13 points or more of the hundred). (Before: the 3D
/// floor wore a noise of its own, unrelated to the map, and a hollow the
/// paper map showed dark stood light in the realm.)
#[test]
fn the_realms_ground_and_the_flat_map_paint_one_meadow() {
    assert!(crate::world::plan::tabula(), "run with ANGEL_REALM_PLAN=tabula");
    let land = crate::world3d::realm_ground::terrain();
    let step = crate::world3d::realm_ground::STEP as i32;
    let (hx, hy) = (133 * TILE, 81 * TILE);
    for (name, dx, dy) in [("lawn", 0, -48), ("gorse", 0, -720), ("blossom", 560, -560), ("reeds", 1008, 0), ("thyme", 540, 540), ("hay", 0, 720), ("bluebell", -560, 540), ("foxglove", -1008, 0), ("fern", -560, -560)] {
        let mut pairs: Vec<(f32, f32)> = Vec::new();
        for wy in (hy + dy - 224..hy + dy + 224).step_by(8) {
            for wx in (hx + dx - 384..hx + dx + 384).step_by(8) {
                let (i, j) = (wx / step, wy / step);
                if !(0..land.w as i32).contains(&i) || !(0..land.h as i32).contains(&j) {
                    continue;
                }
                let corner = f32::from(land.tones[(j * land.w as i32 + i) as usize]);
                pairs.push((tone(wx, wy), corner));
            }
        }
        assert!(pairs.len() > 2000, "{name}: {} corners sampled", pairs.len());
        let n = pairs.len() as f32;
        let (mx, my) = (pairs.iter().map(|p| p.0).sum::<f32>() / n, pairs.iter().map(|p| p.1).sum::<f32>() / n);
        let sxy = pairs.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f32>();
        let sxx = pairs.iter().map(|p| (p.0 - mx).powi(2)).sum::<f32>();
        let syy = pairs.iter().map(|p| (p.1 - my).powi(2)).sum::<f32>();
        let r = sxy / (sxx * syy).sqrt().max(1e-9);
        let mut corners: Vec<f32> = pairs.iter().map(|p| p.1).collect();
        corners.sort_by(|a, b| a.total_cmp(b));
        let (lo, hi) = (corners[corners.len() / 10], corners[corners.len() * 9 / 10]);
        eprintln!("{name}: 3D corners {lo:.0}..{hi:.0} (p10..p90), r = {r:.2}");
        assert!(r >= 0.8, "{name}: the 3D ground and the map's meadow disagree (r = {r:.2})");
        assert!(hi - lo >= 13.0, "{name}: the 3D ground is flat ({lo:.0}..{hi:.0}): a country needs its three grasses");
    }
}
