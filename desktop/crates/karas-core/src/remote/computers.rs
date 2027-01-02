//! The other computers this one may work with, through the Karas there: kept across restarts,
//! connected while Karas runs, and forgotten one by one.
//!
//! It is the counterpart of `phones.rs`, and asks what `desk.rs` answers. Which of it a computer
//! allows is for that computer to say.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, ensure};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::runtime::{Builder, Handle};
use tokio::sync::{Notify, watch};
use tokio::task::AbortHandle;
use tokio::time::{sleep, timeout};

use super::dial::{Call, Caller, Unreached, call, nearby};
use super::pairing::{Binding, Refusal, forget, refresh};
use super::phones::file_name;
use super::streams::Message;
use crate::herdr::HerdrPane;
use crate::system::config::{karas_config_dir, write_file_atomic};
use crate::system::i18n::{Lang, Trouble};
use crate::system::lock::Lock;
use crate::work::{Line, Off, Why};

const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(10);
/// The other Karas has to answer the first request within this.
const GREET_WITHIN: Duration = Duration::from_secs(12);
/// How long a way without the relay may take once the computer has told of one.
const TRY_NEW_WITHIN: Duration = Duration::from_millis(1500);
const ANSWER_LIMIT: Duration = Duration::from_secs(60);
const FILE_LIMIT: Duration = Duration::from_secs(600);
/// How much of a file goes in one message, so that others get through between them.
const PIECE: usize = 256 * 1024;
/// A token that runs out sooner than this is renewed first.
const TOKEN_MARGIN_MS: i64 = 60_000;

pub fn computers_dir() -> PathBuf {
    karas_config_dir().join("computers")
}

/// How it is with a computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// For the first time since Karas was opened.
    Connecting,
    /// `direct`: without the relay.
    Online { direct: bool },
    /// It is tried again and again.
    Offline { since_ms: i64, why: Unreached },
    /// It takes nothing from here anymore. Only a new pairing helps.
    Over { since_ms: i64 },
}

impl Reach {
    pub fn is_online(self) -> bool {
        matches!(self, Self::Online { .. })
    }
}

/// A computer as the settings and the sidebar show it.
#[derive(Debug, Clone)]
pub struct Computer {
    pub id: String,
    /// What the addresses of its sessions begin with. No two have the same.
    pub name: String,
    pub relay: String,
    pub reach: Reach,
    /// As it was told last, also while the computer can't be reached.
    pub home: Arc<Home>,
}

impl Computer {
    pub(super) fn line(&self) -> Line {
        match (self.reach, self.cut_off()) {
            (_, Some(off)) => Line::Off(off),
            (Reach::Connecting, None) => Line::Connecting,
            (_, None) => Line::Connected,
        }
    }

    /// Since when nothing is known of what happens there, and why.
    pub fn cut_off(&self) -> Option<Off> {
        match self.reach {
            Reach::Offline { since_ms, why } => Some(Off { since_ms, why: Why::Lost(why.to_string()) }),
            Reach::Over { since_ms } => Some(Off { since_ms, why: Why::NeedsLogin }),
            Reach::Connecting | Reach::Online { .. } => None,
        }
    }

    /// Its sessions, as the sidebar here shows them.
    pub fn panes(&self) -> Vec<HerdrPane> {
        let cut_off = self.cut_off();
        let pane = |told: &Told| HerdrPane { cut_off: cut_off.clone(), ..told.pane(&self.name) };
        self.home.sessions.iter().map(pane).collect()
    }
}

/// What a computer tells of itself, as made in `desk.rs`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Home {
    pub computer: String,
    /// Its sessions can be worked with.
    pub online: bool,
    pub agents: Vec<String>,
    pub folders: Vec<String>,
    pub sessions: Vec<Told>,
}

/// A session of another computer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Told {
    pub id: String,
    pub title: String,
    pub agent: String,
    pub folder: String,
    pub state: String,
    pub error: String,
    pub say: String,
    pub at: i64,
    pub turn: u64,
    pub seen: Option<u64>,
    pub job: String,
    pub domain: String,
}

impl Told {
    /// The session as the sidebar here shows it, among those of the computer called `name`.
    pub fn pane(&self, name: &str) -> HerdrPane {
        let address = format!("{name}/{}", self.id);
        HerdrPane {
            id: format!("hc:{address}"),
            address,
            named: self.title.clone(),
            agent: self.agent.clone(),
            cwd: self.folder.clone(),
            status: match self.state.as_str() {
                "working" => "working",
                "asks" => "blocked",
                _ => "done",
            }
            .into(),
            blocked_kind: if self.state == "asks" { "question".into() } else { String::new() },
            background: usize::from(self.state == "background"),
            error: self.error.clone(),
            say: self.say.clone(),
            last_active_ms: self.at,
            turns: self.turn,
            seen: self.seen,
            job: self.job.clone(),
            domain: self.domain.clone(),
            far: true,
            ..Default::default()
        }
    }
}

