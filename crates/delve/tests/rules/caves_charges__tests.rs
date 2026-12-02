//! Charges and fuses: set at a face, paid out by holding X, blown when the
//! fuse burns down, volleys, chains, and the knight too close thrown back.

use super::charges::{self, Charge, FUSE_LONG, FUSE_SHORT};
use super::*;
use crate::rules::Run;

fn host_below(seed: u64, depth: u16) -> Run {
    let mut host = Run::new(seed, 1, Some("Ash"));
    host.enter_cave(false);
    host.caves.sunk = host.caves.sunk.max(depth);
    host.move_to_layer(1, depth);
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

fn face(host: &Run, d: u16) -> (i32, i32) {
    let f = &host.caves.deep[&d];
    let st = f.stratum().unwrap();
    for y in 6..world::MAP_H - 6 {
        for x in 6..world::MAP_W - 6 {
            if mines::chebyshev((x, y), st.arrival) < 14 {
                continue;
            }
            let solid = charges::reach_of((x, y)).all(|(cx, cy)| f.cell(cx, cy).is_some_and(|c| c.wall() && !c.hard()) && st.tier_at(cx, cy) <= 1);
            if solid {
                return (x, y);
            }
        }
    }
    panic!("no face");
}

fn walls_in_reach(host: &Run, d: u16, at: (i32, i32)) -> usize {
    let f = &host.caves.deep[&d];
    charges::reach_of(at).filter(|(x, y)| f.cell(*x, *y).is_some_and(|c| c.wall())).count()
}

#[test]
fn the_fuse_pays_out_as_x_is_held_between_its_shortest_and_longest() {
    assert_eq!(charges::fuse_for(0), FUSE_SHORT);
    assert_eq!(charges::fuse_for(30), 90);
    assert_eq!(charges::fuse_for(1000), FUSE_LONG);
}

#[test]
fn a_charge_burns_down_breaks_the_rock_round_it_and_its_setter_takes_the_goods() {
    let mut host = host_below(9, 3);
    host.home.strata.charges = 2;
    let at = face(&host, 3);
    let before = walls_in_reach(&host, 3, at);
    on_layer(&mut host, 3, |h| h.set_charge(1, at, 60));
    assert_eq!(host.home.strata.charges, 1);
    assert_eq!(host.caves.deep[&3].charges_set().len(), 1);
    let hauled = host.caves.deep[&3].seats[&1].hauled();
    host.tick += 59;
    on_layer(&mut host, 3, |h| h.tick_charges());
    assert_eq!(walls_in_reach(&host, 3, at), before);
    host.tick += 1;
    on_layer(&mut host, 3, |h| h.tick_charges());
    assert_eq!(walls_in_reach(&host, 3, at), 0, "every cell in reach broke");
    assert!(host.caves.deep[&3].charges_set().is_empty());
    assert!(host.caves.deep[&3].seats[&1].hauled() > hauled, "the setter took up the goods");
    assert!(host.seat_notices.iter().any(|(_, l)| l.starts_with("BLAST:")), "{:?}", host.seat_notices);
    assert!(host.home.strata.valid());
}

#[test]
fn two_charges_together_are_a_volley_and_one_sets_off_the_other() {
    let mut host = host_below(9, 3);
    host.home.strata.charges = 4;
    let at = face(&host, 3);
    let beside = (at.0 + 1, at.1);
    on_layer(&mut host, 3, |h| {
        h.set_charge(1, at, 45);
        h.set_charge(1, beside, 180);
    });
    host.tick += 45;
    on_layer(&mut host, 3, |h| h.tick_charges());
    assert!(host.caves.deep[&3].charges_set().is_empty(), "the second went up with the first");
    assert!(host.seat_notices.iter().any(|(_, l)| l.starts_with("A VOLLEY OF 2")), "{:?}", host.seat_notices);
}

#[test]
fn a_knight_in_the_blast_is_thrown_to_the_ladder() {
    let mut host = host_below(9, 3);
    host.home.strata.charges = 1;
    let at = face(&host, 3);
    {
        let s = host.caves.deep.get_mut(&3).unwrap().seats.get_mut(&1).unwrap();
        s.place(at.0 as i32, at.1 + 1 as i32);
        s.stow("coal", 4);
    }
    on_layer(&mut host, 3, |h| {
        h.caves.charges.push(Charge { x: at.0 as i16, y: at.1 as i16, lit: 0, blows: 0, by: 2 });
        h.tick_charges();
    });
    let s = host.caves.deep[&3].seats[&1];
    let landing = host.caves.deep[&3].ground().landing();
    assert!(mines::chebyshev((i32::from(s.x), i32::from(s.y)), landing) <= 8);
    assert_eq!(s.hauled(), 2, "half the pack spilt");
}

#[test]
fn without_charges_or_at_open_floor_nothing_is_set() {
    let mut host = host_below(9, 3);
    let at = face(&host, 3);
    on_layer(&mut host, 3, |h| h.set_charge(1, at, 60));
    assert!(host.caves.deep[&3].charges_set().is_empty());
    assert!(host.seat_notices.iter().any(|(_, l)| l.contains("NO CHARGES")));
    host.home.strata.charges = 1;
    let landing = host.caves.deep[&3].ground().landing();
    on_layer(&mut host, 3, |h| h.set_charge(1, landing, 60));
    assert_eq!(host.home.strata.charges, 1, "no charge goes in open floor");
}

#[test]
fn holding_x_at_a_face_lays_a_longer_fuse_and_letting_go_lights_it() {
    use crate::rules::Input;
    use std::collections::BTreeMap;
    let mut host = host_below(9, 3);
    host.home.strata.charges = 3;
    let at = face(&host, 3);
    on_layer(&mut host, 3, |h| {
        let (x, y) = (at.0, at.1 + 3);
        h.caves.edit(x, y, |cave| {
            if let Some(c) = cave.at_mut(x, y) {
                c.flags &= !(world::FL_WALL | world::FL_HARD | world::FL_LOOSE);
            }
        });
    });
    let target = (at.0, at.1 + 2);
    {
        let s = host.caves.deep.get_mut(&3).unwrap().seats.get_mut(&1).unwrap();
        s.place(target.0 as i32, target.1 + 1 as i32);
        s.face = 3;
        s.cool = 0;
    }
    let step = |h: &mut Run, bomb: bool| h.step(&BTreeMap::from([(1, Input { bomb, ..Input::default() }), (2, Input::default())]));
    for _ in 0..30 {
        step(&mut host, true);
    }
    assert_eq!(host.caves.deep[&3].bomb_held(1), Some(30));
    step(&mut host, false);
    let set = host.caves.deep[&3].charges_set();
    assert_eq!(set.len(), 1, "{:?}", host.seat_notices);
    assert_eq!((i32::from(set[0].x), i32::from(set[0].y)), target);
    assert_eq!(set[0].blows - set[0].lit, charges::fuse_for(30));
}

#[test]
fn powder_is_made_at_the_bench_three_charges_at_a_time() {
    use crate::rules::Input;
    use std::collections::BTreeMap;
    let mut host = Run::new(7, 1, Some("Ash"));
    host.enter_cave(false);
    let c = crate::kingdom::catalog();
    host.home.industry.found_hillside(c, host.seed);
    for name in c.resources.keys() {
        host.home.industry.stock.insert(name.clone(), 40);
    }
    let b = bench_cell(host.caves.seed);
    {
        let s = host.caves.seats.get_mut(&1).unwrap();
        s.place(b.0 as i32, b.1 + 1 as i32);
    }
    let e = |h: &mut Run, on: bool| h.step(&BTreeMap::from([(1, Input { interact: on, ..Input::default() }), (2, Input::default())]));
    for _ in 0..4 {
        e(&mut host, true);
        e(&mut host, false);
    }
    assert_eq!(host.bench_shown(1), Some(kit::Line::Powder));
    let saltpetre = host.home.industry.amount("saltpetre");
    for _ in 0..BUILD_HOLD + 2 {
        e(&mut host, true);
    }
    e(&mut host, false);
    assert_eq!(host.home.strata.charges, kit::MADE_POWDER, "{:?}", host.seat_notices);
    assert_eq!(host.home.industry.amount("saltpetre"), saltpetre - 2);
    assert_eq!(host.bench_shown(1), Some(kit::Line::Powder), "it stays on the powder to make more");
}

#[test]
#[ignore = "writes stills: ANGEL_DESCENT_STILLS=<dir>"]
fn write_charge_stills() {
    use crate::render::overworld::arena::{party, seat_frame};
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let save = |name: &str, im: &crate::ink::Img| {
        image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(name)).unwrap();
    };
    let screen = |host: &Run| {
        let (w, h) = party::seat_size();
        seat_frame(host, w as i32, h as i32, Some(1))
    };
    let mut host = host_below(9, 3);
    host.home.strata.charges = 6;
    let at = face(&host, 3);
    on_layer(&mut host, 3, |h| {
        for dy in 3..6 {
            for dx in -2..=2 {
                let (x, y) = (at.0 + dx, at.1 + dy);
                h.caves.edit(x, y, |cave| {
                    if let Some(c) = cave.at_mut(x, y) {
                        c.flags &= !(world::FL_WALL | world::FL_HARD | world::FL_LOOSE);
                        c.flags |= world::FL_SEEN;
                    }
                });
            }
        }
        h.set_charge(1, (at.0 - 1, at.1 + 2), 120);
        h.set_charge(1, (at.0 + 1, at.1 + 2), 120);
        h.caves.bomb_hold.insert(1, 40);
    });
    {
        let s = host.caves.deep.get_mut(&3).unwrap().seats.get_mut(&1).unwrap();
        s.place(at.0 as i32, at.1 + 4 as i32);
    }
    host.tick += 50;
    save("c3-fuses.png", &screen(&host));
    host.tick += 70;
    on_layer(&mut host, 3, |h| h.tick_charges());
    host.tick += 2;
    save("c3-volley.png", &screen(&host));
    let d = 3;
    host.home.strata.heads.push(delving::Head {
        layer: d, body: 0, face: (at.0 as i16, at.1 as i16), front: (at.0 as i16, at.1 as i16 + 4), good: "coal".into(),
        richness: 2, pile: 0, left: 100, who: 1, built: 0, carts: 0, track: Vec::new(), credit: 0, held: String::new(), water: 0, assay: 0,
    });
    let k = host.home.strata.heads.len() - 1;
    on_layer(&mut host, d, |h| h.raise_gauge(1, k));
    host.tick += 9;
    save("c3-assay.png", &screen(&host));
}

