//! Composition d'une séquence à un instant : les pistes vidéo de la première
//! (en bas) à la dernière (en haut), chaque clip transformé, rendu opaque ou
//! non, mélangé à ce qui est dessous ; les transitions sur les coupes ; les
//! séquences imbriquées rendues à leur tour.

use crate::effects::{self, EffectKind, EffectRegistry, ParamKind};
use crate::gpu::{view, Gpu, RenderError, Res};
use crate::image::Image;
use crate::lut;
use crate::masks;
use crate::text;
use kino_core::{
    Clip, Generator, Id, Media, MediaKind, Project, Sequence, Source, Time, TrackKind, Value, BLEND_MODES,
};
use kino_media::{Frame, FrameCache, MediaInfo};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use wgpu::util::DeviceExt;

/// Au plus, poses d'un calque pour son flou de mouvement.
const MAX_BLUR_POSES: usize = 32;

/// Au-delà, une séquence imbriquée n'est plus rendue (le cœur refuse déjà
/// les boucles ; c'est un garde-fou contre un fichier abîmé).
const MAX_DEPTH: usize = 16;

/// D'où viennent les images des médias. Le rendu ne lit pas les fichiers
/// lui-même : en usage normal c'est [`MediaFrames`], dans les tests des
/// images fabriquées.
pub trait FrameSource {
    /// L'image du média à l'instant `t` de sa source. `size` : taille
    /// suffisante pour le rendu demandé (aperçu réduit), indicative.
    fn frame(&mut self, media: &Media, t: Time, size: Option<(u32, u32)>) -> Result<Arc<Frame>, String>;
}

/// Les images lues dans les fichiers par ffmpeg, avec un cache.
pub struct MediaFrames {
    cache: FrameCache,
    infos: HashMap<String, MediaInfo>,
}

impl MediaFrames {
    /// `budget_bytes` : mémoire que le cache d'images peut occuper.
    pub fn new(budget_bytes: usize) -> MediaFrames {
        MediaFrames { cache: FrameCache::new(budget_bytes), infos: HashMap::new() }
    }
}

impl FrameSource for MediaFrames {
    fn frame(&mut self, media: &Media, t: Time, size: Option<(u32, u32)>) -> Result<Arc<Frame>, String> {
        let path = Path::new(&media.path);
        if !self.infos.contains_key(&media.path) {
            let info = kino_media::probe(path).map_err(|e| e.to_string())?;
            self.infos.insert(media.path.clone(), info);
        }
        let info = &self.infos[&media.path];
        self.cache.frame_at(path, info, t, size).map_err(|e| e.to_string())
    }
}

/// Une image composée, et ce qui n'a pas pu y figurer.
pub struct Rendered {
    pub image: Image,
    /// Clips sautés (fichier illisible…), transitions inconnues remplacées :
    /// le rendu continue, mais l'appelant doit pouvoir le dire.
    pub warnings: Vec<String>,
}

/// Compose la séquence `sequence_id` à l'instant `at`. `scale` réduit
/// l'image (aperçu) : 0,5 donne une image deux fois plus petite de côté,
/// avec la même mise en page. Les effets et transitions viennent de `effects`.
pub fn render_sequence(
    gpu: &Gpu,
    project: &Project,
    effects: &EffectRegistry,
    sequence_id: Id,
    at: Time,
    scale: f64,
    frames: &mut dyn FrameSource,
) -> Res<Rendered> {
    let seq =
        project.sequence(sequence_id).ok_or_else(|| RenderError(format!("séquence {sequence_id} introuvable")))?;
    if !(scale.is_finite() && scale > 0.0 && scale <= 4.0) {
        return Err(RenderError(format!("échelle de rendu {scale} impossible (de 0 à 4)")));
    }
    let size = scaled(seq.settings.width, seq.settings.height, scale);
    let mut ctx = Ctx { gpu, project, effects, frames, warnings: Vec::new(), depth: 0 };
    let image = ctx.sequence(seq, at, size)?;
    Ok(Rendered { image, warnings: ctx.warnings })
}

fn scaled(width: u32, height: u32, scale: f64) -> (u32, u32) {
    let side = |v: u32| ((v as f64 * scale).round() as u32).max(1);
    (side(width), side(height))
}

struct Ctx<'a> {
    gpu: &'a Gpu,
    project: &'a Project,
    effects: &'a EffectRegistry,
    frames: &'a mut dyn FrameSource,
    warnings: Vec<String>,
    depth: usize,
}

