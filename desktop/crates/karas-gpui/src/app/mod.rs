//! The window: what it shows, what is typed and clicked in it, and what follows from that. What
//! goes on in herdr-core, in the settings and in `workspace.json` arrives here as it happens.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use futures::future::{Either, select};
use futures::{FutureExt, StreamExt};
use gpui::{App, Context, Entity, FocusHandle, Focusable, Window, prelude::*};
use karas_core::review::review_drafts::NotedPicture;
use karas_core::agents::models::{AgentLaunch, load_agent_models_cached, refresh_agent_models};
use karas_core::agents::openui::OpenUiNode;
use karas_core::bots::workspace::{
    BotPartition, KarasBot, KarasWorkspaceFile, load_workspace, partition_bot_panes,
    update_workspace, workspace_path,
};
use karas_core::herdr::core_setup;
use karas_core::herdr::live;
use karas_core::herdr::watch;
use karas_core::herdr::{HerdrClient, HerdrPane, HerdrSnapshot};
use karas_core::remote::link::State;
use karas_core::review::starts::Starts;
use karas_core::sessions::activity::ActivityTracker;
use karas_core::sessions::outbox::{Attachment, Events, Outbox};
use karas_core::sessions::{Field, Sessions};
use karas_core::system::config::{
    KarasConfig, VersionRow, karas_config_dir, load_config_checked, load_state,
    load_version_history, settings_path,
};
use karas_core::system::i18n::{Lang, detect_lang, resolve_lang, tr};
use karas_core::transcript::{ChatItemKind, TranscriptStore};

mod archive;
mod commands;
mod composer;
pub mod core_host;
// What works it needs macOS, as its text system.
#[cfg(all(test, target_os = "macos"))]
mod e2e;
pub mod exits;
mod feed;
mod inspector;
mod launch;
mod notices;
mod page_notes;
pub mod phones;
mod picture_notes;
mod queue_edit;
mod reply_notes;
mod reviews;
mod scopes;
mod sends;
mod settings;
mod space_menu;
mod telling;
mod terminal_quote;
pub mod text_menu;
mod topics;
mod triggers;
pub mod updates;
mod view;
pub mod workspaces;

pub(crate) use notices::come_forward;

use archive::ArchiveState;
use space_menu::SpaceMenu;
use composer::DictationRun;
use core_host::CoreHost;
use exits::Exits;
use feed::{Feed, FeedSlot, SidePending};
use reviews::Reviews;
use scopes::Scopes;
use sends::{Asked, Origin, says_it_asks};
use telling::{About, Told};
use phones::PhonesState;
use picture_notes::Notes;
use topics::{TopicsState, bot_key};

use crate::chat::blocks::chat_find_match_scroll_index;
use crate::chat::column::ColumnDrag;
use crate::chat::composer_extras::{ComposerDraft, ComposerMemory};
use crate::chat::header::ActiveSurface;
use crate::chat::open_state::{OpenState, resolve_open};
use crate::chat::side_chat::side_font;
use crate::chat::todos::todos_key;
use crate::command::matching_slash_commands;
use crate::content::chat_selection::clear_selection;
use crate::content::markdown::openui_cards;
use crate::inspector::browser::BrowserPane;
use crate::inspector::changes::InspectorSnapshot;
use crate::inspector::files_panel::{InspectorTab, PickedLines};
use crate::picture::notes::{Desk, Mark};
use crate::picture::PictureViewer;
use crate::platform::fonts;
use crate::platform::macos_chrome::{hide_app, place_window_buttons, set_dock_badge};
use crate::platform::opening;
use crate::settings::settings_modal::SettingsPage;
use crate::sidebar::panes::{is_in_view, pane_needs_attention};
use crate::terminal::terminal_view::GhosttyTerminalView;
use crate::ui::background::{Background, Place};
use crate::ui::components::{InputEvent, KarasTextInput};
use crate::ui::theme::KarasTheme;

gpui::actions!(karas, [Quit]);

