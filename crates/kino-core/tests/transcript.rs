//! Transcription d'un média (étape 7.4) : la commande, l'enregistrement, et les sous-titres qu'on en tire.

use kino_core::transcript::{clip_cues, source_to_sequence, LINE};
use kino_core::*;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn word(a: f64, b: f64, text: &str) -> Word {
    Word { start: secs(a), end: secs(b), text: text.into() }
}

fn sample() -> Transcript {
    Transcript {
        language: "fr".into(),
        provider: "faux".into(),
        segments: vec![
            Segment {
                start: secs(1.0),
                end: secs(2.5),
                text: " Bonjour à tous.".into(),
                words: vec![word(1.0, 1.4, " Bonjour"), word(1.5, 1.7, " à"), word(1.8, 2.5, " tous.")],
            },
            Segment { start: secs(4.0), end: secs(6.0), text: "On commence.".into(), words: vec![] },
        ],
    }
}

/// Un rush de 20 s avec son, posé sur une piste vidéo à `start`, depuis `source_in`.
fn fixture(start: f64, source_in: f64) -> (Editor, Id, Id) {
    let mut ed = Editor::new(Project::new("transcription"));
    let v = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let media = ed
        .apply(Command::ImportMedia {
            path: "rush.mp4".into(),
            kind: MediaKind::Video,
            duration: Some(secs(20.0)),
            width: None,
            height: None,
            fps: None,
            has_audio: Some(true),
        })
        .unwrap()[0];
    let clip = ed
        .apply(Command::AddClip {
            track_id: v,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            start: secs(start),
            source_in: Some(secs(source_in)),
            duration: Some(secs(10.0)),
            audio_track_id: None,
        })
        .unwrap()[0];
    (ed, media, clip)
}

#[test]
fn la_transcription_est_posee_enregistree_et_annulable() {
    let (mut ed, media, _) = fixture(0.0, 0.0);
    ed.apply(Command::SetTranscript { media_id: media, transcript: Some(sample()) }).unwrap();
    let p = ed.project();
    assert_eq!(p.media(media).unwrap().transcript.as_ref().unwrap().text(), "Bonjour à tous.\nOn commence.");
    let back = Project::from_json(&p.to_json()).unwrap();
    assert_eq!(back.media(media).unwrap().transcript, Some(sample()));
    assert!(ed.undo());
    assert!(ed.project().media(media).unwrap().transcript.is_none());
    // Retirer une transcription : `None`.
    assert!(ed.redo());
    ed.apply(Command::SetTranscript { media_id: media, transcript: None }).unwrap();
    assert!(ed.project().media(media).unwrap().transcript.is_none());
}

#[test]
fn une_transcription_incoherente_ou_sans_son_est_refusee() {
    let (mut ed, media, _) = fixture(0.0, 0.0);
    let mut bad = sample();
    bad.segments.swap(0, 1);
    let e = ed.apply(Command::SetTranscript { media_id: media, transcript: Some(bad) }).unwrap_err().0;
    assert!(e.contains("dans l'ordre"), "{e}");
    let mut bad = sample();
    bad.segments[0].words[2].end = secs(3.0);
    assert!(ed
        .apply(Command::SetTranscript { media_id: media, transcript: Some(bad) })
        .unwrap_err()
        .0
        .contains("mot 2"));
    assert!(ed
        .apply(Command::SetTranscript { media_id: 999, transcript: None })
        .unwrap_err()
        .0
        .contains("introuvable"));
    let image = ed
        .apply(Command::ImportMedia {
            path: "fond.png".into(),
            kind: MediaKind::Image,
            duration: None,
            width: None,
            height: None,
            fps: None,
            has_audio: Some(false),
        })
        .unwrap()[0];
    let e = ed.apply(Command::SetTranscript { media_id: image, transcript: Some(sample()) }).unwrap_err().0;
    assert!(e.contains("pas de son"), "{e}");
}

#[test]
fn les_repliques_suivent_le_clip_decalage_et_vitesse_compris() {
    // Le clip montre la source de 0,5 s à 10,5 s, à partir de 3 s sur la séquence.
    let (mut ed, media, clip) = fixture(3.0, 0.5);
    ed.apply(Command::SetTranscript { media_id: media, transcript: Some(sample()) }).unwrap();
    let c = ed.project().clip(clip).unwrap().clone();
    let cues = clip_cues(&c, &sample());
    let got: Vec<(f64, f64, &str)> =
        cues.iter().map(|q| (q.start.as_secs(), q.end.as_secs(), q.text.as_str())).collect();
    assert_eq!(got, [(3.5, 5.0, "Bonjour à tous."), (6.5, 8.5, "On commence.")]);

    // À vitesse double, le temps de la séquence est deux fois plus court.
    ed.apply(Command::SetClipSpeed { clip_id: clip, speed: Speed::from_ratio(2.0), keep_duration: false }).unwrap();
    let c = ed.project().clip(clip).unwrap().clone();
    assert_eq!(source_to_sequence(&c, secs(4.5)), Some(secs(5.0)));
    let cues = clip_cues(&c, &sample());
    assert_eq!((cues[1].start.as_secs(), cues[1].end.as_secs()), (4.75, 5.75));

    // À l'envers, pas de correspondance simple : rien plutôt que faux.
    ed.apply(Command::SetClipSpeed { clip_id: clip, speed: Speed::from_ratio(-1.0), keep_duration: false }).unwrap();
    assert!(clip_cues(ed.project().clip(clip).unwrap(), &sample()).is_empty());
}

