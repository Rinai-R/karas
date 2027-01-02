use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::agents::hooks;
use crate::agents::skills::{agent_note, bot_note};
use crate::bots::triggers::plain_title;
use crate::bots::workspace::load_workspace;
use crate::cli::workspace_cli::own_command;
use crate::herdr::core_setup::CoreFit;
use crate::sessions::asks::{ASKS, is_silent, title_asks};
use crate::sessions::open_session;
use crate::system::config::load_config;
use crate::system::i18n::Trouble;
use crate::work::Off;

pub mod computer;
pub mod core_setup;
pub mod far;
pub mod live;
pub mod machines;
pub mod watch;

/// Framed binary stream frame types spoken by `herdr-core`.
pub const FRAME_DATA: u8 = 0;
pub const FRAME_CREDIT: u8 = 1;
pub const FRAME_CLOSE: u8 = 2;
pub const FRAME_RESIZE: u8 = 3;
pub const FRAME_FOCUS: u8 = 4;
/// Replies the terminal emulator makes by itself (cursor reports, device attributes). Sent as
/// `FRAME_DATA` the core takes them for typing and hands this viewer the terminal's size.
pub const FRAME_AUTOMATIC_INPUT: u8 = 6;
pub const FRAME_HEADER_LEN: usize = 9;

const MAX_RPC_LINE_BYTES: usize = 64 * 1024 * 1024;
pub const KNOWN_AGENT_CLIS: &[&str] =
    &["omp", "claude", "codex", "pi", "opencode", "agy", "grok"];

static NEXT_RPC_ID: AtomicU64 = AtomicU64::new(1);

/// One binary frame off `herdr-core`'s framed stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreFrame {
    pub channel: u32,
    pub frame_type: u8,
    pub payload: Vec<u8>,
}

/// Encodes a single 9-byte LE header `[channel: u32, type: u8, len: u32]` + payload.
pub fn encode_frame(channel: u32, frame_type: u8, payload: &[u8]) -> Vec<u8> {
    let payload_len = u32::try_from(payload.len()).unwrap_or(u32::MAX);
    let actual_len = payload_len as usize;
    let mut out = Vec::with_capacity(FRAME_HEADER_LEN + actual_len);
    out.extend_from_slice(&channel.to_le_bytes());
    out.push(frame_type);
    out.extend_from_slice(&payload_len.to_le_bytes());
    out.extend_from_slice(&payload[..actual_len]);
    out
}

/// Decodes as many complete frames as available from the front of `buf`.
/// Returns `(frames, bytes_consumed)`.
pub fn decode_frames(buf: &[u8]) -> (Vec<CoreFrame>, usize) {
    let mut frames = Vec::new();
    let mut at = 0usize;
    while buf.len().saturating_sub(at) >= FRAME_HEADER_LEN {
        let channel = u32::from_le_bytes([buf[at], buf[at + 1], buf[at + 2], buf[at + 3]]);
        let frame_type = buf[at + 4];
        let payload_len =
            u32::from_le_bytes([buf[at + 5], buf[at + 6], buf[at + 7], buf[at + 8]]) as usize;
        let remaining = buf.len() - at - FRAME_HEADER_LEN;
        if payload_len > remaining {
            break;
        }
        let start = at + FRAME_HEADER_LEN;
        let end = start + payload_len;
        frames.push(CoreFrame {
            channel,
            frame_type,
            payload: buf[start..end].to_vec(),
        });
        at = end;
    }
    (frames, at)
}

/// Where the core of this session listens: `HC_SESSION`'s, or the default one.
pub fn session_socket() -> Option<PathBuf> {
    let set = |name: &str| {
        std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
    };
    let home = dirs::home_dir();
    let state = match set("XDG_STATE_HOME") {
        Some(dir) => expand_tilde(&dir, home.as_deref()),
        None => home?.join(".local/state"),
    };
    let session = set("HC_SESSION").unwrap_or_else(|| "default".to_string());
    Some(state.join("herdr-core").join(&session).join(format!("{session}.sock")))
}

/// Discovers the active `herdr-core` Unix domain socket path.
///
/// Candidate order:
/// 1. `$HC_TERMINAL_SOCKET`
/// 2. [`session_socket`]
/// 3. `~/.config/herdr/herdr.sock`
pub fn discover_socket() -> Option<PathBuf> {
    let home = dirs::home_dir();
    let given = std::env::var("HC_TERMINAL_SOCKET").ok();
    let given = given.as_deref().map(str::trim).filter(|s| !s.is_empty());
    [
        given.map(|s| expand_tilde(s, home.as_deref())),
        session_socket(),
        home.as_ref().map(|h| h.join(".config/herdr/herdr.sock")),
    ]
    .into_iter()
    .flatten()
    .find(|p| std::fs::symlink_metadata(p).is_ok())
}

/// Terminal label naming the session a side chat was opened beside.
const SIDE_OF_LABEL: &str = "karas.side_of";
/// Terminal label with the name the user gave a session.
const TITLE_LABEL: &str = "karas.title";
/// Terminal label naming the workspace a session was put in.
const WORKSPACE_LABEL: &str = "karas.workspace";
/// Terminal label naming the topic a session is a member's in.
const TOPIC_LABEL: &str = "karas.topic";
/// Terminal label naming the domain a session looks after for its bot.
const DOMAIN_LABEL: &str = "karas.domain";
/// Terminal label with the id of the job a session was started for.
const JOB_LABEL: &str = "karas.job";
/// Terminal label naming the space Herdr shows a terminal in. It shows none without.
const SPACE_LABEL: &str = "herdr.space";
/// Terminal label with the last turn a person looked at. Herdr's own apps share it.
const SEEN_LABEL: &str = "herdr.seen";

/// As much of what a session was asked first is enough to know its conversation by.
const ASKED: usize = 200;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HerdrPane {
    pub id: String,
    pub address: String,
    pub workspace_id: String,
    pub workspace_label: String,
    /// The workspace it was put in, empty if it is where its folder puts it.
    pub workspace_tag: String,
    pub tab_id: String,
    pub cwd: String,
    pub agent: String,
    pub session_agent: String,
    pub session_id: String,
    pub title: String,
    pub turn_title: String,
    pub label: String,
    /// What the user calls it, empty if they gave it no name.
    pub named: String,
    pub status: String,
    pub blocked_kind: String,
    pub permission_mode: String,
    /// Its agent was quit. The shell it was started from is all that runs.
    pub asleep: bool,
    pub last_active_ms: i64,
    /// When the terminal was started.
    pub created_ms: i64,
    /// How often its agent has finished working.
    pub turns: u64,
    pub cols: u16,
    pub rows: u16,
    /// Address of the terminal this is a side chat of, empty for an ordinary session.
    pub side_of: String,
    /// The topic it is a member's session in, empty for an ordinary session.
    pub topic: String,
    /// The domain it was given, empty if it only has the one its folder tells.
    pub domain: String,
    /// The terminals it was started from: its parent, the parent of that, and so on.
    pub started_by: Vec<String>,
    /// The space Herdr shows it in, empty if it doesn't.
    pub space: String,
    /// Why the last turn failed, or how the program ended, empty if neither. Not from the core's
    /// status, which calls such a session done.
    pub error: String,
    /// The start of what its agent said last, once it has stopped. Empty if that isn't known.
    pub say: String,
    /// The last turn a person looked at, on any client. `None` if nobody keeps track of it.
    pub seen: Option<u64>,
    /// What its agent left running when it stopped, and is woken by.
    pub background: usize,
    /// Its program ended by itself, and not well. Nothing runs in it anymore.
    pub ended: Option<Ended>,
    /// It only stands in for the archived session with this record. There is no terminal.
    pub away: String,
    /// The process of its agent, 0 if that isn't known.
    #[serde(skip)]
    pub pid: i64,
    /// How the first thing it was told when it was started begins, empty if it was told nothing.
    #[serde(skip)]
    pub asked: String,
    /// It was started to go on with an earlier conversation, by an agent that may never say which.
    pub picks_up: bool,
    /// It is on another computer and worked with through the Karas there, which tells what is said in
    /// it. This core knows nothing of it, and its terminal can't be shown here.
    pub far: bool,
    /// The job it was started for on another computer, empty if it wasn't.
    pub job: String,
    /// Its computer can't be reached. Everything else is as it was then.
    pub cut_off: Option<Off>,
}

/// How a session's program ended.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    pub code: Option<i64>,
    pub signal: Option<i64>,
    /// The core's word for it, such as `exited` or `server_stop`.
    pub reason: String,
    /// The last lines on its screen.
    pub last: String,
}

impl HerdrPane {
    /// The machine it runs on, as this core calls it, unless that is this one.
    pub fn machine(&self) -> Option<&str> {
        Some(self.address.split_once('/')?.0)
    }

    /// Its folder, if that is on this machine.
    pub fn local_folder(&self) -> Option<&str> {
        (self.machine().is_none() && !self.cwd.is_empty()).then_some(&self.cwd)
    }

    pub fn is_working(&self) -> bool {
        self.cut_off.is_none() && matches!(self.status.as_str(), "working" | "running")
    }

    /// It runs a coding agent, as opposed to a plain shell or another program.
    pub fn has_agent(&self) -> bool {
        !self.display_agent().is_empty()
    }

    /// Its agent hasn't been told anything yet. It only writes a transcript once it has.
    pub fn is_new_conversation(&self) -> bool {
        self.turns == 0 && !self.is_working()
    }

    /// It goes no further without the user: it asks something, or its last turn failed.
    pub fn needs_attention(&self) -> bool {
        // Nobody can answer it then, and it may not be so anymore.
        self.cut_off.is_none()
            && (!self.blocked_kind.is_empty()
                || matches!(self.status.as_str(), "blocked" | "waiting")
                || !self.error.is_empty())
    }

    /// Returns the effective agent identifier for display and command routing.
    ///
    /// OMP sets `session_agent` to `"pi"` in some contexts, so `agent == "omp"`
    /// always takes precedence so OMP retains its own identity and `/switch` command.
    pub fn display_agent(&self) -> &str {
        if self.agent == "omp" {
            "omp"
        } else if !self.session_agent.is_empty() {
            &self.session_agent
        } else {
            &self.agent
        }
    }

    /// Best human-readable title for this pane/conversation.
    /// Strips redundant leading agent markers (`π`), Braille/ASCII spinners (`⠴`, `.:`),
    /// and status dingbats (`✳`, `•`) matching Alma's `herdr.ConversationTitle`, while
    /// preserving meaningful leading emojis (`🐙`, `🏷`, `🔑`).
    pub fn conversation_title(&self) -> String {
        if !self.named.is_empty() {
            return self.named.clone();
        }
        for candidate in [&self.turn_title, &self.label, &self.title] {
            let cleaned = plain_title(strip_title_lead(candidate));
            if !cleaned.is_empty() {
                return cleaned.to_string();
            }
        }
        let agent = self.display_agent().trim();
        if !agent.is_empty() {
            return agent.to_string();
        }
        self.address.clone()
    }
}

fn is_title_spinner_or_glyph(c: char) -> bool {
    if c.is_whitespace() || ('\u{2800}'..='\u{28FF}').contains(&c) {
        return true;
    }
    matches!(
        c,
        '✳' | '✽' | '✻' | '✶' | '✢' | '✴' | '✵' | '✸' | '✹' | '✷' | '∗' | '✦' | '✧'
            | '·' | '•' | '●' | '○' | '◐' | '◑' | '◒' | '◓' | '★' | '☆'
            | '▪' | '▫' | '▸' | '▹' | '▶' | '▷' | '◆' | '◇' | '❖' | '⏳' | '⌛'
            | '\u{fe0e}' | '\u{fe0f}'
    )
}

