//! Registre des effets et des transitions.
//!
//! Un effet est un dossier : `effect.json` (nom affiché, description,
//! paramètres typés) et `shader.wgsl` (un shader de calcul). Le nom de
//! l'effet est celui du dossier. Les effets intégrés sont embarqués à la
//! compilation depuis `crates/kino-render/effects/` ; d'autres dossiers
//! peuvent être chargés au lancement. Un effet invalide est signalé et
//! écarté, sans empêcher les autres de se charger.
//!
//! Le shader reçoit un préambule (voir [`PRELUDE`]) qui déclare les images,
//! la structure `params` tirée du manifeste et quelques fonctions utiles :
//! l'auteur n'écrit que `main`.

use crate::gpu::{view, Gpu, RenderError, Res};
use crate::image::Image;
use kino_core::{Param, Time, Value};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use wgpu::util::DeviceExt;

include!(concat!(env!("OUT_DIR"), "/builtin_effects.rs"));

/// Ce que tout shader d'effet reçoit avant son propre code. `{params}` est
/// remplacé par les champs tirés du manifeste.
pub const PRELUDE: &str = r#"// ---- Préambule de Kino ----
struct Info {
    // Taille de l'image traitée, en pixels.
    size: vec2<f32>,
    // Secondes depuis le début du clip (ou de la transition).
    time: f32,
    // Avancement d'une transition, de 0 à 1.
    progress: f32,
    // Pixels de l'image par pixel de la séquence (moins de 1 en aperçu réduit).
    scale: f32,
    // Rang du passage en cours (0, 1…) pour un effet en plusieurs passages.
    pass_index: u32,
}
struct Params {
{params}}
// Image d'entrée (pour une transition : le clip qui s'en va), lumière linéaire, alpha prémultiplié.
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var dst: texture_storage_2d<rgba16float, write>;
@group(0) @binding(2) var<uniform> params: Params;
// Lecture filtrée (bilinéaire), bords prolongés.
@group(0) @binding(3) var smp: sampler;
@group(0) @binding(4) var<uniform> info: Info;
// Transition : le clip qui arrive. Pour un effet : la même image que `src`.
@group(0) @binding(5) var next: texture_2d<f32>;
// Table de couleurs 3D du paramètre de type `lut` (x = rouge, y = vert, z = bleu ;
// valeurs encodées en sRGB) ; un seul texel noir quand aucun fichier n'est choisi.
@group(0) @binding(6) var lut: texture_3d<f32>;
fn inside(id: vec3<u32>) -> bool {
    return f32(id.x) < info.size.x && f32(id.y) < info.size.y;
}
// Centre du pixel en coordonnées 0..1, pour `textureSampleLevel`.
fn uv_of(id: vec3<u32>) -> vec2<f32> {
    return (vec2<f32>(id.xy) + 0.5) / info.size;
}
fn unpremultiply(c: vec4<f32>) -> vec4<f32> {
    if (c.a <= 0.0) { return vec4<f32>(0.0); }
    return vec4<f32>(c.rgb / c.a, c.a);
}
fn premultiply(c: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(c.rgb * c.a, c.a);
}
// Luminance relative (BT.709), en lumière linéaire.
fn luma(rgb: vec3<f32>) -> f32 {
    return dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
}
// sRGB (courbe de la norme) <-> lumière linéaire, pour les réglages qui se
// font « à l'œil » ; les valeurs négatives sont ramenées à 0.
fn to_srgb(rgb: vec3<f32>) -> vec3<f32> {
    let c = max(rgb, vec3<f32>(0.0));
    return select(1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3<f32>(0.0031308));
}
fn to_linear(rgb: vec3<f32>) -> vec3<f32> {
    let c = max(rgb, vec3<f32>(0.0));
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}
// La couleur `rgb` (encodée en sRGB, de 0 à 1) cherchée dans la table `lut`,
// interpolée entre ses huit voisins (plus précis que le filtrage de la carte).
fn lut_lookup(rgb: vec3<f32>) -> vec3<f32> {
    let n = i32(textureDimensions(lut).x);
    let s = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * f32(n - 1);
    let i = min(vec3<i32>(floor(s)), vec3<i32>(max(n - 2, 0)));
    let f = s - vec3<f32>(i);
    let j = min(i + vec3<i32>(1), vec3<i32>(n - 1));
    let c000 = textureLoad(lut, vec3<i32>(i.x, i.y, i.z), 0).rgb;
    let c100 = textureLoad(lut, vec3<i32>(j.x, i.y, i.z), 0).rgb;
    let c010 = textureLoad(lut, vec3<i32>(i.x, j.y, i.z), 0).rgb;
    let c110 = textureLoad(lut, vec3<i32>(j.x, j.y, i.z), 0).rgb;
    let c001 = textureLoad(lut, vec3<i32>(i.x, i.y, j.z), 0).rgb;
    let c101 = textureLoad(lut, vec3<i32>(j.x, i.y, j.z), 0).rgb;
    let c011 = textureLoad(lut, vec3<i32>(i.x, j.y, j.z), 0).rgb;
    let c111 = textureLoad(lut, vec3<i32>(j.x, j.y, j.z), 0).rgb;
    let y0 = mix(mix(c000, c100, f.x), mix(c010, c110, f.x), f.y);
    let y1 = mix(mix(c001, c101, f.x), mix(c011, c111, f.x), f.y);
    return mix(y0, y1, f.z);
}
// ---- Fin du préambule ----
"#;

