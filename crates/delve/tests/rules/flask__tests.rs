//! The flask: every knight's own draught, filled by kills and by time,
//! drunk with its key; and the mana potion that fills the ultimate.
use super::*;
use std::collections::BTreeMap;

fn quiet() -> Run {
    let mut run = Run::new(21, 1, None);
    run.calm_for_test();
    run.enemies.clear();
    run.projectiles.clear();
    run
}

fn step(run: &mut Run, input: Input) {
    run.step(&BTreeMap::from([(1, input)]));
}

fn drink() -> Input {
    Input { flask: true, ..Default::default() }
}

fn hurt(run: &mut Run, hp: u32) {
    let hero = run.players.get_mut(&1).unwrap();
    hero.hp = hp;
    hero.invulnerable = 1000;
}

#[test]
fn a_knight_starts_with_a_full_flask_and_an_old_save_comes_back_to_one() {
    let run = quiet();
    assert_eq!(run.players[&1].flask, FULL);
    assert!(run.players[&1].hand.iter().all(|c| c != POTION), "no red potion in a fresh kit");
    let mut tree = serde_json::to_value(&run.players[&1]).unwrap();
    tree.as_object_mut().unwrap().remove("flask");
    let hero: Hero = serde_json::from_value(tree).expect("an old save's knight reads");
    assert_eq!(hero.flask, FULL, "and carries a full flask");
}

#[test]
fn the_flask_key_drinks_it_all_and_a_full_one_mends_most() {
    let mut run = quiet();
    hurt(&mut run, 10);
    step(&mut run, drink());
    let hero = &run.players[&1];
    assert_eq!(hero.hp, 10 + FULL_HEAL);
    assert!(hero.flask < SIP, "drunk to the dregs");
    let mut run = quiet();
    hurt(&mut run, 10);
    run.players.get_mut(&1).unwrap().flask = FULL / 2;
    step(&mut run, drink());
    assert_eq!(run.players[&1].hp, 10 + HEAL / 2);
}

#[test]
fn holding_the_key_drinks_once() {
    let mut run = quiet();
    hurt(&mut run, 10);
    step(&mut run, drink());
    let after = run.players[&1].hp;
    run.players.get_mut(&1).unwrap().flask = FULL;
    for _ in 0..5 {
        step(&mut run, drink());
    }
    assert_eq!(run.players[&1].hp, after, "a held key is one press");
    step(&mut run, Input::default());
    step(&mut run, drink());
    assert!(run.players[&1].hp > after, "pressed again, it drinks again");
}

#[test]
fn a_dry_flask_or_a_whole_knight_keeps_what_is_in_it() {
    let mut run = quiet();
    hurt(&mut run, 10);
    run.players.get_mut(&1).unwrap().flask = SIP - 10;
    step(&mut run, drink());
    assert_eq!(run.players[&1].hp, 10, "under a quarter it will not pour");
    let mut run = quiet();
    let hero = run.players.get_mut(&1).unwrap();
    hero.hp = hero.max_hp;
    step(&mut run, drink());
    assert_eq!(run.players[&1].flask, FULL, "nothing to mend: it stays full");
}

#[test]
fn time_and_kills_fill_the_flask() {
    let mut run = quiet();
    run.players.get_mut(&1).unwrap().flask = 0;
    for _ in 0..30 {
        step(&mut run, Input::default());
    }
    let dripped = run.players[&1].flask;
    assert!(dripped >= 30 * DRIP && dripped < SIP, "a drop a tick: {dripped}");
    assert_eq!(FULL / DRIP / HZ, 120);

    let mut run = quiet();
    run.join_seat(2, "Friend");
    for hero in run.players.values_mut() {
        hero.flask = 0;
    }
    let dead = |foe: u32, boss: bool| gore::Slain { id: 9, kind: EnemyKind::Goblin, x: 5.0, y: 5.0, r: 0.5, foe, boss };
    run.credit_flasks(&[dead(1, false)]);
    assert_eq!(run.players[&1].flask, KILL, "the killer's gulp");
    assert_eq!(run.players[&2].flask, FRIEND_KILL, "a friend's sip");
    run.credit_flasks(&[dead(2, true)]);
    assert_eq!(run.players[&1].flask, KILL + GUARDIAN, "a guardian's fall is half a flask for all");
    let dummy = gore::Slain { kind: EnemyKind::Dummy, ..dead(1, false) };
    run.credit_flasks(&[dummy]);
    assert_eq!(run.players[&1].flask, KILL + GUARDIAN, "a training dummy fills nothing");
    assert_eq!(FULL / KILL, 20);
}

