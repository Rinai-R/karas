//! `Karas topic …`: how agents take part in topics from their terminal, and Topics on herdr-core.

use std::io::Read;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

use crate::bots::memory::repository_of;
use crate::bots::topic::{
    Call, Caller, Docs, Draft, Member, Post, PostKind, Sessions, Topic, Topics, open_questions,
};
use crate::bots::workspace::{
    KarasBot, KarasProfileSession, KarasWorkspaceFile, load_workspace, update_workspace,
};
use crate::cli::memory_cli::from_memory;
use crate::herdr::{AgentStart, HerdrClient, KNOWN_AGENT_CLIS, RpcError, runs_agent};

pub(crate) const HELP: &str = "\
Group chats for the few jobs in which several agents have to know what the others found. A bot
leads each one. Work for a single agent doesn't need one: give it to that agent directly.

Usage: Karas topic <command>

  list                               topics, their members and what is new
  read <topic> [--since <#>]         what was said, all of it or after a post
  post <topic> <text>                say something; - reads the text from stdin
      @Name in the text              calls that member, @all calls everyone
      --ask                          it is a question, open until it is settled
      --settles <#>                  it answers that question; tells who asked
      --file <path>                  hand over a file (can be repeated)

Only for bots, and all but the first only for the one that leads the topic:

  create <title> --with <member>...  start one that you lead; then post who does what
      --folder <dir>                 where members without a session start (default: here)
  add <topic> <member>               a bot by name, a session at work such as t7, or an agent such
                                     as claude or codex, which gets a new session
  remove <topic> <member>
  archive <topic> [<note>]           close it with its decisions, files and open questions

<topic> is an id as `list` prints it. A topic is an inbox: a post that calls you is typed into your
session and wakes you, what calls nobody waits until you read it. So don't wait or poll for
answers; end your turn, and the next call starts another. Sessions on other machines can't take
part; a member works there with `hc exec --on <machine>`.
Post what the others need, such as a result, a blocker or a question, and not how you got there.";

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
    pub workspace: KarasWorkspaceFile,
}

impl Runner {
    fn is_live(&self, address: &str) -> Result<bool> {
        match self.client.call("terminal.get", json!({ "terminal": address }), TIMEOUT) {
            // A shell would run what the member is told.
            Ok(terminal) => Ok(runs_agent(&terminal)),
            Err(err) if is_kind(&err, "not_found") => Ok(false),
            Err(err) => Err(err),
        }
    }

    /// The bot called `name`, a new session of that agent, or the session at work there.
    fn find(&self, name: &str) -> Result<Member> {
        let unknown = match find_member(name, &self.workspace.bots) {
            Ok(member) => return Ok(member),
            Err(err) => err,
        };
        let found = self.client.call("terminal.get", json!({ "terminal": name }), TIMEOUT);
        let Ok(terminal) = found else { return Err(unknown) };
        let address = terminal["address"].as_str().unwrap_or(name);
        ensure!(
            !address.contains('/'),
            "{name} is on another machine, where it can't reach the topic; bring in an agent here \
             that works there with `hc exec --on <machine>`"
        );
        ensure!(runs_agent(&terminal), "no agent runs in {name}");
        if let Some(bot) = self.workspace.bot_at(address) {
            return Ok(Member::new(bot.name.trim(), &bot.id, "omp"));
        }
        let snapshot = self.client.fetch_snapshot()?;
        let pane = snapshot.panes.iter().find(|p| p.address == address);
        let agent = pane.map(|p| p.display_agent()).filter(|a| !a.is_empty()).unwrap_or("omp");
        let called = terminal["name"].as_str().filter(|n| !n.is_empty());
        let called = called.map_or_else(|| agent_name(agent), str::to_string);
        let mut member = Member::new(&called, "", agent);
        member.address = address.to_string();
        Ok(member)
    }
}

impl Sessions for Runner {
    fn session_of(&self, member: &Member) -> Result<Option<String>> {
        let places = match member.bot.as_str() {
            "" => vec![member.address.as_str()],
            bot => self.workspace.homes_of(bot),
        };
        for address in places.into_iter().filter(|a| !a.is_empty()) {
            if self.is_live(address)? {
                return Ok(Some(address.to_string()));
            }
        }
        Ok(None)
    }

    fn send(&self, address: &str, text: &str) -> Result<()> {
        self.client.send_text(address, text).map(drop)
    }

