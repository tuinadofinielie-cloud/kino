// Contraste autour du gris moyen (0,18 en lumière linéaire), puis luminosité.
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let p = vec2<i32>(id.xy);
    let c = unpremultiply(textureLoad(src, p, 0));
    let rgb = max((c.rgb - 0.18) * (1.0 + params.contrast) + 0.18 + params.brightness, vec3<f32>(0.0));
    textureStore(dst, p, premultiply(vec4<f32>(rgb, c.a)));
}
