//! What Karas can be told to do, defined once. The keyboard, the menu bar, the command palette,
//! the slash commands, the tooltips, the list of shortcuts and agents all go by this.

use std::sync::LazyLock;

use anyhow::{Context as _, Result, ensure};
use gpui::{Action, App, KeyBinding, Menu, MenuItem, OsAction};
use karas_core::system::i18n::{Lang, tr};

use crate::app::Quit;
use crate::ui::components::{
    InputCopy, InputCut, InputPaste, InputRedo, InputSelectAll, InputUndo,
};

/// Has the window carry out a command.
#[derive(Debug, Clone, PartialEq, Action)]
#[action(namespace = karas, no_json)]
pub struct Run(pub Command);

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
    TurnChanges,
    UncommittedChanges,
    SessionChanges,
    Sidebar,
    Search,
    Find,
    NextAttention,
    PreviousSession,
    NextSession,
    Back,
    Forward,
    SideChat,
    Quote,
    Note,
    EditQueued,
    LargerText,
    SmallerText,
    DefaultText,
    MarkAllRead,
    Settings,
    EditConfig,
    Shortcuts,
    ShowLog,
    Updates,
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
    Def::new(Command::TurnChanges, "Changes: This Turn", "改动：这一轮", "icons/file-diff.svg"),
    Def::new(Command::UncommittedChanges, "Changes: Uncommitted", "改动：未提交", "icons/file-diff.svg"),
    Def::new(Command::SessionChanges, "Changes: Whole Session", "改动：整个会话", "icons/file-diff.svg"),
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
    Def::new(Command::Quote, "Quote Selection", "引用选中的文字", "icons/quote.svg").keys("cmd-'"),
    Def::new(Command::Note, "Note on Selection", "批注选中的文字", "icons/pencil.svg").keys("cmd-alt-m"),
    Def::new(Command::EditQueued, "Edit Queued Message", "编辑排队的消息", "icons/pencil.svg")
        .keys("cmd-shift-e"),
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
    Def::new(Command::Settings, "Settings", "设置", "icons/settings.svg")
        .keys("cmd-,")
        .slash("/settings", "Open Karas preferences", "打开 Karas 偏好设置"),
    Def::new(Command::EditConfig, "Edit settings.jsonc", "编辑 settings.jsonc", "icons/file-text.svg")
        .keys("cmd-shift-,"),
    Def::new(Command::Shortcuts, "Keyboard Shortcuts", "快捷键", "icons/settings.svg").keys("cmd-/"),
    Def::new(Command::ShowLog, "Show Log", "查看日志", "icons/file-text.svg"),
    Def::new(Command::Updates, "Check for Updates", "检查更新", "icons/refresh-cw.svg"),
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

    /// What agents call it, such as `split-view`.
    fn name(self) -> String {
        let mut name = String::new();
        for letter in format!("{self:?}").chars() {
            if letter.is_uppercase() && !name.is_empty() {
                name.push('-');
            }
            name.push(letter.to_ascii_lowercase());
        }
        name
    }

    /// The command a link such as `karas://split-view` is for. Any web page may have one, so none
    /// tells an agent something.
    pub fn of_link(link: &str) -> Option<Self> {
        let name = link.strip_prefix(SCHEME)?.strip_prefix("://")?.trim_end_matches('/');
        for_agents().find(|def| def.command.name() == name).map(|def| def.command)
    }
}

const SCHEME: &str = if karas_core::STABLE { "karas" } else { "karas-dev" };

/// All but those that tell an agent something, or may let a queued message go to one.
fn for_agents() -> impl Iterator<Item = &'static Def> {
    let tells = |c| matches!(c, Command::Compact | Command::Clear | Command::EditQueued);
    COMMANDS.iter().filter(move |def| !tells(def.command))
}

/// Runs `Karas app …` with the arguments after `app` and returns what it prints.
pub fn run_for_agent(args: &[String]) -> Result<String> {
    let name = args.first().filter(|name| !matches!(name.as_str(), "help" | "--help" | "-h"));
    let Some(name) = name else {
        let list = for_agents().map(|d| format!("  {:<20}{}", d.command.name(), d.title.0));
        let list = list.collect::<Vec<_>>().join("\n");
        return Ok(format!(
            "Tells the window of Karas what to do, as if the user had. Only when they ask for it.\n\n\
             Usage: Karas app <command>\n\n{list}"
        ));
    };
    let link = format!("{SCHEME}://{name}");
    Command::of_link(&link)
        .with_context(|| format!("there is no command {name:?}; run `app` for the list"))?;
    let opened = std::process::Command::new("/usr/bin/open").args(["-g", &link]).status()?;
    ensure!(opened.success(), "{} can't be reached", karas_core::APP_NAME);
    Ok(format!("told the window: {name}"))
}

