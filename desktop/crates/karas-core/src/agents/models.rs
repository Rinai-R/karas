use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

use chrono::Utc;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

const MODELS_DISK_VERSION: u32 = 2;

const EFFORT_ORDER: &[&str] = &[
    "off",
    "none",
    "minimal",
    "low",
    "medium",
    "high",
    "xhigh",
    "max",
    "ultra",
    "persistent",
];

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AgentModelOption {
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub efforts: Vec<String>,
    #[serde(default)]
    pub has_efforts: bool,
    #[serde(default)]
    pub default_effort: String,
    #[serde(default)]
    pub context_window: usize,
}

impl AgentModelOption {
    pub fn display_name(&self) -> &str {
        if !self.label.is_empty() {
            &self.label
        } else {
            &self.id
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct AgentLaunch {
    pub models: Vec<AgentModelOption>,
    pub efforts: Vec<String>,
    pub current_model: String,
    pub current_effort: String,
}

impl AgentLaunch {
    fn find_model(&self, model_id: &str) -> Option<&AgentModelOption> {
        let id = model_id.trim();
        if id.is_empty() {
            return None;
        }
        if let Some(m) = self.models.iter().find(|m| m.id == id) {
            return Some(m);
        }
        if let Some(m) = self.models.iter().find(|m| m.id.eq_ignore_ascii_case(id)) {
            return Some(m);
        }
        let low = id.to_ascii_lowercase();
        let slash_low = format!("/{low}");
        self.models.iter().find(|m| {
            let ml = m.id.to_ascii_lowercase();
            let slash_ml = format!("/{ml}");
            low.ends_with(&slash_ml)
                || ml.ends_with(&slash_low)
                || (!m.label.is_empty() && m.label.eq_ignore_ascii_case(id))
        })
    }

    /// Resolves the context window size (in tokens) for `model_id`.
    ///
    /// Handles exact match, case-insensitive match, gateway trailing `/<id>` suffix
    /// match (e.g. `magpie/glm-gateway/gemini-4-neon`), label match, `[1m]` suffix
    /// (`1_000_000`), and `claude-*` default (`200_000`).
    pub fn context_window_of(&self, model_id: &str) -> usize {
        let id = model_id.trim();
        if id.is_empty() {
            return 0;
        }
        if let Some(m) = self.models.iter().find(|m| m.id == id && m.context_window > 0) {
            return m.context_window;
        }
        if let Some(m) = self
            .models
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(id) && m.context_window > 0)
        {
            return m.context_window;
        }
        let low = id.to_ascii_lowercase();
        let slash_low = format!("/{low}");
        for m in &self.models {
            if m.context_window == 0 {
                continue;
            }
            let ml = m.id.to_ascii_lowercase();
            let slash_ml = format!("/{ml}");
            if low.ends_with(&slash_ml)
                || ml.ends_with(&slash_low)
                || (!m.label.is_empty() && m.label.eq_ignore_ascii_case(id))
            {
                return m.context_window;
            }
        }
        if low.contains("[1m]") {
            return 1_000_000;
        }
        if low.starts_with("claude-") {
            return 200_000;
        }
        0
    }

    /// Returns the human-friendly model name from the catalog or formatted fallback.
    pub fn model_name(&self, model_id: &str) -> String {
        if let Some(m) = self.find_model(model_id) {
            return m.display_name().to_string();
        }
        model_display_name(model_id)
    }

    /// Returns supported thinking/effort levels for `model_id` (falling back to agent defaults).
    pub fn efforts_for(&self, model_id: &str) -> Vec<String> {
        let target = if !model_id.trim().is_empty() {
            model_id.trim()
        } else {
            self.current_model.as_str()
        };
        if let Some(m) = self.find_model(target) {
            if m.has_efforts {
                return m.efforts.clone();
            }
        }
        self.efforts.clone()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DiskModel {
    id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    group: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    efforts: Option<Vec<String>>,
    #[serde(
        default,
        rename = "defaultEffort",
        skip_serializing_if = "String::is_empty"
    )]
    default_effort: String,
    #[serde(
        default,
        rename = "contextWindow",
        skip_serializing_if = "is_zero_usize"
    )]
    context_window: usize,
}

fn is_zero_usize(v: &usize) -> bool {
    *v == 0
}

impl From<&AgentModelOption> for DiskModel {
    fn from(m: &AgentModelOption) -> Self {
        Self {
            id: m.id.clone(),
            label: m.label.clone(),
            group: m.group.clone(),
            description: m.description.clone(),
            efforts: if m.has_efforts {
                Some(m.efforts.clone())
            } else {
                None
            },
            default_effort: m.default_effort.clone(),
            context_window: m.context_window,
        }
    }
}

