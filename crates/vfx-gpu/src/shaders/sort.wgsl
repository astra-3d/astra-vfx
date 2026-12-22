// One round of sorting by four bits, for groups of 1024 keys: count the digits of each group,
// (sum the counters up, in scan.wgsl), then order each group and send its keys to their place.
alias Sum = vec2<u32>;

struct Plan {
    count: u32,
    blocks: u32,
}
@group(0) @binding(0) var<storage, read> plan: Plan;
@group(0) @binding(1) var<uniform> shift: u32;
@group(0) @binding(2) var<storage, read> keys_in: array<u32>;
@group(0) @binding(3) var<storage, read> values_in: array<u32>;
@group(0) @binding(4) var<storage, read_write> keys_out: array<u32>;
@group(0) @binding(5) var<storage, read_write> values_out: array<u32>;
@group(0) @binding(6) var<storage, read_write> counters: array<u32>;

var<workgroup> found: array<atomic<u32>, 16>;

fn digit(key: u32) -> u32 {
    return (key >> shift) & 15u;
}

@compute @workgroup_size(256)
fn count_digits(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    for (var k = 0u; k < 4u; k++) {
        let at = group.x * 1024u + i * 4u + k;
        if at < plan.count {
            atomicAdd(&found[digit(keys_in[at])], 1u);
        }
    }
    workgroupBarrier();
    if i < 16u {
        counters[i * plan.blocks + group.x] = atomicLoad(&found[i]);
    }
}

// A key and its value.
var<workgroup> pairs: array<vec2<u32>, 1024>;
// Where each digit begins in the ordered group.
var<workgroup> begins: array<u32, 16>;

// Four counters of 16 bits; no group has more than 1024.
fn one(d: u32) -> vec2<u32> {
    return select(vec2(0u, 1u << ((d & 1u) * 16u)), vec2(1u << ((d & 1u) * 16u), 0u), d < 2u);
}
fn pick(sum: vec2<u32>, d: u32) -> u32 {
    return (sum[d >> 1u] >> ((d & 1u) * 16u)) & 0xffffu;
}

@compute @workgroup_size(256)
fn scatter(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let first = group.x * 1024u;
    var mine: array<vec2<u32>, 4>;
    for (var k = 0u; k < 4u; k++) {
        let at = first + i * 4u + k;
        // What is past the end has the highest digit and stays last.
        mine[k] = vec2(0xffffffffu, 0u);
        if at < plan.count {
            mine[k] = vec2(keys_in[at], values_in[at]);
        }
    }
    // Two bits at a time. Equal digits keep their order.
    for (var bit = 0u; bit < 4u; bit += 2u) {
        var own = vec2(0u);
        for (var k = 0u; k < 4u; k++) {
            own += one((digit(mine[k].x) >> bit) & 3u);
        }
        let s = sums(i, own);
        // All of the lower digits come first: 0, a, a + b, a + b + c.
        let low = vec2(s.all.x << 16u, s.all.y << 16u);
        let half = (s.all.x & 0xffffu) + (s.all.x >> 16u);
        var next = s.before + low + vec2(0u, half * 0x10001u);
        for (var k = 0u; k < 4u; k++) {
            let d = (digit(mine[k].x) >> bit) & 3u;
            pairs[pick(next, d)] = mine[k];
            next += one(d);
        }
        workgroupBarrier();
        for (var k = 0u; k < 4u; k++) {
            mine[k] = pairs[i * 4u + k];
        }
        workgroupBarrier();
    }
    for (var k = 0u; k < 4u; k++) {
        let at = i * 4u + k;
        let d = digit(mine[k].x);
        if at == 0u || digit(pairs[max(at, 1u) - 1u].x) != d {
            begins[d] = at;
        }
    }
    workgroupBarrier();
    for (var k = 0u; k < 4u; k++) {
        let at = i * 4u + k;
        if first + at < plan.count {
            let d = digit(mine[k].x);
            let to = counters[d * plan.blocks + group.x] + at - begins[d];
            keys_out[to] = mine[k].x;
            values_out[to] = mine[k].y;
        }
    }
}
