//! The Codex of Strata: honours won once, told to the party, kept.

use super::codex::Codex;
use super::*;
use crate::rules::Run;

#[test]
fn going_down_wins_the_band_and_the_depths_once() {
    let mut host = Run::new(9, 1, Some("Ash"));
    host.enter_cave(false);
    host.caves.sunk = 30;
    host.move_to_layer(1, 26);
    let c = &host.home.strata.codex;
    assert!(c.has("band:KARST CHOIR"), "{:?}", c.honours.iter().map(|h| &h.key).collect::<Vec<_>>());
    assert!(c.has("depth:10") && c.has("depth:25") && !c.has("depth:50"));
    let n = c.honours.len();
    host.move_to_layer(1, 27);
    assert_eq!(host.home.strata.codex.honours.len(), n, "won once");
    assert!(host.seat_notices.iter().any(|(_, l)| l.starts_with("HONOUR ")));
    assert!(host.home.strata.valid());
}

#[test]
fn a_good_won_and_ore_raised_are_honours_and_every_key_is_counted() {
    let mut host = Run::new(9, 1, Some("Ash"));
    host.enter_cave(false);
    host.honour_good(1, "mithril");
    assert!(host.home.strata.codex.has("good:mithril"));
    host.home.strata.raised.insert("iron-ore".into(), 1_200);
    host.honour_hauls();
    assert!(host.home.strata.codex.has("haul:100") && host.home.strata.codex.has("haul:1000"));
    assert!(!host.home.strata.codex.has("haul:5000"));
    assert!(Codex::all() <= codex::HONOURS_MOST);
    let back: delving::Delving = serde_json::from_str(&serde_json::to_string(&host.home.strata).unwrap()).unwrap();
    assert_eq!(back.codex, host.home.strata.codex);
}

#[test]
fn contracts_are_posted_for_what_the_heads_cut_met_by_what_comes_up_and_pay_coin() {
    use super::contracts::{self, post};
    let goods = vec!["coal".to_string(), "iron-ore".to_string()];
    assert_eq!(post(&goods, 7, 0), post(&goods, 7, 0));
    let a = post(&goods, 7, 0).unwrap();
    let b = post(&goods, 7, 4).unwrap();
    assert!(b.want > a.want && b.pay > a.pay);
    assert!(post(&[], 7, 0).is_none());
    let mut host = Run::new(9, 1, Some("Ash"));
    host.home.industry.found_hillside(crate::kingdom::catalog(), host.seed);
    host.home.strata.sunk = 1;
    host.keep_cave_seed();
    let a = strata::stratum(&host.caves.site(), 1).arrival;
    let a = (a.0 as i16, a.1 as i16);
    host.home.strata.heads.push(delving::Head {
        layer: 1, body: 0, face: (a.0, a.1 - 1), front: a, good: "iron-ore".into(), richness: 3, pile: 0, left: 9000, who: 1, built: 0,
        carts: 4, track: vec![a], credit: 0, held: String::new(), water: 0, assay: 2,
    });
    host.home.strata.lifts.insert(1, 4);
    host.cut_heads();
    assert!(host.home.strata.book.open.is_none());
    let offered = host.home.strata.book.offers.clone();
    assert_eq!(offered.len(), 3, "quick, steady, great");
    assert!(offered[0].want < offered[1].want && offered[1].want < offered[2].want);
    assert!(offered[2].pay * offered[1].want > offered[1].pay * offered[2].want, "the great one pays more a unit");
    let lines = host.bench_lines();
    assert!((0..3).all(|i| lines.contains(&super::kit::Line::Order(i))), "each offer is a line at the bench");
    host.take_order(0);
    let c = host.home.strata.book.open.clone().expect("the quick order stands");
    assert_eq!(c.want, offered[0].want);
    assert!(host.home.strata.book.offers.is_empty());
    assert_eq!(c.good, "iron-ore");
    let coin = host.home.industry.amount("coin");
    for _ in 0..c.want {
        host.cut_heads();
        if host.home.strata.book.met > 0 {
            break;
        }
    }
    assert_eq!(host.home.strata.book.met, 1, "{:?}", host.home.strata.book);
    assert_eq!(host.home.strata.book.streak, 0, "a quick order keeps the streak, no more");
    assert!(host.home.industry.amount("coin") > coin);
    assert_eq!(host.home.strata.book.offers.len(), 3, "the next three are offered");
    for _ in 0..super::contracts::TAKE_WITHIN {
        host.cut_heads();
    }
    let c = host.home.strata.book.open.clone().expect("the steward took one");
    assert_eq!(c.kind, 1);
    assert!(host.home.strata.valid());
    host.home.strata.heads[0].left = 0;
    for _ in 0..200 {
        host.cut_heads();
    }
    assert_eq!(host.home.strata.book.streak, 0);
    let _ = contracts::COIN_PER;
}

