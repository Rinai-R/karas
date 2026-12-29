//! Tells when files change, without looking at them over and over.

use std::ffi::CString;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};

/// How long what can't be watched right now, such as a missing folder, is left alone.
const RETRY: Duration = Duration::from_secs(5);
/// Editors save in several steps; these are taken together.
const SETTLE: Duration = Duration::from_millis(30);

/// Calls `changed` whenever one of `files` may have changed, on a thread of its own, until it
/// returns false. They needn't exist, but the folders they are in should.
pub fn watch(files: Vec<PathBuf>, mut changed: impl FnMut() -> bool + Send + 'static) -> Result<()> {
    std::thread::Builder::new()
        .name("file-watch".into())
        .spawn(move || {
            loop {
                let watched = Watched::new(&files);
                // Also right after the start: a change before that went unnoticed.
                if !changed() {
                    return;
                }
                if let Err(err) = watched.and_then(|w| w.wait()) {
                    eprintln!("[karas] can't watch {files:?}: {err}");
                    std::thread::sleep(RETRY);
                }
                std::thread::sleep(SETTLE);
            }
        })
        .context("failed to start the thread that watches files")?;
    Ok(())
}

/// The files and their folders, held open for as long as they are watched. A file replaced by
/// another is a change of its folder, one written in place only its own.
struct Watched {
    queue: OwnedFd,
    _open: Vec<OwnedFd>,
}

impl Watched {
    fn new(files: &[PathBuf]) -> io::Result<Self> {
        // SAFETY: takes no arguments; the result is checked before it is owned.
        let queue = unsafe { owned(libc::kqueue())? };
        let mut folders: Vec<&Path> = files.iter().filter_map(|f| f.parent()).collect();
        folders.sort();
        folders.dedup();
        let mut open = Vec::new();
        for folder in folders {
            open.push(add(&queue, folder)?);
        }
        for file in files {
            match add(&queue, file) {
                Ok(fd) => open.push(fd),
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => return Err(err),
            }
            // Where a link leads, the file may be replaced as well.
            if let Ok(target) = file.canonicalize()
                && let Some(folder) = target.parent()
            {
                open.push(add(&queue, folder)?);
            }
        }
        Ok(Self { queue, _open: open })
    }

    /// Blocks until something changes.
    fn wait(&self) -> io::Result<()> {
        // SAFETY: zeroed is a valid kevent, and there is room for the one asked for.
        let got = unsafe {
            let mut event: libc::kevent = std::mem::zeroed();
            libc::kevent(self.queue.as_raw_fd(), std::ptr::null(), 0, &mut event, 1, std::ptr::null())
        };
        match got {
            0.. => Ok(()),
            _ => match io::Error::last_os_error() {
                err if err.kind() == io::ErrorKind::Interrupted => Ok(()),
                err => Err(err),
            },
        }
    }
}

fn add(queue: &OwnedFd, path: &Path) -> io::Result<OwnedFd> {
    let path = CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: the path ends in a zero byte, and the descriptor is checked before it is owned.
    let fd = unsafe { owned(libc::open(path.as_ptr(), libc::O_EVTONLY | libc::O_CLOEXEC))? };
    let change = libc::kevent {
        ident: fd.as_raw_fd() as usize,
        filter: libc::EVFILT_VNODE,
        flags: libc::EV_ADD | libc::EV_CLEAR,
        fflags: libc::NOTE_WRITE | libc::NOTE_EXTEND | libc::NOTE_DELETE | libc::NOTE_RENAME
            | libc::NOTE_ATTRIB,
        data: 0,
        udata: std::ptr::null_mut(),
    };
    // SAFETY: one change is read, and no events are asked for.
    let added = unsafe {
        libc::kevent(queue.as_raw_fd(), &change, 1, std::ptr::null_mut(), 0, std::ptr::null())
    };
    if added < 0 { Err(io::Error::last_os_error()) } else { Ok(fd) }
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
        watch(vec![plain.clone(), linked], move || tx.send(read()).is_ok()).unwrap();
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
        drop(rx);
        fs::remove_dir_all(&dir).unwrap();
    }
}
