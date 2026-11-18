//! Les proxys : fabriqués en fond pour les grandes vidéos, repris du disque,
//! annulés quand on coupe l'option, et utilisés par la visionneuse et la
//! lecture à la place des originaux.

mod common;

use common::{gpu, scratch, shown};
use kino_app::playback::{ManualClock, Playback};
use kino_app::proxies::{Proxies, Status};
use kino_app::viewer::{Job, Outcome, Preview, Viewer};
use kino_core::*;
use kino_render::{EffectRegistry, Proxy, ProxyMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

fn media_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-app-proxys");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    })
}

/// Une vidéo fabriquée une fois : `source` est l'entrée lavfi.
fn video(name: &str, source: &str) -> String {
    // Un verrou : deux tests ne fabriquent pas le même fichier en même temps (sa date
    // changerait, et avec elle le nom de son proxy).
    static MAKING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _making = MAKING.lock().unwrap_or_else(|e| e.into_inner());
    let path = media_dir().join(name);
    if !path.exists() {
        let status = std::process::Command::new("ffmpeg")
            .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i", source])
            .args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"])
            .arg(&path)
            .status();
        assert!(status.is_ok_and(|s| s.success()), "ffmpeg n'a pas produit {}", path.display());
    }
    shown(&path)
}

/// 1280×720, rouge, 2 s.
fn big_red() -> String {
    video("grand-rouge.mp4", "color=c=0xD02020:s=1280x720:r=25:d=2")
}

/// Un projet : la vidéo `path` (w×h) posée de 0 à 2 s.
fn project(path: &str, (w, h): (u32, u32)) -> Arc<Project> {
    let mut ed = Editor::new(Project::new("proxys"));
    let ids = ed
        .apply_batch(&[
            Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None },
            Command::ImportMedia {
                path: path.into(),
                kind: MediaKind::Video,
                duration: Some(Time::from_secs(2.0)),
                width: Some(w),
                height: Some(h),
                fps: Some(Fps::new(25, 1)),
                has_audio: Some(false),
            },
        ])
        .unwrap();
    ed.apply(Command::AddClip {
        track_id: ids[0],
        media_id: Some(ids[1]),
        source_sequence_id: None,
        generator: None,
        start: Time::ZERO,
        source_in: None,
        duration: Some(Time::from_secs(2.0)),
        audio_track_id: None,
    })
    .unwrap();
    Arc::new(ed.project().clone())
}

fn proxies(dir: &Path) -> Proxies {
    let mut proxies = Proxies::start(Box::new(|| {}));
    proxies.set_dir(Some(dir.to_path_buf()));
    proxies.set_enabled(true);
    proxies
}

fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|d| d.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.sort();
    names
}

#[test]
fn a_big_video_gets_its_proxy_in_the_background_and_keeps_it() {
    let dir = scratch("proxys-fond");
    let path = big_red();
    let project = project(&path, (1280, 720));
    let mut p = proxies(&dir);
    assert_eq!(p.ready().map(|m| m.len()), Some(0));
    p.update(&project);
    assert!(p.wait_idle(Duration::from_secs(60)), "proxy pas fini");
    assert_eq!(p.status(&path), Some(Status::Ready));
    let ready = p.ready().unwrap();
    let proxy = &ready[&path];
    assert_eq!((proxy.width, proxy.height), (960, 540));
    let info = kino_media::probe(&proxy.path).unwrap();
    assert_eq!((info.width, info.height, info.fps), (Some(960), Some(540), Some(Fps::new(25, 1))));
    let progress = p.progress();
    assert_eq!((progress.ready, progress.total, progress.failed, progress.current), (1, 1, 0, None));
    // Le même `Arc` tant que rien ne change : la visionneuse ne refait pas l'image.
    p.update(&project);
    assert!(Arc::ptr_eq(&ready, &p.ready().unwrap()));
    // Rien de partiel ne traîne.
    assert_eq!(files(&dir).len(), 1, "{:?}", files(&dir));
    drop(p);

    // Au démarrage suivant, le proxy est repris du disque, sans attendre.
    let mut again = proxies(&dir);
    again.update(&project);
    assert_eq!(again.status(&path), Some(Status::Ready));
    assert_eq!(again.ready().unwrap()[&path].path, proxy.path);
}

#[test]
fn small_videos_and_disabled_proxies_get_nothing() {
    let dir = scratch("proxys-rien");
    let small = video("petit.mp4", "color=c=0x2060D0:s=320x180:r=25:d=1");
    let mut p = proxies(&dir);
    p.update(&project(&small, (320, 180)));
    assert_eq!(p.progress().total, 0);
    assert!(p.status(&small).is_none());

    // Option coupée : aucune fabrication, aucun proxy proposé.
    let mut off = Proxies::start(Box::new(|| {}));
    off.set_dir(Some(dir.clone()));
    off.update(&project(&big_red(), (1280, 720)));
    assert!(off.ready().is_none());
    assert_eq!(off.progress().total, 0);
    assert!(files(&dir).is_empty());
}