/// Effet appliqué à un clip, ou transition entre deux clips.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectKind {
    #[default]
    Effect,
    Transition,
    /// Effet audio, intégré (voir `audio_fx`) : sur un clip d'une piste audio.
    Audio,
}

/// Type d'un paramètre. Dans le shader : `f32`, `vec2<f32>`, `vec4<f32>`
/// (couleur en lumière linéaire, prémultipliée), `u32` (1 ou 0), `u32`
/// (rang du choix dans `options`) et, pour une table de couleurs `.cube`,
/// `u32` (1 si un fichier est chargé dans la texture `lut`, sinon 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamKind {
    Number,
    Point,
    Color,
    Bool,
    Choice,
    /// Chemin d'un fichier `.cube` (texte ; vide = aucun) : au plus un par effet.
    Lut,
}

impl ParamKind {
    fn wgsl(self) -> (&'static str, u32, u32) {
        // (type, alignement, taille) selon les règles des tampons uniformes.
        match self {
            ParamKind::Number => ("f32", 4, 4),
            ParamKind::Point => ("vec2<f32>", 8, 8),
            ParamKind::Color => ("vec4<f32>", 16, 16),
            ParamKind::Bool | ParamKind::Choice | ParamKind::Lut => ("u32", 4, 4),
        }
    }

    /// Le type de `Value` attendu, par son nom (pour les messages).
    fn value_type(self) -> &'static str {
        match self {
            ParamKind::Number => "nombre",
            ParamKind::Point => "point",
            ParamKind::Color => "couleur",
            ParamKind::Bool => "booléen",
            ParamKind::Choice | ParamKind::Lut => "texte",
        }
    }
}

/// Un paramètre déclaré par le manifeste.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectParam {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: ParamKind,
    pub default: Value,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    /// Pour un choix : les valeurs permises.
    #[serde(default)]
    pub options: Vec<String>,
    /// Nombre ou point exprimé en pixels de la séquence : le rendu le met à
    /// l'échelle de l'image traitée (aperçu réduit).
    #[serde(default)]
    pub pixels: bool,
    #[serde(default)]
    pub description: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    #[serde(default)]
    kind: EffectKind,
    label: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    params: Vec<EffectParam>,
    /// Nombre de passages du shader (ex. un flou : horizontal puis vertical).
    #[serde(default = "one")]
    passes: u32,
}

fn one() -> u32 {
    1
}

