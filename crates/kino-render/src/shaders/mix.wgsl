// Transition entre deux images de même taille (prémultipliées, linéaires).
// mode 0 : fondu enchaîné ; mode 1 : passage par une couleur (`via`), la
// première moitié vers elle, la seconde depuis elle.

struct Params {
    via: vec4<f32>,
    progress: f32,
    mode: u32,
    _pad0: u32,
    _pad1: u32,
}

@group(0) @binding(0) var a: texture_2d<f32>;
@group(0) @binding(1) var b: texture_2d<f32>;
@group(0) @binding(2) var dst: texture_storage_2d<rgba16float, write>;
@group(0) @binding(3) var<uniform> p: Params;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(a);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    let ca = textureLoad(a, vec2<i32>(id.xy), 0);
    let cb = textureLoad(b, vec2<i32>(id.xy), 0);
    var out: vec4<f32>;
    if (p.mode == 1u) {
        if (p.progress < 0.5) {
            out = mix(ca, p.via, p.progress * 2.0);
        } else {
            out = mix(p.via, cb, p.progress * 2.0 - 1.0);
        }
    } else {
        out = mix(ca, cb, p.progress);
    }
    textureStore(dst, vec2<i32>(id.xy), out);
}
