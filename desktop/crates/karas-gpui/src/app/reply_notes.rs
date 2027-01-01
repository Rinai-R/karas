//! Notes on parts of what the agent of the open session said. They belong to what is in the composer
//! and go with it.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use gpui::{AppContext as _, Context, Entity, Focusable, Subscription, Window};
use karas_core::review::passage::{Answer, Passage};
use karas_core::review::review_drafts::{PassageNote, count_marks};
use karas_core::system::i18n::tr;
use karas_core::transcript::ChatItemKind;

use super::KarasApp;
use super::reviews::short_id;
use crate::chat::notes_view::{OnNotes, PassageAct};
use crate::chat::reply_notes_view::{ReplyNote, ReplyNotes};
use crate::content::chat_selection::{clear_selection, selected_ends};
use crate::content::markdown::{answer_of, text_number};
use crate::ui::note_field::{NoteEvent, NoteField, NoteKind};

/// The note that is being written.
pub(super) struct Writing {
    pub id: String,
    pub field: Entity<NoteField>,
    _heard: Subscription,
}

/// Where a passage was found, which holds for as long as the answer is this one.
pub(super) type Found = (Arc<Answer>, Vec<(usize, Range<usize>)>);

impl KarasApp {
    /// Where what an answer names is, as it is drawn.
    fn answer_folder(&self) -> String {
        let pane = self.active_pane().map(|pane| pane.cwd.as_str()).filter(|cwd| !cwd.is_empty());
        pane.unwrap_or(&self.feed.snapshot.settings.cwd).to_string()
    }

    fn answer_in(&self, message: &str, folder: &str) -> Option<Arc<Answer>> {
        let item = self.feed.snapshot.items.iter().find(|item| item.id == message)?;
        let ChatItemKind::Assistant { text } = &item.kind else { return None };
        Some(answer_of(text, folder, self.theme))
    }

    /// What is selected, if that is a part of a single answer a note can be on.
    fn selected_passage(&self) -> Option<(String, Passage)> {
        let can_write = self.active_pane().is_some_and(|pane| pane.has_agent() && pane.ended.is_none());
        if self.topics.is_shown() || !can_write {
            return None;
        }
        let [(first, from), (last, to)] = selected_ends()?;
        let answers = self.feed.snapshot.items.iter().filter(|item| matches!(item.kind, ChatItemKind::Assistant { .. }));
        let (id, first, last) = answers.into_iter().find_map(|item| {
            Some((&item.id, text_number(&first, &item.id)?, text_number(&last, &item.id)?))
        })?;
        let passage = self.answer_in(id, &self.answer_folder())?.pick((first, from), (last, to))?;
        Some((id.clone(), passage))
    }

