//! Lire les images d'une vidéo dans son proxy quand il existe.

use crate::compose::FrameSource;
use kino_core::{Media, MediaKind, Time};
use kino_media::Frame;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// Le proxy prêt d'une vidéo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proxy {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
}

/// Les proxys prêts, par chemin de la vidéo d'origine.
pub type ProxyMap = HashMap<String, Proxy>;

/// Une source d'images qui prend celles du proxy à la place de l'original
/// (pour regarder ; l'export n'en utilise jamais). La géométrie ne change
/// pas : le rendu place l'image aux dimensions de l'original, quelle que soit
/// la taille de ce qu'il reçoit. Si le proxy est illisible, on revient à
/// l'original.
pub struct ProxyFrames<'a> {
    inner: &'a mut dyn FrameSource,
    proxies: Arc<ProxyMap>,
}

impl<'a> ProxyFrames<'a> {
    pub fn new(inner: &'a mut dyn FrameSource, proxies: Arc<ProxyMap>) -> ProxyFrames<'a> {
        ProxyFrames { inner, proxies }
    }
}

impl FrameSource for ProxyFrames<'_> {
    fn frame(&mut self, media: &Media, t: Time, size: Option<(u32, u32)>) -> Result<Arc<Frame>, String> {
        let proxy = match media.kind {
            MediaKind::Video => self.proxies.get(&media.path),
            _ => None,
        };
        if let Some(proxy) = proxy {
            // Pas plus grand que le proxy lui-même : agrandir ne montrerait rien de plus.
            let size = size.filter(|&(w, h)| w < proxy.width && h < proxy.height);
            let mut light = media.clone();
            light.path = proxy.path.to_string_lossy().into_owned();
            if let Ok(frame) = self.inner.frame(&light, t, size) {
                return Ok(frame);
            }
        }
        self.inner.frame(media, t, size)
    }
}