/// Ce qu'un clip apporte à l'image.
enum Content {
    /// Une image, et la taille qu'elle occupe en pixels de la séquence.
    Picture(Image, f64, f64),
    /// Une couleur unie (linéaire, prémultipliée) sur toute la séquence.
    Solid([f32; 4]),
    /// Image de la taille de la sortie, posée sans transformation (calque d'effets).
    Overlay(Image),
}

/// Réglages d'un passage de composition.
struct Layer {
    /// Pixel de sortie → coordonnées du calque (0..1), deux lignes d'une
    /// matrice 2×3.
    to_uv: [[f32; 3]; 2],
    opacity: f32,
    blend: u32,
}

impl Layer {
    /// Calque posé tel quel, de la taille de l'image.
    fn plain(size: (u32, u32)) -> Layer {
        let (w, h) = (size.0 as f32, size.1 as f32);
        Layer { to_uv: [[1.0 / w, 0.0, 0.0], [0.0, 1.0 / h, 0.0]], opacity: 1.0, blend: 0 }
    }
}

impl Ctx<'_> {
    fn sequence(&mut self, seq: &Sequence, t: Time, size: (u32, u32)) -> Res<Image> {
        let mut canvas = Image::new(self.gpu, size.0, size.1)?;
        let mut spare = Image::new(self.gpu, size.0, size.1)?;
        let tracks: Vec<_> = seq.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.muted).collect();
        let active = |i: usize| tracks.get(i).and_then(|tr| tr.clips.iter().find(|c| c.start <= t && t < c.end()));
        let mut used_as_matte = false;
        for (i, track) in tracks.iter().enumerate() {
            // Le calque d'en dessous s'en est servi comme cache : il ne se dessine pas lui-même.
            if std::mem::take(&mut used_as_matte) {
                continue;
            }
            if let Some(clip) = active(i).filter(|c| matte_mode(c, t).is_some()) {
                used_as_matte = true;
                if self.draw_matted(seq, clip, active(i + 1), t, size, &canvas, &spare)? {
                    std::mem::swap(&mut canvas, &mut spare);
                }
                continue;
            }
            let clip_by_id = |id: Id| track.clips.iter().find(|c| c.id == id);
            let transition = track.transitions.iter().find_map(|tr| {
                let (left, right) = (clip_by_id(tr.left)?, clip_by_id(tr.right)?);
                let from = left.end() - tr.before();
                (from <= t && t < from + tr.duration).then_some((tr, left, right, from))
            });
            let drawn = if let Some((tr, left, right, from)) = transition {
                // Chaque clip seul sur une image transparente, puis le mélange des deux.
                let mut sides = Vec::with_capacity(2);
                for clip in [left, right] {
                    let blank = Image::new(self.gpu, size.0, size.1)?;
                    let side = Image::new(self.gpu, size.0, size.1)?;
                    if !self.draw(seq, clip, t, size, &blank, &side, false)? {
                        sides.push(blank);
                    } else {
                        sides.push(side);
                    }
                }
                let progress = ((t - from).0 as f64 / tr.duration.0.max(1) as f64).clamp(0.0, 1.0);
                let spec = match self.effects.get(&tr.kind) {
                    Some(spec) if spec.kind == EffectKind::Transition => spec,
                    found => {
                        let what = if found.is_some() { "est un effet, pas une transition" } else { "inconnue" };
                        self.warn(format!("transition « {} » {what} : fondu enchaîné à la place", tr.kind));
                        self.effects.get("cross_dissolve").ok_or_else(|| {
                            RenderError("le fondu enchaîné intégré (cross_dissolve) manque au registre".into())
                        })?
                    }
                };
                let k = size.0 as f64 / seq.settings.width as f64;
                let mut problems = Vec::new();
                let params = spec.pack(|n| tr.params.get(n).cloned(), k, &mut problems);
                problems.into_iter().for_each(|p| self.warn(p));
                let mixed = Image::new(self.gpu, size.0, size.1)?;
                let elapsed = (t - from).as_secs();
                effects::run(self.gpu, spec, &params, &sides[0], Some(&sides[1]), None, &mixed, elapsed, progress, k)?;
                composite(self.gpu, &canvas, Some(&mixed), None, &spare, &Layer::plain(size));
                true
            } else if let Some(clip) = track.clips.iter().find(|c| c.start <= t && t < c.end()) {
                self.draw(seq, clip, t, size, &canvas, &spare, true)?
            } else {
                false
            };
            if drawn {
                std::mem::swap(&mut canvas, &mut spare);
            }
        }
        Ok(canvas)
    }

    /// Pose `clip`, gardé là où le calque `matte` (piste au-dessus) le permet,
    /// sur `base` dans `dst`. Faux s'il n'y a rien à poser.
    #[allow(clippy::too_many_arguments)]
    fn draw_matted(
        &mut self,
        seq: &Sequence,
        clip: &Clip,
        matte: Option<&Clip>,
        t: Time,
        size: (u32, u32),
        base: &Image,
        dst: &Image,
    ) -> Res<bool> {
        let blank = Image::new(self.gpu, size.0, size.1)?;
        let layer = Image::new(self.gpu, size.0, size.1)?;
        if !self.draw(seq, clip, t, size, &blank, &layer, false)? {
            return Ok(false);
        }
        // Pas de cache à cet instant : un cache vide (rien de visible, tout pour un cache inversé).
        let cache = Image::new(self.gpu, size.0, size.1)?;
        let cache = match matte {
            Some(m) if self.draw(seq, m, t, size, &blank, &cache, false)? => cache,
            _ => blank,
        };
        let mode = matte_mode(clip, t).unwrap_or_default();
        let kept = masks::matte(self.gpu, &layer, &cache, &mode)?;
        let plain = Layer { blend: blend_index(clip, t - clip.start), ..Layer::plain(size) };
        composite(self.gpu, base, Some(&kept), None, dst, &plain);
        Ok(true)
    }

    /// Une couleur unie devenue image de la taille de la sortie (pour les
    /// effets et les masques, qui travaillent sur une image).
    fn solid_picture(&self, color: [f32; 4], size: (u32, u32), full: (f64, f64)) -> Res<Content> {
        let image = Image::new(self.gpu, size.0, size.1)?;
        let blank = Image::new(self.gpu, size.0, size.1)?;
        composite(self.gpu, &blank, None, Some(color), &image, &Layer::plain(size));
        Ok(Content::Picture(image, full.0, full.1))
    }

    /// Pose `clip` sur `base` dans `dst`. Faux s'il n'y a rien à poser (dst
    /// n'est alors pas écrit). `blend` : sinon, mélange normal.
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        seq: &Sequence,
        clip: &Clip,
        t: Time,
        size: (u32, u32),
        base: &Image,
        dst: &Image,
        blend: bool,
    ) -> Res<bool> {
        let local = t - clip.start;
        let kx = size.0 as f64 / seq.settings.width as f64;
        let ky = size.1 as f64 / seq.settings.height as f64;
        let full = (seq.settings.width as f64, seq.settings.height as f64);
        let Some(mut content) = self.content(clip, local, (kx, ky), base)? else {
            return Ok(false);
        };
        // Les effets d'un clip s'appliquent à son image, avant la transformation.
        if !clip.effects.is_empty() && !matches!(content, Content::Overlay(_)) {
            if let Content::Solid(color) = content {
                content = self.solid_picture(color, size, full)?;
            }
            if let Content::Picture(image, w, h) = content {
                let scale = image.width as f64 / w;
                let image = self.apply_effects(clip, local, &image, scale)?.unwrap_or(image);
                content = Content::Picture(image, w, h);
            }
        }
        // Les masques découpent l'image du calque, avant sa transformation : ils le suivent.
        if !clip.masks.is_empty() {
            if let Content::Solid(color) = content {
                content = self.solid_picture(color, size, full)?;
            }
            content = match content {
                Content::Picture(image, w, h) => {
                    Content::Picture(masks::apply(self.gpu, &image, clip, local, (w, h))?, w, h)
                }
                Content::Overlay(image) => Content::Overlay(masks::apply(self.gpu, &image, clip, local, full)?),
                solid => solid,
            };
        }
        let (lw, lh) = match &content {
            Content::Picture(_, w, h) => (*w, *h),
            Content::Solid(_) | Content::Overlay(_) => full,
        };
        let mode = if blend { blend_index(clip, local) } else { 0 };
        // Le calque posé à l'instant `at` (sa transformation et son opacité ; l'image ne change pas).
        let layer_at = |at: Time| -> Option<Layer> {
            let to_uv = match content {
                Content::Overlay(_) => Layer::plain(size).to_uv,
                _ => to_uv(clip, at, full, (lw, lh), (kx, ky))?,
            };
            let opacity = number(clip.prop("opacity", at), 1.0).clamp(0.0, 1.0) as f32;
            Some(Layer { to_uv, opacity, blend: 0 })
        };
        let poses = match &content {
            Content::Overlay(_) => vec![local],
            _ => blur_poses(clip, local, seq.settings.fps.frame(), size, &content, &layer_at),
        };
        let draw = |base: &Image, dst: &Image, layer: &Layer| match &content {
            Content::Picture(image, _, _) | Content::Overlay(image) => {
                composite(self.gpu, base, Some(image), None, dst, layer)
            }
            Content::Solid(color) => composite(self.gpu, base, None, Some(*color), dst, layer),
        };
        if poses.len() <= 1 {
            let Some(layer) = layer_at(local) else { return Ok(false) };
            draw(base, dst, &Layer { blend: mode, ..layer });
            return Ok(true);
        }
        // Flou de mouvement : la moyenne des poses sur du transparent, en une passe, puis posée d'un coup.
        let sum = Image::new(self.gpu, size.0, size.1)?;
        let layers: Vec<Layer> = poses.iter().filter_map(|at| layer_at(*at)).collect();
        let (image, solid) = match &content {
            Content::Picture(image, _, _) | Content::Overlay(image) => (Some(image), None),
            Content::Solid(color) => (None, Some(*color)),
        };
        motion_blur(self.gpu, image.unwrap_or(base), solid, &layers, 1.0 / poses.len() as f32, &sum);
        composite(self.gpu, base, Some(&sum), None, dst, &Layer { blend: mode, ..Layer::plain(size) });
        Ok(true)
    }

    /// Le contenu du clip à l'instant `local` (relatif à son début). `base` :
    /// ce qui est déjà composé dessous (pour un calque d'effets).
    fn content(&mut self, clip: &Clip, local: Time, k: (f64, f64), base: &Image) -> Res<Option<Content>> {
        match clip.source {
            Source::Media(id) => {
                let Some(media) = self.project.media(id) else {
                    self.warn(format!("clip {} : média {id} introuvable", clip.id));
                    return Ok(None);
                };
                let at = match media.kind {
                    MediaKind::Image => Time::ZERO,
                    MediaKind::Video => source_time(clip, local),
                    MediaKind::Audio => return Ok(None),
                };
                // Pour un aperçu réduit, inutile de décoder en pleine taille.
                // Pour un aperçu réduit, inutile de décoder en pleine taille ; et une
                // image plus grande que ce que la carte accepte est décodée réduite.
                let hint = match (media.width, media.height) {
                    (Some(w), Some(h)) => {
                        let (mut kx, mut ky) = (k.0.min(1.0), k.1.min(1.0));
                        let max = self.gpu.max_side() as f64;
                        let over = (w as f64 * kx / max).max(h as f64 * ky / max);
                        if over > 1.0 {
                            (kx, ky) = (kx / over, ky / over);
                        }
                        let side = |v: u32, k: f64| ((v as f64 * k).floor() as u32).max(1);
                        (kx < 1.0 || ky < 1.0).then(|| (side(w, kx), side(h, ky)))
                    }
                    _ => None,
                };
                let frame = match self.frames.frame(media, at, hint) {
                    Ok(frame) => frame,
                    Err(e) => {
                        self.warn(format!("clip {} : {e}", clip.id));
                        return Ok(None);
                    }
                };
                let image = match Image::upload(self.gpu, &frame) {
                    Ok(image) => image,
                    Err(e) => {
                        self.warn(format!("clip {} : {e}", clip.id));
                        return Ok(None);
                    }
                };
                let w = media.width.unwrap_or(frame.width) as f64;
                let h = media.height.unwrap_or(frame.height) as f64;
                Ok(Some(Content::Picture(image, w, h)))
            }
            Source::Sequence(id) => {
                let Some(inner) = self.project.sequence(id) else {
                    self.warn(format!("clip {} : séquence {id} introuvable", clip.id));
                    return Ok(None);
                };
                if self.depth >= MAX_DEPTH {
                    self.warn(format!("clip {} : séquences imbriquées trop profondément", clip.id));
                    return Ok(None);
                }
                let (w, h) = (inner.settings.width, inner.settings.height);
                let size = (((w as f64 * k.0).round() as u32).max(1), ((h as f64 * k.1).round() as u32).max(1));
                self.depth += 1;
                let image = self.sequence(inner, source_time(clip, local), size);
                self.depth -= 1;
                Ok(Some(Content::Picture(image?, w as f64, h as f64)))
            }
            Source::Generator(Generator::Solid) => {
                let color = match clip.prop("color", local) {
                    Some(Value::Color(c)) => c,
                    _ => return Ok(None),
                };
                let a = color.a.clamp(0.0, 1.0);
                let lin = |c: f64| (srgb_to_linear(c) * a) as f32;
                Ok(Some(Content::Solid([lin(color.r), lin(color.g), lin(color.b), a as f32])))
            }
            // Ce qui est dessous, passé par les effets du calque.
            Source::Generator(Generator::Adjustment) => {
                Ok(self.apply_effects(clip, local, base, k.0)?.map(Content::Overlay))
            }
            // Rastérisé à l'échelle du rendu, posé comme une image de la taille de sa boîte.
            Source::Generator(Generator::Text) => {
                let style = text::TextStyle::of(clip, local);
                let raster = text::rasterize(&style, k.0);
                if let Some(font) = &raster.missing_font {
                    self.warn(format!("clip {} : police « {font} » absente, remplacée par celle du système", clip.id));
                }
                let Some(frame) = raster.frame else { return Ok(None) };
                Ok(Some(Content::Picture(Image::upload(self.gpu, &frame)?, raster.width, raster.height)))
            }
        }
    }

    /// Passe `input` par les effets du clip, dans l'ordre. `None` si aucun
    /// n'a pu s'appliquer. `scale` : pixels de l'image par pixel de la séquence.
    fn apply_effects(&mut self, clip: &Clip, local: Time, input: &Image, scale: f64) -> Res<Option<Image>> {
        let mut current: Option<Image> = None;
        for effect in &clip.effects {
            let spec = match self.effects.get(&effect.kind) {
                Some(spec) if spec.kind == EffectKind::Effect => spec,
                found => {
                    let what = if found.is_some() { "est une transition, pas un effet" } else { "inconnu" };
                    self.warn(format!("clip {} : effet « {} » {what}, ignoré", clip.id, effect.kind));
                    continue;
                }
            };
            // La table de couleurs du paramètre `lut`, chargée (une fois) depuis son fichier.
            let mut table = None;
            let mut failed = None;
            if let Some(p) = spec.params.iter().find(|p| p.kind == ParamKind::Lut) {
                if let Some(Value::Text(path)) = effects::sample(&effect.params, &p.name, local) {
                    if !path.is_empty() {
                        match lut::load(self.gpu, std::path::Path::new(&path)) {
                            Ok(view) => table = Some(view),
                            Err(e) => {
                                self.warn(format!("clip {} : effet « {} », {e} ; table ignorée", clip.id, spec.name));
                                failed = Some(p.name.as_str());
                            }
                        }
                    }
                }
            }
            let value = |n: &str| match failed {
                Some(name) if name == n => Some(Value::Text(String::new())),
                _ => effects::sample(&effect.params, n, local),
            };
            let mut problems = Vec::new();
            let params = spec.pack(value, scale, &mut problems);
            problems.into_iter().for_each(|p| self.warn(format!("clip {} : {p}", clip.id)));
            let src = current.as_ref().unwrap_or(input);
            let out = Image::new(self.gpu, src.width, src.height)?;
            effects::run(self.gpu, spec, &params, src, None, table.as_deref(), &out, local.as_secs(), 0.0, scale)?;
            current = Some(out);
        }
        Ok(current)
    }

    fn warn(&mut self, message: String) {
        if !self.warnings.contains(&message) {
            self.warnings.push(message);
        }
    }
}

