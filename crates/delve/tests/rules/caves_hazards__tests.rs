//! The deep bands' dangers, live, and what answers each: firedamp and the
//! safety lamp, the water table and the pump, the heavy roof and the prop,
//! hot rock and the ember ward, the dark and the sunstone lamp.

use super::hazards::{self, DROWNED, LIGHTS_AT};
use super::*;
use crate::rules::Run;

fn host_below(seed: u64, depth: u16) -> Run {
    let mut host = Run::new(seed, 1, Some("Ash"));
    host.enter_cave(false);
    host.caves.sunk = host.caves.sunk.max(depth);
    host.move_to_layer(1, depth);
    assert_eq!(host.caves.depth_of(1), Some(depth));
    host
}

fn on_layer<T>(host: &mut Run, d: u16, f: impl FnOnce(&mut Run) -> T) -> T {
    let mut field = host.caves.deep.remove(&d).expect("layer");
    std::mem::swap(&mut host.caves, &mut field);
    let out = f(host);
    std::mem::swap(&mut host.caves, &mut field);
    host.caves.deep.insert(d, field);
    out
}

fn stocked(host: &mut Run) {
    let c = crate::kingdom::catalog();
    host.home.industry.found_hillside(c, host.seed);
    for name in c.resources.keys() {
        host.home.industry.stock.insert(name.clone(), 40);
    }
}

fn place(host: &mut Run, d: u16, at: (i32, i32)) {
    let s = host.caves.deep.get_mut(&d).unwrap().seats.get_mut(&1).unwrap();
    s.place(at.0 as i32, at.1 as i32);
    s.cool = 0;
}

fn site() -> strata::Site {
    home_site(Run::new(9, 1, Some("Ash")).caves.seed)
}

#[test]
fn firedamp_layers_hide_pockets_in_the_rock_and_others_none() {
    let site = site();
    let st = strata::stratum(&site, 12);
    let p = hazards::pockets(&st);
    assert!(p.len() >= 4, "{p:?}");
    assert_eq!(p, hazards::pockets(&st), "the same every time");
    for c in &p {
        assert!(st.cave.at(c.0, c.1).is_some_and(|c| c.wall()));
    }
    assert!(hazards::pockets(&strata::stratum(&site, 5)).is_empty(), "the Rootbound has no gas");
}

fn breached() -> (Run, (i32, i32)) {
    let mut host = host_below(9, 12);
    let st = host.caves.field_of(1).stratum().unwrap();
    let p = hazards::pockets(&st)[0];
    on_layer(&mut host, 12, |h| h.after_break(1, p.0, p.1, true));
    let f = &host.caves.deep[&12];
    assert!(!f.gas.is_empty(), "no gas spilled");
    let (cell, n) = f.gas_cells().max_by_key(|(c, n)| (*n, std::cmp::Reverse(*c))).unwrap();
    assert!(n >= LIGHTS_AT);
    (host, cell)
}

#[test]
fn an_open_lamp_lights_firedamp_and_throws_the_knight_back() {
    let (mut host, gas) = breached();
    place(&mut host, 12, gas);
    host.tick = 1;
    host.caves.deep.get_mut(&12).unwrap().seats.get_mut(&1).unwrap().stow("coal", 4);
    on_layer(&mut host, 12, |h| h.tick_hazards());
    assert!(host.seat_notices.iter().any(|(_, l)| l.contains("THE LAMP FLARES")));
    let s0 = host.caves.deep[&12].seats[&1];
    assert_eq!((i32::from(s0.x), i32::from(s0.y)), gas, "not yet");
    for _ in 1..hazards::FLARE_TICKS {
        on_layer(&mut host, 12, |h| h.tick_hazards());
    }
    let seat = host.caves.deep[&12].seats[&1];
    let landing = host.caves.deep[&12].ground().landing();
    assert!(mines::chebyshev((i32::from(seat.x), i32::from(seat.y)), landing) <= 8, "thrown back to the ladder");
    assert_eq!(seat.hauled(), 2, "half the pack spilt");
    assert_eq!(host.caves.deep[&12].gas_at(gas.0, gas.1), 0, "the gas went up");
    assert!(host.seat_notices.iter().any(|(_, l)| l.starts_with("FIREDAMP!")));
    assert!(host.sounds.contains(&"hit_blast"));
}