impl From<DiskModel> for AgentModelOption {
    fn from(dm: DiskModel) -> Self {
        let (has_efforts, efforts) = match dm.efforts {
            Some(list) => (true, list),
            None => (false, Vec::new()),
        };
        Self {
            id: dm.id,
            label: dm.label,
            group: dm.group,
            description: dm.description,
            efforts,
            has_efforts,
            default_effort: dm.default_effort,
            context_window: dm.context_window,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DiskEntry {
    at: i64,
    models: Vec<DiskModel>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DiskCacheFile {
    version: u32,
    entries: BTreeMap<String, DiskEntry>,
}

/// Instant, zero-subprocess load of an agent's model catalog and current config defaults.
///
/// Reads `~/.config/karas/native/herdr/agent-models-cache.json` (v2) plus local agent
/// config files (`~/.omp/agent/config.yml`, `~/.claude/settings.json`, `~/.codex/config.toml`,
/// `~/.pi/agent/settings.json`, `~/.grok/config.toml`).
pub fn load_agent_models_cached(agent: &str, cwd: &str) -> AgentLaunch {
    let kind = agent.trim().to_ascii_lowercase();
    let home = dirs::home_dir();
    let home_ref = home.as_deref();
    let efforts = default_agent_efforts(&kind);

    let models = match kind.as_str() {
        "claude" => load_claude_models(home_ref, cwd),
        "codex" => load_codex_models_from_disk(home_ref, cwd)
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| read_cached_models_for_agent(&kind, home_ref)),
        "grok" => load_grok_models_from_disk(home_ref)
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| read_cached_models_for_agent(&kind, home_ref)),
        _ => read_cached_models_for_agent(&kind, home_ref),
    };

    let (current_model, current_effort) = read_agent_current_config(&kind, home_ref, cwd, &models);

    AgentLaunch {
        models,
        efforts,
        current_model,
        current_effort,
    }
}

/// Refreshes an agent's model catalog by running its CLI or reading its catalog JSON,
/// persists the v2 disk cache atomically, and returns the updated `AgentLaunch`.
pub fn refresh_agent_models(agent: &str, cwd: &str) -> AgentLaunch {
    let kind = agent.trim().to_ascii_lowercase();
    let home = dirs::home_dir();
    let home_ref = home.as_deref();
    let efforts = default_agent_efforts(&kind);

    let fresh: Option<Vec<AgentModelOption>> = match kind.as_str() {
        "omp" => run_list_command("omp", &["models", "--json"])
            .ok()
            .map(|out| parse_omp_models_json(&out))
            .filter(|m| !m.is_empty()),
        "pi" => run_list_command("pi", &["--list-models"])
            .ok()
            .map(|out| parse_pi_listed_models(&out))
            .filter(|m| !m.is_empty()),
        "agy" => run_list_command("agy", &["models"])
            .ok()
            .map(|out| parse_agy_listed_models(&out))
            .filter(|m| !m.is_empty()),
        "codex" => load_codex_models_from_disk(home_ref, cwd).filter(|m| !m.is_empty()),
        "grok" => load_grok_models_from_disk(home_ref).filter(|m| !m.is_empty()),
        "claude" => Some(load_claude_models(home_ref, cwd)),
        _ => None,
    };

    let models = if let Some(list) = &fresh {
        if let Some(cache_key) = canonical_cache_key(&kind) {
            if let Some(cache_path) = models_cache_path(home_ref) {
                let _ = save_models_disk_cache_entry(&cache_path, cache_key, list);
            }
        }
        list.clone()
    } else {
        load_agent_models_cached(&kind, cwd).models
    };

    let (current_model, current_effort) = read_agent_current_config(&kind, home_ref, cwd, &models);

    AgentLaunch {
        models,
        efforts,
        current_model,
        current_effort,
    }
}

/// Slash command sent to a running agent session to switch its model.
pub fn model_switch_command(agent: &str, model_id: &str) -> Option<String> {
    let id = model_id.trim();
    if id.is_empty() {
        return None;
    }
    match agent.trim().to_ascii_lowercase().as_str() {
        "omp" => Some(format!("/switch {id}")),
        "claude" | "codex" | "agy" | "pi" | "grok" => Some(format!("/model {id}")),
        _ => None,
    }
}

/// Slash command sent to a running agent session to switch its reasoning/thinking effort.
pub fn effort_switch_command(agent: &str, level: &str) -> Option<String> {
    let lv = level.trim();
    if lv.is_empty() {
        return None;
    }
    match agent.trim().to_ascii_lowercase().as_str() {
        "claude" | "agy" | "omp" | "grok" => Some(format!("/effort {lv}")),
        "pi" => Some(format!("/thinking {lv}")),
        "codex" => Some(format!("/model --reasoning={lv}")),
        _ => None,
    }
}

/// Slash command sent to compact a running agent's conversation context.
pub fn compact_command(agent: &str) -> Option<&'static str> {
    match agent.trim().to_ascii_lowercase().as_str() {
        "omp" | "pi" | "claude" | "codex" | "grok" | "agy" | "opencode" => Some("/compact"),
        "hermes" | "qwen" | "qwen-code" => Some("/compress"),
        _ => None,
    }
}

/// Formats token counts compactly (`950`, `1.2k`, `74k`, `1M`, `1.2M`).
pub fn compact_tokens(n: usize) -> String {
    if n < 1_000 {
        return n.to_string();
    }
    if n < 10_000 {
        let s = format!("{:.1}", n as f64 / 1_000.0);
        let trimmed = s.strip_suffix(".0").unwrap_or(&s);
        return format!("{trimmed}k");
    }
    if n < 1_000_000 {
        let rounded = (n as f64 / 1_000.0).round() as usize;
        if rounded >= 1_000 {
            return "1M".to_string();
        }
        return format!("{rounded}k");
    }
    let s = format!("{:.1}", n as f64 / 1_000_000.0);
    let trimmed = s.strip_suffix(".0").unwrap_or(&s);
    format!("{trimmed}M")
}

/// Formats an integer with ASCII comma thousands separators (`123456` -> `"123,456"`).
pub fn format_thousands(n: usize) -> String {
    let digits = n.to_string();
    let len = digits.len();
    if len <= 3 {
        return digits;
    }
    let mut out = String::with_capacity(len + (len - 1) / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Orders thinking/effort levels from least to most, preserving relative order for unknown names.
pub fn order_efforts(levels: &[String]) -> Vec<String> {
    let mut out = levels.to_vec();
    out.sort_by_key(|lv| {
        EFFORT_ORDER
            .iter()
            .position(|&known| known.eq_ignore_ascii_case(lv))
            .unwrap_or(EFFORT_ORDER.len())
    });
    out
}

/// Parses `omp models --json` stdout into chat `AgentModelOption`s.
pub fn parse_omp_models_json(text: &str) -> Vec<AgentModelOption> {
    let slice = match text.find('{') {
        Some(idx) => &text[idx..],
        None => return Vec::new(),
    };
    let Ok(val) = serde_json::from_str::<Value>(slice) else {
        return Vec::new();
    };
    let Some(models) = val.get("models").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(models.len());
    let mut seen = HashSet::new();

    for item in models {
        let Some(obj) = item.as_object() else { continue };
        if let Some(kind) = obj.get("kind").and_then(Value::as_str) {
            if kind != "chat" {
                continue;
            }
        }
        let id = obj
            .get("selector")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| obj.get("id").and_then(Value::as_str))
            .unwrap_or("")
            .trim()
            .to_string();
        if id.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        let label = obj
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|&name| !name.is_empty() && name != id)
            .unwrap_or("")
            .to_string();
        let group = obj
            .get("provider")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();

        let (has_efforts, efforts) = if obj.get("reasoning").and_then(Value::as_bool) == Some(false)
        {
            (true, Vec::new())
        } else if let Some(arr) = obj.get("thinking").and_then(Value::as_array) {
            let list = arr
                .iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .collect();
            (true, list)
        } else {
            (false, Vec::new())
        };

        let context_window = json_usize(obj.get("contextWindow"))
            .or_else(|| json_usize(obj.get("context_window")))
            .unwrap_or(0);

        out.push(AgentModelOption {
            id,
            label,
            group,
            description: String::new(),
            efforts,
            has_efforts,
            default_effort: String::new(),
            context_window,
        });
    }
    out
}

/// Parses Codex's `models_cache.json` / `model_catalog_json` payload.
pub fn parse_codex_catalog(bytes: &[u8]) -> Vec<AgentModelOption> {
    let Ok(val) = serde_json::from_slice::<Value>(bytes) else {
        return Vec::new();
    };
    let Some(models) = val.get("models").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in models {
        let Some(obj) = item.as_object() else { continue };
        let slug = obj
            .get("slug")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if slug.is_empty() {
            continue;
        }
        if let Some(vis) = obj.get("visibility") {
            if vis.as_str() != Some("list") {
                continue;
            }
        }
        let label = obj
            .get("display_name")
            .and_then(Value::as_str)
            .filter(|&name| !name.is_empty() && name != slug)
            .unwrap_or("")
            .to_string();
        let description = obj
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let (has_efforts, efforts) =
            if let Some(levels) = obj.get("supported_reasoning_levels").and_then(Value::as_array) {
                let list = levels
                    .iter()
                    .filter_map(|l| l.get("effort").and_then(Value::as_str))
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .collect();
                (true, list)
            } else {
                (false, Vec::new())
            };
        let default_effort = obj
            .get("default_reasoning_level")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let context_window = json_usize(obj.get("context_window")).unwrap_or(0);

        out.push(AgentModelOption {
            id: slug,
            label,
            group: String::new(),
            description,
            efforts,
            has_efforts,
            default_effort,
            context_window,
        });
    }
    out
}

/// Parses Grok Build's `models_cache.json` payload.
pub fn parse_grok_catalog(bytes: &[u8]) -> Vec<AgentModelOption> {
    let Ok(val) = serde_json::from_slice::<Value>(bytes) else {
        return Vec::new();
    };
    let Some(models) = val.get("models").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (key, entry) in models {
        let Some(info) = entry.get("info").and_then(Value::as_object) else {
            continue;
        };
        if info.get("hidden").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let id = info
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(key.as_str())
            .to_string();
        let label = info
            .get("name")
            .and_then(Value::as_str)
            .filter(|&name| !name.is_empty() && name != id)
            .unwrap_or("")
            .to_string();
        let description = info
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let mut has_efforts = false;
        let mut efforts = Vec::new();
        let mut default_effort = String::new();

        if info
            .get("supports_reasoning_effort")
            .and_then(Value::as_bool)
            == Some(false)
        {
            has_efforts = true;
        } else if let Some(levels) = info.get("reasoning_efforts").and_then(Value::as_array) {
            if !levels.is_empty() {
                has_efforts = true;
                for l in levels {
                    let eff = l
                        .get("value")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .or_else(|| l.get("id").and_then(Value::as_str))
                        .unwrap_or("");
                    if !eff.is_empty() {
                        efforts.push(eff.to_string());
                    }
                    if l.get("default").and_then(Value::as_bool) == Some(true)
                        && default_effort.is_empty()
                    {
                        if let Some(v) = l.get("value").and_then(Value::as_str) {
                            default_effort = v.to_string();
                        }
                    }
                }
                efforts = order_efforts(&efforts);
            }
        }
        if default_effort.is_empty() {
            if let Some(v) = info.get("reasoning_effort").and_then(Value::as_str) {
                default_effort = v.to_string();
            }
        }
        if efforts.is_empty() {
            default_effort.clear();
        }
        let context_window = json_usize(info.get("context_window"))
            .or_else(|| json_usize(info.get("contextWindow")))
            .unwrap_or(0);

        out.push(AgentModelOption {
            id,
            label,
            group: String::new(),
            description,
            efforts,
            has_efforts,
            default_effort,
            context_window,
        });
    }
    out
}

/// Parses `pi --list-models` tabular output (`provider  model  context  ...`).
pub fn parse_pi_listed_models(text: &str) -> Vec<AgentModelOption> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut thinking_col: Option<usize> = None;
    let mut ctx_col: Option<usize> = None;

