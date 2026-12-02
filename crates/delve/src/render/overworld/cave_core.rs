//! The core sample: a cut-away of the ground under the open cave, drawn as a
//! pixel stack that goes slowly round.
//!
//! The top is the soil (turf over topsoil) and under it the top cave's own
//! layer, its halls cut out of the earth and, where they lie wide, opened to
//! the sky so the cave's plan shows on top. Where the knight is deep, a
//! break parts that from the layers round the knight's own. Every stratum
//! below is cut for this cave's site: the province's rock for the layer's
//! reach, each band a shade of its own, flecks of ore in the proportions of
//! the reach's ore column and of the critical ores from the depth each
//! starts at. A layer the party has reached is cut from the stratum as it
//! was made, its halls cut away with their lakes lying in them and its ore
//! bodies where they lie; one nobody has reached is solid ground, for a
//! picture never makes a layer (making one is slow, and a guest's seat
//! would pay for it). The shaft runs down through it with its lifts, each
//! mine head is a wall of its ore, the pumps stand on it, and the knight's
//! own layer is rimmed in gold. Shown at a landing, so the whole mine reads
//! at a glance: how deep, what the ground is made of, what has been opened,
//! where the heads are, what is wet.
//!
//! The panel keeps the size it always had: the view about it is busy, and a
//! mark at its edge (the way down) must stay clear of it.
//!
//! The ground is decoration and is cut in plain inks. Only what is the
//! knight's or the mine's own state takes the signal bank: the gold rim, a
//! cold pump, a cache still shut.
use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::RangeInclusive;

use super::cave_paint::ore_ink;
use crate::ink::{hash, text_width, Img};
use crate::render::stack::{outline_soft, Grain, Stack, View};
use crate::rules::Run;
use crate::rules::caves::{self, strata, world};

/// Layers of strata shown at once round the knight's own.
pub const ROWS: u16 = 10;

/// The lattice the core is cut on: blocks across the map's width and
/// height. A stratum is one row of blocks; the top cave, the one layer
/// every party has dug in, gets two, a floor and its halls.
pub const W: i32 = 20;
pub const D: i32 = 8;
const LAYER: i32 = 1;
const CAVE: i32 = 2;
const SOIL: i32 = 2;
const BREAK: i32 = 1;
/// The shaft's place in the cut: a diagram's one shaft, straight down
/// through the block from front to back, so it shows from either.
const SHAFT: i32 = 2;
/// One ore's flecks fall on about so many blocks in sixty-four, at its
/// share of the layer's ores.
const FLECKS: u32 = 3;
/// Of a block's cells, how open (in eighths) it must lie to be cut away as
/// a hall, and to read as broken ground.
const HALL: u32 = 6;
const BROKEN: u32 = 2;

const STEPS: u32 = 128;
const PERIOD: u32 = 785;
const VIEW: View = View { yaw: 0.0, pitch: 0.5, scale: 3.0 };
/// The room left beside the block for its depth marks.
const GUTTER: i32 = 22;
/// The room kept for the block: one width, so the panel does not twitch as
/// the block turns (it is a shade wider across its corner than its side).
const STACK_W: i32 = 76;
const PANEL_W: i32 = GUTTER + 6 + STACK_W;
/// The panel's title above the block, and its one height and width, as they
/// always were.
const TITLE: i32 = 12;
const PANEL_H: i32 = 104;

/// The inks of the soil and the earth the top cave is dug in, dark to light.
const TURF: &[char] = &['D', 'F', 'E', 'l', 'A', 'M', 'y'];
const TOPSOIL: &[char] = &['n', 'Z', 'b', 'I', 'B'];
const EARTH: &[char] = &['n', 'b', 'I', 'B', 'P', 'r'];

/// The inks a lake is cut in, dark to light, by the fluid that fills it.
fn fluid_ramp(fluid: u8) -> &'static [char] {
    match fluid {
        world::FLUID_ACID => &['F', 'E', 'A'],
        world::FLUID_LAVA => &['Z', 'p', 'R', 'o'],
        _ => &['s', 'x', 'S', 'u'],
    }
}

pub fn shown(sunk: u16, focus: u16) -> RangeInclusive<u16> {
    if sunk < ROWS {
        return 0..=sunk;
    }
    let start = focus.saturating_sub(ROWS / 2).min(sunk + 1 - ROWS);
    start..=start + ROWS - 1
}

