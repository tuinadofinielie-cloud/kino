//! Le panneau de la bibliothèque : médias du projet avec leur vignette,
//! import par dialogue ou par glisser-déposer, médias manquants signalés et
//! reliables.
//!
//! Le panneau ne touche pas au projet : les imports et reconnexions préparés
//! par le fil de [`crate::library`] reviennent sous forme de commandes, que
//! l'application envoie à la session (un import = un seul undo).

use crate::i18n::{self, Lang};
use crate::library::{Found, Job, Library, Lost, Problem, Thumb, EXTENSIONS};
use crate::theme;
use crate::waveform::Peaks;
use eframe::egui::{self, Color32, Stroke};
use kino_core::{Command, Media, MediaKind};
use kino_session::Snapshot;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Taille d'une vignette dans la liste.
const ROW_THUMB: egui::Vec2 = egui::vec2(64.0, 36.0);

/// Ce que porte un média glissé de la bibliothèque vers la timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MediaDrag(pub kino_core::Id);

/// Ce que l'on sait d'un fichier du projet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatus {
    /// Vérification en cours (existence, vignette).
    Checking,
    Present,
    Missing,
}

struct FileState {
    status: FileStatus,
    thumb: Option<egui::TextureHandle>,
}

pub struct LibraryPanel {
    library: Library,
    /// Le contexte egui, connu à la première image (voir la visionneuse).
    repaint: Arc<Mutex<Option<egui::Context>>>,
    files: HashMap<String, FileState>,
    /// Imports et reconnexions envoyés au fil, pas encore revenus.
    pending: usize,
    /// Fichiers non importés ou non reliés, affichés jusqu'à « Effacer ».
    problems: Vec<Problem>,
    /// Des fichiers sont tenus au-dessus de la fenêtre.
    hovering: bool,
    /// Formes d'onde arrivées, par chemin.
    waveforms: HashMap<String, Arc<Peaks>>,
}

impl LibraryPanel {
    /// `cache` : dossier des vignettes (`None` : rien sur le disque).
    pub fn new(cache: Option<PathBuf>) -> LibraryPanel {
        let repaint: Arc<Mutex<Option<egui::Context>>> = Arc::default();
        let notify = {
            let repaint = Arc::clone(&repaint);
            Box::new(move || {
                if let Some(ctx) = repaint.lock().ok().and_then(|c| c.clone()) {
                    ctx.request_repaint();
                }
            })
        };
        LibraryPanel {
            library: Library::start(cache, notify),
            repaint,
            files: HashMap::new(),
            pending: 0,
            problems: Vec::new(),
            hovering: false,
            waveforms: HashMap::new(),
        }
    }

    pub fn set_cache(&self, dir: Option<PathBuf>) {
        self.library.set_cache(dir);
    }

    /// L'état du fichier `path` du projet, s'il a déjà été vu.
    pub fn status(&self, path: &str) -> Option<FileStatus> {
        self.files.get(path).map(|f| f.status)
    }

    /// Le fichier `path` a une vignette affichée.
    /// La vignette du fichier `path`, si elle est arrivée.
    pub fn thumbnail(&self, path: &str) -> Option<&egui::TextureHandle> {
        self.files.get(path).and_then(|f| f.thumb.as_ref())
    }

    /// La forme d'onde du fichier `path`, si elle est arrivée.
    pub fn waveform(&self, path: &str) -> Option<&Arc<Peaks>> {
        self.waveforms.get(path)
    }

    pub fn has_thumb(&self, path: &str) -> bool {
        self.files.get(path).is_some_and(|f| f.thumb.is_some())
    }

    pub fn problems(&self) -> &[Problem] {
        &self.problems
    }

    /// Imports ou reconnexions en cours.
    pub fn busy(&self) -> bool {
        self.pending > 0
    }

    /// Importe `paths` (fichiers ou dossiers), comme un dépôt sur la fenêtre.
    pub fn import(&mut self, paths: Vec<PathBuf>, snapshot: &Snapshot) {
        self.pending += 1;
        self.library.import(paths, known(snapshot));
    }

