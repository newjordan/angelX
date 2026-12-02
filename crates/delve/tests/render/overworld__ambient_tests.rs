//! The hillside's weather and seasons drawn: the ground graded by season
//! and sky, the same on every seat, never touching what reads as state, and
//! safe at the map's edges.

use super::*;
use crate::world::weather::{SEASON, SPELL, Weather, spell};

pub(crate) fn when(seed: u64, season: Season, w: Weather) -> Option<u64> {
    (2..4000u64).map(|k| k * SPELL + SPELL / 2).find(|&t| weather::year(t).season == season && weather::year(t).turn == 0.0 && spell(t / SPELL, seed) == w)
}

fn meadow(w: i32, h: i32) -> Img {
    let mut im = Img::new(w, h);
    let inks = ['l', 'm', 'M', 'y', 'Y', 'F', '5', 'k'];
    for y in 0..h {
        for x in 0..w {
            im.put(x, y, inks[(crate::ink::hash(x, y, 3) % inks.len() as u32) as usize]);
        }
    }
    im
}

#[test]
fn a_clear_spring_day_leaves_the_land_as_drawn() {
    let base = meadow(120, 80);
    let mut im = base.clone();
    grade(&mut im, (300, 200), &Air::at(0, 7));
    assert_eq!(im, base);
}

#[test]
fn the_grade_is_the_same_on_every_seat_and_never_touches_a_signal() {
    let seed = 7;
    for (season, w) in [(Season::Autumn, Weather::Fair), (Season::Winter, Weather::Snow), (Season::Spring, Weather::Mist), (Season::Summer, Weather::Storm)] {
        let Some(t) = when(seed, season, w) else { continue };
        let air = Air::at(t, seed);
        let base = meadow(160, 96);
        let (mut a, mut b) = (base.clone(), base.clone());
        grade(&mut a, (1000, 900), &air);
        grade(&mut b, (1000, 900), &air);
        assert_eq!(a, b, "{season:?} {w:?}");
        let gold = ink('5').unwrap();
        for y in 0..base.h {
            for x in 0..base.w {
                if base.get(x, y) == Some(gold) {
                    assert_eq!(a.get(x, y), Some(gold), "a signal keeps its ink");
                }
            }
        }
    }
}

#[test]
fn autumn_golds_the_grass_and_winter_snows_on_it() {
    let seed = 7;
    let autumn = when(seed, Season::Autumn, Weather::Clear).expect("a clear autumn spell");
    let mut im = meadow(64, 64);
    grade(&mut im, (2000, 1200), &Air::at(autumn, seed));
    let count = |im: &Img, ch: char| (0..im.h).flat_map(|y| (0..im.w).map(move |x| (x, y))).filter(|&(x, y)| im.get(x, y) == ink(ch)).count();
    assert_eq!(count(&im, 'M'), 0, "no summer green left");
    assert!(count(&im, 'L') > 100);
    let k = (2..4000u64).find(|&k| spell(k, seed) == Weather::Snow && spell(k - 1, seed) == Weather::Snow).expect("snow");
    let air = Air::at(k * SPELL + SPELL / 2, seed);
    assert!(air.sky.lying > 0.5, "{:?}", air.sky);
    let mut im = meadow(160, 120);
    grade(&mut im, (2000, 1200), &air);
    assert!(count(&im, 'W') + count(&im, 'V') > 160 * 120 / 4, "snow lies");
}

#[test]
fn the_grade_draws_safely_at_and_past_the_map_edges() {
    let seed = 7;
    for t in [0, SEASON * 2 + SPELL / 2, SEASON * 3 + SEASON - 100, 7 * SEASON + 1234] {
        let air = Air::at(t, seed);
        for origin in [(-500, -300), (-10, -10), (3840 - 100, 2816 - 50), (5000, 5000), (i32::MAX / 4, -7)] {
            let mut im = meadow(384, 224);
            grade(&mut im, origin, &air);
            let mut tiny = Img::new(1, 1);
            grade(&mut tiny, origin, &air);
            let mut empty = Img::new(0, 0);
            grade(&mut empty, origin, &air);
        }
    }
}

fn inked(im: &Img) -> usize {
    (0..im.h).flat_map(|y| (0..im.w).map(move |x| (x, y))).filter(|&(x, y)| im.solid(x, y)).count()
}

