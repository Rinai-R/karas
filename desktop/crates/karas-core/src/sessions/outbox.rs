//! Messages that wait for their session. There is one queue, which the window and the phones both
//! show and change, and a thread of its own sends from it, whether or not anyone looks.
//!
//! It is on disk, too. After a restart what waits is there, but goes nowhere until someone says so,
//! and what was on its way is said to be uncertain.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, Sender as Wake, channel};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{mpsc, watch};

use crate::herdr::live::Update;
use crate::herdr::{HerdrClient, HerdrPane, Room, RpcError, SESSION_OVER, Stop};
use crate::sessions::arrivals::Went;
use crate::sessions::asks::ASKS;
use crate::sessions::message::{Message, is_media};
use crate::system::config::{karas_config_dir, write_file_atomic};
use crate::system::i18n::{Lang, Trouble};
use crate::system::lock::Lock;

const FILE: &str = "queue.json";
const VERSION: u64 = 1;
/// How long a session that was told something may take to be seen working on it.
const SEEN_WITHIN: Duration = Duration::from_secs(3);
/// A message that takes longer waits for what someone typed in the terminal. It also takes ten seconds
/// until it is clear that an agent doesn't start on one.
const HELD_UP: Duration = Duration::from_secs(12);
/// How long a session that only starts is tried again and again.
const STARTS_WITHIN: Duration = Duration::from_secs(60);
/// How long a phone holds a message it changes without a word from it.
const LEASE: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_millis(200);
/// How many messages of a session are known not to be taken again.
const REMEMBERED: usize = 100;

const GONE: Trouble = Trouble(
    "this message is not in the queue anymore, it may just have been sent",
    "这条消息已经不在队列里了，可能刚刚发出去",
);
const BEING_CHANGED: Trouble =
    Trouble("this message is being edited on another device", "这条消息正在另一台设备上编辑");
const ONLY_THERE: Trouble =
    Trouble("this message can only be edited on the computer", "这条消息只能在电脑上编辑");
const EMPTY: Trouble = Trouble("there is nothing to send", "没有可发的内容");
const PLAIN_TERMINAL: Trouble = Trouble(
    "a plain terminal would run what it is told",
    "这是普通终端，发过去的内容会被当成命令执行",
);
const FILE_GONE: Trouble = Trouble(
    "a file that goes with it is gone. Edit the message to leave it out",
    "它带的附件已经不在了。编辑这条消息，去掉附件后再发",
);
const UNSURE: Trouble = Trouble(
    "it is not known whether this arrived. Look at the conversation before you send it again",
    "不确定有没有送达。先看一下对话里有没有，再决定要不要重发",
);
const OTHER_KARAS: Trouble = Trouble(
    "Another Karas is open. Messages that wait here are lost when this one quits",
    "另一个 Karas 正开着。这里排队的消息在退出后不会保留",
);

/// A file that goes with a message, on the machine of the session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub path: String,
}

/// What a message is made from, if it is more than its words: only the window knows that, and changes
/// it. Phones show, send and remove such a message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Extra {
    /// What lists show in place of the text.
    pub title: String,
    /// Null for what was made on a phone, which can't be changed here.
    pub data: Value,
}

/// Why something didn't work, as it is kept and shown, as a sentence of its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Why {
    pub en: String,
    pub zh: String,
}

impl Why {
    pub fn of(err: &anyhow::Error) -> Self {
        match err.downcast_ref::<Trouble>() {
            Some(trouble) => (*trouble).into(),
            None => Self { en: sentence(&format!("{err:#}")), zh: format!("{err:#}") },
        }
    }

    pub fn in_lang(&self, lang: Lang) -> &str {
        match lang {
            Lang::Zh => &self.zh,
            Lang::En => &self.en,
        }
    }
}

fn sentence(text: &str) -> String {
    let mut rest = text.chars();
    rest.next().map_or_else(String::new, |first| first.to_uppercase().chain(rest).collect())
}

impl std::fmt::Display for Why {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.en)
    }
}

impl std::error::Error for Why {}

impl From<Trouble> for Why {
    fn from(Trouble(en, zh): Trouble) -> Self {
        Self { en: sentence(en), zh: zh.into() }
    }
}

/// A message as the user wrote it. What else the agent has to be told is only added when it goes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Queued {
    /// Whoever wrote it made this, so that it is only taken once however often it comes.
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra: Option<Extra>,
    /// Why it wasn't sent when it was its turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Why>,
    /// It may have arrived, so it only goes again if someone says so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unsure: bool,
    /// Nobody is there to see it, so it isn't added to what someone writes in the terminal, nor typed
    /// into a dialog there, however long that takes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alone: bool,
    /// It doesn't wait for the session to be done, nor for those before it.
    #[serde(skip)]
    pub now: bool,
}

impl Queued {
    pub fn new(text: String, attachments: Vec<Attachment>) -> Self {
        let id = format!("q-{}", uuid::Uuid::new_v4());
        Self { id, text, attachments, ..Self::default() }
    }

    /// As one that was on its way when who sent it was quit.
    pub(crate) fn may_be_there(self) -> Self {
        Self { unsure: true, why: Some(UNSURE.into()), ..self }
    }

    /// Whether the window has what it takes to change it.
    pub fn can_change(&self) -> bool {
        self.extra.as_ref().is_none_or(|extra| !extra.data.is_null())
    }

    fn message(&self, pane: Option<&HerdrPane>) -> Message {
        Message::new(pane, &self.text, self.attachments.iter().map(|a| a.path.clone()).collect())
    }
}

/// One that won't go again under its id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Done {
    pub id: String,
    /// Otherwise it was removed.
    pub sent: bool,
    /// Not known after a restart.
    #[serde(skip)]
    pub went: Option<Went>,
}

/// Who does something about a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Editor {
    Window,
    Phone,
}

/// A phone changes a message where it waits. The window takes it out of the queue.
#[derive(Debug, Clone)]
struct Edit {
    id: String,
    /// A phone may be gone without a word.
    until: Instant,
}

/// What a message that is on its way waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slow {
    /// Its agent was quit, or only starts.
    Wakes,
    /// herdr-core lets a person finish what they are typing in the terminal first.
    Draft,
}

impl Slow {
    pub fn why(self) -> Trouble {
        match self {
            Self::Wakes => Trouble("Waiting for the agent to start", "正在唤醒智能体，启动后就发"),
            Self::Draft => Trouble(
                "Waiting for the text typed in the computer's terminal to be sent or cleared",
                "电脑终端里有没写完的内容，等它空出来",
            ),
        }
    }
}

/// Whether the user is done with a session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum End {
    #[default]
    None,
    /// It is told to end, and gets nothing more unless it doesn't.
    Asked,
    Over,
}

/// What a session has to be told.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Line {
    waiting: Vec<Queued>,
    /// It was stopped, or didn't take a message, while others waited. Those wait on until someone
    /// says so.
    held: bool,
    /// The one from here that is on its way.
    sending: Option<Queued>,
    done: Vec<Done>,
    /// Those with more to them than text that arrived, until the window has taken note of them.
    #[serde(skip)]
    arrived: Vec<Queued>,
    #[serde(skip)]
    edits: Vec<Edit>,
    /// How many messages are on their way, those from elsewhere included, and since when.
    #[serde(skip)]
    under_way: usize,
    /// Each takes one of those back.
    #[serde(skip)]
    stops: Vec<Stop>,
    #[serde(skip)]
    since: Option<Instant>,
    /// Since when the session was seen to only start.
    #[serde(skip)]
    starts: Option<Instant>,
    #[serde(skip)]
    slow: Option<Slow>,
    /// The turn it was in when it was last told something, and until when to wait for it to be
    /// seen working.
    #[serde(skip)]
    told: Option<(u64, Instant)>,
    /// It wasn't free though it seemed so, and is only looked at again then.
    #[serde(skip)]
    again: Option<Instant>,
    #[serde(skip)]
    end: End,
}

