//! New caves: the needle, staking a mouth, opening one cave and putting the
//! other away, and every cave's mines working on.

use super::sites::{self, STAKE_HOLD};
use super::*;
use crate::rules::{Input, Run, TILE_UNITS};
use std::collections::BTreeMap;

fn realm() -> Run {
    let mut host = Run::new(9, 1, Some("Ash"));
    host.enter_cave(false);
    let c = crate::kingdom::catalog();
    host.home.industry.found_hillside(c, host.seed);
    host.home.industry.researched = c.all_techs().map(|(k, _)| k.clone()).collect();
    for name in c.resources.keys() {
        host.home.industry.stock.insert(name.clone(), 400);
    }
    for id in [1, 2] {
        host.caves.seats.remove(&id);
    }
    host
}

fn over_lode(host: &Run) -> (i16, i16) {
    let l = strata::lodes(host.world_seed()).into_iter().find(|l| (l.tile.0 - HOME_TILE.0).abs().max((l.tile.1 - HOME_TILE.1).abs()) > 30).unwrap();
    (l.tile.0 as i16, l.tile.1 as i16)
}

#[test]
fn the_needle_points_to_the_nearest_lode_and_says_when_it_is_underfoot() {
    let world = 77;
    let l = strata::lodes(world)[0];
    let r = sites::needle(world, l.tile).unwrap();
    assert_eq!((r.what, r.toward, r.rich), (l.what, None, 3));
    let east = (l.tile.0 + 30, l.tile.1);
    if let Some(r) = sites::needle(world, east).filter(|r| r.what == l.what && r.far == 30) {
        assert_eq!(r.toward, Some(6), "it points west, back to the lode");
        assert!(r.rich <= 2);
    }
    let north = (l.tile.0, l.tile.1 + 30);
    if let Some(r) = sites::needle(world, north).filter(|r| r.far == 30) {
        assert_eq!(r.toward, Some(0));
    }
    assert!(strata::lodes(world).iter().all(|l| l.tile.0 < crate::world::map::MAP_W && l.tile.1 < crate::world::map::MAP_H), "every lode under the realm's map");
}

#[test]
fn a_mouth_is_staked_away_from_the_others_and_paid_for() {
    let mut host = realm();
    assert!(host.stake_refused((HOME_TILE.0 as i16 + 3, HOME_TILE.1 as i16)).is_some(), "not on top of the realm's cave");
    let t = over_lode(&host);
    let timber = host.home.industry.amount("timber");
    host.stake_mouth(t).unwrap();
    assert_eq!(host.home.industry.amount("timber"), timber - 20);
    assert_eq!(host.cave_mouths().len(), 2);
    assert!(host.stake_refused((t.0 + 4, t.1)).is_some(), "too near the new one");
    assert!(host.home.strata.valid());
}

#[test]
fn opening_another_cave_puts_the_first_away_and_the_kit_goes_with_the_party() {
    let mut host = realm();
    host.home.strata.sunk = 4;
    host.home.strata.kit.pick = 2;
    host.home.strata.charges = 5;
    host.home.strata.vault.insert("mithril".into(), 3);
    host.honour("test", "A TEST HONOUR".into(), 1);
    host.home.strata.book.streak = 3;
    let t = over_lode(&host);
    host.stake_mouth(t).unwrap();
    let home_seed = host.caves.seed;
    host.open_cave(Some(t)).unwrap();
    assert_eq!(host.home.strata.mouth, Some(t));
    assert_eq!(host.home.strata.sunk, 0, "a new cave has no shafts yet");
    assert_eq!(host.home.strata.kit.pick, 2, "the kit came along");
    assert_eq!(host.home.strata.charges, 5);
    assert_eq!(host.home.strata.vault.get("mithril"), Some(&3));
    assert!(host.home.strata.codex.has("test"), "the Codex is the realm's");
    assert_eq!(host.home.strata.book.streak, 3, "and so are the kingdom's orders");
    assert_eq!(host.caves.seed, sites::seed_at(t, host.world_seed()));
    assert_ne!(host.caves.seed, home_seed);
    assert_eq!(host.caves.site().tile, (i32::from(t.0), i32::from(t.1)));
    assert!(host.home.strata.valid());
    host.enter_one(1, false);
    host.move_to_layer(1, 1);
    let st = host.caves.field_of(1).stratum().unwrap();
    assert_eq!(st.province, host.caves.site().province());
    assert!(host.open_cave(None).is_err());
    host.move_to_layer(1, 0);
    host.caves.seats.remove(&1);
    host.open_cave(None).unwrap();
    assert_eq!(host.home.strata.mouth, None);
    assert_eq!(host.home.strata.sunk, 4, "the realm's cave as it was left");
    assert_eq!(host.caves.seed, home_seed);
    assert_eq!(host.home.strata.kit.pick, 2);
    assert!(host.home.strata.valid());
}

