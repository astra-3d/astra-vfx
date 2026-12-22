// How much there is at each level, and how many groups that takes.
override CAPACITY: u32;

@group(0) @binding(0) var<storage, read> count: u32;
// One number every 256 bytes, so that each can be bound alone.
@group(0) @binding(1) var<storage, read_write> counts: array<u32, 192>;
@group(0) @binding(2) var<storage, read_write> groups: array<u32, 9>;

@compute @workgroup_size(1)
fn sizes() {
    var n = min(count, CAPACITY);
    for (var level = 0u; level < 3u; level++) {
        counts[level * 64u] = n;
        n = (n + 1023u) / 1024u;
        groups[level * 3u] = n;
        groups[level * 3u + 1u] = 1u;
        groups[level * 3u + 2u] = 1u;
    }
}
