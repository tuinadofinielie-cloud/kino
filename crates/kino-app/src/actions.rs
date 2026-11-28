//! Les actions de l'interface et leurs raccourcis clavier.
//!
//! Une action a un identifiant stable (celui du fichier de réglages), un nom
//! traduit (celui que cherche la palette de commandes) et des raccourcis par
//! défaut. Le clavier, les menus et la palette passent tous par `Action` : il
//! n'y a qu'une liste à tenir. Ce module ne dessine rien ; il se teste seul.

use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};
use std::collections::BTreeMap;

use crate::i18n::{self, Lang};

macro_rules! actions {
    ($($variant:ident = $id:literal, [$($key:literal),*], $global:literal;)*) => {
        /// Tout ce que l'interface sait faire au clavier ou par la palette.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Action { $($variant),* }

        impl Action {
            /// Dans l'ordre où la palette les montre sans recherche.
            pub const ALL: &'static [Action] = &[$(Action::$variant),*];

            /// L'identifiant écrit dans le fichier de réglages : ne change jamais.
            pub fn id(self) -> &'static str {
                match self { $(Action::$variant => $id),* }
            }

            /// Les raccourcis par défaut, au format du fichier de réglages.
            pub fn defaults(self) -> &'static [&'static str] {
                match self { $(Action::$variant => &[$($key),*]),* }
            }

            /// Vrai si le raccourci marche même quand un champ de texte a la
            /// main (sinon le champ garde ses touches : Suppr, Ctrl+A, Ctrl+Z…).
            pub fn global(self) -> bool {
                match self { $(Action::$variant => $global),* }
            }
        }
    };
}

actions! {
    Palette = "palette", ["Ctrl+K"], true;
    Shortcuts = "shortcuts", [], false;
    History = "history", ["Ctrl+H"], false;
    Curves = "curves", ["Ctrl+G"], false;
    Scopes = "scopes", ["Ctrl+Shift+G"], false;
    TrackPoint = "track_point", [], false;
    Transcript = "transcript", [], false;
    EffectsLibrary = "effects_library", [], false;
    Skills = "skills", [], false;
    Terminal = "terminal", ["Ctrl+T"], true;
    ConnectAgent = "connect_agent", [], false;
    Ai = "ai", [], false;
    New = "new", ["Ctrl+N"], false;
    NewPhoto = "new_photo", [], false;
    Open = "open", ["Ctrl+O"], false;
    Save = "save", ["Ctrl+S"], true;
    SaveAs = "save_as", ["Ctrl+Shift+S"], true;
    Quit = "quit", [], false;
    Undo = "undo", ["Ctrl+Z"], false;
    Redo = "redo", ["Ctrl+Shift+Z", "Ctrl+Y"], false;
    Import = "import", ["Ctrl+I"], false;
    ImportFolder = "import_folder", [], false;
    ImportSubtitles = "import_subtitles", [], false;
    Generate = "generate", [], false;
    ExportSubtitles = "export_subtitles", [], false;
    Export = "export", ["Ctrl+M"], true;
    Split = "split", ["Ctrl+B"], false;
    FreezeFrame = "freeze_frame", ["Shift+F"], false;
    Delete = "delete", ["Delete", "Backspace"], false;
    RippleDelete = "ripple_delete", ["Shift+Delete", "Shift+Backspace"], false;
    RemoveSilences = "remove_silences", [], false;
    SceneCuts = "scene_cuts", [], false;
    Reframe = "reframe", [], false;
    RemoveBackground = "remove_background", [], false;
    SelectAll = "select_all", ["Ctrl+A"], false;
    Deselect = "deselect", ["Escape"], false;
    ToggleMagnet = "magnet", ["S"], false;
    AddVideoTrack = "add_video_track", [], false;
    AddAudioTrack = "add_audio_track", [], false;
    ZoomIn = "zoom_in", ["Ctrl+Plus", "Ctrl+Equals"], false;
    ZoomOut = "zoom_out", ["Ctrl+Minus"], false;
    ZoomFit = "zoom_fit", ["Shift+Z"], false;
    PlayPause = "play_pause", ["Space"], false;
    PlayReverse = "play_reverse", ["J"], false;
    Pause = "pause", ["K"], false;
    PlayForward = "play_forward", ["L"], false;
    PreviousFrame = "previous_frame", ["Left"], false;
    NextFrame = "next_frame", ["Right"], false;
    GoToStart = "go_to_start", ["Home"], false;
    GoToEnd = "go_to_end", ["End"], false;
    PreviewFull = "preview_full", [], false;
    PreviewHalf = "preview_half", [], false;
    PreviewQuarter = "preview_quarter", [], false;
    ToggleProxies = "proxies", [], false;
    ToggleLang = "language", [], false;
}

