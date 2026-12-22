// Forces on things that fly, after the shapes. Who uses it has a list of shapes `bodies`.
struct Force {
    a: vec3<f32>,
    strength: f32,
    b: vec3<f32>,
    reach: f32,
    kind: u32,
    body: u32,
    bodies: u32,
    seed: u32,
}
// It has no direction, but slows down with its strength as a rate.
const SLOW = 4u;
const SWIRLS = 3u;

// Whether a force works at a place.
fn works(f: Force, p: vec3<f32>) -> bool {
    var inside = f.bodies == 0u;
    for (var k = 0u; k < f.bodies && !inside; k++) {
        let b = bodies[f.body + k];
        inside = away(b, seen(b, p)) <= 0.;
    }
    return inside;
}

// Swirls out of waves whose push is across their direction, which neither gather nor
// scatter. Each size bends the next smaller one, so the waves do not show.
fn swirls(at: vec3<f32>, f: Force, time: f32) -> vec3<f32> {
    var ways = array(
        vec3(0.82, 0.31, -0.48), vec3(-0.36, 0.77, 0.53), vec3(0.45, -0.52, 0.73),
        vec3(-0.71, -0.28, 0.65), vec3(0.19, 0.93, -0.32), vec3(0.66, -0.67, -0.34),
        vec3(0.29, 0.41, 0.87), vec3(-0.91, 0.38, -0.15), vec3(0.08, -0.79, 0.61),
    );
    let shift = vec3(f32(f.seed & 255u), f32((f.seed >> 8u) & 255u), f32(f.seed >> 16u)) * 7.31;
    var p = at * (3.1415927 / f.reach) + shift;
    var sum = vec3(0.);
    var size = 1.;
    for (var i = 0u; i < 9u; i++) {
        let way = ways[i];
        let across = normalize(cross(way, ways[(i + 4u) % 9u]));
        let phase = dot(p, way) / size + f.a.x * time * (4. + f32(i)) + f32(i) * 2.4;
        sum += across * cos(phase) * size;
        if i % 3u == 2u {
            p += sum.zxy * size * 0.7;
            size *= 0.5;
        }
    }
    return sum * 0.7;
}

fn push(f: Force, p: vec3<f32>, time: f32) -> vec3<f32> {
    let to = f.a - p;
    let half_at = f.reach * f.reach;
    switch f.kind {
        case 0u: {
            return f.a;
        }
        case 1u: {
            return to * f.strength * half_at / ((half_at + dot(to, to)) * (length(to) + 1e-3));
        }
        case 2u: {
            let around = cross(to, f.b);
            let far = length(around);
            return around * f.strength * half_at / ((half_at + far * far) * (far + 1e-3));
        }
        default: {
            return swirls(p, f, time) * f.strength;
        }
    }
}
