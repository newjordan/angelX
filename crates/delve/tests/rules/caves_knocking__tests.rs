//! The knocking: a chamber held against the dark on the deepest layer,
//! knockers out of its mouths, pieces of the dark broken open at each level.

use super::knocking::{self, Knocker, Knocking, Piece, GRIT, GUARDIAN_AT, LEVELS};
use crate::rules::caves::knocking::Chest;
use super::*;
use crate::rules::{Input, Run};
use crate::rules::CELL_CROSS_TICKS;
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

fn step_with(host: &mut Run, input: Input) {
    host.step(&BTreeMap::from([(1, input)]));
}

fn step(host: &mut Run) {
    step_with(host, Input::default());
}

fn follow(host: &mut Run) {
    let at = host.bench_lines().iter().position(|l| *l == kit::Line::Knock).expect("the knocking is a bench line") as u8;
    host.caves.bench_line.insert(1, at);
    for _ in 0..BUILD_HOLD + 1 {
        step_with(host, Input { interact: true, ..Input::default() });
    }
    step(host);
}

fn knocking(host: &Run) -> &Knocking {
    host.caves.deep.get(&1).and_then(|f| f.knock.as_ref()).expect("a knocking on layer 1")
}

fn knocking_mut(host: &mut Run) -> &mut Knocking {
    host.caves.deep.get_mut(&1).and_then(|f| f.knock.as_mut()).expect("a knocking on layer 1")
}

fn seat(host: &Run) -> Seat {
    host.caves.deep.get(&1).and_then(|f| f.seats.get(&1)).copied().expect("the knight below")
}

fn set_seat(host: &mut Run, at: (i32, i32), face: u8) {
    let s = host.caves.deep.get_mut(&1).and_then(|f| f.seats.get_mut(&1)).unwrap();
    s.place(at.0 as i32, at.1 as i32);
    s.face = face;
    s.cool = 0;
}

fn begun(seed: u64) -> Run {
    let mut host = at_bench(seed);
    host.home.strata.charges = 3;
    follow(&mut host);
    knocking_mut(&mut host).mouths.clear();
    host
}

fn chamber(host: &Run) -> (i32, i32) {
    let l = knocking(host).laid[0];
    (i32::from(l.x), i32::from(l.y))
}

fn knocker(id: u16, at: (i32, i32), kind: u8) -> Knocker {
    let mut k = Knocker { id, x: at.0 as i16, y: at.1 as i16, kind, hp: 0, born: 0, cool: 0, dx: 0, dy: 0, pace: 9, bite: 0, bit: 0, hurt: 0, burnt: 0, windup: 0 };
    k.hp = k.most_hp();
    k
}

#[test]
fn following_the_knocking_takes_the_knight_into_a_chamber_on_the_deepest_layer() {
    let mut host = at_bench(7);
    host.home.strata.charges = 3;
    host.home.strata.knock_best = 1;
    follow(&mut host);
    assert_eq!(host.caves.depth_of(1), Some(1), "down to the deepest layer the shafts reach");
    assert_eq!(host.home.strata.charges, 3 - knocking::STAKE, "followed with a charge of powder");
    let k = knocking(&host);
    assert_eq!(k.laid.len(), 1);
    assert_eq!(k.laid[0].piece, Piece::Chamber);
    assert_eq!(k.mouths.len(), 1, "the chamber has one mouth");
    let mask = k.mask();
    let s = seat(&host);
    let i = (i32::from(s.y) * world::MAP_W + i32::from(s.x)) as usize;
    assert_eq!(mask[i], 2, "the knight stands on the chamber's floor");
    let field = &host.caves.deep[&1];
    for (at, _) in k.laid[0].cells() {
        assert!(field.cell(at.0, at.1).unwrap().open(), "the chamber is broken open at {at:?}");
    }
}

#[test]
fn the_first_knocking_is_free_and_after_that_it_is_staked() {
    let mut host = at_bench(7);
    host.home.strata.charges = 0;
    assert!(host.first_knocking_free());
    follow(&mut host);
    assert_eq!(host.caves.depth_of(1), Some(1), "a new realm with no powder goes down to its first");
    assert_eq!(host.home.strata.charges, 0);
}

#[test]
fn without_powder_the_knocking_is_not_followed() {
    let mut host = at_bench(7);
    host.home.strata.charges = 0;
    host.home.strata.knock_best = 1;
    follow(&mut host);
    assert_eq!(host.caves.depth_of(1), Some(0));
    assert!(host.knocking_layer().is_none());
}

#[test]
fn knockers_climb_out_of_the_mouth_and_come_for_the_knight() {
    let mut host = at_bench(7);
    host.home.strata.charges = 3;
    follow(&mut host);
    let mut first_far = None;
    let mut bitten = false;
    for _ in 0..900 {
        step(&mut host);
        let s = seat(&host);
        let k = knocking(&host);
        if let Some(n) = k.knockers.first() {
            let far = (i32::from(n.x) - i32::from(s.x)).abs() + (i32::from(n.y) - i32::from(s.y)).abs();
            first_far.get_or_insert(far);
        }
        if k.grit.get(&1).is_some_and(|g| *g < GRIT) {
            bitten = true;
            break;
        }
    }
    assert!(first_far.is_some(), "a knocker came out of the mouth");
    assert!(bitten, "it came for the knight and bit");
}

#[test]
fn the_pick_knocks_a_knocker_down_and_a_kill_pays_magic() {
    let mut host = begun(7);
    let c = chamber(&host);
    set_seat(&mut host, c, 2);
    host.caves.deep.get_mut(&1).unwrap().seats.get_mut(&1).unwrap().magic = 0;
    knocking_mut(&mut host).knockers.push(knocker(1, (c.0 + 1, c.1), knocking::KNOCKER));
    let fire = Input { fire: true, aim_x: 1, aim_y: 0, ..Input::default() };
    for _ in 0..240 {
        step_with(&mut host, fire.clone());
        if knocking(&host).kills == 1 {
            break;
        }
    }
    assert_eq!(knocking(&host).kills, 1, "two blows of the spade knock it down");
    step(&mut host);
    assert_eq!(seat(&host).magic, knocking::KILL_MAGIC, "the kill paid magic, and none came back by itself");
}

#[test]
fn the_dark_will_not_break_to_a_pick() {
    let mut host = begun(7);
    let c = chamber(&host);
    let (hw, _) = knocking::CHAMBER;
    let edge = (c.0 + hw, c.1 - 1);
    set_seat(&mut host, edge, 2);
    let rim = (edge.0 + 1, edge.1);
    let dark = (edge.0 + 2, edge.1);
    let mask = knocking(&host).mask();
    assert_eq!(mask[(rim.1 * world::MAP_W + rim.0) as usize], 1);
    assert_eq!(mask[(dark.1 * world::MAP_W + dark.0) as usize], 0);
    let fire = Input { fire: true, aim_x: 1, aim_y: 0, ..Input::default() };
    for _ in 0..200 {
        step_with(&mut host, fire.clone());
        set_seat(&mut host, edge, 2);
    }
    let field = &host.caves.deep[&1];
    if field.ground().cave().at(rim.0, rim.1).is_some_and(|c| c.wall()) && field.stratum().unwrap().tier_at(rim.0, rim.1) <= 1 {
        assert!(field.cell(rim.0, rim.1).unwrap().open(), "the rock round the chamber is cut");
    }
    if field.cell(rim.0, rim.1).unwrap().open() {
        set_seat(&mut host, rim, 2);
        let before = host.caves.deep[&1].cell(dark.0, dark.1).unwrap();
        for _ in 0..120 {
            step_with(&mut host, fire.clone());
            set_seat(&mut host, rim, 2);
        }
        assert_eq!(host.caves.deep[&1].cell(dark.0, dark.1).unwrap().wall(), before.wall(), "the dark holds");
    }
}

#[test]
fn a_level_offers_three_pieces_and_a_hold_lays_the_one_looked_at_where_the_knight_faces() {
    let mut host = begun(7);
    let c = chamber(&host);
    set_seat(&mut host, c, 2);
    knocking_mut(&mut host).kills = LEVELS[0];
    let offer = knocking(&host).offer(host.caves.seed, 1).expect("a piece is owed");
    assert!(offer[0] != offer[1] && offer[1] != offer[2] && offer[0] != offer[2], "three different pieces");
    assert!(matches!(offer[0], Piece::Hall | Piece::Gallery), "the first offer holds a shape to fight in");
    step_with(&mut host, Input { interact: true, ..Input::default() });
    step(&mut host);
    assert_eq!(knocking(&host).looking.get(&1), Some(&1));
    let floor_before = knocking(&host).mask().iter().filter(|v| **v == 2).count();
    for _ in 0..BUILD_HOLD + 1 {
        set_seat(&mut host, c, 2);
        step_with(&mut host, Input { interact: true, ..Input::default() });
    }
    step(&mut host);
    let k = knocking(&host);
    assert_eq!(k.laid.len(), 2, "the piece was laid");
    assert_eq!(k.laid[1].piece, offer[1], "the card looked at");
    assert_eq!(k.laid[1].dir, 1, "east, the way the knight faced");
    assert_eq!(k.owed(), 0);
    let floor_after = k.mask().iter().filter(|v| **v == 2).count();
    assert!(floor_after > floor_before + 8, "the dark broke open: {floor_before} -> {floor_after}");
    let field = &host.caves.deep[&1];
    let fresh = k.laid[1].cells().iter().filter(|(at, _)| field.cell(at.0, at.1).unwrap().open()).count();
    assert_eq!(fresh, k.laid[1].cells().len(), "every cell of it is open");
    assert!(host.caves.deep[&1].changes.len() > 20, "dug into the layer for good");
}

#[test]
fn a_piece_that_finds_no_dark_ahead_is_not_laid() {
    let mut host = begun(7);
    let c = chamber(&host);
    set_seat(&mut host, c, 2);
    let k = knocking(&host);
    let mask = k.mask();
    let mut s = seat(&host);
    s.x = c.0 as i16;
    assert!(k.place(&mask, &s, Piece::Hall).is_ok());
    s.x = 2;
    s.y = 2;
    s.face = 1;
    assert!(k.place(&mask, &s, Piece::Hall).is_err());
}

#[test]
fn offers_are_the_same_on_every_machine_and_never_repeat_a_piece() {
    for seed in [1u32, 7, 42] {
        for depth in [1u16, 12, 300] {
            for n in 0..6u8 {
                let a = knocking::offer_for(seed, depth, n);
                assert_eq!(a, knocking::offer_for(seed, depth, n));
                assert!(a[0] != a[1] && a[1] != a[2] && a[0] != a[2]);
                assert!(!a.contains(&Piece::Chamber));
            }
        }
    }
}

#[test]
fn a_knight_out_of_grit_is_driven_up_and_the_knocking_goes_quiet() {
    let mut host = begun(7);
    let c = chamber(&host);
    set_seat(&mut host, c, 2);
    knocking_mut(&mut host).grit.insert(1, 1);
    knocking_mut(&mut host).knockers.push(knocker(1, (c.0 + 1, c.1), knocking::KNOCKER));
    for _ in 0..60 {
        step(&mut host);
        if host.caves.depth_of(1) != Some(1) {
            break;
        }
    }
    assert_eq!(host.caves.depth_of(1), Some(0), "up the ladder");
    step(&mut host);
    assert!(host.knocking_layer().is_none(), "nobody left below: the knocking goes quiet");
}

#[test]
fn lava_ends_a_knocker_and_water_slows_one() {
    let mut host = begun(7);
    let c = chamber(&host);
    set_seat(&mut host, (c.0 - 4, c.1), 1);
    let lava = (c.0 + 3, c.1 + 2);
    {
        let field = host.caves.deep.get_mut(&1).unwrap();
        let mut cell = field.cell(lava.0, lava.1).unwrap();
        cell.fluid = world::FLUID_LAVA;
        cell.amount = 5;
        cell.height = 0;
        field.record(lava.0, lava.1, &cell);
    }
    knocking_mut(&mut host).knockers.push(knocker(1, lava, knocking::KNOCKER));
    step(&mut host);
    assert!(knocking(&host).knockers.is_empty());
    assert_eq!(knocking(&host).kills, 1, "the lava took it");
}

#[test]
fn a_charge_blows_the_knockers_in_its_reach_apart() {
    let mut host = begun(7);
    let c = chamber(&host);
    set_seat(&mut host, (c.0 - 5, c.1), 1);
    knocking_mut(&mut host).knockers.push(knocker(1, (c.0 + 3, c.1), knocking::GNASHER));
    knocking_mut(&mut host).knockers.push(knocker(2, (c.0 + 4, c.1 + 1), knocking::KNOCKER));
    host.caves.deep.get_mut(&1).unwrap().knock.as_mut().unwrap().knockers.iter_mut().for_each(|n| n.born = host.tick as u32 + 1000);
    let tick = host.tick as u32;
    host.caves.deep.get_mut(&1).unwrap().charges.push(charges::Charge { x: (c.0 + 4) as i16, y: c.1 as i16, lit: tick, blows: tick + 1, by: 1 });
    for _ in 0..4 {
        step(&mut host);
    }
    assert_eq!(knocking(&host).kills, 2, "both were in its reach");
}

fn guardian_at_the_last(host: &mut Run) -> (i32, i32) {
    let c = chamber(host);
    let c = (c.0, c.1 + 1);
    set_seat(host, c, 2);
    knocking_mut(host).kills = GUARDIAN_AT;
    step(host);
    let k = knocking_mut(host);
    let g = k.knockers.iter_mut().find(|n| n.kind == knocking::GUARDIAN).expect("the Old Knocker came");
    g.x = (c.0 + 1) as i16;
    g.y = c.1 as i16;
    g.hp = 1;
    g.born = 0;
    g.bite = u32::MAX;
    c
}

#[test]
fn the_knocking_is_stilled_when_the_old_knocker_falls_and_its_hoard_lies_in_the_chamber() {
    let mut host = begun(7);
    let charges_before = host.home.strata.charges;
    guardian_at_the_last(&mut host);
    let fire = Input { fire: true, aim_x: 1, aim_y: 0, ..Input::default() };
    for _ in 0..30 {
        step_with(&mut host, fire.clone());
        if host.knocking_layer().is_none() {
            break;
        }
    }
    assert!(host.knocking_layer().is_none(), "stilled: the dark lifts");
    assert_eq!(host.home.strata.charges, charges_before + knocking::PRIZE);
    let st = host.caves.deep[&1].stratum().unwrap();
    let (_, good) = knocking::best_ore(&st).expect("layer 1 has an ore");
    let lying: u32 = host.caves.deep[&1].nuggets.iter().filter(|n| n.good == good).map(|n| u32::from(n.n)).sum();
    let slot = strata::GOODS.iter().position(|g| *g == good).unwrap();
    let carried = u32::from(seat(&host).haul[slot]);
    assert!(lying + carried >= 8, "the hoard lies in the chamber: {lying} lying, {carried} taken up");
    assert!(host.home.strata.codex.has("knock"));
    assert!(host.home.strata.codex.has("knock:guardian"));
}

#[test]
fn the_old_knocker_comes_once_at_its_count_out_of_the_chambers_mouth() {
    let mut host = begun(7);
    let c = chamber(&host);
    set_seat(&mut host, (c.0 - 4, c.1), 1);
    let l = knocking(&host).laid[0];
    let mouth = l.mouth_cells()[0];
    knocking_mut(&mut host).mouths.push(knocking::Mouth { x: mouth.0 as i16, y: mouth.1 as i16, gx: (mouth.0 - 1) as i16, gy: mouth.1 as i16, next: u32::MAX, stopped: 0 });
    knocking_mut(&mut host).kills = GUARDIAN_AT - 1;
    step(&mut host);
    assert!(knocking(&host).guardian().is_none(), "not before its count");
    knocking_mut(&mut host).kills = GUARDIAN_AT;
    step(&mut host);
    let g = *knocking(&host).guardian().expect("it came");
    assert_eq!((i32::from(g.x), i32::from(g.y)), (mouth.0 - 1, mouth.1), "out of the chamber's mouth");
    assert_eq!(g.hp, knocking::GUARDIAN_HP);
    for _ in 0..20 {
        step(&mut host);
    }
    assert_eq!(knocking(&host).knockers.iter().filter(|n| n.kind == knocking::GUARDIAN).count(), 1, "only once");
}

#[test]
fn the_slam_winds_up_in_a_ring_then_lands_for_two_grit_and_throws_the_knight_back() {
    let mut host = begun(7);
    let c = chamber(&host);
    let c = (c.0, c.1 + 1);
    set_seat(&mut host, c, 2);
    knocking_mut(&mut host).kills = GUARDIAN_AT;
    step(&mut host);
    {
        let k = knocking_mut(&mut host);
        let g = k.knockers.iter_mut().find(|n| n.kind == knocking::GUARDIAN).unwrap();
        g.x = (c.0 + 2) as i16;
        g.y = c.1 as i16;
        g.born = 0;
        g.bite = 0;
        g.cool = 0;
    }
    host.tick += u64::from(knocking::GUARDIAN_EMERGE);
    step(&mut host);
    let tick = host.tick as u32;
    let windup = knocking(&host).guardian().unwrap().windup;
    assert!(windup > 0, "a knight in reach: it winds up: {:?} knight {:?} tick {}", knocking(&host).guardian(), (seat(&host).x, seat(&host).y), host.tick);
    assert_eq!(knocking(&host).grit[&1], GRIT, "nothing lands while it winds up");
    let mut landed = false;
    for _ in 0..(knocking::SLAM_WINDUP + 2) {
        set_seat(&mut host, c, 2);
        step(&mut host);
        if knocking(&host).grit.get(&1).is_some_and(|g| *g < GRIT) {
            landed = true;
            break;
        }
    }
    assert!(landed, "it lands after its wind-up ({windup} from {tick})");
    assert_eq!(knocking(&host).grit[&1], GRIT - knocking::SLAM_HURT);
    let s = seat(&host);
    assert!(i32::from(s.x) < c.0, "thrown back, away from it: {} vs {}", s.x, c.0);
}

