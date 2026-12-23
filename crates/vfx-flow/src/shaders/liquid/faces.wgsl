// From cells to the flow through their faces, and what the pressure has to make true.
@group(0) @binding(0) var<uniform> step_: Step;
@group(0) @binding(1) var<storage, read> map_old: array<u32>;
@group(0) @binding(2) var<storage, read> map: array<u32>;
@group(0) @binding(3) var<storage, read> places: array<u32>;
@group(0) @binding(4) var<storage, read> cells: array<u32>;
@group(0) @binding(5) var<storage, read_write> before: array<vec2<u32>>;
@group(0) @binding(6) var<storage, read_write> flow: array<vec2<u32>>;
@group(0) @binding(7) var<storage, read> from_: array<vec2<u32>>;
@group(0) @binding(9) var<storage, read> pressure_old: array<f32>;
@group(0) @binding(10) var<storage, read_write> pressure: array<f32>;
@group(0) @binding(11) var<storage, read_write> sides: array<f32>;
@group(0) @binding(12) var<storage, read_write> open: array<u32>;
@group(0) @binding(13) var<storage, read> bodies: array<Body>;
@group(0) @binding(14) var<storage, read> skin: array<u32>;
@group(0) @binding(15) var<storage, read> forces: array<Force>;

fn spot(c: vec3<i32>) -> u32 {
    if is_outside(c) {
        return NONE;
    }
    let id = map[block_number(c >> vec3(3u))];
    return select((id - 1u) * 512u + in_block(c), NONE, id == 0u);
}
// The cell d away from the one at `at`, whose place in its block is k.
fn next_to(at: u32, c: vec3<i32>, d: vec3<i32>) -> u32 {
    let k = (c & vec3(7)) + d;
    if all(k >= vec3(0)) && all(k < vec3(8)) {
        return at + u32(d.x + 8 * d.y + 64 * d.z);
    }
    return spot(c + d);
}
fn drops_in(at: u32) -> u32 {
    if at == NONE {
        return 0u;
    }
    return cells[at * 7u] & 0xffffu;
}

@compute @workgroup_size(256)
fn faces(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let cell = near_cell(group.x, i);
    if !cell.is_there {
        return;
    }
    let at = cell.at;
    let c = cell.c;
    var sum = vec3(0.);
    var all_ = vec3(0.);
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
        let many = f32(w & 0xffffu);
        let yz = cells[other * 7u + 1u];
        let middle = vec3(f32(w >> 16u), f32(yz & 0xffffu), f32(yz >> 16u)) / (many * 255.);
        let p = vec3<f32>(d) + middle;
        // How near it is to the middle of a cell along each axis, and to its lower face.
        let near = max(1. - abs(p - 0.5), vec3(0.));
        let edge = max(1. - abs(p), vec3(0.));
        let share = vec3(edge.x * near.y * near.z, near.x * edge.y * near.z, near.x * near.y * edge.z);
        let v = vec3(
            f32(bitcast<i32>(cells[other * 7u + 2u])),
            f32(bitcast<i32>(cells[other * 7u + 3u])),
            f32(bitcast<i32>(cells[other * 7u + 4u])),
        ) / 4096.;
        // The speeds are sums already.
        sum += v * share;
        all_ += many * share;
    }
    var f = Faces(vec3(0.), 0u);
    for (var k = 0u; k < 3u; k++) {
        if all_[k] > 1e-3 {
            f.v[k] = sum[k] / all_[k];
            f.known |= 1u << (k * 2u);
        }
    }
    before[at] = packed(f);
    if f.known != 0u {
        let p = metres(vec3<f32>(c) + 0.5);
        var slow = 0.;
        for (var k = 0u; k < step_.forces; k++) {
            let force = forces[k];
            if works(force, p) {
                if force.kind == SLOW {
                    slow += force.strength;
                } else {
                    f.v += push(force, p, step_.time) * step_.dt;
                }
            }
        }
        f.v *= exp(-slow * step_.dt);
        if step_.is_painted == 2u && drops_in(at) > 0u {
            // What is cold is solid.
            f.v *= smoothstep(0.1, 0.32, heat_in(cells[at * 7u], cells[at * 7u + 5u]));
        }
    }
    flow[at] = packed(f);
}

