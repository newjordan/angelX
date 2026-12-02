//! The living land: glades at rest, harmed and healing, a harm spreading.

use super::*;

#[test]
fn an_untouched_land_rests_and_a_harm_spreads_and_heals_slowly() {
    let mut land = Land::default();
    assert_eq!(land.at(50, 50), REST, "untouched: at rest");
    land.harm(50, 50, 600);
    let (g, n) = (land.at(50, 50), land.at(50 + GLADE, 50));
    assert!(g < REST - 500 && n < REST && n > g, "{g} {n}");
    let open = |_: i32, _: i32| REST;
    let far = (50 + 2 * GLADE, 50);
    land.work(&open);
    land.work(&open);
    assert!(land.at(far.0, far.1) < REST, "the nature round it dies a little");
    for _ in 0..400 {
        land.work(&open);
    }
    assert!(land.at(50, 50) > REST - 40, "healed in time: {}", land.at(50, 50));
    assert!(land.valid());
}

#[test]
fn a_glade_whose_ceiling_falls_withers_faster_than_it_heals() {
    let mut land = Land::default();
    let low = |_: i32, _: i32| 200u16;
    let mut steps_down = 0;
    while land.at(0, 0) > 260 && steps_down < 1000 {
        land.work(&low);
        steps_down += 1;
    }
    let open = |_: i32, _: i32| REST;
    let mut steps_up = 0;
    while land.at(0, 0) < REST - 60 && steps_up < 4000 {
        land.work(&open);
        steps_up += 1;
    }
    assert!(steps_down < steps_up, "withers in {steps_down}, heals in {steps_up}");
}

#[test]
fn the_land_is_saved_and_read_back() {
    let mut run = Run::at_home(7, 1, None, Default::default(), Default::default());
    run.kingdom.land.harm(30, 30, 300);
    let back: Run = serde_json::from_str(&serde_json::to_string(&run).unwrap()).unwrap();
    assert_eq!(back.kingdom.land, run.kingdom.land);
    assert!(crate::rules::runtime_state::capture(&run).is_ok());
}

fn hillside() -> Run {
    let mut run = Run::at_home(7, 1, None, Default::default(), Default::default());
    run.home.industry.found_hillside(crate::kingdom::catalog(), run.seed);
    run.walk_kingdom(None);
    run
}

fn work(run: &mut Run, times: u32) {
    for _ in 0..times {
        let ceilings = run.ceilings();
        run.kingdom.land.work(&|gx, gy| ceilings[(gy * COLS + gx) as usize]);
    }
}

#[test]
fn on_the_hillside_land_left_alone_comes_to_flower_and_a_felled_wood_and_a_road_wither_theirs() {
    if !crate::world::plan::tabula() {
        return;
    }
    let mut run = hillside();
    assert!(run.hill_world(), "on the hillside");
    let keep = crate::kingdom::hillside::KEEP_CENTRE;
    let open = (i32::from(keep.0) + 50, i32::from(keep.1) + 40);
    work(&mut run, 200);
    assert!(run.kingdom.land.at(open.0, open.1) > THRIVING, "thriving: {}", run.kingdom.land.at(open.0, open.1));
    let camp = crate::kingdom::hillside::HILL_CAMP;
    let at_camp = run.ceilings()[glade_of(i32::from(camp.0), i32::from(camp.1)).unwrap()];
    assert!(at_camp > FADING, "the camp's own glade is not counted as built over: {at_camp}");
    let w = crate::kingdom::hillside::WOODS[0];
    let mid = ((i32::from(w.0) + i32::from(w.2)) / 2, (i32::from(w.1) + i32::from(w.3)) / 2);
    run.home.industry.nature.insert("wood-0".into(), 1);
    work(&mut run, 200);
    assert!(run.kingdom.land.at(mid.0, mid.1) < FADING, "the felled wood's land fails: {}", run.kingdom.land.at(mid.0, mid.1));
    for y in open.1 - 7..open.1 + 7 {
        for x in open.0 - 7..open.0 + 7 {
            run.home.industry.roads.insert((x as i16, y as i16));
        }
    }
    let before = run.kingdom.land.at(open.0, open.1);
    work(&mut run, 120);
    assert!(run.kingdom.land.at(open.0, open.1) + 150 < before, "the road takes land: {before} to {}", run.kingdom.land.at(open.0, open.1));
    assert!(run.kingdom.land.valid());
}

