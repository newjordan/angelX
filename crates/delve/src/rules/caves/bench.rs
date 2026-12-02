//! The delvers' bench by the old shaft: tap E to look along the kit, hold E
//! to make the step shown, paid from the kingdom's stores and the vault.
use super::kit::{self, LINES, Line};
use super::{BUILD_HOLD, bench_cell, good_name, mines, strata};
use crate::rules::{Input, Run};

impl Run {
    pub(crate) fn at_bench(&self, id: u32) -> bool {
        let Some(seat) = self.caves.seats.get(&id) else { return false };
        self.caves.depth == 0 && mines::chebyshev((i32::from(seat.x), i32::from(seat.y)), bench_cell(self.caves.seed)) <= 1
    }

    pub(crate) fn bench_lines(&self) -> Vec<Line> {
        let mut lines: Vec<Line> = (0..self.home.strata.book.offers.len() as u8).map(Line::Order).collect();
        lines.extend(self.home.strata.kit.open_lines());
        lines.extend((0..self.caves.challenges.len().min(super::plans::CHALLENGES_MOST) as u8).map(Line::Follow));
        lines.push(Line::ExportCave);
        lines.extend((0..self.caves.cave_offers.len().min(super::cavefile::OFFERS_MOST) as u8).map(Line::TakeIn));
        lines
    }

    pub(crate) fn bench_shown(&self, id: u32) -> Option<Line> {
        let open = self.bench_lines();
        if open.is_empty() {
            return None;
        }
        let at = usize::from(self.caves.bench_line.get(&id).copied().unwrap_or(0)) % open.len();
        Some(open[at])
    }

    pub(crate) fn work_bench(&mut self, id: u32, input: &Input) {
        let was = self.caves.interact_down.get(&id).copied().unwrap_or(false);
        self.caves.interact_down.insert(id, input.interact);
        if input.interact {
            let n = self.caves.hold_tick(id);
            if n == 1 {
                if let Some(line) = self.bench_shown(id) {
                    self.caves.bench_held.insert(id, line);
                }
            }
            if n == BUILD_HOLD {
                let meant = self.caves.bench_held.remove(&id);
                if meant.is_some() && meant == self.bench_shown(id) {
                    self.make_kit(id);
                } else {
                    self.seat_notices.push((id, "THE BENCH CHANGED UNDER YOUR HAND: LOOK AGAIN".into()));
                }
            }
            return;
        }
        self.caves.bench_held.remove(&id);
        let held = self.caves.build_hold.remove(&id).unwrap_or(0);
        if was && held < BUILD_HOLD {
            let n = self.bench_lines().len().max(1) as u8;
            let at = self.caves.bench_line.entry(id).or_default();
            *at = (*at + 1) % n;
            self.sounds.push("hit");
        }
    }

    pub(crate) fn kit_lacks(&self, cost: &[(&str, u32)]) -> Option<String> {
        let mut lack = Vec::new();
        for (good, n) in cost {
            let have = if strata::is_critical(good) {
                self.home.strata.vault.get(*good).copied().unwrap_or(0)
            } else {
                self.home.industry.amount(good)
            };
            if have < *n {
                lack.push(format!("{} {}", n - have, good_name(good)));
            }
        }
        (!lack.is_empty()).then(|| lack.join(", "))
    }