impl Line {
    /// The session has something to do that its status may not show yet.
    fn is_told(&self, pane: Option<&HerdrPane>) -> bool {
        let unseen = |(turn, until): (u64, Instant)| {
            Instant::now() < until && pane.is_some_and(|pane| pane.turns <= turn)
        };
        self.under_way > 0 || self.told.is_some_and(unseen)
    }

    fn is_free(&self, pane: &HerdrPane) -> bool {
        self.waiting.is_empty() && !self.is_told(Some(pane)) && self.end == End::None
    }

    fn is_edited(&self, id: &str) -> bool {
        self.edits.iter().any(|edit| edit.id == id)
    }

    /// Whether someone else changes it than `by`.
    fn is_taken(&self, id: &str, by: Editor) -> bool {
        by == Editor::Window && self.is_edited(id)
    }

    fn knows(&self, id: &str) -> bool {
        self.waiting.iter().chain(&self.sending).any(|q| q.id == id)
            || self.done.iter().any(|done| done.id == id)
    }

    fn at(&self, id: &str) -> Result<usize> {
        self.waiting.iter().position(|q| q.id == id).context(GONE)
    }

    /// Which one goes next to `pane`. One that is being changed waits, and so do those behind it.
    fn next(&self, pane: &HerdrPane) -> Option<usize> {
        let rests = self.again.is_some_and(|again| Instant::now() < again);
        if asks(pane) || self.under_way > 0 || rests || self.end != End::None {
            return None;
        }
        let free = |q: &Queued| !self.is_edited(&q.id);
        if let Some(at) = self.waiting.iter().position(|q| q.now && free(q)) {
            return Some(at);
        }
        // A session that failed is free: a message is what gets it going again.
        if self.held || pane.is_working() || self.is_told(Some(pane)) {
            return None;
        }
        let at = self.waiting.iter().position(|q| !q.unsure)?;
        free(&self.waiting[at]).then_some(at)
    }

    fn finish(&mut self, id: String, sent: bool, went: Option<Went>) {
        self.done.push(Done { id, sent, went });
        let extra = self.done.len().saturating_sub(REMEMBERED);
        self.done.drain(..extra);
    }

    fn drop_edit(&mut self, id: &str) {
        self.edits.retain(|edit| edit.id != id);
    }

    fn settle(&mut self) {
        self.edits.retain(|edit| self.waiting.iter().any(|q| q.id == edit.id));
        self.held &= !self.waiting.is_empty();
    }
}

/// It asks something, so a message would be taken for the answer.
pub(crate) fn asks(pane: &HerdrPane) -> bool {
    pane.needs_attention() && pane.error.is_empty()
}

/// The queue of one session, as it is shown.
#[derive(Debug, Clone, Default)]
pub struct View {
    pub waiting: Vec<Queued>,
    pub held: bool,
    pub sending: Option<Queued>,
    /// Those that arrived with [`Event::Arrived`] still on its way to the window.
    pub arrived: Vec<Queued>,
    /// What the one on its way waits for, if it takes long, or the next one if it has to be tried again.
    pub slow: Option<Slow>,
    pub done: Vec<Done>,
    /// Those that are being changed on a phone.
    pub edited: Vec<String>,
}

/// What the window has to do something about.
#[derive(Debug)]
pub enum Event {
    /// Something else is to be shown.
    Changed,
    /// A message from the queue is on its way.
    Went { address: String, id: String, went: Went },
    Arrived { address: String, message: Queued },
    /// It is first in line again, and nothing goes on by itself. `unsure`: it may have arrived.
    Back { address: String, id: String, err: anyhow::Error, unsure: bool },
}

pub type Events = mpsc::UnboundedReceiver<Event>;

#[derive(Default)]
struct State {
    client: Option<HerdrClient>,
    panes: Vec<HerdrPane>,
    lines: BTreeMap<String, Line>,
    /// What the file says.
    kept: Vec<u8>,
}

/// What is on disk.
#[derive(Serialize, Deserialize)]
struct Kept<L> {
    version: u64,
    sessions: L,
}

struct Inner {
    state: Mutex<State>,
    /// Where it is kept, unless another Karas does that or what is there can't be replaced.
    dir: Option<PathBuf>,
    /// It goes before `changed`, whose end tells that it is free.
    _lock: Option<Lock>,
    changed: watch::Sender<u64>,
    events: mpsc::UnboundedSender<Event>,
    wake: Wake<()>,
    trouble: Option<Why>,
}

#[derive(Clone)]
pub struct Outbox(Arc<Inner>);

impl Outbox {
    /// The queue in Karas's folder, and what the window hears of it.
    pub fn open() -> (Self, Events) {
        Self::open_in(&karas_config_dir())
    }

    fn open_in(dir: &Path) -> (Self, Events) {
        let lock = Lock::take(&dir.join("queue.lock"));
        let lock = lock.context("it can't be locked").and_then(|lock| lock.context("another Karas has it"));
        let (dir, lock, lines, trouble) = match lock {
            Ok(lock) => {
                let (lines, trouble) = read(dir);
                // Never over something that is still there and couldn't be read.
                let ours = trouble.is_none() || !dir.join(FILE).exists();
                (ours.then(|| dir.to_path_buf()), Some(lock), lines, trouble)
            }
            Err(err) => {
                log::warn!("the queue isn't kept: {err:#}");
                (None, None, BTreeMap::new(), Some(OTHER_KARAS.into()))
            }
        };
        let (events, told) = mpsc::unbounded_channel();
        let (wake, woken) = channel();
        let inner = Arc::new(Inner {
            state: Mutex::new(State { lines, ..State::default() }),
            dir,
            _lock: lock,
            changed: watch::Sender::new(0),
            events,
            wake,
            trouble,
        });
        let weak = Arc::downgrade(&inner);
        let run = move || {
            let mut rest = Duration::MAX;
            while woken.recv_timeout(rest) != Err(RecvTimeoutError::Disconnected) {
                while woken.try_recv().is_ok() {}
                let Some(inner) = Weak::upgrade(&weak) else { return };
                rest = inner.step();
            }
        };
        if let Err(err) = std::thread::Builder::new().name("outbox".into()).spawn(run) {
            log::error!("nothing that waits is sent: {err}");
        }
        (Self(inner), told)
    }

    /// Why what waits here isn't what was there before, or won't be there later.
    pub fn trouble(&self) -> Option<&Why> {
        self.0.trouble.as_ref()
    }

    /// Whether this is the Karas whose queue is kept, of several that are open with the same folder.
    pub fn is_kept(&self) -> bool {
        self.0._lock.is_some()
    }

    /// Gives the queue as long as someone has it.
    pub(crate) fn downgrade(&self) -> impl Fn() -> Option<Self> + Send + use<> {
        let weak = Arc::downgrade(&self.0);
        move || weak.upgrade().map(Self)
    }

