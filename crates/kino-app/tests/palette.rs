//! Les actions, leurs raccourcis (écriture, table, fichier de réglages), la
//! recherche de la palette, puis la palette et la fenêtre des raccourcis dans
//! la fenêtre.

mod common;

use common::{gpu, scratch};
use eframe::egui::{Key, KeyboardShortcut, Modifiers};
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kino_app::actions::{self, Action, Keymap};
use kino_app::i18n::{self, Lang, TEXTS};
use kino_app::settings::Settings;
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

fn key(text: &str) -> KeyboardShortcut {
    actions::parse(text).unwrap()
}

#[test]
fn every_action_has_an_id_a_name_and_valid_defaults() {
    let mut ids = BTreeSet::new();
    for &action in Action::ALL {
        assert!(ids.insert(action.id()), "identifiant en double : {}", action.id());
        assert_eq!(Action::from_id(action.id()), Some(action));
        assert!(TEXTS.iter().any(|(k, _, _)| *k == action.label_key()), "nom manquant : {}", action.label_key());
        for text in action.defaults() {
            // Le format du fichier relu donne le même raccourci, réécrit à l'identique.
            assert_eq!(actions::write(&key(text)), *text, "{}", action.id());
        }
    }
    // Deux actions ne partagent pas un raccourci par défaut.
    let (_, problems) = Keymap::with_overrides(&BTreeMap::new());
    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn shortcuts_are_read_written_and_shown() {
    assert_eq!(key("Ctrl+Shift+Z"), KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z));
    assert_eq!(key("cmd + b"), KeyboardShortcut::new(Modifiers::COMMAND, Key::B));
    assert_eq!(key("Alt+Left"), KeyboardShortcut::new(Modifiers::ALT, Key::ArrowLeft));
    assert_eq!(key("s"), KeyboardShortcut::new(Modifiers::NONE, Key::S));
    assert!(actions::parse("Hyper+Z").unwrap_err().contains("Hyper"));
    assert!(actions::parse("Ctrl+Tralala").unwrap_err().contains("Tralala"));
    assert!(actions::parse("").is_err());

    assert_eq!(actions::display(&key("Ctrl+Shift+Z"), Lang::Fr), "Ctrl+Maj+Z");
    assert_eq!(actions::display(&key("Ctrl+Shift+Z"), Lang::En), "Ctrl+Shift+Z");
    assert_eq!(actions::display(&key("Shift+Delete"), Lang::Fr), "Maj+Suppr");
    assert_eq!(actions::display(&key("Left"), Lang::Fr), "Gauche");
    assert_eq!(actions::display(&key("Left"), Lang::En), "Left");
    assert_eq!(actions::display(&key("Ctrl+Plus"), Lang::Fr), "Ctrl++");
    assert_eq!(actions::display(&key("Ctrl+Minus"), Lang::En), "Ctrl+-");
}

#[test]
fn the_keymap_takes_overrides_and_keeps_one_owner_per_key() {
    let mut file = BTreeMap::new();
    file.insert("split".to_owned(), vec!["Ctrl+X".to_owned()]);
    file.insert("magnet".to_owned(), vec![]);
    file.insert("inconnue".to_owned(), vec!["Ctrl+Q".to_owned()]);
    file.insert("deselect".to_owned(), vec!["Escape".to_owned(), "Ctrl+Bof".to_owned()]);
    let (map, problems) = Keymap::with_overrides(&file);
    assert_eq!(map.shortcuts(Action::Split), &[key("Ctrl+X")]);
    assert!(map.shortcuts(Action::ToggleMagnet).is_empty());
    assert_eq!(map.shortcuts(Action::Deselect), &[key("Escape")]);
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(problems.iter().any(|p| p.contains("inconnue")));
    assert!(problems.iter().any(|p| p.contains("Bof")));
    // Seul ce qui diffère des valeurs par défaut retourne dans le fichier.
    let back = map.overrides();
    assert_eq!(back.len(), 2, "{back:?}");
    assert_eq!(back["split"], vec!["Ctrl+X"]);
    assert!(back["magnet"].is_empty());

    // Un raccourci réclamé par deux actions reste à la première.
    let mut file = BTreeMap::new();
    file.insert("split".to_owned(), vec!["Ctrl+Z".to_owned()]);
    let (map, problems) = Keymap::with_overrides(&file);
    assert_eq!(map.owner(&key("Ctrl+Z")), Some(Action::Undo));
    assert!(map.shortcuts(Action::Split).is_empty());
    assert_eq!(problems.len(), 1, "{problems:?}");

    // Changer un raccourci le retire à son ancien porteur ; « par défaut » ne le lui reprend pas.
    let mut map = Keymap::default();
    assert_eq!(map.bind(Action::Split, key("Ctrl+Z")), Some(Action::Undo));
    assert!(map.shortcuts(Action::Undo).is_empty());
    assert_eq!(map.reset(Action::Undo), vec![Action::Split]);
    assert!(map.shortcuts(Action::Undo).is_empty());
    assert_eq!(map.reset(Action::Split), Vec::<Action>::new());
    assert_eq!(map.reset(Action::Undo), Vec::<Action>::new());
    assert_eq!(map, Keymap::default());
    assert_eq!(
        map.hint(Lang::Fr, "timeline.split_hint", Action::Split),
        format!("{} (Ctrl+B)", i18n::text(Lang::Fr, "timeline.split_hint"))
    );
}

