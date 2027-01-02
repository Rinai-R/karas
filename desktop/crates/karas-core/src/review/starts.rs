//! When the turns and the sessions began, and how the files were then, see [`super::snapshot`].
//!
//! A turn begins with a message to an agent that isn't at work, and lasts until the next one. So
//! what it changed can still be looked at once it is over. An agent that goes on after a question,
//! or because something it left running has ended, goes on with the same turn.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};

use super::review_drafts::load_from;
use super::snapshot::{Snapshots, Why, commit_at, worktree_of};
use crate::herdr::HerdrPane;
use crate::system::config::{karas_config_dir, write_file_atomic};
use crate::transcript::TranscriptStore;

const FILE: &str = "starts.json";

/// From where on changes are shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    #[default]
    Turn,
    /// Since the last commit.
    Uncommitted,
    Session,
}

impl Scope {
    pub const ALL: [Self; 3] = [Self::Turn, Self::Uncommitted, Self::Session];
}

/// How a worktree was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mark {
    Tree(String),
    Not(Why),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Start {
    /// In milliseconds.
    at: i64,
    /// When the files had been written down. Until then `trees` is empty.
    taken: Option<i64>,
    trees: BTreeMap<PathBuf, Mark>,
}

/// What is known of a session on this machine.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    address: String,
    created: i64,
    agent: String,
    session: String,
    pub title: String,
    folder: String,
    /// As it was last seen.
    turns: u64,
    busy: bool,
    asks: bool,
    last_busy: i64,
    /// It had left something running that wakes it.
    background: bool,
    /// Its conversation is empty, so the next turn begins it.
    fresh: bool,
    turn: Option<Start>,
    session_start: Option<Start>,
    /// Other repositories that it edited files in.
    roots: Vec<PathBuf>,
    scope: Option<Scope>,
    /// Since when its terminal is gone.
    gone: Option<i64>,
}

/// What changes are compared with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Base {
    /// A tree, or a commit.
    pub tree: String,
    pub at: i64,
    /// Until when what was changed may be in it already.
    pub taken: i64,
    /// It is only the commit from then, because of this. What wasn't committed by then counts as
    /// changed since.
    pub why: Option<Why>,
}

/// A turn whose files are to be written down.
struct Job {
    who: (String, i64),
    at: i64,
    roots: Vec<PathBuf>,
    folder: String,
    /// It is a turn of its own only if a message was written after this moment.
    unless_since: Option<i64>,
}

struct Check {
    due: Instant,
    left: &'static [u64],
    since: i64,
    who: (String, i64),
    start: Start,
}

enum Word {
    Job(Job),
    Save,
}

#[derive(Default)]
struct State {
    kept: Vec<Kept>,
    /// The sessions were seen before, so what changes now happened while Karas was open.
    followed: bool,
}

pub struct Starts {
    shared: Arc<Shared>,
    words: Mutex<Sender<Word>>,
}

struct Shared {
    state: Mutex<State>,
    told: Condvar,
    dir: PathBuf,
    snapshots: Snapshots,
    transcripts: Arc<TranscriptStore>,
    on_change: Box<dyn Fn() + Send + Sync>,
}

/// Turns that begin within this time of each other have the same start.
const TOGETHER_MS: i64 = 1500;
/// When it is looked whether there is a message, in milliseconds after each other.
const LOOKS: &[u64] = &[800, 2000, 5000];
/// Its record may be written only after its terminal is gone.
const GONE_MS: i64 = 60_000;
const UNUSED_MS: i64 = 30 * 24 * 3_600_000;
const CLEAN_EVERY: Duration = Duration::from_secs(300);
/// Of a session, without that of its folder.
const MAX_ROOTS: usize = 5;
/// How long the panel waits for a start that is being written down.
const PATIENCE: Duration = Duration::from_secs(7);

impl Kept {
    fn is(&self, pane: &HerdrPane) -> bool {
        self.address == pane.address && self.created == pane.created_ms
    }