fn stand(run: &mut Run, (x, y): (i32, i32)) {
    let h = run.players.get_mut(&1).unwrap();
    (h.x, h.y) = ((x as f32 + 0.5) * TILE_UNITS, (y as f32 + 0.5) * TILE_UNITS);
}

fn passes(run: &mut Run, n: u32, input: Input) {
    for _ in 0..n * EVERY as u32 {
        run.step(&BTreeMap::from([(1u32, input.clone())]));
    }
}

#[test]
fn standing_quietly_earns_the_animals_trust_a_drawn_blade_costs_it_and_a_trusting_land_leaves_gifts() {
    if !crate::world::plan::tabula() {
        return;
    }
    let mut run = hillside();
    assert!(run.hill_world());
    let keep = crate::kingdom::hillside::KEEP_CENTRE;
    let spot = (i32::from(keep.0) + 40, i32::from(keep.1) + 36);
    stand(&mut run, spot);
    let before = run.kingdom.land.trust_at(spot.0, spot.1);
    passes(&mut run, 12, Input::default());
    let calm = run.kingdom.land.trust_at(spot.0, spot.1);
    assert!(calm > before + 20, "trust grows while a knight stands still: {before} to {calm}");
    passes(&mut run, 2, Input { swing: true, ..Default::default() });
    assert!(run.kingdom.land.trust_at(spot.0, spot.1) < calm, "a blade drawn among them costs it");
    let g = glade_of(spot.0, spot.1).unwrap();
    run.kingdom.land.trust[g] = 100;
    let mut left = None;
    for _ in 0..80 {
        passes(&mut run, 1, Input::default());
        if let Some(gift) = run.kingdom.land.gifts.iter().find(|x| usize::from(x.glade) == g).copied() {
            left = Some(gift);
            break;
        }
    }
    let gift = left.expect("a gift left in a trusting, living glade");
    stand(&mut run, gift.at());
    let had = run.home.industry.amount(gift.kind.good());
    run.step(&BTreeMap::from([(1u32, Input { interact: true, ..Default::default() })]));
    assert!(run.kingdom.land.gifts.iter().all(|x| *x != gift), "taken");
    assert_eq!(run.home.industry.amount(gift.kind.good()), had + 1, "for the camp");
    let back: Run = serde_json::from_str(&serde_json::to_string(&run).unwrap()).unwrap();
    assert_eq!(back.kingdom.land.trust, run.kingdom.land.trust);
    assert!(crate::rules::runtime_state::capture(&run).is_ok());
    assert!(run.kingdom.land.valid());
}

#[test]
fn trust_fades_back_without_visitors_and_a_gift_waits_when_the_camp_is_full() {
    if !crate::world::plan::tabula() {
        return;
    }
    let mut run = hillside();
    let keep = crate::kingdom::hillside::KEEP_CENTRE;
    let far = (i32::from(keep.0) + 50, i32::from(keep.1) + 40);
    let g = glade_of(far.0, far.1).unwrap();
    run.kingdom.land.harm(0, 0, 0);
    run.kingdom.land.sway(far.0, far.1, 0);
    run.kingdom.land.trust[g] = 90;
    stand(&mut run, (i32::from(keep.0) - 40, i32::from(keep.1) + 30));
    passes(&mut run, 20, Input::default());
    let t = run.kingdom.land.trust[g];
    assert!(t < 90 && t > TRUST_START, "fading back: {t}");
    let gift = Gift { glade: g as u8, kind: GiftKind::Feather, left: run.tick };
    run.kingdom.land.gifts.push(gift);
    let room = run.home.industry.report(crate::kingdom::catalog()).capacity;
    run.home.industry.stock.insert("feather".into(), room);
    stand(&mut run, gift.at());
    run.step(&BTreeMap::from([(1u32, Input::default())]));
    run.step(&BTreeMap::from([(1u32, Input { interact: true, ..Default::default() })]));
    assert!(run.kingdom.land.gifts.contains(&gift), "not lost: it waits");
    assert!(run.found_line().is_some_and(|l| l.contains("NO ROOM")), "{:?}", run.found_line());
}

