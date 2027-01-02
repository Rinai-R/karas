//! The button that copies something, and says itself whether that worked.

use std::time::Duration;

use gpui::{
    App, ClipboardItem, CursorStyle, Div, ElementId, EntityId, FontWeight, Global, GlobalElementId,
    Hsla, SharedString, Task, Window, div, prelude::*, px,
};
use karas_core::system::i18n::{Lang, tr};
use objc2_app_kit::NSPasteboard;
use objc2_foundation::NSString;

use crate::ui::components::svg_icon;
use crate::ui::mark::Key;
use crate::ui::motion::tooltip_view;
use crate::ui::sheet::GHOST_PAD;
use crate::ui::theme::{KarasTheme, with_alpha};

/// How long a button says what became of it.
const ANSWER: Duration = Duration::from_millis(1600);

const MESSAGE: &str = "msg-copy-";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copied {
    Yes,
    No,
}

impl Copied {
    fn when(it_worked: bool) -> Self {
        if it_worked { Self::Yes } else { Self::No }
    }

    pub fn look(self, th: KarasTheme, lang: Lang) -> (&'static str, &'static str, Hsla) {
        match self {
            Self::Yes => ("icons/check.svg", tr(lang, "Copied", "已复制"), th.success),
            Self::No => ("icons/x.svg", tr(lang, "Failed", "失败"), th.danger),
        }
    }

    /// For where the button has no room for the word.
    pub fn word(self, th: KarasTheme, lang: Lang) -> Div {
        let (_, word, color) = self.look(th, lang);
        div().text_size(px(10.5)).font_weight(FontWeight::MEDIUM).text_color(color).child(word)
    }
}

/// The button that was pressed last. What others copied isn't on the clipboard anymore. It is kept
/// apart from the elements, which are gone once they are scrolled away.
#[derive(Default)]
struct Last(Option<Pressed>);

struct Pressed {
    /// With all it is in, as a side chat may show what the conversation does.
    button: GlobalElementId,
    view: EntityId,
    copied: Copied,
    _end: Task<()>,
}

impl Global for Last {}

fn last(cx: &App) -> Option<&Pressed> {
    cx.try_global::<Last>()?.0.as_ref()
}

/// The message in the conversation that was copied last, while its button says so.
pub fn copied_message(cx: &App) -> Option<(&str, Copied)> {
    let last = last(cx)?;
    let ElementId::Name(name) = last.button.last()? else { return None };
    Some((name.strip_prefix(MESSAGE)?, last.copied))
}

fn copy(text: &SharedString, button: GlobalElementId, view: EntityId, cx: &mut App) {
    let copied = write_text(text, cx);
    let end = cx.spawn(async move |cx| {
        cx.background_executor().timer(ANSWER).await;
        cx.update(|cx| {
            cx.default_global::<Last>().0 = None;
            cx.notify(view);
        });
    });
    let pressed = Pressed { button, view, copied, _end: end };
    if let Some(before) = cx.default_global::<Last>().0.replace(pressed) {
        cx.notify(before.view);
    }
    cx.notify(view);
}

/// Whether the clipboard took it, which GPUI doesn't tell.
#[cfg(not(test))]
pub fn write_text(text: &str, cx: &App) -> Copied {
    let board = NSPasteboard::generalPasteboard();
    let before = board.changeCount();
    cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
    Copied::when(has_new_text(&board, before))
}

/// Tests have a clipboard of their own.
#[cfg(test)]
pub fn write_text(text: &str, cx: &App) -> Copied {
    if !IS_STUCK.get() {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
    }
    Copied::when(cx.read_from_clipboard().and_then(|item| item.text()).as_deref() == Some(text))
}

/// Whether text was put there since it was changed `before` times. What it says isn't read: macOS
/// would ask the user whether Karas may.
fn has_new_text(board: &NSPasteboard, before: isize) -> bool {
    let text = NSString::from_str("public.utf8-plain-text");
    board.changeCount() != before && board.types().is_some_and(|types| types.containsObject(&text))
}

