// Particles as light: each is a soft streak, all are added up, and what is bright shines
// into its surroundings.
struct Look {
    position: vec4<f32>,
    right: vec4<f32>,
    up: vec4<f32>,
    forward: vec4<f32>,
    size: f32,
    trail: f32,
    first: u32,
    mask: u32,
    variety: f32,
    // Changes with every step.
    moment: u32,
    // Of the path of each: how many places, which is the newest, how many seconds ago that
    // was, and how many lie between two. No places where trails are straight.
    rows: u32,
    newest: u32,
    since: f32,
    apart: f32,
    // Whether only what lies behind liquid is drawn, for the picture that clear liquid bends.
    is_behind: u32,
    gap: u32,
    colors: array<vec4<f32>, 64>,
}
// A straight part of a line.
struct Piece {
    a: vec3<f32>,
    width: f32,
    b: vec3<f32>,
    glow: u32,
}
struct Spark {
    place: vec3<f32>,
    age: f32,
    speed: vec3<f32>,
    life: f32,
}
@group(0) @binding(0) var<uniform> look: Look;
@group(0) @binding(1) var<storage, read> sparks: array<Spark>;
@group(0) @binding(3) var<storage, read> pieces: array<Piece>;
// Where smoke hides what is behind it, as fog.wgsl has it. All 0 where there is none.
@group(0) @binding(4) var hidden: texture_2d<f32>;
// One over the distance to liquid, 0 where there is none. As large as `hidden`, if both are there.
@group(0) @binding(6) var liquid: texture_2d<f32>;

struct Streak {
    @builtin(position) at: vec4<f32>,
    @location(0) @interpolate(flat) light: vec3<f32>,
    // Where the pixel is, seen from the head, in radii: along the streak and across it.
    @location(1) spot: vec2<f32>,
    // The length of the streak in radii.
    @location(2) @interpolate(flat) long: f32,
}

// Right, up and forward from the eye.
fn seen(p: vec3<f32>) -> vec3<f32> {
    let to = p - look.position.xyz;
    return vec3(dot(to, look.right.xyz), dot(to, look.up.xyz), dot(to, look.forward.xyz));
}

// The share of light that comes through the smoke from a place at `at` in the picture.
fn comes_through(place: vec3<f32>, at: vec2<f32>) -> f32 {
    let far = distance(place, look.position.xyz);
    let wet = vec2<f32>(textureDimensions(liquid));
    let there = clamp((at * vec2(0.5, -0.5) + 0.5) * wet, vec2(0.), wet - 1.);
    if (textureLoad(liquid, vec2<i32>(there), 0).x * far > 1.) != (look.is_behind == 1u) {
        return 0.;
    }
    let size = vec2<f32>(textureDimensions(hidden));
    let spot = clamp((at * vec2(0.5, -0.5) + 0.5) * size, vec2(0.), size - 1.);
    let h = textureLoad(hidden, vec2<i32>(spot), 0);
    if h.x == 0. {
        // Hardly any smoke, wherever it is.
        return 1.;
    }
    // One over each distance; where it is not reached, the end comes next.
    var share = 1.;
    share = mix(share, select(1. - h.w, 0.75, h.y > 0.), smoothstep(0.94, 1.02, far * h.x));
    if h.y > 0. {
        share = mix(share, select(1. - h.w, 0.5, h.z > 0.), smoothstep(0.98, 1.02, far * h.y));
    }
    if h.z > 0. {
        share = mix(share, 1. - h.w, smoothstep(0.98, 1.06, far * h.z));
    }
    return share;
}

struct Shine {
    // How bright, and half how thick in pixels.
    light: vec3<f32>,
    radius: f32,
}
// How a particle shines that is so far away.
fn shine(s: Spark, number: u32, far: f32, scale: f32) -> Shine {
    let left = 1. - max(s.age, 0.) / s.life;
    let color = look.colors[u32(clamp(left, 0., 1.) * 63. + 0.5)];
    // What is smaller than a pixel gets darker instead, or it would flicker.
    let real = look.size * weight(number, look.variety) * color.a * 0.5 / far * scale;
    let radius = max(real, 0.75);
    let share = real / radius;
    // They flicker as they burn, the more the closer they are to their end.
    let shake = weight(number ^ (look.moment >> 1u) * 0x2545f491u, 1.) - 0.8;
    let flicker = max(1. + shake * look.variety * (1.2 - left), 0.1);
    // The last ones do not vanish at once.
    return Shine(color.rgb * share * share * min(left * 8., 1.) * flicker * 9., radius);
}

