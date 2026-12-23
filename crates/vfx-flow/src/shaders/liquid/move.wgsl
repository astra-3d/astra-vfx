// Drops take their speed from the faces around them and go on.
@group(0) @binding(0) var<uniform> step_: Step;
@group(0) @binding(2) var<storage, read> map: array<u32>;
@group(0) @binding(4) var<storage, read_write> drops: array<Drop>;
@group(0) @binding(5) var<storage, read> before: array<vec2<u32>>;
@group(0) @binding(6) var<storage, read> flow: array<vec2<u32>>;
@group(0) @binding(8) var<storage, read> count: array<u32>;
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
    let paint = unpack2x16float(d.b).y;
    drops[id.x] = Drop(p.x, p.y, p.z, pack2x16float(v.xy), pack2x16float(vec2(v.z, paint)));
}
