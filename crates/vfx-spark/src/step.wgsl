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
    let speed = turned(body.turn, outwards(body, p)) * source.speed;
    // They start all through the step, not all at its beginning.
    let early = random(number, 5u) * step_.dt;
    let life = step_.life * (0.75 + 0.25 * random(number, 6u));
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
    var gain = vec3(0.);
    var slow = 0.;
    for (var i = 0u; i < step_.forces; i++) {
        let f = forces[i];
        if works(f, s.place) {
            if f.kind == SLOW {
                slow += f.strength;
            } else {
                gain += push(f, s.place, step_.time);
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
