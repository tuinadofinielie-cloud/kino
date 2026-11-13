// Image décodée (sRGB 8 bits, alpha droit) → image de travail (lumière
// linéaire, alpha prémultiplié, 16 bits flottants). La texture source est en
// format sRGB : la carte fait elle-même la conversion vers le linéaire.

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var dst: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(src);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    let c = textureLoad(src, vec2<i32>(id.xy), 0);
    textureStore(dst, vec2<i32>(id.xy), vec4<f32>(c.rgb * c.a, c.a));
}