@group(0) @binding(5) var<storage, read> path: array<f32>;
fn place_in(spark: u32, back: u32) -> vec3<f32> {
    let row = (look.newest + look.rows - back) % look.rows;
    let at = (spark * look.rows + row) * 3u;
    return vec3(path[at], path[at + 1u], path[at + 2u]);
}
// One piece of a trail that bends. The first goes from the particle to its newest place.
@vertex
fn path_vertex(@builtin(vertex_index) i: u32, @builtin(instance_index) n: u32) -> Bend {
    let pieces = look.rows - 1u;
    let number = look.first + n / pieces;
    let piece = n % pieces;
    let spark = number & look.mask;
    let s = sparks[spark];
    let nowhere = Bend(vec4(0., 0., 2., 1.), vec3(0.), vec3(0.), 0.);
    if s.age >= s.life {
        return nowhere;
    }
    // Seconds ago, at both ends.
    var begin = 0.;
    var from_ = s.place;
    if piece > 0u {
        begin = look.since + f32(piece - 1u) * look.apart;
        from_ = place_in(spark, piece - 1u);
    }
    let end = look.since + f32(piece) * look.apart;
    var to = place_in(spark, piece);
    let long_ago = min(look.trail, max(s.age, 0.));
    if begin >= long_ago || end <= begin {
        return nowhere;
    }
    // The oldest piece is cut off where the trail ends.
    let share = min((long_ago - begin) / (end - begin), 1.);
    to = mix(from_, to, share);
    let near = look.forward.w * 1e-3;
    var a = seen(from_);
    var b = seen(to);
    if max(a.z, b.z) <= near {
        return nowhere;
    }
    a = cut(a, b, near);
    b = cut(b, a, near);
    let scale = look.up.w / look.position.w;
    let p = a.xy / a.z * scale;
    let q = b.xy / b.z * scale;
    let shine = shine(s, number, (a.z + b.z) * 0.5, scale);
    let back = p - q;
    let far = length(back);
    if far < 1e-3 {
        return nowhere;
    }
    let along = back / far;
    let across = vec2(-along.y, along.x);
    let long = far / shine.radius;
    let spot = vec2(select(2., -long - 2., i >= 2u), f32(i & 1u) * 4. - 2.);
    let at = p + (along * spot.x + across * spot.y) * shine.radius;
    let wide = vec2(look.position.w / look.right.w, 1.);
    let shown = comes_through(s.place, p * wide / look.up.w);
    // It gets darker to its end, and a fast one leaves less light at every place.
    let ago = mix(begin, begin + (end - begin) * share, clamp(-spot.x / max(long, 1e-3), 0., 1.));
    let left = max(1. - ago / look.trail, 0.);
    let whole_ = length(s.speed) * look.trail / a.z * scale / shine.radius;
    let light = shine.light * shown * left * left / (1. + min(whole_, 40.) * 0.12);
    // The very end fades out, and the first begins at once.
    return Bend(vec4(at * wide / look.up.w, 0., 1.), light, vec3(spot, f32(piece)), long);
}
struct Bend {
    @builtin(position) at: vec4<f32>,
    @location(0) light: vec3<f32>,
    @location(1) spot: vec3<f32>,
    @location(2) @interpolate(flat) long: f32,
}
@fragment
fn path_fragment(in: Bend) -> @location(0) vec4<f32> {
    let along = smoothstep(-2., 2., in.spot.x + in.long) - smoothstep(-2., 2., in.spot.x);
    let edge = max(1. - in.spot.y * in.spot.y * 0.25, 0.);
    return vec4(in.light * along * edge * edge * edge, 0.);
}

