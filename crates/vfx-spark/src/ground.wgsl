// Each triangle lies between consecutive integer x, z and x-z lines.
// Test the two ends of that interval against its plane. A ridge can be
// crossed even when both ends of the full step are above the ground.
override HAS_GROUND: bool = false;
@group(0) @binding(7) var<storage, read> land: array<f32>;

fn contact(job: Work, before: vec3f, moved: Spark) -> Spark {
    let start = turned(job.axes, before) + job.ground.xyz;
    let finish = turned(job.axes, moved.place) + job.ground.xyz;
    let cell = job.params.cell;
    let a = start.xz / cell;
    let b = finish.xz / cell;
    var s = moved;
    // Outside the resident grid, or more than eight cells in one step,
    // retire this candidate. Never read a missing tile or tunnel through it.
    if any(min(a,b) < vec2f(0.)) || any(max(a,b) > vec2f(f32(job.side - 1u))) ||
       dot(abs(b-a), vec2f(1.)) > 7. {
        s.life = 0.;
        return s;
    }
    let origin = vec3f(a, a.x - a.y);
    let delta = vec3f(b, b.x - b.y) - origin;
    let positive = delta > vec3f(0.);
    let edge = select(ceil(origin) - 1., floor(origin) + 1., positive);
    let stride = 1. / max(abs(delta), vec3f(1e-20));
    var next = abs(edge - origin) * stride;
    var lo = 0.;
    for (var i = 0u; i < 18u; i++) {
        let hi = min(1., min(next.x, min(next.y, next.z)));
        let mid = mix(a, b, (lo + hi) * 0.5);
        let tile = min(vec2u(mid), vec2u(job.side - 2u));
        let base = tile.y * job.side + tile.x;
        let uv = mid - vec2f(tile);
        let h = land[base];
        let far = land[base + job.side + 1u];
        var slope: vec2f;
        if uv.x > uv.y {
            let east = land[base + 1u];
            slope = vec2f(east - h, far - east);
        } else {
            let south = land[base + job.side];
            slope = vec2f(far - south, south - h);
        }
        let d0 = mix(start.y, finish.y, lo) - h - dot(slope, mix(a,b,lo) - vec2f(tile));
        let d1 = mix(start.y, finish.y, hi) - h - dot(slope, mix(a,b,hi) - vec2f(tile));
        if d1 < 0. || d0 < 0. {
            let t = mix(lo, hi, saturate(max(d0, 0.) / max(d0-d1, 1e-15)));
            var hit = mix(start, finish, t);
            hit.y = h + dot(slope, hit.xz / cell - vec2f(tile)) + 0.0001;
            let inverse = vec4f(-job.axes.xyz, job.axes.w);
            let normal = turned(inverse, normalize(vec3f(-slope.x, cell, -slope.y)));
            s.place = turned(inverse, hit - job.ground.xyz);
            if dot(s.speed, normal) < 0. {
                s.speed = reflect(s.speed, normal) * job.params.bounce;
            }
            return s;
        }
        if hi >= 1. { break; }
        next += select(vec3f(0.), stride, next <= vec3f(hi));
        lo = hi;
    }
    return s;
}