    for raw_line in text.lines() {
        let fields: Vec<&str> = raw_line.trim_end_matches('\r').split_whitespace().collect();
        if fields.len() >= 2 && fields[0] == "provider" && fields[1] == "model" {
            thinking_col = fields.iter().position(|&f| f == "thinking");
            ctx_col = fields.iter().position(|&f| f == "context");
            continue;
        }
        if fields.len() < 2 {
            continue;
        }
        let id = format!("{}/{}", fields[0], fields[1]);
        if !seen.insert(id.clone()) {
            continue;
        }
        let (has_efforts, efforts) =
            if thinking_col.is_some_and(|i| i > 1 && fields.get(i) == Some(&"no")) {
                (true, Vec::new())
            } else {
                (false, Vec::new())
            };
        let context_window = ctx_col
            .filter(|&i| i > 1)
            .and_then(|i| fields.get(i))
            .map(|tok| parse_context_size_token(tok))
            .unwrap_or(0);

        out.push(AgentModelOption {
            id,
            label: fields[1].to_string(),
            group: fields[0].to_string(),
            description: String::new(),
            efforts,
            has_efforts,
            default_effort: String::new(),
            context_window,
        });
    }
    out
}

/// Parses `agy models` tab-separated output (`id\tname`).
pub fn parse_agy_listed_models(text: &str) -> Vec<AgentModelOption> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw_line in text.lines() {
        let line = raw_line.trim_end_matches('\r');
        let Some((left, right)) = line.split_once('\t') else {
            continue;
        };
        let id = left.trim();
        let label = right.trim();
        if id.is_empty()
            || id.chars().any(char::is_whitespace)
            || !seen.insert(id.to_string())
        {
            continue;
        }
        out.push(AgentModelOption {
            id: id.to_string(),
            label: if label != id {
                label.to_string()
            } else {
                String::new()
            },
            ..Default::default()
        });
    }
    out
}

fn default_agent_efforts(agent: &str) -> Vec<String> {
    let list: &[&str] = match agent {
        "claude" | "agy" => &["low", "medium", "high", "xhigh", "max"],
        "codex" | "grok" => &["low", "medium", "high", "xhigh"],
        "pi" | "omp" => &["off", "minimal", "low", "medium", "high", "xhigh", "max"],
        _ => &[],
    };
    list.iter().map(|&s| s.to_string()).collect()
}

fn canonical_cache_key(agent: &str) -> Option<&'static str> {
    match agent {
        "omp" => Some("omp models --json"),
        "pi" => Some("pi --list-models"),
        "agy" => Some("agy models"),
        "codex" => Some("codex"),
        "grok" => Some("grok"),
        _ => None,
    }
}

fn cache_lookup_keys(agent: &str) -> Vec<&str> {
    match agent {
        "omp" => vec!["omp models --json", "omp"],
        "pi" => vec!["pi --list-models", "pi"],
        "agy" => vec!["agy models", "agy"],
        other => vec![other],
    }
}

