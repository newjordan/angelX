//! The living land's **sectors**: the character of the open country, every
//! direction a knight walks out of the Keep.
//!
//! The blank-slate realm is one open meadow edge to edge (`plan::tabula`),
//! and that stays: nothing here closes a tile, slows a step or stands
//! anything up. What the sectors add is *ground* — the tone of the grass,
//! the flowers that come up in it and when — so the north walk is through
//! gorse and heather on a high wind, the south through cowslips and
//! buttercups, the east along reeds and rushes, the west under bracken and
//! foxgloves, and the Keep's own ground stays close-mown and quiet.
//!
//! Pure: a sector is a function of the world tile, so the same realm wears
//! the same country always. The Keep's green is a ring round the Keep; the
//! eight countryside sectors are wedges from that ring to the map's edge,
//! their borders bent by slow noise so no seam runs straight. The flowers
//! are drawn in their summer inks and the land's own year turns them with
//! the grass (`render::overworld::ambient`): to seed and hip in autumn,
//! under the snow in winter.

use crate::ink::{hash, vnoise};

use super::plan::tabula;
use super::weather::Season;

/// The Keep's centre, in tiles: the sectors are measured from here.
const HEART: (f32, f32) = (133.0, 81.0);

/// The Keep's own ground reaches this far from its heart. The Keep is 28
/// tiles square, so its corners stand just under 20 out: the lawn takes
/// them, and stops short of every camp (the nearest camp's ground comes
/// within about 23 of the heart, and the lawn's rim wanders 2 either way).
const LAWN: f32 = 20.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Sector {
    /// The Keep's ground: close-mown, a few daisies, never showy.
    Lawn,
    /// East: reeds and rushes by the water, yellow flags.
    Reeds,
    /// South-east: thyme and marjoram on a dry down, bees everywhere.
    Thyme,
    /// South: the hay meadow, cowslips, buttercups, poppies at its edges.
    Hay,
    /// South-west: bluebells and wood anemone under the bracken.
    Bluebell,
    /// West: foxgloves and rose-bay willowherb along the old banks.
    Foxglove,
    /// North-west: fern and sorrel in the cool hollows.
    Fern,
    /// North: gorse on a high wind, heather between the rocks.
    Gorse,
    /// North-east: may blossom and cow parsley, the orchard country.
    Blossom,
}

/// The eight countryside sectors round the compass, clockwise from east as
/// the map is drawn (north at its top): the wedges are numbered in this order.
const ROUND: [Sector; 8] = [
    Sector::Reeds,
    Sector::Blossom,
    Sector::Gorse,
    Sector::Fern,
    Sector::Foxglove,
    Sector::Bluebell,
    Sector::Hay,
    Sector::Thyme,
];