/// Strips leading `π` prompt markers, Braille/dingbat spinners, and OMP ASCII spinner
/// clusters (`.: `, `:. `, `> `, `: `) while preserving meaningful leading emojis.
pub fn strip_title_lead(raw: &str) -> &str {
    let mut s = raw.trim();
    loop {
        let before = s;
        // Strip leading Braille spinners, dingbats, and whitespace.
        s = s.trim_start_matches(is_title_spinner_or_glyph);
        // Strip leading OMP/Pi `π` marker + immediate separator (`π>`, `π:`, `π `, `π - `).
        if let Some(rest) = s.strip_prefix('π') {
            let trimmed = rest.trim_start_matches(|c: char| {
                c.is_whitespace()
                    || matches!(c, '>' | ':' | '›' | '❯' | '-' | '—' | '–' | '\u{fe0e}' | '\u{fe0f}')
            });
            if !trimmed.is_empty() {
                s = trimmed;
            }
        }
        // Strip leading OMP ASCII spinner / separator tokens like `.: `, `:. `, `.. `, `> `, `: `
        // when followed by whitespace (never stripping normal prose or emojis).
        if let Some(ws_idx) = s.find(char::is_whitespace) {
            let tok = &s[..ws_idx];
            if !tok.is_empty()
                && tok.chars().all(|c| {
                    matches!(
                        c,
                        '.' | ':' | '>' | '›' | '❯' | '-' | '—' | '|' | '/' | '\\' | '*' | '+' | '!'
                    ) || is_title_spinner_or_glyph(c)
                })
            {
                let rest = s[ws_idx..].trim_start();
                if !rest.is_empty() {
                    s = rest;
                }
            }
        }
        if s == before {
            break;
        }
    }
    s
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HerdrWorkspace {
    pub id: String,
    pub label: String,
    pub folder: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HerdrSnapshot {
    pub online: bool,
    pub host_name: String,
    pub panes: Vec<HerdrPane>,
    pub workspaces: Vec<HerdrWorkspace>,
    pub installed_agents: Vec<String>,
    pub core_version: String,
    pub core_fit: CoreFit,
    /// Every terminal the core told of, also those that are over.
    pub known: HashSet<String>,
}

/// A session to start.
#[derive(Debug, Clone, Default)]
pub struct AgentStart {
    pub cwd: String,
    /// Empty or `"shell"` for a plain terminal.
    pub agent: String,
    /// Empty for the agent's own default.
    pub model: String,
    pub effort: String,
    /// Added to the agent's own system prompt.
    pub instructions: String,
    /// The workspace to put it in, if not the one its folder belongs to.
    pub workspace: String,
    /// The topic it is a member's session in.
    pub topic: String,
    /// The id of the bot that is at work itself in it, rather than a worker of its.
    pub bot: String,
    /// The domain it looks after for its bot.
    pub domain: String,
    /// The session that starts it, if one does. It is told when this one can't go on, and this one
    /// stays when it ends.
    pub parent: String,
    /// The space Herdr shows it in.
    pub space: String,
    /// What the user calls it.
    pub name: String,
    /// As in [`HerdrPane::permission_mode`]. Empty for the agent's own default.
    pub permission_mode: String,
    /// The agent's id of a conversation to go on with.
    pub resume: String,
    /// What the agent is asked right away.
    pub task: String,
    /// The name of the computer to start it on, empty for this one. Nothing of Karas is there, so
    /// the agent is told nothing of it.
    pub on: String,
    /// As in [`HerdrPane::job`].
    pub job: String,
}

/// Who an agent is, which decides what it is told.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role<'a> {
    /// With its id.
    Bot(&'a str),
    /// Brought into a topic.
    Member,
    Other,
}

/// Why a message counts as not sent though it was typed. Sent again, it would be there twice.
pub const LEFT_IN_INPUT: Trouble = Trouble(
    "the agent didn't start on it. It may still be in the input of its terminal, so look there \
     before you send it again",
    "智能体没有开始处理。内容可能还留在它终端的输入框里，重发前请先看一下",
);

pub(crate) const SESSION_OVER: Trouble = Trouble("this session is over", "这个会话已经结束");
const WORKS_AGAIN: Trouble = Trouble("it has just been told something", "它刚刚收到了新消息");
const NOT_STARTED: Trouble = Trouble("its agent didn't start", "它的智能体没能启动");

/// What herdr-core answered instead of a result.
#[derive(Debug)]
pub struct RpcError {
    pub method: String,
    pub kind: String,
    pub message: String,
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "herdr-core {} failed ({}): {}", self.method, self.kind, self.message)
    }
}

impl std::error::Error for RpcError {}

#[derive(Debug, Clone)]
pub struct HerdrClient {
    socket: PathBuf,
}

impl HerdrClient {
    pub fn new(socket: PathBuf) -> Self {
        Self { socket }
    }

    pub fn connect_default() -> Option<Self> {
        discover_socket().map(Self::new)
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// Performs a single newline-delimited JSON-RPC 2.0 request/response over the Unix socket.
    pub fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        Self::call_on(self.connect()?, method, params, timeout)
    }

    pub(crate) fn connect(&self) -> Result<UnixStream> {
        UnixStream::connect(&self.socket).with_context(|| {
            format!("failed to connect to herdr-core socket {}", self.socket.display())
        })
    }