#[test]
fn turning_proxies_off_stops_the_build_and_leaves_no_partial_file() {
    let dir = scratch("proxys-coupe");
    let long = video("long.mp4", "testsrc2=s=1920x1080:r=25:d=30");
    let mut p = proxies(&dir);
    p.update(&project(&long, (1920, 1080)));
    let deadline = Instant::now() + Duration::from_secs(30);
    while !matches!(p.status(&long), Some(Status::Building(_))) {
        assert!(Instant::now() < deadline, "la fabrication ne démarre pas");
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(300));
    p.set_enabled(false);
    assert!(p.ready().is_none());
    assert_eq!(p.progress().total, 0);
    // ffmpeg s'arrête au prochain progrès (un quart de seconde) et le partiel est effacé.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !files(&dir).is_empty() {
        assert!(Instant::now() < deadline, "reste : {:?}", files(&dir));
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn red_with_blue_proxy() -> (Arc<Project>, Arc<ProxyMap>) {
    let path = big_red();
    // Un faux proxy bleu : on voit tout de suite qui a été lu.
    let blue = video("faux-proxy-bleu.mp4", "color=c=0x2040D0:s=640x360:r=25:d=2");
    let mut map = ProxyMap::new();
    map.insert(path.clone(), Proxy { path: PathBuf::from(blue), width: 640, height: 360 });
    (project(&path, (1280, 720)), Arc::new(map))
}

fn job(project: &Arc<Project>, proxies: Option<Arc<ProxyMap>>) -> Job {
    Job {
        project: Arc::clone(project),
        revision: 1,
        sequence_id: project.main().id,
        at: Time::from_secs(0.5),
        preview: Preview::Full,
        proxies,
    }
}

fn effects() -> Arc<EffectRegistry> {
    Arc::new(EffectRegistry::builtin().0)
}

fn center(pixels: &[u8], w: u32, h: u32) -> [u8; 3] {
    let i = (((h / 2) * w + w / 2) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2]]
}

fn reddish(c: [u8; 3]) -> bool {
    c[0] > 180 && c[2] < 70
}

fn bluish(c: [u8; 3]) -> bool {
    c[2] > 180 && c[0] < 70
}

#[test]
fn the_viewer_shows_the_proxy_at_full_size_and_the_original_without_it() {
    let (project, map) = red_with_blue_proxy();
    let mut viewer = Viewer::start(gpu(), kino_render::Effects::new((*effects()).clone()), true, Box::new(|| {}));
    let mut render = |job: Job| {
        viewer.request(job);
        match viewer.wait(Duration::from_secs(20)).expect("pas d'image") {
            Outcome::Shown(s) => (center(s.pixels.as_ref().unwrap(), s.image.width, s.image.height), s.image.width),
            Outcome::Failed { message, .. } => panic!("{message}"),
        }
    };
    let (color, width) = render(job(&project, Some(Arc::clone(&map))));
    assert!(bluish(color), "proxy attendu : {color:?}");
    // L'image garde la taille de la séquence : le proxy est agrandi, pas l'image rétrécie.
    assert_eq!(width, project.main().settings.width);
    let (color, _) = render(job(&project, None));
    assert!(reddish(color), "original attendu : {color:?}");
    // Un proxy illisible : retour à l'original.
    let mut broken = ProxyMap::new();
    broken.insert(project.media[0].path.clone(), Proxy { path: "absent/proxy.mp4".into(), width: 640, height: 360 });
    let (color, _) = render(job(&project, Some(Arc::new(broken))));
    assert!(reddish(color), "original attendu : {color:?}");
}

#[test]
fn playback_reads_the_proxy_too() {
    let (project, map) = red_with_blue_proxy();
    let clock = Arc::new(ManualClock::new(Time::from_secs(0.5)));
    let mut playback = Playback::start(gpu(), effects(), job(&project, Some(map)), clock, false, true, Box::new(|| {}));
    let deadline = Instant::now() + Duration::from_secs(20);
    let shown = loop {
        if let Some(shown) = playback.take() {
            break shown;
        }
        assert!(Instant::now() < deadline, "pas d'image");
        std::thread::sleep(Duration::from_millis(2));
    };
    let color = center(shown.pixels.as_ref().unwrap(), shown.image.width, shown.image.height);
    assert!(bluish(color), "proxy attendu : {color:?}");
}

#[test]
fn the_option_is_remembered_in_the_settings() {
    use kino_app::actions::Action;
    use kino_app::settings::Settings;
    let dir = scratch("proxys-reglage");
    let settings = dir.join("settings.json");
    let app = || {
        let (session, snapshot) = kino_session::Session::new(Project::new(""), None, Default::default());
        kino_app::KinoApp::new(session, snapshot, gpu(), None, kino_app::i18n::Lang::Fr)
            .with_settings(settings.clone())
            .with_proxy_cache(dir.join("proxys"))
    };
    let mut first = app();
    assert!(!first.proxies().enabled(), "coupée par défaut");
    let ctx = eframe::egui::Context::default();
    first.run(Action::ToggleProxies, &ctx);
    assert!(first.proxies().enabled());
    assert!(Settings::load(&settings).0.proxies);
    drop(first);
    let mut second = app();
    assert!(second.proxies().enabled(), "reprise des réglages");
    second.run(Action::ToggleProxies, &ctx);
    assert!(!Settings::load(&settings).0.proxies);
    // Le fichier ne garde que ce qui diffère des valeurs par défaut.
    assert!(!std::fs::read_to_string(&settings).unwrap().contains("proxies"));
}
