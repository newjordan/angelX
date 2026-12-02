use super::*;
use crate::world::materials::Wood;

fn surface(n: u32) -> Run {
    let mut run = Run::at_home(41, 1, None, Default::default(), Default::default());
    for k in 2..=n {
        run.join_seat(k, &format!("Knight {k}"));
    }
    run.walk_kingdom(Some(crate::world::kingdom::keep_stand()));
    for h in run.players.values_mut() {
        h.stone = false;
        h.idle = false;
        h.away = false;
    }
    run
}

fn by_a_tree(run: &Run) -> (f32, f32) {
    let (sx, sy) = crate::world::kingdom::keep_stand();
    for r in 0..120i32 {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs().max(dy.abs()) != r {
                    continue;
                }
                let (x, y) = (sx + dx, sy + dy);
                if tree_at(x, y).is_none() {
                    continue;
                }
                for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y + 1), (x, y - 1)] {
                    if run.room().tile(nx, ny) == Tile::Floor && tree_at(nx, ny).is_none() {
                        return tile_middle((nx as i16, ny as i16));
                    }
                }
            }
        }
    }
    panic!("no tree near the Keep");
}

fn face(run: &mut Run, id: u32) {
    let h = &run.players[&id];
    let (at, _) = run.kingdom.woods.tree_near(h.x, h.y).expect("a tree in reach");
    let (tx, ty) = tile_middle(at);
    let h = run.players.get_mut(&id).unwrap();
    let (dx, dy) = (tx - h.x, ty - h.y);
    let d = dx.hypot(dy).max(0.01);
    (h.aim_x, h.aim_y) = (dx / d, dy / d);
}

fn beat(run: &mut Run, id: u32, n: u32, prev: Option<u64>) -> u64 {
    let mut last = prev;
    for _ in 0..n {
        release(run);
        if let Some(t) = last {
            while run.tick + 1 < t + FELL_BEAT {
                release(run);
            }
        }
        let mut began = None;
        for _ in 0..40 {
            run.step(&swinging(id));
            let h = &run.players[&id];
            if h.sword && h.swing == 8 {
                began = Some(run.tick);
                break;
            }
        }
        last = Some(began.expect("a swing began"));
    }
    last.unwrap_or(run.tick)
}

fn fell(run: &mut Run, id: u32) -> u32 {
    let mut t = None;
    for k in 1..=8 {
        t = Some(beat(run, id, 1, t));
        if run.log_of(id).is_some() {
            return k;
        }
    }
    panic!("the tree never fell");
}

fn swinging(id: u32) -> BTreeMap<u32, Input> {
    BTreeMap::from([(id, Input { swing: true, ..Default::default() })])
}

fn swing(run: &mut Run, id: u32, n: u32) {
    let mut seen = 0;
    for _ in 0..n * 40 {
        run.step(&swinging(id));
        let h = &run.players[&id];
        if h.sword && h.swing == 8 {
            seen += 1;
            if seen == n {
                return;
            }
        }
    }
    panic!("only {seen} of {n} swings began");
}

fn release(run: &mut Run) {
    let up: BTreeMap<u32, Input> = run.players.keys().map(|&id| (id, Input::default())).collect();
    run.step(&up);
}

fn at(run: &mut Run, id: u32, (x, y): (f32, f32)) {
    let h = run.players.get_mut(&id).unwrap();
    (h.x, h.y) = (x, y);
}

#[test]
fn a_knight_fells_a_tree_and_carries_the_log_to_the_chopping_block_which_yields_timber() {
    let mut run = surface(1);
    run.home.industry.start(catalog());
    run.home.industry.stock.remove("timber");
    let spot = by_a_tree(&run);
    at(&mut run, 1, spot);
    face(&mut run, 1);
    let (tree, wood) = run.kingdom.woods.tree_near(spot.0, spot.1).expect("a tree in reach");
    assert_eq!(tree_at(i32::from(tree.0), i32::from(tree.1)), Some(wood));
    let free = run.ground_pace_of(1).unwrap();
    let prompt = run.timber_prompt(1).expect("a line by the tree");
    assert!(prompt.contains(&wood.word()) && prompt.contains("SWING [Q] TO FELL IT, 4 MORE"), "{prompt}");
    let t = beat(&mut run, 1, 2, None);
    assert!(run.log_of(1).is_none(), "a notched tree still stands");
    assert_eq!(run.kingdom.woods.chops(tree), 3);
    assert_eq!(run.kingdom.woods.notches.iter().find(|n| n.at == tree).map(|n| n.grade), Some(Cut::Clean as u8));
    beat(&mut run, 1, 1, Some(t));
    assert_eq!(run.log_of(1), Some(wood), "the log is on the knight's shoulders");
    assert!(run.kingdom.woods.felled(tree) && run.kingdom.woods.chops(tree) == 0);
    assert!(run.kingdom.woods.standing(tree).is_none(), "a stump, not a tree");
    assert!(run.found_line().is_some_and(|l| l.contains("TIMBER!") || l.contains("NEST")), "{:?}", run.found_line());
    let (_, line, words) = run.took[&1].clone();
    assert_eq!(line, format!("{} LOG", wood.word()));
    assert!(words.starts_with(wood.says()) && words.contains("chopping block") && words.contains("timber"), "{words}");
    let loaded = run.ground_pace_of(1).unwrap();
    assert!((loaded / free - LOG_PACE).abs() < 1e-4, "{free} -> {loaded}");
    let stumps = run.kingdom.woods.stumps.len();
    swing(&mut run, 1, 2);
    assert!(run.kingdom.woods.notches.is_empty() && run.kingdom.woods.stumps.len() == stumps, "hands full: no new notch");
    assert!(run.timber_prompt(1).is_some_and(|p| p.contains("CARRY IT TO THE CHOPPING BLOCK")));
    let (bx, by) = block_spot();
    at(&mut run, 1, (bx + 20.0, by));
    run.step(&BTreeMap::new());
    assert!(run.log_of(1).is_some() && run.home.stockyard.logs.is_empty(), "not at the block yet");
    at(&mut run, 1, (bx + 1.0, by));
    run.step(&BTreeMap::new());
    assert!(run.log_of(1).is_none());
    assert_eq!(run.home.stockyard.logs.get(&wood), Some(&1));
    assert!(run.notices.iter().any(|n| n.contains(&format!("sets a log of {} on the pile", wood.name()))), "{:?}", run.notices);
    let (good, n) = wood.yields();
    assert!(run.timber_prompt(1).is_some_and(|p| p.starts_with("SWING [Q]:") && p.contains(&wood.word())), "{:?}", run.timber_prompt(1));
    for _ in 0..=LOSE_AFTER {
        release(&mut run);
    }
    let t = beat(&mut run, 1, CHUNK_CHOPS as u32 - 1, None);
    assert_eq!(run.home.stockyard.chunked, 0, "two chops are not a log chunked");
    beat(&mut run, 1, 1, Some(t));
    assert!(run.found_line().is_some_and(|l| l.contains(&format!(" {} ", n + n / 2))), "{:?}", run.found_line());
    if !crate::world::plan::tabula() {
        assert_eq!(run.home.industry.amount(good), n + n / 2);
    }
    assert!(run.found_line().is_some_and(|l| l.contains("CLEAN")), "{:?}", run.found_line());
    assert!(run.kingdom.woods.streaks.get(&1).is_some_and(|s| s.0 >= 2), "the block's clean chops grow the streak");
    assert!(run.home.stockyard.logs.is_empty());
    let waits = run.home.stockyard.timber + run.home.stockyard.poles;
    assert!(waits == 0 || run.found_line().is_some_and(|l| l.contains("WAIT AT THE BLOCK")), "{waits} {:?}", run.found_line());
    assert_eq!(run.home.stockyard.chunked, 1);
    assert!(run.found_line().is_some_and(|l| l.contains("FOR THE CAMP") || l.contains("WAIT AT THE BLOCK")), "{:?}", run.found_line());
    let said = run.took[&1].2.to_lowercase();
    assert!(said.contains("timber") || said.contains("poles"), "{:?}", run.took[&1]);
    assert!(run.home.stockyard.valid() && run.kingdom.valid() && run.valid_snapshot());
}

