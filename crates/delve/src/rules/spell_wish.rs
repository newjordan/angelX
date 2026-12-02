//! The spell wish (the players, 2026-11-20: "have a super wish, 3 regular
//! wishes, and a 'spell wish' that occurs only on the second floor. the
//! spell wish should be a massive blast of some kind or a huge effect with
//! a long cooldown, not something that effects your gun").
//!
//! Every knight standing on the second floor of a delve holds one spell
//! wish (`Hero::spell_wish`), given as the party arrives and gone with the
//! floor. Its scroll opens before any other wish of theirs (a shooting
//! star's aside): whatever the words, the wish lands as one **great
//! spell** in a spell slot, cast on its own key, never a gift to the
//! knight's shots. The great spell is made here, by rule, from the wish the
//! words name (a known wish, or the entry the host's runners write for new
//! words): the area it casts (its shape and element, read from the entry's
//! own cast or its words), at the biggest size the card checker allows, a
//! blast striking every foe in the room, and a long recharge
//! ([`GREAT_NOVA`], [`GREAT_COOLDOWN`]). Nothing the entry says can make it
//! a held card, a weapon or a small spell: the card is checked as any wish
//! tier is, and a card that is not that is refused, the wish kept.

use super::cards::{Area, Effect, Element, Form, Shape};
use super::genie::{Asked, Choice, Offer, Take};
use super::phrasebook::Wish;
use super::*;

pub const SPELL_FLOOR: u32 = 2;
pub const GREAT_COOLDOWN: u32 = 60;
pub const GREAT_NOVA: u32 = 60;
pub const GREAT_HEAL: u32 = 40;
pub const LEAST_COOLDOWN: u32 = 45;
pub const LEAST_NOVA: u32 = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cast {
    Meteor,
    Area(Form, Element),
}

impl Cast {
    fn line(self) -> String {
        match self {
            Cast::Meteor => "cast meteor".into(),
            Cast::Area(form, element) => format!("cast {}", Area { form, element, size: Area::SIZES.1 }.words()),
        }
    }

    fn says(self) -> String {
        match self {
            Cast::Meteor => "a falling star bursts where you aim".into(),
            Cast::Area(form, element) => format!("a huge {} {}", element.word(), form.word()),
        }
    }
}

const ELEMENT_WORDS: &[(&str, Element)] = &[
    ("fire", Element::Fire), ("flame", Element::Fire), ("lava", Element::Fire), ("magma", Element::Fire),
    ("burn", Element::Fire), ("inferno", Element::Fire), ("blaze", Element::Fire), ("sun", Element::Fire),
    ("dragon", Element::Fire), ("hell", Element::Fire),
    ("frost", Element::Frost), ("ice", Element::Frost), ("cold", Element::Frost), ("freez", Element::Frost),
    ("snow", Element::Frost), ("blizzard", Element::Frost), ("glacier", Element::Frost), ("winter", Element::Frost),
    ("icy", Element::Frost),
    ("storm", Element::Storm), ("lightning", Element::Storm), ("thunder", Element::Storm), ("electric", Element::Storm),
    ("shock", Element::Storm), ("spark", Element::Storm), ("tempest", Element::Storm), ("zap", Element::Storm),
    ("poison", Element::Poison), ("venom", Element::Poison), ("toxic", Element::Poison), ("acid", Element::Poison),
    ("plague", Element::Poison), ("gas", Element::Poison), ("miasma", Element::Poison), ("fart", Element::Poison),
    ("holy", Element::Holy), ("light", Element::Holy), ("sacred", Element::Holy), ("divine", Element::Holy),
    ("heaven", Element::Holy), ("angel", Element::Holy), ("heal", Element::Holy), ("mend", Element::Holy),
    ("arcane", Element::Arcane), ("void", Element::Arcane), ("gravity", Element::Arcane), ("vortex", Element::Arcane),
    ("earth", Element::Earth), ("stone", Element::Earth), ("quake", Element::Earth), ("rock", Element::Earth),
    ("boulder", Element::Earth), ("mountain", Element::Earth),
];

