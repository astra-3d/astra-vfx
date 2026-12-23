//! Draws effects, for the window and for pictures alike.
//!
//! So far these are the stage, with a floor and the outlines of shapes, particles,
//! lightning, smoke, fire and liquids.

mod eye;
mod fog;
mod glow;
mod outline;
mod stage;
mod wet;

pub use eye::Eye;
pub use fog::{Light, Shine};
pub use glam::Vec3;
pub use glow::{Glow, Shown};
pub use outline::outline;
pub use stage::{Line, Stage, Target};
