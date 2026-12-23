// Pressure on coarser and coarser grids, over the one map that there is.
//
// A block has 8, then 4, 2 and 1 cells along each side: the same blocks, the same map, at each
// of these levels. From there on, few cells are left, and all of the space is one small grid
// that is stored whole. So no level needs a map or a list of its own.
//
// Each cell says: the sum over its faces of (pressure there - pressure here) * how open the face
// is = `sides`. Where there is no cell, the pressure is 0.
override SIDE: i32;
override BASE: u32;
override WHOLE: bool = false;
override COARSE_SIDE: i32 = 1;
override COARSE_BASE: u32 = 0;
override COARSE_WHOLE: bool = false;
// Which half of the cells, as on a chessboard.
override COLOR: i32 = 0;
// How much nearer the outside is on the coarser grid than one of its cells.
override NEARER: f32 = 1.;

// Whether cells that are not open are air, where the pressure is 0, and not solid.
override AIRY: bool = false;

@group(0) @binding(2) var<storage, read> map: array<u32>;
@group(0) @binding(3) var<storage, read> places: array<u32>;
@group(0) @binding(10) var<storage, read_write> pressure: array<f32>;
@group(0) @binding(11) var<storage, read_write> sides: array<f32>;
@group(0) @binding(12) var<storage, read_write> open: array<u32>;

fn find(c: vec3<i32>, side: i32, base: u32, whole: bool) -> u32 {
    if whole {
        let out = any(c < vec3(0)) || any(c >= vec3(side));
        return select(base + u32(c.x + side * (c.y + side * c.z)), NONE, out);
    }
    if any(c < vec3(0)) || any(c >= vec3(side * 64)) {
        return NONE;
    }
    // A power of two, so this is a shift.
    let b = c >> vec3(firstTrailingBit(u32(side)));
    let id = map[block_number(b)];
    if id == 0u {
        return NONE;
    }
    let k = c - b * side;
    return base + (id - 1u) * u32(side * side * side) + u32(k.x + side * (k.y + side * k.z));
}
fn spot(c: vec3<i32>) -> u32 {
    return find(c, SIDE, BASE, WHOLE);
}
fn coarse_spot(c: vec3<i32>) -> u32 {
    return find(c, COARSE_SIDE, COARSE_BASE, COARSE_WHOLE);
}
fn pressure_in(at: u32) -> f32 {
    if at == NONE {
        return 0.;
    }
    return pressure[at];
}
fn way(side: u32) -> vec3<i32> {
    let k = side >> 1u;
    return vec3(i32(k == 0u), i32(k == 1u), i32(k == 2u)) * (i32(side & 1u) * 2 - 1);
}
fn openness(faces: u32, side: u32) -> f32 {
    return f32((faces >> (side * 4u)) & 15u) * 0.125;
}
// How open it is to air that is nearer than a cell, in the last 8 bits. Only coarser levels have
// that. On the finest those bits are the liquid's, for its tension.
fn nearer(faces: u32) -> u32 {
    return select(faces >> 24u, 0u, BASE == 0u);
}
fn all_open(faces: u32) -> f32 {
    var sum = f32(nearer(faces)) * 0.125;
    for (var side = 0u; side < 6u; side++) {
        sum += openness(faces, side);
    }
    return sum;
}
// The pressure around cell c, which lies at `at`. Most cells next to it are in the same block,
// and then the map is not needed.
fn around(c: vec3<i32>, at: u32, faces: u32) -> f32 {
    let k = c & vec3(SIDE - 1);
    let strides = vec3(1, SIDE, SIDE * SIDE);
    var sum = 0.;
    for (var axis = 0u; axis < 3u; axis++) {
        let low = openness(faces, axis * 2u);
        let high = openness(faces, axis * 2u + 1u);
        if k[axis] > 0 {
            sum += pressure[at - u32(strides[axis])] * low;
        } else if low > 0. {
            sum += pressure_in(spot(c + way(axis * 2u))) * low;
        }
        if k[axis] < SIDE - 1 {
            sum += pressure[at + u32(strides[axis])] * high;
        } else if high > 0. {
            sum += pressure_in(spot(c + way(axis * 2u + 1u))) * high;
        }
    }
    return sum;
}
struct Cell {
    is_there: bool,
    // Where it lies. Its number says so already, so the map need not be asked.
    at: u32,
    // Last, as Metal would pack it together with a number behind it.
    c: vec3<i32>,
}
// One of the eight cells within a coarser one. If both levels have blocks, it is in the same
// block, and the map need not be asked.
fn within(cell: Cell, part: vec3<i32>) -> u32 {
    let c = cell.c * 2 + part;
    if WHOLE || COARSE_WHOLE {
        return spot(c);
    }
    let block = (cell.at - COARSE_BASE) / u32(COARSE_SIDE * COARSE_SIDE * COARSE_SIDE);
    let k = c & vec3(SIDE - 1);
    return BASE + block * u32(SIDE * SIDE * SIDE) + u32(k.x + SIDE * (k.y + SIDE * k.z));
}
// The cell with number n of a level, where all blocks follow each other.
fn numbered(n: u32, side: i32, base: u32, whole: bool) -> Cell {
    let cells = u32(side * side * side);
    let k = i32(n % cells);
    let c = vec3(k % side, k / side % side, k / (side * side));
    if whole {
        return Cell(n < cells, base + n, c);
    }
    let block = n / cells;
    // The last group reaches beyond the blocks that are there. What lies there is from other
    // steps, and may name a block that has another place now.
    if block >= BLOCKS || map[places[block]] != block + 1u {
        return Cell(false, NONE, c);
    }
    return Cell(true, base + n, block_at(places[block]) * side + c);
}

