//! The other computers herdr-core is connected to with ssh: what the page that connects them shows
//! and does. A session there has the address `<name>/t7`. Work is handed to them through
//! [`crate::work::Computer`], which knows nothing of this.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::herdr::{HerdrClient, HerdrPane, RpcError, core_setup};
use crate::system::i18n::Trouble;
use crate::work::{Line, Off, Why};

/// Another computer, as the core here knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    /// What it is called here, and what the addresses of its sessions start with.
    pub name: String,
    /// The id of the core there. It stays the same when the computer is renamed.
    pub id: String,
    /// What ssh is given to get there.
    pub target: String,
    pub line: Line,
    /// The version of herdr-core there, when it was last seen.
    pub version: String,
    /// The account there whose programs end once it is logged out, if they do.
    pub ends_at_logout: Option<String>,
}

impl Machine {
    fn read(record: &Value) -> Option<Self> {
        let text = |key: &str| record[key].as_str().unwrap_or_default().to_string();
        let off = |why| Line::Off(Off { since_ms: record["since_ms"].as_i64().unwrap_or_default(), why });
        let line = match record["state"].as_str().unwrap_or_default() {
            "connected" => Line::Connected,
            // Also right after it was lost: most come back at once, as after a restart there.
            "connecting" | "" => Line::Connecting,
            "needs_login" => off(Why::NeedsLogin),
            "needs_update" => off(Why::NeedsUpdate),
            _ => {
                // It begins with what was tried, which is no news to who reads it.
                let why = text("why");
                let tried = format!("cannot reach {}: ", text("target"));
                let why = why.strip_prefix(&tried).unwrap_or(&why);
                off(Why::Lost(why.strip_prefix("ssh: ").unwrap_or(why).to_string()))
            }
        };
        let ends = record["keeps_running_after_logout"] == false;
        Some(Self {
            name: record["name"].as_str()?.to_string(),
            id: text("id"),
            target: text("target"),
            line,
            version: text("version"),
            ends_at_logout: ends.then(|| text("logout_linger_user")),
        })
    }

    /// Since when it can't be reached, and why, if it can't.
    pub fn off(&self) -> Option<&Off> {
        match &self.line {
            Line::Off(off) => Some(off),
            Line::Connected | Line::Connecting => None,
        }
    }
}

