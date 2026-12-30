//! What goes to sessions: messages, the ones that wait for their turn, and answers to questions.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use gpui::Context;
use karas_core::herdr::HerdrPane;
use karas_core::asks::ASKS;
use karas_core::i18n::tr;
pub(super) use karas_core::prompt::Answer;
use karas_core::message::{Message, is_media};
use karas_core::prompt::{PendingPrompt, answer_prompt, parse_screen_prompt};
use karas_core::triggers::Landed;

use super::KarasApp;
use super::launch::OFFLINE;
use crate::chat_view::PendingAttachment;
use crate::composer_extras::{ComposerDraft, QueuedPrompt};
use crate::sidebar::pane_needs_attention;

/// How long a session that was told something may take to be seen working on it.
const SEEN_WITHIN: Duration = Duration::from_secs(3);
/// A message that takes longer waits for what someone typed in the terminal and didn't send.
const HELD_UP: Duration = Duration::from_secs(10);

/// Where a message comes from, which is where it goes back to if it can't be sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Origin {
    Composer,
    Queue,
    SideChat,
    /// A form in a reply, by its key.
    Form(String),
    /// A run of a trigger. It keeps what became of it itself.
    Trigger(String),
}

#[derive(Default)]
pub(super) struct Sends {
    /// How many messages are on their way to a session, by address.
    under_way: HashMap<String, usize>,
    /// The turn a session was in when it was last told something, and until when to wait for it
    /// to be seen working.
    told: HashMap<String, (u64, Instant)>,
    /// Sessions that were stopped, or didn't take a message, while others waited. Those wait on
    /// until someone says so. By pane id.
    held: HashSet<String>,
}

impl Sends {
    pub(super) fn is_under_way(&self, address: &str) -> bool {
        self.under_way.contains_key(address)
    }

    /// The session has something to do that its status may not show yet.
    fn is_told(&self, pane: &HerdrPane) -> bool {
        self.is_under_way(&pane.address)
            || self
                .told
                .get(&pane.address)
                .is_some_and(|(turn, until)| pane.turns <= *turn && Instant::now() < *until)
    }

    fn landed(&mut self, address: &str) {
        if let Some(count) = self.under_way.get_mut(address) {
            *count -= 1;
            if *count == 0 {
                self.under_way.remove(address);
            }
        }
    }
}

/// A question on the screen of a session.
#[derive(Debug, Clone)]
pub(super) struct Asked {
    address: String,
    kind: String,
    pub(super) prompt: PendingPrompt,
}

impl Asked {
    pub(super) fn read(pane: &HerdrPane, screen: &str) -> Option<Self> {
        let prompt = parse_screen_prompt(screen, &pane.blocked_kind)?;
        Some(Self { address: pane.address.clone(), kind: pane.blocked_kind.clone(), prompt })
    }
}

/// It asks something, so a message would be taken for the answer.
fn asks(pane: &HerdrPane) -> bool {
    pane_needs_attention(pane) && pane.error.is_empty()
}

impl KarasApp {
    /// The question of the open session. The one of the session before may still be known.
    pub(super) fn asked(&self) -> Option<&Asked> {
        let open = self.active_pane()?;
        self.asked.as_ref().filter(|asked| asked.address == open.address)
    }

    /// The open session has a message that its status doesn't show yet, perhaps as it only starts.
    pub(super) fn is_open_told(&self) -> bool {
        self.active_pane().is_some_and(|pane| {
            let starts = || pane.is_new_conversation() && self.sent_message().is_some();
            !asks(pane) && (self.sends.is_told(pane) || starts())
        })
    }

