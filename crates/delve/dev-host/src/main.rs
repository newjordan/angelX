//! `delve-dev-host`: the Delve on angel-serve without the cockpit, for
//! trying its client (`angel_delve::client`) in a browser and natively.
//!
//! ```text
//! delve-dev-host [--port 8820] [--bind 127.0.0.1] [--bundle DIR] [--key KEY]
//!                [--scene fight|boss|kingdom|night|first|volley|cinder|latch|mossbell|brasswake|rafterwake|pennon|forest|lanternward|moonfall|bannerpeak|griffinwing|lightgallop|hall|book-hop|drift|works|works-won|works-small|works-big|works-castle|works-face|works-block|works-old|works-gate] [--boss ID] [--snapshot-hz 30]
//!                [--bots N] [--bots-after SECS] [--bots-draw] [--log SECS]
//!                [--dev] [--tune FILE] [--snapshot FILE] [--squad-fixture] [--idle-bots]
//!                [--depth N] [--beat-every SECS] [--grant-after SECS] [--night-dir DIR]
//!                [--newbie SEED]
//! ```
//!
//! **Development only.** It runs a fresh `Run` and steps it with each
//! seat's `DelveCmd`, publishes `wire::publish`'s tree through
//! `wire::seat_tree` and sends the run's sounds as events. It settles
//! nothing into a realm: the run's outboxes (bank, orders, feats, the
//! triumph) are emptied and dropped each tick, the chorus is not run, and
//! no checkpoint is written. The cockpit's own `DelveServer` does all that.
//!
//! - `--scene fight`: the busy crypt fight. Knights do not fall
//!   (their health is topped up each tick) and the room fills again when it
//!   is cleared, so a fight can be measured for as long as it takes.
//! - `--squad-fixture`: opt-in sustained benchmark: selected level-8 squires of
//!   all kinds (cycled by seat), heroes/squires/foes healed each tick. Use with
//!   `--snapshot` for the exact heavy seeded fight. No persistence or settlement.
//! - `--scene boss`: a live guardian fight; `--boss ID` selects it (default Grinwick).
//! - `--scene kingdom`: the kingdom, at the ranch.
//! - `--scene first`: a fresh run's first room.
//! - `--bots N` joins N native clients (`Runtime<DelveClient>`) after
//!   `--bots-after` seconds, so a browser that joined first holds seat 0.
//!   They walk, aim and fire about, and each prints what it was sent; with
//!   `--bots-draw` they draw every frame too, and print its time.
//! - `--depth N`: the scene's room on floor N of the delve, in that floor's
//!   pack (floor 4 and below stand up in 3D, docs/WORLD-3D.md "Deeper
//!   floors"); `--beat-every SECS` plays the beat of coming down into the
//!   deep again every SECS seconds, to watch and measure it.
//! - `--dev`: any page may set the Delve's knobs from its dev panel (F2),
//!   not only the host; `--tune FILE` keeps the knobs moved there
//!   (`angel_delve::rules::tune`) and starts from them next time.
//! - `--scene live`: a delve begun as the live box begins one (the
//!   Sozzled Griffin, a naked start, open floors unless `ANGEL_DELVE_OPEN=0`);
//!   `--newbie SEED` puts the first-session beginner at its first seat
//!   (`angel_delve::first_session`), so a browser seated there watches a new
//!   player's first ten minutes as their own screen shows them.
//! - `--grant-after SECS`: stand in for the cockpit's grant runners. Words
//!   the phrasebook does not know are offered on the scroll, and a wish
//!   spent on them lands SECS seconds later as a known wish, with the wish
//!   altar's lamp smoking meanwhile (`rules::altar`).

use angel_delve::client::DelveClient;
use angel_delve::render::overworld::arena::testing;
use angel_delve::rules::command::DelveCmd;
use angel_delve::rules::{HZ, Phase, Run};
use angel_delve::settings::{self, Settings};
use angel_delve::wire::{self, Event, Hear, Params};
use angel_net::client::{Frame, GameClient, Runtime, Status, View};
use angel_net::codec::Malformed;
use angel_net::doc::value::Value;
use angel_net::input::{Hands, button};
use angel_net::proto::{ToClient, Welcome};
use angel_serve::client::WsClient;
use angel_serve::link::qr;
use angel_serve::ws::{Message, code};
use angel_serve::{ClientBundle, DocRep, DocTick, DocView, Events, GameServer, Rates, ServeConfig, Server};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};
mod night;
mod record;
mod works;

