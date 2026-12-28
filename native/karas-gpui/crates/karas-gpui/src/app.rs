//! Root GPUI Application State (`KarasApp`) orchestrating:
//! - Live `herdr-core` Unix-socket polling & transcript JSONL tailing
//! - `~/.config/karas/settings.jsonc` & `workspace.json` hot-reload (<500ms)
//! - Sidebar, Chat View, Ghostty Terminal View, Files/Changes Inspector, and Modals
//! - Deterministic real-Metal screenshot suite mode (`--screenshot-suite <dir>`)

use std::collections::{BTreeMap, HashMap, HashSet};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use gpui::{
    App, ClipboardItem, Context, Entity, FocusHandle, Focusable, KeyDownEvent,
    ModifiersChangedEvent, MouseButton, MouseMoveEvent, MouseUpEvent, Window, div, prelude::*,
};
use karas_core::activity::{ActivityTracker, NotificationEvent};
use karas_core::config::{
    ChatConfig, KarasConfig, VersionRow, inspect_config, load_config_checked, load_state,
    load_version_history, record_version, save_config_struct, save_config_text, save_state,
    settings_path,
};
use karas_core::core_setup;
use karas_core::herdr::{AgentStart, HerdrClient, HerdrPane, HerdrSnapshot};
use karas_core::i18n::{Lang, detect_lang, resolve_lang, tr};
use karas_core::models::{
    AgentLaunch, compact_command, effort_switch_command, load_agent_models_cached,
    model_switch_command, refresh_agent_models,
};
use karas_core::openui::{OpenUiNode, build_openui_submit_payload};
use karas_core::prompt::{PendingPrompt, parse_screen_prompt};
use karas_core::transcript::{
    AgentSettings, ChatItem, ChatItemKind, TodoItem, ToolCall, TranscriptSnapshot,
    TranscriptStore,
};
use karas_core::workspace::{
    BOT_COLORS, BOT_MASCOTS, BotPartition, KarasBot, KarasProfileSession, KarasWorkspaceFile,
    arrange_workspaces, encode_avatar_file, load_workspace, partition_bot_panes, update_workspace,
    workspace_path,
};

pub mod core_host;
#[cfg(test)]
mod e2e;
mod feed;
mod topics;

use core_host::{CoreHost, CoreJob};
use feed::{Feed, FeedSlot, SidePending};
use topics::{TopicsState, bot_key, draft_key};

use crate::mark::Key;
use crate::chat_selection::{clear_selection, selected_text};
use crate::browser::BrowserPane;
use crate::chat_view::{
    ActiveSurface, ChatBodyCallbacks, ChatBodyProps, ChatHeaderProps, OpenState, PendingAttachment,
    chat_find_match_scroll_index, header_icon_btn, render_chat_body, render_chat_header, resolve_open,
    todos_key,
};
use crate::column::ColumnDrag;
use crate::components::{InputEvent, KarasTextInput};
use crate::composer_extras::{
    ComposerDraft, ComposerMemory, QueuedPrompt, extract_at_mention_query, matching_slash_commands,
    matching_workspace_files,
};
use crate::markdown::openui_cards;
use crate::openui_view::{OpenUiRenderProps, render_card_dock, render_openui_block};
use crate::dictation::{self, DictationEvent};
use crate::files_panel::{
    FilesPanelCallbacks, FilesPanelProps, InspectorRequest, InspectorSnapshot, InspectorTab,
    change_key, load_diff, load_inspector_snapshot, render_files_panel, touched_files,
};
use crate::macos_chrome::{
    open_external_path, post_desktop_notification, set_dock_badge,
};
use crate::side_chat::{SIDE_CHAT_W, quote_block};
use crate::motion::{LEAVE, REVEAL_CLOSE, leaving, tooltip_view, with_fold};
use crate::rich_media::{LightboxItem, mermaid_to_svg, rasterize_svg_cached, render_lightbox_modal};
use crate::settings_modal::{
    BotEditorProps, CloseSessionProps, CommandPaletteProps, NewChatModalProps, PaletteAction,
    PaletteItem, SettingsModalCallbacks, SettingsModalProps, SettingsPage, filter_palette_items,
    launchable_agents, render_bot_editor_modal, render_close_session_modal,
    render_command_palette_modal, render_new_chat_modal, render_settings_modal,
};
use crate::sidebar::{
    SidebarCallbacks, SidebarViewData, ordered_quick_jump_panes, pane_needs_attention,
    pane_is_working, render_sidebar, sidebar_icon_btn,
};
use crate::terminal_view::{GhosttyTerminalView, quote_path};
use crate::theme::KarasTheme;

gpui::actions!(karas, [Quit]);

const DRAFTS_FILE: &str = "drafts.json";
const MAX_ATTACHMENTS: usize = 6;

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
    NewTopic,
    CommandPalette,
    CloseSession,
}

/// Dictating into the composer. The session is there once access has been granted.
struct DictationRun {
    session: Option<dictation::Session>,
    _listen: gpui::Task<()>,
    /// Ends it when no last result comes after listening stopped.
    _give_up: Option<gpui::Task<()>>,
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

    transcripts: Arc<TranscriptStore>,
    feed: Feed,
    side_feed: Feed,
    /// Conversations shown recently, by pane id, so switching back is instant.
    feed_cache: HashMap<String, Feed>,
    feed_seq: u64,
    sidebar_active_row: Rc<Cell<Option<(gpui::Pixels, gpui::Pixels)>>>,
    sidebar_active_chip: Rc<Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    chat_scroll_handle: gpui::ScrollHandle,
    sidebar_scroll_handle: gpui::ScrollHandle,
    model_list_scroll: gpui::ScrollHandle,
    cached_git_branch: (String, String),
    chat_pinned_bottom: bool,
    /// Until then the pinned chat is kept at its end on every frame, and longer while it grows.
    chat_follow_until: Rc<Cell<Option<Instant>>>,
    /// How far it could be scrolled when it was last drawn.
    chat_end: gpui::Pixels,
    chat_visible_limit: usize,
    pending_prompt: Option<PendingPrompt>,
    model_cache: HashMap<String, AgentLaunch>,
    refreshed_agents: HashSet<String>,
    activity: ActivityTracker,
    composer_mem: ComposerMemory,
    /// The drafts as they are on disk.
    saved_drafts: HashMap<String, ComposerDraft>,
    sidebar_open: bool,
    search_open: bool,
    sidebar_context_menu: Option<(String, f32, f32)>,
    /// The session the close confirmation is about.
    closing_pane: Option<HerdrPane>,
    cmd_held: bool,
    resizing_sidebar: bool,
    resizing_split: bool,
    resizing_inspector: bool,
    column_drag: Option<ColumnDrag>,
    /// How wide the conversation's column was when it was last drawn.
    chat_column: Rc<Cell<f32>>,
    split_ratio: f32,
    inspector_width: f32,
    working_since: HashMap<String, Instant>,
    selected_workspace: Option<String>,
    bots_collapsed: bool,
    expanded_bots: HashSet<String>,
    open_state: OpenState,
    nav_back: Vec<String>,
    nav_fwd: Vec<String>,
    slash_idx: usize,
    file_mention_idx: usize,
    chat_find_open: bool,
    chat_find_idx: usize,
    palette_idx: usize,
    copied_msg_id: Option<String>,
    queued_prompts: HashMap<String, Vec<QueuedPrompt>>,
    /// Messages on their way into a transcript, by pane id.
    sent: HashMap<String, feed::Sent>,
    inspector_open: bool,
    inspector_tab: InspectorTab,
    inspector_expanded_dirs: HashSet<PathBuf>,
    inspector_snap: InspectorSnapshot,
    inspector_seq: u64,
    /// The conversation went on since the panel was read.
    inspector_stale: bool,
    inspector_loaded_at: Option<Instant>,
    /// Changes whose diff was unfolded, by path.
    inspector_diffs_open: OpenState,
    /// Shown in place of the file tree.
    inspector_file: Option<PathBuf>,
    browser: Option<Entity<BrowserPane>>,

    side_open: bool,
    /// Side chats of live sessions, kept out of `snapshot`.
    side_panes: Vec<HerdrPane>,
    /// Side chats told to end that herdr may still list for a moment.
    side_ended: HashSet<String>,
    /// Snippets waiting to go with the next side question, by main pane id.
    side_quotes: HashMap<String, Vec<String>>,
    side_pending: HashMap<String, SidePending>,
    side_scroll: gpui::ScrollHandle,
    openui_form_state: HashMap<String, BTreeMap<String, serde_json::Value>>,
    submitted_openui: HashSet<String>,

    model_menu_open: bool,
    effort_menu_open: bool,
    attachments: Vec<PendingAttachment>,
    status_banner: Option<String>,
    active_modal: ActiveModal,
    /// What the last frame showed, to notice when it goes.
    modal_shown: ActiveModal,
    /// The modal fading out, and the timer that ends it.
    modal_leaving: Option<(ActiveModal, gpui::Task<()>)>,
    /// The open session, if the last frame showed it working.
    working_shown: Option<String>,
    working_leaving: Option<gpui::Task<()>>,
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
    /// The new session picker: the folder it starts in and the highlighted agent.
    new_chat_cwd: String,
    new_chat_sel: usize,
    /// The session just started. A snapshot without it was asked for before.
    launched: Option<(String, Instant)>,
    /// First messages of bots whose session is being started, by bot.
    starting_bots: HashMap<String, String>,
    /// The model and effort picked for a bot that has no session yet.
    start_model: String,
    start_effort: String,
    /// Messages whose cards were closed above the terminal.
    closed_cards: HashSet<String>,
    dictation: Option<DictationRun>,

    // Child entities
    terminal_view: Entity<GhosttyTerminalView>,
    composer_input: Entity<KarasTextInput>,
    search_input: Entity<KarasTextInput>,
    chat_find_input: Entity<KarasTextInput>,
    palette_input: Entity<KarasTextInput>,
    model_search_input: Entity<KarasTextInput>,
    jsonc_input: Entity<KarasTextInput>,
    font_search_input: Entity<KarasTextInput>,
    /// Installed font families, listed when the font picker is first opened.
    fonts: Rc<[String]>,
    bot_name_input: Entity<KarasTextInput>,
    bot_prompt_input: Entity<KarasTextInput>,
    side_input: Entity<KarasTextInput>,
    topics: TopicsState,
    core: CoreHost,
    demo_rich: bool,
    _bg_tasks: Vec<gpui::Task<()>>,
}