#[cfg(test)]
thread_local! {
    /// Whether the clipboard takes nothing.
    pub static IS_STUCK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

enum Look {
    /// In the line above a block.
    Head,
    /// On a page of its own, with this label.
    Ghost(&'static str),
    /// In the actions of a message, which show the word.
    Icon,
}

#[derive(IntoElement)]
pub struct CopyButton {
    id: SharedString,
    text: SharedString,
    look: Look,
    th: KarasTheme,
    lang: Lang,
}

impl CopyButton {
    pub fn new(
        id: impl Into<SharedString>,
        text: impl Into<SharedString>,
        th: KarasTheme,
        lang: Lang,
    ) -> Self {
        Self { id: id.into(), text: text.into(), look: Look::Head, th, lang }
    }

    pub fn of_message(id: &str, text: &str, th: KarasTheme, lang: Lang) -> Self {
        let button = Self::new(format!("{MESSAGE}{id}"), text.to_string(), th, lang);
        Self { look: Look::Icon, ..button }
    }

    pub fn ghost(self, label: &'static str) -> Self {
        Self { look: Look::Ghost(label), ..self }
    }
}

impl RenderOnce for CopyButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, text, look, th, lang } = self;
        let view = window.current_view();
        let button = window.with_global_id(id.clone().into(), |id, _| id.clone());
        let copied = last(cx).filter(|last| last.button == button).map(|last| last.copied);

        let label = match look {
            Look::Ghost(label) => label,
            _ => tr(lang, "Copy", "复制"),
        };
        let (icon, word, color) = match copied {
            Some(copied) => copied.look(th, lang),
            None => ("icons/copy.svg", label, th.muted_fg),
        };
        let line = |word| {
            let icon = svg_icon(icon, 11.0, color);
            div().flex().items_center().gap(px(4.0)).whitespace_nowrap().child(icon).child(word)
        };
        // All it may say, so that it is as wide whatever it says.
        let words = [label, Copied::Yes.look(th, lang).1, Copied::No.look(th, lang).1];
        let room = words.map(|word| line(word).h_0().invisible());
        let words = || div().flex().flex_col().items_center().child(line(word)).children(room);

        let over = if copied.is_some() { color } else { th.fg };
        let is_icon = matches!(look, Look::Icon);
        let base = match look {
            Look::Head => div()
                .key(id)
                .flex_shrink_0()
                .px(px(7.0))
                .py(px(2.0))
                .rounded(px(5.0))
                .text_size(px(11.0))
                .child(words()),
            Look::Ghost(_) => div()
                .key(id)
                .h(px(26.0))
                .px(px(GHOST_PAD))
                .flex()
                .items_center()
                .rounded(px(6.0))
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .child(words()),
            Look::Icon => div()
                .key(id)
                .px(px(4.0))
                .py(px(1.5))
                .rounded(px(5.0))
                .tooltip(tooltip_view(tr(lang, "Copy message", "复制消息"), None, th))
                .child(svg_icon(icon, 11.5, color)),
        };
        base.cursor(CursorStyle::PointingHand)
            .text_color(color)
            // The theme's own colour for this is that of the line above a block.
            .hover(move |s| s.bg(with_alpha(th.fg, 0.09)).text_color(over))
            .active(move |s| s.bg(with_alpha(th.fg, 0.18)))
            .on_click(move |_, _, cx| {
                // A click on the line of a message unfolds it.
                if is_icon {
                    cx.stop_propagation();
                }
                copy(&text, button.clone(), view, cx);
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pasteboard_has_new_text_only_once_it_took_some() {
        // Not the one the user copies to.
        let board = NSPasteboard::pasteboardWithUniqueName();
        let before = board.changeCount();
        assert!(!has_new_text(&board, before));
        board.clearContents();
        assert!(!has_new_text(&board, before), "it was only emptied");
        let text = NSString::from_str("public.utf8-plain-text");
        assert!(board.setString_forType(&NSString::from_str("a"), &text));
        assert!(has_new_text(&board, before));
        assert!(!has_new_text(&board, board.changeCount()), "that was there before");
        // SAFETY: It takes nothing and returns nothing, and the board isn't used afterwards.
        let () = unsafe { objc2::msg_send![&board, releaseGlobally] };
    }
}