static IDLE_BOTS: AtomicBool = AtomicBool::new(false);
/// Set by SIGTERM or SIGINT on a night host: the next tick writes the night's
/// last checkpoint and the host exits (`Night::final_save`).
static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_stop(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

#[derive(Clone, Copy, PartialEq)]
enum Scene {
    Fight,
    Boss,
    Kingdom,
    Night,
    First,
    Volley,
    Cinder,
    Latch,
    Mossbell,
    Brasswake,
    Rafterwake,
    Pennon,
    Forest,
    Adventure(&'static str),
    Hall,
    BookHop,
    Drift,
    Live,
    Cave,
    Mouth,
    Strata,
    Gate,
    Woods,
    Works(&'static str),
}

impl Scene {
    fn run(self, boss: &str) -> Run {
        match self {
            Scene::Fight => testing::fight(),
            Scene::Boss => testing::boss(boss),
            Scene::Kingdom => testing::kingdom(),
            Scene::Night => { let mut run = Run::new(7, 1, None); run.come_to_the_gate(); run.walk_kingdom(None); run },
            Scene::First => Run::new(7, 1, None),
            Scene::Live => angel_delve::first_session::live_start_first(1, 1),
            Scene::Cave => {
                let mut run = Run::new(7, 1, None);
                run.enter_cave(false);
                run
            }
            Scene::Mouth => {
                let mut run = Run::at_home(7, 1, None, Default::default(), Default::default());
                let m = angel_delve::rules::caves::sites::home_mouth_tile();
                run.walk_kingdom(Some((i32::from(m.0), i32::from(m.1))));
                for hero in run.players.values_mut() {
                    hero.stone = false;
                }
                run
            }
            Scene::Strata => {
                let mut run = Run::new(7, 1, None);
                run.caves.sunk = 5;
                run.home.strata.sunk = 5;
                run.enter_cave(false);
                run.move_to_layer(1, 3);
                run
            }
            Scene::Woods => {
                let mut run = Run::at_home(7, 1, None, Default::default(), Default::default());
                let (bx, by) = angel_delve::rules::timber::block_spot();
                let tile = angel_delve::rules::TILE_UNITS;
                run.walk_kingdom(Some(((bx / tile) as i32 + 1, (by / tile) as i32 + 2)));
                run
            }
            Scene::Gate => {
                let mut run = Run::at_home(7, 1, None, Default::default(), Default::default());
                run.come_to_the_gate();
                run
            }
            Scene::Works(name) => works::run(name),
            Scene::Volley => {
                let mut run = testing::fight();
                run.enemies.clear();
                run.projectiles.clear();
                run
            }
            Scene::Cinder => Run::cinder_for_test(),
            Scene::Latch => Run::latch_for_test(),
            Scene::Brasswake => Run::brasswake_for_test(),
            Scene::Rafterwake => Run::rafterwake_for_test(),
            Scene::Pennon => Run::pennon_for_test(),
            Scene::Forest => Run::forest_road_for_test(),
            Scene::Adventure(slug) => Run::roundtable_for_test(slug).expect("a Round Table adventure"),
            Scene::Mossbell => Run::mossbell_for_test(),
            Scene::Hall => testing::hall(),
            Scene::BookHop => testing::book_hop(),
            Scene::Drift => {
                let mut run = angel_delve::render::overworld::arena::race3d::testing::racing(angel_delve::rules::race3d::Course::Touge, 1);
                run.floor_plates.clear();
                run.race3d.as_mut().unwrap().t = 0;
                run
            },
        }
    }
}

struct DevDelve {
    run: Run,
    scene: Scene,
    squad_fixture: bool,
    room: usize,
    snapshot_hz: u32,
    publisher: wire::Publisher,
    tune: angel_delve::rules::tune::Tune,
    freeze_count: u32,
    frozen_ticks: u32,
    freeze_streak: u32,
    longest_freeze: u32,
    beat_every: Option<u32>,
    grant_after: Option<u32>,
    granting: Vec<(u64, angel_delve::rules::genie::Asked)>,
    newbie: Option<angel_delve::first_session::Driver>,
    watched: bool,
    night: Option<night::Night>,
    rec: Option<record::Recorder>,
    rec_tick: u32,
    replaying: bool,
}

impl DevDelve {
    fn stand_in_grants(&mut self) {
        let Some(secs) = self.grant_after else { return };
        for asked in std::mem::take(&mut self.run.asked) {
            self.run.lamp_sent(asked.knight, &asked.words);
            self.granting.push((self.run.tick + u64::from(secs * HZ), asked));
        }
        let due: Vec<_> = self.granting.iter().filter(|(at, _)| *at <= self.run.tick).cloned().collect();
        self.granting.retain(|(at, _)| *at > self.run.tick);
        for (_, asked) in due {
            let deck = self.run.players.get(&asked.knight).map(|h| h.deck.clone()).unwrap_or_default();
            let book = angel_delve::rules::phrasebook::book();
            if asked.cosmetic {
                let wish = angel_delve::rules::phrasebook::find(&asked.words);
                let worn = wish.iter().chain(book.iter()).find_map(|w| (0..w.tiers.len()).rev()
                    .find_map(|tier| w.card(tier).ok().filter(|c| c.looks.worn.is_some())));
                if let Some(mut card) = worn {
                    if asked.cosmetic_name.is_empty() {
                        let _ = self.run.wear_mirror_card(asked.knight, &asked.words, &card);
                    } else {
                        card.id = angel_delve::rules::cosmetic_wish::key(&asked.cosmetic_name);
                        card.text = asked.words.clone();
                        self.run.update_mirror_paint(&card);
                    }
                }
                continue;
            }
            let wish = angel_delve::rules::phrasebook::find_for(&asked.words, &deck)
                .or_else(|| book.iter().find(|w| w.next_tier(&deck).is_some() && self.run.clone().grant(asked.knight, w).is_ok()).cloned());
            let granted = wish.map(|w| {
                let was = self.run.aim_wish(asked.knight, &w, asked.target);
                let granted = self.run.grant(asked.knight, &w);
                if granted.is_err() {
                    self.run.aim_wish(asked.knight, &w, was);
                }
                granted
            });
            match granted {
                Some(Ok(name)) => self.run.lamp_landed(asked.knight, &asked.words, &name),
                Some(Err(why)) => {
                    self.run.lamp_dropped(asked.knight, &asked.words);
                    self.run.refund_told(asked.knight, asked.great, &why);
                }
                None => {
                    self.run.lamp_dropped(asked.knight, &asked.words);
                    self.run.refund_told(asked.knight, asked.great, "it could not be granted");
                }
            }
        }
    }

    fn new(scene: Scene, boss: &str, snapshot_hz: u32) -> DevDelve {
        let mut run = scene.run(boss);
        if let Some(tick) = std::env::var("ANGEL_DEV_TICK").ok().and_then(|t| t.trim().parse::<u64>().ok()) {
            run.tick = tick;
        }
        DevDelve { squad_fixture: false, room: run.at, run, scene, snapshot_hz, publisher: wire::Publisher::default(), tune: Default::default(), freeze_count: 0, frozen_ticks: 0, freeze_streak: 0, longest_freeze: 0, beat_every: None, grant_after: None, granting: Vec::new(), newbie: None, watched: false, night: None, rec: None, rec_tick: 0, replaying: false }
    }

    fn keep_fighting(&mut self) {
        for hero in self.run.players.values_mut() {
            hero.hp = hero.max_hp;
        }
        if !self.run.hitstop.frozen() && self.run.phase != Phase::Fighting && self.run.at == self.room {
            self.run.enter_for_test(self.room);
        }
    }

    fn play_again(&mut self) {
        let old = &self.run;
        let people: Vec<(u32, String, Option<String>, Option<String>)> =
            old.players.iter().map(|(&id, h)| (id, h.name.clone(), h.knight.clone(), h.suit.clone())).collect();
        let mut home = old.home.clone();
        home.delve_paid = false;
        home.deepest = home.deepest.max(old.dungeon.depth);
        let seed = old.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(old.raid_id);
        let mut treasury = old.treasury.clone();
        if self.night.is_some() {
            for haul in &old.bank {
                for (&spoil, &n) in &haul.spoils.0 {
                    treasury.add(spoil, n);
                }
            }
        }
        let mut next = Run::at_home(seed, old.raid_id.wrapping_add(1), None, home, treasury);
        if self.night.is_some() {
            next.book = old.book.clone();
            next.ladders = old.ladders.clone();
            next.makers = old.makers.clone();
        }
        next.open_floors = old.open_floors;
        next.naked_start = old.naked_start;
        next.identity = false;
        for (id, name, knight, suit) in people {
            if id == 1 {
                next.rename_host(&name);
            } else {
                next.join_seat(id, &name);
            }
            if let Some(k) = knight.as_deref() {
                if next.take_up(id, k) {
                    next.dress_picked(id);
                }
            }
            if let Some(suit) = suit {
                next.wear_suit(id, &suit);
            }
            if self.night.is_some()
                && let (Some(was), Some(now)) = (self.run.players.get(&id), next.players.get_mut(&id))
            {
                carry_over(was, now);
                now.rebonus(&next.book);
            }
        }
        next.walk_alehouse();
        self.room = next.at;
        self.run = next;
    }

    fn drop_outboxes(&mut self) {
        self.run.bank.clear();
        self.run.orders.clear();
        self.run.peddled.clear();
        self.run.feats.clear();
        self.run.triumph = None;
        self.run.cues.clear();
    }
}

fn carry_over(was: &angel_delve::rules::Hero, now: &mut angel_delve::rules::Hero) {
    now.carried = was.carried.clone();
    now.hand = was.hand.clone();
    now.deck = was.deck.clone();
    now.spells = was.spells.clone();
    now.spell_tiers = was.spell_tiers.clone();
    now.module_spells = was.module_spells.clone();
    now.bar = was.bar.clone();
    now.weapon = was.weapon.clone();
    now.arm = was.arm.clone();
    now.armor = was.armor;
    now.owned = was.owned.clone();
    now.forged = was.forged.clone();
    now.guard = was.guard.clone();
    now.guard_card = was.guard_card.clone();
    now.temper = was.temper;
    now.pockets = was.pockets.clone();
    now.talisman = was.talisman;
    now.ult = was.ult.clone();
    now.bomb_capacity = was.bomb_capacity.max(now.bomb_capacity);
    now.bombs = now.bomb_capacity;
    let won = was.max_hp.saturating_sub(was.boon.plus).saturating_add(was.boon.cut);
    now.max_hp = won.max(now.max_hp);
    now.hp = now.max_hp;
}

fn seed_squad(run: &mut Run) {
    use angel_delve::rules::squires_lodge::{self as squires, Kind, Member, Roster};
    for (&seat, hero) in &run.players {
        run.home.squires_lodge.rosters.entry(squires::owner_key(hero)).or_insert_with(|| {
            let member = Member { id: u64::from(seat), name: format!("Squire {seat}"),
                kind: Kind::ALL[(seat as usize - 1) % Kind::ALL.len()], level: 8 };
            Roster { active: Some(member.id), members: vec![member] }
        });
    }
}

struct SeatView;

impl DocView for SeatView {
    fn view<'a>(&self, tree: &'a Value, seat: Option<u32>) -> Cow<'a, Value> {
        wire::seat_tree(tree, seat)
    }

    fn pace<'a>(&self, view: Cow<'a, Value>, held: Option<&Value>) -> Cow<'a, Value> {
        wire::pace(view, held)
    }
}

