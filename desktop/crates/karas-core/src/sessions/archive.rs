//! Workers that are put away: their agent is quit, and what starts it again stays in
//! `workspace.json`. That is written before anything ends, and goes only once the agent runs again.

use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

use crate::bots::topic::{Topic, Topics};
use crate::bots::workspace::{
    KarasProfileSession, KarasWorkspaceFile, load_workspace, partition_bot_panes, update_workspace,
};
use crate::herdr::{AgentStart, HerdrClient, HerdrPane, HerdrSnapshot, can_resume, seconds_of};
use crate::sessions::outbox::{Outbox, Ride};
use crate::system::config::karas_config_dir;
use crate::system::i18n::{Trouble, TroubleWith};
use crate::transcript::{TranscriptLoad, TranscriptStore, find_transcript_for_pane};

const NO_WORKER: Trouble = Trouble("only a session below a bot can be archived", "只有机器人下面的会话可以归档");
pub(crate) const FAR: Trouble = Trouble("a session on another machine can't be archived", "其他机器上的会话不能归档");
const WORKS: Trouble = Trouble("it is working", "它正在工作");
const ASKS: Trouble = Trouble("it needs you", "它在等你处理");
const BACKGROUND: Trouble =
    Trouble("something it started still runs in the background", "它启动的东西还在后台运行");
pub(crate) const RUNS: Trouble = Trouble("it still runs", "还在运行");
const UNKNOWN: Trouble = Trouble("what runs in it can't be told", "无法确认它还在运行什么");
const SIDE_CHAT: Trouble = Trouble("a side chat is open beside it", "它旁边还开着侧聊");
const STARTED: Trouble = Trouble("a session it started is still open", "它启动的会话还开着");
const IN_TOPIC: Trouble = Trouble("it is in an open topic", "它还在一个没有结束的话题里");
const NO_RESUME: Trouble = Trouble("its agent can't be started again later", "它的智能体之后无法恢复");
pub(crate) const NO_SESSION: Trouble =
    Trouble("its conversation can't be found, so it couldn't go on later", "找不到它的对话记录，之后无法继续");
pub const QUEUED: Trouble = Trouble("a message for it is waiting or on its way", "还有发给它的消息在排队或发送中");
pub(crate) const MOVED_ON: Trouble = Trouble("something has just happened in it", "它刚刚有了新动静");
const NOT_ARCHIVED: Trouble = Trouble("this session isn't archived", "这个会话没有归档");
const NO_FOLDER: Trouble = Trouble("the folder it worked in is gone", "它的工作目录已经不在了");
const NOT_WRITTEN: Trouble = Trouble("it couldn't be written down", "没能保存记录");

/// What starts the agent of a session again where it was, beside what its record has anyway.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Kept {
    /// When it was put away.
    pub at: i64,
    /// The agent's own id of the conversation.
    pub session: String,
    pub folder: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub domain: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub space: String,
    /// The name the user gave it. The record's title may be the agent's own.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub named: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub permission_mode: String,
    pub last_active: i64,
}

/// A session that an agent asks to have archived, from its own program. Only the open Karas knows
/// what waits for it and what the user writes there, so that one does it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Ask {
    pub address: String,
    pub at: i64,
    /// Why it couldn't be done.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

const NOBODY: Trouble = Trouble("only an open Karas can archive a session", "只有打开着的 Karas 能归档会话");

/// Asks the open Karas to archive the session at `address`, and waits until it has or says why not.
pub(crate) fn ask_to_put_away(address: &str) -> Result<()> {
    const LIMIT: Duration = Duration::from_secs(60);
    let ask = Ask { address: address.to_string(), at: chrono::Utc::now().timestamp_millis(), why: None };
    let is_it = |other: &Ask| other.address == ask.address && other.at == ask.at;
    update_workspace(|file| {
        file.asks.retain(|other| other.address != ask.address);
        file.asks.push(ask.clone());
        Ok(())
    })?;
    let since = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(200));
        match load_workspace()?.0.asks.iter().find(|other| is_it(other)) {
            None => return Ok(()),
            Some(Ask { why: None, .. }) if since.elapsed() < LIMIT => {}
            Some(Ask { why, .. }) => {
                let why = why.clone();
                update_workspace(|file| Ok(file.asks.retain(|other| !is_it(other))))?;
                match why {
                    Some(why) => bail!(why),
                    None => bail!(NOBODY),
                }
            }
        }
    }
}

impl KarasProfileSession {
    /// What was kept of it, if it is put away. Its terminal may be on its way out still.
    pub fn kept(&self) -> Option<&Kept> {
        self.kept.as_ref().filter(|_| self.archived)
    }

    fn bare_address(&self) -> &str {
        self.address.strip_prefix("hc:").unwrap_or(&self.address)
    }

