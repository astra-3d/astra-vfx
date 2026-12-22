//! Draws effects, for the window and for pictures alike.
//!
//! So far these are the stage, with a floor and the outlines of shapes, and particles.

mod eye;
mod glow;
mod outline;
mod stage;

pub use eye::Eye;
pub use glam::Vec3;
pub use glow::Glow;
pub use outline::outline;
pub use stage::{Line, Stage, Target};