/// Instant de la source à montrer. À l'envers, l'instant donné par le cœur
/// est la fin de l'image voulue : on prend celle qui s'achève là.
fn source_time(clip: &Clip, local: Time) -> Time {
    let t = clip.source_time(local);
    if clip.speed.is_reversed() {
        Time((t.0 - 1).max(0))
    } else {
        t
    }
}

/// Les instants (relatifs au clip) où poser le calque pour son flou de
/// mouvement : l'obturateur est centré sur l'image, ouvert `motion_blur`/360
/// d'une image. Autant de poses que de pixels parcourus (de 2 à
/// `MAX_BLUR_POSES`) ; une seule si le calque ne bouge pas : seuls les
/// calques qui bougent paient.
fn blur_poses(
    clip: &Clip,
    local: Time,
    frame: Time,
    size: (u32, u32),
    content: &Content,
    layer_at: &dyn Fn(Time) -> Option<Layer>,
) -> Vec<Time> {
    let angle = number(clip.prop("motion_blur", local), 0.0);
    let open = Time((frame.0 as f64 * angle / 360.0).round() as i64);
    if open.0 <= 0 {
        return vec![local];
    }
    let (start, end) = (local - Time(open.0 / 2), local - Time(open.0 / 2) + open);
    let (Some(a), Some(b)) = (layer_at(start), layer_at(end)) else { return vec![local] };
    // Le plus grand déplacement, en pixels de l'image du calque, des coins de la sortie.
    let (iw, ih) = match content {
        Content::Picture(image, _, _) | Content::Overlay(image) => (image.width as f64, image.height as f64),
        Content::Solid(_) => (size.0 as f64, size.1 as f64),
    };
    let uv = |m: &[[f32; 3]; 2], x: f64, y: f64| {
        let row = |r: [f32; 3]| r[0] as f64 * x + r[1] as f64 * y + r[2] as f64;
        (row(m[0]) * iw, row(m[1]) * ih)
    };
    let corners = [(0.0, 0.0), (size.0 as f64, 0.0), (0.0, size.1 as f64), (size.0 as f64, size.1 as f64)];
    let moved = corners
        .iter()
        .map(|&(x, y)| {
            let (p, q) = (uv(&a.to_uv, x, y), uv(&b.to_uv, x, y));
            (p.0 - q.0).hypot(p.1 - q.1)
        })
        .fold(0.0, f64::max);
    if moved < 0.5 {
        return vec![local];
    }
    let n = (moved.ceil() as usize).clamp(2, MAX_BLUR_POSES);
    (0..n).map(|i| start + Time((open.0 as f64 * (i as f64 + 0.5) / n as f64).round() as i64)).collect()
}