/// Un effet chargé et vérifié.
#[derive(Clone, Debug)]
pub struct EffectSpec {
    pub name: String,
    pub kind: EffectKind,
    pub label: String,
    pub description: String,
    pub params: Vec<EffectParam>,
    /// Passages du shader, chacun relisant le résultat du précédent.
    pub passes: u32,
    /// Dossier d'origine ; `None` pour un effet intégré.
    pub origin: Option<PathBuf>,
    /// Préambule + shader de l'auteur.
    source: String,
    /// Place de chaque paramètre dans le tampon, et taille du tampon.
    offsets: Vec<u32>,
    size: u32,
}

impl EffectSpec {
    /// Vérifie une valeur pour le paramètre `name`.
    pub fn check(&self, name: &str, value: &Value) -> Result<(), String> {
        let Some(p) = self.params.iter().find(|p| p.name == name) else {
            let names: Vec<_> = self.params.iter().map(|p| p.name.as_str()).collect();
            let known = if names.is_empty() { "aucun".to_string() } else { names.join(", ") };
            return Err(format!("l'effet « {} » n'a pas de paramètre `{name}` (paramètres : {known})", self.name));
        };
        p.check(value).map_err(|e| format!("« {} », `{name}` : {e}", self.name))
    }

    /// Les valeurs des paramètres, mises dans le tampon que lit le shader.
    /// `value` donne la valeur choisie d'un paramètre, s'il y en a une ; une
    /// valeur qui ne convient pas est remplacée par le défaut et signalée.
    pub(crate) fn pack(&self, value: impl Fn(&str) -> Option<Value>, scale: f64, warn: &mut Vec<String>) -> Vec<u8> {
        let mut bytes = vec![0u8; self.size as usize];
        for (p, &offset) in self.params.iter().zip(&self.offsets) {
            let v = match value(&p.name) {
                Some(v) => match p.check(&v) {
                    Ok(()) => v,
                    Err(e) => {
                        warn.push(format!("effet « {} », `{}` : {e} ; valeur par défaut utilisée", self.name, p.name));
                        p.default.clone()
                    }
                },
                None => p.default.clone(),
            };
            let k = if p.pixels { scale } else { 1.0 };
            let words: Vec<[u8; 4]> = match (&v, p.kind) {
                (Value::Number(n), _) => vec![((n * k) as f32).to_le_bytes()],
                (Value::Point(pt), _) => vec![((pt.x * k) as f32).to_le_bytes(), ((pt.y * k) as f32).to_le_bytes()],
                (Value::Color(c), _) => {
                    let a = c.a.clamp(0.0, 1.0);
                    let lin = |x: f64| ((crate::compose::srgb_to_linear(x) * a) as f32).to_le_bytes();
                    vec![lin(c.r), lin(c.g), lin(c.b), (a as f32).to_le_bytes()]
                }
                (Value::Bool(b), _) => vec![(*b as u32).to_le_bytes()],
                (Value::Text(t), ParamKind::Lut) => vec![(!t.is_empty() as u32).to_le_bytes()],
                (Value::Text(t), _) => {
                    vec![(p.options.iter().position(|o| o == t).unwrap_or(0) as u32).to_le_bytes()]
                }
                // Aucun paramètre d'effet n'est un tracé (refusé par `check` plus haut) : les zéros restent.
                (Value::Path(_), _) => Vec::new(),
            };
            for (i, w) in words.iter().enumerate() {
                let at = offset as usize + i * 4;
                bytes[at..at + 4].copy_from_slice(w);
            }
        }
        bytes
    }

    /// Le code complet donné à la carte (préambule compris).
    pub fn source(&self) -> &str {
        &self.source
    }
}