// What is thick evens out its speeds. A round may take more than what is stable alone, if others
// take less: so eight of them do the work of thirty (super time stepping).
override SHARE: f32 = 0.;
@compute @workgroup_size(256)
fn thicken(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 256u + i;
    var f = unpacked(from_[at]);
    if f.known != 0u {
        let c = block_at(places[at >> 9u]) * 8 + cell_of(at);
        var sum = vec3(0.);
        var all_ = vec3(0.);
        for (var side = 0u; side < 6u; side++) {
            let other = next_to(at, c, axis_of(side >> 1u) * (i32(side & 1u) * 2 - 1));
            if other != NONE {
                let g = unpacked(from_[other]);
                let there = vec3<f32>(vec3(g.known & 1u, (g.known >> 2u) & 1u, (g.known >> 4u) & 1u));
                sum += g.v * there;
                all_ += there;
            }
        }
        var thick = step_.thick * SHARE;
        if step_.is_painted == 2u {
            // What is hot is thinner than the crust.
            thick *= mix(1., 0.1, heat_in(cells[at * 7u], cells[at * 7u + 5u]));
        }
        f.v = mix(f.v, select(f.v, sum / max(all_, vec3(1.)), all_ > vec3(0.)), thick);
    }
    flow[at] = packed(f);
}

