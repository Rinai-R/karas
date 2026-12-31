//! Comments on what an agent changed: written in the panel, kept until they are sent together as
//! one message, and kept as they were after that.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyWindowHandle, ClipboardItem, Context, Entity, Focusable, ScrollHandle, Task, Window,
    prelude::*,
};
use karas_core::config::save_state;
use karas_core::herdr::HerdrPane;
use karas_core::i18n::tr;
use karas_core::outbox::{Editor, Queued};
use karas_core::review::{Anchor, Review, Verdict};
use karas_core::review_drafts::{
    DraftComment, OpenComment, Outgoing, REVIEW_DRAFTS_FILE, REVIEW_HISTORY_FILE, ReviewDraft,
    SentReview, VIEWED_FILE, keep_sent, load_reviews,
};
use karas_core::transcript::ChatItemKind;

use super::sends::{Origin, asks};
use super::{ActiveModal, KarasApp, address_in, defer_app, defer_win};
use crate::chat_selection::{clear_selection, selected_change};
use crate::chat_view::OpenState;
use crate::components::{InputEvent, KarasTextInput};
use crate::composer_extras::ComposerDraft;
use crate::files_panel::{
    CodeRow, InspectorSnapshot, InspectorTab, change_key, code_key, file_print, load_diff,
    same_lines, selected_rows,
};
use crate::motion::{LEAVE, REVEAL_CLOSE};
use crate::picture_viewer::notes::Desk;
use crate::review_view::{
    ClosedForm, Field, Finish, Jump, Look, OnReview, ReviewAct, ReviewPage, ReviewProps, ReviewText,
    box_key, lines_of, said_key,
};
use crate::theme::KarasTheme;

/// Changing a review that waits for its turn. It keeps its place in the queue meanwhile, and the
/// panel has its comments in place of the draft.
struct ReviewEdit {
    /// The queued message, which stays as it was until the change is saved.
    queued: String,
    was: ReviewDraft,
    /// What was being written before, which comes back afterwards.
    draft: ReviewDraft,
}

/// The form that sends the review, which fades out with what it had.
enum Form {
    Open,
    Leaving(ClosedForm, #[allow(dead_code)] Task<()>),
}

pub(super) struct Reviews {
    pub(super) comment_input: Entity<KarasTextInput>,
    pub(super) opinion_input: Entity<KarasTextInput>,
    pub(super) scroll: ScrollHandle,
    /// By pane id.
    pub(super) drafts: HashMap<String, ReviewDraft>,
    /// These are being sent to a session that was free, the latest last. They are neither drafts nor
    /// sent until it has them. Those that wait are in the queue.
    out: Vec<Outgoing>,
    /// By pane id.
    edits: HashMap<String, ReviewEdit>,
    /// As written to the file.
    saved: HashMap<String, ReviewDraft>,
    pub(super) history: Vec<SentReview>,
    /// The files that were looked at, by pane id, with what they were then.
    viewed: HashMap<String, HashMap<PathBuf, u64>>,
    /// The session whose draft the fields have.
    shown_for: Option<String>,
    form: Option<Form>,
    previewed: Vec<Field>,
    asks_to_discard: bool,
    asks_to_delete: bool,
    trouble: Option<String>,
    /// The session whose changes are looked at once more before its review goes.
    preparing: Option<String>,
    page: Option<ReviewPage>,
    motion: OpenState,
    /// Comments that are folding away, and since when.
    gone: Vec<(DraftComment, Instant)>,
    jump: Option<Jump>,
    look: Rc<Cell<Look>>,
}

fn field(lines: usize, theme: &KarasTheme, cx: &mut Context<KarasApp>) -> Entity<KarasTextInput> {
    cx.new(|cx| {
        let mut input = KarasTextInput::new(cx, "", true, false);
        input.submit_on_cmd_enter = true;
        input.max_visible_lines = Some(lines);
        input.font_size = 12.5;
        input.apply_theme(theme);
        input
    })
}

const COMMENT_LINES: usize = 10;
const OPINION_LINES: usize = 8;

impl Reviews {
    pub(super) fn new(theme: &KarasTheme, cx: &mut Context<KarasApp>) -> Self {
        let comment_input = field(COMMENT_LINES, theme, cx);
        let opinion_input = field(OPINION_LINES, theme, cx);
        cx.subscribe(&comment_input, |app, _, event, cx| match event {
            InputEvent::Changed(text) => {
                app.reviews.asks_to_discard = false;
                if let Some(open) = app.reviews.draft_mut().and_then(|d| d.open.as_mut()) {
                    open.written = text.clone();
                }
                cx.notify();
            }
            InputEvent::Submitted(_) => app.add_comment(cx),
            _ => {}
        })
        .detach();
        cx.subscribe(&opinion_input, |app, _, event, cx| match event {
            InputEvent::Changed(text) => {
                if let Some(draft) = app.reviews.draft_mut() {
                    draft.opinion = text.clone();
                }
                cx.notify();
            }
            InputEvent::Submitted(_) => app.submit_review(cx),
            _ => {}
        })
        .detach();
        Self {
            comment_input,
            opinion_input,
            scroll: ScrollHandle::new(),
            drafts: HashMap::new(),
            out: Vec::new(),
            edits: HashMap::new(),
            saved: HashMap::new(),
            history: Vec::new(),
            viewed: HashMap::new(),
            shown_for: None,
            form: None,
            previewed: Vec::new(),
            asks_to_discard: false,
            asks_to_delete: false,
            trouble: None,
            preparing: None,
            page: None,
            motion: OpenState::new(),
            gone: Vec::new(),
            jump: None,
            look: Rc::default(),
        }
    }

    pub(super) fn load(&mut self) {
        self.saved = load_reviews(REVIEW_DRAFTS_FILE);
        self.drafts = self.saved.clone();
        self.history = load_reviews(REVIEW_HISTORY_FILE);
        self.viewed = load_reviews(VIEWED_FILE);
    }

    /// The files of this session that were looked at.
    pub(super) fn viewed(&self, pane: &str) -> impl Iterator<Item = &PathBuf> {
        self.viewed.get(pane).into_iter().flat_map(HashMap::keys)
    }