    /// The same over a connection someone else can hang up.
    fn call_on(mut stream: UnixStream, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        stream.set_read_timeout(Some(timeout)).ok();
        stream.set_write_timeout(Some(timeout)).ok();

        let id = NEXT_RPC_ID.fetch_add(1, Ordering::Relaxed);
        let params_obj = if params.is_null() { json!({}) } else { params };
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params_obj,
        });
        let mut payload = serde_json::to_vec(&req)?;
        payload.push(b'\n');
        stream
            .write_all(&payload)
            .with_context(|| format!("herdr-core write failed for {method}"))?;

        let mut reader = BufReader::with_capacity(64 * 1024, stream);
        let mut line = Vec::with_capacity(4096);
        let bytes_read = read_bounded_line(&mut reader, &mut line, MAX_RPC_LINE_BYTES)
            .with_context(|| format!("herdr-core read failed for {method}"))?;
        if bytes_read == 0 {
            let said = format!("herdr-core closed connection before answering {method}");
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, said).into());
        }

        let resp: Value = serde_json::from_slice(&line)
            .with_context(|| format!("invalid JSON-RPC response for {method}"))?;
        if let Some(err_val) = resp.get("error").filter(|v| !v.is_null()) {
            let text = |at: &str| err_val.pointer(at).and_then(Value::as_str).map(str::to_string);
            return Err(RpcError {
                method: method.to_string(),
                kind: text("/data/kind").unwrap_or_else(|| "error".to_string()),
                message: text("/message").unwrap_or_else(|| "herdr-core RPC error".to_string()),
            }
            .into());
        }

        Ok(resp.get("result").cloned().unwrap_or(Value::Null))
    }

    /// Runs a shell script on a machine this core added and gives what it printed.
    pub fn run_script(&self, machine: &str, script: &str, args: &[&str]) -> Result<Vec<u8>> {
        const LIMIT: u64 = 30;
        let argv: Vec<&str> = ["sh", "-c", script, "sh"].into_iter().chain(args.iter().copied()).collect();
        let params = json!({ "on": machine, "argv": argv, "timeout": LIMIT });
        let done = self.call("machine.exec", params, Duration::from_secs(LIMIT + 5))?;
        let written = |at: &str| BASE64.decode(done[at].as_str().unwrap_or_default());
        if done["code"] != 0 {
            let err = String::from_utf8_lossy(&written("stderr")?).trim().to_string();
            bail!("a script on {machine} ended with {}: {err}", done["code"]);
        }
        Ok(written("stdout")?)
    }

    /// The session at `address` as it is right now.
    pub(crate) fn session_at(&self, address: &str) -> Result<HerdrPane> {
        let get = json!({ "terminal": address });
        let record = self.call("terminal.get", get, Duration::from_secs(5))?;
        parse_terminal_pane(&record, None).context(SESSION_OVER)
    }

    /// Fetches the current snapshot of live terminals, workspaces, host name, and installed agents.
    pub fn fetch_snapshot(&self) -> Result<HerdrSnapshot> {
        let terminals = self.terminals()?;
        let hello = self.call("hello", json!({}), Duration::from_secs(2)).unwrap_or_default();
        let mut snapshot = snapshot_of(&terminals, &hello, detect_installed_agents());
        // An older core has no other computers.
        mark_cut_off(&mut snapshot.panes, &self.machines().unwrap_or_default());
        Ok(snapshot)
    }

    /// The records of all terminals, also of those that are over and of computers that are cut off.
    /// Those are only told to who follows what happens, so this begins to and leaves it at that.
    fn terminals(&self) -> Result<Vec<Value>> {
        const LIMIT: Duration = Duration::from_secs(5);
        let mut told = match self.call("events.subscribe", json!({}), LIMIT) {
            Err(err) if err.is::<RpcError>() => self.call("terminal.list", json!({ "all": true }), LIMIT)?,
            told => told?,
        };
        Ok(match told["terminals"].take() {
            Value::Array(terminals) => terminals,
            _ => Vec::new(),
        })
    }

    /// Sends text into a terminal (pasted and submitted with Enter by `herdr-core`). Returns the
    /// turn the agent was in then. One that was quit is started again first.
    pub fn send_text(&self, address: &str, text: &str) -> Result<u64> {
        self.send_from("", address, text)
    }

    /// The same, from the session at `caller`, which the agent is told. Without one it takes the
    /// text for the user's.
    pub(crate) fn send_from(&self, caller: &str, address: &str, text: &str) -> Result<u64> {
        let submit = |line| Self::submit_on(line, caller, address, text);
        if self.wake(address)? {
            // Nor does it tell whether it started on it.
            return Ok(turn_of(&self.unless_it_asks(address, submit)?));
        }
        let sent = submit(self.connect()?)?;
        if sent["started"] == false && !is_command(text) {
            self.expect_reaction(address, &sent)?;
        }
        Ok(turn_of(&sent))
    }

    /// Fails if the agent still is as it was when the message `sent` went in. The core watched it
    /// for a few seconds before.
    fn expect_reaction(&self, address: &str, sent: &Value) -> Result<()> {
        const LIMIT: Duration = Duration::from_secs(5);
        let since = Instant::now();
        while since.elapsed() < LIMIT {
            let get = json!({ "terminal": address });
            let now = self.call("terminal.get", get, Duration::from_secs(5))?;
            if now["turn"] != sent["turn"] || now["status"]["state"] != sent["status"] {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        bail!(LEFT_IN_INPUT)
    }

    /// Whether the program in the foreground of a terminal started a while ago, going by its
    /// record.
    fn runs_for_long(&self, record: &Value) -> bool {
        const LONG_SECS: u64 = 30;
        const AGE: &str = "ps -o etime= -p \"$1\"";
        let Some(pid) = record["foreground"]["pid"].as_i64().map(|pid| pid.to_string()) else {
            return false;
        };
        let machine = record["address"].as_str().and_then(|a| a.split_once('/')).map(|(m, _)| m);
        let said = match machine {
            Some(machine) => self.run_script(machine, AGE, &[&pid]).ok(),
            None => std::process::Command::new("/bin/sh")
                .args(["-c", AGE, "sh", &pid])
                .output()
                .ok()
                .map(|out| out.stdout),
        };
        said.and_then(|said| seconds_of(std::str::from_utf8(&said).ok()?)).is_some_and(|s| s >= LONG_SECS)
    }

    /// Starts the agent of a session again if only a shell is left of it, which would run what the
    /// agent is told. Alma wakes the ones it put to sleep the same way, and notices when one is
    /// awake again. Also waits for an agent that is starting to take input. True if its agent
    /// doesn't report what it does, so that only its screen tells whether it asks something.
    fn wake(&self, address: &str) -> Result<bool> {
        /// One at a time: a second command would be typed into the agent that the first starts.
        static WAKING: Mutex<()> = Mutex::new(());
        let look = || -> Result<(Value, Option<HerdrPane>)> {
            let get = json!({ "terminal": address });
            let record = self.call("terminal.get", get, Duration::from_secs(5))?;
            let pane = parse_terminal_pane(&record, None);
            Ok((record, pane))
        };
        let wait = |limit: u64, done: &dyn Fn(&Value, Option<HerdrPane>) -> bool| -> Result<bool> {
            let started = Instant::now();
            while started.elapsed() < Duration::from_secs(limit) {
                std::thread::sleep(Duration::from_millis(200));
                let (record, pane) = look()?;
                if done(&record, pane) {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        let asleep = |pane: Option<HerdrPane>| pane.filter(|pane| pane.asleep);
        let silent = |(record, pane): &(Value, Option<HerdrPane>)| {
            is_silent(record) && pane.as_ref().is_some_and(HerdrPane::has_agent)
        };
        // omp takes text before, but not the Enter after it. The pane says idle then, too.
        let is_starting = |record: &Value, pane: &Option<HerdrPane>| {
            pane.as_ref().is_some_and(|p| !p.asleep && p.display_agent() == "omp") && is_silent(record)
        };
        let wait_for_input = || -> Result<()> {
            let asks = Cell::new(false);
            let over = wait(30, &|record, pane| {
                // It may ask something before it gets that far.
                asks.set(is_starting(record, &pane) && self.asks_now(address).unwrap_or(false));
                asks.get() || !is_starting(record, &pane)
            })?;
            ensure!(!asks.get(), ASKS);
            ensure!(over, Trouble(
                "omp hasn't said that it takes input; look at its terminal, or send it again anyway",
                "omp 一直没有表示可以接收输入；请看一下它的终端，或者再发一次",
            ));
            Ok(())
        };
        let now = look()?;
        if is_starting(&now.0, &now.1) {
            // Telling its status can be off in omp's settings.
            if self.runs_for_long(&now.0) {
                return Ok(true);
            }
            wait_for_input()?;
        } else if !now.1.as_ref().is_some_and(|pane| pane.asleep) {
            return Ok(silent(&now));
        }
        let _waking = WAKING.lock();
        let now = look()?;
        let says_nothing = silent(&now);
        let (record, pane) = now;
        let Some(pane) = asleep(pane) else { return Ok(says_nothing) };
        let agent = pane.display_agent();
        let mut argv = resume_argv(agent, &pane.session_id)
            .with_context(|| format!("{agent} isn't running in this session anymore"))?;
        let workspace = load_workspace().map(|(file, _)| file).unwrap_or_default();
        match workspace.bot_itself_at(address) {
            Some(bot) => argv.extend(self.told_args(agent, &bot.base_prompt, Role::Bot(&bot.id))?),
            None => argv.extend(hooks::live_args(agent)),
        }
        log::info!("{agent} in {address} was quit, and is started again");
        if is_resting(&record) {
            self.send_keys(address, &["enter"])?;
            let back = wait(10, &|record, _| !is_resting(record))?;
            ensure!(back, "the shell of this session didn't start again");
        }
        Self::submit_on(self.connect()?, "", address, &command_line(&argv))?;
        let up = wait(30, &|_, pane| pane.is_some_and(|p| !p.asleep && !p.agent.is_empty()))?;
        ensure!(up, "{agent} was quit in this session and didn't start again");
        wait_for_input()?;
        Ok(silent(&look()?))
    }

    fn submit_on(line: UnixStream, caller: &str, address: &str, text: &str) -> Result<Value> {
        let mut params = json!({ "terminal": address, "text": text });
        if !caller.is_empty() {
            params["caller"] = json!(caller);
        }
        Self::call_on(
            line,
            "terminal.send",
            params,
            // It waits up to a minute for what a person is typing there, and hanging up earlier
            // would take the message back.
            Duration::from_secs(80),
        )
    }

    /// Pastes each of `pieces` into the terminal's input by itself and doesn't submit them. Unlike
    /// typed input they don't count as a person's draft, which `send_text` would wait for.
    /// `size` is the terminal's own, so that this doesn't change it.
    ///
    /// The core drops what it hasn't read yet once it can't write to a connection anymore, so this
    /// one stays open until the core has answered the close that follows the pieces.
    pub fn paste_ahead(&self, address: &str, size: (u16, u16), pieces: &[String]) -> Result<()> {
        if self.wake(address)? {
            self.ensure_asks_nothing(address)?;
        }
        let (reader, writer) = open_attach_link(&self.socket)?;
        reader.set_read_timeout(Some(Duration::from_secs(5))).ok();
        let params = json!({
            "terminal": address,
            "cols": size.0,
            "rows": size.1,
            "history": 0,
            "observe": false,
        });
        let mut pasted = false;
        run_attach_link(reader, &writer, &params, |event| match event {
            LinkEvent::Ready(reply) => {
                let mut writer = writer.lock();
                reply["automatic_input"] == true
                    && pieces.iter().all(|piece| {
                        let paste = format!("\x1b[200~{piece}\x1b[201~");
                        writer.send(FRAME_AUTOMATIC_INPUT, paste.as_bytes())
                    })
                    && writer.send(FRAME_CLOSE, &[])
            }
            LinkEvent::Frame(FRAME_CLOSE, reason) => {
                // With a reason it is the program that ended.
                pasted = reason.is_empty();
                false
            }
            LinkEvent::Frame(..) => true,
        });
        writer.lock().shutdown();
        if pasted { Ok(()) } else { bail!("herdr-core didn't take the attachments") }
    }

    /// Sends named keys (e.g. `["enter"]`, `["ctrl+c"]`, `["esc"]`) to a terminal.
    pub fn send_keys(&self, address: &str, keys: &[&str]) -> Result<()> {
        self.call(
            "terminal.keys",
            json!({
                "terminal": address,
                "keys": keys,
            }),
            Duration::from_secs(15),
        )?;
        Ok(())
    }

    /// Interrupts a running program in the terminal (`terminal.interrupt`).
    pub fn interrupt(&self, address: &str) -> Result<()> {
        self.call(
            "terminal.interrupt",
            json!({
                "terminal": address,
            }),
            Duration::from_secs(15),
        )?;
        Ok(())
    }

    /// Terminates a terminal's program (`terminal.kill`).
    pub fn kill_terminal(&self, address: &str) -> Result<()> {
        self.call(
            "terminal.kill",
            json!({
                "terminal": address,
            }),
            Duration::from_secs(15),
        )?;
        Ok(())
    }

    /// The program in the foreground of a terminal on this machine.
    pub(crate) fn agent_pid(&self, address: &str) -> Result<Option<i64>> {
        let get = json!({ "terminal": address });
        let record = self.call("terminal.get", get, Duration::from_secs(5))?;
        Ok(record["foreground"]["pid"].as_i64())
    }

    /// Has the agent of a session leave by its own keys, so that it writes down how it ended, and
    /// ends the terminal. One that doesn't listen is ended. Fails if the terminal goes on.
    pub(crate) fn quit_agent(&self, address: &str) -> Result<()> {
        const LEAVES: Duration = Duration::from_secs(6);
        // It had one, and a shell or nothing is left.
        let has_left = || -> Result<bool> {
            let get = json!({ "terminal": address });
            let record = self.call("terminal.get", get, Duration::from_secs(5))?;
            let pane = parse_terminal_pane(&record, None);
            ensure!(!pane.as_ref().is_some_and(HerdrPane::is_working), WORKS_AGAIN);
            Ok(pane.is_none_or(|pane| pane.asleep))
        };
        // Something in its input takes the first press.
        for _ in 0..2 {
            if has_left()? {
                break;
            }
            for keys in ["esc", "ctrl+c", "ctrl+c"] {
                if let Err(err) = self.send_keys(address, &[keys]) {
                    // It may have left at the one before.
                    ensure!(has_left()?, err);
                    break;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            let since = Instant::now();
            while since.elapsed() < LEAVES && !has_left()? {
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        let get = json!({ "terminal": address });
        let record = self.call("terminal.get", get, Duration::from_secs(5))?;
        if parse_terminal_pane(&record, None).is_some() {
            self.kill_terminal(address)?;
        }
        Ok(())
    }

    /// Waits until the agent that was just started at `address` takes input or asks something. Fails
    /// with the last it said if it ended instead.
    pub(crate) fn wait_until_up(&self, address: &str) -> Result<()> {
        const LIMIT: Duration = Duration::from_secs(45);
        /// Agents that don't report what they do are taken to be up after this long.
        const SILENT: Duration = Duration::from_secs(5);
        let since = Instant::now();
        loop {
            let get = json!({ "terminal": address });
            let record = self.call("terminal.get", get, Duration::from_secs(5))?;
            let Some(pane) = parse_terminal_pane(&record, None) else {
                let screen = self.read_screen(address, 40).unwrap_or_default();
                let mut said = screen.lines().map(str::trim).filter(|line| !line.is_empty());
                let first = said.next().unwrap_or("it ended at once").to_string();
                return Err(anyhow!(first).context(NOT_STARTED));
            };
            let limit = if pane.display_agent() == "omp" { LIMIT } else { SILENT };
            let late = since.elapsed() > limit && pane.has_agent();
            if !is_silent(&record) || late || self.asks_now(address)? {
                return Ok(());
            }
            ensure!(since.elapsed() < LIMIT, NOT_STARTED);
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// How the program of a session that is gone ended. `None` if it was told to, or left in order.
    pub fn ended(&self, address: &str) -> Option<Ended> {
        const LINES: usize = 12;
        let get = json!({ "terminal": address });
        let terminal = self.call("terminal.get", get, Duration::from_secs(5)).ok()?;
        let reason = terminal["reason"].as_str().unwrap_or_default();
        let code = terminal["exit_code"].as_i64();
        // Ctrl+C is a way to leave, too.
        let left = matches!(code, Some(0 | 130)) || terminal["signal"] == 2;
        if terminal["state"] == "live" || reason == "killed" || left {
            return None;
        }
        let screen = self.read_screen(address, 40).unwrap_or_default();
        let lines: Vec<&str> =
            screen.lines().map(str::trim_end).filter(|line| !line.is_empty()).collect();
        Some(Ended {
            code,
            signal: terminal["signal"].as_i64(),
            reason: reason.to_string(),
            last: lines[lines.len().saturating_sub(LINES)..].join("\n"),
        })
    }

    /// Notes that a person has looked at everything up to `turn`.
    pub fn set_seen(&self, address: &str, turn: u64) -> Result<()> {
        self.set_label(address, SEEN_LABEL, &turn.to_string())
    }

    /// What a bot is told of the other computers, as it can't know of them otherwise.
    fn machines_note(&self) -> Option<String> {
        let machines = self.machines().ok()?;
        let names: Vec<&str> = machines.iter().map(|m| m.name.as_str()).collect();
        let karas = own_command()?;
        (!names.is_empty()).then(|| {
            format!(
                "Other computers are connected to this computer: {}. `{karas} workspace run <workspace> --on \
                 <computer> --folder <dir there> - <<'EOF'` starts a worker there, whose report gets to you \
                 like that of any other. `{karas} workspace computers` says which can be reached now. Use one \
                 if the work needs its system or what is on it, or if the user says so.",
                names.join(", ")
            )
        })
    }

    /// What an agent is told besides its task, as arguments to start it with.
    fn told_args(&self, agent: &str, instructions: &str, role: Role) -> Result<Vec<String>> {
        let skills = load_config().0.skills;
        let topics = role != Role::Other;
        let notes = [
            if matches!(role, Role::Bot(_)) { bot_note(&skills) } else { None },
            agent_note(&skills, topics),
            if topics { self.machines_note() } else { None },
        ];
        let note = notes.into_iter().flatten().collect::<Vec<_>>().join("\n\n");
        let mut args = instruction_args(agent, instructions, &note)?;
        if topics && skills.topic {
            args.extend(hooks::topic_args(agent));
        }
        if let Role::Bot(bot) = role {
            args.extend(hooks::memory_args(agent, bot));
        }
        args.extend(hooks::live_args(agent));
        Ok(args)
    }

    /// Starts a session.
    pub fn run_agent(&self, start: &AgentStart) -> Result<HerdrPane> {
        let mode = Some(start.permission_mode.as_str());
        let mut argv = build_agent_argv(&start.agent, Some(&start.model), Some(&start.effort), mode);
        if !start.resume.is_empty() {
            let resume = resume_argv(&start.agent, &start.resume)
                .with_context(|| format!("{} can't go on with a conversation", start.agent))?;
            argv.splice(..1, resume);
        }
        let role = match start.bot.as_str() {
            "" if start.topic.is_empty() => Role::Other,
            "" => Role::Member,
            bot => Role::Bot(bot),
        };
        // What else it is told names files and programs of this computer.
        match start.on.as_str() {
            "" => argv.extend(self.told_args(&start.agent, &start.instructions, role)?),
            on => ensure!(start.instructions.is_empty(), "instructions can't be given to a session on {on}"),
        }
        let task = start.task.trim();
        if !task.is_empty() {
            if argv.is_empty() {
                bail!("a plain terminal can't be given a task");
            }
            // At the start of an argument these would make it a file or an option.
            let lead = if task.starts_with(['@', '-']) { "\n" } else { "" };
            argv.push(format!("{lead}{task}"));
        }
        let mut labels = serde_json::Map::new();
        labels.insert(SEEN_LABEL.to_string(), json!("0"));
        if !start.workspace.is_empty() {
            labels.insert(WORKSPACE_LABEL.to_string(), json!(start.workspace));
        }
        if !start.topic.is_empty() {
            labels.insert(TOPIC_LABEL.to_string(), json!(start.topic));
        }
        if !start.domain.is_empty() {
            labels.insert(DOMAIN_LABEL.to_string(), json!(start.domain));
        }
        if !start.space.is_empty() {
            labels.insert(SPACE_LABEL.to_string(), json!(start.space));
        }
        if !start.name.is_empty() {
            labels.insert(TITLE_LABEL.to_string(), json!(start.name));
        }
        if !start.job.is_empty() {
            labels.insert(JOB_LABEL.to_string(), json!(start.job));
        }
        let mut params = json!({ "argv": argv, "labels": labels });
        if !start.parent.is_empty() {
            // The core there would look for a parent by that address among its own.
            let parent = if start.on.is_empty() { "parent" } else { "caller" };
            params[parent] = json!(start.parent);
            params["outlive_parent"] = json!(true);
        }
        if !start.on.is_empty() {
            params["on"] = json!(start.on);
            // Karas tells its parent what becomes of it.
            params["no_notify"] = json!(true);
        }
        self.run_terminal(params, &start.cwd)
    }

    /// Starts a side chat of the terminal at `parent`: an agent asked `prompt` right away.
    pub fn run_side_chat(
        &self,
        parent: &str,
        cwd: &str,
        agent: &str,
        model: Option<&str>,
        effort: Option<&str>,
        prompt: &str,
    ) -> Result<HerdrPane> {
        let mut argv = build_agent_argv(agent, model, effort, None);
        // Next to its session, which may be on another machine. Karas isn't there.
        let machine = parent.split_once('/').map(|(machine, _)| machine);
        let note = match machine {
            Some(_) => String::new(),
            None => agent_note(&load_config().0.skills, false).unwrap_or_default(),
        };
        argv.extend(instruction_args(agent, "", &note)?);
        argv.push(prompt.to_string());
        let mut labels = serde_json::Map::new();
        labels.insert(SIDE_OF_LABEL.to_string(), json!(parent));
        self.run_terminal(json!({ "argv": argv, "labels": labels, "on": machine }), cwd)
    }

    /// Turns a side chat into an ordinary session.
    pub fn detach_side_chat(&self, address: &str) -> Result<()> {
        self.set_label(address, SIDE_OF_LABEL, "")
    }

    /// Puts a session in a workspace, or with an empty name back where its folder puts it.
    pub fn set_workspace(&self, address: &str, name: &str) -> Result<()> {
        self.set_label(address, WORKSPACE_LABEL, name)
    }

    /// Has a session look after a domain, or with an empty name only the one its folder tells.
    pub fn set_domain(&self, address: &str, name: &str) -> Result<()> {
        self.set_label(address, DOMAIN_LABEL, name)
    }

    /// Gives a session a name, or with an empty one lets its agent name it again.
    pub fn rename(&self, address: &str, name: &str) -> Result<()> {
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(80).collect();
        self.set_label(address, TITLE_LABEL, &name)
    }

    fn set_label(&self, address: &str, key: &str, value: &str) -> Result<()> {
        let mut labels = serde_json::Map::new();
        labels.insert(key.to_string(), json!(value));
        self.call(
            "terminal.label",
            json!({ "terminal": address, "labels": labels }),
            Duration::from_secs(5),
        )?;
        Ok(())
    }

    fn run_terminal(&self, mut params: Value, cwd: &str) -> Result<HerdrPane> {
        // When the core is lost, the agent is started again in its session, or a shell is, which
        // `wake` does that from. The core doesn't run the argv again, so no task is asked twice.
        params["keep"] = json!(true);
        if !cwd.trim().is_empty() {
            params["cwd"] = json!(cwd);
        }
        let mut started = self.call("terminal.run", params, Duration::from_secs(20))?;
        // As it was started, whatever has become of it by now.
        if let Some(record) = started.as_object_mut() {
            record.remove("state");
        }
        parse_terminal_pane(&started, dirs::home_dir().as_deref())
            .ok_or_else(|| anyhow!("herdr-core terminal.run returned no terminal address"))
    }

    /// Uploads a file beside a terminal via `terminal.put` with base64-encoded payload.
    /// Returns the destination path on the terminal's machine.
    pub fn put_file(&self, address: &str, filename: &str, bytes: &[u8]) -> Result<String> {
        let encoded = BASE64.encode(bytes);
        let res = self.call(
            "terminal.put",
            json!({
                "terminal": address,
                "name": filename,
                "data": encoded,
            }),
            Duration::from_secs(60),
        )?;
        res.get("path")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .ok_or_else(|| anyhow!("herdr-core terminal.put returned no destination path"))
    }

    /// Reads the live terminal screen text (+ optional `lines` of scrollback) via `terminal.read`.
    pub fn read_screen(&self, address: &str, lines: u32) -> Result<String> {
        let res = self.call(
            "terminal.read",
            json!({
                "terminal": address,
                "lines": lines,
            }),
            Duration::from_secs(5),
        )?;
        Ok(res
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string())
    }
}

/// Events produced by a live framed `AttachSession`, in the order the core made them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachEvent {
    Data(Vec<u8>),
    /// The program now draws for this many columns and rows; what follows is a full repaint.
    Resize(u16, u16),
    Closed,
}

struct AttachWriter {
    /// `None` once closed or lost.
    stream: Option<UnixStream>,
    /// This end let go of it.
    closed: bool,
    channel: Option<u32>,
    automatic_input: bool,
    /// Frames sent before the core assigned a channel.
    pending: Vec<(u8, Vec<u8>)>,
}

impl AttachWriter {
    fn new(stream: UnixStream) -> Self {
        Self {
            stream: Some(stream),
            closed: false,
            channel: None,
            automatic_input: false,
            pending: Vec::new(),
        }
    }

    fn write_raw(&mut self, bytes: &[u8]) -> bool {
        let Some(stream) = &mut self.stream else {
            return false;
        };
        if stream.write_all(bytes).is_err() {
            let _ = stream.shutdown(Shutdown::Both);
            self.stream = None;
            return false;
        }
        true
    }

    fn send(&mut self, kind: u8, payload: &[u8]) -> bool {
        let Some(channel) = self.channel else {
            if self.stream.is_some() {
                self.pending.push((kind, payload.to_vec()));
            }
            return self.stream.is_some();
        };
        let kind = if kind == FRAME_AUTOMATIC_INPUT && !self.automatic_input {
            FRAME_DATA
        } else {
            kind
        };
        self.write_raw(&encode_frame(channel, kind, payload))
    }

    fn on_channel_ready(&mut self, channel: u32, automatic_input: bool) {
        self.channel = Some(channel);
        self.automatic_input = automatic_input;
        for (kind, payload) in std::mem::take(&mut self.pending) {
            if !self.send(kind, &payload) {
                return;
            }
        }
    }

    fn shutdown(&mut self) {
        self.closed = true;
        if let Some(mut stream) = self.stream.take() {
            if let Some(channel) = self.channel {
                let _ = stream.write_all(&encode_frame(channel, FRAME_CLOSE, &[]));
            }
            let _ = stream.shutdown(Shutdown::Both);
        }
        self.pending.clear();
    }
}

/// Live framed terminal attach session against `herdr-core`.
///
/// Two connections. The input one types, focuses and resizes, which makes it a viewer whose size
/// the program may follow. The display one only observes: the core tells observers, and nobody
/// else, when another viewer changes the size, so what is drawn always has the right width.
/// Without the input one it goes on hearing what the program prints, and the size is another's.
pub struct AttachSession {
    socket: PathBuf,
    address: String,
    rx: Receiver<AttachEvent>,
    tx: mpsc::Sender<AttachEvent>,
    /// `None` while it only watches.
    input: Option<Arc<Mutex<AttachWriter>>>,
    display: Arc<Mutex<AttachWriter>>,
    /// The core announces size changes itself. Older ones don't, so `resize` has to.
    core_announces_size: Arc<AtomicBool>,
}

impl AttachSession {
    /// Opens framed Unix socket connections to `herdr-core` and attaches to `address`.
    pub fn attach(
        socket: &Path,
        address: &str,
        cols: u16,
        rows: u16,
        history: u32,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        // The display attaches once the input has set the size, so its first paint is the final one.
        let (ready_tx, ready_rx) = mpsc::channel::<()>();
        let input = open_input(socket, address, (cols, rows), &tx, move || {
            let _ = ready_tx.send(());
        })?;
        let (display_reader, display) = open_attach_link(socket)?;
        let session = Self {
            socket: socket.to_path_buf(),
            address: address.to_string(),
            rx,
            tx: tx.clone(),
            input: Some(input),
            display: Arc::clone(&display),
            core_announces_size: Arc::new(AtomicBool::new(false)),
        };

        let announces = Arc::clone(&session.core_announces_size);
        let params = json!({
            "terminal": address,
            "cols": cols,
            "rows": rows,
            "history": history,
            "observe": true,
            "resize_notifications": true,
        });
        std::thread::Builder::new()
            .name(format!("herdr-display-{address}"))
            .spawn(move || {
                if ready_rx.recv().is_ok() {
                    run_attach_link(display_reader, &display, &params, |event| match event {
                        LinkEvent::Ready(reply) => {
                            announces
                                .store(reply["resize_notifications"] == true, Ordering::Relaxed);
                            true
                        }
                        LinkEvent::Frame(FRAME_DATA, bytes) => {
                            tx.send(AttachEvent::Data(bytes)).is_ok()
                        }
                        LinkEvent::Frame(FRAME_RESIZE, p) if p.len() >= 4 => tx
                            .send(AttachEvent::Resize(
                                u16::from_le_bytes([p[0], p[1]]),
                                u16::from_le_bytes([p[2], p[3]]),
                            ))
                            .is_ok(),
                        LinkEvent::Frame(..) => true,
                    });
                }
                display.lock().shutdown();
                let _ = tx.send(AttachEvent::Closed);
            })
            .context("failed to spawn herdr-core display thread")?;
        Ok(session)
    }

    /// Gives up the keyboard and the size but goes on hearing what the program prints. False if
    /// the core couldn't tell when the size changes, which makes that useless.
    pub fn watch(&mut self) -> bool {
        if let Some(input) = self.input.take() {
            input.lock().shutdown();
        }
        self.core_announces_size.load(Ordering::Relaxed)
    }

    /// Types again after `watch`, and has the program follow this size.
    pub fn take_over(&mut self, cols: u16, rows: u16) -> Result<()> {
        self.input = Some(open_input(&self.socket, &self.address, (cols, rows), &self.tx, || {})?);
        Ok(())
    }

    /// Everything received so far, without blocking.
    pub fn try_events(&self) -> impl Iterator<Item = AttachEvent> + '_ {
        self.rx.try_iter()
    }

    fn send(&self, kind: u8, payload: &[u8]) {
        if let Some(input) = &self.input {
            input.lock().send(kind, payload);
        }
    }

    /// Writes raw keyboard/paste bytes to the attached terminal.
    pub fn write_input(&self, data: &[u8]) {
        if !data.is_empty() {
            self.send(FRAME_DATA, data);
        }
    }

    /// Writes a reply the emulator made by itself, which must not count as the user typing.
    pub fn write_automatic(&self, data: &[u8]) {
        if !data.is_empty() {
            self.send(FRAME_AUTOMATIC_INPUT, data);
        }
    }

    /// Tells the core whether the user is at this viewer; the program follows the size of the one
    /// focused last.
    pub fn focus(&self, focused: bool) {
        self.send(FRAME_FOCUS, &[u8::from(focused)]);
    }

    /// Asks for this size. The grid changes when `AttachEvent::Resize` says so.
    pub fn resize(&self, cols: u16, rows: u16) {
        let mut payload = [0u8; 4];
        payload[..2].copy_from_slice(&cols.to_le_bytes());
        payload[2..].copy_from_slice(&rows.to_le_bytes());
        self.send(FRAME_RESIZE, &payload);
        if !self.core_announces_size.load(Ordering::Relaxed) {
            let _ = self.tx.send(AttachEvent::Resize(cols, rows));
        }
    }

    /// Sends `FRAME_CLOSE` and tears down both sockets cleanly.
    pub fn close(&self) {
        if let Some(input) = &self.input {
            input.lock().shutdown();
        }
        self.display.lock().shutdown();
    }
}

/// Connects as a viewer that types and has this size.
fn open_input(
    socket: &Path,
    address: &str,
    (cols, rows): (u16, u16),
    tx: &mpsc::Sender<AttachEvent>,
    on_ready: impl Fn() + Send + 'static,
) -> Result<Arc<Mutex<AttachWriter>>> {
    let (reader, writer) = open_attach_link(socket)?;
    let _ = tx.send(AttachEvent::Resize(cols, rows));
    let (tx, input) = (tx.clone(), Arc::clone(&writer));
    let params = json!({
        "terminal": address,
        "cols": cols,
        "rows": rows,
        "history": 0,
        "observe": false,
    });
    std::thread::Builder::new()
        .name(format!("herdr-input-{address}"))
        .spawn(move || {
            run_attach_link(reader, &input, &params, |event| {
                if let LinkEvent::Ready(_) = event {
                    on_ready();
                }
                true
            });
            let mut input = input.lock();
            if !input.closed {
                input.shutdown();
                let _ = tx.send(AttachEvent::Closed);
            }
        })
        .context("failed to spawn herdr-core input thread")?;
    Ok(writer)
}

impl Drop for AttachSession {
    fn drop(&mut self) {
        self.close();
    }
}

fn open_attach_link(socket: &Path) -> Result<(UnixStream, Arc<Mutex<AttachWriter>>)> {
    let reader = UnixStream::connect(socket)
        .with_context(|| format!("failed to connect to herdr-core socket {}", socket.display()))?;
    let writer = reader
        .try_clone()
        .context("failed to clone herdr-core socket for attach writer")?;
    writer.set_write_timeout(Some(Duration::from_secs(5))).ok();
    Ok((reader, Arc::new(Mutex::new(AttachWriter::new(writer)))))
}

fn encode_credit_frame(channel: u32, byte_count: usize) -> Vec<u8> {
    let credit = u32::try_from(byte_count).unwrap_or(u32::MAX);
    encode_frame(channel, FRAME_CREDIT, &credit.to_le_bytes())
}

enum LinkEvent {
    /// Attached; the core's `AttachResult`.
    Ready(Value),
    Frame(u8, Vec<u8>),
}

/// Runs one attach connection until it ends or `on_event` returns false.
fn run_attach_link(
    mut reader: UnixStream,
    writer: &Mutex<AttachWriter>,
    params: &Value,
    mut on_event: impl FnMut(LinkEvent) -> bool,
) {
    let hello = b"{\"jsonrpc\":\"2.0\",\"id\":0,\"method\":\"hello\",\"params\":{\"framed\":true,\"generation\":1}}\n";
    if !writer.lock().write_raw(hello) {
        return;
    }

    let mut buf = Vec::with_capacity(64 * 1024);
    let mut chunk = [0u8; 32 * 1024];
    let mut read_more = |buf: &mut Vec<u8>| loop {
        match reader.read(&mut chunk) {
            Ok(0) => return false,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                return true;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return false,
        }
    };

    // The hello reply is one JSON line; frames follow it.
    let line_end = loop {
        if let Some(nl) = buf.iter().position(|&b| b == b'\n') {
            break nl;
        }
        if buf.len() > MAX_RPC_LINE_BYTES || !read_more(&mut buf) {
            return;
        }
    };
    let framed = serde_json::from_slice::<Value>(&buf[..line_end])
        .is_ok_and(|v| v["error"].is_null() && v["result"]["framed"] == true);
    if !framed {
        return;
    }
    buf.drain(..=line_end);

    let attach = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "terminal.attach",
        "params": params,
    });
    if !writer
        .lock()
        .write_raw(&encode_frame(0, FRAME_DATA, attach.to_string().as_bytes()))
    {
        return;
    }

    let mut channel: Option<u32> = None;
    loop {
        let (frames, consumed) = decode_frames(&buf);
        buf.drain(..consumed);
        for frame in frames {
            let Some(ch) = channel else {
                if frame.channel != 0 || frame.frame_type != FRAME_DATA {
                    continue;
                }
                let Ok(mut reply) = serde_json::from_slice::<Value>(&frame.payload) else {
                    continue;
                };
                if reply["id"] != 1 {
                    continue;
                }
                let result = reply["result"].take();
                let Some(ch) = result["channel"]
                    .as_u64()
                    .and_then(|c| u32::try_from(c).ok())
                    .filter(|&c| c != 0)
                else {
                    return;
                };
                channel = Some(ch);
                writer
                    .lock()
                    .on_channel_ready(ch, result["automatic_input"] == true);
                if !on_event(LinkEvent::Ready(result)) {
                    return;
                }
                continue;
            };
            if frame.channel != ch {
                continue;
            }
            if frame.frame_type == FRAME_CLOSE {
                on_event(LinkEvent::Frame(FRAME_CLOSE, frame.payload));
                return;
            }
            if frame.frame_type == FRAME_DATA {
                if frame.payload.is_empty() {
                    continue;
                }
                // Return flow-control credit at once; the receiver never blocks.
                let credit = encode_credit_frame(ch, frame.payload.len());
                if !writer.lock().write_raw(&credit) {
                    return;
                }
            }
            if !on_event(LinkEvent::Frame(frame.frame_type, frame.payload)) {
                return;
            }
        }
        if !read_more(&mut buf) {
            return;
        }
    }
}

fn read_bounded_line<R: BufRead>(reader: &mut R, out: &mut Vec<u8>, max_bytes: usize) -> Result<usize> {
    let mut total = 0usize;
    loop {
        let available = match reader.fill_buf() {
            Ok(buf) => buf,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        };
        if available.is_empty() {
            return Ok(total);
        }
        if let Some(nl) = available.iter().position(|&b| b == b'\n') {
            let take = nl + 1;
            if total + take > max_bytes {
                bail!("herdr-core response exceeded maximum line length");
            }
            out.extend_from_slice(&available[..nl]);
            reader.consume(take);
            return Ok(total + take);
        }
        let len = available.len();
        if total + len > max_bytes {
            bail!("herdr-core response exceeded maximum line length");
        }
        out.extend_from_slice(available);
        reader.consume(len);
        total += len;
    }
}

/// Agents do these without a turn.
pub(crate) fn is_command(text: &str) -> bool {
    text.trim_start().starts_with(['/', '!', '$', '#'])
}

fn is_shell(program: &str) -> bool {
    let name = program.rsplit('/').next().unwrap_or(program).trim_start_matches('-');
    matches!(name, "zsh" | "bash" | "fish" | "sh" | "dash" | "ksh" | "nu")
}

/// Whether Alma put the shell away, too. A script waits in its place, and brings it back at the
/// first line typed.
fn is_resting(terminal: &Value) -> bool {
    let argv = terminal["foreground"]["argv"].as_array();
    let mut argv = argv.into_iter().flatten().filter_map(Value::as_str);
    argv.any(|arg| arg.rsplit('/').next() == Some("alma-rest.sh"))
}

/// The seconds in what `ps` calls elapsed time: `[[days-]hours:]minutes:seconds`.
pub(crate) fn seconds_of(elapsed: &str) -> Option<u64> {
    let (days, time) = elapsed.trim().split_once('-').unwrap_or(("0", elapsed.trim()));
    let time = time.split(':').try_fold(0, |sum, part| Some(sum * 60 + part.parse::<u64>().ok()?))?;
    Some(days.parse::<u64>().ok()? * 86_400 + time)
}

/// The turn an agent was in when a message went in, by what the core answered.
fn turn_of(sent: &Value) -> u64 {
    sent["turn"].as_u64().unwrap_or(0)
}

pub(crate) fn can_resume(agent: &str) -> bool {
    resume_argv(agent, "").is_some()
}

/// How an agent is started to go on with a session, if it can.
fn resume_argv(agent: &str, session: &str) -> Option<Vec<String>> {
    let args: &[&str] = match agent {
        "omp" | "claude" | "agy" => &[agent, "--resume", session],
        "pi" | "opencode" => &[agent, "--session", session],
        "codex" => &[agent, "resume", session],
        _ => return None,
    };
    Some(args.iter().map(|arg| arg.to_string()).collect())
}

/// A command line that a shell takes apart into just these arguments.
fn command_line(argv: &[String]) -> String {
    let quoted = argv.iter().map(|arg| format!("'{}'", arg.replace('\'', r"'\''")));
    // Shells that ignore lines with a space in front keep it out of their history.
    format!(" {}", quoted.collect::<Vec<_>>().join(" "))
}

/// Whether an agent runs in this terminal, going by its record. A lost one comes back as a shell.
pub(crate) fn runs_agent(terminal: &Value) -> bool {
    parse_terminal_pane(terminal, None).is_some_and(|pane| pane.has_agent())
}

/// The sessions in the core's terminal records. `hello` is its greeting, null if it gave none.
pub(crate) fn snapshot_of(
    terminals: &[Value],
    hello: &Value,
    installed_agents: Vec<String>,
) -> HerdrSnapshot {
    let said = |at: &str| {
        let text = hello.pointer(at)?.as_str()?.trim();
        (!text.is_empty()).then(|| text.to_owned())
    };
    let home = dirs::home_dir();
    let mut panes = Vec::with_capacity(terminals.len());
    let mut workspaces = Vec::new();
    let mut seen_workspaces = HashSet::new();
    // Also of those that are over: what they started may go on.
    let parents: HashMap<&str, &str> = terminals
        .iter()
        .filter_map(|t| Some((t["address"].as_str()?, t["parent"].as_str()?)))
        .collect();
    for term in terminals {
        let Some(mut pane) = parse_terminal_pane(term, home.as_deref()) else {
            continue;
        };
        while let Some(parent) = pane.started_by.last().and_then(|last| parents.get(last.as_str()))
            && !pane.started_by.iter().any(|known| known == parent)
        {
            pane.started_by.push(parent.to_string());
        }
        if !pane.workspace_id.is_empty() && seen_workspaces.insert(pane.workspace_id.clone()) {
            workspaces.push(HerdrWorkspace {
                id: pane.workspace_id.clone(),
                label: pane.workspace_label.clone(),
                folder: pane.cwd.clone(),
            });
        }
        panes.push(pane);
    }
    HerdrSnapshot {
        online: true,
        host_name: said("/core/name").unwrap_or_else(local_host_name),
        panes,
        workspaces,
        installed_agents,
        core_version: said("/version").unwrap_or_default(),
        core_fit: if hello.is_null() { CoreFit::default() } else { CoreFit::of(hello) },
        known: terminals.iter().filter_map(|t| Some(t["address"].as_str()?.to_owned())).collect(),
    }
}

/// Notes which of these are on a computer that can't be reached. Some are on computers that
/// herdr-core doesn't know of, of which this says nothing.
fn mark_cut_off(panes: &mut [HerdrPane], machines: &[machines::Machine]) {
    for pane in panes {
        if let Some(machine) = machines.iter().find(|m| pane.machine() == Some(&m.name)) {
            pane.cut_off = machine.off().cloned();
        }
    }
}

fn parse_terminal_pane(term: &Value, home: Option<&Path>) -> Option<HerdrPane> {
    let obj = term.as_object()?;
    if let Some(state) = obj.get("state").and_then(Value::as_str) {
        if !state.is_empty() && state != "live" {
            return None;
        }
    }
    let address = obj.get("address").and_then(Value::as_str)?.trim().to_string();
    if address.is_empty() {
        return None;
    }

    let labels = obj.get("labels").and_then(Value::as_object);
    let label_str = |key: &str| -> String {
        labels
            .and_then(|m| m.get(key))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string()
    };

    let fg = obj.get("foreground").and_then(Value::as_object);
    let cwd = fg
        .and_then(|f| f.get("cwd"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| obj.get("cwd").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();

    let agent = detect_pane_agent(obj, fg);

    let (mut session_agent, mut session_id) = parse_session_label(
        &first_non_empty(&[
            &label_str("karas.session"),
            &label_str("alma.session"),
        ]),
    );
    if session_id.is_empty() {
        let ks = label_str("karas_session");
        if !ks.is_empty() {
            session_id = ks;
            if session_agent.is_empty() {
                session_agent = agent.clone();
            }
        }
    }
    if session_id.is_empty() {
        if let Some(raw_sid) = obj.get("session_id").and_then(Value::as_str) {
            session_id = raw_sid.trim().to_string();
        }
    }
    if session_agent.is_empty() {
        if let Some(raw_sa) = obj.get("session_agent").and_then(Value::as_str) {
            session_agent = raw_sa.trim().to_string();
        }
    }
    if session_id.is_empty() {
        if let Some(restored) = extract_session_id_from_argv(fg, obj) {
            session_id = restored;
            if session_agent.is_empty() && !agent.is_empty() {
                session_agent = agent.clone();
            }
        }
    }
    // The file it has open tells better than the label, which may be of a session it was in before.
    let pid = fg.and_then(|f| f.get("pid")).and_then(Value::as_i64);
    if matches!(agent.as_str(), "omp" | "pi")
        && !address.contains('/')
        && let Some(open) = pid.and_then(|pid| open_session::of_process(i32::try_from(pid).ok()?))
    {
        session_id = open;
        session_agent = agent.clone();
    }

    let (status, blocked_kind, status_title) = parse_status_fields(obj, &agent);

    // Without the spinner agents turn in it, which would make every frame of it a change.
    let title = strip_title_lead(obj.get("title").and_then(Value::as_str).unwrap_or("")).to_string();
    let turn_title = obj
        .get("turn_title")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&status_title);
    let turn_title = strip_title_lead(turn_title).to_string();
    let label = obj
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| {
            first_non_empty(&[&label_str("herdr.label"), &label_str("label")])
        });

    let picks_up = argv_of(fg, obj).any(|arg| match agent.as_str() {
        "claude" => matches!(arg, "-c" | "--continue" | "-r") || arg.starts_with("--resume"),
        "codex" => arg == "resume",
        _ => false,
    });
    // An agent takes it as its last argument, and options have no spaces in them.
    let asked = argv_of(fg, obj).skip(1).last().and_then(|arg| arg.trim().lines().next());
    let asked = asked.filter(|arg| !arg.starts_with('-') && arg.contains(' ')).unwrap_or_default();
    let asked = asked.chars().take(ASKED).collect();
    let permission_mode = detect_permission_mode(&agent, fg, obj, labels);
    // What is left of a session whose agent was quit is the shell it was started from. Alma does
    // that to idle ones, for example.
    let shell = fg.and_then(|f| f.get("name")).and_then(Value::as_str).is_some_and(is_shell);
    // The core starts an agent again from a shell, too.
    let resuming = fg
        .and_then(|f| f.get("argv")?.as_array())
        .is_some_and(|argv| argv.iter().any(|a| a.as_str().is_some_and(|a| a.contains(" __resume "))));
    let asleep = shell
        && !resuming
        && agent.is_empty()
        && !session_agent.is_empty()
        && !session_id.is_empty();

    let created_ms = obj.get("created_ms").and_then(Value::as_i64).unwrap_or(0);
    let last_active_ms = obj
        .get("status_ms")
        .and_then(Value::as_i64)
        .unwrap_or(created_ms);
    let cols = obj
        .get("cols")
        .and_then(Value::as_u64)
        .and_then(|v| u16::try_from(v).ok())
        .unwrap_or(80);
    let rows = obj
        .get("rows")
        .and_then(Value::as_u64)
        .and_then(|v| u16::try_from(v).ok())
        .unwrap_or(24);

    let where_str = first_non_empty(&[
        &label_str("where"),
        obj.get("where").and_then(Value::as_str).unwrap_or(""),
    ]);
    let workspace_label = derive_workspace_label(&where_str, &cwd, home);
    let space = label_str(SPACE_LABEL);
    let workspace_id = if !space.is_empty() {
        format!("hc:{space}")
    } else if !cwd.is_empty() {
        format!("hc:dir:{cwd}")
    } else {
        format!("hc:ws:{workspace_label}")
    };

    let raw_tab = label_str("herdr.tab");
    let tab_id = if !raw_tab.is_empty() {
        format!("hc:{raw_tab}")
    } else {
        format!("hc:tab-{address}")
    };

    Some(HerdrPane {
        id: format!("hc:{address}"),
        address,
        workspace_id,
        workspace_label,
        workspace_tag: label_str(WORKSPACE_LABEL),
        topic: label_str(TOPIC_LABEL),
        domain: label_str(DOMAIN_LABEL),
        started_by: obj.get("parent").and_then(Value::as_str).map(str::to_string).into_iter().collect(),
        space,
        tab_id,
        cwd,
        agent,
        session_agent,
        session_id,
        title,
        turn_title,
        label,
        named: label_str(TITLE_LABEL),
        status,
        blocked_kind,
        permission_mode,
        asleep,
        last_active_ms,
        created_ms,
        turns: obj.get("turn").and_then(Value::as_u64).unwrap_or(0),
        cols,
        rows,
        side_of: label_str(SIDE_OF_LABEL),
        error: String::new(),
        say: String::new(),
        seen: label_str(SEEN_LABEL).parse().ok(),
        background: 0,
        ended: None,
        away: String::new(),
        pid: pid.unwrap_or(0),
        asked,
        picks_up,
        far: false,
        job: label_str(JOB_LABEL),
        cut_off: None,
    })
}

fn detect_pane_agent(
    obj: &serde_json::Map<String, Value>,
    fg: Option<&serde_json::Map<String, Value>>,
) -> String {
    if let Some(app) = obj
        .get("status")
        .and_then(Value::as_object)
        .and_then(|s| s.get("app"))
        .and_then(Value::as_str)
    {
        if let Some(norm) = normalize_agent_name(app) {
            return norm.to_string();
        }
    }

    if let Some(direct) = obj.get("agent").and_then(Value::as_str) {
        if let Some(norm) = normalize_agent_name(direct) {
            return norm.to_string();
        }
    }

    if let Some(fg_name) = fg.and_then(|f| f.get("name")).and_then(Value::as_str) {
        if let Some(norm) = normalize_agent_name(fg_name) {
            return norm.to_string();
        }
    }

    let argv_sources = [
        fg.and_then(|f| f.get("argv")).and_then(Value::as_array),
        obj.get("argv").and_then(Value::as_array),
    ];
    for maybe_argv in argv_sources {
        let Some(argv) = maybe_argv else { continue };
        for arg in argv.iter().take(6).filter_map(Value::as_str) {
            if arg.starts_with('-') {
                continue;
            }
            let base = arg
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(arg)
                .trim_end_matches(".js")
                .trim_end_matches(".mjs")
                .trim_end_matches(".cjs")
                .trim_end_matches(".exe");
            if let Some(norm) = normalize_agent_name(base) {
                return norm.to_string();
            }
            let lower = base.to_ascii_lowercase();
            if !matches!(
                lower.as_str(),
                "node" | "bun" | "deno" | "npx" | "bunx" | "env" | "python" | "python3" | "uv"
            ) {
                break;
            }
        }
    }

    String::new()
}

fn normalize_agent_name(raw: &str) -> Option<&'static str> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    let first = lower
        .split(['-', '_', ' '])
        .next()
        .unwrap_or(lower.as_str());
    match first {
        "omp" | "oh" if lower == "omp" || lower.starts_with("oh-my-pi") => Some("omp"),
        "claude" => Some("claude"),
        "codex" => Some("codex"),
        "pi" => Some("pi"),
        "agy" | "antigravity" => Some("agy"),
        "opencode" => Some("opencode"),
        "grok" => Some("grok"),
        "amp" => Some("amp"),
        "devin" => Some("devin"),
        _ => None,
    }
}

fn parse_session_label(raw: &str) -> (String, String) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (String::new(), String::new());
    }
    let mut parts = trimmed.splitn(3, ':');
    let first = parts.next().unwrap_or("");
    let second = parts.next().unwrap_or("");
    let third = parts.next().unwrap_or("");
    if !first.is_empty() && matches!(second, "id" | "path") && !third.is_empty() {
        return (first.to_string(), third.to_string());
    }
    (String::new(), trimmed.to_string())
}

fn argv_of<'a>(
    fg: Option<&'a serde_json::Map<String, Value>>,
    obj: &'a serde_json::Map<String, Value>,
) -> impl Iterator<Item = &'a str> + Clone {
    let argv = fg.and_then(|f| f.get("argv")).and_then(Value::as_array);
    let argv = argv.or_else(|| obj.get("argv").and_then(Value::as_array));
    argv.into_iter().flatten().filter_map(Value::as_str)
}

fn extract_session_id_from_argv(
    fg: Option<&serde_json::Map<String, Value>>,
    obj: &serde_json::Map<String, Value>,
) -> Option<String> {
    let mut iter = argv_of(fg, obj);
    while let Some(arg) = iter.next() {
        if matches!(arg, "--restore" | "--resume" | "--session") {
            if let Some(val) = iter.next() {
                return extract_session_id_from_token(val);
            }
        }
        // Codex may also be given a name or an option there.
        if arg == "resume"
            && let Some(id) = iter.clone().next().filter(|id| uuid::Uuid::parse_str(id).is_ok())
        {
            return Some(id.to_string());
        }
    }
    None
}

fn extract_session_id_from_token(token: &str) -> Option<String> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return None;
    }
    let file_name = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    let stem = file_name.strip_suffix(".jsonl").unwrap_or(file_name);
    if let Some((_, tail)) = stem.rsplit_once('_') {
        if !tail.is_empty() {
            return Some(tail.to_string());
        }
    }
    Some(stem.to_string())
}

