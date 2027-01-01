//! Opens files, folders and links in other apps, and tells the window of those that didn't open.

use std::path::{Path, PathBuf};
use std::process::Command;

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use parking_lot::Mutex;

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

pub fn open(kind: Kind, target: impl Into<String>) {
    start(kind, target.into(), false);
}

/// Shows it in the Finder instead.
pub fn reveal(target: impl Into<String>) {
    start(Kind::File, target.into(), true);
}

/// Looking for a file may take long if its disk sleeps or is far away, and so may `open`.
fn start(kind: Kind, target: String, reveals: bool) {
    std::thread::spawn(move || {
        let there = if kind == Kind::Link { Some(PathBuf::from(&target)) } else { present(&target) };
        if there.as_deref().is_some_and(|there| run(there, reveals)) {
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

/// Whether an app took it.
fn run(target: &Path, reveals: bool) -> bool {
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
}
