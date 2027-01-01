//! The chat's header, its feed of messages and steps, the list of tasks, and the composer with its
//! model and effort pickers.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, TimeZone, Utc};
use gpui::{
    Animation, AnimationExt, AnyElement, App, CursorStyle, Div, ElementId, Entity, ExternalPaths,
    FontWeight, ImageSource, MouseButton, ObjectFit, RenderImage, ScrollDelta, ScrollHandle,
    SharedString, Window, canvas, div, hsla, img, prelude::*, px, relative,
};
use karas_core::agents::models::{AgentLaunch, compact_tokens};
use karas_core::agents::openui::parse_openui_echo;
use karas_core::bots::briefing::{MISSING, MISSING_ZH, STALE, STALE_ZH};
use karas_core::bots::workspace::{KarasBot, KarasWorkspaceFile};
use karas_core::herdr::{Ended, HerdrPane, HerdrSnapshot};
use karas_core::review::Review;
use karas_core::review::review_drafts::{Base, NotedPicture};
use karas_core::sessions::outbox::{Attachment, View};
use karas_core::sessions::prompt::PendingPrompt;
use karas_core::sessions::sender::Sender;
use karas_core::system::config::KarasConfig;
use karas_core::system::i18n::{Lang, tr};
use karas_core::transcript::{ChatItem, ChatItemKind, SentBy, TranscriptSnapshot};
use crate::app::core_host::CoreNotice;
use crate::app::exits::Exits;
use crate::chat::column::{COLUMN_PAD, Place, column_edges, keep_place};
use crate::chat::composer_extras::{
    ComposerDraft, render_attachment_strip, render_file_mention_popover,
    render_prompt_queue_strip, render_slash_popover,
};
use crate::chat::notes_view::{Changed, NotesAct, NotesCard, OnNotes, composer_notes, file_chip, own_images, removed_notes};
use crate::chat::steps::Steps;
use crate::chat::trigger_card::{TriggerCard, trigger_group};
use crate::command::Command;
use crate::content::chat_selection::{
    Surface, selectable_cover, selectable_message, selectable_plain_text, selection_surface,
};
use crate::content::image_cache::load_any_image_ref;
use crate::content::markdown::{
    LETTER_LINE, MarkdownRenderCtx, letter_start, render_markdown_message,
};
use crate::content::rich_media::LightboxItem;
use crate::content::selection_bar::{SelectionAction, render_selection_bar};
use crate::inspector::review_view::{OnReview, ReviewCard, ReviewText, card_group};
use crate::sidebar::{pane_is_working, pane_needs_attention, render_agent_mark, render_bot_avatar};
use crate::ui::components::{KarasTextInput, floating, menu_row, status_dot, svg_icon};
use crate::ui::copy_button::{Copied, CopyButton};
use crate::ui::mark::Key;
use crate::ui::motion::{
    HoverFade, REVEAL_CLOSE, Reveal, SegmentedItem, come_and_go, ease_out_expo,
    render_overlay_scrollbar, rise_in, rotating_chevron, segmented_pill_control, tooltip_view,
    with_fold,
};
use crate::ui::notice_bar::notice_bar;
use crate::ui::status::{Status, status_mark};

fn format_elapsed_mmss(secs: u64) -> String {
    let m = secs / 60;
    let s = secs % 60;
    format!("{m}:{s:02}")
}

/// The transcript reader's own notices, in the interface language.
pub(crate) fn notice_label(text: &str, lang: Lang) -> &str {
    match text {
        "Context compacted" => tr(lang, "Context compacted", "上下文已压缩"),
        "Interrupted" => tr(lang, "Interrupted", "已中断"),
        STALE => tr(lang, STALE, STALE_ZH),
        MISSING => tr(lang, MISSING, MISSING_ZH),
        _ => text,
    }
}

/// What the agent is at, where no step says so itself. `turn_secs` is for how long it has worked.
fn live_status(items: &[ChatItem], turn_secs: u64) -> Status {
    let said = |it: &&ChatItem| {
        matches!(it.kind, ChatItemKind::Assistant { .. } | ChatItemKind::User { .. })
    };
    let mut since = items.iter().rev().take_while(|it| !said(it));
    if since.any(|it| matches!(it.kind, ChatItemKind::Thinking { .. })) {
        return Status::Think;
    }
    // What was said before this turn isn't what it writes now.
    let writes = items.last().is_some_and(|it| {
        matches!(it.kind, ChatItemKind::Assistant { .. })
            && DateTime::parse_from_rfc3339(&it.time)
                .is_ok_and(|at| (Utc::now() - at.to_utc()).num_seconds() <= turn_secs as i64)
    });
    if writes { Status::Write } else { Status::Work }
}

fn live_label(status: Status, lang: Lang) -> &'static str {
    match status {
        Status::Think => tr(lang, "Thinking…", "思考中…"),
        Status::Write => tr(lang, "Writing…", "正在写…"),
        Status::Ask => tr(lang, "Waiting for your answer", "等你回答"),
        _ => tr(lang, "Working…", "执行中…"),
    }
}

fn waiting_label(background: usize, lang: Lang) -> SharedString {
    match (background, lang) {
        (n, Lang::Zh) => format!("等待 {n} 个后台任务").into(),
        (1, _) => "Waiting for a background task".into(),
        (n, _) => format!("Waiting for {n} background tasks").into(),
    }
}
use crate::ui::theme::{KarasTheme, font_family, with_alpha};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveSurface {
    #[default]
    Chat,
    Split,
    Terminal,
}

pub struct ChatHeaderProps<'a> {
    pub pane: Option<&'a HerdrPane>,
    pub bot: Option<&'a KarasBot>,
    pub surface: ActiveSurface,
    pub inspector_open: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub on_nav_back: Arc<dyn Fn() + 'static>,
    pub on_nav_forward: Arc<dyn Fn() + 'static>,
    pub on_switch_surface: Arc<dyn Fn(ActiveSurface) + 'static>,
    /// What is said here, as there is no composer to say it above.
    pub notice: Option<AnyElement>,
}

/// Unified 28x28 borderless ghost icon button shared across header chrome (matching sidebar buttons).
pub fn header_icon_btn(
    id: &'static str,
    icon: &'static str,
    active: bool,
    show_dot: bool,
    th: KarasTheme,
) -> gpui::Stateful<Div> {
    let dot_col: gpui::Hsla = if th.dark {
        gpui::rgb(0xC88D6E).into()
    } else {
        gpui::rgb(0xC27850).into()
    };
    div()
        .key(id)
        .relative()
        .size(px(28.0))
        .rounded(px(7.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::PointingHand)
        .bg(if active {
            th.selected
        } else {
            hsla(0.0, 0.0, 0.0, 0.0)
        })
        .hover(move |s| s.bg(th.hover))
        .active(|s| s.opacity(0.68))
        .child(svg_icon(
            icon,
            14.5,
            if active { th.fg } else { th.muted_fg },
        ))
        .when(show_dot, |d| {
            d.child(
                div()
                    .absolute()
                    .top(px(5.0))
                    .right(px(5.0))
                    .size(px(5.5))
                    .rounded(px(99.0))
                    .bg(dot_col),
            )
        })
}

fn history_nav_btn(
    id: &'static str,
    icon: &'static str,
    enabled: bool,
    th: KarasTheme,
) -> gpui::Stateful<Div> {
    div()
        .key(id)
        .size(px(24.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .opacity(if enabled { 0.65 } else { 0.22 })
        .when(enabled, |d| {
            d.cursor(CursorStyle::PointingHand)
                .hover(move |s| s.opacity(1.0).bg(th.hover))
                .active(|s| s.opacity(0.45))
        })
        .child(svg_icon(icon, 13.5, th.fg))
}

pub fn render_chat_header(p: ChatHeaderProps<'_>) -> Div {
    let th = p.theme;
    let lang = p.lang;
    let on_back = p.on_nav_back.clone();
    let on_fwd = p.on_nav_forward.clone();
    let on_surf = p.on_switch_surface.clone();
    let title = if let Some(bot) = p.bot {
        bot.name.clone()
    } else if let Some(pane) = p.pane {
        pane.conversation_title()
    } else {
        tr(lang, "Karas", "Karas").to_string()
    };

    let folder_name = if p.bot.is_some() {
        String::new()
    } else {
        p.pane
            .and_then(|pn| {
                if !pn.workspace_label.is_empty() {
                    Some(pn.workspace_label.clone())
                } else {
                    std::path::Path::new(&pn.cwd)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                }
            })
            .unwrap_or_default()
    };

    // Lower above a terminal, whose first row needs no distance from it. What is in it stays level
    // with the window's buttons.
    let cut = if p.surface == ActiveSurface::Chat { 0.0 } else { 6.0 };
    div()
        .h(px(44.0 - cut))
        .pt(px(cut))
        .pr(px(14.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .window_control_area(gpui::WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |ev, window, _| {
            if ev.click_count == 2 {
                window.titlebar_double_click();
            }
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .min_w_0()
                .flex_1()
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(1.0))
                        .mr(px(4.0))
                        .flex_shrink_0()
                        .child(
                            history_nav_btn("hdr-nav-back", "icons/chevron-left.svg", p.can_go_back, th)
                                .tooltip(tooltip_view(tr(lang, "Back", "后退"), Some(Command::Back.shortcut()), th))
                                .when(p.can_go_back, |d| {
                                    d.on_click(move |_, _, _| on_back())
                                }),
                        )
                        .child(
                            history_nav_btn("hdr-nav-fwd", "icons/chevron-right.svg", p.can_go_forward, th)
                                .tooltip(tooltip_view(tr(lang, "Forward", "前进"), Some(Command::Forward.shortcut()), th))
                                .when(p.can_go_forward, |d| {
                                    d.on_click(move |_, _, _| on_fwd())
                                }),
                        ),
                )
                .when(!folder_name.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(13.0))
                            .line_height(relative(1.0))
                            .text_color(with_alpha(th.muted_fg, 0.85))
                            .whitespace_nowrap()
                            .child(folder_name),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .line_height(relative(1.0))
                            .text_color(with_alpha(th.muted_fg, 0.40))
                            .child("/"),
                    )
                })
                .child(
                    div()
                        .min_w_0()
                        .text_size(px(13.0))
                        .line_height(relative(1.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.fg)
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(title),
                ),
        )
        .children(p.notice)
        .child({
            let active_seg = match p.surface {
                ActiveSurface::Chat => 0,
                ActiveSurface::Split => 1,
                ActiveSurface::Terminal => 2,
            };
            let on_pick_seg = Arc::new(move |idx: usize| {
                let next = match idx {
                    0 => ActiveSurface::Chat,
                    1 => ActiveSurface::Split,
                    _ => ActiveSurface::Terminal,
                };
                on_surf(next);
            });
            let modes = segmented_pill_control(
                "hdr-mode-thumb",
                vec![
                    SegmentedItem {
                        id: "hdr-mode-chat".into(),
                        icon: Some("icons/message-square.svg"),
                        label: None,
                        tooltip: Some((SharedString::from(tr(lang, "Chat view", "对话视图")), None)),
                    },
                    SegmentedItem {
                        id: "hdr-mode-split".into(),
                        icon: Some("icons/columns-2.svg"),
                        label: None,
                        tooltip: Some((
                            SharedString::from(tr(lang, "Split Chat & Terminal", "分屏对照")),
                            Some(Command::SplitView.shortcut()),
                        )),
                    },
                    SegmentedItem {
                        id: "hdr-mode-term".into(),
                        icon: Some("icons/terminal.svg"),
                        label: None,
                        tooltip: Some((
                            SharedString::from(tr(lang, "Ghostty Terminal", "原生终端")),
                            Some(Command::Terminal.shortcut()),
                        )),
                    },
                ],
                active_seg,
                30.0,
                28.0,
                th,
                on_pick_seg,
            );
            // The panel's button lies over this until the panel is there to have it.
            let has_agent = p.pane.is_some_and(HerdrPane::has_agent);
            let room = if has_agent { 41.0 } else { 28.0 };
            let beside_button = div()
                .h(px(28.0))
                .flex_shrink_0()
                .overflow_hidden()
                .flex()
                .items_center()
                .when(has_agent, |d| {
                    d.child(
                        div()
                            .w(px(1.0))
                            .h(px(14.0))
                            .mx(px(4.0))
                            .flex_shrink_0()
                            .bg(with_alpha(th.divider, 0.7)),
                    )
                });
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .flex_shrink_0()
                // Without an agent there is only the terminal.
                .when(has_agent, |d| d.child(modes))
                .child(with_fold("hdr-insp-room", p.inspector_open, beside_button, move |el, t| {
                    el.w(px(room * (1.0 - t)))
                }))
        })
}

// =========================================================================
// Chat Feed + Collapsible Activity Groups + Composer + Model/Effort Popovers
// =========================================================================

fn dictate_button(
    on: bool,
    hold: bool,
    on_dictate: Arc<dyn Fn(bool) + 'static>,
    th: KarasTheme,
    lang: Lang,
) -> AnyElement {
    let label = match (on, hold) {
        (true, true) => tr(lang, "Release to finish", "松开结束"),
        (true, false) => tr(lang, "Stop dictating", "停止听写"),
        (false, true) => tr(lang, "Hold to talk", "按住说话"),
        (false, false) => tr(lang, "Dictate", "语音听写"),
    };
    let button = div()
        .key("cmp-dictate-btn")
        .size(px(26.0))
        .flex_shrink_0()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::PointingHand)
        .bg(if on { with_alpha(th.danger, 0.16) } else { hsla(0.0, 0.0, 0.0, 0.0) })
        .when(!on, |d| d.hover(move |s| s.bg(th.hover)))
        .tooltip(tooltip_view(label, None, th))
        .child(svg_icon("icons/mic.svg", 13.5, if on { th.danger } else { th.muted_fg }));
    if hold {
        let (start, stop, stop_out) = (on_dictate.clone(), on_dictate.clone(), on_dictate);
        button
            .on_mouse_down(MouseButton::Left, move |_, _, _| start(true))
            .on_mouse_up(MouseButton::Left, move |_, _, _| stop(false))
            .on_mouse_up_out(MouseButton::Left, move |_, _, _| stop_out(false))
            .into_any_element()
    } else {
        button.on_click(move |_, _, _| on_dictate(!on)).into_any_element()
    }
}

pub struct ChatBodyCallbacks {
    pub on_notes: OnNotes,
    /// Folds or unfolds a block: its key, and whether it is to be open.
    pub on_set_open: Arc<dyn Fn(String, bool) + 'static>,
    pub on_toggle_todos: Arc<dyn Fn() + 'static>,
    pub on_send: Arc<dyn Fn() + 'static>,
    pub on_interrupt: Arc<dyn Fn() + 'static>,
    /// Takes the session whose program ended out of the list.
    pub on_close_ended: Arc<dyn Fn() + 'static>,
    /// Goes to another session, by its id.
    pub on_open_session: Arc<dyn Fn(String) + 'static>,
    pub on_attach_file: Arc<dyn Fn() + 'static>,
    /// Starts dictating into the composer, or with `false` stops.
    pub on_dictate: Arc<dyn Fn(bool) + 'static>,
    pub on_remove_attachment: Arc<dyn Fn(usize) + 'static>,
    pub on_toggle_model_menu: Arc<dyn Fn() + 'static>,
    pub on_select_model: Arc<dyn Fn(String) + 'static>,
    pub on_toggle_effort_menu: Arc<dyn Fn() + 'static>,
    pub on_select_effort: Arc<dyn Fn(String) + 'static>,
    pub on_openui_change: Arc<dyn Fn(String, String, serde_json::Value) + 'static>,
    pub on_openui_submit:
        Arc<dyn Fn(String, usize, Option<String>, String, BTreeMap<String, serde_json::Value>) + 'static>,
    pub on_open_lightbox: Arc<dyn Fn(LightboxItem) + 'static>,
    pub on_close_notice: Arc<dyn Fn() + 'static>,
    pub on_new_chat_cta: Arc<dyn Fn() + 'static>,
    pub on_core_action: Arc<dyn Fn() + 'static>,
    pub on_open_terminal: Arc<dyn Fn() + 'static>,
    pub on_load_earlier: Arc<dyn Fn() + 'static>,
    pub on_jump_to_latest: Arc<dyn Fn() + 'static>,
    pub on_feed_scroll: Arc<dyn Fn() + 'static>,
    pub on_answer_prompt: Arc<dyn Fn(usize) + 'static>,
    pub on_submit_prompt: Arc<dyn Fn() + 'static>,
    pub on_cancel_prompt: Arc<dyn Fn() + 'static>,
    pub on_compact_context: Arc<dyn Fn() + 'static>,
    pub on_pick_slash_cmd: Arc<dyn Fn(Command) + 'static>,
    pub on_find_prev: Arc<dyn Fn() + 'static>,
    pub on_find_next: Arc<dyn Fn() + 'static>,
    pub on_find_close: Arc<dyn Fn() + 'static>,
    pub on_quote_message: Arc<dyn Fn(String) + 'static>,
    pub on_quote_selection: Arc<dyn Fn() + 'static>,
    pub on_side_chat_selection: Arc<dyn Fn() + 'static>,
    pub on_resend_message: Arc<dyn Fn(String) + 'static>,
    pub on_wheel_up: Arc<dyn Fn() + 'static>,
    pub on_drop_paths: Arc<dyn Fn(Vec<PathBuf>) + 'static>,
    /// These get the id of the queued message.
    pub on_send_queued_now: Arc<dyn Fn(String) + 'static>,
    pub on_remove_queued: Arc<dyn Fn(String) + 'static>,
    pub on_edit_queued: Arc<dyn Fn(String) + 'static>,
    pub on_review: OnReview,
    pub on_resume_queue: Arc<dyn Fn() + 'static>,
    pub on_pick_file_mention: Arc<dyn Fn(String) + 'static>,
    /// An edge of the column was pressed: which side, where, and how often it was clicked.
    pub on_press_edge: Arc<dyn Fn(f32, f32, usize) + 'static>,
}
pub struct ChatBodyProps<'a> {
    pub cfg: &'a KarasConfig,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub svg_renderer: gpui::SvgRenderer,
    /// Why there are no sessions to show.
    pub core: Option<CoreNotice>,
    pub pane: Option<&'a HerdrPane>,
    pub bot: Option<&'a KarasBot>,
    /// Where those are found who sent it something.
    pub sessions: &'a HerdrSnapshot,
    pub workspace: &'a KarasWorkspaceFile,
    pub transcript: &'a TranscriptSnapshot,
    /// The messages that were sent but aren't in the transcript yet, by their ids.
    pub sent: &'a [(&'a str, &'a str)],
    /// Its first read is still running, so an empty transcript isn't final.
    pub transcript_loading: bool,
    /// Changes when another conversation is shown, to fade it in.
    pub shown_seq: u64,
    pub launch: &'a AgentLaunch,
    pub chat_scroll_handle: gpui::ScrollHandle,
    pub model_list_scroll: gpui::ScrollHandle,
    pub cached_git_branch: Option<&'a str>,
    pub chat_pinned_bottom: bool,
    /// How wide the column was when it was last drawn.
    pub column: Rc<Cell<f32>>,
    /// It is being made wider or narrower.
    pub column_dragged: bool,
    pub visible_limit: usize,
    pub pending_prompt: Option<&'a PendingPrompt>,
    pub exits: &'a Exits,
    pub open_state: &'a OpenState,
    pub agent_steps: &'a HashMap<String, karas_core::transcript::ToolCall>,
    pub running_commands: &'a HashMap<String, karas_core::transcript::Commands>,
    pub openui_form_state: &'a HashMap<String, BTreeMap<String, serde_json::Value>>,
    pub submitted_openui: &'a HashSet<String>,
    pub composer_input: Entity<KarasTextInput>,
    pub composer_has_text: bool,
    pub composer_focused: bool,
    pub dictating: bool,
    pub working_elapsed_secs: Option<u64>,
    /// It was told something, which its status doesn't show yet.
    pub told: bool,
    pub model_search_input: Entity<KarasTextInput>,
    pub model_search_query: &'a str,
    pub model_menu_open: bool,
    pub effort_menu_open: bool,
    pub attachments: &'a [Attachment],
    pub notes: &'a [NotedPicture],
    /// What they change, if they were sent before.
    pub follows: Option<&'a Base>,
    /// The pictures of notes that were sent, by the message.
    pub noted: &'a HashMap<String, Vec<NotedPicture>>,
    pub find_open: bool,
    pub find_input: Entity<KarasTextInput>,
    pub find_query: &'a str,
    pub find_active_idx: usize,
    /// The message whose button says what became of copying it.
    pub copied: Option<(&'a str, Copied)>,
    pub queue: &'a View,
    /// What was written for a session that has ended by now.
    pub unsent: Option<ComposerDraft>,
    pub cb: ChatBodyCallbacks,
}

impl ChatBodyProps<'_> {
    fn copied(&self, id: &str) -> Option<Copied> {
        self.copied.filter(|(message, _)| *message == id).map(|(_, copied)| copied)
    }
}

