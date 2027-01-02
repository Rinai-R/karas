//! The files omp and pi keep pictures in, named after what is in them.

use std::path::{Path, PathBuf};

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
    let home = crate::platform::home_dir()?;
    resolve_blob_hash_in(&hash, &home)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
