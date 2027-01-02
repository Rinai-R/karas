//! What goes to sessions: messages, the ones that wait for their turn, and answers to questions.

use std::time::{Duration, Instant};

use futures::channel::oneshot;
use gpui::Context;
use karas_core::herdr::{HerdrClient, HerdrPane, STOPPED};
use karas_core::sessions::asks::{ASKS, screen_asks};
use karas_core::system::i18n::{Trouble, tr};
pub(super) use karas_core::sessions::prompt::Answer;
use karas_core::sessions::message::{Message, is_media};
use karas_core::sessions::outbox::{Attachment, Editor, Event, Queued, View, is_certain};
use karas_core::sessions::prompt::{PendingPrompt, answer_prompt, parse_screen_prompt};

use super::launch::OFFLINE;
use super::telling::About;
use super::topics::bot_key;
use super::{KarasApp, address_in};
use crate::chat::composer_extras::ComposerDraft;
use crate::chat::live_line::Way;
use crate::sidebar::panes::pane_needs_attention;

/// How long a session may take to be at work on what it was told, for a stop that came before.
const WORKS_WITHIN: Duration = Duration::from_secs(5);
/// The same for one that only starts.
const STARTS_WITHIN: Duration = Duration::from_secs(60);

const CHANGED: Trouble = Trouble("the question has changed", "问题已经变了");

/// Where a message comes from, which is where it goes back to if it can't be sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Origin {
    Composer,
    /// The comments in the panel.
    Review,
    SideChat,
    /// A form in a reply, by its key.
    Form(String),
}

/// A question on the screen of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Asked {
    address: String,
    kind: String,
    pub(super) prompt: PendingPrompt,
}

impl Asked {
    /// Reads what a session asks now.
    pub(super) fn look(client: &HerdrClient, pane: &HerdrPane) -> anyhow::Result<Option<Self>> {
        let screen = client.read_screen(&pane.address, 0)?;
        // Without its word for it, it may only talk about a question.
        let asks = says_it_asks(pane) || screen_asks(&screen);
        Ok(asks.then(|| Self::read(pane, &screen)).flatten())
    }

    fn read(pane: &HerdrPane, screen: &str) -> Option<Self> {
        let prompt = parse_screen_prompt(screen, &pane.blocked_kind)?;
        Some(Self { address: pane.address.clone(), kind: pane.blocked_kind.clone(), prompt })
    }
}

pub(super) fn says_it_asks(pane: &HerdrPane) -> bool {
    !pane.blocked_kind.is_empty() || matches!(pane.status.as_str(), "blocked" | "waiting")
}

/// It asks something, so a message would be taken for the answer.
pub(super) fn asks(pane: &HerdrPane) -> bool {
    pane_needs_attention(pane) && pane.error.is_empty()
}

impl KarasApp {
    /// The question of the open session. The one of the session before may still be known.
    pub(super) fn asked(&self) -> Option<&Asked> {
        let open = self.active_pane()?;
        self.asked.as_ref().filter(|asked| asked.address == open.address)
    }

    /// Only the screen of the open session tells that it asks something.
    pub(super) fn asks_unsaid(&self) -> bool {
        self.active_pane().is_some_and(|pane| self.unsaid.contains(&pane.address))
    }

    /// Takes what a look at the open session found. `knew` is what was known when it began, and
    /// `over` the session that turned out to ask nothing.
    pub(super) fn take_asked(
        &mut self,
        knew: Option<Asked>,
        now: Option<Asked>,
        over: Option<String>,
    ) {
        // It was answered meanwhile, or a message came upon a question: this is older than that.
        if self.asked != knew {
            return;
        }
        self.asked = now;
        if let Some(address) = over {
            self.unsaid.remove(&address);
        }
    }

