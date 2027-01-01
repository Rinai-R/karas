//! What wakes a bot, in its editor. The triggers themselves are in the settings.

use std::sync::Arc;

use gpui::{AnyElement, CursorStyle, SharedString, div, prelude::*, px};
use karas_core::system::i18n::{Lang, tr};

use crate::ui::dialog::label;
use crate::ui::mark::Key;
use crate::ui::theme::{KarasTheme, with_alpha};
use crate::ui::trigger_icon;

/// A trigger, and when it last woke the bot or what is wrong with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub state: Result<String, String>,
    pub icon: Option<String>,
}

/// `on_open` shows the settings they are in.
pub fn render_triggers(rows: &[Row], on_open: Arc<dyn Fn()>, th: KarasTheme, lang: Lang) -> AnyElement {
    let small = |text: SharedString| {
        div().truncate().text_size(px(11.5)).text_color(with_alpha(th.muted_fg, 0.9)).child(text)
    };
    let none = tr(
        lang,
        "Scripts can wake this bot once “triggers” in settings.jsonc has it.",
        "在 settings.jsonc 的 triggers 里写上它，脚本就能叫醒这个机器人。",
    );
    let line = |id: SharedString| {
        let on_open = on_open.clone();
        div()
            .key(id)
            .px(px(10.0))
            .py(px(7.0))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(th.hover))
            .on_click(move |_, _, _| on_open())
    };
    let each = rows.iter().enumerate().map(|(at, row)| {
        let (Ok(text) | Err(text)) = &row.state;
        let icon = row.icon.as_deref().map(|icon| trigger_icon::wrong(icon, lang));
        let (wrong, asks) = match icon {
            Some(Ok(wrong)) => (wrong, None),
            Some(Err(asks)) => (None, Some(div().absolute().inset_0().child(asks))),
            None => (None, None),
        };
        line(format!("trigger-{}", row.name).into())
            .when(at > 0, |d| d.border_t_1().border_color(with_alpha(th.border, 0.55)))
            .child(div().truncate().text_size(px(12.5)).text_color(th.fg).child(row.name.clone()))
            .child(small(text.clone().into()).when(row.state.is_err(), |d| d.text_color(th.danger)))
            .children(wrong.map(|wrong| {
                let id = SharedString::from(format!("trigger-wrong-{}", row.name));
                small(wrong.into()).key(id).text_color(th.danger)
            }))
            .relative()
            .children(asks)
    });
    let card = div().overflow_hidden().rounded(px(8.0)).bg(th.muted);
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(label(tr(lang, "Triggers", "触发器"), th))
        .child(match rows {
            [] => card.child(line("triggers-none".into()).child(small(none.into()).whitespace_normal())),
            _ => card.children(each),
        })
        .into_any_element()
}
