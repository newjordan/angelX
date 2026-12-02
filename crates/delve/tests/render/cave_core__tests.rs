//! The core sample as a cut of the ground under the open cave.

use super::*;

/// A run whose shafts are sunk to `sunk`, with nothing reached below.
fn mine(seed: u32, sunk: u16) -> Run {
    let mut host = Run::new(u64::from(seed), 1, None);
    host.home.strata.sunk = sunk;
    host.caves.sunk = sunk;
    host
}

/// The letter a ramp was given in a cut.
fn letter(mine: &Cut, ramp: &[char]) -> u8 {
    mine.letters[ramp]
}

/// A tile of the map in a province, and the world seed it was found for.
fn tile_in(province: strata::Province) -> (u32, (i16, i16)) {
    let world = 0x5eed_9e01u32;
    for y in 8..strata::WORLD_H - 8 {
        for x in 8..strata::WORLD_W - 8 {
            if strata::province_at(world, (x, y)) == province {
                return (world, (x as i16, y as i16));
            }
        }
    }
    panic!("no {province:?} on the map");
}

fn head(layer: u16, good: &str) -> crate::rules::caves::delving::Head {
    crate::rules::caves::delving::Head {
        layer, body: 0, face: (20 + layer as i16 * 3, 5), front: (20 + layer as i16 * 3, 6), good: good.into(), richness: 2, pile: 4, left: 300, who: 1, built: 0,
        carts: 1, track: vec![(5, 6)], credit: 0, held: String::new(), water: 0, assay: 0,
    }
}

/// A block of a stratum's row that nothing but the ground is laid on: not
/// the shaft's slot, and on the knight's own layer not its rim.
fn ground(d: u16, focus: u16, x: i32, z: i32) -> bool {
    x != SHAFT && !(d == focus && (z == 0 || z == D - 1 || x == 0 || x == W - 1))
}

#[test]
fn the_core_is_soil_over_the_top_cave_over_a_break_over_the_window() {
    let host = mine(7, 40);
    let section = Section::new(40, 12);
    assert_eq!((*section.rows.start(), *section.rows.end()), (7, 16));
    let mine = cut(&host, &section, 12, 40);
    let stack = &mine.stack;
    let (turf, topsoil, earth) = (letter(&mine, TURF), letter(&mine, TOPSOIL), letter(&mine, EARTH));
    let top = section.top();
    assert_eq!(stack.y as i32, top);
    let cave = host.caves.view();
    // The soil lies over everything but the shaft's slot and the halls of
    // the top cave that lie wide enough to be opened to the sky.
    let sky = |x: i32, z: i32| x == SHAFT || under(&cave, x, z).hall();
    for z in 0..D {
        for x in 0..W {
            assert_eq!(stack.at(x, top - 1, z) == turf, !sky(x, z), "turf at {x},{z}");
            assert_eq!(stack.at(x, top - 2, z) == topsoil, !sky(x, z), "topsoil at {x},{z}");
        }
    }
    assert!((0..W).flat_map(|x| (0..D).map(move |z| (x, z))).any(|(x, z)| sky(x, z) && x != SHAFT), "the top cave is opened to the sky");
    // The top cave's slab keeps a floor under every block but the shaft's,
    // in earth, with its halls cut out of it.
    let cave_floor = section.floor(0);
    for z in 0..D {
        for x in 0..W {
            assert_eq!(stack.at(x, cave_floor, z) == 0, x == SHAFT, "the top cave's floor at {x},{z}");
            if x != SHAFT && under(&cave, x, z).hall() {
                assert_eq!(stack.at(x, cave_floor + 1, z), 0, "open to the sky at {x},{z}");
            }
        }
    }
    assert!((0..W).filter(|&x| x != SHAFT).flat_map(|x| (0..D).map(move |z| stack.at(x, cave_floor, z))).any(|l| l == earth), "in earth");
    // A break parts it from the window: the six strata passed over are not cut.
    assert_eq!(section.passed, 6);
    let brk = section.break_row().expect("a break");
    assert_eq!((brk, top), (section.deep * LAYER, section.deep * LAYER + BREAK + CAVE + SOIL));
    for x in 0..W {
        for z in 0..D {
            assert_eq!(stack.at(x, brk, z), 0, "the break is open at {x},{z}");
        }
    }
    // The shaft's slot runs up through the soil and every layer it reaches.
    for y in brk + BREAK..top {
        assert_eq!(stack.at(SHAFT, y, D / 2), 0, "the shaft at {y}");
    }
    // Near the ground there is no break: the first stratum lies right under
    // the top cave, and each stratum under the one before it.
    let shallow = Section::new(4, 2);
    assert_eq!((shallow.passed, shallow.break_row()), (0, None));
    assert_eq!(shallow.floor(1) + shallow.slab(1), shallow.floor(0), "the first stratum lies right under the top cave");
    assert_eq!((shallow.floor(2), shallow.floor(3), shallow.floor(4)), (2, 1, 0), "and the deeper lie lower");
    assert!((section.first + 1..=*section.rows.end()).all(|d| section.floor(d - 1) > section.floor(d)), "in a window too");
}

