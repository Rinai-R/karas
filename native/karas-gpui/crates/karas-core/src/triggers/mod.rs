//! Triggers wake a bot by themselves: at a time, or because something happened. The engine decides
//! what is due and what becomes of it; starting and telling sessions is up to who calls it.
//! `docs/triggers.md` has the design.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

mod message;
mod schedule;
mod store;

pub(crate) use message::EVENT_MARK;
pub use message::Event;
pub use schedule::{FEWEST_MINUTES, Rule, Schedule, When, zone};

use crate::asks::ASKS;
use crate::config::karas_config_dir;
use crate::herdr::{LEFT_IN_INPUT, RpcError};
use crate::i18n::{Lang, Trouble, tr};
use message::{message, time};
use store::{Lead, Store, Triggers};

const SECOND: i64 = 1000;
const HOUR: i64 = 3600 * SECOND;
/// How long the key of an event is remembered.
const REMEMBER: i64 = 7 * 24 * HOUR;
/// Events of a conversation wait for more until it is quiet for this long, and at most so long.
const QUIET: i64 = 5 * SECOND;
const GATHER: i64 = 60 * SECOND;
/// The most events that go to a bot at once.
const TOGETHER: usize = 100;
/// The most runs within an hour, of all triggers together.
const MOST_PER_HOUR: usize = 30;
/// How many runs that are over a trigger remembers.
const HISTORY: usize = 30;
/// How long a session that was just started may be missing from the core's list.
const APPEARS: i64 = 30 * SECOND;
/// When a session that turned out to ask something is tried again.
const ASK_AGAIN: i64 = 30 * SECOND;
/// A session that hasn't begun after this long won't.
const BEGINS: i64 = 10 * 60 * SECOND;

/// Something said in both languages.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    pub en: String,
    pub zh: String,
}

impl Said {
    pub fn of(err: &anyhow::Error) -> Self {
        match (err.downcast_ref::<Trouble>(), err.downcast_ref::<RpcError>()) {
            (Some(trouble), _) => (*trouble).into(),
            (_, Some(refusal)) => Self::plain(&refusal.message),
            _ => Self::plain(&format!("{err:#}")),
        }
    }

    /// The same in both, and not too long to be kept.
    fn plain(text: &str) -> Self {
        let text: String = text.chars().filter(|c| !c.is_control()).take(300).collect();
        Self { en: text.clone(), zh: text }
    }

    pub fn text(&self, lang: Lang) -> &str {
        match lang {
            Lang::Zh => &self.zh,
            Lang::En => &self.en,
        }
    }
}

impl From<Trouble> for Said {
    fn from(Trouble(en, zh): Trouble) -> Self {
        Self { en: en.into(), zh: zh.into() }
    }
}

const AWAY: Trouble = Trouble(
    "Karas or herdr-core wasn't running, or the Mac was asleep",
    "当时 Karas 或 herdr-core 没有运行，或电脑在睡眠",
);
const NO_CORE: Trouble = Trouble("herdr-core isn't running", "herdr-core 没有运行");
const MAIN_BUSY: Trouble = Trouble("the main session is busy", "主会话正忙");
const NOT_OVER: Trouble = Trouble("the last run isn't over", "上一次还没跑完");
const TOO_MANY: Trouble = Trouble("too many runs within an hour", "一小时内跑得太多");
const CHANGED: Trouble =
    Trouble("the trigger was changed or turned off", "触发器已修改或停用");
const NO_BOT: Trouble = Trouble("its bot is gone", "机器人已经不在了");
const CUT_OFF: Trouble = Trouble(
    "Karas ended while it was starting this. It may have run, so look before you run it again",
    "启动途中 Karas 退出了。它可能已经跑过，重跑前请先看一下",
);
const CLOSED: Trouble = Trouble("its session was closed", "它的会话被关闭了");
const NOT_BEGUN: Trouble = Trouble("the session never began to work on it", "会话一直没有开始处理");
const NO_ANSWER: Trouble = Trouble(
    "it isn't known whether it started, so look before you run it again",
    "不确定是否已经开始，重跑前请先看一下",
);
const NO_FOLDER: Trouble = Trouble("its folder is gone", "它的文件夹已经不在了");