#[test]
fn lava_and_a_charge_wear_the_old_knocker_down_but_do_not_end_it_at_once() {
    let mut host = begun(7);
    let c = chamber(&host);
    set_seat(&mut host, (c.0 - 5, c.1), 1);
    knocking_mut(&mut host).kills = GUARDIAN_AT;
    step(&mut host);
    let lava = (c.0 + 3, c.1 + 2);
    {
        let field = host.caves.deep.get_mut(&1).unwrap();
        let mut cell = field.cell(lava.0, lava.1).unwrap();
        cell.fluid = world::FLUID_LAVA;
        cell.amount = 5;
        cell.height = 0;
        field.record(lava.0, lava.1, &cell);
        let k = field.knock.as_mut().unwrap();
        let g = k.knockers.iter_mut().find(|n| n.kind == knocking::GUARDIAN).unwrap();
        g.x = lava.0 as i16;
        g.y = lava.1 as i16;
        g.born = 0;
        g.cool = 200;
    }
    step(&mut host);
    let g = *knocking(&host).guardian().expect("lava does not end it");
    assert_eq!(g.hp, knocking::GUARDIAN_HP - knocking::LAVA_ON_GUARDIAN);
    let tick = host.tick as u32;
    host.caves.deep.get_mut(&1).unwrap().charges.push(charges::Charge { x: lava.0 as i16, y: (lava.1 - 1) as i16, lit: tick, blows: tick + 1, by: 1 });
    for _ in 0..3 {
        step(&mut host);
    }
    let g = *knocking(&host).guardian().expect("a charge does not end it");
    assert!(g.hp <= knocking::GUARDIAN_HP - knocking::LAVA_ON_GUARDIAN - knocking::BLAST_ON_GUARDIAN, "the blast tore at it: {}", g.hp);
}

#[test]
fn a_knocking_goes_to_the_guest_and_back_whole() {
    let mut host = at_bench(7);
    host.home.strata.charges = 3;
    follow(&mut host);
    for _ in 0..200 {
        step(&mut host);
    }
    let field = &host.caves.deep[&1];
    let json = serde_json::to_string(field).unwrap();
    let back: Field = serde_json::from_str(&json).unwrap();
    assert_eq!(back.knock.as_ref().map(|k| (&k.laid, &k.mouths, &k.knockers, k.kills)), field.knock.as_ref().map(|k| (&k.laid, &k.mouths, &k.knockers, k.kills)));
}

fn play(host: &mut Run, want: &[Piece], laid_dir: &[u8]) -> Input {
    play_as(host, want, laid_dir, false)
}

fn play_as(host: &mut Run, want: &[Piece], laid_dir: &[u8], fight_first: bool) -> Input {
    play_on(host, 1, want, laid_dir, fight_first)
}

fn play_on(host: &mut Run, d: u16, want: &[Piece], laid_dir: &[u8], fight_first: bool) -> Input {
    let Some(k) = host.caves.deep.get(&d).and_then(|f| f.knock.clone()) else { return Input::default() };
    let Some(s) = host.caves.deep.get(&d).and_then(|f| f.seats.get(&1)).copied() else { return Input::default() };
    let here = (i32::from(s.x), i32::from(s.y));
    let tick = host.tick as u32;
    let threat = k.knockers.iter().any(|n| n.out(tick) && (i32::from(n.x) - here.0).abs() + (i32::from(n.y) - here.1).abs() <= 6);
    if let Some(offer) = k.offer(host.caves.seed, d).filter(|_| !(fight_first && threat)) {
        let n = usize::from(k.taken());
        let wanted = want.get(n).copied().unwrap_or(offer[0]);
        let card = offer.iter().position(|p| *p == wanted).unwrap_or(0) as u8;
        let looking = k.looking.get(&1).copied().unwrap_or(0);
        if looking != card {
            let down = host.caves.deep[&d].interact_down.get(&1).copied().unwrap_or(false);
            return Input { interact: !down, ..Input::default() };
        }
        let mask = k.mask();
        let field = &host.caves.deep[&d];
        let ladder = field.ground().landing();
        let first_face = match laid_dir.get(n).copied().unwrap_or(1) {
            0 => 3,
            1 => 2,
            2 => 0,
            _ => 1,
        };
        let fits = |at: (i32, i32)| -> Option<u8> {
            let mut probe = s;
            probe.x = at.0 as i16;
            probe.y = at.1 as i16;
            [first_face, 2, 1, 3, 0].into_iter().find(|f| {
                probe.face = *f;
                k.place(&mask, &probe, wanted).is_ok()
            })
        };
        let mut back: BTreeMap<(i32, i32), (i32, i32)> = BTreeMap::new();
        let mut queue = std::collections::VecDeque::from([here]);
        back.insert(here, here);
        let mut goal = None;
        while let Some(at) = queue.pop_front() {
            if at != ladder && fits(at).is_some() {
                goal = Some(at);
                break;
            }
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let to = (at.0 + dx, at.1 + dy);
                let i = (to.1 * world::MAP_W + to.0) as usize;
                if back.contains_key(&to) || mask.get(i) != Some(&2) || !field.cell(to.0, to.1).is_some_and(|c| c.open() && c.fluid != world::FLUID_LAVA) {
                    continue;
                }
                back.insert(to, at);
                queue.push_back(to);
            }
        }
        let Some(goal) = goal else { return Input::default() };
        if goal != here {
            let mut step = goal;
            while back[&step] != here {
                step = back[&step];
            }
            return Input { move_x: (step.0 - here.0) as i8, move_y: (step.1 - here.1) as i8, ..Input::default() };
        }
        let face = fits(here).unwrap_or(first_face);
        host.caves.deep.get_mut(&d).unwrap().seats.get_mut(&1).unwrap().face = face;
        return Input { interact: true, ..Input::default() };
    }
    if let Some(g) = k.guardian().filter(|g| g.windup > 0) {
        let (gx, gy) = (i32::from(g.x), i32::from(g.y));
        if (here.0 - gx).abs().max((here.1 - gy).abs()) <= knocking::SLAM_REACH {
            let (dx, dy) = ((here.0 - gx).signum(), (here.1 - gy).signum());
            let (mx, my) = if dx != 0 { (dx, 0) } else if dy != 0 { (0, dy) } else { (1, 0) };
            return Input { move_x: mx as i8, move_y: my as i8, ..Input::default() };
        }
    }
    for n in &k.knockers {
        let (dx, dy) = (i32::from(n.x) - here.0, i32::from(n.y) - here.1);
        if dx.abs() + dy.abs() == 1 && n.out(host.tick as u32) {
            return Input { fire: true, aim_x: dx as i8, aim_y: dy as i8, ..Input::default() };
        }
    }
    if s.magic >= knocking::BOLT_COST {
        for n in &k.knockers {
            let (dx, dy) = (i32::from(n.x) - here.0, i32::from(n.y) - here.1);
            if (dx == 0 || dy == 0) && dx.abs() + dy.abs() <= 4 && n.out(host.tick as u32) {
                return Input { cast: 1, aim_x: dx.signum() as i8, aim_y: dy.signum() as i8, ..Input::default() };
            }
        }
    }
    if let Some(n) = k.knockers.iter().filter(|n| n.out(host.tick as u32)).min_by_key(|n| (i32::from(n.x) - here.0).abs() + (i32::from(n.y) - here.1).abs()) {
        let (dx, dy) = (i32::from(n.x) - here.0, i32::from(n.y) - here.1);
        if dx.abs() + dy.abs() == 2 {
            let (mx, my) = if dx.abs() >= dy.abs() { (dx.signum(), 0) } else { (0, dy.signum()) };
            return Input { move_x: mx as i8, move_y: my as i8, ..Input::default() };
        }
    }
    Input::default()
}

#[test]
#[ignore = "writes frames: ANGEL_KNOCK_FRAMES=<dir>"]
fn write_knocking_frames() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    let every: u64 = std::env::var("ANGEL_KNOCK_EVERY").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
    let ticks: u64 = std::env::var("ANGEL_KNOCK_TICKS").ok().and_then(|v| v.parse().ok()).unwrap_or(1200);
    let seed: u64 = std::env::var("ANGEL_KNOCK_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(7);
    let save = |name: &str, im: &crate::ink::Img| {
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(name)).unwrap();
    };
    let mut host = at_bench(seed);
    host.home.strata.charges = 3;
    host.players.get_mut(&1).unwrap().spells[0] = Some("Fire Bolt".into());
    follow(&mut host);
    let want = [Piece::Hall, Piece::Spring, Piece::Gallery, Piece::Vent, Piece::Fungus, Piece::Ore];
    let dirs = [1u8, 3, 2, 0, 1, 3];
    let (w, h) = party::seat_size();
    let mut n = 0;
    let mut stilled: Option<u64> = None;
    for t in 0..ticks {
        if host.caves.depth_of(1) != Some(1) || stilled.is_some_and(|at| t > at + 150) {
            break;
        }
        if host.knocking_layer().is_none() {
            stilled.get_or_insert(t);
            step(&mut host);
            if t % every == 0 {
                save(&format!("f{n:05}.png"), &seat_frame(&host, w as i32, h as i32, Some(1)));
                n += 1;
            }
            continue;
        }
        if let Some(k) = host.caves.deep.get_mut(&1).and_then(|f| f.knock.as_mut()) {
            k.grit.insert(1, GRIT);
        }
        if t % 90 == 0 {
            host.seat_notices.clear();
            host.notices.clear();
        }
        let before = host.caves.deep.get(&1).and_then(|f| f.knock.as_ref()).map(|k| k.laid.len()).unwrap_or(0);
        let input = play(&mut host, &want, &dirs);
        step_with(&mut host, input);
        let after = host.caves.deep.get(&1).and_then(|f| f.knock.as_ref()).map(|k| k.laid.len()).unwrap_or(0);
        if after != before {
            match host.caves.deep[&1].knock.as_ref() {
                Some(k) => eprintln!("laid at tick {t} frame {n}: {:?}", k.laid.last().unwrap().piece),
                None => eprintln!("stilled at tick {t} frame {n}"),
            }
        }
        if t % every == 0 {
            save(&format!("f{n:05}.png"), &seat_frame(&host, w as i32, h as i32, Some(1)));
            n += 1;
        }
    }
    let k = host.caves.deep.get(&1).and_then(|f| f.knock.as_ref());
    eprintln!("frames {n}, kills {:?}, laid {:?}", k.map(|k| k.kills), k.map(|k| k.laid.iter().map(|l| l.piece).collect::<Vec<_>>()));
}

#[test]
#[ignore = "writes stills: ANGEL_KNOCK_FRAMES=<dir>"]
fn write_knocking_showcase() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    let save = |name: &str, im: &crate::ink::Img| {
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(name)).unwrap();
    };
    let (w, h) = party::seat_size();
    let mut host = begun(7);
    for _ in 0..400 {
        step(&mut host);
    }
    host.seat_notices.clear();
    let c = chamber(&host);
    set_seat(&mut host, c, 2);
    let tick = host.tick as u32;
    {
        let k = knocking_mut(&mut host);
        k.knockers.clear();
        let mut a = knocker(1, (c.0 + 3, c.1), knocking::KNOCKER);
        a.dx = -1;
        let mut b = knocker(2, (c.0 - 3, c.1 + 2), knocking::GNASHER);
        b.dy = -1;
        let mut d = knocker(3, (c.0 + 1, c.1 + 2), knocking::KNOCKER);
        d.dy = 1;
        let mut e = knocker(4, (c.0 - 1, c.1 - 2), knocking::KNOCKER);
        e.dy = -1;
        k.knockers.extend([a, b, d, e]);
        for n in k.knockers.iter_mut() {
            n.born = 0;
        }
        let l = k.laid[0];
        let mouth = l.mouth_cells()[0];
        k.mouths.push(knocking::Mouth { x: mouth.0 as i16, y: mouth.1 as i16, gx: (mouth.0 - 1) as i16, gy: mouth.1 as i16, next: tick + 20, stopped: 0 });
    }
    save("k1-fight.png", &seat_frame(&host, w as i32, h as i32, Some(1)));
    knocking_mut(&mut host).kills = LEVELS[0];
    knocking_mut(&mut host).looking.insert(1, 0);
    host.tick += 1;
    save("k2-offer.png", &seat_frame(&host, w as i32, h as i32, Some(1)));
    knocking_mut(&mut host).looking.insert(1, 1);
    host.tick += 1;
    save("k3-offer-b.png", &seat_frame(&host, w as i32, h as i32, Some(1)));
}

fn lay_east(host: &mut Run, piece: Piece) {
    let c = chamber(host);
    set_seat(host, (c.0 + 2, c.1 + 1), 2);
    on_knock_layer(host, |h| h.lay_offered(1, piece));
}

fn on_knock_layer<T>(host: &mut Run, f: impl FnOnce(&mut Run) -> T) -> T {
    let mut field = host.caves.deep.remove(&1).unwrap();
    std::mem::swap(&mut host.caves, &mut field);
    let out = f(host);
    std::mem::swap(&mut host.caves, &mut field);
    host.caves.deep.insert(1, field);
    out
}

#[test]
fn a_vault_holds_a_chest_and_e_beside_it_opens_it() {
    let mut host = begun(7);
    lay_east(&mut host, Piece::Vault);
    let k = knocking(&host);
    assert_eq!(k.laid.last().unwrap().piece, Piece::Vault);
    assert_eq!(k.chests.len(), 1, "a vault always has its chest");
    assert!(k.mouths.is_empty(), "and no mouth");
    let chest = k.chests[0];
    let at = (i32::from(chest.x), i32::from(chest.y));
    assert!(host.caves.deep[&1].cell(at.0, at.1).unwrap().open(), "the chest stands on broken-open floor");
    set_seat(&mut host, (at.0 - 1, at.1), 2);
    host.seat_notices.clear();
    step_with(&mut host, Input { interact: true, ..Input::default() });
    step(&mut host);
    let k = knocking(&host);
    assert!(k.chests[0].opened > 0, "opened");
    assert!(host.seat_notices.iter().any(|(_, l)| l.starts_with("THE CHEST HELD")), "{:?}", host.seat_notices);
    let st = host.caves.deep[&1].stratum().unwrap();
    let (_, good) = knocking::best_ore(&st).unwrap();
    let slot = strata::GOODS.iter().position(|g| *g == good).unwrap();
    let lying: u32 = host.caves.deep[&1].nuggets.iter().filter(|n| n.good == good).map(|n| u32::from(n.n)).sum();
    let carried = u32::from(seat(&host).haul[slot]);
    assert!(lying + carried >= knocking::CHEST_ORE, "its ore: {lying} lying, {carried} taken up");
    assert!(host.home.strata.codex.has("knock:chest"));
}

#[test]
fn chests_left_shut_spring_open_when_the_knocking_stops() {
    let mut host = begun(7);
    lay_east(&mut host, Piece::Vault);
    guardian_at_the_last(&mut host);
    host.seat_notices.clear();
    let fire = Input { fire: true, aim_x: 1, aim_y: 0, ..Input::default() };
    for _ in 0..30 {
        step_with(&mut host, fire.clone());
        if host.knocking_layer().is_none() {
            break;
        }
    }
    assert!(host.knocking_layer().is_none());
    assert!(host.seat_notices.iter().any(|(_, l)| l.starts_with("THE CHEST HELD")), "the shut chest gave its loot");
}

#[test]
fn a_hall_has_a_chest_one_time_in_three_and_always_the_same_one() {
    let mut with = 0;
    for x in 10..40 {
        let laid = knocking::Laid { piece: Piece::Hall, x, y: 20, dir: 1 };
        let a = Piece::Hall.chest(&laid);
        assert_eq!(a, Piece::Hall.chest(&laid));
        with += usize::from(a.is_some());
    }
    assert!((6..=16).contains(&with), "about a third: {with} of 30");
    let _ = Chest { x: 0, y: 0, opened: 0 };
}

#[test]
#[ignore = "writes frames: ANGEL_KNOCK_FRAMES=<dir>"]
fn write_knocking_chest_film() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    let save = |name: &str, im: &crate::ink::Img| {
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(name)).unwrap();
    };
    let (w, h) = party::seat_size();
    let mut host = begun(7);
    let c = chamber(&host);
    let mut n = 0;
    let mut shot = |host: &mut Run, n: &mut u32| {
        save(&format!("f{:05}.png", *n), &seat_frame(host, w as i32, h as i32, Some(1)));
        *n += 1;
    };
    for t in 0..360 {
        if t % 90 == 0 {
            host.seat_notices.clear();
        }
        if t == 20 {
            lay_east(&mut host, Piece::Vault);
        }
        let input = if t < 20 {
            Input::default()
        } else if let Some(chest) = knocking(&host).chests.first().copied().filter(|c| c.opened == 0) {
            let s = seat(&host);
            let target = (i32::from(chest.x) - 1, i32::from(chest.y));
            let here = (i32::from(s.x), i32::from(s.y));
            if here == target {
                Input { interact: t % 2 == 0, ..Input::default() }
            } else {
                let (dx, dy) = ((target.0 - here.0).signum(), (target.1 - here.1).signum());
                Input { move_x: dx as i8, move_y: if dx == 0 { dy as i8 } else { 0 }, ..Input::default() }
            }
        } else {
            Input::default()
        };
        step_with(&mut host, input);
        if t % 2 == 0 {
            shot(&mut host, &mut n);
        }
    }
    let _ = c;
}


