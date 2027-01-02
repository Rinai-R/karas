use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

/// Embedded SVG icons, Karas feather artwork, and JetBrains Mono Nerd Font Mono.
pub struct KarasAssets;

macro_rules! icon_match {
    ($path:expr, $( $name:literal ),* $(,)?) => {
        match $path {
            $(
                concat!("icons/", $name, ".svg") => Ok(Some(Cow::Borrowed(include_bytes!(concat!(
                    "../../../../assets/icons/",
                    $name,
                    ".svg"
                ))))),
            )*
            "app-icon/Karas.png" => Ok(Some(Cow::Borrowed(include_bytes!(
                "../../../../assets/app-icon/Karas.png"
            )))),
            "app-icon/trayTemplate@2x.png" => Ok(Some(Cow::Borrowed(include_bytes!(
                "../../../../assets/app-icon/trayTemplate@2x.png"
            )))),
            _ => Ok(None),
        }
    };
}

impl AssetSource for KarasAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        icon_match!(
            path,
            "karas-feather",
            "agent-omp",
            "agent-omp-muted",
            "agent-pi",
            "agent-pi-muted",
            "agent-claude",
            "agent-codex",
            "agent-opencode",
            "agent-grok",
            "agent-agy",
            "agent-amp",
            "panel-left",
            "panel-right",
            "message-square",
            "archive",
            "bot",
            "refresh-cw",
            "chevron-left",
            "chevron-right",
            "chevron-down",
            "search",
            "square-pen",
            "plus",
            "minus",
            "quote",
            "pencil",
            "settings",
            "smartphone",
            "bell-off",
            "more-horizontal",
            "git-branch",
            "folder",
            "terminal",
            "file-diff",
            "paperclip",
            "clock",
            "pause",
            "arrow-up",
            "square",
            "check",
            "x",
            "copy",
            "scissors",
            "clipboard",
            "text-select",
            "file-text",
            "external-link",
            "shield-alert",
            "sparkles",
            "history",
            "undo-2",
            "signal",
            "check-circle",
            "globe",
            "trash-2",
            "pin",
            "columns-2",
            "mic",
            "image",
            "wrench",
            "user",
            "info",
            "lightbulb",
            "message-square-warning",
            "triangle-alert",
            "trigger/bell",
            "trigger/clock",
            "trigger/calendar",
            "trigger/rocket",
            "trigger/code",
            "trigger/merge",
            "trigger/bug",
            "trigger/mail",
            "trigger/chat",
            "trigger/news",
            "trigger/chart",
            "trigger/server",
            "trigger/package",
            "trigger/shield",
            "trigger/star",
            "trigger/weather",
            "trigger/weather-sun",
        )
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

pub fn bundled_fonts() -> Vec<Cow<'static, [u8]>> {
    vec![
        Cow::Borrowed(include_bytes!(
            "../../../../assets/fonts/JetBrainsMonoNerdFontMono-Regular.ttf"
        )),
        Cow::Borrowed(include_bytes!(
            "../../../../assets/fonts/JetBrainsMonoNerdFontMono-Bold.ttf"
        )),
    ]
}

/// What a desktop on X11 shows for the window. The others go by the package.
#[cfg(target_os = "linux")]
pub fn window_icon() -> Option<std::sync::Arc<image::RgbaImage>> {
    let png = include_bytes!("../../../../assets/app-icon/Karas-256.png");
    image::load_from_memory(png).ok().map(|icon| icon.into_rgba8().into())
}

#[cfg(not(target_os = "linux"))]
pub fn window_icon() -> Option<std::sync::Arc<image::RgbaImage>> {
    None
}

pub fn app_icon_png() -> &'static [u8] {
    include_bytes!("../../../../assets/app-icon/Karas.png")
}

pub fn tray_template_png() -> &'static [u8] {
    include_bytes!("../../../../assets/app-icon/trayTemplate@2x.png")
}

/// Returns the icon asset path and whether it uses monochrome tinting (vs multicolor brand SVG).
pub fn agent_icon_asset(agent: &str, active: bool) -> (&'static str, bool) {
    match agent {
        "omp" => {
            if active {
                ("icons/agent-omp.svg", false)
            } else {
                ("icons/agent-omp-muted.svg", true)
            }
        }
        "pi" => {
            if active {
                ("icons/agent-pi.svg", false)
            } else {
                ("icons/agent-pi-muted.svg", true)
            }
        }
        "claude" => ("icons/agent-claude.svg", !active),
        "codex" => ("icons/agent-codex.svg", true),
        "opencode" => ("icons/agent-opencode.svg", true),
        "grok" => ("icons/agent-grok.svg", true),
        "agy" => ("icons/agent-agy.svg", true),
        "amp" => ("icons/agent-amp.svg", !active),
        _ => ("icons/terminal.svg", true),
    }
}
