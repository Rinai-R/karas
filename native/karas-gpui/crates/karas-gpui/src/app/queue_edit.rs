//! Changing a message that waits for its turn, in the composer. It keeps its place in the queue
//! meanwhile, and neither it nor what is behind it goes to the session by itself.

use gpui::{Context, Focusable, Window};
use karas_core::i18n::tr;
use karas_core::outbox::{Attachment, Editor, Queued};
use karas_core::review_drafts::{Base, NotedPicture};
use karas_core::workspace::KarasProfileSession;

use super::{KarasApp, address_in};
use crate::chat_view::ActiveSurface;
use crate::command::{Def, matching_slash_commands};
use crate::composer_extras::{ComposerDraft, extract_at_mention_query};

/// While it lasts the composer has the message as it is being changed.
pub(super) struct QueueEdit {
    /// The queued message, which stays as it was until the change is saved.
    pub(super) id: String,
    /// What was being written before, which comes back afterwards.
    pub(super) draft: ComposerDraft,
}

impl KarasApp {
    /// The queued message of the open session that is being changed.
    pub(super) fn edited(&self) -> Option<&str> {
        let edit = self.queue_edits.get(self.active_pane_id.as_ref()?)?;
        Some(&edit.id)
    }

    fn is_composer_shown(&self) -> bool {
        !self.topics.is_shown()
            && matches!(self.shown_surface(), ActiveSurface::Chat | ActiveSurface::Split)
            && self.active_pane().is_some_and(|p| p.ended.is_none())
    }

    /// Escape is meant for the change, and not for something else that takes keys.
    pub(super) fn is_edit_in_hand(&self, window: &Window, cx: &Context<Self>) -> bool {
        let composer = self.composer_input.read(cx).focus_handle(cx);
        self.edited().is_some()
            && self.is_composer_shown()
            && (composer.is_focused(window) || !self.any_text_surface_focused(window, cx))
    }

