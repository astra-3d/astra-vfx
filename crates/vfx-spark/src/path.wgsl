// Where each particle was, for trails that bend. All write their place into the same row at the
// same moment, and the rows go round. So nothing has to be shifted, and one number says for all
// of them which row is the newest.
struct Trace {
    mask: u32,
    first: u32,
    count: u32,
    // Where in the ring to write, and how many rows there are.
    row: u32,
    rows: u32,
}
struct Spark {
    place: vec3<f32>,
    age: f32,
    speed: vec3<f32>,
    life: f32,
}
@group(0) @binding(0) var<uniform> trace: Trace;
@group(0) @binding(1) var<storage, read> sparks: array<Spark>;
// Three numbers for each row of each particle.
@group(0) @binding(2) var<storage, read_write> path: array<f32>;

fn write(spark: u32, row: u32, p: vec3<f32>) {
    let at = (spark * trace.rows + row) * 3u;
    path[at] = p.x;
    path[at + 1u] = p.y;
    path[at + 2u] = p.z;
}
// Those that just started were nowhere else.
@compute @workgroup_size(64)
fn begin(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x < trace.count {
        let at = (trace.first + id.x) & trace.mask;
        for (var row = 0u; row < trace.rows; row++) {
            write(at, row, sparks[at].place);
        }
    }
}
@compute @workgroup_size(64)
fn note(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x < trace.count {
        let at = (trace.first + id.x) & trace.mask;
        write(at, trace.row, sparks[at].place);
    }
}
