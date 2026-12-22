//! Shapes and forces as shaders read them, and the shaders that do. Both solvers use them.

use bytemuck::{Pod, Zeroable};

use crate::{Body, Force, Form, Push};

/// WGSL for shapes: `Body`, how far away one is, and random places in it.
pub const BODIES: &str = include_str!("shaders/bodies.wgsl");
/// WGSL for forces, to go after [`BODIES`]. It reads a list `bodies` of whoever uses it.
pub const FORCES: &str = include_str!("shaders/forces.wgsl");

/// A shape, as `Body` in [`BODIES`].
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct PackedBody {
    place: [f32; 3],
    form: u32,
    half: [f32; 3],
    gap: u32,
    turn: [f32; 4],
}
impl PackedBody {
    /// Of a shape.
    #[must_use]
    pub fn new(b: &Body) -> Self {
        Self {
            place: b.place.into(),
            form: match b.form {
                Form::Ball => 0,
                Form::Box => 1,
                Form::Cylinder => 2,
                Form::Cone => 3,
                Form::Capsule => 4,
                Form::Ring => 5,
            },
            half: b.half.into(),
            gap: 0,
            turn: b.turn.into(),
        }
    }
}

/// A force, as `Force` in [`FORCES`].
#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
pub struct PackedForce {
    a: [f32; 3],
    strength: f32,
    b: [f32; 3],
    reach: f32,
    kind: u32,
    body: u32,
    bodies: u32,
    seed: u32,
}
impl PackedForce {
    /// Of a force that works in so many shapes from the one with the number `body`.
    #[must_use]
    pub fn new(f: &Force, body: u32, bodies: u32) -> Self {
        let mut out = Self {
            body,
            bodies,
            ..Default::default()
        };
        match f.push {
            Push::Even(a) => out.a = a.into(),
            Push::Towards {
                place,
                strength,
                reach,
            } => {
                (out.kind, out.a) = (1, place.into());
                (out.strength, out.reach) = (strength, reach);
            }
            Push::Around {
                place,
                axis,
                strength,
                reach,
            } => {
                (out.kind, out.a, out.b) = (2, place.into(), axis.into());
                (out.strength, out.reach) = (strength, reach);
            }
            Push::Swirls {
                strength,
                size,
                change,
                seed,
            } => {
                (out.kind, out.a[0], out.seed) = (3, change, seed);
                (out.strength, out.reach) = (strength, size);
            }
            Push::Slow(rate) => (out.kind, out.strength) = (4, rate),
        }
        out
    }
}
