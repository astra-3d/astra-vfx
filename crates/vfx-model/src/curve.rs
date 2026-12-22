//! A number from 0 to 1 that changes from 0 to 1.

use serde::{Deserialize, Serialize};

/// The most points that a curve can have.
pub const MAX_KNOTS: usize = 64;
/// The steepest that a curve can be drawn.
const STEEPEST: f32 = 1e4;

/// A point that a curve goes through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knot {
    /// Its place, from 0 to 1.
    pub at: f32,
    /// The value there, from 0 to 1.
    pub value: f32,
    /// How steep the curve arrives and leaves. The same for both makes it smooth.
    pub slopes: [f32; 2],
}

/// Shapes to begin with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Preset {
    High,
    Low,
    Up,
    Down,
    Peak,
    Valley,
    Rise,
    Fall,
    Bell,
    Bowl,
}
impl Preset {
    /// All of them, with straight ones first.
    pub const ALL: [Self; 10] = [
        Self::High,
        Self::Low,
        Self::Up,
        Self::Down,
        Self::Peak,
        Self::Valley,
        Self::Rise,
        Self::Fall,
        Self::Bell,
        Self::Bowl,
    ];
    /// Its name for people.
    pub const fn name(self) -> &'static str {
        match self {
            Self::High => "Always high",
            Self::Low => "Always low",
            Self::Up => "Straight up",
            Self::Down => "Straight down",
            Self::Peak => "Up and down",
            Self::Valley => "Down and up",
            Self::Rise => "Softly up",
            Self::Fall => "Softly down",
            Self::Bell => "Softly up and down",
            Self::Bowl => "Softly down and up",
        }
    }
    /// The curve.
    pub fn curve(self) -> Curve {
        let straight = |values: &[f32]| {
            let last = (values.len() - 1) as f32;
            let slope = |i: usize| (values[i + 1] - values[i]) * last;
            let knots = values.iter().enumerate().map(|(i, value)| {
                let after = slope(i.min(values.len() - 2));
                let before = slope(i.max(1) - 1);
                (i as f32 / last, *value, before, after)
            });
            knots.collect::<Vec<_>>()
        };
        let soft = |values: &[f32]| {
            let last = (values.len() - 1) as f32;
            let knots = values.iter().enumerate();
            let knots = knots.map(|(i, value)| (i as f32 / last, *value, 0., 0.));
            knots.collect::<Vec<_>>()
        };
        let knots = match self {
            Self::High => straight(&[1., 1.]),
            Self::Low => straight(&[0., 0.]),
            Self::Up => straight(&[0., 1.]),
            Self::Down => straight(&[1., 0.]),
            Self::Peak => straight(&[0., 1., 0.]),
            Self::Valley => straight(&[1., 0., 1.]),
            Self::Rise => soft(&[0., 1.]),
            Self::Fall => soft(&[1., 0.]),
            Self::Bell => soft(&[0., 1., 0.]),
            Self::Bowl => soft(&[1., 0., 1.]),
        };
        Curve::new(&knots).expect("presets are sound")
    }
}

/// A curve through points, in order. Has at least one, and never two at one place.
///
/// Between two points it is the cubic that has their values and slopes, cut off at 0 and 1.
/// So there is one value everywhere, however it is drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Raw", into = "Raw")]
pub struct Curve {
    knots: Vec<Knot>,
}

/// A curve as it is written in files: place, value, and both slopes.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    knots: Vec<(f32, f32, f32, f32)>,
}
impl From<Curve> for Raw {
    fn from(c: Curve) -> Self {
        let knots = c.knots.iter();
        Self {
            knots: knots
                .map(|k| (k.at, k.value, k.slopes[0], k.slopes[1]))
                .collect(),
        }
    }
}
impl TryFrom<Raw> for Curve {
    type Error = String;
    fn try_from(raw: Raw) -> Result<Self, String> {
        Self::new(&raw.knots)
    }
}

