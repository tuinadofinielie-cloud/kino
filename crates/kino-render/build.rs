//! Embarque les effets intégrés : chaque dossier de `effects/` (avec son
//! `effect.json` et son `shader.wgsl`) devient une entrée de la liste.
//! Ajouter un effet = ajouter un dossier, sans toucher au code.

use std::fmt::Write;
use std::path::Path;

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("effects");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .expect("dossier effects/ illisible")
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let mut out = String::from("pub(crate) static BUILTIN: &[(&str, &str, &str)] = &[\n");
    for name in names {
        let folder = dir.join(&name);
        for file in ["effect.json", "shader.wgsl"] {
            println!("cargo:rerun-if-changed={}", folder.join(file).display());
        }
        let path = |file: &str| format!("{:?}", folder.join(file).display().to_string());
        writeln!(out, "    ({name:?}, include_str!({}), include_str!({})),", path("effect.json"), path("shader.wgsl"))
            .unwrap();
    }
    out.push_str("];\n");
    let dest = Path::new(&std::env::var("OUT_DIR").unwrap()).join("builtin_effects.rs");
    std::fs::write(dest, out).unwrap();
}
