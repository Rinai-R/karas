//! A message with files, given to an agent the way it takes them.

use std::path::Path;

use anyhow::Result;

use crate::bots::briefing::with_memory;
use crate::herdr::{HerdrClient, HerdrPane, Stop};

pub struct Message {
    text: String,
    /// Pasted by themselves, as omp makes attachments of them then.
    media: Vec<String>,
    /// Mentioned in the text, for the agent to read.
    files: Vec<String>,
    /// The session, if it is omp's, which may be a bot's with a memory.
    omp: Option<HerdrPane>,
}

pub fn is_media(path: &str) -> bool {
    const KINDS: [&str; 9] = ["png", "jpg", "jpeg", "gif", "webp", "mp4", "mov", "webm", "m4v"];
    let kind = Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or_default();
    KINDS.iter().any(|k| k.eq_ignore_ascii_case(kind))
}

pub fn quote_path(path: &str) -> String {
    format!("'{}'", path.replace('\'', r"'\''"))
}

impl Message {
    /// `files` are paths on the machine of the session.
    pub fn new(pane: Option<&HerdrPane>, text: &str, files: Vec<String>) -> Self {
        let omp = pane.filter(|p| p.display_agent() == "omp").cloned();
        let attaches = omp.as_ref().is_some_and(|p| p.blocked_kind.is_empty());
        let (media, files) = files.into_iter().partition(|path| attaches && is_media(path));
        Self { text: text.to_string(), media, files, omp }
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.media.is_empty() && self.files.is_empty()
    }

    fn mentioning<'a>(&self, files: impl Iterator<Item = &'a String>) -> String {
        let mut lines: Vec<String> = files.map(|path| format!("@{path}")).collect();
        lines.extend((!self.text.is_empty()).then(|| self.text.clone()));
        lines.join("\n")
    }

    /// What the conversation shows of it.
    pub fn shown(&self) -> String {
        let text = self.mentioning(self.files.iter());
        if !text.is_empty() {
            return text;
        }
        let names = self.media.iter().filter_map(|p| Path::new(p).file_name());
        names.map(|n| n.to_string_lossy()).collect::<Vec<_>>().join("\n")
    }

    /// Sends it to the session at `address`, and gives the turn that was in then. Also tells
    /// whether pictures and videos are in the agent's input already, even if the rest failed. `stop`
    /// takes it back until it is there.
    pub fn send(&self, client: &HerdrClient, address: &str, stop: &Stop) -> (Result<u64>, bool) {
        let mut typing = match client.type_to(address, stop) {
            Ok(typing) => typing,
            Err(err) => return (Err(err), false),
        };
        let quoted: Vec<_> = self.media.iter().map(|p| quote_path(p)).collect();
        let pasted = !quoted.is_empty() && typing.paste_media(&quoted).is_ok();
        let text = if pasted {
            let text = self.mentioning(self.files.iter());
            // Without a message something still has to submit them.
            if text.is_empty() { " ".to_string() } else { text }
        } else {
            self.mentioning(self.media.iter().chain(&self.files))
        };
        let text = match &self.omp {
            Some(pane) => with_memory(pane, &text),
            None => text.into(),
        };
        (typing.submit("", &text), typing.has_media())
    }
}