/// Which layers the core cuts, from the ground down: the top cave under the
/// soil, a break where strata are passed over, then the window of strata,
/// the deeper the lower.
struct Section {
    rows: RangeInclusive<u16>,
    /// The first stratum cut below the top cave.
    first: u16,
    /// How many strata are cut below the top cave.
    deep: i32,
    /// The strata between the top cave and the first one cut.
    passed: u16,
}

impl Section {
    fn new(sunk: u16, focus: u16) -> Section {
        let rows = shown(sunk, focus);
        let first = (*rows.start()).max(1);
        Section { deep: (rows.len() - usize::from(*rows.start() == 0)) as i32, passed: first - 1, first, rows }
    }

    /// The rows of blocks a layer is cut to (the top cave is layer 0).
    fn slab(&self, d: u16) -> i32 {
        if d == 0 { CAVE } else { LAYER }
    }

    /// The row a layer's slab stands on.
    fn floor(&self, d: u16) -> i32 {
        if d == 0 {
            self.deep * LAYER + i32::from(self.passed > 0) * BREAK
        } else {
            (*self.rows.end() - d) as i32 * LAYER
        }
    }

    /// The top row of a layer's slab, where its marks stand.
    fn lip(&self, d: u16) -> i32 {
        self.floor(d) + self.slab(d) - 1
    }

    /// The row the break is cut on, if the window sits below the ground.
    fn break_row(&self) -> Option<i32> {
        (self.passed > 0).then_some(self.deep * LAYER)
    }

    /// The row above the soil.
    fn top(&self) -> i32 {
        self.floor(0) + CAVE + SOIL
    }
}

/// A ramp a step darker all through: broken ground, a band's shade.
fn bed(ramp: &[char]) -> Vec<char> {
    let mut out = vec![ramp[0]];
    out.extend_from_slice(&ramp[..ramp.len() - 1]);
    out
}

/// The inks a good is cut in, dark to light. A ramp is read by where the
/// light falls: the cut's long face takes a little over three quarters of
/// it, its side a third, its top as good as all. So an ore's body stands
/// in the middle, its shade below and its light on top, and shows as the
/// body on every face. The cave painter's table gives each ore its body,
/// its light and its shade; the critical ores and the ember, whose table
/// inks are the signal bank's, take plain ones near them in hue.
fn ore_ramp(id: &str) -> Vec<char> {
    match id {
        "mithril" => vec!['s', 'x', 'u', 'v', 'V'],
        "adamant" => vec!['k', 's', 'x', 'S', 'Q'],
        "starmetal" => vec!['g', 'j', 'h', 'i', 'H'],
        "deepglass" => vec!['s', 'q', 'Q', 'z', 'W'],
        "sunstone" => vec!['p', 'R', 'O', 't', 'T'],
        "ember" => vec!['Z', 'n', 'b', 'p', 'R'],
        _ => {
            let [body, light, shade, ..] = ore_ink(id);
            vec![shade, shade, body, body, light]
        }
    }
}

/// The inks the country rock is cut in, each in its own hue: a cut face is
/// broad and flat, so a rock wants its shade in its own colour (the stone
/// stacks above ground shade their crevices with the violet dyes, which on
/// a face this size would read as purple rock).
fn rock_ramp(id: &str) -> Vec<char> {
    match id {
        "limestone" => vec!['X', 'g', 'j', 'G', 'J', 'h'],
        "freestone" => vec!['X', 'g', 'x', 'j', 'G', 'J'],
        "flint" => vec!['k', 'K', 'X', 'g', 'j', 'G'],
        "basalt" => vec!['k', 'K', 's', 'x', 'S', 'u'],
        "tufa" => vec!['B', 'P', 'r', 'R', 'o', 'O'],
        "earth" => EARTH.to_vec(),
        "clay" => vec!['Z', 'b', 'B', 'p', 'R', 'o'],
        "rubble" => vec!['k', 'X', 'g', 'P', 'j', 'G'],
        "voidstone" => vec!['d', '(', ')', '[', ']', '^'],
        _ => ore_ramp(id),
    }
}

