//! Drawing: a run, or the realm's overworld, into a picture. Pure: the same
//! input draws the same bytes.

pub mod art;
pub use crate::motion;
pub mod escape;
pub mod genie;
pub mod creation;
pub mod braille;
pub mod overworld;
pub mod racers;
pub mod stack;
pub mod stack_art;
pub mod world3d;

#[cfg(any(test, feature = "testing"))]
pub mod arcade;

#[cfg(test)]
#[path = "../arcade_gate.rs"]
mod arcade_floor;
#[cfg(test)]
#[path = "../tests/render/arcade__gates.rs"]
mod arcade_tests;

pub mod viewer;
