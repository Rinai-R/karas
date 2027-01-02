//! Hears of changes to files from the kernel of macOS.

use std::ffi::CString;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::Woken;

/// What the event that ends a watch is called.
const STOP: usize = 0;

/// Tells when files change.
pub(crate) struct Queue(OwnedFd);

impl Queue {
    pub fn new() -> io::Result<Self> {
        // SAFETY: takes no arguments; the result is checked before it is owned.
        let queue = Self(unsafe { owned(libc::kqueue())? });
        queue.change(STOP, libc::EVFILT_USER, libc::EV_ADD, 0)?;
        Ok(queue)
    }

    /// Ends the watch: the next wait tells so.
    pub fn stop(&self) -> io::Result<()> {
        self.change(STOP, libc::EVFILT_USER, 0, libc::NOTE_TRIGGER)
    }

    /// The files and their folders, watched for as long as they are held open. A file replaced by
    /// another is a change of its folder, one written in place only its own.
    pub fn open(&self, files: &[PathBuf]) -> io::Result<Vec<OwnedFd>> {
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
    pub fn wait(&self, limit: Option<Duration>) -> io::Result<Woken> {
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
