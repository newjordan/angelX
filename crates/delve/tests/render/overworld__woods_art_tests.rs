//! The woods on the kingdom's map.

use super::*;

fn a_tree() -> (i32, i32, Wood) {
    for r in 0..200i32 {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs().max(dy.abs()) != r {
                    continue;
                }
                let (x, y) = (120 + dx, 90 + dy);
                if let Some(w) = timber::tree_at(x, y) {
                    return (x, y, w);
                }
            }
        }
    }
    panic!("no tree on the map");
}

fn drawn(im: &Img) -> usize {
    (0..im.h).flat_map(|y| (0..im.w).map(move |x| (x, y))).filter(|&(x, y)| im.solid(x, y)).count()
}

#[test]
fn a_tree_stands_where_the_rules_grow_it_and_a_stump_once_it_is_felled() {
    let (x, y, w) = a_tree();
    let mut run = Run::new(7, 1, None);
    let origin = (x * TILE - 192, y * TILE - 112);
    let (back, front) = paint(&run, origin, (384, 224), f32::MAX, &[], None).expect("woods in view");
    assert_eq!(drawn(&front), 0, "a knight at the bottom of the map: every tree behind them");
    let standing = drawn(&back);
    assert!(standing > 200, "the trees in view are drawn: {standing}");
    let (_, front) = paint(&run, origin, (384, 224), -1_000.0, &[], None).expect("woods in view");
    assert_eq!(drawn(&front), standing);
    run.kingdom.woods.stumps.push(Stump { at: (x as i16, y as i16), wood: w, fell: 0, dir: 1 });
    run.tick = 10 * crate::rules::HZ as u64;
    let (back, _) = paint(&run, origin, (384, 224), f32::MAX, &[], None).expect("woods in view");
    assert!(drawn(&back) < standing, "the felled tree is a stump now");
    let log = carried(w);
    assert!(log.w >= 8 && log.h >= 3 && log.w <= 24, "{}x{}", log.w, log.h);
}

#[test]
#[ignore = "writes the woods on the map: ANGEL_REALM_PLAN=tabula ANGEL_DESCENT_STILLS=<dir>"]
fn write_woods_on_the_map() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let (x, y, w) = a_tree();
    let mut run = Run::at_home(7, 1, None, Default::default(), Default::default());
    run.walk_kingdom(Some((x, y + 2)));
    if let Some(h) = run.players.get_mut(&1) {
        h.x = (x as f32 + 0.5) * crate::rules::TILE_UNITS;
        h.y = (y as f32 + 1.6) * crate::rules::TILE_UNITS;
        h.log = Some(w);
        h.camera = Some((h.x, h.y - 1.0));
        h.stone = false;
        h.idle = false;
    }
    run.home.stockyard.logs.insert(Wood::Pine, 8);
    let im = crate::render::overworld::arena::frame_for(&run, 384, 224, Some(1));
    image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join("woods-map.png")).unwrap();
    let (ux, uy) = timber::block_spot();
    for (stone, n) in [("limestone", 6), ("freestone", 3), ("basalt", 2), ("tufa", 4)] {
        run.home.stockyard.stone.insert(stone.to_string(), n);
    }
    if let Some(h) = run.players.get_mut(&1) {
        h.log = None;
        h.block = Some("tufa".to_string());
        h.x = ux;
        h.y = uy + 3.0;
        h.camera = Some((h.x, h.y - 1.0));
    }
    let im = crate::render::overworld::arena::frame_for(&run, 384, 224, Some(1));
    image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join("woods-block.png")).unwrap();
    run.kingdom.woods.laid.push(timber::Laid { at: (((ux / crate::rules::TILE_UNITS) as i16) - 2, (uy / crate::rules::TILE_UNITS) as i16), wood: Wood::Pine, tick: 0 });
    if let Some(h) = run.players.get_mut(&1) {
        h.block = None;
        h.x = ux + 4.0;
        h.y = uy + 1.0;
        h.camera = Some((h.x, h.y - 1.0));
    }
    let im = crate::render::overworld::arena::frame_for(&run, 384, 224, Some(1));
    image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join("woods-clearing.png")).unwrap();
    for (stone, n) in [(crate::world::materials::Stone::Limestone, 6), (crate::world::materials::Stone::Granite, 3), (crate::world::materials::Stone::Sandstone, 2)] {
        run.hands.yard.bricks.insert(stone, n);
    }
    run.hands.yard.cut = run.hands.yard.cut.max(11);
    if let Some(castle) = run.sites.keep().and_then(|s| s.castle()) {
        let q = castle.world([crate::rules::hands::QUARRY[0] + 2.0, crate::rules::hands::QUARRY[1] + 2.0, 0.0]);
        if let Some(h) = run.players.get_mut(&1) {
            h.block = None;
            h.x = q[0] / crate::render::overworld::arena::UNIT;
            h.y = q[2] / crate::render::overworld::arena::UNIT;
            h.camera = Some((h.x, h.y - 1.0));
        }
        let im = crate::render::overworld::arena::frame_for(&run, 384, 224, Some(1));
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join("woods-masons.png")).unwrap();
    }
}

