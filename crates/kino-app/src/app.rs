//! La fenêtre principale : menus, panneaux, barre d'état.
//!
//! L'interface lit l'instantané du projet que la session lui envoie et ne
//! modifie jamais le projet elle-même : chaque action devient une requête.

mod files;

pub use files::{Answer, Next, Picked, Prompt, SessionSetup, RECENT_MAX};

use crate::actions::{Action, Keymap};
use crate::i18n::{self, Lang};
use crate::inspector::InspectorPanel;
use crate::library_ui::LibraryPanel;
use crate::palette::Palette;
use crate::settings::Settings;
use crate::shortcuts_ui::ShortcutsWindow;
use crate::theme;
use crate::timeline_edit as edit;
use crate::timeline_ui::TimelinePanel;
use crate::viewer::Preview;
use crate::viewer_ui::ViewerPanel;
use eframe::egui::{self, ViewportCommand};
use kino_core::{Command, Id, Project, Time, TrackKind};
use kino_render::{EffectRegistry, Effects, Gpu};
use kino_session::{Event, Request, Session, Snapshot};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

/// Les onglets du panneau du bas, à la taille d'un titre.
fn bottom_tabs(ui: &mut egui::Ui, lang: Lang, bottom: &mut Bottom) {
    for (tab, key) in [(Bottom::Timeline, "panel.timeline"), (Bottom::Terminal, "bottom.terminal")] {
        let text = egui::RichText::new(i18n::text(lang, key)).heading();
        if ui.selectable_label(*bottom == tab, text).clicked() {
            *bottom = tab;
        }
    }
}

/// Le panneau du bas : la timeline ou le terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bottom {
    Timeline,
    Terminal,
}

pub struct KinoApp {
    session: Session,
    snapshot: Snapshot,
    lang: Lang,
    /// Nom de la carte graphique, pour la barre d'état.
    gpu: String,
    /// La carte, partagée avec l'export.
    gpu_handle: Arc<Gpu>,
    export: crate::export_ui::ExportWindow,
    viewer: ViewerPanel,
    library: LibraryPanel,
    proxies: crate::proxies::Proxies,
    /// Le contexte egui, pour que le fil des proxys fasse redessiner.
    proxy_repaint: Arc<std::sync::Mutex<Option<egui::Context>>>,
    timeline: TimelinePanel,
    inspector: InspectorPanel,
    keymap: Keymap,
    palette: Palette,
    shortcuts: ShortcutsWindow,
    history: crate::history_ui::HistoryWindow,
    curves: crate::curves::CurvesWindow,
    scopes: crate::scopes_ui::ScopesWindow,
    track: crate::track_ui::TrackWindow,
    effects_window: crate::effects_ui::EffectsWindow,
    ai_window: crate::ai_ui::AiWindow,
    silences: crate::silences_ui::SilencesWindow,
    scenes: crate::scenes_ui::ScenesWindow,
    transcript: crate::transcript_ui::TranscriptWindow,
    reframe: crate::reframe_ui::ReframeWindow,
    background: crate::background_ui::BackgroundWindow,
    generate: crate::generate_ui::GenerateWindow,
    new_photo: crate::photo_ui::NewPhotoWindow,
    skills: crate::skills_ui::SkillsWindow,
    /// Le dossier global des skills (aucun dans les tests qui n'en veulent pas).
    skills_global: Option<PathBuf>,
    terminal: crate::terminal_ui::TerminalPanel,
    connect: crate::connect_ui::ConnectWindow,
    /// Ce que montre le panneau du bas.
    bottom: Bottom,
    /// Le serveur local des agents (aucun dans les tests qui ne le demandent pas).
    agent: Option<crate::agent_server::AgentServer>,
    /// Les réglages lus au démarrage, et leur fichier (aucun dans les tests :
    /// rien n'est alors écrit).
    settings: Settings,
    settings_path: Option<PathBuf>,
    /// Le registre des effets, partagé par la visionneuse et l'inspecteur.
    effects: Arc<Effects>,
    /// Le dossier des effets de l'utilisateur (aucun dans les tests qui n'en veulent pas).
    effects_dir: Option<PathBuf>,
    /// Comment ouvrir une session (récupération sans titre, réveil de la fenêtre).
    setup: SessionSetup,
    /// Dernier refus ou échec, affiché dans la barre d'état jusqu'au suivant.
    message: Option<String>,
    /// La question posée (projet modifié, copie de récupération…).
    prompt: Option<Prompt>,
    /// Ce qui attend la fin de l'enregistrement demandé depuis une question.
    after_save: Option<Next>,
    /// Réponses des dialogues natifs, chacun dans son fil.
    picks: (Sender<Picked>, Receiver<Picked>),
    /// Fermeture acceptée : ne plus l'intercepter.
    closing: bool,
    title: String,
}