    /// Takes a queued message of the open session into the composer. One that is being changed
    /// already is saved first.
    pub(super) fn edit_queued(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane_id) = self.active_pane_id.clone() else { return };
        // A review is changed where it was written.
        if self.edit_queued_review(id, cx) {
            return;
        }
        if self.notes.is_leaving(id) {
            return;
        }
        if self.queue_view().waiting.iter().any(|q| q.id == id && !q.can_change()) {
            let why = tr(
                self.lang,
                "Notes from the phone can't be edited here. You can send or remove them",
                "手机上写的批注不能在这里编辑，可以发送或删除",
            );
            return self.flash_banner(why.to_string(), cx);
        }
        if self.edited() != Some(id) {
            if !self.save_edit(cx) {
                return;
            }
            // It may just have been sent, or be in someone's hands elsewhere.
            match self.outbox.edit(address_in(&pane_id), id, Editor::Window) {
                Ok(queued) => self.take_for_edit(pane_id, queued, cx),
                Err(err) => {
                    let failed = tr(self.lang, "It can't be edited now", "现在不能编辑这条消息");
                    self.show_error(self.about_open(), failed, &err, cx);
                }
            }
        }
        let composer = self.composer_input.read(cx).focus_handle(cx);
        window.focus(&composer, cx);
        cx.notify();
    }

    fn take_for_edit(&mut self, pane_id: String, queued: Queued, cx: &mut Context<Self>) {
        let changed = ComposerDraft::of(&queued).unwrap_or_default();
        self.take_up_edit(&pane_id, queued.id, changed, cx);
    }

    /// Has the composer of `pane_id` change the queued message `id`, which is `changed` by now.
    pub(super) fn take_up_edit(
        &mut self,
        pane_id: &str,
        id: String,
        mut changed: ComposerDraft,
        cx: &mut Context<Self>,
    ) {
        let mut draft = self.composer_mem.take_draft(pane_id);
        let is_open = self.composer_key().as_deref() == Some(pane_id);
        if is_open {
            self.dictation = None;
            draft.append_draft(self.take_composer(cx));
        }
        self.queue_edits.insert(pane_id.to_string(), QueueEdit { id, draft });
        if !is_open {
            return self.composer_mem.save_draft(pane_id, changed);
        }
        if extract_at_mention_query(&changed.text).is_some() {
            // Or enter would pick a file for the mention at its end instead of saving.
            changed.text.push(' ');
        }
        self.fill_composer(changed, cx);
    }

    /// Takes the last queued message, or the one before the one that is being changed.
    pub(super) fn edit_previous_queued(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_composer_shown() {
            return;
        }
        let queue = self.queue_view().waiting;
        let changed = [self.edited(), self.edited_review()];
        let at = queue.iter().position(|q| changed.contains(&Some(q.id.as_str())));
        let can_change = |q: &&Queued| q.can_change();
        let before = at.and_then(|at| queue[..at].iter().rev().find(can_change));
        let last = queue.iter().rev().find(can_change).or(queue.last());
        if let Some(id) = before.or(last).map(|q| q.id.clone()) {
            self.edit_queued(&id, window, cx);
        }
    }

    /// Puts the changed message in its place in the queue, if one is being changed. `false` if
    /// there is nothing left of it, and it is still being changed.
    pub(super) fn save_edit(&mut self, cx: &mut Context<Self>) -> bool {
        self.save_edit_then(false, cx)
    }

    /// `sends`: one with notes goes before its turn once it is saved.
    pub(super) fn save_edit_then(&mut self, sends: bool, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.edited().map(str::to_string) else { return true };
        let mut draft = self.in_composer(cx);
        draft.settle();
        draft.text = draft.text.trim().to_string();
        if draft.is_empty() {
            let empty = tr(
                self.lang,
                "An empty message can't be saved. Esc cancels, × removes it from the queue",
                "内容为空，无法保存。按 Esc 取消编辑，或点 × 从队列中删除",
            );
            self.flash_banner(empty.to_string(), cx);
            return false;
        }
        if !draft.notes.is_empty() && let Some(pane_id) = self.active_pane_id.clone() {
            // It is held in the queue until its pictures are drawn.
            self.drop_edit(&pane_id, cx);
            self.send_notes(&pane_id, draft, Some((id, sends)), cx);
            return true;
        }
        let address = self.active_pane_id.as_deref().map(address_in).unwrap_or_default();
        let ComposerDraft { text, attachments, .. } = draft;
        let changed = Queued { id, text, attachments, ..Queued::default() };
        if let Err(err) = self.outbox.save(address, Editor::Window, changed) {
            // It is in the composer still.
            let failed = tr(self.lang, "The change isn't saved", "修改没有保存");
            self.show_error(self.about_open(), failed, &err, cx);
            return false;
        }
        self.leave_edit(cx);
        true
    }

    /// Leaves the message as it was.
    pub(super) fn cancel_edit(&mut self, cx: &mut Context<Self>) {
        self.leave_edit(cx);
    }

    /// Gives the composer back what was being written before.
    pub(super) fn leave_edit(&mut self, cx: &mut Context<Self>) {
        let Some(pane_id) = self.active_pane_id.clone() else { return };
        let Some(edit) = self.queue_edits.get(&pane_id) else { return };
        self.outbox.leave(address_in(&pane_id), &edit.id, Editor::Window);
        self.drop_edit(&pane_id, cx);
    }

    /// Drops what became of a queued message of `pane_id`, and leaves what was being written before.
    pub(super) fn drop_edit(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let Some(QueueEdit { draft, .. }) = self.queue_edits.remove(pane_id) else { return };
        if self.composer_key().as_deref() == Some(pane_id) {
            self.dictation = None;
            self.fill_composer(draft, cx);
        } else {
            self.composer_mem.save_draft(pane_id, draft);
        }
        cx.notify();
    }

    /// Everything written for a session, or for a bot without one, that wasn't sent.
    pub(super) fn unsent(&self, key: &str, cx: &Context<Self>) -> ComposerDraft {
        let changed = self.changed(key, cx);
        let mut unsent = ComposerDraft::default();
        let waiting = self.outbox.view(address_in(key)).waiting.into_iter();
        // The panel takes back the reviews of code.
        for (id, queued) in waiting.filter_map(|q| Some((q.id.clone(), ComposerDraft::of(&q)?))) {
            match &changed {
                Some((changed, new)) if *changed == id => unsent.append_draft(new.clone()),
                _ => unsent.append_draft(queued),
            }
        }
        unsent.append_draft(self.draft(key, cx));
        unsent
    }

    /// What of that isn't in the queue: a draft, and before it what became of a queued message that
    /// isn't saved yet.
    pub(super) fn written(&self, key: &str, cx: &Context<Self>) -> ComposerDraft {
        let mut written = self.notes.leaving(key);
        if let Some((id, new)) = self.changed(key, cx) {
            let waiting = self.outbox.view(address_in(key)).waiting;
            let old = waiting.iter().find(|q| q.id == id).and_then(ComposerDraft::of);
            let new = ComposerDraft { text: new.text.trim().to_string(), ..new };
            if old.as_ref() != Some(&new) {
                written.append_draft(new);
            }
        }
        written.append_draft(self.draft(key, cx));
        written
    }

    /// What the composer has for `key`, or had when it was put away.
    fn composed(&self, key: &str, cx: &Context<Self>) -> ComposerDraft {
        let mut composed = self.composer_mem.drafts().get(key).cloned().unwrap_or_default();
        if self.composer_key().as_deref() == Some(key) {
            composed.append_draft(self.in_composer(cx));
        }
        composed
    }

    /// The queued message of `key` that is being changed, as it is by now. None if nothing is left
    /// of it.
    fn changed(&self, key: &str, cx: &Context<Self>) -> Option<(String, ComposerDraft)> {
        let edit = self.queue_edits.get(key)?;
        let new = self.composed(key, cx);
        (!new.is_empty()).then(|| (edit.id.clone(), new))
    }

    fn draft(&self, key: &str, cx: &Context<Self>) -> ComposerDraft {
        match self.queue_edits.get(key) {
            Some(edit) => edit.draft.clone(),
            None => self.composed(key, cx),
        }
    }

    /// Where files belong that were picked while `edited` was being changed in the composer of
    /// `key`, or a new message was written there. What was written then may be put away by now.
    pub(super) fn attachments_of(
        &mut self,
        key: Option<&str>,
        edited: Option<&str>,
    ) -> &mut Vec<Attachment> {
        // A bot's composer goes on as that of the session it starts.
        let panes = &self.sessions.snapshot().panes;
        let key = key.filter(|key| panes.iter().any(|p| p.id == *key));
        let Some(key) = key else { return &mut self.attachments };
        let open = self.composer_key().as_deref() == Some(key);
        match self.queue_edits.get_mut(key) {
            Some(edit) if edited != Some(&edit.id) => &mut edit.draft.attachments,
            _ if open => &mut self.attachments,
            _ => &mut self.composer_mem.draft_mut(key).attachments,
        }
    }

    /// Whose composer has now what was written in that of `key`: a bot's goes on as that of the
    /// session it starts, and an archived session's as that of its new terminal. `None` if it is gone.
    pub(super) fn goes_on_as(&self, key: &str) -> Option<String> {
        if self.composer_key().as_deref() == Some(key) {
            return Some(key.to_string());
        }
        if let Some(bot) = key.strip_prefix("bot:") {
            let known = self.workspace.bots.iter().any(|b| b.id == bot).then(|| key.to_string());
            return self.partition.home_pane_by_bot.get(bot).cloned().or(known);
        }
        let of_it = |s: &&KarasProfileSession| KarasProfileSession::stand_in_id(&s.id) == key;
        let awake = match self.workspace.sessions.iter().find(of_it) {
            Some(record) if record.kept().is_some() => return Some(key.to_string()),
            Some(record) => format!("hc:{}", address_in(&record.address)),
            None => key.to_string(),
        };
        let panes = &self.sessions.snapshot().panes;
        panes.iter().any(|p| p.id == awake && p.ended.is_none()).then_some(awake)
    }

    /// Has `change` the notes that go with what is written for `key`, which is open or put away. It
    /// also gets what they change, if they were sent before.
    pub(super) fn with_notes<R>(
        &mut self,
        key: Option<&str>,
        change: impl FnOnce(&mut Vec<NotedPicture>, Option<&Base>) -> R,
    ) -> R {
        match key {
            Some(key) if self.composer_key().as_deref() != Some(key) => {
                let mut draft = self.composer_mem.take_draft(key);
                let done = change(&mut draft.notes, draft.follows.as_ref());
                self.composer_mem.save_draft(key, draft);
                done
            }
            _ => change(&mut self.notes.here, self.notes.follows.as_ref()),
        }
    }

    /// The commands the composer offers. What is typed into a queued message is for the agent.
    pub(super) fn slash_matches(&self, input: &str) -> Vec<&'static Def> {
        if self.edited().is_some() { Vec::new() } else { matching_slash_commands(input) }
    }
}
