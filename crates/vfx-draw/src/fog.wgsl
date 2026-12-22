// Smoke and fire. Light from the sun and the sky is followed through the smoke once for every
// eight cells; then a ray for each pixel collects what they send to the eye. Both go from
// block to block over the map and jump over those that are not there.
struct Look {
    position: vec4<f32>,
    right: vec4<f32>,
    up: vec4<f32>,
    forward: vec4<f32>,
    origin: vec3<f32>,
    cell: f32,
    // Towards it.
    sun: vec4<f32>,
    smoke: array<vec4<f32>, 64>,
    fire: array<vec4<f32>, 64>,
}
@group(0) @binding(0) var<uniform> look: Look;
@group(0) @binding(1) var<storage, read> map: array<u32>;
@group(0) @binding(2) var<storage, read> places: array<u32>;
@group(0) @binding(3) var<storage, read> matter: array<vec2<u32>>;
// For each part of 2 x 2 x 2 cells: how much of the sun and of the sky arrives.
@group(0) @binding(4) var<storage, read_write> shade_: array<u32>;
@group(0) @binding(5) var<storage, read> shade: array<u32>;

const NONE = 0xffffffffu;
// How much smoke hides, for each metre.
const DENSE = 6.;

fn block(b: vec3<i32>) -> u32 {
    if any(b < vec3(0)) || any(b > vec3(63)) {
        return NONE;
    }
    return map[u32(b.x + 64 * (b.y + 64 * b.z))] - 1u;
}
fn cell_at(c: vec3<i32>) -> u32 {
    let id = block(c >> vec3(3u));
    let k = c & vec3(7);
    return select(id * 512u + u32(k.x + 8 * k.y + 64 * k.z), NONE, id == NONE);
}
fn smoke_at(p: vec3<f32>) -> f32 {
    let at = cell_at(vec3<i32>(floor(p)));
    if at == NONE {
        return 0.;
    }
    return unpack2x16float(matter[at].x).x;
}
// The share of light that arrives at a place from a direction.
fn arrives(from_: vec3<f32>, way: vec3<f32>, steps: u32) -> f32 {
    var far = 1.5;
    var long = 2.;
    var sum = 0.;
    for (var i = 0u; i < steps && sum * look.cell * DENSE < 6.; i++) {
        sum += smoke_at(from_ + way * far) * long;
        far += long;
        long *= 1.18;
    }
    return exp(-sum * look.cell * DENSE * 0.7);
}
@compute @workgroup_size(256)
fn light(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    let id = at >> 6u;
    if id >= arrayLength(&places) {
        return;
    }
    let n = places[id];
    let b = vec3(n & 63u, (n >> 6u) & 63u, n >> 12u);
    let k = vec3(at & 3u, (at >> 2u) & 3u, (at >> 4u) & 3u);
    let p = vec3<f32>(b * 8u + k * 2u + 1u);
    let sky = arrives(p, vec3(0., 1., 0.), 9u) * 0.6 + arrives(p, vec3(-0.8, 0.5, -0.33), 7u) * 0.4;
    shade_[at] = pack2x16float(vec2(arrives(p, look.sun.xyz, 16u), sky));
}

