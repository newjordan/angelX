//! What a knight carries, in plain words, for the Tab sheet
//! (`client::sheet`): each thing's name, what sort it is and the key that
//! uses it, its numbers, and a line saying what it does for them and why
//! they would want it. 2026-11-20 playtest: "items should have descriptions
//! you can read (when you hit tab) that describe their purpose. Most are
//! useless."
//!
//! The words are made from the things' own effects and the rules' own
//! numbers wherever they can be (a card's effects and its values, the caps
//! and the worth of copies, what the realm's raisings, forges, holdings and
//! stations ask for, a curio's boon and bane), so they stay true as the
//! numbers move. What the rules cannot say for themselves (how a guard
//! moves, what a worn helm keeps off) is written here, beside the numbers
//! it reads. Nothing here keeps state: it reads a run as a seat has it.

use super::*;
use crate::realm::Spoil;
use cards::Effect;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Carried {
    pub name: String,
    pub how: String,
    pub numbers: String,
    pub does: String,
}

fn plural(n: u32) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn times(n: u32) -> String {
    match n {
        1 => "once".into(),
        2 => "twice".into(),
        n => format!("{n} times"),
    }
}

fn seconds(ticks: u32) -> String {
    let hz = HZ;
    match (ticks / hz, ticks % hz) {
        (1, 0) => "a second".into(),
        (n, 0) => format!("{n} seconds"),
        _ => format!("{:.1} seconds", ticks as f32 / hz as f32),
    }
}

