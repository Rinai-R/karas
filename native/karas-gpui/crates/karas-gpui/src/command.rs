//! What Karas can be told to do, defined once. The keyboard, the command palette, the slash
//! commands, the tooltips and the list of shortcuts all go by this.

use std::sync::LazyLock;

use gpui::Keystroke;
use karas_core::i18n::{Lang, tr};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Compact,
    Clear,
    Model,
    Effort,
    NewSession,
    SplitView,
    Terminal,
    Chat,
    Panel,
    Files,
    Sidebar,
    Search,
    Find,
    NextAttention,
    PreviousSession,
    NextSession,
    Back,
    Forward,
    SideChat,
    LargerText,
    SmallerText,
    DefaultText,
    MarkAllRead,
    GroupByWorkspace,
    Settings,
    EditConfig,
    Shortcuts,
    ShowLog,
    Palette,
}

pub struct Def {
    pub command: Command,
    title: (&'static str, &'static str),
    pub icon: &'static str,
    /// As in `cmd-shift-t`, empty without a shortcut.
    keys: &'static str,
    /// What it is called in the composer, empty if it can't be run from there.
    pub slash: &'static str,
    about: (&'static str, &'static str),
    /// The command palette lists it.
    pub listed: bool,
}

impl Def {
    const fn new(
        command: Command,
        en: &'static str,
        zh: &'static str,
        icon: &'static str,
    ) -> Self {
        Self { command, title: (en, zh), icon, keys: "", slash: "", about: ("", ""), listed: true }
    }

    const fn keys(mut self, keys: &'static str) -> Self {
        self.keys = keys;
        self
    }

    const fn slash(mut self, name: &'static str, en: &'static str, zh: &'static str) -> Self {
        self.slash = name;
        self.about = (en, zh);
        self
    }

    const fn unlisted(mut self) -> Self {
        self.listed = false;
        self
    }

    pub fn title(&self, lang: Lang) -> &'static str {
        tr(lang, self.title.0, self.title.1)
    }

    pub fn about(&self, lang: Lang) -> &'static str {
        tr(lang, self.about.0, self.about.1)
    }

    /// Whether it needs shift and alt, and its key.
    fn chord(&self) -> Option<(bool, bool, &'static str)> {
        let (held, key) = match self.keys.strip_suffix("--") {
            Some(held) => (held, "-"),
            None => self.keys.rsplit_once('-')?,
        };
        Some((held.contains("shift"), held.contains("alt"), key))
    }
}

/// In the order the palette and the composer list them.
pub static COMMANDS: &[Def] = &[
    Def::new(Command::Compact, "Compact Context", "压缩上下文", "icons/sparkles.svg").slash(
        "/compact",
        "Summarize conversation to save context",
        "压缩当前会话以节省上下文",
    ),
    Def::new(Command::Clear, "Clear", "清空对话", "icons/trash-2.svg")
        .slash("/clear", "Clear current conversation transcript", "清空当前对话记录")
        .unlisted(),
    Def::new(Command::Model, "Model", "切换模型", "icons/bot.svg")
        .slash("/model", "Switch active model", "切换当前使用的模型")
        .unlisted(),
    Def::new(Command::Effort, "Effort", "思考强度", "icons/signal.svg")
        .slash("/effort", "Adjust reasoning effort level", "调整推理思考强度")
        .unlisted(),
    Def::new(Command::NewSession, "New Session", "新建会话", "icons/square-pen.svg")
        .keys("cmd-n")
        .slash("/new", "Start a new conversation session", "新建一个对话会话"),
    Def::new(Command::SplitView, "Split View", "分屏视图", "icons/columns-2.svg")
        .keys("cmd-\\")
        .slash("/split", "Show Chat and Terminal side by side", "并排显示对话与原生终端"),
    Def::new(Command::Terminal, "Toggle Terminal", "切换终端", "icons/terminal.svg")
        .keys("cmd-shift-t")
        .slash("/terminal", "Toggle embedded terminal surface", "切换内嵌终端视图"),
    Def::new(Command::Chat, "Switch to Chat View", "切换到对话视图", "icons/message-square.svg"),
    Def::new(Command::Panel, "Toggle Files & Changes", "切换文件与变更面板", "icons/panel-right.svg")
        .keys("cmd-shift-i")
        .slash("/files", "Toggle workspace files & git inspector", "切换工作区文件与变更面板"),
    Def::new(Command::Files, "Open File Tree", "打开文件树", "icons/folder.svg").keys("cmd-p"),
    Def::new(Command::Sidebar, "Toggle Sidebar", "收起/展开侧边栏", "icons/panel-left.svg")
        .keys("cmd-b"),
    Def::new(Command::Search, "Search Sessions", "搜索会话", "icons/search.svg").keys("cmd-k"),
    Def::new(Command::Find, "Find in Conversation / Terminal", "在对话或终端中查找", "icons/search.svg")
        .keys("cmd-f"),
    Def::new(
        Command::NextAttention,
        "Jump to Next Unread / Needs You",
        "跳至下一条待处理会话",
        "icons/bell-off.svg",
    )
    .keys("cmd-shift-u"),
    Def::new(Command::PreviousSession, "Previous Session", "上一个会话", "icons/chevron-left.svg")
        .keys("cmd-alt-up")
        .unlisted(),
    Def::new(Command::NextSession, "Next Session", "下一个会话", "icons/chevron-right.svg")
        .keys("cmd-alt-down")
        .unlisted(),
    Def::new(Command::Back, "Back", "后退", "icons/chevron-left.svg").keys("cmd-[").unlisted(),
    Def::new(Command::Forward, "Forward", "前进", "icons/chevron-right.svg")
        .keys("cmd-]")
        .unlisted(),
    Def::new(Command::SideChat, "Side Chat", "侧聊", "icons/message-square.svg").keys("cmd-alt-s"),
    Def::new(Command::LargerText, "Larger Conversation Text", "放大对话文字", "icons/message-square.svg")
        .keys("cmd-="),
    Def::new(Command::SmallerText, "Smaller Conversation Text", "缩小对话文字", "icons/message-square.svg")
        .keys("cmd--"),
    Def::new(
        Command::DefaultText,
        "Default Conversation Text Size",
        "恢复对话文字大小",
        "icons/message-square.svg",
    )
    .keys("cmd-0"),
    Def::new(Command::MarkAllRead, "Mark All Read", "全部标为已读", "icons/check-circle.svg"),
    Def::new(
        Command::GroupByWorkspace,
        "Group Chats by Workspace",
        "会话按工作区分组",
        "icons/folder.svg",
    ),
    Def::new(Command::Settings, "Settings", "设置", "icons/settings.svg")
        .keys("cmd-,")
        .slash("/settings", "Open Karas preferences", "打开 Karas 偏好设置"),
    Def::new(Command::EditConfig, "Edit settings.jsonc", "编辑 settings.jsonc", "icons/file-text.svg")
        .keys("cmd-shift-,"),
    Def::new(Command::Shortcuts, "Keyboard Shortcuts", "快捷键", "icons/settings.svg").keys("cmd-/"),
    Def::new(Command::ShowLog, "Show Log", "查看日志", "icons/file-text.svg"),
    Def::new(Command::Palette, "Command Palette", "命令面板", "icons/search.svg")
        .keys("cmd-shift-p")
        .unlisted(),
];

