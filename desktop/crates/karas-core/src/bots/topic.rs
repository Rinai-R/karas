//! Topics: group chats a bot leads, in which it, other agents and the user work on one thing.
//!
//! They are documents in herdr-core, so every client of it sees the same ones: this app, the
//! agents through `Karas topic`, and other devices. `karas.topics` lists them, and
//! `karas.topic.<id>.<n>` hold what was posted, in parts because a document can't exceed 1 MiB.
//!
//! A topic is an inbox beside the members' work. A post calls the members it names, and nobody
//! else: it is typed into the session each of them already has. A bot is its main session, and an
//! agent that has none yet gets one the first time it is called. What calls nobody waits until
//! they look, or until [`Topics::news`] tells them in passing.

use std::collections::HashSet;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::herdr::LEFT_IN_INPUT;
use crate::system::i18n::Trouble;

const INDEX: &str = "karas.topics";
const PART_BYTES: usize = 512 * 1024;
const MAX_TEXT_BYTES: usize = 100 * 1024;
/// How often members may be called before the user speaks again, so they can't go on forever.
pub const CALL_LIMIT: u32 = 60;

const NO_TITLE: Trouble = Trouble("a topic needs a title", "话题需要一个标题");
const ARCHIVED: Trouble = Trouble("this topic is archived", "这个话题已经归档");
const NOT_IN_IT: Trouble = Trouble("it isn't in this topic", "它不在这个话题里");
const TOO_BUSY: Trouble = Trouble("the topics are too busy; try again", "话题正忙，请再试一次");

/// Headlines a call carries besides the posts it is about.
const HEADLINES: usize = 12;
/// Headlines a note carries.
const NOTE_LINES: usize = 8;
/// How long an agent at work is left alone after a note, unless something was decided.
const NOTE_GAP_MS: i64 = 180_000;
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
    /// The bot that answers for it, called when the user names nobody.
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

    /// The bot that leads it. In a topic from before bots had to, that is the first one in it, if
    /// there is any.
    pub fn leader(&self) -> Option<&Member> {
        let lead = self.member(&self.lead).into_iter();
        lead.chain(&self.members).find(|m| !m.bot.is_empty())
    }

    pub fn is_led_by(&self, member: &Member) -> bool {
        self.leader().is_some_and(|m| m.id == member.id)
    }

    /// Which member the caller is.
    pub fn seat(&self, caller: &Caller) -> Option<&Member> {
        if caller.session.is_empty() {
            return None;
        }
        let is_bot = |m: &&Member| !caller.bot.is_empty() && m.bot == caller.bot;
        let is_session = |m: &&Member| m.bot.is_empty() && m.address == caller.session;
        self.members.iter().find(|m| is_bot(m) || is_session(m))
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
    /// Its session, as it was when it was last called. Empty for an agent that is yet to be started.
    pub address: String,
    pub muted: bool,
    /// It was told what the topic is and how to take part.
    met: bool,
    /// The latest post it was told of.
    told: u64,
    noted: Noted,
    /// When its session was last being started, zero if it isn't.
    starting: i64,
}

/// The latest post an agent heard of by a note, and when.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Noted {
    post: u64,
    at: i64,
}

/// Who uses topics from a terminal. All of it is empty for the user in a plain shell.
#[derive(Debug, Clone, Default)]
pub struct Caller {
    pub session: String,
    /// The bot whose main session this is, empty if it is none.
    pub bot: String,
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