/// `dst` = la moyenne de `layer` (ou de la couleur `solid`) posé selon chaque
/// pose de `poses`, chacune comptant pour `weight` (sur du transparent).
fn motion_blur(gpu: &Gpu, layer: &Image, solid: Option<[f32; 4]>, poses: &[Layer], weight: f32, dst: &Image) {
    let mut rows = vec![
        bits(solid.unwrap_or([0.0; 4])),
        [poses.len().min(MAX_BLUR_POSES) as u32, solid.is_some() as u32, weight.to_bits(), 0],
    ];
    for i in 0..MAX_BLUR_POSES {
        match poses.get(i) {
            Some(l) => {
                let [x, y] = l.to_uv;
                rows.push(bits([x[0], x[1], x[2], l.opacity]));
                rows.push(bits([y[0], y[1], y[2], 0.0]));
            }
            None => rows.extend([[0; 4], [0; 4]]),
        }
    }
    let params = uniform(gpu, &rows);
    let (layer_view, dst_view) = (view(&layer.texture), view(&dst.texture));
    gpu.motion_blur.dispatch(
        gpu,
        &[
            wgpu::BindingResource::TextureView(&layer_view),
            wgpu::BindingResource::Sampler(&gpu.sampler),
            wgpu::BindingResource::TextureView(&dst_view),
            params.as_entire_binding(),
        ],
        (dst.width, dst.height),
    );
}