    /// Where the message is that the open session has, or is to get once it is started, if its status
    /// doesn't show it yet.
    pub(super) fn way(&self) -> Option<Way> {
        let sending = |stops: bool| Some(if stops { Way::Stopping } else { Way::Sending });
        let Some(pane) = self.active_pane() else {
            let bot = self.active_bot_id.as_ref().filter(|bot| self.starting_bots.contains_key(*bot))?;
            return sending(self.stops.contains_key(&bot_key(bot)));
        };
        if self.told_on_waking().is_some_and(|text| !text.is_empty()) {
            return sending(false);
        }
        let starts = pane.is_new_conversation() && !self.sent_messages().is_empty();
        if asks(pane) || !(starts || self.outbox.is_told(pane)) {
            return None;
        }
        if starts || self.outbox.is_under_way(&pane.address) {
            return sending(self.stops.contains_key(&pane.id) || self.outbox.is_stopping(&pane.address));
        }
        Some(if self.stops.contains_key(&pane.id) { Way::Stopping } else { Way::Arrived })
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
        let address = asked.address.clone();
        let about = About::Session(format!("hc:{address}"));
        let unsaid = self.asked.is_none() && self.unsaid.remove(&address);
        cx.spawn(async move |this, cx| {
            let press = move || {
                let same = |now: &PendingPrompt| now.asks_the_same(&asked.prompt);
                answer_prompt(&client, &asked.address, &asked.kind, same, answer)
            };
            let pressed = cx.background_executor().spawn(async move { press() }).await;
            let _ = this.update(cx, |app, cx| {
                // It may ask the next thing, or still the same.
                if unsaid {
                    app.unsaid.insert(address);
                }
                match pressed {
                    Ok(true) => {}
                    Ok(false) => {
                        let failed = tr(app.lang, "Nothing was answered", "没有替你回答");
                        app.show_error(about, failed, &CHANGED.into(), cx);
                    }
                    Err(err) => {
                        let failed = tr(app.lang, "The answer didn't get there", "回答没有送达");
                        app.show_error(about, failed, &err, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Sends what is in the composer.
    pub(super) fn send_composer(&mut self, cx: &mut Context<Self>) {
        let text = self.composer_input.read(cx).text().trim().to_string();
        // A command is for the agent's program, which takes no notes with it.
        let is_command = text.starts_with(['/', '!']);
        if text.is_empty() && self.attachments.is_empty() && self.notes.is_empty() {
            return;
        }
        let Some(pane) = self.active_pane().cloned() else {
            if let Some(bot) = self.active_bot_id.clone() {
                self.start_bot_chat(bot, text, cx);
            }
            return;
        };
        if pane.ended.is_some() || self.told_on_waking().is_some() {
            return;
        }
        if self.notes.is_leaving(&pane.id) {
            let wait = tr(self.lang, "The notes before this are still on their way", "前面的批注还在发送");
            return self.flash_banner(wait.to_string(), cx);
        }
        self.dictation = None;
        self.stops.remove(&pane.id);
        if !text.is_empty() {
            self.composer_mem.push_history(&pane.id, text.clone());
        }
        let mut draft = ComposerDraft { text, ..self.take_composer(cx) };
        if is_command {
            let (notes, passages) = (std::mem::take(&mut draft.notes), std::mem::take(&mut draft.passages));
            self.notes.fill(notes, draft.follows.take(), passages);
        }
        draft.settle();
        // What changes earlier notes is a message of its own, and the new ones wait for the next.
        if draft.follows.is_some() && !draft.passages.is_empty() {
            self.notes.passages = std::mem::take(&mut draft.passages);
            let stay = tr(
                self.lang,
                "Only the changes are sent. Your notes on the reply are still here, send them next",
                "这次只发修改，对回复的批注还在输入框里，可以接着发",
            );
            self.flash_banner(stay.to_string(), cx);
        }
        if draft.is_empty() {
            return cx.notify();
        }
        self.slash_idx = 0;
        self.file_mention_idx = 0;
        self.scroll_chat_to_bottom();
        cx.notify();

        if !pane.away.is_empty() {
            return self.wake(pane.away, draft, cx);
        }
        if draft.has_notes() {
            return self.send_notes(&pane.id, draft, cx);
        }
        let ComposerDraft { text, attachments, .. } = draft;
        if self.has_to_wait(&pane) {
            if let Err(err) = self.outbox.post(&pane.address, Queued::new(text.clone(), attachments.clone())) {
                self.put_back_draft(&pane.id, ComposerDraft::new(text, attachments), cx);
                let failed = tr(self.lang, "Not sent, your message is back", "没有发出去，内容已放回");
                self.show_error(About::Sending(pane.id), failed, &err, cx);
            }
            return;
        }
        self.send_message(&pane.address, text, attachments, Origin::Composer, cx);
    }

    /// The session isn't free for a message, or others go before it.
    pub(super) fn has_to_wait(&self, pane: &HerdrPane) -> bool {
        let queue = self.outbox.view(&pane.address);
        let others_first = !queue.held && !queue.waiting.is_empty();
        pane.is_working() || asks(pane) || self.outbox.is_told(pane) || others_first
    }

    /// Sends a message to the session at `address`. If that fails it goes back to its origin.
    pub(super) fn send_message(
        &mut self,
        address: &str,
        text: String,
        mut attachments: Vec<Attachment>,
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
            self.put_back(&pane_id, text, attachments, origin, cx);
            let failed = tr(self.lang, "Not sent, your message is back", "没有发出去，内容已放回");
            self.show_error(About::Sending(pane_id), failed, &OFFLINE.into(), cx);
            return;
        };
        let ride = self.outbox.ride(address);
        let id = uuid::Uuid::new_v4().to_string();
        self.note_sent(address, &id, &message.shown());
        let (mut ride, address) = (ride, address.to_string());
        let to = address.clone();
        let (tell, told) = oneshot::channel();
        // Not one of the few that the app has for its work: this can take more than a minute.
        std::thread::spawn(move || {
            let send = || {
                let (sent, pasted) = ride.send(&client, &message);
                drop(ride);
                // The core doesn't tell of this question, or the message had waited for it.
                let asks = sent.as_ref().is_err_and(|err| err.downcast_ref() == Some(&ASKS));
                let screen = asks.then(|| client.read_screen(&to, 0).ok()).flatten();
                (sent, pasted, screen)
            };
            let _ = tell.send(send());
        });
        cx.spawn(async move |this, cx| {
            let Ok((sent, pasted, screen)) = told.await else { return };
            let _ = this.update(cx, |app, cx| {
                match sent {
                    Ok(_) => {
                        app.settle(&About::Sending(pane_id), cx);
                        if origin == Origin::Review {
                            app.note_review_sent(&text);
                        }
                    }
                    Err(err) => {
                        app.forget_sent(&pane_id, &id);
                        // Those are in the agent's own input already and go with what is sent next.
                        attachments.retain(|a| !(pasted && is_media(&a.path)));
                        app.put_back(&pane_id, text, attachments, origin, cx);
                        let failed = tr(
                            app.lang,
                            "Not sent, your message is back",
                            "没有发出去，内容已放回",
                        );
                        if err.downcast_ref() == Some(&STOPPED) {
                            return app.flash_banner(failed.to_string(), cx);
                        }
                        app.show_error(About::Sending(pane_id.clone()), failed, &err, cx);
                        if err.downcast_ref() == Some(&ASKS) {
                            app.unsaid.insert(address);
                        }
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

    /// Something happened to what waits, here or because of a phone.
    pub(super) fn heed_outbox(&mut self, event: Event, cx: &mut Context<Self>) {
        cx.notify();
        match event {
            Event::Changed => {}
            Event::Went { address, id, went } => self.note_went(&address, &id, went),
            Event::Arrived { address, message } => {
                self.settle(&About::Sending(format!("hc:{address}")), cx);
                self.keep_queued_review(&message);
                self.outbox.note_arrival(&address, &message.id);
            }
            Event::Back { address, id, err, unsure } => {
                self.forget_sent(&format!("hc:{address}"), &id);
                let is_ours = self.takes_back.remove(&address);
                if err.downcast_ref() == Some(&STOPPED) {
                    if is_ours {
                        self.take_stopped(&address, &id, cx);
                    }
                    return;
                }
                let failed = if unsure {
                    tr(self.lang, "It may not have arrived, and stays in the queue", "不确定有没有送达，内容留在队列里")
                } else {
                    tr(self.lang, "Not sent, it waits in the queue", "没有发出去，内容留在队列里")
                };
                self.show_error(About::Sending(format!("hc:{address}")), failed, &err, cx);
                if err.downcast_ref() == Some(&ASKS) {
                    self.unsaid.insert(address.clone());
                    self.look_for_question(address, cx);
                }
                // The conversation may have had it before the answer failed to come.
                self.note_reviews_read(cx);
            }
        }
    }

    /// Shows what the session at `address` asks if it is open. The core doesn't tell of it.
    fn look_for_question(&self, address: String, cx: &mut Context<Self>) {
        let Some(client) = self.herdr.clone() else { return };
        let Some(pane) = self.active_pane().filter(|p| p.address == address).cloned() else { return };
        let knew = self.asked.clone();
        cx.spawn(async move |this, cx| {
            let look = async move { Asked::look(&client, &pane) };
            let Ok(now) = cx.background_executor().spawn(look).await else { return };
            let _ = this.update(cx, |app, cx| {
                let over = now.is_none().then_some(address);
                app.take_asked(knew, now, over);
                cx.notify();
            });
        })
        .detach();
    }

    /// Returns a message that wasn't sent to where it came from, before what was written since.
    pub(super) fn put_back(
        &mut self,
        pane_id: &str,
        text: String,
        attachments: Vec<Attachment>,
        origin: Origin,
        cx: &mut Context<Self>,
    ) {
        let mut draft = ComposerDraft::new(text, attachments);
        match origin {
            Origin::Composer => self.put_back_draft(pane_id, draft, cx),
            Origin::Review => self.review_came_back(&draft.text, cx),
            Origin::SideChat => {
                self.side_pending.retain(|_, p| p.address.as_deref() != pane_id.strip_prefix("hc:"));
                draft.append(self.side_input.read(cx).text(), &[]);
                self.side_input.update(cx, |inp, cx| inp.set_text(draft.text, cx));
            }
            // It is filled in still and can be submitted again.
            Origin::Form(key) => {
                self.submitted_openui.remove(&key);
            }
        }
    }

    /// Puts it before what was written since for the same session or bot.
    pub(super) fn put_back_draft(&mut self, key: &str, mut draft: ComposerDraft, cx: &mut Context<Self>) {
        if self.composer_key().as_deref() == Some(key) {
            draft.append_draft(self.take_composer(cx));
            self.fill_composer(draft, cx);
        } else {
            draft.append_draft(self.composer_mem.take_draft(key));
            self.composer_mem.save_draft(key, draft);
        }
    }

    /// The messages that wait for the open session, and how.
    pub(super) fn queue_view(&self) -> View {
        self.active_pane_id.as_deref().map(|id| self.outbox.view(address_in(id))).unwrap_or_default()
    }

    /// What the message on its way to the open session waits for, if it takes long.
    pub(super) fn slow_notice(&self) -> Option<&'static str> {
        let Trouble(en, zh) = self.queue_view().slow?.why();
        Some(tr(self.lang, en, zh))
    }

    pub(super) fn remove_queued(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(pane_id) = self.active_pane_id.clone() else { return };
        if let Err(err) = self.outbox.remove(address_in(&pane_id), id, Editor::Window) {
            let failed = tr(self.lang, "It can't be removed", "没有删除");
            self.show_error(self.about_open(), failed, &err, cx);
        }
        cx.notify();
    }

    /// Sends a queued message before its turn.
    pub(super) fn send_queued_now(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(pane) = self.active_pane().cloned() else { return };
        if let Err(err) = self.outbox.send_now(&pane.address, id, Editor::Window) {
            let failed = tr(self.lang, "It still waits", "这条仍在排队");
            self.show_error(About::Sending(pane.id), failed, &err, cx);
        }
        cx.notify();
    }

    /// Lets the messages that wait for the open session go on.
    pub(super) fn resume_queue(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = &self.active_pane_id {
            self.outbox.resume(address_in(id));
        }
        cx.notify();
    }

    /// Stops the open session. What waits for it doesn't go on by itself then.
    /// A message that isn't there yet comes back to the composer.
    pub(super) fn stop_session(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(pane) = self.active_pane().cloned() else {
            // It has its first message from the start on, which can't be taken out of that.
            let bot = self.active_bot_id.as_ref().filter(|bot| self.starting_bots.contains_key(*bot));
            self.stops.extend(bot.map(|bot| (bot_key(bot), Instant::now() + STARTS_WITHIN)));
            return;
        };
        if self.keep_from_waking(cx) {
            return;
        }
        let is_on_its_way = self.outbox.stop(&pane.address);
        if is_on_its_way {
            self.takes_back.insert(pane.address.clone());
        }
        if pane.is_working() {
            self.interrupt(pane, cx);
        } else if !is_on_its_way {
            let within = if pane.is_new_conversation() { STARTS_WITHIN } else { WORKS_WITHIN };
            self.stops.insert(pane.id, Instant::now() + within);
        }
    }

    /// Stops the sessions that were to be stopped before they had begun.
    pub(super) fn stop_those_at_work(&mut self, cx: &mut Context<Self>) {
        if self.stops.is_empty() {
            return;
        }
        self.stops.retain(|_, until| Instant::now() < *until);
        let panes = self.sessions.snapshot().panes.iter();
        let due: Vec<_> = panes.filter(|p| p.is_working() && self.stops.contains_key(&p.id)).cloned().collect();
        for pane in due {
            self.stops.remove(&pane.id);
            self.interrupt(pane, cx);
        }
    }

    fn interrupt(&mut self, pane: HerdrPane, cx: &mut Context<Self>) {
        let Some(client) = self.herdr.clone() else {
            return self.stop_failed(&pane, &OFFLINE.into(), cx);
        };
        cx.spawn(async move |this, cx| {
            let address = pane.address.clone();
            let stop = async move { client.interrupt(&address) };
            let stopped = cx.background_executor().spawn(stop).await;
            let _ = this.update(cx, |app, cx| match stopped {
                Ok(()) => app.settle(&About::Stopping(pane.id), cx),
                Err(err) => app.stop_failed(&pane, &err, cx),
            });
        })
        .detach();
    }

    /// What waits stays held: the user wanted the agent to stop, and a message can't be taken back
    /// from one that goes on. The queue says so, and has the button to let it go.
    fn stop_failed(&mut self, pane: &HerdrPane, err: &anyhow::Error, cx: &mut Context<Self>) {
        let mut what = match is_certain(err) {
            true => tr(self.lang, "It wasn't stopped", "没能停下来"),
            false => tr(self.lang, "It may not have stopped", "不确定有没有停下来"),
        }
        .to_string();
        if self.outbox.view(&pane.address).held {
            what += tr(self.lang, ", and the queue is paused", "，排队的消息已暂停");
        }
        self.show_error(About::Stopping(pane.id.clone()), &what, err, cx);
    }

    /// The open session, for what failed there just now.
    pub(super) fn about_open(&self) -> About {
        self.active_pane_id.clone().map_or(About::Other, About::Session)
    }
}
