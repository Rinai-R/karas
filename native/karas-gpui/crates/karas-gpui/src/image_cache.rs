//! Shared in-memory decoded BGRA `Arc<RenderImage>` cache for:
//! - Bot avatar `data:image/...;base64,...` URLs
//! - Local filesystem images referenced in Markdown chat messages (`![alt](path)`)
//! - Embedded PNG assets (e.g. Karas feather icon)

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use gpui::RenderImage;
use image::Frame;
use karas_core::workspace::decode_data_url;
use parking_lot::Mutex;
use smallvec::SmallVec;

#[derive(Clone)]
pub struct CachedImage {
    pub render: Arc<RenderImage>,
    pub width: u32,
    pub height: u32,
}

static CACHE: OnceLock<Mutex<HashMap<String, Option<CachedImage>>>> = OnceLock::new();

fn cache() -> &'static Mutex<HashMap<String, Option<CachedImage>>> {
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Decodes raw PNG/JPEG/WebP/GIF bytes into GPUI's BGRA `RenderImage` (swapping R and B).
pub fn decode_bytes_to_render_image(bytes: &[u8]) -> Option<CachedImage> {
    let img = image::load_from_memory(bytes).ok()?;
    let mut rgba = img.into_rgba8();
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let frame = Frame::new(rgba);
    let render = Arc::new(RenderImage::new(SmallVec::from_elem(frame, 1)));
    Some(CachedImage {
        render,
        width,
        height,
    })
}

/// Returns a cached `CachedImage` for a `data:image/...;base64,...` URL.
pub fn load_data_url_image(data_url: &str) -> Option<CachedImage> {
    if data_url.is_empty() {
        return None;
    }
    let key = format!("data:{}:{}", data_url.len(), &data_url[..data_url.len().min(64)]);
    {
        let guard = cache().lock();
        if let Some(hit) = guard.get(&key) {
            return hit.clone();
        }
    }
    let decoded = decode_data_url(data_url).and_then(|b| decode_bytes_to_render_image(&b));
    let mut guard = cache().lock();
    if guard.len() > 256 {
        guard.clear();
    }
    guard.insert(key, decoded.clone());
    decoded
}

/// Returns a cached `CachedImage` for a local file path (keyed by path + mtime).
pub fn load_local_file_image(path: &Path) -> Option<CachedImage> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let key = format!("file:{}:{}:{}", path.display(), meta.len(), mtime);
    {
        let guard = cache().lock();
        if let Some(hit) = guard.get(&key) {
            return hit.clone();
        }
    }
    let decoded = std::fs::read(path)
        .ok()
        .and_then(|b| decode_bytes_to_render_image(&b));
    let mut guard = cache().lock();
    if guard.len() > 256 {
        guard.clear();
    }
    guard.insert(key, decoded.clone());
    decoded
}
