//! Where a drop comes to rest (`rest_spot`): on ground a knight can walk to
//! and take it up from, never in a wall, a pit or out of reach (2026-11-20
//! playtest: "items should not clip into areas where you can't pick them
//! up").

use super::*;

fn bare() -> Run {
    let mut run = Run::new(4, 1, Some("Bree"));
    run.begin_in(Pack::Crypt);
    let room = run.dungeon.rooms.iter().position(|r| r.kind == RoomKind::Fight).unwrap();
    run.enter_for_test(room);
    run.calm_for_test();
    run.enemies.clear();
    run.projectiles.clear();
    let at = run.at;
    let (cols, rows) = (run.room().cols, run.room().rows);
    for y in 1..rows - 1 {
        for x in 1..cols - 1 {
            run.dungeon.rooms[at].set_for_test(x, y, Tile::Floor);
        }
    }
    run.dungeon.rooms[at].items.clear();
    let hero = run.players.get_mut(&1).unwrap();
    (hero.x, hero.y, hero.stone, hero.idle) = (10.0, 14.0, false, false);
    run
}

fn tile_of(run: &Run, (x, y): (f32, f32)) -> Tile {
    run.room().tile((x / TILE_UNITS).floor() as i32, (y / TILE_UNITS).floor() as i32)
}

fn takeable(run: &Run, (x, y): (f32, f32)) -> bool {
    (0..=16).any(|i| {
        (0..16).any(|k| {
            let r = i as f32 * PICKUP_REACH / 16.0;
            let a = k as f32 / 16.0 * std::f32::consts::TAU;
            let (sx, sy) = (x + a.cos() * r, y + a.sin() * r);
            run.settlement_walkable_for_test(sx, sy)
        })
    })
}

#[test]
fn a_drop_on_open_floor_stays_exactly_where_it_fell() {
    let run = bare();
    for spot in [(10.0, 14.0), (17.3, 9.1), (24.0, 12.0)] {
        assert_eq!(run.lay_spot(spot.0, spot.1), spot, "nothing to move it off");
    }
}

#[test]
fn a_drop_in_a_wall_or_a_block_lands_on_the_floor_beside_it() {
    let mut run = bare();
    let at = run.at;
    run.dungeon.rooms[at].set_for_test(8, 3, Tile::Block);
    for spot in [(9.0, 0.6), (17.0, 7.0), (-1.0, 14.0), (9.0, run.room().height() + 1.0)] {
        let landed = run.lay_spot(spot.0, spot.1);
        assert!(tile_of(&run, landed).ground(), "{spot:?} -> {landed:?} is ground");
        assert!(takeable(&run, landed), "{spot:?} -> {landed:?} can be taken up");
        assert!((landed.0 - spot.0).hypot(landed.1 - spot.1) < TILE_UNITS * 2.5, "{spot:?} -> {landed:?}: the nearest, not just any");
    }
}

#[test]
fn a_drop_over_a_pit_or_water_lands_on_the_lip() {
    let mut run = bare();
    let at = run.at;
    for x in 6..12 {
        for y in 2..6 {
            run.dungeon.rooms[at].set_for_test(x, y, Tile::Hazard);
        }
    }
    let landed = run.lay_spot(18.0, 7.5);
    assert!(tile_of(&run, landed).ground(), "{landed:?}");
    assert!(takeable(&run, landed));
    let (col, row) = ((landed.0 / TILE_UNITS).floor(), (landed.1 / TILE_UNITS).floor());
    let (fx, fy) = (landed.0 - col * TILE_UNITS, landed.1 - row * TILE_UNITS);
    assert!((spoils::LAY_INSET - 1e-4..=TILE_UNITS - spoils::LAY_INSET + 1e-4).contains(&fx), "{fx}");
    assert!((spoils::LAY_INSET - 1e-4..=TILE_UNITS - spoils::LAY_INSET + 1e-4).contains(&fy), "{fy}");
}

#[test]
fn a_drop_on_floor_by_a_wall_is_eased_off_its_face() {
    let run = bare();
    let (x, y) = run.lay_spot(13.0, 2.05);
    assert_eq!(x, 13.0);
    assert!((y - (TILE_UNITS + spoils::LAY_INSET)).abs() < 1e-4, "{y}");
}

#[test]
fn an_island_no_knight_can_walk_to_gives_its_drop_to_the_nearest_shore_they_can() {
    let mut run = bare();
    let at = run.at;
    for x in 13..18 {
        for y in 5..10 {
            let tile = if (x, y) == (15, 7) { Tile::Floor } else { Tile::Hazard };
            run.dungeon.rooms[at].set_for_test(x, y, tile);
        }
    }
    let island = (15.0 * TILE_UNITS + 1.0, 7.0 * TILE_UNITS + 1.0);
    let landed = run.lay_spot(island.0, island.1);
    let (col, row) = ((landed.0 / TILE_UNITS).floor() as i32, (landed.1 / TILE_UNITS).floor() as i32);
    assert!(!(13..18).contains(&col) || !(5..10).contains(&row), "off the island: {landed:?}");
    assert!(tile_of(&run, landed).ground());
    let mut empty = run.clone();
    for hero in empty.players.values_mut() {
        hero.absent = true;
    }
    assert_eq!(empty.lay_spot(island.0, island.1), island);
}

#[test]
fn what_a_monster_drops_in_a_wall_is_dropped_where_the_knight_takes_it_up() {
    let mut run = bare();
    run.drop_item("potion".into(), 10.0, 0.5, None);
    let item = run.room().items.last().cloned().expect("it fell");
    assert!(tile_of(&run, (item.x, item.y)).ground(), "{:?}", (item.x, item.y));
    let hero = run.players.get_mut(&1).unwrap();
    (hero.x, hero.y) = (item.x, item.y.max(TILE_UNITS + HERO_RADIUS + 0.05));
    run.gather();
    assert!(run.players[&1].hand.iter().any(|c| c == "potion"), "taken up");
}

#[test]
fn a_chest_against_the_wall_spills_its_cards_onto_the_floor() {
    let mut run = bare();
    let at = run.at;
    let y = run.room().height() - 2.6;
    run.dungeon.rooms[at].chest = Some(layout::Chest { x: 12.0, y, open: false });
    let hero = run.players.get_mut(&1).unwrap();
    (hero.x, hero.y) = (12.0, y - 1.7);
    run.gather();
    let room = run.room();
    assert!(room.chest.is_some_and(|c| c.open));
    assert!(!room.items.is_empty(), "the chest gave something up");
    for item in &room.items {
        assert!(tile_of(&run, (item.x, item.y)).ground(), "{} at {:?}", item.card, (item.x, item.y));
    }
}
