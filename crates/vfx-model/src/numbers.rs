//! What every number is at a moment.

use crate::{Effect, Holds, Kind, Node, NodeId};
use std::collections::BTreeMap;

/// All numbers of an effect at one moment, with everything that links drive.
///
/// They depend on nothing but the effect and the time, so moments can be asked for in any
/// order, and every system gives the same bits.
#[derive(Clone, Debug, PartialEq)]
pub struct Numbers {
    settings: BTreeMap<(NodeId, &'static str), f32>,
    given: BTreeMap<NodeId, f32>,
}

impl Numbers {
    /// The numbers at a time in seconds.
    ///
    /// Each node is worked out once, however many links lead to it, so a small file cannot
    /// ask for endless work.
    pub fn at(effect: &Effect, time: f32) -> Self {
        let mut drives = BTreeMap::new();
        for l in effect.links() {
            drives.insert(l.to, l.from.0);
        }
        let (mut numbers, mut given) = (BTreeMap::new(), BTreeMap::new());
        for node in effect.order() {
            for p in node.kind().properties() {
                let Holds::Number { range, .. } = p.holds else {
                    continue;
                };
                let own = node.number(p.key).unwrap_or_default();
                let driver = drives.get(&(node.id(), p.key));
                // A link can ask for more than a setting allows.
                let driven = driver.and_then(|id| given.get(id)).copied();
                let value: f32 = driven.unwrap_or(own);
                numbers.insert((node.id(), p.key), value.clamp(range.0, range.1));
            }
            // One that is turned off drives nothing, and the number typed there counts.
            if !node.off
                && let Some(value) = give(node, &numbers, time)
            {
                given.insert(node.id(), value);
            }
        }
        Self {
            settings: numbers,
            given,
        }
    }
    /// The number that a node gives. None if it is off or gives none.
    pub fn given(&self, node: NodeId) -> Option<f32> {
        self.given.get(&node).copied()
    }
    /// A number. None if there is no such setting, or it is not a number.
    pub fn get(&self, node: NodeId, key: &str) -> Option<f32> {
        let own = self
            .settings
            .range((node, "")..)
            .take_while(|((id, _), _)| *id == node);
        own.into_iter()
            .find(|((_, k), _)| *k == key)
            .map(|(_, v)| *v)
    }
}

/// What a node gives, if that is a number.
fn give(node: &Node, numbers: &BTreeMap<(NodeId, &'static str), f32>, time: f32) -> Option<f32> {
    let of = |key: &'static str| numbers[&(node.id(), key)];
    match node.kind() {
        Kind::Wave => {
            let turns = (time - of("shift")) / of("period");
            let turn = turns - libm::floorf(turns);
            let share = match node.choice("form")? {
                "Triangle" => 1. - (2. * turn - 1.).abs(),
                "Saw" => turn,
                "Square" => f32::from(turn >= 0.5),
                _ => 0.5 - 0.5 * libm::cosf(turn * std::f32::consts::TAU),
            };
            Some(of("low") + (of("high") - of("low")) * share)
        }
        Kind::Curve => {
            let gone = (time - of("start")).max(0.) / of("duration");
            let share = match node.choice("repeat")? {
                "Again" => gone - libm::floorf(gone),
                "Back and forth" => {
                    let half = gone / 2.;
                    1. - (2. * (half - libm::floorf(half)) - 1.).abs()
                }
                _ => gone.min(1.),
            };
            Some(of("low") + (of("high") - of("low")) * node.curve("curve")?.at(share))
        }
        Kind::Envelope => {
            let since = time - of("start");
            let (rise, hold, fall) = (of("rise"), of("hold"), of("fall"));
            let share = if since < 0. {
                0.
            } else if since < rise {
                since / rise
            } else if since <= rise + hold {
                1.
            } else if since < rise + hold + fall {
                1. - (since - rise - hold) / fall
            } else {
                0.
            };
            Some(of("rest") + (of("peak") - of("rest")) * share)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Value;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    #[test]
    fn a_curve_goes_once_again_or_back_and_forth() {
        for (repeat, at) in [
            ("Once", [0., 0., 0.5, 1., 1.]),
            ("Again", [0., 0., 0.5, 0.25, 0.5]),
            ("Back and forth", [0., 0., 0.5, 0.75, 0.5]),
        ] {
            let mut e = Effect::new("Test");
            let curve = e.add(Kind::Curve, "").unwrap();
            let source = e.add(Kind::Source, "").unwrap();
            e.set(curve, "repeat", Value::Choice(repeat.into()))
                .unwrap();
            e.set(curve, "curve", Value::Curve(crate::Preset::Up.curve()))
                .unwrap();
            e.set(curve, "start", Value::Number(1.)).unwrap();
            e.set(curve, "duration", Value::Number(2.)).unwrap();
            e.connect((curve, "number"), (source, "amount")).unwrap();
            let there = [0., 1., 2., 3.5, 4.];
            let there = there.map(|t| Numbers::at(&e, t).get(source, "amount").unwrap());
            assert!(
                there.iter().zip(at).all(|(a, b)| close(*a, b)),
                "{repeat} {there:?}"
            );
        }
    }

    #[test]
    fn an_envelope_makes_a_burst() {
        let mut e = Effect::new("Burst");
        let burst = e.add(Kind::Envelope, "Burst").unwrap();
        let source = e.add(Kind::Source, "Fire").unwrap();
        for (key, v) in [
            ("peak", 4.),
            ("start", 1.),
            ("rise", 0.5),
            ("hold", 1.),
            ("fall", 2.),
        ] {
            e.set(burst, key, Value::Number(v)).unwrap();
        }
        e.connect((burst, "number"), (source, "amount")).unwrap();
        let at = |t| Numbers::at(&e, t).get(source, "amount").unwrap();
        for (time, amount) in [
            (0., 0.),
            (1., 0.),
            (1.25, 2.),
            (1.5, 4.),
            (2.5, 4.),
            (3.5, 2.),
            (4.5, 0.),
            (99., 0.),
        ] {
            assert!(
                close(at(time), amount),
                "{time}: {} instead of {amount}",
                at(time)
            );
        }
    }

    #[test]
    fn an_envelope_without_length_is_sound() {
        let mut e = Effect::new("");
        let burst = e.add(Kind::Envelope, "").unwrap();
        let source = e.add(Kind::Source, "").unwrap();
        for key in ["rise", "hold", "fall"] {
            e.set(burst, key, Value::Number(0.)).unwrap();
        }
        e.connect((burst, "number"), (source, "amount")).unwrap();
        let at = |t| Numbers::at(&e, t).get(source, "amount");
        assert_eq!((at(0.), at(0.1)), (Some(1.), Some(0.)));
    }

    #[test]
    fn waves_go_from_low_to_high_and_repeat() {
        for (form, quarter, half) in [
            ("Sine", 0.5, 1.),
            ("Triangle", 0.5, 1.),
            ("Saw", 0.25, 0.5),
            ("Square", 0., 1.),
        ] {
            let mut e = Effect::new("");
            let wave = e.add(Kind::Wave, "").unwrap();
            let gas = e.add(Kind::Gas, "").unwrap();
            e.set(wave, "form", Value::Choice(form.into())).unwrap();
            e.connect((wave, "number"), (gas, "swirl")).unwrap();
            let at = |t| Numbers::at(&e, t).get(gas, "swirl").unwrap();
            for (t, v) in [
                (0., 0.),
                (0.25, quarter),
                (0.5, half),
                (-0.75, quarter),
                (7.5, half),
            ] {
                assert!(close(at(t), v), "{form} at {t}: {}", at(t));
            }
        }
    }

    #[test]
    fn driven_numbers_stay_in_range_and_chains_work() {
        let mut e = Effect::new("");
        let source = e.add(Kind::Source, "").unwrap();
        let fast = e.add(Kind::Wave, "").unwrap();
        let slow = e.add(Kind::Wave, "").unwrap();
        for (id, form) in [(fast, "Square"), (slow, "Square")] {
            e.set(id, "form", Value::Choice(form.into())).unwrap();
            e.set(id, "high", Value::Number(1e6)).unwrap();
        }
        e.connect((slow, "number"), (fast, "high")).unwrap();
        e.connect((fast, "number"), (source, "amount")).unwrap();
        assert_eq!(Numbers::at(&e, 0.75).get(source, "amount"), Some(100.));
        // Without the slow one, the fast one still has its own number.
        e.node_mut(fast).unwrap().off = true;
        assert_eq!(Numbers::at(&e, 0.75).get(source, "amount"), Some(1.));
    }

    /// Every wave drives four numbers of the next: 4²⁰⁰ ways, but 200 nodes.
    #[test]
    fn many_ways_cost_no_more_than_the_nodes() {
        let mut e = Effect::new("");
        let mut last = e.add(Kind::Wave, "").unwrap();
        for _ in 0..200 {
            let next = e.add(Kind::Wave, "").unwrap();
            for key in ["low", "high", "period", "shift"] {
                e.connect((last, "number"), (next, key)).unwrap();
            }
            last = next;
        }
        assert!(Numbers::at(&e, 0.3).get(last, "high").unwrap().is_finite());
    }

    /// The bits, which have to be the same on every system.
    #[test]
    fn the_same_bits_everywhere() {
        let mut e = Effect::new("");
        let wave = e.add(Kind::Wave, "").unwrap();
        let gas = e.add(Kind::Gas, "").unwrap();
        e.connect((wave, "number"), (gas, "swirl")).unwrap();
        let sum = (0..1000_u32).fold(0_u32, |sum, i| {
            let v = Numbers::at(&e, i as f32 * 0.0173)
                .get(gas, "swirl")
                .unwrap();
            sum.rotate_left(5) ^ v.to_bits()
        });
        assert_eq!(sum, FINGERPRINT, "{sum:#010x}");
    }
    const FINGERPRINT: u32 = 0xe29d_a29e;
}