const DRAFTS_FILE: &str = "drafts.json";
const MAX_ATTACHMENTS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveModal {
    None,
    Settings,
    BotEditor,
    NewChat,
    CommandPalette,
    CloseSession,
    RenameSession,
    Quit,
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
    sessions: Sessions,
    active_pane_id: Option<String>,
    active_bot_id: Option<String>,
    surface: ActiveSurface,

    transcripts: Arc<TranscriptStore>,
    /// Where the turns of all sessions began.
    starts: Arc<Starts>,
    scopes: Scopes,
    feed: Feed,
    side_feed: Feed,
    /// Conversations shown recently, by pane id, so switching back is instant.
    feed_cache: HashMap<String, Feed>,
    feed_seq: u64,
    sidebar_active_row: Rc<Cell<Option<(gpui::Pixels, gpui::Pixels)>>>,
    spaces: SpaceMenu,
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
    /// What the open session asked when its screen was last read.
    asked: Option<Asked>,
    /// Sessions that ask something and don't say so, as a message to them found out. Only their
    /// screens tell when that is over. By address.
    unsaid: HashSet<String>,
    model_cache: HashMap<String, AgentLaunch>,
    refreshed_agents: HashSet<String>,
    activity: ActivityTracker,
    /// Karas is the app in front.
    window_active: bool,
    /// The window was closed, and hasn't been in front since.
    put_away: bool,
    /// Tags of the notifications that may still be there.
    notices: HashSet<String>,
    composer_mem: ComposerMemory,
    /// The drafts as they are on disk.
    saved_drafts: HashMap<String, ComposerDraft>,
    sidebar_open: bool,
    search_open: bool,
    sidebar_context_menu: Option<(String, f32, f32)>,
    text_menu: Option<Rc<text_menu::TextMenu>>,
    /// The session the close confirmation is about.
    closing_pane: Option<HerdrPane>,
    /// The address of the session that is being given a name.
    renaming: Option<String>,
    session_name_input: Entity<KarasTextInput>,
    cmd_held: bool,
    resizing_sidebar: bool,
    resizing_split: bool,
    resizing_inspector: bool,
    column_drag: Option<ColumnDrag>,
    /// How wide the conversation's column was when it was last drawn.
    chat_column: Rc<Cell<f32>>,
    split_ratio: f32,
    inspector_width: f32,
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
    palette_scroll: gpui::ScrollHandle,
    /// The messages that wait for their sessions, which phones change, too.
    outbox: Outbox,
    /// Messages on their way into a transcript, by pane id.
    sent: HashMap<String, Vec<feed::Sent>>,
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
    /// Lines of a change being picked to write about.
    picked: Option<PickedLines>,
    reviews: Reviews,
    /// Shown in place of the file tree.
    inspector_file: Option<PathBuf>,
    browser: Option<Entity<BrowserPane>>,

    side_open: bool,
    /// Snippets waiting to go with the next side question, by main pane id.
    side_quotes: HashMap<String, Vec<String>>,
    side_pending: HashMap<String, SidePending>,
    side_scroll: gpui::ScrollHandle,
    openui_form_state: HashMap<String, BTreeMap<String, serde_json::Value>>,
    submitted_openui: HashSet<String>,

    model_menu_open: bool,
    effort_menu_open: bool,
    attachments: Vec<Attachment>,
    /// The notes on pictures that go with what is in the composer.
    notes: Notes,
    /// Those of pages in the composer, as the browser gave them last while it takes notes.
    page_notes: Vec<NotedPicture>,
    told: Told,
    active_modal: ActiveModal,
    /// The settings were opened from the editor of a bot, which is there again after them.
    editor_waits: bool,
    /// What the last frame showed, to notice when it goes.
    modal_shown: ActiveModal,
    exits: Exits,
    viewer: Option<Entity<PictureViewer>>,
    /// Marks on pictures that go elsewhere than to a composer, until they are put there.
    picture_marks: HashMap<(Desk, String), Vec<Mark>>,
    /// What had the keyboard before the viewer took it.
    focus_before_viewer: Option<FocusHandle>,
    /// What had it before the search of the sidebar, unless that was the message.
    focus_before_search: Option<FocusHandle>,
    settings_page: SettingsPage,
    settings_page_seq: u64,
    settings_page_dir: f32,
    settings_versions_open: bool,
    jsonc_error: Option<String>,
    jsonc_saved_flash: bool,
    bot_draft: KarasBot,
    bot_is_new: bool,
    /// Where the bot in the editor keeps its memory, if it has one.
    bot_memory: Option<PathBuf>,
    /// The new session picker: the folder it starts in and the highlighted agent.
    new_chat_cwd: String,
    new_chat_sel: usize,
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
    archive: ArchiveState,
    phones: PhonesState,
    core: CoreHost,
    update: updates::Update,
    background: Background,
    /// Where the picture in the settings was taken hold of, and how it lay then.
    background_drag: Option<(gpui::Point<gpui::Pixels>, Place)>,
    _bg_tasks: Vec<gpui::Task<()>>,
}