/// Le rang du mode de fusion du clip dans `BLEND_MODES` (0 : normal).
fn blend_index(clip: &Clip, local: Time) -> u32 {
    match clip.prop("blend_mode", local) {
        Some(Value::Text(name)) => BLEND_MODES.iter().position(|m| *m == name).unwrap_or(0) as u32,
        _ => 0,
    }
}

/// Le cache demandé par le clip à l'instant `t` de la séquence, s'il en a un.
fn matte_mode(clip: &Clip, t: Time) -> Option<String> {
    match clip.prop("matte", t - clip.start) {
        Some(Value::Text(name)) if name != "none" => Some(name),
        _ => None,
    }
}

fn number(value: Option<Value>, default: f64) -> f64 {
    value.and_then(|v| v.as_number()).unwrap_or(default)
}

fn point(value: Option<Value>, default: (f64, f64)) -> (f64, f64) {
    match value {
        Some(Value::Point(p)) => (p.x, p.y),
        _ => default,
    }
}

/// La transformation inverse du clip : pour un pixel de sortie, où lire dans
/// le calque. En pixels de la séquence (y vers le bas), le point `l` du
/// calque (depuis son centre) va en
/// `centre + position + ancre + R·S·(l − ancre)` : l'ancre ne sert que de
/// pivot et ne déplace pas le clip. `None` si le calque est écrasé à rien.
fn to_uv(clip: &Clip, local: Time, seq: (f64, f64), layer: (f64, f64), k: (f64, f64)) -> Option<[[f32; 3]; 2]> {
    let (px, py) = point(clip.prop("position", local), (0.0, 0.0));
    let (sx, sy) = point(clip.prop("scale", local), (1.0, 1.0));
    let (ax, ay) = point(clip.prop("anchor", local), (0.0, 0.0));
    let angle = number(clip.prop("rotation", local), 0.0).to_radians();
    if sx.abs() < 1e-9 || sy.abs() < 1e-9 || layer.0 <= 0.0 || layer.1 <= 0.0 {
        return None;
    }
    let (sin, cos) = angle.sin_cos();
    let uv = |ox: f64, oy: f64| {
        let dx = ox / k.0 - seq.0 / 2.0 - px - ax;
        let dy = oy / k.1 - seq.1 / 2.0 - py - ay;
        // Rotation inverse, puis échelle inverse.
        let (rx, ry) = (cos * dx + sin * dy, -sin * dx + cos * dy);
        let (lx, ly) = (ax + rx / sx, ay + ry / sy);
        ((lx + layer.0 / 2.0) / layer.0, (ly + layer.1 / 2.0) / layer.1)
    };
    // Application affine : trois points suffisent pour la décrire.
    let o = uv(0.0, 0.0);
    let ex = uv(1.0, 0.0);
    let ey = uv(0.0, 1.0);
    Some([
        [(ex.0 - o.0) as f32, (ey.0 - o.0) as f32, o.0 as f32],
        [(ex.1 - o.1) as f32, (ey.1 - o.1) as f32, o.1 as f32],
    ])
}