    /// Relie le média manquant `media_id` à `path`.
    pub fn relink(&mut self, media_id: kino_core::Id, path: PathBuf, snapshot: &Snapshot) {
        let lost = self.lost(snapshot);
        let Some(target) = lost.iter().find(|l| l.media_id == media_id).cloned() else { return };
        self.pending += 1;
        self.library.relink(target, path, lost);
    }

    /// Prend les fichiers déposés, vérifie les médias nouveaux du projet et
    /// reçoit ce que le fil a trouvé. Rend les lots de commandes à envoyer à
    /// la session.
    pub fn update(&mut self, ctx: &egui::Context, snapshot: &Snapshot) -> Vec<Vec<Command>> {
        if let Ok(mut repaint) = self.repaint.lock() {
            repaint.get_or_insert_with(|| ctx.clone());
        }
        let (hovered, dropped) = ctx.input(|i| {
            let dropped: Vec<PathBuf> = i
                .raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect();
            (!i.raw.hovered_files.is_empty(), dropped)
        });
        self.hovering = hovered;
        if !dropped.is_empty() {
            tracing::info!("{} élément(s) déposé(s)", dropped.len());
            self.import(dropped, snapshot);
        }
        for media in &snapshot.project.media {
            if !self.files.contains_key(&media.path) {
                self.files.insert(media.path.clone(), FileState { status: FileStatus::Checking, thumb: None });
                self.library.inspect(media.path.clone(), media.kind);
                if media.kind == MediaKind::Audio || media.has_audio == Some(true) {
                    self.library.waveform(media.path.clone());
                }
            }
        }
        let mut batches = Vec::new();
        for found in self.library.poll() {
            self.accept(ctx, found, &mut batches);
        }
        batches
    }

    /// Attend un résultat du fil et le prend (tests).
    pub fn wait(&mut self, ctx: &egui::Context, timeout: Duration) -> Vec<Vec<Command>> {
        let mut batches = Vec::new();
        if let Some(found) = self.library.wait(timeout) {
            self.accept(ctx, found, &mut batches);
        }
        batches
    }

    fn accept(&mut self, ctx: &egui::Context, found: Found, batches: &mut Vec<Vec<Command>>) {
        match found {
            Found::Commands { commands, problems } => {
                self.pending = self.pending.saturating_sub(1);
                for problem in &problems {
                    tracing::info!("bibliothèque : {problem:?}");
                }
                self.problems.extend(problems);
                if !commands.is_empty() {
                    batches.push(commands);
                }
            }
            Found::Present { path, thumb } => {
                let texture = thumb.map(|t| texture(ctx, &path, &t));
                self.files.insert(path, FileState { status: FileStatus::Present, thumb: texture });
            }
            Found::Missing { path } => {
                tracing::warn!("média manquant : {path}");
                self.files.insert(path, FileState { status: FileStatus::Missing, thumb: None });
            }
            Found::Waveform { path, peaks } => {
                if let Some(peaks) = peaks {
                    self.waveforms.insert(path, peaks);
                }
            }
        }
    }

    /// Les médias du projet dont le fichier manque.
    fn lost(&self, snapshot: &Snapshot) -> Vec<Lost> {
        snapshot
            .project
            .media
            .iter()
            .filter(|m| self.status(&m.path) == Some(FileStatus::Missing))
            .map(|m| Lost { media_id: m.id, path: m.path.clone(), kind: m.kind })
            .collect()
    }

    /// Ouvre le dialogue d'import de fichiers (dans son fil).
    pub fn open_import(&mut self, snapshot: &Snapshot, lang: Lang) {
        self.pending += 1;
        pick_files(self.library.sender(), known(snapshot), lang);
    }

    /// Ouvre le dialogue d'import d'un dossier (dans son fil).
    pub fn open_import_folder(&mut self, snapshot: &Snapshot, lang: Lang) {
        self.pending += 1;
        pick_folder(self.library.sender(), known(snapshot), lang);
    }

