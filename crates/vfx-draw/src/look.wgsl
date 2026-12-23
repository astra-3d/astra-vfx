// How a liquid is seen.
struct Look {
    position: vec4<f32>,
    right: vec4<f32>,
    up: vec4<f32>,
    forward: vec4<f32>,
    origin: vec3<f32>,
    cell: f32,
    sun: vec3<f32>,
    // 1 if it is painted, 3 if it glows, 2 if it is clear and there is a picture of what is behind.
    kind: u32,
    sun_color: vec4<f32>,
    sky_color: vec4<f32>,
    // The picture that the sun sees: right with one through half its width, up with the number of
    // shapes, and its middle.
    sun_right: vec4<f32>,
    sun_up: vec4<f32>,
    sun_middle: vec4<f32>,
}
