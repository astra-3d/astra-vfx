use std::f32::consts::PI;

use glam::{EulerRot, Quat, Vec3};
use vfx_model::{Kind, Node, NodeId, Numbers};

/// What a [`Body`] looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// Round, or an egg if its sizes differ.
    Ball,
    /// With six flat sides.
    Box,
    /// Upright.
    Cylinder,
    /// With its tip upwards.
    Cone,
    /// An upright cylinder with round ends.
    Capsule,
    /// Lying flat.
    Ring,
}

/// A *Shape* at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    /// What it looks like.
    pub form: Form,
    /// Half of its width, height and depth, in metres.
    pub half: Vec3,
    /// Its middle.
    pub place: Vec3,
    /// How it is turned around its middle.
    pub turn: Quat,
}
impl Body {
    /// None for nodes that are no *Shape*.
    #[must_use]
    pub fn new(node: &Node, numbers: &Numbers) -> Option<Self> {
        if node.kind() != Kind::Shape {
            return None;
        }
        let form = match node.choice("form")? {
            "Box" => Form::Box,
            "Cylinder" => Form::Cylinder,
            "Cone" => Form::Cone,
            "Capsule" => Form::Capsule,
            "Ring" => Form::Ring,
            _ => Form::Ball,
        };
        Some(Self {
            form,
            half: three(numbers, node.id(), ["width", "height", "depth"]) / 2.,
            place: three(numbers, node.id(), ["x", "y", "z"]),
            turn: turn(numbers, node.id()),
        })
    }
    /// The lowest and highest corner of a box around it, however it is turned.
    #[must_use]
    pub fn bounds(&self) -> [Vec3; 2] {
        let half = [Vec3::X, Vec3::Y, Vec3::Z].map(|v| (self.turn * (v * self.half)).abs());
        let half = half.into_iter().sum::<Vec3>();
        [self.place - half, self.place + half]
    }
}

pub fn three(numbers: &Numbers, id: NodeId, keys: [&str; 3]) -> Vec3 {
    Vec3::from(keys.map(|key| numbers.get(id, key).unwrap_or_default()))
}
/// Where a node stands and how it is turned, if it has settings for that.
#[must_use]
pub fn standing(node: &Node, numbers: &Numbers) -> (Vec3, Quat) {
    let place = three(numbers, node.id(), ["x", "y", "z"]);
    (place, turn(numbers, node.id()))
}
/// Around X first, then Y, then Z.
pub fn turn(numbers: &Numbers, id: NodeId) -> Quat {
    let turn = three(numbers, id, ["turn_x", "turn_y", "turn_z"]) * (PI / 180.);
    Quat::from_euler(EulerRot::ZYX, turn.z, turn.y, turn.x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vfx_model::{Effect, Holds, Value};

    #[test]
    fn a_shape_is_turned_around_x_then_y() {
        let mut e = Effect::new("Test");
        let id = e.add(Kind::Shape, "Shape").unwrap();
        for key in ["turn_x", "turn_y"] {
            e.set(id, key, Value::Number(90.)).unwrap();
        }
        let body = Body::new(e.node(id).unwrap(), &Numbers::at(&e, 0.)).unwrap();
        // Up goes to the front and then to the right.
        assert!((body.turn * Vec3::Y).abs_diff_eq(Vec3::X, 1e-5));
    }
    #[test]
    fn every_form_of_the_table_is_known() {
        let Holds::Choice(names) = Kind::Shape.property("form").unwrap().holds else {
            panic!("the form is a choice");
        };
        let mut e = Effect::new("Test");
        let id = e.add(Kind::Shape, "Shape").unwrap();
        for name in names {
            e.set(id, "form", Value::Choice((*name).into())).unwrap();
            let body = Body::new(e.node(id).unwrap(), &Numbers::at(&e, 0.)).unwrap();
            assert_eq!(format!("{:?}", body.form), **name);
        }
    }
}
