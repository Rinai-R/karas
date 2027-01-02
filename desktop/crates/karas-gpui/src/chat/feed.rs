//! The feed of a conversation: what was said and the steps between, from top to bottom.

use std::collections::HashSet;
use std::sync::Arc;

use gpui::{AnyElement, CursorStyle, FontWeight, SharedString, div, prelude::*, px, relative};
use karas_core::herdr::HerdrPane;
use karas_core::review::Review;
use karas_core::sessions::sender::Sender;
use karas_core::system::i18n::{Lang, tr};
use karas_core::transcript::{ChatItem, ChatItemKind, SentBy};
use crate::chat::blocks::{FeedBlock, FindMatchState, found_fill, found_frame};
use crate::chat::chat_view::{ChatBodyProps, FEED_GAP, markdown_ctx};
use crate::chat::empty::render_blank;
use crate::chat::letter::SessionMessage;
use crate::chat::message::{
    below_answer_actions, below_message, full_msg_time, notice_label, render_msg_actions,
    render_user_message, review_message,
};
use crate::chat::notes_view::{Changed, NotesAct};
use crate::chat::steps::Steps;
use crate::chat::trigger_card::{TriggerCard, trigger_group};
use crate::content::chat_selection::selectable_plain_text;
use crate::content::markdown::render_markdown_message;
use crate::inspector::review_view::card_group;
use crate::sidebar::panes::pane_is_working;
use crate::ui::mark::Key;
use crate::ui::theme::{KarasTheme, with_alpha};

/// Between a message from another session and what the agent says or does.
const LETTER_GAP: f32 = 12.0;

/// What is in the feed, the room below each where it isn't the usual, and whether the last steps
/// show by themselves what the agent is at.
pub(super) fn render_feed(
    p: &ChatBodyProps<'_>,
    pane: &HerdrPane,
    cwd: &str,
    blocks: Vec<FeedBlock<'_>>,
    older_count: usize,
    find_needle: &str,
    active_block_idx: Option<usize>,
    matched_block_set: &HashSet<usize>,
    fresh: bool,
    is_working: bool,
    chat_font: f32,
    step_size: f32,
) -> (Vec<AnyElement>, Vec<f32>, bool) {
    let (th, lang) = (p.theme, p.lang);
    // Whether the last steps show by themselves what the agent is at.
    let mut step_tells = false;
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
        feed_els.push(render_load_earlier(p, older_count));
    }

    // Reasoning is secondary to the reply it led to.
    let quiet = KarasTheme {
        fg: th.muted_fg,
        ..th
    };

    if blocks.is_empty() && (p.transcript_loading || !p.sent.is_empty() || is_working) {
        // Nothing yet: the transcript fades in as soon as it is read.
    } else if blocks.is_empty() {
        feed_els.push(render_blank(p, pane, fresh));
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
                        live: pane.cut_off.is_none() && (pane_is_working(pane) || !pane.blocked_kind.is_empty()),
                        since: pane.created_ms,
                        agent_steps: p.agent_steps,
                        running: p.running_commands,
                        all: find_state != FindMatchState::None,
                        size: step_size,
                        theme: th,
                        lang,
                        render_thinking: &|id, text| {
                            let mctx = markdown_ctx(p, cwd, id, quiet, step_size);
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
                        feed_els.push(message.render(p, cwd, chat_font, find_state));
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
                            p, &item.id, review, (text, images), &changed, chat_font, found, Some(actions),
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
                        let mctx = markdown_ctx(p, cwd, &item.id, th, chat_font);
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
                        feed_els.push(render_notice(item, text, find_state, th, lang));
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
            review_message(p, &id, &Arc::new(review), (&text, &[]), &changed, chat_font, None, None)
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
    (feed_els, gaps, step_tells)
}

fn render_load_earlier(p: &ChatBodyProps<'_>, older_count: usize) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    let on_earlier = p.cb.on_load_earlier.clone();
    let label = if lang == Lang::Zh {
        format!("↑ 加载更早消息（还有 {older_count} 条）")
    } else {
        format!("↑ Load earlier messages ({older_count} older)")
    };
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
        .into_any_element()
}

/// What a program said about the session: a line across the feed if it is short, else a box.
fn render_notice(
    item: &ChatItem,
    text: &str,
    find_state: FindMatchState,
    th: KarasTheme,
    lang: Lang,
) -> AnyElement {
    let is_err = matches!(item.kind, ChatItemKind::Error { .. });
    let is_short_divider =
        !is_err && text.chars().count() <= 48 && !text.contains('\n');
    if is_short_divider {
        let line_col = if find_state == FindMatchState::Active {
            with_alpha(th.primary, 0.72)
        } else {
            with_alpha(th.divider, 0.75)
        };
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
            .into_any_element()
    } else {
        let border_c = if find_state == FindMatchState::Active {
            with_alpha(th.primary, 0.78)
        } else if is_err {
            with_alpha(th.danger, 0.30)
        } else {
            with_alpha(th.divider, 0.75)
        };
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
                text.to_string(),
                th,
            ))
            .into_any_element()
    }
}