    /// Enough of its pane to find its conversation.
    pub fn pane(&self) -> HerdrPane {
        HerdrPane {
            id: format!("hc:{}", self.address),
            address: self.address.clone(),
            created_ms: self.created,
            agent: self.agent.clone(),
            session_agent: self.agent.clone(),
            session_id: self.session.clone(),
            cwd: self.folder.clone(),
            ..HerdrPane::default()
        }
    }

    fn starts(&self) -> impl Iterator<Item = &Start> {
        self.turn.iter().chain(&self.session_start)
    }

    fn starts_mut(&mut self) -> impl Iterator<Item = &mut Start> {
        self.turn.iter_mut().chain(&mut self.session_start)
    }
}

/// It waits for an answer. Not that its last turn failed, after which the next one is another.
fn asks(pane: &HerdrPane) -> bool {
    !pane.blocked_kind.is_empty() || matches!(pane.status.as_str(), "blocked" | "waiting")
}

impl Starts {
    /// `on_change` is called, on another thread, whenever a start was written down.
    pub fn open(transcripts: Arc<TranscriptStore>, on_change: impl Fn() + Send + Sync + 'static) -> Self {
        Self::open_in(karas_config_dir(), transcripts, on_change)
    }

    fn open_in(dir: PathBuf, transcripts: Arc<TranscriptStore>, on_change: impl Fn() + Send + Sync + 'static) -> Self {
        let mut kept: Vec<Kept> = load_from(&dir, FILE);
        for start in kept.iter_mut().flat_map(Kept::starts_mut).filter(|start| start.taken.is_none()) {
            // It ended in the middle of it.
            start.taken = Some(start.at);
        }
        let shared = Arc::new(Shared {
            state: Mutex::new(State { kept, followed: false }),
            told: Condvar::new(),
            snapshots: Snapshots::new(dir.join("starts")),
            dir,
            transcripts,
            on_change: Box::new(on_change),
        });
        let (words, heard) = channel();
        let worker = shared.clone();
        let started = std::thread::Builder::new().name("turn-starts".into()).spawn(move || worker.work(&heard));
        if let Err(err) = started {
            log::error!("nobody takes note of where turns begin: {err}");
        }
        Self { shared, words: Mutex::new(words) }
    }

    pub fn snapshots(&self) -> &Snapshots {
        &self.shared.snapshots
    }

    fn say(&self, word: Word) {
        // Without its thread there are no starts, which was logged.
        let _ = self.words.lock().send(word);
    }

    /// The core is gone. What happens until it is back isn't seen.
    pub fn lost(&self) {
        self.shared.state.lock().followed = false;
    }

    /// Takes in how the sessions are now. `archived` has the agents' own ids of those put away.
    pub fn follow(&self, panes: &[HerdrPane], archived: &HashSet<&str>, now: i64) {
        let mut state = self.shared.state.lock();
        let is_first = !std::mem::replace(&mut state.followed, true);
        let before = state.kept.clone();
        let mut jobs = Vec::new();
        let here = |pane: &&HerdrPane| {
            pane.local_folder().is_some() && pane.has_agent() && pane.away.is_empty() && pane.ended.is_none()
        };
        for pane in panes.iter().filter(here) {
            let (kept, is_new) = find_or_add(&mut state.kept, pane, panes);
            jobs.extend(take_in(kept, pane, is_new, is_first, now));
        }
        for kept in &mut state.kept {
            if panes.iter().any(|pane| kept.is(pane)) {
                kept.gone = None;
                continue;
            }
            let since = *kept.gone.get_or_insert(now);
            kept.busy = false;
            let is_archived = !kept.session.is_empty() && archived.contains(kept.session.as_str());
            if is_archived || now - since > GONE_MS {
                kept.turn = None;
            }
            if !is_archived && now - since > GONE_MS {
                kept.session_start = None;
            }
        }
        for kept in &mut state.kept {
            if !kept.busy && now - kept.last_busy > UNUSED_MS {
                (kept.turn, kept.session_start) = (None, None);
            }
        }
        // Another may have to tell that it was at work meanwhile.
        let oldest = state.kept.iter().flat_map(Kept::starts).map(|start| start.at).min();
        state.kept.retain(|kept| {
            let counts = oldest.is_some_and(|at| kept.last_busy >= at);
            kept.gone.is_none_or(|since| now - since <= GONE_MS) || kept.starts().next().is_some() || counts
        });
        let is_changed = state.kept != before;
        drop(state);
        for job in jobs {
            self.say(Word::Job(job));
        }
        if is_changed {
            self.say(Word::Save);
        }
    }

