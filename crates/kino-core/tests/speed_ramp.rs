//! Vitesse variable (`speed_ramp`) et arrêt sur image (`FreezeFrame`) : la
//! source parcourue est l'intégrale de la rampe, en ticks entiers ; couper,
//! rogner ou arrêter ne fait jamais sauter l'image.

use kino_core::*;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn num(n: f64) -> Value {
    Value::Number(n)
}

fn key(t: f64, v: f64, interp: Interp) -> Keyframe {
    Keyframe { time: secs(t), value: num(v), interp }
}

struct Setup {
    ed: Editor,
    video: Id,
    audio: Id,
    /// 4 s à 0, de la source 0 ; lié à `sound`.
    clip: Id,
    sound: Id,
}

/// Une vidéo de 10 s avec son ; le clip et son son liés, de 0 à 4 s.
fn setup() -> Setup {
    let mut ed = Editor::new(Project::new("rampe"));
    let video = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let audio = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: None }).unwrap()[0];
    let media = ed
        .apply(Command::ImportMedia {
            path: "a.mp4".into(),
            kind: MediaKind::Video,
            duration: Some(secs(10.0)),
            width: Some(320),
            height: Some(180),
            fps: None,
            has_audio: Some(true),
        })
        .unwrap()[0];
    let ids = ed
        .apply(Command::AddClip {
            track_id: video,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            start: Time::ZERO,
            source_in: None,
            duration: Some(secs(4.0)),
            audio_track_id: Some(audio),
        })
        .unwrap();
    Setup { ed, video, audio, clip: ids[0], sound: ids[1] }
}

fn clip(ed: &Editor, id: Id) -> Clip {
    ed.project().clip(id).unwrap().clone()
}

fn animate(ed: &mut Editor, id: Id, keys: Vec<Keyframe>) -> Result<Vec<Id>, EditError> {
    ed.apply(Command::SetClipAnimation { clip_id: id, prop: "speed_ramp".into(), keys })
}

#[test]
fn a_linear_ramp_is_integrated_exactly() {
    let mut s = setup();
    // 1 → 2 sur les deux premières secondes, puis 2.
    animate(&mut s.ed, s.clip, vec![key(0.0, 1.0, Interp::Linear), key(2.0, 2.0, Interp::Linear)]).unwrap();
    let c = clip(&s.ed, s.clip);
    assert!(c.has_ramp());
    assert_eq!(c.source_time(secs(1.0)), secs(1.25), "∫₀¹ (1 + u/2) du");
    assert_eq!(c.source_time(secs(2.0)), secs(3.0));
    assert_eq!(c.span(), secs(7.0), "3 s puis 2 × 2 s");
    // La durée du clip ne bouge pas ; son son lié garde sa vitesse.
    assert_eq!(c.duration, secs(4.0));
    assert_eq!(clip(&s.ed, s.sound).span(), secs(4.0));
    // Une rampe fixe est un multiplicateur ; 1 = pas de rampe.
    s.ed.apply(Command::SetClipProp { clip_id: s.clip, name: "speed_ramp".into(), value: num(0.5) }).unwrap();
    assert_eq!(clip(&s.ed, s.clip).span(), secs(2.0));
    s.ed.apply(Command::SetClipProp { clip_id: s.clip, name: "speed_ramp".into(), value: num(1.0) }).unwrap();
    assert!(!clip(&s.ed, s.clip).has_ramp());
}

#[test]
fn eased_ramps_are_smooth_and_close_to_the_true_area() {
    let mut s = setup();
    // Un ralenti qui arrive et repart en douceur : 1 → 0.2 → 1.
    let keys = vec![key(0.0, 1.0, Interp::Smooth), key(1.0, 0.2, Interp::Smooth), key(2.0, 1.0, Interp::Smooth)];
    animate(&mut s.ed, s.clip, keys).unwrap();
    let c = clip(&s.ed, s.clip);
    // La moyenne d'un « smoothstep » de 1 à 0,2 est 0,6 : 0,6 s de source en 1 s.
    let got = c.source_time(secs(1.0));
    assert!((got - secs(0.6)).0.abs() < 1_000, "{} s", got.as_secs());
    // Image après image, la source avance toujours, plus lentement au creux.
    let fps = s.ed.project().main().settings.fps;
    let at = |n: i64| c.source_time(fps.frames_to_time(n));
    let steps: Vec<Time> = (0..60).map(|n| at(n + 1) - at(n)).collect();
    assert!(steps.iter().all(|d| *d > Time::ZERO));
    assert!(steps[29] < steps[0] && steps[29] < steps[59], "le creux est au milieu");
    // Deux calculs, les mêmes ticks.
    assert_eq!(c.span(), clip(&s.ed, s.clip).span());
}