impl KinoApp {
    /// `render_state` : celui d'eframe quand l'interface dessine sur la carte
    /// `gpu` (les images de la visionneuse s'affichent alors sans copie).
    pub fn new(
        session: Session,
        snapshot: Snapshot,
        gpu: Arc<Gpu>,
        render_state: Option<egui_wgpu::RenderState>,
        lang: Lang,
    ) -> KinoApp {
        let (effects, problems) = kino_render::EffectRegistry::builtin();
        for problem in problems {
            tracing::error!("effet intégré refusé : {problem}");
        }
        let effects = Effects::new(effects);
        let effects_window = crate::effects_ui::EffectsWindow::new(Arc::clone(&effects));
        let proxy_repaint: Arc<std::sync::Mutex<Option<egui::Context>>> = Arc::default();
        let proxies = {
            let repaint = Arc::clone(&proxy_repaint);
            crate::proxies::Proxies::start(Box::new(move || {
                if let Some(ctx) = repaint.lock().ok().and_then(|c| c.clone()) {
                    ctx.request_repaint();
                }
            }))
        };
        KinoApp {
            proxies,
            proxy_repaint,
            session,
            snapshot,
            lang,
            gpu: gpu.adapter().to_owned(),
            gpu_handle: Arc::clone(&gpu),
            export: Default::default(),
            viewer: ViewerPanel::new(gpu, Arc::clone(&effects), render_state),
            inspector: InspectorPanel::new(Arc::clone(&effects)),
            effects,
            effects_dir: None,
            setup: SessionSetup::default(),
            prompt: None,
            after_save: None,
            picks: mpsc::channel(),
            library: LibraryPanel::new(None),
            timeline: TimelinePanel::default(),
            keymap: Keymap::default(),
            palette: Palette::default(),
            shortcuts: ShortcutsWindow::default(),
            history: Default::default(),
            curves: Default::default(),
            scopes: Default::default(),
            track: Default::default(),
            effects_window,
            ai_window: crate::ai_ui::AiWindow::new(kino_ai::Ai::default(), None, Vec::new()),
            silences: Default::default(),
            scenes: Default::default(),
            transcript: Default::default(),
            reframe: Default::default(),
            background: Default::default(),
            generate: Default::default(),
            new_photo: Default::default(),
            skills: Default::default(),
            skills_global: None,
            terminal: Default::default(),
            connect: Default::default(),
            bottom: Bottom::Timeline,
            agent: None,
            settings: Settings::default(),
            settings_path: None,
            message: None,
            closing: false,
            title: String::new(),
        }
    }