fn models_cache_path(home: Option<&Path>) -> Option<PathBuf> {
    home.map(|h| h.join(".config/karas/native/herdr/agent-models-cache.json"))
}

fn read_cached_models_for_agent(agent: &str, home: Option<&Path>) -> Vec<AgentModelOption> {
    let Some(path) = models_cache_path(home) else {
        return Vec::new();
    };
    let Ok(bytes) = std::fs::read(&path) else {
        return Vec::new();
    };
    let Ok(cache) = serde_json::from_slice::<DiskCacheFile>(&bytes) else {
        return Vec::new();
    };
    if cache.version != MODELS_DISK_VERSION {
        return Vec::new();
    }
    for key in cache_lookup_keys(agent) {
        if let Some(entry) = cache.entries.get(key) {
            let list: Vec<AgentModelOption> = entry
                .models
                .iter()
                .filter(|m| !m.id.is_empty())
                .cloned()
                .map(AgentModelOption::from)
                .collect();
            if !list.is_empty() {
                return list;
            }
        }
    }
    Vec::new()
}

fn save_models_disk_cache_entry(
    path: &Path,
    key: &str,
    models: &[AgentModelOption],
) -> anyhow::Result<()> {
    if models.is_empty() {
        return Ok(());
    }
    let mut cache = std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<DiskCacheFile>(&b).ok())
        .filter(|c| c.version == MODELS_DISK_VERSION)
        .unwrap_or(DiskCacheFile {
            version: MODELS_DISK_VERSION,
            entries: BTreeMap::new(),
        });

    cache.entries.insert(
        key.to_string(),
        DiskEntry {
            at: Utc::now().timestamp_millis(),
            models: models.iter().map(DiskModel::from).collect(),
        },
    );

    let payload = serde_json::to_vec(&cache)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp_name = format!(
        ".agent-models-{}-{}.tmp",
        std::process::id(),
        Uuid::new_v4()
    );
    let tmp_path = path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(tmp_name);

    {
        let mut f = std::fs::File::create(&tmp_path)?;
        f.write_all(&payload)?;
        f.sync_all()?;
    }
    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    Ok(())
}

fn built_in_claude_models() -> Vec<AgentModelOption> {
    let items: &[(&str, &str, usize)] = &[
        ("opus", "Opus", 200_000),
        ("sonnet", "Sonnet", 200_000),
        ("haiku", "Haiku", 200_000),
        ("fable", "Fable", 200_000),
        ("opusplan", "Opus Plan Mode", 200_000),
        ("opus[1m]", "Opus (1M context)", 1_000_000),
        ("sonnet[1m]", "Sonnet (1M context)", 1_000_000),
    ];
    items
        .iter()
        .map(|&(id, label, cw)| AgentModelOption {
            id: id.to_string(),
            label: label.to_string(),
            context_window: cw,
            ..Default::default()
        })
        .collect()
}