struct Whole {
    @builtin(position) at: vec4<f32>,
    @location(0) spot: vec2<f32>,
}
@vertex
fn fog_vertex(@builtin(vertex_index) i: u32) -> Whole {
    let p = vec2(f32(i & 1u) * 4. - 1., f32(i >> 1u) * 4. - 1.);
    return Whole(vec4(p, 0., 1.), p);
}
fn corner(i: u32) -> vec3<i32> {
    return vec3<i32>(vec3(i & 1u, (i >> 1u) & 1u, i >> 2u));
}
fn share(f: vec3<f32>, i: u32) -> f32 {
    let s = select(1. - f, f, corner(i) == vec3(1));
    return s.x * s.y * s.z;
}
// Smoke and flame between cells.
fn matter_at(p: vec3<f32>) -> vec2<f32> {
    let from_ = floor(p - 0.5);
    let f = p - 0.5 - from_;
    let c = vec3<i32>(from_);
    var sum = vec2(0.);
    if all((c & vec3(7)) < vec3(7)) {
        let first = cell_at(c);
        if first == NONE {
            return sum;
        }
        for (var i = 0u; i < 8u; i++) {
            let m = matter[first + (i & 1u) + ((i >> 1u) & 1u) * 8u + (i >> 2u) * 64u];
            sum += vec2(unpack2x16float(m.x).x, unpack2x16float(m.y).y) * share(f, i);
        }
        return sum;
    }
    for (var i = 0u; i < 8u; i++) {
        let at = cell_at(c + corner(i));
        if at != NONE {
            let m = matter[at];
            sum += vec2(unpack2x16float(m.x).x, unpack2x16float(m.y).y) * share(f, i);
        }
    }
    return sum;
}
fn shade_at(p: vec3<f32>) -> vec2<f32> {
    let q = p * 0.5 - 0.5;
    let c = vec3<i32>(floor(q));
    let f = q - floor(q);
    var sum = vec2(0.);
    for (var i = 0u; i < 8u; i++) {
        let part = c + corner(i);
        let id = block(part >> vec3(2u));
        let k = part & vec3(3);
        var here = vec2(1.);
        if id != NONE {
            here = unpack2x16float(shade[id * 64u + u32(k.x + 4 * k.y + 16 * k.z)]);
        }
        sum += here * share(f, i);
    }
    return sum;
}

@fragment
fn fog_fragment(in: Whole) -> @location(0) vec4<f32> {
    let slope = look.right.xyz * in.spot.x * look.right.w + look.up.xyz * in.spot.y * look.position.w;
    let way = normalize(look.forward.xyz + slope);
    let safe = select(way, vec3(1e-6), abs(way) < vec3(1e-6));
    // In cells from the corner of the space.
    let eye = (look.position.xyz - look.origin) / look.cell;
    let a = -eye / safe;
    let b = (512. - eye) / safe;
    let near = min(a, b);
    let high = max(a, b);
    let end = min(high.x, min(high.y, high.z));
    var far = max(max(near.x, max(near.y, near.z)), 0.);
    // Every pixel begins elsewhere, or there would be slices to see.
    let start = fract(52.9829189 * fract(dot(floor(in.at.xy), vec2(0.06711056, 0.00583715))));
    let pixel = look.position.w / look.up.w;
    var light_ = vec3(0.);
    var left = 1.;
    var is_first = true;
    for (var i = 0u; i < 900u && far < end && left > 0.01; i++) {
        let p = eye + way * far;
        let b_ = vec3<i32>(floor(p / 8.));
        if block(b_) == NONE {
            let wall = (vec3<f32>(b_) + select(vec3(0.), vec3(1.), safe > vec3(0.))) * 8.;
            let out = (wall - eye) / safe;
            far = max(min(out.x, min(out.y, out.z)), far) + 0.01;
            is_first = true;
            continue;
        }
        let long = clamp(far * pixel, 1., 4.);
        if is_first {
            far += long * start;
            is_first = false;
        }
        let m = matter_at(eye + way * far);
        let metres = long * look.cell;
        if m.x + m.y > 0.002 {
            // Soot glows while it burns, and only then reflects light.
            let hot = 1. - exp(-m.y * 0.6);
            let burns = smoothstep(0., 0.35, hot);
            let passes = exp(-(m.x + hot * 0.7) * metres * DENSE);
            var sent = vec3(0.);
            if burns < 1. {
                let shade_ = shade_at(eye + way * far);
                let color = look.smoke[u32(clamp(m.x, 0., 1.) * 63. + 0.5)].rgb;
                let falls = vec3(1., 0.94, 0.84) * shade_.x + vec3(0.15, 0.19, 0.25) * shade_.y + 0.01;
                sent = color * falls * (1. - burns);
            }
            let fire = look.fire[u32(hot * 63. + 0.5)].rgb;
            sent += fire * burns * (0.8 + 3. * hot * hot);
            light_ += left * (1. - passes) * sent;
            left *= passes;
        }
        far += long;
    }
    return vec4(light_, 1. - left);
}
