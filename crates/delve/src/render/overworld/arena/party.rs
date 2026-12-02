//! The party along the top of a seat's screen: a card for each knight in
//! it, little more than a framed bust and a name. The bust is a crop of the
//! knight's own figure, head and shoulders, at twice its size; the frame
//! holds their health along its foot (in the ink of their gear) and their
//! mana down its side, rimmed in brass for the seat's own knight. A fallen
//! or away knight's bust goes grey and the card says so. Under the name,
//! a standing knight's wishes left for the delve, as pips (`wish_row`): a
//! gold diamond for each plain wish (a hollow one for none), the super
//! wish's gold star (hollow once spent), and the second floor's spell
//! wish, a blue spark (`hud::SpellPip`): grey on the first floor while it
//! is still to come, lit on the second while held, hollow once said, and
//! gone below it; on the seat's own card, the key that makes them. The
//! band is a strip of its own, on black paper: the room's view starts
//! below it, so nothing in the room is ever under it.

use super::super::chrome::{self, Tone};
use super::*;
use crate::rules::hud::{SpellPip, WishHud};
use crate::rules::{Hero, MAX_MANA};
use std::collections::BTreeMap;

pub const BAND_H: i32 = 28;
pub const HUD_H: i32 = dungeon_map::MINI_BAND_H + 3;
const CROP_W: i32 = 12;
const CROP_H: i32 = 10;
const BUST_K: i32 = 2;
const BUST_W: i32 = CROP_W * BUST_K;
const BUST_H: i32 = CROP_H * BUST_K;
const MANA_W: i32 = 2;
const HEALTH_H: i32 = 3;
const FRAME_W: i32 = 1 + BUST_W + MANA_W + 1;
const FRAME_H: i32 = 1 + BUST_H + HEALTH_H + 1;
const CARD_W: i32 = 92;
const CARD_GAP: i32 = 4;
const NAME_PAD: i32 = 4;
const MARGIN: i32 = 4;

fn spacing(n: i32) -> (i32, i32) {
    if n >= 6 { (2, 2) } else { (CARD_GAP, NAME_PAD) }
}

fn card_width(n: i32) -> i32 {
    let n = n.max(1);
    let (gap, _) = spacing(n);
    CARD_W.min((NATIVE_W - 2 * MARGIN - gap * (n - 1)) / n).max(FRAME_W)
}

fn card_x(i: i32, n: i32) -> i32 {
    MARGIN + i * (card_width(n) + spacing(n).0)
}

pub fn seat_size() -> (u32, u32) {
    (NATIVE_W as u32, (NATIVE_H + BAND_H + HUD_H) as u32)
}

pub fn band_rows(h: i32) -> i32 {
    (h * BAND_H / (NATIVE_H + BAND_H + HUD_H)).max(0)
}

pub fn hud_rows(h: i32) -> i32 {
    (h * HUD_H / (NATIVE_H + BAND_H + HUD_H)).max(0)
}

pub fn view_rows(h: i32) -> i32 {
    (h - band_rows(h) - hud_rows(h)).max(0)
}