    pub(crate) fn client(&self) -> Option<HerdrClient> {
        self.0.state.lock().client.clone()
    }

    /// Hears what herdr-core tells.
    pub fn take(&self, update: &Update) {
        let mut state = self.0.state.lock();
        match update {
            Update::Connected(client) => state.client = Some(client.clone()),
            Update::Sessions(now) => {
                state.panes.clone_from(&now.panes);
                // What was sent to those that are gone doesn't have to be known anymore.
                let State { panes, lines, .. } = &mut *state;
                lines.retain(|address, line| {
                    !line.waiting.is_empty()
                        || line.sending.is_some()
                        || line.under_way > 0
                        || panes.iter().any(|p| p.address == *address)
                });
            }
            Update::Lost => {
                state.client = None;
                state.panes.clear();
            }
            Update::Doc(_) => return,
        }
        drop(state);
        let _ = self.0.wake.send(());
    }

    /// Tells whenever something here has changed.
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.0.changed.subscribe()
    }

    pub fn view(&self, address: &str) -> View {
        let state = self.0.state.lock();
        let Some(line) = state.lines.get(address) else { return View::default() };
        View {
            waiting: line.waiting.clone(),
            held: line.held,
            sending: line.sending.clone(),
            arrived: line.arrived.clone(),
            slow: line.slow.or(line.starts.map(|_| Slow::Wakes)),
            done: line.done.clone(),
            edited: line.edits.iter().map(|edit| edit.id.clone()).collect(),
        }
    }

    /// The sessions something waits for, and whether it is held.
    pub fn waiting(&self) -> Vec<(String, bool)> {
        let state = self.0.state.lock();
        let waits = state.lines.iter().filter(|(_, line)| !line.waiting.is_empty());
        waits.map(|(address, line)| (address.clone(), line.held)).collect()
    }

    pub fn is_under_way(&self, address: &str) -> bool {
        self.0.state.lock().lines.get(address).is_some_and(|line| line.under_way > 0)
    }

    /// What is on its way to the session is being taken back.
    pub fn is_stopping(&self, address: &str) -> bool {
        self.0.state.lock().lines.get(address).is_some_and(|line| line.stops.iter().any(Stop::is_asked))
    }

    /// The session has something to do that its status may not show yet.
    pub fn is_told(&self, pane: &HerdrPane) -> bool {
        self.0.state.lock().lines.get(&pane.address).is_some_and(|line| line.is_told(Some(pane)))
    }

    /// Nothing waits for the session or is on its way there, so what comes next passes nothing.
    pub fn is_free(&self, pane: &HerdrPane) -> bool {
        self.0.state.lock().lines.get(&pane.address).is_none_or(|line| line.is_free(pane))
    }

    /// Takes a message for the session at `address`, unless it was taken before. It goes when it is
    /// its turn, and past the others only if those are held and the session is free.
    pub fn post(&self, address: &str, mut message: Queued) -> Result<()> {
        ensure!(!message.message(None).is_empty(), EMPTY);
        self.0.change(address, |line, pane| {
            ensure!(line.end != End::Over, SESSION_OVER);
            if !line.knows(&message.id) {
                let free = |p: &HerdrPane| !p.is_working() && !asks(p) && !line.is_told(Some(p));
                message.now = !message.unsure && line.held && pane.is_some_and(free);
                line.waiting.push(message);
            }
            Ok(())
        })
    }

    /// The window has taken note of a message that arrived.
    pub fn note_arrival(&self, address: &str, id: &str) {
        if let Some(line) = self.0.state.lock().lines.get_mut(address) {
            line.arrived.retain(|message| message.id != id);
        }
    }

    /// Has a message go before its turn.
    pub fn send_now(&self, address: &str, id: &str, by: Editor) -> Result<()> {
        self.0.change(address, |line, pane| {
            let went = line.done.iter().any(|done| done.sent && done.id == id);
            if went || line.sending.as_ref().is_some_and(|q| q.id == id) {
                return Ok(());
            }
            let at = line.at(id)?;
            ensure!(!line.is_taken(id, by), BEING_CHANGED);
            ensure!(!pane.is_some_and(asks), ASKS);
            line.drop_edit(id);
            line.waiting[at].now = true;
            Ok(())
        })
    }

    /// Takes a message out of the queue for good. Its files go too, as nobody else has them.
    pub fn remove(&self, address: &str, id: &str, by: Editor) -> Result<()> {
        let (removed, client) = {
            let removed = self.0.change(address, |line, _| {
                let at = line.at(id)?;
                ensure!(!line.is_taken(id, by), BEING_CHANGED);
                let removed = line.waiting.remove(at);
                line.finish(removed.id.clone(), false, None);
                Ok(removed)
            })?;
            (removed, self.0.state.lock().client.clone())
        };
        // One that did arrive may still need them.
        if !removed.unsure {
            discard(client.as_ref(), address, &removed.attachments);
        }
        Ok(())
    }

    /// Takes a message out of the queue for the window to write on, once `keep` has written it down
    /// elsewhere. It can't go meanwhile, and stays if that fails.
    pub fn take_out(
        &self,
        address: &str,
        id: &str,
        keep: impl FnOnce(&Queued) -> Result<()>,
    ) -> Result<Queued> {
        self.0.change(address, |line, _| {
            let at = line.at(id)?;
            ensure!(!line.is_edited(id), BEING_CHANGED);
            keep(&line.waiting[at])?;
            line.finish(id.to_string(), false, None);
            Ok(line.waiting.remove(at))
        })
    }

    /// Holds a message as long as a phone changes it, and gives it. The phone has to ask again and
    /// again.
    pub fn edit(&self, address: &str, id: &str) -> Result<Queued> {
        self.0.change(address, |line, _| {
            let at = line.at(id)?;
            ensure!(line.waiting[at].extra.is_none(), ONLY_THERE);
            line.drop_edit(id);
            line.edits.push(Edit { id: id.to_string(), until: Instant::now() + LEASE });
            Ok(line.waiting[at].clone())
        })
    }

    /// The phone leaves a message as it is.
    pub fn leave(&self, address: &str, id: &str) {
        let left = self.0.change(address, |line, _| {
            line.drop_edit(id);
            Ok(())
        });
        debug_assert!(left.is_ok());
    }

    /// Puts what became of a message on a phone in its place, which is the one with its id.
    pub fn save(&self, address: &str, new: Queued) -> Result<()> {
        ensure!(!new.message(None).is_empty(), EMPTY);
        let kept: HashSet<_> = new.attachments.iter().map(|a| a.path.clone()).collect();
        let old = self.0.change(address, |line, _| {
            let id = new.id.clone();
            let at = line.at(&id)?;
            ensure!(line.waiting[at].extra.is_none(), ONLY_THERE);
            line.drop_edit(&id);
            Ok(std::mem::replace(&mut line.waiting[at], new))
        })?;
        if !old.unsure {
            let dropped: Vec<_> =
                old.attachments.into_iter().filter(|a| !kept.contains(&a.path)).collect();
            let client = self.0.state.lock().client.clone();
            discard(client.as_ref(), address, &dropped);
        }
        Ok(())
    }

    /// Takes back what is on its way to a session, and has what waits wait on until [`Self::resume`].
    /// One that is there already is stopped. False if nothing is on its way.
    pub fn stop(&self, address: &str) -> bool {
        self.hold(address);
        let stops = self.0.state.lock().lines.get(address).map(|line| line.stops.clone());
        let stops = stops.unwrap_or_default();
        stops.iter().for_each(Stop::ask);
        !stops.is_empty()
    }

    /// Has what waits for a session wait on until [`Self::resume`].
    pub fn hold(&self, address: &str) {
        let held = self.0.change(address, |line, _| {
            line.held = true;
            Ok(())
        });
        debug_assert!(held.is_ok());
    }

    pub fn resume(&self, address: &str) {
        let resumed = self.0.change(address, |line, _| {
            line.held = false;
            line.waiting.iter_mut().filter(|q| !q.unsure).for_each(|q| q.why = None);
            Ok(())
        });
        debug_assert!(resumed.is_ok());
    }

    /// Takes a message back that couldn't be sent, for whoever wrote it.
    pub fn take_back(&self, address: &str, id: &str) -> Option<Queued> {
        let taken = self.0.change(address, |line, _| {
            let at = line.at(id)?;
            Ok(line.waiting.remove(at))
        });
        taken.ok()
    }

    /// Ends a session the user is done with, and with it what waits for it, files included. If it
    /// doesn't end, everything waits on. Blocks on the core.
    pub fn close(&self, client: &HerdrClient, address: &str) -> Result<()> {
        let set = |from: End, to: End| {
            let set = self.0.change(address, |line, _| {
                if line.end == from {
                    line.end = to;
                }
                Ok(())
            });
            debug_assert!(set.is_ok());
        };
        set(End::None, End::Asked);
        if let Err(err) = client.kill_terminal(address) {
            // Someone else may have ended it meanwhile.
            set(End::Asked, End::None);
            return Err(err);
        }
        let waited = self.0.change(address, |line, _| {
            line.end = End::Over;
            line.done.clear();
            Ok(std::mem::take(&mut line.waiting))
        })?;
        for message in waited {
            discard(Some(client), address, &message.attachments);
        }
        Ok(())
    }

    /// Forgets what waited for a session that ended by itself. Whoever calls this has it, and its
    /// files.
    pub fn forget(&self, address: &str) {
        let forgotten = self.0.change(address, |line, _| {
            line.waiting.clear();
            Ok(())
        });
        debug_assert!(forgotten.is_ok());
    }

    /// Has the queue of the session at `address` wait for a message that goes there past it.
    pub fn ride(&self, address: &str) -> Ride {
        let stop = self.0.set_out(address, |_| true).unwrap_or_default();
        Ride { inner: self.0.clone(), address: address.to_string(), turn: None, stop }
    }

    /// As [`Self::ride`], but only if the session [is free](Self::is_free). Nothing can come first
    /// after that was looked at.
    pub fn ride_if_free(&self, pane: &HerdrPane) -> Option<Ride> {
        let address = pane.address.clone();
        let stop = self.0.set_out(&address, |line| line.is_free(pane))?;
        Some(Ride { inner: self.0.clone(), address, turn: None, stop })
    }
}

