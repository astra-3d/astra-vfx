// Which blocks there are in this step: all that matter will reach, and all with a source.
// Nothing is kept from the map before, so nothing can go stale.
@group(0) @binding(0) var<uniform> step_: Step;
@group(0) @binding(1) var<storage, read> places_old: array<u32>;
@group(0) @binding(2) var<storage, read> flow_old: array<vec2<u32>>;
@group(0) @binding(3) var<storage, read> matter_old: array<vec2<u32>>;
@group(0) @binding(4) var<storage, read_write> marks: array<atomic<u32>>;
@group(0) @binding(5) var<storage, read_write> map: array<u32>;
@group(0) @binding(6) var<storage, read_write> sums: array<u32>;
@group(0) @binding(7) var<storage, read_write> places: array<u32>;
@group(0) @binding(8) var<storage, read_write> groups: array<u32>;
@group(0) @binding(13) var<storage, read> bodies: array<Body>;
@group(0) @binding(14) var<storage, read> feeds: array<Feed>;

// Free cells around what there is, for the air that it pushes away.
const AROUND = 2;
// So that all numbers below are above 0, which means that there was nothing.
const SHIFT = 4096;
var<workgroup> lowest: array<atomic<i32>, 3>;
var<workgroup> highest: array<atomic<i32>, 3>;

// Half a block: a box around everything in it, where the flow will have moved it.
@compute @workgroup_size(256)
fn mark(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    let block = at >> 9u;
    let first = block_at(places_old[block]) * 8;
    let m = vec4(unpack2x16float(matter_old[at].x), unpack2x16float(matter_old[at].y));
    // Air that is only warm is let go: it cannot be seen, and there would be a lot of it.
    // The same for smoke that is so thin that nobody sees it.
    if any(m > vec4(0.02, 0.15, 0.02, 0.03)) {
        let v = vec3(unpack2x16float(flow_old[at].x), unpack2x16float(flow_old[at].y).x);
        let far = clamp(v * step_.dt / step_.cell, vec3(-24.), vec3(24.));
        let c = first + cell_of(at);
        let a = c + vec3<i32>(floor(min(far, vec3(0.)))) - AROUND;
        let b = c + vec3<i32>(ceil(max(far, vec3(0.)))) + AROUND;
        for (var k = 0; k < 3; k++) {
            atomicMax(&lowest[k], SHIFT - a[k]);
            atomicMax(&highest[k], SHIFT + b[k]);
        }
    }
    workgroupBarrier();
    if i != 0u || atomicLoad(&highest[0]) == 0 {
        return;
    }
    let low = SHIFT - vec3(atomicLoad(&lowest[0]), atomicLoad(&lowest[1]), atomicLoad(&lowest[2]));
    let high = vec3(atomicLoad(&highest[0]), atomicLoad(&highest[1]), atomicLoad(&highest[2])) - SHIFT;
    let from_ = max(low, vec3(0)) >> vec3(3u);
    let to = min(high, vec3(SPAN - 1)) >> vec3(3u);
    for (var z = from_.z; z <= to.z; z++) {
        for (var y = from_.y; y <= to.y; y++) {
            for (var x = from_.x; x <= to.x; x++) {
                atomicStore(&marks[block_number(vec3(x, y, z))], 1u);
            }
        }
    }
}

@compute @workgroup_size(256)
fn gather(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let n = group.x * 256u + i;
    var is_there = atomicExchange(&marks[n], 0u) == 1u;
    let middle = step_.origin + (vec3<f32>(block_at(n)) * 8. + 4.) * step_.cell;
    // From the middle of a block to its corner, and a little more.
    let reach = 9. * step_.cell;
    for (var k = 0u; k < step_.feeds && !is_there; k++) {
        let feed = feeds[k];
        for (var j = 0u; j < feed.bodies && feed.amount > 0. && !is_there; j++) {
            let b = bodies[feed.body + j];
            let far = away(b, seen(b, middle));
            is_there = far < reach && (feed.skin == 0u || far > -reach);
        }
    }
    map[n] = u32(is_there);
    sums[n] = u32(is_there);
}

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
