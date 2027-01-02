//! Has the agent of a session quit where it is, and start again there. All that herdr-core needs for
//! it stays in here: others only put a session to sleep and wake it.
//!
//! Agents run below `keep.sh`, which stays in the terminal when its agent is quit. It tells the core
//! that it is blocked, so that the core refuses what others send there. A terminal that is lost would
//! get a shell from the core, and that would run such messages. So a sleeping one isn't kept: it is
//! over then, and [`HerdrClient::tend_sleepers`] puts another in its place.

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use parking_lot::Mutex;
use serde_json::{Map, Value, json};

use super::{AgentStart, HerdrClient, command_line, detect_pane_agent, label_of};
use crate::system::config::{karas_config_dir, write_file_atomic};
use crate::system::i18n::{Trouble, TroubleWith};

const KEEPER: &str = include_str!("../../hooks/keep.sh");
/// Of a session that sleeps: when something last happened in it, its agent, and that one's own id of
/// the conversation. Nothing else tells once the agent is gone.
const ASLEEP_LABEL: &str = "karas.asleep";
/// The terminal that was lost and that this one stands in for.
const WAS_LABEL: &str = "karas.was";
/// Those that were seen to leave, and to go on in the same terminal.
const AGENTS: [&str; 3] = ["omp", "codex", "opencode"];

const NOT_QUIT: Trouble = Trouble("its agent didn't leave", "它的智能体没有退出");
const NOT_WOKEN: Trouble = Trouble("its agent didn't start again:", "智能体没有重新启动：");
const SILENT: Trouble = Trouble("its agent didn't start again in time", "智能体没能及时重新启动");
const LOST: Trouble = Trouble(
    "its terminal was lost and is being replaced; send it again in a minute",
    "它的终端刚才断开了，正在恢复；请过一分钟再发",
);

fn folder() -> PathBuf {
    karas_config_dir().join("asleep")
}

/// What starts the agent of the terminal again, for the keeper and for us.
fn command_file(dir: &Path, address: &str) -> PathBuf {
    dir.join(address)
}

fn start_file(dir: &Path, address: &str) -> PathBuf {
    dir.join(format!("{address}.json"))
}

/// Its agent isn't started again.
pub(super) fn forget_start(address: &str) {
    forget_files(&folder(), address);
}

fn forget_files(dir: &Path, address: &str) {
    for file in [command_file(dir, address), start_file(dir, address)] {
        let _ = fs::remove_file(file);
    }
}

fn write(path: &Path, text: &str) -> Result<()> {
    let name = path.file_name().and_then(|name| name.to_str()).context("no name")?;
    write_file_atomic(path.parent().context("no folder")?, name, text.as_bytes())?;
    Ok(())
}

/// `argv` below the keeper, if the agent can be quit there. Without the keeper it can't sleep.
pub(super) fn below_keeper(agent: &str, argv: Vec<String>) -> Vec<String> {
    if !AGENTS.contains(&agent) {
        return argv;
    }
    let dir = folder();
    let script = dir.join("keep.sh");
    let written = match fs::read_to_string(&script) {
        Ok(there) if there == KEEPER => Ok(()),
        _ => write(&script, KEEPER),
    };
    if let Err(err) = written {
        log::warn!("{agent} starts without what lets it sleep: {err:#}");
        return argv;
    }
    let [script, dir] = [script, dir].map(|path| path.to_string_lossy().into_owned());
    ["/bin/sh".to_string(), script, dir].into_iter().chain(argv).collect()
}

/// What the terminal was started with, without the keeper. The core forgets it once it puts
/// something else there.
pub(super) fn argv_below(argv: &[Value]) -> &[Value] {
    if is_keeper(argv) { &argv[3..] } else { argv }
}

fn is_keeper(argv: &[Value]) -> bool {
    argv.len() > 3 && argv[1].as_str().is_some_and(|script| script.ends_with("/asleep/keep.sh"))
}

/// The folder the keeper of a terminal looks in. Another Karas, such as Karas Dev, has its own.
fn keeper_folder(terminal: &Map<String, Value>) -> Option<PathBuf> {
    let argv = terminal.get("argv")?.as_array().filter(|argv| is_keeper(argv))?;
    argv[2].as_str().map(PathBuf::from)
}

