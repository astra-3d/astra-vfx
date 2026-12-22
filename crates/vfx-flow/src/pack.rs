//! Lists of the plan as the shaders read them.

use bytemuck::{Pod, Zeroable};
use vfx_plan::{Body, Gas, GasRoom, PackedBody, PackedForce, STEP};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Head {
    origin: [f32; 3],
    cell: f32,
    time: f32,
    dt: f32,
    seed: u32,
    rise: f32,
    swirl: f32,
    burn: f32,
    spread: f32,
    fade: f32,
    cool: f32,
    feeds: u32,
    forces: u32,
    colliders: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct PackedFeed {
    body: u32,
    bodies: u32,
    skin: u32,
    amount: f32,
    heat: f32,
    fuel: f32,
    speed: f32,
}
pub struct Packed {
    pub head: Head,
    pub bodies: Vec<PackedBody>,
    pub feeds: Vec<PackedFeed>,
    pub forces: Vec<PackedForce>,
}

pub fn pack(gas: &Gas, room: &GasRoom, time: f32, seed: u32) -> Packed {
    let mut bodies: Vec<_> = gas.colliders.iter().map(PackedBody::new).collect();
    let mut add = |list: &[Body]| {
        let first = bodies.len() as u32;
        bodies.extend(list.iter().map(PackedBody::new));
        (first, list.len() as u32)
    };
    let feeds = gas.feeds.iter().map(|f| {
        let (body, bodies) = add(&f.bodies);
        PackedFeed {
            body,
            bodies,
            skin: f.skin.into(),
            amount: f.amount,
            heat: f.heat,
            fuel: f.fuel,
            speed: f.speed,
        }
    });
    let feeds: Vec<_> = feeds.collect();
    let forces = gas.forces.iter().map(|f| {
        let (body, bodies) = add(&f.within);
        PackedForce::new(f, body, bodies)
    });
    let forces: Vec<_> = forces.collect();
    let head = Head {
        origin: room.origin.into(),
        cell: room.cell,
        time,
        dt: STEP,
        seed: seed ^ gas.id.0.wrapping_mul(0x9e37_79b9),
        rise: gas.rise,
        swirl: gas.swirl,
        burn: gas.burn,
        spread: gas.spread,
        fade: gas.fade,
        cool: gas.cool,
        feeds: feeds.len() as u32,
        forces: forces.len() as u32,
        colliders: gas.colliders.len() as u32,
    };
    Packed {
        head,
        bodies,
        feeds,
        forces,
    }
}
