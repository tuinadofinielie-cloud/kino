// Mélange en lumière linéaire : à mi-parcours, la moitié de chaque image.

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let a = textureLoad(src, vec2<i32>(id.xy), 0);
    let b = textureLoad(next, vec2<i32>(id.xy), 0);
    textureStore(dst, vec2<i32>(id.xy), mix(a, b, info.progress));
}
