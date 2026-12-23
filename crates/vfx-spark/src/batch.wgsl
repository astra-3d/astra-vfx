// A workgroup owns one nonempty portion of a page. Birth numbers are local
// to the emitter and independent of allocation order.
struct Work {
    params: Step,
    source: u32,
    force: u32,
    body: u32,
    rows: u32,
    row: u32,
    due: u32,
    side: u32,
    moving: u32,
    turn: vec4f,
    ground: vec4f,
    axes: vec4f,
}
struct Range {
    work: u32,
    first: u32,
    slot: u32,
    count: u32,
    path: u32,
}
var<private> step_: Step;
@group(0) @binding(0) var<storage, read> work: array<Work>;
@group(0) @binding(1) var<storage, read_write> sparks: array<Spark>;
@group(0) @binding(2) var<storage, read> bodies: array<Body>;
@group(0) @binding(3) var<storage, read> sources: array<Source>;
@group(0) @binding(4) var<storage, read> forces: array<Force>;
@group(0) @binding(5) var<storage, read> ranges: array<Range>;
@group(0) @binding(6) var<storage, read_write> history: array<f32>;

@compute @workgroup_size(64)
fn fly(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_index) lane: u32) {
    let span = ranges[group.x];
    if lane >= span.count { return; }
    let job = work[span.work];
    step_ = job.params;
    let number = span.first + lane;
    let at = span.slot + lane;
    let i = number - step_.first;
    let old = step_.count - step_.fresh;
    var s: Spark;
    if i >= old {
        s = born(i - old, job.source);
        if job.moving != 0u {
            s.place = step_.origin + turned(job.turn, s.place);
            s.speed = turned(job.turn, s.speed);
        }
    } else {
        s = sparks[at];
    }
    let before = s.place;
    s = advance(s, number, vec4f(0.), job.force, job.body);
    if HAS_GROUND && job.side > 1u && s.age < abs(s.life) {
        s = contact(job, before, s);
    }
    sparks[at] = s;
    if job.rows > 0u && (i >= old || job.due != 0u) {
        let start = select(job.row, 0u, i >= old);
        let end = select(start + 1u, job.rows, i >= old);
        for (var row = start; row < min(end, 24u); row++) {
            let base = (span.path + lane * job.rows + row) * 3u;
            history[base] = s.place.x;
            history[base+1u] = s.place.y;
            history[base+2u] = s.place.z;
        }
    }
}
