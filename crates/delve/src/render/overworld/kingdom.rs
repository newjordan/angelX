//! The kingdom drawn: its landscape with every site's building, the region
//! names lettered on the ground, and the whole realm baked once as the
//! atlas the Delve's kingdom room is cut from. The geography itself is the
//! world's (`crate::world::kingdom`), read here as this module's own.

pub use crate::world::kingdom::*;

use super::{Img, Scene, TILE, View};
use crate::realm::Wish;
use crate::rules::RoomKind;
use std::sync::{Arc, Mutex, OnceLock};

pub fn letter_regions(cv: &mut Img, origin: (i32, i32)) -> Vec<(i32, i32, i32, i32)> {
    let mut taken = Vec::new();
    for (name, (tx, ty)) in regions() {
        let text = name.to_uppercase();
        let w = super::ink::text_width(&text);
        let (x, y) = (tx * TILE + TILE / 2 - origin.0 - w / 2, ty * TILE + 4 - origin.1);
        // A region's name is lettered whole or not at all: a name cut at the view's edge
        // ("HE HIGHLANDS") reads as clutter, not as a place (11-21 playback of a first session).
        if x - 12 < 0 || y - 2 < 0 || x + w + 12 > cv.w || y + 9 > cv.h {
            continue;
        }
        cv.line(x - 11, y + 3, x - 4, y + 3, 'G');
        cv.line(x + w + 3, y + 3, x + w + 10, y + 3, 'G');
        cv.text(x, y, &text, 'h');
        taken.push((x - 12, y - 2, w + 24, 11));
    }
    taken
}

pub fn landscape(scene: &Scene, view: View) -> Img {
    let geo = geography(&scene.wishes);
    let mut cv = super::render_landscape(scene, view, &geo);
    paint_worldlines(&mut cv, scene, view);
    paint_sites(&mut cv, &geo, view);
    cv
}

/// World-map rails: the same sleeper-and-stringer look the caves draw,
/// painted on the ground between places. Sleepers across the line's run,
/// stringers along it; a blinking frame marks the tile a line is being
/// walked onto.
fn paint_worldlines(cv: &mut Img, scene: &Scene, view: View) {
    for l in &scene.worldlines {
        let n = l.cells.len();
        for i in 0..n {
            let (x, y) = l.cell(i);
            let (ox, oy) = (x * TILE - view.x, y * TILE - view.y);
            if ox < -TILE || oy < -TILE || ox > view.w + TILE || oy > view.h + TILE {
                continue;
            }
            let (across, up) = l.runs(i);
            if across {
                for sx in [2, 6, 10] {
                    cv.put(ox + sx, oy + 2, '#');
                    cv.put(ox + sx, oy + 7, '#');
                }
            }
            if up {
                for sy in [2, 7] {
                    cv.put(ox + 2, oy + sy, '#');
                    cv.put(ox + 7, oy + sy, '#');
                }
            }
        }
    }
    for &(mx, my) in &scene.mouths {
        let (ox, oy) = (i32::from(mx) * TILE - view.x, i32::from(my) * TILE - view.y);
        if ox < -TILE || oy < -TILE || ox > view.w + TILE || oy > view.h + TILE {
            continue;
        }
        cv.frame(ox, oy, TILE, TILE, ':');
    }
}

fn paint_sites(cv: &mut Img, geo: &Geography, view: View) {
    if let Some(smithy) = geo.sites.iter().find(|s| s.room == RoomKind::Smithy) {
        let (x, y) = (smithy.stand.0 * TILE - 20 - view.x, smithy.stand.1 * TILE + 2 - view.y);
        cv.stamp(&super::landmarks::anvil(), x, y);
        cv.stamp(&super::kit::smoke(4), x - 2, y - 22);
    }
    for (i, site) in geo.sites.iter().enumerate() {
        if let Some(l) = site.lot {
            if !view.touches(l.tx * TILE, l.ty * TILE, 4 * TILE, 4 * TILE) {
                continue;
            }
            let building = building(site, i);
            cv.stamp(
                &building,
                l.tx * TILE + (4 * TILE - building.w) / 2 - view.x,
                (l.ty + l.th) * TILE - building.h - view.y,
            );
        }
    }
}

