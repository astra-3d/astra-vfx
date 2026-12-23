//! Draws effects, for the window and for pictures alike.
//!
//! So far these are the stage, with a floor and the outlines of shapes, particles,
//! lightning, smoke, fire and liquids.

/// How much light smoke of 1 takes away on a metre. The same number is in `fog.wgsl`.
pub const DENSE: f32 = 6.;

mod eye;
mod fog;
mod glow;
mod outline;
mod rock;
mod stage;
mod wet;

pub use eye::Eye;
pub use fog::{Light, Shine};
pub use glam::Vec3;
pub use glow::{Glow, Shown};
pub use outline::outline;
pub use stage::{Line, Stage, Target};

#[test]
fn smoke_is_as_dense_as_the_shader_says() {
    let line = format!("const DENSE = {DENSE}.;");
    assert!(include_str!("fog.wgsl").contains(&line), "{line}");
}
