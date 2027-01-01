//! Opens files, folders and links in other apps, and tells the window of those that didn't open.
//! What an agent named is only a click away, so nothing that could run is opened from here.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use karas_core::openui::resolve_image_path;
use parking_lot::Mutex;

/// What macOS runs, installs or mounts when it is opened, though it may have no permission to run.
/// Which app gets a script depends on the computer, and it may be a terminal.
const RUNS: [&str; 61] = [
    // Programs and what belongs to one.
    "app", "appex", "jar", "jnlp", "class", "exe", "msi", "bat", "cmd", "ipa",
    "bundle", "plugin", "component", "kext", "osax", "qlgenerator", "mdimporter", "service",
    // Scripts.
    "command", "tool", "terminal", "sh", "bash", "zsh", "csh", "tcsh", "ksh", "fish",
    "py", "pyw", "pyc", "rb", "pl", "php",
    "scpt", "scptd", "applescript", "workflow", "wflow", "action", "shortcut",
    // What changes the system.
    "pkg", "mpkg", "mobileconfig", "configprofile", "provisionprofile", "prefpane", "saver", "safariextz",
    // Volumes, which have programs in them.
    "dmg", "iso", "img", "cdr", "sparseimage", "sparsebundle", "smi",
    // Places to go on to, such as a program.
    "fileloc", "inetloc", "webloc", "url", "ftploc",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A file a session named, which may be on another machine.
    Named,
    File,
    Folder,
    Link,
}

/// Something that was to be opened and wasn't.
pub struct Unopened {
    /// The name of the file or folder, or the whole link.
    pub name: String,
    pub kind: Kind,
    /// It isn't there. Else no app took it.
    pub is_missing: bool,
}

/// Who is told. What is pressed has no way to the window everywhere.
static TELL: Mutex<Option<UnboundedSender<Unopened>>> = Mutex::new(None);

/// Hears from now on of what doesn't open.
pub fn listen() -> UnboundedReceiver<Unopened> {
    let (tell, told) = unbounded();
    *TELL.lock() = Some(tell);
    told
}

/// Opens it, or shows it in the Finder if opening it could run something: nothing on screen tells
/// a program from a text file.
pub fn open(kind: Kind, target: impl Into<String>) {
    let (mut kind, mut target) = (kind, target.into());
    if kind == Kind::Link
        && target.get(..5).is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
        && let Some(path) = resolve_image_path(&target, "")
    {
        (kind, target) = (Kind::File, path.to_string_lossy().into_owned());
    }
    // Looking for a file may take long if its disk sleeps or is far away, and so may `open`.
    std::thread::spawn(move || {
        let there = if kind == Kind::Link { Some(PathBuf::from(&target)) } else { present(&target) };
        let reveals = kind != Kind::Link && there.as_deref().is_some_and(may_run);
        if there.as_deref().is_some_and(|there| hand_over(there, reveals)) {
            return;
        }
        let is_missing = there.is_none();
        let path = there.unwrap_or_else(|| PathBuf::from(&target));
        let name = path.file_name().filter(|_| kind != Kind::Link);
        let name = name.map_or_else(|| target.clone(), |name| name.to_string_lossy().into_owned());
        if let Some(tell) = &*TELL.lock() {
            // Nobody listens once the window is gone.
            let _ = tell.unbounded_send(Unopened { name, kind, is_missing });
        }
    });
}

/// Whether opening this file or folder could run something. A link to it has another name.
fn may_run(path: &Path) -> bool {
    let Ok(real) = path.canonicalize() else { return true };
    let is_named_so = |path: &Path| {
        let end = path.extension().and_then(|end| end.to_str()).unwrap_or_default();
        RUNS.iter().any(|runs| end.eq_ignore_ascii_case(runs))
    };
    let can_run = real.metadata().map_or(true, |file| file.is_file() && file.permissions().mode() & 0o111 != 0);
    can_run || is_named_so(path) || is_named_so(&real)
}