    /// Forgets that files were looked at once they are something else, or no change any more.
    pub(super) fn follow_files(&mut self, pane: &str, snap: &InspectorSnapshot) {
        let Some(viewed) = self.viewed.get_mut(pane) else { return };
        let count = viewed.len();
        let changes: HashSet<_> =
            snap.repos.iter().flat_map(|repo| &repo.changes).map(|change| &change.path).collect();
        viewed.retain(|path, was| {
            // One that was marked since isn't among those that were read.
            snap.prints.get(path).is_none_or(|now| now == was && changes.contains(path))
        });
        if viewed.len() != count {
            self.keep_viewed();
        }
    }

    fn keep_viewed(&mut self) {
        self.viewed.retain(|_, viewed| !viewed.is_empty());
        // It is logged if this fails. They are looked at once more then.
        let _ = save_state(VIEWED_FILE, &self.viewed);
    }

    /// Something was written for this session and isn't sent.
    pub(super) fn has_unsent(&self, pane: &str) -> bool {
        !self.written(pane).is_empty() || self.edits.contains_key(pane)
    }

    /// Everything written for a session that it doesn't have, with what is `waiting` for it.
    fn unsent(&self, pane: &str, waiting: &[Queued]) -> ReviewDraft {
        let mut unsent = self.drafts.get(pane).cloned().unwrap_or_default();
        let edit = self.edits.get(pane);
        if let Some(edit) = edit {
            let changed = std::mem::replace(&mut unsent, edit.draft.clone());
            unsent.put_before(changed);
        }
        let others = waiting.iter().rev().filter(|q| edit.is_none_or(|edit| edit.queued != q.id));
        // Notes on pictures go back to the composer.
        let on_code = others.filter_map(|q| Outgoing::of(q).ok()).filter(|out| out.sent.pictures.is_empty());
        for out in on_code {
            unsent.take_back(out.draft, &out.sent.review.id);
        }
        self.take_back_out(pane, unsent)
    }

    /// What of that isn't in the queue: the draft, and before it what isn't saved yet of a queued
    /// review that is being changed.
    fn written(&self, pane: &str) -> ReviewDraft {
        let mut written = self.drafts.get(pane).cloned().unwrap_or_default();
        if let Some(edit) = self.edits.get(pane) {
            let changed = std::mem::replace(&mut written, edit.draft.clone());
            written.put_before(changed.beyond(&edit.was));
        }
        self.take_back_out(pane, written)
    }

    /// What is on its way counts as not sent, as it may never arrive.
    fn take_back_out(&self, pane: &str, mut draft: ReviewDraft) -> ReviewDraft {
        for out in self.out.iter().rev().filter(|out| out.sent.pane == pane) {
            draft.take_back(out.draft.clone(), &out.sent.review.id);
        }
        draft
    }

    /// Writes the drafts down if they changed.
    pub(super) fn persist(&mut self) {
        let panes = self.drafts.keys().chain(self.edits.keys());
        let panes: HashSet<&String> = panes.chain(self.out.iter().map(|out| &out.sent.pane)).collect();
        let drafts = panes.into_iter().map(|pane| (pane.clone(), self.written(pane)));
        let drafts: HashMap<_, _> = drafts.filter(|(_, draft)| !draft.is_empty()).collect();
        // Tried again soon if it fails, which is logged where it is written.
        if drafts != self.saved && save_state(REVIEW_DRAFTS_FILE, &drafts).is_ok() {
            self.saved = drafts;
        }
    }

    /// The session ended by itself. What is `waiting` for it becomes part of the draft.
    pub(super) fn put_away(&mut self, pane: &str, waiting: &[Queued]) {
        let unsent = self.unsent(pane, waiting);
        self.edits.remove(pane);
        self.out.retain(|out| out.sent.pane != pane);
        self.drafts.insert(pane.to_string(), unsent);
        if self.viewed.remove(pane).is_some() {
            self.keep_viewed();
        }
    }

    /// The queued message of this session whose review is being changed.
    pub(super) fn edited(&self, pane: &str) -> Option<&str> {
        self.edits.get(pane).map(|edit| edit.queued.as_str())
    }

    fn take_out(&mut self, review: &str) -> Option<Outgoing> {
        let at = self.out.iter().position(|out| out.sent.review.id == review)?;
        Some(self.out.remove(at))
    }

    /// The draft that what comes back belongs to: not to a queued review that is being changed.
    fn own_draft(&mut self, pane: &str) -> &mut ReviewDraft {
        match self.edits.get_mut(pane) {
            Some(edit) => &mut edit.draft,
            None => self.drafts.entry(pane.to_string()).or_default(),
        }
    }

    /// The draft that is shown.
    fn draft(&self) -> Option<&ReviewDraft> {
        self.drafts.get(self.shown_for.as_ref()?)
    }

    fn draft_mut(&mut self) -> Option<&mut ReviewDraft> {
        Some(self.drafts.entry(self.shown_for.clone()?).or_default())
    }

    /// Without anything to send there is no trouble with it.
    fn settle_trouble(&mut self) {
        if !self.draft().is_some_and(ReviewDraft::can_go) {
            self.trouble = None;
        }
    }

    fn is_form_open(&self) -> bool {
        matches!(self.form, Some(Form::Open))
    }

    fn turn(&mut self, key: String, open: bool) {
        self.motion.insert(key, (open, Instant::now()));
    }

    fn fold_away(&mut self, comment: DraftComment) {
        self.turn(box_key(&comment.id), false);
        self.turn(said_key(&comment.id), false);
        self.gone.push((comment, Instant::now()));
    }

