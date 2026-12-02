use super::*;
use std::collections::{BTreeSet, VecDeque};

fn site(seed: u32, tile: (i32, i32)) -> Site {
    Site { seed, world_seed: 4242, tile }
}

fn reach_from(s: &Stratum, from: (i32, i32)) -> Vec<bool> {
    let mut seen = vec![false; (MAP_W * MAP_H) as usize];
    let mut q = VecDeque::from([from]);
    seen[(from.1 * MAP_W + from.0) as usize] = true;
    while let Some((x, y)) = q.pop_front() {
        for (nx, ny) in world::neighbors(x, y) {
            if s.cave.at(nx, ny).is_some_and(|c| c.open()) {
                let i = (ny * MAP_W + nx) as usize;
                if !seen[i] {
                    seen[i] = true;
                    q.push_back((nx, ny));
                }
            }
        }
    }
    seen
}

#[test]
fn a_layer_is_the_same_on_every_machine() {
    let s = site(7, (100, 80));
    for depth in [1, 9, 33, 120] {
        let a = generate(&s, depth);
        let b = generate(&s, depth);
        assert_eq!(a.cave.fingerprint(), b.cave.fingerprint(), "depth {depth}");
        assert_eq!(a.deposits, b.deposits);
        assert_eq!(a.palette, b.palette);
        assert_eq!((a.arrival, a.downcast), (b.arrival, b.downcast));
    }
}

#[test]
fn layers_differ_from_each_other_and_from_other_caves() {
    let s = site(7, (100, 80));
    let one = generate(&s, 5).cave.fingerprint();
    let two = generate(&s, 6).cave.fingerprint();
    let other = generate(&site(8, (100, 80)), 5).cave.fingerprint();
    assert_ne!(one, two);
    assert_ne!(one, other);
}

#[test]
fn every_layer_can_be_crossed_from_its_landing_to_its_far_end() {
    for (seed, tile) in [(1, (20, 20)), (77, (140, 100)), (9001, (250, 190))] {
        let s = site(seed, tile);
        for depth in (1..=40).chain([99, 100, 101, 250, 1000]) {
            let st = generate(&s, depth);
            let landing = st.cave.at(st.arrival.0, st.arrival.1).copied().unwrap();
            assert!(landing.open() && landing.fluid == world::FLUID_NONE, "landing {seed}/{depth}");
            let seen = reach_from(&st, st.arrival);
            let far = (st.downcast.1 * MAP_W + st.downcast.0) as usize;
            assert!(seen[far], "far end unreachable {seed}/{depth}");
            for y in 0..MAP_H {
                for x in 0..MAP_W {
                    if st.cave.at(x, y).unwrap().open() {
                        assert!(seen[(y * MAP_W + x) as usize], "pocket at {x},{y} in {seed}/{depth}");
                    }
                }
            }
            assert!(st.open_cells() > 2500, "{seed}/{depth} has only {} open", st.open_cells());
        }
    }
}

#[test]
fn the_rim_cannot_be_dug_and_the_rest_can() {
    let st = generate(&site(3, (50, 50)), 12);
    for x in 0..MAP_W {
        assert!(st.cave.at(x, 0).unwrap().hard());
        assert!(st.cave.at(x, MAP_H - 1).unwrap().hard());
    }
    let inner_walls = (2..MAP_H - 2)
        .flat_map(|y| (2..MAP_W - 2).map(move |x| (x, y)))
        .filter(|&(x, y)| st.cave.at(x, y).unwrap().wall())
        .collect::<Vec<_>>();
    assert!(!inner_walls.is_empty());
    for (x, y) in inner_walls {
        let c = st.cave.at(x, y).unwrap();
        assert!(c.loose() && !c.hard(), "{x},{y}");
        assert_eq!(c.swings, swings_for(st.tier));
    }
}