fn parse_status_fields(
    obj: &serde_json::Map<String, Value>,
    agent: &str,
) -> (String, String, String) {
    let mut blocked_kind = obj
        .get("blocked_kind")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut status_title = String::new();

    let title = obj.get("title").and_then(Value::as_str).unwrap_or_default();
    if agent == "codex" && obj.get("status").is_none_or(Value::is_null) && title_asks(title) {
        return ("blocked".to_string(), "question".to_string(), status_title);
    }

    let raw_state = match obj.get("status") {
        Some(Value::Object(st)) => {
            if blocked_kind.is_empty() {
                if let Some(k) = st.get("kind").and_then(Value::as_str) {
                    blocked_kind = k.to_string();
                }
            }
            if let Some(t) = st.get("title").and_then(Value::as_str) {
                status_title = t.trim().to_string();
            }
            st.get("state").and_then(Value::as_str).unwrap_or("")
        }
        Some(Value::String(s)) => s.as_str(),
        _ => "",
    };

    let status = match raw_state {
        "working" => "working",
        "blocked" => "blocked",
        "done" | "error" => "done",
        "idle" => "idle",
        _ => {
            if !agent.is_empty() {
                "idle"
            } else {
                "unknown"
            }
        }
    };

    (status.to_string(), blocked_kind, status_title)
}