#[test]
fn a_crowd_earns_a_glade_one_knights_trust_an_away_knight_none_and_a_gift_built_over_is_gone() {
    if !crate::world::plan::tabula() {
        return;
    }
    let keep = crate::kingdom::hillside::KEEP_CENTRE;
    let spot = (i32::from(keep.0) + 40, i32::from(keep.1) + 36);
    let earned = |knights: u32| {
        let mut run = hillside();
        for k in 2..=knights {
            run.join_seat(k, "Friend");
        }
        for k in 1..=knights {
            let h = run.players.get_mut(&k).unwrap();
            (h.x, h.y) = ((spot.0 as f32 + 0.5) * TILE_UNITS, (spot.1 as f32 + 0.5) * TILE_UNITS);
        }
        let before = run.kingdom.land.trust_at(spot.0, spot.1);
        passes(&mut run, 5, Input::default());
        i32::from(run.kingdom.land.trust_at(spot.0, spot.1)) - i32::from(before)
    };
    let one = earned(1);
    assert!(one > 0, "one still knight earns: {one}");
    assert_eq!(earned(4), one, "four standing together earn what one does, no faster farm");
    let mut run = hillside();
    stand(&mut run, spot);
    run.set_away(1, true);
    let before = run.kingdom.land.trust_at(spot.0, spot.1);
    passes(&mut run, 5, Input::default());
    assert!(run.kingdom.land.trust_at(spot.0, spot.1) <= before, "an away knight is nobody standing there");
    let g = glade_of(spot.0, spot.1).unwrap();
    let gift = Gift { glade: g as u8, kind: GiftKind::Antler, left: run.tick };
    let (gx, gy) = gift.at();
    run.kingdom.land.gifts.push(gift);
    passes(&mut run, 1, Input::default());
    assert!(run.kingdom.land.gifts.contains(&gift), "on open ground it lies");
    run.home.industry.roads.insert((gx as i16, gy as i16));
    passes(&mut run, 1, Input::default());
    assert!(!run.kingdom.land.gifts.contains(&gift), "built over: not left lying under the road");
}

#[test]
fn an_area_tips_with_too_many_deer_grazes_its_land_thin_and_says_so() {
    if !crate::world::plan::tabula() {
        return;
    }
    let mut run = hillside();
    let keep = crate::kingdom::hillside::KEEP_CENTRE;
    let spot = (i32::from(keep.0) + 40, i32::from(keep.1) + 36);
    let area = area_of(spot.0, spot.1);
    work(&mut run, 120);
    let before = run.kingdom.land.at(spot.0, spot.1);
    run.kingdom.land.harm(0, 0, 0);
    let _ = run.kingdom.land.too_many(area);
    run.kingdom.land.herds = vec![[100, 100]; AREAS];
    run.kingdom.land.herds[area][Species::Deer as usize] = 175;
    assert_eq!(run.kingdom.land.too_many(area), Some(Species::Deer));
    work(&mut run, 120);
    assert!(run.kingdom.land.at(spot.0, spot.1) + 100 < before, "grazed thin: {before} to {}", run.kingdom.land.at(spot.0, spot.1));
    stand(&mut run, spot);
    passes(&mut run, 1, Input::default());
    assert!(run.found_line().is_some_and(|l| l.contains("DEER ARE TOO MANY")), "{:?}", run.found_line());
    let mut herds = run.kingdom.land.herds[area][Species::Deer as usize];
    for _ in 0..30 {
        run.tick += EVERY * HERD_EVERY;
        run.tend_herds_for_test();
        herds = run.kingdom.land.herds[area][Species::Deer as usize];
    }
    assert!(herds < 175, "settling: {herds}");
    assert!(run.kingdom.land.valid());
}

