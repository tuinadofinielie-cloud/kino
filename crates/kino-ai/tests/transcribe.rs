//! Transcription (étape 7.4) : la sortie de whisper-cli, le faux transcripteur.

use kino_ai::fake::Fake;
use kino_ai::{parse_whisper_json, Ai, Capability};
use kino_core::{Segment, Time, Transcript};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// Ce qu'écrit `whisper-cli -ojf` (abrégé) : morceaux de mots, jetons spéciaux, segments qui se touchent.
const WHISPER: &str = r#"{
  "systeminfo": "AVX = 1",
  "model": { "type": "base" },
  "params": { "model": "ggml-base.bin", "language": "auto", "translate": false },
  "result": { "language": "fr" },
  "transcription": [
    {
      "timestamps": { "from": "00:00:00,000", "to": "00:00:02,500" },
      "offsets": { "from": 0, "to": 2500 },
      "text": " Bonjour à tous.",
      "tokens": [
        { "text": "[_BEG_]", "offsets": { "from": 0, "to": 0 }, "id": 50364, "p": 0.9 },
        { "text": " Bon", "offsets": { "from": 100, "to": 300 }, "id": 1, "p": 0.9 },
        { "text": "jour", "offsets": { "from": 300, "to": 600 }, "id": 2, "p": 0.9 },
        { "text": " à", "offsets": { "from": 700, "to": 800 }, "id": 3, "p": 0.9 },
        { "text": " tous", "offsets": { "from": 900, "to": 1400 }, "id": 4, "p": 0.9 },
        { "text": ".", "offsets": { "from": 1400, "to": 1500 }, "id": 5, "p": 0.9 },
        { "text": "[_TT_125]", "offsets": { "from": 2500, "to": 2500 }, "id": 50489, "p": 0.9 }
      ]
    },
    {
      "timestamps": { "from": "00:00:02,480", "to": "00:00:04,000" },
      "offsets": { "from": 2480, "to": 4000 },
      "text": " On commence.",
      "tokens": [
        { "text": " On", "offsets": { "from": 2480, "to": 2700 }, "id": 6, "p": 0.9 },
        { "text": " commence", "offsets": { "from": 2800, "to": 3600 }, "id": 7, "p": 0.9 },
        { "text": ".", "offsets": { "from": 3600, "to": 3700 }, "id": 8, "p": 0.9 }
      ]
    },
    { "offsets": { "from": 4000, "to": 4200 }, "text": " ", "tokens": [] }
  ]
}"#;

fn ms(v: i64) -> Time {
    Time::from_secs(v as f64 / 1000.0)
}

#[test]
fn la_sortie_de_whisper_devient_des_segments_et_des_mots() {
    let t = parse_whisper_json(WHISPER, "whisper-cli").unwrap();
    assert_eq!((t.language.as_str(), t.provider.as_str()), ("fr", "whisper-cli"));
    assert_eq!(t.segments.len(), 2, "le segment vide est laissé de côté");
    let s = &t.segments[0];
    assert_eq!((s.start, s.end, s.text.as_str()), (ms(0), ms(2500), "Bonjour à tous."));
    let words: Vec<(&str, Time, Time)> = s.words.iter().map(|w| (w.text.as_str(), w.start, w.end)).collect();
    assert_eq!(words, [("Bonjour", ms(100), ms(600)), ("à", ms(700), ms(800)), ("tous.", ms(900), ms(1500))]);
    // Le second commençait 20 ms avant la fin du premier : remis bout à bout.
    assert_eq!(t.segments[1].start, ms(2500));
    assert_eq!(t.segments[1].words[0].start, ms(2500));
    t.check().unwrap();
}

#[test]
fn une_sortie_cassee_est_signalee() {
    assert!(parse_whisper_json("pas du json", "w").unwrap_err().contains("illisible"));
    assert!(parse_whisper_json("{}", "w").unwrap_err().contains("transcription"));
}

fn sample() -> Transcript {
    Transcript {
        language: "fr".into(),
        provider: String::new(),
        segments: vec![Segment { start: Time::ZERO, end: ms(1000), text: "Salut.".into(), words: vec![] }],
    }
}

#[test]
fn le_faux_transcripteur_est_choisi_et_repond() {
    let fake = Arc::new(Fake::transcriber("faux", sample()));
    let ai = Ai::default().with_provider(fake.clone());
    let p = ai.transcriber().unwrap();
    let dir = std::env::temp_dir().join(format!("kino-ai-faux-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("son.wav");
    std::fs::write(&wav, b"RIFF").unwrap();
    let t = p.transcriber().unwrap().transcribe(&wav, None, &AtomicBool::new(false)).unwrap();
    assert_eq!((t.provider.as_str(), fake.calls()), ("faux", 1));
    assert!(p.transcriber().unwrap().transcribe(&wav, None, &AtomicBool::new(true)).unwrap_err().contains("arrêtée"));
    // Un faux prêt mais qui ne sait pas transcrire n'est pas pris pour un transcripteur.
    let ai = Ai::default().with_provider(Arc::new(Fake::ready("muet", &[Capability::Transcribe])));
    assert!(ai.transcriber().err().unwrap().contains("ne sait pas"));
}

/// Un faux whisper-cli (script shell) : vérifie la ligne de commande et écrit la sortie attendue.
#[cfg(unix)]
#[test]
fn whisper_cli_est_lance_comme_il_faut() {
    use kino_ai::providers::WhisperCli;
    use kino_ai::Transcriber;
    use kino_ai::WhisperConfig;
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("kino-ai-whisper-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("sortie.json"), WHISPER).unwrap();
    std::fs::write(dir.join("ggml-base.bin"), "").unwrap();
    let script = dir.join("whisper-cli");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho \"$@\" > {d}/args\nwhile [ $# -gt 0 ]; do [ \"$1\" = -of ] && out=\"$2\"; shift; done\n\
             [ -f {d}/lent ] && sleep 5\ncp {d}/sortie.json \"$out.json\"\n",
            d = dir.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let wav = dir.join("son.wav");
    std::fs::write(&wav, b"RIFF").unwrap();
    let cli = WhisperCli::new(WhisperConfig {
        program: Some(script),
        model: Some(dir.join("ggml-base.bin")),
        language: Some("fr".into()),
    });
    let t = cli.transcribe(&wav, None, &AtomicBool::new(false)).unwrap();
    assert_eq!(t.segments.len(), 2);
    let args = std::fs::read_to_string(dir.join("args")).unwrap();
    assert!(args.contains("-l fr -ojf -np -of"), "{args}");
    assert!(args.contains("ggml-base.bin"), "{args}");
    // La langue demandée passe avant celle des réglages.
    cli.transcribe(&wav, Some("en"), &AtomicBool::new(false)).unwrap();
    assert!(std::fs::read_to_string(dir.join("args")).unwrap().contains("-l en"));
    // Arrêter tue le programme.
    std::fs::write(dir.join("lent"), "").unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let c = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(200));
        c.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    let started = std::time::Instant::now();
    assert!(cli.transcribe(&wav, None, &cancel).unwrap_err().contains("arrêtée"));
    assert!(started.elapsed() < std::time::Duration::from_secs(3));
}
