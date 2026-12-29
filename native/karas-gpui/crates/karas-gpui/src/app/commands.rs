//! What the keyboard and the command palette do.

use gpui::{Context, Focusable, KeyDownEvent, Window};
use karas_core::config::save_config_struct;
use karas_core::i18n::tr;
use karas_core::models::compact_command;

use super::feed::FeedSlot;
use super::{ActiveModal, KarasApp};
use crate::chat_selection::{clear_selection, selected_text};
use crate::chat_view::ActiveSurface;
use crate::files_panel::InspectorTab;
use crate::settings_modal::{PaletteAction, PaletteItem, SettingsPage, filter_palette_items};
use crate::sidebar::{ordered_quick_jump_panes, pane_needs_attention};
use crate::theme::KarasTheme;

impl KarasApp {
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
        {
            self.on_new_chat_key(&ks.key, cx);
            cx.stop_propagation();
            return;
        }
        if ks.key == "escape" {
            if self.lightbox_item.is_some() {
                self.lightbox_item = None;
                self.lightbox_zoom = 1.0;
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if self.active_modal != ActiveModal::None {
                self.active_modal = ActiveModal::None;
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if self.terminal_view.read(cx).is_find_open() {
                self.terminal_view
                    .update(cx, |tv, cx| tv.close_find(window, cx));
                cx.stop_propagation();
                return;
            }
            if self.chat_find_open {
                self.chat_find_open = false;
                self.chat_find_input.update(cx, |i, cx| i.clear(cx));
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if self.model_menu_open
                || self.effort_menu_open
                || self.sidebar_context_menu.is_some()
            {
                self.model_menu_open = false;
                self.effort_menu_open = false;
                self.sidebar_context_menu = None;
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if selected_text().is_some() {
                clear_selection();
                cx.notify();
                cx.stop_propagation();
                return;
            }
        }
        // Command Palette keyboard navigation (Up/Down even if focus is outside text field).
        if self.active_modal == ActiveModal::CommandPalette {
            match ks.key.as_str() {
                "up" => {
                    let q = self.palette_input.read(cx).text().to_string();
                    let all = self.build_palette_items();
                    let count = filter_palette_items(&all, &q).len();
                    if count > 0 {
                        self.palette_idx = (self.palette_idx + count - 1) % count;
                        cx.notify();
                    }
                    cx.stop_propagation();
                    return;
                }
                "down" => {
                    let q = self.palette_input.read(cx).text().to_string();
                    let all = self.build_palette_items();
                    let count = filter_palette_items(&all, &q).len();
                    if count > 0 {
                        self.palette_idx = (self.palette_idx + 1) % count;
                        cx.notify();
                    }
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }
        if ks.modifiers.platform {
            match ks.key.as_str() {
                "c" if !ks.modifiers.shift && !ks.modifiers.control && !ks.modifiers.alt => {
                    if !self.any_text_surface_focused(window, cx) && self.copy_selection(cx) {
                        cx.stop_propagation();
                    }
                }
                "s" if ks.modifiers.alt => {
                    self.toggle_side_chat(window, cx);
                    cx.stop_propagation();
                }
                "v" if !ks.modifiers.shift && !ks.modifiers.control && !ks.modifiers.alt => {
                    if self.active_modal == ActiveModal::None
                        && self.lightbox_item.is_none()
                        && matches!(self.shown_surface(), ActiveSurface::Chat | ActiveSurface::Split)
                        && !self.any_text_surface_focused(window, cx)
                    {
                        let input = self.main_input().clone();
                        let fh = input.read(cx).focus_handle(cx);
                        window.focus(&fh, cx);
                        if let Some(clip) = cx.read_from_clipboard().and_then(|c| c.text())
                            && !clip.is_empty()
                        {
                            input.update(cx, |inp, cx| {
                                let mut next = inp.text().to_string();
                                next.push_str(&clip);
                                inp.set_text(next, cx);
                            });
                            cx.stop_propagation();
                        }
                    }
                }
                "p" if ks.modifiers.shift => {
                    self.open_command_palette(window, cx);
                    cx.stop_propagation();
                }
                "u" if ks.modifiers.shift => {
                    self.jump_next_attention_pane(cx);
                    cx.stop_propagation();
                }
                "up" if ks.modifiers.alt => {
                    self.step_session(-1, cx);
                    cx.stop_propagation();
                }
                "down" if ks.modifiers.alt => {
                    self.step_session(1, cx);
                    cx.stop_propagation();
                }
                "," if ks.modifiers.shift => {
                    self.open_settings(SettingsPage::Config, cx);
                    cx.stop_propagation();
                }
                "," => {
                    if self.active_modal == ActiveModal::Settings {
                        self.active_modal = ActiveModal::None;
                        cx.notify();
                    } else {
                        self.open_settings(SettingsPage::Home, cx);
                    }
                    cx.stop_propagation();
                }
                "/" => {
                    self.open_settings(SettingsPage::Shortcuts, cx);
                    cx.stop_propagation();
                }
                "b" => {
                    self.sidebar_open = !self.sidebar_open;
                    cx.notify();
                    cx.stop_propagation();
                }
                "k" => {
                    self.sidebar_open = true;
                    self.search_open = !self.search_open;
                    if self.search_open {
                        let fh = self.search_input.read(cx).focus_handle(cx);
                        window.focus(&fh, cx);
                    } else {
                        self.search_input.update(cx, |i, cx| i.clear(cx));
                    }
                    cx.notify();
                    cx.stop_propagation();
                }
                "f" => {
                    let term_focused = self
                        .terminal_view
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window);
                    let shown = self.shown_surface();
                    if shown == ActiveSurface::Terminal
                        || (shown == ActiveSurface::Split && term_focused)
                    {
                        self.terminal_view
                            .update(cx, |tv, cx| tv.open_find(window, cx));
                    } else {
                        self.chat_find_open = true;
                        self.chat_find_idx = 0;
                        let fh = self.chat_find_input.read(cx).focus_handle(cx);
                        window.focus(&fh, cx);
                        self.scroll_to_active_chat_find_match(cx);
                        cx.notify();
                    }
                    cx.stop_propagation();
                }
                "p" => {
                    self.inspector_open = true;
                    self.inspector_tab = InspectorTab::Files;
                    self.refresh_inspector(cx);
                    cx.notify();
                    cx.stop_propagation();
                }
                "i" if ks.modifiers.shift => {
                    self.inspector_open = !self.inspector_open;
                    if self.inspector_open {
                        self.refresh_inspector(cx);
                    }
                    cx.notify();
                    cx.stop_propagation();
                }
                "n" => {
                    self.open_new_chat(None, cx);
                    cx.stop_propagation();
                }
                "t" if ks.modifiers.shift => {
                    let next = if self.surface == ActiveSurface::Chat {
                        ActiveSurface::Terminal
                    } else {
                        ActiveSurface::Chat
                    };
                    self.switch_surface(next, window, cx);
                    cx.stop_propagation();
                }
                "\\" => {
                    let next = if self.surface == ActiveSurface::Split {
                        ActiveSurface::Chat
                    } else {
                        ActiveSurface::Split
                    };
                    self.switch_surface(next, window, cx);
                    cx.stop_propagation();
                }
                "[" => {
                    self.go_back(cx);
                    cx.stop_propagation();
                }
                "]" => {
                    self.go_forward(cx);
                    cx.stop_propagation();
                }
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => {
                    if let Ok(idx) = ks.key.parse::<usize>() {
                        let target_id = ordered_quick_jump_panes(self.sessions.snapshot(), &self.partition)
                            .get(idx.saturating_sub(1))
                            .map(|p| p.id.clone());
                        if let Some(pid) = target_id {
                            self.select_pane(pid, cx);
                            cx.stop_propagation();
                        }
                    }
                }
                _ => {}
            }
            return;
        }
        // Alma Type-to-Focus (`hdc_typefocus.go`): typing printable text anywhere in Chat/Split
        // automatically focuses the composer and inserts the character instead of dropping it.
        if !ks.modifiers.control
            && !ks.modifiers.alt
            && self.active_modal == ActiveModal::None
            && self.lightbox_item.is_none()
            && matches!(self.shown_surface(), ActiveSurface::Chat | ActiveSurface::Split)
            && !self.any_text_surface_focused(window, cx)
            && let Some(ch) = ks.key_char.as_deref()
            && !ch.is_empty()
            && !ch.chars().all(|c| c.is_control())
        {
            let ch_owned = ch.to_string();
            let input = self.main_input().clone();
            let fh = input.read(cx).focus_handle(cx);
            window.focus(&fh, cx);
            input.update(cx, |inp, cx| {
                let mut next = inp.text().to_string();
                next.push_str(&ch_owned);
                inp.set_text(next, cx);
            });
            cx.stop_propagation();
        }
    }

    /// Something that takes text has the focus: everything focusable but the window itself.
    fn any_text_surface_focused(&self, window: &Window, cx: &Context<Self>) -> bool {
        window.focused(cx).is_some_and(|focused| focused != self.focus_handle)
    }

    fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_modal == ActiveModal::CommandPalette {
            self.active_modal = ActiveModal::None;
            cx.notify();
            return;
        }
        self.active_modal = ActiveModal::CommandPalette;
        self.palette_idx = 0;
        self.palette_input.update(cx, |i, cx| i.clear(cx));
        let fh = self.palette_input.read(cx).focus_handle(cx);
        window.focus(&fh, cx);
        cx.notify();
    }

    fn step_session(&mut self, delta: isize, cx: &mut Context<Self>) {
        let ordered = ordered_quick_jump_panes(self.sessions.snapshot(), &self.partition);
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
        let ordered = ordered_quick_jump_panes(self.sessions.snapshot(), &self.partition);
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

    pub(super) fn build_palette_items(&self) -> Vec<PaletteItem> {
        let lang = self.lang;
        let mut out = Vec::new();
        let cat_sessions = tr(lang, "Sessions", "会话");
        let cat_bots = tr(lang, "Bots", "机器人");
        let cat_actions = tr(lang, "Actions", "常用命令");
        let cat_themes = tr(lang, "Themes", "主题切换");

        for (idx, p) in ordered_quick_jump_panes(self.sessions.snapshot(), &self.partition)
            .into_iter()
            .enumerate()
        {
            let kb = match idx {
                0 => Some("⌘1"),
                1 => Some("⌘2"),
                2 => Some("⌘3"),
                3 => Some("⌘4"),
                4 => Some("⌘5"),
                5 => Some("⌘6"),
                6 => Some("⌘7"),
                7 => Some("⌘8"),
                8 => Some("⌘9"),
                _ => None,
            };
            out.push(PaletteItem {
                id: format!("pane-{}", p.id),
                category: cat_sessions,
                title: p.conversation_title(),
                subtitle: if !p.workspace_label.is_empty() {
                    p.workspace_label.clone()
                } else {
                    p.display_agent().to_string()
                },
                shortcut: kb,
                icon: "icons/message-square.svg",
                action: PaletteAction::SelectPane(p.id.clone()),
            });
        }

        for bot in &self.workspace.bots {
            out.push(PaletteItem {
                id: format!("bot-{}", bot.id),
                category: cat_bots,
                title: bot.name.clone(),
                subtitle: tr(lang, "Bot", "机器人").to_string(),
                shortcut: None,
                icon: "icons/sparkles.svg",
                action: PaletteAction::SelectBot(bot.id.clone()),
            });
        }

        let actions = [
            ("act-new", tr(lang, "New Session", "新建会话"), Some("⌘N"), "icons/square-pen.svg", PaletteAction::OpenNewChat),
            ("act-split", tr(lang, "Split Chat & Terminal", "分屏对照视图"), Some("⌘\\"), "icons/columns-2.svg", PaletteAction::SwitchSurface(ActiveSurface::Split)),
            ("act-term", tr(lang, "Switch to Ghostty Terminal", "切换到 Ghostty 终端"), Some("⌘⇧T"), "icons/terminal.svg", PaletteAction::SwitchSurface(ActiveSurface::Terminal)),
            ("act-chat", tr(lang, "Switch to Chat View", "切换到对话视图"), None, "icons/message-square.svg", PaletteAction::SwitchSurface(ActiveSurface::Chat)),
            ("act-insp", tr(lang, "Toggle Files & Changes Inspector", "切换文件与变更面板"), Some("⌘⇧I"), "icons/panel-right.svg", PaletteAction::ToggleInspector),
            ("act-files", tr(lang, "Open Workspace File Tree", "打开工作区文件树"), Some("⌘P"), "icons/folder.svg", PaletteAction::OpenFilesTree),
            ("act-sb", tr(lang, "Toggle Sidebar", "收起/展开侧边栏"), Some("⌘B"), "icons/panel-left.svg", PaletteAction::ToggleSidebar),
            ("act-find", tr(lang, "Find in Conversation / Terminal", "在对话或终端中查找"), Some("⌘F"), "icons/search.svg", PaletteAction::OpenFind),
            ("act-attn", tr(lang, "Jump to Next Unread / Needs You", "跳至下一条待处理会话"), Some("⌘⇧U"), "icons/bell-off.svg", PaletteAction::JumpNextAttention),
            ("act-side", tr(lang, "Side Chat", "侧聊"), Some("⌘⌥S"), "icons/message-square.svg", PaletteAction::SideChat),
            ("act-read", tr(lang, "Mark All Read", "全部标为已读"), None, "icons/check-circle.svg", PaletteAction::MarkAllRead),
            (
                "act-group",
                if self.activity.group_by_workspace() {
                    tr(lang, "Group Chats by Status", "会话按状态分组")
                } else {
                    tr(lang, "Group Chats by Workspace", "会话按工作区分组")
                },
                None,
                "icons/folder.svg",
                PaletteAction::GroupByWorkspace,
            ),
            ("act-compact", tr(lang, "Compact Context (/compact)", "压缩上下文 (/compact)"), None, "icons/sparkles.svg", PaletteAction::CompactContext),
            ("act-set", tr(lang, "Open Settings", "打开设置"), Some("⌘,"), "icons/settings.svg", PaletteAction::OpenSettings),
            ("act-cfg", tr(lang, "Edit settings.jsonc", "编辑 settings.jsonc"), Some("⌘⇧,"), "icons/file-text.svg", PaletteAction::OpenSettingsConfig),
        ];
        for (id, title, shortcut, icon, action) in actions {
            out.push(PaletteItem {
                id: id.to_string(),
                category: cat_actions,
                title: title.to_string(),
                subtitle: String::new(),
                shortcut,
                icon,
                action,
            });
        }

        for preset in karas_core::config::THEME_PRESETS {
            out.push(PaletteItem {
                id: format!("theme-{}", preset.id),
                category: cat_themes,
                title: format!("{} · {}", tr(lang, "Theme", "主题"), preset.name),
                subtitle: if preset.light {
                    tr(lang, "Light", "浅色")
                } else {
                    tr(lang, "Dark", "深色")
                }
                .to_string(),
                shortcut: None,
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
        match action {
            PaletteAction::SelectPane(pid) => self.select_pane(pid, cx),
            PaletteAction::SelectBot(bid) => {
                self.active_bot_id = Some(bid.clone());
                if let Some(hid) = self.partition.home_pane_by_bot.get(&bid).cloned() {
                    self.select_pane(hid, cx);
                } else {
                    self.active_pane_id = None;
                    cx.notify();
                }
            }
            PaletteAction::SwitchSurface(surf) => self.switch_surface(surf, window, cx),
            PaletteAction::ToggleSidebar => {
                self.sidebar_open = !self.sidebar_open;
                cx.notify();
            }
            PaletteAction::ToggleInspector => {
                self.inspector_open = !self.inspector_open;
                if self.inspector_open {
                    self.refresh_inspector(cx);
                }
                cx.notify();
            }
            PaletteAction::OpenFilesTree => {
                self.inspector_open = true;
                self.inspector_tab = InspectorTab::Files;
                self.refresh_inspector(cx);
                cx.notify();
            }
            PaletteAction::OpenSettings => self.open_settings(SettingsPage::Home, cx),
            PaletteAction::OpenSettingsConfig => self.open_settings(SettingsPage::Config, cx),
            PaletteAction::OpenNewChat => self.open_new_chat(None, cx),
            PaletteAction::OpenFind => {
                if self.shown_surface() == ActiveSurface::Terminal {
                    self.terminal_view
                        .update(cx, |tv, cx| tv.open_find(window, cx));
                } else {
                    self.chat_find_open = true;
                    self.chat_find_idx = 0;
                    let fh = self.chat_find_input.read(cx).focus_handle(cx);
                    window.focus(&fh, cx);
                    cx.notify();
                }
            }
            PaletteAction::CompactContext => {
                let ag = self
                    .active_pane()
                    .map(|p| p.display_agent().to_string())
                    .unwrap_or_else(|| "omp".to_string());
                if let Some(cmd) = compact_command(&ag) {
                    self.send_slash_command(cmd.to_string(), cx);
                }
            }
            PaletteAction::JumpNextAttention => self.jump_next_attention_pane(cx),
            PaletteAction::SideChat => self.open_side_chat(None, window, cx),
            PaletteAction::GroupByWorkspace => self.toggle_group_by_workspace(cx),
            PaletteAction::MarkAllRead => {
                self.activity.mark_all_read();
                self.share_seen(cx);
                cx.notify();
            }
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

    pub(super) fn execute_palette_action_no_win(&mut self, action: PaletteAction, cx: &mut Context<Self>) {
        match action {
            PaletteAction::SelectPane(pid) => self.select_pane(pid, cx),
            PaletteAction::SelectBot(bid) => {
                self.active_bot_id = Some(bid.clone());
                if let Some(hid) = self.partition.home_pane_by_bot.get(&bid).cloned() {
                    self.select_pane(hid, cx);
                } else {
                    self.active_pane_id = None;
                    cx.notify();
                }
            }
            PaletteAction::SwitchSurface(surf) => {
                self.surface = surf;
                self.sync_terminal(cx);
                cx.notify();
            }
            PaletteAction::ToggleSidebar => {
                self.sidebar_open = !self.sidebar_open;
                cx.notify();
            }
            PaletteAction::ToggleInspector => {
                self.inspector_open = !self.inspector_open;
                if self.inspector_open {
                    self.refresh_inspector(cx);
                }
                cx.notify();
            }
            PaletteAction::OpenFilesTree => {
                self.inspector_open = true;
                self.inspector_tab = InspectorTab::Files;
                self.refresh_inspector(cx);
                cx.notify();
            }
            PaletteAction::OpenSettings => self.open_settings(SettingsPage::Home, cx),
            PaletteAction::OpenSettingsConfig => self.open_settings(SettingsPage::Config, cx),
            PaletteAction::OpenNewChat => self.open_new_chat(None, cx),
            PaletteAction::OpenFind => {
                self.chat_find_open = true;
                self.chat_find_idx = 0;
                cx.notify();
            }
            PaletteAction::CompactContext => {
                let ag = self
                    .active_pane()
                    .map(|p| p.display_agent().to_string())
                    .unwrap_or_else(|| "omp".to_string());
                if let Some(cmd) = compact_command(&ag) {
                    self.send_slash_command(cmd.to_string(), cx);
                }
            }
            PaletteAction::JumpNextAttention => self.jump_next_attention_pane(cx),
            PaletteAction::SideChat => {
                self.side_open = true;
                self.refresh_feed(FeedSlot::Side, cx);
                cx.notify();
            }
            PaletteAction::GroupByWorkspace => self.toggle_group_by_workspace(cx),
            PaletteAction::MarkAllRead => {
                self.activity.mark_all_read();
                self.share_seen(cx);
                cx.notify();
            }
            PaletteAction::ApplyTheme(tid) => {
                self.cfg.theme = tid.clone();
                if tid == "paper" {
                    self.cfg.appearance = "light".to_string();
                } else if self.cfg.appearance == "light" {
                    self.cfg.appearance = "dark".to_string();
                }
                let _ = save_config_struct(&self.cfg, Some(&self.cfg_raw));
                self.theme = KarasTheme::resolve(&self.cfg, gpui::WindowAppearance::Dark);
                cx.notify();
            }
        }
    }
}
