//! Tells when files change, without looking at them over and over.

use std::ffi::CString;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};

/// How long what can't be watched right now, such as a missing folder, is left alone.
const RETRY: Duration = Duration::from_secs(5);

/// Files being watched, for as long as this is kept.
pub struct Watch(Arc<Queue>);

impl Drop for Watch {
    fn drop(&mut self) {
        if let Err(err) = self.0.change(STOP, libc::EVFILT_USER, 0, libc::NOTE_TRIGGER) {
            log::warn!("a file watch goes on: {err}");
        }
    }
}

/// Calls `changed` whenever one of `files` may have changed, on a thread of its own. They needn't
/// exist, but the folders they are in should. Changes less than `settle` apart are taken together:
/// editors save in several steps.
pub fn watch(
    files: Vec<PathBuf>,
    settle: Duration,
    mut changed: impl FnMut() + Send + 'static,
) -> Result<Watch> {
    let queue = Arc::new(Queue::new().context("can't watch files")?);
    let watch = Watch(queue.clone());
    std::thread::Builder::new()
        .name("file-watch".into())
        .spawn(move || {
            loop {
                let open = queue.open(&files);
                // Also right after the start: a change before that went unnoticed.
                changed();
                let retry = open.as_ref().err().map(|err| {
                    log::warn!("can't watch {files:?}: {err}");
                    RETRY
                });
                match queue.wait(retry) {
                    Ok(Woken::Stopped) => return,
                    Ok(Woken::Changed) => {}
                    Err(err) => return log::error!("{files:?} are no longer watched: {err}"),
                }
                std::thread::sleep(settle);
            }
        })
        .context("failed to start the thread that watches files")?;
    Ok(watch)
}

/// What the event that ends a watch is called.
const STOP: usize = 0;

enum Woken {
    Changed,
    Stopped,
}

struct Queue(OwnedFd);

impl Queue {
    fn new() -> io::Result<Self> {
        // SAFETY: takes no arguments; the result is checked before it is owned.
        let queue = Self(unsafe { owned(libc::kqueue())? });
        queue.change(STOP, libc::EVFILT_USER, libc::EV_ADD, 0)?;
        Ok(queue)
    }

    /// The files and their folders, watched for as long as they are held open. A file replaced by
    /// another is a change of its folder, one written in place only its own.
    fn open(&self, files: &[PathBuf]) -> io::Result<Vec<OwnedFd>> {
        let mut folders: Vec<&Path> = files.iter().filter_map(|f| f.parent()).collect();
        folders.sort();
        folders.dedup();
        let mut open = Vec::new();
        for folder in folders {
            open.push(self.add(folder)?);
        }
        for file in files {
            match self.add(file) {
                Ok(fd) => open.push(fd),
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => return Err(err),
            }
            // Where a link leads, the file may be replaced as well.
            if let Ok(target) = file.canonicalize()
                && let Some(folder) = target.parent()
            {
                open.push(self.add(folder)?);
            }
        }
        Ok(open)
    }

    fn add(&self, path: &Path) -> io::Result<OwnedFd> {
        let path = CString::new(path.as_os_str().as_bytes())?;
        // SAFETY: the path ends in a zero byte, and the descriptor is checked before it is owned.
        let fd = unsafe { owned(libc::open(path.as_ptr(), libc::O_EVTONLY | libc::O_CLOEXEC))? };
        let kinds = libc::NOTE_WRITE | libc::NOTE_EXTEND | libc::NOTE_DELETE | libc::NOTE_RENAME
            | libc::NOTE_ATTRIB;
        let flags = libc::EV_ADD | libc::EV_CLEAR;
        self.change(fd.as_raw_fd() as usize, libc::EVFILT_VNODE, flags, kinds)?;
        Ok(fd)
    }