#[test]
fn a_layer_nobody_has_reached_is_solid_ground_and_one_reached_is_cut_from_its_stratum() {
    let host = mine(7, 40);
    let section = Section::new(40, 12);
    let site = host.caves.site();
    assert!(section.rows.clone().all(|d| strata::kept(&site, d).is_none()), "nothing reached below");
    let before = key(&host, &section, 40);
    let solid = cut(&host, &section, 12, 40);
    for d in section.rows.clone() {
        let lip = section.lip(d);
        assert!((0..W).flat_map(|x| (0..D).map(move |z| (x, z))).all(|(x, z)| !ground(d, 12, x, z) || solid.stack.at(x, lip, z) != 0), "layer {d} is solid ground");
    }
    // The game makes a layer when a knight reaches it: from then on the core
    // cuts it from the stratum, halls and lakes where they lie.
    let reached = strata::stratum(&site, 9);
    assert!(section.rows.clone().filter(|d| *d != 9).all(|d| strata::kept(&site, d).is_none()));
    assert_ne!(key(&host, &section, 40), before, "the core knows a layer was reached");
    let mine = cut(&host, &section, 12, 40);
    let stack = &mine.stack;
    let cave = host.caves.below(9, Default::default()).view();
    let lip = section.lip(9);
    let mut hollow = 0;
    for z in 0..D {
        for x in 0..W {
            if !ground(9, 12, x, z) {
                continue;
            }
            let under = under(&cave, x, z);
            match (1u8..4).find(|f| under.wet[usize::from(*f)] * 8 >= under.cells * 3) {
                // A lake lies in its hall, cut in its own fluid.
                Some(f) => assert_eq!(stack.at(x, lip, z), letter(&mine, fluid_ramp(f)), "the lake at {x},{z}"),
                // A dry hall wide enough is cut away; narrower ground stands.
                None => assert_eq!(stack.at(x, lip, z) == 0, under.hall(), "layer 9 at {x},{z}"),
            }
            hollow += usize::from(under.hall());
        }
    }
    assert!(hollow > 0, "the layer's halls are cut out");
    let rock = letter(&mine, &band_ramp(&reached));
    assert!((0..W).flat_map(|x| (0..D).map(move |z| stack.at(x, lip, z))).any(|l| l == rock), "in its province's rock");
    // Its ore bodies are notched on the walls of the cut.
    let mut notched = 0;
    for body in &reached.deposits {
        let (across, down) = middle(&body.cells);
        let (bx, bz) = (across.clamp(0, world::MAP_W - 1) * W / world::MAP_W, down.clamp(0, world::MAP_H - 1) * D / world::MAP_H);
        let (x, z) = nearest_wall(bx, bz);
        if stack.at(x, lip, z) == 0 {
            continue;
        }
        let ore = letter(&mine, &ore_ramp(reached.palette[usize::from(body.ore)]));
        assert_eq!(stack.at(x, lip, z), ore, "a body's notch at {x},{z}");
        notched += 1;
    }
    assert!(notched > 0, "the layer's ore bodies show");
    for d in section.rows.clone().filter(|d| *d != 9) {
        let lip = section.lip(d);
        assert!((0..W).flat_map(|x| (0..D).map(move |z| (x, z))).all(|(x, z)| !ground(d, 12, x, z) || stack.at(x, lip, z) != 0), "layer {d} is still solid ground");
    }
}

/// The ramp a reached layer is cut in: its province's rock in its band's
/// shade, as the cut takes it.
fn band_ramp(st: &strata::Stratum) -> Vec<char> {
    let ground = rock_ramp(st.province.rock(st.reach));
    if strata::BANDS.iter().position(|b| *b == st.band).unwrap_or(0) % 2 == 1 { bed(&ground) } else { ground }
}

