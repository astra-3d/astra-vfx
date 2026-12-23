fn hash(c: vec3<i32>) -> f32 {
    var n = bitcast<u32>(c.x) * 0x9e3779b1u ^ bitcast<u32>(c.y) * 0x85ebca77u ^ bitcast<u32>(c.z) * 0xc2b2ae3du;
    n = (n ^ (n >> 15u)) * 0x2c1b3c6du;
    n = (n ^ (n >> 12u)) * 0x297a2d39u;
    return f32((n ^ (n >> 15u)) >> 8u) / 16777216.;
}
// Smooth and random, from 0 to 1, with bumps of size 1.
fn bumps(p: vec3<f32>) -> f32 {
    let c = vec3<i32>(floor(p));
    let f = fract(p);
    let s = f * f * (3. - 2. * f);
    let low = mix(
        mix(hash(c), hash(c + vec3(1, 0, 0)), s.x),
        mix(hash(c + vec3(0, 1, 0)), hash(c + vec3(1, 1, 0)), s.x), s.y);
    let high = mix(
        mix(hash(c + vec3(0, 0, 1)), hash(c + vec3(1, 0, 1)), s.x),
        mix(hash(c + vec3(0, 1, 1)), hash(c + vec3(1, 1, 1)), s.x), s.y);
    return mix(low, high, s.z);
}
