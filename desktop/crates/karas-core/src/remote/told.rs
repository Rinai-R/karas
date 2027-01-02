//! A conversation of another computer, as the Karas there tells it: what `chat` of `desk.rs` says is
//! put back together into what the views here show.

use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde_json::Value;

use crate::sessions::outbox::{Attachment, Queued, View, Why};
use crate::sessions::prompt::{PendingPrompt, PromptOption};
use crate::transcript::{
    AgentSettings, ChatItem, ChatItemKind, FileDiff, SentBy, Subagent, SubagentState, TodoItem,
    ToolCall, TranscriptSnapshot,
};

/// How many items are asked for at first, and with each time one scrolls to the top.
pub const FIRST_ITEMS: u64 = 120;

/// An item, and the pictures in it: their ids, and what stands for them in its text.
struct Told {
    item: ChatItem,
    pictures: Vec<(String, Option<String>)>,
}

#[derive(Default)]
pub struct Chat {
    /// The number of its first item in the whole conversation.
    start: usize,
    items: Vec<Told>,
    /// Where the pictures are here, by their ids. None for one that can't be had.
    files: HashMap<String, Option<PathBuf>>,
    todos: Vec<TodoItem>,
    settings: AgentSettings,
    /// What it asks, and what the answer has to name it by.
    pub prompt: Option<(String, PendingPrompt)>,
    queue: View,
    /// Those that were sent, but aren't in the conversation yet.
    sent: Vec<(String, String)>,
    /// What was asked for from here, and isn't told of yet.
    asked: Vec<(String, String)>,
}

impl Chat {
    /// Takes what is new. Says whether the conversation itself is.
    pub fn take(&mut self, news: &Value) -> Result<bool> {
        if let Some(settings) = news["settings"].as_object() {
            let text = |name: &str| settings.get(name).and_then(Value::as_str).unwrap_or_default().to_string();
            let number = |name: &str| settings.get(name).and_then(Value::as_u64).unwrap_or(0) as usize;
            self.settings = AgentSettings {
                model: text("model"),
                effort: text("effort"),
                git_branch: text("branch"),
                context_tokens: number("tokens"),
                context_window: number("window"),
                ..Default::default()
            };
        }
        if let Some(todos) = news["todos"].as_array() {
            let todo = |todo: &Value| TodoItem {
                content: text(todo, "text"),
                status: text(todo, "state"),
                active_form: String::new(),
            };
            self.todos = todos.iter().map(todo).collect();
        }
        self.prompt = news["prompt"].as_object().is_some().then(|| prompt(&news["prompt"]));
        (self.queue, self.sent) = queue(&news["queue"]);
        let told = news["queue"]["items"].as_array().into_iter().flatten().map(|item| &item["id"]);
        let told: Vec<_> = told.chain(news["queue"]["done"].as_array().into_iter().flatten()).collect();
        self.asked.retain(|(id, _)| !told.iter().any(|told| *told == id));
        let new = &news["items"];
        if new.is_null() {
            return Ok(false);
        }
        let number = |name: &str| new[name].as_u64().map(|n| n as usize).context("items without a number");
        let (start, from) = (number("start")?, number("from")?);
        // What is left out in front scrolled out of what is asked for.
        if start < self.start || from < self.start || from > self.start + self.items.len() {
            self.items.clear();
            self.start = from;
        } else {
            self.items.truncate(from - self.start);
            self.items.drain(..(start - self.start).min(self.items.len()));
            self.start = start;
        }
        self.items.extend(new["items"].as_array().into_iter().flatten().filter_map(item));
        Ok(true)
    }

    pub fn snapshot(&self) -> TranscriptSnapshot {
        TranscriptSnapshot {
            items: self.items.iter().map(|told| self.with_pictures(told)).collect(),
            todos: self.todos.clone(),
            settings: self.settings.clone(),
            total_items: self.start + self.items.len(),
            ..Default::default()
        }
    }

    /// The pictures that aren't here yet, the last first.
    pub fn missing(&self) -> Option<String> {
        let ids = self.items.iter().rev().flat_map(|told| &told.pictures).map(|(id, _)| id);
        ids.into_iter().find(|id| !self.files.contains_key(*id)).cloned()
    }

