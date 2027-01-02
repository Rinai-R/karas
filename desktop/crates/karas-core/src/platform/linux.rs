//! What only Linux does this way. What is known of other processes is read from `/proc`.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::Listener;

pub(crate) const LOGIN_SHELL: &str = "/bin/sh";
/// How the names of networks begin that virtual machines and containers are in.
pub(crate) const BRIDGES: &[&str] = &["docker", "br-", "virbr", "veth", "lxc", "podman", "cni"];

/// What downloads are fetched with, which the system has.
pub(crate) const CURL: &str = "curl";

/// Where the core of this session listens. `state` is where it would without a folder for sockets.
pub(crate) fn core_socket(session: &str, state: Option<PathBuf>) -> Option<PathBuf> {
    let given = std::env::var_os("XDG_RUNTIME_DIR").filter(|dir| !dir.is_empty()).map(PathBuf::from);
    // SAFETY: it has no conditions and never fails.
    let usual = || PathBuf::from(format!("/run/user/{}", unsafe { libc::getuid() }));
    let run = given.or_else(|| Some(usual()).filter(|dir| dir.is_dir()));
    let folder = match run {
        Some(run) => run.join("herdr-core"),
        None => state?.join("herdr-core").join(session),
    };
    Some(folder.join(format!("{session}.sock")))
}

/// The folder of the core that listens there, with the files that were put beside its sessions. It is
/// the socket's own, unless that is in the folder for sockets.
pub(crate) fn core_folder(socket: &Path, state: Option<PathBuf>) -> Option<PathBuf> {
    let session = socket.file_stem()?.to_str()?;
    if core_socket(session, None).as_deref() == Some(socket) {
        return Some(state?.join("herdr-core").join(session));
    }
    socket.parent().map(Path::to_path_buf)
}

/// Notes when a file was written as finely as the clock goes. By itself Linux only does so every few
/// milliseconds, and two changes in a row would look like one.
pub(crate) fn date_finely(file: &Path) -> io::Result<()> {
    fs::File::options().write(true).open(file)?.set_modified(std::time::SystemTime::now())
}

/// The files a process has open, `None` if the system doesn't tell.
pub(crate) fn open_files(pid: i32) -> Option<impl Iterator<Item = PathBuf>> {
    Some(links_in(format!("/proc/{pid}/fd").as_ref()))
}

fn links_in(dir: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|entry| fs::read_link(entry.path()).ok())
}

/// The programs of this user that wait for connections.
pub(crate) fn listeners() -> io::Result<Vec<Listener>> {
    let mut ports = HashMap::new();
    for table in ["/proc/net/tcp", "/proc/net/tcp6"] {
        // There is none of IPv6 if that is off.
        ports.extend(listening(&fs::read_to_string(table).unwrap_or_default()));
    }
    let mut found = Vec::new();
    for entry in fs::read_dir("/proc")?.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|name| name.parse().ok()) else { continue };
        let mut own: Vec<u16> = links_in(&entry.path().join("fd"))
            .filter_map(|link| {
                let socket = link.to_str()?.strip_prefix("socket:[")?.strip_suffix(']')?.parse().ok()?;
                ports.get::<u64>(&socket).copied()
            })
            .collect();
        own.sort_unstable();
        own.dedup();
        if own.is_empty() {
            continue;
        }
        let program = fs::read_to_string(entry.path().join("comm")).unwrap_or_default();
        let program = program.trim_end();
        found.extend(own.into_iter().map(|port| Listener { pid, program: program.to_string(), port }));
    }
    Ok(found)
}

/// The sockets in such a table that wait for connections, and their ports.
fn listening(table: &str) -> impl Iterator<Item = (u64, u16)> {
    const LISTEN: &str = "0A";
    table.lines().skip(1).filter_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let (local, state, socket) = (fields.get(1)?, fields.get(3)?, fields.get(9)?);
        let port = u16::from_str_radix(local.rsplit_once(':')?.1, 16).ok()?;
        (*state == LISTEN).then_some((socket.parse().ok()?, port))
    })
}

/// The folders these processes are in, as far as that can be told.
pub(crate) fn folders_of(pids: &[i32]) -> io::Result<Vec<(i32, PathBuf)>> {
    let of = |pid: &i32| Some((*pid, fs::read_link(format!("/proc/{pid}/cwd")).ok()?));
    Ok(pids.iter().filter_map(of).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sockets_that_wait_are_taken_from_the_table() {
        let table = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
             0: 0100007F:1435 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 51 1\n\
             1: 0100007F:1436 0100007F:9C40 01 00000000:00000000 00:00000000 00000000  1000        0 52 1\n";
        assert_eq!(listening(table).collect::<Vec<_>>(), [(51, 5173)]);
    }
}
