@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let c = textureLoad(src, vec2<i32>(id.xy), 0);
    let tinted = vec4<f32>(params.color.rgb * c.a, c.a);
    textureStore(dst, vec2<i32>(id.xy), mix(c, tinted, params.amount));
}