#[test]
fn drawing_the_core_never_makes_a_layer() {
    // A seed of its own: no other test has reached below this cave.
    let host = mine(0xc0fe, 200);
    let section = Section::new(200, 160);
    let site = host.caves.site();
    let mut im = Img::new(PANEL_W + 8, PANEL_H + 8);
    for tick in [0u32, 98, 196, 294, 392, 784] {
        draw_orbit(&mut im, &host, 4, 4, 160, tick);
    }
    assert!(section.rows.clone().all(|d| strata::kept(&site, d).is_none()), "a picture made a layer nobody reached");
    assert!(im.get(4 + PANEL_W - 1, 5).is_some(), "the panel's frame stands where it always does");
    assert!(im.get(4 + PANEL_W, 5).is_none(), "and no further");
}

#[test]
fn the_shaft_the_head_and_the_knights_own_layer_are_marked() {
    let mut host = mine(7, 40);
    host.home.strata.heads.push(head(12, "coal"));
    host.home.strata.heads.push(head(14, "iron-ore"));
    host.home.strata.lifts.insert(13, 1);
    host.home.strata.pumps.insert(10, 3);
    let section = Section::new(40, 12);
    let mine = cut(&host, &section, 12, 40);
    let stack = &mine.stack;
    for d in section.rows.clone() {
        assert_eq!((stack.at(SHAFT, section.floor(d), 0), stack.at(SHAFT, section.floor(d), D - 1)), (0, 0), "the shaft goes down through layer {d}, front to back");
    }
    assert_eq!((stack.at(SHAFT, section.floor(0), D / 2), stack.at(SHAFT, section.floor(0) + 1, D / 2)), (0, 0), "and the top cave");
    assert_eq!(stack.at(SHAFT, section.top(), D / 2), 0, "the lattice stops above the soil");
    // A head is a wall of its ore through its layer.
    for (d, good) in [(12u16, "coal"), (14, "iron-ore")] {
        let ore = letter(&mine, &ore_ramp(good));
        let x = 1 + (i32::from(20 + d as i32 * 3) * (W - 3)) / world::MAP_W;
        let y = section.floor(d);
        assert_eq!((stack.at(x, y, D - 1), stack.at(x + 1, y, 0), stack.at(x, y, D / 2)), (ore, ore, ore), "layer {d}, front to back");
    }
    // The knight's own layer is rimmed in gold, and no other.
    let gold = letter(&mine, &['a', '4', '5']);
    let rim = section.floor(12);
    assert_eq!((stack.at(0, rim, 0), stack.at(W - 1, rim, D - 1), stack.at(W / 2, rim, 0), stack.at(0, rim, D / 2)), (gold, gold, gold, gold));
    assert_ne!(stack.at(W / 2, rim, D / 2), gold, "the rim is the layer's edges");
    assert_ne!(stack.at(W / 2, section.floor(11), D / 2), gold, "and no other layer's");
    assert_eq!((stack.at(SHAFT, rim, D / 2), stack.at(SHAFT, rim, 0)), (0, 0), "the shaft is cut through the rim");
    // A lift on layer 13 serves the shaft down from layer 12, and no other.
    let lift = letter(&mine, &['g', 'j', 'G', 'J', 'h']);
    for d in section.rows.clone() {
        let beside = stack.at(SHAFT + 1, section.floor(d), 0);
        assert_eq!(beside == lift, d == 12, "layer {d}");
    }
    // A pump stands on its layer at the cut's right wall.
    let pump = letter(&mine, &['s', 'S', 'u', 'U', 'V']);
    assert_eq!((stack.at(W - 2, section.floor(10), D - 1), stack.at(W - 2, section.floor(10), 0)), (pump, pump), "on layer 10, front and back");
    assert_ne!(stack.at(W - 2, section.floor(9), D - 1), pump, "and nowhere else");
}