#[test]
fn the_palette_finds_actions_by_name() {
    let first = |q: &str, lang| actions::search(q, lang).first().copied();
    assert_eq!(first("couper", Lang::Fr), Some(Action::Split));
    assert_eq!(first("coup tete", Lang::Fr), Some(Action::Split));
    // Sans accents, et dans l'autre langue.
    assert_eq!(first("debut", Lang::Fr), Some(Action::GoToStart));
    assert_eq!(first("split", Lang::Fr), Some(Action::Split));
    assert_eq!(first("ANNULER", Lang::Fr), Some(Action::Undo));
    assert_eq!(first("undo", Lang::En), Some(Action::Undo));
    // Le nom qui commence par la recherche passe devant celui qui la contient.
    let zoom = actions::search("zoom", Lang::Fr);
    assert_eq!(zoom[0], Action::ZoomIn);
    assert!(zoom.contains(&Action::ZoomOut));
    assert!(actions::search("xyzzy", Lang::Fr).is_empty());
    // Sans recherche : tout, dans l'ordre de la liste.
    assert_eq!(actions::search("", Lang::En), Action::ALL);
}

#[test]
fn settings_survive_unknown_fields_and_broken_files() {
    let dir = scratch("reglages");
    let path = dir.join("settings.json");
    // Absent : valeurs par défaut, sans message.
    assert_eq!(Settings::load(&path), (Settings::default(), None));

    std::fs::write(&path, r#"{ "shortcuts": { "split": ["Ctrl+X"] }, "recent": ["a.kino"] }"#).unwrap();
    let (mut settings, problem) = Settings::load(&path);
    assert!(problem.is_none());
    assert_eq!(settings.shortcuts["split"], vec!["Ctrl+X"]);
    settings.shortcuts.clear();
    settings.save(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("recent") && !text.contains("shortcuts"), "{text}");

    std::fs::write(&path, "{ pas du json").unwrap();
    let (settings, problem) = Settings::load(&path);
    assert_eq!(settings, Settings::default());
    assert!(problem.unwrap().contains("illisible"));
    assert_eq!(std::fs::read_to_string(dir.join("settings.json.illisible")).unwrap(), "{ pas du json");
}

// ---- Dans la fenêtre ----

/// Une piste vidéo, une couleur unie de 0 à 4 s.
fn project() -> Project {
    let mut editor = Editor::new(Project::new("Palette"));
    let track = editor
        .apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: Some("V1".into()) })
        .unwrap()[0];
    editor
        .apply(Command::AddClip {
            track_id: track,
            media_id: None,
            source_sequence_id: None,
            generator: Some(Generator::Solid),
            start: Time::ZERO,
            source_in: None,
            duration: Some(Time::from_secs(4.0)),
            audio_track_id: None,
        })
        .unwrap();
    editor.project().clone()
}

fn harness(settings: Option<std::path::PathBuf>) -> Harness<'static, KinoApp> {
    let (session, snapshot) = Session::new(project(), None, Options::default());
    let mut app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_gpu_label("carte de test");
    if let Some(path) = settings {
        app = app.with_settings(path);
    }
    let (instance, adapter, device, queue) = gpu().handles();
    let mut harness = Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app);
    harness.state_mut().viewer_mut().playhead = Time::from_secs(1.0);
    settle(&mut harness);
    // L'image de la visionneuse arrive de son fil (lent en rendu logiciel) :
    // les images de référence l'attendent.
    let ready = |app: &KinoApp| app.viewer().shown().is_some_and(|s| s.job.at == Time::from_secs(1.0));
    until(&mut harness, "image de la visionneuse", ready);
    harness.run();
    harness
}

fn settle(harness: &mut Harness<'_, KinoApp>) {
    for _ in 0..4 {
        harness.step();
    }
}

fn until(harness: &mut Harness<'_, KinoApp>, what: &str, done: impl Fn(&KinoApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(harness.state()) {
        assert!(Instant::now() < deadline, "en attente : {what}");
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
}