/// What the reader folded or unfolded by hand, and when, by block key. Anything not in here
/// follows the settings.
pub type OpenState = HashMap<String, (bool, Instant)>;

/// Whether a block is open, and whether it needs its content: also while it is still closing.
pub(crate) fn resolve_open(state: &OpenState, key: &str, default_open: bool) -> (bool, bool) {
    match state.get(key) {
        Some(&(open, at)) => (open, open || at.elapsed() < REVEAL_CLOSE),
        None => (default_open, default_open),
    }
}

/// The key of a session's list of tasks among what is folded or unfolded.
pub(crate) fn todos_key(pane_id: &str) -> String {
    format!("todos-{pane_id}")
}

fn is_todo_done(status: &str) -> bool {
    matches!(status, "completed" | "done")
}

enum FeedBlock<'a> {
    Single(&'a ChatItem),
    ActivityGroup {
        key: String,
        items: Vec<&'a ChatItem>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FindMatchState {
    None,
    Matched,
    Active,
}

fn block_matches_query(block: &FeedBlock<'_>, needle_lower: &str) -> bool {
    match block {
        FeedBlock::Single(item) => match &item.kind {
            ChatItemKind::User { sender: Some(SentBy::Trigger(event)), .. } => {
                let said = [&event.trigger, &event.prompt, &event.text];
                said.iter().any(|said| said.to_lowercase().contains(needle_lower))
            }
            ChatItemKind::User { text, .. }
            | ChatItemKind::Assistant { text }
            | ChatItemKind::Notice { text }
            | ChatItemKind::Error { text } => text.to_lowercase().contains(needle_lower),
            _ => false,
        },
        FeedBlock::ActivityGroup { items, .. } => items.iter().any(|it| match &it.kind {
            ChatItemKind::Thinking { text } => text.to_lowercase().contains(needle_lower),
            ChatItemKind::Tool(tc) => {
                tc.name.to_lowercase().contains(needle_lower)
                    || tc.summary.to_lowercase().contains(needle_lower)
                    || tc
                        .result
                        .as_deref()
                        .is_some_and(|r| r.to_lowercase().contains(needle_lower))
            }
            _ => false,
        }),
    }
}

fn group_chat_items(items: &[ChatItem]) -> Vec<FeedBlock<'_>> {
    let mut blocks = Vec::new();
    let mut pending: Vec<&ChatItem> = Vec::new();
    for item in items {
        match &item.kind {
            ChatItemKind::Thinking { .. } | ChatItemKind::Tool(_) => {
                pending.push(item);
            }
            _ => {
                if !pending.is_empty() {
                    let key = format!("grp-{}", pending[0].id);
                    blocks.push(FeedBlock::ActivityGroup {
                        key,
                        items: std::mem::take(&mut pending),
                    });
                }
                blocks.push(FeedBlock::Single(item));
            }
        }
    }
    if !pending.is_empty() {
        let key = format!("grp-{}", pending[0].id);
        blocks.push(FeedBlock::ActivityGroup {
            key,
            items: pending,
        });
    }
    blocks
}

/// Computes the exact direct-child index inside `chat-feed-scroll` for the active `Cmd+F` match
/// so `ScrollHandle::scroll_to_item(idx)` scrolls the matching message straight into view.
pub fn chat_find_match_scroll_index(
    items: &[ChatItem],
    total_items: usize,
    visible_limit: usize,
    query: &str,
    active_idx: usize,
) -> Option<usize> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return None;
    }
    let total_mem = items.len();
    let all_blocks = group_chat_items(items);
    let block_cap = (visible_limit / 2).max(28);
    let block_start = all_blocks.len().saturating_sub(block_cap);
    let older_in_mem: usize = all_blocks[..block_start]
        .iter()
        .map(|b| match b {
            FeedBlock::Single(_) => 1,
            FeedBlock::ActivityGroup { items, .. } => items.len(),
        })
        .sum();
    let older_count = older_in_mem + total_items.saturating_sub(total_mem);
    let blocks: Vec<FeedBlock<'_>> = all_blocks.into_iter().skip(block_start).collect();
    let matches: Vec<usize> = blocks
        .iter()
        .enumerate()
        .filter_map(|(idx, blk)| block_matches_query(blk, &needle).then_some(idx))
        .collect();
    if matches.is_empty() {
        return None;
    }
    let matched_block_idx = matches[active_idx % matches.len()];
    let offset = usize::from(older_count > 0);
    Some(offset + matched_block_idx)
}

fn markdown_ctx<'a>(
    p: &'a ChatBodyProps<'_>,
    cwd: &'a str,
    message_id: &'a str,
    theme: KarasTheme,
    font_size: f32,
) -> MarkdownRenderCtx<'a> {
    MarkdownRenderCtx {
        message_id,
        cwd,
        letter: false,
        theme,
        lang: p.lang,
        font_size,
        svg_renderer: p.svg_renderer.clone(),
        openui_form_state: p.openui_form_state,
        submitted_openui: p.submitted_openui,
        on_openui_change: p.cb.on_openui_change.clone(),
        on_openui_submit: p.cb.on_openui_submit.clone(),
        on_open_lightbox: p.cb.on_open_lightbox.clone(),
    }
}

/// Between messages there is room for the actions of the upper one.
const FEED_GAP: f32 = 22.0;
/// Below the last of them. What the agent is at stands in it, so nothing moves when that comes
/// and goes.
const FEED_END: f32 = 36.0;
/// Above it, for the actions of an answer.
const LIVE_GAP: f32 = 10.0;

/// The last line of the feed, in the style of a step. Without a `label` the step above says what
/// goes on, and only the time of the whole turn is left to tell.
fn render_live_line(
    id: SharedString,
    status: Status,
    label: Option<SharedString>,
    elapsed_secs: Option<u64>,
    size: f32,
    th: KarasTheme,
    lang: Lang,
) -> AnyElement {
    let clock = elapsed_secs.map(format_elapsed_mmss).map(|clock| match label {
        Some(_) => clock,
        None => format!("{} {clock}", tr(lang, "Total", "共")),
    });
    let mark = label.is_some().then(|| status_mark("chat-live", status, 14.0, th));
    let line = div()
        .key("chat-working-line")
        .h(px(size + 12.0))
        .max_w_full()
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_color(th.muted_fg)
        .child(div().size(px(14.0)).flex_shrink_0().children(mark))
        .when_some(label, |d, label| {
            d.child(
                div()
                    .key("chat-working-label")
                    .min_w_0()
                    .truncate()
                    .text_size(px(size + 0.5))
                    .child(label),
            )
        })
        .when_some(clock, |d, clock| {
            d.child(
                div()
                    .key("chat-working-clock")
                    .flex_shrink_0()
                    .text_size(px(size - 1.0))
                    .font_family(th.fonts.mono)
                    .child(clock),
            )
        });
    // Its end belongs to the actions of a message of the user's above.
    rise_in(id, 0.0, 180, div().w_full().pr(px(96.0)).flex().child(line))
}

/// Between a message from another session and what the agent says or does.
const LETTER_GAP: f32 = 12.0;