impl Sector {
    pub const ALL: [Sector; 9] = [
        Sector::Lawn,
        Sector::Gorse,
        Sector::Blossom,
        Sector::Reeds,
        Sector::Thyme,
        Sector::Hay,
        Sector::Bluebell,
        Sector::Foxglove,
        Sector::Fern,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Sector::Lawn => "the Keep's ground",
            Sector::Gorse => "the Gorse Heights",
            Sector::Blossom => "the Blossom Orchards",
            Sector::Reeds => "the Reedwashes",
            Sector::Thyme => "the Thyme Down",
            Sector::Hay => "the Hay Meadow",
            Sector::Bluebell => "the Bluebell Coombes",
            Sector::Foxglove => "the Foxglove Banks",
            Sector::Fern => "the Fern Hollows",
        }
    }

    /// The three tones of grass this sector wears, dark to light: the
    /// meadow's `t` (0..=1) picks between them.
    pub fn grass(self) -> [char; 3] {
        match self {
            Sector::Lawn => ['l', 'm', 'y'],
            Sector::Gorse => ['N', 'L', 'A'],
            Sector::Blossom => ['E', 'm', 'Y'],
            Sector::Reeds => ['e', 'N', 'm'],
            Sector::Thyme => ['L', 'A', 'y'],
            Sector::Hay => ['E', 'm', 'M'],
            Sector::Bluebell => ['D', 'F', 'l'],
            Sector::Foxglove => ['F', 'l', 'A'],
            Sector::Fern => ['f', 'E', 'e'],
        }
    }

    /// The bright tuft and the plain one: the meadow's two-pixel tufts.
    pub fn tuft(self) -> (char, char) {
        match self {
            Sector::Lawn => ('Y', 'y'),
            Sector::Gorse => ('Y', 'A'),
            Sector::Blossom => ('Y', 'y'),
            Sector::Reeds => ('y', 'e'),
            Sector::Thyme => ('Y', 'y'),
            Sector::Hay => ('Y', 'y'),
            Sector::Bluebell => ('y', 'l'),
            Sector::Foxglove => ('Y', 'l'),
            Sector::Fern => ('y', 'F'),
        }
    }

    /// The tuft's stem, under its two blades.
    pub fn stem(self) -> char {
        match self {
            Sector::Lawn | Sector::Blossom | Sector::Thyme | Sector::Hay => 'l',
            Sector::Gorse => 'L',
            Sector::Reeds => 'N',
            Sector::Bluebell | Sector::Foxglove => 'F',
            Sector::Fern => 'D',
        }
    }

    /// How thick the tufts stand, for a tenth (0..=10) of the tuft cells:
    /// a lawn is sparse, a hay meadow is thick.
    pub fn tufts_per_tenth(self) -> u32 {
        match self {
            Sector::Lawn => 1,
            Sector::Gorse => 3,
            Sector::Blossom => 3,
            Sector::Reeds => 4,
            Sector::Thyme => 3,
            Sector::Hay => 4,
            Sector::Bluebell => 4,
            Sector::Foxglove => 3,
            Sector::Fern => 4,
        }
    }

    /// The flowers this country is known by, the commoner first: what the
    /// frame's living meadow favours here, and what a glance at the country
    /// should call to mind (the hay meadow's buttercups and red poppies at
    /// its edges, the bluebell coombe's sheets of blue).
    pub fn flowers(self) -> &'static [Flower] {
        match self {
            Sector::Lawn => &[Flower { ink: 'v', one_in: 7 }, Flower { ink: 'O', one_in: 5 }, Flower { ink: 't', one_in: 9 }],
            Sector::Gorse => &[Flower { ink: 'Y', one_in: 2 }, Flower { ink: 'y', one_in: 3 }, Flower { ink: ']', one_in: 8 }],
            Sector::Blossom => &[Flower { ink: '+', one_in: 3 }, Flower { ink: 'v', one_in: 2 }, Flower { ink: '%', one_in: 5 }, Flower { ink: 'o', one_in: 6 }],
            Sector::Reeds => &[Flower { ink: 't', one_in: 2 }, Flower { ink: 'o', one_in: 3 }, Flower { ink: 'y', one_in: 4 }],
            Sector::Thyme => &[Flower { ink: ']', one_in: 2 }, Flower { ink: '^', one_in: 3 }, Flower { ink: 'Y', one_in: 3 }, Flower { ink: 'R', one_in: 7 }],
            Sector::Hay => &[Flower { ink: 't', one_in: 2 }, Flower { ink: 'Y', one_in: 2 }, Flower { ink: 'v', one_in: 5 }, Flower { ink: 'R', one_in: 6 }],
            Sector::Bluebell => &[Flower { ink: ']', one_in: 2 }, Flower { ink: '[', one_in: 3 }, Flower { ink: 'v', one_in: 6 }],
            Sector::Foxglove => &[Flower { ink: ')', one_in: 2 }, Flower { ink: '[', one_in: 3 }, Flower { ink: '%', one_in: 6 }],
            Sector::Fern => &[Flower { ink: 'v', one_in: 6 }, Flower { ink: 'O', one_in: 8 }, Flower { ink: 'R', one_in: 9 }],
        }
    }

    /// How thick the living land's dressing stands in a season, for a
    /// hundred of its cells (the frame's own meadow, `render::overworld::
    /// ambient::dressing`): a lawn is close and sparse, a hay meadow and
    /// the orchard country are a riot in spring, the heights and the coombe
    /// are quieter, and nothing stands in winter.
    pub fn dressing_share(self, season: Season) -> u32 {
        match (self, season) {
            (Sector::Lawn, Season::Spring) => 14,
            (Sector::Lawn, Season::Summer) => 6,
            (Sector::Lawn, Season::Autumn) => 10,
            (Sector::Gorse, Season::Spring) => 34,
            (Sector::Gorse, Season::Summer) => 18,
            (Sector::Gorse, Season::Autumn) => 24,
            (Sector::Blossom, Season::Spring) => 56,
            (Sector::Blossom, Season::Summer) => 22,
            (Sector::Blossom, Season::Autumn) => 36,
            (Sector::Reeds, Season::Spring) => 30,
            (Sector::Reeds, Season::Summer) => 26,
            (Sector::Reeds, Season::Autumn) => 40,
            (Sector::Thyme, Season::Spring) => 30,
            (Sector::Thyme, Season::Summer) => 34,
            (Sector::Thyme, Season::Autumn) => 26,
            (Sector::Hay, Season::Spring) => 48,
            (Sector::Hay, Season::Summer) => 38,
            (Sector::Hay, Season::Autumn) => 30,
            (Sector::Bluebell, Season::Spring) => 52,
            (Sector::Bluebell, Season::Summer) => 18,
            (Sector::Bluebell, Season::Autumn) => 30,
            (Sector::Foxglove, Season::Spring) => 30,
            (Sector::Foxglove, Season::Summer) => 40,
            (Sector::Foxglove, Season::Autumn) => 26,
            (Sector::Fern, Season::Spring) => 22,
            (Sector::Fern, Season::Summer) => 14,
            (Sector::Fern, Season::Autumn) => 34,
            (_, Season::Winter) => 0,
        }
    }

    /// Which of the dressing's silhouettes this country favours in a
    /// season: indexes into the frame's own rows for that season (the
    /// blossom and the pink, the whites, the yellows, the blues). A country
    /// picks its own rows two times in three, and any row the rest, so the
    /// meadow keeps the realm's whole vocabulary in every sector.
    pub fn dressing_rows(self, season: Season) -> &'static [usize] {
        match (self, season) {
            (Sector::Lawn, Season::Spring) => &[1, 3],
            (Sector::Gorse, Season::Spring) => &[2, 5],
            (Sector::Blossom, Season::Spring) => &[0, 4, 1],
            (Sector::Reeds, Season::Spring) => &[2, 5],
            (Sector::Thyme, Season::Spring) => &[3, 5],
            (Sector::Hay, Season::Spring) => &[2, 4, 1],
            (Sector::Bluebell, Season::Spring) => &[3, 3, 1],
            (Sector::Foxglove, Season::Spring) => &[0, 3],
            (Sector::Fern, Season::Spring) => &[3, 1],
            (Sector::Lawn, Season::Summer) => &[3],
            (Sector::Gorse, Season::Summer) => &[1],
            (Sector::Blossom, Season::Summer) => &[2, 0],
            (Sector::Reeds, Season::Summer) => &[0, 3],
            (Sector::Thyme, Season::Summer) => &[2, 3],
            (Sector::Hay, Season::Summer) => &[3, 0],
            (Sector::Bluebell, Season::Summer) => &[2, 2],
            (Sector::Foxglove, Season::Summer) => &[0, 2],
            (Sector::Fern, Season::Summer) => &[3, 2],
            (Sector::Lawn, Season::Autumn) => &[5],
            (Sector::Gorse, Season::Autumn) => &[1, 3],
            (Sector::Blossom, Season::Autumn) => &[3, 4],
            (Sector::Reeds, Season::Autumn) => &[7, 2],
            (Sector::Thyme, Season::Autumn) => &[7, 1],
            (Sector::Hay, Season::Autumn) => &[2, 4],
            (Sector::Bluebell, Season::Autumn) => &[3, 5],
            (Sector::Foxglove, Season::Autumn) => &[0, 5],
            (Sector::Fern, Season::Autumn) => &[1, 6],
            (_, Season::Winter) => &[],
        }
    }

    /// The index of this sector in [`ROUND`], or none for the
    /// lawn: the 3D ground's own tinting is by this.
    pub fn countryside_index(self) -> Option<usize> {
        ROUND.iter().position(|&s| s == self)
    }
}

