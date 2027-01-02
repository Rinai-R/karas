//! What Windows does this way. herdr-core listens on a named pipe here, and only this account can
//! read its files and Karas's.

use std::collections::HashSet;
use std::ffi::{OsStr, c_void};
use std::fs::{self, File, Metadata, OpenOptions};
use std::io;
use std::mem::{size_of, zeroed};
use std::net::{IpAddr, Ipv4Addr};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::ptr::{null, null_mut};
use std::sync::LazyLock;

use parking_lot::Mutex;
use sysinfo::{Networks, Pid, Process, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_PARAMETER, ERROR_SUCCESS, GetLastError, HANDLE,
    LocalFree, WAIT_OBJECT_0,
};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1, SE_FILE_OBJECT,
    SetNamedSecurityInfoW,
};
use windows_sys::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, GetTokenInformation,
    PROTECTED_DACL_SECURITY_INFORMATION, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};
use windows_sys::Win32::System::Pipes::WaitNamedPipeW;
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use windows_sys::core::BOOL;

use super::Listener;

mod pipe;

#[cfg(test)]
pub(crate) use pipe::CoreListener;
pub use pipe::Stream;

const PIPES: &str = r"\\.\pipe\";

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

fn check(done: BOOL) -> io::Result<()> {
    if done == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Where the core of this session listens, as herdr-core names it.
pub(crate) fn core_socket(session: &str, _state: Option<PathBuf>) -> Option<PathBuf> {
    let user = std::env::var("USERNAME").unwrap_or_default();
    let user: String = user.chars().filter(char::is_ascii_alphanumeric).collect();
    Some(PathBuf::from(format!("{PIPES}herdr-core-{user}-{session}.sock")))
}

/// Whether there is something to connect to. Asking any other way would take up a connection.
pub(crate) fn is_listening(socket: &Path) -> bool {
    const AT_ONCE: u32 = 1;
    let is_pipe = socket.to_str().is_some_and(|name| {
        name.get(..PIPES.len()).is_some_and(|start| start.replace('/', r"\").eq_ignore_ascii_case(PIPES))
    });
    let name = wide(socket.as_os_str());
    // SAFETY: the name ends in a zero.
    is_pipe && unsafe { WaitNamedPipeW(name.as_ptr(), AT_ONCE) != 0 || GetLastError() != ERROR_FILE_NOT_FOUND }
}

/// Where a test's core can listen that has this folder.
#[cfg(test)]
pub(crate) fn socket_in(folder: &Path) -> PathBuf {
    PathBuf::from(format!("{PIPES}{}", folder.file_name().unwrap().to_str().unwrap()))
}

/// Programs get the user's whole `PATH` here, however they are started.
pub(crate) const PROGRAM_DIRS: &[&str] = &[];

/// Where herdr-core's installer puts it, if that isn't one of the usual folders.
pub(crate) fn core_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|dir| dir.join(r"Programs\herdr-core"))
}

/// A program to run in the background. Without this it would open a console window.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

/// How programs end that can be started, in the order they are looked for.
const PROGRAMS: [&str; 4] = ["exe", "com", "cmd", "bat"];

/// Whether this file is a program.
pub fn is_program(path: &Path) -> bool {
    let end = path.extension().and_then(OsStr::to_str);
    end.is_some_and(|end| PROGRAMS.iter().any(|one| end.eq_ignore_ascii_case(one))) && path.is_file()
}

/// The program of this name in a folder.
pub(crate) fn program_in(dir: &Path, name: &str) -> Option<PathBuf> {
    PROGRAMS.iter().map(|end| dir.join(format!("{name}.{end}"))).find(|path| path.is_file())
}

/// The program that agents and scripts run for Karas's commands. What the window runs from has no
/// console, so a shell doesn't wait for it and shows nothing of what it says.
pub(crate) fn own_program() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("karas-cli.exe"))
}

/// The command that starts a core with what the login shell sets up, which there is none of here.
pub(crate) fn core_start(_: &Path) -> Option<Command> {
    None
}

