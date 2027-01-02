//! Handing out work: to sessions on this computer and on others.
//!
//! What is in here knows computers only as [`Computer`]. What runs the sessions there, and how it is
//! reached, is up to whoever implements that, so none of it may be named here.

pub mod code;
mod desk;
#[cfg(test)]
mod fake;
mod follow;
mod jobs;
#[cfg(test)]
mod tests;

pub use desk::{Desk, Waits, address, computer_of, new_id};
pub use follow::{Computers, Follower, Following, follow};
pub use jobs::{Job, Jobs};

/// How long a command may run, and how much can go to it or come from it. More is cut off.
pub const RUN_LIMIT: std::time::Duration = std::time::Duration::from_secs(600);
pub const LARGEST: usize = 8 * 1024 * 1024;

/// How the line to a computer is.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Line {
    Connected,
    /// Nothing is wrong yet: it was only just started, or lost a moment ago.
    Connecting,
    Off(Off),
}

/// A computer that can't be reached. What runs there may go on.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Off {
    /// Since when nothing is known of it, in milliseconds.
    pub since_ms: i64,
    pub why: Why,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Why {
    /// What the system said about it, such as `No route to host`. Can be empty.
    Lost(String),
    /// Someone has to log in or to pair it again.
    NeedsLogin,
    /// What runs there is too old or too new for this computer.
    NeedsUpdate,
}

/// What a session is at.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum State {
    Working,
    /// It goes no further until the user answers.
    Asks,
    /// It is done, or wasn't told anything yet.
    Rests,
    /// Its last turn failed because of this.
    Failed(String),
    /// Its agent never says what it is at, so nobody knows when it is done. Also one that is only
    /// starting.
    Silent,
    /// Its program ended, because of this if that is known. It takes no more messages.
    Over(String),
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Session {
    /// As its computer calls it. Users and agents see it as `<computer>/<id>`, or only the id if it
    /// is on this one.
    pub id: String,
    /// [`Order::job`] of what it was started with. Empty if it wasn't started like that.
    pub job: String,
    pub agent: String,
    pub title: String,
    pub domain: String,
    pub state: State,
    /// How often it has finished what it was told. Never goes down.
    pub turns: u64,
}

/// A session to start.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Order {
    /// The session has to be found again by it, for as long as it is listed.
    pub job: String,
    pub agent: String,
    /// Empty for the agent's own default there. So is `effort`.
    pub model: String,
    pub effort: String,
    /// On that computer. `~` is the home there.
    pub folder: String,
    /// What the sidebar lists it in, and what it looks after. Both can be empty.
    pub workspace: String,
    pub domain: String,
    /// The session on this computer that gave the order, which it is listed below. Can be empty.
    pub boss: String,
    /// Its first message.
    pub task: String,
}

/// Why something wasn't done.
#[derive(Debug)]
pub enum Failure {
    /// It certainly wasn't.
    No(anyhow::Error),
    /// It may have been: the line was lost before the answer came. Asked again, it could be done
    /// twice.
    Unsure(anyhow::Error),
}

impl Failure {
    pub fn into_inner(self) -> anyhow::Error {
        match self {
            Self::No(err) | Self::Unsure(err) => err,
        }
    }
}

/// What came of a command.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Output {
    /// `None` if a signal ended it.
    pub code: Option<i32>,
    pub out: Vec<u8>,
    pub err: Vec<u8>,
    /// It wrote more than is in here.
    pub cut: bool,
    /// It ran for too long and was ended.
    pub late: bool,
}

/// A computer that sessions can run on, this one or another. Everything here may block for some
/// seconds, and is called on any thread.
pub trait Computer: Send + Sync {
    /// Stays the same when the computer is renamed.
    fn id(&self) -> &str;

    /// What it is called in addresses and by users. Without a slash, and no two have the same.
    fn name(&self) -> &str;

    fn line(&self) -> Line;

    /// The sessions there. While it is cut off, those it had then, as they were.
    fn sessions(&self) -> anyhow::Result<Vec<Session>>;

    /// Starts a session and gives its id. Says what is missing if the folder or the agent isn't
    /// there. It doesn't try twice.
    fn start(&self, order: &Order) -> Result<String, Failure>;

    /// Tells a session something. `from` is the address of the session that says it, or empty if
    /// the user does. What is told to one at work gets to it all the same.
    fn tell(&self, session: &str, from: &str, text: &str) -> Result<(), Failure>;

    /// All that its agent said last, after the last of its steps.
    fn said(&self, session: &str) -> anyhow::Result<String>;

    /// The same as it was when its agent was told something last: the end of the turn before, if the
    /// next one began at once. Fails if it had said nothing by then.
    fn said_before(&self, session: &str) -> anyhow::Result<String>;

    /// Runs a command in a folder there, with the programs a login shell of the user finds, and waits
    /// until it ends. `~` is the home there.
    fn run(&self, folder: &str, argv: &[&str], input: &[u8]) -> Result<Output, Failure>;
}