    /// Where a picture is now, if it could be had.
    pub fn put(&mut self, id: String, file: Option<PathBuf>) {
        self.files.insert(id, file);
    }

    fn with_pictures(&self, told: &Told) -> ChatItem {
        let mut item = told.item.clone();
        for (id, src) in &told.pictures {
            let Some(Some(file)) = self.files.get(id) else { continue };
            let file = file.to_string_lossy();
            match (&mut item.kind, src) {
                (ChatItemKind::Assistant { text }, Some(src)) => {
                    *text = text.replace(&format!("({src})"), &format!("({file})"));
                    *text = text.replace(&format!("\"{src}\""), &format!("\"{file}\""));
                }
                (ChatItemKind::User { images, .. }, _) => images.push(file.into_owned()),
                (ChatItemKind::Tool(call), _) => call.images.push(file.as_ref().into()),
                _ => {}
            }
        }
        item
    }

    /// The messages that wait over there.
    pub fn queue(&self) -> View {
        self.queue.clone()
    }

    /// Those on their way into the conversation: their ids and words.
    pub fn sent(&self) -> Vec<(&str, &str)> {
        self.sent.iter().chain(&self.asked).map(|(id, text)| (id.as_str(), text.as_str())).collect()
    }

    /// Shows a message from here until the other Karas tells of it.
    pub fn ask(&mut self, id: String, words: String) {
        self.asked.push((id, words));
    }

    /// It didn't get there.
    pub fn take_back(&mut self, id: &str) {
        self.asked.retain(|(asked, _)| asked != id);
    }
}

fn text(of: &Value, name: &str) -> String {
    of[name].as_str().unwrap_or_default().to_string()
}

fn prompt(told: &Value) -> (String, PendingPrompt) {
    let option = |(at, option): (usize, &Value)| PromptOption {
        number: (at + 1).to_string(),
        label: text(option, "label"),
        detail: text(option, "detail"),
        selected: false,
        checked: option["checked"].as_bool(),
    };
    let prompt = PendingPrompt {
        title: text(told, "title"),
        question: text(told, "question"),
        command: told["command"].as_str().map(str::to_string),
        detail_lines: strings(&told["details"]),
        options: told["options"].as_array().into_iter().flatten().enumerate().map(option).collect(),
        submit_label: None,
        hints: None,
        cursor_idx: -1,
        bare: false,
        allow_cancel: told["cancel"] == true,
        space_toggles: false,
    };
    (text(told, "key"), prompt)
}

fn strings(list: &Value) -> Vec<String> {
    list.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
}

fn queue(told: &Value) -> (View, Vec<(String, String)>) {
    let mut view = View { held: told["held"] == true, ..Default::default() };
    let mut sent = Vec::new();
    for item in told["items"].as_array().into_iter().flatten() {
        let (id, words) = (text(item, "id"), text(item, "text"));
        let state = item["state"].as_str().unwrap_or_default();
        if state == "sent" {
            sent.push((id, words));
            continue;
        }
        let file = |name: String| Attachment { path: name.clone(), name };
        if item["edited"].is_string() {
            view.edited.push(id.clone());
        }
        let queued = Queued {
            id,
            text: words,
            attachments: strings(&item["files"]).into_iter().map(file).collect(),
            why: serde_json::from_value::<Option<Why>>(item["why"].clone()).unwrap_or_default(),
            unsure: item["unsure"] == true,
            now: state == "next",
            ..Default::default()
        };
        match state {
            "sending" => view.sending = Some(queued),
            _ => view.waiting.push(queued),
        }
    }
    (view, sent)
}

/// Nothing for a kind that this Karas doesn't know.
fn item(told: &Value) -> Option<Told> {
    let words = || text(told, "text");
    let whole = &told["whole"];
    let kind = match told["kind"].as_str()? {
        "user" => ChatItemKind::User {
            text: words(),
            images: Vec::new(),
            sender: told["sender"].as_str().map(|terminal| SentBy::Session {
                terminal: terminal.to_string(),
                is_task: told["task"] == true,
            }),
            review: None,
        },
        "assistant" => ChatItemKind::Assistant { text: words() },
        "notice" => ChatItemKind::Notice { text: words() },
        "error" => ChatItemKind::Error { text: words() },
        "thinking" => ChatItemKind::Thinking { text: text(whole, "text") },
        "step" => ChatItemKind::Tool(call(told, whole)),
        _ => return None,
    };
    let picture = |of: &Value| Some((of["id"].as_str()?.to_string(), of["src"].as_str().map(str::to_string)));
    Some(Told {
        item: ChatItem { id: text(told, "id"), time: text(told, "time"), kind },
        pictures: told["pictures"].as_array().into_iter().flatten().filter_map(picture).collect(),
    })
}

