//! What the rock below gives: the layer's own goods into the pack, the pick a
//! rock asks, better picks cutting faster, ore before rock, and the haul
//! carried out to the pithead and into the kingdom.

use super::*;
use crate::rules::{CELL_CROSS_TICKS, Input, Run};
use std::collections::BTreeMap;

fn host_below(seed: u64, depth: u16) -> Run {
    let mut host = Run::new(seed, 1, Some("Ash"));
    host.enter_cave(false);
    host.caves.sunk = host.caves.sunk.max(depth);
    host.move_to_layer(1, depth);
    assert_eq!(host.caves.depth_of(1), Some(depth));
    host
}

fn seat_mut(host: &mut Run) -> &mut Seat {
    let d = host.caves.depth_of(1).unwrap();
    let f = if d == 0 { &mut host.caves } else { host.caves.deep.get_mut(&d).unwrap() };
    f.seats.get_mut(&1).unwrap()
}

fn seat(host: &Run) -> Seat {
    host.caves.field_of(1).seats[&1]
}

fn stand_at(host: &mut Run, wall: (i32, i32)) -> (i32, i32) {
    let f = host.caves.field_of(1);
    let ways = (f.ground().way_up(), f.ground().way_down());
    for (dx, dy) in [(0, 1), (1, 0), (-1, 0), (0, -1)] {
        let at = (wall.0 + dx, wall.1 + dy);
        if f.cell(at.0, at.1).is_some_and(|c| c.open() && c.fluid == 0) && at != ways.0 && at != ways.1 {
            let s = seat_mut(host);
            s.place(at.0 as i32, at.1 as i32);
            s.cool = 0;
            s.coast = 0;
            return (-dx, -dy);
        }
    }
    panic!("no floor beside {wall:?}");
}

fn swing_until_broken(host: &mut Run, wall: (i32, i32), most: u32) -> u32 {
    let (dx, dy) = stand_at(host, wall);
    let swing = Input { fire: true, aim_x: dx as _, aim_y: dy as _, ..Input::default() };
    let mut swings = 0;
    for t in 0..most * u32::from(SWING_EVERY) {
        if t % u32::from(SWING_EVERY) == 0 {
            swings += 1;
        }
        host.step(&BTreeMap::from([(1, swing), (2, Input::default())]));
        if host.caves.field_of(1).cell(wall.0, wall.1).is_some_and(|c| !c.wall()) {
            return swings;
        }
    }
    swings
}

fn plain_rock(host: &Run) -> (i32, i32) {
    let f = host.caves.field_of(1);
    let st = f.stratum().unwrap();
    let from = {
        let s = seat(host);
        (i32::from(s.x), i32::from(s.y))
    };
    for r in 1..60 {
        for y in from.1 - r..=from.1 + r {
            for x in from.0 - r..=from.0 + r {
                let ok = f.cell(x, y).is_some_and(|c| c.wall() && c.loose())
                    && st.deposit_at(x, y).is_none()
                    && [(0, 1), (1, 0), (-1, 0), (0, -1)]
                        .iter()
                        .any(|(dx, dy)| f.cell(x + dx, y + dy).is_some_and(|c| c.open() && c.fluid == 0));
                if ok {
                    return (x, y);
                }
            }
        }
    }
    panic!("no plain rock");
}

fn ore_head(host: &Run, want: Option<&str>) -> ((i32, i32), &'static str) {
    let st = host.caves.field_of(1).stratum().unwrap();
    let d = st
        .deposits
        .iter()
        .find(|d| {
            let g = st.palette[usize::from(d.ore)];
            want.map_or(strata::is_ore(g), |w| g == w)
        })
        .expect("an ore body");
    (d.head, st.palette[usize::from(d.ore)])
}

#[test]
fn rock_below_goes_into_the_pack_as_the_layers_own_good() {
    let mut host = host_below(9, 3);
    let rock = plain_rock(&host);
    let country = host.caves.field_of(1).stratum().unwrap().palette[0];
    swing_until_broken(&mut host, rock, 12);
    let s = seat(&host);
    assert_eq!(s.stone, [0; 4], "not the authored cave's stone");
    assert_eq!(s.haul[strata::good_index(country).unwrap()], 1, "{country}");
    assert_eq!(s.hauled(), 1);
}

#[test]
fn ore_comes_out_as_ore_and_a_rich_body_gives_two() {
    let mut host = host_below(9, 3);
    let (head, ore) = ore_head(&host, None);
    let rich = host.caves.field_of(1).stratum().unwrap().deposit_at(head.0, head.1).unwrap().richness;
    swing_until_broken(&mut host, head, 12);
    let s = seat(&host);
    let want = if rich >= 3 { 2 } else { 1 };
    assert_eq!(s.haul[strata::good_index(ore).unwrap()], want, "{ore} richness {rich}");
    assert!(host.seat_notices.iter().any(|(id, l)| *id == 1 && l.starts_with('+')), "{:?}", host.seat_notices);
}