/// What the user decided about a trigger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    /// Empty to go by when it fires.
    #[serde(default)]
    pub name: String,
    pub bot: String,
    pub on: bool,
    pub source: Source,
    pub prompt: String,
    /// It goes to the bot's main session, instead of a new one each time.
    #[serde(default)]
    pub to_main: bool,
    /// Where a new session starts.
    #[serde(default)]
    pub folder: String,
    /// How late it may still run, if that wasn't possible in time.
    pub late_minutes: u32,
    /// While the last run goes on the next one waits, instead of being left out.
    #[serde(default)]
    pub waits: bool,
    pub most_per_hour: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "camelCase")]
pub enum Source {
    Schedule(Schedule),
    /// Events of a plugin's template, `<plugin>:<template>`.
    Stream { template: String, #[serde(default)] config: serde_json::Map<String, serde_json::Value> },
}

impl Setup {
    fn late(&self) -> i64 {
        i64::from(self.late_minutes.max(1)) * 60 * SECOND
    }

    /// What is wrong with it, if anything.
    pub fn check(&self) -> Result<()> {
        ensure!(!self.bot.is_empty(), NO_BOT);
        ensure!(
            !self.prompt.trim().is_empty(),
            Trouble("write what the bot should do", "写下要机器人做什么")
        );
        ensure!(self.most_per_hour > 0, Trouble("a limit has to be at least 1", "上限至少为 1"));
        if let Source::Schedule(schedule) = &self.source {
            schedule.rule()?;
        }
        Ok(())
    }
}

/// What the engine keeps of a trigger.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct State {
    /// Since when it is on, as it is now.
    pub start: i64,
    /// Times up to then were handled.
    pub handled: i64,
    /// How often a repeating one went off since it was turned on.
    pub rounds: u32,
    /// Where a stream goes on.
    pub cursor: Option<String>,
    /// Keys of events, and when they came.
    seen: BTreeMap<String, i64>,
    /// When it started runs within the last hour.
    started: Vec<i64>,
    /// The oldest first.
    pub runs: Vec<Run>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trigger {
    pub id: String,
    pub setup: Setup,
    #[serde(default)]
    pub state: State,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    #[default]
    Waiting,
    /// Handed over, and no answer yet. Never handed over again.
    Sending,
    Running,
    Done,
    Failed,
    /// It may have run.
    Unsure,
    /// Left out, as the last run went on.
    Skipped,
    /// Left out, as there were too many.
    Limited,
    Missed,
    Cancelled,
    /// Only shown to the user.
    Tried,
}

impl Stage {
    pub fn is_over(self) -> bool {
        !matches!(self, Self::Waiting | Self::Sending | Self::Running)
    }
}

/// One time a trigger went off.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Run {
    pub id: String,
    pub stage: Stage,
    /// When it should have run.
    pub at: i64,
    /// When its stage last changed.
    pub changed: i64,
    pub why: Option<Said>,
    /// How many times it stands for that came to the same.
    pub times: u32,
    /// The user started it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub by_hand: bool,
    /// Its session.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub address: String,
    /// The turn that was in when it was told.
    turn: u64,
    /// Until then more events may join it.
    due: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    conversation: String,
    /// Kept until a session has them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    events: Vec<Event>,
}

impl Run {
    fn new(at: i64, now: i64) -> Self {
        let id = Uuid::new_v4().simple().to_string();
        Self { id, at, changed: now, due: now, times: 1, ..Default::default() }
    }

    fn becomes(&mut self, stage: Stage, why: Option<Said>, now: i64) {
        (self.stage, self.why, self.changed) = (stage, why, now);
        if !matches!(stage, Stage::Waiting | Stage::Sending) {
            self.events.clear();
        }
    }
}