    /// Begins a note on what is selected, or goes on with the one that is on the same.
    pub(super) fn note_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((message, passage)) = self.selected_passage() else {
            let none = tr(self.lang, "Select a part of one reply to write a note on it", "先在一条回复里选中一段，再写批注");
            return self.flash_banner(none.to_string(), cx);
        };
        clear_selection();
        let same = self.notes.passages.iter().find(|note| note.message == message && note.passage == passage);
        let id = same.map(|note| note.id.clone()).unwrap_or_else(|| {
            let id = short_id();
            self.notes.passages.push(PassageNote { id: id.clone(), message, passage, text: String::new() });
            id
        });
        self.write_note(id, window, cx);
    }

    pub(super) fn act_on_passage(&mut self, act: PassageAct, window: &mut Window, cx: &mut Context<Self>) {
        match act {
            PassageAct::Edit(id) => self.write_note(id, window, cx),
            PassageAct::Remove(id) => {
                let is_it = |note: &PassageNote| note.id == id;
                let was_written = self.notes.writing.take_if(|writing| writing.id == id).is_some();
                if let Some(at) = self.notes.passages.iter().position(is_it) {
                    let note = self.notes.passages.remove(at);
                    // There is nothing to have back of one without words.
                    if !note.text.trim().is_empty() {
                        self.note_removed(at, note, cx);
                    }
                }
                if was_written {
                    self.focus_composer(window, cx);
                }
                cx.notify();
            }
        }
    }

    fn focus_composer(&self, window: &mut Window, cx: &mut Context<Self>) {
        let composer = self.composer_input.read(cx).focus_handle(cx);
        window.focus(&composer, cx);
    }

    fn write_note(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.notes.writing.as_ref().is_some_and(|writing| writing.id == id) {
            return;
        }
        self.close_note(cx);
        let Some(note) = self.notes.passages.iter().find(|note| note.id == id) else { return };
        let ask = tr(self.lang, "What about this part?", "对这一段想说什么？");
        let kind = NoteKind { ask, rows: 8, can_remove: false };
        let (th, lang, words) = (self.theme, self.lang, note.text.clone());
        let field = cx.new(|cx| NoteField::new(&words, kind, &th, lang, cx));
        let heard = cx.subscribe_in(&field, window, |app, _, event, window, cx| match event {
            NoteEvent::Written(words) => {
                let Some(id) = app.notes.writing.as_ref().map(|writing| &writing.id) else { return };
                if let Some(note) = app.notes.passages.iter_mut().find(|note| note.id == *id) {
                    note.text = words.clone();
                }
                cx.notify();
            }
            NoteEvent::Done => {
                app.close_note(cx);
                app.focus_composer(window, cx);
            }
            NoteEvent::Removal(_) | NoteEvent::NothingToUndo => {}
        });
        let focus = field.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.notes.writing = Some(Writing { id, field, _heard: heard });
        cx.notify();
    }

    /// Ends writing a note, if one is written. What it says stays, and one that says nothing goes.
    pub(super) fn close_note(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(Writing { id, .. }) = self.notes.writing.take() else { return false };
        self.notes.passages.retain(|note| note.id != id || !note.text.trim().is_empty());
        cx.notify();
        true
    }

    /// The notes of the composer, each where it is now.
    pub(super) fn reply_notes(&self, on: OnNotes, cx: &Context<Self>) -> ReplyNotes {
        let mut by_message: HashMap<String, Vec<ReplyNote>> = HashMap::new();
        let first = self.notes.first_passage();
        let folder = if self.notes.passages.is_empty() { String::new() } else { self.answer_folder() };
        let mut answers: HashMap<&str, Option<Arc<Answer>>> = HashMap::new();
        for (at, note) in self.notes.passages.iter().enumerate() {
            let answer = answers.entry(&note.message).or_insert_with(|| self.answer_in(&note.message, &folder));
            let Some(answer) = answer else { continue };
            let field = self.notes.writing.as_ref().filter(|writing| writing.id == note.id);
            by_message.entry(note.message.clone()).or_default().push(ReplyNote {
                note: note.clone(),
                number: first + at,
                parts: self.notes.parts_of(note, answer),
                field: field.map(|writing| writing.field.read(cx).input().clone()),
            });
        }
        ReplyNotes { by_message, on, th: self.theme, lang: self.lang }
    }
}

impl super::picture_notes::Notes {
    /// The number of the first note on a reply. Those on pictures come before, unless they are only
    /// changed, which is a message of its own.
    pub fn first_passage(&self) -> usize {
        1 + if self.follows.is_some() { 0 } else { count_marks(&self.here) }
    }

    fn parts_of(&self, note: &PassageNote, answer: &Arc<Answer>) -> Vec<(usize, Range<usize>)> {
        let mut found = self.found.borrow_mut();
        if let Some((known, parts)) = found.get(&note.id)
            && Arc::ptr_eq(known, answer)
        {
            return parts.clone();
        }
        let parts = note.passage.find(answer).map(|range| answer.parts(&range)).unwrap_or_default();
        found.insert(note.id.clone(), (answer.clone(), parts.clone()));
        parts
    }
}
