// The surface: how far every cell is from it, in cells, below 0 inside.
//
// Around each cell the middle of all drops near it is found. Its distance, less the size of a
// drop, is smooth where there are many (after Zhu and Bridson 2005, but from the sums of cells
// and not from drops). Where there are many it is smoothed further, and single drops stay.
@group(0) @binding(0) var<uniform> step_: Step;
@group(0) @binding(2) var<storage, read> map: array<u32>;
@group(0) @binding(3) var<storage, read> places: array<u32>;
@group(0) @binding(4) var<storage, read> cells: array<u32>;
@group(0) @binding(5) var<storage, read_write> skin: array<u32>;
@group(0) @binding(6) var<storage, read_write> paint: array<u32>;
@group(0) @binding(7) var<storage, read> skin_old: array<u32>;
// One bit for each block that has some surface, then one for every 8 x 8 x 8 blocks.
@group(0) @binding(8) var<storage, read_write> shown: array<atomic<u32>>;

const REACH = 1.6;
const DROP = 0.75;
// As far as anything is known.
const FAR = 1.5;

@group(0) @binding(9) var<storage, read> near_: array<u32>;
// For each part of a block whether some surface can be in it.
@group(0) @binding(10) var<storage, read_write> parts: array<atomic<u32>>;

// Whether drops are near a cell. If not, there is nothing to do for it.
fn is_near(at: u32) -> bool {
    let part = part_of(vec3<u32>(cell_of(at)));
    return ((near_[(at >> 9u) * 2u + (part >> 5u)] >> (part & 31u)) & 1u) == 1u;
}
fn next_to(at: u32, c: vec3<i32>, d: vec3<i32>) -> u32 {
    let k = (c & vec3(7)) + d;
    if all(k >= vec3(0)) && all(k < vec3(8)) {
        return at + u32(d.x + 8 * d.y + 64 * d.z);
    }
    let to = c + d;
    if is_outside(to) {
        return NONE;
    }
    let id = map[block_number(to >> vec3(3u))];
    return select((id - 1u) * 512u + in_block(to), NONE, id == 0u);
}
@compute @workgroup_size(256)
fn skin_of(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    if !is_near(at) {
        skin[at] = pack2x16float(vec2(FAR, 0.));
        paint[at] = 0u;
        return;
    }
    let c = block_at(places[at >> 9u]) * 8 + cell_of(at);
    var sum = vec3(0.);
    var all_ = 0.;
    var color = vec3(0.);
    var many = 0.;
    for (var n = 0; n < 27; n++) {
        let d = vec3(n % 3, n / 3 % 3, n / 9) - 1;
        let other = next_to(at, c, d);
        if other == NONE {
            continue;
        }
        let w = cells[other * 7u];
        if w == 0u {
            continue;
        }
        let count = f32(w & 0xffffu);
        let yz = cells[other * 7u + 1u];
        let p = vec3(f32(w >> 16u), f32(yz & 0xffffu), f32(yz >> 16u)) / (count * 255.)
            + vec3<f32>(d) - 0.5;
        let s = max(1. - dot(p, p) / (REACH * REACH), 0.);
        // More drops than fit do not make it larger.
        let share = min(count, FULL) * s * s * s;
        sum += p * share;
        all_ += share;
        many += count;
        let rg = cells[other * 7u + 5u];
        color += vec3(f32(rg & 0xffffu), f32(rg >> 16u), f32(cells[other * 7u + 6u]));
    }
    var far = FAR;
    if all_ > 1e-4 {
        far = min(length(sum / all_) - DROP, FAR);
    }
    skin[at] = pack2x16float(vec2(far, clamp(many / 60., 0., 1.)));
    paint[at] = pack4x8unorm(vec4(color / max(many * 255., 1.), 1.));
}
fn show(n: u32) {
    let bit = 1u << (n & 31u);
    if (atomicLoad(&shown[n >> 5u]) & bit) == 0u {
        atomicOr(&shown[n >> 5u], bit);
    }
}
@compute @workgroup_size(256)
fn find(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    if unpack2x16float(skin_old[at]).x >= 0. {
        return;
    }
    // Between the middles of cells the surface can only be next to a cell that is inside.
    let c = block_at(places[at >> 9u]) * 8 + cell_of(at);
    let low = max(c - 1, vec3(0)) >> vec3(1u);
    let high = min(c + 1, vec3(SPAN - 1)) >> vec3(1u);
    for (var z = low.z; z <= high.z; z++) {
        for (var y = low.y; y <= high.y; y++) {
            for (var x = low.x; x <= high.x; x++) {
                let k = vec3(x, y, z);
                let b = k >> vec3(2u);
                let block = map[block_number(b)];
                if block == 0u {
                    continue;
                }
                let part = part_of(vec3<u32>(k & vec3(3)) * 2u);
                let word = (block - 1u) * 2u + (part >> 5u);
                let bit = 1u << (part & 31u);
                if (atomicLoad(&parts[word]) & bit) == 0u {
                    atomicOr(&parts[word], bit);
                    show(block_number(b));
                    let top = b >> vec3(3u);
                    show(262144u + u32(top.x + 8 * (top.y + 8 * top.z)));
                }
            }
        }
    }
}
@compute @workgroup_size(256)
fn smooth_(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    let mine = unpack2x16float(skin_old[at]);
    if mine.y == 0. {
        // Far from everything, and so not smoothed.
        skin[at] = skin_old[at];
        return;
    }
    let c = block_at(places[at >> 9u]) * 8 + cell_of(at);
    var sum = 0.;
    for (var side = 0u; side < 6u; side++) {
        let other = next_to(at, c, axis_of(side >> 1u) * (i32(side & 1u) * 2 - 1));
        if other == NONE {
            sum += FAR;
        } else {
            sum += unpack2x16float(skin_old[other]).x;
        }
    }
    let far = mix(mine.x, sum / 6., 0.7 * mine.y);
    skin[at] = pack2x16float(vec2(far, mine.y));
}