impl Curve {
    /// A curve through places and values, with the slopes before and after each.
    ///
    /// # Errors
    ///
    /// A sentence, if there is no point or too many, two are at one place, or a number is out
    /// of its range.
    pub fn new(knots: &[(f32, f32, f32, f32)]) -> Result<Self, String> {
        if knots.is_empty() || knots.len() > MAX_KNOTS {
            let count = knots.len();
            return Err(format!("a curve has 1 to {MAX_KNOTS} points, not {count}"));
        }
        let mut sound = Vec::with_capacity(knots.len());
        for &(at, value, before, after) in knots {
            if !((0. ..=1.).contains(&at) && (0. ..=1.).contains(&value)) {
                return Err(format!("a point of a curve is at {at}, {value}"));
            }
            if ![before, after].iter().all(|s| s.abs() <= STEEPEST) {
                return Err(format!("a curve is too steep at {at}"));
            }
            let slopes = [before, after];
            sound.push(Knot { at, value, slopes });
        }
        sound.sort_by(|a, b| a.at.total_cmp(&b.at));
        if sound.windows(2).any(|w| w[0].at >= w[1].at) {
            return Err("two points of a curve are at one place".into());
        }
        Ok(Self { knots: sound })
    }
    /// Its points, in order.
    pub fn knots(&self) -> &[Knot] {
        &self.knots
    }
    /// The value at a place. Outside of the first and last point it stays the same.
    pub fn at(&self, at: f32) -> f32 {
        let after = self.knots.partition_point(|k| k.at <= at);
        let left = self.knots[after.saturating_sub(1)];
        let Some(right) = self.knots.get(after).filter(|_| after > 0) else {
            return left.value;
        };
        let wide = right.at - left.at;
        let t = (at - left.at) / wide;
        let (a, b) = (left.slopes[1] * wide, right.slopes[0] * wide);
        let u = 1. - t;
        let ends = left.value * u * u * (1. + 2. * t) + right.value * t * t * (3. - 2. * t);
        (ends + a * t * u * u - b * t * t * u).clamp(0., 1.)
    }
    /// The same from right to left.
    #[must_use]
    pub fn turned(&self) -> Self {
        let knots = self.knots.iter().rev().map(|k| Knot {
            at: 1. - k.at,
            value: k.value,
            slopes: [-k.slopes[1], -k.slopes[0]],
        });
        Self {
            knots: knots.collect(),
        }
    }
    /// The same upside down.
    #[must_use]
    pub fn upside_down(&self) -> Self {
        let knots = self.knots.iter().map(|k| Knot {
            at: k.at,
            value: 1. - k.value,
            slopes: k.slopes.map(|s| -s),
        });
        Self {
            knots: knots.collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_go_where_their_names_say() {
        let at = |p: Preset| [0., 0.25, 0.5, 1.].map(|t| p.curve().at(t));
        assert_eq!(at(Preset::High), [1.; 4]);
        assert_eq!(at(Preset::Low), [0.; 4]);
        assert_eq!(at(Preset::Up), [0., 0.25, 0.5, 1.]);
        assert_eq!(at(Preset::Peak), [0., 0.5, 1., 0.]);
        assert_eq!(at(Preset::Rise), [0., 0.15625, 0.5, 1.]);
        assert_eq!(at(Preset::Bell), [0., 0.5, 1., 0.]);
        for (one, other) in [
            (Preset::Up, Preset::Down),
            (Preset::Peak, Preset::Valley),
            (Preset::Rise, Preset::Fall),
            (Preset::Bell, Preset::Bowl),
        ] {
            assert_eq!(one.curve().upside_down(), other.curve(), "{one:?}");
        }
        assert_eq!(Preset::Rise.curve().turned(), Preset::Fall.curve());
        assert_eq!(Preset::Up.curve().turned(), Preset::Down.curve());
    }
    #[test]
    fn it_never_leaves_its_range() {
        let wild = Curve::new(&[
            (0., 0.9, 0., 40.),
            (0.5, 0.1, -40., -40.),
            (1., 0.5, 9., 0.),
        ]);
        let wild = wild.unwrap();
        for i in 0..=1000_u16 {
            let v = wild.at(f32::from(i) / 1000.);
            assert!((0. ..=1.).contains(&v));
        }
        assert_eq!(wild.at(0.5), 0.1);
    }
    #[test]
    fn nonsense_is_refused() {
        assert!(Curve::new(&[]).is_err());
        assert!(Curve::new(&[(0.5, 0.5, 0., 0.); 2]).is_err());
        assert!(Curve::new(&[(0., 0., 0., 0.); MAX_KNOTS + 1]).is_err());
        for bad in [
            (1.1, 0., 0., 0.),
            (0., -0.1, 0., 0.),
            (f32::NAN, 0., 0., 0.),
            (0., 0., f32::NAN, 0.),
            (0., 0., 0., 1e9),
        ] {
            assert!(Curve::new(&[bad]).is_err(), "{bad:?}");
        }
    }
}