pub fn bind_keys(cx: &mut App) {
    // macOS tells the character shift makes, and no longer that shift is held.
    let shifted = [
        ("cmd-+", Command::LargerText),
        ("cmd-_", Command::SmallerText),
        ("cmd-<", Command::EditConfig),
    ];
    // The menu bar shows the first of a command.
    let own = COMMANDS.iter().filter(|def| !def.keys.is_empty()).map(|def| (def.keys, def.command));
    let all = own.chain(shifted).map(|(keys, command)| KeyBinding::new(keys, Run(command), None));
    cx.bind_keys(all);
    cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
}

/// What the menu bar has besides quitting and editing, `None` being a line between.
const MENUS: [&[Option<Command>]; 4] = [
    &[
        Some(Command::Settings),
        Some(Command::EditConfig),
        Some(Command::Shortcuts),
        None,
        Some(Command::ShowLog),
        Some(Command::Updates),
    ],
    &[
        Some(Command::NewSession),
        Some(Command::SideChat),
        Some(Command::Quote),
        Some(Command::Note),
        Some(Command::EditQueued),
        Some(Command::Compact),
        None,
        Some(Command::Search),
        Some(Command::Find),
        Some(Command::MarkAllRead),
    ],
    &[
        Some(Command::Chat),
        Some(Command::Terminal),
        Some(Command::SplitView),
        None,
        Some(Command::Sidebar),
        Some(Command::Panel),
        Some(Command::Files),
        None,
        Some(Command::TurnChanges),
        Some(Command::UncommittedChanges),
        Some(Command::SessionChanges),
        None,
        Some(Command::LargerText),
        Some(Command::SmallerText),
        Some(Command::DefaultText),
    ],
    &[
        Some(Command::Palette),
        None,
        Some(Command::Back),
        Some(Command::Forward),
        None,
        Some(Command::PreviousSession),
        Some(Command::NextSession),
        Some(Command::NextAttention),
    ],
];

pub fn menu_bar(lang: Lang) -> [Menu; 5] {
    let [app, session, view, go] = MENUS.map(|commands| {
        let item = |command: &Option<Command>| {
            let def = command.and_then(|c| COMMANDS.iter().find(|def| def.command == c));
            def.map_or(MenuItem::separator(), |d| MenuItem::action(d.title(lang), Run(d.command)))
        };
        commands.iter().map(item).collect::<Vec<_>>()
    });
    let quit = [
        MenuItem::separator(),
        MenuItem::action(tr(lang, "Quit Karas", "退出 Karas"), Quit),
    ];
    let edit = [
        MenuItem::os_action(tr(lang, "Undo", "撤销"), InputUndo, OsAction::Undo),
        MenuItem::os_action(tr(lang, "Redo", "重做"), InputRedo, OsAction::Redo),
        MenuItem::separator(),
        MenuItem::os_action(tr(lang, "Cut", "剪切"), InputCut, OsAction::Cut),
        MenuItem::os_action(tr(lang, "Copy", "拷贝"), InputCopy, OsAction::Copy),
        MenuItem::os_action(tr(lang, "Paste", "粘贴"), InputPaste, OsAction::Paste),
        MenuItem::os_action(tr(lang, "Select All", "全选"), InputSelectAll, OsAction::SelectAll),
    ];
    [
        Menu::new(karas_core::APP_NAME).items(app.into_iter().chain(quit)),
        Menu::new(tr(lang, "Session", "会话")).items(session),
        Menu::new(tr(lang, "Edit", "编辑")).items(edit),
        Menu::new(tr(lang, "View", "显示")).items(view),
        Menu::new(tr(lang, "Go", "前往")).items(go),
    ]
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
    fn shortcuts_are_shown_as_on_a_keyboard() {
        assert_eq!(Command::SideChat.shortcut(), "⌘⌥S");
        assert_eq!((Command::EditConfig.shortcut(), Command::Clear.shortcut()), ("⌘⇧,", ""));
        assert_eq!(Command::LargerText.shortcut(), "⌘+");
    }

    #[test]
    fn every_command_is_in_the_menu_bar_unless_it_belongs_to_the_composer() {
        let shown: Vec<Command> = MENUS.iter().copied().flatten().flatten().copied().collect();
        for def in COMMANDS {
            let composer = matches!(def.command, Command::Clear | Command::Model | Command::Effort);
            let times = shown.iter().filter(|c| **c == def.command).count();
            assert_eq!(times, usize::from(!composer), "{:?}", def.command);
        }
    }

    #[test]
    fn a_link_runs_a_command_but_tells_no_agent_anything() {
        let of = |name: &str| Command::of_link(&format!("{SCHEME}://{name}"));
        assert_eq!(of("split-view"), Some(Command::SplitView));
        assert_eq!(of("mark-all-read/"), Some(Command::MarkAllRead));
        assert_eq!((of("clear"), of("compact"), of("")), (None, None, None));
        assert_eq!(Command::of_link("https://split-view"), None);
        assert!(run_for_agent(&["nonsense".to_string()]).is_err());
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
