//! Draws effects, for the window and for pictures alike.
//!
//! So far this is the empty stage: a floor, and the outlines of shapes.

mod eye;
mod outline;
mod stage;

pub use eye::Eye;
pub use glam::Vec3;
pub use outline::outline;
pub use stage::{Line, Stage, Target};
