//! Tells when files change, without looking at them over and over.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};

use crate::platform::{Queue, Woken};

/// How long what can't be watched right now, such as a missing folder, is left alone.
const RETRY: Duration = Duration::from_secs(5);

/// Files being watched, for as long as this is kept.
pub struct Watch(Arc<Queue>);

impl Drop for Watch {
    fn drop(&mut self) {
        if let Err(err) = self.0.stop() {
            log::warn!("a file watch goes on: {err}");
        }
    }
}

/// Calls `changed` whenever one of `files` may have changed, on a thread of its own. They needn't
/// exist, but the folders they are in should. Changes less than `settle` apart are taken together:
/// editors save in several steps.
pub fn watch(
    files: Vec<PathBuf>,
    settle: Duration,
    mut changed: impl FnMut() + Send + 'static,
) -> Result<Watch> {
    let queue = Arc::new(Queue::new().context("can't watch files")?);
    let watch = Watch(queue.clone());
    std::thread::Builder::new()
        .name("file-watch".into())
        .spawn(move || {
            loop {
                let open = queue.open(&files);
                // Also right after the start: a change before that went unnoticed.
                changed();
                let retry = open.as_ref().err().map(|err| {
                    log::warn!("can't watch {files:?}: {err}");
                    RETRY
                });
                match queue.wait(retry) {
                    Ok(Woken::Stopped) => return,
                    Ok(Woken::Changed) => {}
                    Err(err) => return log::error!("{files:?} are no longer watched: {err}"),
                }
                std::thread::sleep(settle);
            }
        })
        .context("failed to start the thread that watches files")?;
    Ok(watch)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::sync::mpsc;

    use super::*;
    use crate::testing::link;

    #[test]
    fn every_way_of_saving_is_noticed() {
        let dir = std::env::temp_dir().join(format!("karas-watch-{}", uuid::Uuid::new_v4()));
        let (there, elsewhere) = (dir.join("config"), dir.join("dotfiles"));
        fs::create_dir_all(&there).unwrap();
        fs::create_dir_all(&elsewhere).unwrap();
        let (plain, linked) = (there.join("a.json"), there.join("b.json"));
        let target = elsewhere.join("b.json");
        fs::write(&target, "0").unwrap();
        link(&target, &linked);

        let (tx, rx) = mpsc::channel();
        let files = [plain.clone(), linked.clone()];
        let read = move || files.each_ref().map(|f| fs::read_to_string(f).unwrap_or_default());
        let settle = Duration::from_millis(20);
        let watch = watch(vec![plain.clone(), linked], settle, move || {
            let _ = tx.send(read());
        });
        let sees = |a: &str, b: &str| {
            while rx.recv_timeout(Duration::from_secs(5)).expect("a change") != [a, b] {}
        };
        let replace = |file: &Path, text: &str| {
            fs::write(dir.join("new"), text).unwrap();
            fs::rename(dir.join("new"), file).unwrap();
        };
        sees("", "0");
        fs::write(&plain, "1").unwrap();
        sees("1", "0");
        fs::write(&plain, "2").unwrap();
        sees("2", "0");
        replace(&plain, "3");
        sees("3", "0");
        fs::write(&plain, "4").unwrap();
        sees("4", "0");
        fs::write(&target, "5").unwrap();
        sees("4", "5");
        replace(&target, "6");
        sees("4", "6");
        fs::remove_file(&plain).unwrap();
        sees("", "6");

        // Its thread ends with it, though nothing changes anymore.
        drop(watch);
        let ended = || loop {
            match rx.recv_timeout(Duration::from_secs(5)) {
                Ok(_) => {}
                Err(err) => return err,
            }
        };
        assert_eq!(ended(), mpsc::RecvTimeoutError::Disconnected);
        fs::remove_dir_all(&dir).unwrap();
    }
}
