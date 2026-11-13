// Image de travail (linéaire, prémultipliée) → sRGB 8 bits, alpha droit, pour
// l'affichage ou un fichier. Les formats de stockage ne peuvent pas être sRGB :
// la conversion est écrite ici.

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
    let c = textureLoad(src, vec2<i32>(id.xy), 0);
    let a = clamp(c.a, 0.0, 1.0);
    var rgb = vec3<f32>(0.0);
    if (a > 0.0) {
        rgb = c.rgb / a;
    }
    textureStore(dst, vec2<i32>(id.xy), vec4<f32>(to_srgb(rgb.r), to_srgb(rgb.g), to_srgb(rgb.b), a));
}
