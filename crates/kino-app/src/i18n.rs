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
    (
        "library.drop",
        "Glissez des fichiers ou un dossier sur la fenêtre pour les importer.",
        "Drop files or a folder on the window to import them.",
    ),
    ("library.import", "Importer…", "Import…"),
    (
        "library.import_hint",
        "Vidéos, sons et images (plusieurs à la fois)",
        "Videos, sounds and pictures (several at once)",
    ),
    ("library.import_folder", "Importer un dossier…", "Import a folder…"),
    ("library.busy", "Analyse des fichiers…", "Analysing files…"),
    ("library.missing", "Fichier manquant", "Missing file"),
    ("library.missing_count", "média(s) manquant(s)", "missing media"),
    ("library.relink", "Relier…", "Relink…"),
    (
        "library.relink_hint",
        "Choisir le fichier déplacé ; les autres fichiers manquants du même dossier suivent.",
        "Pick the moved file; the other missing files from the same folder follow.",
    ),
    ("library.relink_title", "Relier", "Relink"),
    ("library.not_imported", "fichier(s) non importé(s) ou non relié(s)", "file(s) not imported or not relinked"),
    ("library.dismiss", "Effacer", "Dismiss"),
    ("library.dialog_media", "Médias", "Media"),
    ("library.dialog_all", "Tous les fichiers", "All files"),
    ("problem.already", "déjà dans la bibliothèque", "already in the library"),
    ("problem.unreadable", "illisible", "unreadable"),
    ("problem.wrong_kind", "ce n'est pas un fichier attendu :", "not the expected kind:"),
    ("kind.video", "Vidéo", "Video"),
    ("kind.audio", "Son", "Sound"),
    ("kind.image", "Image", "Picture"),
    ("inspector.empty", "Rien de sélectionné.", "Nothing selected."),
    ("inspector.many", "{n} clips sélectionnés : choisissez-en un pour le régler.", "{n} clips selected: pick one to adjust it."),
    ("inspector.reset", "Valeur par défaut", "Reset to default"),
    ("inspector.effects", "Effets", "Effects"),
    ("inspector.add_effect", "Ajouter un effet…", "Add an effect…"),
    ("inspector.remove", "Retirer", "Remove"),
    ("inspector.remove_effect", "Retirer l'effet", "Remove the effect"),
    ("inspector.unknown_effect", "Effet inconnu de cette version : il est conservé mais pas rendu.", "Effect unknown to this version: kept but not rendered."),
    ("inspector.transition", "Transition vers le clip suivant", "Transition to the next clip"),
    ("inspector.add_transition", "Ajouter une transition…", "Add a transition…"),
    ("inspector.remove_transition", "Retirer la transition", "Remove the transition"),
    ("inspector.no_neighbor", "Aucun clip ne suit celui-ci bord à bord.", "No clip follows this one edge to edge."),
    ("inspector.kind", "Type", "Kind"),
    ("inspector.align", "Placement", "Placement"),
    ("inspector.frames", " im", " fr"),
    ("inspector.key_add", "Poser une image clé à la tête de lecture", "Add a keyframe at the playhead"),
    ("inspector.key_remove", "Retirer l'image clé de la tête de lecture", "Remove the keyframe at the playhead"),
    ("inspector.key_previous", "Image clé précédente", "Previous keyframe"),
    ("inspector.key_next", "Image clé suivante", "Next keyframe"),
    ("align.center", "À cheval sur la coupe", "Centered on the cut"),
    ("align.start", "Commence à la coupe", "Starts at the cut"),
    ("align.end", "Finit à la coupe", "Ends at the cut"),
    ("prop.position", "Position", "Position"),
    ("prop.scale", "Échelle", "Scale"),
    ("prop.rotation", "Rotation", "Rotation"),
    ("prop.anchor", "Point d'ancrage", "Anchor point"),
    ("prop.opacity", "Opacité", "Opacity"),
    ("prop.blend_mode", "Fusion", "Blend mode"),
    ("prop.volume", "Volume (dB)", "Volume (dB)"),
    ("prop.pan", "Panoramique", "Pan"),
    ("prop.color", "Couleur", "Color"),
    ("prop.text", "Texte", "Text"),
    ("prop.font_size", "Taille du texte", "Font size"),
    ("prop.unknown", "Propriété", "Property"),
    ("blend.normal", "Normal", "Normal"),
    ("blend.add", "Addition", "Add"),
    ("blend.multiply", "Produit", "Multiply"),
    ("blend.screen", "Superposition", "Screen"),
    ("blend.overlay", "Incrustation", "Overlay"),
    ("blend.darken", "Obscurcir", "Darken"),
    ("blend.lighten", "Éclaircir", "Lighten"),
    ("blend.difference", "Différence", "Difference"),
    ("blend.unknown", "Autre", "Other"),
    ("timeline.empty", "Aucune piste : ajoutez-en avec « + Vidéo » et « + Audio », puis glissez-y des médias de la bibliothèque.", "No track: add some with \"+ Video\" and \"+ Audio\", then drag media onto them from the library."),
    ("track.video", "Vidéo", "Video"),
    ("track.audio", "Audio", "Audio"),
    ("track.mute_hint", "Couper le son de la piste (ou le rétablir)", "Mute the track (or unmute it)"),
    ("track.lock_hint", "Verrouiller la piste : ses clips ne bougent plus", "Lock the track: its clips stay put"),
    ("timeline.magnet", "Aimant", "Snap"),
    ("timeline.magnet_hint", "Aimanter les bords des clips (S)", "Snap clip edges (S)"),
    ("timeline.split", "Couper", "Split"),
    (
        "timeline.split_hint",
        "Couper à la tête de lecture les clips choisis, ou tous sans choix (Ctrl+B)",
        "Split the selected clips at the playhead, or all of them if none is selected (Ctrl+B)",
    ),
    ("timeline.add_video", "+ Vidéo", "+ Video"),
    ("timeline.add_audio", "+ Audio", "+ Audio"),
    (
        "timeline.wrong_track",
        "Ce média ne va pas sur cette piste (un son va sur une piste audio, une image sur une piste vidéo, pas de piste verrouillée).",
        "This media does not fit this track (sound goes on an audio track, pictures on a video track, never on a locked track).",
    ),
    ("timeline.fit", "Ajuster", "Fit"),
    ("timeline.fit_hint", "Toute la séquence dans la largeur", "Whole sequence in view"),
    ("timeline.zoom_in", "Zoomer (Ctrl+molette)", "Zoom in (Ctrl+wheel)"),
    ("timeline.zoom_out", "Dézoomer (Ctrl+molette)", "Zoom out (Ctrl+wheel)"),
    ("timeline.transition", "Transition", "Transition"),
    ("clip.start", "Début", "Start"),
    ("clip.duration", "Durée", "Duration"),
    ("clip.source_in", "Entrée dans la source", "Source in"),
    ("clip.speed", "Vitesse", "Speed"),
    ("clip.effects", "Effets :", "Effects:"),
    ("clip.linked", "Lié à un autre clip (image et son)", "Linked to another clip (picture and sound)"),
    ("clip.linked_badge", "lié", "linked"),
    ("gen.solid", "Couleur unie", "Solid color"),
    ("gen.text", "Texte", "Text"),
    ("gen.adjustment", "Calque d'effets", "Adjustment layer"),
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
