@group(0) @binding(0) var<uniform> step_: Step;
@group(0) @binding(1) var<storage, read_write> sparks: array<Spark>;
// Colliders first.
@group(0) @binding(2) var<storage, read> bodies: array<Body>;
@group(0) @binding(3) var<storage, read> sources: array<Source>;
@group(0) @binding(4) var<storage, read> forces: array<Force>;
@group(0) @binding(5) var<storage, read> map: array<u32>;
@group(0) @binding(6) var<storage, read> flow: array<vec2<u32>>;

@compute @workgroup_size(64)
fn start(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= step_.fresh {
        return;
    }
    let number = step_.first + step_.count - step_.fresh + id.x;
    sparks[number & step_.mask] = born(id.x, 0u);
}

// How fast the gas flows at a place, and whether there is any.
fn wind(p: vec3<f32>) -> vec4<f32> {
    let at = (p - step_.origin) / step_.cell;
    let c = vec3<i32>(floor(at));
    let here = cell_at(c);
    if here == 0u {
        return vec4(0.);
    }
    let low = flow_at(here);
    let high = vec3(
        flow_at(cell_at(c + vec3(1, 0, 0))).x,
        flow_at(cell_at(c + vec3(0, 1, 0))).y,
        flow_at(cell_at(c + vec3(0, 0, 1))).z,
    );
    return vec4(mix(low, high, at - floor(at)), 1.);
}
// One more than the number of a cell in the pool, or 0.
fn cell_at(c: vec3<i32>) -> u32 {
    if any(c < vec3(0)) || any(c >= vec3(512)) {
        return 0u;
    }
    let b = c >> vec3(3u);
    let block = map[u32(b.x + 64 * (b.y + 64 * b.z))];
    let inside = u32((c.x & 7) | ((c.y & 7) << 3u) | ((c.z & 7) << 6u));
    return select((block - 1u) * 512u + inside + 1u, 0u, block == 0u);
}
fn flow_at(cell: u32) -> vec3<f32> {
    if cell == 0u {
        return vec3(0.);
    }
    let f = flow[cell - 1u];
    return vec3(unpack2x16float(f.x), unpack2x16float(f.y).x);
}

@compute @workgroup_size(64)
fn move_(@builtin(global_invocation_id) id: vec3<u32>) {
    move_on(id.x, vec4(0.));
}
// The same where there is gas that takes them along.
@compute @workgroup_size(64)
fn drift(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x < step_.count {
        move_on(id.x, wind(sparks[(step_.first + id.x) & step_.mask].place));
    }
}
fn move_on(i: u32, air: vec4<f32>) {
    if i >= step_.count {
        return;
    }
    let number = step_.first + i;
    let at = number & step_.mask;
    sparks[at] = advance(sparks[at], number, air, 0u, 0u);
}
