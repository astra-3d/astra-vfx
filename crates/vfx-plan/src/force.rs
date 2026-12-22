use glam::Vec3;
use vfx_model::{Kind, Node, Numbers};

use crate::Body;
use crate::body::{three, turn};

/// How a [`Force`] works.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Push {
    /// The same everywhere, in m/s².
    Even(Vec3),
    /// Towards a place, half as strong at `reach` metres.
    Towards {
        /// The place.
        place: Vec3,
        /// In m/s² at the place.
        strength: f32,
        /// Where half is left.
        reach: f32,
    },
    /// Around an axis, half as strong at `reach` metres from it.
    Around {
        /// A point of the axis.
        place: Vec3,
        /// The direction of the axis, with length 1.
        axis: Vec3,
        /// In m/s² at the axis.
        strength: f32,
        /// Where half is left.
        reach: f32,
    },
    /// Swirls.
    Swirls {
        /// In m/s².
        strength: f32,
        /// How large the largest are, in metres.
        size: f32,
        /// How often they change in a second.
        change: f32,
        /// Swirls with different seeds have nothing in common.
        seed: u32,
    },
    /// Slows down: the share of speed that is lost in a second, as a rate.
    Slow(f32),
}

/// A force at a moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Force {
    /// How it works.
    pub push: Push,
    /// It only works inside of any of these, or everywhere if there are none.
    pub within: Vec<Body>,
}
impl Force {
    pub(crate) fn new(node: &Node, numbers: &Numbers, within: Vec<Body>) -> Option<Self> {
        let id = node.id();
        let number = |key| numbers.get(id, key).unwrap_or_default();
        let place = || three(numbers, id, ["x", "y", "z"]);
        let push = match node.kind() {
            Kind::Push => Push::Even(place()),
            Kind::Pull => Push::Towards {
                place: place(),
                strength: number("strength"),
                reach: number("reach"),
            },
            Kind::Vortex => Push::Around {
                place: place(),
                axis: turn(numbers, id) * Vec3::Y,
                strength: number("strength"),
                reach: number("reach"),
            },
            Kind::Turbulence => Push::Swirls {
                strength: number("strength"),
                size: number("size"),
                change: number("change"),
                seed: id.0,
            },
            Kind::Drag => Push::Slow(number("strength")),
            _ => return None,
        };
        Some(Self { push, within })
    }
}
