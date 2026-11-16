//! Le terminal intégré, sans l'interface : un programme lancé dans un
//! pseudo-terminal (ConPTY sous Windows, par `portable-pty`), sa sortie lue
//! dans un fil et interprétée par `vt100` (grille de cellules, couleurs,
//! curseur, historique), et le clavier traduit en octets pour lui.

use eframe::egui::{Key, Modifiers};
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

/// Lignes gardées au-dessus de l'écran, pour remonter avec la molette.
pub const SCROLLBACK: usize = 5000;

/// Un programme qu'on peut lancer dans le terminal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Program {
    /// Nom affiché.
    pub name: String,
    /// Commande et arguments.
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
}

impl Program {
    pub fn new(name: &str, command: &str, args: &[&str]) -> Program {
        Program { name: name.into(), command: command.into(), args: args.iter().map(|a| a.to_string()).collect() }
    }
}

/// Les programmes proposés au départ : l'interpréteur de commandes, et les agents les plus courants.
pub fn default_programs() -> Vec<Program> {
    let shell = if cfg!(windows) {
        Program::new("PowerShell", "powershell.exe", &["-NoLogo"])
    } else {
        Program::new("Shell", "sh", &[])
    };
    vec![
        shell,
        Program::new("Claude Code", "claude", &[]),
        Program::new("Codex", "codex", &[]),
        Program::new("Gemini CLI", "gemini", &[]),
    ]
}

/// Ce que le fil de lecture partage avec l'interface.
struct Shared {
    parser: Mutex<vt100::Parser>,
    exited: AtomicBool,
}

pub struct Terminal {
    shared: Arc<Shared>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    master: Box<dyn MasterPty + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    reader: Option<JoinHandle<()>>,
    waiter: Option<JoinHandle<()>>,
    pub program: Program,
}

impl Terminal {
    /// Lance `program` dans `cwd`, avec `env` en plus de l'environnement de Kino.
    /// `notify` est appelé à chaque sortie du programme (pour redessiner).
    pub fn spawn(
        program: &Program,
        cwd: Option<PathBuf>,
        env: &[(String, String)],
        (rows, cols): (u16, u16),
        notify: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Terminal, String> {
        let (rows, cols) = (rows.max(2), cols.max(10));
        let pair = native_pty_system()
            .openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })
            .map_err(|e| format!("pseudo-terminal impossible à ouvrir : {e}"))?;
        let mut command = CommandBuilder::new(&program.command);
        command.args(&program.args);
        if let Some(cwd) = cwd.filter(|d| d.is_dir()) {
            command.cwd(cwd);
        }
        for (key, value) in env {
            command.env(key, value);
        }
        // Les programmes savent alors qu'ils parlent à un vrai terminal en couleurs.
        command.env("TERM", "xterm-256color");
        let mut child = pair
            .slave
            .spawn_command(command)
            .map_err(|e| format!("impossible de lancer « {} » : {e}", program.command))?;
        // Le côté programme appartient maintenant au programme : le garder ouvert empêcherait de voir sa fin.
        drop(pair.slave);
        let killer = child.clone_killer();
        let mut output = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer: Arc<Mutex<Box<dyn Write + Send>>> =
            Arc::new(Mutex::new(pair.master.take_writer().map_err(|e| e.to_string())?));
        let shared = Arc::new(Shared {
            parser: Mutex::new(vt100::Parser::new(nz(rows), nz(cols), SCROLLBACK)),
            exited: AtomicBool::new(false),
        });
        let reader = {
            let (shared, writer, notify) = (Arc::clone(&shared), Arc::clone(&writer), Arc::clone(&notify));
            std::thread::Builder::new()
                .name("kino-terminal".into())
                .spawn(move || {
                    let mut buf = [0u8; 16 * 1024];
                    loop {
                        match output.read(&mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                let reply = {
                                    let mut parser = shared.parser.lock().unwrap_or_else(|e| e.into_inner());
                                    parser.process(&buf[..n]);
                                    replies(&buf[..n], parser.screen())
                                };
                                if !reply.is_empty() {
                                    let mut writer = writer.lock().unwrap_or_else(|e| e.into_inner());
                                    let _ = writer.write_all(&reply).and_then(|_| writer.flush());
                                }
                                notify();
                            }
                        }
                    }
                })
                .map_err(|e| e.to_string())?
        };
        // Sous Windows, la sortie ne se ferme pas toujours à la fin du programme : on attend le programme lui-même.
        let waiter = {
            let (shared, notify) = (Arc::clone(&shared), Arc::clone(&notify));
            std::thread::Builder::new()
                .name("kino-terminal-fin".into())
                .spawn(move || {
                    let _ = child.wait();
                    shared.exited.store(true, Ordering::SeqCst);
                    notify();
                })
                .map_err(|e| e.to_string())?
        };
        Ok(Terminal {
            shared,
            writer,
            master: pair.master,
            killer,
            reader: Some(reader),
            waiter: Some(waiter),
            program: program.clone(),
        })
    }

    /// L'écran tel qu'il est (verrouillé le temps de le lire).
    pub fn parser(&self) -> MutexGuard<'_, vt100::Parser> {
        self.shared.parser.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Le texte visible, ligne par ligne (pour les tests et le journal).
    pub fn text(&self) -> String {
        self.parser().screen().contents()
    }

    pub fn exited(&self) -> bool {
        self.shared.exited.load(Ordering::SeqCst)
    }

    /// Envoie des octets au programme.
    pub fn write(&self, bytes: &[u8]) {
        if bytes.is_empty() || self.exited() {
            return;
        }
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writer.write_all(bytes).and_then(|_| writer.flush());
    }

    /// Change la taille (en cellules) ; ne fait rien si elle n'a pas changé.
    pub fn resize(&self, rows: u16, cols: u16) {
        let (rows, cols) = (rows.max(2), cols.max(10));
        let mut parser = self.parser();
        let (r, c) = parser.screen().size();
        if (r.get(), c.get()) == (rows, cols) {
            return;
        }
        parser.screen_mut().set_size(nz(rows), nz(cols));
        drop(parser);
        let _ = self.master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 });
    }

    /// Remonte (positif) ou redescend dans l'historique, en lignes.
    pub fn scroll(&self, lines: i32) {
        let mut parser = self.parser();
        let now = parser.screen().scrollback() as i64;
        let wanted = (now + lines as i64).max(0) as usize;
        parser.screen_mut().set_scrollback(wanted);
    }

    /// Arrête le programme.
    pub fn kill(&mut self) {
        let _ = self.killer.kill();
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        if !self.exited() {
            let _ = self.killer.kill();
        }
        if let Some(waiter) = self.waiter.take() {
            let _ = waiter.join();
        }
        // Le fil de lecture finit quand le pseudo-terminal se ferme (fermé avec `master`, après lui) ; on ne l'attend pas.
        drop(self.reader.take());
    }
}

