//! The document of Astra VFX.
//!
//! # Owns
//!
//! - [`Effect`]: a graph without circles of [`Node`]s and [`Link`]s, holding only the settings
//!   that differ from their defaults.
//! - The table of all [`Kind`]s of nodes with their pins and settings. The editor, the file
//!   format and the solvers all read this one table.
//! - [`Gradient`]s, [`Curve`]s, and [`Numbers`]: what every number is at a moment.
//! - The file format, which is checked when it is read.
//!
//! # Does not own
//!
//! Anything that an effect turns into, and how it looks in a window.
//!
//! ```
//! use vfx_model::{Effect, Kind};
//!
//! let mut effect = Effect::new("Drop");
//! let ball = effect.add(Kind::Shape, "Ball").unwrap();
//! let source = effect.add(Kind::Source, "Water").unwrap();
//! effect.connect((ball, "shape"), (source, "shapes")).unwrap();
//! let read = Effect::from_json(&effect.to_json()).unwrap();
//! assert_eq!(read, effect);
//! ```

mod curve;
mod effect;
pub mod examples;
mod gradient;
mod kind;
mod numbers;

pub use curve::{Curve, Knot, MAX_KNOTS, Preset};
pub use effect::{Effect, EffectError, Link, MAX_LINKS, MAX_NODES, Node, NodeId, Value};
pub use gradient::{Blend, Gradient, MAX_STOPS, Stop};
pub use kind::{Carries, Holds, Input, Kind, Output, Property, Target};
pub use numbers::Numbers;