impl GameServer for DevDelve {
    type Cmd = DelveCmd;
    type Rep = DocRep<SeatView>;
    const GAME: &'static str = wire::GAME;

    fn rates(&self) -> Rates {
        Rates { tick_hz: HZ, snapshot_hz: self.snapshot_hz }
    }

    fn seats(&self) -> u32 {
        wire::SEATS
    }

    fn params(&self) -> Vec<u8> {
        Params::with_mode(angel_delve::world3d::room::mode()).encode()
    }

    fn replicator(&self) -> DocRep<SeatView> {
        DocRep(SeatView)
    }

    fn decode_cmd(bytes: &[u8]) -> Option<DelveCmd> {
        DelveCmd::decode(bytes)
    }

    fn join(&mut self, seat: u32, name: &str, events: &mut Events) {
        if let Some(r) = &mut self.rec { r.event(self.rec_tick, serde_json::json!({"join": seat, "name": name})); }
        let knight = wire::knight_of(seat);
        if self.squad_fixture {
            if let Some(h) = self.run.players.get(&knight) {
                self.run.home.squires_lodge.rosters.remove(&angel_delve::rules::squires_lodge::owner_key(h));
            }
        }
        if knight == 1 {
            self.watched = true;
            if let Some(hero) = self.run.players.get_mut(&1) {
                hero.name = name.to_string();
            }
        } else {
            self.run.join_seat(knight, name);
        }
        if matches!(self.scene, Scene::Cave | Scene::Strata) {
            self.run.enter_one(knight, false);
        }
        if matches!(self.scene, Scene::Strata) && knight != 1 {
            self.run.move_to_layer(knight, 3);
        }
        if matches!(self.scene, Scene::Mouth) {
            let m = angel_delve::rules::caves::sites::home_mouth_tile();
            if let Some(hero) = self.run.players.get_mut(&knight) {
                hero.x = (f32::from(m.0) + 0.5) * angel_delve::rules::TILE_UNITS;
                hero.y = (f32::from(m.1) + 0.7) * angel_delve::rules::TILE_UNITS;
                hero.stone = false;
            }
        }
        if self.squad_fixture { seed_squad(&mut self.run); }
        events.all(Event::Notice { hear: Hear::All, text: format!("{name} joined the party") }.to_vec());
    }

    fn leave(&mut self, seat: u32, events: &mut Events) {
        if let Some(r) = &mut self.rec { r.event(self.rec_tick, serde_json::json!({"leave": seat})); }
        let knight = wire::knight_of(seat);
        let name = self.run.players.get(&knight).map(|h| h.name.clone()).unwrap_or_default();
        if self.night.is_some() || self.replaying { return; }
        if knight != 1 {
            self.run.leave(knight);
        }
        events.all(Event::Notice { hear: Hear::All, text: format!("{name} left the party") }.to_vec());
    }

    fn action(&mut self, seat: Option<u32>, kind: u32, body: &[u8], events: &mut Events) {
        if let Some(r) = &mut self.rec { r.event(self.rec_tick, serde_json::json!({"action": kind, "seat": seat, "b": record::hex(body)})); }
        let Some(knight) = seat.map(wire::knight_of) else { return };
        if kind == 9 {
            if let Ok(json) = serde_json::from_slice::<serde_json::Value>(body)
                && let (Some(from), Some(to)) = (json["from"].as_u64(), json["to"].as_u64())
            {
                self.run.move_card(knight, from as usize, to as usize);
            }
            return;
        }
        if !matches!(kind, 1 | 2) { return; }
        let result = (|| {
            let json: serde_json::Value = serde_json::from_slice(body).map_err(|_| "Send JSON".to_string())?;
            if kind == 2 && let Some(words) = json["words"].as_str()
                && self.run.mirror_name(knight, words)
            {
                return Ok("Mirror name saved.".to_string());
            }
            if self.run.players.get(&knight).is_some_and(|h| h.mirror_wish) {
                let wish = json["wish"].as_str().and_then(angel_delve::rules::phrasebook::get);
                let words = json["words"].as_str().or_else(|| wish.as_ref().map(|w| w.name.as_str()))
                    .ok_or("Describe a look.".to_string())?;
                return self.run.offer_wish(knight, words, wish.as_ref())
                    .map(|()| "Wish a look: 1 to confirm; no wish spent.".to_string());
            }
            if kind == 2 && let Some(words) = json["words"].as_str().filter(|w| angel_delve::rules::genie::frees(w)) {
                return self.run.offer_wish(knight, words, None).map(|()| "The scroll unrolls.".to_string());
            }
            if kind == 2
                && (self.grant_after.is_some() || self.night.is_some())
                && let Some(words) = json["words"].as_str()
                && self.run.players.get(&knight).is_some_and(|h| angel_delve::rules::phrasebook::find_for(words, &h.deck).is_none())
            {
                return self.run.offer_wish(knight, words, None).map(|()| "The scroll unrolls: 1, 2 or 3.".to_string());
            }
            let wish = if kind == 1 {
                json["wish"].as_str().and_then(angel_delve::rules::phrasebook::get)
            } else {
                json["words"].as_str().and_then(|words| {
                    self.run.players.get(&knight).and_then(|h| angel_delve::rules::phrasebook::find_for(words, &h.deck))
                })
            }.ok_or("No available phrasebook tier. Try a known wish from Tab; new phrases need the cockpit.".to_string())?;
            self.run.offer_wish(knight, &wish.name, Some(&wish)).map(|()| "The scroll unrolls: 1, 2 or 3.".to_string())
        })();
        events.seat(seat.unwrap(), Event::Notice { hear: Hear::Knight(knight), text: result.unwrap_or_else(|why| why) }.to_vec());
    }