#[test]
fn deposits_are_rock_beside_the_floor_and_marked_with_their_ore() {
    let s = site(11, (60, 140));
    for depth in [1, 7, 15, 26, 48, 77, 140] {
        let st = generate(&s, depth);
        assert!(st.palette.len() <= PALETTE_MAX);
        assert!(st.deposits.len() >= 4, "only {} bodies at {depth}", st.deposits.len());
        for d in &st.deposits {
            assert!(d.cells.len() >= 6);
            assert!(d.cells.contains(&d.head));
            assert!(
                world::neighbors(d.head.0, d.head.1).any(|(x, y)| st.cave.at(x, y).is_some_and(|c| c.open())),
                "head of {} not beside floor",
                d.index
            );
            for &(x, y) in &d.cells {
                let c = st.cave.at(x, y).unwrap();
                assert!(c.wall() && c.loose());
                assert_eq!(c.stone, d.ore);
                assert_eq!(st.deposit_at(x, y).map(|b| b.index), Some(d.index));
                assert_eq!(st.yield_at(x, y), Some(st.palette[usize::from(d.ore)]));
            }
            assert!(!near(d.head, st.arrival, 6), "a body at the landing");
        }
        let mut all = BTreeSet::new();
        for d in &st.deposits {
            for c in &d.cells {
                assert!(all.insert(*c));
            }
        }
    }
}

#[test]
fn every_ore_named_is_a_kingdom_resource() {
    let catalog = crate::kingdom::catalog();
    for p in PROVINCES {
        for r in REACHES {
            assert!(catalog.resources.contains_key(p.rock(r)), "{:?} rock {}", p, p.rock(r));
            for (ore, n) in p.column(r) {
                assert!(*n > 0);
                assert!(catalog.resources.contains_key(*ore), "{:?}/{:?} names {ore}", p, r);
            }
        }
    }
}

#[test]
fn the_world_has_every_province_and_they_come_in_blobs() {
    let mut seen = BTreeSet::new();
    let mut same_as_right = 0;
    let mut total = 0;
    for ty in (0..WORLD_H).step_by(4) {
        for tx in (0..WORLD_W).step_by(4) {
            let p = province_at(4242, (tx, ty));
            seen.insert(p);
            total += 1;
            if province_at(4242, (tx + 4, ty)) == p {
                same_as_right += 1;
            }
        }
    }
    assert_eq!(seen.len(), PROVINCES.len(), "{seen:?}");
    assert!(same_as_right * 10 > total * 8, "{same_as_right}/{total}");
}

#[test]
fn where_a_cave_is_sunk_decides_what_it_digs() {
    let mut by: Vec<((i32, i32), Province)> = Vec::new();
    for ty in (0..WORLD_H).step_by(9) {
        for tx in (0..WORLD_W).step_by(9) {
            let p = province_at(4242, (tx, ty));
            if !by.iter().any(|(_, q)| *q == p) {
                by.push(((tx, ty), p));
            }
        }
    }
    let iron = by.iter().find(|(_, p)| *p == Province::Ironroot).expect("ironroot somewhere").0;
    let rift = by.iter().find(|(_, p)| *p == Province::Rift).expect("rift somewhere").0;
    let a = generate(&site(5, iron), 15);
    let b = generate(&site(5, rift), 15);
    assert_eq!(a.province, Province::Ironroot);
    assert_eq!(b.province, Province::Rift);
    assert!(a.palette.contains(&"iron-ore"), "{:?}", a.palette);
    assert!(b.palette.iter().any(|o| *o == "ember" || *o == "sulphur"), "{:?}", b.palette);
    assert_ne!(a.palette[0], b.palette[0], "the country rock should differ");
}