#[test]
fn a_cave_the_party_is_not_in_works_on_and_its_rare_ore_is_the_partys() {
    let mut host = realm();
    let t = over_lode(&host);
    host.stake_mouth(t).unwrap();
    let kept = &mut host.home.strata.elsewhere[0].strata;
    kept.sunk = 2;
    kept.lifts.insert(1, 4);
    kept.lifts.insert(2, 4);
    kept.heads.push(delving::Head {
        layer: 2, body: 0, face: (5, 5), front: (5, 6), good: "mithril".into(), richness: 3, pile: 0, left: 400, who: 1, built: 0,
        carts: 4, track: vec![(5, 6), (5, 7)], credit: 0, held: String::new(), water: 0, assay: 0,
    });
    kept.heads.push(delving::Head { good: "iron-ore".into(), body: 1, ..kept.heads[0].clone() });
    for _ in 0..10 {
        host.cut_heads();
    }
    assert!(host.home.strata.vault.get("mithril").copied().unwrap_or(0) > 0, "mithril raised far off reached the vault");
    assert!(host.home.strata.elsewhere[0].strata.vault.is_empty());
    assert!(host.home.strata.elsewhere[0].strata.heap.get("iron-ore").copied().unwrap_or(0) > 0);
    host.feed_works();
    let claim = pithead::claim_for(Some(t));
    assert!(host.home.industry.claims.contains_key(&claim), "{:?}", host.notices);
    assert!(host.home.industry.buildings.values().any(|b| b.claim.as_deref() == Some(claim.as_str())));
    assert!(host.home.industry.bank(&claim).is_some_and(|b| b.get("iron-ore").copied().unwrap_or(0) > 0));
    assert!(host.home.strata.valid());
    assert!(host.home.industry.valid(crate::kingdom::catalog()));
}

#[test]
fn standing_on_a_staked_mouth_opens_its_cave_and_goes_down_and_holding_e_stakes_one() {
    let mut host = realm();
    let t = over_lode(&host);
    let put = |host: &mut Run, at: (i16, i16)| {
        let h = host.players.get_mut(&1).unwrap();
        h.x = (f32::from(at.0) + 0.5) * TILE_UNITS;
        h.y = (f32::from(at.1) + 0.5) * TILE_UNITS;
        h.stone = false;
    };
    put(&mut host, t);
    let e = BTreeMap::from([(1, Input { interact: true, ..Input::default() })]);
    for _ in 0..STAKE_HOLD {
        host.tick_prospect(&e, |_, _| false);
    }
    assert_eq!(host.cave_mouths().len(), 2, "{:?}", host.notices);
    assert!(host.notices.iter().any(|l| l.contains("STAKED")));
    let still = BTreeMap::from([(1, Input::default())]);
    for _ in 0..crate::rules::home::DESCEND_HOLD {
        host.tick_prospect(&still, |_, _| false);
    }
    assert!(host.caves.inside(1), "{:?}", host.notices);
    assert_eq!(host.home.strata.mouth, Some(t));
}