@vertex
fn streak_vertex(@builtin(vertex_index) i: u32, @builtin(instance_index) n: u32) -> Streak {
    let number = look.first + n;
    let s = sparks[number & look.mask];
    let nowhere = Streak(vec4(0., 0., 2., 1.), vec3(0.), vec2(0.), 0.);
    if s.age >= s.life {
        return nowhere;
    }
    let near = look.forward.w * 1e-3;
    let head = seen(s.place);
    let trail = select(look.trail, 0., look.rows > 0u);
    var tail = seen(s.place - s.speed * min(trail, max(s.age, 0.)));
    if head.z <= near {
        return nowhere;
    }
    if tail.z < near {
        tail = mix(head, tail, (head.z - near) / (head.z - tail.z));
    }
    // In pixels from the middle of the picture.
    let scale = look.up.w / look.position.w;
    let p = head.xy / head.z * scale;
    let q = tail.xy / tail.z * scale;
    let shine = shine(s, number, head.z, scale);
    let radius = shine.radius;
    let back = p - q;
    let far = length(back);
    let along = select(vec2(1., 0.), back / max(far, 1e-6), far > 1e-4);
    let across = vec2(-along.y, along.x);
    let long = far / radius;
    // Light has faded away at two radii.
    let spot = vec2(select(2., -long - 2., i >= 2u), f32(i & 1u) * 4. - 2.);
    let at = p + (along * spot.x + across * spot.y) * radius;
    // Where the trail is drawn on its own, its light is spread over it all the same.
    var spread = long;
    if look.rows > 0u {
        spread = min(length(s.speed) * look.trail / head.z * scale / radius, 40.);
    }
    let light = shine.light / (1. + spread * 0.12);
    let wide = vec2(look.position.w / look.right.w, 1.);
    let shown = light * comes_through(s.place, p * wide / look.up.w);
    return Streak(vec4(at * wide / look.up.w, 0., 1.), shown, spot, long);
}

@fragment
fn streak_fragment(in: Streak) -> @location(0) vec4<f32> {
    let along = clamp(-in.spot.x, 0., in.long);
    let off = in.spot + vec2(along, 0.);
    let edge = max(1. - dot(off, off) * 0.25, 0.);
    // The trail gets darker to its end.
    let left = 1. - along / max(in.long, 1.);
    return vec4(in.light * edge * edge * edge * left * left, 0.);
}

// Where a piece is cut off, so that it does not reach behind the eye.
fn cut(p: vec3<f32>, other: vec3<f32>, near: f32) -> vec3<f32> {
    if p.z >= near {
        return p;
    }
    return mix(other, p, (other.z - near) / (other.z - p.z));
}
@vertex
fn line_vertex(@builtin(vertex_index) i: u32, @builtin(instance_index) n: u32) -> Streak {
    let l = pieces[n];
    let nowhere = Streak(vec4(0., 0., 2., 1.), vec3(0.), vec2(0.), 0.);
    let near = look.forward.w * 1e-3;
    var a = seen(l.a);
    var b = seen(l.b);
    if l.width <= 0. || max(a.z, b.z) <= near {
        return nowhere;
    }
    a = cut(a, b, near);
    b = cut(b, a, near);
    let scale = look.up.w / look.position.w;
    let p = a.xy / a.z * scale;
    let q = b.xy / b.z * scale;
    let glow = unpack2x16float(l.glow);
    let color = look.colors[u32(clamp(glow.x, 0., 1.) * 63. + 0.5)];
    let real = l.width * color.a / (a.z + b.z) * scale;
    let radius = max(real, 0.75);
    let back = p - q;
    let far = length(back);
    let along = select(vec2(1., 0.), back / max(far, 1e-6), far > 1e-4);
    let across = vec2(-along.y, along.x);
    let long = far / radius;
    let spot = vec2(select(2., -long - 2., i >= 2u), f32(i & 1u) * 4. - 2.);
    let at = p + (along * spot.x + across * spot.y) * radius;
    let wide = vec2(look.position.w / look.right.w, 1.);
    let shown = comes_through((l.a + l.b) * 0.5, (p + q) * 0.5 * wide / look.up.w);
    let light = color.rgb * glow.y * real / radius * 24. * shown;
    return Streak(vec4(at * wide / look.up.w, 0., 1.), light, spot, long);
}
// Each end fades in just as the next piece fades out there. So pieces add up to one even line,
// without knots where they meet.
@fragment
fn line_fragment(in: Streak) -> @location(0) vec4<f32> {
    let along = smoothstep(-2., 2., in.spot.x + in.long) - smoothstep(-2., 2., in.spot.x);
    let edge = max(1. - in.spot.y * in.spot.y * 0.25, 0.);
    return vec4(in.light * along * edge * edge * edge, 0.);
}