#[test]
fn the_safety_lamp_burns_blue_and_lights_nothing() {
    let (mut host, gas) = breached();
    host.home.strata.kit.lamp = 1;
    place(&mut host, 12, gas);
    on_layer(&mut host, 12, |h| {
        h.tick_hazards();
        h.tick_hazards();
    });
    let seat = host.caves.deep[&12].seats[&1];
    assert_eq!((i32::from(seat.x), i32::from(seat.y)), gas, "not moved");
    assert!(host.caves.deep[&12].gas_at(gas.0, gas.1) > 0);
    let blue: Vec<_> = host.seat_notices.iter().filter(|(_, l)| l.contains("BURNS BLUE")).collect();
    assert_eq!(blue.len(), 1, "said once");
}

#[test]
fn the_gas_drifts_thinner_and_is_gone_in_the_end() {
    let (mut host, _) = breached();
    let before = host.caves.deep[&12].gas.len();
    let mut most = before;
    for t in 1..=4000u64 {
        host.tick = t;
        on_layer(&mut host, 12, |h| h.tick_hazards());
        let f = &host.caves.deep[&12];
        most = most.max(f.gas.len());
        assert!(f.gas.len() <= hazards::GAS_MOST);
        assert!(f.gas_cells().all(|(c, _)| f.cell(c.0, c.1).is_some_and(|c| c.open())));
        if f.gas.is_empty() {
            assert!(most > before, "it drifted before it thinned away");
            return;
        }
    }
    panic!("the gas never cleared: {} cells", host.caves.deep[&12].gas.len());
}

fn wet_head(host: &mut Run, layer: u16) {
    host.caves.sunk = host.caves.sunk.max(layer);
    host.home.strata.sunk = host.caves.sunk;
    host.home.strata.heads.push(delving::Head {
        layer,
        body: 0,
        face: (10, 10),
        front: (10, 11),
        good: "saltpetre".into(),
        richness: 2,
        pile: 0,
        left: 500,
        who: 1,
        built: 0,
        carts: 0,
        track: Vec::new(),
        credit: 0,
        held: String::new(),
        water: 0,
        assay: 0,
    });
}

#[test]
fn a_head_under_the_water_table_drowns_and_a_pump_saves_it() {
    let mut host = Run::new(9, 1, Some("Ash"));
    stocked(&mut host);
    wet_head(&mut host, 33);
    let mut piles = Vec::new();
    for _ in 0..8 {
        host.cut_heads();
        piles.push(host.home.strata.heads[0].pile);
    }
    let h = &host.home.strata.heads[0];
    assert_eq!(h.water, DROWNED);
    assert!(h.held.contains("FLOODED"), "{}", h.held);
    let stopped = piles[usize::from(DROWNED)..].windows(2).all(|w| w[0] == w[1]);
    assert!(stopped, "a drowned head cuts nothing: {piles:?}");
    assert!(host.home.strata.valid());
    host.home.strata.pumps.insert(33, 1);
    for _ in 0..4 {
        host.cut_heads();
    }
    let h = &host.home.strata.heads[0];
    assert!(h.water < DROWNED);
    assert!(h.pile > *piles.last().unwrap(), "pumped dry, it cuts again");
    assert!(!h.held.contains("FLOODED"));
}

#[test]
fn a_dry_band_never_floods() {
    let mut host = Run::new(9, 1, Some("Ash"));
    wet_head(&mut host, 5);
    for _ in 0..8 {
        host.cut_heads();
    }
    assert_eq!(host.home.strata.heads[0].water, 0);
}

#[test]
fn a_hold_beside_the_landing_builds_the_pump() {
    let mut host = host_below(9, 33);
    stocked(&mut host);
    let st = host.caves.field_of(1).stratum().unwrap();
    let spot = host.caves.deep[&33].step_off(st.arrival);
    place(&mut host, 33, spot);
    on_layer(&mut host, 33, |h| h.build_against(1));
    assert_eq!(host.home.strata.pumps.get(&33), Some(&1), "{:?}", host.seat_notices);
}