#[test]
fn what_falls_and_drifts_is_the_same_on_every_seat_and_follows_the_sky() {
    let seed = 7;
    let rain = when(seed, Season::Autumn, Weather::Rain).expect("autumn rain");
    let (mut a, mut b) = (Img::new(384, 224), Img::new(384, 224));
    motes(&mut a, (1500, 1200), &Air::at(rain, seed));
    motes(&mut b, (1500, 1200), &Air::at(rain, seed));
    assert_eq!(a, b);
    assert!(inked(&a) > 150, "rain falls: {}", inked(&a));
    let mut c = Img::new(384, 224);
    motes(&mut c, (1500, 1200), &Air::at(rain + 1, seed));
    assert_ne!(a, c);
    let clear = when(seed, Season::Summer, Weather::Clear).expect("a clear summer");
    let mut d = Img::new(384, 224);
    motes(&mut d, (1500, 1200), &Air::at(clear, seed));
    assert!(inked(&d) < 40, "{}", inked(&d));
    let snow = when(seed, Season::Winter, Weather::Snow).expect("snow");
    let mut e = Img::new(384, 224);
    motes(&mut e, (1500, 1200), &Air::at(snow, seed));
    let white = ink('W').unwrap();
    let flakes = (0..e.h).flat_map(|y| (0..e.w).map(move |x| (x, y))).filter(|&(x, y)| e.get(x, y) == Some(white)).count();
    assert!(flakes > 40, "{flakes}");
}

#[test]
fn a_gust_bends_the_grass_and_runs_on_and_a_still_day_leaves_it_be() {
    if !crate::world::plan::tabula() {
        return;
    }
    let seed = 7;
    let storm = when(seed, Season::Summer, Weather::Storm).or_else(|| when(seed, Season::Autumn, Weather::Storm)).expect("a storm");
    let origin = (2000, 1400);
    let mut ground = Img::new(384, 224);
    for y in 0..224 {
        for x in 0..384 {
            if let Some(ch) = crate::render::overworld::ground::meadow(x + origin.0, y + origin.1) {
                ground.put(x, y, ch);
            }
        }
    }
    let open = |_: i32, _: i32| true;
    let bent = |tick: u64| {
        let mut over = Img::new(384, 224);
        grass(&mut over, &ground, origin, &Air::at(tick, seed), &open);
        over
    };
    let now = bent(storm);
    assert!(inked(&now) > 60, "tufts bend in a storm: {}", inked(&now));
    assert_eq!(now, bent(storm), "the same on every seat");
    assert_ne!(now, bent(storm + 15), "the gust runs on");
    let mut air = Air::at(storm, seed);
    air.sky.wind = 0.05;
    let mut still = Img::new(384, 224);
    grass(&mut still, &ground, origin, &air, &open);
    assert_eq!(inked(&still), 0, "a still day");
}

#[test]
fn puddles_lie_in_the_hollows_while_it_is_wet_and_dry_after() {
    let seed = 7;
    let rain = when(seed, Season::Summer, Weather::Rain).or_else(|| when(seed, Season::Autumn, Weather::Rain)).expect("rain");
    let open = |_: i32, _: i32| true;
    let wet = Air::at(rain + SPELL / 4, seed);
    assert!(wet.sky.wet > 0.4, "{:?}", wet.sky);
    let mut im = Img::new(1200, 800);
    puddles(&mut im, (800, 600), &wet, &open);
    assert!(inked(&im) > 100, "puddles: {}", inked(&im));
    let mut dry = Img::new(1200, 800);
    puddles(&mut dry, (800, 600), &Air::at(0, seed), &open);
    assert_eq!(inked(&dry), 0);
    let mut seen = 0;
    for y in 0..im.h {
        for x in 0..im.w {
            if puddle_at(&wet, x + 800, y + 600) {
                seen += 1;
                assert!(im.solid(x, y));
            }
        }
    }
    assert!(seen > 100);
}