/// Puts a frame around what the search found.
fn found_frame(d: Div, found: FindMatchState, th: KarasTheme) -> Div {
    let (border, ground) = match found {
        FindMatchState::None => return d,
        FindMatchState::Matched => (0.38, 0.04),
        FindMatchState::Active => (0.78, 0.08),
    };
    d.px(px(10.0))
        .py(px(8.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(with_alpha(th.primary, border))
        .bg(with_alpha(th.primary, ground))
}

/// Lets what is scrolled under the header fade out instead of being cut off.
fn under_header(cfg: &KarasConfig, th: KarasTheme) -> Div {
    let edge = div().absolute().top_0().left_0().right_0();
    if KarasTheme::is_see_through(cfg) {
        // A fade would show as a band there.
        return edge.h(px(1.0)).bg(with_alpha(th.divider, 0.55));
    }
    let ground = th.main_fill(cfg);
    edge.h(px(28.0)).bg(gpui::linear_gradient(
        180.0,
        gpui::linear_color_stop(ground, 0.0),
        gpui::linear_color_stop(with_alpha(ground, 0.0), 1.0),
    ))
}

/// How wide the composer is while it stands in the middle of an empty conversation.
const FRESH_W: f32 = 680.0;

/// The workspace a session is in, else its folder.
fn place_name(pane: &HerdrPane) -> String {
    if !pane.workspace_label.is_empty() {
        return pane.workspace_label.clone();
    }
    let folder = std::path::Path::new(&pane.cwd).file_name();
    folder.map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

pub fn render_chat_body(p: ChatBodyProps<'_>) -> Div {
    let th = p.theme;
    let lang = p.lang;
    let chat_font = (p.cfg.chat.font_size as f32).clamp(10.0, 24.0);
    let column_w = px(p.cfg.chat.width as f32);
    let cwd = p
        .pane
        .map(|pn| pn.cwd.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(p.transcript.settings.cwd.as_str());

    // Special case: no pane selected at all -> sleek Karas welcome landing.
    if p.pane.is_none() {
        let (title, text, button) = match p.core {
            Some(core) => {
                let act = core.action.map(|job| (job.label(lang), p.cb.on_core_action.clone()));
                (core.text, SharedString::from(core.detail), act)
            }
            None => (
                tr(lang, "What are we working on?", "今天做点什么？"),
                tr(
                    lang,
                    "Pick a session on the left, or start a new one.",
                    "从左边选一个会话，或者新建一个。",
                )
                .into(),
                Some((tr(lang, "New Session", "新建会话"), p.cb.on_new_chat_cta.clone())),
            ),
        };
        return div()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(28.0))
            .child(
                div()
                    .w(px(440.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(22.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(th.fg)
                            .child(title),
                    )
                    .when(!text.is_empty(), |d| {
                        d.child(
                            div()
                                .w_full()
                                .text_size(px(13.0))
                                .text_color(th.muted_fg)
                                .text_center()
                                .child(text),
                        )
                    })
                    .when_some(button, |d, (label, on_press)| {
                        d.child(
                            div()
                                .key("welcome-btn")
                                .mt(px(12.0))
                                .px(px(16.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .bg(th.primary)
                                .cursor(CursorStyle::PointingHand)
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.primary_fg)
                                .on_click(move |_, _, _| on_press())
                                .child(label),
                        )
                    }),
            );
    }

    let pane = p.pane.unwrap();
    let is_working = pane.status == "working" || pane.status == "running";
    // It stopped, but goes on once what it left running in the background is done.
    let waits = !is_working && !p.told && pane.background > 0 && pane.error.is_empty();
    // Whether the last steps show by themselves what the agent is at.
    let mut step_tells = false;
    let step_size = (chat_font - 1.0).max(10.0);
    // Group first, then slice the tail N visible conversation blocks so a tool-heavy turn
    // (e.g., 80 consecutive tool/thinking events = 1 collapsed block) never hides the chat history!
    let total_mem = p.transcript.items.len();
    let all_blocks = group_chat_items(&p.transcript.items);
    let block_cap = (p.visible_limit / 2).max(28);
    let block_start = all_blocks.len().saturating_sub(block_cap);
    let older_in_mem: usize = all_blocks[..block_start]
        .iter()
        .map(|b| match b {
            FeedBlock::Single(_) => 1,
            FeedBlock::ActivityGroup { items, .. } => items.len(),
        })
        .sum();
    let older_on_disk = p.transcript.total_items.saturating_sub(total_mem);
    let older_count = older_in_mem + older_on_disk;

    let blocks: Vec<FeedBlock<'_>> = all_blocks.into_iter().skip(block_start).collect();
    let has_blocks = !blocks.is_empty();
    let unknown = p.transcript_loading && p.sent.is_empty();
    // Nothing was said yet: what to write is all there is to do, so the composer is in the middle.
    let fresh = !has_blocks
        && !unknown
        && pane.is_new_conversation()
        && pane.ended.is_none()
        && p.sent.is_empty()
        && !p.told
        && p.pending_prompt.is_none();
    // Another conversation is simply there. Only sending the first message moves the composer,
    // also if that starts the session of a bot.
    let whose = p.bot.map_or(&pane.id, |bot| &bot.id);
    let glide = |what: &str| SharedString::from(format!("{what}-{whose}-{unknown}"));
    let find = p.exits.here.find.shown();
    let find_needle = if find.is_some() {
        p.find_query.trim().to_lowercase()
    } else {
        String::new()
    };
    let matched_block_indices: Vec<usize> = if find_needle.is_empty() {
        Vec::new()
    } else {
        blocks
            .iter()
            .enumerate()
            .filter_map(|(idx, blk)| block_matches_query(blk, &find_needle).then_some(idx))
            .collect()
    };
    let find_total = matched_block_indices.len();
    let find_active_pos = if find_total > 0 {
        p.find_active_idx % find_total
    } else {
        0
    };
    let marked = if p.find_open { matched_block_indices.as_slice() } else { &[] };
    let active_block_idx = marked.get(find_active_pos).copied();
    let matched_block_set: HashSet<usize> = marked.iter().copied().collect();
    let mut changed = Changed::new();
    for item in &p.transcript.items {
        if let ChatItemKind::User { review: Some(review), .. } = &item.kind
            && let Some(first) = &review.follows
        {
            let last = changed.entry(first.clone()).or_default();
            last.extend(review.changes().map(|change| (change.number, change.clone())));
        }
    }
    let mut feed_els: Vec<AnyElement> = Vec::new();
    // The room below each of them, where it isn't the usual.
    let mut gaps: Vec<f32> = Vec::new();
    // What was drawn last is from another session.
    let mut is_letter = false;
    if older_count > 0 {
        let on_earlier = p.cb.on_load_earlier.clone();
        let label = if lang == Lang::Zh {
            format!("↑ 加载更早消息（还有 {older_count} 条）")
        } else {
            format!("↑ Load earlier messages ({older_count} older)")
        };
        feed_els.push(
            div()
                .w_full()
                .pb(px(4.0))
                .flex()
                .justify_center()
                .child(
                    div()
                        .key("chat-load-earlier-btn")
                        .px(px(12.0))
                        .py(px(5.0))
                        .rounded(px(99.0))
                        .bg(th.muted)
                        .border_1()
                        .border_color(th.border)
                        .cursor(CursorStyle::PointingHand)
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.fg_secondary)
                        .hover(move |s| s.bg(th.hover).text_color(th.fg))
                        .on_click(move |_, _, _| on_earlier())
                        .child(label),
                )
                .into_any_element(),
        );
    }

    // Reasoning is secondary to the reply it led to.
    let quiet = KarasTheme {
        fg: th.muted_fg,
        ..th
    };

    if blocks.is_empty() && (p.transcript_loading || !p.sent.is_empty() || is_working) {
        // Nothing yet: the transcript fades in as soon as it is read.
    } else if blocks.is_empty() {
        let title = match (p.bot, place_name(pane), lang) {
            (Some(bot), ..) => bot.name.clone(),
            _ if !fresh => pane.conversation_title(),
            (None, place, _) if place.is_empty() => {
                tr(lang, "What's next?", "接下来做什么？").to_string()
            }
            (None, place, Lang::En) => format!("What's next in {place}?"),
            (None, place, Lang::Zh) => format!("接下来在 {place} 做什么？"),
        };
        let on_term = p.cb.on_open_terminal.clone();
        feed_els.push(
            div()
                .w_full()
                .pb(px(if fresh { 22.0 } else { 0.0 }))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.0))
                .child(match p.bot {
                    Some(bot) => render_bot_avatar(bot, 48.0, th),
                    None => render_agent_mark(pane.display_agent(), true, 30.0, th),
                })
                .child(
                    div()
                        .key("empty-title")
                        .mt(px(8.0))
                        .max_w_full()
                        .truncate()
                        .text_size(px(22.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(th.fg)
                        .child(title),
                )
                .when_some(p.bot.filter(|b| fresh && !b.base_prompt.is_empty()), |d, bot| {
                    d.child(
                        div()
                            .max_w(px(420.0))
                            .text_center()
                            .line_clamp(3)
                            .text_size(px(13.0))
                            .text_color(with_alpha(th.muted_fg, 0.8))
                            .child(bot.base_prompt.clone()),
                    )
                })
                .when(!fresh, |d| {
                    d.child(div().text_size(px(13.0)).text_color(th.muted_fg).child(tr(
                        lang,
                        "This conversation can only be shown in its terminal.",
                        "这个会话的内容只能在终端里看。",
                    )))
                    .child(
                        div()
                            .key("empty-open-term-btn")
                            .mt(px(6.0))
                            .px(px(12.0))
                            .py(px(5.0))
                            .rounded(px(7.0))
                            .bg(th.muted)
                            .border_1()
                            .border_color(th.border)
                            .cursor(CursorStyle::PointingHand)
                            .text_size(px(12.0))
                            .text_color(th.fg)
                            .hover(move |s| s.bg(th.hover))
                            .on_click(move |_, _, _| on_term())
                            .child(tr(lang, "Open terminal", "打开终端")),
                    )
                })
                .into_any_element(),
        );
    } else {
        let mut after_answer = false;
        let mut after_steps = false;
        for (block_idx, block) in blocks.into_iter().enumerate() {
            step_tells = false;
            let below_answer = std::mem::take(&mut after_answer);
            let below_steps = std::mem::take(&mut after_steps);
            let after_letter = is_letter;
            is_letter = matches!(
                &block,
                FeedBlock::Single(ChatItem {
                    kind: ChatItemKind::User { sender: Some(SentBy::Session { .. }), .. },
                    ..
                })
            );
            let find_state = if active_block_idx == Some(block_idx) {
                FindMatchState::Active
            } else if matched_block_set.contains(&block_idx) {
                FindMatchState::Matched
            } else {
                FindMatchState::None
            };
            match block {
                FeedBlock::ActivityGroup { key, items } => {
                    let steps = Steps {
                        key: &key,
                        items: &items,
                        cwd,
                        open_state: p.open_state,
                        expand: &p.cfg.chat.expand,
                        live: pane_is_working(pane) || !pane.blocked_kind.is_empty(),
                        since: pane.created_ms,
                        agent_steps: p.agent_steps,
                        running: p.running_commands,
                        all: find_state != FindMatchState::None,
                        size: step_size,
                        theme: th,
                        lang,
                        render_thinking: &|id, text| {
                            let mctx = markdown_ctx(&p, cwd, id, quiet, step_size);
                            render_markdown_message(text, &mctx)
                        },
                        on_set_open: p.cb.on_set_open.clone(),
                        on_open_lightbox: p.cb.on_open_lightbox.clone(),
                    };
                    // Steps belong to what was said right before them.
                    if below_answer && let Some(gap) = gaps.last_mut() {
                        *gap = 10.0;
                    }
                    gaps.resize(feed_els.len(), FEED_GAP);
                    gaps.push(8.0);
                    after_steps = true;
                    step_tells = steps.is_at_work();
                    feed_els.push(
                        found_frame(div().w_full(), find_state, th)
                            .child(steps.render())
                            .into_any_element(),
                    );
                }
                FeedBlock::Single(item) => match &item.kind {
                    ChatItemKind::User { sender: Some(SentBy::Trigger(event)), .. } => {
                        let is_found = find_state != FindMatchState::None;
                        let actions = render_msg_actions(
                            &item.id,
                            // The card tells it.
                            "",
                            &event.text,
                            trigger_group(&item.id),
                            p.copied(&item.id),
                            th,
                            lang,
                            p.cb.on_quote_message.clone(),
                            None,
                            None,
                            false,
                        );
                        let card = TriggerCard {
                            id: &item.id,
                            event,
                            icon: p.cfg.triggers.iter().find(|t| event.is_from(t)).and_then(|t| t.icon.as_deref()),
                            came: full_msg_time(&event.at, tr(lang, "Today %H:%M", "今天 %H:%M"), lang),
                            size: chat_font,
                            found: found_fill(find_state, th),
                            is_found_inside: is_found && event.text.to_lowercase().contains(&find_needle),
                            open_state: p.open_state,
                            on_set_open: p.cb.on_set_open.clone(),
                            actions: actions.into_any_element(),
                            th,
                            lang,
                        };
                        feed_els.push(card.render());
                    }
                    ChatItemKind::User {
                        text, images, sender: Some(SentBy::Session { terminal, is_task }), ..
                    } => {
                        let sender = Sender::find(terminal, pane.machine(), p.sessions, p.workspace);
                        let is_task = *is_task;
                        let message = SessionMessage { item, text, images, sender: &sender, is_task };
                        gaps.resize(feed_els.len(), FEED_GAP);
                        if (after_letter || below_steps) && let Some(gap) = gaps.last_mut() {
                            *gap = if after_letter { 6.0 } else { LETTER_GAP };
                        }
                        gaps.push(LETTER_GAP);
                        feed_els.push(message.render(&p, cwd, chat_font, find_state));
                    }
                    ChatItemKind::User { text, images, review: Some(review), .. } => {
                        if after_letter && let Some(gap) = gaps.last_mut() {
                            *gap = FEED_GAP;
                        }
                        let first = review.follows.as_ref().unwrap_or(&review.id);
                        // Only where the pictures are known without their numbers.
                        let on_change = p.noted.contains_key(first).then(|| {
                            let (on, first) = (p.cb.on_notes.clone(), first.clone());
                            Arc::new(move || on(NotesAct::Change(first.clone()))) as Arc<dyn Fn()>
                        });
                        let actions = below_message(render_msg_actions(
                            &item.id,
                            &item.time,
                            text,
                            card_group(review),
                            p.copied(&item.id),
                            th,
                            lang,
                            p.cb.on_quote_message.clone(),
                            None,
                            on_change,
                            false,
                        ))
                        .into_any_element();
                        let found = found_fill(find_state, th);
                        feed_els.push(review_message(
                            &p, &item.id, review, (text, images), &changed, chat_font, found, Some(actions),
                        ));
                    }
                    ChatItemKind::User { text, images, sender: None, .. } => {
                        if after_letter && let Some(gap) = gaps.last_mut() {
                            *gap = FEED_GAP;
                        }
                        feed_els.push(render_user_message(
                            &item.id,
                            &item.time,
                            text,
                            images,
                            cwd,
                            chat_font,
                            p.copied(&item.id),
                            find_state,
                            th,
                            lang,
                            p.cb.on_open_lightbox.clone(),
                            p.cb.on_quote_message.clone(),
                            p.cb.on_resend_message.clone(),
                        ));
                    }
                    ChatItemKind::Assistant { text } => {
                        let mctx = markdown_ctx(&p, cwd, &item.id, th, chat_font);
                        let grp = SharedString::from(format!("asst-msg-grp-{}", item.id));
                        after_answer = true;
                        gaps.resize(feed_els.len() + 1, FEED_GAP);
                        feed_els.push(
                            found_frame(
                                div().group(grp.clone()).w_full().py(px(4.0)),
                                find_state,
                                th,
                            )
                            .child(
                                div()
                                    .relative()
                                    .child(render_markdown_message(text, &mctx))
                                    .child(below_answer_actions(render_msg_actions(
                                        &item.id,
                                        &item.time,
                                        text,
                                        grp,
                                        p.copied(&item.id),
                                        th,
                                        lang,
                                        p.cb.on_quote_message.clone(),
                                        None,
                                        None,
                                        true,
                                    ))),
                            )
                            .into_any_element(),
                        );
                    }
                    ChatItemKind::Notice { text } | ChatItemKind::Error { text } => {
                        let is_err = matches!(item.kind, ChatItemKind::Error { .. });
                        let is_short_divider =
                            !is_err && text.chars().count() <= 48 && !text.contains('\n');
                        if is_short_divider {
                            let line_col = if find_state == FindMatchState::Active {
                                with_alpha(th.primary, 0.72)
                            } else {
                                with_alpha(th.divider, 0.75)
                            };
                            feed_els.push(
                                div()
                                    .w_full()
                                    .py(px(8.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(div().flex_1().h(px(1.0)).bg(line_col))
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if find_state == FindMatchState::Active {
                                                th.primary
                                            } else {
                                                with_alpha(th.muted_fg, 0.78)
                                            })
                                            .whitespace_nowrap()
                                            .child(notice_label(text, lang).to_string()),
                                    )
                                    .child(div().flex_1().h(px(1.0)).bg(line_col))
                                    .into_any_element(),
                            );
                        } else {
                            let border_c = if find_state == FindMatchState::Active {
                                with_alpha(th.primary, 0.78)
                            } else if is_err {
                                with_alpha(th.danger, 0.30)
                            } else {
                                with_alpha(th.divider, 0.75)
                            };
                            feed_els.push(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .px(px(12.0))
                                    .py(px(8.0))
                                    .rounded(px(9.0))
                                    .bg(if is_err {
                                        with_alpha(th.danger, if th.dark { 0.08 } else { 0.05 })
                                    } else {
                                        with_alpha(th.card, 0.55)
                                    })
                                    .border_1()
                                    .border_color(border_c)
                                    .text_size(px(11.5))
                                    .line_height(relative(1.48))
                                    .text_color(if is_err {
                                        with_alpha(th.danger, 0.90)
                                    } else {
                                        th.muted_fg
                                    })
                                    .child(selectable_plain_text(
                                        format!("note-{}", item.id),
                                        text.clone(),
                                        th,
                                    ))
                                    .into_any_element(),
                            );
                        }
                    }
                    _ => {}
                },
            }
        }
    }
    if !p.sent.is_empty() && is_letter && let Some(gap) = gaps.last_mut() {
        *gap = FEED_GAP;
    }
    for (id, text) in p.sent {
        let id = format!("sent-{id}");
        let message = if let Some((review, text)) = Review::told(text, |s| s.trim().to_string()) {
            review_message(&p, &id, &Arc::new(review), (&text, &[]), &changed, chat_font, None, None)
        } else {
            render_user_message(
                &id,
                "",
                text,
                &[],
                cwd,
                chat_font,
                p.copied(&id),
                FindMatchState::None,
                th,
                lang,
                p.cb.on_open_lightbox.clone(),
                p.cb.on_quote_message.clone(),
                p.cb.on_resend_message.clone(),
            )
        };
        feed_els.push(div().w_full().opacity(0.72).child(message).into_any_element());
    }

    // The agent's tasks: a line while there are some to do, and a mark below the composer once
    // they are done. Either unfolds the list.
    let todos = &p.transcript.todos;
    let next_todo = todos
        .iter()
        .find(|t| t.status == "in_progress")
        .or_else(|| todos.iter().find(|t| t.status == "pending"));
    let todos_done = todos.iter().filter(|t| is_todo_done(&t.status)).count();
    let todos_open = resolve_open(p.open_state, &todos_key(&pane.id), false).0;
    let todo_count = format!("{todos_done}/{}", todos.len());
    let todo_line = next_todo.map(|next| {
        let label = if next.active_form.is_empty() { &next.content } else { &next.active_form };
        let on_toggle = p.cb.on_toggle_todos.clone();
        div()
            .key("todo-line")
            .w_full()
            .h(px(26.0))
            .px(px(4.0))
            .flex()
            .items_center()
            .gap(px(7.0))
            .cursor(CursorStyle::PointingHand)
            .text_size(px(12.0))
            .text_color(with_alpha(th.fg, 0.75))
            .hover(move |s| s.text_color(th.fg))
            .on_click(move |_, _, _| on_toggle())
            .child(rotating_chevron("todo-line-chev", todos_open, 12.0, th.muted_fg))
            .child(div().min_w_0().truncate().child(label.clone()))
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.0))
                    .font_family(th.fonts.mono)
                    .text_color(with_alpha(th.muted_fg, 0.8))
                    .child(todo_count.clone()),
            )
    });
    let todo_list = (!todos.is_empty()).then(|| {
        let rows = todos.iter().map(|todo| {
            let current = todo.status == "in_progress";
            let mark = if is_todo_done(&todo.status) {
                svg_icon("icons/check.svg", 12.0, th.success).into_any_element()
            } else if current && is_working {
                status_mark("todo-current", Status::Work, 12.0, th).into_any_element()
            } else {
                let dot = if current { th.primary } else { with_alpha(th.muted_fg, 0.45) };
                status_dot(dot, 6.0).into_any_element()
            };
            div()
                .flex()
                .items_start()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(12.0))
                        .h(px(18.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(mark),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(if current { th.fg } else { th.muted_fg })
                        .child(todo.content.clone()),
                )
        });
        div()
            .key("todo-list")
            .w_full()
            .pb(px(8.0))
            .child(
                // Not `key`: it scrolls and has padding.
                div()
                    .id("todo-list-scroll")
                    .w_full()
                    .max_h(px(220.0))
                    .overflow_y_scroll()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(10.0))
                    .bg(th.card)
                    .border_1()
                    .border_color(th.divider)
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .children(rows),
            )
            .into_any_element()
    });
    let todo_list =
        Reveal::new(SharedString::from(format!("todo-list-{}", pane.id)), todos_open, todo_list);
    let todo_mark = (!todos.is_empty() && next_todo.is_none()).then(|| {
        let on_toggle = p.cb.on_toggle_todos.clone();
        div()
            .key("todo-mark")
            .flex()
            .items_center()
            .gap(px(4.5))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.text_color(th.fg))
            .on_click(move |_, _, _| on_toggle())
            .tooltip(tooltip_view(tr(lang, "All tasks done", "任务已全部完成"), None, th))
            .child(svg_icon("icons/check.svg", 11.0, th.success))
            .child(match lang {
                Lang::Zh => format!("{todo_count} 个任务"),
                Lang::En => format!("{todo_count} tasks"),
            })
            .child(rotating_chevron("todo-mark-chev", todos_open, 10.0, with_alpha(th.muted_fg, 0.68)))
    });

    // Current Model & Effort labels for Composer toolbar.
    let active_model_id = active_model(p.transcript, p.launch);
    let active_model_label = if active_model_id.is_empty() {
        tr(lang, "Default model", "默认模型").to_string()
    } else {
        p.launch.model_name(active_model_id)
    };
    let active_effort = active_effort(p.transcript, p.launch);
    let available_efforts = p.launch.efforts_for(active_model_id);

    let model_popover = p.exits.here.models.shown().map(|(active_model_id, gone)| {
        let mq = p.model_search_query.trim().to_lowercase();
        let mut matched: Vec<&karas_core::agents::models::AgentModelOption> = p
            .launch
            .models
            .iter()
            .filter(|m| {
                mq.is_empty()
                    || m.id.to_lowercase().contains(&mq)
                    || m.label.to_lowercase().contains(&mq)
                    || m.group.to_lowercase().contains(&mq)
            })
            .collect();

        // Sort cleanly by derived provider/sub-provider group (putting active model first when
        // unfiltered, and direct providers / specific gateways before `magpie / auto`).
        matched.sort_by(|a, b| {
            let a_sel = is_model_selected(a, active_model_id);
            let b_sel = is_model_selected(b, active_model_id);
            let a_grp = model_picker_group_key(a);
            let b_grp = model_picker_group_key(b);
            let a_rank = model_group_sort_rank(&a_grp);
            let b_rank = model_group_sort_rank(&b_grp);
            (
                !(mq.is_empty() && a_sel),
                a_rank,
                a_grp,
                a.id.as_str(),
            )
                .cmp(&(
                    !(mq.is_empty() && b_sel),
                    b_rank,
                    b_grp,
                    b.id.as_str(),
                ))
        });

        let total_matched = matched.len();
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut last_section = String::new();
        for (idx, m) in matched.into_iter().take(200).enumerate() {
            let selected = is_model_selected(m, active_model_id);
            let section = if mq.is_empty() && selected && idx == 0 {
                tr(lang, "Current", "当前使用").to_string()
            } else {
                model_picker_group_key(m)
            };
            if !section.is_empty() && section != last_section {
                let top_pad = if rows.is_empty() { 2.0 } else { 8.0 };
                last_section = section.clone();
                rows.push(
                    div()
                        .px(px(10.0))
                        .pt(px(top_pad))
                        .pb(px(3.0))
                        .text_size(px(10.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(with_alpha(th.muted_fg, 0.78))
                        .child(if section == "Other" {
                            tr(lang, "Other", "其他").to_string()
                        } else {
                            section
                        })
                        .into_any_element(),
                );
            }

            let (clean_title, is_auto_route) = format_model_picker_title(m);
            let mid = m.id.clone();
            let cb = p.cb.on_select_model.clone();
            let ctx_badge = (m.context_window > 0).then(|| compact_tokens(m.context_window));
            rows.push(
                menu_row(SharedString::from(format!("mdl-opt-{idx}")), selected, th)
                    .py(px(5.0))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        cb(mid.clone());
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.5))
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .min_w_0()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex_shrink(1.0)
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .whitespace_nowrap()
                                            .child(clean_title),
                                    )
                                    .when(is_auto_route, |d| {
                                        d.child(
                                            div()
                                                .flex_shrink_0()
                                                .px(px(4.5))
                                                .py(px(0.5))
                                                .rounded(px(4.0))
                                                .bg(with_alpha(th.primary, 0.14))
                                                .text_size(px(9.5))
                                                .font_family(th.fonts.mono)
                                                .text_color(th.primary)
                                                .child("auto"),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .font_family(th.fonts.mono)
                                    .text_color(with_alpha(th.muted_fg, 0.78))
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(m.id.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .flex_shrink_0()
                            .when_some(ctx_badge, |d, badge| {
                                d.child(
                                    div()
                                        .px(px(5.5))
                                        .py(px(1.5))
                                        .rounded(px(5.0))
                                        .bg(th.muted)
                                        .text_size(px(10.0))
                                        .font_family(th.fonts.mono)
                                        .text_color(th.muted_fg)
                                        .child(badge),
                                )
                            })
                            .when(selected, |d| {
                                d.child(svg_icon("icons/check.svg", 12.0, th.primary))
                            }),
                    )
                    .into_any_element(),
            );
        }
        if rows.is_empty() {
            rows.push(
                div()
                    .px(px(10.0))
                    .py(px(14.0))
                    .text_size(px(12.0))
                    .text_color(th.muted_fg)
                    .child(tr(lang, "No matching models", "无匹配模型"))
                    .into_any_element(),
            );
        }

        // Room for every model under a heading of its own, as far as there is any above the
        // composer. What a search leaves doesn't count, or the search field would move.
        let room = f32::from(p.chat_scroll_handle.bounds().size.height) - 14.0;
        let height = (60.0 + 78.0 * p.launch.models.len() as f32).min(room).clamp(180.0, 360.0);
        come_and_go(
            "cmp-model-pop-anim",
            gone,
            4.0,
            floating(div().key("composer-model-popover"), 12.0, th)
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .absolute()
                .bottom(relative(1.0))
                .mb(px(6.0))
                .left(px(0.0))
                .w(px(380.0))
                .h(px(height))
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(
                    div()
                        .p(px(8.0))
                        .border_b_1()
                        .border_color(th.divider)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .px(px(8.0))
                                .py(px(5.0))
                                .rounded(px(7.0))
                                .bg(th.muted)
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(svg_icon("icons/search.svg", 12.0, th.muted_fg))
                                .child(div().flex_1().min_w_0().child(p.model_search_input.clone())),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .px(px(5.5))
                                .py(px(2.0))
                                .rounded(px(5.0))
                                .bg(with_alpha(th.fg, if th.dark { 0.06 } else { 0.05 }))
                                .text_size(px(10.0))
                                .font_family(th.fonts.mono)
                                .text_color(th.muted_fg)
                                .child(format!("{total_matched}")),
                        ),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .id("mdl-list-scroll")
                                .track_scroll(&p.model_list_scroll)
                                .on_scroll(|_, _, cx| cx.stop_propagation())
                                .flex_1()
                                .min_h_0()
                                .p(px(6.0))
                                .pr(px(12.0))
                                .overflow_y_scroll()
                                .child(
                                    div()
                                        .w_full()
                                        .flex()
                                        .flex_col()
                                        .gap(px(1.0))
                                        .children(rows),
                                ),
                        )
                        .children(render_overlay_scrollbar(&p.model_list_scroll, th)),
                ),
        )
    });

    // Optional Effort picker popover.
    let effort_popover = p.exits.here.efforts.shown().map(|(active_effort, gone)| {
        let levels = if available_efforts.is_empty() {
            vec![
                "low".to_string(),
                "medium".to_string(),
                "high".to_string(),
                "xhigh".to_string(),
            ]
        } else {
            available_efforts
        };
        let mut pills = Vec::new();
        for lvl in levels {
            let selected = lvl == *active_effort;
            let l_clone = lvl.clone();
            let cb = p.cb.on_select_effort.clone();
            pills.push(
                menu_row(SharedString::from(format!("eff-opt-{lvl}")), selected, th)
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        cb(l_clone.clone());
                    })
                    .child(div().flex_1().child(lvl))
                    .when(selected, |d| {
                        d.child(svg_icon("icons/check.svg", 12.0, th.primary))
                    })
                    .into_any_element(),
            );
        }
        come_and_go(
            "cmp-effort-pop-anim",
            gone,
            4.0,
            floating(div().key("composer-effort-popover"), 12.0, th)
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .absolute()
                .bottom(relative(1.0))
                .mb(px(6.0))
                .left(px(156.0))
                .w(px(180.0))
                .p(px(5.0))
                .flex()
                .flex_col()
                .gap(px(1.0))
                .children(pills),
        )
    });

    let att_strip = render_attachment_strip(
        p.attachments,
        th,
        p.cb.on_remove_attachment.clone(),
    );
    let notes_row = composer_notes(p.notes, p.follows, th, lang, p.cb.on_notes.clone());
    // There at once, where the notes were, and only its going is seen.
    let removed = p.exits.here.removed_notes.shown().map(|_| {
        p.exits.here.removed_notes.reveal("composer-notes-gone", |count| {
            let line = removed_notes(*count, th, lang, p.cb.on_notes.clone());
            div().px(px(14.0)).pb(px(8.0)).child(line).into_any_element()
        })
    });
    // In a flex box the room below them counts.
    let below_composer = |list: AnyElement| div().flex().flex_col().child(list).into_any_element();
    let slash_popover = p.exits.here.commands.reveal("chat-slash-pop", |(commands, picked)| {
        let on_pick = p.cb.on_pick_slash_cmd.clone();
        below_composer(render_slash_popover(commands, *picked, th, lang, on_pick))
    });
    let queue_strip = render_prompt_queue_strip(
        p.queue,
        th,
        lang,
        p.cb.on_send_queued_now.clone(),
        p.cb.on_edit_queued.clone(),
        p.cb.on_remove_queued.clone(),
        p.cb.on_resume_queue.clone(),
    );
    let file_mention_popover = p.exits.here.files.reveal("chat-file-pop", |(files, picked)| {
        let on_pick = p.cb.on_pick_file_mention.clone();
        below_composer(render_file_mention_popover(files, *picked, th, on_pick))
    });
    let on_attach = p.cb.on_attach_file.clone();
    let on_model_btn = p.cb.on_toggle_model_menu.clone();
    let on_effort_btn = p.cb.on_toggle_effort_menu.clone();
    let on_send = p.cb.on_send.clone();
    let on_interrupt = p.cb.on_interrupt.clone();

    let prompt_card = SharedString::from(format!("chat-prompt-{}", pane.id));
    let prompt_card = p.exits.here.prompt.reveal(prompt_card, |prompt| {
        let card = render_pending_prompt_card(
            prompt,
            th,
            lang,
            p.cb.on_answer_prompt.clone(),
            p.cb.on_submit_prompt.clone(),
            p.cb.on_cancel_prompt.clone(),
        );
        // In a flex box the room below it counts.
        let card = div().w_full().max_w(column_w).flex().flex_col().child(card);
        div().w_full().flex().justify_center().child(card).into_any_element()
    });

    let stop_btn = (is_working && p.pending_prompt.is_none()).then(|| {
        div()
            .key("cmp-stop-btn")
            .size(px(26.0))
            .rounded_full()
            .bg(with_alpha(th.fg, 0.12))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(with_alpha(th.fg, 0.20)))
            .active(|s| s.opacity(0.68))
            .tooltip(tooltip_view(tr(lang, "Stop current turn", "停止当前任务"), None, th))
            .on_click(move |_, _, _| on_interrupt())
            .child(div().size(px(9.0)).rounded(px(2.0)).bg(th.fg))
    });

    let can_send = p.composer_has_text || !p.attachments.is_empty() || !p.notes.is_empty();
    let on_compact = p.cb.on_compact_context.clone();
    let folder_disp = place_name(pane);
    let branch_disp = if !p.transcript.settings.git_branch.is_empty() {
        Some(p.transcript.settings.git_branch.clone())
    } else {
        p.cached_git_branch
            .filter(|b| !b.is_empty())
            .map(ToOwned::to_owned)
    };
    let ctx_tokens = p.transcript.settings.context_tokens;
    let model_id = if !p.transcript.settings.model.is_empty() {
        p.transcript.settings.model.as_str()
    } else {
        p.launch.current_model.as_str()
    };
    let ctx_max = if p.transcript.settings.context_window > 0 {
        p.transcript.settings.context_window
    } else {
        p.launch.context_window_of(model_id)
    };
    let ctx_meta = (ctx_max > 0 && p.pane.is_some()).then(|| {
        let ratio = (ctx_tokens as f32 / ctx_max as f32).clamp(0.0, 1.0);
        let dot_col = th.context_tier_color(ratio as f64 * 100.0);
        let label = format!(
            "{} / {}",
            compact_tokens(ctx_tokens),
            compact_tokens(ctx_max)
        );
        (dot_col, label)
    });
    let card_border = if p.composer_focused {
        with_alpha(th.fg, if th.dark { 0.24 } else { 0.28 })
    } else {
        with_alpha(th.border, 0.88)
    };
    let meta_fg = with_alpha(th.muted_fg, 0.68);

    let composer = div()
        .w_full()
        .px(px(COLUMN_PAD))
        .pb(px(12.0))
        .pt(px(2.0))
        .flex()
        .flex_col()
        .items_center()
        .child(prompt_card)
        .child(
            div()
                .w_full()
                .max_w(column_w)
                .relative()
                .flex()
                .flex_col()
                .children(todo_line)
                .child(todo_list)
                .children(queue_strip)
                .child(p.exits.here.banner.reveal("chat-banner", |notice| {
                    let bar = notice_bar(notice, false, th, lang, p.cb.on_close_notice.clone());
                    div().key("chat-notice").pb(px(6.0)).child(bar).into_any_element()
                }))
                .child(div().relative().w_full().children(model_popover).children(effort_popover).child(
                    div()
                        .key("composer-card")
                        .w_full()
                        .pt(px(11.0))
                        .pb(px(8.0))
                        .rounded(px(14.0))
                        .bg(th.card)
                        .border_1()
                        .border_color(card_border)
                        .map(|d| match fresh {
                            true => d.shadow_lg(),
                            false => d.when(p.composer_focused, |d| d.shadow_sm()),
                        })
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .when_some(notes_row, |d, row| d.child(div().px(px(14.0)).child(row)))
                        // The gap to what follows folds with it.
                        .when_some(removed, |d, line| d.child(div().mb(px(-8.0)).child(line)))
                        .when_some(att_strip, |d, strip| {
                            d.child(div().px(px(14.0)).child(strip))
                        })
                        .child(with_fold(
                            glide("composer-room"),
                            fresh,
                            div()
                                .key("composer-input")
                                .w_full()
                                .px(px(14.0))
                                // Stretches the input, so a press below its text reaches it too.
                                .flex()
                                .child(p.composer_input.clone()),
                            |el, t| el.min_h(px(28.0 + 24.0 * t)),
                        ))
                        .child(
                            div()
                                .h(px(28.0))
                                .pl(px(8.0))
                                .pr(px(10.0))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .flex()
                                        .items_center()
                                        .gap(px(3.0))
                                        .child(
                                            div()
                                                .key("cmp-attach-btn")
                                                .size(px(26.0))
                                                .flex_shrink_0()
                                                .rounded_full()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor(CursorStyle::PointingHand)
                                                .hover(move |s| s.bg(th.hover))
                                                .active(|s| s.opacity(0.68))
                                                .tooltip(tooltip_view(
                                                    tr(lang, "Attach files or drop here", "添加附件或拖入文件"),
                                                    None,
                                                    th,
                                                ))
                                                .on_click(move |_, _, _| on_attach())
                                                .child(svg_icon(
                                                    "icons/paperclip.svg",
                                                    13.5,
                                                    th.muted_fg,
                                                )),
                                        )
                                        .when(p.cfg.voice.enabled, |d| {
                                            d.child(dictate_button(
                                                p.dictating,
                                                p.cfg.voice.mode == "hold",
                                                p.cb.on_dictate.clone(),
                                                th,
                                                lang,
                                            ))
                                        })
                                        .child(
                                            div()
                                                .key("cmp-model-btn")
                                                .min_w_0()
                                                .flex_shrink(1.0)
                                                .h(px(26.0))
                                                .px(px(8.0))
                                                .rounded(px(7.0))
                                                .bg(if p.model_menu_open {
                                                    th.selected
                                                } else {
                                                    hsla(0.0, 0.0, 0.0, 0.0)
                                                })
                                                .flex()
                                                .items_center()
                                                .gap(px(4.5))
                                                .cursor(CursorStyle::PointingHand)
                                                .hover(move |s| s.bg(th.hover))
                                                .active(|s| s.opacity(0.70))
                                                // Else pressing it would close its menu, for the
                                                // click to open it again.
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                                .on_click(move |_, _, _| on_model_btn())
                                                .child(
                                                    div()
                                                        .min_w_0()
                                                        .flex_shrink(1.0)
                                                        .max_w(px(210.0))
                                                        .text_size(px(12.0))
                                                        .line_height(relative(1.4))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(with_alpha(th.fg, 0.86))
                                                        .overflow_hidden()
                                                        .text_ellipsis()
                                                        .whitespace_nowrap()
                                                        .child(active_model_label),
                                                )
                                                .child(svg_icon(
                                                    "icons/chevron-down.svg",
                                                    11.0,
                                                    th.muted_fg,
                                                )),
                                        )
                                        .child(
                                            div()
                                                .key("cmp-effort-btn")
                                                .flex_shrink_0()
                                                .h(px(26.0))
                                                .px(px(8.0))
                                                .rounded(px(7.0))
                                                .bg(if p.effort_menu_open {
                                                    th.selected
                                                } else {
                                                    hsla(0.0, 0.0, 0.0, 0.0)
                                                })
                                                .flex()
                                                .items_center()
                                                .gap(px(4.5))
                                                .cursor(CursorStyle::PointingHand)
                                                .hover(move |s| s.bg(th.hover))
                                                .active(|s| s.opacity(0.70))
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                                .on_click(move |_, _, _| on_effort_btn())
                                                .child(svg_icon(
                                                    "icons/sparkles.svg",
                                                    11.5,
                                                    th.muted_fg,
                                                ))
                                                .child(
                                                    div()
                                                        .text_size(px(12.0))
                                                        .line_height(relative(1.0))
                                                        .text_color(th.muted_fg)
                                                        .child(active_effort.to_string()),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .flex_shrink_0()
                                        .when_some(ctx_meta, |d, (dot_col, label)| {
                                            d.child(
                                                div()
                                                    .key("cmp-ctx-meta")
                                                    .h(px(24.0))
                                                    .px(px(7.0))
                                                    .rounded(px(6.0))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(5.0))
                                                    .cursor(CursorStyle::PointingHand)
                                                    .text_size(px(11.0))
                                                    .font_family(th.fonts.mono)
                                                    .text_color(meta_fg)
                                                    .hover(move |s| s.bg(th.hover).text_color(th.fg))
                                                    .active(|s| s.opacity(0.70))
                                                    .tooltip(tooltip_view(
                                                        tr(lang, "Context usage · Click to /compact", "上下文用量 · 点击执行 /compact"),
                                                        None,
                                                        th,
                                                    ))
                                                    .on_click(move |_, _, _| on_compact())
                                                    .child(status_dot(dot_col, 5.5))
                                                    .child(label),
                                            )
                                        })
                                        // Beside the send button, never in its place: a second
                                        // click on that must not stop the agent.
                                        .children(stop_btn)
                                        .child(
                                            div()
                                                .key("cmp-send-btn")
                                                .size(px(26.0))
                                                .rounded_full()
                                                .bg(if can_send {
                                                    th.fg
                                                } else {
                                                    with_alpha(th.fg, 0.10)
                                                })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor(if can_send {
                                                    CursorStyle::PointingHand
                                                } else {
                                                    CursorStyle::Arrow
                                                })
                                                .when(can_send, |d| {
                                                    d.hover(move |s| s.opacity(0.88))
                                                        .active(|s| s.opacity(0.68))
                                                })
                                                .tooltip(tooltip_view(
                                                    if is_working {
                                                        tr(lang, "Queue message", "排队发送")
                                                    } else {
                                                        tr(lang, "Send message", "发送消息")
                                                    },
                                                    Some("↵"),
                                                    th,
                                                ))
                                                .on_click(move |_, _, _| on_send())
                                                .child(svg_icon(
                                                    "icons/arrow-up.svg",
                                                    13.5,
                                                    if can_send {
                                                        th.bg
                                                    } else {
                                                        with_alpha(th.muted_fg, 0.55)
                                                    },
                                                )),
                                        ),
                                ),
                        ),
                ))
                .child(
                    div()
                        .w_full()
                        .pt(px(6.0))
                        .px(px(4.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .text_size(px(11.0))
                        .text_color(meta_fg)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(12.0))
                                .when(!folder_disp.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(4.5))
                                            .child(svg_icon("icons/folder.svg", 11.0, meta_fg))
                                            .child(folder_disp),
                                    )
                                })
                                .when_some(branch_disp, |d, br| {
                                    d.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(4.5))
                                            .child(svg_icon("icons/git-branch.svg", 11.0, meta_fg))
                                            .child(br),
                                    )
                                })
                                .children(todo_mark),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(with_alpha(th.muted_fg, 0.52))
                                .child(if is_working {
                                    tr(lang, "↵ queue · ⇧↵ newline", "↵ 排队发送 · ⇧↵ 换行")
                                } else {
                                    tr(lang, "↵ send · ⇧↵ newline", "↵ 发送 · ⇧↵ 换行")
                                }),
                        ),
                )
                .child(slash_popover)
                .child(file_mention_popover),
        );
    let composer = match &pane.ended {
        Some(ended) => div()
            .w_full()
            .px(px(COLUMN_PAD))
            .pb(px(16.0))
            .flex()
            .justify_center()
            .child(
                render_ended_card(ended, &pane.error, th, lang, p.cb.on_close_ended.clone())
                    .when_some(p.unsent.as_ref().filter(|unsent| !unsent.is_empty()), |d, unsent| {
                        d.child(render_unsent(unsent, th, lang))
                    })
                    .max_w(column_w),
            ),
        None => composer,
    };
    let wide = p.cfg.chat.width as f32;
    let narrow = wide.min(FRESH_W);
    let composer = with_fold(
        glide("composer-w"),
        fresh,
        div().w_full().flex_shrink_0().mx_auto().child(composer),
        move |el, t| el.max_w(px(wide + (narrow - wide) * t + 2.0 * COLUMN_PAD)),
    );
    let below = with_fold(
        glide("composer-place"),
        fresh,
        div().flex_basis(px(0.0)).flex_shrink_0(),
        |el, t| el.flex_grow(t),
    );
    let on_feed_scroll = p.cb.on_feed_scroll.clone();
    let on_wheel_up = p.cb.on_wheel_up.clone();
    let on_drop_paths = p.cb.on_drop_paths.clone();
    let on_jump = p.cb.on_jump_to_latest.clone();

    // Every one is a child of the feed itself, so `scroll_to_item` finds what was searched for.
    gaps.resize(feed_els.len(), FEED_GAP);
    if let Some(last) = gaps.last_mut() {
        *last = 0.0;
    }
    // Where an unread transcript will be, it would only jump to its place below that.
    let unread = p.transcript_loading && feed_els.is_empty();
    // Else what it asks is right below.
    let asks = pane_needs_attention(pane) && pane.error.is_empty() && pane.ended.is_none();
    let is_busy = is_working || waits || p.told || asks;
    let live_status = if asks {
        Status::Ask
    } else if waits || !p.sent.is_empty() {
        Status::Work
    } else {
        live_status(&p.transcript.items, p.working_elapsed_secs.unwrap_or(0))
    };
    let live_line = (is_busy && p.pending_prompt.is_none() && !unread).then(|| {
        // No step is about a message that was only just sent.
        let step_tells = step_tells && is_working && p.sent.is_empty();
        let label = if waits && !asks {
            Some(waiting_label(pane.background, lang))
        } else {
            (!step_tells).then(|| live_label(live_status, lang).into())
        };
        let id = SharedString::from(format!("chat-working-{}", pane.id));
        render_live_line(id, live_status, label, p.working_elapsed_secs, step_size, th, lang)
    });
    let feed_end = div()
        .w_full()
        .flex_shrink_0()
        // A large font needs more room, also while the line isn't there.
        .h(px(FEED_END.max(step_size + 12.0 + LIVE_GAP)))
        .px(px(COLUMN_PAD))
        .when(feed_els.is_empty(), |d| d.mt(px(16.0)))
        .child(div().w_full().max_w(column_w).mx_auto().pt(px(LIVE_GAP)).children(live_line));
    let feed_end = (has_blocks || !feed_els.is_empty() && !fresh || is_busy).then_some(feed_end);
    let is_blank = !has_blocks && !feed_els.is_empty();
    let place = Place::of(&p.chat_scroll_handle);
    let centered_rows: Vec<AnyElement> = feed_els
        .into_iter()
        .enumerate()
        .map(|(i, el)| {
            let row = div()
                .w_full()
                .px(px(COLUMN_PAD))
                .when(i == 0, |d| d.pt(px(16.0)))
                .pb(px(gaps[i]))
                .child(div().w_full().max_w(column_w).mx_auto().child(el))
                .into_any_element();
            if i == place.row { place.mark(row) } else { row }
        })
        .collect();

    let on_edge_scroll = p.cb.on_feed_scroll.clone();
    let selection_bar = render_selection_bar(
        p.exits.here.selection.shown(),
        &p.chat_scroll_handle,
        vec![
            SelectionAction {
                id: "sel-quote",
                icon: "icons/quote.svg",
                label: tr(lang, "Quote", "引用"),
                run: p.cb.on_quote_selection.clone(),
            },
            SelectionAction {
                id: "sel-side-chat",
                icon: "icons/columns-2.svg",
                label: tr(lang, "Side chat", "侧聊"),
                run: p.cb.on_side_chat_selection.clone(),
            },
        ],
        th,
    );
    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .overflow_hidden()
        .flex()
        .flex_col()
        .drag_over::<ExternalPaths>(move |s, _, _, _| {
            s.border_2()
                .border_dashed()
                .border_color(with_alpha(th.primary, 0.72))
                .bg(with_alpha(th.primary, if th.dark { 0.04 } else { 0.03 }))
        })
        .on_drop::<ExternalPaths>(move |paths, _, _| {
            let dropped: Vec<PathBuf> = paths.paths().to_vec();
            if !dropped.is_empty() {
                on_drop_paths(dropped);
            }
        })
        .child(
            div()
                .key("chat-feed-scroll")
                .flex_1()
                .min_w_0()
                .min_h_0()
                .relative()
                .flex()
                .flex_col()
                .child(selection_surface(
                    Surface::Main,
                    p.chat_scroll_handle.clone(),
                    move || on_edge_scroll(),
                ))
                .child(keep_place(
                    p.chat_scroll_handle.clone(),
                    p.chat_pinned_bottom,
                    place,
                    p.cfg.chat.width,
                    p.column.clone(),
                ))
                .child(
                    div()
                        // Not `key`, whose mark would count as the first item.
                        .id("chat-feed")
                        .track_scroll(&p.chat_scroll_handle)
                        .on_scroll(move |ev, _, _| {
                            let dy = match ev.delta {
                                ScrollDelta::Pixels(pt) => f32::from(pt.y),
                                ScrollDelta::Lines(pt) => pt.y * 20.0,
                            };
                            if dy > 1.5 {
                                on_wheel_up();
                            }
                            on_feed_scroll();
                        })
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .when(is_blank, |d| if fresh { d.justify_end() } else { d.justify_center() })
                        .when(!p.cfg.chat.font.trim().is_empty(), |d| {
                            d.font_family(font_family(&p.cfg.chat.font))
                        })
                        .children(centered_rows)
                        .children(feed_end)
                        .children(selection_bar)
                        .with_animation(
                            SharedString::from(format!("chat-shown-{}", p.shown_seq)),
                            Animation::new(Duration::from_millis(180)).with_easing(ease_out_expo),
                            |el, t| el.opacity(t),
                        ),
                )
                .when(!fresh, |d| {
                    d.child(column_edges(p.cfg.chat.width, p.column_dragged, th, p.cb.on_press_edge.clone()))
                })
                .when(f32::from(p.chat_scroll_handle.offset().y) < -2.0, |d| {
                    d.child(under_header(p.cfg, th))
                })
                .children(render_overlay_scrollbar(&p.chat_scroll_handle, th))
                .when_some(find, |d, (_, gone)| {
                    let on_prev = p.cb.on_find_prev.clone();
                    let on_next = p.cb.on_find_next.clone();
                    let on_close = p.cb.on_find_close.clone();
                    let has_query = !find_needle.is_empty();
                    let badge_text = if find_total == 0 {
                        "0 / 0".to_string()
                    } else {
                        format!("{} / {}", find_active_pos + 1, find_total)
                    };
                    let find_bar = div()
                        .key("chat-find-bar")
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_scroll(|_, _, cx| cx.stop_propagation())
                        .w(px(336.0))
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(10.0))
                        .bg(th.popover)
                        .border_1()
                        .border_color(with_alpha(th.border, 0.9))
                        .shadow_lg()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .child(svg_icon("icons/search.svg", 13.0, th.muted_fg))
                        .child(div().flex_1().min_w_0().child(p.find_input.clone()))
                        .when(has_query, |b| {
                            b.child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(5.5))
                                    .py(px(1.5))
                                    .rounded(px(5.0))
                                    .bg(th.muted)
                                    .text_size(px(10.5))
                                    .font_family(th.fonts.mono)
                                    .text_color(if find_total == 0 {
                                        th.danger
                                    } else {
                                        th.muted_fg
                                    })
                                    .child(badge_text),
                            )
                        })
                        .child(
                            div()
                                .key("chat-find-prev-btn")
                                .size(px(22.0))
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .opacity(if find_total > 0 { 0.85 } else { 0.35 })
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.opacity(1.0).bg(th.hover))
                                .on_click(move |_, _, _| on_prev())
                                .child(svg_icon("icons/chevron-left.svg", 12.5, th.fg)),
                        )
                        .child(
                            div()
                                .key("chat-find-next-btn")
                                .size(px(22.0))
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .opacity(if find_total > 0 { 0.85 } else { 0.35 })
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.opacity(1.0).bg(th.hover))
                                .on_click(move |_, _, _| on_next())
                                .child(svg_icon("icons/chevron-right.svg", 12.5, th.fg)),
                        )
                        .child(
                            div()
                                .key("chat-find-close-btn")
                                .size(px(22.0))
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .opacity(0.7)
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.opacity(1.0).bg(th.hover))
                                .on_click(move |_, _, _| on_close())
                                .child(svg_icon("icons/x.svg", 12.0, th.muted_fg)),
                        );
                    d.child(
                        div()
                            .absolute()
                            .top(px(10.0))
                            .right(px(20.0))
                            .child(come_and_go("chat-find-bar-anim", gone, 4.0, find_bar)),
                    )
                })
                .when_some(p.exits.here.jump.shown(), |d, (_, gone)| {
                    let pill = div()
                        .key("chat-jump-latest-btn")
                        .h(px(28.0))
                        .px(px(10.0))
                        .rounded_full()
                        .bg(with_alpha(th.popover, 0.95))
                        .border_1()
                        .border_color(with_alpha(th.border, 0.85))
                        .shadow_md()
                        .cursor(CursorStyle::PointingHand)
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.fg)
                        .hover(move |s| s.bg(th.hover))
                        .active(|s| s.opacity(0.72))
                        .on_click(move |_, _, _| on_jump())
                        .child(svg_icon("icons/chevron-down.svg", 13.0, th.fg))
                        .when(is_working, |b| {
                            b.child(status_mark("chat-jump", live_status, 14.0, th))
                        });
                    d.child(
                        div()
                            .absolute()
                            .bottom(px(12.0))
                            .left_0()
                            .right_0()
                            .flex()
                            .justify_center()
                            .child(come_and_go("chat-jump-pill-anim", gone, 6.0, pill)),
                    )
                }),
        )
        .child(composer)
        .child(below)
}