#[test]
fn rock_harder_than_the_pick_rings_and_a_better_pick_cuts_it() {
    let mut host = host_below(5, 11);
    assert_eq!(strata::tier_of(11), 2);
    let rock = plain_rock(&host);
    let swings = swing_until_broken(&mut host, rock, 10);
    assert!(host.caves.field_of(1).cell(rock.0, rock.1).is_some_and(|c| c.wall()), "a spade broke tier-2 rock");
    assert_eq!(swings, 10);
    assert!(host.seat_notices.iter().any(|(id, l)| *id == 1 && l.contains("TIER 2 PICK")));
    seat_mut(&mut host).tool = 2;
    let swings = swing_until_broken(&mut host, rock, 10);
    assert!(host.caves.field_of(1).cell(rock.0, rock.1).is_some_and(|c| !c.wall()));
    assert_eq!(swings, u32::from(strata::swings_for(2)));
}

#[test]
fn a_better_pick_takes_fewer_swings() {
    let mut a = host_below(5, 3);
    let rock = plain_rock(&a);
    let plain = swing_until_broken(&mut a, rock, 12);
    let mut b = host_below(5, 3);
    seat_mut(&mut b).tool = 3;
    let fast = swing_until_broken(&mut b, rock, 12);
    assert!(fast < plain, "tier 3 took {fast}, the spade {plain}");
    assert_eq!(fast, 1);
}

#[test]
fn ore_pushes_rock_out_of_a_full_pack() {
    let mut s = Seat::at(0, 0.0, 0.0, false);
    for _ in 0..s.holds() {
        assert_eq!(s.stow("flint", 1), 1);
    }
    assert_eq!(s.room(), 0);
    assert_eq!(s.stow("flint", 1), 0, "a full pack takes no more rock");
    assert_eq!(s.stow("iron-ore", 1), 1, "ore goes in");
    assert_eq!(s.haul[strata::good_index("iron-ore").unwrap()], 1);
    assert_eq!(s.hauled(), s.holds());
    let mut t = Seat::at(0, 0.0, 0.0, false);
    for _ in 0..t.holds() {
        t.stow("coal", 1);
    }
    assert_eq!(t.stow("iron-ore", 1), 0, "ore never pushes out ore");
}

#[test]
fn the_haul_goes_to_the_pithead_and_into_the_kingdom() {
    let mut host = host_below(9, 3);
    {
        let s = seat_mut(&mut host);
        s.stow("iron-ore", 2);
        s.stow("coal", 1);
        s.stow("flint", 1);
    }
    host.move_to_layer(1, 0);
    let exit = exit_cell(host.caves.seed);
    {
        let s = host.caves.seats.get_mut(&1).unwrap();
        s.place(exit.0 as i32, exit.1 - 1 as i32);
        s.cool = 0;
    }
    let down = Input { move_y: 1, ..Input::default() };
    for _ in 0..20 {
        host.step(&BTreeMap::from([(1, down), (2, Input::default())]));
        if !host.caves.inside(1) {
            break;
        }
    }
    assert!(!host.caves.inside(1), "the knight walked out");
    let pit = &host.home.strata.pithead;
    assert_eq!(pit.get("iron-ore"), Some(&2), "{pit:?}");
    assert_eq!(pit.get("coal"), Some(&1));
    let c = crate::kingdom::catalog();
    host.home.industry.found_hillside(c, host.seed);
    let iron_before = host.home.industry.amount("iron-ore");
    host.drain_pithead();
    assert_eq!(host.home.industry.amount("iron-ore"), iron_before + 2);
    assert!(!host.home.strata.pithead.contains_key("iron-ore"));
}

#[test]
fn a_blast_below_never_opens_the_rim() {
    let mut host = host_below(5, 3);
    let st = host.caves.field_of(1).stratum().unwrap();
    let mut spot = None;
    'find: for y in 3..world::MAP_H - 3 {
        for x in [3, world::MAP_W - 4] {
            if st.cave.at(x, y).is_some_and(|c| c.open() && c.fluid == 0) {
                spot = Some((x, y));
                break 'find;
            }
        }
    }
    let Some((x, y)) = spot else { return };
    {
        let s = seat_mut(&mut host);
        s.place(x as i32, y as i32);
        s.magic = world::MAGIC_MAX;
    }
    let dx = if x < 10 { -1 } else { 1 };
    let cast = Input { cast: 1, aim_x: dx, ..Input::default() };
    for _ in 0..(u32::from(BLAST_EVERY) * 3) {
        host.step(&BTreeMap::from([(1, cast), (2, Input::default())]));
    }
    let f = host.caves.field_of(1);
    for yy in 0..world::MAP_H {
        for xx in [0, 1, world::MAP_W - 2, world::MAP_W - 1] {
            assert!(f.cell(xx, yy).is_some_and(|c| c.wall()), "the rim opened at {xx},{yy}");
        }
    }
}

fn ready_kingdom(host: &mut Run) {
    let c = crate::kingdom::catalog();
    host.home.industry.found_hillside(c, host.seed);
    for name in c.resources.keys() {
        host.home.industry.stock.insert(name.clone(), 40);
    }
}

fn under_a_vein(host: &Run) -> Option<((i32, i32), u8)> {
    let f = host.caves.field_of(1);
    let st = f.stratum()?;
    for body in &st.deposits {
        if !strata::is_ore(st.palette[usize::from(body.ore)]) {
            continue;
        }
        for &(x, y) in &body.cells {
            let below = (x, y + 1);
            if f.cell(below.0, below.1).is_some_and(|c| c.open() && c.fluid == 0)
                && below != f.ground().way_up()
                && below != f.ground().way_down()
            {
                return Some((below, body.index));
            }
        }
    }
    None
}