#[test]
fn a_felled_tree_topples_over_its_stump_then_lies_by_it() {
    let (x, y, w) = a_tree();
    let mut run = Run::new(7, 1, None);
    let origin = (x * TILE - 192, y * TILE - 112);
    run.kingdom.woods.stumps.push(Stump { at: (x as i16, y as i16), wood: w, fell: 100, dir: 1 });
    let mut seen = Vec::new();
    for t in [100, 100 + FALLS / 2, 100 + FALLS - 1, 100 + FALLS + 2] {
        run.tick = t;
        let (back, _) = paint(&run, origin, (384, 224), f32::MAX, &[], None).expect("woods in view");
        seen.push(drawn(&back));
    }
    assert!(seen.windows(2).any(|p| p[0] != p[1]), "{seen:?}");
    let (im, o) = toppled(&pic(Pic::Tree(w, 0)).0, pic(Pic::Tree(w, 0)).1, std::f32::consts::FRAC_PI_2);
    assert!(drawn(&im) > 50 && o.0 > 0);
}

#[test]
#[ignore = "writes a tree's fall as a strip: ANGEL_DESCENT_STILLS=<dir>"]
fn write_a_tree_falling() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let tree = pic(Pic::Tree(Wood::Oak, 1));
    let frames: Vec<(Img, (i32, i32))> = [0.0f32, 0.3, 0.6, 0.85, 1.0].iter().map(|t| toppled(&tree.0, tree.1, t * t * std::f32::consts::FRAC_PI_2)).collect();
    let cell = frames[0].0.w;
    let mut strip = Img::new(cell * 5, cell);
    strip.rect(0, 0, cell * 5, cell, 'M');
    for (k, (im, _)) in frames.iter().enumerate() {
        strip.stamp(im, k as i32 * cell, 0);
    }
    image::RgbImage::from_raw(strip.w as u32, strip.h as u32, strip.rgb_bytes()).unwrap().save(dir.join("tree-fall.png")).unwrap();
}

#[test]
#[ignore = "writes the courtyard above the Delve: ANGEL_REALM_PLAN=tabula ANGEL_DESCENT_STILLS=<dir>"]
fn write_the_gate_courtyard() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let mut run = Run::at_home(7, 1, None, Default::default(), Default::default());
    run.come_to_the_gate();
    eprintln!("ROOM {:?}", run.room().kind);
    let im = crate::render::overworld::arena::frame_for(&run, 384, 224, Some(1));
    image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join("gate-courtyard.png")).unwrap();
}

