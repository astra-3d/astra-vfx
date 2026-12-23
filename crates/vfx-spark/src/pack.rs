//! Lists of the plan as the shader reads them.

use bytemuck::{Pod, Zeroable};
use vfx_plan::{Body, PackedBody, PackedForce, Particles};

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
    pub variety: f32,
    pub splits: f32,
    pub carry: f32,
    pub size: f32,
    /// The lowest corner of the space of the gas, and the size of its cells.
    pub origin: [f32; 3],
    pub cell: f32,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct PackedSource {
    pub end: u32,
    pub body: u32,
    bodies: u32,
    skin: u32,
    speed: f32,
}
pub struct Packed {
    pub bodies: Vec<PackedBody>,
    pub sources: Vec<PackedSource>,
    pub forces: Vec<PackedForce>,
}

/// `fresh` start now, which can be fewer than the sources ask for.
pub fn pack(particles: &Particles, fresh: u32, count: u32) -> Packed {
    debug_assert!(fresh <= count);
    let mut packed = Packed {
        bodies: Vec::new(),
        sources: Vec::new(),
        forces: Vec::new(),
    };
    append(particles, &mut packed);
    packed
}

pub fn append(particles: &Particles, packed: &mut Packed) {
    let bodies = &mut packed.bodies;
    bodies.extend(particles.colliders.iter().map(PackedBody::new));
    let mut add = |list: &[Body]| {
        let first = bodies.len() as u32;
        bodies.extend(list.iter().map(PackedBody::new));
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
    packed.sources.extend(sources);
    let forces = particles.forces.iter().map(|f| {
        let (body, bodies) = add(&f.within);
        PackedForce::new(f, body, bodies)
    });
    packed.forces.extend(forces);
}