fn building(site: &Site, i: usize) -> std::sync::Arc<Img> {
    type Cache = std::sync::Mutex<std::collections::HashMap<(u32, usize), std::sync::Arc<Img>>>;
    static CACHE: std::sync::OnceLock<Cache> = std::sync::OnceLock::new();
    let key = (site.room as u32, i);
    let cache = CACHE.get_or_init(Default::default);
    if let Some(hit) = cache.lock().ok().and_then(|c| c.get(&key).cloned()) {
        return hit;
    }
    let im = std::sync::Arc::new(draw_building(site, i));
    if let Ok(mut c) = cache.lock() {
        c.insert(key, std::sync::Arc::clone(&im));
    }
    im
}

fn draw_building(site: &Site, i: usize) -> Img {
    use super::kit::{self, House, Roof, Wall};
    let building = if let Some(landmark) = super::landmarks::landmark(site.room) {
        landmark
    } else {
        match site.room {
            RoomKind::Ranch => super::arena::ranch::landmark(),
            RoomKind::LandOffice => super::arena::holdings::land_office_building(),
            RoomKind::RealmHall => super::landmarks::lantern_hall(),
            _ => super::light::at_dusk(&kit::house(&House {
                w: 48,
                h: 40,
                roof_h: 17,
                wall: if i % 2 == 0 { Wall::Stone } else { Wall::Timber },
                roof: if i % 3 == 0 { Roof::Slate } else { Roof::Tile },
                door_glow: false,
                windows: 2,
                lit: false,
                chimney: true,
            })),
        }
    };
    let k = ((building.w + 63) / 64).max((building.h + 47) / 48).max(1);
    if k > 1 {
        let mut small = Img::new(building.w / k, building.h / k);
        for y in 0..small.h {
            for x in 0..small.w {
                if let Some(c) = building.get(x * k, y * k) {
                    small.set(x, y, c);
                }
            }
        }
        small
    } else {
        building
    }
}

pub fn roof(geo: &Geography, i: usize) -> Option<i32> {
    geo.roofs
        .get_or_init(|| {
            geo.sites
                .iter()
                .enumerate()
                .map(|(i, site)| site.lot.map(|l| (l.ty + l.th) * TILE - building(site, i).h))
                .collect()
        })
        .get(i)
        .copied()
        .flatten()
}

struct Atlas {
    image: Arc<Img>,
    ranks: Arc<Vec<u32>>,
}

fn atlas_data(wishes: &[Wish]) -> Arc<Atlas> {
    type Cache = Mutex<Option<(Vec<Wish>, Arc<Atlas>)>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let mut cache = CACHE
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some((old, atlas)) = &*cache
        && old == wishes
    {
        return atlas.clone();
    }
    let mut scene = Scene::resting();
    scene.tier = 8;
    // In full light: the atlas is the realm's own colours, and the weather
    // and the year are laid over each frame by `ambient::grade` from the
    // run's air. Baked at 0.84 it was dimmed one whole step everywhere
    // (`light::step_count`: 0.64, always over the seam), a permanent dusk
    // that also folded the meadow's flowers into their neighbours' inks.
    scene.ambient = 1.0;
    scene.delve_lit = true;
    scene.knight.x = -1000.0;
    scene.knight.y = -1000.0;
    scene.wishes = Arc::new(wishes.to_vec());
    let img = landscape(&scene, View::realm());
    let ranks = (0..img.h)
        .flat_map(|y| {
            let img = &img;
            (0..img.w).map(move |x| {
                let c = img.get(x, y).unwrap_or(super::ink::BLACK);
                299 * u32::from(c[0])
                    + 587 * u32::from(c[1])
                    + 114 * u32::from(c[2])
                    + if super::ink::is_signal(c) {
                        1_000_000
                    } else {
                        0
                    }
            })
        })
        .collect();
    let atlas = Arc::new(Atlas {
        image: Arc::new(img),
        ranks: Arc::new(ranks),
    });
    *cache = Some((wishes.to_vec(), atlas.clone()));
    atlas
}

pub fn atlas(wishes: &[Wish]) -> Arc<Img> {
    atlas_data(wishes).image.clone()
}

pub fn atlas_ranks(wishes: &[Wish]) -> Arc<Vec<u32>> {
    atlas_data(wishes).ranks.clone()
}