    fn change(&self, ident: usize, filter: i16, flags: u16, fflags: u32) -> io::Result<()> {
        let change =
            libc::kevent { ident, filter, flags, fflags, data: 0, udata: std::ptr::null_mut() };
        // SAFETY: one change is read, and no events are asked for.
        let done = unsafe {
            libc::kevent(self.0.as_raw_fd(), &change, 1, std::ptr::null_mut(), 0, std::ptr::null())
        };
        if done < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    /// Blocks until something changes, the watch ends, or `limit` has passed.
    fn wait(&self, limit: Option<Duration>) -> io::Result<Woken> {
        let limit = limit.map(|limit| libc::timespec {
            tv_sec: limit.as_secs() as libc::time_t,
            tv_nsec: limit.subsec_nanos().into(),
        });
        let limit = limit.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
        // SAFETY: zeroed is a valid kevent, there is room for the one asked for, and `limit` is
        // null or outlives the call.
        let (got, event) = unsafe {
            let mut event: libc::kevent = std::mem::zeroed();
            let queue = self.0.as_raw_fd();
            (libc::kevent(queue, std::ptr::null(), 0, &mut event, 1, limit), event)
        };
        if got < 0 {
            let err = io::Error::last_os_error();
            return if err.kind() == io::ErrorKind::Interrupted { Ok(Woken::Changed) } else { Err(err) };
        }
        let stopped = got > 0 && event.filter == libc::EVFILT_USER;
        Ok(if stopped { Woken::Stopped } else { Woken::Changed })
    }
}

/// # Safety
/// `fd` is a new descriptor nobody else owns, or negative after a failed call.
unsafe fn owned(fd: i32) -> io::Result<OwnedFd> {
    if fd < 0 { Err(io::Error::last_os_error()) } else { Ok(unsafe { OwnedFd::from_raw_fd(fd) }) }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn every_way_of_saving_is_noticed() {
        let dir = std::env::temp_dir().join(format!("karas-watch-{}", uuid::Uuid::new_v4()));
        let (there, elsewhere) = (dir.join("config"), dir.join("dotfiles"));
        fs::create_dir_all(&there).unwrap();
        fs::create_dir_all(&elsewhere).unwrap();
        let (plain, linked) = (there.join("a.json"), there.join("b.json"));
        let target = elsewhere.join("b.json");
        fs::write(&target, "0").unwrap();
        std::os::unix::fs::symlink(&target, &linked).unwrap();

        let (tx, rx) = mpsc::channel();
        let files = [plain.clone(), linked.clone()];
        let read = move || files.each_ref().map(|f| fs::read_to_string(f).unwrap_or_default());
        let settle = Duration::from_millis(20);
        let watch = watch(vec![plain.clone(), linked], settle, move || {
            let _ = tx.send(read());
        });
        let sees = |a: &str, b: &str| {
            while rx.recv_timeout(Duration::from_secs(5)).expect("a change") != [a, b] {}
        };
        let replace = |file: &Path, text: &str| {
            fs::write(dir.join("new"), text).unwrap();
            fs::rename(dir.join("new"), file).unwrap();
        };
        sees("", "0");
        fs::write(&plain, "1").unwrap();
        sees("1", "0");
        fs::write(&plain, "2").unwrap();
        sees("2", "0");
        replace(&plain, "3");
        sees("3", "0");
        fs::write(&plain, "4").unwrap();
        sees("4", "0");
        fs::write(&target, "5").unwrap();
        sees("4", "5");
        replace(&target, "6");
        sees("4", "6");
        fs::remove_file(&plain).unwrap();
        sees("", "6");

        // Its thread ends with it, though nothing changes anymore.
        drop(watch);
        let ended = || loop {
            match rx.recv_timeout(Duration::from_secs(5)) {
                Ok(_) => {}
                Err(err) => return err,
            }
        };
        assert_eq!(ended(), mpsc::RecvTimeoutError::Disconnected);
        fs::remove_dir_all(&dir).unwrap();
    }
}
