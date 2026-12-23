use glam::Vec3;
use vfx_model::{Effect, Kind, Node, NodeId, Numbers};

use crate::plan::{bodies, linked, on};
use crate::{Body, Force};

/// Cells along each side of a block.
pub const BLOCK: u32 = 8;
/// Blocks along each side of the space that a gas can fill.
pub const SPACE: u32 = 64;
/// The most blocks that one gas may fill: 4 million cells, which take 245 MB.
pub const MOST_BLOCKS: u32 = 1 << 13;
/// Colours that a gradient is sampled at.
const COLORS: u8 = 64;

/// What stays the same for a *Gas* node while the effect plays.
#[derive(Clone, Debug, PartialEq)]
pub struct GasRoom {
    /// The node.
    pub id: NodeId,
    /// The size of a cell in metres. Larger than the node says where its sources would not
    /// fit into the space otherwise.
    pub cell: f32,
    /// The lowest corner of the space.
    pub origin: Vec3,
    /// The most blocks that can be filled at once.
    pub blocks: u32,
    /// Linear light that smoke reflects, from none of it to a lot.
    pub smoke: Vec<[f32; 4]>,
    /// Linear light that fire gives, from its cold end to its hot one.
    pub fire: Vec<[f32; 4]>,
}

/// What comes into a gas in a step.
#[derive(Clone, Debug, PartialEq)]
pub struct Feed {
    /// In all of these.
    pub bodies: Vec<Body>,
    /// Around the particles and lines of these nodes, sorted. Only one of the two can be empty.
    pub from: Vec<NodeId>,
    /// Whether it comes from the skin, not from everywhere inside.
    pub skin: bool,
    /// How much.
    pub amount: f32,
    /// How hot it is.
    pub heat: f32,
    /// How much of it can burn.
    pub fuel: f32,
    /// How fast, outwards, in m/s. Only from shapes.
    pub speed: f32,
}

/// What a *Gas* node does in one step.
#[derive(Clone, Debug, PartialEq)]
pub struct Gas {
    /// The node.
    pub id: NodeId,
    /// What comes in.
    pub feeds: Vec<Feed>,
    /// What moves it.
    pub forces: Vec<Force>,
    /// What is in its way.
    pub colliders: Vec<Body>,
    /// How strongly heat rises.
    pub rise: f32,
    /// How much small swirls are kept alive, from 0 to 1.
    pub swirl: f32,
    /// The share of fuel that burns in a second, as a rate.
    pub burn: f32,
    /// How much air is in the fuel already, from 0 to 1.
    pub air: f32,
    /// How unevenly heat rises.
    pub flicker: f32,
    /// How much smoke is left of what burns.
    pub soot: f32,
    /// How much burning gas expands.
    pub spread: f32,
    /// The share of smoke that vanishes in a second, as a rate.
    pub fade: f32,
    /// The share of heat that is lost in a second, as a rate.
    pub cool: f32,
}

impl GasRoom {
    pub(crate) fn all(effect: &Effect) -> Vec<Self> {
        let numbers = Numbers::at(effect, 0.);
        let rooms = on(effect, Kind::Gas).map(|node| {
            let feeds = feeds(effect, node, &numbers);
            let from = feeds.iter().flat_map(|f| &f.from);
            let from = from.filter_map(|id| effect.node(*id));
            let far = from.flat_map(|n| reach(effect, n, &numbers));
            let near = feeds.iter().flat_map(|f| &f.bodies).cloned();
            let boxes = near.chain(far).map(|b| b.bounds());
            let around = boxes.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])]);
            let [low, high] = around.unwrap_or([Vec3::ZERO; 2]);
            let side = (BLOCK * SPACE) as f32;
            let bright = numbers.get(node.id(), "bright").unwrap_or(1.);
            let wanted = numbers.get(node.id(), "cell").unwrap_or(0.05);
            // At least a quarter of the space stays free for the gas to spread.
            let cell = wanted.max((high - low).max_element() / (side * 0.75));
            // Sources are in the middle, but lower where there is heat that rises.
            let hot = feeds.iter().any(|f| f.heat > 0. || f.fuel > 0.);
            let rises = hot && numbers.get(node.id(), "rise").unwrap_or_default() > 0.;
            let middle = low.midpoint(high) / cell;
            let below = Vec3::new(0.5, if rises { 0.3 } else { 0.5 }, 0.5) * side;
            // It must hold the sources, and starts at a whole block.
            let half = (high.y - low.y) / cell / 2.;
            let below = below.with_y(below.y.max(half + 8.).min(side - half));
            let block = BLOCK as f32;
            let corner = (middle - below) / block;
            let corner = Vec3::from_array(corner.to_array().map(libm::floorf)) * block;
            Self {
                id: node.id(),
                cell,
                origin: corner * cell,
                blocks: MOST_BLOCKS,
                smoke: colors(effect, node, "smoke", |_| [0.42; 3]),
                fire: colors(effect, node, "fire", glowing)
                    .into_iter()
                    .map(|[r, g, b, a]| [r * bright, g * bright, b * bright, a])
                    .collect(),
            }
        });
        rooms.collect()
    }
}
impl Gas {
    pub(crate) fn new(effect: &Effect, node: &Node, numbers: &Numbers) -> Self {
        let number = |key| numbers.get(node.id(), key).unwrap_or_default();
        let forces = linked(effect, node.id(), "forces");
        Self {
            id: node.id(),
            feeds: feeds(effect, node, numbers),
            forces: forces
                .filter_map(|n| Force::new(n, numbers, bodies(effect, n, "within", numbers)))
                .collect(),
            colliders: bodies(effect, node, "colliders", numbers),
            rise: number("rise"),
            swirl: number("swirl"),
            burn: number("burn"),
            air: number("air"),
            flicker: number("flicker"),
            soot: number("soot"),
            spread: number("spread"),
            fade: number("fade"),
            cool: number("cool"),
        }
    }
}