fn clips(app: &KinoApp) -> usize {
    app.snapshot().project.main().tracks.iter().map(|t| t.clips.len()).sum()
}

#[test]
fn ctrl_k_opens_the_palette_and_enter_runs_the_action() {
    let mut harness = harness(None);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
    settle(&mut harness);
    assert!(harness.state().palette().is_open());
    // Le champ a la main : on tape directement.
    harness.get_by_label("Commande").type_text("coup tete");
    settle(&mut harness);
    assert_eq!(harness.state().palette().query(), "coup tete");
    harness.get_by_label_contains("Couper à la tête de lecture");
    harness.snapshot_options("palette", &egui_kittest::SnapshotOptions::new().threshold(1.0).max_failed_pixels(600));

    harness.key_press(Key::Enter);
    until(&mut harness, "coupe", |app| app.snapshot().revision == 1);
    assert_eq!(clips(harness.state()), 2);
    assert!(!harness.state().palette().is_open());

    // Échap ferme sans rien lancer ; une action grisée ne se lance pas.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
    settle(&mut harness);
    harness.get_by_label("Commande").type_text("retablir");
    settle(&mut harness);
    harness.key_press(Key::Enter);
    settle(&mut harness);
    assert!(harness.state().palette().is_open(), "« Rétablir » est grisé : rien à rétablir");
    harness.key_press(Key::Escape);
    settle(&mut harness);
    assert!(!harness.state().palette().is_open());
    assert_eq!(harness.state().snapshot().revision, 1);

    // Les flèches choisissent dans la liste : « Aperçu » donne pleine, demi, quart.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
    settle(&mut harness);
    harness.get_by_label("Commande").type_text("apercu");
    settle(&mut harness);
    harness.key_press(Key::ArrowDown);
    harness.key_press(Key::Enter);
    settle(&mut harness);
    assert_eq!(harness.state().viewer().preview, kino_app::viewer::Preview::Half);

    harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
    settle(&mut harness);
    harness.get_by_label("Commande").type_text("annuler");
    settle(&mut harness);
    harness.key_press(Key::Enter);
    until(&mut harness, "annulation", |app| clips(app) == 1 && app.snapshot().can_redo);
}

#[test]
fn shortcuts_come_from_the_settings_file() {
    let dir = scratch("raccourcis-fichier");
    let path = dir.join("settings.json");
    std::fs::write(&path, r#"{ "shortcuts": { "split": ["Alt+C"] } }"#).unwrap();
    let mut harness = harness(Some(path));
    assert!(harness.state().message().is_none(), "{:?}", harness.state().message());
    // L'ancien raccourci ne fait plus rien, le nouveau coupe.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::B);
    settle(&mut harness);
    assert_eq!(clips(harness.state()), 1);
    harness.key_press_modifiers(Modifiers::ALT, Key::C);
    until(&mut harness, "coupe", |app| clips(app) == 2);
    // Les bulles d'aide suivent la table.
    let hint = harness.state().keymap().hint(Lang::Fr, "timeline.split_hint", Action::Split);
    assert!(hint.ends_with("(Alt+C)"), "{hint}");
}

#[test]
fn a_shortcut_changed_in_the_window_is_saved() {
    let dir = scratch("raccourcis-fenetre");
    let path = dir.join("settings.json");
    let mut harness = harness(Some(path.clone()));
    harness.state_mut().shortcuts_window_mut().capture(Action::Split);
    settle(&mut harness);
    harness.get_by_label("Raccourcis clavier");
    harness.snapshot_options("raccourcis", &egui_kittest::SnapshotOptions::new().threshold(1.0).max_failed_pixels(600));
    // Ctrl+Z appartenait à « Annuler » : il passe à « Couper », et la fenêtre le dit.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(app.keymap().shortcuts(Action::Split), &[key("Ctrl+Z")]);
    assert!(app.keymap().shortcuts(Action::Undo).is_empty());
    assert!(app.shortcuts_window().note().unwrap().contains("Annuler"), "{:?}", app.shortcuts_window().note());
    assert_eq!(clips(app), 1, "la touche saisie ne doit rien lancer");
    let (settings, _) = Settings::load(&path);
    assert_eq!(settings.shortcuts["split"], vec!["Ctrl+Z"]);
    assert!(settings.shortcuts["undo"].is_empty());

    // Échap annule la saisie sans rien changer.
    harness.state_mut().shortcuts_window_mut().capture(Action::Undo);
    settle(&mut harness);
    harness.key_press(Key::Escape);
    settle(&mut harness);
    assert!(harness.state().shortcuts_window().capturing().is_none());
    assert!(harness.state().keymap().shortcuts(Action::Undo).is_empty());

    // Le nouveau raccourci marche aussitôt.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    until(&mut harness, "coupe", |app| clips(app) == 2);
}
