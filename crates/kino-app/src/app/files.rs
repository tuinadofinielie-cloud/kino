//! Le menu Fichier : nouveau, ouvrir, projets récents, enregistrer sous, et
//! la récupération proposée après un plantage.
//!
//! Tout ce qui ferme le projet ouvert passe par une « suite » (`Next`) : si le
//! projet est modifié, on demande d'abord quoi faire, et la suite n'a lieu
//! qu'une fois la réponse donnée (et l'enregistrement fait, s'il est demandé).
//! Les dialogues natifs attendent l'utilisateur : chacun tourne dans son fil
//! et renvoie son choix par un canal (principe 3).

use super::KinoApp;
use crate::i18n::{self, Lang};
use crate::inspector::InspectorPanel;
use crate::timeline_ui::TimelinePanel;
use eframe::egui::{self, ViewportCommand};
use kino_core::{Project, Time};
use kino_session::{recovery_for, recovery_path, Options, Request, Session, Snapshot};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::Arc;

/// Projets récents gardés dans les réglages.
pub const RECENT_MAX: usize = 10;

/// Ce qu'il faut pour ouvrir une session : où mettre la récupération d'un
/// projet sans titre, et qui prévenir quand un événement arrive.
#[derive(Clone, Default)]
pub struct SessionSetup {
    pub untitled_recovery: Option<PathBuf>,
    pub notify: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl SessionSetup {
    pub fn options(&self) -> Options {
        let notify = self.notify.clone().map(|n| Box::new(move || n()) as Box<dyn Fn() + Send>);
        Options { untitled_recovery: self.untitled_recovery.clone(), notify, ..Options::default() }
    }
}

/// Ce qui ferme le projet ouvert, une fois la question « enregistrer ? » réglée.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    Quit,
    New,
    /// Un document photo de cette taille.
    NewPhoto(u32, u32),
    /// Le dialogue « Ouvrir ».
    OpenDialog,
    Open(PathBuf),
}

/// La question en cours (une fenêtre modale).
#[derive(Clone, Debug, PartialEq)]
pub enum Prompt {
    /// Le projet est modifié : enregistrer avant `Next` ?
    Unsaved(Next),
    /// `path` a une copie de récupération plus récente que lui.
    Recover { path: PathBuf },
    /// Un projet sans titre a laissé cette copie en s'arrêtant.
    RecoverUntitled(PathBuf),
}

/// La réponse à une question.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// Enregistrer, puis faire la suite.
    Save(Next),
    /// Faire la suite sans enregistrer.
    Discard(Next),
    Cancel,
    /// Reprendre la copie de récupération.
    TakeCopy,
    /// Supprimer la copie (et ouvrir le fichier enregistré, s'il y en a un).
    DropCopy,
}

/// La réponse d'un dialogue natif.
#[derive(Debug)]
pub enum Picked {
    Open(PathBuf),
    SaveAs(PathBuf),
    /// Fermé sans choix.
    Nothing,
}

impl KinoApp {
    /// Comment ouvrir les sessions (récupération d'un projet sans titre,
    /// rafraîchissement de la fenêtre). Par défaut : rien de tout cela (tests).
    pub fn with_session_setup(mut self, setup: SessionSetup) -> KinoApp {
        self.setup = setup;
        self
    }

    /// Au lancement : ouvre `path`, ou propose la copie laissée par un projet
    /// sans titre si Kino s'est arrêté sans l'enregistrer.
    pub fn startup(mut self, path: Option<PathBuf>) -> KinoApp {
        match path {
            Some(path) => self.open_path(path),
            None => {
                if let Some(copy) = self.setup.untitled_recovery.clone().filter(|p| p.is_file()) {
                    tracing::warn!("copie d'un projet sans titre trouvée : {}", copy.display());
                    self.prompt = Some(Prompt::RecoverUntitled(copy));
                }
            }
        }
        self
    }

    pub fn prompt(&self) -> Option<&Prompt> {
        self.prompt.as_ref()
    }

    /// Les projets récents, le plus récent d'abord.
    pub fn recent(&self) -> &[String] {
        &self.settings.recent
    }

    /// Demande de fermer le projet ouvert pour faire `next` : tout de suite
    /// s'il est enregistré, après une question sinon.
    pub fn request(&mut self, next: Next, ctx: &egui::Context) {
        if self.snapshot.dirty {
            self.prompt = Some(Prompt::Unsaved(next));
        } else {
            self.proceed(next, ctx);
        }
    }

