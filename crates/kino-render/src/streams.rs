//! Une source d'images pour lire à la suite (export, lecture) : un décodeur
//! qui reste ouvert par média, au lieu d'un lancement de ffmpeg par image.

use crate::compose::FrameSource;
use kino_core::{Media, MediaKind, Time};
use kino_media::{Frame, FrameCache, MediaInfo, VideoStream};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

/// Décodeurs ouverts au plus par média et par taille : deux clips du même
/// fichier joués en même temps (à des endroits différents) en ont un chacun.
const STREAMS_PER_MEDIA: usize = 4;

/// (chemin, taille demandée).
type StreamKey = (String, Option<(u32, u32)>);

struct Open {
    stream: VideoStream,
    last_use: u64,
}

/// Les images des vidéos par des décodeurs qui restent ouverts ; les images
/// fixes (et les vidéos à cadence inconnue) passent par un petit cache.
///
/// Pour chaque demande, on prend le décodeur du même média qui est juste
/// derrière l'instant voulu (à moins d'une seconde), sinon on en ouvre un.
/// À appeler dans l'ordre du temps pour en profiter ; au hasard, ça marche
/// aussi, en relançant ffmpeg.
pub struct StreamFrames {
    infos: HashMap<String, MediaInfo>,
    streams: HashMap<StreamKey, Vec<Open>>,
    stills: FrameCache,
    clock: u64,
}

impl StreamFrames {
    pub fn new() -> StreamFrames {
        StreamFrames { infos: HashMap::new(), streams: HashMap::new(), stills: FrameCache::new(64 << 20), clock: 0 }
    }

    /// Nombre de décodeurs ouverts (tests, mesures).
    pub fn open_streams(&self) -> usize {
        self.streams.values().map(Vec::len).sum()
    }
}

impl Default for StreamFrames {
    fn default() -> StreamFrames {
        StreamFrames::new()
    }
}

impl FrameSource for StreamFrames {
    fn frame(&mut self, media: &Media, t: Time, size: Option<(u32, u32)>) -> Result<Arc<Frame>, String> {
        let path = Path::new(&media.path);
        if !self.infos.contains_key(&media.path) {
            let info = kino_media::probe(path).map_err(|e| e.to_string())?;
            self.infos.insert(media.path.clone(), info);
        }
        let info = &self.infos[&media.path];
        let Some(fps) = info.fps.filter(|_| info.kind == MediaKind::Video) else {
            return self.stills.frame_at(path, info, t, size).map_err(|e| e.to_string());
        };
        self.clock += 1;
        let open = self.streams.entry((media.path.clone(), size)).or_default();
        // Le décodeur qui donnera cette image le plus tôt sans revenir en arrière.
        let target = fps.snap_down(t.max(Time::ZERO));
        let near = open
            .iter()
            .enumerate()
            .filter(|(_, o)| {
                let ahead = target - o.stream.position();
                // Juste derrière (moins d'une seconde), ou sur la dernière image rendue.
                (ahead >= Time::ZERO && ahead.as_secs() <= 1.0) || o.stream.position() - fps.frame() == target
            })
            .min_by_key(|(_, o)| (target - o.stream.position()).0.abs())
            .map(|(i, _)| i);
        let i = match near {
            Some(i) => i,
            None => {
                let stream = VideoStream::open(path, info, t, size).map_err(|e| e.to_string())?;
                if open.len() >= STREAMS_PER_MEDIA {
                    let oldest = (0..open.len()).min_by_key(|&i| open[i].last_use).expect("liste pleine");
                    open.remove(oldest);
                }
                open.push(Open { stream, last_use: 0 });
                open.len() - 1
            }
        };
        open[i].last_use = self.clock;
        match open[i].stream.frame_at(t) {
            Ok((_, frame)) => Ok(Arc::new(frame)),
            Err(e) => {
                open.remove(i);
                Err(e.to_string())
            }
        }
    }
}