/// What the other computer answered instead of doing it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    en: String,
    zh: String,
    /// It may have been done all the same.
    pub(super) unsure: bool,
}

impl Refused {
    pub fn text(&self, lang: Lang) -> &str {
        if lang == Lang::Zh { &self.zh } else { &self.en }
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.en)
    }
}

impl std::error::Error for Refused {}

/// It isn't connected, so nothing was asked.
pub const AWAY: Trouble = Trouble("this computer can't be reached", "连不上这台电脑");
/// It was asked, and the connection was gone before it answered. It may have done it.
pub const UNSURE: Trouble =
    Trouble("the connection was lost before an answer came, it may have been done", "没等到结果就断开了，可能已经生效");

/// A pairing as it is on disk. The file is only for the user to read: it has the keys.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Record {
    /// Empty until it first connected.
    #[serde(default)]
    name: String,
    paired_ms: i64,
    /// Where it can be reached on the same network, as it said last.
    #[serde(default)]
    near: Vec<String>,
    binding: Binding,
}

impl Record {
    /// The id and the name of its computer.
    pub(super) fn who(&self) -> (String, String) {
        (self.binding.peer.device_id.clone(), self.name.clone())
    }
}

/// A pairing, and the file it is kept in until it is undone.
struct Kept {
    dir: PathBuf,
    record: Mutex<Record>,
    /// One at a time: the relay takes each refresh token once.
    renewing: Mutex<()>,
    undone: Mutex<bool>,
}

impl Kept {
    fn change(&self, change: impl FnOnce(&mut Record)) -> Result<()> {
        // Held while it is written, so that it can't come back after it was undone.
        let undone = self.undone.lock();
        ensure!(!*undone, "the pairing was undone");
        let mut record = self.record.lock();
        change(&mut record);
        let name = file_name(&record.binding.peer.device_id);
        write_file_atomic(&self.dir, &name, &serde_json::to_vec(&*record)?)?;
        Ok(())
    }

    /// The pairing, with credentials that are still good. New ones are kept before they are used, as
    /// the old are of no use from then on.
    fn fresh(&self, force: bool) -> Result<Binding> {
        let _turn = self.renewing.lock();
        let mut binding = self.record.lock().binding.clone();
        let until = chrono::Utc::now().timestamp_millis() + TOKEN_MARGIN_MS;
        if force || binding.tokens.access_token_expires_at < until {
            binding.tokens = refresh(&binding)?;
            self.change(|record| record.binding.tokens = binding.tokens.clone())?;
        }
        Ok(binding)
    }
}

struct Entry {
    id: String,
    kept: Arc<Kept>,
    reach: Reach,
    home: Arc<Home>,
    /// What it said last to who asked for the sessions work is handed to.
    at_work: Value,
    /// What requests are made with, while it is connected.
    caller: watch::Sender<Option<Caller>>,
    /// Ends the wait for the next try.
    hurry: Arc<Notify>,
    task: AbortHandle,
}

pub(super) struct Inner {
    dir: PathBuf,
    /// What this computer is called over there.
    name: Mutex<String>,
    entries: Mutex<Vec<Entry>>,
    _lock: Lock,
    changed: Box<dyn Fn() + Send + Sync>,
    connections: Handle,
    /// Ends the thread of the connections when it is dropped.
    _running: tokio::sync::oneshot::Sender<()>,
}

#[derive(Clone)]
pub struct Computers(pub(super) Arc<Inner>);

/// A request that goes on until this is dropped.
pub struct Following {
    task: AbortHandle,
    params: watch::Sender<Value>,
}

impl Following {
    /// Tells it something, such as that more is to be shown. It is also asked with that from now on.
    pub fn say(&self, more: Value) {
        self.params.send_modify(|params| {
            if let (Some(params), Some(more)) = (params.as_object_mut(), more.as_object()) {
                params.extend(more.clone());
            }
        });
    }
}