/// A message on its way that isn't from the queue. It has arrived once this is dropped.
pub struct Ride {
    inner: Arc<Inner>,
    address: String,
    turn: Option<u64>,
    stop: Stop,
}

impl Ride {
    /// As [`Message::send`], which blocks.
    pub fn send(&mut self, client: &HerdrClient, message: &Message) -> (Result<u64>, bool) {
        let (sent, pasted) = message.send(client, &self.address, &self.stop);
        self.turn = sent.as_ref().ok().copied();
        (sent, pasted)
    }
}

impl Drop for Ride {
    fn drop(&mut self) {
        let turn = self.turn;
        let landed = self.inner.change(&self.address, |line, _| {
            line.land(turn);
            Ok(())
        });
        debug_assert!(landed.is_ok());
    }
}

impl Line {
    fn land(&mut self, turn: Option<u64>) {
        self.under_way = self.under_way.saturating_sub(1);
        if self.under_way == 0 {
            self.stops.clear();
            (self.since, self.slow) = (None, None);
        }
        if let Some(turn) = turn {
            self.told = Some((turn, Instant::now() + SEEN_WITHIN));
        }
    }
}

enum Trip {
    Arrived(Went),
    /// The session isn't free after all, or someone writes in its terminal.
    NotYet(Option<Slow>),
    /// Pictures and videos may be in the input of the agent already.
    Failed(anyhow::Error, bool),
}

impl Inner {
    /// Changes what a session has to be told, keeps that and tells everyone.
    fn change<R>(
        &self,
        address: &str,
        change: impl FnOnce(&mut Line, Option<&HerdrPane>) -> Result<R>,
    ) -> Result<R> {
        let mut state = self.state.lock();
        let State { panes, lines, .. } = &mut *state;
        let line = lines.entry(address.to_string()).or_default();
        let done = change(line, panes.iter().find(|p| p.address == address));
        line.settle();
        self.keep(&mut state);
        drop(state);
        self.tell();
        done
    }

    fn tell(&self) {
        self.changed.send_modify(|n| *n += 1);
        let _ = self.events.send(Event::Changed);
        let _ = self.wake.send(());
    }

    fn keep(&self, state: &mut State) {
        let Some(dir) = &self.dir else { return };
        let worth = |line: &&Line| {
            !line.waiting.is_empty() || line.sending.is_some() || !line.done.is_empty()
        };
        let sessions: BTreeMap<_, _> = state.lines.iter().filter(|(_, line)| worth(line)).collect();
        let bytes = match serde_json::to_vec(&Kept { version: VERSION, sessions }) {
            Ok(bytes) => bytes,
            Err(err) => return log::error!("the queue isn't kept: {err}"),
        };
        // Logged where it is written, and tried again with the next change.
        if bytes != state.kept && write_file_atomic(dir, FILE, &bytes).is_ok() {
            state.kept = bytes;
        }
    }

    /// Counts a message as on its way, if it `goes`.
    fn set_out(&self, address: &str, goes: impl FnOnce(&Line) -> bool) -> Option<Stop> {
        let mut state = self.state.lock();
        let line = state.lines.entry(address.to_string()).or_default();
        if !goes(line) {
            return None;
        }
        line.under_way += 1;
        let stop = Stop::default();
        line.stops.push(stop.clone());
        line.since.get_or_insert_with(Instant::now);
        drop(state);
        self.tell();
        Some(stop)
    }

    /// Sends every session that is free the next message that waits for it, and gives how long
    /// nothing else has to be done.
    fn step(self: &Arc<Self>) -> Duration {
        let now = Instant::now();
        let mut state = self.state.lock();
        let State { client, panes, lines, .. } = &mut *state;
        let (mut going, mut changed, mut restless) = (Vec::new(), false, false);
        for (address, line) in lines.iter_mut() {
            let edits = line.edits.len();
            line.edits.retain(|edit| now < edit.until);
            changed |= edits != line.edits.len();
            let pane = panes.iter().find(|p| p.address == *address);
            if line.slow.is_none() && line.since.is_some_and(|since| now - since > HELD_UP) {
                line.slow = Some(Slow::Draft);
                changed = true;
            }
            if let (Some(pane), Some(client)) = (pane, client.as_ref())
                && let Some(at) = line.next(pane)
            {
                let message = line.waiting.remove(at);
                line.sending = Some(message.clone());
                line.under_way += 1;
                line.since = Some(now);
                line.slow = (pane.asleep || line.starts.is_some()).then_some(Slow::Wakes);
                let stop = Stop::default();
                line.stops.push(stop.clone());
                going.push((client.clone(), address.clone(), message, stop));
            }
            restless |= !line.waiting.is_empty() || line.under_way > 0;
        }
        if !going.is_empty() {
            // First, or a crash would have it sent twice.
            self.keep(&mut state);
        }
        drop(state);
        changed |= !going.is_empty();
        for (client, address, message, stop) in going {
            let inner = self.clone();
            std::thread::spawn(move || inner.deliver(&client, &address, message, &stop));
        }
        if changed {
            self.changed.send_modify(|n| *n += 1);
            let _ = self.events.send(Event::Changed);
        }
        if restless { TICK } else { Duration::MAX }
    }