fn detect_permission_mode(
    agent: &str,
    fg: Option<&serde_json::Map<String, Value>>,
    obj: &serde_json::Map<String, Value>,
    labels: Option<&serde_json::Map<String, Value>>,
) -> String {
    if let Some(lbl) = labels {
        for key in ["karas.permission_mode", "alma.permission_mode"] {
            if let Some(val) = lbl.get(key).and_then(Value::as_str) {
                let norm = val.trim().to_ascii_lowercase();
                if matches!(norm.as_str(), "ask" | "auto" | "bypass") {
                    return norm;
                }
            }
        }
    }

    let argv = fg
        .and_then(|f| f.get("argv"))
        .and_then(Value::as_array)
        .or_else(|| obj.get("argv").and_then(Value::as_array));

    if let Some(args) = argv {
        let strs: Vec<&str> = args.iter().filter_map(Value::as_str).collect();
        for (i, &arg) in strs.iter().enumerate() {
            match arg {
                "--dangerously-skip-permissions"
                | "--dangerously-bypass-approvals-and-sandbox"
                | "--auto-approve"
                | "--yolo"
                | "--always-approve"
                | "--approve" => return "bypass".to_string(),
                "--auto" if agent == "opencode" => return "bypass".to_string(),
                "--approval-mode" => {
                    if let Some(&val) = strs.get(i + 1) {
                        if val.eq_ignore_ascii_case("yolo") {
                            return "bypass".to_string();
                        }
                        return "ask".to_string();
                    }
                }
                "--permission-mode" => {
                    if let Some(&val) = strs.get(i + 1) {
                        if val.eq_ignore_ascii_case("bypasspermissions")
                            || val.eq_ignore_ascii_case("dontask")
                            || val.eq_ignore_ascii_case("dangerous")
                        {
                            return "bypass".to_string();
                        }
                        if val.eq_ignore_ascii_case("auto") {
                            return "auto".to_string();
                        }
                        return "ask".to_string();
                    }
                }
                _ => {
                    if let Some(val) = arg.strip_prefix("--approval-mode=") {
                        return if val.eq_ignore_ascii_case("yolo") {
                            "bypass".to_string()
                        } else {
                            "ask".to_string()
                        };
                    }
                }
            }
        }
    }

    match agent {
        "omp" | "pi" => "bypass".to_string(),
        "" => String::new(),
        _ => "ask".to_string(),
    }
}

