//! Which session a running omp or Pi is in, going by the file it has open. Its terminal's label
//! may be of an earlier one: nothing renews it if the agent was started without an extension
//! that does.

use std::ffi::OsStr;
use std::mem::size_of;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

// From <sys/proc_info.h>, as far as libc lacks it.
const PROC_PIDFDVNODEPATHINFO: libc::c_int = 2;
/// `struct vnode_fdinfowithpath`, and where in it the path is.
const INFO_SIZE: usize = 1200;
const PATH_AT: usize = 176;

/// The id of the session whose file the process has open. `None` if there is none, as with an
/// agent that opens it only to add to it.
pub(crate) fn of_process(pid: i32) -> Option<String> {
    open_files(pid).find_map(|path| session_of(&path))
}

/// The id in `sessions/<folder>/<time>_<id>.jsonl`. Files of subagents are named otherwise, and one
/// kept elsewhere isn't found by this id.
pub(crate) fn session_of(path: &Path) -> Option<String> {
    let (_, id) = path.file_name()?.to_str()?.strip_suffix(".jsonl")?.rsplit_once('_')?;
    let kept = path.parent()?.parent()?.ends_with("agent/sessions");
    (kept && uuid::Uuid::parse_str(id).is_ok()).then(|| id.to_owned())
}

fn open_files(pid: i32) -> impl Iterator<Item = PathBuf> {
    descriptors(pid)
        .into_iter()
        .filter(|fd| fd.proc_fdtype == libc::PROX_FDTYPE_VNODE as u32)
        .filter_map(move |fd| path_of(pid, fd.proc_fd))
}

/// Empty if the process is gone or someone else's.
fn descriptors(pid: i32) -> Vec<libc::proc_fdinfo> {
    let each = size_of::<libc::proc_fdinfo>();
    let list = |buffer: *mut libc::c_void, size: usize| {
        // SAFETY: the kernel writes at most `size` bytes, which `buffer` has unless it is null.
        let got = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, buffer, size as i32) };
        usize::try_from(got).unwrap_or(0) / each
    };
    let count = list(std::ptr::null_mut(), 0);
    if count == 0 {
        return Vec::new();
    }
    // Room for some opened meanwhile.
    let mut all = Vec::<libc::proc_fdinfo>::with_capacity(count + 32);
    let got = list(all.as_mut_ptr().cast(), all.capacity() * each);
    // SAFETY: the kernel filled in the first `got`, which fit in the capacity.
    unsafe { all.set_len(got) };
    all
}

fn path_of(pid: i32, fd: i32) -> Option<PathBuf> {
    let mut info = [0u8; INFO_SIZE];
    // SAFETY: the kernel writes at most the size of `info`.
    let got = unsafe {
        libc::proc_pidfdinfo(
            pid,
            fd,
            PROC_PIDFDVNODEPATHINFO,
            info.as_mut_ptr().cast(),
            INFO_SIZE as i32,
        )
    };
    // Else it was closed meanwhile.
    if got != INFO_SIZE as i32 {
        return None;
    }
    let path = info[PATH_AT..].split(|&byte| byte == 0).next()?;
    (!path.is_empty()).then(|| PathBuf::from(OsStr::from_bytes(path)))
}
