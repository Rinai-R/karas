//! What the sections of the sidebar are made of: headings, hints and buttons.

use std::sync::Arc;

use gpui::{AnyElement, CursorStyle, Div, FontWeight, SharedString, div, hsla, prelude::*, px};
use karas_core::system::i18n::{Lang, tr};
use crate::ui::components::svg_icon;
use crate::ui::mark::Key;
use crate::ui::motion::tooltip_view;
use crate::ui::theme::{KarasTheme, with_alpha};

/// Unified borderless 28x28 ghost icon button shared across sidebar & chat chrome.
pub fn sidebar_icon_btn(
    id: &'static str,
    icon: &'static str,
    active: bool,
    th: KarasTheme,
) -> gpui::Stateful<Div> {
    div()
        .key(id)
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
}

pub(super) fn section_title(title: &'static str, th: KarasTheme) -> Div {
    div()
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(with_alpha(th.muted_fg, 0.80))
        .child(title)
}

pub(super) fn section_row(title: impl IntoElement, top_pad: f32) -> Div {
    div()
        .pl(px(16.0))
        .pr(px(10.25))
        .pt(px(top_pad))
        .pb(px(4.0))
        .flex()
        .items_center()
        .justify_between()
        .child(title)
}

/// Heads a section of the sidebar. The button at its end, given by its id, tooltip and shortcut,
/// makes a new one of what the section lists.
pub(super) fn section_head(
    title: impl IntoElement,
    top_pad: f32,
    (id, tip, shortcut): (&'static str, &'static str, Option<&'static str>),
    dialog_open: bool,
    th: KarasTheme,
    on_new: impl Fn() + 'static,
) -> Div {
    section_row(title, top_pad)
        .child(
            div()
                .key(id)
                .size(px(24.0))
                .rounded(px(6.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .active(|s| s.opacity(0.68))
                // Else it would come up over the dialog while the mouse rests here.
                .when(!dialog_open, |d| d.tooltip(tooltip_view(tip, shortcut, th)))
                .on_click(move |_, _, _| on_new())
                .child(svg_icon("icons/plus.svg", 12.5, with_alpha(th.muted_fg, 0.72))),
        )
}

/// Says that a section lists nothing.
pub(super) fn empty_hint(text: &'static str, th: KarasTheme) -> AnyElement {
    div()
        .px(px(16.0))
        .py(px(6.0))
        .text_size(px(12.0))
        .text_color(with_alpha(th.muted_fg, 0.55))
        .child(text)
        .into_any_element()
}

/// Ends what is listed below a bot with how much of it is archived, and leads there.
pub(super) fn archived_row(
    bot: &str,
    count: usize,
    is_open: bool,
    lang: Lang,
    th: KarasTheme,
    on_list: Arc<dyn Fn(String)>,
) -> AnyElement {
    let id = bot.to_string();
    let color = with_alpha(th.muted_fg, if is_open { 1.0 } else { 0.62 });
    div()
        .key(SharedString::from(format!("sb-archived-{bot}")))
        .ml(px(28.0))
        .mr(px(8.0))
        .h(px(28.0))
        .px(px(8.0))
        .rounded(px(8.0))
        .flex()
        .items_center()
        .gap(px(9.0))
        .cursor(CursorStyle::PointingHand)
        .text_size(px(12.0))
        .text_color(color)
        .when(is_open, |d| d.bg(th.selected))
        .hover(move |s| s.bg(th.hover).text_color(th.fg))
        .active(|s| s.opacity(0.74))
        .on_click(move |_, _, _| on_list(id.clone()))
        .child(svg_icon("icons/archive.svg", 13.0, color))
        .child(format!("{} {count}", tr(lang, "Archived", "已归档")))
        .into_any_element()
}

/// Quiet Alma-style sub-group label (`Pinned`, `Needs you`, `Working`, `Settled`) inside `Chats`.
pub(super) fn status_sublabel(label: impl Into<SharedString>, top_pad: f32, th: KarasTheme) -> AnyElement {
    div()
        .px(px(16.0))
        .pt(px(top_pad))
        .pb(px(3.0))
        .text_size(px(11.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(with_alpha(th.muted_fg, 0.62))
        .child(label.into())
        .into_any_element()
}
