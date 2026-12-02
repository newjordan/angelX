//! What a knight carries, in plain words (`carrying`): each thing named,
//! with a line made from its own effects and the rules' own numbers saying
//! what it does and why a knight would want it (2026-11-20 playtest: "items
//! should have descriptions you can read (when you hit tab) that describe
//! their purpose. Most are useless.").

use super::*;

fn knight() -> Run {
    let mut run = Run::new(4, 1, Some("Bree"));
    run.begin_in(Pack::Crypt);
    run
}

fn line<'a>(list: &'a [Carried], name: &str) -> &'a Carried {
    list.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("{name} in {list:#?}"))
}

#[test]
fn every_card_in_the_book_says_what_it_does_from_its_own_effects() {
    let run = knight();
    for card in &run.book.cards {
        if card.effects.is_empty() {
            continue;
        }
        let does = effects_do(card);
        if std::env::var_os("SHOW_ITEMS").is_some() {
            println!("{:?}\t{}\t{}\t{does}", card.kind, card.name, card.effects.iter().map(|e| e.label()).collect::<Vec<_>>().join(", "));
        }
        assert!(does.len() > 8 && does.ends_with('.'), "{}: {does:?}", card.id);
        assert!(!does.contains('`') && !does.contains(" N "), "{}: plain words, its numbers in place: {does}", card.id);
        for effect in &card.effects {
            let (_, value) = effect.parts();
            let said = effect_does(*effect);
            let quiet = matches!(
                effect,
                cards::Effect::Cast(_)
                    | cards::Effect::Area(_)
                    | cards::Effect::Armor(_)
                    | cards::Effect::Homing(_)
                    | cards::Effect::Fart(_)
                    | cards::Effect::Burn(_)
                    | cards::Effect::Chill(_)
                    | cards::Effect::Poison(_)
                    | cards::Effect::Boomerang(_)
                    | cards::Effect::Moth(_)
                    | cards::Effect::Feat(_)
                    | cards::Effect::Mana(_)
            ) || effect.summon().is_some()
                || value <= 1;
            let named = said.contains(&value.to_string()) || (value == 2 && said.contains("twice"));
            assert!(quiet || named, "{}: {said} says {value}", card.id);
        }
    }
}

#[test]
fn a_fresh_knight_reads_their_weapon_their_guard_and_what_they_wear() {
    let run = knight();
    let list = run.carried_by(1);
    assert!(list.iter().any(|c| c.how == "weapon · F" && c.does.contains("F attacks")), "{list:#?}");
    let guard = list.iter().find(|c| c.how == "guard · Space").expect("a guard");
    assert!(guard.does.contains("Space"), "{guard:?}");
    let helm = list.iter().find(|c| c.how == "worn" || c.how == "missing").expect("the helm");
    assert!(helm.does.contains(&format!("{}%", gear::BARE_HEAD)), "{helm:?}");
    assert!(run.carried_by(9).is_empty(), "no knight, nothing carried");
}

#[test]
fn a_held_card_says_its_number_and_that_it_is_always_at_work() {
    let mut run = knight();
    let hero = run.players.get_mut(&1).unwrap();
    hero.deck.push("quick-draw".into());
    let book = run.book.clone();
    run.players.get_mut(&1).unwrap().rebonus(&book);
    let list = run.carried_by(1);
    let card = line(&list, "Quick Draw");
    assert_eq!(card.how, "held");
    assert_eq!(card.numbers, "rate +20%");
    assert!(card.does.contains("shoot and swing 20% faster"), "{card:?}");
    assert!(card.does.contains("Always at work"), "{card:?}");
    assert!(!card.does.contains("adds nothing"), "{card:?}");
}

#[test]
fn a_copy_that_adds_nothing_past_the_cap_says_so() {
    let mut run = knight();
    let book = run.book.clone();
    let hero = run.players.get_mut(&1).unwrap();
    hero.deck.extend(["mail".to_string(), "mail".to_string()]);
    hero.rebonus(&book);
    let list = run.carried_by(1);
    let mail = list.iter().find(|c| c.name.ends_with("x2")).expect("two mail");
    assert!(mail.does.contains("More copies count for less (50%, then 25% of one, then none)"), "{mail:?}");
    assert!(mail.does.contains("Right now it adds nothing"), "{mail:?}");
}

#[test]
fn a_card_whose_one_word_is_capped_says_which_part_adds_nothing() {
    let mut run = knight();
    let book = run.book.clone();
    let hero = run.players.get_mut(&1).unwrap();
    hero.deck.extend(["storm-tab".to_string(), "stormrail-ticket".to_string()]);
    hero.rebonus(&book);
    let list = run.carried_by(1);
    let ticket = line(&list, "Stormrail Ticket");
    assert!(ticket.does.contains("Right now its chain adds nothing"), "{ticket:?}");
    let tab = line(&list, "Storm Tab");
    assert!(tab.does.contains("Right now it adds nothing"), "{tab:?}");
}