    /// Answers the question of the open session, if it is still what its screen asks.
    pub(super) fn answer(&mut self, answer: Answer, cx: &mut Context<Self>) {
        let Some(asked) = self.asked().cloned() else { return };
        match answer {
            Answer::Option(at) if asked.prompt.is_multi_select() => {
                let options = self.asked.as_mut().map(|a| &mut a.prompt.options);
                if let Some(checked) =
                    options.and_then(|o| o.get_mut(at)).and_then(|o| o.checked.as_mut())
                {
                    *checked = !*checked;
                }
            }
            _ => self.asked = None,
        }
        cx.notify();
        let Some(client) = self.herdr.clone() else { return };
        cx.spawn(async move |this, cx| {
            let press = move || {
                let same = |now: &PendingPrompt| now.asks_the_same(&asked.prompt);
                answer_prompt(&client, &asked.address, &asked.kind, same, answer)
            };
            let pressed = cx.background_executor().spawn(async move { press() }).await;
            let _ = this.update(cx, |app, cx| match pressed {
                Ok(true) => {}
                Ok(false) => {
                    let changed = tr(
                        app.lang,
                        "The question has changed, so nothing was answered",
                        "问题已经变了，没有替你回答",
                    );
                    app.flash_banner(changed.to_string(), cx);
                }
                Err(err) => {
                    let failed = tr(app.lang, "The answer didn't get there", "回答没有送达");
                    app.show_error(failed, &err, cx);
                }
            });
        })
        .detach();
    }

    /// Sends what is in the composer, or saves it if it is a queued message that is being changed.
    pub(super) fn send_composer(&mut self, cx: &mut Context<Self>) {
        if self.edited().is_some() {
            if self.save_edit(cx) {
                self.send_queued(cx);
            }
            return;
        }
        let text = self.composer_input.read(cx).text().trim().to_string();
        if text.is_empty() && self.attachments.is_empty() {
            return;
        }
        let Some(pane) = self.active_pane().cloned() else {
            if let Some(bot) = self.active_bot_id.clone() {
                self.start_bot_chat(bot, text, cx);
            }
            return;
        };
        if pane.ended.is_some() {
            return;
        }
        self.dictation = None;
        if !text.is_empty() {
            self.composer_mem.push_history(&pane.id, text.clone());
        }
        let attachments = std::mem::take(&mut self.attachments);
        self.composer_input.update(cx, |inp, cx| inp.clear(cx));
        self.slash_idx = 0;
        self.file_mention_idx = 0;
        self.scroll_chat_to_bottom();
        cx.notify();

        let others_first = !self.is_queue_held() && !self.queue().is_empty();
        if pane.is_working() || asks(&pane) || self.sends.is_told(&pane) || others_first {
            let id = format!("q-{}", uuid::Uuid::new_v4());
            let queue = self.queued_prompts.entry(pane.id).or_default();
            queue.push(QueuedPrompt { id, text, attachments });
            return;
        }
        self.send_message(&pane.address, text, attachments, Origin::Composer, cx);
    }

