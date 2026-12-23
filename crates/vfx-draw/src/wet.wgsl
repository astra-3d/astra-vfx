// Surfaces of liquids. A ray for each pixel goes from block to block over the map, then as far
// as the surface is away, until it is there.
struct Look {
    position: vec4<f32>,
    right: vec4<f32>,
    up: vec4<f32>,
    forward: vec4<f32>,
    origin: vec3<f32>,
    cell: f32,
    sun: vec3<f32>,
    // 1 if it is painted, 2 if it is clear and there is a picture of what is behind.
    kind: u32,
    sun_color: vec4<f32>,
    sky_color: vec4<f32>,
}
@group(0) @binding(0) var<uniform> look: Look;
@group(0) @binding(1) var<storage, read> map: array<u32>;
@group(0) @binding(2) var<storage, read> skin: array<u32>;
@group(0) @binding(3) var<storage, read> paint: array<u32>;
@group(0) @binding(4) var<storage, read> shown: array<u32>;
@group(0) @binding(8) var<storage, read> parts: array<u32>;
@group(0) @binding(9) var behind: texture_2d<f32>;
@group(0) @binding(10) var smooth_: sampler;

const NONE = 0xffffffffu;
// How far from the surface it is where nothing is known.
const FAR = 1.5;
// What water takes away of red, green and blue on each metre.
const TAKES = vec3(2.6, 0.75, 0.5);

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
// Between the middles of cells.
fn away(p: vec3<f32>) -> f32 {
    let q = p - 0.5;
    let c = vec3<i32>(floor(q));
    let f = q - floor(q);
    var v: array<f32, 8>;
    if all((c & vec3(7)) < vec3(7)) {
        let first = cell_at(c);
        if first == NONE {
            return FAR;
        }
        for (var i = 0u; i < 8u; i++) {
            v[i] = unpack2x16float(skin[first + (i & 1u) + ((i >> 1u) & 1u) * 8u + (i >> 2u) * 64u]).x;
        }
    } else {
        for (var i = 0u; i < 8u; i++) {
            let at = cell_at(c + vec3<i32>(vec3(i & 1u, (i >> 1u) & 1u, i >> 2u)));
            v[i] = FAR;
            if at != NONE {
                v[i] = unpack2x16float(skin[at]).x;
            }
        }
    }
    let x = mix(vec4(v[0], v[2], v[4], v[6]), vec4(v[1], v[3], v[5], v[7]), f.x);
    let y = mix(x.xz, x.yw, f.y);
    return mix(y.x, y.y, f.z);
}
// In the middle of the cell that a place is in, with one look instead of eight.
fn roughly(p: vec3<f32>) -> f32 {
    let at = cell_at(vec3<i32>(floor(p)));
    if at == NONE {
        return FAR;
    }
    return unpack2x16float(skin[at]).x;
}
fn upright(p: vec3<f32>) -> vec3<f32> {
    // Four corners instead of six sides.
    let e = 0.8;
    let a = vec3(1., -1., -1.);
    let b = vec3(-1., -1., 1.);
    let c = vec3(-1., 1., -1.);
    let d = vec3(1.);
    let n = a * away(p + a * e) + b * away(p + b * e) + c * away(p + c * e) + d * away(p + d * e);
    return n / max(length(n), 1e-6);
}

fn is_shown(n: i32) -> bool {
    return ((shown[n >> 5u] >> (u32(n) & 31u)) & 1u) == 1u;
}

