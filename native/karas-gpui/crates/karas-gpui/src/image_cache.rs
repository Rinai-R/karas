//! Shared in-memory decoded BGRA `Arc<RenderImage>` cache for:
//! - Bot avatar `data:image/...;base64,...` URLs
//! - Local filesystem images referenced in Markdown chat messages (`![alt](path)`)
//! - Content-addressed `blob:sha256:<hex>` agent blobs (`~/.omp/agent/blobs`, `~/.pi/agent/blobs`)
//! - Embedded PNG assets (e.g. Karas feather icon)

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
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
static PATH_TTL_CACHE: OnceLock<Mutex<HashMap<PathBuf, (Instant, Option<CachedImage>)>>> =
    OnceLock::new();

fn cache() -> &'static Mutex<HashMap<String, Option<CachedImage>>> {
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn path_ttl_cache() -> &'static Mutex<HashMap<PathBuf, (Instant, Option<CachedImage>)>> {
    PATH_TTL_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}
/// Decodes raw PNG/JPEG/WebP/GIF bytes into GPUI's BGRA `RenderImage` (swapping R and B).
pub fn decode_bytes_to_render_image(bytes: &[u8]) -> Option<CachedImage> {
    to_render_image(image::load_from_memory(bytes).ok()?.into_rgba8())
}

