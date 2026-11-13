@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let at = vec2<i32>(id.xy) - vec2<i32>(round(params.offset));
    var c = vec4<f32>(0.0);
    if (all(at >= vec2<i32>(0)) && all(vec2<f32>(at) < info.size)) {
        c = textureLoad(src, at, 0);
    }
    textureStore(dst, vec2<i32>(id.xy), c);
}