    fn of<R>(&self, pane: &HerdrPane, see: impl FnOnce(&mut Kept) -> R) -> Option<R> {
        let mut state = self.shared.state.lock();
        let by_session = |kept: &Kept| !pane.session_id.is_empty() && kept.session == pane.session_id;
        let at = state.kept.iter().position(|kept| kept.is(pane));
        let at = at.or_else(|| state.kept.iter().position(by_session).filter(|_| !pane.away.is_empty()))?;
        Some(see(&mut state.kept[at]))
    }

    pub fn scope(&self, pane: &HerdrPane) -> Scope {
        self.of(pane, |kept| kept.scope).flatten().unwrap_or_default()
    }

    pub fn set_scope(&self, pane: &HerdrPane, scope: Scope) {
        self.of(pane, |kept| kept.scope = Some(scope));
        self.say(Word::Save);
    }

    /// The session edited files in these repositories, which its next turns begin with as well.
    pub fn note_roots(&self, pane: &HerdrPane, roots: &[PathBuf]) {
        let is_changed = self.of(pane, |kept| {
            let was = kept.roots.len();
            for root in roots {
                if kept.roots.len() < MAX_ROOTS && !kept.roots.contains(root) {
                    kept.roots.push(root.clone());
                }
            }
            kept.roots.len() != was
        });
        if is_changed == Some(true) {
            self.say(Word::Save);
        }
    }

    /// When the turn and the session began. `asked` is when the last message was written, for a turn
    /// that nobody saw begin. Waits for what is being written down.
    pub fn when(&self, pane: &HerdrPane, asked: Option<i64>) -> HashMap<Scope, i64> {
        let mut state = self.shared.state.lock();
        let until = Instant::now() + PATIENCE;
        while state.kept.iter().any(|k| k.is(pane) && k.starts().any(|start| start.taken.is_none())) {
            if self.shared.told.wait_until(&mut state, until).timed_out() {
                break;
            }
        }
        drop(state);
        let known = self.of(pane, |kept| {
            (kept.turn.as_ref().map(|s| s.at), kept.session_start.as_ref().map(|s| s.at), kept.fresh)
        });
        let (turn, session, fresh) = known.unwrap_or_default();
        let mut when = HashMap::new();
        when.extend(turn.or(asked).map(|at| (Scope::Turn, at)));
        let made = (!fresh && pane.created_ms > 0 && asked.is_some()).then_some(pane.created_ms);
        when.extend(session.or(made).map(|at| (Scope::Session, at)));
        when
    }

    /// How the worktree `root` was at the start of `scope`, which was `at`. If `is_lost` what was
    /// written down can't be read. `None` if not even the commit of then is known.
    pub fn base(&self, pane: &HerdrPane, root: &Path, scope: Scope, at: i64, is_lost: bool) -> Option<Base> {
        let start = self.of(pane, |kept| match scope {
            Scope::Turn => kept.turn.clone(),
            Scope::Session => kept.session_start.clone(),
            Scope::Uncommitted => None,
        });
        let start = start.flatten().filter(|start| start.at == at);
        let taken = start.as_ref().and_then(|start| start.taken).unwrap_or(at);
        let why = match start.as_ref().map(|start| start.trees.get(root)) {
            _ if is_lost => Why::Gone,
            Some(Some(Mark::Tree(tree))) => return Some(Base { tree: tree.clone(), at, taken, why: None }),
            Some(Some(Mark::Not(why))) => *why,
            Some(None) => Why::New,
            None => Why::Unseen,
        };
        let commit = commit_at(root, at)?;
        Some(Base { tree: commit.id, at, taken: at, why: (!commit.is_start).then_some(why) })
    }

