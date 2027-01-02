//! What agents are given to work with Karas, when they are started, so nothing is written to their
//! own settings: a hook that asks `Karas topic news` before each of an agent's steps, and an
//! extension for omp and pi that tells which session they are in, what there is of a message they
//! write and how far omp's running commands are. Agents without the hook hear of news from the topic
//! commands they run. A bot's omp also gets one that tells it its memory, see [`crate::bots::briefing`].

use std::fs;

use anyhow::{Context, Result};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::bots::briefing;
use crate::cli::workspace_cli::own_command;
use crate::platform::own_program;
use crate::system::config::{karas_config_dir, load_config, write_file_atomic};
use crate::system::i18n::{resolve_lang, tr};
use crate::transcript::live_dir;

const OMP_TOPICS: &str = include_str!("../../hooks/omp-topics.js");
const LIVE: &str = include_str!("../../hooks/live.js");
const MEMORY: &str = include_str!("../../hooks/omp-memory.js");

/// The arguments that have `agent` tell what it is doing while it does it. pi loads the same
/// extensions as omp.
pub(crate) fn live_args(agent: &str) -> Vec<String> {
    let agent = agent.trim().to_ascii_lowercase();
    if !matches!(agent.as_str(), "omp" | "pi") {
        return Vec::new();
    }
    let text = LIVE
        .replace("\"AGENT\"", &json!(agent).to_string())
        .replace("\"DIR\"", &json!(live_dir().to_string_lossy()).to_string());
    extension(&format!("{agent}-live.js"), &text).unwrap_or_else(|err| {
        log::warn!("{agent} starts without telling what it is doing: {err:#}");
        Vec::new()
    })
}

/// The arguments that give `agent` the news of its topics.
pub(crate) fn topic_args(agent: &str) -> Vec<String> {
    let args = match agent.trim().to_ascii_lowercase().as_str() {
        "omp" => own_program().context("this program can't be found").and_then(|karas| {
            let karas = json!(karas.to_string_lossy()).to_string();
            extension("omp-topics.js", &OMP_TOPICS.replace("\"KARAS\"", &karas))
        }),
        "claude" => claude_settings().map(|settings| vec!["--settings".into(), settings]),
        _ => return Vec::new(),
    };
    args.unwrap_or_else(|err| {
        log::warn!("{agent} starts without news of its topics: {err:#}");
        Vec::new()
    })
}

/// The arguments that have the bot's omp know its memory also with messages that don't come from
/// Karas. Only omp is a bot's.
pub(crate) fn memory_args(agent: &str, bot: &str) -> Vec<String> {
    if !agent.trim().eq_ignore_ascii_case("omp") {
        return Vec::new();
    }
    let args = briefing::last_file(bot).and_then(|last| {
        let karas = own_program().context("this program can't be found")?;
        let lang = resolve_lang(&load_config().0.language);
        let text = MEMORY
            .replace("\"KARAS\"", &json!(karas.to_string_lossy()).to_string())
            .replace("\"BOT\"", &json!(bot).to_string())
            .replace("\"LAST\"", &json!(last.to_string_lossy()).to_string())
            .replace("\"STALE\"", &json!(tr(lang, briefing::STALE, briefing::STALE_ZH)).to_string())
            .replace("\"MISSING\"", &json!(tr(lang, briefing::MISSING, briefing::MISSING_ZH)).to_string());
        extension(&format!("omp-memory-{bot}.js"), &text)
    });
    args.unwrap_or_else(|err| {
        log::warn!("a bot starts without its memory: {err:#}");
        Vec::new()
    })
}

/// Puts what an omp is told in a file, and gives its path. omp reads it again whenever it is
/// started again, and only the core knows until when that is. So it is never removed, and never
/// changed: it is named after its content, which few sessions have to themselves.
pub(crate) fn kept_note(text: &str) -> Result<String> {
    let digest: String = Sha256::digest(text).iter().take(16).map(|b| format!("{b:02x}")).collect();
    let (dir, name) = (karas_config_dir().join("notes"), format!("{digest}.md"));
    let path = dir.join(&name);
    if !fs::read(&path).is_ok_and(|old| old == text.as_bytes()) {
        write_file_atomic(&dir, &name, text.as_bytes())?;
    }
    Ok(path.to_string_lossy().into_owned())
}

fn extension(name: &str, text: &str) -> Result<Vec<String>> {
    let dir = karas_config_dir().join("hooks");
    let path = dir.join(name);
    let args = vec!["--extension".to_string(), path.to_string_lossy().into_owned()];
    if fs::read_to_string(&path).is_ok_and(|old| old == text) {
        return Ok(args);
    }
    fs::create_dir_all(&dir)?;
    // Another agent may be reading it.
    let new = dir.join(format!(".{}", uuid::Uuid::new_v4()));
    fs::write(&new, text)?;
    fs::rename(&new, &path)?;
    Ok(args)
}

fn claude_settings() -> Result<String> {
    let karas = own_command().context("this program can't be found")?;
    let command = format!("{karas} topic news --claude");
    let hook = json!([{ "hooks": [{ "type": "command", "command": command, "timeout": 5 }] }]);
    Ok(json!({ "hooks": { "UserPromptSubmit": hook, "PostToolUse": hook } }).to_string())
}
