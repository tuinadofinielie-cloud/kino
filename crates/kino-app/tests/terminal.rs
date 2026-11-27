//! Le terminal intégré : traduction du clavier, vrai programme dans un
//! pseudo-terminal (sortie, entrée, variable `KINO_AGENT`, fin), dessin des
//! couleurs, et le panneau dans l'application (Ctrl+T, le clavier va au
//! programme et pas aux raccourcis de Kino).

mod common;

use common::gpu;
use eframe::egui::{self, Key, Modifiers};
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kino_app::actions::Action;
use kino_app::app::Bottom;
use kino_app::i18n::Lang;
use kino_app::terminal::{key_bytes, paste_bytes, Program, Terminal};
use kino_app::terminal_ui::paint_screen;
use kino_app::{theme, KinoApp};
use kino_core::{Command, Project, TrackKind};
use kino_session::{Options, Session};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn wait(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "en attente : {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

// L'interpréteur de commandes du système : cmd sous Windows, sh ailleurs.

/// L'interpréteur, en mode interactif.
#[cfg(windows)]
fn shell() -> Program {
    Program::new("cmd", "cmd.exe", &["/d", "/q"])
}
#[cfg(not(windows))]
fn shell() -> Program {
    Program::new("sh", "sh", &["-i"])
}

/// L'interpréteur qui lance `line` puis s'arrête.
#[cfg(windows)]
fn run(line: &str) -> Program {
    Program::new("cmd", "cmd.exe", &["/d", "/q", "/c", line])
}
#[cfg(not(windows))]
fn run(line: &str) -> Program {
    Program::new("sh", "sh", &["-c", line])
}

/// La ligne qui affiche `agent=` suivi de `KINO_AGENT`. Sous sh, `printf` et
/// pas `echo` : certains `echo` interprètent les `\` d'un chemin Windows.
#[cfg(windows)]
const SHOW_AGENT: &[u8] = b"echo agent=%KINO_AGENT%\r";
#[cfg(not(windows))]
const SHOW_AGENT: &[u8] = b"printf 'agent=%s\\n' \"$KINO_AGENT\"\r";

/// Vrai quand l'invite de l'interpréteur est affichée.
fn prompt_shown(text: &str) -> bool {
    text.contains(['>', '$', '#'])
}

fn quiet() -> Arc<dyn Fn() + Send + Sync> {
    Arc::new(|| {})
}

#[test]
fn keys_become_the_bytes_a_terminal_sends() {
    let none = Modifiers::NONE;
    assert_eq!(key_bytes(Key::Enter, none, false), Some(b"\r".to_vec()));
    assert_eq!(key_bytes(Key::Backspace, none, false), Some(vec![0x7f]));
    assert_eq!(key_bytes(Key::ArrowUp, none, false), Some(b"\x1b[A".to_vec()));
    assert_eq!(key_bytes(Key::ArrowUp, none, true), Some(b"\x1bOA".to_vec()), "mode application");
    assert_eq!(key_bytes(Key::ArrowLeft, Modifiers::CTRL, false), Some(b"\x1b[1;5D".to_vec()));
    assert_eq!(key_bytes(Key::C, Modifiers::CTRL, false), Some(vec![3]));
    assert_eq!(key_bytes(Key::D, Modifiers::CTRL, false), Some(vec![4]));
    assert_eq!(key_bytes(Key::Tab, Modifiers::SHIFT, false), Some(b"\x1b[Z".to_vec()));
    assert_eq!(key_bytes(Key::Delete, none, false), Some(b"\x1b[3~".to_vec()));
    // Une lettre seule arrive comme texte, pas comme touche.
    assert_eq!(key_bytes(Key::A, none, false), None);
    assert_eq!(paste_bytes("a\nb", false), b"a\rb".to_vec());
    assert_eq!(paste_bytes("x", true), b"\x1b[200~x\x1b[201~".to_vec());
}

#[test]
fn a_program_prints_into_the_grid_and_its_end_is_seen() {
    let term = Terminal::spawn(&run("echo bonjour-kino"), None, &[], (10, 60), quiet()).unwrap();
    wait("sortie du programme", || term.text().contains("bonjour-kino"));
    wait("fin du programme", || term.exited());
}

#[test]
fn typed_input_reaches_the_program_with_kino_agent_set() {
    let env = vec![("KINO_AGENT".to_string(), "C:\\essai\\agent.json".to_string())];
    let term = Terminal::spawn(&shell(), None, &env, (12, 70), quiet()).unwrap();
    term.write(SHOW_AGENT);
    wait("réponse de l'interpréteur", || term.text().contains("agent=C:\\essai\\agent.json"));
    term.resize(20, 100);
    let (rows, cols) = term.parser().screen().size();
    assert_eq!((rows.get(), cols.get()), (20, 100));
    term.write(b"exit\r");
    wait("fin de l'interpréteur", || term.exited());
}

#[test]
fn a_program_that_does_not_exist_is_a_readable_error() {
    let missing = Program::new("absent", "programme-qui-n-existe-pas-kino.exe", &[]);
    let err = Terminal::spawn(&missing, None, &[], (10, 40), quiet()).err().expect("lancement refusé");
    assert!(err.contains("programme-qui-n-existe-pas-kino.exe"), "{err}");
}

#[test]
fn colors_and_cursor_are_drawn() {
    let mut parser = vt100::Parser::new(6.try_into().unwrap(), 40.try_into().unwrap(), 0);
    parser.process(b"PS C:\\films> \x1b[32mclaude\x1b[0m --version\r\n");
    parser.process(b"\x1b[1;31merreur\x1b[0m \x1b[44m fond bleu \x1b[0m \x1b[38;2;255;160;0morange\x1b[0m\r\n");
    parser.process(b"\x1b[7m inverse \x1b[0m > ");
    // La carte partagée du processus : une deuxième carte qui rend en même temps qu'un autre test fait planter
    // les pilotes logiciels (SIGSEGV avec lavapipe, `STATUS_ACCESS_VIOLATION` avec WARP).
    let (instance, adapter, device, queue) = gpu().handles();
    let mut harness = Harness::builder()
        .with_size([360.0, 110.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .build_ui(move |ui| {
            let font = egui::FontId::monospace(13.0);
            let cell = ui.fonts_mut(|f| egui::vec2(f.glyph_width(&font, 'M'), f.row_height(&font)));
            let rect = ui.max_rect();
            ui.painter().rect_filled(rect, 0.0, egui::Color32::from_rgb(18, 18, 20));
            paint_screen(ui.painter(), rect.min + egui::vec2(4.0, 4.0), cell, &font, parser.screen(), true);
        });
    harness.run();
    harness.snapshot_options("terminal", &common::snapshot_options().threshold(1.0).max_failed_pixels(200));
}

fn harness() -> Harness<'static, KinoApp> {
    let (session, snapshot) = Session::new(Project::new("terminal"), None, Options::default());
    let app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr);
    let (instance, adapter, device, queue) = gpu().handles();
    Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app)
}