    /// The other sessions that were at work in the worktree `root` since then, the latest first.
    pub fn others(&self, pane: &HerdrPane, root: &Path, since: i64) -> Vec<Kept> {
        let state = self.shared.state.lock();
        let worked = |kept: &&Kept| !kept.is(pane) && (kept.busy || kept.last_busy >= since);
        let mut others: Vec<Kept> = state.kept.iter().filter(worked).cloned().collect();
        drop(state);
        others.retain(|kept| {
            (pane.session_id.is_empty() || kept.session != pane.session_id)
                && (kept.roots.iter().any(|own| own == root)
                    || worktree_of(Path::new(&kept.folder)).is_some_and(|own| own == root))
        });
        others.sort_by_key(|kept| std::cmp::Reverse(kept.last_busy));
        others
    }
}

/// What is kept of the session of `pane`, and whether it is new.
fn find_or_add<'a>(all: &'a mut Vec<Kept>, pane: &HerdrPane, panes: &[HerdrPane]) -> (&'a mut Kept, bool) {
    if let Some(at) = all.iter().position(|kept| kept.is(pane)) {
        return (&mut all[at], false);
    }
    // It goes on in another terminal, as one that was archived does.
    let goes_on = |kept: &Kept| {
        !kept.session.is_empty() && kept.session == pane.session_id && !panes.iter().any(|other| kept.is(other))
    };
    if let Some(at) = all.iter().position(goes_on) {
        let kept = &mut all[at];
        (kept.address, kept.created) = (pane.address.clone(), pane.created_ms);
        (kept.turns, kept.busy, kept.asks, kept.fresh) = (pane.turns, false, false, false);
        return (kept, false);
    }
    all.push(Kept {
        address: pane.address.clone(),
        created: pane.created_ms,
        session: pane.session_id.clone(),
        fresh: pane.turns == 0 && !pane.picks_up,
        ..Kept::default()
    });
    (all.last_mut().expect("it was just put there"), true)
}

/// Notes how a session is now, and says if that is the start of a turn.
fn take_in(kept: &mut Kept, pane: &HerdrPane, is_new: bool, is_first: bool, now: i64) -> Option<Job> {
    let (busy, asks) = (pane.is_working(), asks(pane));
    // Since when it may have been told something new.
    let rested = kept.last_busy - 1000;
    let mut begins = None;
    if is_first || is_new {
        if is_first && is_new && busy {
            // It is in the middle of something.
            kept.fresh = false;
        } else if is_new && busy {
            begins = Some(None);
        } else if !is_new {
            let same = pane.turns == kept.turns && busy == kept.busy;
            let ended = (kept.busy || kept.asks) && !busy && pane.turns <= kept.turns + 1;
            if !same && !ended {
                // It went on while Karas was closed.
                kept.turn = None;
                kept.fresh = false;
            }
        }
    } else if busy && !kept.busy && !kept.asks {
        begins = Some(kept.background.then_some(rested));
    } else if busy && kept.busy && pane.turns > kept.turns {
        // It rested for a moment, or asked something.
        begins = Some(Some(rested));
    }
    if !kept.session.is_empty() && !pane.session_id.is_empty() && kept.session != pane.session_id {
        // Another conversation in the same terminal. What it is at now may be its first turn.
        kept.fresh = !busy || begins.is_some();
        kept.session_start = kept.turn.clone().filter(|_| !kept.fresh);
    }
    if !pane.session_id.is_empty() {
        kept.session.clone_from(&pane.session_id);
    }
    kept.agent = pane.display_agent().to_string();
    kept.title = name_of(pane);
    kept.folder.clone_from(&pane.cwd);
    if busy || kept.busy {
        kept.last_busy = now;
    }
    (kept.turns, kept.busy, kept.asks) = (pane.turns, busy, asks);
    if !busy {
        kept.background = pane.background > 0;
    }
    let unless_since = begins?;
    if unless_since.is_none() {
        begin(kept, Start { at: now, ..Start::default() });
    }
    Some(Job {
        who: (kept.address.clone(), kept.created),
        at: now,
        roots: kept.roots.clone(),
        folder: kept.folder.clone(),
        unless_since,
    })
}