#[test]
fn ore_a_full_pack_cannot_take_lies_about_the_crater_to_be_taken_up() {
    use super::nuggets::NUGGETS_MOST;
    let mut host = host_below(9, 3);
    let landing = host.caves.deep[&3].ground().landing();
    on_layer(&mut host, 3, |h| h.scatter(landing, &[("coal", 5)]));
    let lying: u32 = host.caves.deep[&3].nuggets.iter().map(|g| u32::from(g.n)).sum();
    assert_eq!(lying, 5);
    for g in &host.caves.deep[&3].nuggets {
        assert!(host.caves.deep[&3].cell(i32::from(g.x), i32::from(g.y)).is_some_and(|c| c.open()));
    }
    let first = host.caves.deep[&3].nuggets[0].clone();
    {
        let s = host.caves.deep.get_mut(&3).unwrap().seats.get_mut(&1).unwrap();
        s.x = first.x;
        s.y = first.y;
    }
    let hauled = host.caves.deep[&3].seats[&1].hauled();
    on_layer(&mut host, 3, |h| h.tend_nuggets(1));
    assert!(host.caves.deep[&3].seats[&1].hauled() > hauled);
    assert!(host.caves.deep[&3].nuggets.iter().all(|g| mines::chebyshev((i32::from(g.x), i32::from(g.y)), (i32::from(first.x), i32::from(first.y))) > 1));
    on_layer(&mut host, 3, |h| h.scatter(landing, &[("coal", 400)]));
    assert!(host.caves.deep[&3].nuggets.len() <= NUGGETS_MOST);
    let on_floor: u32 = host.caves.deep[&3].nuggets.iter().map(|g| u32::from(g.n)).sum();
    let landed = host.home.strata.landings.get(&3).and_then(|l| l.get("coal")).copied().unwrap_or(0);
    assert!(landed > 0, "the overflow went to the landing");
    assert!(on_floor + landed <= 400 + 5);
}

