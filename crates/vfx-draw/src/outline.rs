use std::f32::consts::{FRAC_PI_2, PI, TAU};

use glam::Vec3;
use vfx_plan::{Body, Form};

/// The lines that show a shape, each from a point to another, in metres.
#[must_use]
pub fn outline(shape: &Body) -> Vec<[Vec3; 2]> {
    let mut lines = body(shape.form, shape.half);
    for point in lines.as_flattened_mut() {
        *point = shape.place + shape.turn * *point;
    }
    lines
}

/// Part of a turn, as lines.
fn arc(from: f32, to: f32, point: impl Fn(f32, f32) -> Vec3) -> impl Iterator<Item = [Vec3; 2]> {
    let steps = ((to - from) / TAU * 64.).round().max(1.) as u16;
    let at = move |i: u16| {
        let (sin, cos) = (from + (to - from) * f32::from(i) / f32::from(steps)).sin_cos();
        point(cos, sin)
    };
    (0..steps).map(move |i| [at(i), at(i + 1)])
}

/// A form with these half sizes, around the origin.
fn body(form: Form, half: Vec3) -> Vec<[Vec3; 2]> {
    let mut out = Vec::new();
    let level = |y: f32| move |cos: f32, sin: f32| Vec3::new(cos * half.x, y, sin * half.z);
    let sides = [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z].map(|side| side * half);
    match form {
        Form::Box => {
            for i in 0..8_u8 {
                let corner = |i: u8| {
                    let sign = |bit| if i & bit == 0 { -1. } else { 1. };
                    half * Vec3::new(sign(1), sign(2), sign(4))
                };
                let ends = [1, 2, 4].into_iter().filter(|bit| i & bit == 0);
                out.extend(ends.map(|bit| [corner(i), corner(i | bit)]));
            }
        }
        Form::Cylinder | Form::Cone => {
            let up = Vec3::Y * half.y;
            out.extend(arc(0., TAU, level(-half.y)));
            if form == Form::Cylinder {
                out.extend(arc(0., TAU, level(half.y)));
                out.extend(sides.map(|side| [side - up, side + up]));
            } else {
                out.extend(sides.map(|side| [side - up, up]));
            }
        }
        Form::Capsule => {
            let cap = half.y.min((half.x + half.z) / 2.);
            let straight = half.y - cap;
            for y in [straight, -straight] {
                out.extend(arc(0., TAU, level(y)));
            }
            out.extend(sides.map(|side| [side - Vec3::Y * straight, side + Vec3::Y * straight]));
            for side in [Vec3::X * half.x, Vec3::Z * half.z] {
                let top = move |c: f32, s: f32| side * c + Vec3::Y * (straight + s * cap);
                out.extend(arc(0., PI, top));
                out.extend(arc(0., PI, move |c, s| -top(c, s)));
            }
        }
        Form::Ring => {
            // As thick as it is high, but never thicker than half of it is wide.
            let thick = half.y.min(half.x / 2.).min(half.z / 2.);
            for (out_by, y) in [(0., half.y), (0., -half.y), (thick, 0.), (-thick, 0.)] {
                let across = half - Vec3::splat(thick - out_by);
                let point = move |c: f32, s: f32| Vec3::new(c * across.x, y, s * across.z);
                out.extend(arc(0., TAU, point));
            }
            for i in 0..8_u8 {
                let (sin, cos) = (f32::from(i) * PI / 4.).sin_cos();
                let middle = Vec3::new(cos * (half.x - thick), 0., sin * (half.z - thick));
                let outwards = Vec3::new(cos, 0., sin) * thick;
                let point = move |c: f32, s: f32| middle + outwards * c + Vec3::Y * half.y * s;
                out.extend(arc(0., TAU, point));
            }
        }
        // A ball, from three sides.
        Form::Ball => {
            out.extend(arc(0., TAU, level(0.)));
            for side in [Vec3::X * half.x, Vec3::Z * half.z] {
                let up = Vec3::Y * half.y;
                let point = move |c: f32, s: f32| side * c + up * s;
                out.extend(arc(-FRAC_PI_2, TAU - FRAC_PI_2, point));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use vfx_plan::Quat;

    const FORMS: [Form; 6] = [
        Form::Ball,
        Form::Box,
        Form::Cylinder,
        Form::Cone,
        Form::Capsule,
        Form::Ring,
    ];

    /// The lowest and highest point.
    fn bounds(lines: &[[Vec3; 2]]) -> [Vec3; 2] {
        let points = || lines.as_flattened().iter().copied();
        [
            points().reduce(Vec3::min).unwrap(),
            points().reduce(Vec3::max).unwrap(),
        ]
    }

    #[test]
    fn every_form_is_as_large_as_its_numbers_say() {
        let half = Vec3::new(2., 0.5, 3.);
        for form in FORMS {
            let [low, high] = bounds(&body(form, half));
            assert!(low.abs_diff_eq(-half, 1e-3), "{form:?} {low}");
            assert!(high.abs_diff_eq(half, 1e-3), "{form:?} {high}");
        }
    }
    #[test]
    fn a_shape_is_turned_and_then_moved() {
        let shape = Body {
            form: Form::Box,
            half: Vec3::new(0.5, 4., 0.5),
            place: Vec3::X * 10.,
            turn: Quat::from_rotation_z(FRAC_PI_2),
        };
        let [low, high] = bounds(&outline(&shape));
        assert!(low.abs_diff_eq(Vec3::new(6., -0.5, -0.5), 1e-3), "{low}");
        assert!(high.abs_diff_eq(Vec3::new(14., 0.5, 0.5), 1e-3), "{high}");
    }
}