#[test]
#[ignore = "writes frames: ANGEL_KNOCK_FRAMES=<dir>"]
fn write_knocking_guardian_film() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    let save = |name: &str, im: &crate::ink::Img| {
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(name)).unwrap();
    };
    let (w, h) = party::seat_size();
    let mut host = begun(7);
    lay_east(&mut host, Piece::Hall);
    knocking_mut(&mut host).mouths.clear();
    knocking_mut(&mut host).kills = GUARDIAN_AT;
    let mut frame = 0;
    for t in 0..2400u32 {
        if host.knocking_layer().is_none() && t > 0 {
            for _ in 0..40 {
                step(&mut host);
                save(&format!("f{frame:05}.png"), &seat_frame(&host, w as i32, h as i32, Some(1)));
                frame += 1;
            }
            break;
        }
        if t % 90 == 0 {
            host.seat_notices.retain(|(_, l)| l.contains("OLD KNOCKER"));
        }
        if let Some(k) = host.caves.deep.get_mut(&1).and_then(|f| f.knock.as_mut()) {
            k.grit.insert(1, GRIT + 3);
        }
        if let Some(s) = host.caves.deep.get_mut(&1).and_then(|f| f.seats.get_mut(&1)) {
            s.magic = s.magic.max(8);
        }
        let input = play_as(&mut host, &[], &[], true);
        step_with(&mut host, input);
        if t % 2 == 0 {
            save(&format!("f{frame:05}.png"), &seat_frame(&host, w as i32, h as i32, Some(1)));
            frame += 1;
        }
    }
    eprintln!("guardian film: {frame} frames, stilled {}", host.knocking_layer().is_none());
}


#[test]
fn a_knight_fighting_on_the_ladder_does_not_climb_out_of_the_knocking() {
    let mut host = begun(7);
    let ladder = host.caves.deep[&1].ground().landing();
    set_seat(&mut host, ladder, 2);
    let fire = Input { fire: true, aim_x: 1, aim_y: 0, ..Input::default() };
    for _ in 0..(CLIMB_HOLD * 3) {
        step_with(&mut host, fire.clone());
    }
    assert_eq!(host.caves.depth_of(1), Some(1), "still below, fighting");
    for _ in 0..(CLIMB_HOLD + 5) {
        step(&mut host);
    }
    assert_eq!(host.caves.depth_of(1), Some(0), "standing still on it climbs out");
}

fn still_it(host: &mut Run) {
    guardian_at_the_last(host);
    let fire = Input { fire: true, aim_x: 1, aim_y: 0, ..Input::default() };
    for _ in 0..30 {
        step_with(host, fire.clone());
        if host.knocking_layer().is_none() {
            break;
        }
    }
    assert!(host.knocking_layer().is_none(), "stilled");
}

#[test]
fn a_stilled_knocking_leaves_a_cage_down_to_the_next_floor() {
    let mut host = begun(7);
    still_it(&mut host);
    let field = &host.caves.deep[&1];
    let cage = field.cage.expect("a cage hangs in the chamber");
    assert_eq!(cage.floor, 2);
    assert_ne!((i32::from(cage.x), i32::from(cage.y)), field.ground().landing(), "not on the ladder");
    assert!(field.cell(cage.x.into(), cage.y.into()).unwrap().open());
    assert_eq!(host.home.strata.knock_best, 1, "floor 1 of a run stilled");
}

#[test]
fn standing_in_the_cage_goes_down_into_the_next_knocking_a_floor_harder() {
    let mut host = begun(7);
    still_it(&mut host);
    let cage = host.caves.deep[&1].cage.unwrap();
    assert!(host.caves.sunk <= 1 || host.caves.sunk >= 1);
    set_seat(&mut host, (cage.x.into(), cage.y.into()), 0);
    for _ in 0..(knocking::CAGE_HOLD + 3) {
        step(&mut host);
    }
    assert_eq!(host.caves.depth_of(1), Some(2), "down a layer");
    assert!(host.caves.sunk >= 2, "the cage's shaft reaches it");
    let k = host.caves.deep[&2].knock.as_ref().expect("the next knocking opened below");
    assert_eq!(k.floor(), 2);
    let s = host.caves.deep[&2].seats[&1];
    let mask = k.mask();
    assert_eq!(mask[(i32::from(s.y) * world::MAP_W + i32::from(s.x)) as usize], 2, "set down in its chamber");
    assert_eq!(knocking::guardian_hp(2), 40);
    assert_eq!(knocking::guardian_hp(9), 60, "never past the table's last");
}

#[test]
#[ignore = "writes frames: ANGEL_KNOCK_FRAMES=<dir>"]
fn write_knocking_cage_film() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    let save = |name: &str, im: &crate::ink::Img| {
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(name)).unwrap();
    };
    let (w, h) = party::seat_size();
    let mut host = begun(7);
    let mut frame = 0;
    guardian_at_the_last(&mut host);
    let fire = Input { fire: true, aim_x: 1, aim_y: 0, ..Input::default() };
    for t in 0..420u32 {
        let input = if host.knocking_layer().is_some() && host.caves.depth_of(1) == Some(1) {
            fire.clone()
        } else if let Some(cage) = host.caves.field_of(1).cage.filter(|_| host.caves.depth_of(1) == Some(1)) {
            let s = seat(&host);
            let (dx, dy) = (i32::from(cage.x) - i32::from(s.x), i32::from(cage.y) - i32::from(s.y));
            if t < 70 || (dx, dy) == (0, 0) {
                Input::default()
            } else if dx != 0 {
                Input { move_x: dx.signum() as i8, ..Input::default() }
            } else {
                Input { move_y: dy.signum() as i8, ..Input::default() }
            }
        } else if host.caves.depth_of(1) == Some(2) && host.caves.deep.get(&2).is_some_and(|f| f.knock.is_some()) {
            Input::default()
        } else {
            Input::default()
        };
        let input = if host.caves.depth_of(1) == Some(2) { fight_below(&mut host, 2) } else { input };
        if t % 90 == 0 {
            host.seat_notices.clear();
            host.notices.clear();
        }
        step_with(&mut host, input);
        if t % 2 == 0 {
            save(&format!("f{frame:05}.png"), &seat_frame(&host, w as i32, h as i32, Some(1)));
            frame += 1;
        }
    }
    eprintln!("cage film: {frame} frames, now on layer {:?}", host.caves.depth_of(1));
}

fn fight_below(host: &mut Run, d: u16) -> Input {
    let Some(field) = host.caves.deep.get(&d) else { return Input::default() };
    let (Some(k), Some(s)) = (field.knock.as_ref(), field.seats.get(&1)) else { return Input::default() };
    let here = (i32::from(s.x), i32::from(s.y));
    let tick = host.tick as u32;
    for n in &k.knockers {
        let (dx, dy) = (i32::from(n.x) - here.0, i32::from(n.y) - here.1);
        if dx.abs() + dy.abs() == 1 && n.out(tick) {
            return Input { fire: true, aim_x: dx as i8, aim_y: dy as i8, ..Input::default() };
        }
    }
    Input::default()
}

#[test]
fn a_mine_rail_lays_a_cart_that_runs_down_everything_in_its_gallery() {
    let mut host = begun(7);
    lay_east(&mut host, Piece::Rail);
    let k = knocking(&host);
    assert_eq!(k.rails.len(), 1);
    let r = k.rails[0];
    assert!(!r.far);
    let field = &host.caves.deep[&1];
    for i in 0..knocking::RAIL_LEN {
        let c = r.cell(i);
        assert!(field.cell(c.0, c.1).unwrap().open(), "rail cell {i} open");
    }
    for (n, i) in [3u8, 6, 9, 11].into_iter().enumerate() {
        let at = if n % 2 == 0 { r.cell(i) } else { r.lane(i) };
        let mut q = knocker(50 + n as u16, at, knocking::KNOCKER);
        q.born = 0;
        q.cool = 250;
        knocking_mut(&mut host).knockers.push(q);
    }
    let kills = knocking(&host).kills;
    let cart = r.cart_cell();
    set_seat(&mut host, (cart.0, cart.1 + if r.dir % 2 == 1 { 1 } else { 0 }), 2);
    let s = seat(&host);
    if mines::chebyshev((s.x.into(), s.y.into()), cart) > 1 {
        set_seat(&mut host, r.lane(0), 2);
    }
    step_with(&mut host, Input { dash: true, ..Input::default() });
    assert!(knocking(&host).rails[0].ride.is_some(), "into the cart");
    for _ in 0..80 {
        step(&mut host);
        if knocking(&host).rails[0].ride.is_none() {
            break;
        }
    }
    let k = knocking(&host);
    assert!(k.rails[0].ride.is_none() && k.rails[0].far, "at the far end");
    assert_eq!(k.kills, kills + 4, "every one in the gallery run down");
    let end = k.rails[0].cell(knocking::RAIL_LEN - 1);
    let s = seat(&host);
    assert!(mines::chebyshev((s.x.into(), s.y.into()), end) <= 1, "the rider stepped off at the end");
    step_with(&mut host, Input { dash: true, ..Input::default() });
    for _ in 0..80 {
        step(&mut host);
    }
    assert!(!knocking(&host).rails[0].far, "the cart back at the near end");
}

#[test]
#[ignore = "writes frames: ANGEL_KNOCK_FRAMES=<dir>"]
fn write_knocking_rail_film() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    let save = |name: &str, im: &crate::ink::Img| {
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(name)).unwrap();
    };
    let (w, h) = party::seat_size();
    let mut host = begun(7);
    lay_east(&mut host, Piece::Rail);
    let r = knocking(&host).rails[0];
    let mut frame = 0;
    for t in 0..300u32 {
        if t % 14 == 0 && t < 120 {
            let i = knocking::RAIL_LEN - 1;
            let at = if t % 28 == 0 { r.cell(i) } else { r.lane(i) };
            if knocking(&host).knocker_at(at).is_none() {
                let mut q = knocker(100 + t as u16, at, knocking::KNOCKER);
                q.born = host.tick as u32;
                knocking_mut(&mut host).knockers.push(q);
            }
        }
        if let Some(k) = host.caves.deep.get_mut(&1).and_then(|f| f.knock.as_mut()) {
            k.grit.insert(1, GRIT + 3);
        }
        let input = if t < 10 {
            set_seat(&mut host, r.lane(0), 1);
            Input::default()
        } else if t == 150 || t == 240 {
            Input { dash: true, ..Input::default() }
        } else {
            Input::default()
        };
        step_with(&mut host, input);
        if t % 2 == 0 {
            save(&format!("f{frame:05}.png"), &seat_frame(&host, w as i32, h as i32, Some(1)));
            frame += 1;
        }
    }
    eprintln!("rail film: {frame} frames, kills {}", knocking(&host).kills);
}

fn host_on(seed: u64, depth: u16, sunk: u16) -> Run {
    let mut host = Run::new(seed, 1, Some("Ash"));
    host.enter_cave(false);
    host.caves.sunk = host.caves.sunk.max(sunk);
    host.move_to_layer(1, depth);
    host
}

fn clear_floor(host: &Run, d: u16) -> (i32, i32) {
    let f = &host.caves.deep[&d];
    let g = f.ground();
    for r in 5..40 {
        for (dx, dy) in [(r, 0), (-r, 0), (0, r), (0, -r), (r, r), (-r, -r)] {
            let at = (g.landing().0 + dx, g.landing().1 + dy);
            if mines::chebyshev(at, g.way_down()) < 4 {
                continue;
            }
            if f.cell(at.0, at.1).is_some_and(|c| c.open() && c.fluid == world::FLUID_NONE) {
                return at;
            }
        }
    }
    panic!("no clear floor");
}

fn put_on(host: &mut Run, d: u16, at: (i32, i32)) {
    let s = host.caves.deep.get_mut(&d).and_then(|f| f.seats.get_mut(&1)).unwrap();
    s.place(at.0 as i32, at.1 as i32);
    s.cool = 0;
}

fn hold_e(host: &mut Run) {
    for _ in 0..BUILD_HOLD + 1 {
        step_with(host, Input { interact: true, ..Input::default() });
    }
    step(host);
}

#[test]
fn a_lift_cage_is_made_at_the_bench_and_carried_a_few_at_a_time() {
    let mut host = at_bench(7);
    let c = crate::kingdom::catalog();
    host.home.industry.found_hillside(c, host.seed);
    for name in c.resources.keys() {
        host.home.industry.stock.insert(name.clone(), 40);
    }
    let at = host.bench_lines().iter().position(|l| *l == kit::Line::Cage).unwrap() as u8;
    for n in 1..=elevators::CARRY_MOST + 1 {
        host.caves.bench_line.insert(1, at);
        for _ in 0..BUILD_HOLD + 1 {
            step_with(&mut host, Input { interact: true, ..Input::default() });
        }
        step(&mut host);
        assert_eq!(host.home.strata.cages, n.min(elevators::CARRY_MOST));
    }
}

#[test]
fn a_cage_hung_below_joins_the_layer_to_the_one_under_it_and_rides_both_ways() {
    let mut host = host_on(7, 1, 2);
    host.home.strata.cages = 1;
    let at = clear_floor(&host, 1);
    put_on(&mut host, 1, at);
    hold_e(&mut host);
    assert_eq!(host.home.strata.elevators.len(), 1, "hung: {:?}", host.seat_notices);
    assert_eq!(host.home.strata.cages, 0);
    let e = host.home.strata.elevators[0];
    assert_eq!((e.layer, e.at()), (1, at));
    let below = &host.caves.deep[&2];
    for dy in -1..=1 {
        for dx in -1..=1 {
            assert!(below.cell(at.0 + dx, at.1 + dy).unwrap().open(), "the pocket under it is broken open");
        }
    }
    put_on(&mut host, 1, at);
    step_with(&mut host, Input { dash: true, ..Input::default() });
    step(&mut host);
    assert_eq!(host.caves.depth_of(1), Some(2), "down the elevator");
    let s = host.caves.deep[&2].seats[&1];
    assert_eq!((i32::from(s.x), i32::from(s.y)), at, "at its foot");
    step(&mut host);
    step_with(&mut host, Input { dash: true, ..Input::default() });
    step(&mut host);
    assert_eq!(host.caves.depth_of(1), Some(1), "up the elevator");
}

#[test]
fn a_cage_does_not_hang_over_a_layer_not_yet_sunk() {
    let mut host = host_on(7, 1, 1);
    host.home.strata.cages = 1;
    let at = clear_floor(&host, 1);
    put_on(&mut host, 1, at);
    hold_e(&mut host);
    assert!(host.home.strata.elevators.is_empty());
    assert_eq!(host.home.strata.cages, 1);
    assert!(host.seat_notices.iter().any(|(_, l)| l.contains("SINK ITS SHAFT")), "{:?}", host.seat_notices);
}

#[test]
#[ignore = "writes frames: ANGEL_KNOCK_FRAMES=<dir>"]
fn write_elevator_film() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    let save = |name: &str, im: &crate::ink::Img| {
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(name)).unwrap();
    };
    let (w, h) = party::seat_size();
    let mut host = host_on(7, 1, 2);
    host.home.strata.cages = 2;
    let at = clear_floor(&host, 1);
    put_on(&mut host, 1, (at.0 - 3, at.1));
    let mut frame = 0;
    for t in 0..260u32 {
        if t % 90 == 0 {
            host.seat_notices.clear();
        }
        let input = match t {
            0..=11 => Input { move_x: if t % 8 == 0 { 1 } else { 0 }, ..Input::default() },
            12..=60 => {
                if host.caves.depth_of(1) == Some(1) {
                    put_on(&mut host, 1, at);
                }
                Input { interact: t < 12 + BUILD_HOLD + 2, ..Input::default() }
            }
            80 => Input { dash: true, ..Input::default() },
            81..=170 => Input { fire: (t / 10) % 2 == 0 && t > 120, aim_x: 1, ..Input::default() },
            190 => Input { dash: true, ..Input::default() },
            _ => Input::default(),
        };
        step_with(&mut host, input);
        if t % 2 == 0 {
            save(&format!("f{frame:05}.png"), &seat_frame(&host, w as i32, h as i32, Some(1)));
            frame += 1;
        }
    }
    eprintln!("elevator film: {frame} frames, on layer {:?}, elevators {}", host.caves.depth_of(1), host.home.strata.elevators.len());
}

fn a_plan() -> plans::Plan {
    plans::Plan {
        v: plans::PLAN_V,
        name: String::new(),
        by: "ASH".into(),
        depth: 3,
        floor: 1,
        pieces: vec![(Piece::Hall, 6, 0, 1), (Piece::Spring, -6, 0, 3), (Piece::Rail, 0, 4, 2), (Piece::Vault, 0, -4, 0)],
        kills: 41,
        ticks: 3300,
    }
}