@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var halo: texture_2d<f32>;
@group(0) @binding(2) var smooth_: sampler;

struct Whole {
    @builtin(position) at: vec4<f32>,
    @location(0) uv: vec2<f32>,
}
@vertex
fn whole_vertex(@builtin(vertex_index) i: u32) -> Whole {
    let uv = vec2(f32(i & 1u) * 2., f32(i >> 1u) * 2.);
    return Whole(vec4(uv.x * 2. - 1., 1. - uv.y * 2., 0., 1.), uv);
}
// Smoke where there is liquid too: only what is before it, or only what is behind.
fn smoke_at(uv: vec2<f32>, is_behind: bool) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(image));
    let q = uv * size - 0.5;
    let c = floor(q);
    let f = q - c;
    var sum = vec4(0.);
    for (var i = 0u; i < 4u; i++) {
        let k = vec2(f32(i & 1u), f32(i >> 1u));
        let at = vec2<i32>(clamp(c + k, vec2(0.), size - 1.));
        if (textureLoad(liquid, at, 0).x > textureLoad(hidden, at, 0).x) == is_behind {
            let w = mix(1. - f, f, k);
            sum += textureLoad(image, at, 0) * w.x * w.y;
        }
    }
    return sum;
}
@fragment
fn smoke_before(in: Whole) -> @location(0) vec4<f32> {
    return smoke_at(in.uv, false);
}
@fragment
fn smoke_behind(in: Whole) -> @location(0) vec4<f32> {
    return smoke_at(in.uv, true);
}
fn four(uv: vec2<f32>, reach: f32) -> vec4<f32> {
    let d = reach / vec2<f32>(textureDimensions(image));
    return (textureSampleLevel(image, smooth_, uv + d, 0.)
        + textureSampleLevel(image, smooth_, uv - d, 0.)
        + textureSampleLevel(image, smooth_, uv + vec2(d.x, -d.y), 0.)
        + textureSampleLevel(image, smooth_, uv + vec2(-d.x, d.y), 0.)) * 0.25;
}
@fragment
fn smaller(in: Whole) -> @location(0) vec4<f32> {
    let here = four(in.uv, 1.);
    // Smoke does not shine, however white it is; fire does.
    let most = max(here.r, max(here.g, here.b));
    return vec4(here.rgb * mix(1., smoothstep(0.5, 1.5, most), min(here.a, 1.)), 0.);
}
@fragment
fn larger(in: Whole) -> @location(0) vec4<f32> {
    return four(in.uv, 0.75);
}
// Liquid covers pixels at its edges in part. Developing half of a light gives far more than half
// of its colour, so edges would look hard. This gives the light that develops to the share.
@fragment
fn edges(in: Whole) -> @location(0) vec4<f32> {
    let here = textureLoad(image, vec2<i32>(in.at.xy), 0);
    if here.a <= 0. || here.a > 0.999 {
        return here;
    }
    let color = min(developed(here.rgb / here.a) * here.a, vec3(0.999));
    let low = color / 12.92;
    let high = pow((color + 0.055) / 1.055, vec3(2.4));
    return vec4(-log(1. - select(high, low, color <= vec3(0.04045))), here.a);
}
// The colour that light looks like.
fn developed(light: vec3<f32>) -> vec3<f32> {
    // Very bright colours turn white, as in a photo.
    let most = max(light.r, max(light.g, light.b));
    let pale = mix(light, vec3(most), 0.35 * most * most / (most * most + 60.));
    let color = 1. - exp(-pale);
    let low = color * 12.92;
    let high = 1.055 * pow(max(color, vec3(1e-6)), vec3(1. / 2.4)) - 0.055;
    return select(high, low, color <= vec3(0.0031308));
}
@fragment
fn develop(in: Whole) -> @location(0) vec4<f32> {
    let here = textureSampleLevel(image, smooth_, in.uv, 0.);
    let shown = developed(here.rgb + textureSampleLevel(halo, smooth_, in.uv, 0.).rgb * 0.08);
    // Light covers what lies behind as far as it is bright, and smoke as far as it is dense.
    return vec4(shown, max(min(here.a, 1.), max(shown.r, max(shown.g, shown.b))));
}