/// The shortcuts as they are shown, in the order of `COMMANDS`.
static SHOWN: LazyLock<Vec<String>> = LazyLock::new(|| {
    let show = |def: &Def| {
        let Some((shift, alt, key)) = def.chord() else { return String::new() };
        let key = match key {
            "up" => "↑".to_string(),
            "down" => "↓".to_string(),
            "=" => "+".to_string(),
            key => key.to_uppercase(),
        };
        format!("⌘{}{}{key}", if shift { "⇧" } else { "" }, if alt { "⌥" } else { "" })
    };
    COMMANDS.iter().map(show).collect()
});

impl Command {
    /// Its shortcut as it is shown, such as `⌘⇧T`; empty if it has none.
    pub fn shortcut(self) -> &'static str {
        let at = COMMANDS.iter().position(|def| def.command == self);
        at.map_or("", |at| SHOWN[at].as_str())
    }

    /// The command of a pressed shortcut. Held keys it doesn't ask for don't matter, unless they
    /// make it another one.
    pub fn of(pressed: &Keystroke) -> Option<Self> {
        let held = &pressed.modifiers;
        // macOS tells the character shift makes, and no longer that shift is held.
        let (key, shifted) = match pressed.key.as_str() {
            "+" => ("=", true),
            "_" => ("-", true),
            "<" => (",", true),
            key => (key, held.shift),
        };
        COMMANDS
            .iter()
            .filter_map(|def| Some((def.command, def.chord()?)))
            .filter(|(_, (shift, alt, wanted))| {
                held.platform && *wanted == key && (shifted || !shift) && (held.alt || !alt)
            })
            .max_by_key(|(_, (shift, alt, _))| u8::from(*shift) + u8::from(*alt))
            .map(|(command, _)| command)
    }
}

/// The commands `input` may be the beginning of, while it is nothing but a slash and a word.
pub fn matching_slash_commands(input: &str) -> Vec<&'static Def> {
    let Some(query) = input.strip_prefix('/').filter(|q| !q.contains([' ', '\n'])) else {
        return Vec::new();
    };
    let query = query.to_ascii_lowercase();
    let named = |def: &&Def| {
        let title = def.title.0.to_ascii_lowercase();
        !def.slash.is_empty() && (def.slash[1..].contains(&query) || title.contains(&query))
    };
    COMMANDS.iter().filter(named).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_runs_its_own_command() {
        for def in COMMANDS.iter().filter(|def| !def.keys.is_empty()) {
            assert_eq!(Command::of(&Keystroke::parse(def.keys).unwrap()), Some(def.command));
        }
        let of = |keys: &'static str| Command::of(&Keystroke::parse(keys).unwrap());
        assert_eq!(of("cmd-shift-b"), Some(Command::Sidebar));
        assert_eq!((of("cmd-t"), of("b"), of("cmd-up")), (None, None, None));
        assert_eq!(Command::SideChat.shortcut(), "⌘⌥S");
        assert_eq!((Command::EditConfig.shortcut(), Command::Clear.shortcut()), ("⌘⇧,", ""));
        assert_eq!(Command::LargerText.shortcut(), "⌘+");
        // As a keyboard tells them with shift.
        assert_eq!(of("cmd-+"), Some(Command::LargerText));
        assert_eq!((of("cmd-_"), of("cmd-<")), (Some(Command::SmallerText), Some(Command::EditConfig)));
    }

    #[test]
    fn slash_commands_match_by_name_and_title() {
        let named = |input: &str| {
            matching_slash_commands(input).iter().map(|def| def.slash).collect::<Vec<_>>()
        };
        assert_eq!(named("/").len(), 9);
        assert_eq!(named("/MOD"), ["/model"]);
        assert_eq!(named("/view"), ["/split"]);
        for none in ["", "hello", "/compact now", "/compact\nnext", "/nonexistent"] {
            assert!(named(none).is_empty(), "{none:?}");
        }
    }
}