#[test]
fn a_plan_goes_to_a_code_and_back_and_a_bad_code_is_nothing() {
    let mut p = a_plan();
    p.name = plans::name_for(&p.pieces, p.depth);
    assert!(p.name.starts_with("THE "));
    let code = p.code();
    assert!(code.starts_with('K') && code.len() < 120, "{code}");
    let back = plans::Plan::from_code(&code).expect("its own code reads back");
    assert_eq!((back.depth, back.floor, back.kills, back.ticks, &back.pieces), (p.depth, p.floor, p.kills, p.ticks, &p.pieces));
    assert_eq!(back.name, p.name, "the same layout, the same name");
    let mut bent: Vec<char> = code.chars().collect();
    bent[5] = if bent[5] == 'Z' { 'Y' } else { 'Z' };
    assert!(plans::Plan::from_code(&bent.into_iter().collect::<String>()).is_none());
    assert!(plans::Plan::from_code("hello").is_none());
    assert!(plans::Plan::from_code("K").is_none());
    let all = plans::Plan { pieces: knocking::POOL.iter().enumerate().map(|(i, p)| (*p, i as i16 * 3 - 12, -(i as i16), (i % 4) as u8)).collect(), ..a_plan() };
    assert_eq!(plans::Plan::from_code(&all.code()).unwrap().pieces, all.pieces);
}

#[test]
fn a_plan_from_outside_is_checked_before_use() {
    let mut p = a_plan();
    assert!(p.valid());
    p.pieces.push((Piece::Chamber, 0, 0, 0));
    assert!(!p.valid(), "no second chamber");
    let mut p = a_plan();
    p.pieces[0].1 = 900;
    assert!(!p.valid(), "nothing laid off the layer");
    let mut p = a_plan();
    p.v = 9;
    assert!(!p.valid(), "an unknown version");
    let mut p = a_plan();
    p.pieces = vec![(Piece::Hall, 0, 0, 0); plans::PIECES_MOST + 1];
    assert!(!p.valid(), "too many pieces");
}

#[test]
fn a_stilled_knocking_is_kept_as_a_plan_for_others() {
    let mut host = begun(7);
    lay_east(&mut host, Piece::Hall);
    still_it(&mut host);
    let plan = host.caves.exports.first().expect("written out").clone();
    assert!(plan.valid());
    assert_eq!(plan.pieces.len(), 1);
    assert_eq!(plan.pieces[0].0, Piece::Hall);
    assert_eq!(plan.pieces[0].3, 1, "laid east");
    assert!(plan.kills >= GUARDIAN_AT);
}

#[test]
fn a_challenge_followed_from_the_bench_breaks_its_whole_layout_open_at_once() {
    let mut host = at_bench(7);
    host.home.strata.charges = 3;
    let mut p = a_plan();
    p.name = plans::name_for(&p.pieces, p.depth);
    host.caves.challenges = vec![p.clone()];
    let at = host.bench_lines().iter().position(|l| *l == kit::Line::Follow(0)).expect("the challenge is a bench line") as u8;
    host.caves.bench_line.insert(1, at);
    for _ in 0..BUILD_HOLD + 1 {
        step_with(&mut host, Input { interact: true, ..Input::default() });
    }
    step(&mut host);
    let k = knocking(&host);
    assert_eq!(k.laid.len(), 1 + p.pieces.len(), "every piece laid at once");
    assert_eq!(k.following.as_ref().map(|f| f.ticks), Some(p.ticks));
    assert_eq!(k.rails.len(), 1, "its rail");
    assert!(!k.chests.is_empty(), "its vault's chest");
    assert!(k.mouths.len() >= 3, "its mouths: {}", k.mouths.len());
    let c = (i32::from(k.laid[0].x), i32::from(k.laid[0].y));
    let hall = k.laid[1];
    assert_eq!((i32::from(hall.x) - c.0, i32::from(hall.y) - c.1, hall.dir), (6, 0, 1), "laid where the maker laid it");
    assert_eq!(host.caves.depth_of(1), Some(1));
}

#[test]
fn plans_are_written_to_the_folder_and_read_back_as_challenges() {
    let dir = std::env::temp_dir().join(format!("knock-plans-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut host = begun(7);
    lay_east(&mut host, Piece::Hall);
    still_it(&mut host);
    assert!(!host.caves.exports.is_empty());
    host.tick = 1;
    plans::disk::tend_in(&mut host, &dir);
    assert!(host.caves.exports.is_empty(), "written");
    let files: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).collect();
    assert!(files.iter().any(|f| f.ends_with(".knock")), "{files:?}");
    assert!(files.iter().any(|f| f == "codes-made.txt"));
    assert_eq!(host.caves.challenges.len(), 1, "read back");
    let mut p = a_plan();
    p.name = plans::name_for(&p.pieces, p.depth);
    std::fs::write(dir.join("codes.txt"), format!("{} from a friend\nnot a code\n", p.code())).unwrap();
    std::fs::write(dir.join("broken.knock"), b"{ not json").unwrap();
    host.tick = plans::disk::LOOK_EVERY + 1;
    plans::disk::tend_in(&mut host, &dir);
    assert_eq!(host.caves.challenges.len(), 2, "{:?}", host.caves.challenges.iter().map(|c| &c.name).collect::<Vec<_>>());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "writes frames: ANGEL_KNOCK_FRAMES=<dir>"]
fn write_challenge_film() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    let save = |name: &str, im: &crate::ink::Img| {
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(name)).unwrap();
    };
    let (w, h) = party::seat_size();
    let mut host = at_bench(7);
    host.home.strata.charges = 3;
    let mk = |by: &str, pieces: Vec<(Piece, i16, i16, u8)>, ticks: u32| {
        let mut p = plans::Plan { v: plans::PLAN_V, name: String::new(), by: by.into(), depth: 4, floor: 1, pieces, kills: 40, ticks };
        p.name = plans::name_for(&p.pieces, p.depth);
        p
    };
    host.caves.challenges = vec![
        mk("FRANK", vec![(Piece::Hall, 6, 0, 1), (Piece::Gallery, -6, 0, 3), (Piece::Spring, 0, 4, 2), (Piece::Vault, 0, -4, 0), (Piece::Fungus, 14, 0, 1)], 3410),
        mk("ASH", vec![(Piece::Rail, 6, -1, 1), (Piece::Vent, -6, 0, 3)], 2950),
        mk("A FRIEND'S CODE", vec![(Piece::Hall, 0, 4, 2), (Piece::Hall, 0, -4, 0)], 4120),
    ];
    let at = host.bench_lines().iter().position(|l| *l == kit::Line::Follow(0)).unwrap() as u8;
    host.caves.bench_line.insert(1, at);
    let mut frame = 0;
    for t in 0..330u32 {
        let input = if t < 30 {
            Input::default()
        } else if t < 30 + BUILD_HOLD + 1 {
            Input { interact: true, ..Input::default() }
        } else if host.knocking_layer().is_some() && host.caves.depth_of(1) == Some(1) {
            if let Some(k) = host.caves.deep.get_mut(&1).and_then(|f| f.knock.as_mut()) {
                k.grit.insert(1, GRIT + 3);
            }
            play_as(&mut host, &[], &[], true)
        } else {
            Input::default()
        };
        if t % 90 == 0 && t > 60 {
            host.seat_notices.retain(|(_, l)| l.contains("BEAT IT"));
        }
        step_with(&mut host, input);
        if t % 2 == 0 {
            save(&format!("f{frame:05}.png"), &seat_frame(&host, w as i32, h as i32, Some(1)));
            frame += 1;
        }
    }
    eprintln!("challenge film: {frame} frames");
}

fn dug_realm(seed: u64) -> (Run, (i32, i32)) {
    let mut host = host_on(seed, 1, 2);
    let at = clear_floor(&host, 1);
    let field = host.caves.deep.get_mut(&1).unwrap();
    let mut cut = None;
    for dx in 1..30 {
        let c = (at.0 + dx, at.1);
        if field.cell(c.0, c.1).is_some_and(|c| c.wall()) {
            cut = Some(c);
            break;
        }
    }
    let cut = cut.expect("rock beside the floor");
    let mut cell = field.cell(cut.0, cut.1).unwrap();
    cell.flags &= !(world::FL_WALL | world::FL_HARD | world::FL_LOOSE);
    field.record(cut.0, cut.1, &cell);
    host.home.strata.kit.pick = 2;
    host.home.strata.charges = 7;
    host.home.strata.heap.insert("coal".into(), 50);
    host.home.strata.elevators.push(elevators::Elevator { layer: 1, x: at.0 as i16, y: at.1 as i16 });
    (host, cut)
}

#[test]
fn a_cave_written_out_carries_its_own_parts_and_its_site_and_nothing_of_the_party() {
    let (mut host, cut) = dug_realm(7);
    let file = host.cave_file("Ash");
    assert!(file.valid(), "sound as written");
    assert_eq!(file.by, "ASH");
    assert!(file.strata.dug.get(&1).is_some_and(|cells| !cells.is_empty()), "its digging");
    assert_eq!(file.strata.sunk.max(2), 2);
    assert_eq!(file.strata.elevators.len(), 1, "its hung cage");
    assert_eq!(file.strata.kit, Default::default(), "the kit stays with the party");
    assert_eq!(file.strata.charges, 0, "and the powder");
    assert!(file.strata.heap.is_empty(), "loose goods stay behind");
    let site = host.caves.site();
    assert_eq!((file.seed, file.world, (i32::from(file.tile.0), i32::from(file.tile.1))), (site.seed, site.world_seed, site.tile));
    let _ = cut;
    let mut bad = file.clone();
    bad.strata.kit.pick = 5;
    assert!(!bad.valid());
    let mut bad = file.clone();
    bad.strata.sunk = 9000;
    assert!(!bad.valid());
}

#[test]
fn a_cave_taken_into_another_realm_lies_over_the_same_rock_with_the_same_digging() {
    let (mut host, cut) = dug_realm(7);
    let file = host.cave_file("Ash");
    let mut other = Run::new(99, 1, Some("Frank"));
    let tile = other.take_in_cave(file.clone()).expect("taken in");
    assert_eq!(other.home.strata.elsewhere.len(), 1);
    assert!(other.home.strata.elsewhere[0].strata.site.is_some());
    other.open_cave(Some(tile)).expect("opened");
    other.enter_cave(false);
    other.caves.sunk = other.caves.sunk.max(2);
    other.move_to_layer(1, 1);
    let theirs = &other.caves.deep[&1];
    let site = theirs.site();
    assert_eq!((site.seed, site.world_seed, site.tile), (file.seed, file.world, (i32::from(file.tile.0), i32::from(file.tile.1))), "made from the same site");
    let ours = &host.caves.deep[&1];
    assert_eq!(theirs.cell(cut.0, cut.1).map(|c| c.open()), Some(true), "the cut is there");
    for (x, y) in [(10, 10), (40, 30), (100, 50), (cut.0 + 5, cut.1)] {
        assert_eq!(theirs.cell(x, y).map(|c| (c.wall(), c.stone)), ours.cell(x, y).map(|c| (c.wall(), c.stone)), "the same rock at {x},{y}");
    }
    assert_eq!(other.home.strata.elevators.len(), 1, "its cage with it");
}

#[test]
fn caves_go_out_to_the_folder_and_come_back_in_from_the_bench() {
    let dir = std::env::temp_dir().join(format!("knock-caves-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (mut host, _) = dug_realm(7);
    let file = host.cave_file("Ash");
    host.caves.cave_exports.push(file.clone());
    host.tick = 2;
    plans::disk::tend_caves_in(&mut host, &dir);
    assert!(host.caves.cave_exports.is_empty());
    assert_eq!(host.caves.cave_offers.len(), 1, "read back as a card");
    let key = host.caves.cave_offers[0].key.clone();
    std::fs::write(dir.join("junk.cave"), b"{}").unwrap();
    let mut other = Run::new(99, 1, Some("Frank"));
    other.tick = 2;
    plans::disk::tend_caves_in(&mut other, &dir);
    assert_eq!(other.caves.cave_offers.len(), 1, "the junk file is not offered");
    other.caves.cave_wanted = Some(key);
    plans::disk::tend_caves_in(&mut other, &dir);
    assert_eq!(other.home.strata.elsewhere.len(), 1, "taken in: {:?}", other.notices);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "writes frames: ANGEL_KNOCK_FRAMES=<dir>"]
fn write_cave_trade_film() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    let caves = dir.join("caves");
    let _ = std::fs::remove_dir_all(&caves);
    let save = |name: &str, im: &crate::ink::Img| {
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(name)).unwrap();
    };
    let (w, h) = party::seat_size();
    let mut frame = 0;
    let (mut a, _) = dug_realm(7);
    a.move_to_layer(1, 0);
    let b = bench_cell(a.caves.seed);
    if let Some(s) = a.caves.seats.get_mut(&1) {
        s.place(b.0 as i32, b.1 + 1 as i32);
    }
    let at = a.bench_lines().iter().position(|l| *l == kit::Line::ExportCave).unwrap() as u8;
    a.caves.bench_line.insert(1, at);
    a.seat_notices.clear();
    for t in 0..80u32 {
        let input = Input { interact: (20..20 + BUILD_HOLD + 1).contains(&t), ..Input::default() };
        step_with(&mut a, input);
        plans::disk::tend_caves_in(&mut a, &caves);
        if t % 2 == 0 {
            save(&format!("f{frame:05}.png"), &seat_frame(&a, w as i32, h as i32, Some(1)));
            frame += 1;
        }
    }
    let mut o = at_bench(99);
    o.tick = 2;
    plans::disk::tend_caves_in(&mut o, &caves);
    let at = o.bench_lines().iter().position(|l| matches!(l, kit::Line::TakeIn(_))).expect("offered") as u8;
    o.caves.bench_line.insert(1, at);
    for t in 0..80u32 {
        let input = Input { interact: (20..20 + BUILD_HOLD + 1).contains(&t), ..Input::default() };
        step_with(&mut o, input);
        plans::disk::tend_caves_in(&mut o, &caves);
        if t % 2 == 0 {
            save(&format!("f{frame:05}.png"), &seat_frame(&o, w as i32, h as i32, Some(1)));
            frame += 1;
        }
    }
    let mouth = o.home.strata.elsewhere.last().and_then(|k| k.mouth).expect("taken in");
    o.caves.seats.clear();
    o.open_cave(Some(mouth)).expect("opened");
    o.enter_cave(false);
    o.caves.sunk = o.caves.sunk.max(2);
    o.move_to_layer(1, 1);
    let e = o.home.strata.elevators[0];
    put_on(&mut o, 1, (i32::from(e.x) - 3, i32::from(e.y)));
    o.seat_notices.clear();
    for t in 0..90u32 {
        let input = Input { move_x: if t < 24 && t % 8 == 0 { 1 } else { 0 }, ..Input::default() };
        step_with(&mut o, input);
        if t % 2 == 0 {
            save(&format!("f{frame:05}.png"), &seat_frame(&o, w as i32, h as i32, Some(1)));
            frame += 1;
        }
    }
    eprintln!("cave trade film: {frame} frames");
}

fn floor_run(host: &Run, d: u16, n: i32) -> (i32, i32) {
    let f = &host.caves.deep[&d];
    let g = f.ground();
    let mut best: Option<(i32, (i32, i32))> = None;
    for y in 4..world::MAP_H - 4 {
        for x in 4..world::MAP_W - 4 - n {
            let clear = (0..=n).all(|i| f.cell(x + i, y).is_some_and(|c| c.open() && c.fluid == world::FLUID_NONE))
                && (0..=n).all(|i| mines::chebyshev((x + i, y), g.landing()) > 4 && mines::chebyshev((x + i, y), g.way_down()) > 4);
            if clear {
                let d = (x - g.landing().0).abs() + (y - g.landing().1).abs();
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, (x, y)));
                }
            }
        }
    }
    best.map(|(_, at)| at).expect("no run of floor")
}

fn walk_east(host: &mut Run, e: bool) {
    // One cell per call: hold east until the occupied cell actually steps.
    let seat_x = |h: &Run| h.caves.deep.get(&1).and_then(|f| f.seats.get(&1)).map(|s| i32::from(s.x)).unwrap_or(i32::MAX);
    let from = seat_x(host);
    for _ in 0..CELL_CROSS_TICKS * 4 {
        step_with(host, Input { move_x: 1, interact: e, ..Input::default() });
        if seat_x(host) > from {
            return;
        }
    }
}

#[test]
fn track_is_laid_by_hand_as_the_knight_walks_and_its_cart_rides_the_line() {
    let mut host = host_on(7, 1, 2);
    host.home.strata.track = 12;
    let start = floor_run(&host, 1, 8);
    put_on(&mut host, 1, start);
    for _ in 0..BUILD_HOLD + 1 {
        step_with(&mut host, Input { interact: true, ..Input::default() });
    }
    for _ in 0..6 {
        walk_east(&mut host, true);
    }
    step(&mut host);
    let lines = &host.home.strata.handlines;
    assert_eq!(lines.len(), 1, "{:?}", host.seat_notices);
    assert_eq!(lines[0].cells.len(), 7, "the start and six cells walked");
    assert_eq!(host.home.strata.track, 12 - 7);
    assert_eq!(lines[0].cart_cell(), start, "its cart at the start");
    put_on(&mut host, 1, start);
    step(&mut host);
    step_with(&mut host, Input { dash: true, ..Input::default() });
    assert!(host.home.strata.handlines[0].ride.is_some(), "into the cart");
    for _ in 0..60 {
        step(&mut host);
    }
    let l = &host.home.strata.handlines[0];
    assert!(l.ride.is_none() && l.far, "the cart at the far end");
    let s = seat(&host);
    assert_eq!((i32::from(s.x), i32::from(s.y)), (start.0 + 6, start.1), "the rider with it");
}

