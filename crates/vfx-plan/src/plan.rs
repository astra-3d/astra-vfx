use std::collections::VecDeque;

use glam::Vec3;
use vfx_model::{Curve, Effect, Gradient, Kind, Node, NodeId, Numbers};

use crate::{Body, Bolt, Force, Gas, GasRoom, Light, Liquid, LiquidRoom, Push, Strike};

/// Seconds from one step to the next.
pub const STEP: f32 = 1. / 60.;
/// The most places that the particles of one node remember, which take 96 MB.
const MOST_PLACES: u32 = 1 << 23;
/// The most particles that one node may have. Those that are the oldest go first.
pub const MOST_PARTICLES: u32 = 1 << 22;
/// How far to look for the most particles where an effect has no end.
const AHEAD: u32 = 20 * 60;
/// The longest that an effect plays before it starts over.
const LONGEST: f32 = 60.;
/// The longest that an effect waits for smoke after its burst, in seconds.
const SMOKE: f32 = 3.;
/// Colours that a gradient is sampled at.
const COLORS: u8 = 64;

/// Where particles start.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// In any of these. Never empty.
    pub bodies: Vec<Body>,
    /// Whether they start on the skin, not inside.
    pub skin: bool,
    /// How many start in this step.
    pub count: u32,
    /// Expected births per step, before deterministic rounding.
    pub per_step: f32,
    /// How fast, outwards, in m/s.
    pub speed: f32,
}

/// What a *Particles* node does in one step.
#[derive(Clone, Debug, PartialEq)]
pub struct Particles {
    /// The node.
    pub id: NodeId,
    /// Where new ones start.
    pub sources: Vec<Source>,
    /// What moves them.
    pub forces: Vec<Force>,
    /// What is in their way.
    pub colliders: Vec<Body>,
    /// How long the longest of them last, in seconds.
    pub life: f32,
    /// How large they are, in metres.
    pub size: f32,
    /// How different they are, from 0 to 1.
    pub variety: f32,
    /// How long their trails are, in seconds.
    pub trail: f32,
    /// The share of speed that is left when they hit something.
    pub bounce: f32,
    /// The share that bursts into smaller ones on its way.
    pub splits: f32,
    /// How strongly the wind takes them along, as a rate.
    pub carry: f32,
}

/// Everything that is done in one step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    /// In seconds since the effect began.
    pub time: f32,
    /// One for each node of [`Plan::particles`], in the same order.
    pub particles: Vec<Particles>,
    /// One for each of [`Plan::gas`], in the same order.
    pub gas: Vec<Gas>,
    /// One for each of [`Plan::liquids`], in the same order.
    pub liquids: Vec<Liquid>,
    /// All *Light* nodes that are on.
    pub lights: Vec<Light>,
}

/// What stays the same for a *Particles* node while the effect plays.
#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    /// The node.
    pub id: NodeId,
    /// The most that live at once, rounded up to a power of two.
    pub capacity: u32,
    /// Its colours as linear light and the share of its size, from death to birth.
    pub colors: Vec<[f32; 4]>,
    /// The *Gas* node whose flow takes them along.
    pub wind: Option<NodeId>,
    /// How many places each remembers for its trail, or 0 where that is a straight line.
    pub rows: u32,
    /// How many steps lie between two of them.
    pub apart: u32,
}