#[test]
fn two_caves_of_one_shape_do_not_share_a_core() {
    let home = mine(7, 40);
    let here = home.caves.site().province();
    let other = strata::PROVINCES.into_iter().find(|p| *p != here).expect("another province");
    let (world, tile) = tile_in(other);
    let mut away = mine(7, 40);
    away.caves.mouth = Some(tile);
    away.caves.world = world;
    assert_eq!((home.home.strata.rev, home.home.strata.heads.len()), (away.home.strata.rev, away.home.strata.heads.len()), "the same shape of mine");
    assert_eq!(away.caves.site().province(), other);
    let section = Section::new(40, 12);
    assert_ne!(key(&home, &section, 40), key(&away, &section, 40), "the core knows which cave it cuts");
    let view = View { yaw: 0.7, ..VIEW };
    let reach = strata::reach_of(12);
    assert_ne!(rock_ramp(here.rock(reach)), rock_ramp(other.rock(reach)), "the two provinces' rock at this reach are not one ink");
    let (home_cut, away_cut) = (cut(&home, &section, 12, 40), cut(&away, &section, 12, 40));
    assert_ne!(home_cut.stack.render(view).0.rgb_bytes(), away_cut.stack.render(view).0.rgb_bytes());
    // Drawn one after the other, each cave's picture is its own.
    let mut first = Img::new(PANEL_W + 8, PANEL_H + 8);
    let mut second = Img::new(PANEL_W + 8, PANEL_H + 8);
    draw_orbit(&mut first, &home, 4, 4, 12, 0);
    draw_orbit(&mut second, &away, 4, 4, 12, 0);
    assert_ne!(first.rgb_bytes(), second.rgb_bytes(), "the second cave is not drawn with the first's picture");
    let mut again = Img::new(PANEL_W + 8, PANEL_H + 8);
    draw_orbit(&mut again, &home, 4, 4, 12, 0);
    assert_eq!(first.rgb_bytes(), again.rgb_bytes(), "and the first is itself again");
}

#[test]
fn the_core_is_one_cut_however_often_it_is_drawn() {
    let host = mine(9, 200);
    let mut a = Img::new(PANEL_W + 8, PANEL_H + 8);
    let mut b = Img::new(PANEL_W + 8, PANEL_H + 8);
    a.rect(0, 0, a.w, a.h, 's');
    b.rect(0, 0, b.w, b.h, 's');
    for tick in [0u32, 300, 600] {
        draw_orbit(&mut a, &host, 4, 4, 160, tick);
        draw_orbit(&mut b, &host, 4, 4, 160, tick);
    }
    assert_eq!(a.rgb_bytes(), b.rgb_bytes());
    let fresh = mine(9, 200);
    let mut c = Img::new(PANEL_W + 8, PANEL_H + 8);
    c.rect(0, 0, c.w, c.h, 's');
    for tick in [0u32, 300, 600] {
        draw_orbit(&mut c, &fresh, 4, 4, 160, tick);
    }
    assert_eq!(a.rgb_bytes(), c.rgb_bytes(), "and the same for a run made the same way");
}

#[test]
fn the_block_fits_the_panel_however_it_turns_and_however_deep_the_window() {
    for (focus, sunk) in [(0u16, 0u16), (2, 4), (12, 40), (47, 200), (160, 1000)] {
        let host = mine(7, sunk);
        let section = Section::new(sunk, focus);
        let stack = cut(&host, &section, focus, sunk).stack;
        for step in 0..STEPS {
            let view = View { yaw: 0.7 + step as f32 / STEPS as f32 * std::f32::consts::TAU, ..VIEW };
            let (pic, _) = stack.render(view);
            assert!(pic.w <= STACK_W, "the block is {}px wide at step {step}", pic.w);
            // Its foot line keeps the room it always had (seven rows, two
            // above the frame's foot).
            assert!(pic.h + TITLE + 10 <= PANEL_H, "the block is {}px deep at L{focus}", pic.h);
        }
        let frame = |tick: u32| {
            let mut im = Img::new(PANEL_W + 8, PANEL_H + 8);
            draw_orbit(&mut im, &host, 4, 4, focus, tick);
            (im.get(4 + PANEL_W - 1, 5), im.get(4 + PANEL_W, 5), im.get(4 + 1, 4 + PANEL_H - 1), im.get(4 + 1, 4 + PANEL_H))
        };
        for tick in [0u32, 32, 64, 96, 128, 160] {
            let (edge, past, foot, below) = frame(tick);
            assert!(edge.is_some() && past.is_none() && foot.is_some() && below.is_none(), "the panel ends where it always does at L{focus}, tick {tick}");
        }
    }
}

#[test]
fn the_depth_marks_never_overprint_however_the_block_turns() {
    for sunk in [40u16, 200] {
        for focus in 1..=sunk {
            let host = mine(7, sunk);
            let section = Section::new(sunk, focus);
            let stack = cut(&host, &section, focus, sunk).stack;
            for step in (0..STEPS).step_by(7) {
                let view = View { yaw: 0.7 + step as f32 / STEPS as f32 * std::f32::consts::TAU, ..VIEW };
                let mut marks = anchors(&stack, &section, focus, view);
                marks.sort_by_key(|m| m.1);
                for pair in marks.windows(2) {
                    assert!(pair[1].1 - pair[0].1 >= 7, "L{focus} step {step}: {:?} overprints {:?}", pair[0], pair[1]);
                }
                assert!(marks.iter().any(|m| m.2 == '5'), "the knight's own layer is named at L{focus}, step {step}");
                let mut words: Vec<&str> = marks.iter().map(|m| m.0.as_str()).collect();
                words.sort();
                let mut once = words.clone();
                once.dedup();
                assert_eq!(words, once, "a stratum is named once");
            }
        }
    }
}