    /// Whether `pane` is the terminal it was put away from, which hasn't ended.
    pub(crate) fn is_still(&self, pane: &HerdrPane) -> bool {
        self.bare_address() == pane.address && self.kept().is_none_or(|kept| pane.created_ms <= kept.at)
    }

    /// The id of what stands in for the archived session with this record. Not its old terminal's:
    /// what is meant for one that is gone must never reach another.
    pub fn stand_in_id(record: &str) -> String {
        format!("away:{record}")
    }

    /// Stands in for its terminal, so that its conversation can be read. Nothing runs in it.
    pub fn stand_in(&self) -> Option<HerdrPane> {
        let kept = self.kept()?;
        let id = Self::stand_in_id(&self.id);
        Some(HerdrPane {
            id: id.clone(),
            address: id,
            away: self.id.clone(),
            cwd: kept.folder.clone(),
            agent: self.agent.clone(),
            session_agent: self.agent.clone(),
            session_id: kept.session.clone(),
            title: self.title.clone(),
            named: kept.named.clone(),
            domain: kept.domain.clone(),
            workspace_tag: self.workspace.clone(),
            status: "done".to_string(),
            last_active_ms: kept.last_active,
            // It was told something, or there would be no conversation.
            turns: 1,
            ..Default::default()
        })
    }
}

impl KarasWorkspaceFile {
    /// What is put away of a bot's, what was at work last first. `live` tells which terminals there
    /// still are: one that couldn't be ended isn't away.
    pub fn archived_of<'a>(&'a self, bot: &str, live: &[HerdrPane]) -> Vec<&'a KarasProfileSession> {
        let away = |s: &&KarasProfileSession| {
            let Some(kept) = s.kept().filter(|_| s.owner == bot) else { return false };
            // The one that is being woken is among the others already.
            !live.iter().any(|pane| s.is_still(pane) || pane.session_id == kept.session)
        };
        let mut found: Vec<_> = self.sessions.iter().filter(away).collect();
        found.sort_by_key(|s| std::cmp::Reverse(s.kept().map_or(0, |kept| kept.last_active)));
        found
    }

    /// Writes down what starts `pane` again, as a worker of `bot`. Returns the record's id.
    fn put_away(&mut self, bot: &str, pane: &HerdrPane, model: String, effort: String, now: i64) -> String {
        let at = |s: &KarasProfileSession| s.bare_address() == pane.address;
        let newest = |file: &Self| {
            let own = file.sessions.iter().enumerate().filter(|(_, s)| at(s));
            own.max_by_key(|(_, s)| s.created).map(|(i, _)| i)
        };
        let i = newest(self).unwrap_or_else(|| {
            // Karas only knew it by who started it.
            self.sessions.push(KarasProfileSession::of_bot(bot, "", false, &pane.address));
            self.sessions.len() - 1
        });
        let record = &mut self.sessions[i];
        record.title = pane.conversation_title();
        record.agent = pane.display_agent().to_string();
        record.workspace = pane.workspace_tag.clone();
        (record.model, record.effort) = (model, effort);
        record.archived = true;
        record.kept = Some(Kept {
            at: now,
            session: pane.session_id.clone(),
            folder: pane.cwd.clone(),
            domain: pane.domain.clone(),
            space: pane.space.clone(),
            named: pane.named.clone(),
            permission_mode: pane.permission_mode.clone(),
            last_active: pane.last_active_ms,
        });
        record.id.clone()
    }

    /// It runs, in the terminal at `address` if that is another than before.
    fn takes_back(&mut self, id: &str, address: Option<&str>) {
        let Some(record) = self.sessions.iter_mut().find(|s| s.id == id) else { return };
        record.archived = false;
        record.kept = None;
        if let Some(address) = address.filter(|address| *address != record.bare_address()) {
            // What it started, and what it wrote to others, still names the old one.
            let old = std::mem::replace(&mut record.address, address.to_string());
            record.was.push(old.strip_prefix("hc:").map(str::to_string).unwrap_or(old));
        }
    }

    /// Takes back those that were to be put away but whose terminal goes on: Karas was quit, or the
    /// core lost, in between.
    pub fn keep_those_that_stayed(&mut self, live: &[HerdrPane], now: i64) {
        /// By then an agent that was told to leave has, whichever program told it.
        const LEAVES_MS: i64 = 120_000;
        for s in &mut self.sessions {
            let late = s.kept().is_some_and(|kept| now - kept.at > LEAVES_MS);
            if late && live.iter().any(|pane| s.is_still(pane)) {
                (s.archived, s.kept) = (false, None);
            }
        }
    }
}