// How far the last step's surface was from a cell.
fn skin_at(c: vec3<i32>) -> f32 {
    if is_outside(c) {
        return 1.5;
    }
    let id = map_old[block_number(c >> vec3(3u))];
    if id == 0u {
        return 1.5;
    }
    return unpack2x16float(skin[(id - 1u) * 512u + in_block(c)]).x;
}
// The flow at a cell, with that of another where it is not known.
fn flow_near(at: u32, c: vec3<i32>, d: vec3<i32>, v: vec3<f32>) -> vec3<f32> {
    let other = next_to(at, c, d);
    if other == NONE {
        return v;
    }
    let f = unpacked(from_[other]);
    return select(v, f.v, vec3(f.known & 3u, (f.known >> 2u) & 3u, (f.known >> 4u) & 3u) != vec3(0u));
}
// How much the surface bulges at a cell, from -1 to 1 for each cell. There is the surface of the
// last step, so it is looked for where the liquid comes from. Then it is taken as it will be
// after this step, by how the flow around bends it: pulling at where it was would push waves
// further each time, and this calms them. Only how it bends along itself counts, as `skin` is no
// true distance deep inside.
fn bulge(at: u32, c: vec3<i32>) -> f32 {
    var is_beside = false;
    for (var side = 0u; side < 6u && !is_beside; side++) {
        is_beside = drops_in(next_to(at, c, axis_of(side >> 1u) * (i32(side & 1u) * 2 - 1))) == 0u;
    }
    if !is_beside {
        return 0.;
    }
    let v = unpacked(from_[at]).v;
    let scale = step_.dt / step_.cell;
    let was = c - vec3<i32>(round(v * scale));
    let mid = skin_at(was);
    if abs(mid) > 1. {
        return 0.;
    }
    var slope = vec3(0.);
    var bend = vec3(0.);
    for (var k = 0u; k < 3u; k++) {
        let a = skin_at(was - axis_of(k));
        let b = skin_at(was + axis_of(k));
        slope[k] = (b - a) * 0.5;
        bend[k] = a + b - 2. * mid;
    }
    let steep = length(slope);
    if steep < 0.2 {
        return 0.;
    }
    for (var k = 0u; k < 3u; k++) {
        let d = axis_of(k);
        bend[k] -= dot(flow_near(at, c, d, v) + flow_near(at, c, -d, v) - 2. * v, slope) * scale;
    }
    // Across xy, xz and yz.
    var twist = vec3(0.);
    for (var k = 0u; k < 3u; k++) {
        let x = axis_of(k >> 1u);
        let y = axis_of(1u + ((k + 1u) >> 1u));
        let turn = flow_near(at, c, x + y, v) + flow_near(at, c, -x - y, v)
            - flow_near(at, c, x - y, v) - flow_near(at, c, y - x, v);
        twist[k] = (skin_at(was + x + y) + skin_at(was - x - y)
            - skin_at(was + x - y) - skin_at(was - x + y) - dot(turn, slope) * scale) * 0.25;
    }
    let n = slope / steep;
    let along = dot(n * n, bend) + 2. * (n.x * n.y * twist.x + n.x * n.z * twist.y + n.y * n.z * twist.z);
    return clamp((bend.x + bend.y + bend.z - along) / steep, -1., 1.);
}
// The pressure of tension in a cell of air beside liquid. It is the mean of the liquid around, as
// wrinkles as small as a cell would swing faster than steps can follow.
fn tension_at(at: u32, c: vec3<i32>) -> f32 {
    var is_beside = false;
    for (var side = 0u; side < 6u && !is_beside; side++) {
        let other = next_to(at, c, axis_of(side >> 1u) * (i32(side & 1u) * 2 - 1));
        if other != NONE {
            is_beside = open[other] != 0u;
        }
    }
    if !is_beside {
        return 0.;
    }
    var sum = 0.;
    var all_ = 0.;
    for (var n = 0; n < 27; n++) {
        let other = next_to(at, c, vec3(n % 3, n / 3 % 3, n / 9) - 1);
        if other == NONE {
            continue;
        }
        let bent = bitcast<i32>(open[other]) >> 24u;
        // Air has none, and those deep inside neither.
        if bent != 0 {
            sum += f32(bent);
            all_ += 1.;
        }
    }
    return sum / max(all_, 1.) / 127. * step_.pull;
}
// Which cells are liquid, and how open their faces are, as for gas. Where there is air, the
// pressure is that of tension. The last 8 bits tell how much the surface bulges.
@compute @workgroup_size(256)
fn openings(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let cell = near_cell(group.x, i);
    if !cell.is_there {
        return;
    }
    let at = cell.at;
    if drops_in(at) == 0u {
        open[at] = 0u;
        return;
    }
    let c = cell.c;
    var bent = 0u;
    if step_.pull > 0. {
        bent = bitcast<u32>(i32(round(bulge(at, c) * 127.))) << 24u;
    }
    if step_.colliders == 0u {
        open[at] = 0x888888u | bent;
        return;
    }
    var word = 0u;
    for (var side = 0u; side < 6u; side++) {
        let face = vec3<f32>(c * 2 + 1 + axis_of(side >> 1u) * (i32(side & 1u) * 2 - 1)) * 0.5;
        let p = metres(face);
        var width = 1.;
        for (var k = 0u; k < step_.colliders && width > 0.; k++) {
            let b = bodies[k];
            let q = seen(b, p);
            let far = away(b, q) / step_.cell;
            if far < 1. {
                // A face that a wall cuts is open in part. One that lies along the wall is
                // open or closed, or liquid would seep through a floor between two cells.
                let n = turned(b.turn, outwards(b, q))[side >> 1u];
                let across = max(sqrt(max(1. - n * n, 0.)), 0.04);
                width = min(width, clamp(0.5 + (far - 0.02) / across, 0., 1.));
            }
        }
        word |= u32(width * 8. + 0.5) << (side * 4u);
    }
    // One between walls alone is none.
    open[at] = select(word | bent, 0u, word == 0u);
}
@compute @workgroup_size(256)
fn carry(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let cell = near_cell(group.x, i);
    if !cell.is_there {
        return;
    }
    let at = cell.at;
    var p = 0.;
    if open[at] != 0u {
        let id = map_old[block_number(cell.c >> vec3(3u))];
        if id != 0u {
            p = pressure_old[(id - 1u) * 512u + (at & 511u)];
        }
    } else if step_.pull > 0. {
        // The levels leave this as it is, and take it for what is outside.
        p = tension_at(at, cell.c);
    }
    pressure[at] = p;
}
// The share of what is too much that has to leave in a step.
const PART = 0.12;
@compute @workgroup_size(256)
fn gather_sides(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let cell = near_cell(group.x, i);
    if !cell.is_there {
        return;
    }
    let at = cell.at;
    let faces = open[at];
    if faces == 0u {
        sides[at] = 0.;
        return;
    }
    let c = cell.c;
    let v = unpacked(flow[at]).v;
    var out = 0.;
    let mine = f32(drops_in(at));
    // Of this cell and those next to it, as the number in one alone is mostly chance.
    var many = mine * 2.;
    var all_ = 2.;
    var is_within = true;
    for (var side = 0u; side < 6u; side++) {
        let k = side >> 1u;
        let is_high = (side & 1u) == 1u;
        let width = f32((faces >> (side * 4u)) & 15u) * 0.125;
        let next = next_to(at, c, axis_of(k) * (i32(is_high) * 2 - 1));
        if is_high {
            if next != NONE {
                out += unpacked(flow[next]).v[k] * width;
            }
        } else {
            out -= v[k] * width;
        }
        if width > 0. {
            let there = f32(drops_in(next));
            many += there * width;
            all_ += width;
            is_within &= there > 0.;
        }
    }
    // Drops drift together over time. Where they are too many, they part again, and within the
    // liquid they also close up.
    let much = select(mine, many / all_, is_within) / FULL - 1.;
    var part = clamp(much, 0., 1.);
    if is_within {
        part = clamp(much, -0.5, 1.);
    }
    sides[at] = out - part * PART * step_.cell / step_.dt;
}

