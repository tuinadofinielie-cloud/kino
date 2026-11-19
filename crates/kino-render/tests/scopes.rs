//! Oscilloscopes : une rampe de gris trace une diagonale dans la forme
//! d'onde et reste au centre du vecteurscope ; une couleur pure tombe sur sa
//! cible.

use kino_media::Frame;
use kino_render::{scopes, Gpu, Image, SCOPE_SIZE};
use std::sync::OnceLock;

fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| Gpu::new().expect("le rendu a besoin d'une carte graphique ou du rendu logiciel du système"))
}

fn scope_of(frame: &Frame) -> Frame {
    let image = Image::upload(gpu(), frame).unwrap().to_display(gpu());
    let out = scopes(gpu(), &image).unwrap();
    assert_eq!((out.width, out.height), (SCOPE_SIZE * 2, SCOPE_SIZE));
    out
}

fn lit(f: &Frame, x: u32, y: u32) -> bool {
    f.pixel(x, y)[1] > 20
}

/// Les cases allumées du vecteurscope (coordonnées dans sa moitié).
fn vector_cells(f: &Frame) -> Vec<(u32, u32)> {
    (0..SCOPE_SIZE)
        .flat_map(|y| (0..SCOPE_SIZE).map(move |x| (x, y)))
        .filter(|&(x, y)| lit(f, SCOPE_SIZE + x, y))
        .collect()
}

#[test]
fn a_gray_ramp_draws_a_diagonal_and_a_dot() {
    // 256 × 64 : chaque colonne x vaut x en sRGB.
    let pixels = (0..64).flat_map(|_| (0..256u32).flat_map(|x| [x as u8, x as u8, x as u8, 255])).collect();
    let f = scope_of(&Frame { width: 256, height: 64, pixels });
    for x in [0u32, 64, 128, 200, 255] {
        let level = 255 - x;
        assert!(lit(&f, x, level), "colonne {x} : niveau {level} attendu");
        assert!(!lit(&f, x, (level + 40) % 256), "colonne {x} : rien ailleurs");
    }
    // Les gris n'ont pas de chrominance : un seul point, au centre.
    let cells = vector_cells(&f);
    assert!(!cells.is_empty() && cells.iter().all(|&(x, y)| x.abs_diff(128) <= 2 && y.abs_diff(128) <= 2), "{cells:?}");
}

#[test]
fn pure_colors_land_on_their_targets() {
    let solid = |rgb: [u8; 3]| Frame { width: 32, height: 32, pixels: [rgb[0], rgb[1], rgb[2], 255].repeat(32 * 32) };
    // Échelle 0,9. Rouge pur : Cb = −0,1146, Cr = 0,5 → à gauche du centre, près du haut.
    let red = vector_cells(&scope_of(&solid([255, 0, 0])));
    assert!(
        !red.is_empty() && red.iter().all(|&(x, y)| x.abs_diff(101) <= 1 && y.abs_diff(13) <= 1),
        "rouge : {red:?}"
    );
    // Bleu pur : Cb = 0,5 → près du bord droit, un peu sous le centre (Cr = −0,0459).
    let blue = vector_cells(&scope_of(&solid([0, 0, 255])));
    assert!(
        !blue.is_empty() && blue.iter().all(|&(x, y)| x.abs_diff(242) <= 1 && y.abs_diff(138) <= 1),
        "bleu : {blue:?}"
    );
    // Forme d'onde du rouge : luma 0,2126 → niveau 255 − 54.
    let f = scope_of(&solid([255, 0, 0]));
    assert!(lit(&f, 10, 201) && !lit(&f, 10, 120));
}
