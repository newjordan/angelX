//! Pixel stacks drawn from any camera.

use super::*;

const WINDLASS: &str = include_str!("../../assets/stacks/windlass-turning-0.stack");
const CART: &str = include_str!("../../assets/stacks/minecart-loaded-0.stack");
const HEAD: &str = include_str!("../../assets/stacks/minehead-idle-0.stack");

fn painted(im: &Img) -> usize {
    (0..im.h).flat_map(|y| (0..im.w).map(move |x| (x, y))).filter(|&(x, y)| im.get(x, y).is_some()).count()
}

#[test]
fn a_stack_reads_and_draws_from_any_yaw_and_pitch() {
    let s = Stack::parse(WINDLASS).unwrap();
    assert_eq!((s.x, s.z, s.y), (16, 8, 13));
    let front = s.render(View::FRONT).0;
    assert!(painted(&front) > 100, "the windlass is drawn");
    let quarter = s.render(View { yaw: std::f32::consts::FRAC_PI_2, ..View::FRONT }).0;
    let round = s.render(View { yaw: std::f32::consts::TAU, ..View::FRONT }).0;
    assert_ne!(front.rgb_bytes(), quarter.rgb_bytes());
    assert_eq!(front.rgb_bytes(), round.rgb_bytes(), "a full turn is the front again");
    for pitch in [0.0, std::f32::consts::FRAC_PI_2] {
        assert!(painted(&s.render(View { pitch, ..View::FRONT }).0) > 50);
    }
}

#[test]
fn every_exported_stack_parses() {
    for text in [WINDLASS, CART, HEAD] {
        let s = Stack::parse(text).unwrap();
        assert!(s.x > 0 && s.z > 0 && s.y > 0, "{}", s.name);
    }
}

#[test]
#[ignore = "writes a contact sheet: ANGEL_DESCENT_STILLS=<dir>"]
fn write_stack_sheet() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    for (name, text) in [("windlass", WINDLASS), ("minecart", CART), ("minehead", HEAD)] {
        let s = Stack::parse(text).unwrap();
        let pitches = [0.45f32, 0.95, 1.4];
        let yaws: Vec<f32> = (0..8).map(|i| i as f32 * std::f32::consts::TAU / 8.0).collect();
        let cells: Vec<Vec<Img>> = pitches.iter().map(|&p| yaws.iter().map(|&y| s.render(View { yaw: y, pitch: p, scale: 2.0 }).0).collect()).collect();
        let cw = cells.iter().flatten().map(|i| i.w).max().unwrap() + 4;
        let ch = cells.iter().flatten().map(|i| i.h).max().unwrap() + 4;
        let mut sheet = Img::new(cw * 8, ch * 3);
        sheet.rect(0, 0, cw * 8, ch * 3, 's');
        for (r, row) in cells.iter().enumerate() {
            for (c, im) in row.iter().enumerate() {
                sheet.stamp(im, c as i32 * cw + 2, r as i32 * ch + 2);
            }
        }
        image::RgbImage::from_raw(sheet.w as u32, sheet.h as u32, sheet.rgb_bytes()).unwrap().save(dir.join(format!("stack-{name}.png"))).unwrap();
    }
}

#[test]
fn a_thin_wall_is_lit_from_the_front_and_dim_from_behind() {
    let mut s = Stack::new("wall", 6, 3, 4);
    s.set_ramp(b'w', vec!['k', 'K', 'g', 'j', 'G', 'J', 'h', 'i', 'H']);
    for x in 0..6 {
        for y in 0..4 {
            s.set(x, y, 1, b'w');
        }
    }
    let bright = |yaw: f32| {
        let im = s.render(View { yaw, pitch: 0.0, scale: 2.0 }).0;
        let px: Vec<u32> = (0..im.h).flat_map(|y| (0..im.w).map(move |x| (x, y))).filter_map(|(x, y)| im.get(x, y)).map(|c| u32::from(c[0]) + u32::from(c[1]) + u32::from(c[2])).collect();
        px.iter().sum::<u32>() / px.len().max(1) as u32
    };
    let front = bright(0.0);
    let back = bright(std::f32::consts::PI);
    assert!(front > back + 20, "front {front} is lit, back {back} is dim");
    assert!(bright(std::f32::consts::FRAC_PI_2) > 0);
}

#[test]
fn a_bad_stack_is_refused() {
    assert!(Stack::parse("size 2 1 1\nlayer 0\nab\n").is_err(), "letters with no key");
    assert!(Stack::parse("size 2 1 1\nkey a gG\nlayer 0\naaa\n").is_err(), "a row wider than the size");
    assert!(Stack::parse("size 1 1 1\nkey a gG\nlayer 0\na\n").is_ok());
}