/// The command that runs herdr-core's own installer.
pub(crate) fn core_installer(releases: &str) -> Command {
    let script = format!(
        "$ErrorActionPreference = 'Stop'; try {{ irm '{}/core/install.ps1' | iex }} \
         catch {{ [Console]::Error.WriteLine($_.Exception.Message); exit 1 }}",
        releases.replace('\'', "''")
    );
    let mut installer = command("powershell.exe");
    installer.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script]);
    installer
}

/// Has the command run by itself, and without a window.
pub(crate) fn set_apart(command: &mut Command) {
    command.creation_flags(CREATE_NO_WINDOW);
}

/// Ends a process with all it started.
pub(crate) fn end_all(child: &mut Child) {
    let done = command("taskkill.exe").args(["/F", "/T", "/PID", &child.id().to_string()]).output();
    if !done.is_ok_and(|out| out.status.success()) {
        let _ = child.kill();
    }
}

/// Whether there is no such process anymore.
pub(crate) fn has_ended(pid: i32) -> bool {
    let Ok(pid @ 1..) = u32::try_from(pid) else { return false };
    // SAFETY: the handle is checked before it is owned.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if process.is_null() {
            // Else it is there, and someone else's.
            return GetLastError() == ERROR_INVALID_PARAMETER;
        }
        let process = OwnedHandle::from_raw_handle(process);
        // One that someone still has a handle of can be opened after its end.
        WaitForSingleObject(process.as_raw_handle(), 0) == WAIT_OBJECT_0
    }
}

fn look_at(which: ProcessesToUpdate, what: ProcessRefreshKind) -> io::Result<System> {
    let mut system = System::new().map_err(io::Error::other)?;
    system.refresh_processes_specifics(which, true, what.without_tasks());
    Ok(system)
}

/// All processes, a line each with its id, its parent's, how long it has run and its command line.
pub(crate) fn processes() -> io::Result<String> {
    let system = look_at(ProcessesToUpdate::All, ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always))?;
    let line = |process: &Process| {
        // Another process may have the number of a parent that is gone.
        let parent = process.parent().and_then(|pid| system.process(pid));
        let parent = parent.filter(|parent| parent.start_time() <= process.start_time());
        let parent = parent.map_or(0, |parent| parent.pid().as_u32());
        let words: Vec<_> = process.cmd().iter().map(|word| word.to_string_lossy()).collect();
        // That of someone else's isn't told.
        let command = if words.is_empty() { process.name().to_string_lossy() } else { words.join(" ").into() };
        let command = command.replace(['\r', '\n'], " ");
        format!("{} {parent} {} {command}\n", process.pid(), etime(process.run_time()))
    };
    Ok(system.processes().values().map(line).collect())
}

/// How long a process has run, as `ps` writes it.
pub(crate) fn age_of(pid: &str) -> Option<String> {
    let pid = Pid::from_u32(pid.parse().ok()?);
    let system = look_at(ProcessesToUpdate::Some(&[pid]), ProcessRefreshKind::nothing()).ok()?;
    Some(etime(system.process(pid)?.run_time()))
}

fn etime(seconds: u64) -> String {
    let (minutes, hours, days) = (seconds / 60, seconds / 3600, seconds / 86_400);
    format!("{days}-{:02}:{:02}:{:02}", hours % 24, minutes % 60, seconds % 60)
}

/// The files a process has open, `None` if the system doesn't tell.
pub(crate) fn open_files(_: i32) -> Option<std::iter::Empty<PathBuf>> {
    None
}

/// The programs of this user that wait for connections.
pub(crate) fn listeners() -> io::Result<Vec<Listener>> {
    let port = |port: u32| u16::from_be(port as u16);
    let mut all: HashSet<(u32, u16)> =
        tcp_table::<MIB_TCPROW_OWNER_PID>(AF_INET)?.iter().map(|r| (r.dwOwningPid, port(r.dwLocalPort))).collect();
    let newer = tcp_table::<MIB_TCP6ROW_OWNER_PID>(AF_INET6)?;
    all.extend(newer.iter().map(|r| (r.dwOwningPid, port(r.dwLocalPort))));
    let system = look_at(ProcessesToUpdate::All, ProcessRefreshKind::nothing())?;
    let found = all.into_iter().filter_map(|(pid, port)| {
        let program = system.process(Pid::from_u32(pid))?.name().to_string_lossy().into_owned();
        let program = program.strip_suffix(".exe").map(str::to_string).unwrap_or(program);
        Some(Listener { pid: pid.try_into().ok()?, program, port })
    });
    Ok(found.collect())
}

