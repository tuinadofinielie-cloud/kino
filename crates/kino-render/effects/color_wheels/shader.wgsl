// Lift / gamma / gain, en valeurs sRGB (comme les roues d'un logiciel
// d'étalonnage) : v = gain · v, puis v = lift + v · (1 − lift), puis
// v = v^(1/gamma), chaque réglage par composante selon la teinte choisie.

// Décalage de couleur d'un point de la roue : Cb = x, Cr = y (BT.709), de
// luma nulle ; le point est ramené dans le disque de rayon 1.
fn tint(p: vec2<f32>) -> vec3<f32> {
    var q = p;
    let l = length(q);
    if (l > 1.0) {
        q = q / l;
    }
    return vec3<f32>(1.5748 * q.y, -0.1873 * q.x - 0.4681 * q.y, 1.8556 * q.x);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let p = vec2<i32>(id.xy);
    let c = unpremultiply(textureLoad(src, p, 0));
    let gain = max(params.gain * (vec3<f32>(1.0) + 0.5 * tint(params.gain_color)), vec3<f32>(0.0));
    let lift = vec3<f32>(params.lift) + 0.25 * tint(params.lift_color);
    let gamma = max(params.gamma * (vec3<f32>(1.0) + 0.5 * tint(params.gamma_color)), vec3<f32>(0.05));
    var v = to_srgb(c.rgb) * gain;
    v = lift + v * (vec3<f32>(1.0) - lift);
    v = pow(max(v, vec3<f32>(0.0)), vec3<f32>(1.0) / gamma);
    textureStore(dst, p, premultiply(vec4<f32>(to_linear(v), c.a)));
}