#[test]
fn a_friend_takes_the_log_and_timber_waits_at_the_block_until_the_camp_can_hold_it() {
    let mut run = surface(2);
    assert!(run.home.industry.is_empty(), "the camp is not founded");
    let spot = by_a_tree(&run);
    at(&mut run, 1, spot);
    face(&mut run, 1);
    at(&mut run, 2, (spot.0 + 1.5, spot.1));
    fell(&mut run, 1);
    let wood = run.log_of(1).expect("a log");
    release(&mut run);
    run.step(&BTreeMap::from([(2, Input { interact: true, ..Default::default() })]));
    assert_eq!((run.log_of(1), run.log_of(2)), (None, Some(wood)));
    assert!(run.found_line().is_some_and(|l| l.contains("TAKES THE LOG")));
    assert!(run.carry_block(2, "limestone").is_err(), "refused, not lost");
    assert!(run.block_of(2).is_none());
    let (bx, by) = block_spot();
    at(&mut run, 2, (bx, by));
    run.step(&BTreeMap::new());
    beat(&mut run, 2, CHUNK_CHOPS as u32, None);
    let (good, n) = wood.yields();
    let n = n + n / 2;
    let waiting = |run: &Run| if good == "pole" { run.home.stockyard.poles } else { run.home.stockyard.timber };
    assert_eq!(waiting(&run), n);
    assert!(run.found_line().is_some_and(|l| l.contains("WAIT AT THE BLOCK")), "{:?}", run.found_line());
    run.home.industry.start(catalog());
    let before = run.home.industry.amount(good);
    for _ in 0..HZ + 1 {
        run.step(&BTreeMap::new());
    }
    assert_eq!(waiting(&run), 0, "taken in");
    assert!(run.home.industry.amount(good) >= before + n);
    run.players.get_mut(&1).unwrap().log = Some(Wood::Ash);
    run.players.get_mut(&1).unwrap().hp = 0;
    run.step(&BTreeMap::new());
    assert!(run.log_of(1).is_none(), "the dead carry nothing");
    run.players.get_mut(&2).unwrap().log = Some(Wood::Yew);
    run.stock_blocks_at_the_stair();
    assert!(run.log_of(2).is_none());
    assert_eq!(run.home.stockyard.logs.get(&Wood::Yew), Some(&1));
}

#[test]
fn the_woods_grow_back_past_their_bounds_and_a_tree_is_the_same_on_every_machine() {
    let mut woods = Woods::default();
    assert!(woods.is_empty() && woods.valid());
    for i in 0..STUMPS_MOST as i16 + 5 {
        woods.stumps.push(Stump { at: (i, 0), wood: Wood::Oak, fell: 1, dir: 1 });
    }
    assert!(!woods.valid(), "the rules never keep more stumps than this");
    let trees: Vec<_> = (0..200).flat_map(|y| (0..240).map(move |x| (x, y))).filter_map(|(x, y)| tree_at(x, y).map(|w| (x, y, w))).collect();
    assert!(!trees.is_empty(), "the realm grows trees");
    assert!(trees.iter().all(|&(x, y, w)| tree_at(x, y) == Some(w)));
    if !crate::world::plan::tabula() {
        assert!(trees.iter().all(|&(x, y, _)| crate::world::map::Realm::get().at(x, y) == b'T'));
    }
    assert!(Wood::ALL.iter().all(|w| w.says().starts_with(&format!("{}{}:", w.name()[..1].to_uppercase(), &w.name()[1..]))));
}