#[test]
fn a_potion_given_is_poured_into_the_flask_and_no_potion_lies_on_a_floor() {
    let mut run = quiet();
    let hero = run.players.get_mut(&1).unwrap();
    hero.flask = 0;
    assert!(hero.pour_potion());
    assert_eq!(hero.flask, POUR);
    assert!(hero.hand.is_empty(), "nothing in hand");
    assert_eq!(run.book.get(POTION).unwrap().drop, 0, "the red potions no longer drop");
    let mut run = quiet();
    hurt(&mut run, 10);
    run.players.get_mut(&1).unwrap().hand = vec![POTION.into()];
    step(&mut run, Input { play: 1, ..Default::default() });
    assert!(run.players[&1].hand.is_empty());
    assert!(run.players[&1].hp > 10);
}

#[test]
fn the_flask_saves_and_is_captured_and_reads_back() {
    let mut run = quiet();
    run.players.get_mut(&1).unwrap().flask = 1234;
    let text = serde_json::to_string(&run).expect("the run saves");
    let back: Run = serde_json::from_str(&text).expect("and reads back");
    assert_eq!(back.players[&1].flask, 1234);
    let captured = runtime_state::capture(&run).expect("the rules' capture takes it");
    assert_eq!(captured.run["players"]["1"]["flask"], 1234);
}

#[test]
fn the_flask_key_rides_the_command_and_the_hud() {
    let cmd = command::DelveCmd { held: drink(), pressed: drink() };
    let mut bytes = Vec::new();
    cmd.encode(&mut bytes);
    assert!(bytes.len() <= command::MAX_BYTES);
    assert_eq!(command::DelveCmd::decode(&bytes), Some(cmd));
    let mut plain = Vec::new();
    command::DelveCmd::default().encode(&mut plain);
    assert_eq!(plain.len(), 4);

    let mut run = quiet();
    run.players.get_mut(&1).unwrap().flask = FULL / 2;
    let keys = hud::Keys::FIRST;
    let slot = run.hud(1, &keys).unwrap().flask.expect("the HUD shows the flask");
    assert_eq!((slot.key.as_str(), slot.state.as_str()), ("B", "50%"));
    assert!((slot.fill - 0.5).abs() < 1e-6);
    let icon = run.tray(1, &keys).into_iter().find(|i| i.slot == tray::Slot::Flask).expect("and the bar");
    assert_eq!(icon.key, "B");
    run.players.get_mut(&1).unwrap().flask = 0;
    assert_eq!(run.hud(1, &keys).unwrap().flask.unwrap().state, "dry");
    run.players.get_mut(&1).unwrap().flask = FULL;
    assert_eq!(run.hud(1, &keys).unwrap().flask.unwrap().state, "ready");
    assert!(keys.kit_line().contains("B flask"));
}

#[test]
fn a_mana_potion_is_rarer_loot_that_fills_the_ultimate_at_once() {
    let mut run = quiet();
    let card = run.book.get("mana-potion").expect("the book holds mana potions").clone();
    assert_eq!(card.kind, cards::Kind::Play, "held in hand, drunk with the quaff key");
    assert!(card.effects.iter().any(|e| matches!(e, cards::Effect::Mana(100))));
    assert!(card.drop > 0 && card.drop < 10, "it drops, rarer than the red potions did");
    let hero = run.players.get_mut(&1).unwrap();
    hero.ult_charge = 0;
    hero.hand = vec!["mana-potion".into()];
    step(&mut run, Input { play: 1, ..Default::default() });
    assert_eq!(run.players[&1].ult_charge, ults::ULT_FULL, "the ultimate is full at once");
    assert!(run.players[&1].hand.is_empty(), "the potion is drunk");
    run.players.get_mut(&1).unwrap().hand = vec!["mana-potion".into()];
    for _ in 0..40 {
        step(&mut run, Input::default());
    }
    step(&mut run, Input { play: 1, ..Default::default() });
    assert_eq!(run.players[&1].hand, ["mana-potion"]);
}

#[test]
fn a_mana_potion_on_the_floor_is_taken_into_the_hand() {
    let mut run = quiet();
    let (x, y) = (run.players[&1].x, run.players[&1].y);
    run.players.get_mut(&1).unwrap().hand.clear();
    run.drop_item("mana-potion".into(), x, y, None);
    for _ in 0..3 {
        step(&mut run, Input::default());
    }
    assert_eq!(run.players[&1].hand, ["mana-potion"], "picked up like any loot");
}
