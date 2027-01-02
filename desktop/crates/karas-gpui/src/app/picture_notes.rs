//! Notes on pictures as a part of what is being written: they are in the draft of the composer from
//! the first mark on, and go with it as one message, with their numbers drawn on the pictures.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context as _, Result};
use gpui::{AppContext, Context, Entity, Pixels, Point, Task};
use karas_core::herdr::{HerdrClient, HerdrPane};
use karas_core::review::review_drafts::{
    Base, NotedPicture, PassageNote, Outgoing, SentReview, count_marks, drop_pictures, keep_picture, to_draw,
};
use karas_core::sessions::outbox::{Attachment, Queued};
use karas_core::system::i18n::{Trouble, tr};

use super::launch::OFFLINE;
use super::reviews::short_id;
use super::telling::About;
use super::reply_notes::{Found, Looking, Writing};
use super::topics::bot_key;
use super::KarasApp;
use crate::chat::composer_extras::ComposerDraft;
use crate::chat::column::NoteCells;
use crate::chat::notes_view::{NotesAct, RemovedPart};
use crate::content::image_cache::forget_thumb;
use crate::content::rich_media::LightboxItem;
use crate::picture::notes::{self, Desk, Mark, Marked, Notes as Words, Outgoing as Marks};
use crate::picture::noting::Unfolded;
use crate::picture::{Opened, PictureViewer};

/// How long what was removed can be had back.
const UNDO_FOR: Duration = Duration::from_secs(5);
const NOT_DRAWN: Trouble = Trouble("a picture with notes could not be drawn", "有一张带批注的图没能生成");

/// A picture with what it takes to draw its marks. The picture itself may have to be read first.
type Drawing = (NotedPicture, Option<LightboxItem>, Marks);

/// Notes whose pictures are being drawn for the message they go with.
struct Leaving {
    /// The one of the review they become.
    id: String,
    /// The session, or the bot that is started with them.
    key: String,
    draft: ComposerDraft,
}

/// Notes that were just removed from the composer.
struct Removed {
    notes: Vec<NotedPicture>,
    /// Each with its place among the others then.
    passages: Vec<(usize, PassageNote)>,
    follows: Option<Base>,
    /// Where the mouse was then, until it goes elsewhere. The line that says so comes up below it,
    /// and nobody has moved there to have them back.
    clicked: Option<Point<Pixels>>,
    /// What of that line the mouse was moved to since.
    over: Vec<RemovedPart>,
    /// Forgets them in a while, unless the mouse was moved there.
    forgets: Option<Task<()>>,
}

#[derive(Default)]
pub(super) struct Notes {
    /// Those in the composer.
    pub here: Vec<NotedPicture>,
    /// What these change, if they were sent before.
    pub follows: Option<Base>,
    /// The notes on replies, which go with what is in the composer too.
    pub passages: Vec<PassageNote>,
    pub writing: Option<Writing>,
    pub look: Option<Looking>,
    /// What was selected last is a part of a reply.
    pub can_note: bool,
    pub cells: NoteCells,
    /// Those that unfold from the next frame on.
    pub fresh: RefCell<HashSet<String>>,
    /// Those that were removed and still fold away, each with its place and number.
    pub going: Vec<(usize, usize, PassageNote, Task<()>)>,
    /// By the note.
    pub found: RefCell<HashMap<String, Found>>,
    removed: Option<Removed>,
    leaving: Vec<Leaving>,
    /// The pictures of messages that were sent, by review.
    pub sent: HashMap<String, Vec<NotedPicture>>,
    /// The notes on replies of messages that were sent, by review.
    pub sent_passages: HashMap<String, Vec<PassageNote>>,
    /// Pictures that were marked since Karas runs, which needn't be read again.
    pub items: HashMap<String, LightboxItem>,
}

impl Notes {
    pub fn load(&mut self, history: &[SentReview]) {
        history.iter().for_each(|sent| self.note_sent(sent));
    }

    /// Keeps what its card needs of a message that is sent.
    pub fn note_sent(&mut self, sent: &SentReview) {
        let id = &sent.review.id;
        if !sent.pictures.is_empty() {
            self.sent.insert(id.clone(), sent.shown());
        }
        if !sent.passages.is_empty() {
            self.sent_passages.insert(id.clone(), sent.passages.clone());
        }
    }

