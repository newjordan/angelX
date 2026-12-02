//! Down the strata: the old shaft, ladders home, sinking a new shaft, the
//! pick a band asks, digging on a layer below, and a guest reading it all.

use super::*;
use crate::rules::{Input, Run};
use std::collections::BTreeMap;

fn host_in_cave(seed: u64) -> Run {
    let mut host = Run::new(seed, 1, Some("Ash"));
    host.enter_cave(false);
    assert!(host.caves.inside(1) && host.caves.inside(2));
    host
}

fn field_mut(host: &mut Run, who: u32) -> &mut Field {
    match host.caves.depth_of(who) {
        Some(0) | None => &mut host.caves,
        Some(d) => host.caves.deep.get_mut(&d).unwrap(),
    }
}

fn put(host: &mut Run, who: u32, at: (i32, i32)) {
    let seat = field_mut(host, who).seats.get_mut(&who).expect("seat");
    seat.place(at.0 as i32, at.1 as i32);
    seat.cool = 0;
    seat.coast = 0;
    seat.step_dx = 0;
    seat.step_dy = 0;
}

fn at_of(host: &Run, who: u32) -> (i32, i32) {
    let s = host.caves.field_of(who).seats[&who];
    (i32::from(s.x), i32::from(s.y))
}

fn idle(host: &mut Run, n: u32, input: Input) {
    for _ in 0..n {
        host.step(&BTreeMap::from([(1, input), (2, Input::default())]));
    }
}

fn take_down(host: &mut Run) {
    let way = host.caves.field_of(1).ground().way_down();
    put(host, 1, way);
    idle(host, CLIMB_HOLD + 2, Input::default());
}

#[test]
fn the_old_shaft_takes_a_knight_down_after_a_still_moment() {
    let mut host = host_in_cave(7);
    let shaft = shaft_cell(host.caves.seed);
    assert!(host.caves.cell(shaft.0, shaft.1).is_some_and(|c| c.open()));
    assert_ne!(shaft, exit_cell(host.caves.seed));
    put(&mut host, 1, shaft);
    idle(&mut host, CLIMB_HOLD / 2, Input::default());
    assert_eq!(host.caves.depth_of(1), Some(0), "not at once");
    idle(&mut host, CLIMB_HOLD, Input::default());
    assert_eq!(host.caves.depth_of(1), Some(1), "down after the hold");
    assert_eq!(host.caves.depth_of(2), Some(0), "the other knight stays above");
    assert!(host.caves.inside(1), "a knight below is still in the cave");
    let landing = host.caves.deep[&1].ground().landing();
    let here = at_of(&host, 1);
    assert_ne!(here, landing, "a step off the ladder, not on it");
    assert!((here.0 - landing.0).abs().max((here.1 - landing.1).abs()) <= 5);
    assert!(
        host.seat_notices.iter().any(|(id, l)| *id == 1 && l.starts_with("LAYER 1 · THE ROOTBOUND MARCH")),
        "{:?}",
        host.seat_notices
    );
}

#[test]
fn the_ladder_at_the_landing_climbs_home_beside_the_shaft() {
    let mut host = host_in_cave(7);
    take_down(&mut host);
    assert_eq!(host.caves.depth_of(1), Some(1));
    let up = host.caves.deep[&1].ground().way_up();
    put(&mut host, 1, up);
    idle(&mut host, CLIMB_HOLD + 2, Input::default());
    assert_eq!(host.caves.depth_of(1), Some(0));
    let shaft = shaft_cell(host.caves.seed);
    let here = at_of(&host, 1);
    assert!((here.0 - shaft.0).abs().max((here.1 - shaft.1).abs()) <= 5, "{here:?} far from {shaft:?}");
}

#[test]
fn walking_over_a_ladder_does_not_climb_it() {
    let mut host = host_in_cave(7);
    let shaft = shaft_cell(host.caves.seed);
    put(&mut host, 1, (shaft.0 - 1, shaft.1));
    let right = Input { move_x: 1, ..Input::default() };
    for _ in 0..(MOVE_EVERY as u32 * 3) {
        host.step(&BTreeMap::from([(1, right), (2, Input::default())]));
    }
    assert_eq!(host.caves.depth_of(1), Some(0));
}

