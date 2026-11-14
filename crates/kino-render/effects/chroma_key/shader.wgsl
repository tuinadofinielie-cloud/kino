// Comparaison dans le plan de chrominance (Cb, Cr, BT.709) en sRGB : la
// luminosité du fond (ombres, plis) compte peu, sa teinte beaucoup.
fn chroma(rgb: vec3<f32>) -> vec2<f32> {
    let y = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    return vec2<f32>((rgb.b - y) / 1.8556, (rgb.r - y) / 1.5748);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let p = vec2<i32>(id.xy);
    let c = unpremultiply(textureLoad(src, p, 0));
    let s = clamp(to_srgb(c.rgb), vec3<f32>(0.0), vec3<f32>(1.0));
    let key_rgb = clamp(to_srgb(params.key.rgb / max(params.key.a, 0.0001)), vec3<f32>(0.0), vec3<f32>(1.0));
    let k = chroma(key_rgb);
    let ch = chroma(s);
    let d = distance(ch, k);
    let alpha = smoothstep(params.tolerance, params.tolerance + max(params.softness, 0.0001), d);
    // Reflet : on retire la part de chrominance dirigée vers celle du fond.
    var out = s;
    let kl = length(k);
    if (kl > 0.0001) {
        let dir = k / kl;
        let toward = max(dot(ch, dir), 0.0) * params.spill;
        let fixed = ch - dir * toward;
        let y = dot(s, vec3<f32>(0.2126, 0.7152, 0.0722));
        let r = y + 1.5748 * fixed.y;
        let b = y + 1.8556 * fixed.x;
        let g = (y - 0.2126 * r - 0.0722 * b) / 0.7152;
        out = clamp(vec3<f32>(r, g, b), vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(dst, p, premultiply(vec4<f32>(to_linear(out), c.a * alpha)));
}
