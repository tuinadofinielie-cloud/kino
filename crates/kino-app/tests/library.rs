//! La bibliothèque : import (fichiers, dossiers, doublons, fichiers
//! illisibles), vignettes et leur cache, médias manquants, reconnexion d'un
//! dossier déplacé, et le panneau dans la fenêtre (dépôt de fichiers).

use eframe::egui;
use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, SnapshotOptions};
use kino_app::i18n::Lang;
use kino_app::library::{thumb_size, Found, Library, Lost, Problem};
use kino_app::library_ui::{duration_text, FileStatus};
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Les médias de test, fabriqués par ffmpeg au premier usage.
struct Fixtures {
    /// H.264 160×90, 2 s à 25 i/s, couleur unie (48, 128, 208).
    video: PathBuf,
    /// PNG 40×60 (portrait), couleur unie (200, 60, 40).
    still: PathBuf,
    /// WAV 1 s.
    tone: PathBuf,
    /// Un texte déguisé en vidéo.
    fake: PathBuf,
}

fn fixtures() -> &'static Fixtures {
    static FIXTURES: OnceLock<Fixtures> = OnceLock::new();
    FIXTURES.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-app-bibliotheque");
        std::fs::create_dir_all(&dir).unwrap();
        let f = Fixtures {
            video: dir.join("plan.mp4"),
            still: dir.join("photo.png"),
            tone: dir.join("son.wav"),
            fake: dir.join("faux.mp4"),
        };
        ffmpeg(
            &[
                "-f",
                "lavfi",
                "-i",
                "color=c=0x3080D0:s=160x90:r=25:d=2",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv444p",
                "-crf",
                "0",
            ],
            &f.video,
        );
        ffmpeg(&["-f", "lavfi", "-i", "color=c=0xC83C28:s=40x60", "-frames:v", "1"], &f.still);
        ffmpeg(&["-f", "lavfi", "-i", "sine=frequency=440:duration=1"], &f.tone);
        std::fs::write(&f.fake, "pas une vidéo").unwrap();
        f
    })
}

fn ffmpeg(args: &[&str], out: &Path) {
    if out.exists() {
        return;
    }
    let status = Process::new("ffmpeg").args(["-y", "-loglevel", "error"]).args(args).arg(out).status();
    assert!(status.is_ok_and(|s| s.success()), "ffmpeg n'a pas produit {}", out.display());
}

/// Un dossier vide propre à chaque test.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-app-essais").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn library(cache: Option<PathBuf>) -> Library {
    Library::start(cache, Box::new(|| {}))
}

fn next(library: &Library) -> Found {
    library.wait(Duration::from_secs(30)).expect("pas de réponse du fil de la bibliothèque")
}

fn batch(found: Found) -> (Vec<Command>, Vec<Problem>) {
    match found {
        Found::Commands { commands, problems } => (commands, problems),
        other => panic!("attendu des commandes, reçu {other:?}"),
    }
}

fn shown(path: &Path) -> String {
    std::path::absolute(path).unwrap().to_string_lossy().into_owned()
}

#[test]
fn thumbnails_keep_the_proportions() {
    assert_eq!(thumb_size(1920, 1080), (192, 108));
    assert_eq!(thumb_size(1080, 1920), (61, 108));
    assert_eq!(thumb_size(64, 48), (144, 108));
    assert_eq!(thumb_size(4000, 100), (192, 5));
    assert_eq!(thumb_size(0, 0), (108, 108));
    assert_eq!(duration_text(4.25), "4,2 s");
    assert_eq!(duration_text(65.0), "1 min 05 s");
}

