//! Where triggers are kept, and which of several open Karas fires them.

use std::ffi::OsString;
use std::fs::{self, File, TryLockError};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::Trigger;
use crate::config::write_file_atomic;

const FILE: &str = "triggers.json";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Triggers {
    #[serde(default)]
    pub triggers: Vec<Trigger>,
}

impl Triggers {
    pub fn find(&mut self, id: &str) -> Option<&mut Trigger> {
        self.triggers.iter_mut().find(|t| t.id == id)
    }
}

type Stamp = Option<(SystemTime, u64)>;

pub(super) struct Store {
    dir: PathBuf,
    /// As they were last read or written, and the file's stamp then.
    known: Option<(Stamp, Triggers)>,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, known: None }
    }

    fn stamp(&self) -> Stamp {
        let meta = fs::metadata(self.dir.join(FILE)).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    }

    /// The triggers as they are in the file now.
    pub fn read(&mut self) -> Result<&Triggers> {
        let stamp = self.stamp();
        if self.known.as_ref().is_none_or(|(known, _)| *known != stamp) {
            let triggers = self.load()?;
            self.known = Some((stamp, triggers));
        }
        Ok(&self.known.as_ref().context("read just now")?.1)
    }

    fn load(&self) -> Result<Triggers> {
        let path = self.dir.join(FILE);
        match fs::read(&path) {
            Ok(raw) => serde_json::from_slice(&raw).with_context(|| format!("{} can't be read", path.display())),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Triggers::default()),
            Err(err) => Err(err).with_context(|| format!("{} can't be read", path.display())),
        }
    }

    /// Applies `change` to the file as it is now, one process at a time. It is on disk, even if
    /// the power goes, before this returns. Leaves a file that can't be read alone.
    pub fn update<R>(&mut self, change: impl FnOnce(&mut Triggers) -> Result<R>) -> Result<R> {
        fs::create_dir_all(&self.dir)?;
        // Held until it is dropped at the end.
        let lock = File::create(self.dir.join("triggers.lock"))?;
        lock.lock()?;
        let before = self.load()?;
        let mut after = before.clone();
        let result = change(&mut after)?;
        if after != before {
            write_file_atomic(&self.dir, FILE, &serde_json::to_vec_pretty(&after)?)?;
            File::open(self.dir.join(FILE))?.sync_all()?;
        }
        self.known = Some((self.stamp(), after));
        Ok(result)
    }
}

/// The right to fire. Karas and Karas Dev have triggers of their own but share the sessions of a
/// core, and two of either may share their triggers but not the core. So there is a lock beside
/// the core's socket and one beside the triggers, and who fires holds both.
pub(super) struct Lead {
    /// The packaged app, which goes before others.
    first: bool,
    dir: PathBuf,
    socket: PathBuf,
    held: Vec<File>,
    /// Shows others that the packaged app is open.
    here: Option<File>,
}

impl Lead {
    pub fn new(first: bool, dir: PathBuf) -> Self {
        Self { first, dir, socket: PathBuf::new(), held: Vec::new(), here: None }
    }

    /// Whether this Karas is the one that fires. One in the middle of something, being `busy`,
    /// doesn't give that up.
    pub fn hold(&mut self, socket: &Path, busy: bool) -> bool {
        if busy && !self.held.is_empty() {
            return true;
        }
        // The same one may be given by way of a link.
        let socket = socket.canonicalize().unwrap_or_else(|_| socket.to_path_buf());
        if self.socket != socket {
            self.held.clear();
            self.here = None;
            self.socket = socket;
        }
        let here = beside(&self.socket, "karas.lock");
        if self.first {
            if !self.here.as_ref().is_some_and(|file| is_at(file, &here)) {
                self.here = lock(&here);
            }
        } else if is_locked(&here) {
            self.held.clear();
            return false;
        }
        let paths = [beside(&self.socket, "triggers.lock"), self.dir.join("triggers.lead")];
        // Someone may have cleared the folder, and another Karas locked a new file.
        let holds = self.held.len() == paths.len()
            && self.held.iter().zip(&paths).all(|(file, path)| is_at(file, path));
        if !holds {
            self.held.clear();
            // Both or none, or two could keep each other from it.
            self.held = paths.iter().map(|path| lock(path)).collect::<Option<_>>().unwrap_or_default();
        }
        !self.held.is_empty()
    }
}

fn beside(socket: &Path, end: &str) -> PathBuf {
    let mut name = OsString::from(socket);
    name.push(".");
    name.push(end);
    name.into()
}

/// The file at `path`, unless someone else holds it.
fn lock(path: &Path) -> Option<File> {
    fs::create_dir_all(path.parent()?).ok()?;
    let file = File::create(path).ok()?;
    file.try_lock().is_ok().then_some(file)
}

/// Shared, so that two who look at once don't take each other for its holder.
fn is_locked(path: &Path) -> bool {
    File::open(path).is_ok_and(|file| matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock)))
}

fn is_at(file: &File, path: &Path) -> bool {
    let id = |meta: fs::Metadata| (meta.dev(), meta.ino());
    file.metadata().ok().map(id).is_some_and(|this| fs::metadata(path).ok().map(id) == Some(this))
}
