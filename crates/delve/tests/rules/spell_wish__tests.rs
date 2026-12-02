//! A delve's wishes: three plain ones and a super one from its start, and
//! on its second floor a spell wish that lands only as a great spell on
//! its own key (a big cast, a blast on every foe, a long recharge), never
//! on the knight's gun; it fades with its floor.
use super::*;
use crate::rules::hud::SpellPip;
use crate::rules::{genie, host_commands::Journal, runtime_state, wish_jobs};

fn delve(seed: u64) -> Run {
    let mut run = Run::at_home(seed, 2, Some("Matt"), Default::default(), Default::default());
    run.descend_for_test();
    assert_eq!(run.dungeon.depth, 1);
    run
}

fn floor_two(seed: u64) -> Run {
    let mut run = delve(seed);
    run.descend_for_test();
    assert_eq!(run.dungeon.depth, SPELL_FLOOR);
    run
}

fn held(run: &Run, id: u32) -> (u8, u8, bool) {
    let h = &run.players[&id];
    (h.wishes, h.great_wishes, h.spell_wish)
}

fn great_card(source: &str) -> String {
    format!("wish-{}-1", great_id(source))
}

#[test]
fn a_delve_gives_three_wishes_and_a_super_and_floor_two_a_spell_wish_that_fades_with_it() {
    let mut run = delve(4);
    for id in 1..=2 {
        assert_eq!(held(&run, id), (3, 1, false), "a delve starts with three and a super");
    }
    let window = run.window.clone().unwrap();
    assert_eq!((window.given, window.great, window.spell), (3, true, false));
    assert_eq!(SpellPip::of(&run, &run.players[&1]), Some(SpellPip::Coming), "floor 2's, still to come");
    run.boss_gates = None;
    let stairs = run.dungeon.rooms.iter().position(|r| r.kind == RoomKind::Stairs).unwrap();
    run.enter_for_test(stairs);
    let motes = run.players[&1].carried.get(Spoil::Wishmote);
    run.clear_for_test();
    assert_eq!(held(&run, 1), (3, 1, false));
    assert_eq!(run.players[&1].carried.get(Spoil::Wishmote), motes + 1);

    run.descend_for_test();
    assert_eq!(run.dungeon.depth, SPELL_FLOOR);
    for id in 1..=2 {
        assert_eq!(held(&run, id), (3 + overclass::FLOOR_WISHES, 1, true), "floor 2 gives its spell wish and its plain ones");
        assert!(run.can_wish(id));
    }
    assert!(run.window.as_ref().is_some_and(|w| w.spell && w.given == overclass::FLOOR_WISHES && !w.great));
    assert!(run.cues.iter().any(|c| c == "spell_wish"));
    assert_eq!(SpellPip::of(&run, &run.players[&1]), Some(SpellPip::Held));
    assert_eq!(run.upgrade_note(1, &run.upgrades(1)), Some(genie::SPELL_HELD));

    run.descend_for_test();
    assert_eq!(run.dungeon.depth, 3);
    assert_eq!(held(&run, 1), ((3 + 2 * overclass::FLOOR_WISHES).min(overclass::MOST_WISHES), 1, false), "the spell wish was floor 2's");
    assert_eq!(SpellPip::of(&run, &run.players[&1]), None);
}

#[test]
fn a_plain_wish_is_spent_first_and_the_super_wish_only_when_picked() {
    let mut run = delve(6);
    let volley = phrasebook::get("volley").unwrap();
    run.offer_wish(1, &volley.name, Some(&volley)).unwrap();
    let offer = run.players[&1].offer.clone().unwrap();
    assert!(!offer.great, "a plain wish is the scroll's own");
    let takes: Vec<_> = offer.choices.iter().map(|c| c.take).collect();
    assert_eq!(takes, [genie::Take::Said, genie::Take::Super, genie::Take::Deal]);
    assert_eq!(offer.choices[1].steps, 2);
    run.choose(1, 0).unwrap();
    assert_eq!(held(&run, 1), (2, 1, false), "as you said spends a plain wish");
    run.offer_wish(1, &volley.name, Some(&volley)).unwrap();
    run.choose(1, 1).unwrap();
    assert_eq!(held(&run, 1), (2, 0, false), "the super wish, picked");
    assert!(run.players[&1].deck.contains(&volley.card_id(2)), "two steps up: III");
    let mut run = delve(6);
    run.players.get_mut(&1).unwrap().wishes = 0;
    run.offer_wish(1, &volley.name, Some(&volley)).unwrap();
    assert!(run.players[&1].offer.as_ref().unwrap().great);
}