fn begin(kept: &mut Kept, start: Start) {
    if std::mem::take(&mut kept.fresh) {
        kept.session_start = Some(start.clone());
    }
    kept.turn = Some(start);
}

fn name_of(pane: &HerdrPane) -> String {
    let names = [&pane.named, &pane.title, &pane.turn_title, &pane.label];
    let name = names.into_iter().find(|name| !name.trim().is_empty());
    name.map_or_else(|| pane.display_agent().to_string(), |name| name.trim().to_string())
}

impl Shared {
    fn work(&self, words: &Receiver<Word>) {
        let mut jobs: VecDeque<Job> = VecDeque::new();
        let mut checks: Vec<Check> = Vec::new();
        // When each worktree was last begun to be read, and what came of it.
        let mut last: HashMap<PathBuf, (i64, i64, Mark)> = HashMap::new();
        let mut cleaned = None::<Instant>;
        let mut is_unclean = true;
        loop {
            let mut is_changed = false;
            if jobs.is_empty() {
                let due = checks.iter().map(|check| check.due).min();
                let clean = is_unclean.then(|| cleaned.map_or_else(Instant::now, |at| at + CLEAN_EVERY));
                let wake = [due, clean].into_iter().flatten().min();
                let word = match wake {
                    Some(at) => words.recv_timeout(at.saturating_duration_since(Instant::now())),
                    None => words.recv().map_err(|_| RecvTimeoutError::Disconnected),
                };
                match word {
                    Ok(Word::Job(job)) => jobs.push_back(job),
                    Ok(Word::Save) => (is_changed, is_unclean) = (true, true),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            while let Ok(word) = words.try_recv() {
                match word {
                    Word::Job(job) => jobs.push_back(job),
                    Word::Save => is_changed = true,
                }
            }
            if let Some(job) = jobs.pop_front() {
                let start = self.take(&job, &mut last);
                match job.unless_since {
                    None => self.put(&job.who, &start),
                    Some(since) => checks.push(Check {
                        due: Instant::now() + Duration::from_millis(LOOKS[0]),
                        left: &LOOKS[1..],
                        since,
                        who: job.who,
                        start,
                    }),
                }
                (is_changed, is_unclean) = (true, true);
            }
            let now = Instant::now();
            let (due, later): (Vec<_>, Vec<_>) = checks.into_iter().partition(|check| check.due <= now);
            checks = later;
            for check in due {
                is_changed |= self.look(check, &mut checks);
            }
            if is_changed {
                let kept = self.state.lock().kept.clone();
                // It is logged if this fails. Then they are only known until Karas is closed.
                let _ = serde_json::to_vec(&kept).map(|bytes| write_file_atomic(&self.dir, FILE, &bytes));
            }
            if is_unclean && jobs.is_empty() && cleaned.is_none_or(|at| at.elapsed() >= CLEAN_EVERY) {
                self.snapshots.clean(&self.needed(&checks));
                (cleaned, is_unclean) = (Some(Instant::now()), false);
            }
        }
    }

    /// Writes down how the files are. What others that began just now had is taken for it.
    fn take(&self, job: &Job, last: &mut HashMap<PathBuf, (i64, i64, Mark)>) -> Start {
        let mut roots: Vec<PathBuf> = worktree_of(Path::new(&job.folder)).into_iter().collect();
        for root in &job.roots {
            if !roots.contains(root) && root.join(".git").exists() {
                roots.push(root.clone());
            }
        }
        let now = || chrono::Utc::now().timestamp_millis();
        let (mut trees, mut taken) = (BTreeMap::new(), job.at);
        for root in roots {
            let known = last.get(&root).filter(|(began, ..)| *began >= job.at - TOGETHER_MS).cloned();
            let (_, done, mark) = known.unwrap_or_else(|| {
                let began = now();
                let mark = match self.snapshots.take(&root) {
                    Ok(taken) => Mark::Tree(taken.tree),
                    Err(why) => Mark::Not(why),
                };
                last.insert(root.clone(), (began, now(), mark.clone()));
                (began, now(), mark)
            });
            taken = taken.max(done);
            trees.insert(root, mark);
        }
        last.retain(|_, (began, ..)| *began >= job.at - TOGETHER_MS);
        Start { at: job.at, taken: Some(taken), trees }
    }

    fn put(&self, who: &(String, i64), start: &Start) {
        let mut state = self.state.lock();
        if let Some(kept) = state.kept.iter_mut().find(|k| k.address == who.0 && k.created == who.1) {
            for known in kept.starts_mut().filter(|known| known.at == start.at) {
                known.clone_from(start);
            }
        }
        drop(state);
        self.told.notify_all();
        (self.on_change)();
    }

    /// Looks whether a message began this turn. Whether it did.
    fn look(&self, check: Check, later: &mut Vec<Check>) -> bool {
        let find = |kept: &&mut Kept| kept.address == check.who.0 && kept.created == check.who.1;
        let pane = self.state.lock().kept.iter_mut().find(find).map(|kept| kept.pane());
        let Some(pane) = pane else { return false };
        if self.transcripts.last_message(&pane).is_none_or(|at| at < check.since) {
            if let [next, left @ ..] = check.left {
                later.push(Check { due: Instant::now() + Duration::from_millis(*next), left, ..check });
            }
            return false;
        }
        let mut state = self.state.lock();
        if let Some(kept) = state.kept.iter_mut().find(find)
            && kept.turn.as_ref().is_none_or(|turn| turn.at < check.start.at)
        {
            begin(kept, check.start);
        }
        drop(state);
        (self.on_change)();
        true
    }

    /// The trees that a start has, by their worktree.
    fn needed(&self, checks: &[Check]) -> HashMap<PathBuf, Vec<String>> {
        let state = self.state.lock();
        let mut all: HashMap<PathBuf, Vec<String>> = HashMap::new();
        for start in state.kept.iter().flat_map(Kept::starts).chain(checks.iter().map(|check| &check.start)) {
            for (root, mark) in &start.trees {
                if let Mark::Tree(tree) = mark {
                    all.entry(root.clone()).or_default().push(tree.clone());
                }
            }
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process::Command;

    use super::*;
    use crate::testing::Folder;

    struct Place {
        folder: Folder,
        starts: Starts,
        panes: Vec<HerdrPane>,
        now: i64,
    }

    impl Place {
        fn new() -> Self {
            let folder = Folder::new();
            fs::create_dir(folder.join("repo")).unwrap();
            let git = Command::new("git").args(["init", "-q"]).current_dir(folder.join("repo")).status();
            assert!(git.unwrap().success());
            let starts = Starts::open_in(folder.join("config"), Arc::default(), || {});
            let now = chrono::Utc::now().timestamp_millis();
            let mut place = Self { folder, starts, panes: Vec::new(), now };
            place.follow();
            place
        }

        fn add(&mut self, address: &str, session: &str) -> usize {
            self.panes.push(HerdrPane {
                address: address.into(),
                agent: "omp".into(),
                session_id: session.into(),
                named: format!("named {address}"),
                created_ms: self.now,
                cwd: self.folder.join("repo").to_string_lossy().into_owned(),
                status: "idle".into(),
                ..HerdrPane::default()
            });
            self.follow();
            self.panes.len() - 1
        }

        fn follow(&mut self) {
            self.now += 2000;
            self.starts.follow(&self.panes, &HashSet::new(), self.now);
        }

        fn is(&mut self, pane: usize, status: &str) {
            let pane = &mut self.panes[pane];
            pane.turns += u64::from(pane.status == "working" && status != "working");
            pane.status = status.into();
            self.follow();
        }

        fn write(&self, text: &str) {
            fs::write(self.folder.join("repo/file"), text).unwrap();
        }

        /// What `file` was when this began, once that is written down.
        fn was(&self, pane: usize, scope: Scope) -> Option<String> {
            let (pane, root) = (&self.panes[pane], self.folder.join("repo"));
            let at = *self.starts.when(pane, None).get(&scope)?;
            let base = self.starts.base(pane, &root, scope, at, false)?;
            assert_eq!(base.why, None);
            let now = self.starts.snapshots().take(&root).unwrap().tree;
            let diff = self.starts.snapshots().diff(&root, &base.tree, &now, Path::new("file")).unwrap();
            let was = diff.lines().find_map(|line| line.strip_prefix('-').filter(|l| !l.starts_with("--")));
            Some(was.unwrap_or("the same").to_string())
        }

        fn again(mut self) -> Self {
            // What is heard last is written down by then.
            std::thread::sleep(Duration::from_millis(300));
            self.starts = Starts::open_in(self.folder.join("config"), Arc::default(), || {});
            self
        }
    }

    #[test]
    fn a_turn_lasts_from_its_message_to_the_next_one() {
        let mut p = Place::new();
        p.write("0");
        let a = p.add("t1", "one");
        assert_eq!(p.was(a, Scope::Turn), None);
        p.is(a, "working");
        assert_eq!(p.was(a, Scope::Turn).unwrap(), "the same");
        p.write("1");
        // A question is no end of it.
        p.is(a, "blocked");
        p.is(a, "working");
        p.is(a, "idle");
        assert_eq!(p.was(a, Scope::Turn).unwrap(), "0");
        p.is(a, "working");
        assert_eq!(p.was(a, Scope::Turn).unwrap(), "the same");
        p.write("2");
        assert_eq!(p.was(a, Scope::Turn).unwrap(), "1");
        assert_eq!(p.was(a, Scope::Session).unwrap(), "0");
        // A turn that failed isn't one that asks.
        p.panes[a].error = "overloaded".into();
        p.is(a, "idle");
        p.panes[a].error.clear();
        p.is(a, "working");
        assert_eq!(p.was(a, Scope::Turn).unwrap(), "the same");

        // Another conversation in the same terminal begins anew.
        p.is(a, "idle");
        p.panes[a].session_id = "two".into();
        p.follow();
        p.write("3");
        p.is(a, "working");
        assert_eq!(p.was(a, Scope::Turn).unwrap(), "the same");
        p.write("4");
        assert_eq!(p.was(a, Scope::Session).unwrap(), "3");
    }

    #[test]
    fn what_wakes_by_itself_goes_on_with_its_turn() {
        let mut p = Place::new();
        p.write("0");
        let a = p.add("t1", "one");
        p.is(a, "working");
        assert_eq!(p.was(a, Scope::Turn).unwrap(), "the same");
        p.write("1");
        p.panes[a].background = 1;
        p.is(a, "idle");
        p.panes[a].background = 0;
        p.is(a, "working");
        // There is no message, for there is no conversation.
        std::thread::sleep(Duration::from_millis(1200));
        assert_eq!(p.was(a, Scope::Turn).unwrap(), "0");
    }

    #[test]
    fn starts_outlast_karas_but_not_what_happened_while_it_was_closed() {
        let mut p = Place::new();
        p.write("0");
        let (a, b, c) = (p.add("t1", "one"), p.add("t2", "two"), p.add("t3", "three"));
        for pane in [a, b, c] {
            p.is(pane, "working");
        }
        assert_eq!(p.was(c, Scope::Turn).unwrap(), "the same");
        p.is(b, "idle");
        p.starts.set_scope(&p.panes[a], Scope::Session);
        p.write("1");
        let mut p = p.again();
        // One ended meanwhile, one was told something new, one still works.
        p.panes[a].status = "idle".into();
        p.panes[a].turns += 1;
        p.panes[b].status = "working".into();
        p.follow();
        assert_eq!(p.was(a, Scope::Turn).unwrap(), "0");
        assert_eq!(p.was(c, Scope::Turn).unwrap(), "0");
        assert_eq!((p.was(b, Scope::Turn), p.was(b, Scope::Session).unwrap()), (None, "0".into()));
        assert_eq!((p.starts.scope(&p.panes[a]), p.starts.scope(&p.panes[b])), (Scope::Session, Scope::Turn));
        // With its message it is at least known when that was.
        assert_eq!(p.starts.when(&p.panes[b], Some(7))[&Scope::Turn], 7);

        // It goes on in another terminal, as it does from the archive.
        p.panes[c] = HerdrPane { address: "t9".into(), created_ms: 1, ..p.panes[c].clone() };
        p.follow();
        assert_eq!(p.was(c, Scope::Session).unwrap(), "0");
        // Another one that got the old address has nothing of it.
        let d = p.add("t3", "");
        assert_eq!(p.was(d, Scope::Session), None);
    }

    #[test]
    fn sessions_that_begin_together_share_a_start_and_know_of_each_other() {
        let mut p = Place::new();
        p.write("0");
        let all: Vec<usize> = (0..12).map(|n| p.add(&format!("t{n}"), &format!("s{n}"))).collect();
        let idle = p.add("t20", "idle");
        for pane in &all {
            p.panes[*pane].status = "working".into();
        }
        // Long after they were added, as far as the clock goes that starts are compared by.
        p.now = chrono::Utc::now().timestamp_millis() + 1000;
        p.follow();
        let root = p.folder.join("repo");
        let trees: HashSet<String> = all
            .iter()
            .map(|pane| {
                let pane = &p.panes[*pane];
                let at = p.starts.when(pane, None)[&Scope::Turn];
                p.starts.base(pane, &root, Scope::Turn, at, false).unwrap().tree
            })
            .collect();
        assert_eq!(trees.len(), 1);
        let others = |pane: usize, since: i64| -> HashSet<String> {
            p.starts.others(&p.panes[pane], &root, since).into_iter().map(|kept| kept.title).collect()
        };
        assert_eq!(others(all[0], p.now).len(), 11);
        assert!(!others(all[0], 1).contains("named t20") && others(idle, 1).len() == 12);
        assert!(p.starts.others(&p.panes[idle], Path::new("/elsewhere"), 0).is_empty());
    }

    #[test]
    fn what_was_written_down_goes_with_the_session() {
        let mut p = Place::new();
        p.write("0");
        let (a, b) = (p.add("t1", "one"), p.add("t2", "two"));
        p.is(a, "working");
        p.is(b, "working");
        p.was(b, Scope::Turn).unwrap();
        let gone = std::mem::take(&mut p.panes);
        p.follow();
        p.now += GONE_MS + 1;
        p.starts.follow(&[], &HashSet::from(["two"]), p.now);
        let kept = |p: &Place| -> Vec<(String, bool, bool)> {
            let state = p.starts.shared.state.lock();
            let all = state.kept.iter();
            all.map(|k| (k.address.clone(), k.turn.is_some(), k.session_start.is_some())).collect()
        };
        // That it worked there still counts for the other.
        assert_eq!(kept(&p), [("t1".into(), false, false), ("t2".into(), false, true)]);
        p.panes = vec![gone[1].clone()];
        assert_eq!(p.starts.shared.needed(&[]).len(), 1);
        p.now += UNUSED_MS + 1;
        p.starts.follow(&[], &HashSet::from(["two"]), p.now);
        assert!(kept(&p).is_empty() && p.starts.shared.needed(&[]).is_empty());
    }
}