fn cave_keys(out: &mut Img, run: &Run, id: u32) {
    use super::super::ink::text_width;
    if let Some(seat) = run.caves.field_of(id).seats.get(&id) {
        let depth = run.caves.depth_of(id).unwrap_or(0);
        let place = if depth == 0 { "CAVE".to_string() } else { format!("L{depth}") };
        let pack = format!("PACK {}/{}", seat.holds() - seat.room(), seat.holds());
        for (r, word) in [place, pack].iter().enumerate() {
            out.text(NATIVE_W - SIDE - text_width(word), 6 + r as i32 * 12, word, 'h');
        }
    }
    let charges = run.home.strata.charges;
    let depth = run.caves.depth_of(id).unwrap_or(0);
    let field = run.caves.field_of(id);
    let at = field.seats.get(&id).map(|s| (i32::from(s.x), i32::from(s.y)));
    let ground = field.ground();
    let near = |c: (i32, i32)| at.is_some_and(|a| (a.0 - c.0).abs().max((a.1 - c.1).abs()) <= 2);
    let head_here = at.and_then(|a| run.home.strata.heads.iter().find(|h| h.layer == depth && (i32::from(h.front.0) - a.0).abs().max((i32::from(h.front.1) - a.1).abs()) <= 1));
    let second: Vec<(&str, String)> = if near(ground.way_down()) || (depth > 0 && near(ground.way_up())) {
        use crate::rules::caves::strata::{DEEPEST, tier_of};
        let at_down = near(ground.way_down());
        let below = depth + 1;
        let deepest = depth >= DEEPEST;
        let open = !deepest && below <= run.caves.sunk.max(1);
        let step = if at_down { below } else { depth.saturating_sub(1) };
        let rides = (!at_down || open) && run.ride_to(depth, at_down) != step;
        let mut row: Vec<(&str, String)> = Vec::new();
        if rides {
            row.push(("SPACE", "LIFT".into()));
        }
        let tier = field.seats.get(&id).map_or(0, |s| s.tool_tier());
        if at_down && deepest {
            row.push(("", "THE DEEPEST: NO WAY ON".into()));
        } else if at_down && !open && tier < tier_of(below) {
            row.push(("SHAFT", format!("WANTS A TIER {} PICK", tier_of(below))));
        } else if at_down && !open {
            row.push(("E", "SINK A SHAFT, SWING BY SWING".into()));
        } else {
            row.push(("E", if at_down { "DOWN" } else { "UP" }.into()));
        }
        row
    } else if let Some(h) = head_here {
        if h.track.len() >= 2 && h.carts > 0 { vec![("SPACE", "CART RUN".into()), ("E", "TAKE THE PILE".into())] } else { vec![("HOLD E", "TRACK, THEN CARTS".into())] }
    } else if run.home.strata.heads.is_empty() && depth == 0 {
        let word = if run.home.strata.deepest == 0 { "FOLLOW WAY DOWN TO THE OLD SHAFT" } else { "THE OLD SHAFT: STAND STILL ON IT" };
        vec![("NEXT", word.into())]
    } else if run.home.strata.heads.is_empty() {
        vec![("NEXT", "FIND A VEIN, HOLD E UNDER IT".into())]
    } else if run.home.strata.heads.iter().any(|h| h.track.is_empty() && !h.worked_out()) {
        vec![("NEXT", "A HEAD WANTS TRACK: HOLD E AT IT".into())]
    } else if run.home.strata.heads.iter().any(|h| h.carts == 0 && !h.worked_out()) {
        vec![("NEXT", "A HEAD WANTS A CART: HOLD E AT IT".into())]
    } else {
        vec![("NEXT", "CARTS CARRY ORE UP".into())]
    };
    let taught = run.home.strata.heads.iter().any(|h| h.who == id);
    let e = if taught { "TAKE · BUILD" } else { "TAP: TAKE · HOLD: BUILD" };
    let mut first: Vec<(&str, String)> = vec![("Q/F", "DIG".into()), ("SPC", "ROLL".into()), ("E", e.into()), ("X", format!("CHARGE ({charges})"))];
    let mut second = second;
    if let Some(a) = at {
        if let Some(e) = run.elevator_top(depth, a) {
            second = vec![("SPACE", format!("ELEVATOR DOWN TO LAYER {}", e.layer + 1))];
        } else if let Some(e) = run.elevator_foot(depth, a) {
            second = vec![("SPACE", format!("ELEVATOR UP TO LAYER {}", e.layer))];
        } else if field.laying.contains_key(&id) {
            second = vec![("LET GO OF E", format!("END THE LINE ({} TRACK LEFT)", run.home.strata.track))];
        } else if run.home.strata.handlines.iter().any(|l| l.layer == depth && l.ride.is_none() && l.cells.len() >= 2 && (l.cart_cell().0 - a.0).abs().max((l.cart_cell().1 - a.1).abs()) <= 1) {
            second = vec![("SPACE", "RIDE THE LINE".into())];
        } else if depth > 0 && run.home.strata.cages > 0 && field.knock.is_none() {
            second.push(("HOLD E", format!("HANG A CAGE ({} CARRIED)", run.home.strata.cages)));
        } else if depth > 0 && run.home.strata.track > 0 && field.knock.is_none() {
            second.push(("HOLD E", format!("LAY TRACK AS YOU WALK ({})", run.home.strata.track)));
        }
    }
    if let Some(cage) = field.cage.as_ref().filter(|_| field.knock.is_none()) {
        if at.is_some_and(|a| (a.0 - i32::from(cage.x)).abs().max((a.1 - i32::from(cage.y)).abs()) <= 4) {
            second = vec![("STAND STILL", format!("IN THE CAGE: DOWN TO FLOOR {}", cage.floor))];
        }
    }
    if let Some(k) = field.knock.as_ref() {
        let magic = field.seats.get(&id).map(|s| s.magic).unwrap_or(0);
        first = vec![("Q/F", "STRIKE".into()), ("SPC", "ROLL".into()), ("1", format!("BOLT ({magic})")), ("X", format!("CHARGE ({charges})"))];
        let by_cart = at.is_some_and(|a| k.rails.iter().any(|r| r.ride.is_none() && (r.cart_cell().0 - a.0).abs().max((r.cart_cell().1 - a.1).abs()) <= 1));
        let rock = field.seats.get(&id).map(crate::rules::Run::rock_carried).unwrap_or(0);
        second = if at.is_some_and(|a| k.chest_by(a).is_some()) {
            vec![("E", "OPEN THE CHEST".into())]
        } else if at.is_some_and(|a| k.mouth_by(a).is_some()) {
            vec![("HOLD E", format!("STOP THE MOUTH: {} ROCK ({rock} CARRIED)", crate::rules::caves::knocking::STOP_STONE))]
        } else if by_cart {
            vec![("SPACE", "RIDE THE CART: IT RUNS THEM DOWN".into())]
        } else if k.owed() > 0 {
            vec![("E", "TAP: NEXT · HOLD: BREAK IT OPEN AHEAD".into())]
        } else if near(ground.way_up()) {
            vec![("STAND STILL", "UP: LEAVE THE KNOCKING".into())]
        } else {
            if k.guardian().is_some() {
                vec![("NEXT", "FELL THE OLD KNOCKER: OUT OF ITS RING, BOLTS AND CHARGES".into())]
            } else {
                let left = k.next_level().map(|n| n.saturating_sub(k.kills)).unwrap_or(crate::rules::caves::knocking::GUARDIAN_AT.saturating_sub(k.kills));
                let what = if k.next_level().is_some() { "FOR A PIECE OF THE DARK" } else { "TILL THE OLD KNOCKER COMES" };
                vec![("NEXT", format!("KNOCK {left} MORE DOWN {what}"))]
            }
        };
    }
    for (r, row) in [first, second].iter().enumerate() {
        let y = 6 + r as i32 * 12;
        let mut x = SIDE;
        for (key, what) in row.iter() {
            let dim = *key == "X" && charges == 0;
            out.text(x, y, key, if dim { 'g' } else { 't' });
            x += text_width(key) + 4;
            out.text(x, y, what, if dim { 'g' } else { 'J' });
            x += text_width(what) + 12;
        }
    }
}

