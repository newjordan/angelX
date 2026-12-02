//! The realm's other caves on the kingdom's map: each staked mouth, a word
//! over the one a knight stands by, the prospector's needle over a knight
//! standing still, and the ring that fills while E is held to stake a mouth.
use super::cave_seat::stamp_mouth;
use crate::ink::{self, Img};
use crate::rules::Run;
use crate::rules::caves::sites::{self, POINTS, STAKE_HOLD};

const TILE: i32 = 16;

/// Track laid on the world map: sleepers and stringers on the ground
/// between places, the same look the cave's own hand lines wear, and the
/// cart on a line whose rails are whole. The kingdom's book paints them
/// all; the cave's per-layer book never reaches the map.
fn paint_worldlines(over: &mut Img, run: &Run, origin: (i32, i32)) {
    let laying = run.home.world_laying.values().next().copied();
    for l in &run.home.worldlines {
        let n = l.cells.len();
        for i in 0..n {
            let (x, y) = l.cell(i);
            let (ox, oy) = (x * TILE - origin.0, y * TILE - origin.1);
            let (across, up) = l.runs(i);
            if across {
                for sx in [3, 8, 13] {
                    over.put(ox + sx, oy + 3, 'r');
                    over.put(ox + sx, oy + 12, 'r');
                }
                over.put(ox + 1, oy + 7, 'n');
                over.put(ox + 14, oy + 7, 'n');
            }
            if up {
                for sy in [3, 8, 13] {
                    over.put(ox + 3, oy + sy, 'r');
                    over.put(ox + 12, oy + sy, 'r');
                }
                over.put(ox + 7, oy + 1, 'n');
                over.put(ox + 7, oy + 14, 'n');
            }
        }
        if laying.is_some_and(|c| c == *l.cells.first().expect("a line has a start")) {
            let (x, y) = l.cell(n - 1);
            if (run.tick as u32 / 6) % 2 == 0 {
                over.frame(x * TILE - 1 - origin.0, y * TILE - 1 - origin.1, TILE + 2, TILE + 2, 'T');
            }
        }
        if l.cells.len() >= 2 {
            let (px, py) = l.cart_px();
            over.put(px * TILE - origin.0 + 8, py * TILE - origin.1 + 8, if l.ride.is_some() { 'Q' } else { 'o' });
        }
    }
}

pub(crate) fn paint(over: &mut Img, run: &Run, origin: (i32, i32), focus: Option<u32>) {
    paint_worldlines(over, run, origin);
    let tick = run.tick as u32;
    let open = run.home.strata.mouth;
    {
        let m = sites::home_mouth_tile();
        let (left, top) = (i32::from(m.0) * TILE - 8 - origin.0, i32::from(m.1) * TILE - 9 - origin.1);
        stamp_mouth(over, left, top, 1);
        if open.is_none() {
            let ch = if (tick / 7) % 2 == 0 { '5' } else { '@' };
            over.put(left + 16, top + 2, ch);
        }
    }
    for (mouth, _) in run.cave_mouths() {
        let Some(m) = mouth else { continue };
        let (left, top) = (i32::from(m.0) * TILE - 8 - origin.0, i32::from(m.1) * TILE - 9 - origin.1);
        stamp_mouth(over, left, top, 1);
        if Some(m) == open {
            let ch = if (tick / 7) % 2 == 0 { '5' } else { '@' };
            over.put(left + 16, top + 2, ch);
        }
    }
    let Some(id) = focus.or_else(|| run.players.keys().next().copied()) else { return };
    let Some(hero) = run.players.get(&id) else { return };
    let tile = ((hero.x / crate::rules::TILE_UNITS) as i32, (hero.y / crate::rules::TILE_UNITS) as i32);
    let (hx, hy) = (tile.0 * TILE + 8 - origin.0, tile.1 * TILE - origin.1);
    let near = |m: &(i16, i16)| (i32::from(m.0) - tile.0).abs() <= 2 && (i32::from(m.1) - tile.1).abs() <= 1;
    if near(&sites::home_mouth_tile()) {
        let own = if run.home.strata.mouth.is_none() { Some(&run.home.strata) } else { run.home.strata.elsewhere.iter().find(|k| k.mouth.is_none()).map(|k| &k.strata) };
        let deepest = own.map_or(0, |s| s.deepest);
        let word = match deepest {
            _ if open.is_some() => "THE CAVES [E]".to_string(),
            0 => "THE CAVES [E]".to_string(),
            d => format!("THE CAVES · L{d} [E]"),
        };
        label(over, hx, hy - 26, &word, 'h');
        let held = run.caves.mouth_stand.get(&id).copied().unwrap_or(0);
        if held > 0 && !run.caves.mouth_left.contains(&id) {
            let full = crate::rules::home::DESCEND_HOLD;
            let w = 40;
            over.rect(hx - w / 2 - 1, hy - 19, w + 2, 6, 'k');
            over.rect(hx - w / 2, hy - 18, (held.min(full) as i32) * w / full as i32, 4, '5');
        }
        return;
    }
    let by = run.cave_mouths().into_iter().filter_map(|(m, _)| m).find(near);
    if let Some(m) = by {
        let name = run.seed_of_mouth(m).map_or_else(|| "CAVE".to_string(), sites::cave_name);
        let word = format!("{name} [E]");
        label(over, hx, hy - 26, &word, 'h');
        return;
    }
    let held = run.stake_held(id);
    if held > 0 {
        let tile16 = (tile.0 as i16, tile.1 as i16);
        match run.stake_refused(tile16) {
            Some(why) => label(over, hx, hy - 26, &why, '7'),
            None => {
                let w = 40;
                over.rect(hx - w / 2 - 1, hy - 21, w + 2, 6, 'k');
                over.rect(hx - w / 2, hy - 20, (held.min(STAKE_HOLD) as i32) * w / STAKE_HOLD as i32, 4, 'o');
                label(over, hx, hy - 32, "STAKING A MOUTH", 'T');
            }
        }
        return;
    }
    if run.home.strata.deepest == 0 && run.home.strata.elsewhere.is_empty() {
        return;
    }
    // Only show the prospector's needle while standing still so it doesn't
    // clutter the screen while running around the kingdom.
    if hero.stride > 0.05 {
        return;
    }
    let Some(r) = sites::needle(run.world_seed(), tile) else { return };
    let word = match (r.rich, r.toward) {
        (n, _) if n > 0 => format!("{} BELOW · HOLD E", r.what.name().to_ascii_uppercase()),
        (_, Some(p)) => format!("{} {} · {}", r.what.name().to_ascii_uppercase(), POINTS[usize::from(p)], r.far),
        (_, None) => r.what.name().to_ascii_uppercase(),
    };
    let shake = if r.far < 20 && (tick / 3) % 2 == 0 { 1 } else { 0 };
    label(over, hx + shake, hy - 26, &word, if r.rich > 0 { '5' } else { 'J' });
}

fn label(im: &mut Img, x: i32, y: i32, word: &str, ch: char) {
    let w = ink::text_width(word);
    let left = (x - w / 2).clamp(2, (im.w - w - 2).max(2));
    for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
        im.text(left + dx, y + dy, word, 'k');
    }
    im.text(left, y, word, ch);
}
