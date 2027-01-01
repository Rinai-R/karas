//! The row of a topic.

use gpui::{AnyElement, CursorStyle, FontWeight, SharedString, div, hsla, prelude::*, px};
use karas_core::bots::topic::Topic;
use karas_core::herdr::HerdrPane;
use karas_core::system::i18n::{Lang, tr};
use crate::sidebar::pane_row::PANE_ROW_H;
use crate::sidebar::panes::{pane_is_working, pane_needs_attention};
use crate::sidebar::topic_view::{OnTopic, TopicAction};
use crate::ui::components::{status_dot, svg_icon};
use crate::ui::mark::Key;
use crate::ui::motion::{HoverFade, tooltip_view};
use crate::ui::status::{Status, status_mark};
use crate::ui::theme::{KarasTheme, with_alpha};

/// A topic among the sessions of the bot that leads it. `panes` are its members' sessions.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_topic_row(
    topic: &Topic,
    panes: &[&HerdrPane],
    active: bool,
    unread: bool,
    has_draft: bool,
    indented: bool,
    anchor: Option<AnyElement>,
    lang: Lang,
    th: KarasTheme,
    on_open: OnTopic,
) -> AnyElement {
    let id = topic.id.clone();
    let mark = |status| {
        status_mark(format!("sb-topic-at-{}", topic.id), status, 14.0, th).into_any_element()
    };
    let status: Option<(&'static str, AnyElement)> = if panes.iter().any(|p| pane_needs_attention(p)) {
        Some((tr(lang, "Needs you", "待处理"), mark(Status::Ask)))
    } else if panes.iter().any(|p| pane_is_working(p)) {
        Some((tr(lang, "Working", "运行中"), mark(Status::Work)))
    } else if unread {
        Some((tr(lang, "New posts", "有新消息"), status_dot(th.primary, 6.0).into_any_element()))
    } else {
        None
    };
    div()
        .key(SharedString::from(format!("sb-topic-{}", topic.id)))
        .ml(px(if indented { 22.0 } else { 8.0 }))
        .mr(px(8.0))
        .h(px(PANE_ROW_H))
        .px(px(8.0))
        .rounded(px(8.0))
        .relative()
        .flex()
        .items_center()
        .gap(px(8.0))
        .cursor(CursorStyle::PointingHand)
        .bg(if active && anchor.is_none() { th.selected } else { hsla(0.0, 0.0, 0.0, 0.0) })
        .when(!active, |d| {
            d.child(HoverFade::new(
                SharedString::from(format!("sb-topic-hover-{}", topic.id)),
                th.hover,
                8.0,
            ))
        })
        .children(anchor)
        .active(|s| s.opacity(0.74))
        .on_click(move |_, _, _| on_open(TopicAction::Open(id.clone())))
        .child(div().w(px(20.0)).flex_shrink_0().flex().justify_center().child(svg_icon(
            "icons/message-square.svg",
            14.0,
            if active { th.fg } else { with_alpha(th.muted_fg, 0.78) },
        )))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(13.5))
                .font_weight(if active || unread { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                .text_color(if active || unread { th.fg } else { with_alpha(th.fg, 0.80) })
                .child(topic.title.clone()),
        )
        .when(has_draft, |d| {
            d.child(svg_icon("icons/pencil.svg", 11.0, with_alpha(th.muted_fg, 0.7)))
        })
        .when_some(status, |d, (label, mark)| {
            d.child(
                div()
                    .key(SharedString::from(format!("sb-topic-status-{}", topic.id)))
                    .size(px(14.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .tooltip(tooltip_view(label, None, th))
                    .child(mark),
            )
        })
        .into_any_element()
}