pub fn hud_band(run: &Run, focus: Option<u32>) -> Img {
    use super::super::ink::{GLYPH_ADVANCE, text_width};
    if let Some(hud) = super::deathmatch::hud_band(run, focus) { return hud; }
    let mut out = Img::new(NATIVE_W, HUD_H);
    for x in 0..NATIVE_W {
        out.put(x, 0, 'K');
    }
    if run.floor_plate(focus).is_some() {
        return out;
    }
    if let Some(id) = focus.filter(|id| run.caves.inside(*id)) {
        cave_keys(&mut out, run, id);
        return out;
    }
    let mut right = NATIVE_W - SIDE;
    if let Some(mini) = dungeon_map::band_minimap(run, focus) {
        let mx = NATIVE_W - MINI_W_BAND - 4;
        out.stamp(&mini, mx, (HUD_H - mini.h + 1) / 2);
        let cw = text_width("MAP");
        let cx = mx - 4 - cw;
        out.text(cx + (cw - text_width(dungeon_map::KEY)) / 2, HUD_H / 2 - 9, dungeon_map::KEY, 't');
        out.text(cx, HUD_H / 2 + 1, "MAP", 'J');
        right = cx - 4;
        debug_assert_eq!(right, bar_right(true));
    }
    let mut free = (SIDE, right);
    if let Some(id) = tray::shown(run, focus) {
        let keys = crate::rules::hud::Keys::of(id, focus.is_none());
        if let Some((bar, (x0, x1))) = tray::image_with_free(run, id, &keys, right - SIDE) {
            out.stamp(&bar, SIDE, BAR_TOP);
            free = (SIDE + x0, SIDE + x1);
        }
        if let Some(hud) = run.hud(id, &keys)
            && let Some(corpses) = hud.corpses
        {
            let span = (free.1 - free.0 - 6).max(0);
            if span >= 30 {
                let x = free.0 + 3;
                let label = format!("CORPSES {}", corpses.state);
                let label = if text_width(&label) <= span { label } else { corpses.state };
                out.text(x, 3, &label, 'Y');
                out.rect(x, 12, span, 3, 'K');
                out.rect(x, 12, (span as f32 * corpses.fill) as i32, 3, 'C');
                match hud.golem.as_ref() {
                    Some(golem) if golem.state == "down" => {
                        let label = format!("{} DOWN", golem.name.to_uppercase());
                        let label = if text_width(&label) <= span { label } else { "GOLEM DOWN".into() };
                        if text_width(&label) <= span { out.text(x, 18, &label, '7'); }
                    }
                    Some(golem) => {
                        let label = format!("{} {}", golem.name.to_uppercase(), golem.state);
                        let label = if text_width(&label) <= span { label } else { format!("GOLEM {}", golem.state) };
                        if text_width(&label) <= span { out.text(x, 18, &label, 'h'); }
                        let flare = run.minions.graves.get(&id).and_then(|g| g.soaked)
                            .is_some_and(|s| run.tick.saturating_sub(s.tick) < u64::from(crate::rules::minions::SOAK_SHOWN));
                        out.rect(x, 26, span, 2, 'K');
                        out.rect(x, 26, (span as f32 * golem.fill) as i32, 2, if flare { 'W' } else { 'Y' });
                    }
                    None if run.minions.graves.get(&id).is_some_and(|g| g.crumbled.is_some()) => {
                        let label = "GOLEM FELL";
                        if text_width(label) <= span { out.text(x, 18, label, '7'); }
                    }
                    None => {
                        let label = "HOLD G: GOLEM";
                        if text_width(label) <= span { out.text(x, 18, label, 'h'); }
                    }
                }
                if let Some(wall) = hud.skeleton_wall {
                    let key = if wall.key == "Space" { "SPC" } else { &wall.key };
                    let state = wall.state.strip_suffix(" up").unwrap_or(&wall.state).to_uppercase();
                    let label = format!("{key} WALL {state}");
                    if text_width(&label) <= span { out.text(x, 29, &label, 'i'); }
                }
                return out;
            }
        }
    }
    if let Some(sign) = kingdom::band_sign(run, focus) {
        let x = free.0 + (free.1 - free.0 - sign.w) / 2;
        out.stamp(&sign, x.max(SIDE), (HUD_H - sign.h + 1) / 2);
    } else if let Some((line, lit)) = hold_line(run, focus) {
        let room = free.1 - free.0 - 4;
        let mut lines: Vec<String> = Vec::new();
        for word in line.split_whitespace() {
            match lines.last_mut() {
                Some(last) if text_width(&format!("{last} {word}")) <= room => {
                    last.push(' ');
                    last.push_str(word);
                }
                _ => lines.push(word.to_string()),
            }
        }
        lines.truncate(3);
        let step = 9;
        let top = (HUD_H - (lines.len() as i32 * step - 2)) / 2 + 1;
        for (i, text) in lines.iter().enumerate() {
            let fits = (room + 1) / GLYPH_ADVANCE;
            let text: String = text.chars().take(fits.max(0) as usize).collect();
            let x = free.0 + (free.1 - free.0 - text_width(&text)) / 2;
            out.text(x, top + i as i32 * step, &text, if lit { 'T' } else { 'h' });
        }
    }
    out
}