/// An effect that is ready to play.
#[derive(Clone, Debug)]
pub struct Plan {
    effect: Effect,
    /// How many steps it takes until everything is over. None if it goes on for ever.
    pub steps: Option<u32>,
    /// The *Particles* nodes that are on.
    pub particles: Vec<Room>,
    /// The *Lightning* nodes that are on.
    pub bolts: Vec<Bolt>,
    /// The *Gas* nodes that are on.
    pub gas: Vec<GasRoom>,
    /// The *Liquid* nodes that are on.
    pub liquids: Vec<LiquidRoom>,
}
impl Plan {
    /// Looks through the whole effect once.
    #[must_use]
    pub fn new(effect: &Effect) -> Self {
        let mut plan = Self {
            effect: effect.clone(),
            steps: length(effect).map(|s| libm::ceilf(s / STEP) as u32),
            particles: Vec::new(),
            bolts: Bolt::all(effect),
            gas: GasRoom::all(effect),
            liquids: LiquidRoom::all(effect),
        };
        let mut rooms: Vec<_> = on(effect, Kind::Particles)
            .map(|n| (n, Window::default()))
            .collect();
        if rooms.is_empty() {
            return plan;
        }
        // Without a link that drives a number, all numbers stay as they are.
        let gives = [Kind::Wave, Kind::Envelope, Kind::Curve];
        let changes = gives.iter().any(|k| on(effect, *k).next().is_some());
        let mut numbers = Numbers::at(effect, 0.);
        for step in 0..plan.steps.unwrap_or(AHEAD) {
            if changes {
                numbers = Numbers::at(effect, step as f32 * STEP);
            }
            for (node, window) in &mut rooms {
                let started = sources(effect, node, &numbers, step);
                let started = started.iter().map(|s| u64::from(s.count)).sum();
                let life = numbers.get(node.id(), "life").unwrap_or_default();
                window.add(step, started, life);
            }
        }
        plan.particles = rooms
            .into_iter()
            .map(|(node, window)| {
                let capacity = (window.most.min(u64::from(MOST_PARTICLES)) as u32)
                    .max(256)
                    .next_power_of_two();
                let trail = Numbers::at(effect, 0.).get(node.id(), "trail");
                let [rows, apart] = rows(capacity, trail.unwrap_or_default());
                Room {
                    id: node.id(),
                    capacity,
                    colors: colors(effect, node, "size_over_life"),
                    wind: linked(effect, node.id(), "wind").map(Node::id).next(),
                    rows,
                    apart,
                }
            })
            .collect();
        plan
    }
    /// Whether settings can be reused across steps. Birth counts still depend on time.
    pub fn constant_inputs(&self) -> bool {
        !self
            .effect
            .nodes()
            .iter()
            .any(|n| !n.off && matches!(n.kind(), Kind::Wave | Kind::Envelope | Kind::Curve))
    }
    /// Whether there is anything that changes as time goes on.
    #[must_use]
    pub fn moves(&self) -> bool {
        let solid = self.particles.is_empty() && self.bolts.is_empty();
        !(solid && self.gas.is_empty() && self.liquids.is_empty())
    }
    /// The strikes that begin in a step, for one of [`Self::bolts`].
    #[must_use]
    pub fn strikes(&self, bolt: usize, step: u32) -> Vec<Strike> {
        let node = self.bolts.get(bolt).and_then(|b| self.effect.node(b.id));
        node.map_or_else(Vec::new, |node| Strike::all(&self.effect, node, step))
    }
    /// The seed of everything random.
    #[must_use]
    pub fn seed(&self) -> u32 {
        self.effect.seed
    }
    /// What to do in a step. Steps can be asked for in any order.
    #[must_use]
    pub fn frame(&self, step: u32) -> Frame {
        let effect = &self.effect;
        let time = step as f32 * STEP;
        let numbers = Numbers::at(effect, time);
        let particles = on(effect, Kind::Particles).map(|node| {
            let number = |key| numbers.get(node.id(), key).unwrap_or_default();
            let forces = linked(effect, node.id(), "forces");
            Particles {
                id: node.id(),
                sources: sources(effect, node, &numbers, step),
                forces: forces
                    .filter_map(|n| Force::new(n, &numbers, bodies(effect, n, "within", &numbers)))
                    .collect(),
                colliders: bodies(effect, node, "colliders", &numbers),
                life: number("life"),
                size: number("size"),
                variety: number("variety"),
                trail: number("trail"),
                bounce: number("bounce"),
                splits: number("splits"),
                carry: number("carry"),
            }
        });
        Frame {
            time,
            particles: particles.collect(),
            gas: on(effect, Kind::Gas)
                .map(|n| Gas::new(effect, n, &numbers))
                .collect(),
            liquids: on(effect, Kind::Liquid)
                .map(|n| Liquid::new(effect, n, &numbers))
                .collect(),
            lights: Light::all(effect, &numbers),
        }
    }
    /// The shapes that are seen as rock in a step, as they stand then.
    #[must_use]
    pub fn rocks(&self, step: u32) -> Vec<Body> {
        let is_rock = |n: &&Node| n.choice("look") == Some("Rock");
        if !on(&self.effect, Kind::Shape).any(|n| is_rock(&n)) {
            return Vec::new();
        }
        let numbers = Numbers::at(&self.effect, step as f32 * STEP);
        on(&self.effect, Kind::Shape)
            .filter(is_rock)
            .filter_map(|n| Body::new(n, &numbers))
            .collect()
    }
    /// The lowest and highest corner of where most of it happens, for looking at it: all
    /// shapes at the beginning, and about as far around them as particles fly.
    #[must_use]
    pub fn bounds(&self) -> Option<[Vec3; 2]> {
        let flight = |p: &Particles| {
            let speeds = p.sources.iter().map(|s| s.speed.abs());
            let slow = p.forces.iter().map(|f| match f.push {
                Push::Slow(rate) if f.within.is_empty() => rate,
                _ => 0.,
            });
            // Air stops them, few fly in a straight line and to the end, and the more they
            // differ, the fewer are as fast as it says.
            let time = p.life.min(1. / slow.sum::<f32>().max(1e-6));
            speeds.fold(0., f32::max) * time * 0.25 * (1. - 0.5 * p.variety)
        };
        let far = self
            .frame(0)
            .particles
            .iter()
            .map(flight)
            .fold(0., f32::max);
        let boxes = self.bodies(0).into_iter().map(|(_, b)| {
            let [low, high] = b.bounds();
            [low - far, high + far]
        });
        // What is hot rises, and spreads on its way.
        let gas = self.frame(0).gas;
        let hot = gas.iter().filter(|g| g.rise > 0.).flat_map(|g| &g.feeds);
        let hot = hot.filter(|f| f.heat > 0.).flat_map(|f| &f.bodies);
        let plumes = hot.map(|b| {
            let [low, high] = b.bounds();
            let size = (high - low).max_element();
            [
                low - size.min(5.),
                high + Vec3::new(1., 5., 1.) * size.min(5.),
            ]
        });
        let all = boxes.chain(plumes);
        all.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])
    }
    /// All shapes that are on, at a step.
    #[must_use]
    pub fn bodies(&self, step: u32) -> Vec<(NodeId, Body)> {
        let numbers = Numbers::at(&self.effect, step as f32 * STEP);
        let shapes = on(&self.effect, Kind::Shape);
        shapes
            .filter_map(|n| Some((n.id(), Body::new(n, &numbers)?)))
            .collect()
    }
}

