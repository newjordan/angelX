//! Wood as stacks: the same seed grows the same tree, each species its own
//! shape, a sapling smaller than a mature tree, and every piece a sensible
//! size; and, ignored, the contact sheets the art is judged by.

use super::*;
use crate::render::stack::View;

fn painted(im: &Img) -> usize {
    (0..im.h).flat_map(|y| (0..im.w).map(move |x| (x, y))).filter(|&(x, y)| im.get(x, y).is_some()).count()
}

fn picture(s: &Stack, yaw: f32) -> Vec<u8> {
    s.render(View { yaw, ..View::FRONT }).0.rgb_bytes()
}

#[test]
fn the_same_seed_grows_the_same_tree() {
    for wood in Wood::ALL {
        let a = tree(wood, 7, 1.0);
        let b = tree(wood, 7, 1.0);
        assert_eq!(format!("{a:?}"), format!("{b:?}"), "{} grows the same twice", wood.name());
        assert_eq!(picture(&a, 0.6), picture(&b, 0.6));
        let other = tree(wood, 8, 1.0);
        assert_ne!(format!("{a:?}"), format!("{other:?}"), "another seed, another {}", wood.name());
    }
    assert_eq!(format!("{:?}", log_pile(Wood::Oak, 3)), format!("{:?}", log_pile(Wood::Oak, 3)));
    assert_eq!(format!("{:?}", felled(Wood::Ash, 3)), format!("{:?}", felled(Wood::Ash, 3)));
}

#[test]
fn the_series_sine_is_a_sine() {
    for k in -40..40 {
        let t = k as f32 * 0.37;
        let (s, c) = sin_cos(t);
        assert!((s - t.sin()).abs() < 1e-4 && (c - t.cos()).abs() < 1e-4, "{t}: {s} {c}");
    }
    for k in 0..64 {
        let (s, c) = sin_cos(k as f32 * TAU / 64.0);
        let a = round_angle(c, s);
        assert!((0.0..1.0).contains(&a));
    }
}

#[test]
fn each_species_has_its_own_shape() {
    let trees: Vec<Stack> = Wood::ALL.iter().map(|&w| tree(w, 1, 1.0)).collect();
    for (i, a) in trees.iter().enumerate() {
        for b in &trees[i + 1..] {
            assert_ne!(picture(a, 0.0), picture(b, 0.0), "{} and {} differ", a.name, b.name);
        }
    }
    let [oak, pine, birch, _ash, yew] = [&trees[0], &trees[1], &trees[2], &trees[3], &trees[4]];
    let width = |s: &Stack| s.x.max(s.z) as f32;
    assert!(pine.y as f32 / width(pine) > 1.9, "pine {}x{}", width(pine), pine.y);
    assert!(oak.y as f32 / width(oak) < 1.6, "oak {}x{}", width(oak), oak.y);
    assert!(yew.y as f32 / width(yew) < 1.3, "yew {}x{}", width(yew), yew.y);
    assert!(yew.y < oak.y && oak.y < pine.y, "yew {} oak {} pine {}", yew.y, oak.y, pine.y);
    assert!(width(birch) < width(oak));
}

#[test]
fn a_tree_grows_from_sapling_to_mature() {
    for wood in Wood::ALL {
        let sizes: Vec<(usize, usize)> = [0.0f32, 0.35, 0.7, 1.0].iter().map(|&g| { let s = tree(wood, 4, g); (s.y, s.x.max(s.z)) }).collect();
        for w in sizes.windows(2) {
            assert!(w[1].0 > w[0].0, "{} grows taller: {sizes:?}", wood.name());
            assert!(w[1].1 >= w[0].1, "{} grows wider: {sizes:?}", wood.name());
        }
        assert!(sizes[0].0 <= 16 && sizes[0].1 <= 12, "a {} sapling is small: {sizes:?}", wood.name());
        assert!(painted(&tree(wood, 4, 0.0).render(View::FRONT).0) > 20, "a sapling is drawn");
        assert_eq!(format!("{:?}", tree(wood, 4, 3.0)), format!("{:?}", tree(wood, 4, 1.0)));
        assert_eq!(format!("{:?}", tree(wood, 4, f32::NAN)), format!("{:?}", tree(wood, 4, 1.0)));
    }
}

