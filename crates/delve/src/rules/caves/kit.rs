//! The delvers' kit: what the party carries below, made at the bench by the
//! old shaft from the kingdom's goods and the vault's critical ores.
//!
//! Kit is the party's, kept on the home with the strata, so every knight
//! goes down with the best that has been made. Each line climbs a step at a
//! time: a better pick for the harder bands, a lamp for the gas and the dark,
//! a bigger pack, a ward against the heat.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kit {
    #[serde(default)]
    pub pick: u8,
    #[serde(default)]
    pub lamp: u8,
    #[serde(default)]
    pub pack: u8,
    #[serde(default)]
    pub ward: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Line {
    Pick,
    Lamp,
    Pack,
    Ward,
    Powder,
    Strike,
    Knock,
    Cage,
    Track,
    Follow(u8),
    ExportCave,
    TakeIn(u8),
    Order(u8),
}

pub const LINES: [Line; 4] = [Line::Pick, Line::Lamp, Line::Pack, Line::Ward];

pub const MADE_POWDER: u8 = 3;

pub const STRIKE: Step = Step { name: "CALL A STRIKE", does: "A MINUTE: MOST ORE WON BELOW WINS", cost: &[] };

pub const KNOCK: Step = Step { name: "FOLLOW THE KNOCKING", does: "HOLD A CHAMBER ON THE DEEPEST LAYER", cost: &[] };

pub const EXPORT: Step = Step { name: "EXPORT THIS CAVE", does: "ITS LAYERS, HEADS AND TRACK TO A FILE", cost: &[] };

pub const TRACK: Step = Step { name: "A ROLL OF TRACK", does: "TWELVE CELLS: HOLD E BELOW AND WALK TO LAY IT", cost: &[("timber", 6), ("ingot", 3)] };

pub const CAGE: Step = Step { name: "A LIFT CAGE", does: "HOLD E BELOW TO HANG IT: SPACE RIDES IT", cost: &[("timber", 8), ("rope", 4), ("ingot", 2)] };

pub const POWDER: Step = Step { name: "BLACK POWDER", does: "THREE CHARGES: X AT A FACE, HOLD FOR A LONGER FUSE", cost: &[("saltpetre", 2), ("sulphur", 1), ("charcoal", 2)] };

pub struct Step {
    pub name: &'static str,
    pub does: &'static str,
    pub cost: &'static [(&'static str, u32)],
}

const PICKS: [Step; 5] = [
    Step { name: "IRON PICK", does: "CUTS TIER 2: THE IRONFOLD AND THE KARST", cost: &[("pick", 1), ("ingot", 4), ("plank", 2)] },
    Step { name: "STEEL PICK", does: "CUTS TIER 3: THE BRINE AND THE EMBER MEASURES", cost: &[("steel", 6), ("plank", 2)] },
    Step { name: "DEEPSTEEL PICK", does: "CUTS TIER 4: THE VERDANT AND THE PRISM", cost: &[("steel", 10), ("crystal", 6)] },
    Step { name: "MITHRIL PICK", does: "CUTS TIER 5: THE DEEPEST BANDS", cost: &[("mithril", 12), ("steel", 6)] },
    Step { name: "ADAMANT PICK", does: "CUTS TIER 6: CRITICAL ROCK ANYWHERE", cost: &[("adamant", 12), ("mithril", 6), ("ember", 4)] },
];

const LAMPS: [Step; 2] = [
    Step { name: "SAFETY LAMP", does: "FIREDAMP WILL NOT CATCH FROM IT", cost: &[("ingot", 3), ("glass", 4)] },
    Step { name: "SUNSTONE LAMP", does: "SEES AS FAR IN THE DEEP DARK", cost: &[("sunstone", 6), ("glass", 4), ("crystal", 2)] },
];

const PACKS: [Step; 3] = [
    Step { name: "LEATHER SATCHEL", does: "THREE MORE IN THE PACK", cost: &[("leather", 6)] },
    Step { name: "ORE SACK", does: "THREE MORE AGAIN", cost: &[("leather", 8), ("rope", 4)] },
    Step { name: "DELVER'S PANNIER", does: "THREE MORE AGAIN", cost: &[("leather", 10), ("ingot", 4), ("plank", 6)] },
];

const WARDS: [Step; 1] =
    [Step { name: "EMBER WARD", does: "HOT ROCK DOES NOT TIRE YOU", cost: &[("hearth-wardstone", 1), ("ember", 6)] }];