/// How many places each particle remembers for a trail so long, and the steps between two.
fn rows(capacity: u32, trail: f32) -> [u32; 2] {
    let steps = trail / STEP;
    // A tenth of a second bends too little to be seen, and there is an end to the memory.
    let most = (MOST_PLACES / capacity).min(24);
    if steps < 6. || most < 5 {
        return [0, 1];
    }
    // One more than there are pieces, as the oldest is on its way out.
    let pieces = (steps / 2.).clamp(3., (most - 2) as f32);
    let apart = libm::ceilf(steps / pieces).max(1.);
    [libm::ceilf(steps / apart) as u32 + 2, apart as u32]
}

/// Seconds that a liquid is shown after its burst.
const REST: f32 = 6.;

/// How many live at once, where all that start together die together.
#[derive(Default)]
struct Window {
    /// When they are dead, and how many there are.
    living: VecDeque<(u32, u64)>,
    now: u64,
    most: u64,
}
impl Window {
    fn add(&mut self, step: u32, count: u64, life: f32) {
        while let Some((_, dead)) = self.living.pop_front_if(|(end, _)| *end <= step) {
            self.now -= dead;
        }
        self.living.push_back((end_of(step, life), count));
        self.now += count;
        self.most = self.most.max(self.now);
    }
}
/// The step at which all are dead that start at a step.
fn end_of(step: u32, life: f32) -> u32 {
    step + libm::ceilf(life / STEP) as u32 + 1
}
impl Particles {
    /// The step at which all are dead that start at this one.
    #[must_use]
    pub fn end(&self, step: u32) -> u32 {
        end_of(step, self.life)
    }
    /// How many start, where there is room for so many.
    #[must_use]
    pub fn fresh(&self, capacity: u32) -> u32 {
        let all = self.sources.iter().map(|s| u64::from(s.count));
        all.sum::<u64>().min(u64::from(capacity)) as u32
    }
}

