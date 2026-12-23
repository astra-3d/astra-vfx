//! Turns the graph of an effect into plain lists of what there is to do at a moment.
//!
//! Solvers read these lists and know nothing of nodes and links. Like the numbers they are
//! made of, they depend only on the effect and the step.

mod body;
mod force;
mod gas;
mod light;
mod liquid;
mod pack;
mod plan;
mod strike;

pub use body::{Body, Form, standing};
pub use force::{Force, Push};
pub use gas::{BLOCK, Feed, Gas, GasRoom, MOST_BLOCKS, SPACE};
pub use glam::{EulerRot, Quat, Vec3};
pub use light::{Light, Shine};
pub use liquid::{Liquid, LiquidRoom, MOST_DROPS, MOST_WET_BLOCKS};
pub use pack::{BODIES, FORCES, PackedBody, PackedForce};
pub use plan::{Frame, MOST_PARTICLES, Particles, Plan, Room, STEP, Source, whole};
pub use strike::{Bolt, Strike};
pub use vfx_model::NodeId;
