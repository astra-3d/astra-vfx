// Shapes that are seen as rock: they melt into each other, and their skin has bulges and folds as
// old lava has. The solvers know them without these.
struct Rock {
    // The space of lava and that of fire, and the size of a cell or 0 without any.
    lava: vec4<f32>,
    fire: vec4<f32>,
    // How many shapes, and how large the bulges are.
    count: u32,
    grain: f32,
    gap_a: u32,
    gap_b: u32,
}
@group(0) @binding(0) var<uniform> look: Look;
@group(0) @binding(1) var shade: texture_depth_2d;
@group(0) @binding(2) var<storage, read> bodies: array<Body>;
@group(0) @binding(3) var<uniform> rock: Rock;
@group(0) @binding(4) var<storage, read> lava: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read> fire: array<vec4<f32>>;

// How high its skin lies, from about 0 to 1: bulges, and folds that wind over them.
fn relief(p: vec3<f32>) -> f32 {
    let q = p / rock.grain;
    let large = bumps(q * 0.8);
    let bulge = 1. - abs(bumps(q * 1.5 + 7.) * 2. - 1.);
    // Folds hang over the bulges like cloth, and change their way from place to place.
    let winds = bumps(q * 0.3 + 31.) * 5. + large * 2. + dot(q, vec3(0.9, 1.6, 0.5)) + bulge * 0.5;
    let fold = abs(sin(winds * 3.14159265));
    return large * 0.4 + bulge * 0.28 + sqrt(fold) * 0.32;
}
fn fine(p: vec3<f32>) -> f32 {
    let q = p / rock.grain;
    return bumps(q * 9.) * 0.6 + bumps(q * 23.) * 0.22 + bumps(q * 51.) * 0.08;
}
// Which shapes a ray comes near, a bit for each. Only these are looked at on its way.
var<private> near_: array<u32, 2>;
// Gives where the first of them can be and where the last ends.
fn look_along(from_: vec3<f32>, way: vec3<f32>) -> vec2<f32> {
    near_ = array(0u, 0u);
    var ends = vec2(1e9, -1.);
    for (var k = 0u; k < rock.count; k++) {
        let b = bodies[k];
        let to = b.place - from_;
        let near = dot(to, way);
        // With room for its bulges and for where it melts into others.
        let size = length(b.half) + rock.grain * 0.8;
        let half = size * size - (dot(to, to) - near * near);
        if half > 0. && near + sqrt(half) > 0. {
            near_[k >> 5u] |= 1u << (k & 31u);
            ends = vec2(min(ends.x, max(near - sqrt(half), 0.)), max(ends.y, near + sqrt(half)));
        }
    }
    return ends;
}
fn plain(p: vec3<f32>) -> f32 {
    var far = 1e9;
    let wide = rock.grain * 0.5;
    for (var k = 0u; k < rock.count; k++) {
        if (near_[k >> 5u] >> (k & 31u) & 1u) == 0u {
            continue;
        }
        let d = away(bodies[k], seen(bodies[k], p));
        let h = max(wide - abs(far - d), 0.) / wide;
        far = min(far, d) - h * h * wide * 0.25;
    }
    return far;
}
const HIGH = 0.55;
fn solid(p: vec3<f32>) -> f32 {
    let far = plain(p);
    let high = rock.grain * HIGH;
    if far > high {
        return far - high * 0.5;
    }
    return far - (relief(p) - 0.7) * high;
}
fn level(p: vec3<f32>, space: vec4<f32>, n: u32, is_fire: bool) -> vec3<f32> {
    let side = i32(64u >> n);
    let wide = space.w * 8. * f32(1u << n);
    let q = (p - space.xyz) / wide - 0.5;
    let c = vec3<i32>(floor(q));
    let f = q - floor(q);
    var at = 0u;
    for (var l = 0u; l < n; l++) {
        let s = 64u >> l;
        at += s * s * s;
    }
    var sum = vec3(0.);
    for (var i = 0u; i < 8u; i++) {
        let k = vec3<i32>(vec3(i & 1u, (i >> 1u) & 1u, i >> 2u));
        let d = c + k;
        if any(d < vec3(0)) || any(d >= vec3(side)) {
            continue;
        }
        let s = select(1. - f, f, k == vec3(1));
        let to = at + u32(d.x + side * (d.y + side * d.z));
        var v: vec4<f32>;
        if is_fire {
            v = fire[to];
        } else {
            v = lava[to];
        }
        sum += v.rgb * s.x * s.y * s.z;
    }
    // Twice as far away it is a quarter.
    return sum * (space.w * space.w) / (wide * wide);
}
fn lit_by(p: vec3<f32>, n: vec3<f32>, space: vec4<f32>, is_fire: bool) -> vec3<f32> {
    if space.w <= 0. {
        return vec3(0.);
    }
    var sum = vec3(0.);
    for (var l = 0u; l < 4u; l++) {
        let far = space.w * 8. * f32(1u << l);
        sum += level(p + n * far * 0.7, space, l, is_fire);
    }
    return sum;
}

