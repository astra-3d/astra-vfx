// Foam, after `move.wgsl`, whose way through the flow it takes too. Ihmsen and others 2012 say
// where air is trapped: where liquid runs into liquid. Here cells are asked for that and not
// drops, a quarter of them in each step.
//
// It lies in a ring: a new one takes the place of the oldest. In metres, as sparks.
struct Fleck {
    place: vec3<f32>,
    age: f32,
    speed: vec3<f32>,
    // 0 where there is none.
    life: f32,
}
@group(0) @binding(1) var<storage, read_write> foam: array<Fleck>;
@group(0) @binding(3) var<storage, read> places: array<u32>;
@group(0) @binding(7) var<storage, read> cells: array<u32>;
@group(0) @binding(9) var<storage, read> skin: array<u32>;
// The roots of red, green and blue of the paint where it came up, and a number by chance.
@group(0) @binding(10) var<storage, read_write> tints: array<u32>;
@group(0) @binding(11) var<storage, read_write> next_: atomic<u32>;
@group(0) @binding(12) var<storage, read> paint: array<u32>;

const FLECKS = 1u << 16u;
// How many come up in a second in a cell where as much air is trapped as can be.
const RATE = 40.;
// Speeds at which liquid has to run into liquid for the first and for the most foam, in m/s.
const FIRST = 0.5;
const MOST = 3.;
// How fast bubbles rise, in m/s.
const RISE = 0.6;

// Which way the surface is, and how far, in cells.
fn skin_near(p: vec3<f32>) -> vec4<f32> {
    let q = p - 0.5;
    let c = vec3<i32>(floor(q));
    let f = q - floor(q);
    var v = array<f32, 8>();
    for (var i = 0u; i < 8u; i++) {
        let at = spot(c + vec3<i32>(vec3(i & 1u, (i >> 1u) & 1u, i >> 2u)));
        v[i] = 1.5;
        if at != NONE {
            v[i] = unpack2x16float(skin[at]).x;
        }
    }
    let low = vec4(v[0], v[2], v[4], v[6]);
    let high = vec4(v[1], v[3], v[5], v[7]);
    let along = mix(high.xz - low.xz, high.yw - low.yw, f.y);
    let x = mix(low, high, f.x);
    let up = x.yw - x.xz;
    let y = mix(x.xz, x.yw, f.y);
    let n = vec3(mix(along.x, along.y, f.z), mix(up.x, up.y, f.z), y.y - y.x);
    return vec4(n / max(length(n), 1e-6), mix(y.x, y.y, f.z));
}
@compute @workgroup_size(64)
fn drift(@builtin(global_invocation_id) id: vec3<u32>) {
    var s = foam[id.x];
    if s.age >= s.life {
        return;
    }
    let scale = step_.dt / step_.cell;
    var p = (s.place - step_.origin) / step_.cell;
    let far = skin_near(p).w;
    var fall = vec3(0.);
    for (var k = 0u; k < step_.forces; k++) {
        let f = forces[k];
        if f.kind != SLOW && works(f, s.place) {
            fall += push(f, s.place, step_.time);
        }
    }
    let is_free = far > 0.7;
    if is_free {
        // In the air it falls, and does not last.
        s.speed += fall * step_.dt;
        s.age += step_.dt * 2.;
    } else {
        let here = flow_at(p, false);
        let there = flow_at(p + clamp(here.v * scale * 0.5, vec3(-6.), vec3(6.)), false);
        s.speed = select(select(s.speed, here.v, here.is_known), there.v, there.is_known);
        if far < -0.5 {
            // A bubble rises, and lives on until it is up.
            s.speed -= fall / max(length(fall), 1e-3) * RISE;
        } else {
            s.age += step_.dt;
        }
    }
    p += clamp(s.speed * scale, vec3(-12.), vec3(12.));
    if !is_free {
        // What floats stays on the surface, however that moves.
        let now = skin_near(p);
        if now.w > -0.5 && now.w < 1.2 {
            p -= now.xyz * now.w * 0.5;
        }
    }
    var at = metres(p);
    var is_gone = any(p < vec3(4.)) || any(p > vec3(f32(SPAN) - 4.)) || !all(abs(s.speed) < vec3(1e4));
    for (var k = 0u; k < step_.colliders + step_.drains; k++) {
        let b = bodies[k];
        let q = seen(b, at);
        let d = away(b, q);
        if d < 0. {
            if k >= step_.colliders {
                is_gone = true;
            } else {
                let n = turned(b.turn, outwards(b, q));
                at -= n * d;
                s.speed -= n * min(dot(s.speed, n), 0.);
            }
        }
    }
    s.place = at;
    if is_gone {
        s.life = 0.;
    }
    foam[id.x] = s;
}

fn next_to(at: u32, c: vec3<i32>, d: vec3<i32>) -> u32 {
    let k = (c & vec3(7)) + d;
    if all(k >= vec3(0)) && all(k < vec3(8)) {
        return at + u32(d.x + 8 * d.y + 64 * d.z);
    }
    return spot(c + d);
}
fn mean_speed(at: u32, many: f32) -> vec3<f32> {
    return vec3(
        f32(bitcast<i32>(cells[at * 7u + 2u])),
        f32(bitcast<i32>(cells[at * 7u + 3u])),
        f32(bitcast<i32>(cells[at * 7u + 4u])),
    ) / (4096. * many);
}
fn chance(bits: u32) -> f32 {
    return f32(bits >> 8u) / 16777216.;
}
@compute @workgroup_size(256)
fn froth(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    let many = f32(cells[at * 7u] & 0xffffu);
    if many == 0. || abs(unpack2x16float(skin[at]).x) > 0.6 {
        return;
    }
    let c = block_at(places[at >> 9u]) * 8 + cell_of(at);
    var bits = mix_bits(u32(c.x + SPAN * (c.y + SPAN * c.z)) ^ mix_bits(step_.seed + step_.turn * 977u));
    if (bits & 3u) != 0u {
        return;
    }
    let v = mean_speed(at, many);
    var trapped = 0.;
    for (var n = 0; n < 27; n++) {
        let d = vec3(n % 3, n / 3 % 3, n / 9) - 1;
        let other = next_to(at, c, d);
        if n == 13 || other == NONE {
            continue;
        }
        let there = f32(cells[other * 7u] & 0xffffu);
        if there > 0. {
            // How fast the two run into each other.
            let into = dot(v - mean_speed(other, there), normalize(vec3<f32>(d)));
            trapped = max(trapped, into * min(there / 4., 1.));
        }
    }
    bits = mix_bits(bits + 0x9e3779b9u);
    let wanted = smoothstep(FIRST, MOST, trapped) * RATE * 4. * step_.dt * step_.foam;
    let births = min(u32(wanted + chance(bits)), 8u);
    for (var k = 0u; k < births; k++) {
        var r = array<f32, 4>();
        for (var j = 0u; j < 4u; j++) {
            bits = mix_bits(bits + 0x7f4a7c15u);
            r[j] = chance(bits);
        }
        let slot = atomicAdd(&next_, 1u) & (FLECKS - 1u);
        let place = metres(vec3<f32>(c) + vec3(r[0], r[1], r[2]));
        // Most burst soon, some last.
        foam[slot] = Fleck(place, 0., v, 0.6 + 3.4 * r[3] * r[3]);
        tints[slot] = (paint[at] & 0xffffffu) | (bits << 24u);
    }
}