impl Drop for Following {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Computers {
    /// Connects to the computers whose pairings are in `dir`, unless another Karas does that
    /// already. `changed` is told whenever `list` would say something else, on any thread.
    pub fn open(dir: PathBuf, name: &str, changed: impl Fn() + Send + Sync + 'static) -> Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let lock = Lock::take(&dir.with_extension("lock"))?.context(Trouble(
            "another open Karas is connected to the other computers",
            "另一个打开的 Karas 正连着其他电脑",
        ))?;
        let runtime = Builder::new_current_thread().enable_all().build()?;
        let connections = runtime.handle().clone();
        let (running, ended) = tokio::sync::oneshot::channel::<()>();
        std::thread::Builder::new()
            .name("computers".into())
            .spawn(move || {
                let _ = runtime.block_on(ended);
                runtime.shutdown_background();
            })
            .context("failed to start the thread that talks to other computers")?;
        let computers = Self(Arc::new(Inner {
            dir,
            name: Mutex::new(name.to_string()),
            entries: Mutex::default(),
            _lock: lock,
            changed: Box::new(changed),
            connections,
            _running: running,
        }));
        for record in read_records(&computers.0.dir) {
            computers.start(record);
        }
        {
            let _in = computers.0.connections.enter();
            if let Err(err) = super::work::open(&computers.0.dir, Arc::downgrade(&computers.0)) {
                log::warn!("only the window can work with other computers: {err:#}");
            }
        }
        Ok(computers)
    }

    /// What this computer is called, from its next connection on.
    pub fn call_itself(&self, name: &str) {
        name.clone_into(&mut self.0.name.lock());
    }

    pub fn list(&self) -> Vec<Computer> {
        let entries = self.0.entries.lock();
        let computer = |entry: &Entry| {
            let record = entry.kept.record.lock();
            Computer {
                id: entry.id.clone(),
                name: record.name.clone(),
                relay: record.binding.server.clone(),
                reach: entry.reach,
                home: entry.home.clone(),
            }
        };
        entries.iter().map(computer).collect()
    }

    pub fn add(&self, binding: Binding) -> Result<()> {
        let last = self.0.entries.lock().last().map_or(0, |entry| entry.kept.record.lock().paired_ms);
        let paired_ms = chrono::Utc::now().timestamp_millis().max(last + 1);
        let record = Record { name: String::new(), paired_ms, near: Vec::new(), binding };
        let name = file_name(&record.binding.peer.device_id);
        write_file_atomic(&self.0.dir, &name, &serde_json::to_vec(&record)?)?;
        self.start(record);
        (self.0.changed)();
        Ok(())
    }

    /// Undoes a pairing, whether the relay can be told or not. What runs there goes on. Asks the
    /// relay, so call it off the main thread.
    pub fn remove(&self, id: &str) -> Result<()> {
        let entry = {
            let mut entries = self.0.entries.lock();
            let Some(at) = entries.iter().position(|entry| entry.id == id) else { return Ok(()) };
            let mut undone = entries[at].kept.undone.lock();
            let path = self.0.dir.join(file_name(id));
            std::fs::remove_file(&path)
                .with_context(|| format!("failed to remove {}", path.display()))?;
            *undone = true;
            drop(undone);
            entries.remove(at)
        };
        entry.task.abort();
        entry.caller.send_replace(None);
        (self.0.changed)();
        let binding = entry.kept.record.lock().binding.clone();
        match forget(&binding) {
            // The relay ended it before.
            Err(Refusal::Revoked | Refusal::Unauthorized | Refusal::Refused(404)) | Ok(()) => {}
            Err(why) => log::warn!("a computer is removed here, but the relay wasn't told: {why}"),
        }
        Ok(())
    }

    /// Tries now to connect to one that is gone, instead of in a while.
    pub fn call_now(&self, id: &str) {
        if let Some(entry) = self.0.entries.lock().iter().find(|entry| entry.id == id) {
            entry.hurry.notify_one();
        }
    }

    /// Which computer a session's address is on, and what it is called there.
    pub fn place(&self, address: &str) -> Option<(String, String)> {
        let (name, there) = address.split_once('/')?;
        let entries = self.0.entries.lock();
        let entry = entries.iter().find(|entry| entry.kept.record.lock().name == name)?;
        Some((entry.id.clone(), there.to_string()))
    }

    /// Asks once and waits for the answer. Call it off the main thread.
    pub fn ask(&self, id: &str, method: &str, params: &Value) -> Result<Value> {
        let caller = self.caller(id)?.borrow().clone().ok_or(AWAY)?;
        self.0.connections.block_on(async {
            timeout(ANSWER_LIMIT, answer(&caller, method, params)).await.map_err(|_| anyhow!(UNSURE))?
        })
    }

    /// Puts a file beside a session, and gives its path there. Call it off the main thread.
    pub fn put(&self, id: &str, session: &str, name: &str, bytes: &[u8]) -> Result<String> {
        let caller = self.caller(id)?.borrow().clone().ok_or(AWAY)?;
        let params = json!({ "session": session, "name": name, "size": bytes.len() });
        let put = async {
            let mut asked = caller.open("put", &params);
            for piece in bytes.chunks(PIECE) {
                asked.say(Message::Binary(piece.to_vec()));
            }
            // A file that arrived twice does no harm, so it doesn't matter whether it did.
            let Some(Message::Text(text)) = asked.next().await else { return Err(anyhow!(AWAY)) };
            let put = read_answer(&text)?;
            Ok(put["path"].as_str().context("it gave no path")?.to_string())
        };
        self.0.connections.block_on(async {
            timeout(FILE_LIMIT, put).await.map_err(|_| anyhow!(AWAY))?
        })
    }

    /// Asks for something that is answered with what it is, and then with its bytes. Call it off the
    /// main thread.
    pub fn fetch(&self, id: &str, method: &str, params: &Value) -> Result<(Value, Vec<u8>)> {
        self.exchange(id, method, params, &[], ANSWER_LIMIT)
    }

    /// The same, with bytes that follow the request.
    pub(super) fn exchange(
        &self,
        id: &str,
        method: &str,
        params: &Value,
        input: &[u8],
        limit: Duration,
    ) -> Result<(Value, Vec<u8>)> {
        let lists = method == "work.sessions";
        let caller = self.caller(id)?.borrow().clone();
        let Some(caller) = caller else {
            let entries = self.0.entries.lock();
            let known = entries.iter().find(|entry| lists && entry.id == id).map(|entry| &entry.at_work);
            return Ok((known.filter(|known| !known.is_null()).ok_or(AWAY)?.clone(), Vec::new()));
        };
        let fetch = async {
            let mut asked = caller.open(method, params);
            for piece in input.chunks(PIECE) {
                asked.say(Message::Binary(piece.to_vec()));
            }
            let Some(Message::Text(text)) = asked.next().await else { return Err(anyhow!(UNSURE)) };
            let what = read_answer(&text)?;
            let mut bytes = Vec::new();
            while let Some(Message::Binary(more)) = asked.next().await {
                bytes.extend_from_slice(&more);
            }
            ensure!(what["bytes"].as_u64().unwrap_or(0) == bytes.len() as u64, UNSURE);
            Ok((what, bytes))
        };
        let done = self.0.connections.block_on(async {
            timeout(limit, fetch).await.map_err(|_| anyhow!(UNSURE))?
        })?;
        if lists && let Some(entry) = self.0.entries.lock().iter_mut().find(|entry| entry.id == id) {
            entry.at_work = done.0.clone();
        }
        Ok(done)
    }

    /// Asks for something that goes on, and again whenever the computer is connected anew. `heard`
    /// gets each answer, on the thread of the connections. Nothing more comes once it is refused.
    pub fn follow(
        &self,
        id: &str,
        method: &'static str,
        params: Value,
        mut heard: impl FnMut(Result<Value>) + Send + 'static,
    ) -> Result<Following> {
        let mut callers = self.caller(id)?;
        let (tell, mut told) = watch::channel(params);
        let run = async move {
            loop {
                let caller = callers.borrow_and_update().clone();
                if let Some(caller) = caller {
                    let now = told.borrow_and_update().clone();
                    let mut asked = caller.open(method, &now);
                    loop {
                        tokio::select! {
                            message = asked.next() => match message {
                                Some(Message::Text(text)) => match read_answer(&text) {
                                    Ok(value) => heard(Ok(value)),
                                    Err(err) => return heard(Err(err)),
                                },
                                Some(Message::Binary(_)) => {}
                                None => break,
                            },
                            more = told.changed() => {
                                if more.is_err() {
                                    return;
                                }
                                let more = told.borrow_and_update().to_string();
                                asked.say(Message::Text(more));
                            }
                        }
                    }
                }
                if callers.changed().await.is_err() {
                    return;
                }
            }
        };
        let task = self.0.connections.spawn(run).abort_handle();
        Ok(Following { task, params: tell })
    }

    fn caller(&self, id: &str) -> Result<watch::Receiver<Option<Caller>>> {
        let entries = self.0.entries.lock();
        let entry = entries.iter().find(|entry| entry.id == id).ok_or(AWAY)?;
        Ok(entry.caller.subscribe())
    }

    fn start(&self, record: Record) {
        let id = record.binding.peer.device_id.clone();
        let kept = Arc::new(Kept {
            dir: self.0.dir.clone(),
            record: Mutex::new(record),
            renewing: Mutex::default(),
            undone: Mutex::default(),
        });
        // Its first state must find it here.
        let mut entries = self.0.entries.lock();
        let hurry = Arc::<Notify>::default();
        let keep = stay(Arc::downgrade(&self.0), id.clone(), kept.clone(), hurry.clone());
        let task = self.0.connections.spawn(keep).abort_handle();
        let (caller, _) = watch::channel(None);
        entries.push(Entry { id, kept, reach: Reach::Connecting, home: Arc::default(),
            at_work: Value::Null, caller, hurry, task });
    }
}

