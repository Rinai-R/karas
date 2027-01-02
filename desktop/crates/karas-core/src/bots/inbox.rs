//! What triggers have for the main sessions of bots. It waits here, a file each, as a script neither
//! knows whether Karas is open nor whether the bot has time.
//!
//! An open Karas puts it in its queue, where the user sees it. Else `Karas trigger emit` sends it
//! itself, or leaves it for the next Karas if the bot has something else to do. One of them has the
//! lock, so nothing is sent twice.

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind::{ConnectionRefused, NotFound};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::bots::memory::clip;
use crate::bots::workspace::{
    KarasBot, KarasProfileSession, KarasWorkspaceFile, load_workspace, update_workspace,
};
use crate::herdr::{AgentStart, HerdrClient, HerdrPane, LEFT_IN_INPUT, Room, Stop};
use crate::sessions::message::Message;
use crate::sessions::outbox::{Extra, Outbox, Queued, asks, is_certain};
use crate::system::config::{karas_config_dir, write_file_atomic};
use crate::system::i18n::Trouble;
use crate::system::lock::Lock;

const FOLDER: &str = "trigger-inbox";
const LOCK: &str = "trigger-inbox.lock";
/// How often an open Karas looks here.
const LOOKS_EVERY: Duration = Duration::from_millis(500);
/// How long it leaves what it couldn't do.
const RESTS: Duration = Duration::from_secs(30);
/// How long a script waits for whoever has the lock.
const TAKEN_WITHIN: Duration = Duration::from_secs(10);
/// How much of a title is told with what went wrong, in characters.
const TITLE: usize = 40;
const GONE: Trouble = Trouble("its bot is gone", "这个机器人已经不在了");
const MAY_BE_THERE: Trouble =
    Trouble("it isn't known whether it arrived, so it isn't sent again", "不确定有没有送到，所以不会再发一次");

/// An event that waits for a bot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Waiting {
    pub id: String,
    /// When it came, in ms.
    pub at: i64,
    /// The id of the bot.
    pub bot: String,
    /// What the queue shows in place of the text.
    pub title: String,
    pub text: String,
    /// Where the main session starts if there is none.
    pub cwd: String,
    /// It is on its way. If it is still here with this it may have arrived, so it doesn't go again by
    /// itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub went: bool,
}

/// What became of an event.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Given {
    /// To an open Karas, or to another script that sends it.
    Queued,
    Started(String),
    Told(String),
    /// Until Karas is open.
    Waits,
}

/// Why an event isn't here anymore though nobody got it.
#[derive(Debug)]
pub(super) enum Lost {
    /// Nothing was done, as there is no core.
    Away(anyhow::Error),
    /// It may have arrived. It is still here for the next Karas to say so.
    Unsure(anyhow::Error),
    /// It couldn't even be written down.
    Unwritten(anyhow::Error),
}

impl Waiting {
    fn path(&self, folder: &Path) -> PathBuf {
        folder.join(self.name())
    }

    /// By name they are in the order they came.
    fn name(&self) -> String {
        format!("{:015}-{}.json", self.at, self.id)
    }

    fn write(&self, folder: &Path) -> Result<()> {
        fs::create_dir_all(folder)?;
        write_file_atomic(folder, &self.name(), &serde_json::to_vec(self)?)?;
        Ok(())
    }

    fn queued(&self) -> Queued {
        let extra = Extra { title: self.title.clone(), data: serde_json::Value::Null };
        let message = Queued { id: self.id.clone(), extra: Some(extra), alone: true, ..Queued::new(self.text.clone(), Vec::new()) };
        if self.went { message.may_be_there() } else { message }
    }
}