#[test]
#[ignore = "writes stills: ANGEL_DESCENT_STILLS=<dir>"]
fn write_ledger_stills() {
    use crate::render::overworld::arena::{party, seat_frame};
    use crate::rules::Input;
    use std::collections::BTreeMap;
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let save = |name: &str, im: &crate::ink::Img| {
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(name)).unwrap();
    };
    let mut host = Run::new(7, 1, Some("Ash"));
    host.enter_cave(false);
    let shaft = shaft_cell(host.caves.seed);
    {
        let s = host.caves.seats.get_mut(&1).unwrap();
        s.place(shaft.0 + 2 as i32, shaft.1 as i32);
    }
    host.step(&BTreeMap::from([(1, Input::default()), (2, Input::default())]));
    let (w, h) = party::seat_size();
    save("l0-first-step.png", &seat_frame(&host, w as i32, h as i32, Some(1)));
    host.home.strata.sunk = 40;
    host.home.strata.engine = 2;
    for (layer, good, pile, held) in [(3u16, "coal", 12u16, ""), (12, "iron-ore", 48, "CARTS FULL"), (33, "saltpetre", 0, "FLOODED: PUMP THE LANDING"), (28, "galena", 30, "LIFT AT 16 FULL")] {
        host.home.strata.heads.push(delving::Head {
            layer, body: 0, face: (5, 5), front: (5, 6), good: good.into(), richness: 2, pile, left: 300, who: 1, built: 0,
            carts: 2, track: vec![(5, 6)], credit: 0, held: held.into(), water: 0, assay: 0,
        });
    }
    host.honour("track", "THE FIRST TRACK LAID".into(), 1);
    host.step(&BTreeMap::from([(1, Input::default()), (2, Input::default())]));
    save("l0-ledger.png", &seat_frame(&host, w as i32, h as i32, Some(1)));
    host.caves.sunk = 40;
    host.home.strata.pumps.insert(33, 1);
    host.home.strata.cold.insert(33);
    host.move_to_layer(1, 12);
    let up = host.caves.deep[&12].ground().way_up();
    {
        let seat = host.caves.deep.get_mut(&12).unwrap().seats.get_mut(&1).unwrap();
        seat.place(up.0 + 1 as i32, up.1 as i32);
    }
    host.step(&BTreeMap::from([(1, Input::default()), (2, Input::default())]));
    save("l12-core.png", &seat_frame(&host, w as i32, h as i32, Some(1)));
    host.move_to_layer(1, 0);
    host.home.strata.cold.clear();
    host.home.strata.pumps.clear();
    let goods = vec!["coal".to_string(), "iron-ore".to_string(), "galena".to_string()];
    host.home.strata.book.offers = super::contracts::offers(&goods, 11, 2);
    host.home.strata.book.offered = host.home.strata.book.shift;
    let bench = super::bench_cell(host.caves.seed);
    {
        let s = host.caves.seats.get_mut(&1).unwrap();
        s.place(bench.0 as i32, bench.1 + 1 as i32);
    }
    let at = host.bench_lines().iter().position(|l| *l == super::kit::Line::Order(1)).unwrap();
    host.caves.bench_line.insert(1, at as u8);
    host.step(&BTreeMap::from([(1, Input::default()), (2, Input::default())]));
    save("l0-orders.png", &seat_frame(&host, w as i32, h as i32, Some(1)));
    host.caves.sunk = 100;
    host.home.strata.sunk = 100;
    host.move_to_layer(1, 100);
    let st = strata::stratum(&host.caves.site(), 100);
    let at = super::codex::cache_cell(&st).unwrap();
    let near = (at.0 - 3, at.1);
    let seat = host.caves.deep.get_mut(&100).unwrap().seats.get_mut(&1).unwrap();
    seat.place(near.0 as i32, near.1 as i32);
    for _ in 0..3 {
        host.step(&BTreeMap::from([(1, Input::default()), (2, Input::default())]));
    }
    save("l100-cache.png", &seat_frame(&host, w as i32, h as i32, Some(1)));
    host.century_cache(1, 100);
    host.step(&BTreeMap::from([(1, Input::default()), (2, Input::default())]));
    save("l100-cache-open.png", &seat_frame(&host, w as i32, h as i32, Some(1)));
    let spot = (near.0 + 1, near.1 + 1);
    let mut field = host.caves.deep.remove(&100).unwrap();
    std::mem::swap(&mut host.caves, &mut field);
    host.scatter(spot, &[("iron-ore", 5), ("mithril", 2)]);
    std::mem::swap(&mut host.caves, &mut field);
    host.caves.deep.insert(100, field);
    {
        let seat = host.caves.deep.get_mut(&100).unwrap().seats.get_mut(&1).unwrap();
        seat.x = (near.0 - 3) as i16;
    }
    host.step(&BTreeMap::from([(1, Input::default()), (2, Input::default())]));
    save("l100-nuggets.png", &seat_frame(&host, w as i32, h as i32, Some(1)));
}