pub(super) fn can_sleep(terminal: &Map<String, Value>) -> bool {
    keeper_folder(terminal).is_some_and(|dir| dir == folder())
}

/// A session whose agent was quit by Karas.
#[derive(Clone, Copy)]
pub(super) struct Sleeper<'a> {
    pub since: i64,
    pub agent: &'a str,
    pub session: &'a str,
    /// Its terminal is over, though nobody ended it.
    pub lost: bool,
}

pub(super) fn sleeper(terminal: &Map<String, Value>) -> Option<Sleeper<'_>> {
    let mut told = label_of(terminal, ASLEEP_LABEL).split_whitespace();
    let (since, agent, session) = (told.next()?.parse().ok()?, told.next()?, told.next()?);
    let status = terminal.get("status").unwrap_or(&Value::Null);
    let rests = status["app"] == "karas" && status["state"] == "blocked";
    let live = terminal.get("state").and_then(Value::as_str).is_none_or(|state| state == "live");
    // With a code it left by itself, woken by Enter.
    let ended = terminal.get("reason").is_some_and(|reason| reason == "killed")
        || terminal.get("exit_code").is_some_and(Value::is_i64);
    (if live { rests } else { !ended }).then_some(Sleeper { since, agent, session, lost: !live })
}

pub(super) fn sleeps(terminal: &Value) -> bool {
    terminal.as_object().and_then(sleeper).is_some()
}

/// A session that is about to sleep. Nothing has happened to its agent yet.
#[must_use]
pub(crate) struct Falling {
    client: HerdrClient,
    address: String,
    command: String,
    memory: u64,
}

impl Falling {
    /// Has the agent quit. Gives how much memory that freed. If it doesn't leave, or something has
    /// it work again, the session is as before. Blocks on the agent.
    pub fn quit(self) -> Result<u64> {
        let quit = write(&command_file(&folder(), &self.address), &self.command)
            .and_then(|()| self.client.press_to_quit(&self.address, sleeps))
            .and_then(|has_left| has_left.then_some(self.memory).context(NOT_QUIT));
        if quit.is_err() {
            self.stay();
        }
        quit
    }

    pub fn stay(&self) {
        self.client.forget_sleep(&folder(), &self.address);
    }
}

impl HerdrClient {
    fn keep(&self, address: &str, keeps: bool) -> Result<()> {
        let params = json!({ "terminal": address, "keep": keeps });
        let record = self.call("terminal.keep", params, Duration::from_secs(5))?;
        ensure!(record["keep"] == keeps, "the core doesn't say whether it keeps {address}");
        Ok(())
    }

    fn record(&self, address: &str) -> Result<Value> {
        self.call("terminal.get", json!({ "terminal": address }), Duration::from_secs(5))
    }

    /// Gets the session at `address` ready to sleep. `start` is what starts its agent again, and
    /// `since` when something last happened in it.
    pub(crate) fn prepare_sleep(&self, address: &str, start: &AgentStart, since: i64) -> Result<Falling> {
        let command = command_line(&self.command_of(start)?);
        write(&start_file(&folder(), address), &serde_json::to_string(start)?)?;
        let ready = || -> Result<u64> {
            self.keep(address, false)?;
            self.set_label(address, ASLEEP_LABEL, &format!("{since} {} {}", start.agent, start.resume))?;
            let record = self.record(address)?;
            self.hush_parent(address, &record);
            Ok(record["foreground"]["pid"].as_i64().map_or(0, memory_below))
        };
        match ready() {
            Ok(memory) => Ok(Falling { client: self.clone(), address: address.to_string(), command, memory }),
            Err(err) => {
                self.forget_sleep(&folder(), address);
                Err(err)
            }
        }
    }

    /// The core tells the session that started this one when it is blocked, which would wake a bot
    /// for nothing. It doesn't tell one that waits for it.
    fn hush_parent(&self, address: &str, record: &Value) {
        let Some(parent) = record["parent"].as_str().map(str::to_string) else { return };
        const LIMIT_SECS: u64 = 30;
        let params = json!({
            "terminal": address, "caller": parent, "timeout": LIMIT_SECS,
            // Nothing prints this. Without it an idle one isn't waited for.
            "output": "\u{1}karas\u{1}",
        });
        let Ok(line) = self.connect() else { return };
        std::thread::spawn(move || {
            let _ = Self::call_on(line, "terminal.wait", params, Duration::from_secs(LIMIT_SECS + 5));
        });
        // Until the core waits.
        std::thread::sleep(Duration::from_millis(300));
    }

