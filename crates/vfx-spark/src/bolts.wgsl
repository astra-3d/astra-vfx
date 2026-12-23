// Lightning as a formula. Any point of a bolt can be asked for alone: it lies on a straight
// line and is pushed off it by a sum of zigzags, each half as long as the one before. A fork
// starts at a point of the bolt and is such a line itself, and so is a twig on a fork.
// Nothing depends on a neighbour, so all pieces are made at once.
struct Head {
    // Pieces kept for each strike, and how many strikes there are.
    pieces: u32,
    strikes: u32,
}
struct Strike {
    aim: vec4f,
    seed: u32,
    age: f32,
    life: f32,
    jagged: f32,
    width: f32,
    forks: u32,
    // The place in the list of where it begins. Then comes what it strikes, then colliders.
    body: u32,
    bodies: u32,
}
struct Piece {
    a: vec3<f32>,
    width: f32,
    b: vec3<f32>,
    // Where in the gradient, and how bright.
    glow: u32,
}
@group(0) @binding(0) var<uniform> head: Head;
@group(0) @binding(1) var<storage, read_write> pieces: array<Piece>;
@group(0) @binding(2) var<storage, read> strikes: array<Strike>;
@group(0) @binding(3) var<storage, read> bodies: array<Body>;

// These are in bolts.rs too.
const MAIN = 256u;
const FORK = 64u;
const TWIGS = 4u;
const TWIG = 16u;

fn random(seed: u32, which: u32) -> f32 {
    return f32(mix_bits(seed ^ mix_bits(which * 0x9e3779b9u + 0x51ed27u)) >> 8u) / 16777216.;
}

struct Limb {
    from_: vec3<f32>,
    way: vec3<f32>,
    long: f32,
    seed: u32,
    zigzags: u32,
}
struct Sides {
    u: vec3<f32>,
    v: vec3<f32>,
}
fn sides(way: vec3<f32>) -> Sides {
    let other = select(vec3(0., 1., 0.), vec3(1., 0., 0.), abs(way.y) > 0.9);
    let u = normalize(cross(way, other));
    return Sides(u, cross(way, u));
}
// How far a corner of a zigzag is off. Both ends stay where they are.
fn corner(seed: u32, i: u32, all: u32) -> vec2<f32> {
    if i == 0u || i >= all {
        return vec2(0.);
    }
    let n = (all + i) * 2u;
    return vec2(random(seed, n), random(seed, n + 1u)) * 2. - 1.;
}
fn point(l: Limb, t: f32, jagged: f32) -> vec3<f32> {
    var off = vec2(0.);
    var size = 0.3 * jagged * l.long;
    for (var k = 1u; k <= min(8u, l.zigzags); k++) {
        let all = 1u << k;
        let x = t * f32(all);
        let i = min(u32(x), all - 1u);
        off += mix(corner(l.seed, i, all), corner(l.seed, i + 1u, all), x - f32(i)) * size;
        size *= 0.56;
    }
    let s = sides(l.way);
    return l.from_ + l.way * (l.long * t) + s.u * off.x + s.v * off.y;
}
// A limb that leaves another one, by a share of its length and an angle.
fn leaving(l: Limb, at: f32, seed: u32, long: f32, jagged: f32, zigzags: u32) -> Limb {
    let s = sides(l.way);
    let c = circle(random(seed, 0u));
    let bend = mix(0.3, 0.95, random(seed, 1u));
    let way = l.way * cos(bend) + (s.u * c.x + s.v * c.y) * sin(bend);
    return Limb(point(l, at, jagged), normalize(way), long, seed, zigzags);
}