#[test]
fn a_strike_runs_a_minute_and_the_most_ore_wins_powder_and_an_honour() {
    use super::strike::{PRIZE, STRIKE_TICKS};
    let mut host = Run::new(9, 1, Some("Ash"));
    host.enter_cave(false);
    host.start_strike(1);
    assert!(host.home.strata.strike.is_none(), "no powder, no stake");
    host.home.strata.charges = 1;
    host.start_strike(1);
    assert_eq!(host.home.strata.charges, 0, "staked");
    let s = host.home.strata.strike.clone().expect("a strike runs");
    assert_eq!(s.scores.len(), 2, "every knight below is in it");
    host.start_strike(2);
    assert_eq!(host.home.strata.strike.as_ref().unwrap().ends, s.ends, "one at a time");
    host.strike_score(1, 4);
    host.strike_score(2, 11);
    host.tick = s.ends - 1;
    host.tend_strike();
    assert!(host.home.strata.strike.is_some(), "not yet");
    host.tick = s.ends;
    host.tend_strike();
    assert!(host.home.strata.strike.is_none());
    assert_eq!(host.home.strata.charges, PRIZE);
    assert_eq!(host.home.strata.strike_best, 11);
    assert!(host.home.strata.codex.has("strike"));
    assert!(host.seat_notices.iter().any(|(_, l)| l.contains("WINS THE STRIKE: 11 ORE")), "{:?}", host.seat_notices);
    assert!(STRIKE_TICKS > 0);
    assert!(host.home.strata.valid());
    host.home.strata.charges = 1;
    host.start_strike(1);
    host.strike_score(1, 1);
    host.tick = host.home.strata.strike.as_ref().unwrap().ends;
    host.tend_strike();
    assert_eq!(host.home.strata.charges, 0, "no powder mill in company either");
}

#[test]
fn alone_only_a_new_best_pays_and_the_minute_runs_with_nobody_below() {
    use super::strike::PRIZE;
    let mut host = Run::new(9, 1, None);
    host.enter_cave(false);
    host.home.strata.strike_best = 10;
    host.home.strata.charges = 2;
    host.start_strike(1);
    assert_eq!(host.home.strata.strike.as_ref().unwrap().scores.len(), 1);
    host.strike_score(1, 7);
    let ends = host.home.strata.strike.as_ref().unwrap().ends;
    host.tick = ends;
    host.tend_strike();
    assert_eq!(host.home.strata.charges, 1, "short of the best: the stake is lost");
    assert!(host.seat_notices.iter().any(|(_, l)| l.contains("THE BEST STANDS AT 10")), "{:?}", host.seat_notices);
    host.start_strike(1);
    host.strike_score(1, 12);
    host.leave_cave(1);
    let ends = host.home.strata.strike.as_ref().unwrap().ends;
    host.tick = ends;
    host.tick_caves(&BTreeMap::new());
    assert!(host.home.strata.strike.is_none());
    assert_eq!(host.home.strata.charges, PRIZE, "a new best pays");
    assert_eq!(host.home.strata.strike_best, 12);
}

#[test]
fn the_ledger_names_the_fix_for_the_head_with_most_waiting() {
    let mut host = Run::new(9, 1, None);
    assert_eq!(host.upgrade_next(), None);
    for (layer, pile, held) in [(3u16, 10u16, "CARTS FULL"), (12, 40, "LIFT AT 9 FULL"), (5, 50, "")] {
        host.home.strata.heads.push(delving::Head {
            layer, body: 0, face: (5, 5), front: (5, 6), good: "coal".into(), richness: 2, pile, left: 300, who: 1, built: 0,
            carts: 2, track: vec![(5, 6)], credit: 0, held: held.into(), water: 0, assay: 0,
        });
    }
    assert_eq!(host.upgrade_next().as_deref(), Some("A BETTER LIFT AT L9: HOLD E AT ITS SHAFT"));
    host.home.strata.heads[0].pile = 60;
    assert_eq!(host.upgrade_next().as_deref(), Some("MORE CARTS AT L3: HOLD E AT ITS HEAD"));
    host.home.strata.heads[0].held = "FLOODED: PUMP THE LANDING".into();
    host.home.strata.cold.insert(3);
    assert_eq!(host.upgrade_next().as_deref(), Some("CHARCOAL FOR THE PUMPS"));
}

