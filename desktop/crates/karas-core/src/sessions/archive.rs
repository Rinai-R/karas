//! Workers that are put away: their agent is quit, and what starts it again stays in
//! `workspace.json`. That is written before anything ends, and goes only once the agent runs again.

use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::bots::topic::{Topic, Topics};
use crate::bots::workspace::{
    KarasProfileSession, KarasWorkspaceFile, load_workspace, partition_bot_panes, update_workspace,
};
use crate::herdr::{AgentStart, HerdrClient, HerdrPane, HerdrSnapshot, can_resume, seconds_of};
use crate::sessions::outbox::{Outbox, Ride};
use crate::system::config::karas_config_dir;
use crate::system::i18n::Trouble;
use crate::transcript::{TranscriptLoad, TranscriptStore, find_transcript_for_pane};

const NO_WORKER: Trouble = Trouble("only a worker of a bot can be archived", "只有机器人下面的会话可以归档");
const FAR: Trouble = Trouble("a session on another machine can't be archived", "其他机器上的会话不能归档");
const WORKS: Trouble = Trouble("it is working", "它正在工作");
const ASKS: Trouble = Trouble("it needs you", "它在等你处理");
const BACKGROUND: Trouble =
    Trouble("something it started still runs in the background", "它启动的东西还在后台运行");
const UNKNOWN: Trouble = Trouble("what runs in it can't be told", "无法确认它还在运行什么");
const SIDE_CHAT: Trouble = Trouble("a side chat is open beside it", "它旁边还开着侧聊");
const STARTED: Trouble = Trouble("a session it started is still open", "它启动的会话还开着");
const IN_TOPIC: Trouble = Trouble("it is in an open topic", "它还在一个没有结束的话题里");
const NO_RESUME: Trouble = Trouble("its agent can't be started again later", "它的智能体之后无法恢复");
const NO_SESSION: Trouble =
    Trouble("its conversation can't be found, so it couldn't go on later", "找不到它的对话记录，之后无法继续");
pub const QUEUED: Trouble = Trouble("a message for it is waiting or on its way", "还有发给它的消息在排队或发送中");
const MOVED_ON: Trouble = Trouble("something has just happened in it", "它刚刚有了新动静");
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
    // Where a trigger woke a bot, it is the bot itself.
    if !works_for_bot || file.bot_itself_at(&pane.address).is_some() || !pane.side_of.is_empty() {
        return Some(NO_WORKER);
    }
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
    // One started without Karas ends with it.
    if sessions.panes.iter().any(|p| p.started_by.first() == Some(&pane.address)) {
        return Some(STARTED);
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
/// those start.
static HELPER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\bmcp\b|mcp[-_]server|[-_]mcp\b|language[-_]server|\blsp\b|rust-analyzer|gopls|caffeinate|statusline|code-mode-host|cua_node|fsmonitor--daemon",
    )
    .expect("valid pattern")
});

/// The agent keeps these, too, but what they start is work.
fn is_worker(command: &str) -> bool {
    command.contains("ipykernel") || command.contains("__omp_worker_")
}

/// Whether this is an agent itself. Codex from npm, for one, runs below a `node`, and what it starts
/// is work.
fn is_agent(command: &str) -> bool {
    let program = command.split_whitespace().next().unwrap_or_default();
    can_resume(program.rsplit('/').next().unwrap_or_default())
}