const MINI_W_BAND: i32 = dungeon_map::MINI_W;
const SIDE: i32 = 6;
const BAR_TOP: i32 = (HUD_H - tray::ROW_H + 1) / 2;

fn bar_right(minimap: bool) -> i32 {
    use super::super::ink::text_width;
    if minimap {
        NATIVE_W - MINI_W_BAND - 4 - 4 - text_width("MAP") - 4
    } else {
        NATIVE_W - SIDE
    }
}

pub fn hand_plates(run: &Run, focus: Option<u32>, w: i32, h: i32) -> Vec<(usize, (i32, i32, i32, i32))> {
    if run.deathmatch_showing() { return Vec::new(); }
    if run.floor_plate(focus).is_some() {
        return Vec::new();
    }
    if focus.is_some_and(|id| run.caves.inside(id)) {
        return Vec::new();
    }
    let Some(id) = tray::shown(run, focus) else {
        return Vec::new();
    };
    let k = (w / NATIVE_W).max(1);
    let top = h - HUD_H * k;
    let keys = crate::rules::hud::Keys::of(id, focus.is_none());
    let right = bar_right(dungeon_map::band_minimap_shown(run, focus));
    tray::hand_plates(run, id, keys, right - SIDE)
        .into_iter()
        .map(|(slot, (x, y, pw, ph))| (slot, ((SIDE + x) * k, top + (BAR_TOP + y) * k, pw * k, ph * k)))
        .collect()
}