const FORM_WORDS: &[(&str, Option<Form>)] = &[
    ("meteor", None), ("comet", None), ("falling star", None), ("asteroid", None),
    ("wave", Some(Form::Wave)), ("tide", Some(Form::Wave)), ("tsunami", Some(Form::Wave)), ("flood", Some(Form::Wave)),
    ("burst", Some(Form::Burst)), ("explo", Some(Form::Burst)), ("blast", Some(Form::Burst)), ("boom", Some(Form::Burst)),
    ("erupt", Some(Form::Burst)), ("volcano", Some(Form::Burst)), ("bomb", Some(Form::Burst)), ("black hole", Some(Form::Burst)),
    ("cone", Some(Form::Cone)), ("breath", Some(Form::Cone)), ("flamethrower", Some(Form::Cone)),
    ("line", Some(Form::Line)), ("fissure", Some(Form::Line)), ("earthquake", Some(Form::Line)), ("crack", Some(Form::Line)),
    ("field", Some(Form::Field)), ("cloud", Some(Form::Field)), ("rain", Some(Form::Field)), ("blizzard", Some(Form::Field)),
    ("storm", Some(Form::Field)),
    ("pillar", Some(Form::Pillar)), ("column", Some(Form::Pillar)), ("beam", Some(Form::Pillar)), ("ray", Some(Form::Pillar)),
    ("smite", Some(Form::Pillar)), ("judg", Some(Form::Pillar)),
    ("nova", Some(Form::Nova)), ("ring", Some(Form::Nova)), ("shockwave", Some(Form::Nova)), ("all around", Some(Form::Nova)),
];

fn said_at(words: &[String], key: &str) -> Option<usize> {
    let keys: Vec<&str> = key.split(' ').collect();
    if let [one] = keys.as_slice() {
        return words.iter().position(|w| w.starts_with(one));
    }
    words.windows(keys.len()).position(|run| run.iter().zip(&keys).all(|(w, k)| w == k))
}

fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn first_in<T: Copy>(text: &str, table: &[(&str, T)]) -> Option<T> {
    let words = words_of(text);
    table
        .iter()
        .filter_map(|(key, v)| said_at(&words, key).map(|at| (at, *v)))
        .min_by_key(|(at, _)| *at)
        .map(|(_, v)| v)
}

fn element_in(words: &str) -> Option<Element> {
    first_in(words, ELEMENT_WORDS)
}

fn form_in(words: &str) -> Option<Option<Form>> {
    first_in(words, FORM_WORDS)
}

fn element_of(card: &Card) -> Option<Element> {
    card.effects.iter().find_map(|e| match *e {
        Effect::Area(area) => Some(area.element),
        Effect::Cast(Shape::Meteor) => Some(Element::Fire),
        Effect::Burn(_) => Some(Element::Fire),
        Effect::Chill(_) => Some(Element::Frost),
        Effect::Chain(_) => Some(Element::Storm),
        Effect::Poison(_) | Effect::Fart(_) => Some(Element::Poison),
        Effect::Heal(_) | Effect::Mend(_) | Effect::Vamp(_) | Effect::Ward(_) => Some(Element::Holy),
        Effect::Knock(_) | Effect::Armor(_) => Some(Element::Earth),
        _ => None,
    })
}

pub fn cast_of(source: &Wish, said: &str) -> Cast {
    let cards: Vec<Card> = (0..source.tiers.len()).rev().filter_map(|t| source.card(t).ok()).collect();
    let words = format!("{said} {}", source.name);
    let area = cards.iter().flat_map(|c| &c.effects).find_map(|e| match *e {
        Effect::Area(area) => Some(area),
        _ => None,
    });
    if let Some(area) = area {
        return Cast::Area(area.form, area.element);
    }
    let shape = cards.iter().flat_map(|c| &c.effects).find_map(|e| match *e {
        Effect::Cast(shape) => Some(shape),
        _ => None,
    });
    let element = element_in(&words).or_else(|| cards.iter().find_map(element_of));
    match (shape, form_in(&words)) {
        (Some(Shape::Meteor), _) | (None, Some(None)) => Cast::Meteor,
        (Some(Shape::Ring), _) => Cast::Area(Form::Nova, element.unwrap_or(Element::Storm)),
        (Some(Shape::Bolt), _) => Cast::Area(Form::Pillar, element.unwrap_or(Element::Fire)),
        (None, Some(Some(form))) => Cast::Area(form, element.unwrap_or(Element::Arcane)),
        (None, None) => Cast::Area(Form::Nova, element.unwrap_or(Element::Arcane)),
    }
}