fn dig_hall(host: &mut Run, d: u16, at: (i32, i32), r: i32) {
    on_layer(host, d, |h| {
        for dy in -r..=r {
            for dx in -r..=r {
                let (x, y) = (at.0 + dx, at.1 + dy);
                h.caves.edit(x, y, |cave| {
                    if let Some(c) = cave.at_mut(x, y) {
                        c.flags &= !(world::FL_WALL | world::FL_HARD | world::FL_LOOSE);
                        c.fluid = 0;
                        c.amount = 0;
                    }
                });
            }
        }
    });
}

fn deep_rock(st: &strata::Stratum) -> (i32, i32) {
    for y in 8..world::MAP_H - 8 {
        for x in 8..world::MAP_W - 8 {
            if mines::chebyshev((x, y), st.arrival) > 12 && mines::chebyshev((x, y), st.downcast) > 12 {
                let rock = (-2..=2).all(|dy| (-2..=2).all(|dx| st.cave.at(x + dx, y + dy).is_some_and(|c| c.wall() && !c.hard())));
                if rock {
                    return (x, y);
                }
            }
        }
    }
    panic!("no solid rock");
}

#[test]
fn a_wide_hall_under_a_heavy_roof_comes_down_and_a_prop_holds_it() {
    let mut host = host_below(9, 22);
    let st = host.caves.field_of(1).stratum().unwrap();
    let at = deep_rock(&st);
    dig_hall(&mut host, 22, at, 2);
    let open = |h: &Run| (-2..=2).flat_map(|dy| (-2..=2).map(move |dx| (dx, dy))).filter(|(dx, dy)| h.caves.deep[&22].cell(at.0 + dx, at.1 + dy).is_some_and(|c| c.open())).count();
    assert_eq!(open(&host), 25);
    host.home.strata.props.insert(22, vec![(at.0 as i16 + 1, at.1 as i16)]);
    let mut propped = host.clone();
    on_layer(&mut propped, 22, |h| h.after_break(1, at.0, at.1, true));
    assert_eq!(open(&propped), 25, "the prop holds the roof");
    host.home.strata.props.clear();
    on_layer(&mut host, 22, |h| h.after_break(1, at.0, at.1, true));
    let left = open(&host);
    assert!(left < 25 && left >= 19, "{left}");
    assert!(host.seat_notices.iter().any(|(_, l)| l.contains("ROOF COMES DOWN")));
}

#[test]
fn a_narrow_drive_never_brings_the_roof_down() {
    let mut host = host_below(9, 22);
    let st = host.caves.field_of(1).stratum().unwrap();
    let at = deep_rock(&st);
    dig_hall(&mut host, 22, at, 1);
    on_layer(&mut host, 22, |h| h.after_break(1, at.0, at.1, true));
    assert!(!host.seat_notices.iter().any(|(_, l)| l.contains("ROOF COMES DOWN")));
}

#[test]
fn hot_rock_slows_the_pick_and_the_ember_ward_does_not() {
    let mut host = host_below(9, 45);
    let slow = on_layer(&mut host, 45, |h| h.swing_pace(10));
    host.home.strata.kit.ward = 1;
    let warded = on_layer(&mut host, 45, |h| h.swing_pace(10));
    assert_eq!((slow, warded), (15, 10));
    let mut cool = host_below(9, 5);
    assert_eq!(on_layer(&mut cool, 5, |h| h.swing_pace(10)), 10);
}

#[test]
fn the_deep_dark_halves_the_lamp_and_sunstone_sees() {
    let mut host = host_below(9, 65);
    assert_eq!(on_layer(&mut host, 65, |h| h.sight_below()), mines::SIGHT / 2);
    host.home.strata.kit.lamp = 2;
    assert_eq!(on_layer(&mut host, 65, |h| h.sight_below()), mines::SIGHT);
}