/// A flower a sector raises: the ink it is drawn in, and how many of the
/// meadow's flower cells (one a `FLOWER_CELL`) bear it, one in `one_in`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Flower {
    pub ink: char,
    pub one_in: u32,
}

/// The flower cells are one to this many pixels (square), and each holds at
/// most one flower: a few dots a tile, never a carpet.
pub const FLOWER_CELL: i32 = 13;

/// The sector a world tile lies in.
pub fn at(tx: i32, ty: i32) -> Sector {
    let (dx, dy) = (tx as f32 + 0.5 - HEART.0, ty as f32 + 0.5 - HEART.1);
    let far = vnoise(tx as f32 / 23.0, ty as f32 / 21.0, 0xb100);
    let r = (dx * dx + dy * dy).sqrt();
    if r < LAWN + (far - 0.5) * 4.0 {
        return Sector::Lawn;
    }
    let bend = vnoise(tx as f32 / 9.0, ty as f32 / 8.0, 0xb101);
    // The map's y grows downward, so north is -dy: the angle turns clockwise
    // from east, as a compass rose is read on the map.
    let mut a = (-dy).atan2(dx) + (bend - 0.5) * 0.22;
    if a < 0.0 {
        a += std::f32::consts::TAU;
    }
    ROUND[((a * 8.0 / std::f32::consts::TAU + 0.5) as usize) % 8]
}