impl KarasApp {
    pub fn new(opts: LaunchOptions, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (cfg_res, cfg_raw, cfg_mtime) = load_config_checked(detect_lang());
        let (cfg, external_cfg_error) = match cfg_res {
            Ok(c) => (c, None),
            Err(err) => (KarasConfig::default(), Some(err)),
        };
        let lang = resolve_lang(&cfg.language);
        let last_valid_cfg_raw = if external_cfg_error.is_none() {
            cfg_raw.clone()
        } else {
            serde_json::to_string_pretty(&cfg).unwrap_or_else(|_| "{}\n".to_string())
        };
        let theme = KarasTheme::resolve(&cfg, window.appearance());
        window.set_background_appearance(KarasTheme::window_background_appearance(&cfg));
        let version_history = load_version_history();
        let (workspace, workspace_mtime) = load_workspace().unwrap_or_default();
        let herdr = HerdrClient::connect_default();
        let mut snapshot = herdr
            .as_ref()
            .and_then(|c| c.fetch_snapshot().ok())
            .unwrap_or_default();
        arrange_workspaces(&mut snapshot, &workspace.workspaces);

        let live_pairs: Vec<(String, String)> = snapshot
            .panes
            .iter()
            .map(|p| (p.id.clone(), p.address.clone()))
            .collect();
        let partition = partition_bot_panes(&workspace, &live_pairs);
        let active_pane_id = snapshot.panes.first().map(|p| p.id.clone());

        let terminal_view = cx.new(|cx| GhosttyTerminalView::new(herdr.clone(), &cfg, theme, cx));

        let composer_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, "", true, true);
            inp.font_size = theme.ui_font(cfg.ui.font_size);
            inp.apply_theme(&theme);
            inp
        });
        let side_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, "", true, true);
            inp.font_size = theme.ui_font(cfg.ui.font_size) - 0.5;
            inp.apply_theme(&theme);
            inp
        });
        let topic_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, "", true, true);
            inp.font_size = theme.ui_font(cfg.ui.font_size);
            inp.apply_theme(&theme);
            inp
        });
        let topic_title_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, "", false, true);
            inp.font_size = theme.ui_font(cfg.ui.font_size);
            inp.apply_theme(&theme);
            inp
        });
        let search_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, "", false, false);
            inp.font_size = 12.0;
            inp.apply_theme(&theme);
            inp
        });
        let model_search_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, "", false, false);
            inp.font_size = 12.0;
            inp.apply_theme(&theme);
            inp
        });
        let font_search_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, "", false, false);
            inp.font_size = 12.5;
            inp.apply_theme(&theme);
            inp
        });
        let jsonc_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, "{}", true, false);
            inp.monospace = true;
            inp.syntax = Some("json");
            inp.max_visible_lines = None;
            inp.font_size = 12.0;
            inp.apply_theme(&theme);
            inp
        });
        let bot_name_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, "", false, true);
            inp.font_size = 13.0;
            inp.apply_theme(&theme);
            inp
        });
        let bot_prompt_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, "", true, false);
            inp.font_size = 12.5;
            inp.apply_theme(&theme);
            inp
        });
        let chat_find_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, "", false, true);
            inp.font_size = 12.0;
            inp.apply_theme(&theme);
            inp
        });
        let palette_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, "", false, true);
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
        cx.subscribe(&font_search_input, |_, _, ev, cx| {
            if matches!(ev, InputEvent::Changed(_)) {
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&side_input, |this, _, ev, cx| match ev {
            InputEvent::Changed(_) => cx.notify(),
            InputEvent::Submitted(_) => this.send_side_chat(cx),
            _ => {}
        })
        .detach();
        cx.subscribe(&topic_input, |this, _, ev, cx| match ev {
            InputEvent::Changed(_) => {
                this.topics.mention_idx = 0;
                cx.notify();
            }
            InputEvent::Submitted(_) => this.submit_topic(false, cx),
            InputEvent::HistoryPrev => {
                this.topics.mention_idx = this.topics.mention_idx.saturating_sub(1);
                cx.notify();
            }
            InputEvent::HistoryNext => {
                this.topics.mention_idx += 1;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        let wh = window.window_handle();
        cx.subscribe(&topic_title_input, move |this, _, ev, cx| match ev {
            InputEvent::Submitted(_) => this.create_topic(wh, cx),
            _ => cx.notify(),
        })
        .detach();
        cx.subscribe(&bot_name_input, |this, _, ev, cx| match ev {
            InputEvent::Submitted(_) => this.save_bot(cx),
            _ => cx.notify(),
        })
        .detach();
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
            transcripts: Arc::default(),
            feed: Feed::default(),
            side_feed: Feed::default(),
            feed_cache: HashMap::new(),
            feed_seq: 0,
            sidebar_active_row: Rc::default(),
            sidebar_active_chip: Rc::default(),
            chat_scroll_handle: gpui::ScrollHandle::new(),
            sidebar_scroll_handle: gpui::ScrollHandle::new(),
            model_list_scroll: gpui::ScrollHandle::new(),
            cached_git_branch: (String::new(), String::new()),
            chat_pinned_bottom: true,
            chat_follow_until: Rc::default(),
            chat_end: gpui::Pixels::ZERO,
            chat_visible_limit: 80,
            pending_prompt: None,
            model_cache: HashMap::new(),
            refreshed_agents: HashSet::new(),
            activity: ActivityTracker::load(),
            composer_mem: ComposerMemory::default(),
            saved_drafts: HashMap::new(),
            sidebar_open: true,
            search_open: false,
            sidebar_context_menu: None,
            closing_pane: None,
            cmd_held: false,
            resizing_sidebar: false,
            resizing_split: false,
            resizing_inspector: false,
            column_drag: None,
            chat_column: Rc::default(),
            split_ratio: 0.54,
            inspector_width: 400.0,
            working_since: HashMap::new(),
            selected_workspace: None,
            bots_collapsed: false,
            expanded_bots: HashSet::new(),
            open_state: OpenState::new(),
            nav_back: Vec::new(),
            nav_fwd: Vec::new(),
            slash_idx: 0,
            file_mention_idx: 0,
            chat_find_open: false,
            chat_find_idx: 0,
            palette_idx: 0,
            copied_msg_id: None,
            queued_prompts: HashMap::new(),
            sent: HashMap::new(),
            inspector_open: false,
            inspector_tab: InspectorTab::Changes,
            inspector_expanded_dirs: HashSet::new(),
            inspector_snap: InspectorSnapshot::default(),
            inspector_seq: 0,
            inspector_stale: false,
            inspector_loaded_at: None,
            inspector_diffs_open: OpenState::new(),
            inspector_file: None,
            browser: None,
            side_open: false,
            side_panes: Vec::new(),
            side_ended: HashSet::new(),
            side_quotes: HashMap::new(),
            side_pending: HashMap::new(),
            side_scroll: gpui::ScrollHandle::new(),
            openui_form_state: HashMap::new(),
            submitted_openui: HashSet::new(),
            model_menu_open: false,
            effort_menu_open: false,
            attachments: Vec::new(),
            status_banner: None,
            active_modal: ActiveModal::None,
            modal_shown: ActiveModal::None,
            modal_leaving: None,
            working_shown: None,
            working_leaving: None,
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
            new_chat_cwd: String::new(),
            new_chat_sel: 0,
            launched: None,
            starting_bots: HashMap::new(),
            start_model: String::new(),
            start_effort: String::new(),
            closed_cards: HashSet::new(),
            dictation: None,
            terminal_view,
            core: CoreHost::default(),
            composer_input,
            search_input,
            chat_find_input,
            palette_input,
            model_search_input,
            jsonc_input,
            font_search_input,
            fonts: Rc::from([]),
            bot_name_input,
            bot_prompt_input,
            side_input,
            topics: TopicsState::new(topic_input, topic_title_input),
            demo_rich: opts.demo_rich,
            _bg_tasks: Vec::new(),
        };

        if app.demo_rich {
            app.seed_rich_demo_state();
        } else {
            app.refresh_feed(FeedSlot::Main, cx);
        }
        app.ensure_active_models_loaded(cx);
        app.refresh_inspector(cx);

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
            app.saved_drafts = load_state(DRAFTS_FILE);
            app.composer_mem = ComposerMemory::with_drafts(app.saved_drafts.clone());
            let drafts_task = cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(500)).await;
                    if this.update(cx, |app, cx| app.persist_drafts(cx)).is_err() {
                        break;
                    }
                }
            });
            app._bg_tasks.push(drafts_task);
            cx.on_app_quit(|app, cx| {
                app.persist_drafts(cx);
                async {}
            })
            .detach();

            let topics_task = cx.spawn(async move |this, cx| {
                loop {
                    if this.update(cx, |app, cx| app.poll_topics(cx)).is_err() {
                        break;
                    }
                    cx.background_executor().timer(Duration::from_millis(800)).await;
                }
            });
            app._bg_tasks.push(topics_task);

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
                    let (client_opt, active_id, transcripts, known) = this
                        .read_with(cx, |app, _| {
                            (
                                app.herdr.clone(),
                                app.active_pane_id.clone(),
                                Some(app.transcripts.clone()),
                                app.core.installed == Some(true),
                            )
                        })
                        .unwrap_or((None, None, None, true));
                    let fetched = cx
                        .background_executor()
                        .spawn(async move {
                            let mut client = client_opt;
                            let mut snap = client.as_ref().and_then(|c| c.fetch_snapshot().ok());
                            let mut reconnected = None;
                            // herdr restarted or moved its socket: look for it again.
                            if snap.is_none() {
                                client = HerdrClient::connect_default();
                                snap = client.as_ref().and_then(|c| c.fetch_snapshot().ok());
                                reconnected = client.clone().filter(|_| snap.is_some());
                            }
                            if let (Some(s), Some(t)) = (&mut snap, &transcripts) {
                                t.mark_failed_panes(&mut s.panes);
                            }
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
                            let installed =
                                (snap.is_none() && !known).then(|| core_setup::find().is_some());
                            (reconnected, snap, prompt, installed)
                        })
                        .await;
                    let res = this.update(cx, |app, cx| {
                        let (reconnected, snap, prompt, installed) = fetched;
                        if let Some(client) = reconnected {
                            app.use_core(client, cx);
                        }
                        if let Some(snap) = snap {
                            app.apply_herdr_snapshot(snap, cx);
                        } else if !app.demo_rich {
                            app.snapshot.online = false;
                        }
                        app.core_polled(installed, cx);
                        if !app.demo_rich {
                            app.pending_prompt = prompt;
                            app.refresh_feed(FeedSlot::Main, cx);
                            app.refresh_feed(FeedSlot::Side, cx);
                            app.refresh_stale_inspector(cx);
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
                    app.refresh_inspector(cx);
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

                // Drag from the first paragraph down into the table, as a person would.
                let _ = this.update_in(cx, |app, window, cx| {
                    app.cfg.appearance = "dark".to_string();
                    app.cfg.theme = "herdr".to_string();
                    app.recompute_theme(window, cx);
                    app.seed_math_answer();
                    cx.notify();
                });
                wait_frame(500).await;
                #[cfg(feature = "screenshot-capture")]
                {
                    let shot = |name: &str, cx: &mut gpui::AsyncWindowContext| {
                        if let Ok(Ok(img)) = cx.update(|window, cx| {
                            window.refresh();
                            let _ = window.draw(cx);
                            window.render_to_image()
                        }) {
                            let _ = img.save(out_dir.join(name));
                        }
                    };
                    let mouse = |event: gpui::PlatformInput, cx: &mut gpui::AsyncWindowContext| {
                        let _ = cx.update(|window, cx| {
                            let _ = window.draw(cx);
                            window.dispatch_event(event, cx);
                        });
                    };
                    let at = |x: f32, y: f32| gpui::point(gpui::px(x), gpui::px(y));
                    let drag_to = |x: f32, y: f32, pressed_button| {
                        gpui::PlatformInput::MouseMove(MouseMoveEvent {
                            position: at(x, y),
                            pressed_button,
                            modifiers: Default::default(),
                        })
                    };
                    shot("math-answer.png", cx);

                    mouse(drag_to(551.0, 200.0, None), cx);
                    mouse(
                        gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                            button: MouseButton::Left,
                            position: at(551.0, 200.0),
                            click_count: 1,
                            ..Default::default()
                        }),
                        cx,
                    );
                    mouse(drag_to(560.0, 280.0, Some(MouseButton::Left)), cx);
                    mouse(drag_to(505.0, 345.0, Some(MouseButton::Left)), cx);
                    mouse(
                        gpui::PlatformInput::MouseUp(MouseUpEvent {
                            button: MouseButton::Left,
                            position: at(505.0, 345.0),
                            click_count: 1,
                            ..Default::default()
                        }),
                        cx,
                    );
                    eprintln!("[rich-media] selected: {:?}", selected_text());
                    wait_frame(300).await;
                    shot("selection.png", cx);

                    let _ = this.update_in(cx, |app, window, cx| {
                        app.open_side_chat(selected_text(), window, cx);
                        app.side_feed.snapshot = app.feed.snapshot.clone();
                    });
                    wait_frame(600).await;
                    // Over the title of the first sidebar row, well left of its actions.
                    mouse(drag_to(119.0, 207.0, None), cx);
                    wait_frame(100).await;
                    shot("side-chat.png", cx);
                    let _ = this.update_in(cx, |app, window, cx| {
                        app.toggle_side_chat(window, cx);
                    });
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
                        ..Default::default()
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
                    app.refresh_inspector(cx);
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
                        ..Default::default()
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

                // 3. Split View in Light Mode
                let _ = this.update_in(cx, |app, window, cx| {
                    app.composer_input.update(cx, |inp, cx| inp.clear(cx));
                    app.attachments.clear();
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
                        ..Default::default()
                    };
                    app.recompute_partition();
                    app.active_pane_id = Some("t6".to_string());
                    app.feed.snapshot.items = vec![
                        ChatItem {
                            id: "qa-u1".to_string(),
                            time: "10:01".to_string(),
                            kind: ChatItemKind::User {
                                text: "[Image #1, 1568x1109]\n验证真实 OMP blob:sha256 图片渲染与红绿灯 0px 像素对齐。".to_string(),
                                images: vec![
                                    "blob:sha256:96e8fd6684d7e794a8be833b3939d9c534d8938e055e88badae10348f7eeb7cd".to_string(),
                                    "blob:sha256:8e1c44901829040096a22c2905a8d0e18ba2c9a6e08b850b25b6b62aaeebb713".to_string(),
                                ],
                                sender: None,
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
                    app.feed.snapshot.total_items = 2;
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
        app.apply_language(cx);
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
        self.feed.snapshot.items = vec![ChatItem {
            id: "rich-media-1".to_string(),
            time: "15:10".to_string(),
            kind: ChatItemKind::Assistant {
                text: md.to_string(),
            },
        }];
        self.feed.snapshot.total_items = 1;
    }

    /// A CJK-heavy math answer: matrices, `<br>` in cells, bold beside quotes, reasoning.
    fn seed_math_answer(&mut self) {
        self.seed_rich_demo_state();
        let reasoning = "**Formulating the LSA explanation**\n\nBreaking down `SVD` with $U_k \\Sigma_k V_k^T$ for the user.";
        let answer = "只保留前 $k$ 个最大的奇异值，把几万个词维压缩到 $k$ 个**“潜在语义主题维度”**（比如只留 2 个）：\n\n| 类型 | 长啥样？ |\n| --- | --- |\n| 静态词向量<br>（Word2Vec / GloVe） | `[0.82, -0.15, …]` |\n| 动态词向量<br>（ELMo / BERT） | 同样稠密，但没有固定死表 |\n\n1. $U_k$（$4 \\times 2$）每一行是 1 个词的坐标：\n\n$$\nU_k = \\begin{bmatrix} 0.63 & 0.02 \\\\ 0.72 & 0.00 \\\\ 0.01 & 0.99 \\end{bmatrix} \\begin{array}{l} \\leftarrow \\text{电脑} \\\\ \\leftarrow \\text{性能} \\\\ \\leftarrow \\text{苹果} \\end{array}\n$$\n\n砍掉排在后面很小的 $\\sigma_{k+1}, \\dots$ 就是去噪降维。";
        let item = |id: &str, kind| ChatItem {
            id: id.to_string(),
            time: "04:22".to_string(),
            kind,
        };
        self.feed.snapshot.items = vec![
            item(
                "math-q",
                ChatItemKind::User {
                    text: "3 个矩阵分别长啥样？".to_string(),
                    images: Vec::new(),
                    sender: None,
                },
            ),
            item(
                "math-think",
                ChatItemKind::Thinking {
                    text: reasoning.to_string(),
                },
            ),
            item(
                "math-a",
                ChatItemKind::Assistant {
                    text: answer.to_string(),
                },
            ),
        ];
        self.feed.snapshot.total_items = 3;
        self.feed.snapshot.todos.clear();
        self.open_state
            .insert("grp-math-think".to_string(), (true, Instant::now()));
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
                        sender: None,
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
                        ..Default::default()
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
        self.feed.snapshot.items = items;
        self.feed.snapshot.total_items = total;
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
                        ..Default::default()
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
                        ..Default::default()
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
                        ..Default::default()
                    },
                ],
                installed_agents: vec![
                    "omp".to_string(),
                    "claude".to_string(),
                    "codex".to_string(),
                    "pi".to_string(),
                ],
                ..Default::default()
            };
            self.active_pane_id = Some("t1".to_string());
        }
        if self.workspace.bots.is_empty() {
            self.workspace.bots.push(KarasBot {
                id: "bot-demo-1".to_string(),
                name: "Karas Architect".to_string(),
                base_prompt: "Native Rust GPUI + libghostty-vt systems architect.".to_string(),
                mascot: "E1".to_string(),
                color: BOT_COLORS[0].to_string(),
                ..Default::default()
            });
            self.workspace.bots.push(KarasBot {
                id: "bot-demo-2".to_string(),
                name: "QA Reviewer".to_string(),
                base_prompt: "Multi-model visual & latency QA verifier.".to_string(),
                mascot: "J1".to_string(),
                color: BOT_COLORS[6].to_string(),
                ..Default::default()
            });
        }
        self.feed.snapshot = TranscriptSnapshot {
            session_id: "demo-omp-1".to_string(),
            file_path: None,
            items: vec![
                ChatItem {
                    id: "m1".to_string(),
                    time: "14:02".to_string(),
                    kind: ChatItemKind::User {
                        text: "把 Karas 桌面端重构为纯 Rust + GPUI + libghostty-vt，直连本机 herdr-core 并验证 Kitty Graphics 内联图片。".to_string(),
                        images: vec![],
                        sender: None,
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
                        ..Default::default()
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
                        ..Default::default()
                    }),
                },
                ChatItem {
                    id: "m5".to_string(),
                    time: "14:03".to_string(),
                    kind: ChatItemKind::Assistant {
                        text: "## 纯 Rust GPUI + Ghostty-VT 原生架构已就绪\n\n直接基于 **GPUI 0.3.0 Metal** 与 **`libghostty-vt 1.0.1`** 实现：\n\n| 指标 | MyGo/WebView | Rust GPUI + Ghostty-VT |\n| --- | --- | --- |\n| 终端引擎 | 静态快照 | 真 `libghostty-vt` + Kitty Graphics |\n| 代码体量 | 144 万行 | 纯净 Rust 双 Crate |\n| 渲染后端 | WKWebView | 原生 Apple Metal 120fps |\n\n```rust\nlet mut terminal = Terminal::new(TerminalOptions { cols: 120, rows: 36, ..Default::default() })?;\nterminal.set_kitty_image_storage_limit(64 * 1024 * 1024)?;\n```\n\n```openui\nroot = Card([hdr, stats, form])\nhdr = Header(\"发布前验收确认\", \"请选择本轮验证的目标材质与主题预设\")\nstats = Row([m1, m2])\nm1 = Metric(\"核心单测\", \"36 / 36\", \"0.05s\")\nm2 = Metric(\"渲染后端\", \"Metal GPU\", \"120fps\")\nform = Form(\"release_check\", [mat, btn])\nmat = Radio(\"material\", \"窗口材质\", [\"frosted\", \"glass\", \"none\"])\nbtn = Button(\"确认并保存设置\", \"primary\")\n```".to_string(),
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

    /// The cards of the agent's last message that still wait for the user.
    fn docked_cards(&self) -> Option<(&str, Vec<(usize, OpenUiNode)>)> {
        for item in self.feed.snapshot.items.iter().rev() {
            match &item.kind {
                ChatItemKind::User { .. } => return None,
                ChatItemKind::Assistant { text } if text.contains("openui") => {
                    let mut cards = openui_cards(text);
                    cards.retain(|(line, _)| {
                        !self.submitted_openui.contains(&format!("{}:{line}", item.id))
                    });
                    let shown = !cards.is_empty() && !self.closed_cards.contains(&item.id);
                    return shown.then_some((item.id.as_str(), cards));
                }
                _ => {}
            }
        }
        None
    }

    fn active_pane(&self) -> Option<&HerdrPane> {
        let id = self.active_pane_id.as_deref()?;
        self.snapshot.panes.iter().find(|p| p.id == id)
    }

    /// Stands in for the session of the open bot until its first message starts one.
    fn bot_pane(&self) -> Option<HerdrPane> {
        let id = self.active_bot_id.as_ref().filter(|_| self.active_pane_id.is_none())?;
        Some(HerdrPane {
            id: bot_key(id),
            agent: "omp".to_string(),
            cwd: self.start_folder(),
            ..Default::default()
        })
    }

    /// Where a session starts that isn't given a folder.
    fn start_folder(&self) -> String {
        let first = self.snapshot.panes.first().map(|p| p.cwd.clone());
        first.unwrap_or_else(|| {
            dirs::home_dir().map_or_else(|| "/".to_string(), |p| p.to_string_lossy().into_owned())
        })
    }

    /// What is being written belongs to this session, or to this bot if it has none yet.
    fn composer_key(&self) -> Option<String> {
        let bot = || self.active_bot_id.as_deref().map(bot_key);
        self.active_pane_id.clone().or_else(bot)
    }

    /// Notices what the last frame showed and this one doesn't, and keeps it for its way out.
    fn track_leaving(&mut self, cx: &mut Context<Self>) {
        let end_after = |wait: Duration, end: fn(&mut Self), cx: &mut Context<Self>| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |app, cx| {
                    end(app);
                    cx.notify();
                });
            })
        };
        if self.active_modal != self.modal_shown {
            let left = std::mem::replace(&mut self.modal_shown, self.active_modal);
            self.modal_leaving = (self.active_modal == ActiveModal::None)
                .then(|| (left, end_after(LEAVE, |a| a.modal_leaving = None, cx)));
        }
        let working = self
            .active_pane()
            .filter(|p| p.status == "working" || p.status == "running")
            .map(|p| p.id.clone());
        if working != self.working_shown {
            let left = std::mem::replace(&mut self.working_shown, working);
            self.working_leaving = (left.is_some()
                && self.working_shown.is_none()
                && left == self.active_pane_id)
                .then(|| end_after(REVEAL_CLOSE, |a| a.working_leaving = None, cx));
        }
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
        let mut launch = self
            .model_cache
            .get(agent)
            .cloned()
            .unwrap_or_else(|| load_agent_models_cached(agent, ""));
        if self.active_pane_id.is_none() {
            if !self.start_model.is_empty() {
                launch.current_model = self.start_model.clone();
            }
            if !self.start_effort.is_empty() {
                launch.current_effort = self.start_effort.clone();
            }
        }
        launch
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
        match page {
            SettingsPage::Config => {
                let raw = self.cfg_raw.clone();
                self.jsonc_input.update(cx, |i, cx| i.set_text(raw, cx));
            }
            SettingsPage::Font(_) => {
                if self.fonts.is_empty() {
                    self.fonts = cx
                        .text_system()
                        .all_font_names()
                        .into_iter()
                        .filter(|n| !n.starts_with('.'))
                        .collect();
                }
                self.font_search_input.update(cx, |i, cx| i.clear(cx));
            }
            _ => {}
        }
        cx.notify();
    }

    /// Takes the interface language from the settings, for what doesn't get it at every render.
    fn apply_language(&mut self, cx: &mut Context<Self>) {
        let lang = resolve_lang(&self.cfg.language);
        self.lang = lang;
        for (input, text) in [
            (&self.composer_input, tr(lang, "Ask anything…", "输入消息…")),
            (&self.side_input, tr(lang, "Ask on the side…", "在旁边问一句…")),
            (
                &self.topics.input,
                tr(lang, "Message everyone, @ calls a member…", "说点什么，@ 可以叫某个成员…"),
            ),
            (&self.topics.title, tr(lang, "e.g. Release 0.4", "比如：0.4 发版")),
            (&self.search_input, tr(lang, "Filter chats…", "筛选会话…")),
            (&self.model_search_input, tr(lang, "Search models…", "搜索模型…")),
            (&self.font_search_input, tr(lang, "Search fonts…", "搜索字体…")),
            (&self.bot_name_input, tr(lang, "Bot name", "机器人名称")),
            (
                &self.bot_prompt_input,
                tr(lang, "Optional default instructions…", "可选默认指令…"),
            ),
            (&self.chat_find_input, tr(lang, "Find in conversation…", "在会话中查找…")),
            (
                &self.palette_input,
                tr(
                    lang,
                    "Jump to session, bot, theme, or action…",
                    "快速跳转会话、机器人、主题或命令…",
                ),
            ),
        ] {
            input.update(cx, |i, _| i.placeholder = text.into());
        }
        let quit = tr(lang, "Quit Karas", "退出 Karas");
        let menu = gpui::Menu::new(karas_core::APP_NAME);
        cx.set_menus([menu.items([gpui::MenuItem::action(quit, Quit)])]);
    }

    fn recompute_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_language(cx);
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
        self.side_input.update(cx, |i, _| {
            i.font_size = ui_f - 0.5;
            i.apply_theme(&th);
        });
        for input in [&self.topics.input, &self.topics.title] {
            input.update(cx, |i, _| {
                i.font_size = ui_f;
                i.apply_theme(&th);
            });
        }
        if let Some(browser) = &self.browser {
            let lang = self.lang;
            browser.update(cx, |b, cx| b.apply_theme(th, lang, cx));
        }
        // Code in the panel is coloured for the theme it was read under.
        self.inspector_stale = true;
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
            match load_workspace() {
                Ok((wf, mtime)) => self.take_workspace(wf, mtime),
                Err(err) => {
                    // What was read last stays until the file is fixed.
                    self.workspace_mtime = Some(mt);
                    self.flash_banner(format!("{err:#}"), cx);
                }
            }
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
        // Members' sessions are listed with their topic, not among the chats.
        let in_topics: Vec<String> = self
            .snapshot
            .panes
            .iter()
            .filter(|p| self.is_topic_session(p))
            .map(|p| p.id.clone())
            .collect();
        self.partition.owned_panes.extend(in_topics);
    }

    fn take_workspace(&mut self, wf: KarasWorkspaceFile, mtime: Option<SystemTime>) {
        self.workspace = wf;
        self.workspace_mtime = mtime;
        self.arrange_sessions();
        self.recompute_partition();
    }

    /// Changes `workspace.json`; `false` if that failed, which it says.
    fn change_workspace(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut KarasWorkspaceFile),
    ) -> bool {
        let changed = update_workspace(|wf| {
            change(wf);
            Ok(())
        });
        match changed {
            Ok((wf, mtime, ())) => {
                self.take_workspace(wf, mtime);
                true
            }
            Err(err) => {
                self.flash_banner(format!("{err:#}"), cx);
                false
            }
        }
    }

    fn arrange_sessions(&mut self) {
        arrange_workspaces(&mut self.snapshot, &self.workspace.workspaces);
        let shown = &self.snapshot.workspaces;
        self.selected_workspace.take_if(|name| !shown.iter().any(|w| w.label == *name));
    }

    /// Puts a session in a workspace, or with `None` back where its folder puts it.
    fn put_in_workspace(
        &mut self,
        pane_id: &str,
        name: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.herdr.clone() else {
            return;
        };
        let Some(pane) = self.snapshot.panes.iter_mut().find(|p| p.id == pane_id) else {
            return;
        };
        let name = name.unwrap_or_default();
        pane.workspace_tag = name.clone();
        let address = pane.address.clone();
        self.arrange_sessions();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let put = cx
                .background_executor()
                .spawn(async move { client.set_workspace(&address, &name) })
                .await;
            if let Err(err) = put {
                let _ = this.update(cx, |app, cx| app.flash_banner(err.to_string(), cx));
            }
        })
        .detach();
    }

    fn apply_herdr_snapshot(&mut self, mut snap: HerdrSnapshot, cx: &mut Context<Self>) {
        if let Some((id, at)) = &self.launched {
            let known = snap.panes.iter().any(|p| &p.id == id);
            if !known && at.elapsed() < Duration::from_secs(3) {
                return;
            }
            if known {
                self.launched = None;
            }
        }
        self.split_side_panes(&mut snap);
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
                    } else if kind == "error" {
                        tr(self.lang, "Stopped by an error", "因出错停止")
                    } else {
                        tr(self.lang, "Needs your input", "等待你的回复")
                    };
                    post_desktop_notification("Karas", sub, &title);
                }
                // A member is done with every call; what it has to say it posts.
                NotificationEvent::Finished { pane_id, .. }
                    if snap.panes.iter().any(|p| p.id == pane_id && self.is_topic_session(p)) => {}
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
        self.arrange_sessions();
        self.recompute_partition();
        let gone = match &self.active_pane_id {
            Some(cur) => !self.snapshot.panes.iter().any(|p| &p.id == cur),
            None => self.active_bot_id.is_none(),
        };
        if gone {
            match self.snapshot.panes.first().map(|p| p.id.clone()) {
                Some(next) => self.select_pane_internal(next, cx),
                None if self.active_pane_id.is_some() => {
                    self.stash_draft(cx);
                    self.composer_input.update(cx, |i, cx| i.clear(cx));
                    self.active_pane_id = None;
                }
                None => {}
            }
        }
        // An agent started or left in the open terminal changes what is shown.
        self.sync_terminal(cx);
        // Auto-flush next queued prompt for any pane that just became idle!
        let ready_panes: Vec<(String, String)> = self
            .snapshot
            .panes
            .iter()
            .filter(|p| {
                !p.is_working()
                    // A queued prompt is what gets a failed session going again.
                    && (!pane_needs_attention(p) || !p.error.is_empty())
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

    /// The panel's width: wide enough for a page, but never squeezing the conversation away.
    fn inspector_w(&self, window: &Window) -> f32 {
        let gap = (self.cfg.pane_gap as f32).min(16.0);
        let sidebar = if self.sidebar_open {
            (self.cfg.sidebar.width as f32).clamp(210.0, 380.0) + gap
        } else {
            0.0
        };
        let room = f32::from(window.viewport_size().width) - gap * 3.0 - sidebar - 380.0;
        self.inspector_width.clamp(300.0, room.clamp(300.0, 1100.0))
    }

    /// Makes the browser when it is first shown, and gives the keyboard back when it is hidden.
    fn sync_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.inspector_open
            && self.inspector_tab == InspectorTab::Browser
            && !self.topics.is_shown();
        match &self.browser {
            None if shown => {
                let (theme, lang) = (self.theme, self.lang);
                self.browser = Some(cx.new(|cx| BrowserPane::new(theme, lang, window, cx)));
            }
            Some(browser) if !shown && browser.read(cx).holds_keys(window, cx) => {
                let composer = self.composer_input.read(cx).focus_handle(cx);
                window.focus(&composer, cx);
            }
            _ => {}
        }
    }

    fn set_diff_open(&mut self, path: PathBuf, open: bool, cx: &mut Context<Self>) {
        self.inspector_diffs_open
            .insert(change_key(&path), (open, Instant::now()));
        cx.notify();
        if !open || self.inspector_snap.diffs.contains_key(&path) {
            return;
        }
        let (seq, dark) = (self.inspector_seq, self.theme.dark);
        cx.spawn(async move |this, cx| {
            let (path, rows) = cx
                .background_executor()
                .spawn(async move {
                    let rows = load_diff(&path, dark);
                    (path, rows)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.inspector_seq == seq {
                    app.inspector_snap.diffs.insert(path, Arc::new(rows));
                    cx.notify();
                } else {
                    // A refresh began meanwhile without knowing of this diff.
                    app.inspector_stale = true;
                }
            });
        })
        .detach();
    }

    /// Reads the panel again after the conversation moved on, but not on every line of it.
    fn refresh_stale_inspector(&mut self, cx: &mut Context<Self>) {
        let every = Duration::from_secs(if self.inspector_open { 2 } else { 15 });
        if self.inspector_stale && self.inspector_loaded_at.is_none_or(|at| at.elapsed() >= every) {
            self.refresh_inspector(cx);
        }
    }

    /// Runs git and walks the directory in the background; only the latest result counts.
    fn refresh_inspector(&mut self, cx: &mut Context<Self>) {
        let cwd = self
            .active_pane()
            .map(|p| p.cwd.clone())
            .or_else(|| self.snapshot.panes.first().map(|p| p.cwd.clone()))
            .unwrap_or_default();
        let cwd = PathBuf::from(cwd);
        let request = InspectorRequest {
            touched: touched_files(&self.feed.snapshot.items, &cwd),
            open_diffs: self
                .inspector_diffs_open
                .iter()
                .filter(|(_, (open, _))| *open)
                .map(|(path, _)| PathBuf::from(path))
                .collect(),
            open_file: self.inspector_file.clone(),
            expanded_dirs: self.inspector_expanded_dirs.clone(),
            dark: self.theme.dark,
            cwd,
        };
        self.inspector_stale = false;
        self.inspector_loaded_at = Some(Instant::now());
        self.inspector_seq += 1;
        let seq = self.inspector_seq;
        cx.spawn(async move |this, cx| {
            let mut snap = cx
                .background_executor()
                .spawn(async move { load_inspector_snapshot(&request) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.inspector_seq == seq {
                    // Diffs still folding away keep their rows until they are gone.
                    for (path, rows) in app.inspector_snap.diffs.drain() {
                        let key = change_key(&path);
                        if resolve_open(&app.inspector_diffs_open, &key, false).1 {
                            snap.diffs.entry(path).or_insert(rows);
                        }
                    }
                    app.inspector_snap = snap;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn toggle_group_by_workspace(&mut self, cx: &mut Context<Self>) {
        let next = !self.activity.group_by_workspace();
        self.activity.set_group_by_workspace(next);
        cx.notify();
    }

    fn select_pane(&mut self, pane_id: String, cx: &mut Context<Self>) {
        self.leave_topic(cx);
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

    /// Saves the bot in the editor, if it has a name.
    fn save_bot(&mut self, cx: &mut Context<Self>) {
        let name = self.bot_name_input.read(cx).text().trim().to_string();
        if name.is_empty() {
            return;
        }
        self.bot_draft.name = name;
        self.bot_draft.base_prompt = self.bot_prompt_input.read(cx).text().trim().to_string();
        let draft = self.bot_draft.clone();
        let saved = self.change_workspace(cx, |wf| {
            match wf.bots.iter_mut().find(|b| b.id == draft.id) {
                Some(existing) => *existing = draft,
                None => wf.bots.push(draft),
            }
        });
        if saved {
            self.active_modal = ActiveModal::None;
        }
        cx.notify();
    }

    /// Shortcuts only arrive while something shown has the focus. At launch nothing has, and a
    /// closed modal leaves it with an input that is gone.
    fn keep_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_modal != self.modal_shown {
            // A dialog that just opened is filled in from its first field.
            let first = match self.active_modal {
                // The picker is worked with keys, which the composer would take otherwise.
                ActiveModal::NewChat => Some(self.focus_handle.clone()),
                ActiveModal::NewTopic => Some(self.topics.title.read(cx).focus_handle(cx)),
                ActiveModal::BotEditor if self.bot_is_new => {
                    Some(self.bot_name_input.read(cx).focus_handle(cx))
                }
                _ => None,
            };
            if let Some(first) = first {
                window.focus(&first, cx);
            }
        }
        if self.active_modal == ActiveModal::NewChat {
            return;
        }
        let modal_closed =
            self.active_modal == ActiveModal::None && self.modal_shown != ActiveModal::None;
        let terminal = self.terminal_view.read(cx).focus_handle(cx);
        let composer = self.main_input().read(cx).focus_handle(cx);
        let hidden_composer = self.topics.is_shown()
            && self.composer_input.read(cx).focus_handle(cx).is_focused(window);
        let shown = self.shown_surface();
        // The one that isn't on screen still has it from the session before.
        let misplaced = self.active_modal == ActiveModal::None
            && match shown {
                // A click on anything else gives it to the window, where typing goes nowhere.
                ActiveSurface::Terminal => {
                    composer.is_focused(window)
                        || self.focus_handle.is_focused(window) && self.sidebar_context_menu.is_none()
                }
                ActiveSurface::Chat => terminal.is_focused(window),
                ActiveSurface::Split => false,
            };
        let stranded = misplaced
            || hidden_composer
            || window.focused(cx).is_none()
            || modal_closed
                && (self.focus_handle.is_focused(window)
                    || [
                        &self.palette_input,
                        &self.jsonc_input,
                        &self.font_search_input,
                        &self.bot_name_input,
                        &self.bot_prompt_input,
                        &self.topics.title,
                    ]
                    .iter()
                    .any(|i| i.read(cx).focus_handle(cx).is_focused(window)));
        if stranded {
            let home = if shown == ActiveSurface::Terminal { terminal } else { composer };
            window.focus(&home, cx);
        }
    }

    /// Puts what is being written away with the open session.
    fn stash_draft(&mut self, cx: &mut Context<Self>) {
        self.dictation = None;
        if let Some(key) = self.composer_key() {
            let text = self.composer_input.read(cx).text().to_string();
            let attachments = std::mem::take(&mut self.attachments);
            self.composer_mem.save_draft(&key, text, attachments);
        }
    }

    /// Writes down what is written but not sent, if it changed. Queued messages count: after a
    /// restart they come back as a draft rather than being sent unasked.
    fn persist_drafts(&mut self, cx: &mut Context<Self>) {
        let mut drafts: HashMap<String, ComposerDraft> = HashMap::new();
        for (id, queue) in &self.queued_prompts {
            for queued in queue {
                let draft = drafts.entry(id.clone()).or_default();
                draft.append(&queued.text, &queued.attachments);
            }
        }
        for (id, stashed) in self.composer_mem.drafts() {
            let draft = drafts.entry(id.clone()).or_default();
            draft.append(&stashed.text, &stashed.attachments);
        }
        if let Some(key) = self.composer_key() {
            let draft = drafts.entry(key).or_default();
            draft.append(self.composer_input.read(cx).text(), &self.attachments);
        }
        if let Some(id) = &self.topics.open {
            let draft = drafts.entry(draft_key(id)).or_default();
            draft.append(self.topics.input.read(cx).text(), &[]);
        }
        drafts.retain(|_, draft| !draft.is_empty());
        if drafts == self.saved_drafts {
            return;
        }
        match save_state(DRAFTS_FILE, &drafts) {
            Ok(()) => self.saved_drafts = drafts,
            Err(err) => eprintln!("[karas] drafts can't be saved: {err:#}"),
        }
    }

    fn select_pane_internal(&mut self, pane_id: String, cx: &mut Context<Self>) {
        if self.active_pane_id.as_deref() != Some(pane_id.as_str()) {
            self.stash_draft(cx);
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
        self.chat_visible_limit = 80;
        self.chat_pinned_bottom = true;
        clear_selection();
        self.refresh_feed(FeedSlot::Main, cx);
        self.refresh_feed(FeedSlot::Side, cx);
        self.scroll_chat_to_bottom();
        self.ensure_active_models_loaded(cx);
        self.sync_terminal(cx);
        // Another session's files; what it edited is known once its transcript is read.
        self.inspector_snap = InspectorSnapshot::default();
        self.inspector_file = None;
        self.inspector_diffs_open.clear();
        self.inspector_seq += 1;
        self.inspector_stale = true;
        self.inspector_loaded_at = None;
        cx.notify();
    }
    fn select_bot(&mut self, bot_id: String, cx: &mut Context<Self>) {
        self.leave_topic(cx);
        if let Some(home) = self.partition.home_pane_by_bot.get(&bot_id).cloned() {
            self.select_pane(home, cx);
        } else {
            self.stash_draft(cx);
            let draft = self.composer_mem.take_draft(&bot_key(&bot_id));
            self.attachments = draft.attachments;
            self.composer_input.update(cx, |i, cx| i.set_text(draft.text, cx));
            self.active_pane_id = None;
            self.start_model.clear();
            self.start_effort.clear();
            self.ensure_active_models_loaded(cx);
            self.model_menu_open = false;
            self.effort_menu_open = false;
            self.refresh_feed(FeedSlot::Main, cx);
            self.refresh_feed(FeedSlot::Side, cx);
            self.sync_terminal(cx);
        }
        self.active_bot_id = Some(bot_id);
        cx.notify();
    }

    /// What the main area shows: the chosen surface, but only the terminal for a session without
    /// an agent, and no terminal without a session.
    fn shown_surface(&self) -> ActiveSurface {
        if self.topics.is_shown() {
            return ActiveSurface::Chat;
        }
        match self.active_pane() {
            Some(pane) if !pane.has_agent() => ActiveSurface::Terminal,
            Some(_) => self.surface,
            None => ActiveSurface::Chat,
        }
    }

    fn side_chat_failed(&self, err: &anyhow::Error) -> String {
        format!("{}: {err}", tr(self.lang, "Side chat failed", "侧边对话失败"))
    }

    /// Attaches the terminal to the shown session while it is on screen, and only then: an attached
    /// viewer decides the size other clients of the same terminal get.
    fn sync_terminal(&mut self, cx: &mut Context<Self>) {
        let addr = matches!(self.shown_surface(), ActiveSurface::Terminal | ActiveSurface::Split)
            .then(|| self.active_pane().map(|p| p.address.clone()))
            .flatten();
        self.terminal_view
            .update(cx, |tv, cx| tv.attach_pane(addr.as_deref(), cx));
    }

    fn switch_surface(&mut self, surface: ActiveSurface, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_pane().is_some_and(|p| !p.has_agent()) {
            return;
        }
        self.surface = surface;
        self.sync_terminal(cx);
        if surface == ActiveSurface::Terminal {
            let fh = self.terminal_view.read(cx).focus_handle(cx);
            window.focus(&fh, cx);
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
        let attached = tr(self.lang, "Attached clipboard image", "已粘贴剪贴板图片");
        self.flash_banner(attached.to_string(), cx);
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

    /// Attaches these files, once they are on the machine of the open session.
    fn attach_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let client = self.herdr.clone();
        let address = self.active_pane().map(|p| p.address.clone());
        cx.spawn(async move |this, cx| {
            let upload = move |local: PathBuf| {
                let name = local
                    .file_name()
                    .map_or_else(|| "file".to_string(), |n| n.to_string_lossy().into_owned());
                let remote = client.as_ref().zip(address.as_ref()).and_then(|(client, address)| {
                    let bytes = std::fs::read(&local).ok()?;
                    client.put_file(address, &name, &bytes).ok()
                });
                let path = remote.unwrap_or_else(|| local.to_string_lossy().into_owned());
                PendingAttachment { name, path }
            };
            let uploaded: Vec<_> = cx
                .background_executor()
                .spawn(async move { paths.into_iter().take(MAX_ATTACHMENTS).map(upload).collect() })
                .await;
            let _ = this.update(cx, |app, cx| {
                let room = MAX_ATTACHMENTS.saturating_sub(app.attachments.len());
                app.attachments.extend(uploaded.into_iter().take(room));
                cx.notify();
            });
        })
        .detach();
    }

    fn execute_slash_command(&mut self, cmd: &str, cx: &mut Context<Self>) {
        self.composer_input.update(cx, |inp, cx| inp.clear(cx));
        self.slash_idx = 0;
        match cmd {
            "/split" => {
                self.surface = if self.surface == ActiveSurface::Split {
                    ActiveSurface::Chat
                } else {
                    ActiveSurface::Split
                };
                self.sync_terminal(cx);
            }
            "/terminal" => {
                self.surface = if self.surface == ActiveSurface::Terminal {
                    ActiveSurface::Chat
                } else {
                    ActiveSurface::Terminal
                };
                self.sync_terminal(cx);
            }
            "/files" => {
                self.inspector_open = !self.inspector_open;
                if self.inspector_open {
                    self.refresh_inspector(cx);
                }
            }
            "/settings" => {
                self.open_settings(SettingsPage::Home, cx);
            }
            "/new" => {
                self.open_new_chat(None, cx);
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
            .or_else(|| self.snapshot.panes.first().map(|p| p.cwd.as_str()))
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
        // omp makes an attachment of a picture or a video whose path is pasted by itself. Any
        // other file it reads where it is mentioned.
        let pane = self.snapshot.panes.iter().find(|p| p.address == addr);
        let size = pane
            .filter(|p| p.display_agent() == "omp" && p.blocked_kind.is_empty())
            .map(|p| (p.cols, p.rows));
        let (media, files): (Vec<_>, Vec<_>) = attachments
            .into_iter()
            .map(|a| a.path)
            .partition(|path| size.is_some() && is_media(path));
        let mentions = |paths: &[String]| paths.iter().map(|p| format!("@{p}")).collect::<Vec<_>>();
        let message = |mut parts: Vec<String>| {
            parts.extend((!raw_text.is_empty()).then(|| raw_text.clone()));
            parts.join("\n")
        };
        let payload = message(mentions(&files));
        if payload.trim().is_empty() && media.is_empty() {
            return;
        }
        // In case they can't be pasted.
        let all_mentioned = message(mentions(&[media.as_slice(), files.as_slice()].concat()));
        let shown = if payload.is_empty() {
            let names = media.iter().filter_map(|p| Path::new(p).file_name());
            names.map(|n| n.to_string_lossy()).collect::<Vec<_>>().join("\n")
        } else {
            payload.clone()
        };
        self.note_sent(addr, &shown);
        let client = self.herdr.clone();
        let addr_owned = addr.to_string();
        if let Some(client) = client {
            cx.spawn(async move |this, cx| {
                let send = move || {
                    let quoted: Vec<_> = media.iter().map(|p| quote_path(p)).collect();
                    if let Some(size) = size.filter(|_| !quoted.is_empty())
                        && client.paste_ahead(&addr_owned, size, &quoted).is_ok()
                    {
                        // Without a message something still has to submit them.
                        let text = if payload.is_empty() { " " } else { &payload };
                        return client.send_text(&addr_owned, text);
                    }
                    client.send_text(&addr_owned, &all_mentioned)
                };
                let res = cx.background_executor().spawn(async move { send() }).await;
                let _ = this.update(cx, |app, cx| {
                    if let Err(err) = res {
                        app.sent.clear();
                        let failed = tr(app.lang, "Send failed", "发送失败");
                        app.status_banner = Some(format!("{failed}: {err}"));
                    } else {
                        app.status_banner = None;
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// Folds or unfolds the open session's list of tasks.
    fn toggle_todos(&mut self, cx: &mut Context<Self>) {
        let Some(id) = &self.active_pane_id else { return };
        let key = todos_key(id);
        let open = resolve_open(&self.open_state, &key, false).0;
        self.open_state.insert(key, (!open, Instant::now()));
        cx.notify();
    }

    fn send_composer(&mut self, cx: &mut Context<Self>) {
        let raw_text = self.composer_input.read(cx).text().trim().to_string();
        if raw_text.is_empty() && self.attachments.is_empty() {
            return;
        }
        let Some(pane) = self.active_pane().cloned() else {
            if let Some(bot) = self.active_bot_id.clone() {
                self.start_bot_chat(bot, raw_text, cx);
            }
            return;
        };
        self.dictation = None;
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

    /// Files a session under a bot, or with `None` back among the chats.
    fn move_pane(&mut self, pane_id: String, bot_id: Option<String>, cx: &mut Context<Self>) {
        self.sidebar_context_menu = None;
        cx.notify();
        let Some(pane) = self.snapshot.panes.iter().find(|p| p.id == pane_id) else {
            return;
        };
        let (address, title) = (pane.address.clone(), pane.conversation_title());
        let agent = pane.display_agent().to_string();
        let filed = self.change_workspace(cx, |wf| {
            wf.assign_session(&address, &title, &agent, bot_id.as_deref());
        });
        if filed && let Some(bot_id) = bot_id {
            self.expanded_bots.insert(bot_id);
        }
    }

    /// Asks before ending a session's terminal.
    fn ask_to_close(&mut self, pane_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_context_menu = None;
        if let Some(pane) = self.snapshot.panes.iter().find(|p| p.id == pane_id) {
            self.closing_pane = Some(pane.clone());
            self.active_modal = ActiveModal::CloseSession;
            // So that Enter answers this instead of sending what is in the composer.
            window.focus(&self.focus_handle, cx);
        }
        cx.notify();
    }

    fn close_asked_session(&mut self, cx: &mut Context<Self>) {
        self.active_modal = ActiveModal::None;
        cx.notify();
        let (Some(client), Some(pane)) = (self.herdr.clone(), &self.closing_pane) else {
            return;
        };
        let address = pane.address.clone();
        cx.spawn(async move |this, cx| {
            let killed = cx
                .background_executor()
                .spawn(async move { client.kill_terminal(&address) })
                .await;
            if let Err(err) = killed {
                let _ = this.update(cx, |app, cx| app.flash_banner(err.to_string(), cx));
            }
        })
        .detach();
    }

    /// Starts the bot's session with what is in the composer.
    fn start_bot_chat(&mut self, bot_id: String, text: String, cx: &mut Context<Self>) {
        if self.starting_bots.contains_key(&bot_id) {
            return;
        }
        self.dictation = None;
        let attachments = std::mem::take(&mut self.attachments);
        self.composer_input.update(cx, |input, cx| input.clear(cx));
        let files = attachments.iter().map(|a| format!("@{}", a.path));
        let message = std::iter::once(text.clone()).filter(|t| !t.is_empty()).chain(files);
        let message = message.collect::<Vec<_>>().join("\n");
        self.starting_bots.insert(bot_id.clone(), message.clone());
        cx.notify();
        self.launch_bot_session(bot_id, true, message, ComposerDraft { text, attachments }, cx);
    }

    /// Starts the bot's own session with `task`, or a worker's. `back` is what was written for it,
    /// to be written again if it can't be started.
    fn launch_bot_session(
        &mut self,
        bot_id: String,
        home: bool,
        task: String,
        back: ComposerDraft,
        cx: &mut Context<Self>,
    ) {
        let instructions = self
            .workspace
            .bots
            .iter()
            .find(|b| b.id == bot_id)
            .map(|b| b.base_prompt.clone())
            .unwrap_or_default();
        let base_prompt = instructions.clone();
        let key = bot_key(&bot_id);
        let bot = bot_id.clone();
        let record = move |app: &mut Self, address: &str, cx: &mut Context<Self>| {
            let session = KarasProfileSession {
                id: format!("s-{}", uuid::Uuid::new_v4()),
                title: if home { "Home" } else { "Worker" }.to_string(),
                owner: bot.clone(),
                home,
                agent: "omp".to_string(),
                base_prompt,
                address: address.to_string(),
                created: chrono::Utc::now().timestamp_millis(),
                source: "karas-gpui".to_string(),
                ..Default::default()
            };
            app.change_workspace(cx, |wf| wf.sessions.push(session));
            if !home {
                app.expanded_bots.insert(bot);
                return;
            }
            app.starting_bots.remove(&bot);
            // What was written meanwhile goes to the session.
            let key = bot_key(&bot);
            if app.composer_key().as_ref() == Some(&key) {
                app.stash_draft(cx);
                app.composer_input.update(cx, |input, cx| input.clear(cx));
            }
            let draft = app.composer_mem.take_draft(&key);
            app.composer_mem.save_draft(&format!("hc:{address}"), draft.text, draft.attachments);
        };
        let message = task.clone();
        let then = move |app: &mut Self, address: Option<&str>, cx: &mut Context<Self>| {
            if !home {
                return;
            }
            if let Some(address) = address {
                return app.note_sent(address, &message);
            }
            app.starting_bots.remove(&bot_id);
            let mut draft = back;
            if app.composer_key().as_ref() == Some(&key) {
                draft.append(app.composer_input.read(cx).text(), &app.attachments);
                app.attachments = draft.attachments;
                app.composer_input.update(cx, |input, cx| input.set_text(draft.text, cx));
            } else {
                let since = app.composer_mem.take_draft(&key);
                draft.append(&since.text, &since.attachments);
                app.composer_mem.save_draft(&key, draft.text, draft.attachments);
            }
        };
        let (model, effort) = if home {
            (self.start_model.clone(), self.start_effort.clone())
        } else {
            Default::default()
        };
        let start = AgentStart {
            cwd: self.start_folder(),
            agent: "omp".to_string(),
            model,
            effort,
            instructions,
            task,
            ..Default::default()
        };
        self.launch_session(start, record, then, cx);
    }

    /// Starts an agent and shows its session. `record` gets the address before that, `then` once
    /// it is shown, or `None` if it couldn't be started.
    fn launch_session(
        &mut self,
        start: AgentStart,
        record: impl FnOnce(&mut Self, &str, &mut Context<Self>) + 'static,
        then: impl FnOnce(&mut Self, Option<&str>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.herdr.clone() else {
            let offline = tr(self.lang, "herdr is offline", "herdr 未连接").to_string();
            self.flash_banner(offline, cx);
            then(self, None, cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let started = cx
                .background_executor()
                .spawn(async move {
                    let address = client.run_agent(&start)?;
                    anyhow::Ok((address, client.fetch_snapshot()?))
                })
                .await;
            let _ = this.update(cx, |app, cx| match started {
                Ok((address, snapshot)) => {
                    let id = format!("hc:{address}");
                    record(app, &address, cx);
                    app.launched = Some((id.clone(), Instant::now()));
                    app.apply_herdr_snapshot(snapshot, cx);
                    app.select_pane(id.clone(), cx);
                    app.active_bot_id = app
                        .partition
                        .home_pane_by_bot
                        .iter()
                        .find(|(_, pane)| **pane == id)
                        .map(|(bot, _)| bot.clone());
                    then(app, Some(&address), cx);
                }
                Err(err) => {
                    app.flash_banner(err.to_string(), cx);
                    then(app, None, cx);
                }
            });
        })
        .detach();
    }

    /// Opens the new session picker for `cwd`, or for the folder in view; closes it if it is open.
    fn open_new_chat(&mut self, cwd: Option<String>, cx: &mut Context<Self>) {
        cx.notify();
        if self.active_modal == ActiveModal::NewChat {
            self.active_modal = ActiveModal::None;
            return;
        }
        self.new_chat_cwd = cwd
            .filter(|c| !c.trim().is_empty())
            .or_else(|| self.active_pane().map(|p| p.cwd.clone()).filter(|c| !c.is_empty()))
            .or_else(|| self.snapshot.panes.first().map(|p| p.cwd.clone()))
            .or_else(|| dirs::home_dir().map(|p| p.to_string_lossy().to_string()))
            .unwrap_or_else(|| "/".to_string());
        self.new_chat_sel = launchable_agents(&self.snapshot.installed_agents)
            .iter()
            .position(|a| a == self.activity.last_agent())
            .unwrap_or(0);
        self.active_modal = ActiveModal::NewChat;
    }

    /// The folders the picker goes round: those of the sessions, and the one it is on.
    fn new_chat_folders(&self) -> Vec<String> {
        let mut folders: Vec<String> = Vec::new();
        let known = self.snapshot.workspaces.iter().map(|w| &w.folder);
        for folder in known.chain([&self.new_chat_cwd]) {
            if !folder.is_empty() && !folders.contains(folder) {
                folders.push(folder.clone());
            }
        }
        folders
    }

    fn step_new_chat_folder(&mut self, dir: isize, cx: &mut Context<Self>) {
        let folders = self.new_chat_folders();
        let at = folders.iter().position(|f| *f == self.new_chat_cwd).unwrap_or(0);
        let next = (at as isize + dir).rem_euclid(folders.len() as isize) as usize;
        self.new_chat_cwd = folders[next].clone();
        cx.notify();
    }

    fn launch_new_chat(&mut self, index: usize, cx: &mut Context<Self>) {
        let agents = launchable_agents(&self.snapshot.installed_agents);
        let Some(agent) = agents.into_iter().nth(index) else {
            return;
        };
        self.active_modal = ActiveModal::None;
        self.activity.set_last_agent(&agent);
        // One without a folder of its own only holds what is put in it.
        let workspace = self
            .selected_workspace
            .clone()
            .filter(|name| self.workspace.workspaces.iter().any(|w| w.name == *name))
            .unwrap_or_default();
        let start = AgentStart {
            cwd: self.new_chat_cwd.clone(),
            agent,
            workspace,
            ..Default::default()
        };
        self.launch_session(start, |_, _, _| {}, |_, _, _| {}, cx);
        cx.notify();
    }

    fn on_new_chat_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let count = launchable_agents(&self.snapshot.installed_agents).len();
        match key {
            "up" => self.new_chat_sel = (self.new_chat_sel + count - 1) % count,
            "down" => self.new_chat_sel = (self.new_chat_sel + 1) % count,
            "home" => self.new_chat_sel = 0,
            "end" => self.new_chat_sel = count - 1,
            "left" => self.step_new_chat_folder(-1, cx),
            "right" => self.step_new_chat_folder(1, cx),
            "enter" => self.launch_new_chat(self.new_chat_sel, cx),
            _ => {
                if let Ok(n @ 1..=9) = key.parse::<usize>() {
                    self.launch_new_chat(n - 1, cx);
                }
            }
        }
        cx.notify();
    }

    /// Dictates into the composer after what it already says.
    fn start_dictation(&mut self, cx: &mut Context<Self>) {
        if self.dictation.is_some() {
            return;
        }
        let (events, heard) = std::sync::mpsc::channel();
        dictation::request_access(events.clone());
        let mut before = self.composer_input.read(cx).text().to_string();
        if before.ends_with(|c: char| c.is_ascii() && !c.is_whitespace()) {
            before.push(' ');
        }
        let listen = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(40)).await;
                let going = this.update(cx, |app, cx| {
                    while let Ok(event) = heard.try_recv() {
                        let failed = match event {
                            DictationEvent::Allowed => {
                                let begun =
                                    dictation::Session::begin(&app.cfg.voice.language, events.clone());
                                match (begun, &mut app.dictation) {
                                    (Ok(session), Some(run)) => {
                                        run.session = Some(session);
                                        continue;
                                    }
                                    (Ok(_), None) => return false,
                                    (Err(err), _) => Some(err),
                                }
                            }
                            DictationEvent::Heard(text) => {
                                let text = format!("{before}{text}");
                                app.composer_input.update(cx, |i, cx| i.set_text(text, cx));
                                continue;
                            }
                            DictationEvent::Done => None,
                            DictationEvent::Failed(err) => Some(err),
                        };
                        if let Some(err) = failed {
                            app.flash_banner(err.message(app.lang), cx);
                        }
                        app.dictation = None;
                        cx.notify();
                        return false;
                    }
                    true
                });
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        });
        self.dictation = Some(DictationRun { session: None, _listen: listen, _give_up: None });
        cx.notify();
    }

    fn stop_dictation(&mut self, cx: &mut Context<Self>) {
        let Some(run) = &mut self.dictation else {
            return;
        };
        cx.notify();
        let Some(session) = &mut run.session else {
            // Let go before it could listen, e.g. to answer the permission question.
            self.dictation = None;
            return;
        };
        session.finish();
        run._give_up = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = this.update(cx, |app, cx| {
                app.dictation = None;
                cx.notify();
            });
        }));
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
                    let failed = tr(app.lang, "Command failed", "命令执行失败");
                    app.status_banner = Some(format!("{failed}: {err}"));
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
        if self.chat_pinned_bottom {
            // Blocks may unfold or text grow because of this; stay at the end while they do.
            self.chat_follow_until.set(Some(Instant::now() + REVEAL_CLOSE));
        }
        cx.notify();
    }

    /// Starts to change the width of the conversation, or with a double click puts it back.
    fn press_column_edge(
        &mut self,
        side: f32,
        x: f32,
        clicks: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if clicks == 2 {
            self.column_drag = None;
            self.mutate_config(window, cx, |c| c.chat.width = ChatConfig::default().width);
            return;
        }
        let room = self.chat_scroll_handle.bounds().size.width;
        self.column_drag = Some(ColumnDrag::new(side, x, room, self.cfg.chat.width));
        cx.notify();
    }

    /// The mouse was let go: what was resized stays as it is now.
    fn stop_resizing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.resizing_sidebar) {
            let w = self.cfg.sidebar.width;
            self.mutate_config(window, cx, |c| c.sidebar.width = w);
        }
        if let Some(drag) = self.column_drag.take() {
            let w = self.cfg.chat.width;
            if w != drag.was {
                self.mutate_config(window, cx, |c| c.chat.width = w);
            }
            cx.notify();
        }
        self.resizing_inspector = false;
        self.resizing_split = false;
    }

    fn set_block_open(&mut self, key: String, open: bool, cx: &mut Context<Self>) {
        self.open_state.insert(key, (open, Instant::now()));
        if open {
            // Read what was unfolded, don't get pulled to the end by the next message.
            self.chat_pinned_bottom = false;
        }
        cx.notify();
    }

    fn on_global_key_down(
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

    fn scroll_to_active_chat_find_match(&mut self, cx: &Context<Self>) {
        let q = self.chat_find_input.read(cx).text().to_string();
        if let Some(ix) = chat_find_match_scroll_index(
            &self.feed.snapshot.items,
            self.feed.snapshot.total_items,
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

/// Whether omp attaches the file at `path` when its path is pasted.
fn is_media(path: &str) -> bool {
    const KINDS: [&str; 9] = ["png", "jpg", "jpeg", "gif", "webp", "mp4", "mov", "webm", "m4v"];
    let kind = Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or_default();
    KINDS.iter().any(|k| k.eq_ignore_ascii_case(kind))
}

/// Where the button that folds the sidebar is, right after the window's own.
const SIDEBAR_TOGGLE_X: f32 = 80.0;

impl Render for KarasApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let end = self.chat_scroll_handle.max_offset().y;
        let grew = std::mem::replace(&mut self.chat_end, end) != end;
        if self.chat_follow_until.get().is_some_and(|until| Instant::now() < until) {
            if self.chat_pinned_bottom {
                self.chat_scroll_handle.scroll_to_bottom();
                if grew {
                    self.chat_follow_until.set(Some(Instant::now() + REVEAL_CLOSE));
                }
            }
        } else {
            self.chat_follow_until.set(None);
        }
        self.keep_focus(window, cx);
        self.track_leaving(cx);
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
        let topic_shown = self.topics.is_shown();
        let sidebar_el = {
            let search_q = self.search_input.read(cx).text().to_string();
            let cb = SidebarCallbacks {
                on_toggle_search: cb_app(|a, cx| {
                    a.search_open = !a.search_open;
                    if !a.search_open {
                        a.search_input.update(cx, |i, cx| i.clear(cx));
                    }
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
                    // One that no other bot has, as long as there are any.
                    let taken = |id: &str| a.workspace.bots.iter().any(|b| b.mascot == id);
                    let mascot = BOT_MASCOTS.iter().find(|id| !taken(id)).unwrap_or(&BOT_MASCOTS[0]);
                    a.bot_draft = KarasBot {
                        id: format!("bot-{}", uuid::Uuid::new_v4()),
                        mascot: mascot.to_string(),
                        color: BOT_COLORS[0].to_string(),
                        ..Default::default()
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
                        defer_app(&acx, &e, move |a, cx| {
                            let (task, back) = Default::default();
                            a.launch_bot_session(bid, false, task, back, cx);
                        });
                    })
                },
                on_select_pane: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |pid| defer_app(&acx, &e, move |a, cx| a.select_pane(pid, cx)))
                },
                on_close_pane: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |pid| {
                        defer_win(&acx, wh, &e, move |a, win, cx| a.ask_to_close(&pid, win, cx));
                    })
                },
                on_move_pane: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |pid, bot_id| {
                        defer_app(&acx, &e, move |a, cx| a.move_pane(pid, bot_id, cx));
                    })
                },
                on_put_in_workspace: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |pid, name| {
                        defer_app(&acx, &e, move |a, cx| a.put_in_workspace(&pid, name, cx));
                    })
                },
                on_new_chat: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |cwd| {
                        defer_app(&acx, &e, move |a, cx| a.open_new_chat(Some(cwd), cx));
                    })
                },
                on_open_settings: cb_app(|a, cx| {
                    a.open_settings(SettingsPage::Home, cx);
                }),
                on_core_action: cb_app(KarasApp::run_core_action),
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
                            let copied = tr(a.lang, "Copied folder path", "已复制目录路径");
                            a.flash_banner(copied.to_string(), cx);
                        });
                    })
                },
                on_open_pane_context: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |pid, x, y| {
                        defer_app(&acx, &e, move |a, cx| {
                            a.sidebar_context_menu = Some((pid, x, y));
                            cx.notify();
                        });
                    })
                },
                on_start_resize: cb_app(|a, cx| {
                    a.resizing_sidebar = true;
                    cx.notify();
                }),
                on_topic: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |action| {
                        defer_win(&acx, wh, &e, move |a, win, cx| {
                            a.on_topic_action(action, win, cx);
                        });
                    })
                },
            };

            render_sidebar(SidebarViewData {
                cfg: &self.cfg,
                theme: th,
                lang,
                snapshot: &self.snapshot,
                core: self.core_notice(),
                bots: &self.workspace.bots,
                partition: &self.partition,
                active_pane_id: self.active_pane_id.as_deref().filter(|_| !topic_shown),
                active_bot_id: self.active_bot_id.as_deref().filter(|_| !topic_shown),
                topics: &self.topics.list,
                active_topic: self.topics.open.as_deref(),
                viewport_h: f32::from(window.viewport_size().height),
                selected_workspace: self.selected_workspace.as_deref(),
                search_open: self.search_open,
                search_query: &search_q,
                search_input: self.search_input.clone(),
                group_by_workspace: self.activity.group_by_workspace(),
                cmd_held: self.cmd_held,
                context_menu: self
                    .sidebar_context_menu
                    .as_ref()
                    .map(|(id, x, y)| (id.as_str(), *x, *y)),
                pinned_panes: &pinned_set,
                dialog_open: self.active_modal != ActiveModal::None,
                muted_panes: self.activity.muted_set(),
                unread_panes: self.activity.unread_set(),
                draft_panes: &draft_set,
                bots_collapsed: self.bots_collapsed,
                expanded_bots: &self.expanded_bots,
                scroll_handle: self.sidebar_scroll_handle.clone(),
                active_row: self.sidebar_active_row.clone(),
                active_chip: self.sidebar_active_chip.clone(),
                cb,
            })
        };
        // ---- Main Area Header ----
        let active_pane = self.active_pane().cloned();
        let active_bot = self.active_bot().cloned();
        let launch = self.active_launch();

        let header = render_chat_header(ChatHeaderProps {
            pane: active_pane.as_ref(),
            bot: active_bot.as_ref(),
            surface: self.shown_surface(),
            inspector_open: self.inspector_open,
            can_go_back: !self.nav_back.is_empty(),
            can_go_forward: !self.nav_fwd.is_empty(),
            theme: th,
            lang,
            on_nav_back: cb_app(|a, cx| a.go_back(cx)),
            on_nav_forward: cb_app(|a, cx| a.go_forward(cx)),
            on_switch_surface: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |surf| {
                    defer_win(&acx, wh, &e, move |a, win, cx| a.switch_surface(surf, win, cx));
                })
            },
        });
        type OnChange = Arc<dyn Fn(String, String, serde_json::Value)>;
        type OnSubmit = Arc<
            dyn Fn(String, usize, Option<String>, String, BTreeMap<String, serde_json::Value>),
        >;
        let on_openui_change: OnChange = {
            let (e, acx) = (e.clone(), acx.clone());
            Arc::new(move |form_key, field, val| {
                defer_app(&acx, &e, move |a, cx| {
                    a.openui_form_state.entry(form_key).or_default().insert(field, val);
                    cx.notify();
                });
            })
        };
        let on_openui_submit: OnSubmit = {
            let (e, acx) = (e.clone(), acx.clone());
            Arc::new(move |msg_id, block_line, form, label, values| {
                defer_app(&acx, &e, move |a, cx| {
                    a.submitted_openui.insert(format!("{msg_id}:{block_line}"));
                    let payload = build_openui_submit_payload(
                        &msg_id,
                        block_line,
                        form.as_deref(),
                        &label,
                        &values,
                    );
                    let Some(address) = a.active_pane().map(|p| p.address.clone()) else {
                        return;
                    };
                    a.scroll_chat_to_bottom();
                    a.dispatch_payload(&address, payload, Vec::new(), cx);
                });
            })
        };
        // ---- Main Surface: Chat OR True Ghostty Terminal ----
        let main_surface: gpui::AnyElement = match self.shown_surface() {
            ActiveSurface::Terminal => {
                let dock = self.docked_cards().map(|(id, cards)| {
                    let none = BTreeMap::new();
                    let cards = cards.iter().map(|(block_line, node)| {
                        let form_key = format!("{id}:{block_line}");
                        let props = OpenUiRenderProps {
                            values: self.openui_form_state.get(&form_key).unwrap_or(&none),
                            form_key,
                            message_id: id.to_string(),
                            block_line: *block_line,
                            theme: th,
                            lang,
                            submitted: false,
                            on_change: on_openui_change.clone(),
                            on_submit: on_openui_submit.clone(),
                        };
                        render_openui_block(node, &props)
                    });
                    let (e, acx, id) = (e.clone(), acx.clone(), id.to_string());
                    render_card_dock(cards.collect(), th, lang, move || {
                        let id = id.clone();
                        defer_app(&acx, &e, move |a, cx| {
                            a.closed_cards.insert(id);
                            cx.notify();
                        });
                    })
                });
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .children(dock)
                    .child(div().flex_1().min_h_0().w_full().child(self.terminal_view.clone()))
                    .into_any_element()
            }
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
                    on_set_open: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |key, open| {
                            defer_app(&acx, &e, move |a, cx| a.set_block_open(key, open, cx));
                        })
                    },
                    on_toggle_todos: cb_app(KarasApp::toggle_todos),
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
                    on_dictate: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |on| {
                            defer_app(&acx, &e, move |a, cx| {
                                if on {
                                    a.start_dictation(cx);
                                } else {
                                    a.stop_dictation(cx);
                                }
                            });
                        })
                    },
                    on_attach_file: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move || {
                            defer_app(&acx, &e, |a, cx| {
                                let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
                                    files: true,
                                    directories: false,
                                    multiple: true,
                                    prompt: Some(
                                        tr(a.lang, "Attach files", "选择附件").into(),
                                    ),
                                });
                                cx.spawn(async move |this, cx| {
                                    if let Ok(Ok(Some(paths))) = rx.await {
                                        let _ = this.update(cx, |app, cx| app.attach_files(paths, cx));
                                    }
                                })
                                .detach();
                            });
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
                                let Some(pane) = a.active_pane() else {
                                    a.start_model = mid;
                                    return cx.notify();
                                };
                                if let Some(cmd) = model_switch_command(pane.display_agent(), &mid) {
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
                                let Some(pane) = a.active_pane() else {
                                    a.start_effort = lvl;
                                    return cx.notify();
                                };
                                if let Some(cmd) = effort_switch_command(pane.display_agent(), &lvl) {
                                    a.send_slash_command(cmd, cx);
                                }
                            });
                        })
                    },
                    on_openui_change,
                    on_openui_submit,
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
                    on_new_chat_cta: cb_app(|a, cx| a.open_new_chat(None, cx)),
                    on_core_action: cb_app(KarasApp::run_core_action),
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
                        let kept = a.feed.snapshot.items.len();
                        if a.feed.snapshot.total_items > kept {
                            a.reread_main_feed(cx);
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
                                let excerpt: String =
                                    raw.lines().take(4).collect::<Vec<_>>().join("\n");
                                a.quote_into_composer(&quote_block(&excerpt), win, cx);
                            });
                        })
                    },
                    on_quote_selection: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move || {
                            defer_win(&acx, wh, &e, |a, win, cx| a.quote_selection(win, cx));
                        })
                    },
                    on_side_chat_selection: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move || {
                            defer_win(&acx, wh, &e, |a, win, cx| {
                                a.open_side_chat(selected_text(), win, cx);
                            });
                        })
                    },
                    on_copy_selection: cb_app(|a, cx| {
                        a.copy_selection(cx);
                    }),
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
                    on_press_edge: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |side, x, clicks| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                a.press_column_edge(side, x, clicks, win, cx);
                            });
                        })
                    },
                    on_wheel_up: {
                        let follow = self.chat_follow_until.clone();
                        let unpin = cb_app(|a, cx| {
                            if a.chat_pinned_bottom {
                                a.chat_pinned_bottom = false;
                                cx.notify();
                            }
                        });
                        Arc::new(move || {
                            // At once: a frame drawn before the app hears of it would go back to
                            // the end.
                            follow.set(None);
                            unpin();
                        })
                    },
                    on_drop_paths: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |paths| {
                            defer_app(&acx, &e, move |a, cx| {
                                let mut added = 0usize;
                                for path in paths {
                                    if a.attachments.len() >= MAX_ATTACHMENTS {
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
                                    let attached = if a.lang == Lang::Zh {
                                        format!("已添加 {added} 个拖入附件")
                                    } else {
                                        format!("Attached {added} dropped file(s)")
                                    };
                                    a.flash_banner(attached, cx);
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

                let active_pane = active_pane.clone().or_else(|| self.bot_pane());
                let starting = self
                    .active_bot_id
                    .as_ref()
                    .filter(|_| self.active_pane_id.is_none())
                    .and_then(|id| self.starting_bots.get(id));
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
                let cur_cwd = active_pane
                    .as_ref()
                    .map(|pn| pn.cwd.as_str())
                    .unwrap_or("");
                if !cur_cwd.is_empty() && self.cached_git_branch.0 != cur_cwd {
                    let br = karas_core::transcript::git_branch_of(Path::new(cur_cwd));
                    self.cached_git_branch = (cur_cwd.to_string(), br);
                }
                let cached_branch_ref = if !cur_cwd.is_empty() && self.cached_git_branch.0 == cur_cwd {
                    Some(self.cached_git_branch.1.as_str())
                } else {
                    None
                };
                let chat_el = render_chat_body(ChatBodyProps {
                    cfg: &self.cfg,
                    theme: th,
                    lang,
                    svg_renderer: cx.svg_renderer(),
                    core: self.core_notice().filter(|_| !self.snapshot.online),
                    pane: active_pane.as_ref(),
                    bot: active_bot.as_ref(),
                    transcript: &self.feed.snapshot,
                    sent: self.sent_message().or(starting.map(String::as_str)),
                    transcript_loading: self.feed.loading(),
                    shown_seq: self.feed.shown_seq,
                    launch: &launch,
                    chat_scroll_handle: self.chat_scroll_handle.clone(),
                    model_list_scroll: self.model_list_scroll.clone(),
                    cached_git_branch: cached_branch_ref,
                    chat_pinned_bottom: self.chat_pinned_bottom,
                    column: self.chat_column.clone(),
                    column_dragged: self.column_drag.is_some(),
                    visible_limit: self.chat_visible_limit,
                    pending_prompt: self.pending_prompt.as_ref(),
                    open_state: &self.open_state,
                    openui_form_state: &self.openui_form_state,
                    submitted_openui: &self.submitted_openui,
                    composer_input: self.composer_input.clone(),
                    composer_has_text,
                    composer_focused,
                    dictating: self.dictation.is_some(),
                    working_elapsed_secs,
                    working_leaving: self.working_leaving.is_some(),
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
                if self.shown_surface() == ActiveSurface::Split {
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
                                .key("split-resize-handle")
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

        // ---- Changes, files and browser (HDS_SPRING smooth slide + drag resize) ----
        let insp_w = self.inspector_w(window);
        self.sync_browser(window, cx);
        let inspector_inner = {
            let acts = |f: fn(&mut KarasApp, &mut Context<KarasApp>)| cb_app(f);
            render_files_panel(FilesPanelProps {
                snap: &self.inspector_snap,
                tab: self.inspector_tab,
                expanded_dirs: &self.inspector_expanded_dirs,
                open_diffs: &self.inspector_diffs_open,
                browser: self.browser.clone().filter(|_| self.inspector_open),
                width: insp_w,
                lang,
                theme: th,
                cb: FilesPanelCallbacks {
                    on_switch_tab: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |tab| {
                            defer_app(&acx, &e, move |a, cx| {
                                a.inspector_tab = tab;
                                if tab == InspectorTab::Browser {
                                    if let Some(browser) = &a.browser {
                                        browser.update(cx, |b, cx| b.find_servers(cx));
                                    }
                                } else {
                                    a.refresh_inspector(cx);
                                }
                                cx.notify();
                            });
                        })
                    },
                    on_set_diff_open: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |path, open| {
                            defer_app(&acx, &e, move |a, cx| a.set_diff_open(path, open, cx));
                        })
                    },
                    on_toggle_dir: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |dir| {
                            defer_app(&acx, &e, move |a, cx| {
                                if !a.inspector_expanded_dirs.remove(&dir) {
                                    a.inspector_expanded_dirs.insert(dir);
                                }
                                a.refresh_inspector(cx);
                                cx.notify();
                            });
                        })
                    },
                    on_open_file: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |path| {
                            defer_app(&acx, &e, move |a, cx| {
                                if path.is_none() {
                                    a.inspector_snap.file = None;
                                }
                                a.inspector_file = path;
                                a.refresh_inspector(cx);
                                cx.notify();
                            });
                        })
                    },
                    on_copy_path: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |path| {
                            defer_app(&acx, &e, move |a, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(path));
                                let copied = tr(a.lang, "Copied path", "已复制路径").to_string();
                                a.flash_banner(copied, cx);
                            });
                        })
                    },
                    on_refresh: acts(|a, cx| a.refresh_inspector(cx)),
                    on_start_resize: acts(|a, cx| {
                        a.resizing_inspector = true;
                        cx.notify();
                    }),
                },
            })
        };
        let side_dock = self.render_side_dock(wh, cx);
        let topic_page = self.render_topics(wh, cx);
        let panel_shown = topic_page.is_none();

        // ---- Active Modal Overlay ----
        let modal = self
            .modal_leaving
            .as_ref()
            .map_or(self.active_modal, |(modal, _)| *modal);
        let modal_el: Option<gpui::AnyElement> = match modal {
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
                    on_edit: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |change| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                a.mutate_config(win, cx, change);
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
                    on_update_core: cb_app(|a, cx| a.run_core_job(CoreJob::Update, cx)),
                };
                Some(render_settings_modal(SettingsModalProps {
                    cfg: &self.cfg,
                    theme: th,
                    lang,
                    page: self.settings_page,
                    page_seq: self.settings_page_seq,
                    page_dir: self.settings_page_dir,
                    versions_open: self.settings_versions_open,
                    fonts: &self.fonts,
                    font_search: self.font_search_input.clone(),
                    font_query: self.font_search_input.read(cx).text(),
                    jsonc_input: self.jsonc_input.clone(),
                    jsonc_error: self.jsonc_error.as_deref(),
                    jsonc_saved_flash: self.jsonc_saved_flash,
                    history: &self.version_history,
                    core: &self.core,
                    core_version: &self.snapshot.core_version,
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
                            a.change_workspace(cx, |wf| {
                                wf.bots.retain(|b| b.id != id);
                                // Without its bot a session would show nowhere.
                                for s in wf.sessions.iter_mut().filter(|s| s.owner == id) {
                                    s.owner.clear();
                                    s.home = false;
                                }
                            });
                            if a.active_bot().is_none() {
                                a.active_bot_id = None;
                            }
                            a.active_modal = ActiveModal::None;
                            cx.notify();
                        });
                    }) as Arc<dyn Fn() + 'static>
                });
                Some(render_bot_editor_modal(BotEditorProps {
                    draft: &self.bot_draft,
                    is_new: self.bot_is_new,
                    ready: !self.bot_name_input.read(cx).text().trim().is_empty(),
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
                            defer_app(&acx, &e, |a, cx| {
                                let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
                                    files: true,
                                    directories: false,
                                    multiple: false,
                                    prompt: Some(
                                        tr(a.lang, "Select Bot Avatar", "选择机器人头像").into(),
                                    ),
                                });
                                cx.spawn(async move |this, cx| {
                                    let Ok(Ok(Some(paths))) = rx.await else {
                                        return;
                                    };
                                    let Some(p) = paths.into_iter().next() else {
                                        return;
                                    };
                                    let encoded = cx
                                        .background_executor()
                                        .spawn(async move { encode_avatar_file(&p) })
                                        .await;
                                    let _ = this.update(cx, |app, cx| match encoded {
                                        Ok(data_url) => {
                                            app.bot_draft.avatar = data_url;
                                            cx.notify();
                                        }
                                        Err(err) => app.flash_banner(format!("{err:#}"), cx),
                                    });
                                })
                                .detach();
                            });
                        })
                    },
                    on_set_preset: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |mascot| {
                            defer_app(&acx, &e, move |a, cx| {
                                a.bot_draft.avatar.clear();
                                a.bot_draft.image.clear();
                                a.bot_draft.mascot = mascot;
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
                    on_save: cb_app(|a, cx| a.save_bot(cx)),
                    on_delete,
                }))
            }
            ActiveModal::NewTopic => Some(self.render_new_topic(wh, cx)),
            ActiveModal::NewChat => Some(render_new_chat_modal(NewChatModalProps {
                agents: &launchable_agents(&self.snapshot.installed_agents),
                selected: self.new_chat_sel,
                folder: &self.new_chat_cwd,
                many_folders: self.new_chat_folders().len() > 1,
                theme: th,
                lang,
                on_close: cb_app(|a, cx| {
                    a.active_modal = ActiveModal::None;
                    cx.notify();
                }),
                on_highlight: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |i| {
                        defer_app(&acx, &e, move |a, cx| {
                            a.new_chat_sel = i;
                            cx.notify();
                        });
                    })
                },
                on_step_folder: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |dir| {
                        defer_app(&acx, &e, move |a, cx| a.step_new_chat_folder(dir, cx));
                    })
                },
                on_browse_folder: cb_app(|a, cx| {
                    let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
                        files: false,
                        directories: true,
                        multiple: false,
                        prompt: Some(tr(a.lang, "Choose", "选择").into()),
                    });
                    cx.spawn(async move |this, cx| {
                        let Ok(Ok(Some(paths))) = rx.await else {
                            return;
                        };
                        let _ = this.update(cx, |app, cx| {
                            if let Some(path) = paths.first() {
                                app.new_chat_cwd = path.to_string_lossy().to_string();
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                }),
                on_launch: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |i| {
                        defer_app(&acx, &e, move |a, cx| a.launch_new_chat(i, cx));
                    })
                },
            })),
            ActiveModal::CloseSession => self.closing_pane.as_ref().map(|pane| {
                render_close_session_modal(CloseSessionProps {
                    title: &pane.conversation_title(),
                    working: pane_is_working(pane),
                    theme: th,
                    lang,
                    on_cancel: cb_app(|a, cx| {
                        a.active_modal = ActiveModal::None;
                        cx.notify();
                    }),
                    on_confirm: cb_app(|a, cx| a.close_asked_session(cx)),
                })
            }),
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
                .key("ext-cfg-error-banner")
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
                                .key("ext-cfg-edit-btn")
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
                                .key("ext-cfg-rollback-btn")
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
            .key("karas-root-window")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .flex()
            .flex_row()
            .bg(th.ground_fill(&self.cfg))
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
                    if this.sidebar_context_menu.take().is_some() {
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
                    let new_w = win_w - gap - f32::from(ev.position.x);
                    if (this.inspector_width - new_w).abs() >= 1.0 {
                        this.inspector_width = new_w;
                        this.inspector_width = this.inspector_w(window);
                        cx.notify();
                    }
                } else if let Some(drag) = &this.column_drag {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.stop_resizing(window, cx);
                        return;
                    }
                    let new_w = drag.width_at(f32::from(ev.position.x));
                    if this.cfg.chat.width != new_w {
                        this.cfg.chat.width = new_w;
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
                            this.inspector_w(window) + gap
                        } else {
                            0.0
                        }
                        + if this.side_open { SIDE_CHAT_W } else { 0.0 };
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
                cx.listener(|this, _: &MouseUpEvent, window, cx| this.stop_resizing(window, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, window, cx| this.stop_resizing(window, cx)),
            );
        let ui_font = self.cfg.ui.font.trim();
        if !ui_font.is_empty() {
            root = root.font_family(crate::theme::font_family(ui_font));
        }
        if pane_gap > 0.0 {
            root = root.p(gpui::px(pane_gap));
        }
        // Next to the sidebar a header starts at `inset`, without it after the window's buttons
        // and the toggle.
        let sidebar_open = self.sidebar_open;
        let beside_toggle = move |header: gpui::Div, inset: f32| {
            with_fold("hdr-inset", sidebar_open, header, move |el, t| {
                let folded = SIDEBAR_TOGGLE_X + 36.0;
                el.pl(gpui::px(folded + (inset - folded) * t))
            })
        };
        let card = move |d: gpui::Div| {
            d.bg(canvas_bg).when(pane_gap > 0.0, |d| {
                d.rounded(gpui::px(10.0))
                    .border_1()
                    .border_color(th.border)
                    .overflow_hidden()
            })
        };
        let main_pane = card(div().flex_1().min_w_0().h_full().flex().flex_col())
            .map(|d| match topic_page {
                Some((topic_header, page)) => d
                    .child(beside_toggle(topic_header, 18.0))
                    .child(div().flex_1().min_h_0().w_full().flex().child(page)),
                None => d.child(beside_toggle(header, 14.0)).child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .flex_row()
                        .child(main_surface)
                        .child(side_dock),
                ),
            });

        let sb_w = (self.cfg.sidebar.width as f32).clamp(210.0, 380.0);
        let frame = if pane_gap > 0.0 { 1.0 } else { 0.0 };
        let sidebar = div()
            .h_full()
            .flex_shrink_0()
            .overflow_hidden()
            // As far from the edge as what is in the main pane, which has a border.
            .child(sidebar_el.when(pane_gap > 0.0, |d| {
                d.border_1().border_color(gpui::transparent_black())
            }));
        let sidebar = with_fold("sb-collapse-spring", self.sidebar_open, sidebar, move |el, t| {
            el.w(gpui::px(sb_w * t)).mr(gpui::px(pane_gap * t)).opacity(t.sqrt())
        });
        // It stays where it is while everything else moves.
        // One text for both ways: the tooltip stays open through a click.
        let tip = tr(lang, "Toggle sidebar", "切换侧边栏");
        let toggle = cb_app(|a, cx| {
            a.sidebar_open = !a.sidebar_open;
            cx.notify();
        });
        let sidebar_toggle = div()
            .absolute()
            .left(gpui::px(pane_gap + frame + SIDEBAR_TOGGLE_X))
            .top(gpui::px(pane_gap + frame + 8.0))
            .occlude()
            .child(
                sidebar_icon_btn("sb-toggle-btn", "icons/panel-left.svg", false, th)
                    .tooltip(tooltip_view(tip, Some("⌘B"), th))
                    .on_click(move |_, _, _| toggle()),
            );
        // A card of its own beside the conversation, with its button in the same corner whether it
        // is there or not.
        let panel = panel_shown.then(|| {
            // Without a gap between the cards a line has to do.
            let inner = inspector_inner
                .when(pane_gap == 0.0, |d| d.border_l_1().border_color(th.divider));
            let panel = div().h_full().flex_shrink_0().overflow_hidden().child(card(inner));
            with_fold("insp-collapse-spring", self.inspector_open, panel, move |el, t| {
                el.w(gpui::px(insp_w * t)).ml(gpui::px(pane_gap * t)).opacity(t.sqrt())
            })
        });
        let panel_toggle = panel_shown.then(|| {
            let toggle = cb_app(|a, cx| {
                a.inspector_open = !a.inspector_open;
                if a.inspector_open {
                    a.refresh_inspector(cx);
                }
                cx.notify();
            });
            let changed = self.inspector_snap.change_count() > 0;
            let tip = tr(lang, "Changes, files and browser", "改动、文件与浏览器");
            div()
                .absolute()
                .right(gpui::px(pane_gap + frame + 14.0))
                .top(gpui::px(pane_gap + frame + 8.0))
                .occlude()
                .child(
                    header_icon_btn(
                        "hdr-insp-toggle",
                        "icons/panel-right.svg",
                        self.inspector_open,
                        changed,
                        th,
                    )
                    .tooltip(tooltip_view(tip, Some("⌘⇧I"), th))
                    .on_click(move |_, _, _| toggle()),
                )
        });

        root.child(sidebar)
        .child(main_pane)
        .children(panel)
        .child(sidebar_toggle)
        .children(panel_toggle)
        .children(ext_err_banner)
        .children(modal_el.map(|el| leaving("modal-leaving", self.modal_leaving.is_some(), el)))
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