#[test]
#[ignore = "writes stills: ANGEL_DESCENT_STILLS=<dir>"]
fn write_needle_stills() {
    use crate::render::overworld::cave_sites;
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let (w, h) = (crate::render::overworld::arena::NATIVE_W, crate::render::overworld::arena::NATIVE_H);
    let mut host = Run::new(9, 1, Some("Ash"));
    host.home.strata.deepest = 1;
    let lode = strata::lodes(host.world_seed())[0];
    let shots = [("needle-far.png", (lode.tile.0 + strata::LODE_REACH + 6, lode.tile.1 + 3)), ("needle-over.png", lode.tile)];
    for (name, tile) in shots {
        let hero = host.players.get_mut(&1).unwrap();
        hero.x = tile.0 as f32 * TILE_UNITS + TILE_UNITS / 2.0;
        hero.y = tile.1 as f32 * TILE_UNITS + TILE_UNITS / 2.0;
        host.home.strata.elsewhere = vec![super::delving::Kept { mouth: Some(((tile.0 - 6) as i16, (tile.1 + 2) as i16)), seed: 5, strata: Default::default() }];
        let origin = (tile.0 * 16 + 8 - w / 2, tile.1 * 16 - h / 2);
        let mut im = crate::ink::Img::new(w, h);
        im.rect(0, 0, w, h, 'g');
        cave_sites::paint(&mut im, &host, origin, Some(1));
        im.rect(w / 2 - 2, h / 2 - 6, 5, 8, 'T');
        image::RgbImage::from_raw(w as u32, h as u32, im.rgb_bytes()).unwrap().save(dir.join(name)).unwrap();
    }
}

#[test]
fn every_staked_cave_has_a_name_and_a_look_of_its_own_and_never_the_frost() {
    let world = 7;
    let mut names = std::collections::BTreeSet::new();
    let mut looks = std::collections::BTreeSet::new();
    for x in 0..40i16 {
        let seed = sites::seed_at((x * 17, 30 + x), world);
        let look = sites::cave_look(seed);
        assert!(look < 3, "the frost look is how ice is drawn: {look}");
        let name = sites::cave_name(seed);
        assert_eq!(name, sites::cave_name(seed), "the same cave, the same name");
        assert!(name.ends_with(" CAVE"));
        names.insert(name);
        looks.insert(look);
    }
    assert_eq!(looks.len(), 3, "every look turns up");
    assert!(names.len() >= 10, "caves near each other are not all alike: {names:?}");
}

fn on_tile(host: &mut Run, id: u32, at: (i16, i16)) {
    let h = host.players.get_mut(&id).unwrap();
    h.x = (f32::from(at.0) + 0.5) * TILE_UNITS;
    h.y = (f32::from(at.1) + 0.5) * TILE_UNITS;
    h.stone = false;
}

fn toward(tile: (i16, i16), step: (i16, i16)) -> (i16, i16) {
    (tile.0 + step.0, tile.1 + step.1)
}

#[test]
fn a_world_line_is_laid_from_a_mouth_tile_by_tile_and_taken_up_again() {
    let mut host = realm();
    host.home.world_track = 12;
    let home_mouth = sites::home_mouth_tile();
    // start: hold E on open ground beside the home mouth (the mouth's own
    // hold goes down, so a line starts one tile off it)
    let start = (home_mouth.0 + 2, home_mouth.1);
    on_tile(&mut host, 1, start);
    let hold = BTreeMap::from([(1, Input { interact: true, ..Input::default() })]);
    for _ in 0..super::worldrails::START_HOLD {
        host.tick_prospect(&hold, |_, _| false);
    }
    assert!(host.home.world_laying.contains_key(&1), "{:?}", host.notices);
    // walk two tiles east, E held each step
    let mut at = start;
    for step in [(1, 0), (1, 0)] {
        at = (at.0 + step.0, at.1 + step.1);
        on_tile(&mut host, 1, at);
        for _ in 0..4 {
            host.tick_prospect(&hold, |_, _| false);
        }
    }
    assert_eq!(host.home.worldlines.len(), 1, "{:?}", host.notices);
    assert!(host.home.worldlines[0].cells.contains(&start), "the line keeps its start");
    assert!(host.home.worldlines[0].cells.contains(&at), "the walk laid every tile");
    // let go: the line stands
    for _ in 0..3 {
        host.tick_prospect(&BTreeMap::from([(1, Input::default())]), |_, _| false);
    }
    assert!(host.home.worldlines[0].cells.len() >= 3, "{:?}", host.notices);
    assert!(host.home.world_honours.contains("worldline"), "the first line between places is an honour");
    // tear it up: hold E on its rails
    on_tile(&mut host, 1, at);
    for _ in 0..8 {
        host.tick_prospect(&hold, |_, _| false);
    }
    assert!(host.home.worldlines.is_empty(), "{:?}", host.notices);
    assert_eq!(host.home.world_track, 12, "the cells taken up return to the shoulder");
}