#[test]
#[ignore = "writes a knight mid-chop with the beat ring, a CLEAN pop and a streak: ANGEL_REALM_PLAN=tabula ANGEL_DESCENT_STILLS=<dir>"]
fn write_chopping_on_the_beat() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let (x, y, _) = a_tree();
    let mut run = Run::at_home(7, 1, None, Default::default(), Default::default());
    run.walk_kingdom(Some((x - 1, y)));
    let tick = 5_000u64;
    run.tick = tick;
    if let Some(h) = run.players.get_mut(&1) {
        h.x = (x as f32 - 0.4) * crate::rules::TILE_UNITS;
        h.y = (y as f32 + 0.6) * crate::rules::TILE_UNITS;
        h.camera = Some((h.x, h.y - 1.0));
        (h.aim_x, h.aim_y) = (1.0, 0.0);
        h.stone = false;
        h.idle = false;
    }
    let at = (x as i16, y as i16);
    run.kingdom.woods.notches.push(timber::Notch { at, chops: 3, struck: tick - 4, began: tick - 4 - 2 * timber::FELL_BEAT, grade: timber::Cut::Clean as u8, by: 1 });
    run.kingdom.woods.rhythm.insert(1, (tick - 4 - 2 * timber::FELL_BEAT, tick - 4));
    run.kingdom.woods.streaks.insert(1, (3, tick - 4));
    for (name, dt) in [("chop-near", 0u64), ("chop-clean", timber::FELL_BEAT - 4)] {
        run.tick = tick + dt;
        let im = crate::render::overworld::arena::frame_for(&run, 384, 224, Some(1));
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(format!("{name}.png"))).unwrap();
    }
    run.tick = tick;
    run.kingdom.woods.duet = Some((at, tick - 4));
    let im = crate::render::overworld::arena::frame_for(&run, 384, 224, Some(1));
    image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join("chop-duet.png")).unwrap();
}

#[test]
#[ignore = "writes the Undercroft: ANGEL_REALM_PLAN=tabula ANGEL_DESCENT_STILLS=<dir>"]
fn write_the_undercroft() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let run = Run::at_home(7, 1, None, Default::default(), Default::default());
    eprintln!("ROOM {:?}", run.room().kind);
    let im = crate::render::overworld::arena::frame_for(&run, 384, 224, Some(1));
    image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join("undercroft.png")).unwrap();
    let mut run = crate::first_session::live_start_first(1, 1);
    eprintln!("LIVE ROOM {:?}", run.room().kind);
    run.step(&std::collections::BTreeMap::new());
    let im = crate::render::overworld::arena::frame_for(&run, 384, 224, Some(1));
    image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join("live-start.png")).unwrap();
}

#[test]
#[ignore = "writes the teachers with their board: ANGEL_REALM_PLAN=tabula ANGEL_DESCENT_STILLS=<dir>"]
fn write_the_teachers() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let mut run = Run::at_home(7, 1, None, Default::default(), Default::default());
    run.walk_kingdom(None);
    let Some(castle) = run.sites.keep().and_then(|s| s.castle()) else { return };
    let w = castle.world([7.0, -11.0, 0.0]);
    if let Some(h) = run.players.get_mut(&1) {
        h.x = w[0] / crate::render::overworld::arena::UNIT;
        h.y = w[2] / crate::render::overworld::arena::UNIT + 2.0;
        h.camera = Some((h.x, h.y - 1.0));
        h.stone = false;
        h.idle = false;
    }
    let im = crate::render::overworld::arena::frame_for(&run, 384, 224, Some(1));
    image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join("teachers.png")).unwrap();
}

#[test]
#[ignore = "writes the woods scene as the dev host starts it: ANGEL_REALM_PLAN=tabula ANGEL_DESCENT_STILLS=<dir>"]
fn write_the_woods_scene() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let mut run = Run::at_home(7, 1, None, Default::default(), Default::default());
    let (bx, by) = timber::block_spot();
    let tile = crate::rules::TILE_UNITS;
    run.walk_kingdom(Some(((bx / tile) as i32 + 1, (by / tile) as i32 + 2)));
    let im = crate::render::overworld::arena::frame_for(&run, 384, 224, Some(1));
    image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join("woods-scene.png")).unwrap();
    eprintln!("BLOCK at px {:?}", ((bx * crate::render::overworld::arena::UNIT) as i32, (by * crate::render::overworld::arena::UNIT) as i32));
    let woods = paint(&run, (((bx * crate::render::overworld::arena::UNIT) as i32) - 100, ((by * crate::render::overworld::arena::UNIT) as i32) - 60), (200, 120), f32::MAX, &[], None);
    eprintln!("PAINTED {}", woods.is_some());
    if let Some((back, _)) = woods {
        let n = (0..back.h).flat_map(|y| (0..back.w).map(move |x| (x, y))).filter(|&(x, y)| back.solid(x, y) && (x - 100).abs() < 8 && (y - 60).abs() < 10).count();
        eprintln!("PIXELS NEAR THE BLOCK {n}");
    }
    for i in 0..4 {
        let (x0, y0, x1, y1) = crate::kingdom::hillside::WOODS[i];
        let cap = ((i32::from(x1) - i32::from(x0) + 1) * (i32::from(y1) - i32::from(y0) + 1)) as u32 * crate::kingdom::hillside::WOOD_DENSITY;
        run.home.industry.nature.insert(format!("wood-{i}"), cap / 2);
    }
    let im = crate::render::overworld::arena::frame_for(&run, 384, 224, Some(1));
    image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join("woods-cut.png")).unwrap();
}