#[test]
fn where_deer_are_too_many_a_few_are_quarry_a_cull_thins_them_and_feeds_the_camp_and_in_balance_none_are() {
    if !crate::world::plan::tabula() {
        return;
    }
    let mut run = hillside();
    let keep = crate::kingdom::hillside::KEEP_CENTRE;
    let spot = (i32::from(keep.0) + 40, i32::from(keep.1) + 36);
    let area = area_of(spot.0, spot.1);
    stand(&mut run, spot);
    passes(&mut run, 2, Input::default());
    assert!(run.kingdom.land.quarry.is_empty(), "none in balance");
    run.kingdom.land.herds = vec![[100, 100]; AREAS];
    run.kingdom.land.herds[area][Species::Deer as usize] = 170;
    for _ in 0..(6 * HZ) {
        run.step(&BTreeMap::from([(1u32, Input::default())]));
    }
    assert!(!run.kingdom.land.quarry.is_empty(), "quarry where they are too many");
    assert!(run.kingdom.land.quarry.iter().all(|q| q.species == Species::Deer && usize::from(q.area) == area && q.area as usize == area));
    let h = run.players[&1].clone();
    let id = run.kingdom.land.quarry[0].id;
    run.kingdom.land.quarry[0].x = h.x + h.aim_x.signum().max(0.5) * 0.8 * TILE_UNITS;
    run.kingdom.land.quarry[0].y = h.y;
    if let Some(k) = run.players.get_mut(&1) {
        (k.aim_x, k.aim_y) = (1.0, 0.0);
    }
    let meat = run.home.industry.amount("meat");
    for _ in 0..40 {
        run.step(&BTreeMap::from([(1u32, Input { swing: true, ..Default::default() })]));
        if run.kingdom.land.quarry.iter().all(|q| q.id != id) {
            break;
        }
    }
    assert!(run.kingdom.land.quarry.iter().all(|q| q.id != id), "taken");
    assert!(run.kingdom.land.herd(area, Species::Deer) < 170, "the herd thinned");
    assert!(run.home.industry.amount("meat") >= meat, "meat for the camp (as room allows)");
    assert!(run.found_line().is_some_and(|l| l.contains("CULL") || l.contains("BALANCE")), "{:?}", run.found_line());
    let back: Run = serde_json::from_str(&serde_json::to_string(&run).unwrap()).unwrap();
    assert_eq!(back.kingdom.land.quarry, run.kingdom.land.quarry);
    run.kingdom.land.herds[area][Species::Deer as usize] = 100;
    run.step(&BTreeMap::from([(1u32, Input::default())]));
    assert!(run.kingdom.land.quarry.iter().all(|q| q.leaving), "in balance, they leave");
    for _ in 0..(30 * HZ) {
        run.step(&BTreeMap::from([(1u32, Input::default())]));
        if run.kingdom.land.quarry.is_empty() {
            break;
        }
    }
    assert!(run.kingdom.land.quarry.is_empty(), "gone out of sight");
    assert!(run.kingdom.land.valid());
}

#[test]
fn every_wood_holds_land_of_its_own_so_its_herds_graze_and_heal_it() {
    if !crate::world::plan::tabula() {
        return;
    }
    for w in 0..4 {
        let glades = (0..ROWS).flat_map(|gy| (0..COLS).map(move |gx| (gx, gy))).filter(|&(gx, gy)| glade_area(gx, gy) == w).count();
        assert!(glades > 0, "wood {w} holds a glade");
        let r = crate::kingdom::hillside::WOODS[w];
        assert_eq!(area_of(i32::from(r.0) - 1, i32::from(r.1)), w);
    }
}

