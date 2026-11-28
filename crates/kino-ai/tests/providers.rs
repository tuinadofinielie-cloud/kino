//! Fournisseurs, réglages et clés (étape 7.1).

use kino_ai::fake::Fake;
use kino_ai::{find_program, Ai, AiConfig, Capability, CommandSpec, HttpProvider, MemoryStore, SecretStore};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("kino-ai-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn http(name: &str, caps: &[&str]) -> HttpProvider {
    HttpProvider {
        name: name.into(),
        label: None,
        capabilities: caps.iter().map(|c| c.to_string()).collect(),
        url: "https://api.example.com/v1/images".into(),
        key_header: Some("Authorization".into()),
        key_prefix: "Bearer".into(),
        extra: BTreeMap::new(),
    }
}

#[test]
fn rien_de_configure_explique_quoi_faire() {
    let ai = Ai::default();
    let err = ai.pick(Capability::Transcribe).err().expect("pas de whisper-cli ici");
    assert!(err.contains("Transcription"), "{err}");
    assert!(err.contains("whisper"), "{err}");
    let err = ai.pick(Capability::GenerateImage).err().unwrap();
    assert!(err.contains("aucun fournisseur configuré"), "{err}");
    let state = ai.describe();
    let caps = state["capabilities"].as_array().unwrap();
    assert_eq!(caps.len(), Capability::ALL.len());
    assert!(caps.iter().all(|c| c["ready"] == false && c["explanation"].is_string()));
}

#[test]
fn le_faux_est_choisi_et_le_choix_des_reglages_compte() {
    let ai = Ai::default()
        .with_provider(Arc::new(Fake::missing("absent", &[Capability::Transcribe], "pas installé")))
        .with_provider(Arc::new(Fake::ready("faux", &[Capability::Transcribe, Capability::Segment])));
    assert_eq!(ai.pick(Capability::Transcribe).unwrap().name(), "faux");
    assert_eq!(ai.pick(Capability::Segment).unwrap().name(), "faux");

    let mut config = AiConfig::default();
    config.choice.insert("transcribe".into(), "absent".into());
    let mut chosen = ai.clone();
    chosen.set_config(config);
    let err = chosen.pick(Capability::Transcribe).err().unwrap();
    assert!(err.starts_with("Transcription : ") && err.contains("absent") && err.contains("pas installé"), "{err}");
    assert!(chosen.why_not(Capability::Transcribe).unwrap().starts_with("le fournisseur choisi"));
    assert_eq!(chosen.why_not(Capability::Segment), None);

    let mut config = AiConfig::default();
    config.choice.insert("segment".into(), "inconnu".into());
    chosen.set_config(config);
    assert!(chosen.pick(Capability::Segment).err().unwrap().contains("n'existe pas"));
}

#[test]
fn une_api_sans_cle_est_grisee_puis_prete_avec_sa_cle() {
    let mut config = AiConfig::default();
    config.http.push(http("images", &["generate_image"]));
    let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
    let ai = Ai::new(config, secrets.clone());
    let err = ai.pick(Capability::GenerateImage).err().unwrap();
    assert!(err.contains("pas de clé"), "{err}");
    assert!(!ai.has_key("images"));

    ai.set_key("images", "sk-tres-secret").unwrap();
    assert!(ai.has_key("images"));
    assert_eq!(ai.pick(Capability::GenerateImage).unwrap().name(), "images");
    // La clé n'apparaît jamais dans ce que voient l'interface et les agents.
    assert!(!ai.describe().to_string().contains("sk-tres-secret"));

    ai.remove_key("images").unwrap();
    assert!(ai.pick(Capability::GenerateImage).is_err());
    ai.remove_key("images").unwrap();
}

#[test]
fn une_api_mal_decrite_dit_pourquoi() {
    let mut config = AiConfig::default();
    let mut bad = http("x", &["generate_hologramme"]);
    bad.key_header = None;
    config.http.push(bad);
    let mut no_scheme = http("y", &["generate_voice"]);
    no_scheme.key_header = None;
    no_scheme.url = "api.example.com".into();
    config.http.push(no_scheme);
    let ai = Ai::new(config, Arc::new(MemoryStore::default()));
    let state = ai.describe().to_string();
    assert!(state.contains("fonction inconnue : generate_hologramme"), "{state}");
    assert!(ai.pick(Capability::GenerateVoice).err().unwrap().contains("invalide"));
}

#[test]
fn les_reglages_ne_contiennent_jamais_de_cle() {
    let d = dir("cles");
    let path = d.join("ai.json");
    let mut config = AiConfig::default();
    config.http.push(http("images", &["generate_image"]));
    config.whisper.language = Some("fr".into());
    let ai = Ai::new(config.clone(), Arc::new(MemoryStore::default()));
    ai.set_key("images", "sk-tres-secret").unwrap();
    ai.config().save(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("sk-tres-secret"), "{text}");

    let (back, problems) = AiConfig::load(&path);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(back, config);
}