/// Why a session can't be put away now, by what the core and the files tell of it. What only the
/// window knows, such as drafts, is not in here.
pub fn stays(
    pane: &HerdrPane,
    sessions: &HerdrSnapshot,
    file: &KarasWorkspaceFile,
    topics: &[Topic],
) -> Option<Trouble> {
    let owned = partition_bot_panes(file, &sessions.panes);
    let works_for_bot = owned.worker_panes_by_bot.values().any(|ids| ids.contains(&pane.id));
    if !works_for_bot || file.bot_at(&pane.address).is_some() || !pane.side_of.is_empty() {
        return Some(NO_WORKER);
    }
    // One started without Karas ends with it.
    let started = || sessions.panes.iter().any(|p| p.started_by.first() == Some(&pane.address));
    in_use(pane, sessions, topics).or_else(|| started().then_some(STARTED))
}

/// Why the agent of a session can't be quit now, or couldn't go on with it later.
pub(crate) fn in_use(pane: &HerdrPane, sessions: &HerdrSnapshot, topics: &[Topic]) -> Option<Trouble> {
    if pane.machine().is_some() {
        return Some(FAR);
    }
    if pane.is_working() {
        return Some(WORKS);
    }
    if pane.needs_attention() {
        return Some(ASKS);
    }
    if pane.background > 0 {
        return Some(BACKGROUND);
    }
    if sessions.panes.iter().any(|p| p.side_of == pane.address) {
        return Some(SIDE_CHAT);
    }
    let is_in = |t: &Topic| t.id == pane.topic || t.members.iter().any(|m| m.address == pane.address);
    if topics.iter().any(|t| !t.archived && is_in(t)) {
        return Some(IN_TOPIC);
    }
    if !can_resume(pane.display_agent()) {
        return Some(NO_RESUME);
    }
    pane.session_id.is_empty().then_some(NO_SESSION)
}

/// Whether nothing has happened in it for `hours`.
pub fn is_quiet(pane: &HerdrPane, hours: u32, now: i64) -> bool {
    now - pane.last_active_ms.max(pane.created_ms) >= i64::from(hours) * 3_600_000
}

/// Tells when the time can be trusted to say how long something was quiet. After the computer slept,
/// or its clock was set, everything seems to have been quiet for long, and the user is just back.
#[derive(Debug, Default)]
pub struct Steady {
    last: Option<(Instant, i64)>,
    since: Option<Instant>,
}

impl Steady {
    const SETTLES: Duration = Duration::from_secs(600);
    const DRIFT_MS: i64 = 60_000;

    /// `now` stands still while the computer sleeps, `wall` doesn't.
    pub fn is_steady(&mut self, now: Instant, wall: i64) -> bool {
        let jumped = self.last.is_none_or(|(at, was)| {
            let passed = i64::try_from(now.duration_since(at).as_millis()).unwrap_or(i64::MAX);
            (wall - was - passed).abs() > Self::DRIFT_MS
        });
        if jumped {
            self.since = Some(now);
        }
        self.last = Some((now, wall));
        self.since.is_some_and(|since| now.duration_since(since) >= Self::SETTLES)
    }
}

/// The programs agents keep for as long as they run, which say nothing about work. Nor does what
/// those start. Most are language servers, of which omp alone knows fifty.
static HELPER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)
        \bmcp\b | mcp[-_]server | [-_]mcp\b
        | language[-_]?server | langserver | (\b|_)lsp\b | rust-analyzer | gopls | jdt\.ls
        | (^|/)([\w-]+[-_]ls | clangd | zls | ols | nil | nixd | metals | texlab | marksman | jdtls
            | svelteserver | solargraph | intelephense | pylsp | ocamllsp | (ty|ruff)\ server)(\s|$)
        | caffeinate | statusline | code-mode-host | cua_node | fsmonitor--daemon
        | ^omp:\ idle\ interpreter",
    )
    .expect("valid pattern")
});

/// What the agent runs code in and keeps, if it is that, by the language. What those start is work.
fn kernel(command: &str) -> Option<&'static str> {
    match command {
        c if c.contains("ipykernel") || c.contains("omp-python-runner") => Some("Python"),
        c if c.contains("__omp_worker_js_eval") => Some("JavaScript"),
        _ => None,
    }
}

/// The agent keeps these, too, but what they start is work. One that runs a command is work itself.
fn is_worker(command: &str) -> bool {
    command.contains("__omp_worker_") && !command.contains("__omp_worker_shell_process")
}

/// Whether this is an agent itself. Codex from npm, for one, runs below a `node`, and what it starts
/// is work.
fn is_agent(command: &str) -> bool {
    let program = command.split_whitespace().next().unwrap_or_default();
    can_resume(program.rsplit('/').next().unwrap_or_default())
}

/// A command as one would call it: without the folders, and not all of it if it is long.
fn called(command: &str) -> String {
    const LONG: usize = 60;
    // What omp runs for a command says so first.
    let command = command.split_once("__omp_worker_shell_process").and_then(|(_, run)| run.split_once(" -- "))
        .map_or(command, |(_, run)| run);
    let words = command.split_whitespace().map(|word| match word.starts_with('/') {
        true => word.trim_end_matches('/').rsplit('/').next().unwrap_or(word),
        false => word,
    });
    let said = words.collect::<Vec<_>>().join(" ");
    match said.char_indices().nth(LONG) {
        Some((end, _)) => format!("{}…", said[..end].trim_end()),
        None => said,
    }
}

