//! Keeps an eye on what was handed out to other computers, and tells whoever gave the order what
//! becomes of it. A session there only has to end its turn with what it has to say. That gets here
//! also if the line was lost meanwhile, or Karas wasn't open.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Weak};
use std::time::Duration;

use anyhow::{Context, Result};
use regex::Regex;

use super::desk::{address, done, said_of};
use super::jobs::mark_of;
use super::{Computer, Desk, Failure, Job, Line, Session, State};
use crate::system::lock::Lock;

const LOOK: Duration = Duration::from_secs(2);
/// A longer report is cut in its middle: what was done is at its start, what is open at its end.
const LONGEST: usize = 8_000;
/// For how long what a session that rests said is looked for before its boss is told without it.
const WORDLESS_MS: i64 = 5 * 60_000;
/// What belongs to a computer that isn't there anymore is forgotten after this long.
const FORGOTTEN_MS: i64 = 30 * 24 * 3_600_000;

/// How long a boss has to begin with what it was told, if it isn't certain that it was. To hear it
/// twice is better than never.
const DOUBT_MS: i64 = 30_000;

/// For how long the end of a turn is looked for after the next one began.
const COVERED_MS: i64 = 30_000;

/// How long an agent may take to begin with its task.
const BEGINS_MS: i64 = 60_000;

/// Longer than it ever takes until whoever gives an order knows, or gives up on knowing, whether it was
/// started.
const GIVEN_MS: i64 = 120_000;

/// An agent that has said nothing of what it does for this long won't.
const SILENT_MS: i64 = 90_000;

/// Tags that only Karas may write to an agent.
static RE_OURS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<(/?(?:karas-|system-reminder))").expect("valid regex"));

/// This computer and the others, as they are now.
pub type Computers = (Arc<dyn Computer>, Vec<Arc<dyn Computer>>);

pub struct Follower {
    desk: Desk,
    /// Since when each computer is connected, in milliseconds.
    up: HashMap<String, i64>,
    /// What sessions that seem to be done said when they were looked at last.
    ends: HashMap<String, End>,
    /// Since when a session is at work again though its boss wasn't told how this turn ended.
    covered: HashMap<String, (u64, i64)>,
    /// Jobs whose boss may not have been told what it was to be told: the turn it was at, and when.
    doubts: HashMap<String, (u64, i64)>,
}

struct End {
    turns: u64,
    /// `None` as long as it can't be read, or something else came last.
    said: Option<String>,
    since_ms: i64,
}

impl Follower {
    pub fn new(desk: Desk) -> Self {
        Self {
            desk,
            up: HashMap::new(),
            ends: HashMap::new(),
            covered: HashMap::new(),
            doubts: HashMap::new(),
        }
    }

    /// Looks once at everything that is handed out.
    pub fn look(&mut self, computers: impl FnOnce() -> Option<Computers>, now_ms: i64) -> Result<()> {
        let mut jobs = self.desk.jobs.all()?;
        // Who gives an order that was just written down still waits for its answer.
        jobs.retain(|job| !job.session.is_empty() || now_ms - job.started_ms >= GIVEN_MS);
        if jobs.is_empty() {
            return Ok(());
        }
        let Some((here, others)) = computers() else { return Ok(()) };
        for computer in &others {
            let of_it: Vec<&Job> = jobs.iter().filter(|job| job.computer == computer.id()).collect();
            if !of_it.is_empty()
                && let Err(err) = self.look_at(&*here, &**computer, &of_it, now_ms)
            {
                log::warn!("what {} does can't be told: {err:#}", computer.name());
            }
        }
        let is_old = |job: &Job| {
            now_ms - job.started_ms > FORGOTTEN_MS && !others.iter().any(|c| c.id() == job.computer)
        };
        if jobs.iter().any(is_old) {
            self.desk.jobs.change(|jobs| jobs.retain(|job| !is_old(job)))?;
        }
        Ok(())
    }

