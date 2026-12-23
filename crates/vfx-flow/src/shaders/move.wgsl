// Moving along the flow: reads the blocks of the step before and writes those of this one.
//
// Reading between cells blurs. How much is known: along each axis f (1 - f) / 2 of the second
// difference, where f is how far between two cells the place is. So exactly that is taken back,
// and the result kept between the values around it, which can neither overshoot nor blow up.
@group(0) @binding(0) var<uniform> step_: Step;
@group(0) @binding(1) var<storage, read> map_old: array<u32>;
@group(0) @binding(2) var<storage, read> map: array<u32>;
@group(0) @binding(3) var<storage, read> places: array<u32>;
// The flow through the lower face of a cell along each axis.
@group(0) @binding(4) var<storage, read> flow_old: array<vec2<u32>>;
// Smoke, heat, fuel and flame.
@group(0) @binding(5) var<storage, read> matter_old: array<vec2<u32>>;
@group(0) @binding(6) var<storage, read_write> flow: array<vec2<u32>>;
@group(0) @binding(7) var<storage, read_write> matter: array<vec2<u32>>;
// How far what is in the middle of a cell came, in cells.
@group(0) @binding(8) var<storage, read_write> drift: array<vec2<u32>>;
@group(0) @binding(9) var<storage, read> pressure_old: array<f32>;
@group(0) @binding(10) var<storage, read_write> pressure: array<f32>;

const FARTHEST = 24.;

fn old(c: vec3<i32>) -> u32 {
    if is_outside(c) {
        return NONE;
    }
    let id = map_old[block_number(c >> vec3(3u))];
    return select((id - 1u) * 512u + in_block(c), NONE, id == 0u);
}
fn corner(i: u32) -> vec3<i32> {
    return vec3<i32>(vec3(i & 1u, (i >> 1u) & 1u, i >> 2u));
}
// The eight cells from c on. Most lie in one block, which is then looked up once.
fn cube(c: vec3<i32>) -> array<u32, 8> {
    var at: array<u32, 8>;
    if all((c & vec3(7)) < vec3(7)) {
        let first = old(c);
        for (var i = 0u; i < 8u; i++) {
            let next = first + (i & 1u) + ((i >> 1u) & 1u) * 8u + (i >> 2u) * 64u;
            at[i] = select(next, NONE, first == NONE);
        }
    } else {
        for (var i = 0u; i < 8u; i++) {
            at[i] = old(c + corner(i));
        }
    }
    return at;
}
fn flow_in(at: u32, axis: u32) -> f32 {
    if at == NONE {
        return 0.;
    }
    return unpack2x16float(flow_old[at][axis >> 1u])[axis & 1u];
}
fn matter_in(at: u32) -> vec4<f32> {
    if at == NONE {
        return vec4(0.);
    }
    let m = matter_old[at];
    return vec4(unpack2x16float(m.x), unpack2x16float(m.y));
}
fn share(f: vec3<f32>, i: u32) -> f32 {
    let s = select(1. - f, f, corner(i) == vec3(1));
    return s.x * s.y * s.z;
}

