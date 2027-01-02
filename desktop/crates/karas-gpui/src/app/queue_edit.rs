//! Taking a message back that waits for its turn: it leaves the queue and is a draft like any other.
//! And what is written for a session, whether it is open or not.

use anyhow::Context as _;
use gpui::{Context, Focusable, Window};
use karas_core::bots::workspace::KarasProfileSession;
use karas_core::review::review_drafts::{Base, NotedPicture};
use karas_core::sessions::outbox::{Attachment, Queued};
use karas_core::system::config::save_state;
use karas_core::system::i18n::tr;

use super::{DRAFTS_FILE, KarasApp, address_in};
use crate::chat::composer_extras::{ComposerDraft, extract_at_mention_query};
use crate::chat::header::ActiveSurface;

impl KarasApp {
    fn is_composer_shown(&self) -> bool {
        !self.topics.is_shown()
            && matches!(self.shown_surface(), ActiveSurface::Chat | ActiveSurface::Split)
            && self.active_pane().is_some_and(|p| p.ended.is_none())
    }

    /// Takes a queued message of the open session into the composer, before what is written there.
    pub(super) fn edit_queued(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane_id) = self.active_pane_id.clone() else { return };
        // A review is changed where it was written.
        if self.edit_queued_review(id, cx) {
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
        let mut drafts = self.drafts_to_keep(cx);
        let keep = |queued: &Queued| {
            let mut draft = ComposerDraft::of(queued).context("it is no message for the composer")?;
            draft.append_draft(drafts.remove(&pane_id).unwrap_or_default());
            drafts.insert(pane_id.clone(), draft);
            save_state(DRAFTS_FILE, &drafts)
        };
        // It may just have been sent, or be in someone's hands elsewhere.
        let queued = match self.outbox.take_out(address_in(&pane_id), id, keep) {
            Ok(queued) => queued,
            Err(err) => {
                let failed = tr(self.lang, "It can't be edited now", "现在不能编辑这条消息");
                return self.show_error(self.about_open(), failed, &err, cx);
            }
        };
        self.saved_drafts = drafts;
        self.dictation = None;
        // Or the next step through what was sent would take its place.
        self.composer_mem.stop_looking_back(&pane_id);
        let mut draft = ComposerDraft::of(&queued).unwrap_or_default();
        draft.append_draft(self.take_composer(cx));
        if extract_at_mention_query(&draft.text).is_some() {
            // Or enter would pick a file for the mention at its end instead of sending.
            draft.text.push(' ');
        }
        self.fill_composer(draft, cx);
        let composer = self.composer_input.read(cx).focus_handle(cx);
        window.focus(&composer, cx);
        cx.notify();
    }

    /// Takes a message into the composer of its session that was stopped on its way there. One that can't
    /// be changed here stays in the queue, which is held.
    pub(super) fn take_stopped(&mut self, address: &str, id: &str, cx: &mut Context<Self>) {
        let pane_id = format!("hc:{address}");
        let message = self.outbox.view(address).waiting.into_iter().find(|q| q.id == id && q.can_change());
        let Some(message) = message else { return };
        let Some(draft) = ComposerDraft::of(&message) else {
            if self.active_pane_id.as_ref() == Some(&pane_id) {
                self.edit_queued_review(id, cx);
            }
            return;
        };
        if self.outbox.take_out(address, id, |_| Ok(())).is_ok() {
            self.put_back_draft(&pane_id, draft, cx);
            let back = tr(self.lang, "Not sent, your message is back", "没有发出去，内容已放回");
            self.flash_banner(back.to_string(), cx);
        }
    }

    /// Takes the last queued message. `false` if none of them can be taken.
    pub(super) fn edit_last_queued(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.is_composer_shown() {
            return false;
        }
        let queue = self.queue_view().waiting;
        let last = queue.iter().rev().find(|q| q.can_change());
        last.inspect(|last| self.edit_queued(&last.id, window, cx)).is_some()
    }

    /// Everything written for a session, or for a bot without one, that wasn't sent.
    pub(super) fn unsent(&self, key: &str, cx: &Context<Self>) -> ComposerDraft {
        let mut unsent = ComposerDraft::default();
        // The panel takes back the reviews of code.
        for queued in self.outbox.view(address_in(key)).waiting.iter().filter_map(ComposerDraft::of) {
            unsent.append_draft(queued);
        }
        unsent.append_draft(self.composed(key, cx));
        unsent
    }

    /// What of that isn't in the queue.
    pub(super) fn written(&self, key: &str, cx: &Context<Self>) -> ComposerDraft {
        let mut written = self.notes.leaving(key);
        written.append_draft(self.composed(key, cx));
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

    /// Where files belong that were picked in the composer of `key`. What was written there may be put
    /// away by now.
    pub(super) fn attachments_of(&mut self, key: Option<&str>) -> &mut Vec<Attachment> {
        // A bot's composer goes on as that of the session it starts.
        let panes = &self.sessions.snapshot().panes;
        let key = key.filter(|key| panes.iter().any(|p| p.id == *key));
        let Some(key) = key else { return &mut self.attachments };
        match self.composer_key().as_deref() == Some(key) {
            true => &mut self.attachments,
            false => &mut self.composer_mem.draft_mut(key).attachments,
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
}