#[test]
fn the_chopping_block_and_its_pile_are_pictures_with_something_in_them() {
    for p in [Pic::Block, Pic::Pile(Wood::Oak), Pic::Stump(Wood::Oak, 0), Pic::Log(Wood::Pine)] {
        let d = pic(p);
        let (im, o) = &*d;
        eprintln!("PIC {}x{} origin {:?} drawn {}", im.w, im.h, o, drawn(im));
        assert!(drawn(im) > 12, "a picture with something in it");
        assert!(o.0 >= 0 && o.1 >= 0 && o.0 <= im.w && o.1 <= im.h + 8, "its foot within it: {o:?} in {}x{}", im.w, im.h);
    }
}

#[test]
fn the_chopping_block_stands_on_its_tile_and_its_pile_beside_it_once_there_are_logs() {
    let mut run = Run::new(7, 1, None);
    let (ux, uy) = timber::block_spot();
    let (bx, by) = ((ux * crate::render::overworld::arena::UNIT) as i32, (uy * crate::render::overworld::arena::UNIT) as i32);
    let origin = (bx - 100, by - 60);
    let (back, _) = paint(&run, origin, (200, 120), f32::MAX, &[], None).expect("the block is in view");
    let d = pic(Pic::Block);
    let (im, o) = &*d;
    let mut hits = 0;
    for y in 0..im.h {
        for x in 0..im.w {
            if let Some(c) = im.get(x, y).filter(|_| im.solid(x, y)) {
                if back.get(bx - origin.0 - o.0 + x, by - origin.1 - o.1 + y) == Some(c) {
                    hits += 1;
                }
            }
        }
    }
    assert!(hits > drawn(im) / 2, "the block is drawn: {hits} of {}", drawn(im));
    let before = drawn(&back);
    run.home.stockyard.logs.insert(Wood::Oak, 3);
    let (back, _) = paint(&run, origin, (200, 120), f32::MAX, &[], None).expect("in view");
    assert!(drawn(&back) > before + 50, "the pile stands beside the block");
}

#[test]
fn a_knights_ring_stands_at_a_tree_a_friend_struck_last() {
    let (x, y, _) = a_tree();
    let mut run = Run::at_home(7, 1, None, Default::default(), Default::default());
    run.walk_kingdom(Some((x - 1, y)));
    run.join_seat(2, "Friend");
    let tick = 9_000u64;
    run.tick = tick;
    for id in [1u32, 2] {
        if let Some(h) = run.players.get_mut(&id) {
            h.x = (x as f32 - 0.4) * crate::rules::TILE_UNITS;
            h.y = (y as f32 + 0.6) * crate::rules::TILE_UNITS;
            (h.aim_x, h.aim_y) = (1.0, 0.0);
            (h.stone, h.idle, h.away, h.absent) = (false, false, false, false);
        }
    }
    let at = (x as i16, y as i16);
    if run.tree_for(1).map(|t| t.0) != Some(at) {
        return;
    }
    run.kingdom.woods.notches.push(timber::Notch { at, chops: 2, struck: tick - 3, began: tick - 30, grade: 1, by: 2 });
    run.kingdom.woods.rhythm.insert(1, (tick - 50, tick - 8));
    let origin = (x * TILE - 192, y * TILE - 112);
    let (_, with_ring) = paint(&run, origin, (384, 224), f32::MAX, &[], Some(1)).expect("in view");
    let (_, without) = paint(&run, origin, (384, 224), f32::MAX, &[], None).expect("in view");
    assert!(drawn(&with_ring) > drawn(&without), "the ring is drawn for knight one");
}
