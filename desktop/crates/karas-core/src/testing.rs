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

/// Makes `link` lead to `target`, which has to be there.
pub(crate) fn link(target: impl AsRef<Path>, link: impl AsRef<Path>) {
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    let made = match target.as_ref().is_dir() {
        true => std::os::windows::fs::symlink_dir(target, link),
        false => std::os::windows::fs::symlink_file(target, link),
    };
    made.unwrap();
}

/// Fails if others can read the file. Windows has no rights of its own for it, only for its folder.
pub(crate) fn assert_private(file: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(file).unwrap().permissions().mode() & 0o777, 0o600, "{}", file.display());
    }
    #[cfg(windows)]
    assert!(file.is_file(), "{}", file.display());
}
