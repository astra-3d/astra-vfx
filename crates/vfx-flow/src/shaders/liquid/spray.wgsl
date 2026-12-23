// Tension for spray, which has no cells: drops near each other gather and go on together. Where
// enough of them meet in a block, they are liquid again.
//
// Places are two cells wide here and share a table by a hash, so no memory is needed for the
// space between. For each seven words:
//   how many | the sums of where they are along X, Y and Z, in parts of a cell
//   the sums of their speeds, in parts of a cell in a step
@group(0) @binding(0) var<uniform> step_: Step;
@group(0) @binding(2) var<storage, read> map: array<u32>;
@group(0) @binding(4) var<storage, read_write> drops: array<Drop>;
@group(0) @binding(8) var<storage, read> count: array<u32>;
@group(0) @binding(9) var<storage, read_write> herds: array<atomic<u32>>;

const HERDS = 1u << 16u;
const WIDE = 2.;
// 512 cells and 60,000 drops still fit into a sum.
const PARTS = 64.;
const SPEEDS = 4096.;

fn herd_of(c: vec3<i32>) -> u32 {
    let n = bitcast<u32>(c.x + 256 * (c.y + 256 * c.z));
    return (mix_bits(n) & (HERDS - 1u)) * 7u;
}
fn is_spray(d: Drop) -> bool {
    return d.x >= 0. && map[block_number(vec3<i32>(place_of(d)) >> vec3(3u))] == 0u;
}
@compute @workgroup_size(64)
fn herd(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= count[0] {
        return;
    }
    let d = drops[id.x];
    if !is_spray(d) {
        return;
    }
    let p = place_of(d);
    let at = herd_of(vec3<i32>(floor(p / WIDE)));
    let v = clamp(speed_of(d) * step_.dt / step_.cell, vec3(-30.), vec3(30.));
    let where_ = vec3<u32>(p * PARTS);
    let speed = vec3<i32>(round(v * SPEEDS));
    atomicAdd(&herds[at], 1u);
    for (var k = 0u; k < 3u; k++) {
        atomicAdd(&herds[at + 1u + k], where_[k]);
        atomicAdd(&herds[at + 4u + k], bitcast<u32>(speed[k]));
    }
}
@compute @workgroup_size(64)
fn flock(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= count[0] {
        return;
    }
    let d = drops[id.x];
    if !is_spray(d) {
        return;
    }
    let p = place_of(d);
    // The eight places nearest to it.
    let first = vec3<i32>(floor(p / WIDE - 0.5));
    var middle = vec3(0.);
    var v = vec3(0.);
    var all_ = 0.;
    for (var i = 0u; i < 8u; i++) {
        let c = first + vec3<i32>(vec3(i & 1u, (i >> 1u) & 1u, i >> 2u));
        let at = herd_of(c);
        let many = f32(atomicLoad(&herds[at]));
        if many == 0. {
            continue;
        }
        let there = vec3(
            f32(atomicLoad(&herds[at + 1u])),
            f32(atomicLoad(&herds[at + 2u])),
            f32(atomicLoad(&herds[at + 3u])),
        ) / (many * PARTS);
        // Two places with the same hash have their middle in neither.
        let low = vec3<f32>(c) * WIDE;
        if any(there < low - 0.02) || any(there > low + WIDE + 0.02) {
            continue;
        }
        let near = max(1. - distance(there, p) / (2. * WIDE), 0.);
        let w = many * near;
        middle += there * w;
        v += w * vec3(
            f32(bitcast<i32>(atomicLoad(&herds[at + 4u]))),
            f32(bitcast<i32>(atomicLoad(&herds[at + 5u]))),
            f32(bitcast<i32>(atomicLoad(&herds[at + 6u]))),
        ) / (many * SPEEDS);
        all_ += w;
    }
    if all_ < 1e-3 {
        return;
    }
    let to = middle / all_ - p;
    let far = length(to);
    // How large a ball of them is, with an eighth of a cell for each as in liquid.
    let room = 0.31 * pow(all_, 1. / 3.);
    // How far tension moves a drop in a step.
    let pull = step_.pull * step_.dt / step_.cell;
    var speed = speed_of(d) * step_.dt / step_.cell;
    speed += (v / all_ - speed) * min(sqrt(pull), 0.5);
    speed += to * (max(far - room, 0.) / max(far, 1e-3) * min(pull, 0.3));
    speed *= step_.cell / step_.dt;
    let paint = unpack2x16float(d.b).y;
    drops[id.x] = Drop(p.x, p.y, p.z, pack2x16float(speed.xy), pack2x16float(vec2(speed.z, paint)));
}
