//! Changing a message that waits for its turn, in the composer. It keeps its place in the queue
//! meanwhile, and neither it nor what is behind it goes to the session by itself.

use gpui::{Context, Focusable, Window};
use karas_core::i18n::tr;

use super::KarasApp;
use crate::chat_view::{ActiveSurface, PendingAttachment};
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
        if self.edited() != Some(id) {
            if !self.save_edit(cx) {
                return;
            }
            // It may just have been sent.
            if let Some(queued) = self.queue().iter().find(|q| q.id == id).cloned() {
                self.dictation = None;
                let mut draft = self.composer_mem.take_draft(&pane_id);
                draft.append(self.composer_input.read(cx).text(), &self.attachments);
                self.queue_edits.insert(pane_id, QueueEdit { id: queued.id, draft });
                let mut text = queued.text;
                if extract_at_mention_query(&text).is_some() {
                    // Or enter would pick a file for the mention at its end instead of saving.
                    text.push(' ');
                }
                self.attachments = queued.attachments;
                self.composer_input.update(cx, |input, cx| input.set_text(text, cx));
            }
            self.send_queued(cx);
        }
        let composer = self.composer_input.read(cx).focus_handle(cx);
        window.focus(&composer, cx);
        cx.notify();
    }

    /// Takes the last queued message, or the one before the one that is being changed.
    pub(super) fn edit_previous_queued(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_composer_shown() {
            return;
        }
        let queue = self.queue();
        let at = queue.iter().position(|q| Some(q.id.as_str()) == self.edited());
        let before = at.and_then(|at| at.checked_sub(1)).and_then(|at| queue.get(at));
        if let Some(id) = before.or(queue.last()).map(|q| q.id.clone()) {
            self.edit_queued(&id, window, cx);
        }
    }

    /// Puts the changed message in its place in the queue, if one is being changed. `false` if
    /// there is nothing left of it, and it is still being changed.
    pub(super) fn save_edit(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.edited().map(str::to_string) else { return true };
        let text = self.composer_input.read(cx).text().trim().to_string();
        if text.is_empty() && self.attachments.is_empty() {
            let empty = tr(
                self.lang,
                "An empty message can't be saved. Esc cancels, × removes it from the queue",
                "内容为空，无法保存。按 Esc 取消编辑，或点 × 从队列中删除",
            );
            self.flash_banner(empty.to_string(), cx);
            return false;
        }
        let attachments = std::mem::take(&mut self.attachments);
        let queue = self.active_pane_id.as_ref().and_then(|p| self.queued_prompts.get_mut(p));
        if let Some(queued) = queue.into_iter().flatten().find(|q| q.id == id) {
            queued.text = text;
            queued.attachments = attachments;
        }
        self.leave_edit(cx);
        true
    }

    /// Leaves the message as it was.
    pub(super) fn cancel_edit(&mut self, cx: &mut Context<Self>) {
        self.leave_edit(cx);
        self.send_queued(cx);
    }

    /// Gives the composer back what was being written before.
    pub(super) fn leave_edit(&mut self, cx: &mut Context<Self>) {
        let edit = self.active_pane_id.as_ref().and_then(|id| self.queue_edits.remove(id));
        let Some(QueueEdit { draft, .. }) = edit else { return };
        self.dictation = None;
        self.attachments = draft.attachments;
        self.composer_input.update(cx, |input, cx| input.set_text(draft.text, cx));
        cx.notify();
    }

    /// Everything written for a session, or for a bot without one, that wasn't sent.
    pub(super) fn unsent(&self, key: &str, cx: &Context<Self>) -> ComposerDraft {
        let open = self.composer_key().as_deref() == Some(key);
        let shown = open.then(|| (self.composer_input.read(cx).text(), &self.attachments[..]));
        let stashed = self.composer_mem.drafts().get(key);
        let stashed = stashed.map(|d| (d.text.as_str(), &d.attachments[..]));
        let edit = self.queue_edits.get(key);
        // As it was, if nothing is left of it.
        let changed = shown
            .or(stashed)
            .filter(|(text, files)| !text.trim().is_empty() || !files.is_empty());

        let mut unsent = ComposerDraft::default();
        for queued in self.queued_prompts.get(key).into_iter().flatten() {
            let changed = changed.filter(|_| edit.is_some_and(|edit| edit.id == queued.id));
            let (text, files) = changed.unwrap_or((&queued.text, &queued.attachments));
            unsent.append(text, files);
        }
        if let Some(edit) = edit {
            unsent.append(&edit.draft.text, &edit.draft.attachments);
        } else {
            for (text, files) in stashed.into_iter().chain(shown) {
                unsent.append(text, files);
            }
        }
        unsent
    }

    /// Where files belong that were picked while `edited` was being changed in the composer of
    /// `key`, or a new message was written there. What was written then may be put away by now.
    pub(super) fn attachments_of(
        &mut self,
        key: Option<&str>,
        edited: Option<&str>,
    ) -> &mut Vec<PendingAttachment> {
        // A bot's composer goes on as that of the session it starts.
        let panes = &self.sessions.snapshot().panes;
        let key = key.filter(|key| panes.iter().any(|p| p.id == *key));
        let Some(key) = key else { return &mut self.attachments };
        let open = self.composer_key().as_deref() == Some(key);
        match self.queue_edits.get_mut(key) {
            Some(edit) if edited != Some(&edit.id) => &mut edit.draft.attachments,
            _ if open => &mut self.attachments,
            _ => self.composer_mem.attachments_mut(key),
        }
    }

    /// The commands the composer offers. What is typed into a queued message is for the agent.
    pub(super) fn slash_matches(&self, input: &str) -> Vec<&'static Def> {
        if self.edited().is_some() { Vec::new() } else { matching_slash_commands(input) }
    }
}
