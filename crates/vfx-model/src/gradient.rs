//! Colours from 0 to 1.

use serde::{Deserialize, Serialize};

/// The most colours that a gradient can have.
pub const MAX_STOPS: usize = 64;

/// How two neighbouring colours become each other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Blend {
    /// Even to the eye, without a grey middle (Oklab).
    #[default]
    Even,
    /// As light mixes. Brighter in the middle.
    Light,
    /// Not at all: every colour stays until the next begins.
    Steps,
}

/// One colour at one place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    /// Its place, from 0 to 1.
    pub at: f32,
    /// Red, green and blue in sRGB.
    pub color: [u8; 3],
}

/// Colours from 0 to 1, in order. Has at least one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Raw", into = "Raw")]
pub struct Gradient {
    blend: Blend,
    stops: Vec<Stop>,
}

/// A gradient as it is written in files.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    #[serde(default)]
    blend: Blend,
    stops: Vec<(f32, String)>,
}
impl From<Gradient> for Raw {
    fn from(g: Gradient) -> Self {
        let hex = |[r, g, b]: [u8; 3]| format!("#{r:02x}{g:02x}{b:02x}");
        Self {
            blend: g.blend,
            stops: g.stops.iter().map(|s| (s.at, hex(s.color))).collect(),
        }
    }
}
impl TryFrom<Raw> for Gradient {
    type Error = String;
    fn try_from(raw: Raw) -> Result<Self, String> {
        Self::new(raw.blend, &raw.stops)
    }
}

impl Gradient {
    /// A gradient from places and colours such as `#ff8000`, which may come in any order.
    ///
    /// # Errors
    ///
    /// A sentence, if there is no colour or too many, a place is not between 0 and 1, or a
    /// colour is not one.
    pub fn new(blend: Blend, stops: &[(f32, impl AsRef<str>)]) -> Result<Self, String> {
        if stops.is_empty() || stops.len() > MAX_STOPS {
            let count = stops.len();
            return Err(format!(
                "a gradient has 1 to {MAX_STOPS} colours, not {count}"
            ));
        }
        let mut sound = Vec::with_capacity(stops.len());
        for (at, color) in stops {
            if !(0. ..=1.).contains(at) {
                return Err(format!(
                    "a colour of a gradient is at {at}, not from 0 to 1"
                ));
            }
            let color = color.as_ref();
            let color = parse(color).ok_or_else(|| format!("{color:?} is not like #ff8000"))?;
            sound.push(Stop { at: *at, color });
        }
        sound.sort_by(|a, b| a.at.total_cmp(&b.at));
        Ok(Self {
            blend,
            stops: sound,
        })
    }
    /// How its colours become each other.
    pub fn blend(&self) -> Blend {
        self.blend
    }
    /// Its colours, in order.
    pub fn stops(&self) -> &[Stop] {
        &self.stops
    }
    /// The colour at a place, as linear red, green and blue from 0 to 1. Outside of the first
    /// and last colour it stays the same.
    pub fn at(&self, at: f32) -> [f32; 3] {
        let after = self.stops.partition_point(|s| s.at <= at);
        let left = linear(self.stops[after.saturating_sub(1)].color);
        let Some(right) = self.stops.get(after).filter(|_| after > 0) else {
            return left;
        };
        let start = self.stops[after - 1].at;
        let share = (at - start) / (right.at - start);
        let mix = |a: [f32; 3], b: [f32; 3]| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * share);
        match self.blend {
            Blend::Steps => left,
            Blend::Light => mix(left, linear(right.color)),
            Blend::Even => from_oklab(mix(oklab(left), oklab(linear(right.color)))),
        }
    }
}

fn parse(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

fn linear(color: [u8; 3]) -> [f32; 3] {
    color.map(|c| {
        let c = f32::from(c) / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            libm::powf((c + 0.055) / 1.055, 2.4)
        }
    })
}

fn rows(m: [[f32; 3]; 3], [x, y, z]: [f32; 3]) -> [f32; 3] {
    m.map(|[a, b, c]| a * x + b * y + c * z)
}

/// Björn Ottosson's Oklab, in which equal steps look equal. The numbers are from
/// <https://bottosson.github.io/posts/oklab/>, which gives them into the public domain.
fn oklab(rgb: [f32; 3]) -> [f32; 3] {
    let cones = rows(
        [
            [0.412_221_46, 0.536_332_55, 0.051_445_995],
            [0.211_903_5, 0.680_699_5, 0.107_396_96],
            [0.088_302_46, 0.281_718_85, 0.629_978_7],
        ],
        rgb,
    );
    rows(
        [
            [0.210_454_26, 0.793_617_8, -0.004_072_047],
            [1.977_998_5, -2.428_592_2, 0.450_593_7],
            [0.025_904_037, 0.782_771_77, -0.808_675_77],
        ],
        cones.map(libm::cbrtf),
    )
}
fn from_oklab(lab: [f32; 3]) -> [f32; 3] {
    let cones = rows(
        [
            [1., 0.396_337_78, 0.215_803_76],
            [1., -0.105_561_346, -0.063_854_17],
            [1., -0.089_484_18, -1.291_485_5],
        ],
        lab,
    );
    let rgb = rows(
        [
            [4.076_741_7, -3.307_711_6, 0.230_969_94],
            [-1.268_438, 2.609_757_4, -0.341_319_38],
            [-0.004_196_086_3, -0.703_418_6, 1.707_614_7],
        ],
        cones.map(|c| c * c * c),
    );
    rgb.map(|c| c.clamp(0., 1.))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 2e-3)
    }

    #[test]
    fn colours_are_met_at_their_places() {
        let stops = [(0.2, "#ff4aa0"), (0.5, "#40e858"), (0.9, "#48f8ff")];
        for blend in [Blend::Even, Blend::Light, Blend::Steps] {
            let g = Gradient::new(blend, &stops).unwrap();
            for s in g.stops() {
                assert!(close(g.at(s.at), linear(s.color)), "{blend:?} {s:?}");
            }
            assert!(close(g.at(0.), linear([0xff, 0x4a, 0xa0])), "{blend:?}");
            assert!(close(g.at(1.), linear([0x48, 0xf8, 0xff])), "{blend:?}");
        }
    }

    #[test]
    fn blends_differ_in_the_middle() {
        let at = |blend| Gradient::new(blend, &[(0., "#000000"), (1., "#ffffff")]).unwrap();
        assert_eq!(at(Blend::Steps).at(0.5), [0.; 3]);
        assert!(close(at(Blend::Light).at(0.5), [0.5; 3]));
        // Half as light to the eye is an eighth of the light.
        assert!(close(at(Blend::Even).at(0.5), [0.125; 3]));
    }

    #[test]
    fn nonsense_is_refused() {
        let none: [(f32, &str); 0] = [];
        assert!(Gradient::new(Blend::Even, &none).is_err());
        for bad in [
            (0., "red"),
            (0., "#12345"),
            (0., "#+12345"),
            (0., "#é1234"),
            (1.5, "#123456"),
            (f32::NAN, "#123456"),
        ] {
            assert!(Gradient::new(Blend::Even, &[bad]).is_err(), "{bad:?}");
        }
        assert!(Gradient::new(Blend::Even, &[(0., "#123456"); MAX_STOPS + 1]).is_err());
    }

    #[test]
    fn two_colours_at_one_place_make_an_edge() {
        let stops = [(0., "#000000"), (0.5, "#000000"), (0.5, "#ffffff")];
        let g = Gradient::new(Blend::Even, &stops).unwrap();
        assert!(close(g.at(0.499), [0.; 3]) && close(g.at(0.5), [1.; 3]));
    }
}
