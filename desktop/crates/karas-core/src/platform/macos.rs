//! What only macOS does this way.

use std::ffi::OsStr;
use std::io;
use std::mem::size_of;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::Listener;

pub(crate) const LOGIN_SHELL: &str = "/bin/zsh";
/// How the names of networks begin that virtual machines and containers are in.
pub(crate) const BRIDGES: &[&str] = &["bridge"];

/// What downloads are fetched with, which the system has.
pub(crate) const CURL: &str = "/usr/bin/curl";

/// Where the core of this session listens, in the folder with the state of programs.
pub(crate) fn core_socket(session: &str, state: Option<PathBuf>) -> Option<PathBuf> {
    Some(state?.join("herdr-core").join(session).join(format!("{session}.sock")))
}

/// The folder of the core that listens there, with the files that were put beside its sessions.
pub(crate) fn core_folder(socket: &Path, _state: Option<PathBuf>) -> Option<PathBuf> {
    socket.parent().map(Path::to_path_buf)
}

/// Notes when a file was written as finely as the clock goes, as macOS does by itself.
pub(crate) fn date_finely(_: &Path) -> io::Result<()> {
    Ok(())
}

// From <sys/proc_info.h>, as far as libc lacks it.
const PROC_PIDFDVNODEPATHINFO: libc::c_int = 2;
/// `struct vnode_fdinfowithpath`, and where in it the path is.
const INFO_SIZE: usize = 1200;
const PATH_AT: usize = 176;

/// The files a process has open, `None` if the system doesn't tell.
pub(crate) fn open_files(pid: i32) -> Option<impl Iterator<Item = PathBuf>> {
    let files = descriptors(pid)
        .into_iter()
        .filter(|fd| fd.proc_fdtype == libc::PROX_FDTYPE_VNODE as u32)
        .filter_map(move |fd| path_of_file(pid, fd.proc_fd));
    Some(files)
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

fn path_of_file(pid: i32, fd: i32) -> Option<PathBuf> {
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

/// All processes, a line each with its id, its parent's, how long it has run, the share of a
/// processor it takes and its command line.
pub(crate) fn processes() -> io::Result<String> {
    let out = Command::new("/bin/ps").args(["-axo", "pid=,ppid=,etime=,pcpu=,command="]).output()?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// All processes, each with its parent.
pub(crate) fn parents() -> io::Result<Vec<(i32, i32)>> {
    let out = Command::new("/bin/ps").args(["-axo", "pid=,ppid="]).output()?;
    let pair = |line: &str| {
        let (pid, parent) = line.trim().split_once(char::is_whitespace)?;
        Some((pid.parse().ok()?, parent.trim().parse().ok()?))
    };
    Ok(String::from_utf8_lossy(&out.stdout).lines().filter_map(pair).collect())
}

/// How long a process has run, as `ps` writes it.
pub(crate) fn age_of(pid: &str) -> Option<String> {
    let out = Command::new("/bin/ps").args(["-o", "etime=", "-p", pid]).output().ok()?;
    String::from_utf8(out.stdout).ok()
}

/// The programs of this user that wait for connections.
pub(crate) fn listeners() -> io::Result<Vec<Listener>> {
    let mut lsof = Command::new("/usr/sbin/lsof");
    let out = lsof.args(["-nP", "-w", "+c0", "-iTCP", "-sTCP:LISTEN", "-Fpcn"]).output()?;
    // It ends with an error if there are none.
    Ok(read(&String::from_utf8_lossy(&out.stdout)))
}

fn read(text: &str) -> Vec<Listener> {
    let (mut pid, mut program) = (0, String::new());
    let mut found: Vec<Listener> = Vec::new();
    for line in text.lines().filter(|line| line.is_char_boundary(1)) {
        match line.split_at(1) {
            ("p", value) => pid = value.parse().unwrap_or(0),
            // Characters such as spaces are written as `\x20`.
            ("c", value) => program = value.replace("\\x20", " "),
            ("n", value) => {
                let port = value.rsplit_once(':').and_then(|(_, port)| port.parse().ok());
                let Some(port) = port else { continue };
                let new = Listener { pid, program: program.clone(), port };
                if !found.contains(&new) {
                    found.push(new);
                }
            }
            _ => {}
        }
    }
    found
}

/// The folders these processes are in, as far as that can be told.
pub(crate) fn folders_of(pids: &[i32]) -> io::Result<Vec<(i32, PathBuf)>> {
    let pids: Vec<String> = pids.iter().map(i32::to_string).collect();
    let out = Command::new("/usr/sbin/lsof")
        .args(["-nP", "-w", "-a", "-d", "cwd", "-p", &pids.join(","), "-Fpn"])
        .output()?;
    let mut pid = 0;
    let mut found = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(value) = line.strip_prefix('p') {
            pid = value.parse().unwrap_or(0);
        } else if let Some(at) = line.strip_prefix('n') {
            found.push((pid, PathBuf::from(at)));
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_listens_is_read_with_its_program() {
        let text = "p12\ncnode\nf20\nn127.0.0.1:5173\nf21\nn[::1]:5173\nf22\nn*:24678\np9\ncKaras\\x20Dev\nf3\nn*:47821\n";
        let of = |pid, program: &str, port| Listener { pid, program: program.into(), port };
        assert_eq!(read(text), [of(12, "node", 5173), of(12, "node", 24678), of(9, "Karas Dev", 47821)]);
    }
}