fn press_e(host: &mut Run) {
    host.step(&BTreeMap::from([(1, Input { interact: true, ..Input::default() }), (2, Input::default())]));
    host.step(&BTreeMap::from([(1, Input::default()), (2, Input::default())]));
}

fn hold_e(host: &mut Run) {
    for _ in 0..BUILD_HOLD + 1 {
        host.step(&BTreeMap::from([(1, Input { interact: true, ..Input::default() }), (2, Input::default())]));
    }
    host.step(&BTreeMap::from([(1, Input::default()), (2, Input::default())]));
}

fn under_vein_run() -> (Run, u8) {
    for seed in [9u64, 5, 7, 11, 13, 21] {
        for depth in [2u16, 3, 5, 7, 9] {
            let mut host = host_below(seed, depth);
            if let Some((stand, body)) = under_a_vein(&host) {
                let s = seat_mut(&mut host);
                s.place(stand.0 as i32, stand.1 as i32);
                return (host, body);
            }
        }
    }
    panic!("no vein with a south face in the seeds tried");
}

#[test]
fn a_vein_below_is_proven_by_lamplight_then_a_head_is_built_on_it() {
    let (mut host, body) = under_vein_run();
    ready_kingdom(&mut host);
    let timber = host.home.industry.amount("timber");
    let d = host.caves.depth_of(1).unwrap();
    host.caves.deep.get_mut(&d).unwrap().proven.clear();
    hold_e(&mut host);
    let st = host.caves.field_of(1).stratum().unwrap();
    let cells = st.deposits[usize::from(body)].cells.len();
    let seen = st.deposits[usize::from(body)]
        .cells
        .iter()
        .filter(|c| host.caves.field_of(1).proven.binary_search(c).is_ok())
        .count();
    assert!(seen >= usize::from(prove_at(cells)), "standing at its face, the lamp proves a body: {seen} of {cells}");
    assert_eq!(host.home.strata.heads.len(), 1, "{:?}", host.seat_notices);
    let h = &host.home.strata.heads[0];
    assert_eq!((h.layer, h.body), (d, body));
    assert!(h.left > 0 && h.pile == 0);
    assert!(host.home.industry.amount("timber") < timber, "the head was paid for");
    hold_e(&mut host);
    assert!(host.home.strata.heads[0].track.len() > 0 || host.home.strata.heads.len() == 1);
    assert_eq!(host.home.strata.heads.len(), 1);
}

#[test]
fn no_head_without_the_kingdom_or_without_proof() {
    let (mut host, _) = under_vein_run();
    let d = host.caves.depth_of(1).unwrap();
    hold_e(&mut host);
    assert!(host.home.strata.heads.is_empty());
    assert!(host.seat_notices.iter().any(|(_, l)| l.contains("FOUND THE KINGDOM")), "{:?}", host.seat_notices);
    let c = crate::kingdom::catalog();
    host.home.industry.found_hillside(c, host.seed);
    host.home.industry.stock.clear();
    host.caves.deep.get_mut(&d).unwrap().proven = host.caves.field_of(1).stratum().unwrap().deposits.iter().flat_map(|b| b.cells.clone()).collect();
    host.caves.deep.get_mut(&d).unwrap().proven.sort();
    hold_e(&mut host);
    assert!(host.home.strata.heads.is_empty());
    assert!(host.seat_notices.iter().any(|(_, l)| l.starts_with("A MINE HEAD WANTS")), "{:?}", host.seat_notices);
    host.home.industry.stock.insert("timber".into(), 99);
    host.home.industry.stock.insert("stone".into(), 99);
    press_e(&mut host);
    assert!(host.home.strata.heads.is_empty(), "a tap built a head");
}

#[test]
fn a_head_cuts_each_shift_into_its_pile_and_is_taken_up_by_hand() {
    let (mut host, _) = under_vein_run();
    ready_kingdom(&mut host);
    let d = host.caves.depth_of(1).unwrap();
    let mut f = host.caves.deep.get_mut(&d).unwrap();
    f.proven = f.stratum().unwrap().deposits.iter().flat_map(|b| b.cells.clone()).collect();
    f.proven.sort();
    hold_e(&mut host);
    assert_eq!(host.home.strata.heads.len(), 1);
    press_e(&mut host);
    assert!(host.caves.deep[&d].gauge_of(1).is_none());
    let cut = host.home.strata.heads[0].cut(strata::band_of(d).rate());
    host.cut_heads();
    host.cut_heads();
    assert_eq!(u32::from(host.home.strata.heads[0].pile), 2 * cut);
    let room = seat(&host).room();
    press_e(&mut host);
    let good = host.home.strata.heads[0].good.clone();
    let took = seat(&host).haul[strata::good_index(&good).unwrap()];
    assert_eq!(u32::from(took), (2 * cut).min(u32::from(room)));
    assert_eq!(u32::from(host.home.strata.heads[0].pile), 2 * cut - u32::from(took));
    for _ in 0..200 {
        host.cut_heads();
    }
    assert!(host.home.strata.heads[0].pile <= delving::PILE_MOST);
    host.home.strata.heads[0].pile = 0;
    host.home.strata.heads[0].left = 3;
    host.cut_heads();
    host.cut_heads();
    assert_eq!(host.home.strata.heads[0].left, 0);
    assert!(host.home.strata.heads[0].worked_out());
    assert_eq!(host.home.strata.heads[0].pile, 3, "it cut what was left and no more");
    let json = serde_json::to_string(&host.home.strata).unwrap();
    let back: delving::Delving = serde_json::from_str(&json).unwrap();
    assert_eq!(back.heads, host.home.strata.heads);
    assert!(back.valid());
}