    fn look_at(&mut self, here: &dyn Computer, on: &dyn Computer, jobs: &[&Job], now_ms: i64) -> Result<()> {
        let waits = self.desk.waits;
        let off = match on.line() {
            Line::Connected => None,
            Line::Connecting => {
                self.up.remove(on.id());
                return Ok(());
            }
            Line::Off(off) => Some(off),
        };
        let sessions = on.sessions()?;
        let session_of = |job: &Job| {
            sessions.iter().find(|s| s.job == job.id || !job.session.is_empty() && s.id == job.session)
        };
        if let Some(off) = off {
            self.up.remove(on.id());
            if now_ms - off.since_ms < waits.off.as_millis() as i64 {
                return Ok(());
            }
            for job in jobs.iter().filter(|job| !job.off) {
                // Who rests there has said what it had to.
                let at_work = session_of(job).is_none_or(|s| s.state == State::Working);
                if at_work && !job.session.is_empty() {
                    let text = format!(
                        "[Karas] {} can't be reached: {}. This session may go on there. Nothing has to \
                         be done, and nothing started anew: what it says is passed on once it is back.",
                        on.name(),
                        said_of(&off, now_ms)
                    );
                    self.tell(here, on, &Job { off: true, ..(*job).clone() }, &text, now_ms)?;
                }
            }
            return Ok(());
        }

        let up = *self.up.entry(on.id().to_string()).or_insert(now_ms);
        let settled = now_ms - up >= waits.settled.as_millis() as i64;
        for job in jobs {
            match session_of(job) {
                Some(session) => self.follow(here, on, job, session, now_ms)?,
                // What is there may not be listed yet.
                None if !settled => {}
                None if job.session.is_empty() => {
                    let text = format!(
                        "[Karas] {} is back, and this was never started there. Start it again if it is \
                         still wanted: {}",
                        on.name(),
                        job.task
                    );
                    if self.tell(here, on, job, &text, now_ms)? {
                        self.desk.jobs.drop(&job.id)?;
                    }
                }
                None => self.desk.jobs.drop(&job.id)?,
            }
        }
        Ok(())
    }

    fn follow(
        &mut self,
        here: &dyn Computer,
        on: &dyn Computer,
        job: &Job,
        session: &Session,
        now_ms: i64,
    ) -> Result<()> {
        let mut now = Job { session: session.id.clone(), off: false, ..job.clone() };
        let turns = session.turns;
        if matches!(session.state, State::Working | State::Asks)
            && let Some(said) = self.covered(on, job, session, now_ms)
        {
            (now.heard, now.answer) = (done(turns), mark_of(&said));
            self.tell(here, on, &now, &passed_on(&said), now_ms)?;
            return Ok(());
        }
        let (heard, text) = match &session.state {
            State::Working => (String::new(), None),
            State::Asks => (
                format!("asks {turns}"),
                Some("[Karas] It asks the user something. They see it and answer there.".to_string()),
            ),
            State::Failed(why) => (format!("failed {turns}"), Some(format!("[Karas] It was stopped by an error: {why}"))),
            State::Over(why) => (format!("over {turns}"), Some(format!("[Karas] It ended: {why}"))),
            State::Silent if now_ms - job.started_ms < SILENT_MS => (String::new(), None),
            State::Silent => (
                "silent".to_string(),
                Some(format!(
                    "[Karas] {} doesn't tell when it is done, so you won't hear of that. Look at what it says \
                     last with `Karas workspace read {}`.",
                    session.agent,
                    address(on.name(), &session.id)
                )),
            ),
            State::Rests if turns == 0 && now_ms - job.started_ms < BEGINS_MS => (String::new(), None),
            State::Rests if turns == 0 => (
                "not begun".to_string(),
                Some(format!(
                    "[Karas] It hasn't begun. {} may wait for something in its terminal there, such as to be \
                     set up or logged in, which only the user can do. Tell them.",
                    session.agent
                )),
            ),
            State::Rests => (done(turns), None),
        };
        let is_over = matches!(session.state, State::Over(_));
        let is_news = !heard.is_empty() && heard != job.heard;
        // One that ended after it had said everything leaves nothing to tell.
        let was_done = job.heard == done(turns);
        if is_over && was_done {
            return self.desk.jobs.drop(&job.id);
        }
        if !matches!(session.state, State::Rests) || !is_news {
            self.ends.remove(&job.id);
        }
        if !is_news {
            if job.session.is_empty() {
                let text = "[Karas] The line was lost while this was started. It is at work.";
                self.tell(here, on, &now, text, now_ms)?;
            } else if now != *job {
                self.desk.jobs.keep(&now)?;
            }
            return Ok(());
        }
        now.heard = heard;
        let text = match text {
            Some(text) => text,
            None => match self.report(on, job, session, now_ms) {
                Some(Ok(said)) => {
                    now.answer = mark_of(&said);
                    passed_on(&said)
                }
                Some(Err(err)) => format!("[Karas] It rests, but without a report: {err:#}"),
                None => return Ok(()),
            },
        };
        if self.tell(here, on, &now, &text, now_ms)? && is_over {
            self.desk.jobs.drop(&job.id)?;
        }
        Ok(())
    }

    /// What a session that is done has to say. `None` if that has to be looked at again: some say they
    /// are done for a moment while they go on, so its last words have to stay the last.
    fn report(
        &mut self,
        on: &dyn Computer,
        job: &Job,
        session: &Session,
        now_ms: i64,
    ) -> Option<Result<String>> {
        let said = on.said(&session.id).and_then(|said| {
            (!said.trim().is_empty()).then(|| said.trim().to_string()).context("it said nothing")
        });
        let (said, why) = match said {
            Ok(said) => (Some(said), None),
            Err(err) => (None, Some(err)),
        };
        let before = self.ends.get(&job.id).filter(|end| end.turns == session.turns && end.said == said);
        let since_ms = before.map(|end| end.since_ms);
        let report = match (since_ms, &said, why) {
            (Some(_), Some(said), _) => Some(Ok(said.clone())),
            (Some(since), None, Some(err)) if now_ms - since >= WORDLESS_MS => Some(Err(err)),
            _ => None,
        };
        let end = End { turns: session.turns, said, since_ms: since_ms.unwrap_or(now_ms) };
        self.ends.insert(job.id.clone(), end);
        report
    }

