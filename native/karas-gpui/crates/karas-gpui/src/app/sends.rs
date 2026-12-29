//! What goes to sessions: messages, the ones that wait for their turn, and answers to questions.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::Result;
use gpui::Context;
use karas_core::herdr::HerdrPane;
use karas_core::i18n::tr;
use karas_core::prompt::{PendingPrompt, parse_screen_prompt};

use super::{KarasApp, is_media};
use crate::chat_view::PendingAttachment;
use crate::composer_extras::{ComposerDraft, QueuedPrompt};
use crate::sidebar::pane_needs_attention;
use crate::terminal_view::quote_path;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Answer {
    Option(usize),
    Submit,
    Cancel,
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
            let press = move || -> Result<bool> {
                let screen = client.read_screen(&asked.address, 0)?;
                // The cursor may have moved since, so the keys are worked out from what is there.
                let Some(now) = parse_screen_prompt(&screen, &asked.kind)
                    .filter(|now| now.asks_the_same(&asked.prompt))
                else {
                    return Ok(false);
                };
                let batches = match answer {
                    Answer::Option(at) => now.answer_key_batches(at),
                    Answer::Submit => now.submit_key_batches(),
                    Answer::Cancel => now.cancel_key_batches(),
                };
                for (at, batch) in batches.iter().enumerate() {
                    if at > 0 {
                        std::thread::sleep(Duration::from_millis(45));
                    }
                    let keys: Vec<&str> = batch.iter().map(String::as_str).collect();
                    client.send_keys(&asked.address, &keys)?;
                }
                Ok(true)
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
                    app.status_banner = Some(format!("{failed}: {err}"));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn send_composer(&mut self, cx: &mut Context<Self>) {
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
        // omp makes an attachment of a picture or a video whose path is pasted by itself. Any
        // other file it reads where it is mentioned.
        let pane = self.snapshot.panes.iter().find(|p| p.address == address);
        let pane_id = pane.map_or_else(|| format!("hc:{address}"), |p| p.id.clone());
        let size = pane
            .filter(|p| p.display_agent() == "omp" && p.blocked_kind.is_empty())
            .map(|p| (p.cols, p.rows));
        let (media, files): (Vec<_>, Vec<_>) = attachments
            .iter()
            .map(|a| a.path.clone())
            .partition(|path| size.is_some() && is_media(path));
        let mentions = |paths: &[String]| paths.iter().map(|p| format!("@{p}")).collect::<Vec<_>>();
        let message = |mut parts: Vec<String>| {
            parts.extend((!text.is_empty()).then(|| text.clone()));
            parts.join("\n")
        };
        let payload = message(mentions(&files));
        if payload.trim().is_empty() && media.is_empty() {
            return;
        }
        // In case they can't be pasted.
        let all_mentioned = message(mentions(&[media.as_slice(), files.as_slice()].concat()));
        let shown = if payload.is_empty() {
            let names = media.iter().filter_map(|p| Path::new(p).file_name());
            names.map(|n| n.to_string_lossy()).collect::<Vec<_>>().join("\n")
        } else {
            payload.clone()
        };
        let Some(client) = self.herdr.clone() else {
            self.put_back(&pane_id, text, attachments, origin, cx);
            let offline = tr(self.lang, "herdr is offline", "herdr 未连接").to_string();
            self.flash_banner(offline, cx);
            return;
        };
        self.note_sent(address, &shown);
        *self.sends.under_way.entry(address.to_string()).or_default() += 1;
        self.tell_when_held_up(address.to_string(), cx);

        let address = address.to_string();
        cx.spawn(async move |this, cx| {
            let to = address.clone();
            let send = move || {
                let quoted: Vec<_> = media.iter().map(|p| quote_path(p)).collect();
                let pasted = !quoted.is_empty()
                    && size.is_some_and(|size| client.paste_ahead(&to, size, &quoted).is_ok());
                let text = match pasted {
                    false => all_mentioned,
                    // Without a message something still has to submit them.
                    true if payload.is_empty() => " ".to_string(),
                    true => payload,
                };
                (client.send_text(&to, &text), pasted)
            };
            let (sent, pasted) = cx.background_executor().spawn(async move { send() }).await;
            let _ = this.update(cx, |app, cx| {
                app.sends.landed(&address);
                match sent {
                    Ok(turn) => {
                        app.sends.told.insert(address, (turn, Instant::now() + SEEN_WITHIN));
                        app.status_banner = None;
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
                        app.status_banner = Some(format!("{failed}: {err}"));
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

    fn take_queued(&mut self, pane_id: &str, at: usize) -> Option<QueuedPrompt> {
        let queue = self.queued_prompts.get_mut(pane_id)?;
        let taken = (at < queue.len()).then(|| queue.remove(at));
        if queue.is_empty() {
            self.queued_prompts.remove(pane_id);
            self.sends.held.remove(pane_id);
        }
        taken
    }

    pub(super) fn remove_queued(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some(id) = self.active_pane_id.clone() {
            self.take_queued(&id, at);
            cx.notify();
        }
    }

    pub(super) fn send_queued_now(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(pane) = self.active_pane().cloned() else { return };
        if let Some(next) = self.take_queued(&pane.id, at) {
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

    /// Sends every session that is free the next message that waits for it.
    pub(super) fn send_queued(&mut self, cx: &mut Context<Self>) {
        let free = |p: &&HerdrPane| {
            // A session that failed is free: a message is what gets it going again.
            !p.is_working()
                && p.ended.is_none()
                && !asks(p)
                && !self.sends.is_told(p)
                && !self.sends.held.contains(&p.id)
                && self.queued_prompts.contains_key(&p.id)
        };
        let free: Vec<_> = self
            .snapshot
            .panes
            .iter()
            .filter(free)
            .map(|p| (p.id.clone(), p.address.clone()))
            .collect();
        for (id, address) in free {
            if let Some(next) = self.take_queued(&id, 0) {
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
