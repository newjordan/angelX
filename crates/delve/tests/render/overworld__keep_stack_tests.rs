//! The Keep stood back as a pixel stack.

use super::*;

fn castle() -> &'static Castle {
    crate::world::works::castle(crate::world::works::KEEP).expect("the great tower")
}

#[test]
fn the_view_stood_back_is_ground_edge_to_edge_and_the_castle_on_it() {
    let c = castle();
    for tick in [0, PERIOD / 4, PERIOD / 2] {
        let d = diorama(c, c.len(), c.len(), &[], tick, 0.0, &Default::default(), &|_| true, (384, 224));
        let bare = (0..224).flat_map(|y| (0..384).map(move |x| (x, y))).filter(|&(x, y)| !d.ground.solid(x, y)).count();
        assert_eq!(bare, 0, "the ground fills the view at tick {tick}");
        let stone = (0..224).flat_map(|y| (0..384).map(move |x| (x, y))).filter(|&(x, y)| d.castle.solid(x, y)).count();
        assert!(stone > 384 * 224 / 8, "the castle stands large in the view: {stone}");
    }
    let none = diorama(c, 0, 0, &[], 0, 0.0, &Default::default(), &|_| true, (384, 224));
    let _ = diorama(c, 10, 10, &[], 1_000, 0.0, &Default::default(), &|_| true, (384, 224));
    let soon = diorama(c, 20, 20, &[], 1_001, 0.0, &Default::default(), &|_| true, (384, 224));
    let later = diorama(c, 20, 20, &[], 1_000 + REMAKE, 0.0, &Default::default(), &|_| true, (384, 224));
    let count = |im: &Img| (0..224).flat_map(|y| (0..384).map(move |x| (x, y))).filter(|&(x, y)| im.solid(x, y)).count();
    assert!(count(&soon.castle) <= count(&later.castle));
    assert!(count(&none.castle) < 384 * 224 / 20, "{}", count(&none.castle));
    let mid = middle(c);
    let (x, y) = none.lens.place(mid[0], mid[1]);
    assert_eq!((x, y), anchor(384, 224));
}

#[test]
fn the_sway_goes_either_way_and_back() {
    let (lo, _) = angle(PERIOD * 3 / 4);
    let (hi, _) = angle(PERIOD / 4);
    assert_eq!((lo, hi), (0, STEPS - 1));
    assert_eq!(angle(0), angle(PERIOD));
}

#[test]
#[ignore = "writes the Keep stood back: ANGEL_DESCENT_STILLS=<dir>"]
fn write_keep_stood_back() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let c = castle();
    for (name, laid, tick) in [("all-left", c.len(), PERIOD * 3 / 4), ("all-right", c.len(), PERIOD / 4), ("third", c.len() / 3, 0)] {
        let t = std::time::Instant::now();
        let d = diorama(c, laid, laid + 400, &[], tick, 0.0, &Default::default(), &|_| true, (384, 224));
        let first = t.elapsed();
        let t = std::time::Instant::now();
        let _ = diorama(c, laid, laid + 400, &[], tick, 0.0, &Default::default(), &|_| true, (384, 224));
        eprintln!("STOOD {name}: first {first:?}, again {:?}", t.elapsed());
        let mut im = d.ground.clone();
        im.stamp(&d.castle, 0, 0);
        im.stamp(&d.before, 0, 0);
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(format!("stood-{name}.png"))).unwrap();
    }
}

#[test]
fn the_bay_the_masons_wait_on_shows_as_a_ghost_only_while_they_wait() {
    use crate::render::overworld::keep_flat::falsework_built;
    let c = castle();
    let grey = |im: &crate::render::overworld::ink::Img| {
        let g = crate::render::overworld::ink::ink('h').unwrap();
        (0..im.h).flat_map(|y| (0..im.w).map(move |x| (x, y))).filter(|&(x, y)| im.solid(x, y) && im.get(x, y) == Some(g)).count()
    };
    let Some(bay) = c.falsework.iter().map(|f| f.appears).filter(|&a| a > 40).min() else { return };
    let blocked = falsework_built(c, bay, bay - 1, 0, false);
    let raised = falsework_built(c, bay, bay + 200, 0, false);
    let short = falsework_built(c, bay - 10, bay - 1, 0, false);
    let replay = falsework_built(c, bay, bay, 0, false);
    assert!(grey(&blocked) > 0, "blocked at the bay: its ghost");
    assert_eq!(grey(&raised), 0, "the bay raised: no ghost");
    assert_eq!(grey(&short), 0, "short of the bay, still laying: no ghost");
    assert_eq!(grey(&replay), 0, "a replay (built is the stone shown): no ghost");
    let held = falsework_built(c, bay - 10, bay - 11, 0, true);
    assert!(grey(&held) > 0, "poles short: the next bay's ghost");
    if let Ok(dir) = std::env::var("ANGEL_DESCENT_STILLS") {
        let dir = std::path::PathBuf::from(dir);
        let mut bg = crate::render::overworld::ink::Img::new(blocked.w, blocked.h);
        bg.rect(0, 0, blocked.w, blocked.h, 'm');
        bg.stamp(&blocked, 0, 0);
        image::RgbImage::from_raw(bg.w as u32, bg.h as u32, bg.rgb_bytes()).unwrap().save(dir.join("bay-ghost.png")).unwrap();
    }
}