#[test]
fn a_ramp_must_stay_inside_the_media() {
    let mut s = setup();
    // ×3 pendant 4 s : 12 s de source, le média en fait 10.
    let e = s
        .ed
        .apply(Command::SetClipProp { clip_id: s.clip, name: "speed_ramp".into(), value: num(3.0) })
        .unwrap_err();
    assert!(e.to_string().contains("rampe"), "{e}");
    let e = animate(&mut s.ed, s.clip, vec![key(0.0, 1.0, Interp::Linear), key(4.0, 5.0, Interp::Linear)])
        .unwrap_err();
    assert!(e.to_string().contains("rampe"), "{e}");
    assert!(!clip(&s.ed, s.clip).has_ramp(), "rien n'a changé");
    // Une image fixe ne défile pas.
    let still = s
        .ed
        .apply(Command::ImportMedia {
            path: "photo.png".into(),
            kind: MediaKind::Image,
            duration: None,
            width: Some(10),
            height: Some(10),
            fps: None,
            has_audio: Some(false),
        })
        .unwrap()[0];
    let photo = s
        .ed
        .apply(Command::AddClip {
            track_id: s.video,
            media_id: Some(still),
            source_sequence_id: None,
            generator: None,
            start: secs(5.0),
            source_in: None,
            duration: Some(secs(1.0)),
            audio_track_id: None,
        })
        .unwrap()[0];
    let e = s
        .ed
        .apply(Command::SetClipProp { clip_id: photo, name: "speed_ramp".into(), value: num(0.5) })
        .unwrap_err();
    assert!(e.to_string().contains("ne défile pas"), "{e}");
}

#[test]
fn cutting_or_trimming_a_ramped_clip_keeps_every_frame_in_place() {
    let mut s = setup();
    let keys = vec![key(0.0, 0.5, Interp::EaseInOut), key(2.0, 2.0, Interp::Linear), key(3.0, 1.0, Interp::Hold)];
    animate(&mut s.ed, s.clip, keys).unwrap();
    let before = clip(&s.ed, s.clip);
    let shown = |c: &Clip, t: f64| c.source_time(secs(t) - c.start);
    // Coupe à 1,5 s : chaque moitié montre ce que montrait le clip entier.
    let right = s.ed.apply(Command::SplitClip { clip_id: s.clip, at: secs(1.5) }).unwrap()[0];
    let (l, r) = (clip(&s.ed, s.clip), clip(&s.ed, right));
    for t in [0.0, 0.7, 1.4] {
        assert_eq!(shown(&l, t), shown(&before, t), "gauche à {t} s");
    }
    for t in [1.5, 2.0, 2.6, 3.9] {
        assert_eq!(shown(&r, t), shown(&before, t), "droite à {t} s");
    }
    assert_eq!(l.span() + r.span(), before.span());
    // Rogner le début de la moitié droite : ce qui reste ne bouge pas.
    s.ed.apply(Command::TrimClip { clip_id: right, start: Some(secs(2.0)), end: None }).unwrap();
    let r2 = clip(&s.ed, right);
    for t in [2.0, 2.6, 3.9] {
        assert_eq!(shown(&r2, t), shown(&before, t), "rognée à {t} s");
    }
}

#[test]
fn changing_the_speed_of_a_ramped_clip_keeps_its_content() {
    let mut s = setup();
    animate(&mut s.ed, s.clip, vec![key(0.0, 1.0, Interp::Linear), key(2.0, 0.5, Interp::Linear)]).unwrap();
    let span = clip(&s.ed, s.clip).span();
    s.ed.apply(Command::UnlinkClips { clip_ids: vec![s.clip, s.sound] }).unwrap();
    s.ed.apply(Command::SetClipSpeed { clip_id: s.clip, speed: Speed::from_ratio(2.0), keep_duration: false }).unwrap();
    let c = clip(&s.ed, s.clip);
    let frame = s.ed.project().main().settings.fps.frame();
    assert!((c.span() - span).0.abs() <= frame.0 * 2, "{} s au lieu de {} s", c.span().as_secs(), span.as_secs());
    assert!(c.duration < secs(4.0));
}

