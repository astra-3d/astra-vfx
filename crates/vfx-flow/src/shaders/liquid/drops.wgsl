// Sorting drops by the block that they are in, which also leaves out those that are gone.
@group(0) @binding(0) var<uniform> step_: Step;
@group(0) @binding(1) var<storage, read> drops_old: array<Drop>;
// How many drops there are, then the groups of 64 that they fill, then how many were wanted.
@group(0) @binding(2) var<storage, read> count_old: array<u32>;
@group(0) @binding(3) var<storage, read_write> drops: array<Drop>;
@group(0) @binding(4) var<storage, read_write> marks: array<atomic<u32>>;
@group(0) @binding(5) var<storage, read_write> map: array<u32>;
@group(0) @binding(6) var<storage, read_write> sums: array<u32>;
@group(0) @binding(9) var<storage, read_write> tallies: array<atomic<u32>>;
@group(0) @binding(10) var<storage, read_write> count: array<u32>;
// How many drops are in each block of the space.
@group(0) @binding(11) var<storage, read_write> crowd: array<atomic<u32>>;
@group(0) @binding(13) var<storage, read> bodies: array<Body>;
@group(0) @binding(14) var<storage, read> feeds: array<Feed>;
override DROPS: u32;

// Free cells around every drop, for the faces next to it.
const AROUND = 2.;
// With fewer in a block they are spray. It flies on its own and asks for no cells, or single
// drops would take most of the memory and of the time.
const SPRAY = 56u;

@compute @workgroup_size(64)
fn meet(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x < count_old[0] {
        let d = drops_old[id.x];
        if d.x >= 0. {
            atomicAdd(&crowd[block_number(vec3<i32>(place_of(d)) >> vec3(3u))], 1u);
        }
    }
}

@compute @workgroup_size(64)
fn mark(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= count_old[0] {
        return;
    }
    let p = place_of(drops_old[id.x]);
    if p.x < 0. || atomicLoad(&crowd[block_number(vec3<i32>(p) >> vec3(3u))]) < SPRAY {
        return;
    }
    let low = max(vec3<i32>(floor(p - AROUND)), vec3(0)) >> vec3(3u);
    let high = min(vec3<i32>(floor(p + AROUND)), vec3(SPAN - 1)) >> vec3(3u);
    for (var z = low.z; z <= high.z; z++) {
        for (var y = low.y; y <= high.y; y++) {
            for (var x = low.x; x <= high.x; x++) {
                let n = block_number(vec3(x, y, z));
                // Most are marked already, and looking is cheaper than writing.
                if atomicLoad(&marks[n]) == 0u {
                    atomicStore(&marks[n], 1u);
                }
            }
        }
    }
}
@compute @workgroup_size(256)
fn gather(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let n = group.x * 256u + i;
    var is_there = atomicExchange(&marks[n], 0u) == 1u;
    let middle = metres(vec3<f32>(block_at(n)) * 8. + 4.);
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

// One more than the block of a drop, one more than there are for spray, or 0 if it is gone.
fn block_of(d: Drop) -> u32 {
    if d.x < 0. {
        return 0u;
    }
    let block = map[block_number(vec3<i32>(place_of(d)) >> vec3(3u))];
    return select(block, BLOCKS + 1u, block == 0u);
}
@compute @workgroup_size(64)
fn tally(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x < count_old[0] {
        let block = block_of(drops_old[id.x]);
        if block != 0u {
            atomicAdd(&tallies[block - 1u], 1u);
        }
    }
}
// By now each tally is the sum of those before it.
@compute @workgroup_size(64)
fn sort(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x < count_old[0] {
        let d = drops_old[id.x];
        let block = block_of(d);
        if block != 0u {
            drops[atomicAdd(&tallies[block - 1u], 1u)] = d;
        }
    }
}
fn say(n: u32) {
    count[4] = n;
    count[5] = min(n, DROPS);
    count[0] = min(n, DROPS);
    count[1] = (count[0] + 63u) / 64u;
    count[2] = 1u;
    count[3] = 1u;
}
@compute @workgroup_size(1)
fn count_sorted() {
    // The last one is behind that of spray, so it is the sum of all.
    let all_ = atomicLoad(&tallies[BLOCKS + 1u]);
    say(all_);
    // Sorting has moved each tally to the end of its block, so spray begins where the last
    // block ends. For drawing it: corners, how many, and where in the list the first is.
    let first = atomicLoad(&tallies[BLOCKS - 1u]);
    count[6] = 4u;
    count[7] = all_ - first;
    count[8] = 0u;
    count[9] = 0u;
    count[10] = first;
}
@compute @workgroup_size(1)
fn count_fed() {
    say(count[0]);
}