#[test]
fn a_knight_going_down_is_told_the_bands_dangers_and_their_answers() {
    let host = host_below(9, 12);
    assert!(host.seat_notices.iter().any(|(_, l)| l == "FIREDAMP: AN OPEN LAMP WILL LIGHT IT"), "{:?}", host.seat_notices);
    let mut safe = Run::new(9, 1, Some("Ash"));
    safe.home.strata.kit.lamp = 1;
    safe.enter_cave(false);
    safe.caves.sunk = 12;
    safe.move_to_layer(1, 12);
    assert!(safe.seat_notices.iter().any(|(_, l)| l == "FIREDAMP: THE SAFETY LAMP KEEPS YOU"));
}

#[test]
#[ignore = "writes stills: ANGEL_DESCENT_STILLS=<dir>"]
fn write_hazard_stills() {
    use crate::render::overworld::arena::{party, seat_frame};
    use std::collections::BTreeMap;
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    std::fs::create_dir_all(&dir).unwrap();
    let save = |name: &str, im: &crate::ink::Img| {
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).expect("a frame").save(dir.join(name)).expect("a still written");
    };
    let screen = |host: &Run| {
        let (w, h) = party::seat_size();
        seat_frame(host, w as i32, h as i32, Some(1))
    };
    let idle = |host: &mut Run, n: u32| {
        for _ in 0..n {
            host.step(&BTreeMap::from([(1, crate::rules::Input::default()), (2, crate::rules::Input::default())]));
        }
    };
    let mut host = Run::new(7, 1, Some("Ash"));
    host.enter_cave(false);
    stocked(&mut host);
    host.home.strata.kit.pick = 1;
    host.home.strata.kit.pack = 1;
    let b = bench_cell(host.caves.seed);
    {
        let s = host.caves.seats.get_mut(&1).unwrap();
        s.place(b.0 as i32, b.1 + 1 as i32);
    }
    idle(&mut host, 4);
    save("h0-bench.png", &screen(&host));
    host.home.industry.stock.insert("steel".into(), 2);
    save("h0-bench-short.png", &screen(&host));
    let (mut host, gas) = breached();
    let near = host.caves.deep[&12].step_off(gas);
    place(&mut host, 12, near);
    idle(&mut host, 30);
    save("h12-firedamp.png", &screen(&host));
    let mut host = host_below(9, 33);
    let st = host.caves.field_of(1).stratum().unwrap();
    let spot = host.caves.deep[&33].step_off(st.arrival);
    let front = (st.arrival.0 + 2, st.arrival.1);
    wet_head(&mut host, 33);
    host.home.strata.heads[0].front = (front.0 as i16, front.1 as i16);
    host.home.strata.heads[0].face = (front.0 as i16, front.1 as i16 - 1);
    host.home.strata.heads[0].water = DROWNED;
    host.home.strata.heads[0].pile = 12;
    place(&mut host, 33, spot);
    idle(&mut host, 4);
    save("h33-drowned.png", &screen(&host));
    host.home.strata.pumps.insert(33, 1);
    host.home.strata.heads[0].water = 1;
    idle(&mut host, 8);
    save("h33-pumped.png", &screen(&host));
    let mut host = host_below(9, 22);
    let st = host.caves.field_of(1).stratum().unwrap();
    let at = deep_rock(&st);
    dig_hall(&mut host, 22, at, 3);
    host.home.strata.props.insert(22, vec![(at.0 as i16 - 2, at.1 as i16), (at.0 as i16 + 2, at.1 as i16)]);
    place(&mut host, 22, (at.0, at.1 + 1));
    idle(&mut host, 4);
    save("h22-props.png", &screen(&host));
    let mut host = host_below(9, 65);
    idle(&mut host, 4);
    save("h65-dark.png", &screen(&host));
    host.home.strata.kit.lamp = 2;
    idle(&mut host, 2);
    save("h65-sunstone.png", &screen(&host));
}