pub fn band(run: &Run, focus: Option<u32>) -> Img {
    band_of(run, focus, None)
}

pub fn band_of(run: &Run, focus: Option<u32>, party: Option<&BTreeMap<u32, Hero>>) -> Img {
    if let Some(band) = super::deathmatch::band(run) { return band; }
    let mut out = Img::new(NATIVE_W, BAND_H);
    if run.floor_plate(focus).is_some() {
        return out;
    }
    let roster = party.unwrap_or(&run.players);
    let knights: Vec<(u32, &Hero)> = roster
        .iter()
        .filter(|(_, h)| !h.absent)
        .map(|(&id, h)| (id, h))
        .collect();
    if knights.is_empty() {
        return out;
    }
    let n = knights.len() as i32;
    let w = card_width(n);
    let own = focus.filter(|id| roster.contains_key(id));
    for (i, (id, hero)) in knights.into_iter().enumerate() {
        let x = card_x(i as i32, n);
        let unmade = hero.unmade(&run.book);
        let wish = (wish_of(run, id, hero), SpellPip::of(run, hero));
        card(&mut out, (x, 1, w, spacing(n).1), id, hero, own == Some(id), wish, unmade, run.caves.inside(id));
    }
    for x in 0..NATIVE_W {
        out.put(x, BAND_H - 1, 'K');
    }
    out
}

