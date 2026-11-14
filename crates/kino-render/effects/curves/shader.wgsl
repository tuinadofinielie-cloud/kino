// Courbe passant par cinq points (entrées 0, 0,25, 0,5, 0,75, 1), lissée
// par Catmull-Rom, appliquée en sRGB.
fn curve(x: f32) -> f32 {
    let k = array<f32, 5>(params.black, params.shadows, params.midtones, params.highlights, params.white);
    let t = clamp(x, 0.0, 1.0) * 4.0;
    let i = min(i32(floor(t)), 3);
    let f = t - f32(i);
    let p1 = k[i];
    let p2 = k[i + 1];
    // Aux bouts, un point prolongé en ligne droite : une courbe droite reste droite.
    var p0 = 2.0 * p1 - p2;
    if (i > 0) { p0 = k[i - 1]; }
    var p3 = 2.0 * p2 - p1;
    if (i < 3) { p3 = k[i + 2]; }
    let y = 0.5 * (2.0 * p1 + (p2 - p0) * f + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * f * f
        + (3.0 * p1 - p0 - 3.0 * p2 + p3) * f * f * f);
    return clamp(y, 0.0, 1.0);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let p = vec2<i32>(id.xy);
    let c = unpremultiply(textureLoad(src, p, 0));
    let s = clamp(to_srgb(c.rgb), vec3<f32>(0.0), vec3<f32>(1.0));
    var out = vec3<f32>(curve(s.r), curve(s.g), curve(s.b));
    if (params.channel == 1u) { out = vec3<f32>(out.r, s.g, s.b); }
    if (params.channel == 2u) { out = vec3<f32>(s.r, out.g, s.b); }
    if (params.channel == 3u) { out = vec3<f32>(s.r, s.g, out.b); }
    textureStore(dst, p, premultiply(vec4<f32>(to_linear(out), c.a)));
}
