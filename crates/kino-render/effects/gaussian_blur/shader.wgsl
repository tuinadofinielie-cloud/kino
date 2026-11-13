// Flou séparable : passage 0 horizontal, passage 1 vertical. Poids gaussiens
// d'écart type rayon / 3, normalisés.
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let p = vec2<i32>(id.xy);
    let r = params.radius;
    let n = min(i32(ceil(r)), 256);
    if (n < 1) {
        textureStore(dst, p, textureLoad(src, p, 0));
        return;
    }
    let sigma = max(r / 3.0, 0.01);
    let dir = select(vec2<i32>(0, 1), vec2<i32>(1, 0), info.pass_index == 0u);
    let last = vec2<i32>(info.size) - vec2<i32>(1);
    var sum = vec4<f32>(0.0);
    var total = 0.0;
    for (var i = -n; i <= n; i++) {
        let w = exp(-f32(i * i) / (2.0 * sigma * sigma));
        sum += w * textureLoad(src, clamp(p + dir * i, vec2<i32>(0), last), 0);
        total += w;
    }
    textureStore(dst, p, sum / total);
}