    fn input_age(&mut self, seat: u32, ticks: u64) {
        self.run.latch_input_age.insert(wire::knight_of(seat), ticks);
    }

    fn presence(&mut self, tick: u32, seats: &[angel_serve::Presence]) {
        if let Some(r) = &mut self.rec { r.presence(tick, seats); }
        if self.night.is_none() && !self.replaying {
            return;
        }
        for (seat, here) in seats.iter().enumerate() {
            let knight = wire::knight_of(seat as u32);
            if self.run.players.contains_key(&knight) {
                self.run.set_away(knight, !here.playing);
            }
        }
    }

    fn step(&mut self, tick: u32, cmds: &[Option<DelveCmd>], events: &mut Events) {
        if STOP.load(Ordering::Relaxed) {
            if let Some(night) = &self.night {
                match night.final_save(&self.run) {
                    Ok(()) => eprintln!("night: last checkpoint written at run.tick {}; the host stops", self.run.tick),
                    Err(e) => eprintln!("night: last checkpoint FAILED ({e}); the host stops"),
                }
            }
            if let Some(r) = &mut self.rec { r.flush(); }
            std::process::exit(0);
        }
        self.rec_tick = tick;
        if let Some(r) = &mut self.rec { r.step(tick, cmds); }
        if self.newbie.is_some() && !self.watched {
            return;
        }
        let inputs: BTreeMap<u32, _> = cmds
            .iter()
            .enumerate()
            .filter_map(|(seat, cmd)| cmd.map(|c| (wire::knight_of(seat as u32), c.input())))
            .collect();
        self.run.tune = self.tune;
        if self.squad_fixture {
            for foe in &mut self.run.enemies { foe.hp = foe.max_hp.max(1); }
            for hero in self.run.players.values_mut() {
                hero.hp = hero.max_hp;
                hero.invulnerable = 1_000_000;
                if let Some(s) = &mut hero.squire { s.body.hp = s.body.max_hp; }
            }
        }
        let before = (self.run.tick, self.run.hitstop.left);
        if let Some(driver) = &mut self.newbie {
            let mut others = inputs.clone();
            others.remove(&driver.bot.id);
            driver.tick(&mut self.run, &others, None);
            if driver.bot.t.is_multiple_of(u64::from(10 * HZ)) {
                let log = &driver.bot.log;
                eprintln!("newbie {}s: firsts {:?} falls {} wipes {}", driver.bot.t / u64::from(HZ), log.firsts, log.falls.len(), log.wipes);
            }
        } else {
            self.run.step(&inputs);
        }
        if matches!(self.scene, Scene::Live) {
            for (seat, cmd) in cmds.iter().enumerate() {
                if cmd.is_some_and(|c| c.input().again) {
                    self.run.ask_again(wire::knight_of(seat as u32));
                }
            }
            if self.run.again_due() {
                self.play_again();
                events.all(Event::Notice { hear: Hear::All, text: "THE PARTY WENT BACK TO THE SOZZLED GRIFFIN".into() }.to_vec());
            }
        }
        if let Some(night) = &mut self.night { night.tick(&mut self.run); } else { self.stand_in_grants(); }
        angel_delve::rules::caves::plans::disk::tend(&mut self.run);
        if self.run.tick == before.0 && self.run.hitstop.held {
            self.frozen_ticks += 1;
            self.freeze_streak += 1;
            self.longest_freeze = self.longest_freeze.max(self.freeze_streak);
        } else {
            self.freeze_streak = 0;
        }
        if before.1 == 0 && self.run.hitstop.left > 0 {
            self.freeze_count += 1;
            eprintln!("hitstop transport={tick} sim={} seats={} ticks={}", self.run.tick, self.run.players.len(), self.run.hitstop.left);
        }
        if tick > 0 && tick.is_multiple_of(60 * HZ) {
            eprintln!("hitstop minute={} seats={} freezes={} frozen_ticks={} longest={}", tick / (60 * HZ), self.run.players.len(), self.freeze_count, self.frozen_ticks, self.longest_freeze);
        }
        let notices = wire::take_notices(&mut self.run);
        if let Some(driver) = &mut self.newbie {
            driver.heard(&self.run, &notices);
        }
        for event in wire::take_sounds(&mut self.run).into_iter().chain(notices) {
            events.all(event.to_vec());
        }
        if self.night.is_none() { self.drop_outboxes(); }
        if matches!(self.scene,Scene::Fight | Scene::Boss) {
            self.keep_fighting();
        }
        if let Some(secs) = self.beat_every
            && secs > 0
            && tick.is_multiple_of(secs * HZ)
        {
            self.run.deep_beat = Some(self.run.tick);
        }
        if self.scene == Scene::Volley {
            self.run.enemies.clear();
            for hero in self.run.players.values_mut() {
                hero.hp = hero.max_hp;
            }
            if tick % 24 == 0 {
                self.run.volley_for_test(24.0, 15.0, tick as f32 * 0.13);
            }
        }
    }

    fn publish(&mut self, _tick: u32) -> DocTick {
        self.run.tune = self.tune;
        DocTick { tree: self.publisher.publish(&self.run).expect("the run is a tree") }
    }

    fn knobs(&self) -> Vec<angel_net::knob::Knob> {
        self.tune.knobs()
    }

    fn set_knob(&mut self, name: &str, value: f64) -> bool {
        self.tune.set(name, value)
    }
}

struct Args {
    port: u16,
    bind: IpAddr,
    bundle: Option<PathBuf>,
    key: Option<String>,
    scene: Scene,
    boss: String,
    snapshot_hz: u32,
    bots: u32,
    bots_after: u64,
    bots_draw: bool,
    log: Option<u64>,
    dev: bool,
    tune: Option<PathBuf>,
    snapshot: Option<PathBuf>,
    idle_bots: bool,
    squad_fixture: bool,
    depth: Option<u32>,
    beat_every: Option<u32>,
    grant_after: Option<u32>,
    newbie: Option<u64>,
    night_dir: Option<PathBuf>,
    replay: Option<PathBuf>,
}

