//! Root GPUI Application State (`KarasApp`) orchestrating:
//! - Live `herdr-core` Unix-socket polling & transcript JSONL tailing
//! - `~/.config/karas/settings.jsonc` & `workspace.json` hot-reload (<500ms)
//! - Sidebar, Chat View, Ghostty Terminal View, Files/Changes Inspector, and Modals
//! - Deterministic real-Metal screenshot suite mode (`--screenshot-suite <dir>`)

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use gpui::{
    AnimationExt, App, ClipboardItem, Context, Entity, FocusHandle, Focusable, KeyDownEvent,
    ModifiersChangedEvent, MouseButton, MouseMoveEvent, MouseUpEvent, Window, div, prelude::*,
};
use karas_core::activity::{ActivityTracker, NotificationEvent};
use karas_core::config::{
    KarasConfig, VersionRow, inspect_config, load_config_checked, load_version_history,
    record_version, save_config_struct, save_config_text, settings_path,
};
use karas_core::herdr::{HerdrClient, HerdrPane, HerdrSnapshot};
use karas_core::i18n::{Lang, detect_lang, tr};
use karas_core::models::{
    AgentLaunch, compact_command, effort_switch_command, load_agent_models_cached,
    model_switch_command, refresh_agent_models,
};
use karas_core::openui::build_openui_submit_payload;
use karas_core::prompt::{PendingPrompt, parse_screen_prompt};
use karas_core::transcript::{
    AgentSettings, ChatItem, ChatItemKind, TodoItem, ToolCall, TranscriptSnapshot,
    find_transcript_for_pane, parse_transcript_file,
};
use karas_core::workspace::{
    BOT_COLORS, BOT_PRESETS, BotPartition, KarasBot, KarasProfileSession, KarasWorkspaceFile,
    encode_avatar_file, load_workspace, partition_bot_panes, save_workspace, workspace_path,
};

use crate::chat_view::{
    ActiveSurface, ChatBodyCallbacks, ChatBodyProps, ChatHeaderProps, PendingAttachment,
    chat_find_match_scroll_index, render_chat_body, render_chat_header,
};
use crate::components::{InputEvent, KarasTextInput};
use crate::composer_extras::{
    ComposerMemory, QueuedPrompt, extract_at_mention_query, matching_slash_commands,
    matching_workspace_files,
};
use crate::files_panel::{
    InspectorSnapshot, InspectorTab, load_inspector_snapshot, render_files_panel,
};
use crate::macos_chrome::{
    open_external_path, pick_local_file, post_desktop_notification, set_dock_badge,
};
use crate::markdown::{active_chat_selection_text, clear_chat_selection};
use crate::motion::HDS_SPRING;
use crate::rich_media::{LightboxItem, mermaid_to_svg, rasterize_svg_cached, render_lightbox_modal};
use crate::settings_modal::{
    BotEditorProps, CommandPaletteProps, NewChatModalProps, PaletteAction, PaletteItem,
    SettingsModalCallbacks, SettingsModalProps, SettingsPage, filter_palette_items,
    render_bot_editor_modal, render_command_palette_modal, render_new_chat_modal,
    render_settings_modal,
};
use crate::sidebar::{
    SidebarCallbacks, SidebarViewData, ordered_quick_jump_panes, pane_needs_attention,
    render_sidebar,
};
use crate::terminal_view::GhosttyTerminalView;
use crate::theme::KarasTheme;

#[derive(Debug, Clone, Default)]
pub struct LaunchOptions {
    pub screenshot_suite_dir: Option<PathBuf>,
    pub terminal_stress_dir: Option<PathBuf>,
    pub settings_audit_dir: Option<PathBuf>,
    pub rich_media_suite_dir: Option<PathBuf>,
    pub long_chat_suite_dir: Option<PathBuf>,
    pub prompt_suite_dir: Option<PathBuf>,
    pub sidebar_inbox_dir: Option<PathBuf>,
    pub flagship_suite_dir: Option<PathBuf>,
    pub wave2_suite_dir: Option<PathBuf>,
    pub quality_audit_dir: Option<PathBuf>,
    pub demo_rich: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveModal {
    None,
    Settings,
    BotEditor,
    NewChat,
    CommandPalette,
}

pub struct KarasApp {
    focus_handle: FocusHandle,
    lang: Lang,
    cfg: KarasConfig,
    cfg_raw: String,
    last_valid_cfg_raw: String,
    cfg_mtime: Option<SystemTime>,
    external_cfg_error: Option<String>,
    theme: KarasTheme,
    version_history: Vec<VersionRow>,
    workspace: KarasWorkspaceFile,
    workspace_mtime: Option<SystemTime>,
    partition: BotPartition,

    herdr: Option<HerdrClient>,
    snapshot: HerdrSnapshot,
    active_pane_id: Option<String>,
    active_bot_id: Option<String>,
    surface: ActiveSurface,

    transcript: TranscriptSnapshot,
    transcript_key: (Option<PathBuf>, u64),
    chat_scroll_handle: gpui::ScrollHandle,
    sidebar_scroll_handle: gpui::ScrollHandle,
    chat_pinned_bottom: bool,
    chat_visible_limit: usize,
    pending_prompt: Option<PendingPrompt>,
    model_cache: HashMap<String, AgentLaunch>,
    refreshed_agents: HashSet<String>,
    activity: ActivityTracker,
    composer_mem: ComposerMemory,
    sidebar_open: bool,
    search_open: bool,
    more_menu_open: bool,
    sidebar_context_menu: Option<(String, f32, f32)>,
    cmd_held: bool,
    unread_only: bool,
    resizing_sidebar: bool,
    resizing_split: bool,
    resizing_inspector: bool,
    split_ratio: f32,
    inspector_width: f32,
    working_since: HashMap<String, Instant>,
    selected_workspace: Option<String>,
    bots_collapsed: bool,
    expanded_bots: HashSet<String>,
    expanded_groups: HashSet<String>,
    expanded_tools: HashSet<String>,
    nav_back: Vec<String>,
    nav_fwd: Vec<String>,
    slash_idx: usize,
    file_mention_idx: usize,
    chat_find_open: bool,
    chat_find_idx: usize,
    palette_idx: usize,
    copied_msg_id: Option<String>,
    queued_prompts: HashMap<String, Vec<QueuedPrompt>>,
    inspector_open: bool,
    inspector_tab: InspectorTab,
    inspector_expanded_dirs: HashSet<PathBuf>,
    inspector_snap: InspectorSnapshot,
    openui_form_state: HashMap<String, BTreeMap<String, serde_json::Value>>,
    submitted_openui: HashSet<String>,

    model_menu_open: bool,
    effort_menu_open: bool,
    attachments: Vec<PendingAttachment>,
    status_banner: Option<String>,
    active_modal: ActiveModal,
    lightbox_item: Option<LightboxItem>,
    lightbox_zoom: f32,
    settings_page: SettingsPage,
    settings_page_seq: u64,
    settings_page_dir: f32,
    settings_versions_open: bool,
    jsonc_error: Option<String>,
    jsonc_saved_flash: bool,
    bot_draft: KarasBot,
    bot_is_new: bool,
    new_chat_agent: String,

