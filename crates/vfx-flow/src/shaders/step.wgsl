// The numbers of a step of a gas.
struct Step {
    // The lowest corner of the space.
    origin: vec3<f32>,
    // The size of a cell.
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
}