/// What a person has to do in a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask<'a> {
    /// Add a computer that wants a password, or has no herdr-core yet: offers to copy it there.
    Add { target: &'a str, name: &'a str },
    Login(&'a str),
    Update(&'a str),
}

/// Why a computer wasn't added.
#[derive(Debug)]
pub enum Refusal {
    /// It goes on with [`Ask::Add`].
    NeedsTerminal(&'static Trouble),
    Other(anyhow::Error),
}

const WANTS_LOGIN: Trouble = Trouble("it wants a password or a code", "它要密码或验证码");
const NO_CORE: Trouble = Trouble("herdr-core isn't installed there yet", "那台电脑上还没有安装 herdr-core");
const OTHER_CORE: Trouble =
    Trouble("the herdr-core there is too old or too new", "那台电脑上的 herdr-core 版本不合适");
const NO_HC: Trouble = Trouble("herdr-core can't be found on this computer", "这台电脑上找不到 herdr-core");

const LIMIT: Duration = Duration::from_secs(5);
/// It is dialed meanwhile, and ssh gives up after 10 seconds.
const DIALS: Duration = Duration::from_secs(40);

impl HerdrClient {
    pub fn machines(&self) -> Result<Vec<Machine>> {
        let list = self.call("machine.list", json!({}), LIMIT)?;
        Ok(list["machines"].as_array().into_iter().flatten().filter_map(Machine::read).collect())
    }

    /// Connects to a computer with ssh and keeps it. `target` is what one would give ssh, such as
    /// `me@192.168.1.20`, `me@host:2222` or a name from its settings. Without a name it gets the
    /// one of its host.
    pub fn add_machine(&self, target: &str, name: &str) -> Result<Machine, Refusal> {
        let mut params = json!({ "target": target.trim() });
        if !name.trim().is_empty() {
            params["name"] = json!(name.trim());
        }
        let added = self.call("machine.add", params, DIALS).map_err(|err| {
            let kind = err.downcast_ref::<RpcError>().map(|err| err.kind.as_str());
            match kind {
                Some("needs_login") => Refusal::NeedsTerminal(&WANTS_LOGIN),
                Some("hc_missing") => Refusal::NeedsTerminal(&NO_CORE),
                Some("incompatible") => Refusal::NeedsTerminal(&OTHER_CORE),
                _ => Refusal::Other(err),
            }
        })?;
        let machine = Machine::read(&added).context("herdr-core added a computer without a name");
        // It answers with what it keeps, which says nothing of the line.
        machine.map(|machine| Machine { line: Line::Connected, ..machine }).map_err(Refusal::Other)
    }

    /// Dials now instead of at the next try.
    pub fn reconnect_machine(&self, name: &str) -> Result<Machine> {
        let now = self.call("machine.connect", json!({ "machine": name }), DIALS)?;
        Machine::read(&now).context("herdr-core didn't say which computer it dialed")
    }

    /// The addresses of its sessions change with it.
    pub fn rename_machine(&self, name: &str, new: &str) -> Result<()> {
        self.call("machine.rename", json!({ "machine": name, "new_name": new }), LIMIT)?;
        Ok(())
    }

    /// Forgets a computer. What runs there goes on.
    pub fn remove_machine(&self, name: &str) -> Result<()> {
        self.call("machine.rm", json!({ "machine": name }), LIMIT)?;
        Ok(())
    }

    /// Starts a terminal here in which the user is asked. It ends with what came of it on its
    /// screen. ssh takes what is typed there; Karas never sees a password.
    pub fn ask_in_terminal(&self, ask: Ask) -> Result<HerdrPane> {
        let Some(hc) = core_setup::find() else { bail!(NO_HC) };
        let hc = hc.to_string_lossy();
        let mut argv = vec![&*hc, "machine"];
        match ask {
            Ask::Add { target, name } => {
                argv.extend(["add", target]);
                if !name.is_empty() {
                    argv.extend(["--name", name]);
                }
            }
            Ask::Login(name) => argv.extend(["login", name]),
            Ask::Update(name) => argv.extend(["update", name]),
        }
        self.run_terminal(json!({ "argv": argv }), "")
    }
}

/// Whether what failed like this may have happened on the other computer all the same: it was asked,
/// and the line was lost before it answered. Asking again could do it twice.
pub fn may_have_happened(err: &anyhow::Error) -> bool {
    err.downcast_ref::<RpcError>().is_some_and(|err| {
        err.kind == "unavailable"
            && (err.message.starts_with("lost the line to ") || err.message.contains(" didn't answer within "))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_is_only_just_lost_isnt_told_as_off() {
        let read = |state: &str| {
            Machine::read(&json!({ "name": "mini", "state": state, "since_ms": 7, "target": "me@mini",
                "why": "cannot reach me@mini: ssh: no route" })).unwrap()
        };
        assert_eq!(read("connected").off(), None);
        assert_eq!(read("connecting").off(), None);
        assert_eq!(read("needs_login").off(), Some(&Off { since_ms: 7, why: Why::NeedsLogin }));
        let lost = Off { since_ms: 7, why: Why::Lost("no route".into()) };
        assert_eq!(read("unreachable").off(), Some(&lost));
    }

    #[test]
    fn only_a_lost_answer_leaves_open_what_happened() {
        // As herdr-core 0.1.23 says it.
        let fails = |kind: &str, message: &str| {
            may_have_happened(&anyhow::Error::new(RpcError {
                method: "terminal.run".into(),
                kind: kind.into(),
                message: message.into(),
            }))
        };
        assert!(fails("unavailable", "lost the line to mini during the call"));
        assert!(fails("unavailable", "mini didn't answer within 30 s"));
        assert!(!fails("unavailable", "mini is unreachable: no route"));
        assert!(!fails("name_taken", "a live terminal is already named \"x\""));
    }
}
