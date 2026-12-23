// A liquid is made of drops that carry its speed, and a grid that keeps its volume.
struct Step {
    origin: vec3<f32>,
    cell: f32,
    time: f32,
    dt: f32,
    seed: u32,
    splash: f32,
    // How much all rounds of `thicken` together even out speeds.
    thick: f32,
    feeds: u32,
    forces: u32,
    colliders: u32,
    drains: u32,
    // Another one in every step.
    turn: u32,
    // 2 if it glows. Then the paint of a drop is how hot it is, from 0 to 1.
    is_painted: u32,
    // How much of its speed along a wall it loses in a step.
    stick: f32,
    // The pressure of tension where the surface bulges like a ball with a radius of two cells.
    pull: f32,
    // How much foam comes up, from 0 to 1.
    foam: f32,
    // How quickly the skin of what glows cools.
    cool: f32,
    gap_b: u32,
}
// Its place in cells from the corner of the space, its speed as three floats of 16 bits, and
// its paint as the fourth. One whose x is below 0 is gone.
struct Drop {
    x: f32,
    y: f32,
    z: f32,
    a: u32,
    b: u32,
}
// What glows has two numbers from 0 to 1 instead of its paint: how hot it is in 11 bits, and in
// five a number that it keeps, which says where its crust breaks. Rounding by chance lets it cool
// by less than one step of 11 bits.
fn melt_of(d: Drop) -> vec2<f32> {
    return vec2(f32((d.b >> 16u) & 2047u) / 2047., f32(d.b >> 27u) / 31.);
}
fn melt_in(m: vec2<f32>, chance: f32) -> u32 {
    let heat = u32(clamp(m.x, 0., 1.) * 2047. + chance * 0.999);
    return (min(heat, 2047u) << 16u) | (u32(clamp(m.y, 0., 1.) * 31. + 0.5) << 27u);
}
// 0 where the crust breaks and 1 in the middle of a plate: along lines on which the number that
// drops keep is the same, so cracks go along with the flow and are drawn out by it.
fn plate(kept: f32) -> f32 {
    return abs(fract(kept * PLATES) * 2. - 1.);
}
const PLATES = 3.;
// Drops in a cell that is full.
const FULL = 8.;

fn place_of(d: Drop) -> vec3<f32> {
    return vec3(d.x, d.y, d.z);
}
fn speed_of(d: Drop) -> vec3<f32> {
    return vec3(unpack2x16float(d.a), unpack2x16float(d.b).x);
}
fn axis_of(k: u32) -> vec3<i32> {
    return vec3(i32(k == 0u), i32(k == 1u), i32(k == 2u));
}
fn metres(p: vec3<f32>) -> vec3<f32> {
    return step_.origin + p * step_.cell;
}

// The flow through the lower faces of a cell. For each face two bits say how it is known: not
// at all, from the pressure, or from faces next to it, once or twice removed.
struct Faces {
    v: vec3<f32>,
    known: u32,
}
fn unpacked(w: vec2<u32>) -> Faces {
    return Faces(vec3(unpack2x16float(w.x), unpack2x16float(w.y).x), w.y >> 16u);
}
fn packed(f: Faces) -> vec2<u32> {
    let last = pack2x16float(vec2(f.v.z, 0.)) & 0xffffu;
    return vec2(pack2x16float(f.v.xy), last | (f.known << 16u));
}
fn how_known(known: u32, k: u32) -> u32 {
    return (known >> (k * 2u)) & 3u;
}

// A block has 64 parts of 2 x 2 x 2 cells with a bit each, in two words. The eight parts of
// each half along all axes are one byte, so one word tells about them and about their eighth.
fn part_of(k: vec3<u32>) -> u32 {
    let far = k >> vec3(2u);
    let near = (k >> vec3(1u)) & vec3(1u);
    return (far.x + far.y * 2u + far.z * 4u) * 8u + near.x + near.y * 2u + near.z * 4u;
}
