// Running sums of any length: groups of 1024 are added up, level by level, and on the way
// back every group starts from the sum before it.
alias Sum = u32;

@group(0) @binding(0) var<storage, read> count: u32;
@group(0) @binding(1) var<storage, read_write> data: array<u32>;
@group(0) @binding(2) var<storage, read_write> above: array<u32>;

fn value(i: u32) -> u32 {
    if i < count {
        return data[i];
    }
    return 0u;
}

@compute @workgroup_size(256)
fn reduce(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let at = group.x * 1024u + i * 4u;
    let s = sums(i, value(at) + value(at + 1u) + value(at + 2u) + value(at + 3u));
    if i == 0u {
        above[group.x] = s.all;
    }
}

fn spread(at: u32, i: u32, start: u32) {
    let v = vec4(value(at), value(at + 1u), value(at + 2u), value(at + 3u));
    var sum = start + sums(i, v.x + v.y + v.z + v.w).before;
    for (var k = 0u; k < 4u; k++) {
        if at + k < count {
            data[at + k] = sum;
        }
        sum += v[k];
    }
}

@compute @workgroup_size(256)
fn scan(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    spread(group.x * 1024u + i * 4u, i, above[group.x]);
}

// The highest level is one group.
@compute @workgroup_size(256)
fn top(@builtin(local_invocation_index) i: u32) {
    spread(i * 4u, i, 0u);
}