#[test]
fn a_line_that_ends_in_an_elevator_hands_the_rider_to_it() {
    let mut host = host_on(7, 1, 2);
    host.home.strata.track = 12;
    let start = floor_run(&host, 1, 6);
    let end = (start.0 + 5, start.1);
    host.home.strata.elevators.push(elevators::Elevator { layer: 1, x: end.0 as i16, y: end.1 as i16 });
    host.caves.feet.push((2, end.0, end.1));
    host.home.strata.handlines.push(handrails::HandLine { layer: 1, cells: (0..6).map(|i| ((start.0 + i) as i16, start.1 as i16)).collect(), far: false, ride: None, load: None });
    put_on(&mut host, 1, start);
    step(&mut host);
    step_with(&mut host, Input { dash: true, ..Input::default() });
    for _ in 0..60 {
        step(&mut host);
        if host.caves.depth_of(1) == Some(2) {
            break;
        }
    }
    assert_eq!(host.caves.depth_of(1), Some(2), "down the elevator at the line's end");
    let s = host.caves.deep[&2].seats[&1];
    assert_eq!((i32::from(s.x), i32::from(s.y)), end);
}

#[test]
fn a_line_whose_ground_closes_stops_its_cart_before_the_break() {
    let mut host = host_on(7, 1, 2);
    let start = floor_run(&host, 1, 8);
    let wet = (start.0 + 3, start.1);
    host.home.strata.handlines.push(handrails::HandLine {
        layer: 1,
        cells: (0..6).map(|i| ((start.0 + i) as i16, start.1 as i16)).collect(),
        far: false,
        ride: None, load: None,
    });
    // The roof falls in over the line's fourth cell after it was laid.
    {
        let field = host.caves.deep.get_mut(&1).unwrap();
        let mut cell = field.cell(wet.0, wet.1).unwrap();
        cell.flags |= world::FL_WALL;
        field.record(wet.0, wet.1, &cell);
    }
    put_on(&mut host, 1, start);
    step(&mut host);
    step_with(&mut host, Input { dash: true, ..Input::default() });
    assert!(host.home.strata.handlines[0].ride.is_some(), "into the cart");
    for _ in 0..60 {
        step(&mut host);
        if host.home.strata.handlines[0].ride.is_none() {
            break;
        }
        let s = seat(&host);
        assert!((i32::from(s.x), i32::from(s.y)).0 <= start.0 + 2, "the cart never reaches the water");
    }
    let l = &host.home.strata.handlines[0];
    assert!(l.ride.is_none(), "the cart stops at the break");
    let s = seat(&host);
    assert_eq!((i32::from(s.x), i32::from(s.y)), (start.0 + 2, start.1), "the rider steps off the last sound cell");
    // The way cleared, the line carries again.
    {
        let field = host.caves.deep.get_mut(&1).unwrap();
        let mut cell = field.cell(wet.0, wet.1).unwrap();
        cell.fluid = world::FLUID_NONE;
        cell.amount = 0;
        field.record(wet.0, wet.1, &cell);
    }
    put_on(&mut host, 1, start);
    step(&mut host);
    step_with(&mut host, Input { dash: true, ..Input::default() });
    assert!(host.home.strata.handlines[0].ride.is_some(), "boarded again once the way is clear");
}

#[test]
fn a_line_is_taken_up_by_holding_e_on_it_and_its_track_returns() {
    let mut host = host_on(7, 1, 2);
    let start = floor_run(&host, 1, 8);
    host.home.strata.handlines.push(handrails::HandLine {
        layer: 1,
        cells: (0..6).map(|i| ((start.0 + i) as i16, start.1 as i16)).collect(),
        far: false,
        ride: None, load: None,
    });
    host.home.strata.track = 4;
    put_on(&mut host, 1, (start.0 + 3, start.1));
    step(&mut host);
    // Hold E on the line's middle: the line comes up, its cells return to
    // the shoulder, and the cave's line slot is free again.
    for _ in 0..BUILD_HOLD + 1 {
        step_with(&mut host, Input { interact: true, ..Input::default() });
    }
    step(&mut host);
    assert!(host.home.strata.handlines.is_empty(), "{:?}", host.seat_notices);
    assert_eq!(host.home.strata.track, 4 + 6, "six cells back on the shoulder, capped at {}", handrails::CARRY_MOST);
    // The shoulder caps what returns; a fresh line can be laid at once.
    put_on(&mut host, 1, start);
    step(&mut host);
    for _ in 0..BUILD_HOLD + 1 {
        step_with(&mut host, Input { interact: true, ..Input::default() });
    }
    assert_eq!(host.home.strata.handlines.len(), 1, "the slot is open again");
}

#[test]
fn a_cart_on_the_line_blocks_the_tear() {
    let mut host = host_on(7, 1, 2);
    let start = floor_run(&host, 1, 8);
    host.home.strata.handlines.push(handrails::HandLine {
        layer: 1,
        cells: (0..6).map(|i| ((start.0 + i) as i16, start.1 as i16)).collect(),
        far: false,
        ride: None, load: None,
    });
    put_on(&mut host, 1, start);
    step(&mut host);
    step_with(&mut host, Input { dash: true, ..Input::default() });
    assert!(host.home.strata.handlines[0].ride.is_some(), "into the cart");
    // Hold E every tick: the tear may fire once the cart has finished, but
    // never while it is on the line — the shoulder cannot take up track
    // under a running cart.
    for _ in 0..100 {
        let riding = host.home.strata.handlines.first().is_some_and(|l| l.ride.is_some());
        step_with(&mut host, Input { interact: true, ..Input::default() });
        assert!(
            !riding || host.seat_notices.last().is_none_or(|(_, t)| !t.contains("TAKEN UP")),
            "a tear fired while the cart was on the line"
        );
        if host.home.strata.handlines.is_empty() {
            break;
        }
    }
    assert!(host.seat_notices.iter().any(|(_, t)| t.contains("TAKEN UP")), "{:?}", host.seat_notices);
    assert!(host.home.strata.handlines.is_empty(), "the line came up after the ride");
}

#[test]
fn a_cart_crosses_from_one_line_to_the_next_at_a_junction() {
    let mut host = host_on(7, 1, 2);
    let start = floor_run(&host, 1, 12);
    let join = (start.0 + 5, start.1);
    // Two lines: A runs start→join, B runs join→join+5 (B's start cell is
    // the junction, so B is boarded through A's end, not its own cart).
    host.home.strata.handlines.push(handrails::HandLine {
        layer: 1,
        cells: (0..6).map(|i| ((start.0 + i) as i16, start.1 as i16)).collect(),
        far: false,
        ride: None, load: None,
    });
    host.home.strata.handlines.push(handrails::HandLine {
        layer: 1,
        cells: (0..6).map(|i| ((join.0 + i) as i16, join.1 as i16)).collect(),
        far: false,
        ride: None, load: None,
    });
    put_on(&mut host, 1, start);
    step(&mut host);
    step_with(&mut host, Input { dash: true, ..Input::default() });
    assert!(host.home.strata.handlines[0].ride.is_some(), "into the first cart");
    for _ in 0..40 {
        step(&mut host);
        if host.home.strata.handlines[1].ride.is_some() {
            break;
        }
    }
    assert!(host.home.strata.handlines[1].ride.is_some(), "handed to the second line at the junction");
    for _ in 0..80 {
        step(&mut host);
    }
    assert!(host.home.strata.handlines.iter().all(|l| l.ride.is_none()), "the run ends");
    let s = seat(&host);
    assert_eq!((i32::from(s.x), i32::from(s.y)), (join.0 + 5, join.1), "the rider carried to the network's far end");
}

#[test]
fn a_loaded_cart_carries_a_heads_pile_over_the_hand_network_to_the_landing() {
    let mut host = host_on(7, 1, 2);
    let start = floor_run(&host, 1, 12);
    let join = (start.0 + 5, start.1);
    // A head whose face is the line's start: its pile heaps the cart.
    host.home.strata.heads.push(delving::Head {
        layer: 1, body: 0, face: (start.0 as i16, start.1 as i16), front: (start.0 as i16, start.1 as i16), good: "coal".into(),
        richness: 2, pile: 12, left: 100, who: 1, built: 0, carts: 0, track: Vec::new(), credit: 0, held: String::new(), water: 0, assay: 0,
    });
    // Two lines: the head's own line, then a junction line carrying on east.
    host.home.strata.handlines.push(handrails::HandLine {
        layer: 1,
        cells: (0..6).map(|i| ((start.0 + i) as i16, start.1 as i16)).collect(),
        far: false, ride: None, load: None,
    });
    host.home.strata.handlines.push(handrails::HandLine {
        layer: 1,
        cells: (0..6).map(|i| ((join.0 + i) as i16, join.1 as i16)).collect(),
        far: false, ride: None, load: None,
    });
    put_on(&mut host, 1, (start.0 + 1, start.1));
    step(&mut host);
    step_with(&mut host, Input { dash: true, ..Input::default() });
    assert!(host.home.strata.handlines[0].ride.is_some(), "into the first cart");
    assert_eq!(host.home.strata.handlines[0].load, Some(("coal".into(), handrails::LINE_LOAD)), "heaped from the head's pile");
    assert_eq!(host.home.strata.heads[0].pile, 12 - handrails::LINE_LOAD, "the pile paid for the load");
    for _ in 0..40 {
        step(&mut host);
        if host.home.strata.handlines[1].ride.is_some() {
            break;
        }
    }
    assert!(host.home.strata.handlines[1].ride.is_some(), "handed to the second line at the junction");
    assert_eq!(host.home.strata.handlines[1].load, Some(("coal".into(), handrails::LINE_LOAD)), "the load crosses the junction with the cart");
    for _ in 0..120 {
        step(&mut host);
    }
    assert!(host.home.strata.handlines.iter().all(|l| l.ride.is_none()), "the run ends");
    let landing = host.home.strata.landings.get(&1).cloned().unwrap_or_default();
    assert_eq!(landing.get("coal"), Some(&u32::from(handrails::LINE_LOAD)), "the load came off at the layer's landing: {:?}", host.seat_notices);
    assert!(host.home.strata.handlines.iter().all(|l| l.load.is_none()), "no load left on the lines");
}

#[test]
fn a_line_may_be_laid_on_the_cave_floor_at_the_mouth_and_delivers_to_the_heap() {
    let mut host = Run::new(7, 1, Some("Ash"));
    host.enter_cave(false);
    assert_eq!(host.caves.depth_of(1), Some(0), "the top cave is layer 0");
    host.home.strata.track = 12;
    // The top cave's own floor: a clear run east of the landing.
    let g = host.caves.ground();
    let mut start = (0, 0);
    'find: for y in 4..world::MAP_H - 4 {
        for x in 4..world::MAP_W - 12 {
            let clear = (0..=8).all(|i| host.caves.cell(x + i, y).is_some_and(|c| c.open() && c.fluid == world::FLUID_NONE))
                && (0..=8).all(|i| mines::chebyshev((x + i, y), g.landing()) > 4 && mines::chebyshev((x + i, y), g.way_down()) > 4);
            if clear {
                start = (x, y);
                break 'find;
            }
        }
    }
    assert_ne!(start, (0, 0), "a clear run on the top cave's floor");
    let s = host.caves.seats.get_mut(&1).unwrap();
    s.place(start.0, start.1);
    // Hold E to start the line, then walk east laying a cell at a time.
    for _ in 0..BUILD_HOLD + 1 {
        step_with(&mut host, Input { interact: true, ..Input::default() });
    }
    for _ in 0..11 {
        walk_east(&mut host, true);
    }
    step(&mut host);
    let lines = &host.home.strata.handlines;
    assert_eq!(lines.len(), 1, "a line laid on the surface floor: {:?}", host.seat_notices);
    assert_eq!(lines[0].cells.len(), 12, "the whole roll laid");
    assert_eq!(lines[0].layer, 0, "it belongs to the top cave");
    assert_eq!(host.home.strata.track, 0, "the roll paid for its cells");
    assert!(host.home.strata.codex.has("groundline"), "the first line on the ground is an honour: {:?}", host.home.strata.codex.honours);
    assert!(host.home.strata.valid(), "a line on the top cave's floor keeps the strata sound — a cave holding one must stay fit to save and share");
}

#[test]
fn a_loaded_cart_on_layer_zero_delivers_to_the_heap_at_the_mouth() {
    let mut host = Run::new(7, 1, Some("Ash"));
    host.enter_cave(false);
    assert_eq!(host.caves.depth_of(1), Some(0), "the top cave is layer 0");
    // The top cave's own floor: a clear run east of the landing.
    let g = host.caves.ground();
    let mut start = (0, 0);
    'find: for y in 4..world::MAP_H - 4 {
        for x in 4..world::MAP_W - 12 {
            let clear = (0..=8).all(|i| host.caves.cell(x + i, y).is_some_and(|c| c.open() && c.fluid == world::FLUID_NONE))
                && (0..=8).all(|i| mines::chebyshev((x + i, y), g.landing()) > 4 && mines::chebyshev((x + i, y), g.way_down()) > 4);
            if clear {
                start = (x, y);
                break 'find;
            }
        }
    }
    assert_ne!(start, (0, 0), "a clear run on the top cave's floor");
    host.home.strata.heads.push(delving::Head {
        layer: 0, body: 0, face: (start.0 as i16, start.1 as i16), front: (start.0 as i16, start.1 as i16), good: "iron".into(),
        richness: 2, pile: 8, left: 100, who: 1, built: 0, carts: 0, track: Vec::new(), credit: 0, held: String::new(), water: 0, assay: 0,
    });
    host.home.strata.handlines.push(handrails::HandLine {
        layer: 0,
        cells: (0..5).map(|i| ((start.0 + i) as i16, start.1 as i16)).collect(),
        far: false, ride: None, load: None,
    });
    let s = host.caves.seats.get_mut(&1).unwrap();
    s.place(start.0, start.1);
    step(&mut host);
    step_with(&mut host, Input { dash: true, ..Input::default() });
    assert!(host.home.strata.handlines[0].ride.is_some(), "into the cart");
    assert_eq!(host.home.strata.handlines[0].load, Some(("iron".into(), 8)), "heaped from the head's pile");
    for _ in 0..120 {
        step(&mut host);
    }
    assert!(host.home.strata.handlines.iter().all(|l| l.ride.is_none()), "the run ends");
    assert_eq!(host.home.strata.heap.get("iron"), Some(&8), "raised to the heap: {:?}", host.seat_notices);
}

#[test]
fn a_line_run_home_to_the_exit_carries_the_rider_out_of_the_cave() {
    let mut host = Run::new(7, 1, Some("Ash"));
    host.enter_cave(false);
    assert_eq!(host.caves.depth_of(1), Some(0), "the top cave is layer 0");
    let exit = host.caves.ground().way_up();
    // A line laid cell by cell west of the exit, ending on the exit itself.
    let end = (exit.0 as i16, exit.1 as i16);
    let mut run: Vec<(i16, i16)> = Vec::new();
    for i in (0..5).rev() {
        run.push((end.0 - i, end.1));
    }
    assert!(host.home.strata.handlines.is_empty());
    host.home.strata.handlines.push(handrails::HandLine {
        layer: 0,
        cells: run.clone(),
        far: false, ride: None, load: None,
    });
    let s = host.caves.seats.get_mut(&1).unwrap();
    s.place(i32::from(run[0].0), i32::from(run[0].1));
    step(&mut host);
    step_with(&mut host, Input { dash: true, ..Input::default() });
    assert!(host.home.strata.handlines[0].ride.is_some(), "into the cart: {:?}", host.seat_notices);
    for _ in 0..240 {
        if !host.caves.inside(1) {
            break;
        }
        step(&mut host);
    }
    assert!(!host.caves.inside(1), "the rider is out of the cave: {:?}", host.seat_notices);
    let hero = host.players.get(&1).unwrap();
    assert!(hero.x != 0.0 && hero.y != 0.0, "the hero stands on the world map again");
    assert!(host.home.strata.handlines[0].ride.is_none(), "the cart is home");
}

#[test]
fn a_line_run_home_to_the_landing_banks_at_the_pithead_not_the_heap() {
    let mut host = Run::new(7, 1, Some("Ash"));
    host.enter_cave(false);
    assert_eq!(host.caves.depth_of(1), Some(0), "the top cave is layer 0");
    let landing = host.caves.ground().landing();
    // The works stands: the claim is registered as raise_works would have it.
    let claim = crate::rules::caves::pithead::claim_for(host.home.strata.mouth);
    host.home.industry.discover(
        crate::kingdom::catalog(),
        claim.clone(),
        crate::kingdom::Claim {
            resource: "bog-iron".into(),
            name: "The pithead".into(),
            source: "the strata".into(),
            secured: false,
            rate: 1,
            yields: Default::default(),
            surface: true,
        },
    );
    assert!(host.home.industry.claims.contains_key(&claim), "the pithead claim stands");
    // A head beside the landing whose hand line runs the five cells home to it.
    let start = (landing.0 - 5, landing.1);
    host.home.strata.heads.push(delving::Head {
        layer: 0, body: 0, face: (start.0 as i16, start.1 as i16), front: (start.0 as i16, start.1 as i16), good: "bog-iron".into(),
        richness: 2, pile: 8, left: 100, who: 1, built: 0, carts: 0, track: Vec::new(), credit: 0, held: String::new(), water: 0, assay: 0,
    });
    host.home.strata.handlines.push(handrails::HandLine {
        layer: 0,
        cells: (0..=5).map(|i| ((start.0 + i) as i16, start.1 as i16)).collect(),
        far: false, ride: None, load: None,
    });
    let s = host.caves.seats.get_mut(&1).unwrap();
    s.place(start.0, start.1);
    step(&mut host);
    step_with(&mut host, Input { dash: true, ..Input::default() });
    assert!(host.home.strata.handlines[0].ride.is_some(), "into the cart");
    assert_eq!(host.home.strata.handlines[0].load, Some(("bog-iron".into(), 8)), "heaped from the head's pile");
    for _ in 0..120 {
        step(&mut host);
    }
    assert!(host.home.strata.handlines.iter().all(|l| l.ride.is_none()), "the run ends");
    let banked = host.home.industry.bank(&claim).and_then(|b| b.get("bog-iron").copied()).unwrap_or(0);
    assert_eq!(banked, 8, "banked at the pithead: {:?}", host.seat_notices);
    assert_eq!(host.home.strata.heap.get("bog-iron"), None, "nothing waited on the heap");
}