    pub fn fill(&mut self, notes: Vec<NotedPicture>, follows: Option<Base>, passages: Vec<PassageNote>) {
        (self.here, self.follows, self.passages) = (notes, follows, passages);
        (self.removed, self.writing, self.look) = (None, None, None);
        self.found.take();
        self.fresh.take();
        self.going.clear();
        self.cells.forget();
    }

    pub fn is_empty(&self) -> bool {
        self.here.is_empty() && self.passages.is_empty()
    }

    /// How many were removed. With none of them changes were.
    pub fn removed_here(&self) -> Option<usize> {
        let Removed { notes, passages, follows, .. } = self.removed.as_ref()?;
        Some(if follows.is_some() { 0 } else { count_marks(notes) + passages.len() })
    }

    /// The pictures of notes for this session are being drawn.
    pub fn is_leaving(&self, key: &str) -> bool {
        self.leaving.iter().any(|leaving| leaving.key == key)
    }

    pub fn leaving_from(&self) -> impl Iterator<Item = String> {
        self.leaving.iter().map(|leaving| leaving.key.clone())
    }

    /// What is on its way from there, which may still come back.
    pub fn leaving(&self, key: &str) -> ComposerDraft {
        let mut all = ComposerDraft::default();
        self.leaving.iter().filter(|l| l.key == key).for_each(|l| all.append_draft(l.draft.clone()));
        all
    }
}

impl KarasApp {
    /// Reads what was sent, and deletes the copies of pictures that nothing names any more.
    pub(super) fn load_notes(&mut self, cx: &mut Context<Self>) {
        self.notes.load(&self.reviews.history);
        let waiting = self.outbox.waiting().into_iter();
        let waiting = waiting.flat_map(|(address, _)| self.outbox.view(&address).waiting);
        let waiting: Vec<_> = waiting.filter_map(|queued| ComposerDraft::of(&queued)).collect();
        let drafts = self.composer_mem.drafts().values().chain(&waiting).flat_map(|draft| &draft.notes);
        let history = self.reviews.history.iter().flat_map(|sent| &sent.pictures);
        let needed = drafts.chain(history);
        let needed: HashSet<String> = needed.map(|picture| picture.id.clone()).collect();
        cx.background_spawn(async move { drop_pictures(&needed) }).detach();
    }

    /// Notes on it go to `desk`.
    pub(super) fn open_picture(&mut self, item: LightboxItem, desk: Desk, cx: &mut Context<Self>) {
        // Going through all of a picture to know it again is only worth it if any has notes.
        let has_any = match &desk {
            Desk::Composer(key) => self.with_notes(key.as_deref(), |all, _| !all.is_empty()),
            _ => !self.picture_marks.is_empty(),
        };
        let id = has_any.then(|| notes::id_of(&item));
        self.open_viewer(item, desk, id, false, cx);
    }

    fn open_viewer(
        &mut self,
        item: LightboxItem,
        desk: Desk,
        id: Option<String>,
        is_noting: bool,
        cx: &mut Context<Self>,
    ) {
        let (marks, first) = match (&desk, &id) {
            (Desk::Composer(key), _) => {
                let size = [item.width as f32, item.height as f32];
                self.with_notes(key.as_deref(), |all, follows| {
                    let at = all.iter().position(|picture| Some(&picture.id) == id.as_ref());
                    let marks = at.map(|at| Mark::all_of(&all[at], size)).unwrap_or_default();
                    (marks, last_before(&all[..at.unwrap_or(all.len())], follows))
                })
            }
            (_, Some(id)) => {
                let marks = self.picture_marks.get(&(desk.clone(), id.clone())).cloned();
                (marks.unwrap_or_default(), 0)
            }
            _ => Default::default(),
        };
        let opened = Opened { id, marks, first, is_noting, is_unfolded: self.activity.lists_notes() };
        let viewer = cx.new(|cx| PictureViewer::new(item, desk, opened, self.theme, self.lang, cx));
        cx.subscribe(&viewer, |app, _, unfolded: &Unfolded, _| app.activity.set_lists_notes(unfolded.0))
            .detach();
        cx.subscribe(&viewer, |app, viewer, _: &Marked, cx| app.keep_marks(&viewer, cx)).detach();
        cx.subscribe(&viewer, |app, viewer, words: &Words, cx| app.put_words(&viewer, words, cx)).detach();
        cx.subscribe(&viewer, |app, viewer, _: &gpui::DismissEvent, cx| {
            let viewer = viewer.read(cx);
            // The message is what comes next.
            if viewer.is_done_noting() && viewer.desk == Desk::Composer(app.composer_key()) {
                app.focus_before_viewer = Some(gpui::Focusable::focus_handle(app.composer_input.read(cx), cx));
            }
            app.viewer = None;
            cx.notify();
        })
        .detach();
        self.viewer = Some(viewer);
        cx.notify();
    }