    fn proceed(&mut self, next: Next, ctx: &egui::Context) {
        match next {
            Next::Quit => {
                self.closing = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Next::New => {
                tracing::info!("nouveau projet");
                let (session, snapshot) = Session::new(Project::new(""), None, self.setup.options());
                self.replace(session, snapshot);
            }
            Next::NewPhoto(w, h) => {
                tracing::info!("nouvelle image {w} × {h}");
                match Project::new_photo("", w, h) {
                    Ok(project) => {
                        let (session, snapshot) = Session::new(project, None, self.setup.options());
                        self.replace(session, snapshot);
                    }
                    Err(e) => self.message = Some(e.0),
                }
            }
            Next::OpenDialog => self.pick_project(),
            Next::Open(path) => self.open_path(path),
        }
        ctx.request_repaint();
    }

    /// Ouvre `path` (sans rien demander pour le projet en cours : voir
    /// [`KinoApp::request`]). Une copie de récupération plus récente est proposée.
    pub fn open_path(&mut self, path: PathBuf) {
        let path = std::path::absolute(&path).unwrap_or(path);
        if recovery_for(&path).is_some() {
            tracing::warn!("copie de récupération plus récente que {}", path.display());
            self.prompt = Some(Prompt::Recover { path });
        } else {
            self.load(path, false);
        }
    }

    /// Ouvre `path`, ou sa copie de récupération si `recovered`.
    fn load(&mut self, path: PathBuf, recovered: bool) {
        let opened = if recovered {
            Session::recover(&path, self.setup.options())
        } else {
            Session::open(&path, self.setup.options())
        };
        match opened {
            Ok((session, snapshot)) => {
                tracing::info!("ouvert : {}{}", path.display(), if recovered { " (copie reprise)" } else { "" });
                self.replace(session, snapshot);
                self.remember(&path);
            }
            Err(e) => {
                let message = format!("{} {} : {e}", self.t("file.open_failed"), path.display());
                tracing::warn!("{message}");
                if !path.exists() {
                    self.forget(&path);
                }
                self.message = Some(message);
            }
        }
    }

    /// Le projet ouvert devient celui de `session`. L'ancienne session se ferme
    /// (et retire sa propre copie de récupération). Les panneaux repartent de zéro.
    fn replace(&mut self, session: Session, snapshot: Snapshot) {
        self.session = session;
        self.snapshot = snapshot;
        if let Some(agent) = &self.agent {
            agent.set_session(self.session.handle());
        }
        self.timeline = TimelinePanel::default();
        self.inspector = InspectorPanel::new(Arc::clone(&self.effects));
        self.viewer.playhead = Time::ZERO;
        self.message = None;
        self.after_save = None;
        // Le dossier `skills` du projet a changé avec lui.
        if self.skills.open {
            self.skills.refresh(self.snapshot.path.as_deref(), self.skills_global.as_deref());
        }
    }

    /// Enregistrer : dans le fichier du projet, ou dans celui qu'on choisit.
    pub fn save(&mut self) {
        if self.snapshot.path.is_some() {
            self.session.send(Request::Save);
        } else {
            self.pick_save_path();
        }
    }

    /// Enregistre sous `path` (« .kino » ajouté s'il manque) ; ce fichier
    /// devient celui du projet.
    pub fn save_as_path(&mut self, path: PathBuf) {
        let mut path = std::path::absolute(&path).unwrap_or(path);
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("kino")) {
            let mut name = path.into_os_string();
            name.push(".kino");
            path = PathBuf::from(name);
        }
        self.session.send(Request::SaveAs(path));
    }

    /// Enregistré : le fichier rejoint les récents, et la suite en attente a lieu.
    pub(super) fn saved(&mut self, path: &Path, ctx: &egui::Context) {
        self.remember(path);
        if let Some(next) = self.after_save.take() {
            self.proceed(next, ctx);
        }
    }

    /// Une réponse de dialogue natif, s'il en est arrivé une.
    pub(super) fn receive_picks(&mut self, ctx: &egui::Context) {
        while let Ok(picked) = self.picks.1.try_recv() {
            match picked {
                Picked::Open(path) => {
                    self.open_path(path);
                    ctx.request_repaint();
                }
                Picked::SaveAs(path) => self.save_as_path(path),
                // « Enregistrer » avant une suite, puis dialogue fermé : la suite tombe.
                Picked::Nothing => self.after_save = None,
            }
        }
    }

