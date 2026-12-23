// Gives every marked block a place in the pool, and says how much work there is.
@group(0) @binding(5) var<storage, read_write> map: array<u32>;
@group(0) @binding(6) var<storage, read_write> sums: array<u32>;
@group(0) @binding(7) var<storage, read_write> places: array<u32>;
@group(0) @binding(8) var<storage, read_write> groups: array<u32>;

fn dispatch(at: u32, count: u32) {
    groups[at * 3u] = count;
    groups[at * 3u + 1u] = 1u;
    groups[at * 3u + 2u] = 1u;
}
@compute @workgroup_size(256)
fn place(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let n = group.x * 256u + i;
    let is_there = map[n];
    let id = sums[n];
    if is_there == 1u && id < BLOCKS {
        map[n] = id + 1u;
        places[id] = n;
    } else {
        map[n] = 0u;
    }
    if n == 262143u {
        let count = min(id + is_there, BLOCKS);
        // All cells of a block, then half of them, and so on with an eighth of the cells.
        dispatch(0u, count * 2u);
        dispatch(1u, count);
        dispatch(2u, (count + 3u) / 4u);
        dispatch(3u, (count + 7u) / 8u);
        dispatch(4u, (count + 31u) / 32u);
        dispatch(5u, (count + 63u) / 64u);
        dispatch(6u, (count + 255u) / 256u);
        dispatch(7u, (count + 255u) / 256u);
        // What was wanted, and what there is.
        groups[24] = id + is_there;
        groups[25] = count;
    }
}