#[test]
fn the_log_the_pile_and_the_stumps_are_saved_and_an_old_save_without_them_still_loads() {
    let mut run = surface(1);
    run.players.get_mut(&1).unwrap().log = Some(Wood::Pine);
    run.home.stockyard.logs.insert(Wood::Oak, 2);
    run.home.stockyard.timber = 8;
    run.home.stockyard.chunked = 3;
    run.kingdom.woods.stumps.push(Stump { at: (10, 12), wood: Wood::Birch, fell: 5, dir: 1 });
    run.kingdom.woods.notches.push(Notch { at: (11, 12), chops: 2, struck: 6, began: 1, grade: 1, by: 1 });
    run.kingdom.woods.chunk = 1;
    run.hands.yard.cut = 2;
    run.hands.yard.bricks.insert(crate::world::materials::Stone::Granite, 2);
    let saved = serde_json::to_value(&run).expect("a run writes");
    let back: Run = serde_json::from_value(saved.clone()).expect("and reads");
    assert_eq!(back.log_of(1), Some(Wood::Pine));
    assert_eq!(back.home.stockyard, run.home.stockyard);
    assert_eq!(back.kingdom.woods, run.kingdom.woods);
    assert_eq!(back.hands.yard.bricks, run.hands.yard.bricks);
    assert!(back.valid_snapshot());
    let mut old = saved;
    old["players"]["1"].as_object_mut().expect("a knight").remove("log");
    old["kingdom"].as_object_mut().expect("the kingdom").remove("woods");
    old["hands"]["yard"].as_object_mut().expect("the yard").remove("bricks");
    for f in ["logs", "timber", "chunked"] {
        old["home"]["stockyard"].as_object_mut().expect("the stockyard").remove(f);
    }
    let loaded: Run = serde_json::from_value(old).expect("an old save reads");
    assert!(loaded.log_of(1).is_none() && loaded.kingdom.woods.is_empty() && loaded.hands.yard.bricks.is_empty());
    assert!(loaded.home.stockyard.logs.is_empty() && loaded.home.stockyard.timber == 0);
    assert!(loaded.valid_snapshot());
    let bare = serde_json::to_string(&surface(1)).expect("writes");
    for key in ["\"log\"", "\"woods\"", "\"logs\"", "\"bricks\"", "\"chunked\""] {
        assert!(!bare.contains(key), "{key} in a bare run");
    }
}

#[test]
fn the_hillsides_woods_grow_a_tree_in_three_each_wood_its_own_and_none_by_the_keep() {
    use crate::kingdom::hillside::{WOODS, keep_rect};
    for (i, &(x0, y0, x1, y1)) in WOODS.iter().enumerate() {
        let inside: Vec<(i32, i32)> =
            (i32::from(x0) + 1..i32::from(x1)).flat_map(|x| (i32::from(y0) + 1..i32::from(y1)).map(move |y| (x, y))).collect();
        let trees: Vec<Wood> = inside.iter().filter_map(|&(x, y)| hill_tree(x, y)).collect();
        assert!(trees.len() * 5 > inside.len() && trees.len() * 2 < inside.len(), "wood {i}: {} trees on {} tiles", trees.len(), inside.len());
        assert!(trees.iter().all(|w| HILL_WOODS[i].contains(w)), "wood {i} grows its own trees");
        assert!((i32::from(x0)..=i32::from(x1)).all(|x| hill_tree(x, i32::from(y0)).is_none() && hill_tree(x, i32::from(y1)).is_none()));
    }
    let (kx0, ky0, kx1, ky1) = keep_rect();
    assert!((kx0..=kx1).all(|x| (ky0..=ky1).all(|y| hill_tree(x.into(), y.into()).is_none())));
    let camp = crate::kingdom::HILL_CAMP;
    assert!(hill_tree(camp.0.into(), camp.1.into()).is_none());
    let near = (-20..=20i32).any(|dy| (-20..=20i32).any(|dx| hill_tree(i32::from(camp.0) + dx, i32::from(camp.1) + dy).is_some()));
    assert!(near, "a wood by the camp");
}

#[test]
fn a_full_pile_never_leaves_a_knight_stuck_holding_a_log_and_a_block_is_refused_not_lost() {
    let mut run = surface(1);
    run.home.stockyard.logs.insert(Wood::Oak, PILE_MOST);
    run.players.get_mut(&1).unwrap().log = Some(Wood::Pine);
    at(&mut run, 1, block_spot());
    release(&mut run);
    assert_eq!(run.players[&1].log, Some(Wood::Pine), "the pile is full: the log stays on their shoulders");
    beat(&mut run, 1, u32::from(CHUNK_CHOPS), None);
    release(&mut run);
    assert_eq!(run.players[&1].log, None, "a log chunked off the pile makes room for theirs");
    assert_eq!(run.home.stockyard.log_count(), PILE_MOST);
    run.players.get_mut(&1).unwrap().log = Some(Wood::Ash);
    assert!(run.carry_block(1, "limestone").is_err());
    assert!(run.players[&1].block.is_none());
}

