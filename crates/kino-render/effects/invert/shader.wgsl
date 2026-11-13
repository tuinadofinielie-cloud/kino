// En sRGB : le gris moyen reste un gris moyen, comme dans les autres logiciels.
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let p = vec2<i32>(id.xy);
    let c = unpremultiply(textureLoad(src, p, 0));
    let s = clamp(to_srgb(c.rgb), vec3<f32>(0.0), vec3<f32>(1.0));
    let rgb = to_linear(mix(s, 1.0 - s, params.amount));
    textureStore(dst, p, premultiply(vec4<f32>(rgb, c.a)));
}
