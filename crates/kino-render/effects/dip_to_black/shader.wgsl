// Première moitié : du clip précédent vers le noir ; seconde : du noir vers le suivant.

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let via = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    var out: vec4<f32>;
    if (info.progress < 0.5) {
        out = mix(textureLoad(src, vec2<i32>(id.xy), 0), via, info.progress * 2.0);
    } else {
        out = mix(via, textureLoad(next, vec2<i32>(id.xy), 0), info.progress * 2.0 - 1.0);
    }
    textureStore(dst, vec2<i32>(id.xy), out);
}