pub fn on(effect: &Effect, kind: Kind) -> impl Iterator<Item = &Node> {
    (effect.nodes().iter()).filter(move |n| n.kind() == kind && !n.off)
}
/// The nodes that are on and lead to an input.
pub fn linked<'e>(effect: &'e Effect, id: NodeId, key: &str) -> impl Iterator<Item = &'e Node> {
    let nodes = effect.links_to(id, key).map(|l| l.from.0);
    let nodes: Vec<_> = nodes.collect();
    nodes
        .into_iter()
        .filter_map(|id| effect.node(id))
        .filter(|n| !n.off)
}
pub fn bodies(effect: &Effect, node: &Node, key: &str, numbers: &Numbers) -> Vec<Body> {
    linked(effect, node.id(), key)
        .filter_map(|n| Body::new(n, numbers))
        .collect()
}
fn sources(effect: &Effect, node: &Node, numbers: &Numbers, step: u32) -> Vec<Source> {
    let rate = numbers.get(node.id(), "rate").unwrap_or_default();
    let sources = linked(effect, node.id(), "sources").filter_map(|n| {
        let bodies = bodies(effect, n, "shapes", numbers);
        let number = |key| numbers.get(n.id(), key).unwrap_or_default();
        (!bodies.is_empty()).then(|| Source {
            bodies,
            skin: n.choice("from") == Some("Skin"),
            count: whole(rate * number("amount") * STEP, step),
            per_step: rate * number("amount") * STEP,
            speed: number("speed"),
        })
    });
    sources.collect()
}
/// A whole number that is right on average over the steps, without remembering anything:
/// adding a multiple of the golden ratio spreads the ones that are rounded up evenly.
pub fn whole(count: f32, step: u32) -> u32 {
    rounded(count, step.wrapping_mul(SPACING))
}

const SPACING: u32 = 0x9e37_79b9;

fn rounded(count: f32, bits: u32) -> u32 {
    let share = bits as f32 / 4_294_967_296.;
    libm::floorf(count + share.min(0.999_999)).clamp(0., MOST_PARTICLES as f32) as u32
}

// Sum floor((slope * i + offset) / width) for 0 <= i < n. Remove complete
// multiples, then count the remaining rows by columns. Width decreases at
// every exchange. The original width and n are at most 2^32.
fn staircase(mut n: u64, mut offset: u64) -> u64 {
    let mut slope = u64::from(SPACING);
    let mut width = 1_u64 << 32;
    let mut count = 0;
    loop {
        count += n * (n - 1) / 2 * (slope / width) + n * (offset / width);
        slope %= width;
        offset %= width;
        let end = slope * n + offset;
        if end < width {
            return count;
        }
        n = end / width;
        offset = end % width;
        std::mem::swap(&mut slope, &mut width);
    }
}

