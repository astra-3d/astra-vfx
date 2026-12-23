use vfx_model::{Effect, Kind, Node, NodeId, Numbers};

use crate::plan::{bodies, colors, on, whole};
use crate::{Body, STEP};

/// How far back a strike is looked for that may still glow.
const BACK: u32 = 3600;

/// What stays the same for a *Lightning* node while the effect plays.
#[derive(Clone, Debug, PartialEq)]
pub struct Bolt {
    /// The node.
    pub id: NodeId,
    /// Its colours as linear light and the share of its width, from the end of a strike to
    /// its beginning.
    pub colors: Vec<[f32; 4]>,
    /// No strike glows for more steps than this.
    pub longest: u32,
    /// Expected strikes in a step when the inputs are constant.
    pub per_step: f32,
}
impl Bolt {
    pub(crate) fn all(effect: &Effect) -> Vec<Self> {
        let numbers = Numbers::at(effect, 0.);
        let bolts = on(effect, Kind::Lightning).map(|node| {
            let life = numbers.get(node.id(), "life").unwrap_or_default();
            let driven = effect.links_to(node.id(), "life").next().is_some();
            let steps = libm::ceilf(life / STEP) as u32 + 1;
            Self {
                id: node.id(),
                colors: colors(effect, node, "width_over_life"),
                per_step: numbers.get(node.id(), "rate").unwrap_or_default() * STEP,
                longest: if driven { BACK } else { steps.min(BACK) },
            }
        });
        bolts.collect()
    }
}

/// One stroke of lightning. All of its shape follows from this.
#[derive(Clone, Debug, PartialEq)]
pub struct Strike {
    /// Everything random about it.
    pub seed: u32,
    /// The step in which it begins.
    pub step: u32,
    /// How long it glows, in seconds.
    pub life: f32,
    /// How far it leaves the straight line, from 0 to 1.
    pub jagged: f32,
    /// How often it divides, from 0 to 1.
    pub branches: f32,
    /// How thick it is, in metres.
    pub width: f32,
    /// Where it begins and what it strikes, as they are in its first step.
    pub ends: [Body; 2],
    /// What else can stop it.
    pub colliders: Vec<Body>,
}
impl Strike {
    /// How long it has been there when so many steps are done. None before and after.
    #[must_use]
    pub fn age(&self, steps: u32) -> Option<f32> {
        // At least one picture shows it, however short its life is.
        let whole = steps.checked_sub(self.step + 1)?;
        let age = whole as f32 * STEP;
        (whole == 0 || age < self.life).then(|| age.min(self.life))
    }
    /// Deterministic count, including the first strike.
    pub fn count(share: f32, step: u32) -> u32 {
        whole(share, step).max(u32::from(step == 0 && share > 0.))
    }

    /// The same strike always has the same seed, independent of other emitters.
    pub fn seed_at(seed: u32, node: NodeId, step: u32, index: u32) -> u32 {
        mixed((seed ^ mixed(node.0 ^ mixed(step))).wrapping_add(index))
    }

    /// Those of a node that begin in a step.
    pub(crate) fn all(effect: &Effect, node: &Node, step: u32) -> Vec<Self> {
        let numbers = Numbers::at(effect, step as f32 * STEP);
        let number = |key| numbers.get(node.id(), key).unwrap_or_default();
        let share = number("rate") * STEP;
        // Nobody wants to wait for the first one.
        let count = Self::count(share, step);
        if count == 0 {
            return Vec::new();
        }
        let body = |key| bodies(effect, node, key, &numbers).into_iter().next();
        let (Some(start), Some(end)) = (body("start"), body("end")) else {
            return Vec::new();
        };
        let colliders = bodies(effect, node, "colliders", &numbers);
        let strikes = (0..count).map(|i| Self {
            seed: Self::seed_at(effect.seed, node.id(), step, i),
            step,
            life: number("life"),
            jagged: number("jagged"),
            branches: number("branches"),
            width: number("width"),
            ends: [start, end],
            colliders: colliders.clone(),
        });
        strikes.collect()
    }
}
/// A number that looks random, another one for each.
fn mixed(x: u32) -> u32 {
    let v = (x ^ (x >> 16)).wrapping_add(0x9e37_79b9);
    let v = (v ^ (v >> 15)).wrapping_mul(0x2c1b_3c6d);
    let v = (v ^ (v >> 12)).wrapping_mul(0x297a_2d39);
    v ^ (v >> 15)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Plan;
    use vfx_model::Value;

    fn storm(rate: f32, life: f32) -> (Effect, NodeId) {
        let mut e = Effect::new("Test");
        let [a, b, bolt] =
            [Kind::Shape, Kind::Shape, Kind::Lightning].map(|k| e.add(k, k.name()).unwrap());
        e.set(bolt, "rate", Value::Number(rate)).unwrap();
        e.set(bolt, "life", Value::Number(life)).unwrap();
        e.connect((a, "shape"), (bolt, "start")).unwrap();
        assert!(Plan::new(&e).strikes(0, 0).is_empty(), "it needs both ends");
        e.connect((b, "shape"), (bolt, "end")).unwrap();
        (e, bolt)
    }
    #[test]
    fn as_many_strike_as_the_rate_says_and_none_like_another() {
        for (rate, most) in [(0., 0), (0.5, 5), (4., 40), (300., 3000)] {
            let (e, _) = storm(rate, 0.2);
            let plan = Plan::new(&e);
            let all: Vec<_> = (0..600).flat_map(|s| plan.strikes(0, s)).collect();
            assert!(all.len().abs_diff(most) <= 1, "{rate}: {}", all.len());
            assert_eq!(
                plan.strikes(0, 0).len(),
                all.iter().filter(|s| s.step == 0).count()
            );
            assert!(rate == 0. || !plan.strikes(0, 0).is_empty());
            let mut seeds: Vec<_> = all.iter().map(|s| s.seed).collect();
            seeds.sort_unstable();
            seeds.dedup();
            assert_eq!(seeds.len(), all.len());
        }
    }
    #[test]
    fn a_strike_glows_for_its_life() {
        for life in [0.001, 0.2, 3.] {
            let (e, bolt) = storm(4., life);
            let plan = Plan::new(&e);
            let strike = &plan.strikes(0, 0)[0];
            assert_eq!(strike.age(0), None);
            assert_eq!(strike.age(1), Some(0.));
            let last = (1..1000)
                .filter(|s| strike.age(*s).is_some())
                .max()
                .unwrap();
            assert!(last <= plan.bolts[0].longest);
            assert!(
                (last as f32 * STEP - life).abs() < 1.5 * STEP,
                "{life}: {last}"
            );
            assert_eq!(plan.bolts[0].id, bolt);
        }
    }
    #[test]
    fn a_burst_ends_after_its_last_strike() {
        let (mut e, bolt) = storm(4., 2.);
        assert_eq!(Plan::new(&e).steps, None);
        let burst = e.add(Kind::Envelope, "Burst").unwrap();
        e.connect((burst, "number"), (bolt, "rate")).unwrap();
        // A tenth, a half and a half of a second, and two for the glow.
        assert!(Plan::new(&e).steps.unwrap().abs_diff(186) <= 1);
    }
}