fn wish_of(_run: &Run, _id: u32, hero: &Hero) -> WishHud {
    WishHud::of(hero)
}

fn struck_card(out: &mut Img, (x, y, hy, span, lit): (i32, i32, i32, i32, i32), hero: &Hero) {
    use crate::motion::flash;
    use crate::rules::spectacle::STRUCK;
    if hero.struck == 0 || hero.hp == 0 {
        return;
    }
    let age = STRUCK.saturating_sub(hero.struck);
    if flash(age, 2, 2) {
        out.rect(x + 1, hy, lit, HEALTH_H, 'w');
    }
    if age < 8 && lit > 0 && lit < span {
        out.rect(x + lit, hy, 1, HEALTH_H, if age < 4 { 'c' } else { 'V' });
    }
    let rim = match age {
        0..=2 => Some('7'),
        3..=5 => Some('8'),
        _ => None,
    };
    if let Some(ink) = rim {
        for dx in 1..FRAME_W - 1 {
            out.put(x + dx, y, ink);
            out.put(x + dx, y + FRAME_H - 1, ink);
        }
        for dy in 1..FRAME_H - 1 {
            out.put(x, y + dy, ink);
            out.put(x + FRAME_W - 1, y + dy, ink);
        }
    }
}

fn card(
    out: &mut Img,
    (x, y, w, pad): (i32, i32, i32, i32),
    id: u32,
    hero: &Hero,
    own: bool,
    (wish, spell): (WishHud, Option<SpellPip>),
    unmade: bool,
    in_cave: bool,
) {
    let fallen = hero.hp == 0;
    let away = hero.away || hero.stone;
    let rim = if own { chrome::BRASS_RIM } else { chrome::COLD_RIM };
    chrome::shaped(out, (x, y, FRAME_W, FRAME_H), &[1], Tone::WELL.rimmed(rim), false);
    let figure = super::knights::portrait(hero, id);
    let bust = bust(&figure);
    let bust = if fallen || away { super::sprites::stone(&bust) } else { bust };
    out.stamp(&bust, x + 1, y + 1);
    let mana = if fallen || away { 0.0 } else { (hero.mana / MAX_MANA).clamp(0.0, 1.0) };
    let (mx, lit) = (x + 1 + BUST_W, (mana * BUST_H as f32).round() as i32);
    out.rect(mx, y + 1, MANA_W, BUST_H, 'K');
    out.rect(mx, y + 1 + BUST_H - lit, MANA_W, lit, 'z');
    let health = if fallen || hero.max_hp == 0 { 0.0 } else { hero.hp as f32 / hero.max_hp as f32 };
    let fill = match hero.gear {
        0 => '2',
        1 => '4',
        _ => '7',
    };
    let (hy, span) = (y + 1 + BUST_H, BUST_W + MANA_W);
    out.rect(x + 1, hy, span, HEALTH_H, 'K');
    let lit = (health.clamp(0.0, 1.0) * span as f32).ceil() as i32;
    out.rect(x + 1, hy, lit, HEALTH_H, if away { 'J' } else { fill });
    struck_card(out, (x, y, hy, span, lit), hero);
    let seat = seat_ink(id);
    for dx in FRAME_W / 2 - 3..FRAME_W / 2 + 3 {
        out.put(x + dx, y, seat);
    }
    let tx = x + FRAME_W + pad;
    let room = (x + w - tx).max(0);
    let named = hero.shown_name().to_uppercase();
    let fits = (room + 1) / super::super::ink::GLYPH_ADVANCE;
    let take = fits.max(0) as usize;
    let name: String = if named.chars().count() <= take {
        named
    } else {
        named.chars().take(take).collect()
    };
    out.text(tx, y + 3, &name, if own { 'O' } else if fallen || away { 'J' } else { 'i' });
    let word = if in_cave {
        Some((if super::super::ink::text_width("IN THE CAVE") <= room { "IN THE CAVE" } else { "IN CAVE" }, 'h'))
    } else if fallen {
        Some((if super::super::ink::text_width("FALLEN") <= room { "FALLEN" } else { "DOWN" }, '7'))
    } else if hero.away {
        Some(("AWAY", 'h'))
    } else if hero.stone {
        Some(("STONE", 'h'))
    } else if hero.vigil {
        Some(("VIGIL", 'h'))
    } else {
        None
    };
    if let Some((word, ink)) = word {
        let word: std::borrow::Cow<str> = if word.chars().count() <= take {
            std::borrow::Cow::Borrowed(word)
        } else {
            std::borrow::Cow::Owned(word.chars().take(take).collect())
        };
        out.text(tx, y + 14, &word, ink);
    } else if wish != WishHud::Fallen {
        if unmade && hero.wishes > 0 {
            let n = wish.remaining();
            let long = if own { format!("MAKE ME {n} T") } else { format!("MAKE ME {n}") };
            let label = [long, format!("MAKE {n}"), format!("M{n}")]
                .into_iter()
                .find(|l| l.chars().count() as i32 <= fits)
                .unwrap_or_else(|| format!("M{n}"));
            out.text(tx, y + 14, &label, 'O');
        } else {
            wish_row(out, (tx, y + 15), room, hero, spell, own);
        }
    }
}