#[test]
fn the_road_goes_on_past_the_first_banking_to_an_order_and_a_pick() {
    let mut host = Run::new(9, 1, None);
    host.honour("banked", "FIRST ORE BANKED".into(), 1);
    assert_eq!(host.next_step(0), Some("NEXT: AT THE BENCH, MAKE A BETTER PICK"));
    let goods = vec!["coal".to_string()];
    host.home.strata.book.offers = super::contracts::offers(&goods, 3, 0);
    assert_eq!(host.next_step(0), Some("NEXT: TAKE ONE OF THE KINGDOM'S ORDERS AT THE BENCH"));
    host.take_order(1);
    assert_eq!(host.next_step(0), Some("NEXT: MEET THE ORDER: KEEP THE HEADS FLOWING"));
    host.home.strata.book.met = 1;
    host.home.strata.kit.pick = 1;
    assert_eq!(host.next_step(0), None);
}

#[test]
fn each_hundredth_layer_keeps_a_cache_found_once() {
    let mut host = Run::new(9, 1, None);
    let site = host.caves.site();
    assert!(super::codex::cache_cell(&strata::stratum(&site, 99)).is_none());
    let st = strata::stratum(&site, 100);
    let at = super::codex::cache_cell(&st).expect("a cache on layer 100");
    assert!(st.cave.at(at.0, at.1).is_some_and(|c| c.open()), "on open floor");
    host.honour_depth(1, 100);
    assert!(host.home.strata.vault.is_empty(), "coming down is not finding it");
    host.century_cache(1, 100);
    assert_eq!(host.home.strata.vault.get("mithril").copied(), Some(3), "{:?}", host.home.strata.vault);
    assert_eq!(host.home.strata.charges, 3);
    host.century_cache(1, 100);
    assert_eq!(host.home.strata.vault.get("mithril").copied(), Some(3), "once only");
    host.century_cache(1, 200);
    assert_eq!(host.home.strata.vault.values().sum::<u32>(), 3 + 6);
    assert!(host.home.strata.codex.has("cache:200"));
    assert!(host.home.strata.valid());
}

#[test]
fn the_core_sample_shows_every_layer_or_a_window_round_the_knight() {
    use crate::render::overworld::cave_core::{shown, ROWS};
    assert_eq!(shown(4, 2), 0..=4);
    assert_eq!(shown(40, 12), 7..=16);
    assert_eq!(shown(40, 0), 0..=ROWS - 1);
    assert_eq!(shown(40, 40), 40 + 1 - ROWS..=40);
    assert!(shown(1000, 999).contains(&999));
}

#[test]
fn the_first_of_an_ore_says_what_the_kingdom_makes_of_it() {
    for g in ["iron-ore", "coal", "copper-ore", "galena", "peat", "saltpetre", "mithril", "sunstone"] {
        assert!(super::codex::uses_of(g).is_some(), "every ore says what it is for: {g}");
    }
    let line = super::codex::uses_of("iron-ore").expect("iron ore has a use");
    assert!(line.starts_with("IRON ORE: THE "), "{line}");
    let mut host = Run::new(9, 1, None);
    host.honour_good(1, "iron-ore");
    assert!(host.seat_notices.iter().any(|(_, l)| *l == line), "{:?}", host.seat_notices);
    host.seat_notices.clear();
    host.honour_good(1, "iron-ore");
    assert!(!host.seat_notices.iter().any(|(_, l)| *l == line), "once");
}

#[test]
#[ignore = "writes the orbiting core at four moments: ANGEL_DESCENT_STILLS=<dir>"]
fn write_core_orbit_stills() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let mut host = Run::new(7, 1, Some("Ash"));
    host.home.strata.sunk = 40;
    host.caves.sunk = 40;
    for (layer, good) in [(3u16, "coal"), (12, "iron-ore"), (14, "galena")] {
        host.home.strata.heads.push(delving::Head {
            layer, body: 0, face: (20 + layer as i16 * 3, 5), front: (20 + layer as i16 * 3, 6), good: good.into(), richness: 2, pile: 4, left: 300, who: 1, built: 0,
            carts: 1, track: vec![(5, 6)], credit: 0, held: String::new(), water: 0, assay: 0,
        });
    }
    for (i, tick) in [0u32, 100, 200, 300].iter().enumerate() {
        let mut im = crate::ink::Img::new(160, 140);
        im.rect(0, 0, 160, 140, 's');
        crate::render::overworld::cave_core::draw_orbit(&mut im, &host, 4, 4, 12, *tick);
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(format!("orbit-{i}.png"))).unwrap();
    }
}
