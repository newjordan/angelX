//! A seat's view inside the living cave: the ground under the lamps, rock
//! breaking, the knights, the lamp that leads out, and the cave's own corner
//! of the screen (stone carried, magic left). Also the cave's mouth as it
//! stands in a room, and the warm-up that makes the first frame inside cheap.
//!
//! Everything here is drawn from the host's snapshot, so a guest's screen
//! shows what the host's does.

use std::cell::{Cell, RefCell};
use std::hash::{Hash, Hasher};

use super::cave_fx;
use super::cave_paint::{self, region_of, Lamp};
use super::kit::hero::{self, Dress, Held, View};
use crate::ink::{self, Img};
use crate::rules::caves::world::{
    Cave, Footwear, BLAST_COST, CELL, FLUID_ACID, MAGIC_MAX, NATIVE_H, NATIVE_W,
};
use crate::rules::caves::{self, Field, Seat};
use crate::rules::Run;

fn feet(seat: &Seat) -> (i32, i32) {
    let cx = (seat.fx / crate::rules::TILE_UNITS).floor() as i32;
    let cy = (seat.fy / crate::rules::TILE_UNITS).floor() as i32;
    if (cx - i32::from(seat.x)).abs() > 1 || (cy - i32::from(seat.y)).abs() > 1 {
        let (px, py) = cave_paint::cell_px(i32::from(seat.x), i32::from(seat.y));
        let (sx, sy) = seat.stride();
        return (px + sx, py + sy);
    }
    let scale = CELL as f32 / crate::rules::TILE_UNITS;
    ((seat.fx * scale).round() as i32, (seat.fy * scale).round() as i32)
}

fn lamp_of(seat: &Seat) -> Lamp {
    let (x, y) = feet(seat);
    Lamp { px: (x, y + 2), cell: (i32::from(seat.x), i32::from(seat.y)), small: false }
}

pub fn cave_seat_frame(run: &Run, focus: u32, w: i32, h: i32) -> Img {
    thread_local! {
        static LAST: RefCell<Option<(u64, Img)>> = const { RefCell::new(None) };
    }
    let key = frame_key(run, focus, w, h);
    if let Some(hit) = LAST.with(|slot| slot.borrow().as_ref().and_then(|(k, im)| (*k == key).then(|| im.copy()))) {
        return hit;
    }
    let im = fit(paint_seat(run, focus), w, h);
    LAST.with(|slot| *slot.borrow_mut() = Some((key, im.copy())));
    im
}

fn frame_key(run: &Run, focus: u32, w: i32, h: i32) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let field = run.caves.field_of(focus);
    (run.tick, focus, w, h, run.caves.seed, run.caves.fingerprint(), field.depth).hash(&mut hasher);
    for (id, seat) in &field.seats {
        let (fx, fy) = feet(seat);
        (id, seat.x, seat.y, fx, fy, seat.face, seat.cool, seat.dash, seat.magic, seat.stone).hash(&mut hasher);
    }
    for (id, hero) in &run.players {
        (id, hero.class.as_deref(), hero.knight.as_deref(), hero.deck.len(), hero.set_aside.len()).hash(&mut hasher);
    }
    field.bursts.len().hash(&mut hasher);
    run.notices.hash(&mut hasher);
    run.seat_notices.hash(&mut hasher);
    hasher.finish()
}

fn fit(im: Img, w: i32, h: i32) -> Img {
    if w == im.w && h == im.h {
        return im;
    }
    let mut out = Img::black(w.max(0), h.max(0));
    if w <= 0 || h <= 0 {
        return out;
    }
    let (num, den) = if w >= im.w && h >= im.h {
        ((w / im.w).min(h / im.h), 1)
    } else if w * im.h <= h * im.w {
        (w, im.w)
    } else {
        (h, im.h)
    };
    let (tw, th) = (im.w * num / den, im.h * num / den);
    let (ox, oy) = ((w - tw) / 2, (h - th) / 2);
    for y in 0..th {
        for x in 0..tw {
            if let Some(c) = im.get(x * den / num, y * den / num) {
                out.set(ox + x, oy + y, c);
            }
        }
    }
    out
}

pub(crate) fn paint_seat(run: &Run, focus: u32) -> Img {
    let field = run.caves.field_of(focus);
    let Some(own) = field.seats.get(&focus) else {
        return Img::black(NATIVE_W, NATIVE_H);
    };
    let top = field.depth == 0;
    let staked = run.home.strata.mouth.and_then(|m| run.seed_of_mouth(m));
    let _layer = match (field.stratum(), staked) {
        (None, Some(seed)) => cave_paint::paint_look(caves::sites::cave_look(seed)),
        (deep, _) => cave_paint::paint_layer(deep),
    };
    let ground = field.ground();
    let tick = run.tick as u32;
    let mut cave = field.view_live();
    #[cfg(feature = "testing")]
    cave_paint::apply_paint_over(&mut cave);
    let knock_mask = field.knock_mask();
    if let Some(mask) = &knock_mask {
        super::cave_knock::darken(&mut cave, mask);
    }
    let cam = shaken(cave_paint::camera(feet(own)), field, own, tick);
    let exit = ground.way_up();
    let shaft = ground.way_down();
    let mut lamps = vec![lamp_of(own)];
    lamps.extend(field.seats.iter().filter(|(id, _)| **id != focus).map(|(_, seat)| lamp_of(seat)));
    let stratum = field.stratum();
    if super::cave_hazards::dark_here(run, stratum.as_deref()) {
        for lamp in &mut lamps {
            lamp.small = true;
        }
    }
    lamps.push(Lamp { px: (exit.0 * CELL + CELL / 2, exit.1 * CELL), cell: exit, small: true });
    let open_below = field.depth < caves::strata::DEEPEST && field.depth + 1 <= run.caves.sunk.max(1);
    if open_below {
        lamps.push(Lamp { px: (shaft.0 * CELL + CELL / 2, shaft.1 * CELL + CELL / 2), cell: shaft, small: true });
    }
    let light = cave_paint::light_field(&cave, &lamps, cam);
    let memory = cave.seed;
    cave_paint::remember(&mut cave, &light, memory, tick);
    if let Some(mask) = &knock_mask {
        super::cave_knock::unsee(&mut cave, mask);
    }

    let (heads, sunk) = if top { mine_heads(run) } else { heads_below(run, field) };
    let mut im = cave_paint::paint(&cave, cam, &light, tick, &heads, sunk);
    if !cave_paint::pools_flat() {
        stamp_materials(&mut im, &cave, cam, tick, false);
    }
    for burst in &field.bursts {
        if tick < burst.at {
            continue;
        }
        let (bx, by) = (i32::from(burst.x), i32::from(burst.y));
        let drawn = cave_paint::cell_drawn(&cave, (bx, by), cam);
        if north_digger(field, (bx, by)).is_some()
            && (burst.kind == caves::BURST_CRUMBLE || burst.kind == caves::BURST_CHIP)
        {
            continue;
        }
        let (below, lead) = match (drawn.face.is_some(), burst.kind) {
            (true, caves::BURST_CHIP) => (CELL + 6, 0),
            (true, _) => (CELL + cave_paint::FACE_PX, 0),
            (false, caves::BURST_CHIP) => (CELL - 2, 0),
            (false, caves::BURST_CRUMBLE) => (CELL + 8, 9),
            (false, _) => (CELL, 0),
        };
        let at = (drawn.top.x + CELL / 2, drawn.top.y + below);
        cave_fx::stamp(&mut im, burst, region_of(bx, by).0, tick + lead, at);
    }
    for seat in field.seats.values() {
        if let Some((cell, dir, age)) = seat.skid() {
            let at = if cell == (i32::from(seat.x), i32::from(seat.y)) { feet(seat) } else { cave_paint::cell_px(cell.0, cell.1) };
            cave_paint::paint_skid(&mut im, &light, cam, (at.0, at.1 + 2), dir, age);
        }
    }
    if top {
        paint_boots(run, &mut im, cam);
    }
    let shaft_px = (shaft.0 * CELL + CELL / 2, shaft.1 * CELL + CELL / 2);
    let shaft_lit = cave.at(shaft.0, shaft.1).is_some_and(|c| c.seen());
    if shaft_lit {
        let below = field.depth + 1;
        let lift = caves::haulage::lift_at(&run.home.strata.lifts, run.home.strata.engine, below);
        let working = run.home.strata.landings.get(&below).is_some_and(|l| !l.is_empty());
        stamp_shaft(&mut im, (shaft_px.0 - cam.0, shaft_px.1 - cam.1), open_below, field.sinking, tick, lift, working);
    }
    if !top {
        stamp_tracks(&mut im, run, field, &cave, &light, cam, tick);
        stamp_rides(&mut im, run, field, focus, cam, tick);
        stamp_cache(&mut im, run, field, &cave, cam, tick);
        stamp_nuggets(&mut im, field, &cave, cam, tick);
        super::cave_hazards::stamp_wet(&mut im, run, field, &light, cam, tick);
        super::cave_hazards::stamp_props(&mut im, run, field, &light, cam);
        if let Some(st) = stratum.as_deref() {
            super::cave_hazards::stamp_pump(&mut im, run, field, st, cam, tick);
        }
    }

    if top {
        let bench = caves::bench_cell(field.seed);
        if cave.at(bench.0, bench.1).is_some_and(|c| c.seen()) {
            let pic = super::cave_props::bench(((tick / 9) % 2) as usize);
            let (bx, by) = (bench.0 * CELL + CELL / 2, (bench.1 + 1) * CELL);
            im.stamp(&pic, bx - cam.0 - pic.w / 2, by - cam.1 - pic.h + 3);
            let near = (i32::from(own.x) - bench.0).abs().max((i32::from(own.y) - bench.1).abs());
            if (2..=10).contains(&near) {
                label(&mut im, bx - cam.0, by - cam.1 - pic.h - 6, "KIT", 'h');
            }
        }
    }
    if !top {
        super::cave_knock::stamp_handlines(&mut im, &run.home.strata.handlines, field.depth, field.laying.get(&focus).copied(), cam, tick);
        super::cave_knock::stamp_elevators(&mut im, &run.home.strata.elevators, field.depth, Some((i32::from(own.x), i32::from(own.y))), cam, tick);
    }
    if let Some(cage) = field.cage.as_ref() {
        super::cave_knock::stamp_cage(&mut im, cage, Some((i32::from(own.x), i32::from(own.y))), cam, tick);
    }
    if let (Some(k), Some(mask)) = (field.knock.as_ref(), knock_mask.as_ref()) {
        super::cave_knock::stamp_mouths(&mut im, k, &cave, cam, tick);
        super::cave_knock::stamp_ghost(&mut im, field, k, mask, focus, cam, tick);
        super::cave_knock::stamp_rails(&mut im, k, cam);
        super::cave_knock::stamp_chests(&mut im, k, Some((i32::from(own.x), i32::from(own.y))), cam, tick);
        super::cave_knock::stamp_knockers(&mut im, k, cam, tick);
    }
    let exit_px = (exit.0 * CELL + CELL / 2, (exit.1 + 1) * CELL);
    let mut standing: Vec<(i32, Option<(&u32, &Seat)>)> = vec![(exit_px.1, None)];
    standing.extend(field.seats.iter().map(|(id, seat)| (feet(seat).1 + CELL / 2, Some((id, seat)))));
    standing.sort_by_key(|(y, who)| (*y, who.map(|(id, _)| *id)));
    if (i32::from(own.x) - exit.0).abs() + (i32::from(own.y) - exit.1).abs() <= 14 {
        let word = if top { "OUT" } else { "UP" };
        label(&mut im, exit_px.0 - cam.0, exit_px.1 - cam.1 - 25, word, 'h');
        if top && let Some((line, ink)) = pithead_word(run) {
            label(&mut im, exit_px.0 - cam.0, exit_px.1 - cam.1 - 35, &line, ink);
        }
    }
    let near_shaft = (i32::from(own.x) - shaft.0).abs() + (i32::from(own.y) - shaft.1).abs();
    if shaft_lit && near_shaft <= 14 {
        let word = shaft_word(field, run.caves.sunk, own);
        label(&mut im, shaft_px.0 - cam.0, shaft_px.1 - cam.1 - 16, &word, if open_below { 'h' } else { '4' });
    }
    if run.home.strata.deepest <= field.depth && field.knock.is_none() {
        way_mark(&mut im, (feet(own).0 - cam.0, feet(own).1 - cam.1), (shaft_px.0 - cam.0, shaft_px.1 - cam.1));
    }
    let digs: Vec<(i32, i32)> = field
        .seats
        .values()
        .filter(|seat| seat.face == 3)
        .map(|seat| (i32::from(seat.x), i32::from(seat.y) - 1))
        .collect();
    stamp_north_rubble(&mut im, field, &cave, cam, tick);
    let plates = seat_plates(run, field, tick);
    for (_, who) in &standing {
        match who {
            None if top => stamp_way_out(&mut im, (exit_px.0 - cam.0, exit_px.1 - cam.1)),
            None => stamp_ladder(&mut im, (exit_px.0 - cam.0, exit_px.1 - cam.1)),
            Some((id, seat)) => {
                let (fx, fy) = feet(seat);
                stamp_knight(&mut im, &plates, **id, (fx - cam.0, fy - cam.1));
            }
        }
    }
    let inks = knight_inks(&plates, field, cam);
    cave_paint::paint_north_cracks(&mut im, &cave, cam, &digs, &inks);
    stamp_north_chips(&mut im, field, cam, tick, &plates);
    stamp_north_breaks(&mut im, field, &cave, cam, tick, &inks);
    if !top {
        super::cave_knock::stamp_line_carts(&mut im, &run.home.strata.handlines, field.depth, cam, tick);
    }
    if let Some(k) = field.knock.as_ref() {
        super::cave_knock::stamp_carts(&mut im, k, cam, tick);
        super::cave_knock::stamp_bolts(&mut im, k, cam, tick);
    }
    for (id, seat) in &field.seats {
        let apart = (i32::from(seat.x) - i32::from(own.x)).abs() + (i32::from(seat.y) - i32::from(own.y)).abs();
        if *id != focus && apart > 3 {
            let name = run.players.get(id).map(|h| h.shown_name().to_uppercase()).unwrap_or_default();
            let (fx, fy) = feet(seat);
            let cloth = super::arena::seat_colours(run, *id).iter().find(|(from, _)| *from == '7').map_or('7', |(_, to)| *to);
            label(&mut im, fx - cam.0, fy - cam.1 - 23, &name, cloth);
        }
    }
    if !cave_paint::pools_flat() {
        stamp_materials(&mut im, &cave, cam, tick, true);
    }
    if top {
        mine_prompt(run, focus, &mut im, cam);
    } else {
        stamp_piles(&mut im, run, field, cam, tick);
        if field.knock.as_ref().is_none_or(|k| k.owed() == 0) {
            prompt_below(run, field, focus, &mut im, cam);
        }
    }

    if !top {
        super::cave_hazards::stamp_gas(&mut im, field, &light, cam, tick);
    }
    if let Some(g) = field.gauge_of(focus) {
        let (fx, fy) = feet(own);
        draw_gauge(&mut im, g, (fx - cam.0, fy - cam.1 - 40), tick);
    }
    draw_pack(&mut im, own);
    if top && near_shaft <= 4 && !run.home.strata.heads.is_empty() {
        draw_ledger(&mut im, run);
    }
    if !top && field.knock.is_none() && field.cage.is_none() && caves::mines::chebyshev((i32::from(own.x), i32::from(own.y)), ground.way_up()) <= 3 {
        let w = 128;
        let _ = w;
        super::cave_core::draw_orbit(&mut im, run, NATIVE_W - 130, 36, field.depth, tick);
    }
    if !top {
        super::cave_charges::draw_charges(&mut im, run, field, own, focus, cam, tick);
    }
    let name = staked.map_or_else(|| "LIVING CAVE".to_string(), caves::sites::cave_name);
    draw_depth(&mut im, field, run.caves.sunk, &name);
    let orbit = !top && caves::mines::chebyshev((i32::from(own.x), i32::from(own.y)), ground.way_up()) <= 3;
    let ledger = top && near_shaft <= 4 && !run.home.strata.heads.is_empty();
    if !orbit && !ledger && !(top && run.at_bench(focus)) {
        let others: Vec<(i32, i32)> = field.seats.iter().filter(|(id, _)| **id != focus).map(|(_, s)| (i32::from(s.x), i32::from(s.y))).collect();
        let heads: Vec<(i32, i32)> = run.home.strata.heads.iter().filter(|h| h.layer == field.depth).map(|h| (i32::from(h.front.0), i32::from(h.front.1))).collect();
        let w = crate::rules::caves::world::MAP_W;
        let lit = super::cave_paint::seen_ring(memory, |ring, _| ring.get((shaft.1 * w + shaft.0) as usize).is_some_and(|&r| r != 0)).unwrap_or(false);
        let down = (field.depth < caves::strata::DEEPEST && lit).then_some(shaft);
        let caption = if top { name.clone() } else { format!("LAYER {}", field.depth) };
        let marks = super::cave_map::Marks { own: (i32::from(own.x), i32::from(own.y)), others: &others, heads: &heads, up: exit, down, caption: &caption };
        super::cave_map::paint(&mut im, memory, &marks, (NATIVE_W - super::cave_map::SIZE.0 - 5, 5), tick);
    }
    if !(top && run.at_bench(focus)) {
        draw_contract(&mut im, run);
    }
    draw_strike(&mut im, run, focus);
    if let Some(k) = field.knock.as_ref() {
        super::cave_knock::draw_bitten(&mut im, k, focus, tick);
        if let Some(mask) = knock_mask.as_ref() {
            super::cave_knock::draw_cards(&mut im, k, field, mask, focus, tick);
        }
    }
    if let Some(st) = stratum.as_deref() {
        super::cave_hazards::draw_hazard_tags(&mut im, run, st);
    }
    if top && run.at_bench(focus) {
        draw_bench_card(&mut im, run, focus);
    }
    let mut lines: Vec<(String, char)> = Vec::new();
    for line in run.notices.iter().filter(|s| cave_notice(s)).take(2) {
        lines.extend(wrap_notice(line, NATIVE_W - 16).into_iter().map(|l| (l, '9')));
    }
    for (id, line) in &run.seat_notices {
        if (*id == focus || *id == 0) && cave_notice(line) {
            lines.extend(wrap_notice(line, NATIVE_W - 16).into_iter().map(|l| (l, '4')));
        }
    }
    lines.truncate(3);
    let mut under = if run.home.strata.strike.is_some() { 17 } else { 4 };
    if !lines.is_empty() {
        let board = super::arena::notice_board(&lines);
        under = under.max(4 + board.h + 2);
        im.stamp(&board, 4, 4);
    }
    if let Some(k) = field.knock.as_ref() {
        super::cave_knock::draw_plate(&mut im, k, focus, tick, under);
    }
    im
}