impl Particles {
    /// The birth number after a run of identical inputs, with the same rounding,
    /// per-step capacity and wrapping as stepping from zero.
    #[must_use]
    pub fn births_before(&self, steps: u32, capacity: u32) -> u32 {
        if steps == 0 {
            return 0;
        }
        // All sources use the same share in a given step. Each adds its base
        // count and at most one extra. Only the earliest cuts fit the cap.
        let base = self
            .sources
            .iter()
            .map(|s| u64::from(rounded(s.per_step, 0)))
            .sum::<u64>()
            .min(u64::from(capacity)) as u32;
        let mut total = base.wrapping_mul(steps);
        if base == capacity {
            return total;
        }
        let n = u64::from(steps);
        let baseline = staircase(n, 0);
        for (i, source) in self.sources.iter().enumerate() {
            let rate = source.per_step;
            let low = rounded(rate, 0);
            if rounded(rate, u32::MAX) == low {
                continue;
            }
            let (mut a, mut b) = (0, u32::MAX);
            while b - a > 1 {
                let mid = a + (b - a) / 2;
                if rounded(rate, mid) == low {
                    a = mid;
                } else {
                    b = mid;
                }
            }
            let earlier = self
                .sources
                .iter()
                .enumerate()
                .filter(|&(j, other)| {
                    let bits = if j < i { b } else { a };
                    rounded(other.per_step, bits) > rounded(other.per_step, 0)
                })
                .count() as u32;
            if earlier < capacity - base {
                // Adding width - b produces a carry exactly when the share
                // reaches b. Find the cut with the same f32 rounding as whole.
                let hits = staircase(n, (1_u64 << 32) - u64::from(b)) - baseline;
                total = total.wrapping_add(hits as u32);
            }
        }
        total
    }
}

pub fn colors(effect: &Effect, node: &Node, size: &str) -> Vec<[f32; 4]> {
    let gradient: Option<Gradient> =
        linked(effect, node.id(), "color").find_map(|n| n.gradient("colors"));
    let (light, size) = (node.curve("light_over_life"), node.curve(size));
    let colors = (0..COLORS).map(|i| {
        // Colours go from death to birth, as hot is 1. Curves go as time does.
        let left = f32::from(i) / f32::from(COLORS - 1);
        let of = |c: &Option<Curve>| c.as_ref().map_or(1., |c| c.at(1. - left));
        let [r, g, b] = gradient.as_ref().map_or([1.; 3], |g| g.at(left));
        let light = of(&light);
        [r * light, g * light, b * light, of(&size)]
    });
    colors.collect()
}
/// How long an effect lasts that begins with a burst, in seconds. Without one it never ends.
fn length(effect: &Effect) -> Option<f32> {
    let numbers = Numbers::at(effect, 0.);
    let sum = |n: &Node, keys: &[&str]| -> f32 {
        let numbers = keys.iter().filter_map(|key| numbers.get(n.id(), key));
        numbers.sum()
    };
    let drawn = on(effect, Kind::Curve).filter(|n| n.choice("repeat") == Some("Once"));
    let burst = on(effect, Kind::Envelope)
        .map(|n| sum(n, &["start", "rise", "hold", "fall"]))
        .chain(drawn.map(|n| sum(n, &["start", "duration"])))
        .reduce(f32::max)?;
    let life = on(effect, Kind::Particles)
        .chain(on(effect, Kind::Lightning))
        .map(|n| sum(n, &["life"]));
    // Smoke has no end, but after a while little of it is left.
    let smoke = on(effect, Kind::Gas).map(|n| {
        let fade = sum(n, &["fade"]).max(0.01);
        (1. / fade).clamp(1., SMOKE)
    });
    // Neither has liquid, but by then it has come to rest.
    let liquid = on(effect, Kind::Liquid).map(|_| REST);
    let life = life.chain(smoke).chain(liquid);
    Some((burst + life.fold(0., f32::max)).clamp(0.5, LONGEST))
}

#[cfg(test)]
mod tests {
    use super::*;
    use vfx_model::Value;
    use vfx_model::examples::EXAMPLES;

    fn fountain(rate: f32, life: f32) -> Effect {
        let mut e = Effect::new("Fountain");
        let shape = e.add(Kind::Shape, "Shape").unwrap();
        let source = e.add(Kind::Source, "Source").unwrap();
        let sparks = e.add(Kind::Particles, "Sparks").unwrap();
        e.set(sparks, "rate", Value::Number(rate)).unwrap();
        e.set(sparks, "life", Value::Number(life)).unwrap();
        e.connect((shape, "shape"), (source, "shapes")).unwrap();
        e.connect((source, "source"), (sparks, "sources")).unwrap();
        e
    }

