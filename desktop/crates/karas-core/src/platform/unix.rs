//! What macOS and Linux have in common.

use std::ffi::{CStr, OsStr};
use std::fs::{self, DirBuilder, File, Metadata, OpenOptions, Permissions};
use std::io;
use std::net::Ipv4Addr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

/// A connection to herdr-core.
pub type Stream = std::os::unix::net::UnixStream;
pub(crate) type CoreListener = std::os::unix::net::UnixListener;

/// Where the window of the Karas with these settings is reached.
pub(crate) fn window_socket(settings: &Path) -> PathBuf {
    settings.join("window.sock")
}

/// The user's folder.
pub fn home_dir() -> Option<PathBuf> {
    dirs::home_dir()
}

/// The folder in which programs keep their state, unless the user said where.
pub(crate) fn state_dir() -> Option<PathBuf> {
    home_dir().map(|home| home.join(".local/state"))
}

/// Whether there is something to connect to.
pub(crate) fn is_listening(socket: &Path) -> bool {
    fs::symlink_metadata(socket).is_ok()
}

/// Where a test's core can listen that has this folder.
#[cfg(test)]
pub(crate) fn socket_in(folder: &Path) -> PathBuf {
    folder.join("s")
}

/// Where programs are besides the `PATH`, which an app opened from the desktop may not have.
pub(crate) const PROGRAM_DIRS: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"];

/// Where herdr-core's installer puts it, if that isn't one of the usual folders.
pub(crate) fn core_dir() -> Option<PathBuf> {
    None
}

/// A program to run in the background.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    Command::new(program)
}

/// Whether this file is a program.
pub fn is_program(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// The program of this name in a folder.
pub(crate) fn program_in(dir: &Path, name: &str) -> Option<PathBuf> {
    Some(dir.join(name)).filter(|path| is_program(path))
}

/// The program that agents and scripts run for Karas's commands.
pub(crate) fn own_program() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    // What is in an AppImage is only there while it runs.
    let image = |name| std::env::var_os(name).filter(|path| !path.is_empty());
    match (image("APPDIR"), image("APPIMAGE")) {
        (Some(inside), Some(image)) if exe.starts_with(inside) => Ok(image.into()),
        _ => Ok(exe),
    }
}

/// The command that starts a core with what the login shell sets up. An app opened from the desktop
/// has no `PATH` to the user's agents, and the core hands its environment to every terminal.
pub(crate) fn core_start(bin: &Path) -> Option<Command> {
    let shell = std::env::var("SHELL").ok().filter(|shell| shell.starts_with('/'));
    let quoted = bin.to_string_lossy().replace('\'', r"'\''");
    let mut login = Command::new(shell.as_deref().unwrap_or(super::LOGIN_SHELL));
    login.args(["-ilc", &format!("exec '{quoted}' server start")]);
    Some(login)
}

/// The command that runs herdr-core's own installer.
pub(crate) fn core_installer(releases: &str) -> Command {
    let mut installer = Command::new("/bin/sh");
    installer.args([
        "-c",
        r#"script=$(curl -fsSL "$1/core/install.sh") && printf '%s\n' "$script" | sh"#,
        "sh",
        releases,
    ]);
    installer
}

/// Has the command run by itself. An interactive shell in the background of a terminal is stopped
/// as it reaches for it, so this gives it a session without one.
pub(crate) fn set_apart(command: &mut Command) {
    // SAFETY: setsid is async-signal-safe.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
}

/// Ends a process that was [`set_apart`], with all it started.
pub(crate) fn end_all(child: &mut Child) {
    // SAFETY: the child leads this process group and hasn't been waited for.
    unsafe { libc::killpg(child.id() as libc::pid_t, libc::SIGKILL) };
}

/// Whether there is no such process anymore.
pub(crate) fn has_ended(pid: i32) -> bool {
    // SAFETY: signal 0 only asks whether the process is there.
    pid > 0
        && unsafe { libc::kill(pid, 0) } != 0
        && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

/// Makes a folder that only this user can enter.
pub(crate) fn create_private_dir(dir: &Path) -> io::Result<()> {
    DirBuilder::new().mode(0o700).create(dir)
}

/// The same with the folders above it, unless it is there.
pub(crate) fn create_private_dir_all(dir: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)
}

/// Keeps others out of a folder that is there.
pub(crate) fn keep_private(dir: &Path) -> io::Result<()> {
    fs::set_permissions(dir, Permissions::from_mode(0o700))
}

/// Keeps others from reading a file.
pub(crate) fn keep_file_private(file: &Path) -> io::Result<()> {
    fs::set_permissions(file, Permissions::from_mode(0o600))
}

/// How to open a file so that only this user can read it, if that makes it.
pub(crate) fn private_file() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.mode(0o600);
    options
}

/// What tells a file from another that took its name.
pub(crate) fn file_id(_: &File, about: &Metadata) -> io::Result<u64> {
    Ok(about.ino())
}

/// What a file takes up on the disk.
pub(crate) fn size_on_disk(about: &Metadata) -> u64 {
    about.blocks() * 512
}

/// The path that git prints as these bytes.
pub(crate) fn path_of(bytes: &[u8]) -> PathBuf {
    PathBuf::from(OsStr::from_bytes(bytes))
}

/// The addresses of this computer in its networks.
pub(crate) fn own_addresses() -> Vec<Ipv4Addr> {
    let mut found = Vec::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: on success `list` is a linked list that stays valid until `freeifaddrs`, and an
    // address of the family AF_INET is a `sockaddr_in`.
    unsafe {
        if libc::getifaddrs(&mut list) != 0 {
            log::warn!("this computer's addresses aren't known: {}", io::Error::last_os_error());
            return found;
        }
        let mut at = list;
        while let Some(entry) = at.as_ref() {
            at = entry.ifa_next;
            let up = entry.ifa_flags & libc::IFF_UP as u32 != 0;
            // Networks of virtual machines and containers lead no phone here.
            let name = CStr::from_ptr(entry.ifa_name).to_bytes();
            let bridge = super::BRIDGES.iter().any(|bridge| name.starts_with(bridge.as_bytes()));
            if !up || bridge || entry.ifa_addr.is_null() {
                continue;
            }
            if i32::from((*entry.ifa_addr).sa_family) == libc::AF_INET {
                let address = &*entry.ifa_addr.cast::<libc::sockaddr_in>();
                found.push(Ipv4Addr::from(u32::from_be(address.sin_addr.s_addr)));
            }
        }
        libc::freeifaddrs(list);
    }
    found
}