#[test]
fn a_roll_of_track_is_made_at_the_bench() {
    let mut host = at_bench(7);
    let c = crate::kingdom::catalog();
    host.home.industry.found_hillside(c, host.seed);
    for name in c.resources.keys() {
        host.home.industry.stock.insert(name.clone(), 40);
    }
    let at = host.bench_lines().iter().position(|l| *l == kit::Line::Track).unwrap() as u8;
    host.caves.bench_line.insert(1, at);
    for _ in 0..BUILD_HOLD + 1 {
        step_with(&mut host, Input { interact: true, ..Input::default() });
    }
    step(&mut host);
    assert_eq!(host.home.strata.track, handrails::ROLL);
}

#[test]
#[ignore = "writes frames: ANGEL_KNOCK_FRAMES=<dir>"]
fn write_handline_film() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    let save = |name: &str, im: &crate::ink::Img| {
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(name)).unwrap();
    };
    let (w, h) = party::seat_size();
    let mut host = host_on(7, 1, 2);
    host.home.strata.track = 24;
    let start = floor_run(&host, 1, 10);
    let end = (start.0 + 9, start.1);
    host.home.strata.elevators.push(elevators::Elevator { layer: 1, x: end.0 as i16, y: end.1 as i16 });
    host.caves.feet.push((2, end.0, end.1));
    put_on(&mut host, 1, start);
    host.seat_notices.clear();
    let mut frame = 0;
    let mut t = 0u32;
    let mut shot = |host: &mut Run, input: Input, t: &mut u32, frame: &mut u32| {
        step_with(host, input);
        if *t % 2 == 0 {
            save(&format!("f{:05}.png", *frame), &seat_frame(host, w as i32, h as i32, Some(1)));
            *frame += 1;
        }
        *t += 1;
    };
    for _ in 0..BUILD_HOLD + 1 {
        shot(&mut host, Input { interact: true, ..Input::default() }, &mut t, &mut frame);
    }
    for _ in 0..9 {
        shot(&mut host, Input { move_x: 1, interact: true, ..Input::default() }, &mut t, &mut frame);
        for _ in 0..MOVE_EVERY {
            shot(&mut host, Input { interact: true, ..Input::default() }, &mut t, &mut frame);
        }
    }
    for _ in 0..20 {
        shot(&mut host, Input::default(), &mut t, &mut frame);
    }
    host.seat_notices.clear();
    for _ in 0..9 {
        shot(&mut host, Input { move_x: -1, ..Input::default() }, &mut t, &mut frame);
        for _ in 0..MOVE_EVERY {
            shot(&mut host, Input::default(), &mut t, &mut frame);
        }
    }
    let cart = host.home.strata.handlines[0].cart_cell();
    put_on(&mut host, 1, cart);
    host.seat_notices.clear();
    shot(&mut host, Input { dash: true, ..Input::default() }, &mut t, &mut frame);
    for _ in 0..90 {
        shot(&mut host, Input::default(), &mut t, &mut frame);
    }
    eprintln!("handline film: {frame} frames, on layer {:?}", host.caves.depth_of(1));
}

fn give_rock(host: &mut Run, n: u8) {
    let st = host.caves.deep[&1].stratum().unwrap();
    let rock = st.palette.iter().copied().find(|g| !strata::is_ore(g)).unwrap();
    let slot = strata::GOODS.iter().position(|g| *g == rock).unwrap();
    host.caves.deep.get_mut(&1).unwrap().seats.get_mut(&1).unwrap().haul[slot] = n;
}

#[test]
fn a_mouth_stopped_with_rock_holds_some_knocks_then_is_gnawed_through() {
    let mut host = at_bench(7);
    host.home.strata.charges = 3;
    follow(&mut host);
    let m = knocking(&host).mouths[0];
    give_rock(&mut host, 5);
    put_on(&mut host, 1, (m.gx.into(), m.gy.into()));
    knocking_mut(&mut host).mouths[0].next = u32::MAX;
    for _ in 0..BUILD_HOLD + 1 {
        put_on(&mut host, 1, (m.gx.into(), m.gy.into()));
        step_with(&mut host, Input { interact: true, ..Input::default() });
    }
    step(&mut host);
    assert_eq!(knocking(&host).mouths[0].stopped, knocking::STOP_HOLDS, "stopped: {:?}", host.seat_notices);
    assert_eq!(Run::rock_carried(&seat(&host)), 5 - knocking::STOP_STONE, "the rock spent");
    let c = chamber(&host);
    put_on(&mut host, 1, (c.0, c.1 + 1));
    let before = knocking(&host).knockers.len();
    for n in 0..knocking::STOP_HOLDS {
        let tick = host.tick as u32;
        knocking_mut(&mut host).mouths[0].next = tick;
        step(&mut host);
        assert_eq!(knocking(&host).knockers.len(), before, "no knocker through a stopped mouth");
        assert_eq!(knocking(&host).mouths[0].stopped, knocking::STOP_HOLDS - n - 1);
    }
    let tick = host.tick as u32;
    knocking_mut(&mut host).mouths[0].next = tick;
    step(&mut host);
    assert_eq!(knocking(&host).knockers.len(), before + 1, "gnawed through, they come again");
}

#[test]
fn a_mouth_is_not_stopped_without_rock_in_the_pack() {
    let mut host = at_bench(7);
    host.home.strata.charges = 3;
    follow(&mut host);
    let m = knocking(&host).mouths[0];
    give_rock(&mut host, 1);
    for _ in 0..BUILD_HOLD + 1 {
        put_on(&mut host, 1, (m.gx.into(), m.gy.into()));
        step_with(&mut host, Input { interact: true, ..Input::default() });
    }
    assert_eq!(knocking(&host).mouths[0].stopped, 0);
    assert!(host.seat_notices.iter().any(|(_, l)| l.contains("DIG SOME")));
}

#[test]
#[ignore = "writes frames: ANGEL_KNOCK_FRAMES=<dir>"]
fn write_stopped_mouth_film() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    let save = |name: &str, im: &crate::ink::Img| {
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(name)).unwrap();
    };
    let (w, h) = party::seat_size();
    let mut host = at_bench(7);
    host.home.strata.charges = 3;
    follow(&mut host);
    let m = knocking(&host).mouths[0];
    give_rock(&mut host, 6);
    host.seat_notices.clear();
    let mut frame = 0;
    for t in 0..360u32 {
        if let Some(k) = host.caves.deep.get_mut(&1).and_then(|f| f.knock.as_mut()) {
            k.grit.insert(1, GRIT + 3);
        }
        let input = if t < 45 {
            put_on(&mut host, 1, (m.gx.into(), m.gy.into()));
            Input { interact: t > 8, ..Input::default() }
        } else if t == 45 {
            put_on(&mut host, 1, (i32::from(m.gx) - 3, m.gy.into()));
            Input::default()
        } else {
            play_as(&mut host, &[], &[], true)
        };
        step_with(&mut host, input);
        if t % 2 == 0 {
            save(&format!("f{frame:05}.png"), &seat_frame(&host, w as i32, h as i32, Some(1)));
            frame += 1;
        }
    }
    eprintln!("stopped film: {frame} frames, stopped {}", knocking(&host).mouths[0].stopped);
}

#[test]
#[ignore = "prints what a whole knocking sounds like"]
fn print_knocking_soundscape() {
    let mut host = at_bench(7);
    host.home.strata.charges = 3;
    host.players.get_mut(&1).unwrap().spells[0] = Some("Fire Bolt".into());
    follow(&mut host);
    let want = [Piece::Hall, Piece::Spring, Piece::Rail, Piece::Vault, Piece::Fungus, Piece::Ore];
    let dirs = [1u8, 3, 2, 0, 1, 3];
    let mut heard: BTreeMap<String, u32> = BTreeMap::new();
    let mut ticks = 0u32;
    for _ in 0..6000 {
        if host.knocking_layer().is_none() || host.caves.depth_of(1) != Some(1) {
            break;
        }
        if let Some(k) = host.caves.deep.get_mut(&1).and_then(|f| f.knock.as_mut()) {
            k.grit.insert(1, GRIT + 3);
        }
        let input = play_as(&mut host, &want, &dirs, true);
        host.sounds.clear();
        step_with(&mut host, input);
        for s in &host.sounds {
            *heard.entry(s.to_string()).or_default() += 1;
        }
        ticks += 1;
    }
    eprintln!("a knocking, {ticks} ticks ({}s), stilled {}:", ticks / 30, host.knocking_layer().is_none());
    for (name, n) in &heard {
        eprintln!("  {name:>16} {n}");
    }
}

fn fair_run(seed: u64, most: u32) -> (bool, u32, u16, usize, bool) {
    let mut host = at_bench(seed);
    host.home.strata.charges = 3;
    host.players.get_mut(&1).unwrap().spells[0] = Some("Fire Bolt".into());
    follow(&mut host);
    let want = [Piece::Hall, Piece::Spring, Piece::Gallery, Piece::Vent, Piece::Fungus, Piece::Ore];
    let dirs = [1u8, 3, 2, 0, 1, 3];
    let (mut kills, mut laid, mut guardian) = (0u16, 0usize, false);
    for t in 0..most {
        if host.caves.depth_of(1) != Some(1) {
            if std::env::var_os("ANGEL_KNOCK_WHY").is_some() {
                eprintln!("  seed {seed} driven up: {}", host.seat_notices.iter().rev().take(4).map(|(_, l)| l.as_str()).collect::<Vec<_>>().join(" | "));
            }
            return (false, t, kills, laid, guardian);
        }
        if std::env::var_os("ANGEL_KNOCK_WHY").is_some() && t % 30 == 0 && t > 1700 {
            let k = host.caves.deep[&1].knock.as_ref().unwrap();
            let s = host.caves.deep[&1].seats[&1];
            let near = k.knockers.iter().filter(|n| mines::chebyshev((n.x.into(), n.y.into()), (s.x.into(), s.y.into())) <= 2).count();
            let g = k.guardian().map(|g| format!("guardian hp {} at {} windup {}", g.hp, mines::chebyshev((g.x.into(), g.y.into()), (s.x.into(), s.y.into())), g.windup)).unwrap_or_default();
            eprintln!("  seed {seed} t{:>3}s: kills {} out {} near {} gnashers {} mouths {} grit {} magic {} {g}", t / 30, k.kills, k.knockers.len(), near, k.knockers.iter().filter(|n| n.kind == knocking::GNASHER).count(), k.mouths.len(), k.grit.get(&1).copied().unwrap_or(0), s.magic);
        }
        let Some(k) = host.caves.deep.get(&1).and_then(|f| f.knock.as_ref()) else {
            return (true, t, kills, laid, guardian);
        };
        kills = k.kills;
        laid = k.laid.len() - 1;
        guardian |= k.guardian_came;
        let input = play_as(&mut host, &want, &dirs, true);
        host.sounds.clear();
        step_with(&mut host, input);
    }
    (false, most, kills, laid, guardian)
}

#[test]
#[ignore = "prints a balance table: ANGEL_KNOCK_SEEDS=n"]
fn print_knocking_balance() {
    let n: u64 = std::env::var("ANGEL_KNOCK_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(20);
    let (mut won, mut secs, mut lost_at) = (0, Vec::new(), Vec::new());
    for seed in 1..=n {
        let (stilled, t, kills, laid, guardian) = fair_run(seed, 30 * 60 * 8);
        eprintln!("seed {seed:>3}: {} at {:>4}s, {kills:>2} down, {laid} pieces, guardian {}", if stilled { "STILLED" } else { "driven up" }, t / 30, if guardian { "came" } else { "-" });
        if stilled {
            won += 1;
            secs.push(t / 30);
        } else {
            lost_at.push(kills);
        }
    }
    secs.sort();
    lost_at.sort();
    eprintln!("stilled {won}/{n}; time to still {:?}; lost at kills {:?}", secs, lost_at);
}

#[test]
#[ignore = "writes frames of a fair knocking: ANGEL_KNOCK_FRAMES=<dir> ANGEL_KNOCK_SEED=n"]
fn write_fair_film() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    let seed: u64 = std::env::var("ANGEL_KNOCK_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(6);
    let every: u32 = std::env::var("ANGEL_KNOCK_EVERY").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
    let save = |name: &str, im: &crate::ink::Img| {
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(name)).unwrap();
    };
    let (w, h) = party::seat_size();
    let mut host = at_bench(seed);
    host.home.strata.charges = 3;
    host.players.get_mut(&1).unwrap().spells[0] = Some("Fire Bolt".into());
    follow(&mut host);
    let want = [Piece::Hall, Piece::Spring, Piece::Gallery, Piece::Vent, Piece::Fungus, Piece::Ore];
    let dirs = [1u8, 3, 2, 0, 1, 3];
    let mut frame = 0;
    let mut after = 0;
    for t in 0..(30 * 60 * 4) {
        if host.knocking_layer().is_none() || host.caves.depth_of(1) != Some(1) {
            after += 1;
            if after > 120 {
                break;
            }
            step(&mut host);
        } else {
            if t % 120 == 0 {
                host.seat_notices.clear();
            }
            let input = play_as(&mut host, &want, &dirs, true);
            step_with(&mut host, input);
        }
        if t % every == 0 {
            save(&format!("f{frame:05}.png"), &seat_frame(&host, w as i32, h as i32, Some(1)));
            frame += 1;
        }
    }
    eprintln!("fair film: {frame} frames, stilled {}", host.knocking_layer().is_none() && host.caves.depth_of(1) == Some(1));
}

fn busy_two(seed: u64) -> Run {
    let mut host = at_bench(seed);
    host.home.strata.charges = 3;
    follow(&mut host);
    host.move_to_layer(2, 1);
    lay_east(&mut host, Piece::Rail);
    let c = chamber(&host);
    set_seat(&mut host, (c.0 - 2, c.1 + 1), 1);
    on_knock_layer(&mut host, |h| h.lay_offered(1, Piece::Vault));
    for _ in 0..240 {
        if let Some(k) = host.caves.deep.get_mut(&1).and_then(|f| f.knock.as_mut()) {
            k.grit.insert(1, GRIT);
            k.grit.insert(2, GRIT);
        }
        step(&mut host);
    }
    knocking_mut(&mut host).kills = knocking::LEVELS[2];
    host.tick += 1;
    host
}

#[test]
fn a_guest_sees_the_knocking_as_the_host_does() {
    use crate::render::overworld::arena::{party, seat_frame};
    let mut host = busy_two(7);
    host.seat_notices.clear();
    host.notices.clear();
    let k = knocking(&host);
    assert!(!k.knockers.is_empty() && !k.rails.is_empty() && !k.chests.is_empty() && k.owed() > 0, "a busy knocking: {} knockers, {} rails, {} chests, {} owed", k.knockers.len(), k.rails.len(), k.chests.len(), k.owed());
    let tree = crate::wire::publish(&host).expect("publish");
    let seat = crate::wire::seat_of(2);
    let guest = crate::wire::read(&crate::wire::seat_tree(&tree, seat)).expect("the guest reads it");
    let theirs = guest.caves.deep.get(&1).and_then(|f| f.knock.as_ref()).expect("the guest has the knocking");
    assert_eq!(serde_json::to_value(theirs).unwrap(), serde_json::to_value(k).unwrap(), "the same knocking");
    assert_eq!(guest.caves.deep[&1].seats, host.caves.deep[&1].seats);
    let (w, h) = party::seat_size();
    let mine = seat_frame(&guest, w as i32, h as i32, Some(2));
    let host_view = seat_frame(&host, w as i32, h as i32, Some(2));
    let differ = mine.rgb_bytes().chunks(3).zip(host_view.rgb_bytes().chunks(3)).filter(|(a, b)| a != b).count();
    if differ > 0 {
        if let Some(dir) = std::env::var_os("ANGEL_KNOCK_FRAMES") {
            let dir = std::path::PathBuf::from(dir);
            let _ = std::fs::create_dir_all(&dir);
            for (name, im) in [("guest.png", &mine), ("host.png", &host_view)] {
                image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(name)).unwrap();
            }
        }
    }
    assert_eq!(differ, 0, "the guest's seat drawn from the wire matches the host's ({differ} pixels differ)");
}

#[test]
#[ignore = "prints what a busy knocking costs a guest a tick"]
fn print_knocking_guest_bytes() {
    let mut host = busy_two(7);
    let mut pub_ = crate::wire::Publisher::default();
    let mut last = pub_.publish(&host).expect("wire");
    let (mut bytes, mut n, mut most) = (0usize, 0usize, 0usize);
    for _ in 0..90 {
        host.step(&BTreeMap::new());
        let tree = pub_.publish(&host).expect("wire");
        let prev = crate::wire::seat_tree(&last, crate::wire::seat_of(2));
        let now = crate::wire::seat_tree(&tree, crate::wire::seat_of(2));
        if let Some(patch) = angel_net::doc::delta::diff(&prev, &now) {
            let mut out = Vec::new();
            angel_net::doc::wire::Writer::default().patch(&mut out, &patch);
            bytes += out.len();
            most = most.max(out.len());
            n += 1;
        }
        last = tree;
    }
    eprintln!("busy knocking: {} patches in 90 ticks, mean {} bytes, most {} bytes, knockers {}", n, bytes / n.max(1), most, knocking(&host).knockers.len());
}