/// Whether an app took it.
fn hand_over(target: &Path, reveals: bool) -> bool {
    let mut open = Command::new("open");
    if reveals {
        open.arg("-R");
    }
    match open.arg(target).output() {
        Ok(done) if done.status.success() => return true,
        Ok(done) => {
            let why = String::from_utf8_lossy(&done.stderr);
            log::warn!("{} doesn't open: {}", target.display(), why.trim());
        }
        Err(err) => log::warn!("{} doesn't open: {err}", target.display()),
    }
    false
}

/// The file of this name, which a line and a column may follow.
pub fn present(name: &str) -> Option<PathBuf> {
    let there = |name: &str| Some(PathBuf::from(name)).filter(|path| path.exists());
    if let Some(path) = there(name) {
        return Some(path);
    }
    if let Some((file, line)) = name.rsplit_once("#L")
        && line.starts_with(|c: char| c.is_ascii_digit())
    {
        return there(file);
    }
    let mut rest = name;
    for _ in 0..2 {
        let (file, line) = rest.rsplit_once(':')?;
        if line.is_empty() || !line.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if let Some(path) = there(file) {
            return Some(path);
        }
        rest = file;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_found_with_a_line_after_its_name_and_by_a_name_that_looks_like_one() {
        let dir = std::env::temp_dir().join(format!("karas-opening-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let file = |name: &str| dir.join(name);
        std::fs::write(file("main.rs"), "").unwrap();
        std::fs::write(file("at:12"), "").unwrap();
        let found = |name: &str| present(&file(name).to_string_lossy());
        for name in ["main.rs", "main.rs:3", "main.rs:3:14", "main.rs#L3", "main.rs#L3-L9"] {
            assert_eq!(found(name), Some(file("main.rs")), "{name}");
        }
        assert_eq!(found("at:12"), Some(file("at:12")));
        for name in ["other.rs", "main.rs:", "main.rs:x", "main.rs:1:2:3", "main.rs#top"] {
            assert_eq!(found(name), None, "{name}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_could_run_is_told_from_what_is_only_read() {
        let dir = std::env::temp_dir().join(format!("karas-runs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let file = |name: &str, mode: u32| {
            let path = dir.join(name);
            std::fs::write(&path, "text").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            path
        };
        let folder = |name: &str| {
            std::fs::create_dir(dir.join(name)).unwrap();
            dir.join(name)
        };
        let link = |name: &str, to: &Path| {
            std::os::unix::fs::symlink(to, dir.join(name)).unwrap();
            dir.join(name)
        };
        let program = file("program", 0o755);
        for path in [
            file("notes-that-run.txt", 0o744),
            file("a.command", 0o644),
            file("A.COMMAND", 0o644),
            file("a.terminal", 0o644),
            file("a.sh", 0o644),
            file("a.py", 0o644),
            file("a.scpt", 0o644),
            file("a.workflow", 0o644),
            file("a.pkg", 0o644),
            file("a.dmg", 0o644),
            file("a.jar", 0o644),
            file("a.mobileconfig", 0o644),
            file("a.fileloc", 0o644),
            folder("b.app"),
            folder("b.workflow"),
            folder("b.prefPane"),
            link("program.txt", &program),
            link("twice.txt", &dir.join("program.txt")),
            link("app.txt", &dir.join("b.app")),
            link("named.command", &file("plain.txt", 0o644)),
            dir.join("gone"),
        ] {
            assert!(may_run(&path), "{}", path.display());
        }
        for path in [
            file("notes.txt", 0o644),
            file("a.pdf", 0o644),
            file("main.rs", 0o644),
            file("a.html", 0o600),
            file("command", 0o644),
            folder("src"),
            link("read.me", &dir.join("notes.txt")),
            link("sources", &dir.join("src")),
            program.parent().unwrap().to_path_buf(),
        ] {
            assert!(!may_run(&path), "{}", path.display());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
