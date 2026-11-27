// Flou de mouvement en une passe : le calque lu à chacune de ses poses dans
// l'obturateur (une transformation et une opacité par pose), la moyenne écrite
// sur du transparent. Lumière linéaire, alpha prémultiplié ; même lecture que
// `composite.wgsl` (hors du calque : transparent).

struct Pose {
    // Coordonnées du calque (0..1) = (dot(x.xyz, pos), dot(y.xyz, pos)) ; x.w : opacité.
    x: vec4<f32>,
    y: vec4<f32>,
}

struct Params {
    // Couleur d'un calque uni (prémultipliée), si `solid` vaut 1.
    color: vec4<f32>,
    count: u32,
    solid: u32,
    // 1 / nombre de poses de l'obturateur (une pose sans calque compte pour du transparent).
    weight: f32,
    _pad: u32,
    poses: array<Pose, 32>,
}

@group(0) @binding(0) var layer: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
@group(0) @binding(2) var dst: texture_storage_2d<rgba16float, write>;
@group(0) @binding(3) var<uniform> p: Params;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(dst);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    let pos = vec3<f32>(f32(id.x) + 0.5, f32(id.y) + 0.5, 1.0);
    var sum = vec4<f32>(0.0);
    for (var i = 0u; i < p.count; i = i + 1u) {
        let pose = p.poses[i];
        let uv = vec2<f32>(dot(pose.x.xyz, pos), dot(pose.y.xyz, pos));
        if (all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0))) {
            var s = p.color;
            if (p.solid == 0u) {
                s = textureSampleLevel(layer, smp, uv, 0.0);
            }
            sum = sum + s * pose.x.w;
        }
    }
    textureStore(dst, vec2<i32>(id.xy), sum * p.weight);
}
