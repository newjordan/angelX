//! The assay: reading a new head's core against the gauge.
//!
//! The moment a mine head is timbered in, its core is up on the gauge: a
//! needle swings across it, and somewhere on it is the band where this body
//! reads true. Tap E with the needle in the band for a true assay (the head
//! cuts two more a shift for good), near it for a fair one (one more), or
//! let the needle swing and take the rough reading. A rich body's band is
//! wide, a thin one's narrow; where it lies is the body's own.
use super::{Field, delving};
use crate::rules::Run;
use serde::{Deserialize, Serialize};

pub const PERIOD: u32 = 64;
pub const WINDOW: u32 = 3 * PERIOD;
pub const GAUGE: i32 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gauge {
    pub head: u16,
    pub start: u32,
    pub centre: u8,
    pub half: u8,
}

impl Gauge {
    pub fn new(head: usize, start: u32, layer: u16, body: u8, richness: u8) -> Self {
        let h = (u32::from(layer).wrapping_mul(2_654_435_761) ^ u32::from(body).wrapping_mul(40_503)) >> 7;
        Gauge { head: head as u16, start, centre: 22 + (h % 57) as u8, half: 3 + 2 * richness.min(3) }
    }

    pub fn needle(&self, tick: u32) -> i32 {
        let t = (tick.saturating_sub(self.start) % PERIOD) as i32;
        let half = PERIOD as i32 / 2;
        if t < half { t * GAUGE / half } else { (PERIOD as i32 - t) * GAUGE / half }
    }

    pub fn read(&self, tick: u32) -> u8 {
        let off = (self.needle(tick) - i32::from(self.centre)).abs();
        if off <= i32::from(self.half) {
            2
        } else if off <= 2 * i32::from(self.half) {
            1
        } else {
            0
        }
    }

    pub fn over(&self, tick: u32) -> bool {
        tick >= self.start + WINDOW
    }
}

impl Field {
    pub fn gauge_of(&self, id: u32) -> Option<&Gauge> {
        self.gauges.get(&id)
    }
}

impl Run {
    pub(crate) fn raise_gauge(&mut self, id: u32, head: usize) {
        let h = &self.home.strata.heads[head];
        let g = Gauge::new(head, self.tick as u32, h.layer, h.body, h.richness);
        self.caves.gauges.insert(id, g);
        self.seat_notices.push((id, "ASSAY THE CORE: TAP E IN THE BAND".into()));
    }

    pub(crate) fn tend_gauge(&mut self, id: u32, pressed: bool) -> bool {
        let Some(g) = self.caves.gauges.get(&id).copied() else { return false };
        let tick = self.tick as u32;
        if !pressed && !g.over(tick) {
            return false;
        }
        self.caves.gauges.remove(&id);
        if pressed {
            self.caves.read_press.insert(id);
        }
        let k = usize::from(g.head);
        let Some(head) = self.home.strata.heads.get_mut(k) else { return true };
        let reading = if pressed { g.read(tick) } else { 0 };
        head.assay = reading;
        self.home.strata.rev += 1;
        let (line, sound) = match reading {
            2 => ("A TRUE ASSAY: THE HEAD CUTS TWO MORE A SHIFT", "level_up"),
            1 => ("A FAIR ASSAY: THE HEAD CUTS ONE MORE A SHIFT", "spoil_pickup"),
            _ => ("A ROUGH ASSAY: THE HEAD CUTS AS IT CUTS", "hit"),
        };
        self.seat_notices.push((id, line.into()));
        self.sounds.push(sound);
        if reading == 2 {
            self.honour("assay", "THE FIRST TRUE ASSAY".into(), id);
        }
        true
    }
}

pub fn gauge_sound(g: &Gauge, heads: &[delving::Head]) -> bool {
    heads.get(usize::from(g.head)).is_some()
}