/// Whether the realm wears the sectors: only the blank-slate plan does (the
/// full old realm has its own eleven biomes).
pub fn on() -> bool {
    tabula()
}

/// The meadow's tone at a world pixel, 0..=1, centred on 0.5 wherever it
/// lies: a slow drift across the country (a furlong wide) and a quicker
/// ripple (a few paces) over it, dithered a hair so no band is a hard edge.
/// Every sector's ground then shows all three of its grasses — hollows dark,
/// knolls light — in its own colours. (Read from the absolute hill, every
/// low country fell wholly into its dark grass and every high one into its
/// light; the hill is also clamped to a two-tone field, which made a
/// neighbourhood-relative reading pile up at the extremes.)
pub fn tone(wx: i32, wy: i32) -> f32 {
    let (x, y) = (wx as f32, wy as f32);
    let slow = vnoise(x / 100.0, y / 80.0, 951) - 0.5;
    let drift = vnoise(x / 48.0, y / 39.0, 953) - 0.5;
    let ripple = vnoise(x / 9.0, y / 7.0, 957) - 0.5;
    // Every term is shorter than a frame and none outweighs the others, so
    // every frame of every country is a fair sample of all three grasses.
    // (A swell wider than the frame at 1.25, with the drift at 1.1, dragged
    // whole frames to one end: the Fern Hollows sat with half their ground
    // in near-black and a fifth clamped hard at the bottom, the Thyme Down
    // two-fifths dark, the Reedwashes half light; a fifth of the map was
    // clamped. Measured over the map, this split leaves every country
    // 27-31% dark and 41-45% light, frame to frame.)
    let t = 0.5 + slow * 0.5 + drift * 0.8 + ripple * 1.0 + (crate::ink::bayer(wx, wy) - 0.5) * 0.08;
    t.clamp(0.0, 1.0)
}

/// The grass ink for a world pixel in a sector, dark to light by tone.
pub fn grass_at(sector: Sector, wx: i32, wy: i32) -> char {
    let t = tone(wx, wy);
    let [dark, mid, light] = sector.grass();
    // Cut at the field's own terciles (measured over the whole map), so
    // the three grasses each take a third of every country and the middle
    // one, being where the noise piles up, does not flatten a frame.
    if t < 0.34 {
        dark
    } else if t < 0.60 {
        mid
    } else {
        light
    }
}

/// The flower a country puts up, drawn from its own list by a cell's hash:
/// the commoner flowers the oftener. This is the country's whole flower
/// (`ink`) with the share it is picked in (`one_in`, of the sum). The
/// frame's living meadow (`render::overworld::ambient::dressing`) wears
/// them by country and by season; the ground beneath wears none, so there
/// is one meadow and not one hiding another.
pub fn flower_of(sector: Sector, cell: (i32, i32)) -> Option<Flower> {
    let flowers = sector.flowers();
    let pick = hash(cell.0, cell.1, 0xf10a) % flowers.iter().map(|f| f.one_in).sum::<u32>();
    let mut rest = pick;
    flowers.iter().find(|f| {
        if rest < f.one_in {
            true
        } else {
            rest -= f.one_in;
            false
        }
    }).copied()
}

/// The hill the meadow stands on, by the renderer's own measure (kept here
/// so the sector's tones and the land's light agree).
fn hill(wx: i32, wy: i32) -> f32 {
    let (x, y) = (wx as f32, wy as f32);
    let n = 0.7 * vnoise(x / 230.0, y / 170.0, 931) + 0.3 * vnoise(x / 80.0, y / 62.0, 937);
    ((n - 0.5) * 2.2 + 0.5).clamp(0.0, 1.0)
}

#[cfg(test)]
#[path = "../../tests/world/bloom__tests.rs"]
mod tests;
