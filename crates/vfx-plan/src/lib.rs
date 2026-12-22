//! Turns the graph of an effect into plain lists of what there is to do at a moment.
//!
//! Solvers read these lists and know nothing of nodes and links. Like the numbers they are
//! made of, they depend only on the effect and the step.

mod body;
mod force;
mod plan;

pub use body::{Body, Form};
pub use force::{Force, Push};
pub use glam::{Quat, Vec3};
pub use plan::{Frame, MOST_PARTICLES, Particles, Plan, Room, STEP, Source};