fn label(im: &mut Img, x: i32, y: i32, word: &str, ch: char) {
    let w = ink::text_width(word);
    let left = (x - w / 2).clamp(2, (NATIVE_W - w - 2).max(2));
    for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
        im.text(left + dx, y + dy, word, 'k');
    }
    im.text(left, y, word, ch);
}

fn way_mark(im: &mut Img, from: (i32, i32), to: (i32, i32)) {
    let (mx, my) = (18, 28);
    if (mx..NATIVE_W - mx).contains(&to.0) && (my..NATIVE_H - my).contains(&to.1) {
        return;
    }
    let (dx, dy) = ((to.0 - from.0) as f32, (to.1 - from.1) as f32);
    let len = dx.hypot(dy);
    if len < 1.0 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    let fit = |d: f32, from: i32, lo: i32, hi: i32| if d > 0.0 { (hi - from) as f32 / d } else if d < 0.0 { (lo - from) as f32 / d } else { f32::INFINITY };
    let t = fit(ux, from.0, mx, NATIVE_W - mx).min(fit(uy, from.1, my, NATIVE_H - my)).max(0.0);
    let (x, y) = (from.0 + (ux * t) as i32, from.1 + (uy * t) as i32);
    for (ch, grow) in [('k', 1.2), ('4', 0.0)] {
        for py in -6..=6 {
            for px in -6..=6 {
                let along = px as f32 * ux + py as f32 * uy;
                let across = (py as f32 * ux - px as f32 * uy).abs();
                if (-3.5 - grow..=4.0 + grow).contains(&along) && across <= (4.0 + grow - along) * 0.6 + grow * 0.5 {
                    im.put(x + px, y + py, ch);
                }
            }
        }
    }
    let below = if y < NATIVE_H / 2 { 10 } else { -16 };
    label(im, x - (ux * 8.0) as i32, y + below, "WAY DOWN", '4');
}

fn north_digger(field: &Field, wall: (i32, i32)) -> Option<(u32, &Seat)> {
    field.seats.iter().map(|(id, seat)| (*id, seat)).find(|(_, seat)| {
        seat.face == 3 && i32::from(seat.x) == wall.0 && i32::from(seat.y) == wall.1 + 1
    })
}

struct SeatPlate {
    id: u32,
    shown: Img,
    foot_x: i32,
    foot_y: i32,
    keep: Option<(Img, i32, i32)>,
}

fn seat_plates(run: &Run, field: &Field, tick: u32) -> Vec<SeatPlate> {
    field
        .seats
        .iter()
        .map(|(id, seat)| {
            let stepping = if seat.gliding() { slip_phase(tick) % 2 == 1 } else { seat.stepping() };
            let roll = seat.rolling();
            let (shown, foot_x, foot_y) =
                knight_plate_roll(run, *id, seat.face, stepping, roll, tool_of(run, seat, tick));
            let keep = (seat.face == 3).then(|| knight_plate_roll(run, *id, seat.face, stepping, roll, None));
            SeatPlate { id: *id, shown, foot_x, foot_y, keep }
        })
        .collect()
}

fn knight_inks(plates: &[SeatPlate], field: &Field, cam: (i32, i32)) -> impl Fn(i32, i32) -> bool {
    let sprites: Vec<(i32, i32, Img)> = plates
        .iter()
        .filter_map(|plate| {
            let seat = field.seats.get(&plate.id)?;
            let (fx, fy) = feet(seat);
            let mut rim = Img::new(plate.shown.w + 2, plate.shown.h + 2);
            rim.stamp(&plate.shown, 1, 1);
            rim.outline_outside('k');
            Some((fx - cam.0 - plate.foot_x - 1, fy - cam.1 - plate.foot_y - 1, rim))
        })
        .collect();
    move |sx, sy| sprites.iter().any(|(x, y, sprite)| sprite.get(sx - x, sy - y).is_some())
}

fn knight_sprite_rect(plates: &[SeatPlate], id: u32, at: (i32, i32)) -> Option<cave_paint::ScreenRect> {
    let plate = plates.iter().find(|plate| plate.id == id)?;
    let (keep, foot_x, foot_y) = plate.keep.as_ref()?;
    Some(cave_paint::ScreenRect { x: at.0 - foot_x, y: at.1 - foot_y, w: keep.w, h: keep.h })
}

fn stamp_north_rubble(im: &mut Img, field: &Field, cave: &Cave, cam: (i32, i32), tick: u32) {
    for burst in &field.bursts {
        if tick < burst.at || burst.kind != caves::BURST_CRUMBLE {
            continue;
        }
        let wall = (i32::from(burst.x), i32::from(burst.y));
        let Some(_) = north_digger(field, wall) else { continue };
        let Some((pivot, region)) = north_break_pivot(cave, cam, wall) else { continue };
        cave_fx::stamp_if(im, burst, region, tick, pivot, |_, _, dy| dy >= 0);
    }
}

fn stamp_north_chips(im: &mut Img, field: &Field, cam: (i32, i32), tick: u32, plates: &[SeatPlate]) {
    for burst in &field.bursts {
        if tick < burst.at || burst.kind != caves::BURST_CHIP {
            continue;
        }
        let wall = (i32::from(burst.x), i32::from(burst.y));
        let Some((id, seat)) = north_digger(field, wall) else { continue };
        let (fx, fy) = feet(seat);
        let Some(rect) = knight_sprite_rect(plates, id, (fx - cam.0, fy - cam.1)) else { continue };
        const HELMET: i32 = 4;
        let pivot = (rect.x + rect.w / 2, rect.y + HELMET);
        let mid0 = rect.x + (rect.w - 8) / 2;
        let mid1 = mid0 + 8;
        let region = region_of(wall.0, wall.1).0;
        let keep = |x: i32, y: i32, _dy: i32| {
            let over_middle = x >= mid0 && x < mid1 && y >= rect.y && y < rect.y + rect.h;
            !over_middle
        };
        let left = (mid0 - 2, pivot.1);
        let right = (mid1 + 2, pivot.1);
        cave_fx::stamp_if(im, burst, region, tick, left, keep);
        cave_fx::stamp_if(im, burst, region, tick, right, keep);
    }
}

fn north_break_pivot(cave: &Cave, cam: (i32, i32), wall: (i32, i32)) -> Option<((i32, i32), u8)> {
    let drawn = cave_paint::cell_drawn(cave, wall, cam);
    let face = drawn.face?;
    let pivot = (face.x + face.w / 2, face.y + face.h);
    Some((pivot, region_of(wall.0, wall.1).0))
}

fn stamp_north_breaks(
    im: &mut Img,
    field: &Field,
    cave: &Cave,
    cam: (i32, i32),
    tick: u32,
    inks: &dyn Fn(i32, i32) -> bool,
) {
    for burst in &field.bursts {
        if tick < burst.at || burst.kind != caves::BURST_CRUMBLE {
            continue;
        }
        let wall = (i32::from(burst.x), i32::from(burst.y));
        let Some(_) = north_digger(field, wall) else { continue };
        let drawn = cave_paint::cell_drawn(cave, wall, cam);
        let Some(face) = drawn.face else { continue };
        let pivot = (face.x + face.w / 2, face.y + face.h);
        let region = region_of(wall.0, wall.1).0;
        cave_fx::stamp_if(im, burst, region, tick, pivot, |x, y, dy| {
            if dy >= 0 {
                return false;
            }
            let stone = cave_paint::painted_stone(x + cam.0, y + cam.1);
            let on_wall = drawn.top.contains(x, y) || face.contains(x, y);
            on_wall && stone && !inks(x, y)
        });
    }
}

fn stamp_knight(im: &mut Img, plates: &[SeatPlate], id: u32, at: (i32, i32)) {
    let Some(plate) = plates.iter().find(|plate| plate.id == id) else { return };
    im.stamp(&Img::from_rows(SHADOW), at.0 - 7, at.1 - 1);
    im.stamp(&plate.shown, at.0 - plate.foot_x, at.1 - plate.foot_y);
}

fn tool_of(run: &Run, seat: &Seat, tick: u32) -> Option<Tool> {
    if seat.gliding() {
        return Some(Tool::Slip(slip_phase(tick)));
    }
    if let Some(age) = seat.swinging(tick) {
        if age < 5 {
            if seat.digging(tick).is_some() {
                let phase = if age < 2 { 0 } else if age < 3 { 1 } else { 2 };
                return Some(Tool::Dig(phase));
            }
            let _ = run;
            return Some(Tool::Cast);
        }
        return None;
    }
    if seat.stepping() {
        Some(Tool::Carry)
    } else {
        None
    }
}

enum Tool {
    Dig(u8),
    Cast,
    Carry,
    Slip(u8),
}

fn slip_phase(tick: u32) -> u8 {
    ((tick / 3) % 4) as u8
}

fn knight_plate(run: &Run, id: u32, face: u8, stepping: bool, tool: Option<Tool>) -> (Img, i32, i32) {
    knight_plate_roll(run, id, face, stepping, None, tool)
}