@compute @workgroup_size(256)
fn press(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let cell = near_cell(group.x, i);
    if !cell.is_there {
        return;
    }
    let at = cell.at;
    let c = cell.c;
    var f = unpacked(flow[at]);
    f.known = 0u;
    for (var k = 0u; k < 3u; k++) {
        let other = next_to(at, c, -axis_of(k));
        var width = 0u;
        var is_wet = false;
        if open[at] != 0u {
            width = (open[at] >> (k * 8u)) & 15u;
            is_wet = true;
        } else if other != NONE {
            if open[other] != 0u {
                width = (open[other] >> (k * 8u + 4u)) & 15u;
                is_wet = true;
            }
        }
        if !is_wet {
            continue;
        }
        f.known |= 1u << (k * 2u);
        if width == 0u {
            f.v[k] = 0.;
            continue;
        }
        var there = 0.;
        if other != NONE {
            there = pressure[other];
        }
        f.v[k] -= pressure[at] - there;
    }
    flow[at] = packed(f);
}
// Faces in the air take the speed of those next to them, for drops that fly there.
override ROUND: u32 = 1;
@compute @workgroup_size(256)
fn extend(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let cell = near_cell(group.x, i);
    if !cell.is_there {
        return;
    }
    let at = cell.at;
    var f = unpacked(flow[at]);
    if how_known(f.known, 0u) != 0u && how_known(f.known, 1u) != 0u && how_known(f.known, 2u) != 0u {
        return;
    }
    let c = cell.c;
    var sum = vec3(0.);
    var all_ = vec3(0.);
    for (var side = 0u; side < 6u; side++) {
        let other = next_to(at, c, axis_of(side >> 1u) * (i32(side & 1u) * 2 - 1));
        if other == NONE {
            continue;
        }
        let g = unpacked(flow[other]);
        for (var k = 0u; k < 3u; k++) {
            // Not those that this very round finds, whose time to be read is not certain.
            let how = how_known(g.known, k);
            if how != 0u && how <= ROUND {
                sum[k] += g.v[k];
                all_[k] += 1.;
            }
        }
    }
    var is_new = false;
    for (var k = 0u; k < 3u; k++) {
        if how_known(f.known, k) == 0u && all_[k] > 0. {
            f.v[k] = sum[k] / all_[k];
            f.known |= (ROUND + 1u) << (k * 2u);
            is_new = true;
        }
    }
    if is_new {
        flow[at] = packed(f);
    }
}
