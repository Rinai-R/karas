//! Starting sessions: a bot's, or one from the new session picker.

use gpui::Context;
use karas_core::herdr::AgentStart;
use karas_core::i18n::{Trouble, tr};
use karas_core::triggers::Landed;
use karas_core::workspace::KarasProfileSession;

use super::topics::bot_key;
use super::{ActiveModal, KarasApp};
use crate::composer_extras::ComposerDraft;
use crate::settings_modal::launchable_agents;

pub(super) const OFFLINE: Trouble = Trouble("herdr is offline", "herdr 未连接");

/// Who has a bot's session started.
pub(super) enum Starter {
    /// The user, who gets back what they wrote if that fails.
    User(ComposerDraft),
    /// A run of a trigger. It leaves the session that is open alone.
    Trigger { run: String, folder: String },
}

impl KarasApp {
    /// Starts the bot's session with what is in the composer.
    pub(super) fn start_bot_chat(&mut self, bot_id: String, text: String, cx: &mut Context<Self>) {
        if self.starting_bots.contains_key(&bot_id) {
            return;
        }
        self.dictation = None;
        let attachments = std::mem::take(&mut self.attachments);
        self.composer_input.update(cx, |input, cx| input.clear(cx));
        let files = attachments.iter().map(|a| format!("@{}", a.path));
        let message = std::iter::once(text.clone()).filter(|t| !t.is_empty()).chain(files);
        let message = message.collect::<Vec<_>>().join("\n");
        self.starting_bots.insert(bot_id.clone(), message.clone());
        cx.notify();
        self.launch_bot_session(bot_id, true, message, Starter::User(ComposerDraft { text, attachments }), cx);
    }

    /// Starts the bot's main session with `task`, or another one of its. In that a worker is at
    /// work, or the bot itself if a trigger wakes it.
    pub(super) fn launch_bot_session(
        &mut self,
        bot_id: String,
        home: bool,
        task: String,
        starter: Starter,
        cx: &mut Context<Self>,
    ) {
        let instructions = self
            .workspace
            .bots
            .iter()
            .find(|b| b.id == bot_id)
            .map(|b| b.base_prompt.clone())
            .unwrap_or_default();
        let base_prompt = instructions.clone();
        let key = bot_key(&bot_id);
        let bot = bot_id.clone();
        let woken = !home && matches!(starter, Starter::Trigger { .. });
        let itself = if home || woken { bot_id.clone() } else { String::new() };
        let record = move |app: &mut Self, address: &str, cx: &mut Context<Self>| {
            let mut session = KarasProfileSession::of_bot(&bot, &base_prompt, home, address);
            session.woken = woken;
            app.change_workspace(cx, |wf| wf.sessions.push(session));
            if !home {
                app.expanded_bots.insert(bot);
                return;
            }
            app.starting_bots.remove(&bot);
            // What was written meanwhile goes to the session.
            let key = bot_key(&bot);
            if app.composer_key().as_ref() == Some(&key) {
                app.stash_draft(cx);
                app.composer_input.update(cx, |input, cx| input.clear(cx));
            }
            let draft = app.composer_mem.take_draft(&key);
            app.composer_mem.save_draft(&format!("hc:{address}"), draft.text, draft.attachments);
        };
        let message = task.clone();
        let (cwd, show) = match &starter {
            Starter::User(_) => (self.start_folder(), true),
            // The bot's page, open without a session, would start a second one.
            Starter::Trigger { folder, .. } => {
                let waits = self.active_pane_id.is_none() && self.active_bot_id.as_ref() == Some(&bot_id);
                (folder.clone(), home && waits)
            }
        };
        let then = move |app: &mut Self, started: anyhow::Result<&str>, cx: &mut Context<Self>| {
            if home && let Ok(address) = started {
                app.note_sent(address, &message);
            }
            if home && started.is_err() {
                app.starting_bots.remove(&bot_id);
            }
            let mut draft = match starter {
                Starter::User(draft) if home && started.is_err() => draft,
                Starter::User(_) => return,
                Starter::Trigger { run, .. } => {
                    let landed = started.map(|address| Landed { address: address.into(), turn: 0 });
                    return app.trigger_landed(&run, landed, cx);
                }
            };
            if app.composer_key().as_ref() == Some(&key) {
                draft.append(app.composer_input.read(cx).text(), &app.attachments);
                app.attachments = draft.attachments;
                app.composer_input.update(cx, |input, cx| input.set_text(draft.text, cx));
            } else {
                let since = app.composer_mem.take_draft(&key);
                draft.append(&since.text, &since.attachments);
                app.composer_mem.save_draft(&key, draft.text, draft.attachments);
            }
        };
        let (model, effort) = if home {
            (self.start_model.clone(), self.start_effort.clone())
        } else {
            Default::default()
        };
        let start = AgentStart {
            cwd,
            agent: "omp".to_string(),
            model,
            effort,
            instructions,
            task,
            bot: itself,
            ..Default::default()
        };
        self.launch_session(start, show, record, then, cx);
    }