fn nz(n: u16) -> NonZeroU16 {
    NonZeroU16::new(n.max(1)).expect("au moins 1")
}

/// Les réponses qu'un vrai terminal enverrait : la position du curseur (ConPTY
/// et beaucoup de programmes la demandent au démarrage et attendent la réponse).
fn replies(output: &[u8], screen: &vt100::Screen) -> Vec<u8> {
    let mut reply = Vec::new();
    for window in output.windows(4) {
        if window == b"\x1b[6n" {
            let (row, col) = screen.cursor_position();
            reply.extend_from_slice(format!("\x1b[{};{}R", row + 1, col + 1).as_bytes());
        }
    }
    reply
}

/// Les octets d'une touche (hors texte tapé, qui arrive par `Event::Text`).
/// `application_cursor` : le programme a demandé les flèches en mode application.
pub fn key_bytes(key: Key, modifiers: Modifiers, application_cursor: bool) -> Option<Vec<u8>> {
    let arrow = |c: u8| {
        if modifiers.ctrl || modifiers.shift || modifiers.alt {
            let m = 1 + modifiers.shift as u8 + 2 * modifiers.alt as u8 + 4 * modifiers.ctrl as u8;
            format!("\x1b[1;{m}{}", c as char).into_bytes()
        } else if application_cursor {
            vec![0x1b, b'O', c]
        } else {
            vec![0x1b, b'[', c]
        }
    };
    let bytes = match key {
        Key::Enter => vec![b'\r'],
        Key::Tab if modifiers.shift => b"\x1b[Z".to_vec(),
        Key::Tab => vec![b'\t'],
        Key::Backspace if modifiers.ctrl => vec![0x17],
        Key::Backspace => vec![0x7f],
        Key::Escape => vec![0x1b],
        Key::ArrowUp => arrow(b'A'),
        Key::ArrowDown => arrow(b'B'),
        Key::ArrowRight => arrow(b'C'),
        Key::ArrowLeft => arrow(b'D'),
        Key::Home => arrow(b'H'),
        Key::End => arrow(b'F'),
        Key::Insert => b"\x1b[2~".to_vec(),
        Key::Delete => b"\x1b[3~".to_vec(),
        Key::PageUp => b"\x1b[5~".to_vec(),
        Key::PageDown => b"\x1b[6~".to_vec(),
        Key::F1 => b"\x1bOP".to_vec(),
        Key::F2 => b"\x1bOQ".to_vec(),
        Key::F3 => b"\x1bOR".to_vec(),
        Key::F4 => b"\x1bOS".to_vec(),
        Key::F5 => b"\x1b[15~".to_vec(),
        Key::F6 => b"\x1b[17~".to_vec(),
        Key::F7 => b"\x1b[18~".to_vec(),
        Key::F8 => b"\x1b[19~".to_vec(),
        Key::F9 => b"\x1b[20~".to_vec(),
        Key::F10 => b"\x1b[21~".to_vec(),
        Key::F11 => b"\x1b[23~".to_vec(),
        Key::F12 => b"\x1b[24~".to_vec(),
        // Ctrl+lettre : le caractère de contrôle (Ctrl+C = 3, Ctrl+D = 4…). Le texte n'arrive pas pour ces touches.
        // `command` : Ctrl hors macOS (egui le met avec `ctrl`, les tests parfois seul).
        _ if (modifiers.ctrl || (modifiers.command && !modifiers.mac_cmd)) && !modifiers.alt => {
            let name = key.name();
            let c = name.chars().next().filter(|c| name.len() == 1 && c.is_ascii_alphabetic())?;
            vec![(c.to_ascii_uppercase() as u8) - b'A' + 1]
        }
        _ => return None,
    };
    Some(bytes)
}

/// Un collage : entouré des marques du collage si le programme les a demandées.
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed {
        format!("\x1b[200~{text}\x1b[201~").into_bytes()
    } else {
        text.into_bytes()
    }
}