#[test]
#[ignore = "writes the core's cut-away: ANGEL_DESCENT_STILLS=<dir>"]
fn write_core_cut_stills() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    std::fs::create_dir_all(&dir).unwrap();
    let home_province = mine(7, 0).caves.site().province();
    let other = strata::PROVINCES.into_iter().find(|p| *p != home_province).unwrap();
    let (world, tile) = tile_in(other);
    let began = std::time::Instant::now();
    let mut hosts = Vec::new();
    for (focus, sunk) in [(0u16, 0u16), (2, 4), (12, 40), (47, 200), (160, 1000)] {
        for (name, away) in [("home".to_string(), false), (other.short().to_lowercase(), true)] {
            let mut host = mine(7, sunk);
            if away {
                host.caves.mouth = Some(tile);
                host.caves.world = world;
            }
            host.home.strata.heads.push(head(12, "iron-ore"));
            host.home.strata.lifts.insert(13, 1);
            host.home.strata.pumps.insert(10, 3);
            // The home stills show a mine the party has worked: every layer
            // of the window made, as a knight going down makes them.
            if !away {
                let site = host.caves.site();
                for d in focus.saturating_sub(ROWS / 2).max(1)..=focus + ROWS / 2 {
                    let _ = strata::stratum(&site, d);
                }
            }
            hosts.push((format!("{name}-L{focus}"), host, focus));
        }
    }
    eprintln!("ten mines ready in {:?} (strata of the home mines made on the way)", began.elapsed());
    for (name, host, focus) in &hosts {
        for (k, tick) in [0u32, 98, 196, 294].iter().enumerate() {
            let mut im = Img::new(PANEL_W + 8, PANEL_H + 8);
            im.rect(0, 0, im.w, im.h, 's');
            let began = std::time::Instant::now();
            draw_orbit(&mut im, host, 4, 4, *focus, *tick);
            let first = began.elapsed();
            draw_orbit(&mut im, host, 4, 4, *focus, *tick);
            eprintln!("{name} yaw {k}: first {first:?}, again {:?}", began.elapsed() - first);
            image::RgbaImage::from_raw(im.w as u32 * 4, im.h as u32 * 4, im.rgba_scaled(4)).unwrap().save(dir.join(format!("core-{name}-{k}.png"))).unwrap();
        }
    }
}

#[test]
#[ignore = "writes the core going round once, and a knight at a landing beside it: ANGEL_KNOCK_FRAMES=<dir>"]
fn write_core_orbit_film() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_KNOCK_FRAMES").expect("ANGEL_KNOCK_FRAMES"));
    std::fs::create_dir_all(&dir).unwrap();
    // A mine the party has worked: every layer of the window made, as a
    // knight going down makes them, a head on the knight's layer, a lift
    // below it and a pump above.
    let mut host = mine(7, 200);
    host.home.strata.heads.push(head(47, "iron-ore"));
    host.home.strata.lifts.insert(48, 1);
    host.home.strata.pumps.insert(45, 3);
    let site = host.caves.site();
    for d in 42..=52 {
        let _ = strata::stratum(&site, d);
    }
    let frames = 48u32;
    for k in 0..frames {
        let tick = k * PERIOD / frames;
        let mut im = Img::new(PANEL_W + 8, PANEL_H + 8);
        im.rect(0, 0, im.w, im.h, 's');
        draw_orbit(&mut im, &host, 4, 4, 47, tick);
        image::RgbaImage::from_raw(im.w as u32 * 4, im.h as u32 * 4, im.rgba_scaled(4)).unwrap().save(dir.join(format!("core_{k:04}.png"))).unwrap();
    }
    // The same core where a knight sees it: at a landing on layer 47.
    let (w, h) = crate::render::overworld::arena::party::seat_size();
    let mut im = Img::new(w as i32, h as i32);
    im.rect(0, 0, im.w, im.h, 'k');
    draw_orbit(&mut im, &host, w as i32 - 130, 36, 47, 0);
    image::RgbaImage::from_raw(im.w as u32 * 3, im.h as u32 * 3, im.rgba_scaled(3)).unwrap().save(dir.join("core_in_frame.png")).unwrap();
}