    fn pick_project(&self) {
        let lang = self.lang;
        let start = self.dialog_dir();
        spawn_dialog(self.picks.0.clone(), self.setup.notify.clone(), move || {
            let mut dialog = kino_dialog(lang).set_title(i18n::text(lang, "action.open"));
            if let Some(dir) = start {
                dialog = dialog.set_directory(dir);
            }
            dialog.pick_file().map_or(Picked::Nothing, Picked::Open)
        });
    }

    pub(super) fn pick_save_path(&self) {
        let lang = self.lang;
        let start = self.dialog_dir();
        let name = match &self.snapshot.path {
            Some(path) => path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            None if self.snapshot.project.name.is_empty() => format!("{}.kino", self.t("status.untitled")),
            None => format!("{}.kino", self.snapshot.project.name),
        };
        spawn_dialog(self.picks.0.clone(), self.setup.notify.clone(), move || {
            let mut dialog = kino_dialog(lang).set_title(i18n::text(lang, "action.save_as")).set_file_name(name);
            if let Some(dir) = start {
                dialog = dialog.set_directory(dir);
            }
            dialog.save_file().map_or(Picked::Nothing, Picked::SaveAs)
        });
    }

    /// Le dossier du projet ouvert, sinon celui du projet récent.
    fn dialog_dir(&self) -> Option<PathBuf> {
        let current = self.snapshot.path.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        let recent = || self.settings.recent.first().and_then(|p| Path::new(p).parent().map(Path::to_path_buf));
        current.or_else(recent).filter(|d| d.is_dir())
    }

    /// `path` en tête des projets récents.
    fn remember(&mut self, path: &Path) {
        let shown = path.to_string_lossy().into_owned();
        self.settings.recent.retain(|p| !same_file(p, &shown));
        self.settings.recent.insert(0, shown);
        self.settings.recent.truncate(RECENT_MAX);
        self.save_settings();
    }

    fn forget(&mut self, path: &Path) {
        let shown = path.to_string_lossy();
        let before = self.settings.recent.len();
        self.settings.recent.retain(|p| !same_file(p, &shown));
        if self.settings.recent.len() != before {
            self.save_settings();
        }
    }

    pub fn clear_recent(&mut self) {
        self.settings.recent.clear();
        self.save_settings();
    }

    /// Le sous-menu « Projets récents ».
    pub(super) fn recent_menu(&mut self, ui: &mut egui::Ui) -> Option<Next> {
        let mut chosen = None;
        ui.menu_button(self.t("menu.recent"), |ui| {
            if self.settings.recent.is_empty() {
                ui.label(egui::RichText::new(self.t("recent.none")).weak());
                return;
            }
            for path in &self.settings.recent {
                let name =
                    Path::new(path).file_stem().map_or_else(|| path.clone(), |s| s.to_string_lossy().into_owned());
                if ui.button(name).on_hover_text(path).clicked() {
                    chosen = Some(Next::Open(PathBuf::from(path)));
                }
            }
            ui.separator();
            if ui.button(self.t("recent.clear")).clicked() {
                self.clear_recent();
            }
        });
        chosen
    }

