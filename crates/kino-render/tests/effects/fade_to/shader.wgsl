@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    var out: vec4<f32>;
    if (info.progress < 0.5) {
        out = mix(textureLoad(src, vec2<i32>(id.xy), 0), params.color, info.progress * 2.0);
    } else {
        out = mix(params.color, textureLoad(next, vec2<i32>(id.xy), 0), info.progress * 2.0 - 1.0);
    }
    textureStore(dst, vec2<i32>(id.xy), out);
}