@compute @workgroup_size(256)
fn relax(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    var n = group.x * 256u + i;
    if SIDE > 1 {
        // Two cells next to each other, of which one has the colour.
        let row = i32(n) / max(SIDE / 2, 1);
        let odd = (row + row / SIDE + COLOR) & 1;
        n = n * 2u + u32(odd);
    }
    let cell = numbered(n, SIDE, BASE, WHOLE);
    if !cell.is_there {
        return;
    }
    let c = cell.c;
    if SIDE == 1 && ((c.x + c.y + c.z + COLOR) & 1) == 1 {
        return;
    }
    relax_at(c, cell.at);
}
fn relax_at(c: vec3<i32>, at: u32) {
    let faces = open[at];
    let whole = all_open(faces);
    if whole > 0. {
        pressure[at] = (around(c, at, faces) - sides[at]) / whole;
    }
}
// The same on the finest level for a list of parts of 2 x 2 x 2 cells, of which each has four of
// a colour.
@compute @workgroup_size(256)
fn relax_listed(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let k = vec2(i & 1u, (i >> 1u) & 1u);
    let n = (i >> 2u) * 8u + k.x + 2u * k.y + 4u * ((k.x + k.y + u32(COLOR)) & 1u);
    let cell = near_cell(group.x * 2u + (n >> 8u), n & 255u);
    if cell.is_there {
        relax_at(cell.c, cell.at);
    }
}

// What is still wrong goes to the next coarser level. For each of its cells.
@compute @workgroup_size(256)
fn go_down(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let cell = numbered(group.x * 256u + i, COARSE_SIDE, COARSE_BASE, COARSE_WHOLE);
    if !cell.is_there {
        return;
    }
    let to = cell.at;
    var sum = 0.;
    for (var k = 0u; k < 8u; k++) {
        let part = vec3<i32>(vec3(k & 1u, (k >> 1u) & 1u, k >> 2u));
        let c = cell.c * 2 + part;
        let at = within(cell, part);
        if at != NONE {
            let faces = open[at];
            let whole = all_open(faces);
            if whole > 0. {
                sum += sides[at] - around(c, at, faces) + whole * pressure[at];
            }
        }
    }
    sides[to] = sum * 0.5;
    pressure[to] = 0.;
}

// And the answer from there is added here.
@compute @workgroup_size(256)
fn go_up(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let cell = numbered(group.x * 256u + i, SIDE, BASE, WHOLE);
    if cell.is_there {
        go_up_at(cell.c, cell.at);
    }
}
@compute @workgroup_size(256)
fn go_up_listed(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let cell = near_cell(group.x, i);
    if cell.is_there {
        go_up_at(cell.c, cell.at);
    }
}
fn go_up_at(c: vec3<i32>, at: u32) {
    if open[at] == 0u {
        return;
    }
    let mine = c >> vec3(1u);
    let step_ = (c & vec3(1)) * 2 - 1;
    var sum = 0.;
    var all_ = 0.;
    for (var k = 0u; k < 8u; k++) {
        let other = vec3<i32>(vec3(k & 1u, (k >> 1u) & 1u, k >> 2u));
        let s = select(vec3(0.75), vec3(0.25), other == vec3(1));
        let part = s.x * s.y * s.z;
        let from_ = coarse_spot(mine + other * step_);
        if from_ == NONE {
            all_ += part;
        } else if COARSE_WHOLE || AIRY || open[from_] != 0u {
            all_ += part;
            sum += pressure[from_] * part;
        }
    }
    if all_ > 0. {
        pressure[at] += sum / all_;
    }
}

// How open the faces of the next coarser level are.
@compute @workgroup_size(256)
fn widen(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let cell = numbered(group.x * 256u + i, COARSE_SIDE, COARSE_BASE, COARSE_WHOLE);
    if !cell.is_there {
        return;
    }
    let to = cell.at;
    // In eighths. The last one is for faces to the outside that lie within the cell.
    var parts: array<f32, 7>;
    for (var k = 0u; k < 8u; k++) {
        let part = vec3<i32>(vec3(k & 1u, (k >> 1u) & 1u, k >> 2u));
        let c = cell.c * 2 + part;
        let at = within(cell, part);
        if at == NONE || open[at] == 0u {
            continue;
        }
        let faces = open[at];
        // Air within a coarse cell is no farther away for it than for the fine ones, while the
        // cells of a coarser grid are twice as far from each other. So it holds twice as much.
        // With less, corrections are too large, and the pressure at a surface runs away.
        parts[6] += f32(nearer(faces)) * select(1., 2., AIRY);
        for (var side = 0u; side < 6u; side++) {
            let width = f32((faces >> (side * 4u)) & 15u);
            let is_outer = part[side >> 1u] == i32(side & 1u);
            let next = spot(c + way(side));
            let ends = next == NONE || (WHOLE && open[next] == 0u);
            let is_air = AIRY && next != NONE && open[next] == 0u;
            if (ends && COARSE_WHOLE) || is_air {
                parts[6] += width * select(1., 2., AIRY);
            } else if is_outer {
                parts[side] += width * select(1., NEARER, ends);
            }
        }
    }
    var word = min(u32(parts[6] * 0.25 + 0.5), 255u) << 24u;
    for (var side = 0u; side < 6u; side++) {
        word |= min(u32(parts[side] * 0.25 + 0.5), 15u) << (side * 4u);
    }
    open[to] = word;
}