    /// Sends a message to the session at `address`. If that fails it goes back to its origin.
    pub(super) fn send_message(
        &mut self,
        address: &str,
        text: String,
        mut attachments: Vec<PendingAttachment>,
        origin: Origin,
        cx: &mut Context<Self>,
    ) {
        let pane = self.sessions.snapshot().panes.iter().find(|p| p.address == address);
        let pane_id = pane.map_or_else(|| format!("hc:{address}"), |p| p.id.clone());
        let files = attachments.iter().map(|a| a.path.clone()).collect();
        let message = Message::new(pane, &text, files);
        if message.is_empty() {
            return;
        }
        let Some(client) = self.herdr.clone() else {
            if let Origin::Trigger(run) = origin {
                return self.trigger_landed(&run, Err(OFFLINE.into()), cx);
            }
            self.put_back(&pane_id, text, attachments, origin, cx);
            let offline = tr(self.lang, OFFLINE.0, OFFLINE.1).to_string();
            self.flash_banner(offline, cx);
            return;
        };
        self.note_sent(address, &message.shown());
        *self.sends.under_way.entry(address.to_string()).or_default() += 1;
        self.tell_when_held_up(address.to_string(), cx);

        let address = address.to_string();
        cx.spawn(async move |this, cx| {
            let to = address.clone();
            let send = async move {
                let (sent, pasted) = message.send(&client, &to);
                // The core doesn't tell of this question, or the message had waited for it.
                let asks = sent.as_ref().is_err_and(|err| err.downcast_ref() == Some(&ASKS));
                let screen = asks.then(|| client.read_screen(&to, 0).ok()).flatten();
                (sent, pasted, screen)
            };
            let (sent, pasted, screen) = cx.background_executor().spawn(send).await;
            let _ = this.update(cx, |app, cx| {
                app.sends.landed(&address);
                match sent {
                    Ok(turn) => {
                        if let Origin::Trigger(run) = &origin {
                            app.trigger_landed(run, Ok(Landed { address: address.clone(), turn }), cx);
                        }
                        app.sends.told.insert(address, (turn, Instant::now() + SEEN_WITHIN));
                        app.status_banner = None;
                    }
                    Err(err) if let Origin::Trigger(run) = &origin => {
                        app.sent.remove(&pane_id);
                        app.trigger_landed(run, Err(err), cx);
                    }
                    Err(err) => {
                        app.sent.remove(&pane_id);
                        // Those are in the agent's own input already and go with what is sent next.
                        attachments.retain(|a| !(pasted && is_media(&a.path)));
                        app.put_back(&pane_id, text, attachments, origin, cx);
                        let failed = tr(
                            app.lang,
                            "Not sent, your message is back",
                            "没有发出去，内容已放回",
                        );
                        app.show_error(failed, &err, cx);
                        if let Some((pane, screen)) = app.active_pane().zip(screen)
                            && pane.id == pane_id
                        {
                            app.asked = Asked::read(pane, &screen);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// herdr-core lets a person finish what they are typing in the terminal first.
    fn tell_when_held_up(&self, address: String, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HELD_UP).await;
            let _ = this.update(cx, |app, cx| {
                let open = app.active_pane().is_some_and(|p| p.address == address);
                if open && app.sends.is_under_way(&address) {
                    let waits = tr(
                        app.lang,
                        "Waiting for the text typed in the terminal to be sent or cleared",
                        "终端里还有没发出的内容，等它发出或清空后再发送",
                    );
                    app.status_banner = Some(waits.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Returns a message that wasn't sent to where it came from, before what was written since.
    fn put_back(
        &mut self,
        pane_id: &str,
        text: String,
        attachments: Vec<PendingAttachment>,
        origin: Origin,
        cx: &mut Context<Self>,
    ) {
        let mut draft = ComposerDraft { text, attachments };
        match origin {
            // The composer has a queued message now, which this is no part of.
            Origin::Composer if let Some(edit) = self.queue_edits.get_mut(pane_id) => {
                draft.append(&edit.draft.text, &edit.draft.attachments);
                edit.draft = draft;
            }
            Origin::Composer if self.composer_key().as_deref() == Some(pane_id) => {
                draft.append(self.composer_input.read(cx).text(), &self.attachments);
                self.attachments = draft.attachments;
                self.composer_input.update(cx, |inp, cx| inp.set_text(draft.text, cx));
            }
            Origin::Composer => {
                let later = self.composer_mem.take_draft(pane_id);
                draft.append(&later.text, &later.attachments);
                self.composer_mem.save_draft(pane_id, draft.text, draft.attachments);
            }
            Origin::Queue => {
                let id = format!("q-{}", uuid::Uuid::new_v4());
                let ComposerDraft { text, attachments } = draft;
                let queue = self.queued_prompts.entry(pane_id.to_string()).or_default();
                queue.insert(0, QueuedPrompt { id, text, attachments });
                self.sends.held.insert(pane_id.to_string());
            }
            Origin::SideChat => {
                self.side_pending.retain(|_, p| p.address.as_deref() != pane_id.strip_prefix("hc:"));
                draft.append(self.side_input.read(cx).text(), &[]);
                self.side_input.update(cx, |inp, cx| inp.set_text(draft.text, cx));
            }
            // It is filled in still and can be submitted again.
            Origin::Form(key) => {
                self.submitted_openui.remove(&key);
            }
            Origin::Trigger(_) => {}
        }
    }

    /// The messages that wait for the open session.
    pub(super) fn queue(&self) -> &[QueuedPrompt] {
        let id = self.active_pane_id.as_ref();
        id.and_then(|id| self.queued_prompts.get(id)).map_or(&[], Vec::as_slice)
    }

    pub(super) fn is_queue_held(&self) -> bool {
        self.active_pane_id.as_ref().is_some_and(|id| self.sends.held.contains(id))
    }

    fn take_queued(&mut self, pane_id: &str, id: &str) -> Option<QueuedPrompt> {
        let queue = self.queued_prompts.get_mut(pane_id)?;
        let taken = queue.iter().position(|q| q.id == id).map(|at| queue.remove(at));
        if queue.is_empty() {
            self.queued_prompts.remove(pane_id);
            self.sends.held.remove(pane_id);
        }
        taken
    }

    pub(super) fn remove_queued(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(pane_id) = self.active_pane_id.clone() else { return };
        if self.edited() == Some(id) {
            self.leave_edit(cx);
        }
        self.take_queued(&pane_id, id);
        self.send_queued(cx);
        cx.notify();
    }

    /// Sends a queued message before its turn, as it is in the composer if it is being changed.
    pub(super) fn send_queued_now(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(pane) = self.active_pane().cloned() else { return };
        if self.edited() == Some(id) && !self.save_edit(cx) {
            return;
        }
        if let Some(next) = self.take_queued(&pane.id, id) {
            self.send_message(&pane.address, next.text, next.attachments, Origin::Queue, cx);
            cx.notify();
        }
    }

    /// Lets the messages that wait for the open session go on.
    pub(super) fn resume_queue(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = &self.active_pane_id {
            self.sends.held.remove(id);
        }
        self.send_queued(cx);
        cx.notify();
    }

    /// The first message that waits for this session, unless it is being changed: then it and
    /// those behind it wait on.
    fn next_queued(&self, pane_id: &str) -> Option<&QueuedPrompt> {
        let next = self.queued_prompts.get(pane_id)?.first()?;
        let edit = self.queue_edits.get(pane_id);
        edit.is_none_or(|edit| edit.id != next.id).then_some(next)
    }

    /// It would start on a message at once, and none waits for it. One that is being changed waits
    /// as well, so nothing gets in between.
    pub(super) fn takes_message(&self, pane: &HerdrPane) -> bool {
        !pane.is_working()
            && !asks(pane)
            && !self.sends.is_told(pane)
            && !self.queued_prompts.contains_key(&pane.id)
    }

    /// Sends every session that is free the next message that waits for it.
    pub(super) fn send_queued(&mut self, cx: &mut Context<Self>) {
        let free = |p: &&HerdrPane| {
            // A session that failed is free: a message is what gets it going again.
            !p.is_working()
                && p.ended.is_none()
                && !asks(p)
                && !self.sends.is_told(p)
                && !self.sends.held.contains(&p.id)
        };
        let free: Vec<_> = self.sessions.snapshot().panes
            .iter()
            .filter(free)
            .filter_map(|p| {
                let next = self.next_queued(&p.id)?;
                Some((p.id.clone(), p.address.clone(), next.id.clone()))
            })
            .collect();
        for (id, address, next) in free {
            if let Some(next) = self.take_queued(&id, &next) {
                self.send_message(&address, next.text, next.attachments, Origin::Queue, cx);
            }
        }
    }

    /// Stops the open session. What waits for it doesn't go on by itself then.
    pub(super) fn stop_session(&mut self, cx: &mut Context<Self>) {
        let Some(pane) = self.active_pane().cloned() else { return };
        if self.queued_prompts.contains_key(&pane.id) {
            self.sends.held.insert(pane.id);
        }
        cx.notify();
        if let Some(client) = self.herdr.clone() {
            cx.background_executor()
                .spawn(async move {
                    let _ = client.interrupt(&pane.address);
                })
                .detach();
        }
    }
}
