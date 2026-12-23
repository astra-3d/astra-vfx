// The light that lava and fire give, for what stands around them. The space of each has 64 parts
// along each side, as large as its blocks, and then half as many three times. Each says how much
// light comes out of it, so near things are lit finely and far ones roughly.
@group(0) @binding(1) var<storage, read> map: array<u32>;
@group(0) @binding(2) var<storage, read> places: array<u32>;
@group(0) @binding(3) var<storage, read> skin: array<u32>;
@group(0) @binding(4) var<storage, read> paint: array<u32>;
@group(0) @binding(5) var<uniform> paints: array<vec4<f32>, 64>;
@group(0) @binding(6) var<storage, read_write> sums: array<vec4<f32>>;
@group(0) @binding(7) var<storage, read> given: array<vec4<f32>>;
// Of fire, as whole numbers behind one that is not needed here.
@group(0) @binding(8) var<storage, read> found: array<vec4<u32>>;
@group(0) @binding(9) var<storage, read_write> levels: array<vec4<f32>>;
override LEVEL: u32 = 1u;

var<workgroup> part: array<atomic<u32>, 3>;
// What the surface of lava in each block sends out.
@compute @workgroup_size(64)
fn gather(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let id = group.x;
    let is_there = id < arrayLength(&places) && map[places[min(id, arrayLength(&places) - 1u)]] == id + 1u;
    if is_there {
        var sum = vec3(0.);
        for (var k = 0u; k < 8u; k++) {
            let at = id * 512u + i * 8u + k;
            if abs(unpack2x16float(skin[at]).x) < 0.5 {
                let heat = unpack4x8unorm(paint[at]).r;
                // As the picture has it, but for the crust in the mean.
                let open = 1. - smoothstep(0.75, 1.05, 0.7 + (1. - heat) * 2.);
                sum += paints[u32(heat * 63. + 0.5)].rgb * heat * heat * heat * heat * heat * 5. * open;
            }
        }
        let whole = vec3<u32>(sum * 64.);
        for (var k = 0u; k < 3u; k++) {
            atomicAdd(&part[k], whole[k]);
        }
    }
    workgroupBarrier();
    if i == 0u && id < arrayLength(&sums) {
        sums[id] = vec4(vec3<f32>(vec3(atomicLoad(&part[0]), atomicLoad(&part[1]), atomicLoad(&part[2]))) / 64., 0.);
    }
}
@compute @workgroup_size(256)
fn fill(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let n = group.x * 256u + i;
    let id = map[n];
    levels[n] = select(vec4(0.), given[max(id, 1u) - 1u], id != 0u);
}
@compute @workgroup_size(256)
fn fill_fire(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let n = group.x * 256u + i;
    let id = map[n];
    levels[n] = select(vec4(0.), vec4(vec3<f32>(found[max(id, 1u) - 1u].yzw) / 256., 0.), id != 0u);
}
fn first(level: u32) -> u32 {
    var at = 0u;
    for (var l = 0u; l < level; l++) {
        let side = 64u >> l;
        at += side * side * side;
    }
    return at;
}
@compute @workgroup_size(64)
fn shrink(@builtin(global_invocation_id) id: vec3<u32>) {
    let side = 64u >> LEVEL;
    let n = id.x;
    if n >= side * side * side {
        return;
    }
    let c = vec3(n % side, n / side % side, n / (side * side)) * 2u;
    let from_ = first(LEVEL - 1u);
    var sum = vec4(0.);
    for (var k = 0u; k < 8u; k++) {
        let d = c + vec3(k & 1u, (k >> 1u) & 1u, k >> 2u);
        sum += levels[from_ + d.x + side * 2u * (d.y + side * 2u * d.z)];
    }
    levels[first(LEVEL) + n] = sum;
}
