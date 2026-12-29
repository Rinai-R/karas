//! What agents are given to work with Karas, when they are started, so nothing is written to their
//! own settings: a hook that asks `Karas topic news` before each of an agent's steps, and an omp
//! extension that tells how far running commands are. Agents without the hook hear of news from the
//! topic commands they run.

use std::fs;

use anyhow::{Context, Result};
use serde_json::json;

use crate::config::karas_config_dir;
use crate::transcript::live_dir;
use crate::workspace_cli::own_command;

const OMP_TOPICS: &str = include_str!("../hooks/omp-topics.js");
const OMP_LIVE: &str = include_str!("../hooks/omp-live.js");

/// The arguments that have `agent` tell how far its commands are.
pub(crate) fn live_args(agent: &str) -> Vec<String> {
    if !agent.trim().eq_ignore_ascii_case("omp") {
        return Vec::new();
    }
    let text = OMP_LIVE.replace("\"DIR\"", &json!(live_dir().to_string_lossy()).to_string());
    omp_extension("omp-live.js", &text).unwrap_or_else(|err| {
        log::warn!("omp starts without telling how far its commands are: {err:#}");
        Vec::new()
    })
}

/// The arguments that give `agent` the news of its topics.
pub(crate) fn topic_args(agent: &str) -> Vec<String> {
    let args = match agent.trim().to_ascii_lowercase().as_str() {
        "omp" => std::env::current_exe().context("this program can't be found").and_then(|karas| {
            let karas = json!(karas.to_string_lossy()).to_string();
            omp_extension("omp-topics.js", &OMP_TOPICS.replace("\"KARAS\"", &karas))
        }),
        "claude" => claude_settings().map(|settings| vec!["--settings".into(), settings]),
        _ => return Vec::new(),
    };
    args.unwrap_or_else(|err| {
        log::warn!("{agent} starts without news of its topics: {err:#}");
        Vec::new()
    })
}

fn omp_extension(name: &str, text: &str) -> Result<Vec<String>> {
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