const PIP: [&str; 5] = ["..t..", ".OOO.", "OOOOO", ".OOO.", "..O.."];
const PIP_NONE: [&str; 5] = ["..J..", ".J.J.", "J...J", ".J.J.", "..J.."];
const SUPER: [&str; 5] = ["..5..", "55655", ".565.", ".5.5.", "5...5"];
const SUPER_NONE: [&str; 5] = ["..J..", "JJ.JJ", ".J.J.", ".J.J.", "J...J"];
const SPARK: [&str; 5] = ["..2..", ".323.", "22w22", ".323.", "..2.."];
const SPARK_COMING: [&str; 5] = ["..h..", "..h..", "hhJhh", "..h..", "..h.."];
const SPARK_SAID: [&str; 5] = ["..J..", "..J..", "JJ.JJ", "..J..", "..J.."];

fn wish_row(out: &mut Img, (x, y): (i32, i32), room: i32, hero: &Hero, spell: Option<SpellPip>, own: bool) {
    use super::super::ink::text_width;
    let n = hero.wishes.saturating_add(hero.fairy_wishes);
    let star = hero.great_wishes > 0;
    let lit = spell == Some(SpellPip::Held);
    let any = n > 0 || star || lit || hero.star_wish;
    let icons = 6 + if spell.is_some() { 8 } else { 0 };
    let key = if own && any { 4 + text_width("T") } else { 0 };
    let pips = if n == 0 { 5 } else { i32::from(n) * 6 - 1 };
    let (counted, plain_w) = if pips + 3 + icons <= room {
        (false, pips)
    } else {
        (true, 5 + 2 + text_width(&n.to_string()))
    };
    let key = if plain_w + 3 + icons + key <= room { key } else { 0 };
    let mut px = x;
    let stamp = |out: &mut Img, rows: &[&str; 5], px: i32| out.stamp(&Img::from_rows(rows), px, y);
    if n == 0 {
        stamp(out, &PIP_NONE, px);
        px += 6;
    } else if counted {
        stamp(out, &PIP, px);
        px = out.text(px + 7, y - 1, &n.to_string(), 'O') + 1;
    } else {
        for k in 0..i32::from(n) {
            stamp(out, &PIP, px + k * 6);
        }
        px += i32::from(n) * 6;
    }
    px += 2;
    stamp(out, if star { &SUPER } else { &SUPER_NONE }, px);
    px += 8;
    if let Some(spell) = spell {
        let rows = match spell {
            SpellPip::Held => &SPARK,
            SpellPip::Coming => &SPARK_COMING,
            SpellPip::Spent => &SPARK_SAID,
        };
        stamp(out, rows, px);
        px += 8;
    }
    if key > 0 {
        out.text(px + 1, y - 1, "T", 'O');
    }
}

