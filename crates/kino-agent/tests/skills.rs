//! Les skills : deux dossiers (projet, puis global), le projet gagne à nom
//! égal, noms simples seulement, création depuis le modèle sans rien écraser,
//! et ce que voient les agents par `list_skills` et `read_skill`.

use kino_agent::skills::{self, Dir, Origin};
use kino_agent::{FileBackend, Server};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-skills").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, name: &str, text: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join(name), text).unwrap();
}

/// Un projet dans `films/`, des skills globaux dans `global/`.
fn two_folders(name: &str) -> (PathBuf, Vec<Dir>) {
    let root = dir(name);
    let project = root.join("films").join("vacances.kino");
    let local = root.join("films").join("skills");
    let global = root.join("global");
    write(&local, "interview.md", "\n# Interview\n\nPlans longs.");
    write(&local, "commun.md", "# Commun (projet)\n");
    write(&global, "commun.md", "# Commun (global)\n");
    write(&global, "vlog.md", "Vlog rapide\nCoupes franches.");
    write(&global, "notes.txt", "pas un skill");
    write(&global, "mauvais nom.md", "# espace dans le nom : ignoré");
    let dirs = skills::dirs(Some(&project), Some(&global));
    (project, dirs)
}

#[test]
fn the_project_folder_comes_first_and_needs_a_saved_project() {
    let project = Path::new("C:/films/vacances.kino");
    let global = Path::new("C:/global");
    let dirs = skills::dirs(Some(project), Some(global));
    assert_eq!(
        dirs,
        vec![
            Dir { path: PathBuf::from("C:/films/skills"), origin: Origin::Project },
            Dir { path: PathBuf::from("C:/global"), origin: Origin::Global },
        ]
    );
    // Projet jamais enregistré : le global seul.
    assert_eq!(skills::dirs(None, Some(global)).len(), 1);
    // Fichier sans dossier : celui de travail.
    assert_eq!(skills::project_dir(Path::new("projet.kino")), Some(PathBuf::from("./skills")));
}

#[test]
fn the_project_wins_over_the_global_folder() {
    let (_, dirs) = two_folders("priorite");
    let list = skills::list(&dirs);
    let names: Vec<&str> = list.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["commun", "interview", "vlog"]);
    let commun = &list[0];
    assert_eq!((commun.summary.as_str(), commun.origin, commun.shadows), ("Commun (projet)", Origin::Project, true));
    assert_eq!((list[1].summary.as_str(), list[1].shadows), ("Interview", false));
    assert_eq!((list[2].summary.as_str(), list[2].origin), ("Vlog rapide", Origin::Global));

    assert_eq!(skills::read(&dirs, "commun").unwrap(), "# Commun (projet)\n");
    assert_eq!(skills::read(&dirs, "vlog").unwrap(), "Vlog rapide\nCoupes franches.");
}

#[test]
fn names_never_leave_the_folders() {
    let (_, dirs) = two_folders("noms");
    for bad in ["", "../secret", "..\\secret", "a/b", "C:", "mauvais nom", "x.md"] {
        assert_eq!(skills::read(&dirs, bad).unwrap_err(), "nom de skill invalide", "{bad:?}");
        assert!(!skills::valid_name(bad), "{bad:?}");
    }
    assert!(skills::valid_name("montage_rapide-2"));
    assert!(skills::valid_name("été"));
    assert!(!skills::valid_name(&"a".repeat(65)));
    assert!(skills::read(&dirs, "absent").unwrap_err().contains("introuvable"));
}

#[test]
fn a_new_skill_starts_from_the_template_and_never_overwrites() {
    let root = dir("creation");
    let folder = root.join("pas-encore-la");
    let path = skills::create(&folder, "clip-musical").unwrap();
    assert_eq!(path, folder.join("clip-musical.md"));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("# clip-musical\n"), "{text}");
    assert!(text.contains("## Règles"));

    std::fs::write(&path, "mon texte").unwrap();
    assert!(skills::create(&folder, "clip-musical").unwrap_err().contains("existe déjà"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "mon texte");
    assert!(skills::create(&folder, "../dehors").unwrap_err().contains("invalide"));
    assert!(!root.join("dehors.md").exists());
}

#[test]
fn agents_see_both_folders_with_their_origin() {
    let (project, dirs) = two_folders("agents");
    let mut server = Server::new(FileBackend::open(&project, dirs, &[]).unwrap());
    let mut call = |name: &str, args: Value| -> Value {
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                              "params": { "name": name, "arguments": args } });
        let response = server.handle(&request).unwrap();
        let text = response["result"]["content"][0]["text"].as_str().unwrap().to_owned();
        serde_json::from_str(&text).unwrap_or(Value::String(text))
    };
    assert_eq!(
        call("list_skills", json!({}))["skills"],
        json!([
            { "name": "commun", "summary": "Commun (projet)", "origin": "project" },
            { "name": "interview", "summary": "Interview", "origin": "project" },
            { "name": "vlog", "summary": "Vlog rapide", "origin": "global" },
        ])
    );
    assert_eq!(call("read_skill", json!({ "name": "vlog" }))["content"], "Vlog rapide\nCoupes franches.");
}
