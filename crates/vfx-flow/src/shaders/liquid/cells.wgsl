// What the drops in a cell are together. Each drop is added to its own cell only, and the
// faces then look at the cells around them.
//
// All are whole numbers, so the order of adding does not matter. For each cell seven words:
//   how many | the sum of where they are in the cell along X, from 0 to 255
//   the same along Y | along Z
//   the sum of their speeds along X, Y and Z
//   the sum of their paint, red | green
//   blue
@group(0) @binding(0) var<uniform> step_: Step;
@group(0) @binding(2) var<storage, read> map: array<u32>;
@group(0) @binding(3) var<storage, read> places: array<u32>;
@group(0) @binding(4) var<storage, read_write> cells: array<atomic<u32>>;
@group(0) @binding(5) var<storage, read_write> drops: array<Drop>;
@group(0) @binding(6) var<storage, read> count: array<u32>;
@group(0) @binding(7) var<storage, read_write> count_new: array<atomic<u32>>;
@group(0) @binding(8) var<uniform> paints: array<vec4<f32>, 64>;
@group(0) @binding(13) var<storage, read> bodies: array<Body>;
@group(0) @binding(14) var<storage, read> feeds: array<Feed>;
// For each part of a block whether drops are near.
@group(0) @binding(9) var<storage, read_write> near_: array<atomic<u32>>;
override DROPS: u32;

@compute @workgroup_size(256)
fn wipe(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = (group.x * 256u + i) * 7u;
    for (var k = 0u; k < 7u; k++) {
        atomicStore(&cells[at + k], 0u);
    }
}
// Tells all parts near a cell with drops: one cell away, and two on the lower side, where the
// surface may have a corner.
fn tell(cell: vec3<i32>) {
    let low = max(cell - 2, vec3(0)) >> vec3(1u);
    let high = min(cell + 1, vec3(SPAN - 1)) >> vec3(1u);
    for (var z = low.z; z <= high.z; z++) {
        for (var y = low.y; y <= high.y; y++) {
            for (var x = low.x; x <= high.x; x++) {
                let c = vec3(x, y, z);
                let block = map[block_number(c >> vec3(2u))];
                if block == 0u {
                    continue;
                }
                let part = part_of(vec3<u32>(c & vec3(3)) * 2u);
                let at = (block - 1u) * 2u + (part >> 5u);
                let bit = 1u << (part & 31u);
                // Most know it already, and looking is cheaper than writing.
                if (atomicLoad(&near_[at]) & bit) == 0u {
                    atomicOr(&near_[at], bit);
                }
            }
        }
    }
}
// Says whether it is the first one in its cell.
fn add(at: u32, d: Drop) -> bool {
    let within = vec3<u32>(fract(place_of(d)) * 255. + 0.5);
    let v = vec3<i32>(round(clamp(speed_of(d), vec3(-400.), vec3(400.)) * 4096.));
    let there = atomicAdd(&cells[at], 1u | (within.x << 16u));
    atomicAdd(&cells[at + 1u], within.y | (within.z << 16u));
    atomicAdd(&cells[at + 2u], bitcast<u32>(v.x));
    atomicAdd(&cells[at + 3u], bitcast<u32>(v.y));
    atomicAdd(&cells[at + 4u], bitcast<u32>(v.z));
    if step_.is_painted != 0u {
        let paint = paints[u32(clamp(unpack2x16float(d.b).y, 0., 1.) * 63. + 0.5)].rgb;
        var c = vec3<u32>(sqrt(clamp(paint, vec3(0.), vec3(1.))) * 255. + 0.5);
        if step_.is_painted == 2u {
            // A turn as two numbers, as only those have a mean.
            let melt = melt_of(d);
            let turn = melt.y * 6.2831853;
            c = vec3<u32>(vec3(melt.x, cos(turn) * 0.5 + 0.5, sin(turn) * 0.5 + 0.5) * 255. + 0.5);
        }
        atomicAdd(&cells[at + 5u], c.r | (c.g << 16u));
        atomicAdd(&cells[at + 6u], c.b);
    }
    return (there & 0xffffu) == 0u;
}
@compute @workgroup_size(64)
fn collect(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= count[0] {
        return;
    }
    var d = drops[id.x];
    if step_.is_painted == 2u && d.x >= 0. {
        // As long as it is in its source it stays as hot as it came.
        for (var k = 0u; k < step_.feeds; k++) {
            let f = feeds[k];
            for (var j = 0u; j < f.bodies && f.amount > 0.; j++) {
                let b = bodies[f.body + j];
                if away(b, seen(b, metres(place_of(d)))) < 0. {
                    d.b = (d.b & 0xffffu) | melt_in(vec2(1., born(place_of(d))), 0.);
                    drops[id.x].b = d.b;
                }
            }
        }
    }
    let c = vec3<i32>(place_of(d));
    let block = map[block_number(c >> vec3(3u))];
    if block != 0u {
        if add(((block - 1u) * 512u + in_block(c)) * 7u, d) {
            tell(c);
        }
    }
}