pub fn feeds(effect: &Effect, node: &Node, numbers: &Numbers) -> Vec<Feed> {
    let feeds = linked(effect, node.id(), "sources").filter_map(|n| {
        let bodies = bodies(effect, n, "shapes", numbers);
        let number = |key| numbers.get(n.id(), key).unwrap_or_default();
        let results = linked(effect, n.id(), "points").chain(linked(effect, n.id(), "lines"));
        let mut from: Vec<_> = results.map(Node::id).collect();
        from.sort_unstable_by_key(|id| id.0);
        from.dedup();
        (!bodies.is_empty() || !from.is_empty()).then(|| Feed {
            bodies,
            from,
            skin: n.choice("from") == Some("Skin"),
            amount: number("amount"),
            heat: number("heat"),
            fuel: number("fuel"),
            speed: number("speed"),
        })
    });
    feeds.collect()
}
/// The shapes between which the particles or the lightning of a node are, more or less.
fn reach(effect: &Effect, node: &Node, numbers: &Numbers) -> Vec<Body> {
    let ends = ["start", "end"].map(|key| bodies(effect, node, key, numbers));
    let sources = linked(effect, node.id(), "sources");
    let begin = sources.flat_map(|n| bodies(effect, n, "shapes", numbers));
    ends.into_iter().flatten().chain(begin).collect()
}
/// The colour of what glows, from 900 degrees at 0 to 2200 at 1. It looks yellow and white where
/// it is very bright.
pub fn glowing(heat: f32) -> [f32; 3] {
    [1., 0.06 + 0.42 * heat, 0.002 + 0.13 * heat * heat * heat]
}
fn colors(effect: &Effect, node: &Node, key: &str, other: fn(f32) -> [f32; 3]) -> Vec<[f32; 4]> {
    let gradient = linked(effect, node.id(), key).find_map(|n| n.gradient("colors"));
    let colors = (0..COLORS).map(|i| {
        let at = f32::from(i) / f32::from(COLORS - 1);
        let [r, g, b] = gradient.as_ref().map_or_else(|| other(at), |g| g.at(at));
        [r, g, b, 1.]
    });
    colors.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Plan;
    use vfx_model::Value;
    use vfx_model::examples::EXAMPLES;

    #[test]
    fn sources_fit_into_the_space() {
        for size in [0.01, 1., 300., 10_000.] {
            let mut e = Effect::new("Smoke");
            let ids = [Kind::Shape, Kind::Source, Kind::Gas].map(|k| e.add(k, "").unwrap());
            let [shape, source, gas] = ids;
            for (id, key, value) in [
                (shape, "width", size),
                (shape, "height", size),
                (shape, "y", size),
                (source, "heat", 1.),
            ] {
                e.set(id, key, Value::Number(value)).unwrap();
            }
            e.connect((shape, "shape"), (source, "shapes")).unwrap();
            e.connect((source, "source"), (gas, "sources")).unwrap();
            let plan = Plan::new(&e);
            let room = &plan.gas[0];
            let end = room.origin + (BLOCK * SPACE) as f32 * room.cell;
            let [low, high] = plan.frame(0).gas[0].feeds[0].bodies[0].bounds();
            assert!(
                room.origin.cmplt(low).all() && high.cmplt(end).all(),
                "{size}"
            );
            assert!(room.cell >= 0.05);
        }
    }
    #[test]
    fn fire_takes_its_colours_and_its_burst() {
        let fireball = EXAMPLES.iter().find(|e| e.name == "Fireball").unwrap();
        let plan = Plan::new(&(fireball.effect)());
        let hot = plan.gas[0].fire[63];
        // As bright as is said, and more yellow than red where it is hot.
        assert!(
            (hot[0] - 0.15).abs() < 0.01 && hot[1] > 0.4 * hot[0],
            "{hot:?}"
        );
        assert!(plan.gas[0].smoke[63][0] < 0.05);
        assert!(plan.frame(10).gas[0].feeds[0].amount > 5.);
        assert_eq!(plan.frame(100).gas[0].feeds[0].amount, 0.);
    }
}