/// What runs below the agent `pid` that isn't a helper of its, going by what
/// `ps -axo pid=,ppid=,etime=,pcpu=,command=` printed. Helpers start with the agent, or are known.
/// `services` are those it started elsewhere, with their names. Fails if the agent isn't there:
/// that says nothing about what runs.
fn left_running(ps: &str, pid: i64, services: &[(String, i64)]) -> Result<Option<String>> {
    // No model answers this soon, so it isn't something it was asked for.
    const WITH_IT_SECS: u64 = 3;
    // One at rest takes a tenth of a percent.
    const COMPUTES: f32 = 5.0;
    let rows: Vec<(i64, i64, u64, f32, &str)> = ps
        .lines()
        .filter_map(|line| {
            let (pid, rest) = line.trim_start().split_once(char::is_whitespace)?;
            let (parent, rest) = rest.trim_start().split_once(char::is_whitespace)?;
            let (age, rest) = rest.trim_start().split_once(char::is_whitespace)?;
            let (cpu, command) = rest.trim_start().split_once(char::is_whitespace)?;
            // Some languages write the share with a comma.
            let cpu = cpu.replace(',', ".").parse().ok()?;
            Some((pid.parse().ok()?, parent.parse().ok()?, seconds_of(age)?, cpu, command.trim_start()))
        })
        .collect();
    let agent = rows.iter().find(|row| row.0 == pid).context(UNKNOWN)?;
    if let Some((name, _)) = services.iter().find(|(_, pid)| rows.iter().any(|row| row.0 == *pid)) {
        return Ok(Some(name.clone()));
    }
    let mut below = vec![pid];
    while let Some(parent) = below.pop() {
        for &(pid, _, age, cpu, command) in rows.iter().filter(|row| row.1 == parent) {
            if command.contains("__omp_worker_subagent") {
                return Ok(Some("subagent".to_string()));
            }
            let with_it = age + WITH_IT_SECS >= agent.2;
            if let Some(language) = kernel(command) {
                // A thread of its leaves no program behind.
                if cpu >= COMPUTES {
                    return Ok(Some(language.to_string()));
                }
                below.push(pid);
            } else if is_worker(command) || with_it && is_agent(command) {
                below.push(pid);
            } else if !with_it && !HELPER.is_match(command) {
                return Ok(Some(called(command)));
            }
        }
    }
    Ok(None)
}

/// What the omp session `session` has running that ends with it, by name and process. These run
/// below a program that all of omp shares, which keeps track of them in the database `path`.
fn services_of(path: &Path, session: &str) -> rusqlite::Result<Vec<(String, i64)>> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut all = db.prepare("SELECT label, pid, policy FROM units WHERE owner = ?1 AND pid IS NOT NULL")?;
    let rows = all.query_map([session], |row| Ok((row.get(0)?, row.get(1)?, row.get::<_, String>(2)?)))?;
    let ends_with_it = |policy: &str| {
        serde_json::from_str::<serde_json::Value>(policy).is_ok_and(|policy| policy["hold"] == "leases")
    };
    let rows = rows.collect::<rusqlite::Result<Vec<_>>>()?.into_iter();
    Ok(rows.filter(|(_, _, policy)| ends_with_it(policy)).map(|(name, pid, _)| (name, pid)).collect())
}

/// The model and the effort a session works with, by its conversation. Fails without one.
pub(crate) fn model_of(transcripts: &TranscriptStore, pane: &HerdrPane) -> Result<(String, String)> {
    ensure!(find_transcript_for_pane(pane).is_some(), NO_SESSION);
    let read = transcripts.load(pane, 1, None, &|_, _| bail!(FAR));
    let TranscriptLoad::Loaded(read) = read else { bail!(NO_SESSION) };
    let settings = read.settings;
    let effort = if settings.effort_mode.is_empty() { settings.effort } else { settings.effort_mode };
    Ok((settings.model, effort))
}

/// What the agent of `pane` has left running, if that would end with it.
pub(crate) fn runs_below(client: &HerdrClient, pane: &HerdrPane) -> Result<Option<String>> {
    let pid = client.agent_pid(&pane.address)?.context(UNKNOWN)?;
    let ps = std::process::Command::new("/bin/ps")
        .args(["-axo", "pid=,ppid=,etime=,pcpu=,command="])
        .output()
        .context(UNKNOWN)?;
    let kept = dirs::home_dir().map(|home| home.join(".omp/run/daemon/daemon.db"));
    let services = match kept.filter(|path| pane.display_agent() == "omp" && path.exists()) {
        Some(path) => services_of(&path, &pane.session_id).unwrap_or_else(|err| {
            log::warn!("what omp runs for {} isn't known: {err}", pane.address);
            vec![]
        }),
        None => vec![],
    };
    left_running(&String::from_utf8_lossy(&ps.stdout), pid, &services)
}