impl Trigger {
    /// When it goes off next, if that is known.
    pub fn next(&self, now: i64) -> Option<i64> {
        let Source::Schedule(schedule) = &self.setup.source else { return None };
        let next = schedule.rule().ok().filter(|_| self.setup.on)?.next(self.state.start, now)?;
        (next <= last_time(schedule, self.state.start)).then_some(next)
    }

    /// The last run, if the user should look at it.
    pub fn trouble(&self) -> Option<&Run> {
        use Stage::*;
        let told = |run: &&Run| matches!(run.stage, Running | Done | Failed | Unsure);
        self.state.runs.iter().rev().find(told).filter(|run| matches!(run.stage, Failed | Unsure))
    }

    /// Cancels what no session was told of yet. `begun` are the runs that may have been.
    fn cancel(&mut self, begun: &HashSet<String>, why: Trouble, now: i64) {
        let untold = |run: &&mut Run| {
            run.stage == Stage::Waiting || run.stage == Stage::Sending && !begun.contains(&run.id)
        };
        for run in self.state.runs.iter_mut().filter(untold) {
            run.becomes(Stage::Cancelled, Some(why.into()), now);
        }
    }

    /// Adds a run that is over. One like the last only counts up.
    fn note(&mut self, at: i64, stage: Stage, why: Said, times: u32, now: i64) {
        if let Some(last) = self.state.runs.last_mut()
            && last.stage == stage
            && last.why.as_ref() == Some(&why)
        {
            (last.at, last.changed) = (at, now);
            last.times = last.times.saturating_add(times);
            return;
        }
        let mut run = Run { times, ..Run::new(at, now) };
        run.becomes(stage, Some(why), now);
        self.state.runs.push(run);
    }

    /// Forgets the oldest of what isn't needed anymore.
    fn tidy(&mut self, now: i64) {
        let mut spare = self.state.runs.iter().filter(|r| r.stage.is_over()).count().saturating_sub(HISTORY);
        self.state.runs.retain(|run| {
            let drop = spare > 0 && run.stage.is_over();
            spare -= usize::from(drop);
            !drop
        });
        self.state.seen.retain(|_, at| now - *at < REMEMBER);
        self.state.started.retain(|at| *at <= now && now - *at < HOUR);
    }
}

/// When a schedule that is limited to some hours is over.
fn last_time(schedule: &Schedule, start: i64) -> i64 {
    match schedule.when {
        When::Every { most_hours: Some(hours), .. } => start + i64::from(hours) * HOUR,
        _ => i64::MAX,
    }
}

/// The bots and sessions as the caller sees them.
#[derive(Debug, Clone, Default)]
pub struct View {
    /// The socket of the core, if that is there.
    pub core: Option<PathBuf>,
    /// By id.
    pub bots: HashMap<String, Main>,
    /// By address.
    pub sessions: HashMap<String, Session>,
}

/// A bot's main session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Main {
    None,
    /// It works, asks something, or has messages waiting.
    Busy,
    Free(String),
}

#[derive(Debug, Clone, Default)]
pub struct Session {
    /// It, or what it started, is at work or waits for the user.
    pub busy: bool,
    pub turns: u64,
    /// Why its last turn failed or how it ended, empty if neither.
    pub error: String,
    /// Its program ended.
    pub over: bool,
}

/// A run to hand over. The caller has to say with `finish` what became of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub run: String,
    pub bot: String,
    pub to: To,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum To {
    /// Start a session in this folder, as the bot's main one or beside it.
    New { folder: String, main: bool },
    /// Tell the session at this address.
    Session(String),
}

/// Where a run went.
#[derive(Debug, Clone, Default)]
pub struct Landed {
    pub address: String,
    pub turn: u64,
}

/// What the bot would get now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub text: String,
    /// What would hold it up.
    pub but: Option<Said>,
}

pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

pub struct Engine {
    store: Store,
    lead: Lead,
    clock: Clock,
    /// Runs handed over by this process that nothing is known of yet.
    under_way: HashSet<String>,
    /// Those of them that a session may have been told of.
    begun: HashSet<String>,
    fires: bool,
}

impl Engine {
    /// `first` is for the packaged app, which goes before others that are open.
    pub fn new(dir: PathBuf, first: bool, clock: Clock) -> Self {
        Self {
            store: Store::new(dir.clone()),
            lead: Lead::new(first, dir),
            clock,
            under_way: HashSet::new(),
            begun: HashSet::new(),
            fires: true,
        }
    }

    pub fn now(&self) -> i64 {
        (self.clock)()
    }

    /// False if another open Karas fires instead of this one.
    pub fn fires(&self) -> bool {
        self.fires
    }

    pub fn triggers(&mut self) -> Result<Vec<Trigger>> {
        Ok(self.store.read()?.triggers.clone())
    }

    /// Looks at what is due, and gives what is to be done. That is written down already, so
    /// nothing is given twice.
    pub fn tick(&mut self, view: &View) -> Result<Vec<Job>> {
        let Some(core) = &view.core else { return Ok(Vec::new()) };
        self.fires = self.lead.hold(core, !self.under_way.is_empty());
        if !self.fires {
            return Ok(Vec::new());
        }
        let (now, under_way) = (self.now(), &self.under_way);
        let known = self.store.read()?;
        let mut tried = known.clone();
        step(&mut tried, view, under_way, now);
        if tried == *known {
            return Ok(Vec::new());
        }
        let jobs = self.store.update(|all| Ok(step(all, view, under_way, now)))?;
        self.under_way.extend(jobs.iter().map(|job| job.run.clone()));
        Ok(jobs)
    }

    /// To be asked right before a run is carried out: false if its trigger was turned off,
    /// changed or deleted since it was handed over, and it must not be.
    pub fn begin(&mut self, run: &str) -> Result<bool> {
        let mut runs = self.store.read()?.triggers.iter().flat_map(|t| &t.state.runs);
        let goes = runs.any(|r| r.id == run && r.stage == Stage::Sending);
        if goes {
            self.begun.insert(run.to_string());
        } else {
            self.under_way.remove(run);
        }
        Ok(goes)
    }

    /// Notes that a run found its bot's main session busy after all. It waits for that.
    pub fn put_back(&mut self, run: &str) -> Result<()> {
        self.finish(run, Err(ASKS.into()))
    }

    /// Notes what became of a run that was handed over.
    pub fn finish(&mut self, run: &str, landed: Result<Landed>) -> Result<()> {
        self.under_way.remove(run);
        self.begun.remove(run);
        let now = self.now();
        let refused = |err: &anyhow::Error| {
            use std::io::ErrorKind::{ConnectionRefused, NotFound};
            let known = err.downcast_ref::<Trouble>().is_some_and(|trouble| *trouble != LEFT_IN_INPUT);
            let nobody = err.root_cause().downcast_ref::<std::io::Error>();
            known
                || err.downcast_ref::<RpcError>().is_some()
                || nobody.is_some_and(|err| matches!(err.kind(), ConnectionRefused | NotFound))
        };
        self.store.update(|all| {
            // It may be deleted by now.
            let sent = |r: &Run| r.id == run && r.stage == Stage::Sending;
            let Some(trigger) = all.triggers.iter_mut().find(|t| t.state.runs.iter().any(sent)) else {
                return Ok(());
            };
            let State { runs, started, rounds, .. } = &mut trigger.state;
            let Some(run) = runs.iter_mut().find(|r| sent(r)) else { return Ok(()) };
            match landed {
                Ok(landed) => {
                    (run.address, run.turn) = (landed.address, landed.turn);
                    run.becomes(Stage::Running, None, now);
                }
                // The core hadn't told of the question, so nothing was typed.
                Err(err) if err.downcast_ref() == Some(&ASKS) => {
                    run.becomes(Stage::Waiting, Some(MAIN_BUSY.into()), now);
                    run.due = now + ASK_AGAIN;
                    // It counts once it does run.
                    started.pop();
                    *rounds = rounds.saturating_sub(u32::from(!run.by_hand));
                }
                Err(err) if refused(&err) => run.becomes(Stage::Failed, Some(Said::of(&err)), now),
                Err(err) => {
                    log::warn!("a trigger may have started a session: {err:#}");
                    let known = err.downcast_ref::<Trouble>().copied();
                    run.becomes(Stage::Unsure, Some(known.unwrap_or(NO_ANSWER).into()), now);
                }
            }
            Ok(())
        })
    }