    /// Notes where the code of comments is now, to find it again from there.
    pub(super) fn follow_code(&mut self, path: &Path, rows: &[CodeRow]) {
        let Some(draft) = self.draft_mut() else { return };
        let open = draft.open.iter_mut().map(|open| &mut open.comment);
        let mut comments = draft.comments.iter_mut().chain(open).filter(|c| c.path == path).peekable();
        if comments.peek().is_none() {
            return;
        }
        let lines = lines_of(rows);
        for comment in comments {
            let now = comment.anchor.find(&lines).and_then(|at| Anchor::new(&lines, at));
            if let Some(now) = now {
                comment.anchor = now;
            }
        }
    }
}

impl KarasApp {
    /// There is an agent to write to about a change.
    pub(super) fn can_review(&self) -> bool {
        !self.topics.is_shown()
            && self.active_pane().is_some_and(|p| p.has_agent() && p.ended.is_none() && p.away.is_empty())
    }

    pub(super) fn shows_changes(&self) -> bool {
        self.inspector_open && self.inspector_tab == InspectorTab::Changes && !self.topics.is_shown()
    }

    pub(super) fn review_acts(&self, wh: AnyWindowHandle, cx: &Context<Self>) -> OnReview {
        let (e, acx) = (cx.entity(), cx.to_async());
        Arc::new(move |act| {
            defer_win(&acx, wh, &e, move |app, window, cx| app.act_on_review(act, window, cx));
        })
    }

