//! Les textes de l'interface, en français et en anglais.
//!
//! Chaque texte a une clé ; l'interface n'écrit jamais une phrase en dur
//! (principe 7). Ajouter une ligne ici suffit pour un nouveau texte : un test
//! vérifie que chaque clé employée dans le code existe et que ses deux langues
//! sont remplies.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    Fr,
    En,
}

impl Lang {
    /// `KINO_LANG=en` choisit l'anglais ; le français sinon (en attendant les réglages).
    pub fn from_env() -> Lang {
        match std::env::var("KINO_LANG").as_deref() {
            Ok("en") => Lang::En,
            _ => Lang::Fr,
        }
    }
}

/// Clé, français, anglais.
pub const TEXTS: &[(&str, &str, &str)] = &[
    ("menu.file", "Fichier", "File"),
    ("menu.edit", "Édition", "Edit"),
    ("menu.view", "Affichage", "View"),
    ("action.save", "Enregistrer", "Save"),
    ("action.quit", "Quitter", "Quit"),
    ("action.undo", "Annuler", "Undo"),
    ("action.redo", "Rétablir", "Redo"),
    ("action.lang", "English", "Français"),
    ("panel.library", "Bibliothèque", "Library"),
    ("panel.viewer", "Visionneuse", "Viewer"),
    ("panel.inspector", "Inspecteur", "Inspector"),
    ("panel.timeline", "Timeline", "Timeline"),
    ("library.empty", "Aucun média dans le projet.", "No media in the project."),
    ("inspector.empty", "Rien de sélectionné.", "Nothing selected."),
    ("timeline.empty", "Aucune piste dans la séquence.", "No track in the sequence."),
    ("track.video", "Vidéo", "Video"),
    ("track.audio", "Audio", "Audio"),
    ("track.clips", "clips", "clips"),
    ("status.untitled", "Sans titre", "Untitled"),
    ("status.modified", "modifié", "modified"),
    ("status.saved", "enregistré", "saved"),
    ("status.revision", "révision", "revision"),
    (
        "status.no_path",
        "Pas encore de fichier pour ce projet : l'enregistrement sous un nom arrive avec le menu Fichier.",
        "This project has no file yet: saving under a name comes with the File menu.",
    ),
    ("viewer.start", "Début", "Start"),
    ("viewer.previous", "Image précédente (←)", "Previous frame (←)"),
    ("viewer.next", "Image suivante (→)", "Next frame (→)"),
    ("viewer.end", "Fin", "End"),
    ("viewer.preview", "Aperçu", "Preview"),
    ("viewer.failed", "Rendu impossible :", "Rendering failed:"),
    ("preview.full", "Pleine", "Full"),
    ("preview.half", "Moitié", "Half"),
    ("preview.quarter", "Quart", "Quarter"),
    ("quit.title", "Modifications non enregistrées", "Unsaved changes"),
    (
        "quit.body",
        "Le projet a été modifié depuis le dernier enregistrement.",
        "The project changed since it was last saved.",
    ),
    ("quit.save", "Enregistrer et quitter", "Save and quit"),
    ("quit.discard", "Quitter sans enregistrer", "Quit without saving"),
    ("quit.cancel", "Continuer le montage", "Keep editing"),
];

/// Le texte de `key` dans `lang`. Une clé inconnue s'affiche telle quelle
/// (visible à l'écran, et refusée par le test).
pub fn text(lang: Lang, key: &str) -> &str {
    match TEXTS.iter().find(|(k, _, _)| *k == key) {
        Some((_, fr, en)) => match lang {
            Lang::Fr => fr,
            Lang::En => en,
        },
        None => key,
    }
}