impl Action {
    pub fn from_id(id: &str) -> Option<Action> {
        Action::ALL.iter().copied().find(|a| a.id() == id)
    }

    /// Clé du nom affiché (voir `i18n`).
    pub fn label_key(self) -> &'static str {
        match self {
            Action::Palette => "action.palette",
            Action::Shortcuts => "action.shortcuts",
            Action::History => "action.history",
            Action::Curves => "action.curves",
            Action::ImportSubtitles => "action.import_subtitles",
            Action::Generate => "action.generate",
            Action::ExportSubtitles => "action.export_subtitles",
            Action::Scopes => "action.scopes",
            Action::TrackPoint => "action.track_point",
            Action::Transcript => "action.transcript",
            Action::EffectsLibrary => "action.effects_library",
            Action::Skills => "action.skills",
            Action::Terminal => "action.terminal",
            Action::ConnectAgent => "action.connect_agent",
            Action::Ai => "action.ai",
            Action::New => "action.new",
            Action::NewPhoto => "action.new_photo",
            Action::Open => "action.open",
            Action::Save => "action.save",
            Action::SaveAs => "action.save_as",
            Action::Quit => "action.quit",
            Action::Undo => "action.undo",
            Action::Redo => "action.redo",
            Action::Import => "action.import",
            Action::Export => "action.export",
            Action::ImportFolder => "action.import_folder",
            Action::Split => "action.split",
            Action::FreezeFrame => "action.freeze_frame",
            Action::Delete => "action.delete",
            Action::RippleDelete => "action.ripple_delete",
            Action::RemoveSilences => "action.remove_silences",
            Action::SceneCuts => "action.scene_cuts",
            Action::Reframe => "action.reframe",
            Action::RemoveBackground => "action.remove_background",
            Action::SelectAll => "action.select_all",
            Action::Deselect => "action.deselect",
            Action::ToggleMagnet => "action.magnet",
            Action::AddVideoTrack => "action.add_video_track",
            Action::AddAudioTrack => "action.add_audio_track",
            Action::ZoomIn => "action.zoom_in",
            Action::ZoomOut => "action.zoom_out",
            Action::ZoomFit => "action.zoom_fit",
            Action::PlayPause => "action.play_pause",
            Action::PlayReverse => "action.play_reverse",
            Action::Pause => "action.pause",
            Action::PlayForward => "action.play_forward",
            Action::PreviousFrame => "action.previous_frame",
            Action::NextFrame => "action.next_frame",
            Action::GoToStart => "action.go_to_start",
            Action::GoToEnd => "action.go_to_end",
            Action::PreviewFull => "action.preview_full",
            Action::PreviewHalf => "action.preview_half",
            Action::PreviewQuarter => "action.preview_quarter",
            Action::ToggleProxies => "action.proxies",
            Action::ToggleLang => "action.language",
        }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        i18n::text(lang, self.label_key())
    }
}

// --- Écriture des raccourcis -------------------------------------------------