    /// La question en cours, dans une fenêtre modale.
    pub(super) fn prompt_window(&mut self, ctx: &egui::Context) {
        let Some(prompt) = self.prompt.clone() else { return };
        let t = |key| i18n::text(self.lang, key);
        let mut answer = None;
        let response = egui::Modal::new(egui::Id::unique("question")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            let mut button = |ui: &mut egui::Ui, key, then: Answer| {
                if ui.button(t(key)).clicked() {
                    answer = Some(then);
                }
            };
            match &prompt {
                Prompt::Unsaved(next) => {
                    let quit = *next == Next::Quit;
                    ui.heading(t("quit.title"));
                    ui.label(t(if quit { "quit.body" } else { "unsaved.body" }));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        button(ui, if quit { "quit.save" } else { "unsaved.save" }, Answer::Save(next.clone()));
                        button(
                            ui,
                            if quit { "quit.discard" } else { "unsaved.discard" },
                            Answer::Discard(next.clone()),
                        );
                        button(ui, if quit { "quit.cancel" } else { "unsaved.cancel" }, Answer::Cancel);
                    });
                }
                Prompt::Recover { path } => {
                    ui.heading(t("recover.title"));
                    ui.label(t("recover.body"));
                    // Le nom seul (le chemin complet en bulle) : lisible, et pareil sur toute machine.
                    let name =
                        path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into());
                    ui.label(egui::RichText::new(name).strong()).on_hover_text(path.display().to_string());
                    ui.add_space(8.0);
                    button(ui, "recover.take", Answer::TakeCopy);
                    button(ui, "recover.saved", Answer::DropCopy);
                    button(ui, "unsaved.cancel", Answer::Cancel);
                }
                Prompt::RecoverUntitled(_) => {
                    ui.heading(t("recover.title"));
                    ui.label(t("recover.untitled_body"));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        button(ui, "recover.untitled_take", Answer::TakeCopy);
                        button(ui, "recover.untitled_drop", Answer::DropCopy);
                    });
                }
            }
        });
        // Échap ou clic à côté : comme « Annuler », sauf pour la copie sans
        // titre, qu'une modification suivante écraserait : il faut choisir.
        let cancellable = !matches!(prompt, Prompt::RecoverUntitled(_));
        if answer.is_none() && response.should_close() && cancellable {
            answer = Some(Answer::Cancel);
        }
        if let Some(answer) = answer {
            self.answer(answer, ctx);
        }
    }

    /// Répond à la question en cours (bouton de la fenêtre, ou test).
    pub fn answer(&mut self, answer: Answer, ctx: &egui::Context) {
        let Some(prompt) = self.prompt.take() else { return };
        match (prompt, answer) {
            (Prompt::Unsaved(next), Answer::Save(_)) => {
                self.after_save = Some(next);
                self.save();
            }
            (Prompt::Unsaved(next), Answer::Discard(_)) => {
                tracing::info!("projet fermé sans enregistrer");
                self.proceed(next, ctx);
            }
            (Prompt::Recover { path }, Answer::TakeCopy) => self.load(path, true),
            (Prompt::Recover { path }, Answer::DropCopy) => {
                let copy = recovery_path(&path);
                tracing::info!("copie de récupération écartée : {}", copy.display());
                let _ = std::fs::remove_file(copy);
                self.load(path, false);
            }
            (Prompt::RecoverUntitled(copy), Answer::TakeCopy) => self.recover_untitled(&copy),
            (Prompt::RecoverUntitled(copy), Answer::DropCopy) => {
                tracing::info!("copie sans titre supprimée : {}", copy.display());
                let _ = std::fs::remove_file(copy);
            }
            (Prompt::RecoverUntitled(copy), _) => self.prompt = Some(Prompt::RecoverUntitled(copy)),
            _ => {}
        }
        ctx.request_repaint();
    }

    fn recover_untitled(&mut self, copy: &Path) {
        let mut setup = self.setup.options();
        setup.untitled_recovery = Some(copy.to_path_buf());
        match Session::recover_untitled(copy, setup) {
            Ok((session, snapshot)) => {
                tracing::info!("projet sans titre repris : {}", copy.display());
                self.replace(session, snapshot);
            }
            Err(e) => self.message = Some(format!("{} {} : {e}", self.t("file.open_failed"), copy.display())),
        }
    }
}

/// Deux chemins du même fichier (Windows ne distingue pas les majuscules).
fn same_file(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

fn kino_dialog(lang: Lang) -> rfd::FileDialog {
    rfd::FileDialog::new()
        .add_filter(i18n::text(lang, "file.dialog_kino"), &["kino"])
        .add_filter(i18n::text(lang, "library.dialog_all"), &["*"])
}

/// Lance le dialogue dans son fil ; sa réponse revient par `picks`, et
/// `notify` réveille la fenêtre pour qu'elle la lise.
fn spawn_dialog(
    picks: Sender<Picked>,
    notify: Option<Arc<dyn Fn() + Send + Sync>>,
    run: impl FnOnce() -> Picked + Send + 'static,
) {
    let spawned = std::thread::Builder::new().name("kino-dialogue".into()).spawn(move || {
        let _ = picks.send(run());
        if let Some(notify) = notify {
            notify();
        }
    });
    if let Err(e) = spawned {
        tracing::error!("dialogue impossible : {e}");
    }
}
