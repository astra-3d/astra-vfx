// What comes in, what burns, and what pushes.
@group(0) @binding(0) var<uniform> step_: Step;
@group(0) @binding(2) var<storage, read> map: array<u32>;
@group(0) @binding(3) var<storage, read> places: array<u32>;
@group(0) @binding(6) var<storage, read_write> flow: array<vec2<u32>>;
@group(0) @binding(7) var<storage, read_write> matter: array<vec2<u32>>;
@group(0) @binding(11) var<storage, read_write> sides: array<f32>;
// Those in the way come first.
@group(0) @binding(13) var<storage, read> bodies: array<Body>;
@group(0) @binding(14) var<storage, read> feeds: array<Feed>;
@group(0) @binding(15) var<storage, read> forces: array<Force>;

fn matter_in(at: u32) -> vec4<f32> {
    let m = matter[at];
    return vec4(unpack2x16float(m.x), unpack2x16float(m.y));
}
fn chance(c: vec3<i32>, which: u32) -> f32 {
    let n = u32(c.x) * 0x9e3779b1u + u32(c.y) * 0x85ebca77u + u32(c.z) * 0xc2b2ae3du;
    return f32(mix_bits(n ^ mix_bits(which + step_.seed)) >> 8u) / 16777216.;
}
// Smooth and random, from 0 to 1, with bumps of size 1.
fn bumps(p: vec3<f32>, which: u32) -> f32 {
    let c = vec3<i32>(floor(p));
    let f = p - floor(p);
    let s = f * f * (3. - 2. * f);
    var sum = 0.;
    for (var i = 0u; i < 8u; i++) {
        let k = vec3<i32>(vec3(i & 1u, (i >> 1u) & 1u, i >> 2u));
        let w = select(1. - s, s, k == vec3(1));
        sum += chance(c + k, which) * w.x * w.y * w.z;
    }
    return sum;
}
// Hot gas is never evenly hot, and what is hotter overtakes the rest and rolls up. The bumps
// rise with it, large ones quickly and small ones slowly, so that they do not stand still.
fn uneven(p: vec3<f32>) -> vec3<f32> {
    let fast = sqrt(abs(step_.rise)) * step_.time;
    var sum = vec3(0.);
    var size = step_.cell * 16.;
    var part = 1.;
    for (var k = 0u; k < 2u; k++) {
        // Longer than wide, as all that rises is drawn out.
        let at = (p - vec3(0., fast * (1.6 - 0.6 * f32(k)), 0.)) / size * vec3(1., 0.5, 1.);
        sum += (vec3(bumps(at, 5u + k), bumps(at + 17.3, 5u + k), bumps(at + 41.7, 5u + k)) - 0.5) * part;
        size *= 0.45;
        part *= 0.8;
    }
    return sum * vec3(4., 3., 4.);
}
// How much of a cell a source fills in this step, and how full it can get, from 0 to 1. It is
// never even, or a cloud would be a disk and a flame a ball of glass.
fn filled(feed: Feed, b: Body, seen_: vec3<f32>) -> vec2<f32> {
    var far = away(b, seen_) / step_.cell;
    if feed.skin == 1u {
        far = abs(far) - 1.;
    }
    if far > 0.5 {
        return vec2(0.);
    }
    let size = max(min(b.half.x, min(b.half.y, b.half.z)) * 0.8, step_.cell * 2.);
    // Fire flickers, but a cloud keeps its gaps.
    let flicker = min(feed.heat + abs(feed.speed), 1.) * 0.7;
    let at = seen_ / size - vec3(0., step_.time * flicker, 0.);
    let bump = bumps(at, 1u) * 0.5 + bumps(at * 2.3, 2u) * 0.3 + bumps(at * 5.1, 3u) * 0.2;
    // Bumps also eat into the shape from its skin.
    far += clamp(1.5 - bump * 2., 0., 1.) * size * 1.2 / step_.cell;
    let inside = clamp(0.5 - far, 0., 1.);
    let full = clamp(bump * 3. - 0.8, 0., 1.);
    return vec2(inside * (1. - exp(-feed.amount * step_.dt * 12.)), full);
}

