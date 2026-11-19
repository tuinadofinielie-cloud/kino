// Cache de piste : le calque n'est visible que là où le cache (le calque de
// la piste juste au-dessus, rendu seul) est opaque (alpha) ou clair (luma).
// Les deux images ont la taille de la sortie ; alpha prémultiplié, linéaire.

struct Params {
    // 0 alpha, 1 alpha inversé, 2 luma, 3 luma inversé.
    mode: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
}

@group(0) @binding(0) var layer: texture_2d<f32>;
@group(0) @binding(1) var matte: texture_2d<f32>;
@group(0) @binding(2) var dst: texture_storage_2d<rgba16float, write>;
@group(0) @binding(3) var<uniform> p: Params;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(layer);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    let m = textureLoad(matte, id.xy, 0);
    var k = m.a;
    if (p.mode >= 2u) {
        // Luminance du cache posé sur du noir (couleur prémultipliée), Rec. 709 linéaire.
        k = dot(m.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    }
    k = clamp(k, 0.0, 1.0);
    if (p.mode == 1u || p.mode == 3u) {
        k = 1.0 - k;
    }
    textureStore(dst, id.xy, textureLoad(layer, id.xy, 0) * k);
}
