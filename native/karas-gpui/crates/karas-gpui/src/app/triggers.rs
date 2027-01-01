//! Lets the triggers go off while the app is open, and what the user does with them.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gpui::{AnyElement, Context, Pixels, px};
use karas_core::config::karas_config_dir;
use karas_core::i18n::tr;
use karas_core::triggers::{
    Clock, Engine, Job, Landed, Main, Said, Session, Setup, Stage, To, Trigger, View,
};
use parking_lot::Mutex;

use super::launch::Starter;
use super::sends::Origin;
use super::telling::About;
use super::{ActiveModal, KarasApp, defer_app};
use crate::dialog::AROUND_BODY;
use crate::sidebar::{pane_is_working, pane_needs_attention};
use crate::theme::KarasTheme;
use crate::trigger_form::{
    Fields, Form, FormProps, Note, Shown, TriggerAct, render_trigger_form, render_triggers,
};

const LOOK: Duration = Duration::from_secs(1);

pub(super) struct TriggersState {
    pub(super) engine: Arc<Mutex<Engine>>,
    /// The engine's, for drawing without waiting for it.
    pub(super) clock: Clock,
    pub(super) list: Vec<Trigger>,
    /// What the sidebar says of them, by bot.
    pub(super) notes: HashMap<String, Note>,
    fires: bool,
    problem: Option<Said>,
    form: Option<Form>,
    pub(super) fields: Fields,
}

impl TriggersState {
    pub(super) fn new(theme: &KarasTheme, cx: &mut Context<KarasApp>) -> Self {
        let clock: Clock = Arc::new(|| chrono::Utc::now().timestamp_millis());
        let mut engine = Engine::new(karas_config_dir(), karas_core::STABLE, clock.clone());
        let (list, problem) = match engine.triggers() {
            Ok(list) => (list, None),
            Err(err) => (Vec::new(), Some(Said::of(&err))),
        };
        let fields = Fields::new(theme, cx);
        let engine = Arc::new(Mutex::new(engine));
        Self { engine, clock, list, notes: HashMap::new(), fires: true, problem, form: None, fields }
    }
}

