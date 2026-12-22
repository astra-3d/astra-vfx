use glam::Vec3;
use vfx_model::{Effect, Kind, Node, NodeId, Numbers};

use crate::plan::{linked, on};
use crate::standing;

/// What shines.
#[derive(Clone, Debug, PartialEq)]
pub enum Shine {
    /// From far away. The direction to it, with length 1.
    Sun(Vec3),
    /// From a place.
    Lamp(Vec3),
    /// The particles and the lightning of these nodes, all of them together.
    Results(Vec<NodeId>),
}
/// A *Light* node at a moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    /// The node.
    pub id: NodeId,
    /// What shines.
    pub shine: Shine,
    /// Linear light. That of a lamp is what arrives one metre away.
    pub color: [f32; 3],
}
impl Light {
    pub(crate) fn all(effect: &Effect, numbers: &Numbers) -> Vec<Self> {
        let lights = on(effect, Kind::Light).map(|node| {
            let strength = numbers.get(node.id(), "strength").unwrap_or_default();
            let mut colors = linked(effect, node.id(), "color");
            let color = colors.find_map(|n| n.gradient("colors"));
            // The end that is hot.
            let color = color.map_or([1.; 3], |g| g.at(1.));
            Self {
                id: node.id(),
                shine: shine(effect, node, numbers),
                color: color.map(|v| v * strength),
            }
        });
        lights.collect()
    }
}
fn shine(effect: &Effect, node: &Node, numbers: &Numbers) -> Shine {
    let is_linked = |key| effect.links_to(node.id(), key).next().is_some();
    if is_linked("points") || is_linked("lines") {
        let mut from: Vec<_> = linked(effect, node.id(), "points")
            .chain(linked(effect, node.id(), "lines"))
            .map(Node::id)
            .collect();
        from.sort_unstable_by_key(|id| id.0);
        from.dedup();
        return Shine::Results(from);
    }
    let (place, turn) = standing(node, numbers);
    if node.choice("form") == Some("Sun") {
        // It shines away from the viewer until it is turned.
        Shine::Sun(turn * Vec3::Z)
    } else {
        Shine::Lamp(place)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vfx_model::Value;

    #[test]
    fn lights_shine_from_where_they_say() {
        let mut e = Effect::new("Test");
        let ids = [Kind::Light, Kind::Light, Kind::Light, Kind::Particles];
        let [lamp, sun, glow, sparks] = ids.map(|k| e.add(k, "").unwrap());
        e.set(lamp, "y", Value::Number(3.)).unwrap();
        e.set(lamp, "strength", Value::Number(2.)).unwrap();
        e.set(sun, "form", Value::Choice("Sun".into())).unwrap();
        e.set(sun, "turn_x", Value::Number(-90.)).unwrap();
        e.connect((sparks, "points"), (glow, "points")).unwrap();
        e.connect((sparks, "trails"), (glow, "lines")).unwrap();
        let lights = Light::all(&e, &Numbers::at(&e, 0.));
        assert_eq!(lights[0].shine, Shine::Lamp(Vec3::new(0., 3., 0.)));
        assert_eq!(lights[0].color, [2.; 3]);
        let Shine::Sun(way) = lights[1].shine else {
            panic!("no sun");
        };
        assert!(way.distance(Vec3::Y) < 1e-5, "{way}");
        assert_eq!(lights[2].shine, Shine::Results(vec![sparks]));
    }
}