fn head_run() -> Run {
    let (mut host, _) = under_vein_run();
    ready_kingdom(&mut host);
    host.home.industry.stock.insert("timber".into(), 2000);
    host.home.industry.stock.insert("plank".into(), 200);
    let d = host.caves.depth_of(1).unwrap();
    let f = host.caves.deep.get_mut(&d).unwrap();
    f.proven = f.stratum().unwrap().deposits.iter().flat_map(|b| b.cells.clone()).collect();
    f.proven.sort();
    hold_e(&mut host);
    assert_eq!(host.home.strata.heads.len(), 1, "{:?}", host.seat_notices);
    host
}

/// Track is laid by hand: tap E at the head to start a line, walk it a cell
/// at a time with E held, and let go. A line that starts at the head's face
/// and reaches the ladder is taken by the head as its track.
fn lay_track_by_hand(host: &mut Run) {
    let h = host.home.strata.heads[0].clone();
    let f = host.caves.field_of(1);
    let ladder = f.ground().landing();
    let start = (i32::from(h.front.0), i32::from(h.front.1));
    let open = |f: &crate::rules::caves::Field, at: (i32, i32)| {
        f.cell(at.0, at.1).is_some_and(|c| c.open() && c.fluid == crate::rules::caves::world::FLUID_NONE)
    };
    // find a path of open dry floor from the face to the ladder
    let mut back: BTreeMap<(i32, i32), (i32, i32)> = BTreeMap::new();
    let mut queue = std::collections::VecDeque::from([start]);
    back.insert(start, start);
    let mut goal = None;
    while let Some(at) = queue.pop_front() {
        if at == ladder {
            goal = Some(at);
            break;
        }
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let to = (at.0 + dx, at.1 + dy);
            if back.contains_key(&to) || !open(&f, to) {
                continue;
            }
            back.insert(to, at);
            queue.push_back(to);
        }
    }
    let Some(goal) = goal else { panic!("no floor path from {start:?} to the ladder {ladder:?}") };
    let mut path = vec![goal];
    let mut at = goal;
    while at != start {
        at = back[&at];
        path.push(at);
    }
    path.reverse();
    // stand on the head's face, where the line is to start
    let s = seat_mut(host);
    s.place(start.0, start.1);
    s.cool = 0;
    s.coast = 0;
    // start the line with a held E at the face
    host.home.strata.track = host.home.strata.track.max(120);
    // one held-E step starts the line; the walk below keeps E held
    // hold E through the whole start: the hold fires the line at BUILD_HOLD
    // and the same tick's tend_laying must not end it (E is still down)
    for _ in 0..BUILD_HOLD + 2 {
        host.step(&BTreeMap::from([(1, Input { interact: true, ..Input::default() })]));
    }
    // the deep field is swapped into place during its tick; read it where it lives
    assert!(host.caves.field_of(1).laying.contains_key(&1), "the hold started a line: {:?}", host.seat_notices);
    // walk the line cell by cell with E held
    let seat_at = |h: &Run| {
        let s = &h.caves.field_of(1).seats[&1];
        (i32::from(s.x), i32::from(s.y))
    };
    assert_eq!(seat_at(host), start);
    let most = host.home.strata.handlines.iter().find(|l| l.layer == host.caves.depth_of(1).unwrap()).map(|l| crate::rules::caves::handrails::LINE_CELLS_MOST).unwrap_or(96);
    let path: Vec<(i32, i32)> = path.into_iter().take(most).collect();
    for &next in &path[1..] {
        let here = seat_at(host);
        let (mx, my) = ((next.0 - here.0) as i8, (next.1 - here.1) as i8);
        for _ in 0..CELL_CROSS_TICKS as usize * 4 {
            host.step(&BTreeMap::from([(1, Input { move_x: mx, move_y: my, interact: true, ..Input::default() })]));
            if seat_at(host) == next {
                break;
            }
        }
        assert_eq!(seat_at(host), next, "walked the line to {next:?}: {:?}", host.seat_notices);
    }
    // let go: the head takes the finished line as its track
    host.step(&BTreeMap::from([(1, Input::default())]));
    assert_eq!(host.home.strata.heads[0].track, path.iter().map(|c| (c.0 as i16, c.1 as i16)).collect::<Vec<_>>(), "the head took the line: {:?}", host.seat_notices);
    // back at the face, a hold buys the first cart
    let face = (i32::from(host.home.strata.heads[0].front.0), i32::from(host.home.strata.heads[0].front.1));
    {
        let s = seat_mut(host);
        s.place(face.0, face.1);
        s.cool = 0;
        s.coast = 0;
    }
    hold_e(host);
    assert_eq!(host.home.strata.heads[0].carts, 1, "a cart on the hand-laid track: {:?}", host.seat_notices);
}

