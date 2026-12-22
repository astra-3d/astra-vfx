struct Eye {
    // With the spread upwards.
    position: vec4<f32>,
    // With the spread to the right.
    right: vec4<f32>,
    // With half the height of the picture in pixels.
    up: vec4<f32>,
    // With the distance to what is looked at.
    forward: vec4<f32>,
    back: vec4<f32>,
    grid: vec4<f32>,
}
@group(0) @binding(0) var<uniform> eye: Eye;

struct Floor {
    @builtin(position) at: vec4<f32>,
    @location(0) ray: vec3<f32>,
}

@vertex
fn floor_vertex(@builtin(vertex_index) i: u32) -> Floor {
    // One triangle that covers the picture.
    let at = vec2(f32(i & 1u) * 4. - 1., f32(i >> 1u) * 4. - 1.);
    let ray = eye.forward.xyz + eye.right.xyz * at.x * eye.right.w
        + eye.up.xyz * at.y * eye.position.w;
    return Floor(vec4(at, 0., 1.), ray);
}

// How much of a pixel lines cover that are a cell apart.
fn lines(p: vec2<f32>, pixel: vec2<f32>, cell: f32) -> f32 {
    let away = abs(fract(p / cell + 0.5) - 0.5) * cell / pixel;
    let hit = clamp(1. - away, vec2(0.), vec2(1.));
    // Cells of a few pixels would flicker.
    let calm = clamp(cell / pixel / 6. - 0.5, vec2(0.), vec2(1.));
    return max(hit.x * calm.x, hit.y * calm.y);
}

@fragment
fn floor_fragment(in: Floor) -> @location(0) vec4<f32> {
    let down = -in.ray.y * sign(eye.position.y);
    let far = abs(eye.position.y) / max(down, 1e-6);
    let p = eye.position.xz + in.ray.xz * far;
    let pixel = max(fwidth(p), vec2(1e-6));
    // Ten times larger cells take over as the eye goes away, without a jump.
    let steps = log2(eye.forward.w) / log2(10.);
    let cell = pow(10., floor(steps) - 1.);
    let fine = lines(p, pixel, cell) * (1. - fract(steps));
    let grid = max(max(fine * 0.5, lines(p, pixel, cell * 10.) * 0.75), lines(p, pixel, cell * 100.));
    let fade = exp(-pow(far / (eye.forward.w * 5.), 2.));
    let seen = select(0., grid * fade, down > 1e-6);
    return vec4(mix(eye.back.rgb, eye.grid.rgb, seen), 1.);
}

struct Line {
    @builtin(position) at: vec4<f32>,
    @location(0) color: vec4<f32>,
    // Pixels from the middle of the line.
    @location(1) off: f32,
}
const HALF: f32 = 0.8;

// Right, up and forward from the eye.
fn seen(p: vec3<f32>) -> vec3<f32> {
    let to = p - eye.position.xyz;
    return vec3(dot(to, eye.right.xyz), dot(to, eye.up.xyz), dot(to, eye.forward.xyz));
}

@vertex
fn line_vertex(
    @builtin(vertex_index) i: u32,
    @location(0) from_: vec3<f32>,
    @location(1) to: vec3<f32>,
    @location(2) color: vec4<f32>,
) -> Line {
    let near = eye.forward.w * 1e-3;
    var a = seen(from_);
    var b = seen(to);
    if max(a.z, b.z) <= near {
        // Behind the eye.
        return Line(vec4(0., 0., 2., 1.), color, 0.);
    }
    if a.z < near {
        a = mix(a, b, (near - a.z) / (b.z - a.z));
    } else if b.z < near {
        b = mix(b, a, (near - b.z) / (a.z - b.z));
    }
    // In pixels from the middle of the picture.
    let size = vec2(eye.position.w / eye.right.w, 1.);
    let scale = eye.up.w / eye.position.w;
    let p = a.xy / a.z * scale;
    let q = b.xy / b.z * scale;
    let way = q - p;
    let along = select(vec2(1., 0.), way / max(length(way), 1e-6), length(way) > 1e-6);
    let side = f32(i & 1u) * 2. - 1.;
    let reach = HALF + 1.;
    let end = select(p, q, i >= 2u);
    let at = end + vec2(-along.y, along.x) * side * reach;
    return Line(vec4(at * size / eye.up.w, 0., 1.), color, side * reach);
}

@fragment
fn line_fragment(in: Line) -> @location(0) vec4<f32> {
    let cover = clamp(HALF + 0.5 - abs(in.off), 0., 1.);
    return vec4(in.color.rgb, in.color.a * cover);
}
