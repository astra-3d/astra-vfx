//! Lists of the plan as the shader reads them.

use bytemuck::{Pod, Zeroable};
use vfx_plan::{Body, Form, Particles, Push};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Step {
    pub time: f32,
    pub dt: f32,
    pub seed: u32,
    pub mask: u32,
    pub first: u32,
    pub count: u32,
    pub fresh: u32,
    pub colliders: u32,
    pub forces: u32,
    pub sources: u32,
    pub life: f32,
    pub bounce: f32,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct PackedBody {
    place: [f32; 3],
    form: u32,
    half: [f32; 3],
    gap: u32,
    turn: [f32; 4],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct PackedSource {
    end: u32,
    body: u32,
    bodies: u32,
    skin: u32,
    speed: f32,
}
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
pub struct Packed {
    pub bodies: Vec<PackedBody>,
    pub sources: Vec<PackedSource>,
    pub forces: Vec<PackedForce>,
}

/// `fresh` start now, which can be fewer than the sources ask for.
pub fn pack(particles: &Particles, fresh: u32, count: u32) -> Packed {
    debug_assert!(fresh <= count);
    let mut bodies: Vec<_> = particles.colliders.iter().map(body).collect();
    let mut add = |list: &[Body]| {
        let first = bodies.len() as u32;
        bodies.extend(list.iter().map(body));
        (first, list.len() as u32)
    };
    let mut end = 0_u32;
    let sources = particles.sources.iter().map(|s| {
        end = end.saturating_add(s.count);
        let (body, bodies) = add(&s.bodies);
        PackedSource {
            end,
            body,
            bodies,
            skin: s.skin.into(),
            speed: s.speed,
        }
    });
    let sources = sources.collect();
    let forces = particles.forces.iter().map(|f| {
        let (body, bodies) = add(&f.within);
        let mut out = PackedForce {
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
    });
    let forces = forces.collect();
    Packed {
        bodies,
        sources,
        forces,
    }
}

pub fn body(b: &Body) -> PackedBody {
    PackedBody {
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