fn call(told: &Value, whole: &Value) -> ToolCall {
    let count = |name: &str| told[name].as_u64().unwrap_or(0) as usize;
    let diff = |diff: &Value| FileDiff { path: text(diff, "path"), text: text(diff, "text") };
    let agent = |agent: &Value| Subagent {
        id: text(agent, "id"),
        state: match agent["state"].as_str() {
            Some("working") => SubagentState::Running,
            Some("failed") => SubagentState::Failed,
            Some("stopped") => SubagentState::Stopped,
            _ => SubagentState::Done,
        },
        started_ms: agent["started"].as_i64(),
        ended_ms: agent["ended"].as_i64(),
    };
    ToolCall {
        id: text(told, "id"),
        name: text(told, "name"),
        summary: text(told, "summary"),
        input: whole["input"].clone(),
        // What stands for its pictures is of no use without them.
        result: whole["said"].as_str().or(whole["result"].as_str()).map(str::to_string),
        is_error: told["failed"] == true,
        done: told["done"] == true,
        diff_added: count("added"),
        diff_removed: count("removed"),
        diffs: whole["diffs"].as_array().into_iter().flatten().map(diff).collect(),
        started_ms: told["started"].as_i64(),
        ended_ms: told["ended"].as_i64(),
        agents: told["agents"].as_array().into_iter().flatten().map(agent).collect(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn texts(chat: &Chat) -> Vec<String> {
        let words = |item: ChatItem| match item.kind {
            ChatItemKind::Assistant { text } => text,
            _ => "?".into(),
        };
        chat.snapshot().items.into_iter().map(words).collect()
    }

    #[test]
    fn a_conversation_is_put_together_from_what_changed_in_it() {
        let mut chat = Chat::default();
        let mut tell = |start: usize, from: usize, said: &[&str]| {
            let items: Vec<_> = said.iter().map(|s| json!({ "id": s, "kind": "assistant", "text": s })).collect();
            let news = json!({ "items": { "start": start, "from": from, "items": items } });
            assert!(chat.take(&news).unwrap());
            (texts(&chat).join(""), chat.snapshot().total_items)
        };
        assert_eq!(tell(5, 5, &["a", "b"]), ("ab".into(), 7));
        // Also when it comes in several parts.
        assert_eq!(tell(5, 7, &["c"]), ("abc".into(), 8));
        assert_eq!(tell(5, 7, &["C", "d"]), ("abCd".into(), 9));
        // One more at the end, and one less in front.
        assert_eq!(tell(6, 9, &["e"]), ("bCde".into(), 10));
        // It scrolled up.
        assert_eq!(tell(4, 4, &["z", "a", "b"]), ("zab".into(), 7));
        // It was cleared, and begins anew.
        assert_eq!(tell(0, 0, &["n"]), ("n".into(), 1));
        assert!(!chat.take(&json!({ "items": null })).unwrap());
        assert_eq!(texts(&chat), ["n"]);
    }

    #[test]
    fn pictures_take_their_place_once_they_are_here() {
        let mut chat = Chat::default();
        let said = "See ![shelf](a/shelf.png), not a/shelf.png.";
        let items = json!([{ "id": "1", "kind": "assistant", "text": said, "pictures": [{ "id": "p", "src": "a/shelf.png" }] }]);
        chat.take(&json!({ "items": { "start": 0, "from": 0, "items": items } })).unwrap();
        assert_eq!((texts(&chat), chat.missing()), (vec![said.to_string()], Some("p".into())));
        chat.put("p".into(), Some("/tmp/p.png".into()));
        assert_eq!(texts(&chat), ["See ![shelf](/tmp/p.png), not a/shelf.png."]);
        assert_eq!(chat.missing(), None);
    }
}
