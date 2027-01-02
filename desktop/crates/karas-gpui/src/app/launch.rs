//! Starting sessions: a bot's, or one from the new session picker.

use gpui::Context;
use karas_core::bots::workspace::KarasProfileSession;
use karas_core::herdr::AgentStart;
use karas_core::system::i18n::{Trouble, tr};

use super::telling::About;
use super::topics::bot_key;
use super::{ActiveModal, KarasApp};
use crate::chat::composer_extras::ComposerDraft;
use crate::settings::settings_modal::launchable_agents;

pub(super) const OFFLINE: Trouble = Trouble("herdr is offline", "herdr 未连接");
const NOT_STARTED: Trouble = Trouble("The session didn't start", "会话没有启动");

impl KarasApp {
    /// Shows the main session of the open bot once it has one that wasn't started here, as a trigger
    /// or a phone may do. What is sent from its empty page would start another.
    pub(super) fn follow_bot(&mut self, cx: &mut Context<Self>) {
        let bot = self.active_bot_id.as_ref().filter(|_| self.active_pane_id.is_none() && !self.topics.is_shown());
        let has_main = |bot: &&String| self.partition.home_pane_by_bot.contains_key(*bot);
        let bot = bot.filter(has_main).filter(|bot| !self.starting_bots.contains_key(*bot)).cloned();
        if let Some(bot) = bot {
            self.select_bot(bot, cx);
        }
    }

    /// What was written on the empty page of a bot goes to its session.
    pub(super) fn move_bot_draft(&mut self, bot_id: &str, pane_id: &str, cx: &mut Context<Self>) {
        let key = bot_key(bot_id);
        if self.composer_key().as_ref() == Some(&key) {
            self.stash_draft(cx);
            self.composer_input.update(cx, |input, cx| input.clear(cx));
        }
        let draft = self.composer_mem.take_draft(&key);
        if !draft.is_empty() {
            self.composer_mem.save_draft(pane_id, draft);
        }
    }

    /// Starts the bot's session with what is in the composer.
    pub(super) fn start_bot_chat(&mut self, bot_id: String, text: String, cx: &mut Context<Self>) {
        if self.starting_bots.contains_key(&bot_id) {
            return;
        }
        self.dictation = None;
        let draft = ComposerDraft { text, ..self.take_composer(cx) };
        cx.notify();
        if draft.has_notes() {
            return self.start_bot_with_notes(bot_id, draft, cx);
        }
        let message = draft.plain();
        self.starting_bots.insert(bot_id.clone(), message.clone());
        self.launch_bot_session(bot_id, true, message, draft, cx);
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
        let main_of = if home { bot_id.clone() } else { String::new() };
        let begun = chrono::Utc::now().timestamp_millis();
        let record = move |app: &mut Self, address: &str, cx: &mut Context<Self>| {
            let session = KarasProfileSession::of_bot(&bot, &base_prompt, home, address);
            let live = app.sessions.snapshot().panes.clone();
            app.change_workspace(cx, |wf| match home {
                true => wf.add_main(session, begun, &live),
                false => wf.sessions.push(session),
            });
            if !home {
                app.expanded_bots.insert(bot);
                return;
            }
            app.starting_bots.remove(&bot);
            // What was written meanwhile goes to the session.
            app.move_bot_draft(&bot, &format!("hc:{address}"), cx);
        };
        let message = task.clone();
        let then = move |app: &mut Self, started: anyhow::Result<&str>, cx: &mut Context<Self>| {
            if !home {
                return;
            }
            let stop = app.stops.remove(&key);
            if let Ok(address) = started {
                app.stops.extend(stop.map(|until| (format!("hc:{address}"), until)));
                return app.note_sent(address, "start", &message);
            }
            app.starting_bots.remove(&bot_id);
            app.put_back_draft(&key, back, cx);
        };
        let (model, effort) = if home {
            (self.start_model.clone(), self.start_effort.clone())
        } else {
            Default::default()
        };
        // The bot itself is in no workspace.
        let (folder, workspace) =
            if home { Default::default() } else { (self.workspace_folder(), self.workspace_label()) };
        let start = AgentStart {
            cwd: folder.unwrap_or_else(|| self.start_folder()),
            agent: "omp".to_string(),
            model,
            effort,
            instructions,
            task,
            bot: main_of,
            workspace,
            ..Default::default()
        };
        self.launch_session(start, record, then, cx);
    }

    /// Starts an agent, and shows its session or why that failed. `record` gets the address before
    /// that, `then` once it is shown, or why it couldn't be started.
    fn launch_session(
        &mut self,
        start: AgentStart,
        record: impl FnOnce(&mut Self, &str, &mut Context<Self>) + 'static,
        then: impl FnOnce(&mut Self, anyhow::Result<&str>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.herdr.clone() else {
            self.show_error(About::Other, tr(self.lang, NOT_STARTED.0, NOT_STARTED.1), &OFFLINE.into(), cx);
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
                    app.select_pane(id, cx);
                    app.feed.begins();
                    then(app, Ok(&address), cx);
                }
                Err(err) => {
                    app.show_error(About::Other, tr(app.lang, NOT_STARTED.0, NOT_STARTED.1), &err, cx);
                    then(app, Err(err), cx);
                }
            });
        })
        .detach();
    }

    /// Opens the new session picker for `cwd`, or for the workspace or the folder in view; closes it if it is open.
    pub(super) fn open_new_chat(&mut self, cwd: Option<String>, cx: &mut Context<Self>) {
        cx.notify();
        if self.active_modal == ActiveModal::NewChat {
            self.active_modal = ActiveModal::None;
            return;
        }
        self.new_chat_cwd = cwd
            .or_else(|| self.workspace_folder())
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
        let start = AgentStart {
            cwd: self.new_chat_cwd.clone(),
            agent,
            workspace: self.workspace_label(),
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