    /// The marks on the open picture are others now. They are part of the draft at once.
    fn keep_marks(&mut self, viewer: &Entity<PictureViewer>, cx: &mut Context<Self>) {
        let (desk, item, id, marks) = {
            let viewer = viewer.read(cx);
            (viewer.desk.clone(), viewer.item().clone(), viewer.id().to_string(), viewer.marks().to_vec())
        };
        let Desk::Composer(key) = desk else {
            match marks.is_empty() {
                true => self.picture_marks.remove(&(desk, id)),
                false => self.picture_marks.insert((desk, id), marks),
            };
            return;
        };
        // Another session may have been opened below it meanwhile, and gets none of them.
        let Some(key) = key.and_then(|key| self.goes_on_as(&key)) else {
            return self.say_it_is_gone(viewer, cx);
        };
        let (first, new) = self.with_notes(Some(&key), |all, follows| {
            let at = all.iter().position(|picture| picture.id == id);
            let first = last_before(&all[..at.unwrap_or(all.len())], follows);
            // One of which all notes are taken back stays, as they may be written again.
            let was_sent = follows.is_some_and(|base| base.pictures.iter().any(|was| was.id == id));
            match at {
                Some(at) if marks.is_empty() && !was_sent => {
                    all.remove(at);
                }
                Some(at) => all[at].marks = Mark::to_notes(&marks, &item),
                None if marks.is_empty() => {}
                None => all.push(notes::noted(&item, &id, &marks)),
            }
            (first, at.is_none().then(|| all.last().cloned()).flatten().filter(|_| !marks.is_empty()))
        });
        if let Some(picture) = new {
            self.keep_copy(picture, item, cx);
        }
        viewer.update(cx, |viewer, cx| viewer.count_from(first, cx));
        cx.notify();
    }