impl EffectParam {
    pub(crate) fn check(&self, value: &Value) -> Result<(), String> {
        if value.type_name() != self.kind.value_type() {
            return Err(format!("attend un {}, pas un {}", self.kind.value_type(), value.type_name()));
        }
        let finite = |parts: &[f64]| parts.iter().all(|p| p.is_finite());
        match value {
            Value::Number(n) => {
                if !n.is_finite() {
                    return Err("nombre infini ou indéfini".into());
                }
                if self.min.is_some_and(|m| *n < m) || self.max.is_some_and(|m| *n > m) {
                    let bound = |b: Option<f64>| b.map_or("…".to_string(), |b| b.to_string());
                    return Err(format!("doit être entre {} et {}", bound(self.min), bound(self.max)));
                }
            }
            Value::Point(p) if !finite(&[p.x, p.y]) => return Err("point infini ou indéfini".into()),
            Value::Color(c) => {
                if !finite(&[c.r, c.g, c.b, c.a]) || c.r < 0.0 || c.g < 0.0 || c.b < 0.0 || !(0.0..=1.0).contains(&c.a)
                {
                    return Err("couleur impossible (composantes positives, alpha de 0 à 1)".into());
                }
            }
            Value::Text(t) if self.kind == ParamKind::Lut => {
                if !t.is_empty() && !t.to_lowercase().ends_with(".cube") {
                    return Err(format!("« {t} » : un fichier `.cube` est attendu (ou rien)"));
                }
            }
            Value::Text(t) if !self.options.contains(t) => {
                return Err(format!("« {t} » inconnu, choisir parmi {}", self.options.join(", ")));
            }
            _ => {}
        }
        Ok(())
    }
}

/// Les effets et transitions disponibles, par nom.
#[derive(Clone, Debug)]
pub struct EffectRegistry {
    specs: BTreeMap<String, EffectSpec>,
}

impl EffectRegistry {
    /// Les effets intégrés seuls.
    pub fn builtin() -> (EffectRegistry, Vec<String>) {
        EffectRegistry::load(&[])
    }

    /// Les effets intégrés, puis ceux de chaque dossier de `dirs` (un
    /// sous-dossier par effet). Renvoie aussi les problèmes rencontrés : les
    /// effets en cause sont écartés, les autres restent utilisables.
    pub fn load(dirs: &[&Path]) -> (EffectRegistry, Vec<String>) {
        let mut registry = EffectRegistry { specs: BTreeMap::new() };
        let mut problems = Vec::new();
        for (name, manifest, shader) in BUILTIN {
            registry.add(name, manifest, shader, None, &mut problems);
        }
        for (name, label, description, params) in crate::audio_fx::specs() {
            let spec = EffectSpec {
                name: name.into(),
                kind: EffectKind::Audio,
                label: label.into(),
                description: description.into(),
                params,
                passes: 0,
                origin: None,
                source: String::new(),
                offsets: Vec::new(),
                size: 0,
            };
            registry.specs.insert(name.into(), spec);
        }
        for dir in dirs {
            let entries = match std::fs::read_dir(dir) {
                Ok(entries) => entries,
                Err(e) => {
                    problems.push(format!("dossier d'effets {} illisible : {e}", dir.display()));
                    continue;
                }
            };
            let mut folders: Vec<PathBuf> =
                entries.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
            folders.sort();
            for folder in folders {
                let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let read = |file: &str| {
                    std::fs::read_to_string(folder.join(file))
                        .map_err(|e| format!("effet « {name} » ({}) : {file} illisible : {e}", folder.display()))
                };
                match (read("effect.json"), read("shader.wgsl")) {
                    (Ok(manifest), Ok(shader)) => {
                        registry.add(&name, &manifest, &shader, Some(folder.clone()), &mut problems)
                    }
                    (Err(e), _) | (_, Err(e)) => problems.push(e),
                }
            }
        }
        (registry, problems)
    }

