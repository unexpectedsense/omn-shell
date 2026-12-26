//! The decoded icon of each pinned app.
//!
//! A `.desktop` entry or an SVG read from disk decodes on Rune's image worker: the row's squares
//! are laid out from the geometry alone, so a pending decode paints nothing and the slots never
//! move when it lands. The waker the runtime hands over is what repaints that frame.
//!
//! Decoding is keyed on the list, the drawn peak and the display scale; the same key on the next
//! load reuses the images, so a reload that changes only a colour decodes nothing.
//!
//! The raster is decoded at the peak the magnified square reaches, not at the rest size: an SVG
//! rasterized at rest would be upscaled by `MAX_SCALE * EXPANSION` under the pointer and soften.
//! At rest the same raster is minified, and Rune generates prefiltered mips for exactly that. The
//! raster is capped at [`MAX_RASTER_PX`] device pixels so the list's memory stays bounded.

use rune::{Image, ImageCache, Waker};

use crate::apps::{self, Entry, IconSource};

/// What the current images were decoded for: the list in order and the two decode inputs.
type Key = (Vec<(String, IconSource)>, f32, f32);

/// The decoded image of each app, in the row's order.
#[derive(Default)]
pub(crate) struct Icons {
    /// One entry per app: `None` is an app whose icon did not resolve.
    images: Vec<Option<Image>>,
    /// The [`Key`] the current `images` were decoded for.
    key: Option<Key>,
    /// Keeps the worker and the decoded entries alive while a handle draws them.
    cache: Option<ImageCache>,
}

impl Icons {
    /// Request every app's icon at the `peak` points its square reaches when magnified, times
    /// `scale`, unless the same list was already decoded for that. The images land asynchronously;
    /// the decode wakes `waker`.
    pub(crate) fn load(&mut self, waker: Waker, scale: f32, peak: f32, entries: &[apps::Entry]) {
        let size = decode_size(peak, scale);
        let key = key(entries, size, scale);
        if self.key.as_ref() == Some(&key) {
            return;
        }
        let cache = self.cache.get_or_insert_with(|| ImageCache::new(waker));
        self.images = decode(cache, scale, size, entries);
        self.key = Some(key);
    }

    /// [`Self::load`] with no worker and no wake: decode here, before the frame, for the headless
    /// scenes. A decode that fails leaves its image not ready, so the slot keeps its labelled
    /// glyph; only an app with no icon at all starts from `None`.
    pub(crate) fn load_blocking(&mut self, scale: f32, peak: f32, entries: &[apps::Entry]) {
        let size = decode_size(peak, scale);
        let key = key(entries, size, scale);
        if self.key.as_ref() == Some(&key) {
            return;
        }
        let cache = self
            .cache
            .get_or_insert_with(|| ImageCache::new(std::sync::Arc::new(|| {})));
        let images = decode(cache, scale, size, entries);
        for image in images.iter().flatten() {
            // Block until the worker decodes it. A failure is not an error here: the slot keeps
            // its labelled glyph, which is what a `Missing` icon draws anyway.
            let _decoded = image.wait();
        }
        self.images = images;
        self.key = Some(key);
    }

    /// App `i`'s image, once it exists. Check [`Image::is_ready`] before drawing it.
    pub(crate) fn get(&self, i: usize) -> Option<&Image> {
        self.images.get(i).and_then(Option::as_ref)
    }
}

/// What a reload compares: the list in order and the two decode inputs.
fn key(entries: &[Entry], size: f32, scale: f32) -> Key {
    (
        entries
            .iter()
            .map(|entry| (entry.id.clone(), entry.icon.clone()))
            .collect(),
        size,
        scale,
    )
}

/// The most device pixels one icon raster gets. The default 24 pt icon at 2x decodes at 119 px
/// and a 48 pt one at 2x at 236, so every realistic size is uncapped; the 60-pin cap stays near
/// the list's 20 MB budget instead of growing with an absurd icon size and scale.
const MAX_RASTER_PX: f32 = 256.0;

/// The logical size an icon decodes at: the peak its square reaches, but never more than
/// [`MAX_RASTER_PX`] device pixels. An icon drawn larger than that keeps the capped raster.
fn decode_size(peak: f32, scale: f32) -> f32 {
    peak.min(MAX_RASTER_PX / scale.max(f32::EPSILON))
}

/// One `Image` per app, or `None` for an app whose icon did not resolve.
fn decode(cache: &ImageCache, scale: f32, size: f32, entries: &[Entry]) -> Vec<Option<Image>> {
    entries
        .iter()
        .map(|entry| match &entry.icon {
            IconSource::File(path) => Some(cache.file(path, size, scale)),
            IconSource::Fixture(bytes) => Some(cache.svg(*bytes, size, scale)),
            IconSource::Missing => None,
        })
        .collect()
}