// Between faces of one axis. Places count from the first of these faces.
fn flow_between(p: vec3<f32>, axis: u32) -> f32 {
    let c = floor(p);
    let at = cube(vec3<i32>(c));
    var sum = 0.;
    for (var i = 0u; i < 8u; i++) {
        sum += flow_in(at[i], axis) * share(p - c, i);
    }
    return sum;
}
// All axes at once, each from its own faces, as if these had come from as far as the middle.
fn flow_plain(p: vec3<f32>) -> vec2<u32> {
    let c = floor(p);
    let at = cube(vec3<i32>(c));
    var sum = vec3(0.);
    for (var i = 0u; i < 8u; i++) {
        if at[i] != NONE {
            let v = flow_old[at[i]];
            sum += vec3(unpack2x16float(v.x), unpack2x16float(v.y).x) * share(p - c, i);
        }
    }
    return vec2(pack2x16float(sum.xy), pack2x16float(vec2(sum.z, 0.)));
}
fn axis_of(k: u32) -> vec3<i32> {
    return vec3(i32(k == 0u), i32(k == 1u), i32(k == 2u));
}
fn flow_sharp(p: vec3<f32>, axis: u32) -> f32 {
    let c = vec3<i32>(floor(p));
    let f = p - floor(p);
    let at = cube(c);
    var v: array<f32, 8>;
    var sum = 0.;
    var low = 1e9;
    var high = -1e9;
    for (var i = 0u; i < 8u; i++) {
        v[i] = flow_in(at[i], axis);
        sum += v[i] * share(f, i);
        low = min(low, v[i]);
        high = max(high, v[i]);
    }
    let side = vec3<i32>(f >= vec3(0.5));
    let near = u32(side.x + 2 * side.y + 4 * side.z);
    // A little more than was lost brings small swirls back.
    let blur = f * (1. - f) * 0.5 + step_.swirl * 0.02;
    for (var k = 0u; k < 3u; k++) {
        let beyond = flow_in(old(c + side + axis_of(k) * (2 * side[k] - 1)), axis);
        sum -= (beyond + v[near ^ (1u << k)] - 2. * v[near]) * blur[k];
        low = min(low, beyond);
        high = max(high, beyond);
    }
    return clamp(sum, low, high);
}
// Whether nobody can see it: a quarter of what counts as something in blocks.wgsl. Around smoke
// lies more such air than smoke, and moving it may be less exact.
fn is_clear(m: vec4<f32>) -> bool {
    return all(m < vec4(0.005, 0.04, 0.005, 0.0075));
}
fn matter_sharp(p: vec3<f32>) -> vec4<f32> {
    let c = vec3<i32>(floor(p));
    let f = p - floor(p);
    let at = cube(c);
    var v: array<vec4<f32>, 8>;
    var sum = vec4(0.);
    var low = vec4(1e9);
    var high = vec4(-1e9);
    for (var i = 0u; i < 8u; i++) {
        v[i] = matter_in(at[i]);
        sum += v[i] * share(f, i);
        low = min(low, v[i]);
        high = max(high, v[i]);
    }
    let side = vec3<i32>(f >= vec3(0.5));
    let near = u32(side.x + 2 * side.y + 4 * side.z);
    let blur = f * (1. - f) * 0.5;
    for (var k = 0u; k < 3u; k++) {
        let beyond = matter_in(old(c + side + axis_of(k) * (2 * side[k] - 1)));
        sum -= (beyond + v[near ^ (1u << k)] - 2. * v[near]) * blur[k];
    }
    return clamp(sum, low, high);
}

@compute @workgroup_size(256)
fn look_back(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    let c = block_at(places[at >> 9u]) * 8 + cell_of(at);
    let here = old(c);
    pressure[at] = 0.;
    if here != NONE {
        pressure[at] = pressure_old[here];
    }
    let scale = step_.dt / step_.cell;
    var v: vec3<f32>;
    for (var k = 0u; k < 3u; k++) {
        v[k] = (flow_in(here, k) + flow_in(old(c + axis_of(k)), k)) * 0.5;
    }
    var far = v * scale;
    let from_ = old(vec3<i32>(floor(vec3<f32>(c) + 0.5 - clamp(far, vec3(-FARTHEST), vec3(FARTHEST)))));
    if !is_clear(matter_in(here)) || !is_clear(matter_in(from_)) {
        // The flow half a step ago is a better guess than the one at the end.
        let half_way = vec3<f32>(c) + 0.5 - clamp(far * 0.5, vec3(-FARTHEST), vec3(FARTHEST));
        far = vec3(
            flow_between(half_way - vec3(0., 0.5, 0.5), 0u),
            flow_between(half_way - vec3(0.5, 0., 0.5), 1u),
            flow_between(half_way - vec3(0.5, 0.5, 0.), 2u),
        ) * scale;
    }
    let kept = clamp(far, vec3(-FARTHEST), vec3(FARTHEST));
    drift[at] = vec2(pack2x16float(kept.xy), pack2x16float(vec2(kept.z, 0.)));
}

fn drift_in(at: u32) -> vec3<f32> {
    let d = drift[at];
    return vec3(unpack2x16float(d.x), unpack2x16float(d.y).x);
}
@compute @workgroup_size(256)
fn move_(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    let c = block_at(places[at >> 9u]) * 8 + cell_of(at);
    let mine = drift_in(at);
    let m = matter_sharp(vec3<f32>(c) - mine);
    matter[at] = vec2(pack2x16float(m.xy), pack2x16float(m.zw));
    if is_clear(m) {
        flow[at] = flow_plain(vec3<f32>(c) - mine);
        return;
    }
    var v: vec3<f32>;
    for (var k = 0u; k < 3u; k++) {
        // A face lies between two cells.
        let other = c - axis_of(k);
        var far = mine;
        if !is_outside(other) {
            let id = map[block_number(other >> vec3(3u))];
            if id != 0u {
                far = (far + drift_in((id - 1u) * 512u + in_block(other))) * 0.5;
            }
        }
        v[k] = flow_sharp(vec3<f32>(c) - far, k);
    }
    flow[at] = vec2(pack2x16float(v.xy), pack2x16float(vec2(v.z, 0.)));
}