pub(super) fn bust(figure: &Img) -> Img {
    let top = (0..figure.h).find(|&y| (0..figure.w).any(|x| figure.get(x, y).is_some())).unwrap_or(0);
    let inked: Vec<i32> = (0..figure.w).filter(|&x| figure.get(x, top).is_some()).collect();
    let crown = match (inked.first(), inked.last()) {
        (Some(a), Some(b)) => (a + b + 1) / 2,
        _ => figure.w / 2,
    };
    let x0 = crown - CROP_W / 2;
    let mut out = Img::new(BUST_W, BUST_H);
    for y in 0..BUST_H {
        for x in 0..BUST_W {
            if let Some(c) = figure.get(x0 + x / BUST_K, top + y / BUST_K) {
                out.set(x, y, c);
            }
        }
    }
    out
}

pub(super) fn seat_ink(id: u32) -> char {
    super::knights::seat_cloth(id)
}

pub fn lift(scene: RoomScene, run: &Run, focus: Option<u32>) -> RoomScene {
    lift_with(scene, run, focus, &MapView::default())
}

pub fn lift_with(mut scene: RoomScene, run: &Run, focus: Option<u32>, map: &MapView) -> RoomScene {
    let k = (scene.view.0 / NATIVE_W).max(1);
    let (rows, hud) = (BAND_H * k, HUD_H * k);
    let view_h = scene.view.1;
    let band = scaled(&band_of(run, focus, map.party.as_ref()), k);
    let mut screen = Img::new(scene.view.0, view_h + rows + hud);
    screen.stamp(&Img::black(scene.view.0, rows), 0, 0);
    screen.stamp(&band, 0, 0);
    screen.stamp(&scene.screen, 0, rows);
    if let Some(overlay) = dungeon_map::overlay(run, focus, map) {
        screen.stamp(&scaled(&overlay, k), 0, rows);
    }
    screen.stamp(&Img::black(scene.view.0, hud), 0, rows + view_h);
    screen.stamp(&scaled(&hud_band(run, focus), k), 0, rows + view_h);
    scene.screen = screen;
    scene.view.1 += rows + hud;
    scene.camera.1 -= rows as f32;
    if let Some([vx, vy, vw, vh]) = scene.veil {
        scene.veil = Some([vx, vy + rows, vw, vh]);
    }
    scene
}

pub fn lift_frame(frame: &Img, run: &Run, focus: Option<u32>) -> Img {
    lift_frame_with(frame, run, focus, &MapView::default())
}

pub fn lift_frame_with(frame: &Img, run: &Run, focus: Option<u32>, map: &MapView) -> Img {
    let k = (frame.w / NATIVE_W).max(1);
    let (rows, hud) = (BAND_H * k, HUD_H * k);
    let mut out = Img::black(frame.w, frame.h + rows + hud);
    out.stamp(&scaled(&band_of(run, focus, map.party.as_ref()), k), 0, 0);
    out.stamp(frame, 0, rows);
    if let Some(overlay) = dungeon_map::overlay(run, focus, map) {
        out.stamp(&scaled(&overlay, k), 0, rows);
    }
    out.stamp(&scaled(&hud_band(run, focus), k), 0, rows + frame.h);
    out
}

fn scaled(im: &Img, k: i32) -> Img {
    if k <= 1 {
        return im.clone();
    }
    let mut out = Img::new(im.w * k, im.h * k);
    for y in 0..out.h {
        for x in 0..out.w {
            if let Some(c) = im.get(x / k, y / k) {
                out.set(x, y, c);
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "../../../../tests/render/arena__party__tests.rs"]
mod tests;
