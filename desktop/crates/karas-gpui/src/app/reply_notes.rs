//! Notes on parts of what the agent of the open session said. They belong to what is in the composer
//! and go with it.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{AppContext as _, Context, Entity, Focusable, Pixels, Subscription, Task, Window, point, px};
use karas_core::review::passage::{Answer, Passage};
use karas_core::review::review_drafts::{PassageNote, count_marks};
use karas_core::system::i18n::tr;
use karas_core::transcript::ChatItemKind;

use super::{KarasApp, defer_app};
use super::reviews::short_id;
use crate::chat::notes_view::{OnNotes, PassageAct};
use crate::chat::reply_notes_view::{Look, ReplyNote, ReplyNotes};
use crate::content::chat_selection::{clear_selection, selected_ends};
use crate::content::markdown::{answer_of, text_number};
use crate::ui::motion::FOLD;
use crate::ui::note_field::{NoteEvent, NoteField, NoteKind};

/// The note that is being written.
pub(super) struct Writing {
    pub id: String,
    pub field: Entity<NoteField>,
    _heard: Subscription,
}

/// The part of a reply that the user goes to, which is marked for a moment.
pub(super) struct Looking {
    note: PassageNote,
    is_there: bool,
    _ends: Task<()>,
}

/// How long it is marked, and how long what is earlier in the conversation may take to be read.
const MARKED: Duration = Duration::from_millis(2200);
const READ_WITHIN: Duration = Duration::from_secs(5);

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
    pub(super) fn selected_passage(&self) -> Option<(String, Passage)> {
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
            self.notes.fresh.borrow_mut().insert(id.clone());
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
                    self.fold_away(at, self.notes.first_passage() + at, note.clone(), cx);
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
            PassageAct::Show(id) => {
                if let Some(note) = self.notes.passages.iter().find(|note| note.id == id).cloned() {
                    self.look_at(note, cx);
                }
            }
            PassageAct::GoTo { review, at } => {
                match self.notes.sent_passages.get(&review).and_then(|sent| sent.get(at)).cloned() {
                    Some(note) => self.look_at(note, cx),
                    None => self.say_passage_is_gone(cx),
                }
            }
        }
    }

    /// What was just removed still shows while it folds.
    pub(super) fn fold_away(&mut self, at: usize, number: usize, note: PassageNote, cx: &Context<Self>) {
        let id = note.id.clone();
        let ends = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FOLD).await;
            let _ = this.update(cx, |app, cx| {
                app.notes.going.retain(|(_, _, note, _)| note.id != id);
                cx.notify();
            });
        });
        self.notes.going.push((at, number, note, ends));
    }

    fn say_passage_is_gone(&mut self, cx: &mut Context<Self>) {
        let gone = tr(self.lang, "This part of the reply can't be found anymore", "找不到回复里的这一段了");
        self.flash_banner(gone.to_string(), cx);
    }

    fn end_look(after: Duration, cx: &Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let _ = this.update(cx, |app, cx| {
                if app.notes.look.take().is_some_and(|look| !look.is_there) {
                    app.say_passage_is_gone(cx);
                }
                cx.notify();
            });
        })
    }

    /// Goes to what a note is on, for which earlier messages may have to be read first.
    fn look_at(&mut self, note: PassageNote, cx: &mut Context<Self>) {
        let items = &self.feed.snapshot.items;
        let from_end = items.iter().rev().position(|item| item.id == note.message);
        let is_gone = from_end.is_some()
            && self.answer_in(&note.message, &self.answer_folder()).is_none_or(|answer| note.passage.find(&answer).is_none());
        if is_gone || from_end.is_none() && self.feed.snapshot.total_items <= items.len() {
            return self.say_passage_is_gone(cx);
        }
        // Steps share a row, so there are never more rows than items.
        let needed = from_end.map_or(self.feed.snapshot.total_items, |at| at + 1) * 2;
        self.chat_visible_limit = self.chat_visible_limit.max(needed);
        self.chat_pinned_bottom = false;
        self.notes.look = Some(Looking { note, is_there: false, _ends: Self::end_look(READ_WITHIN, cx) });
        if from_end.is_none() {
            self.reread_main_feed(cx);
        }
        cx.notify();
    }

    /// It was drawn with its first line at `at` in the window.
    fn scroll_to_look(&mut self, at: Pixels, cx: &mut Context<Self>) {
        let Some(look) = self.notes.look.as_mut().filter(|look| !look.is_there) else { return };
        (look.is_there, look._ends) = (true, Self::end_look(MARKED, cx));
        let scroll = &self.chat_scroll_handle;
        let (view, offset) = (scroll.bounds(), scroll.offset());
        let y = offset.y + view.top() + view.size.height * 0.3 - at;
        scroll.set_offset(point(offset.x, y.clamp(-scroll.max_offset().y, px(0.0))));
        self.sync_chat_pin_from_scroll();
        cx.notify();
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
        let is_empty = |note: &PassageNote| note.id == id && note.text.trim().is_empty();
        if let Some(at) = self.notes.passages.iter().position(is_empty) {
            let note = self.notes.passages.remove(at);
            self.fold_away(at, self.notes.first_passage() + at, note, cx);
        }
        // It wasn't followed while this was written.
        self.sync_chat_pin_from_scroll();
        cx.notify();
        true
    }

    /// The notes of the composer, each where it is now.
    pub(super) fn reply_notes(&self, on: OnNotes, cx: &Context<Self>) -> ReplyNotes {
        let mut by_message: HashMap<String, Vec<ReplyNote>> = HashMap::new();
        let mut lost = Vec::new();
        let feed = &self.feed;
        let has_all = feed.resolved && feed.snapshot.total_items <= feed.snapshot.items.len();
        let first = self.notes.first_passage();
        let folder = if self.notes.passages.is_empty() { String::new() } else { self.answer_folder() };
        let mut answers: HashMap<&str, Option<Arc<Answer>>> = HashMap::new();
        for (at, note) in self.notes.passages.iter().enumerate() {
            let answer = answers.entry(&note.message).or_insert_with(|| self.answer_in(&note.message, &folder));
            let field = self.notes.writing.as_ref().filter(|writing| writing.id == note.id);
            let one = ReplyNote {
                note: note.clone(),
                number: first + at,
                parts: answer.as_ref().map(|answer| self.notes.parts_of(note, answer)).unwrap_or_default(),
                is_open: !self.notes.fresh.borrow_mut().remove(&note.id),
                is_gone: false,
                field: field.map(|writing| writing.field.read(cx).input().clone()),
            };
            match answer {
                Some(_) => by_message.entry(note.message.clone()).or_default().push(one),
                None if has_all => lost.push(one),
                // Its message may be among the earlier ones.
                None => {}
            }
        }
        for (at, number, note, _) in &self.notes.going {
            let is_back = self.notes.passages.iter().any(|here| here.id == note.id);
            let Some(answer) = self.answer_in(&note.message, &self.answer_folder()).filter(|_| !is_back) else { continue };
            let all = by_message.entry(note.message.clone()).or_default();
            let parts = self.notes.parts_of(note, &answer);
            // Among the others of this message it is before those with a later place.
            let before = all.iter().take_while(|one| one.number < first + at).count();
            let (note, number) = (note.clone(), *number);
            all.insert(before, ReplyNote { note, number, parts, is_open: false, is_gone: true, field: None });
        }
        let says = self.notes.passages.iter().enumerate().filter(|(_, note)| !note.text.trim().is_empty());
        let numbers = says.map(|(at, note)| (first + at, note.clone())).collect();
        let look = self.notes.look.as_ref().and_then(|look| {
            let note = &look.note;
            let parts = self.notes.parts_of(note, &self.answer_in(&note.message, &self.answer_folder())?);
            let (app, acx) = (cx.entity(), cx.to_async());
            let on_look = Rc::new(move |at| defer_app(&acx, &app, move |app, cx| app.scroll_to_look(at, cx)));
            Some(Look { message: note.message.clone(), parts, on_look })
        });
        let cells = self.notes.cells.clone();
        let scroll = self.chat_scroll_handle.clone();
        ReplyNotes { by_message, lost, numbers, look, cells, scroll, on, th: self.theme, lang: self.lang }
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
