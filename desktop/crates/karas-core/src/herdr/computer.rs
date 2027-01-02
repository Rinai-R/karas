//! This computer and those herdr-core reaches with ssh, as [`crate::work`] sees them.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};

use crate::herdr::machines::Machine;
use crate::herdr::{
    AgentStart, HerdrClient, HerdrPane, JOB_LABEL, LEFT_IN_INPUT, RpcError, parse_terminal_pane,
};
use crate::sessions::asks::is_silent;
use crate::sessions::outbox::is_certain;
use crate::system::i18n::Trouble;
use crate::transcript::{ChatItem, ChatItemKind, TranscriptLoad, TranscriptStore};
use crate::work::{Computer, Failure, Line, Order, Session, State, computer_of};

/// How many of the last items of a conversation are looked at for what was said at its end.
const ITEMS: usize = 80;

/// Prints the folder `$1` without links, where `~` is the home, and then the programs of the rest that
/// are there.
const LOOK: &str = r#"case "$1" in
  "~") folder=$HOME ;;
  "~/"*) folder=$HOME/${1#"~/"} ;;
  /*) folder=$1 ;;
  *) folder=$HOME/$1 ;;
esac
cd "$folder" 2>/dev/null && pwd -P || echo
shift
for program; do command -v "$program" >/dev/null 2>&1 && echo "$program"; done
true"#;

/// What a session could be started with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// The folder without links, if it is there.
    pub folder: Option<String>,
    pub agents: Vec<String>,
}

impl HerdrClient {
    /// Looks for a folder and for agents on a computer reached with ssh.
    pub fn look_at(&self, machine: &str, folder: &str, agents: &[&str]) -> Result<Found> {
        let args: Vec<&str> = std::iter::once(folder).chain(agents.iter().copied()).collect();
        let said = self.run_script(machine, LOOK, &args)?;
        let said = String::from_utf8_lossy(&said);
        let mut lines = said.lines().map(str::to_string);
        Ok(Found { folder: lines.next().filter(|folder| !folder.is_empty()), agents: lines.collect() })
    }
}

/// A folder of this computer without links, where `~` is the home, if it is there.
pub fn folder_here(folder: &str) -> Option<String> {
    let home = dirs::home_dir();
    let folder = match folder.strip_prefix('~').filter(|rest| rest.is_empty() || rest.starts_with('/')) {
        Some(rest) => home?.join(rest.trim_start_matches('/')),
        None => Path::new(folder).to_path_buf(),
    };
    let found = folder.canonicalize().ok().filter(|found| found.is_dir())?;
    Some(found.to_string_lossy().into_owned())
}

pub struct HerdrComputer {
    client: HerdrClient,
    id: String,
    name: String,
    /// It is this one.
    here: bool,
    /// Keeps copies of the conversations there, so that only what is new in them is fetched.
    transcripts: Arc<TranscriptStore>,
}

impl HerdrComputer {
    pub fn here(client: &HerdrClient, transcripts: &Arc<TranscriptStore>) -> Result<Self> {
        let hello = client.call("hello", json!({}), std::time::Duration::from_secs(5))?;
        let text = |at: &str| hello.pointer(at).and_then(Value::as_str).unwrap_or_default().to_string();
        Ok(Self {
            client: client.clone(),
            id: text("/core/id"),
            name: text("/core/name"),
            here: true,
            transcripts: transcripts.clone(),
        })
    }

    pub fn others(client: &HerdrClient, transcripts: &Arc<TranscriptStore>) -> Result<Vec<Self>> {
        let of = |m: Machine| Self {
            client: client.clone(),
            id: m.id,
            name: m.name,
            here: false,
            transcripts: transcripts.clone(),
        };
        Ok(client.machines()?.into_iter().map(of).collect())
    }

    fn address(&self, session: &str) -> String {
        if self.here { session.to_string() } else { crate::work::address(&self.name, session) }
    }

    /// Its part of an address, if that is one here.
    fn own<'a>(&self, address: &'a str) -> Option<&'a str> {
        let (computer, session) = computer_of(address);
        (computer == (!self.here).then_some(self.name.as_str())).then_some(session)
    }

    fn session(&self, record: &Value) -> Option<Session> {
        let id = self.own(record["address"].as_str()?)?.to_string();
        let Some(pane) = parse_terminal_pane(record, None) else {
            let code = record["exit_code"].as_i64().map(|code| format!(" with {code}")).unwrap_or_default();
            let reason = record["reason"].as_str().unwrap_or("ended").replace('_', " ");
            return Some(Session {
                id,
                job: record["labels"][JOB_LABEL].as_str().unwrap_or_default().to_string(),
                agent: String::new(),
                title: String::new(),
                domain: String::new(),
                state: State::Over(format!("{reason}{code}")),
                turns: record["turn"].as_u64().unwrap_or_default(),
            });
        };
        let state = match () {
            () if pane.needs_attention() => State::Asks,
            () if pane.is_working() => State::Working,
            () if is_silent(record) => State::Silent,
            () => State::Rests,
        };
        Some(Session {
            id,
            state,
            title: pane.conversation_title(),
            agent: pane.display_agent().to_string(),
            turns: pane.turns,
            job: pane.job,
            domain: pane.domain,
        })
    }

    /// The folder of an order as the system there calls it, once it is certain that the agent can be
    /// started in it.
    fn folder(&self, order: &Order) -> Result<String> {
        let (name, agent) = (&self.name, order.agent.as_str());
        let asked = match dirs::home_dir().and_then(|home| Some(Path::new(&order.folder).strip_prefix(home).ok()?)) {
            // The shell it was typed in has put the home of this computer there.
            Some(rest) => Path::new("~").join(rest).to_string_lossy().into_owned(),
            None => order.folder.clone(),
        };
        let found = self.client.look_at(name, &asked, &[agent])?;
        let folder = found.folder.with_context(|| {
            format!("there is no folder {asked} on {name}; give one that is there with --folder")
        })?;
        if found.agents.is_empty() {
            bail!("{agent} isn't installed on {name}, or not where programs are looked for there");
        }
        Ok(folder)
    }
}

/// Sorts what failed by whether it may have been done all the same. A core that is just being
/// started anew says of most sessions that they weren't started, though they were, and of messages that
/// they weren't sent, so only what it can't have begun with counts as not done.
fn failure(err: anyhow::Error) -> Failure {
    const NEVER_BEGUN: &[&str] = &[
        "invalid_params", "invalid_template", "config", "name_taken", "not_found", "machine_unknown",
        "unknown_method", "needs_update", "denied", "blocked", "finished",
    ];
    let certain = match err.downcast_ref::<RpcError>() {
        Some(err) => {
            let never_sent = err.kind == "unavailable" && err.message.contains(" is unreachable: ");
            never_sent || NEVER_BEGUN.contains(&err.kind.as_str())
        }
        None => is_certain(&err) && err.downcast_ref::<Trouble>() != Some(&LEFT_IN_INPUT),
    };
    if certain { Failure::No(err) } else { Failure::Unsure(err) }
}

/// What the agent said after the last of its steps.
fn last_words(items: &[ChatItem]) -> Result<String> {
    let mut words = Vec::new();
    for item in items.iter().rev() {
        match &item.kind {
            ChatItemKind::Assistant { text } => words.push(text.trim()),
            ChatItemKind::Thinking { .. } | ChatItemKind::Notice { .. } => {}
            ChatItemKind::Error { text } if words.is_empty() => bail!("it was stopped by an error: {text}"),
            _ => break,
        }
    }
    words.reverse();
    (!words.is_empty()).then(|| words.join("\n\n")).context("it hasn't said anything at the end yet")
}

impl Computer for HerdrComputer {
    fn id(&self) -> &str {
        &self.id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn line(&self) -> Line {
        if self.here {
            return Line::Connected;
        }
        let machine = self.client.machines().ok().and_then(|all| all.into_iter().find(|m| m.id == self.id));
        machine.map_or(Line::Connecting, |machine| machine.line)
    }

    fn sessions(&self) -> Result<Vec<Session>> {
        Ok(self.client.terminals()?.iter().filter_map(|record| self.session(record)).collect())
    }

    fn start(&self, order: &Order) -> Result<String, Failure> {
        let boss = match order.boss.as_str() {
            "" => HerdrPane::default(),
            boss => self.client.session_at(boss).unwrap_or_default(),
        };
        let mut start = AgentStart {
            cwd: order.folder.clone(),
            agent: order.agent.clone(),
            model: order.model.clone(),
            effort: order.effort.clone(),
            workspace: order.workspace.clone(),
            domain: order.domain.clone(),
            parent: order.boss.clone(),
            task: order.task.clone(),
            job: order.job.clone(),
            ..Default::default()
        };
        if self.here {
            start.space = boss.space;
        } else {
            let folder = self.folder(order).context("nothing was started");
            start.cwd = folder.map_err(Failure::No)?;
            start.on = self.name.clone();
        }
        let started = self.client.run_agent(&start).map_err(failure)?;
        let id = self.own(&started.address);
        id.map(str::to_string).ok_or_else(|| Failure::Unsure(anyhow!("it was started as {}", started.address)))
    }

    fn tell(&self, session: &str, from: &str, text: &str) -> Result<(), Failure> {
        // What is around a message says whose it is, so it can't end within.
        let text = if from.is_empty() { text.to_string() } else { text.replace("</hc", "<\u{200b}/hc") };
        self.client.send_from(from, &self.address(session), &text).map_err(failure)?;
        Ok(())
    }

    fn said(&self, session: &str) -> Result<String> {
        last_words(&self.conversation(session)?)
    }

    fn said_before(&self, session: &str) -> Result<String> {
        let items = self.conversation(session)?;
        let told = items.iter().rposition(|item| matches!(item.kind, ChatItemKind::User { .. }));
        last_words(&items[..told.unwrap_or(0)])
    }
}

impl HerdrComputer {
    fn conversation(&self, session: &str) -> Result<Vec<ChatItem>> {
        let pane = self.client.session_at(&self.address(session))?;
        let run = |script: &str, args: &[&str]| self.client.run_script(&self.name, script, args);
        self.transcripts.look_again(&pane);
        match self.transcripts.load(&pane, ITEMS, None, &run) {
            TranscriptLoad::Loaded(snapshot) => Ok(snapshot.items.to_vec()),
            _ => bail!("its conversation can't be read"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: ChatItemKind) -> ChatItem {
        ChatItem { id: String::new(), time: String::new(), kind }
    }

    #[test]
    fn last_words_are_those_after_the_last_step_and_message() {
        let says = |text: &str| item(ChatItemKind::Assistant { text: text.into() });
        let told = || item(ChatItemKind::User { text: "Go on.".into(), images: vec![], sender: None, review: None });
        assert_eq!(last_words(&[says("old"), told(), says("a"), says("b")]).unwrap(), "a\n\nb");
        // It was told something it hasn't come to.
        assert!(last_words(&[says("old"), told()]).is_err());
        let failed = item(ChatItemKind::Error { text: "no credit".into() });
        assert!(last_words(&[told(), says("a"), failed]).unwrap_err().to_string().contains("no credit"));
    }

    #[test]
    fn what_a_core_says_while_it_is_started_anew_is_no_proof_that_nothing_happened() {
        let of = |kind: &str, message: &str| {
            failure(anyhow::Error::new(RpcError {
                method: "terminal.run".into(),
                kind: kind.into(),
                message: message.into(),
            }))
        };
        for (kind, message) in [
            ("spawn_failed", "the holder did not answer"),
            ("unavailable", "the core is stopping"),
            ("unavailable", "lost the line to mini during the call"),
            ("internal", "registry writer stopped"),
        ] {
            assert!(matches!(of(kind, message), Failure::Unsure(_)), "{message}");
        }
        assert!(matches!(of("unavailable", "mini is unreachable: no route"), Failure::No(_)));
        assert!(matches!(of("machine_unknown", "unknown machine"), Failure::No(_)));
        let hung_up = std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "closed");
        assert!(matches!(failure(hung_up.into()), Failure::Unsure(_)));
        assert!(matches!(failure(LEFT_IN_INPUT.into()), Failure::Unsure(_)));
    }
}