#[test]
fn une_longue_phrase_devient_plusieurs_repliques_de_deux_lignes() {
    let (ed, _, clip) = fixture(0.0, 0.0);
    let c = ed.project().clip(clip).unwrap().clone();
    let long = "Il était une fois un monteur qui voulait que ses sous-titres tiennent sur deux lignes sans jamais \
                déborder de l'écran.";
    let words: Vec<Word> = long
        .split(' ')
        .enumerate()
        .map(|(i, w)| word(0.2 * i as f64, 0.2 * i as f64 + 0.15, &format!(" {w}")))
        .collect();
    let end = words.last().unwrap().end;
    let t = Transcript {
        language: "fr".into(),
        provider: String::new(),
        segments: vec![Segment { start: Time::ZERO, end, text: long.into(), words: words.clone() }],
    };
    let cues = clip_cues(&c, &t);
    assert!(cues.len() >= 2, "{cues:?}");
    for q in &cues {
        let lines: Vec<&str> = q.text.lines().collect();
        assert!(lines.len() <= 2 && lines.iter().all(|l| l.chars().count() <= LINE), "{:?}", q.text);
    }
    let joined = cues.iter().map(|q| q.text.replace('\n', " ")).collect::<Vec<_>>().join(" ");
    assert_eq!(joined, long, "rien de perdu");
    assert_eq!(cues[0].start, Time::ZERO);
    assert_eq!(cues.last().unwrap().end, end);
    // Sans le temps des mots : partagé au prorata, toujours dans l'ordre.
    let t = Transcript { segments: vec![Segment { words: vec![], ..t.segments[0].clone() }], ..t };
    let cues = clip_cues(&c, &t);
    assert!(cues.len() >= 2);
    assert!(cues.windows(2).all(|w| w[0].end <= w[1].start && w[0].start < w[0].end));
}

mod par_le_texte {
    use super::*;
    use kino_core::transcript::{find_words, word_ranges, WordRef};

    /// « Bonjour à tous euh on commence » : chaque mot dure 0,4 s, avec 0,2 s de blanc entre deux.
    fn said() -> Transcript {
        let words = ["Bonjour", "à", "tous,", "euh,", "on", "commence."];
        let w: Vec<Word> =
            words.iter().enumerate().map(|(i, t)| word(0.6 * i as f64, 0.6 * i as f64 + 0.4, t)).collect();
        Transcript {
            language: "fr".into(),
            provider: String::new(),
            segments: vec![
                Segment { start: secs(0.0), end: secs(1.6), text: "Bonjour à tous,".into(), words: w[..3].to_vec() },
                Segment { start: secs(1.8), end: secs(3.4), text: "euh, on commence.".into(), words: w[3..].to_vec() },
            ],
        }
    }

    fn r(segment: usize, word: usize) -> WordRef {
        WordRef { segment, word }
    }

    fn secs_of(ranges: &[TimeRange]) -> Vec<(f64, f64)> {
        ranges
            .iter()
            .map(|r| ((r.start.as_secs() * 100.0).round() / 100.0, (r.end.as_secs() * 100.0).round() / 100.0))
            .collect()
    }

    #[test]
    fn trouver_des_mots_sans_casse_ni_ponctuation() {
        let t = said();
        assert_eq!(find_words(&t, "EUH"), Some(vec![r(1, 0)]));
        assert_eq!(find_words(&t, "tous euh on"), Some(vec![r(0, 2), r(1, 0), r(1, 1)]), "à cheval sur deux segments");
        assert_eq!(find_words(&t, "bonsoir"), None);
        assert_eq!(find_words(&t, " , "), None);
    }

    #[test]
    fn les_plages_d_un_mot_et_d_une_suite_de_mots() {
        let (ed, _, clip) = fixture(10.0, 0.0);
        let c = ed.project().clip(clip).unwrap().clone();
        let t = said();
        // « euh » (1,8–2,2 s du média) avec 0,1 s de marge : 11,7–12,3 s sur la séquence.
        assert_eq!(secs_of(&word_ranges(&c, &t, &[r(1, 0)], secs(0.1)).unwrap()), [(11.7, 12.3)]);
        // Une grande marge s'arrête aux mots gardés.
        assert_eq!(secs_of(&word_ranges(&c, &t, &[r(1, 0)], secs(1.0)).unwrap()), [(11.6, 12.4)]);
        // Deux mots qui se suivent : un seul bloc, le blanc entre eux compris.
        assert_eq!(secs_of(&word_ranges(&c, &t, &[r(0, 2), r(1, 0)], secs(0.0)).unwrap()), [(11.2, 12.2)]);
        // Deux mots séparés : deux plages.
        assert_eq!(word_ranges(&c, &t, &[r(0, 0), r(1, 2)], secs(0.05)).unwrap().len(), 2);
        assert!(word_ranges(&c, &t, &[r(5, 0)], secs(0.1)).unwrap_err().contains("introuvable"));
    }

    #[test]
    fn supprimer_un_mot_avec_remove_ranges() {
        let (mut ed, media, clip) = fixture(0.0, 0.0);
        ed.apply(Command::SetTranscript { media_id: media, transcript: Some(said()) }).unwrap();
        let c = ed.project().clip(clip).unwrap().clone();
        let ranges = word_ranges(&c, &said(), &find_words(&said(), "euh").unwrap(), secs(0.1)).unwrap();
        ed.apply(Command::RemoveRanges { sequence_id: None, ranges }).unwrap();
        let clips = &ed.project().main().tracks[0].clips;
        let layout: Vec<(f64, f64)> = clips.iter().map(|c| (c.start.as_secs(), c.source_in.as_secs())).collect();
        // 30 i/s : 1,7 s et 2,3 s tombent sur des images ; la suite reprend à 2,3 s de la source.
        assert_eq!(layout, [(0.0, 0.0), (1.7, 2.3)]);
    }
}
