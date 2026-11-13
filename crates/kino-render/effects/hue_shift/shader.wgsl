// Rotation autour de l'axe des gris (formule de Rodrigues) : les gris ne
// bougent pas, les couleurs pures passent de l'une à l'autre.
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let p = vec2<i32>(id.xy);
    let c = textureLoad(src, p, 0);
    let a = radians(params.angle);
    let k = vec3<f32>(0.57735027);
    let v = c.rgb;
    let rgb = v * cos(a) + cross(k, v) * sin(a) + k * dot(k, v) * (1.0 - cos(a));
    textureStore(dst, p, vec4<f32>(max(rgb, vec3<f32>(0.0)), c.a));
}
