//! How an agent hears of its topics while it works: a hook that asks `Karas topic news` before each
//! of its steps. It is given when the agent is started, so nothing is written to the agent's own
//! settings. Agents without one hear of news from the topic commands they run.

use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde_json::json;

use crate::config::karas_config_dir;
use crate::workspace_cli::own_command;

const OMP: &str = include_str!("../hooks/omp-topics.js");

/// The arguments that give `agent` the hook.
pub(crate) fn args(agent: &str) -> Vec<String> {
    let args = match agent.trim().to_ascii_lowercase().as_str() {
        "omp" => omp_extension().map(|path| vec!["--extension".into(), path.to_string_lossy().into()]),
        "claude" => claude_settings().map(|settings| vec!["--settings".into(), settings]),
        _ => return Vec::new(),
    };
    args.unwrap_or_else(|err| {
        log::warn!("{agent} starts without news of its topics: {err:#}");
        Vec::new()
    })
}

fn omp_extension() -> Result<PathBuf> {
    let karas = std::env::current_exe()?;
    let text = OMP.replace("\"KARAS\"", &json!(karas.to_string_lossy()).to_string());
    let dir = karas_config_dir().join("hooks");
    let path = dir.join("omp-topics.js");
    if fs::read_to_string(&path).is_ok_and(|old| old == text) {
        return Ok(path);
    }
    fs::create_dir_all(&dir)?;
    // Another agent may be reading it.
    let new = dir.join(format!(".{}", uuid::Uuid::new_v4()));
    fs::write(&new, text)?;
    fs::rename(&new, &path)?;
    Ok(path)
}

fn claude_settings() -> Result<String> {
    let karas = own_command().context("this program can't be found")?;
    let command = format!("{karas} topic news --claude");
    let hook = json!([{ "hooks": [{ "type": "command", "command": command, "timeout": 5 }] }]);
    Ok(json!({ "hooks": { "UserPromptSubmit": hook, "PostToolUse": hook } }).to_string())
}
