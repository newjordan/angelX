//! The world's raw materials by kind: the woods its trees give and the stones
//! its rock gives. One list for the rules (what a felled tree or a quarried
//! face yields, what a log is chunked into, what a block is masoned into), the
//! art (`render::stack_art`, a stack for each) and the words a player reads.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Wood {
    Oak,
    Pine,
    Birch,
    Ash,
    Yew,
}

impl Wood {
    pub const ALL: [Wood; 5] = [Wood::Oak, Wood::Pine, Wood::Birch, Wood::Ash, Wood::Yew];

    pub fn name(self) -> &'static str {
        match self {
            Wood::Oak => "oak",
            Wood::Pine => "pine",
            Wood::Birch => "birch",
            Wood::Ash => "ash",
            Wood::Yew => "yew",
        }
    }

    pub fn word(self) -> String {
        self.name().to_uppercase()
    }

    pub fn says(self) -> &'static str {
        match self {
            Wood::Oak => "Oak: broad, slow and strong. Chunks into timber for the camp's beams, gates and props.",
            Wood::Pine => "Pine: tall and straight. Splits into scaffold poles: a carpenter stands them at the Keep so the masons can climb.",
            Wood::Birch => "Birch: pale papery bark, light and straight. Splits into scaffold poles for the Keep.",
            Wood::Ash => "Ash: springy and tough. Chunks into timber for the camp's hafts, wheels and the crane.",
            Wood::Yew => "Yew: dark, dense and old. Chunks into timber for the camp's finest work.",
        }
    }

    pub fn yields(self) -> (&'static str, u32) {
        match self {
            Wood::Pine | Wood::Birch => ("pole", 6),
            Wood::Oak | Wood::Ash | Wood::Yew => ("timber", 4),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stone {
    Limestone,
    Granite,
    Sandstone,
    Slate,
    Basalt,
}

impl Stone {
    pub const ALL: [Stone; 5] = [Stone::Limestone, Stone::Granite, Stone::Sandstone, Stone::Slate, Stone::Basalt];

    pub fn name(self) -> &'static str {
        match self {
            Stone::Limestone => "limestone",
            Stone::Granite => "granite",
            Stone::Sandstone => "sandstone",
            Stone::Slate => "slate",
            Stone::Basalt => "basalt",
        }
    }

    pub fn word(self) -> String {
        self.name().to_uppercase()
    }

    pub fn says(self) -> &'static str {
        match self {
            Stone::Limestone => "Limestone: pale and warm, easy to dress. The Keep's own ashlar.",
            Stone::Granite => "Granite: hard and speckled, it lasts. Footings, steps and the gate's jambs.",
            Stone::Sandstone => "Sandstone: warm, banded and soft to work. Walls and carving.",
            Stone::Slate => "Slate: splits in sheets. Roofs, sills and flags.",
            Stone::Basalt => "Basalt: dark and heavy, breaks in columns. Plinths and setts.",
        }
    }

    pub fn of_rock(rock: &str) -> Option<Stone> {
        match rock {
            "limestone" => Some(Stone::Limestone),
            "freestone" | "flint" => Some(Stone::Granite),
            "tufa" => Some(Stone::Sandstone),
            "slate-block" | "slate" => Some(Stone::Slate),
            "basalt" => Some(Stone::Basalt),
            _ => None,
        }
    }
}
