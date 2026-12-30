//! Locks on files that are held for long, so that only one of several open Karas does something.

use std::fs::{self, File, Metadata, TryLockError};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// Held until it is dropped.
pub(crate) struct Lock(File);

impl Lock {
    /// The lock at `path`, unless someone else has it.
    pub fn take(path: &Path) -> io::Result<Option<Self>> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let file = File::create(path)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self(file))),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(err)) => Err(err),
        }
    }

    pub fn is_taken(path: &Path) -> bool {
        let Ok(file) = File::open(path) else { return false };
        // Shared, so that two who look at once don't take each other for its holder.
        let looked = file.try_lock_shared();
        if looked.is_ok() {
            drop(Self(file));
        }
        matches!(looked, Err(TryLockError::WouldBlock))
    }

    /// Whether others find this one at `path`, and not a new file.
    pub fn is_at(&self, path: &Path) -> bool {
        let id = |meta: Metadata| (meta.dev(), meta.ino());
        self.0.metadata().ok().map(id).is_some_and(|this| fs::metadata(path).ok().map(id) == Some(this))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // Closing the file isn't enough: a process that is just being started has it open as well.
        if let Err(err) = self.0.unlock() {
            log::warn!("a lock may be held on for a moment: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_is_free_once_it_is_dropped_even_if_a_new_process_has_the_file() {
        let dir = std::env::temp_dir().join(format!("karas-lock-{}", uuid::Uuid::new_v4()));
        let path = dir.join("a.lock");
        assert!(!Lock::is_taken(&path));
        let lock = Lock::take(&path).unwrap().unwrap();
        assert!(Lock::is_taken(&path) && Lock::take(&path).unwrap().is_none());
        // Such a process has a copy like this until it runs its own program.
        let _inherited = lock.0.try_clone().unwrap();
        drop(lock);
        assert!(!Lock::is_taken(&path));
        assert!(Lock::take(&path).unwrap().is_some());
        fs::remove_dir_all(&dir).unwrap();
    }
}
