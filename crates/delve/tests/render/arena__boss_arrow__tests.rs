//! The way to the boss on a seat's screen: five minutes on a floor with its
//! guardian unfound, a gold arrow and its words, clear of the knight
//! (`ANGEL_ARENA_SHOTS=<dir> cargo test -p angel-delve write_boss_arrow_shots
//! -- --ignored` writes the seat's whole screen with it, and the flask on
//! the bar).
use super::*;
use crate::rules::guide::BOSS_HINT_AFTER;

fn late() -> Run {
    (1..200)
        .map(|seed| {
            let mut run = Run::new(seed, 1, None);
            run.enemies.clear();
            run.floor_plates.clear();
            run.floor_began = 1;
            run.tick = 1 + BOSS_HINT_AFTER;
            run
        })
        .find(|run| run.boss_way(Some(1)).is_some())
        .expect("a first floor with its guardian away")
}

fn overlaps(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

#[test]
fn five_minutes_on_the_way_to_the_boss_is_drawn_clear_of_the_knight() {
    let mut run = late();
    let (w, h) = (run.room().width(), run.room().height());
    for (fx, fy) in [(0.5, 0.5), (0.15, 0.5), (0.85, 0.5), (0.5, 0.2), (0.5, 0.85), (0.15, 0.2), (0.85, 0.85)] {
        let hero = run.players.get_mut(&1).unwrap();
        (hero.x, hero.y) = (w * fx, h * fy);
        let origin = camera::view_origin(&run, Some(1));
        let mut cv = Img::new(NATIVE_W, NATIVE_H);
        let boxes = boss_arrow(&mut cv, &run, Some(1), origin);
        assert_eq!(boxes.len(), 2, "an arrow and its words");
        let (kx, ky) = at(run.players[&1].x, run.players[&1].y);
        let knight = (kx - origin.0 - 8, ky - origin.1 - 18, 16, 24);
        for b in &boxes {
            assert!(!overlaps(*b, knight), "at {fx},{fy}: {b:?} over the knight {knight:?}");
        }
        assert!((0..NATIVE_H).any(|y| (0..NATIVE_W).any(|x| cv.get(x, y).is_some())), "drawn");
    }
    run.tick = BOSS_HINT_AFTER - 1;
    let mut cv = Img::new(NATIVE_W, NATIVE_H);
    assert!(boss_arrow(&mut cv, &run, Some(1), (0, 0)).is_empty());
}

#[test]
#[ignore = "writes the boss arrow review PNGs"]
fn write_boss_arrow_shots() {
    let dir = std::path::PathBuf::from(std::env::var_os("ANGEL_ARENA_SHOTS").expect("shot directory"));
    std::fs::create_dir_all(&dir).unwrap();
    let h = NATIVE_H + party::BAND_H + party::HUD_H;
    let mut run = late();
    run.players.get_mut(&1).unwrap().flask = crate::rules::flask::FULL * 3 / 5;
    run.players.get_mut(&1).unwrap().hand = vec!["mana-potion".into()];
    for (name, fx) in [("middle", 0.5), ("left", 0.12), ("right", 0.88)] {
        let (w, rh) = (run.room().width(), run.room().height());
        let hero = run.players.get_mut(&1).unwrap();
        (hero.x, hero.y) = (w * fx, rh * 0.5);
        let img = seat_frame(&run, NATIVE_W, h, Some(1));
        image::save_buffer(dir.join(format!("boss-arrow-{name}-3x.png")), &img.rgba_scaled(3),
            img.w as u32 * 3, img.h as u32 * 3, image::ColorType::Rgba8).unwrap();
    }
}
