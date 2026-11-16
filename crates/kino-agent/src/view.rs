//! Les outils pour voir : un résumé de timeline en texte court (moins lourd
//! que `get_project` pour se repérer) et une planche-contact (plusieurs images
//! d'une plage sur un seul PNG, pour juger un montage d'un coup d'œil).

use kino_core::{Fps, Generator, Project, Sequence, Source, Time, TrackKind, TICKS_PER_SECOND};
use kino_media::Frame;
use kino_render::{EffectRegistry, FrameSource, Gpu};

/// Numéro de l'image qui commence le plus près de `t`.
pub fn frame_index(t: Time, fps: Fps) -> i64 {
    let unit = TICKS_PER_SECOND as i128 * fps.den as i128;
    ((2 * t.0 as i128 * fps.num as i128 + unit).div_euclid(2 * unit)) as i64
}

fn secs(t: Time) -> String {
    format!("{:.2}s", t.as_secs())
}

fn source_name(project: &Project, source: Source) -> String {
    match source {
        Source::Media(id) => match project.media(id) {
            Some(media) => {
                let file = std::path::Path::new(&media.path).file_name().map(|n| n.to_string_lossy().into_owned());
                format!("média {id} « {} »", file.unwrap_or_else(|| media.path.clone()))
            }
            None => format!("média {id} (absent)"),
        },
        Source::Sequence(id) => match project.sequence(id) {
            Some(sequence) => format!("séquence {id} « {} »", sequence.name),
            None => format!("séquence {id} (absente)"),
        },
        Source::Generator(Generator::Solid) => "couleur unie".into(),
        Source::Generator(Generator::Text) => "texte".into(),
        Source::Generator(Generator::Adjustment) => "calque d'effets".into(),
    }
}

/// Pistes vidéo puis audio, clips dans l'ordre avec leurs trous, durées.
pub fn timeline_summary(project: &Project, sequence: &Sequence) -> String {
    let s = &sequence.settings;
    let mut out = format!(
        "Séquence {} « {} » : {}×{}, {}/{} i/s, durée {}, {} piste(s)\n",
        sequence.id,
        sequence.name,
        s.width,
        s.height,
        s.fps.num,
        s.fps.den,
        secs(sequence.duration()),
        sequence.tracks.len()
    );
    let mut video = 0;
    let mut audio = 0;
    for track in &sequence.tracks {
        let label = match track.kind {
            TrackKind::Video => {
                video += 1;
                format!("V{video}")
            }
            TrackKind::Audio => {
                audio += 1;
                format!("A{audio}")
            }
        };
        let mut flags = Vec::new();
        if track.muted {
            flags.push("muette");
        }
        if track.locked {
            flags.push("verrouillée");
        }
        let flags = if flags.is_empty() { String::new() } else { format!(" ({})", flags.join(", ")) };
        out.push_str(&format!(
            "{label} piste {} « {} »{flags} : {} clip(s)\n",
            track.id,
            track.name,
            track.clips.len()
        ));
        let mut clips: Vec<_> = track.clips.iter().collect();
        clips.sort_by_key(|c| c.start);
        let mut cursor = Time::ZERO;
        for clip in clips {
            if clip.start > cursor {
                out.push_str(&format!(
                    "  trou {} → {} ({})\n",
                    secs(cursor),
                    secs(clip.start),
                    secs(clip.start - cursor)
                ));
            }
            let mut extra = Vec::new();
            if !clip.effects.is_empty() {
                let names: Vec<&str> = clip.effects.iter().map(|e| e.kind.as_str()).collect();
                extra.push(format!("effets : {}", names.join(", ")));
            }
            if let Some(link) = clip.link {
                extra.push(format!("lié ({link})"));
            }
            let extra = if extra.is_empty() { String::new() } else { format!(" ; {}", extra.join(" ; ")) };
            out.push_str(&format!(
                "  clip {} : {} → {} ({}), {} depuis {}{extra}\n",
                clip.id,
                secs(clip.start),
                secs(clip.end()),
                secs(clip.duration),
                source_name(project, clip.source),
                secs(clip.source_in)
            ));
            cursor = cursor.max(clip.end());
        }
        for transition in &track.transitions {
            out.push_str(&format!(
                "  transition {} « {} » ({})\n",
                transition.id,
                transition.kind,
                secs(transition.duration)
            ));
        }
    }
    if !sequence.markers.is_empty() {
        let mut markers: Vec<_> = sequence.markers.iter().collect();
        markers.sort_by_key(|m| m.time);
        let list: Vec<String> = markers.iter().map(|m| format!("{} {}", secs(m.time), m.name)).collect();
        out.push_str(&format!("Repères : {}\n", list.join(", ")));
    }
    out
}

/// Les instants d'une planche : `count` images régulièrement réparties dans
/// `[start, end[`, chacune au milieu de sa part, alignées sur la grille.
pub fn sheet_times(start: Time, end: Time, count: u32, fps: Fps) -> Vec<Time> {
    let span = (end - start).0 as i128;
    let mut times: Vec<Time> = (0..count as i128)
        .map(|i| fps.snap_down(Time(start.0 + ((2 * i + 1) * span / (2 * count as i128)) as i64)))
        .collect();
    times.dedup();
    times
}

pub struct Sheet {
    pub frame: Frame,
    pub times: Vec<Time>,
    pub columns: u32,
    pub warnings: Vec<String>,
}

/// Compose une planche : les images côte à côte, de gauche à droite puis de
/// haut en bas, séparées par un filet de 4 pixels sombres.
#[allow(clippy::too_many_arguments)]
pub fn contact_sheet(
    gpu: &Gpu,
    project: &Project,
    registry: &EffectRegistry,
    sequence: &Sequence,
    times: Vec<Time>,
    columns: u32,
    tile_width: u32,
    frames: &mut dyn FrameSource,
) -> Result<Sheet, String> {
    const GAP: u32 = 4;
    let scale = tile_width as f64 / sequence.settings.width.max(1) as f64;
    let mut tiles = Vec::with_capacity(times.len());
    let mut warnings = Vec::new();
    for &at in &times {
        let rendered = kino_render::render_sequence(gpu, project, registry, sequence.id, at, scale, frames)
            .map_err(|e| e.to_string())?;
        for warning in rendered.warnings {
            if !warnings.contains(&warning) {
                warnings.push(warning);
            }
        }
        tiles.push(rendered.image.download(gpu).map_err(|e| e.to_string())?);
    }
    let columns = columns.clamp(1, tiles.len().max(1) as u32);
    let rows = (tiles.len() as u32).div_ceil(columns);
    let (tw, th) = tiles.first().map(|t| (t.width, t.height)).unwrap_or((1, 1));
    let width = columns * tw + (columns + 1) * GAP;
    let height = rows * th + (rows + 1) * GAP;
    let mut pixels = [24u8, 24, 24, 255].repeat((width * height) as usize);
    for (i, tile) in tiles.iter().enumerate() {
        let (col, row) = (i as u32 % columns, i as u32 / columns);
        let (x0, y0) = (GAP + col * (tw + GAP), GAP + row * (th + GAP));
        for y in 0..tile.height.min(th) {
            let from = (y * tile.width * 4) as usize;
            let to = (((y0 + y) * width + x0) * 4) as usize;
            let len = (tile.width.min(tw) * 4) as usize;
            pixels[to..to + len].copy_from_slice(&tile.pixels[from..from + len]);
        }
    }
    Ok(Sheet { frame: Frame { width, height, pixels }, times, columns, warnings })
}
