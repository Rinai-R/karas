//! Starting sessions: a bot's, or one from the new session dialog.

use gpui::{Context, Entity, Focusable, Window, prelude::*};
use karas_core::bots::workspace::KarasProfileSession;
use karas_core::herdr::computer::{Found, folder_here};
use karas_core::herdr::{AgentStart, HerdrClient, HerdrPane, KNOWN_AGENT_CLIS};
use karas_core::remote::computers::{Computers, Told};
use karas_core::remote::pairing::explain;
use karas_core::system::i18n::{Trouble, tr};
use karas_core::system::reason::Reason;
use serde_json::json;

use super::remote::RemoteAct;
use super::telling::About;
use super::topics::bot_key;
use super::{ActiveModal, KarasApp};
use crate::chat::composer_extras::ComposerDraft;
use crate::settings::remote_page::{computer_standing, machine_standing};
use crate::settings::settings_modal::SettingsPage;
use crate::ui::chips::Picked;
use crate::ui::components::{InputEvent, KarasTextInput};
use crate::ui::sheet::Dot;
use crate::ui::theme::KarasTheme;

pub(super) const OFFLINE: Trouble = Trouble("herdr is offline", "herdr 未连接");
const NOT_STARTED: Trouble = Trouble("The session didn't start", "会话没有启动");

/// The agents that are offered even where they aren't installed, which says that they could be.
const USUAL: [&str; 4] = ["omp", "claude", "codex", "opencode"];

/// Where a session runs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Here,
    /// On a computer that is worked with through the Karas there, by its id.
    Paired(String),
    /// On one that herdr-core reaches with ssh, by its name.
    Ssh(String),
}

impl Place {
    pub fn id(&self) -> &str {
        match self {
            Self::Here => "here",
            Self::Paired(id) | Self::Ssh(id) => id,
        }
    }

    /// As it is remembered.
    fn key(&self) -> String {
        match self {
            Self::Here => String::new(),
            Self::Paired(id) => format!("paired:{id}"),
            Self::Ssh(name) => format!("ssh:{name}"),
        }
    }
}

/// A computer, as the dialog offers it.
#[derive(Clone)]
pub struct Choice {
    pub place: Place,
    pub name: String,
    pub is_ssh: bool,
    pub dot: Option<Dot>,
    /// How it is, for one that isn't ready.
    pub status: String,
    pub is_ready: bool,
    pub fix: Option<(&'static str, RemoteAct)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRow {
    pub agent: String,
    /// Also if that isn't known.
    pub installed: bool,
}

/// What can be done in the dialog.
#[derive(Clone)]
pub enum NewAct {
    Close,
    Place(Place),
    /// Gets the computer back, or whatever else it needs.
    Fix,
    /// Shows the folders, or puts them away.
    Folders,
    PointFolder(usize),
    Folder(usize),
    Browse,
    TypePath,
    TakePath,
    LeavePath,
    /// Takes a folder that is there.
    Instead,
    Point(String),
    Start(String),
    Retry,
    Dismiss,
}

pub struct NewSession {
    pub place: Place,
    pub folder: String,
    /// The one that Enter starts, if it is installed there.
    pub agent: String,
    pub folders_open: bool,
    pub folder_at: usize,
    /// A path is being typed.
    pub typing: bool,
    pub path: Entity<KarasTextInput>,
    /// The folder isn't there.
    pub missing: bool,
    pub starting: bool,
    /// Why it wasn't started.
    pub failed: Option<Reason>,
    pub names: Picked,
    /// What was found on the computer reached with ssh that is picked.
    agents: Option<Vec<String>>,
    /// Counts what is asked about, so that an answer that comes late is known.
    turn: u64,
}

impl NewSession {
    pub fn new(theme: &KarasTheme, window: &mut Window, cx: &mut Context<KarasApp>) -> Self {
        let path = cx.new(|cx| {
            let mut input = KarasTextInput::new(cx, "~/project", false, true);
            input.apply_theme(theme);
            input.monospace = true;
            input
        });
        cx.subscribe_in(&path, window, |app, _, event, window, cx| match event {
            InputEvent::Submitted(_) => app.act_on_new_session(NewAct::TakePath, window, cx),
            _ => cx.notify(),
        })
        .detach();
        Self {
            place: Place::Here,
            folder: String::new(),
            agent: String::new(),
            folders_open: false,
            folder_at: 0,
            typing: false,
            path,
            missing: false,
            starting: false,
            failed: None,
            names: Picked::default(),
            agents: None,
            turn: 0,
        }
    }

