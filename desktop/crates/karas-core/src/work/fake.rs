//! A computer that is only in memory. All that is done with others is tried with it, which shows that
//! handing out work needs nothing of what runs sessions for real.

use std::io::Write;
use std::path::PathBuf;

use anyhow::{Result, anyhow, bail};
use parking_lot::Mutex;

use super::{Computer, Failure, Line, Off, Order, Output, Session, State, Why};

/// What becomes of the next order or message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fate {
    /// It gets there, and the answer is lost with the line.
    AnswerLost,
    /// The line is lost before it gets there.
    NeverThere,
}

#[derive(Default)]
struct Inside {
    line: Option<Line>,
    home: PathBuf,
    sessions: Vec<Session>,
    said: Vec<(String, String)>,
    said_before: Vec<(String, String)>,
    fate: Option<Fate>,
    /// From when on the line that is lost with the next answer stays so.
    stays_off: Option<i64>,
    orders: Vec<Order>,
    /// The session, who told it and what.
    told: Vec<(String, String, String)>,
}

pub struct Fake {
    id: String,
    name: String,
    inside: Mutex<Inside>,
}

impl Fake {
    pub fn new(name: &str) -> Self {
        Self { id: format!("id-{name}"), name: name.to_string(), inside: Mutex::default() }
    }

    /// Commands run in folders of `home`.
    pub fn at(name: &str, home: &std::path::Path) -> Self {
        let fake = Self::new(name);
        fake.inside.lock().home = home.to_path_buf();
        fake
    }

    pub fn cut(&self, since_ms: i64) {
        self.inside.lock().line = Some(lost(since_ms));
    }

    pub fn back(&self) {
        self.inside.lock().line = None;
    }

    pub fn next(&self, fate: Fate) {
        self.inside.lock().fate = Some(fate);
    }

    /// The same, and the computer stays cut off after that.
    pub fn next_and_cut(&self, fate: Fate, since_ms: i64) {
        self.next(fate);
        self.inside.lock().stays_off = Some(since_ms);
    }

    pub fn add(&self, id: &str, job: &str) {
        self.inside.lock().sessions.push(Session {
            id: id.to_string(),
            job: job.to_string(),
            agent: "omp".into(),
            title: String::new(),
            domain: String::new(),
            state: State::Working,
            turns: 0,
        });
    }

    pub fn set(&self, id: &str, state: State) {
        let mut inside = self.inside.lock();
        inside.sessions.iter_mut().find(|s| s.id == id).unwrap().state = state;
    }

    /// The session ends its turn with these words.
    pub fn done(&self, id: &str, said: &str) {
        self.set(id, State::Rests);
        self.turn(id);
        self.says(id, said);
    }

    pub fn turn(&self, id: &str) {
        self.inside.lock().sessions.iter_mut().find(|s| s.id == id).unwrap().turns += 1;
    }

    pub fn says(&self, id: &str, said: &str) {
        let mut inside = self.inside.lock();
        inside.said.retain(|(of, _)| of != id);
        inside.said.push((id.to_string(), said.to_string()));
    }

    /// Someone there tells it something, and it goes on at once.
    pub fn goes_on(&self, id: &str) {
        self.set(id, State::Working);
        let mut inside = self.inside.lock();
        if let Some(at) = inside.said.iter().position(|(of, _)| of == id) {
            let said = inside.said.remove(at);
            inside.said_before.retain(|(of, _)| of != id);
            inside.said_before.push(said);
        }
    }

    pub fn remove(&self, id: &str) {
        self.inside.lock().sessions.retain(|s| s.id != id);
    }

    pub fn orders(&self) -> Vec<Order> {
        self.inside.lock().orders.clone()
    }

    /// What `session` was told since this was asked last, and by whom.
    pub fn told(&self, session: &str) -> Vec<(String, String)> {
        let told = std::mem::take(&mut self.inside.lock().told);
        told.into_iter().filter(|(to, ..)| to == session).map(|(_, from, text)| (from, text)).collect()
    }

    fn fails(&self, act: impl FnOnce(&mut Inside)) -> Result<(), Failure> {
        let mut inside = self.inside.lock();
        if matches!(inside.line, Some(Line::Off(_))) {
            return Err(Failure::No(anyhow!("{} can't be reached", self.name)));
        }
        let fate = inside.fate.take();
        if fate != Some(Fate::NeverThere) {
            act(&mut inside);
        }
        inside.line = inside.stays_off.take().map(lost);
        match fate {
            Some(_) => Err(Failure::Unsure(anyhow!("the line was lost"))),
            None => Ok(()),
        }
    }
}

fn lost(since_ms: i64) -> Line {
    Line::Off(Off { since_ms, why: Why::Lost("No route to host".into()) })
}

impl Computer for Fake {
    fn id(&self) -> &str {
        &self.id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn line(&self) -> Line {
        self.inside.lock().line.clone().unwrap_or(Line::Connected)
    }

    fn sessions(&self) -> Result<Vec<Session>> {
        Ok(self.inside.lock().sessions.clone())
    }

    fn start(&self, order: &Order) -> Result<String, Failure> {
        let id = format!("s{}", self.orders().len() + 1);
        let started = self.fails(|inside| inside.orders.push(order.clone()));
        if self.orders().last().is_some_and(|last| last.job == order.job) {
            self.add(&id, &order.job);
        }
        started.map(|()| id)
    }

    fn tell(&self, session: &str, from: &str, text: &str) -> Result<(), Failure> {
        self.fails(|inside| inside.told.push((session.to_string(), from.to_string(), text.to_string())))
    }

    fn said(&self, session: &str) -> Result<String> {
        said_by(session, &self.inside.lock().said)
    }

    fn said_before(&self, session: &str) -> Result<String> {
        said_by(session, &self.inside.lock().said_before)
    }

    /// Runs it for real, with the folder of this computer as its home.
    fn run(&self, folder: &str, argv: &[&str], input: &[u8]) -> Result<Output, Failure> {
        self.fails(|_| ())?;
        let home = self.inside.lock().home.clone();
        let folder = match folder.strip_prefix("~") {
            Some(rest) => home.join(rest.trim_start_matches('/')),
            None => folder.into(),
        };
        let run = || -> Result<Output> {
            let mut command = std::process::Command::new(argv[0]);
            command.args(&argv[1..]).current_dir(&folder).env("HOME", &home).env_remove("XDG_DATA_HOME");
            let pipe = std::process::Stdio::piped;
            let mut child = command.stdin(pipe()).stdout(pipe()).stderr(pipe()).spawn()?;
            // One that doesn't hear all of it may be done already.
            let _ = child.stdin.take().unwrap().write_all(input);
            let done = child.wait_with_output()?;
            Ok(Output { code: done.status.code(), out: done.stdout, err: done.stderr, ..Default::default() })
        };
        run().map_err(Failure::No)
    }
}

fn said_by(session: &str, all: &[(String, String)]) -> Result<String> {
    match all.iter().find(|(of, _)| of == session) {
        Some((_, said)) => Ok(said.clone()),
        None => bail!("nothing was said yet"),
    }
}
