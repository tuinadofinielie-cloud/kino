@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let p = vec2<i32>(id.xy);
    let c = textureLoad(src, p, 0);
    let y = luma(c.rgb);
    textureStore(dst, p, vec4<f32>(max(mix(vec3<f32>(y), c.rgb, params.amount), vec3<f32>(0.0)), c.a));
}
