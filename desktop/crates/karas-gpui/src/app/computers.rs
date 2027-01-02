//! Sessions of other computers that are worked with through the Karas there. They are in the sidebar
//! like those here, but herdr-core here knows nothing of them: what they say comes from that Karas,
//! and what is done with them goes to it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::{Result, bail};
use futures::StreamExt;
use futures::channel::mpsc;
use gpui::Context;
use karas_core::herdr::far::make_folder;
use karas_core::herdr::{HerdrClient, HerdrPane};
use karas_core::remote::computers::{AWAY, Computer, Computers, Following, Refused, Told, UNSURE};
use karas_core::remote::told::{Chat, FIRST_ITEMS};
use karas_core::sessions::outbox::{Attachment, Queued};
use karas_core::sessions::prompt::Answer;
use karas_core::system::i18n::{Trouble, tr};
use karas_core::transcript::TranscriptLoad;
use serde_json::{Value, json};

use super::KarasApp;
use super::feed::FeedSlot;
use super::telling::About;
use crate::chat::composer_extras::ComposerDraft;

const CHANGED: Trouble = Trouble("the question has changed", "问题已经变了");

/// A session of another computer.
#[derive(Clone)]
pub(super) struct Far {
    computers: Computers,
    computer: String,
    /// What it is called there.
    session: String,
}

impl Far {
    /// Asks the Karas there about the session, and waits for the answer.
    pub(super) fn ask(&self, method: &str, mut params: Value) -> Result<Value> {
        params["session"] = json!(self.session);
        self.computers.ask(&self.computer, method, &params)
    }

    /// Puts a message in the queue there, with its files. It has a name there, so that it can be sent
    /// again if the line was cut before an answer came.
    fn send(&self, message: &Queued) -> Result<()> {
        let put = |file: &Attachment| {
            // One that is there already, such as in a message that came back.
            let Ok(bytes) = std::fs::read(&file.path) else { return Ok(file.path.clone()) };
            self.computers.put(&self.computer, &self.session, &file.name, &bytes)
        };
        let files = message.attachments.iter().map(put).collect::<Result<Vec<_>>>()?;
        let params = json!({ "id": message.id, "text": message.text, "files": files });
        let mut sent = self.ask("send", params.clone());
        let is = |sent: &Result<Value>, what| sent.as_ref().is_err_and(|err| err.downcast_ref() == Some(&what));
        if !is(&sent, UNSURE) {
            return sent.map(drop);
        }
        for _ in 0..TRIES {
            std::thread::sleep(TRY_AGAIN);
            sent = self.ask("send", params.clone());
            if !is(&sent, UNSURE) && !is(&sent, AWAY) {
                return sent.map(drop);
            }
        }
        bail!(UNSURE)
    }

    fn picture(&self, id: &str, folder: &Path) -> Result<PathBuf> {
        let params = json!({ "session": self.session, "id": id, "full": true });
        let (what, bytes) = self.computers.fetch(&self.computer, "picture", &params)?;
        let kind = if what["type"] == "image/png" { "png" } else { "jpg" };
        let file = folder.join(format!("{}.{kind}", FETCHED.fetch_add(1, Ordering::Relaxed)));
        std::fs::write(&file, bytes)?;
        Ok(file)
    }
}

/// How often a message is sent again if it isn't known whether it arrived, and how long after.
const TRIES: usize = 10;
const TRY_AGAIN: Duration = Duration::from_secs(2);

/// Numbers the pictures that were fetched. Their ids come from outside, and name no files here.
static FETCHED: AtomicUsize = AtomicUsize::new(0);

/// What to work with a session through.
#[derive(Clone)]
pub(super) enum Via {
    Core(HerdrClient),
    Far(Far),
}

impl Via {
    pub(super) fn rename(&self, address: &str, name: &str) -> Result<()> {
        match self {
            Self::Core(client) => client.rename(address, name),
            Self::Far(far) => far.ask("rename", json!({ "name": name })).map(drop),
        }
    }

    pub(super) fn set_seen(&self, address: &str, turn: u64) -> Result<()> {
        match self {
            Self::Core(client) => client.set_seen(address, turn),
            Self::Far(far) => far.ask("seen", json!({ "turn": turn })).map(drop),
        }
    }
}

/// The open conversation of another computer.
pub(super) struct FarChat {
    address: String,
    pub(super) chat: Chat,
    limit: u64,
    following: Following,
    /// Where its pictures are kept, which go with it.
    pictures: Option<PathBuf>,
    fetching: bool,
}

