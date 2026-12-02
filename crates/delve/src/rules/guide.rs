//! The way on, below. Once a room is clear, one of its doorways is marked
//! toward the floor's next aim: the boss while the boss door will open,
//! somewhere unexplored while the key is still out there, otherwise the
//! way down. The marked doorway is the first step of the shortest walk
//! through open doors.
//!
//! The way to the boss. A party five minutes on a floor (`BOSS_HINT_AFTER`)
//! that has not yet found its guardian is shown the way: an arrow at the
//! edge of every seat's view, toward the doorway of the shortest walk to
//! it (on an open map, toward the next chamber along the passages, and the
//! guardian's own once it is next). While the boss door is shut and nobody
//! carries the Boss Key, it leads to the key first: where it lies, else to
//! the chiefs who hold it. It reads only the floor's clock
//! (`Run::floor_began`) and the floor itself, which every seat holds.
use super::*;

pub const BOSS_HINT_AFTER: u64 = 5 * 60 * HZ as u64;
pub const TO_THE_BOSS: &str = "TO THE BOSS";
pub const TO_THE_KEY: &str = "TO THE KEY";

impl Run {
    pub fn way_on(&self) -> Option<(usize, &'static str)> {
        if self.at_home_now()
            || self.room().kind.in_world()
            || self.room().way_back().is_some()
            || self.barred()
        {
            return None;
        }
        let rooms = &self.dungeon.rooms;
        let boss = self
            .boss_gates
            .as_ref()
            .map(|g| (g.guardian, g.guardian_defeated));
        let (aims, name): (Vec<usize>, &'static str) = match boss {
            Some((_, false)) if self.boss_door_shut() && self.key_bearer().is_none() => (
                (0..rooms.len()).filter(|&i| !rooms[i].visited).collect(),
                "Find the key",
            ),
            Some((room, false)) => (vec![room], "To the boss"),
            _ => {
                let down: Vec<usize> = (0..rooms.len())
                    .filter(|&i| matches!(rooms[i].kind, RoomKind::Stairs | RoomKind::Lair))
                    .collect();
                if down.is_empty() {
                    ((0..rooms.len()).filter(|&i| !rooms[i].visited).collect(), "Explore")
                } else {
                    (down, "Down the stairs")
                }
            }
        };
        if aims.contains(&self.at) {
            return None;
        }
        let mut far = vec![usize::MAX; rooms.len()];
        let mut queue = std::collections::VecDeque::new();
        for &aim in &aims {
            far[aim] = 0;
            queue.push_back(aim);
        }
        while let Some(room) = queue.pop_front() {
            for dir in 0..4 {
                if let Some(next) = self.dungeon.neighbour(room, dir)
                    && far[next] == usize::MAX
                {
                    far[next] = far[room] + 1;
                    queue.push_back(next);
                }
            }
        }
        (0..4)
            .filter_map(|dir| {
                let next = self.dungeon.neighbour(self.at, dir)?;
                (far[next] != usize::MAX).then_some((far[next], dir))
            })
            .min()
            .map(|(_, dir)| (dir, name))
    }
}