#[test]
fn mature_trees_are_the_size_of_trees() {
    for wood in Wood::ALL {
        for seed in [0u32, 1, 2, 99, 12345] {
            let s = tree(wood, seed, 1.0);
            let w = s.x.max(s.z);
            assert!((17..=33).contains(&w), "{} seed {seed} is {w} across", wood.name());
            assert!((33..=62).contains(&s.y), "{} seed {seed} is {} high", wood.name(), s.y);
        }
    }
}

#[test]
fn the_pieces_are_their_sizes() {
    for wood in Wood::ALL {
        for seed in [0u32, 5, 77] {
            let l = log(wood, seed);
            assert!((12..=17).contains(&l.x), "a {} log is {} long", wood.name(), l.x);
            assert!((4..=7).contains(&l.z) && (4..=6).contains(&l.y), "a {} log is {}x{} across", wood.name(), l.z, l.y);
            let f = felled(wood, seed);
            assert!(f.x > l.x && f.y < 14, "a felled {} lies long and low: {}x{}x{}", wood.name(), f.x, f.z, f.y);
            let st = stump(wood, seed);
            assert!(st.y <= 6 && st.x >= 7, "a {} stump: {}x{}x{}", wood.name(), st.x, st.z, st.y);
            let p = log_pile(wood, seed);
            assert!(p.y >= 8 && p.x >= 12, "a {} pile: {}x{}x{}", wood.name(), p.x, p.z, p.y);
            let sp = split_logs(wood, seed);
            assert!(sp.y <= 10 && sp.x >= 10, "split {}: {}x{}x{}", wood.name(), sp.x, sp.z, sp.y);
        }
        let b = beam(wood);
        assert_eq!((b.x, b.z, b.y), (17, 5, 4));
        let p = planks(wood);
        assert_eq!((p.x, p.y), (23, 10));
        for s in [b, p, log(wood, 1), stump(wood, 1), felled(wood, 1), log_pile(wood, 1), split_logs(wood, 1)] {
            for yaw in [0.0, 0.6, 2.4, 3.9] {
                assert!(painted(&s.render(View { yaw, ..View::FRONT }).0) > 30, "{} drawn at {yaw}", s.name);
            }
        }
    }
}

#[test]
fn the_woods_are_inked_apart() {
    let looks: Vec<Look> = Wood::ALL.iter().map(|&w| look(w)).collect();
    for (i, a) in looks.iter().enumerate() {
        for b in &looks[i + 1..] {
            assert_ne!(a.leaf, b.leaf);
            assert_ne!(a.bark, b.bark);
            assert_ne!(a.end[END_HEART as usize], b.end[END_HEART as usize]);
        }
        for ramp in [a.bark, a.mark, a.moss, a.lichen, a.leaf, a.litter, a.berry, a.grain] {
            assert!(ramp.chars().all(|c| ink(c).is_some()), "{ramp} is all inks");
            assert!(ramp.chars().all(|c| !crate::render::overworld::ink::is_signal(ink(c).unwrap())), "{ramp} keeps off the signal bank");
        }
        for (lit, shade) in a.end {
            assert!(ink(lit).is_some() && ink(shade).is_some());
            assert!(!crate::render::overworld::ink::is_signal(ink(lit).unwrap()));
        }
    }
}

#[test]
fn the_soft_outline_is_never_black() {
    let mut im = tree(Wood::Birch, 2, 0.6).render(View::FRONT).0;
    let before = painted(&im);
    soft_outline(&mut im);
    assert!(painted(&im) > before);
    assert!((0..im.h).flat_map(|y| (0..im.w).map(move |x| (x, y))).filter_map(|(x, y)| im.get(x, y)).all(|c| c != [0, 0, 0]));
}

const YAWS: [f32; 4] = [0.0, 0.6, 2.4, 3.9];

fn drawn(s: &Stack, yaw: f32, scale: f32) -> Img {
    let mut im = s.render(View { yaw, pitch: 0.95, scale }).0;
    soft_outline(&mut im);
    im
}

struct Sheet {
    rows: Vec<Vec<Img>>,
}

