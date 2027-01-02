//! Hears of changes to files from Linux and Windows.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use parking_lot::Mutex;

use super::Woken;

/// Tells when files change.
pub(crate) struct Queue {
    tell: Sender<()>,
    told: Mutex<Receiver<()>>,
    stopped: AtomicBool,
}

impl Queue {
    pub fn new() -> io::Result<Self> {
        let (tell, told) = channel();
        Ok(Self { tell, told: Mutex::new(told), stopped: AtomicBool::new(false) })
    }

    /// Ends the watch: the next wait tells so.
    pub fn stop(&self) -> io::Result<()> {
        self.stopped.store(true, Ordering::Release);
        self.tell.send(()).map_err(io::Error::other)
    }

    /// The folders of the files, watched for as long as this is kept. A folder tells what happens to
    /// all in it, and only what is about the files counts: Karas writes its log beside them.
    pub fn open(&self, files: &[PathBuf]) -> io::Result<RecommendedWatcher> {
        let mut places = BTreeSet::new();
        for file in files {
            places.extend(place_of(file));
            // Where a link leads, the file may be replaced as well.
            places.extend(file.canonicalize().ok().as_deref().and_then(place_of));
        }
        let folders: BTreeSet<PathBuf> = places.iter().map(|(folder, _)| folder.clone()).collect();
        let tell = self.tell.clone();
        let heard = move |event: notify::Result<Event>| {
            // One that failed may have been about them.
            let counts = event.map_or(true, |event| {
                // Reading them is no change, and would go on forever.
                !matches!(event.kind, EventKind::Access(_))
                    && (event.paths.is_empty()
                        || event.paths.iter().filter_map(|path| place_of(path)).any(|at| places.contains(&at)))
            });
            if counts {
                // Nobody listens once the watch is over.
                let _ = tell.send(());
            }
        };
        let mut watcher = notify::recommended_watcher(heard).map_err(io::Error::other)?;
        for folder in folders {
            watcher.watch(&folder, RecursiveMode::NonRecursive).map_err(io::Error::other)?;
        }
        Ok(watcher)
    }

    /// Blocks until something changes, the watch ends, or `limit` has passed.
    pub fn wait(&self, limit: Option<Duration>) -> io::Result<Woken> {
        let told = self.told.lock();
        let heard = match limit {
            Some(limit) => told.recv_timeout(limit),
            None => told.recv().map_err(RecvTimeoutError::from),
        };
        if let Err(RecvTimeoutError::Disconnected) = heard {
            return Err(io::Error::other("nobody tells of changes"));
        }
        // One save is told as several.
        while told.try_recv().is_ok() {}
        Ok(if self.stopped.load(Ordering::Acquire) { Woken::Stopped } else { Woken::Changed })
    }
}

fn place_of(file: &Path) -> Option<(PathBuf, OsString)> {
    Some((file.parent()?.to_path_buf(), file.file_name()?.to_owned()))
}