    fn add(&mut self, name: &str, manifest: &str, shader: &str, origin: Option<PathBuf>, problems: &mut Vec<String>) {
        let place = match &origin {
            Some(path) => path.display().to_string(),
            None => "intégré".into(),
        };
        if self.specs.contains_key(name) {
            problems.push(format!("effet « {name} » ({place}) : ce nom est déjà pris, effet ignoré"));
            return;
        }
        match build(name, manifest, shader, origin) {
            Ok(spec) => {
                self.specs.insert(name.to_string(), spec);
            }
            Err(e) => problems.push(format!("effet « {name} » ({place}) : {e}")),
        }
    }

    pub fn get(&self, name: &str) -> Option<&EffectSpec> {
        self.specs.get(name)
    }

    /// Tous les effets et transitions, par ordre alphabétique.
    pub fn iter(&self) -> impl Iterator<Item = &EffectSpec> {
        self.specs.values()
    }

    /// Vérifie un effet comme au chargement (nom, manifeste, shader compilé
    /// par naga), sans l'ajouter : l'erreur dit ce qu'il faut corriger.
    pub fn validate(name: &str, manifest: &str, shader: &str) -> Result<EffectSpec, String> {
        build(name, manifest, shader, None)
    }
}

/// Le registre en service, remplaçable sans redémarrer (un effet écrit par un
/// agent arrive ainsi dans l'application ouverte). Chacun prend le registre
/// courant au moment de s'en servir ; ce qu'il a déjà pris reste valable.
pub struct Effects {
    current: std::sync::RwLock<std::sync::Arc<EffectRegistry>>,
    generation: std::sync::atomic::AtomicU64,
}

impl Effects {
    pub fn new(registry: EffectRegistry) -> std::sync::Arc<Effects> {
        std::sync::Arc::new(Effects {
            current: std::sync::RwLock::new(std::sync::Arc::new(registry)),
            generation: Default::default(),
        })
    }

    /// Le registre en service maintenant.
    pub fn current(&self) -> std::sync::Arc<EffectRegistry> {
        std::sync::Arc::clone(&self.current.read().unwrap_or_else(|e| e.into_inner()))
    }

