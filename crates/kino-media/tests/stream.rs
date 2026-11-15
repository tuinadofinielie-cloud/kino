//! Décodeurs qui restent ouverts : mêmes images que `frame_at`, même son que
//! `audio`, relance pour aller ailleurs, processus arrêté à la fin.

mod common;

use common::{fixtures, H, W};
use kino_core::{Fps, Time};
use kino_media::{audio, frame_at, probe, AudioStream, VideoStream};

fn frame_time(n: i64) -> Time {
    Fps::new(25, 1).frames_to_time(n)
}

/// La couleur de l'image n de la vidéo sans perte.
fn lossless(n: i64) -> [u8; 4] {
    [5 * n as u8, 250 - 5 * n as u8, 128, 255]
}

/// Le processus `pid` tourne-t-il encore ?
fn alive(pid: u32) -> bool {
    if cfg!(windows) {
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
    } else {
        std::path::Path::new(&format!("/proc/{pid}")).exists()
    }
}

#[test]
fn a_stream_gives_every_frame_in_order() {
    let path = &fixtures().lossless;
    let info = probe(path).unwrap();
    let mut stream = VideoStream::open(path, &info, Time::ZERO, None).unwrap();
    for n in 0..50 {
        let (at, frame) = stream.next_frame().unwrap().unwrap_or_else(|| panic!("image {n} manquante"));
        assert_eq!(at, frame_time(n));
        assert_eq!((frame.width, frame.height), (W, H));
        assert_eq!(frame.pixel(W / 2, H / 2), lossless(n), "image {n}");
    }
    assert!(stream.next_frame().unwrap().is_none(), "50 images, pas une de plus");

    // Ouvert au milieu d'une image : on part de cette image-là.
    let mut stream = VideoStream::open(path, &info, Time(frame_time(20).0 + frame_time(1).0 / 3), None).unwrap();
    assert_eq!(stream.position(), frame_time(20));
    assert_eq!(stream.next_frame().unwrap().unwrap().1.pixel(0, 0), lossless(20));
}

#[test]
fn streamed_frames_match_single_frames() {
    // Avec perte, redimensionnée, conversion de couleur : exactement les mêmes pixels.
    let path = &fixtures().hd_untagged;
    let info = probe(path).unwrap();
    let size = Some((320, 180));
    let mut stream = VideoStream::open(path, &info, Time::ZERO, size).unwrap();
    for n in 0..5 {
        let (_, streamed) = stream.next_frame().unwrap().unwrap();
        let single = frame_at(path, &info, frame_time(n), size).unwrap();
        assert!(streamed == single, "image {n} différente de frame_at");
    }
}

#[test]
fn frame_at_follows_and_seeks() {
    let path = &fixtures().lossless;
    let info = probe(path).unwrap();
    let mut stream = VideoStream::open(path, &info, Time::ZERO, None).unwrap();
    let first = stream.process_id();
    // Vers l'avant, à la suite (une image sur deux) : même processus.
    for n in (0..20).step_by(2) {
        let (at, frame) = stream.frame_at(frame_time(n)).unwrap();
        assert_eq!((at, frame.pixel(1, 1)), (frame_time(n), lossless(n)));
    }
    assert_eq!(stream.process_id(), first);
    // La même image redemandée (pause) : rendue sans relancer ffmpeg.
    assert_eq!(stream.frame_at(frame_time(18)).unwrap().1.pixel(1, 1), lossless(18));
    assert_eq!(stream.process_id(), first);
    // En arrière : relancé, juste.
    assert_eq!(stream.frame_at(frame_time(3)).unwrap().1.pixel(1, 1), lossless(3));
    assert_ne!(stream.process_id(), first);
    // Loin devant (plus d'une seconde) : relancé aussi plutôt que de décoder tout le chemin.
    let second = stream.process_id();
    assert_eq!(stream.frame_at(frame_time(45)).unwrap().1.pixel(1, 1), lossless(45));
    assert_ne!(stream.process_id(), second);
    // Au-delà de la fin : la dernière image, comme frame_at.
    assert_eq!(stream.frame_at(Time::from_secs(10.0)).unwrap().1.pixel(1, 1), lossless(49));
}