#[test]
fn track_is_laid_to_the_ladder_and_paid_by_the_cell_then_carts_go_on() {
    let mut host = head_run();
    lay_track_by_hand(&mut host);
    let timber = host.home.industry.amount("timber");
    let h = host.home.strata.heads[0].clone();
    assert!(!h.track.is_empty(), "{:?}", host.seat_notices);
    assert_eq!(*h.track.first().unwrap(), h.front, "the line starts at the head's face");
    for w in h.track.windows(2) {
        let (a, b) = (w[0], w[1]);
        assert_eq!((a.0 - b.0).abs() + (a.1 - b.1).abs(), 1, "the track is one unbroken line");
    }
    // a walk's line runs from the face as far as it was laid (capped at
    // LINE_CELLS_MOST); reaching the ladder or not is the walker's choice
    let reached = {
        let st = host.caves.field_of(1).stratum().unwrap();
        *h.track.last().unwrap() == (st.arrival.0 as i16, st.arrival.1 as i16)
    };
    assert!(h.track.len() <= crate::rules::caves::handrails::LINE_CELLS_MOST);
    if !reached {
        assert!(host.seat_notices.iter().any(|(_, l)| l.contains("THE HEAD'S TRACK")));
    }
    // the roll was paid at the bench and the first cart by the helper's hold;
    // the remaining carts here are paid from the kingdom's stores
    let spent = u32::from(haulage::CARTS_MOST - 1) * 10;
    // carts are bought at the head's face: stand there again
    {
        let f = host.caves.field_of(1);
        let face = (i32::from(h.front.0), i32::from(h.front.1));
        let _ = f;
        let s = seat_mut(&mut host);
        s.place(face.0, face.1);
        s.cool = 0;
        s.coast = 0;
    }
    for n in 2..=haulage::CARTS_MOST {
        hold_e(&mut host);
        assert_eq!(host.home.strata.heads[0].carts, n);
    }
    assert_eq!(host.home.industry.amount("timber"), timber - spent, "each cart from the kingdom's stores");
    hold_e(&mut host);
    assert_eq!(host.home.strata.heads[0].carts, haulage::CARTS_MOST, "no more than the most");
}

#[test]
fn a_shift_carries_ore_from_the_head_to_the_pithead_and_the_ledger() {
    let mut host = head_run();
    lay_track_by_hand(&mut host);
    let layer = host.home.strata.heads[0].layer;
    let good = host.home.strata.heads[0].good.clone();
    for d in 1..=layer {
        host.home.strata.lifts.insert(d, 4);
    }
    for _ in 0..(layer as usize + 6) {
        host.cut_heads();
    }
    let raised = host.home.strata.raised.get(&good).copied().unwrap_or(0);
    assert!(raised > 0, "nothing reached the pithead: {:?}", host.home.strata.heads[0].held);
    assert_eq!(u64::from(host.home.strata.heap.get(&good).copied().unwrap_or(0)), raised, "ore waits on the heap for its crew");
}

#[test]
fn the_heap_is_worked_out_by_the_pithead_crew_into_the_kingdom() {
    let mut host = head_run();
    lay_track_by_hand(&mut host);
    let layer = host.home.strata.heads[0].layer;
    let good = host.home.strata.heads[0].good.clone();
    for d in 1..=layer {
        host.home.strata.lifts.insert(d, 4);
    }
    for _ in 0..(layer as usize + 6) {
        host.cut_heads();
    }
    let heap = host.home.strata.heap.get(&good).copied().unwrap_or(0);
    assert!(heap > 0);
    assert!(host.works_id().is_none());
    host.feed_works();
    assert!(host.works_id().is_none());
    assert!(host.seat_notices.iter().any(|(_, l)| l.contains("CHARTER")), "{:?}", host.seat_notices);
    host.home.industry.researched = crate::kingdom::catalog().all_techs().map(|(k, _)| k.clone()).collect();
    host.feed_works();
    let works = host.works_id().unwrap_or_else(|| panic!("no works: {:?}", host.seat_notices));
    assert_eq!(host.home.industry.buildings[&works].plan, pithead::WORKS);
    let banked = host.home.industry.bank(pithead::CLAIM).and_then(|b| b.get(&good)).copied().unwrap_or(0);
    assert_eq!(banked, heap.min(pithead::BANK_SHIFT));
    if let Some(line) = super::codex::uses_of(&good) {
        assert!(host.seat_notices.iter().any(|(_, l)| *l == format!("IN THE KINGDOM NOW · {line}")), "{:?}", host.seat_notices);
    }
    assert_eq!(pithead::waiting(&host), heap);
    host.home.industry.buildings.get_mut(&works).unwrap().construction = 0;
    let made = |h: &Run| h.home.industry.produced.get(&good).copied().unwrap_or(0);
    let before = made(&host);
    let mut crewed = false;
    for _ in 0..900 {
        host.home.industry.advance_second(crate::kingdom::catalog());
        crewed |= matches!(host.works(), pithead::Works::Crewed(n, _) if n > 0);
    }
    assert!(crewed, "no crew came to the works");
    let status = host.home.industry.report(crate::kingdom::catalog()).status.get(&works).cloned();
    assert_eq!(status, Some(crate::kingdom::Status::Idle));
    assert!(made(&host) > before, "the crew worked nothing out: {:?}", host.home.industry.report(crate::kingdom::catalog()).status.get(&works));
    assert!(made(&host) - before <= heap.min(pithead::BANK_SHIFT), "never more than was banked");
    assert!(host.home.industry.valid(crate::kingdom::catalog()));
}

