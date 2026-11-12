use crate::command::{Command, EditError};
use crate::model::{Id, Project};
use std::io;
use std::path::Path;

/// La seule porte d'entrée pour modifier un projet.
///
/// Chaque commande est appliquée sur une copie : si elle échoue, le projet
/// reste intact ; si elle réussit, l'ancien état part dans la pile d'undo.
pub struct Editor {
    project: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
}

impl Editor {
    pub fn new(project: Project) -> Editor {
        Editor { project, undo: Vec::new(), redo: Vec::new() }
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn apply(&mut self, cmd: Command) -> Result<Vec<Id>, EditError> {
        self.apply_batch(std::slice::from_ref(&cmd))
    }

    /// Applique plusieurs commandes comme une seule étape : tout ou rien,
    /// et un seul undo pour l'ensemble.
    pub fn apply_batch(&mut self, cmds: &[Command]) -> Result<Vec<Id>, EditError> {
        let mut next = self.project.clone();
        let mut created = Vec::new();
        for (i, cmd) in cmds.iter().enumerate() {
            match next.apply(cmd) {
                Ok(ids) => created.extend(ids),
                Err(e) if cmds.len() > 1 => return Err(EditError(format!("commande n°{} : {e}", i + 1))),
                Err(e) => return Err(e),
            }
        }
        self.undo.push(std::mem::replace(&mut self.project, next));
        self.redo.clear();
        Ok(created)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(prev) => {
                self.redo.push(std::mem::replace(&mut self.project, prev));
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        match self.redo.pop() {
            Some(next) => {
                self.undo.push(std::mem::replace(&mut self.project, next));
                true
            }
            None => false,
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let json = self.project.to_json();
        // Écriture dans un fichier temporaire puis renommage : pas de projet
        // corrompu si le programme est coupé au milieu.
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)
    }

    pub fn load(path: &Path) -> io::Result<Editor> {
        let json = std::fs::read_to_string(path)?;
        let project = Project::from_json(&json).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(Editor::new(project))
    }
}
