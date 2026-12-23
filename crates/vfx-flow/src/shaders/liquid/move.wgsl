// Drops take their speed from the faces around them and go on.
@group(0) @binding(0) var<uniform> step_: Step;
@group(0) @binding(2) var<storage, read> map: array<u32>;
@group(0) @binding(4) var<storage, read_write> drops: array<Drop>;
@group(0) @binding(5) var<storage, read> before: array<vec2<u32>>;
@group(0) @binding(6) var<storage, read> flow: array<vec2<u32>>;
@group(0) @binding(8) var<storage, read> count: array<u32>;
@group(0) @binding(9) var<storage, read> warm: array<u32>;
// Those in the way come first, then drains.
@group(0) @binding(13) var<storage, read> bodies: array<Body>;
@group(0) @binding(15) var<storage, read> forces: array<Force>;

const HOPS = 2u;

struct Found {
    v: vec3<f32>,
    // Where it is known.
    is_known: vec3<bool>,
    // How much the step changed it.
    change: vec3<f32>,
}
fn spot(c: vec3<i32>) -> u32 {
    if is_outside(c) {
        return NONE;
    }
    let id = map[block_number(c >> vec3(3u))];
    return select((id - 1u) * 512u + in_block(c), NONE, id == 0u);
}
fn flow_at(p: vec3<f32>, with_change: bool) -> Found {
    var out: Found;
    for (var axis = 0u; axis < 3u; axis++) {
        let q = p - 0.5 + 0.5 * vec3<f32>(axis_of(axis));
        let c = vec3<i32>(floor(q));
        let f = q - floor(q);
        let in_one = all((c & vec3(7)) < vec3(7));
        let first = spot(c);
        var sum = vec4(0.);
        for (var i = 0u; i < 8u; i++) {
            let d = vec3(i & 1u, (i >> 1u) & 1u, i >> 2u);
            var at = first;
            if !in_one {
                at = spot(c + vec3<i32>(d));
            } else if first != NONE {
                at = first + d.x + d.y * 8u + d.z * 64u;
            }
            if at == NONE {
                continue;
            }
            let g = unpacked(flow[at]);
            if how_known(g.known, axis) == 0u {
                continue;
            }
            let s = select(1. - f, f, d == vec3(1u));
            let w = s.x * s.y * s.z;
            sum += vec4(g.v[axis] * w, w, 0., 0.);
            if with_change {
                let old = unpacked(before[at]);
                if how_known(old.known, axis) != 0u {
                    sum += vec4(0., 0., (g.v[axis] - old.v[axis]) * w, w);
                }
            }
        }
        out.is_known[axis] = sum.y > 1e-3;
        out.v[axis] = sum.x / max(sum.y, 1e-3);
        out.change[axis] = sum.z / max(sum.w, 1e-3);
    }
    return out;
}

// How hot a drop is after this step. It shines its heat away as far as it is on the skin, what is
// hot far more, and shares it with those around it.
fn cooled(p: vec3<f32>, melt: vec2<f32>) -> vec2<f32> {
    let heat = melt.x;
    let c = vec3<i32>(floor(p));
    let at = spot(c);
    if at == NONE {
        return vec2(max(heat - step_.cool * step_.dt * heat, 0.), melt.y);
    }
    let many = warm[at * 7u] & 0xffffu;
    var sum = vec2(heat_in(many, warm[at * 7u + 5u]), 1.) * f32(many);
    var free = 0.;
    for (var side = 0u; side < 6u; side++) {
        let other = spot(c + axis_of(side >> 1u) * (i32(side & 1u) * 2 - 1));
        var near = 0u;
        if other != NONE {
            near = warm[other * 7u] & 0xffffu;
            sum += vec2(heat_in(near, warm[other * 7u + 5u]), 1.) * f32(near);
        }
        // Drops on the side of the cell where it is open are more on the skin.
        let q = p[side >> 1u] - floor(p[side >> 1u]);
        let to_it = select(1. - q, q, (side & 1u) == 1u);
        free = max(free, clamp(1. - f32(near) / 4., 0., 1.) * to_it);
    }
    // Where it is deep, heat comes up from below, so the middle of a stream stays open and its
    // thin sides get solid.
    let left = heat - step_.cool * step_.dt * free * heat * (0.3 + 2. * heat * heat);
    return vec2(clamp(mix(left, sum.x / max(sum.y, 1.), 1. - exp(-3. * step_.dt)), 0., 1.), melt.y);
}
@compute @workgroup_size(64)
fn move_(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= count[0] {
        return;
    }
    let d = drops[id.x];
    var p = place_of(d);
    var v = speed_of(d);
    let scale = step_.dt / step_.cell;
    let here = flow_at(p, true);
    if !any(here.is_known) {
        // Spray flies on its own.
        let at = metres(p);
        var slow = 0.;
        for (var k = 0u; k < step_.forces; k++) {
            let f = forces[k];
            if works(f, at) {
                if f.kind == SLOW {
                    slow += f.strength;
                } else {
                    v += push(f, at, step_.time) * step_.dt;
                }
            }
        }
        v *= exp(-slow * step_.dt);
    }
    // Its own speed and what changed keep it lively. The speed of the grid calms it.
    let lively = step_.splash * step_.splash;
    v = select(v, mix(here.v, v + here.change, lively), here.is_known);
    // In two parts through the same flow, as a fast one goes through several cells.
    var at = metres(p);
    for (var part = 0u; part < HOPS; part++) {
        var first = here;
        if part > 0u {
            first = flow_at(p, false);
        }
        let hop = scale / f32(HOPS);
        let on_way = select(v, first.v, first.is_known);
        let half_way = flow_at(p + clamp(on_way * hop * 0.5, vec3(-6.), vec3(6.)), false);
        p += clamp(select(on_way, half_way.v, half_way.is_known) * hop, vec3(-12.), vec3(12.));
        at = metres(p);
        for (var k = 0u; k < step_.colliders; k++) {
            let b = bodies[k];
            let q = seen(b, at);
            let far = away(b, q);
            let into = step_.cell * 0.1 - far;
            if into > 0. {
                let n = turned(b.turn, outwards(b, q));
                at += n * into;
                v -= n * min(dot(v, n), 0.);
            }
            if into > -step_.cell * 0.6 {
                v *= 1. - step_.stick / f32(HOPS);
            }
        }
        p = (at - step_.origin) / step_.cell;
    }
    var is_gone = any(p < vec3(4.)) || any(p > vec3(f32(SPAN) - 4.)) || !all(abs(v) < vec3(1e4));
    for (var k = 0u; k < step_.drains; k++) {
        let b = bodies[step_.colliders + k];
        is_gone |= away(b, seen(b, at)) < 0.;
    }
    if is_gone {
        p.x = -1.;
    }
    var paint = d.b & 0xffff0000u;
    if step_.is_painted == 2u {
        // By where it is and not by its number, which can be another one each time it is played.
        let place = bitcast<u32>(d.x) ^ mix_bits(bitcast<u32>(d.y) ^ mix_bits(bitcast<u32>(d.z)));
        let chance = f32(mix_bits(place ^ mix_bits(step_.turn)) >> 8u) / 16777216.;
        paint = melt_in(cooled(place_of(d), melt_of(d)), chance);
    }
    drops[id.x] = Drop(p.x, p.y, p.z, pack2x16float(v.xy), (pack2x16float(vec2(v.z, 0.)) & 0xffffu) | paint);
}