    fn deliver(&self, client: &HerdrClient, address: &str, mut message: Queued, stop: &Stop) {
        let trip = self.travel(client, address, &message, stop).unwrap_or_else(|err| Trip::Failed(err, false));
        let (mut event, mut left) = (None, Vec::new());
        let landed = self.change(address, |line, _| {
            line.sending = None;
            if line.end == End::Over {
                line.land(None);
                left = message.attachments;
                return Ok(());
            }
            match trip {
                Trip::Arrived(went) => {
                    line.land(Some(went.turn));
                    line.starts = None;
                    line.finish(message.id.clone(), true, Some(went));
                    line.arrived.extend(message.extra.is_some().then(|| message.clone()));
                    event = Some(Event::Arrived { address: address.to_string(), message });
                }
                Trip::NotYet(slow) => {
                    line.land(None);
                    line.waiting.insert(0, message);
                    line.starts = None;
                    line.slow = slow;
                    line.again = Some(Instant::now() + if slow.is_some() { SEEN_WITHIN } else { TICK });
                }
                Trip::Failed(err, false)
                    if starts(&err)
                        && line.starts.get_or_insert_with(Instant::now).elapsed() < STARTS_WITHIN =>
                {
                    line.land(None);
                    line.waiting.insert(0, message);
                    line.again = Some(Instant::now() + SEEN_WITHIN);
                }
                Trip::Failed(err, pasted) => {
                    line.land(None);
                    line.starts = None;
                    // Those are in the agent's own input already and go with what is sent next.
                    message.attachments.retain(|a| !(pasted && is_media(&a.path)));
                    message.now = false;
                    message.unsure = !is_certain(&err);
                    message.why = Some(if message.unsure { UNSURE.into() } else { Why::of(&err) });
                    let (unsure, id) = (message.unsure, message.id.clone());
                    if message.message(None).is_empty() {
                        line.finish(message.id, false, None);
                    } else {
                        line.waiting.insert(0, message);
                        line.held = true;
                    }
                    event = Some(Event::Back { address: address.to_string(), id, err, unsure });
                }
            }
            Ok(())
        });
        debug_assert!(landed.is_ok());
        discard(Some(client), address, &left);
        if let Some(event) = event {
            let _ = self.events.send(event);
        }
    }

    fn travel(&self, client: &HerdrClient, address: &str, message: &Queued, stop: &Stop) -> Result<Trip> {
        // What was told of it last may be old by now.
        let pane = client.session_at(address)?;
        ensure!(pane.has_agent(), PLAIN_TERMINAL);
        if asks(&pane) || pane.is_working() && !message.now {
            return Ok(Trip::NotYet(None));
        }
        if message.alone && !pane.asleep && client.room_at(address) != Room::Empty {
            return Ok(Trip::NotYet(Some(Slow::Draft)));
        }
        ensure!(are_there(client, &pane, &message.attachments), FILE_GONE);
        let (id, message) = (message.id.clone(), message.message(Some(&pane)));
        let went = Went::now(message.shown(), pane.turns);
        let _ = self.events.send(Event::Went { address: address.to_string(), id, went: went.clone() });
        Ok(match message.send(client, address, stop) {
            (Ok(turn), _) => Trip::Arrived(Went { arrived: Instant::now(), turn, ..went }),
            (Err(err), pasted) => Trip::Failed(err, pasted),
        })
    }
}

/// The core typed nothing, as the agent hasn't come to rest since it was started.
fn starts(err: &anyhow::Error) -> bool {
    err.downcast_ref::<RpcError>()
        .is_some_and(|err| err.kind == "unavailable" && err.message.contains("still starting"))
}

/// Whether it is certain that what was asked, such as to send a message, wasn't done if it failed like
/// this. It isn't if the core was told and then said nothing.
pub fn is_certain(err: &anyhow::Error) -> bool {
    !err.chain().filter_map(|cause| cause.downcast_ref::<std::io::Error>()).any(|io| {
        !matches!(io.kind(), ErrorKind::ConnectionRefused | ErrorKind::NotFound)
    })
}

/// Whether the files are still on the machine of the session. Also true if that can't be told.
fn are_there(client: &HerdrClient, pane: &HerdrPane, files: &[Attachment]) -> bool {
    match pane.machine() {
        _ if files.is_empty() => true,
        None => files.iter().all(|file| Path::new(&file.path).exists()),
        Some(machine) => {
            let paths: Vec<_> = files.iter().map(|file| file.path.as_str()).collect();
            let look = "for f; do [ -e \"$f\" ] || echo gone; done";
            client.run_script(machine, look, &paths).map_or(true, |said| said.is_empty())
        }
    }
}

/// Deletes files that were put beside a session for a message that won't be sent. One the message
/// only points to stays, and what is on another machine goes with its session.
fn discard(client: Option<&HerdrClient>, address: &str, files: &[Attachment]) {
    let folder = client.and_then(|client| client.socket().parent()).map(|dir| dir.join("files"));
    let Some(folder) = folder.filter(|_| !address.contains('/')) else { return };
    for file in files {
        let path = Path::new(&file.path);
        let plain = path.components().all(|part| part != std::path::Component::ParentDir);
        if plain && path.starts_with(folder.join(address)) {
            let _ = fs::remove_file(path);
        }
    }
}