// Fills cells up that lie in a source.
@compute @workgroup_size(256)
fn feed(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    let c = block_at(places[at >> 9u]) * 8 + cell_of(at);
    let middle = metres(vec3<f32>(c) + 0.5);
    let there = atomicLoad(&cells[at * 7u]) & 0xffffu;
    for (var k = 0u; k < step_.feeds && there < u32(FULL); k++) {
        let f = feeds[k];
        for (var j = 0u; j < f.bodies && f.amount > 0.; j++) {
            let b = bodies[f.body + j];
            let far = away(b, seen(b, middle)) / step_.cell;
            if far < 1. && (f.skin == 0u || far > -2.) {
                pour(f, b, c, at, there, k * 64u + j);
                return;
            }
        }
    }
}
// Smooth and random, from 0 to 1, with bumps of size 1.
fn bumps(p: vec3<f32>) -> f32 {
    let c = vec3<i32>(floor(p));
    let f = p - floor(p);
    let s = f * f * (3. - 2. * f);
    var sum = 0.;
    for (var i = 0u; i < 8u; i++) {
        let k = vec3<i32>(vec3(i & 1u, (i >> 1u) & 1u, i >> 2u));
        let w = select(1. - s, s, k == vec3(1));
        let at = vec3<u32>(c + k);
        let n = at.x * 0x9e3779b1u + at.y * 0x85ebca77u + at.z * 0xc2b2ae3du;
        sum += f32(mix_bits(n ^ mix_bits(step_.seed)) >> 8u) / 16777216. * w.x * w.y * w.z;
    }
    return sum;
}
// When something comes out here, as a part of a turn: one takes 0.25 seconds, a little more here
// and less there, so that folds are not all alike.
fn born(p: vec3<f32>) -> f32 {
    return fract(step_.time * 4. + bumps(p / 9. + vec3(0., step_.time * 0.7, 0.)) * 2.2);
}
fn pour(f: Feed, b: Body, c: vec3<i32>, at: u32, there: u32, which: u32) {
    let n = u32(c.x + SPAN * (c.y + SPAN * c.z));
    let first = mix_bits(n ^ mix_bits(step_.seed + step_.turn * 977u + which));
    for (var k = there; k < u32(FULL); k++) {
        var r = array<f32, 4>();
        var bits = first + k * 0x9e3779b9u;
        for (var i = 0u; i < 4u; i++) {
            bits = mix_bits(bits + 0x7f4a7c15u);
            r[i] = f32(bits >> 8u) / 16777216.;
        }
        // One in each eighth of a cell, not quite in its middle.
        let part = vec3(f32(k & 1u), f32((k >> 1u) & 1u), f32(k >> 2u));
        let p = vec3<f32>(c) + (part + 0.15 + 0.7 * vec3(r[0], r[1], r[2])) * 0.5;
        let at_ = seen(b, metres(p));
        var far = away(b, at_) / step_.cell;
        if f.skin == 1u {
            far = abs(far) - 0.6;
        }
        var solid = 1e9;
        for (var i = 0u; i < step_.colliders; i++) {
            solid = min(solid, away(bodies[i], seen(bodies[i], metres(p))));
        }
        if far > 0. || r[3] >= f.amount || solid < 0. {
            continue;
        }
        let v = turned(b.turn, outwards(b, at_)) * f.speed;
        // Paint lies side by side in the shape.
        var paint = clamp(at_.x / b.half.x * 0.5 + 0.5, 0., 1.);
        var d = Drop(p.x, p.y, p.z, pack2x16float(v.xy), pack2x16float(vec2(v.z, paint)));
        if step_.is_painted == 2u {
            d.b = (d.b & 0xffffu) | melt_in(vec2(1., born(p)), 0.);
        }
        let slot = atomicAdd(&count_new[0], 1u);
        if slot < DROPS {
            drops[slot] = d;
            if add(at * 7u, d) {
                tell(c);
            }
        }
    }
}
