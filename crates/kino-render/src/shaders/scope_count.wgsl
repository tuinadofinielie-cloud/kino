// Oscilloscopes, premier temps : chaque pixel de l'image d'affichage (valeurs
// sRGB sur fond noir, opaque) est compté dans deux grilles de
// 256 × 256 cases : la forme d'onde (colonne de l'image, luma Y') et le
// vecteurscope (Cb, Cr de la norme BT.709).

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> counts: array<atomic<u32>>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(src);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    let rgb = clamp(textureLoad(src, id.xy, 0).rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    let y = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let cb = (rgb.b - y) / 1.8556;
    let cr = (rgb.r - y) / 1.5748;
    // Les colonnes de la forme d'onde qui reviennent à ce pixel (plusieurs si
    // l'image fait moins de 256 pixels de large : pas de colonne vide).
    let first = min(id.x * 256u / size.x, 255u);
    let end = max(first + 1u, min((id.x + 1u) * 256u / size.x, 256u));
    let level = 255u - u32(round(y * 255.0));
    for (var column = first; column < end; column++) {
        atomicAdd(&counts[level * 256u + column], 1u);
    }
    // Échelle 0,9 : les couleurs pures (|Cb| ou |Cr| = 0,5) restent dans le cadre.
    let u = u32(clamp(round((0.5 + 0.9 * cb) * 255.0), 0.0, 255.0));
    let v = u32(clamp(round((0.5 - 0.9 * cr) * 255.0), 0.0, 255.0));
    atomicAdd(&counts[65536u + v * 256u + u], 1u);
}
