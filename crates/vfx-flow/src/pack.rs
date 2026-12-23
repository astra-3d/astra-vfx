//! Lists of the plan as the shaders read them.

use bytemuck::{Pod, Zeroable};
use vfx_plan::{
    Body, Feed, Force, Gas, GasRoom, Liquid, LiquidRoom, PackedBody, PackedForce, STEP,
};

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
    air: f32,
    soot: f32,
    flicker: f32,
    gap: u32,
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

/// As `Step` for liquids.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct WetHead {
    origin: [f32; 3],
    cell: f32,
    time: f32,
    dt: f32,
    seed: u32,
    splash: f32,
    thick: f32,
    feeds: u32,
    forces: u32,
    colliders: u32,
    drains: u32,
    turn: u32,
    is_painted: u32,
    stick: f32,
    pull: f32,
    foam: f32,
    cool: f32,
    gap: u32,
}
/// The numbers of a step, and its lists.
pub struct WetPacked {
    pub head: WetHead,
    pub bodies: Vec<PackedBody>,
    pub feeds: Vec<PackedFeed>,
    pub forces: Vec<PackedForce>,
}
/// Tension by density at 1, in m³/s². Water has far less, but effects are seen as if they were
/// small.
const TENSION: f32 = 0.025;
/// Speeds are evened out by no more than `most`.
pub fn wet(liquid: &Liquid, room: &LiquidRoom, step: u32, seed: u32, most: f32) -> WetPacked {
    let solid = liquid.colliders.iter().chain(&liquid.drains);
    let mut bodies: Vec<_> = solid.map(PackedBody::new).collect();
    let feeds = feeds(&liquid.feeds, &mut bodies);
    let forces = forces(&liquid.forces, &mut bodies);
    // In m²/s.
    let thick = liquid.thickness * liquid.thickness * 4.;
    // Tension by density, in m³/s². More than what is stable for cells so small would tremble.
    let stable = 0.26 * room.cell.powi(3) / (STEP * STEP);
    let tension = (liquid.tension * TENSION).min(stable);
    let head = WetHead {
        origin: room.origin.into(),
        cell: room.cell,
        time: step as f32 * STEP,
        dt: STEP,
        seed: seed ^ liquid.id.0.wrapping_mul(0x9e37_79b9),
        splash: liquid.splash * (1. - liquid.thickness),
        // A round spreads by a sixth of a cell squared. More than this would swing.
        thick: (6. * thick * STEP / (room.cell * room.cell)).min(most),
        feeds: feeds.len() as u32,
        forces: forces.len() as u32,
        colliders: liquid.colliders.len() as u32,
        drains: liquid.drains.len() as u32,
        turn: step,
        is_painted: match room.colors {
            Some(_) if room.molten => 2,
            Some(_) => 1,
            None => 0,
        },
        stick: 1. - (-liquid.thickness * liquid.thickness * 60. * STEP).exp(),
        pull: tension * STEP / (room.cell * room.cell),
        // What is thick traps no air.
        foam: liquid.foam * (1. - liquid.thickness) * (1. - liquid.thickness),
        cool: liquid.cool,
        gap: 0,
    };
    WetPacked {
        head,
        bodies,
        feeds,
        forces,
    }
}

/// Adds shapes to the end of a list. Gives where they begin and how many there are.
fn add(bodies: &mut Vec<PackedBody>, list: &[Body]) -> (u32, u32) {
    let first = bodies.len() as u32;
    bodies.extend(list.iter().map(PackedBody::new));
    (first, list.len() as u32)
}
fn feeds(feeds: &[Feed], all: &mut Vec<PackedBody>) -> Vec<PackedFeed> {
    let feeds = feeds.iter().map(|f| {
        let (body, bodies) = add(all, &f.bodies);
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
    feeds.collect()
}
fn forces(forces: &[Force], all: &mut Vec<PackedBody>) -> Vec<PackedForce> {
    let forces = forces.iter().map(|f| {
        let (body, bodies) = add(all, &f.within);
        PackedForce::new(f, body, bodies)
    });
    forces.collect()
}

pub fn pack(gas: &Gas, room: &GasRoom, time: f32, seed: u32) -> Packed {
    let mut bodies: Vec<_> = gas.colliders.iter().map(PackedBody::new).collect();
    let feeds = feeds(&gas.feeds, &mut bodies);
    let forces = forces(&gas.forces, &mut bodies);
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
        air: gas.air,
        soot: gas.soot,
        flicker: gas.flicker,
        gap: 0,
    };
    Packed {
        head,
        bodies,
        feeds,
        forces,
    }
}