impl Sheet {
    fn new() -> Sheet {
        Sheet { rows: vec![Vec::new()] }
    }

    fn add(&mut self, im: Img) {
        self.rows.last_mut().unwrap().push(im);
    }

    fn row(&mut self) {
        self.rows.push(Vec::new());
    }

    fn draw(&self, ground: char) -> Img {
        let pad = 3;
        let w = self.rows.iter().map(|r| r.iter().map(|i| i.w + pad).sum::<i32>() + pad).max().unwrap_or(1);
        let h: i32 = self.rows.iter().map(|r| r.iter().map(|i| i.h).max().unwrap_or(0) + pad).sum::<i32>() + pad;
        let mut sheet = Img::new(w, h);
        sheet.rect(0, 0, w, h, ground);
        let mut y = pad;
        for r in &self.rows {
            let rh = r.iter().map(|i| i.h).max().unwrap_or(0);
            let mut x = pad;
            for im in r {
                sheet.stamp(im, x, y + rh - im.h);
                x += im.w + pad;
            }
            y += rh + pad;
        }
        sheet
    }
}

fn blown_up(im: &Img, k: i32) -> Img {
    let mut out = Img::new(im.w * k, im.h * k);
    for y in 0..im.h {
        for x in 0..im.w {
            if let Some(c) = im.get(x, y) {
                for dy in 0..k {
                    for dx in 0..k {
                        out.set(x * k + dx, y * k + dy, c);
                    }
                }
            }
        }
    }
    out
}

fn save(im: &Img, k: i32, path: std::path::PathBuf) {
    let im = blown_up(im, k);
    image::RgbImage::from_raw(im.w as u32, im.h as u32, im.rgb_bytes()).unwrap().save(&path).unwrap();
    eprintln!("WROTE {} ({}x{})", path.display(), im.w, im.h);
}

