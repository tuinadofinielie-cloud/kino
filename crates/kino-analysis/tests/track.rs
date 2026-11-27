//! Le suivi sur des images fabriquées : un objet texturé qui se déplace de
//! fractions de pixel sur un fond qui ne bouge pas.

use kino_analysis::{Gray, Step, Tracker, TrackerOptions};

const W: usize = 200;
const H: usize = 150;

/// Le fond (doux, peu contrasté) et un objet de 25 pixels de rayon centré en (cx, cy).
fn scene(cx: f64, cy: f64, brightness: f32) -> Gray {
    let mut data = Vec::with_capacity(W * H);
    for y in 0..H {
        for x in 0..W {
            let (xf, yf) = (x as f64, y as f64);
            let mut v = 0.3 + 0.05 * (0.07 * xf).sin() * (0.05 * yf).cos();
            let (dx, dy) = (xf - cx, yf - cy);
            let d2 = dx * dx + dy * dy;
            if d2 < 25.0 * 25.0 {
                let fade = 1.0 - d2 / 625.0;
                v += fade
                    * (0.25 * (0.4 * dx).sin() * (0.3 * dy + 1.0).cos()
                        + 0.2 * (-((dx - 6.0).powi(2) + (dy + 4.0).powi(2)) / 30.0).exp());
            }
            data.push(v as f32 * brightness);
        }
    }
    Gray::new(W, H, data)
}

#[test]
fn a_moving_object_is_followed_under_the_pixel() {
    let options = TrackerOptions { patch: 12, search: 10, min_score: 0.5 };
    let path = |i: usize| (60.0 + 1.37 * i as f64, 70.0 + 3.0 * (i as f64 * 0.2).sin());
    let (x0, y0) = path(0);
    let mut tracker = Tracker::new(&scene(x0, y0, 1.0), x0, y0, options).unwrap();
    let mut worst = 0f64;
    for i in 1..50 {
        let (x, y) = path(i);
        match tracker.step(&scene(x, y, 1.0)) {
            Step::Found { x: fx, y: fy, score } => {
                assert!(score > 0.9, "image {i} : score {score}");
                worst = worst.max((fx - x).hypot(fy - y));
            }
            Step::Lost { score } => panic!("perdu à l'image {i} (score {score})"),
        }
    }
    assert!(worst < 0.15, "écart de {worst:.3} pixel");
}

#[test]
fn brightness_changes_do_not_matter_but_disappearing_does() {
    let options = TrackerOptions { patch: 12, search: 8, min_score: 0.5 };
    let mut tracker = Tracker::new(&scene(100.0, 75.0, 1.0), 100.0, 75.0, options).unwrap();
    // Plus sombre de moitié : la corrélation normalisée ne le voit pas.
    match tracker.step(&scene(102.0, 75.0, 0.5)) {
        Step::Found { x, y, score } => assert!((x - 102.0).abs() < 0.1 && (y - 75.0).abs() < 0.1 && score > 0.99),
        other => panic!("{other:?}"),
    }
    // Parti trop loin pour la zone de recherche : perdu.
    assert!(matches!(tracker.step(&scene(160.0, 75.0, 1.0)), Step::Lost { .. }));
}

#[test]
fn a_flat_area_or_a_point_on_the_edge_is_refused() {
    let flat = Gray::new(W, H, vec![0.5; W * H]);
    let e = Tracker::new(&flat, 100.0, 75.0, TrackerOptions::default()).err().unwrap();
    assert!(e.contains("sans détail"), "{e}");
    let e = Tracker::new(&scene(100.0, 75.0, 1.0), 3.0, 75.0, TrackerOptions::default()).err().unwrap();
    assert!(e.contains("bord"), "{e}");
}