struct Whole {
    @builtin(position) at: vec4<f32>,
    @location(0) way: vec3<f32>,
}
@vertex
fn rock_vertex(@builtin(vertex_index) i: u32) -> Whole {
    let p = vec2(f32(i & 1u) * 4. - 1., f32(i >> 1u) * 4. - 1.);
    let way = look.forward.xyz + look.right.xyz * p.x * look.right.w + look.up.xyz * p.y * look.position.w;
    return Whole(vec4(p, 0., 1.), way);
}
fn hit(way: vec3<f32>) -> f32 {
    let eye = look.position.xyz;
    let ends = look_along(eye, way);
    var t = ends.x;
    let end = ends.y;
    for (var i = 0u; i < 90u && t < end; i++) {
        let d = solid(eye + way * t);
        if d < t * 0.0007 {
            return t;
        }
        t += max(d * 0.75, t * 0.0005);
    }
    return -1.;
}
struct Drawn {
    @location(0) light: vec4<f32>,
    @builtin(frag_depth) depth: f32,
}
@fragment
fn rock_fragment(in: Whole) -> Drawn {
    let way = normalize(in.way);
    let t = hit(way);
    if t < 0. {
        discard;
    }
    let p = look.position.xyz + way * t;
    let e = max(rock.grain * 0.02, t * 0.001);
    let k = vec2(1., -1.);
    let s = array(solid(p + k.xyy * e), solid(p + k.yyx * e), solid(p + k.yxy * e), solid(p + k.xxx * e));
    let smooth_ = normalize(k.xyy * s[0] + k.yyx * s[1] + k.yxy * s[2] + k.xxx * s[3]);
    // What is too small for its shape only turns the light.
    let g = max(rock.grain * 0.008, t * 0.0008);
    let here = fine(p);
    let slope = vec3(fine(p + vec3(g, 0., 0.)), fine(p + vec3(0., g, 0.)), fine(p + vec3(0., 0., g))) - here;
    let n = normalize(smooth_ - (slope - smooth_ * dot(slope, smooth_)) / g * rock.grain * 0.05);
    // How free it lies.
    var free = 1.;
    for (var i = 1; i < 4; i++) {
        let far = rock.grain * 0.14 * f32(i * i);
        free -= clamp(far - solid(p + smooth_ * far), 0., far) / far * 0.36;
    }
    free = clamp(free, 0.05, 1.);
    var sunny = max(dot(n, look.sun), 0.);
    if sunny > 0. {
        _ = look_along(p, look.sun);
        var far = rock.grain * 0.08;
        for (var i = 0u; i < 20u && far < rock.grain * 12. && sunny > 0.01; i++) {
            // Folds shade only what is right beside them.
            let to = p + smooth_ * e * 2. + look.sun * far;
            var d: f32;
            if i < 6u {
                d = solid(to);
            } else {
                d = plain(to) + rock.grain * 0.1;
            }
            sunny = min(sunny, max(sunny * clamp(10. * d / far, 0., 1.), 0.));
            far += clamp(d, rock.grain * 0.05, rock.grain);
        }
        let to = p + smooth_ * look.cell - look.sun_middle.xyz;
        let at = vec2(dot(to, look.sun_right.xyz), -dot(to, look.sun_up.xyz)) * look.sun_right.w;
        if all(abs(at) < vec2(0.98)) {
            let spot = vec2<i32>((at * 0.5 + 0.5) * f32(textureDimensions(shade).x));
            let height = dot(to, look.sun) * look.sun_right.w * 0.5 + 0.5;
            var sum = 0.;
            for (var i = 0; i < 9; i++) {
                sum += f32(textureLoad(shade, spot + (vec2(i % 3, i / 3) - 1) * 2, 0) <= height);
            }
            sunny *= sum / 9.;
        }
    }
    let half_way = normalize(look.sun - way);
    let glint = (pow(max(dot(n, half_way), 0.), 40.) * 0.45 + pow(max(dot(n, half_way), 0.), 9.) * 0.08) * sign(sunny) * min(sunny * 3., 1.);
    let rim = 0.03 + 0.25 * pow(1. - clamp(-dot(n, way), 0., 1.), 5.);
    let above = look.sky_color.rgb * (1.4 + reflect(way, n).y) * free;
    let own = vec3(0.034, 0.031, 0.03) * (0.6 + here);
    let glow = (lit_by(p, n, rock.lava, false) + lit_by(p, n, rock.fire, true) * 5.) * (0.15 + 0.85 * free * free) * 0.9;
    let light = own * (look.sun_color.rgb * sunny + look.sky_color.rgb * (1.6 + n.y * 0.8) * free)
        + look.sun_color.rgb * glint + above * rim + glow * (own * 2.5 + 0.03);
    let depth = look.forward.w * 1e-3 / max(dot(way * t, look.forward.xyz), 1e-6);
    return Drawn(vec4(light, 1.), depth);
}
// Where it hides what is behind it.
@fragment
fn rock_hidden(in: Whole) -> @location(0) vec4<f32> {
    let t = hit(normalize(in.way));
    if t < 0. {
        discard;
    }
    let near = 1. / t;
    return vec4(near, near, near, 1.);
}