    /// The agent may change the file, and the notes are on what it was.
    pub(super) fn keep_copy(&mut self, picture: NotedPicture, item: LightboxItem, cx: &mut Context<Self>) {
        self.notes.items.insert(picture.id.clone(), item.clone());
        cx.spawn(async move |this, cx| {
            let kept = cx.background_spawn(async move {
                let copy = picture.copy();
                if !copy.exists() {
                    // It is logged where it is written if this fails. The notes stay, and Karas still
                    // has the picture until it is quit.
                    let _ = notes::png_of(&item).map(|png| keep_picture(&picture.id, &png));
                }
                forget_thumb(&copy.to_string_lossy());
            });
            kept.await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    fn say_it_is_gone(&self, viewer: &Entity<PictureViewer>, cx: &mut Context<Self>) {
        let gone = tr(
            self.lang,
            "That conversation isn't open anymore. Copy still works.",
            "那个会话已经不在了，仍可以复制。",
        );
        viewer.update(cx, |viewer, cx| viewer.say(gone, cx));
    }

    /// Puts notes into a side chat or a topic, which take words only, and closes the viewer.
    fn put_words(&mut self, viewer: &Entity<PictureViewer>, words: &Words, cx: &mut Context<Self>) {
        // Closed meanwhile, it is only still seen going. The marks stay with the picture.
        if self.viewer.as_ref() != Some(viewer) {
            return;
        }
        let input = match &viewer.read(cx).desk {
            Desk::Side(main) if *main == self.active_pane_id && self.side_open => self.side_input.clone(),
            Desk::Topic(id) if self.topics.open.as_ref() == Some(id) => self.topics.input.clone(),
            _ => return self.say_it_is_gone(viewer, cx),
        };
        let mut draft = ComposerDraft::default();
        draft.append(input.read(cx).text().trim_end(), &[]);
        draft.append(&words.with_path, &[]);
        self.focus_before_viewer = Some(gpui::Focusable::focus_handle(input.read(cx), cx));
        input.update(cx, |input, cx| input.set_text(draft.text, cx));
        viewer.update(cx, |viewer, cx| viewer.forget(cx));
        self.viewer = None;
        cx.notify();
    }

    pub(super) fn act_on_notes(&mut self, act: NotesAct, cx: &mut Context<Self>) {
        match act {
            NotesAct::Open(at) => {
                let Some(picture) = self.notes.here.get(at).cloned() else { return };
                let item = self.notes.items.get(&picture.id).cloned().or_else(|| notes::item_of(&picture));
                let Some(item) = item else {
                    let gone = tr(self.lang, "The picture can't be read", "图片读不出来");
                    return self.show_error(About::Other, gone, &anyhow::anyhow!(picture.name), cx);
                };
                self.open_viewer(item, Desk::Composer(self.composer_key()), Some(picture.id), true, cx);
            }
            NotesAct::Remove(at) => {
                let (notes, follows) = (std::mem::take(&mut self.notes.here), self.notes.follows.take());
                // Those on replies have nothing to do with changes to earlier ones.
                let passages = match follows {
                    Some(_) => Vec::new(),
                    None => {
                        self.close_note(cx);
                        let all: Vec<_> = std::mem::take(&mut self.notes.passages).into_iter().enumerate().collect();
                        let first = count_marks(&notes) + 1;
                        all.iter().for_each(|(at, note)| self.fold_away(*at, first + at, note.clone(), cx));
                        all
                    }
                };
                let forgets = Some(Self::forget_removed_later(cx));
                self.notes.removed = Some(Removed { notes, passages, follows, clicked: Some(at), over: Vec::new(), forgets });
            }
            NotesAct::Hover { on, is_over, at } => {
                let Some(removed) = &mut self.notes.removed else { return };
                let was_held = !removed.over.is_empty();
                removed.over.retain(|part| *part != on);
                if is_over {
                    // It may have moved a little before the line was there.
                    let is_still = |from: Point<Pixels>| (at - from).magnitude() < 4.0;
                    if !removed.clicked.is_some_and(is_still) {
                        removed.over.push(on);
                    }
                } else {
                    removed.clicked = None;
                }
                match (was_held, !removed.over.is_empty()) {
                    (false, true) => removed.forgets = None,
                    (true, false) => removed.forgets = Some(Self::forget_removed_later(cx)),
                    _ => {}
                }
                return;
            }
            NotesAct::Forget => self.notes.removed = None,
            NotesAct::Undo => {
                let Some(Removed { notes, passages, follows, .. }) = self.notes.removed.take() else { return };
                let of = |notes, follows| ComposerDraft { notes, follows, ..ComposerDraft::default() };
                let mut draft = of(notes, follows);
                draft.append_draft(of(std::mem::take(&mut self.notes.here), self.notes.follows.take()));
                (self.notes.here, self.notes.follows) = (draft.notes, draft.follows);
                for (at, note) in passages.into_iter().rev() {
                    let at = at.min(self.notes.passages.len());
                    self.notes.fresh.borrow_mut().insert(note.id.clone());
                    self.notes.passages.insert(at, note);
                }
            }
            NotesAct::Change(id) => return self.change_notes(&id, cx),
            // It needs the window, and has it already.
            NotesAct::Passage(_) => return,
        }
        cx.notify();
    }

    /// Offers a note on a reply back for a while, with those removed shortly before.
    pub(super) fn note_removed(&mut self, at: usize, note: PassageNote, cx: &mut Context<Self>) {
        let forgets = Some(Self::forget_removed_later(cx));
        match &mut self.notes.removed {
            Some(removed) if removed.follows.is_none() => {
                // All of them at once are in order, and are put back from the last one on.
                removed.passages.push((at, note));
                removed.forgets = forgets;
            }
            removed => {
                let (notes, passages) = (Vec::new(), vec![(at, note)]);
                *removed = Some(Removed { notes, passages, follows: None, clicked: None, over: Vec::new(), forgets });
            }
        }
    }

    fn forget_removed_later(cx: &Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNDO_FOR).await;
            let _ = this.update(cx, |app, cx| {
                app.notes.removed = None;
                cx.notify();
            });
        })
    }

