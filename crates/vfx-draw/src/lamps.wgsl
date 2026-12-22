// Light from particles and lightning: some of them, spread evenly over all, stand for the rest.
struct Pick {
    color: vec3<f32>,
    // Where the lamps go, and how many there are.
    to: u32,
    count: u32,
    // Of what they are picked from.
    first: u32,
    mask: u32,
    all_: u32,
}
struct Lamp {
    place: vec3<f32>,
    color: vec3<f32>,
}
@group(0) @binding(0) var<uniform> pick: Pick;
// Eight numbers for each particle or piece of a line.
@group(0) @binding(1) var<storage, read> data: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> lamps: array<Lamp>;

fn number(i: u32) -> u32 {
    // Half a share further than its beginning.
    return min(u32((f32(i) + 0.5) / f32(pick.count) * f32(pick.all_)), pick.all_ - 1u);
}
@compute @workgroup_size(32)
fn from_points(@builtin(local_invocation_index) i: u32) {
    if i >= pick.count {
        return;
    }
    let at = ((pick.first + number(i)) & pick.mask) * 2u;
    let a = data[at];
    let life = data[at + 1u].w;
    let left = clamp(1. - a.w / max(life, 1e-6), 0., 1.);
    lamps[pick.to + i] = Lamp(a.xyz, pick.color * left / f32(pick.count));
}
@compute @workgroup_size(32)
fn from_lines(@builtin(local_invocation_index) i: u32) {
    if i >= pick.count {
        return;
    }
    let at = number(i) * 2u;
    let a = data[at];
    let b = data[at + 1u];
    let bright = unpack2x16float(bitcast<u32>(b.w)).y * f32(a.w > 0.);
    lamps[pick.to + i] = Lamp((a.xyz + b.xyz) * 0.5, pick.color * bright / f32(pick.count));
}
