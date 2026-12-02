//! The wild things: placed by the map, the same on every seat, and away
//! from a knight who comes near.

use super::*;

fn open(_: i32, _: i32) -> bool {
    true
}
fn bare(_: i32, _: i32) -> bool {
    false
}

#[test]
fn the_same_run_and_tick_draw_the_same_beasts_and_a_meadow_has_some() {
    let a = beasts((0, 0, 40, 30), 900, &[], &open, &bare);
    let b = beasts((0, 0, 40, 30), 900, &[], &open, &bare);
    assert_eq!(a, b, "the same on every seat");
    assert!(a.len() >= 6, "a meadow is alive: {}", a.len());
    assert!(a.iter().any(|b| b.kind == Kind::Rabbit) && a.iter().any(|b| b.kind == Kind::Bird));
    let wood = |x: i32, _: i32| x % 9 == 0;
    assert!(beasts((0, 0, 60, 40), 900, &[], &open, &wood).iter().any(|b| b.kind == Kind::Deer));
}

#[test]
fn a_beast_starts_away_from_a_knight_who_comes_near_and_hides_when_he_is_on_it() {
    let calm = beasts((0, 0, 40, 30), 900, &[], &open, &bare);
    let b = calm.iter().find(|b| b.kind == Kind::Rabbit).copied().expect("a rabbit");
    let knight = (b.x - 30.0, b.y);
    let after = beasts((0, 0, 40, 30), 900, &[knight], &open, &bare);
    let moved = after.iter().find(|a| a.id == b.id).expect("still there");
    assert_eq!(moved.pose, Pose::Alert);
    assert!((moved.x - knight.0).hypot(moved.y - knight.1) > 30.0, "further off");
    let knight = (b.x - 18.0, b.y);
    let after = beasts((0, 0, 40, 30), 900, &[knight], &open, &bare);
    assert_eq!(after.iter().find(|a| a.id == b.id).map(|a| a.pose), Some(Pose::Fleeing));
    let walled = |x: i32, _: i32| x * TILE < b.x as i32 - 4;
    let after = beasts((0, 0, 40, 30), 900, &[(b.x + 30.0, b.y)], &walled, &bare);
    assert!(after.iter().all(|a| walled((a.x / TILE as f32).floor() as i32, 0)), "never drawn on closed ground");
    let onto = beasts((0, 0, 40, 30), 900, &[(b.x, b.y)], &open, &bare);
    assert!(!onto.iter().any(|a| a.id == b.id), "gone");
}

#[test]
#[ignore = "writes the meadow's wild things: ANGEL_DESCENT_STILLS=<dir>"]
fn write_the_wild_things() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let wood = |x: i32, y: i32| (x + y) % 11 == 0;
    for (name, knights) in [("fauna-calm", vec![]), ("fauna-near", vec![(190.0f32, 110.0f32)])] {
        let mut im = Img::new(384, 224);
        im.rect(0, 0, 384, 224, 'm');
        paint(&mut im, (0, 0), (384, 224), 900, &knights, &open, &wood, &|_, _| crate::rules::ecology::REST, &|_, _| crate::rules::ecology::TRUST_START, &|_, _, _| 100);
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(format!("{name}.png"))).unwrap();
    }
}

#[test]
#[ignore = "writes a find out on the hillside: ANGEL_REALM_PLAN=tabula ANGEL_DESCENT_STILLS=<dir>"]
fn write_a_find_on_the_hillside() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let mut run = crate::rules::Run::at_home(7, 1, None, Default::default(), Default::default());
    let keep = crate::kingdom::hillside::KEEP_CENTRE;
    let finds = run.standing_finds();
    let mut near: Vec<_> = finds.iter().map(|(_, f)| *f).collect();
    near.sort_by_key(|f| (f.at.0 - i32::from(keep.0)).abs() + (f.at.1 - i32::from(keep.1)).abs());
    for (k, f) in near.iter().take(3).enumerate() {
        run.walk_kingdom(Some((f.at.0 - 2, f.at.1 + 2)));
        let im = crate::render::overworld::arena::frame_for(&run, 384, 224, Some(1));
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(format!("find-{k}-{:?}.png", f.kind))).unwrap();
    }
}

#[test]
fn birds_wheel_over_a_find_nobody_has_made() {
    let mut im = Img::new(200, 140);
    guides(&mut im, (0, 0), (200, 140), 300, &[(6, 6)]);
    let drawn = (0..im.h).flat_map(|y| (0..im.w).map(move |x| (x, y))).filter(|&(x, y)| im.solid(x, y)).count();
    assert!(drawn >= 6, "birds over it: {drawn}");
    let above = (50..80).flat_map(|y| (60..150).map(move |x| (x, y))).filter(|&(x, y)| im.solid(x, y)).count();
    assert!(above >= 6, "high over it: {above}");
}

#[test]
#[ignore = "writes the land dying and thriving: ANGEL_REALM_PLAN=tabula ANGEL_DESCENT_STILLS=<dir>"]
fn write_the_land_dying_and_thriving() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let mut run = crate::rules::Run::at_home(7, 1, None, Default::default(), Default::default());
    let keep = crate::kingdom::hillside::KEEP_CENTRE;
    let at = (i32::from(keep.0) + 30, i32::from(keep.1) + 22);
    run.walk_kingdom(Some(at));
    run.kingdom.land.harm(at.0 - 8, at.1, 700);
    let g = crate::rules::ecology::glade_of(at.0 + 10, at.1).unwrap();
    let mut grid = run.kingdom.land.vitality.clone();
    if grid.is_empty() {
        grid = vec![crate::rules::ecology::REST; (crate::rules::ecology::COLS * crate::rules::ecology::ROWS) as usize];
    }
    grid[g] = 950;
    run.kingdom.land.vitality = grid;
    use crate::rules::ecology::{Gift, GiftKind};
    for (k, kind) in [GiftKind::Antler, GiftKind::Feather].into_iter().enumerate() {
        let gl = crate::rules::ecology::glade_of(at.0, at.1).unwrap() as u8;
        run.kingdom.land.gifts.push(Gift { glade: gl, kind, left: 7 + k as u64 });
    }
    use crate::rules::ecology::{Quarry, Species};
    let unit = crate::rules::TILE_UNITS;
    run.kingdom.land.quarry.push(Quarry { id: 1, species: Species::Deer, area: crate::rules::ecology::area_of(at.0, at.1) as u8, x: (at.0 as f32 + 3.5) * unit, y: (at.1 as f32 + 1.5) * unit, fleeing: false, east: true, leaving: false });
    let im = crate::render::overworld::arena::frame_for(&run, 384, 224, Some(1));
    image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join("land-dying-thriving.png")).unwrap();
}
