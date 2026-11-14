@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let p = vec2<i32>(id.xy);
    let size = vec2<i32>(info.size);
    var q = p;
    switch params.keep {
        case 0u: { if (p.x >= size.x / 2) { q.x = size.x - 1 - p.x; } }
        case 1u: { if (p.x < size.x / 2) { q.x = size.x - 1 - p.x; } }
        case 2u: { if (p.y >= size.y / 2) { q.y = size.y - 1 - p.y; } }
        default: { if (p.y < size.y / 2) { q.y = size.y - 1 - p.y; } }
    }
    textureStore(dst, p, textureLoad(src, q, 0));
}