#[test]
#[ignore = "writes the wood contact sheets: ANGEL_DESCENT_STILLS=<dir>"]
fn write_wood_sheets() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    std::fs::create_dir_all(&dir).unwrap();
    let ground = std::env::var("WOOD_GROUND").ok().and_then(|g| g.chars().next()).unwrap_or('x');
    let only = std::env::var("WOOD_ONLY").ok();
    for wood in Wood::ALL {
        if only.as_deref().is_some_and(|o| o != wood.name()) {
            continue;
        }
        let mut sheet = Sheet::new();
        let t = tree(wood, 1, 1.0);
        eprintln!("{} tree {}x{}x{}", wood.name(), t.x, t.z, t.y);
        for yaw in YAWS {
            sheet.add(drawn(&t, yaw, 1.0));
        }
        sheet.add(drawn(&tree(wood, 2, 1.0), 0.0, 1.0));
        sheet.row();
        for g in [0.0f32, 0.2, 0.45, 0.7] {
            sheet.add(drawn(&tree(wood, 1, g), 0.0, 1.0));
        }
        for yaw in YAWS {
            sheet.add(drawn(&stump(wood, 1), yaw, 1.0));
        }
        sheet.row();
        for yaw in YAWS {
            sheet.add(drawn(&felled(wood, 1), yaw, 1.0));
        }
        sheet.row();
        for yaw in YAWS {
            sheet.add(drawn(&log(wood, 1), yaw, 1.0));
        }
        for yaw in YAWS {
            sheet.add(drawn(&log_pile(wood, 1), yaw, 1.0));
        }
        sheet.row();
        for yaw in YAWS {
            sheet.add(drawn(&beam(wood), yaw, 1.0));
        }
        for yaw in YAWS {
            sheet.add(drawn(&planks(wood), yaw, 1.0));
        }
        for yaw in YAWS {
            sheet.add(drawn(&split_logs(wood, 1), yaw, 1.0));
        }
        save(&sheet.draw(ground), 3, dir.join(format!("wood-{}.png", wood.name())));
        let mut near = Sheet::new();
        near.add(drawn(&t, 0.0, 2.0));
        near.add(drawn(&t, 2.4, 2.0));
        near.add(drawn(&tree(wood, 1, 0.45), 0.0, 2.0));
        save(&near.draw(ground), 3, dir.join(format!("wood-{}-tree.png", wood.name())));
        let mut near = Sheet::new();
        near.add(drawn(&stump(wood, 1), 0.6, 3.0));
        near.add(drawn(&log(wood, 1), 0.6, 3.0));
        near.add(drawn(&log_pile(wood, 1), 0.0, 3.0));
        near.add(drawn(&log_pile(wood, 1), 0.6, 3.0));
        near.row();
        near.add(drawn(&felled(wood, 1), 3.9, 3.0));
        near.add(drawn(&split_logs(wood, 1), 0.0, 3.0));
        near.add(drawn(&split_logs(wood, 1), 0.6, 3.0));
        near.row();
        near.add(drawn(&beam(wood), 0.6, 3.0));
        near.add(drawn(&planks(wood), 0.6, 3.0));
        save(&near.draw(ground), 2, dir.join(format!("wood-{}-pieces.png", wood.name())));
        if std::env::var("WOOD_PROBE").is_ok() {
            let mut probe = Sheet::new();
            probe.add(drawn(&tree(wood, 1, 1.0), 0.0, 4.0));
            probe.add(drawn(&tree(wood, 3, 1.0), 0.6, 4.0));
            save(&probe.draw(ground), 2, dir.join(format!("probe-{}.png", wood.name())));
        }
    }
    let mut all = Sheet::new();
    for yaw in [0.0, 2.4] {
        for wood in Wood::ALL {
            all.add(drawn(&tree(wood, 1, 1.0), yaw, 2.0));
        }
        all.row();
    }
    save(&all.draw(ground), 3, dir.join("wood-trees-near.png"));
    let mut ends = Sheet::new();
    for wood in Wood::ALL {
        ends.add(drawn(&log(wood, 1), 3.9, 4.0));
        ends.add(drawn(&stump(wood, 1), 0.0, 4.0));
        ends.add(drawn(&log_pile(wood, 1), 0.0, 3.0));
        ends.add(drawn(&planks(wood), 3.9, 3.0));
        ends.row();
    }
    save(&ends.draw(ground), 2, dir.join("wood-ends.png"));
    if only.is_some() {
        return;
    }
    let mut s2 = Sheet::new();
    for wood in Wood::ALL {
        s2.add(drawn(&tree(wood, 1, 1.0), 0.6, 2.0));
    }
    save(&s2.draw(ground), 2, dir.join("wood-trees-scale2.png"));
    let mut s3 = Sheet::new();
    for wood in Wood::ALL {
        s3.add(drawn(&stump(wood, 1), 0.6, 3.0));
        s3.add(drawn(&log(wood, 1), 0.6, 3.0));
        s3.add(drawn(&log_pile(wood, 1), 0.0, 3.0));
        s3.add(drawn(&planks(wood), 0.6, 3.0));
        s3.row();
    }
    save(&s3.draw(ground), 2, dir.join("wood-pieces-scale3.png"));
    let mut t3 = Sheet::new();
    for wood in Wood::ALL {
        t3.add(drawn(&tree(wood, 1, 1.0), 0.0, 3.0));
    }
    save(&t3.draw(ground), 2, dir.join("wood-trees-scale3.png"));
}

#[test]
#[ignore = "prints each tree's leaf tones: a look at the light's spread"]
fn leaf_tone_spread() {
    for wood in Wood::ALL {
        let look = look(wood);
        let plan = plan_of(wood, 1, 1.0);
        let mut sc = sculpt_for(&plan);
        raster_clumps(&mut sc, &plan.clumps, 1);
        raster_limbs(&mut sc, &plan, wood, &look, 1);
        light_leaves(&mut sc, &plan, &look, 1);
        let mut counts = vec![0usize; look.leaf.len()];
        for (x, y, z) in sc.places().collect::<Vec<_>>() {
            let c = sc.get(x, y, z);
            if c.mat == Mat::Leaf && (!sc.solid(x, y + 1, z) || !sc.solid(x, y, z + 1)) {
                counts[c.tone as usize] += 1;
            }
        }
        eprintln!("TONES {} {} {:?}", wood.name(), look.leaf, counts);
    }
}