/// The model a session runs, or will once it starts.
pub(crate) fn active_model<'a>(t: &'a TranscriptSnapshot, launch: &'a AgentLaunch) -> &'a str {
    if t.settings.model.is_empty() { &launch.current_model } else { &t.settings.model }
}

pub(crate) fn active_effort<'a>(t: &'a TranscriptSnapshot, launch: &'a AgentLaunch) -> &'a str {
    let efforts = [t.settings.effort.as_str(), launch.current_effort.as_str(), "medium"];
    efforts.into_iter().find(|effort| !effort.is_empty()).unwrap_or_default()
}

/// The end of the conversation is out of sight.
pub(crate) fn is_away_from_end(scroll: &ScrollHandle) -> bool {
    let end = f32::from(scroll.max_offset().y);
    end > 40.0 && f32::from(scroll.offset().y) > -end + 64.0
}

/// Whether `m` is the model a session reports, with or without its provider prefix.
pub(crate) fn is_model_selected(
    m: &karas_core::agents::models::AgentModelOption,
    active_model_id: &str,
) -> bool {
    let is_suffix = |long: &str, short: &str| {
        long.strip_suffix(short).is_some_and(|head| head.is_empty() || head.ends_with('/'))
    };
    !active_model_id.is_empty()
        && (is_suffix(active_model_id, &m.id) || is_suffix(&m.id, active_model_id))
}