pub(crate) fn derive_workspace_label(where_str: &str, cwd: &str, home: Option<&Path>) -> String {
    let trimmed_where = where_str.trim();
    if !trimmed_where.is_empty() {
        if let Some((prefix, _)) = trimmed_where.split_once('/') {
            let p = prefix.trim();
            if !p.is_empty() {
                return p.to_string();
            }
        }
        return trimmed_where.to_string();
    }

    let trimmed_cwd = cwd.trim().trim_end_matches(['/', '\\']);
    if !trimmed_cwd.is_empty() {
        if let Some(h) = home {
            if Path::new(trimmed_cwd) == h {
                return "~".to_string();
            }
        }
        if let Some(base) = trimmed_cwd.rsplit(['/', '\\']).next() {
            if !base.is_empty() {
                return base.to_string();
            }
        }
    }

    "default".to_string()
}

fn build_agent_argv(
    agent: &str,
    model: Option<&str>,
    effort: Option<&str>,
    perm_mode: Option<&str>,
) -> Vec<String> {
    let kind = agent.trim().to_ascii_lowercase();
    if kind.is_empty() || kind == "shell" {
        return Vec::new();
    }

    let mut argv = vec![kind.clone()];

    if let Some(mode) = perm_mode.map(str::trim).filter(|s| !s.is_empty()) {
        match mode.to_ascii_lowercase().as_str() {
            "bypass" => match kind.as_str() {
                "claude" | "agy" => argv.push("--dangerously-skip-permissions".to_string()),
                "codex" => argv.push("--dangerously-bypass-approvals-and-sandbox".to_string()),
                "omp" => argv.push("--auto-approve".to_string()),
                "pi" => argv.push("--approve".to_string()),
                "opencode" => argv.push("--auto".to_string()),
                "grok" => argv.push("--always-approve".to_string()),
                "devin" => {
                    argv.push("--permission-mode".to_string());
                    argv.push("dangerous".to_string());
                }
                _ => {}
            },
            "ask" => {
                if kind == "omp" {
                    argv.push("--approval-mode".to_string());
                    argv.push("always-ask".to_string());
                }
            }
            _ => {}
        }
    }

    if let Some(m) = model.map(str::trim).filter(|s| !s.is_empty()) {
        match kind.as_str() {
            "codex" | "grok" => {
                argv.push("-m".to_string());
                argv.push(m.to_string());
            }
            _ => {
                argv.push("--model".to_string());
                argv.push(m.to_string());
            }
        }
    }

    if let Some(e) = effort.map(str::trim).filter(|s| !s.is_empty()) {
        match kind.as_str() {
            "claude" | "agy" => {
                argv.push("--effort".to_string());
                argv.push(e.to_string());
            }
            "codex" => {
                argv.push("-c".to_string());
                argv.push(format!("model_reasoning_effort={e}"));
            }
            "pi" | "omp" => {
                argv.push("--thinking".to_string());
                argv.push(e.to_string());
            }
            "grok" => {
                argv.push("--reasoning-effort".to_string());
                argv.push(e.to_string());
            }
            _ => {}
        }
    }

    argv
}

