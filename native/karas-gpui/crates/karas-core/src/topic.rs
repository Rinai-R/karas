//! Topics: group chats in which bots and other agents work on one thing with the user.
//!
//! They are documents in herdr-core, so every client of it sees the same ones: this app, the
//! agents through `Karas topic`, and other devices. `karas.topics` lists them, and
//! `karas.topic.<id>.<n>` hold what was posted, in parts because a document can't exceed 1 MiB.
//!
//! A post calls the members it names. Each has a session of its own for the topic, started the
//! first time it is called, and gets there what it hasn't been told yet.

use std::collections::HashSet;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const INDEX: &str = "karas.topics";
const PART_BYTES: usize = 512 * 1024;
const MAX_TEXT_BYTES: usize = 100 * 1024;
/// How often members may be called before the user speaks again, so they can't go on forever.
pub const CALL_LIMIT: u32 = 60;
/// Headlines a call carries besides the posts it is about.
const HEADLINES: usize = 12;
/// After this, a session that was being started is taken to have failed.
const STARTING_MS: i64 = 90_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Index {
    topics: Vec<Topic>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Topic {
    pub id: String,
    pub title: String,
    /// Where its members' sessions run.
    pub folder: String,
    /// The member called when the user names nobody.
    pub lead: String,
    pub members: Vec<Member>,
    pub archived: bool,
    /// Number of the latest post, and of the latest one the user has seen.
    pub latest: u64,
    pub read: u64,
    /// Calls since the user last spoke.
    pub calls: u32,
    parts: u32,
    pub created: i64,
    pub updated: i64,
}

impl Topic {
    pub fn member(&self, id: &str) -> Option<&Member> {
        self.members.iter().find(|m| m.id == id)
    }

    /// It stopped calling members until the user speaks.
    pub fn is_paused(&self) -> bool {
        self.calls >= CALL_LIMIT
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Member {
    pub id: String,
    pub name: String,
    /// The bot it is, empty for an agent that isn't one.
    pub bot: String,
    pub agent: String,
    /// Its session for this topic, empty until it is first called.
    pub address: String,
    pub muted: bool,
    /// The latest post it was told of.
    told: u64,
    /// When its session was last being started, zero if it isn't.
    starting: i64,
}

impl Member {
    pub fn new(name: &str, bot: &str, agent: &str) -> Self {
        Self {
            id: short_id(),
            name: name.to_string(),
            bot: bot.to_string(),
            agent: agent.to_string(),
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PostKind {
    #[default]
    Note,
    Question,
    /// Settles a question.
    Decision,
    /// What was left when the topic was archived.
    Summary,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Post {
    pub number: u64,
    pub at: i64,
    /// The member who wrote it, empty for the user.
    pub from: String,
    /// Its name then; the member may be gone.
    pub name: String,
    pub kind: PostKind,
    pub text: String,
    pub files: Vec<String>,
    /// Members it calls.
    pub to: Vec<String>,
    /// The question a decision settles.
    pub settles: Option<u64>,
}

impl Post {
    pub fn headline(&self) -> String {
        let line = self.text.lines().find(|l| !l.trim().is_empty()).unwrap_or_default().trim();
        let mut short: String = line.chars().take(160).collect();
        if short.len() < line.len() {
            short.push('…');
        }
        short
    }
}

#[derive(Debug, Clone, Default)]
pub struct Draft {
    pub text: String,
    pub question: bool,
    pub settles: Option<u64>,
    pub files: Vec<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Part {
    first: u64,
    posts: Vec<Post>,
}

/// Versioned documents. `put` answers false when the document changed since `version`.
pub trait Docs {
    fn get(&self, name: &str) -> Result<(Value, u64)>;
    fn put(&self, name: &str, value: &Value, version: u64) -> Result<bool>;
}

/// Where the members run.
pub trait Sessions {
    fn is_live(&self, address: &str) -> Result<bool>;
    fn send(&self, address: &str, text: &str) -> Result<()>;
    /// Starts the member's session with `text` as its first message; returns its address.
    fn start(&self, topic: &Topic, member: &Member, text: &str) -> Result<String>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    Told,
    /// Another call is starting its session and will tell it.
    Starting,
    Paused,
    Failed(String),
}

pub struct Topics<D> {
    docs: D,
    part_bytes: usize,
}

impl<D: Docs> Topics<D> {
    pub fn new(docs: D) -> Self {
        Self { docs, part_bytes: PART_BYTES }
    }

    pub fn list(&self) -> Result<Vec<Topic>> {
        Ok(self.index()?.0.topics)
    }

    pub fn topic(&self, id: &str) -> Result<Topic> {
        let found = self.list()?.into_iter().find(|t| t.id == id);
        found.with_context(|| format!("no topic {id:?}"))
    }

    pub fn create(&self, title: &str, folder: &str, members: Vec<Member>) -> Result<Topic> {
        let title = title.trim();
        ensure!(!title.is_empty(), "a topic needs a title");
        ensure!(!members.is_empty(), "a topic needs at least one member");
        let now = now_ms();
        let mut topic = Topic {
            id: short_id(),
            title: title.to_string(),
            folder: folder.to_string(),
            lead: members[0].id.clone(),
            parts: 1,
            created: now,
            updated: now,
            ..Default::default()
        };
        for member in members {
            join(&mut topic, member);
        }
        self.change(|index| {
            index.topics.push(topic.clone());
            Ok(topic.clone())
        })
    }

    pub fn rename(&self, id: &str, title: &str) -> Result<()> {
        let title = title.trim();
        ensure!(!title.is_empty(), "a topic needs a title");
        self.change_topic(id, |t| {
            t.title = title.to_string();
            Ok(())
        })
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        let parts = self.change(|index| {
            let at = index.topics.iter().position(|t| t.id == id);
            Ok(index.topics.remove(at.with_context(|| format!("no topic {id:?}"))?).parts)
        })?;
        for part in 1..=parts {
            let name = part_name(id, part);
            let (_, version) = self.docs.get(&name)?;
            self.docs.put(&name, &Value::Null, version)?;
        }
        Ok(())
    }

    /// Adds a member; one with the same name gets a number. Returns it as it was added.
    pub fn add_member(&self, id: &str, member: &Member) -> Result<Member> {
        self.change_topic(id, |t| {
            ensure!(!t.archived, "this topic is archived");
            Ok(join(t, member.clone()))
        })
    }

    pub fn remove_member(&self, id: &str, member: &str) -> Result<()> {
        self.change_topic(id, |t| {
            ensure!(t.member(member).is_some(), "it isn't in this topic");
            ensure!(t.members.len() > 1, "a topic needs at least one member");
            t.members.retain(|m| m.id != member);
            if t.lead == member {
                t.lead = t.members[0].id.clone();
            }
            Ok(())
        })
    }

    pub fn set_lead(&self, id: &str, member: &str) -> Result<()> {
        self.change_topic(id, |t| {
            ensure!(t.member(member).is_some(), "it isn't in this topic");
            t.lead = member.to_string();
            Ok(())
        })
    }

    pub fn set_muted(&self, id: &str, member: &str, muted: bool) -> Result<()> {
        self.change_topic(id, |t| {
            let member = t.members.iter_mut().find(|m| m.id == member);
            member.context("it isn't in this topic")?.muted = muted;
            Ok(())
        })
    }

    /// The user has seen everything up to `number`.
    pub fn mark_read(&self, id: &str, number: u64) -> Result<()> {
        self.change_topic(id, |t| {
            t.read = t.read.max(number.min(t.latest));
            Ok(())
        })
    }

    /// Posts after `since`, oldest first.
    pub fn posts(&self, topic: &Topic, since: u64) -> Result<Vec<Post>> {
        let mut parts = Vec::new();
        // One past the last known: a part is there before the topic says so.
        for number in (1..=topic.parts.max(1) + 1).rev() {
            let (value, version) = self.docs.get(&part_name(&topic.id, number))?;
            if version == 0 || value.is_null() {
                continue;
            }
            let part = read_part(value)?;
            let done = part.first <= since + 1;
            parts.push(part);
            if done {
                break;
            }
        }
        let posts = parts.into_iter().rev().flat_map(|p| p.posts);
        Ok(posts.filter(|p| p.number > since).collect())
    }

    /// Posts what a member, or with an empty `from` the user, has to say.
    pub fn post(&self, id: &str, from: &str, draft: &Draft) -> Result<Post> {
        let topic = self.topic(id)?;
        ensure!(!topic.archived, "this topic is archived");
        let text = draft.text.trim();
        ensure!(!text.is_empty() || !draft.files.is_empty(), "there is nothing to post");
        ensure!(text.len() <= MAX_TEXT_BYTES, "that is too long; put it in a file and post its path");
        let author = match from {
            "" => None,
            _ => Some(topic.member(from).context("it isn't in this topic")?),
        };
        let mut to = mentioned(text, &topic.members);
        let kind = match draft.settles {
            Some(number) => {
                let posts = self.posts(&topic, 0)?;
                let open = open_questions(&posts).into_iter().find(|q| q.number == number);
                let asker = open.with_context(|| format!("#{number} is not an open question"))?;
                to.push(asker.from.clone());
                PostKind::Decision
            }
            None if draft.question => PostKind::Question,
            None => PostKind::Note,
        };
        if from.is_empty() && to.iter().all(String::is_empty) {
            to.push(topic.lead.clone());
        }
        let mut seen = HashSet::new();
        to.retain(|m| m != from && topic.member(m).is_some() && seen.insert(m.clone()));
        self.append(
            &topic,
            Post {
                at: now_ms(),
                from: from.to_string(),
                name: author.map(|m| m.name.clone()).unwrap_or_default(),
                kind,
                text: text.to_string(),
                files: draft.files.clone(),
                to,
                settles: draft.settles,
                ..Default::default()
            },
        )
    }

    /// Closes the topic with a summary of what came of it.
    pub fn archive(&self, id: &str, from: &str, note: &str) -> Result<Post> {
        let topic = self.topic(id)?;
        ensure!(!topic.archived, "this topic is archived already");
        let name = topic.member(from).map(|m| m.name.clone()).unwrap_or_default();
        let post = self.append(
            &topic,
            Post {
                at: now_ms(),
                from: from.to_string(),
                name,
                kind: PostKind::Summary,
                text: summary(&self.posts(&topic, 0)?, note),
                ..Default::default()
            },
        )?;
        self.change_topic(id, |t| {
            t.archived = true;
            Ok(())
        })?;
        Ok(post)
    }

    fn append(&self, topic: &Topic, mut post: Post) -> Result<Post> {
        let mut number = topic.parts.max(1);
        let mut first = 1;
        let mut tries = 0;
        loop {
            let name = part_name(&topic.id, number);
            let (value, version) = self.docs.get(&name)?;
            let mut part =
                if version == 0 { Part { first, posts: Vec::new() } } else { read_part(value)? };
            let next = part.first + part.posts.len() as u64;
            // Whether it is full mustn't depend on what is posted, or two writers could give the
            // same number away in different parts.
            if serde_json::to_vec(&part)?.len() >= self.part_bytes {
                first = next;
                number += 1;
                continue;
            }
            post.number = next;
            part.posts.push(post.clone());
            if self.docs.put(&name, &serde_json::to_value(&part)?, version)? {
                break;
            }
            tries += 1;
            ensure!(tries < 50, "the topic is too busy; try again");
        }
        self.change_topic(&topic.id, |t| {
            t.parts = t.parts.max(number);
            t.latest = t.latest.max(post.number);
            t.updated = t.updated.max(post.at);
            if post.from.is_empty() {
                t.calls = 0;
                t.read = t.read.max(post.number);
            }
            Ok(())
        })?;
        Ok(post)
    }

    /// What `member` reads from the topic counts as told.
    pub fn read_as(&self, id: &str, member: &str, since: u64) -> Result<Vec<Post>> {
        let posts = self.posts(&self.topic(id)?, since)?;
        if let Some(last) = posts.last().map(|p| p.number) {
            self.change_topic(id, |t| {
                if let Some(m) = t.members.iter_mut().find(|m| m.id == member) {
                    m.told = m.told.max(last);
                }
                Ok(())
            })?;
        }
        Ok(posts)
    }

    /// Calls every member that was named and not told yet, also by earlier posts: those a pause or
    /// a failure held back. Returns what came of it by member.
    pub fn call_members(
        &self,
        sessions: &impl Sessions,
        id: &str,
    ) -> Result<Vec<(String, Call)>> {
        let topic = self.topic(id)?;
        let mut calls = Vec::new();
        for member in topic.members.iter().filter(|m| !m.muted) {
            if let Some(call) = self.call_member(sessions, id, &member.id)? {
                calls.push((member.name.clone(), call));
            }
        }
        Ok(calls)
    }

    /// `None` if there is nothing it needs to be told.
    fn call_member(
        &self,
        sessions: &impl Sessions,
        id: &str,
        member_id: &str,
    ) -> Result<Option<Call>> {
        enum Claim {
            Nothing,
            Moved,
            Held(Call),
            Mine(Topic),
        }
        let mut called = None;
        loop {
            let topic = self.topic(id)?;
            let Some(member) = topic.member(member_id).cloned() else {
                return Ok(called);
            };
            let news = self.posts(&topic, member.told)?;
            let due = news.iter().filter(|p| p.to.contains(&member.id)).map(|p| p.number).max();
            let (Some(due), Some(last)) = (due, news.last().map(|p| p.number)) else {
                return Ok(called);
            };
            let live = !member.address.is_empty() && sessions.is_live(&member.address)?;
            let now = now_ms();
            // Whoever gets this change in tells the member; everyone else finds it told.
            let claim = self.change_topic(id, |t| {
                let held = t.is_paused();
                let Some(m) = t.members.iter_mut().find(|m| m.id == member_id) else {
                    return Ok(Claim::Nothing);
                };
                if m.told >= due || t.archived {
                    return Ok(Claim::Nothing);
                }
                if m.address != member.address {
                    return Ok(Claim::Moved);
                }
                if !live && now - m.starting < STARTING_MS {
                    return Ok(Claim::Held(Call::Starting));
                }
                if held {
                    return Ok(Claim::Held(Call::Paused));
                }
                m.told = last;
                m.starting = if live { 0 } else { now };
                t.calls += 1;
                Ok(Claim::Mine(t.clone()))
            })?;
            let topic = match claim {
                Claim::Nothing => return Ok(called),
                Claim::Moved => continue,
                Claim::Held(call) => return Ok(Some(call)),
                Claim::Mine(topic) => topic,
            };
            let text = message(&topic, &member, &news, !live);
            let sent = if live {
                sessions.send(&member.address, &text).map(|()| member.address.clone())
            } else {
                sessions.start(&topic, &member, &text)
            };
            let failed = sent.as_ref().err().map(|err| format!("{err:#}"));
            self.change_topic(id, |t| {
                let calls = t.calls;
                if let Some(m) = t.members.iter_mut().find(|m| m.id == member_id) {
                    m.starting = 0;
                    match &sent {
                        Ok(address) => m.address = address.clone(),
                        Err(_) => m.told = member.told,
                    }
                }
                if sent.is_err() {
                    t.calls = calls.saturating_sub(1);
                }
                Ok(())
            })?;
            if let Some(failed) = failed {
                return Ok(Some(Call::Failed(failed)));
            }
            called = Some(Call::Told);
            // Posts that came while its session was starting were left to this call.
        }
    }

    fn index(&self) -> Result<(Index, u64)> {
        let (value, version) = self.docs.get(INDEX)?;
        if value.is_null() {
            return Ok((Index::default(), version));
        }
        Ok((serde_json::from_value(value).context("the list of topics can't be read")?, version))
    }

    fn change<R>(&self, apply: impl Fn(&mut Index) -> Result<R>) -> Result<R> {
        for _ in 0..50 {
            let (before, version) = self.index()?;
            let mut index = before.clone();
            let result = apply(&mut index)?;
            if index == before || self.docs.put(INDEX, &serde_json::to_value(&index)?, version)? {
                return Ok(result);
            }
        }
        bail!("the topics are too busy; try again")
    }

    fn change_topic<R>(&self, id: &str, apply: impl Fn(&mut Topic) -> Result<R>) -> Result<R> {
        self.change(|index| {
            let topic = index.topics.iter_mut().find(|t| t.id == id);
            apply(topic.with_context(|| format!("no topic {id:?}"))?)
        })
    }
}

/// Questions no decision has settled, oldest first.
pub fn open_questions(posts: &[Post]) -> Vec<&Post> {
    let settled: HashSet<u64> = posts.iter().filter_map(|p| p.settles).collect();
    posts
        .iter()
        .filter(|p| p.kind == PostKind::Question && !settled.contains(&p.number))
        .collect()
}

/// Members `text` names with an `@`, `@all` for each of them.
fn mentioned(text: &str, members: &[Member]) -> Vec<String> {
    let mut found = Vec::new();
    for (at, _) in text.match_indices('@') {
        // Not the middle of an address like me@example.com.
        if text[..at].chars().next_back().is_some_and(|c| c.is_ascii_alphanumeric()) {
            continue;
        }
        let after = &text[at + 1..];
        let named = |name: &str| {
            let Some(head) = after.get(..name.len()) else { return false };
            let next = after[name.len()..].chars().next();
            let inside = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
            head.eq_ignore_ascii_case(name)
                && !(name.ends_with(inside) && next.is_some_and(inside))
        };
        if named("all") || named("所有人") {
            return members.iter().map(|m| m.id.clone()).collect();
        }
        // "Scout 2" rather than "Scout".
        let longest = members.iter().filter(|m| named(&m.name)).max_by_key(|m| m.name.len());
        found.extend(longest.map(|m| m.id.clone()));
    }
    found
}

fn join(topic: &mut Topic, mut member: Member) -> Member {
    let taken = |name: &str| topic.members.iter().any(|m| m.name.eq_ignore_ascii_case(name));
    if taken(&member.name) {
        let base = member.name.clone();
        member.name = (2..).map(|n| format!("{base} {n}")).find(|n| !taken(n)).unwrap_or(base);
    }
    member.told = topic.latest;
    topic.members.push(member.clone());
    member
}

/// What a member is told: the posts that call it in full, and headlines of the others.
fn message(topic: &Topic, member: &Member, news: &[Post], first: bool) -> String {
    let who = |p: &Post| if p.from.is_empty() { "the user".to_string() } else { p.name.clone() };
    let tag = |p: &Post| match (p.kind, p.settles) {
        (PostKind::Question, _) => ", a question".to_string(),
        (PostKind::Decision, Some(n)) => format!(", settles #{n}"),
        _ => String::new(),
    };
    let mut out = format!("[Topic \"{}\"]", topic.title);
    if first {
        let others: Vec<&str> =
            topic.members.iter().filter(|m| m.id != member.id).map(|m| m.name.as_str()).collect();
        out += &format!(" You are {} in this group chat with the user", member.name);
        if !others.is_empty() {
            out += &format!(" and {}", others.join(", "));
        }
        out += ". This session is only for it.";
    }
    let (calls, rest): (Vec<_>, Vec<_>) = news
        .iter()
        .filter(|p| p.from != member.id)
        .partition(|p| p.to.contains(&member.id));
    for post in calls {
        out += &format!("\n\n#{} from {}{}:\n{}", post.number, who(post), tag(post), post.text);
        for file in &post.files {
            out += &format!("\nFile: {file}");
        }
    }
    if !rest.is_empty() {
        out += "\n\nAlso new:";
        if rest.len() > HEADLINES {
            out += &format!("\n- {} earlier", rest.len() - HEADLINES);
        }
        for post in &rest[rest.len().saturating_sub(HEADLINES)..] {
            out += &format!("\n- #{} {}{}: {}", post.number, who(post), tag(post), post.headline());
        }
    }
    let karas = crate::workspace_cli::own_command().unwrap_or_else(|| "Karas".to_string());
    let id = &topic.id;
    out += &format!(
        "\n\nNobody in the topic sees this session. Do the work here, then post what the others \
         need: a result, a blocker, a question.\n\
         {karas} topic post {id} \"<text>\"   @Name in the text calls that member; --ask makes it \
         a question; --settles <#> answers one; --file <path> adds a file; text - reads stdin\n\
         {karas} topic read {id}   what was said before"
    );
    out
}

fn summary(posts: &[Post], note: &str) -> String {
    let questions = |n: u64| posts.iter().find(|p| p.number == n).map(Post::headline);
    let decisions = posts.iter().filter_map(|p| {
        let asked = questions(p.settles?).unwrap_or_default();
        Some(format!("- {asked} → {}", p.headline()))
    });
    let files = posts.iter().flat_map(|p| p.files.iter().map(|f| format!("- `{f}`")));
    let open = open_questions(posts).into_iter().map(|p| format!("- #{} {}", p.number, p.headline()));
    let sections = [
        ("Decisions", decisions.collect::<Vec<_>>()),
        ("Files", files.collect()),
        ("Open questions", open.collect()),
    ];
    let mut out = note.trim().to_string();
    for (title, lines) in sections.into_iter().filter(|(_, lines)| !lines.is_empty()) {
        if !out.is_empty() {
            out += "\n\n";
        }
        out += &format!("**{title}**\n\n{}", lines.join("\n"));
    }
    out
}

fn read_part(value: Value) -> Result<Part> {
    serde_json::from_value(value).context("what was posted in this topic can't be read")
}

fn part_name(topic: &str, number: u32) -> String {
    format!("karas.topic.{topic}.{number}")
}

fn short_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..8].to_string()
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Clone, Default)]
    struct Memory(Arc<Mutex<HashMap<String, (Value, u64)>>>);

    impl Docs for Memory {
        fn get(&self, name: &str) -> Result<(Value, u64)> {
            Ok(self.0.lock().unwrap().get(name).cloned().unwrap_or((Value::Null, 0)))
        }
        fn put(&self, name: &str, value: &Value, version: u64) -> Result<bool> {
            let mut docs = self.0.lock().unwrap();
            let current = docs.get(name).map_or(0, |d| d.1);
            if current == version {
                docs.insert(name.to_string(), (value.clone(), version + 1));
            }
            Ok(current == version)
        }
    }

    #[derive(Default)]
    struct Fake {
        live: RefCell<Vec<String>>,
        said: RefCell<Vec<(String, String)>>,
        broken: Cell<bool>,
    }

    impl Sessions for Fake {
        fn is_live(&self, address: &str) -> Result<bool> {
            Ok(self.live.borrow().iter().any(|a| a == address))
        }
        fn send(&self, address: &str, text: &str) -> Result<()> {
            self.said.borrow_mut().push((address.to_string(), text.to_string()));
            Ok(())
        }
        fn start(&self, _: &Topic, member: &Member, text: &str) -> Result<String> {
            ensure!(!self.broken.get(), "no such agent");
            let address = format!("{}-{}", member.name, self.live.borrow().len());
            self.live.borrow_mut().push(address.clone());
            self.send(&address, text)?;
            Ok(address)
        }
    }

    fn say(text: &str) -> Draft {
        Draft { text: text.to_string(), ..Default::default() }
    }

    fn setup() -> (Topics<Memory>, Topic) {
        let topics = Topics::new(Memory::default());
        let members = ["Scout", "Scout 2", "小鸦"].map(|n| Member::new(n, "", "omp"));
        let topic = topics.create("Release", "/work", members.to_vec()).unwrap();
        (topics, topic)
    }

    #[test]
    fn posts_from_many_writers_keep_every_number_once_across_parts() {
        let (mut topics, topic) = setup();
        topics.part_bytes = 1500;
        let topics = &topics;
        std::thread::scope(|s| {
            for w in 0..4 {
                let id = &topic.id;
                s.spawn(move || {
                    for n in 0..15 {
                        topics.post(id, "", &say(&format!("{w}-{n} {}", "x".repeat(60)))).unwrap();
                    }
                });
            }
        });
        let topic = topics.topic(&topic.id).unwrap();
        assert!(topic.parts > 2);
        let all = topics.posts(&topic, 0).unwrap();
        assert_eq!(all.iter().map(|p| p.number).collect::<Vec<_>>(), (1..=60).collect::<Vec<_>>());
        assert_eq!(all.iter().map(|p| &p.text).collect::<HashSet<_>>().len(), 60);
        assert_eq!(topics.posts(&topic, 57).unwrap().len(), 3);
    }

    #[test]
    fn mentions_find_the_longest_name_and_skip_addresses() {
        let (_, topic) = setup();
        let names = |text: &str| -> Vec<&str> {
            let ids = mentioned(text, &topic.members);
            ids.iter().map(|id| topic.member(id).unwrap().name.as_str()).collect()
        };
        assert_eq!(names("@scout look, and @Scout 2 too"), ["Scout", "Scout 2"]);
        assert_eq!(names("@小鸦看一下"), ["小鸦"]);
        assert!(names("mail me@scout.dev or @scouting").is_empty());
        assert_eq!(names("@all").len(), 3);
    }

    #[test]
    fn a_member_is_started_once_and_then_told_only_what_is_new() {
        let (topics, topic) = setup();
        let sessions = Fake::default();
        topics.post(&topic.id, "", &say("first job")).unwrap();
        topics.call_members(&sessions, &topic.id).unwrap();
        // Nobody was named: the lead has it. Asking again changes nothing.
        assert!(topics.call_members(&sessions, &topic.id).unwrap().is_empty());
        topics.post(&topic.id, &topic.members[2].id, &say("side note")).unwrap();
        topics.post(&topic.id, "", &say("@Scout second job")).unwrap();
        topics.call_members(&sessions, &topic.id).unwrap();

        let said = sessions.said.borrow();
        assert_eq!(said.len(), 2);
        assert_eq!(said[0].0, said[1].0);
        assert!(said[0].1.contains("first job") && said[0].1.contains("You are Scout"));
        assert!(said[1].1.contains("second job") && said[1].1.contains("side note"));
        assert!(!said[1].1.contains("first job"));
    }

    #[test]
    fn members_calling_each_other_pause_until_the_user_speaks() {
        let (topics, topic) = setup();
        let sessions = Fake::default();
        let ids: Vec<&str> = topic.members.iter().map(|m| m.id.as_str()).collect();
        let mut last = Vec::new();
        for n in 0..=CALL_LIMIT {
            let (from, to) = if n % 2 == 0 { (ids[0], "Scout 2") } else { (ids[1], "Scout") };
            topics.post(&topic.id, from, &say(&format!("@{to} ping {n}"))).unwrap();
            last = topics.call_members(&sessions, &topic.id).unwrap();
        }
        assert_eq!(last, [("Scout 2".to_string(), Call::Paused)]);
        assert_eq!(sessions.said.borrow().len(), CALL_LIMIT as usize);

        // The call that was held back goes out with the user's.
        topics.post(&topic.id, "", &say("@小鸦 go on")).unwrap();
        let calls = topics.call_members(&sessions, &topic.id).unwrap();
        assert_eq!(calls.len(), 2);
        assert!(sessions.said.borrow().iter().any(|(_, t)| t.contains(&format!("ping {CALL_LIMIT}"))));
    }

    #[test]
    fn a_call_that_fails_is_made_again() {
        let (topics, topic) = setup();
        let sessions = Fake::default();
        sessions.broken.set(true);
        topics.post(&topic.id, "", &say("job")).unwrap();
        let calls = topics.call_members(&sessions, &topic.id).unwrap();
        assert_eq!(calls, [("Scout".to_string(), Call::Failed("no such agent".to_string()))]);
        assert_eq!(topics.topic(&topic.id).unwrap().calls, 0);
        sessions.broken.set(false);
        topics.call_members(&sessions, &topic.id).unwrap();
        // Its session ended: it gets another one.
        sessions.live.borrow_mut().clear();
        topics.post(&topic.id, "", &say("more")).unwrap();
        topics.call_members(&sessions, &topic.id).unwrap();
        assert!(sessions.said.borrow()[1].1.contains("You are Scout"));
    }

    #[test]
    fn a_decision_settles_its_question_once_and_tells_who_asked() {
        let (topics, topic) = setup();
        let asker = &topic.members[1].id;
        let ask = Draft { question: true, ..say("Ship today?") };
        let question = topics.post(&topic.id, asker, &ask).unwrap();
        let answer = Draft { settles: Some(question.number), ..say("Yes") };
        let decision = topics.post(&topic.id, "", &answer).unwrap();
        assert_eq!((decision.kind, &decision.to), (PostKind::Decision, &vec![asker.clone()]));
        assert!(topics.post(&topic.id, "", &answer).is_err());

        let end = topics.archive(&topic.id, "", "Done.").unwrap();
        assert_eq!(end.text, "Done.\n\n**Decisions**\n\n- Ship today? → Yes");
        assert!(topics.post(&topic.id, "", &say("late")).is_err());
    }
}
