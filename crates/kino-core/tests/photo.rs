//! Documents photo (étape 8.1) : une séquence d'image fixe dont les pistes sont des calques.

use kino_core::*;

#[test]
fn un_projet_photo_a_une_image_et_un_fond_blanc() {
    let p = Project::new_photo("Affiche", 3000, 2000).unwrap();
    assert_eq!(p.sequences.len(), 1);
    let main = p.main();
    assert!(main.still);
    assert_eq!((main.settings.width, main.settings.height, main.name.as_str()), (3000, 2000, "Image 1"));
    assert_eq!(main.tracks.len(), 1);
    assert_eq!(main.tracks[0].name, "Fond");
    let fond = &main.tracks[0].clips[0];
    assert_eq!((fond.start, fond.duration), (Time::ZERO, main.settings.fps.frames_to_time(1)));
    assert_eq!(fond.prop("color", Time::ZERO), Some(Value::Color(Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 })));
    // Enregistré et relu à l'identique, au format 5.
    let text = p.to_json();
    assert!(text.contains("\"still\": true") && text.contains(&format!("\"format_version\": {FORMAT_VERSION}")));
    assert_eq!(Project::from_json(&text).unwrap(), p);
    assert!(Project::new_photo("x", 0, 10).is_err());
}

#[test]
fn dans_une_image_un_calque_commence_a_zero_et_dure_une_image() {
    let mut ed = Editor::new(Project::new("montage"));
    let ids = ed
        .apply(Command::AddPhotoDocument {
            name: Some("Vignette".into()),
            width: 1280,
            height: 720,
            background: Some(Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }),
            main: false,
        })
        .unwrap();
    let (seq, fond) = (ids[0], ids[2]);
    assert_eq!(ed.project().sequences.len(), 2, "ajoutée après la séquence vidéo");
    assert_eq!(ed.project().main().name, "Séquence 1");
    let photo = ed.project().sequence(seq).unwrap().clone();
    assert!(photo.still && photo.name == "Vignette");
    assert_eq!(
        ed.project().clip(fond).unwrap().prop("color", Time::ZERO),
        Some(Value::Color(Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }))
    );

    let calque = ed
        .apply(Command::AddTrack { sequence_id: Some(seq), kind: TrackKind::Video, name: Some("Titre".into()) })
        .unwrap()[0];
    let titre = ed
        .apply(Command::AddClip {
            track_id: calque,
            media_id: None,
            source_sequence_id: None,
            generator: Some(Generator::Text),
            start: Time::from_secs(12.0),
            source_in: None,
            duration: Some(Time::from_secs(5.0)),
            audio_track_id: None,
        })
        .unwrap()[0];
    let c = ed.project().clip(titre).unwrap();
    assert_eq!((c.start, c.duration), (Time::ZERO, photo.settings.fps.frames_to_time(1)));
    // Un seul Ctrl+Z par geste.
    assert!(ed.undo());
    assert!(ed.project().clip(titre).is_none());
}