/// The flags that add `instructions`, and the `note` Karas itself has for an agent, to its system
/// prompt.
fn instruction_args(agent: &str, instructions: &str, note: &str) -> Result<Vec<String>> {
    let text = instructions.trim();
    let agent = agent.trim().to_ascii_lowercase();
    if !matches!(agent.as_str(), "omp" | "pi" | "claude") {
        if !text.is_empty() {
            bail!("{agent} can't be started with instructions");
        }
        if agent == "codex" && !note.is_empty() && !codex_has_instructions() {
            // A JSON string is a TOML string too.
            return Ok(vec!["-c".to_string(), format!("developer_instructions={}", json!(note))]);
        }
        return Ok(Vec::new());
    }
    let prompt = [text, note].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>();
    if prompt.is_empty() {
        return Ok(Vec::new());
    }
    let mut prompt = prompt.join("\n\n");
    // omp only tells the core how to start it again if no argument has several lines. In a file it
    // would replace `@path` with what is there.
    if agent == "omp" && !prompt.contains('@') {
        match hooks::kept_note(&prompt) {
            Ok(path) => prompt = path,
            Err(err) => log::warn!("omp can't be started again by the core: {err:#}"),
        }
    }
    Ok(vec!["--append-system-prompt".to_string(), prompt])
}

/// The user's own Codex instructions, which ours would replace.
fn codex_has_instructions() -> bool {
    let home = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".codex")));
    home.and_then(|h| std::fs::read_to_string(h.join("config.toml")).ok())
        .is_some_and(|text| text.lines().any(|l| l.trim_start().starts_with("developer_instructions")))
}

pub(crate) fn detect_installed_agents() -> Vec<String> {
    let search_dirs = augmented_path_dirs();
    let mut found = Vec::new();
    for &cli in KNOWN_AGENT_CLIS {
        if find_executable_in_dirs(cli, &search_dirs).is_some() {
            found.push(cli.to_string());
        }
    }
    found
}

pub(crate) fn augmented_path_dirs() -> Vec<PathBuf> {
    let mut dirs_out = Vec::new();
    let mut seen = HashSet::new();

    let mut push_dir = |p: PathBuf| {
        if seen.insert(p.clone()) {
            dirs_out.push(p);
        }
    };

    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            if !dir.as_os_str().is_empty() {
                push_dir(dir);
            }
        }
    }

    for sys in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"] {
        push_dir(PathBuf::from(sys));
    }

    if let Some(home) = dirs::home_dir() {
        for rel in [
            ".local/bin",
            ".bun/bin",
            ".cargo/bin",
            ".npm-global/bin",
            ".volta/bin",
            ".antigravity/bin",
            "bin",
        ] {
            push_dir(home.join(rel));
        }

        let nvm_versions = home.join(".nvm/versions/node");
        if let Ok(entries) = std::fs::read_dir(&nvm_versions) {
            let mut version_bins: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|de| de.path().join("bin")))
                .collect();
            version_bins.sort();
            version_bins.reverse();
            for bin in version_bins {
                push_dir(bin);
            }
        }
    }

    dirs_out
}