#[test]
fn a_heap_outrunning_a_full_crew_gets_a_second_works_with_its_own_claim() {
    let mut host = head_run();
    host.home.industry.researched = crate::kingdom::catalog().all_techs().map(|(k, _)| k.clone()).collect();
    let names: Vec<String> = crate::kingdom::catalog().resources.keys().cloned().collect();
    for name in names {
        host.home.industry.stock.insert(name, 400);
    }
    host.home.strata.heap.insert("iron-ore".into(), 50);
    host.feed_works();
    let first = host.works_id().expect("the first works");
    host.home.industry.buildings.get_mut(&first).unwrap().construction = 0;
    for _ in 0..900 {
        host.home.industry.advance_second(crate::kingdom::catalog());
        if matches!(host.works(), pithead::Works::Crewed(a, b) if a >= b) {
            break;
        }
    }
    assert!(matches!(host.works(), pithead::Works::Crewed(a, b) if a >= b), "{:?}", host.works());
    host.feed_works();
    let claims = pithead::claims_for(None);
    assert!(host.works_of(&claims[1]).is_none());
    host.home.strata.heap.insert("iron-ore".into(), pithead::MORE_WORKS_AT * 3);
    host.feed_works();
    let second = host.works_of(&claims[1]).unwrap_or_else(|| panic!("no second works: {:?}", host.seat_notices));
    assert_ne!(second, first);
    assert!(host.seat_notices.iter().any(|(_, l)| l.contains("SECOND PITHEAD WORKS")));
    assert!(host.home.industry.bank(&claims[1]).is_some());
    host.home.industry.buildings.remove(&second);
    host.home.strata.heap.insert("iron-ore".into(), pithead::MORE_WORKS_AT * 3);
    host.feed_works();
    assert!(host.works_of(&claims[1]).is_some(), "{:?}", host.seat_notices);
    assert!(host.works_of(&claims[2]).is_none());
    assert!(host.home.industry.valid(crate::kingdom::catalog()));
}

#[test]
fn without_a_kingdom_the_heap_waits_and_the_works_say_why_once() {
    let mut host = head_run();
    host.home.strata.heap.insert("iron-ore".into(), 5);
    host.home.industry.stock.clear();
    host.seat_notices.clear();
    host.feed_works();
    host.feed_works();
    let said: Vec<_> = host.seat_notices.iter().filter(|(_, l)| l.contains("HEAP WAITS")).collect();
    assert_eq!(said.len(), host.players.len(), "said once to each: {:?}", host.seat_notices);
    assert_eq!(host.home.strata.heap.get("iron-ore"), Some(&5));
    assert!(host.works_id().is_none());
}

#[test]
fn a_track_under_rock_stops_the_carts_and_a_hold_lays_it_again() {
    let mut host = head_run();
    lay_track_by_hand(&mut host);
    let h = host.home.strata.heads[0].clone();
    let mid = h.track[h.track.len() / 2];
    let d = h.layer;
    {
        let f = host.caves.deep.get_mut(&d).unwrap();
        f.edit(i32::from(mid.0), i32::from(mid.1), |cave| {
            if let Some(c) = cave.at_mut(i32::from(mid.0), i32::from(mid.1)) {
                c.flags |= world::FL_WALL | world::FL_LOOSE;
            }
        });
    }
    host.cut_heads();
    assert_eq!(host.home.strata.heads[0].held, "TRACK BROKEN");
    {
        let f = host.caves.deep.get_mut(&d).unwrap();
        f.edit(i32::from(mid.0), i32::from(mid.1), |cave| {
            if let Some(c) = cave.at_mut(i32::from(mid.0), i32::from(mid.1)) {
                c.flags &= !(world::FL_WALL | world::FL_LOOSE);
            }
        });
    }
    let timber = host.home.industry.amount("timber");
    host.cut_heads();
    assert_ne!(host.home.strata.heads[0].held, "TRACK BROKEN", "cleared, it runs again");
    assert_eq!(host.home.industry.amount("timber"), timber);
}

#[test]
fn holding_e_at_an_open_shaft_raises_its_lift_and_does_not_climb() {
    let mut host = Run::new(9, 1, Some("Ash"));
    host.enter_cave(false);
    ready_kingdom(&mut host);
    let names: Vec<String> = crate::kingdom::catalog().resources.keys().cloned().collect();
    for name in names {
        host.home.industry.stock.insert(name, 500);
    }
    let shaft = shaft_cell(host.caves.seed);
    {
        let s = host.caves.seats.get_mut(&1).unwrap();
        s.place(shaft.0 as i32, shaft.1 as i32);
    }
    hold_e(&mut host);
    assert_eq!(host.caves.depth_of(1), Some(0), "holding E did not climb");
    assert_eq!(host.home.strata.engine, 1, "{:?}", host.seat_notices);
    hold_e(&mut host);
    assert_eq!(host.home.strata.engine, 2);
    let w = haulage::working_lifts(&host.home.strata.lifts, host.home.strata.engine, 20);
    assert_eq!(w.get(&15), Some(&1));
    assert_eq!(w.get(&16), None);
    assert!(haulage::served(&host.home.strata.lifts, 2, 15) && !haulage::served(&host.home.strata.lifts, 2, 16));
    host.home.strata.sunk = 20;
    host.home.strata.lifts.insert(18, 1);
    host.home.strata.lifts.insert(3, 4);
    let w = haulage::working_lifts(&host.home.strata.lifts, host.home.strata.engine, 20);
    assert_eq!((w.get(&18), w.get(&3)), (Some(&1), Some(&4)));
    assert!(host.home.strata.valid());
}

