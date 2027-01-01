//! Keeps what went wrong in `karas.log` in Karas's folder, so that it can be looked up later.
//! What people and agents write doesn't belong in there.

use std::backtrace::Backtrace;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use log::{Level, LevelFilter, Log, Metadata, Record};
use parking_lot::Mutex;

use crate::system::config::karas_config_dir;

/// At this size the file becomes `karas.old.log`, in place of the one before.
const MAX_BYTES: u64 = 1024 * 1024;

pub fn log_path() -> PathBuf {
    karas_config_dir().join("karas.log")
}

/// Starts to log, also what panics say. Called once, by the app and not by its commands.
pub fn init() {
    let file = LogFile::new(log_path(), MAX_BYTES);
    if log::set_boxed_logger(Box::new(Logger(Mutex::new(file)))).is_err() {
        return;
    }
    log::set_max_level(LevelFilter::Info);
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("{info}\n{}", Backtrace::force_capture());
        before(info);
    }));
    log::info!("{} {} started", crate::APP_NAME, crate::version());
}

struct Logger(Mutex<LogFile>);

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        let ours = metadata.target().to_ascii_lowercase().starts_with("karas");
        metadata.level() <= if ours { Level::Info } else { Level::Warn }
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            let text = format!("{} {}: {}", record.level(), record.target(), record.args());
            let _ = writeln!(std::io::stderr(), "{text}");
            self.0.lock().add(text);
        }
    }

    fn flush(&self) {}
}

struct LogFile {
    path: PathBuf,
    max: u64,
    file: Option<File>,
    size: u64,
    last: String,
    /// How often `last` came again without being written.
    again: usize,
}

impl LogFile {
    fn new(path: PathBuf, max: u64) -> Self {
        Self { path, max, file: None, size: 0, last: String::new(), again: 0 }
    }

    /// What fails on every frame or every save is written once, and then how often it was.
    fn add(&mut self, text: String) {
        if text == self.last {
            self.again += 1;
            return;
        }
        if self.again > 0 {
            let again = std::mem::take(&mut self.again);
            self.write(&format!("the last message came {again} more times"));
        }
        self.write(&text);
        self.last = text;
    }

    /// Without a file to write to there is nobody to tell.
    fn write(&mut self, text: &str) {
        if self.file.is_none() || self.size >= self.max {
            self.file = open(&self.path, self.max);
            self.size = self.file.as_ref().and_then(|f| f.metadata().ok()).map_or(0, |m| m.len());
        }
        let line = format!("{} {text}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"));
        if let Some(file) = &mut self.file
            && file.write_all(line.as_bytes()).is_ok()
        {
            self.size += line.len() as u64;
        }
    }
}

/// Opens the file to add to it, or a new one if it is full.
fn open(path: &Path, max: u64) -> Option<File> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    fs::DirBuilder::new().recursive(true).mode(0o700).create(path.parent()?).ok()?;
    if fs::metadata(path).is_ok_and(|m| m.len() >= max) {
        fs::rename(path, path.with_extension("old.log")).ok()?;
    }
    OpenOptions::new().create(true).append(true).mode(0o600).open(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_log_makes_room_and_repeats_are_counted() {
        let dir = std::env::temp_dir().join(format!("karas-log-{}", uuid::Uuid::new_v4()));
        let path = dir.join("karas.log");
        let read = |name: &str| fs::read_to_string(dir.join(name)).unwrap();
        let mut log = LogFile::new(path.clone(), 150);
        for text in ["one", "one", "one", "two"] {
            log.add(text.to_string());
        }
        let text = read("karas.log");
        let said: Vec<&str> = text.lines().map(|line| &line[24..]).collect();
        assert_eq!(said, ["one", "the last message came 2 more times", "two"]);

        // Kept after a restart, and moved once it is full.
        let mut log = LogFile::new(path, 150);
        log.add("three".to_string());
        log.add("x".repeat(100));
        log.add("four".to_string());
        assert!(read("karas.old.log").contains("three"));
        assert!(read("karas.log").ends_with(" four\n") && !read("karas.log").contains("three"));
        fs::remove_dir_all(&dir).unwrap();
    }
}