impl KarasApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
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
        let theme = KarasTheme::resolve(&cfg, window.appearance()).with_fonts(&cfg, cx.text_system());
        window.set_background_appearance(KarasTheme::window_background_appearance(&cfg));
        let version_history = load_version_history();
        let (workspace, workspace_mtime) = load_workspace().unwrap_or_default();
        let herdr = HerdrClient::connect_default();
        let told = herdr.as_ref().and_then(|c| c.fetch_snapshot().ok()).unwrap_or_default();
        let sessions = Sessions::new(told, &workspace.workspaces);
        let snapshot = sessions.snapshot();

        let partition = partition_bot_panes(&workspace, &snapshot.panes);
        let activity = ActivityTracker::load();
        let shown = snapshot.panes.iter().find(|p| is_in_view(p, activity.workspace(), &partition));
        let active_pane_id = shown.or(snapshot.panes.first()).map(|p| p.id.clone());

        let terminal_view = cx.new(|cx| GhosttyTerminalView::new(herdr.clone(), &cfg, theme, cx));

        let composer_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, "", true, true);
            inp.takes_files = true;
            inp.font_size = cfg.chat.font_size as f32;
            inp.apply_theme(&theme);
            inp
        });
        let side_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, "", true, true);
            inp.font_size = side_font(&cfg.chat);
            inp.apply_theme(&theme);
            inp
        });
        let topic_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, "", true, true);
            inp.font_size = cfg.chat.font_size as f32;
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
        let space_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, "", false, true);
            inp.font_size = 12.5;
            inp.apply_theme(&theme);
            inp
        });
        cx.subscribe(&space_input, |this, _, ev, cx| this.on_space_search(ev, cx)).detach();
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
            inp.max_visible_lines = 16;
            inp.opens_at_start = true;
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
        let session_name_input = cx.new(|cx| {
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
        let sub_comp = cx.subscribe_in(&composer_input, window, |this, _, ev, window, cx| match ev {
            InputEvent::Submitted(_) => {
                let raw = this.composer_input.read(cx).text().to_string();
                let slash = matching_slash_commands(&raw);
                if !slash.is_empty() {
                    let idx = this.slash_idx.min(slash.len() - 1);
                    this.run_slash(slash[idx].command, window, cx);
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
                // What still waits comes before what was sent, unless one looks through that already.
                let looks_back = this.active_pane_id.as_ref().is_some_and(|id| this.composer_mem.looks_back(id));
                if !looks_back && this.edit_last_queued(window, cx) {
                    return;
                }
                if let Some(pid) = this.active_pane_id.clone()
                    && let Some(prev) = this.composer_mem.history_prev(&pid, &raw)
                {
                    this.composer_input.update(cx, |inp, cx| inp.set_text(prev, cx));
                }
            }
            InputEvent::UpFromStart => {
                this.edit_last_queued(window, cx);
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
                    let cmd = slash[idx].slash.to_string();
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
            InputEvent::NothingToUndo | InputEvent::NothingToDelete => {}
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
        let sub_palette = cx.subscribe_in(&palette_input, window, |this, _, ev, window, cx| match ev {
            InputEvent::Changed(_) => {
                this.palette_idx = 0;
                this.palette_scroll.set_offset(Default::default());
                cx.notify();
            }
            InputEvent::HistoryPrev => this.step_palette(-1, cx),
            InputEvent::HistoryNext => this.step_palette(1, cx),
            InputEvent::Submitted(_) => this.pick_from_palette(window, cx),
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
        cx.subscribe(&bot_name_input, |this, _, ev, cx| match ev {
            InputEvent::Submitted(_) => this.save_bot(cx),
            _ => cx.notify(),
        })
        .detach();
        cx.subscribe(&session_name_input, |this, _, ev, cx| {
            if let InputEvent::Submitted(_) = ev {
                this.rename_session(cx);
            }
        })
        .detach();
        Self::close_text_menu_on_keys(cx);
        let phones = PhonesState::new(&theme, window, cx);
        let archive = ArchiveState::default();
        let (outbox, outbox_events) = Outbox::open();
        let transcripts: Arc<TranscriptStore> = Arc::default();
        let (tell_start, mut started) = futures::channel::mpsc::unbounded();
        let starts = Starts::open(transcripts.clone(), move || {
            // Nobody listens once the window is gone.
            let _ = tell_start.unbounded_send(());
        });
        let starts = Arc::new(starts);
        cx.spawn(async move |this, cx| {
            while started.next().await.is_some() {
                let noted = this.update(cx, |app, cx| {
                    app.inspector_stale = true;
                    app.refresh_stale_inspector(cx);
                });
                if noted.is_err() {
                    break;
                }
            }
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
            sessions,
            active_pane_id,
            active_bot_id: None,
            surface: ActiveSurface::Chat,
            starts,
            scopes: Scopes::default(),
            transcripts,
            feed: Feed::default(),
            side_feed: Feed::default(),
            feed_cache: HashMap::new(),
            feed_seq: 0,
            sidebar_active_row: Rc::default(),
            spaces: SpaceMenu::new(space_input),
            chat_scroll_handle: gpui::ScrollHandle::new(),
            sidebar_scroll_handle: gpui::ScrollHandle::new(),
            model_list_scroll: gpui::ScrollHandle::new(),
            cached_git_branch: (String::new(), String::new()),
            chat_pinned_bottom: true,
            chat_follow_until: Rc::default(),
            chat_end: gpui::Pixels::ZERO,
            chat_visible_limit: 80,
            asked: None,
            unsaid: HashSet::new(),
            model_cache: HashMap::new(),
            refreshed_agents: HashSet::new(),
            activity,
            window_active: window.is_window_active(),
            put_away: false,
            notices: HashSet::new(),
            composer_mem: ComposerMemory::default(),
            saved_drafts: HashMap::new(),
            sidebar_open: true,
            search_open: false,
            sidebar_context_menu: None,
            text_menu: None,
            closing_pane: None,
            renaming: None,
            session_name_input,
            cmd_held: false,
            resizing_sidebar: false,
            resizing_split: false,
            resizing_inspector: false,
            column_drag: None,
            chat_column: Rc::default(),
            split_ratio: 0.54,
            inspector_width: 400.0,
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
            palette_scroll: gpui::ScrollHandle::new(),
            outbox,
            sent: HashMap::new(),
            inspector_open: false,
            inspector_tab: InspectorTab::Changes,
            inspector_expanded_dirs: HashSet::new(),
            inspector_snap: InspectorSnapshot::default(),
            inspector_seq: 0,
            inspector_stale: false,
            inspector_loaded_at: None,
            inspector_diffs_open: OpenState::new(),
            picked: None,
            reviews: Reviews::new(&theme, cx),
            inspector_file: None,
            browser: None,
            side_open: false,
            side_quotes: HashMap::new(),
            side_pending: HashMap::new(),
            side_scroll: gpui::ScrollHandle::new(),
            openui_form_state: HashMap::new(),
            submitted_openui: HashSet::new(),
            model_menu_open: false,
            effort_menu_open: false,
            attachments: Vec::new(),
            notes: Notes::default(),
            page_notes: Vec::new(),
            told: Told::default(),
            active_modal: ActiveModal::None,
            editor_waits: false,
            modal_shown: ActiveModal::None,
            exits: Exits::default(),
            viewer: None,
            picture_marks: HashMap::new(),
            focus_before_viewer: None,
            focus_before_search: None,
            settings_page: SettingsPage::Home,
            settings_page_seq: 0,
            settings_page_dir: 0.0,
            settings_versions_open: false,
            jsonc_error: None,
            jsonc_saved_flash: false,
            bot_draft: KarasBot::default(),
            bot_is_new: true,
            bot_memory: None,
            new_chat_cwd: String::new(),
            new_chat_sel: 0,
            starting_bots: HashMap::new(),
            start_model: String::new(),
            start_effort: String::new(),
            closed_cards: HashSet::new(),
            dictation: None,
            terminal_view,
            core: CoreHost::default(),
            update: updates::Update::default(),
            background: Background::default(),
            background_drag: None,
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
            topics: TopicsState::new(topic_input),
            archive,
            phones,
            _bg_tasks: Vec::new(),
        };

        app.refresh_feed(FeedSlot::Main, cx);
        app.ensure_active_models_loaded(cx);
        app.refresh_inspector(cx);
        app.listen_for_notices(window.window_handle(), cx);
        // Everything Karas does hangs on its window, also what goes on without anyone looking.
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            if !hide_app() {
                // Nothing would lead back to a hidden window.
                let may = this.update(cx, |app, cx| app.may_quit(window, cx)).unwrap_or(true);
                if may {
                    cx.quit();
                }
                return may;
            }
            let _ = this.update(cx, |app, _| app.put_away = true);
            false
        });
        cx.observe_window_activation(window, |app, window, _| {
            app.window_active = window.is_window_active();
            app.put_away &= !app.window_active;
        })
        .detach();

        let (tell, mut told) = futures::channel::mpsc::unbounded();
        let files = vec![settings_path(), workspace_path()];
        let watched = std::fs::create_dir_all(karas_config_dir()).map_err(Into::into).and_then(|()| {
            watch::watch(files, Duration::from_millis(30), move || {
                // Nobody listens once the window is gone.
                let _ = tell.unbounded_send(());
            })
        });
        if let Err(err) = &watched {
            log::error!("changed settings only count after a restart: {err:#}");
        }
        let watch_task = cx.spawn_in(window, async move |this, cx| {
            let _watch = watched;
            while told.next().await.is_some() {
                if this.update_in(cx, |app, window, cx| app.check_hot_reload(window, cx)).is_err() {
                    break;
                }
            }
        });
        app._bg_tasks.push(watch_task);

        app.start_watching(outbox_events, cx);
        app.tell_of_old_schedules(cx);
        app.follow_archive(cx);
        app.keep_up_to_date(cx);
        app.reach_paired_phones(cx);

        app.sync_traffic_lights(window);
        app.apply_language(cx);
        app
    }

    /// Follows herdr-core, the topics and the drafts for as long as the app is open.
    fn start_watching(
        &mut self,
        mut outbox: Events,
        cx: &mut Context<Self>,
    ) {
        self.reviews.load();
        self.saved_drafts = load_state(DRAFTS_FILE);
        self.composer_mem = ComposerMemory::with_drafts(self.saved_drafts.clone());
        self.load_notes(cx);
        // The first session is open already. Left as it is, its empty composer would take the place
        // of its draft.
        if let Some(key) = self.composer_key() {
            let draft = self.composer_mem.take_draft(&key);
            self.fill_composer(draft, cx);
        }
        let drafts_task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                if this.update(cx, |app, cx| app.persist_drafts(cx)).is_err() {
                    break;
                }
            }
        });
        self._bg_tasks.push(drafts_task);
        cx.on_app_quit(|app, cx| {
            app.persist_drafts(cx);
            app.transcripts.remove_copies();
            app.finish_update();
            async {}
        })
        .detach();

        let outbox_task = cx.spawn(async move |this, cx| {
            while let Some(event) = outbox.recv().await {
                if this.update(cx, |app, cx| app.heed_outbox(event, cx)).is_err() {
                    break;
                }
            }
        });
        self._bg_tasks.push(outbox_task);
        if let Some(why) = self.outbox.trouble() {
            self.say_for_long(why.in_lang(self.lang).to_string(), cx);
        }
        if let Some(why) = fonts::lacks_chinese().filter(|_| self.lang == Lang::Zh) {
            self.say_for_long(why.to_string(), cx);
        }

        let mut unopened = opening::listen();
        let opening_task = cx.spawn(async move |this, cx| {
            while let Some(unopened) = unopened.next().await {
                if this.update(cx, |app, cx| app.tell_unopened(unopened, cx)).is_err() {
                    break;
                }
            }
        });
        self._bg_tasks.push(opening_task);

        let (tell, mut told) = futures::channel::mpsc::unbounded();
        let queue = self.outbox.clone();
        let hear = move |update| {
            queue.take(&update);
            tell.unbounded_send(update).is_ok()
        };
        if let Err(err) = live::follow(hear) {
            log::error!("{err:#}");
            return;
        }
        let core_task = cx.spawn(async move |this, cx| {
            // The core's own word on its sessions, `None` while it is gone.
            let mut sessions: Option<HerdrSnapshot> = None;
            let mut looked_at = Instant::now();
            loop {
                // The core tells what changes in it at once, and the system which files do. For
                // the rest, such as the screen a question is on, one has to look.
                let look = cx.background_executor().timer(Duration::from_millis(900));
                let mut next = match select(told.next(), look).await {
                    Either::Left((None, _)) => break,
                    Either::Left((update, _)) => update,
                    Either::Right(_) => {
                        let needed = this.read_with(cx, |app, _| app.needs_look()).unwrap_or(true);
                        if !needed && looked_at.elapsed() < Duration::from_secs(5) {
                            continue;
                        }
                        None
                    }
                };
                looked_at = Instant::now();
                let mut updates = Vec::new();
                while let Some(update) = next {
                    updates.push(update);
                    next = told.next().now_or_never().flatten();
                }
                let Ok((client, active_id, transcripts, watched, agents, known, lang, knew, unsaid)) =
                    this.update(cx, |app, cx| {
                        for update in updates {
                            match update {
                                live::Update::Connected(client) => app.use_core(client, cx),
                                live::Update::Sessions(now) => sessions = Some(now),
                                live::Update::Doc(name) => app.topics.note_change(name.as_deref()),
                                live::Update::Lost => {
                                    sessions = None;
                                    app.sessions.lost();
                                    app.starts.lost();
                                }
                            }
                        }
                        (
                            app.herdr.clone(),
                            app.active_pane_id.clone(),
                            app.transcripts.clone(),
                            app.watched_sessions(),
                            app.agents_at_work(),
                            app.core.installed == Some(true),
                            app.lang,
                            app.asked.clone(),
                            app.asks_unsaid(),
                        )
                    })
                else {
                    break;
                };
                let mut snap = sessions.clone();
                let looked = cx
                    .background_executor()
                    .spawn(async move {
                        let (mut ended, mut asked, mut over) = (Vec::new(), None, None);
                        if let (Some(client), Some(snap)) = (&client, &mut snap) {
                            transcripts.mark_last_turns(&mut snap.panes);
                            ended = notices::find_ended(client, snap, watched, lang);
                            let open = snap.panes.iter().find(|p| Some(&p.id) == active_id.as_ref());
                            if let Some(pane) = open.filter(|pane| unsaid || says_it_asks(pane)) {
                                match Asked::look(client, pane) {
                                    Ok(Some(now)) => asked = Some(now),
                                    Ok(None) => over = Some(pane.address.clone()),
                                    // It asks what it did, for all one knows.
                                    Err(_) => asked = knew.clone(),
                                }
                            }
                        }
                        let agents = agents.map(|(path, ids)| {
                            let steps = TranscriptStore::last_steps(&path, &ids);
                            (path, steps)
                        });
                        let installed =
                            (snap.is_none() && !known).then(|| core_setup::find().is_some());
                        (snap, ended, (knew, asked, over), agents, installed)
                    })
                    .await;
                let res = this.update(cx, |app, cx| {
                    let (snap, ended, (knew, asked, over), agents, installed) = looked;
                    if let Some(snap) = snap {
                        app.take_sessions(snap, ended, cx);
                    }
                    app.core_polled(installed, cx);
                    app.take_asked(knew, asked, over);
                    if let Some((path, steps)) = agents {
                        app.take_agent_steps(&path, steps);
                    }
                    app.refresh_changed_topics(cx);
                    app.refresh_feed(FeedSlot::Main, cx);
                    app.refresh_feed(FeedSlot::Side, cx);
                    app.refresh_stale_inspector(cx);
                    cx.notify();
                });
                if res.is_err() {
                    break;
                }
            }
        });
        self._bg_tasks.push(core_task);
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
        self.sessions.snapshot().panes.iter().chain(&self.archive.open).find(|p| p.id == id)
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
        let first = self.sessions.snapshot().panes.iter().find_map(|p| p.local_folder());
        first.map(str::to_string).unwrap_or_else(|| {
            karas_core::platform::home_dir().map_or_else(|| "/".to_string(), |p| p.to_string_lossy().into_owned())
        })
    }

    /// What is being written belongs to this session, or to this bot if it has none yet.
    fn composer_key(&self) -> Option<String> {
        let bot = || self.active_bot_id.as_deref().map(bot_key);
        self.active_pane_id.clone().or_else(bot)
    }

    /// Notices what the last frame showed and this one doesn't, and keeps it for its way out.
    fn track_leaving(&mut self, cx: &mut Context<Self>) {
        self.modal_shown = self.active_modal;
        self.track_exits(cx);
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
        place_window_buttons(window, gpui::point(gpui::px(tl_x), gpui::px(tl_y)));
    }

    fn recompute_partition(&mut self) {
        /// How long a session counts as just started.
        const NEW_MS: i64 = 60_000;
        let panes = &self.sessions.snapshot().panes;
        let before = std::mem::replace(&mut self.partition, partition_bot_panes(&self.workspace, panes));
        // A worker that a bot just started is seen, even if the bot was folded.
        let since = chrono::Utc::now().timestamp_millis() - NEW_MS;
        let is_new = |id: &String| {
            !before.owned_panes.contains(id)
                && panes.iter().any(|p| p.id == *id && p.created_ms > since)
        };
        let started = self.partition.worker_panes_by_bot.iter().filter(|(_, ids)| ids.iter().any(is_new));
        self.expanded_bots.extend(started.map(|(bot, _)| bot.clone()));
        // Members' sessions are listed with their topic, not among the chats.
        let in_topics: Vec<String> = self.sessions.snapshot().panes
            .iter()
            .filter(|p| self.is_topic_session(p))
            .map(|p| p.id.clone())
            .collect();
        self.partition.owned_panes.extend(in_topics);
    }

    fn take_workspace(&mut self, wf: KarasWorkspaceFile, mtime: Option<SystemTime>, cx: &mut Context<Self>) {
        self.workspace = wf;
        self.workspace_mtime = mtime;
        self.sessions.arrange(&self.workspace.workspaces);
        self.recompute_partition();
        self.forget_gone_workspace();
        self.follow_open_archived(cx);
        self.heed_archive_asks(cx);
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
                self.take_workspace(wf, mtime, cx);
                true
            }
            Err(err) => {
                self.show_error(About::Other, tr(self.lang, "Not saved", "没有保存"), &err, cx);
                false
            }
        }
    }

    fn show_workspace_error(&mut self, err: &anyhow::Error, cx: &mut Context<Self>) {
        let failed = tr(self.lang, "Bots and workspaces can't be read", "机器人和工作区读不出来");
        self.show_error(About::Other, failed, err, cx);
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
        let Some(pane) = self.sessions.snapshot().panes.iter().find(|p| p.id == pane_id) else {
            return;
        };
        let name = name.unwrap_or_default();
        let address = pane.address.clone();
        self.sessions.change(&address, Field::Workspace, &name);
        self.forget_gone_workspace();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let to = address.clone();
            let put = cx
                .background_executor()
                .spawn(async move { client.set_workspace(&to, &name) })
                .await;
            if let Err(err) = put {
                let _ = this.update(cx, |app, cx| {
                    app.sessions.undo(&address, Field::Workspace);
                    app.forget_gone_workspace();
                    let failed = tr(app.lang, "It stays in its workspace", "没有移到那个工作区");
                    app.show_error(About::Session(format!("hc:{address}")), failed, &err, cx);
                });
            }
        })
        .detach();
    }

    /// What the core tells now, and which sessions it no longer lists because they ended by
    /// themselves.
    fn take_sessions(
        &mut self,
        told: HerdrSnapshot,
        ended: Vec<HerdrPane>,
        cx: &mut Context<Self>,
    ) {
        let put_away = self.workspace.sessions.iter().filter_map(|s| Some(s.kept()?.session.as_str()));
        self.starts.follow(&told.panes, &put_away.collect(), chrono::Utc::now().timestamp_millis());
        self.sessions.take(told, ended);
        self.sessions_changed(cx);
    }

    /// Brings everything that goes by the sessions up to date with them.
    fn sessions_changed(&mut self, cx: &mut Context<Self>) {
        // A side chat that ended before writing its question down will never show it.
        let sessions = &self.sessions;
        self.side_pending
            .retain(|_, p| p.address.as_ref().is_none_or(|a| sessions.is_side_chat(a)));
        self.note_activity(cx);
        let panes = &self.sessions.snapshot().panes;
        set_dock_badge(panes.iter().filter(|p| pane_needs_attention(p)).count());
        self.recompute_partition();
        self.forget_gone_workspace();
        self.follow_open_archived(cx);
        self.leave_gone_session(cx);
        // An agent started or left in the open terminal changes what is shown.
        self.sync_terminal(cx);
    }

    /// Opens another session if the open one isn't there anymore.
    fn leave_gone_session(&mut self, cx: &mut Context<Self>) {
        let gone = match &self.active_pane_id {
            Some(_) => self.active_pane().is_none(),
            None => self.active_bot_id.is_none(),
        };
        if gone {
            match self.first_session() {
                Some(next) => self.select_pane_internal(next, cx),
                None if self.active_pane_id.is_some() => {
                    self.stash_draft(cx);
                    self.composer_input.update(cx, |i, cx| i.clear(cx));
                    self.active_pane_id = None;
                }
                None => {}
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

    fn select_pane(&mut self, pane_id: String, cx: &mut Context<Self>) {
        self.leave_topic(cx);
        self.follow_session_to_workspace(&pane_id, cx);
        if self.active_pane_id.as_deref() == Some(pane_id.as_str()) {
            self.activity.mark_read(&pane_id);
            self.share_seen(cx);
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
            if self.sessions.snapshot().panes.iter().any(|p| p.id == target)
                && self.active_pane_id.as_deref() != Some(target.as_str())
            {
                if let Some(cur) = self.active_pane_id.clone() {
                    self.nav_fwd.push(cur);
                }
                self.follow_session_to_workspace(&target, cx);
                self.select_pane_internal(target, cx);
                return;
            }
        }
    }

    fn go_forward(&mut self, cx: &mut Context<Self>) {
        while let Some(target) = self.nav_fwd.pop() {
            if self.sessions.snapshot().panes.iter().any(|p| p.id == target)
                && self.active_pane_id.as_deref() != Some(target.as_str())
            {
                if let Some(cur) = self.active_pane_id.clone() {
                    self.nav_back.push(cur);
                }
                self.follow_session_to_workspace(&target, cx);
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
    fn keep_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(viewer) = &self.viewer {
            let viewer = viewer.read(cx).focus_handle(cx);
            if !viewer.is_focused(window) {
                let before = self.focus_before_viewer.take().or(window.focused(cx));
                // Something always: what it finds later may be a field of the viewer itself.
                self.focus_before_viewer = before.or_else(|| Some(self.focus_handle.clone()));
                window.focus(&viewer, cx);
            }
            return;
        }
        if let Some(before) = self.focus_before_viewer.take() {
            window.focus(&before, cx);
        }
        if self.active_modal != self.modal_shown {
            // A dialog that just opened is filled in from its first field.
            let first = match self.active_modal {
                // The picker is worked with keys, which the composer would take otherwise.
                ActiveModal::NewChat => Some(self.focus_handle.clone()),
                ActiveModal::BotEditor if self.bot_is_new => {
                    Some(self.bot_name_input.read(cx).focus_handle(cx))
                }
                // A field of the other one may have had it, and is gone.
                ActiveModal::BotEditor | ActiveModal::Settings if self.editor_waits => {
                    Some(self.focus_handle.clone())
                }
                ActiveModal::RenameSession => {
                    Some(self.session_name_input.read(cx).focus_handle(cx))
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
        let searches = self.search_open && self.sidebar_open;
        if !searches
            && let Some(before) = self.focus_before_search.take()
            && self.search_input.read(cx).focus_handle(cx).is_focused(window)
        {
            window.focus(&before, cx);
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
                        || self.focus_handle.is_focused(window)
                            && self.sidebar_context_menu.is_none()
                            && self.spaces.open.is_none()
                            && self.scopes.menu.is_none()
                }
                ActiveSurface::Chat => terminal.is_focused(window),
                ActiveSurface::Split => false,
            };
        let hidden_phone_field = self.is_in_hidden_phone_field(window, cx);
        if hidden_phone_field && self.active_modal != ActiveModal::None {
            return window.focus(&self.focus_handle, cx);
        }
        // It is still drawn for a moment, but what is typed isn't meant for it anymore.
        let in_closed_field = [
            (searches, &self.search_input),
            (self.chat_find_open, &self.chat_find_input),
            (self.model_menu_open, &self.model_search_input),
            (self.side_open, &self.side_input),
            (self.spaces.open.is_some(), &self.spaces.input),
        ]
        .iter()
        .any(|(open, input)| !open && input.read(cx).focus_handle(cx).is_focused(window));
        let spaces_closed = self.spaces.open.is_none() && std::mem::take(&mut self.spaces.has_keys);
        let scopes_closed = self.scopes.menu.is_none() && std::mem::take(&mut self.scopes.has_keys);
        let menu_closed = spaces_closed || scopes_closed;
        let stranded = misplaced
            || menu_closed && self.focus_handle.is_focused(window)
            || in_closed_field
            || hidden_phone_field
            || hidden_composer
            || self.is_in_hidden_review_field(window, cx)
            || window.focused(cx).is_none()
            || modal_closed
                && (self.focus_handle.is_focused(window)
                    || [
                        &self.palette_input,
                        &self.jsonc_input,
                        &self.font_search_input,
                        &self.bot_name_input,
                        &self.bot_prompt_input,
                        &self.session_name_input,
                    ]
                    .into_iter()
                    .any(|i| i.read(cx).focus_handle(cx).is_focused(window)));
        if stranded {
            let home = if shown == ActiveSurface::Terminal { terminal } else { composer };
            window.focus(&home, cx);
        }
    }

    fn select_pane_internal(&mut self, pane_id: String, cx: &mut Context<Self>) {
        if self.active_pane_id.as_deref() != Some(pane_id.as_str()) {
            self.stash_draft(cx);
        }
        let restored = self.composer_mem.take_draft(&pane_id);
        self.fill_composer(restored, cx);
        self.slash_idx = 0;
        // Opened by itself while the user is elsewhere, it stays news until they are back.
        if self.window_active {
            self.activity.mark_read(&pane_id);
            self.share_seen(cx);
        }

        // Its row shows, wherever it was opened from: a bot's own is the bot, a worker's is under it.
        let homes = &self.partition.home_pane_by_bot;
        self.active_bot_id = homes.iter().find(|(_, id)| **id == pane_id).map(|(bot, _)| bot.clone());
        let mut workers = self.partition.worker_panes_by_bot.iter();
        if let Some((bot, _)) = workers.find(|(_, ids)| ids.contains(&pane_id)) {
            self.expanded_bots.insert(bot.clone());
        }
        self.active_pane_id = Some(pane_id);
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
        self.scopes.picked = None;
        self.scopes.menu = None;
        self.picked = None;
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
            self.fill_composer(draft, cx);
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
            // Nothing runs in its terminal anymore.
            Some(pane) if pane.ended.is_some() || !pane.away.is_empty() => ActiveSurface::Chat,
            Some(pane) if !pane.has_agent() => ActiveSurface::Terminal,
            Some(_) => self.surface,
            None => ActiveSurface::Chat,
        }
    }

    /// Attaches the terminal to the shown session while it is on screen, and only then: an attached
    /// viewer decides the size other clients of the same terminal get.
    fn sync_terminal(&mut self, cx: &mut Context<Self>) {
        let shown = matches!(self.shown_surface(), ActiveSurface::Terminal | ActiveSurface::Split);
        let pane = shown.then(|| self.active_pane()).flatten();
        let addr = pane.map(|p| p.address.clone());
        let folder = pane.and_then(|p| p.local_folder()).map(str::to_string);
        self.terminal_view
            .update(cx, |tv, cx| tv.attach_pane(addr.as_deref(), folder.as_deref(), cx));
    }

    fn switch_surface(&mut self, surface: ActiveSurface, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_pane().is_some_and(|p| !p.has_agent() || p.ended.is_some()) || !self.is_awake(cx) {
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

    /// Folds or unfolds the open session's list of tasks.
    fn toggle_todos(&mut self, cx: &mut Context<Self>) {
        let Some(id) = &self.active_pane_id else { return };
        let key = todos_key(id);
        let open = resolve_open(&self.open_state, &key, false).0;
        self.open_state.insert(key, (!open, Instant::now()));
        cx.notify();
    }

    /// Files a session under a bot, or with `None` back among the chats.
    fn move_pane(&mut self, pane_id: String, bot_id: Option<String>, cx: &mut Context<Self>) {
        self.sidebar_context_menu = None;
        cx.notify();
        let Some(pane) = self.sessions.snapshot().panes.iter().find(|p| p.id == pane_id) else {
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

    fn ask_for_name(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        self.sidebar_context_menu = None;
        if let Some(pane) = self.sessions.snapshot().panes.iter().find(|p| p.id == pane_id) {
            self.renaming = Some(pane.address.clone());
            let name = pane.conversation_title();
            self.session_name_input.update(cx, |input, cx| {
                input.set_text(name, cx);
                input.select_all(cx);
            });
            self.active_modal = ActiveModal::RenameSession;
        }
        cx.notify();
    }

    /// Gives the session what was typed for a name. Without one its agent names it.
    fn rename_session(&mut self, cx: &mut Context<Self>) {
        self.active_modal = ActiveModal::None;
        cx.notify();
        let (Some(client), Some(address)) = (self.herdr.clone(), self.renaming.take()) else {
            return;
        };
        let name = self.session_name_input.read(cx).text().trim().to_string();
        self.sessions.change(&address, Field::Name, &name);
        cx.spawn(async move |this, cx| {
            let to = address.clone();
            let renamed =
                cx.background_executor().spawn(async move { client.rename(&to, &name) }).await;
            if let Err(err) = renamed {
                let _ = this.update(cx, |app, cx| {
                    app.sessions.undo(&address, Field::Name);
                    let failed = tr(app.lang, "It keeps its name", "名称没有改");
                    app.show_error(About::Session(format!("hc:{address}")), failed, &err, cx);
                });
            }
        })
        .detach();
    }

    /// Asks before ending a session's terminal.
    fn ask_to_close(&mut self, pane_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_context_menu = None;
        if self.sessions.is_ended(pane_id) {
            return self.close_ended(pane_id, cx);
        }
        if let Some(pane) = self.sessions.snapshot().panes.iter().find(|p| p.id == pane_id) {
            self.closing_pane = Some(pane.clone());
            self.active_modal = ActiveModal::CloseSession;
            // So that Enter answers this instead of sending what is in the composer.
            window.focus(&self.focus_handle, cx);
        }
        cx.notify();
    }

    /// Whether Karas can go without anyone missing it. Else it asks first.
    fn may_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.missed_when_quit().is_empty() {
            return true;
        }
        self.active_modal = ActiveModal::Quit;
        // So that Enter answers this.
        window.focus(&self.focus_handle, cx);
        cx.notify();
        false
    }

    /// What stops with Karas that someone may count on.
    fn missed_when_quit(&self) -> Vec<String> {
        let waiting = self.outbox.waiting().len();
        let phones = self.phones.list().iter().filter(|phone| phone.state == State::Connected).count();
        let one = |count: usize, one: &'static str, more: &'static str| {
            if count == 1 { one.to_string() } else { format!("{count} {more}") }
        };
        let mut missed = Vec::new();
        if waiting > 0 {
            missed.push(match self.lang {
                Lang::Zh => format!("{waiting} 个会话还有消息在排队，重新打开后才会发出。"),
                Lang::En => format!(
                    "{} waiting messages, which go once Karas is open again.",
                    one(waiting, "One session has", "sessions have")
                ),
            });
        }
        if phones > 0 {
            missed.push(match self.lang {
                Lang::Zh => format!("{phones} 台手机或电脑正连着，退出后会断开。"),
                Lang::En => format!("{} connected and will be cut off.", one(phones, "One phone or computer is", "phones and computers are")),
            });
        }
        missed
    }

    fn close_asked_session(&mut self, cx: &mut Context<Self>) {
        self.active_modal = ActiveModal::None;
        cx.notify();
        let (Some(client), Some(pane)) = (self.herdr.clone(), &self.closing_pane) else {
            return;
        };
        let (outbox, address) = (self.outbox.clone(), pane.address.clone());
        let about = About::Session(pane.id.clone());
        cx.spawn(async move |this, cx| {
            let closed = cx
                .background_executor()
                .spawn(async move { outbox.close(&client, &address) })
                .await;
            if let Err(err) = closed {
                let _ = this.update(cx, |app, cx| {
                    app.show_error(about, tr(app.lang, "It wasn't closed", "没有关闭"), &err, cx);
                });
            }
        })
        .detach();
    }

    fn set_block_open(&mut self, key: String, open: bool, cx: &mut Context<Self>) {
        self.open_state.insert(key, (open, Instant::now()));
        if open {
            // Read what was unfolded, don't get pulled to the end by the next message.
            self.chat_pinned_bottom = false;
        }
        cx.notify();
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
}

impl Focusable for KarasApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// The address of the session whose pane has this id.
fn address_in(pane_id: &str) -> &str {
    pane_id.strip_prefix("hc:").unwrap_or(pane_id)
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

/// Makes callbacks for views of what is to be done with the app.
fn app_callbacks<'a>(
    entity: &'a Entity<KarasApp>,
    acx: &'a gpui::AsyncApp,
) -> impl Fn(fn(&mut KarasApp, &mut Context<KarasApp>)) -> Arc<dyn Fn()> + 'a {
    move |f| {
        let (e, acx) = (entity.clone(), acx.clone());
        Arc::new(move || defer_app(&acx, &e, f))
    }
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

