//! The hillside works in the real renderer (flat, CPU): a small works built by the knights'
//! own keys and commands, frames written by ignored tests to `ANGEL_HILLSIDE_SHOTS`
//! (default `/tmp/hillside-shots`). Run with `ANGEL_REALM_PLAN=tabula`.
use super::*;
use crate::kingdom::{Claim, Command, LineKind, catalog};
use std::path::{Path, PathBuf};

pub(crate) fn out() -> PathBuf {
    PathBuf::from(std::env::var("ANGEL_HILLSIDE_SHOTS").unwrap_or_else(|_| "/tmp/hillside-shots".into()))
}

pub(crate) fn frame(run: &Run, dir: &Path, name: &str) {
    std::fs::create_dir_all(dir).unwrap();
    let im = crate::render::overworld::arena::frame_for(run, 768, 448, Some(1));
    image::save_buffer(dir.join(format!("{name}.png")), &im.rgba_bytes(), im.w as u32, im.h as u32, image::ColorType::Rgba8).unwrap();
}

fn keys(input: Input) -> BTreeMap<u32, Input> {
    BTreeMap::from([(1, input)])
}

pub(crate) fn run_at(x: f32, y: f32) -> Run {
    let mut run = Run::at_home(41, 1, None, Default::default(), Default::default());
    run.walk_kingdom(None);
    run.home.industry.found_hillside(catalog(), 7);
    let k = &mut run.home.industry;
    for r in catalog().resources.keys() {
        k.stock.insert(r.clone(), 600);
    }
    k.stock.insert("fodder".into(), 100_000);
    k.researched = catalog().all_techs().map(|(k, _)| k.clone()).collect();
    let h = run.players.get_mut(&1).unwrap();
    (h.x, h.y) = (x * TILE_UNITS, y * TILE_UNITS);
    h.invulnerable = 1_000_000;
    h.stone = false;
    for _ in 0..4 {
        run.step(&keys(Input::default()));
    }
    run
}

pub(crate) fn raise(run: &mut Run, plan: &str, tile: (i16, i16)) -> u32 {
    let k = &mut run.home.industry;
    k.apply(catalog(), Command::Build { plan: plan.into(), tile }).unwrap_or_else(|e| panic!("{plan} at {tile:?}: {e}"));
    let id = k.at(tile).unwrap();
    k.buildings.get_mut(&id).unwrap().construction = 0;
    id
}

pub(crate) fn small_works() -> Run {
    let mut run = run_at(150.5, 100.5);
    let c = catalog();
    let k = &mut run.home.industry;
    let claim = Claim { resource: "limestone".into(), name: "Sound limestone face".into(), source: "The Mines / floor 3".into(), secured: false, rate: 4, yields: [("limestone".to_string(), 4), ("iron-ore".to_string(), 1)].into(), surface: false };
    assert!(k.discover(c, "mines-3".into(), claim));
    assert!(k.secure("mines-3"));
    let yard = raise(&mut run, "carters-yard", (143, 98));
    let quarry = raise(&mut run, "claim-quarry", (160, 101));
    let kiln = raise(&mut run, "lime-kiln", (153, 100));
    let banker = raise(&mut run, "banker", (153, 104));
    let wood = raise(&mut run, "woodsman-camp", (143, 103));
    let saw = raise(&mut run, "sawpit", (148, 103));
    raise(&mut run, "well", (150, 97));
    raise(&mut run, "cottage", (137, 99));
    let k = &mut run.home.industry;
    k.apply(c, Command::Link { building: quarry, claim: "mines-3".into() }).unwrap();
    k.apply(c, Command::Recipe { building: banker, recipe: "dress-limestone".into() }).unwrap();
    for id in [yard, quarry, kiln, banker, wood, saw] {
        k.apply(c, Command::Connect(id)).unwrap();
    }
    k.apply(c, Command::Carts { yard, carts: 4 }).unwrap();
    run
}

#[test]
#[ignore = "writes the hillside proof frames; needs ANGEL_REALM_PLAN=tabula"]
fn write_a_small_works() {
    assert!(crate::world::plan::tabula(), "run with ANGEL_REALM_PLAN=tabula");
    let dir = out().join("small-works");
    let mut run = small_works();
    for n in 0..8 {
        for _ in 0..30 * 10 {
            run.step(&keys(Input::default()));
        }
        frame(&run, &dir, &format!("{n:02}"));
    }
}