#[test]
fn the_seasons_dress_the_meadow_and_winter_leaves_it_bare() {
    let seed = 7;
    let open = |_: i32, _: i32| true;
    let vital = |_: i32, _: i32| crate::rules::ecology::UNTOUCHED;
    let count = |t: u64| {
        let mut im = Img::new(384, 224);
        dressing(&mut im, (1500, 1200), &Air::at(t, seed), &open, &vital);
        inked(&im)
    };
    let spring = count(SEASON / 3);
    let autumn = count(2 * SEASON + SEASON / 3);
    let winter = count(3 * SEASON + SEASON / 3);
    assert!(spring > 150, "{spring}");
    assert!(autumn > 100, "{autumn}");
    assert_eq!(winter, 0);
    let mut im = Img::new(384, 224);
    dressing(&mut im, (1500, 1200), &Air::at(SEASON / 3, seed), &open, &|_, _| crate::rules::ecology::DYING);
    assert_eq!(inked(&im), 0);
}

#[test]
fn the_moat_takes_the_sky_and_the_season_and_freezes_in_winter() {
    use crate::render::overworld::water_life::{Shore, Water};
    let seed = 7;
    let open = Shore { below_bank: 2, above_bank: false };
    let colours = |t: u64| {
        let w = Water::new(&Air::at(t, seed));
        let mut seen = std::collections::BTreeSet::new();
        for y in 0..60 {
            for x in 0..200 {
                seen.insert(w.surface(2000 + x, 1300 + y, open));
            }
        }
        seen
    };
    let summer = colours(SEASON + SEASON / 3);
    assert!(summer.len() >= 3, "light runs over it: {summer:?}");
    assert_eq!(summer, colours(SEASON + SEASON / 3), "the same on every seat");
    let w = Water::new(&Air::at(3 * SEASON + SEASON / 2, seed));
    assert!(w.frozen(2000, 1300));
    let surface = ink('S').unwrap();
    assert!((0..200).all(|x| w.surface(2000 + x, 1300, open) != surface));
    let w = Water::new(&Air::at(SEASON + SEASON / 3, seed));
    assert!(!w.frozen(2000, 1300));
    assert_eq!(w.surface(2000, 1300, Shore { below_bank: 0, above_bank: false }), ink('s').unwrap());
}

#[test]
fn the_hillside_draws_in_every_season_and_weather_without_panic_to_its_edges() {
    let seed = 7;
    let ticks: Vec<u64> = [0, SEASON + 100, 2 * SEASON - 2000, 3 * SEASON + SEASON / 2]
        .into_iter()
        .chain([Weather::Storm, Weather::Snow, Weather::Mist, Weather::Rain].iter().flat_map(|&w| Season::ALL.iter().filter_map(move |&s| when(seed, s, w))))
        .collect();
    let edges = [(1, 1), (crate::world::map::MAP_W - 2, crate::world::map::MAP_H - 2), (1, crate::world::map::MAP_H - 2), (130, 97)];
    for &tick in ticks.iter().take(10) {
        for &at in &edges {
            let run = hillside(tick, at, 2400);
            let im = crate::render::overworld::arena::frame_for(&run, 384, 224, Some(1));
            assert_eq!((im.w, im.h), (384, 224));
        }
    }
}

fn hillside(tick: u64, at: (i32, i32), laid: u32) -> crate::rules::Run {
    let mut run = crate::rules::Run::at_home(7, 1, None, Default::default(), Default::default());
    if let Some(s) = run.sites.keep_mut() {
        s.laid = laid;
    }
    run.walk_kingdom(Some(at));
    run.tick = tick;
    run
}

fn save(dir: &std::path::Path, name: &str, im: &Img) {
    image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(dir.join(format!("{name}.png"))).unwrap();
    let mut big = Img::new(im.w * 2, im.h * 2);
    for y in 0..big.h {
        for x in 0..big.w {
            if let Some(c) = im.get(x / 2, y / 2) {
                big.set(x, y, c);
            }
        }
    }
    image::RgbImage::from_raw(big.w as u32, big.h as u32, big.rgb_bytes()).unwrap().save(dir.join(format!("{name}-2x.png"))).unwrap();
    if let Some([zx, zy, zw, zh]) = std::env::var("ANGEL_AMBIENT_ZOOM").ok().and_then(|z| z.split(',').map(|v| v.trim().parse::<i32>().ok()).collect::<Option<Vec<_>>>()).and_then(|v: Vec<i32>| <[i32; 4]>::try_from(v).ok()) {
        let mut zoom = Img::new(zw * 4, zh * 4);
        for y in 0..zoom.h {
            for x in 0..zoom.w {
                if let Some(c) = im.get(zx + x / 4, zy + y / 4) {
                    zoom.set(x, y, c);
                }
            }
        }
        image::RgbImage::from_raw(zoom.w as u32, zoom.h as u32, zoom.rgb_bytes()).unwrap().save(dir.join(format!("{name}-zoom.png"))).unwrap();
    }
}

