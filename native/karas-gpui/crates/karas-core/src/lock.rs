//! Locks on files that are held for long, so that only one of several open Karas does something.

use std::fs::{self, File, TryLockError};
use std::io;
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
    use crate::testing::Folder;

    #[test]
    fn a_lock_is_free_once_it_is_dropped_even_if_a_new_process_has_the_file() {
        let dir = Folder::new();
        let path = dir.join("a.lock");
        let lock = Lock::take(&path).unwrap().unwrap();
        assert!(Lock::take(&path).unwrap().is_none());
        // Such a process has a copy like this until it runs its own program.
        let _inherited = lock.0.try_clone().unwrap();
        drop(lock);
        assert!(Lock::take(&path).unwrap().is_some());
    }
}
