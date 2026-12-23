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
    splits: f32,
    // Of the gas whose flow takes them along.
    carry: f32,
    size: f32,
    origin: vec3<f32>,
    cell: f32,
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

// Eight numbers in a row are a family. If the first one is to burst, the others fly unseen where
// it flies: they take the same chances, so they need not know of it. When it bursts, each gets
// a push of its own and is seen. So bursting needs no new memory, and nobody has to count.
const FAMILY = 8u;
fn head_of(number: u32) -> u32 {
    return number & ~(FAMILY - 1u);
}
fn bursts(head: u32) -> bool {
    return random(head, 10u) < step_.splits;
}

fn born(index: u32, source_base: u32) -> Spark {
    let number = step_.first + step_.count - step_.fresh + index;
    var s = 0u;
    while s + 1u < step_.sources && index >= sources[source_base + s].end {
        s++;
    }
    let source = sources[source_base + s];
    // Whose chances it takes. The head must have started just now and from the same source.
    let head = head_of(number);
    let behind = number - head;
    var begins = 0u;
    if s > 0u {
        begins = sources[source_base + s - 1u].end;
    }
    let follows = behind != 0u && index >= begins + behind && bursts(head);
    let own = select(number, head, follows);
    let pick = min(u32(random(own, 0u) * f32(source.bodies)), source.bodies - 1u);
    let body = bodies[source.body + pick];
    let r = vec4(random(own, 1u), random(own, 2u), random(own, 3u), random(own, 4u));
    let p = somewhere(body, source.skin == 1u, r);
    let out = turned(body.turn, outwards(body, p));
    let varied = step_.variety;
    let heavy = weight(own, varied);
    // Slow ones are many, and small ones are blown out faster, but the air soon stops them.
    let r_ = random(own, 7u);
    let fast = mix(1., (0.12 + 1.25 * r_ * sqrt(r_)) * (0.35 + 1.1 * jets(out)), varied);
    let aside = anywhere(random(own, 8u), random(own, 9u)) * varied * 0.35;
    let speed = (out + aside) * source.speed * fast;
    // They start all through the step, not all at its beginning.
    let early = random(own, 5u) * step_.dt;
    // Large ones stay hot for longer. None lives longer than the setting says.
    let short = (0.15 + 0.85 * random(own, 6u)) * mix(0.55, 1., clamp(heavy - 0.3, 0., 1.));
    let life = step_.life * mix(0.75 + 0.25 * random(own, 6u), short, varied);
    let place = body.place + turned(body.turn, p) - speed * early;
    return Spark(place, -early, speed, select(life, -life, follows));
}

fn advance(original: Spark, number: u32, air: vec4<f32>, force_base: u32, body_base: u32) -> Spark {
    var s = original;
    if s.age >= abs(s.life) {
        return s;
    }
    let head = head_of(number);
    if s.life < 0. {
        // Somewhere in the middle of the life that it shares.
        if s.age > -s.life * (0.15 + 0.45 * random(head, 11u)) {
            let push_ = length(s.speed) * 0.45 + step_.size * 30.;
            s.speed += anywhere(random(number, 12u), random(number, 13u)) * push_ * (0.4 + random(number, 14u));
            // What is small burns out soon.
            s.life = mix(s.age, -s.life, 0.25 + 0.6 * random(number, 15u));
        }
    }
    // Air has more hold on small ones.
    let light = 1. / weight(select(number, head, s.life < 0.), step_.variety);
    var gain = vec3(0.);
    var slow = 0.;
    for (var i = 0u; i < step_.forces; i++) {
        let f = forces[force_base + i];
        if works(f, s.place) {
            if f.kind == SLOW {
                slow += f.strength * light;
            } else {
                gain += push(f, s.place, step_.time) * select(1., light, f.kind == SWIRLS);
            }
        }
    }
    s.speed = (s.speed + gain * step_.dt) * exp(-slow * step_.dt);
    s.speed = mix(s.speed, air.xyz, (1. - exp(-step_.carry * light * step_.dt)) * air.w);
    s.place += s.speed * step_.dt;
    for (var i = 0u; i < step_.colliders; i++) {
        let b = bodies[body_base + i];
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
    return s;
}