fn knight_plate_roll(run: &Run, id: u32, face: u8, stepping: bool, roll: Option<u8>, tool: Option<Tool>) -> (Img, i32, i32) {
    let Some(hero) = run.players.get(&id) else {
        return kit_plate(face, stepping, tick_step(run), tool);
    };
    let mut posed = posed(hero, face, stepping);
    if matches!(tool, Some(Tool::Cast)) {
        posed.sword = false;
        posed.swing = 0;
        posed.fire_cooldown = 0;
        posed.forged = None;
        posed.weapon = crate::rules::Weapon::Fists;
    }
    let (mut image, pivot) = super::arena::room_figure(run, id, &posed);
    if let Some(left) = roll {
        image = super::arena::knights::rolled_hero(&image, &posed, &run.book, u32::from(left));
    }
    let (mut sprite, mut foot_x, mut foot_y) = crop_feet(&image, pivot);
    if sprite.w <= 1 && sprite.h <= 1 && !opaque(&sprite) {
        return kit_plate(face, stepping, tick_step(run), tool);
    }
    if roll.is_none()
        && let Some(tool) = tool
    {
        let (held, ox, oy) = hold(&sprite, face, tool);
        sprite = held;
        foot_x += ox;
        foot_y += oy;
    }
    (sprite, foot_x, foot_y)
}

fn tick_step(run: &Run) -> u32 {
    run.tick as u32
}

fn kit_plate(face: u8, stepping: bool, tick: u32, tool: Option<Tool>) -> (Img, i32, i32) {
    let mut dress = Dress::WHOLE;
    dress.view = match face & 3 {
        3 => View::Away,
        1 | 2 => View::Across,
        _ => View::Toward,
    };
    dress.held = Held::Nothing;
    dress.step = if stepping { 1 + ((tick / 3) % 4) as u8 } else { 0 };
    let mut sprite = hero::draw(dress);
    if face & 3 == 1 {
        sprite = sprite.flip_h();
    }
    let (mut sprite, mut foot_x, mut foot_y) = crop_feet(&sprite, None);
    if let Some(tool) = tool {
        let (held, ox, oy) = hold(&sprite, face, tool);
        sprite = held;
        foot_x += ox;
        foot_y += oy;
    }
    (sprite, foot_x, foot_y)
}

fn posed(hero: &crate::rules::Hero, face: u8, stepping: bool) -> crate::rules::Hero {
    let mut hero = hero.clone();
    match face & 3 {
        1 => { hero.aim_x = -1.0; hero.aim_y = 0.0; }
        2 => { hero.aim_x = 1.0; hero.aim_y = 0.0; }
        3 => { hero.aim_x = 0.0; hero.aim_y = -1.0; }
        _ => { hero.aim_x = 0.0; hero.aim_y = 1.0; }
    }
    hero.stride = if stepping { 0.85 } else { 0.0 };
    hero.swing = 0;
    hero.sword = false;
    hero.fire_cooldown = 0;
    hero.shielding = false;
    hero
}

fn opaque(im: &Img) -> bool {
    (0..im.h).any(|y| (0..im.w).any(|x| im.get(x, y).is_some()))
}

fn opaque_box(im: &Img) -> Option<(i32, i32, i32, i32)> {
    let mut l = im.w;
    let mut t = im.h;
    let mut r = -1;
    let mut b = -1;
    for y in 0..im.h {
        for x in 0..im.w {
            if im.get(x, y).is_some() {
                l = l.min(x);
                t = t.min(y);
                r = r.max(x);
                b = b.max(y);
            }
        }
    }
    (r >= 0).then_some((l, t, r, b))
}

fn crop_feet(im: &Img, pivot: Option<[i32; 2]>) -> (Img, i32, i32) {
    let Some((l, t, r, b)) = opaque_box(im) else {
        return (Img::new(1, 1), 0, 0);
    };
    let mut out = Img::new(r - l + 1, b - t + 1);
    for y in t..=b {
        for x in l..=r {
            if let Some(c) = im.get(x, y) {
                out.set(x - l, y - t, c);
            }
        }
    }
    let (fx, fy) = match pivot {
        Some([px, py]) if py >= t && py <= b => (px.clamp(l, r) - l, py - t),
        _ => ((r - l) / 2, b - t),
    };
    (out, fx, fy)
}

const WOOD: [u8; 3] = [169, 118, 57];
const BLADE: [u8; 3] = [143, 163, 168];
const EDGE: [u8; 3] = [179, 194, 196];
const GLOVE: [u8; 3] = [232, 198, 164];

fn hold(fig: &Img, face: u8, tool: Tool) -> (Img, i32, i32) {
    let marks = match tool {
        Tool::Dig(phase) => shovel_marks(fig, face, phase),
        Tool::Carry => shovel_marks(fig, face, 3),
        Tool::Cast => cast_marks(fig, face),
        Tool::Slip(phase) => return slip(fig, phase),
    };
    paint_marks(fig, &marks)
}

fn slip(fig: &Img, phase: u8) -> (Img, i32, i32) {
    let Some((l, t, r, b)) = opaque_box(fig) else { return (fig.clone(), 0, 0) };
    let h = b - t + 1;
    let waist = t + h * 58 / 100;
    let rock = [1, 0, -1, 0][usize::from(phase & 3)];
    let mut body = Img::new(fig.w + 2, fig.h);
    for y in 0..fig.h {
        for x in 0..fig.w {
            if let Some(c) = fig.get(x, y) {
                body.set(x + 1 + if y < waist { rock } else { 0 }, y, c);
            }
        }
    }
    let core = (l..=r)
        .max_by_key(|&x| (t..waist).filter(|&y| fig.get(x, y).is_some()).count())
        .unwrap_or((l + r) / 2);
    let shoulder = (t + h * 40 / 100..waist).find(|&y| fig.get(core, y).is_some()).unwrap_or(t + h * 40 / 100);
    let edge = |step: i32| {
        let mut x = core;
        while fig.get(x + step, shoulder).is_some() && (x + step - core).abs() < 6 {
            x += step;
        }
        (x, fig.get(x, shoulder).unwrap_or(GLOVE))
    };
    let (left, right) = [(-1, 1), (0, 0), (1, -1), (-1, -1)][usize::from(phase & 3)];
    let mut marks = Vec::new();
    for (out, rise) in [(-1, left), (1, right)] {
        let (x0, ink) = edge(out);
        for k in 1..=4 {
            let c = if k == 4 { GLOVE } else { ink };
            marks.push((x0 + 1 + rock + out * k, shoulder + rise * k, c));
        }
    }
    let (out, ox, oy) = paint_marks(&body, &marks);
    (out, ox + 1, oy)
}

fn paint_marks(fig: &Img, marks: &[(i32, i32, [u8; 3])]) -> (Img, i32, i32) {
    if marks.is_empty() {
        return (fig.clone(), 0, 0);
    }
    let mut l = 0;
    let mut t = 0;
    let mut r = fig.w - 1;
    let mut b = fig.h - 1;
    for &(x, y, _) in marks {
        l = l.min(x);
        t = t.min(y);
        r = r.max(x);
        b = b.max(y);
    }
    let (ox, oy) = (-l.min(0), -t.min(0));
    let mut out = Img::new(r.max(fig.w - 1) - l.min(0) + 1, b.max(fig.h - 1) - t.min(0) + 1);
    out.stamp(fig, ox, oy);
    for &(x, y, c) in marks {
        out.set(x + ox, y + oy, c);
    }
    (out, ox, oy)
}

fn face_box(fig: &Img) -> Option<(i32, i32, i32, i32)> {
    let (l, t, r, b) = opaque_box(fig)?;
    let bottom = t + ((b - t + 1) * 32 / 100).max(1);
    Some((l, t, r, bottom.min(b)))
}

fn hand_of(fig: &Img, face: u8) -> (i32, i32) {
    let Some((l, t, r, b)) = opaque_box(fig) else { return (0, 0) };
    let y0 = t + (b - t + 1) * 42 / 100;
    let y1 = t + (b - t + 1) * 58 / 100;
    let aim_x = match face & 3 {
        1 => l + (r - l) / 6,
        2 => r - (r - l) / 6,
        _ => r - (r - l) / 4,
    };
    let aim_y = (y0 + y1) / 2;
    let mut best: Option<(i32, i32, i32)> = None;
    for y in y0..=y1 {
        for x in l..=r {
            if fig.get(x, y).is_none() {
                continue;
            }
            let near = (x - aim_x).abs() + (y - aim_y).abs();
            let solid = neighbors(fig, x, y);
            let score = solid * 8 - near;
            if best.map_or(true, |(_, _, s)| score > s) {
                best = Some((x, y, score));
            }
        }
    }
    best.map(|(x, y, _)| (x, y)).unwrap_or((aim_x, aim_y))
}

fn neighbors(fig: &Img, x: i32, y: i32) -> i32 {
    let mut n = 0;
    for dy in -1..=1 {
        for dx in -1..=1 {
            if (dx, dy) != (0, 0) && fig.get(x + dx, y + dy).is_some() {
                n += 1;
            }
        }
    }
    n
}

fn shovel_marks(fig: &Img, face: u8, phase: u8) -> Vec<(i32, i32, [u8; 3])> {
    let (hx, hy) = hand_of(fig, face);
    let offsets = match phase {
        0 => raise_offsets(face),
        1 => strike_offsets(face),
        2 => recover_offsets(face),
        _ => carry_offsets(face),
    };
    let (haft, blade) = clear_of_helmet(fig, face, (hx, hy), offsets);
    let mut marks = Vec::new();
    for (x, y) in haft {
        marks.push((x, y, WOOD));
    }
    let end = haft[5];
    let prev = haft[4];
    let dir = ((end.0 - prev.0).signum(), (end.1 - prev.1).signum());
    let base = (end.0 + dir.0, end.1 + dir.1);
    let _ = blade;
    for (along, across, lit) in spade(dir) {
        marks.push((base.0 + along, base.1 + across, if lit { EDGE } else { BLADE }));
    }
    marks
}

fn spade((dx, dy): (i32, i32)) -> Vec<(i32, i32, bool)> {
    if dx == 0 || dy == 0 {
        let (ux, uy) = (dx, dy);
        let (vx, vy) = (-uy, ux);
        let mut px = Vec::new();
        for u in 0..3 {
            for v in -1..=1 {
                px.push((u * ux + v * vx, u * uy + v * vy, v == 1 && u > 0));
            }
        }
        px.push((3 * ux, 3 * uy, true));
        px
    } else {
        vec![
            (0, 0, false),
            (dx, 0, false),
            (0, dy, false),
            (dx, dy, false),
            (2 * dx, dy, true),
            (dx, 2 * dy, false),
            (2 * dx, 2 * dy, true),
            (3 * dx, 3 * dy, true),
        ]
    }
}

fn carry_offsets(face: u8) -> [(i32, i32); 6] {
    match face & 3 {
        1 => six(1, -1),
        2 => six(-1, -1),
        _ => six(1, -1),
    }
}

fn raise_offsets(face: u8) -> [(i32, i32); 6] {
    let back = if face & 3 == 2 { -1 } else { 1 };
    [(0, 0), (0, -1), (0, -2), (back, -3), (back, -4), (back, -5)]
}

fn strike_offsets(face: u8) -> [(i32, i32); 6] {
    match face & 3 {
        1 => six(-1, 0),
        2 => six(1, 0),
        3 => six(1, -1),
        _ => six(1, 1),
    }
}

fn recover_offsets(face: u8) -> [(i32, i32); 6] {
    let dx = if face & 3 == 1 { -1 } else { 1 };
    [(0, 0), (dx, 1), (dx, 2), (dx, 3), (dx, 4), (dx, 5)]
}

fn six(dx: i32, dy: i32) -> [(i32, i32); 6] {
    let mut pts = [(0, 0); 6];
    for i in 0..6 {
        pts[i] = (dx * i as i32, dy * i as i32);
    }
    pts
}

fn clear_of_helmet(fig: &Img, face: u8, hand: (i32, i32), offsets: [(i32, i32); 6]) -> ([(i32, i32); 6], (i32, i32)) {
    let side = if face & 3 == 1 { -1 } else { 1 };
    let helm = face_box(fig);
    let mut haft = offsets.map(|(dx, dy)| (hand.0 + dx, hand.1 + dy));
    let mut blade = blade_centre(hand, offsets);
    let shove = if offsets[5].0 != 0 { offsets[5].0.signum() } else { side };
    for shift in 0..6 {
        let ox = shove * (shift + 2);
        haft = offsets.map(|(dx, dy)| (hand.0 + dx + ox, hand.1 + dy));
        blade = blade_centre((hand.0 + ox, hand.1), offsets);
        if haft.iter().all(|p| !on_face(helm, fig, p.0, p.1)) && blade_clear(helm, fig, blade) {
            break;
        }
    }
    (haft, blade)
}

fn blade_centre(hand: (i32, i32), offsets: [(i32, i32); 6]) -> (i32, i32) {
    let end = offsets[5];
    let prev = offsets[4];
    let dir = ((end.0 - prev.0).signum(), (end.1 - prev.1).signum());
    (hand.0 + end.0 + dir.0 * 2, hand.1 + end.1 + dir.1 * 2)
}

fn blade_clear(helm: Option<(i32, i32, i32, i32)>, fig: &Img, blade: (i32, i32)) -> bool {
    for dy in -1..=1 {
        for dx in -1..=1 {
            if on_face(helm, fig, blade.0 + dx, blade.1 + dy) {
                return false;
            }
        }
    }
    true
}
fn off_face(fig: &Img, face: u8, mut x: i32, y: i32) -> (i32, i32) {
    let dir = if face & 3 == 1 { -1 } else { 1 };
    let helm = face_box(fig);
    for _ in 0..8 {
        if !on_face(helm, fig, x, y) {
            return (x, y);
        }
        x += dir;
    }
    (x, y)
}

fn on_face(helm: Option<(i32, i32, i32, i32)>, fig: &Img, x: i32, y: i32) -> bool {
    let Some((l, t, r, b)) = helm else {
        return false;
    };
    x >= l && x <= r && y >= t && y <= b && fig.get(x, y).is_some()
}