    /// Takes notes that were sent back into the composer, as they are by now.
    fn change_notes(&mut self, id: &str, cx: &mut Context<Self>) {
        let of_it = |sent: &SentReview| {
            sent.review.id == id || sent.follows.as_ref().is_some_and(|base| base.id == id)
        };
        let is_of_it = |queued: &Queued| Outgoing::of(queued).is_ok_and(|out| of_it(&out.sent));
        let queue = self.queue_view();
        // The history has them only once they arrived and the window was told.
        let is_leaving = self.composer_key().is_some_and(|key| self.notes.is_leaving(&key))
            || queue.sending.iter().chain(&queue.arrived).any(is_of_it);
        let refused = if !self.notes.here.is_empty() {
            Some(("Send or remove the notes in the composer first", "先发送或移除输入框里的批注"))
        } else if is_leaving {
            Some(("The notes before this are still on their way", "前面的批注还在发送"))
        } else if queue.waiting.iter().any(is_of_it) {
            Some(("They still wait in the queue. Edit them there", "它们还在排队，请在队列里编辑"))
        } else {
            None
        };
        let last = self.reviews.history.iter().rev().find(|sent| of_it(sent)).map(Base::of);
        let base = match (refused, last) {
            (None, Some(base)) if !base.pictures.is_empty() => base,
            (refused, _) => {
                let gone = ("There is nothing left to change", "没有可以修改的批注了");
                let (en, zh) = refused.unwrap_or(gone);
                return self.flash_banner(tr(self.lang, en, zh).to_string(), cx);
            }
        };
        let passages = std::mem::take(&mut self.notes.passages);
        self.notes.fill(base.pictures.clone(), Some(base), passages);
        cx.notify();
        if self.notes.here.len() == 1 {
            self.act_on_notes(NotesAct::Open(0), cx);
        }
    }

    /// What it takes to draw the pictures of a message.
    fn drawings_of(&self, draft: &ComposerDraft, cx: &Context<Self>) -> Vec<Drawing> {
        let mut first = 0;
        let drawing = |picture: &NotedPicture| {
            let item = self.notes.items.get(&picture.id).cloned();
            let count = picture.marks.len();
            first += count;
            let drawing = Marks {
                item: item.clone().unwrap_or_else(|| notes::nothing(picture)),
                marks: Mark::all_of(picture, picture.size.map(|side| side as f32)),
                first: first - count,
                th: self.theme,
                lang: self.lang,
                renderer: cx.svg_renderer(),
            };
            (picture.clone(), item, drawing)
        };
        to_draw(&draft.notes, draft.follows.as_ref()).iter().map(drawing).collect()
    }

    /// What the conversation shows of a message with notes until it is there, and the id of these.
    pub(super) fn shown_with_notes(&mut self, draft: &ComposerDraft) -> (String, String) {
        let id = short_id();
        let out = outgoing(&id, draft, &[], "", "");
        self.notes.note_sent(&out.sent);
        let files = draft.attachments.iter().map(|file| format!("@{}\n", file.path));
        (id, files.chain([out.sent.review.message()]).collect())
    }