/// The sockets that wait for connections, a `Row` each.
fn tcp_table<Row: Copy>(family: u16) -> io::Result<Vec<Row>> {
    let mut size = 0;
    let mut table: Vec<u32> = Vec::new();
    loop {
        // SAFETY: the system writes at most `size` bytes, which `table` has.
        let done = unsafe {
            GetExtendedTcpTable(
                table.as_mut_ptr().cast(),
                &mut size,
                0,
                family.into(),
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        match done {
            ERROR_SUCCESS => break,
            // Also if some were added since it was asked for the size.
            ERROR_INSUFFICIENT_BUFFER => table.resize((size as usize).div_ceil(size_of::<u32>()), 0),
            error => return Err(io::Error::from_raw_os_error(error as i32)),
        }
    }
    let count = table.first().map_or(0, |count| *count as usize);
    // SAFETY: behind their number there are this many rows, which have no more than the alignment
    // of `u32`.
    Ok(unsafe { std::slice::from_raw_parts(table.as_ptr().add(1).cast::<Row>(), count) }.to_vec())
}

/// The folders these processes are in, as far as that can be told.
pub(crate) fn folders_of(pids: &[i32]) -> io::Result<Vec<(i32, PathBuf)>> {
    let all: Vec<Pid> = pids.iter().filter_map(|pid| Some(Pid::from_u32((*pid).try_into().ok()?))).collect();
    let what = ProcessRefreshKind::nothing().with_cwd(UpdateKind::Always);
    let system = look_at(ProcessesToUpdate::Some(&all), what)?;
    let of = |pid: &i32| {
        let folder = system.process(Pid::from_u32((*pid).try_into().ok()?))?.cwd()?;
        // As the folders are written that this is compared with.
        Some((*pid, folder.canonicalize().ok()?))
    };
    Ok(pids.iter().filter_map(of).collect())
}

/// Makes a folder that only this user can enter.
pub(crate) fn create_private_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir(dir)?;
    keep_private(dir)
}

/// The same with the folders above it, unless it is there.
pub(crate) fn create_private_dir_all(dir: &Path) -> io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    keep_private(dir)
}

/// Keeps other people of this computer out of a folder that is there, and out of all in it. In the
/// user's own folder they are anyway, but `KARAS_CONFIG_HOME` may lead anywhere.
pub(crate) fn keep_private(dir: &Path) -> io::Result<()> {
    /// Done once, as it goes through all that is in there.
    static DONE: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Mutex::default);
    let mut done = DONE.lock();
    if done.contains(dir) {
        return Ok(());
    }
    // This user, the system and administrators, who can take it anyway. Nothing comes from above.
    let rights = format!("D:P(A;OICI;FA;;;{})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)", own_sid()?);
    let (rights, name) = (wide(rights.as_ref()), wide(dir.as_os_str()));
    // SAFETY: both texts end in a zero. The list is part of the descriptor, which is freed after it
    // was used.
    let set = unsafe {
        let mut descriptor = null_mut();
        check(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            rights.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        ))?;
        let (mut present, mut defaulted, mut list): (BOOL, BOOL, *mut ACL) = (0, 0, null_mut());
        let read = check(GetSecurityDescriptorDacl(descriptor, &mut present, &mut list, &mut defaulted));
        let what = DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;
        let set = read.map(|()| {
            SetNamedSecurityInfoW(name.as_ptr(), SE_FILE_OBJECT, what, null_mut(), null_mut(), list, null())
        });
        LocalFree(descriptor.cast());
        set?
    };
    if set != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(set as i32));
    }
    done.insert(dir.to_path_buf());
    Ok(())
}

