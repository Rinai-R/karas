//! What a conversation says while its computer can't be reached.

use std::sync::Arc;

use chrono::Utc;
use gpui::{CursorStyle, Div, div, prelude::*, px};
use karas_core::herdr::HerdrPane;
use karas_core::system::i18n::{Lang, tr};
use karas_core::work::{Off, Why};

use crate::sidebar::panes::ago;
use crate::ui::components::svg_icon;
use crate::ui::mark::Key;
use crate::ui::motion::tooltip_view;
use crate::ui::theme::{KarasTheme, with_alpha};

/// What is said of a computer that can't be reached, and all there is to know of why. `far`: it is
/// reached through the Karas there.
pub fn cut_off_text(name: &str, off: &Off, far: bool, now_ms: i64, lang: Lang) -> (String, String) {
    let why = match &off.why {
        Why::NeedsLogin if far => {
            return (format!("{name} {}", tr(lang, "needs pairing again", "配对已失效")), String::new());
        }
        Why::NeedsLogin => return (format!("{name} {}", tr(lang, "needs login", "需要登录")), String::new()),
        Why::NeedsUpdate => {
            return (format!("{name} {}", tr(lang, "needs an update", "需要更新")), "herdr-core".into());
        }
        // What its line says there is for the log.
        Why::Lost(_) if far => "",
        Why::Lost(why) => why.trim(),
    };
    let said = match (ago(off.since_ms, now_ms, lang), lang) {
        (Some(ago), Lang::Zh) => format!("{name} 已断开 {ago}"),
        (None, Lang::Zh) => format!("{name} 刚刚断开"),
        (Some(ago), Lang::En) => format!("{name} disconnected {ago} ago"),
        (None, Lang::En) => format!("{name} just disconnected"),
    };
    // What was tried comes first, and what went wrong last.
    let last = why.rsplit(": ").next().unwrap_or_default().trim_end_matches('.');
    let said = if last.is_empty() { said } else { format!("{said} · {last}") };
    (said, why.to_string())
}

/// `None` if it can be reached. `on_act` does what its button says, unless it is `dialing` already.
pub fn cut_off_line(
    pane: &HerdrPane,
    dialing: bool,
    th: KarasTheme,
    lang: Lang,
    on_act: Arc<dyn Fn() + 'static>,
) -> Option<Div> {
    let (off, name) = (pane.cut_off.as_ref()?, pane.machine()?);
    let (said, why) = cut_off_text(name, off, pane.far, Utc::now().timestamp_millis(), lang);
    let action = match off.why {
        // Pairing it again is done on the page for it.
        Why::NeedsLogin if pane.far => "",
        Why::NeedsLogin => tr(lang, "Log in", "登录"),
        Why::NeedsUpdate => tr(lang, "Update", "更新"),
        Why::Lost(_) => tr(lang, "Reconnect", "重连"),
    };
    let button = div()
        .key("cut-off-act")
        .flex_shrink_0()
        .px(px(10.0))
        .py(px(3.0))
        .rounded(px(7.0))
        .text_size(px(12.0))
        .text_color(th.fg)
        .map(|d| match dialing {
            true => d.opacity(0.6).child(tr(lang, "Connecting…", "连接中…")),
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
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(7.0))
        .bg(with_alpha(th.danger, 0.14))
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(svg_icon("icons/shield-alert.svg", 13.0, th.danger))
        .child(
            div()
                .key("cut-off-text")
                .flex_1()
                .min_w_0()
                .text_size(px(11.5))
                .text_color(th.fg)
                .truncate()
                .when(!why.is_empty(), |d| d.tooltip(tooltip_view(why, None, th)))
                .child(said),
        )
        .when(!action.is_empty(), |d| d.child(button));
    Some(div().w_full().pb(px(6.0)).child(line))
}