/// What waited when Karas quit. If that can't be read it is put aside, and the user is told where.
fn read(dir: &Path) -> (BTreeMap<String, Line>, Option<Why>) {
    let path = dir.join(FILE);
    let parse = || -> Result<BTreeMap<String, Line>> {
        let bytes = fs::read(&path)?;
        let Kept { version, sessions } = serde_json::from_slice::<Kept<serde_json::Value>>(&bytes)?;
        if version != VERSION {
            bail!("it is of version {version}");
        }
        Ok(serde_json::from_value(sessions)?)
    };
    match parse() {
        Ok(mut lines) => {
            for line in lines.values_mut() {
                if let Some(sending) = line.sending.take() {
                    line.waiting.insert(0, sending.may_be_there());
                }
                line.held = !line.waiting.is_empty();
            }
            (lines, None)
        }
        Err(err) if err.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == ErrorKind::NotFound) => {
            (BTreeMap::new(), None)
        }
        Err(err) => {
            let aside = dir.join(format!("queue-{}.json", chrono::Local::now().format("%Y%m%d-%H%M%S")));
            let place = if fs::rename(&path, &aside).is_ok() { aside } else { path };
            log::warn!("the queue can't be read and is left in {}: {err:#}", place.display());
            let place = place.display();
            let why = Why {
                en: format!("The messages that waited can't be read. They are kept in {place}"),
                zh: format!("上次排队的消息读不出来，原文件留在 {place}"),
            };
            (BTreeMap::new(), Some(why))
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    use serde_json::{Value, json};

    use super::*;
    use crate::herdr::snapshot_of;
    use crate::testing::Folder;

    /// A session of a core that does what the test says, and a queue of its own for it.
    pub(crate) struct Fake {
        pub dir: Folder,
        /// Tells of each queue it opened until that has ended.
        opened: Mutex<Vec<watch::Receiver<u64>>>,
        pub client: HerdrClient,
        pub terminal: Arc<Mutex<Value>>,
        pub typed: Arc<Mutex<Vec<String>>>,
        /// As long as it is locked, messages are held as if someone wrote in the terminal.
        pub draft: Arc<Mutex<()>>,
        /// The core says that the agent hasn't come to rest.
        pub starting: Arc<std::sync::atomic::AtomicBool>,
        /// The core can't end the session.
        pub stays: Arc<std::sync::atomic::AtomicBool>,
    }

    impl Fake {
        pub fn new() -> Self {
            let dir = Folder::new();
            let socket = dir.join("s");
            let listener = UnixListener::bind(&socket).unwrap();
            let terminal = Arc::new(Mutex::new(json!({
                "address": "t1", "agent": "omp", "state": "live", "turn": 0, "status": { "state": "idle" },
            })));
            let fake = Self {
                dir,
                opened: Mutex::default(),
                client: HerdrClient::new(socket),
                terminal,
                typed: Arc::default(),
                draft: Arc::default(),
                starting: Arc::default(),
                stays: Arc::default(),
            };
            let (starting, stays) = (fake.starting.clone(), fake.stays.clone());
            let (terminal, typed, draft) = (fake.terminal.clone(), fake.typed.clone(), fake.draft.clone());
            std::thread::spawn(move || {
                for mut stream in listener.incoming().flatten() {
                    let (terminal, typed, draft) = (terminal.clone(), typed.clone(), draft.clone());
                    let (starting, stays) = (starting.clone(), stays.clone());
                    std::thread::spawn(move || {
                        let mut line = String::new();
                        BufReader::new(stream.try_clone().unwrap()).read_line(&mut line).unwrap();
                        let request: Value = serde_json::from_str(&line).unwrap_or_default();
                        let mut refuse = |kind: &str, message: &str| {
                            let error = json!({ "message": message, "data": { "kind": kind } });
                            let _ = writeln!(stream, "{}", json!({ "id": request["id"], "error": error }));
                        };
                        let on = |flag: &std::sync::atomic::AtomicBool| {
                            flag.load(std::sync::atomic::Ordering::Relaxed)
                        };
                        match request["method"].as_str() {
                            Some("terminal.send") if on(&starting) => {
                                let why = "t1 is still starting: its output has not settled";
                                return refuse("unavailable", why);
                            }
                            Some("terminal.send") => {
                                drop(draft.lock());
                                if terminal.lock()["state"] == "finished" {
                                    return refuse("finished", "t1 has finished");
                                }
                            }
                            Some("terminal.kill") if on(&stays) => {
                                return refuse("unavailable", "t1 can't be ended");
                            }
                            _ => {}
                        }
                        let result = match request["method"].as_str() {
                            Some("terminal.get") => terminal.lock().clone(),
                            Some("terminal.send") => {
                                typed.lock().push(request["params"]["text"].as_str().unwrap().into());
                                let turn = terminal.lock()["turn"].clone();
                                terminal.lock()["status"] = json!({ "state": "working" });
                                json!({ "turn": turn, "started": true, "status": "idle" })
                            }
                            Some("terminal.kill") => {
                                terminal.lock()["state"] = json!("finished");
                                json!({})
                            }
                            _ => return,
                        };
                        let _ = writeln!(stream, "{}", json!({ "id": request["id"], "result": result }));
                    });
                }
            });
            fake
        }

        pub fn open(&self) -> Outbox {
            let (outbox, _) = Outbox::open_in(&self.dir);
            self.opened.lock().push(outbox.changes());
            outbox.take(&Update::Connected(self.client.clone()));
            self.tell(&outbox);
            outbox
        }

        pub fn snapshot(&self) -> crate::herdr::HerdrSnapshot {
            snapshot_of(&[self.terminal.lock().clone()], &Value::Null, Vec::new())
        }

        /// What the file of the queue says.
        pub fn kept(&self) -> String {
            fs::read_to_string(self.dir.join(FILE)).unwrap_or_default()
        }

        /// A file that was put beside the session.
        pub fn put(&self, name: &str) -> Attachment {
            let folder = self.dir.join("files/t1");
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(name), "text").unwrap();
            Attachment { name: name.into(), path: folder.join(name).to_string_lossy().into_owned() }
        }

        pub fn tell(&self, outbox: &Outbox) {
            outbox.take(&Update::Sessions(self.snapshot()));
        }

        pub fn becomes(&self, outbox: &Outbox, state: &str) {
            {
                let mut terminal = self.terminal.lock();
                if terminal["status"]["state"] == "working" && state != "working" {
                    terminal["turn"] = json!(terminal["turn"].as_u64().unwrap() + 1);
                }
                terminal["status"] = match state {
                    "blocked" => json!({ "state": state, "kind": "question" }),
                    _ => json!({ "state": state }),
                };
            }
            self.tell(outbox);
        }

        pub fn typed(&self) -> Vec<String> {
            self.typed.lock().clone()
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            // A queue that is still there would write its file, and the folder with it, once more.
            let since = Instant::now();
            while self.opened.get_mut().iter().any(|changes| changes.has_changed().is_ok()) {
                if since.elapsed() > Duration::from_secs(20) {
                    assert!(std::thread::panicking(), "a queue is still there after its fake");
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    #[track_caller]
    pub(crate) fn until(what: &str, done: impl Fn() -> bool) {
        let since = Instant::now();
        while !done() {
            assert!(since.elapsed() < Duration::from_secs(20), "waited too long for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn rest() {
        std::thread::sleep(Duration::from_millis(700));
    }

    fn message(id: &str, text: &str) -> Queued {
        Queued { id: id.into(), text: text.into(), ..Queued::default() }
    }

    fn texts(outbox: &Outbox) -> Vec<String> {
        outbox.view("t1").waiting.into_iter().map(|q| q.text).collect()
    }

    /// Everything that has to do with a queue ends with it, a moment after it is dropped.
    pub(crate) fn close(outbox: Outbox) {
        let changes = outbox.changes();
        drop(outbox);
        until("it to close", || changes.has_changed().is_err());
    }

    #[test]
    fn a_message_is_only_taken_once_however_often_it_comes() {
        let fake = Fake::new();
        let outbox = fake.open();
        for _ in 0..3 {
            outbox.post("t1", message("a", "hello")).unwrap();
        }
        until("it to go", || outbox.view("t1").done.len() == 1);
        outbox.post("t1", message("a", "hello")).unwrap();
        // One that was removed doesn't come back either.
        fake.becomes(&outbox, "working");
        outbox.post("t1", message("b", "no")).unwrap();
        outbox.remove("t1", "b", Editor::Window).unwrap();
        outbox.post("t1", message("b", "no")).unwrap();
        close(outbox);
        // Nor after a restart.
        let outbox = fake.open();
        outbox.post("t1", message("a", "hello")).unwrap();
        fake.becomes(&outbox, "idle");
        rest();
        assert_eq!(fake.typed(), ["hello"]);
        assert!(texts(&outbox).is_empty());
    }

    #[test]
    fn what_waited_is_held_after_a_restart_and_what_was_on_its_way_is_uncertain() {
        let fake = Fake::new();
        let outbox = fake.open();
        let draft = fake.draft.lock();
        outbox.post("t1", message("a", "on its way")).unwrap();
        until("it to go", || outbox.view("t1").sending.is_some());
        outbox.post("t1", message("b", "waits")).unwrap();
        let mode = fs::metadata(fake.dir.join(FILE)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        // As a crash leaves it.
        let left = fs::read(fake.dir.join(FILE)).unwrap();
        drop(draft);
        until("it to arrive", || outbox.view("t1").sending.is_none());
        close(outbox);
        fs::write(fake.dir.join(FILE), left).unwrap();
        fake.typed.lock().clear();

        fake.terminal.lock()["status"] = json!({ "state": "idle" });
        let outbox = fake.open();
        rest();
        let view = outbox.view("t1");
        assert_eq!((fake.typed().len(), view.held, texts(&outbox)), (0, true, vec![
            "on its way".to_string(),
            "waits".to_string(),
        ]));
        assert_eq!((view.waiting[0].unsure, view.waiting[1].unsure), (true, false));
        outbox.resume("t1");
        until("the other", || fake.typed() == ["waits"]);
        fake.becomes(&outbox, "idle");
        rest();
        assert_eq!((fake.typed().len(), texts(&outbox)), (1, vec!["on its way".to_string()]));
        outbox.send_now("t1", "a", Editor::Window).unwrap();
        until("it to go again", || fake.typed() == ["waits", "on its way"]);
    }

    #[test]
    fn a_queue_that_cannot_be_read_is_put_aside_and_said_to_be() {
        for left in ["{\"version\":1,\"sess", "{\"version\":2,\"sessions\":[\"precious\"]}"] {
            let fake = Fake::new();
            fs::write(fake.dir.join(FILE), left).unwrap();
            let outbox = fake.open();
            let why = outbox.trouble().unwrap().clone();
            let place = why.zh.rsplit("留在 ").next().unwrap();
            assert_eq!(fs::read_to_string(place).unwrap(), left);
            assert!(why.en.contains(place));
            outbox.post("t1", message("a", "hello")).unwrap();
            until("it to go", || fake.typed() == ["hello"]);
        }
    }

    #[test]
    fn a_second_karas_neither_sends_nor_replaces_what_waits_in_the_first() {
        let fake = Fake::new();
        fake.terminal.lock()["status"] = json!({ "state": "working" });
        let first = fake.open();
        first.post("t1", message("a", "hello")).unwrap();
        let second = fake.open();
        assert!(second.trouble().is_some() && texts(&second).is_empty());
        // Which of them may archive goes by that, too.
        assert!(first.is_kept() && !second.is_kept());
        second.post("t1", message("b", "from the second")).unwrap();
        close(second);
        let kept = fs::read_to_string(fake.dir.join(FILE)).unwrap();
        assert!(kept.contains("hello") && !kept.contains("second"), "{kept}");
        fake.becomes(&first, "idle");
        until("it to go", || fake.typed() == ["hello"]);
    }

    #[test]
    fn nothing_goes_into_a_question_not_even_what_is_to_go_at_once() {
        let fake = Fake::new();
        let outbox = fake.open();
        fake.becomes(&outbox, "blocked");
        outbox.post("t1", message("a", "hello")).unwrap();
        let err = outbox.send_now("t1", "a", Editor::Phone).unwrap_err();
        assert_eq!(err.downcast_ref(), Some(&ASKS));
        // The queue may not have heard of the question yet.
        fake.becomes(&outbox, "working");
        fake.terminal.lock()["status"] = json!({ "state": "blocked", "kind": "question" });
        outbox.send_now("t1", "a", Editor::Phone).unwrap();
        rest();
        // It is tried again and again, and counts as on its way while it is.
        let view = outbox.view("t1");
        assert_eq!((fake.typed().len(), view.waiting.iter().chain(&view.sending).count()), (0, 1));
        fake.becomes(&outbox, "working");
        until("it to go", || fake.typed() == ["hello"]);
    }

    #[test]
    fn a_message_does_not_mix_with_one_that_waits_for_a_draft() {
        let fake = Fake::new();
        let outbox = fake.open();
        let draft = fake.draft.lock();
        outbox.post("t1", message("a", "one")).unwrap();
        until("it to go", || outbox.view("t1").sending.is_some());
        outbox.post("t1", message("b", "two")).unwrap();
        outbox.send_now("t1", "b", Editor::Phone).unwrap();
        until("the reason", || outbox.view("t1").slow == Some(Slow::Draft));
        assert_eq!((fake.typed().len(), texts(&outbox)), (0, vec!["two".to_string()]));
        drop(draft);
        until("both", || fake.typed() == ["one", "two"]);
    }

    #[test]
    fn who_asks_for_a_free_session_passes_nothing_that_waits_and_is_not_passed() {
        let fake = Fake::new();
        let outbox = fake.open();
        let pane = &fake.snapshot().panes[0];
        let ride = outbox.ride_if_free(pane).unwrap();
        outbox.post("t1", message("a", "one")).unwrap();
        outbox.send_now("t1", "a", Editor::Phone).unwrap();
        rest();
        assert_eq!((fake.typed().len(), texts(&outbox)), (0, vec!["one".to_string()]));

        // Whatever becomes of that one: it is on its way, not seen yet, waits, is changed or paused.
        let draft = fake.draft.lock();
        drop(ride);
        until("it to go", || outbox.view("t1").sending.is_some());
        assert!(outbox.ride_if_free(pane).is_none());
        drop(draft);
        until("it to arrive", || !outbox.is_under_way("t1"));
        assert!(outbox.ride_if_free(pane).is_none());
        outbox.post("t1", message("b", "two")).unwrap();
        assert!(outbox.ride_if_free(pane).is_none());
        outbox.edit("t1", "b").unwrap();
        assert!(outbox.ride_if_free(pane).is_none());
        outbox.leave("t1", "b");
        outbox.hold("t1");
        std::thread::sleep(SEEN_WITHIN);
        assert!(outbox.ride_if_free(pane).is_none());
        outbox.remove("t1", "b", Editor::Phone).unwrap();
        assert!(outbox.ride_if_free(pane).is_some());
        outbox.close(&fake.client, "t1").unwrap();
        assert!(outbox.ride_if_free(pane).is_none());
    }

    #[test]
    fn files_go_with_a_message_that_is_removed_and_are_missed_when_they_are_gone() {
        let fake = Fake::new();
        fake.terminal.lock()["status"] = json!({ "state": "working" });
        let outbox = fake.open();
        let folder = fake.dir.join("files/t1");
        fs::create_dir_all(&folder).unwrap();
        let file = |path: PathBuf| {
            fs::write(&path, "text").unwrap();
            Attachment { name: "plan.txt".into(), path: path.to_string_lossy().into_owned() }
        };
        let [put, dropped, own] = [folder.join("a"), folder.join("b"), fake.dir.join("own")].map(file);
        let post = |id: &str, attachments: Vec<Attachment>| {
            outbox.post("t1", Queued { attachments, ..message(id, "read this") }).unwrap();
        };
        post("a", vec![put.clone(), own.clone()]);
        outbox.remove("t1", "a", Editor::Phone).unwrap();
        // The user's own file isn't Karas's to delete.
        assert_eq!((Path::new(&put.path).exists(), Path::new(&own.path).exists()), (false, true));
        post("b", vec![dropped.clone(), own.clone()]);
        let changed = |attachments| Queued { attachments, ..message("b", "read this") };
        outbox.save("t1", changed(vec![own.clone()])).unwrap();
        assert_eq!((Path::new(&dropped.path).exists(), Path::new(&own.path).exists()), (false, true));

        fs::remove_file(&own.path).unwrap();
        fake.becomes(&outbox, "idle");
        until("it to be held", || outbox.view("t1").held);
        let waits = outbox.view("t1").waiting.remove(0);
        assert_eq!((waits.why, waits.unsure, fake.typed().len()), (Some(FILE_GONE.into()), false, 0));
        outbox.save("t1", changed(Vec::new())).unwrap();
        outbox.resume("t1");
        until("it to go", || fake.typed() == ["read this"]);
    }

    #[test]
    fn what_is_on_its_way_to_a_session_that_is_closed_does_not_come_back() {
        let fake = Fake::new();
        let outbox = fake.open();
        let draft = fake.draft.lock();
        let post = |id: &str| {
            let attachments = vec![fake.put(id)];
            outbox.post("t1", Queued { attachments, ..message(id, "secret") }).unwrap();
        };
        post("a");
        until("it to go", || outbox.view("t1").sending.is_some());
        post("b");
        outbox.close(&fake.client, "t1").unwrap();
        assert!(outbox.view("t1").sending.is_some() && texts(&outbox).is_empty());
        drop(draft);
        until("it to fail", || !outbox.is_under_way("t1"));
        rest();
        assert!(outbox.waiting().is_empty() && !fake.kept().contains("secret"), "{}", fake.kept());
        assert_eq!(fs::read_dir(fake.dir.join("files/t1")).unwrap().count(), 0);
        let err = outbox.post("t1", message("c", "secret")).unwrap_err();
        assert_eq!(err.downcast_ref(), Some(&SESSION_OVER));
    }

    #[test]
    fn what_waits_stays_while_a_session_or_the_core_is_only_away() {
        let fake = Fake::new();
        fake.terminal.lock()["status"] = json!({ "state": "working" });
        let outbox = fake.open();
        let file = fake.put("plan.txt");
        outbox.post("t1", Queued { attachments: vec![file.clone()], ..message("a", "hello") }).unwrap();
        outbox.take(&Update::Lost);
        outbox.take(&Update::Connected(fake.client.clone()));
        // The core may list its sessions one after another when it starts.
        outbox.take(&Update::Sessions(crate::herdr::HerdrSnapshot::default()));
        assert_eq!(texts(&outbox), ["hello"]);
        close(outbox);
        assert!(fake.kept().contains("hello") && Path::new(&file.path).exists());
        let outbox = fake.open();
        fake.becomes(&outbox, "idle");
        outbox.resume("t1");
        until("it to go", || fake.typed().len() == 1);
    }

    #[test]
    fn a_phone_that_is_gone_does_not_hold_a_message_forever() {
        let fake = Fake::new();
        fake.terminal.lock()["status"] = json!({ "state": "working" });
        let outbox = fake.open();
        outbox.post("t1", message("a", "hello")).unwrap();
        outbox.edit("t1", "a").unwrap();
        assert!(outbox.take_out("t1", "a", |_| Ok(())).is_err());
        assert!(outbox.remove("t1", "a", Editor::Window).is_err());
        fake.becomes(&outbox, "idle");
        rest();
        assert!(fake.typed().is_empty(), "it went while it was being changed");
        outbox.0.state.lock().lines.get_mut("t1").unwrap().edits[0].until = Instant::now();
        until("it to go", || fake.typed() == ["hello"]);
    }

    #[test]
    fn what_only_the_window_can_change_is_kept_whole() {
        let fake = Fake::new();
        fake.terminal.lock()["status"] = json!({ "state": "working" });
        let outbox = fake.open();
        let extra = |n: u32| Some(Extra { title: "Review".into(), data: json!({ "comments": n }) });
        outbox.post("t1", Queued { extra: extra(1), ..message("a", "<review>…") }).unwrap();
        assert!(outbox.edit("t1", "a").is_err());
        assert!(outbox.save("t1", message("a", "words")).is_err());
        close(outbox);
        let outbox = fake.open();
        assert_eq!(outbox.view("t1").waiting[0].extra, extra(1));
        outbox.remove("t1", "a", Editor::Phone).unwrap();
        assert!(texts(&outbox).is_empty());
    }

    #[test]
    fn what_is_taken_out_is_kept_elsewhere_first_and_never_sent() {
        let fake = Fake::new();
        fake.terminal.lock()["status"] = json!({ "state": "working" });
        let outbox = fake.open();
        let file = fake.put("plan.txt");
        outbox.post("t1", Queued { attachments: vec![file.clone()], ..message("a", "one") }).unwrap();
        outbox.post("t1", message("b", "two")).unwrap();
        // It stays if it can't be kept.
        assert!(outbox.take_out("t1", "a", |_| bail!("no room")).is_err());
        assert_eq!(texts(&outbox), ["one", "two"]);
        // A crash in between leaves it in both places.
        let taken = outbox.take_out("t1", "a", |message| {
            assert!(message.text == "one" && fake.kept().contains("\"one\""));
            Ok(())
        });
        assert_eq!(taken.unwrap().attachments, [file.clone()]);
        assert!(!fake.kept().contains("\"one\"") && Path::new(&file.path).exists());
        // Nor does it come back from a phone that didn't hear that it was taken.
        outbox.post("t1", message("a", "one")).unwrap();
        fake.becomes(&outbox, "idle");
        until("the next", || fake.typed() == ["two"]);
        // One that went is left alone.
        assert!(outbox.take_out("t1", "b", |_| unreachable!()).is_err());
        rest();
        assert_eq!(fake.typed(), ["two"]);
    }

    #[test]
    fn an_agent_that_only_starts_is_tried_again() {
        let fake = Fake::new();
        let outbox = fake.open();
        fake.starting.store(true, std::sync::atomic::Ordering::Relaxed);
        outbox.post("t1", message("a", "hello")).unwrap();
        until("the reason", || outbox.view("t1").slow == Some(Slow::Wakes));
        assert_eq!((fake.typed().len(), outbox.view("t1").held), (0, false));
        fake.starting.store(false, std::sync::atomic::Ordering::Relaxed);
        until("it to go", || fake.typed() == ["hello"]);
    }

    #[test]
    fn only_silence_after_a_message_was_handed_over_is_uncertain() {
        let io = |kind| anyhow::Error::new(std::io::Error::from(kind)).context("herdr-core read failed");
        assert!(!is_certain(&io(ErrorKind::WouldBlock)) && !is_certain(&io(ErrorKind::UnexpectedEof)));
        assert!(is_certain(&io(ErrorKind::ConnectionRefused)) && is_certain(&ASKS.into()));
    }
}
