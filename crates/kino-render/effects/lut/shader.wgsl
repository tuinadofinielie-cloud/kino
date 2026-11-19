// Table de couleurs 3D : la couleur sRGB de chaque pixel est cherchée dans
// la table (interpolation trilinéaire, `lut_lookup` du préambule), puis mélangée à
// l'originale selon `amount`.

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let p = vec2<i32>(id.xy);
    let original = textureLoad(src, p, 0);
    if (params.file == 0u) {
        textureStore(dst, p, original);
        return;
    }
    let c = unpremultiply(original);
    let graded = to_linear(lut_lookup(to_srgb(c.rgb)));
    textureStore(dst, p, premultiply(vec4<f32>(mix(c.rgb, graded, params.amount), c.a)));
}
