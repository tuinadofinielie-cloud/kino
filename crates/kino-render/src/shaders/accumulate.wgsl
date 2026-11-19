// Flou de mouvement : ajoute une pose du calque, pondérée, à la somme des
// poses précédentes (alpha prémultiplié : la moyenne se fait pixel entier).

struct Params {
    weight: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
}

@group(0) @binding(0) var sum: texture_2d<f32>;
@group(0) @binding(1) var pose: texture_2d<f32>;
@group(0) @binding(2) var dst: texture_storage_2d<rgba16float, write>;
@group(0) @binding(3) var<uniform> p: Params;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(sum);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    textureStore(dst, id.xy, textureLoad(sum, id.xy, 0) + textureLoad(pose, id.xy, 0) * p.weight);
}