    /// Creates a trigger, or with an `id` changes it. What waits is cancelled if it was turned
    /// off or is about something else now.
    pub fn save(&mut self, id: Option<&str>, setup: Setup) -> Result<String> {
        setup.check()?;
        let (now, begun) = (self.now(), &self.begun);
        self.store.update(|all| {
            let Some(id) = id else {
                let state = State { start: now, handled: now, ..Default::default() };
                let id = Uuid::new_v4().to_string();
                all.triggers.push(Trigger { id: id.clone(), setup, state });
                return Ok(id);
            };
            let trigger = all.find(id).context(GONE)?;
            let was = std::mem::replace(&mut trigger.setup, setup);
            let is = &trigger.setup;
            let new_source = was.source != is.source;
            let same = is.on && was.bot == is.bot && was.to_main == is.to_main && !new_source;
            if new_source {
                trigger.state.cursor = None;
            }
            if new_source || is.on && !was.on {
                (trigger.state.start, trigger.state.handled, trigger.state.rounds) = (now, now, 0);
            }
            if !same {
                trigger.cancel(begun, CHANGED, now);
            }
            Ok(id.to_string())
        })
    }

    pub fn turn(&mut self, id: &str, on: bool) -> Result<()> {
        let setup = self.store.read()?.triggers.iter().find(|t| t.id == id).context(GONE)?.setup.clone();
        self.save(Some(id), Setup { on, ..setup }).map(drop)
    }

    pub fn remove(&mut self, id: &str) -> Result<()> {
        self.store.update(|all| {
            all.triggers.retain(|t| t.id != id);
            Ok(())
        })
    }

    pub fn remove_bot(&mut self, bot: &str) -> Result<()> {
        if self.store.read()?.triggers.iter().all(|t| t.setup.bot != bot) {
            return Ok(());
        }
        self.store.update(|all| {
            all.triggers.retain(|t| t.setup.bot != bot);
            Ok(())
        })
    }

    /// Has a trigger go off now, also one that is turned off.
    pub fn run_now(&mut self, id: &str) -> Result<()> {
        let now = self.now();
        self.store.update(|all| {
            let trigger = all.find(id).context(GONE)?;
            trigger.state.runs.push(Run { by_hand: true, ..Run::new(now, now) });
            Ok(())
        })
    }

    /// Shows what the bot would be told, and starts nothing. With an `id` its history notes it.
    pub fn preview(&mut self, id: Option<&str>, setup: &Setup, view: &View) -> Result<Preview> {
        setup.check()?;
        let now = self.now();
        let all = self.store.read()?;
        let saved = id.and_then(|id| all.triggers.iter().find(|t| t.id == id));
        let trigger = Trigger {
            id: String::new(),
            setup: setup.clone(),
            state: saved.map(|t| t.state.clone()).unwrap_or_default(),
        };
        let run = Run::new(now, now);
        let but = match gate(&trigger, &run, view, count(&all.triggers, now), now) {
            Gate::Go(_) => None,
            Gate::Hold(why) | Gate::Drop(_, why) => Some(why),
        };
        let text = text_of(&trigger, &run, now);
        if let Some(id) = id {
            self.store.update(|all| {
                let Some(trigger) = all.find(id) else { return Ok(()) };
                // Trying it over and over doesn't push out what really ran.
                match trigger.state.runs.last_mut().filter(|last| last.stage == Stage::Tried) {
                    Some(last) => (last.at, last.changed, last.times) = (now, now, last.times + 1),
                    None => trigger.state.runs.push(Run { stage: Stage::Tried, ..run }),
                }
                trigger.tidy(now);
                Ok(())
            })?;
        }
        Ok(Preview { text, but })
    }