fn sentence(words: &str) -> String {
    let words = words.trim().trim_end_matches('.');
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => format!("{}{}.", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn unshout(words: &str) -> String {
    sentence(&words.to_lowercase())
}

pub fn effect_does(effect: Effect) -> String {
    use Effect::*;
    match effect {
        Cast(shape) => format!("looses a {} carrying everything your shots carry", shape.word()),
        Area(area) => format!("casts a {} where you aim", area.words()),
        Cabbages(n) => format!("{n} cabbages fall round your aim, thumping whatever they land on"),
        Imposture(_) => "a counterfeit of you steps out and draws the monsters' fire".into(),
        Hedge(_) => "a square of hedge rises round your aim, with a gap facing you".into(),
        Vesper(_) => "everything with wings falls out of the air and must walk for a moment".into(),
        Patience(_) => "for six seconds you cannot fire, but take half of every blow and mend".into(),
        Frogs(_) => "every small monster near your aim becomes a frog for six seconds".into(),
        Excommunicate(_) => "the nearest monster is read out of the room".into(),
        Heal(n) => format!("restores {n} health"),
        Mana(_) => "fills your ultimate at once".into(),
        Gold(n) => format!("{n} gold into your purse"),
        Bombs(n) => format!("{n} more bomb{}", plural(n)),
        MaxHp(n) => format!("{n} more maximum health, for the rest of the run"),
        Nova(n) => format!("{n} damage to every monster in the room at once"),
        Ward(n) => format!("nothing can hurt you for {n} second{}", plural(n)),
        Damage(n) => format!("your shots and swings hit {n}% harder"),
        Rate(n) => format!("you shoot and swing {n}% faster"),
        Speed(n) => format!("you walk {n}% faster"),
        Pierce(n) => format!("your shots pass through {n} more monster{} instead of stopping", plural(n)),
        Shots(1) => "an extra shot flies in a fan with each one".into(),
        Shots(n) => format!("{n} extra shots fly in a fan with each one"),
        Armor(n) if n >= MAX_ARMOR => format!(
            "counts as {MAX_ARMOR} pieces of mail, the most there is: every hit you take is {}% lighter",
            hero::ARMOR_TURNS[MAX_ARMOR as usize]
        ),
        Armor(n) => format!(
            "counts as {n} piece{} of mail: every hit you take is {}% lighter ({}% with {MAX_ARMOR} pieces, the most)",
            plural(n),
            hero::ARMOR_TURNS[n as usize],
            hero::ARMOR_TURNS[MAX_ARMOR as usize]
        ),
        Vamp(n) => format!("mends you {n} health as monsters fall, up to 2 a second"),
        Volley(n) => format!("every {n}th shot flies three wide"),
        Bounce(n) => format!("your shots bounce off walls {}, so a miss can still land", times(n)),
        Homing(_) => "your shots curve toward the nearest monster".into(),
        Chain(n) => format!("a hit sparks on to {n} more monster{} nearby, for half", plural(n)),
        Mend(n) => format!("your hits mend the most hurt friend by {n}, up to 2 a second"),
        Orbit(1) => "a morningstar spins round you, striking what comes close and parrying shots".into(),
        Orbit(n) => format!("{n} morningstars spin round you, striking what comes close and parrying shots"),
        Burst(n) => format!("shots burst where they hit, {n}% of their damage to the monsters beside"),
        Fork(n) => format!("a shot that stops on a monster splits in two and flies on past it ({})", times(n)),
        Fart(_) => "your hits leave a cloud of gas where they strike that poisons the monsters breathing it, one every few seconds".into(),
        Size(n) => format!("your shots are {n} size{} bigger and hit wider", plural(n)),
        Knock(n) => format!("your hits shove monsters {n} step{} further back", plural(n)),
        Burn(_) => "your hits set monsters burning".into(),
        Chill(_) => "your hits slow monsters to a crawl".into(),
        Poison(_) => "your hits poison monsters".into(),
        Boomerang(_) => "your shots fly out and come back to you, striking again on the way".into(),
        Velocity(n) => format!("your shots fly {n}% faster, so they land before a monster steps aside"),
        Bone(n) | Wax(n) | Ore(n) | Gem(n) | Ember(n) | Scale(n) => {
            let (spoil, _) = effect.spoil().unwrap_or((Spoil::Gold, n));
            format!("{n} {} for your purse, to carry home", spoil.word())
        }
        Blink(n) => format!("you blink {n} steps along your aim, out of trouble"),
        Immune(n) => format!("for {n} seconds no hex, chill, web or hook takes hold of you"),
        Censer(n) => format!("mends every knight near you by {n}"),
        Brownie(_) => "a hearth brownie answers and catches a shot meant for you".into(),
        Moth(n) => format!("a rime moth answers and freezes a monster for {}", seconds(n)),
        Wisp(_) => "a salt wisp answers and shoves a monster back".into(),
        Mite(_) => "a glass mite answers and turns a monster's shot back on it".into(),
        AshSprite(_) => "an ash sprite answers and pulls a monster in to you".into(),
        Mote(_) => "a lantern mote answers and snuffs out a monster's shot".into(),
        Newt(_) => "a reed newt answers and pins a monster for a beat".into(),
        Linnet(_) => "a linnet answers and mends the most hurt knight near".into(),
        Leech(_) => "a leech answers, sips the nearest monster and mends you with it".into(),
        Summon(1, imps::Behaviour::Swarm) => "a little creature answers, hunts the nearest monster and bursts on it".into(),
        Summon(n, imps::Behaviour::Swarm) => format!("{n} little creatures answer, hunt the nearest monsters and burst on them"),
        Summon(1, imps::Behaviour::Guard) => "a guard circles you and catches one shot".into(),
        Summon(n, imps::Behaviour::Guard) => format!("{n} guards circle you, each catching one shot"),
        Summon(1, imps::Behaviour::Turret) => "a turret stands where it is and looses bolts at monsters".into(),
        Summon(n, imps::Behaviour::Turret) => format!("{n} turrets stand where they are and loose bolts at monsters"),
        Feat(_) => "a champion's own feat, cast by its name".into(),
        Ghoul(_) => "a ghoul claws up beside you and fights".into(),
        Warden(_) => "a barrow warden takes the shots meant for you and roars monsters onto himself".into(),
        Totem(_) => "a bone totem is planted where you aim and spits grave-fire".into(),
        Rip(n) => format!("every monster near your aim takes {n}, and what is torn mends you"),
    }
}

pub fn effects_do(card: &Card) -> String {
    let parts: Vec<String> = card.effects.iter().map(|e| effect_does(*e)).collect();
    sentence(&parts.join("; "))
}

fn labels(card: &Card) -> String {
    card.effects.iter().map(|e| e.label()).collect::<Vec<_>>().join(", ")
}

pub fn guard_does(guard: cards::Guard) -> String {
    match guard {
        cards::Guard::Roll => "Space rolls you a short way, and nothing can touch you while you tumble: roll through shots and out of a crowd.".into(),
        cards::Guard::Shield => "Hold Space to raise it: shots from the front glance off. You walk slowly and cannot shoot while it is up.".into(),
        cards::Guard::Wall(w) => format!(
            "Hold Space: a wall {} wide rises across your aim, stopping the monsters' shots while your friends' pass through it {}% harder. It drains {} mana a second.",
            w.width, w.empower, w.drain
        ),
        cards::Guard::Spin => "Space spins you on the spot, cutting every monster round you and every shot in reach; a breath's wait before the next.".into(),
    }
}

pub fn spoil_does(spoil: Spoil) -> String {
    let mut wants: Vec<String> = Vec::new();
    for ladder in home::LADDERS {
        if let Some(rung) = ladder.rungs.iter().find(|r| r.price.iter().any(|&(s, _)| s == spoil)) {
            wants.push(format!("{} ({})", ladder.name, rung.says));
        }
    }
    for plan in &raisings::PLANS {
        if plan.wants.iter().any(|&(s, _)| s == spoil) {
            let the = if plan.name.starts_with("The ") { "" } else { "the " };
            wants.push(format!("{the}{} ({})", plan.name, plan.says.to_lowercase()));
        }
    }
    for room in holdings::ROOMS.iter().filter(|r| r.relic == Some(spoil)) {
        wants.push(format!("the {} at a holding ({})", room.name, room.says.to_lowercase()));
    }
    let burns: Vec<String> = goods::RECIPES
        .iter()
        .filter(|r| r.fuel.iter().any(|&(s, _)| s == spoil))
        .map(|r| format!("the {}", r.forge.replace('-', " ")))
        .collect();
    let relic = relics::table(Pack::Archive).contains(&spoil)
        || relics::table(Pack::Fungal).contains(&spoil)
        || relics::table(Pack::Unknown).contains(&spoil);
    let mut out = if spoil == Spoil::Gold {
        "Your purse: the bazaar's curios are bought with it, and what you carry home alive goes to the realm's treasury.".to_string()
    } else if relic {
        "A relic of the deep, found and never bought: carry it home alive and it goes to the realm's treasury.".to_string()
    } else {
        format!("Spoils: carry it home alive and it goes to the realm's treasury, worth {} gold.", spoil.worth())
    };
    if !wants.is_empty() {
        let most = 3;
        let more = wants.len().saturating_sub(most);
        wants.truncate(most);
        let tail = if more > 0 { format!(" and {more} more") } else { String::new() };
        out.push_str(&format!(" Wanted for {}{tail}.", wants.join(", ")));
    }
    if !burns.is_empty() {
        out.push_str(&format!(" Fuel for {}.", burns.join(" and ")));
    }
    if wants.is_empty() && burns.is_empty() && spoil != Spoil::Gold {
        out.push_str(" Nothing in the realm asks for it by name yet.");
    }
    out
}

fn bonus_word(b: &cards::Bonus, word: &str) -> Option<u32> {
    Some(match word {
        "damage" => b.damage,
        "rate" => b.rate,
        "speed" => b.speed,
        "pierce" => b.pierce,
        "shots" => b.shots,
        "armor" => b.armor,
        "vamp" => b.vamp,
        "volley" => b.volley,
        "bounce" => b.bounce,
        "homing" => b.homing,
        "chain" => b.chain,
        "mend" => b.mend,
        "orbit" => b.orbit,
        "burst" => b.burst,
        "fork" => b.fork,
        "fart" => b.fart,
        "size" => b.size,
        "knock" => b.knock,
        "burn" => b.burn,
        "chill" => b.chill,
        "poison" => b.poison,
        "boomerang" => b.boomerang,
        "velocity" => b.velocity,
        _ => return None,
    })
}

fn idle_words(hero: &Hero, book: &cards::Book, card: &Card) -> (Vec<&'static str>, bool) {
    if !hero.dead_wishes.is_empty() && minions::summoner(hero) {
        return (Vec::new(), false);
    }
    let words: Vec<&'static str> = card.effects.iter().map(|e| e.parts().0).filter(|w| bonus_word(&hero.bonus, w).is_some()).collect();
    if words.is_empty() {
        return (Vec::new(), false);
    }
    let mut dropped = false;
    let rest: Vec<&Card> = hero
        .deck
        .iter()
        .filter(|id| {
            if !dropped && **id == card.id {
                dropped = true;
                return false;
            }
            true
        })
        .filter_map(|id| book.get(id))
        .chain(curios::held(&hero.pockets))
        .collect();
    let without = cards::Bonus::within(rest, Some(hero.wish_floor));
    let mut idle: Vec<&'static str> = words.iter().copied().filter(|w| bonus_word(&without, w) == bonus_word(&hero.bonus, w)).collect();
    idle.dedup();
    let all = idle.len() == words.len() && card.effects.iter().all(|e| bonus_word(&hero.bonus, e.parts().0).is_some());
    (idle, all)
}

impl Run {
    pub fn carried_by(&self, knight: u32) -> Vec<Carried> {
        let Some(hero) = self.players.get(&knight) else {
            return Vec::new();
        };
        let book = &self.book;
        let mut out = Vec::new();
        let mut put = |name: String, how: &str, numbers: String, does: String| {
            out.push(Carried { name, how: how.to_string(), numbers, does });
        };
        match hero.arm.as_deref() {
            Some(id) if book.get(id).is_some() => {
                let card = book.get(id).expect("checked");
                let name = if hero.temper > 0 { format!("{} +{}", card.name, hero.temper) } else { card.name.clone() };
                let temper = if hero.temper < feel::TEMPER_MAX {
                    " Walk over another of the same to temper it, up to three times."
                } else {
                    ""
                };
                let text = sentence(&card.text.replace("Take it with E.", ""));
                put(name, "weapon · F", card.rules(), format!("{text} F attacks where you aim.{temper}").trim().to_string());
            }
            Some(id) if kingdom_gear::item(id).is_some() => {
                let gear = kingdom_gear::item(id).expect("checked");
                put(gear.name.into(), "weapon · F", gear.role.into(), format!("{} Made in the kingdom's {}: yours to keep.", sentence(gear.controls), gear.station));
            }
            _ => put(hero.weapon.name().into(), "weapon · F", String::new(), "F attacks where you aim. Walk over a weapon and press E to take it up.".into()),
        }
        match hero.guard_card.as_deref() {
            Some(id) if book.get(id).is_some() => {
                let card = book.get(id).expect("checked");
                put(card.name.clone(), "guard · Space", String::new(), guard_does(hero.guard));
            }
            Some(id) if kingdom_gear::item(id).is_some() => {
                let gear = kingdom_gear::item(id).expect("checked");
                put(gear.name.into(), "guard · Space", gear.role.into(), format!("{} Made in the kingdom's {}: yours to keep.", sentence(gear.controls), gear.station));
            }
            _ => put(
                match hero.guard {
                    cards::Guard::Roll => "Dodge Roll".into(),
                    cards::Guard::Shield => "Shield".into(),
                    cards::Guard::Wall(_) => "Wall".into(),
                    cards::Guard::Spin => "Spin".into(),
                },
                "guard · Space",
                String::new(),
                guard_does(hero.guard),
            ),
        }
        if !hero.peasant() {
            for (id, owned, bare, what) in [
                ("iron-helm", hero.owned.helmet, gear::BARE_HEAD, "helm"),
                ("body-armour", hero.owned.body, gear::BARE_BODY, "body armour"),
            ] {
                let name = book.get(id).map_or_else(|| sentence(what).trim_end_matches('.').to_string(), |c| c.name.clone());
                if owned {
                    put(name, "worn", String::new(), format!("Without it every hit you take lands {bare}% harder: keep it on."));
                } else {
                    put(name, "missing", String::new(), format!("You have no {what}: every hit lands {bare}% harder until you find one (the first floors drop them, and the town mends them)."));
                }
            }
        }
        for (slot, spell) in hero.spells.iter().enumerate() {
            let Some(card) = spell.as_deref().and_then(|id| book.get(id)) else { continue };
            let does = if card.text.trim().is_empty() { effects_do(card) } else { sentence(&card.text) };
            let wait = if card.cooldown > 0 { format!(" Ready again {}s after a cast.", card.cooldown) } else { String::new() };
            put(hero.spell_name(card), &format!("spell · {}", slot + 1), labels(card), format!("{does}{wait}"));
        }
        for (i, id) in hero.hand.iter().enumerate() {
            let Some(card) = book.get(id) else { continue };
            let how = if i == 0 { "in hand · Z" } else { "in hand" };
            let when = if i == 0 { " One use: Z now." } else { " One use: Z once it is first in your hand (P brings the next up)." };
            put(card.name.clone(), how, labels(card), format!("{}{when}", effects_do(card)));
        }
        let mut held: Vec<(&str, u32)> = Vec::new();
        for id in &hero.deck {
            match held.iter_mut().find(|(h, _)| *h == id.as_str()) {
                Some((_, n)) => *n += 1,
                None => held.push((id.as_str(), 1)),
            }
        }
        for (id, n) in held {
            let Some(card) = book.get(id) else { continue };
            let name = if n > 1 { format!("{} x{n}", card.name) } else { card.name.clone() };
            let how = if id.starts_with("wish-") { "wish" } else { "held" };
            let mut does = format!("{} Always at work while you carry it.", effects_do(card));
            if n > 1 {
                let worth: Vec<String> = cards::COPIES.iter().skip(1).map(|w| format!("{}%", (w * 100.0).round() as u32)).collect();
                does.push_str(&format!(" More copies count for less ({} of one, then none).", worth.join(", then ")));
            }
            match idle_words(hero, book, card) {
                (idle, true) if !idle.is_empty() => {
                    does.push_str(" Right now it adds nothing: you already have the most your cards can give of it.");
                }
                (idle, _) if !idle.is_empty() => {
                    let verb = if idle.len() == 1 { "adds" } else { "add" };
                    does.push_str(&format!(" Right now its {} {verb} nothing: you already have the most your cards can give.", idle.join(" and ")));
                }
                _ => {}
            }
            put(name, how, labels(card), does);
        }
        if hero.bombs > 0 {
            put("Bombs".into(), "X", format!("x{}", hero.bombs), "X throws one where you aim; it bursts after a moment, hurting every monster near it.".into());
        }
        if let Some(r) = hero.rune {
            put(r.kind.name().into(), "rune", format!("{}s left", r.left / HZ), r.kind.does().into());
        }
        if hero.talisman {
            let card = pit::talisman_card();
            put(card.name.clone(), "relic", String::new(), format!("{} Kept until you need it.", sentence(&card.text)));
        }
        for id in &hero.pockets.items {
            let Some(curio) = curios::get(id) else { continue };
            put(curio.name.into(), "curio", String::new(), format!("{} The catch: {}", unshout(curio.boon), unshout(curio.bane)));
        }
        if let Some(stone) = hero.block.as_deref() {
            let mut does = Run::block_words(stone);
            if let Some(coin) = self.kingdom.woods.gems.get(&knight) {
                does.push_str(&format!(" A gem is in it: {coin} gold when it is set down at the stockyard or cut."));
            }
            put(format!("Block of {}", geology::rock_name(stone).to_lowercase()), "shoulders", String::new(), does);
        }
        if let Some(wood) = hero.log {
            put(
                format!("Log of {}", wood.name().to_lowercase()),
                "shoulders",
                String::new(),
                format!("Heavy: you walk slower. Carry it to the chopping block, where it chunks into {} timber for the camp.", timber::TIMBER_PER_LOG),
            );
        }
        if let Some(friend) = hero.carrying_skull.and_then(|id| self.players.get(&id)) {
            put(
                format!("{}'s skull", friend.name),
                "E",
                String::new(),
                format!("E beside a weak monster (a tenth of its health or less) raises {} in its body, to fight on until the next Sanctuary.", friend.name),
            );
        }
        for spoil in Spoil::ALL {
            let n = hero.carried.get(spoil);
            if n == 0 {
                continue;
            }
            let how = if spoil == Spoil::Gold { "purse" } else if spoil_does(spoil).starts_with("A relic") { "relic" } else { "spoils" };
            put(sentence(spoil.word()).trim_end_matches('.').to_string(), how, format!("x{n}"), spoil_does(spoil));
        }
        out
    }
}

#[cfg(test)]
#[path = "../../tests/rules/carrying__tests.rs"]
mod tests;