#[test]
#[ignore = "writes haulage stills to ANGEL_DESCENT_STILLS"]
fn write_haulage_stills() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut host = head_run();
    hold_e(&mut host);
    for _ in 0..3 {
        hold_e(&mut host);
    }
    let layer = host.home.strata.heads[0].layer;
    for d in 1..=layer {
        host.home.strata.lifts.insert(d, 1);
    }
    for _ in 0..4 {
        host.cut_heads();
    }
    let (w, h) = party::seat_size();
    for (n, ticks) in [(0, 0), (1, 23), (2, 47)] {
        for _ in 0..ticks {
            host.step(&BTreeMap::from([(1, Input::default()), (2, Input::default())]));
        }
        let im = seat_frame(&host, w as i32, h as i32, Some(1));
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes())
            .unwrap()
            .save(dir.join(format!("haul-{n}.png")))
            .unwrap();
    }
    let mid = host.home.strata.heads[0].track[host.home.strata.heads[0].track.len() / 2];
    {
        let s = seat_mut(&mut host);
        s.x = mid.0 + 1;
        s.y = mid.1;
    }
    for n in 0..4 {
        for _ in 0..17 {
            host.step(&BTreeMap::from([(1, Input::default()), (2, Input::default())]));
        }
        let im = seat_frame(&host, w as i32, h as i32, Some(1));
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes())
            .unwrap()
            .save(dir.join(format!("haul-mid-{n}.png")))
            .unwrap();
    }
    let st = host.caves.field_of(1).stratum().unwrap();
    let s = seat_mut(&mut host);
    s.place(st.arrival.0 + 2 as i32, st.arrival.1 as i32);
    host.step(&BTreeMap::from([(1, Input::default()), (2, Input::default())]));
    let im = seat_frame(&host, w as i32, h as i32, Some(1));
    image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join("haul-ladder.png")).unwrap();
}

#[test]
fn a_new_heads_core_is_assayed_on_the_gauge() {
    use super::assay::{Gauge, PERIOD, WINDOW};
    let g = Gauge::new(0, 100, 7, 2, 2);
    assert_eq!(g.needle(100), 0);
    assert_eq!(g.needle(100 + PERIOD / 2), 100);
    assert_eq!(g.needle(100 + PERIOD), 0);
    assert!((100..100 + PERIOD).any(|t| g.read(t) == 2), "the band is crossed");
    assert!((100..100 + PERIOD).any(|t| g.read(t) == 0));
    assert!(Gauge::new(0, 0, 7, 2, 3).half > Gauge::new(0, 0, 7, 2, 1).half, "a rich body reads true more easily");
    let mut host = head_run();
    let d = host.caves.depth_of(1).unwrap();
    let g = *host.caves.deep[&d].gauge_of(1).expect("the gauge is up");
    for _ in 0..PERIOD * 2 {
        let t = host.tick as u32 + 1;
        if g.read(t - 1) == 2 && g.read(t) == 2 && g.read(t + 1) == 2 {
            break;
        }
        host.step(&BTreeMap::from([(1, Input::default()), (2, Input::default())]));
    }
    press_e(&mut host);
    assert_eq!(host.home.strata.heads[0].assay, 2, "{:?}", host.seat_notices);
    assert!(host.caves.deep[&d].gauge_of(1).is_none());
    let base = delving::Head { assay: 0, ..host.home.strata.heads[0].clone() };
    assert_eq!(host.home.strata.heads[0].cut(4), base.cut(4) + 2);
    let mut idle = head_run();
    for _ in 0..WINDOW + 2 {
        idle.step(&BTreeMap::from([(1, Input::default()), (2, Input::default())]));
    }
    assert_eq!(idle.home.strata.heads[0].assay, 0);
    assert!(idle.caves.deep[&d].gauge_of(1).is_none());
}

fn ride_run(straight: i16) -> (Run, u16) {
    let mut host = head_run();
    let d = host.caves.depth_of(1).unwrap();
    press_e(&mut host);
    let f = host.home.strata.heads[0].front;
    let mut track = vec![f];
    for i in 1..=straight {
        track.push((f.0 + i, f.1));
    }
    let corner = *track.last().unwrap();
    for j in 1..=6 {
        track.push((corner.0, corner.1 + j));
    }
    let h = &mut host.home.strata.heads[0];
    h.track = track;
    h.carts = 1;
    h.pile = 10;
    (host, d)
}

fn dash(host: &mut Run, on: bool) {
    host.step(&BTreeMap::from([(1, Input { dash: on, ..Input::default() }), (2, Input::default())]));
}

