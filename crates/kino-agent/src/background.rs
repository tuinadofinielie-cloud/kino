//! Supprimer l'arrière-plan d'un clip vidéo : chaque image que montre le clip passe par le détoureur des réglages
//! de l'IA (un masque par image), les masques sont lissés dans le temps (moyenne de trois images voisines, contre
//! le scintillement) et deviennent une vidéo de cache en niveaux de gris (FFV1, sans perte), rangée à côté du
//! média. Puis des commandes ordinaires, en un seul lot : la vidéo de cache importée, posée sur une piste juste
//! au-dessus du clip, et le clip réglé en cache luma (`matte`, jalon 6.4) : il n'est visible que là où le masque
//! est blanc. On retouche ensuite à la main (désactiver le cache, changer de mode, rogner).

use kino_ai::Ai;
use kino_core::{Command, Editor, Id, MediaKind, Project, Source, Time, TrackKind, Value};
use kino_media::VideoStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// Un dossier de travail effacé quand on le lâche.
struct WorkDir(PathBuf);

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Un nom libre à côté du média : `<nom>.detourage-<clip>.mkv`, puis `-2`, `-3`…
fn matte_path(media: &Path, clip_id: Id) -> PathBuf {
    let dir = media.parent().unwrap_or(Path::new("."));
    let stem = media.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "media".into());
    let mut n = 1;
    loop {
        let suffix = if n == 1 { String::new() } else { format!("-{n}") };
        let p = dir.join(format!("{stem}.detourage-{clip_id}{suffix}.mkv"));
        if !p.exists() {
            return p;
        }
        n += 1;
    }
}

/// Les commandes qui détourent le clip `clip_id`. `progress` reçoit l'avancement (0 à 1).
pub fn remove_background(
    ai: &Ai,
    project: &Project,
    clip_id: Id,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<Vec<Command>, String> {
    let (seq, track_index, clip) = project
        .sequences
        .iter()
        .find_map(|s| {
            s.tracks.iter().enumerate().find_map(|(ti, t)| t.clips.iter().find(|c| c.id == clip_id).map(|c| (s, ti, c)))
        })
        .ok_or(format!("clip {clip_id} introuvable"))?;
    if seq.tracks[track_index].kind != TrackKind::Video {
        return Err(format!("le clip {clip_id} n'est pas sur une piste vidéo"));
    }
    let Source::Media(media_id) = clip.source else {
        return Err(format!("le clip {clip_id} ne vient pas d'une vidéo"));
    };
    let media = project.media(media_id).ok_or(format!("média {media_id} introuvable"))?;
    if media.kind != MediaKind::Video {
        return Err(format!("le clip {clip_id} ne vient pas d'une vidéo (image ou son)"));
    }
    let provider = ai.segmenter()?;
    let segmenter = provider.segmenter().ok_or("ce fournisseur ne détoure pas")?;
    let path = Path::new(&media.path);
    let info = kino_media::probe(path).map_err(|e| format!("{} : {e}", media.path))?;
    let (Some(width), Some(height)) = (info.width, info.height) else {
        return Err(format!("{} : dimensions inconnues", media.path));
    };

    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let work = WorkDir(std::env::temp_dir().join(format!("kino-detourage-{}-{n}", std::process::id())));
    let (frames, masks) = (work.0.join("images"), work.0.join("masques"));
    std::fs::create_dir_all(&frames).and_then(|_| std::fs::create_dir_all(&masks)).map_err(|e| e.to_string())?;

    // Une image et un masque par image de la séquence où le clip est visible : vitesse et rampes comprises.
    let fps = seq.settings.fps;
    let frame = fps.frames_to_time(1);
    let count = ((clip.duration.0 + frame.0 - 1) / frame.0).max(1) as usize;
    let mut stream: Option<VideoStream> = None;
    for i in 0..count {
        if cancel.load(Ordering::Relaxed) {
            return Err("détourage arrêté".into());
        }
        let local = Time(frame.0 * i as i64);
        let source = clip.source_time(local);
        if stream.is_none() || clip.speed.is_reversed() {
            stream = Some(VideoStream::open(path, &info, source, None).map_err(|e| e.to_string())?);
        }
        let (_, image) = stream.as_mut().expect("ouvert").frame_at(source).map_err(|e| e.to_string())?;
        let name = format!("{:06}.png", i + 1);
        kino_render::write_png(&frames.join(&name), &image).map_err(|e| e.0)?;
        segmenter.segment(&frames.join(&name), &masks.join(&name), cancel)?;
        progress((i + 1) as f32 / (count + 1) as f32);
    }

    // Les masques en vidéo de cache : niveaux de gris, lissés sur trois images, sans perte.
    let out = matte_path(path, clip_id);
    let filter = if segmenter.mask_from_alpha() {
        "alphaextract,format=gray,tmix=frames=3"
    } else {
        "format=gray,tmix=frames=3"
    };
    let result = kino_media::ffmpeg_command()
        .args(["-v", "error", "-y", "-framerate", &format!("{}/{}", fps.num, fps.den), "-i"])
        .arg(masks.join("%06d.png"))
        .args(["-vf", &format!("scale={width}:{height},{filter}"), "-c:v", "ffv1"])
        .arg(&out)
        .output()
        .map_err(|e| format!("ffmpeg : {e}"))?;
    if !result.status.success() {
        return Err(format!("ffmpeg n'a pas pu écrire le cache : {}", String::from_utf8_lossy(&result.stderr).trim()));
    }
    progress(1.0);

    // Les commandes, jouées sur une copie pour connaître les identifiants qu'elles créeront.
    let mut scratch = Editor::new(project.clone());
    let mut commands = Vec::new();
    let mut run = |cmd: Command, commands: &mut Vec<Command>| -> Result<Vec<Id>, String> {
        let ids = scratch.apply(cmd.clone()).map_err(|e| e.0)?;
        commands.push(cmd);
        Ok(ids)
    };
    let matte = run(
        Command::ImportMedia {
            path: out.to_string_lossy().into_owned(),
            kind: MediaKind::Video,
            duration: Some(Time(frame.0 * count as i64)),
            width: Some(width),
            height: Some(height),
            fps: Some(fps),
            has_audio: Some(false),
        },
        &mut commands,
    )?[0];
    let track = run(
        Command::AddTrack { sequence_id: Some(seq.id), kind: TrackKind::Video, name: Some("Détourage".into()) },
        &mut commands,
    )?[0];
    run(Command::MoveTrack { track_id: track, index: track_index + 1 }, &mut commands)?;
    let matte_clip = run(
        Command::AddClip {
            track_id: track,
            media_id: Some(matte),
            source_sequence_id: None,
            generator: None,
            start: clip.start,
            source_in: Some(Time::ZERO),
            duration: Some(clip.duration),
            audio_track_id: None,
        },
        &mut commands,
    )?[0];
    // Le cache se place et bouge comme le clip : même position, échelle, rotation, ancre (fixes ou animées).
    for prop in ["position", "scale", "rotation", "anchor"] {
        let cmd = match clip.props.get(prop) {
            None => continue,
            Some(kino_core::Param::Static(v)) => {
                Command::SetClipProp { clip_id: matte_clip, name: prop.into(), value: v.clone() }
            }
            Some(kino_core::Param::Animated(keys)) => {
                Command::SetClipAnimation { clip_id: matte_clip, prop: prop.into(), keys: keys.clone() }
            }
        };
        run(cmd, &mut commands)?;
    }
    run(Command::SetClipProp { clip_id, name: "matte".into(), value: Value::Text("luma".into()) }, &mut commands)?;
    Ok(commands)
}