fn cast_marks(fig: &Img, face: u8) -> Vec<(i32, i32, [u8; 3])> {
    let (hx, hy) = hand_of(fig, face);
    let (dx, dy) = match face & 3 {
        1 => (-1, 0),
        2 => (1, 0),
        3 => (0, -1),
        _ => (0, 1),
    };
    let mut marks = vec![(hx, hy, GLOVE), (hx + dx, hy + dy, GLOVE)];
    let (fx, fy) = off_face(fig, face, hx + dx * 2, hy + dy * 2);
    for (ox, oy) in [(0, 0), (-dy, dx), (dy, -dx), (dx, dy)] {
        let (x, y) = off_face(fig, face, fx + ox, fy + oy);
        if !marks.iter().any(|&(mx, my, _)| mx == x && my == y) {
            marks.push((x, y, GLOVE));
        }
    }
    marks
}

fn figure_inks(run: &Run, id: u32, face: u8, stepping: bool) -> Vec<(i32, i32, [u8; 3])> {
    let (sprite, _, _) = knight_plate(run, id, face, stepping, None);
    inks_of(&sprite)
}

fn room_inks(run: &Run, id: u32, face: u8, stepping: bool) -> Vec<(i32, i32, [u8; 3])> {
    let Some(hero) = run.players.get(&id) else {
        return inks_of(&kit_plate(face, stepping, tick_step(run), None).0);
    };
    let posed = posed(hero, face, stepping);
    let (image, pivot) = super::arena::room_figure(run, id, &posed);
    inks_of(&crop_feet(&image, pivot).0)
}

fn inks_of(im: &Img) -> Vec<(i32, i32, [u8; 3])> {
    let mut out = Vec::new();
    for y in 0..im.h {
        for x in 0..im.w {
            if let Some(c) = im.get(x, y) {
                out.push((x, y, c));
            }
        }
    }
    out
}

fn ink_mismatch(a: &[(i32, i32, [u8; 3])], b: &[(i32, i32, [u8; 3])]) -> usize {
    use std::collections::BTreeMap;
    let left: BTreeMap<_, _> = a.iter().map(|(x, y, c)| ((*x, *y), *c)).collect();
    let right: BTreeMap<_, _> = b.iter().map(|(x, y, c)| ((*x, *y), *c)).collect();
    let mut n = 0;
    for (k, c) in &left {
        if right.get(k) != Some(c) {
            n += 1;
        }
    }
    for k in right.keys() {
        if !left.contains_key(k) {
            n += 1;
        }
    }
    n
}

const SHADOW: &[&str] = &[
    " KKKKKKKKKKKK ",
    " KKKKKKKKKKKK ",
    "  nnnnnnnnnn  ",
    "    nnnnnn    ",
];

fn stamp_way_out(im: &mut Img, at: (i32, i32)) {
    let lamp = Img::from_rows(WAY_OUT);
    im.stamp(&lamp, at.0 - lamp.w / 2, at.1 - lamp.h);
}

const WAY_OUT: &[&str] = &[
    "   kkk   ",
    "  kaaak  ",
    " kaO5Oak ",
    " ka565ak ",
    " kaO5Oak ",
    "  kaaak  ",
    "   knk   ",
    "   kIk   ",
    "   kIk   ",
    "   knk   ",
    "   kIk   ",
    "   kIk   ",
    "   knk   ",
    "  knInk  ",
    " knnnnnk ",
];

fn stamp_ladder(im: &mut Img, at: (i32, i32)) {
    let ladder = Img::from_rows(LADDER);
    im.stamp(&ladder, at.0 - ladder.w / 2, at.1 - ladder.h);
}

const LADDER: &[&str] = &[
    "   kkkkk   ",
    "  k@555@k  ",
    "  k5www5k  ",
    "  k@555@k  ",
    "   kkakk   ",
    " kOk k kOk ",
    " kok   kok ",
    " kokkkkkok ",
    " koRRRRRok ",
    " kokkkkkok ",
    " kok   kok ",
    " kokkkkkok ",
    " koRRRRRok ",
    " kokkkkkok ",
    " kok   kok ",
    " kokkkkkok ",
    " koRRRRRok ",
    " kokkkkkok ",
    " knk   knk ",
];

fn stamp_shaft(im: &mut Img, at: (i32, i32), open: bool, sinking: u8, tick: u32, lift: u8, working: bool) {
    if open && lift >= 1 {
        let turn = if working { (tick / 8) as usize } else { 0 };
        let pic = super::cave_props::windlass(turn);
        im.stamp(&pic, at.0 - pic.w / 2, at.1 - pic.h + 6);
        return;
    }
    let rows: &[&str] = if open { SHAFT_OPEN } else { SHAFT_STAKED };
    let pic = Img::from_rows(rows);
    let (x0, y0) = (at.0 - pic.w / 2, at.1 - pic.h / 2 - 2);
    im.stamp(&pic, x0, y0);
    if open {
        let sway = if (tick / 20) % 2 == 0 { 0 } else { 1 };
        for dy in 0..3 {
            im.set(x0 + pic.w / 2 + if dy > 0 { sway } else { 0 }, y0 + 9 + dy, ink::rgb(0x924f1d));
        }
    } else if sinking > 0 {
        let r = i32::from(sinking.min(12)) / 3 + 1;
        im.rect(at.0 - r, at.1 - r / 2 - 1, r * 2, r.max(1), 'k');
    }
}

const SHAFT_OPEN: &[&str] = &[
    " kk           kk ",
    "kOok         kOok",
    " kOok       kOok ",
    "  kOok     kOok  ",
    "   kRkkkkkkkRk   ",
    "   kRkRRRRRkRk   ",
    "    kk kRk kk    ",
    " kkkkkkkRkkkkkkk ",
    "kOOOOOOORrOOOOOOk",
    "kokkkkkkRkkkkkkok",
    "kokkkkkkkkkkkkkok",
    "kokkkkkkkkkkkkkok",
    "kOOOOOOOOOOOOOOOk",
    " kkkkkkkkkkkkkkk ",
];

const SHAFT_STAKED: &[&str] = &[
    "kOk    kOk    kOk",
    "kRktttkkRkktttkRk",
    "kRk           kRk",
    " t    hk kh    t ",
    " t     hkh     t ",
    "kOk    khk    kOk",
    "kRk   kh hk   kRk",
    " t             t ",
    "kOktttkkOkktttkOk",
    "kRk    kRk    kRk",
];

fn stamp_tracks(
    im: &mut Img,
    run: &Run,
    field: &Field,
    cave: &Cave,
    light: &cave_paint::Light,
    cam: (i32, i32),
    tick: u32,
) {
    use crate::rules::caves::haulage;
    for h in run.home.strata.heads.iter().filter(|h| h.layer == field.depth && !h.track.is_empty()) {
        let cells: Vec<(i32, i32)> = h.track.iter().map(|&(x, y)| (i32::from(x), i32::from(y))).collect();
        for (k, &(x, y)) in cells.iter().enumerate() {
            if !cave.at(x, y).is_some_and(|c| c.seen()) {
                continue;
            }
            let prev = if k > 0 { Some(cells[k - 1]) } else { None };
            let next = cells.get(k + 1).copied();
            let mut across = false;
            let mut up = false;
            for n in [prev, next].into_iter().flatten() {
                if n.1 == y {
                    across = true;
                } else {
                    up = true;
                }
            }
            if !across && !up {
                across = true;
            }
            let (ox, oy) = (x * CELL - cam.0, y * CELL - cam.1);
            let (rail, sleeper) = if light.lit_cell(x, y) { ('J', 'B') } else { ('X', 'n') };
            let mut put = |px: i32, py: i32, ch: char| {
                if !cave_paint::painted_stone(px + cam.0, py + cam.1) {
                    im.rect(px, py, 1, 1, ch);
                }
            };
            if across {
                for sx in [1, 4, 7] {
                    for sy in 1..7 {
                        put(ox + sx, oy + sy, sleeper);
                    }
                }
                for sx in 0..CELL {
                    put(ox + sx, oy + 2, rail);
                    put(ox + sx, oy + 5, rail);
                }
            }
            if up {
                for sy in [1, 4, 7] {
                    for sx in 1..7 {
                        put(ox + sx, oy + sy, sleeper);
                    }
                }
                for sy in 0..CELL {
                    put(ox + 2, oy + sy, rail);
                    put(ox + 5, oy + sy, rail);
                }
            }
        }
        if h.carts == 0 || h.held == "TRACK BROKEN" || cells.len() < 2 {
            continue;
        }
        let trip = haulage::trip_ticks(cells.len());
        let leg = cells.len() as u32 * haulage::CELL_TICKS;
        let last = (cells.len() - 1) as f32;
        for c in 0..u32::from(h.carts) {
            let t = (tick + c * trip / u32::from(h.carts) + u32::from(h.body) * 37) % trip;
            let cells_run = |ticks: u32| ticks as f32 / haulage::CELL_TICKS as f32;
            let (along, loaded) = if t < leg {
                (last - cells_run(t), false)
            } else if t < leg + haulage::BAY_TICKS {
                (0.0, false)
            } else if t < 2 * leg + haulage::BAY_TICKS {
                (cells_run(t - leg - haulage::BAY_TICKS), true)
            } else {
                (last, true)
            };
            let along = along.clamp(0.0, (cells.len() - 1) as f32);
            let i = along.floor() as usize;
            let j = (i + 1).min(cells.len() - 1);
            let f = along - i as f32;
            let (ax, ay) = cells[i];
            let (bx, by) = cells[j];
            let wx = ((ax as f32 + (bx - ax) as f32 * f) * CELL as f32) as i32 + CELL / 2;
            let wy = ((ay as f32 + (by - ay) as f32 * f) * CELL as f32) as i32 + CELL / 2;
            if !cave.at(ax, ay).is_some_and(|c| c.seen()) {
                continue;
            }
            let ore = (loaded && h.held != "IDLE").then(|| cave_paint::ore_ink(&h.good));
            let yaw = track_yaw(&cells, i, f);
            let (pic, origin) = super::cave_props::cart_stack(yaw, ore);
            im.stamp(&pic, wx - cam.0 - origin.0, wy - cam.1 - origin.1 + 3);
        }
    }
}

fn shaken(cam: (i32, i32), field: &Field, own: &Seat, tick: u32) -> (i32, i32) {
    let here = (i32::from(own.x), i32::from(own.y));
    let amp = field
        .bursts
        .iter()
        .filter(|b| b.kind == caves::BURST_BLAST && caves::mines::chebyshev(here, (i32::from(b.x), i32::from(b.y))) <= 16)
        .filter_map(|b| {
            let age = tick.checked_sub(b.at)?;
            (age < 12).then(|| 3 - age as i32 / 4)
        })
        .max()
        .unwrap_or(0);
    if amp == 0 {
        return cam;
    }
    let jx = (tick.wrapping_mul(7) % 3) as i32 - 1;
    let jy = (tick.wrapping_mul(5).wrapping_add(1) % 3) as i32 - 1;
    (cam.0 + jx * amp, cam.1 + jy * amp)
}

fn stamp_nuggets(im: &mut Img, field: &Field, cave: &Cave, cam: (i32, i32), tick: u32) {
    for (i, g) in field.nuggets.iter().enumerate() {
        let (x, y) = (i32::from(g.x), i32::from(g.y));
        if !cave.at(x, y).is_some_and(|c| c.seen()) {
            continue;
        }
        let ink4 = cave_paint::ore_ink(&g.good);
        let (px, py) = cave_paint::cell_px(x, y);
        let (sx, sy) = (px - cam.0 + CELL / 2, py - cam.1 + CELL - 3);
        let lumps: &[(i32, i32)] = if g.n >= 2 { &[(-3, 0), (1, -1)] } else { &[(-1, 0)] };
        for &(dx, dy) in lumps {
            im.rect(sx + dx - 1, sy + dy - 1, 5, 4, 'k');
            im.rect(sx + dx, sy + dy, 3, 2, ink4[0]);
            im.rect(sx + dx, sy + dy, 2, 1, ink4[1]);
            im.rect(sx + dx + 2, sy + dy + 1, 1, 1, ink4[2]);
        }
        if (tick / 5 + i as u32 * 11) % 24 == 0 {
            im.rect(sx, sy - 1, 1, 1, ink4[3]);
        }
    }
}

fn stamp_cache(im: &mut Img, run: &Run, field: &Field, cave: &Cave, cam: (i32, i32), tick: u32) {
    let Some(st) = field.stratum() else { return };
    let Some(at) = caves::codex::cache_cell(&st) else { return };
    let opened = run.home.strata.codex.has(&format!("cache:{}", field.depth));
    let (px, py) = cave_paint::cell_px(at.0, at.1);
    let near = field.seats.values().any(|s| caves::mines::chebyshev((i32::from(s.x), i32::from(s.y)), at) <= 4);
    if !near && !cave.at(at.0, at.1).is_some_and(|c| c.seen()) {
        if !opened && (tick / 4) % 10 < 2 {
            let (gx, gy) = (px - cam.0 + CELL / 2, py - cam.1 + CELL / 2);
            im.rect(gx, gy, 1, 1, '5');
            if (tick / 4) % 10 == 0 {
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    im.rect(gx + dx, gy + dy, 1, 1, '4');
                }
            }
        }
        return;
    }
    let pic = super::cave_props::cache(opened, (tick / 5) % 12 == 0);
    im.stamp(&pic, px - cam.0 + CELL / 2 - pic.w / 2, py - cam.1 + CELL - pic.h + 2);
}

