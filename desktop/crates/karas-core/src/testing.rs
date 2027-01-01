//! What several tests need.

use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};

/// A folder of a test's own, which goes with it, also when the test fails.
pub(crate) struct Folder(PathBuf);

impl Folder {
    pub fn new() -> Self {
        // A socket's path has room for 103 bytes on macOS, and its folder for temporary files takes 49.
        let name = format!("karas-test-{}", uuid::Uuid::new_v4().simple());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir(&folder).unwrap();
        Self(folder)
    }
}

impl Deref for Folder {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
