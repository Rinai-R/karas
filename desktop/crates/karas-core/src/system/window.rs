//! How other starts of Karas reach the one whose window is open, where the system doesn't see to it
//! that there is only one. macOS does, and hands it links as well.

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use serde_json::{Value, json};

use crate::platform::{CoreListener, Stream, create_private_dir_all, window_socket};
use crate::system::config::karas_config_dir;
use crate::system::lock::Lock;

/// What is said fits in this many bytes, whoever says it.
const ROOM: u64 = 64 * 1024;
const LIMIT: Duration = Duration::from_secs(5);

/// Where the one that has the window hears the others.
pub struct Door {
    listener: CoreListener,
    _lock: Lock,
}

impl Door {
    /// `None` if another Karas with the same settings has it.
    pub fn open() -> io::Result<Option<Self>> {
        Self::open_in(&karas_config_dir())
    }

    fn open_in(dir: &Path) -> io::Result<Option<Self>> {
        create_private_dir_all(dir)?;
        let Some(lock) = Lock::take(&dir.join("window.lock"))? else { return Ok(None) };
        let at = window_socket(dir);
        // One that was killed leaves it.
        if let Err(err) = fs::remove_file(&at)
            && cfg!(unix)
            && err.kind() != io::ErrorKind::NotFound
        {
            return Err(err);
        }
        Ok(Some(Self { listener: CoreListener::bind(&at)?, _lock: lock }))
    }

    /// Answers what [`ask`] is given, for as long as Karas runs.
    pub fn answer(self, mut answer: impl FnMut(&[String]) -> Result<String>) {
        for asked in self.listener.incoming() {
            let told = asked.and_then(|mut asks| {
                asks.set_read_timeout(Some(LIMIT))?;
                let words: Vec<String> = serde_json::from_str(&line_from(&asks)?)?;
                let said = match answer(&words) {
                    Ok(said) => json!({ "said": said }),
                    Err(why) => json!({ "why": format!("{why:#}") }),
                };
                writeln!(asks, "{said}")
            });
            if let Err(err) = told {
                log::warn!("another start of Karas can't be heard: {err}");
                // It may go on like this.
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

/// Gives the open window the arguments Karas was started with, and returns its answer.
pub fn ask(words: &[String]) -> Result<String> {
    ask_in(&karas_config_dir(), words)
}

fn ask_in(dir: &Path, words: &[String]) -> Result<String> {
    let at = window_socket(dir);
    let since = Instant::now();
    let mut window = loop {
        match Stream::connect(&at) {
            Ok(window) => break window,
            // It may have been opened just now.
            Err(_) if since.elapsed() < Duration::from_secs(1) => std::thread::sleep(Duration::from_millis(50)),
            Err(err) => return Err(err).context(format!("{} isn't open", crate::APP_NAME)),
        }
    };
    window.set_read_timeout(Some(LIMIT))?;
    writeln!(window, "{}", json!(words))?;
    let answer: Value = serde_json::from_str(&line_from(&window)?)?;
    match answer["said"].as_str() {
        Some(said) => Ok(said.to_string()),
        None => Err(anyhow!("{}", answer["why"].as_str().unwrap_or("the window gave no answer"))),
    }
}

fn line_from(from: &Stream) -> io::Result<String> {
    let mut line = String::new();
    BufReader::new(from.take(ROOM)).read_line(&mut line)?;
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn only_one_has_the_window_and_it_hears_the_others() {
        let dir = Folder::new();
        let door = Door::open_in(&dir).unwrap().unwrap();
        assert!(Door::open_in(&dir).unwrap().is_none());
        std::thread::spawn(|| {
            door.answer(|words| match words {
                [] => Ok("shown".to_string()),
                _ => Err(anyhow!("no {}", words.join(" "))),
            })
        });
        assert_eq!(ask_in(&dir, &[]).unwrap(), "shown");
        let refused = ask_in(&dir, &["app".to_string(), "什么".to_string()]);
        assert_eq!(refused.unwrap_err().to_string(), "no app 什么");
    }
}
