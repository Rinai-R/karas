//! The composer, with what stands above it and the line below it.

use std::sync::Arc;

use gpui::{
    AnyElement, CursorStyle, Div, FontWeight, MouseButton, Pixels, SharedString, div, hsla,
    prelude::*, px, relative,
};
use karas_core::agents::models::compact_tokens;
use karas_core::herdr::HerdrPane;
use karas_core::system::i18n::{Lang, tr};
use crate::chat::chat_view::ChatBodyProps;
use crate::chat::column::COLUMN_PAD;
use crate::chat::composer_extras::{
    render_attachment_strip, render_file_mention_popover, render_prompt_queue_strip,
    render_slash_popover,
};
use crate::chat::ended::{render_ended_card, render_unsent};
use crate::chat::model_picker::{active_effort, active_model, render_effort_menu, render_model_menu};
use crate::chat::notes_view::{composer_notes, removed_notes};
use crate::chat::prompt_card::render_pending_prompt_card;
use crate::chat::todos::render_todos;
use crate::platform::{dictation, keys};
use crate::ui::components::{status_dot, svg_icon};
use crate::ui::mark::Key;
use crate::ui::motion::{tooltip_view, with_fold};
use crate::ui::notice_bar::notice_bar;
use crate::ui::theme::{KarasTheme, with_alpha};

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

/// The workspace a session is in, else its folder.
pub(super) fn place_name(pane: &HerdrPane) -> String {
    if !pane.workspace_label.is_empty() {
        return pane.workspace_label.clone();
    }
    let folder = std::path::Path::new(&pane.cwd).file_name();
    folder.map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// The composer, or the card of a session that has ended.
pub(super) fn render_composer(
    p: &ChatBodyProps<'_>,
    pane: &HerdrPane,
    column_w: Pixels,
    fresh: bool,
    is_working: bool,
    glide: &impl Fn(&str) -> SharedString,
) -> Div {
    let (th, lang) = (p.theme, p.lang);
    let (todo_line, todo_list, todo_mark) = render_todos(p, pane, is_working);
    // Current Model & Effort labels for Composer toolbar.
    let active_model_id = active_model(p.transcript, p.launch);
    let active_model_label = if active_model_id.is_empty() {
        tr(lang, "Default model", "默认模型").to_string()
    } else {
        p.launch.model_name(active_model_id)
    };
    let active_effort = active_effort(p.transcript, p.launch);
    let available_efforts = p.launch.efforts_for(active_model_id);

    let model_popover = render_model_menu(p);
    // Optional Effort picker popover.
    let effort_popover = render_effort_menu(p, available_efforts);

    let att_strip = render_attachment_strip(
        p.attachments,
        th,
        p.cb.on_remove_attachment.clone(),
    );
    let notes_row = composer_notes(p.notes, p.follows, &p.reply_notes.numbers, th, lang, p.cb.on_notes.clone());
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

    let can_send = p.composer_has_text || !p.attachments.is_empty() || !p.notes.is_empty() || !p.reply_notes.numbers.is_empty();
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
                        .children(p.reply_notes.lost())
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
                                        .when(dictation::IS_THERE && p.cfg.voice.enabled, |d| {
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
                                    tr(
                                        lang,
                                        keys::on_mac_or_else("↵ queue · ⇧↵ newline", "Enter queue · Shift+Enter newline"),
                                        keys::on_mac_or_else("↵ 排队发送 · ⇧↵ 换行", "Enter 排队发送 · Shift+Enter 换行"),
                                    )
                                } else {
                                    tr(
                                        lang,
                                        keys::on_mac_or_else("↵ send · ⇧↵ newline", "Enter send · Shift+Enter newline"),
                                        keys::on_mac_or_else("↵ 发送 · ⇧↵ 换行", "Enter 发送 · Shift+Enter 换行"),
                                    )
                                }),
                        ),
                )
                .child(slash_popover)
                .child(file_mention_popover),
        );
    match &pane.ended {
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
    }
}