/// What Windows calls the account this runs as.
fn own_sid() -> io::Result<String> {
    // SAFETY: the handle is checked before it is owned. The buffer is as large as asked for and
    // aligned for what is read from it, and the text ends in a zero.
    unsafe {
        let mut token: HANDLE = null_mut();
        check(OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token))?;
        let token = OwnedHandle::from_raw_handle(token);
        let mut size = 0;
        GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut size);
        let mut user = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
        let into = user.as_mut_ptr().cast::<c_void>();
        check(GetTokenInformation(token.as_raw_handle(), TokenUser, into, size, &mut size))?;
        let mut text = null_mut();
        check(ConvertSidToStringSidW((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text))?;
        let length = (0..).take_while(|&at| *text.add(at) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        Ok(sid)
    }
}

/// Keeps others from reading a file. It has the rights of its folder.
pub(crate) fn keep_file_private(_: &Path) -> io::Result<()> {
    Ok(())
}

/// How to open a file so that only this user can read it. It gets the rights of its folder.
pub(crate) fn private_file() -> OpenOptions {
    OpenOptions::new()
}

/// What tells a file from another that took its name.
pub(crate) fn file_id(file: &File, _: &Metadata) -> io::Result<u64> {
    // SAFETY: zeroed is a valid one of these, and the file is open.
    unsafe {
        let mut about: BY_HANDLE_FILE_INFORMATION = zeroed();
        check(GetFileInformationByHandle(file.as_raw_handle(), &mut about))?;
        Ok(u64::from(about.nFileIndexHigh) << 32 | u64::from(about.nFileIndexLow))
    }
}

/// What a file takes up on the disk.
pub(crate) fn size_on_disk(about: &Metadata) -> u64 {
    about.len()
}

/// The path that git prints as these bytes.
pub(crate) fn path_of(bytes: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

/// The addresses of this computer in its networks.
pub(crate) fn own_addresses() -> Vec<Ipv4Addr> {
    // Networks of virtual machines and containers lead no phone here. Others with such a name may
    // be the one the computer is in.
    const INSIDE: [&str; 2] = ["vEthernet (WSL", "vEthernet (Default Switch"];
    let networks = match Networks::new_with_refreshed_list() {
        Ok(networks) => networks,
        Err(err) => {
            log::warn!("this computer's addresses aren't known: {err}");
            return Vec::new();
        }
    };
    let outside = networks.iter().filter(|(name, _)| {
        let name = name.to_string_lossy();
        !INSIDE.iter().any(|inside| name.starts_with(inside))
    });
    let all = outside.flat_map(|(_, network)| network.ip_networks());
    all.filter_map(|ip| if let IpAddr::V4(ip) = ip.addr { Some(ip) } else { None }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn nobody_else_gets_into_a_private_folder_or_what_is_in_it() {
        let dir = Folder::new();
        let (own, before) = (dir.join("own"), dir.join("own").join("before"));
        fs::create_dir(&own).unwrap();
        fs::write(&before, "key").unwrap();
        // Everyone, as a folder outside of the user's own may have it.
        let open = command("icacls.exe").arg(&own).args(["/grant", "*S-1-1-0:(OI)(CI)F"]).output().unwrap();
        assert!(open.status.success());
        keep_private(&own).unwrap();
        fs::write(own.join("after"), "key").unwrap();
        for path in [own.clone(), before, own.join("after")] {
            let said = command("icacls.exe").arg(&path).args(["/findsid", "*S-1-1-0"]).output().unwrap();
            let said = String::from_utf8_lossy(&said.stdout).into_owned();
            assert!(!said.contains(path.to_str().unwrap()), "{said}");
            assert!(fs::metadata(&path).is_ok());
        }
    }

    #[test]
    fn a_process_is_found_with_its_parent_until_it_ends() {
        let mut child = command("ping.exe").args(["-n", "30", "127.0.0.1"]).spawn().unwrap();
        let (pid, own) = (child.id(), std::process::id());
        let all = processes().unwrap();
        let line = all.lines().find(|line| line.starts_with(&format!("{pid} {own} "))).expect("the child");
        assert!(line.contains("127.0.0.1"), "{line}");
        assert!(!has_ended(pid as i32) && age_of(&pid.to_string()).is_some());
        end_all(&mut child);
        child.wait().unwrap();
        assert!(has_ended(pid as i32));
    }
}
