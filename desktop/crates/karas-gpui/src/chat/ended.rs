//! What stands in the composer's place once a session has ended.

use std::sync::Arc;

use gpui::{CursorStyle, FontWeight, SharedString, div, prelude::*, px};
use karas_core::herdr::Ended;
use karas_core::system::i18n::{Lang, tr};
use crate::chat::composer_extras::ComposerDraft;
use crate::content::chat_selection::selectable_plain_text;
use crate::ui::components::svg_icon;
use crate::ui::copy_button::CopyButton;
use crate::ui::mark::Key;
use crate::ui::theme::{KarasTheme, with_alpha};

/// Stands where the composer was once the program is gone: why, and what it said last.
pub(super) fn render_ended_card(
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
pub(super) fn render_unsent(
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