#[test]
fn une_cle_ecrite_a_la_main_est_signalee_ignoree_et_retiree() {
    let d = dir("main");
    let path = d.join("ai.json");
    let text = r#"{
        "http": [{ "name": "images", "capabilities": ["generate_image"], "url": "https://a.example/v1",
                   "api_key": "sk-ecrite-a-la-main" }],
        "token": "autre-secret",
        "plus_tard": 3
    }"#;
    std::fs::write(&path, text).unwrap();
    let (config, problems) = AiConfig::load(&path);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("http[0].api_key") && problems[0].contains("token"), "{}", problems[0]);
    assert_eq!(config.http.len(), 1);
    assert_eq!(config.other.get("plus_tard"), Some(&serde_json::json!(3)), "champ inconnu gardé");
    config.save(&path).unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(!saved.contains("sk-ecrite") && !saved.contains("autre-secret"), "{saved}");
    assert!(saved.contains("plus_tard"));
}

#[test]
fn des_reglages_illisibles_sont_gardes_a_cote() {
    let d = dir("illisible");
    let path = d.join("ai.json");
    std::fs::write(&path, "{ pas du json").unwrap();
    let (config, problems) = AiConfig::load(&path);
    assert_eq!(config, AiConfig::default());
    assert!(problems[0].contains("illisibles"), "{problems:?}");
    assert!(d.join("ai.json.illisible").is_file());
    let (config, problems) = AiConfig::load(&d.join("absent.json"));
    assert_eq!((config, problems.len()), (AiConfig::default(), 0));
}

#[test]
fn programmes_et_modeles_de_whisper() {
    let d = dir("whisper");
    let program = d.join(if cfg!(windows) { "whisper-cli.exe" } else { "whisper-cli" });
    std::fs::write(&program, "").unwrap();
    assert_eq!(find_program(&program).as_deref(), Some(program.as_path()));
    assert_eq!(find_program(&d.join("absent")), None);
    assert_eq!(find_program(Path::new("kino-programme-qui-n-existe-pas")), None);

    let mut config = AiConfig::default();
    config.whisper.program = Some(program.clone());
    let ai = Ai::new(config.clone(), Arc::new(MemoryStore::default()));
    assert!(ai.pick(Capability::Transcribe).err().unwrap().contains("aucun modèle"));
    config.whisper.model = Some(d.join("ggml-base.bin"));
    let ai = Ai::new(config.clone(), Arc::new(MemoryStore::default()));
    assert!(ai.pick(Capability::Transcribe).err().unwrap().contains("introuvable"));
    std::fs::write(d.join("ggml-base.bin"), "").unwrap();
    let ai = Ai::new(config, Arc::new(MemoryStore::default()));
    assert_eq!(ai.pick(Capability::Transcribe).unwrap().name(), "whisper-cli");
}

#[test]
fn programme_de_detourage() {
    let d = dir("detourage");
    let program = d.join("rembg");
    std::fs::write(&program, "").unwrap();
    let mut config = AiConfig {
        segmenter: Some(CommandSpec {
            program: program.clone(),
            args: vec!["{input}".into()],
            label: None,
            mask_from_alpha: false,
        }),
        ..AiConfig::default()
    };
    let ai = Ai::new(config.clone(), Arc::new(MemoryStore::default()));
    assert!(ai.pick(Capability::Segment).err().unwrap().contains("{output}"));
    config.segmenter = Some(CommandSpec {
        program,
        args: vec!["i".into(), "{input}".into(), "{output}".into()],
        label: None,
        mask_from_alpha: false,
    });
    let ai = Ai::new(config, Arc::new(MemoryStore::default()));
    let p = ai.pick(Capability::Segment).unwrap();
    assert_eq!((p.name(), p.label()), ("segmenter", "rembg (ligne de commande)"));
}

#[test]
fn noms_des_fonctions() {
    for c in Capability::ALL {
        assert_eq!(Capability::from_name(c.name()), Some(c));
        assert_eq!(serde_json::to_value(c).unwrap(), serde_json::json!(c.name()));
    }
}

#[test]
fn une_cle_cachee_dans_les_en_tetes_d_une_api_est_retiree() {
    let d = dir("en-tetes");
    let path = d.join("ai.json");
    let text = r#"{ "http": [{ "name": "voix", "capabilities": ["generate_voice"], "url": "https://a.example/v1",
        "headers": { "X-Api-Key": "cle-en-clair", "Authorization": "Bearer autre", "Accept": "audio/mpeg" } }] }"#;
    std::fs::write(&path, text).unwrap();
    let (config, problems) = AiConfig::load(&path);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("X-Api-Key") && problems[0].contains("Authorization"), "{}", problems[0]);
    config.save(&path).unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(!saved.contains("cle-en-clair") && !saved.contains("autre"), "{saved}");
    assert!(saved.contains("audio/mpeg"), "les autres en-têtes restent");
}