/// Lit « Ctrl+Shift+Z » (format du fichier de réglages, en anglais). « Cmd »
/// vaut « Ctrl ». Les touches portent leur nom egui (« Left », « Delete »,
/// « Plus »…) ; une lettre seule suffit.
pub fn parse(text: &str) -> Result<KeyboardShortcut, String> {
    let parts: Vec<&str> = text.split('+').map(str::trim).collect();
    let (key, mods) = parts.split_last().ok_or_else(|| format!("raccourci vide : « {text} »"))?;
    let mut modifiers = Modifiers::NONE;
    for m in mods {
        match m.to_ascii_lowercase().as_str() {
            "ctrl" | "cmd" | "command" => modifiers |= Modifiers::COMMAND,
            "shift" => modifiers |= Modifiers::SHIFT,
            "alt" => modifiers |= Modifiers::ALT,
            _ => return Err(format!("modificateur inconnu « {m} » dans « {text} »")),
        }
    }
    let key = Key::from_name(key)
        .or_else(|| Key::from_name(&key.to_ascii_uppercase()))
        .ok_or_else(|| format!("touche inconnue « {key} » dans « {text} »"))?;
    Ok(KeyboardShortcut::new(modifiers, key))
}

/// L'inverse de [`parse`] : le texte du fichier de réglages.
pub fn write(shortcut: &KeyboardShortcut) -> String {
    let mut out = String::new();
    let m = shortcut.modifiers;
    if m.command || m.ctrl || m.mac_cmd {
        out.push_str("Ctrl+");
    }
    if m.shift {
        out.push_str("Shift+");
    }
    if m.alt {
        out.push_str("Alt+");
    }
    out.push_str(shortcut.logical_key.name());
    out
}

/// Le raccourci tel qu'on l'affiche : « Ctrl+Maj+Z », « Gauche », « Suppr ».
/// Pas de symbole de flèche : la police de l'interface n'en a pas.
pub fn display(shortcut: &KeyboardShortcut, lang: Lang) -> String {
    let mut out = String::new();
    let m = shortcut.modifiers;
    if m.command || m.ctrl || m.mac_cmd {
        out.push_str("Ctrl+");
    }
    if m.shift {
        out.push_str(if lang == Lang::Fr { "Maj+" } else { "Shift+" });
    }
    if m.alt {
        out.push_str("Alt+");
    }
    let key = shortcut.logical_key;
    let name = match (lang, key) {
        (_, Key::Minus) => "-",
        (Lang::Fr, Key::ArrowLeft) => "Gauche",
        (Lang::Fr, Key::ArrowRight) => "Droite",
        (Lang::Fr, Key::ArrowUp) => "Haut",
        (Lang::Fr, Key::ArrowDown) => "Bas",
        (Lang::Fr, Key::Delete) => "Suppr",
        (Lang::Fr, Key::Backspace) => "Retour arrière",
        (Lang::Fr, Key::Escape) => "Échap",
        (Lang::Fr, Key::Home) => "Origine",
        (Lang::Fr, Key::End) => "Fin",
        (Lang::Fr, Key::Enter) => "Entrée",
        (Lang::Fr, Key::Space) => "Espace",
        (Lang::Fr, Key::Insert) => "Inser",
        (Lang::Fr, Key::PageUp) => "Page préc.",
        (Lang::Fr, Key::PageDown) => "Page suiv.",
        (Lang::Fr, Key::Tab) => "Tab",
        (_, Key::Plus) => "+",
        (_, Key::Equals) => "=",
        _ => key.name(),
    };
    out.push_str(name);
    out
}

/// Nombre de modificateurs : les raccourcis les plus précis sont essayés
/// d'abord (egui accepte un Maj ou un Alt en trop).
fn specificity(shortcut: &KeyboardShortcut) -> usize {
    let m = shortcut.modifiers;
    usize::from(m.command || m.ctrl || m.mac_cmd) + usize::from(m.shift) + usize::from(m.alt)
}

// --- Table des raccourcis ----------------------------------------------------

/// Les raccourcis de chaque action : les valeurs par défaut, remplacées action
/// par action par celles du fichier de réglages.
#[derive(Clone, Debug, PartialEq)]
pub struct Keymap {
    keys: BTreeMap<Action, Vec<KeyboardShortcut>>,
}