struct Whole {
    @builtin(position) at: vec4<f32>,
    @location(0) spot: vec2<f32>,
}
@vertex
fn wet_vertex(@builtin(vertex_index) i: u32) -> Whole {
    let p = vec2(f32(i & 1u) * 4. - 1., f32(i >> 1u) * 4. - 1.);
    return Whole(vec4(p, 0., 1.), p);
}
struct Hit {
    // In cells from the corner of the space.
    p: vec3<f32>,
    // How far the ray went, or below 0 where it met nothing.
    far: f32,
}
fn way_of(spot: vec2<f32>) -> vec3<f32> {
    let slope = look.right.xyz * spot.x * look.right.w + look.up.xyz * spot.y * look.position.w;
    return normalize(look.forward.xyz + slope);
}
fn hit(eye: vec3<f32>, way: vec3<f32>) -> Hit {
    let safe = select(way, vec3(1e-6), abs(way) < vec3(1e-6));
    let a = -eye / safe;
    let b = (512. - eye) / safe;
    let near = min(a, b);
    let high = max(a, b);
    let end = min(high.x, min(high.y, high.z));
    var far = max(max(near.x, max(near.y, near.z)), 0.);
    var last = far;
    for (var i = 0u; i < 400u && far < end; i++) {
        let p = eye + way * far;
        // Over 64 cells at once where there is nothing, or over a block.
        let b_ = clamp(vec3<i32>(floor(p / 8.)), vec3(0), vec3(63));
        let t = b_ >> vec3(3u);
        var side = 0.;
        if !is_shown(262144 + t.x + 8 * (t.y + 8 * t.z)) {
            side = 64.;
        } else if !is_shown(b_.x + 64 * (b_.y + 64 * b_.z)) {
            side = 8.;
        } else {
            // Within a block, over 4 cells or over 2, for one more look.
            let k = vec3<u32>(clamp(p - vec3<f32>(b_ * 8), vec3(0.), vec3(7.)));
            let far_ = k >> vec3(2u);
            let near_ = (k >> vec3(1u)) & vec3(1u);
            let eighth = far_.x + far_.y * 2u + far_.z * 4u;
            let id = u32(map[u32(b_.x + 64 * (b_.y + 64 * b_.z))]) - 1u;
            let some = (parts[id * 2u + (eighth >> 2u)] >> ((eighth & 3u) * 8u)) & 255u;
            if some == 0u {
                side = 4.;
            } else if ((some >> (near_.x + near_.y * 2u + near_.z * 4u)) & 1u) == 0u {
                side = 2.;
            }
        }
        if side > 0. {
            let wall = (floor(p / side) + select(vec3(0.), vec3(1.), safe > vec3(0.))) * side;
            let out = (wall - eye) / safe;
            last = far;
            far = max(min(out.x, min(out.y, out.z)), far) + 0.01;
            continue;
        }
        // One look instead of eight where the middle of this cell is too far for any surface.
        let rough = roughly(p);
        if rough > 0.9 {
            last = far;
            far += 0.5;
            continue;
        }
        let f = away(p);
        if f < 0. {
            // It lies between here and the step before, about where a straight line between
            // both would be 0.
            var inside = far;
            var outside = max(last, far - 1.5);
            var low = f;
            var high = max(away(eye + way * outside), 0.);
            for (var k = 0u; k < 2u; k++) {
                let middle = mix(inside, outside, clamp(low / (low - high), 0.05, 0.95));
                let v = away(eye + way * middle);
                if v < 0. {
                    inside = middle;
                    low = v;
                } else {
                    outside = middle;
                    high = v;
                }
            }
            inside = mix(inside, outside, low / (low - high));
            return Hit(eye + way * inside, inside);
        }
        last = far;
        far += clamp(f * 0.8, 0.3, 1.2);
    }
    return Hit(eye, -1.);
}
fn eye_at() -> vec3<f32> {
    return (look.position.xyz - look.origin) / look.cell;
}
// How much liquid a ray goes through from a place on, in cells.
fn through(from_: vec3<f32>, way: vec3<f32>) -> f32 {
    var sum = 0.;
    var far = 0.6;
    var long = 0.8;
    for (var i = 0u; i < 26u; i++) {
        let f = roughly(from_ + way * far);
        sum += clamp(0.5 - f, 0., 1.) * long;
        far += long;
        long *= 1.12;
        if f >= FAR && far > 8. {
            break;
        }
    }
    return sum;
}
// The light of the sky from a direction, brighter at the horizon, and darker from the floor.
fn sky(way: vec3<f32>) -> vec3<f32> {
    let up = way.y;
    let high = mix(vec3(2.1), vec3(0.75, 0.95, 1.25), smoothstep(0., 0.6, up));
    let low = vec3(0.12, 0.13, 0.15);
    return look.sky_color.rgb * 2.4 * mix(low, high, smoothstep(-0.15, 0.1, up));
}
fn paint_at(p: vec3<f32>) -> vec3<f32> {
    let q = p - 0.5;
    let c = vec3<i32>(floor(q));
    let f = q - floor(q);
    var sum = vec4(0.);
    for (var i = 0u; i < 8u; i++) {
        let k = vec3<i32>(vec3(i & 1u, (i >> 1u) & 1u, i >> 2u));
        let at = cell_at(c + k);
        if at != NONE {
            let color = unpack4x8unorm(paint[at]).rgb;
            let s = select(1. - f, f, k == vec3(1));
            // Cells without any near them are black.
            let w = s.x * s.y * s.z * select(0., 1., any(color > vec3(0.)));
            sum += vec4(color * color, 1.) * w;
        }
    }
    return sum.rgb / max(sum.a, 1e-4);
}

