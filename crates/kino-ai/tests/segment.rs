//! Détourage en ligne de commande (étape 7.7) : arguments remplacés, échec expliqué, faux détoureur.

use kino_ai::fake::Fake;
use kino_ai::{Ai, Capability};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("kino-ai-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn le_faux_detoureur_rend_son_masque() {
    let d = dir("faux-detourage");
    std::fs::write(d.join("masque.png"), b"masque").unwrap();
    std::fs::write(d.join("image.png"), b"image").unwrap();
    let ai = Ai::default().with_provider(Arc::new(Fake::segmenter("faux", d.join("masque.png"))));
    let p = ai.segmenter().unwrap();
    p.segmenter().unwrap().segment(&d.join("image.png"), &d.join("sortie.png"), &AtomicBool::new(false)).unwrap();
    assert_eq!(std::fs::read(d.join("sortie.png")).unwrap(), b"masque");
    let ai = Ai::default().with_provider(Arc::new(Fake::ready("muet", &[Capability::Segment])));
    assert!(ai.segmenter().err().unwrap().contains("ne sait pas"));
}

#[cfg(unix)]
#[test]
fn la_ligne_de_commande_recoit_ses_chemins_et_ses_echecs_sont_expliques() {
    use kino_ai::providers::CommandSegmenter;
    use kino_ai::CommandSpec;
    use kino_ai::Segmenter;
    use std::os::unix::fs::PermissionsExt;
    let d = dir("detourage");
    let script = |name: &str, body: &str| {
        let p = d.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    };
    let copy = script("copie", "cp \"$2\" \"$3\"");
    std::fs::write(d.join("image.png"), b"image").unwrap();
    let seg = CommandSegmenter::new(CommandSpec {
        program: copy,
        args: vec!["i".into(), "{input}".into(), "{output}".into()],
        label: None,
        mask_from_alpha: true,
    });
    seg.segment(&d.join("image.png"), &d.join("masque.png"), &AtomicBool::new(false)).unwrap();
    assert_eq!(std::fs::read(d.join("masque.png")).unwrap(), b"image");
    assert!(seg.mask_from_alpha());

    let broken = script("casse", "echo 'modèle introuvable' >&2; exit 3");
    let seg = CommandSegmenter::new(CommandSpec {
        program: broken,
        args: vec!["{input}".into(), "{output}".into()],
        label: None,
        mask_from_alpha: false,
    });
    let e = seg.segment(&d.join("image.png"), &d.join("m.png"), &AtomicBool::new(false)).unwrap_err();
    assert!(e.contains("modèle introuvable"), "{e}");

    let silent = script("muet", "exit 0");
    let seg = CommandSegmenter::new(CommandSpec {
        program: silent,
        args: vec!["{input}".into(), "{output}".into()],
        label: None,
        mask_from_alpha: false,
    });
    let e = seg.segment(&d.join("image.png"), &d.join("m.png"), &AtomicBool::new(false)).unwrap_err();
    assert!(e.contains("n'a pas écrit"), "{e}");
}