#[test]
fn a_far_end_the_shafts_do_not_reach_is_sunk_by_digging() {
    let mut host = host_in_cave(9);
    take_down(&mut host);
    assert_eq!(host.caves.depth_of(1), Some(1));
    take_down(&mut host);
    assert_eq!(host.caves.depth_of(1), Some(1), "layer 2 has no shaft yet");
    assert_eq!(host.caves.sunk, 0);
    let dig = Input { interact: true, ..Input::default() };
    let swings = sink_swings(2);
    let mut guard = 0;
    while host.caves.deep[&1].sinking < swings - 1 && guard < 1000 {
        idle(&mut host, 1, dig);
        guard += 1;
    }
    assert_eq!(host.caves.deep[&1].sinking, swings - 1);
    assert!(host.caves.sunk < 2, "one swing short");
    idle(&mut host, u32::from(SWING_EVERY) + 1, dig);
    assert_eq!(host.caves.sunk, 2, "sunk on the last swing");
    assert_eq!(host.caves.deep[&1].sinking, 0);
    idle(&mut host, CLIMB_HOLD + 2, Input::default());
    assert_eq!(host.caves.depth_of(1), Some(2), "and the new shaft takes them down");
}

#[test]
fn a_band_below_asks_for_a_better_pick() {
    let mut host = host_in_cave(5);
    host.caves.sunk = 10;
    host.move_to_layer(1, 10);
    assert_eq!(host.caves.depth_of(1), Some(10));
    let way = host.caves.deep[&10].ground().way_down();
    put(&mut host, 1, way);
    let dig = Input { interact: true, ..Input::default() };
    idle(&mut host, 30 * u32::from(SWING_EVERY), dig);
    assert_eq!(host.caves.sunk, 10, "the Ironfold rings under a spade");
    assert_eq!(host.caves.deep[&10].sinking, 0);
    assert!(host.seat_notices.iter().any(|(id, l)| *id == 1 && l.contains("TIER 2 PICK")));
    field_mut(&mut host, 1).seats.get_mut(&1).unwrap().tool = 2;
    idle(&mut host, 30 * u32::from(SWING_EVERY), dig);
    assert_eq!(host.caves.sunk, 11, "an iron pick cuts it");
}

#[test]
fn no_knight_goes_below_the_deepest_shaft() {
    let mut host = host_in_cave(5);
    host.move_to_layer(1, 4);
    assert_eq!(host.caves.depth_of(1), Some(0), "layer 4 is not reached yet");
    host.move_to_layer(1, 1);
    assert_eq!(host.caves.depth_of(1), Some(1), "layer 1 always is");
}

#[test]
fn digging_below_changes_that_layer_only() {
    let mut host = host_in_cave(7);
    take_down(&mut host);
    let here = at_of(&host, 1);
    let field = host.caves.field_of(1);
    let mut target = None;
    'look: for r in 1..30 {
        for y in here.1 - r..=here.1 + r {
            for x in here.0 - r..=here.0 + r {
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let stand = (x, y);
                    let wall = (x + dx, y + dy);
                    let ok_stand = field.cell(stand.0, stand.1).is_some_and(|c| c.open() && c.fluid == 0);
                    let ok_wall = field.cell(wall.0, wall.1).is_some_and(|c| c.wall() && c.loose());
                    if ok_stand && ok_wall && stand != field.ground().way_up() && stand != field.ground().way_down() {
                        target = Some((stand, (dx, dy), wall));
                        break 'look;
                    }
                }
            }
        }
    }
    let (stand, (dx, dy), wall) = target.expect("rock to dig");
    put(&mut host, 1, stand);
    let swing = Input { fire: true, aim_x: dx as _, aim_y: dy as _, ..Input::default() };
    for _ in 0..(u32::from(SWING_EVERY) * 8) {
        host.step(&BTreeMap::from([(1, swing), (2, Input::default())]));
        if host.caves.deep[&1].cell(wall.0, wall.1).is_some_and(|c| !c.wall()) {
            break;
        }
    }
    assert!(host.caves.deep[&1].cell(wall.0, wall.1).is_some_and(|c| !c.wall()), "the rock below broke");
    assert!(!host.caves.deep[&1].changes.is_empty());
    assert!(
        !host.caves.changes.contains_key(&(((wall.0 as u32) & 0x0fff) | (((wall.1 as u32) & 0x0fff) << 12))),
        "the break was written to the layer below, not the authored cave"
    );
}

#[test]
fn a_guest_reads_the_layers_below_and_the_shafts() {
    let mut host = host_in_cave(7);
    take_down(&mut host);
    host.caves.sunk = 3;
    let json = serde_json::to_string(&host.caves).unwrap();
    let guest: Field = serde_json::from_str(&json).unwrap();
    assert_eq!(guest.fingerprint(), host.caves.fingerprint());
    assert_eq!(guest.depth_of(1), Some(1));
    assert_eq!(guest.sunk, 3);
    assert_eq!(guest.field_of(1).view().fingerprint(), host.caves.field_of(1).view().fingerprint());
    let plain = host_in_cave(7);
    let wire = serde_json::to_string(&plain.caves).unwrap();
    assert!(!wire.contains("deep") && !wire.contains("sunk") && !wire.contains("depth"), "{wire}");
}

