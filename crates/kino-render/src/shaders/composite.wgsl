// Pose un calque sur l'image déjà composée : transformation (position,
// échelle, rotation, ancrage), opacité, mode de fusion. Tout est en lumière
// linéaire, alpha prémultiplié.

struct Params {
    // Coordonnées du calque (0..1) = to_uv * (x, y, 1), pour le centre de
    // chaque pixel de sortie : l'inverse de la transformation du calque.
    to_uv_x: vec4<f32>,
    to_uv_y: vec4<f32>,
    // Couleur d'un calque uni (prémultipliée), si `solid` vaut 1.
    color: vec4<f32>,
    opacity: f32,
    blend: u32,
    solid: u32,
    _pad: u32,
}

@group(0) @binding(0) var base: texture_2d<f32>;
@group(0) @binding(1) var layer: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;
@group(0) @binding(3) var dst: texture_storage_2d<rgba16float, write>;
@group(0) @binding(4) var<uniform> p: Params;

// Formules de fusion séparables du W3C (Compositing and Blending), sur des
// couleurs non prémultipliées : `b` dessous, `s` le calque.
fn blend_channel(mode: u32, b: f32, s: f32) -> f32 {
    switch mode {
        case 1u: { return b + s; }                       // add
        case 2u: { return b * s; }                       // multiply
        case 3u: { return b + s - b * s; }               // screen
        case 4u: {                                       // overlay
            if (b <= 0.5) { return 2.0 * b * s; }
            return 1.0 - 2.0 * (1.0 - b) * (1.0 - s);
        }
        case 5u: { return min(b, s); }                   // darken
        case 6u: { return max(b, s); }                   // lighten
        case 7u: { return abs(b - s); }                  // difference
        default: { return s; }                           // normal
    }
}

fn unpremultiply(c: vec4<f32>) -> vec3<f32> {
    if (c.a <= 0.0) { return vec3<f32>(0.0); }
    return max(c.rgb / c.a, vec3<f32>(0.0));
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(base);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    let pos = vec3<f32>(f32(id.x) + 0.5, f32(id.y) + 0.5, 1.0);
    let uv = vec2<f32>(dot(p.to_uv_x.xyz, pos), dot(p.to_uv_y.xyz, pos));
    var s = vec4<f32>(0.0);
    if (all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0))) {
        if (p.solid == 1u) {
            s = p.color;
        } else {
            s = textureSampleLevel(layer, smp, uv, 0.0);
        }
    }
    s = s * p.opacity;
    let b = textureLoad(base, vec2<i32>(id.xy), 0);

    let cb = unpremultiply(b);
    let cs = unpremultiply(s);
    let mixed = vec3<f32>(
        blend_channel(p.blend, cb.r, cs.r),
        blend_channel(p.blend, cb.g, cs.g),
        blend_channel(p.blend, cb.b, cs.b),
    );
    let rgb = (1.0 - s.a) * b.rgb + (1.0 - b.a) * s.rgb + s.a * b.a * mixed;
    let a = s.a + b.a * (1.0 - s.a);
    textureStore(dst, vec2<i32>(id.xy), vec4<f32>(rgb, a));
}