pub(super) fn read_records(dir: &Path) -> Vec<Record> {
    let Ok(files) = std::fs::read_dir(dir) else { return Vec::new() };
    let read = |path: PathBuf| -> Option<Record> {
        let read = std::fs::read(&path).map_err(anyhow::Error::from);
        let read = read.and_then(|bytes| Ok(serde_json::from_slice(&bytes)?));
        read.inspect_err(|_| log::warn!("{} isn't a pairing", path.display())).ok()
    };
    let paths = files.flatten().map(|file| file.path());
    let mut records: Vec<Record> =
        paths.filter(|path| path.extension().is_some_and(|ext| ext == "json")).filter_map(read).collect();
    records.sort_by_key(|record| record.paired_ms);
    records
}

fn read_answer(text: &str) -> Result<Value> {
    let mut answer: Value = serde_json::from_str(text)?;
    if let Some(en) = answer["error"].as_str() {
        let zh = answer["zh"].as_str().unwrap_or(en).to_string();
        return Err(Refused { en: en.to_string(), zh, unsure: answer["unsure"] == true }.into());
    }
    Ok(answer["ok"].take())
}

async fn answer(caller: &Caller, method: &str, params: &Value) -> Result<Value> {
    match caller.open(method, params).next().await {
        Some(Message::Text(text)) => read_answer(&text),
        Some(Message::Binary(_)) => Err(anyhow!("it answered with bytes")),
        None => Err(UNSURE.into()),
    }
}