#[test]
fn rock_fallen_from_the_roof_gives_nothing_when_dug_again() {
    let mut host = host_below(9, 22);
    let st = host.caves.field_of(1).stratum().unwrap();
    let at = deep_rock(&st);
    dig_hall(&mut host, 22, at, 2);
    on_layer(&mut host, 22, |h| h.after_break(1, at.0, at.1, true));
    let f = &host.caves.deep[&22];
    let fell = (-2..=2).flat_map(|dy| (-2..=2).map(move |dx| (at.0 + dx, at.1 + dy))).find(|c| f.cell(c.0, c.1).is_some_and(|c| c.wall())).expect("some fell");
    let seat = host.caves.deep[&22].seats[&1];
    let before = seat.hauled();
    let mut seat = seat;
    seat.tool = 6;
    on_layer(&mut host, 22, |h| {
        let mut pack = seat.pack();
        for _ in 0..12 {
            h.dig_below(&mut pack, &mut seat, 1, fell.0, fell.1);
        }
    });
    assert!(host.caves.deep[&22].cell(fell.0, fell.1).is_some_and(|c| !c.wall()), "dug out");
    assert_eq!(seat.hauled(), before, "won once already");
}

#[test]
fn a_flare_walked_out_of_in_time_lights_nothing() {
    let (mut host, gas) = breached();
    place(&mut host, 12, gas);
    host.tick = 1;
    for _ in 0..hazards::FLARE_TICKS / 2 {
        on_layer(&mut host, 12, |h| h.tick_hazards());
    }
    let landing = host.caves.deep[&12].ground().landing();
    let clear = host.caves.deep[&12].step_off(landing);
    place(&mut host, 12, clear);
    for _ in 0..hazards::FLARE_TICKS {
        on_layer(&mut host, 12, |h| h.tick_hazards());
    }
    assert!(!host.seat_notices.iter().any(|(_, l)| l.starts_with("FIREDAMP!")));
}

#[test]
fn a_pump_burns_charcoal_and_one_with_none_stands_cold() {
    let mut host = Run::new(9, 1, Some("Ash"));
    stocked(&mut host);
    host.home.industry.stock.insert("charcoal".into(), 1);
    wet_head(&mut host, 33);
    host.home.strata.pumps.insert(33, 1);
    for _ in 0..(PUMP_EVERY * 3) {
        host.cut_heads();
    }
    assert_eq!(host.home.industry.amount("charcoal"), 0, "the one charcoal burnt");
    assert!(host.home.strata.cold.contains(&33), "then the pump went cold");
    assert!(host.seat_notices.iter().any(|(_, l)| l.contains("IS COLD")));
    for _ in 0..8 {
        host.cut_heads();
    }
    assert_eq!(host.home.strata.heads[0].water, DROWNED, "a cold pump keeps nothing dry");
    host.home.industry.stock.insert("charcoal".into(), 20);
    host.cut_heads();
    assert!(host.home.strata.cold.is_empty());
    assert!(hazards_words_say(&host, 33, "KEEPS IT DOWN"));
}

fn hazards_words_say(host: &Run, depth: u16, what: &str) -> bool {
    let st = strata::stratum(&site(), depth);
    host.hazard_words(&st).iter().any(|w| w.contains(what))
}

#[test]
fn pumps_in_a_cave_put_away_burn_too_and_before_a_kingdom_they_are_worked_by_hand() {
    let mut host = Run::new(9, 1, Some("Ash"));
    let mut kept = super::delving::Delving::default();
    kept.pumps.insert(20, 1);
    host.home.strata.elsewhere.push(super::delving::Kept { mouth: Some((40, 40)), seed: 77, strata: kept });
    wet_head(&mut host, 33);
    host.home.strata.pumps.insert(21, 1);
    host.home.strata.cold.insert(21);
    host.cut_heads();
    assert!(host.home.strata.cold.is_empty());
    stocked(&mut host);
    host.home.industry.stock.insert("charcoal".into(), 0);
    for _ in 0..PUMP_EVERY {
        host.cut_heads();
    }
    assert!(host.home.strata.elsewhere[0].strata.cold.contains(&20), "the other cave's pump went cold too");
    assert!(host.home.strata.cold.contains(&21));
    assert!(host.seat_notices.iter().any(|(_, l)| l.contains("ANOTHER CAVE")));
}