/// The cut as it is made: a stack and its materials. A material is a letter
/// and its ramp, and one ramp is always one letter.
struct Cut {
    stack: Stack,
    letters: HashMap<Vec<char>, u8>,
    next: u8,
}

impl Cut {
    fn new(height: i32) -> Cut {
        Cut { stack: Stack::new("core", W as usize, D as usize, height as usize), letters: HashMap::new(), next: b'!' }
    }

    /// The letter a ramp is cut in.
    fn ink(&mut self, ramp: &[char]) -> u8 {
        if let Some(&l) = self.letters.get(ramp) {
            return l;
        }
        let l = loop {
            let l = self.next;
            self.next = if self.next >= b'~' { b'!' } else { self.next + 1 };
            if l != b'.' {
                break l;
            }
        };
        self.stack.set_ramp(l, ramp.to_vec());
        self.letters.insert(ramp.to_vec(), l);
        l
    }

    fn fill(&mut self, l: u8, (x0, y0, z0): (i32, i32, i32), (x1, y1, z1): (i32, i32, i32)) {
        for y in y0..y1 {
            for z in z0..z1 {
                for x in x0..x1 {
                    self.stack.set(x as usize, y as usize, z as usize, l);
                }
            }
        }
    }

    /// The slab of a layer, `rows` deep, in its rock, a fleck of ore here
    /// and there in the proportions of the layer's ores. Where the layer
    /// itself is given (one the party has reached), its halls are cut away
    /// where its cells lie open enough under a block (a floor is kept under
    /// them when the slab is deep enough for one), its lakes lie in them,
    /// and broken ground reads a shade down from the solid.
    fn slab(&mut self, cave: Option<&world::Cave>, floor: i32, rows: i32, rock: &[char], ores: &[(&'static str, u32)], seed: u32) {
        let full = rock.to_vec();
        let darker = bed(&full);
        let (rock, broken) = (self.ink(&full), self.ink(&darker));
        self.stack.set_grain(rock, Grain::Mottle);
        self.stack.set_grain(broken, Grain::Mottle);
        // Each ore's flecks by its share: the letter to cut them in, and the
        // share (in sixty-fourths of the blocks) all the ores up to it take.
        let flecks: Vec<(u8, u32)> = {
            let whole: u32 = ores.iter().map(|&(_, n)| n).sum();
            let mut at = 0;
            ores.iter()
                .map(|&(ore, n)| {
                    at += n * FLECKS / whole.max(1);
                    (self.ink(&ore_ramp(ore)), at)
                })
                .collect()
        };
        for vz in 0..D {
            for vx in 0..W {
                let from = (vx, floor, vz);
                let to = (vx + 1, floor + rows, vz + 1);
                let under = cave.map(|cave| under(cave, vx, vz));
                let lake = under.as_ref().and_then(|u| (1u8..4).find(|f| u.wet[usize::from(*f)] * 8 >= u.cells * 3));
                if lake.is_some() || under.as_ref().is_some_and(Under::hall) {
                    self.fill(0, from, to);
                    if let Some(f) = lake {
                        let water = self.ink(fluid_ramp(f));
                        self.fill(water, from, (to.0, from.1 + 1, to.2));
                    } else if rows > 1 {
                        self.fill(rock, from, (to.0, from.1 + 1, to.2));
                    }
                    continue;
                }
                let ground = if under.as_ref().is_some_and(Under::broken) { broken } else { rock };
                self.fill(ground, from, to);
                let h = hash(vx, vz, seed);
                if let Some(fleck) = flecks.iter().find(|&&(_, at)| h % 64 < at).map(|&(fleck, _)| fleck) {
                    self.fill(fleck, from, to);
                }
            }
        }
    }
}

/// What lies under one block of the cut: the cells of the layer it covers.
#[derive(Default)]
struct Under {
    cells: u32,
    open: u32,
    wet: [u32; 4],
}

impl Under {
    /// A hall lies open under the block: ground open enough to be cut away.
    fn hall(&self) -> bool {
        self.open * 8 >= self.cells * HALL
    }

    /// The ground lies broken under the block: tunnels and caverns through
    /// it, too narrow under this one block to be cut away.
    fn broken(&self) -> bool {
        self.open * 8 >= self.cells * BROKEN
    }
}

fn under(cave: &world::Cave, vx: i32, vz: i32) -> Under {
    let mut out = Under::default();
    let (x0, x1) = (vx * world::MAP_W / W, (vx + 1) * world::MAP_W / W);
    let (z0, z1) = (vz * world::MAP_H / D, (vz + 1) * world::MAP_H / D);
    for cy in z0..z1 {
        for cx in x0..x1 {
            let Some(c) = cave.at(cx, cy) else { continue };
            out.cells += 1;
            if c.open() {
                out.open += 1;
                if let Some(wet) = out.wet.get_mut(usize::from(c.fluid)) {
                    *wet += 1;
                }
            }
        }
    }
    out
}

/// A body's middle cell.
fn middle(cells: &[(i32, i32)]) -> (i32, i32) {
    let n = cells.len().max(1) as i32;
    (cells.iter().map(|&(x, _)| x).sum::<i32>() / n, cells.iter().map(|&(_, y)| y).sum::<i32>() / n)
}

/// The block of the cut's wall nearest a place on the layer, keeping its
/// place along that wall.
fn nearest_wall(x: i32, z: i32) -> (i32, i32) {
    let (front, back, right, left) = (D - 1 - z, z, W - 1 - x, x);
    let nearest = front.min(back).min(right).min(left);
    if nearest == front {
        (x, D - 1)
    } else if nearest == back {
        (x, 0)
    } else if nearest == right {
        (W - 1, z)
    } else {
        (0, z)
    }
}

/// The ground cut for the open cave: the stack and the letters its
/// materials were given.
fn cut(run: &Run, section: &Section, focus: u16, sunk: u16) -> Cut {
    let s = &run.home.strata;
    let site = run.caves.site();
    let province = site.province();
    let criticals = site.criticals();
    let mut cut = Cut::new(section.top());
    let turf = cut.ink(TURF);
    let topsoil = cut.ink(TOPSOIL);
    let top = section.top();
    // The ore bodies and the heads, to stand over the knight's rim once it
    // is laid: what, and where (a letter, and a block).
    let mut marks: Vec<(u8, i32, i32, i32)> = Vec::new();
    cut.fill(turf, (0, top - 1, 0), (W, top, D));
    cut.fill(topsoil, (0, top - SOIL, 0), (W, top - 1, D));
    let cave = run.caves.view();
    cut.slab(Some(&cave), section.floor(0), section.slab(0), EARTH, &[], 0);
    // Where the top cave's halls lie wide the ground is opened to the sky:
    // the soil is cut away over them, so the cave's own plan shows on top.
    for z in 0..D {
        for x in 0..W {
            if under(&cave, x, z).hall() {
                cut.fill(0, (x, section.floor(0) + section.slab(0), z), (x + 1, top, z + 1));
            }
        }
    }
    for d in section.rows.clone().filter(|d| *d > 0) {
        let floor = section.floor(d);
        let reach = strata::reach_of(d);
        // The reach's ores by their share of it, and the critical ores from
        // the depth each starts at, as rich as the site's lode.
        let mut ores: Vec<(&'static str, u32)> = province.column(reach).iter().map(|&(ore, n)| (ore, u32::from(n))).collect();
        ores.extend(criticals.iter().filter(|(c, _)| d >= c.from_depth()).map(|&(c, rich)| (c.id(), u32::from(rich))));
        let flecks = site.seed ^ u32::from(d).wrapping_mul(0x9e37_79b9);
        // Each band a shade of its own, so the bands read in the rock.
        let ground = rock_ramp(province.rock(reach));
        let odd_band = strata::BANDS.iter().position(|b| *b == strata::band_of(d)).unwrap_or(0) % 2 == 1;
        let rock = if odd_band { bed(&ground) } else { ground };
        // A layer the party has reached is cut from its own stratum; one
        // nobody has is solid ground.
        let st = strata::kept(&site, d);
        let cave = st.as_ref().map(|_| match run.caves.deep.get(&d) {
            Some(field) => field.view(),
            None => run.caves.below(d, s.dug.get(&d).cloned().unwrap_or_default()).view(),
        });
        cut.slab(cave.as_ref(), floor, section.slab(d), &rock, &ores, flecks);
        // Each ore body as a notch of its ore on the wall of the cut nearest
        // where it lies, where the rock stands there.
        if let Some(st) = &st {
            let notches: Vec<u8> = st.palette.iter().map(|ore| cut.ink(&ore_ramp(ore))).collect();
            for body in &st.deposits {
                let (across, down) = middle(&body.cells);
                let (bx, bz) = (across.clamp(0, world::MAP_W - 1) * W / world::MAP_W, down.clamp(0, world::MAP_H - 1) * D / world::MAP_H);
                let (x, z) = nearest_wall(bx, bz);
                if cut.stack.at(x, floor, z) != 0 {
                    marks.push((notches[usize::from(body.ore).min(notches.len() - 1)], x, floor, z));
                }
            }
        }
        for h in s.heads.iter().filter(|h| h.layer == d) {
            let wall = if h.worked_out() { cut.ink(&['k', 'K', 'g', 'j', 'G']) } else { cut.ink(&ore_ramp(&h.good)) };
            let x = 1 + (i32::from(h.face.0).clamp(0, world::MAP_W - 1) * (W - 3)) / world::MAP_W;
            for z in 0..D {
                marks.push((wall, x, floor, z));
                marks.push((wall, x + 1, floor, z));
            }
        }
    }
    if focus > 0 && section.rows.contains(&focus) {
        let gold = cut.ink(&['a', '4', '5']);
        let y = section.floor(focus);
        cut.fill(gold, (0, y, 0), (W, y + 1, 1));
        cut.fill(gold, (0, y, D - 1), (W, y + 1, D));
        cut.fill(gold, (0, y, 0), (1, y + 1, D));
        cut.fill(gold, (W - 1, y, 0), (W, y + 1, D));
    }
    // The ore bodies and the heads stand over the ground and the knight's
    // rim: on the knight's own layer the rim takes its edge, and a head
    // there is the more to be seen.
    for (wall, x, y, z) in marks {
        cut.stack.set(x as usize, y as usize, z as usize, wall);
    }
    for d in std::iter::once(0).chain(section.rows.clone().filter(|d| *d > 0)).take_while(|d| *d < sunk) {
        let (floor, lip) = (section.floor(d), section.lip(d));
        cut.fill(0, (SHAFT, floor, 0), (SHAFT + 1, lip + 1, D));
        if caves::haulage::lift_at(&s.lifts, s.engine, d + 1) > 0 || caves::haulage::served(&s.lifts, s.engine, d + 1) {
            let lift = cut.ink(&['g', 'j', 'G', 'J', 'h']);
            cut.fill(lift, (SHAFT + 1, lip, 0), (SHAFT + 2, lip + 1, 1));
            cut.fill(lift, (SHAFT + 1, lip, D - 1), (SHAFT + 2, lip + 1, D));
        }
        if s.pumps.contains_key(&d) {
            let pump = cut.ink(if s.cold.contains(&d) { &['Z', '8', '7', '7', '@'] } else { &['s', 'S', 'u', 'U', 'V'] });
            cut.fill(pump, (W - 2, lip, 0), (W - 1, lip + 1, 1));
            cut.fill(pump, (W - 2, lip, D - 1), (W - 1, lip + 1, D));
        }
        if d >= 100 && d % 100 == 0 {
            let cache = cut.ink(if s.codex.has(&format!("cache:{d}")) { &['k', 'K', 'g', 'j', 'G'] } else { &['p', 'O', '4', '4', '6'] });
            cut.fill(cache, (W - 4, lip, 0), (W - 3, lip + 1, 1));
            cut.fill(cache, (W - 4, lip, D - 1), (W - 3, lip + 1, D));
        }
    }
    if sunk > 0 {
        cut.fill(0, (SHAFT, section.lip(0) + 1, 0), (SHAFT + 1, top, D));
    }
    cut
}

/// What the core shows that can change while the knight stands on a layer:
/// the cave's site, the window, and the mine's own state in it.
fn key(run: &Run, section: &Section, sunk: u16) -> u64 {
    let s = &run.home.strata;
    let site = run.caves.site();
    let mut h = DefaultHasher::new();
    (site, section.rows.clone(), section.passed, sunk, s.engine).hash(&mut h);
    for d in section.rows.clone() {
        let dug = run.caves.deep.get(&d).map_or(0, |f| f.changes.len()) + s.dug.get(&d).map_or(0, |c| c.len());
        (d, dug, strata::kept(&site, d).is_some(), s.pumps.get(&d), s.cold.contains(&d), d >= 100 && s.codex.has(&format!("cache:{d}"))).hash(&mut h);
        for head in s.heads.iter().filter(|head| head.layer == d) {
            (head.face, &head.good, head.left).hash(&mut h);
        }
    }
    s.lifts.hash(&mut h);
    h.finish()
}

thread_local! {
    /// The core kept while what it shows stands the same: the stack, and
    /// each angle's picture once drawn.
    static CORE: RefCell<Option<(u64, Stack, HashMap<u32, Img>)>> = const { RefCell::new(None) };
}

pub(crate) fn draw_orbit(im: &mut Img, run: &Run, x0: i32, y0: i32, focus: u16, tick: u32) {
    let s = &run.home.strata;
    let sunk = s.sunk.max(run.caves.sunk);
    let section = Section::new(sunk, focus);
    let key = key(run, &section, sunk);
    let step = ((tick % PERIOD) as f32 * 0.008 / std::f32::consts::TAU * STEPS as f32) as u32 % STEPS;
    let view = View { yaw: 0.7 + step as f32 / STEPS as f32 * std::f32::consts::TAU, ..VIEW };
    CORE.with(|core| {
        let mut core = core.borrow_mut();
        if core.as_ref().is_none_or(|(kept, _, _)| *kept != key) {
            *core = Some((key, cut(run, &section, focus, sunk).stack, HashMap::new()));
        }
        let (_, stack, drawn) = core.as_mut().expect("the core was just cut");
        let pic = drawn.entry(step).or_insert_with(|| {
            let (mut pic, _) = stack.render(view);
            outline_soft(&mut pic);
            pic
        });
        let h = PANEL_H;
        im.rect(x0, y0, PANEL_W, h, 'k');
        im.frame(x0, y0, PANEL_W, h, 'O');
        im.text(x0 + 4, y0 + 3, "THE CORE", 'T');
        let here = if focus == 0 { "CAVE".to_string() } else { format!("L{focus}") };
        im.text(x0 + PANEL_W - 4 - text_width(&here), y0 + 3, &here, '5');
        let left = x0 + GUTTER + (STACK_W - pic.w) / 2;
        im.stamp(pic, left, y0 + TITLE);
        for (word, y, ink) in anchors(stack, &section, focus, view) {
            im.text(left - 3 - text_width(&word), y0 + TITLE + y, &word, ink);
        }
        let foot = if *section.rows.end() < sunk { format!("SHAFTS TO {sunk}") } else { format!("DEEPEST {sunk}") };
        im.text(x0 + 4, y0 + h - 9, &foot, 'h');
    });
}

/// The depth marks set in the gutter beside the strata: a word, where its
/// top stands in the picture, and its ink. Each fifth stratum is named and
/// the knight's own in gold, none within two strata of the knight's (a
/// stratum is one row of the cut and a word is seven pixels: any nearer and
/// they would overprint), and a break is marked as one where it clears the
/// knight's word as widely.
fn anchors(stack: &Stack, section: &Section, focus: u16, view: View) -> Vec<(String, i32, char)> {
    let (sin_y, cos_y) = view.yaw.sin_cos();
    // The corner of the cut at the left of the picture, where the gutter is.
    let (x, z) = (if cos_y >= 0.0 { 0 } else { W - 1 }, if sin_y >= 0.0 { D - 1 } else { 0 });
    // Where a word's top stands for a row: set about the row it names.
    let top = |row: i32| stack.screen_of(view, x, row, z).1 - 3;
    let named: Vec<u16> = section.rows.clone().filter(|d| *d > 0 && (*d == focus || (d % 5 == 0 && d.abs_diff(focus) > 2))).collect();
    let mut marks: Vec<(String, i32, char)> = Vec::new();
    if let Some(row) = section.break_row().filter(|_| named.iter().all(|d| d - section.first >= 3)) {
        marks.push(("=".to_string(), top(row), 'g'));
    }
    marks.extend(named.into_iter().map(|d| (d.to_string(), top(section.floor(d)), if d == focus { '5' } else { 'J' })));
    marks
}

#[cfg(test)]
#[path = "../../../tests/render/cave_core__tests.rs"]
mod tests;