/// Derives a clean section header from the model's real selector (`id`) and `group`
/// (e.g. `magpie/glm-gateway/gemini-4-neon` -> `"magpie / glm-gateway"`,
/// `magpie/auto/glm-5.3-flash` -> `"magpie / auto"`, `glm-gateway/claude-opus-5-5` -> `"glm-gateway"`).
pub(crate) fn model_picker_group_key(m: &karas_core::agents::models::AgentModelOption) -> String {
    let parts: Vec<&str> = m.id.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() >= 3 {
        format!("{} / {}", parts[0], parts[1])
    } else if parts.len() == 2 {
        parts[0].to_string()
    } else if !m.group.is_empty() {
        m.group.clone()
    } else {
        "Other".to_string()
    }
}

fn model_group_sort_rank(group_key: &str) -> u8 {
    if group_key.ends_with("/ auto") || group_key == "auto" {
        2
    } else if group_key.starts_with("magpie / ") {
        1
    } else {
        0
    }
}

/// Strips Magpie's synthetic `" · routing group"` / `" · GLM Gateway"` suffix from the primary
/// model title because the section header and exact monospace selector already show the provider/route.
pub(crate) fn format_model_picker_title(m: &karas_core::agents::models::AgentModelOption) -> (String, bool) {
    let is_auto = m.id.contains("/auto/")
        || m.label.to_ascii_lowercase().contains("routing group");
    let raw = m.display_name().trim();
    let title = if let Some((head, tail)) = raw.split_once(" · ") {
        let tl = tail.trim().to_ascii_lowercase();
        if tl == "routing group" || tl == "glm gateway" || tl == "chatgpt" || tl == "zcode" {
            head.trim().to_string()
        } else {
            raw.to_string()
        }
    } else {
        raw.to_string()
    };
    (title, is_auto)
}