#[test]
fn a_lode_shows_below_its_depth_and_only_near_it() {
    let lodes = lodes(4242);
    assert_eq!(lodes.len(), CRITICALS.iter().map(|c| c.lodes()).sum::<usize>());
    let mithril = lodes.iter().find(|l| l.what == Critical::Mithril).unwrap();
    let on_top = site(21, mithril.tile);
    assert!(on_top.criticals().contains(&(Critical::Mithril, 3)));
    let shallow = generate(&on_top, Critical::Mithril.from_depth() - 1);
    assert!(!shallow.palette.contains(&"mithril"));
    let deep = generate(&on_top, Critical::Mithril.from_depth());
    assert!(deep.palette.contains(&"mithril"), "{:?}", deep.palette);
    let body = deep.deposits.iter().find(|d| deep.palette[usize::from(d.ore)] == "mithril").unwrap();
    assert_eq!(deep.tier_at(body.head.0, body.head.1), deep.tier + 1, "critical rock is a tier harder");
    let far = (0..WORLD_H)
        .step_by(7)
        .flat_map(|y| (0..WORLD_W).step_by(7).map(move |x| (x, y)))
        .find(|t| lodes.iter().filter(|l| l.what == Critical::Mithril).all(|l| lode_richness(l, *t) == 0))
        .unwrap();
    let elsewhere = generate(&site(21, far), Critical::Mithril.from_depth() + 3);
    assert!(!elsewhere.palette.contains(&"mithril"));
}

#[test]
fn a_prospector_feels_lodes_before_standing_on_them() {
    let l = lodes(4242)[0];
    let near_by = (l.tile.0 + LODE_REACH + 10, l.tile.1);
    let felt = sense(4242, near_by);
    let hit = felt.iter().find(|(c, d, _)| *c == l.what && *d == LODE_REACH + 10).expect("felt");
    assert_eq!(hit.2, 0, "beyond its reach it trembles but gives nothing");
    assert!(sense(4242, l.tile).iter().any(|(c, d, r)| *c == l.what && *d == 0 && *r == 3));
}

#[test]
fn bands_follow_the_atlas_and_turn_over_below_a_hundred() {
    assert_eq!(band_of(1), Band::Rootbound);
    assert_eq!(band_of(10), Band::Rootbound);
    assert_eq!(band_of(11), Band::Ironfold);
    assert_eq!(band_of(100), Band::Unwritten);
    assert_eq!(band_of(101), Band::Ironfold);
    assert_eq!(band_of(190), Band::Unwritten);
    assert_eq!(band_of(191), Band::Ironfold);
    assert_eq!(band_of(281), Band::Ironfold);
    assert_eq!(tier_of(5), 1);
    assert_eq!(tier_of(101), 5);
    assert_eq!(reach_of(101), Reach::Abyssal);
    for b in BANDS {
        assert_eq!(band_of(b.top()), b);
        assert!(!b.hazards().is_empty());
    }
    let mut last = 0;
    for d in 1..=DEEPEST {
        assert!(tier_of(d) >= last);
        last = tier_of(d);
    }
}

#[test]
fn layers_are_shared_once_made() {
    let s = site(31, (10, 10));
    let a = stratum(&s, 4);
    let b = stratum(&s, 4);
    assert!(std::sync::Arc::ptr_eq(&a, &b));
    assert_eq!(stratum(&s, 0).depth, 1, "layer 0 is the authored cave, not a stratum");
}

#[test]
fn a_layer_is_made_quickly() {
    let s = site(99, (77, 77));
    let t = std::time::Instant::now();
    for d in 1..=6 {
        let _ = generate(&s, d * 13);
    }
    assert!(t.elapsed().as_secs_f32() < 12.0, "{:?}", t.elapsed());
}

#[test]
#[ignore = "writes layer maps to ANGEL_STRATA_MAPS"]
fn write_layer_maps() {
    let dir = std::env::var("ANGEL_STRATA_MAPS").unwrap_or_else(|_| "/tmp/strata-maps".into());
    std::fs::create_dir_all(&dir).unwrap();
    for (seed, tile, depth) in [(7, (100, 80), 1), (7, (100, 80), 15), (7, (100, 80), 47), (7, (100, 80), 160)] {
        let st = generate(&site(seed, tile), depth);
        let mut out = format!(
            "depth {depth} · {} · {} · tier {} · palette {:?}\n",
            st.band.name(),
            st.province.name(),
            st.tier,
            st.palette
        );
        for y in 0..MAP_H {
            for x in 0..MAP_W {
                let c = st.cave.at(x, y).unwrap();
                let ch = if (x, y) == st.arrival {
                    'A'
                } else if (x, y) == st.downcast {
                    'V'
                } else if let Some(d) = st.deposit_at(x, y) {
                    (b'a' + d.ore) as char
                } else if c.fluid == world::FLUID_WATER {
                    '~'
                } else if c.fluid == world::FLUID_LAVA {
                    '^'
                } else if c.fluid == world::FLUID_ACID {
                    '%'
                } else if c.wall() {
                    '#'
                } else {
                    ' '
                };
                out.push(ch);
            }
            out.push('\n');
        }
        std::fs::write(format!("{dir}/layer-{depth}.txt"), out).unwrap();
    }
}

