//! What a note is written in, beside whatever it is about: the field, the number before it, and how
//! its changes are undone. Where it is and what is around it is up to each view.

use gpui::{
    App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    ParentElement, Styled, Subscription, div, px,
};
use karas_core::system::i18n::{Lang, tr};

use super::components::{InputEvent, KarasTextInput};
use super::theme::KarasTheme;

/// What a note says that only asks for the thing to go. It is known by its words, whatever the
/// language was when it was made.
const REMOVE: (&str, &str) = ("Remove this.", "去掉这个。");

pub fn is_removal(note: &str) -> bool {
    [REMOVE.0, REMOVE.1].contains(&note.trim())
}

/// A number as the pictures have them.
pub fn disc(number: usize, colour: u32, side: f32) -> gpui::Div {
    div()
        .size(px(side))
        .flex_shrink_0()
        .rounded_full()
        .bg(gpui::rgb(colour))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(if number < 100 { side * 0.6 } else { side * 0.45 }))
        .line_height(px(side))
        .font_weight(FontWeight::BOLD)
        .text_color(gpui::white())
        .child(number.to_string())
}

pub enum NoteEvent {
    /// It says this now. Told at each change, so that nothing that closes the field loses any.
    Written(String),
    /// Backspace was pressed before anything was written: the note says that the thing should go.
    Removal(String),
    Done,
    /// Undo was asked for, and all that was typed is undone.
    NothingToUndo,
}

/// How a field is where it is used.
pub struct NoteKind {
    /// What it says while it is empty.
    pub ask: &'static str,
    /// It gets no higher than this many rows, and scrolls.
    pub rows: usize,
    /// Backspace in an empty one asks for the thing to go.
    pub can_remove: bool,
}

/// The note that is being written. The words are kept by who made it, which hears of each change.
pub struct NoteField {
    input: Entity<KarasTextInput>,
    kind: NoteKind,
    /// What the note says while it only asks for the thing to go, which the field shows as empty.
    removal: Option<String>,
    /// Not once anything was written here: then backspace may be pressed once too often.
    can_say_remove: bool,
    th: KarasTheme,
    lang: Lang,
    _heard: Subscription,
}

impl EventEmitter<NoteEvent> for NoteField {}

impl Focusable for NoteField {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl NoteField {
    pub fn new(note: &str, kind: NoteKind, th: &KarasTheme, lang: Lang, cx: &mut Context<Self>) -> Self {
        let removal = Some(note).filter(|note| kind.can_remove && is_removal(note)).map(str::to_string);
        // What is typed takes its place.
        let text = if removal.is_some() { "" } else { note };
        let input = cx.new(|cx| {
            let mut input = KarasTextInput::new(cx, kind.ask, true, true);
            input.max_visible_lines = Some(kind.rows);
            input.set_text(text, cx);
            input
        });
        let heard = cx.subscribe(&input, |this, input, event, cx| match event {
            InputEvent::Changed(_) => {
                let text = input.read(cx).text().to_string();
                this.can_say_remove = false;
                if this.removal.take().is_some() {
                    this.show(cx);
                }
                cx.emit(NoteEvent::Written(text));
            }
            InputEvent::NothingToDelete if this.can_say_remove => {
                let words = tr(this.lang, REMOVE.0, REMOVE.1).to_string();
                this.can_say_remove = false;
                this.removal = Some(words.clone());
                this.show(cx);
                cx.emit(NoteEvent::Removal(words));
            }
            InputEvent::Submitted(_) => cx.emit(NoteEvent::Done),
            InputEvent::NothingToUndo => cx.emit(NoteEvent::NothingToUndo),
            _ => {}
        });
        let can_say_remove = kind.can_remove && note.trim().is_empty();
        let mut this = Self { input, kind, removal, can_say_remove, th: *th, lang, _heard: heard };
        this.show(cx);
        this
    }

    /// To be put where it is written.
    pub fn input(&self) -> &Entity<KarasTextInput> {
        &self.input
    }

    /// Backspace asks for the thing to go, which is worth a hint.
    pub fn can_say_remove(&self) -> bool {
        self.can_say_remove
    }

    /// Something else was changed while it is written. What was typed until then is undone after that,
    /// by [`Steps`].
    pub fn forget_undo(&self, cx: &mut Context<Self>) {
        self.input.update(cx, |input, _| input.forget_undo());
    }