/// Removes redundant `[Image #1, 1568x1109]` placeholder tags (both standalone and inline prefixes)
/// from user text once the real image thumbnail renders visually.
fn clean_image_placeholder_lines(text: &str, has_rendered_images: bool) -> String {
    if !has_rendered_images {
        return text.to_string();
    }
    let mut out = Vec::new();
    for line in text.lines() {
        let mut rest = line.trim();
        while rest.starts_with("[Image #") {
            if let Some(end_idx) = rest.find(']')
                && end_idx <= 42
            {
                rest = rest[end_idx + 1..].trim_start();
            } else {
                break;
            }
        }
        if !rest.is_empty() {
            out.push(rest);
        }
    }
    out.join("\n").trim().to_string()
}

/// When a message was written, by the clock of `zone`.
fn format_msg_time<Z: TimeZone>(raw: &str, zone: &Z) -> Option<String>
where
    Z::Offset: std::fmt::Display,
{
    let at = DateTime::parse_from_rfc3339(raw.trim()).ok()?;
    Some(at.with_timezone(zone).format("%H:%M").to_string())
}

/// When a message was sent, as `today` says it or with its day if that is over.
fn full_msg_time(raw: &str, today: &str, lang: Lang) -> Option<String> {
    let at = DateTime::parse_from_rfc3339(raw.trim()).ok()?.with_timezone(&Local);
    let form = match (Local::now().date_naive() - at.date_naive()).num_days() {
        0 => today,
        1 => tr(lang, "Yesterday %H:%M", "昨天 %H:%M"),
        _ => tr(lang, "%b %-d, %Y, %H:%M", "%Y年%-m月%-d日 %H:%M"),
    };
    Some(at.format(form).to_string())
}

/// Its time, and what can be done with a message, while the pointer is over `grp_name`. They go
/// outwards from the side the message is on: the buttons, when it was, and whether it was copied,
/// which is last so that it moves nothing.
#[allow(clippy::too_many_arguments)]
fn render_msg_actions(
    msg_id: &str,
    time: &str,
    raw_text: &str,
    grp_name: SharedString,
    copied: Option<Copied>,
    th: KarasTheme,
    lang: Lang,
    on_quote: Arc<dyn Fn(String) + 'static>,
    on_resend: Option<Arc<dyn Fn(String) + 'static>>,
    on_change: Option<Arc<dyn Fn() + 'static>>,
    at_left: bool,
) -> gpui::Stateful<Div> {
    let mut told: Vec<AnyElement> = Vec::new();
    told.extend(copied.map(|copied| {
        let word = copied.word(th, lang).key(SharedString::from(format!("msg-copied-{msg_id}")));
        word.flex_shrink_0().into_any_element()
    }));
    if let Some(time) = format_msg_time(time, &Local) {
        let time = div()
            .key(SharedString::from(format!("msg-time-{msg_id}")))
            .text_size(px(10.5))
            .font_family(th.fonts.mono)
            .text_color(th.muted_fg)
            .child(time);
        let line = div().w(px(1.0)).h(px(10.0)).bg(with_alpha(th.divider, 0.85));
        told.extend([time.into_any_element(), line.into_any_element()]);
    }
    let (before, after) = if at_left {
        told.reverse();
        (Vec::new(), told)
    } else {
        (told, Vec::new())
    };
    let quote_text = raw_text.to_string();
    let resend_text = raw_text.to_string();
    div()
        // group_hover needs an id to redraw when the pointer enters the message.
        .key(SharedString::from(format!("msg-bar-{msg_id}")))
        .flex_shrink_0()
        .px(px(2.0))
        .py(px(1.0))
        .flex()
        .items_center()
        .gap(px(4.0))
        .opacity(if copied.is_some() { 1.0 } else { 0.0 })
        .when(copied.is_none(), |d| {
            d.group_hover(grp_name, |s| s.opacity(1.0)).hover(|s| s.opacity(1.0))
        })
        .children(before)
        .child(
            div()
                .key(SharedString::from(format!("msg-quote-{msg_id}")))
                .px(px(4.0))
                .py(px(1.5))
                .rounded(px(5.0))
                .flex()
                .items_center()
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .active(|s| s.opacity(0.68))
                .tooltip(tooltip_view(
                    tr(lang, "Quote into composer", "引用到输入框"),
                    None,
                    th,
                ))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    on_quote(quote_text.clone());
                })
                .child(svg_icon("icons/message-square.svg", 11.0, th.muted_fg)),
        )
        .when_some(on_change, |d, change| {
            d.child(
                div()
                    .key(SharedString::from(format!("msg-change-{msg_id}")))
                    .px(px(4.0))
                    .py(px(1.5))
                    .rounded(px(5.0))
                    .flex()
                    .items_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
                    .active(|s| s.opacity(0.68))
                    .tooltip(tooltip_view(tr(lang, "Change the notes", "修改批注"), None, th))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        change();
                    })
                    .child(svg_icon("icons/pencil.svg", 11.0, th.muted_fg)),
            )
        })
        .when_some(on_resend, |d, cb| {
            d.child(
                div()
                    .key(SharedString::from(format!("msg-resend-{msg_id}")))
                    .px(px(4.0))
                    .py(px(1.5))
                    .rounded(px(5.0))
                    .flex()
                    .items_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
                    .active(|s| s.opacity(0.68))
                    .tooltip(tooltip_view(
                        tr(lang, "Edit & resend", "编辑重发"),
                        None,
                        th,
                    ))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        cb(resend_text.clone());
                    })
                    .child(svg_icon("icons/refresh-cw.svg", 11.0, th.muted_fg)),
            )
        })
        .child(CopyButton::of_message(msg_id, raw_text, th, lang))
        .children(after)
}

/// As high as the gap between an answer and the steps or the live line below it.
const ANSWER_ACTIONS: f32 = 14.0;

/// The actions of an answer, whose first icon is right below where its text begins. They are as wide
/// as the answer, so that the pointer can come from anywhere in it and they stay.
fn below_answer_actions(actions: gpui::Stateful<Div>) -> gpui::Stateful<Div> {
    actions
        .absolute()
        .top(relative(1.0))
        .left(px(-4.0))
        .right(px(0.0))
        .h(px(ANSWER_ACTIONS))
        .line_height(px(ANSWER_ACTIONS))
        .p(px(0.0))
}

/// The actions of a message of the user's, which is at the right.
fn below_message(actions: gpui::Stateful<Div>) -> gpui::Stateful<Div> {
    actions.absolute().top(relative(1.0)).right(px(0.0))
}

/// A review with what came with it, which may have been left in the agent's input.
fn review_message(
    p: &ChatBodyProps<'_>,
    id: &str,
    review: &Arc<Review>,
    (text, images): (&str, &[String]),
    changed: &Changed,
    font: f32,
    found: Option<gpui::Hsla>,
    actions: Option<AnyElement>,
) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    let cwd = p.pane.map_or("", |pane| pane.cwd.as_str());
    let others = &images[..images.len() - own_images(review, images)];
    let (mut others, _) = render_message_images(id, others, cwd, th, lang, &p.cb.on_open_lightbox);
    others.extend(review.files(text).into_iter().map(|file| file_chip(file, th)));
    if !review.pictures.is_empty() {
        let card = NotesCard {
            review,
            noted: p.noted.get(&review.id).map(Vec::as_slice),
            first: review.follows.as_ref().and_then(|first| p.noted.get(first)).map(Vec::as_slice),
            changed: changed.get(review.follows.as_ref().unwrap_or(&review.id)),
            images,
            others,
            cwd,
            font,
            found,
            open_state: p.open_state,
            on_set_open: p.cb.on_set_open.clone(),
            on_open_lightbox: p.cb.on_open_lightbox.clone(),
            actions,
            th,
            lang,
        };
        return card.render();
    }
    let card = ReviewCard { found, actions, ..review_card(p, review, font) }.render();
    if others.is_empty() {
        return card;
    }
    let others = div().flex().flex_wrap().justify_end().gap(px(8.0)).children(others);
    div().w_full().flex().flex_col().gap(px(6.0)).child(others).child(card).into_any_element()
}

fn review_card<'a>(p: &'a ChatBodyProps<'_>, review: &'a Arc<Review>, font: f32) -> ReviewCard<'a> {
    ReviewCard {
        review,
        font,
        found: None,
        open_state: p.open_state,
        text: ReviewText {
            cwd: p.pane.map(|pane| pane.cwd.clone()).unwrap_or_default(),
            theme: p.theme,
            lang: p.lang,
            svg_renderer: p.svg_renderer.clone(),
            on_open_lightbox: p.cb.on_open_lightbox.clone(),
        },
        on_set_open: p.cb.on_set_open.clone(),
        on: p.cb.on_review.clone(),
        actions: None,
    }
}

fn found_fill(found: FindMatchState, th: KarasTheme) -> Option<gpui::Hsla> {
    match found {
        FindMatchState::Active => Some(with_alpha(th.primary, 0.32)),
        FindMatchState::Matched => Some(with_alpha(th.primary, 0.16)),
        FindMatchState::None => None,
    }
}

/// How many lines there is room for in what another session sent once it is unfolded, until all is
/// asked for. That is three with gaps between them, or a title and a line.
const LETTER_LINES: f32 = 3.5;

/// How wide the icon of a step is, and how far the words are from it.
const STEP_ICON: f32 = 14.0;
const STEP_GAP: f32 = 8.0;

/// What a bot or another session sent with `hc send`. The user didn't write it, so it is no bubble,
/// but a line among the steps, which unfolds below.
struct SessionMessage<'a> {
    item: &'a ChatItem,
    text: &'a str,
    images: &'a [String],
    sender: &'a Sender<'a>,
    is_task: bool,
}