#[test]
fn a_spell_wish_is_said_first_and_lands_a_great_spell_on_its_own_key_not_the_gun() {
    let mut run = floor_two(5);
    let star = phrasebook::get("falling-star").unwrap();
    let bonus = run.players[&1].bonus.clone();
    let deck = run.players[&1].deck.len();
    run.offer_wish(1, &star.name, Some(&star)).unwrap();
    let offer = run.players[&1].offer.clone().unwrap();
    assert!(offer.spell && !offer.great && !offer.star);
    let takes: Vec<_> = offer.choices.iter().map(|c| c.take).collect();
    assert_eq!(takes, [genie::Take::Said, genie::Take::Deal, genie::Take::Plain]);
    let name = run.choose(1, 0).unwrap();
    assert!(name.contains("Great Falling Star"), "{name}");
    assert_eq!(held(&run, 1), (3 + overclass::FLOOR_WISHES, 1, false), "only the spell wish is spent");
    let id = great_card("falling-star");
    let hero = &run.players[&1];
    assert!(hero.spells.iter().any(|s| s.as_deref() == Some(id.as_str())), "a spell slot: its own key");
    assert_eq!(hero.deck.len(), deck + 1);
    let card = run.book.get(&id).unwrap();
    assert!(is_great(card));
    assert_eq!(card.kind, cards::Kind::Spell);
    assert_eq!(card.cooldown, GREAT_COOLDOWN);
    assert!(card.effects.contains(&cards::Effect::Cast(cards::Shape::Meteor)));
    assert!(card.effects.contains(&cards::Effect::Nova(GREAT_NOVA)));
    assert_eq!(hero.bonus, bonus, "nothing on the knight's shots");
    assert_eq!(SpellPip::of(&run, hero), Some(SpellPip::Spent));
    assert!(run.offer_wish(1, &star.name, Some(&star)).is_ok_and(|_| !run.players[&1].offer.as_ref().unwrap().spell), "spent: the next scroll is a plain one");
}

#[test]
fn a_held_wish_said_as_a_spell_wish_is_a_great_spell_and_a_plain_wish_keeps_it() {
    let mut run = floor_two(7);
    let volley = phrasebook::get("volley").unwrap();
    let bonus = run.players[&1].bonus.clone();
    run.offer_wish(1, &volley.name, Some(&volley)).unwrap();
    run.choose(1, 2).unwrap();
    assert_eq!(held(&run, 1), (2 + overclass::FLOOR_WISHES, 1, true));
    assert!(run.players[&1].deck.contains(&volley.card_id(0)));
    let bonus_with_volley = run.players[&1].bonus.clone();
    assert_ne!(bonus_with_volley, bonus);
    run.offer_wish(1, &volley.name, Some(&volley)).unwrap();
    run.choose(1, 0).unwrap();
    assert_eq!(held(&run, 1), (2 + overclass::FLOOR_WISHES, 1, false));
    let card = run.book.get(&great_card("volley")).unwrap().clone();
    assert!(is_great(&card), "{:?}", card.effects);
    assert_eq!(run.players[&1].bonus, bonus_with_volley, "the gun is as the volley left it");
    assert!(run.players[&1].deck.contains(&volley.card_id(0)), "the volley is still held");
}