    fn make_kit(&mut self, id: u32) {
        let Some(line) = self.bench_shown(id) else { return };
        if let Line::Order(i) = line {
            self.take_order(usize::from(i));
            self.caves.bench_line.insert(id, 0);
            return;
        }
        if line == Line::Knock {
            self.start_knocking(id);
            return;
        }
        if let Line::Follow(i) = line {
            self.follow_plan(id, usize::from(i));
            return;
        }
        if line == Line::ExportCave {
            self.export_cave(id);
            return;
        }
        if let Line::TakeIn(i) = line {
            self.ask_cave(id, usize::from(i));
            return;
        }
        if line == Line::Track && self.home.strata.track + super::handrails::ROLL > super::handrails::CARRY_MOST {
            self.seat_notices.push((id, format!("THE PARTY CARRIES ALL THE TRACK IT CAN: {}", self.home.strata.track)));
            return;
        }
        if line == Line::Cage && self.home.strata.cages >= super::elevators::CARRY_MOST {
            self.seat_notices.push((id, format!("THE PARTY CARRIES ALL THE CAGES IT CAN: {}", self.home.strata.cages)));
            return;
        }
        if line == Line::Strike {
            if self.home.strata.strike.is_some() {
                self.seat_notices.push((id, "A STRIKE IS ON".into()));
            } else {
                self.start_strike(id);
            }
            return;
        }
        let step = self.home.strata.kit.next(line).expect("an open line has a next step");
        if line == Line::Powder && self.home.strata.charges + kit::MADE_POWDER > super::charges::CARRY_MOST {
            self.seat_notices.push((id, format!("THE PARTY CARRIES ALL THE CHARGES IT CAN: {}", self.home.strata.charges)));
            return;
        }
        if self.home.industry.is_empty() {
            self.seat_notices.push((id, "FOUND THE KINGDOM: ITS STORES MAKE THE KIT".into()));
            return;
        }
        if let Some(lack) = self.kit_lacks(step.cost) {
            self.seat_notices.push((id, format!("{} WANTS {lack} MORE", step.name)));
            self.sounds.push("hit");
            return;
        }
        let stores: crate::kingdom::Stock =
            step.cost.iter().filter(|(g, _)| !strata::is_critical(g)).map(|(g, n)| ((*g).to_string(), *n)).collect();
        if !stores.is_empty() && self.home.industry.spend(crate::kingdom::catalog(), &stores).is_err() {
            self.seat_notices.push((id, format!("THE STORES CANNOT SPARE {}", step.name)));
            return;
        }
        for (good, n) in step.cost.iter().filter(|(g, _)| strata::is_critical(g)) {
            if let Some(held) = self.home.strata.vault.get_mut(*good) {
                *held -= n;
                if *held == 0 {
                    self.home.strata.vault.remove(*good);
                }
            }
        }
        if line == Line::Powder {
            self.home.strata.charges += kit::MADE_POWDER;
        } else if line == Line::Cage {
            self.home.strata.cages += 1;
        } else if line == Line::Track {
            // A roll made at the bench serves both books: what the party
            // carries below, and what it carries across the world map.
            self.home.strata.track += super::handrails::ROLL;
            self.home.world_track = (self.home.world_track + super::handrails::ROLL).min(super::handrails::CARRY_MOST);
        } else {
            self.home.strata.kit.raise(line);
        }
        self.home.strata.rev += 1;
        self.fit_kit();
        self.sounds.push("level_up");
        let line_words = format!("{} MADE: {}", step.name, step.does);
        let ids: Vec<u32> = self.players.keys().copied().collect();
        for pid in ids {
            self.seat_notices.push((pid, line_words.clone()));
        }
        if line != Line::Powder && line != Line::Cage && line != Line::Track {
            self.caves.bench_line.insert(id, 0);
        }
    }

    pub(crate) fn fit_kit(&mut self) {
        let kit = self.home.strata.kit;
        let fit = |seat: &mut super::Seat| {
            seat.tool = kit.tool_tier();
            seat.pack_extra = kit.pack * kit::PACK_STEP;
        };
        self.caves.seats.values_mut().for_each(fit);
        for f in self.caves.deep.values_mut() {
            f.seats.values_mut().for_each(fit);
        }
    }
}

pub fn ladder(kit: &kit::Kit) -> Vec<(Line, u8, u8)> {
    LINES.iter().map(|l| (*l, kit.level(*l), l.steps().len() as u8)).collect()
}
