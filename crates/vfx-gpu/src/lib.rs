//! What every solver needs on the graphics card, and nothing about effects.
//!
//! - [`Scan`] makes running sums, which is how the card counts and gives out places.
//! - [`Sort`] orders keys, each with a value.
//! - [`Points`], [`Lines`] and [`Volume`] are what solvers give and drawing and exports take.
//! - [`Timer`] tells how long each pass takes.
//!
//! How much there is to do is read from a buffer, so the processor never has to know it.
//! Only what Metal, Vulkan and DirectX 12 all have is used.

mod device;
mod results;
mod scan;
mod shader;
mod sort;
mod timer;

pub use device::{Gpu, GpuError};
pub use results::{Lines, Points, Volume, WEIGHT};
pub use scan::Scan;
pub use shader::{Kernel, Shader};
pub use sort::Sort;
pub use timer::Timer;

/// The most elements that a [`Scan`] or a [`Sort`] takes: 32 bits for each still fit into the
/// smallest buffer that every graphics card can bind.
pub const MOST: u32 = 1 << 25;