    #[test]
    fn as_many_start_as_the_rate_says() {
        for rate in [7., 100., 12_345.] {
            let plan = Plan::new(&fountain(rate, 1.));
            let count = |step| plan.frame(step).particles[0].sources[0].count;
            let started: u32 = (0..6000).map(count).sum();
            let off = (started as f32 - rate * 100.).abs();
            assert!(off <= rate * 0.01 + 2., "{rate}: {started}");
        }
    }
    #[test]
    fn there_is_room_for_all_that_live() {
        let plan = Plan::new(&fountain(10_000., 2.));
        assert_eq!(plan.particles[0].capacity, 32_768);
        assert_eq!(plan.steps, None);
        let plan = Plan::new(&fountain(1e7, 600.));
        assert_eq!(plan.particles[0].capacity, MOST_PARTICLES);
    }
    #[test]
    fn a_burst_ends_when_the_last_spark_is_gone() {
        let fireball = EXAMPLES.iter().find(|e| e.name == "Fireball").unwrap();
        let plan = Plan::new(&(fireball.effect)());
        // 0.1 + 0.15 + 0.5 seconds, and the 2.2 of sparks, as smoke that fades by 0.8 has 1.25.
        assert_eq!(plan.steps, Some(177));
        let sparks = &plan.frame(6).particles[0];
        assert!(sparks.sources[0].skin && sparks.sources[0].count > 50);
        assert_eq!(sparks.forces.len(), 3);
        assert_eq!(plan.frame(100).particles[0].sources[0].count, 0);
    }
    #[test]
    fn bounds_leave_room_for_what_flies() {
        let mut e = fountain(100., 2.);
        let at = |e: &Effect| Plan::new(e).bounds().unwrap();
        assert_eq!(at(&e), [Vec3::splat(-0.5), Vec3::splat(0.5)]);
        let source = e.nodes()[1].id();
        e.set(source, "speed", Value::Number(5.)).unwrap();
        let sparks = e.nodes()[2].id();
        e.set(sparks, "variety", Value::Number(0.)).unwrap();
        assert_eq!(at(&e), [Vec3::splat(-3.), Vec3::splat(3.)]);
        assert_eq!(Plan::new(&Effect::new("Empty")).bounds(), None);
    }
    #[test]
    fn what_is_off_is_not_there() {
        let mut e = fountain(1000., 1.);
        let ids: Vec<_> = e.nodes().iter().map(Node::id).collect();
        e.node_mut(ids[0]).unwrap().off = true;
        assert!(Plan::new(&e).frame(0).particles[0].sources.is_empty());
        e.node_mut(ids[2]).unwrap().off = true;
        assert!(Plan::new(&e).particles.is_empty());
    }
}

#[cfg(test)]
mod birth_tests {
    use super::*;

    #[test]
    fn skipping_fixed_inputs_counts_the_same_births_as_stepping() {
        let mut p = Particles {
            id: NodeId(1),
            forces: vec![],
            colliders: vec![],
            life: 1.,
            size: 1.,
            variety: 0.,
            trail: 0.,
            bounce: 0.,
            splits: 0.,
            carry: 0.,
            sources: [0.001, 0.75, 0.75, 7.1, 20.283335, 32.]
                .map(|per_step| Source {
                    bodies: vec![],
                    skin: false,
                    count: 0,
                    per_step,
                    speed: 0.,
                })
                .into(),
        };
        for cap in [0, 59, 60, 61, 64, 100] {
            let mut count = 0;
            for step in 0..100_000 {
                if step < 128 || step % 997 == 0 {
                    assert_eq!(p.births_before(step, cap), count);
                }
                for s in &mut p.sources {
                    s.count = whole(s.per_step, step);
                }
                count += p.fresh(cap);
            }
            let start = u32::MAX - 100;
            let mut count = p.births_before(start, cap);
            for step in start..u32::MAX {
                for s in &mut p.sources {
                    s.count = whole(s.per_step, step);
                }
                count = count.wrapping_add(p.fresh(cap));
            }
            assert_eq!(p.births_before(u32::MAX, cap), count);
        }
    }
}