#[test]
fn import_probes_each_file_and_refuses_duplicates() {
    let f = fixtures();
    let lib = library(None);
    let known = vec![shown(&f.tone)];
    lib.import(vec![f.video.clone(), f.still.clone(), f.tone.clone(), f.fake.clone(), f.video.clone()], known);
    let (commands, problems) = batch(next(&lib));

    let kinds: Vec<_> = commands
        .iter()
        .map(|c| match c {
            Command::ImportMedia { path, kind, .. } => (Path::new(path).file_name().unwrap().to_owned(), *kind),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(kinds, [("plan.mp4".into(), MediaKind::Video), ("photo.png".into(), MediaKind::Image)]);
    match &commands[0] {
        Command::ImportMedia { duration, width, height, fps, has_audio, .. } => {
            assert_eq!((*width, *height, *fps, *has_audio), (Some(160), Some(90), Some(Fps::new(25, 1)), Some(false)));
            assert!((duration.unwrap().as_secs() - 2.0).abs() < 0.05, "{duration:?}");
        }
        _ => unreachable!(),
    }
    // Le son était déjà là, le faux ne se lit pas, la vidéo donnée deux fois
    // n'est importée qu'une fois.
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(matches!(&problems[0], Problem::AlreadyThere { path } if path.ends_with("son.wav")));
    assert!(matches!(&problems[1], Problem::Unreadable { path, .. } if path.ends_with("faux.mp4")));
    assert!(matches!(&problems[2], Problem::AlreadyThere { path } if path.ends_with("plan.mp4")));

    // Le lot s'applique d'un coup : un seul undo.
    let mut editor = Editor::new(Project::new("essai"));
    editor.apply_batch(&commands).unwrap();
    assert_eq!(editor.project().media.len(), 2);
    assert!(editor.undo());
    assert!(editor.project().media.is_empty());
}

#[test]
fn a_folder_brings_its_media_files_sorted() {
    let f = fixtures();
    let dir = scratch("dossier");
    std::fs::create_dir_all(dir.join("sous")).unwrap();
    std::fs::copy(&f.video, dir.join("b.mp4")).unwrap();
    std::fs::copy(&f.still, dir.join("sous").join("a.png")).unwrap();
    std::fs::copy(&f.tone, dir.join("c.WAV")).unwrap();
    std::fs::write(dir.join("notes.txt"), "rien").unwrap();
    let lib = library(None);
    lib.import(vec![dir.clone()], Vec::new());
    let (commands, problems) = batch(next(&lib));
    assert!(problems.is_empty(), "{problems:?}");
    let names: Vec<_> = commands
        .iter()
        .map(|c| match c {
            Command::ImportMedia { path, .. } => Path::new(path).strip_prefix(&dir).unwrap().to_owned(),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(names, [PathBuf::from("b.mp4"), PathBuf::from("c.WAV"), Path::new("sous").join("a.png")]);
    // Un import vide (dialogue fermé sans choix) répond quand même.
    lib.import(Vec::new(), Vec::new());
    assert_eq!(commands_len(next(&lib)), 0);
}

fn commands_len(found: Found) -> usize {
    batch(found).0.len()
}

#[test]
fn thumbnails_are_made_once_then_read_from_the_cache() {
    let f = fixtures();
    let cache = scratch("cache");
    let lib = library(Some(cache.clone()));
    lib.inspect(shown(&f.video), MediaKind::Video);
    let Found::Present { thumb: Some(thumb), .. } = next(&lib) else { panic!("pas de vignette") };
    assert_eq!((thumb.width, thumb.height), (192, 108));
    let i = ((54 * thumb.width + 96) * 4) as usize;
    let px = &thumb.pixels[i..i + 4];
    let near = |a: u8, b: u8| a.abs_diff(b) <= 6;
    assert!(near(px[0], 48) && near(px[1], 128) && near(px[2], 208) && px[3] == 255, "{px:?}");

    let files: Vec<_> = std::fs::read_dir(&cache).unwrap().flatten().map(|e| e.path()).collect();
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!(files[0].extension().unwrap(), "vignette");

    // La seconde fois, la vignette vient du disque : on le prouve en la
    // remplaçant par une autre de même format.
    let mut bytes = std::fs::read(&files[0]).unwrap();
    bytes[12..].fill(7);
    std::fs::write(&files[0], &bytes).unwrap();
    let again = library(Some(cache.clone()));
    again.inspect(shown(&f.video), MediaKind::Video);
    let Found::Present { thumb: Some(cached), .. } = next(&again) else { panic!("pas de vignette") };
    assert!(cached.pixels.iter().all(|&b| b == 7));

    // Un cache abîmé est ignoré et réécrit.
    std::fs::write(&files[0], b"KTH1abc").unwrap();
    again.inspect(shown(&f.video), MediaKind::Video);
    let Found::Present { thumb: Some(rebuilt), .. } = next(&again) else { panic!("pas de vignette") };
    assert_eq!(rebuilt, thumb);

    // Une photo en portrait garde ses proportions ; un son n'a pas de vignette.
    lib.inspect(shown(&f.still), MediaKind::Image);
    let Found::Present { thumb: Some(photo), .. } = next(&lib) else { panic!("pas de vignette") };
    assert_eq!((photo.width, photo.height), (72, 108));
    lib.inspect(shown(&f.tone), MediaKind::Audio);
    assert!(matches!(next(&lib), Found::Present { thumb: None, .. }));
}

#[test]
fn missing_files_are_reported_and_a_moved_folder_relinks_at_once() {
    let f = fixtures();
    let root = scratch("deplace");
    let (old, new) = (root.join("ancien"), root.join("nouveau"));
    std::fs::create_dir_all(&new).unwrap();
    std::fs::copy(&f.video, new.join("plan.mp4")).unwrap();
    std::fs::copy(&f.still, new.join("photo.png")).unwrap();
    let lost_video = Lost { media_id: 1, path: shown(&old.join("plan.mp4")), kind: MediaKind::Video };
    let lost_photo = Lost { media_id: 2, path: shown(&old.join("photo.png")), kind: MediaKind::Image };
    let lost_other = Lost { media_id: 3, path: shown(&old.join("ailleurs.mp4")), kind: MediaKind::Video };

    let lib = library(None);
    lib.inspect(lost_video.path.clone(), MediaKind::Video);
    assert!(matches!(next(&lib), Found::Missing { path } if path == lost_video.path));

    let others = vec![lost_video.clone(), lost_photo.clone(), lost_other.clone()];
    lib.relink(lost_video.clone(), new.join("plan.mp4"), others);
    let (commands, problems) = batch(next(&lib));
    assert!(problems.is_empty(), "{problems:?}");
    let relinked: Vec<_> = commands
        .iter()
        .map(|c| match c {
            Command::RelinkMedia { media_id, path, .. } => (*media_id, PathBuf::from(path)),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(relinked, [(1, new.join("plan.mp4")), (2, new.join("photo.png"))]);

    // Relier une vidéo à une photo est refusé.
    lib.relink(lost_video, new.join("photo.png"), Vec::new());
    let (none, problems) = batch(next(&lib));
    assert!(none.is_empty());
    assert!(
        matches!(&problems[..], [Problem::WrongKind { expected: MediaKind::Video, found: MediaKind::Image, .. }]),
        "{problems:?}"
    );
}

/// Un fichier déposé sur la fenêtre (egui ne fournit que le trait).
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

fn gpu() -> Arc<kino_render::Gpu> {
    static GPU: OnceLock<Arc<kino_render::Gpu>> = OnceLock::new();
    Arc::clone(GPU.get_or_init(|| Arc::new(kino_render::Gpu::new().expect("le rendu a besoin d'une carte graphique"))))
}

fn harness(project: Project, cache: PathBuf) -> Harness<'static, KinoApp> {
    let (session, snapshot) = Session::new(project, None, Options::default());
    let app =
        KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_gpu_label("carte de test").with_thumb_cache(cache);
    let (instance, adapter, device, queue) = gpu().handles();
    Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app)
}

fn until(harness: &mut Harness<'_, KinoApp>, what: &str, done: impl Fn(&KinoApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(harness.state()) {
        assert!(Instant::now() < deadline, "en attente : {what}");
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
}

#[test]
fn dropped_files_are_imported_with_their_thumbnails() {
    let f = fixtures();
    let dir = scratch("depot");
    let mut editor = Editor::new(Project::new("Dépôt"));
    let missing = shown(&dir.join("disparu.mov"));
    editor
        .apply(Command::ImportMedia {
            path: missing.clone(),
            kind: MediaKind::Video,
            duration: Some(Time::from_secs(3.0)),
            width: Some(1920),
            height: Some(1080),
            fps: Some(Fps::new(25, 1)),
            has_audio: Some(true),
        })
        .unwrap();
    let mut harness = harness(editor.project().clone(), dir.join("cache"));
    until(&mut harness, "média manquant", |app| app.library().status(&missing) == Some(FileStatus::Missing));
    harness.run();
    harness.get_by_label("Fichier manquant");
    harness.get_by_label("Relier…");
    harness.get_by_label("1 média(s) manquant(s)");

    let files = [&f.video, &f.still, &f.tone, &f.fake]
        .map(|p| egui::DroppedFileHandle::from(Arc::new(Dropped(p.clone())) as Arc<_>));
    harness.input_mut().dropped_files.extend(files);
    until(&mut harness, "import", |app| app.snapshot().project.media.len() == 4);
    // L'import entier est un seul pas d'annulation.
    assert_eq!(harness.state().snapshot().revision, 1);
    until(&mut harness, "vignettes", |app| {
        app.library().has_thumb(&shown(&f.video)) && app.library().has_thumb(&shown(&f.still))
    });
    until(&mut harness, "son vérifié", |app| app.library().status(&shown(&f.tone)) == Some(FileStatus::Present));
    assert_eq!(harness.state().library().problems().len(), 1);
    harness.run();
    for label in ["plan.mp4", "photo.png", "son.wav", "faux.mp4 : illisible", "Vidéo · 2,0 s · 160×90", "Image · 40×60"]
    {
        harness.get_by_label(label);
    }
    harness.snapshot_options("bibliotheque", &SnapshotOptions::new().threshold(1.0).max_failed_pixels(400));

    harness.get_by_label("Effacer").click();
    harness.run();
    assert!(harness.state().library().problems().is_empty());
}