fn load_claude_models(home: Option<&Path>, cwd: &str) -> Vec<AgentModelOption> {
    let mut out = built_in_claude_models();
    let layers = read_claude_settings_layers(home, cwd);
    let mut seen: HashSet<String> = out.iter().map(|m| m.id.to_ascii_lowercase()).collect();

    for layer in &layers {
        if let Some(env_obj) = layer.get("env").and_then(Value::as_object) {
            for (alias, env_key) in [
                ("opus", "ANTHROPIC_DEFAULT_OPUS_MODEL"),
                ("sonnet", "ANTHROPIC_DEFAULT_SONNET_MODEL"),
                ("haiku", "ANTHROPIC_DEFAULT_HAIKU_MODEL"),
            ] {
                if let Some(target) = env_obj
                    .get(env_key)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if let Some(entry) = out.iter_mut().find(|m| m.id == alias) {
                        entry.label = format!(
                            "{} · {}",
                            entry.label.split(" · ").next().unwrap_or(&entry.label),
                            model_display_name(target)
                        );
                    }
                }
            }
        }

        if let Some(picker) = layer.get("modelPicker").and_then(Value::as_object) {
            if let Some(rows) = picker.get("models").and_then(Value::as_array) {
                for row in rows {
                    let Some(id) = row
                        .get("model")
                        .or_else(|| row.get("id"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    else {
                        continue;
                    };
                    if !seen.insert(id.to_ascii_lowercase()) {
                        continue;
                    }
                    let label = row
                        .get("label")
                        .or_else(|| row.get("name"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let cw = json_usize(row.get("contextWindow"))
                        .or_else(|| json_usize(row.get("context_window")))
                        .unwrap_or_else(|| {
                            if id.to_ascii_lowercase().contains("[1m]") {
                                1_000_000
                            } else if id.to_ascii_lowercase().starts_with("claude-") {
                                200_000
                            } else {
                                0
                            }
                        });
                    out.push(AgentModelOption {
                        id: id.to_string(),
                        label,
                        context_window: cw,
                        ..Default::default()
                    });
                }
            }
        }
    }

    out
}

fn load_codex_models_from_disk(home: Option<&Path>, cwd: &str) -> Option<Vec<AgentModelOption>> {
    for path in codex_catalog_paths(home, cwd) {
        if let Ok(bytes) = std::fs::read(&path) {
            let parsed = parse_codex_catalog(&bytes);
            if !parsed.is_empty() {
                return Some(parsed);
            }
        }
    }
    None
}

fn load_grok_models_from_disk(home: Option<&Path>) -> Option<Vec<AgentModelOption>> {
    let grok_home = grok_home_dir(home)?;
    let bytes = std::fs::read(grok_home.join("models_cache.json")).ok()?;
    let parsed = parse_grok_catalog(&bytes);
    if parsed.is_empty() {
        None
    } else {
        Some(parsed)
    }
}

fn read_agent_current_config(
    agent: &str,
    home: Option<&Path>,
    cwd: &str,
    models: &[AgentModelOption],
) -> (String, String) {
    match agent {
        "omp" => read_omp_current(home, cwd),
        "claude" => read_claude_current(home, cwd),
        "codex" => read_codex_current(home, cwd, models),
        "pi" => read_pi_current(home, cwd),
        "grok" => read_grok_current(home, cwd),
        _ => (String::new(), String::new()),
    }
}

fn read_omp_current(home: Option<&Path>, cwd: &str) -> (String, String) {
    let Some(h) = home else {
        return (String::new(), String::new());
    };
    let profile = std::env::var("OMP_PROFILE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            std::env::var("PI_PROFILE")
                .ok()
                .filter(|s| !s.trim().is_empty())
        });
    let env_dir = std::env::var("PI_CODING_AGENT_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty());

    let agent_dir = if let Some(p) = profile {
        h.join(".omp/profiles").join(p.trim()).join("agent")
    } else if let Some(d) = env_dir {
        expand_tilde(d.trim(), Some(h))
    } else {
        h.join(".omp/agent")
    };

    let mut files = Vec::new();
    for cand in [agent_dir.join("config.yml"), agent_dir.join("config.yaml")] {
        if cand.is_file() {
            files.push(cand);
            break;
        }
    }
    if !cwd.trim().is_empty() {
        let base = Path::new(cwd.trim()).join(".omp");
        for cand in [base.join("config.yml"), base.join("config.yaml")] {
            if cand.is_file() {
                files.push(cand);
                break;
            }
        }
    }

    if files.is_empty() {
        return (String::new(), String::new());
    }

    let mut default_role = String::new();
    let mut default_thinking = String::new();
    let mut saw_file = false;

    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        saw_file = true;
        let parsed = parse_omp_yaml(&text);
        if let Some(role) = parsed.default_role {
            default_role = role;
        }
        if let Some(thinking) = parsed.default_thinking {
            default_thinking = thinking;
        }
    }

    if !saw_file {
        return (String::new(), String::new());
    }

    let mut model = default_role;
    let mut role_effort = String::new();
    if let Some(colon) = model.rfind(':') {
        if colon > 0 {
            let suffix = model[colon + 1..].trim().to_ascii_lowercase();
            if matches!(
                suffix.as_str(),
                "off" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max" | "auto"
            ) {
                model = model[..colon].trim().to_string();
                role_effort = suffix;
            }
        }
    }

    let effort = if !role_effort.is_empty() {
        role_effort
    } else if !default_thinking.is_empty() {
        default_thinking
    } else {
        "high".to_string()
    };

    (model, effort)
}

struct OmpYamlFields {
    default_role: Option<String>,
    default_thinking: Option<String>,
}

fn parse_omp_yaml(text: &str) -> OmpYamlFields {
    let mut default_role = None;
    let mut default_thinking = None;
    let mut in_model_roles = false;
    let mut roles_indent: Option<usize> = None;

    let clean = text.trim_start_matches('\u{FEFF}');
    for raw in clean.lines() {
        let line = raw.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        if indent == 0 {
            in_model_roles = false;
            roles_indent = None;
            let Some((key, rest)) = trimmed.split_once(':') else {
                continue;
            };
            let key = key.trim();
            let rest = rest.trim();
            match key {
                "defaultThinkingLevel" => {
                    default_thinking = Some(unquote_yaml_scalar(rest).to_ascii_lowercase());
                }
                "modelRoles" => {
                    if rest.starts_with('{') {
                        if let Some(val) = extract_inline_yaml_default(rest) {
                            default_role = Some(val);
                        }
                    } else if rest.is_empty() || rest.starts_with('#') {
                        in_model_roles = true;
                    }
                }
                _ => {}
            }
            continue;
        }
        if in_model_roles {
            let expected = *roles_indent.get_or_insert(indent);
            if indent != expected {
                continue;
            }
            if let Some((k, rest)) = trimmed.split_once(':') {
                let k_clean = k.trim().trim_matches(['"', '\'']);
                if k_clean == "default" {
                    default_role = Some(unquote_yaml_scalar(rest));
                }
            }
        }
    }

    OmpYamlFields {
        default_role,
        default_thinking,
    }
}

fn unquote_yaml_scalar(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    let bytes = s.as_bytes();
    if bytes[0] == b'"' || bytes[0] == b'\'' {
        let quote = bytes[0];
        let mut out = String::new();
        let mut chars = s[1..].chars();
        while let Some(ch) = chars.next() {
            if quote == b'"' && ch == '\\' {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            } else if ch as u8 == quote {
                break;
            } else {
                out.push(ch);
            }
        }
        return out.trim().to_string();
    }
    let no_comment = match s.find(" #") {
        Some(idx) => s[..idx].trim(),
        None => s,
    };
    if no_comment == "null" || no_comment == "~" {
        return String::new();
    }
    no_comment.to_string()
}

fn extract_inline_yaml_default(inline: &str) -> Option<String> {
    let inner = inline.trim().trim_start_matches('{').trim_end_matches('}');
    for part in inner.split(',') {
        let Some((k, v)) = part.split_once(':') else {
            continue;
        };
        let k_clean = k.trim().trim_matches(['"', '\'']);
        if k_clean == "default" {
            return Some(unquote_yaml_scalar(v));
        }
    }
    None
}

fn read_claude_settings_layers(home: Option<&Path>, cwd: &str) -> Vec<Value> {
    let mut paths = Vec::new();
    if let Ok(custom) = std::env::var("CLAUDE_CONFIG_DIR") {
        if !custom.trim().is_empty() {
            paths.push(expand_tilde(custom.trim(), home).join("settings.json"));
        }
    } else if let Some(h) = home {
        paths.push(h.join(".claude/settings.json"));
    }
    if !cwd.trim().is_empty() {
        let base = Path::new(cwd.trim()).join(".claude");
        paths.push(base.join("settings.json"));
        paths.push(base.join("settings.local.json"));
    }

    paths
        .into_iter()
        .filter_map(|p| std::fs::read(&p).ok())
        .filter_map(|b| serde_json::from_slice::<Value>(&b).ok())
        .collect()
}

fn read_claude_current(home: Option<&Path>, cwd: &str) -> (String, String) {
    let layers = read_claude_settings_layers(home, cwd);
    let mut model = String::new();
    let mut effort = String::new();
    let mut env_model = std::env::var("ANTHROPIC_MODEL").unwrap_or_default();
    let mut env_default_model = std::env::var("ANTHROPIC_DEFAULT_MODEL").unwrap_or_default();
    let mut model_efforts: HashMap<String, String> = HashMap::new();

    for layer in &layers {
        if let Some(m) = layer
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            model = m.to_string();
        }
        if let Some(e) = layer
            .get("effortLevel")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unset"))
        {
            effort = e.to_ascii_lowercase();
        }
        if let Some(env_obj) = layer.get("env").and_then(Value::as_object) {
            if let Some(v) = env_obj.get("ANTHROPIC_MODEL").and_then(Value::as_str) {
                env_model = v.trim().to_string();
            }
            if let Some(v) = env_obj
                .get("ANTHROPIC_DEFAULT_MODEL")
                .and_then(Value::as_str)
            {
                env_default_model = v.trim().to_string();
            }
        }
        if let Some(ms) = layer.get("modelSettings").and_then(Value::as_object) {
            for (k, v) in ms {
                if let Some(lv) = v
                    .get("effortLevel")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unset"))
                {
                    model_efforts.insert(k.to_ascii_lowercase(), lv.to_ascii_lowercase());
                }
            }
        }
    }

    if model.is_empty()
        && !env_model.trim().is_empty()
        && !env_model.trim().eq_ignore_ascii_case("default")
    {
        model = env_model.trim().to_string();
    }
    if model.is_empty()
        && !env_default_model.trim().is_empty()
        && !env_default_model.trim().eq_ignore_ascii_case("default")
        && !env_default_model.trim().eq_ignore_ascii_case("inherit")
    {
        model = env_default_model.trim().to_string();
    }
    if effort.is_empty() && !model.is_empty() {
        if let Some(lv) = model_efforts.get(&model.to_ascii_lowercase()) {
            effort = lv.clone();
        }
    }

    (model, effort)
}

fn codex_home_dir(home: Option<&Path>) -> Option<PathBuf> {
    if let Ok(raw) = std::env::var("CODEX_HOME") {
        let t = raw.trim();
        if !t.is_empty() {
            return Some(expand_tilde(t, home));
        }
    }
    home.map(|h| h.join(".codex"))
}

fn codex_catalog_paths(home: Option<&Path>, cwd: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let (_, merged) = read_codex_toml_layers(home, cwd);
    let profile = merged
        .get("")
        .and_then(|t| t.get("profile"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let catalog_raw = if !profile.is_empty() {
        merged
            .get(&format!("profiles.{profile}"))
            .and_then(|t| t.get("model_catalog_json"))
            .or_else(|| merged.get("").and_then(|t| t.get("model_catalog_json")))
    } else {
        merged.get("").and_then(|t| t.get("model_catalog_json"))
    };
    if let Some(raw) = catalog_raw.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        out.push(expand_tilde(raw, home));
    }
    if let Some(ch) = codex_home_dir(home) {
        out.push(ch.join("models_cache.json"));
    }
    out
}

fn read_codex_toml_layers(
    home: Option<&Path>,
    cwd: &str,
) -> (Option<PathBuf>, HashMap<String, HashMap<String, String>>) {
    let codex_home = codex_home_dir(home);
    let mut merged: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut files = Vec::new();
    if let Some(ch) = &codex_home {
        files.push(ch.join("config.toml"));
    }
    if !cwd.trim().is_empty() {
        files.push(Path::new(cwd.trim()).join(".codex/config.toml"));
    }
    for path in files {
        if let Ok(text) = std::fs::read_to_string(&path) {
            for (section, kvs) in parse_toml_strings(&text) {
                let target = merged.entry(section).or_default();
                for (k, v) in kvs {
                    target.insert(k, v);
                }
            }
        }
    }
    (codex_home, merged)
}

fn read_codex_current(
    home: Option<&Path>,
    cwd: &str,
    models: &[AgentModelOption],
) -> (String, String) {
    let (_, merged) = read_codex_toml_layers(home, cwd);
    let top = merged.get("");
    let profile = top
        .and_then(|t| t.get("profile"))
        .map(|s| s.trim())
        .unwrap_or("");
    let prof_table = if !profile.is_empty() {
        merged.get(&format!("profiles.{profile}"))
    } else {
        None
    };

    let pick = |key: &str| -> String {
        prof_table
            .and_then(|t| t.get(key))
            .or_else(|| top.and_then(|t| t.get(key)))
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };

    let mut model = pick("model");
    if model.is_empty() {
        if let Some(first) = models.first() {
            model = first.id.clone();
        }
    }
    let effort = pick("model_reasoning_effort").to_ascii_lowercase();
    (model, effort)
}

fn read_pi_current(home: Option<&Path>, cwd: &str) -> (String, String) {
    let agent_dir = std::env::var("PI_CODING_AGENT_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(|d| expand_tilde(d.trim(), home))
        .or_else(|| home.map(|h| h.join(".pi/agent")));

    let mut paths = Vec::new();
    if let Some(dir) = agent_dir {
        paths.push(dir.join("settings.json"));
    }
    if !cwd.trim().is_empty() {
        paths.push(Path::new(cwd.trim()).join(".pi/settings.json"));
    }

    let mut provider = String::new();
    let mut model = String::new();
    let mut default_thinking = String::new();
    let mut per_model_thinking: HashMap<String, String> = HashMap::new();

    for path in paths {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let Ok(val) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        if let Some(p) = val
            .get("defaultProvider")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            provider = p.to_string();
        }
        if let Some(m) = val
            .get("defaultModel")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            model = m.to_string();
        }
        if let Some(t) = val
            .get("defaultThinkingLevel")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            default_thinking = t.to_ascii_lowercase();
        }
        if let Some(map) = val.get("modelThinkingLevels").and_then(Value::as_object) {
            for (k, v) in map {
                if let Some(lv) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    per_model_thinking.insert(k.to_string(), lv.to_ascii_lowercase());
                }
            }
        }
    }

    let full_model = if !provider.is_empty() && !model.is_empty() && !model.contains('/') {
        format!("{provider}/{model}")
    } else {
        model
    };

    let effort = per_model_thinking
        .get(&full_model)
        .cloned()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            if !default_thinking.is_empty() {
                Some(default_thinking)
            } else if !full_model.is_empty() {
                Some("medium".to_string())
            } else {
                None
            }
        })
        .unwrap_or_default();

    (full_model, effort)
}