/// What is needed to put sessions away.
#[derive(Clone)]
pub struct Archive {
    pub client: HerdrClient,
    pub outbox: Outbox,
}

/// A session that is written down, and whose agent is still there.
#[must_use]
pub struct Leaving {
    archive: Archive,
    pane: HerdrPane,
    id: String,
    /// Nothing is sent to it as long as there is this.
    _ride: Ride,
}

impl Archive {
    /// The session as it is now, and the bot it works for. Fails if it has to stay, or isn't as in
    /// `pane` anymore.
    fn look(&self, transcripts: &TranscriptStore, pane: &HerdrPane) -> Result<(HerdrPane, String)> {
        let mut sessions = self.client.fetch_snapshot()?;
        transcripts.mark_last_turns(&mut sessions.panes);
        let file = load_workspace()?.0;
        let topics = Topics::new(self.client.clone()).list()?;
        let now = sessions.panes.iter().find(|p| p.address == pane.address).context(MOVED_ON)?;
        if let Some(why) = stays(now, &sessions, &file, &topics) {
            bail!(why);
        }
        let same = now.turns == pane.turns
            && now.last_active_ms == pane.last_active_ms
            && now.session_id == pane.session_id;
        ensure!(same, MOVED_ON);
        let mut owned = partition_bot_panes(&file, &sessions.panes).worker_panes_by_bot.into_iter();
        let (bot, _) = owned.find(|(_, ids)| ids.contains(&now.id)).context(NO_WORKER)?;
        Ok((now.clone(), bot))
    }

    /// Writes down what starts the session of `pane`, as it was last seen, again. Nothing has ended
    /// by then. Blocks on the core.
    pub fn prepare(&self, transcripts: &TranscriptStore, pane: &HerdrPane) -> Result<Leaving> {
        let ride = self.outbox.ride_if_free(pane).context(QUEUED)?;
        let looked = self.look(transcripts, pane);
        // The agent says only that something does.
        if looked.as_ref().is_err_and(|err| err.downcast_ref() == Some(&BACKGROUND))
            && let Ok(Some(what)) = runs_below(&self.client, pane)
        {
            bail!(TroubleWith(RUNS, what));
        }
        let (now, bot) = looked?;
        if let Some(what) = runs_below(&self.client, &now)? {
            bail!(TroubleWith(RUNS, what));
        }
        let (model, effort) = model_of(transcripts, &now)?;
        let at = chrono::Utc::now().timestamp_millis();
        let written = update_workspace(|file| {
            let twice = file.sessions.iter().any(|s| s.kept().is_some() && s.is_still(&now));
            ensure!(!twice, MOVED_ON);
            Ok(file.put_away(&bot, &now, model.clone(), effort.clone(), at))
        });
        let id = written.context(NOT_WRITTEN)?.2;
        Ok(Leaving { archive: self.clone(), pane: now, id, _ride: ride })
    }
}

impl Leaving {
    /// Has the agent leave, unless something happened meanwhile or there is a reason `why` not that
    /// only the window knows. Then it isn't archived. Blocks on the agent.
    pub fn leave(self, transcripts: &TranscriptStore, why: Option<Trouble>) -> Result<()> {
        let Self { archive, pane, id, _ride } = self;
        let ended = match why {
            Some(why) => Err(why.into()),
            None => archive.look(transcripts, &pane).and_then(|_| archive.client.quit_agent(&pane.address)),
        };
        // Without a word from the core it may have ended, and the record is all there is of it. The
        // next look at what is live sets that right, or this failing.
        if ended.is_err()
            && archive.client.session_at(&pane.address).is_ok()
            && let Err(err) = update_workspace(|file| Ok(file.takes_back(&id, None)))
        {
            log::warn!("{} still counts as archived: {err:#}", pane.address);
        }
        ended
    }
}