// What clear liquid lets through from the stage: a ray bends as it enters and as it leaves, and
// goes on to the floor. Gives light, so that developing it makes the same colour again.
fn stage_behind(p: vec3<f32>, inwards: vec3<f32>, long: f32) -> vec3<f32> {
    let q = p + inwards * long;
    let outwards = refract(inwards, -upright(q), 1.33);
    // Where it would be sent back inside, it is taken as going straight on.
    let way = select(inwards, outwards, any(outwards != vec3(0.)));
    let floor_ = -look.origin.y / look.cell;
    let down = (floor_ - q.y) / select(way.y, -1e-6, abs(way.y) < 1e-6);
    let far = select(4000., min(down, 4000.), down > 0.);
    let to = q + way * far - eye_at();
    let ahead = dot(to, look.forward.xyz);
    if ahead < 1e-3 {
        return vec3(0.);
    }
    let at = vec2(dot(to, look.right.xyz) / look.right.w, dot(to, look.up.xyz) / look.position.w) / ahead;
    let uv = clamp(at * vec2(0.5, -0.5) + 0.5, vec2(0.), vec2(1.));
    let shown_ = textureSampleLevel(behind, smooth_, uv, 0.).rgb;
    let color = select(pow((shown_ + 0.055) / 1.055, vec3(2.4)), shown_ / 12.92, shown_ <= vec3(0.04045));
    return -log(1. - min(color, vec3(0.98)));
}
// How much of the sun the liquid keeps from the floor that a ray meets.
fn floor_shadow(eye: vec3<f32>, way: vec3<f32>) -> f32 {
    let far = (-look.origin.y / look.cell - eye.y) / way.y;
    if eye.y * look.cell + look.origin.y <= 0. || way.y >= -1e-4 || look.sun.y <= 0.02 {
        return 0.;
    }
    let found = hit(eye + way * far + look.sun * 0.5, look.sun);
    if found.far < 0. {
        return 0.;
    }
    // Clear liquid lets most of it through.
    let most = select(0.3, 0.6, look.kind == 1u);
    // What is high above the floor gives a paler shadow, as the sky lights it from all sides.
    return most * (1. - exp(-through(found.p, look.sun) * 0.9)) / (1. + found.far * 0.01);
}

