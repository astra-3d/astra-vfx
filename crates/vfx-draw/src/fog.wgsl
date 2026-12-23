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
    // Towards it, and how many lamps there are.
    sun: vec3<f32>,
    lamps: u32,
    sun_color: vec4<f32>,
    sky_color: vec4<f32>,
    smoke: array<vec4<f32>, 64>,
    fire: array<vec4<f32>, 64>,
}
struct Lamp {
    place: vec3<f32>,
    color: vec3<f32>,
}
@group(0) @binding(0) var<uniform> look: Look;
@group(0) @binding(1) var<storage, read> map: array<u32>;
@group(0) @binding(2) var<storage, read> places: array<u32>;
@group(0) @binding(3) var<storage, read> matter: array<vec2<u32>>;
// For each part of 2 x 2 x 2 cells how much of the sun and of the sky arrives, and the light
// of fire and lamps, as four floats of 16 bits with the first two in one.
@group(0) @binding(4) var<storage, read_write> shade_: array<vec2<u32>>;
@group(0) @binding(5) var<storage, read> shade: array<vec2<u32>>;
// For each block whether there is anything to see, and the light that its fire gives.
@group(0) @binding(6) var<storage, read_write> found_: array<atomic<u32>>;
@group(0) @binding(7) var<storage, read> found: array<vec4<u32>>;
// The light of fire and lamps in each block.
@group(0) @binding(8) var<storage, read_write> glow_: array<vec4<f32>>;
@group(0) @binding(9) var<storage, read> glow: array<vec4<f32>>;
@group(0) @binding(10) var<storage, read> lamps: array<Lamp>;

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
// What cannot be seen, however much of it there is.
const FAINT = 0.004;
// How much flames hide on a metre. Thin ones can be seen through, and thick ones shine no
// brighter than what glows.
const VEIL = 1.5;
// The light that flames of a heat give on a metre. As with all that glows, a little hotter is
// far brighter.
fn fire(flame: f32, heat: f32) -> vec3<f32> {
    let h = 1. - exp(-heat * 0.7);
    return look.fire[u32(h * 63. + 0.5)].rgb * flame * h * h * h * h * 450.;
}
struct Part {
    is_there: bool,
    id: u32,
    // Its number in the block, and its lowest cell in the space.
    c: vec3<u32>,
    block: vec3<u32>,
}
// One of 64 parts of every block.
fn part(n: u32) -> Part {
    let id = n >> 6u;
    let c = vec3(n & 3u, (n >> 2u) & 3u, (n >> 4u) & 3u);
    if id >= arrayLength(&places) {
        return Part(false, 0u, c, c);
    }
    let place = places[id];
    let block = vec3(place & 63u, (place >> 6u) & 63u, place >> 12u);
    // Behind the last block lies what is left from other steps.
    return Part(map[place] == id + 1u, id, c, block);
}
// Which blocks are only air, and how much their fire shines.
@compute @workgroup_size(256)
fn look_for(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let part_ = part(group.x * 256u + i);
    if !part_.is_there {
        return;
    }
    let first = part_.id * 512u + part_.c.x * 2u + part_.c.y * 16u + part_.c.z * 128u;
    var most = 0.;
    var light_ = vec3(0.);
    for (var k = 0u; k < 8u; k++) {
        let m = matter[first + (k & 1u) + ((k >> 1u) & 1u) * 8u + (k >> 2u) * 64u];
        let flame = unpack2x16float(m.y).y;
        let smoke = unpack2x16float(m.x);
        most = max(most, max(smoke.x, flame * 0.3));
        if flame > 0.01 {
            light_ += fire(flame, smoke.y) * look.cell;
        }
    }
    if most > FAINT {
        atomicOr(&found_[part_.id * 4u], 1u);
    }
    if any(light_ > vec3(0.)) {
        // Whole numbers, as those can be added by many at once on every card.
        let whole = vec3<u32>(min(light_, vec3(1e3)) * 256.);
        for (var k = 0u; k < 3u; k++) {
            atomicAdd(&found_[part_.id * 4u + 1u + k], whole[k]);
        }
    }
}
// Fire from the blocks around, and all lamps.
@compute @workgroup_size(64)
fn spread(@builtin(global_invocation_id) n: vec3<u32>) {
    let id = n.x;
    if id >= arrayLength(&places) || map[places[id]] != id + 1u {
        return;
    }
    let place = places[id];
    let b = vec3<i32>(vec3(place & 63u, (place >> 6u) & 63u, place >> 12u));
    var sum = vec3(0.);
    for (var k = 0; k < 125; k++) {
        let to = vec3(k % 5, k / 5 % 5, k / 25) - 2;
        let other = block(b + to);
        if other != NONE {
            let far = vec3<f32>(to * 8);
            sum += vec3<f32>(found[other].yzw) / 256. / (4. * (dot(far, far) + 40.));
        }
    }
    let middle = vec3<f32>(b * 8 + 4);
    let from_ = look.origin + middle * look.cell;
    for (var k = 0u; k < look.lamps; k++) {
        let lamp = lamps[k];
        if all(lamp.color <= vec3(0.)) {
            continue;
        }
        let to = lamp.place - from_;
        let far = length(to);
        // Through the smoke on the way, but not that right around the lamp.
        var hides = 0.;
        for (var s = 0; s < 8; s++) {
            hides += smoke_at(middle + to / look.cell * (f32(s) + 0.5) / 9.);
        }
        let near = 4. * look.cell;
        sum += lamp.color * exp(-hides * far / 9. * DENSE * 0.15) / (far * far + near * near);
    }
    glow_[id] = vec4(sum, 1.);
}
@compute @workgroup_size(256)
fn light(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    let part_ = part(at);
    if !part_.is_there {
        return;
    }
    let p = vec3<f32>(part_.block * 8u + part_.c * 2u + 1u);
    // Between the middles of blocks.
    let q = p / 8. - 0.5;
    let c = vec3<i32>(floor(q));
    var sum = vec3(0.);
    for (var k = 0u; k < 8u; k++) {
        var id = block(c + corner(k));
        id = select(id, part_.id, id == NONE);
        sum += glow[id].rgb * share(q - floor(q), k);
    }
    var falls = vec2(1.);
    if found[part_.id].x != 0u {
        let sky = arrives(p, vec3(0., 1., 0.), 8u) * 0.6
            + arrives(p, vec3(-0.8, 0.5, -0.33), 6u) * 0.4;
        falls = vec2(arrives(p, look.sun, 14u), sky);
    }
    let two = pack4x8unorm(vec4(falls, 0., 0.)) & 0xffffu;
    let low = pack2x16float(vec2(sum.r, 0.)) << 16u;
    shade_[at] = vec2(two | low, pack2x16float(sum.gb));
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
// Smoke, heat and flame between cells.
fn matter_at(p: vec3<f32>) -> vec3<f32> {
    let from_ = floor(p - 0.5);
    let f = p - 0.5 - from_;
    let c = vec3<i32>(from_);
    var sum = vec3(0.);
    if all((c & vec3(7)) < vec3(7)) {
        let first = cell_at(c);
        if first == NONE {
            return sum;
        }
        for (var i = 0u; i < 8u; i++) {
            let m = matter[first + (i & 1u) + ((i >> 1u) & 1u) * 8u + (i >> 2u) * 64u];
            sum += vec3(unpack2x16float(m.x), unpack2x16float(m.y).y) * share(f, i);
        }
        return sum;
    }
    for (var i = 0u; i < 8u; i++) {
        let at = cell_at(c + corner(i));
        if at != NONE {
            let m = matter[at];
            sum += vec3(unpack2x16float(m.x), unpack2x16float(m.y).y) * share(f, i);
        }
    }
    return sum;
}
struct Shade {
    sun: f32,
    sky: f32,
    glow: vec3<f32>,
}
fn shade_at(p: vec3<f32>) -> Shade {
    let q = p * 0.5 - 0.5;
    let c = vec3<i32>(floor(q));
    let f = q - floor(q);
    var falls = vec2(0.);
    var sum = vec3(0.);
    let in_one = all((c & vec3(3)) < vec3(3));
    var id = block(c >> vec3(2u));
    for (var i = 0u; i < 8u; i++) {
        let part_ = c + corner(i);
        if !in_one {
            id = block(part_ >> vec3(2u));
        }
        let w = share(f, i);
        if id == NONE {
            falls += w;
            continue;
        }
        let k = part_ & vec3(3);
        let s = shade[id * 64u + u32(k.x + 4 * k.y + 16 * k.z)];
        falls += unpack4x8unorm(s.x).xy * w;
        sum += vec3(unpack2x16float(s.x).y, unpack2x16float(s.y)) * w;
    }
    return Shade(falls.x, falls.y, sum);
}

struct Seen {
    @location(0) light: vec4<f32>,
    // One over how far away a quarter, a half and three quarters of what is behind are
    // hidden, and how much is in the end.
    @location(1) hidden: vec4<f32>,
}
// One over the distance to what is solid, 0 where there is nothing. As large as this picture, or
// a single pixel.
@group(0) @binding(11) var solid: texture_2d<f32>;

struct Ray {
    light: vec3<f32>,
    left: f32,
    hidden: vec3<f32>,
}
fn along(spot: vec2<f32>, start: f32, nearest: f32) -> Ray {
    let slope = look.right.xyz * spot.x * look.right.w + look.up.xyz * spot.y * look.position.w;
    let way = normalize(look.forward.xyz + slope);
    let safe = select(way, vec3(1e-6), abs(way) < vec3(1e-6));
    // In cells from the corner of the space.
    let eye = (look.position.xyz - look.origin) / look.cell;
    let a = -eye / safe;
    let b = (512. - eye) / safe;
    let near = min(a, b);
    let high = max(a, b);
    var end = min(high.x, min(high.y, high.z));
    if nearest > 0. {
        end = min(end, 1. / (nearest * look.cell));
    }
    var far = max(max(near.x, max(near.y, near.z)), 0.);
    let pixel = look.position.w / look.up.w;
    var light_ = vec3(0.);
    var hidden = vec3(0.);
    var left = 1.;
    var is_first = true;
    // Where light comes from in the mean, for what is too thin to hide anything.
    var middle = vec2(0.);
    for (var i = 0u; i < 700u && far < end && left > 0.02; i++) {
        let p = eye + way * far;
        let b_ = vec3<i32>(floor(p / 8.));
        let id = block(b_);
        var is_air = id == NONE;
        if !is_air {
            is_air = found[id].x == 0u;
        }
        if is_air {
            let wall = (vec3<f32>(b_) + select(vec3(0.), vec3(1.), safe > vec3(0.))) * 8.;
            let out = (wall - eye) / safe;
            far = max(min(out.x, min(out.y, out.z)), far) + 0.01;
            is_first = true;
            continue;
        }
        let long = clamp(far * pixel, 1.4, 2.5);
        if is_first {
            far += long * start;
            is_first = false;
            if far >= end {
                break;
            }
        }
        let here = eye + way * far;
        let m = matter_at(here);
        if m.x + m.z > 0.002 {
            let shines = fire(m.z, m.y);
            let hides = m.x * DENSE + m.z * VEIL;
            let passes = exp(-hides * long * look.cell);
            var sent = shines;
            if m.x > 0.002 {
                let s = shade_at(here);
                let color = look.smoke[u32(clamp(m.x, 0., 1.) * 63. + 0.5)].rgb;
                let falls = look.sun_color.rgb * s.sun + look.sky_color.rgb * s.sky + s.glow;
                sent += color * falls * m.x * DENSE;
            }
            // Both are for a metre, and what lies before hides what lies behind.
            sent /= hides;
            let more = left * (1. - passes) * sent;
            light_ += more;
            middle += vec2(1. / (far * look.cell), 1.) * (more.r + more.g + more.b);
            let before = left;
            left *= passes;
            let marks = vec3(0.75, 0.5, 0.25);
            let is_now = (vec3(before) > marks) & (vec3(left) <= marks);
            hidden = select(hidden, vec3(1. / (far * look.cell)), is_now);
        }
        far += long;
    }
    if hidden.x == 0. && middle.y > 0. {
        hidden.x = middle.x / middle.y;
    }
    return Ray(light_, left, hidden);
}
@fragment
fn fog_fragment(in: Whole) -> Seen {
    // Every pixel begins elsewhere, or there would be slices to see.
    let start = fract(52.9829189 * fract(dot(floor(in.at.xy), vec2(0.06711056, 0.00583715))));
    let size = vec2<i32>(textureDimensions(solid));
    let nearest = textureLoad(solid, min(vec2<i32>(in.at.xy), size - 1), 0).x;
    // From far away many cells lie in a pixel, and one ray would hit any of them.
    let pixel = look.position.w / look.up.w;
    let middle = distance(look.position.xyz, look.origin + 256. * look.cell) / look.cell;
    if middle * pixel < 1.2 {
        let r = along(in.spot, start, nearest);
        return Seen(vec4(r.light, 1. - r.left), vec4(r.hidden, 1. - r.left));
    }
    let wide = vec2(look.position.w / look.right.w, 1.) / look.up.w;
    var seen = Seen(vec4(0.), vec4(0.));
    for (var i = 0u; i < 4u; i++) {
        // A square that is turned a little.
        let d = array(vec2(-0.25, -0.75), vec2(0.75, -0.25), vec2(0.25, 0.75), vec2(-0.75, 0.25))[i];
        let r = along(in.spot + d * wide, fract(start + f32(i) * 0.25), nearest);
        seen.light += vec4(r.light, 1. - r.left) * 0.25;
        seen.hidden = max(seen.hidden, vec4(r.hidden, 0.));
    }
    seen.hidden.w = seen.light.w;
    return seen;
}
