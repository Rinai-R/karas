//! Carries out commands, and what the keyboard and the command palette ask for besides them.

use gpui::{Context, Focusable, KeyDownEvent, Window};
use karas_core::agents::models::compact_command;
use karas_core::herdr::HerdrPane;
use karas_core::system::config::ChatConfig;
use karas_core::review::starts::Scope;
use karas_core::system::i18n::tr;
use karas_core::system::logging::log_path;

use super::notices::come_forward;
use super::{ActiveModal, KarasApp};
use crate::chat::header::ActiveSurface;
use crate::command::{COMMANDS, Command};
use crate::content::chat_selection::{clear_selection, copy_selection, selected_text};
use crate::inspector::files_panel::InspectorTab;
use crate::platform::opening::{self, Kind};
use crate::settings::settings_modal::{
    PaletteAction, PaletteItem, SettingsPage, filter_palette_items, palette_row,
};
use crate::sidebar::panes::{chats_and_waiting, ordered_quick_jump_panes, pane_needs_attention};

impl KarasApp {
    /// Runs the command of a link. An agent's leaves the window where it is, unless it was closed.
    pub(crate) fn follow_link(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.put_away {
            come_forward(window, cx);
        }
        self.run(command, window, cx);
    }

    pub(crate) fn run(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            Command::Compact => self.compact_session(cx),
            Command::Clear => self.send_slash_command("/clear".to_string(), cx),
            Command::Model => {
                self.model_menu_open = true;
                self.effort_menu_open = false;
                self.ensure_active_models_loaded(cx);
            }
            Command::Effort => {
                self.effort_menu_open = true;
                self.model_menu_open = false;
            }
            Command::NewSession => self.open_new_chat(None, cx),
            Command::SplitView => self.toggle_surface(ActiveSurface::Split, window, cx),
            Command::Terminal => self.toggle_surface(ActiveSurface::Terminal, window, cx),
            Command::Chat => self.switch_surface(ActiveSurface::Chat, window, cx),
            Command::Panel => {
                self.inspector_open = !self.inspector_open;
                if self.inspector_open {
                    self.refresh_inspector(cx);
                }
            }
            Command::Files => {
                self.inspector_open = true;
                self.inspector_tab = InspectorTab::Files;
                self.refresh_inspector(cx);
            }
            Command::TurnChanges => self.open_scope(Scope::Turn, cx),
            Command::UncommittedChanges => self.open_scope(Scope::Uncommitted, cx),
            Command::SessionChanges => self.open_scope(Scope::Session, cx),
            Command::Sidebar => self.sidebar_open = !self.sidebar_open,
            Command::Search => {
                self.sidebar_open = true;
                self.toggle_search(window, cx);
            }
            Command::Find => self.open_find(window, cx),
            Command::NextAttention => self.jump_next_attention_pane(cx),
            Command::PreviousSession => self.step_session(-1, cx),
            Command::NextSession => self.step_session(1, cx),
            Command::Back => self.go_back(cx),
            Command::Forward => self.go_forward(cx),
            Command::SideChat if self.has_picked_in_terminal(cx) => self.ask_about_terminal(window, cx),
            Command::SideChat => self.toggle_side_chat(window, cx),
            Command::Quote => self.quote_what_is_selected(window, cx),
            Command::Note => self.note_selection(window, cx),
            Command::EditQueued => {
                if !self.edit_last_queued(window, cx)
                    && let Some(last) = self.queue_view().waiting.last()
                {
                    // It says why not.
                    self.edit_queued(&last.id, window, cx);
                }
            }
            Command::LargerText => self.mutate_config(window, cx, |c| {
                c.chat.font_size = (c.chat.font_size + 1).min(24);
            }),
            Command::SmallerText => self.mutate_config(window, cx, |c| {
                c.chat.font_size = c.chat.font_size.saturating_sub(1).max(10);
            }),
            Command::DefaultText => self.mutate_config(window, cx, |c| {
                c.chat.font_size = ChatConfig::default().font_size;
            }),
            Command::MarkAllRead => {
                self.activity.mark_all_read();
                self.share_seen(cx);
            }
            Command::Settings if self.active_modal == ActiveModal::Settings => self.close_modal(),
            Command::Settings => self.open_settings(SettingsPage::Home, cx),
            Command::EditConfig => self.open_settings(SettingsPage::Config, cx),
            Command::Shortcuts => self.open_settings(SettingsPage::Shortcuts, cx),
            Command::ShowLog => opening::open(Kind::File, log_path().to_string_lossy()),
            Command::Updates => {
                self.open_settings(SettingsPage::About, cx);
                self.look_for_update(true, cx);
            }
            Command::Palette => self.open_command_palette(window, cx),
        }
        cx.notify();
    }

    /// Runs a command picked in the composer, in place of what was typed to find it.
    pub(super) fn run_slash(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composer_input.update(cx, |input, cx| input.clear(cx));
        self.slash_idx = 0;
        self.run(command, window, cx);
    }

    pub(super) fn compact_session(&mut self, cx: &mut Context<Self>) {
        let agent = self.active_pane().map_or("omp", |p| p.display_agent());
        if let Some(command) = compact_command(agent) {
            self.send_slash_command(command.to_string(), cx);
        }
    }

    fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = !self.search_open;
        // Not when it closes, where one would see it go empty.
        if !self.search_open {
            return;
        }
        self.search_input.update(cx, |i, cx| i.clear(cx));
        // The message gets it back anyway, and may be another one's by then. The palette is gone.
        let passing = [&self.palette_input, &self.composer_input, &self.topics.input];
        self.focus_before_search = window
            .focused(cx)
            .filter(|now| passing.iter().all(|input| input.read(cx).focus_handle(cx) != *now));
        let search = self.search_input.read(cx).focus_handle(cx);
        window.focus(&search, cx);
    }

    fn toggle_surface(
        &mut self,
        surface: ActiveSurface,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next = if self.surface == surface { ActiveSurface::Chat } else { surface };
        self.switch_surface(next, window, cx);
    }

    fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.shown_surface();
        let in_terminal = self.terminal_view.read(cx).focus_handle(cx).is_focused(window);
        if shown == ActiveSurface::Terminal || (shown == ActiveSurface::Split && in_terminal) {
            self.terminal_view.update(cx, |tv, cx| tv.open_find(window, cx));
            return;
        }
        if !self.chat_find_open {
            self.chat_find_input.update(cx, |i, cx| i.clear(cx));
        }
        self.chat_find_open = true;
        self.chat_find_idx = 0;
        let find = self.chat_find_input.read(cx).focus_handle(cx);
        window.focus(&find, cx);
        self.scroll_to_active_chat_find_match(cx);
    }

    pub(super) fn on_global_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
        if ks.key == "enter" && self.active_modal == ActiveModal::CloseSession {
            self.close_asked_session(cx);
            cx.stop_propagation();
            return;
        }
        if self.active_modal == ActiveModal::NewChat
            && ks.key != "escape"
            && !ks.modifiers.platform
            && !self.new_session.typing
        {
            self.on_new_chat_key(&ks.key, ks.modifiers.shift, window, cx);
            cx.stop_propagation();
            return;
        }
        if self.spaces.open.is_some()
            && !ks.modifiers.modified()
            && ks.key != "escape"
            && !self.any_text_surface_focused(window, cx)
        {
            if self.on_space_menu_key(&ks.key, cx) {
                cx.stop_propagation();
                return;
            }
            // Without a field to search, what is typed goes to the composer.
            self.spaces.open = None;
            cx.notify();
        }
        if self.scopes.menu.is_some()
            && !ks.modifiers.modified()
            && ks.key != "escape"
            && !self.any_text_surface_focused(window, cx)
        {
            if self.on_scope_menu_key(&ks.key, cx) {
                cx.stop_propagation();
                return;
            }
            self.scopes.menu = None;
            cx.notify();
        }
        if ks.key == "escape" && self.close_topmost(window, cx) {
            cx.notify();
            cx.stop_propagation();
            return;
        }
        // Also while the palette's input doesn't have the focus.
        if self.active_modal == ActiveModal::CommandPalette
            && let Some(by) = match ks.key.as_str() {
                "up" => Some(-1),
                "down" => Some(1),
                _ => None,
            }
        {
            self.step_palette(by, cx);
            cx.stop_propagation();
            return;
        }
        if ks.modifiers.platform {
            let plain = !ks.modifiers.shift && !ks.modifiers.control && !ks.modifiers.alt;
            let done = match ks.key.as_str() {
                "c" if plain => {
                    !self.any_text_surface_focused(window, cx) && copy_selection(cx).is_some()
                }
                "v" if plain => self.paste_into_main_input(window, cx),
                key => self.jump_to_session(key, cx),
            };
            if done {
                cx.stop_propagation();
            }
            return;
        }
        // What is typed while nothing takes text goes to the composer.
        if !ks.modifiers.control
            && !ks.modifiers.alt
            && self.takes_stray_text(window, cx)
            && let Some(typed) = ks.key_char.as_deref()
            && !typed.is_empty()
            && !typed.chars().all(char::is_control)
        {
            self.add_to_main_input(typed, window, cx);
            cx.stop_propagation();
        }
    }

    /// Closes what lies on top, if anything does.
    fn close_topmost(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(viewer) = self.viewer.clone() {
            if !viewer.update(cx, |viewer, cx| viewer.step_back(cx)) {
                // It gives the keyboard back.
                self.viewer = None;
            }
        } else if self.active_modal == ActiveModal::NewChat && self.step_back_in_new_session(window, cx)
            || self.active_modal == ActiveModal::Settings && self.step_back_on_remote_page(cx)
        {
            // Only what is open in it is closed.
        } else if self.active_modal != ActiveModal::None {
            self.close_modal();
        } else if let Some(browser) = self.browser.clone().filter(|b| b.read(cx).noting_has_keys(window, cx)) {
            browser.update(cx, |browser, cx| browser.step_back(cx));
        } else if self.spaces.open.is_some() {
            self.step_back_in_space_menu(cx);
        } else if self.scopes.menu.take().is_some() {
            // Nothing was picked.
        } else if self.terminal_view.read(cx).is_find_open() {
            self.terminal_view.update(cx, |tv, cx| tv.close_find(window, cx));
        } else if self.chat_find_open {
            self.chat_find_open = false;
        } else if self.model_menu_open
            || self.effort_menu_open
            || self.sidebar_context_menu.is_some()
        {
            self.model_menu_open = false;
            self.effort_menu_open = false;
            self.sidebar_context_menu = None;
        } else if self.close_note(cx) {
            // As in a picture, what it says is kept.
        } else if self.shows_changes() && self.close_review_form(cx) {
            // What was written in it is kept.
        } else if self.is_comment_in_hand(window, cx) {
            self.leave_comment(window, cx);
        } else if selected_text().is_some() {
            clear_selection();
        } else {
            return false;
        }
        true
    }

    /// Something that takes text has the focus: everything focusable but the window itself.
    pub(super) fn any_text_surface_focused(&self, window: &Window, cx: &Context<Self>) -> bool {
        window.focused(cx).is_some_and(|focused| focused != self.focus_handle)
    }

    /// The composer is there, and nothing else takes what is typed.
    fn takes_stray_text(&self, window: &Window, cx: &Context<Self>) -> bool {
        self.active_modal == ActiveModal::None
            && self.viewer.is_none()
            && matches!(self.shown_surface(), ActiveSurface::Chat | ActiveSurface::Split)
            && !self.any_text_surface_focused(window, cx)
    }

    fn add_to_main_input(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.main_input().clone();
        let focus = input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        input.update(cx, |input, cx| {
            let next = format!("{}{text}", input.text());
            input.set_text(next, cx);
        });
    }

    pub(super) fn paste_into_main_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.takes_stray_text(window, cx) {
            return false;
        }
        let Some(copied) = cx.read_from_clipboard() else { return false };
        if self.topics.open.is_some() {
            // Topics take no files, but their paths.
            self.add_to_main_input(&copied.text().unwrap_or_default(), window, cx);
        } else {
            self.add_to_main_input("", window, cx);
            self.composer_input.update(cx, |input, cx| input.paste(&copied, window, cx));
        }
        true
    }

    /// Those of the picked workspace, in the order of the sidebar.
    pub(super) fn sessions_in_view(&self) -> Vec<&HerdrPane> {
        ordered_quick_jump_panes(self.sessions.snapshot(), &self.partition, self.selected_workspace())
    }

    fn jump_to_session(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Ok(number @ 1..=9) = key.parse::<usize>() else { return false };
        let ordered = self.sessions_in_view();
        let Some(id) = ordered.get(number - 1).map(|p| p.id.clone()) else { return false };
        self.select_pane(id, cx);
        true
    }

    fn step_session(&mut self, delta: isize, cx: &mut Context<Self>) {
        let ordered = self.sessions_in_view();
        if ordered.is_empty() {
            return;
        }
        let cur = self
            .active_pane_id
            .as_deref()
            .and_then(|aid| ordered.iter().position(|p| p.id == aid))
            .unwrap_or(0);
        let next = ((cur as isize + delta).rem_euclid(ordered.len() as isize)) as usize;
        let pid = ordered[next].id.clone();
        self.select_pane(pid, cx);
    }

    fn jump_next_attention_pane(&mut self, cx: &mut Context<Self>) {
        let ordered = chats_and_waiting(self.sessions.snapshot(), &self.partition);
        let unread = self.activity.unread_set();
        let candidate = ordered
            .iter()
            .find(|p| {
                self.active_pane_id.as_deref() != Some(p.id.as_str())
                    && (pane_needs_attention(p) || unread.contains(&p.id))
            })
            .or_else(|| {
                ordered
                    .iter()
                    .find(|p| pane_needs_attention(p) || unread.contains(&p.id))
            })
            .map(|p| p.id.clone());
        if let Some(pid) = candidate {
            self.select_pane(pid, cx);
        }
    }

    // ---- Command palette ----

    fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_modal == ActiveModal::CommandPalette {
            self.active_modal = ActiveModal::None;
            return;
        }
        self.open_palette(None, window, cx);
    }

    /// With the archived sessions of a bot, or with everything else.
    pub(super) fn open_palette(
        &mut self,
        archived_of: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.archive.listed = archived_of;
        self.active_modal = ActiveModal::CommandPalette;
        self.palette_idx = 0;
        self.palette_scroll.set_offset(Default::default());
        let hint = self.palette_hint();
        self.palette_input.update(cx, |i, cx| {
            i.placeholder = hint.into();
            i.clear(cx);
        });
        let fh = self.palette_input.read(cx).focus_handle(cx);
        window.focus(&fh, cx);
    }

    pub(super) fn palette_hint(&self) -> &'static str {
        match self.archive.listed {
            Some(_) => tr(self.lang, "Search archived sessions…", "搜索已归档的会话…"),
            None => tr(
                self.lang,
                "Jump to session, bot, theme, or action…",
                "快速跳转会话、机器人、主题或命令…",
            ),
        }
    }

    pub(super) fn step_palette(&mut self, by: isize, cx: &mut Context<Self>) {
        let all = self.build_palette_items();
        let found = filter_palette_items(&all, self.palette_input.read(cx).text());
        if !found.is_empty() {
            self.palette_idx =
                (self.palette_idx as isize + by).rem_euclid(found.len() as isize) as usize;
            self.palette_scroll.scroll_to_item(palette_row(&found, self.palette_idx));
            cx.notify();
        }
    }

    /// Does what the highlighted entry says.
    pub(super) fn pick_from_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let all = self.build_palette_items();
        let found = filter_palette_items(&all, self.palette_input.read(cx).text());
        if let Some(item) = found.get(self.palette_idx % found.len().max(1)) {
            let action = item.action.clone();
            self.execute_palette_action(action, window, cx);
        }
    }

    pub(super) fn build_palette_items(&self) -> Vec<PaletteItem> {
        if let Some(bot) = &self.archive.listed {
            return self.archived_items(bot);
        }
        const JUMPS: [&str; 9] = ["⌘1", "⌘2", "⌘3", "⌘4", "⌘5", "⌘6", "⌘7", "⌘8", "⌘9"];
        let lang = self.lang;
        let mut out = Vec::new();

        // Any can be looked for. The numbers go by those in the sidebar.
        let numbered = self.sessions_in_view();
        let ordered = chats_and_waiting(self.sessions.snapshot(), &self.partition);
        for p in ordered {
            let number = numbered.iter().position(|shown| shown.id == p.id);
            out.push(PaletteItem {
                id: format!("pane-{}", p.id),
                category: tr(lang, "Sessions", "会话"),
                title: p.conversation_title(),
                subtitle: if !p.workspace_label.is_empty() {
                    p.workspace_label.clone()
                } else {
                    p.display_agent().to_string()
                },
                shortcut: number.and_then(|number| JUMPS.get(number).copied()),
                at: String::new(),
                icon: "icons/message-square.svg",
                action: PaletteAction::SelectPane(p.id.clone()),
            });
        }

        for bot in &self.workspace.bots {
            out.push(PaletteItem {
                id: format!("bot-{}", bot.id),
                category: tr(lang, "Bots", "机器人"),
                title: bot.name.clone(),
                subtitle: tr(lang, "Bot", "机器人").to_string(),
                shortcut: None,
                at: String::new(),
                icon: "icons/sparkles.svg",
                action: PaletteAction::SelectBot(bot.id.clone()),
            });
        }

        for def in COMMANDS.iter().filter(|def| def.listed) {
            out.push(PaletteItem {
                id: format!("act-{:?}", def.command),
                category: tr(lang, "Actions", "常用命令"),
                title: def.title(lang).to_string(),
                subtitle: String::new(),
                shortcut: Some(def.command.shortcut()).filter(|keys| !keys.is_empty()),
                at: String::new(),
                icon: def.icon,
                action: PaletteAction::Run(def.command),
            });
        }

        for preset in karas_core::system::config::THEME_PRESETS {
            out.push(PaletteItem {
                id: format!("theme-{}", preset.id),
                category: tr(lang, "Themes", "主题切换"),
                title: format!("{} · {}", tr(lang, "Theme", "主题"), preset.name),
                subtitle: if preset.light {
                    tr(lang, "Light", "浅色")
                } else {
                    tr(lang, "Dark", "深色")
                }
                .to_string(),
                shortcut: None,
                at: String::new(),
                icon: "icons/sparkles.svg",
                action: PaletteAction::ApplyTheme(preset.id.to_string()),
            });
        }
        out
    }

    pub(super) fn execute_palette_action(
        &mut self,
        action: PaletteAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.active_modal = ActiveModal::None;
        cx.notify();
        match action {
            PaletteAction::Run(command) => self.run(command, window, cx),
            PaletteAction::SelectPane(pid) => self.select_pane(pid, cx),
            PaletteAction::SelectBot(bid) => self.select_bot(bid, cx),
            PaletteAction::OpenArchived(record) => self.open_archived(&record, cx),
            PaletteAction::ApplyTheme(tid) => {
                self.mutate_config(window, cx, |c| {
                    c.theme = tid.clone();
                    if tid == "paper" {
                        c.appearance = "light".to_string();
                    } else if c.appearance == "light" {
                        c.appearance = "dark".to_string();
                    }
                });
            }
        }
    }
}