fn track_yaw(cells: &[(i32, i32)], i: usize, f: f32) -> f32 {
    let heading = |p: (i32, i32), q: (i32, i32)| if p == q { 0.0 } else { ((q.1 - p.1) as f32).atan2((q.0 - p.0) as f32) };
    if cells.len() < 2 {
        return 0.0;
    }
    let i = i.min(cells.len() - 1);
    let j = (i + 1).min(cells.len() - 1);
    let here = if i == j { heading(cells[i - 1], cells[i]) } else { heading(cells[i], cells[j]) };
    let before = if i > 0 { heading(cells[i - 1], cells[i]) } else { here };
    let turn = (here - before + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    before + turn * (f * 2.0).min(1.0)
}

fn stamp_rides(im: &mut Img, run: &Run, field: &Field, focus: u32, cam: (i32, i32), tick: u32) {
    use caves::cartrun::WINDOW_CELLS;
    for (id, ride) in &field.rides {
        let Some(head) = run.home.strata.heads.get(usize::from(ride.head)) else { continue };
        let Some(seat) = field.seats.get(id) else { continue };
        if head.track.len() < 2 {
            continue;
        }
        let i = ride.cell().min(head.track.len().saturating_sub(1));
        let j = (i + 1).min(head.track.len() - 1);
        let cells: Vec<(i32, i32)> = head.track.iter().map(|c| (i32::from(c.0), i32::from(c.1))).collect();
        let f = (ride.along % 1000) as f32 / 1000.0;
        let _ = j;
        let yaw = track_yaw(&cells, i, f);
        let (pic, origin) = super::cave_props::cart_stack(yaw, Some(cave_paint::ore_ink(&head.good)));
        let (fx, fy) = feet(seat);
        im.stamp(&pic, fx - cam.0 - origin.0, fy - cam.1 - origin.1 + 4);
        if *id != focus {
            continue;
        }
        if let Some((_, off)) = ride.bend_ahead(&head.track) {
            if off <= WINDOW_CELLS + 2 {
                let word = if ride.braked { "BRAKED" } else { "BRAKE!" };
                let ch = if ride.braked { '2' } else if off <= WINDOW_CELLS && (tick / 3) % 2 == 0 { '7' } else { '5' };
                label(im, fx - cam.0, fy - cam.1 - 30, word, ch);
            }
        }
    }
}

fn pithead_word(run: &Run) -> Option<(String, char)> {
    use caves::pithead::{self, Works};
    if run.home.strata.heads.is_empty() && run.home.strata.heap.is_empty() {
        return None;
    }
    let ore = pithead::waiting(run);
    Some(match run.works() {
        Works::NoKingdom => (format!("PITHEAD {ore} ORE · NO KINGDOM"), '4'),
        Works::None => (format!("PITHEAD {ore} ORE · NO WORKS"), '4'),
        Works::Building => (format!("PITHEAD {ore} ORE · WORKS BUILDING"), '4'),
        Works::Crewed(_, _) if ore == 0 => ("PITHEAD · ALL ORE WORKED OUT".to_string(), 'h'),
        Works::Crewed(0, want) => (format!("PITHEAD {ore} ORE · CREW 0/{want}"), '4'),
        Works::Crewed(n, want) => (format!("PITHEAD {ore} ORE · CREW {n}/{want}"), 'h'),
    })
}

fn shaft_word(field: &Field, sunk: u16, own: &Seat) -> String {
    let below = field.depth + 1;
    if below <= sunk.max(1) {
        return format!("DOWN TO {below}");
    }
    let need = caves::strata::tier_of(below);
    if own.tool_tier() < need {
        return format!("SHAFT: TIER {need} PICK");
    }
    let swings = caves::sink_swings(below);
    if field.sinking > 0 {
        format!("E: SINK {}/{swings}", field.sinking)
    } else {
        "E: SINK A SHAFT".to_string()
    }
}

fn draw_gauge(im: &mut Img, g: &caves::assay::Gauge, at: (i32, i32), tick: u32) {
    use caves::assay::GAUGE;
    let w = 82;
    let (x0, y0) = (at.0 - w / 2, at.1);
    let x0 = x0.clamp(2, NATIVE_W - w - 2);
    im.rect(x0 - 2, y0 - 9, w + 4, 21, 'k');
    im.frame(x0 - 2, y0 - 9, w + 4, 21, 'O');
    im.text(x0 + 1, y0 - 7, "ASSAY", 'T');
    let scale = |v: i32| x0 + v * (w - 1) / GAUGE;
    im.rect(x0, y0 + 2, w, 6, 'X');
    let (c, h) = (i32::from(g.centre), i32::from(g.half));
    im.rect(scale(c - 2 * h), y0 + 2, scale(c + 2 * h) - scale(c - 2 * h) + 1, 6, 'a');
    im.rect(scale(c - h), y0 + 2, scale(c + h) - scale(c - h) + 1, 6, '5');
    let n = scale(g.needle(tick));
    im.rect(n - 1, y0, 3, 10, 'k');
    im.rect(n, y0, 1, 10, 'W');
    let left = (caves::assay::WINDOW.saturating_sub(tick.saturating_sub(g.start)) / 30 + 1).min(9);
    let word = format!("TAP E  {left}");
    im.text(x0 + w - ink::text_width(&word) - 1, y0 - 7, &word, 'J');
}

fn draw_bench_card(im: &mut Img, run: &Run, focus: u32) {
    let kit = run.home.strata.kit;
    let shown = run.bench_shown(focus);
    let w = NATIVE_W - 40;
    let h = 48;
    let (x0, y0) = (20, NATIVE_H - 18 - h);
    im.rect(x0, y0, w, h, 'k');
    im.frame(x0, y0, w, h, 'O');
    im.text(x0 + 5, y0 + 3, "THE DELVERS' BENCH", 'T');
    let codex = &run.home.strata.codex;
    let tally = match codex.honours.last() {
        Some(last) => format!("CODEX {}/{} · {}", codex.honours.len(), caves::codex::Codex::all(), last.words),
        None => format!("CODEX 0/{}", caves::codex::Codex::all()),
    };
    im.text(x0 + 5, y0 + h - 10, &tally, '2');
    let mut x = x0 + w - 5;
    for (line, at, top) in caves::kit_ladder(&kit).into_iter().rev() {
        let pips = i32::from(top) * 4;
        x -= pips;
        for i in 0..i32::from(top) {
            let ch = if i < i32::from(at) { 'o' } else { 'X' };
            im.rect(x + i * 4, y0 + 4, 3, 5, ch);
        }
        let word = line.label();
        x -= ink::text_width(word) + 3;
        let ink_ch = if shown == Some(line) { '5' } else { 'J' };
        im.text(x, y0 + 3, word, ink_ch);
        x -= 9;
    }
    let Some(line) = shown else {
        im.text(x0 + 5, y0 + 17, "THE PARTY HAS THE BEST KIT THERE IS", '5');
        return;
    };
    if let caves::kit::Line::Order(i) = line {
        draw_offers(im, run, usize::from(i), (x0, y0, w, h));
        return;
    }
    if let caves::kit::Line::Follow(i) = line {
        draw_challenges(im, run, usize::from(i), (x0, y0, w, h));
        return;
    }
    if let caves::kit::Line::TakeIn(i) = line {
        draw_cave_offers(im, run, usize::from(i), (x0, y0, w, h));
        return;
    }
    let step = kit.next(line).expect("an open line");
    if line == caves::kit::Line::Powder {
        let have = format!("CARRIED {}/{}", run.home.strata.charges, caves::charges::CARRY_MOST);
        im.text(x0 + w - 5 - ink::text_width(&have), y0 + 26, &have, 'J');
    }
    if line == caves::kit::Line::Cage {
        let have = format!("CARRIED {}/{}", run.home.strata.cages, caves::elevators::CARRY_MOST);
        im.text(x0 + w - 5 - ink::text_width(&have), y0 + 26, &have, 'J');
    }
    if line == caves::kit::Line::Knock {
        let free = run.first_knocking_free();
        let stake = if free { "THE FIRST IS FREE".to_string() } else { format!("STAKE 1 CHARGE · CARRIED {}", run.home.strata.charges) };
        im.text(x0 + 5, y0 + 26, &stake, if free || run.home.strata.charges > 0 { 'H' } else { '7' });
        if run.home.strata.knock_best > 0 {
            let best = format!("BEST RUN: FLOOR {}", run.home.strata.knock_best);
            im.text(x0 + w - 5 - ink::text_width(&best), y0 + 26, &best, 'J');
        }
    }
    im.text(x0 + 5, y0 + 15, step.name, '5');
    im.text(x0 + 5 + ink::text_width(step.name) + 8, y0 + 15, step.does, 'h');
    let mut x = x0 + 5;
    for (good, n) in step.cost {
        let short = run.kit_lacks(&[(good, *n)]).is_some();
        let word = format!("{n} {}", caves::good_name(good));
        im.text(x, y0 + 26, &word, if short { '7' } else { 'H' });
        x += ink::text_width(&word) + 10;
    }
    let keys = "TAP E: NEXT   HOLD E: MAKE";
    im.text(x0 + w - 5 - ink::text_width(keys), y0 + h - 10, keys, 'J');
}

fn draw_offers(im: &mut Img, run: &Run, shown: usize, (x0, y0, w, h): (i32, i32, i32, i32)) {
    let book = &run.home.strata.book;
    im.rect(x0 + 1, y0 + h - 11, w - 2, 10, 'k');
    for (i, c) in book.offers.iter().enumerate() {
        let y = y0 + 13 + i as i32 * 8;
        let lit = i == shown;
        let kind = caves::contracts::KINDS[usize::from(c.kind).min(2)];
        let row = format!("{kind} · {} {} · {} SHIFTS · {} COIN", c.want, caves::good_name(&c.good), c.due, c.pay);
        if lit {
            im.text(x0 + 5, y, ">", '5');
        }
        let ink_ch = match (lit, c.kind) {
            (false, _) => 'J',
            (true, 2) => '4',
            (true, _) => '5',
        };
        im.text(x0 + 13, y, &row, ink_ch);
    }
    let left = (book.offered + caves::contracts::TAKE_WITHIN).saturating_sub(book.shift);
    let foot = format!("ORDERS · {left} SHIFTS TO CHOOSE");
    im.text(x0 + 5, y0 + h - 10, &foot, '2');
    let keys = "TAP E: NEXT   HOLD E: TAKE";
    im.text(x0 + w - 5 - ink::text_width(keys), y0 + h - 10, keys, 'J');
}

fn draw_challenges(im: &mut Img, run: &Run, shown: usize, (x0, y0, w, h): (i32, i32, i32, i32)) {
    im.rect(x0 + 1, y0 + h - 11, w - 2, 10, 'k');
    let list = &run.caves.challenges;
    let first = shown.saturating_sub(2);
    for (row, (i, p)) in list.iter().enumerate().skip(first).take(3).enumerate() {
        let y = y0 + 13 + row as i32 * 8;
        let lit = i == shown;
        let line = format!("{} · BY {} · {} PIECES · {}", p.name, p.by, p.pieces.len(), caves::knocking::clock(p.ticks));
        if lit {
            im.text(x0 + 5, y, ">", '5');
        }
        im.text(x0 + 13, y, &line, if lit { '5' } else { 'J' });
    }
    im.text(x0 + 5, y0 + h - 10, "KEPT DUNGEONS", '2');
    let keys = "TAP E: NEXT   HOLD E: FOLLOW";
    im.text(x0 + w - 5 - ink::text_width(keys), y0 + h - 10, keys, 'J');
}

fn draw_cave_offers(im: &mut Img, run: &Run, shown: usize, (x0, y0, w, h): (i32, i32, i32, i32)) {
    im.rect(x0 + 1, y0 + h - 11, w - 2, 10, 'k');
    let list = &run.caves.cave_offers;
    let first = shown.saturating_sub(2);
    for (row, (i, c)) in list.iter().enumerate().skip(first).take(3).enumerate() {
        let y = y0 + 13 + row as i32 * 8;
        let lit = i == shown;
        let line = format!("{} · BY {} · {} LAYERS · {} HEADS", c.name, c.by, c.sunk, c.heads);
        if lit {
            im.text(x0 + 5, y, ">", '5');
        }
        im.text(x0 + 13, y, &line, if lit { '5' } else { 'J' });
    }
    im.text(x0 + 5, y0 + h - 10, "CAVES TO TAKE IN", '2');
    let keys = "TAP E: NEXT   HOLD E: TAKE IN";
    im.text(x0 + w - 5 - ink::text_width(keys), y0 + h - 10, keys, 'J');
}

fn draw_ledger(im: &mut Img, run: &Run) {
    let heads = &run.home.strata.heads;
    let rows = heads.len().min(7) as i32;
    let w = 300;
    let h = 14 + rows * 9 + 20;
    let (x0, y0) = (NATIVE_W / 2 - w / 2, 18);
    im.rect(x0, y0, w, h, 'k');
    im.frame(x0, y0, w, h, 'O');
    let engine = run.home.strata.engine;
    let title = format!("THE PITHEAD LEDGER · ENGINE: {}", caves::haulage::lift_name(engine).to_ascii_uppercase());
    im.text(x0 + 4, y0 + 3, &title, 'T');
    for (i, hd) in heads.iter().take(7).enumerate() {
        let y = y0 + 13 + i as i32 * 9;
        let state = if hd.worked_out() {
            "WORKED OUT".to_string()
        } else if hd.held.is_empty() {
            "FLOWING".to_string()
        } else {
            hd.held.clone()
        };
        let ok = hd.held.is_empty() && !hd.worked_out();
        im.text(x0 + 4, y, &format!("L{}", hd.layer), 'J');
        im.text(x0 + 28, y, &caves::good_name(&hd.good), cave_paint::ore_ink(&hd.good)[1]);
        im.text(x0 + 100, y, &format!("{}/{}", hd.pile, caves::delving::PILE_MOST), 'h');
        im.text(x0 + 140, y, &state, if ok { '2' } else { '7' });
    }
    let y = y0 + 13 + rows * 9 + 1;
    let more = heads.len().saturating_sub(7);
    let others: usize = run.home.strata.elsewhere.iter().map(|k| k.strata.heads.len()).sum();
    let raised: u64 = std::iter::once(&run.home.strata)
        .chain(run.home.strata.elsewhere.iter().map(|k| &k.strata))
        .flat_map(|st| st.raised.iter())
        .filter(|(g, _)| caves::strata::is_ore(g))
        .map(|(_, n)| *n)
        .sum();
    let mut foot = format!("ORE RAISED {raised}");
    let claims = caves::pithead::claims_for(run.home.strata.mouth);
    let works = claims.iter().filter(|q| run.works_of(q).is_some()).count();
    if works > 0 {
        let banked: u32 = claims.iter().filter_map(|q| run.home.industry.bank(q)).flat_map(|b| b.values()).sum();
        foot.push_str(&format!(" · WORKS {works} · BANKED {banked}"));
    }
    if more > 0 {
        foot.push_str(&format!(" · {more} MORE HEADS HERE"));
    }
    if others > 0 {
        foot.push_str(&format!(" · {others} HEADS IN OTHER CAVES"));
    }
    im.text(x0 + 4, y, &foot, 'J');
    match run.upgrade_next() {
        Some(fix) => {
            im.text(x0 + 4, y + 9, &format!("FIX: {fix}"), '5');
        }
        None => {
            im.text(x0 + 4, y + 9, "EVERY HEAD FLOWS", '2');
        }
    }
}

fn draw_strike(im: &mut Img, run: &Run, focus: u32) {
    let Some(s) = run.home.strata.strike.as_ref() else { return };
    let left = s.ends.saturating_sub(run.tick) / 30;
    let lead = s.scores.values().copied().max().unwrap_or(0);
    let mut line = format!("STRIKE {left}S");
    for (id, n) in &s.scores {
        let name = run.players.get(id).map(|h| h.shown_name().to_uppercase()).unwrap_or_default();
        let star = if *n == lead && lead > 0 { "*" } else { "" };
        line.push_str(&format!("  {star}{name} {n}"));
    }
    if s.scores.len() == 1 {
        line.push_str(&format!("  BEST {}", run.home.strata.strike_best));
    }
    let w = ink::text_width(&line) + 10;
    let x0 = NATIVE_W / 2 - w / 2;
    im.rect(x0, 4, w, 11, 'k');
    im.frame(x0, 4, w, 11, if left <= 10 { '7' } else { '5' });
    im.text(x0 + 5, 6, &line, if s.scores.contains_key(&focus) { 'T' } else { 'J' });
}

fn draw_contract(im: &mut Img, run: &Run) {
    let book = &run.home.strata.book;
    let Some(c) = book.open.as_ref() else {
        if !book.offers.is_empty() {
            let word = "ORDERS AT THE BENCH: TAKE ONE";
            let w = ink::text_width(word) + 8;
            let (x, y) = (NATIVE_W - w - 4, NATIVE_H - 40);
            im.rect(x, y, w, 11, 'k');
            im.frame(x, y, w, 11, 'O');
            im.text(x + 4, y + 2, word, '4');
        }
        return;
    };
    let left = c.due.saturating_sub(book.shift);
    let word = format!("CONTRACT {} {}/{} · {left} SHIFTS", caves::good_name(&c.good), c.got, c.want);
    let w = ink::text_width(&word) + 8;
    let (x0, y0) = (NATIVE_W - w - 3, NATIVE_H - 38);
    im.rect(x0, y0, w, 10, 'k');
    im.frame(x0, y0, w, 10, if left <= 3 { '7' } else { 'O' });
    let fill = (w - 2) * c.got as i32 / c.want.max(1) as i32;
    im.rect(x0 + 1, y0 + 8, fill, 1, '5');
    im.text(x0 + 4, y0 + 2, &word, 'T');
}

fn draw_depth(im: &mut Img, field: &Field, sunk: u16, name: &str) {
    let (title, sub) = match field.stratum() {
        None => (name.to_string(), format!("SHAFTS TO {}", sunk.max(1))),
        Some(st) => (
            format!("LAYER {}", st.depth),
            format!("{} · {}", st.band.short(), st.province.short()),
        ),
    };
    let tw = ink::text_width(&title);
    let w = tw + 6 + ink::text_width(&sub) + 8;
    let (x0, y0) = (NATIVE_W - w - 3, NATIVE_H - 14);
    im.rect(x0, y0, w, 11, 'k');
    im.frame(x0, y0, w, 11, 'X');
    im.text(x0 + 4, y0 + 2, &title, 'T');
    im.text(x0 + 4 + tw + 6, y0 + 2, &sub, 'J');
}

fn draw_pack(im: &mut Img, seat: &Seat) {
    let pack = seat.pack();
    let boots = match pack.footwear {
        Footwear::Plain => "",
        Footwear::Grip => "GRIP",
        Footwear::Blades => "BLADES",
    };
    let mut pips: Vec<char> = Vec::new();
    for n in seat.stone {
        pips.extend(std::iter::repeat_n('h', usize::from(n)));
    }
    let mut ore: Vec<char> = Vec::new();
    for (good, n) in caves::strata::GOODS.iter().zip(seat.haul.iter()) {
        let good = *good;
        let ch = if caves::strata::is_ore(good) { cave_paint::ore_ink(good)[1] } else { 'J' };
        let into = if caves::strata::is_ore(good) { &mut ore } else { &mut pips };
        into.extend(std::iter::repeat_n(ch, usize::from(*n)));
    }
    pips.extend(ore);
    let holds = i32::from(seat.holds());
    let pick = format!("PICK {}", ["I", "II", "III", "IV", "V", "VI"][usize::from(seat.tool_tier().clamp(1, 6) - 1)]);
    let pack_w = ink::text_width("PACK");
    let magic_w = ink::text_width("MAGIC");
    let pick_w = ink::text_width(&pick);
    let pip_w = holds * 4;
    let blasts = i32::from(MAGIC_MAX / BLAST_COST);
    let bars = i32::from(MAGIC_MAX) * 3 + (blasts - 1) * 2;
    let boots_w = if boots.is_empty() { 0 } else { ink::text_width(boots) + 8 };
    let w = 4 + pack_w + 4 + pip_w + 8 + pick_w + 8 + magic_w + 4 + bars + boots_w + 3;
    let (x0, y0) = (3, NATIVE_H - 14);
    im.rect(x0, y0, w, 11, 'k');
    im.frame(x0, y0, w, 11, 'X');
    let mut x = x0 + 4;
    let y = y0 + 2;
    im.text(x, y, "PACK", 'J');
    x += pack_w + 4;
    let full = pips.len() as i32 >= holds;
    for i in 0..holds {
        match pips.get(i as usize) {
            Some(ch) => {
                im.rect(x + i * 4, y + 1, 3, 5, *ch);
                if full {
                    im.rect(x + i * 4, y + 6, 3, 1, 'O');
                }
            }
            None => im.rect(x + i * 4, y + 1, 3, 5, 'X'),
        }
    }
    x += pip_w + 8;
    im.text(x, y, &pick, 'o');
    x += pick_w + 8;
    im.text(x, y, "MAGIC", 'J');
    x += magic_w + 4;
    for i in 0..i32::from(MAGIC_MAX) {
        let group = i / i32::from(BLAST_COST);
        let ch = if i < i32::from(pack.magic) { 'O' } else { 'X' };
        im.rect(x + i * 3 + group * 2, y + 1, 2, 5, ch);
    }
    x += bars + 8;
    if !boots.is_empty() {
        im.text(x, y, boots, 'z');
    }
}

fn mine_heads(run: &Run) -> (Vec<cave_paint::MineHead>, u8) {
    let mut heads = Vec::new();
    let mut sunk = 0u8;
    for (index, mine) in &run.home.mines {
        if *index < 8 {
            sunk |= 1 << index;
        }
        let Some(body) = crate::rules::caves::mines::body(run.caves.seed, *index) else {
            continue;
        };
        let wall = (mine.head_x, mine.head_y - 1);
        if !body.cells.contains(&wall) {
            continue;
        }
        heads.push(cave_paint::MineHead {
            region: mine.region,
            wall,
            head: (mine.head_x, mine.head_y),
        });
    }
    (heads, sunk)
}

fn heads_below(run: &Run, field: &Field) -> (Vec<cave_paint::MineHead>, u8) {
    let look = field.stratum().map(|st| cave_paint::layer_look(&st)).unwrap_or(0);
    let heads = run
        .home
        .strata
        .heads
        .iter()
        .filter(|h| h.layer == field.depth)
        .map(|h| cave_paint::MineHead {
            region: look,
            wall: (i32::from(h.face.0), i32::from(h.face.1)),
            head: (i32::from(h.front.0), i32::from(h.front.1)),
        })
        .collect();
    (heads, 0)
}

fn stamp_piles(im: &mut Img, run: &Run, field: &Field, cam: (i32, i32), tick: u32) {
    for h in run.home.strata.heads.iter().filter(|h| h.layer == field.depth && h.pile > 0) {
        let ink4 = cave_paint::ore_ink(&h.good);
        let (px, py) = cave_paint::cell_px(i32::from(h.front.0), i32::from(h.front.1));
        let (sx, sy) = (px - cam.0 + CELL / 2 + 5, py - cam.1 + CELL - 1);
        let size = match h.pile {
            1..=6 => 0,
            7..=18 => 1,
            19..=36 => 2,
            _ => 3,
        };
        let glint = (tick / 6 + u32::from(h.body) * 7) % 40 < 3;
        let pic = super::cave_props::oreheap(size, ink4, glint);
        im.stamp(&pic, sx - pic.w / 2, sy - pic.h + 2);
    }
}

fn prompt_below(run: &Run, field: &Field, focus: u32, im: &mut Img, cam: (i32, i32)) {
    let Some(seat) = field.seats.get(&focus) else { return };
    let Some(st) = field.stratum() else { return };
    let at = (i32::from(seat.x), i32::from(seat.y));
    let (fx, fy) = feet(seat);
    if let Some(h) = run
        .home
        .strata
        .heads
        .iter()
        .find(|h| h.layer == field.depth && (i32::from(h.front.0) - at.0).abs().max((i32::from(h.front.1) - at.1).abs()) <= 1)
    {
        let word = if h.pile > 0 {
            format!("E: TAKE {} {}", h.pile, caves::good_name(&h.good))
        } else if h.worked_out() {
            "WORKED OUT".to_string()
        } else {
            format!("CUTTING {}: {} LEFT", caves::good_name(&h.good), h.left)
        };
        let word = if h.held.is_empty() { word } else { format!("{word} · {}", h.held) };
        label(im, fx - cam.0, fy - cam.1 - 34, &word, '4');
        return;
    }
    let face = (at.0, at.1 - 1);
    let Some(body) = st.deposits.iter().find(|b| b.cells.contains(&face)) else { return };
    if run.home.strata.heads.iter().any(|h| h.layer == field.depth && h.body == body.index) {
        return;
    }
    let good = st.palette[usize::from(body.ore)];
    if !caves::strata::is_ore(good) || !field.cell(face.0, face.1).is_some_and(|c| c.wall()) {
        return;
    }
    let need = caves::prove_at(body.cells.len());
    let seen = body.cells.iter().filter(|c| field.proven.binary_search(c).is_ok()).count() as u8;
    let taught = run.home.strata.heads.iter().any(|h| h.who == focus)
        || run.home.strata.elsewhere.iter().any(|k| k.strata.heads.iter().any(|h| h.who == focus));
    let word = match (seen >= need, taught) {
        (true, false) => format!("HOLD E: OPEN A MINE HEAD ON THIS {}", caves::good_name(good)),
        (true, true) => format!("HOLD E: HEAD ON {}", caves::good_name(good)),
        (false, false) => format!("{}: WALK THE VEIN IN YOUR LAMP · {seen} OF {need} SEEN", caves::good_name(good)),
        (false, true) => format!("{} {seen}/{need}", caves::good_name(good)),
    };
    label(im, fx - cam.0, fy - cam.1 - 34, &word, '4');
}

fn stamp_materials(im: &mut Img, cave: &Cave, cam: (i32, i32), tick: u32, steam: bool) {
    let x0 = cam.0.div_euclid(CELL) - 3;
    let y0 = cam.1.div_euclid(CELL) - 4;
    let x1 = (cam.0 + NATIVE_W).div_euclid(CELL) + 3;
    let y1 = (cam.1 + NATIVE_H).div_euclid(CELL) + 2;
    let seed = cave.seed.max(1);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let Some(cell) = cave.at(x, y) else { continue };
            if !cell.seen() {
                continue;
            }
            let (px, py) = cave_paint::cell_px(x, y);
            let at = (px - cam.0, py - cam.1);
            if steam {
                if cell.steam > 0 {
                    let cover = match cell.steam {
                        1 => 64,
                        2 => 128,
                        3 => 192,
                        _ => 255,
                    };
                    cave_fx::stamp_loop(im, cave_fx::LOOP_STEAM, cave_fx::loop_frame(tick, x, y, cave_fx::LOOP_STEAM, 23), at, cover);
                }
                continue;
            }
            if cell.fire > 0 {
                cave_fx::stamp_loop(im, cave_fx::LOOP_FLAME, cave_fx::loop_frame(tick, x, y, cave_fx::LOOP_FLAME, 11), at, 255);
            }
            if cell.ash() && cave_fx::ash_embers_live(seed, x, y, tick, true) {
                cave_fx::stamp_loop(im, cave_fx::LOOP_ASH, cave_fx::loop_frame(tick, x, y, cave_fx::LOOP_ASH, 41), at, 255);
            } else if !cell.ash() {
                let _ = cave_fx::ash_embers_live(seed, x, y, tick, false);
            }
            let acid = cell.fluid == FLUID_ACID && cell.amount > 0 && !cell.wall();
            let fizz = acid && ink::hash(x, y, 0xF122) % 3 == 0;
            let eaten = cell.wall() && !cell.wood() && cell.integrity > 0 && acid_beside(cave, x, y);
            if fizz || eaten {
                cave_fx::stamp_loop(im, cave_fx::LOOP_FIZZ, cave_fx::loop_frame(tick, x, y, cave_fx::LOOP_FIZZ, 37), at, 255);
            }
        }
    }
}