impl Drop for FarChat {
    fn drop(&mut self) {
        if let Some(folder) = self.pictures.take() {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

impl KarasApp {
    fn far(&self, address: &str) -> Option<Far> {
        let computers = self.remote.computers.clone()?;
        let (computer, session) = computers.place(address)?;
        Some(Far { computers, computer, session })
    }

    pub(super) fn via(&self, address: &str) -> Option<Via> {
        self.far(address).map(Via::Far).or_else(|| self.herdr.clone().map(Via::Core))
    }

    /// The open conversation, if it is one of another computer.
    pub(super) fn far_chat(&self) -> Option<&FarChat> {
        let open = self.active_pane()?;
        self.remote.chat.as_ref().filter(|chat| chat.address == open.address)
    }

    /// Hears what is said in the open session from the Karas it is on, if that is another one.
    /// False if it is to be read here.
    pub(super) fn follow_far_chat(&mut self, pane: Option<&HerdrPane>, cx: &mut Context<Self>) -> bool {
        let Some(pane) = pane.filter(|pane| pane.far) else {
            self.remote.chat = None;
            return false;
        };
        let limit = (self.chat_visible_limit as u64).max(FIRST_ITEMS);
        if let Some(open) = self.remote.chat.as_mut().filter(|open| open.address == pane.address) {
            if open.limit < limit {
                open.limit = limit;
                open.following.say(json!({ "limit": limit }));
            }
            return true;
        }
        self.remote.chat = None;
        let Some(far) = self.far(&pane.address) else { return true };
        let (tell, mut told) = mpsc::unbounded();
        let params = json!({ "session": far.session, "limit": limit, "whole": true });
        let following = far.computers.follow(&far.computer, "chat", params, move |news| {
            // Nobody listens once another session is open.
            let _ = tell.unbounded_send(news);
        });
        let Ok(following) = following else { return true };
        let address = pane.address.clone();
        self.remote.chat = Some(FarChat { address: address.clone(), chat: Chat::default(), limit, following, pictures: None, fetching: false });
        cx.spawn(async move |this, cx| {
            while let Some(news) = told.next().await {
                if this.update(cx, |app, cx| app.take_far_news(&address, news, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        true
    }

    /// Starts a session on another computer, and opens it.
    pub(super) fn launch_far(&mut self, on: Computer, agent: String, folder: String, cx: &mut Context<Self>) {
        let Some(computers) = self.remote.computers.clone() else { return };
        let params = json!({ "agent": agent, "folder": folder });
        let (id, name) = (on.id, on.name);
        cx.spawn(async move |this, cx| {
            let ask = async move { computers.ask(&id, "start", &params) };
            let started = cx.background_executor().spawn(ask).await;
            let _ = this.update(cx, |app, cx| match started {
                Ok(started) => {
                    let id = started["session"].as_str().unwrap_or_default().to_string();
                    // Until that computer tells of it.
                    let pane = Told { id, agent, folder, state: "done".into(), ..Default::default() }.pane(&name);
                    let id = pane.id.clone();
                    app.sessions.started(pane);
                    app.sessions_changed(cx);
                    app.select_pane(id, cx);
                    app.feed.begins();
                }
                Err(err) => {
                    let failed = tr(app.lang, "The session wasn't started", "会话没有启动");
                    app.show_error(About::Other, failed, &app.told_by_far(err), cx);
                }
            });
        })
        .detach();
    }

    /// An error as the other Karas told it, in the language here.
    fn told_by_far(&self, err: anyhow::Error) -> anyhow::Error {
        match err.downcast_ref::<Refused>() {
            Some(refused) => anyhow::anyhow!("{}", refused.text(self.lang)),
            None => err,
        }
    }

    fn take_far_news(&mut self, address: &str, news: Result<Value>, cx: &mut Context<Self>) {
        let Some(open) = self.remote.chat.as_mut().filter(|open| open.address == address) else { return };
        let news = match news {
            Ok(news) => news,
            Err(err) => {
                let failed = tr(self.lang, "The conversation can't be read", "读不到对话");
                let id = format!("hc:{address}");
                return self.show_error(About::Session(id), failed, &self.told_by_far(err), cx);
            }
        };
        match open.chat.take(&news) {
            Ok(true) => {
                self.show_far_chat(cx);
                self.fetch_far_picture(cx);
            }
            Ok(false) => {}
            Err(err) => log::warn!("news of {address} make no sense: {err:#}"),
        }
        cx.notify();
    }

    fn show_far_chat(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &self.remote.chat else { return };
        let (snapshot, seq) = (open.chat.snapshot(), self.feed.seq());
        self.finish_read(FeedSlot::Main, seq, TranscriptLoad::Loaded(snapshot), cx);
    }

    /// Gets the next picture of the open conversation that isn't here yet, one after the other.
    fn fetch_far_picture(&mut self, cx: &mut Context<Self>) {
        let Some(far) = self.remote.chat.as_ref().and_then(|open| self.far(&open.address)) else { return };
        let Some(open) = self.remote.chat.as_mut().filter(|open| !open.fetching) else { return };
        let Some(id) = open.chat.missing() else { return };
        if open.pictures.is_none() {
            open.pictures = make_folder().inspect_err(|err| log::warn!("no place for pictures: {err:#}")).ok();
        }
        let Some(folder) = open.pictures.clone() else { return };
        open.fetching = true;
        let (address, wanted) = (open.address.clone(), id.clone());
        let fetch = cx.background_executor().spawn(async move { far.picture(&wanted, &folder) });
        cx.spawn(async move |this, cx| {
            let fetched = fetch.await;
            let _ = this.update(cx, |app, cx| {
                let Some(open) = app.remote.chat.as_mut().filter(|open| open.address == address) else { return };
                open.fetching = false;
                let file = fetched.inspect_err(|err| log::info!("a picture is missing: {err:#}")).ok();
                let is_here = file.is_some();
                open.chat.put(id, file);
                if is_here {
                    app.show_far_chat(cx);
                }
                app.fetch_far_picture(cx);
            });
        })
        .detach();
    }

    /// Sends what was written to an open session of another computer.
    pub(super) fn send_far(&mut self, pane: &HerdrPane, draft: ComposerDraft, cx: &mut Context<Self>) {
        if draft.has_notes() {
            return self.send_notes(&pane.id, draft, cx);
        }
        let message = Queued::new(draft.text.clone(), draft.attachments.clone());
        self.post_far(pane, message, draft, cx);
    }

    /// Puts a message in the queue of that computer. If that fails, what it was written as is back.
    pub(super) fn post_far(
        &mut self,
        pane: &HerdrPane,
        message: Queued,
        draft: ComposerDraft,
        cx: &mut Context<Self>,
    ) {
        let Some(far) = self.far(&pane.address) else { return };
        if let Some(open) = self.remote.chat.as_mut().filter(|open| open.address == pane.address) {
            open.chat.ask(message.id.clone(), draft.text.clone());
        }
        let (pane_id, id) = (pane.id.clone(), message.id.clone());
        let sent = cx.background_executor().spawn(async move { far.send(&message) });
        cx.spawn(async move |this, cx| {
            let sent = sent.await;
            let _ = this.update(cx, |app, cx| {
                cx.notify();
                let Err(err) = sent else { return app.settle(&About::Sending(pane_id), cx) };
                if let Some(open) = &mut app.remote.chat {
                    open.chat.take_back(&id);
                }
                app.put_back_draft(&pane_id, draft, cx);
                let failed = tr(app.lang, "Not sent, your message is back", "没有发出去，内容已放回");
                app.show_error(About::Sending(pane_id), failed, &app.told_by_far(err), cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// Does something with the open session of another computer, and says so if that fails.
    pub(super) fn ask_far(
        &mut self,
        pane: &HerdrPane,
        method: &'static str,
        params: Value,
        about: About,
        failed: &'static str,
        cx: &mut Context<Self>,
    ) {
        let Some(far) = self.far(&pane.address) else { return };
        let asked = cx.background_executor().spawn(async move { far.ask(method, params) });
        cx.spawn(async move |this, cx| {
            let answer = asked.await;
            let _ = this.update(cx, |app, cx| match answer {
                // It asked something else by then.
                Ok(answer) if answer["taken"] == false => app.show_error(about, failed, &CHANGED.into(), cx),
                Ok(_) => app.settle(&about, cx),
                Err(err) => app.show_error(about, failed, &app.told_by_far(err), cx),
            });
        })
        .detach();
    }

    /// Answers what the open session of another computer asks.
    pub(super) fn answer_far(&mut self, pane: &HerdrPane, answer: Answer, cx: &mut Context<Self>) {
        let Some(open) = self.remote.chat.as_mut() else { return };
        let Some((key, prompt)) = &mut open.chat.prompt else { return };
        let mut params = json!({ "key": key });
        match answer {
            Answer::Option(at) => {
                params["option"] = json!(at);
                // It is ticked here until the other Karas tells how it is there.
                if let Some(checked) = prompt.options.get_mut(at).and_then(|option| option.checked.as_mut()) {
                    *checked = !*checked;
                } else {
                    open.chat.prompt = None;
                }
            }
            Answer::Submit | Answer::Cancel => {
                params["answer"] = json!(if matches!(answer, Answer::Submit) { "submit" } else { "cancel" });
                open.chat.prompt = None;
            }
        }
        let failed = tr(self.lang, "The answer didn't get there", "回答没有送达");
        self.ask_far(pane, "answer", params, About::Session(pane.id.clone()), failed, cx);
        cx.notify();
    }
}