    /// What was said of the folder or of a start is about something else now.
    fn begin_anew(&mut self) -> u64 {
        (self.missing, self.failed, self.folders_open, self.typing) = (false, None, false, false);
        self.turn += 1;
        self.turn
    }
}

/// Looks for a folder where a session is to be started, and for agents if that has to be asked.
fn look_in(
    place: &Place,
    folder: &str,
    client: Option<&HerdrClient>,
    computers: Option<&Computers>,
) -> anyhow::Result<Found> {
    match place {
        Place::Here => Ok(Found { folder: folder_here(folder), agents: Vec::new() }),
        Place::Paired(id) => {
            let found = computers.ok_or(OFFLINE)?.ask(id, "folder", &json!({ "folder": folder }))?;
            Ok(Found { folder: found.as_str().map(str::to_string), agents: Vec::new() })
        }
        Place::Ssh(name) => client.ok_or(OFFLINE)?.look_at(name, folder, KNOWN_AGENT_CLIS),
    }
}

impl KarasApp {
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
        let record = move |app: &mut Self, address: &str, cx: &mut Context<Self>| {
            let session = KarasProfileSession::of_bot(&bot, &base_prompt, home, address);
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
            app.composer_mem.save_draft(&format!("hc:{address}"), draft);
        };
        let message = task.clone();
        let then = move |app: &mut Self, started: anyhow::Result<&str>, cx: &mut Context<Self>| {
            if !home {
                return;
            }
            if let Ok(address) = started {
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

    /// Opens the new session dialog for `cwd`, or for the workspace in view, or else for where the last
    /// one was started. Closes it if it is open.
    pub(super) fn open_new_chat(&mut self, cwd: Option<String>, cx: &mut Context<Self>) {
        cx.notify();
        if self.active_modal == ActiveModal::NewChat {
            self.active_modal = ActiveModal::None;
            return;
        }
        self.watch_machines(cx);
        let wanted = cwd.or_else(|| self.workspace_folder());
        let last = self.activity.last_place().to_string();
        let ready = self.new_session_choices().into_iter().find(|c| c.is_ready && c.place.key() == last);
        let place = ready.filter(|_| wanted.is_none()).map(|choice| choice.place).unwrap_or_default();
        self.new_session.starting = false;
        self.new_session.names.set(None);
        self.new_session.agent = self.activity.last_agent().to_string();
        self.active_modal = ActiveModal::NewChat;
        self.set_new_session_place(place, wanted, cx);
    }

    fn set_new_session_place(&mut self, place: Place, folder: Option<String>, cx: &mut Context<Self>) {
        self.new_session.place = place;
        self.new_session.agents = None;
        self.new_session.folder.clear();
        let last = self.activity.last_folder(&self.new_session.place.key()).map(str::to_string);
        let usual = || match self.new_session.place {
            Place::Here => {
                let open = self.active_pane().and_then(|pane| pane.local_folder());
                open.map_or_else(|| self.start_folder(), str::to_string)
            }
            _ => self.new_session_folders().into_iter().next().unwrap_or_else(|| "~".to_string()),
        };
        let folder = folder.or(last).unwrap_or_else(usual);
        self.set_new_session_folder(folder, cx);
    }

    /// Takes a folder, and looks whether it is there.
    pub(super) fn set_new_session_folder(&mut self, folder: String, cx: &mut Context<Self>) {
        self.new_session.folder = folder.clone();
        let turn = self.new_session.begin_anew();
        let (place, client, computers) =
            (self.new_session.place.clone(), self.herdr.clone(), self.remote.computers.clone());
        cx.notify();
        let look = move || look_in(&place, &folder, client.as_ref(), computers.as_ref());
        let looked = cx.background_executor().spawn(async move { look() });
        cx.spawn(async move |this, cx| {
            let looked = looked.await;
            let _ = this.update(cx, |app, cx| {
                let state = &mut app.new_session;
                if state.turn != turn {
                    return;
                }
                match looked {
                    Ok(found) => {
                        state.agents = Some(found.agents).filter(|agents| !agents.is_empty());
                        state.missing = found.folder.is_none() && !state.starting;
                        if let Some(folder) = found.folder.filter(|_| state.folder.starts_with('~')) {
                            state.folder = folder;
                        }
                    }
                    // A Karas from before it could be asked, or one that is gone just now.
                    Err(err) => log::debug!("whether a folder is there isn't known: {err:#}"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// This computer and all others, also those that can't be used now.
    pub(super) fn new_session_choices(&self) -> Vec<Choice> {
        let lang = self.lang;
        let here = Choice {
            place: Place::Here,
            name: tr(lang, "This Mac", "本机").to_string(),
            is_ssh: false,
            dot: None,
            status: String::new(),
            is_ready: true,
            fix: None,
        };
        let paired = self.remote.computers().into_iter().filter(|computer| !computer.name.is_empty());
        let paired = paired.map(|computer| {
            let standing = computer_standing(&computer, lang);
            Choice {
                place: Place::Paired(computer.id),
                name: computer.name,
                is_ssh: false,
                dot: Some(standing.dot),
                status: standing.text,
                is_ready: computer.reach.is_online() && computer.home.online,
                fix: standing.fix,
            }
        });
        let by_ssh = self.remote.machines.iter().map(|machine| {
            let standing = machine_standing(machine, 0, lang);
            Choice {
                place: Place::Ssh(machine.name.clone()),
                name: machine.name.clone(),
                is_ssh: true,
                dot: Some(standing.dot),
                status: standing.text,
                is_ready: machine.line == karas_core::work::Line::Connected,
                fix: standing.fix,
            }
        });
        std::iter::once(here).chain(paired).chain(by_ssh).collect()
    }

    /// The computer that is picked, unless it was removed.
    pub(super) fn new_session_choice(&self) -> Option<Choice> {
        self.new_session_choices().into_iter().find(|choice| choice.place == self.new_session.place)
    }

    /// The folders to choose from: those of the sessions there, and the one it is on.
    pub(super) fn new_session_folders(&self) -> Vec<String> {
        let sessions = self.sessions.snapshot();
        let mut all: Vec<String> = match &self.new_session.place {
            Place::Here => sessions.workspaces.iter().map(|w| w.folder.clone()).collect(),
            Place::Paired(id) => {
                let computer = self.remote.computers().into_iter().find(|computer| computer.id == *id);
                computer.map(|computer| computer.home.folders.clone()).unwrap_or_default()
            }
            Place::Ssh(name) => {
                let there = sessions.panes.iter().filter(|pane| pane.machine() == Some(name));
                there.map(|pane| pane.cwd.clone()).collect()
            }
        };
        let last = self.activity.last_folder(&self.new_session.place.key()).unwrap_or_default();
        all.extend([last.to_string(), self.new_session.folder.clone()]);
        let mut folders = Vec::new();
        for folder in all {
            if !folder.is_empty() && !folders.contains(&folder) {
                folders.push(folder);
            }
        }
        folders
    }

    pub(super) fn new_session_agents(&self) -> Vec<AgentRow> {
        let (found, has_terminal) = match &self.new_session.place {
            Place::Here => (self.sessions.snapshot().installed_agents.clone(), true),
            // No terminal of it could be shown here.
            Place::Paired(id) => {
                let computer = self.remote.computers().into_iter().find(|computer| computer.id == *id);
                (computer.map(|computer| computer.home.agents.clone()).unwrap_or_default(), false)
            }
            Place::Ssh(_) => (self.new_session.agents.clone().unwrap_or_default(), true),
        };
        let found: Vec<String> = found.into_iter().filter(|agent| agent != "shell").collect();
        let others = found.iter().filter(|agent| !USUAL.contains(&agent.as_str())).cloned();
        let agents = USUAL.map(str::to_string).into_iter().chain(others);
        // If nothing is known to be there, it isn't known what isn't.
        let row = |agent: String| AgentRow { installed: found.is_empty() || found.contains(&agent), agent };
        let terminal = has_terminal.then(|| AgentRow { agent: "shell".to_string(), installed: true });
        agents.map(row).chain(terminal).collect()
    }

    /// The agent that Enter starts.
    pub(super) fn new_session_agent(&self) -> String {
        let rows = self.new_session_agents();
        let can = |row: &&AgentRow| row.installed;
        let picked = rows.iter().filter(can).find(|row| row.agent == self.new_session.agent);
        picked.or_else(|| rows.iter().find(can)).map(|row| row.agent.clone()).unwrap_or_default()
    }

    pub(super) fn act_on_new_session(&mut self, act: NewAct, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        if matches!(act, NewAct::Close) {
            self.active_modal = ActiveModal::None;
            return;
        }
        // What was asked for can't be taken back.
        if self.new_session.starting {
            return;
        }
        match act {
            NewAct::Close => {}
            NewAct::Place(place) if place == self.new_session.place => {}
            NewAct::Place(place) => self.set_new_session_place(place, None, cx),
            NewAct::Fix => self.fix_new_session_place(window, cx),
            NewAct::Folders => {
                let folders = self.new_session_folders();
                let state = &mut self.new_session;
                state.folders_open ^= true;
                state.typing = false;
                state.folder_at = folders.iter().position(|folder| *folder == state.folder).unwrap_or(0);
            }
            NewAct::PointFolder(at) => self.new_session.folder_at = at,
            NewAct::Folder(at) => {
                if let Some(folder) = self.new_session_folders().into_iter().nth(at) {
                    self.set_new_session_folder(folder, cx);
                }
            }
            NewAct::Browse => self.browse_new_session_folder(cx),
            NewAct::TypePath => {
                self.new_session.typing = true;
                let folder = self.new_session.folder.clone();
                self.new_session.path.update(cx, |input, cx| {
                    input.set_text(folder, cx);
                    input.select_all(cx);
                });
                window.focus(&self.new_session.path.focus_handle(cx), cx);
            }
            NewAct::TakePath => {
                let path = self.new_session.path.read(cx).text().trim().to_string();
                window.focus(&self.focus_handle, cx);
                match path.is_empty() {
                    true => self.new_session.typing = false,
                    false => self.set_new_session_folder(path, cx),
                }
            }
            NewAct::LeavePath => {
                self.new_session.typing = false;
                window.focus(&self.focus_handle, cx);
            }
            NewAct::Instead => {
                let other = |folder: &String| *folder != self.new_session.folder;
                if let Some(folder) = self.new_session_folders().into_iter().find(other) {
                    self.set_new_session_folder(folder, cx);
                }
            }
            NewAct::Point(agent) => self.new_session.agent = agent,
            NewAct::Start(agent) => self.start_new_session(agent, cx),
            NewAct::Retry => self.start_new_session(self.new_session_agent(), cx),
            NewAct::Dismiss => self.new_session.failed = None,
        }
    }

    fn fix_new_session_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, act)) = self.new_session_choice().and_then(|choice| choice.fix) else { return };
        if matches!(act, RemoteAct::GoAdd) {
            self.active_modal = ActiveModal::Settings;
            self.navigate_settings(SettingsPage::Remote, 1.0, cx);
        }
        self.act_on_remote(act, window, cx);
    }

    fn browse_new_session_folder(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr(self.lang, "Choose", "选择").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |app, cx| {
                if app.new_session.place == Place::Here {
                    app.set_new_session_folder(path.to_string_lossy().into_owned(), cx);
                }
            });
        })
        .detach();
    }

    /// Starts `agent` with what is picked. The dialog stays until it runs, and says why if it doesn't.
    fn start_new_session(&mut self, agent: String, cx: &mut Context<Self>) {
        let is_ready = self.new_session_choice().is_some_and(|choice| choice.is_ready);
        let can = self.new_session_agents().iter().any(|row| row.agent == agent && row.installed);
        if !is_ready || !can || self.new_session.missing || self.new_session.starting {
            return;
        }
        let turn = self.new_session.begin_anew();
        self.new_session.agent.clone_from(&agent);
        self.new_session.starting = true;
        cx.notify();
        let (place, folder) = (self.new_session.place.clone(), self.new_session.folder.clone());
        let name = self.new_session_choice().map(|choice| choice.name).unwrap_or_default();
        let (client, computers) = (self.herdr.clone(), self.remote.computers.clone());
        let workspace = self.workspace_label();
        let (on, kind) = (place.clone(), agent.clone());
        let start = move || -> anyhow::Result<HerdrPane> {
            // It may not have been looked for yet, and only that computer knows where its home is.
            let is_in_home = folder.starts_with('~');
            let found = is_in_home.then(|| look_in(&on, &folder, client.as_ref(), computers.as_ref()).ok()?.folder);
            let folder = found.flatten().unwrap_or(folder);
            let cwd = folder.clone();
            let here = |on: String, workspace: String| {
                let start = AgentStart { cwd, agent: kind, workspace, on, ..Default::default() };
                client.ok_or(OFFLINE)?.run_agent(&start)
            };
            match on {
                Place::Here => here(String::new(), workspace),
                Place::Ssh(name) => here(name, String::new()),
                Place::Paired(id) => {
                    // An older Karas takes `~` for a name.
                    let folder = if folder == "~" { String::new() } else { folder };
                    let params = json!({ "agent": agent, "folder": folder });
                    let started = computers.ok_or(OFFLINE)?.ask(&id, "start", &params)?;
                    let id = started["session"].as_str().unwrap_or_default().to_string();
                    // Until that computer tells of it.
                    Ok(Told { id, agent, folder, state: "done".into(), ..Default::default() }.pane(&name))
                }
            }
        };
        let started = cx.background_executor().spawn(async move { start() });
        cx.spawn(async move |this, cx| {
            let started = started.await;
            let _ = this.update(cx, |app, cx| app.end_new_session(turn, place, started, cx));
        })
        .detach();
    }

    fn end_new_session(
        &mut self,
        turn: u64,
        place: Place,
        started: anyhow::Result<HerdrPane>,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let is_it = self.new_session.turn == turn;
        let shown = is_it && self.active_modal == ActiveModal::NewChat;
        self.new_session.starting &= !is_it;
        let pane = match started {
            Ok(pane) => pane,
            Err(err) => {
                log::warn!("a session wasn't started: {err:#}");
                let why = explain(&self.told_by_far(err), self.lang);
                if !shown {
                    let failed = tr(self.lang, NOT_STARTED.0, NOT_STARTED.1);
                    return self.show_error(About::Other, failed, &anyhow::anyhow!(why.text), cx);
                }
                self.new_session.failed = Some(why);
                return;
            }
        };
        if is_it {
            let (agent, folder) = (self.new_session.agent.clone(), self.new_session.folder.clone());
            self.activity.note_start(&agent, &place.key(), &folder);
        }
        if shown {
            self.active_modal = ActiveModal::None;
        }
        let id = pane.id.clone();
        self.sessions.started(pane);
        self.sessions_changed(cx);
        self.select_pane(id, cx);
        self.feed.begins();
    }

    /// Goes back one step in the dialog. False if there is none but to close it.
    pub(super) fn step_back_in_new_session(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let state = &mut self.new_session;
        if state.typing {
            state.typing = false;
            window.focus(&self.focus_handle, cx);
        } else if state.folders_open {
            state.folders_open = false;
        } else {
            return false;
        }
        true
    }

    pub(super) fn on_new_chat_key(&mut self, key: &str, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let step = |at: usize, by: isize, count: usize| (at as isize + by).rem_euclid(count.max(1) as isize) as usize;
        if key == "tab" {
            let choices = self.new_session_choices();
            let at = choices.iter().position(|choice| choice.place == self.new_session.place).unwrap_or(0);
            let next = choices[step(at, if back { -1 } else { 1 }, choices.len())].place.clone();
            return self.act_on_new_session(NewAct::Place(next), window, cx);
        }
        if !self.new_session_choice().is_some_and(|choice| choice.is_ready) {
            if key == "enter" {
                self.act_on_new_session(NewAct::Fix, window, cx);
            }
            return;
        }
        let folders = self.new_session_folders();
        if self.new_session.folders_open {
            let at = self.new_session.folder_at;
            let act = match key {
                "up" => NewAct::PointFolder(step(at, -1, folders.len())),
                "down" => NewAct::PointFolder(step(at, 1, folders.len())),
                "enter" => NewAct::Folder(at),
                _ => return,
            };
            return self.act_on_new_session(act, window, cx);
        }
        let agents: Vec<String> =
            self.new_session_agents().into_iter().filter(|row| row.installed).map(|row| row.agent).collect();
        let picked = self.new_session_agent();
        let at = agents.iter().position(|agent| *agent == picked).unwrap_or(0);
        let folder_at = folders.iter().position(|folder| *folder == self.new_session.folder).unwrap_or(0);
        let agent = |at: usize| agents.get(at).cloned().unwrap_or_default();
        let act = match key {
            "up" => NewAct::Point(agent(step(at, -1, agents.len()))),
            "down" => NewAct::Point(agent(step(at, 1, agents.len()))),
            "home" => NewAct::Point(agent(0)),
            "end" => NewAct::Point(agent(agents.len().saturating_sub(1))),
            "left" if folders.len() > 1 => NewAct::Folder(step(folder_at, -1, folders.len())),
            "right" if folders.len() > 1 => NewAct::Folder(step(folder_at, 1, folders.len())),
            "space" | "/" => NewAct::Folders,
            "enter" if self.new_session.missing => NewAct::Instead,
            "enter" => NewAct::Start(picked),
            _ => match key.parse::<usize>() {
                // The number is the row's own, also where one that isn't installed is before it.
                Ok(n @ 1..=9) => match self.new_session_agents().into_iter().nth(n - 1) {
                    Some(row) if row.installed => NewAct::Start(row.agent),
                    _ => return,
                },
                _ => return,
            },
        };
        self.act_on_new_session(act, window, cx);
    }
}