#[test]
fn in_the_application_the_keyboard_goes_to_the_program_not_to_kino() {
    let mut harness = harness();
    harness.state_mut().apply(vec![Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }]);
    let deadline = Instant::now() + Duration::from_secs(10);
    while harness.state().snapshot().revision == 0 {
        assert!(Instant::now() < deadline);
        harness.step();
    }
    harness.state_mut().run(Action::Terminal, &egui::Context::default());
    assert_eq!(harness.state().bottom(), Bottom::Terminal);
    harness.state_mut().terminal_panel_mut().programs = vec![shell()];
    // Le panneau du bas s'agrandit pour le terminal : on laisse la mise en page se poser avant de cliquer.
    for _ in 0..4 {
        harness.step();
    }
    harness.get_by_label("Lancer").click();
    harness.step();
    harness.get_by_label("Écran du terminal").click();
    harness.step();
    harness.step();
    assert!(harness.state().terminal_panel().focused, "le terminal a la main après un clic");
    // Comme quelqu'un qui tape : après l'invite (cmd vide ce qui arrive avant).
    let deadline = Instant::now() + Duration::from_secs(20);
    while !prompt_shown(&harness.state().terminal_panel().terminal.as_ref().unwrap().text()) {
        assert!(Instant::now() < deadline, "pas d'invite de l'interpréteur");
        std::thread::sleep(Duration::from_millis(20));
        harness.step();
    }

    // Ctrl+Z va au programme : le projet garde sa piste.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.step();
    // Pour cmd, Ctrl+Z marque la fin de la saisie et ferait jeter la ligne : Échap l'efface d'abord.
    // (sh, lui, prendrait Échap comme un caractère de la commande.)
    if cfg!(windows) {
        harness.key_press(Key::Escape);
        harness.step();
    }
    for c in "echo tape-dans-kino".chars() {
        harness.event(egui::Event::Text(c.to_string()));
    }
    harness.key_press(Key::Enter);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        harness.step();
        let text = harness.state().terminal_panel().terminal.as_ref().unwrap().text();
        // La ligne écrite par echo (la commande tapée, elle, commence par « echo »).
        if text.lines().any(|l| l.trim() == "tape-dans-kino") {
            break;
        }
        assert!(Instant::now() < deadline, "le texte tapé n'est pas arrivé : {text}");
        std::thread::sleep(Duration::from_millis(20));
    }
    for _ in 0..5 {
        harness.step();
    }
    assert_eq!(harness.state().snapshot().project.main().tracks.len(), 1, "Ctrl+Z n'a rien annulé dans Kino");
    assert!(!harness.state().snapshot().can_redo);

    // Ctrl+T reste à Kino même dans le terminal : retour à la timeline, où Ctrl+Z annule de nouveau.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::T);
    harness.step();
    assert_eq!(harness.state().bottom(), Bottom::Timeline);
    assert!(!harness.state().terminal_panel().focused);
    harness.step();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !harness.state().snapshot().project.main().tracks.is_empty() {
        assert!(Instant::now() < deadline, "Ctrl+Z devait annuler dans la timeline");
        harness.step();
    }
}