    fn t<'a>(&self, key: &'a str) -> &'a str {
        i18n::text(self.lang, key)
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    pub fn lang(&self) -> Lang {
        self.lang
    }

    pub fn inspector(&self) -> &crate::inspector::InspectorPanel {
        &self.inspector
    }

    pub fn viewer(&self) -> &ViewerPanel {
        &self.viewer
    }

    pub fn viewer_mut(&mut self) -> &mut ViewerPanel {
        &mut self.viewer
    }

    /// Le dernier refus ou échec affiché dans la barre d'état.
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    pub fn timeline(&self) -> &TimelinePanel {
        &self.timeline
    }

    pub fn timeline_mut(&mut self) -> &mut TimelinePanel {
        &mut self.timeline
    }

    pub fn library(&self) -> &LibraryPanel {
        &self.library
    }

    pub fn library_mut(&mut self) -> &mut LibraryPanel {
        &mut self.library
    }

    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    /// Ouvre « Brancher un agent », sur l'agent du programme choisi dans le terminal.
    pub fn open_connect(&mut self) {
        let agent = self
            .terminal
            .programs
            .get(self.terminal.chosen)
            .and_then(|p| crate::connect::Agent::for_command(&p.command));
        let places = crate::connect::Places::here(self.snapshot.path.clone());
        self.connect.open_for(agent, &places);
    }

    pub fn connect_window(&self) -> &crate::connect_ui::ConnectWindow {
        &self.connect
    }

    pub fn terminal_panel(&self) -> &crate::terminal_ui::TerminalPanel {
        &self.terminal
    }

    pub fn terminal_panel_mut(&mut self) -> &mut crate::terminal_ui::TerminalPanel {
        &mut self.terminal
    }

    pub fn bottom(&self) -> Bottom {
        self.bottom
    }

    /// Change le panneau du bas : le terminal prend la main en arrivant et la rend en partant.
    pub fn set_bottom(&mut self, bottom: Bottom, ctx: &egui::Context) {
        if bottom == self.bottom {
            return;
        }
        match bottom {
            Bottom::Terminal => self.terminal.want_focus = true,
            Bottom::Timeline => self.terminal.blur(ctx),
        }
        self.bottom = bottom;
    }

    /// Où et comment lancer un programme du terminal : dans le dossier du
    /// projet (sinon le dossier personnel), avec `KINO_AGENT` pour se brancher.
    pub fn terminal_launch(&self, ctx: &egui::Context) -> crate::terminal_ui::Launch {
        let cwd = self
            .snapshot
            .path
            .as_ref()
            .and_then(|p| p.parent().map(PathBuf::from))
            .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from));
        let mut env = Vec::new();
        if let Some(info) = self.agent.as_ref().and_then(|a| a.info_path()) {
            env.push((kino_agent::local::ENV.to_string(), info.display().to_string()));
        }
        let ctx = ctx.clone();
        crate::terminal_ui::Launch { cwd, env, notify: Arc::new(move || ctx.request_repaint()) }
    }

    pub fn history_window_mut(&mut self) -> &mut crate::history_ui::HistoryWindow {
        &mut self.history
    }

    pub fn curves_window_mut(&mut self) -> &mut crate::curves::CurvesWindow {
        &mut self.curves
    }

    /// Pose les répliques d'un fichier `.srt` sur une nouvelle piste « Sous-titres »
    /// (un seul Ctrl+Z) ; une erreur de lecture va dans la barre d'état.
    pub fn import_subtitles(&mut self, path: &std::path::Path) {
        match kino_core::read_srt_file(path) {
            Ok(cues) if cues.is_empty() => {
                self.message = Some(format!("{} : 0 {}", path.display(), self.t("subtitles.imported")))
            }
            Ok(cues) => {
                let n = cues.len();
                self.session.apply(vec![Command::AddSubtitles {
                    sequence_id: None,
                    track_id: None,
                    cues,
                    style: Default::default(),
                }]);
                self.message = Some(format!("{n} {}", self.t("subtitles.imported")));
            }
            Err(e) => self.message = Some(e),
        }
    }

    /// La piste dont on exporte les sous-titres : celle du clip de texte choisi,
    /// sinon la plus haute piste vidéo qui a des clips de texte.
    pub fn subtitle_track(&self) -> Option<Id> {
        let seq = self.snapshot.project.main();
        let is_text = |c: &kino_core::Clip| c.source == kino_core::Source::Generator(kino_core::Generator::Text);
        let selected =
            seq.tracks.iter().find(|t| t.clips.iter().any(|c| is_text(c) && self.timeline.selection().contains(&c.id)));
        selected
            .or_else(|| seq.tracks.iter().rev().find(|t| t.kind == TrackKind::Video && t.clips.iter().any(is_text)))
            .map(|t| t.id)
    }

    /// Écrit les clips de texte de la piste `track` dans `path`.
    pub fn export_subtitles(&mut self, track: Id, path: &std::path::Path) {
        let cues = kino_core::cues_of_track(&self.snapshot.project, track).unwrap_or_default();
        self.message = Some(match std::fs::write(path, kino_core::write_srt(&cues)) {
            Ok(()) => format!("{} {} {}", cues.len(), self.t("subtitles.exported"), path.display()),
            Err(e) => format!("{} : {e}", path.display()),
        });
    }

    /// Le message de la barre d'état (tests).
    pub fn status_message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Les fournisseurs d'IA (réglages lus de `path`, qui recevra les changements) et les problèmes à signaler.
    pub fn with_ai(mut self, ai: kino_ai::Ai, path: Option<PathBuf>, problems: Vec<String>) -> KinoApp {
        for p in &problems {
            tracing::warn!("{p}");
        }
        self.ai_window = crate::ai_ui::AiWindow::new(ai, path, problems);
        self
    }

    pub fn silences_window_mut(&mut self) -> &mut crate::silences_ui::SilencesWindow {
        &mut self.silences
    }

    pub fn new_photo_window_mut(&mut self) -> &mut crate::photo_ui::NewPhotoWindow {
        &mut self.new_photo
    }

    pub fn generate_window_mut(&mut self) -> &mut crate::generate_ui::GenerateWindow {
        &mut self.generate
    }

    pub fn generate_window(&self) -> &crate::generate_ui::GenerateWindow {
        &self.generate
    }

    pub fn background_window_mut(&mut self) -> &mut crate::background_ui::BackgroundWindow {
        &mut self.background
    }

    pub fn background_window(&self) -> &crate::background_ui::BackgroundWindow {
        &self.background
    }

    pub fn reframe_window_mut(&mut self) -> &mut crate::reframe_ui::ReframeWindow {
        &mut self.reframe
    }

    pub fn reframe_window(&self) -> &crate::reframe_ui::ReframeWindow {
        &self.reframe
    }

    pub fn transcript_window_mut(&mut self) -> &mut crate::transcript_ui::TranscriptWindow {
        &mut self.transcript
    }

    pub fn transcript_window(&self) -> &crate::transcript_ui::TranscriptWindow {
        &self.transcript
    }

    pub fn scenes_window_mut(&mut self) -> &mut crate::scenes_ui::ScenesWindow {
        &mut self.scenes
    }

    pub fn scenes_window(&self) -> &crate::scenes_ui::ScenesWindow {
        &self.scenes
    }

    pub fn silences_window(&self) -> &crate::silences_ui::SilencesWindow {
        &self.silences
    }

    pub fn ai_window_mut(&mut self) -> &mut crate::ai_ui::AiWindow {
        &mut self.ai_window
    }

    pub fn effects_window_mut(&mut self) -> &mut crate::effects_ui::EffectsWindow {
        &mut self.effects_window
    }

    pub fn inspector_mut(&mut self) -> &mut crate::inspector::InspectorPanel {
        &mut self.inspector
    }

    /// Le dernier message de la fenêtre de suivi (tests).
    pub fn track_window_message(&self) -> Option<String> {
        self.track.message().map(str::to_owned)
    }

    pub fn track_window_mut(&mut self) -> &mut crate::track_ui::TrackWindow {
        &mut self.track
    }

    pub fn scopes_window(&self) -> &crate::scopes_ui::ScopesWindow {
        &self.scopes
    }

    pub fn skills_window(&self) -> &crate::skills_ui::SkillsWindow {
        &self.skills
    }

    pub fn skills_window_mut(&mut self) -> &mut crate::skills_ui::SkillsWindow {
        &mut self.skills
    }

    /// Le dossier global des skills (`%APPDATA%\Kino\skills` dans l'application).
    /// À appeler avant `with_agent_server`, qui le donne aux agents.
    pub fn with_skills_dir(mut self, dir: PathBuf) -> KinoApp {
        self.skills_global = Some(dir);
        self
    }

    /// Charge aussi les effets de `dir` (`%APPDATA%\Kino\effects` dans
    /// l'application) ; les agents y écrivent ceux qu'ils créent. À appeler
    /// avant `with_agent_server`.
    pub fn with_effects_dir(mut self, dir: PathBuf) -> KinoApp {
        for problem in reload_effects(&self.effects, &dir) {
            tracing::warn!("{problem}");
        }
        self.effects_dir = Some(dir);
        self
    }

    /// Le registre des effets en service.
    pub fn effects(&self) -> Arc<EffectRegistry> {
        self.effects.current()
    }

    fn open_skills(&mut self) {
        self.skills.open_with(self.snapshot.path.as_deref(), self.skills_global.as_deref());
    }

    pub fn shortcuts_window(&self) -> &ShortcutsWindow {
        &self.shortcuts
    }

    pub fn shortcuts_window_mut(&mut self) -> &mut ShortcutsWindow {
        &mut self.shortcuts
    }

    /// Lit les réglages de `path` (raccourcis…) et y écrira les changements.
    /// Un réglage illisible est signalé dans la barre d'état, sans bloquer.
    pub fn with_settings(mut self, path: PathBuf) -> KinoApp {
        let (settings, problem) = Settings::load(&path);
        let (keymap, problems) = Keymap::with_overrides(&settings.shortcuts);
        let problems: Vec<String> = problem.into_iter().chain(problems).collect();
        for p in &problems {
            tracing::warn!("{p}");
        }
        if !problems.is_empty() {
            self.message = Some(problems.join(" ; "));
        }
        self.keymap = keymap;
        self.proxies.set_enabled(settings.proxies);
        if !settings.terminal_programs.is_empty() {
            self.terminal.programs = settings.terminal_programs.clone();
        }
        self.settings = settings;
        self.settings_path = Some(path);
        self
    }

    fn save_settings(&mut self) {
        self.settings.shortcuts = self.keymap.overrides();
        let Some(path) = &self.settings_path else { return };
        if let Err(e) = self.settings.save(path) {
            tracing::warn!("{e}");
            self.message = Some(e);
        }
    }

    /// Range les vignettes dans `dir` (rien sur le disque sans cela).
    pub fn with_thumb_cache(self, dir: PathBuf) -> KinoApp {
        self.library.set_cache(Some(dir));
        self
    }

    /// Range les proxys dans `dir` (sans cela, l'option ne fait rien).
    pub fn with_proxy_cache(mut self, dir: PathBuf) -> KinoApp {
        self.proxies.set_dir(Some(dir));
        self
    }

    /// Ouvre le serveur local des agents sur le projet ouvert ; son port et son
    /// jeton vont dans `info_path` (rien d'écrit sans chemin). Un échec est
    /// journalisé : l'application marche sans.
    pub fn with_agent_server(mut self, info_path: Option<PathBuf>) -> KinoApp {
        match crate::agent_server::AgentServer::start(
            self.session.handle(),
            Arc::clone(&self.effects),
            self.effects_dir.clone(),
            Arc::clone(&self.gpu_handle),
            self.skills_global.clone(),
            info_path,
        ) {
            Ok(server) => self.agent = Some(server),
            Err(e) => tracing::error!("{e}"),
        }
        self
    }

    pub fn agent_server(&self) -> Option<&crate::agent_server::AgentServer> {
        self.agent.as_ref()
    }

    pub fn export_window(&self) -> &crate::export_ui::ExportWindow {
        &self.export
    }

    pub fn export_window_mut(&mut self) -> &mut crate::export_ui::ExportWindow {
        &mut self.export
    }

    /// Lance l'export réglé dans la fenêtre (comme son bouton).
    pub fn start_export(&mut self) -> Result<(), String> {
        let (gpu, effects) = (Arc::clone(&self.gpu_handle), self.effects.current());
        self.export.start(gpu, effects, &self.snapshot, self.lang)
    }

    pub fn proxies(&self) -> &crate::proxies::Proxies {
        &self.proxies
    }

    /// Ouvre la sortie son du système pour la lecture. Sans carte son (ou si
    /// elle refuse), la lecture reste muette, à l'heure de la montre du système.
    pub fn with_audio(mut self) -> KinoApp {
        match crate::audio::AudioEngine::open() {
            Ok(engine) => {
                tracing::info!("son de la lecture sur {}", engine.device());
                self.viewer.set_transport(std::sync::Arc::new(engine));
            }
            Err(e) => {
                tracing::warn!("lecture sans son : {e}");
                self.message = Some(format!("{} {e}", self.t("status.no_audio")));
            }
        }
        self
    }

    /// Remplace le nom de la carte dans la barre d'état (images de référence
    /// identiques d'une machine à l'autre).
    pub fn with_gpu_label(mut self, label: &str) -> KinoApp {
        self.gpu = label.to_owned();
        self
    }

    /// Envoie des commandes à la session (tout ou rien, un seul undo) ; le
    /// nouvel instantané arrive à une image suivante.
    pub fn apply(&mut self, commands: Vec<kino_core::Command>) -> u64 {
        self.session.apply(commands)
    }

    /// Comme [`KinoApp::apply`], au nom d'un agent (son nom dans l'historique).
    pub fn apply_as(&mut self, commands: Vec<kino_core::Command>, author: &str) -> u64 {
        self.session.apply_as(commands, author)
    }

    /// Une image de l'interface.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.receive(ui.ctx());
        self.receive_picks(ui.ctx());
        // Le terminal prend son clavier avant les raccourcis de Kino.
        if self.bottom == Bottom::Terminal {
            let reserved = self.keymap.shortcuts(Action::Terminal).to_vec();
            self.terminal.take_input(ui.ctx(), &reserved);
        }
        self.keyboard(ui.ctx());
        self.handle_close(ui.ctx());
        if let Ok(mut repaint) = self.proxy_repaint.lock() {
            repaint.get_or_insert_with(|| ui.ctx().clone());
        }
        self.agent_asked();
        self.proxies.update(&self.snapshot.project);
        self.viewer.set_proxies(self.proxies.ready());
        self.viewer.update(ui.ctx(), &self.snapshot);
        for commands in self.library.update(ui.ctx(), &self.snapshot) {
            self.session.apply(commands);
        }

        egui::Panel::top("menus").show(ui, |ui| self.menus(ui));
        egui::Panel::bottom("etat").show(ui, |ui| self.status(ui));
        egui::Panel::bottom("timeline").resizable(true).default_size(290.0).size_range(120.0..=600.0).show(ui, |ui| {
            let lang = self.lang;
            let mut bottom = self.bottom;
            if bottom == Bottom::Terminal {
                ui.horizontal(|ui| bottom_tabs(ui, lang, &mut bottom));
                let launch = self.terminal_launch(ui.ctx());
                self.terminal.show(ui, self.lang, || launch);
                self.set_bottom(bottom, ui.ctx());
                return;
            }
            let before = self.viewer.playhead;
            let out = self.timeline.show(
                ui,
                self.lang,
                &self.snapshot,
                &self.library,
                &self.keymap,
                &mut self.viewer.playhead,
                &mut |ui| bottom_tabs(ui, lang, &mut bottom),
            );
            self.set_bottom(bottom, ui.ctx());
            for commands in out.batches {
                self.session.apply(commands);
            }
            if out.message.is_some() {
                self.message = out.message;
            }
            if self.viewer.playhead != before {
                // La visionneuse demande l'image à la prochaine image de l'interface.
                ui.ctx().request_repaint();
            }
        });
        egui::Panel::left("bibliotheque")
            .resizable(true)
            .default_size(240.0)
            .size_range(160.0..=480.0)
            .show(ui, |ui| self.library.show(ui, self.lang, &self.snapshot));
        egui::Panel::right("inspecteur").resizable(true).default_size(280.0).size_range(200.0..=520.0).show(ui, |ui| {
            let selection = self.timeline.selection().clone();
            let out = self.inspector.show(ui, self.lang, &self.snapshot, &selection, &mut self.viewer.playhead);
            for commands in out.batches {
                self.session.apply(commands);
            }
            if let Some(message) = out.message {
                self.message = Some(message);
            }
        });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::VIEWER_BACKGROUND))
            .show(ui, |ui| self.viewer.show(ui, self.lang, &self.snapshot, &self.keymap));
        self.agent_publish(ui.ctx());

        let ctx = ui.ctx().clone();
        if self.shortcuts.show(&ctx, self.lang, &mut self.keymap) {
            self.save_settings();
        }
        if self.palette.is_open() {
            let enabled: Vec<Action> = Action::ALL.iter().copied().filter(|&a| self.enabled(a)).collect();
            if let Some(action) = self.palette.show(&ctx, self.lang, &self.keymap, |a| enabled.contains(&a)) {
                self.run(action, &ctx);
            }
        }
        if std::mem::take(&mut self.terminal.connect_requested) {
            self.open_connect();
        }
        if self.connect.open {
            let places = crate::connect::Places::here(self.snapshot.path.clone());
            self.connect.show(&ctx, self.lang, &places);
        }
        self.skills.show(&ctx, self.lang, self.snapshot.path.as_deref(), self.skills_global.as_deref());
        self.ai_window.show(&ctx, self.lang);
        if let Some(done) = self.history.show(&ctx, self.lang, &self.snapshot) {
            self.session.send(kino_session::Request::GoTo(done));
        }
        let selection = self.timeline.selection().clone();
        if let Some(batch) = self.curves.show(&ctx, self.lang, &self.snapshot, &selection, self.viewer.playhead) {
            self.session.apply(batch);
        }
        match self.effects_window.show(&ctx, self.lang, &self.snapshot, &selection) {
            Some(crate::effects_ui::Asked::Commands(batch)) => {
                self.session.apply(batch);
            }
            Some(crate::effects_ui::Asked::Message(m)) => self.message = Some(m),
            None => {}
        }
        match self.transcript.show(&ctx, self.lang, &self.snapshot, &selection, self.ai_window.ai()) {
            Some(crate::transcript_ui::Asked::Commands(batch)) => {
                self.session.apply(batch);
            }
            Some(crate::transcript_ui::Asked::Seek(at)) => self.viewer.playhead = at,
            None => {}
        }
        if let Some((w, h)) = self.new_photo.show(&ctx, self.lang) {
            self.request(Next::NewPhoto(w, h), &ctx);
        }
        if let Some(path) = self.generate.show(&ctx, self.lang, &self.snapshot, self.ai_window.ai()) {
            self.library.import(vec![path], &self.snapshot);
        }
        if let Some(batch) = self.background.show(&ctx, self.lang, &self.snapshot, &selection, self.ai_window.ai()) {
            self.session.apply(batch);
        }
        if let Some(batch) = self.reframe.show(&ctx, self.lang, &self.snapshot) {
            self.session.apply(batch);
        }
        if let Some(batch) = self.scenes.show(&ctx, self.lang, &self.snapshot) {
            self.session.apply(batch);
        }
        if let Some(batch) = self.silences.show(&ctx, self.lang, &self.snapshot) {
            self.session.apply(batch);
        }
        if let Some(batch) = self.track.show(&ctx, self.lang, &self.snapshot, &selection, self.viewer.playhead) {
            self.session.apply(batch);
        }
        let shown = self.viewer.shown().map(|s| (s, self.viewer.serial()));
        self.scopes.show(&ctx, self.lang, &self.gpu_handle, shown);
        let (gpu, effects) = (Arc::clone(&self.gpu_handle), self.effects.current());
        if let Some(message) = self.export.show(&ctx, self.lang, &self.snapshot, &gpu, &effects) {
            self.message = Some(message);
        }
        self.prompt_window(&ctx);
    }

    /// Lit les réponses de la session.
    /// Ce que les agents ont demandé (tête de lecture, sélection), appliqué
    /// comme un geste de l'interface.
    fn agent_asked(&mut self) {
        let Some(agent) = &self.agent else { return };
        let asked = agent.take_asked();
        if let Some(at) = asked.playhead {
            self.viewer.playhead = at;
        }
        if let Some(clips) = asked.selection {
            self.timeline.set_selection(clips);
        }
    }

    /// Publie aux agents ce que l'interface montre, après les gestes de l'image.
    fn agent_publish(&self, ctx: &egui::Context) {
        if let Some(agent) = &self.agent {
            let selection = self.timeline.selection().iter().copied().collect();
            agent.publish(ctx, self.viewer.playhead, self.viewer.is_playing(), selection);
        }
    }

    fn receive(&mut self, ctx: &egui::Context) {
        let mut saved = None;
        for event in self.session.poll() {
            match event {
                Event::Changed(snapshot) => self.snapshot = snapshot,
                Event::Applied { .. } => self.message = None,
                Event::Refused { message, .. } => {
                    tracing::info!("refusé : {message}");
                    self.message = Some(message);
                }
                Event::Saved { path } => {
                    tracing::info!("enregistré : {}", path.display());
                    self.message = None;
                    saved = Some(path);
                }
                Event::SaveFailed { message } => {
                    tracing::warn!("{message}");
                    self.after_save = None;
                    self.message = Some(message);
                }
            }
        }
        // Après tous les événements : la suite peut remplacer la session, et
        // l'instantané qui suit `Saved` ne doit pas écraser celui du nouveau projet.
        if let Some(path) = saved {
            self.saved(&path, ctx);
        }
    }

    /// Les raccourcis : la combinaison attendue par la fenêtre des raccourcis
    /// d'abord, puis la table. Palette ou question ouverte : seule la palette répond.
    fn keyboard(&mut self, ctx: &egui::Context) {
        if self.shortcuts.take_keys(ctx, &mut self.keymap, self.lang) {
            self.save_settings();
        }
        let busy = self.palette.is_open() || self.prompt.is_some();
        for action in self.keymap.pressed(ctx, |a| !busy || a == Action::Palette) {
            self.run(action, ctx);
        }
    }

    /// L'action a-t-elle un sens maintenant ? (grisée sinon dans la palette)
    pub fn enabled(&self, action: Action) -> bool {
        let s = &self.snapshot;
        let sequence = s.project.main();
        match action {
            Action::Undo => s.can_undo,
            Action::Redo => s.can_redo,
            Action::Split => !self.timeline.split_commands(sequence, self.viewer.playhead).is_empty(),
            Action::FreezeFrame => self.timeline.freeze_command(sequence, self.viewer.playhead).is_some(),
            Action::Delete | Action::RippleDelete | Action::Deselect => !self.timeline.selection().is_empty(),
            Action::SelectAll => sequence.tracks.iter().any(|t| !t.clips.is_empty()),
            Action::ZoomIn | Action::ZoomOut | Action::ZoomFit => !sequence.tracks.is_empty(),
            Action::PlayPause | Action::PlayForward | Action::PlayReverse => sequence.duration() > Time::ZERO,
            Action::Pause => self.viewer.is_playing(),
            Action::Export => sequence.duration() > Time::ZERO,
            _ => true,
        }
    }

    /// Fait ce que dit l'action : même chemin pour le clavier, les menus et la palette.
    pub fn run(&mut self, action: Action, ctx: &egui::Context) {
        tracing::debug!("action : {}", action.id());
        let sequence = self.snapshot.project.main();
        let playhead = self.viewer.playhead;
        let mut batch = Vec::new();
        match action {
            Action::Palette => self.palette.toggle(),
            Action::Shortcuts => self.shortcuts.open = true,
            Action::History => self.history.open = true,
            Action::Curves => self.curves.open = true,
            Action::Scopes => self.scopes.open = true,
            Action::TrackPoint => self.track.open = true,
            Action::Transcript => self.transcript.open = true,
            Action::EffectsLibrary => self.effects_window.open = true,
            Action::Skills => self.open_skills(),
            Action::ConnectAgent => self.open_connect(),
            Action::Ai => self.ai_window.open = true,
            Action::RemoveSilences => self.silences.open = true,
            Action::SceneCuts => self.scenes.open = true,
            Action::Reframe => self.reframe.open = true,
            Action::RemoveBackground => self.background.open = true,
            Action::Terminal => {
                let next = if self.bottom == Bottom::Terminal { Bottom::Timeline } else { Bottom::Terminal };
                self.set_bottom(next, ctx);
            }
            Action::New => self.request(Next::New, ctx),
            Action::NewPhoto => self.new_photo.open = true,
            Action::Open => self.request(Next::OpenDialog, ctx),
            Action::Save => self.save(),
            Action::SaveAs => self.pick_save_path(),
            // La fermeture d'un projet modifié est interceptée par `handle_close`.
            Action::Quit => ctx.send_viewport_cmd(ViewportCommand::Close),
            Action::Undo => self.session.send(Request::Undo),
            Action::Redo => self.session.send(Request::Redo),
            Action::Import => self.library.open_import(&self.snapshot, self.lang),
            Action::ImportSubtitles => {
                let dialog = rfd::FileDialog::new()
                    .set_title(self.t("action.import_subtitles"))
                    .add_filter("SRT", &["srt", "SRT"]);
                if let Some(path) = dialog.pick_file() {
                    self.import_subtitles(&path);
                }
            }
            Action::ExportSubtitles => match self.subtitle_track() {
                None => self.message = Some(self.t("subtitles.none").into()),
                Some(track) => {
                    let mut dialog = rfd::FileDialog::new()
                        .set_title(self.t("action.export_subtitles"))
                        .add_filter("SRT", &["srt"])
                        .set_file_name(format!("{}.srt", self.snapshot.project.name));
                    if let Some(dir) = self.snapshot.path.as_deref().and_then(|p| p.parent()) {
                        dialog = dialog.set_directory(dir);
                    }
                    if let Some(path) = dialog.save_file() {
                        self.export_subtitles(track, &path);
                    }
                }
            },
            Action::ImportFolder => self.library.open_import_folder(&self.snapshot, self.lang),
            Action::Generate => self.generate.open = true,
            Action::Split => batch = self.timeline.split_commands(sequence, playhead),
            Action::FreezeFrame => batch = self.timeline.freeze_command(sequence, playhead).into_iter().collect(),
            Action::Delete => batch = self.timeline.delete_commands(sequence, false),
            Action::RippleDelete => batch = self.timeline.delete_commands(sequence, true),
            Action::SelectAll => self.timeline.select_all(sequence),
            Action::Deselect => self.timeline.escape(),
            Action::ToggleMagnet => self.timeline.magnet = !self.timeline.magnet,
            Action::AddVideoTrack => batch = vec![edit::add_track_command(sequence, TrackKind::Video)],
            Action::AddAudioTrack => batch = vec![edit::add_track_command(sequence, TrackKind::Audio)],
            Action::ZoomIn => self.timeline.zoom(true),
            Action::ZoomOut => self.timeline.zoom(false),
            Action::ZoomFit => self.timeline.fit(sequence),
            Action::PlayPause => self.viewer.toggle_play(&self.snapshot),
            Action::PlayReverse => self.viewer.shuttle(&self.snapshot, false),
            Action::Pause => self.viewer.stop(),
            Action::PlayForward => self.viewer.shuttle(&self.snapshot, true),
            Action::PreviousFrame => self.viewer.step(&self.snapshot, -1),
            Action::NextFrame => self.viewer.step(&self.snapshot, 1),
            Action::GoToStart => self.viewer.go_to_start(),
            Action::GoToEnd => self.viewer.go_to_end(&self.snapshot),
            Action::PreviewFull => self.viewer.preview = Preview::Full,
            Action::PreviewHalf => self.viewer.preview = Preview::Half,
            Action::PreviewQuarter => self.viewer.preview = Preview::Quarter,
            Action::Export => {
                let untitled = self.t("status.untitled");
                self.export.open_for(&self.snapshot, untitled);
            }
            Action::ToggleProxies => {
                let on = !self.proxies.enabled();
                self.proxies.set_enabled(on);
                self.settings.proxies = on;
                self.save_settings();
            }
            Action::ToggleLang => self.lang = if self.lang == Lang::Fr { Lang::En } else { Lang::Fr },
        }
        if !batch.is_empty() {
            self.session.apply(batch);
        }
        ctx.request_repaint();
    }

    /// Une ligne de menu pour `action`, avec son raccourci ; vrai si choisie.
    fn menu_item(&self, ui: &mut egui::Ui, action: Action) -> bool {
        let mut button = egui::Button::new(action.label(self.lang));
        if let Some(keys) = self.keymap.text(action, self.lang) {
            button = button.shortcut_text(keys);
        }
        if action == Action::ToggleProxies {
            button = button.selected(self.proxies.enabled());
        }
        ui.add_enabled(self.enabled(action), button).clicked()
    }

    /// Fermer un projet modifié demande confirmation.
    fn handle_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing && self.snapshot.dirty {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.prompt = Some(Prompt::Unsaved(Next::Quit));
        }
        let title = format!(
            "{}{} — Kino",
            if self.snapshot.dirty { "• " } else { "" },
            project_title(&self.snapshot.project, self.snapshot.path.as_deref(), self.t("status.untitled"))
        );
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    fn menus(&mut self, ui: &mut egui::Ui) {
        let menus: [(&str, &[Action]); 2] = [
            (
                "menu.edit",
                &[
                    Action::Undo,
                    Action::Redo,
                    Action::Split,
                    Action::FreezeFrame,
                    Action::Delete,
                    Action::RippleDelete,
                    Action::RemoveSilences,
                    Action::SceneCuts,
                    Action::Reframe,
                    Action::RemoveBackground,
                    Action::SelectAll,
                ],
            ),
            (
                "menu.view",
                &[
                    Action::Palette,
                    Action::Shortcuts,
                    Action::History,
                    Action::Curves,
                    Action::Scopes,
                    Action::TrackPoint,
                    Action::Transcript,
                    Action::EffectsLibrary,
                    Action::Skills,
                    Action::Terminal,
                    Action::ConnectAgent,
                    Action::Ai,
                    Action::ZoomFit,
                    Action::ToggleProxies,
                    Action::ToggleLang,
                ],
            ),
        ];
        let mut chosen = None;
        let mut next = None;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(self.t("menu.file"), |ui| {
                for action in [Action::New, Action::NewPhoto, Action::Open] {
                    if self.menu_item(ui, action) {
                        chosen = Some(action);
                    }
                }
                next = self.recent_menu(ui);
                ui.separator();
                for action in [Action::Save, Action::SaveAs] {
                    if self.menu_item(ui, action) {
                        chosen = Some(action);
                    }
                }
                ui.separator();
                for action in [Action::Import, Action::ImportFolder, Action::ImportSubtitles, Action::Generate] {
                    if self.menu_item(ui, action) {
                        chosen = Some(action);
                    }
                }
                ui.separator();
                for action in [Action::Export, Action::ExportSubtitles] {
                    if self.menu_item(ui, action) {
                        chosen = Some(action);
                    }
                }
                ui.separator();
                if self.menu_item(ui, Action::Quit) {
                    chosen = Some(Action::Quit);
                }
            });
            for (title, actions) in menus {
                ui.menu_button(self.t(title), |ui| {
                    for &action in actions {
                        // Un trait avant les gestes de montage et la langue.
                        if matches!(action, Action::Split | Action::ToggleProxies) {
                            ui.separator();
                        }
                        if self.menu_item(ui, action) {
                            chosen = Some(action);
                        }
                    }
                });
            }
        });
        if let Some(action) = chosen {
            self.run(action, ui.ctx());
        }
        if let Some(next) = next {
            self.request(next, ui.ctx());
        }
    }

    fn status(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let s = &self.snapshot;
            let name = project_title(&s.project, s.path.as_deref(), self.t("status.untitled"));
            // Un projet neuf, jamais modifié, n'est ni « modifié » ni « enregistré ».
            let state = match (s.dirty, &s.path) {
                (true, _) => format!(" · {}", self.t("status.modified")),
                (false, Some(_)) => format!(" · {}", self.t("status.saved")),
                (false, None) => String::new(),
            };
            ui.label(format!("{name}{state} · {} {}", self.t("status.revision"), s.revision));
            if let Some(message) = &self.message {
                ui.separator();
                ui.colored_label(theme::ACCENT, message);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(&self.gpu).weak());
                if let Some(fraction) = self.export.fraction() {
                    ui.separator();
                    ui.colored_label(theme::ACCENT, format!("{} {:.0} %", self.t("status.export"), fraction * 100.0));
                }
                let p = self.proxies.progress();
                if self.proxies.enabled() && p.total > 0 {
                    ui.separator();
                    let mut text = format!("{} {}/{}", self.t("status.proxies"), p.ready, p.total);
                    if let Some(part) = p.current {
                        text += &format!(" · {:.0} %", part * 100.0);
                    }
                    if p.failed > 0 {
                        text += &format!(" · {} {}", p.failed, self.t("status.proxies_failed"));
                    }
                    ui.label(egui::RichText::new(text).weak());
                }
            });
        });
    }
}

/// Nom affiché : le fichier s'il existe, sinon le nom du projet.
fn project_title(project: &Project, path: Option<&std::path::Path>, untitled: &str) -> String {
    match path.and_then(|p| p.file_stem()) {
        Some(stem) => stem.to_string_lossy().into_owned(),
        None if project.name.is_empty() => untitled.to_owned(),
        None => project.name.clone(),
    }
}

impl eframe::App for KinoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}

/// Relit les effets intégrés et ceux de `dir` (s'il existe), et met ce
/// registre en service. Renvoie ce qui n'a pas pu y entrer.
pub fn reload_effects(effects: &Effects, dir: &std::path::Path) -> Vec<String> {
    let dirs: Vec<&std::path::Path> = if dir.is_dir() { vec![dir] } else { Vec::new() };
    let (registry, problems) = EffectRegistry::load(&dirs);
    effects.replace(registry);
    problems
}