fn acid_beside(cave: &Cave, x: i32, y: i32) -> bool {
    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        if cave.at(x + dx, y + dy).is_some_and(|c| c.fluid == FLUID_ACID && c.amount > 0 && !c.wall()) {
            return true;
        }
    }
    false
}

fn mine_prompt(run: &Run, focus: u32, im: &mut Img, cam: (i32, i32)) {
    if run.home.strata.mouth.is_some() {
        return;
    }
    let Some(seat) = run.caves.seats.get(&focus) else {
        return;
    };
    let at = (i32::from(seat.x), i32::from(seat.y));
    let laid = crate::rules::caves::mines::bodies(run.caves.seed);
    let Some(body) = laid.bodies.iter().find(|b| crate::rules::caves::mines::beside(at, b.head)) else {
        return;
    };
    if run.home.mines.contains_key(&body.index) {
        return;
    }
    let n = crate::rules::caves::mines::proven(&run.caves, body);
    let word = if n >= crate::rules::caves::mines::PROVE_AT {
        "E: SINK A MINE".to_string()
    } else {
        format!("VEIN: {n} OF 8 SEEN")
    };
    let (fx, fy) = feet(seat);
    label(im, fx - cam.0, fy - cam.1 - 34, &word, '4');
}

fn cave_notice(line: &str) -> bool {
    let up = line.to_ascii_uppercase();
    if up.contains("WARNING") || up.contains("PROSPECTOR") || up.contains("STALKER") {
        return false;
    }
    if up.contains("A MINE IS SUNK") || up.contains("THE QUARRY WAITS") || up.starts_with("THE FIRST ") || up.starts_with("HONOUR ") || up.contains(": THE ") {
        return true;
    }
    !(up.contains("WARNING")
        || up.contains("PROSPECTOR")
        || up.contains("STALKER")
        || up.contains("STONE")
        || up.contains("FACE"))
}