fn all_in(folder: &Path) -> Vec<Waiting> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path());
    let mut files: Vec<_> = files.filter(|path| path.extension().is_some_and(|kind| kind == "json")).collect();
    files.sort();
    let read = |path: &PathBuf| match serde_json::from_slice(&fs::read(path).ok()?) {
        Ok(waiting) => Some(waiting),
        Err(err) => {
            log::warn!("{} can't be read: {err}", path.display());
            None
        }
    };
    files.iter().filter_map(read).collect()
}

/// The main session of a bot, if it is still there.
fn main_of<'a>(file: &KarasWorkspaceFile, bot: &str, panes: &'a [HerdrPane]) -> Option<&'a HerdrPane> {
    file.homes_of(bot).into_iter().find_map(|home| panes.iter().find(|pane| pane.address == home))
}

fn is_away(err: &anyhow::Error) -> bool {
    let io = err.root_cause().downcast_ref::<std::io::Error>();
    io.is_some_and(|io| matches!(io.kind(), ConnectionRefused | NotFound))
}

/// Whether it may have arrived though sending it failed.
fn is_unsure(err: &anyhow::Error) -> bool {
    !is_certain(err) || err.downcast_ref() == Some(&LEFT_IN_INPUT)
}

/// Does what gets an event to its bot, having noted that it is on its way.
fn on_its_way<R>(folder: &Path, waiting: &Waiting, go: impl FnOnce() -> Result<R>) -> Result<R> {
    Waiting { went: true, ..waiting.clone() }.write(folder)?;
    let gone = go();
    match &gone {
        Ok(_) => fs::remove_file(waiting.path(folder))?,
        Err(err) if is_unsure(err) => {}
        Err(_) => waiting.write(folder)?,
    }
    gone
}

/// Starts the main session of the bot with an event, and gives its address.
fn start(client: &HerdrClient, folder: &Path, bot: &KarasBot, waiting: &Waiting) -> Result<String> {
    let start = AgentStart {
        cwd: waiting.cwd.clone(),
        agent: "omp".to_string(),
        instructions: bot.base_prompt.clone(),
        task: waiting.text.clone(),
        bot: bot.id.clone(),
        ..Default::default()
    };
    let begun = chrono::Utc::now().timestamp_millis();
    let pane = on_its_way(folder, waiting, || client.run_agent(&start))?;
    let record = KarasProfileSession::of_bot(&bot.id, &bot.base_prompt, true, &pane.address);
    update_workspace(|file| {
        file.add_main(record, begun, &[]);
        Ok(())
    })
    .with_context(|| format!("{} was started, but isn't listed under {}", pane.address, bot.name))?;
    Ok(pane.address)
}

/// Gives an event to its bot, unless that has something else to do.
fn give(client: &HerdrClient, folder: &Path, waiting: &Waiting) -> Result<Given> {
    let (file, sessions) = (load_workspace()?.0, client.fetch_snapshot()?);
    let bot = file.bots.iter().find(|bot| bot.id == waiting.bot).context("its bot is gone")?;
    let Some(main) = main_of(&file, &bot.id, &sessions.panes) else {
        return start(client, folder, bot, waiting).map(Given::Started);
    };
    // One that was quit is started again by what it is told.
    let has_room = || main.asleep || client.room_at(&main.address) == Room::Empty;
    if main.is_working() || asks(main) || !has_room() {
        return Ok(Given::Waits);
    }
    let message = Message::new(Some(main), &waiting.text, Vec::new());
    on_its_way(folder, waiting, || message.send(client, &main.address, &Stop::default()).0)?;
    Ok(Given::Told(main.address.clone()))
}

