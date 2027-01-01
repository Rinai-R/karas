//! The card with what an agent asks.

use std::sync::Arc;

use gpui::{AnyElement, CursorStyle, FontWeight, SharedString, div, prelude::*, px};
use karas_core::sessions::prompt::PendingPrompt;
use karas_core::system::i18n::{Lang, tr};
use crate::ui::components::svg_icon;
use crate::ui::mark::Key;
use crate::ui::status::{Status, status_mark};
use crate::ui::theme::{KarasTheme, with_alpha};

pub(super) fn render_pending_prompt_card(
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