/// The living land's sectors (`world::bloom`) in the real renderer: a knight
/// standing out in each country sees its own grass and flowers. Writes
/// `bloom/<sector>.png` frames and `bloom/tones.csv` (each country's
/// commonest tones and its share of flower heads) to `ANGEL_HILLSIDE_SHOTS`.
#[test]
#[ignore = "writes the sector proof frames; needs ANGEL_REALM_PLAN=tabula"]
fn write_the_sectors_of_the_living_land() {
    assert!(crate::world::plan::tabula(), "run with ANGEL_REALM_PLAN=tabula");
    use crate::render::overworld::ink;
    use crate::world::bloom::Sector;
    let dir = out().join("bloom");
    std::fs::create_dir_all(&dir).unwrap();
    let stands = [
        (Sector::Lawn, "lawn", 133.5, 79.5),
        (Sector::Gorse, "gorse", 133.5, 36.5),
        (Sector::Blossom, "blossom", 168.5, 46.5),
        (Sector::Reeds, "reeds", 196.5, 81.5),
        (Sector::Thyme, "thyme", 166.5, 114.5),
        (Sector::Hay, "hay", 133.5, 126.5),
        (Sector::Bluebell, "bluebell", 98.5, 115.5),
        (Sector::Foxglove, "foxglove", 70.5, 81.5),
        (Sector::Fern, "fern", 98.5, 46.5),
    ];
    // The inks only a flower head wears, by season: the grasses and tufts
    // never draw them. (Counting only the autumn heads found none in the
    // spring frames and printed a false 0.00 for every country.)
    let heads: &[char] = match crate::render::overworld::ambient::Air::of(&run_at(133.5, 79.5)).year.season {
        crate::world::weather::Season::Spring => &['+', '%', ']', '^', 'W', 'T', 't', 'o'],
        crate::world::weather::Season::Summer => &['?', ';', ']', 'W', 'T', 't'],
        crate::world::weather::Season::Autumn => &['R', 'r', 'p', 'o', 'O', 't', 'T'],
        crate::world::weather::Season::Winter => &[],
    };
    let mut lines = String::from("sector,drawn_pct,flower_heads_per_mille_of_drawn,commonest tones (count:rgb)\n");
    let mut countries = std::collections::BTreeMap::new();
    // Each country's commonest tone's share of the frame and its flower
    // heads a thousand drawn pixels: what the sheet asserts on.
    let mut measured: Vec<(String, f32, f32)> = Vec::new();
    for (sector, name, x, y) in stands {
        let mut run = run_at(x, y);
        assert_eq!(crate::world::bloom::at(x as i32, y as i32), sector, "{name} stands in the wrong country");
        for _ in 0..6 {
            run.step(&keys(Input::default()));
        }
        frame(&run, &dir, name);
        let air = crate::render::overworld::ambient::Air::of(&run);
        eprintln!("{name}: tick {} season {:?} sky grey {:.2} cloud {:.2} mist {:.2} lying {:.2} rain {:.2} ambient_on {}", run.tick, air.year.season, air.sky.grey, air.sky.cloud, air.sky.mist, air.sky.lying, air.sky.rain, crate::render::overworld::ambient::on());
        let im = crate::render::overworld::arena::frame_for(&run, 768, 448, Some(1));
        let mut tones: std::collections::BTreeMap<u32, usize> = std::collections::BTreeMap::new();
        for &w in im.words() {
            if w & 0xff00_0000 == 0xff00_0000 {
                *tones.entry(w & 0x00ff_ffff).or_default() += 1;
            }
        }
        let total = (im.w * im.h) as usize;
        let drawn = total - tones.get(&0).copied().unwrap_or(0);
        let head_px: usize = heads
            .iter()
            .filter_map(|c| ink::ink(*c))
            // keyed as `tones` is, without the alpha the tally stripped
            .map(|[r, g, b]| (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b))
            .map(|k| tones.get(&k).copied().unwrap_or(0))
            .sum();
        let mut top: Vec<(usize, u32)> = tones.into_iter().filter(|(c, _)| *c != 0).map(|(c, n)| (n, c)).collect();
        top.sort_unstable();
        top.reverse();
        let common = top.iter().take(5).map(|(n, c)| format!("{n:06x}") ).collect::<Vec<_>>();
        countries.insert(name.to_string(), common.clone());
        let (top_n, top_c) = top.first().copied().expect("a drawn frame");
        measured.push((name.to_string(), top_n as f32 / drawn.max(1) as f32, head_px as f32 * 1000.0 / drawn.max(1) as f32));
        lines.push_str(&format!("{name},{},{:.2},{}\n", drawn * 100 / total, head_px as f32 * 1000.0 / drawn.max(1) as f32, top.iter().take(5).map(|(n, c)| format!("{n}:{c:06x}")).collect::<Vec<_>>().join(" ")));
    }
    std::fs::write(dir.join("tones.csv"), &lines).unwrap();
    eprintln!("{}", lines);
    // The countries are visibly their own: no two share their commonest tone,
    // and the eight flowers-only inks show in the frames that wear them.
    let mut firsts = std::collections::BTreeSet::new();
    for (name, common) in &countries {
        let first = common.first().expect("a drawn frame");
        assert!(firsts.insert(first.clone()), "{name} and another country share their commonest tone {first}");
    }
    // No country is a bog or a bleached down (the Fern Hollows stood 64% in
    // one near-black), and every countryside sector shows its flowers.
    for (name, top_share, heads) in &measured {
        assert!(top_share < &0.40, "{name}: one tone takes {:.0}% of the frame", top_share * 100.0);
        if name != "lawn" {
            assert!(heads >= &1.0, "{name} shows {heads:.2} flower heads a thousand drawn pixels: the meadow is bare");
        }
    }
}
