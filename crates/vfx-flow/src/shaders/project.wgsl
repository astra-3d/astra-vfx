// What the pressure has to make true, and what it then does to the flow.
//
// How open the faces of a cell are lies in one number, in eighths: four bits for each of the
// faces -x, +x, -y, +y, -z, +z. The last eight bits belong to coarser levels.
@group(0) @binding(0) var<uniform> step_: Step;
@group(0) @binding(2) var<storage, read> map: array<u32>;
@group(0) @binding(3) var<storage, read> places: array<u32>;
@group(0) @binding(6) var<storage, read_write> flow: array<vec2<u32>>;
@group(0) @binding(10) var<storage, read_write> pressure: array<f32>;
@group(0) @binding(11) var<storage, read_write> sides: array<f32>;
@group(0) @binding(12) var<storage, read_write> open: array<u32>;
@group(0) @binding(13) var<storage, read> bodies: array<Body>;

fn axis_of(k: u32) -> vec3<i32> {
    return vec3(i32(k == 0u), i32(k == 1u), i32(k == 2u));
}
fn spot(c: vec3<i32>) -> u32 {
    if is_outside(c) {
        return NONE;
    }
    let id = map[block_number(c >> vec3(3u))];
    return select((id - 1u) * 512u + in_block(c), NONE, id == 0u);
}
fn flow_in(at: u32) -> vec3<f32> {
    return vec3(unpack2x16float(flow[at].x), unpack2x16float(flow[at].y).x);
}

@compute @workgroup_size(256)
fn openings(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    if step_.colliders == 0u {
        open[at] = 0x888888u;
        return;
    }
    let c = block_at(places[at >> 9u]) * 8 + cell_of(at);
    var word = 0u;
    for (var side = 0u; side < 6u; side++) {
        let face = vec3<f32>(c * 2 + 1 + axis_of(side >> 1u) * (i32(side & 1u) * 2 - 1)) * 0.5;
        let p = step_.origin + face * step_.cell;
        var far = 1e9;
        for (var k = 0u; k < step_.colliders; k++) {
            far = min(far, away(bodies[k], seen(bodies[k], p)));
        }
        let part = clamp(0.5 + far / step_.cell, 0., 1.);
        word |= u32(part * 8. + 0.5) << (side * 4u);
    }
    open[at] = word;
}

@compute @workgroup_size(256)
fn gather_sides(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    let c = block_at(places[at >> 9u]) * 8 + cell_of(at);
    let v = flow_in(at);
    let faces = open[at];
    var out = 0.;
    for (var k = 0u; k < 3u; k++) {
        let next = spot(c + axis_of(k));
        // Where there is no next cell, air passes as it comes.
        if next != NONE {
            let low = f32((faces >> (k * 8u)) & 15u);
            let high = f32((faces >> (k * 8u + 4u)) & 15u);
            out += (flow_in(next)[k] * high - v[k] * low) * 0.125;
        }
    }
    sides[at] = out - sides[at] * step_.cell;
}

@compute @workgroup_size(256)
fn press(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    let c = block_at(places[at >> 9u]) * 8 + cell_of(at);
    var v = flow_in(at);
    for (var k = 0u; k < 3u; k++) {
        if ((open[at] >> (k * 8u)) & 15u) == 0u {
            v[k] = 0.;
            continue;
        }
        let before = spot(c - axis_of(k));
        var other = 0.;
        if before != NONE {
            other = pressure[before];
        }
        v[k] -= pressure[at] - other;
    }
    flow[at] = vec2(pack2x16float(v.xy), pack2x16float(vec2(v.z, 0.)));
}
