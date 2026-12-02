//! The delvers' bench: kit made from the kingdom's stores and the vault,
//! carried by every knight below, and kept with the strata.

use super::*;
use crate::rules::{Input, Run};
use std::collections::BTreeMap;

fn at_bench(seed: u64) -> Run {
    let mut host = Run::new(seed, 1, Some("Ash"));
    host.enter_cave(false);
    let b = bench_cell(host.caves.seed);
    let seat = host.caves.seats.get_mut(&1).unwrap();
    seat.place(b.0 as i32, b.1 + 1 as i32);
    seat.cool = 0;
    assert!(host.at_bench(1));
    host
}

fn stocked(host: &mut Run) {
    let c = crate::kingdom::catalog();
    host.home.industry.found_hillside(c, host.seed);
    for name in c.resources.keys() {
        host.home.industry.stock.insert(name.clone(), 40);
    }
}

fn step(host: &mut Run, e: bool) {
    host.step(&BTreeMap::from([(1, Input { interact: e, ..Input::default() }), (2, Input::default())]));
}

fn hold(host: &mut Run) {
    for _ in 0..BUILD_HOLD + 2 {
        step(host, true);
    }
    step(host, false);
}

fn tap(host: &mut Run) {
    step(host, true);
    step(host, false);
}

#[test]
fn the_bench_stands_on_dry_floor_beside_the_old_shaft_on_every_seed() {
    for seed in [1u32, 5, 7, 9, 42, 1234] {
        let b = bench_cell(seed);
        let s = shaft_cell(seed);
        let cave = &base(seed).cave;
        assert!(cave.at(b.0, b.1).is_some_and(|c| c.open() && c.fluid == 0), "seed {seed}: {b:?}");
        assert!(mines::chebyshev(b, s) >= 4, "seed {seed}: clear of the shaft");
        assert!(mines::chebyshev(b, s) <= 10, "seed {seed}: by the shaft");
        assert_ne!(b, exit_cell(seed));
    }
}

#[test]
fn a_hold_at_the_bench_makes_a_pick_and_every_knight_carries_it() {
    let mut host = at_bench(7);
    stocked(&mut host);
    let ingot = host.home.industry.amount("ingot");
    assert_eq!(host.bench_shown(1), Some(kit::Line::Pick));
    hold(&mut host);
    assert_eq!(host.home.strata.kit.pick, 1, "{:?}", host.seat_notices);
    assert_eq!(host.home.industry.amount("ingot"), ingot - 4);
    assert_eq!(host.caves.seats[&1].tool_tier(), 2);
    assert_eq!(host.caves.seats[&2].tool_tier(), 2, "the whole party's kit");
    assert!(host.home.strata.rev > 0);
}

#[test]
fn a_tap_looks_along_the_lines_and_a_hold_makes_the_one_shown() {
    let mut host = at_bench(7);
    stocked(&mut host);
    tap(&mut host);
    assert_eq!(host.bench_shown(1), Some(kit::Line::Lamp));
    tap(&mut host);
    assert_eq!(host.bench_shown(1), Some(kit::Line::Pack));
    hold(&mut host);
    assert_eq!(host.home.strata.kit.pack, 1);
    assert_eq!(host.caves.seats[&1].holds(), world::CARRY_LIMIT + kit::PACK_STEP);
    assert_eq!(host.home.strata.kit.pick, 0, "only the line shown");
}

#[test]
fn what_the_stores_lack_is_said_and_nothing_is_taken() {
    let mut host = at_bench(7);
    stocked(&mut host);
    host.home.industry.stock.insert("ingot".into(), 1);
    let plank = host.home.industry.amount("plank");
    hold(&mut host);
    assert_eq!(host.home.strata.kit.pick, 0);
    assert_eq!(host.home.industry.amount("plank"), plank);
    assert!(host.seat_notices.iter().any(|(_, l)| l.contains("WANTS 3 ")), "{:?}", host.seat_notices);
}

#[test]
fn the_best_picks_are_paid_from_the_vault() {
    let mut host = at_bench(7);
    stocked(&mut host);
    host.home.strata.kit.pick = 3;
    host.home.strata.vault.insert("mithril".into(), 11);
    let steel = host.home.industry.amount("steel");
    assert!(steel >= 6);
    hold(&mut host);
    assert_eq!(host.home.strata.kit.pick, 3, "a mithril pick wants twelve mithril: one short");
    assert_eq!(host.home.industry.amount("steel"), steel, "nothing taken for a step not made");
    assert_eq!(host.home.strata.vault.get("mithril"), Some(&11));
    host.home.strata.vault.insert("mithril".into(), 12);
    hold(&mut host);
    assert_eq!(host.home.strata.kit.pick, 4, "{:?}", host.seat_notices);
    assert!(!host.home.strata.vault.contains_key("mithril"), "all twelve went into it");
    assert_eq!(host.home.industry.amount("steel"), steel - 6);
}

#[test]
fn the_kit_goes_down_with_a_knight_who_comes_in_later_and_lasts_into_the_next_run() {
    let mut host = at_bench(7);
    host.home.strata.kit.pick = 2;
    host.home.strata.kit.pack = 1;
    host.home.strata.rev += 1;
    let kept = host.home.strata.clone();
    assert!(kept.valid());
    let mut next = Run::new(7, 1, Some("Ash"));
    next.home.strata.meet(&kept);
    next.enter_cave(false);
    assert_eq!(next.caves.seats[&1].tool_tier(), 3);
    assert_eq!(next.caves.seats[&1].holds(), world::CARRY_LIMIT + kit::PACK_STEP);
}

#[test]
fn critical_ore_carried_out_goes_to_the_vault_not_the_kingdom() {
    let mut host = at_bench(7);
    stocked(&mut host);
    let seat = host.caves.seats.get_mut(&1).unwrap();
    seat.stow("mithril", 3);
    seat.stow("iron-ore", 2);
    let seat = *seat;
    host.caves.seats.remove(&1);
    host.unload_haul(1, &seat);
    assert_eq!(host.home.strata.vault.get("mithril"), Some(&3));
    assert!(!host.home.strata.pithead.contains_key("mithril"));
    assert!(host.home.strata.valid());
}