#[test]
fn every_wish_the_book_knows_makes_a_great_spell_the_checker_passes() {
    for wish in phrasebook::book().iter() {
        let (ladder, card) = great(wish, &wish.name).unwrap_or_else(|why| panic!("{}: {why}", wish.id));
        assert!(is_great(&card), "{}: {:?}", wish.id, card.effects);
        assert_eq!(ladder.tiers.len(), 1);
        assert_eq!(card.id, ladder.card_id(0));
        assert!(card.id.len() <= 32, "{}", card.id);
        assert!(card.arm.is_none() && card.guard.is_none() && card.ult.is_none());
        assert!(card.effects.iter().all(|e| !matches!(e, cards::Effect::Damage(_) | cards::Effect::Rate(_) | cards::Effect::Shots(_) | cards::Effect::Size(_))), "{}: nothing for the gun", wish.id);
    }
    let read = |text: &str| phrasebook::read(&format!("{}\n{text}", phrasebook::LEARNED)).remove(0);
    let blizzard = read("wish frozen-gale | Frozen Gale\nkind spell\nsay a blizzard\ntier cast field frost; cooldown 9 :: Snow\n");
    assert_eq!(cast_of(&blizzard, "a blizzard"), Cast::Area(cards::Form::Field, cards::Element::Frost));
    let arrows = read("wish hot-arrows | Hot Arrows\nsay hot arrows\ntier burn 1 :: Hot\n");
    assert_eq!(cast_of(&arrows, "hot arrows"), Cast::Area(cards::Form::Nova, cards::Element::Fire));
    assert_eq!(cast_of(&arrows, "a lightning pillar"), Cast::Area(cards::Form::Pillar, cards::Element::Storm));
    assert_eq!(cast_of(&arrows, "a nice meteor shower"), Cast::Meteor, "\"nice\" is no ice");
    assert_eq!(cast_of(&arrows, "a rain of meteors"), Cast::Area(cards::Form::Field, cards::Element::Fire), "the first shape said");
    let (_, holy) = great(&arrows, "holy light").unwrap();
    assert!(holy.effects.contains(&cards::Effect::Heal(GREAT_HEAL)), "a holy one mends its caster too");
}

#[test]
fn a_great_spell_blasts_every_foe_in_the_room_and_waits_its_long_recharge() {
    let mut run = Run::new(21, 1, None);
    run.dungeon.depth = SPELL_FLOOR;
    run.players.get_mut(&1).unwrap().spell_wish = true;
    let star = phrasebook::get("falling-star").unwrap();
    run.offer_wish(1, &star.name, Some(&star)).unwrap();
    run.choose(1, 0).unwrap();
    let fight = run.dungeon.rooms.iter().position(|r| r.kind == RoomKind::Fight && !r.great()).unwrap();
    run.open_room_for_test(fight);
    run.enter_for_test(fight);
    run.calm_for_test();
    run.enemies.clear();
    for (x, y) in [(4.0, 4.0), (20.0, 5.0), (6.0, 18.0)] {
        run.spawn_at_for_test(EnemyKind::Demon, x, y);
    }
    for e in &mut run.enemies {
        e.dormant = true;
    }
    run.phase = Phase::Fighting;
    let hp: Vec<u32> = run.enemies.iter().map(|e| e.hp).collect();
    let id = great_card("falling-star");
    let slot = run.players[&1].spells.iter().position(|s| s.as_deref() == Some(id.as_str())).unwrap();
    run.players.get_mut(&1).unwrap().spell_cooldowns[slot] = 0;
    run.step(&BTreeMap::from([(1, Input { cast: slot as u8 + 1, ..Input::default() })]));
    for (e, before) in run.enemies.iter().zip(&hp) {
        assert!(before - e.hp >= GREAT_NOVA, "every foe struck for the blast: {before} -> {}", e.hp);
    }
    let wait = run.players[&1].spell_cooldowns[slot];
    assert!(wait >= GREAT_COOLDOWN * HZ - 2, "a long recharge: {wait} ticks");
}

