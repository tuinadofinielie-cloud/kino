// Distance au centre : 0 au centre, 1 dans les coins, quelle que soit la forme de l'image.
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let p = vec2<i32>(id.xy);
    let c = textureLoad(src, p, 0);
    let d = length((uv_of(id) - 0.5) * 2.0) / sqrt(2.0);
    let dark = params.amount * smoothstep(params.size, params.size + max(params.softness, 0.0001), d);
    textureStore(dst, p, vec4<f32>(c.rgb * (1.0 - dark), c.a));
}
