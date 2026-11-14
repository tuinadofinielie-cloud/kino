// Moyenne des pixels sur un segment centré, de longueur `length`.
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let p = vec2<i32>(id.xy);
    let n = min(i32(ceil(params.length)), 512);
    if (n < 1) {
        textureStore(dst, p, textureLoad(src, p, 0));
        return;
    }
    let a = radians(params.angle);
    let step = vec2<f32>(cos(a), sin(a)) * params.length / f32(n) / info.size;
    let uv = uv_of(id);
    var sum = vec4<f32>(0.0);
    for (var i = 0; i <= n; i++) {
        sum += textureSampleLevel(src, smp, uv + step * (f32(i) - f32(n) * 0.5), 0.0);
    }
    textureStore(dst, p, sum / f32(n + 1));
}