impl Run {
    pub fn boss_way(&self, focus: Option<u32>) -> Option<((f32, f32), &'static str)> {
        if !self.active()
            || self.floor_began == 0
            || self.tick < self.floor_began.saturating_add(BOSS_HINT_AFTER)
            || self.dungeon.depth == 0
            || self.dungeon.rooms.is_empty()
            || self.at >= self.dungeon.rooms.len()
            || self.at_home_now()
            || self.room().kind.in_world()
        {
            return None;
        }
        if let Some(open) = &self.dungeon.open {
            return self.open_boss_way(open, focus).map(|at| (at, TO_THE_BOSS));
        }
        if self.barred() || self.room().way_back().is_some() {
            return None;
        }
        let rooms = &self.dungeon.rooms;
        let aim = self.guardian_icon_room().filter(|&g| g < rooms.len())?;
        if aim == self.at || rooms[aim].visited {
            return None;
        }
        let key: Vec<usize> = if self.boss_door_shut() && self.key_bearer().is_none() {
            match self.works.key.hold {
                keyring::Hold::Lying { room, .. } => vec![room],
                _ => self.boss_leader_rooms().collect(),
            }
        } else {
            Vec::new()
        };
        let key: Vec<usize> = key.into_iter().filter(|&r| r < rooms.len()).collect();
        let (aims, name) = if key.is_empty() { (vec![aim], TO_THE_BOSS) } else { (key, TO_THE_KEY) };
        if aims.contains(&self.at) {
            return None;
        }
        let shut = (name == TO_THE_KEY).then_some(aim);
        let mut far = vec![usize::MAX; rooms.len()];
        let mut queue = std::collections::VecDeque::new();
        for &aim in &aims {
            far[aim] = 0;
            queue.push_back(aim);
        }
        while let Some(room) = queue.pop_front() {
            for dir in 0..4 {
                if let Some(next) = self.dungeon.neighbour(room, dir)
                    && far[next] == usize::MAX
                    && Some(next) != shut
                {
                    far[next] = far[room] + 1;
                    queue.push_back(next);
                }
            }
        }
        let (_, dir) = (0..4)
            .filter_map(|dir| {
                let next = self.dungeon.neighbour(self.at, dir)?;
                (far[next] != usize::MAX).then_some((far[next], dir))
            })
            .min()?;
        let room = self.room();
        let (w, h) = (room.width(), room.height());
        let wall = 0.5 * TILE_UNITS;
        let at = match dir {
            0 => (w / 2.0, wall),
            1 => (w - wall, h / 2.0),
            2 => (w / 2.0, h - wall),
            _ => (wall, h / 2.0),
        };
        Some((at, name))
    }

    pub(super) fn keep_floor_clock(&mut self) {
        if self.floor_began == 0 && self.dungeon.depth > 0 {
            self.floor_began = self.tick.max(1);
        }
    }

    fn open_boss_way(&self, open: &layout::open::Open, focus: Option<u32>) -> Option<(f32, f32)> {
        if self.at != open.map {
            return None;
        }
        let g = usize::from(open.guardian);
        let guardian = open.chambers.get(g)?;
        if guardian.cleared || guardian.seen {
            return None;
        }
        let standing = |h: &&Hero| h.hp > 0 && !h.absent;
        let hero = focus
            .and_then(|id| self.players.get(&id))
            .filter(standing)
            .or_else(|| self.players.values().find(standing))?;
        let here = open.nearest(hero.x, hero.y);
        if here >= open.chambers.len() {
            return None;
        }
        let n = open.chambers.len();
        let mut far = vec![usize::MAX; n];
        let mut queue = std::collections::VecDeque::from([g]);
        far[g] = 0;
        while let Some(c) = queue.pop_front() {
            for &(a, b) in &open.links {
                let (a, b) = (usize::from(a), usize::from(b));
                let next = if a == c { b } else if b == c { a } else { continue };
                if next < n && far[next] == usize::MAX {
                    far[next] = far[c] + 1;
                    queue.push_back(next);
                }
            }
        }
        let next = if far[here] <= 1 || far[here] == usize::MAX {
            g
        } else {
            open.links
                .iter()
                .filter_map(|&(a, b)| {
                    let (a, b) = (usize::from(a), usize::from(b));
                    if a == here { Some(b) } else if b == here { Some(a) } else { None }
                })
                .filter(|&c| c < n && far[c] < far[here])
                .min_by_key(|&c| (far[c], c))
                .unwrap_or(g)
        };
        Some(open.chambers[next].centre())
    }

    pub fn home_way(&self) -> Option<((f32, f32), &'static str)> {
        if !self.at_home_now() || self.room().kind != RoomKind::Home || self.home.deepest > 0 {
            return None;
        }
        let (c, r, w, h) = home::STAIRWELL;
        Some((
            ((c as f32 + w as f32 / 2.0) * TILE_UNITS, (r as f32 + h as f32 / 2.0) * TILE_UNITS),
            "Down the stair",
        ))
    }
}

#[cfg(test)]
#[path = "../../tests/rules/together_guide__tests.rs"]
mod tests;
#[cfg(test)]
#[path = "../../tests/rules/guide_boss_way__tests.rs"]
mod boss_way_tests;