impl SessionMessage<'_> {
    fn render(self, p: &ChatBodyProps<'_>, cwd: &str, font: f32, found: FindMatchState) -> AnyElement {
        let id = &self.item.id;
        let (th, size) = (p.theme, font);
        let text = clean_image_placeholder_lines(self.text, !self.images.is_empty());
        let start = letter_start(&text, cwd, th);
        let is_found = found != FindMatchState::None;
        let (open, mounted) = resolve_open(p.open_state, &letter_key(id), false);
        // What the search found may be further down.
        let was_found = !open && p.exits.here.found.contains_key(id);
        let (open, mounted) = (open || is_found, mounted || is_found || was_found);

        let line = SharedString::from(start.line);
        let pictures = self.images.len() + start.pictures;
        let room = || div().flex_1().min_w_0().relative().overflow_hidden();
        let fits = !start.more && self.images.is_empty();
        let whole = fits.then(|| {
            let words = selectable_plain_text(format!("hc-line-{id}"), line.clone(), th);
            let words = selectable_message(self.text.to_string(), size, size, |_| {}, words);
            (self.row(p, size, pictures, None), room().whitespace_nowrap().child(words))
        });
        // Unfolded, it would only be there twice.
        let begin = room().when(!open, |d| {
            let cover = selectable_cover(format!("hc-line-{id}"), self.text.to_string(), th);
            d.child(cut_line(line.clone(), size)).child(cover)
        });
        let letter = LetterRow {
            id: id.clone().into(),
            whole,
            cut: (self.row(p, size, pictures, Some((open, is_found))), begin),
            line,
            size,
            open,
            actions: render_msg_actions(
                id,
                // Unfolded, it is told there.
                if open { "" } else { &self.item.time },
                self.text,
                self.group(),
                p.copied(id),
                p.theme,
                p.lang,
                p.cb.on_quote_message.clone(),
                None,
                None,
                false,
            ),
            copied: p.copied(id).is_some(),
            chevron: rotating_chevron(
                SharedString::from(format!("hc-chev-{id}")),
                open,
                CHEVRON,
                p.theme.muted_fg,
            ),
        };
        let body = mounted.then(|| self.body(p, cwd, size, is_found || was_found));
        let card = div()
            .key(SharedString::from(format!("hc-card-{id}")))
            .group(self.group())
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .child(letter)
            .child(Reveal::new(SharedString::from(format!("hc-body-{id}")), open, body));
        found_frame(div().w_full(), found, p.theme).child(card).into_any_element()
    }

    fn group(&self) -> SharedString {
        SharedString::from(format!("hc-grp-{}", self.item.id))
    }

    /// Who it is from. `opens` tells whether the rest is unfolded, if there is any, and whether that
    /// is for a search, which then keeps it so.
    fn row(
        &self,
        p: &ChatBodyProps<'_>,
        size: f32,
        pictures: usize,
        opens: Option<(bool, bool)>,
    ) -> gpui::Stateful<Div> {
        let (th, id) = (p.theme, &self.item.id);
        let pictures = (pictures > 0).then(|| {
            div()
                .key(SharedString::from(format!("hc-pictures-{id}")))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(3.0))
                .child(svg_icon("icons/image.svg", 12.0, th.muted_fg))
                .when(pictures > 1, |d| d.child(pictures.to_string()))
        });
        div()
            .key(SharedString::from(format!("hc-row-{id}")))
            .relative()
            .w_full()
            .min_w_0()
            .min_h(px(size + 15.0))
            .flex()
            .items_center()
            .gap(px(STEP_GAP))
            .text_size(px(size))
            .line_height(relative(1.45))
            .text_color(th.muted_fg)
            .when_some(opens.filter(|(_, is_found)| !is_found), |d, (open, _)| {
                let (key, on_set_open) = (letter_key(id), p.cb.on_set_open.clone());
                let ground = HoverFade::new(
                    SharedString::from(format!("hc-hover-{id}")),
                    with_alpha(th.fg, 0.04),
                    8.0,
                );
                d.cursor(CursorStyle::PointingHand)
                    .on_click(move |_, _, _| {
                        if !open {
                            // It starts out short again.
                            on_set_open(format!("{key}:all"), false);
                        }
                        on_set_open(key.clone(), !open);
                    })
                    .child(div().absolute().inset_0().left(px(-6.0)).right(px(-6.0)).child(ground))
            })
            .child(self.from(p))
            .children(pictures)
    }

    /// Who it is from. A click goes there.
    fn from(&self, p: &ChatBodyProps<'_>) -> impl IntoElement {
        let (th, lang) = (p.theme, p.lang);
        let face = match (self.sender.bot, self.sender.pane) {
            (Some(bot), _) => render_bot_avatar(bot, STEP_ICON, th),
            (None, Some(pane)) => render_agent_mark(pane.display_agent(), true, STEP_ICON, th),
            // On a ground of its own, or it would look like a command that was run.
            (None, None) => div()
                .size_full()
                .rounded(px(4.0))
                .bg(with_alpha(th.fg, 0.1))
                .flex()
                .items_center()
                .justify_center()
                .child(svg_icon("icons/terminal.svg", 10.0, th.muted_fg))
                .into_any_element(),
        };
        let name = div()
            .key(SharedString::from(format!("hc-name-{}", self.sender.name)))
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::MEDIUM)
            .child(self.sender.name.clone());
        let task = self.is_task.then(|| {
            let task = div().flex_shrink_0().text_color(th.muted_fg);
            task.child(tr(lang, "Task", "任务"))
        });
        div()
            .key(SharedString::from(format!("hc-from-{}", self.item.id)))
            .flex_shrink_0()
            .max_w(relative(0.4))
            .flex()
            .items_center()
            .gap(px(STEP_GAP))
            // A step under what the agent says.
            .text_color(with_alpha(th.fg, 0.82))
            .child(div().size(px(STEP_ICON)).flex_shrink_0().child(face))
            .child(div().min_w_0().flex().items_center().gap(px(6.0)).children(task).child(name))
            .when_some(self.sender.pane, |d, pane| {
                let (id, on_open) = (pane.id.clone(), p.cb.on_open_session.clone());
                d.cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.text_color(th.primary))
                    .tooltip(tooltip_view(tr(lang, "Open its session", "打开它的会话"), None, th))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        on_open(id.clone());
                    })
            })
    }

    /// All of it, on a quiet ground below its line.
    fn body(
        &self,
        p: &ChatBodyProps<'_>,
        cwd: &str,
        size: f32,
        is_found: bool,
    ) -> AnyElement {
        let (th, id) = (p.theme, &self.item.id);
        let (thumbs, decoded_any) =
            render_message_images(id, self.images, cwd, th, p.lang, &p.cb.on_open_lightbox);
        let text = clean_image_placeholder_lines(self.text, decoded_any);
        let time = full_msg_time(&self.item.time, "%H:%M", p.lang).map(|time| {
            div()
                .text_size(px(size - 1.0))
                .line_height(px(size + 3.0))
                .text_color(th.muted_fg)
                .child(time)
        });
        let ground = div()
            .key(SharedString::from(format!("hc-ground-{id}")))
            // Its edge and its text are as far to the left and right of where the name begins.
            .ml(px(STEP_ICON + STEP_GAP - 4.0))
            .px(px(8.0))
            .pt(px(6.0))
            .pb(px(8.0))
            .rounded(px(10.0))
            .bg(with_alpha(th.fg, if th.dark { 0.045 } else { 0.035 }))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(time)
            .when(!thumbs.is_empty(), |d| {
                d.child(div().flex().flex_wrap().gap(px(8.0)).children(thumbs))
            })
            .when(!text.is_empty(), |d| d.child(self.words(text, p, cwd, size, is_found)));
        div().pt(px(2.0)).pb(px(4.0)).child(ground).into_any_element()
    }

    fn words(
        &self,
        text: String,
        p: &ChatBodyProps<'_>,
        cwd: &str,
        size: f32,
        is_found: bool,
    ) -> Reveal {
        let th = p.theme;
        let line = size * LETTER_LINE;
        let key = format!("{}:all", letter_key(&self.item.id));
        let open = resolve_open(p.open_state, &key, false).0 || is_found;
        let label = match open {
            true => tr(p.lang, "Show less", "收起"),
            false => tr(p.lang, "Show more", "展开"),
        };
        let on_set_open = p.cb.on_set_open.clone();
        let button = div()
            .key(SharedString::from(format!("more-hc-{}", self.item.id)))
            .pt(px(6.0))
            .text_size(px(size - 1.0))
            .line_height(px(size + 3.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(with_alpha(th.fg, 0.88))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.text_color(th.primary))
            .on_click({
                let key = key.clone();
                move |_, _, _| on_set_open(key.clone(), !open)
            })
            .child(label);
        let more = div().flex().when(!is_found, |d| d.child(button));
        let ctx = MarkdownRenderCtx { letter: true, ..markdown_ctx(p, cwd, &self.item.id, th, size) };
        let words = render_markdown_message(&text, &ctx);
        let exact = Rc::new(Cell::new(None));
        let measured = exact.clone();
        let words = selectable_message(
            self.text.to_string(),
            line * LETTER_LINES,
            line,
            move |height| measured.set(Some(height)),
            words,
        );
        Reveal::new(SharedString::from(key), open, Some(words))
            .peek(line * LETTER_LINES, exact, more.into_any_element())
    }
}

/// What tells whether a message from another session is unfolded.
fn letter_key(id: &str) -> String {
    format!("hc-{id}")
}

/// A line that ends in an ellipsis where the room does. GPUI's own is cut off after Chinese
/// punctuation, which it takes for narrower than it is within a line.
fn cut_line(line: SharedString, size: f32) -> impl IntoElement {
    let height = px(size * 1.45);
    canvas(
        move |room, window, _| {
            let width = room.size.width;
            let run = window.text_style().to_run(0);
            let shape = |text: SharedString| {
                let runs = [gpui::TextRun { len: text.len(), ..run.clone() }];
                window.text_system().shape_line(text, px(size), &runs, None)
            };
            let whole = shape(line.clone());
            if whole.width <= width {
                return whole;
            }
            let mut end = whole.closest_index_for_x(width);
            loop {
                let cut = shape(format!("{}…", line[..end].trim_end()).into());
                let Some(last) = line[..end].chars().next_back().filter(|_| cut.width > width) else {
                    return cut;
                };
                end -= last.len_utf8();
            }
        },
        move |room, line, window, cx| {
            // What can't be drawn has been logged where it was shaped.
            let _ = line.paint(room.origin, height, gpui::TextAlign::Left, None, window, cx);
        },
    )
    .w_full()
    .h(height)
}

const CHEVRON: f32 = 14.0;

/// It stands in the middle of this much room at the end of the line.
const CHEVRON_ROOM: f32 = 20.0;

/// What the actions of a message in one line take: its time and two buttons.
const ACTIONS: f32 = 92.0;

/// The line of a message from another session. Its actions only take room while the pointer is over
/// it, and it only unfolds if it doesn't fit beside them.
#[derive(IntoElement)]
struct LetterRow {
    id: ElementId,
    /// Who it is from and what it says, if this line is all there is.
    whole: Option<(gpui::Stateful<Div>, Div)>,
    cut: (gpui::Stateful<Div>, Div),
    line: SharedString,
    size: f32,
    open: bool,
    actions: gpui::Stateful<Div>,
    copied: bool,
    chevron: AnyElement,
}

impl RenderOnce for LetterRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| (false, false));
        let (is_over, is_cut) = *state.read(cx);
        let acts = is_over || self.copied;
        let end = div().size(px(CHEVRON_ROOM)).flex_shrink_0().flex().items_center().justify_center();
        let ((row, words), end) = match self.whole {
            Some(whole) if !is_cut && !self.open => (whole, end),
            _ => {
                let shown = if is_over || self.open { 0.75 } else { 0.0 };
                (self.cut, end.child(div().opacity(shown).child(self.chevron)))
            }
        };
        let measured = state.clone();
        let measure = canvas(
            move |room, window, cx| {
                let size = px(self.size);
                let run = window.text_style().to_run(self.line.len());
                let width = window.text_system().shape_line(self.line, size, &[run], None).width;
                let room = room.size.width - px(if acts { 0.0 } else { ACTIONS + STEP_GAP });
                measured.update(cx, |state, cx| {
                    if state.1 != (width > room) {
                        state.1 = width > room;
                        cx.notify();
                    }
                });
            },
            |_, (), _, _| {},
        );
        row.on_hover(move |over, _, cx| {
            state.update(cx, |state, cx| {
                state.0 = *over;
                cx.notify();
            })
        })
        .child(words.child(measure.absolute().inset_0()))
        .when(acts, |d| d.child(self.actions.min_w(px(ACTIONS)).justify_end()))
        .child(end)
    }
}

#[allow(clippy::too_many_arguments)]
fn render_user_message(
    msg_id: &str,
    time: &str,
    text: &str,
    images: &[String],
    cwd: &str,
    ui_font: f32,
    copied: Option<Copied>,
    find_state: FindMatchState,
    th: KarasTheme,
    lang: Lang,
    on_open_lightbox: Arc<dyn Fn(LightboxItem) + 'static>,
    on_quote_message: Arc<dyn Fn(String) + 'static>,
    on_resend_message: Arc<dyn Fn(String) + 'static>,
) -> AnyElement {
    let grp = SharedString::from(format!("usr-msg-grp-{msg_id}"));
    let bubble_border = match find_state {
        FindMatchState::Active => with_alpha(th.primary, 0.82),
        FindMatchState::Matched => with_alpha(th.primary, 0.45),
        FindMatchState::None => th.border,
    };

    // Compact OpenUI submission echo pill instead of raw JSON!
    if let Some(echo) = parse_openui_echo(text) {
        let mut kv_chips = Vec::new();
        for (k, v) in &echo.values {
            let val_s = match v {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            kv_chips.push(
                div()
                    .px(px(7.0))
                    .py(px(2.0))
                    .rounded(px(5.0))
                    .bg(th.muted)
                    .text_size(px(11.0))
                    .text_color(th.muted_fg)
                    .child(format!("{k}: {val_s}"))
                    .into_any_element(),
            );
        }
        return div()
            .w_full()
            .group(grp.clone())
            .flex()
            .justify_end()
            .child(
                div()
                    .relative()
                    .max_w(px(620.0))
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(12.0))
                    .bg(th.card)
                    .border_1()
                    .border_color(bubble_border)
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(svg_icon("icons/check.svg", 13.0, th.success))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(th.fg)
                                    .child(format!(
                                        "{} · {}",
                                        tr(lang, "Submitted", "已提交"),
                                        echo.label
                                    )),
                            ),
                    )
                    .when(!kv_chips.is_empty(), |d| {
                        d.child(div().flex().flex_wrap().gap(px(5.0)).children(kv_chips))
                    })
                    .child(below_message(render_msg_actions(
                        msg_id,
                        time,
                        text,
                        grp,
                        copied,
                        th,
                        lang,
                        on_quote_message,
                        Some(on_resend_message),
                        None,
                        false,
                    ))),
            )
            .into_any_element();
    }

    let (img_els, decoded_any) =
        render_message_images(msg_id, images, cwd, th, lang, &on_open_lightbox);
    let clean_text = clean_image_placeholder_lines(text, decoded_any);

    div()
        .w_full()
        .min_w_0()
        .group(grp.clone())
        .flex()
        .justify_end()
        .child(
            div()
                .relative()
                .max_w(relative(0.84))
                .min_w_0()
                .px(px(13.0))
                .py(px(9.0))
                .rounded(px(14.0))
                .bg(th.user_bubble_bg)
                .border_1()
                .border_color(if find_state == FindMatchState::None {
                    with_alpha(th.border, 0.55)
                } else {
                    bubble_border
                })
                .flex()
                .flex_col()
                .gap(px(8.0))
                .when(!img_els.is_empty(), |d| {
                    d.child(div().flex().flex_wrap().gap(px(8.0)).children(img_els))
                })
                .when(!clean_text.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(ui_font))
                            .line_height(px(ui_font * 1.52))
                            .text_color(th.fg)
                            .child(selectable_plain_text(
                                SharedString::from(format!("usr-sel-{msg_id}")),
                                clean_text,
                                th,
                            )),
                    )
                })
                .child(below_message(render_msg_actions(
                    msg_id,
                    time,
                    text,
                    grp,
                    copied,
                    th,
                    lang,
                    on_quote_message,
                    Some(on_resend_message),
                    None,
                    false,
                ))),
        )
        .into_any_element()
}

