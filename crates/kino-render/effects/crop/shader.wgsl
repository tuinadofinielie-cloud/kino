// Un pixel est gardé si son centre est dans la zone restante.
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let p = vec2<i32>(id.xy);
    let uv = uv_of(id);
    let keep = uv.x >= params.left && uv.x <= 1.0 - params.right && uv.y >= params.top && uv.y <= 1.0 - params.bottom;
    textureStore(dst, p, select(vec4<f32>(0.0), textureLoad(src, p, 0), keep));
}
