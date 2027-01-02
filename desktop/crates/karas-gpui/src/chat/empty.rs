//! What stands where a conversation would be, while there is none.

use gpui::{AnyElement, CursorStyle, Div, FontWeight, SharedString, div, prelude::*, px};
use karas_core::herdr::HerdrPane;
use karas_core::system::i18n::{Lang, tr};
use crate::chat::chat_view::ChatBodyProps;
use crate::chat::composer::place_name;
use crate::ui::avatar::{render_agent_mark, render_bot_avatar};
use crate::ui::mark::Key;
use crate::ui::theme::with_alpha;

/// No session is selected.
pub(super) fn render_welcome(p: ChatBodyProps<'_>) -> Div {
    let (th, lang) = (p.theme, p.lang);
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
    div()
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
        )
}

/// A session in which nothing was said, or whose conversation can't be read.
pub(super) fn render_blank(p: &ChatBodyProps<'_>, pane: &HerdrPane, fresh: bool) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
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
        .into_any_element()
}