pub const PACK_STEP: u8 = 3;

impl Line {
    pub fn steps(self) -> &'static [Step] {
        match self {
            Line::Pick => &PICKS,
            Line::Lamp => &LAMPS,
            Line::Pack => &PACKS,
            Line::Ward => &WARDS,
            Line::Powder => std::slice::from_ref(&POWDER),
            Line::Strike => std::slice::from_ref(&STRIKE),
            Line::Knock => std::slice::from_ref(&KNOCK),
            Line::Cage => std::slice::from_ref(&CAGE),
            Line::Track => std::slice::from_ref(&TRACK),
            Line::Order(_) | Line::Follow(_) | Line::TakeIn(_) => &[],
            Line::ExportCave => std::slice::from_ref(&EXPORT),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Line::Pick => "PICK",
            Line::Lamp => "LAMP",
            Line::Pack => "PACK",
            Line::Ward => "WARD",
            Line::Powder => "POWDER",
            Line::Strike => "STRIKE",
            Line::Knock => "KNOCKING",
            Line::Cage => "CAGE",
            Line::Track => "TRACK",
            Line::Follow(_) => "DUNGEON",
            Line::ExportCave => "EXPORT",
            Line::TakeIn(_) => "TAKE IN",
            Line::Order(_) => "ORDER",
        }
    }
}

impl Kit {
    pub fn level(&self, line: Line) -> u8 {
        match line {
            Line::Pick => self.pick,
            Line::Lamp => self.lamp,
            Line::Pack => self.pack,
            Line::Ward => self.ward,
            Line::Powder | Line::Strike | Line::Knock | Line::Cage | Line::Track | Line::Order(_) | Line::Follow(_) | Line::ExportCave | Line::TakeIn(_) => 0,
        }
    }

    fn level_mut(&mut self, line: Line) -> &mut u8 {
        match line {
            Line::Pick => &mut self.pick,
            Line::Lamp => &mut self.lamp,
            Line::Pack => &mut self.pack,
            Line::Ward => &mut self.ward,
            Line::Powder | Line::Strike | Line::Knock | Line::Cage | Line::Track | Line::Order(_) | Line::Follow(_) | Line::ExportCave | Line::TakeIn(_) => {
                unreachable!("made or called, not raised")
            }
        }
    }

    pub fn next(&self, line: Line) -> Option<&'static Step> {
        line.steps().get(usize::from(self.level(line)))
    }

    pub fn raise(&mut self, line: Line) -> bool {
        if matches!(line, Line::Powder | Line::Strike | Line::Knock | Line::Cage | Line::Track | Line::Order(_) | Line::Follow(_) | Line::ExportCave | Line::TakeIn(_)) || self.next(line).is_none() {
            return false;
        }
        *self.level_mut(line) += 1;
        true
    }

    pub fn open_lines(&self) -> Vec<Line> {
        let mut open: Vec<Line> = LINES.iter().copied().filter(|l| self.next(*l).is_some()).collect();
        open.push(Line::Powder);
        open.push(Line::Cage);
        open.push(Line::Track);
        open.push(Line::Strike);
        open.push(Line::Knock);
        open
    }

    pub fn tool_tier(&self) -> u8 {
        self.pick + 1
    }

    pub fn valid(&self) -> bool {
        LINES.iter().all(|l| usize::from(self.level(*l)) <= l.steps().len())
    }

    pub fn is_plain(&self) -> bool {
        *self == Kit::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_climbs_to_its_top_and_no_further() {
        let mut kit = Kit::default();
        for line in LINES {
            let mut n = 0;
            while kit.raise(line) {
                n += 1;
            }
            assert_eq!(n, line.steps().len());
            assert!(kit.next(line).is_none());
        }
        assert!(kit.valid());
        assert_eq!(kit.open_lines(), vec![Line::Powder, Line::Cage, Line::Track, Line::Strike, Line::Knock], "powder, the cage, the track, the strike and the knocking are always there");
        assert_eq!(kit.tool_tier(), 6, "the best pick cuts critical rock in the deepest bands");
    }

    #[test]
    fn every_cost_is_a_kingdom_resource_or_a_critical_ore() {
        let c = crate::kingdom::catalog();
        for line in LINES {
            for step in line.steps() {
                for (good, n) in step.cost {
                    assert!(*n > 0);
                    assert!(c.resources.contains_key(*good) || super::super::strata::is_critical(good), "{good}");
                }
            }
        }
    }
}
