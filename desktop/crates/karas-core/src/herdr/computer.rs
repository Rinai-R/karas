//! This computer and those herdr-core reaches with ssh, as [`crate::work`] sees them.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::{Value, json};

use crate::herdr::machines::Machine;
use crate::herdr::{
    AgentStart, HerdrClient, HerdrPane, JOB_LABEL, LEFT_IN_INPUT, RpcError, detect_installed_agents,
    parse_terminal_pane,
};
use crate::sessions::asks::is_silent;
use crate::sessions::outbox::is_certain;
use crate::system::i18n::Trouble;
use crate::transcript::{ChatItem, ChatItemKind, TranscriptLoad, TranscriptStore};
use crate::work::{Computer, Failure, Line, Order, Output, RUN_LIMIT, Session, State, computer_of};

/// How many of the last items of a conversation are looked at for what was said at its end.
const ITEMS: usize = 80;

/// Goes to the folder `$1`, where `~` is the home.
const GO: &str = r#"case "$1" in
  "~") folder=$HOME ;;
  "~/"*) folder=$HOME/${1#"~/"} ;;
  /*) folder=$1 ;;
  *) folder=$HOME/$1 ;;
esac
"#;

/// Runs the rest as a command in the folder `$1`. 126 is only this script's: the folder isn't there.
const RUN: &str = r#"cd "$folder" || exit 126
shift
paths=$("${SHELL:-/bin/sh}" -lc 'printf "\n%s" "$PATH"' </dev/null 2>/dev/null | tail -n 1)
[ -z "$paths" ] || PATH=$paths:$PATH
export PATH
command -v "$1" >/dev/null || { echo "$1 isn't installed there" >&2; exit 127; }
exec "$@""#;

/// Prints the folder without links, and then those programs of the rest that are there.
const LOOK: &str = r#"cd "$folder" 2>/dev/null && pwd -P || echo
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
        Ok(Found::read(&self.run_script(machine, &format!("{GO}{LOOK}"), &args)?))
    }
}

impl Found {
    fn read(said: &[u8]) -> Self {
        let said = String::from_utf8_lossy(said);
        let mut lines = said.lines().map(str::to_string);
        Self { folder: lines.next().filter(|folder| !folder.is_empty()), agents: lines.collect() }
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
    pub(crate) fn folder(&self, order: &Order) -> Result<String> {
        let (name, agent) = (&self.name, order.agent.as_str());
        let asked = from_home(&order.folder);
        let found = Found::read(&self.exec(&format!("{GO}{LOOK}"), &[&asked, agent], &[])?.out);
        let folder = found.folder.with_context(|| {
            format!("there is no folder {asked} on {name}; give one that is there with --folder")
        })?;
        // Here it may be where only Karas looks.
        let is_known = || self.here && detect_installed_agents().iter().any(|known| known == agent);
        if found.agents.is_empty() && !is_known() {
            bail!("{agent} isn't installed on {name}, or not where programs are looked for there");
        }
        Ok(folder)
    }
}

/// A folder, with `~` for the home of this computer: the shell it was typed in has put that there.
pub fn from_home(folder: &str) -> String {
    match dirs::home_dir().as_ref().and_then(|home| Path::new(folder).strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => format!("~/{}", rest.display()),
        None => folder.to_string(),
    }
}

/// Sorts what failed by whether it may have been done all the same. A core that is just being
/// started anew says of most sessions that they weren't started, though they were, and of messages that
/// they weren't sent, so only what it can't have begun with counts as not done.
fn failure(err: anyhow::Error) -> Failure {
    const NEVER_BEGUN: &[&str] = &[
        "invalid_params", "invalid_template", "config", "name_taken", "not_found", "machine_unknown",
        "unknown_method", "needs_update", "denied", "blocked", "finished", "too_large",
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

    fn run(&self, folder: &str, argv: &[&str], input: &[u8]) -> Result<Output, Failure> {
        let (folder, name) = (from_home(folder), &self.name);
        let args: Vec<&str> = std::iter::once(folder.as_str()).chain(argv.iter().copied()).collect();
        let ran = self.exec(&format!("{GO}{RUN}"), &args, input).map_err(failure)?;
        if ran.code == Some(126) && ran.out.is_empty() {
            return Err(Failure::No(anyhow!("there is no folder {folder} on {name}")));
        }
        Ok(ran)
    }
}

impl HerdrComputer {
    /// Runs a shell script there, for as long as the core lets it.
    fn exec(&self, script: &str, args: &[&str], input: &[u8]) -> Result<Output> {
        let argv: Vec<&str> = ["sh", "-c", script, "sh"].into_iter().chain(args.iter().copied()).collect();
        let mut params = json!({ "argv": argv, "timeout": RUN_LIMIT.as_secs() });
        if !self.here {
            params["on"] = json!(self.name);
        }
        if !input.is_empty() {
            params["input"] = json!(BASE64.encode(input));
        }
        let done = self.client.call("machine.exec", params, RUN_LIMIT + Duration::from_secs(15))?;
        let written = |at: &str| BASE64.decode(done[at].as_str().unwrap_or_default());
        Ok(Output {
            code: done["code"].as_i64().map(|code| code as i32),
            out: written("stdout")?,
            err: written("stderr")?,
            cut: done["truncated"] == true,
            late: done["timed_out"] == true,
        })
    }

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
