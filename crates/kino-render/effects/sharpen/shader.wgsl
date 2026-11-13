// Masque flou : on ajoute l'écart entre le pixel et la moyenne de ses voisins.
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let p = vec2<i32>(id.xy);
    let c = textureLoad(src, p, 0);
    let uv = uv_of(id);
    let o = params.radius / info.size;
    let around = (textureSampleLevel(src, smp, uv + vec2<f32>(o.x, 0.0), 0.0)
        + textureSampleLevel(src, smp, uv - vec2<f32>(o.x, 0.0), 0.0)
        + textureSampleLevel(src, smp, uv + vec2<f32>(0.0, o.y), 0.0)
        + textureSampleLevel(src, smp, uv - vec2<f32>(0.0, o.y), 0.0)) * 0.25;
    let out = c + params.amount * (c - around);
    textureStore(dst, p, vec4<f32>(max(out.rgb, vec3<f32>(0.0)), clamp(out.a, 0.0, 1.0)));
}