    /// The latest post it has heard of.
    pub fn seen(&self) -> u64 {
        self.told.max(self.noted.post)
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
    /// Where the member's session is, if it has one that can be told something.
    fn session_of(&self, member: &Member) -> Result<Option<String>>;
    fn send(&self, address: &str, text: &str) -> Result<()>;
    /// Starts a session for a member without one, with `text` as its first message; returns its
    /// address.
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

    /// The first member leads, so it has to be a bot.
    pub fn create(&self, title: &str, folder: &str, members: Vec<Member>) -> Result<Topic> {
        let title = title.trim();
        ensure!(!title.is_empty(), NO_TITLE);
        let led = members.first().is_some_and(|m| !m.bot.is_empty());
        ensure!(led, Trouble("a topic needs a bot to lead it", "话题需要一个机器人带队"));
        let now = now_ms();
        let mut topic = Topic {
            id: short_id(),
            title: title.to_string(),
            folder: folder.to_string(),
            parts: 1,
            created: now,
            updated: now,
            ..Default::default()
        };
        for member in members {
            join(&mut topic, member)?;
        }
        self.change(|index| {
            index.topics.push(topic.clone());
            Ok(topic.clone())
        })
    }

    pub fn rename(&self, id: &str, title: &str) -> Result<()> {
        let title = title.trim();
        ensure!(!title.is_empty(), NO_TITLE);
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

    /// Adds a member; one with the same name gets a number. Returns it as it was added. A bot
    /// leads from then on if none did.
    pub fn add_member(&self, id: &str, member: &Member) -> Result<Member> {
        self.change_topic(id, |t| {
            ensure!(!t.archived, ARCHIVED);
            join(t, member.clone())
        })
    }

    pub fn remove_member(&self, id: &str, member: &str) -> Result<()> {
        self.change_topic(id, |t| {
            ensure!(t.member(member).is_some(), NOT_IN_IT);
            if t.leader().is_some_and(|m| m.id == member) {
                let other = t.members.iter().find(|m| m.id != member && !m.bot.is_empty());
                t.lead = other.context("a topic needs a bot; bring in another one first")?.id.clone();
            }
            t.members.retain(|m| m.id != member);
            Ok(())
        })
    }

    pub fn set_lead(&self, id: &str, member: &str) -> Result<()> {
        self.change_topic(id, |t| {
            let member = t.member(member).context(NOT_IN_IT)?;
            ensure!(!member.bot.is_empty(), "only a bot can lead a topic");
            t.lead = member.id.clone();
            Ok(())
        })
    }

    pub fn set_muted(&self, id: &str, member: &str, muted: bool) -> Result<()> {
        self.change_topic(id, |t| {
            let member = t.members.iter_mut().find(|m| m.id == member);
            member.context(NOT_IN_IT)?.muted = muted;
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
        ensure!(!topic.archived, ARCHIVED);
        let leader = topic.leader().context(Trouble(
            "no bot leads this topic; add one first",
            "这个话题没有机器人带队，请先加一个",
        ))?;
        let text = draft.text.trim();
        let empty = text.is_empty() && draft.files.is_empty();
        ensure!(!empty, Trouble("there is nothing to post", "没有可发的内容"));
        ensure!(
            text.len() <= MAX_TEXT_BYTES,
            Trouble(
                "that is too long; put it in a file and post its path",
                "内容太长，请写进文件，再发文件路径"
            )
        );
        let author = match from {
            "" => None,
            _ => Some(topic.member(from).context(NOT_IN_IT)?),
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
            to.push(leader.id.clone());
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
        ensure!(!topic.archived, ARCHIVED);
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
            ensure!(tries < 50, TOO_BUSY);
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

    /// What the caller reads from the topic counts as told.
    pub fn read_as(&self, id: &str, caller: &Caller, since: u64) -> Result<Vec<Post>> {
        let posts = self.posts(&self.topic(id)?, since)?;
        if let Some(last) = posts.last().map(|p| p.number) {
            self.saw(id, caller, since, last)?;
        }
        Ok(posts)
    }

    /// The caller knows the posts after `since` up to `last`. Nothing changes if it hasn't heard
    /// of others before them.
    pub fn saw(&self, id: &str, caller: &Caller, since: u64, last: u64) -> Result<()> {
        self.change_topic(id, |t| {
            let Some(member) = t.seat(caller).map(|m| m.id.clone()) else { return Ok(()) };
            let member = t.members.iter_mut().find(|m| m.id == member).expect("it has a seat");
            if since <= member.seen() {
                member.told = last.max(member.told);
            }
            Ok(())
        })
    }

    /// A note on what is new in the caller's topics, each post only once. An agent at work gets
    /// one right away when something was decided, and otherwise only now and then; one that was
    /// just spoken to always does.
    pub fn news(&self, caller: &Caller, spoken_to: bool) -> Result<Option<String>> {
        let mut parts = Vec::new();
        let mut room = NOTE_LINES;
        for topic in self.list()?.iter().filter(|t| !t.archived) {
            let Some(member) = topic.seat(caller) else { continue };
            let seen = member.seen();
            if topic.latest <= seen {
                continue;
            }
            let posts = self.posts(topic, seen)?;
            let new: Vec<&Post> = posts.iter().filter(|p| p.from != member.id).collect();
            let Some(last) = posts.last().map(|p| p.number).filter(|_| !new.is_empty()) else {
                continue;
            };
            let now = now_ms();
            let noted = member.noted;
            let decided = new.iter().any(|p| p.kind == PostKind::Decision);
            if !spoken_to && !decided && now - noted.at < NOTE_GAP_MS {
                continue;
            }
            let mine = self.change_topic(&topic.id, |t| {
                let Some(m) = t.members.iter_mut().find(|m| m.id == member.id) else {
                    return Ok(false);
                };
                // Two tools that end together both ask.
                let first = m.seen() < last;
                if first {
                    m.noted = Noted { post: last, at: now };
                }
                Ok(first)
            })?;
            if !mine {
                continue;
            }
            let mut part = format!("{:?} ({}), {} new:", topic.title, topic.id, new.len());
            let shown = &new[new.len().saturating_sub(room)..];
            room -= shown.len();
            if shown.len() < new.len() {
                part += &format!("\n- {} earlier", new.len() - shown.len());
            }
            for post in shown {
                part += &format!("\n- #{} {}{}: {}", post.number, author(post), tag(post), post.headline());
            }
            parts.push(part);
        }
        let karas = crate::cli::workspace_cli::own_command().unwrap_or_else(|| "Karas".to_string());
        Ok((!parts.is_empty()).then(|| {
            format!(
                "[Karas topics] New since you last heard:\n{}\n\
                 This is only for you to know: go on with what you were asked to do, and don't \
                 answer or mention it. If it matters for your work, read it with \
                 {karas} topic read <id> --since <#>.",
                parts.join("\n")
            )
        }))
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
            let session = sessions.session_of(&member)?;
            let live = session.is_some();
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
            let text = message(&topic, &member, &news, !live || !member.met);
            let sent = match session {
                Some(address) => sessions.send(&address, &text).map(|()| address),
                None => sessions.start(&topic, &member, &text),
            };
            let failed = sent.as_ref().err().map(|err| format!("{err:#}"));
            // It goes with what the member is told next, and would be there twice if told again.
            let typed = sent.as_ref().is_err_and(|err| err.downcast_ref() == Some(&LEFT_IN_INPUT));
            self.change_topic(id, |t| {
                let calls = t.calls;
                if let Some(m) = t.members.iter_mut().find(|m| m.id == member_id) {
                    m.starting = 0;
                    match &sent {
                        Ok(address) => (m.address, m.met) = (address.clone(), true),
                        Err(_) if typed => m.met = true,
                        Err(_) => m.told = member.told,
                    }
                }
                if sent.is_err() && !typed {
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
        bail!(TOO_BUSY)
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

fn join(topic: &mut Topic, mut member: Member) -> Result<Member> {
    let twice = !member.bot.is_empty() && topic.members.iter().any(|m| m.bot == member.bot);
    ensure!(!twice, "{} is in this topic already", member.name);
    let same = |m: &Member| !member.address.is_empty() && m.address == member.address;
    ensure!(!topic.members.iter().any(same), "{} is in this topic already", member.address);
    let taken = |name: &str| topic.members.iter().any(|m| m.name.eq_ignore_ascii_case(name));
    if taken(&member.name) {
        let base = member.name.clone();
        member.name = (2..).map(|n| format!("{base} {n}")).find(|n| !taken(n)).unwrap_or(base);
    }
    member.told = topic.latest;
    if topic.leader().is_none() && !member.bot.is_empty() {
        topic.lead = member.id.clone();
    }
    topic.members.push(member.clone());
    Ok(member)
}

fn author(post: &Post) -> &str {
    if post.from.is_empty() { "the user" } else { &post.name }
}

fn tag(post: &Post) -> String {
    match (post.kind, post.settles) {
        (PostKind::Question, _) => ", a question".to_string(),
        (PostKind::Decision, Some(n)) => format!(", settles #{n}"),
        _ => String::new(),
    }
}

/// What a member is told: the posts that call it in full, and headlines of the others. The phone
/// app reads it again to show it as what it is, see `called` in its `desk/items.ts`.
fn message(topic: &Topic, member: &Member, news: &[Post], first: bool) -> String {
    let leads = topic.is_led_by(member);
    let mut out = format!("[Topic \"{}\"]", topic.title);
    if first {
        let others: Vec<&str> =
            topic.members.iter().filter(|m| m.id != member.id).map(|m| m.name.as_str()).collect();
        out += &format!(" You are {} in this group chat with the user", member.name);
        if !others.is_empty() {
            out += &format!(" and {}", others.join(", "));
        }
        out += ". It is an inbox beside your work: only posts that call you come to you by \
                themselves.";
        if leads {
            out += " You lead it: say who does what, bring in who is missing, leave decisions to \
                    the user, and archive it when the work is done.";
        } else if let Some(leader) = topic.leader() {
            out += &format!(" {} leads it.", leader.name);
        }
    }
    let (calls, rest): (Vec<_>, Vec<_>) = news
        .iter()
        .filter(|p| p.from != member.id)
        .partition(|p| p.to.contains(&member.id));
    let rest: Vec<&Post> = rest.into_iter().filter(|p| p.number > member.noted.post).collect();
    for post in calls {
        out += &format!("\n\n#{} from {}{}:\n{}", post.number, author(post), tag(post), post.text);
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
            out += &format!("\n- #{} {}{}: {}", post.number, author(post), tag(post), post.headline());
        }
    }
    let karas = crate::cli::workspace_cli::own_command().unwrap_or_else(|| "Karas".to_string());
    let id = &topic.id;
    out += &format!(
        "\n\nNobody in the topic sees this session. Do the work here, then post what the others \
         need: a result, a blocker, a question. Don't wait for answers: end your turn, and a post \
         that calls you starts the next one.\n\
         {karas} topic post {id} \"<text>\"   @Name in the text calls that member, and without one \
         nobody is called; --ask makes it a question; --settles <#> answers one; --file <path> \
         adds a file; text - reads stdin\n\
         {karas} topic read {id}   what was said before"
    );
    if leads {
        out += &format!(
            "\n{karas} topic add {id} <bot, agent or session>, topic remove {id} <member>, \
             topic archive {id} [<note>]"
        );
    }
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
        deaf: Cell<bool>,
    }

    impl Sessions for Fake {
        fn session_of(&self, member: &Member) -> Result<Option<String>> {
            Ok(self.live.borrow().iter().find(|a| **a == member.address).cloned())
        }
        fn send(&self, address: &str, text: &str) -> Result<()> {
            self.said.borrow_mut().push((address.to_string(), text.to_string()));
            ensure!(!self.deaf.get(), LEFT_IN_INPUT);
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
        let members = ["Scout", "Scout 2", "小鸦"].map(|n| Member::new(n, n, "omp"));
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
    fn what_is_left_in_the_input_of_a_member_is_not_typed_again() {
        let (topics, topic) = setup();
        let sessions = Fake::default();
        topics.post(&topic.id, "", &say("first")).unwrap();
        topics.call_members(&sessions, &topic.id).unwrap();
        sessions.deaf.set(true);
        topics.post(&topic.id, "", &say("second")).unwrap();
        let calls = topics.call_members(&sessions, &topic.id).unwrap();
        assert!(matches!(&calls[..], [(_, Call::Failed(_))]));
        sessions.deaf.set(false);
        topics.post(&topic.id, "", &say("third")).unwrap();
        topics.call_members(&sessions, &topic.id).unwrap();
        let said = sessions.said.borrow();
        assert_eq!(said.len(), 3);
        assert_eq!(said.iter().filter(|(_, text)| text.contains("second")).count(), 1);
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

    #[test]
    fn a_bot_leads_every_topic() {
        let topics = Topics::new(Memory::default());
        let [scout, claude] = [Member::new("Scout", "b1", "omp"), Member::new("Claude", "", "claude")];
        assert!(topics.create("Release", "/", vec![claude.clone(), scout.clone()]).is_err());
        let topic = topics.create("Release", "/", vec![scout.clone(), claude.clone()]).unwrap();
        let id = &topic.id;
        assert_eq!(topic.lead, scout.id);
        assert!(topics.set_lead(id, &claude.id).is_err() && topics.remove_member(id, &scout.id).is_err());
        let other = topics.add_member(id, &Member::new("Atlas", "b2", "omp")).unwrap();
        assert_eq!(topics.topic(id).unwrap().lead, scout.id);
        assert!(topics.add_member(id, &other).is_err(), "a bot is in it only once");
        topics.remove_member(id, &scout.id).unwrap();
        assert_eq!(topics.topic(id).unwrap().lead, other.id);

        // One from before that rule is led by the first bot in it, and without any goes on once
        // there is one.
        topics.change_topic(id, |t| Ok(t.lead = claude.id.clone())).unwrap();
        assert_eq!(topics.post(id, "", &say("hello")).unwrap().to, [other.id]);
        let old = |t: &mut Topic| Ok(t.members.retain(|m| m.bot.is_empty()));
        topics.change_topic(id, old).unwrap();
        assert!(topics.post(id, "", &say("hello")).is_err());
        topics.add_member(id, &scout).unwrap();
        assert_eq!(topics.post(id, "", &say("hello")).unwrap().to, [scout.id]);
    }

    #[test]
    fn a_session_that_is_there_is_called_and_told_once_what_the_topic_is() {
        let topics = Topics::new(Memory::default());
        let worker = Member { address: "t7".to_string(), ..Member::new("Fixer", "", "omp") };
        let members = vec![Member::new("Scout", "b1", "omp"), worker.clone()];
        let topic = topics.create("Release", "/", members).unwrap();
        assert!(topics.add_member(&topic.id, &worker).is_err(), "a session is in it only once");
        let sessions = Fake::default();
        sessions.live.borrow_mut().push("t7".to_string());
        for text in ["@Fixer look", "@Fixer again"] {
            topics.post(&topic.id, "", &say(text)).unwrap();
            topics.call_members(&sessions, &topic.id).unwrap();
        }
        let said = sessions.said.borrow();
        assert!(said.len() == 2 && said.iter().all(|(to, _)| to == "t7"), "{said:?}");
        assert!(said[0].1.contains("You are Fixer") && !said[1].1.contains("You are Fixer"));
    }

    #[test]
    fn a_note_tells_what_is_new_once_and_not_too_often() {
        let (topics, topic) = setup();
        let (id, sessions) = (&topic.id, Fake::default());
        topics.post(id, "", &say("@Scout 2 first job")).unwrap();
        topics.call_members(&sessions, id).unwrap();
        let worker = Caller { session: "Scout 2-0".to_string(), bot: "Scout 2".to_string() };
        let news = |spoken_to| topics.news(&worker, spoken_to).unwrap();
        assert_eq!(news(true), None, "it was called with that");

        let from = |n: usize, text: &str| topics.post(id, &topic.members[n].id, &say(text)).unwrap();
        from(0, "the port is 80");
        from(1, "its own");
        let note = news(false).unwrap();
        assert!(note.contains("1 new") && note.contains("#2 Scout: the port is 80"), "{note}");
        assert_eq!(news(true), None);

        // Soon after, only a decision is worth it, and it brings the rest along.
        from(0, "just talk");
        assert_eq!(news(false), None);
        let ask = Draft { question: true, ..say("80 or 81?") };
        let question = topics.post(id, &topic.members[0].id, &ask).unwrap().number;
        topics.post(id, "", &Draft { settles: Some(question), ..say("81") }).unwrap();
        let note = news(false).unwrap();
        assert!(note.contains("just talk") && note.contains("the user, settles #5: 81"), "{note}");

        // A call doesn't say again what a note did.
        topics.post(id, "", &say("@Scout 2 go on")).unwrap();
        topics.call_members(&sessions, id).unwrap();
        let said = sessions.said.borrow();
        let last = said.iter().rfind(|(to, _)| to == "Scout 2-0").unwrap();
        assert!(last.1.contains("go on") && !last.1.contains("Also new"), "{}", last.1);

        // A bot nobody called hears of all of it in its main session.
        let other = Caller { session: "t9".to_string(), bot: "小鸦".to_string() };
        let note = topics.news(&other, false).unwrap().unwrap();
        assert!(note.contains("7 new"), "{note}");
        assert_eq!(topics.news(&other, true).unwrap(), None);
        let stranger = Caller { session: "t8".to_string(), ..Default::default() };
        assert_eq!(topics.news(&stranger, true).unwrap(), None);
    }
}
