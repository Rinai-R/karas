//! Starting sessions: a bot's, or one from the new session picker.

use gpui::Context;
use karas_core::herdr::AgentStart;
use karas_core::i18n::tr;
use karas_core::workspace::KarasProfileSession;

use super::topics::bot_key;
use super::{ActiveModal, KarasApp};
use crate::composer_extras::ComposerDraft;
use crate::settings_modal::launchable_agents;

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
        self.launch_bot_session(bot_id, true, message, ComposerDraft { text, attachments }, cx);
    }

    /// Starts the bot's own session with `task`, or a worker's. `back` is what was written for it,
    /// to be written again if it can't be started.
    pub(super) fn launch_bot_session(
        &mut self,
        bot_id: String,
        home: bool,
        task: String,
        back: ComposerDraft,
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
        let record = move |app: &mut Self, address: &str, cx: &mut Context<Self>| {
            let session = KarasProfileSession {
                id: format!("s-{}", uuid::Uuid::new_v4()),
                title: if home { "Home" } else { "Worker" }.to_string(),
                owner: bot.clone(),
                home,
                agent: "omp".to_string(),
                base_prompt,
                address: address.to_string(),
                created: chrono::Utc::now().timestamp_millis(),
                source: "karas-gpui".to_string(),
                ..Default::default()
            };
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
        let then = move |app: &mut Self, address: Option<&str>, cx: &mut Context<Self>| {
            if !home {
                return;
            }
            if let Some(address) = address {
                return app.note_sent(address, &message);
            }
            app.starting_bots.remove(&bot_id);
            let mut draft = back;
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
            cwd: self.start_folder(),
            agent: "omp".to_string(),
            model,
            effort,
            instructions,
            task,
            ..Default::default()
        };
        self.launch_session(start, record, then, cx);
    }

    /// Starts an agent and shows its session. `record` gets the address before that, `then` once
    /// it is shown, or `None` if it couldn't be started.
    fn launch_session(
        &mut self,
        start: AgentStart,
        record: impl FnOnce(&mut Self, &str, &mut Context<Self>) + 'static,
        then: impl FnOnce(&mut Self, Option<&str>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.herdr.clone() else {
            let offline = tr(self.lang, "herdr is offline", "herdr 未连接").to_string();
            self.flash_banner(offline, cx);
            then(self, None, cx);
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
                    app.select_pane(id.clone(), cx);
                    app.active_bot_id = app
                        .partition
                        .home_pane_by_bot
                        .iter()
                        .find(|(_, pane)| **pane == id)
                        .map(|(bot, _)| bot.clone());
                    then(app, Some(&address), cx);
                }
                Err(err) => {
                    app.flash_banner(err.to_string(), cx);
                    then(app, None, cx);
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
            .or_else(|| self.active_pane().map(|p| p.cwd.clone()).filter(|c| !c.is_empty()))
            .or_else(|| self.sessions.snapshot().panes.first().map(|p| p.cwd.clone()))
            .or_else(|| dirs::home_dir().map(|p| p.to_string_lossy().to_string()))
            .unwrap_or_else(|| "/".to_string());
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
        self.launch_session(start, |_, _, _| {}, |_, _, _| {}, cx);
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