fn grok_home_dir(home: Option<&Path>) -> Option<PathBuf> {
    if let Ok(raw) = std::env::var("GROK_HOME") {
        let t = raw.trim();
        if !t.is_empty() {
            return Some(expand_tilde(t, home));
        }
    }
    home.map(|h| h.join(".grok"))
}

fn read_grok_current(home: Option<&Path>, cwd: &str) -> (String, String) {
    let mut files = Vec::new();
    if let Some(gh) = grok_home_dir(home) {
        files.push(gh.join("managed_config.toml"));
        files.push(gh.join("config.toml"));
    }
    if !cwd.trim().is_empty() {
        files.push(Path::new(cwd.trim()).join(".grok/config.toml"));
    }

    let mut model = String::new();
    let mut effort = String::new();
    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let parsed = parse_toml_strings(&text);
        if let Some(models_tbl) = parsed.get("models") {
            if let Some(m) = models_tbl.get("default").map(|s| s.trim()).filter(|s| !s.is_empty()) {
                model = m.to_string();
            }
            if let Some(e) = models_tbl
                .get("default_reasoning_effort")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
            {
                effort = e.to_ascii_lowercase();
            }
        }
    }
    (model, effort)
}

fn parse_toml_strings(text: &str) -> HashMap<String, HashMap<String, String>> {
    let mut out: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut section = String::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && !line.starts_with("[[") {
            if let Some(end) = line.find(']') {
                section = line[1..end]
                    .split('.')
                    .map(|seg| seg.trim().trim_matches(['"', '\'']))
                    .collect::<Vec<_>>()
                    .join(".");
            }
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim().trim_matches(['"', '\'']).to_string();
            if key.is_empty() {
                continue;
            }
            let val = unquote_toml_string(v.trim());
            if let Some(s) = val {
                out.entry(section.clone()).or_default().insert(key, s);
            }
        }
    }
    out
}