/// Gets an event to its bot, or has it wait here.
pub(super) fn hand_over(client: &HerdrClient, waiting: &Waiting) -> Result<Given, Lost> {
    let dir = karas_config_dir();
    let folder = dir.join(FOLDER);
    waiting.write(&folder).map_err(Lost::Unwritten)?;
    let (path, since) = (waiting.path(&folder), Instant::now());
    while path.exists() {
        match Lock::take(&dir.join(LOCK)) {
            Ok(Some(_lock)) => return give_in_turn(client, &folder, waiting),
            Ok(None) => {}
            Err(err) => log::warn!("{LOCK}: {err}"),
        }
        if since.elapsed() > TAKEN_WITHIN {
            return Ok(Given::Waits);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(Given::Queued)
}

/// Gives the bot of `mine` what waits for it, the oldest first. After one it has something to do, so
/// the others wait on.
fn give_in_turn(client: &HerdrClient, folder: &Path, mine: &Waiting) -> Result<Given, Lost> {
    let next = all_in(folder).into_iter().find(|waiting| waiting.bot == mine.bot && !waiting.went);
    // Another script may have sent it until the lock was free.
    let Some(next) = next else { return Ok(Given::Queued) };
    match give(client, folder, &next) {
        Ok(given) if next.id == mine.id => Ok(given),
        Err(err) if next.id == mine.id && is_unsure(&err) => Err(Lost::Unsure(err)),
        Err(err) if is_away(&err) => {
            let _ = fs::remove_file(mine.path(folder));
            Err(Lost::Away(err))
        }
        Err(err) => {
            // The next Karas tries it again, and shows why it doesn't work.
            log::warn!("an event for a bot waits: {err:#}");
            Ok(Given::Waits)
        }
        Ok(_) => Ok(Given::Waits),
    }
}

/// Puts what comes here in the queue for as long as there is one, unless another Karas does. `tell`
/// gets the title of what can't go there, and why, once for each.
pub fn watch(outbox: &Outbox, tell: impl Fn(String, anyhow::Error) + Send + 'static) {
    if !outbox.is_kept() {
        return;
    }
    let (outbox, dir) = (outbox.downgrade(), karas_config_dir());
    let run = move || {
        let (mut lock, mut again, mut told) = (None, Instant::now(), HashSet::new());
        loop {
            std::thread::sleep(LOOKS_EVERY);
            let Some(outbox) = outbox() else { return };
            if lock.is_none() {
                // A script may have it for as long as it sends something.
                lock = Lock::take(&dir.join(LOCK)).unwrap_or_default();
            }
            if lock.is_none() || Instant::now() < again {
                continue;
            }
            for (waiting, err) in take_in(&outbox, &dir.join(FOLDER)) {
                again = Instant::now() + RESTS;
                if told.insert(waiting.id) {
                    // Why it can't comes after it.
                    tell(clip(&waiting.title, TITLE), err);
                }
            }
        }
    };
    if let Err(err) = std::thread::Builder::new().name("trigger-inbox".into()).spawn(run) {
        log::error!("what triggers send to main sessions isn't taken: {err}");
    }
}

/// Returns what couldn't be taken, and why.
fn take_in(outbox: &Outbox, folder: &Path) -> Vec<(Waiting, anyhow::Error)> {
    let waiting = all_in(folder);
    // Without a core it isn't known which sessions there are.
    let Some(client) = outbox.client().filter(|_| !waiting.is_empty()) else { return Vec::new() };
    let take = |waiting: &Waiting| -> Result<()> {
        let (file, sessions) = (load_workspace()?.0, client.fetch_snapshot()?);
        let bot = file.bots.iter().find(|bot| bot.id == waiting.bot);
        match (bot, bot.and_then(|bot| main_of(&file, &bot.id, &sessions.panes))) {
            (_, Some(main)) => outbox.post(&main.address, waiting.queued())?,
            (Some(bot), None) if !waiting.went => return start(&client, folder, bot, waiting).map(|_| ()),
            // There is no queue to show these in.
            (bot, _) => {
                fs::remove_file(waiting.path(folder))?;
                return Err(if bot.is_some() { MAY_BE_THERE } else { GONE }.into());
            }
        }
        Ok(fs::remove_file(waiting.path(folder))?)
    };
    waiting.into_iter().filter_map(|waiting| take(&waiting).err().map(|err| (waiting, err))).collect()
}
