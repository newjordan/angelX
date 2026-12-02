//! The year and the weather: the same at the same tick for every seat, the
//! seasons in turn, the weather slow to change and eased, rain that leaves
//! puddles behind it.

use super::*;

const MIN: u64 = 60 * HZ;

#[test]
fn the_same_tick_and_seed_give_the_same_sky_on_every_seat() {
    for tick in [0, 1, 7_777, 123_456, 9_999_999, u64::from(u32::MAX) * 3] {
        for seed in [0, 7, 0xdead_beef_cafe] {
            assert_eq!(sky(tick, seed), sky(tick, seed));
            assert_eq!(year(tick), year(tick));
            let s = sky(tick, seed);
            assert_eq!(gust(&s, (123, -45), tick), gust(&s, (123, -45), tick));
            assert_eq!(cloud(&s, (123, -45), tick), cloud(&s, (123, -45), tick));
        }
    }
}

#[test]
fn the_year_goes_round_its_four_seasons_and_turns_between_them() {
    let seen: Vec<Season> = (0..8).map(|k| year(k * SEASON + SEASON / 2).season).collect();
    assert_eq!(seen, [Season::Spring, Season::Summer, Season::Autumn, Season::Winter, Season::Spring, Season::Summer, Season::Autumn, Season::Winter]);
    assert_eq!(year(0).season, Season::Spring);
    assert_eq!(year(0).turn, 0.0);
    assert_eq!(year(SEASON - TURNING).turn, 0.0);
    assert!((year(SEASON - TURNING / 2).turn - 0.5).abs() < 0.01);
    assert!(year(SEASON - 1).turn > 0.99);
    assert_eq!(year(SEASON).season, Season::Summer);
    let late = year(SEASON - 30);
    let next = (0..100).filter(|&i| late.look(i as f32 / 100.0) == Season::Summer).count();
    assert!(next > 95, "{next}");
    let looks: std::collections::BTreeSet<Season> = (0..YEAR).step_by(MIN as usize).map(|t| year(t).look(0.5)).collect();
    assert_eq!(looks.len(), 4);
}

#[test]
fn a_run_begins_fair_and_its_weather_comes_in_slow_spells_of_every_kind() {
    for seed in [1, 2, 3] {
        assert_eq!(sky(0, seed).weather, Weather::Clear);
        assert_eq!(sky(SPELL + EASE, seed).weather, Weather::Fair);
        assert_eq!(sky(SPELL / 2, seed).rain, 0.0);
    }
    let mut kinds = std::collections::BTreeMap::new();
    for k in 0..400 {
        let w = spell(k, 42);
        *kinds.entry(format!("{w:?}")).or_insert(0) += 1;
        if w == Weather::Snow {
            assert_eq!(year(k * SPELL + SPELL / 2).season, Season::Winter);
        }
    }
    assert_eq!(kinds.len(), Weather::ALL.len(), "{kinds:?}");
    assert!(kinds["Storm"] < 400 / 20, "{kinds:?}");
    for t in (0..3 * YEAR).step_by(997) {
        let (a, b) = (sky(t, 42), sky(t + HZ, 42));
        for (x, y) in [(a.cloud, b.cloud), (a.grey, b.grey), (a.rain, b.rain), (a.mist, b.mist), (a.wind, b.wind), (a.wet, b.wet), (a.lying, b.lying)] {
            assert!((x - y).abs() < 0.08, "at {t}: {a:?} then {b:?}");
        }
    }
}

#[test]
fn rain_leaves_puddles_that_dry_after_it_and_snow_lies_and_melts() {
    let seed = 42;
    let k = (2..2000).find(|&k| spell(k, seed) == Weather::Rain && !spell(k + 1, seed).falls() && !spell(k - 1, seed).falls()).expect("a shower");
    let start = k * SPELL;
    assert!(sky(start, seed).wet < 0.1, "dry before it");
    assert!(sky(start + 3 * MIN, seed).wet > 0.4, "wet in it: {}", sky(start + 3 * MIN, seed).wet);
    let after = sky(start + SPELL + MIN / 2, seed).wet;
    let later = sky(start + SPELL + 3 * MIN, seed).wet;
    assert!(after > 0.25 && later < after, "{after} {later}");
    let k = (2..2000).find(|&k| spell(k, seed) == Weather::Snow && spell(k + 1, seed) != Weather::Snow && year((k + 1) * SPELL + 3 * MIN).season == Season::Winter).expect("a snowfall");
    let end = (k + 1) * SPELL;
    assert!(sky(end - 1, seed).lying > 0.5, "snow lies: {}", sky(end - 1, seed).lying);
    assert!(sky(end + 2 * MIN, seed).lying > 0.2, "and is slow to melt");
}

#[test]
fn gusts_run_downwind_and_clouds_drift() {
    let mut s = sky(0, 1);
    s.wind = 0.6;
    s.dir = 0.0;
    let speed = 22.0 + 80.0 * 0.6;
    let tick = 90_000;
    let mut same = 0;
    for x in (0..2000).step_by(37) {
        let now = gust(&s, (x, 50), tick + HZ);
        let then = gust(&s, (x - speed as i32, 50), tick);
        if (now - then).abs() < 0.05 {
            same += 1;
        }
    }
    assert!(same > 45, "{same} of 55");
    let g: Vec<f32> = (0..400).map(|x| gust(&s, (x * 9, 0), tick)).collect();
    assert!(g.iter().any(|&v| v > 0.4) && g.iter().any(|&v| v == 0.0));
    s.wind = 0.05;
    let still = (0..400).filter(|&x| gust(&s, (x * 9, 0), tick) > 0.5).count();
    assert!(still < 20, "{still}");
    for t in [0u64, 1 << 20, 1 << 33] {
        let v = cloud(&s, (77, 99), t);
        assert!((0.0..=1.0).contains(&v));
    }
}

#[test]
fn the_rules_weather_is_the_drawn_weather_at_every_turn() {
    for seed in [1u64, 7, 0xdead_beef] {
        for k in 0..40u64 {
            for into in [0, 1, EASE / 2 - 1, EASE / 2, EASE / 2 + 1, EASE, SPELL - 1] {
                let tick = k * SPELL + into;
                assert_eq!(sky(tick, seed).weather, spell_at(tick, seed), "seed {seed} spell {k} +{into}");
            }
        }
    }
}

#[test]
fn the_season_for_rules_turns_at_its_boundary_and_says_how_long() {
    assert_eq!(season_at(0), Season::Spring);
    assert_eq!(season_at(SEASON - 1), Season::Summer.next().next().next());
    assert_eq!(season_at(SEASON), Season::Summer);
    assert_eq!(season_at(3 * SEASON + 5), Season::Winter);
    assert_eq!(season_at(YEAR), Season::Spring);
    assert_eq!(until_next(0), SEASON);
    assert_eq!(until_next(SEASON - 1), 1);
}

#[test]
fn a_seeds_spells_are_pinned() {
    let seq: Vec<&str> = (0..24).map(|k| spell(k, 7).name()).collect();
    assert_eq!(seq.join(","), "CLEAR,FAIR,FAIR,RAIN,CLEAR,FAIR,FAIR,FAIR,FAIR,MIST,OVERCAST,SNOW,CLEAR,SNOW,FAIR,CLEAR,FAIR,MIST,FAIR,MIST,FAIR,CLEAR,OVERCAST,FAIR");
}
