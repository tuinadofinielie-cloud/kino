//! Comparaison avec les images de référence, partagée par les tests de rendu.
#![allow(dead_code)] // chaque fichier de test n'en utilise qu'une partie

use kino_media::Frame;
use kino_render::{read_png, write_png};
use std::path::{Path, PathBuf};

/// Écart toléré sur un pixel isolé, en niveaux (0 à 255).
const WORST: u8 = 8;
/// Écart au-delà duquel un pixel compte comme différent.
const CLOSE: u8 = 2;
/// Part des pixels qui peut dépasser `CLOSE` (1 %).
const FAR_SHARE: f64 = 0.01;

pub fn reference_path(name: &str) -> PathBuf {
    [env!("CARGO_MANIFEST_DIR"), "tests", "reference", &format!("{name}.png")].iter().collect()
}

/// Compare `image` à la référence `name`, ou la (ré)écrit si
/// `KINO_UPDATE_REFERENCES=1`.
///
/// Deux cartes ne calculent pas au bit près (Quadro, WARP, lavapipe). On
/// compare donc en alpha prémultiplié, pour que la couleur d'un pixel
/// transparent, qui ne se voit pas, ne compte pas ; et on tolère des écarts
/// d'arrondi rares : près du noir, l'encodage sRGB grossit une différence
/// infime en lumière linéaire en 3 à 5 niveaux. Un vrai changement de rendu
/// touche bien plus de 1 % des pixels, ou de plus de 8 niveaux.
pub fn reference(name: &str, image: &Frame) {
    check(&reference_path(name), image);
}

pub fn check(path: &Path, image: &Frame) {
    if std::env::var_os("KINO_UPDATE_REFERENCES").is_some_and(|v| v == "1") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_png(path, image).unwrap();
        return;
    }
    let want = read_png(path).unwrap_or_else(|e| {
        panic!("{e} : lancer une fois avec KINO_UPDATE_REFERENCES=1, puis regarder l'image avant de la garder")
    });
    assert_eq!((image.width, image.height), (want.width, want.height));
    let (mut worst, mut far) = (0u8, 0usize);
    let (got, wanted) = (image.pixels.as_chunks::<4>().0, want.pixels.as_chunks::<4>().0);
    for (a, b) in got.iter().zip(wanted) {
        let d = premultiplied(a).iter().zip(premultiplied(b)).map(|(x, y)| x.abs_diff(y)).max().unwrap();
        worst = worst.max(d);
        far += usize::from(d > CLOSE);
    }
    let count = image.pixels.len() / 4;
    assert!(
        worst <= WORST && far as f64 <= count as f64 * FAR_SHARE,
        "{} : écart maximal de {worst} niveaux, {far} pixels sur {count} au-delà de {CLOSE}",
        path.display()
    );
}

fn premultiplied(p: &[u8; 4]) -> [u8; 4] {
    let a = p[3] as u32;
    let m = |c: u8| ((c as u32 * a + 127) / 255) as u8;
    [m(p[0]), m(p[1]), m(p[2]), p[3]]
}
