//! The bar that says what was done or what went wrong.

use std::sync::Arc;

use gpui::{CursorStyle, Div, FontWeight, SharedString, Stateful, div, prelude::*, px};
use karas_core::system::i18n::{Lang, tr};

use crate::ui::components::svg_icon;
use crate::ui::mark::Key;
use crate::ui::motion::tooltip_view;
use crate::ui::theme::{KarasTheme, with_alpha};

#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub text: SharedString,
    pub is_error: bool,
    /// Until it is closed. Others go by themselves.
    pub stays: bool,
    /// What can be done about it.
    pub action: Option<&'static str>,
}

/// `in_line`: it has one line and is as wide as what it says, which is all in its tooltip.
pub fn notice_bar(
    notice: &Notice,
    in_line: bool,
    th: KarasTheme,
    lang: Lang,
    on_action: Arc<dyn Fn() + 'static>,
    on_close: Arc<dyn Fn() + 'static>,
) -> Stateful<Div> {
    let tint = if notice.is_error { th.danger } else { th.primary };
    let text = div().key("notice-text").min_w_0().text_color(th.fg).child(notice.text.clone());
    let text = match in_line {
        true => text.truncate().tooltip(tooltip_view(notice.text.clone(), None, th)),
        false => text.flex_1(),
    };
    div()
        .key(if notice.is_error { "notice-error" } else { "notice" })
        .min_w_0()
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(7.0))
        .bg(with_alpha(tint, 0.14))
        .text_size(px(11.5))
        .flex()
        .items_center()
        .gap(px(7.0))
        .when(notice.is_error, |d| d.child(svg_icon("icons/shield-alert.svg", 13.0, th.danger)))
        .child(text)
        .children(notice.action.map(|label| {
            div()
                .key("notice-action")
                .flex_shrink_0()
                .px(px(7.0))
                .py(px(1.5))
                .rounded(px(5.0))
                .cursor(CursorStyle::PointingHand)
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.primary)
                .hover(move |s| s.bg(with_alpha(th.fg, 0.10)))
                .active(|s| s.opacity(0.68))
                .on_click(move |click, _, cx| {
                    cx.stop_propagation();
                    // The first click may have put another question in the same place.
                    if click.click_count() == 1 {
                        on_action();
                    }
                })
                .child(label)
        }))
        .when(notice.stays, |d| {
            d.child(
                div()
                    .key("notice-close")
                    .size(px(18.0))
                    .flex_shrink_0()
                    .rounded(px(5.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(with_alpha(th.fg, 0.10)))
                    .active(|s| s.opacity(0.68))
                    .tooltip(tooltip_view(tr(lang, "Close", "关闭"), None, th))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        on_close();
                    })
                    .child(svg_icon("icons/x.svg", 11.0, th.muted_fg)),
            )
        })
}