@fragment
fn wet_fragment(in: Whole) -> @location(0) vec4<f32> {
    let way = way_of(in.spot);
    let found = hit(eye_at(), way);
    if found.far < 0. {
        return vec4(0., 0., 0., floor_shadow(eye_at(), way));
    }
    let p = found.p;
    let n = upright(p);
    let slope = clamp(-dot(n, way), 0., 1.);
    let mirrored = 0.02 + 0.98 * pow(1. - slope, 5.);
    let back = reflect(way, n);
    let out = p + n * 1.2;
    let sunny = dot(n, look.sun);
    var shadow = 0.;
    if sunny > 0. {
        shadow = exp(-through(out, look.sun) * 0.9);
    }
    // What the surface sends back like a mirror, with the sun as a bright spot.
    let half_way = normalize(look.sun - way);
    let spark = pow(max(dot(n, half_way), 0.), 350.) * 60. * shadow;
    // Where there is more liquid in that direction, it is not the sky that is seen.
    let is_free = smoothstep(-0.5, 0.8, away(p + back * 2.5));
    let mirror = sky(back) * is_free;
    var light = mirror * mirrored + look.sun_color.rgb * spark * (0.04 + mirrored);

    if look.kind == 1u {
        // How much sky a place sees, from how free the space above it is.
        let free = clamp(0.35 + 0.65 * away(p + n * 2.) / FAR, 0.15, 1.);
        // Paint lets a little light through, so its shadows are soft.
        let lit = look.sun_color.rgb * max(sunny * 0.85 + 0.15, 0.) * shadow
            + look.sky_color.rgb * (1.6 + n.y * 0.8) * free;
        light += paint_at(p) * lit * (1. - mirrored);
        return vec4(light, 1.);
    }
    let inwards = refract(way, n, 1. / 1.33);
    let long = through(p - n * 0.3, inwards);
    let deep = long * look.cell;
    let passes = exp(-TAKES * deep);
    // Fine bubbles and dust send some light back.
    let body = vec3(0.03, 0.13, 0.17) * (look.sun_color.rgb * (0.4 + 0.6 * shadow) + look.sky_color.rgb * 3.);
    light += body * (1. - passes) * (1. - mirrored);
    if look.kind == 2u {
        light += stage_behind(p, inwards, long) * passes * (1. - mirrored);
        return vec4(light, 1.);
    }
    let covers = 1. - dot(passes, vec3(1. / 3.)) * (1. - mirrored);
    return vec4(light, covers);
}
// Where it hides what is behind it, as smoke tells it.
@fragment
fn wet_hidden(in: Whole) -> @location(0) vec4<f32> {
    let found = hit(eye_at(), way_of(in.spot));
    if found.far < 0. {
        discard;
    }
    let near = 1. / (found.far * look.cell);
    if look.kind == 1u {
        return vec4(near, near, near, 1.);
    }
    return vec4(0.);
}

// Spray: drops that fly on their own, as small balls.
@group(0) @binding(5) var<storage, read> drops: array<u32>;
@group(0) @binding(6) var<storage, read> count: array<u32>;
@group(0) @binding(7) var<uniform> paints: array<vec4<f32>, 64>;
struct Ball {
    @builtin(position) at: vec4<f32>,
    @location(0) spot: vec2<f32>,
    @location(1) @interpolate(flat) color: vec3<f32>,
    // How much of it there is where it is smaller than a pixel.
    @location(2) @interpolate(flat) share: f32,
}
@vertex
fn ball_vertex(@builtin(vertex_index) i: u32, @builtin(instance_index) n: u32) -> Ball {
    let at = (count[10] + n) * 5u;
    let p = vec3(bitcast<f32>(drops[at]), bitcast<f32>(drops[at + 1u]), bitcast<f32>(drops[at + 2u]));
    let to = look.origin + p * look.cell - look.position.xyz;
    let far = dot(to, look.forward.xyz);
    let nowhere = Ball(vec4(0., 0., 2., 1.), vec2(0.), vec3(0.), 0.);
    if p.x < 0. || far < look.forward.w * 1e-3 {
        return nowhere;
    }
    // Eight fill a cell, so each is a ball of about this size. Some are smaller.
    let some = fract(f32(n) * 0.61803);
    let real = look.cell * (0.16 + 0.16 * some) / far * look.up.w / look.position.w;
    let radius = max(real, 0.7);
    let spot = vec2(f32(i & 1u) * 2. - 1., f32(i >> 1u) * 2. - 1.);
    let size = vec2(look.position.w / look.right.w, 1.) / look.up.w;
    let middle = vec2(dot(to, look.right.xyz), dot(to, look.up.xyz)) / far * look.up.w / look.position.w;
    var color = vec3(0.35, 0.5, 0.55);
    if look.kind == 1u {
        color = paints[u32(clamp(unpack2x16float(drops[at + 4u]).y, 0., 1.) * 63. + 0.5)].rgb;
    }
    let share = real / radius;
    return Ball(vec4((middle + spot * radius) * size, 0., 1.), spot, color, share * share);
}
@fragment
fn ball_fragment(in: Ball) -> @location(0) vec4<f32> {
    let r = dot(in.spot, in.spot);
    if r > 1. {
        discard;
    }
    let n = look.right.xyz * in.spot.x + look.up.xyz * in.spot.y - look.forward.xyz * sqrt(1. - r);
    let light = look.sun_color.rgb * max(dot(n, look.sun) * 0.8 + 0.2, 0.)
        + look.sky_color.rgb * (1.6 + n.y * 0.8);
    let covers = in.share * select(0.6, 1., look.kind == 1u);
    return vec4(in.color * light * covers, covers);
}