#[test]
fn e_sets_a_log_down_where_it_lies_and_e_beside_it_takes_it_up_again() {
    let mut run = surface(2);
    let spot = by_a_tree(&run);
    at(&mut run, 1, spot);
    at(&mut run, 2, (spot.0 + 20.0, spot.1));
    run.players.get_mut(&1).unwrap().log = Some(Wood::Birch);
    release(&mut run);
    run.step(&BTreeMap::from([(1, Input { interact: true, ..Default::default() })]));
    assert_eq!(run.log_of(1), None);
    assert_eq!(run.kingdom.woods.laid.len(), 1);
    assert_eq!(run.kingdom.woods.laid[0].wood, Wood::Birch);
    assert!(run.found_line().is_some_and(|l| l.contains("SET DOWN")));
    assert!(run.timber_prompt(1).is_some_and(|l| l.contains("E TAKES UP THE BIRCH LOG")), "{:?}", run.timber_prompt(1));
    release(&mut run);
    run.step(&BTreeMap::from([(2, Input { interact: true, ..Default::default() })]));
    assert_eq!(run.log_of(2), None);
    release(&mut run);
    run.step(&BTreeMap::from([(1, Input { interact: true, ..Default::default() })]));
    assert_eq!(run.log_of(1), Some(Wood::Birch));
    assert!(run.kingdom.woods.laid.is_empty());
    for k in 0..(LAID_MOST as u64 + 3) {
        run.kingdom.woods.laid.push(Laid { at: (k as i16, 0), wood: Wood::Oak, tick: k });
    }
    run.kingdom.woods.laid.drain(..run.kingdom.woods.laid.len() - LAID_MOST);
    assert!(run.kingdom.woods.valid());
    let back: crate::rules::timber::Woods = serde_json::from_str(&serde_json::to_string(&run.kingdom.woods).unwrap()).unwrap();
    assert_eq!(back, run.kingdom.woods);
}

#[test]
fn pine_and_birch_split_into_the_keeps_scaffold_poles_and_the_broad_woods_into_timber() {
    for wood in Wood::ALL {
        let mut run = surface(1);
        run.home.industry.start(catalog());
        run.home.stockyard.logs.insert(wood, 1);
        at(&mut run, 1, block_spot());
        release(&mut run);
        assert!(run.timber_prompt(1).is_some_and(|p| p.contains(if wood.yields().0 == "pole" { "SPLIT IT INTO POLES" } else { "CHUNK IT INTO TIMBER" })), "{wood:?} {:?}", run.timber_prompt(1));
        let (good, n) = wood.yields();
        let before = run.home.industry.amount(good);
        beat(&mut run, 1, u32::from(CHUNK_CHOPS), None);
        assert!(run.found_line().is_some_and(|l| l.contains(&format!(" {} ", n + n / 2))), "{wood:?}: {:?}", run.found_line());
        if !crate::world::plan::tabula() {
            assert_eq!(run.home.industry.amount(good), before + n + n / 2, "{wood:?}: a clean split in the camp");
        }
        let straight = matches!(wood, Wood::Pine | Wood::Birch);
        assert_eq!(good == "pole", straight, "{wood:?}");
        assert!(wood.says().to_lowercase().contains(if straight { "poles" } else { "timber" }));
    }
}

#[test]
fn a_swing_aimed_away_from_a_tree_fells_nothing() {
    let mut run = surface(1);
    let spot = by_a_tree(&run);
    at(&mut run, 1, spot);
    let (at, _) = run.kingdom.woods.tree_near(spot.0, spot.1).expect("a tree in reach");
    let (tx, ty) = tile_middle(at);
    let h = run.players.get_mut(&1).unwrap();
    let (dx, dy) = (spot.0 - tx, spot.1 - ty);
    let d = dx.hypot(dy).max(0.01);
    (h.aim_x, h.aim_y) = (dx / d, dy / d);
    assert!(run.timber_prompt(1).is_some_and(|p| p.contains("FACE IT")), "{:?}", run.timber_prompt(1));
    let away = |run: &mut Run| {
        let h = run.players.get_mut(&1).unwrap();
        (h.aim_x, h.aim_y) = (dx / d, dy / d);
    };
    for _ in 0..FELL_CHOPS {
        away(&mut run);
        let before = run.kingdom.woods.chops(at);
        swing(&mut run, 1, 1);
        assert_eq!(run.kingdom.woods.chops(at), before, "a swing aimed away does not notch it");
    }
    assert_eq!(run.log_of(1), None);
}

#[test]
fn the_woodsmen_thin_a_wood_and_the_trees_left_are_the_same_on_every_machine() {
    let run = surface(1);
    assert!(run.tree_left((0, 0)));
    let (x0, y0, x1, y1) = crate::kingdom::hillside::WOODS[0];
    let tiles: Vec<(i32, i32)> = (i32::from(y0) + 1..i32::from(y1)).flat_map(|y| (i32::from(x0) + 1..i32::from(x1)).map(move |x| (x, y))).filter(|&(x, y)| hill_tree(x, y).is_some()).collect();
    assert!(tiles.len() > 20, "the wood has trees: {}", tiles.len());
    assert_eq!(hill_wood_of(tiles[0].0, tiles[0].1), Some(0));
    let turn = |x: i32, y: i32| (crate::ink::hash(x, y, SALT ^ 0xfe11) >> 4) % 1000;
    let left_at = |share: u32| tiles.iter().filter(|&&(x, y)| turn(x, y) < share).count();
    assert!(left_at(750) > tiles.len() / 2 && left_at(750) < tiles.len());
    assert!(left_at(250) < left_at(750));
}

#[test]
fn an_empty_chopping_block_says_what_it_is_for() {
    let mut run = surface(1);
    at(&mut run, 1, block_spot());
    release(&mut run);
    assert!(run.timber_prompt(1).is_some_and(|p| p.starts_with("THE CHOPPING BLOCK: FELL A TREE")), "{:?}", run.timber_prompt(1));
    assert!(run.timber_prompt(1).is_some_and(|p| p.len() <= 60));
}

