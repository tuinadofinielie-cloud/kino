// Les masques d'un calque : pour chaque pixel de l'image du calque, la part
// qui reste visible, combinée masque après masque, puis multipliée à l'image
// (alpha prémultiplié : on multiplie tout le pixel).
//
// Coordonnées des masques : pixels du calque depuis son centre, y vers le bas.
// Chaque forme donne une distance signée au bord (négative dedans) ; le bord
// est adouci sur `feather` (ou un pixel d'image, pour un bord net sans
// escalier), centré sur le bord, après agrandissement de `expansion`.

struct Params {
    // Taille du calque en pixels du calque (x, y) et pixels du calque par pixel d'image (z, w).
    layer: vec4<f32>,
    count: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
}

struct Mask {
    // 0 rectangle, 1 ellipse, 2 tracé.
    shape: u32,
    // 0 ajoute, 1 retire, 2 intersection.
    mode: u32,
    inverted: u32,
    // Segments du tracé dans `segments` : premier, nombre.
    first: u32,
    segments: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
    // centre (xy), taille (zw)
    box_: vec4<f32>,
    // arrondi, contour progressif, agrandissement, opacité
    look: vec4<f32>,
}

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var dst: texture_storage_2d<rgba16float, write>;
@group(0) @binding(2) var<uniform> p: Params;
@group(0) @binding(3) var<storage, read> masks: array<Mask>;
// Un segment du tracé aplati : (x0, y0, x1, y1).
@group(0) @binding(4) var<storage, read> segments: array<vec4<f32>>;

fn rectangle(q: vec2<f32>, half: vec2<f32>, radius: f32) -> f32 {
    let r = clamp(radius, 0.0, min(half.x, half.y));
    let d = abs(q) - (half - vec2<f32>(r));
    return length(max(d, vec2<f32>(0.0))) + min(max(d.x, d.y), 0.0) - r;
}

// Distance approchée au bord d'une ellipse de demi-axes `ab` (exacte sur les
// axes, très proche ailleurs ; suffisante pour un bord adouci).
fn ellipse(q: vec2<f32>, ab: vec2<f32>) -> f32 {
    let a = max(ab, vec2<f32>(1e-4));
    let k0 = length(q / a);
    let k1 = length(q / (a * a));
    if (k1 < 1e-6) {
        return -min(a.x, a.y);
    }
    return k0 * (k0 - 1.0) / k1;
}

// Distance au tracé fermé, négative dedans (règle de l'enroulement non nul).
fn path(q: vec2<f32>, first: u32, n: u32) -> f32 {
    var best = 1e20;
    var winding = 0i;
    for (var i = 0u; i < n; i++) {
        let s = segments[first + i];
        let a = s.xy;
        let b = s.zw;
        let ab = b - a;
        let t = clamp(dot(q - a, ab) / max(dot(ab, ab), 1e-12), 0.0, 1.0);
        best = min(best, length(q - (a + ab * t)));
        // Le segment croise-t-il la demi-droite horizontale partant de q vers la droite ?
        let cross = ab.x * (q.y - a.y) - ab.y * (q.x - a.x);
        if (a.y <= q.y) {
            if (b.y > q.y && cross > 0.0) { winding += 1; }
        } else if (b.y <= q.y && cross < 0.0) {
            winding -= 1;
        }
    }
    if (winding != 0) {
        return -best;
    }
    return best;
}

fn coverage(m: Mask, q: vec2<f32>, pixel: f32) -> f32 {
    var d = 0.0;
    switch m.shape {
        case 0u: { d = rectangle(q - m.box_.xy, abs(m.box_.zw) * 0.5, m.look.x); }
        case 1u: { d = ellipse(q - m.box_.xy, abs(m.box_.zw) * 0.5); }
        default: { d = path(q, m.first, m.segments); }
    }
    d = d - m.look.z;
    let width = max(m.look.y, pixel);
    var c = clamp(0.5 - d / width, 0.0, 1.0);
    if (m.look.y > pixel) {
        c = smoothstep(0.0, 1.0, c);
    }
    if (m.inverted == 1u) {
        c = 1.0 - c;
    }
    return c * m.look.w;
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(src);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    // Centre du pixel, en pixels du calque depuis son centre.
    let uv = (vec2<f32>(id.xy) + vec2<f32>(0.5)) / vec2<f32>(size);
    let q = (uv - vec2<f32>(0.5)) * p.layer.xy;
    let pixel = max(p.layer.z, p.layer.w);
    // Un premier masque qui retire ou intersecte part d'un calque entier.
    var keep = 0.0;
    if (p.count > 0u && masks[0].mode != 0u) {
        keep = 1.0;
    }
    for (var i = 0u; i < p.count; i++) {
        let m = masks[i];
        let c = coverage(m, q, pixel);
        switch m.mode {
            case 1u: { keep = keep * (1.0 - c); }
            case 2u: { keep = keep * c; }
            default: { keep = keep + c - keep * c; }
        }
    }
    textureStore(dst, id.xy, textureLoad(src, id.xy, 0) * keep);
}
