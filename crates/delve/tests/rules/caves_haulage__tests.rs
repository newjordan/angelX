use super::*;

fn node(layer: u16, good: &str, pile: u32, carts: u8, track: usize) -> Node {
    Node { layer, good: good.into(), pile, carts, track, broken: None, credit: 0 }
}

fn none() -> BTreeMap<u16, BTreeMap<String, u32>> {
    BTreeMap::new()
}

#[test]
fn a_shorter_track_moves_more_and_more_carts_move_more() {
    assert!(cart_pace(1, 10) > cart_pace(1, 40));
    assert_eq!(cart_pace(2, 20), 2 * cart_pace(1, 20));
    assert_eq!(cart_pace(0, 20), 0);
    assert_eq!(cart_pace(3, 0), 0);
    assert_eq!(trip_ticks(10), 2 * 10 * CELL_TICKS + 2 * BAY_TICKS);
    assert_eq!(cart_pace(1, 10), CART_LOAD * SHIFT_TICKS / trip_ticks(10));
}

#[test]
fn ore_from_layer_one_reaches_the_pithead_in_a_shift() {
    let s = shift(&[node(1, "iron-ore", 5, 2, 8)], &none(), &BTreeMap::from([(1, 1)]));
    assert_eq!(s.taken, vec![5]);
    assert_eq!(s.held, vec![Held::Flowing]);
    assert_eq!(s.raised.get("iron-ore"), Some(&5));
    assert!(s.landings.is_empty());
}

#[test]
fn a_head_says_what_holds_it() {
    let lifts = BTreeMap::new();
    let s = shift(
        &[
            node(1, "coal", 9, 0, 0),
            node(1, "coal", 9, 0, 6),
            Node { broken: Some((3, 4)), ..node(1, "coal", 9, 2, 6) },
            node(1, "coal", 0, 2, 6),
        ],
        &none(),
        &lifts,
    );
    assert_eq!(s.held, vec![Held::NoTrack, Held::NoCarts, Held::Broken((3, 4)), Held::Idle]);
    assert_eq!(s.taken, vec![0, 0, 0, 0]);
}

#[test]
fn a_long_track_with_one_cart_is_the_carts_fault() {
    let s = shift(&[node(1, "galena", 40, 1, 60)], &none(), &BTreeMap::from([(1, 4)]));
    assert_eq!(s.held, vec![Held::Carts]);
    assert_eq!(s.taken[0], cart_pace(1, 60));
}

#[test]
fn a_rope_and_basket_holds_everything_back_and_the_landing_fills() {
    let mut landings = none();
    let mut raised = 0;
    for _ in 0..40 {
        let s = shift(&[node(1, "iron-ore", 8, 4, 4)], &landings, &BTreeMap::new());
        raised += s.raised.get("iron-ore").copied().unwrap_or(0);
        landings = s.landings;
    }
    assert_eq!(raised, 40 * lift_pace(0), "a basket raises its pace a shift and no more");
    let waiting: u32 = landings.get(&1).map(|l| l.values().sum()).unwrap_or(0);
    assert_eq!(waiting, LANDING_MOST - lift_pace(0), "the landing filled up");
    let s = shift(&[node(1, "iron-ore", 8, 4, 4)], &landings, &BTreeMap::new());
    assert_eq!(s.held, vec![Held::Lift(1)], "and then it is the lift's fault");
}

#[test]
fn ore_climbs_layer_by_layer_and_the_narrowest_lift_sets_the_pace() {
    let lifts = BTreeMap::from([(3, 3), (2, 1), (1, 2)]);
    let mut landings = none();
    let mut raised = 0;
    let shifts = 30;
    for _ in 0..shifts {
        let s = shift(&[node(3, "crystal", 20, 4, 3), node(3, "ember", 20, 4, 3)], &landings, &lifts);
        raised += s.raised.values().sum::<u32>();
        landings = s.landings;
    }
    let windlass = lift_pace(1);
    assert!(raised <= shifts * windlass, "{raised}");
    assert!(raised >= (shifts - 2) * windlass, "{raised}");
    let waiting: u32 = landings.values().flat_map(|l| l.values()).sum();
    assert!(waiting <= 3 * LANDING_MOST);
}

#[test]
fn nothing_is_made_or_lost_in_a_shift() {
    let lifts = BTreeMap::from([(1, 1), (2, 0), (4, 2)]);
    let mut landings = BTreeMap::from([(2, BTreeMap::from([("coal".to_string(), 7)]))]);
    let nodes = [node(1, "coal", 13, 2, 5), node(2, "sulphur", 30, 3, 9), node(4, "ember", 50, 4, 2)];
    for _ in 0..25 {
        let before: u32 = landings.values().flat_map(|l| l.values()).sum();
        let s = shift(&nodes, &landings, &lifts);
        let taken: u32 = s.taken.iter().sum();
        let after: u32 = s.landings.values().flat_map(|l| l.values()).sum();
        let raised: u32 = s.raised.values().sum();
        assert_eq!(before + taken, after + raised, "ore was made or lost");
        for (n, t) in nodes.iter().zip(&s.taken) {
            assert!(*t <= n.pile);
        }
        for l in s.landings.values() {
            assert!(l.values().sum::<u32>() <= LANDING_MOST);
            assert!(l.values().all(|n| *n > 0), "an empty entry was kept");
        }
        landings = s.landings;
    }
}

#[test]
fn ore_goes_up_before_rock() {
    let landings = BTreeMap::from([(1, BTreeMap::from([("basalt".to_string(), 50), ("ember".to_string(), 50)]))]);
    let s = shift(&[], &landings, &BTreeMap::from([(1, 1)]));
    assert_eq!(s.raised.get("ember"), Some(&lift_pace(1)));
    assert_eq!(s.raised.get("basalt"), None);
}

#[test]
fn a_long_slow_track_still_delivers_its_share_over_shifts() {
    assert_eq!(cart_pace(1, 390), 0);
    let milli = cart_pace_milli(1, 390);
    assert!(milli > 0);
    let mut credit = 0;
    let mut taken = 0;
    let shifts = 40;
    for _ in 0..shifts {
        let s = shift(&[Node { credit, ..node(1, "ember", 48, 1, 390) }], &none(), &BTreeMap::from([(1, 4)]));
        taken += s.taken[0];
        credit = s.credit[0];
    }
    let expect = milli * shifts / 1000;
    assert!(taken >= expect.saturating_sub(1) && taken <= expect + 1, "{taken} against {expect}");
}