    /// Met `registry` en service.
    pub fn replace(&self, registry: EffectRegistry) {
        *self.current.write().unwrap_or_else(|e| e.into_inner()) = std::sync::Arc::new(registry);
        self.generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    /// Change à chaque remplacement : une image rendue avec un autre numéro est à refaire.
    pub fn generation(&self) -> u64 {
        self.generation.load(std::sync::atomic::Ordering::SeqCst)
    }
}

fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn build(name: &str, manifest: &str, shader: &str, origin: Option<PathBuf>) -> Result<EffectSpec, String> {
    if !is_identifier(name) {
        return Err("nom de dossier invalide : minuscules, chiffres et `_`, en commençant par une lettre".into());
    }
    let m: Manifest = serde_json::from_str(manifest).map_err(|e| format!("effect.json : {e}"))?;
    if m.label.trim().is_empty() {
        return Err("effect.json : `label` est vide".into());
    }
    if m.kind == EffectKind::Audio {
        return Err("effect.json : un effet audio ne s'écrit pas en WGSL (`kind` : effect ou transition)".into());
    }
    if !(1..=8).contains(&m.passes) {
        return Err("effect.json : `passes` doit être entre 1 et 8".into());
    }
    let mut fields = String::new();
    let (mut offsets, mut offset) = (Vec::new(), 0u32);
    for (i, p) in m.params.iter().enumerate() {
        let bad = |msg: String| Err(format!("effect.json, paramètre `{}` : {msg}", p.name));
        if !is_identifier(&p.name) {
            return bad("nom invalide : minuscules, chiffres et `_`, en commençant par une lettre".into());
        }
        if m.params[..i].iter().any(|q| q.name == p.name) {
            return bad("déclaré deux fois".into());
        }
        if p.kind == ParamKind::Choice && p.options.is_empty() {
            return bad("un choix demande une liste `options`".into());
        }
        if p.kind != ParamKind::Choice && !p.options.is_empty() {
            return bad("`options` ne sert qu'aux choix".into());
        }
        if (p.min.is_some() || p.max.is_some()) && p.kind != ParamKind::Number {
            return bad("`min` et `max` ne servent qu'aux nombres".into());
        }
        if p.min.zip(p.max).is_some_and(|(lo, hi)| lo > hi) {
            return bad("`min` dépasse `max`".into());
        }
        if p.kind == ParamKind::Lut && m.kind == EffectKind::Transition {
            return bad("une table de couleurs ne sert qu'aux effets, pas aux transitions".into());
        }
        if p.kind == ParamKind::Lut && m.params[..i].iter().any(|q| q.kind == ParamKind::Lut) {
            return bad("une seule table de couleurs par effet".into());
        }
        if p.pixels && !matches!(p.kind, ParamKind::Number | ParamKind::Point) {
            return bad("`pixels` ne sert qu'aux nombres et aux points".into());
        }
        if let Err(e) = p.check(&p.default) {
            return bad(format!("valeur par défaut : {e}"));
        }
        let (ty, align, size) = p.kind.wgsl();
        offset = offset.div_ceil(align) * align;
        offsets.push(offset);
        offset += size;
        fields.push_str(&format!("    {}: {ty},\n", p.name));
    }
    if m.params.is_empty() {
        fields.push_str("    _none: f32,\n");
        offset = 4;
    }
    let size = offset.div_ceil(16) * 16;
    let prelude = PRELUDE.replace("{params}", &fields);
    let source = format!("{prelude}{shader}");
    check_wgsl(&source, prelude.lines().count())?;
    Ok(EffectSpec {
        name: name.to_string(),
        kind: m.kind,
        label: m.label,
        description: m.description,
        params: m.params,
        passes: m.passes,
        origin,
        source,
        offsets,
        size,
    })
}

/// Le shader doit se compiler et avoir un point d'entrée de calcul `main`
/// en groupes de 8 × 8.
fn check_wgsl(source: &str, prelude_lines: usize) -> Result<(), String> {
    let hint = format!("(les numéros de ligne comptent les {prelude_lines} lignes du préambule de Kino)");
    let module = naga::front::wgsl::parse_str(source)
        .map_err(|e| format!("shader.wgsl ne se compile pas {hint} :\n{}", e.emit_to_string(source)))?;
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
        .validate(&module)
        .map_err(|e| format!("shader.wgsl invalide {hint} :\n{}", e.emit_to_string(source)))?;
    let main = module
        .entry_points
        .iter()
        .find(|e| e.name == "main" && e.stage == naga::ShaderStage::Compute)
        .ok_or("shader.wgsl : il faut une fonction `@compute @workgroup_size(8, 8) fn main(...)`")?;
    if main.workgroup_size != [8, 8, 1] {
        return Err(format!(
            "shader.wgsl : `main` doit travailler par groupes de 8 × 8, pas {:?}",
            main.workgroup_size
        ));
    }
    Ok(())
}

/// Les branchements communs à tous les effets (voir le préambule).
pub(crate) fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let texture = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let uniform = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("effets"),
        entries: &[
            texture(0),
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: crate::image::WORK_FORMAT,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            },
            uniform(2),
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            uniform(4),
            texture(5),
            wgpu::BindGroupLayoutEntry {
                binding: 6,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D3,
                    multisampled: false,
                },
                count: None,
            },
        ],
    })
}

/// Le pipeline d'un effet, compilé à la première demande puis gardé.
fn pipeline(gpu: &Gpu, spec: &EffectSpec) -> Res<wgpu::ComputePipeline> {
    let mut cache = gpu.effects.lock().map_err(|_| RenderError("cache des effets inutilisable".into()))?;
    if let Some(p) = cache.get(&spec.source) {
        return Ok(p.clone());
    }
    let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let module = gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(&spec.name),
        source: wgpu::ShaderSource::Wgsl(spec.source.as_str().into()),
    });
    let pipeline = gpu.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(&spec.name),
        layout: Some(&gpu.effect_pipeline_layout),
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    if let Some(e) = pollster::block_on(scope.pop()) {
        return Err(RenderError(format!("effet « {} » refusé par la carte : {e}", spec.name)));
    }
    cache.insert(spec.source.clone(), pipeline.clone());
    Ok(pipeline)
}