#[test]
fn every_layer_below_is_ticked_and_its_lakes_stay_put() {
    let mut host = host_in_cave(3);
    host.caves.sunk = 40;
    host.move_to_layer(1, 34);
    host.move_to_layer(2, 1);
    assert_eq!(host.caves.depth_of(1), Some(34));
    assert_eq!(host.caves.depth_of(2), Some(1));
    idle(&mut host, 90, Input::default());
    assert!(host.caves.deep[&34].changes.len() < 40, "{}", host.caves.deep[&34].changes.len());
    assert!(host.caves.open());
}

#[test]
#[ignore = "writes descent stills to ANGEL_DESCENT_STILLS"]
fn write_descent_stills() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    std::fs::create_dir_all(&dir).unwrap();
    let save = |name: &str, im: &crate::ink::Img| {
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes())
            .expect("a frame")
            .save(dir.join(name))
            .expect("a still written");
    };
    let screen = |host: &Run| {
        let (w, h) = party::seat_size();
        seat_frame(host, w as i32, h as i32, Some(1))
    };
    let mut host = host_in_cave(7);
    let shaft = shaft_cell(host.caves.seed);
    put(&mut host, 1, (shaft.0, shaft.1 + 2));
    idle(&mut host, 4, Input::default());
    save("d0-old-shaft.png", &screen(&host));
    host.caves.sunk = 200;
    for depth in [1u16, 15, 34, 47, 66, 160] {
        host.move_to_layer(1, depth);
        assert_eq!(host.caves.depth_of(1), Some(depth));
        if depth == 47 {
            let s = field_mut(&mut host, 1).seats.get_mut(&1).unwrap();
            s.tool = 3;
            s.stow("basalt", 2);
            s.stow("coal", 1);
            s.stow("iron-ore", 1);
            s.stow("mithril", 1);
        }
        idle(&mut host, 6, Input::default());
        save(&format!("d{depth}-landing.png"), &screen(&host));
        let way = host.caves.field_of(1).ground().way_down();
        put(&mut host, 1, (way.0, way.1 + 2));
        idle(&mut host, 4, Input::default());
        save(&format!("d{depth}-far-end.png"), &screen(&host));
    }
    let mut host = host_in_cave(9);
    host.move_to_layer(1, 1);
    let way = host.caves.field_of(1).ground().way_down();
    put(&mut host, 1, way);
    let dig = Input { interact: true, ..Input::default() };
    idle(&mut host, 5 * u32::from(SWING_EVERY), dig);
    save("d1-sinking.png", &screen(&host));
}

fn break_rock_beside(host: &mut Run) -> (i32, i32) {
    let here = at_of(host, 1);
    let field = host.caves.field_of(1);
    let ways = (field.ground().way_up(), field.ground().way_down());
    let mut target = None;
    'look: for r in 1..30 {
        for y in here.1 - r..=here.1 + r {
            for x in here.0 - r..=here.0 + r {
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let stand = (x, y);
                    let wall = (x + dx, y + dy);
                    if field.cell(stand.0, stand.1).is_some_and(|c| c.open() && c.fluid == 0)
                        && field.cell(wall.0, wall.1).is_some_and(|c| c.wall() && c.loose())
                        && stand != ways.0
                        && stand != ways.1
                    {
                        target = Some((stand, (dx, dy), wall));
                        break 'look;
                    }
                }
            }
        }
    }
    let (stand, (dx, dy), wall) = target.expect("rock to dig");
    put(host, 1, stand);
    let swing = Input { fire: true, aim_x: dx as _, aim_y: dy as _, ..Input::default() };
    for _ in 0..(u32::from(SWING_EVERY) * 8) {
        host.step(&BTreeMap::from([(1, swing), (2, Input::default())]));
        if host.caves.field_of(1).cell(wall.0, wall.1).is_some_and(|c| !c.wall()) {
            break;
        }
    }
    assert!(host.caves.field_of(1).cell(wall.0, wall.1).is_some_and(|c| !c.wall()));
    wall
}

#[test]
fn a_dig_below_and_a_sunk_shaft_last_into_the_next_run() {
    let mut host = host_in_cave(9);
    take_down(&mut host);
    let wall = break_rock_beside(&mut host);
    host.caves.sunk = 3;
    host.bank_strata();
    assert_eq!(host.home.strata.sunk, 3);
    assert!(host.home.strata.dug.get(&1).is_some_and(|d| !d.is_empty()));
    assert_eq!(host.home.strata.deepest, 1);
    let rev = host.home.strata.rev;
    host.bank_strata();
    assert_eq!(host.home.strata.rev, rev, "nothing new, no new rev");

    let saved = serde_json::to_string(&host.home).unwrap();
    let home: crate::rules::home::Home = serde_json::from_str(&saved).unwrap();
    let mut next = Run::new(77, 1, Some("Ash"));
    next.home = home;
    next.enter_cave(false);
    assert_eq!(next.caves.sunk, 3, "the shafts are still sunk");
    next.move_to_layer(1, 1);
    assert_eq!(next.caves.depth_of(1), Some(1));
    assert!(next.caves.deep[&1].cell(wall.0, wall.1).is_some_and(|c| !c.wall()), "the dug cell is still dug");
    next.move_to_layer(1, 3);
    assert_eq!(next.caves.depth_of(1), Some(3), "and the deepest shaft still goes down");
}

