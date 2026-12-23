// Matter from particles and lines of other solvers. First they say which blocks there must be,
// then they leave marks in the cells around them, and then the cells soak them up. Many can
// touch one cell at once, so a mark is a whole number of which the largest counts.
struct Drops {
    first: u32,
    mask: u32,
    count: u32,
    // How thick a particle is. Lines have a thickness of their own, and it is 0.
    size: f32,
    amount: f32,
    heat: f32,
    fuel: f32,
}
@group(0) @binding(0) var<uniform> step_: Step;
@group(0) @binding(1) var<uniform> drops: Drops;
// Eight numbers for each particle or piece of a line.
@group(0) @binding(2) var<storage, read> data: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> marks: array<atomic<u32>>;
@group(0) @binding(4) var<storage, read> map: array<u32>;
@group(0) @binding(5) var<storage, read_write> wet: array<atomic<u32>>;
@group(0) @binding(6) var<storage, read_write> matter: array<vec2<u32>>;

struct Piece {
    // In cells.
    a: vec3<f32>,
    b: vec3<f32>,
    // Half its thickness, but wide enough that no cell is missed. 0 if it is not there.
    half: f32,
}
fn piece(n: u32) -> Piece {
    if n >= drops.count {
        return Piece(vec3(0.), vec3(0.), 0.);
    }
    let at = ((drops.first + n) & drops.mask) * 2u;
    let one = data[at];
    let two = data[at + 1u];
    let a = (one.xyz - step_.origin) / step_.cell;
    if drops.size > 0. {
        let lives = one.w >= 0. && one.w < two.w;
        return Piece(a, a, select(0., clamp(drops.size * 0.5 / step_.cell, 0.9, 2.), lives));
    }
    let b = (two.xyz - step_.origin) / step_.cell;
    return Piece(a, b, select(0., clamp(one.w * 0.5 / step_.cell, 0.9, 2.), one.w > 0.));
}
// How many places along a piece are looked at, so far apart in cells.
fn stops(p: Piece, apart: f32) -> u32 {
    return u32(min(ceil(distance(p.a, p.b) / apart), 255.)) + 1u;
}
fn stop(p: Piece, i: u32, all_: u32) -> vec3<f32> {
    return mix(p.a, p.b, f32(i) / f32(max(all_ - 1u, 1u)));
}

@compute @workgroup_size(64)
fn announce(@builtin(global_invocation_id) id: vec3<u32>) {
    let p = piece(id.x);
    if p.half == 0. {
        return;
    }
    let all_ = stops(p, 4.);
    for (var i = 0u; i < all_; i++) {
        let at = stop(p, i, all_);
        // Free cells around it, for the air that it pushes away.
        let low = vec3<i32>(floor(at - p.half - 3.));
        let high = vec3<i32>(floor(at + p.half + 3.));
        for (var k = 0u; k < 8u; k++) {
            let c = select(low, high, vec3(k & 1u, (k >> 1u) & 1u, k >> 2u) == vec3(1u));
            if !is_outside(c) {
                atomicStore(&marks[block_number(c >> vec3(3u))], 1u);
            }
        }
    }
}
@compute @workgroup_size(64)
fn fall(@builtin(global_invocation_id) id: vec3<u32>) {
    let p = piece(id.x);
    if p.half == 0. {
        return;
    }
    let all_ = stops(p, 1.);
    for (var i = 0u; i < all_; i++) {
        let at = stop(p, i, all_);
        let low = vec3<i32>(floor(at - p.half));
        let high = vec3<i32>(floor(at + p.half));
        for (var z = low.z; z <= high.z; z++) {
            for (var y = low.y; y <= high.y; y++) {
                for (var x = low.x; x <= high.x; x++) {
                    let c = vec3(x, y, z);
                    if is_outside(c) {
                        continue;
                    }
                    let block = map[block_number(c >> vec3(3u))];
                    let far = distance(vec3<f32>(c) + 0.5, at);
                    let full = clamp(p.half + 0.5 - far, 0., 1.);
                    if block != 0u && full > 0. {
                        atomicMax(&wet[(block - 1u) * 512u + in_block(c)], u32(full * 255.));
                    }
                }
            }
        }
    }
}
@compute @workgroup_size(256)
fn soak(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    let mark = atomicExchange(&wet[at], 0u);
    if mark == 0u {
        return;
    }
    let part = f32(mark) / 255. * (1. - exp(-drops.amount * step_.dt * 12.));
    let m = vec4(unpack2x16float(matter[at].x), unpack2x16float(matter[at].y));
    // As from a shape.
    let full = max(m.xyz, vec3(max(1. - drops.fuel, 0.), drops.heat, drops.fuel));
    let now = mix(m.xyz, full, part);
    matter[at] = vec2(pack2x16float(now.xy), pack2x16float(vec2(now.z, m.w)));
}
