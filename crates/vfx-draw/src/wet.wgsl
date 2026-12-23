// Surfaces of liquids, from the pieces that the solver made.
@group(0) @binding(0) var<uniform> look: Look;
@group(0) @binding(1) var<storage, read> map: array<u32>;
@group(0) @binding(2) var<storage, read> skin: array<u32>;
@group(0) @binding(3) var<storage, read> paint: array<u32>;
@group(0) @binding(4) var<storage, read> places: array<u32>;
@group(0) @binding(8) var<storage, read> pieces: array<u32>;
@group(0) @binding(11) var<storage, read> corners: array<u32>;
@group(0) @binding(12) var<storage, read> slopes: array<u32>;
@group(0) @binding(13) var shade: texture_depth_2d;
@group(0) @binding(9) var behind: texture_2d<f32>;
@group(0) @binding(10) var smooth_: sampler;
@group(0) @binding(14) var glow: texture_2d<f32>;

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
// Which way is out, from how far the eight cells around a place are from the surface.
fn upright(p: vec3<f32>) -> vec3<f32> {
    let q = p - 0.5;
    let c = vec3<i32>(floor(q));
    let f = q - floor(q);
    var v: array<f32, 8>;
    if all((c & vec3(7)) < vec3(7)) {
        let first = cell_at(c);
        if first == NONE {
            return vec3(0., 1., 0.);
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
    // The slope of what lies between them, so one look at the eight is enough.
    let low = vec4(v[0], v[2], v[4], v[6]);
    let high = vec4(v[1], v[3], v[5], v[7]);
    let along = mix(high.xz - low.xz, high.yw - low.yw, f.y);
    let x = mix(low, high, f.x);
    let up = x.yw - x.xz;
    let y = mix(x.xz, x.yw, f.y);
    let n = vec3(mix(along.x, along.y, f.z), mix(up.x, up.y, f.z), y.y - y.x);
    return n / max(length(n), 1e-6);
}
// In the middle of the cell that a place is in, with one look instead of eight.
fn roughly(p: vec3<f32>) -> f32 {
    let at = cell_at(vec3<i32>(floor(p)));
    if at == NONE {
        return FAR;
    }
    return unpack2x16float(skin[at]).x;
}
struct Skin {
    @builtin(position) at: vec4<f32>,
    // In cells from the corner of the space.
    @location(0) p: vec3<f32>,
    @location(1) n: vec3<f32>,
}
struct Corner {
    p: vec3<f32>,
    id: u32,
}
fn axis_of(k: u32) -> vec3<i32> {
    return vec3(i32(k == 0u), i32(k == 1u), i32(k == 2u));
}
// One corner of a piece. Where the block of one is missing, the piece ends at its first corner.
fn corner_of(piece: u32, i: u32) -> Corner {
    let at = piece & 0xffffffu;
    let k = (piece >> 24u) & 3u;
    let n = places[at >> 9u];
    let b = vec3<i32>(vec3(n & 63u, (n >> 6u) & 63u, n >> 12u));
    let c = b * 8 + vec3<i32>(vec3(at & 7u, (at >> 3u) & 7u, (at >> 6u) & 7u));
    // Those that face the lower side go around the other way.
    let turn = select(i, ((i & 1u) << 1u) | (i >> 1u), ((piece >> 26u) & 1u) == 1u);
    var from_ = c - axis_of((k + 1u) % 3u) * i32(turn & 1u) - axis_of((k + 2u) % 3u) * i32(turn >> 1u);
    var id = cell_at(from_);
    if id == NONE {
        from_ = c;
        id = at;
    }
    let w = corners[id];
    let in_ = vec3(f32(w & 1023u), f32((w >> 10u) & 1023u), f32((w >> 20u) & 1023u)) / 1023.;
    return Corner(vec3<f32>(from_) + 0.5 + in_, id);
}
fn slope_of(id: u32) -> vec3<f32> {
    let f = unpack2x16snorm(slopes[id]);
    let z = 1. - abs(f.x) - abs(f.y);
    let over = max(-z, 0.);
    return normalize(vec3(f + select(vec2(over), vec2(-over), f >= vec2(0.)), z));
}
// The share of the sun that comes to a place on the surface, in metres.
fn sun_at(place: vec3<f32>, n: vec3<f32>) -> f32 {
    // Off the surface, and as far again to the sun, or thin sheets would shade themselves.
    let to = place + (n + look.sun) * look.cell - look.sun_middle.xyz;
    let at = vec2(dot(to, look.sun_right.xyz), -dot(to, look.sun_up.xyz)) * look.sun_right.w;
    let height = dot(to, look.sun) * look.sun_right.w * 0.5 + 0.5;
    let spot = (at * 0.5 + 0.5) * f32(textureDimensions(shade).x) - 0.5;
    // Four by four, those at the edge less, so nothing jumps.
    let c = floor(spot);
    let f = spot - c;
    var sum = 0.;
    for (var y = 0; y < 4; y++) {
        for (var x = 0; x < 4; x++) {
            let w = clamp(vec2(2.) - abs(vec2(f32(x), f32(y)) - 1. - f), vec2(0.), vec2(1.));
            sum += w.x * w.y * f32(textureLoad(shade, vec2<i32>(c) + vec2(x, y) - 1, 0) <= height);
        }
    }
    return sum / 9.;
}
// Where in the picture a place is, seen from the eye, in metres. The depth is 1 where the
// picture begins and 0 far away.
fn on_picture(to: vec3<f32>) -> vec4<f32> {
    let ahead = dot(to, look.forward.xyz);
    let x = dot(to, look.right.xyz) / look.right.w;
    let y = dot(to, look.up.xyz) / look.position.w;
    return vec4(x, y, look.forward.w * 1e-3, ahead);
}
@vertex
fn wet_vertex(@builtin(vertex_index) i: u32, @builtin(instance_index) n: u32) -> Skin {
    let c = corner_of(pieces[n], i);
    let up = slope_of(c.id);
    var place = c.p;
    if look.kind == 3u {
        place += up * folds(melt_at(c.p), c.p).height;
    }
    let to = look.origin + place * look.cell - look.position.xyz;
    return Skin(on_picture(to), c.p, up);
}
// The same, seen by the sun. Nearer to it is larger.
@vertex
fn shade_vertex(@builtin(vertex_index) i: u32, @builtin(instance_index) n: u32) -> @builtin(position) vec4<f32> {
    let to = look.origin + corner_of(pieces[n], i).p * look.cell - look.sun_middle.xyz;
    let at = vec3(dot(to, look.sun_right.xyz), dot(to, look.sun_up.xyz), dot(to, look.sun)) * look.sun_right.w;
    return vec4(at.xy, at.z * 0.5 + 0.5, 1.);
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
        // It has left. What it may come to after that is another surface, which the light behind
        // does not show.
        if f >= FAR && far > 2. {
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
// The light of what is so hot. A little hotter is far brighter.
fn shines(heat: f32) -> vec3<f32> {
    let h = clamp(heat, 0., 1.);
    return paints[u32(h * 63. + 0.5)].rgb * h * h * h * h * h * 5.;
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
    // And the light that is there, with how much it covers.
    let light = textureSampleLevel(glow, smooth_, uv, 0.);
    return -log(1. - min(color, vec3(0.98))) * (1. - min(light.a, 1.)) + light.rgb;
}
// How hot it is, and a turn that says when it came out, as its cosine and sine. They are shorter
// where drops from different times are mixed.
fn melt_at(p: vec3<f32>) -> vec3<f32> {
    let q = p - 0.5;
    let c = vec3<i32>(floor(q));
    let f = q - floor(q);
    var sum = vec4(0.);
    for (var i = 0u; i < 8u; i++) {
        let k = vec3<i32>(vec3(i & 1u, (i >> 1u) & 1u, i >> 2u));
        let at = cell_at(c + k);
        if at != NONE {
            let melt = unpack4x8unorm(paint[at]).rgb;
            let s = select(1. - f, f, k == vec3(1));
            sum += vec4(melt, 1.) * s.x * s.y * s.z * select(0., 1., any(melt > vec3(0.)));
        }
    }
    let m = sum.rgb / max(sum.a, 1e-4);
    return vec3(m.x, m.yz * 2. - 1.);
}
// How high the crust lies, in cells, from its folds: large ones across the flow, and on them ones
// that are five times smaller (as Fink and Fletcher 1978 and others found on real lava). Each is
// round above and sharp below.
struct Folds {
    height: f32,
    // From 0 in a crease to 1 on a fold, for the large and the small ones.
    large: f32,
    small: f32,
}
fn folds(melt: vec3<f32>, p: vec3<f32>) -> Folds {
    let clear = min(length(melt.yz), 1.);
    let turn = atan2(melt.z, melt.y);
    let large = mix(0.7, sqrt(0.5 + 0.5 * cos(turn)), clear);
    let small = mix(0.7, sqrt(0.5 + 0.5 * cos(turn * 5. + 1.)) * 0.7 + sqrt(0.5 + 0.5 * cos(turn * 11.)) * 0.3, clear * clear);
    // Only a crust can fold. What is hot is smooth.
    let stiff = smoothstep(1., 0.45, melt.x);
    return Folds((large * 0.9 + small * 0.4 - 0.9) * stiff, large, small);
}
fn lava(p: vec3<f32>, n: vec3<f32>, way: vec3<f32>, mirrored: f32, shadow: f32) -> vec3<f32> {
    let melt = melt_at(p);
    let fold = folds(melt, p);
    let cold = 1. - melt.x;
    // The crust begins on the folds and closes into the creases as it cools.
    let up = fold.large * 0.45 + fold.small * 0.55;
    let crust = smoothstep(0.75, 1.05, up + 0.1 + cold * 2.);
    // How the height changes from pixel to pixel turns the light (after Mikkelsen 2010).
    let right = dpdx(p);
    let down = dpdy(p);
    let side = cross(down, n);
    let other = cross(n, right);
    let size = dot(right, side);
    // Grains of its own, which would slide over what still flows, so only where it has stopped.
    let still = smoothstep(0.5, 0.85, cold);
    let grains = (bumps(p * 0.45) * 0.9 + bumps(p * 1.3) * 0.35 + bumps(p * 3.1) * 0.12) * still;
    let height = fold.height + grains;
    let bend = sign(size) * (dpdx(height) * side + dpdy(height) * other);
    let far = 1. / (1. + dot(right, right) + dot(down, down));
    let rough = normalize(abs(size) * n - bend * far + n * 1e-9);
    // Black glass: it takes nearly all light and shines like something wet.
    let half_way = normalize(look.sun - way);
    let glint = pow(max(dot(rough, half_way), 0.), 40.) * 0.9 * shadow
        + pow(max(dot(rough, half_way), 0.), 8.) * 0.06 * shadow;
    let slope = clamp(-dot(rough, way), 0., 1.);
    let mirror = sky(reflect(way, rough)) * (0.03 + 0.4 * pow(1. - slope, 5.)) * mix(0.3, 1., up) * 0.5;
    let lit = look.sun_color.rgb * max(dot(rough, look.sun), 0.) * shadow
        + look.sky_color.rgb * (1.6 + rough.y * 0.8) * mix(0.3, 1., up);
    let rock = vec3(0.035, 0.031, 0.03) * lit + look.sun_color.rgb * glint + mirror;
    // In the creases it is as hot as below, and the light of it falls on the sides of the folds.
    let shown = shines(melt.x * mix(1., 0.82, up * smoothstep(1., 0.8, melt.x)));
    let beside = shines(melt.x) * 0.06 * (1. - up) * melt.x;
    return rock * crust + mix(shown, beside, crust);
}
@fragment
fn wet_fragment(in: Skin) -> @location(0) vec4<f32> {
    let p = in.p;
    let way = normalize(p - eye_at());
    // Where a sheet is thinner than a cell, both of its sides share corners, and at its rim they
    // look away. There the way that the piece itself faces is nearer to the truth.
    let across = cross(dpdx(p), dpdy(p));
    let own = across * -sign(dot(across, way)) / max(length(across), 1e-9);
    let n = normalize(mix(own, in.n, smoothstep(0.1, 0.5, dot(own, in.n))));
    let slope = clamp(-dot(n, way), 0., 1.);
    let mirrored = 0.02 + 0.98 * pow(1. - slope, 5.);
    let back = reflect(way, n);
    let sunny = dot(n, look.sun);
    var shadow = 0.;
    if sunny > 0. {
        shadow = sun_at(look.origin + p * look.cell, n);
    }
    // What the surface sends back like a mirror, with the sun as a bright spot.
    let half_way = normalize(look.sun - way);
    // Where the surface turns much within a pixel, the spot is as much wider and paler (after
    // Toksvig 2005), or small waves would glitter.
    let turns = dpdx(in.n);
    let turns_too = dpdy(in.n);
    let calm = 1. / (1. + 350. * 0.5 * (dot(turns, turns) + dot(turns_too, turns_too)));
    let spark = pow(max(dot(n, half_way), 0.), 350. * calm) * 60. * calm * shadow;
    // Where there is more liquid in that direction, it is not the sky that is seen.
    let is_free = smoothstep(-0.5, 0.8, roughly(p + back * 2.5));
    let mirror = sky(back) * is_free;
    var light = mirror * mirrored + look.sun_color.rgb * spark * (0.04 + mirrored);

    if look.kind == 3u {
        return vec4(lava(p, n, way, mirrored, shadow), 1.);
    }
    if look.kind == 1u {
        // How much sky a place sees, from how free the space above it is. The space to the eye
        // is free, or it would not be seen.
        let free = clamp(0.35 + 0.65 * max(roughly(p + n * 2.), roughly(p - way * 2.)) / FAR, 0.15, 1.);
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
fn wet_hidden(in: Skin) -> @location(0) vec4<f32> {
    let near = 1. / (distance(in.p, eye_at()) * look.cell);
    // Clear liquid shows what is behind it itself, bent.
    return vec4(near, near, near, 1.);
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
    let nowhere = Ball(vec4(0., 0., -1., 1.), vec2(0.), vec3(0.), 0.);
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
    if look.kind == 3u {
        color = shines(f32((drops[at + 4u] >> 16u) & 2047u) / 2047.);
    }
    if look.kind == 1u {
        color = paints[u32(clamp(unpack2x16float(drops[at + 4u]).y, 0., 1.) * 63. + 0.5)].rgb;
    }
    let share = real / radius;
    let depth = look.forward.w * 1e-3 / far;
    return Ball(vec4((middle + spot * radius) * size, depth, 1.), spot, color, share * share);
}
@fragment
fn ball_fragment(in: Ball) -> @location(0) vec4<f32> {
    let r = dot(in.spot, in.spot);
    if r > 1. {
        discard;
    }
    let n = look.right.xyz * in.spot.x + look.up.xyz * in.spot.y - look.forward.xyz * sqrt(1. - r);
    var light = look.sun_color.rgb * max(dot(n, look.sun) * 0.8 + 0.2, 0.)
        + look.sky_color.rgb * (1.6 + n.y * 0.8);
    if look.kind == 3u {
        light = vec3(1.);
    }
    let covers = in.share * select(0.6, 1., look.kind == 1u || look.kind == 3u);
    return vec4(in.color * light * covers, covers);
}

// Foam: white flecks on the surface, with a little of the paint below them.
struct Fleck {
    place: vec3<f32>,
    age: f32,
    speed: vec3<f32>,
    life: f32,
}
@group(0) @binding(15) var<storage, read> flecks: array<Fleck>;
@group(0) @binding(16) var<storage, read> tints: array<u32>;
@vertex
fn foam_vertex(@builtin(vertex_index) i: u32, @builtin(instance_index) n: u32) -> Ball {
    let s = flecks[n];
    let to = s.place - look.position.xyz;
    let far = dot(to, look.forward.xyz);
    if s.age >= s.life || far < look.forward.w * 1e-3 {
        return Ball(vec4(0., 0., -1., 1.), vec2(0.), vec3(0.), 0.);
    }
    let tint = unpack4x8unorm(tints[n]);
    // They shrink as they burst.
    let left = 1. - s.age / s.life;
    let real = look.cell * (0.12 + 0.2 * tint.a) * min(left * 3., 1.) / far * look.up.w / look.position.w;
    let radius = max(real, 0.7);
    let spot = vec2(f32(i & 1u) * 2. - 1., f32(i >> 1u) * 2. - 1.);
    let size = vec2(look.position.w / look.right.w, 1.) / look.up.w;
    let middle = vec2(dot(to, look.right.xyz), dot(to, look.up.xyz)) / far * look.up.w / look.position.w;
    // Foam sends all colours back, and light goes on from bubble to bubble, so it has no dark side.
    var color = vec3(0.85);
    if look.kind == 1u {
        color = mix(tint.rgb * tint.rgb, color, 0.6);
    }
    // One look for each is enough, as there are many.
    let there = s.place + look.sun * look.cell * 2. - look.sun_middle.xyz;
    let seen_at = vec2(dot(there, look.sun_right.xyz), -dot(there, look.sun_up.xyz)) * look.sun_right.w;
    let shade_at = vec2<i32>((seen_at * 0.5 + 0.5) * f32(textureDimensions(shade).x));
    let height = dot(there, look.sun) * look.sun_right.w * 0.5 + 0.5;
    let sunny = select(0.25, 1., textureLoad(shade, shade_at, 0) <= height);
    let light = look.sun_color.rgb * 0.7 * sunny + look.sky_color.rgb * 2.;
    let share = real / radius;
    // A little nearer than it is, or the surface would hide half of each.
    let depth = look.forward.w * 1e-3 / max(far - look.cell * 0.8, look.forward.w * 1e-3);
    return Ball(vec4((middle + spot * radius) * size, depth, 1.), spot, color * light, share * share);
}
@fragment
fn foam_fragment(in: Ball) -> @location(0) vec4<f32> {
    let r = dot(in.spot, in.spot);
    if r > 1. {
        discard;
    }
    let covers = in.share * 0.85 * (1. - r * r);
    return vec4(in.color * covers, covers);
}