#[test]
fn hammering_the_swing_finds_no_rhythm_and_the_beat_fells_a_tree_in_three() {
    assert_eq!(judge(0, 0, 100), Cut::Good, "the first swing begins the beat");
    assert_eq!(judge(100, 100, 100 + FELL_BEAT), Cut::Clean);
    assert_eq!(judge(100, 100, 100 + FELL_BEAT + GOOD_WINDOW), Cut::Good);
    assert_eq!(judge(100, 100, 100 + FELL_BEAT + GOOD_WINDOW + 2), Cut::Miss);
    assert_eq!(judge(100, 100, 100 + FLINCH_TICKS - 1), Cut::Miss, "hammered");
    assert_eq!(judge(100, 100, 100 + LOSE_AFTER + 5), Cut::Good, "a long pause begins it again");
    let mut run = surface(1);
    let spot = by_a_tree(&run);
    at(&mut run, 1, spot);
    face(&mut run, 1);
    assert_eq!(fell(&mut run, 1), 3);
    let mut run = surface(1);
    at(&mut run, 1, spot);
    face(&mut run, 1);
    swing(&mut run, 1, 6);
    assert!(run.log_of(1).is_none(), "six hammered swings fell nothing");
}

#[test]
fn a_clean_streak_grows_and_a_miss_ends_it_and_the_falling_tree_shoves_a_friend_clear() {
    let mut run = surface(2);
    let spot = by_a_tree(&run);
    at(&mut run, 1, spot);
    face(&mut run, 1);
    let (tree, _) = run.kingdom.woods.tree_near(spot.0, spot.1).expect("a tree");
    let (tx, ty) = tile_middle(tree);
    let away = if spot.0 < tx { 1.0 } else { -1.0 };
    at(&mut run, 2, (tx + away * 2.0 * crate::rules::TILE_UNITS, ty));
    fell(&mut run, 1);
    assert_eq!(run.kingdom.woods.streaks.get(&1).map(|s| s.0), Some(2), "two clean cuts");
    assert_eq!(run.kingdom.woods.best.0, 2, "the run's best, kept");
    let stump = run.kingdom.woods.stumps.last().copied().expect("felled");
    assert_eq!(f32::from(stump.dir), away, "it falls away from the knight");
    assert!((run.players[&2].y - ty).abs() >= crate::rules::TILE_UNITS, "the friend is shoved clear: {}", run.players[&2].y - ty);
    let mut run2 = surface(1);
    at(&mut run2, 1, spot);
    face(&mut run2, 1);
    let t = beat(&mut run2, 1, 2, None);
    assert_eq!(run2.kingdom.woods.streaks.get(&1).map(|s| s.0), Some(1));
    beat(&mut run2, 1, 1, Some(t + 7));
    assert!(run2.kingdom.woods.streaks.get(&1).is_none(), "off the beat: the streak is gone");
}

#[test]
fn each_knight_keeps_their_own_beat_two_clean_together_are_a_duet_and_a_seat_is_judged_at_the_tick_it_saw() {
    let mut run = surface(2);
    let spot = by_a_tree(&run);
    at(&mut run, 1, spot);
    face(&mut run, 1);
    let (tree, _) = run.tree_for(1).expect("a tree faced");
    at(&mut run, 2, spot);
    face(&mut run, 2);
    assert_eq!(run.tree_for(2).map(|t| t.0), Some(tree), "both face the one tree");
    let t1 = beat(&mut run, 1, 1, None);
    for _ in 0..FELL_BEAT / 2 {
        release(&mut run);
    }
    let t2 = beat(&mut run, 2, 1, None);
    beat(&mut run, 1, 1, Some(t1));
    assert_eq!(run.kingdom.woods.rhythm.get(&1).map(|r| r.0), Some(t1), "knight one's beat runs from their own first swing");
    assert_eq!(run.kingdom.woods.rhythm.get(&2).map(|r| r.0), Some(t1));
    let _ = t2;
    assert!(run.kingdom.woods.streaks.get(&1).is_some_and(|s| s.0 >= 1), "a friend between does not break it");
    let mut run = surface(1);
    at(&mut run, 1, spot);
    face(&mut run, 1);
    let t = beat(&mut run, 1, 1, None);
    while run.tick + 1 < t + FELL_BEAT + 6 {
        release(&mut run);
    }
    let late = Input { swing: true, latch_tick: Some(t + FELL_BEAT - 1), ..Default::default() };
    for _ in 0..40 {
        run.step(&BTreeMap::from([(1, late.clone())]));
        if run.players[&1].swing == 8 {
            break;
        }
    }
    assert_eq!(run.kingdom.woods.notches.iter().find(|n| n.at == tree).map(|n| n.grade), Some(Cut::Clean as u8), "judged where it was seen");
    assert_eq!(judge(100, 100, 100 + FELL_BEAT), Cut::Clean);
    assert!(LAG_ALLOWANCE < FELL_BEAT);
}

#[test]
fn a_load_passed_on_in_stride_builds_a_relay_that_pays_and_one_passed_on_the_spot_does_not() {
    let mut run = surface(3);
    let (bx, by) = block_spot();
    let tile = crate::rules::TILE_UNITS;
    for (k, id) in [1u32, 2, 3].into_iter().enumerate() {
        at(&mut run, id, (bx + (12.0 - 2.5 * k as f32) * tile, by));
    }
    run.players.get_mut(&1).unwrap().log = Some(Wood::Oak);
    let take = |run: &mut Run, from: u32, to: u32| {
        let (x, y) = (run.players[&to].x, run.players[&to].y);
        at(run, from, (x + 0.5, y));
        release(run);
        run.step(&BTreeMap::from([(to, Input { interact: true, ..Default::default() })]));
    };
    take(&mut run, 1, 2);
    assert_eq!(run.kingdom.woods.relay.get(&2).map(|r| r.0), Some(1));
    take(&mut run, 2, 3);
    assert_eq!(run.kingdom.woods.relay.get(&3).map(|r| r.0), Some(2));
    take(&mut run, 3, 2);
    assert_eq!(run.kingdom.woods.relay.get(&2).map(|r| r.0), Some(2), "on the spot it does not grow");
    run.kingdom.woods.relay.insert(2, (RELAY_PAYS, run.tick, (0, 0)));
    let coin = run.home.stockyard.coin;
    at(&mut run, 2, (bx + 1.0, by));
    run.step(&BTreeMap::new());
    assert!(run.home.stockyard.coin > coin, "the relay paid");
    assert!(run.found_line().is_some_and(|l| l.contains("RELAY X3")), "{:?}", run.found_line());
    assert!(run.kingdom.woods.relay.is_empty());
    assert!(run.kingdom.woods.valid());
}