/// Changes what is known of a computer, unless it was removed meanwhile. False if it was.
fn change(inner: &Weak<Inner>, id: &str, change: impl FnOnce(&mut Entry) -> bool) -> bool {
    let Some(inner) = inner.upgrade() else { return false };
    let changed = {
        let mut entries = inner.entries.lock();
        let Some(entry) = entries.iter_mut().find(|entry| entry.id == id) else { return false };
        change(entry)
    };
    if changed {
        (inner.changed)();
    }
    true
}

/// Keeps a computer connected until it takes nothing from here anymore.
async fn stay(inner: Weak<Inner>, id: String, kept: Arc<Kept>, hurry: Arc<Notify>) {
    let mut delay = FIRST_RETRY;
    loop {
        let why = match connect(&inner, &kept).await {
            Ok((call, caller, home)) => {
                delay = FIRST_RETRY;
                let (direct, mut call) = call;
                let on = |entry: &mut Entry| {
                    entry.reach = Reach::Online { direct };
                    entry.home = Arc::new(home);
                    entry.caller.send_replace(Some(caller.clone()));
                    true
                };
                if !change(&inner, &id, on) {
                    return call.abort();
                }
                let follow = follow_home(&inner, &id, &caller);
                tokio::select! { _ = &mut call => {} () = follow => {} }
                call.abort();
                Unreached::Away
            }
            Err(why) => why,
        };
        let now = chrono::Utc::now().timestamp_millis();
        let there = change(&inner, &id, |entry| {
            let since_ms = match entry.reach {
                Reach::Offline { since_ms, .. } | Reach::Over { since_ms } => since_ms,
                _ => now,
            };
            let reach = match why {
                Unreached::Unpaired => Reach::Over { since_ms },
                why => Reach::Offline { since_ms, why },
            };
            entry.caller.send_replace(None);
            std::mem::replace(&mut entry.reach, reach) != reach
        });
        if !there || why == Unreached::Unpaired {
            return;
        }
        tokio::select! { () = sleep(delay) => {} () = hurry.notified() => {} }
        delay = (delay * 2).min(LAST_RETRY);
    }
}

type Connected = ((bool, tokio::task::JoinHandle<()>), Caller, Home);

/// Connects, and says hello. Once it is known where the computer is on the same network, that way
/// takes the place of the relay.
async fn connect(inner: &Weak<Inner>, kept: &Arc<Kept>) -> Result<Connected, Unreached> {
    let (own, near) = {
        let record = kept.record.lock();
        (record.binding.clone(), record.near.clone())
    };
    let renew = kept.clone();
    let first: Call = call(&own, &near, Arc::new(move |force| renew.fresh(force))).await?;
    let mut direct = first.is_direct();
    let (mut caller, mut task) = first.start();
    let name = inner.upgrade().map(|inner| inner.name.lock().clone()).unwrap_or_default();
    let params = json!({ "name": name, "kind": "computer" });
    let hello = timeout(GREET_WITHIN, answer(&caller, "hello", &params)).await;
    let Ok(Ok(hello)) = hello else {
        task.abort();
        return Err(Unreached::Away);
    };
    let told: Vec<String> = serde_json::from_value(hello["direct"].clone()).unwrap_or_default();
    if !direct && let Some(closer) = nearby(&own, &told, TRY_NEW_WITHIN).await {
        task.abort();
        (caller, task) = closer.start();
        direct = true;
    }
    let home = match timeout(GREET_WITHIN, answer(&caller, "home", &json!({}))).await {
        Ok(Ok(home)) => serde_json::from_value::<Home>(home).unwrap_or_default(),
        _ => {
            task.abort();
            return Err(Unreached::Away);
        }
    };
    let called = hello["computer"].as_str().filter(|name| !name.is_empty()).unwrap_or(&home.computer);
    let name = own_name(inner, kept, called);
    if let Err(err) = kept.change(|record| {
        record.near = told;
        if record.name.is_empty() {
            record.name = name;
        }
    }) {
        log::warn!("what is known of a computer isn't kept: {err:#}");
    }
    Ok(((direct, task), caller, home))
}