    /// Takes events of a stream, with the cursor behind them. Gives how many were new.
    pub fn take_events(&mut self, id: &str, events: Vec<Event>, cursor: Option<String>) -> Result<usize> {
        let now = self.now();
        self.store.update(|all| {
            let trigger = all.find(id).context(GONE)?;
            ensure!(trigger.setup.on, CHANGED);
            let mut new = 0;
            for mut event in events {
                if trigger.state.seen.insert(event.key.clone(), now).is_some() {
                    continue;
                }
                new += 1;
                event.cut();
                let joins = |run: &&mut Run| {
                    run.stage == Stage::Waiting
                        && !run.by_hand
                        && run.conversation == event.conversation
                        && run.events.len() < TOGETHER
                };
                match trigger.state.runs.iter_mut().find(joins) {
                    Some(run) => {
                        run.due = (now + QUIET).min(run.at + GATHER);
                        run.events.push(event);
                    }
                    None => trigger.state.runs.push(Run {
                        due: now + QUIET,
                        conversation: event.conversation.clone(),
                        events: vec![event],
                        ..Run::new(now, now)
                    }),
                }
            }
            if cursor.is_some() {
                trigger.state.cursor = cursor;
            }
            Ok(new)
        })
    }
}

const GONE: Trouble = Trouble("this trigger is gone", "这个触发器已经不在了");

/// Deletes the triggers of a bot that was deleted.
pub fn remove_bot(bot: &str) -> Result<()> {
    Engine::new(karas_config_dir(), false, Arc::new(|| 0)).remove_bot(bot)
}

fn count(triggers: &[Trigger], now: i64) -> usize {
    let recent = |at: &&i64| **at <= now && now - **at < HOUR;
    triggers.iter().flat_map(|t| &t.state.started).filter(recent).count()
}

/// Goes over all triggers. Doing it again without the jobs being done changes nothing more.
fn step(all: &mut Triggers, view: &View, under_way: &HashSet<String>, now: i64) -> Vec<Job> {
    let mut started = count(&all.triggers, now);
    let mut jobs: Vec<Job> = Vec::new();
    for trigger in &mut all.triggers {
        for run in &mut trigger.state.runs {
            follow(run, view, under_way, now);
        }
        go_off(trigger, now);
        let waiting = |r: &Run| r.stage == Stage::Waiting && r.due <= now;
        let ids: Vec<String> =
            trigger.state.runs.iter().filter(|r| waiting(r)).map(|r| r.id.clone()).collect();
        for id in ids {
            let at = trigger.state.runs.iter().position(|r| r.id == id).expect("none is removed here");
            let run = &trigger.state.runs[at];
            let bot = &trigger.setup.bot;
            let mut gate = gate(trigger, run, view, started, now);
            // It is only free for one of them.
            if trigger.setup.to_main && jobs.iter().any(|job| job.bot == *bot && job.goes_to_main()) {
                gate = Gate::Hold(MAIN_BUSY.into());
            }
            match gate {
                Gate::Go(to) => {
                    let text = text_of(trigger, run, now);
                    jobs.push(Job { run: id, bot: bot.clone(), to, text });
                    started += 1;
                    trigger.state.started.push(now);
                    trigger.state.rounds += u32::from(!run.by_hand);
                    trigger.state.runs[at].becomes(Stage::Sending, None, now);
                }
                Gate::Hold(why) => {
                    trigger.state.runs[at].why = Some(why);
                }
                Gate::Drop(stage, why) => {
                    let mut run = trigger.state.runs.remove(at);
                    if run.by_hand || !run.events.is_empty() {
                        run.becomes(stage, Some(why), now);
                        trigger.state.runs.push(run);
                    } else {
                        trigger.note(run.at, stage, why, run.times, now);
                    }
                }
            }
        }
        trigger.tidy(now);
    }
    jobs
}