#[test]
fn the_hand_says_which_card_z_uses() {
    let mut run = knight();
    run.players.get_mut(&1).unwrap().hand = vec!["potion".into(), "holy-water".into()];
    let list = run.carried_by(1);
    let first = line(&list, "Potion");
    assert_eq!(first.how, "in hand · Z");
    assert!(first.does.starts_with("Restores 40 health."), "{first:?}");
    let second = list.iter().find(|c| c.how == "in hand").expect("the second card");
    assert!(second.does.contains("nothing can hurt you for 3 seconds") || second.does.contains("Nothing can hurt you for 3 seconds"), "{second:?}");
}

#[test]
fn a_curio_says_its_boon_and_its_catch() {
    let mut run = knight();
    let curio = &curios::CURIOS[0];
    run.players.get_mut(&1).unwrap().pockets.items.push(curio.id.into());
    let list = run.carried_by(1);
    let c = line(&list, curio.name);
    assert_eq!(c.how, "curio");
    assert!(c.does.to_uppercase().contains(curio.boon) && c.does.to_uppercase().contains(curio.bane), "{c:?}");
    assert!(c.does.contains("The catch:"), "{c:?}");
}

#[test]
fn spoils_say_what_in_the_realm_asks_for_them() {
    let bone = spoil_does(Spoil::Bone);
    assert!(bone.contains("Wayside Shrine") || bone.contains("Blaise's Hearth") || bone.contains("Tavern"), "{bone}");
    assert!(bone.contains("Fuel for the type foundry"), "{bone}");
    let hearth = spoil_does(Spoil::Hearthstone);
    assert!(hearth.starts_with("A relic") && hearth.contains("Great Hall"), "{hearth}");
    for spoil in Spoil::ALL {
        let does = spoil_does(spoil);
        if std::env::var_os("SHOW_ITEMS").is_some() {
            println!("{spoil:?}\t{does}");
        }
        assert!(does.contains("Wanted for") || does.contains("Fuel for") || does.contains("Nothing in the realm asks") || spoil == Spoil::Gold, "{spoil:?}: {does}");
    }
    let mut run = knight();
    run.players.get_mut(&1).unwrap().carried.add(Spoil::Bone, 3);
    let list = run.carried_by(1);
    let b = line(&list, "Bone");
    assert_eq!((b.how.as_str(), b.numbers.as_str()), ("spoils", "x3"));
}

#[test]
fn a_block_on_the_shoulders_says_where_it_goes_and_what_its_gem_is_worth() {
    let mut run = knight();
    run.players.get_mut(&1).unwrap().block = Some("limestone".into());
    run.kingdom.woods.gems.insert(1, 17);
    let list = run.carried_by(1);
    let block = list.iter().find(|c| c.how == "shoulders").expect("the block");
    assert!(block.does.contains("stockyard") && block.does.contains("17 gold"), "{block:?}");
}

#[test]
fn the_talisman_says_it_raises_you_once() {
    let mut run = knight();
    run.players.get_mut(&1).unwrap().talisman = true;
    let list = run.carried_by(1);
    let t = line(&list, "The Talisman");
    assert!(t.does.contains("rise again"), "{t:?}");
}

#[test]
fn the_tab_sheet_leads_with_what_the_knight_carries_each_with_its_words_under_it() {
    let mut run = knight();
    let book = run.book.clone();
    let hero = run.players.get_mut(&1).unwrap();
    hero.deck.push("quick-draw".into());
    hero.hand.push("potion".into());
    hero.rebonus(&book);
    let shown = crate::client::sheet(&run, 1);
    if std::env::var_os("SHOW_SHEET").is_some() {
        println!("{shown}");
    }
    let (head, rest) = shown.split_once("\nCARRYING").expect("the heading");
    assert_eq!(head.lines().count(), 1, "nothing but the knight above it: {head}");
    let lines: Vec<&str> = rest.lines().collect();
    let row = lines.iter().position(|l| l.starts_with("  Quick Draw  held  rate +20%")).expect("its row");
    assert!(lines[row + 1].starts_with("  ↳ You shoot and swing 20% faster."), "its words under it: {}", lines[row + 1]);
    let potion = lines.iter().position(|l| l.starts_with("  Potion  in hand · Z")).expect("the potion's row");
    assert!(lines[potion + 1].contains("Restores 40 health"));
    for l in lines.iter().filter(|l| l.starts_with("  ↳ ")) {
        assert!(!l.trim().contains("  "), "{l}");
    }
}