fn to_render_image(mut rgba: image::RgbaImage) -> Option<CachedImage> {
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

/// A square picture bundled with the app, `side` pixels wide and known by `name`.
pub fn load_square(name: &str, bytes: &[u8], side: u32) -> Option<CachedImage> {
    let key = format!("{name}@{side}");
    if let Some(hit) = cache().lock().get(&key) {
        return hit.clone();
    }
    let scaled = image::load_from_memory(bytes).ok().map(|picture| {
        picture.resize_exact(side, side, image::imageops::FilterType::Triangle).into_rgba8()
    });
    let scaled = scaled.and_then(to_render_image);
    cache().lock().insert(key, scaled.clone());
    scaled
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

/// Returns a cached `CachedImage` for a local file path (5s path TTL + mtime cache so render
/// frames never invoke `std::fs::metadata` per frame).
pub fn load_local_file_image(path: &Path) -> Option<CachedImage> {
    let now = Instant::now();
    {
        let guard = path_ttl_cache().lock();
        if let Some((at, hit)) = guard.get(path)
            && now.duration_since(*at) < Duration::from_secs(5)
        {
            return hit.clone();
        }
    }
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(_) => {
            let mut guard = path_ttl_cache().lock();
            if guard.len() > 256 {
                guard.clear();
            }
            guard.insert(path.to_path_buf(), (now, None));
            return None;
        }
    };
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let key = format!("file:{}:{}:{}", path.display(), meta.len(), mtime);
    let result = {
        let cached_hit = {
            let guard = cache().lock();
            guard.get(&key).cloned()
        };
        if let Some(hit) = cached_hit {
            hit
        } else {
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
    };
    let mut pguard = path_ttl_cache().lock();
    if pguard.len() > 256 {
        pguard.clear();
    }
    pguard.insert(path.to_path_buf(), (now, result.clone()));
    result
}

const BLOB_DIRS: &[&str] = &[".omp/agent/blobs", ".pi/agent/blobs"];
const BLOB_EXTENSIONS: &[&str] = &["", ".png", ".webp", ".jpg", ".jpeg", ".gif"];

fn parse_blob_sha256(blob_ref: &str) -> Option<String> {
    let hash = blob_ref.strip_prefix("blob:sha256:")?;
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(hash.to_ascii_lowercase())
}

fn resolve_blob_hash_in(hash: &str, home: &Path) -> Option<PathBuf> {
    for rel_dir in BLOB_DIRS {
        let dir = home.join(rel_dir);
        for ext in BLOB_EXTENSIONS {
            let candidate = dir.join(format!("{hash}{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Resolves a `blob:sha256:<64-hex>` reference to the first existing file under
/// `~/.omp/agent/blobs/` or `~/.pi/agent/blobs/` (checking bare hash, then
/// `.png`, `.webp`, `.jpg`, `.jpeg`, `.gif`).
pub fn resolve_blob_path(blob_ref: &str) -> Option<PathBuf> {
    let hash = parse_blob_sha256(blob_ref)?;
    let home = dirs::home_dir()?;
    resolve_blob_hash_in(&hash, &home)
}

/// Loads a cached image from any supported reference:
/// - `data:image/...;base64,...` data URL
/// - `blob:sha256:<64-hex>` agent blob reference
/// - `~/...` home-relative path, absolute path, or path relative to `cwd`
pub fn load_any_image_ref(img_ref: &str, cwd: &str) -> Option<CachedImage> {
    let trimmed = img_ref.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("data:image/") {
        return load_data_url_image(trimmed);
    }
    if trimmed.starts_with("blob:sha256:") {
        return resolve_blob_path(trimmed).and_then(|p| load_local_file_image(&p));
    }
    let path = if let Some(rest) = trimmed.strip_prefix("~/") {
        dirs::home_dir()?.join(rest)
    } else {
        let p = Path::new(trimmed);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            Path::new(cwd).join(p)
        }
    };
    load_local_file_image(&path)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use base64::Engine as _;
    use image::{ImageFormat, Rgba, RgbaImage};

    use super::*;

    fn encode_test_image(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
        let img = RgbaImage::from_pixel(width, height, Rgba([220, 80, 40, 255]));
        let mut bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut bytes), format)
            .expect("encode test image");
        bytes
    }

    #[test]
    fn decode_bytes_to_render_image_decodes_png_and_webp() {
        let png_bytes = encode_test_image(12, 8, ImageFormat::Png);
        let png = decode_bytes_to_render_image(&png_bytes).expect("decode PNG");
        assert_eq!(png.width, 12);
        assert_eq!(png.height, 8);

        let webp_bytes = encode_test_image(16, 10, ImageFormat::WebP);
        let webp = decode_bytes_to_render_image(&webp_bytes).expect("decode WebP");
        assert_eq!(webp.width, 16);
        assert_eq!(webp.height, 10);

        assert!(decode_bytes_to_render_image(b"not an image").is_none());
    }

    #[test]
    fn resolve_blob_path_rejects_malformed_hashes() {
        assert_eq!(resolve_blob_path("blob:sha256:../../etc/passwd"), None);
        assert_eq!(resolve_blob_path("blob:sha256:deadbeef"), None);
        assert_eq!(resolve_blob_path("blob:sha256:"), None);
        assert_eq!(resolve_blob_path("not-a-blob"), None);

        let non_hex_64 = format!("blob:sha256:{}", "g".repeat(64));
        assert_eq!(resolve_blob_path(&non_hex_64), None);

        let too_long_65 = format!("blob:sha256:{}", "a".repeat(65));
        assert_eq!(resolve_blob_path(&too_long_65), None);

        let traversal_64 = format!("blob:sha256:../{}", "a".repeat(61));
        assert_eq!(resolve_blob_path(&traversal_64), None);
    }

    #[test]
    fn resolve_blob_hash_in_respects_search_order() {
        let root = std::env::temp_dir().join(format!("karas-blob-test-{}", uuid::Uuid::new_v4()));
        let omp_dir = root.join(".omp/agent/blobs");
        let pi_dir = root.join(".pi/agent/blobs");
        std::fs::create_dir_all(&omp_dir).expect("create omp blobs dir");
        std::fs::create_dir_all(&pi_dir).expect("create pi blobs dir");

        let hash = "a".repeat(64);
        let pi_png = pi_dir.join(format!("{hash}.png"));
        std::fs::write(&pi_png, b"pi-png").expect("write pi png");
        assert_eq!(resolve_blob_hash_in(&hash, &root), Some(pi_png.clone()));

        let omp_webp = omp_dir.join(format!("{hash}.webp"));
        std::fs::write(&omp_webp, b"omp-webp").expect("write omp webp");
        assert_eq!(resolve_blob_hash_in(&hash, &root), Some(omp_webp.clone()));

        let omp_bare = omp_dir.join(&hash);
        std::fs::write(&omp_bare, b"omp-bare").expect("write omp bare");
        assert_eq!(resolve_blob_hash_in(&hash, &root), Some(omp_bare));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn load_any_image_ref_handles_data_url_and_paths() {
        let png_bytes = encode_test_image(6, 4, ImageFormat::Png);
        let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
        let data_url = format!("  data:image/png;base64,{b64}  ");
        let from_data = load_any_image_ref(&data_url, "").expect("load data URL");
        assert_eq!((from_data.width, from_data.height), (6, 4));

        let dir = std::env::temp_dir().join(format!("karas-img-ref-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let file = dir.join("sample.png");
        std::fs::write(&file, &png_bytes).expect("write temp png");

        let from_abs =
            load_any_image_ref(&file.to_string_lossy(), "").expect("load absolute path");
        assert_eq!((from_abs.width, from_abs.height), (6, 4));

        let from_rel =
            load_any_image_ref("sample.png", &dir.to_string_lossy()).expect("load relative path");
        assert_eq!((from_rel.width, from_rel.height), (6, 4));

        assert!(load_any_image_ref("   ", "").is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