    pub fn show(&mut self, ui: &mut egui::Ui, lang: Lang, snapshot: &Snapshot) {
        let t = |key| i18n::text(lang, key);
        ui.heading(t("panel.library"));
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("library.import")).on_hover_text(t("library.import_hint")).clicked() {
                self.open_import(snapshot, lang);
            }
            if ui.button(t("library.import_folder")).clicked() {
                self.open_import_folder(snapshot, lang);
            }
        });
        if self.pending > 0 {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(egui::RichText::new(t("library.busy")).weak());
            });
        }
        ui.separator();

        let missing =
            snapshot.project.media.iter().filter(|m| self.status(&m.path) == Some(FileStatus::Missing)).count();
        if missing > 0 {
            ui.colored_label(theme::MISSING, format!("{missing} {}", t("library.missing_count")));
        }
        self.show_problems(ui, lang);

        let rect = ui.available_rect_before_wrap();
        if snapshot.project.media.is_empty() {
            ui.label(egui::RichText::new(t("library.empty")).weak());
            ui.label(egui::RichText::new(t("library.drop")).weak());
        } else {
            let mut relink = None;
            egui::ScrollArea::vertical().show(ui, |ui| {
                for media in &snapshot.project.media {
                    if self.row(ui, lang, media) {
                        relink = Some(media);
                    }
                }
            });
            if let Some(media) = relink {
                self.pending += 1;
                pick_relink(self.library.sender(), media, self.lost(snapshot), lang);
            }
        }
        if self.hovering {
            ui.painter().rect_stroke(rect.shrink(2.0), 4.0, Stroke::new(2.0, theme::ACCENT), egui::StrokeKind::Inside);
        }
    }

    fn show_problems(&mut self, ui: &mut egui::Ui, lang: Lang) {
        if self.problems.is_empty() {
            return;
        }
        let t = |key| i18n::text(lang, key);
        egui::Frame::new().fill(ui.visuals().faint_bg_color).inner_margin(6.0).corner_radius(4.0).show(ui, |ui| {
            ui.label(format!("{} {}", self.problems.len(), t("library.not_imported")));
            // Les derniers seulement : un dossier entier refusé ne doit pas
            // remplir le panneau.
            for problem in self.problems.iter().rev().take(5) {
                let name = file_name(problem.path());
                let why = match problem {
                    Problem::AlreadyThere { .. } => t("problem.already").to_owned(),
                    Problem::Unreadable { .. } => t("problem.unreadable").to_owned(),
                    Problem::WrongKind { expected, .. } => {
                        format!("{} {}", t("problem.wrong_kind"), kind_text(lang, *expected))
                    }
                };
                let detail = match problem {
                    Problem::Unreadable { detail, .. } => format!("{}\n{detail}", problem.path()),
                    _ => problem.path().to_owned(),
                };
                ui.label(egui::RichText::new(format!("{name} : {why}")).weak()).on_hover_text(detail);
            }
            if ui.small_button(t("library.dismiss")).clicked() {
                self.problems.clear();
            }
        });
        ui.add_space(4.0);
    }

    /// Une ligne de la liste ; vrai si « Relier… » a été cliqué.
    fn row(&self, ui: &mut egui::Ui, lang: Lang, media: &Media) -> bool {
        let t = |key| i18n::text(lang, key);
        let state = self.files.get(&media.path);
        let status = state.map_or(FileStatus::Checking, |s| s.status);
        let mut relink = false;
        // Toute la ligne se glisse vers la timeline ; le bouton « Relier… » reste cliquable.
        let drag = ui.scope_id().with(("media", media.id));
        ui.dnd_drag_source(drag, MediaDrag(media.id), |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(ROW_THUMB, egui::Sense::hover());
                match state.and_then(|s| s.thumb.as_ref()) {
                    Some(thumb) => {
                        let size = thumb.size_vec2();
                        let scale = (ROW_THUMB.x / size.x).min(ROW_THUMB.y / size.y);
                        let shown = egui::Rect::from_center_size(rect.center(), size * scale);
                        ui.painter().rect_filled(rect, 2.0, theme::VIEWER_BACKGROUND);
                        ui.painter().image(
                            thumb.id(),
                            shown,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    None => {
                        let fill = if status == FileStatus::Missing {
                            theme::MISSING.linear_multiply(0.25)
                        } else {
                            ui.visuals().extreme_bg_color
                        };
                        ui.painter().rect_filled(rect, 2.0, fill);
                        let letter = match media.kind {
                            MediaKind::Video => "V",
                            MediaKind::Audio => "A",
                            MediaKind::Image => "I",
                        };
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            letter,
                            egui::FontId::proportional(14.0),
                            ui.visuals().weak_text_color(),
                        );
                    }
                }
                ui.vertical(|ui| {
                    ui.label(file_name(&media.path)).on_hover_text(&media.path);
                    let mut info = kind_text(lang, media.kind).to_owned();
                    if let Some(d) = media.duration {
                        info.push_str(&format!(" · {}", duration_text(d.as_secs())));
                    }
                    if let (Some(w), Some(h)) = (media.width, media.height) {
                        info.push_str(&format!(" · {w}×{h}"));
                    }
                    ui.label(egui::RichText::new(info).weak().small());
                    if status == FileStatus::Missing {
                        ui.horizontal(|ui| {
                            ui.colored_label(theme::MISSING, t("library.missing"));
                            relink =
                                ui.small_button(t("library.relink")).on_hover_text(t("library.relink_hint")).clicked();
                        });
                    }
                });
            });
        });
        relink
    }
}