/// Has the archived session with this record go on, and gives its new terminal. One at a time, also
/// among programs: two agents would write the same conversation. If it doesn't start it stays
/// archived. It isn't told anything, so that whoever has something for it knows whether it could be.
/// Blocks until it takes input.
pub fn bring_back(client: &HerdrClient, id: &str, parent: &str) -> Result<HerdrPane> {
    let lock = std::fs::File::create(karas_config_dir().join("archive.lock"))?;
    lock.lock()?;
    let file = load_workspace()?.0;
    let record = file.sessions.iter().find(|s| s.id == id).context(NOT_ARCHIVED)?;
    let kept = record.kept().context(NOT_ARCHIVED)?;
    // Someone may have resumed it by hand, or Karas was quit before it wrote down where it is.
    let sessions = client.fetch_snapshot()?;
    let runs = |p: &&HerdrPane| p.session_id == kept.session && p.machine().is_none() && !p.asleep;
    if let Some(pane) = sessions.panes.iter().find(runs) {
        let to = pane.address.clone();
        update_workspace(|file| Ok(file.takes_back(id, Some(&to)))).context(NOT_WRITTEN)?;
        return Ok(pane.clone());
    }
    ensure!(Path::new(&kept.folder).is_dir(), NO_FOLDER);
    let start = AgentStart {
        cwd: kept.folder.clone(),
        agent: record.agent.clone(),
        model: record.model.clone(),
        effort: record.effort.clone(),
        instructions: record.base_prompt.clone(),
        workspace: record.workspace.clone(),
        domain: kept.domain.clone(),
        space: kept.space.clone(),
        name: kept.named.clone(),
        permission_mode: kept.permission_mode.clone(),
        resume: kept.session.clone(),
        // Where a trigger woke a bot, it is the bot itself.
        bot: if record.woken { record.owner.clone() } else { String::new() },
        parent: parent.to_string(),
        ..Default::default()
    };
    let pane = client.run_agent(&start)?;
    if let Err(why) = client.wait_until_up(&pane.address) {
        // A second one on the same conversation could be started otherwise.
        let _ = client.kill_terminal(&pane.address);
        return Err(why);
    }
    let written = update_workspace(|file| Ok(file.takes_back(id, Some(&pane.address))));
    if let Err(err) = written {
        log::error!("{} runs again in {}, which isn't written down: {err:#}", record.title, pane.address);
    }
    Ok(pane)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bots::topic::Member;
    use crate::bots::workspace::KarasBot;

    fn worker(address: &str) -> HerdrPane {
        HerdrPane {
            id: format!("hc:{address}"),
            address: address.into(),
            agent: "omp".into(),
            session_id: format!("session-{address}"),
            cwd: "/work".into(),
            title: "Fix the roof".into(),
            status: "done".into(),
            started_by: vec!["home".into()],
            turns: 3,
            created_ms: 10,
            last_active_ms: 20,
            ..Default::default()
        }
    }

    fn bot() -> KarasWorkspaceFile {
        KarasWorkspaceFile {
            bots: vec![KarasBot { id: "ann".into(), ..Default::default() }],
            sessions: vec![KarasProfileSession::of_bot("ann", "", true, "home")],
            ..Default::default()
        }
    }

    #[test]
    fn a_session_stays_for_each_reason_there_is() {
        let home = HerdrPane { started_by: vec![], ..worker("home") };
        let why = |change: &dyn Fn(&mut HerdrPane, &mut Vec<HerdrPane>, &mut KarasWorkspaceFile, &mut Topic)| {
            let (mut pane, mut others, mut file) = (worker("t1"), vec![home.clone()], bot());
            let mut topic = Topic::default();
            topic.id = "topic".into();
            change(&mut pane, &mut others, &mut file, &mut topic);
            others.push(pane.clone());
            stays(&pane, &HerdrSnapshot { panes: others, ..Default::default() }, &file, &[topic])
        };
        assert_eq!(why(&|_, _, _, _| {}), None);
        // The bot itself, one nobody of this Karas knows, and one the user took from the bot.
        assert_eq!(why(&|p, others, _, _| (p.address, p.id) = { others.clear(); ("home".into(), "hc:home".into()) }), Some(NO_WORKER));
        assert_eq!(why(&|p, _, _, _| p.started_by = vec!["other".into()]), Some(NO_WORKER));
        assert_eq!(why(&|_, _, file, _| file.assign_session("t1", "", "omp", None)), Some(NO_WORKER));
        let woken = |_: &mut HerdrPane, _: &mut Vec<HerdrPane>, file: &mut KarasWorkspaceFile, _: &mut Topic| {
            let record = KarasProfileSession::of_bot("ann", "", false, "t1");
            file.sessions.push(KarasProfileSession { woken: true, ..record });
        };
        assert_eq!(why(&woken), None);
        assert_eq!(why(&|p, _, _, _| (p.address, p.id) = ("box/t1".into(), "hc:box/t1".into())), Some(FAR));
        assert_eq!(why(&|p, _, _, _| p.status = "working".into()), Some(WORKS));
        assert_eq!(why(&|p, _, _, _| p.blocked_kind = "approval".into()), Some(ASKS));
        assert_eq!(why(&|p, _, _, _| p.error = "no credit".into()), Some(ASKS));
        assert_eq!(why(&|p, _, _, _| p.background = 1), Some(BACKGROUND));
        assert_eq!(why(&|_, others, _, _| others.push(HerdrPane { side_of: "t1".into(), ..worker("t2") })), Some(SIDE_CHAT));
        assert_eq!(why(&|_, others, _, _| others.push(HerdrPane { started_by: vec!["t1".into()], ..worker("t2") })), Some(STARTED));
        assert_eq!(why(&|p, _, _, _| p.topic = "topic".into()), Some(IN_TOPIC));
        assert_eq!(why(&|p, _, _, topic| (p.topic, topic.archived) = ("topic".into(), true)), None);
        let member = |_: &mut HerdrPane, _: &mut Vec<HerdrPane>, _: &mut KarasWorkspaceFile, topic: &mut Topic| {
            topic.members.push(Member::new("Fixer", "", "omp"));
            topic.members[0].address = "t1".into();
        };
        assert_eq!(why(&member), Some(IN_TOPIC));
        assert_eq!(why(&|p, _, _, _| p.agent = "grok".into()), Some(NO_RESUME));
        assert_eq!(why(&|p, _, _, _| p.session_id.clear()), Some(NO_SESSION));
    }

    #[test]
    fn a_clock_that_jumped_makes_nothing_quiet() {
        const HOUR: i64 = 3_600_000;
        let pane = worker("t1");
        assert!(!is_quiet(&pane, 24, 20 + 24 * HOUR - 1) && is_quiet(&pane, 24, 20 + 24 * HOUR));
        assert!(!is_quiet(&pane, 24, -5 * HOUR));

        let start = Instant::now();
        let after = |mins: u64| start + Duration::from_secs(mins * 60);
        let mut steady = Steady::default();
        assert!(!steady.is_steady(start, 0) && !steady.is_steady(after(9), 9 * 60_000));
        assert!(steady.is_steady(after(10), 10 * 60_000));
        // The computer slept for eight hours, which only the wall clock shows.
        assert!(!steady.is_steady(after(11), 11 * 60_000 + 8 * HOUR));
        assert!(!steady.is_steady(after(20), 20 * 60_000 + 8 * HOUR));
        assert!(steady.is_steady(after(21), 21 * 60_000 + 8 * HOUR));
        assert!(!steady.is_steady(after(22), 22 * 60_000));
    }

    #[test]
    fn what_an_agent_left_running_is_told_from_its_helpers() {
        let ps = |rows: &str| {
            format!("    1     0 9-00:00:00   0.1 /sbin/launchd\n  100     1    10:00:00   2.0 omp\n{rows}")
        };
        let left = |rows: &str| left_running(&ps(rows), 100, &[]).unwrap();
        assert_eq!(left(""), None);
        assert_eq!(left("  101   100    09:59:58   0.0 node some-helper.js\n"), None);
        // Its task may be the first thing an agent gets.
        assert_eq!(left("  101   100    09:59:50   0.0 npm run dev\n").unwrap(), "npm run dev");
        assert_eq!(left("  101   100  05:00   0.0 npx chrome-mcp\n  102   101  05:00   0.0 node server.js\n"), None);
        assert_eq!(left("  101   100       05:00   0.0 python -m http.server\n").unwrap(), "python -m http.server");
        assert!(left("  101   100    09:59:59   0.0 bun __omp_worker_subagent x\n").is_some());
        assert_eq!(left("  101     1       05:00   0.0 python -m http.server\n"), None);
        // An agent that is a program below the one in front.
        let codex = "  101   100    10:00:00   0.0 /opt/codex/bin/codex -c mcp_servers.x.command=x\n";
        assert_eq!(left(codex), None);
        assert_eq!(left(&format!("{codex}  102   101       05:00   0.0 npm run dev\n")).unwrap(), "npm run dev");
        assert_eq!(left("  101   100       05:00   0.0 codex exec Paint\n").unwrap(), "codex exec Paint");
        // Without the agent in it, or anything at all, nothing is known.
        for (rows, pid) in [(ps("  101   100       05:00   0.0 npm run dev\n"), 999), (String::new(), 100)] {
            assert_eq!(left_running(&rows, pid, &[]).unwrap_err().to_string(), UNKNOWN.to_string());
        }
    }

    #[test]
    fn what_omp_keeps_is_at_rest_until_it_computes_or_runs_something() {
        // As `ps` has them.
        const PYTHON: &str = "/opt/homebrew/Cellar/python@3.14/3.14.7/Frameworks/Python.framework/Versions/3.14/Resources/Python.app/Contents/MacOS/Python -u /var/folders/8z/7p/T/omp-python-runner-501/runner-k5si5vr1erna.py";
        const SCRIPT: &str = "/opt/homebrew/Cellar/omp/19.8.16/bin/omp __omp_worker_js_eval_process";
        let left = |cpu: &str, command: &str, below: &str| {
            let rows = format!(" 100 1 10:00:00 2.0 omp\n 101 100 05:00 {cpu} {command}\n{below}");
            left_running(&rows, 100, &[]).unwrap()
        };
        for (command, language) in [(PYTHON, "Python"), (SCRIPT, "JavaScript")] {
            assert_eq!(left("0.1", command, ""), None, "{command}");
            assert_eq!(left("99,8", command, "").unwrap(), language);
            let below = " 102 101 04:00 0.0 bun /Users/ann/work/server.ts --port 5173\n";
            assert_eq!(left("0.0", command, below).unwrap(), "bun server.ts --port 5173");
        }
        let servers = [
            "omp: idle interpreter",
            "/opt/bin/clangd --background-index",
            "node /opt/lib/bin/pyright-langserver --stdio",
            "node /opt/lib/bin/tsc --lsp --stdio",
            "tlapm_lsp --stdio",
            "/opt/bin/terraform-ls serve",
            "/opt/bin/ruff server",
            "java -jar /opt/jdtls/org.eclipse.jdt.ls.core.jar",
        ];
        for server in servers {
            assert_eq!(left("30.0", server, ""), None, "{server}");
        }
        // These only look like one.
        for work in ["ls -R", "python tools.py nil", "ruff check", "omp __omp_worker_shell_process --source x -- ./watch"] {
            assert!(left("0.0", work, "").is_some(), "{work}");
        }
        let long = format!("/bin/sh -c {}", "x".repeat(200));
        assert_eq!(left("0.0", &long, "").unwrap().chars().count(), 61);
    }

    #[test]
    fn what_omp_runs_by_name_for_a_session_is_found_where_it_keeps_track_of_it() {
        let path = std::env::temp_dir().join(format!("karas-services-{}.db", uuid::Uuid::new_v4()));
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            r#"CREATE TABLE units (label TEXT, pid INTEGER, policy TEXT, owner TEXT);
            INSERT INTO units VALUES ('ended', NULL, '{"hold":"leases"}', 's1');
            INSERT INTO units VALUES ('goes on', 7, '{"hold":"persist"}', 's1');
            INSERT INTO units VALUES ('web', 8, '{"hold":"leases","idleMs":0}', 's1');
            INSERT INTO units VALUES ('of another', 9, '{"hold":"leases"}', 's2');"#,
        )
        .unwrap();
        let services = services_of(&path, "s1").unwrap();
        assert_eq!(services, [("web".to_string(), 8)]);
        let ps = " 100 1 10:00 2.0 omp\n";
        assert_eq!(left_running(&format!("{ps} 8 1 05:00 0.0 node x\n"), 100, &services).unwrap().unwrap(), "web");
        assert_eq!(left_running(ps, 100, &services).unwrap(), None);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_record_keeps_who_a_session_is_through_its_terminals() {
        let mut file = bot();
        let pane = HerdrPane { named: "Roof".into(), domain: "house".into(), ..worker("t1") };
        let id = file.put_away("ann", &pane, "fake/large".into(), "high".into(), 100);
        let read: KarasWorkspaceFile =
            serde_json::from_str(&serde_json::to_string(&file).unwrap()).unwrap();
        assert_eq!(read, file);

        // As long as its terminal is there it isn't away, and nothing of it is lost if it stays.
        let live = [worker("home"), pane.clone()];
        assert!(file.archived_of("ann", &live).is_empty());
        let mut stayed = file.clone();
        stayed.keep_those_that_stayed(&live, 100 + 60_000);
        assert_eq!(stayed, file);
        stayed.keep_those_that_stayed(&live, 100 + 180_000);
        assert!(stayed.sessions[1].kept().is_none() && stayed.sessions[1].address == "t1");

        // Another session that got the same terminal later has nothing to do with it.
        let other = HerdrPane { created_ms: 200, started_by: vec![], session_id: "x".into(), ..worker("t1") };
        assert_eq!(file.archived_of("ann", &[other.clone()]).len(), 1);
        assert!(!partition_bot_panes(&file, [&other]).owned_panes.contains("hc:t1"));
        let shown = file.sessions[1].stand_in().unwrap();
        assert_eq!((shown.conversation_title().as_str(), shown.domain.as_str()), ("Roof", "house"));
        assert_ne!(shown.id, pane.id);

        // It is woken: at first only its conversation tells who it is, then the record does.
        let again = HerdrPane { session_id: pane.session_id.clone(), started_by: vec![], ..worker("t9") };
        assert_eq!(partition_bot_panes(&file, [&again]).worker_panes_by_bot["ann"], ["hc:t9"]);
        assert!(file.archived_of("ann", &[again.clone()]).is_empty());
        file.takes_back(&id, Some("t9"));
        let child = HerdrPane { started_by: vec!["t1".into()], ..worker("t10") };
        let part = partition_bot_panes(&file, [&again, &child]);
        assert_eq!(part.worker_panes_by_bot["ann"], ["hc:t9", "hc:t10"]);
        assert_eq!(file.sessions[1].was, ["t1"]);
    }
}
