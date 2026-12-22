override CAPACITY: u32;

@group(0) @binding(0) var<storage, read> count: u32;
// The number of keys, of groups, and 256 bytes further that of counters.
@group(0) @binding(1) var<storage, read_write> plan: array<u32, 65>;
@group(0) @binding(2) var<storage, read_write> groups: array<u32, 3>;

@compute @workgroup_size(1)
fn sizes() {
    let n = min(count, CAPACITY);
    let blocks = (n + 1023u) / 1024u;
    plan[0] = n;
    plan[1] = blocks;
    plan[64] = blocks * 16u;
    groups = array(blocks, 1u, 1u);
}
