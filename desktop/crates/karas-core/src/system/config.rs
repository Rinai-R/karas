use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::Context;
use chrono::Utc;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use uuid::Uuid;

use crate::herdr::expand_tilde;
use crate::system::i18n::{Lang, tr};
use crate::transcript::ToolKind;

const ALLOWED_TOP_KEYS: &[&str] = &[
    "language",
    "appearance",
    "theme",
    "window",
    "ui",
    "chat",
    "sidebar",
    "terminal",
    "paneGap",
    "voice",
    "skills",
    "archive",
    "sleep",
    "updates",
    "relay",
    "triggers",
];

const VALID_LANGUAGES: &[&str] = &["system", "zh", "en"];
const VALID_APPEARANCES: &[&str] = &["system", "light", "dark"];
const VALID_MATERIALS: &[&str] = &["none", "sidebar", "frosted", "glass", "glass-clear"];
const VALID_IMAGE_FITS: &[&str] = &["auto", "cover", "contain", "corner", "tile", "mirror"];
const VALID_PANE_GAPS: &[u32] = &[0, 4, 8, 12];
const VALID_VOICE_MODES: &[&str] = &["hold", "toggle"];
const MAX_VERSION_HISTORY: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePreset {
    pub id: &'static str,
    pub name: &'static str,
    pub light: bool,
    pub background: &'static str,
    pub swatches: [&'static str; 5],
}

pub const THEME_PRESETS: &[ThemePreset] = &[
    ThemePreset {
        id: "herdr",
        name: "Herdr",
        light: false,
        background: "#1a1a1e",
        swatches: ["#6aa6ff", "#c792ea", "#e5b567", "#58c98a", "#f07178"],
    },
    ThemePreset {
        id: "catppuccin-mocha",
        name: "Catppuccin Mocha",
        light: false,
        background: "#1e1e2e",
        swatches: ["#cba6f7", "#f5c2e7", "#f9e2af", "#a6e3a1", "#f38ba8"],
    },
    ThemePreset {
        id: "graphite",
        name: "Graphite",
        light: false,
        background: "#17191d",
        swatches: ["#96b2d7", "#b5a2ce", "#d8be87", "#a6bd91", "#dc8c95"],
    },
    ThemePreset {
        id: "ink",
        name: "Ink",
        light: false,
        background: "#14161a",
        swatches: ["#7aa2f7", "#bb9af7", "#e0af68", "#9ece6a", "#f7768e"],
    },
    ThemePreset {
        id: "moss",
        name: "Moss",
        light: false,
        background: "#181d1a",
        swatches: ["#7eb3c9", "#b79ad9", "#d4b472", "#8bc48a", "#db7f88"],
    },
    ThemePreset {
        id: "atom-one-dark",
        name: "Atom One Dark",
        light: false,
        background: "#21252b",
        swatches: ["#61afef", "#c678dd", "#e5c07b", "#98c379", "#e06c75"],
    },
    ThemePreset {
        id: "paper",
        name: "Paper",
        light: true,
        background: "#ffffff",
        swatches: ["#4078f2", "#a626a4", "#c18401", "#50a14f", "#e45649"],
    },
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WindowConfig {
    pub material: String,
    /// How much of the blurred desktop the sidebar covers.
    pub opacity: f64,
    /// The same for the main pane. It follows `opacity` unless given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main_opacity: Option<f64>,
    /// The sidebar's color as `#rrggbb`, instead of the theme's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sidebar_color: Option<String>,
    /// The same for the main pane.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main_color: Option<String>,
    /// A picture behind the whole window, in place of the desktop.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<BackgroundImage>,
    /// Takes the place of `image` while the window is light.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light_image: Option<BackgroundImage>,
}

impl WindowConfig {
    pub fn image_for(&self, dark: bool) -> Option<&BackgroundImage> {
        let light = self.light_image.as_ref().filter(|_| !dark);
        light.or(self.image.as_ref()).filter(|_| self.image.is_some())
    }

    pub fn image_for_mut(&mut self, dark: bool) -> Option<&mut BackgroundImage> {
        let light = self.light_image.as_mut().filter(|_| !dark && self.image.is_some());
        light.or(self.image.as_mut())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BackgroundImage {
    pub path: String,
    /// How it is laid out. Never by stretching it.
    pub fit: String,
    /// The part that stays in view, or where in the window it lies: 0 is left, 1 right. The
    /// middle unless given, for a picture in the corner the bottom right.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    pub zoom: f64,
    pub blur: u32,
}

impl Default for BackgroundImage {
    fn default() -> Self {
        Self { path: String::new(), fit: "auto".into(), x: None, y: None, zoom: 1.0, blur: 0 }
    }
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            material: "none".to_string(),
            opacity: 0.78,
            main_opacity: None,
            sidebar_color: None,
            main_color: None,
            image: None,
            light_image: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UiConfig {
    pub font: String,
    /// Changes nothing since what is typed goes by `chat.font_size`. It is only kept in the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    font_size: Option<u32>,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            font: "System".to_string(),
            font_size: None,
        }
    }
}

/// How wide the column of a conversation can be.
pub const CHAT_WIDTHS: std::ops::RangeInclusive<u32> = 480..=2400;

/// How conversations are shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChatConfig {
    /// Empty: the same as `ui.font`.
    pub font: String,
    pub font_size: u32,
    /// The most its column takes; less where there is no room for it.
    pub width: u32,
    pub expand: ExpandConfig,
}

impl Default for ChatConfig {
    fn default() -> Self {
        Self {
            font: String::new(),
            font_size: 13,
            width: 780,
            expand: ExpandConfig::default(),
        }
    }
}

/// What a conversation shows unfolded until the reader folds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExpandConfig {
    pub thinking: bool,
    pub read: bool,
    pub edit: bool,
    pub bash: bool,
    pub other: bool,
}

impl Default for ExpandConfig {
    fn default() -> Self {
        Self { thinking: true, read: true, edit: true, bash: true, other: true }
    }
}

impl ExpandConfig {
    pub fn tool(&self, kind: ToolKind) -> bool {
        match kind {
            ToolKind::Read => self.read,
            ToolKind::Edit => self.edit,
            ToolKind::Bash => self.bash,
            ToolKind::Other => self.other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SidebarConfig {
    pub width: u32,
}

impl Default for SidebarConfig {
    fn default() -> Self {
        Self { width: 266 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TerminalConfig {
    pub font: String,
    pub font_size: u32,
    pub line_height: f64,
    pub font_weight: u32,
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            font: "JetBrains Mono".to_string(),
            font_size: 14,
            line_height: 1.25,
            font_weight: 400,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VoiceConfig {
    pub enabled: bool,
    pub language: String,
    pub mode: String,
}

impl Default for VoiceConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            language: "zh-CN".to_string(),
            mode: "hold".to_string(),
        }
    }
}

/// Which built-in skills agents started from now on are told about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SkillsConfig {
    pub openui: bool,
    pub diagrams: bool,
    pub workspace: bool,
    pub topic: bool,
}

impl Default for SkillsConfig {
    fn default() -> Self {
        Self { openui: true, diagrams: true, workspace: true, topic: true }
    }
}

/// When workers of bots are put away by themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArchiveConfig {
    pub enabled: bool,
    /// How long nothing has happened in them by then.
    pub after_hours: u32,
}

impl Default for ArchiveConfig {
    fn default() -> Self {
        Self { enabled: true, after_hours: 24 }
    }
}

/// When the agents of sessions are quit that nobody uses. The next message starts them again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SleepConfig {
    pub enabled: bool,
    /// How long nothing has happened in them by then.
    pub after_hours: u32,
}

impl Default for SleepConfig {
    fn default() -> Self {
        Self { enabled: true, after_hours: 2 }
    }
}

/// What wakes a bot, by `Karas trigger emit <name>`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TriggerConfig {
    pub name: String,
    /// The name of the bot.
    pub bot: String,
    /// What the bot is to do with what comes.
    pub prompt: String,
    /// What stands before its name: one that Karas has, an emoji, or a picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Where the session starts, instead of where the bot itself is at work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

impl TriggerConfig {
    /// Where its sessions start, if it says so by a whole path.
    pub fn folder(&self) -> Option<PathBuf> {
        let folder = expand_tilde(self.cwd.as_deref()?, dirs::home_dir().as_deref());
        folder.is_absolute().then_some(folder)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KarasConfig {
    /// `system`, `zh` or `en`.
    pub language: String,
    pub appearance: String,
    pub theme: String,
    pub window: WindowConfig,
    pub ui: UiConfig,
    pub chat: ChatConfig,
    pub sidebar: SidebarConfig,
    pub terminal: TerminalConfig,
    pub pane_gap: u32,
    pub voice: VoiceConfig,
    pub skills: SkillsConfig,
    pub archive: ArchiveConfig,
    pub sleep: SleepConfig,
    /// Karas looks for new versions of itself and installs them.
    pub updates: bool,
    /// The DSH relay that phones are paired through.
    pub relay: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub triggers: Vec<TriggerConfig>,
}

impl Default for KarasConfig {
    fn default() -> Self {
        Self {
            language: "system".to_string(),
            appearance: "dark".to_string(),
            theme: "herdr".to_string(),
            window: WindowConfig::default(),
            ui: UiConfig::default(),
            chat: ChatConfig::default(),
            sidebar: SidebarConfig::default(),
            terminal: TerminalConfig::default(),
            pane_gap: 8,
            voice: VoiceConfig::default(),
            skills: SkillsConfig::default(),
            archive: ArchiveConfig::default(),
            sleep: SleepConfig::default(),
            updates: true,
            relay: "https://dsh.r2049.cn".to_string(),
            triggers: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionRow {
    pub text: String,
    pub at: i64,
}

/// Builds for daily use and all others keep theirs apart: an older build rejects settings only
/// a newer one knows, and two open at once overwrite each other's drafts.
const CONFIG_DIR_NAME: &str = if crate::STABLE { "karas" } else { "karas-dev" };

/// Resolves Karas's configuration directory:
/// `KARAS_CONFIG_HOME` -> `$XDG_CONFIG_HOME/karas` -> `~/.config/karas`, `karas-dev` for a
/// development build.
pub fn karas_config_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("KARAS_CONFIG_HOME")
        && !dir.is_empty()
    {
        return PathBuf::from(dir);
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join(CONFIG_DIR_NAME);
    }
    if let Some(home) = dirs::home_dir() {
        return home.join(".config").join(CONFIG_DIR_NAME);
    }
    PathBuf::from(".").join(CONFIG_DIR_NAME)
}

/// [`settings_path`] as it is shown.
pub fn settings_path_label() -> String {
    let path = settings_path();
    match dirs::home_dir().and_then(|home| path.strip_prefix(home).ok().map(PathBuf::from)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

pub fn settings_path() -> PathBuf {
    karas_config_dir().join("settings.jsonc")
}

pub fn history_path() -> PathBuf {
    karas_config_dir().join("settings-history.json")
}

/// Strips `//` line comments, `/* ... */` block comments, and trailing commas
/// before `}` or `]` outside quoted strings.
pub fn strip_jsonc(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut no_comments = String::with_capacity(src.len());
    let mut seg_start = 0usize;
    let mut in_str = false;
    let mut esc = false;
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_str = true;
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            no_comments.push_str(&src[seg_start..i]);
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            seg_start = i;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            no_comments.push_str(&src[seg_start..i]);
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = if i + 1 < bytes.len() {
                i + 2
            } else {
                bytes.len()
            };
            seg_start = i;
            continue;
        }
        i += 1;
    }
    no_comments.push_str(&src[seg_start..]);

    let s = no_comments.as_str();
    let bytes = s.as_bytes();
    let mut clean = String::with_capacity(s.len());
    seg_start = 0;
    in_str = false;
    esc = false;
    i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_str = true;
            i += 1;
            continue;
        }
        if b == b',' {
            let mut j = i + 1;
            while j < bytes.len() && matches!(bytes[j], b' ' | b'\t' | b'\r' | b'\n') {
                j += 1;
            }
            if j < bytes.len() && matches!(bytes[j], b'}' | b']') {
                clean.push_str(&s[seg_start..i]);
                i += 1;
                seg_start = i;
                continue;
            }
        }
        i += 1;
    }
    clean.push_str(&s[seg_start..]);
    clean
}

/// Parses and validates a JSONC settings document, rejecting unknown top-level
/// keys and out-of-range values with localized error messages.
pub fn inspect_config(text: &str, lang: Lang) -> Result<KarasConfig, String> {
    let stripped = strip_jsonc(text);
    let value: serde_json::Value = serde_json::from_str(&stripped)
        .map_err(|err| format!("{}{err}", tr(lang, "Invalid JSONC: ", "JSONC 语法错误：")))?;

    let Some(obj) = value.as_object() else {
        return Err(tr(
            lang,
            "Invalid JSONC: root must be an object",
            "JSONC 语法错误：根节点必须为对象",
        )
        .to_string());
    };

    for key in obj.keys() {
        if !ALLOWED_TOP_KEYS.contains(&key.as_str()) {
            return Err(format!(
                "{}{key}",
                tr(lang, "Unknown setting: ", "不支持的配置项：")
            ));
        }
    }

    if let Some(triggers) = obj.get("triggers").and_then(|triggers| triggers.as_array()) {
        check_triggers(triggers, lang)?;
    }

    let cfg: KarasConfig = serde_json::from_value(value).map_err(|err| {
        format!(
            "{}{err}",
            tr(lang, "Invalid setting value: ", "配置项值无效：")
        )
    })?;

    if !VALID_APPEARANCES.contains(&cfg.appearance.as_str()) {
        return Err(tr(
            lang,
            "appearance expects system / light / dark",
            "appearance 应为 system / light / dark",
        )
        .to_string());
    }

    if !VALID_LANGUAGES.contains(&cfg.language.as_str()) {
        return Err(tr(
            lang,
            "language expects system / zh / en",
            "language 应为 system / zh / en",
        )
        .to_string());
    }

    if !THEME_PRESETS.iter().any(|p| p.id == cfg.theme) {
        return Err(format!(
            "{}{}",
            tr(lang, "Unknown theme: ", "不支持的主题："),
            cfg.theme
        ));
    }

    if !VALID_MATERIALS.contains(&cfg.window.material.as_str()) {
        return Err(tr(
            lang,
            "window.material expects none / sidebar / frosted / glass / glass-clear",
            "window.material 应为 none / sidebar / frosted / glass / glass-clear",
        )
        .to_string());
    }

    if !cfg.window.opacity.is_finite() || !(0.35..=1.0).contains(&cfg.window.opacity) {
        return Err(tr(
            lang,
            "window.opacity expects 0.35–1.0",
            "window.opacity 应为 0.35–1.0",
        )
        .to_string());
    }
    if cfg.window.main_opacity.is_some_and(|op| !(0.35..=1.0).contains(&op)) {
        return Err(tr(
            lang,
            "window.mainOpacity expects 0.35–1.0",
            "window.mainOpacity 应为 0.35–1.0",
        )
        .to_string());
    }
    let colors = [
        ("window.sidebarColor", &cfg.window.sidebar_color),
        ("window.mainColor", &cfg.window.main_color),
    ];
    for (key, color) in colors {
        let is_color = |c: &String| {
            c.strip_prefix('#')
                .is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        };
        if color.as_ref().is_some_and(|c| !is_color(c)) {
            return Err(format!(
                "{key}{}",
                tr(lang, " expects a color such as #16213d", " 应为颜色，例如 #16213d")
            ));
        }
    }

    for (key, image) in
        [("window.image", &cfg.window.image), ("window.lightImage", &cfg.window.light_image)]
    {
        let Some(image) = image else { continue };
        let part = |at: Option<f64>| at.is_none_or(|at| (0.0..=1.0).contains(&at));
        let mistake = if image.path.trim().is_empty() {
            tr(lang, ".path expects an image file", ".path 应为图片文件的路径")
        } else if !VALID_IMAGE_FITS.contains(&image.fit.as_str()) {
            tr(
                lang,
                ".fit expects auto / cover / contain / corner / tile / mirror",
                ".fit 应为 auto / cover / contain / corner / tile / mirror",
            )
        } else if !part(image.x) || !part(image.y) {
            tr(lang, ".x and .y expect 0–1", ".x 和 .y 应为 0–1")
        } else if !(0.25..=4.0).contains(&image.zoom) {
            tr(lang, ".zoom expects 0.25–4", ".zoom 应为 0.25–4")
        } else if image.blur > 60 {
            tr(lang, ".blur expects 0–60", ".blur 应为 0–60")
        } else {
            continue;
        };
        return Err(format!("{key}{mistake}"));
    }

    if !(10..=24).contains(&cfg.chat.font_size) {
        return Err(tr(
            lang,
            "chat.fontSize expects 10–24",
            "chat.fontSize 应为 10–24",
        )
        .to_string());
    }

    if !CHAT_WIDTHS.contains(&cfg.chat.width) {
        return Err(tr(
            lang,
            "chat.width expects 480–2400",
            "chat.width 应为 480–2400",
        )
        .to_string());
    }

    if !(1..=8760).contains(&cfg.archive.after_hours) {
        return Err(tr(
            lang,
            "archive.afterHours expects 1–8760",
            "archive.afterHours 应为 1–8760",
        )
        .to_string());
    }
    if !(1..=8760).contains(&cfg.sleep.after_hours) {
        return Err(tr(
            lang,
            "sleep.afterHours expects 1–8760",
            "sleep.afterHours 应为 1–8760",
        )
        .to_string());
    }

    if !(160..=480).contains(&cfg.sidebar.width) {
        return Err(tr(
            lang,
            "sidebar.width expects 160–480",
            "sidebar.width 应为 160–480",
        )
        .to_string());
    }

    if !(8..=32).contains(&cfg.terminal.font_size) {
        return Err(tr(
            lang,
            "terminal.fontSize expects 8–32",
            "terminal.fontSize 应为 8–32",
        )
        .to_string());
    }

    if !cfg.terminal.line_height.is_finite() || !(0.8..=2.0).contains(&cfg.terminal.line_height) {
        return Err(tr(
            lang,
            "terminal.lineHeight expects 0.8–2.0",
            "terminal.lineHeight 应为 0.8–2.0",
        )
        .to_string());
    }

    if !(200..=700).contains(&cfg.terminal.font_weight) {
        return Err(tr(
            lang,
            "terminal.fontWeight expects 200–700",
            "terminal.fontWeight 应为 200–700",
        )
        .to_string());
    }

    if !VALID_PANE_GAPS.contains(&cfg.pane_gap) {
        return Err(tr(
            lang,
            "paneGap expects 0 / 4 / 8 / 12",
            "paneGap 应为 0 / 4 / 8 / 12",
        )
        .to_string());
    }

    if !VALID_VOICE_MODES.contains(&cfg.voice.mode.as_str()) {
        return Err(tr(
            lang,
            "voice.mode expects hold / toggle",
            "voice.mode 应为 hold / toggle",
        )
        .to_string());
    }

    Ok(cfg)
}

/// Says which one is wrong, and by what name.
fn check_triggers(triggers: &[serde_json::Value], lang: Lang) -> Result<(), String> {
    let mut names = HashSet::new();
    for (at, value) in triggers.iter().enumerate() {
        let name = value["name"].as_str().unwrap_or_default();
        let wrong = match TriggerConfig::deserialize(value) {
            Err(err) => err.to_string(),
            Ok(_) if !names.insert(name) => tr(lang, "another one has this name", "和另一个重名").to_string(),
            Ok(trigger) if trigger.cwd.is_some() && trigger.folder().is_none() => {
                tr(lang, "`cwd` has to begin with / or ~/", "`cwd` 要以 / 或 ~/ 开头").to_string()
            }
            Ok(_) => continue,
        };
        return Err(format!("triggers[{at}] {name:?}{}{wrong}", tr(lang, ": ", "：")));
    }
    Ok(())
}

pub fn load_config() -> (KarasConfig, String, Option<SystemTime>) {
    load_config_in(&karas_config_dir())
}

/// Loads `settings.jsonc` and preserves localized validation errors instead of silently falling back
/// to defaults, so hot-reload can retain the last valid config and surface a 1-click rollback banner.
pub fn load_config_checked(lang: Lang) -> (Result<KarasConfig, String>, String, Option<SystemTime>) {
    load_config_checked_in(&karas_config_dir(), lang)
}

fn load_config_checked_in(
    dir: &Path,
    lang: Lang,
) -> (Result<KarasConfig, String>, String, Option<SystemTime>) {
    if let Ok((raw, mtime)) = read_dated(&dir.join("settings.jsonc"))
        && let Ok(raw) = String::from_utf8(raw)
        && !raw.trim().is_empty()
    {
        let res = inspect_config(&raw, lang);
        return (res, raw, mtime);
    }

    let cfg = KarasConfig::default();
    let formatted = serialize_pretty(&cfg).unwrap_or_else(|_| "{}\n".to_string());
    (Ok(cfg), formatted, None)
}

fn load_config_in(dir: &Path) -> (KarasConfig, String, Option<SystemTime>) {
    let (res, raw, mtime) = load_config_checked_in(dir, Lang::En);
    (res.unwrap_or_default(), raw, mtime)
}
pub fn load_version_history() -> Vec<VersionRow> {
    load_version_history_in(&karas_config_dir())
}

fn load_version_history_in(dir: &Path) -> Vec<VersionRow> {
    let path = dir.join("settings-history.json");
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

/// Records `prev_text` at the front of `settings-history.json`, deduplicating
/// against the existing entries and capping history at 20 versions.
pub fn record_version(prev_text: &str) {
    record_version_in(&karas_config_dir(), prev_text);
}

fn record_version_in(dir: &Path, prev_text: &str) {
    if prev_text.is_empty() {
        return;
    }
    let existing = load_version_history_in(dir);
    if existing.first().map(|r| r.text.as_str()) == Some(prev_text) {
        return;
    }

    let mut next = Vec::with_capacity(MAX_VERSION_HISTORY);
    next.push(VersionRow {
        text: prev_text.to_string(),
        at: Utc::now().timestamp_millis(),
    });
    for row in existing {
        if row.text != prev_text && next.len() < MAX_VERSION_HISTORY {
            next.push(row);
        }
    }

    if let Ok(bytes) = serde_json::to_vec_pretty(&next) {
        let _ = write_file_atomic(dir, "settings-history.json", &bytes);
    }
}

/// Atomically writes `text` to `settings.jsonc`, recording `prev_text` in
/// `settings-history.json` when it differs from `text`.
pub fn save_config_text(text: &str, prev_text: Option<&str>) -> anyhow::Result<Option<SystemTime>> {
    save_config_text_in(&karas_config_dir(), text, prev_text)
}

fn save_config_text_in(
    dir: &Path,
    text: &str,
    prev_text: Option<&str>,
) -> anyhow::Result<Option<SystemTime>> {
    if let Some(prev) = prev_text
        && !prev.is_empty()
        && prev != text
    {
        record_version_in(dir, prev);
    }
    write_file_atomic(dir, "settings.jsonc", text.as_bytes())
}

pub fn save_config_struct(
    cfg: &KarasConfig,
    prev_text: Option<&str>,
) -> anyhow::Result<(String, Option<SystemTime>)> {
    save_config_struct_in(&karas_config_dir(), cfg, prev_text)
}

fn save_config_struct_in(
    dir: &Path,
    cfg: &KarasConfig,
    prev_text: Option<&str>,
) -> anyhow::Result<(String, Option<SystemTime>)> {
    let text = serialize_pretty(cfg)?;
    let mtime = save_config_text_in(dir, &text, prev_text)?;
    Ok((text, mtime))
}

/// Validates JSONC settings and formats them as canonical 2-space pretty JSON.
pub fn format_config_jsonc(text: &str, lang: Lang) -> Result<String, String> {
    let cfg = inspect_config(text, lang)?;
    serialize_pretty(&cfg).map_err(|err| {
        format!(
            "{}{err}",
            tr(lang, "Failed to format JSON: ", "格式化 JSON 失败：")
        )
    })
}

fn serialize_pretty(cfg: &KarasConfig) -> anyhow::Result<String> {
    let mut s = serde_json::to_string_pretty(cfg).context("failed to serialize KarasConfig")?;
    s.push('\n');
    Ok(s)
}

/// Reads what `save_state` wrote; the default if there is none or it can't be read.
pub fn load_state<T: DeserializeOwned + Default>(file_name: &str) -> T {
    fs::read(karas_config_dir().join(file_name))
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default()
}

/// Keeps `state` in Karas's folder under `file_name`.
pub fn save_state(file_name: &str, state: &impl Serialize) -> anyhow::Result<()> {
    let bytes = serde_json::to_vec(state).with_context(|| format!("failed to serialize {file_name}"))?;
    write_file_atomic(&karas_config_dir(), file_name, &bytes)?;
    Ok(())
}

/// A file and when it was last changed. The time is taken first, so that a change while it is read
/// still looks new, and is read again.
pub(crate) fn read_dated(path: &Path) -> std::io::Result<(Vec<u8>, Option<SystemTime>)> {
    let changed = fs::metadata(path)?.modified().ok();
    Ok((fs::read(path)?, changed))
}

pub(crate) fn write_file_atomic(
    dir: &Path,
    file_name: &str,
    bytes: &[u8],
) -> anyhow::Result<Option<SystemTime>> {
    replace_file(dir, file_name, bytes)
        .inspect_err(|err| log::warn!("{file_name} can't be saved: {}", err.root_cause()))
}

fn replace_file(dir: &Path, file_name: &str, bytes: &[u8]) -> anyhow::Result<Option<SystemTime>> {
    ensure_private_dir(dir)?;
    let target = dir.join(file_name);
    let tmp = dir.join(format!(".{file_name}.{}.tmp", Uuid::new_v4()));

    fs::write(&tmp, bytes).with_context(|| format!("failed to write {}", tmp.display()))?;
    set_private_file_mode(&tmp);
    // Once it is in place, another program may have replaced it already.
    let changed = fs::metadata(&tmp).ok().and_then(|m| m.modified().ok());

    if let Err(err) = fs::rename(&tmp, &target) {
        let _ = fs::remove_file(&tmp);
        return Err(err).with_context(|| format!("failed to rename to {}", target.display()));
    }

    Ok(changed)
}

fn ensure_private_dir(dir: &Path) -> anyhow::Result<()> {
    fs::create_dir_all(dir).with_context(|| format!("failed to create {}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

fn set_private_file_mode(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!("karas-core-cfg-{label}-{}", Uuid::new_v4()))
    }

    #[test]
    fn strip_jsonc_handles_comments_strings_and_trailing_commas() {
        let raw = r#"{
            // top comment
            "theme": "catppuccin-mocha", // inline comment with 中文
            /* block comment
               spanning lines */
            "ui": {
                "font": "https://example.com/*not-a-comment*/ // still-string",
                "fontSize": 14, // trailing comma before comment
            },
            "paneGap": 8,
        }"#;
        let stripped = strip_jsonc(raw);
        let parsed: serde_json::Value =
            serde_json::from_str(&stripped).expect("stripped JSONC should parse as JSON");
        assert_eq!(parsed["theme"], "catppuccin-mocha");
        assert_eq!(
            parsed["ui"]["font"],
            "https://example.com/*not-a-comment*/ // still-string"
        );
        assert_eq!(parsed["ui"]["fontSize"], 14);
        assert_eq!(parsed["paneGap"], 8);
    }

    #[test]
    fn strip_jsonc_handles_unterminated_block_comment_and_escaped_quotes() {
        let raw = r#"{"appearance": "dark", "ui": {"font": "A\" // B"}} /* unterminated"#;
        let stripped = strip_jsonc(raw);
        let parsed: serde_json::Value =
            serde_json::from_str(&stripped).expect("should parse cleanly");
        assert_eq!(parsed["ui"]["font"], "A\" // B");
    }

    #[test]
    fn inspect_config_backfills_defaults_for_partial_jsonc() {
        let partial = r#"{
            // partial override
            "theme": "ink",
            "window": { "material": "glass", },
        }"#;
        let cfg = inspect_config(partial, Lang::En).expect("partial config should succeed");
        assert_eq!(cfg.theme, "ink");
        assert_eq!(cfg.appearance, "dark");
        assert_eq!(cfg.window.material, "glass");
        assert!((cfg.window.opacity - 0.78).abs() < f64::EPSILON);
        assert_eq!(cfg.ui.font, "System");
        assert_eq!(cfg.sidebar.width, 266);
        assert_eq!(cfg.terminal.font, "JetBrains Mono");
        assert_eq!(cfg.terminal.font_size, 14);
        assert!((cfg.terminal.line_height - 1.25).abs() < f64::EPSILON);
        assert_eq!(cfg.terminal.font_weight, 400);
        assert_eq!(cfg.pane_gap, 8);
        assert!(!cfg.voice.enabled);
        assert_eq!(cfg.voice.language, "zh-CN");
        assert_eq!(cfg.voice.mode, "hold");
        assert_eq!(cfg.chat, ChatConfig::default());

        let expand = r#"{ "chat": { "fontSize": 15, "expand": { "edit": false } } }"#;
        let chat = inspect_config(expand, Lang::En).unwrap().chat;
        assert_eq!(chat.font_size, 15);
        assert!(!chat.expand.tool(ToolKind::Edit) && chat.expand.tool(ToolKind::Bash));
        assert!(inspect_config(r#"{"chat": {"fontSize": 25}}"#, Lang::En).is_err());
        assert!(inspect_config(r#"{"chat": {"width": 479}}"#, Lang::En).is_err());
    }

    #[test]
    fn the_size_of_the_interface_is_kept_where_it_is_and_not_written_anew() {
        let cfg = inspect_config(r#"{"ui": {"font": "Inter", "fontSize": 18}}"#, Lang::En).unwrap();
        assert!(serialize_pretty(&cfg).unwrap().contains("\"fontSize\": 18"));
        let new: serde_json::Value =
            serde_json::from_str(&serialize_pretty(&KarasConfig::default()).unwrap()).unwrap();
        assert_eq!(new["ui"], serde_json::json!({ "font": "System" }));
    }

    #[test]
    fn inspect_config_validates_unknown_keys_enums_and_bounds() {
        let err = inspect_config(r#"{"unknownKey": 1}"#, Lang::En).unwrap_err();
        assert!(err.contains("Unknown setting: unknownKey"));

        let err_zh = inspect_config(r#"{"unknownKey": 1}"#, Lang::Zh).unwrap_err();
        assert!(err_zh.contains("不支持的配置项：unknownKey"));

        assert!(inspect_config(r#"{"appearance": "midnight"}"#, Lang::En).is_err());
        assert!(inspect_config(r#"{"theme": "nonexistent"}"#, Lang::En).is_err());
        assert!(inspect_config(r#"{"window": {"material": "mica"}}"#, Lang::En).is_err());
        assert!(inspect_config(r#"{"window": {"opacity": 0.34}}"#, Lang::En).is_err());
        assert!(inspect_config(r#"{"window": {"opacity": 1.01}}"#, Lang::En).is_err());
        assert!(inspect_config(r#"{"window": {"mainOpacity": 0.34}}"#, Lang::En).is_err());
        assert!(inspect_config(r#"{"window": {"sidebarColor": "blue"}}"#, Lang::En).is_err());
        assert!(inspect_config(r##"{"window": {"mainColor": "#12345"}}"##, Lang::En).is_err());
        assert!(inspect_config(r##"{"window": {"mainColor": "#16213D"}}"##, Lang::En).is_ok());
        for (image, valid) in [
            (r#"{"path": "a.png"}"#, true),
            (r#"{"path": "a.png", "fit": "corner", "x": 0, "y": 1, "zoom": 4, "blur": 60}"#, true),
            (r#"{"path": ""}"#, false),
            (r#"{"path": "a.png", "fit": "stretch"}"#, false),
            (r#"{"path": "a.png", "x": 1.1}"#, false),
            (r#"{"path": "a.png", "zoom": 0}"#, false),
        ] {
            let text = format!(r#"{{"window": {{"image": {image}}}}}"#);
            assert_eq!(inspect_config(&text, Lang::En).is_ok(), valid, "{image}");
        }
        assert!(inspect_config(r#"{"sidebar": {"width": 159}}"#, Lang::En).is_err());
        assert!(inspect_config(r#"{"sidebar": {"width": 481}}"#, Lang::En).is_err());
        assert!(inspect_config(r#"{"terminal": {"fontSize": 7}}"#, Lang::En).is_err());
        assert!(inspect_config(r#"{"terminal": {"fontSize": 33}}"#, Lang::En).is_err());
        assert!(inspect_config(r#"{"terminal": {"lineHeight": 0.79}}"#, Lang::En).is_err());
        assert!(inspect_config(r#"{"terminal": {"lineHeight": 2.01}}"#, Lang::En).is_err());
        assert!(inspect_config(r#"{"terminal": {"fontWeight": 199}}"#, Lang::En).is_err());
        assert!(inspect_config(r#"{"terminal": {"fontWeight": 701}}"#, Lang::En).is_err());
        assert!(inspect_config(r#"{"paneGap": 6}"#, Lang::En).is_err());
        assert!(inspect_config(r#"{"voice": {"mode": "always"}}"#, Lang::En).is_err());

        // Exact boundary values must succeed.
        let boundaries = r#"{
            "appearance": "system",
            "theme": "paper",
            "window": { "material": "glass-clear", "opacity": 0.35 },
            "sidebar": { "width": 160 },
            "terminal": { "fontSize": 8, "lineHeight": 0.8, "fontWeight": 200 },
            "paneGap": 0,
            "voice": { "enabled": true, "mode": "toggle" }
        }"#;
        assert!(inspect_config(boundaries, Lang::En).is_ok());

        let upper_boundaries = r#"{
            "appearance": "light",
            "theme": "atom-one-dark",
            "window": { "material": "frosted", "opacity": 1.0, "mainOpacity": 1.0 },
            "sidebar": { "width": 480 },
            "terminal": { "fontSize": 32, "lineHeight": 2.0, "fontWeight": 700 },
            "paneGap": 12,
            "voice": { "mode": "hold" }
        }"#;
        assert!(inspect_config(upper_boundaries, Lang::En).is_ok());
    }

    #[test]
    fn round_trip_persistence_and_version_history_dedupe_and_cap() {
        let dir = temp_dir("roundtrip");
        let (default_cfg, default_text, mtime) = load_config_in(&dir);
        assert_eq!(default_cfg, KarasConfig::default());
        assert!(mtime.is_none());
        assert!(default_text.ends_with('\n'));

        let mut updated = default_cfg.clone();
        updated.theme = "moss".to_string();
        updated.pane_gap = 12;
        let (saved_text, saved_mtime) =
            save_config_struct_in(&dir, &updated, Some(&default_text)).expect("save should work");
        assert!(saved_mtime.is_some());

        let (reloaded, reloaded_text, reloaded_mtime) = load_config_in(&dir);
        assert_eq!(reloaded, updated);
        assert_eq!(reloaded_text, saved_text);
        assert!(reloaded_mtime.is_some());

        let hist = load_version_history_in(&dir);
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0].text, default_text);

        // Recording the same top version twice must dedupe.
        record_version_in(&dir, &default_text);
        assert_eq!(load_version_history_in(&dir).len(), 1);

        // Recording > 20 distinct versions caps at 20 with newest first.
        for idx in 0..25 {
            record_version_in(&dir, &format!("{{\"paneGap\": 8}} // v{idx}\n"));
        }
        let hist = load_version_history_in(&dir);
        assert_eq!(hist.len(), MAX_VERSION_HISTORY);
        assert!(hist[0].text.contains("v24"));

        // Formatting valid JSONC strips comments and canonicalizes.
        let formatted =
            format_config_jsonc(r#"{ /* c */ "theme": "graphite", }"#, Lang::En).unwrap();
        assert!(formatted.contains("\"theme\": \"graphite\""));
        assert!(!formatted.contains("/*"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn theme_presets_match_expected_seven_themes() {
        assert_eq!(THEME_PRESETS.len(), 7);
        let ids: Vec<&str> = THEME_PRESETS.iter().map(|t| t.id).collect();
        assert_eq!(
            ids,
            vec![
                "herdr",
                "catppuccin-mocha",
                "graphite",
                "ink",
                "moss",
                "atom-one-dark",
                "paper"
            ]
        );
        assert!(THEME_PRESETS[6].light);
        assert_eq!(THEME_PRESETS[6].background, "#ffffff");
    }

    #[test]
    fn what_is_written_while_a_file_is_read_still_looks_new() {
        let dir = temp_dir("dated");
        let write = |n: u32| (write_file_atomic(&dir, "n", n.to_string().as_bytes()).unwrap(), n);
        let first = write(0);
        let (read, written) = std::thread::scope(|scope| {
            let writer = scope.spawn(|| (1..=2000).map(write).collect::<Vec<_>>());
            let mut read = Vec::new();
            while !writer.is_finished() {
                read.push(read_dated(&dir.join("n")).unwrap());
            }
            (read, writer.join().unwrap())
        });
        let written: std::collections::HashMap<_, _> = written.into_iter().chain([first]).collect();
        for (raw, changed) in read {
            let n: u32 = String::from_utf8(raw).unwrap().parse().unwrap();
            assert!(n >= written[&changed], "{n} passes for {}", written[&changed]);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_config_checked_reports_localized_error_on_malformed_external_jsonc() {
        let dir = std::env::temp_dir().join(format!("karas-cfg-chk-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let bad = "{ \"theme\": \"nonexistent\", \"window\": { \"opacity\": 2.5 } }\n";
        fs::write(dir.join("settings.jsonc"), bad).unwrap();

        let (res_zh, raw_zh, mt_zh) = load_config_checked_in(&dir, Lang::Zh);
        assert!(mt_zh.is_some());
        assert_eq!(raw_zh, bad);
        let err_zh = res_zh.expect_err("invalid theme must return localized error");
        assert!(err_zh.contains("不支持的主题"), "got: {err_zh}");

        let (res_en, _, _) = load_config_checked_in(&dir, Lang::En);
        let err_en = res_en.expect_err("invalid theme must return English error");
        assert!(err_en.contains("Unknown theme"), "got: {err_en}");

        let _ = fs::remove_dir_all(&dir);
    }
}
