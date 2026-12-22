struct Step {
    time: f32,
    dt: f32,
    seed: u32,
    // Number n is at n & mask.
    mask: u32,
    // The oldest that may live, and how many there are with the new ones.
    first: u32,
    count: u32,
    // How many of them start now.
    fresh: u32,
    colliders: u32,
    forces: u32,
    sources: u32,
    life: f32,
    bounce: f32,
    variety: f32,
}
struct Spark {
    place: vec3<f32>,
    age: f32,
    speed: vec3<f32>,
    life: f32,
}
struct Source {
    // Among the new ones, those before this number.
    end: u32,
    body: u32,
    bodies: u32,
    skin: u32,
    speed: f32,
}
@group(0) @binding(0) var<uniform> step_: Step;
@group(0) @binding(1) var<storage, read_write> sparks: array<Spark>;
// Colliders first.
@group(0) @binding(2) var<storage, read> bodies: array<Body>;
@group(0) @binding(3) var<storage, read> sources: array<Source>;
@group(0) @binding(4) var<storage, read> forces: array<Force>;

// From 0 up to but not 1.
fn random(number: u32, which: u32) -> f32 {
    let bits = mix_bits(number ^ mix_bits(which * 0x9e3779b9u + step_.seed));
    return f32(bits >> 8u) / 16777216.;
}

// How much of the speed goes to each side. What bursts does not tear open evenly, so there are
// jets with gaps between them. They stay where they are as long as the seed is the same.
fn jets(way: vec3<f32>) -> f32 {
    let shift = vec3(f32(step_.seed & 255u), f32((step_.seed >> 8u) & 255u), f32(step_.seed >> 24u));
    let p = way * 3.1 + shift;
    let q = p.yzx * 2.3 + shift.zxy;
    let sum = sin(p.x + 1.3 * sin(p.y)) * sin(p.y + 1.1 * sin(p.z)) + sin(p.z + 1.7 * sin(p.x)) * 0.6
        + sin(q.x + sin(q.y)) * sin(q.z) * 0.6;
    return smoothstep(-1.3, 1.5, sum);
}
// Any direction, all equally likely.
fn anywhere(a: f32, b: f32) -> vec3<f32> {
    let y = a * 2. - 1.;
    let flat = sqrt(max(1. - y * y, 0.));
    return vec3(cos(b * 6.2831853) * flat, y, sin(b * 6.2831853) * flat);
}

@compute @workgroup_size(64)
fn start(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= step_.fresh {
        return;
    }
    let number = step_.first + step_.count - step_.fresh + id.x;
    var s = 0u;
    while s + 1u < step_.sources && id.x >= sources[s].end {
        s++;
    }
    let source = sources[s];
    let pick = min(u32(random(number, 0u) * f32(source.bodies)), source.bodies - 1u);
    let body = bodies[source.body + pick];
    let r = vec4(random(number, 1u), random(number, 2u), random(number, 3u), random(number, 4u));
    let p = somewhere(body, source.skin == 1u, r);
    let out = turned(body.turn, outwards(body, p));
    let varied = step_.variety;
    let heavy = weight(number, varied);
    // Slow ones are many, and small ones are blown out faster, but the air soon stops them.
    let r_ = random(number, 7u);
    let fast = mix(1., (0.12 + 1.25 * r_ * sqrt(r_)) * (0.35 + 1.1 * jets(out)), varied);
    let aside = anywhere(random(number, 8u), random(number, 9u)) * varied * 0.35;
    let speed = (out + aside) * source.speed * fast;
    // They start all through the step, not all at its beginning.
    let early = random(number, 5u) * step_.dt;
    // Large ones stay hot for longer. None lives longer than the setting says.
    let short = (0.15 + 0.85 * random(number, 6u)) * mix(0.55, 1., clamp(heavy - 0.3, 0., 1.));
    let life = step_.life * mix(0.75 + 0.25 * random(number, 6u), short, varied);
    let place = body.place + turned(body.turn, p) - speed * early;
    sparks[number & step_.mask] = Spark(place, -early, speed, life);
}

@compute @workgroup_size(64)
fn move_(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= step_.count {
        return;
    }
    let at = (step_.first + id.x) & step_.mask;
    var s = sparks[at];
    if s.age >= s.life {
        return;
    }
    // Air has more hold on small ones.
    let light = 1. / weight(step_.first + id.x, step_.variety);
    var gain = vec3(0.);
    var slow = 0.;
    for (var i = 0u; i < step_.forces; i++) {
        let f = forces[i];
        if works(f, s.place) {
            if f.kind == SLOW {
                slow += f.strength * light;
            } else {
                gain += push(f, s.place, step_.time) * select(1., light, f.kind == SWIRLS);
            }
        }
    }
    s.speed = (s.speed + gain * step_.dt) * exp(-slow * step_.dt);
    s.place += s.speed * step_.dt;
    for (var i = 0u; i < step_.colliders; i++) {
        let b = bodies[i];
        let p = seen(b, s.place);
        let deep = away(b, p);
        if deep < 0. {
            let out = turned(b.turn, outwards(b, p));
            s.place -= out * deep;
            let into = dot(s.speed, out);
            if into < 0. {
                s.speed = (s.speed - 2. * into * out) * step_.bounce;
            }
        }
    }
    s.age += step_.dt;
    sparks[at] = s;
}