/// sRGB (tel qu'on choisit une couleur) vers lumière linéaire ; au-delà de 1,
/// la même courbe prolongée.
pub(crate) fn srgb_to_linear(c: f64) -> f64 {
    let c = c.max(0.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub(crate) fn uniform(gpu: &Gpu, values: &[[u32; 4]]) -> wgpu::Buffer {
    let bytes: Vec<u8> = values.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
    gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: &bytes,
        usage: wgpu::BufferUsages::UNIFORM,
    })
}

fn bits(v: [f32; 4]) -> [u32; 4] {
    v.map(f32::to_bits)
}

/// `dst` = `layer` (ou la couleur `solid`) posé sur `base`.
fn composite(gpu: &Gpu, base: &Image, layer: Option<&Image>, solid: Option<[f32; 4]>, dst: &Image, l: &Layer) {
    let [x, y] = l.to_uv;
    let params = uniform(
        gpu,
        &[
            bits([x[0], x[1], x[2], 0.0]),
            bits([y[0], y[1], y[2], 0.0]),
            bits(solid.unwrap_or([0.0; 4])),
            [l.opacity.to_bits(), l.blend, solid.is_some() as u32, 0],
        ],
    );
    let base_view = view(&base.texture);
    // Sans image (couleur unie), on branche le fond à sa place : il n'est pas lu.
    let layer_view = view(&layer.unwrap_or(base).texture);
    let dst_view = view(&dst.texture);
    gpu.composite.dispatch(
        gpu,
        &[
            wgpu::BindingResource::TextureView(&base_view),
            wgpu::BindingResource::TextureView(&layer_view),
            wgpu::BindingResource::Sampler(&gpu.sampler),
            wgpu::BindingResource::TextureView(&dst_view),
            params.as_entire_binding(),
        ],
        (dst.width, dst.height),
    );
}

#[cfg(test)]
mod tests {
    use super::srgb_to_linear;

    #[test]
    fn srgb_curve() {
        assert_eq!(srgb_to_linear(0.0), 0.0);
        assert!((srgb_to_linear(1.0) - 1.0).abs() < 1e-12);
        assert!((srgb_to_linear(188.0 / 255.0) - 0.5029).abs() < 1e-3);
        assert!(srgb_to_linear(2.0) > 4.0);
    }
}