#[test]
fn a_hosted_sync_keeps_the_strata() {
    let mut host = host_in_cave(9);
    take_down(&mut host);
    break_rock_beside(&mut host);
    host.bank_strata();
    let kept = host.home.strata.clone();
    assert!(!kept.is_empty());
    let mut journal = crate::rules::host_commands::Journal::new("hosted".into(), host.raid_id);
    journal
        .sync_home(&mut host, crate::rules::home::Home::default(), crate::realm::Spoils::default())
        .expect("hosted sync");
    assert_eq!(host.home.strata, kept, "the hosted cycle wiped the strata");
}

#[test]
fn the_kept_strata_take_the_newer_copy_and_refuse_a_bad_one() {
    use super::delving::Delving;
    let mut a = Delving { rev: 2, sunk: 4, ..Delving::default() };
    let b = Delving { rev: 5, sunk: 6, deepest: 5, ..Delving::default() };
    a.meet(&b);
    assert_eq!(a.sunk, 6);
    let older = Delving { rev: 1, sunk: 9, ..Delving::default() };
    a.meet(&older);
    assert_eq!(a.sunk, 6, "an older copy does not win");
    let mut bad = Delving { rev: 9, sunk: 2, ..Delving::default() };
    bad.dug.insert(7, BTreeMap::from([(1, 1)]));
    assert!(!bad.valid(), "dug cells below the deepest shaft");
    a.meet(&bad);
    assert_eq!(a.sunk, 6, "a bad copy does not win");
    assert!(!Delving { sunk: strata::DEEPEST + 1, ..Delving::default() }.valid());
}

#[test]
fn a_built_lift_rides_past_empty_layers_to_the_next_station() {
    let mut host = host_in_cave(9);
    host.caves.sunk = 12;
    host.home.strata.sunk = 12;
    for d in 1..=12 {
        host.home.strata.lifts.insert(d, 1);
    }
    host.home.strata.heads.push(delving::Head {
        layer: 8, body: 0, face: (5, 5), front: (5, 6), good: "coal".into(), richness: 1, pile: 0, left: 10, who: 1, built: 0,
        carts: 0, track: Vec::new(), credit: 0, held: String::new(), water: 0, assay: 0,
    });
    assert_eq!(host.ride_to(0, true), 8, "down to the station");
    assert_eq!(host.ride_to(8, true), 12, "on to the deepest shaft");
    assert_eq!(host.ride_to(12, false), 8, "up to the station");
    assert_eq!(host.ride_to(8, false), 0, "and up to the living cave");
    host.home.strata.lifts.remove(&10);
    assert_eq!(host.ride_to(9, true), 10);
    assert_eq!(host.ride_to(8, true), 9, "the ride stops where the lifts stop");
    host.home.strata.lifts.insert(10, 1);
    take_down(&mut host);
    assert_eq!(host.caves.depth_of(1), Some(1), "the ladder: one layer");
    let way = host.caves.field_of(1).ground().way_down();
    put(&mut host, 1, way);
    idle(&mut host, 2, Input { dash: true, ..Input::default() });
    assert_eq!(host.caves.depth_of(1), Some(8), "dash: the lift to the station");
}

#[test]
fn the_first_knight_into_the_strata_is_told_what_they_are_for_once() {
    let mut host = host_in_cave(7);
    take_down(&mut host);
    assert_eq!(host.caves.depth_of(1), Some(1));
    let told = |h: &Run| h.seat_notices.iter().filter(|(id, l)| *id == 1 && l.starts_with("THE STRATA:")).count();
    assert_eq!(told(&host), 1, "{:?}", host.seat_notices);
    host.seat_notices.clear();
    host.move_to_layer(1, 0);
    host.move_to_layer(1, 1);
    assert_eq!(told(&host), 0, "once, not every time");
    assert_eq!(host.caves.depth_of(2), Some(0));
    host.move_to_layer(2, 1);
    assert!(host.seat_notices.iter().any(|(id, l)| *id == 2 && l.starts_with("THE STRATA:")), "{:?}", host.seat_notices);
}
