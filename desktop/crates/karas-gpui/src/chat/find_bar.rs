//! What floats over the feed: the bar to search in it, and the way back to its end.

use gpui::{CursorStyle, Div, FontWeight, MouseButton, div, prelude::*, px};
use crate::chat::chat_view::ChatBodyProps;
use crate::ui::components::svg_icon;
use crate::ui::mark::Key;
use crate::ui::motion::come_and_go;
use crate::ui::status::{Status, status_mark};
use crate::ui::theme::with_alpha;

pub(super) fn render_find_bar(
    p: &ChatBodyProps<'_>,
    gone: bool,
    find_needle: &str,
    find_active_pos: usize,
    find_total: usize,
) -> Div {
    let th = p.theme;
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
    div()
        .absolute()
        .top(px(10.0))
        .right(px(20.0))
        .child(come_and_go("chat-find-bar-anim", gone, 4.0, find_bar))
}

pub(super) fn render_jump_pill(
    p: &ChatBodyProps<'_>,
    gone: bool,
    is_working: bool,
    live_status: Status,
) -> Div {
    let th = p.theme;
    let on_jump = p.cb.on_jump_to_latest.clone();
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
    div()
        .absolute()
        .bottom(px(12.0))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(come_and_go("chat-jump-pill-anim", gone, 6.0, pill))
}