    /// What a session at work said at the end of the turn before, if its boss doesn't know that yet: a
    /// message that waited goes to it the moment it is done.
    fn covered(&mut self, on: &dyn Computer, job: &Job, session: &Session, now_ms: i64) -> Option<String> {
        let known = job.heard.rsplit(' ').next().and_then(|turns| turns.parse().ok()).unwrap_or(0);
        if session.turns <= known {
            self.covered.remove(&job.id);
            return None;
        }
        let since = self.covered.entry(job.id.clone()).or_insert((session.turns, now_ms));
        if since.0 != session.turns {
            *since = (session.turns, now_ms);
        }
        // Then it only seemed to be done, and nobody told it anything.
        if now_ms - since.1 > COVERED_MS {
            return None;
        }
        on.said_before(&session.id).ok().filter(|said| mark_of(said) != job.answer)
    }

    /// Tells the boss of `job` something about it, and then keeps the job as it is given. False if
    /// that has to be looked at again.
    fn tell(&mut self, here: &dyn Computer, on: &dyn Computer, job: &Job, text: &str, now_ms: i64) -> Result<bool> {
        let is_there = |s: &Session| s.id == job.boss && !matches!(s.state, State::Over(_));
        let boss = match job.boss.as_str() {
            "" => None,
            _ => here.sessions()?.into_iter().find(is_there),
        };
        let Some(boss) = boss else {
            self.desk.jobs.keep(job)?;
            return Ok(true);
        };
        if let Some((turns, since_ms)) = self.doubts.get(&job.id).copied() {
            if boss.state == State::Working || boss.turns > turns {
                // It did get there.
                self.doubts.remove(&job.id);
                self.desk.jobs.keep(job)?;
                return Ok(true);
            }
            if now_ms - since_ms < DOUBT_MS {
                return Ok(false);
            }
        }
        let from = if job.session.is_empty() { on.name().to_string() } else { address(on.name(), &job.session) };
        match here.tell(&job.boss, &from, text) {
            Ok(()) => {
                self.doubts.remove(&job.id);
                self.desk.jobs.keep(job)?;
                Ok(true)
            }
            Err(Failure::Unsure(err)) => {
                log::warn!("{} may not have been told of {from}: {err:#}", job.boss);
                self.doubts.insert(job.id.clone(), (boss.turns, now_ms));
                Ok(false)
            }
            Err(Failure::No(err)) => {
                log::warn!("{} isn't told of {from} yet: {err:#}", job.boss);
                Ok(false)
            }
        }
    }
}

/// What a session said, as its boss is told it.
fn passed_on(said: &str) -> String {
    RE_OURS.replace_all(&shortened(said.trim()), "<\u{200b}$1").into_owned()
}

fn shortened(said: &str) -> String {
    let count = said.chars().count();
    if count <= LONGEST {
        return said.to_string();
    }
    let (start, end) = (LONGEST / 4, LONGEST - LONGEST / 4);
    let first: String = said.chars().take(start).collect();
    let last: String = said.chars().skip(count - end).collect();
    format!("{first}\n\n[Karas left out {} characters here]\n\n{last}", count - start - end)
}

/// Ends the following when it is dropped.
pub struct Following(#[allow(dead_code)] Arc<()>);

/// Follows everything that is handed out, on a thread of its own, as long as what this gives is
/// kept. Of several Karas with the same settings only one does.
pub fn follow(desk: Desk, computers: impl Fn() -> Option<Computers> + Send + 'static) -> Following {
    let kept = Arc::new(());
    let wanted: Weak<()> = Arc::downgrade(&kept);
    let run = move || {
        let lock = desk.jobs.folder().join("jobs-follower.lock");
        let (mut follower, mut ours) = (Follower::new(desk), None);
        while wanted.strong_count() > 0 {
            if ours.is_none() {
                ours = Lock::take(&lock).unwrap_or_else(|err| {
                    log::warn!("nobody follows what other computers do: {err}");
                    None
                });
            }
            if ours.is_some()
                && let Err(err) = follower.look(&computers, chrono::Utc::now().timestamp_millis())
            {
                log::warn!("what is handed out can't be followed: {err:#}");
            }
            std::thread::sleep(LOOK);
        }
    };
    if let Err(err) = std::thread::Builder::new().name("work".into()).spawn(run) {
        log::error!("nobody follows what other computers do: {err}");
    }
    Following(kept)
}