fn args() -> Result<Args, String> {
    let mut a = Args {
        port: 8820,
        bind: IpAddr::V4(Ipv4Addr::LOCALHOST),
        bundle: None,
        key: None,
        scene: Scene::Fight,
        boss: angel_delve::rules::signatures::ENGINE.into(),
        snapshot_hz: HZ,
        bots: 0,
        bots_after: 3,
        bots_draw: false,
        log: None,
        dev: false,
        tune: None,
        snapshot: None,
        idle_bots: false,
        squad_fixture: false,
        depth: None,
        beat_every: None,
        grant_after: None,
        newbie: None,
        night_dir: None,
        replay: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--port" => a.port = value()?.parse().map_err(|_| "--port takes a number")?,
            "--bind" => a.bind = value()?.parse().map_err(|_| "--bind takes an IP address")?,
            "--bundle" => a.bundle = Some(PathBuf::from(value()?)),
            "--key" => a.key = Some(value()?),
            "--scene" => {
                a.scene = match value()?.as_str() {
                    "fight" => Scene::Fight,
                    "boss" => Scene::Boss,
                    "kingdom" => Scene::Kingdom,
                    "night" => Scene::Night,
                    "first" => Scene::First,
                    "volley" => Scene::Volley,
                    "cinder" => Scene::Cinder,
                    "latch" => Scene::Latch,
                    "brasswake" => Scene::Brasswake,
                    "rafterwake" => Scene::Rafterwake,
                    "pennon" => Scene::Pennon,
                    "forest" => Scene::Forest,
                    slug if angel_delve::rules::roundtable::adventure(slug).is_some() => {
                        Scene::Adventure(angel_delve::rules::roundtable::adventure(slug).map_or("", |a| a.slug))
                    }
                    "mossbell" => Scene::Mossbell,
                    "hall" => Scene::Hall,
                    "book-hop" => Scene::BookHop,
                    "drift" => Scene::Drift,
                    "live" => Scene::Live,
                    "cave" => Scene::Cave,
                    "mouth" => Scene::Mouth,
                    "strata" => Scene::Strata,
                    "gate" => Scene::Gate,
                    "woods" => Scene::Woods,
                    other if works::scene(other).is_some() => Scene::Works(works::scene(other).unwrap_or("works")),
                    other => return Err(format!("no scene {other}: fight, boss, kingdom, night, first, volley, cinder, latch, mossbell, brasswake, rafterwake, pennon, forest, lanternward, moonfall, bannerpeak, griffinwing, lightgallop, hall, book-hop, drift, live, cave, mouth, strata, gate, woods or a works scene")),
                }
            }
            "--boss" => a.boss = value()?,
            "--snapshot-hz" => a.snapshot_hz = value()?.parse().map_err(|_| "--snapshot-hz takes a number")?,
            "--bots" => a.bots = value()?.parse().map_err(|_| "--bots takes a number")?,
            "--bots-after" => a.bots_after = value()?.parse().map_err(|_| "--bots-after takes seconds")?,
            "--bots-draw" => a.bots_draw = true,
            "--log" => a.log = Some(value()?.parse().map_err(|_| "--log takes seconds")?),
            "--dev" => a.dev = true,
            "--tune" => a.tune = Some(PathBuf::from(value()?)),
            "--snapshot" => a.snapshot = Some(PathBuf::from(value()?)),
            "--newbie" => a.newbie = Some(value()?.parse().map_err(|_| "--newbie takes a seed")?),
            "--night-dir" => a.night_dir = Some(PathBuf::from(value()?)),
            "--replay" => a.replay = Some(PathBuf::from(value()?)),
            "--grant-after" => a.grant_after = Some(value()?.parse().map_err(|_| "--grant-after takes seconds")?),
            "--squad-fixture" => a.squad_fixture = true,
            "--idle-bots" => a.idle_bots = true,
            "--depth" => a.depth = Some(value()?.parse().map_err(|_| "--depth takes a floor number")?),
            "--beat-every" => a.beat_every = Some(value()?.parse().map_err(|_| "--beat-every takes seconds")?),
            "-h" | "--help" => {
                println!(
                    "delve-dev-host [--port 8820] [--bind 127.0.0.1] [--bundle DIR] [--key KEY] [--scene fight|boss|kingdom|night|first|volley|cinder|latch|mossbell|brasswake|rafterwake|pennon|forest|lanternward|moonfall|bannerpeak|griffinwing|lightgallop|hall|book-hop|drift|works|works-won|works-small|works-big|works-castle|works-face|works-block|works-old|works-gate] [--boss ID] [--snapshot-hz 30] [--bots N] [--bots-after SECS] [--bots-draw] [--log SECS] [--dev] [--tune FILE] [--snapshot FILE] [--squad-fixture] [--idle-bots] [--depth N] [--beat-every SECS] [--grant-after SECS] [--night-dir DIR] [--newbie SEED]"
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown flag {other}")),
        }
    }
    if a.snapshot_hz == 0 || !HZ.is_multiple_of(a.snapshot_hz) {
        return Err(format!("--snapshot-hz must divide the tick rate, {HZ}"));
    }
    if a.scene == Scene::Boss && angel_delve::rules::bosses::checked(&a.boss).is_none() {
        return Err(format!("unknown review boss {}", a.boss));
    }
    if a.night_dir.is_some() && a.grant_after.is_some() { return Err("--night-dir cannot use --grant-after".into()); }
    Ok(a)
}

fn main() {
    if let Err(why) = run() {
        eprintln!("delve-dev-host: {why}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let a = args()?;
    angel_delve::scripted::install(angel_live::shipped::engine);
    settings::set(Settings {
        feel_ledger: false,
        open_floors: std::env::var("ANGEL_DELVE_OPEN").map_or(true, |v| v != "0"),
    });
    angel_delve::world3d::room::set_mode(angel_delve::world3d::room::Mode::from_env(std::env::var("ANGEL_WORLD3D").ok().as_deref()));
    if let Some(path) = &a.replay {
        return replay(path);
    }
    let mut config = ServeConfig::new(SocketAddr::new(a.bind, a.port));
    if let Some(dir) = &a.bundle {
        config.bundle = Some(ClientBundle::from_dir(dir).map_err(|e| format!("bundle {}: {e}", dir.display()))?);
    }
    config.key = a.key.clone();
    config.log_every = a.log.map(Duration::from_secs);
    config.dev = a.dev;
    config.tune_file = a.tune.clone();
    IDLE_BOTS.store(a.idle_bots, Ordering::Relaxed);
    let mut game = DevDelve::new(a.scene, &a.boss, a.snapshot_hz);
    if let Some(dir) = &a.night_dir {
        let (night, saved) = night::Night::open(dir)?;
        // A stopped night host saves first (a kill still loses nothing older than SAVE_EVERY).
        unsafe {
            libc::signal(libc::SIGTERM, on_stop as *const () as libc::sighandler_t);
            libc::signal(libc::SIGINT, on_stop as *const () as libc::sighandler_t);
        }
        if let Some(saved) = saved {
            if a.newbie.is_some() { return Err("--newbie cannot overwrite a night checkpoint".into()); }
            game.run = saved;
            game.room = game.run.at;
            game.tune = game.run.tune;
            config.names = game.run.players.iter().filter(|(k, h)| **k >= 1 && !h.name.is_empty()).map(|(k, h)| (k - 1, h.name.clone())).collect();
        }
        game.night = Some(night);
        game.tune.hitstop = 0;
        if std::env::var_os("ANGEL_NIGHT_RECORD").is_some() {
            game.rec = Some(record::Recorder::open(dir, &game.run).map_err(|e| format!("night record: {e}"))?);
        }
    }
    if let Some(path) = &a.snapshot {
        if a.night_dir.is_some() && game.night.as_ref().is_some_and(|n| n.recovered()) {
            return Err("--snapshot cannot overwrite a night checkpoint".into());
        }
        let bytes = std::fs::read(path).map_err(|e| format!("snapshot {}: {e}", path.display()))?;
        game.run = serde_json::from_slice(&bytes).map_err(|e| format!("snapshot {}: {e}", path.display()))?;
        game.room = game.run.at;
        game.tune = game.run.tune;
    }
    if let Some(depth) = a.depth {
        let first = game.run.dungeon.pack;
        game.run.dungeon.depth = depth;
        game.run.dungeon.pack = angel_delve::rules::layout::Pack::at(depth, first);
    }
    game.squad_fixture = a.squad_fixture;
    if game.squad_fixture { seed_squad(&mut game.run); }
    game.beat_every = a.beat_every;
    game.grant_after = a.grant_after;
    if let Some(seed) = a.newbie {
        game.run = angel_delve::first_session::live_start_first(seed, 1);
        game.room = game.run.at;
        let knobs = angel_delve::first_session::Beginner::default();
        game.newbie = Some(angel_delve::first_session::Driver::new(seed, knobs, 1, angel_delve::first_session::live_start_first));
    }
    let server = Server::start(game, config).map_err(|e| format!("cannot serve: {e}"))?;
    println!("the Delve (development host) is open on {}", server.addr());
    let key = server.key();
    println!("join key {key}");
    let links = server.links();
    for link in &links {
        println!("  {link}");
    }
    if let Some(code) = links.first().and_then(|l| qr(l, true)) {
        println!("{code}");
    }
    if a.bots > 0 {
        let url = format!("ws://{}/ws", server.addr());
        thread::sleep(Duration::from_secs(a.bots_after));
        for i in 0..a.bots {
            let (url, key) = (url.clone(), key.clone());
            if a.bots_draw {
                thread::spawn(move || bot::<DelveClient>(&url, &key, i));
            } else {
                thread::spawn(move || bot::<Headless>(&url, &key, i));
            }
            thread::sleep(Duration::from_millis(200));
        }
    }
    loop {
        thread::park();
    }
}

struct Headless(DelveClient);

impl GameClient for Headless {
    type Cmd = DelveCmd;
    const GAME: &'static str = wire::GAME;
    fn boot(welcome: &Welcome) -> Result<Self, String> {
        DelveClient::boot(welcome).map(Headless)
    }
    fn snapshot(&mut self, tick: u32, whole: bool, body: &[u8]) -> Result<(), Malformed> {
        let playing = self.0.newest().and_then(|r|r.cinder.as_ref()).is_some_and(|s|s.left>0);
        let pennon_playing = self.0.newest().and_then(|r|r.pennon.as_ref()).is_some_and(|s|s.left>0);
        let rafter_playing = self.0.newest().and_then(|r|r.rafterwake.as_ref()).is_some_and(|s|s.left>0);
        let brass_playing = self.0.newest().and_then(|r|r.brasswake.as_ref()).is_some_and(|s|s.left>0);
        let latch_playing = self.0.newest().and_then(|r|r.latch.as_ref()).is_some_and(|s|s.left>0);
        self.0.snapshot(tick, whole, body)?;
        if let Some(s)=self.0.newest().and_then(|r|r.pennon.as_ref()).filter(|s|s.left==0 && pennon_playing) {eprintln!("pennon podium {:?}",s.lanes.iter().map(|(id,d)|(id,d.score,d.falls,d.finish)).collect::<Vec<_>>());}
        if let Some(s)=self.0.newest().and_then(|r|r.rafterwake.as_ref()).filter(|s|s.left==0 && rafter_playing) {
            eprintln!("rafterwake podium {:?}",s.lanes.iter().map(|(id,d)|(id,d.score,d.falls,d.finish)).collect::<Vec<_>>());
        }
        if let Some(s)=self.0.newest().and_then(|r|r.brasswake.as_ref()).filter(|s|s.left==0 && brass_playing) {
            eprintln!("brasswake podium {:?}",s.lanes.iter().map(|(id,d)|(id,d.score,d.falls,d.finish)).collect::<Vec<_>>());
        }
        if let Some(s)=self.0.newest().and_then(|r|r.latch.as_ref()).filter(|s|s.left==0 && latch_playing) {
            println!("Latch podium: {:?}; counters/misses/timing {:?}",s.order,s.duels.iter().map(|(id,d)|(*id,d.counters,d.misses,d.error)).collect::<Vec<_>>());
        }
        if let Some(s) = self.0.newest().and_then(|r|r.cinder.as_ref()).filter(|s|s.left==0 && playing) {
            println!("Cinder podium: {:?}; cracks {:?}; retries {:?}",s.order,s.boards.iter().map(|(id,b)|(*id,b.cracks)).collect::<Vec<_>>(),s.boards.iter().map(|(id,b)|(*id,b.misses)).collect::<Vec<_>>());
        }
        Ok(())
    }
    fn events(&mut self, tick: u32, events: &[&[u8]], lines: &mut Vec<String>) {
        self.0.events(tick, events, lines)
    }
    fn command(&mut self, hands: &Hands) -> DelveCmd {
        if let Some(race) = self.0.newest().and_then(|r| r.race3d.as_ref()).filter(|r| r.course == angel_delve::rules::race3d::Course::Touge) {
            let id = self.0.seat().map(wire::knight_of).unwrap_or(1);
            return DelveCmd { held: angel_delve::rules::race3d::drift_bot(race, id), pressed: Default::default() };
        }
        if IDLE_BOTS.load(Ordering::Relaxed) {
            return DelveCmd {held: Default::default(), pressed: Default::default()};
        }
        if let Some(run) = self.0.newest().filter(|r|r.room().kind==angel_delve::rules::RoomKind::CollegeLab) {
            let id = self.0.seat().map(wire::knight_of).unwrap_or(1);
            let input = if let Some(s) = &run.cinder {
                if s.left==0 { Default::default() } else {
                    s.boards.get(&id).map(|b| {
                        let mut i=b.bot_input();
                        if run.tick%18>1 { i.interact=false; }
                        i
                    }).unwrap_or_default()
                }
            } else { angel_delve::rules::Input { interact: run.players.len()>=4, ..Default::default() } };
            return DelveCmd { held: input, pressed: Default::default() };
        }
        if let Some(run) = self.0.newest().filter(|r| r.roundtable_showing()) {
            let id = self.0.seat().map(wire::knight_of).unwrap_or(1);
            let input = run.roundtable_under_way().map(|a| (a.bot)(run, id)).unwrap_or_default();
            return DelveCmd { held: input, pressed: input };
        }
        if let Some(run) = self.0.newest().filter(|r| r.forest_road_showing()) {
            let id = self.0.seat().map(wire::knight_of).unwrap_or(1);
            let input = run.forest_road.as_ref().and_then(|s| run.players.get(&id).map(|h| s.bot_input(id, h))).unwrap_or_default();
            return DelveCmd { held: input, pressed: input };
        }
        if let Some(run)=self.0.newest().filter(|r|r.room().kind==angel_delve::rules::RoomKind::Muster) {
            let id=self.0.seat().map(wire::knight_of).unwrap_or(1);
            let mut input=if let Some(s)=&run.pennon {if s.left==0 {Default::default()}else{s.lanes.get(&id).map(|d|d.bot_input(angel_delve::rules::pennon::LENGTH-s.left)).unwrap_or_default()}}else{angel_delve::rules::Input{interact:run.players.len()>=4,..Default::default()}};
            if input.fire || input.interact {input.latch_tick=Some(run.tick);}
            return DelveCmd{held:input,pressed:input};
        }
        if let Some(run)=self.0.newest().filter(|r|r.room().kind==angel_delve::rules::RoomKind::Workshop) {
            let id=self.0.seat().map(wire::knight_of).unwrap_or(1);
            let mut input=if let Some(s)=&run.rafterwake {if s.left==0 {Default::default()}else{s.lanes.get(&id).map(|d|d.bot_input(angel_delve::rules::rafterwake::LENGTH-s.left)).unwrap_or_default()}}else{angel_delve::rules::Input{interact:run.players.len()>=4,..Default::default()}};
            if input.fire || input.move_y!=0 {input.latch_tick=Some(run.tick);}
            return DelveCmd{held:input,pressed:input};
        }
        if let Some(run)=self.0.newest().filter(|r|r.room().kind==angel_delve::rules::RoomKind::Tavern) {
            let id=self.0.seat().map(wire::knight_of).unwrap_or(1);
            let mut input=if let Some(s)=&run.brasswake {if s.left==0 {Default::default()}else{s.lanes.get(&id).map(|d|d.bot_input(angel_delve::rules::brasswake::LENGTH-s.left)).unwrap_or_default()}}else{angel_delve::rules::Input{interact:run.players.len()>=4,..Default::default()}};
            if input.fire || input.interact {input.latch_tick=Some(run.tick);}
            return DelveCmd{held:input,pressed:input};
        }
        if let Some(run)=self.0.newest().filter(|r|r.room().kind==angel_delve::rules::RoomKind::Bathhouse) {
            let id=self.0.seat().map(wire::knight_of).unwrap_or(1);
            let mut input=if let Some(s)=&run.mossbell {if s.left==0 {Default::default()}else{s.tables.get(&id).map(|t|t.bot_input()).unwrap_or_default()}}else{angel_delve::rules::Input{interact:run.players.len()>=4,..Default::default()}};
            if input.fire || input.move_y!=0 {input.latch_tick=Some(run.tick);}
            return DelveCmd{held:input,pressed:input};
        }
        if let Some(run) = self.0.newest().filter(|r|r.room().kind==angel_delve::rules::RoomKind::Smithy) {
            let id = self.0.seat().map(wire::knight_of).unwrap_or(1);
            let mut input = if let Some(s) = &run.latch {
                if s.left==0 { Default::default() } else {
                    s.duels.get(&id).map(|d| match id {
                        3 => d.late_bot_input(run.tune.latch_recover),
                        4 => d.bot_input(run.tune.latch_window),
                        _ => d.bot_input(1 + id % 3),
                    }).unwrap_or_default()
                }
            } else { angel_delve::rules::Input { interact: run.players.len()>=4, ..Default::default() } };
            if input.fire { input.latch_tick = Some(run.tick); }
            let pressed = angel_delve::rules::Input { fire: input.fire, latch_tick: input.latch_tick, move_y: input.move_y, ..Default::default() };
            return DelveCmd { held: input, pressed };
        }
        self.0.command(hands)
    }
    fn encode_cmd(cmd: &DelveCmd, out: &mut Vec<u8>) {
        DelveClient::encode_cmd(cmd, out)
    }
    fn draw(&mut self, _view: &View<DelveCmd>, _frame: &mut Frame) {}
    fn controls(&self) -> &'static str {
        self.0.controls()
    }
}

const BOT_FPS: f64 = 60.0;
const BOT_REPORT: Duration = Duration::from_secs(10);

fn bot<G: GameClient<Cmd = DelveCmd>>(url: &str, key: &str, i: u32) {
    let name = std::env::var("BOT_NAMES").ok().and_then(|v| v.split(',').nth(i as usize).map(str::to_string)).unwrap_or_else(|| format!("bot {}", i + 1));
    let mut ws = match WsClient::connect(url, Duration::from_secs(10)) {
        Ok(ws) => ws,
        Err(e) => {
            eprintln!("{name}: {e}");
            return;
        }
    };
    let mut rt = Runtime::<G>::new();
    let start = Instant::now();
    let now_ms = || start.elapsed().as_secs_f64() * 1000.0;
    rt.connected(key, "", &name, angel_net::proto::caps::NATIVE);
    let mut rng = 0x9e37_79b9_7f4a_7c15u64 ^ u64::from(i + 1).wrapping_mul(0x2545_f491_4f6c_dd1d);
    let mut draw = move |n: u64| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng % n.max(1)
    };
    let directions = [button::UP, button::DOWN, button::LEFT, button::RIGHT];
    let aims = [button::AIM_UP, button::AIM_DOWN, button::AIM_LEFT, button::AIM_RIGHT];
    let mut held = 0u32;
    let mut next_change = 0.0;
    let mut next_frame = 0.0;
    let (mut reported, mut bytes_then) = (Instant::now(), 0u64);
    let mut frames: Vec<f32> = Vec::new();
    loop {
        for out in rt.take_outgoing() {
            if ws.send(&out).is_err() {
                return;
            }
        }
        let wait = Duration::from_secs_f64(((next_frame - now_ms()) / 1000.0).max(0.0));
        if ws.fill(usize::MAX, wait).is_err() {
            eprintln!("{name}: the link closed");
            return;
        }
        while let Ok(Some(message)) = ws.message() {
            match message {
                Message::Binary(bytes) => {
                    if matches!(ToClient::decode(&bytes), Ok(ToClient::Welcome(_))) {
                        println!("{name} joined");
                    }
                    if rt.recv(&bytes, now_ms()).is_err() {
                        eprintln!("{name}: a message did not read");
                    }
                    if let Status::Rejected(why, text) = rt.status() {
                        eprintln!("{name}: turned away ({why:?}: {text})");
                        ws.close(code::NORMAL);
                        return;
                    }
                }
                Message::Close(_) => return,
                _ => {}
            }
        }
        let now = now_ms();
        if now >= next_change {
            next_change = now + 400.0 + draw(1600) as f64;
            let hands = rt.hands();
            hands.up(held);
            held = 0;
            if draw(5) > 0 {
                held |= directions[draw(4) as usize];
                if draw(2) == 0 {
                    held |= directions[draw(4) as usize];
                }
            }
            if draw(3) > 0 {
                held |= aims[draw(4) as usize];
            }
            if draw(4) == 0 {
                held |= button::FIRE;
            }
            hands.down(held);
        }
        if now >= next_frame {
            next_frame = (next_frame + 1000.0 / BOT_FPS).max(now);
            let t = Instant::now();
            rt.frame(now);
            frames.push(t.elapsed().as_secs_f32() * 1000.0);
            rt.take_lines();
        }
        if reported.elapsed() >= BOT_REPORT {
            let secs = reported.elapsed().as_secs_f64();
            frames.sort_by(f32::total_cmp);
            let at = |p: f64| frames.get(((frames.len() as f64 * p) as usize).min(frames.len().saturating_sub(1))).copied().unwrap_or(0.0);
            println!(
                "{name} (seat {:?}): {:.2} KB/s in, frame p50 {:.2} p95 {:.2} max {:.2} ms",
                rt.seat(),
                (ws.read_bytes - bytes_then) as f64 / 1024.0 / secs,
                at(0.5),
                at(0.95),
                frames.last().copied().unwrap_or(0.0)
            );
            (reported, bytes_then) = (Instant::now(), ws.read_bytes);
            frames.clear();
        }
    }
}

#[cfg(test)]
mod squad_fixture_tests {
    use super::*;
    #[test]
    fn opt_in_squad_uses_all_kinds_and_does_not_change_default_scene() {
        angel_delve::scripted::install(angel_live::shipped::engine);
        let mut game = DevDelve::new(Scene::Fight, angel_delve::rules::signatures::ENGINE, HZ);
        assert!(!game.squad_fixture);
        assert!(game.run.home.squires_lodge.rosters.is_empty());
        for seat in 2..=6 { game.run.join_seat(seat, &format!("probe-{seat}")); }
        seed_squad(&mut game.run);
        game.run.step(&BTreeMap::new());
        assert_eq!(game.run.squire_views().len(), 6);
        for kind in angel_delve::rules::squires_lodge::Kind::ALL {
            assert!(game.run.squire_views().iter().any(|s| s.kind == kind));
        }
        let before = game.run.home.squires_lodge.clone();
        seed_squad(&mut game.run);
        assert_eq!(game.run.home.squires_lodge, before);
    }
}

/// `--replay <night>/record/<secs>.jsonl`: a recorded night played on this
/// binary's rules, as a night host plays (no hit-stop, knights kept on leaving),
/// with the stand-in granting wishes. Prints the run every 30 s and its wipes.
fn replay(path: &std::path::Path) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("replay {}: {e}", path.display()))?;
    let mut lines = text.lines();
    let head: serde_json::Value = serde_json::from_str(lines.next().ok_or("replay: empty record")?).map_err(|e| format!("replay head: {e}"))?;
    let start = path.with_file_name(head["start"].as_str().ok_or("replay: no start")?);
    let run: Run = serde_json::from_slice(&std::fs::read(&start).map_err(|e| format!("replay {}: {e}", start.display()))?)
        .map_err(|e| format!("replay start: {e}"))?;
    let recs: Vec<serde_json::Value> = lines.filter_map(|l| serde_json::from_str(l).ok()).collect();
    let tick_of = |r: &serde_json::Value| r["t"].as_u64().unwrap_or(0) as u32;
    let (first, last) = (recs.first().map_or(0, tick_of), recs.last().map_or(0, tick_of));
    let mut game = DevDelve::new(Scene::Live, angel_delve::rules::signatures::ENGINE, HZ);
    game.run = run;
    game.room = game.run.at;
    game.tune = game.run.tune;
    game.tune.hitstop = 0;
    game.replaying = true;
    let seats = wire::SEATS as usize;
    let mut cmds: Vec<Option<DelveCmd>> = vec![None; seats];
    let mut pres = vec![angel_serve::Presence::default(); seats];
    let (mut i, mut wipes, mut was, mut deepest) = (0, 0, game.run.phase, game.run.dungeon.depth);
    println!("replay {} ticks {first}..{last} ({} s), {} records, from run.tick {}", path.display(), (last - first) / HZ, recs.len(), game.run.tick);
    for tick in first..=last {
        let mut events = Events::default();
        while i < recs.len() && tick_of(&recs[i]) == tick {
            let r = &recs[i];
            i += 1;
            if let Some(s) = r["s"].as_u64() {
                if let Some(slot) = cmds.get_mut(s as usize) {
                    *slot = r["c"].as_str().and_then(record::unhex).and_then(|b| DelveCmd::decode(&b));
                }
            } else if let Some(s) = r["join"].as_u64() {
                game.join(s as u32, r["name"].as_str().unwrap_or(""), &mut events);
            } else if let Some(s) = r["leave"].as_u64() {
                game.leave(s as u32, &mut events);
            } else if let Some(kind) = r["action"].as_u64() {
                let body = r["b"].as_str().and_then(record::unhex).unwrap_or_default();
                game.action(r["seat"].as_u64().map(|s| s as u32), kind as u32, &body, &mut events);
            } else if let Some(list) = r["presence"].as_array() {
                for (s, v) in list.iter().enumerate().take(seats) {
                    let bit = |n: usize| v[n].as_u64().unwrap_or(0) != 0;
                    pres[s] = angel_serve::Presence { seated: bit(0), connected: bit(1), playing: bit(2), applied: v[3].as_u64().unwrap_or(0) as u32 };
                }
                game.presence(tick, &pres);
            }
        }
        game.step(tick, &cmds, &mut events);
        if game.run.phase == Phase::Wiped && was != Phase::Wiped {
            wipes += 1;
            println!("replay wipe {wipes} at {} s on floor {}", (tick - first) / HZ, game.run.dungeon.depth);
        }
        was = game.run.phase;
        deepest = deepest.max(game.run.dungeon.depth);
        if (tick - first).is_multiple_of(30 * HZ) {
            let party: Vec<String> = game.run.players.values().map(|h| format!("{} {}hp{}", h.name, h.hp, if h.away { " away" } else { "" })).collect();
            println!("replay {} s: run.tick {} {:?} floor {} room {} | {}", (tick - first) / HZ, game.run.tick, game.run.phase, game.run.dungeon.depth, game.run.at, party.join(", "));
        }
    }
    let at: Vec<String> = game.run.players.values().map(|h| format!("{} {}hp ({:.1},{:.1})", h.name, h.hp, h.x, h.y)).collect();
    println!("replay done: {} s, wipes {wipes}, deepest floor {deepest}, run.tick {} {:?} room {} | {}", (last - first) / HZ, game.run.tick, game.run.phase, game.run.at, at.join(", "));
    Ok(())
}