fn wrap_notice(line: &str, width: i32) -> Vec<String> {
    let width = width.max(24);
    if ink::text_width(line) <= width {
        return vec![line.to_string()];
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in line.split_whitespace() {
        let next = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if ink::text_width(&next) <= width {
            cur = next;
        } else {
            if !cur.is_empty() {
                out.push(cur);
            }
            cur = word.to_string();
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    if out.is_empty() { vec![line.to_string()] } else { out }
}

pub fn warm_mouth(run: &Run, focus: Option<u32>) {
    thread_local! {
        static WARMED: Cell<u32> = const { Cell::new(0) };
    }
    let held = run.players.keys().any(|id| !run.caves.inside(*id) && run.stands_on_cave_mouth(*id))
        || focus.is_some_and(|id| !run.caves.inside(id) && run.stands_on_cave_mouth(id));
    if !held {
        return;
    }
    let seed = run.cave_seed();
    if WARMED.with(|w| w.replace(seed)) == seed {
        return;
    }
    let cell = caves::spawn_cell(seed);
    let exit = caves::exit_cell(seed);
    let mut cave = run.caves.view_as(seed);
    let (px, py) = cave_paint::cell_px(cell.0, cell.1);
    let lamps = [
        Lamp { px: (px, py + 2), cell, small: false },
        Lamp { px: (exit.0 * CELL + CELL / 2, exit.1 * CELL), cell: exit, small: true },
    ];
    // The look goes with the warming as it does with the frame (`paint_seat`):
    // the plate a cell is drawn on once is kept by its shape, not its look,
    // so a cell warmed in another look would stand wrongly drawn.
    let staked = run.home.strata.mouth.and_then(|m| run.seed_of_mouth(m));
    let _layer = staked.map(|seed| cave_paint::paint_look(caves::sites::cave_look(seed)));
    cave_paint::warm(&mut cave, &lamps, cave_paint::camera((px, py)), seed, run.tick as u32);
    cave_fx::warm_all();
    let _ = hero::draw(Dress::WHOLE);
}

const MOUTH: [&[u8; 32]; 26] = [
    b".........kkkkkkkkkkkkkk.........",
    b".......kkJJGGGjXJJJGGGjkk.......",
    b".....kkjXGGGGjjXJGGGjjjjgkk.....",
    b"....kjjXGGGjjjggXGjjjjgggXXk....",
    b"..kkXXXXGjjjjggXXXjjggggXJJJkk..",
    b".kGGjjjXXjjgkkkkkkkkXggXJJJGGGk.",
    b".kjjjjggXgkkkkkkkkkkkkXJJGGGjjk.",
    b"kXXXggggkkkkkkkkkkkkkkkkGGjjjjgk",
    b"JGGGXXXkkkkkkkkkkkkkkkkkkjjjgggg",
    b"GGjjXXXkkkkkkkkkkkkkkkkkkjjggggg",
    b"jjXXXXXkkkkkkkkkkkkkkkkkkggggggg",
    b"XXjjXXGkkkkkkkkkkkkkkkkkkXgggggg",
    b"jjjjXGGkkKKKKKKKKKKKKKKKkXgggggg",
    b"jjgXGjjkkkkkkkkkkkkkkkkkkXXggggg",
    b"jgXXjjjkkXXXXXXXXXXXXXXKkXXggggg",
    b"gXXjjjgkkkkkkkkkkkkkkkkkkJJXXXgg",
    b"XXXjggXkkggggggggggggggKkGGGjjXX",
    b"XXXXXXJkkkkkkkkkkkkkkkkkkGjjjjgg",
    b"XXXXXJJkjjjjjjjjjjjjjjjKkjjjgggg",
    b"XXXJJGGkkkkkkkkkkkkkkkkkkjjggggg",
    b"XJJGGGjkGJJJJJJJJJJJJJJKkggggggg",
    b"JJGGGjjkrroooooooooooorKkggggggg",
    b"kkkkGGJJJJGJJJJGJJJJGJJJJGJGkkkk",
    b"...kjjjjjjjjjjjjjjjjjjjjjjjjk...",
    b"...kggggggggggggggggggggggggk...",
    b"....kkkkkkkkkkkkkkkkkkkkkkkk....",
];

pub fn stamp_mouth(im: &mut Img, left: i32, top: i32, s: i32) {
    let s = s.max(1);
    for (dy, row) in MOUTH.iter().enumerate() {
        for (dx, ch) in row.iter().enumerate() {
            if *ch == b'.' {
                continue;
            }
            let Some(c) = ink::ink(*ch as char) else { continue };
            fill(im, left + dx as i32 * s, top + dy as i32 * s, s, s, c);
        }
    }
}

pub fn mouth_line(im: &mut Img, run: &Run) {
    if run.dungeon.depth != 1 {
        return;
    }
    let kind = run.room().kind;
    let near = run.players.values().any(|hero| {
        if hero.stone || hero.away || hero.absent {
            return false;
        }
        let col = (hero.x / crate::rules::TILE_UNITS) as i32;
        let row = (hero.y / crate::rules::TILE_UNITS) as i32;
        near_mouth(kind, col, row)
    });
    if !near {
        return;
    }
    let mouth = if kind == caves::YARD_MOUTH.room {
        &caves::YARD_MOUTH
    } else if kind == caves::FLOOR_MOUTH.room {
        &caves::FLOOR_MOUTH
    } else {
        return;
    };
    let line = mouth.label;
    let tw = ink::text_width(line);
    const TILE: i32 = 16;
    let lx = mouth.at.0 * TILE + 34;
    let ly = mouth.at.1 * TILE - 2;
    im.rect(lx, ly, tw + 8, 12, 'k');
    im.frame(lx, ly, tw + 8, 12, 'g');
    im.text(lx + 4, ly + 2, line, 'j');
}

fn near_mouth(kind: crate::rules::RoomKind, col: i32, row: i32) -> bool {
    for mouth in [&caves::FLOOR_MOUTH, &caves::YARD_MOUTH] {
        if mouth.room != kind {
            continue;
        }
        let (x, y, w, h) = mouth.at;
        if col >= x - 1 && col < x + w + 1 && row >= y - 1 && row < y + h + 1 {
            return true;
        }
    }
    false
}

fn paint_boots(run: &Run, im: &mut Img, cam: (i32, i32)) {
    let seed = run.caves.seed;
    if seed == 0 {
        return;
    }
    let pairs = [
        (caves::grip_cell(seed), run.caves.grip_by, false),
        (caves::blades_cell(seed), run.caves.blades_by, true),
    ];
    let glint = run.tick % 60 < 8;
    for ((x, y), by, blades) in pairs {
        if by != 0 {
            continue;
        }
        let sx = x * CELL + CELL / 2 - cam.0 - 3;
        let sy = y * CELL + CELL / 2 - cam.1 - 5;
        paint_boot_pair(im, sx, sy, blades, glint);
    }
}

const GRIP_BOOT: [&[u8; 7]; 9] = [
    b"kkkk...", b"kOrk...", b"kRrk...", b"kBrk...", b"kBIkkk.", b"kBBBrrk", b"kBBBBBk", b"knnnnnk", b"kJkJkJk",
];
const BLADE_BOOT: [&[u8; 7]; 10] = [
    b"kkkk...", b"kVUk...", b"kUuk...", b"kuSk...", b"kuSkkk.", b"kuuuUUk", b"kuuuuuk", b"kxxxxxk", b"khJJJJh", b"......h",
];

fn paint_boot_pair(im: &mut Img, x: i32, y: i32, blades: bool, glint: bool) {
    let rows: &[&[u8; 7]] = if blades { &BLADE_BOOT } else { &GRIP_BOOT };
    let steps = lamp_steps(im, x, y);
    let warm_floor = floor_is_warm(im, x, y);
    let foot = y + rows.len() as i32;
    for dx in 1..7 {
        if let Some(c) = im.get(x + dx, foot) {
            im.set(x + dx, foot, [c[0] / 2, c[1] / 2, c[2] / 2]);
        }
    }
    for (dy, row) in rows.iter().enumerate() {
        for (dx, ch) in row.iter().enumerate() {
            if *ch == b'.' {
                continue;
            }
            let Some(base) = ink::ink(*ch as char) else { continue };
            let c = if *ch == b'k' {
                base
            } else {
                let mut c = super::light::step_down(base, steps);
                if warm_floor && steps > 0 {
                    c = super::light::warm(c);
                }
                c
            };
            im.set(x + dx as i32, y + dy as i32, c);
        }
    }
    if glint {
        let Some(tip) = ink::ink('t') else { return };
        im.set(x + 2, y + 1, tip);
    }
}

fn lamp_steps(im: &Img, x: i32, y: i32) -> usize {
    let mut best = 0u32;
    for (dx, dy) in [(0, 4), (3, 4), (6, 4), (3, 6), (1, 2)] {
        if let Some(c) = im.get(x + dx, y + dy) {
            let l = u32::from(c[0]) + u32::from(c[1]) + u32::from(c[2]);
            if l > best {
                best = l;
            }
        }
    }
    if best >= 150 {
        0
    } else if best >= 100 {
        1
    } else if best >= 64 {
        2
    } else if best >= 36 {
        3
    } else if best >= 18 {
        4
    } else {
        6
    }
}

fn floor_is_warm(im: &Img, x: i32, y: i32) -> bool {
    im.get(x + 3, y + 4).is_some_and(|c| c[0] > c[2].saturating_add(4))
}

fn fill(im: &mut Img, x: i32, y: i32, w: i32, h: i32, c: [u8; 3]) {
    for py in y..y + h {
        for px in x..x + w {
            im.set(px, py, c);
        }
    }
}

#[cfg(test)]
mod knight_pixels {
    use super::*;
    use crate::rules::cards::{Card, Kind, Rarity};
    use crate::rules::looks::{Looks, Sprite};
    use crate::rules::{Hero, Input, Run};
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::time::Instant;

    fn out_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.lane-out/cf3b")
    }

    fn wish_rows() -> Vec<Vec<String>> {
        let rows = [
            "..hhh..",
            ".hhhhh.",
            "..bbb..",
            ".bbbbb.",
            "bbbgbbb",
            "bbbbbbb",
            "bb.b.bb",
            "b.bbb.b",
            "..b.b..",
            "..b.b..",
            ".bb.bb.",
        ];
        vec![rows.into_iter().map(str::to_string).collect()]
    }

    fn card(id: &str, rows: Vec<Vec<String>>) -> Card {
        Card {
            id: id.into(),
            name: id.into(),
            kind: Kind::Hold,
            rarity: Rarity::Common,
            text: String::new(),
            by: String::new(),
            drop: 0,
            chest: 0,
            effects: Vec::new(),
            arm: None,
            art: Vec::new(),
            only_in: None,
            guard: None,
            cooldown: 0,
            looks: Looks {
                worn: Some(Sprite { frames: rows, pixel: true, ..Sprite::default() }),
                ..Looks::default()
            },
            ult: None,
        }
    }

    fn blank(run: &Run) -> Hero {
        let mut hero = run.players.get(&1).expect("starter").clone();
        hero.deck.clear();
        hero.set_aside.clear();
        hero.class = None;
        hero.knight = None;
        hero.swing = 0;
        hero.sword = false;
        hero
    }

    fn four(run: &mut Run) {
        let base = blank(run);
        let wish = card("blue-cloak", wish_rows());
        run.book.insert(wish);
        let mut wished = base.clone();
        wished.deck.push("blue-cloak".into());
        run.players.insert(1, wished);

        let mut bard = base.clone();
        bard.class = Some("Bard".into());
        run.players.insert(2, bard);

        let aside = card("set-aside-cloak", wish_rows());
        run.book.insert(aside);
        let mut pub_pick = base.clone();
        pub_pick.deck.push("set-aside-cloak".into());
        pub_pick.set_aside.push("set-aside-cloak".into());
        pub_pick.knight = Some("great-helm".into());
        run.players.insert(3, pub_pick);

        run.players.insert(4, base);
    }

    #[test]
    fn each_cave_knight_matches_the_room_figure() {
        let mut run = Run::new(7, 1, None);
        four(&mut run);
        let names = [(1, "wish"), (2, "bard"), (3, "pub"), (4, "kit")];
        for (id, name) in names {
            let mut mismatch = 0;
            for face in 0..4 {
                for stepping in [false, true] {
                    mismatch += ink_mismatch(&room_inks(&run, id, face, stepping), &figure_inks(&run, id, face, stepping));
                }
            }
            eprintln!("mismatch {name}: {mismatch}");
            assert_eq!(mismatch, 0, "{name}");
        }
    }

    fn save_png(path: &std::path::Path, im: &Img, scale: i32) {
        let scale = scale.max(1);
        let w = im.w * scale;
        let h = im.h * scale;
        let mut buf = image::RgbaImage::new(w.max(1) as u32, h.max(1) as u32);
        for y in 0..h {
            for x in 0..w {
                let px = im.get(x / scale, y / scale);
                let p = match px {
                    Some([r, g, b]) => image::Rgba([r, g, b, 255]),
                    None => image::Rgba([0, 0, 0, 0]),
                };
                buf.put_pixel(x as u32, y as u32, p);
            }
        }
        std::fs::create_dir_all(path.parent().unwrap()).ok();
        buf.save(path).expect("png");
    }

    fn scale_stamp(dst: &mut Img, src: &Img, ox: i32, oy: i32, scale: i32) {
        for y in 0..src.h {
            for x in 0..src.w {
                if let Some(c) = src.get(x, y) {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            dst.set(ox + x * scale + dx, oy + y * scale + dy, c);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn write_cf3b_proof() {
        let dir = out_dir();
        if std::env::var("ANGEL_CF3B_PROOF").is_err() {
            return;
        }
        std::fs::create_dir_all(&dir).ok();
        let mut run = Run::new(11, 1, None);
        four(&mut run);
        let names = [(1u32, "wish"), (2, "bard"), (3, "pub"), (4, "kit")];
        let mut rows = Vec::new();
        for (id, name) in names {
            let (room, _, _) = {
                let hero = run.players.get(&id).unwrap();
                let posed = posed(hero, 0, false);
                let (image, pivot) = super::super::arena::room_figure(&run, id, &posed);
                crop_feet(&image, pivot)
            };
            let (cave, _, _) = knight_plate(&run, id, 0, false, None);
            eprintln!("{name} room {}x{} cave {}x{}", room.w, room.h, cave.w, cave.h);
            rows.push((room, cave));
        }
        let scale = 3;
        let gap = 8;
        let cell_w = rows.iter().map(|(a, b)| a.w.max(b.w)).max().unwrap_or(1);
        let cell_h = rows.iter().map(|(a, b)| a.h.max(b.h)).max().unwrap_or(1);
        let sheet_w = (cell_w * 2 + gap) * scale;
        let sheet_h = rows.len() as i32 * (cell_h + gap) * scale;
        let mut sheet = Img::new(sheet_w, sheet_h);
        for (i, (room, cave)) in rows.iter().enumerate() {
            let y = i as i32 * (cell_h + gap) * scale;
            scale_stamp(&mut sheet, room, 0, y, scale);
            scale_stamp(&mut sheet, cave, (cell_w + gap) * scale, y, scale);
        }
        save_png(&dir.join("looks.png"), &sheet, 1);

        run.enter_cave(false);
        let focus = *run.caves.seats.keys().next().unwrap_or(&1);
        let floor = cave_seat_frame(&run, focus, 384, 224);
        let patch = crop_floor(&floor);
        let mut dig = Img::new((patch.w * 3 + 12) * 3, (patch.h * 4 + 16) * 3);
        let mut blast = Img::new((patch.w + 4) * 3, (patch.h * 4 + 12) * 3);
        for face in 0..4 {
            for phase in 0..3 {
                let (sprite, fx, fy) = knight_plate(&run, 1, face, false, Some(Tool::Dig(phase)));
                let mut cell = patch.clone();
                cell.stamp(&sprite, patch.w / 2 - fx, patch.h - 8 - fy);
                scale_stamp(&mut dig, &cell, i32::from(phase) * (patch.w + 4) * 3, i32::from(face) * (patch.h + 4) * 3, 3);
            }
            let (sprite, fx, fy) = knight_plate(&run, 2, face, false, Some(Tool::Cast));
            let mut cell = patch.clone();
            cell.stamp(&sprite, patch.w / 2 - fx, patch.h - 8 - fy);
            scale_stamp(&mut blast, &cell, 0, i32::from(face) * (patch.h + 4) * 3, 3);
        }
        save_png(&dir.join("dig-pose.png"), &dig, 1);
        save_png(&dir.join("blast-pose.png"), &blast, 1);

        if run.players.len() >= 2 {
            run.enter_one(2, false);
        }
        let entered = cave_seat_frame(&run, 1, 384, 224);
        save_png(&dir.join("enter.png"), &entered, 1);

        let mut frames = Vec::new();
        let t0 = Instant::now();
        for i in 0..12u64 {
            run.tick = 400 + i;
            let mut input = Input::default();
            input.move_x = 1;
            let mut inputs = BTreeMap::new();
            inputs.insert(1, input);
            run.tick_caves(&inputs);
            let frame = cave_seat_frame(&run, 1, 384, 224);
            save_png(&dir.join(format!("walk-{i:02}.png")), &frame, 1);
            frames.push(frame);
        }
        let walk_ms = t0.elapsed().as_secs_f64() * 1000.0 / 12.0;
        eprintln!("walk frame mean including rules: {walk_ms:.1} ms");

        let t1 = Instant::now();
        for i in 0..60u64 {
            run.tick = 800 + i;
            let _ = cave_seat_frame(&run, 1, 384, 224);
        }
        let draw_us = t1.elapsed().as_micros() as f64 / 60.0;
        eprintln!("mid-walk frame mean: {draw_us:.0} us");
        let _ = std::fs::write(dir.join("timing.txt"), format!("{draw_us:.0}\n"));
        let _ = frames;
    }

    fn crop_floor(im: &Img) -> Img {
        let (x, y, w, h) = (160, 80, 48, 56);
        let mut out = Img::new(w, h);
        for row in 0..h {
            for col in 0..w {
                if let Some(c) = im.get(x + col, y + row) {
                    out.set(col, row, c);
                }
            }
        }
        out
    }

    #[test]
    fn shovel_reads_alone() {
        if std::env::var("ANGEL_CF3C_PROOF").is_err() {
            return;
        }
        let mut run = Run::new(7, 1, None);
        four(&mut run);
        run.enter_one(1, false);
        let dir = std::env::temp_dir().join("delve-proof/cf3c");
        std::fs::create_dir_all(&dir).unwrap();
        let faces = [3u8, 2, 0, 1];
        let fw = 32;
        let fh = 34;
        let scale = 4;
        let gap = 8;
        let mut sheet = Img::new(3 * fw * scale + 2 * gap, 4 * fh * scale + 3 * gap);
        let mut walk = Img::new(4 * fw * scale + 3 * gap, fh * scale);
        let mut east_frames = Vec::new();
        let mut north_frames = Vec::new();
        for (row, face) in faces.iter().copied().enumerate() {
            park(&mut run, face);
            for (col, phase) in [0u8, 1, 2].iter().copied().enumerate() {
                let frame = lone(&run, face, Some(Tool::Dig(phase)), false);
                assert!(has_ink(&frame, WOOD) && has_ink(&frame, BLADE), "face {face} phase {phase}");
                scale_flat(&mut sheet, &frame, (col as i32) * (fw * scale + gap), (row as i32) * (fh * scale + gap), scale);
                if face == 2 {
                    east_frames.push(frame.clone());
                }
                if face == 3 {
                    north_frames.push(frame.clone());
                }
            }
            let carried = lone(&run, face, Some(Tool::Carry), true);
            assert!(has_ink(&carried, WOOD) && has_ink(&carried, BLADE), "carry {face}");
            scale_flat(&mut walk, &carried, (row as i32) * (fw * scale + gap), 0, scale);
        }
        save_flat(&dir.join("shovel-sheet.png"), &sheet, 1);
        save_flat(&dir.join("shovel-walk.png"), &walk, 1);
        let gif_dir = dir.join("gif-frames");
        std::fs::create_dir_all(&gif_dir).unwrap();
        for (i, frame) in east_frames.iter().enumerate() {
            save_flat(&gif_dir.join(format!("east-{i}.png")), frame, 3);
        }
        for (i, frame) in north_frames.iter().enumerate() {
            save_flat(&gif_dir.join(format!("north-{i}.png")), frame, 3);
        }
        let mut input = Input::default();
        input.move_x = 1;
        let mut inputs = BTreeMap::new();
        inputs.insert(1, input);
        run.tick_caves(&inputs);
        let t1 = std::time::Instant::now();
        for i in 0..60u64 {
            run.tick = 800 + i;
            let _ = cave_seat_frame(&run, 1, 384, 224);
        }
        let draw_us = t1.elapsed().as_micros() as f64 / 60.0;
        eprintln!("mid-walk frame mean: {draw_us:.0} us");
        let _ = std::fs::write(dir.join("timing.txt"), format!("{draw_us:.0}\n"));
    }

    fn park(run: &mut Run, face: u8) {
        let (dx, dy) = match face & 3 {
            1 => (-1, 0),
            2 => (1, 0),
            3 => (0, -1),
            _ => (0, 1),
        };
        let exit = caves::exit_cell(run.caves.seed.max(1));
        for y in 12..70 {
            for x in 16..150 {
                if (x - exit.0).abs() + (y - exit.1).abs() < 8 {
                    continue;
                }
                let open = run.caves.cell(x, y).is_some_and(|c| c.open());
                let wall = run.caves.cell(x + dx, y + dy).is_some_and(|c| c.wall());
                if !open || !wall {
                    continue;
                }
                let seat = run.caves.seats.get_mut(&1).unwrap();
                seat.x = x as i16;
                seat.y = y as i16;
                seat.face = face;
                seat.cool = 0;
                return;
            }
        }
        panic!("no faced wall for {face}");
    }

    fn lone(run: &Run, face: u8, tool: Option<Tool>, stepping: bool) -> Img {
        let mut frame = paint_seat(run, 1);
        let seat = run.caves.seats.get(&1).unwrap();
        let at = cave_paint::cell_px(i32::from(seat.x), i32::from(seat.y));
        let cam = cave_paint::camera(feet(seat));
        if let Some(tool) = tool {
            let (plate, fx, fy) = knight_plate(run, 1, face, stepping, Some(tool));
            frame.stamp(&plate, at.0 - cam.0 - fx, at.1 - cam.1 - fy);
        }
        crop_box(&frame, at.0 - cam.0 - 16, at.1 - cam.1 - 22, 32, 34)
    }

    fn crop_box(im: &Img, x: i32, y: i32, w: i32, h: i32) -> Img {
        let mut out = Img::new(w, h);
        for row in 0..h {
            for col in 0..w {
                out.set(col, row, im.get(x + col, y + row).unwrap_or([0, 0, 0]));
            }
        }
        out
    }

    fn has_ink(im: &Img, ink: [u8; 3]) -> bool {
        (0..im.h).any(|y| (0..im.w).any(|x| im.get(x, y) == Some(ink)))
    }

    fn scale_flat(dst: &mut Img, src: &Img, ox: i32, oy: i32, scale: i32) {
        for y in 0..src.h {
            for x in 0..src.w {
                let c = src.get(x, y).unwrap_or([0, 0, 0]);
                for dy in 0..scale {
                    for dx in 0..scale {
                        dst.set(ox + x * scale + dx, oy + y * scale + dy, c);
                    }
                }
            }
        }
    }

    fn save_flat(path: &std::path::Path, im: &Img, scale: i32) {
        let scale = scale.max(1);
        let w = im.w * scale;
        let h = im.h * scale;
        let mut buf = image::RgbaImage::new(w.max(1) as u32, h.max(1) as u32);
        for y in 0..h {
            for x in 0..w {
                let px = im.get(x / scale, y / scale).unwrap_or([0, 0, 0]);
                buf.put_pixel(x as u32, y as u32, image::Rgba([px[0], px[1], px[2], 255]));
            }
        }
        std::fs::create_dir_all(path.parent().unwrap()).ok();
        buf.save(path).expect("png");
    }

    #[test]
    fn print_mid_walk_and_north_dig_frame_cost() {
        let Ok(path) = std::env::var("FX1_FRAME_TIMES") else {
            return;
        };
        let mut run = Run::new(11, 1, Some("Ash"));
        run.enter_one(1, false);
        let walk_start = std::time::Instant::now();
        for i in 0..60 {
            if let Some(seat) = run.caves.seats.get_mut(&1) {
                seat.x = seat.x.wrapping_add(if i % 2 == 0 { 1 } else { -1 });
            }
            let _ = super::paint_seat(&run, 1);
        }
        let walk_ms = walk_start.elapsed().as_secs_f64() * 1000.0 / 60.0;
        if let Some(seat) = run.caves.seats.get_mut(&1) {
            seat.pose_north_dig(run.tick.max(1) as u32);
        }
        let dig_start = std::time::Instant::now();
        let _ = super::paint_seat(&run, 1);
        let dig_ms = dig_start.elapsed().as_secs_f64() * 1000.0;
        let line = format!("walk_mean_ms {walk_ms:.3} north_dig_ms {dig_ms:.3}\n");
        std::fs::write(path, line).expect("frame times");
    }

    #[test]
    fn mine_lines_reach_the_cave_and_other_stone_lines_stay_hidden() {
        assert!(super::cave_notice("A MINE IS SUNK: LIMESTONE NODE 1"));
        assert!(super::cave_notice("A MINE IS SUNK: FREESTONE NODE 2"));
        assert!(super::cave_notice("THE QUARRY WAITS"));
        assert!(!super::cave_notice("+1 STONE"));
        assert!(!super::cave_notice("WARNING: the roof"));
        assert!(!super::cave_notice("a PROSPECTOR waits"));
        assert!(!super::cave_notice("STALKER in the dark"));
        assert!(!super::cave_notice("the FACE of the wall"));
    }
}