    /// Sends a message with notes. It goes through the queue, also to a session that is free, where it
    /// goes at once.
    pub(super) fn send_notes(&mut self, pane_id: &str, draft: ComposerDraft, cx: &mut Context<Self>) {
        let pane = self.sessions.snapshot().panes.iter().find(|p| p.id == pane_id).cloned();
        let (Some(pane), client) = (pane, self.herdr.clone()) else { return };
        if client.is_none() && !pane.far {
            let failed = tr(self.lang, "Not sent, your message is back", "没有发出去，内容已放回");
            self.put_back_draft(pane_id, draft, cx);
            return self.show_error(About::Sending(pane_id.to_string()), failed, &OFFLINE.into(), cx);
        }
        let (id, shown) = self.shown_with_notes(&draft);
        if !pane.far && !self.has_to_wait(&pane) {
            self.note_sent(&pane.address, &id, &shown);
        }
        let drawings = self.drawings_of(&draft, cx);
        self.notes.leaving.push(Leaving { id: id.clone(), key: pane.id.clone(), draft });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let to = pane.clone();
            // To another Karas they go with the message.
            let drawn = async move { draw_all(drawings, client.as_ref().map(|client| (client, &to)).filter(|_| !to.far)) };
            let drawn = cx.background_spawn(drawn).await;
            let _ = this.update(cx, |app, cx| app.land_notes(&id, &pane, drawn, cx));
        })
        .detach();
    }

    fn land_notes(
        &mut self,
        id: &str,
        pane: &HerdrPane,
        drawn: Result<Vec<Attachment>>,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = self.notes.leaving.iter().position(|leaving| leaving.id == id) else { return };
        let Leaving { draft, .. } = self.notes.leaving.remove(at);
        cx.notify();
        let mut elsewhere = None;
        let put = drawn.and_then(|drawn| {
            let out = outgoing(id, &draft, &drawn, &pane.id, &pane.session_id);
            let mut message = out.queued(self.lang)?;
            message.attachments = draft.attachments.iter().cloned().chain(drawn).collect();
            let queued = message.id.clone();
            if pane.far {
                elsewhere = Some(message);
                return Ok(queued);
            }
            self.outbox.post(&pane.address, message).map(|_| queued)
        });
        let queued = match put {
            Ok(queued) => queued,
            Err(err) => {
                self.forget_sent(&pane.id, id);
                let failed = tr(self.lang, "Not sent, your message is back", "没有发出去，内容已放回");
                self.put_back_draft(&pane.id, draft, cx);
                return self.show_error(About::Sending(pane.id.clone()), failed, &err, cx);
            }
        };
        self.rename_sent(&pane.id, id, queued);
        for picture in &draft.notes {
            self.notes.items.remove(&picture.id);
        }
        if let Some(message) = elsewhere {
            self.post_far(pane, message, draft, cx);
        }
    }

    /// Starts the bot's session with notes, which has no place for files yet.
    pub(super) fn start_bot_with_notes(
        &mut self,
        bot_id: String,
        draft: ComposerDraft,
        cx: &mut Context<Self>,
    ) {
        let (key, (id, shown)) = (bot_key(&bot_id), self.shown_with_notes(&draft));
        self.starting_bots.insert(bot_id.clone(), shown);
        let drawings = self.drawings_of(&draft, cx);
        self.notes.leaving.push(Leaving { id: id.clone(), key: key.clone(), draft });
        cx.spawn(async move |this, cx| {
            let drawn = cx.background_spawn(async move { draw_all(drawings, None) }).await;
            let _ = this.update(cx, |app, cx| {
                let Some(at) = app.notes.leaving.iter().position(|leaving| leaving.id == id) else { return };
                let Leaving { draft, .. } = app.notes.leaving.remove(at);
                let drawn = match drawn {
                    Ok(drawn) => drawn,
                    Err(err) => {
                        app.starting_bots.remove(&bot_id);
                        app.put_back_draft(&key, draft, cx);
                        let failed = tr(app.lang, "Not sent, your message is back", "没有发出去，内容已放回");
                        return app.show_error(About::Sending(key), failed, &err, cx);
                    }
                };
                let out = outgoing(&id, &draft, &drawn, &key, "");
                // After it: what a program is started with is a file if it begins with one.
                let files = draft.attachments.iter().chain(&drawn).map(|file| format!("@{}", file.path));
                let message = std::iter::once(out.sent.review.message()).chain(files);
                let message = message.collect::<Vec<_>>().join("\n");
                app.keep_review(out);
                app.launch_bot_session(bot_id, true, message, draft, cx);
            });
        })
        .detach();
    }
}

fn outgoing(id: &str, draft: &ComposerDraft, drawn: &[Attachment], pane: &str, session: &str) -> Outgoing {
    let (notes, follows) = (draft.notes.clone(), draft.follows.clone());
    Outgoing::of_notes(id, &draft.text, notes, follows, drawn, pane, session).with_passages(draft.passages.clone())
}

/// The highest number that is taken before a picture that comes after these.
fn last_before(pictures: &[NotedPicture], follows: Option<&Base>) -> usize {
    let marks = pictures.iter().flat_map(|picture| &picture.marks);
    follows.map_or(0, |base| base.used) + marks.filter(|mark| mark.number.is_none()).count()
}

/// Draws the notes on their pictures and puts these beside the session, or in a folder of this
/// computer.
fn draw_all(
    drawings: Vec<Drawing>,
    to: Option<(&HerdrClient, &HerdrPane)>,
) -> Result<Vec<Attachment>> {
    let draw = |(picture, item, drawing): Drawing| {
        let item = item.or_else(|| notes::item_of(&picture)).context(NOT_DRAWN)?;
        let (name, bytes) = Marks { item, ..drawing }.file().context(NOT_DRAWN)?;
        let here = || -> Result<String> {
            let path = std::env::temp_dir().join(&name);
            std::fs::write(&path, &bytes)?;
            Ok(path.to_string_lossy().into_owned())
        };
        let path = match to {
            None => here()?,
            Some((client, pane)) => match client.put_file(&pane.address, &name, &bytes) {
                Err(_) if pane.machine().is_none() => here()?,
                put => put?,
            },
        };
        let name = Path::new(&path).file_name().map_or(name, |name| name.to_string_lossy().into_owned());
        Ok(Attachment { name, path })
    };
    drawings.into_iter().map(draw).collect()
}