#[test]
fn a_world_line_carrying_the_caves_heap_banks_at_the_home_mouth() {
    let mut host = realm();
    host.home.world_track = 12;
    host.home.strata.heap.insert("bog-iron".into(), 20);
    // the claim the pithead banks through must exist: raise the works
    let c = crate::kingdom::catalog();
    let claim = super::pithead::claim_for(host.home.strata.mouth);
    host.home.industry.claims.insert(claim.clone(), crate::kingdom::Claim { resource: "bog-iron".into(), name: "the strata".into(), source: "the strata".into(), secured: true, rate: 1, yields: Default::default(), surface: false });
    let home_mouth = sites::home_mouth_tile();
    // lay east from the home mouth, ending 3 tiles out, then run a cart home
    let cells: Vec<(i16, i16)> = (0..4).map(|i| (home_mouth.0 + i, home_mouth.1)).collect();
    host.home.worldlines.push(super::worldrails::WorldLine { cells: cells.clone(), far: true, ride: None, load: None });
    // board beside the far cart (at cells[3], cart sits there when far)
    on_tile(&mut host, 1, cells[3]);
    let space = BTreeMap::from([(1, Input { dash: true, ..Input::default() })]);
    host.tick_prospect(&space, |_, _| false);
    assert!(host.home.worldlines[0].ride.is_some(), "{:?}", host.notices);
    assert_eq!(host.home.worldlines[0].load.clone(), Some(("bog-iron".to_string(), 8)), "the cart heaps from the cave's own heap (a cart-load, 8)");
    for _ in 0..400 {
        host.run_worldlines();
        if host.home.worldlines[0].ride.is_none() {
            break;
        }
    }
    assert!(host.home.worldlines[0].ride.is_none(), "the run finishes");
    assert_eq!(host.home.strata.heap.get("bog-iron").copied().unwrap_or(0), 12, "the heap was drawn by a cart-load");
    let banked = host.home.industry.bank(&claim).map(|s| s.values().sum::<u32>()).unwrap_or(0);
    assert!(banked > 0, "the load banks through the pithead claim: {:?}", host.notices);
    assert!(host.notices.iter().any(|l| l.contains("BANKED AT THE PITHEAD")), "{:?}", host.notices);
}

#[test]
fn a_world_line_ending_at_a_staked_mouth_carries_its_rider_down() {
    let mut host = realm();
    host.home.world_track = 12;
    let far = over_lode(&host);
    host.stake_mouth(far).unwrap();
    let home_mouth = sites::home_mouth_tile();
    // a straight run of cells from the home mouth to the staked mouth
    let mut cells: Vec<(i16, i16)> = Vec::new();
    let dx = (far.0 - home_mouth.0).signum();
    let dy = (far.1 - home_mouth.1).signum();
    let mut at = home_mouth;
    while at != far {
        if at.0 != far.0 {
            at = (at.0 + dx, at.1);
        } else {
            at = (at.0, at.1 + dy);
        }
        cells.push(at);
    }
    // start at the home mouth (the cave's own door), then walk out
    let mut line = vec![home_mouth];
    line.extend(cells);
    host.home.worldlines.push(super::worldrails::WorldLine { cells: line, far: false, ride: None, load: None });
    let near_start = host.home.worldlines[0].cells[1];
    on_tile(&mut host, 1, near_start);
    let space = BTreeMap::from([(1, Input { dash: true, ..Input::default() })]);
    host.tick_prospect(&space, |_, _| false);
    assert!(host.home.worldlines[0].ride.is_some(), "{:?}", host.notices);
    for _ in 0..4000 {
        host.run_worldlines();
        if host.caves.inside(1) {
            break;
        }
    }
    assert!(host.caves.inside(1), "the cart carries its rider down into the staked cave: {:?}", host.notices);
    assert_eq!(host.home.strata.mouth, Some(far));
}

