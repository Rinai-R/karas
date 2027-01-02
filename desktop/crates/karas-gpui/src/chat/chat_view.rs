//! A conversation from top to bottom: its feed, what floats over it, and the composer.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, Div, Entity, ExternalPaths, ScrollDelta, ScrollHandle,
    SharedString, div, prelude::*, px,
};
use karas_core::agents::models::AgentLaunch;
use karas_core::bots::workspace::{KarasBot, KarasWorkspaceFile};
use karas_core::herdr::{HerdrPane, HerdrSnapshot};
use karas_core::review::review_drafts::{Base, NotedPicture};
use karas_core::sessions::outbox::{Attachment, View};
use karas_core::sessions::prompt::PendingPrompt;
use karas_core::system::config::KarasConfig;
use karas_core::system::i18n::{Lang, tr};
use karas_core::transcript::TranscriptSnapshot;
use crate::app::core_host::CoreNotice;
use crate::app::exits::Exits;
use crate::chat::blocks::{FeedBlock, block_matches_query, group_chat_items};
use crate::chat::column::{COLUMN_PAD, Place, column_edges, keep_place};
use crate::chat::composer::render_composer;
use crate::chat::composer_extras::ComposerDraft;
use crate::chat::empty::render_welcome;
use crate::chat::feed::render_feed;
use crate::chat::find_bar::{render_find_bar, render_jump_pill};
use crate::chat::live_line::{live_label, live_status, render_live_line, waiting_label};
use crate::chat::notes_view::OnNotes;
use crate::chat::open_state::OpenState;
use crate::chat::reply_notes_view::ReplyNotes;
use crate::command::Command;
use crate::content::chat_selection::{Surface, selection_surface};
use crate::content::markdown::MarkdownRenderCtx;
use crate::content::rich_media::LightboxItem;
use crate::content::selection_bar::{SelectionAction, render_selection_bar};
use crate::inspector::review_view::OnReview;
use crate::sidebar::panes::pane_needs_attention;
use crate::ui::components::KarasTextInput;
use crate::ui::copy_button::Copied;
use crate::ui::mark::Key;
use crate::ui::motion::{ease_out_expo, render_overlay_scrollbar, with_fold};
use crate::ui::status::Status;
use crate::ui::theme::{KarasTheme, font_family, with_alpha};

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
    /// Unless no note can be on what is selected.
    pub on_note_selection: Option<Arc<dyn Fn() + 'static>>,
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
pub(super) const FEED_GAP: f32 = 22.0;
/// Below the last of them. What the agent is at stands in it, so nothing moves when that comes
/// and goes.
const FEED_END: f32 = 36.0;
/// Above it, for the actions of an answer.
const LIVE_GAP: f32 = 10.0;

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
        return render_welcome(p);
    }

    let pane = p.pane.unwrap();
    let is_working = pane.status == "working" || pane.status == "running";
    // It stopped, but goes on once what it left running in the background is done.
    let waits = !is_working && !p.told && pane.background > 0 && pane.error.is_empty();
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
    let (feed_els, mut gaps, step_tells) = render_feed(
        &p, pane, cwd, blocks, older_count, &find_needle, active_block_idx, &matched_block_set, fresh,
        is_working, chat_font, step_size,
    );

    let composer = render_composer(&p, pane, column_w, fresh, is_working, &glide);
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

    // Every one is a child of the feed itself, so `scroll_to_item` finds what was searched for.
    gaps.resize(feed_els.len(), FEED_GAP);
    if let Some(last) = gaps.last_mut() {
        *last = 0.0;
    }
    // Where an unread transcript will be, it would only jump to its place below that.
    let unread = p.transcript_loading && feed_els.is_empty();
    // Else what it asks is right below.
    let asks = pane_needs_attention(pane) && pane.error.is_empty() && pane.ended.is_none();
    // It is being woken once it is told something.
    let sleeps = pane.asleep && !p.told && p.sent.is_empty();
    let is_busy = is_working || waits || p.told || asks || sleeps;
    let live_status = if asks {
        Status::Ask
    } else if sleeps {
        Status::Asleep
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
    let note = p.cb.on_note_selection.clone().map(|run| SelectionAction {
        id: "sel-note",
        icon: "icons/pencil.svg",
        label: tr(lang, "Note", "批注"),
        run,
    });
    let selection_bar = render_selection_bar(
        p.exits.here.selection.shown(),
        &p.chat_scroll_handle,
        note.into_iter().chain([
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
        ])
        .collect(),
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
                    p.reply_notes.cells.clone(),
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
                    d.child(render_find_bar(&p, gone, &find_needle, find_active_pos, find_total))
                })
                .when_some(p.exits.here.jump.shown(), |d, (_, gone)| {
                    d.child(render_jump_pill(&p, gone, is_working, live_status))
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