pub fn great_id(source: &str) -> String {
    let head: String = source.chars().take(phrasebook::MAX_ID - "-great".len()).collect();
    format!("{}-great", head.trim_end_matches('-'))
}

pub fn is_great_id(id: &str) -> bool {
    id.ends_with("-great")
}

pub fn is_great(card: &Card) -> bool {
    let big = card.effects.iter().any(|e| match *e {
        Effect::Cast(Shape::Meteor) => true,
        Effect::Area(area) => area.size >= Area::SIZES.1,
        _ => false,
    });
    let blast = card.effects.iter().any(|e| matches!(*e, Effect::Nova(n) if n >= LEAST_NOVA));
    card.kind == cards::Kind::Spell && big && blast && card.cooldown >= LEAST_COOLDOWN && card.arm.is_none() && card.guard.is_none()
}

pub fn great(source: &Wish, said: &str) -> Result<(Wish, Card), String> {
    let cast = cast_of(source, said);
    let mut lines = vec![cast.line(), format!("nova {GREAT_NOVA}")];
    if matches!(cast, Cast::Area(_, Element::Holy)) {
        lines.push(format!("heal {GREAT_HEAL}"));
    }
    lines.push(format!("cooldown {GREAT_COOLDOWN}"));
    let name = if source.name.to_lowercase().starts_with("great ") {
        source.name.clone()
    } else {
        format!("Great {}", source.name)
    };
    let says = format!("{}, and a blast on every foe for {GREAT_NOVA}. Every {GREAT_COOLDOWN}s.", capital(&cast.says()));
    let art = if source.art.is_empty() {
        phrasebook::art_for(&source.id).unwrap_or_default()
    } else {
        format!("art\n{}", source.art.join("\n"))
    };
    let id = great_id(&source.id);
    let wish = Wish {
        id: id.clone(),
        name: name.clone(),
        kind: "spell".into(),
        says: Vec::new(),
        tiers: vec![(lines.clone(), says.clone())],
        art: Vec::new(),
        looks: Vec::new(),
        learned: false,
        derived: 0,
    };
    let text = format!(
        "name {name}\nkind spell\nrarity relic\ntext {says}\ndrop 0\nchest 0\nby the genie\n{}\n\n{art}",
        lines.join("\n")
    );
    let card = cards::check(&wish.card_id(0), &text)
        .map(|checked| checked.card)
        .map_err(|rejected| rejected.errors.join("; "))?;
    if !is_great(&card) {
        return Err(format!("{name} is not a great spell"));
    }
    Ok((wish, card))
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

impl Run {
    pub fn spell_floor_here(&self) -> bool {
        self.dungeon.depth == SPELL_FLOOR && self.deep.is_none()
    }

    pub fn spell_wish_held(&self, id: u32) -> bool {
        self.players.get(&id).is_some_and(|h| h.spell_wish)
    }

    pub(super) fn spell_wish_new_floor(&mut self) {
        let here = self.spell_floor_here();
        let fading: Vec<u32> = self
            .players
            .iter()
            .filter(|(_, h)| h.spell_wish && !here)
            .map(|(&id, _)| id)
            .collect();
        for id in fading {
            if let Some(hero) = self.players.get_mut(&id) {
                hero.spell_wish = false;
                if hero.offer.as_ref().is_some_and(|o| o.spell) {
                    hero.offer = None;
                }
            }
            self.tell(id, "The spell wish was floor 2's: it fades with the floor.");
        }
        if !here {
            return;
        }
        let given: Vec<u32> = self.players.iter().filter(|(_, h)| !h.absent).map(|(&id, _)| id).collect();
        for &id in &given {
            if let Some(hero) = self.players.get_mut(&id) {
                hero.spell_wish = true;
            }
            self.tell(id, "A spell wish! On this floor only: T, and name a great spell.");
        }
        if given.is_empty() {
            return;
        }
        match self.window.as_mut().filter(|w| w.opened == self.tick) {
            Some(window) => window.spell = true,
            None => {
                self.window = Some(overclass::Window { opened: self.tick, spell: true, ..Default::default() });
                self.cues.push("window".into());
            }
        }
        self.cues.push("spell_wish".into());
    }

    pub(super) fn spend_spell_wish(&mut self, id: u32) -> bool {
        let Some(hero) = self.players.get_mut(&id).filter(|h| h.spell_wish) else {
            return false;
        };
        hero.spell_wish = false;
        if let Some(window) = self.window.as_mut() {
            window.wished.push(id);
        }
        true
    }

    pub fn refund_spell_wish(&mut self, id: u32, why: &str) {
        let here = self.spell_floor_here();
        if let Some(hero) = self.players.get_mut(&id) {
            if here {
                hero.spell_wish = true;
            } else {
                hero.wishes = hero.wishes.saturating_add(1).min(overclass::MOST_WISHES);
            }
        }
        self.tell(id, overclass::wish_returned(why));
    }

    pub fn grant_spell_wish(&mut self, id: u32, source: &Wish, said: &str, fills: bool) -> Result<String, String> {
        if !self.spell_wish_held(id) {
            return Err("The spell wish has faded with its floor. Your own wishes are kept.".into());
        }
        self.grant_great(id, source, said, fills, true).inspect_err(|why| self.tell(id, overclass::wish_kept(why)))
    }

    pub(super) fn grant_great(&mut self, id: u32, source: &Wish, said: &str, fills: bool, spend: bool) -> Result<String, String> {
        let (wish, card) = great(source, said)?;
        let name = self.grant_made(id, &wish, Some(card))?;
        if spend {
            self.spend_spell_wish(id);
        }
        self.sealed(id, &wish, true, fills);
        let slot = self
            .players
            .get(&id)
            .and_then(|h| h.spells.iter().position(|s| s.as_deref() == Some(wish.card_id(0).as_str())));
        let key = slot.map_or_else(String::new, |s| format!(" on key {}", s + 1));
        self.tell(id, format!("{name}{key}: a great spell, every {GREAT_COOLDOWN}s."));
        self.sounds.push("wish_grant");
        self.shake = self.shake.max(6);
        if let Some(hero) = self.players.get(&id)
            && self.blasts.len() < 16
        {
            self.blasts.push((hero.x, hero.y, BLAST_TICKS));
        }
        Ok(name)
    }

    pub(super) fn choose_spell_wish(&mut self, id: u32, offer: &Offer, choice: &Choice, known: Option<&Wish>) -> Result<String, String> {
        let fills = choice.take != Take::Deal;
        let name = match known {
            Some(source) => self.grant_spell_wish(id, source, &offer.said, fills)?,
            None => {
                if !self.spend_spell_wish(id) {
                    return Err("The spell wish has faded with its floor. Your own wishes are kept.".into());
                }
                self.asked.push(Asked {
                    cosmetic: false,
                    cosmetic_name: String::new(),
                    knight: id,
                    words: offer.said.clone(),
                    steps: 1,
                    great: false,
                    fills,
                    fairy: false,
                    star: false,
                    spell: true,
                    making: None,
                    target: offer.target.unwrap_or_default(),
                });
                format!("the scroll is learning '{}' as a great spell", offer.said)
            }
        };
        if self.genie_gold(id, choice) > 0 {
            self.sounds.push("gold");
        }
        Ok(name)
    }
}

#[cfg(test)]
#[path = "../../tests/rules/spell_wish__tests.rs"]
mod tests;
