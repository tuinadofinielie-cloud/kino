use crate::command::{Command, EditError};
use crate::model::{Id, Project};
use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};

/// L'auteur des gestes faits à la main dans l'application (les agents ont leur nom).
pub const USER: &str = "user";

/// Une étape de l'historique : qui l'a faite, et avec quelles commandes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// [`USER`] pour l'utilisateur, sinon le nom de l'agent (« claude-code »…).
    pub author: String,
    /// Le nom de chaque commande du lot, dans l'ordre (`add_clip`, `move_clip`…).
    pub commands: Vec<&'static str>,
}

impl Step {
    /// « add_clip ×3, move_clip » : les commandes du lot, les répétitions regroupées.
    pub fn summary(&self) -> String {
        let mut parts: Vec<(&str, usize)> = Vec::new();
        for name in &self.commands {
            match parts.last_mut() {
                Some((last, n)) if last == name => *n += 1,
                _ => parts.push((name, 1)),
            }
        }
        let parts: Vec<String> =
            parts.into_iter().map(|(name, n)| if n > 1 { format!("{name} ×{n}") } else { name.to_owned() }).collect();
        parts.join(", ")
    }
}

/// L'historique tel qu'on l'affiche : les étapes faites (la plus ancienne
/// d'abord), puis celles annulées qu'on peut rétablir (la prochaine d'abord).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    pub done: Vec<Step>,
    pub undone: Vec<Step>,
}

/// La seule porte d'entrée pour modifier un projet.
///
/// Chaque commande est appliquée sur une copie : si elle échoue, le projet
/// reste intact ; si elle réussit, l'ancien état part dans la pile d'undo,
/// avec l'étape qui l'a fait quitter (auteur, commandes).
pub struct Editor {
    project: Project,
    /// Le plus ancien devant ; au plus `UNDO_LIMIT` états. Chaque état est
    /// celui d'avant son étape.
    undo: VecDeque<(Project, Step)>,
    /// Le prochain à rétablir à la fin. Chaque état est celui d'après son étape.
    redo: Vec<(Project, Step)>,
}

/// Nombre d'étapes qu'on peut annuler. Chaque étape garde une copie entière
/// du projet (quelques centaines de Ko pour 500 clips) : sans plafond, un
/// agent qui enchaîne des milliers de commandes ferait grossir la mémoire
/// sans fin.
pub const UNDO_LIMIT: usize = 200;

impl Editor {
    pub fn new(project: Project) -> Editor {
        Editor { project, undo: VecDeque::new(), redo: Vec::new() }
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn apply(&mut self, cmd: Command) -> Result<Vec<Id>, EditError> {
        self.apply_batch(std::slice::from_ref(&cmd))
    }

    /// Applique plusieurs commandes comme une seule étape : tout ou rien,
    /// et un seul undo pour l'ensemble. L'auteur est l'utilisateur.
    pub fn apply_batch(&mut self, cmds: &[Command]) -> Result<Vec<Id>, EditError> {
        self.apply_batch_as(cmds, USER)
    }

    /// Comme [`Editor::apply_batch`], au nom de `author` (le nom d'un agent).
    pub fn apply_batch_as(&mut self, cmds: &[Command], author: &str) -> Result<Vec<Id>, EditError> {
        let mut next = self.project.clone();
        let mut created = Vec::new();
        for (i, cmd) in cmds.iter().enumerate() {
            match next.apply(cmd) {
                Ok(ids) => created.extend(ids),
                Err(e) if cmds.len() > 1 => return Err(EditError(format!("commande n°{} : {e}", i + 1))),
                Err(e) => return Err(e),
            }
        }
        let step = Step { author: author.to_owned(), commands: cmds.iter().map(Command::name).collect() };
        let prev = std::mem::replace(&mut self.project, next);
        self.push_undo(prev, step);
        self.redo.clear();
        Ok(created)
    }

    fn push_undo(&mut self, state: Project, step: Step) {
        if self.undo.len() == UNDO_LIMIT {
            self.undo.pop_front();
        }
        self.undo.push_back((state, step));
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        match self.undo.pop_back() {
            Some((prev, step)) => {
                self.redo.push((std::mem::replace(&mut self.project, prev), step));
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        match self.redo.pop() {
            Some((next, step)) => {
                let prev = std::mem::replace(&mut self.project, next);
                self.push_undo(prev, step);
                true
            }
            None => false,
        }
    }

    pub fn history(&self) -> History {
        History {
            done: self.undo.iter().map(|(_, step)| step.clone()).collect(),
            undone: self.redo.iter().rev().map(|(_, step)| step.clone()).collect(),
        }
    }

    /// Annule ou rétablit jusqu'à ce que `done` étapes soient faites (un clic
    /// dans l'historique). Faux si `done` est hors de l'historique.
    pub fn go_to(&mut self, done: usize) -> bool {
        // Au plafond, rétablir fait tomber l'étape la plus ancienne : on ne
        // peut pas dépasser `UNDO_LIMIT` étapes faites.
        if done > (self.undo.len() + self.redo.len()).min(UNDO_LIMIT) {
            return false;
        }
        while self.undo.len() > done && self.undo() {}
        while self.undo.len() < done && self.redo() {}
        true
    }

    /// Les médias rangés sous le dossier du projet y sont écrits en chemin
    /// relatif (avec des `/`) : on peut déplacer le dossier entier, ou
    /// l'ouvrir sur une autre machine. Les autres restent absolus.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let dir = project_dir(path)?;
        let mut project = self.project.clone();
        for media in &mut project.media {
            media.path = relative_to(&dir, &media.path);
        }
        let json = project.to_json();
        // Écriture dans un fichier temporaire puis renommage : pas de projet
        // corrompu si le programme est coupé au milieu.
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)
    }

    pub fn load(path: &Path) -> io::Result<Editor> {
        let json = std::fs::read_to_string(path)?;
        let mut project = Project::from_json(&json).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        // En mémoire, tous les chemins sont absolus : le décodage et le rendu
        // n'ont pas à savoir où est le projet.
        let dir = project_dir(path)?;
        for media in &mut project.media {
            let relative = Path::new(&media.path);
            if relative.is_relative() {
                let mut full = dir.clone();
                full.extend(relative.components());
                media.path = full.to_string_lossy().into_owned();
            }
        }
        Ok(Editor::new(project))
    }
}

/// Dossier absolu du fichier de projet.
fn project_dir(path: &Path) -> io::Result<PathBuf> {
    Ok(std::path::absolute(path)?.parent().map(Path::to_path_buf).unwrap_or_default())
}

/// `path` relatif à `dir` s'il est dedans, sinon absolu. Un chemin relatif
/// en mémoire désigne un fichier du dossier courant.
fn relative_to(dir: &Path, path: &str) -> String {
    let Ok(full) = std::path::absolute(path) else { return path.to_string() };
    match full.strip_prefix(dir) {
        Ok(rel) => rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"),
        Err(_) => full.to_string_lossy().into_owned(),
    }
}