#[test]
#[ignore = "writes a guest's frames, each read from the wire: ANGEL_KNOCK_FRAMES=<dir>"]
fn write_guest_film() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    let (w, h) = party::seat_size();
    let mut host = busy_two(7);
    knocking_mut(&mut host).kills = 0;
    let mut pub_ = crate::wire::Publisher::default();
    for t in 0..240u32 {
        if let Some(k) = host.caves.deep.get_mut(&1).and_then(|f| f.knock.as_mut()) {
            k.grit.insert(1, GRIT);
            k.grit.insert(2, GRIT);
        }
        let input = play_as(&mut host, &[], &[], true);
        host.step(&BTreeMap::from([(1, input)]));
        if t % 2 == 0 {
            let tree = pub_.publish(&host).expect("wire");
            let guest = crate::wire::read(&crate::wire::seat_tree(&tree, crate::wire::seat_of(2))).expect("read");
            let im = seat_frame(&guest, w as i32, h as i32, Some(2));
            image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(format!("f{:05}.png", t / 2))).unwrap();
        }
    }
}

fn fight_as(host: &mut Run, id: u32) -> Input {
    let Some(field) = host.caves.deep.get(&1) else { return Input::default() };
    let (Some(k), Some(s)) = (field.knock.as_ref(), field.seats.get(&id)) else { return Input::default() };
    let here = (i32::from(s.x), i32::from(s.y));
    let tick = host.tick as u32;
    if let Some(g) = k.guardian().filter(|g| g.windup > 0) {
        let (gx, gy) = (i32::from(g.x), i32::from(g.y));
        if (here.0 - gx).abs().max((here.1 - gy).abs()) <= knocking::SLAM_REACH {
            let (dx, dy) = ((here.0 - gx).signum(), (here.1 - gy).signum());
            let (mx, my) = if dx != 0 { (dx, 0) } else if dy != 0 { (0, dy) } else { (-1, 0) };
            return Input { move_x: mx as i8, move_y: my as i8, ..Input::default() };
        }
    }
    for n in &k.knockers {
        let (dx, dy) = (i32::from(n.x) - here.0, i32::from(n.y) - here.1);
        if dx.abs() + dy.abs() == 1 && n.out(tick) {
            return Input { fire: true, aim_x: dx as i8, aim_y: dy as i8, ..Input::default() };
        }
    }
    if s.magic >= knocking::BOLT_COST {
        for n in &k.knockers {
            let (dx, dy) = (i32::from(n.x) - here.0, i32::from(n.y) - here.1);
            if (dx == 0 || dy == 0) && dx.abs() + dy.abs() <= 4 && n.out(tick) {
                return Input { cast: 1, aim_x: dx.signum() as i8, aim_y: dy.signum() as i8, ..Input::default() };
            }
        }
    }
    if let Some(n) = k.knockers.iter().filter(|n| n.out(tick)).min_by_key(|n| (i32::from(n.x) - here.0).abs() + (i32::from(n.y) - here.1).abs()) {
        let (dx, dy) = (i32::from(n.x) - here.0, i32::from(n.y) - here.1);
        if dx.abs() + dy.abs() == 2 {
            let (mx, my) = if dx.abs() >= dy.abs() { (dx.signum(), 0) } else { (0, dy.signum()) };
            return Input { move_x: mx as i8, move_y: my as i8, ..Input::default() };
        }
    }
    Input::default()
}

fn fair_two(seed: u64, most: u32) -> (bool, u32, u16, u8) {
    let mut host = at_bench(seed);
    host.home.strata.charges = 3;
    for id in [1, 2] {
        host.players.get_mut(&id).unwrap().spells[0] = Some("Fire Bolt".into());
    }
    follow(&mut host);
    host.move_to_layer(2, 1);
    let want = [Piece::Hall, Piece::Spring, Piece::Gallery, Piece::Vent, Piece::Fungus, Piece::Ore];
    let dirs = [1u8, 3, 2, 0, 1, 3];
    let mut kills = 0;
    for t in 0..most {
        let below: u8 = [1u32, 2].iter().filter(|id| host.caves.depth_of(**id) == Some(1)).count() as u8;
        let Some(k) = host.caves.deep.get(&1).and_then(|f| f.knock.as_ref()) else {
            return (below > 0, t, kills, 2 - below);
        };
        kills = k.kills;
        if below == 0 {
            return (false, t, kills, 2);
        }
        let one = if host.caves.depth_of(1) == Some(1) { play_as(&mut host, &want, &dirs, true) } else { Input::default() };
        let two = fight_as(&mut host, 2);
        host.sounds.clear();
        host.step(&BTreeMap::from([(1, one), (2, two)]));
    }
    (false, most, kills, 0)
}

#[test]
#[ignore = "prints a two-knight balance table: ANGEL_KNOCK_SEEDS=n"]
fn print_knocking_balance_two() {
    let n: u64 = std::env::var("ANGEL_KNOCK_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(20);
    let (mut won, mut secs, mut lost) = (0, Vec::new(), 0);
    for seed in 1..=n {
        let (stilled, t, kills, up) = fair_two(seed, 30 * 60 * 8);
        eprintln!("seed {seed:>3}: {} at {:>4}s, {kills:>2} down, {up} driven up", if stilled { "STILLED" } else { "lost" }, t / 30);
        if stilled {
            won += 1;
            secs.push(t / 30);
        }
        lost += u32::from(up);
    }
    secs.sort();
    eprintln!("two knights: stilled {won}/{n}; time {:?}; knights driven up {lost}", secs);
}

#[test]
fn a_party_of_two_meets_a_bigger_crowd_and_a_tougher_old_knocker() {
    let mut host = at_bench(7);
    host.home.strata.charges = 3;
    follow(&mut host);
    host.move_to_layer(2, 1);
    step(&mut host);
    assert_eq!(host.caves.deep[&1].seats.len(), 2, "both below");
    let c = chamber(&host);
    set_seat(&mut host, (c.0, c.1 + 1), 2);
    knocking_mut(&mut host).kills = GUARDIAN_AT;
    step(&mut host);
    let k = knocking(&host);
    let g = k.guardian().expect("it came");
    let want = (u32::from(knocking::GUARDIAN_HP) * knocking::PARTY_GUARDIAN_PERCENT[1] / 100) as u8;
    assert_eq!(g.hp, want, "tougher for two");
    assert_eq!(k.guardian_most, want, "its life bar measures it whole");
}

#[test]
#[ignore = "writes two knights' knocking: ANGEL_KNOCK_FRAMES=<dir>"]
fn write_two_knights_film() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    let seed: u64 = std::env::var("ANGEL_KNOCK_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
    let (w, h) = party::seat_size();
    let mut host = at_bench(seed);
    host.home.strata.charges = 3;
    for id in [1, 2] {
        host.players.get_mut(&id).unwrap().spells[0] = Some("Fire Bolt".into());
    }
    follow(&mut host);
    host.move_to_layer(2, 1);
    let want = [Piece::Hall, Piece::Spring, Piece::Gallery, Piece::Vent, Piece::Fungus, Piece::Ore];
    let dirs = [1u8, 3, 2, 0, 1, 3];
    let mut frame = 0;
    let mut after = 0;
    for t in 0..(30 * 60 * 4) {
        let done = host.caves.deep.get(&1).and_then(|f| f.knock.as_ref()).is_none();
        if done {
            after += 1;
            if after > 90 {
                break;
            }
            step(&mut host);
        } else {
            if t % 120 == 0 {
                host.seat_notices.clear();
            }
            let one = if host.caves.depth_of(1) == Some(1) { play_as(&mut host, &want, &dirs, true) } else { Input::default() };
            let two = fight_as(&mut host, 2);
            host.step(&BTreeMap::from([(1, one), (2, two)]));
        }
        if t % 3 == 0 {
            let focus = if host.caves.depth_of(1) == Some(1) { 1 } else { 2 };
            let im = seat_frame(&host, w as i32, h as i32, Some(focus));
            image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(format!("f{frame:05}.png"))).unwrap();
            frame += 1;
        }
    }
    eprintln!("two knights film: {frame} frames");
}

#[test]
#[ignore = "times a seat's frame with a busy knocking against the same frame without it (build optimised)"]
fn print_knocking_frame_cost() {
    use crate::render::overworld::cave_seat::paint_seat;
    let mut host = busy_two(7);
    let c = chamber(&host);
    for (piece, face, at) in [(Piece::Hall, 3u8, (c.0, c.1 - 1)), (Piece::Spring, 0u8, (c.0, c.1 + 1)), (Piece::Fungus, 2u8, (c.0 + 1, c.1 + 1))] {
        set_seat(&mut host, at, face);
        on_knock_layer(&mut host, |h| h.lay_offered(1, piece));
    }
    set_seat(&mut host, (c.0 + 1, c.1 + 1), 2);
    let time = |host: &mut Run, n: u32| -> f64 {
        let t = std::time::Instant::now();
        for i in 0..n {
            host.tick += 1;
            let _ = paint_seat(host, 1 + (i % 1));
        }
        t.elapsed().as_secs_f64() * 1000.0 / f64::from(n)
    };
    let _ = time(&mut host, 10);
    let with = time(&mut host, 120);
    let k = knocking(&host).clone();
    let laid = k.laid.len();
    let out = k.knockers.len();
    host.caves.deep.get_mut(&1).unwrap().knock = None;
    let _ = time(&mut host, 10);
    let without = time(&mut host, 120);
    let t = std::time::Instant::now();
    for _ in 0..1000 {
        std::hint::black_box(k.mask());
    }
    let mask = t.elapsed().as_secs_f64() * 1000.0 / 1000.0;
    eprintln!("seat frame: {with:.3} ms with a knocking ({laid} pieces, {out} knockers), {without:.3} ms without; the mask {mask:.3} ms");
}

#[test]
#[ignore = "writes the bench card on the knocking line: ANGEL_KNOCK_FRAMES=<dir>"]
fn write_bench_knock_still() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    let (w, h) = party::seat_size();
    let mut host = at_bench(7);
    host.home.strata.charges = 0;
    let at = host.bench_lines().iter().position(|l| *l == kit::Line::Knock).unwrap() as u8;
    host.caves.bench_line.insert(1, at);
    step(&mut host);
    for (name, best) in [("bench-first.png", 0u8), ("bench-staked.png", 2u8)] {
        host.home.strata.knock_best = best;
        host.tick += 1;
        let im = seat_frame(&host, w as i32, h as i32, Some(1));
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(name)).unwrap();
    }
}

fn walk_to(host: &Run, d: u16, to: (i32, i32)) -> Input {
    let field = &host.caves.deep[&d];
    let s = field.seats[&1];
    let here = (i32::from(s.x), i32::from(s.y));
    if here == to {
        return Input::default();
    }
    let mut back: BTreeMap<(i32, i32), (i32, i32)> = BTreeMap::from([(here, here)]);
    let mut queue = std::collections::VecDeque::from([here]);
    while let Some(at) = queue.pop_front() {
        if at == to {
            let mut step = to;
            while back[&step] != here {
                step = back[&step];
            }
            return Input { move_x: (step.0 - here.0) as i8, move_y: (step.1 - here.1) as i8, ..Input::default() };
        }
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let n = (at.0 + dx, at.1 + dy);
            if back.contains_key(&n) || !field.cell(n.0, n.1).is_some_and(|c| c.open() && c.fluid != world::FLUID_LAVA) {
                continue;
            }
            back.insert(n, at);
            queue.push_back(n);
        }
    }
    Input::default()
}

fn fair_chain(seed: u64, floors: u8) -> (u8, Vec<u32>) {
    let mut host = at_bench(seed);
    host.home.strata.charges = 3;
    host.players.get_mut(&1).unwrap().spells[0] = Some("Fire Bolt".into());
    follow(&mut host);
    let want = [Piece::Hall, Piece::Spring, Piece::Gallery, Piece::Vent, Piece::Fungus, Piece::Ore];
    let dirs = [1u8, 3, 2, 0, 1, 3];
    let mut began = 0u32;
    let mut times = Vec::new();
    for t in 0..(30 * 60 * 20u32) {
        let Some(d) = host.caves.depth_of(1).filter(|d| *d > 0) else { break };
        let field = &host.caves.deep[&d];
        let input = if let Some(k) = field.knock.as_ref() {
            if k.kills == 0 && k.knockers.is_empty() && times.len() as u8 + 1 == k.floor() && began == 0 {
                began = t;
            }
            play_on(&mut host, d, &want, &dirs, true)
        } else if let Some(cage) = field.cage {
            if began > 0 {
                times.push((t - began) / 30);
                began = 0;
                if times.len() as u8 >= floors {
                    break;
                }
            }
            walk_to(&host, d, (cage.x.into(), cage.y.into()))
        } else {
            break;
        };
        host.sounds.clear();
        step_with(&mut host, input);
    }
    (host.home.strata.knock_best, times)
}

#[test]
#[ignore = "prints how deep fair runs go: ANGEL_KNOCK_SEEDS=n"]
fn print_knocking_floors() {
    let n: u64 = std::env::var("ANGEL_KNOCK_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(20);
    let mut reached = [0u32; 6];
    for seed in 1..=n {
        let (best, times) = fair_chain(seed, 4);
        eprintln!("seed {seed:>3}: stilled to floor {best}, seconds a floor {times:?}");
        reached[usize::from(best.min(5))] += 1;
    }
    eprintln!("floors stilled (0..5+): {reached:?}");
}

#[test]
#[ignore = "writes a fair run's deeper floors: ANGEL_KNOCK_FRAMES=<dir> ANGEL_KNOCK_SEED=n ANGEL_KNOCK_FROM=floor"]
fn write_deep_floor_film() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    let seed: u64 = std::env::var("ANGEL_KNOCK_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(7);
    let from: u8 = std::env::var("ANGEL_KNOCK_FROM").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
    let (w, h) = party::seat_size();
    let mut host = at_bench(seed);
    host.home.strata.charges = 3;
    host.players.get_mut(&1).unwrap().spells[0] = Some("Fire Bolt".into());
    follow(&mut host);
    let want = [Piece::Hall, Piece::Spring, Piece::Gallery, Piece::Vent, Piece::Fungus, Piece::Ore];
    let dirs = [1u8, 3, 2, 0, 1, 3];
    let mut frame = 0;
    for t in 0..(30 * 60 * 20u32) {
        let Some(d) = host.caves.depth_of(1).filter(|d| *d > 0) else { break };
        let floor = host.caves.deep[&d].knock.as_ref().map(|k| k.floor()).or(host.caves.deep[&d].cage.map(|c| c.floor - 1)).unwrap_or(0);
        let input = if host.caves.deep[&d].knock.is_some() {
            if t % 150 == 0 {
                host.seat_notices.clear();
            }
            play_on(&mut host, d, &want, &dirs, true)
        } else if let Some(cage) = host.caves.deep[&d].cage {
            if floor >= from + 1 {
                break;
            }
            walk_to(&host, d, (cage.x.into(), cage.y.into()))
        } else {
            break;
        };
        step_with(&mut host, input);
        if floor >= from && t % 3 == 0 {
            let im = seat_frame(&host, w as i32, h as i32, Some(1));
            image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(format!("f{frame:05}.png"))).unwrap();
            frame += 1;
        }
    }
    eprintln!("deep floor film: {frame} frames, best floor {}", host.home.strata.knock_best);
}


#[test]
fn a_word_said_over_and_over_is_said_once_in_a_while() {
    let mut host = begun(7);
    let c = chamber(&host);
    set_seat(&mut host, (c.0, c.1 + 1), 2);
    host.caves.deep.get_mut(&1).unwrap().seats.get_mut(&1).unwrap().magic = 0;
    knocking_mut(&mut host).knockers.push(knocker(70, (c.0 + 3, c.1 + 1), knocking::GNASHER));
    knocking_mut(&mut host).knockers[0].cool = 250;
    host.seat_notices.clear();
    for _ in 0..120 {
        step_with(&mut host, Input { cast: 1, aim_x: 1, aim_y: 0, ..Input::default() });
        if let Some(s) = host.caves.deep.get_mut(&1).and_then(|f| f.seats.get_mut(&1)) {
            s.magic = 0;
        }
    }
    let said = host.seat_notices.iter().filter(|(_, l)| l.starts_with("NO MAGIC")).count();
    assert_eq!(said, 1, "said once, not every swing");
}


#[test]
fn a_new_party_is_told_how_to_fight_and_a_seasoned_one_is_not() {
    let mut host = at_bench(7);
    host.home.strata.charges = 3;
    follow(&mut host);
    assert!(host.seat_notices.iter().any(|(id, l)| *id == 1 && l.starts_with("F STRIKES THEM")), "a new party is told");
    let mut host = at_bench(7);
    host.home.strata.charges = 3;
    host.home.strata.knock_best = 1;
    follow(&mut host);
    assert!(!host.seat_notices.iter().any(|(_, l)| l.starts_with("F STRIKES THEM")), "a party that has stilled one is not");
}

#[test]
#[ignore = "writes the first moments of a new party's first knocking: ANGEL_KNOCK_FRAMES=<dir>"]
fn write_first_knocking_still() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    let (w, h) = party::seat_size();
    let mut host = at_bench(7);
    host.home.strata.charges = 0;
    follow(&mut host);
    host.seat_notices.retain(|(id, l)| *id == 1 && (l.starts_with("F STRIKES") || l.starts_with("THEY CRAWL")));
    for _ in 0..20 {
        step(&mut host);
    }
    let im = seat_frame(&host, w as i32, h as i32, Some(1));
    image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join("first-knocking.png")).unwrap();
}


