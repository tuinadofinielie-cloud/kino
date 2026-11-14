// Image de travail (linéaire, prémultipliée) → image d'écran : posée sur du
// noir, opaque, encodée en sRGB dans une texture rgba8unorm : le format des
// textures d'egui, qui l'affiche donc telle quelle.

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var dst: texture_storage_2d<rgba8unorm, write>;

fn to_srgb(x: f32) -> f32 {
    let v = clamp(x, 0.0, 1.0);
    if (v <= 0.0031308) {
        return 12.92 * v;
    }
    return 1.055 * pow(v, 1.0 / 2.4) - 0.055;
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(src);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    // Prémultiplié : sur du noir, la couleur est déjà la bonne.
    let c = textureLoad(src, vec2<i32>(id.xy), 0);
    textureStore(dst, vec2<i32>(id.xy), vec4<f32>(to_srgb(c.r), to_srgb(c.g), to_srgb(c.b), 1.0));
}
