// The shadow of liquids on the floor and on the shapes that they flow around, which are not
// drawn themselves. The sun has looked at the liquids before: `shade` says how near they are.
@group(0) @binding(0) var<uniform> look: Look;
@group(0) @binding(1) var shade: texture_depth_2d;
@group(0) @binding(2) var<storage, read> bodies: array<Body>;

struct Whole {
    @builtin(position) at: vec4<f32>,
    @location(0) way: vec3<f32>,
}
@vertex
fn catch_vertex(@builtin(vertex_index) i: u32) -> Whole {
    let p = vec2(f32(i & 1u) * 4. - 1., f32(i >> 1u) * 4. - 1.);
    let way = look.forward.xyz + look.right.xyz * p.x * look.right.w + look.up.xyz * p.y * look.position.w;
    return Whole(vec4(p, 0., 1.), way);
}
@fragment
fn catch_fragment(in: Whole) -> @location(0) vec4<f32> {
    let eye = look.position.xyz;
    let way = normalize(in.way);
    if look.sun.y <= 0.02 {
        return vec4(0.);
    }
    // Only where the shadow can be at all: near the floor or the shapes under the liquid.
    var far = 1e9;
    var n = vec3(0., 1., 0.);
    if way.y * eye.y < 0. {
        far = -eye.y / way.y;
    }
    for (var k = 0u; k < u32(look.sun_up.w); k++) {
        let b = bodies[k];
        // Past the ball around it nothing has to be looked for.
        let to = b.place - eye;
        let near = dot(to, way);
        let size = length(b.half);
        let half = size * size - (dot(to, to) - near * near);
        if half <= 0. || near + sqrt(half) < 0. {
            continue;
        }
        let end = min(near + sqrt(half), far);
        var t = max(near - sqrt(half), 0.);
        for (var i = 0u; i < 32u && t < end; i++) {
            let q = seen(b, eye + way * t);
            let d = away(b, q);
            if d < size * 1e-3 {
                far = t;
                n = turned(b.turn, outwards(b, q));
                break;
            }
            t += d;
        }
    }
    if far > 1e8 || dot(n, look.sun) <= 0. || (n.y == 1. && eye.y < 0.) {
        return vec4(0.);
    }
    let size = f32(textureDimensions(shade).x);
    // A little off the ground, or a surface that lies on it would shade itself.
    let to = eye + way * far + n * look.cell * 0.5 - look.sun_middle.xyz;
    let at = vec2(dot(to, look.sun_right.xyz), -dot(to, look.sun_up.xyz)) * look.sun_right.w;
    let height = dot(to, look.sun) * look.sun_right.w * 0.5 + 0.5;
    if any(abs(at) > vec2(0.99)) {
        return vec4(0.);
    }
    let spot = (at * 0.5 + 0.5) * size;
    // Softer where what gives the shadow is far away.
    var above = 0.;
    var many = 0.;
    for (var i = 0u; i < 9u; i++) {
        let d = textureLoad(shade, vec2<i32>(spot + (vec2(f32(i % 3u), f32(i / 3u)) - 1.) * 5.), 0);
        if d > height {
            above += d - height;
            many += 1.;
        }
    }
    if many == 0. {
        return vec4(0.);
    }
    let wide = clamp(above / many * size * 0.06, 1., 7.);
    var sum = 0.;
    for (var i = 0u; i < 16u; i++) {
        let turn = f32(i) * 2.3999632;
        let p = spot + vec2(cos(turn), sin(turn)) * sqrt((f32(i) + 0.5) / 16.) * wide;
        sum += f32(textureLoad(shade, vec2<i32>(p), 0) > height);
    }
    // Clear liquid lets most of the light through.
    return vec4(0., 0., 0., sum / 16. * select(0.3, 0.65, look.kind == 1u));
}