#[test]
fn world_lines_paint_on_the_map_between_their_end_cells() {
    use crate::render::overworld::cave_sites;
    let mut host = realm();
    let home_mouth = sites::home_mouth_tile();
    let cells: Vec<(i16, i16)> = (0..5).map(|i| (home_mouth.0 + i, home_mouth.1)).collect();
    host.home.worldlines.push(super::worldrails::WorldLine { cells: cells.clone(), far: false, ride: None, load: None });
    let mid = cells[2];
    let origin = (i32::from(mid.0) * 16 + 8 - 200, i32::from(mid.1) * 16 - 150);
    let (w, h) = (400, 300);
    let mut im = crate::ink::Img::new(w, h);
    im.rect(0, 0, w, h, 'g');
    cave_sites::paint(&mut im, &host, origin, Some(1));
    // a rail paints ink into its middle cell; the same cell on a bare map
    // keeps the ground's own colour. The cart paints at the line's start.
    let ink_at = |x: i32, y: i32| im.get(x, y);
    let (mx, my) = (i32::from(mid.0) * 16 - origin.0, i32::from(mid.1) * 16 - origin.1);
    let ground = ink_at(mx + 1, my + 1).expect("ground");
    let mut railed = false;
    for x in mx..mx + 16 {
        for y in my..my + 16 {
            if ink_at(x, y).is_some_and(|c| c != ground) {
                railed = true;
            }
        }
    }
    assert!(railed, "the rail's ink paints inside the middle cell");
    let (cx, cy) = (i32::from(cells[0].0) * 16 - origin.0 + 8, i32::from(cells[0].1) * 16 - origin.1 + 8);
    let mut cart = false;
    for x in cx - 12..cx + 12 {
        for y in cy - 12..cy + 12 {
            if ink_at(x, y).is_some_and(|c| c != ground) {
                cart = true;
            }
        }
    }
    assert!(cart, "the cart paints at the line's start");
    // the same map with no lines paints no rail ink in that cell
    host.home.worldlines.clear();
    let mut bare = crate::ink::Img::new(w, h);
    bare.rect(0, 0, w, h, 'g');
    cave_sites::paint(&mut bare, &host, origin, Some(1));
    let ground_bare = bare.get(mx + 1, my + 1).expect("ground");
    let clean = (mx..mx + 16).all(|x| (my..my + 16).all(|y| bare.get(x, y) == Some(ground_bare)));
    assert!(clean, "an empty book paints nothing");
}

#[test]
fn a_line_says_which_ways_it_runs_through_each_of_its_cells() {
    // Both paintings of a line, on the seat and on the kingdom's map, take
    // a cell's sleepers and stringers from this and nowhere else.
    let line = worldrails::WorldLine { cells: vec![(3, 4), (4, 4), (4, 5)], far: false, ride: None, load: None };
    assert_eq!((line.runs(0), line.runs(1), line.runs(2)), ((true, false), (true, true), (false, true)));
    let down = worldrails::WorldLine { cells: vec![(7, 1), (7, 2)], ..line.clone() };
    assert_eq!((down.runs(0), down.runs(1)), ((false, true), (false, true)));
    let lone = worldrails::WorldLine { cells: vec![(9, 9)], ..line.clone() };
    assert_eq!(lone.runs(0), (true, false), "a cell on its own is a sleeper across");
    let askew = worldrails::WorldLine { cells: vec![(9, 9), (10, 10)], ..line };
    assert_eq!((askew.runs(0), askew.runs(1)), ((true, false), (true, false)), "a cell joined only cornerwise is on its own");
}