#[test]
fn a_freeze_frame_holds_the_image_and_pushes_what_follows() {
    let mut s = setup();
    // Un autre clip juste après, sur la piste vidéo.
    let next = s
        .ed
        .apply(Command::AddClip {
            track_id: s.video,
            media_id: None,
            source_sequence_id: None,
            generator: Some(Generator::Solid),
            start: secs(4.0),
            source_in: None,
            duration: Some(secs(1.0)),
            audio_track_id: None,
        })
        .unwrap()[0];
    let frozen = s
        .ed
        .apply(Command::FreezeFrame { clip_id: s.clip, at: secs(1.0), duration: Some(secs(2.0)), all_tracks: false })
        .unwrap()[0];
    let project = s.ed.project();
    let track = |id: Id| project.main().tracks.iter().find(|t| t.id == id).unwrap();
    let spans: Vec<(f64, f64)> =
        track(s.video).clips.iter().map(|c| (c.start.as_secs(), c.end().as_secs())).collect();
    assert_eq!(spans, vec![(0.0, 1.0), (1.0, 3.0), (3.0, 6.0), (6.0, 7.0)]);
    // L'arrêt montre l'image de 1 s du début à la fin ; la suite reprend à 1 s.
    let f = clip(&s.ed, frozen);
    assert_eq!((f.source_time(Time::ZERO), f.source_time(secs(1.9))), (secs(1.0), secs(1.0)));
    assert_eq!(f.link, None);
    let rest = &track(s.video).clips[2];
    assert_eq!(rest.source_time(Time::ZERO), secs(1.0));
    assert_eq!(clip(&s.ed, next).start, secs(6.0));
    // Le son lié laisse un silence et reste calé sur l'image.
    let sounds: Vec<(f64, f64)> =
        track(s.audio).clips.iter().map(|c| (c.start.as_secs(), c.end().as_secs())).collect();
    assert_eq!(sounds, vec![(0.0, 1.0), (3.0, 6.0)]);
    assert_eq!(track(s.audio).clips[1].link, rest.link);
    // Un seul Ctrl+Z.
    s.ed.undo();
    assert_eq!(s.ed.project().main().tracks[0].clips.len(), 2);
}

#[test]
fn a_freeze_frame_is_refused_where_it_makes_no_sense() {
    let mut s = setup();
    let freeze = |clip_id: Id, at: f64| Command::FreezeFrame { clip_id, at: secs(at), duration: None, all_tracks: false };
    let e = s.ed.apply(freeze(s.clip, 4.0)).unwrap_err();
    assert!(e.to_string().contains("dans le clip"), "{e}");
    let e = s.ed.apply(freeze(s.sound, 1.0)).unwrap_err();
    assert!(e.to_string().contains("piste vidéo"), "{e}");
    let e = s
        .ed
        .apply(Command::FreezeFrame { clip_id: s.clip, at: secs(1.0), duration: Some(Time::ZERO), all_tracks: false })
        .unwrap_err();
    assert!(e.to_string().contains("au moins une image"), "{e}");
    // Au tout début du clip : rien à couper, l'arrêt passe devant.
    let frozen = s.ed.apply(freeze(s.clip, 0.0)).unwrap()[0];
    assert_eq!((clip(&s.ed, frozen).start, clip(&s.ed, frozen).duration), (Time::ZERO, secs(2.0)));
    assert_eq!(clip(&s.ed, s.clip).start, secs(2.0));
}

#[test]
fn a_frozen_segment_can_be_trimmed_and_cut_like_any_clip() {
    let mut s = setup();
    let frozen = s
        .ed
        .apply(Command::FreezeFrame { clip_id: s.clip, at: secs(1.0), duration: None, all_tracks: false })
        .unwrap()[0];
    s.ed.apply(Command::TrimClip { clip_id: frozen, start: None, end: Some(secs(2.5)) }).unwrap();
    let half = s.ed.apply(Command::SplitClip { clip_id: frozen, at: secs(2.0) }).unwrap()[0];
    for id in [frozen, half] {
        let c = clip(&s.ed, id);
        assert_eq!((c.source_time(Time::ZERO), c.span()), (secs(1.0), Time::ZERO));
    }
}
