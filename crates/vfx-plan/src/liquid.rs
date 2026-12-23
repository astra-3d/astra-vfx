use glam::Vec3;
use vfx_model::{Effect, Kind, Node, NodeId, Numbers};

use crate::gas::{BLOCK, Feed, SPACE, feeds};
use crate::plan::{bodies, linked, on};
use crate::{Body, Force};

/// The most blocks that one liquid may touch: 2 million cells.
pub const MOST_WET_BLOCKS: u32 = 1 << 12;
/// The most drops of one liquid.
pub const MOST_DROPS: u32 = 1 << 20;

/// What stays the same for a *Liquid* node while the effect plays.
#[derive(Clone, Debug, PartialEq)]
pub struct LiquidRoom {
    /// The node.
    pub id: NodeId,
    /// The size of a cell in metres. Larger than the node says where its sources would not
    /// fit into the space otherwise.
    pub cell: f32,
    /// The lowest corner of the space.
    pub origin: Vec3,
    /// The most blocks that can be touched at once.
    pub blocks: u32,
    /// The most drops at once.
    pub drops: u32,
    /// Linear light that paint reflects, across its source. None for clear water.
    pub colors: Option<Vec<[f32; 4]>>,
    /// Whether it is hot and glows. Then `colors` is what it sends out, from cold to hot.
    pub molten: bool,
    /// Whether something takes its foam.
    pub foam: bool,
}

/// What a *Liquid* node does in one step.
#[derive(Clone, Debug, PartialEq)]
pub struct Liquid {
    /// The node.
    pub id: NodeId,
    /// What comes in. Only from shapes so far.
    pub feeds: Vec<Feed>,
    /// What moves it.
    pub forces: Vec<Force>,
    /// What is in its way.
    pub colliders: Vec<Body>,
    /// Where it vanishes.
    pub drains: Vec<Body>,
    /// From water at 0 to something that hardly flows at 1.
    pub thickness: f32,
    /// How lively it is, from 0 to 1.
    pub splash: f32,
    /// How much its surface pulls together, from 0 to 1.
    pub tension: f32,
    /// How quickly its skin cools where it glows, as a rate for a second.
    pub cool: f32,
    /// How much foam comes up, from 0 to 1. None where nobody asks for it.
    pub foam: f32,
}

/// What molten rock sends out, from 600 degrees at 0 to 1200 at 1: far redder than flames.
fn lava(heat: f32) -> [f32; 3] {
    let h = heat * heat * heat;
    [1., 0.008 + 0.12 * h, 0.002 + 0.02 * h * heat]
}
/// Whether something takes the foam of a liquid.
fn gives_foam(effect: &Effect, id: NodeId) -> bool {
    let mut links = effect.links().iter();
    links.any(|l| l.from.0 == id && l.from.1 == "foam")
}
impl LiquidRoom {
    pub(crate) fn all(effect: &Effect) -> Vec<Self> {
        let numbers = Numbers::at(effect, 0.);
        let rooms = on(effect, Kind::Liquid).map(|node| {
            let feeds = feeds(effect, node, &numbers);
            let boxes = feeds.iter().flat_map(|f| &f.bodies).map(Body::bounds);
            let around = boxes.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])]);
            let [low, high] = around.unwrap_or([Vec3::ZERO; 2]);
            let side = (BLOCK * SPACE) as f32;
            let wanted = numbers.get(node.id(), "cell").unwrap_or(0.05);
            let cell = wanted.max((high - low).max_element() / (side * 0.75));
            // It falls and spreads, so most of the space is below its sources and around them.
            let half = (high.y - low.y) / cell / 2.;
            let below = Vec3::new(0.5, 0.8, 0.5) * side;
            let below = below.with_y(below.y.min(side - half - 8.));
            let block = BLOCK as f32;
            let corner = (low.midpoint(high) / cell - below) / block;
            let corner = Vec3::from_array(corner.to_array().map(libm::floorf)) * block;
            let gradient = linked(effect, node.id(), "color").find_map(|n| n.gradient("colors"));
            let glow = numbers.get(node.id(), "glow").unwrap_or(0.);
            let molten = glow > 0.;
            let bright = if molten { glow } else { 1. };
            let colors = (molten || gradient.is_some()).then(|| {
                let colors = (0..64_u8).map(|i| {
                    let at = f32::from(i) / 63.;
                    let color = gradient.as_ref().map_or_else(|| lava(at), |g| g.at(at));
                    let [r, g, b] = color.map(|v| v * bright);
                    [r, g, b, 1.]
                });
                colors.collect()
            });
            Self {
                id: node.id(),
                cell,
                origin: corner * cell,
                blocks: MOST_WET_BLOCKS,
                drops: MOST_DROPS,
                colors,
                molten,
                foam: gives_foam(effect, node.id()),
            }
        });
        rooms.collect()
    }
}
impl Liquid {
    pub(crate) fn new(effect: &Effect, node: &Node, numbers: &Numbers) -> Self {
        let number = |key| numbers.get(node.id(), key).unwrap_or_default();
        let forces = linked(effect, node.id(), "forces");
        let mut feeds = feeds(effect, node, numbers);
        feeds.retain(|f| !f.bodies.is_empty());
        Self {
            id: node.id(),
            feeds,
            forces: forces
                .filter_map(|n| Force::new(n, numbers, bodies(effect, n, "within", numbers)))
                .collect(),
            colliders: bodies(effect, node, "colliders", numbers),
            drains: bodies(effect, node, "drains", numbers),
            thickness: number("thickness"),
            splash: number("splash"),
            tension: number("tension"),
            cool: number("cool"),
            foam: if gives_foam(effect, node.id()) {
                number("foaming")
            } else {
                0.
            },
        }
    }
}