#[test]
fn winter_rests_a_glade_nobody_cuts_so_it_heals_twice_as_fast() {
    let n = (COLS * ROWS) as usize;
    let mut rested = Land { vitality: vec![300; n], ..Default::default() };
    let mut worked = rested.clone();
    rested.work_with(&|_, _| 900, &|_, _| true);
    worked.work_with(&|_, _| 900, &|_, _| false);
    let (r, w) = (rested.at(40, 40), worked.at(40, 40));
    assert!(r > w && w > 300, "rested {r} heals faster than worked {w}");
    if !crate::world::plan::tabula() {
        return;
    }
    let mut run = hillside();
    use crate::world::weather::{SEASON, season_at, Season};
    run.tick = SEASON;
    assert!(run.rested_glades().iter().all(|r| !r), "no rest out of winter");
    run.tick = 3 * SEASON + 600;
    assert_eq!(season_at(run.tick), Season::Winter);
    let at = (40i16, 40i16);
    run.kingdom.woods.stumps.push(crate::rules::timber::Stump { at, wood: crate::world::materials::Wood::Oak, fell: run.tick - 60, dir: 1 });
    let rest = run.rested_glades();
    assert!(!rest[glade_of(40, 40).unwrap()], "a glade felled in a minute ago does not rest");
    assert!(rest.iter().filter(|r| **r).count() > rest.len() / 2, "the rest of the land rests");
}

#[test]
fn the_first_snow_of_each_winter_is_told_once() {
    use crate::world::weather::{season_at, spell, Season, Weather, EASE, SPELL, YEAR};
    if !crate::world::plan::tabula() {
        return;
    }
    let mut run = hillside();
    let seed = run.seed;
    for year in 0..3u64 {
        let mut told = 0;
        let mut snowed = false;
        for k in (year * YEAR / SPELL)..((year + 1) * YEAR / SPELL) {
            snowed |= spell(k, seed) == Weather::Snow && season_at(k * SPELL + SPELL / 2) == Season::Winter;
            run.notices.clear();
            run.tick = k * SPELL + EASE / 2;
            run.first_snow();
            told += run.notices.iter().filter(|n| n.contains("FIRST SNOW")).count();
        }
        assert_eq!(told, usize::from(snowed), "year {year}: told once if it snowed at all");
    }
}

#[test]
fn a_gift_is_never_left_where_no_knight_can_walk_to_it() {
    if !crate::world::plan::tabula() {
        return;
    }
    let mut run = hillside();
    let keep = crate::kingdom::hillside::KEEP_CENTRE;
    let spot = (i32::from(keep.0) + 40, i32::from(keep.1) + 36);
    stand(&mut run, spot);
    passes(&mut run, 1, Input::default());
    let at = run.at;
    let ring: Vec<((usize, usize), Tile)> = (-1..=1)
        .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
        .filter(|&d| d != (0, 0))
        .map(|(dx, dy)| ((spot.0 + dx) as usize, (spot.1 + dy) as usize))
        .map(|(x, y)| ((x, y), run.room().tile(x as i32, y as i32)))
        .collect();
    for &((x, y), _) in &ring {
        run.dungeon.rooms[at].set_for_test(x, y, Tile::Block);
    }
    run.kingdom.land.gifts.clear();
    for _ in 0..30 {
        run.kingdom.land.trust.iter_mut().for_each(|t| *t = 100);
        passes(&mut run, 1, Input::default());
    }
    assert!(run.kingdom.land.gifts.is_empty(), "walled in, no gift out where they cannot walk: {:?}", run.kingdom.land.gifts);
    for &((x, y), tile) in &ring {
        run.dungeon.rooms[at].set_for_test(x, y, tile);
    }
    for _ in 0..30 {
        run.kingdom.land.trust.iter_mut().for_each(|t| *t = 100);
        passes(&mut run, 1, Input::default());
        if !run.kingdom.land.gifts.is_empty() {
            break;
        }
    }
    assert!(!run.kingdom.land.gifts.is_empty(), "free to walk, the land leaves gifts again");
    let reach = crate::rules::spoils::walkable_from(run.room(), &[(run.players[&1].x, run.players[&1].y)]);
    for g in &run.kingdom.land.gifts {
        let (x, y) = g.at();
        assert!(reach[(y as usize) * run.room().cols + x as usize], "{g:?} where a knight can walk");
    }
}