    /// How reviews of the open session show what was written.
    pub(super) fn review_text(&self, cx: &Context<Self>) -> ReviewText {
        let (e, acx) = (cx.entity(), cx.to_async());
        let (copy_e, copy_cx) = (e.clone(), acx.clone());
        ReviewText {
            cwd: self.active_pane().map(|pane| pane.cwd.clone()).unwrap_or_default(),
            theme: self.theme,
            lang: self.lang,
            svg_renderer: cx.svg_renderer(),
            on_copy_code: Arc::new(move |code| {
                defer_app(&copy_cx, &copy_e, move |_, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(code));
                });
            }),
            on_open_lightbox: Arc::new(move |item| {
                defer_app(&acx, &e, move |app, cx| {
                    app.open_picture(item, Desk::Composer(app.composer_key()), cx);
                });
            }),
        }
    }

    pub(super) fn review_props(&self, on: OnReview, cx: &Context<Self>) -> ReviewProps<'_> {
        static NONE: ReviewDraft = ReviewDraft {
            verdict: Verdict::Comment,
            opinion: String::new(),
            comments: Vec::new(),
            open: None,
            went_with: None,
        };
        let reviews = &self.reviews;
        let field = |input: &Entity<KarasTextInput>| (input.clone(), input.read(cx).focus_handle(cx));
        let history = self.active_pane().map_or_else(Vec::new, |pane| {
            let of_it = |sent: &&SentReview| sent.pictures.is_empty() && sent.is_of(&pane.id, &pane.session_id);
            reviews.history.iter().rev().filter(of_it).collect()
        });
        ReviewProps {
            draft: reviews.draft().unwrap_or(&NONE),
            gone: &reviews.gone,
            motion: &reviews.motion,
            comment_input: field(&reviews.comment_input),
            opinion_input: field(&reviews.opinion_input),
            previewed: reviews.previewed.clone(),
            text: self.review_text(cx),
            asks_to_discard: reviews.asks_to_discard,
            finish: reviews.form.as_ref().map(|form| match form {
                Form::Open => Finish::Open,
                Form::Leaving(closed, _) => Finish::Leaving(closed),
            }),
            trouble: reviews.trouble.as_deref(),
            is_sending: reviews.preparing.is_some(),
            is_queued: self.edited_review().is_some(),
            asks_to_delete: reviews.asks_to_delete,
            viewed: self.active_pane_id.as_ref().and_then(|pane| reviews.viewed.get(pane)),
            history,
            page: reviews.page.as_ref(),
            jump: reviews.jump.as_ref(),
            look: reviews.look.clone(),
            on,
        }
    }

    /// Has the fields show the draft of the open session, and drops what has folded away.
    pub(super) fn show_review_draft(&mut self, cx: &mut Context<Self>) {
        let reviews = &mut self.reviews;
        reviews.gone.retain(|(_, since)| since.elapsed() < REVEAL_CLOSE);
        // Folded and unfolded later, it would light up again.
        reviews.jump.take_if(|jump| jump.since.elapsed() > Duration::from_secs(4));
        if reviews.shown_for == self.active_pane_id {
            return;
        }
        reviews.shown_for = self.active_pane_id.clone();
        reviews.asks_to_discard = false;
        reviews.trouble = None;
        reviews.page = None;
        reviews.jump = None;
        reviews.form = None;
        reviews.previewed.clear();
        reviews.gone.clear();
        self.fill_review_fields(cx);
    }

    fn fill_review_fields(&mut self, cx: &mut Context<Self>) {
        let draft = self.reviews.draft();
        let opinion = draft.map(|d| d.opinion.clone()).unwrap_or_default();
        let written = draft.and_then(|d| d.open.as_ref()).map(|open| open.written.clone());
        self.reviews.opinion_input.update(cx, |input, cx| input.set_text(opinion, cx));
        let written = written.unwrap_or_default();
        self.reviews.comment_input.update(cx, |input, cx| input.set_text(written, cx));
    }

    fn act_on_review(&mut self, act: ReviewAct, window: &mut Window, cx: &mut Context<Self>) {
        match act {
            ReviewAct::Comment => self.comment_on_selection(window, cx),
            ReviewAct::Preview(field, shows) => {
                self.reviews.previewed.retain(|previewed| *previewed != field);
                if shows {
                    self.reviews.previewed.push(field);
                }
                self.focus_review_field(field, window, cx);
            }
            ReviewAct::Add => self.add_comment(cx),
            ReviewAct::Cancel => self.leave_comment(window, cx),
            ReviewAct::KeepWriting => {
                self.reviews.asks_to_discard = false;
                self.focus_review_field(Field::Comment, window, cx);
            }
            ReviewAct::Discard => self.close_comment(cx),
            ReviewAct::Edit(id) => self.edit_comment(&id, window, cx),
            ReviewAct::Delete(id) => self.delete_comment(&id),
            ReviewAct::View(path, viewed) => self.set_viewed(path, viewed, cx),
            ReviewAct::Finish(true) => {
                self.reviews.form = Some(Form::Open);
                self.reviews.previewed.retain(|field| *field != Field::Opinion);
                self.focus_review_field(Field::Opinion, window, cx);
            }
            ReviewAct::Finish(false) => {
                self.close_review_form(cx);
            }
            ReviewAct::Decide(verdict) => {
                if let Some(draft) = self.reviews.draft_mut() {
                    draft.verdict = verdict;
                }
                self.reviews.trouble = None;
                self.focus_review_field(Field::Opinion, window, cx);
            }
            ReviewAct::Submit => self.submit_review(cx),
            ReviewAct::CancelEdit => {
                self.leave_review_edit(cx);
            }
            ReviewAct::DeleteSent(_) if !self.reviews.asks_to_delete => {
                self.reviews.asks_to_delete = true;
            }
            ReviewAct::DeleteSent(id) => self.delete_sent(&id, cx),
            ReviewAct::ShowHistory => self.show_review_page(ReviewPage::History),
            ReviewAct::ShowSent(id) => {
                if let Some(sent) = self.reviews.history.iter().find(|s| s.review.id == id) {
                    let sent = Box::new(sent.clone());
                    self.show_review_page(ReviewPage::Sent { sent, missing: None });
                }
            }
            ReviewAct::Back => self.leave_review_page(),
            ReviewAct::GoTo(review, at) => self.go_to_comment(&review, at, cx),
        }
        cx.notify();
    }

    fn leave_review_page(&mut self) {
        // From the conversation one goes back to the changes.
        self.reviews.page = match self.reviews.page.take() {
            Some(ReviewPage::Sent { missing: None, .. }) => Some(ReviewPage::History),
            _ => None,
        };
        self.reviews.asks_to_delete = false;
        self.reviews.scroll = ScrollHandle::new();
    }

    /// Forgets a review that was sent. The conversation still has it.
    fn delete_sent(&mut self, id: &str, cx: &mut Context<Self>) {
        let rest: Vec<_> =
            self.reviews.history.iter().filter(|s| s.review.id != id).cloned().collect();
        if let Err(err) = save_state(REVIEW_HISTORY_FILE, &rest) {
            let failed = tr(self.lang, "It can't be deleted", "没能删除");
            return self.show_error(failed, &err, cx);
        }
        self.reviews.history = rest;
        self.leave_review_page();
        let pane = self.active_pane().map(|p| (p.id.clone(), p.session_id.clone()));
        let is_left = |(pane, session): (String, String)| {
            self.reviews.history.iter().any(|sent| sent.pictures.is_empty() && sent.is_of(&pane, &session))
        };
        if !pane.is_some_and(is_left) {
            self.reviews.page = None;
        }
    }

    fn show_review_page(&mut self, page: ReviewPage) {
        clear_selection();
        self.reviews.asks_to_delete = false;
        self.reviews.form = None;
        self.reviews.page = Some(page);
        self.reviews.scroll = ScrollHandle::new();
    }

    /// Marks a file as looked at and folds it, as long as what was shown is what it is.
    fn set_viewed(&mut self, path: PathBuf, viewed: bool, cx: &mut Context<Self>) {
        let Some(pane) = self.active_pane_id.clone() else { return };
        if !viewed {
            if let Some(viewed) = self.reviews.viewed.get_mut(&pane) {
                viewed.remove(&path);
                self.reviews.keep_viewed();
            }
            return;
        }
        let is_open = self.inspector_diffs_open.get(&change_key(&path)).is_some_and(|(open, _)| *open);
        let shown = self.inspector_snap.diffs.get(&path).filter(|_| is_open).cloned();
        let dark = self.theme.dark;
        cx.spawn(async move |this, cx| {
            let read = async move {
                let print = file_print(&path);
                let is_same = shown.is_none_or(|shown| same_lines(&shown, &load_diff(&path, dark)));
                (path, print, is_same)
            };
            let (path, print, is_same) = cx.background_executor().spawn(read).await;
            let _ = this.update(cx, |app, cx| {
                if app.active_pane_id.as_ref() != Some(&pane) {
                    return;
                }
                if !is_same {
                    // It changed under the eyes of the user, who sees that now.
                    return app.refresh_inspector(cx);
                }
                app.reviews.viewed.entry(pane).or_default().insert(path.clone(), print);
                app.reviews.keep_viewed();
                app.set_diff_open(path, false, cx);
            });
        })
        .detach();
    }

    /// Closes the form that sends the review. Whether it was open.
    pub(super) fn close_review_form(&mut self, cx: &mut Context<Self>) -> bool {
        let draft = self.reviews.draft().cloned().unwrap_or_default();
        self.close_review_form_with(draft, cx)
    }

    /// As [`Self::close_review_form`]. `had` is what it shows on its way out.
    fn close_review_form_with(&mut self, had: ReviewDraft, cx: &mut Context<Self>) -> bool {
        if !self.reviews.is_form_open() {
            return false;
        }
        let end = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LEAVE).await;
            let _ = this.update(cx, |app, cx| {
                app.reviews.form = None;
                cx.notify();
            });
        });
        // The field itself may be emptied for what is written next.
        let opinion = field(OPINION_LINES, &self.theme, cx);
        let placeholder = self.reviews.opinion_input.read(cx).placeholder.clone();
        opinion.update(cx, |input, cx| {
            input.placeholder = placeholder;
            input.set_text(had.opinion.clone(), cx);
        });
        let closed = ClosedForm {
            opinion: (opinion.clone(), opinion.read(cx).focus_handle(cx)),
            draft: had,
            is_queued: self.edited_review().is_some(),
            trouble: self.reviews.trouble.clone(),
        };
        self.reviews.form = Some(Form::Leaving(closed, end));
        cx.notify();
        true
    }

    // ---- Writing ----

    fn focus_review_field(&self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        let input = match field {
            Field::Comment => &self.reviews.comment_input,
            Field::Opinion => &self.reviews.opinion_input,
        };
        let focus = input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    }

    /// Writes about the lines whose numbers were picked, once the mouse is let go.
    pub(super) fn comment_on_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picked) = self.picked.take() else { return };
        cx.notify();
        let rows = self.inspector_snap.diffs.get(&picked.path).cloned();
        if let Some(anchor) = rows.and_then(|rows| Anchor::new(&lines_of(&rows), picked.rows())) {
            self.open_comment(&picked.path, anchor, window, cx);
        }
    }

    fn comment_on_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((key, range)) = selected_change() else { return };
        clear_selection();
        let mut diffs = self.inspector_snap.diffs.iter();
        let Some((path, rows)) = diffs.find(|(path, _)| code_key(path) == *key) else { return };
        let picked = selected_rows(rows, &range);
        let anchor = picked.and_then(|picked| Anchor::new(&lines_of(rows), picked));
        if let Some(anchor) = anchor {
            self.open_comment(&path.clone(), anchor, window, cx);
        }
    }

    fn open_comment(&mut self, path: &Path, anchor: Anchor, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.active_pane().filter(|_| self.can_review()) else { return };
        let file = path.strip_prefix(&pane.cwd).unwrap_or(path).to_string_lossy().into_owned();
        // What is being written already isn't lost.
        self.settle_comment(cx);
        let comment = DraftComment {
            id: short_id(),
            path: path.to_path_buf(),
            file,
            anchor,
            text: String::new(),
            at: chrono::Utc::now().timestamp_millis(),
            went_with: None,
        };
        let id = comment.id.clone();
        let Some(draft) = self.reviews.draft_mut() else { return };
        draft.open = Some(OpenComment { comment, is_new: true, written: String::new() });
        self.reviews.turn(said_key(&id), false);
        self.unfold_comment(id, window, cx);
    }

    fn edit_comment(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.settle_comment(cx);
        let Some(draft) = self.reviews.draft_mut() else { return };
        let Some(comment) = draft.comments.iter().find(|c| c.id == id).cloned() else { return };
        let written = comment.text.clone();
        draft.open = Some(OpenComment { comment, is_new: false, written });
        self.reviews.turn(said_key(id), false);
        self.unfold_comment(id.to_string(), window, cx);
    }

    fn unfold_comment(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.fill_review_fields(cx);
        self.reviews.previewed.retain(|field| *field != Field::Comment);
        self.reviews.asks_to_discard = false;
        self.reviews.jump = None;
        // It has to be there folded for a frame to unfold from.
        self.reviews.turn(box_key(&id), false);
        cx.on_next_frame(window, move |app, _, cx| {
            let open = app.reviews.draft().and_then(|d| d.open.as_ref());
            if open.is_some_and(|open| open.comment.id == id) {
                app.reviews.turn(box_key(&id), true);
                app.reviews.look.set(Look::lasting(REVEAL_CLOSE));
                cx.notify();
            }
        });
        self.focus_review_field(Field::Comment, window, cx);
        cx.notify();
    }

    /// Adds what is being written, or lets go of it if that is nothing.
    fn settle_comment(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.reviews.draft_mut() else { return };
        let is_empty = draft.open.as_ref().is_none_or(|open| open.written.trim().is_empty());
        if is_empty { self.close_comment(cx) } else { self.add_comment(cx) }
    }

    fn add_comment(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.reviews.draft_mut() else { return };
        // An empty one is left by cancelling it.
        if draft.open.as_ref().is_none_or(|open| open.written.trim().is_empty()) {
            return;
        }
        let Some(id) = draft.settle() else { return };
        self.reviews.asks_to_discard = false;
        self.reviews.turn(box_key(&id), false);
        self.reviews.turn(said_key(&id), true);
        self.fill_review_fields(cx);
        cx.notify();
    }

    /// Escape is meant for the comment, and not for something else that takes keys.
    pub(super) fn is_comment_in_hand(&self, window: &Window, cx: &Context<Self>) -> bool {
        let field = self.reviews.comment_input.read(cx).focus_handle(cx);
        self.shows_changes()
            && self.reviews.page.is_none()
            && self.reviews.draft().is_some_and(|draft| draft.open.is_some())
            && (field.is_focused(window) || !self.any_text_surface_focused(window, cx))
    }

    /// Closes the comment that is being written, but asks first if something would be lost.
    pub(super) fn leave_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.reviews.draft().and_then(|draft| draft.open.as_ref());
        let Some(open) = open else { return };
        let written = open.written.trim();
        if written.is_empty() || written == open.comment.text {
            self.close_comment(cx);
        } else {
            // Pressed again it goes on, so that nothing is lost by pressing it twice.
            self.reviews.asks_to_discard = !self.reviews.asks_to_discard;
            self.focus_review_field(Field::Comment, window, cx);
        }
        cx.notify();
    }

    fn close_comment(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.reviews.draft_mut().and_then(|draft| draft.open.take()) else { return };
        self.reviews.asks_to_discard = false;
        if open.is_new {
            self.reviews.fold_away(DraftComment { text: open.written, ..open.comment });
        } else {
            self.reviews.turn(box_key(&open.comment.id), false);
            self.reviews.turn(said_key(&open.comment.id), true);
        }
        self.fill_review_fields(cx);
        cx.notify();
    }

    fn delete_comment(&mut self, id: &str) {
        let Some(draft) = self.reviews.draft_mut() else { return };
        let Some(at) = draft.comments.iter().position(|c| c.id == id) else { return };
        let comment = draft.comments.remove(at);
        self.reviews.fold_away(comment);
        self.reviews.settle_trouble();
    }

    /// The fields of the panel keep the keyboard when it is folded or something else is in it.
    pub(super) fn is_in_hidden_review_field(&self, window: &Window, cx: &Context<Self>) -> bool {
        let there = self.shows_changes()
            && self.reviews.page.is_none()
            && self.active_modal == ActiveModal::None
            && self.can_review();
        let draft = self.reviews.draft();
        let writes = there && draft.is_some_and(|draft| draft.open.is_some());
        let sums_up = there && self.reviews.is_form_open();
        let has = |input: &Entity<KarasTextInput>| input.read(cx).focus_handle(cx).is_focused(window);
        has(&self.reviews.comment_input) && !writes || has(&self.reviews.opinion_input) && !sums_up
    }

    // ---- Sending ----

    /// The queued review of the open session that is being changed.
    pub(super) fn edited_review(&self) -> Option<&str> {
        self.reviews.edited(self.active_pane_id.as_ref()?)
    }

    /// Sends all comments of the open session as one message, or saves the queued review that is
    /// being changed.
    pub(super) fn submit_review(&mut self, cx: &mut Context<Self>) {
        self.submit_review_then(false, cx);
    }

    /// `sends`: a queued review goes at once, before its turn.
    pub(super) fn submit_review_then(&mut self, sends: bool, cx: &mut Context<Self>) {
        let Some(pane) = self.active_pane().cloned().filter(|_| self.can_review()) else { return };
        if self.reviews.preparing.is_some() {
            return;
        }
        self.settle_comment(cx);
        let edited = self.edited_review().map(str::to_string);
        if !self.reviews.draft().is_some_and(ReviewDraft::can_go) {
            let empty = tr(
                self.lang,
                "There is nothing to say yet. Write something, comment on the code, or approve.",
                "还没有内容。写点意见，或在代码上评论，或选择批准。",
            );
            self.reviews.trouble = Some(empty.to_string());
            return cx.notify();
        }
        let comments = self.reviews.draft().into_iter().flat_map(|draft| &draft.comments);
        // The agent may have gone on with the code since it was last looked at.
        let paths: HashSet<_> = comments.map(|c| c.path.clone()).collect();
        if edited.is_none() && self.review_must_wait(&pane, cx) {
            return;
        }
        self.reviews.trouble = None;
        self.reviews.preparing = Some(pane.id.clone());
        cx.notify();
        let dark = self.theme.dark;
        cx.spawn(async move |this, cx| {
            let read = move || -> HashMap<_, _> {
                paths.into_iter().map(|path| (path.clone(), load_diff(&path, dark))).collect()
            };
            let now = cx.background_executor().spawn(async move { read() }).await;
            let _ = this.update(cx, |app, cx| {
                app.reviews.preparing = None;
                // Editing may have been cancelled meanwhile, and then this is another draft.
                let is_same = app.active_pane_id.as_ref() == Some(&pane.id)
                    && app.edited_review() == edited.as_deref();
                if is_same && app.send_review(&now, cx) && sends && let Some(queued) = edited {
                    app.send_queued_now(&queued, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A question of the session would take the message for its answer. Says so if there is one.
    fn review_must_wait(&mut self, pane: &HerdrPane, cx: &mut Context<Self>) -> bool {
        if !asks(pane) {
            return false;
        }
        let why = tr(
            self.lang,
            "Not sent: the agent asks something. Answer it first, then submit again.",
            "还没有提交：智能体正在等你回答问题。先回答，再点提交。",
        );
        self.reviews.trouble = Some(why.to_string());
        cx.notify();
        true
    }

    /// As the panel lists them, by where their code is `now`.
    fn put_in_order(&self, comments: &mut [DraftComment], now: &HashMap<PathBuf, Vec<CodeRow>>) {
        let changes = self.inspector_snap.repos.iter().flat_map(|repo| &repo.changes);
        let files = changes.map(|change| &change.path).chain(comments.iter().map(|c| &c.path));
        let files: Vec<PathBuf> = files.cloned().collect();
        comments.sort_by_cached_key(|comment| {
            let lines = now.get(&comment.path).map(|rows| lines_of(rows));
            let at = lines.and_then(|lines| comment.anchor.find(&lines));
            (files.iter().position(|f| *f == comment.path), at.map_or(usize::MAX, |at| *at.end()))
        });
    }

    /// Whether it went on its way, or to its place in the queue.
    fn send_review(&mut self, now: &HashMap<PathBuf, Vec<CodeRow>>, cx: &mut Context<Self>) -> bool {
        // It ended or asks something by now.
        let Some(pane) = self.active_pane().filter(|_| self.can_review()).cloned() else { return false };
        let is_queued = self.edited_review().is_some();
        if !is_queued && self.review_must_wait(&pane, cx) {
            return false;
        }
        let Some(mut draft) = self.reviews.draft().filter(|draft| draft.can_go()).cloned() else {
            return false;
        };
        // What was begun meanwhile isn't part of it.
        let open = draft.open.take().map(|open| OpenComment { is_new: true, ..open });
        self.put_in_order(&mut draft.comments, now);
        let id = short_id();
        let review = draft.review(&id, |comment| {
            let Some(rows) = now.get(&comment.path) else {
                // Added just now.
                return Some(comment.anchor.lines.clone());
            };
            let lines = lines_of(rows);
            let at = comment.anchor.find(&lines)?;
            Some(lines[at].iter().flatten().map(|line| line.to_line()).collect())
        });
        let places = draft.comments.iter().map(|c| (c.path.clone(), c.anchor.clone())).collect();
        let sent = SentReview {
            review,
            at: 0,
            pane: pane.id.clone(),
            session: pane.session_id.clone(),
            places,
            pictures: Vec::new(),
            follows: None,
        };
        let out = Outgoing { draft, sent };
        let waits = is_queued || self.has_to_wait(&pane);
        if waits {
            let edited = self.edited_review().map(str::to_string);
            let put = out.queued(edited, self.lang).and_then(|message| match is_queued {
                true => self.outbox.save(&pane.address, Editor::Window, message),
                false => self.outbox.post(&pane.address, message),
            });
            if let Err(err) = put {
                // It is in the panel still.
                let failed = tr(self.lang, "The review isn't submitted", "评审没有提交");
                self.show_error(failed, &err, cx);
                return false;
            }
        }
        self.close_review_form_with(out.draft.clone(), cx);
        let mut next = self.reviews.edits.remove(&pane.id).map(|edit| edit.draft).unwrap_or_default();
        if open.is_some() {
            next.put_before(ReviewDraft { open, ..ReviewDraft::default() });
        }
        self.show_other_draft(&pane.id, next, cx);
        if !is_queued {
            self.scroll_chat_to_bottom();
        }
        if !waits {
            let message = out.sent.review.message();
            self.reviews.out.push(out);
            self.send_message(&pane.address, message, Vec::new(), Origin::Review, cx);
        }
        true
    }

    /// Has the panel show `next` in place of the draft of this session, which it gives back.
    fn show_other_draft(&mut self, pane_id: &str, next: ReviewDraft, cx: &mut Context<Self>) -> ReviewDraft {
        let was = std::mem::take(self.reviews.drafts.entry(pane_id.to_string()).or_default());
        let is_shown = self.reviews.shown_for.as_deref() == Some(pane_id);
        if is_shown {
            let new = was.open.iter().filter(|open| open.is_new).map(|open| &open.comment);
            for comment in was.comments.iter().chain(new) {
                self.reviews.fold_away(comment.clone());
            }
            for comment in &next.comments {
                self.reviews.gone.retain(|(gone, _)| gone.id != comment.id);
                self.reviews.turn(said_key(&comment.id), true);
            }
            if let Some(open) = &next.open {
                self.reviews.gone.retain(|(gone, _)| gone.id != open.comment.id);
                self.reviews.turn(said_key(&open.comment.id), false);
                self.reviews.turn(box_key(&open.comment.id), true);
            }
        }
        self.reviews.drafts.insert(pane_id.to_string(), next);
        if is_shown {
            self.reviews.asks_to_discard = false;
            self.reviews.trouble = None;
            self.fill_review_fields(cx);
        }
        was
    }

    /// The session has the review that this message is.
    pub(super) fn note_review_sent(&mut self, message: &str) {
        let review = Review::read(message);
        if let Some(out) = review.and_then(|review| self.reviews.take_out(&review.id)) {
            self.keep_review(out);
        }
    }

    /// The session has this message from the queue, which may be a review.
    pub(super) fn keep_queued_review(&mut self, message: &Queued) {
        if let Ok(out) = Outgoing::of(message) {
            self.keep_review(out);
        }
    }

    pub(super) fn keep_review(&mut self, out: Outgoing) {
        let sent = SentReview { at: chrono::Utc::now().timestamp_millis(), ..out.sent };
        if !sent.pictures.is_empty() {
            self.notes.sent.insert(sent.review.id.clone(), sent.shown());
        }
        keep_sent(&mut self.reviews.history, sent);
        // It is logged if this fails. The conversation has it all the same.
        let _ = save_state(REVIEW_HISTORY_FILE, &self.reviews.history);
    }

    /// Puts the comments of a review back that wasn't sent.
    pub(super) fn review_came_back(&mut self, message: &str, cx: &mut Context<Self>) {
        let Some(review) = Review::read(message) else { return };
        let Some(out) = self.reviews.take_out(&review.id) else { return };
        let pane_id = out.sent.pane;
        let is_shown = self.reviews.shown_for.as_ref() == Some(&pane_id)
            && !self.reviews.edits.contains_key(&pane_id);
        if is_shown {
            for comment in &out.draft.comments {
                self.reviews.gone.retain(|(gone, _)| gone.id != comment.id);
                self.reviews.turn(said_key(&comment.id), true);
            }
        }
        self.reviews.own_draft(&pane_id).take_back(out.draft, &review.id);
        if is_shown {
            let failed = tr(
                self.lang,
                "Not sent. Your comments are still here, submit them again.",
                "没有发出去。评论都还在，可以再次提交。",
            );
            self.reviews.trouble = Some(failed.to_string());
            self.fill_review_fields(cx);
        }
        cx.notify();
    }

    /// Takes a queued review of the open session into the panel to change it. `false` if it is
    /// another message.
    pub(super) fn edit_queued_review(&mut self, queued: &str, cx: &mut Context<Self>) -> bool {
        let is_it = |q: &Queued| q.id == queued && ComposerDraft::of(q).is_none();
        if !self.queue_view().waiting.iter().any(is_it) {
            return false;
        }
        let Some(pane_id) = self.active_pane_id.clone() else { return true };
        if self.edited_review().is_some_and(|edited| edited != queued) {
            let first = tr(
                self.lang,
                "Save or cancel the queued review you are editing first",
                "请先保存或取消正在编辑的评审",
            );
            self.flash_banner(first.to_string(), cx);
        } else if self.edited_review().is_none() {
            let address = address_in(&pane_id);
            // It may just have been sent.
            let taken = self.outbox.edit(address, queued, Editor::Window).and_then(|q| Outgoing::of(&q));
            let out = match taken {
                Ok(out) => out,
                Err(err) => {
                    self.outbox.leave(address, queued, Editor::Window);
                    let failed = tr(self.lang, "It can't be edited now", "现在不能编辑这条消息");
                    self.show_error(failed, &err, cx);
                    return true;
                }
            };
            let mut changed = ReviewDraft::default();
            changed.take_back(out.draft.clone(), &out.sent.review.id);
            let draft = self.show_other_draft(&pane_id, changed, cx);
            let edit = ReviewEdit { queued: queued.to_string(), was: out.draft, draft };
            self.reviews.edits.insert(pane_id, edit);
        }
        self.show_changes(cx);
        cx.notify();
        true
    }

    /// Leaves the queued review as it was, and shows what was being written before.
    pub(super) fn leave_review_edit(&mut self, cx: &mut Context<Self>) {
        let Some(pane_id) = self.active_pane_id.clone() else { return };
        if let Some(queued) = self.reviews.edited(&pane_id) {
            self.outbox.leave(address_in(&pane_id), queued, Editor::Window);
            self.drop_review_edit(&pane_id, cx);
        }
    }

    /// Drops what became of a queued review of `pane_id`, and shows what was being written before.
    pub(super) fn drop_review_edit(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if let Some(edit) = self.reviews.edits.remove(pane_id) {
            self.show_other_draft(pane_id, edit.draft, cx);
            cx.notify();
        }
    }

    /// Sending may seem to fail although the session got it. What its transcript has isn't sent again.
    pub(super) fn note_reviews_read(&mut self, cx: &mut Context<Self>) {
        let Some(pane_id) = self.feed.pane_id.clone() else { return };
        let edit = self.reviews.edits.get(&pane_id).map(|edit| &edit.draft);
        let mut drafts = self.reviews.drafts.get(&pane_id).into_iter().chain(edit);
        let came_back = drafts
            .any(|d| d.went_with.is_some() || d.comments.iter().any(|c| c.went_with.is_some()));
        let mut waiting = self.outbox.view(address_in(&pane_id)).waiting;
        waiting.retain(|q| q.extra.is_some());
        if !came_back && waiting.is_empty() {
            return;
        }
        let items = self.feed.snapshot.items.iter();
        let read: Vec<(Arc<Review>, String)> = items
            .filter_map(|item| match &item.kind {
                ChatItemKind::User { review: Some(review), .. } => Some((review.clone(), item.time.clone())),
                _ => None,
            })
            .collect();
        for (review, time) in read {
            let waits = waiting.iter();
            let waits = waits.filter(|q| Review::read(&q.text).is_some_and(|r| r.id == review.id));
            for waits in waits {
                let Some(message) = self.outbox.take_back(address_in(&pane_id), &waits.id) else { continue };
                self.keep_queued_review(&message);
                if self.reviews.edited(&pane_id) == Some(&message.id) {
                    // What was changed about it is still to be said.
                    let edit = self.reviews.edits.remove(&pane_id);
                    let mut draft = edit.map(|edit| edit.draft).unwrap_or_default();
                    draft.put_before(self.reviews.drafts.remove(&pane_id).unwrap_or_default());
                    self.reviews.drafts.insert(pane_id.clone(), draft);
                }
            }
            let draft = self.reviews.own_draft(&pane_id);
            let there = |c: &&DraftComment| c.went_with.as_deref() == Some(&review.id);
            let places = draft.comments.iter().filter(there);
            let places: Vec<_> = places.map(|c| (c.path.clone(), c.anchor.clone())).collect();
            if !draft.arrived(&review) {
                continue;
            }
            // Only if all of it is still known where it was.
            let places = if places.len() == review.comments.len() { places } else { Vec::new() };
            let at = chrono::DateTime::parse_from_rfc3339(&time).map(|at| at.timestamp_millis());
            let sent = SentReview {
                review: (*review).clone(),
                at: at.unwrap_or_else(|_| chrono::Utc::now().timestamp_millis()),
                pane: pane_id.clone(),
                session: self.active_pane().map(|p| p.session_id.clone()).unwrap_or_default(),
                places,
                pictures: Vec::new(),
                follows: None,
            };
            keep_sent(&mut self.reviews.history, sent);
            let _ = save_state(REVIEW_HISTORY_FILE, &self.reviews.history);
            if self.reviews.shown_for.as_ref() == Some(&pane_id) {
                self.reviews.trouble = None;
                self.fill_review_fields(cx);
            }
        }
    }

    /// Everything written for a session that ended, with the comments that weren't sent.
    pub(super) fn unsent_words(&self, key: &str, cx: &Context<Self>) -> ComposerDraft {
        let mut words = self.unsent(key, cx);
        let mut draft = self.reviews.unsent(key, &self.outbox.view(address_in(key)).waiting);
        draft.settle();
        if draft.comments.is_empty() {
            words.append(&draft.opinion, &[]);
        } else {
            words.append(&draft.review("", |c| Some(c.anchor.lines.clone())).plain(), &[]);
        }
        words
    }

    // ---- Looking back ----

    fn show_changes(&mut self, cx: &mut Context<Self>) {
        self.inspector_open = true;
        self.inspector_tab = InspectorTab::Changes;
        self.reviews.page = None;
        self.refresh_inspector(cx);
    }

    /// Shows the code of a comment among the changes, or how it was if it isn't there any more.
    fn go_to_comment(&mut self, review: &Arc<Review>, at: usize, cx: &mut Context<Self>) {
        let (Some(pane), Some(comment)) = (self.active_pane(), review.comments.get(at)) else { return };
        let known = self.reviews.history.iter().find(|sent| sent.review.id == review.id);
        // Only the message is left of it, if it was sent from elsewhere or long ago.
        let sent = known.cloned().unwrap_or_else(|| SentReview {
            review: (**review).clone(),
            at: 0,
            pane: pane.id.clone(),
            session: pane.session_id.clone(),
            places: Vec::new(),
            pictures: Vec::new(),
            follows: None,
        });
        let (path, anchor) = sent.places.get(at).cloned().unwrap_or_else(|| {
            let path = Path::new(pane.local_folder().unwrap_or(&pane.cwd)).join(&comment.file);
            (path, Anchor::alone(comment.lines.clone()))
        });
        self.inspector_open = true;
        self.inspector_tab = InspectorTab::Changes;
        // Read with the others, but not unfolded before it is known to be of use.
        let was_open = self.inspector_diffs_open.get(&change_key(&path)).copied();
        self.inspector_diffs_open.insert(change_key(&path), (true, Instant::now()));
        let then = move |app: &mut Self, cx: &mut Context<Self>| {
            let snap = &app.inspector_snap;
            let is_change = snap.repos.iter().any(|repo| repo.changes.iter().any(|c| c.path == path));
            let rows = snap.diffs.get(&path).filter(|_| is_change);
            let Some(rows) = rows.and_then(|rows| anchor.find(&lines_of(rows))) else {
                match was_open {
                    Some(was) => app.inspector_diffs_open.insert(change_key(&path), was),
                    None => app.inspector_diffs_open.remove(&change_key(&path)),
                };
                return app.show_review_page(ReviewPage::Sent { sent: Box::new(sent), missing: Some(at) });
            };
            if app.reviews.page.take().is_some() {
                app.reviews.scroll = ScrollHandle::new();
            }
            let seq = app.reviews.jump.as_ref().map_or(0, |jump| jump.seq + 1);
            app.reviews.jump = Some(Jump { path, rows, seq, since: Instant::now() });
            app.reviews.look.set(Look::lasting(REVEAL_CLOSE + Duration::from_millis(200)));
            cx.notify();
        };
        self.refresh_inspector_then(then, cx);
    }
}

pub(super) fn short_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..8].to_string()
}
