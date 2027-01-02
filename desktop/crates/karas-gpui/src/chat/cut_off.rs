//! What a conversation says while its computer can't be reached.

use std::sync::Arc;

use chrono::Utc;
use gpui::{CursorStyle, Div, div, prelude::*, px};
use karas_core::herdr::HerdrPane;
use karas_core::system::i18n::{Lang, tr};
use karas_core::work::Why;

use crate::sidebar::panes::ago;
use crate::ui::components::svg_icon;
use crate::ui::mark::Key;
use crate::ui::theme::{KarasTheme, with_alpha};

/// `None` if it can be reached. `on_act` does what its button says, unless it is `dialing` already.
/// Where it goes through the Karas there, that is called again without being told to.
pub fn cut_off_line(
    pane: &HerdrPane,
    dialing: bool,
    th: KarasTheme,
    lang: Lang,
    on_act: Arc<dyn Fn() + 'static>,
) -> Option<Div> {
    let (off, name) = (pane.cut_off.as_ref()?, pane.machine()?);
    let (said, action) = match &off.why {
        Why::NeedsLogin if pane.far => (
            match lang {
                Lang::Zh => format!("{name} 的配对已失效"),
                Lang::En => format!("The pairing with {name} expired"),
            },
            "",
        ),
        Why::NeedsLogin => (
            match lang {
                Lang::Zh => format!("{name} 要重新登录。"),
                Lang::En => format!("{name} wants you to log in again."),
            },
            tr(lang, "Log in", "登录"),
        ),
        Why::NeedsUpdate => (
            match lang {
                Lang::Zh => format!("{name} 上的 herdr-core 要更新，才能和这台电脑连接。"),
                Lang::En => format!("The herdr-core on {name} has to be updated before it can connect."),
            },
            tr(lang, "Update", "更新"),
        ),
        Why::Lost(why) => {
            let why = if pane.far { "" } else { why.trim().trim_end_matches('.') };
            let said = match (ago(off.since_ms, Utc::now().timestamp_millis(), lang), lang) {
                (Some(ago), Lang::Zh) => format!("{ago}前和 {name} 断开了"),
                (None, Lang::Zh) => format!("刚刚和 {name} 断开了"),
                (Some(ago), Lang::En) => format!("Cut off from {name} {ago} ago"),
                (None, Lang::En) => format!("Just cut off from {name}"),
            };
            let (colon, dot) = (tr(lang, ": ", "："), tr(lang, ". ", "。"));
            let why = if why.is_empty() { String::new() } else { format!("{colon}{why}") };
            (format!("{said}{why}{dot}"), tr(lang, "Connect now", "现在重连"))
        }
    };
    let goes_on = match off.why {
        Why::NeedsLogin if pane.far => "",
        _ => tr(
            lang,
            "What runs there may go on, and shows here once it is back.",
            "那边的会话可能还在继续，连上后会接着显示。",
        ),
    };
    let gap = if matches!(off.why, Why::Lost(_)) || lang == Lang::Zh { "" } else { " " };
    let button = div()
        .key("cut-off-act")
        .flex_shrink_0()
        .px(px(10.0))
        .py(px(3.0))
        .rounded(px(7.0))
        .text_size(px(12.0))
        .text_color(th.fg_secondary)
        .bg(with_alpha(th.fg, 0.07))
        .map(|d| match dialing {
            true => d.opacity(0.6).child(tr(lang, "Connecting…", "正在连接…")),
            false => d
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(with_alpha(th.fg, 0.13)))
                .active(|s| s.opacity(0.74))
                .on_click(move |_, _, _| on_act())
                .child(action),
        });
    let line = div()
        .key("cut-off")
        .w_full()
        .px(px(12.0))
        .py(px(6.0))
        .rounded(px(10.0))
        .bg(with_alpha(th.fg, 0.04))
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(svg_icon("icons/signal.svg", 13.0, th.muted_fg))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.5))
                .text_color(th.muted_fg)
                .child(format!("{said}{gap}{goes_on}")),
        )
        .when(!pane.far, |d| d.child(button));
    Some(div().w_full().pb(px(6.0)).child(line))
}