/// A name no other computer has. Addresses begin with it, so it has no slash and stays as it is.
fn own_name(inner: &Weak<Inner>, kept: &Arc<Kept>, called: &str) -> String {
    let plain: String = called.trim().chars().filter(|c| !c.is_control() && *c != '/').take(40).collect();
    let plain = if plain.is_empty() { "Mac".to_string() } else { plain };
    let Some(inner) = inner.upgrade() else { return plain };
    let entries = inner.entries.lock();
    let others: Vec<String> = entries
        .iter()
        .filter(|entry| !Arc::ptr_eq(&entry.kept, kept))
        .map(|entry| entry.kept.record.lock().name.clone())
        .collect();
    let numbered = (2..).map(|n| format!("{plain} {n}"));
    let mut names = std::iter::once(plain.clone()).chain(numbered);
    names.find(|name| !others.contains(name)).unwrap_or(plain)
}

/// Hears of its sessions until the connection is gone, or it tells no more.
async fn follow_home(inner: &Weak<Inner>, id: &str, caller: &Caller) {
    let mut asked = caller.open("home", &json!({}));
    while let Some(message) = asked.next().await {
        let Message::Text(text) = message else { continue };
        let Ok(home) = read_answer(&text).and_then(|home| Ok(serde_json::from_value::<Home>(home)?)) else {
            return;
        };
        let take = |entry: &mut Entry| {
            let new = *entry.home != home;
            entry.home = Arc::new(home);
            new
        };
        if !change(inner, id, take) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;
    use std::time::Instant;

    use super::super::fake_relay::FakeRelay;
    use super::super::link::Request;
    use super::super::pairing::{Join, Offer, explain};
    use super::super::phones::{Phones, Power, Service};
    use super::*;
    use crate::testing::Folder;

    /// The Karas of the other computer, as far as it matters here. `old` is one from before there
    /// was a way to tell a computer from a phone.
    struct Other {
        old: bool,
        /// How many `watch` are being answered.
        watched: Arc<Mutex<usize>>,
    }

    impl Service for Other {
        fn asked(&self, phones: &Phones, phone: &str, mut request: Request) {
            let (phones, phone, old, watched) = (phones.clone(), phone.to_string(), self.old, self.watched.clone());
            tokio::spawn(async move {
                let Some(Message::Text(text)) = request.next().await else { return };
                let asked: Value = serde_json::from_str(&text).unwrap();
                let phones = Some(phones).filter(|_| asked["method"] == "hello");
                match asked["method"].as_str().unwrap() {
                    "hello" => {
                        let phones = phones.unwrap();
                        let computer = !old && asked["params"]["kind"] == "computer";
                        phones.introduce(&phone, asked["params"]["name"].as_str().unwrap(), computer).unwrap();
                        let mut hello = json!({ "version": "1", "direct": phones.addresses() });
                        if !old {
                            hello["computer"] = json!("mini");
                        }
                        request.say(&json!({ "ok": hello }));
                    }
                    "home" => {
                        let home = json!({ "computer": "mini", "online": true, "sessions": [
                            { "id": "t1", "title": "Shelves", "agent": "omp", "state": "asks", "turn": 3 },
                        ] });
                        request.say(&json!({ "ok": home }));
                        while request.next().await.is_some() {}
                    }
                    "watch" => {
                        *watched.lock() += 1;
                        request.say(&json!({ "ok": asked["params"] }));
                        while let Some(Message::Text(more)) = request.next().await {
                            request.say(&json!({ "ok": serde_json::from_str::<Value>(&more).unwrap() }));
                        }
                        *watched.lock() -= 1;
                    }
                    "hang" => drop(request.next().await),
                    _ => drop(request.say(&json!({ "error": "no", "zh": "不行" }))),
                }
            });
        }
    }

    /// Two computers of which `here` works with `there`, and a relay both know.
    struct Two {
        folder: Folder,
        relay: FakeRelay,
        watched: Arc<Mutex<usize>>,
        there: Option<Phones>,
        here: Computers,
    }

    fn until(what: &str, mut is_so: impl FnMut() -> bool) {
        let start = Instant::now();
        while !is_so() {
            assert!(start.elapsed() < Duration::from_secs(30), "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    impl Two {
        fn new(old: bool) -> Self {
            let (folder, relay, watched) = (Folder::new(), FakeRelay::open(), Arc::<Mutex<usize>>::default());
            let there = Some(Self::karas(&folder, old, &watched));
            let here = Computers::open(folder.join("here"), "studio", || {}).unwrap();
            Self { folder, relay, watched, there, here }
        }

        fn karas(folder: &Folder, old: bool, watched: &Arc<Mutex<usize>>) -> Phones {
            let mut tries = 0;
            loop {
                let other = Arc::new(Other { old, watched: watched.clone() });
                // The one before may still be ending.
                match Phones::open(folder.join("there"), other, || {}) {
                    Ok(phones) => return phones,
                    Err(err) => assert!(tries < 100, "{err:#}"),
                }
                tries += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
        }

        fn there(&self) -> &Phones {
            self.there.as_ref().unwrap()
        }

        /// As the two people do it, with these digits if the right ones aren't entered.
        fn pair(&self, wrong: Option<&str>) -> Result<()> {
            let offer = Offer::make(&self.relay.address, "mini", None)?;
            let join = Join::claim(&offer.invite.code(), "studio")?;
            assert!(offer.is_scanned());
            let never = AtomicBool::new(false);
            let confirmed = offer.confirm(wrong.unwrap_or(&join.digits), &never);
            let joined = join.look();
            self.there().add(confirmed?, &[Power::Jobs])?;
            self.here.add(joined?.unwrap())
        }

        fn only(&self) -> Computer {
            self.here.list().remove(0)
        }

        fn is_online(&self) -> bool {
            self.only().reach.is_online()
        }
    }

    #[test]
    fn a_paired_computer_is_there_with_its_sessions() {
        let two = Two::new(false);
        two.pair(None).unwrap();
        until("it connects", || two.is_online());
        let only = two.only();
        assert_eq!((only.name.as_str(), only.home.sessions.len()), ("mini", 1));
        let pane = only.home.sessions[0].pane(&only.name);
        assert_eq!((pane.address.as_str(), pane.conversation_title().as_str()), ("mini/t1", "Shelves"));
        assert!(pane.needs_attention() && pane.machine() == Some("mini"));
        assert_eq!(two.here.place("mini/t1"), Some((only.id.clone(), "t1".into())));
        // The other one knows who it is, and that no phone is this.
        let known = two.there().list().remove(0);
        assert!(known.computer && known.name == "studio" && known.may(Power::Jobs));
        two.there().allow(&known.id, Power::Jobs, false).unwrap();
        assert!(!two.there().list()[0].may(Power::Jobs));
        let refused = two.here.ask(&only.id, "nothing", &json!({})).unwrap_err();
        assert_eq!(refused.downcast_ref::<Refused>().unwrap().text(Lang::Zh), "不行");
    }

    #[test]
    fn pairing_says_what_went_wrong() {
        let two = Two::new(false);
        let why = |err: anyhow::Error| explain(&err, Lang::Zh).text;
        for no_code in ["", "hello", "me@192.168.1.20", "eyJhIjoxfQ"] {
            assert_eq!(why(Join::claim(no_code, "x").err().unwrap()), "配对码无效", "{no_code}");
        }
        assert!(two.pair(Some("00000000")).is_err());
        assert!(two.here.list().is_empty() && two.there().list().is_empty());
        let offer = Offer::make(&two.relay.address, "mini", None).unwrap();
        let _first = Join::claim(&offer.invite.code(), "a").unwrap();
        assert!(why(Join::claim(&offer.invite.code(), "b").err().unwrap()).contains("已使用"));
        two.relay.fill();
        assert_eq!(why(two.pair(None).unwrap_err()), "中继设备已满");
    }

    #[test]
    fn what_goes_on_is_taken_up_again_once_the_computer_is_back() {
        let mut two = Two::new(false);
        two.pair(None).unwrap();
        until("it connects", || two.is_online());
        let heard = Arc::<Mutex<Vec<Value>>>::default();
        let take = heard.clone();
        let id = two.only().id;
        let following = two
            .here
            .follow(&id, "watch", json!({ "session": "t1", "limit": 60 }), move |value| {
                take.lock().push(value.unwrap());
            })
            .unwrap();
        until("it is answered", || heard.lock().len() == 1);
        following.say(json!({ "limit": 120 }));
        until("it hears more", || heard.lock().len() == 2);

        // Karas is quit there, and opened again.
        two.there = None;
        until("it is gone", || two.only().cut_off().is_some());
        let gone = two.only();
        assert_eq!(gone.home.sessions.len(), 1, "what was there last stays in view");
        assert!(matches!(gone.reach, Reach::Offline { why: Unreached::Away, .. }), "{:?}", gone.reach);
        assert!(two.here.ask(&id, "hello", &json!({})).unwrap_err().is::<Trouble>());
        two.there = Some(Two::karas(&two.folder, false, &two.watched));
        until("it is back", || two.is_online());
        until("it is asked again", || heard.lock().len() >= 3);
        assert_eq!(heard.lock()[2], json!({ "session": "t1", "limit": 120 }));
        drop(following);
        until("nobody is answered anymore", || *two.watched.lock() <= 1);
    }

    #[test]
    fn without_the_relay_it_stays_connected_on_the_same_network() {
        let two = Two::new(false);
        two.pair(None).unwrap();
        until("it connects", || two.is_online());
        let Reach::Online { direct } = two.only().reach else { panic!("it is gone") };
        // A computer in no network at all has no address to tell.
        assert_eq!(direct, !two.there().addresses().is_empty());
        two.relay.set_down(true);
        if direct {
            std::thread::sleep(Duration::from_millis(500));
            assert!(two.is_online() && two.only().cut_off().is_none());
        }
        two.relay.set_down(false);
        until("it is there", || two.is_online());
    }

    #[test]
    fn over_the_relay_it_comes_back_with_it() {
        let two = Two::new(false);
        two.pair(None).unwrap();
        // As from another network, where its addresses lead nowhere.
        let id = two.only().id;
        let binding = two.here.0.entries.lock()[0].kept.record.lock().binding.clone();
        let connections = two.here.0.connections.clone();
        let connect = |near: Vec<String>| {
            let binding = binding.clone();
            connections.block_on(async move {
                let fresh = { let own = binding.clone(); Arc::new(move |_| Ok(own.clone())) };
                let call = call(&binding, &near, fresh).await?;
                let direct = call.is_direct();
                let (caller, task) = call.start();
                let hello = answer(&caller, "hello", &json!({ "name": "s", "kind": "computer" })).await;
                task.abort();
                Ok::<_, Unreached>((direct, hello.is_ok()))
            })
        };
        assert_eq!(connect(vec!["127.0.0.1:1".into()]), Ok((false, true)));
        two.relay.set_down(true);
        assert_eq!(connect(Vec::new()), Err(Unreached::Relay(Refusal::Lost)));
        two.relay.set_down(false);
        until("the other computer is back at the relay", || connect(Vec::new()) == Ok((false, true)));
        let (ours, mut two) = (two.there().list()[0].id.clone(), two);
        two.there = None;
        until("it is gone from the relay", || connect(Vec::new()) == Err(Unreached::Away));
        two.there = Some(Two::karas(&two.folder, false, &two.watched));
        two.there().remove(&ours).unwrap();
        assert_eq!(connect(Vec::new()), Err(Unreached::Unpaired));
        two.here.remove(&id).unwrap();
    }

    #[test]
    fn a_removed_pairing_ends_at_once_on_either_side() {
        let two = Two::new(false);
        two.pair(None).unwrap();
        until("it connects", || two.is_online());
        let ours = two.there().list().remove(0).id;
        two.there().remove(&ours).unwrap();
        until("it is cut off", || !two.is_online());
        until("it knows why", || matches!(two.only().reach, Reach::Over { .. }));
        two.here.remove(&two.only().id).unwrap();
        assert!(two.here.list().is_empty());

        two.pair(None).unwrap();
        until("it connects", || two.is_online());
        two.here.remove(&two.only().id).unwrap();
        assert_eq!(two.relay.members(), 0);
        assert_eq!(std::fs::read_dir(two.folder.join("here")).unwrap().count(), 0);
        until("nobody is connected", || two.there().list()[0].state != super::super::link::State::Connected);
    }

    #[test]
    fn an_answer_that_never_came_is_told_apart_from_a_question_never_asked() {
        let mut two = Two::new(false);
        two.pair(None).unwrap();
        until("it connects", || two.is_online());
        let (here, id) = (two.here.clone(), two.only().id);
        let asking = std::thread::spawn(move || here.ask(&id, "hang", &json!({})));
        std::thread::sleep(Duration::from_millis(300));
        two.there = None;
        let why = |err: anyhow::Error| *err.downcast_ref::<Trouble>().unwrap();
        assert_eq!(why(asking.join().unwrap().unwrap_err()), UNSURE);
        until("it is gone", || !two.is_online());
        assert_eq!(why(two.here.ask(&two.only().id, "hang", &json!({})).unwrap_err()), AWAY);
    }

    #[test]
    fn an_older_karas_can_be_worked_with_too() {
        let two = Two::new(true);
        two.pair(None).unwrap();
        until("it connects", || two.is_online());
        assert_eq!(two.only().name, "mini");
        let known = two.there().list().remove(0);
        assert!(!known.computer && !known.may(Power::Jobs), "what may be a phone runs no jobs");
    }

    #[test]
    fn two_computers_can_work_with_each_other() {
        let (one, other) = (Two::new(false), Two::new(false));
        one.pair(None).unwrap();
        other.pair(None).unwrap();
        // Each direction is a pairing of its own, and ends on its own.
        until("both connect", || one.is_online() && other.is_online());
        one.here.remove(&one.only().id).unwrap();
        assert!(other.is_online());
    }
}
