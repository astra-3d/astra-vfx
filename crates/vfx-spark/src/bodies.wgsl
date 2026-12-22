// Shapes: how far away they are, and random places in them. Distances are exact for boxes and
// round shapes; where sizes differ they are first-order estimates, which are right at the skin.
struct Body {
    place: vec3<f32>,
    form: u32,
    half: vec3<f32>,
    turn: vec4<f32>,
}
const BALL = 0u;
const BOX = 1u;
const CYLINDER = 2u;
const CONE = 3u;
const CAPSULE = 4u;
const RING = 5u;

fn turned(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    return v + 2. * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}
fn egg(p: vec3<f32>, r: vec3<f32>) -> f32 {
    let f = length(p / r);
    let slope = length(p / (r * r));
    return select(-min(r.x, min(r.y, r.z)), f * (f - 1.) / max(slope, 1e-12), f > 1e-6);
}
// Inside of both.
fn both(a: f32, b: f32) -> f32 {
    return length(max(vec2(a, b), vec2(0.))) + min(max(a, b), 0.);
}
fn round_part(b: Body) -> f32 {
    return min(b.half.y, (b.half.x + b.half.z) * 0.5);
}
fn thick_part(b: Body) -> f32 {
    return min(b.half.y, min(b.half.x, b.half.z) * 0.5);
}

// Below zero inside. For a place as the body sees it.
fn away(b: Body, p: vec3<f32>) -> f32 {
    let h = b.half;
    let flat_ = vec3(p.x, 0., p.z);
    let wide = vec3(h.x, 1., h.z);
    switch b.form {
        case BOX: {
            let q = abs(p) - h;
            return length(max(q, vec3(0.))) + min(max(q.x, max(q.y, q.z)), 0.);
        }
        case CYLINDER: {
            return both(egg(flat_, wide), abs(p.y) - h.y);
        }
        case CONE: {
            let f = length(p.xz / h.xz);
            let side = f - (h.y - p.y) / (2. * h.y);
            let slope = length(p.xz / (h.xz * h.xz)) / max(f, 1e-6);
            return max(side / length(vec2(slope, 0.5 / h.y)), -h.y - p.y);
        }
        case CAPSULE: {
            let cap = round_part(b);
            let straight = h.y - cap;
            return egg(p - vec3(0., clamp(p.y, -straight, straight), 0.), vec3(h.x, cap, h.z));
        }
        case RING: {
            let t = thick_part(b);
            let middle = egg(flat_, vec3(h.x - t, 1., h.z - t));
            return egg(vec3(middle, p.y, 0.), vec3(t, h.y, 1.));
        }
        default: {
            return egg(p, h);
        }
    }
}
fn seen(b: Body, p: vec3<f32>) -> vec3<f32> {
    return turned(vec4(-b.turn.xyz, b.turn.w), p - b.place);
}
fn outwards(b: Body, p: vec3<f32>) -> vec3<f32> {
    let e = max(max(b.half.x, max(b.half.y, b.half.z)) * 1e-3, 1e-5);
    let n = vec3(
        away(b, p + vec3(e, 0., 0.)) - away(b, p - vec3(e, 0., 0.)),
        away(b, p + vec3(0., e, 0.)) - away(b, p - vec3(0., e, 0.)),
        away(b, p + vec3(0., 0., e)) - away(b, p - vec3(0., 0., e)),
    );
    let l = length(n);
    return select(vec3(0., 1., 0.), n / max(l, 1e-20), l > 1e-9);
}

const TAU = 6.2831853;
fn circle(turn: f32) -> vec2<f32> {
    return vec2(cos(turn * TAU), sin(turn * TAU));
}
// A random place inside, or on the skin, from four random numbers.
fn somewhere(b: Body, skin: bool, r: vec4<f32>) -> vec3<f32> {
    let h = b.half;
    let c = circle(r.x);
    // On a ball of size 1.
    let up = r.y * 2. - 1.;
    let ball = vec3(c.x * sqrt(1. - up * up), up, c.y * sqrt(1. - up * up));
    let deep = select(pow(r.z, 1. / 3.), 1., skin);
    let radius = (h.x + h.z) * 0.5;
    switch b.form {
        case BOX: {
            var p = r.xyz * 2. - 1.;
            if skin {
                let area = vec3(h.y * h.z, h.x * h.z, h.x * h.y);
                let pick = r.w * (area.x + area.y + area.z) * 2.;
                let side = select(-1., 1., fract(r.w * 4099.) < 0.5);
                if pick < area.x * 2. {
                    p.x = side;
                } else if pick < (area.x + area.y) * 2. {
                    p.y = side;
                } else {
                    p.z = side;
                }
            }
            return p * h;
        }
        case CYLINDER: {
            let y = r.y * 2. - 1.;
            if skin && r.w * (2. * h.y + radius) < 2. * h.y {
                return vec3(c.x, y, c.y) * h;
            }
            let end = select(y, sign(y), skin);
            return vec3(c.x * sqrt(r.z), end, c.y * sqrt(r.z)) * h;
        }
        case CONE: {
            let slant = length(vec2(radius, 2. * h.y));
            if skin && r.w * (slant + radius) < radius {
                return vec3(c.x * sqrt(r.z), -1., c.y * sqrt(r.z)) * h;
            }
            // From the tip.
            let k = select(pow(r.y, 1. / 3.), sqrt(r.y), skin);
            let out = select(sqrt(r.z), 1., skin) * k;
            return vec3(c.x * out, 1. - 2. * k, c.y * out) * h;
        }
        case CAPSULE: {
            let cap = round_part(b);
            let straight = h.y - cap;
            // Shares of the volume, or of the skin.
            let ends = select(cap * 4. / 3., cap * 2., skin);
            if r.w * (ends + 2. * straight) < 2. * straight {
                let out = select(sqrt(r.z), 1., skin);
                return vec3(c.x * out * h.x, (r.y * 2. - 1.) * straight, c.y * out * h.z);
            }
            let p = ball * deep * vec3(h.x, cap, h.z);
            return p + vec3(0., straight * select(-1., 1., p.y > 0.), 0.);
        }
        case RING: {
            let t = thick_part(b);
            let tube = circle(r.y) * select(sqrt(r.z), 1., skin);
            let out = vec2(h.x - t, h.z - t) + tube.x * t;
            return vec3(c.x * out.x, tube.y * h.y, c.y * out.y);
        }
        default: {
            return ball * deep * h;
        }
    }
}

// A number that looks random, another one for each.
fn mix_bits(x: u32) -> u32 {
    var v = (x ^ (x >> 16u)) * 0x045d9f3bu;
    v = (v ^ (v >> 15u)) * 0x2c1b3c6du;
    return v ^ (v >> 16u);
}