    pub fn apply_theme(&mut self, th: &KarasTheme, cx: &mut Context<Self>) {
        self.th = *th;
        self.show(cx);
    }

    /// The question, or that the thing should go, stands there while nothing is written.
    fn show(&mut self, cx: &mut Context<Self>) {
        let (th, removal) = (self.th, self.removal.clone());
        let ask = self.kind.ask;
        self.input.update(cx, |input, cx| {
            input.apply_theme(&th);
            if removal.is_some() {
                input.placeholder_color = th.danger;
            }
            input.placeholder = removal.map_or(ask.into(), Into::into);
            cx.notify();
        });
    }
}

/// How all notes of a place were before each change, and what was undone. What is written in one go
/// is one change.
pub struct Steps<T> {
    past: Vec<T>,
    undone: Vec<T>,
    is_writing: bool,
    /// Before that, unless the note is new: then adding it was the change.
    before: Option<T>,
}

impl<T> Default for Steps<T> {
    fn default() -> Self {
        Self { past: Vec::new(), undone: Vec::new(), is_writing: false, before: None }
    }
}

impl<T: Clone + PartialEq> Steps<T> {
    /// A note is being written from now on. There is no `before` if it was only just added.
    pub fn begin(&mut self, before: Option<T>) {
        (self.is_writing, self.before) = (true, before);
    }

    pub fn end(&mut self, now: &T) {
        self.is_writing = false;
        if let Some(before) = self.before.take().filter(|before| before != now) {
            self.remember(before);
        }
    }

    /// Something else than words was changed, maybe while these are written: what was written until
    /// then is undone after it, and what is written from now on before.
    pub fn step(&mut self, before: T, now: &T) {
        if self.is_writing {
            let written = self.before.replace(now.clone()).filter(|written| *written != before);
            if let Some(written) = written {
                self.remember(written);
            }
        }
        self.remember(before);
    }

    fn remember(&mut self, before: T) {
        self.past.push(before);
        self.undone.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn undo(&mut self, now: &T) -> Option<T> {
        let before = self.past.pop()?;
        self.undone.push(now.clone());
        Some(before)
    }

    pub fn redo(&mut self, now: &T) -> Option<T> {
        let after = self.undone.pop()?;
        self.past.push(now.clone());
        Some(after)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::TestAppContext;

    use super::*;

    /// What is heard of a field in which backspace is pressed while it is empty, and what it says then.
    fn heard(note: &str, can_remove: bool, cx: &mut TestAppContext) -> (Vec<String>, String, bool) {
        let kind = NoteKind { ask: "Ask", rows: 8, can_remove };
        let field = cx.new(|cx| NoteField::new(note, kind, &KarasTheme::graphite(), Lang::En, cx));
        let heard = Rc::new(RefCell::new(Vec::new()));
        let hears = heard.clone();
        let _hears = cx.update(|cx| {
            cx.subscribe(&field, move |_, event, _| {
                hears.borrow_mut().push(match event {
                    NoteEvent::Written(words) => format!("written {words}"),
                    NoteEvent::Removal(words) => format!("removal {words}"),
                    NoteEvent::Done | NoteEvent::NothingToUndo => "other".into(),
                });
            })
        });
        let could = field.read_with(cx, |field, _| field.can_say_remove());
        let input = field.read_with(cx, |field, _| field.input().clone());
        input.update(cx, |_, cx| cx.emit(InputEvent::NothingToDelete));
        // Another theme changes nothing about what it says.
        field.update(cx, |field, cx| field.apply_theme(&KarasTheme::ink(), cx));
        let says = input.read_with(cx, |input, _| format!("{}|{}", input.placeholder, input.text()));
        let heard = heard.borrow().clone();
        (heard, says, could)
    }

    #[gpui::test]
    fn backspace_asks_to_remove_only_where_that_means_something(cx: &mut TestAppContext) {
        let asked = vec!["removal Remove this.".to_string()];
        assert_eq!(heard("", true, cx), (asked, "Remove this.|".into(), true));
        assert_eq!(heard("", false, cx), (vec![], "Ask|".into(), false));
        assert_eq!(heard("Larger", true, cx), (vec![], "Ask|Larger".into(), false));
        // It stays what it was, or is just words.
        assert_eq!(heard("去掉这个。", true, cx), (vec![], "去掉这个。|".into(), false));
        assert_eq!(heard("去掉这个。", false, cx), (vec![], "Ask|去掉这个。".into(), false));
    }
}