/// A small picture that opens when it is clicked.
pub(crate) fn picture_thumb(
    key: String,
    render: Arc<RenderImage>,
    (width, height): (f32, f32),
    fit: ObjectFit,
    th: KarasTheme,
    on_open: impl Fn() + 'static,
) -> AnyElement {
    div()
        .key(SharedString::from(key))
        .w(px(width))
        .h(px(height))
        .rounded(px(9.0))
        .overflow_hidden()
        .border_1()
        .border_color(with_alpha(th.border, 0.85))
        .bg(th.code_bg)
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.border_color(th.primary))
        .on_click(move |_, _, _| on_open())
        .child(img(ImageSource::Render(render)).size_full().rounded(px(8.0)).object_fit(fit))
        .into_any_element()
}

/// The pictures of a message (blob:sha256, data:image, or local paths) as thumbnails, and whether
/// any of them could be read.
fn render_message_images(
    msg_id: &str,
    images: &[String],
    cwd: &str,
    th: KarasTheme,
    lang: Lang,
    on_open_lightbox: &Arc<dyn Fn(LightboxItem) + 'static>,
) -> (Vec<AnyElement>, bool) {
    let mut img_els: Vec<AnyElement> = Vec::new();
    let mut decoded_any = false;
    for (idx, img_ref) in images.iter().enumerate() {
        if let Some(cached) = load_any_image_ref(img_ref, cwd) {
            decoded_any = true;
            let aspect = (cached.width as f32 / cached.height.max(1) as f32).clamp(0.4, 3.0);
            let (thumb_w, thumb_h) = if aspect >= 1.0 {
                let w = 220.0f32.min(cached.width as f32).max(96.0);
                let h = (w / aspect).clamp(64.0, 150.0);
                (h * aspect, h)
            } else {
                let h = 150.0f32.min(cached.height as f32).max(80.0);
                let w = (h * aspect).clamp(64.0, 220.0);
                (w, w / aspect)
            };
            let lb = on_open_lightbox.clone();
            let render_for_lb = cached.render.clone();
            let cw = cached.width;
            let ch = cached.height;
            let title_lb = format!("{} #{} ({cw}×{ch})", tr(lang, "Image", "图片"), idx + 1);
            let key = format!("usr-img-{msg_id}-{idx}");
            let thumb = picture_thumb(key, cached.render, (thumb_w, thumb_h), ObjectFit::Cover, th, move || {
                lb(LightboxItem {
                    title: title_lb.clone(),
                    render: render_for_lb.clone(),
                    width: cw,
                    height: ch,
                    source_path: None,
                    drawing: None,
                });
            });
            img_els.push(thumb);
        } else {
            // Clean compact fallback badge — never dump raw 70-character sha256 blob hashes!
            img_els.push(
                div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(7.0))
                    .bg(th.muted)
                    .border_1()
                    .border_color(with_alpha(th.border, 0.7))
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .child(svg_icon("icons/paperclip.svg", 11.5, th.muted_fg))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(th.muted_fg)
                            .child(format!("{} #{}", tr(lang, "Image", "图片"), idx + 1)),
                    )
                    .into_any_element(),
            );
        }
    }
    (img_els, decoded_any)
}

/// Stands where the composer was once the program is gone: why, and what it said last.
fn render_ended_card(
    ended: &Ended,
    why: &str,
    th: KarasTheme,
    lang: Lang,
    on_close: Arc<dyn Fn() + 'static>,
) -> gpui::Div {
    let close = div()
        .key("ended-close")
        .px(px(10.0))
        .py(px(4.0))
        .rounded(px(7.0))
        .text_size(px(12.0))
        .text_color(th.fg_secondary)
        .bg(with_alpha(th.fg, 0.07))
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.bg(with_alpha(th.fg, 0.13)))
        .on_click(move |_, _, _| on_close())
        .child(tr(lang, "Close session", "关闭会话"));
    let head = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(svg_icon("icons/shield-alert.svg", 14.0, th.danger))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.fg)
                .child(why.to_string()),
        )
        .child(close);
    div()
        .w_full()
        .p(px(14.0))
        .rounded(px(14.0))
        .bg(th.card)
        .border_1()
        .border_color(with_alpha(th.danger, 0.35))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(head)
        .when(!ended.last.is_empty(), |d| {
            d.child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(px(8.0))
                    .bg(with_alpha(th.fg, 0.045))
                    .overflow_hidden()
                    .font_family(th.fonts.mono)
                    .text_size(px(11.5))
                    .line_height(px(17.0))
                    .text_color(with_alpha(th.fg, 0.8))
                    .child(selectable_plain_text("ended-last", ended.last.clone(), th)),
            )
        })
}

/// What was written for a session that ended and can't be sent to it anymore, to be taken along.
fn render_unsent(
    unsent: &ComposerDraft,
    th: KarasTheme,
    lang: Lang,
) -> gpui::Div {
    let text = SharedString::from(unsent.plain());
    let head = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .text_size(px(11.5))
        .text_color(th.muted_fg)
        .child(tr(lang, "Not sent", "没有发出的内容"))
        .child(CopyButton::new("ended-copy-unsent", text.clone(), th, lang));
    div().w_full().flex().flex_col().gap(px(4.0)).child(head).child(
        div()
            .id("ended-unsent-box")
            .w_full()
            .max_h(px(180.0))
            .overflow_y_scroll()
            .px(px(10.0))
            .py(px(8.0))
            .rounded(px(8.0))
            .bg(with_alpha(th.fg, 0.045))
            .text_size(px(12.0))
            .line_height(px(18.0))
            .text_color(with_alpha(th.fg, 0.8))
            .child(selectable_plain_text("ended-unsent", text, th)),
    )
}

fn render_pending_prompt_card(
    prompt: &PendingPrompt,
    th: KarasTheme,
    lang: Lang,
    on_answer: Arc<dyn Fn(usize) + 'static>,
    on_submit: Arc<dyn Fn() + 'static>,
    on_cancel: Arc<dyn Fn() + 'static>,
) -> AnyElement {
    let is_approval = prompt.command.is_some()
        || prompt.title.to_ascii_lowercase().contains("allow")
        || prompt.title.to_ascii_lowercase().contains("approval");
    let badge_color = if is_approval { th.warning } else { th.primary };
    let badge_text = if is_approval {
        tr(lang, "ACTION REQUIRED", "需要确认")
    } else {
        tr(lang, "AGENT QUESTION", "等待选择")
    };

    let mut option_rows: Vec<AnyElement> = Vec::with_capacity(prompt.options.len());
    for (idx, opt) in prompt.options.iter().enumerate() {
        let cb = on_answer.clone();
        let is_danger = opt.label.to_ascii_lowercase().starts_with("deny")
            || opt.label.eq_ignore_ascii_case("no");
        let active_border = if opt.selected {
            with_alpha(if is_danger { th.danger } else { badge_color }, 0.65)
        } else {
            th.border
        };
        let row_bg = if opt.selected {
            with_alpha(if is_danger { th.danger } else { badge_color }, 0.12)
        } else {
            th.muted
        };

        let leading: AnyElement = if let Some(checked) = opt.checked {
            div()
                .size(px(16.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(if checked {
                    th.primary
                } else {
                    with_alpha(th.muted_fg, 0.55)
                })
                .bg(if checked { th.primary } else { th.card })
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .when(checked, |d| d.child(svg_icon("icons/check.svg", 11.0, th.primary_fg)))
                .into_any_element()
        } else {
            div()
                .w(px(20.0))
                .h(px(20.0))
                .rounded(px(6.0))
                .bg(if opt.selected {
                    with_alpha(if is_danger { th.danger } else { badge_color }, 0.22)
                } else {
                    th.card
                })
                .border_1()
                .border_color(active_border)
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .font_family(th.fonts.mono)
                .text_color(if is_danger {
                    th.danger
                } else if opt.selected {
                    th.fg
                } else {
                    th.muted_fg
                })
                .child(opt.number.clone())
                .into_any_element()
        };

        option_rows.push(
            div()
                .key(SharedString::from(format!("prompt-opt-{idx}")))
                .w_full()
                .px(px(10.0))
                .py(px(7.5))
                .rounded(px(8.0))
                .bg(row_bg)
                .border_1()
                .border_color(active_border)
                .cursor(CursorStyle::PointingHand)
                .flex()
                .items_center()
                .gap(px(10.0))
                .hover(move |s| s.bg(th.hover))
                .on_click(move |_, _, _| cb(idx))
                .child(leading)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.5))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(if opt.selected {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(if is_danger { th.danger } else { th.fg })
                                .child(opt.label.clone()),
                        )
                        .when(!opt.detail.is_empty(), |d| {
                            d.child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(th.muted_fg)
                                    .child(opt.detail.clone()),
                            )
                        }),
                )
                .when(opt.selected, |d| {
                    d.child(
                        div()
                            .px(px(6.0))
                            .py(px(1.5))
                            .rounded(px(4.0))
                            .bg(with_alpha(badge_color, 0.16))
                            .text_size(px(10.0))
                            .font_family(th.fonts.mono)
                            .text_color(badge_color)
                            .child("⏎"),
                    )
                })
                .into_any_element(),
        );
    }

    let show_submit = prompt.is_multi_select();
    let submit_text = prompt
        .submit_label
        .clone()
        .unwrap_or_else(|| tr(lang, "Submit Selection", "提交选择").to_string());

    div()
        .w_full()
        .mb(px(10.0))
        .p(px(14.0))
        .rounded(px(13.0))
        .bg(th.card)
        .border_1()
        .border_color(with_alpha(badge_color, 0.55))
        .shadow_md()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .min_w_0()
                        .child(status_mark("prompt-asks", Status::Ask, 15.0, th))
                        .child(
                            div()
                                .px(px(6.5))
                                .py(px(1.5))
                                .rounded(px(5.0))
                                .bg(with_alpha(badge_color, 0.16))
                                .text_size(px(10.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(badge_color)
                                .child(badge_text),
                        )
                        .when(
                            !prompt.title.is_empty()
                                && !prompt.title.eq_ignore_ascii_case("Agent Question")
                                && !prompt.title.eq_ignore_ascii_case("Approval Required"),
                            |d| {
                                d.child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(th.fg)
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .child(prompt.title.clone()),
                                )
                            },
                        ),
                )
                .when(prompt.allow_cancel, |d| {
                    let cancel_cb = on_cancel.clone();
                    d.child(
                        div()
                            .key("prompt-cancel-btn")
                            .px(px(8.0))
                            .py(px(3.5))
                            .rounded(px(6.0))
                            .bg(th.muted)
                            .border_1()
                            .border_color(th.border)
                            .cursor(CursorStyle::PointingHand)
                            .text_size(px(11.0))
                            .text_color(th.muted_fg)
                            .hover(move |s| s.bg(th.hover).text_color(th.fg))
                            .on_click(move |_, _, _| cancel_cb())
                            .child(tr(lang, "Esc · Cancel", "Esc · 取消")),
                    )
                }),
        )
        .when(!prompt.question.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(12.5))
                    .text_color(th.fg_secondary)
                    .child(prompt.question.clone()),
            )
        })
        .when_some(prompt.command.as_ref(), |d, cmd| {
            d.child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(7.5))
                    .rounded(px(8.0))
                    .bg(th.code_bg)
                    .border_1()
                    .border_color(th.code_border)
                    .font_family(th.fonts.mono)
                    .text_size(px(11.5))
                    .text_color(th.fg)
                    .child(format!("$ {cmd}")),
            )
        })
        .child(div().flex().flex_col().gap(px(5.0)).children(option_rows))
        .when(show_submit || prompt.hints.is_some(), |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .pt(px(2.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(th.muted_fg)
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(prompt.hints.clone().unwrap_or_default()),
                    )
                    .when(show_submit, |s| {
                        let sub_cb = on_submit.clone();
                        s.child(
                            div()
                                .key("prompt-submit-btn")
                                .px(px(13.0))
                                .py(px(5.5))
                                .rounded(px(7.0))
                                .bg(th.primary)
                                .cursor(CursorStyle::PointingHand)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.primary_fg)
                                .on_click(move |_, _, _| sub_cb())
                                .child(submit_text),
                        )
                    }),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_agent_is_at_is_told_by_what_it_did_since_it_last_spoke() {
        let time = (Utc::now() - chrono::Duration::seconds(30)).to_rfc3339();
        let item = |kind| ChatItem { id: String::new(), time: time.clone(), kind };
        let said = || item(ChatItemKind::Assistant { text: "So.".into() });
        let thought = || item(ChatItemKind::Thinking { text: "Hm.".into() });
        assert_eq!(live_status(&[], 60), Status::Work);
        assert_eq!(live_status(&[said(), thought()], 60), Status::Think);
        assert_eq!(live_status(&[thought(), said()], 60), Status::Write);
        // It said that before it was asked again.
        assert_eq!(live_status(&[thought(), said()], 5), Status::Work);
        assert_eq!(waiting_label(1, Lang::En), "Waiting for a background task");
        assert_eq!(waiting_label(2, Lang::En), "Waiting for 2 background tasks");
        assert_eq!(waiting_label(2, Lang::Zh), "等待 2 个后台任务");
    }

    #[test]
    fn message_times_are_shown_by_the_local_clock() {
        let shanghai = chrono::FixedOffset::east_opt(8 * 3600).unwrap();
        let shown = |raw| format_msg_time(raw, &shanghai);
        assert_eq!(shown("2026-12-27T09:42:18Z").as_deref(), Some("17:42"));
        assert_eq!(shown("2026-12-27T18:05:00.123+08:00").as_deref(), Some("18:05"));
        assert_eq!(shown(""), None);
    }

    #[test]
    fn model_picker_derives_subprovider_group_and_strips_routing_group_suffix() {
        let m_auto = karas_core::agents::models::AgentModelOption {
            id: "magpie/auto/glm-5.3-flash".into(),
            label: "GLM-5.3-Flash · routing group".into(),
            group: "magpie".into(),
            description: String::new(),
            efforts: vec![],
            has_efforts: false,
            default_effort: String::new(),
            context_window: 1_000_000,
        };
        assert_eq!(model_picker_group_key(&m_auto), "magpie / auto");
        assert_eq!(
            format_model_picker_title(&m_auto),
            ("GLM-5.3-Flash".to_string(), true)
        );

        let m_gw = karas_core::agents::models::AgentModelOption {
            id: "magpie/glm-gateway/gemini-4-neon".into(),
            label: "Gemini 4 Neon · GLM Gateway".into(),
            group: "magpie".into(),
            description: String::new(),
            efforts: vec![],
            has_efforts: false,
            default_effort: String::new(),
            context_window: 1_048_576,
        };
        assert_eq!(model_picker_group_key(&m_gw), "magpie / glm-gateway");
        assert_eq!(
            format_model_picker_title(&m_gw),
            ("Gemini 4 Neon".to_string(), false)
        );

        assert_eq!(
            clean_image_placeholder_lines("[Image #1, 1568x1295] 这个模型选项", true),
            "这个模型选项"
        );
    }
}
