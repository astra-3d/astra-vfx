// The space: 64 blocks along each side, with 8 cells along each side of a block. A map has one
// number for every block, which is 0 or one more than its place in the pool.
override BLOCKS: u32;
const NONE = 0xffffffffu;
const SPAN = 512;

struct Feed {
    body: u32,
    bodies: u32,
    skin: u32,
    amount: f32,
    heat: f32,
    fuel: f32,
    speed: f32,
}

fn block_number(b: vec3<i32>) -> u32 {
    return u32(b.x + 64 * (b.y + 64 * b.z));
}
fn block_at(n: u32) -> vec3<i32> {
    return vec3<i32>(vec3(n & 63u, (n >> 6u) & 63u, n >> 12u));
}
fn in_block(c: vec3<i32>) -> u32 {
    return u32((c.x & 7) | ((c.y & 7) << 3u) | ((c.z & 7) << 6u));
}
fn cell_of(n: u32) -> vec3<i32> {
    return vec3<i32>(vec3(n & 7u, (n >> 3u) & 7u, (n >> 6u) & 7u));
}
fn is_outside(c: vec3<i32>) -> bool {
    return any(c < vec3(0)) || any(c >= vec3(SPAN));
}