fn unquote_toml_string(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    if bytes[0] == b'"' {
        let mut out = String::new();
        let mut chars = raw[1..].chars();
        while let Some(ch) = chars.next() {
            match ch {
                '\\' => {
                    if let Some(esc) = chars.next() {
                        out.push(esc);
                    }
                }
                '"' => return Some(out),
                other => out.push(other),
            }
        }
        return Some(out);
    }
    if bytes[0] == b'\'' {
        let end = raw[1..].find('\'')?;
        return Some(raw[1..1 + end].to_string());
    }
    None
}

fn model_display_name(model: &str) -> String {
    static CLAUDE_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^claude-([a-z]+)-(\d+)(?:-(\d{1,2}))?(?:-\d{8})?(\[1m\])?$")
            .expect("valid claude model regex")
    });
    let trimmed = model.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some(caps) = CLAUDE_RE.captures(trimmed) {
        let family = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        let major = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        let minor = caps.get(3).map(|m| m.as_str());
        let one_m = caps.get(4).is_some();

        let mut name = String::new();
        let mut chars = family.chars();
        if let Some(first) = chars.next() {
            name.extend(first.to_uppercase());
            name.push_str(&chars.as_str().to_ascii_lowercase());
        }
        let mut out = if let Some(min) = minor {
            format!("{name} {major}.{min}")
        } else {
            format!("{name} {major}")
        };
        if one_m {
            out.push_str(" (1M)");
        }
        return out;
    }

    let low = trimmed.to_ascii_lowercase();
    let (base, one_m) = match low.strip_suffix("[1m]") {
        Some(b) => (b, true),
        None => (low.as_str(), false),
    };
    let alias_label = match base {
        "opus" => Some("Opus"),
        "sonnet" => Some("Sonnet"),
        "haiku" => Some("Haiku"),
        "fable" => Some("Fable"),
        _ => None,
    };
    if let Some(lbl) = alias_label {
        return if one_m {
            format!("{lbl} (1M)")
        } else {
            lbl.to_string()
        };
    }

    trimmed.to_string()
}

fn parse_context_size_token(token: &str) -> usize {
    let s = token.trim().to_ascii_uppercase();
    if s.is_empty() {
        return 0;
    }
    let (num_str, mult) = if let Some(n) = s.strip_suffix('M') {
        (n, 1_000_000.0)
    } else if let Some(n) = s.strip_suffix('K') {
        (n, 1_000.0)
    } else {
        (s.as_str(), 1.0)
    };
    match num_str.parse::<f64>() {
        Ok(f) if f.is_finite() && f > 0.0 => (f * mult) as usize,
        _ => 0,
    }
}

fn json_usize(v: Option<&Value>) -> Option<usize> {
    let val = v?;
    if let Some(u) = val.as_u64() {
        if u > 0 {
            return usize::try_from(u).ok();
        }
    }
    if let Some(f) = val.as_f64() {
        if f.is_finite() && f > 0.0 {
            return Some(f as usize);
        }
    }
    None
}

fn run_list_command(bin_name: &str, args: &[&str]) -> anyhow::Result<String> {
    let path_dirs = augmented_path_dirs();
    let resolved = find_executable(bin_name, &path_dirs)
        .unwrap_or_else(|| PathBuf::from(bin_name));
    let joined_path = std::env::join_paths(&path_dirs)?;

    let mut cmd = Command::new(&resolved);
    cmd.args(args).env("PATH", joined_path);
    if bin_name == "agy" {
        cmd.env("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
    }
    let output = cmd.output()?;
    if !output.status.success() && output.stdout.is_empty() {
        anyhow::bail!("{bin_name} exited with status {}", output.status);
    }
    let slice = if output.stdout.len() > 8 * 1024 * 1024 {
        &output.stdout[..8 * 1024 * 1024]
    } else {
        &output.stdout
    };
    Ok(String::from_utf8_lossy(slice).into_owned())
}

fn augmented_path_dirs() -> Vec<PathBuf> {
    let mut dirs_out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |p: PathBuf| {
        if seen.insert(p.clone()) {
            dirs_out.push(p);
        }
    };
    if let Ok(path_env) = std::env::var("PATH") {
        for d in std::env::split_paths(&path_env) {
            if !d.as_os_str().is_empty() {
                push(d);
            }
        }
    }
    for sys in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"] {
        push(PathBuf::from(sys));
    }
    if let Some(home) = dirs::home_dir() {
        for rel in [
            ".local/bin",
            ".bun/bin",
            ".cargo/bin",
            ".npm-global/bin",
            ".volta/bin",
            ".antigravity/bin",
            "bin",
        ] {
            push(home.join(rel));
        }
    }
    dirs_out
}