@compute @workgroup_size(256)
fn feed(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    let c = block_at(places[at >> 9u]) * 8 + cell_of(at);
    let p = step_.origin + (vec3<f32>(c) + 0.5) * step_.cell;
    var m = max(matter_in(at), vec4(0.));
    m = m * exp(-vec4(step_.fade, step_.cool, 0., 4.) * step_.dt);
    // A little is lost however much there is, so that smoke has an end and does not become an
    // ever larger and thinner veil that costs as much as all the rest.
    m.x = max(m.x - 0.02 * step_.dt, 0.);
    for (var k = 0u; k < step_.feeds; k++) {
        let f = feeds[k];
        // Fuel cannot be seen. Smoke comes when it burns.
        let full = vec3(max(1. - f.fuel, 0.), f.heat, f.fuel);
        for (var j = 0u; j < f.bodies && f.amount > 0.; j++) {
            let b = bodies[f.body + j];
            let part = filled(f, b, seen(b, p));
            m = vec4(mix(m.xyz, max(m.xyz, full * part.y), part.x), m.w);
        }
    }
    // Nothing burns that is cold, and where fuel is dense there is no air for it. So it burns
    // on its skin and is eaten from there, which makes a flame narrow at its end.
    let air = mix(exp(-3. * m.z), 1., step_.air);
    let burnt = m.z * (1. - exp(-step_.burn * air * step_.dt)) * smoothstep(0.05, 0.3, m.y);
    m += vec4(step_.soot, 1., -1., 2.5) * burnt;
    // What is hot loses far more by shining than what is warm.
    m.y /= pow(1. + 0.12 * m.y * m.y * m.y * step_.dt, 1. / 3.);
    var solid = 1e9;
    for (var k = 0u; k < step_.colliders; k++) {
        solid = min(solid, away(bodies[k], seen(bodies[k], p)));
    }
    if solid < -step_.cell {
        m = vec4(0.);
    }
    // How much the cell expands in a second, which the pressure makes true.
    sides[at] = burnt / step_.dt * step_.spread * 0.2;
    matter[at] = vec2(pack2x16float(m.xy), pack2x16float(m.zw));
}

@compute @workgroup_size(256)
fn push_(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    let c = block_at(places[at >> 9u]) * 8 + cell_of(at);
    let p = step_.origin + (vec3<f32>(c) + 0.5) * step_.cell;
    var v = vec3(unpack2x16float(flow[at].x), unpack2x16float(flow[at].y).x);
    let m = matter_in(at);
    // Forces move matter, and the air only with it.
    let there = clamp((m.x + m.y + m.z) * 2., 0., 1.);
    var slow = 0.;
    if there > 0. {
        for (var k = 0u; k < step_.forces; k++) {
            let f = forces[k];
            if works(f, p) {
                if f.kind == SLOW {
                    slow += f.strength;
                } else {
                    v += push(f, p, step_.time) * step_.dt * there;
                }
            }
        }
    }
    var heat = m.y;
    let below = c - vec3(0, 1, 0);
    if below.y >= 0 {
        let id = map[block_number(below >> vec3(3u))];
        if id != 0u {
            heat = (heat + matter_in((id - 1u) * 512u + in_block(below)).y) * 0.5;
        }
    }
    let up = heat * step_.rise * step_.dt * 5.;
    v.y += up;
    if step_.flicker > 0. && heat > 0.1 {
        v += uneven(p) * up * step_.flicker;
    }
    for (var k = 0u; k < step_.feeds; k++) {
        let f = feeds[k];
        for (var j = 0u; j < f.bodies && f.amount > 0. && f.speed != 0.; j++) {
            let b = bodies[f.body + j];
            let at_ = seen(b, p);
            let part = filled(f, b, at_);
            if part.x > 0. {
                v = mix(v, turned(b.turn, outwards(b, at_)) * f.speed * part.y, part.x);
            }
        }
    }
    v *= exp(-slow * step_.dt);
    flow[at] = vec2(pack2x16float(v.xy), pack2x16float(vec2(v.z, 0.)));
}