#[test]
fn a_stamp_is_held_within_the_allowance_and_never_at_or_before_the_last_swing() {
    assert_eq!(seen_of(Some(95), 100, 0), 95);
    assert_eq!(seen_of(Some(10), 100, 0), 100 - LAG_ALLOWANCE);
    assert_eq!(seen_of(Some(200), 100, 0), 100, "never past now");
    assert_eq!(seen_of(Some(95), 100, 95), 100, "at the last swing: judged now");
    assert_eq!(seen_of(None, 100, 0), 100);
}

#[test]
fn the_sure_find_at_five_runs_on_and_the_next_is_five_further() {
    let mut run = surface(1);
    let spot = by_a_tree(&run);
    at(&mut run, 1, spot);
    face(&mut run, 1);
    let t = beat(&mut run, 1, 1, None);
    run.kingdom.woods.streaks.insert(1, (SURE_FIND - 1, t));
    let laid = run.kingdom.woods.laid.len();
    let mut t = Some(t);
    for _ in 0..3 {
        t = Some(beat(&mut run, 1, 1, t));
        if run.log_of(1).is_some() {
            break;
        }
    }
    assert!(run.log_of(1).is_some());
    assert_eq!(run.kingdom.woods.laid.len(), laid + 1, "heartwood laid by the stump");
    let n = run.kingdom.woods.streaks.get(&1).map_or(0, |s| s.0);
    assert!(n >= SURE_FIND, "the streak runs on: {n}");
    assert_eq!(run.kingdom.woods.next_sure(1), n + SURE_FIND, "the next sure find five on");
}

#[test]
fn passing_the_runs_record_is_said_once_and_a_tie_or_a_miss_is_not() {
    let mut run = surface(2);
    run.kingdom.woods.best = (4, "Old".into());
    let t = run.tick;
    run.kingdom.woods.streaks.insert(1, (4, t));
    run.tick += 1;
    assert_eq!(run.streak(1, Cut::Clean), 5);
    let took = run.kingdom.woods.record;
    assert!(took.is_some_and(|r| r.0 == 1 && r.1 == run.tick), "said on the cut that passed it: {took:?}");
    run.tick += 1;
    assert_eq!(run.streak(1, Cut::Clean), 6);
    assert_eq!(run.kingdom.woods.record, took, "not again as it grows");
    assert_eq!(run.kingdom.woods.best.0, 6);
    run.tick += 1;
    run.streak(1, Cut::Miss);
    assert_eq!(run.kingdom.woods.record, None);
    assert_eq!(run.kingdom.woods.best.0, 6);
    run.kingdom.woods.streaks.insert(2, (5, run.tick));
    run.tick += 1;
    assert_eq!(run.streak(2, Cut::Clean), 6);
    assert_eq!(run.kingdom.woods.record, None, "a tie is not a record");
    run.tick += 1;
    run.streak(2, Cut::Clean);
    assert!(run.kingdom.woods.record.is_some_and(|r| r.0 == 2 && r.1 > 0), "passing it is");
}

#[test]
fn a_held_key_cuts_good_at_best_a_tap_just_before_the_cooldown_counts_and_a_beat_begun_by_a_friend_is_joined() {
    let mut run = surface(1);
    let spot = by_a_tree(&run);
    at(&mut run, 1, spot);
    face(&mut run, 1);
    let t = beat(&mut run, 1, 1, None);
    beat(&mut run, 1, 1, Some(t));
    assert_eq!(run.kingdom.woods.streaks.get(&1).map(|s| s.0), Some(1), "pressed on the beat: clean");
    let mut run = surface(1);
    at(&mut run, 1, spot);
    face(&mut run, 1);
    let t = beat(&mut run, 1, 1, None);
    while run.tick + 1 < t + FELL_BEAT {
        run.step(&swinging(1));
    }
    for _ in 0..30 {
        run.step(&swinging(1));
        if run.players[&1].swing == 8 {
            break;
        }
    }
    assert!(run.kingdom.woods.streaks.get(&1).is_none(), "a held key is never clean");
    let told = (19..=23u32).any(|cool| {
        let mut run = surface(1);
        at(&mut run, 1, spot);
        face(&mut run, 1);
        beat(&mut run, 1, 1, None);
        run.players.get_mut(&1).unwrap().sword_cooldown = cool;
        for _ in 0..40 {
            run.step(&swinging(1));
            if run.players[&1].swing == 8 {
                break;
            }
        }
        release(&mut run);
        run.kingdom.woods.told_tap.contains(&1) && run.found_line().is_some_and(|l| l.contains("TAP THE SWING"))
    });
    assert!(told, "a held key on the beat is capped and the knight told to tap");
    let mut run = surface(2);
    at(&mut run, 1, spot);
    face(&mut run, 1);
    at(&mut run, 2, spot);
    face(&mut run, 2);
    let t1 = beat(&mut run, 1, 1, None);
    for _ in 0..7 {
        release(&mut run);
    }
    beat(&mut run, 2, 1, None);
    assert_eq!(run.kingdom.woods.rhythm.get(&2).map(|r| r.0), Some(t1), "knight two joined knight one's beat");
    let _ = t1;
}

