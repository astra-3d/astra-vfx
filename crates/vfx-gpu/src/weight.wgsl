// How heavy particle `number` is, where 1 is as its settings say. Without variety all are. With
// it most are small, and few are large. It is asked for wherever it matters and never stored.
fn weight(number: u32, variety: f32) -> f32 {
    var bits = number * 0x9e3779b1u + 0x7f4a7c15u;
    bits = (bits ^ (bits >> 15u)) * 0x85ebca6bu;
    bits = (bits ^ (bits >> 13u)) * 0xc2b2ae35u;
    let r = f32((bits ^ (bits >> 16u)) >> 8u) / 16777216.;
    return mix(1., 0.3 + 1.9 * r * r * r, variety);
}