#[test]
fn new_words_on_a_spell_wish_are_written_and_land_as_a_great_spell_or_come_back() {
    let mut run = floor_two(9);
    run.offer_wish(1, "a giant fire tornado", None).unwrap();
    let offer = run.players[&1].offer.clone().unwrap();
    assert!(offer.spell);
    run.choose(1, 0).unwrap();
    assert_eq!(held(&run, 1), (3 + overclass::FLOOR_WISHES, 1, false), "spent at the scroll");
    let ask = run.asked.last().cloned().unwrap();
    assert!(ask.spell && ask.steps == 1 && !ask.great);
    let saved = serde_json::to_value(&run).unwrap();
    let back: Run = serde_json::from_value(saved).unwrap();
    assert_eq!(back.asked, run.asked);
    let mut journal = Journal::new("spell-session".into(), 2);
    let claim = journal.claim_wish(&mut run, ask.clone(), "Matt".into()).unwrap();
    let written = phrasebook::read(&format!(
        "{}\nwish fire-tornado | Fire Tornado\nsay a giant fire tornado\ntier burn 1; size 1 :: A hot wind\n",
        phrasebook::LEARNED
    ))
    .remove(0);
    let bonus = run.players[&1].bonus.clone();
    let done = journal.complete_wish(&mut run, &claim, Some(written.clone()), Some(written.clone()), true, None).unwrap();
    assert!(matches!(&done.outcome, wish_jobs::Outcome::Granted(name) if name.contains("Great Fire Tornado")), "{:?}", done.outcome);
    let card = run.book.get(&great_card("fire-tornado")).unwrap();
    assert!(is_great(card));
    assert!(card.effects.iter().any(|e| matches!(e, cards::Effect::Area(a) if a.element == cards::Element::Fire)));
    assert_eq!(run.players[&1].bonus, bonus, "the held entry gave the gun nothing");
    assert!(!run.players[&1].deck.contains(&written.card_id(0)));

    let mut run = floor_two(10);
    run.offer_wish(1, "a giant fire tornado", None).unwrap();
    run.choose(1, 0).unwrap();
    let ask = run.asked.last().cloned().unwrap();
    let mut journal = Journal::new("spell-session".into(), 2);
    let claim = journal.claim_wish(&mut run, ask, "Matt".into()).unwrap();
    let done = journal.complete_wish(&mut run, &claim, None, None, false, Some("no model".into())).unwrap();
    assert!(matches!(done.outcome, wish_jobs::Outcome::Refunded(_)));
    assert_eq!(held(&run, 1), (3 + overclass::FLOOR_WISHES, 1, true), "the spell wish is back");
}

#[test]
fn spell_wishes_survive_the_save_and_the_checkpoint_and_old_saves_load() {
    let mut run = floor_two(11);
    let star = phrasebook::get("falling-star").unwrap();
    run.offer_wish(2, &star.name, Some(&star)).unwrap();
    let saved = serde_json::to_value(&run).unwrap();
    assert_eq!(saved["players"]["1"]["spell_wish"], serde_json::json!(true));
    let back: Run = serde_json::from_value(saved.clone()).unwrap();
    assert_eq!(held(&back, 1), (3 + overclass::FLOOR_WISHES, 1, true));
    assert_eq!(back.players[&2].offer, run.players[&2].offer, "an open spell scroll is kept");
    assert!(back.window.as_ref().is_some_and(|w| w.spell));
    let checkpoint = runtime_state::capture(&run).unwrap();
    let restored = runtime_state::restore(checkpoint).unwrap();
    assert_eq!(held(&restored, 1), (3 + overclass::FLOOR_WISHES, 1, true));
    assert_eq!(restored.players[&2].offer, run.players[&2].offer);
    assert_eq!(restored.window, run.window);
    assert!(run.wire_copy().players[&1].spell_wish);
    let mut old = saved;
    for hero in old["players"].as_object_mut().unwrap().values_mut() {
        let hero = hero.as_object_mut().unwrap();
        hero.remove("spell_wish");
        hero.remove("offer");
    }
    old["window"].as_object_mut().unwrap().remove("spell");
    let back: Run = serde_json::from_value(old).unwrap();
    assert!(!back.players[&1].spell_wish);
    assert!(!back.window.unwrap().spell);
    let quiet = delve(11);
    let json = serde_json::to_value(&quiet).unwrap();
    assert!(!json.to_string().contains("spell_wish"));
    assert!(json["window"].get("spell").is_none());
}

#[test]
fn a_knight_joining_on_floor_two_holds_a_starts_wishes_and_its_spell_wish() {
    let mut run = floor_two(12);
    run.join_seat(3, "Late");
    assert_eq!(held(&run, 3), (3, 1, true));
    run.descend_for_test();
    assert_eq!(held(&run, 3), (3 + overclass::FLOOR_WISHES, 1, false));
}