#[test]
#[ignore = "writes the hillside in its seasons and weathers: ANGEL_REALM_PLAN=tabula ANGEL_DESCENT_STILLS=<dir> [ANGEL_AMBIENT=<names>]"]
fn write_the_hillside_in_its_seasons() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let only = std::env::var("ANGEL_AMBIENT").ok();
    let seed = 7;
    let keep = crate::kingdom::hillside::KEEP_CENTRE;
    let (kx, ky) = (i32::from(keep.0), i32::from(keep.1));
    let places = [("moat", (kx - 10, ky + 16)), ("woods", (kx - 8, ky + 20)), ("meadow", (kx + 30, ky + 22))];
    let skies = [
        ("spring-clear", Some(0)),
        ("spring-mist", when(seed, Season::Spring, Weather::Mist)),
        ("summer-fair", when(seed, Season::Summer, Weather::Fair)),
        ("summer-storm", when(seed, Season::Summer, Weather::Storm)),
        ("autumn-clear", when(seed, Season::Autumn, Weather::Clear)),
        ("autumn-rain", when(seed, Season::Autumn, Weather::Rain)),
        ("winter-snow", when(seed, Season::Winter, Weather::Snow)),
        ("winter-clear", when(seed, Season::Winter, Weather::Clear)),
        ("turning", Some(2 * SEASON - crate::world::weather::TURNING / 2)),
    ];
    for (place, at) in places {
        for (sky, tick) in skies {
            let name = format!("{place}-{sky}");
            if only.as_deref().is_some_and(|o| !o.split(',').any(|w| name.contains(w))) {
                continue;
            }
            let Some(tick) = tick else {
                eprintln!("no {sky} for seed {seed}");
                continue;
            };
            let run = hillside(tick, at, 2400);
            let t = std::time::Instant::now();
            let im = crate::render::overworld::arena::frame_for(&run, 384, 224, Some(1));
            eprintln!("{name}: {:?} {:?}", t.elapsed(), Air::of(&run).sky);
            save(&dir, &name, &im);
        }
    }
}

#[test]
#[ignore = "times the hillside's frames with the weather and without: ANGEL_REALM_PLAN=tabula, in a release build"]
fn time_the_hillside_in_its_weathers() {
    let seed = 7;
    let keep = crate::kingdom::hillside::KEEP_CENTRE;
    let (kx, ky) = (i32::from(keep.0), i32::from(keep.1));
    let skies = [
        ("summer-clear", when(seed, Season::Summer, Weather::Clear)),
        ("summer-fair", when(seed, Season::Summer, Weather::Fair)),
        ("summer-storm", when(seed, Season::Summer, Weather::Storm)),
        ("autumn-rain", when(seed, Season::Autumn, Weather::Rain)),
        ("spring-mist", when(seed, Season::Spring, Weather::Mist)),
        ("winter-snow", when(seed, Season::Winter, Weather::Snow)),
        ("turning", Some(2 * SEASON - crate::world::weather::TURNING / 2)),
    ];
    for (place, at) in [("moat", (kx - 10, ky + 16)), ("woods", (kx - 8, ky + 20)), ("meadow", (kx + 30, ky + 22))] {
        for (sky, tick) in skies {
            let Some(tick) = tick else { continue };
            let mut run = hillside(tick, at, 2400);
            let frames = 90;
            let mut time = |run: &mut crate::rules::Run| {
                for _ in 0..30 {
                    run.tick += 1;
                    let _ = crate::render::overworld::arena::frame_for(run, 384, 224, Some(1));
                }
                let t = std::time::Instant::now();
                for _ in 0..frames {
                    run.tick += 1;
                    let _ = crate::render::overworld::arena::frame_for(run, 384, 224, Some(1));
                }
                t.elapsed().as_secs_f64() * 1000.0 / f64::from(frames)
            };
            let with = time(&mut run);
            run.tick = tick;
            let plain = without(|| time(&mut run));
            eprintln!("TIME {place:<7} {sky:<13} with {with:6.3} ms  without {plain:6.3} ms  (+{:5.3})", with - plain);
        }
    }
}