impl Job {
    fn goes_to_main(&self) -> bool {
        matches!(self.to, To::Session(_) | To::New { main: true, .. })
    }
}

/// Sees what became of a run that was handed over.
fn follow(run: &mut Run, view: &View, under_way: &HashSet<String>, now: i64) {
    if run.stage == Stage::Sending && !under_way.contains(&run.id) {
        return run.becomes(Stage::Unsure, Some(CUT_OFF.into()), now);
    }
    if run.stage != Stage::Running {
        return;
    }
    let since = now - run.changed;
    match view.sessions.get(&run.address) {
        None if since > APPEARS => run.becomes(Stage::Done, Some(CLOSED.into()), now),
        None => {}
        Some(session) if session.busy => {}
        // One from before it was told anything doesn't count.
        Some(session)
            if !session.error.is_empty() && (session.over || session.turns > run.turn) =>
        {
            run.becomes(Stage::Failed, Some(Said::plain(&session.error)), now);
        }
        Some(session) if session.turns > run.turn => run.becomes(Stage::Done, None, now),
        Some(_) if since > BEGINS => run.becomes(Stage::Unsure, Some(NOT_BEGUN.into()), now),
        Some(_) => {}
    }
}

/// Makes a run of the last time that has come, and notes those before it as missed.
fn go_off(trigger: &mut Trigger, now: i64) {
    let Source::Schedule(schedule) = &trigger.setup.source else { return };
    if !trigger.setup.on {
        return;
    }
    let Ok(rule) = schedule.rule() else { return };
    let most_runs = match schedule.when {
        When::Every { most_runs, .. } => most_runs.unwrap_or(u32::MAX),
        _ => u32::MAX,
    };
    if trigger.state.rounds >= most_runs {
        trigger.setup.on = false;
        return;
    }
    let start = trigger.state.start;
    // The clock was set back. What came since then is still in `seen`.
    let handled = trigger.state.handled.min(now);
    trigger.state.handled = handled;
    let last = last_time(schedule, start);
    if let Some(at) = rule.latest(start, handled, now.min(last)) {
        let mut before = 0;
        let mut earlier = None;
        let mut slot = handled;
        // Enough to see that it was many.
        while before < 99
            && let Some(next) = rule.next(start, slot).filter(|next| *next < at)
        {
            (slot, earlier) = (next, Some(next));
            before += 1;
        }
        trigger.state.handled = at;
        if trigger.state.seen.insert(at.to_string(), now).is_none() {
            if let Some(earlier) = earlier {
                trigger.note(earlier, Stage::Missed, AWAY.into(), before, now);
            }
            if now - at > trigger.setup.late() {
                trigger.note(at, Stage::Missed, AWAY.into(), 1, now);
            } else {
                let waiting = |r: &&mut Run| r.stage == Stage::Waiting && !r.by_hand;
                match trigger.state.runs.iter_mut().find(waiting).filter(|_| trigger.setup.waits) {
                    // One that waits stands for all that came meanwhile.
                    Some(run) => (run.at, run.times) = (at, run.times + 1),
                    None => trigger.state.runs.push(Run::new(at, now)),
                }
            }
        }
    }
    if now >= last {
        trigger.setup.on = false;
    }
}

enum Gate {
    Go(To),
    Hold(Said),
    Drop(Stage, Said),
}

