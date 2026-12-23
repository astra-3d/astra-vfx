// All parts of 2 x 2 x 2 cells that drops are near, one after the other, made anew in each step.
// First how many there are, then for each its number, 64 to a block, and the place of its block.
// Work for these cells alone needs no look at all the others, two of three.
@group(0) @binding(17) var<storage, read> list: array<vec2<u32>>;

struct Near {
    is_there: bool,
    at: u32,
    // Last, as Metal would pack it together with a number behind it.
    c: vec3<i32>,
}
// Cell i of 256 in a group, which has 32 parts.
fn near_cell(group: u32, i: u32) -> Near {
    let n = group * 32u + (i >> 3u);
    if n >= list[0].x {
        return Near(false, 0u, vec3(0));
    }
    let part = list[n + 1u];
    let j = part.x & 63u;
    let far = vec3((j >> 3u) & 1u, (j >> 4u) & 1u, j >> 5u);
    let near = vec3(j & 1u, (j >> 1u) & 1u, (j >> 2u) & 1u);
    let k = far * 4u + near * 2u + vec3(i & 1u, (i >> 1u) & 1u, (i >> 2u) & 1u);
    let at = (part.x >> 6u) * 512u + k.x + 8u * k.y + 64u * k.z;
    return Near(true, at, block_at(part.y) * 8 + vec3<i32>(k));
}