/// Chemins déjà dans le projet (pas de doublon à l'import).
fn known(snapshot: &Snapshot) -> Vec<String> {
    snapshot.project.media.iter().map(|m| m.path.clone()).collect()
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned())
}

fn kind_text(lang: Lang, kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Video => i18n::text(lang, "kind.video"),
        MediaKind::Audio => i18n::text(lang, "kind.audio"),
        MediaKind::Image => i18n::text(lang, "kind.image"),
    }
}

/// « 4,2 s », « 1 min 05 s ».
pub fn duration_text(secs: f64) -> String {
    if secs < 60.0 {
        format!("{secs:.1} s").replace('.', ",")
    } else {
        let total = secs.round() as u64;
        format!("{} min {:02} s", total / 60, total % 60)
    }
}

fn texture(ctx: &egui::Context, path: &str, thumb: &Thumb) -> egui::TextureHandle {
    let size = [thumb.width as usize, thumb.height as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, &thumb.pixels);
    ctx.load_texture(format!("vignette:{path}"), image, egui::TextureOptions::LINEAR)
}

// Les dialogues natifs attendent l'utilisateur : chacun tourne dans son fil
// (principe 3) et confie le résultat au fil de la bibliothèque. Un dialogue
// fermé sans choix envoie un import vide, qui rend la main sans rien faire.

fn media_dialog(lang: Lang) -> rfd::FileDialog {
    rfd::FileDialog::new()
        .add_filter(i18n::text(lang, "library.dialog_media"), EXTENSIONS)
        .add_filter(i18n::text(lang, "library.dialog_all"), &["*"])
}

fn pick_files(jobs: Sender<Job>, known: Vec<String>, lang: Lang) {
    let title = i18n::text(lang, "library.import");
    spawn_dialog(move || {
        let paths = media_dialog(lang).set_title(title).pick_files().unwrap_or_default();
        let _ = jobs.send(Job::Import { paths, known });
    });
}

fn pick_folder(jobs: Sender<Job>, known: Vec<String>, lang: Lang) {
    let title = i18n::text(lang, "library.import_folder");
    spawn_dialog(move || {
        let paths = rfd::FileDialog::new().set_title(title).pick_folder().into_iter().collect();
        let _ = jobs.send(Job::Import { paths, known });
    });
}

fn pick_relink(jobs: Sender<Job>, media: &Media, others: Vec<Lost>, lang: Lang) {
    let lost = Lost { media_id: media.id, path: media.path.clone(), kind: media.kind };
    let title = format!("{} {}", i18n::text(lang, "library.relink_title"), file_name(&media.path));
    spawn_dialog(move || {
        let mut dialog = media_dialog(lang).set_title(title).set_file_name(file_name(&lost.path));
        // Le dossier d'origine s'il existe encore, sinon le dossier par défaut.
        if let Some(dir) = Path::new(&lost.path).parent().filter(|d| d.is_dir()) {
            dialog = dialog.set_directory(dir);
        }
        let job = match dialog.pick_file() {
            Some(path) => Job::Relink { lost, path, others },
            None => Job::Import { paths: Vec::new(), known: Vec::new() },
        };
        let _ = jobs.send(job);
    });
}

fn spawn_dialog(run: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name("kino-dialogue".into()).spawn(run) {
        tracing::error!("dialogue impossible : {e}");
    }
}
