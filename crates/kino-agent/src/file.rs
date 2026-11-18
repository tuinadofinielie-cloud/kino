//! Le mode autonome : un projet dans un fichier, enregistré après chaque
//! modification (l'agent travaille seul, sans application ouverte).

use crate::{skills, Backend};
use kino_core::{Command, Editor, History, Id, Project};
use kino_render::{EffectRegistry, Gpu};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct FileBackend {
    editor: Editor,
    /// Le projet courant, partagé sans copie entre deux modifications.
    project: Arc<Project>,
    path: PathBuf,
    skills: Vec<skills::Dir>,
    effects: Arc<EffectRegistry>,
    problems: Vec<String>,
}

/// La carte du processus, ouverte au premier rendu seulement (la plupart des
/// sessions n'en ont pas besoin), puis partagée : deux cartes WARP qui rendent
/// en même temps dans un processus le font parfois planter.
fn shared_gpu() -> Result<Arc<Gpu>, String> {
    static GPU: std::sync::Mutex<Option<Arc<Gpu>>> = std::sync::Mutex::new(None);
    let mut gpu = GPU.lock().unwrap_or_else(|e| e.into_inner());
    if gpu.is_none() {
        *gpu = Some(Arc::new(Gpu::new().map_err(|e| e.to_string())?));
    }
    Ok(Arc::clone(gpu.as_ref().expect("ouverte juste avant")))
}

impl FileBackend {
    /// Ouvre `path` (un projet neuf, nommé d'après le fichier, s'il n'existe pas
    /// encore). Les skills viennent de `skills` (voir [`skills::dirs`]), les
    /// effets des dossiers `effect_dirs` en plus des intégrés.
    pub fn open(path: &Path, skills: Vec<skills::Dir>, effect_dirs: &[&Path]) -> Result<FileBackend, String> {
        let editor = if path.exists() {
            Editor::load(path).map_err(|e| format!("impossible d'ouvrir {} : {e}", path.display()))?
        } else {
            let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("projet");
            Editor::new(Project::new(name))
        };
        let (effects, problems) = EffectRegistry::load(effect_dirs);
        Ok(FileBackend {
            project: Arc::new(editor.project().clone()),
            editor,
            path: path.to_path_buf(),
            skills,
            effects: Arc::new(effects),
            problems,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn changed(&mut self) -> Result<(), String> {
        self.project = Arc::new(self.editor.project().clone());
        self.editor.save(&self.path).map_err(|e| format!("modification faite mais sauvegarde impossible : {e}"))
    }
}

impl Backend for FileBackend {
    fn project(&self) -> Arc<Project> {
        Arc::clone(&self.project)
    }

    fn apply(&mut self, commands: Vec<Command>, author: &str) -> Result<Vec<Id>, String> {
        let created = self.editor.apply_batch_as(&commands, author).map_err(|e| e.to_string())?;
        self.changed()?;
        Ok(created)
    }

    fn undo(&mut self) -> Result<(), String> {
        if !self.editor.undo() {
            return Err("rien à annuler".into());
        }
        self.changed()
    }

    fn redo(&mut self) -> Result<(), String> {
        if !self.editor.redo() {
            return Err("rien à rétablir".into());
        }
        self.changed()
    }

    fn can_undo(&self) -> bool {
        self.editor.can_undo()
    }

    fn can_redo(&self) -> bool {
        self.editor.can_redo()
    }

    fn history(&self) -> History {
        self.editor.history()
    }

    fn effects(&self) -> (Arc<EffectRegistry>, Vec<String>) {
        (Arc::clone(&self.effects), self.problems.clone())
    }

    fn skill_dirs(&self) -> Vec<skills::Dir> {
        self.skills.clone()
    }

    fn gpu(&mut self) -> Result<Arc<Gpu>, String> {
        shared_gpu()
    }

    fn describe(&self) -> String {
        format!(
            "Mode autonome : le projet est le fichier {}, enregistré après chaque modification.",
            self.path.display()
        )
    }
}
