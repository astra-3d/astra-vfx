// Makes the list of parts.wgsl, and empties all cells that are not in it.
@group(0) @binding(0) var<uniform> step_: Step;
@group(0) @binding(3) var<storage, read> places: array<u32>;
@group(0) @binding(8) var<storage, read> near_: array<u32>;
@group(0) @binding(18) var<storage, read_write> list_new: array<vec2<u32>>;
// Groups for 32 parts each, then how many parts there are.
@group(0) @binding(19) var<storage, read_write> parts: array<atomic<u32>>;
@group(0) @binding(6) var<storage, read_write> flow: array<vec2<u32>>;
@group(0) @binding(10) var<storage, read_write> pressure: array<f32>;
@group(0) @binding(12) var<storage, read_write> open: array<u32>;
@group(0) @binding(14) var<storage, read_write> skin: array<u32>;
@group(0) @binding(15) var<storage, read_write> skin_spare: array<u32>;
@group(0) @binding(16) var<storage, read_write> paint: array<u32>;

var<workgroup> first: u32;
// A group for each half of a block, which has one word.
@compute @workgroup_size(32)
fn tell_all(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let word = near_[group.x];
    if i == 0u {
        first = atomicAdd(&parts[3], countOneBits(word));
    }
    let start = workgroupUniformLoad(&first);
    if ((word >> i) & 1u) == 1u {
        let slot = start + countOneBits(word & ((1u << i) - 1u));
        list_new[slot + 1u] = vec2(group.x * 32u + i, places[group.x >> 1u]);
    }
}
@compute @workgroup_size(1)
fn told() {
    let all_ = atomicLoad(&parts[3]);
    list_new[0] = vec2(all_, 0u);
    atomicStore(&parts[0], (all_ + 31u) / 32u);
    atomicStore(&parts[1], 1u);
    atomicStore(&parts[2], 1u);
}
fn is_near(at: u32) -> bool {
    let part = part_of(vec3<u32>(cell_of(at)));
    return ((near_[(at >> 9u) * 2u + (part >> 5u)] >> (part & 31u)) & 1u) == 1u;
}
@compute @workgroup_size(256)
fn empty_flow(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    if !is_near(at) {
        flow[at] = vec2(0u);
        pressure[at] = 0.;
        open[at] = 0u;
    }
}
// Later, as the skin of the last step is still needed until then.
@compute @workgroup_size(256)
fn empty_skin(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    if !is_near(at) {
        skin[at] = pack2x16float(vec2(1.5, 0.));
        skin_spare[at] = skin[at];
        paint[at] = 0u;
    }
}

// The same again for those parts that have liquid, of which there are far fewer.
@group(0) @binding(20) var<storage, read_write> wet_new: array<vec2<u32>>;
// Groups for 32 parts each, how many parts there are, and groups for 64 parts each.
@group(0) @binding(21) var<storage, read_write> wets: array<atomic<u32>>;
var<workgroup> found: atomic<u32>;
var<workgroup> which: u32;
@compute @workgroup_size(256)
fn tell_wet(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let cell = near_cell(group.x, i);
    if cell.is_there && open[cell.at] != 0u {
        atomicOr(&found, 1u << (i >> 3u));
    }
    workgroupBarrier();
    if i == 0u {
        which = atomicLoad(&found);
        first = atomicAdd(&wets[3], countOneBits(which));
    }
    let word = workgroupUniformLoad(&which);
    let start = workgroupUniformLoad(&first);
    if i < 32u && ((word >> i) & 1u) == 1u {
        wet_new[start + countOneBits(word & ((1u << i) - 1u)) + 1u] = list[group.x * 32u + i + 1u];
    }
}
@compute @workgroup_size(1)
fn told_wet() {
    let all_ = atomicLoad(&wets[3]);
    wet_new[0] = vec2(all_, 0u);
    atomicStore(&wets[0], (all_ + 31u) / 32u);
    atomicStore(&wets[4], (all_ + 63u) / 64u);
    for (var k = 1u; k < 3u; k++) {
        atomicStore(&wets[k], 1u);
        atomicStore(&wets[k + 4u], 1u);
    }
}
