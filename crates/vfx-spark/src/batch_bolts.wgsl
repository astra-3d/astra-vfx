@group(0) @binding(4) var<storage, read> limbs: array<vec2u>;

@compute @workgroup_size(64)
fn flash(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_index) lane: u32) {
    let piece = limbs[group.x];
    grow_piece(piece.x, piece.y + lane, group.x * 64u + lane);
}