pub(crate) fn find_executable_in_dirs(name: &str, dirs_list: &[PathBuf]) -> Option<PathBuf> {
    if name == "agy" {
        if let Ok(explicit) = std::env::var("AGY_BIN") {
            let p = PathBuf::from(explicit.trim());
            if is_executable_file(&p) {
                return Some(p);
            }
        }
    }
    for dir in dirs_list {
        let cand = dir.join(name);
        if is_executable_file(&cand) {
            return Some(cand);
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

pub(crate) fn expand_tilde(raw: &str, home: Option<&Path>) -> PathBuf {
    if let Some(h) = home {
        if raw == "~" {
            return h.to_path_buf();
        }
        if let Some(rest) = raw.strip_prefix("~/") {
            return h.join(rest);
        }
    }
    PathBuf::from(raw)
}

fn first_non_empty(candidates: &[&str]) -> String {
    for &c in candidates {
        let t = c.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    String::new()
}

fn local_host_name() -> String {
    if let Ok(h) = std::env::var("HOSTNAME") {
        let t = h.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    std::process::Command::new("hostname")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "localhost".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_the_core_starts_an_agent_from_is_not_all_that_is_left_of_it() {
        let asleep = |argv: Value| {
            let terminal = json!({
                "address": "t1",
                "labels": { "karas.session": "omp:id:s1" },
                "foreground": { "name": "zsh", "argv": argv },
            });
            parse_terminal_pane(&terminal, None).unwrap().asleep
        };
        assert!(asleep(json!(["/bin/zsh", "-l"])));
        let script = "exec \"$1\" __resume \"$2\" --first";
        assert!(!asleep(json!(["/bin/zsh", "-lic", script, "/bin/zsh", "/hc", "/resume-1.json"])));
    }

    #[test]
    fn reads_how_long_a_process_runs() {
        assert_eq!(seconds_of("   00:07\n"), Some(7));
        assert_eq!(seconds_of("01:02:03"), Some(3723));
        assert_eq!(seconds_of("5-16:55:51"), Some(5 * 86_400 + 60_951));
        assert_eq!(seconds_of(""), None);
    }

    #[test]
    fn a_session_knows_all_it_was_started_from() {
        let terminal = |address: &str, parent: Value, state: &str| {
            json!({ "address": address, "parent": parent, "state": state })
        };
        let terminals = [
            terminal("t1", Value::Null, "live"),
            // Over by now, but what it started goes on.
            terminal("t2", json!("t1"), "finished"),
            terminal("t3", json!("t2"), "live"),
            terminal("t4", json!("t5"), "live"),
            terminal("t5", json!("t4"), "live"),
        ];
        let panes = snapshot_of(&terminals, &Value::Null, Vec::new()).panes;
        let of = |address: &str| &panes.iter().find(|p| p.address == address).unwrap().started_by;
        assert!(of("t1").is_empty());
        assert_eq!(*of("t3"), ["t2", "t1"]);
        assert_eq!(*of("t4"), ["t5", "t4"]);
    }

    #[test]
    fn encode_and_decode_frames_roundtrip_and_partial_tail() {
        let f1 = encode_frame(0, FRAME_DATA, b"hello");
        let f2 = encode_frame(7, FRAME_CREDIT, &256u32.to_le_bytes());
        let f3 = encode_frame(7, FRAME_CLOSE, &[]);

        let mut stream = Vec::new();
        stream.extend_from_slice(&f1);
        stream.extend_from_slice(&f2);
        stream.extend_from_slice(&f3);
        // Append partial header/payload of a 4th frame
        let f4 = encode_frame(9, FRAME_DATA, b"partial-payload");
        stream.extend_from_slice(&f4[..FRAME_HEADER_LEN + 4]);

        let (frames, consumed) = decode_frames(&stream);
        assert_eq!(frames.len(), 3);
        assert_eq!(consumed, f1.len() + f2.len() + f3.len());
        assert_eq!(
            frames[0],
            CoreFrame {
                channel: 0,
                frame_type: FRAME_DATA,
                payload: b"hello".to_vec()
            }
        );
        assert_eq!(
            frames[1],
            CoreFrame {
                channel: 7,
                frame_type: FRAME_CREDIT,
                payload: 256u32.to_le_bytes().to_vec()
            }
        );
        assert_eq!(
            frames[2],
            CoreFrame {
                channel: 7,
                frame_type: FRAME_CLOSE,
                payload: Vec::new()
            }
        );

        // Append rest of f4 and decode remaining tail
        let mut tail = stream[consumed..].to_vec();
        tail.extend_from_slice(&f4[FRAME_HEADER_LEN + 4..]);
        let (frames2, consumed2) = decode_frames(&tail);
        assert_eq!(frames2.len(), 1);
        assert_eq!(consumed2, f4.len());
        assert_eq!(frames2[0].channel, 9);
        assert_eq!(frames2[0].payload, b"partial-payload");
    }

    #[test]
    fn attach_session_keeps_replies_apart_from_typing_and_reports_foreign_sizes() {
        use std::os::unix::net::UnixListener;

        fn next_frame(s: &mut UnixStream) -> CoreFrame {
            let mut buf = vec![0u8; FRAME_HEADER_LEN];
            s.read_exact(&mut buf).unwrap();
            let len = u32::from_le_bytes([buf[5], buf[6], buf[7], buf[8]]) as usize;
            buf.resize(FRAME_HEADER_LEN + len, 0);
            s.read_exact(&mut buf[FRAME_HEADER_LEN..]).unwrap();
            decode_frames(&buf).0.remove(0)
        }
        /// Answers hello and terminal.attach; returns the connection and its attach params.
        fn serve(listener: &UnixListener, channel: u32) -> (UnixStream, Value) {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut b = [0u8; 1];
            while b[0] != b'\n' {
                s.read_exact(&mut b).unwrap();
            }
            s.write_all(b"{\"id\":0,\"result\":{\"framed\":true}}\n").unwrap();
            let mut req: Value = serde_json::from_slice(&next_frame(&mut s).payload).unwrap();
            let params = req["params"].take();
            let reply = json!({"id": 1, "result": {
                "channel": channel,
                "automatic_input": true,
                "resize_notifications": params["observe"],
            }});
            s.write_all(&encode_frame(0, FRAME_DATA, reply.to_string().as_bytes()))
                .unwrap();
            (s, params)
        }

        let path = std::env::temp_dir().join(format!("karas-{}.sock", uuid::Uuid::new_v4()));
        let listener = UnixListener::bind(&path).unwrap();
        let session = AttachSession::attach(&path, "t1", 100, 30, 50).unwrap();
        session.write_automatic(b"\x1b[?1;2c");
        session.write_input(b"x");

        let (mut input, params) = serve(&listener, 3);
        assert_eq!(params["observe"], false);
        let reply = next_frame(&mut input);
        assert_eq!((reply.channel, reply.frame_type), (3, FRAME_AUTOMATIC_INPUT));
        let typed = next_frame(&mut input);
        assert_eq!((typed.frame_type, &typed.payload[..]), (FRAME_DATA, &b"x"[..]));

        let (mut display, params) = serve(&listener, 4);
        assert_eq!(params["observe"], true);
        display
            .write_all(&encode_frame(4, FRAME_RESIZE, &[60, 0, 20, 0]))
            .unwrap();
        display.write_all(&encode_frame(4, FRAME_DATA, b"paint")).unwrap();
        let events: Vec<_> = (0..3)
            .map(|_| session.rx.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect();
        assert_eq!(
            events,
            [
                AttachEvent::Resize(100, 30),
                AttachEvent::Resize(60, 20),
                AttachEvent::Data(b"paint".to_vec()),
            ]
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn encode_credit_frame_uses_little_endian() {
        let credit = encode_credit_frame(5, 4096);
        assert_eq!(&credit[0..4], &5u32.to_le_bytes());
        assert_eq!(credit[4], FRAME_CREDIT);
        assert_eq!(&credit[9..13], &4096u32.to_le_bytes());
    }

    #[test]
    fn display_agent_prefers_omp_over_pi_session_agent() {
        let pane = HerdrPane {
            agent: "omp".to_string(),
            session_agent: "pi".to_string(),
            ..Default::default()
        };
        assert_eq!(pane.display_agent(), "omp");

        let claude_pane = HerdrPane {
            agent: String::new(),
            session_agent: "claude".to_string(),
            ..Default::default()
        };
        assert_eq!(claude_pane.display_agent(), "claude");
    }

    #[test]
    fn conversation_title_precedence() {
        let mut pane = HerdrPane {
            address: "t6".to_string(),
            agent: "omp".to_string(),
            title: "window title".to_string(),
            label: "custom label".to_string(),
            turn_title: "Fix GPUI layout".to_string(),
            ..Default::default()
        };
        assert_eq!(pane.conversation_title(), "Fix GPUI layout");
        pane.named = "My name".to_string();
        assert_eq!(pane.conversation_title(), "My name");
        pane.named.clear();
        pane.turn_title.clear();
        assert_eq!(pane.conversation_title(), "custom label");
        pane.label.clear();
        assert_eq!(pane.conversation_title(), "window title");
        pane.title.clear();
        assert_eq!(pane.conversation_title(), "omp");
        pane.agent.clear();
        assert_eq!(pane.conversation_title(), "t6");
    }

    #[test]
    fn conversation_title_strips_pi_prompt_and_spinners_while_keeping_emojis() {
        assert_eq!(
            strip_title_lead("π .: 🐙 ALMA: 优化侧边栏和对话顶部菜单样式"),
            "🐙 ALMA: 优化侧边栏和对话顶部菜单样式"
        );
        assert_eq!(strip_title_lead("π ⠴ Build Karas"), "Build Karas");
        assert_eq!(strip_title_lead("✳ 🏷 LLM: 理解 LLM"), "🏷 LLM: 理解 LLM");
        assert_eq!(strip_title_lead("π> Fix sidebar"), "Fix sidebar");
        assert_eq!(strip_title_lead(".: 🔑 LARK: test"), "🔑 LARK: test");
        // omp's mark for a session that waits.
        assert_eq!(strip_title_lead("! 📦 NPM: test"), "📦 NPM: test");
    }

    #[test]
    fn parse_live_terminal_json_extracts_all_fields() {
        let raw = json!({
            "address": "t6",
            "cols": 108,
            "rows": 34,
            "created_ms": 1798083754653_i64,
            "status_ms": 1798383975603_i64,
            "cwd": "/Users/rinai/project",
            "state": "live",
            "title": "π ⠴ Build Karas",
            "status": {
                "app": "omp",
                "state": "working"
            },
            "foreground": {
                "name": "omp",
                "cwd": "/Users/rinai/project",
                "argv": ["/opt/homebrew/bin/omp", "--restore", "/Users/rinai/.omp/agent/sessions/-project/2026-12-25_01a2ab0a.jsonl"]
            },
            "labels": {
                "karas.session": "omp:id:01a2ab0a-e955-7240-8e2a-ac16f356d501",
                "herdr.space": "sp3f0a",
                "herdr.tab": "tbbfb2",
                "where": "project / 1"
            }
        });
        let pane = parse_terminal_pane(&raw, None).expect("live terminal should parse");
        assert_eq!(pane.id, "hc:t6");
        assert_eq!(pane.address, "t6");
        assert_eq!(pane.agent, "omp");
        assert_eq!(pane.session_agent, "omp");
        assert_eq!(pane.session_id, "01a2ab0a-e955-7240-8e2a-ac16f356d501");
        assert_eq!(pane.workspace_id, "hc:sp3f0a");
        assert_eq!(pane.workspace_label, "project");
        assert_eq!(pane.tab_id, "hc:tbbfb2");
        assert_eq!(pane.status, "working");
        assert_eq!(pane.cols, 108);
        assert_eq!(pane.rows, 34);
        assert_eq!(pane.last_active_ms, 1798383975603);
    }

    #[test]
    fn the_session_an_agent_has_open_counts_more_than_its_label() {
        let root = std::env::temp_dir().join(format!("karas-open-{}", uuid::Uuid::new_v4()));
        let dir = root.join("agent/sessions/-project");
        std::fs::create_dir_all(&dir).unwrap();
        let (before, now) = (uuid::Uuid::new_v4().to_string(), uuid::Uuid::new_v4().to_string());
        let session = |address: &str| {
            let raw = json!({
                "address": address,
                "foreground": { "name": "omp", "argv": ["omp"], "pid": std::process::id() },
                "labels": { "alma.session": format!("omp:id:{before}") }
            });
            parse_terminal_pane(&raw, None).unwrap().session_id
        };
        let name = format!("2026-12-30T06-00-00-000Z_{now}.jsonl");
        let _subagent = std::fs::File::create(dir.join("0-Look_around.jsonl")).unwrap();
        let _elsewhere = std::fs::File::create(root.join(&name)).unwrap();
        assert_eq!(session("t1"), before, "no session is open that could be found by its id");

        let _open = std::fs::File::create(dir.join(&name)).unwrap();
        assert_eq!(session("t1"), now);
        assert_eq!(session("far/t1"), before, "the process is another machine's");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn how_an_agent_was_started_tells_which_conversation_it_goes_on_with() {
        let id = "01a2ab0a-e955-7240-8e2a-ac16f356d501";
        let started = |argv: Value| {
            let pane = parse_terminal_pane(&json!({ "address": "t1", "argv": argv }), None).unwrap();
            (pane.session_id, pane.picks_up)
        };
        assert_eq!(started(json!(["codex", "resume", id])), (id.to_string(), true));
        assert_eq!(started(json!(["codex", "resume", "--last"])), (String::new(), true));
        assert_eq!(started(json!(["codex", "-c", "model=x"])), (String::new(), false));
        assert_eq!(started(json!(["claude", "--continue"])), (String::new(), true));
        // omp says which once it is up.
        assert_eq!(started(json!(["omp", "--continue"])), (String::new(), false));
    }

    #[test]
    fn build_agent_argv_formats_flags_per_agent() {
        assert_eq!(
            build_agent_argv("omp", Some("deepseek/deepseek-flash"), Some("high"), Some("ask")),
            vec![
                "omp",
                "--approval-mode",
                "always-ask",
                "--model",
                "deepseek/deepseek-flash",
                "--thinking",
                "high"
            ]
        );
        assert_eq!(
            build_agent_argv("codex", Some("gpt-5.4"), Some("xhigh"), Some("bypass")),
            vec![
                "codex",
                "--dangerously-bypass-approvals-and-sandbox",
                "-m",
                "gpt-5.4",
                "-c",
                "model_reasoning_effort=xhigh"
            ]
        );
        assert_eq!(
            build_agent_argv("claude", Some("opus"), Some("max"), Some("bypass")),
            vec![
                "claude",
                "--dangerously-skip-permissions",
                "--model",
                "opus",
                "--effort",
                "max"
            ]
        );
        assert!(build_agent_argv("", None, None, None).is_empty());
    }
}