fn world(b: Body, p: vec3<f32>) -> vec3<f32> {
    return b.place + turned(b.turn, p);
}
fn four(seed: u32, first: u32) -> vec4<f32> {
    return vec4(random(seed, first), random(seed, first + 1u), random(seed, first + 2u),
        random(seed, first + 3u));
}
// From somewhere in the first shape to where the way to the second one is stopped.
fn trunk(s: Strike) -> Limb {
    let from_ = world(bodies[s.body], somewhere(bodies[s.body], false, four(s.seed, 10u)));
    // It likes short ways, so the nearest of a few places wins.
    var to = vec3(0.);
    var near = 1e30;
    for (var i = 0u; i < 4u; i++) {
        let b = bodies[s.body + 1u];
        let p = world(b, somewhere(b, false, four(s.seed, 20u + i * 4u)));
        if distance(p, from_) < near {
            near = distance(p, from_);
            to = p;
        }
    }
    if s.aim.w > 0. {
        to = s.aim.xyz;
        near = distance(to, from_);
    }
    let way = select(vec3(0., -1., 0.), (to - from_) / max(near, 1e-6), near > 1e-6);
    var long = near;
    for (var i = select(1u, 2u, s.aim.w > 0.); i < min(s.bodies, 4096u); i++) {
        let b = bodies[s.body + i];
        if away(b, seen(b, from_)) <= 0. {
            continue;
        }
        var t = 0.;
        for (var k = 0u; k < 64u && t < long; k++) {
            let left = away(b, seen(b, from_ + way * t));
            if left < near * 1e-4 {
                long = t;
                break;
            }
            t += left * 0.9;
        }
    }
    return Limb(from_, way, max(long, 1e-5), s.seed, 8u);
}
fn stopped(s: Strike, p: vec3<f32>) -> bool {
    for (var i = select(1u, 2u, s.aim.w > 0.); i < min(s.bodies, 4096u); i++) {
        let b = bodies[s.body + i];
        if away(b, seen(b, p)) < 0. {
            return true;
        }
    }
    return false;
}

@compute @workgroup_size(64)
fn grow(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= head.pieces || id.y >= head.strikes {
        return;
    }
    let at = id.y * head.pieces + id.x;
    grow_piece(id.y, id.x, at);
}

fn grow_piece(strike: u32, index: u32, at: u32) {
    pieces[at] = Piece(vec3(0.), 0., vec3(0.), 0u);
    let s = strikes[strike];
    var limb = trunk(s);
    let whole = limb.long;
    // Where the limb leaves, as a share of the way of the whole bolt.
    var since = 0.;
    var i = index;
    var all = MAIN;
    var width = 1.;
    var bright = 1.;
    var fades = 2.;
    if i >= MAIN {
        let block = FORK + TWIGS * TWIG;
        let fork = (i - MAIN) / block;
        i = (i - MAIN) % block;
        if fork >= s.forks {
            return;
        }
        let seed = mix_bits(s.seed + fork + 1u);
        since = 0.02 + 0.9 * (f32(fork) + random(seed, 2u)) / f32(s.forks);
        let long = whole * (1. - since * 0.7) * mix(0.12, 0.5, random(seed, 3u));
        limb = leaving(limb, since, seed, long, s.jagged, 6u);
        all = FORK;
        width = 0.5;
        bright = 0.4;
        fades = 4.;
        if i >= FORK {
            let twig = (i - FORK) / TWIG;
            i = (i - FORK) % TWIG;
            let small = mix_bits(seed + twig + 1u);
            let share = 0.05 + 0.85 * (f32(twig) + random(small, 2u)) / f32(TWIGS);
            since += share * limb.long / whole;
            limb = leaving(limb, share, small, long * mix(0.15, 0.45, random(small, 3u)),
                s.jagged, 4u);
            all = TWIG;
            width = 0.3;
            bright = 0.2;
        }
    }
    let t = f32(i) / f32(all);
    // First it feels its way to the end. Only then it flashes, and goes out flickering.
    let feeling = s.life * 0.2;
    let reached = (s.age + 0.008) / max(feeling, 1e-6);
    if since + t * limb.long / whole > reached {
        return;
    }
    let a = point(limb, t, s.jagged);
    let b = point(limb, f32(i + 1u) / f32(all), s.jagged);
    if all != MAIN && (stopped(s, a) || stopped(s, b)) {
        return;
    }
    let left = 1. - clamp((s.age - feeling) / max(s.life - feeling, 1e-6), 0., 1.);
    var light = 0.2 * bright;
    if reached >= 1. {
        let flicker = random(s.seed, 100u + u32((1. - left) * 7.));
        light = bright * pow(left, fades) * select(mix(0.3, 1., flicker), 1., left > 0.85);
    }
    // Limbs get thinner to their ends, the bolt itself does not.
    let thin = select(1. - 0.8 * t, 1., all == MAIN);
    pieces[at] = Piece(a, s.width * width * thin, b, pack2x16float(vec2(left, light)));
}
