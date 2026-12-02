//! The 3D world's pieces as pixel stacks.

use super::*;
use crate::render::stack::View;

#[test]
fn a_box_fills_its_blocks_and_a_kind_has_a_ramp() {
    let p = Piece::new("box", Kind::Stone, [10.0, 0.0, 10.0], [8.0, 6.0, 4.0]);
    let s = stack_of("box", &[p], 2.0);
    assert_eq!((s.x, s.z, s.y), (4, 2, 3));
    assert!(ramp(Kind::Stone).len() >= 3, "{:?}", ramp(Kind::Stone));
    let (im, _) = s.render(View::FRONT);
    assert!(im.w > 0 && im.h > 0);
}

#[test]
#[ignore = "writes every castle as a stack: ANGEL_DESCENT_STILLS=<dir>"]
fn write_castle_stacks() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let terrain = super::super::realm_ground::terrain();
    for (i, site) in super::super::realm::castles().iter().enumerate() {
        let stood = super::super::realm_castle::castle(site, terrain);
        let stack = stack_of(&site.name, &stood.pieces, 3.0);
        let views: Vec<_> = [0.0f32, 0.6, 2.4, 3.9]
            .iter()
            .map(|&yaw| {
                let mut im = stack.render(View { yaw, pitch: 0.95, scale: 1.0 }).0;
                crate::render::stack::outline_soft(&mut im);
                im
            })
            .collect();
        let w: i32 = views.iter().map(|v| v.w + 4).sum();
        let h = views.iter().map(|v| v.h).max().unwrap() + 4;
        let mut sheet = crate::render::overworld::ink::Img::new(w, h);
        sheet.rect(0, 0, w, h, 's');
        let mut x = 2;
        for v in &views {
            sheet.stamp(v, x, 2);
            x += v.w + 4;
        }
        image::RgbImage::from_raw(sheet.w as u32, sheet.h as u32, sheet.rgb_bytes()).unwrap().save(dir.join(format!("castle-{i}.png"))).unwrap();
        eprintln!("CASTLE {i} {} pieces {} stack {}x{}x{}", site.name, stood.pieces.len(), stack.x, stack.z, stack.y);
    }
}

#[test]
#[ignore = "writes the Works keep as a stack: ANGEL_DESCENT_STILLS=<dir>"]
fn write_keep_stack() {
    let dir = std::path::PathBuf::from(std::env::var("ANGEL_DESCENT_STILLS").expect("ANGEL_DESCENT_STILLS"));
    let castle = crate::world::works::castle(crate::world::works::KEEP).expect("the great tower");
    let voxel: f32 = std::env::var("VOXEL").ok().and_then(|v| v.parse().ok()).unwrap_or(2.0);
    for (name, laid) in [("all", castle.len()), ("half", castle.len() / 2)] {
        let t = std::time::Instant::now();
        let (stack, at) = works_stack(castle, laid, voxel);
        let built = t.elapsed();
        let t = std::time::Instant::now();
        let views: Vec<_> = [(0.0f32, 0.95f32), (0.6, 0.85), (2.4, 0.85), (3.9, 0.7)]
            .iter()
            .map(|&(yaw, pitch)| {
                let mut im = stack.render(View { yaw, pitch, scale: voxel / 2.0 }).0;
                crate::render::stack::outline_soft(&mut im);
                im
            })
            .collect();
        let drawn = t.elapsed() / 4;
        let w: i32 = views.iter().map(|v| v.w + 4).sum();
        let h = views.iter().map(|v| v.h).max().unwrap() + 4;
        let mut sheet = crate::render::overworld::ink::Img::new(w, h);
        sheet.rect(0, 0, w, h, 's');
        let mut x = 2;
        for v in &views {
            sheet.stamp(v, x, 2);
            x += v.w + 4;
        }
        image::RgbImage::from_raw(sheet.w as u32, sheet.h as u32, sheet.rgb_bytes()).unwrap().save(dir.join(format!("keep-{name}.png"))).unwrap();
        eprintln!("KEEP {name} laid {laid} stack {}x{}x{} at {at:?} built {built:?} drawn {drawn:?}", stack.x, stack.z, stack.y);
    }
}
