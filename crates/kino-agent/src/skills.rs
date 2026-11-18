//! Les skills : des guides `.md` que les agents lisent avant de monter
//! (styles, recettes d'effets). Deux dossiers : `skills` à côté du projet, et
//! le dossier global `%APPDATA%\Kino\skills`. À nom égal, le projet gagne.
//! Le serveur MCP et le panneau Skills de l'application lisent les mêmes
//! fichiers par ce module.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Le modèle d'un nouveau skill.
pub const TEMPLATE: &str = "# {name}\n\
\n\
Une phrase : à quoi sert ce guide (la première ligne est le résumé que voient les agents).\n\
\n\
## Quand l'utiliser\n\
\n\
- Le type de projet ou de demande (vlog, interview, clip musical…).\n\
\n\
## Règles\n\
\n\
- Durée des plans, rythme des coupes.\n\
- Transitions et effets permis, et combien.\n\
- Son : niveaux, musique, silences.\n\
\n\
## À éviter\n\
\n\
- Ce qu'il ne faut jamais faire sur ce genre de montage.\n";

/// D'où vient un skill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Project,
    Global,
}

impl Origin {
    pub fn id(self) -> &'static str {
        match self {
            Origin::Project => "project",
            Origin::Global => "global",
        }
    }
}

/// Un dossier de skills et son origine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dir {
    pub path: PathBuf,
    pub origin: Origin,
}

/// Un skill trouvé : celui qui gagne à son nom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skill {
    pub name: String,
    /// Première ligne non vide, sans les `#`.
    pub summary: String,
    pub path: PathBuf,
    pub origin: Origin,
    /// Un skill du même nom existe aussi dans un dossier moins prioritaire.
    pub shadows: bool,
}

/// `%APPDATA%\Kino\skills` (le dossier temporaire sans `APPDATA`).
pub fn global_dir() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Kino").join("skills")
}

/// Le dossier `skills` à côté du fichier du projet.
pub fn project_dir(project_file: &Path) -> Option<PathBuf> {
    let parent = project_file.parent()?;
    let parent = if parent.as_os_str().is_empty() { Path::new(".") } else { parent };
    Some(parent.join("skills"))
}

/// Les dossiers, du plus prioritaire au moins prioritaire : celui du projet
/// (s'il est enregistré), puis le global (s'il y en a un).
pub fn dirs(project_file: Option<&Path>, global: Option<&Path>) -> Vec<Dir> {
    let mut dirs = Vec::new();
    if let Some(path) = project_file.and_then(project_dir) {
        dirs.push(Dir { path, origin: Origin::Project });
    }
    if let Some(path) = global {
        dirs.push(Dir { path: path.to_path_buf(), origin: Origin::Global });
    }
    dirs
}

/// Un nom simple : lettres, chiffres, `-` et `_`. Rien qui sorte du dossier.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= 64 && name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

fn summary(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    line.trim_start_matches('#').trim().to_owned()
}

/// Tous les skills, triés par nom ; à nom égal, le premier dossier gagne.
pub fn list(dirs: &[Dir]) -> Vec<Skill> {
    let mut found: BTreeMap<String, Skill> = BTreeMap::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir.path) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|s| s.to_str()).filter(|n| valid_name(n)) else { continue };
            let name = name.to_owned();
            if let Some(skill) = found.get_mut(&name) {
                skill.shadows = true;
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let skill = Skill { name: name.clone(), summary: summary(&text), path, origin: dir.origin, shadows: false };
            found.insert(name, skill);
        }
    }
    found.into_values().collect()
}

/// Le texte du skill `name`, pris dans le premier dossier qui l'a.
pub fn read(dirs: &[Dir], name: &str) -> Result<String, String> {
    if !valid_name(name) {
        return Err("nom de skill invalide".into());
    }
    dirs.iter()
        .find_map(|dir| std::fs::read_to_string(dir.path.join(format!("{name}.md"))).ok())
        .ok_or_else(|| format!("skill `{name}` introuvable"))
}

/// Crée `name.md` dans `dir` depuis le modèle ; refuse d'écraser un fichier.
pub fn create(dir: &Path, name: &str) -> Result<PathBuf, String> {
    if !valid_name(name) {
        return Err("nom de skill invalide : lettres, chiffres, - et _ seulement".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{} : {e}", dir.display()))?;
    let path = dir.join(format!("{name}.md"));
    let mut file =
        std::fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => format!("le skill `{name}` existe déjà ici"),
            _ => format!("{} : {e}", path.display()),
        })?;
    std::io::Write::write_all(&mut file, TEMPLATE.replace("{name}", name).as_bytes())
        .map_err(|e| format!("{} : {e}", path.display()))?;
    Ok(path)
}
