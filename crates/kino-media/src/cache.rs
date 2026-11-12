//! Cache des images décodées.

use crate::frame::{frame_at, frame_index, Frame};
use crate::probe::MediaInfo;
use crate::tool::{self, Res};
use kino_core::Time;
use lru::LruCache;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// Ce qui identifie une image décodée.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct FrameKey {
    path: PathBuf,
    /// Date de modification et taille du fichier : si le fichier est
    /// remplacé (réexport depuis un autre logiciel), ses anciennes images ne
    /// doivent plus servir. La taille rattrape le cas rare d'une réécriture
    /// qui garde la même date.
    modified: Option<SystemTime>,
    len: u64,
    /// Numéro d'image : deux instants dans la même image partagent l'entrée.
    index: i64,
    size: Option<(u32, u32)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
}

/// Garde les images récemment décodées, dans une limite en octets plutôt
/// qu'en nombre d'images : une image 4K pèse 33 Mo, une vignette quelques
/// Ko, et c'est la mémoire qu'on veut borner. Quand la limite est atteinte,
/// les images utilisées le moins récemment partent en premier.
///
/// Les images sont rendues dans un `Arc` : l'interface peut en garder une à
/// l'écran même si le cache l'a déjà évincée, sans copie.
pub struct FrameCache {
    entries: LruCache<FrameKey, Arc<Frame>>,
    used: usize,
    budget: usize,
    stats: CacheStats,
}

impl FrameCache {
    pub fn new(budget_bytes: usize) -> FrameCache {
        FrameCache { entries: LruCache::unbounded(), used: 0, budget: budget_bytes, stats: CacheStats::default() }
    }

    /// Comme [`crate::frame_at`], en passant par le cache.
    pub fn frame_at(&mut self, path: &Path, info: &MediaInfo, t: Time, size: Option<(u32, u32)>) -> Res<Arc<Frame>> {
        tool::check_exists(path)?;
        let meta = std::fs::metadata(path).ok();
        let key = FrameKey {
            path: path.to_path_buf(),
            modified: meta.as_ref().and_then(|m| m.modified().ok()),
            len: meta.as_ref().map_or(0, |m| m.len()),
            index: frame_index(info, t),
            size,
        };
        if let Some(frame) = self.entries.get(&key) {
            self.stats.hits += 1;
            return Ok(Arc::clone(frame));
        }
        self.stats.misses += 1;
        let frame = Arc::new(frame_at(path, info, t, size)?);
        let bytes = frame.byte_size();
        // Une image plus grosse que tout le budget viderait le cache pour rien.
        if bytes <= self.budget {
            while self.used + bytes > self.budget {
                let Some((_, old)) = self.entries.pop_lru() else { break };
                self.used -= old.byte_size();
            }
            self.used += bytes;
            if let Some(old) = self.entries.put(key, Arc::clone(&frame)) {
                self.used -= old.byte_size();
            }
        }
        Ok(frame)
    }

    /// Octets occupés par les images gardées.
    pub fn bytes_used(&self) -> usize {
        self.used
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.len() == 0
    }

    pub fn stats(&self) -> CacheStats {
        self.stats
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.used = 0;
    }
}