#[test]
fn ore_thrown_about_never_lands_in_a_pocket_behind_rock_a_knight_cannot_walk_to() {
    let mut host = host_below(9, 3);
    let at = face(&host, 3);
    let beyond = (at.0 + 2, at.1);
    let hollow = |h: &mut Run, (x, y): (i32, i32)| {
        h.caves.edit(x, y, |cave| {
            if let Some(cell) = cave.at_mut(x, y) {
                cell.flags &= !(world::FL_WALL | world::FL_BRICK | world::FL_HARD | world::FL_LOOSE | world::FL_SEALED);
                cell.flags |= world::FL_RUBBLE;
                cell.fluid = 0;
            }
        });
    };
    on_layer(&mut host, 3, |h| {
        hollow(h, at);
        hollow(h, beyond);
    });
    assert!(host.caves.deep[&3].cell(at.0 + 1, at.1).is_some_and(|c| c.wall()), "rock between");
    assert!(host.caves.deep[&3].cell(beyond.0, beyond.1).is_some_and(|c| c.open()), "a floor a ring would reach");
    on_layer(&mut host, 3, |h| h.scatter(at, &[("coal", 6)]));
    let field = &host.caves.deep[&3];
    assert!(!field.nuggets.is_empty(), "some lies in the hollow it was thrown in");
    for g in &field.nuggets {
        assert_eq!((i32::from(g.x), i32::from(g.y)), at, "only the hollow it was thrown in: {g:?}");
    }
    let lying: u32 = field.nuggets.iter().map(|g| u32::from(g.n)).sum();
    let landed = host.home.strata.landings.get(&3).and_then(|l| l.get("coal")).copied().unwrap_or(0);
    assert!(lying < 6 && landed > 0 && lying + landed <= 6, "{lying} lying, {landed} at the landing");
}