impl KarasApp {
    /// Looks every second what is due, for as long as the app is open.
    pub(super) fn follow_triggers(&mut self, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOK).await;
                let Ok((engine, view)) =
                    this.read_with(cx, |app, _| (app.triggers.engine.clone(), app.trigger_view()))
                else {
                    break;
                };
                let look = async move {
                    let mut engine = engine.lock();
                    let jobs = engine.tick(&view);
                    (jobs, engine.fires())
                };
                let (jobs, fires) = cx.background_executor().spawn(look).await;
                let took = this.update(cx, |app, cx| {
                    if app.triggers.fires != fires {
                        app.triggers.fires = fires;
                        cx.notify();
                    }
                    match jobs {
                        Ok(jobs) => {
                            app.reread_triggers(cx);
                            jobs.into_iter().for_each(|job| app.carry_out(job, cx));
                        }
                        Err(err) => {
                            log::warn!("triggers can't go off: {err:#}");
                            app.triggers.problem = Some(Said::of(&err));
                            cx.notify();
                        }
                    }
                });
                if took.is_err() {
                    break;
                }
            }
        });
        self._bg_tasks.push(task);
    }

    /// The bots and sessions, for the engine to decide by.
    fn trigger_view(&self) -> View {
        let snapshot = self.sessions.snapshot();
        let panes = &snapshot.panes;
        let core = self.herdr.as_ref().filter(|_| snapshot.online).map(|core| core.socket().to_path_buf());
        let main = |bot: &String| {
            let home = self.partition.home_pane_by_bot.get(bot);
            match home.and_then(|id| panes.iter().find(|p| p.id == *id && p.ended.is_none())) {
                Some(pane) if self.takes_message(pane) => Main::Free(pane.address.clone()),
                None if !self.starting_bots.contains_key(bot) => Main::None,
                _ => Main::Busy,
            }
        };
        let runs = self.triggers.list.iter().flat_map(|t| &t.state.runs);
        let running = runs.filter(|run| run.stage == Stage::Running).map(|run| &run.address);
        let session = |address: &String| {
            let pane = panes.iter().find(|p| p.address == *address)?;
            let of_run = panes.iter().filter(|p| p.address == *address || p.started_by.contains(address));
            let session = Session {
                busy: of_run.into_iter().any(|p| {
                    pane_is_working(p) || pane_needs_attention(p) && p.error.is_empty()
                }),
                turns: pane.turns,
                error: pane.error.clone(),
                over: pane.ended.is_some(),
            };
            Some((address.clone(), session))
        };
        View {
            core,
            bots: self.workspace.bots.iter().map(|bot| (bot.id.clone(), main(&bot.id))).collect(),
            sessions: running.filter_map(session).collect(),
        }
    }

    fn reread_triggers(&mut self, cx: &mut Context<Self>) {
        let list = self.triggers.engine.lock().triggers();
        let (list, problem) = match list {
            Ok(list) => (list, None),
            Err(err) => (std::mem::take(&mut self.triggers.list), Some(Said::of(&err))),
        };
        if self.triggers.list != list || self.triggers.problem != problem {
            (self.triggers.list, self.triggers.problem) = (list, problem);
            cx.notify();
        }
        let notes = self.trigger_notes();
        if self.triggers.notes != notes {
            self.triggers.notes = notes;
            cx.notify();
        }
    }

    fn carry_out(&mut self, job: Job, cx: &mut Context<Self>) {
        let Job { run, bot, to, text } = job;
        let begun = self.triggers.engine.lock().begin(&run);
        match begun {
            Ok(true) => {}
            Ok(false) => return,
            Err(err) => return log::error!("a trigger isn't carried out: {err:#}"),
        }
        // The user may have been quicker since the engine looked.
        let main = self.trigger_view().bots.remove(&bot);
        let free = match &to {
            To::New { main: false, .. } => true,
            To::New { .. } => main == Some(Main::None),
            To::Session(address) => main.as_ref() == Some(&Main::Free(address.clone())),
        };
        if !free {
            let put_back = self.triggers.engine.lock().put_back(&run);
            if let Err(err) = put_back {
                log::error!("a trigger isn't put back: {err:#}");
            }
            return;
        }
        match to {
            To::New { folder, main } => {
                if main {
                    self.starting_bots.insert(bot.clone(), text.clone());
                }
                self.launch_bot_session(bot, main, text, Starter::Trigger { run, folder }, cx);
            }
            To::Session(address) => {
                self.send_message(&address, text, Vec::new(), Origin::Trigger(run), cx);
            }
        }
    }

    /// Notes what became of a run that was carried out.
    pub(super) fn trigger_landed(
        &mut self,
        run: &str,
        landed: anyhow::Result<Landed>,
        cx: &mut Context<Self>,
    ) {
        let noted = self.triggers.engine.lock().finish(run, landed);
        if let Err(err) = noted {
            log::error!("what became of a trigger isn't kept: {err:#}");
        }
        self.reread_triggers(cx);
    }

    /// The triggers of a bot go with it.
    pub(super) fn forget_triggers_of(&mut self, bot: &str, cx: &mut Context<Self>) {
        let removed = self.triggers.engine.lock().remove_bot(bot);
        if let Err(err) = removed {
            let failed = tr(self.lang, "Its triggers are still there", "它的触发器没有删掉");
            self.show_error(About::Other, failed, &err, cx);
        }
        self.reread_triggers(cx);
    }

    fn trigger_notes(&self) -> HashMap<String, Note> {
        let now = (self.triggers.clock)();
        let note = |bot: &str| Note::of(&self.triggers.list, bot, now, self.lang);
        let mut notes = HashMap::new();
        for trigger in &self.triggers.list {
            let bot = &trigger.setup.bot;
            if !notes.contains_key(bot)
                && let Some(note) = note(bot)
            {
                notes.insert(bot.clone(), note);
            }
        }
        notes
    }

    pub(super) fn act_on_trigger(&mut self, act: TriggerAct, cx: &mut Context<Self>) {
        cx.notify();
        match act {
            TriggerAct::New => {
                let bot = self.bot_draft.id.clone();
                let main = self.partition.home_pane_by_bot.get(&bot);
                let main = main.and_then(|id| self.sessions.snapshot().panes.iter().find(|p| p.id == *id));
                let folder = main.and_then(|p| p.local_folder()).map(str::to_string);
                let folder = folder.unwrap_or_else(|| self.start_folder());
                self.triggers.form = Some(Form::new(&bot, folder, self.lang, &self.triggers.fields, cx));
                self.active_modal = ActiveModal::Trigger;
            }
            TriggerAct::Open(id) => {
                let Some(trigger) = self.triggers.list.iter().find(|t| t.id == id) else { return };
                if let Some(form) = Form::of(trigger, &self.triggers.fields, cx) {
                    self.triggers.form = Some(form);
                    self.active_modal = ActiveModal::Trigger;
                }
            }
            TriggerAct::Turn(id, on) => {
                let turned = self.triggers.engine.lock().turn(&id, on);
                if let Err(err) = turned {
                    let failed = match on {
                        true => tr(self.lang, "The trigger isn't on", "触发器没有打开"),
                        false => tr(self.lang, "The trigger isn't off", "触发器没有关掉"),
                    };
                    let why = anyhow::anyhow!(Said::of(&err).text(self.lang).to_string());
                    self.show_error(About::Other, failed, &why, cx);
                }
                self.reread_triggers(cx);
            }
            TriggerAct::Set(change) => {
                if let Some(form) = &mut self.triggers.form {
                    form.change(change);
                }
            }
            TriggerAct::PickFolder => self.pick_trigger_folder(cx),
            TriggerAct::Save => {
                let saved = self.with_form(cx, |engine, form, mut setup, _| {
                    // It may have turned itself off since the form was opened.
                    let now = engine.triggers()?;
                    if let Some(now) = now.iter().find(|t| form.id.as_ref() == Some(&t.id)) {
                        setup.on = now.setup.on;
                    }
                    engine.save(form.id.as_deref(), setup).map(drop)
                });
                if saved {
                    self.active_modal = ActiveModal::BotEditor;
                }
            }
            TriggerAct::Delete => {
                let deleted = self.with_id(cx, |engine, id| engine.remove(id));
                if deleted {
                    self.active_modal = ActiveModal::BotEditor;
                }
            }
            TriggerAct::Try => {
                self.with_form(cx, |engine, form, setup, view| {
                    form.preview = Some(engine.preview(form.id.as_deref(), &setup, view)?);
                    Ok(())
                });
            }
            TriggerAct::RunNow => {
                self.with_id(cx, |engine, id| engine.run_now(id));
            }
            TriggerAct::Show(address) => {
                let pane = self.sessions.snapshot().panes.iter().find(|p| p.address == address);
                if let Some(id) = pane.map(|p| p.id.clone()) {
                    self.active_modal = ActiveModal::None;
                    self.select_pane(id, cx);
                }
            }
            TriggerAct::Close => self.active_modal = ActiveModal::BotEditor,
        }
    }

    /// Does something with what is filled in. Says in the form what is wrong, if anything.
    fn with_form(
        &mut self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Engine, &mut Form, Setup, &View) -> anyhow::Result<()>,
    ) -> bool {
        let Some(mut form) = self.triggers.form.take() else { return false };
        let view = self.trigger_view();
        let done = form
            .setup(&self.triggers.fields, cx)
            .and_then(|setup| act(&mut self.triggers.engine.lock(), &mut form, setup, &view));
        form.wrong = done.as_ref().err().map(Said::of);
        self.triggers.form = Some(form);
        self.reread_triggers(cx);
        done.is_ok()
    }

    /// Does something with the saved trigger the form is about.
    fn with_id(
        &mut self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Engine, &str) -> anyhow::Result<()>,
    ) -> bool {
        let Some(form) = &mut self.triggers.form else { return false };
        let Some(id) = &form.id else { return false };
        let done = act(&mut self.triggers.engine.lock(), id);
        form.wrong = done.as_ref().err().map(Said::of);
        self.reread_triggers(cx);
        done.is_ok()
    }

    fn pick_trigger_folder(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let _ = this.update(cx, |app, cx| {
                if let (Some(form), Some(path)) = (&mut app.triggers.form, paths.first()) {
                    form.folder = path.to_string_lossy().into_owned();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn shown_triggers(&self, cx: &Context<Self>) -> Shown {
        let (e, acx) = (cx.entity(), cx.to_async());
        Shown {
            now: (self.triggers.clock)(),
            elsewhere: !self.triggers.fires,
            problem: self.triggers.problem.clone(),
            theme: self.theme.plain(&self.cfg),
            lang: self.lang,
            on: Arc::new(move |act| defer_app(&acx, &e, move |app, cx| app.act_on_trigger(act, cx))),
        }
    }

    /// Those of the bot in the editor.
    pub(super) fn bot_triggers(&self) -> Vec<Trigger> {
        let own = |t: &&Trigger| t.setup.bot == self.bot_draft.id;
        self.triggers.list.iter().filter(own).cloned().collect()
    }

    /// The saved one that the form is about.
    pub(super) fn form_trigger(&self) -> Option<Trigger> {
        let id = self.triggers.form.as_ref()?.id.as_ref()?;
        self.triggers.list.iter().find(|t| t.id == *id).cloned()
    }

    /// The list in the editor of a bot that is saved.
    pub(super) fn view_bot_triggers(&self, cx: &Context<Self>) -> AnyElement {
        let own = self.exits.bot_triggers.shown().map_or(&[][..], |(own, _)| own);
        render_triggers(own, &self.shown_triggers(cx))
    }

    pub(super) fn view_trigger_form(&self, height: Pixels, cx: &Context<Self>) -> Option<AnyElement> {
        let form = self.triggers.form.as_ref()?;
        let bots = self.workspace.bots.iter().map(|bot| (bot.id.clone(), bot.name.clone()));
        Some(render_trigger_form(FormProps {
            form,
            fields: &self.triggers.fields,
            setup: form.setup(&self.triggers.fields, cx),
            trigger: self.exits.form_trigger.shown().and_then(|(trigger, _)| trigger.as_ref()),
            bots: bots.collect(),
            sessions: self.sessions.snapshot().panes.iter().map(|p| p.address.clone()).collect(),
            most_height: height - px(AROUND_BODY),
            shown: self.shown_triggers(cx),
        }))
    }
}