#[test]
fn three_swings_on_a_held_key_whatever_they_land_tell_the_knight_to_tap() {
    let mut run = surface(1);
    let spot = by_a_tree(&run);
    at(&mut run, 1, spot);
    face(&mut run, 1);
    for _ in 0..120 {
        run.step(&swinging(1));
        if run.kingdom.woods.told_tap.contains(&1) {
            break;
        }
    }
    assert!(run.kingdom.woods.told_tap.contains(&1), "told to tap");
    assert!(run.found_line().is_some_and(|l| l.contains("TAP THE SWING")) || run.log_of(1).is_some(), "{:?}", run.found_line());
}

#[test]
fn two_knights_clean_on_one_beat_at_one_tree_are_a_duet_its_word_over_the_tree() {
    let mut run = surface(2);
    let spot = by_a_tree(&run);
    for id in [1, 2] {
        at(&mut run, id, spot);
        face(&mut run, id);
    }
    let (tree, _) = run.tree_for(1).expect("a tree faced");
    assert_eq!(run.tree_for(2).map(|t| t.0), Some(tree));
    release(&mut run);
    release(&mut run);
    let t = run.tick;
    for id in [1u32, 2] {
        run.kingdom.woods.rhythm.insert(id, (t, t));
    }
    while run.tick + 1 < t + FELL_BEAT {
        release(&mut run);
    }
    let both: BTreeMap<u32, Input> = [1u32, 2].into_iter().map(|id| (id, Input { swing: true, ..Default::default() })).collect();
    run.step(&both);
    assert_eq!(run.kingdom.woods.duet.map(|d| d.0), Some(tree), "TOGETHER! at the tree");
    assert!(!run.found_line().is_some_and(|l| l.contains("TOGETHER")), "not on the line below");
}

#[test]
fn while_a_knights_beat_runs_they_alone_hear_a_knock_on_each_beat() {
    let mut run = surface(1);
    let spot = by_a_tree(&run);
    at(&mut run, 1, spot);
    face(&mut run, 1);
    let t = beat(&mut run, 1, 1, None);
    let mut heard = Vec::new();
    for _ in 0..(LOSE_AFTER + FELL_BEAT * 2) {
        run.seat_sounds.clear();
        release(&mut run);
        if run.seat_sounds.iter().any(|&(id, s)| id == 1 && s == "beat_knock") {
            heard.push(run.tick);
        }
    }
    assert!(!heard.is_empty(), "a knock heard");
    assert!(heard.iter().all(|&k| (k - t) % FELL_BEAT == 0), "on the beat: {heard:?} from {t}");
    assert!(heard.iter().all(|&k| k - t <= LOSE_AFTER), "only while the beat runs: {heard:?}");
}

#[test]
fn the_tick_a_swing_arrived_reaches_the_guests_who_draw_its_ghost() {
    let mut woods = Woods::default();
    woods.arrived.insert(1, 4_000);
    let back: Woods = serde_json::from_str(&serde_json::to_string(&woods).unwrap()).unwrap();
    assert_eq!(back.arrived.get(&1), Some(&4_000));
}

#[test]
fn a_streak_lapses_for_a_knight_alone_and_a_carried_load_keeps_its_clock_still() {
    let mut run = surface(1);
    let t = run.tick;
    run.kingdom.woods.streaks.insert(1, (6, t));
    run.kingdom.woods.sure_at.insert(1, 10);
    run.tick = t + STREAK_GAP + 1;
    assert_eq!(run.streak(1, Cut::Good), 0, "lapsed alone too");
    assert!(run.kingdom.woods.streaks.get(&1).is_none());
    assert!(run.kingdom.woods.sure_at.get(&1).is_none(), "its next find goes with it");
    let t = run.tick;
    run.kingdom.woods.streaks.insert(1, (4, t));
    run.players.get_mut(&1).unwrap().log = Some(crate::world::materials::Wood::Oak);
    for _ in 0..(STREAK_GAP + 30) {
        release(&mut run);
    }
    assert!(run.kingdom.woods.streaks.get(&1).is_some_and(|s| run.tick - s.1 <= STREAK_GAP), "kept while carrying");
    run.players.get_mut(&1).unwrap().log = None;
    assert_eq!(run.streak(1, Cut::Clean), 5, "and it goes on");
    run.players.get_mut(&1).unwrap().log = Some(crate::world::materials::Wood::Oak);
    for _ in 0..(3 * STREAK_GAP + 30) {
        release(&mut run);
    }
    assert!(run.kingdom.woods.streaks.get(&1).is_none(), "a parked streak lapses");
    run.players.get_mut(&1).unwrap().log = None;
    let t = run.tick;
    run.kingdom.woods.streaks.insert(1, (7, t));
    for _ in 0..(STREAK_GAP + 10) {
        release(&mut run);
    }
    run.players.get_mut(&1).unwrap().log = Some(crate::world::materials::Wood::Oak);
    release(&mut run);
    assert!(run.kingdom.woods.streaks.get(&1).is_none(), "lapsed stays lapsed");
}

#[test]
fn the_sure_find_at_ten_is_two_logs_of_heartwood() {
    let mut run = surface(1);
    let spot = by_a_tree(&run);
    at(&mut run, 1, spot);
    face(&mut run, 1);
    let t = beat(&mut run, 1, 1, None);
    run.kingdom.woods.streaks.insert(1, (2 * SURE_FIND - 1, t));
    run.kingdom.woods.sure_at.insert(1, 2 * SURE_FIND);
    let laid = run.kingdom.woods.laid.len();
    let mut t = Some(t);
    for _ in 0..3 {
        t = Some(beat(&mut run, 1, 1, t));
        if run.log_of(1).is_some() {
            break;
        }
    }
    assert!(run.log_of(1).is_some());
    assert_eq!(run.kingdom.woods.laid.len(), laid + 2, "two logs of heartwood");
    assert_eq!(run.kingdom.woods.next_sure(1), run.kingdom.woods.streaks[&1].0 + SURE_FIND);
}

