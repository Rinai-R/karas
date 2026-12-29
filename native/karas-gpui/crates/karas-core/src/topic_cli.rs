//! `Karas topic …`: how agents take part in topics from their terminal, and Topics on herdr-core.

use std::io::Read;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

use crate::herdr::{AgentStart, HerdrClient, KNOWN_AGENT_CLIS, RpcError, runs_agent};
use crate::topic::{
    Call, Docs, Draft, Member, Post, PostKind, Sessions, Topic, Topics, open_questions,
};
use crate::workspace::{KarasBot, load_workspace};

pub(crate) const HELP: &str = "\
Group chats in which bots and other agents work on one thing with the user.

Usage: Karas topic <command>

  list                               topics, their members and what is new
  read <topic> [--since <#>]         what was said, all of it or after a post
  post <topic> <text>                say something; - reads the text from stdin
      @Name in the text              calls that member, @all calls everyone
      --ask                          it is a question, open until it is settled
      --settles <#>                  it answers that question; tells who asked
      --file <path>                  hand over a file (can be repeated)
  create <title> --with <member>...  start one; the first member leads it
      --folder <dir>                 where its members work (default: here)
  add <topic> <member>               bring in a bot by name, or an agent such as claude or codex
  join <topic>                       take part with the session this runs in
  remove <topic> <member>
  archive <topic> [<note>]           close it with its decisions, files and open questions

<topic> is an id as `list` prints it. Members work in sessions of their own, started when they
are first called. Without an @ the user's posts go to the one who leads.";

const TIMEOUT: Duration = Duration::from_secs(5);

fn is_kind(err: &anyhow::Error, kind: &str) -> bool {
    err.downcast_ref::<RpcError>().is_some_and(|e| e.kind == kind)
}

impl Docs for HerdrClient {
    fn get(&self, name: &str) -> Result<(Value, u64)> {
        let mut doc = self.call("doc.get", json!({ "name": name }), TIMEOUT)?;
        let version = doc["version"].as_u64().context("herdr-core sent no document version")?;
        Ok((doc["value"].take(), version))
    }

    fn put(&self, name: &str, value: &Value, version: u64) -> Result<bool> {
        let params = json!({ "name": name, "value": value, "version": version });
        match self.call("doc.set", params, TIMEOUT) {
            Ok(_) => Ok(true),
            Err(err) if is_kind(&err, "conflict") => Ok(false),
            Err(err) => Err(err),
        }
    }
}

/// Runs members as sessions of herdr-core.
pub struct Runner {
    pub client: HerdrClient,
    pub bots: Vec<KarasBot>,
}

impl Sessions for Runner {
    fn is_live(&self, address: &str) -> Result<bool> {
        match self.client.call("terminal.get", json!({ "terminal": address }), TIMEOUT) {
            // A shell would run what the member is told.
            Ok(terminal) => Ok(runs_agent(&terminal)),
            Err(err) if is_kind(&err, "not_found") => Ok(false),
            Err(err) => Err(err),
        }
    }

    fn send(&self, address: &str, text: &str) -> Result<()> {
        self.client.send_text(address, text).map(drop)
    }

    fn start(&self, topic: &Topic, member: &Member, text: &str) -> Result<String> {
        let bot = self.bots.iter().find(|b| b.id == member.bot);
        let prompt = bot.map(|b| b.base_prompt.trim()).unwrap_or_default();
        let mut start = AgentStart {
            cwd: topic.folder.clone(),
            agent: member.agent.clone(),
            topic: topic.id.clone(),
            task: text.to_string(),
            ..Default::default()
        };
        // Only some agents take instructions besides the first message.
        if matches!(member.agent.as_str(), "omp" | "pi" | "claude") {
            start.instructions = prompt.to_string();
        } else if !prompt.is_empty() {
            start.task = format!("{prompt}\n\n{text}");
        }
        Ok(self.client.run_agent(&start)?.address)
    }
}

/// The bot called `name`, or the agent.
pub fn find_member(name: &str, bots: &[KarasBot]) -> Result<Member> {
    let name = name.trim().trim_start_matches('@');
    if let Some(bot) = bots.iter().find(|b| b.name.trim().eq_ignore_ascii_case(name)) {
        return Ok(Member::new(bot.name.trim(), &bot.id, "omp"));
    }
    let agent = name.to_ascii_lowercase();
    if KNOWN_AGENT_CLIS.contains(&agent.as_str()) {
        return Ok(Member::new(&agent_name(&agent), "", &agent));
    }
    let names: Vec<&str> = bots.iter().map(|b| b.name.trim()).filter(|n| !n.is_empty()).collect();
    bail!(
        "no bot or agent {name:?}; bots: {}; agents: {}",
        if names.is_empty() { "none".to_string() } else { names.join(", ") },
        KNOWN_AGENT_CLIS.join(", ")
    )
}

/// What an agent goes by in a topic.
pub fn agent_name(agent: &str) -> String {
    let mut chars = agent.chars();
    let first = chars.next().map(|c| c.to_ascii_uppercase());
    first.into_iter().chain(chars).collect()
}

/// Runs the command with the arguments after `topic` and returns what it prints.
pub fn run(args: &[String]) -> Result<String> {
    let (command, args) = match args.split_first() {
        None => return Ok(HELP.to_string()),
        Some((command, args)) => (command.as_str(), args),
    };
    if matches!(command, "help" | "--help" | "-h") {
        return Ok(HELP.to_string());
    }
    let mut args = Args::parse(command, args)?;
    let client = HerdrClient::connect_default().context("herdr isn't running")?;
    let bots = load_workspace()?.0.bots;
    let topics = Topics::new(client.clone());
    let runner = Runner { client: client.clone(), bots };
    let own = std::env::var("HC_TERMINAL_ID").ok().filter(|id| !id.is_empty());
    // Who runs this: a member by its session, or the user in a plain shell.
    let caller = |topic: &Topic| -> Result<String> {
        let Some(own) = &own else { return Ok(String::new()) };
        let member = topic.members.iter().find(|m| m.address == *own);
        let member = member.with_context(|| {
            format!("this session isn't in that topic; `topic join {}` takes part", topic.id)
        })?;
        Ok(member.id.clone())
    };
    match command {
        "list" => {
            args.done()?;
            let mut out = String::new();
            for topic in topics.list()?.iter().filter(|t| !t.archived) {
                let names: Vec<&str> = topic.members.iter().map(|m| m.name.as_str()).collect();
                let here = own.as_ref().is_some_and(|o| topic.members.iter().any(|m| m.address == *o));
                out += &format!(
                    "{}  {}{}\n    {} posts; members: {}\n    folder: {}\n",
                    topic.id,
                    topic.title,
                    if here { "  (you are in it)" } else { "" },
                    topic.latest,
                    names.join(", "),
                    topic.folder
                );
            }
            Ok(if out.is_empty() { "no topics".to_string() } else { out.trim_end().to_string() })
        }
        "read" => {
            let topic = topics.topic(&args.next("which topic?")?)?;
            let since = args.since.take().unwrap_or(0);
            args.done()?;
            let posts = match caller(&topic) {
                Ok(member) if !member.is_empty() => topics.read_as(&topic.id, &member, since)?,
                _ => topics.posts(&topic, since)?,
            };
            Ok(transcript(&topic, &posts, since == 0))
        }
        "post" => {
            let topic = topics.topic(&args.next("which topic?")?)?;
            let mut text = args.rest().join(" ");
            if text == "-" {
                text.clear();
                std::io::stdin().read_to_string(&mut text)?;
            }
            let draft = Draft {
                text,
                question: std::mem::take(&mut args.ask),
                settles: args.settles.take(),
                files: absolute(std::mem::take(&mut args.files))?,
            };
            args.done()?;
            let post = topics.post(&topic.id, &caller(&topic)?, &draft)?;
            Ok(outcome(format!("posted #{}", post.number), &topics.call_members(&runner, &topic.id)?))
        }
        "create" => {
            let title = args.next("what is it about?")?;
            let with = std::mem::take(&mut args.with);
            let folder = args.folder.take().unwrap_or_else(|| ".".to_string());
            args.done()?;
            ensure!(!with.is_empty(), "who takes part? --with <bot or agent>");
            let members = with.iter().map(|n| find_member(n, &runner.bots)).collect::<Result<_>>()?;
            let topic = topics.create(&title, &absolute(vec![folder])?[0], members)?;
            Ok(format!("created {} {:?}", topic.id, topic.title))
        }
        "add" => {
            let id = args.next("which topic?")?;
            let name = args.next("who? a bot or an agent")?;
            args.done()?;
            let member = topics.add_member(&id, &find_member(&name, &runner.bots)?)?;
            Ok(format!("{} is in the topic", member.name))
        }
        "join" => {
            let topic = topics.topic(&args.next("which topic?")?)?;
            args.done()?;
            let own = own.clone().context("this doesn't run in a session")?;
            ensure!(caller(&topic).is_err(), "this session is in that topic already");
            let snapshot = client.fetch_snapshot()?;
            let pane = snapshot.panes.iter().find(|p| p.address == own);
            let agent = pane.map(|p| p.display_agent()).filter(|a| !a.is_empty()).unwrap_or("omp");
            let mut member = Member::new(&agent_name(agent), "", agent);
            member.address = own;
            let member = topics.add_member(&topic.id, &member)?;
            let posts = topics.posts(&topic, 0)?;
            Ok(format!("you are {} here\n\n{}", member.name, transcript(&topic, &posts, true)))
        }
        "remove" => {
            let topic = topics.topic(&args.next("which topic?")?)?;
            let name = args.next("who?")?;
            args.done()?;
            let name = name.trim_start_matches('@');
            let member = topic.members.iter().find(|m| m.name.eq_ignore_ascii_case(name));
            let member = member.with_context(|| format!("{name:?} isn't in that topic"))?;
            topics.remove_member(&topic.id, &member.id)?;
            Ok(format!("{} left the topic", member.name))
        }
        "archive" => {
            let topic = topics.topic(&args.next("which topic?")?)?;
            let note = args.rest().join(" ");
            args.done()?;
            Ok(topics.archive(&topic.id, &caller(&topic)?, &note)?.text)
        }
        other => bail!("unknown command {other:?}\n\n{HELP}"),
    }
}

/// Absolute paths of files and folders that exist.
fn absolute(paths: Vec<String>) -> Result<Vec<String>> {
    let absolute = paths.iter().map(|path| {
        let found = std::fs::canonicalize(path).with_context(|| format!("no file {path:?}"))?;
        Ok(found.to_string_lossy().into_owned())
    });
    absolute.collect()
}

fn outcome(done: String, calls: &[(String, Call)]) -> String {
    let mut out = done;
    for (name, call) in calls {
        out += &match call {
            Call::Told => format!("\n{name} was called"),
            Call::Starting => format!("\n{name} is starting and will see it"),
            Call::Paused => {
                format!("\n{name} was not called: calls are paused until the user speaks")
            }
            Call::Failed(why) => format!("\n{name} could not be called: {why}"),
        };
    }
    out
}

fn transcript(topic: &Topic, posts: &[Post], whole: bool) -> String {
    let mut out = String::new();
    if whole {
        let names: Vec<&str> = topic.members.iter().map(|m| m.name.as_str()).collect();
        out += &format!("{}\nmembers: {}\nfolder: {}", topic.title, names.join(", "), topic.folder);
    }
    for post in posts {
        let who = if post.from.is_empty() { "the user" } else { &post.name };
        let kind = match (post.kind, post.settles) {
            (PostKind::Question, _) => ", a question".to_string(),
            (PostKind::Decision, Some(number)) => format!(", settles #{number}"),
            (PostKind::Summary, _) => ", closing the topic".to_string(),
            _ => String::new(),
        };
        out += &format!("\n\n#{} {who}{kind}:\n{}", post.number, post.text);
        for file in &post.files {
            out += &format!("\nFile: {file}");
        }
    }
    let open: Vec<String> = open_questions(posts).iter().map(|q| format!("#{}", q.number)).collect();
    if !open.is_empty() {
        out += &format!("\n\nopen questions: {}", open.join(", "));
    }
    if posts.is_empty() {
        out += if whole { "\n\nnothing was said yet" } else { "nothing new" };
    }
    out.trim_start().to_string()
}

#[derive(Default)]
struct Args {
    plain: std::collections::VecDeque<String>,
    folder: Option<String>,
    with: Vec<String>,
    files: Vec<String>,
    since: Option<u64>,
    settles: Option<u64>,
    ask: bool,
}

impl Args {
    fn parse(command: &str, args: &[String]) -> Result<Self> {
        let mut parsed = Self::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let known = match arg.as_str() {
                "--ask" | "--settles" | "--file" => command == "post",
                "--since" => command == "read",
                "--with" | "--folder" => command == "create",
                _ => false,
            };
            if !known {
                if arg == "--" {
                    parsed.plain.extend(args.by_ref().cloned());
                    break;
                }
                // Text may start with a dash, a mistyped option shouldn't be posted.
                let option = arg.strip_prefix("--").is_some_and(|o| !o.contains(char::is_whitespace));
                ensure!(!option, "unknown option {arg}\n\n{HELP}");
                parsed.plain.push_back(arg.clone());
                continue;
            }
            if arg == "--ask" {
                parsed.ask = true;
                continue;
            }
            let value = args.next().with_context(|| format!("{arg} needs a value"))?;
            let number = || value.trim_start_matches('#').parse().with_context(|| format!("{arg} takes a number"));
            match arg.as_str() {
                "--folder" => parsed.folder = Some(value.clone()),
                "--with" => parsed.with.push(value.clone()),
                "--file" => parsed.files.push(value.clone()),
                "--since" => parsed.since = Some(number()?),
                _ => parsed.settles = Some(number()?),
            }
        }
        Ok(parsed)
    }

    fn next(&mut self, missing: &'static str) -> Result<String> {
        self.plain.pop_front().filter(|a| !a.trim().is_empty()).context(missing)
    }

    fn rest(&mut self) -> Vec<String> {
        self.plain.drain(..).collect()
    }

    fn done(&self) -> Result<()> {
        if let Some(extra) = self.plain.front() {
            bail!("unexpected {extra:?}; quote names with spaces");
        }
        Ok(())
    }
}
