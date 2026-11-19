// Oscilloscopes, second temps : les comptes deviennent une image 512 × 256
// (à gauche la forme d'onde, à droite le vecteurscope). La luminosité d'une
// case suit le logarithme de son compte : quelques pixels se voient, une
// grande plage unie ne sature pas tout.

struct Params {
    // Pixels comptés par case si l'image était répartie également.
    even_waveform: f32,
    even_vector: f32,
    _pad0: f32,
    _pad1: f32,
}

@group(0) @binding(0) var<storage, read> counts: array<u32>;
@group(0) @binding(1) var dst: texture_storage_2d<rgba16float, write>;
@group(0) @binding(2) var<uniform> p: Params;

fn glow(count: u32, even: f32) -> f32 {
    if (count == 0u) {
        return 0.0;
    }
    return clamp(0.25 + 0.3 * log2(1.0 + f32(count) / max(even, 1e-6)), 0.0, 1.0);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= 512u || id.y >= 256u) {
        return;
    }
    var color = vec3<f32>(0.0);
    if (id.x < 256u) {
        let k = glow(counts[id.y * 256u + id.x], p.even_waveform);
        color = vec3<f32>(0.35, 1.0, 0.45) * k;
    } else {
        // Chaque case grossie à 3 × 3 : une couleur unie (une seule case) reste visible.
        let u = i32(id.x) - 256;
        var most = 0u;
        for (var dy = -1; dy <= 1; dy++) {
            for (var dx = -1; dx <= 1; dx++) {
                let x = clamp(u + dx, 0, 255);
                let y = clamp(i32(id.y) + dy, 0, 255);
                most = max(most, counts[65536u + u32(y) * 256u + u32(x)]);
            }
        }
        let k = glow(most, p.even_vector);
        color = vec3<f32>(0.6, 1.0, 0.65) * k;
    }
    // Écrit en lumière linéaire : l'image est ramenée en sRGB à l'affichage.
    textureStore(dst, id.xy, vec4<f32>(color * color, 1.0));
}
