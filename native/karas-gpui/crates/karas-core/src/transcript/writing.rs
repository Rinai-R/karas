//! The message omp or pi is writing right now. They only put a message into their session once it is
//! complete; an extension of ours tells what there is of it before.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use chrono::{DateTime, SecondsFormat};
use serde_json::Value;

use super::commands::{file_name, live_dir};
use super::{ChatItem, ChatItemKind, block_id, content_blocks, pi_message_id};
use crate::herdr::HerdrPane;

/// How long after an agent's turn its last message may take to get into the session.
const STORED_WITHIN: Duration = Duration::from_secs(3);

pub struct Writing {
    /// What the ids of all its items start with, now and once it is in the session.
    pub id: String,
    pub items: Vec<ChatItem>,
}

/// Where the message is told that this session is writing, if it may be told at all.
pub fn writing_file(pane: &HerdrPane) -> Option<PathBuf> {
    let here = pane.machine().is_none() && matches!(pane.display_agent(), "omp" | "pi");
    let dir = live_dir();
    // Without the folder nothing could be watched in it.
    (here && !pane.session_id.is_empty() && dir.is_dir())
        .then(|| dir.join(file_name(&format!("say-{}", pane.session_id))))
}

pub fn writing(pane: &HerdrPane) -> Option<Writing> {
    let file = writing_file(pane)?;
    let just = || fs::metadata(&file).ok()?.modified().ok()?.elapsed().ok();
    // One that was killed leaves its last message behind.
    if !pane.is_working() && just().is_none_or(|age| age > STORED_WITHIN) {
        return None;
    }
    read(&serde_json::from_slice(&fs::read(&file).ok()?).ok()?)
}

fn read(message: &Value) -> Option<Writing> {
    let at = DateTime::from_timestamp_millis(message["timestamp"].as_i64()?)?;
    let time = at.to_rfc3339_opts(SecondsFormat::Millis, true);
    let id = pi_message_id("", message);
    let blocks = content_blocks(message.get("content"));
    let texts = blocks.iter().enumerate().filter_map(|(at, block)| {
        let text = block["text"].as_str().filter(|_| block["type"] == "text")?.trim();
        (!text.is_empty()).then(|| ChatItem {
            id: block_id(&id, at),
            time: time.clone(),
            kind: ChatItemKind::Assistant { text: text.to_string() },
        })
    });
    let items: Vec<_> = texts.collect();
    (!items.is_empty()).then_some(Writing { id, items })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_message_has_the_ids_it_will_have_in_the_session() {
        let message = json!({ "timestamp": 1798604454725_i64, "content": [
            { "type": "thinking" },
            { "type": "text", "text": "One " },
            { "type": "toolCall" },
        ] });
        let writing = read(&message).unwrap();
        assert_eq!(writing.id, "pi:1798604454725");
        let [item] = &writing.items[..] else { panic!("only what is said is shown") };
        assert_eq!((item.id.as_str(), item.time.as_str()), ("pi:1798604454725:1", "2026-12-30T04:20:54.725Z"));
        assert!(matches!(&item.kind, ChatItemKind::Assistant { text } if text == "One"));
        assert!(read(&json!({ "timestamp": 1, "content": [{ "type": "thinking" }] })).is_none());
    }
}
