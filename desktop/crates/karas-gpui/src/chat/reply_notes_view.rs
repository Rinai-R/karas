//! Notes on what an agent said, below the part each is on.

use std::collections::HashMap;
use std::ops::Range;

use gpui::{ScrollHandle, AnyElement, CursorStyle, Entity, MouseButton, SharedString, div, prelude::*, px};
use karas_core::review::review_drafts::PassageNote;
use karas_core::system::i18n::{Lang, tr};

use crate::chat::column::NoteCells;
use crate::chat::notes_view::{NotesAct, OnNotes, PassageAct};
use crate::content::chat_selection::OnLook;
use crate::content::markdown::{AnswerNote, AnswerNotes};
use crate::picture::notes::PICKED;
use crate::ui::components::{KarasTextInput, svg_icon};
use crate::ui::mark::Key;
use crate::ui::motion::{Reveal, tooltip_view};
use crate::ui::note_field::disc;
use crate::ui::theme::{KarasTheme, with_alpha};

pub struct ReplyNote {
    pub note: PassageNote,
    pub number: usize,
    /// Where it is in its message, empty if that is gone.
    pub parts: Vec<(usize, Range<usize>)>,
    /// Not in its first frame, and not once it was removed.
    pub is_open: bool,
    pub is_gone: bool,
    /// While it is written.
    pub field: Option<Entity<KarasTextInput>>,
}

/// A part of a message that the user goes to.
pub struct Look {
    pub message: String,
    pub parts: Vec<(usize, Range<usize>)>,
    pub on_look: OnLook,
}

/// Those that go with the next message, by the message they are on.
pub struct ReplyNotes {
    pub by_message: HashMap<String, Vec<ReplyNote>>,
    /// Those whose message isn't there any more.
    pub lost: Vec<ReplyNote>,
    /// The numbers of all that say something, with what that is.
    pub numbers: Vec<(usize, PassageNote)>,
    pub look: Option<Look>,
    pub cells: NoteCells,
    /// Of the conversation.
    pub scroll: ScrollHandle,
    pub on: OnNotes,
    pub th: KarasTheme,
    pub lang: Lang,
}

impl ReplyNotes {
    pub fn of(&self, message: &str) -> Option<AnswerNotes<'_>> {
        let notes = self.by_message.get(message).map_or(&[][..], Vec::as_slice);
        let look = self.look.as_ref().filter(|look| look.message == message);
        if notes.is_empty() && look.is_none() {
            return None;
        }
        let places = notes.iter().map(|one| AnswerNote {
            number: Some(one.number),
            is_lit: one.field.is_some(),
            is_gone: one.is_gone,
            parts: one.parts.clone(),
        });
        let looked_at = look.map(|look| AnswerNote { number: None, is_lit: true, is_gone: false, parts: look.parts.clone() });
        let places = places.chain(looked_at).collect();
        Some(AnswerNotes::new(places, Box::new(|at| self.cell(&notes[at])), look.map(|look| look.on_look.clone())))
    }

    fn cell(&self, one: &ReplyNote) -> AnyElement {
        let id = &one.note.id;
        if one.is_open && one.field.is_none() && let Some(high) = self.cells.is_far(id, &self.scroll) {
            return self.cells.mark(id, div().h(high).flex_shrink_0().into_any_element());
        }
        let content = div().w_full().pt(px(8.0)).child(self.view(one));
        let cell = Reveal::new(SharedString::from(format!("reply-note-cell-{id}")), one.is_open, Some(content.into_any_element()));
        self.cells.mark(id, div().w_full().flex_shrink_0().child(cell.quick()).into_any_element())
    }

    /// Those that have no place in the conversation, for above the composer.
    pub fn lost(&self) -> Option<AnyElement> {
        let all = || self.lost.iter().map(|one| self.view(one));
        let list = || div().key("composer-lost-notes").max_h(px(200.0)).overflow_y_scroll();
        (!self.lost.is_empty()).then(|| {
            list().px(px(14.0)).pt(px(10.0)).flex().flex_col().gap(px(6.0)).children(all()).into_any_element()
        })
    }

    fn view(&self, one: &ReplyNote) -> AnyElement {
        let ReplyNote { note, number, parts, field, .. } = one;
        let (th, lang) = (self.th, self.lang);
        let act = |act: fn(String) -> PassageAct| {
            let (on, id) = (self.on.clone(), note.id.clone());
            move |_: &gpui::ClickEvent, _: &mut gpui::Window, _: &mut gpui::App| on(NotesAct::Passage(act(id.clone())))
        };
        let words = match field {
            Some(input) => div().child(input.clone()),
            None => div().child(note.text.trim().to_string()),
        };
        let gone = parts.is_empty().then(|| {
            let was: String = note.passage.text.split_whitespace().collect::<Vec<_>>().join(" ");
            let told = tr(
                lang,
                "This part of the reply is gone. It is sent as it was:",
                "回复里找不到这一段了，会带着当时的原文发出：",
            );
            let line = div().text_size(px(12.0)).text_color(th.warning).line_clamp(2);
            line.child(format!("{told} {was}"))
        });
        let remove = div()
            .key(SharedString::from(format!("reply-note-remove-{}", note.id)))
            .size(px(20.0))
            .flex_shrink_0()
            .rounded(px(5.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(th.hover))
            .tooltip(tooltip_view(tr(lang, "Delete", "删除"), None, th))
            .on_click(act(PassageAct::Remove))
            .child(svg_icon("icons/x.svg", 11.5, th.muted_fg));
        let words = div()
            .key(SharedString::from(format!("reply-note-words-{}", note.id)))
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .when(field.is_none(), |d| {
                d.cursor(CursorStyle::PointingHand)
                    .tooltip(tooltip_view(tr(lang, "Click to change it", "点击修改"), None, th))
                    .on_click(act(PassageAct::Edit))
            })
            .child(words)
            .children(gone);
        div()
            .key(SharedString::from(format!("reply-note-{}", note.id)))
            .w_full()
            .min_w_0()
            .pl(px(11.0))
            .pr(px(6.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(if field.is_some() { with_alpha(th.primary, 0.6) } else { th.border })
            .bg(th.card)
            .flex()
            .items_start()
            .gap(px(9.0))
            .font_family(th.fonts.ui)
            .text_size(px(13.0))
            .line_height(px(20.0))
            .text_color(th.fg)
            .cursor(CursorStyle::Arrow)
            // The answer goes on underneath as something that can be selected.
            .block_mouse_except_scroll()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().pt(px(2.0)).child(disc(*number, PICKED, 16.0)))
            .child(words)
            .child(remove)
            .into_any_element()
    }
}