#[test]
fn a_layer_is_mostly_rock_to_dig_with_caverns_through_it() {
    for (seed, tile) in [(1, (20, 20)), (77, (140, 100)), (9001, (250, 190))] {
        for depth in [1, 12, 25, 38, 44, 57, 66, 73, 85, 95, 130] {
            let st = generate(&site(seed, tile), depth);
            let open = st.open_cells() as f32 / (MAP_W * MAP_H) as f32;
            assert!((0.25..=0.5).contains(&open), "{seed}/{depth}: {open:.2} open");
        }
    }
}

#[test]
fn lakes_lie_still_in_their_basins() {
    let st = generate(&site(5, (30, 170)), 34);
    let wet = st.cave.world.cells.iter().filter(|c| c.fluid != world::FLUID_NONE).count();
    assert!(wet > 0, "the Brine has water");
    let mut cave = st.cave.clone();
    let before: Vec<(u8, u8)> = cave.world.cells.iter().map(|c| (c.fluid, c.amount)).collect();
    for _ in 0..60 {
        cave.step_sim();
    }
    let moved = cave
        .world
        .cells
        .iter()
        .zip(&before)
        .filter(|(c, b)| (c.fluid, c.amount) != **b)
        .count();
    assert!(moved * 10 <= wet, "{moved} of {wet} wet cells changed: lakes should be still");
}

#[test]
#[ignore = "prints how open layers are"]
fn print_openness() {
    let mut v = Vec::new();
    for seed in 1..40u32 {
        for depth in [1, 12, 25, 38, 44, 57, 66, 73, 85, 95, 130] {
            let st = generate(&site(seed, ((seed * 37 % 280) as i32, (seed * 53 % 200) as i32)), depth);
            v.push((st.open_cells() as f32 / (MAP_W * MAP_H) as f32, seed, depth));
        }
    }
    v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    eprintln!("min {:?}\nmax {:?}", &v[..5], &v[v.len() - 8..]);
    eprintln!("median {:?}", v[v.len() / 2]);
}

#[test]
fn every_hundred_down_adds_a_danger_and_richer_bodies() {
    assert_eq!(century(1), 0);
    assert_eq!(century(100), 0);
    assert_eq!(century(101), 1);
    assert_eq!(century(1000), 9);
    for d in [5u16, 55, 95] {
        assert_eq!(hazards_of(d), band_of(d).hazards().to_vec(), "the first hundred is the bands' own");
    }
    assert!(hazards_of(150).len() > band_of(150).hazards().len());
    assert!(hazards_of(650).len() >= hazards_of(150).len());
    let site = Site { seed: 7, world_seed: 99, tile: (60, 60) };
    let mean = |d: u16| {
        let st = stratum(&site, d);
        let ds = st.deposits.iter().filter(|b| !is_critical(st.palette[usize::from(b.ore)])).collect::<Vec<_>>();
        (ds.iter().map(|b| u32::from(b.richness)).sum::<u32>() * 100 / ds.len().max(1) as u32, ds.len())
    };
    let (shallow, n0) = mean(15);
    let (deep, n1) = mean(315);
    assert!(deep > shallow, "{deep} vs {shallow}");
    assert!(n1 >= n0, "{n1} bodies vs {n0}");
}