#[test]
fn the_process_stops_when_the_stream_is_dropped() {
    let path = &fixtures().lossless;
    let info = probe(path).unwrap();
    let video = VideoStream::open(path, &info, Time::ZERO, None).unwrap();
    let sound = AudioStream::open(path, &info, Time::ZERO, 48_000, 2).unwrap();
    let pids = [video.process_id(), sound.process_id()];
    // Rien n'a été lu : ffmpeg attend, tuyau plein, il faut le tuer.
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(pids.iter().all(|&p| alive(p)), "ffmpeg devrait tourner");
    drop(video);
    drop(sound);
    assert!(pids.iter().all(|&p| !alive(p)), "ffmpeg tourne encore après la fin du flux");
}

#[test]
fn a_sound_stream_matches_audio_and_ends_in_silence() {
    let path = &fixtures().tone; // mono 1 s, 440 Hz
    let info = probe(path).unwrap();
    let start = Time::from_secs(0.25);
    let whole = audio(path, &info, start, Time::from_secs(0.5), 48_000, 2).unwrap();
    let mut stream = AudioStream::open(path, &info, start, 48_000, 2).unwrap();
    let mut streamed = Vec::new();
    // Par morceaux irréguliers, comme un mixeur qui remplit son tampon.
    for frames in [1000, 4800, 7, 18_193] {
        streamed.extend(stream.read(frames).unwrap().samples);
    }
    assert_eq!(streamed.len(), whole.samples.len());
    let worst = streamed.iter().zip(&whole.samples).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(worst < 1e-6, "écart de {worst} avec audio()");
    assert_eq!(stream.position(), Time::from_secs(0.75));
    // Mono copié à plein niveau sur les deux canaux.
    assert!(streamed.chunks(2).all(|lr| lr[0] == lr[1]));

    // Au-delà de la fin du fichier : du silence, de la bonne longueur.
    let rest = stream.read(48_000).unwrap();
    assert_eq!(rest.samples.len(), 96_000);
    assert!(rest.samples[30_000..].iter().all(|&s| s == 0.0), "silence attendu après la fin");
}

#[test]
fn wrong_inputs_are_refused() {
    let still = &fixtures().still;
    let info = probe(still).unwrap();
    assert!(VideoStream::open(still, &info, Time::ZERO, None)
        .err()
        .expect("refus attendu")
        .to_string()
        .contains("frame_at"));
    assert!(AudioStream::open(still, &info, Time::ZERO, 48_000, 2)
        .err()
        .expect("refus attendu")
        .to_string()
        .contains("pas de son"));
    let video = &fixtures().lossless;
    let info = probe(video).unwrap();
    let gone = video.with_file_name("disparu.mkv");
    assert!(VideoStream::open(&gone, &info, Time::ZERO, None)
        .err()
        .expect("refus attendu")
        .to_string()
        .contains("introuvable"));
    assert!(VideoStream::open(video, &info, Time::ZERO, Some((0, 10))).is_err());
}

#[test]
fn after_a_seek_no_frame_is_doubled() {
    let path = &fixtures().lossless;
    let info = probe(path).unwrap();
    for start in [1, 17, 45, 49] {
        let mut stream = VideoStream::open(path, &info, frame_time(start), None).unwrap();
        let mut got = Vec::new();
        while let Some((_, frame)) = stream.next_frame().unwrap() {
            got.push(frame.pixel(1, 1));
        }
        let expected: Vec<_> = (start..50).map(lossless).collect();
        assert_eq!(got, expected, "depuis l'image {start}");
    }
}

#[test]
fn a_jump_in_the_sound_lands_on_the_right_sample() {
    // Sauter directement à 14 s dans ce MKV tombait 16 ms trop loin.
    let path = &fixtures().beep_mkv;
    let info = probe(path).unwrap();
    let start = |samples: &[f32]| samples.chunks(2).position(|lr| lr[0].abs() > 0.01);
    for at in [0.5, 3.0, 14.0, 14.37] {
        // Le sinus vaut 0 pile à 15 s : le premier échantillon entendu est le suivant.
        let expected = ((15.0 - at) * 48_000.0f64).round() as usize + 1;
        let whole = audio(path, &info, Time::from_secs(at), Time::from_secs(16.0 - at), 48_000, 2).unwrap();
        let mut stream = AudioStream::open(path, &info, Time::from_secs(at), 48_000, 2).unwrap();
        let streamed = stream.read(((16.0 - at) * 48_000.0) as usize).unwrap();
        for (what, got) in [("audio", start(&whole.samples)), ("flux", start(&streamed.samples))] {
            let got = got.unwrap_or_else(|| panic!("{what} depuis {at} s : bip introuvable"));
            assert!(got.abs_diff(expected) <= 1, "{what} depuis {at} s : bip à {got}, attendu {expected}");
        }
    }
}