    // Child entities
    terminal_view: Entity<GhosttyTerminalView>,
    composer_input: Entity<KarasTextInput>,
    search_input: Entity<KarasTextInput>,
    chat_find_input: Entity<KarasTextInput>,
    palette_input: Entity<KarasTextInput>,
    model_search_input: Entity<KarasTextInput>,
    jsonc_input: Entity<KarasTextInput>,
    bot_name_input: Entity<KarasTextInput>,
    bot_prompt_input: Entity<KarasTextInput>,
    new_chat_cwd_input: Entity<KarasTextInput>,
    demo_rich: bool,
    _bg_tasks: Vec<gpui::Task<()>>,
}

impl KarasApp {
    pub fn new(opts: LaunchOptions, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let lang = detect_lang();
        let (cfg_res, cfg_raw, cfg_mtime) = load_config_checked(lang);
        let (cfg, external_cfg_error) = match cfg_res {
            Ok(c) => (c, None),
            Err(err) => (KarasConfig::default(), Some(err)),
        };
        let last_valid_cfg_raw = if external_cfg_error.is_none() {
            cfg_raw.clone()
        } else {
            serde_json::to_string_pretty(&cfg).unwrap_or_else(|_| "{}\n".to_string())
        };
        let theme = KarasTheme::resolve(&cfg, window.appearance());
        window.set_background_appearance(KarasTheme::window_background_appearance(&cfg));
        let version_history = load_version_history();
        let (workspace, workspace_mtime) = load_workspace();
        let herdr = HerdrClient::connect_default();
        let snapshot = herdr
            .as_ref()
            .and_then(|c| c.fetch_snapshot().ok())
            .unwrap_or_default();

        let live_pairs: Vec<(String, String)> = snapshot
            .panes
            .iter()
            .map(|p| (p.id.clone(), p.address.clone()))
            .collect();
        let partition = partition_bot_panes(&workspace, &live_pairs);
        let active_pane_id = snapshot.panes.first().map(|p| p.id.clone());

        let terminal_view = cx.new(|cx| GhosttyTerminalView::new(herdr.clone(), &cfg, theme, cx));

        let composer_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(
                cx,
                tr(
                    lang,
                    "Ask anything… (Enter to send, Shift+Enter for newline)",
                    "输入消息…（Enter 发送，Shift+Enter 换行）",
                ),
                true,
                true,
            );
            inp.font_size = theme.ui_font(cfg.ui.font_size);
            inp.apply_theme(&theme);
            inp
        });
        let search_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, tr(lang, "Filter chats…", "筛选会话…"), false, false);
            inp.font_size = 12.0;
            inp.apply_theme(&theme);
            inp
        });
        let model_search_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, tr(lang, "Search models…", "搜索模型…"), false, false);
            inp.font_size = 12.0;
            inp.apply_theme(&theme);
            inp
        });
        let jsonc_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, "{}", true, false);
            inp.monospace = true;
            inp.max_visible_lines = None;
            inp.font_size = 12.0;
            inp.apply_theme(&theme);
            inp
        });
        let bot_name_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, tr(lang, "Bot name", "机器人名称"), false, false);
            inp.font_size = 13.0;
            inp.apply_theme(&theme);
            inp
        });
        let bot_prompt_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(
                cx,
                tr(lang, "Optional default instructions…", "可选默认指令…"),
                true,
                false,
            );
            inp.font_size = 12.5;
            inp.apply_theme(&theme);
            inp
        });
        let new_chat_cwd_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, "/Users/...", false, false);
            inp.monospace = true;
            inp.font_size = 12.0;
            inp.apply_theme(&theme);
            inp
        });
        let chat_find_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(
                cx,
                tr(lang, "Find in conversation…", "在会话中查找…"),
                false,
                true,
            );
            inp.font_size = 12.0;
            inp.apply_theme(&theme);
            inp
        });
        let palette_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(
                cx,
                tr(lang, "Jump to session, bot, theme, or action…", "快速跳转会话、机器人、主题或命令…"),
                false,
                true,
            );
            inp.font_size = 13.0;
            inp.apply_theme(&theme);
            inp
        });
        // Subscribe to Composer submission, live slash-command & @-file mention updates,
        // clipboard image/file paste, prompt history recall, and Tab completion.
        let sub_comp = cx.subscribe(&composer_input, |this, _, ev, cx| match ev {
            InputEvent::Submitted(_) => {
                let raw = this.composer_input.read(cx).text().to_string();
                let slash = matching_slash_commands(&raw);
                if !slash.is_empty() {
                    let idx = this.slash_idx.min(slash.len() - 1);
                    let cmd = slash[idx].cmd;
                    this.execute_slash_command(cmd, cx);
                    return;
                }
                let mentions = this.active_file_mentions(&raw);
                if !mentions.is_empty() {
                    let idx = this.file_mention_idx.min(mentions.len() - 1);
                    let picked = mentions[idx].clone();
                    this.insert_file_mention(&picked, cx);
                    return;
                }
                this.send_composer(cx);
            }
            InputEvent::Changed(_) => {
                this.slash_idx = 0;
                this.file_mention_idx = 0;
                cx.notify();
            }
            InputEvent::PastedImage { format, bytes } => {
                this.handle_pasted_image(format, bytes, cx);
            }
            InputEvent::PastedFiles(paths) => {
                this.handle_pasted_files(paths, cx);
            }
            InputEvent::HistoryPrev => {
                let raw = this.composer_input.read(cx).text().to_string();
                let slash = matching_slash_commands(&raw);
                if !slash.is_empty() {
                    this.slash_idx = if this.slash_idx == 0 {
                        slash.len() - 1
                    } else {
                        this.slash_idx - 1
                    };
                    cx.notify();
                    return;
                }
                let mentions = this.active_file_mentions(&raw);
                if !mentions.is_empty() {
                    this.file_mention_idx = if this.file_mention_idx == 0 {
                        mentions.len() - 1
                    } else {
                        this.file_mention_idx - 1
                    };
                    cx.notify();
                    return;
                }
                if let Some(pid) = this.active_pane_id.clone()
                    && let Some(prev) = this.composer_mem.history_prev(&pid, &raw)
                {
                    this.composer_input.update(cx, |inp, cx| inp.set_text(prev, cx));
                }
            }
            InputEvent::HistoryNext => {
                let raw = this.composer_input.read(cx).text().to_string();
                let slash = matching_slash_commands(&raw);
                if !slash.is_empty() {
                    this.slash_idx = (this.slash_idx + 1) % slash.len();
                    cx.notify();
                    return;
                }
                let mentions = this.active_file_mentions(&raw);
                if !mentions.is_empty() {
                    this.file_mention_idx = (this.file_mention_idx + 1) % mentions.len();
                    cx.notify();
                    return;
                }
                if let Some(pid) = this.active_pane_id.clone()
                    && let Some(next) = this.composer_mem.history_next(&pid)
                {
                    this.composer_input.update(cx, |inp, cx| inp.set_text(next, cx));
                }
            }
            InputEvent::TabComplete => {
                let raw = this.composer_input.read(cx).text().to_string();
                let slash = matching_slash_commands(&raw);
                if !slash.is_empty() {
                    let idx = this.slash_idx.min(slash.len() - 1);
                    let cmd = slash[idx].cmd.to_string();
                    this.composer_input.update(cx, |inp, cx| inp.set_text(cmd, cx));
                    this.slash_idx = 0;
                    cx.notify();
                    return;
                }
                let mentions = this.active_file_mentions(&raw);
                if !mentions.is_empty() {
                    let idx = this.file_mention_idx.min(mentions.len() - 1);
                    let picked = mentions[idx].clone();
                    this.insert_file_mention(&picked, cx);
                }
            }
        });
        let sub_search = cx.subscribe(&search_input, |_, _, ev, cx| {
            if matches!(ev, InputEvent::Changed(_)) {
                cx.notify();
            }
        });
        let sub_find = cx.subscribe(&chat_find_input, |this, _, ev, cx| match ev {
            InputEvent::Changed(_) => {
                this.chat_find_idx = 0;
                this.scroll_to_active_chat_find_match(cx);
                cx.notify();
            }
            InputEvent::Submitted(_) => {
                this.chat_find_idx = this.chat_find_idx.saturating_add(1);
                this.scroll_to_active_chat_find_match(cx);
                cx.notify();
            }
            _ => {}
        });
        let sub_palette = cx.subscribe(&palette_input, |this, _, ev, cx| match ev {
            InputEvent::Changed(_) => {
                this.palette_idx = 0;
                cx.notify();
            }
            InputEvent::HistoryPrev => {
                let q = this.palette_input.read(cx).text().to_string();
                let all = this.build_palette_items();
                let count = filter_palette_items(&all, &q).len();
                if count > 0 {
                    this.palette_idx = (this.palette_idx + count - 1) % count;
                    cx.notify();
                }
            }
            InputEvent::HistoryNext => {
                let q = this.palette_input.read(cx).text().to_string();
                let all = this.build_palette_items();
                let count = filter_palette_items(&all, &q).len();
                if count > 0 {
                    this.palette_idx = (this.palette_idx + 1) % count;
                    cx.notify();
                }
            }
            InputEvent::Submitted(_) => {
                let q = this.palette_input.read(cx).text().to_string();
                let all = this.build_palette_items();
                let filtered = filter_palette_items(&all, &q);
                if let Some(item) = filtered.get(this.palette_idx % filtered.len().max(1)) {
                    let action = item.action.clone();
                    this.active_modal = ActiveModal::None;
                    this.execute_palette_action_no_win(action, cx);
                }
            }
            _ => {}
        });
        let sub_msearch = cx.subscribe(&model_search_input, |_, _, ev, cx| {
            if matches!(ev, InputEvent::Changed(_)) {
                cx.notify();
            }
        });
        sub_comp.detach();
        sub_search.detach();
        sub_find.detach();
        sub_palette.detach();
        sub_msearch.detach();
        let mut app = Self {
            focus_handle: cx.focus_handle(),
            lang,
            cfg,
            cfg_raw,
            last_valid_cfg_raw,
            cfg_mtime,
            external_cfg_error,
            theme,
            version_history,
            workspace,
            workspace_mtime,
            partition,
            herdr,
            snapshot,
            active_pane_id,
            active_bot_id: None,
            surface: ActiveSurface::Chat,
            transcript: TranscriptSnapshot::default(),
            transcript_key: (None, 0),
            chat_scroll_handle: gpui::ScrollHandle::new(),
            sidebar_scroll_handle: gpui::ScrollHandle::new(),
            chat_pinned_bottom: true,
            chat_visible_limit: 80,
            pending_prompt: None,
            model_cache: HashMap::new(),
            refreshed_agents: HashSet::new(),
            activity: ActivityTracker::load(),
            composer_mem: ComposerMemory::default(),
            sidebar_open: true,
            search_open: false,
            more_menu_open: false,
            sidebar_context_menu: None,
            cmd_held: false,
            unread_only: false,
            resizing_sidebar: false,
            resizing_split: false,
            resizing_inspector: false,
            split_ratio: 0.54,
            inspector_width: 320.0,
            working_since: HashMap::new(),
            selected_workspace: None,
            bots_collapsed: false,
            expanded_bots: HashSet::new(),
            expanded_groups: HashSet::new(),
            expanded_tools: HashSet::new(),
            nav_back: Vec::new(),
            nav_fwd: Vec::new(),
            slash_idx: 0,
            file_mention_idx: 0,
            chat_find_open: false,
            chat_find_idx: 0,
            palette_idx: 0,
            copied_msg_id: None,
            queued_prompts: HashMap::new(),
            inspector_open: false,
            inspector_tab: InspectorTab::Changes,
            inspector_expanded_dirs: HashSet::new(),
            inspector_snap: InspectorSnapshot::default(),
            openui_form_state: HashMap::new(),
            submitted_openui: HashSet::new(),
            model_menu_open: false,
            effort_menu_open: false,
            attachments: Vec::new(),
            status_banner: None,
            active_modal: ActiveModal::None,
            lightbox_item: None,
            lightbox_zoom: 1.0,
            settings_page: SettingsPage::Home,
            settings_page_seq: 0,
            settings_page_dir: 0.0,
            settings_versions_open: false,
            jsonc_error: None,
            jsonc_saved_flash: false,
            bot_draft: KarasBot::default(),
            bot_is_new: true,
            new_chat_agent: "omp".to_string(),
            terminal_view,
            composer_input,
            search_input,
            chat_find_input,
            palette_input,
            model_search_input,
            jsonc_input,
            bot_name_input,
            bot_prompt_input,
            new_chat_cwd_input,
            demo_rich: opts.demo_rich,
            _bg_tasks: Vec::new(),
        };

        if app.demo_rich {
            app.seed_rich_demo_state();
        } else {
            app.reload_active_transcript();
        }
        app.ensure_active_models_loaded(cx);
        app.refresh_inspector();

        // Background Task 1: Fast Settings & Workspace hot-reload watcher (120ms -> <200ms live apply).
        let watch_task = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let res = this.update_in(cx, |app, window, cx| {
                    app.check_hot_reload(window, cx);
                });
                if res.is_err() {
                    break;
                }
            }
        });
        app._bg_tasks.push(watch_task);

        // Background Task 2: Live herdr-core & transcript poller (900ms).
        if opts.screenshot_suite_dir.is_none()
            && opts.settings_audit_dir.is_none()
            && opts.prompt_suite_dir.is_none()
            && opts.sidebar_inbox_dir.is_none()
            && opts.flagship_suite_dir.is_none()
            && opts.wave2_suite_dir.is_none()
            && opts.quality_audit_dir.is_none()
        {
            let poll_task = cx.spawn(async move |this, cx| {
                loop {
                    let is_active_working = this
                        .read_with(cx, |app, _| {
                            app.active_pane()
                                .is_some_and(|p| p.status == "working" || p.status == "running")
                        })
                        .unwrap_or(false);
                    cx.background_executor()
                        .timer(Duration::from_millis(if is_active_working { 250 } else { 900 }))
                        .await;
                    let (client_opt, active_id) = this
                        .read_with(cx, |app, _| (app.herdr.clone(), app.active_pane_id.clone()))
                        .unwrap_or((None, None));
                    let fetched = cx
                        .background_executor()
                        .spawn(async move {
                            let client = client_opt.or_else(HerdrClient::connect_default);
                            let snap = client.as_ref().and_then(|c| c.fetch_snapshot().ok());
                            let prompt = if let (Some(c), Some(s), Some(aid)) =
                                (&client, &snap, &active_id)
                                && let Some(pane) = s.panes.iter().find(|p| &p.id == aid)
                                && (!pane.blocked_kind.is_empty()
                                    || pane.status == "blocked"
                                    || pane.status == "waiting")
                            {
                                c.read_screen(&pane.address, 0)
                                    .ok()
                                    .and_then(|txt| parse_screen_prompt(&txt, &pane.blocked_kind))
                            } else {
                                None
                            };
                            (client, snap, prompt)
                        })
                        .await;
                    let res = this.update(cx, |app, cx| {
                        let (client, snap, prompt) = fetched;
                        if app.herdr.is_none() && client.is_some() {
                            app.herdr = client.clone();
                            app.terminal_view.update(cx, |tv, _| tv.set_herdr(client));
                        }
                        if let Some(snap) = snap {
                            app.apply_herdr_snapshot(snap, cx);
                        } else if !app.demo_rich {
                            app.snapshot.online = false;
                        }
                        if !app.demo_rich {
                            app.pending_prompt = prompt;
                            app.reload_active_transcript();
                        }
                        cx.notify();
                    });
                    if res.is_err() {
                        break;
                    }
                }
            });
            app._bg_tasks.push(poll_task);
        }

        // Optional deterministic real-Metal screenshot capture suite for multi-model UI audit.
        if let Some(out_dir) = opts.screenshot_suite_dir {
            let suite_task = cx.spawn_in(window, async move |this, cx| {
                let _ = std::fs::create_dir_all(&out_dir);
                let bg_exec = cx.background_executor().clone();
                let wait_frame = |ms: u64| bg_exec.timer(Duration::from_millis(ms));
                let save_shot = |name: &'static str, cx: &mut gpui::AsyncWindowContext, dir: &PathBuf| {
                    #[cfg(feature = "screenshot-capture")]
                    {
                        let out_path = dir.join(name);
                        match cx.update(|window, cx| {
                            window.refresh();
                            let _ = window.draw(cx);
                            window.render_to_image()
                        }) {
                            Ok(Ok(rgba)) => {
                                if let Err(err) = rgba.save(&out_path) {
                                    eprintln!("[karas-suite] save failed {name}: {err}");
                                } else {
                                    eprintln!(
                                        "[karas-suite] captured {name} ({}x{} Metal GPU)",
                                        rgba.width(),
                                        rgba.height()
                                    );
                                }
                            }
                            Ok(Err(err)) => eprintln!("[karas-suite] render_to_image failed {name}: {err}"),
                            Err(err) => eprintln!("[karas-suite] window update failed {name}: {err}"),
                        }
                    }
                    #[cfg(not(feature = "screenshot-capture"))]
                    {
                        let _ = (cx, dir);
                        eprintln!("[karas-suite] skipped {name}: rebuild with --features screenshot-capture");
                    }
                };

                wait_frame(700).await;
                save_shot("01-chat-dark.png", cx, &out_dir);

                // 2. Right Git Changes Inspector + Model Picker Popover open.
                let _ = this.update_in(cx, |app, _, cx| {
                    app.inspector_open = true;
                    app.model_menu_open = true;
                    app.refresh_inspector();
                    cx.notify();
                });
                wait_frame(450).await;
                save_shot("02-chat-inspector-models.png", cx, &out_dir);

                // 3. True Ghostty (libghostty-vt 1.0.1) Metal Terminal + Kitty Graphics Protocol PNG inline!
                let _ = this.update_in(cx, |app, _, cx| {
                    app.model_menu_open = false;
                    app.inspector_open = false;
                    app.surface = ActiveSurface::Terminal;
                    let pane_addr = app.active_pane().map(|p| p.address.clone());
                    let demo_mode = app.demo_rich;
                    app.terminal_view.update(cx, |tv, cx| {
                        if let Some(addr) = pane_addr.as_deref()
                            && !demo_mode
                        {
                            tv.attach_pane(Some(addr), cx);
                        } else {
                            let sample = build_ghostty_kitty_demo_stream();
                            tv.feed_vt_bytes(&sample, cx);
                        }
                    });
                    cx.notify();
                });
                wait_frame(600).await;
                save_shot("03-terminal-ghostty-kitty.png", cx, &out_dir);

                // 4. Minimalist Settings Modal (Visual tab showing 7 themes + Liquid Glass).
                let _ = this.update_in(cx, |app, _, cx| {
                    app.surface = ActiveSurface::Chat;
                    app.active_modal = ActiveModal::Settings;
                    app.settings_page = SettingsPage::Home;
                    cx.notify();
                });
                wait_frame(400).await;
                save_shot("04-settings-visual.png", cx, &out_dir);

                // 5. Minimalist Settings Modal (JSONC editor tab + version history).
                let _ = this.update_in(cx, |app, _, cx| {
                    app.settings_page = SettingsPage::Config;
                    let raw = app.cfg_raw.clone();
                    app.jsonc_input.update(cx, |inp, cx| inp.set_text(raw, cx));
                    cx.notify();
                });
                save_shot("05-settings-jsonc.png", cx, &out_dir);

                // 6. Paper Light Theme full Chat check!
                let _ = this.update_in(cx, |app, window, cx| {
                    app.active_modal = ActiveModal::None;
                    app.cfg.appearance = "light".to_string();
                    app.cfg.theme = "paper".to_string();
                    app.recompute_theme(window, cx);
                    cx.notify();
                });
                wait_frame(450).await;
                save_shot("06-paper-light.png", cx, &out_dir);

                cx.update(|_, cx| cx.quit()).ok();
            });
            app._bg_tasks.push(suite_task);
        }

        if let Some(out_dir) = opts.terminal_stress_dir {
            let suite_task = cx.spawn_in(window, async move |this, cx| {
                let _ = std::fs::create_dir_all(&out_dir);
                let bg_exec = cx.background_executor().clone();
                let wait_frame = |ms: u64| bg_exec.timer(Duration::from_millis(ms));
                let save_shot = |name: &'static str, cx: &mut gpui::AsyncWindowContext, dir: &PathBuf| {
                    #[cfg(feature = "screenshot-capture")]
                    {
                        let out_path = dir.join(name);
                        if let Ok(Ok(rgba)) = cx.update(|window, cx| {
                            window.refresh();
                            let _ = window.draw(cx);
                            window.render_to_image()
                        }) {
                            let _ = rgba.save(&out_path);
                            eprintln!("[term-stress] captured {name} ({}x{})", rgba.width(), rgba.height());
                        }
                    }
                    #[cfg(not(feature = "screenshot-capture"))]
                    {
                        let _ = (name, cx, dir);
                    }
                };

                let _ = this.update_in(cx, |app, window, cx| {
                    app.surface = ActiveSurface::Terminal;
                    app.cfg.appearance = "dark".to_string();
                    app.cfg.theme = "herdr".to_string();
                    app.recompute_theme(window, cx);
                    let stream = build_terminal_fidelity_stress_stream();
                    app.terminal_view.update(cx, |tv, cx| tv.feed_vt_bytes(&stream, cx));
                    cx.notify();
                });
                wait_frame(600).await;
                save_shot("terminal-herdr-dark.png", cx, &out_dir);

                let _ = this.update_in(cx, |app, window, cx| {
                    app.cfg.appearance = "light".to_string();
                    app.cfg.theme = "paper".to_string();
                    app.recompute_theme(window, cx);
                    cx.notify();
                });
                wait_frame(600).await;
                save_shot("terminal-paper-light.png", cx, &out_dir);

                cx.update(|_, cx| cx.quit()).ok();
            });
            app._bg_tasks.push(suite_task);
        }

        if let Some(out_dir) = opts.settings_audit_dir {
            let suite_task = cx.spawn_in(window, async move |this, cx| {
                let _ = std::fs::create_dir_all(&out_dir);
                let bg_exec = cx.background_executor().clone();
                let wait_frame = |ms: u64| bg_exec.timer(Duration::from_millis(ms));

                let sp = settings_path();
                if let Some(parent) = sp.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }

                // Step 1: Write baseline Herdr dark config in ZH locale.
                let baseline_jsonc = r#"{
  // Karas baseline settings
  "appearance": "dark",
  "theme": "herdr",
  "window": { "material": "frosted", "opacity": 0.94 },
  "ui": { "fontSize": 14 },
  "sidebar": { "width": 248 },
  "terminal": { "fontSize": 13, "lineHeight": 1.4, "fontWeight": 400 },
  "paneGap": 0,
}"#;
                let _ = std::fs::write(&sp, baseline_jsonc);
                let _ = this.update_in(cx, |app, window, cx| {
                    app.lang = Lang::Zh;
                    app.cfg_mtime = None;
                    app.check_hot_reload(window, cx);
                });
                wait_frame(240).await;

                // Step 2: Simulate an AI agent externally modifying settings.jsonc -> Catppuccin Mocha + paneGap 8 + sidebar 276!
                let ai_edit_jsonc = r#"{
  // AI-edited hot-reload test
  "appearance": "dark",
  "theme": "catppuccin-mocha",
  "window": { "material": "frosted", "opacity": 0.96 },
  "ui": { "fontSize": 15 },
  "sidebar": { "width": 276 },
  "terminal": { "fontSize": 14, "lineHeight": 1.45, "fontWeight": 500 },
  "paneGap": 8,
}"#;
                wait_frame(50).await;
                let t_write = std::time::Instant::now();
                let _ = std::fs::write(&sp, ai_edit_jsonc);
                let mut hot_ms = 0.0f64;
                for _ in 0..25 {
                    wait_frame(30).await;
                    let matched = this
                        .read_with(cx, |app, _| {
                            app.cfg.theme == "catppuccin-mocha" && app.cfg.pane_gap == 8
                        })
                        .unwrap_or(false);
                    if matched {
                        hot_ms = t_write.elapsed().as_secs_f64() * 1000.0;
                        break;
                    }
                }
                eprintln!(
                    "[settings-audit] external hot-reload catppuccin-mocha + paneGap=8 applied in {hot_ms:.1}ms"
                );
                #[cfg(feature = "screenshot-capture")]
                if let Ok(Ok(img)) = cx.update(|window, cx| {
                    window.refresh();
                    let _ = window.draw(cx);
                    window.render_to_image()
                }) {
                    let _ = img.save(out_dir.join("01-hot-reload-catppuccin-zh.png"));
                }

                // Step 3: Write malformed JSONC externally -> MUST preserve Catppuccin Mocha + show Error & 1-Click Rollback banner!
                wait_frame(50).await;
                let broken_jsonc =
                    "{\n  \"theme\": \"not-a-real-theme\",\n  \"window\": { \"opacity\": 9.9 }\n}\n";
                let _ = std::fs::write(&sp, broken_jsonc);
                wait_frame(260).await;
                let (kept_theme, has_err) = this
                    .read_with(cx, |app, _| {
                        (app.cfg.theme.clone(), app.external_cfg_error.is_some())
                    })
                    .unwrap_or_default();
                eprintln!(
                    "[settings-audit] malformed external JSONC -> kept_theme={kept_theme} error_banner={has_err}"
                );
                #[cfg(feature = "screenshot-capture")]
                if let Ok(Ok(img)) = cx.update(|window, cx| {
                    window.refresh();
                    let _ = window.draw(cx);
                    window.render_to_image()
                }) {
                    let _ = img.save(out_dir.join("02-invalid-jsonc-rollback-banner.png"));
                }

                // Step 4: Trigger 1-click Rollback -> restores valid Catppuccin Mocha JSONC on disk & clears banner!
                let _ = this.update_in(cx, |app, window, cx| {
                    app.rollback_external_config_error(window, cx);
                });
                wait_frame(200).await;
                let recovered = this
                    .read_with(cx, |app, _| {
                        app.external_cfg_error.is_none() && app.cfg.theme == "catppuccin-mocha"
                    })
                    .unwrap_or(false);
                eprintln!("[settings-audit] 1-click rollback recovered={recovered}");

                // Step 5: Capture Moss Dark with Minimalist ZH Settings Modal open!
                let _ = this.update_in(cx, |app, window, cx| {
                    app.cfg.appearance = "dark".to_string();
                    app.cfg.theme = "moss".to_string();
                    app.cfg.pane_gap = 8;
                    app.active_modal = ActiveModal::Settings;
                    app.settings_page = SettingsPage::Home;
                    app.recompute_theme(window, cx);
                });
                wait_frame(300).await;
                #[cfg(feature = "screenshot-capture")]
                if let Ok(Ok(img)) = cx.update(|window, cx| {
                    window.refresh();
                    let _ = window.draw(cx);
                    window.render_to_image()
                }) {
                    let _ = img.save(out_dir.join("03-settings-minimal-moss-zh.png"));
                }

                cx.update(|_, cx| cx.quit()).ok();
            });
            app._bg_tasks.push(suite_task);
        }

        if let Some(out_dir) = opts.rich_media_suite_dir {
            let suite_task = cx.spawn_in(window, async move |this, cx| {
                let _ = std::fs::create_dir_all(&out_dir);
                let bg_exec = cx.background_executor().clone();
                let wait_frame = |ms: u64| bg_exec.timer(Duration::from_millis(ms));

                let _ = this.update_in(cx, |app, window, cx| {
                    app.cfg.appearance = "dark".to_string();
                    app.cfg.theme = "herdr".to_string();
                    app.recompute_theme(window, cx);
                    app.seed_rich_media_stress();
                    cx.notify();
                });
                wait_frame(450).await;
                #[cfg(feature = "screenshot-capture")]
                if let Ok(Ok(img)) = cx.update(|window, cx| {
                    window.refresh();
                    let _ = window.draw(cx);
                    window.render_to_image()
                }) {
                    let _ = img.save(out_dir.join("rich-media-dark.png"));
                }

                let _ = this.update_in(cx, |app, window, cx| {
                    app.cfg.appearance = "light".to_string();
                    app.cfg.theme = "paper".to_string();
                    app.recompute_theme(window, cx);
                    cx.notify();
                });
                wait_frame(450).await;
                #[cfg(feature = "screenshot-capture")]
                if let Ok(Ok(img)) = cx.update(|window, cx| {
                    window.refresh();
                    let _ = window.draw(cx);
                    window.render_to_image()
                }) {
                    let _ = img.save(out_dir.join("rich-media-paper-light.png"));
                }

                let _ = this.update_in(cx, |app, window, cx| {
                    app.cfg.appearance = "dark".to_string();
                    app.cfg.theme = "herdr".to_string();
                    app.recompute_theme(window, cx);
                    let flow = "flowchart LR\n    A[herdr-core Socket] -->|JSON-RPC + Frames| B(libghostty-vt 1.0.1)\n    B -->|RenderState| C{GPUI Metal 120fps}\n    C -->|Inline PNG| D[Kitty Graphics]\n    C -->|SVG/Mermaid| E[resvg Vector Atlas]";
                    if let Some(svg) = mermaid_to_svg(flow, app.theme)
                        && let Some(cached) = rasterize_svg_cached(&svg, app.theme, &cx.svg_renderer())
                    {
                        app.lightbox_item = Some(LightboxItem {
                            title: "mermaid diagram · Karas Pipeline".to_string(),
                            render: cached.render,
                            width: cached.width,
                            height: cached.height,
                            source_path: None,
                        });
                        app.lightbox_zoom = 1.25;
                    }
                    cx.notify();
                });
                wait_frame(400).await;
                #[cfg(feature = "screenshot-capture")]
                if let Ok(Ok(img)) = cx.update(|window, cx| {
                    window.refresh();
                    let _ = window.draw(cx);
                    window.render_to_image()
                }) {
                    let _ = img.save(out_dir.join("rich-media-lightbox.png"));
                }
                cx.update(|_, cx| cx.quit()).ok();
            });
            app._bg_tasks.push(suite_task);
        }

        if let Some(out_dir) = opts.flagship_suite_dir {
            let suite_task = cx.spawn_in(window, async move |this, cx| {
                let _ = std::fs::create_dir_all(&out_dir);
                let bg_exec = cx.background_executor().clone();
                let wait_frame = |ms: u64| bg_exec.timer(Duration::from_millis(ms));
                let snap_frame = |name: &'static str, cx: &mut gpui::AsyncWindowContext, dir: &PathBuf| {
                    #[cfg(feature = "screenshot-capture")]
                    if let Ok(Ok(img)) = cx.update(|window, cx| {
                        window.refresh();
                        let _ = window.draw(cx);
                        window.render_to_image()
                    }) {
                        let _ = img.save(dir.join(name));
                        eprintln!("[flagship-suite] captured {name} ({}x{})", img.width(), img.height());
                    }
                    #[cfg(not(feature = "screenshot-capture"))]
                    let _ = (name, cx, dir);
                };

                // 1. Dark Mode: Alma Bots+Chats sidebar + unified header + Rich Media (LaTeX + Mermaid + Diff)
                let _ = this.update_in(cx, |app, window, cx| {
                    app.cfg.appearance = "dark".to_string();
                    app.cfg.theme = "herdr".to_string();
                    app.cfg.pane_gap = 0;
                    app.recompute_theme(window, cx);
                    app.seed_rich_media_stress();
                    let now_ms = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as i64)
                        .unwrap_or(1766800500000);
                    let cwd = std::env::current_dir()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_else(|_| "/Users/rinai/project".to_string());
                    app.snapshot = HerdrSnapshot {
                        online: true,
                        host_name: "This computer".to_string(),
                        workspaces: vec![
                            karas_core::herdr::HerdrWorkspace {
                                id: "ws-karas".to_string(),
                                label: "karas".to_string(),
                                folder: format!("{cwd}/karas"),
                            },
                            karas_core::herdr::HerdrWorkspace {
                                id: "ws-herdr".to_string(),
                                label: "herdr".to_string(),
                                folder: format!("{cwd}/herdr"),
                            },
                            karas_core::herdr::HerdrWorkspace {
                                id: "ws-web".to_string(),
                                label: "website".to_string(),
                                folder: format!("{cwd}/website"),
                            },
                        ],
                        panes: vec![
                            HerdrPane {
                                id: "t9".to_string(),
                                address: "t9".to_string(),
                                workspace_id: "ws-karas".to_string(),
                                workspace_label: "karas".to_string(),
                                cwd: cwd.clone(),
                                agent: "claude".to_string(),
                                title: "Relay backoff".to_string(),
                                status: "blocked".to_string(),
                                blocked_kind: "approval".to_string(),
                                last_active_ms: now_ms - 30_000,
                                ..Default::default()
                            },
                            HerdrPane {
                                id: "t12".to_string(),
                                address: "t12".to_string(),
                                workspace_id: "ws-web".to_string(),
                                workspace_label: "website".to_string(),
                                cwd: cwd.clone(),
                                agent: "codex".to_string(),
                                title: "Hero images".to_string(),
                                status: "waiting".to_string(),
                                blocked_kind: "question".to_string(),
                                last_active_ms: now_ms - 90_000,
                                ..Default::default()
                            },
                            HerdrPane {
                                id: "t6".to_string(),
                                address: "t6".to_string(),
                                workspace_id: "ws-karas".to_string(),
                                workspace_label: "karas".to_string(),
                                cwd: cwd.clone(),
                                agent: "omp".to_string(),
                                title: "Refactor GPUI Metal Pipeline".to_string(),
                                status: "working".to_string(),
                                last_active_ms: now_ms - 120_000,
                                ..Default::default()
                            },
                            HerdrPane {
                                id: "t201".to_string(),
                                address: "t201".to_string(),
                                workspace_id: "ws-karas".to_string(),
                                workspace_label: "karas".to_string(),
                                cwd: cwd.clone(),
                                agent: "claude".to_string(),
                                title: "Hosts list refactor".to_string(),
                                status: "idle".to_string(),
                                last_active_ms: now_ms - 4_200_000,
                                ..Default::default()
                            },
                            HerdrPane {
                                id: "t202".to_string(),
                                address: "t202".to_string(),
                                workspace_id: "ws-herdr".to_string(),
                                workspace_label: "herdr".to_string(),
                                cwd: cwd.clone(),
                                agent: "omp".to_string(),
                                title: "0.6 release notes".to_string(),
                                status: "idle".to_string(),
                                last_active_ms: now_ms - 7_200_000,
                                ..Default::default()
                            },
                            HerdrPane {
                                id: "t203".to_string(),
                                address: "t203".to_string(),
                                workspace_id: "ws-web".to_string(),
                                workspace_label: "website".to_string(),
                                cwd,
                                agent: "codex".to_string(),
                                title: "Flaky deploy check".to_string(),
                                status: "idle".to_string(),
                                last_active_ms: now_ms - 100_000_000,
                                ..Default::default()
                            },
                        ],
                        installed_agents: vec!["omp".into(), "claude".into(), "codex".into()],
                    };
                    app.recompute_partition();
                    app.active_pane_id = Some("t9".to_string());
                    cx.notify();
                });
                wait_frame(450).await;
                snap_frame("01-chat-rich-dark.png", cx, &out_dir);

                // 2. Light mode unified view
                let _ = this.update_in(cx, |app, window, cx| {
                    app.cfg.appearance = "light".to_string();
                    app.cfg.theme = "herdr".to_string();
                    app.recompute_theme(window, cx);
                    cx.notify();
                });
                wait_frame(400).await;
                snap_frame("02-chat-rich-light.png", cx, &out_dir);

                // 3. Interactive OMP Approval Panel above Composer (Dark)
                let _ = this.update_in(cx, |app, window, cx| {
                    app.cfg.appearance = "dark".to_string();
                    app.cfg.theme = "herdr".to_string();
                    app.recompute_theme(window, cx);
                    let screen = "\
╭─ Allow tool: bash ─────────────────────────────────────────╮
│ Command: cargo test --workspace && git push origin         │
│ ❯ Approve                                                  │
│   Approve bash for this session                            │
│   Deny                                                     │
├────────────────────────────────────────────────────────────┤
│ ↑/↓ choose · ⏎ select · ⌃⏎/⌃Q approve · ⎋ deny · ⌃O details│
╰────────────────────────────────────────────────────────────╯";
                    app.pending_prompt = parse_screen_prompt(screen, "approval");
                    cx.notify();
                });
                wait_frame(350).await;
                snap_frame("03-approval-prompt-dark.png", cx, &out_dir);

                // 4. Ghostty-VT Terminal + ANSI-16 + SGR Underlines + Kitty Graphics PNG
                let _ = this.update_in(cx, |app, _, cx| {
                    app.pending_prompt = None;
                    app.surface = ActiveSurface::Terminal;
                    let stream = build_terminal_fidelity_stress_stream();
                    app.terminal_view.update(cx, |tv, cx| tv.feed_vt_bytes(&stream, cx));
                    cx.notify();
                });
                wait_frame(450).await;
                snap_frame("04-terminal-ghostty-dark.png", cx, &out_dir);

                // 5. Files & Git Changes Inspector open alongside Chat
                let _ = this.update_in(cx, |app, _, cx| {
                    app.surface = ActiveSurface::Chat;
                    app.inspector_open = true;
                    app.refresh_inspector();
                    cx.notify();
                });
                wait_frame(350).await;
                snap_frame("05-files-inspector-dark.png", cx, &out_dir);

                // 6. Settings Modal (unified Alma chrome)
                let _ = this.update_in(cx, |app, _, cx| {
                    app.inspector_open = false;
                    app.active_modal = ActiveModal::Settings;
                    app.settings_page = SettingsPage::Home;
                    cx.notify();
                });
                wait_frame(300).await;
                snap_frame("06-settings-modal-dark.png", cx, &out_dir);

                // 7. Fullscreen Image/Mermaid Lightbox Viewer
                let _ = this.update_in(cx, |app, _, cx| {
                    app.active_modal = ActiveModal::None;
                    let flow = "flowchart LR\n    A[herdr-core Socket] -->|JSON-RPC + Frames| B(libghostty-vt 1.0.1)\n    B -->|RenderState| C{GPUI Metal 120fps}\n    C -->|Inline PNG| D[Kitty Graphics]\n    C -->|SVG/Mermaid| E[resvg Vector Atlas]";
                    if let Some(svg) = mermaid_to_svg(flow, app.theme)
                        && let Some(cached) = rasterize_svg_cached(&svg, app.theme, &cx.svg_renderer())
                    {
                        app.lightbox_item = Some(LightboxItem {
                            title: "mermaid · Karas Native Metal Pipeline".to_string(),
                            render: cached.render,
                            width: cached.width,
                            height: cached.height,
                            source_path: None,
                        });
                        app.lightbox_zoom = 1.25;
                    }
                    cx.notify();
                });
                wait_frame(350).await;
                snap_frame("07-lightbox-mermaid-dark.png", cx, &out_dir);

                // 8. 1,201-message sticky-bottom long chat + collapsed sidebar (macOS traffic-light clearance)
                let _ = this.update_in(cx, |app, _, cx| {
                    app.lightbox_item = None;
                    app.sidebar_open = false;
                    app.seed_long_session_stress(1200);
                    cx.notify();
                });
                wait_frame(400).await;
                snap_frame("08-long-chat-collapsed.png", cx, &out_dir);

                cx.update(|_, cx| cx.quit()).ok();
            });
            app._bg_tasks.push(suite_task);
        }

        if let Some(out_dir) = opts.wave2_suite_dir {
            let suite_task = cx.spawn_in(window, async move |this, cx| {
                let _ = std::fs::create_dir_all(&out_dir);
                let bg_exec = cx.background_executor().clone();
                let wait_frame = |ms: u64| bg_exec.timer(Duration::from_millis(ms));
                let snap_frame = |name: &'static str, cx: &mut gpui::AsyncWindowContext, dir: &PathBuf| {
                    #[cfg(feature = "screenshot-capture")]
                    if let Ok(Ok(img)) = cx.update(|window, cx| {
                        window.refresh();
                        let _ = window.draw(cx);
                        window.render_to_image()
                    }) {
                        let _ = img.save(dir.join(name));
                        eprintln!("[wave2-suite] captured {name} ({}x{})", img.width(), img.height());
                    }
                    #[cfg(not(feature = "screenshot-capture"))]
                    let _ = (name, cx, dir);
                };

                // Prepare a temporary sample PNG for realistic pasted image thumbnail chip!
                let sample_png_path = std::env::temp_dir().join("karas-wave2-clip.png");
                {
                    let mut im = image::RgbaImage::new(64, 64);
                    for y in 0..64u32 {
                        for x in 0..64u32 {
                            let r = (70 + x * 2) as u8;
                            let g = (110 + y * 2) as u8;
                            let b = 235u8;
                            im.put_pixel(x, y, image::Rgba([r, g, b, 255]));
                        }
                    }
                    let _ = image::DynamicImage::ImageRgba8(im).save(&sample_png_path);
                }

                // 1. Split View (Chat + Ghostty Terminal side-by-side) + Pinned/Unread/Muted/Draft + HistoryNav
                let _ = this.update_in(cx, |app, window, cx| {
                    app.cfg.appearance = "dark".to_string();
                    app.cfg.theme = "herdr".to_string();
                    app.cfg.pane_gap = 0;
                    app.recompute_theme(window, cx);
                    app.seed_rich_media_stress();
                    let now_ms = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as i64)
                        .unwrap_or(1766800500000);
                    let cwd = std::env::current_dir()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_else(|_| "/Users/rinai/project".to_string());
                    app.snapshot = HerdrSnapshot {
                        online: true,
                        host_name: "This computer".to_string(),
                        workspaces: vec![
                            karas_core::herdr::HerdrWorkspace {
                                id: "ws-karas".to_string(),
                                label: "karas".to_string(),
                                folder: format!("{cwd}/karas"),
                            },
                            karas_core::herdr::HerdrWorkspace {
                                id: "ws-herdr".to_string(),
                                label: "herdr".to_string(),
                                folder: format!("{cwd}/herdr"),
                            },
                            karas_core::herdr::HerdrWorkspace {
                                id: "ws-web".to_string(),
                                label: "website".to_string(),
                                folder: format!("{cwd}/website"),
                            },
                        ],
                        panes: vec![
                            HerdrPane {
                                id: "t6".to_string(),
                                address: "t6".to_string(),
                                workspace_id: "ws-karas".to_string(),
                                workspace_label: "karas".to_string(),
                                cwd: cwd.clone(),
                                agent: "omp".to_string(),
                                title: "GPUI Metal Pipeline".to_string(),
                                status: "working".to_string(),
                                last_active_ms: now_ms - 60_000,
                                ..Default::default()
                            },
                            HerdrPane {
                                id: "t9".to_string(),
                                address: "t9".to_string(),
                                workspace_id: "ws-karas".to_string(),
                                workspace_label: "karas".to_string(),
                                cwd: cwd.clone(),
                                agent: "claude".to_string(),
                                title: "Relay backoff".to_string(),
                                status: "blocked".to_string(),
                                blocked_kind: "approval".to_string(),
                                last_active_ms: now_ms - 30_000,
                                ..Default::default()
                            },
                            HerdrPane {
                                id: "t201".to_string(),
                                address: "t201".to_string(),
                                workspace_id: "ws-karas".to_string(),
                                workspace_label: "karas".to_string(),
                                cwd: cwd.clone(),
                                agent: "claude".to_string(),
                                title: "Hosts list refactor".to_string(),
                                status: "idle".to_string(),
                                last_active_ms: now_ms - 1_800_000,
                                ..Default::default()
                            },
                            HerdrPane {
                                id: "t202".to_string(),
                                address: "t202".to_string(),
                                workspace_id: "ws-herdr".to_string(),
                                workspace_label: "herdr".to_string(),
                                cwd: cwd.clone(),
                                agent: "omp".to_string(),
                                title: "0.6 release notes".to_string(),
                                status: "idle".to_string(),
                                last_active_ms: now_ms - 4_200_000,
                                ..Default::default()
                            },
                            HerdrPane {
                                id: "t203".to_string(),
                                address: "t203".to_string(),
                                workspace_id: "ws-web".to_string(),
                                workspace_label: "website".to_string(),
                                cwd,
                                agent: "codex".to_string(),
                                title: "Flaky deploy check".to_string(),
                                status: "idle".to_string(),
                                last_active_ms: now_ms - 100_000_000,
                                ..Default::default()
                            },
                        ],
                        installed_agents: vec!["omp".into(), "claude".into(), "codex".into()],
                    };
                    app.recompute_partition();
                    let tmp_state = std::env::temp_dir().join("karas-wave2-ui-state.json");
                    let _ = std::fs::remove_file(&tmp_state);
                    app.activity = ActivityTracker::load_from(tmp_state);
                    app.activity.toggle_pin("t6");
                    app.activity.toggle_mute("t203");
                    app.activity.mark_unread("t201");
                    app.composer_mem
                        .save_draft("t202", "Draft: check changelog".to_string(), vec![]);
                    app.nav_back = vec!["t201".to_string()];
                    app.active_pane_id = Some("t6".to_string());
                    app.surface = ActiveSurface::Split;
                    let stream = build_terminal_fidelity_stress_stream();
                    app.terminal_view
                        .update(cx, |tv, cx| tv.feed_vt_bytes(&stream, cx));
                    cx.notify();
                });
                wait_frame(450).await;
                snap_frame("01-split-chat-terminal.png", cx, &out_dir);

                // 2. Slash Command Popover + Pasted Image Thumbnail Chip in Chat view
                let _ = this.update_in(cx, |app, _, cx| {
                    app.surface = ActiveSurface::Chat;
                    app.attachments = vec![PendingAttachment {
                        name: "screenshot-clip.png".to_string(),
                        path: sample_png_path.to_string_lossy().to_string(),
                    }];
                    app.composer_input
                        .update(cx, |inp, cx| inp.set_text("/".to_string(), cx));
                    app.slash_idx = 2;
                    cx.notify();
                });
                wait_frame(350).await;
                snap_frame("02-slash-popover-and-image-chip.png", cx, &out_dir);

                // 3. Sidebar More Popover open
                let _ = this.update_in(cx, |app, _, cx| {
                    app.composer_input.update(cx, |inp, cx| inp.clear(cx));
                    app.attachments.clear();
                    app.more_menu_open = true;
                    cx.notify();
                });
                wait_frame(300).await;
                snap_frame("03-sidebar-more-popover.png", cx, &out_dir);

                // 4. Split View in Light Mode
                let _ = this.update_in(cx, |app, window, cx| {
                    app.more_menu_open = false;
                    app.surface = ActiveSurface::Split;
                    app.cfg.appearance = "light".to_string();
                    app.cfg.theme = "herdr".to_string();
                    app.recompute_theme(window, cx);
                    cx.notify();
                });
                wait_frame(400).await;
                snap_frame("04-split-light-mode.png", cx, &out_dir);

                cx.update(|_, cx| cx.quit()).ok();
            });
            app._bg_tasks.push(suite_task);
        }

        if let Some(out_dir) = opts.quality_audit_dir {
            let suite_task = cx.spawn_in(window, async move |this, cx| {
                let _ = std::fs::create_dir_all(&out_dir);
                let bg_exec = cx.background_executor().clone();
                let wait_frame = |ms: u64| bg_exec.timer(Duration::from_millis(ms));
                let snap_frame = |name: &'static str, cx: &mut gpui::AsyncWindowContext, dir: &PathBuf| {
                    #[cfg(feature = "screenshot-capture")]
                    if let Ok(Ok(img)) = cx.update(|window, cx| {
                        window.refresh();
                        let _ = window.draw(cx);
                        window.render_to_image()
                    }) {
                        let _ = img.save(dir.join(name));
                        eprintln!("[quality-audit] captured {name} ({}x{})", img.width(), img.height());
                    }
                    #[cfg(not(feature = "screenshot-capture"))]
                    let _ = (name, cx, dir);
                };

                // 1. paneGap=8 + clean sidebar (no haluxchen-mc1) + real OMP blob:sha256 decoded images!
                let _ = this.update_in(cx, |app, window, cx| {
                    app.cfg.appearance = "dark".to_string();
                    app.cfg.theme = "herdr".to_string();
                    app.cfg.pane_gap = 8;
                    app.cfg.sidebar.width = 266;
                    app.recompute_theme(window, cx);
                    app.seed_rich_demo_state();
                    let now_ms = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as i64)
                        .unwrap_or(1766800500000);
                    let cwd = std::env::current_dir()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_else(|_| "/Users/rinai/project".to_string());
                    app.snapshot = HerdrSnapshot {
                        online: true,
                        host_name: "haluxchen-mc1".to_string(),
                        workspaces: vec![karas_core::herdr::HerdrWorkspace {
                            id: "ws-proj".to_string(),
                            label: "project".to_string(),
                            folder: cwd.clone(),
                        }],
                        panes: vec![
                            HerdrPane {
                                id: "t6".to_string(),
                                address: "t6".to_string(),
                                workspace_id: "ws-proj".to_string(),
                                workspace_label: "project".to_string(),
                                cwd: cwd.clone(),
                                agent: "omp".to_string(),
                                title: "π> 🐙 ALMA: 恢复 Alma 侧边栏与统一顶栏样式".to_string(),
                                status: "working".to_string(),
                                last_active_ms: now_ms - 15_000,
                                ..Default::default()
                            },
                            HerdrPane {
                                id: "t201".to_string(),
                                address: "t201".to_string(),
                                workspace_id: "ws-proj".to_string(),
                                workspace_label: "project".to_string(),
                                cwd: cwd.clone(),
                                agent: "omp".to_string(),
                                title: "π> 🔑 LARK: 还原腾讯 IEG 简历经历".to_string(),
                                status: "idle".to_string(),
                                last_active_ms: now_ms - 1800_000,
                                ..Default::default()
                            },
                            HerdrPane {
                                id: "t202".to_string(),
                                address: "t202".to_string(),
                                workspace_id: "ws-proj".to_string(),
                                workspace_label: "project".to_string(),
                                cwd,
                                agent: "omp".to_string(),
                                title: "π> 📱 OMP: 修复会话空白问题".to_string(),
                                status: "idle".to_string(),
                                last_active_ms: now_ms - 95_000_000,
                                ..Default::default()
                            },
                        ],
                        installed_agents: vec!["omp".into(), "claude".into(), "codex".into()],
                    };
                    app.recompute_partition();
                    app.active_pane_id = Some("t6".to_string());
                    app.transcript.items = vec![
                        ChatItem {
                            id: "qa-u1".to_string(),
                            time: "10:01".to_string(),
                            kind: ChatItemKind::User {
                                text: "[Image #1, 1568x1109]\n验证真实 OMP blob:sha256 图片渲染与红绿灯 0px 像素对齐。".to_string(),
                                images: vec![
                                    "blob:sha256:96e8fd6684d7e794a8be833b3939d9c534d8938e055e88badae10348f7eeb7cd".to_string(),
                                    "blob:sha256:8e1c44901829040096a22c2905a8d0e18ba2c9a6e08b850b25b6b62aaeebb713".to_string(),
                                ],
                            },
                        },
                        ChatItem {
                            id: "qa-a1".to_string(),
                            time: "10:02".to_string(),
                            kind: ChatItemKind::Assistant {
                                text: "已修复以下全部问题：\n\n1. **红绿灯 0.0px 垂直对齐**：按 `paneGap` 实时同步 `window.set_traffic_light_position`。\n2. **真实 `blob:sha256` 图片缩略图**：直接解码 `~/.omp/agent/blobs/<hash>` 并支持点击进入全屏 Lightbox。\n3. **移除冗余 `haluxchen-mc1` 行**：侧栏顶栏直连 `Bots` 与 `Chats`，`More` 菜单收纳至底部。".to_string(),
                            },
                        },
                    ];
                    app.transcript.total_items = 2;
                    app.scroll_chat_to_bottom();
                    cx.notify();
                });
                wait_frame(450).await;
                snap_frame("01-align-panegap-8-real-blobs.png", cx, &out_dir);

                // 2. paneGap=0 flush alignment verification
                let _ = this.update_in(cx, |app, window, cx| {
                    app.cfg.pane_gap = 0;
                    app.recompute_theme(window, cx);
                    cx.notify();
                });
                wait_frame(350).await;
                snap_frame("02-align-panegap-0.png", cx, &out_dir);

                // 3. New 1:1 karas_settings.go 494px Settings Home
                let _ = this.update_in(cx, |app, window, cx| {
                    app.cfg.pane_gap = 8;
                    app.recompute_theme(window, cx);
                    app.open_settings(SettingsPage::Home, cx);
                });
                wait_frame(450).await;
                snap_frame("03-settings-home.png", cx, &out_dir);

                // 4. Settings Theme drill-in sub-page
                let _ = this.update_in(cx, |app, _, cx| {
                    app.navigate_settings(SettingsPage::Theme, 1.0, cx);
                });
                wait_frame(450).await;
                snap_frame("04-settings-theme.png", cx, &out_dir);

                // 5. Settings 660px settings.jsonc sub-page (spring width expansion!)
                let _ = this.update_in(cx, |app, _, cx| {
                    app.navigate_settings(SettingsPage::Config, 1.0, cx);
                });
                wait_frame(500).await;
                snap_frame("05-settings-config.png", cx, &out_dir);

                cx.update(|_, cx| cx.quit()).ok();
            });
            app._bg_tasks.push(suite_task);
        }

        app.sync_traffic_lights(window);
        app
    }

    fn seed_rich_media_stress(&mut self) {
        self.seed_rich_demo_state();
        let md = r#"### 富媒体排版验收：LaTeX 公式、Mermaid 流程图、内联 SVG 与彩色 Diff

行内公式验证：欧拉恒等式 $e^{i\pi} + 1 = 0$，注意力缩放因子 $\frac{1}{\sqrt{d_k}}$，价格 $99 与 $199 不应误判为公式。

$$\text{Attention}(Q, K, V) = \text{softmax}\left(\frac{QK^T}{\sqrt{d_k}}\right)V$$

```mermaid
flowchart LR
    A[herdr-core Socket] -->|JSON-RPC + Frames| B(libghostty-vt 1.0.1)
    B -->|RenderState| C{GPUI Metal 120fps}
    C -->|Inline PNG| D[Kitty Graphics]
    C -->|SVG/Mermaid| E[resvg Vector Atlas]
```

```diff
@@ -112,4 +112,6 @@ fn render_block(block: &Block) {
-    render_plain_code(lang, code)
+    match lang {
+        "mermaid" | "svg" => render_vector_diagram(lang, code),
+        "diff" => render_colored_diff(code),
+        _ => render_syntect_code(lang, code),
+    }
```"#;
        self.transcript.items = vec![ChatItem {
            id: "rich-media-1".to_string(),
            time: "15:10".to_string(),
            kind: ChatItemKind::Assistant {
                text: md.to_string(),
            },
        }];
        self.transcript.total_items = 1;
    }

    fn seed_long_session_stress(&mut self, total_items: usize) {
        self.seed_rich_demo_state();
        let mut items = Vec::with_capacity(total_items + 1);
        for i in 1..=total_items {
            if i % 4 == 1 {
                items.push(ChatItem {
                    id: format!("stress-{i}"),
                    time: "14:00".to_string(),
                    kind: ChatItemKind::User {
                        text: format!("[Turn #{i}] Audit rendering performance and viewport stability on long multi-agent transcripts."),
                        images: vec![],
                    },
                });
            } else if i % 4 == 2 {
                items.push(ChatItem {
                    id: format!("stress-{i}"),
                    time: "14:00".to_string(),
                    kind: ChatItemKind::Tool(ToolCall {
                        id: format!("tc-{i}"),
                        name: "Edit".to_string(),
                        summary: format!("crates/karas-gpui/src/chat_view.rs (step {i})"),
                        input: serde_json::json!({}),
                        result: Some(format!("Applied hunk #{i} cleanly.")),
                        is_error: false,
                        done: true,
                        diff_added: 12,
                        diff_removed: 3,
                    }),
                });
            } else if i % 4 == 3 {
                items.push(ChatItem {
                    id: format!("stress-{i}"),
                    time: "14:00".to_string(),
                    kind: ChatItemKind::Assistant {
                        text: format!(
                            "### Checkpoint #{i}\n\nVerified **GPUI Metal** layout pass for batch `{i}`:\n\n```rust\npub fn frame_step_{i}(scroll_y: f32, max_y: f32) -> bool {{\n    let pinned = scroll_y <= -max_y + 24.0;\n    pinned && {i} > 0\n}}\n```\n"
                        ),
                    },
                });
            } else {
                items.push(ChatItem {
                    id: format!("stress-{i}"),
                    time: "14:00".to_string(),
                    kind: ChatItemKind::Notice {
                        text: format!("Checkpoint #{i} persisted"),
                    },
                });
            }
        }
        items.push(ChatItem {
            id: "stress-latest-tail".to_string(),
            time: "14:59".to_string(),
            kind: ChatItemKind::Assistant {
                text: "## ✅ LATEST MESSAGE (#1201) — Bottom-Anchored Tail\n\nIf the chat viewport is properly bottom-anchored, **you are reading message #1201 immediately on open** — never stranded back at Turn #1!\n\n```rust\nassert!(viewport.is_pinned_to_bottom());\n```".to_string(),
            },
        });
        let total = items.len();
        self.transcript.items = items;
        self.transcript.total_items = total;
        self.chat_visible_limit = 80;
        self.scroll_chat_to_bottom();
    }

    fn dispatch_prompt_keys(&mut self, batches: Vec<Vec<String>>, clear_after: bool, cx: &mut Context<Self>) {
        let Some(pane) = self.active_pane().cloned() else {
            return;
        };
        if clear_after {
            self.pending_prompt = None;
        }
        if let Some(client) = self.herdr.clone() {
            let addr = pane.address.clone();
            cx.background_executor()
                .spawn(async move {
                    for (idx, batch) in batches.iter().enumerate() {
                        let refs: Vec<&str> = batch.iter().map(String::as_str).collect();
                        let _ = client.send_keys(&addr, &refs);
                        if idx + 1 < batches.len() {
                            std::thread::sleep(Duration::from_millis(45));
                        }
                    }
                })
                .detach();
        }
        cx.notify();
    }

    fn seed_rich_demo_state(&mut self) {
        let cwd = std::env::current_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| "/Users/rinai/project".to_string());
        if self.snapshot.panes.is_empty() {
            self.snapshot = HerdrSnapshot {
                online: true,
                host_name: "mac-studio-m5".to_string(),
                workspaces: vec![karas_core::herdr::HerdrWorkspace {
                    id: "ws-karas".to_string(),
                    label: "karas".to_string(),
                    folder: cwd.clone(),
                }],
                panes: vec![
                    HerdrPane {
                        id: "t1".to_string(),
                        address: "t1".to_string(),
                        workspace_id: "ws-karas".to_string(),
                        workspace_label: "karas".to_string(),
                        tab_id: "tab1".to_string(),
                        cwd: cwd.clone(),
                        agent: "omp".to_string(),
                        session_agent: "pi".to_string(),
                        session_id: "demo-omp-1".to_string(),
                        title: "GPUI + Ghostty-VT Architecture".to_string(),
                        turn_title: "GPUI + Ghostty-VT Architecture".to_string(),
                        label: "karas-gpui".to_string(),
                        status: "idle".to_string(),
                        blocked_kind: String::new(),
                        permission_mode: "default".to_string(),
                        sleeping: false,
                        last_active_ms: 1766800000000,
                        cols: 120,
                        rows: 36,
                    },
                    HerdrPane {
                        id: "t2".to_string(),
                        address: "t2".to_string(),
                        workspace_id: "ws-karas".to_string(),
                        workspace_label: "karas".to_string(),
                        tab_id: "tab2".to_string(),
                        cwd: cwd.clone(),
                        agent: "claude".to_string(),
                        session_agent: "claude".to_string(),
                        session_id: "demo-claude-1".to_string(),
                        title: "Verify Kitty Graphics Z-Layers".to_string(),
                        turn_title: "Verify Kitty Graphics Z-Layers".to_string(),
                        label: String::new(),
                        status: "working".to_string(),
                        blocked_kind: String::new(),
                        permission_mode: "acceptEdits".to_string(),
                        sleeping: false,
                        last_active_ms: 1766799000000,
                        cols: 120,
                        rows: 36,
                    },
                    HerdrPane {
                        id: "t3".to_string(),
                        address: "t3".to_string(),
                        workspace_id: "ws-karas".to_string(),
                        workspace_label: "karas".to_string(),
                        tab_id: "tab3".to_string(),
                        cwd: cwd.clone(),
                        agent: "codex".to_string(),
                        session_agent: "codex".to_string(),
                        session_id: "demo-codex-1".to_string(),
                        title: "Benchmark Metal Frame Latency".to_string(),
                        turn_title: "Benchmark Metal Frame Latency".to_string(),
                        label: String::new(),
                        status: "blocked".to_string(),
                        blocked_kind: "approval".to_string(),
                        permission_mode: "default".to_string(),
                        sleeping: false,
                        last_active_ms: 1766798000000,
                        cols: 120,
                        rows: 36,
                    },
                ],
                installed_agents: vec![
                    "omp".to_string(),
                    "claude".to_string(),
                    "codex".to_string(),
                    "pi".to_string(),
                ],
            };
            self.active_pane_id = Some("t1".to_string());
        }
        if self.workspace.bots.is_empty() {
            self.workspace.bots.push(KarasBot {
                id: "bot-demo-1".to_string(),
                name: "Karas Architect".to_string(),
                base_prompt: "Native Rust GPUI + libghostty-vt systems architect.".to_string(),
                mascot: "🪶".to_string(),
                avatar: String::new(),
                color: "#7aa2f7".to_string(),
                image: "🪶".to_string(),
            });
            self.workspace.bots.push(KarasBot {
                id: "bot-demo-2".to_string(),
                name: "QA Reviewer".to_string(),
                base_prompt: "Multi-model visual & latency QA verifier.".to_string(),
                mascot: "🦊".to_string(),
                avatar: String::new(),
                color: "#22c55e".to_string(),
                image: "🦊".to_string(),
            });
        }
        self.transcript = TranscriptSnapshot {
            session_id: "demo-omp-1".to_string(),
            file_path: None,
            items: vec![
                ChatItem {
                    id: "m1".to_string(),
                    time: "14:02".to_string(),
                    kind: ChatItemKind::User {
                        text: "把 Karas 桌面端重构为纯 Rust + GPUI + libghostty-vt，直连本机 herdr-core 并验证 Kitty Graphics 内联图片。".to_string(),
                        images: vec![],
                    },
                },
                ChatItem {
                    id: "m2".to_string(),
                    time: "14:02".to_string(),
                    kind: ChatItemKind::Thinking {
                        text: "Mapping gpui 0.3.0 runtime_shaders + ghostty-vt 0.9.0 Kitty Graphics pipeline directly onto Metal...".to_string(),
                    },
                },
                ChatItem {
                    id: "m3".to_string(),
                    time: "14:02".to_string(),
                    kind: ChatItemKind::Tool(ToolCall {
                        id: "tc1".to_string(),
                        name: "Edit".to_string(),
                        summary: "crates/karas-gpui/src/terminal_view.rs".to_string(),
                        input: serde_json::json!({}),
                        result: Some("Updated GhosttyTerminalView with RustPngDecoder + ImageIterator BGRA cache.".to_string()),
                        is_error: false,
                        done: true,
                        diff_added: 184,
                        diff_removed: 12,
                    }),
                },
                ChatItem {
                    id: "m4".to_string(),
                    time: "14:03".to_string(),
                    kind: ChatItemKind::Tool(ToolCall {
                        id: "tc2".to_string(),
                        name: "Bash".to_string(),
                        summary: "cargo test -p karas-core".to_string(),
                        input: serde_json::json!({}),
                        result: Some("test result: ok. 36 passed; 0 failed; finished in 0.05s".to_string()),
                        is_error: false,
                        done: true,
                        diff_added: 0,
                        diff_removed: 0,
                    }),
                },
                ChatItem {
                    id: "m5".to_string(),
                    time: "14:03".to_string(),
                    kind: ChatItemKind::Assistant {
                        text: "## 纯 Rust GPUI + Ghostty-VT 原生架构已就绪\n\n已移除全部 Electron/WebView 与历史 Go 冗余依赖，直接基于 **GPUI 0.3.0 Metal** 与 **`libghostty-vt 1.0.1`** 实现：\n\n| 指标 | MyGo/WebView | Rust GPUI + Ghostty-VT |\n| --- | --- | --- |\n| 终端引擎 | 静态快照 | 真 `libghostty-vt` + Kitty Graphics |\n| 代码体量 | 144 万行 | 纯净 Rust 双 Crate |\n| 渲染后端 | WKWebView | 原生 Apple Metal 120fps |\n\n```rust\nlet mut terminal = Terminal::new(TerminalOptions { cols: 120, rows: 36, ..Default::default() })?;\nterminal.set_kitty_image_storage_limit(64 * 1024 * 1024)?;\n```\n\n```openui\nroot = Card([hdr, stats, form])\nhdr = Header(\"发布前验收确认\", \"请选择本轮验证的目标材质与主题预设\")\nstats = Row([m1, m2])\nm1 = Metric(\"核心单测\", \"36 / 36\", \"0.05s\")\nm2 = Metric(\"渲染后端\", \"Metal GPU\", \"120fps\")\nform = Form(\"release_check\", [mat, btn])\nmat = Radio(\"material\", \"窗口材质\", [\"frosted\", \"glass\", \"none\"])\nbtn = Button(\"确认并保存设置\", \"primary\")\n```".to_string(),
                    },
                },
            ],
            todos: vec![
                TodoItem {
                    content: "Build karas-core (36 unit tests)".to_string(),
                    status: "completed".to_string(),
                    active_form: String::new(),
                },
                TodoItem {
                    content: "Wire GPUI Metal UI + Ghostty Kitty Graphics".to_string(),
                    status: "in_progress".to_string(),
                    active_form: "Verifying real Metal screenshots across 6 views".to_string(),
                },
            ],
            settings: AgentSettings {
                model: "claude-opus-4-6[1m]".to_string(),
                effort: "high".to_string(),
                cwd,
                git_branch: "agent/gpui-desktop".to_string(),
                permission_mode: "default".to_string(),
                context_tokens: 142_800,
                context_window: 1_000_000,
            },
            total_items: 5,
            file_len: 4096,
        };
    }

    fn active_pane(&self) -> Option<&HerdrPane> {
        let id = self.active_pane_id.as_deref()?;
        self.snapshot.panes.iter().find(|p| p.id == id)
    }

    fn active_bot(&self) -> Option<&KarasBot> {
        if let Some(bid) = self.active_bot_id.as_deref() {
            return self.workspace.bots.iter().find(|b| b.id == bid);
        }
        if let Some(pid) = self.active_pane_id.as_deref() {
            for (bid, home_pid) in &self.partition.home_pane_by_bot {
                if home_pid == pid {
                    return self.workspace.bots.iter().find(|b| b.id == *bid);
                }
            }
        }
        None
    }

    fn active_launch(&self) -> AgentLaunch {
        let agent = self
            .active_pane()
            .map(|p| p.display_agent())
            .unwrap_or("omp");
        self.model_cache
            .get(agent)
            .cloned()
            .unwrap_or_else(|| load_agent_models_cached(agent, ""))
    }

    fn sync_traffic_lights(&self, window: &mut Window) {
        let pane_gap = (self.cfg.pane_gap as f32).min(16.0);
        let border = if pane_gap > 0.0 { 1.0 } else { 0.0 };
        let tl_x = pane_gap + border + 14.0;
        let tl_y = pane_gap + border + 14.5;
        window.set_traffic_light_position(gpui::point(gpui::px(tl_x), gpui::px(tl_y)));
    }

    fn open_settings(&mut self, page: SettingsPage, cx: &mut Context<Self>) {
        self.active_modal = ActiveModal::Settings;
        self.settings_page = page;
        self.settings_page_seq = self.settings_page_seq.wrapping_add(1);
        self.settings_page_dir = 0.0;
        self.settings_versions_open = false;
        self.more_menu_open = false;
        self.jsonc_error = None;
        self.jsonc_saved_flash = false;
        let raw = self.cfg_raw.clone();
        self.jsonc_input.update(cx, |i, cx| i.set_text(raw, cx));
        cx.notify();
    }

    fn navigate_settings(&mut self, page: SettingsPage, dir: f32, cx: &mut Context<Self>) {
        self.settings_page = page;
        self.settings_page_seq = self.settings_page_seq.wrapping_add(1);
        self.settings_page_dir = dir;
        self.settings_versions_open = false;
        self.jsonc_error = None;
        self.jsonc_saved_flash = false;
        if page == SettingsPage::Config {
            let raw = self.cfg_raw.clone();
            self.jsonc_input.update(cx, |i, cx| i.set_text(raw, cx));
        }
        cx.notify();
    }

    fn recompute_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.theme = KarasTheme::resolve(&self.cfg, window.appearance());
        window.set_background_appearance(KarasTheme::window_background_appearance(&self.cfg));
        self.sync_traffic_lights(window);
        let th = self.theme;
        let ui_f = th.ui_font(self.cfg.ui.font_size);
        let cfg_clone = self.cfg.clone();
        self.terminal_view
            .update(cx, |tv, cx| tv.apply_config(&cfg_clone, th, cx));
        self.composer_input.update(cx, |i, _| {
            i.font_size = ui_f;
            i.apply_theme(&th);
        });
        self.search_input.update(cx, |i, _| i.apply_theme(&th));
        self.chat_find_input.update(cx, |i, _| i.apply_theme(&th));
        self.palette_input.update(cx, |i, _| i.apply_theme(&th));
        self.model_search_input.update(cx, |i, _| i.apply_theme(&th));
        self.jsonc_input.update(cx, |i, _| i.apply_theme(&th));
        self.bot_name_input.update(cx, |i, _| i.apply_theme(&th));
        self.bot_prompt_input.update(cx, |i, _| i.apply_theme(&th));
        self.new_chat_cwd_input.update(cx, |i, _| i.apply_theme(&th));
    }

    fn check_hot_reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sp = settings_path();
        if let Ok(meta) = std::fs::metadata(&sp)
            && let Ok(mt) = meta.modified()
            && self.cfg_mtime != Some(mt)
        {
            let (res, raw, new_mt) = load_config_checked(self.lang);
            self.cfg_mtime = new_mt;
            match res {
                Ok(cfg) => {
                    if !self.last_valid_cfg_raw.is_empty() && self.last_valid_cfg_raw != raw {
                        record_version(&self.last_valid_cfg_raw);
                    }
                    self.cfg = cfg;
                    self.cfg_raw = raw.clone();
                    self.last_valid_cfg_raw = raw.clone();
                    self.external_cfg_error = None;
                    self.jsonc_error = None;
                    self.version_history = load_version_history();
                    self.recompute_theme(window, cx);
                    if self.active_modal == ActiveModal::Settings
                        && self.settings_page == SettingsPage::Config
                    {
                        self.jsonc_input.update(cx, |inp, cx| inp.set_text(raw, cx));
                    }
                }
                Err(err) => {
                    // Keep last known good `self.cfg` intact so UI never flashes or resets!
                    if !self.last_valid_cfg_raw.is_empty() {
                        record_version(&self.last_valid_cfg_raw);
                        self.version_history = load_version_history();
                    }
                    self.cfg_raw = raw.clone();
                    self.external_cfg_error = Some(err.clone());
                    self.jsonc_error = Some(err);
                    if self.active_modal == ActiveModal::Settings
                        && self.settings_page == SettingsPage::Config
                    {
                        self.jsonc_input.update(cx, |inp, cx| inp.set_text(raw, cx));
                    }
                }
            }
            cx.notify();
        }

        let wp = workspace_path();
        if let Ok(meta) = std::fs::metadata(&wp)
            && let Ok(mt) = meta.modified()
            && self.workspace_mtime != Some(mt)
        {
            let (wf, new_mt) = load_workspace();
            self.workspace = wf;
            self.workspace_mtime = new_mt;
            self.recompute_partition();
            cx.notify();
        }
    }

    fn rollback_external_config_error(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let candidate = if !self.last_valid_cfg_raw.is_empty() {
            Some(self.last_valid_cfg_raw.clone())
        } else {
            self.version_history.first().map(|r| r.text.clone())
        };
        let Some(good_text) = candidate else {
            return;
        };
        if let Ok(parsed) = inspect_config(&good_text, self.lang)
            && let Ok(mt) = save_config_text(&good_text, None)
        {
            self.cfg = parsed;
            self.cfg_raw = good_text.clone();
            self.last_valid_cfg_raw = good_text.clone();
            self.cfg_mtime = mt;
            self.external_cfg_error = None;
            self.jsonc_error = None;
            self.version_history = load_version_history();
            self.jsonc_input
                .update(cx, |inp, cx| inp.set_text(good_text, cx));
            self.recompute_theme(window, cx);
            cx.notify();
        }
    }

    fn recompute_partition(&mut self) {
        let live_pairs: Vec<(String, String)> = self
            .snapshot
            .panes
            .iter()
            .map(|p| (p.id.clone(), p.address.clone()))
            .collect();
        self.partition = partition_bot_panes(&self.workspace, &live_pairs);
    }

    fn apply_herdr_snapshot(&mut self, snap: HerdrSnapshot, cx: &mut Context<Self>) {
        let events = self
            .activity
            .ingest_snapshot(&snap, self.active_pane_id.as_deref());
        let needs_count = snap.panes.iter().filter(|p| pane_needs_attention(p)).count();
        set_dock_badge(needs_count);
        for ev in events {
            match ev {
                NotificationEvent::NeedsAttention { title, kind, .. } => {
                    let sub = if kind.eq_ignore_ascii_case("approval") {
                        tr(self.lang, "Approval needed", "等待审批")
                    } else {
                        tr(self.lang, "Needs your input", "等待你的回复")
                    };
                    post_desktop_notification("Karas", sub, &title);
                }
                NotificationEvent::Finished { title, .. } => {
                    post_desktop_notification(
                        "Karas",
                        tr(self.lang, "Agent finished", "任务已完成"),
                        &title,
                    );
                }
            }
        }

        let now_inst = Instant::now();
        let live_working_ids: HashSet<String> = snap
            .panes
            .iter()
            .filter(|p| p.status == "working")
            .map(|p| p.id.clone())
            .collect();
        self.working_since
            .retain(|id, _| live_working_ids.contains(id));
        for id in live_working_ids {
            self.working_since.entry(id).or_insert(now_inst);
        }
        self.snapshot = snap;
        self.recompute_partition();
        if let Some(cur) = &self.active_pane_id
            && !self.snapshot.panes.iter().any(|p| &p.id == cur)
        {
            self.active_pane_id = self.snapshot.panes.first().map(|p| p.id.clone());
            self.transcript_key = (None, 0);
            if matches!(self.surface, ActiveSurface::Terminal | ActiveSurface::Split) {
                let addr = self.active_pane().map(|p| p.address.clone());
                self.terminal_view
                    .update(cx, |tv, cx| tv.attach_pane(addr.as_deref(), cx));
            }
        } else if self.active_pane_id.is_none() && self.active_bot_id.is_none() {
            self.active_pane_id = self.snapshot.panes.first().map(|p| p.id.clone());
        }
        // Auto-flush next queued prompt for any pane that just became idle!
        let ready_panes: Vec<(String, String)> = self
            .snapshot
            .panes
            .iter()
            .filter(|p| {
                p.status != "working"
                    && p.status != "running"
                    && !pane_needs_attention(p)
                    && self
                        .queued_prompts
                        .get(&p.id)
                        .map(|q| !q.is_empty())
                        .unwrap_or(false)
            })
            .map(|p| (p.id.clone(), p.address.clone()))
            .collect();
        for (pid, addr) in ready_panes {
            if let Some(q) = self.queued_prompts.get_mut(&pid)
                && !q.is_empty()
            {
                let next = q.remove(0);
                self.dispatch_payload(&addr, next.text, next.attachments, cx);
            }
        }
    }

    fn is_scroll_near_bottom(&self) -> bool {
        let max_y = f32::from(self.chat_scroll_handle.max_offset().y);
        if max_y <= 1.0 {
            return true;
        }
        let cur_y = f32::from(self.chat_scroll_handle.offset().y);
        cur_y <= -max_y + 48.0
    }

    fn sync_chat_pin_from_scroll(&mut self) {
        self.chat_pinned_bottom = self.is_scroll_near_bottom();
    }

    fn scroll_chat_to_bottom(&mut self) {
        self.chat_pinned_bottom = true;
        self.chat_scroll_handle.scroll_to_bottom();
    }

    fn reload_active_transcript(&mut self) {
        let Some(pane) = self.active_pane().cloned() else {
            self.transcript = TranscriptSnapshot::default();
            self.transcript_key = (None, 0);
            return;
        };
        let path = find_transcript_for_pane(
            &pane.agent,
            &pane.session_agent,
            &pane.session_id,
            &pane.cwd,
            &pane.conversation_title(),
        );
        let Some(path) = path else {
            if self.transcript_key.0.is_some() {
                self.transcript = TranscriptSnapshot::default();
                self.transcript_key = (None, 0);
            }
            return;
        };
        let len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if self.transcript_key == (Some(path.clone()), len) {
            return;
        }
        let prev_count = self.transcript.total_items;
        let limit = self.chat_visible_limit.max(400);
        if let Ok(snap) = parse_transcript_file(&path, &pane.cwd, limit) {
            let grew = snap.total_items > prev_count || self.transcript_key.0.as_ref() != Some(&path);
            self.transcript = snap;
            self.transcript_key = (Some(path), len);
            if grew && self.chat_pinned_bottom {
                self.chat_scroll_handle.scroll_to_bottom();
            }
        }
    }

    fn ensure_active_models_loaded(&mut self, cx: &mut Context<Self>) {
        let agent = self
            .active_pane()
            .map(|p| p.display_agent().to_string())
            .unwrap_or_else(|| "omp".to_string());
        let cwd = self
            .active_pane()
            .map(|p| p.cwd.clone())
            .unwrap_or_default();
        if !self.model_cache.contains_key(&agent) {
            let cached = load_agent_models_cached(&agent, &cwd);
            self.model_cache.insert(agent.clone(), cached);
        }
        if self.refreshed_agents.insert(agent.clone()) {
            let ag = agent.clone();
            let c = cwd.clone();
            cx.spawn(async move |this, cx| {
                let fresh = cx
                    .background_executor()
                    .spawn(async move { refresh_agent_models(&ag, &c) })
                    .await;
                let _ = this.update(cx, |app, cx| {
                    app.model_cache.insert(agent, fresh);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn refresh_inspector(&mut self) {
        let cwd = self
            .active_pane()
            .map(|p| p.cwd.clone())
            .or_else(|| self.snapshot.workspaces.first().map(|w| w.folder.clone()))
            .unwrap_or_default();
        let sel = self.inspector_snap.selected_path.clone();
        self.inspector_snap = load_inspector_snapshot(
            &cwd,
            sel.as_deref(),
            self.inspector_tab,
            &self.inspector_expanded_dirs,
        );
    }
    fn select_pane(&mut self, pane_id: String, cx: &mut Context<Self>) {
        if self.active_pane_id.as_deref() == Some(pane_id.as_str()) {
            self.activity.mark_read(&pane_id);
            cx.notify();
            return;
        }
        if let Some(prev) = self.active_pane_id.clone() {
            self.nav_back.push(prev);
            if self.nav_back.len() > 40 {
                self.nav_back.remove(0);
            }
            self.nav_fwd.clear();
        }
        self.select_pane_internal(pane_id, cx);
    }

    fn go_back(&mut self, cx: &mut Context<Self>) {
        while let Some(target) = self.nav_back.pop() {
            if self.snapshot.panes.iter().any(|p| p.id == target)
                && self.active_pane_id.as_deref() != Some(target.as_str())
            {
                if let Some(cur) = self.active_pane_id.clone() {
                    self.nav_fwd.push(cur);
                }
                self.select_pane_internal(target, cx);
                return;
            }
        }
    }

    fn go_forward(&mut self, cx: &mut Context<Self>) {
        while let Some(target) = self.nav_fwd.pop() {
            if self.snapshot.panes.iter().any(|p| p.id == target)
                && self.active_pane_id.as_deref() != Some(target.as_str())
            {
                if let Some(cur) = self.active_pane_id.clone() {
                    self.nav_back.push(cur);
                }
                self.select_pane_internal(target, cx);
                return;
            }
        }
    }

    fn select_pane_internal(&mut self, pane_id: String, cx: &mut Context<Self>) {
        if let Some(prev_id) = self.active_pane_id.clone()
            && prev_id != pane_id
        {
            let draft_text = self.composer_input.read(cx).text().to_string();
            let draft_atts = std::mem::take(&mut self.attachments);
            self.composer_mem
                .save_draft(&prev_id, draft_text, draft_atts);
        }
        let restored = self.composer_mem.take_draft(&pane_id);
        self.attachments = restored.attachments;
        self.composer_input
            .update(cx, |inp, cx| inp.set_text(restored.text, cx));
        self.slash_idx = 0;
        self.activity.mark_read(&pane_id);

        self.active_pane_id = Some(pane_id);
        self.active_bot_id = None;
        self.model_menu_open = false;
        self.effort_menu_open = false;
        self.more_menu_open = false;
        self.chat_visible_limit = 80;
        self.chat_pinned_bottom = true;
        self.transcript_key = (None, 0);
        if !self.demo_rich {
            self.reload_active_transcript();
        }
        self.scroll_chat_to_bottom();
        self.ensure_active_models_loaded(cx);
        if matches!(self.surface, ActiveSurface::Terminal | ActiveSurface::Split) {
            let addr = self.active_pane().map(|p| p.address.clone());
            self.terminal_view
                .update(cx, |tv, cx| tv.attach_pane(addr.as_deref(), cx));
        }
        if self.inspector_open {
            self.inspector_snap.selected_path = None;
            self.refresh_inspector();
        }
        cx.notify();
    }
    fn select_bot(&mut self, bot_id: String, cx: &mut Context<Self>) {
        self.active_bot_id = Some(bot_id.clone());
        self.model_menu_open = false;
        self.effort_menu_open = false;
        self.chat_visible_limit = 80;
        self.chat_pinned_bottom = true;
        if let Some(home_pid) = self.partition.home_pane_by_bot.get(&bot_id).cloned() {
            self.active_pane_id = Some(home_pid);
            self.transcript_key = (None, 0);
            if !self.demo_rich {
                self.reload_active_transcript();
            }
            self.scroll_chat_to_bottom();
            if self.surface == ActiveSurface::Terminal {
                let addr = self.active_pane().map(|p| p.address.clone());
                self.terminal_view
                    .update(cx, |tv, cx| tv.attach_pane(addr.as_deref(), cx));
            }
        } else {
            self.active_pane_id = None;
            self.transcript = TranscriptSnapshot::default();
            self.transcript_key = (None, 0);
        }
        cx.notify();
    }

    fn switch_surface(&mut self, surface: ActiveSurface, window: &mut Window, cx: &mut Context<Self>) {
        self.surface = surface;
        if matches!(surface, ActiveSurface::Terminal | ActiveSurface::Split) {
            let addr = self.active_pane().map(|p| p.address.clone());
            self.terminal_view.update(cx, |tv, cx| {
                tv.attach_pane(addr.as_deref(), cx);
            });
            if surface == ActiveSurface::Terminal {
                let fh = self.terminal_view.read(cx).focus_handle(cx);
                window.focus(&fh, cx);
            }
        }
        cx.notify();
    }

    fn handle_pasted_image(&mut self, format: &str, bytes: &[u8], cx: &mut Context<Self>) {
        if bytes.is_empty() {
            return;
        }
        let ext = if format.is_empty() { "png" } else { format };
        let fname = format!("clipboard-{}.{ext}", &uuid::Uuid::new_v4().to_string()[..8]);
        let local_path = std::env::temp_dir().join(&fname);
        if std::fs::write(&local_path, bytes).is_err() {
            return;
        }
        let attach_path = if let (Some(c), Some(p)) = (self.herdr.clone(), self.active_pane().cloned())
            && let Ok(remote) = c.put_file(&p.address, &fname, bytes)
        {
            remote
        } else {
            local_path.to_string_lossy().to_string()
        };
        self.attachments.push(PendingAttachment {
            name: fname,
            path: attach_path,
        });
        self.status_banner = Some(tr(self.lang, "Attached clipboard image", "已粘贴剪贴板图片").to_string());
        cx.notify();
    }

    fn handle_pasted_files(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        for local_path in paths {
            let name = local_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "file".to_string());
            let attach_path = if let (Some(c), Some(p)) = (self.herdr.clone(), self.active_pane().cloned())
                && let Ok(bytes) = std::fs::read(local_path)
                && let Ok(remote) = c.put_file(&p.address, &name, &bytes)
            {
                remote
            } else {
                local_path.to_string_lossy().to_string()
            };
            self.attachments.push(PendingAttachment {
                name,
                path: attach_path,
            });
        }
        cx.notify();
    }

    fn execute_slash_command(&mut self, cmd: &str, cx: &mut Context<Self>) {
        self.composer_input.update(cx, |inp, cx| inp.clear(cx));
        self.slash_idx = 0;
        match cmd {
            "/split" => {
                self.surface = if self.surface == ActiveSurface::Split {
                    ActiveSurface::Chat
                } else {
                    let addr = self.active_pane().map(|p| p.address.clone());
                    self.terminal_view
                        .update(cx, |tv, cx| tv.attach_pane(addr.as_deref(), cx));
                    ActiveSurface::Split
                };
            }
            "/terminal" => {
                self.surface = if self.surface == ActiveSurface::Terminal {
                    ActiveSurface::Chat
                } else {
                    let addr = self.active_pane().map(|p| p.address.clone());
                    self.terminal_view
                        .update(cx, |tv, cx| tv.attach_pane(addr.as_deref(), cx));
                    ActiveSurface::Terminal
                };
            }
            "/files" => {
                self.inspector_open = !self.inspector_open;
                if self.inspector_open {
                    self.refresh_inspector();
                }
            }
            "/settings" => {
                self.open_settings(SettingsPage::Home, cx);
            }
            "/new" => {
                let cwd = self
                    .active_pane()
                    .map(|p| p.cwd.clone())
                    .unwrap_or_else(|| "/".to_string());
                self.new_chat_cwd_input
                    .update(cx, |i, cx| i.set_text(cwd, cx));
                self.active_modal = ActiveModal::NewChat;
            }
            "/model" => {
                self.model_menu_open = true;
                self.effort_menu_open = false;
                self.ensure_active_models_loaded(cx);
            }
            "/effort" => {
                self.effort_menu_open = true;
                self.model_menu_open = false;
            }
            "/compact" => {
                let ag = self
                    .active_pane()
                    .map(|p| p.display_agent().to_string())
                    .unwrap_or_else(|| "omp".to_string());
                if let Some(c) = compact_command(&ag) {
                    self.send_slash_command(c.to_string(), cx);
                }
            }
            other => {
                self.send_slash_command(other.to_string(), cx);
            }
        }
        cx.notify();
    }

    fn active_file_mentions(&self, input: &str) -> Vec<String> {
        let Some((_, query)) = extract_at_mention_query(input) else {
            return Vec::new();
        };
        let cwd = self
            .active_pane()
            .map(|p| p.cwd.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| self.snapshot.workspaces.first().map(|w| w.folder.as_str()))
            .unwrap_or("");
        if cwd.is_empty() {
            return Vec::new();
        }
        matching_workspace_files(cwd, query, 8)
    }

    fn insert_file_mention(&mut self, rel_path: &str, cx: &mut Context<Self>) {
        let cur = self.composer_input.read(cx).text().to_string();
        let next = if let Some((at_idx, _)) = extract_at_mention_query(&cur) {
            format!("{}@{rel_path} ", &cur[..at_idx])
        } else {
            format!("{cur}@{rel_path} ")
        };
        self.composer_input.update(cx, |inp, cx| inp.set_text(next, cx));
        self.file_mention_idx = 0;
        cx.notify();
    }

    fn dispatch_payload(
        &mut self,
        addr: &str,
        raw_text: String,
        attachments: Vec<PendingAttachment>,
        cx: &mut Context<Self>,
    ) {
        let mut parts = Vec::new();
        for att in &attachments {
            parts.push(format!("@{}", att.path));
        }
        if !raw_text.is_empty() {
            parts.push(raw_text);
        }
        let payload = parts.join("\n");
        if payload.trim().is_empty() {
            return;
        }
        let client = self.herdr.clone();
        let addr_owned = addr.to_string();
        if let Some(client) = client {
            cx.spawn(async move |this, cx| {
                let res = cx
                    .background_executor()
                    .spawn(async move { client.send_text(&addr_owned, &payload) })
                    .await;
                let _ = this.update(cx, |app, cx| {
                    if let Err(err) = res {
                        app.status_banner = Some(format!("Send failed: {err}"));
                    } else {
                        app.status_banner = None;
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn send_composer(&mut self, cx: &mut Context<Self>) {
        let raw_text = self.composer_input.read(cx).text().trim().to_string();
        if raw_text.is_empty() && self.attachments.is_empty() {
            return;
        }
        let Some(pane) = self.active_pane().cloned() else {
            return;
        };
        if !raw_text.is_empty() {
            self.composer_mem.push_history(&pane.id, raw_text.clone());
        }
        let atts = std::mem::take(&mut self.attachments);
        self.composer_input.update(cx, |inp, cx| inp.clear(cx));
        self.slash_idx = 0;
        self.file_mention_idx = 0;
        self.scroll_chat_to_bottom();

        if pane.status == "working" || pane.status == "running" {
            self.queued_prompts
                .entry(pane.id.clone())
                .or_default()
                .push(QueuedPrompt {
                    id: format!("q-{}", uuid::Uuid::new_v4()),
                    text: raw_text,
                    attachments: atts,
                });
            cx.notify();
            return;
        }

        self.dispatch_payload(&pane.address, raw_text, atts, cx);
        cx.notify();
    }

    fn launch_bot_session(&mut self, bot_id: String, home: bool, cx: &mut Context<Self>) {
        let cwd = self
            .snapshot
            .workspaces
            .first()
            .map(|w| w.folder.clone())
            .unwrap_or_else(|| {
                dirs::home_dir()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|| "/".to_string())
            });
        if let Some(client) = self.herdr.clone() {
            cx.spawn(async move |this, cx| {
                let created = cx
                    .background_executor()
                    .spawn(async move { client.run_agent(&cwd, "omp", None, None, None) })
                    .await;
                if let Ok(addr) = created {
                    let _ = this.update(cx, |app, cx| {
                        app.workspace.sessions.push(KarasProfileSession {
                            id: format!("s-{}", uuid::Uuid::new_v4()),
                            title: if home { "Home" } else { "Worker" }.to_string(),
                            workspace: String::new(),
                            owner: bot_id.clone(),
                            home,
                            agent: "omp".to_string(),
                            model: String::new(),
                            effort: String::new(),
                            base_prompt: String::new(),
                            archived: false,
                            dock_of: String::new(),
                            address: addr.clone(),
                            created: chrono::Utc::now().timestamp_millis(),
                            source: "karas-gpui".to_string(),
                            local_only: false,
                        });
                        if !home {
                            app.expanded_bots.insert(bot_id);
                        }
                        if let Ok(mt) = save_workspace(&app.workspace) {
                            app.workspace_mtime = mt;
                        }
                        app.active_pane_id = Some(addr);
                        cx.notify();
                    });
                }
            })
            .detach();
        }
    }
    fn send_slash_command(&mut self, cmd: String, cx: &mut Context<Self>) {
        let Some(pane) = self.active_pane().cloned() else {
            return;
        };
        let Some(client) = self.herdr.clone() else {
            return;
        };
        let addr = pane.address.clone();
        let toast = cmd.clone();
        self.status_banner = Some(format!("→ {toast}"));
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { client.send_text(&addr, &cmd) })
                .await;
            cx.background_executor()
                .timer(Duration::from_secs(2))
                .await;
            let _ = this.update(cx, |app, cx| {
                if let Err(err) = res {
                    app.status_banner = Some(format!("Command failed: {err}"));
                } else if app.status_banner.as_deref() == Some(&format!("→ {toast}")) {
                    app.status_banner = None;
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn mutate_config(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut KarasConfig),
    ) {
        let prev = self.cfg_raw.clone();
        f(&mut self.cfg);
        if let Ok((new_raw, mt)) = save_config_struct(&self.cfg, Some(&prev)) {
            self.cfg_raw = new_raw;
            self.cfg_mtime = mt;
            self.version_history = load_version_history();
        }
        self.recompute_theme(window, cx);
        cx.notify();
    }

    fn on_global_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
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
                || self.more_menu_open
                || self.sidebar_context_menu.is_some()
            {
                self.model_menu_open = false;
                self.effort_menu_open = false;
                self.more_menu_open = false;
                self.sidebar_context_menu = None;
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if active_chat_selection_text().is_some() {
                clear_chat_selection();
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
                    let any_input_focused = self.any_text_surface_focused(window, cx);
                    if !any_input_focused
                        && let Some(sel_txt) = active_chat_selection_text()
                        && !sel_txt.is_empty()
                    {
                        cx.write_to_clipboard(ClipboardItem::new_string(sel_txt));
                        self.status_banner =
                            Some(tr(self.lang, "Copied selection", "已复制选中内容").to_string());
                        cx.notify();
                        cx.stop_propagation();
                    }
                }
                "v" if !ks.modifiers.shift && !ks.modifiers.control && !ks.modifiers.alt => {
                    if self.active_modal == ActiveModal::None
                        && self.lightbox_item.is_none()
                        && matches!(self.surface, ActiveSurface::Chat | ActiveSurface::Split)
                        && !self.any_text_surface_focused(window, cx)
                    {
                        let fh = self.composer_input.read(cx).focus_handle(cx);
                        window.focus(&fh, cx);
                        if let Some(clip) = cx.read_from_clipboard().and_then(|c| c.text())
                            && !clip.is_empty()
                        {
                            self.composer_input.update(cx, |inp, cx| {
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
                    if self.surface == ActiveSurface::Terminal
                        || (self.surface == ActiveSurface::Split && term_focused)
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
                    self.refresh_inspector();
                    cx.notify();
                    cx.stop_propagation();
                }
                "i" if ks.modifiers.shift => {
                    self.inspector_open = !self.inspector_open;
                    if self.inspector_open {
                        self.refresh_inspector();
                    }
                    cx.notify();
                    cx.stop_propagation();
                }
                "n" => {
                    self.open_new_chat_modal(cx);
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
                        let target_id = ordered_quick_jump_panes(&self.snapshot, &self.partition)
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
            && matches!(self.surface, ActiveSurface::Chat | ActiveSurface::Split)
            && !self.any_text_surface_focused(window, cx)
            && let Some(ch) = ks.key_char.as_deref()
            && !ch.is_empty()
            && !ch.chars().all(|c| c.is_control())
        {
            let ch_owned = ch.to_string();
            let fh = self.composer_input.read(cx).focus_handle(cx);
            window.focus(&fh, cx);
            self.composer_input.update(cx, |inp, cx| {
                let mut next = inp.text().to_string();
                next.push_str(&ch_owned);
                inp.set_text(next, cx);
            });
            cx.stop_propagation();
        }
    }

    fn any_text_surface_focused(&self, window: &Window, cx: &Context<Self>) -> bool {
        self.composer_input.read(cx).focus_handle(cx).is_focused(window)
            || self.search_input.read(cx).focus_handle(cx).is_focused(window)
            || self.chat_find_input.read(cx).focus_handle(cx).is_focused(window)
            || self.palette_input.read(cx).focus_handle(cx).is_focused(window)
            || self.model_search_input.read(cx).focus_handle(cx).is_focused(window)
            || self.jsonc_input.read(cx).focus_handle(cx).is_focused(window)
            || self.bot_name_input.read(cx).focus_handle(cx).is_focused(window)
            || self.bot_prompt_input.read(cx).focus_handle(cx).is_focused(window)
            || self.new_chat_cwd_input.read(cx).focus_handle(cx).is_focused(window)
            || self.terminal_view.read(cx).focus_handle(cx).is_focused(window)
    }

    fn scroll_to_active_chat_find_match(&mut self, cx: &Context<Self>) {
        let q = self.chat_find_input.read(cx).text().to_string();
        if let Some(ix) = chat_find_match_scroll_index(
            &self.transcript.items,
            self.transcript.total_items,
            self.chat_visible_limit,
            &q,
            self.chat_find_idx,
        ) {
            self.chat_pinned_bottom = false;
            self.chat_scroll_handle.scroll_to_item(ix);
        }
    }

    /// Smooth 120fps ease-out-cubic glide back to the bottom of the chat stream.
    fn smooth_scroll_chat_to_bottom(&mut self, cx: &mut Context<Self>) {
        let handle = self.chat_scroll_handle.clone();
        let start_y = f32::from(handle.offset().y);
        let target_y = -f32::from(handle.max_offset().y);
        self.chat_pinned_bottom = true;
        if (target_y - start_y).abs() < 6.0 {
            handle.scroll_to_bottom();
            cx.notify();
            return;
        }
        cx.spawn(async move |this, cx| {
            let steps = 16u32;
            for step in 1..=steps {
                let t = step as f32 / steps as f32;
                let eased = 1.0 - (1.0 - t).powi(3);
                let ok = this.update(cx, |app, cx| {
                    if !app.chat_pinned_bottom {
                        return false;
                    }
                    let end_y = -f32::from(app.chat_scroll_handle.max_offset().y);
                    let y = start_y + (end_y - start_y) * eased;
                    app.chat_scroll_handle
                        .set_offset(gpui::point(gpui::px(0.0), gpui::px(y)));
                    if step == steps {
                        app.chat_scroll_handle.scroll_to_bottom();
                    }
                    cx.notify();
                    true
                });
                if !matches!(ok, Ok(true)) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(14))
                    .await;
            }
        })
        .detach();
    }

    fn open_new_chat_modal(&mut self, cx: &mut Context<Self>) {
        let cwd = self
            .active_pane()
            .map(|p| p.cwd.clone())
            .or_else(|| self.snapshot.workspaces.first().map(|w| w.folder.clone()))
            .unwrap_or_else(|| {
                dirs::home_dir()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|| "/".to_string())
            });
        self.new_chat_cwd_input
            .update(cx, |i, cx| i.set_text(cwd, cx));
        self.active_modal = ActiveModal::NewChat;
        cx.notify();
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
        let ordered = ordered_quick_jump_panes(&self.snapshot, &self.partition);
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
        let ordered = ordered_quick_jump_panes(&self.snapshot, &self.partition);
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

    fn build_palette_items(&self) -> Vec<PaletteItem> {
        let lang = self.lang;
        let mut out = Vec::new();
        let cat_sessions = tr(lang, "Sessions", "会话");
        let cat_bots = tr(lang, "Bots", "机器人");
        let cat_actions = tr(lang, "Actions", "常用命令");
        let cat_themes = tr(lang, "Themes", "主题切换");

        for (idx, p) in ordered_quick_jump_panes(&self.snapshot, &self.partition)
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
                subtitle: if preset.light { "Light" } else { "Dark" }.to_string(),
                shortcut: None,
                icon: "icons/sparkles.svg",
                action: PaletteAction::ApplyTheme(preset.id.to_string()),
            });
        }
        out
    }

    fn execute_palette_action(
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
                    self.refresh_inspector();
                }
                cx.notify();
            }
            PaletteAction::OpenFilesTree => {
                self.inspector_open = true;
                self.inspector_tab = InspectorTab::Files;
                self.refresh_inspector();
                cx.notify();
            }
            PaletteAction::OpenSettings => self.open_settings(SettingsPage::Home, cx),
            PaletteAction::OpenSettingsConfig => self.open_settings(SettingsPage::Config, cx),
            PaletteAction::OpenNewChat => self.open_new_chat_modal(cx),
            PaletteAction::OpenFind => {
                if self.surface == ActiveSurface::Terminal {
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

    fn execute_palette_action_no_win(&mut self, action: PaletteAction, cx: &mut Context<Self>) {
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
                if matches!(surf, ActiveSurface::Terminal | ActiveSurface::Split) {
                    let addr = self.active_pane().map(|p| p.address.clone());
                    self.terminal_view
                        .update(cx, |tv, cx| tv.attach_pane(addr.as_deref(), cx));
                }
                cx.notify();
            }
            PaletteAction::ToggleSidebar => {
                self.sidebar_open = !self.sidebar_open;
                cx.notify();
            }
            PaletteAction::ToggleInspector => {
                self.inspector_open = !self.inspector_open;
                if self.inspector_open {
                    self.refresh_inspector();
                }
                cx.notify();
            }
            PaletteAction::OpenFilesTree => {
                self.inspector_open = true;
                self.inspector_tab = InspectorTab::Files;
                self.refresh_inspector();
                cx.notify();
            }
            PaletteAction::OpenSettings => self.open_settings(SettingsPage::Home, cx),
            PaletteAction::OpenSettingsConfig => self.open_settings(SettingsPage::Config, cx),
            PaletteAction::OpenNewChat => self.open_new_chat_modal(cx),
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

impl Focusable for KarasApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn defer_app(
    acx: &gpui::AsyncApp,
    entity: &Entity<KarasApp>,
    f: impl FnOnce(&mut KarasApp, &mut Context<KarasApp>) + 'static,
) {
    let e = entity.clone();
    acx.spawn(async move |cx| {
        let _ = cx.update_entity(&e, f);
    })
    .detach();
}

fn defer_win(
    acx: &gpui::AsyncApp,
    wh: gpui::AnyWindowHandle,
    entity: &Entity<KarasApp>,
    f: impl FnOnce(&mut KarasApp, &mut Window, &mut Context<KarasApp>) + 'static,
) {
    let e = entity.clone();
    acx.spawn(async move |cx| {
        let _ = cx.update_window(wh, |_, window, cx| {
            e.update(cx, |a, cx| f(a, window, cx));
        });
    })
    .detach();
}

impl Render for KarasApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let th = self.theme;
        let lang = self.lang;
        let e = cx.entity().clone();
        let acx = cx.to_async();
        let wh = window.window_handle();
        let canvas_bg = th.main_fill(&self.cfg);

        let cb_app = |f: fn(&mut KarasApp, &mut Context<KarasApp>)| -> Arc<dyn Fn() + 'static> {
            let (e, acx) = (e.clone(), acx.clone());
            Arc::new(move || defer_app(&acx, &e, f))
        };

        // ---- Sidebar ----
        let pinned_set = self.activity.pinned_set();
        let draft_set = self.composer_mem.draft_pane_ids();
        let sidebar_el = {
            let search_q = self.search_input.read(cx).text().to_string();
            let cb = SidebarCallbacks {
                on_collapse: cb_app(|a, cx| {
                    a.sidebar_open = false;
                    cx.notify();
                }),
                on_toggle_search: cb_app(|a, cx| {
                    a.search_open = !a.search_open;
                    if !a.search_open {
                        a.search_input.update(cx, |i, cx| i.clear(cx));
                    }
                    cx.notify();
                }),
                on_toggle_more_menu: cb_app(|a, cx| {
                    a.more_menu_open = !a.more_menu_open;
                    cx.notify();
                }),
                on_toggle_unread_only: cb_app(|a, cx| {
                    a.unread_only = !a.unread_only;
                    a.more_menu_open = false;
                    cx.notify();
                }),
                on_toggle_group_by_workspace: cb_app(|a, cx| {
                    let next = !a.activity.group_by_workspace();
                    a.activity.set_group_by_workspace(next);
                    a.more_menu_open = false;
                    cx.notify();
                }),
                on_mark_all_read: cb_app(|a, cx| {
                    a.activity.mark_all_read();
                    a.more_menu_open = false;
                    cx.notify();
                }),
                on_select_workspace: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |ws| {
                        defer_app(&acx, &e, move |a, cx| {
                            a.selected_workspace = ws;
                            cx.notify();
                        });
                    })
                },
                on_toggle_bots_section: cb_app(|a, cx| {
                    a.bots_collapsed = !a.bots_collapsed;
                    cx.notify();
                }),
                on_toggle_bot_expand: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |bid| {
                        defer_app(&acx, &e, move |a, cx| {
                            if !a.expanded_bots.remove(&bid) {
                                a.expanded_bots.insert(bid);
                            }
                            cx.notify();
                        });
                    })
                },
                on_select_bot: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |bid| defer_app(&acx, &e, move |a, cx| a.select_bot(bid, cx)))
                },
                on_edit_bot: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |bid| {
                        defer_app(&acx, &e, move |a, cx| {
                            if let Some(b) = a.workspace.bots.iter().find(|b| b.id == bid).cloned() {
                                a.bot_draft = b.clone();
                                a.bot_is_new = false;
                                a.bot_name_input.update(cx, |i, cx| i.set_text(b.name, cx));
                                a.bot_prompt_input
                                    .update(cx, |i, cx| i.set_text(b.base_prompt, cx));
                                a.active_modal = ActiveModal::BotEditor;
                                cx.notify();
                            }
                        });
                    })
                },
                on_new_bot: cb_app(|a, cx| {
                    let (emoji, _, _) = BOT_PRESETS[0];
                    a.bot_draft = KarasBot {
                        id: format!("bot-{}", uuid::Uuid::new_v4()),
                        name: String::new(),
                        base_prompt: String::new(),
                        mascot: emoji.to_string(),
                        avatar: String::new(),
                        color: BOT_COLORS[0].to_string(),
                        image: emoji.to_string(),
                    };
                    a.bot_is_new = true;
                    a.bot_name_input.update(cx, |i, cx| i.set_text(String::new(), cx));
                    a.bot_prompt_input
                        .update(cx, |i, cx| i.set_text(String::new(), cx));
                    a.active_modal = ActiveModal::BotEditor;
                    cx.notify();
                }),
                on_new_bot_worker: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |bid| {
                        defer_app(&acx, &e, move |a, cx| a.launch_bot_session(bid, false, cx));
                    })
                },
                on_select_pane: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |pid| defer_app(&acx, &e, move |a, cx| a.select_pane(pid, cx)))
                },
                on_close_pane: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |pid| {
                        defer_app(&acx, &e, move |a, cx| {
                            if let Some(client) = a.herdr.clone() {
                                let addr = a
                                    .snapshot
                                    .panes
                                    .iter()
                                    .find(|p| p.id == pid)
                                    .map(|p| p.address.clone())
                                    .unwrap_or(pid);
                                cx.background_executor()
                                    .spawn(async move {
                                        let _ = client.kill_terminal(&addr);
                                    })
                                    .detach();
                            }
                        });
                    })
                },
                on_new_chat: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |cwd| {
                        defer_app(&acx, &e, move |a, cx| {
                            let resolved = if cwd.trim().is_empty() {
                                dirs::home_dir()
                                    .map(|p| p.to_string_lossy().to_string())
                                    .unwrap_or_else(|| "/".to_string())
                            } else {
                                cwd
                            };
                            a.new_chat_cwd_input.update(cx, |i, cx| i.set_text(resolved, cx));
                            a.active_modal = ActiveModal::NewChat;
                            cx.notify();
                        });
                    })
                },
                on_open_settings: cb_app(|a, cx| {
                    a.open_settings(SettingsPage::Home, cx);
                }),
                on_toggle_pin_pane: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |pid| {
                        defer_app(&acx, &e, move |a, cx| {
                            a.sidebar_context_menu = None;
                            a.activity.toggle_pin(&pid);
                            cx.notify();
                        });
                    })
                },
                on_toggle_mute_pane: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |pid| {
                        defer_app(&acx, &e, move |a, cx| {
                            a.sidebar_context_menu = None;
                            a.activity.toggle_mute(&pid);
                            cx.notify();
                        });
                    })
                },
                on_reveal_pane_folder: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |cwd| {
                        defer_app(&acx, &e, move |a, cx| {
                            a.sidebar_context_menu = None;
                            open_external_path(&cwd);
                            cx.notify();
                        });
                    })
                },
                on_copy_pane_cwd: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |cwd| {
                        defer_app(&acx, &e, move |a, cx| {
                            a.sidebar_context_menu = None;
                            cx.write_to_clipboard(ClipboardItem::new_string(cwd));
                            a.status_banner = Some(tr(a.lang, "Copied folder path", "已复制目录路径").to_string());
                            cx.notify();
                        });
                    })
                },
                on_open_pane_context: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |pid, x, y| {
                        defer_app(&acx, &e, move |a, cx| {
                            a.more_menu_open = false;
                            a.sidebar_context_menu = Some((pid, x, y));
                            cx.notify();
                        });
                    })
                },
                on_reconnect_herdr: cb_app(|a, cx| {
                    a.more_menu_open = false;
                    a.herdr = HerdrClient::connect_default();
                    let h = a.herdr.clone();
                    a.terminal_view.update(cx, |tv, _| tv.set_herdr(h));
                    if let Some(c) = &a.herdr
                        && let Ok(snap) = c.fetch_snapshot()
                    {
                        a.apply_herdr_snapshot(snap, cx);
                    }
                    cx.notify();
                }),
                on_start_resize: cb_app(|a, cx| {
                    a.resizing_sidebar = true;
                    cx.notify();
                }),
            };

            render_sidebar(SidebarViewData {
                cfg: &self.cfg,
                theme: th,
                lang,
                snapshot: &self.snapshot,
                bots: &self.workspace.bots,
                partition: &self.partition,
                active_pane_id: self.active_pane_id.as_deref(),
                active_bot_id: self.active_bot_id.as_deref(),
                selected_workspace: self.selected_workspace.as_deref(),
                search_open: self.search_open,
                search_query: &search_q,
                search_input: self.search_input.clone(),
                more_menu_open: self.more_menu_open,
                unread_only: self.unread_only,
                group_by_workspace: self.activity.group_by_workspace(),
                cmd_held: self.cmd_held,
                context_menu: self
                    .sidebar_context_menu
                    .as_ref()
                    .map(|(id, x, y)| (id.as_str(), *x, *y)),
                pinned_panes: &pinned_set,
                muted_panes: self.activity.muted_set(),
                unread_panes: self.activity.unread_set(),
                draft_panes: &draft_set,
                bots_collapsed: self.bots_collapsed,
                expanded_bots: &self.expanded_bots,
                scroll_handle: self.sidebar_scroll_handle.clone(),
                cb,
            })
        };
        // ---- Main Area Header ----
        let active_pane = self.active_pane().cloned();
        let active_bot = self.active_bot().cloned();
        let launch = self.active_launch();

        let header = render_chat_header(ChatHeaderProps {
            sidebar_open: self.sidebar_open,
            pane: active_pane.as_ref(),
            bot: active_bot.as_ref(),
            surface: self.surface,
            inspector_open: self.inspector_open,
            dirty_count: self.inspector_snap.changes.len(),
            scrolled: f32::from(self.chat_scroll_handle.offset().y) < -10.0,
            can_go_back: !self.nav_back.is_empty(),
            can_go_forward: !self.nav_fwd.is_empty(),
            theme: th,
            lang,
            on_expand_sidebar: cb_app(|a, cx| {
                a.sidebar_open = true;
                cx.notify();
            }),
            on_nav_back: cb_app(|a, cx| a.go_back(cx)),
            on_nav_forward: cb_app(|a, cx| a.go_forward(cx)),
            on_switch_surface: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |surf| {
                    defer_win(&acx, wh, &e, move |a, win, cx| a.switch_surface(surf, win, cx));
                })
            },
            on_toggle_inspector: cb_app(|a, cx| {
                a.inspector_open = !a.inspector_open;
                if a.inspector_open {
                    a.refresh_inspector();
                }
                cx.notify();
            }),
        });
        // ---- Main Surface: Chat OR True Ghostty Terminal ----
        let main_surface: gpui::AnyElement = match self.surface {
            ActiveSurface::Terminal => div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(self.terminal_view.clone())
                .into_any_element(),
            ActiveSurface::Chat | ActiveSurface::Split => {
                let m_query = self.model_search_input.read(cx).text().to_string();
                let find_q = self.chat_find_input.read(cx).text().to_string();
                let composer_txt = self.composer_input.read(cx).text().to_string();
                let slash_matches = matching_slash_commands(&composer_txt);
                let file_mentions = if slash_matches.is_empty() {
                    self.active_file_mentions(&composer_txt)
                } else {
                    Vec::new()
                };
                let active_queue: &[QueuedPrompt] = self
                    .active_pane_id
                    .as_deref()
                    .and_then(|pid| self.queued_prompts.get(pid))
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let cb = ChatBodyCallbacks {
                    on_toggle_group: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |key| {
                            defer_app(&acx, &e, move |a, cx| {
                                if !a.expanded_groups.remove(&key) {
                                    a.expanded_groups.insert(key);
                                }
                                cx.notify();
                            });
                        })
                    },
                    on_send: cb_app(|a, cx| a.send_composer(cx)),
                    on_interrupt: cb_app(|a, cx| {
                        if let (Some(c), Some(p)) = (a.herdr.clone(), a.active_pane().cloned()) {
                            cx.background_executor()
                                .spawn(async move {
                                    let _ = c.interrupt(&p.address);
                                })
                                .detach();
                        }
                    }),
                    on_attach_file: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move || {
                            if let Some(local_path) = pick_local_file(false, false).into_iter().next() {
                                let name = Path::new(&local_path)
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_else(|| "file".to_string());
                                defer_app(&acx, &e, move |a, cx| {
                                    if let (Some(c), Some(p)) =
                                        (a.herdr.clone(), a.active_pane().cloned())
                                        && let Ok(bytes) = std::fs::read(&local_path)
                                        && let Ok(remote) = c.put_file(&p.address, &name, &bytes)
                                    {
                                        a.attachments.push(PendingAttachment { name, path: remote });
                                    } else {
                                        a.attachments.push(PendingAttachment {
                                            name,
                                            path: local_path.to_string_lossy().to_string(),
                                        });
                                    }
                                    cx.notify();
                                });
                            }
                        })
                    },
                    on_remove_attachment: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |idx| {
                            defer_app(&acx, &e, move |a, cx| {
                                if idx < a.attachments.len() {
                                    a.attachments.remove(idx);
                                    cx.notify();
                                }
                            });
                        })
                    },
                    on_toggle_model_menu: cb_app(|a, cx| {
                        a.model_menu_open = !a.model_menu_open;
                        a.effort_menu_open = false;
                        if a.model_menu_open {
                            a.ensure_active_models_loaded(cx);
                        }
                        cx.notify();
                    }),
                    on_select_model: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |mid| {
                            defer_app(&acx, &e, move |a, cx| {
                                a.model_menu_open = false;
                                let ag = a
                                    .active_pane()
                                    .map(|p| p.display_agent().to_string())
                                    .unwrap_or_else(|| "omp".to_string());
                                if let Some(cmd) = model_switch_command(&ag, &mid) {
                                    a.send_slash_command(cmd, cx);
                                }
                            });
                        })
                    },
                    on_toggle_effort_menu: cb_app(|a, cx| {
                        a.effort_menu_open = !a.effort_menu_open;
                        a.model_menu_open = false;
                        cx.notify();
                    }),
                    on_select_effort: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |lvl| {
                            defer_app(&acx, &e, move |a, cx| {
                                a.effort_menu_open = false;
                                let ag = a
                                    .active_pane()
                                    .map(|p| p.display_agent().to_string())
                                    .unwrap_or_else(|| "omp".to_string());
                                if let Some(cmd) = effort_switch_command(&ag, &lvl) {
                                    a.send_slash_command(cmd, cx);
                                }
                            });
                        })
                    },
                    on_openui_change: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |form_key, field, val| {
                            defer_app(&acx, &e, move |a, cx| {
                                a.openui_form_state
                                    .entry(form_key)
                                    .or_default()
                                    .insert(field, val);
                                cx.notify();
                            });
                        })
                    },
                    on_openui_submit: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |msg_id, block_line, form, label, values| {
                            defer_app(&acx, &e, move |a, cx| {
                                let key = format!("{msg_id}:{block_line}");
                                a.submitted_openui.insert(key);
                                let payload = build_openui_submit_payload(
                                    &msg_id,
                                    block_line,
                                    form.as_deref(),
                                    &label,
                                    &values,
                                );
                                a.send_slash_command(payload, cx);
                            });
                        })
                    },
                    on_copy_code: {
                        let acx = acx.clone();
                        Arc::new(move |code| {
                            acx.spawn(async move |cx| {
                                let _ = cx.update(|cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(code));
                                });
                            })
                            .detach();
                        })
                    },
                    on_open_lightbox: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |item| {
                            defer_app(&acx, &e, move |a, cx| {
                                a.lightbox_item = Some(item);
                                a.lightbox_zoom = 1.0;
                                cx.notify();
                            });
                        })
                    },
                    on_start_bot_home: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |bid| {
                            defer_app(&acx, &e, move |a, cx| a.launch_bot_session(bid, true, cx));
                        })
                    },
                    on_new_chat_cta: cb_app(|a, cx| {
                        let cwd = dirs::home_dir()
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or_else(|| "/".to_string());
                        a.new_chat_cwd_input.update(cx, |i, cx| i.set_text(cwd, cx));
                        a.active_modal = ActiveModal::NewChat;
                        cx.notify();
                    }),
                    on_open_terminal: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move || {
                            defer_win(&acx, wh, &e, |a, win, cx| {
                                a.switch_surface(ActiveSurface::Terminal, win, cx);
                            });
                        })
                    },
                    on_load_earlier: cb_app(|a, cx| {
                        a.chat_visible_limit = a.chat_visible_limit.saturating_add(120);
                        a.chat_pinned_bottom = false;
                        if a.transcript.total_items > a.transcript.items.len() {
                            a.transcript_key = (None, 0);
                            a.reload_active_transcript();
                        }
                        cx.notify();
                    }),
                    on_jump_to_latest: cb_app(|a, cx| {
                        a.smooth_scroll_chat_to_bottom(cx);
                    }),
                    on_feed_scroll: cb_app(|a, cx| {
                        let was_pinned = a.chat_pinned_bottom;
                        a.sync_chat_pin_from_scroll();
                        if a.chat_pinned_bottom != was_pinned {
                            cx.notify();
                        }
                    }),
                    on_answer_prompt: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |opt_idx| {
                            defer_app(&acx, &e, move |a, cx| {
                                if let Some(prompt) = a.pending_prompt.clone() {
                                    let batches = prompt.answer_key_batches(opt_idx);
                                    let keep_open = prompt.is_multi_select();
                                    if keep_open
                                        && let Some(p) = &mut a.pending_prompt
                                        && let Some(opt) = p.options.get_mut(opt_idx)
                                        && let Some(chk) = &mut opt.checked
                                    {
                                        *chk = !*chk;
                                    }
                                    a.dispatch_prompt_keys(batches, !keep_open, cx);
                                }
                            });
                        })
                    },
                    on_submit_prompt: cb_app(|a, cx| {
                        if let Some(prompt) = a.pending_prompt.clone() {
                            let batches = prompt.submit_key_batches();
                            a.dispatch_prompt_keys(batches, true, cx);
                        }
                    }),
                    on_cancel_prompt: cb_app(|a, cx| {
                        if let Some(prompt) = a.pending_prompt.clone() {
                            let batches = prompt.cancel_key_batches();
                            a.dispatch_prompt_keys(batches, true, cx);
                        }
                    }),
                    on_compact_context: cb_app(|a, cx| {
                        let ag = a
                            .active_pane()
                            .map(|p| p.display_agent().to_string())
                            .unwrap_or_else(|| "omp".to_string());
                        if let Some(cmd) = compact_command(&ag) {
                            a.send_slash_command(cmd.to_string(), cx);
                        }
                    }),
                    on_pick_slash_cmd: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |cmd| {
                            defer_app(&acx, &e, move |a, cx| a.execute_slash_command(cmd, cx));
                        })
                    },
                    on_find_prev: cb_app(|a, cx| {
                        a.chat_find_idx = a.chat_find_idx.saturating_sub(1);
                        a.scroll_to_active_chat_find_match(cx);
                        cx.notify();
                    }),
                    on_find_next: cb_app(|a, cx| {
                        a.chat_find_idx = a.chat_find_idx.saturating_add(1);
                        a.scroll_to_active_chat_find_match(cx);
                        cx.notify();
                    }),
                    on_find_close: cb_app(|a, cx| {
                        a.chat_find_open = false;
                        a.chat_find_input.update(cx, |i, cx| i.clear(cx));
                        cx.notify();
                    }),
                    on_copy_message: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |msg_id, raw| {
                            defer_app(&acx, &e, move |a, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(raw));
                                let id_check = msg_id.clone();
                                a.copied_msg_id = Some(msg_id);
                                cx.spawn(async move |this, cx| {
                                    cx.background_executor()
                                        .timer(Duration::from_millis(1600))
                                        .await;
                                    let _ = this.update(cx, |app, cx| {
                                        if app.copied_msg_id.as_deref() == Some(id_check.as_str()) {
                                            app.copied_msg_id = None;
                                            cx.notify();
                                        }
                                    });
                                })
                                .detach();
                                cx.notify();
                            });
                        })
                    },
                    on_quote_message: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |raw| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                let excerpt: String = raw
                                    .lines()
                                    .take(4)
                                    .map(|l| format!("> {l}"))
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                a.composer_input.update(cx, |inp, cx| {
                                    let cur = inp.text().to_string();
                                    let next = if cur.trim().is_empty() {
                                        format!("{excerpt}\n\n")
                                    } else {
                                        format!("{excerpt}\n\n{cur}")
                                    };
                                    inp.set_text(next, cx);
                                });
                                let fh = a.composer_input.read(cx).focus_handle(cx);
                                win.focus(&fh, cx);
                                cx.notify();
                            });
                        })
                    },
                    on_resend_message: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |raw| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                a.composer_input
                                    .update(cx, |inp, cx| inp.set_text(raw, cx));
                                let fh = a.composer_input.read(cx).focus_handle(cx);
                                win.focus(&fh, cx);
                                cx.notify();
                            });
                        })
                    },
                    on_toggle_tool: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |tkey| {
                            defer_app(&acx, &e, move |a, cx| {
                                if !a.expanded_tools.remove(&tkey) {
                                    a.expanded_tools.insert(tkey);
                                }
                                cx.notify();
                            });
                        })
                    },
                    on_wheel_up: cb_app(|a, cx| {
                        if a.chat_pinned_bottom {
                            a.chat_pinned_bottom = false;
                            cx.notify();
                        }
                    }),
                    on_drop_paths: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |paths| {
                            defer_app(&acx, &e, move |a, cx| {
                                let mut added = 0usize;
                                for path in paths {
                                    if a.attachments.len() >= 6 {
                                        break;
                                    }
                                    let name = path
                                        .file_name()
                                        .map(|n| n.to_string_lossy().to_string())
                                        .unwrap_or_else(|| "file".to_string());
                                    a.attachments.push(PendingAttachment {
                                        name,
                                        path: path.to_string_lossy().to_string(),
                                    });
                                    added += 1;
                                }
                                if added > 0 {
                                    a.status_banner = Some(if a.lang == Lang::Zh {
                                        format!("已添加 {added} 个拖入附件")
                                    } else {
                                        format!("Attached {added} dropped file(s)")
                                    });
                                    cx.notify();
                                }
                            });
                        })
                    },
                    on_send_queued_now: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |idx| {
                            defer_app(&acx, &e, move |a, cx| {
                                if let Some(pane) = a.active_pane().cloned()
                                    && let Some(q) = a.queued_prompts.get_mut(&pane.id)
                                    && idx < q.len()
                                {
                                    let item = q.remove(idx);
                                    a.dispatch_payload(&pane.address, item.text, item.attachments, cx);
                                    cx.notify();
                                }
                            });
                        })
                    },
                    on_remove_queued: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |idx| {
                            defer_app(&acx, &e, move |a, cx| {
                                if let Some(pid) = a.active_pane_id.clone()
                                    && let Some(q) = a.queued_prompts.get_mut(&pid)
                                    && idx < q.len()
                                {
                                    q.remove(idx);
                                    cx.notify();
                                }
                            });
                        })
                    },
                    on_pick_file_mention: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |path| {
                            defer_app(&acx, &e, move |a, cx| a.insert_file_mention(&path, cx));
                        })
                    },
                };

                let composer_has_text = !self.composer_input.read(cx).text().trim().is_empty();
                let composer_focused = self.composer_input.read(cx).focus_handle(cx).is_focused(window);
                let working_elapsed_secs = active_pane.as_ref().and_then(|pn| {
                    if pn.status == "working" {
                        Some(
                            self.working_since
                                .get(&pn.id)
                                .map(|t| t.elapsed().as_secs())
                                .unwrap_or(0),
                        )
                    } else {
                        None
                    }
                });
                let chat_el = render_chat_body(ChatBodyProps {
                    cfg: &self.cfg,
                    theme: th,
                    lang,
                    svg_renderer: cx.svg_renderer(),
                    pane: active_pane.as_ref(),
                    bot: active_bot.as_ref(),
                    transcript: &self.transcript,
                    launch: &launch,
                    chat_scroll_handle: self.chat_scroll_handle.clone(),
                    chat_pinned_bottom: self.chat_pinned_bottom,
                    visible_limit: self.chat_visible_limit,
                    pending_prompt: self.pending_prompt.as_ref(),
                    expanded_groups: &self.expanded_groups,
                    expanded_tools: &self.expanded_tools,
                    openui_form_state: &self.openui_form_state,
                    submitted_openui: &self.submitted_openui,
                    composer_input: self.composer_input.clone(),
                    composer_has_text,
                    composer_focused,
                    working_elapsed_secs,
                    model_search_input: self.model_search_input.clone(),
                    model_search_query: &m_query,
                    model_menu_open: self.model_menu_open,
                    effort_menu_open: self.effort_menu_open,
                    slash_matches: &slash_matches,
                    slash_selected_idx: self.slash_idx,
                    find_open: self.chat_find_open,
                    find_input: self.chat_find_input.clone(),
                    find_query: &find_q,
                    find_active_idx: self.chat_find_idx,
                    copied_msg_id: self.copied_msg_id.as_deref(),
                    queued_prompts: active_queue,
                    file_mentions: &file_mentions,
                    file_mention_idx: self.file_mention_idx,
                    attachments: &self.attachments,
                    status_banner: self.status_banner.as_deref(),
                    cb,
                });
                if self.surface == ActiveSurface::Split {
                    let (e_sp, a_sp) = (e.clone(), acx.clone());
                    let split_pct = self.split_ratio.clamp(0.28, 0.72);
                    div()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .flex()
                        .flex_row()
                        .child(
                            div()
                                .w(gpui::relative(split_pct))
                                .min_w_0()
                                .h_full()
                                .flex()
                                .flex_col()
                                .child(chat_el),
                        )
                        .child(
                            div()
                                .id("split-resize-handle")
                                .w(gpui::px(5.0))
                                .h_full()
                                .flex_shrink_0()
                                .flex()
                                .justify_center()
                                .cursor(gpui::CursorStyle::ResizeLeftRight)
                                .hover(move |s| s.bg(crate::theme::with_alpha(th.primary, 0.25)))
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    cx.stop_propagation();
                                    defer_app(&a_sp, &e_sp, |a, cx| {
                                        a.resizing_split = true;
                                        cx.notify();
                                    });
                                })
                                .child(
                                    div()
                                        .w(gpui::px(1.0))
                                        .h_full()
                                        .bg(crate::theme::with_alpha(th.divider, 0.65)),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .child(self.terminal_view.clone()),
                        )
                        .into_any_element()
                } else {
                    chat_el.into_any_element()
                }
            }
        };

        // ---- Right Files & Changes Inspector Dock (HDS_SPRING smooth slide + drag resize) ----
        let insp_w = self.inspector_width.clamp(260.0, 520.0);
        let insp_target: f32 = if self.inspector_open { 1.0 } else { 0.0 };
        let inspector_inner = {
            let (e1, a1) = (e.clone(), acx.clone());
            let (e2, a2) = (e.clone(), acx.clone());
            let (e3, a3) = (e.clone(), acx.clone());
            let (e4, a4) = (e.clone(), acx.clone());
            let (e5, a5) = (e.clone(), acx.clone());
            let (e6, a6) = (e.clone(), acx.clone());
            let (e7, a7) = (e.clone(), acx.clone());
            render_files_panel(
                &self.inspector_snap,
                self.inspector_tab,
                &self.inspector_expanded_dirs,
                insp_w,
                lang,
                th,
                move |path| {
                    defer_app(&a1, &e1, move |a, cx| {
                        a.inspector_snap.selected_path = Some(path);
                        a.refresh_inspector();
                        cx.notify();
                    });
                },
                move |dir_path| {
                    defer_app(&a5, &e5, move |a, cx| {
                        if !a.inspector_expanded_dirs.remove(&dir_path) {
                            a.inspector_expanded_dirs.insert(dir_path);
                        }
                        a.refresh_inspector();
                        cx.notify();
                    });
                },
                move |rel_path| {
                    defer_app(&a6, &e6, move |a, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(rel_path));
                        a.status_banner = Some(tr(a.lang, "Copied path", "已复制路径").to_string());
                        cx.notify();
                    });
                },
                move |tab| {
                    defer_app(&a2, &e2, move |a, cx| {
                        a.inspector_tab = tab;
                        a.inspector_snap.selected_path = None;
                        a.refresh_inspector();
                        cx.notify();
                    });
                },
                move || {
                    defer_app(&a3, &e3, |a, cx| {
                        a.refresh_inspector();
                        cx.notify();
                    });
                },
                move || {
                    defer_app(&a4, &e4, |a, cx| {
                        a.inspector_open = false;
                        cx.notify();
                    });
                },
                move || {
                    defer_app(&a7, &e7, |a, cx| {
                        a.resizing_inspector = true;
                        cx.notify();
                    });
                },
            )
        };
        let inspector_el = Some(
            div()
                .h_full()
                .flex_shrink_0()
                .overflow_hidden()
                .child(inspector_inner)
                .with_spring(
                    "insp-collapse-spring",
                    gpui::SpringAnimation::new(HDS_SPRING)
                        .to(insp_target)
                        .from(insp_target)
                        .with_epsilon(0.002),
                    move |el, t| {
                        let clamped = t.clamp(0.0, 1.0);
                        el.w(gpui::px(insp_w * clamped))
                            .opacity(clamped.sqrt())
                    },
                ),
        );

        // ---- Active Modal Overlay ----
        let modal_el: Option<gpui::AnyElement> = match self.active_modal {
            ActiveModal::None => None,
            ActiveModal::Settings => {
                let cb = SettingsModalCallbacks {
                    on_close: cb_app(|a, cx| {
                        a.active_modal = ActiveModal::None;
                        cx.notify();
                    }),
                    on_navigate: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |page, dir| {
                            defer_app(&acx, &e, move |a, cx| a.navigate_settings(page, dir, cx));
                        })
                    },
                    on_set_appearance: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |v| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                a.mutate_config(win, cx, |c| c.appearance = v);
                            });
                        })
                    },
                    on_set_theme: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |v| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                a.mutate_config(win, cx, |c| {
                                    c.theme = v.clone();
                                    if v == "paper" {
                                        c.appearance = "light".to_string();
                                    } else if c.appearance == "light" {
                                        c.appearance = "dark".to_string();
                                    }
                                });
                            });
                        })
                    },
                    on_set_lang: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |next_lang| {
                            defer_app(&acx, &e, move |a, cx| {
                                a.lang = next_lang;
                                cx.notify();
                            });
                        })
                    },
                    on_set_material: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |v| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                a.mutate_config(win, cx, |c| c.window.material = v);
                            });
                        })
                    },
                    on_step_opacity: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |delta| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                a.mutate_config(win, cx, |c| {
                                    let next = ((c.window.opacity + delta) * 20.0).round() / 20.0;
                                    c.window.opacity = next.clamp(0.35, 1.0);
                                });
                            });
                        })
                    },
                    on_step_ui_font: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |delta| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                a.mutate_config(win, cx, |c| {
                                    c.ui.font_size =
                                        (c.ui.font_size as i32 + delta).clamp(10, 22) as u32;
                                });
                            });
                        })
                    },
                    on_step_sidebar_w: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |delta| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                a.mutate_config(win, cx, |c| {
                                    c.sidebar.width =
                                        (c.sidebar.width as i32 + delta).clamp(210, 380) as u32;
                                });
                            });
                        })
                    },
                    on_step_term_font: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |delta| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                a.mutate_config(win, cx, |c| {
                                    c.terminal.font_size =
                                        (c.terminal.font_size as i32 + delta).clamp(8, 32) as u32;
                                });
                            });
                        })
                    },
                    on_step_term_lh: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |delta| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                a.mutate_config(win, cx, |c| {
                                    let next =
                                        ((c.terminal.line_height + delta) * 20.0).round() / 20.0;
                                    c.terminal.line_height = next.clamp(0.8, 2.0);
                                });
                            });
                        })
                    },
                    on_step_term_weight: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |delta| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                a.mutate_config(win, cx, |c| {
                                    c.terminal.font_weight =
                                        (c.terminal.font_weight as i32 + delta).clamp(200, 700) as u32;
                                });
                            });
                        })
                    },
                    on_set_pane_gap: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |g| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                a.mutate_config(win, cx, |c| c.pane_gap = g);
                            });
                        })
                    },
                    on_toggle_voice: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move || {
                            defer_win(&acx, wh, &e, |a, win, cx| {
                                a.mutate_config(win, cx, |c| c.voice.enabled = !c.voice.enabled);
                            });
                        })
                    },
                    on_set_voice_mode: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |m| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                a.mutate_config(win, cx, |c| c.voice.mode = m);
                            });
                        })
                    },
                    on_set_voice_lang: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |l| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                a.mutate_config(win, cx, |c| c.voice.language = l);
                            });
                        })
                    },
                    on_toggle_versions: cb_app(|a, cx| {
                        a.settings_versions_open = !a.settings_versions_open;
                        if a.settings_versions_open {
                            a.version_history = load_version_history();
                        }
                        cx.notify();
                    }),
                    on_save_jsonc: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move || {
                            defer_win(&acx, wh, &e, |a, win, cx| {
                                let txt = a.jsonc_input.read(cx).text().to_string();
                                match inspect_config(&txt, a.lang) {
                                    Ok(parsed) => {
                                        let prev = a.cfg_raw.clone();
                                        if let Ok(mt) = save_config_text(&txt, Some(&prev)) {
                                            a.cfg = parsed;
                                            a.cfg_raw = txt.clone();
                                            a.last_valid_cfg_raw = txt;
                                            a.cfg_mtime = mt;
                                            a.version_history = load_version_history();
                                            a.external_cfg_error = None;
                                            a.jsonc_error = None;
                                            a.jsonc_saved_flash = true;
                                            a.recompute_theme(win, cx);
                                        }
                                    }
                                    Err(err) => {
                                        a.jsonc_error = Some(err);
                                        a.jsonc_saved_flash = false;
                                    }
                                }
                                cx.notify();
                            });
                        })
                    },
                    on_format_jsonc: cb_app(|a, cx| {
                        let txt = a.jsonc_input.read(cx).text().to_string();
                        match inspect_config(&txt, a.lang) {
                            Ok(parsed) => {
                                if let Ok(pretty) = serde_json::to_string_pretty(&parsed) {
                                    a.jsonc_error = None;
                                    a.jsonc_input.update(cx, |i, cx| {
                                        i.set_text(format!("{pretty}\n"), cx)
                                    });
                                }
                            }
                            Err(err) => a.jsonc_error = Some(err),
                        }
                        cx.notify();
                    }),
                    on_restore_defaults: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move || {
                            defer_win(&acx, wh, &e, |a, win, cx| {
                                let def = KarasConfig::default();
                                let prev = a.cfg_raw.clone();
                                if let Ok((raw, mt)) = save_config_struct(&def, Some(&prev)) {
                                    a.cfg = def;
                                    a.cfg_raw = raw.clone();
                                    a.last_valid_cfg_raw = raw.clone();
                                    a.cfg_mtime = mt;
                                    a.version_history = load_version_history();
                                    a.external_cfg_error = None;
                                    a.jsonc_error = None;
                                    a.jsonc_saved_flash = true;
                                    a.jsonc_input.update(cx, |i, cx| i.set_text(raw, cx));
                                    a.recompute_theme(win, cx);
                                    cx.notify();
                                }
                            });
                        })
                    },
                    on_restore_version: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |hist_txt| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                if let Ok(parsed) = inspect_config(&hist_txt, a.lang) {
                                    let prev = a.cfg_raw.clone();
                                    if let Ok(mt) = save_config_text(&hist_txt, Some(&prev)) {
                                        a.cfg = parsed;
                                        a.cfg_raw = hist_txt.clone();
                                        a.last_valid_cfg_raw = hist_txt.clone();
                                        a.cfg_mtime = mt;
                                        a.version_history = load_version_history();
                                        a.external_cfg_error = None;
                                        a.jsonc_error = None;
                                        a.jsonc_saved_flash = true;
                                        a.settings_versions_open = false;
                                        a.jsonc_input
                                            .update(cx, |i, cx| i.set_text(hist_txt, cx));
                                        a.recompute_theme(win, cx);
                                    }
                                }
                                cx.notify();
                            });
                        })
                    },
                };
                Some(render_settings_modal(SettingsModalProps {
                    cfg: &self.cfg,
                    theme: th,
                    lang,
                    page: self.settings_page,
                    page_seq: self.settings_page_seq,
                    page_dir: self.settings_page_dir,
                    versions_open: self.settings_versions_open,
                    jsonc_input: self.jsonc_input.clone(),
                    jsonc_error: self.jsonc_error.as_deref(),
                    jsonc_saved_flash: self.jsonc_saved_flash,
                    history: &self.version_history,
                    cb,
                }))
            }
            ActiveModal::BotEditor => {
                let on_delete = (!self.bot_is_new).then(|| {
                    let (e, acx) = (e.clone(), acx.clone());
                    let del_id = self.bot_draft.id.clone();
                    Arc::new(move || {
                        let id = del_id.clone();
                        defer_app(&acx, &e, move |a, cx| {
                            a.workspace.bots.retain(|b| b.id != id);
                            if let Ok(mt) = save_workspace(&a.workspace) {
                                a.workspace_mtime = mt;
                            }
                            if a.active_bot_id.as_deref() == Some(id.as_str()) {
                                a.active_bot_id = None;
                            }
                            a.recompute_partition();
                            a.active_modal = ActiveModal::None;
                            cx.notify();
                        });
                    }) as Arc<dyn Fn() + 'static>
                });
                Some(render_bot_editor_modal(BotEditorProps {
                    draft: &self.bot_draft,
                    is_new: self.bot_is_new,
                    name_input: self.bot_name_input.clone(),
                    prompt_input: self.bot_prompt_input.clone(),
                    theme: th,
                    lang,
                    on_close: cb_app(|a, cx| {
                        a.active_modal = ActiveModal::None;
                        cx.notify();
                    }),
                    on_pick_avatar: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move || {
                            if let Some(p) = pick_local_file(true, false).into_iter().next()
                                && let Ok(data_url) = encode_avatar_file(&p)
                            {
                                defer_app(&acx, &e, move |a, cx| {
                                    a.bot_draft.avatar = data_url;
                                    cx.notify();
                                });
                            }
                        })
                    },
                    on_clear_avatar: cb_app(|a, cx| {
                        a.bot_draft.avatar.clear();
                        cx.notify();
                    }),
                    on_set_preset: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |em| {
                            defer_app(&acx, &e, move |a, cx| {
                                a.bot_draft.image = em.clone();
                                a.bot_draft.mascot = em;
                                cx.notify();
                            });
                        })
                    },
                    on_set_color: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |col| {
                            defer_app(&acx, &e, move |a, cx| {
                                a.bot_draft.color = col;
                                cx.notify();
                            });
                        })
                    },
                    on_save: cb_app(|a, cx| {
                        let name = a.bot_name_input.read(cx).text().trim().to_string();
                        let prompt = a.bot_prompt_input.read(cx).text().trim().to_string();
                        if name.is_empty() {
                            return;
                        }
                        a.bot_draft.name = name;
                        a.bot_draft.base_prompt = prompt;
                        if let Some(existing) = a
                            .workspace
                            .bots
                            .iter_mut()
                            .find(|b| b.id == a.bot_draft.id)
                        {
                            *existing = a.bot_draft.clone();
                        } else {
                            a.workspace.bots.push(a.bot_draft.clone());
                        }
                        if let Ok(mt) = save_workspace(&a.workspace) {
                            a.workspace_mtime = mt;
                        }
                        a.recompute_partition();
                        a.active_modal = ActiveModal::None;
                        cx.notify();
                    }),
                    on_delete,
                }))
            }
            ActiveModal::NewChat => Some(render_new_chat_modal(NewChatModalProps {
                cwd_input: self.new_chat_cwd_input.clone(),
                selected_agent: &self.new_chat_agent,
                installed_agents: &self.snapshot.installed_agents,
                theme: th,
                lang,
                on_close: cb_app(|a, cx| {
                    a.active_modal = ActiveModal::None;
                    cx.notify();
                }),
                on_pick_agent: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |ag| {
                        defer_app(&acx, &e, move |a, cx| {
                            a.new_chat_agent = ag;
                            cx.notify();
                        });
                    })
                },
                on_launch: cb_app(|a, cx| {
                    let cwd = a.new_chat_cwd_input.read(cx).text().trim().to_string();
                    let ag = a.new_chat_agent.clone();
                    a.active_modal = ActiveModal::None;
                    if let Some(client) = a.herdr.clone() {
                        cx.spawn(async move |this, cx| {
                            let res = cx
                                .background_executor()
                                .spawn(async move {
                                    client.run_agent(&cwd, &ag, None, None, None)
                                })
                                .await;
                            let _ = this.update(cx, |app, cx| {
                                if let Ok(addr) = res {
                                    app.active_pane_id = Some(addr);
                                }
                                cx.notify();
                            });
                        })
                        .detach();
                    }
                    cx.notify();
                }),
            })),
            ActiveModal::CommandPalette => {
                let pq = self.palette_input.read(cx).text().to_string();
                let all_items = self.build_palette_items();
                let filtered = filter_palette_items(&all_items, &pq);
                let (e_p, a_p) = (e.clone(), acx.clone());
                Some(render_command_palette_modal(CommandPaletteProps {
                    input: self.palette_input.clone(),
                    items: &filtered,
                    selected_idx: self.palette_idx,
                    theme: th,
                    lang,
                    on_close: cb_app(|a, cx| {
                        a.active_modal = ActiveModal::None;
                        cx.notify();
                    }),
                    on_pick: Arc::new(move |act| {
                        defer_win(&a_p, wh, &e_p, move |a, win, cx| {
                            a.execute_palette_action(act, win, cx);
                        });
                    }),
                }))
            }
        };

        let lightbox_el = self.lightbox_item.as_ref().map(|item| {
            render_lightbox_modal(
                item,
                self.lightbox_zoom,
                th,
                lang,
                cb_app(|a, cx| {
                    a.lightbox_item = None;
                    a.lightbox_zoom = 1.0;
                    cx.notify();
                }),
                {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |z| {
                        defer_app(&acx, &e, move |a, cx| {
                            a.lightbox_zoom = z;
                            cx.notify();
                        });
                    })
                },
            )
        });

        let pane_gap = (self.cfg.pane_gap as f32).min(16.0);
        let ext_err_banner = self.external_cfg_error.as_ref().map(|err| {
            let (e_rb, acx_rb) = (e.clone(), acx.clone());
            let (e_ed, acx_ed) = (e.clone(), acx.clone());
            div()
                .id("ext-cfg-error-banner")
                .absolute()
                .top(gpui::px(52.0))
                .right(gpui::px(16.0))
                .max_w(gpui::px(460.0))
                .p(gpui::px(12.0))
                .rounded(gpui::px(11.0))
                .bg(th.popover)
                .border_1()
                .border_color(crate::theme::with_alpha(th.danger, 0.65))
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(gpui::px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(gpui::px(7.0))
                        .child(crate::components::svg_icon(
                            "icons/shield-alert.svg",
                            14.5,
                            th.danger,
                        ))
                        .child(
                            div()
                                .text_size(gpui::px(12.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(th.danger)
                                .child(tr(
                                    lang,
                                    "settings.jsonc validation failed (previous config kept)",
                                    "settings.jsonc 校验失败（已保留上次有效配置）",
                                )),
                        ),
                )
                .child(
                    div()
                        .px(gpui::px(8.0))
                        .py(gpui::px(5.0))
                        .rounded(gpui::px(6.0))
                        .bg(crate::theme::with_alpha(th.danger, 0.10))
                        .font_family("JetBrainsMono Nerd Font Mono")
                        .text_size(gpui::px(11.0))
                        .text_color(th.fg)
                        .child(err.clone()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(gpui::px(8.0))
                        .child(
                            div()
                                .id("ext-cfg-edit-btn")
                                .px(gpui::px(9.0))
                                .py(gpui::px(4.5))
                                .rounded(gpui::px(6.0))
                                .bg(th.muted)
                                .border_1()
                                .border_color(th.border)
                                .cursor(gpui::CursorStyle::PointingHand)
                                .text_size(gpui::px(11.5))
                                .text_color(th.fg)
                                .hover(move |s| s.bg(th.hover))
                                .on_click(move |_, _, _| {
                                    defer_app(&acx_ed, &e_ed, |a, cx| {
                                        a.open_settings(SettingsPage::Config, cx);
                                    });
                                })
                                .child(tr(lang, "Edit JSONC", "编辑 JSONC")),
                        )
                        .child(
                            div()
                                .id("ext-cfg-rollback-btn")
                                .px(gpui::px(10.0))
                                .py(gpui::px(4.5))
                                .rounded(gpui::px(6.0))
                                .bg(th.primary)
                                .cursor(gpui::CursorStyle::PointingHand)
                                .text_size(gpui::px(11.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(th.primary_fg)
                                .on_click(move |_, _, _| {
                                    defer_win(&acx_rb, wh, &e_rb, |a, win, cx| {
                                        a.rollback_external_config_error(win, cx);
                                    });
                                })
                                .child(tr(lang, "↺ Rollback", "↺ 一键回滚")),
                        ),
                )
        });

        let mut root = div()
            .id("karas-root-window")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .flex()
            .flex_row()
            .bg(if pane_gap > 0.0 {
                th.root_fill(&self.cfg)
            } else {
                canvas_bg
            })
            .text_color(th.fg)
            .on_key_down(cx.listener(Self::on_global_key_down))
            .on_modifiers_changed(cx.listener(|this, ev: &ModifiersChangedEvent, _, cx| {
                let held = ev.modifiers.platform
                    && !ev.modifiers.control
                    && !ev.modifiers.alt
                    && !ev.modifiers.shift;
                if this.cmd_held != held {
                    this.cmd_held = held;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.more_menu_open || this.sidebar_context_menu.is_some() {
                        this.more_menu_open = false;
                        this.sidebar_context_menu = None;
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                if this.resizing_sidebar {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.resizing_sidebar = false;
                        return;
                    }
                    let gap = (this.cfg.pane_gap as f32).min(16.0);
                    let new_w = ((f32::from(ev.position.x) - gap).round() as u32).clamp(210, 380);
                    if this.cfg.sidebar.width != new_w {
                        this.cfg.sidebar.width = new_w;
                        cx.notify();
                    }
                } else if this.resizing_inspector {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.resizing_inspector = false;
                        return;
                    }
                    let win_w = f32::from(window.viewport_size().width);
                    let gap = (this.cfg.pane_gap as f32).min(16.0);
                    let new_w = (win_w - gap - f32::from(ev.position.x)).clamp(260.0, 520.0);
                    if (this.inspector_width - new_w).abs() >= 1.0 {
                        this.inspector_width = new_w;
                        cx.notify();
                    }
                } else if this.resizing_split {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.resizing_split = false;
                        return;
                    }
                    let win_w = f32::from(window.viewport_size().width);
                    let gap = (this.cfg.pane_gap as f32).min(16.0);
                    let left_offset = gap
                        + if this.sidebar_open {
                            (this.cfg.sidebar.width as f32).clamp(210.0, 380.0) + gap
                        } else {
                            0.0
                        };
                    let right_offset = gap
                        + if this.inspector_open {
                            this.inspector_width.clamp(260.0, 520.0)
                        } else {
                            0.0
                        };
                    let avail = (win_w - left_offset - right_offset).max(200.0);
                    let next_ratio = ((f32::from(ev.position.x) - left_offset) / avail).clamp(0.28, 0.72);
                    if (this.split_ratio - next_ratio).abs() >= 0.004 {
                        this.split_ratio = next_ratio;
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, window, cx| {
                    if this.resizing_sidebar {
                        this.resizing_sidebar = false;
                        let w = this.cfg.sidebar.width;
                        this.mutate_config(window, cx, |c| c.sidebar.width = w);
                    }
                    this.resizing_inspector = false;
                    this.resizing_split = false;
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, window, cx| {
                    if this.resizing_sidebar {
                        this.resizing_sidebar = false;
                        let w = this.cfg.sidebar.width;
                        this.mutate_config(window, cx, |c| c.sidebar.width = w);
                    }
                    this.resizing_inspector = false;
                    this.resizing_split = false;
                }),
            );
        if !self.cfg.ui.font.trim().is_empty() {
            root = root.font_family(self.cfg.ui.font.clone());
        }
        if pane_gap > 0.0 {
            root = root.p(gpui::px(pane_gap));
        }
        let main_pane = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(canvas_bg)
            .when(pane_gap > 0.0, |d| {
                d.rounded(gpui::px(10.0))
                    .border_1()
                    .border_color(th.divider)
                    .overflow_hidden()
            })
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_row()
                    .child(main_surface)
                    .children(inspector_el),
            );

        let sb_w = (self.cfg.sidebar.width as f32).clamp(210.0, 380.0);
        let open_target: f32 = if self.sidebar_open { 1.0 } else { 0.0 };
        let styled_sb = if pane_gap > 0.0 {
            sidebar_el
                .rounded(gpui::px(10.0))
                .border_1()
                .border_color(th.divider)
                .overflow_hidden()
        } else {
            sidebar_el
        };
        let sidebar_container = div()
            .h_full()
            .flex_shrink_0()
            .overflow_hidden()
            .child(styled_sb)
            .with_spring(
                "sb-collapse-spring",
                gpui::SpringAnimation::new(HDS_SPRING)
                    .to(open_target)
                    .from(open_target)
                    .with_epsilon(0.002),
                move |el, t| {
                    let clamped = t.clamp(0.0, 1.0);
                    el.w(gpui::px(sb_w * clamped))
                        .mr(gpui::px(pane_gap * clamped))
                        .opacity(clamped.sqrt())
                },
            );

        root.child(sidebar_container)
        .child(main_pane)
        .children(ext_err_banner)
        .children(modal_el)
        .children(lightbox_el)
    }
}

/// Builds a genuine ANSI + Kitty Graphics Protocol PNG sequence for Ghostty terminal verification.
fn build_ghostty_kitty_demo_stream() -> Vec<u8> {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    let mut out = Vec::new();
    out.extend_from_slice(
        b"\x1b[1;38;2;122;162;247mkaras\x1b[0m \x1b[38;2;158;206;106m(agent/gpui-desktop)\x1b[0m $ hc status && kitty-icat karas-feather.png\r\n",
    );
    out.extend_from_slice(
        b"\x1b[38;2;115;218;202m[libghostty-vt 1.0.1]\x1b[0m Apple Metal GPU \x1b[2m|\x1b[0m Kitty Graphics Protocol \x1b[38;2;158;206;106mENABLED\x1b[0m \x1b[2m|\x1b[0m CJK \xe4\xb8\xad\xe6\x96\x87\xe5\xae\xbd\xe5\xad\x97\xe7\xac\xa6 OK\r\n\r\n",
    );

    // Embed our genuine 128x128 gradient PNG rendered directly via Kitty Graphics Protocol `a=T,f=100`!
    let mut img = image::RgbaImage::new(160, 160);
    for y in 0..160u32 {
        for x in 0..160u32 {
            let dx = x as f32 - 80.0;
            let dy = y as f32 - 80.0;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist <= 74.0 {
                let t = (x as f32 + y as f32) / 320.0;
                let r = (100.0 + 90.0 * t) as u8;
                let g = (145.0 + 75.0 * (1.0 - t)) as u8;
                let b = (245.0 - 20.0 * t) as u8;
                let ring = if (dist - 52.0).abs() < 4.5 { 255 } else { 0 };
                img.put_pixel(
                    x,
                    y,
                    image::Rgba([r.saturating_add(ring / 3), g.saturating_add(ring / 3), b, 255]),
                );
            } else {
                img.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
            }
        }
    }
    let mut png_bytes = Vec::new();
    let _ = image::DynamicImage::ImageRgba8(img)
        .write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png);
    let b64 = STANDARD.encode(&png_bytes);
    let chunks: Vec<&[u8]> = b64.as_bytes().chunks(3072).collect();
    for (idx, chunk) in chunks.iter().enumerate() {
        let more = if idx + 1 < chunks.len() { 1 } else { 0 };
        if idx == 0 {
            out.extend_from_slice(format!("\x1b_Ga=T,f=100,c=18,r=9,m={more};").as_bytes());
        } else {
            out.extend_from_slice(format!("\x1b_Gm={more};").as_bytes());
        }
        out.extend_from_slice(chunk);
        out.extend_from_slice(b"\x1b\\");
    }
    out.extend_from_slice(b"\r\n\r\n\x1b[38;2;158;206;106m\xe2\x9c\x93\x1b[0m Kitty Graphics PNG decoded via RustPngDecoder & composited on Metal.\r\n");
    out.extend_from_slice(b"\x1b[1;38;2;122;162;247m$\x1b[0m ");
    out
}

trait UiFontExt {
    fn ui_font(&self, size: u32) -> f32;
}
impl UiFontExt for KarasTheme {
    fn ui_font(&self, size: u32) -> f32 {
        (size as f32).clamp(11.0, 20.0)
    }
}

fn build_terminal_fidelity_stress_stream() -> Vec<u8> {
    let mut out = build_ghostty_kitty_demo_stream();
    out.extend_from_slice(b"\r\n\r\n");
    out.extend_from_slice(b"\x1b[1m=== 16-Color ANSI Palette & Light-Theme Contrast Audit ===\x1b[0m\r\n");
    for i in 0..8 {
        out.extend_from_slice(format!("\x1b[3{i}m ANSI-{i} \x1b[0m ").as_bytes());
    }
    out.extend_from_slice(b"\r\n");
    for i in 0..8 {
        out.extend_from_slice(format!("\x1b[9{i}m BRI-{i}  \x1b[0m ").as_bytes());
    }
    out.extend_from_slice(b"\r\n\r\n");
    out.extend_from_slice(b"WCAG Guard Test: \x1b[38;2;242;242;245m[Light-On-Paper-Trap]\x1b[0m  \x1b[38;2;22;22;26m[Dark-On-Herdr-Trap]\x1b[0m\r\n");
    out.extend_from_slice(b"Underlines: \x1b[4:1mSingle\x1b[0m  \x1b[4:2mDouble\x1b[0m  \x1b[4:3;58;2;248;113;113mCurly-Red-Error\x1b[0m  \x1b[4:4;58;2;122;162;247mDotted-Blue\x1b[0m  \x1b[4:5;58;2;245;158;11mDashed-Warn\x1b[0m\r\n");
    out.extend_from_slice("┌─────────────────────────────┬─────────────────────────────┐\r\n".as_bytes());
    out.extend_from_slice("│ 中文宽字符对齐：简体中文 OK │ 日本語テスト / Emoji 🚀 OK  │\r\n".as_bytes());
    out.extend_from_slice("└─────────────────────────────┴─────────────────────────────┘\r\n".as_bytes());
    out
}