#[test]
fn a_cart_run_braked_at_the_bend_is_clean_and_lands_its_load_with_a_bonus() {
    use super::cartrun::{bends, WINDOW_CELLS};
    assert_eq!(bends(&[(0, 0), (1, 0), (2, 0), (2, 1), (2, 2)]), vec![2]);
    let (mut host, d) = ride_run(14);
    dash(&mut host, true);
    dash(&mut host, false);
    assert!(host.caves.deep[&d].rides.contains_key(&1), "{:?}", host.seat_notices);
    assert_eq!(host.home.strata.heads[0].pile, 2, "eight into the cart");
    for _ in 0..400 {
        let Some(r) = host.caves.deep[&d].rides.get(&1).copied() else { break };
        let ahead = r.bend_ahead(&host.home.strata.heads[0].track);
        let brake = ahead.is_some_and(|(_, off)| off <= WINDOW_CELLS) && !r.braked;
        dash(&mut host, brake);
        if brake {
            dash(&mut host, false);
        }
    }
    assert!(!host.caves.deep[&d].rides.contains_key(&1));
    assert!(host.seat_notices.iter().any(|(_, l)| l.starts_with("A CLEAN RUN")), "{:?}", host.seat_notices);
    let landed = host.home.strata.landings.get(&d).and_then(|l| l.get(&host.home.strata.heads[0].good)).copied().unwrap_or(0);
    assert_eq!(landed, 8 + 2, "the load and two for the bend braked");
    let best = host.home.strata.run_bests.get(&0).copied().expect("a clean run's time is kept");
    assert!(best > 0 && best < 400);
}

#[test]
fn a_straight_run_brings_its_load_home_with_no_bonus_and_a_full_landing_keeps_it() {
    let (mut host, d) = ride_run(14);
    let t = host.home.strata.heads[0].track.clone();
    let straight: Vec<(i16, i16)> = t.iter().copied().take_while(|c| c.1 == t[0].1).collect();
    assert!(straight.len() >= 2);
    host.home.strata.heads[0].track = straight;
    dash(&mut host, true);
    dash(&mut host, false);
    for _ in 0..400 {
        if !host.caves.deep[&d].rides.contains_key(&1) {
            break;
        }
        dash(&mut host, false);
    }
    let good = host.home.strata.heads[0].good.clone();
    let landed = host.home.strata.landings.get(&d).and_then(|l| l.get(&good)).copied().unwrap_or(0);
    assert_eq!(landed, 8, "a straight run mints nothing");
    let fill = super::haulage::LANDING_MOST - 3;
    host.home.strata.landings.insert(d, BTreeMap::from([("stone".to_string(), fill)]));
    host.home.strata.heads[0].left = 0;
    host.home.strata.heads[0].pile = 10;
    let pile = host.home.strata.heads[0].pile;
    let face = host.home.strata.heads[0].front;
    let seat = host.caves.deep.get_mut(&d).unwrap().seats.get_mut(&1).unwrap();
    seat.x = face.0;
    seat.y = face.1;
    dash(&mut host, true);
    dash(&mut host, false);
    host.home.strata.heads[0].carts = 0;
    for _ in 0..400 {
        if !host.caves.deep[&d].rides.contains_key(&1) {
            break;
        }
        dash(&mut host, false);
    }
    let took = pile.min(super::cartrun::RUN_LOAD);
    assert_eq!(host.home.strata.landings[&d][&good], 3);
    assert_eq!(host.home.strata.heads[0].pile, pile - took + (took - 3), "nothing lost to a full landing");
}

#[test]
fn a_bend_taken_flat_out_throws_the_cart_off_the_rails() {
    let (mut host, d) = ride_run(14);
    dash(&mut host, true);
    dash(&mut host, false);
    for _ in 0..400 {
        if !host.caves.deep[&d].rides.contains_key(&1) {
            break;
        }
        dash(&mut host, false);
    }
    assert!(host.seat_notices.iter().any(|(_, l)| l.starts_with("OFF THE RAILS")), "{:?}", host.seat_notices);
    assert_eq!(host.home.strata.heads[0].pile, 10 - 8 / 3, "most of the load fell back to the pile");
    let d = host.caves.depth_of(1).unwrap();
    let lying: u32 = host.caves.deep[&d].nuggets.iter().map(|g| u32::from(g.n)).sum();
    let landed = host.home.strata.landings.get(&d).map(|l| l.values().sum::<u32>()).unwrap_or(0);
    assert_eq!(lying + landed.min(8 / 3), 8 / 3, "and a third lies about the bend");
}

#[test]
fn no_ride_from_an_empty_pile() {
    let (mut host, d) = ride_run(4);
    host.home.strata.heads[0].pile = 0;
    dash(&mut host, true);
    assert!(!host.caves.deep[&d].rides.contains_key(&1));
    assert!(host.seat_notices.iter().any(|(_, l)| l.contains("PILE IS EMPTY")));
}

#[test]
#[ignore = "writes a still of a head's adit: ANGEL_DESCENT_STILLS=<dir>"]
fn write_adit_still() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let mut host = head_run();
    let d = host.caves.depth_of(1).unwrap();
    let f = host.home.strata.heads[0].front;
    {
        let s = host.caves.deep.get_mut(&d).unwrap().seats.get_mut(&1).unwrap();
        s.x = f.0 + 3;
        s.y = f.1 + 3;
    }
    for _ in 0..3 {
        host.step(&BTreeMap::from([(1, Input::default()), (2, Input::default())]));
    }
    let (w, h) = party::seat_size();
    let im = seat_frame(&host, w as i32, h as i32, Some(1));
    image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join("adit.png")).unwrap();
}