/// Lance un effet : `src` (et `next` pour une transition) → `dst`, de même
/// taille. S'il a plusieurs passages, chacun relit le résultat du précédent.
/// `lut` : la table de couleurs chargée pour son paramètre `lut`, s'il en a une.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run(
    gpu: &Gpu,
    spec: &EffectSpec,
    params: &[u8],
    src: &Image,
    next: Option<&Image>,
    lut: Option<&wgpu::TextureView>,
    dst: &Image,
    time: f64,
    progress: f64,
    scale: f64,
) -> Res<()> {
    let pipeline = pipeline(gpu, spec)?;
    let buffer = |contents: &[u8]| {
        gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents,
            usage: wgpu::BufferUsages::UNIFORM,
        })
    };
    let params = buffer(params);
    // Passages intermédiaires : deux images qui alternent ; le dernier écrit dans `dst`.
    let scratch = match spec.passes {
        1 => Vec::new(),
        2 => vec![Image::new(gpu, dst.width, dst.height)?],
        _ => vec![Image::new(gpu, dst.width, dst.height)?, Image::new(gpu, dst.width, dst.height)?],
    };
    let mut input = src;
    for pass in 0..spec.passes {
        let output = if pass + 1 == spec.passes { dst } else { &scratch[pass as usize % 2] };
        let words = [dst.width as f32, dst.height as f32, time as f32, progress as f32, scale as f32];
        let mut info: Vec<u8> = words.iter().flat_map(|v| v.to_le_bytes()).collect();
        info.extend(pass.to_le_bytes());
        info.resize(32, 0);
        let info = buffer(&info);
        let (src_view, next_view, dst_view) =
            (view(&input.texture), view(&next.unwrap_or(input).texture), view(&output.texture));
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &gpu.effect_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&src_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&dst_view) },
                wgpu::BindGroupEntry { binding: 2, resource: params.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&gpu.sampler) },
                wgpu::BindGroupEntry { binding: 4, resource: info.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&next_view) },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(lut.unwrap_or(&gpu.no_lut)),
                },
            ],
        });
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups(dst.width.div_ceil(8), dst.height.div_ceil(8), 1);
        }
        gpu.queue.submit([encoder.finish()]);
        input = output;
    }
    Ok(())
}

/// Valeur d'un paramètre animé d'un clip à l'instant `t` (relatif au clip).
pub(crate) fn sample(params: &BTreeMap<String, Param>, name: &str, t: Time) -> Option<Value> {
    params.get(name).map(|p| p.sample(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_layout_follows_wgsl_rules() {
        let manifest = r#"{"label": "x", "params": [
            {"name": "a", "type": "number", "default": 1},
            {"name": "b", "type": "color", "default": {"r": 1, "g": 1, "b": 1}},
            {"name": "c", "type": "point", "default": {"x": 0, "y": 0}},
            {"name": "d", "type": "bool", "default": true},
            {"name": "e", "type": "choice", "default": "z", "options": ["y", "z"]}
        ]}"#;
        let shader = "@compute @workgroup_size(8, 8)\nfn main() {}\n";
        let spec = build("x", manifest, shader, None).unwrap();
        // f32 à 0, vec4 aligné sur 16, vec2 à 32, u32 à 40 et 44 ; total arrondi à 48.
        assert_eq!(spec.offsets, vec![0, 16, 32, 40, 44]);
        assert_eq!(spec.size, 48);
        let bytes = spec.pack(|_| None, 1.0, &mut Vec::new());
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        assert_eq!((f32::from_bits(word(0)), word(40), word(44)), (1.0, 1, 1));
        assert_eq!(f32::from_bits(word(28)), 1.0);
    }
}