impl Default for Keymap {
    fn default() -> Keymap {
        let keys = Action::ALL
            .iter()
            .map(|&a| (a, a.defaults().iter().map(|k| parse(k).expect("raccourci par défaut invalide")).collect()))
            .collect();
        Keymap { keys }
    }
}

impl Keymap {
    /// Les valeurs par défaut, puis les remplacements lus dans les réglages
    /// (identifiant d'action → liste de raccourcis, vide pour aucun). Un
    /// identifiant ou un raccourci illisible est écarté avec un message ; un
    /// raccourci déjà pris par une action précédente lui reste.
    pub fn with_overrides(overrides: &BTreeMap<String, Vec<String>>) -> (Keymap, Vec<String>) {
        let mut map = Keymap::default();
        let mut problems = Vec::new();
        for (id, texts) in overrides {
            let Some(action) = Action::from_id(id) else {
                problems.push(format!("action inconnue dans les raccourcis : « {id} »"));
                continue;
            };
            let mut keys = Vec::new();
            for text in texts {
                match parse(text) {
                    Ok(k) if !keys.contains(&k) => keys.push(k),
                    Ok(_) => {}
                    Err(e) => problems.push(e),
                }
            }
            map.keys.insert(action, keys);
        }
        // Un raccourci ne déclenche qu'une action : le second venu le perd.
        let mut seen: Vec<(KeyboardShortcut, Action)> = Vec::new();
        for (&action, keys) in map.keys.iter_mut() {
            keys.retain(|k| match seen.iter().find(|(s, _)| s == k) {
                Some((_, owner)) => {
                    problems.push(format!(
                        "« {} » est déjà pris par « {} » : retiré de « {} »",
                        write(k),
                        owner.id(),
                        action.id()
                    ));
                    false
                }
                None => {
                    seen.push((*k, action));
                    true
                }
            });
        }
        (map, problems)
    }

    /// Ce qui diffère des valeurs par défaut, pour le fichier de réglages.
    pub fn overrides(&self) -> BTreeMap<String, Vec<String>> {
        let defaults = Keymap::default();
        self.keys
            .iter()
            .filter(|(a, k)| defaults.keys.get(a) != Some(k))
            .map(|(a, k)| (a.id().to_owned(), k.iter().map(write).collect()))
            .collect()
    }

    pub fn shortcuts(&self, action: Action) -> &[KeyboardShortcut] {
        self.keys.get(&action).map_or(&[], Vec::as_slice)
    }

    /// L'action qui porte ce raccourci, s'il y en a une.
    pub fn owner(&self, shortcut: &KeyboardShortcut) -> Option<Action> {
        self.keys.iter().find(|(_, keys)| keys.contains(shortcut)).map(|(a, _)| *a)
    }

    /// Le premier raccourci de l'action, à afficher dans un menu ou une bulle.
    pub fn text(&self, action: Action, lang: Lang) -> Option<String> {
        self.shortcuts(action).first().map(|k| display(k, lang))
    }

    /// Le texte d'aide `key`, suivi du raccourci actuel de `action` s'il y en a un.
    pub fn hint(&self, lang: Lang, key: &str, action: Action) -> String {
        let text = i18n::text(lang, key);
        match self.text(action, lang) {
            Some(keys) => format!("{text} ({keys})"),
            None => text.to_owned(),
        }
    }

    /// Tous les raccourcis de l'action, séparés par des virgules.
    pub fn all_text(&self, action: Action, lang: Lang) -> String {
        self.shortcuts(action).iter().map(|k| display(k, lang)).collect::<Vec<_>>().join(", ")
    }