    /// It is awake, or stays so.
    fn forget_sleep(&self, dir: &Path, address: &str) {
        forget_files(dir, address);
        let kept = self.keep(address, true).and_then(|()| self.set_label(address, ASLEEP_LABEL, ""));
        if let Err(err) = kept {
            log::warn!("{address} would be over if the core lost it: {err:#}");
        }
    }

    /// Starts the agent of a session that sleeps again, where it is. Blocks until it is there; it
    /// may not take input yet. If it doesn't start, the session goes on sleeping.
    pub(super) fn rouse(&self, address: &str) -> Result<()> {
        const LIMIT: Duration = Duration::from_secs(40);
        let record = self.record(address)?;
        let Some(terminal) = record.as_object() else { return Ok(()) };
        let Some(sleeper) = sleeper(terminal) else { return Ok(()) };
        ensure!(!sleeper.lost, LOST);
        let dir = keeper_folder(terminal).unwrap_or_else(folder);
        let began = Instant::now();
        let command = command_file(&dir, address);
        // As it would be started now. What was written when it fell asleep does as well.
        let start = fs::read_to_string(start_file(&dir, address)).ok();
        let start = start.and_then(|text| serde_json::from_str::<AgentStart>(&text).ok());
        match start.as_ref().map(|start| self.command_of(start)) {
            Some(Ok(argv)) => write(&command, &command_line(&argv))?,
            Some(Err(err)) => log::warn!("{address} wakes as it was: {err:#}"),
            None => ensure!(command.exists(), "what starts it again is gone: {}", command.display()),
        }
        // The keeper takes the file away, and puts it back if the agent doesn't start.
        let stamp = || fs::metadata(&command).ok().map(|file| (file.ino(), file.mtime_nsec()));
        let ours = stamp();
        self.send_keys(address, &["enter"])?;
        while began.elapsed() < LIMIT {
            std::thread::sleep(Duration::from_millis(100));
            let now = stamp();
            if now == ours {
                continue;
            }
            let record = self.record(address)?;
            let terminal = record.as_object().context("no terminal")?;
            if now.is_some() && sleeps(&record) {
                let screen = self.read_screen(address, 40).unwrap_or_default();
                let last = screen.lines().map(str::trim).rfind(|line| !line.is_empty());
                // A shell says first where in the keeper that was.
                let last = last.map(|line| match line.split_once("keep.sh: line ") {
                    Some((_, said)) => said.split_once(": ").map_or(line, |(_, said)| said),
                    None => line,
                });
                bail!(TroubleWith(NOT_WOKEN, last.unwrap_or("?").to_string()));
            }
            let front = terminal.get("foreground").and_then(Value::as_object);
            // Going by that alone: the terminal was started with an agent, too.
            if now.is_none() && front.is_some_and(|_| !detect_pane_agent(&Map::new(), front).is_empty()) {
                self.forget_sleep(&dir, address);
                log::info!("{address} is awake after {} ms", began.elapsed().as_millis());
                return Ok(());
            }
        }
        bail!(SILENT)
    }