/// What runs below the agent `pid` that isn't a helper of its, going by what
/// `ps -axo pid=,ppid=,etime=,command=` printed. Helpers start with the agent, or are known. Fails
/// if the agent isn't there: that says nothing about what runs.
fn left_running(ps: &str, pid: i64) -> Result<Option<&str>> {
    // No model answers this soon, so it isn't something it was asked for.
    const WITH_IT_SECS: u64 = 3;
    let rows: Vec<(i64, i64, u64, &str)> = ps
        .lines()
        .filter_map(|line| {
            let (pid, rest) = line.trim_start().split_once(char::is_whitespace)?;
            let (parent, rest) = rest.trim_start().split_once(char::is_whitespace)?;
            let (age, command) = rest.trim_start().split_once(char::is_whitespace)?;
            Some((pid.parse().ok()?, parent.parse().ok()?, seconds_of(age)?, command.trim_start()))
        })
        .collect();
    let agent = rows.iter().find(|row| row.0 == pid).context(UNKNOWN)?;
    let mut below = vec![pid];
    while let Some(parent) = below.pop() {
        for (pid, _, age, command) in rows.iter().filter(|row| row.1 == parent) {
            if command.contains("__omp_worker_subagent") {
                return Ok(Some(command));
            }
            let with_it = age + WITH_IT_SECS >= agent.2;
            if is_worker(command) || with_it && is_agent(command) {
                below.push(*pid);
            } else if !with_it && !HELPER.is_match(command) {
                return Ok(Some(command));
            }
        }
    }
    Ok(None)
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
        let (now, bot) = self.look(transcripts, pane)?;
        if let Some(command) = self.runs_below(&now)? {
            log::info!("{} isn't archived, it runs {command}", now.address);
            bail!(BACKGROUND);
        }
        ensure!(find_transcript_for_pane(&now).is_some(), NO_SESSION);
        let read = transcripts.load(&now, 1, None, &|_, _| bail!(FAR));
        let TranscriptLoad::Loaded(read) = read else { bail!(NO_SESSION) };
        let settings = read.settings;
        let effort =
            if settings.effort_mode.is_empty() { settings.effort } else { settings.effort_mode };
        let at = chrono::Utc::now().timestamp_millis();
        let written = update_workspace(|file| {
            let twice = file.sessions.iter().any(|s| s.kept().is_some() && s.is_still(&now));
            ensure!(!twice, MOVED_ON);
            Ok(file.put_away(&bot, &now, settings.model.clone(), effort.clone(), at))
        });
        let id = written.context(NOT_WRITTEN)?.2;
        Ok(Leaving { archive: self.clone(), pane: now, id, _ride: ride })
    }

    fn runs_below(&self, pane: &HerdrPane) -> Result<Option<String>> {
        let pid = self.client.agent_pid(&pane.address)?.context(UNKNOWN)?;
        let ps = std::process::Command::new("/bin/ps")
            .args(["-axo", "pid=,ppid=,etime=,command="])
            .output()
            .context(UNKNOWN)?;
        Ok(left_running(&String::from_utf8_lossy(&ps.stdout), pid)?.map(str::to_string))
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
        assert_eq!(why(&woken), Some(NO_WORKER));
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
        let ps = |rows: &str| format!("    1     0 9-00:00:00 /sbin/launchd\n  100     1    10:00:00 omp\n{rows}");
        let left = |rows: &str| left_running(&ps(rows), 100).unwrap().map(str::to_string);
        assert_eq!(left(""), None);
        assert_eq!(left("  101   100    09:59:58 node some-helper.js\n"), None);
        // Its task may be the first thing an agent gets.
        assert_eq!(left("  101   100    09:59:50 npm run dev\n").unwrap(), "npm run dev");
        assert_eq!(left("  101   100       05:00 npx chrome-mcp\n  102   101       05:00 node server.js\n"), None);
        assert_eq!(left("  101   100       05:00 bun __omp_worker_eval\n"), None);
        assert_eq!(left("  101   100       05:00 python -m http.server\n").unwrap(), "python -m http.server");
        let kernel = "  101   100       05:00 bun __omp_worker_eval\n  102   101       04:00 sleep 9000\n";
        assert_eq!(left(kernel).unwrap(), "sleep 9000");
        assert!(left("  101   100    09:59:59 bun __omp_worker_subagent x\n").is_some());
        assert_eq!(left("  101     1       05:00 python -m http.server\n"), None);
        // An agent that is a program below the one in front.
        let codex = "  101   100    10:00:00 /opt/codex/bin/codex -c mcp_servers.x.command=x\n";
        assert_eq!(left(codex), None);
        assert_eq!(left(&format!("{codex}  102   101       05:00 npm run dev\n")).unwrap(), "npm run dev");
        assert_eq!(left("  101   100       05:00 codex exec Paint\n").unwrap(), "codex exec Paint");
        // Without the agent in it, or anything at all, nothing is known.
        for (rows, pid) in [(ps("  101   100       05:00 npm run dev\n"), 999), (String::new(), 100)] {
            assert_eq!(left_running(&rows, pid).unwrap_err().to_string(), UNKNOWN.to_string());
        }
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
