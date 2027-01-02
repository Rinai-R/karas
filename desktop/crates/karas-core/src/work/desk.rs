//! Where work is handed out.

use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};

use super::jobs::mark_of;
use super::{Computer, Failure, Job, Jobs, Line, Off, Order, Session, Why};

/// How much of a task is kept, to know it again.
const TASK: usize = 200;

/// How long is waited for what.
#[derive(Debug, Clone, Copy)]
pub struct Waits {
    /// For a computer to come back that was lost while it was asked to start something.
    pub answer: Duration,
    /// From when it is back until what isn't listed there was never started.
    pub settled: Duration,
    /// Until a computer that is cut off is worth a word.
    pub off: Duration,
    /// Between two looks.
    pub look: Duration,
}

impl Default for Waits {
    fn default() -> Self {
        Self {
            answer: Duration::from_secs(25),
            settled: Duration::from_secs(5),
            off: Duration::from_secs(120),
            look: Duration::from_millis(500),
        }
    }
}

/// How a session of `computer` is called here.
pub fn address(computer: &str, session: &str) -> String {
    format!("{computer}/{session}")
}

/// The computer in an address, unless it is this one, and the session.
pub fn computer_of(address: &str) -> (Option<&str>, &str) {
    match address.split_once('/') {
        Some((computer, session)) => (Some(computer), session),
        None => (None, address),
    }
}

/// How long ago something was, and why, in words for an agent.
pub(super) fn said_of(off: &Off, now_ms: i64) -> String {
    let minutes = (now_ms - off.since_ms).max(0) / 60_000;
    let ago = match minutes {
        0 => "less than a minute ago".to_string(),
        1 => "a minute ago".to_string(),
        2..120 => format!("{minutes} minutes ago"),
        _ => format!("{} hours ago", minutes / 60),
    };
    match &off.why {
        Why::Lost(why) if why.is_empty() => format!("the line was lost {ago}"),
        Why::Lost(why) => format!("the line was lost {ago}: {why}"),
        Why::NeedsLogin => format!("since {ago} the user has to log in to it again"),
        Why::NeedsUpdate => format!("since {ago} what runs there has to be updated"),
    }
}

#[derive(Debug, Clone)]
pub struct Desk {
    pub jobs: Jobs,
    pub waits: Waits,
}

impl Desk {
    pub fn new(jobs: Jobs) -> Self {
        Self { jobs, waits: Waits::default() }
    }

    /// Has a session started on another computer and gives its address. It is never asked for twice:
    /// if the answer is lost, the session is looked for instead. The order may have its id already.
    pub fn give(&self, on: &dyn Computer, mut order: Order) -> Result<String> {
        let (name, now_ms) = (on.name(), chrono::Utc::now().timestamp_millis());
        if let Line::Off(off) = on.line() {
            bail!("{name} can't be reached: {}. Nothing was started", said_of(&off, now_ms));
        }
        let task = start_of(&order.task);
        if order.job.is_empty() {
            order.job = new_id();
        }
        let job = Job {
            id: order.job.clone(),
            computer: on.id().to_string(),
            name: name.to_string(),
            boss: order.boss.clone(),
            task,
            started_ms: now_ms,
            ..Default::default()
        };
        // Before it is asked for, or nobody would look for it after a crash. At the same time nobody
        // else may ask for the same.
        let open = self.jobs.change(|jobs| {
            let same = |known: &&Job| {
                known.session.is_empty()
                    && (&known.computer, &known.boss, &known.task) == (&job.computer, &job.boss, &job.task)
            };
            let open = jobs.iter().any(|known| same(&known));
            if !open {
                jobs.push(job.clone());
            }
            open
        })?;
        ensure!(!open, "{}", unsure(name));

        let started = match on.start(&order) {
            Ok(session) => Some(session),
            Err(Failure::No(err)) => {
                self.jobs.drop(&job.id)?;
                return Err(err);
            }
            Err(Failure::Unsure(err)) => {
                log::warn!("{name} didn't say whether it started a session: {err:#}");
                self.look_for(on, &job.id)?
            }
        };
        let Some(session) = started else { bail!(unsure(name)) };
        self.jobs.keep(&Job { session: session.clone(), ..job })?;
        Ok(address(name, &session))
    }

    /// Has the session at `boss` tell something to one on another computer. It hears what comes of it
    /// from then on, whoever gave the order before.
    pub fn tell(&self, on: &dyn Computer, session: &str, boss: &str, text: &str) -> Result<(), Failure> {
        let turns = || -> Result<u64> {
            let found = on.sessions()?.into_iter().find(|s| s.id == session);
            found.map(|s| s.turns).with_context(|| format!("there is no session {session} on {}", on.name()))
        };
        // Before it is told, or its answer could come before anyone waits for it.
        let taken = turns().and_then(|turns| {
            // What it said to someone else before is no answer to this.
            let said_already = on.said(session).map(|said| mark_of(&said)).unwrap_or_default();
            self.jobs.change(|jobs| {
                let known = jobs.iter_mut().find(|job| job.computer == on.id() && job.session == session);
                let job = match known {
                    Some(known) => known,
                    None => {
                        jobs.push(Job {
                            id: new_id(),
                            computer: on.id().to_string(),
                            name: on.name().to_string(),
                            session: session.to_string(),
                            started_ms: chrono::Utc::now().timestamp_millis(),
                            heard: done(turns),
                            answer: said_already,
                            ..Default::default()
                        });
                        jobs.last_mut().expect("it was just put there")
                    }
                };
                job.boss = boss.to_string();
                job.task = start_of(text);
            })
        });
        taken.map_err(Failure::No)?;
        on.tell(session, boss, text)
    }

    /// The session that was started for a job, if that turns out in time. Fails if it wasn't.
    fn look_for(&self, on: &dyn Computer, job: &str) -> Result<Option<String>> {
        let (since, mut up) = (Instant::now(), None);
        while since.elapsed() < self.waits.answer {
            if on.line() == Line::Connected {
                let up = *up.get_or_insert_with(Instant::now);
                let sessions = on.sessions().unwrap_or_default();
                if let Some(found) = sessions.into_iter().find(|s: &Session| s.job == job) {
                    return Ok(Some(found.id));
                }
                if up.elapsed() >= self.waits.settled {
                    self.jobs.drop(job)?;
                    return Err(anyhow!("the line to {} was lost, and nothing was started there", on.name()));
                }
            } else {
                up = None;
            }
            std::thread::sleep(self.waits.look);
        }
        Ok(None)
    }
}

/// For a job, and what belongs to it.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..12].to_string()
}

fn start_of(task: &str) -> String {
    task.trim().chars().take(TASK).collect()
}

/// [`Job::heard`] once its boss knows how this turn ended.
pub(super) fn done(turns: u64) -> String {
    format!("done {turns}")
}

fn unsure(name: &str) -> String {
    format!(
        "the line to {name} was lost while it was asked to start this, so it may be at work there. \
         Don't start it again, here or elsewhere: Karas looks for it once {name} is back and tells you"
    )
}