fn find_executable(name: &str, dirs_list: &[PathBuf]) -> Option<PathBuf> {
    if name == "agy" {
        if let Ok(explicit) = std::env::var("AGY_BIN") {
            let p = PathBuf::from(explicit.trim());
            if is_executable(&p) {
                return Some(p);
            }
        }
    }
    for dir in dirs_list {
        let cand = dir.join(name);
        if is_executable(&cand) {
            return Some(cand);
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

fn expand_tilde(raw: &str, home: Option<&Path>) -> PathBuf {
    if let Some(h) = home {
        if raw == "~" {
            return h.to_path_buf();
        }
        if let Some(rest) = raw.strip_prefix("~/") {
            return h.join(rest);
        }
    }
    PathBuf::from(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_omp_models_json_parses_chat_models_and_context_windows() {
        let sample = r#"
Some log prefix before JSON
{
  "models": [
    {
      "provider": "deepseek",
      "kind": "chat",
      "id": "deepseek-flash",
      "selector": "deepseek/deepseek-flash",
      "name": "DeepSeek-V4.1-Flash",
      "contextWindow": 1000000,
      "reasoning": true,
      "thinking": ["low", "high", "max"]
    },
    {
      "provider": "openai",
      "kind": "embedding",
      "id": "text-embedding-3",
      "selector": "openai/text-embedding-3",
      "contextWindow": 8192
    },
    {
      "provider": "magpie",
      "kind": "chat",
      "id": "gemini-4-neon",
      "selector": "magpie/glm-gateway/gemini-4-neon",
      "name": "Gemini 4 Neon",
      "contextWindow": 2000000,
      "reasoning": false
    }
  ]
}
"#;
        let models = parse_omp_models_json(sample);
        assert_eq!(models.len(), 2);

        assert_eq!(models[0].id, "deepseek/deepseek-flash");
        assert_eq!(models[0].label, "DeepSeek-V4.1-Flash");
        assert_eq!(models[0].group, "deepseek");
        assert_eq!(models[0].context_window, 1_000_000);
        assert!(models[0].has_efforts);
        assert_eq!(models[0].efforts, vec!["low", "high", "max"]);

        assert_eq!(models[1].id, "magpie/glm-gateway/gemini-4-neon");
        assert_eq!(models[1].label, "Gemini 4 Neon");
        assert_eq!(models[1].context_window, 2_000_000);
        assert!(models[1].has_efforts);
        assert!(models[1].efforts.is_empty());
    }

    #[test]
    fn context_window_of_handles_exact_gateway_suffix_label_and_claude_defaults() {
        let launch = AgentLaunch {
            models: vec![
                AgentModelOption {
                    id: "magpie/glm-gateway/gemini-4-neon".to_string(),
                    label: "Gemini 4 Neon".to_string(),
                    context_window: 1_048_576,
                    ..Default::default()
                },
                AgentModelOption {
                    id: "deepseek/deepseek-flash".to_string(),
                    label: "DeepSeek-V4.1-Flash".to_string(),
                    context_window: 1_000_000,
                    ..Default::default()
                },
            ],
            efforts: vec!["low".to_string(), "high".to_string()],
            current_model: "magpie/glm-gateway/gemini-4-neon".to_string(),
            current_effort: "high".to_string(),
        };

        // Exact
        assert_eq!(
            launch.context_window_of("magpie/glm-gateway/gemini-4-neon"),
            1_048_576
        );
        // Case-insensitive
        assert_eq!(
            launch.context_window_of("DEEPSEEK/DEEPSEEK-FLASH"),
            1_000_000
        );
        // Trailing gateway segment match (model id without provider prefix)
        assert_eq!(launch.context_window_of("gemini-4-neon"), 1_048_576);
        assert_eq!(launch.context_window_of("glm-gateway/gemini-4-neon"), 1_048_576);
        // Label match
        assert_eq!(launch.context_window_of("Gemini 4 Neon"), 1_048_576);
        // [1m] heuristic
        assert_eq!(launch.context_window_of("claude-opus-4-6[1m]"), 1_000_000);
        // claude-* default heuristic
        assert_eq!(launch.context_window_of("claude-sonnet-4-5"), 200_000);
        // Unknown
        assert_eq!(launch.context_window_of("unknown-model"), 0);
    }

    #[test]
    fn compact_tokens_and_format_thousands() {
        assert_eq!(compact_tokens(0), "0");
        assert_eq!(compact_tokens(950), "950");
        assert_eq!(compact_tokens(1_234), "1.2k");
        assert_eq!(compact_tokens(2_000), "2k");
        assert_eq!(compact_tokens(74_000), "74k");
        assert_eq!(compact_tokens(135_278), "135k");
        assert_eq!(compact_tokens(1_000_000), "1M");
        assert_eq!(compact_tokens(1_200_000), "1.2M");

        assert_eq!(format_thousands(0), "0");
        assert_eq!(format_thousands(999), "999");
        assert_eq!(format_thousands(1_000), "1,000");
        assert_eq!(format_thousands(123_456), "123,456");
        assert_eq!(format_thousands(12_345_678), "12,345,678");
    }

    #[test]
    fn switch_effort_and_compact_commands() {
        assert_eq!(
            model_switch_command("omp", "deepseek/deepseek-flash").as_deref(),
            Some("/switch deepseek/deepseek-flash")
        );
        assert_eq!(
            model_switch_command("claude", "opus").as_deref(),
            Some("/model opus")
        );
        assert_eq!(
            model_switch_command("codex", "gpt-5.4").as_deref(),
            Some("/model gpt-5.4")
        );
        assert_eq!(model_switch_command("opencode", "foo"), None);

        assert_eq!(
            effort_switch_command("omp", "high").as_deref(),
            Some("/effort high")
        );
        assert_eq!(
            effort_switch_command("pi", "xhigh").as_deref(),
            Some("/thinking xhigh")
        );
        assert_eq!(
            effort_switch_command("codex", "medium").as_deref(),
            Some("/model --reasoning=medium")
        );

        assert_eq!(compact_command("omp"), Some("/compact"));
        assert_eq!(compact_command("claude"), Some("/compact"));
        assert_eq!(compact_command("hermes"), Some("/compress"));
        assert_eq!(compact_command("unknown"), None);
    }

    #[test]
    fn parse_omp_yaml_handles_block_and_inline_roles() {
        let yaml = r#"
defaultThinkingLevel: high
modelRoles:
  default: "magpie/glm-gateway/gemini-4-neon:xhigh"
"#;
        let parsed = parse_omp_yaml(yaml);
        assert_eq!(
            parsed.default_role.as_deref(),
            Some("magpie/glm-gateway/gemini-4-neon:xhigh")
        );
        assert_eq!(parsed.default_thinking.as_deref(), Some("high"));

        let inline = "modelRoles: { default: 'deepseek/deepseek-flash', smol: 'haiku' }\n";
        let parsed2 = parse_omp_yaml(inline);
        assert_eq!(
            parsed2.default_role.as_deref(),
            Some("deepseek/deepseek-flash")
        );
    }

    #[test]
    fn parse_pi_listed_models_extracts_context_and_thinking() {
        let out = "provider   model              context  thinking\nanthropic  claude-sonnet-4-5  200K     yes\nopenai     gpt-4o-mini        128K     no\n";
        let list = parse_pi_listed_models(out);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "anthropic/claude-sonnet-4-5");
        assert_eq!(list[0].context_window, 200_000);
        assert!(!list[0].has_efforts);
        assert_eq!(list[1].id, "openai/gpt-4o-mini");
        assert_eq!(list[1].context_window, 128_000);
        assert!(list[1].has_efforts);
        assert!(list[1].efforts.is_empty());
    }
}