    /// Sets right what happened to sleeping sessions without us: one that was woken with Enter is
    /// kept again, and one whose terminal was lost gets another. Gives the old and the new address of
    /// those; the old one stays until [`Self::remove_lost`]. Blocks on the core.
    pub fn tend_sleepers(&self) -> Result<Vec<(String, String)>> {
        /// Since when each is seen awake that should sleep. It may only just be falling asleep or
        /// waking, and the keeper takes one back whose agent ends in its first 30 seconds.
        static AWAKE: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
        const FOR_GOOD: Duration = Duration::from_secs(31);
        // For as long as this takes, or two would replace the same one.
        let mut awake = AWAKE.lock();
        let before = awake.take().unwrap_or_default();
        let now = awake.insert(HashMap::new());
        let list = self.call("terminal.list", json!({ "all": true }), Duration::from_secs(5))?;
        let mut moved = Vec::new();
        let terminals = || list["terminals"].as_array().into_iter().flatten().filter_map(Value::as_object);
        let address_of = |terminal| -> &str { Map::get(terminal, "address").and_then(Value::as_str).unwrap_or_default() };
        for terminal in terminals() {
            let address = address_of(terminal);
            let is_ours = keeper_folder(terminal).is_none_or(|dir| dir == folder());
            if address.contains('/') || !is_ours || label_of(terminal, ASLEEP_LABEL).is_empty() {
                continue;
            }
            let live = terminal.get("state").and_then(Value::as_str).is_none_or(|state| state == "live");
            match sleeper(terminal) {
                None if live => {
                    let since = before.get(address).copied().unwrap_or_else(Instant::now);
                    if since.elapsed() < FOR_GOOD {
                        now.insert(address.to_string(), since);
                    } else {
                        self.forget_sleep(&folder(), address);
                    }
                }
                Some(sleeper) if sleeper.lost => {
                    // Karas may have been quit before the old one was gone.
                    let stands_in = terminals().find(|t| label_of(t, WAS_LABEL) == address);
                    let new = match stands_in {
                        Some(new) => Ok(address_of(new).to_string()),
                        None => self.replace_lost(address, terminal),
                    };
                    match new {
                        Ok(new) => moved.push((address.to_string(), new)),
                        Err(err) => log::warn!("{address} was lost while it slept: {err:#}"),
                    }
                }
                _ => {}
            }
        }
        Ok(moved)
    }

    fn replace_lost(&self, address: &str, terminal: &Map<String, Value>) -> Result<String> {
        let dir = folder();
        let start: AgentStart = serde_json::from_str(&fs::read_to_string(start_file(&dir, address))?)?;
        let argv = below_keeper(&start.agent, vec!["--asleep".to_string()]);
        ensure!(argv.len() > 1, "there is nothing it could sleep below");
        let mut labels = terminal.get("labels").cloned().unwrap_or_default();
        labels[WAS_LABEL] = json!(address);
        let params = json!({ "argv": argv, "labels": labels, "cwd": start.cwd, "keep": false });
        let new = self.call("terminal.run", params, Duration::from_secs(20))?;
        let new = new["address"].as_str().context("the core gave no address")?.to_string();
        write(&start_file(&dir, &new), &serde_json::to_string(&start)?)?;
        write(&command_file(&dir, &new), &command_line(&self.command_of(&start)?))?;
        log::info!("{address} was lost while it slept, and sleeps on in {new}");
        Ok(new)
    }

    /// Takes the terminal at `address` off the list, once nothing here goes by it anymore.
    pub fn remove_lost(&self, address: &str) -> Result<()> {
        self.call("terminal.rm", json!({ "terminal": address }), Duration::from_secs(5))?;
        forget_start(address);
        Ok(())
    }
}

/// What the process `pid` and all below it have in memory, also what was swapped out. Zero where
/// that can't be told.
fn memory_below(pid: i64) -> u64 {
    let Ok(ps) = std::process::Command::new("/bin/ps").args(["-axo", "pid=,ppid="]).output() else { return 0 };
    let ps = String::from_utf8_lossy(&ps.stdout);
    let rows: Vec<(i64, i64)> = ps
        .lines()
        .filter_map(|line| {
            let (pid, parent) = line.trim().split_once(char::is_whitespace)?;
            Some((pid.parse().ok()?, parent.trim().parse().ok()?))
        })
        .collect();
    let (mut all, mut at) = (vec![pid], 0);
    while let Some(&parent) = all.get(at) {
        all.extend(rows.iter().filter(|row| row.1 == parent).map(|row| row.0));
        at += 1;
    }
    all.into_iter().map(footprint).sum()
}

#[cfg(target_os = "macos")]
fn footprint(pid: i64) -> u64 {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v2>::zeroed();
    // SAFETY: the kernel writes what that version has, which `info` has room for.
    let got = unsafe {
        libc::proc_pid_rusage(pid as libc::c_int, libc::RUSAGE_INFO_V2, info.as_mut_ptr().cast())
    };
    // SAFETY: zeroes are a value of it, too.
    if got == 0 { unsafe { info.assume_init() }.ri_phys_footprint } else { 0 }
}

#[cfg(not(target_os = "macos"))]
fn footprint(_: i64) -> u64 {
    0
}
