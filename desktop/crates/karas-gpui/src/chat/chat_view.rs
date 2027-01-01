//! The feed of a conversation with its messages and steps, the list of tasks, and the
//! composer with its model and effort pickers.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, CursorStyle, Div, Entity, ExternalPaths, FontWeight,
    MouseButton, ScrollDelta, ScrollHandle, SharedString, div, hsla, prelude::*, px, relative,
};
use karas_core::agents::models::{AgentLaunch, compact_tokens};
use karas_core::bots::workspace::{KarasBot, KarasWorkspaceFile};
use karas_core::herdr::{HerdrPane, HerdrSnapshot};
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
use crate::chat::blocks::{
    FeedBlock, FindMatchState, block_matches_query, found_fill, found_frame, group_chat_items,
};
use crate::chat::column::{COLUMN_PAD, Place, column_edges, keep_place};
use crate::chat::composer_extras::{
    ComposerDraft, render_attachment_strip, render_file_mention_popover,
    render_prompt_queue_strip, render_slash_popover,
};
use crate::chat::ended::{render_ended_card, render_unsent};
use crate::chat::letter::SessionMessage;
use crate::chat::live_line::{live_label, live_status, render_live_line, waiting_label};
use crate::chat::message::{
    below_answer_actions, below_message, full_msg_time, notice_label, render_msg_actions,
    render_user_message, review_message,
};
use crate::chat::model_picker::{
    active_effort, active_model, format_model_picker_title, is_model_selected,
    model_group_sort_rank, model_picker_group_key,
};
use crate::chat::reply_notes_view::ReplyNotes;
use crate::chat::notes_view::{Changed, NotesAct, OnNotes, composer_notes, removed_notes};
use crate::chat::open_state::{OpenState, resolve_open};
use crate::chat::prompt_card::render_pending_prompt_card;
use crate::chat::steps::Steps;
use crate::chat::trigger_card::{TriggerCard, trigger_group};
use crate::command::Command;
use crate::content::chat_selection::{Surface, selectable_plain_text, selection_surface};
use crate::content::markdown::{MarkdownRenderCtx, render_markdown_message};
use crate::content::rich_media::LightboxItem;
use crate::content::selection_bar::{SelectionAction, render_selection_bar};
use crate::inspector::review_view::{OnReview, card_group};
use crate::sidebar::panes::{pane_is_working, pane_needs_attention};
use crate::ui::avatar::{render_agent_mark, render_bot_avatar};
use crate::ui::components::{KarasTextInput, floating, menu_row, status_dot, svg_icon};
use crate::ui::copy_button::Copied;
use crate::ui::mark::Key;
use crate::ui::motion::{
    Reveal, come_and_go, ease_out_expo, render_overlay_scrollbar, rotating_chevron, tooltip_view,
    with_fold,
};
use crate::ui::notice_bar::notice_bar;
use crate::ui::status::{Status, status_mark};
use crate::ui::theme::{KarasTheme, font_family, with_alpha};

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
    /// The notes on replies, which go with the message too.
    pub reply_notes: &'a ReplyNotes,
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
    pub(super) fn copied(&self, id: &str) -> Option<Copied> {
        self.copied.filter(|(message, _)| *message == id).map(|(_, copied)| copied)
    }
}

/// The key of a session's list of tasks among what is folded or unfolded.
pub(crate) fn todos_key(pane_id: &str) -> String {
    format!("todos-{pane_id}")
}

fn is_todo_done(status: &str) -> bool {
    matches!(status, "completed" | "done")
}

pub(super) fn markdown_ctx<'a>(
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
        notes: p.reply_notes.of(message_id),
    }
}

/// Between messages there is room for the actions of the upper one.
const FEED_GAP: f32 = 22.0;
/// Below the last of them. What the agent is at stands in it, so nothing moves when that comes
/// and goes.
const FEED_END: f32 = 36.0;
/// Above it, for the actions of an answer.
const LIVE_GAP: f32 = 10.0;

/// Between a message from another session and what the agent says or does.
const LETTER_GAP: f32 = 12.0;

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

/// The end of the conversation is out of sight.
pub(crate) fn is_away_from_end(scroll: &ScrollHandle) -> bool {
    let end = f32::from(scroll.max_offset().y);
    end > 40.0 && f32::from(scroll.offset().y) > -end + 64.0
}