#[test]
fn the_first_time_a_streaks_clock_runs_low_the_knight_is_told_once_what_keeps_it() {
    let mut run = surface(1);
    let t = run.tick;
    run.kingdom.woods.streaks.insert(1, (3, t));
    let mut told = 0;
    for _ in 0..STREAK_GAP {
        release(&mut run);
        if run.found_line().is_some_and(|l| l.contains("A STREAK FADES")) && run.found.as_ref().is_some_and(|f| f.0 == run.tick) {
            told += 1;
        }
    }
    assert_eq!(told, 1, "told once");
    let t = run.tick;
    run.kingdom.woods.streaks.insert(1, (3, t));
    run.found = None;
    for _ in 0..STREAK_GAP {
        release(&mut run);
    }
    assert!(!run.found_line().is_some_and(|l| l.contains("A STREAK FADES")));
}

#[test]
fn a_full_camp_is_answered_by_building_a_warehouse_that_gives_room() {
    let c = catalog();
    let w = &c.plans["depot"];
    assert_eq!(w.name, "Warehouse");
    assert!(w.storage >= 100, "a warehouse is room for every good");
    assert!(w.requires.is_empty() && c.hillside_menu.iter().any(|p| p == "depot"), "and the hillside can build it from the start");
}

#[test]
#[ignore = "writes the store shed: ANGEL_DESCENT_STILLS=<dir>"]
fn write_the_store_shed() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    use crate::render::overworld::works_kit::{flat, State};
    for (name, state) in [("shed-idle", State::Idle), ("shed-work", State::Working)] {
        let im = flat("store-shed", state, 0).expect("drawn");
        let mut bg = crate::render::overworld::ink::Img::new(im.w, im.h);
        bg.rect(0, 0, im.w, im.h, 'm');
        bg.stamp(&im, 0, 0);
        image::RgbImage::from_raw(bg.w as u32, bg.h as u32, bg.rgb_bytes()).unwrap().save(dir.join(format!("{name}.png"))).unwrap();
    }
}

#[test]
fn a_store_added_to_the_menu_comes_after_the_mending_hands_so_no_hotbar_place_moves() {
    use crate::rules::hillside::{tools, Tool};
    let all = tools();
    let mend = all.iter().position(|t| matches!(t, Tool::Mend)).expect("the mending hands");
    let shed = all.iter().position(|t| matches!(t, Tool::Plan("store-shed"))).expect("the store shed");
    assert!(shed > mend, "after the mending hands");
    let depot = all.iter().position(|t| matches!(t, Tool::Plan("depot"))).unwrap();
    assert!(matches!(all[depot + 1], Tool::Plan("carters-yard")), "{:?}", all[depot + 1]);
}

#[test]
fn a_bush_before_a_knight_is_slashed_gives_what_it_hid_and_grows_back() {
    if !crate::world::plan::tabula() {
        return;
    }
    let mut run = surface(1);
    let keep = crate::kingdom::hillside::KEEP_CENTRE;
    let (bx, by) = (0..200)
        .flat_map(|d| [(i32::from(keep.0) + 20 + d, i32::from(keep.1) + 30)])
        .find(|&(x, y)| bush_at(x, y) && run.room().tile(x, y) == crate::rules::Tile::Floor && run.room().tile(x - 1, y) == crate::rules::Tile::Floor)
        .expect("a bush out in the country");
    at(&mut run, 1, ((bx as f32 - 0.5) * crate::rules::TILE_UNITS, (by as f32 + 0.5) * crate::rules::TILE_UNITS));
    if let Some(h) = run.players.get_mut(&1) {
        (h.aim_x, h.aim_y) = (1.0, 0.0);
    }
    assert_eq!(run.bush_before(1), Some((bx as i16, by as i16)));
    swing(&mut run, 1, 1);
    assert!(run.kingdom.woods.bushes.contains_key(&(bx as i16, by as i16)), "slashed");
    assert_eq!(run.bush_before(1), None, "stubble now");
    let t = run.kingdom.woods.bushes[&(bx as i16, by as i16)].0;
    run.tick = t + REGROW;
    release(&mut run);
    assert!(!run.kingdom.woods.bushes.contains_key(&(bx as i16, by as i16)), "grown back");
}

#[test]
fn a_run_with_cut_bushes_saves_and_is_captured_and_reads_back() {
    let mut run = surface(1);
    run.kingdom.woods.bushes.insert((140, 120), (500, BushGift::Coin(2).code()));
    run.kingdom.woods.bushes.insert((-3, 7), (501, BushGift::Heart.code()));
    let text = serde_json::to_string(&run).expect("the run saves");
    let back: Run = serde_json::from_str(&text).expect("and reads back");
    assert_eq!(back.kingdom.woods.bushes, run.kingdom.woods.bushes);
    assert!(crate::rules::runtime_state::capture(&run).is_ok(), "and the rules' capture takes it");
    assert_eq!(BushGift::of_code(BushGift::Coin(2).code()), BushGift::Coin(2));
}

#[test]
fn rain_falling_brings_a_cut_bush_back_a_third_sooner() {
    use crate::world::weather::{spell, EASE, SPELL, Weather};
    let mut run = surface(1);
    let seed = run.seed;
    let find = |wet: bool| (2..4000u64).find(|&k| if wet { spell(k, seed).wets() } else { matches!(spell(k, seed), Weather::Clear | Weather::Fair) }).unwrap();
    let tile = (10i16, 10i16);
    for (wet, back) in [(true, true), (false, false)] {
        let t = find(wet) * SPELL + EASE;
        run.kingdom.woods.bushes.insert(tile, (t - 130 * u64::from(crate::rules::HZ), 0));
        run.tick = t;
        release(&mut run);
        assert_eq!(!run.kingdom.woods.bushes.contains_key(&tile), back, "rain {wet}");
        run.kingdom.woods.bushes.clear();
    }
}