    /// Starts an agent, and shows its session or why that failed if `show` is set. `record` gets
    /// the address before that, `then` once it is shown, or why it couldn't be started.
    fn launch_session(
        &mut self,
        start: AgentStart,
        show: bool,
        record: impl FnOnce(&mut Self, &str, &mut Context<Self>) + 'static,
        then: impl FnOnce(&mut Self, anyhow::Result<&str>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.herdr.clone() else {
            if show {
                self.flash_banner(tr(self.lang, OFFLINE.0, OFFLINE.1).to_string(), cx);
            }
            then(self, Err(OFFLINE.into()), cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let started =
                cx.background_executor().spawn(async move { client.run_agent(&start) }).await;
            let _ = this.update(cx, |app, cx| match started {
                Ok(pane) => {
                    let (id, address) = (pane.id.clone(), pane.address.clone());
                    record(app, &address, cx);
                    app.sessions.started(pane);
                    app.sessions_changed(cx);
                    if show {
                        app.select_pane(id, cx);
                    }
                    then(app, Ok(&address), cx);
                }
                Err(err) => {
                    if show {
                        app.flash_error(&err, cx);
                    }
                    then(app, Err(err), cx);
                }
            });
        })
        .detach();
    }

    /// Opens the new session picker for `cwd`, or for the folder in view; closes it if it is open.
    pub(super) fn open_new_chat(&mut self, cwd: Option<String>, cx: &mut Context<Self>) {
        cx.notify();
        if self.active_modal == ActiveModal::NewChat {
            self.active_modal = ActiveModal::None;
            return;
        }
        self.new_chat_cwd = cwd
            .filter(|c| !c.trim().is_empty())
            .or_else(|| self.active_pane()?.local_folder().map(str::to_string))
            .unwrap_or_else(|| self.start_folder());
        self.new_chat_sel = launchable_agents(&self.sessions.snapshot().installed_agents)
            .iter()
            .position(|a| a == self.activity.last_agent())
            .unwrap_or(0);
        self.active_modal = ActiveModal::NewChat;
    }

    /// The folders the picker goes round: those of the sessions, and the one it is on.
    pub(super) fn new_chat_folders(&self) -> Vec<String> {
        let mut folders: Vec<String> = Vec::new();
        let known = self.sessions.snapshot().workspaces.iter().map(|w| &w.folder);
        for folder in known.chain([&self.new_chat_cwd]) {
            if !folder.is_empty() && !folders.contains(folder) {
                folders.push(folder.clone());
            }
        }
        folders
    }

    pub(super) fn step_new_chat_folder(&mut self, dir: isize, cx: &mut Context<Self>) {
        let folders = self.new_chat_folders();
        let at = folders.iter().position(|f| *f == self.new_chat_cwd).unwrap_or(0);
        let next = (at as isize + dir).rem_euclid(folders.len() as isize) as usize;
        self.new_chat_cwd = folders[next].clone();
        cx.notify();
    }

    pub(super) fn launch_new_chat(&mut self, index: usize, cx: &mut Context<Self>) {
        let agents = launchable_agents(&self.sessions.snapshot().installed_agents);
        let Some(agent) = agents.into_iter().nth(index) else {
            return;
        };
        self.active_modal = ActiveModal::None;
        self.activity.set_last_agent(&agent);
        // One without a folder of its own only holds what is put in it.
        let workspace = self
            .selected_workspace
            .clone()
            .filter(|name| self.workspace.workspaces.iter().any(|w| w.name == *name))
            .unwrap_or_default();
        let start = AgentStart {
            cwd: self.new_chat_cwd.clone(),
            agent,
            workspace,
            ..Default::default()
        };
        self.launch_session(start, true, |_, _, _| {}, |_, _, _| {}, cx);
        cx.notify();
    }

    pub(super) fn on_new_chat_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let count = launchable_agents(&self.sessions.snapshot().installed_agents).len();
        match key {
            "up" => self.new_chat_sel = (self.new_chat_sel + count - 1) % count,
            "down" => self.new_chat_sel = (self.new_chat_sel + 1) % count,
            "home" => self.new_chat_sel = 0,
            "end" => self.new_chat_sel = count - 1,
            "left" => self.step_new_chat_folder(-1, cx),
            "right" => self.step_new_chat_folder(1, cx),
            "enter" => self.launch_new_chat(self.new_chat_sel, cx),
            _ => {
                if let Ok(n @ 1..=9) = key.parse::<usize>() {
                    self.launch_new_chat(n - 1, cx);
                }
            }
        }
        cx.notify();
    }
}
