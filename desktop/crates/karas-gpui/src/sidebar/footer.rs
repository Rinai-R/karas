//! The line at the end of the sidebar: the settings, and what the core or an update has to say.

use std::sync::Arc;

use gpui::{AnyElement, CursorStyle, Div, SharedString, div, prelude::*, px};
use karas_core::system::i18n::{Lang, tr};
use crate::app::core_host::CoreNotice;
use crate::app::updates::Update;
use crate::command::Command;
use crate::sidebar::SidebarCallbacks;
use crate::sidebar::section::sidebar_icon_btn;
use crate::ui::components::svg_icon;
use crate::ui::mark::Key;
use crate::ui::motion::{detail_tooltip_view, tooltip_view};
use crate::ui::status::{Status, status_mark};
use crate::ui::theme::{KarasTheme, with_alpha};

pub(super) fn render_footer(
    core: Option<CoreNotice>,
    update: Option<&Update>,
    cb: &SidebarCallbacks,
    lang: Lang,
    th: KarasTheme,
) -> Div {
    let on_settings = cb.on_open_settings.clone();
    let notice = |key: &str, mark: AnyElement, text: SharedString, detail: String| {
        div()
            .key(SharedString::from(key.to_string()))
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_size(px(11.0))
            .text_color(with_alpha(th.muted_fg, 0.8))
            .when(!detail.is_empty(), |d| {
                d.tooltip(detail_tooltip_view(text.clone(), Some(detail.into()), th))
            })
            .child(mark)
            .child(div().min_w_0().truncate().child(text))
    };
    let notice_action = |key: &'static str, label: &'static str, act: Arc<dyn Fn()>| {
        div()
            .key(key)
            .flex_shrink_0()
            .px(px(7.0))
            .py(px(2.0))
            .rounded(px(5.0))
            .bg(th.muted)
            .text_color(th.fg)
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(th.hover))
            .on_click(move |_, _, _| act())
            .child(label)
    };
    let footer_notice = match (core, update) {
        (Some(core), _) => {
            let status = if core.busy { Status::Start } else { Status::Ask };
            let mark = status_mark("sb-core-at", status, 14.0, th).into_any_element();
            let act = cb.on_core_action.clone();
            let action = core.action.map(|job| notice_action("sb-core-action", job.label(lang), act));
            Some(notice("sb-core", mark, core.text.into(), core.detail).children(action))
        }
        (None, Some(update)) => {
            let mark = svg_icon("icons/sparkles.svg", 11.0, th.muted_fg).into_any_element();
            let act = cb.on_update.clone();
            let action = update.action(lang).map(|label| notice_action("sb-update-action", label, act));
            let text = update.text(lang).unwrap_or_default();
            Some(notice("sb-update", mark, text.into(), String::new()).children(action))
        }
        (None, None) => None,
    };
    div()
        .h(px(40.0))
        .pl(px(9.25))
        .pr(px(14.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            sidebar_icon_btn("sb-settings-btn", "icons/settings.svg", false, th)
                .tooltip(tooltip_view(tr(lang, "Settings", "设置"), Some(Command::Settings.shortcut()), th))
                .on_click(move |_, _, _| on_settings()),
        )
        .children(footer_notice)
}