/// Whether a waiting run can go ahead.
fn gate(trigger: &Trigger, run: &Run, view: &View, started: usize, now: i64) -> Gate {
    let Setup { bot, waits, most_per_hour, folder, .. } = &trigger.setup;
    let of_stream = !run.events.is_empty();
    let hold = |why: Trouble| Gate::Hold(why.into());
    let drop = |stage: Stage, why: Trouble| Gate::Drop(stage, why.into());
    let Some(main) = view.bots.get(bot) else { return drop(Stage::Cancelled, NO_BOT) };
    // It waited for too long, or Karas was closed meanwhile.
    if !of_stream && now - run.at > trigger.setup.late() {
        return Gate::Drop(Stage::Missed, run.why.clone().unwrap_or_else(|| AWAY.into()));
    }
    if view.core.is_none() {
        return hold(NO_CORE);
    }
    let mut before = trigger.state.runs.iter().take_while(|other| other.id != run.id);
    if before.any(|other| !other.stage.is_over()) {
        // An event that is left out would be lost.
        return if *waits || of_stream { hold(NOT_OVER) } else { drop(Stage::Skipped, NOT_OVER) };
    }
    let recent = |at: &&i64| **at <= now && now - **at < HOUR;
    let own = trigger.state.started.iter().filter(recent).count();
    if own >= *most_per_hour as usize || started >= MOST_PER_HOUR {
        return if of_stream { hold(TOO_MANY) } else { drop(Stage::Limited, TOO_MANY) };
    }
    let new = |main: bool| {
        if Path::new(folder).is_dir() {
            Gate::Go(To::New { folder: folder.clone(), main })
        } else {
            drop(Stage::Failed, NO_FOLDER)
        }
    };
    match main {
        _ if !trigger.setup.to_main => new(false),
        Main::None => new(true),
        Main::Busy => hold(MAIN_BUSY),
        Main::Free(address) => Gate::Go(To::Session(address.clone())),
    }
}

fn text_of(trigger: &Trigger, run: &Run, now: i64) -> String {
    let (zone, kind) = match &trigger.setup.source {
        Source::Schedule(schedule) => (zone(&schedule.timezone).ok(), "Schedule"),
        Source::Stream { template, .. } => (None, template.as_str()),
    };
    let zone = zone.unwrap_or_else(jiff::tz::TimeZone::system);
    let mut head = vec![kind.to_string()];
    if let Some(event) = run.events.first() {
        head.push(event.kind.clone());
    }
    let name = trigger.setup.name.trim();
    head.extend((!name.is_empty()).then(|| name.replace(['[', ']', '\n'], " ")));
    head.push(time(run.at, &zone));
    let mut known = vec![format!("{EVENT_MARK}{}]", head.join(" · "))];
    if run.by_hand {
        known.push("The user started this by hand.".into());
    } else if run.events.is_empty() && now - run.at > 60 * SECOND {
        known.push(format!("It starts late, at {}.", time(now, &zone)));
    }
    message(&trigger.setup.prompt, &known, &run.events, &run.id[..12])
}

/// What a stage is called.
pub fn stage_name(stage: Stage, lang: Lang) -> &'static str {
    match stage {
        Stage::Waiting => tr(lang, "Waiting", "等待中"),
        Stage::Sending => tr(lang, "Starting", "正在启动"),
        Stage::Running => tr(lang, "Running", "运行中"),
        Stage::Done => tr(lang, "Done", "已完成"),
        Stage::Failed => tr(lang, "Failed", "失败"),
        Stage::Unsure => tr(lang, "Unsure", "不确定"),
        Stage::Skipped => tr(lang, "Skipped", "已跳过"),
        Stage::Limited => tr(lang, "Over the limit", "超过上限"),
        Stage::Missed => tr(lang, "Missed", "已错过"),
        Stage::Cancelled => tr(lang, "Cancelled", "已取消"),
        Stage::Tried => tr(lang, "Test", "试跑"),
    }
}

#[cfg(test)]
mod tests;