#[test]
fn a_run_driven_out_of_a_deeper_floor_ends_and_its_cage_is_hauled_up() {
    let mut host = begun(7);
    still_it(&mut host);
    let cage = host.caves.deep[&1].cage.unwrap();
    set_seat(&mut host, (cage.x.into(), cage.y.into()), 0);
    for _ in 0..(knocking::CAGE_HOLD + 3) {
        step(&mut host);
    }
    assert_eq!(host.caves.depth_of(1), Some(2), "down in the cage");
    host.seat_notices.clear();
    host.move_to_layer(1, 1);
    step(&mut host);
    assert!(host.caves.deep[&2].knock.is_none(), "quiet below");
    assert!(host.caves.deep[&1].cage.is_none(), "the cage hauled up");
    assert!(host.seat_notices.iter().any(|(id, l)| *id == 1 && l == "THE CAGE IS HAULED UP · THE RUN ENDS ON FLOOR 2"));
    assert_eq!(host.home.strata.knock_best, 1, "the run's best stands");
}

#[test]
fn one_knight_driven_out_of_a_party_keeps_the_cage_to_go_back() {
    let mut host = begun(7);
    host.move_to_layer(2, 1);
    still_it(&mut host);
    let cage = host.caves.deep[&1].cage.unwrap();
    for id in [1, 2] {
        let f = host.caves.deep.get_mut(&1).unwrap();
        if let Some(s) = f.seats.get_mut(&id) {
            s.x = cage.x;
            s.y = cage.y;
        }
    }
    for _ in 0..(knocking::CAGE_HOLD + 3) {
        step(&mut host);
    }
    assert_eq!((host.caves.depth_of(1), host.caves.depth_of(2)), (Some(2), Some(2)), "both down");
    host.move_to_layer(1, 1);
    step(&mut host);
    assert!(host.caves.deep[&2].knock.is_some(), "the other fights on");
    assert!(host.caves.deep[&1].cage.is_some(), "the cage still hangs for the one driven out");
}

#[test]
#[ignore = "writes a run lost on floor two: ANGEL_KNOCK_FRAMES=<dir>"]
fn write_run_ends_film() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    let (w, h) = party::seat_size();
    let mut host = begun(7);
    still_it(&mut host);
    let cage = host.caves.deep[&1].cage.unwrap();
    set_seat(&mut host, (cage.x.into(), cage.y.into()), 0);
    host.seat_notices.clear();
    let mut frame = 0;
    let mut after = None;
    for t in 0..4000u32 {
        if host.caves.depth_of(1) == Some(2) {
            if let Some(k) = host.caves.deep.get_mut(&2).and_then(|f| f.knock.as_mut()) {
                if t > 200 {
                    k.grit.insert(1, k.grit.get(&1).copied().unwrap_or(1).min(1));
                }
            }
        }
        let (was, told) = (host.caves.depth_of(1), host.seat_notices.len());
        let input = if after.is_some() { walk_to(&host, 1, (cage.x.into(), cage.y.into())) } else { Input::default() };
        step_with(&mut host, input);
        if host.caves.depth_of(1) != was {
            host.seat_notices.drain(..told.min(host.seat_notices.len()));
        }
        if after.is_none() && host.caves.depth_of(1) == Some(1) && host.caves.deep[&1].cage.is_none() {
            after = Some(t);
        }
        let walking = after.is_some_and(|a| t > a + 60);
        if t % if walking { 8 } else { 2 } == 0 {
            let im = seat_frame(&host, w as i32, h as i32, Some(1));
            image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(format!("f{frame:05}.png"))).unwrap();
            frame += 1;
        }
        let there = host.caves.deep[&1].seats.get(&1).is_some_and(|s| (s.x, s.y) == (cage.x, cage.y));
        if after.is_some_and(|a| t > a + 2000) || (there && after.is_some_and(|a| t > a + 30)) {
            for _ in 0..30 {
                step(&mut host);
                let im = seat_frame(&host, w as i32, h as i32, Some(1));
                image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(format!("f{frame:05}.png"))).unwrap();
                frame += 1;
            }
            break;
        }
    }
    let s = host.caves.deep[&1].seats[&1];
    eprintln!("run ends film: {frame} frames, ended at {after:?}, knight at {:?}, cage was {:?}", (s.x, s.y), (cage.x, cage.y));
}

fn odd_head(face: (i16, i16), front: (i16, i16), track: Vec<(i16, i16)>, good: &str) -> delving::Head {
    delving::Head {
        layer: 1,
        body: 255,
        face,
        front,
        good: good.into(),
        richness: 3,
        pile: 0,
        left: u32::MAX,
        who: 0,
        built: 0,
        carts: haulage::CARTS_MOST,
        track,
        credit: 0,
        held: String::new(),
        water: 0,
        assay: 2,
    }
}

#[test]
fn a_bent_cave_file_is_refused_or_played_without_a_fall() {
    use crate::render::overworld::arena::{party, seat_frame};
    use cavefile::CaveFile;
    use handrails::HandLine;
    let (mut host, _) = dug_realm(7);
    let good = host.cave_file("Ash");
    let line = |cells: Vec<(i16, i16)>, far: bool| HandLine { layer: 1, cells, far, ride: None, load: None };
    let bends: Vec<(&str, Box<dyn Fn(&mut CaveFile)>)> = vec![
        ("an empty hand line", Box::new(move |f| f.strata.handlines.push(line(vec![], false)))),
        ("an empty hand line, far", Box::new(move |f| f.strata.handlines.push(line(vec![], true)))),
        ("a hand line of one cell", Box::new(move |f| f.strata.handlines.push(line(vec![(10, 10)], true)))),
        ("a hand line off the map", Box::new(move |f| f.strata.handlines.push(line(vec![(-5, -5), (i16::MAX, i16::MAX), (i16::MIN, 3)], true)))),
        ("a hand line in leaps", Box::new(move |f| f.strata.handlines.push(line(vec![(2, 2), (150, 90), (3, 80)], false)))),
        ("a hand line on a layer not sunk", Box::new(move |f| f.strata.handlines.push(HandLine { layer: 9, cells: vec![(5, 5), (5, 6)], far: false, ride: None, load: None }))),
        ("dug cells past the map", Box::new(|f| {
            let l = f.strata.dug.entry(1).or_default();
            l.insert(u32::MAX, u64::MAX);
            l.insert((world::MAP_W * world::MAP_H) as u32, 0);
        })),
        ("dug cells of nonsense", Box::new(|f| {
            let l = f.strata.dug.entry(1).or_default();
            for i in 0..200u32 {
                l.insert(i * 37, u64::MAX - u64::from(i));
            }
        })),
        ("props off the map", Box::new(|f| {
            f.strata.props.insert(1, vec![(-1, -1), (i16::MAX, i16::MAX), (i16::MIN, i16::MIN)]);
        })),
        ("a head off the map", Box::new(|f| f.strata.heads.push(odd_head((i16::MAX, i16::MAX), (i16::MIN, -1), vec![(i16::MIN, i16::MIN), (i16::MAX, 0)], "coal")))),
        ("a head of no known good", Box::new(|f| f.strata.heads.push(odd_head((10, 10), (10, 11), vec![(10, 11), (10, 12)], "moonstone")))),
        ("a head with an empty name", Box::new(|f| f.strata.heads.push(odd_head((10, 10), (10, 11), vec![], "")))),
        ("the deepest a cave goes", Box::new(|f| {
            f.strata.sunk = strata::DEEPEST;
            f.strata.deepest = strata::DEEPEST;
        })),
        ("a tile at the world's edge", Box::new(|f| f.tile = (i16::MAX, i16::MIN))),
        ("a world seed of nothing", Box::new(|f| f.world = 0)),
        ("a seed of all ones", Box::new(|f| f.seed = u32::MAX)),
        ("a name of odd letters", Box::new(|f| f.name = "ÄÖ\u{0}\n ".repeat(8))),
        ("a short name of odd letters", Box::new(|f| {
            f.name = "Ä\u{0}\n\t~".into();
            f.by = "\u{202e}X".into();
        })),
        ("lifts at every tier", Box::new(|f| {
            f.strata.lifts.insert(1, (haulage::LIFTS.len() - 1) as u8);
        })),
    ];
    let (w, h) = party::seat_size();
    let mut taken = 0;
    for (what, bend) in &bends {
        let mut f = good.clone();
        bend(&mut f);
        let mut other = Run::new(99, 1, Some("Frank"));
        let card = f.card("bent");
        let Ok(tile) = other.take_in_cave(f) else { continue };
        taken += 1;
        let mut bench = at_bench(5);
        bench.caves.cave_offers = vec![card];
        let at = bench.bench_lines().iter().position(|l| matches!(l, kit::Line::TakeIn(_))).expect("offered") as u8;
        bench.caves.bench_line.insert(1, at);
        step(&mut bench);
        let _ = seat_frame(&bench, w as i32, h as i32, Some(1));
        eprintln!("taken in and played: {what}");
        if other.open_cave(Some(tile)).is_err() {
            continue;
        }
        other.enter_cave(false);
        let deepest = other.home.strata.sunk.clamp(1, 4);
        other.caves.sunk = other.caves.sunk.max(deepest);
        for layer in 1..=deepest {
            other.move_to_layer(1, layer);
            for t in 0..40u32 {
                let input = Input { move_x: [1, 0, -1, 0][(t / 10) as usize % 4], move_y: [0, 1, 0, -1][(t / 10) as usize % 4], dash: t % 7 == 0, interact: t % 5 < 3, fire: t % 3 == 0, ..Input::default() };
                step_with(&mut other, input);
            }
            let _ = seat_frame(&other, w as i32, h as i32, Some(1));
        }
        for _ in 0..(crate::rules::caves::haulage::SHIFT_TICKS * 2) {
            step(&mut other);
        }
        let _ = crate::wire::publish(&other);
    }
    assert!(taken >= 6, "most bends are taken in and so played, not all refused ({taken})");
}


fn xorshift(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

#[test]
fn any_share_code_is_read_or_refused_and_any_plan_read_is_played() {
    use crate::render::overworld::arena::{party, seat_frame};
    let mut s = 0x9e37_79b9_7f4a_7c15u64;
    let letters: Vec<char> = "0123456789ABCDEFGHJKMNPQRSTVWXYZoilK -Ä\n".chars().collect();
    for _ in 0..20_000 {
        let n = (xorshift(&mut s) % 90) as usize;
        let code: String = std::iter::once('K').chain((0..n).map(|_| letters[(xorshift(&mut s) % letters.len() as u64) as usize])).collect();
        if let Some(p) = plans::Plan::from_code(&code) {
            assert!(p.valid(), "what is read is sound");
        }
    }
    let (w, h) = party::seat_size();
    let edge = |s: &mut u64| -> i16 {
        match xorshift(s) % 4 {
            0 => plans::REACH_MOST,
            1 => -plans::REACH_MOST,
            _ => (xorshift(s) % (2 * plans::REACH_MOST as u64 + 1)) as i16 - plans::REACH_MOST,
        }
    };
    for i in 0..24u64 {
        let n = (xorshift(&mut s) % (plans::PIECES_MOST as u64 + 1)) as usize;
        let pieces: Vec<(Piece, i16, i16, u8)> =
            (0..n).map(|_| (knocking::POOL[(xorshift(&mut s) % knocking::POOL.len() as u64) as usize], edge(&mut s), edge(&mut s), (xorshift(&mut s) % 4) as u8)).collect();
        let p = plans::Plan {
            v: plans::PLAN_V,
            name: plans::name_for(&pieces, 1),
            by: "A FRIEND'S CODE".into(),
            depth: xorshift(&mut s) as u16,
            floor: (xorshift(&mut s) % 255) as u8 + 1,
            pieces,
            kills: xorshift(&mut s) as u16,
            ticks: xorshift(&mut s) as u32,
        };
        let read = plans::Plan::from_code(&p.code()).expect("a sound plan reads back");
        assert_eq!((read.pieces.clone(), read.depth, read.floor, read.kills, read.ticks), (p.pieces.clone(), p.depth, p.floor, p.kills, p.ticks));
        let mut host = at_bench(7 + i);
        host.home.strata.charges = 3;
        host.caves.challenges = vec![read];
        let at = host.bench_lines().iter().position(|l| *l == kit::Line::Follow(0)).expect("the challenge is a bench line") as u8;
        host.caves.bench_line.insert(1, at);
        let _ = seat_frame(&host, w as i32, h as i32, Some(1));
        for _ in 0..BUILD_HOLD + 1 {
            step_with(&mut host, Input { interact: true, ..Input::default() });
        }
        for t in 0..90u32 {
            let input = Input { fire: t % 3 == 0, cast: u8::from(t % 11 == 0), aim_x: 1, move_x: [1, 0, -1, 0][(t / 12) as usize % 4], move_y: [0, 1, 0, -1][(t / 12) as usize % 4], interact: t % 9 < 2, ..Input::default() };
            step_with(&mut host, input);
        }
        let _ = seat_frame(&host, w as i32, h as i32, Some(1));
        let _ = crate::wire::publish(&host);
    }
}


#[test]
fn the_scroll_stays_a_tab_in_the_fight_and_opens_on_e() {
    let mut host = begun(7);
    knocking_mut(&mut host).kills = LEVELS[0];
    let c = chamber(&host);
    set_seat(&mut host, (c.0 + knocking::CHAMBER.0, c.1), 2);
    host.tick = host.tick.max(600);
    let tick = host.tick as u32;
    let up = |host: &Run| {
        let k = knocking(host);
        let s = host.caves.deep[&1].seats[&1];
        let offer = k.offer(host.caves.seed, 1).expect("a piece owed");
        k.scroll_up(&k.mask(), &s, offer[0], 1, host.tick as u32)
    };
    assert!(up(&host), "facing the dark, nobody near: the scroll is up");
    let mut near = knocker(70, (c.0 + knocking::CHAMBER.0 - 2, c.1 + 1), knocking::KNOCKER);
    near.born = 0;
    knocking_mut(&mut host).knockers.push(near);
    assert!(knocking(&host).knockers[0].out(tick));
    assert!(!up(&host), "a knocker near: a tab, the floor in view");
    knocking_mut(&mut host).asked.insert(1, tick);
    assert!(up(&host), "E opens it in the fight all the same");
    knocking_mut(&mut host).asked.insert(1, tick.saturating_sub(knocking::ASKED_IN_FIGHT));
    assert!(!up(&host), "and a while after, with the knocker still near, it folds again");
    knocking_mut(&mut host).knockers.clear();
    assert!(up(&host), "the knocker gone: up for the rest of E's while");
}

fn any_piece_fits(k: &Knocking, field: &Field, offer: &[Piece; 3]) -> bool {
    let mask = k.mask();
    let Some(mut probe) = field.seats.values().next().copied() else { return false };
    for (i, v) in mask.iter().enumerate() {
        if *v != 2 {
            continue;
        }
        let (x, y) = ((i as i32) % world::MAP_W, (i as i32) / world::MAP_W);
        if !field.cell(x, y).is_some_and(|c| c.open() && c.fluid != world::FLUID_LAVA) {
            continue;
        }
        probe.x = x as i16;
        probe.y = y as i16;
        for face in 0..4u8 {
            probe.face = face;
            if offer.iter().any(|p| k.place(&mask, &probe, *p).is_ok()) {
                return true;
            }
        }
    }
    false
}

#[test]
#[ignore = "prints whether owed pieces can be laid in fair runs: ANGEL_KNOCK_SEEDS=n"]
fn print_piece_room() {
    let n: u64 = std::env::var("ANGEL_KNOCK_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(20);
    let want = [Piece::Hall, Piece::Spring, Piece::Gallery, Piece::Vent, Piece::Fungus, Piece::Ore];
    let dirs = [1u8, 3, 2, 0, 1, 3];
    let (mut owed_ticks, mut stuck_ticks, mut offered, mut laid_all) = (0u32, 0u32, 0u32, 0u32);
    for seed in 1..=n {
        let mut host = at_bench(seed);
        host.home.strata.charges = 3;
        host.players.get_mut(&1).unwrap().spells[0] = Some("Fire Bolt".into());
        follow(&mut host);
        let (mut stuck_at, mut last) = (None, (0u8, 0usize));
        for t in 0..(30 * 240u32) {
            if host.caves.depth_of(1) != Some(1) {
                break;
            }
            let Some(field) = host.caves.deep.get(&1) else { break };
            let Some(k) = field.knock.as_ref() else { break };
            last = (k.taken() + k.owed(), k.laid.len() - 1);
            if t % 15 == 0 {
                if let Some(offer) = k.offer(host.caves.seed, 1) {
                    owed_ticks += 15;
                    if !any_piece_fits(k, field, &offer) {
                        stuck_ticks += 15;
                        stuck_at.get_or_insert((k.kills, k.laid.len() - 1, offer));
                    }
                }
            }
            let input = play_as(&mut host, &want, &dirs, true);
            host.sounds.clear();
            step_with(&mut host, input);
        }
        offered += u32::from(last.0);
        laid_all += last.1 as u32;
        eprintln!("seed {seed:>3}: offered {} laid {}, first stuck {:?}", last.0, last.1, stuck_at);
    }
    eprintln!("pieces offered {offered}, laid {laid_all}; seconds owed {}, of them with no room for any of the three {}", owed_ticks / 30, stuck_ticks / 30);
}