    fn start(&self, topic: &Topic, member: &Member, text: &str) -> Result<String> {
        let mut start = AgentStart {
            cwd: topic.folder.clone(),
            agent: member.agent.clone(),
            task: text.to_string(),
            ..Default::default()
        };
        if member.bot.is_empty() {
            start.topic = topic.id.clone();
            let leader = topic.leader().and_then(|m| self.workspace.bots.iter().find(|b| b.id == m.bot));
            if let Some(leader) = leader {
                let domain = repository_of(Path::new(&topic.folder)).unwrap_or_default();
                start.task += &from_memory(leader, &domain);
            }
            return Ok(self.client.run_agent(&start)?.address);
        }
        // It becomes the bot's main session, as if the user had written to it.
        let bot = self.workspace.bots.iter().find(|b| b.id == member.bot);
        let bot = bot.with_context(|| format!("the bot {} is gone", member.name))?;
        start.bot = bot.id.clone();
        start.instructions = bot.base_prompt.clone();
        let begun = chrono::Utc::now().timestamp_millis();
        let address = self.client.run_agent(&start)?.address;
        let session = KarasProfileSession::of_bot(&bot.id, &bot.base_prompt, true, &address);
        update_workspace(|wf| {
            wf.add_main(session, begun, &[]);
            Ok(())
        })?;
        Ok(address)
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

/// Who runs this program: the session it runs in, or the user in a plain shell.
fn caller(workspace: &KarasWorkspaceFile) -> Caller {
    let session = std::env::var("HC_TERMINAL_ID").unwrap_or_default();
    let bot = workspace.bot_at(&session).map(|b| b.id.clone()).unwrap_or_default();
    Caller { session, bot }
}

/// What the hook of an agent asks for before each of its steps: a note on its topics, or nothing.
/// The agent goes on with its work either way, so what goes wrong here isn't told.
fn news(args: &[String]) -> Result<String> {
    let claude = args.iter().any(|a| a == "--claude");
    let mut event = Value::Null;
    if claude {
        event = serde_json::from_reader(std::io::stdin())?;
    }
    let name = event["hook_event_name"].as_str().unwrap_or_default();
    // Its subagents run in the same terminal.
    if !event["agent_id"].is_null() {
        return Ok(String::new());
    }
    let topics = Topics::new(HerdrClient::connect_default().context("herdr isn't running")?);
    let caller = caller(&load_workspace()?.0);
    let spoken_to = name == "UserPromptSubmit" || args.iter().any(|a| a == "--prompt");
    let Some(note) = topics.news(&caller, spoken_to)? else { return Ok(String::new()) };
    if !claude {
        return Ok(note);
    }
    let out = json!({ "hookEventName": name, "additionalContext": note });
    Ok(json!({ "hookSpecificOutput": out }).to_string())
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
    if command == "news" {
        return Ok(news(args).unwrap_or_default());
    }
    let mut args = Args::parse(command, args)?;
    let client = HerdrClient::connect_default().context("herdr isn't running")?;
    let workspace = load_workspace()?.0;
    let topics = Topics::new(client.clone());
    let caller = caller(&workspace);
    let runner = Runner { client, workspace };
    // The id of the member that posts, empty for the user.
    let author = |topic: &Topic| -> Result<String> {
        if caller.session.is_empty() {
            return Ok(String::new());
        }
        let seat = topic.seat(&caller).context("this session isn't in that topic")?;
        Ok(seat.id.clone())
    };
    let may_manage = |topic: &Topic| -> Result<()> {
        let leader = topic.leader();
        let leads = !caller.bot.is_empty() && leader.is_none_or(|m| m.bot == caller.bot);
        ensure!(
            caller.session.is_empty() || leads,
            "only the bot that leads the topic can do that{}",
            leader.map(|m| format!("; ask @{} in it", m.name)).unwrap_or_default()
        );
        Ok(())
    };
    // Not every agent has a hook, so what is new elsewhere also comes with what it asked for. That
    // was done by then, whatever happens here.
    let with_news = |out: String| match topics.news(&caller, true) {
        Ok(Some(note)) => format!("{out}\n\n{note}"),
        _ => out,
    };
    match command {
        "list" => {
            args.done()?;
            let mut out = String::new();
            for topic in topics.list()?.iter().filter(|t| !t.archived) {
                let names: Vec<&str> = topic.members.iter().map(|m| m.name.as_str()).collect();
                let role = match topic.seat(&caller) {
                    Some(m) => {
                        let role = if topic.is_led_by(m) { "you lead it" } else { "you are in it" };
                        format!("  ({role}, {} new)", topic.latest.saturating_sub(m.seen()))
                    }
                    None => String::new(),
                };
                out += &format!(
                    "{}  {}{role}\n    {} posts; members: {}\n    folder: {}\n",
                    topic.id,
                    topic.title,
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
            let posts = topics.read_as(&topic.id, &caller, since)?;
            Ok(with_news(transcript(&topic, &posts, since == 0)))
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
            let post = topics.post(&topic.id, &author(&topic)?, &draft)?;
            topics.saw(&topic.id, &caller, post.number - 1, post.number)?;
            let calls = topics.call_members(&runner, &topic.id)?;
            Ok(with_news(outcome(format!("posted #{}", post.number), &calls)))
        }
        "create" => {
            let title = args.next("what is it about?")?;
            let with = std::mem::take(&mut args.with);
            let folder = args.folder.take().unwrap_or_else(|| ".".to_string());
            args.done()?;
            ensure!(!with.is_empty(), "who takes part? --with <bot, session or agent>");
            let bot = runner.workspace.bots.iter().find(|b| b.id == caller.bot);
            let bot = bot.context("only bots start topics; tell the bot you work for what you need")?;
            let mut members = vec![Member::new(bot.name.trim(), &bot.id, "omp")];
            for name in &with {
                let member = runner.find(name)?;
                if member.bot != bot.id {
                    members.push(member);
                }
            }
            let topic = topics.create(&title, &absolute(vec![folder])?[0], members)?;
            let names: Vec<&str> = topic.members.iter().map(|m| m.name.as_str()).collect();
            Ok(format!(
                "created {} {:?}; members: {}\nNobody was called yet: post who does what, then end \
                 your turn. @{} in the topic wakes you.",
                topic.id,
                topic.title,
                names.join(", "),
                names[0]
            ))
        }
        "add" => {
            let topic = topics.topic(&args.next("which topic?")?)?;
            let name = args.next("who? a bot, a session or an agent")?;
            args.done()?;
            may_manage(&topic)?;
            let member = topics.add_member(&topic.id, &runner.find(&name)?)?;
            Ok(format!("{} is in the topic", member.name))
        }
        "remove" => {
            let topic = topics.topic(&args.next("which topic?")?)?;
            let name = args.next("who?")?;
            args.done()?;
            may_manage(&topic)?;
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
            may_manage(&topic)?;
            Ok(topics.archive(&topic.id, &author(&topic)?, &note)?.text)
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