    /// Remplace les raccourcis de `action` par `shortcut` seul. Si une autre
    /// action le portait, elle le perd et elle est renvoyée.
    pub fn bind(&mut self, action: Action, shortcut: KeyboardShortcut) -> Option<Action> {
        let previous = self.owner(&shortcut).filter(|&a| a != action);
        if let Some(other) = previous {
            if let Some(keys) = self.keys.get_mut(&other) {
                keys.retain(|k| *k != shortcut);
            }
        }
        self.keys.insert(action, vec![shortcut]);
        previous
    }

    /// L'action n'a plus de raccourci.
    pub fn clear(&mut self, action: Action) {
        self.keys.insert(action, Vec::new());
    }

    /// Remet les raccourcis par défaut de `action`, sauf ceux qu'une autre
    /// action a pris entre-temps (renvoyées).
    pub fn reset(&mut self, action: Action) -> Vec<Action> {
        let defaults = Keymap::default().keys.remove(&action).unwrap_or_default();
        let mut keys = Vec::new();
        let mut taken = Vec::new();
        for k in defaults {
            match self.owner(&k).filter(|&a| a != action) {
                Some(other) => taken.push(other),
                None => keys.push(k),
            }
        }
        self.keys.insert(action, keys);
        taken
    }

    /// Les actions dont un raccourci vient d'être pressé, parmi celles que
    /// `listen` accepte (seules leurs touches sont consommées : les autres
    /// restent à qui les attend, Échap pour une fenêtre par exemple). Quand un
    /// champ de texte a la main, seules les actions globales répondent.
    pub fn pressed(&self, ctx: &egui::Context, listen: impl Fn(Action) -> bool) -> Vec<Action> {
        let typing = ctx.memory(|m| m.focused().is_some());
        let mut all: Vec<(Action, &KeyboardShortcut)> = self
            .keys
            .iter()
            .filter(|(a, _)| (!typing || a.global()) && listen(**a))
            .flat_map(|(a, keys)| keys.iter().map(move |k| (*a, k)))
            .collect();
        all.sort_by_key(|(_, k)| std::cmp::Reverse(specificity(k)));
        let mut fired = Vec::new();
        ctx.input_mut(|i| {
            for (action, shortcut) in all {
                while i.consume_shortcut(shortcut) {
                    fired.push(action);
                }
            }
        });
        fired
    }
}

// --- Recherche de la palette -------------------------------------------------

/// Minuscules sans accents : « Écran » et « ecran » se valent.
pub fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'œ' => 'o',
            '’' => '\'',
            c => c,
        })
        .collect()
}

/// Les actions dont le nom contient tous les mots de `query` (dans l'une ou
/// l'autre langue), les meilleures d'abord : nom qui commence par la
/// recherche, puis mots qui commencent par un mot cherché, puis le reste ;
/// à égalité, l'ordre de [`Action::ALL`].
pub fn search(query: &str, lang: Lang) -> Vec<Action> {
    let words: Vec<String> = fold(query).split_whitespace().map(str::to_owned).collect();
    let other = if lang == Lang::Fr { Lang::En } else { Lang::Fr };
    let mut found: Vec<(u8, usize, Action)> = Vec::new();
    for (order, &action) in Action::ALL.iter().enumerate() {
        let mine = fold(action.label(lang));
        let theirs = fold(action.label(other));
        let score = |name: &str| -> Option<u8> {
            if !words.iter().all(|w| name.contains(w.as_str())) {
                return None;
            }
            let joined = words.join(" ");
            if name.starts_with(&joined) {
                return Some(0);
            }
            let starts = name.split(|c: char| !c.is_alphanumeric()).collect::<Vec<_>>();
            if words.iter().all(|w| starts.iter().any(|s| s.starts_with(w.as_str()))) {
                Some(1)
            } else {
                Some(2)
            }
        };
        // Le nom dans l'autre langue compte, un peu moins.
        let best = match (score(&mine), score(&theirs)) {
            (Some(a), _) => Some(a),
            (None, Some(b)) => Some(b + 3),
            (None, None) => None,
        };
        if let Some(s) = best {
            found.push((s, order, action));
        }
    }
    found.sort();
    found.into_iter().map(|(_, _, a)| a).collect()
}
