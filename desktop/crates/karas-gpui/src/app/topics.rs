//! What the app keeps of topics and what it does with them. They live in herdr-core, so agents and
//! other devices change them too; the core says when, and they are read again.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{AnyElement, AnyWindowHandle, Context, Entity, Focusable, ScrollHandle, Window};
use karas_core::bots::topic::{Call, Draft, Member, Post, Topic, Topics};
use karas_core::cli::topic_cli::{Runner, agent_name, find_member};
use karas_core::herdr::{HerdrClient, HerdrPane};
use karas_core::system::i18n::{Lang, Trouble, tr};

use super::launch::OFFLINE;
use super::telling::About;
use super::{KarasApp, defer_win};
use crate::chat::composer_extras::ComposerDraft;
use crate::content::chat_selection::clear_selection;
use crate::picture::notes::Desk;
use crate::platform::opening::{self, Kind};
use crate::settings::settings_modal::launchable_agents;
use crate::sidebar::topic_view::{
    Candidate, OnTopic, TopicAction, TopicPageProps, render_topic_header, render_topic_page,
};
use crate::ui::components::KarasTextInput;

pub(super) struct TopicsState {
    pub(super) list: Vec<Topic>,
    pub(super) open: Option<String>,
    pub(super) input: Entity<KarasTextInput>,
    pub(super) mention_idx: usize,
    /// Of the open topic, as far as they were read.
    posts: Vec<Post>,
    posts_read: bool,
    pub(super) scroll: ScrollHandle,
    panel: bool,
    confirm_delete: bool,
    answering: Option<u64>,
    sending: bool,
    polling: bool,
    /// Something changed since the last read began, or that read failed.
    stale: bool,
    /// The list was read once. What was there before isn't news.
    pub(super) loaded: bool,
}

impl TopicsState {
    pub(super) fn new(input: Entity<KarasTextInput>) -> Self {
        Self {
            list: Vec::new(),
            open: None,
            input,
            mention_idx: 0,
            posts: Vec::new(),
            posts_read: false,
            scroll: ScrollHandle::new(),
            panel: true,
            confirm_delete: false,
            answering: None,
            sending: false,
            polling: false,
            stale: false,
            loaded: false,
        }
    }

    /// This document in the core changed; without a name, any may have.
    pub(super) fn note_change(&mut self, doc: Option<&str>) {
        self.stale |= doc.is_none_or(|name| name.starts_with("karas.topic"));
    }

    /// The main area is a topic's.
    pub(super) fn is_shown(&self) -> bool {
        self.open.is_some()
    }

    /// An archived one takes no more messages.
    pub(super) fn has_composer(&self) -> bool {
        self.topic().is_some_and(|topic| !topic.archived)
    }

    fn topic(&self) -> Option<&Topic> {
        let id = self.open.as_ref()?;
        self.list.iter().find(|t| t.id == *id)
    }
}

/// Where what is written for a bot without a session is kept among the drafts.
pub(super) fn bot_key(bot: &str) -> String {
    format!("bot:{bot}")
}

/// Where a topic's unsent message is kept among the drafts.
pub(super) fn draft_key(topic: &str) -> String {
    format!("topic:{topic}")
}

const NOT_DONE: Trouble = Trouble("The topic is as it was", "话题没有改动");

/// What a poll found.
struct News {
    list: Vec<Topic>,
    /// New posts by topic.
    posts: HashMap<String, Vec<Post>>,
}

impl KarasApp {
    /// The input that takes what is typed while nothing has the focus.
    pub(super) fn main_input(&self) -> &Entity<KarasTextInput> {
        if self.topics.open.is_some() {
            &self.topics.input
        } else {
            &self.composer_input
        }
    }

    /// Whether the session belongs to a topic that is still going on; those are listed there.
    pub(super) fn is_topic_session(&self, pane: &HerdrPane) -> bool {
        !pane.topic.is_empty()
            && self.topics.list.iter().any(|t| {
                t.id == pane.topic
                    && !t.archived
                    && t.members.iter().any(|m| m.address == pane.address)
            })
    }

    pub(super) fn refresh_changed_topics(&mut self, cx: &mut Context<Self>) {
        if self.topics.stale {
            self.poll_topics(cx);
        }
    }

    pub(super) fn poll_topics(&mut self, cx: &mut Context<Self>) {
        self.topics.stale = true;
        let Some(client) = self.herdr.clone().filter(|_| !self.topics.polling) else { return };
        self.topics.stale = false;
        self.topics.polling = true;
        let open = self.topics.open.clone();
        let mut seen: HashMap<String, u64> =
            self.topics.list.iter().map(|t| (t.id.clone(), t.latest)).collect();
        if let Some(open) = &open {
            seen.insert(open.clone(), self.topics.posts.last().map_or(0, |p| p.number));
        }
        let loaded = self.topics.loaded;
        cx.spawn(async move |this, cx| {
            let news = cx
                .background_executor()
                .spawn(async move { read_news(client, open.as_deref(), &seen, loaded) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.topics.polling = false;
                match news {
                    Ok(news) => {
                        app.take_topics(news, cx);
                        app.refresh_changed_topics(cx);
                    }
                    // Tried again with the next look at the core.
                    Err(err) => {
                        log::warn!("topics can't be read: {err:#}");
                        app.topics.stale = true;
                    }
                }
            });
        })
        .detach();
    }

    fn take_topics(&mut self, news: News, cx: &mut Context<Self>) {
        let News { list, mut posts } = news;
        if let Some(open) = self.topics.open.clone() {
            let last = self.topics.posts.last().map_or(0, |p| p.number);
            let new: Vec<Post> = posts
                .remove(&open)
                .unwrap_or_default()
                .into_iter()
                .filter(|p| p.number > last)
                .collect();
            if !new.is_empty() {
                let first = self.topics.posts.is_empty();
                let end = f32::from(self.topics.scroll.max_offset().y);
                let near_end = f32::from(self.topics.scroll.offset().y) <= 60.0 - end;
                self.topics.posts.extend(new);
                if first || near_end {
                    self.topics.scroll.scroll_to_bottom();
                }
                cx.notify();
            }
            if !self.topics.posts_read && list.iter().any(|t| t.id == open) {
                self.topics.posts_read = true;
                cx.notify();
            }
        }
        for (id, posts) in &posts {
            let Some(topic) = list.iter().find(|t| t.id == *id) else { continue };
            // What members say to each other isn't for the user.
            for post in posts.iter().filter(|p| !p.from.is_empty() && p.to.is_empty()) {
                let said = format!("{}: {}", post.name, post.headline());
                self.post_topic_notice(id, &topic.title, &said, cx);
            }
        }
        if self.topics.open.as_ref().is_some_and(|open| !list.iter().any(|t| t.id == *open))
            && self.topics.loaded
        {
            self.leave_topic(cx);
        }
        if self.topics.loaded {
            // One that a bot just started is seen, even if the bot was folded.
            let known = |id: &str| self.topics.list.iter().any(|t| t.id == id);
            let new = list.iter().filter(|t| !known(&t.id)).filter_map(Topic::leader);
            self.expanded_bots.extend(new.map(|m| m.bot.clone()));
        }
        self.topics.loaded = true;
        if self.topics.list != list {
            self.topics.list = list;
            self.recompute_partition();
            cx.notify();
        }
        self.forget_gone_workspace();
    }

    /// Puts what is written for the open topic away and shows sessions again.
    pub(super) fn leave_topic(&mut self, cx: &mut Context<Self>) {
        if !self.topics.is_shown() {
            return;
        }
        if let Some(open) = self.topics.open.take() {
            let text = self.topics.input.read(cx).text().to_string();
            self.composer_mem.save_draft(&draft_key(&open), ComposerDraft::new(text, Vec::new()));
        }
        clear_selection();
        self.sync_terminal(cx);
        cx.notify();
    }

    pub(super) fn open_topic(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.topics.open.as_ref() != Some(&id) {
            self.leave_topic(cx);
            let draft = self.composer_mem.take_draft(&draft_key(&id));
            self.topics.input.update(cx, |input, cx| input.set_text(draft.text, cx));
            self.topics.posts.clear();
            self.topics.posts_read = false;
            self.topics.answering = None;
            self.topics.confirm_delete = false;
            self.topics.scroll = ScrollHandle::new();
            // Its row is under the bot that leads it.
            let topic = self.topics.list.iter().find(|t| t.id == id);
            if let Some(leader) = topic.and_then(Topic::leader) {
                self.expanded_bots.insert(leader.bot.clone());
            }
            self.topics.open = Some(id.clone());
        }
        self.follow_topic_to_workspace(&id, cx);
        self.model_menu_open = false;
        self.effort_menu_open = false;
        clear_selection();
        self.sync_terminal(cx);
        let focus = self.topics.input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.poll_topics(cx);
        cx.notify();
    }

    /// Runs `change` off the main thread, says so if it fails, and reads the topics again.
    fn change_topics<R: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&Topics<HerdrClient>) -> anyhow::Result<R> + Send + 'static,
        then: impl FnOnce(&mut Self, Option<R>, &mut Context<Self>) + 'static,
    ) {
        let Some(client) = self.herdr.clone() else {
            self.show_error(About::Other, tr(self.lang, NOT_DONE.0, NOT_DONE.1), &OFFLINE.into(), cx);
            then(self, None, cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move { change(&Topics::new(client)) })
                .await;
            let _ = this.update(cx, |app, cx| {
                let what = tr(app.lang, NOT_DONE.0, NOT_DONE.1);
                let done = done.map_err(|err| app.show_error(About::Other, what, &err, cx)).ok();
                then(app, done, cx);
                app.poll_topics(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn change_open_topic(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&Topics<HerdrClient>, &str) -> anyhow::Result<()> + Send + 'static,
    ) {
        if let Some(id) = self.topics.open.clone() {
            self.change_topics(cx, move |topics| change(topics, &id), |_, _, _| {});
        }
    }

    /// What to say of the open topic if no bot leads it.
    pub(super) fn leaderless(&self) -> Option<&'static str> {
        let topic = self.topics.topic().filter(|t| !t.archived && t.leader().is_none());
        topic.map(|_| {
            tr(
                self.lang,
                "No bot leads this topic. Add one to go on.",
                "这个话题没有机器人带队，加一个机器人才能继续。",
            )
        })
    }

    pub(super) fn is_topic_panel_open(&self) -> bool {
        self.topics.is_shown() && self.topics.panel
    }

    /// Members that can be picked for the `@` being typed, and the one Enter takes.
    pub(super) fn offered_members(&self, cx: &Context<Self>) -> Option<(Vec<Member>, usize)> {
        let fit = self.topic_mentions(self.topics.input.read(cx).text());
        (!fit.is_empty()).then(|| (fit.into_iter().cloned().collect(), self.topics.mention_idx))
    }

    /// Members that fit the `@` being typed.
    fn topic_mentions(&self, text: &str) -> Vec<&Member> {
        let Some(topic) = self.topics.topic() else { return Vec::new() };
        let Some(at) = text.rfind('@') else { return Vec::new() };
        let query = text[at + 1..].to_lowercase();
        if query.contains(char::is_whitespace)
            || text[..at].chars().next_back().is_some_and(|c| c.is_ascii_alphanumeric())
        {
            return Vec::new();
        }
        topic.members.iter().filter(|m| m.name.to_lowercase().starts_with(&query)).collect()
    }

    /// Enter in the message box: takes the offered name, or sends.
    pub(super) fn submit_topic(&mut self, window_send: bool, cx: &mut Context<Self>) {
        let text = self.topics.input.read(cx).text().to_string();
        let offered = self.topic_mentions(&text);
        // A name that is written out is sent, not completed again.
        let whole = |m: &&&Member| !text.to_lowercase().ends_with(&format!("@{}", m.name.to_lowercase()));
        let pick = offered.get(self.topics.mention_idx.min(offered.len().saturating_sub(1)));
        if !window_send && let Some(name) = pick.filter(whole).map(|m| m.name.clone()) {
            self.insert_topic_mention(&name, cx);
            return;
        }
        let Some(id) = self.topics.open.clone().filter(|_| !self.topics.sending) else { return };
        if text.trim().is_empty() {
            return;
        }
        let draft =
            Draft { text: text.clone(), settles: self.topics.answering, ..Default::default() };
        self.topics.input.update(cx, |input, cx| input.clear(cx));
        self.post_to_topic(id, draft, Some(text), cx);
    }

    /// `restore` goes back into the message box if it can't be posted.
    fn post_to_topic(
        &mut self,
        id: String,
        draft: Draft,
        restore: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.topics.sending = true;
        let answered = self.topics.answering.take();
        let topic = id.clone();
        self.change_topics(
            cx,
            move |topics| topics.post(&topic, "", &draft),
            move |app, posted, cx| {
                app.topics.sending = false;
                match posted {
                    Some(_) => app.call_topic_members(id, cx),
                    None if app.topics.open.as_ref() == Some(&id) => {
                        app.topics.answering = answered;
                        if let Some(text) = restore {
                            app.topics.input.update(cx, |input, cx| input.set_text(text, cx));
                        }
                    }
                    None => {}
                }
            },
        );
    }

    fn call_topic_members(&mut self, id: String, cx: &mut Context<Self>) {
        self.topics.scroll.scroll_to_bottom();
        let Some(client) = self.herdr.clone() else { return };
        let runner = Runner { client, workspace: self.workspace.clone() };
        self.change_topics(
            cx,
            move |topics| topics.call_members(&runner, &id),
            |app, calls, cx| {
                let failed = calls.into_iter().flatten().find_map(|(name, call)| match call {
                    Call::Failed(why) => Some((name, why)),
                    _ => None,
                });
                if let Some((name, why)) = failed {
                    let what = tr(app.lang, "couldn't be called", "没叫到");
                    app.show_error(About::Other, &format!("{name} {what}"), &anyhow::anyhow!(why), cx);
                }
            },
        );
    }

    fn insert_topic_mention(&mut self, name: &str, cx: &mut Context<Self>) {
        self.topics.input.update(cx, |input, cx| {
            let text = input.text();
            let start = text.rfind('@').unwrap_or(text.len());
            let next = format!("{}@{name} ", &text[..start]);
            input.set_text(next, cx);
        });
        self.topics.mention_idx = 0;
        cx.notify();
    }

    /// Ends the sessions that only ran for the topic.
    fn end_topic_sessions(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(client) = self.herdr.clone() else { return };
        let (id, outbox) = (id.to_string(), self.outbox.clone());
        cx.background_executor()
            .spawn(async move {
                // Asked for now: the sidebar may not know of one that was just started.
                let sessions = match client.fetch_snapshot() {
                    Ok(snapshot) => snapshot.panes,
                    Err(err) => return log::warn!("sessions of topic {id} go on: {err:#}"),
                };
                for pane in sessions.iter().filter(|p| p.topic == id) {
                    if let Err(err) = outbox.close(&client, &pane.address) {
                        log::warn!("{} didn't end: {err:#}", pane.address);
                    }
                }
            })
            .detach();
    }

    pub(super) fn on_topic_action(
        &mut self,
        action: TopicAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(action, TopicAction::Delete) {
            self.topics.confirm_delete = false;
        }
        match action {
            TopicAction::Open(id) => self.open_topic(id, window, cx),
            TopicAction::Send => self.submit_topic(true, cx),
            TopicAction::Mention(name) => self.insert_topic_mention(&name, cx),
            TopicAction::Answer(number) => {
                self.topics.answering = number;
                let focus = self.topics.input.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
            }
            TopicAction::TogglePanel => self.topics.panel = !self.topics.panel,
            TopicAction::OpenSession(member) => {
                let address =
                    self.topics.topic().and_then(|t| t.member(&member)).map(|m| m.address.clone());
                let pane = address
                    .and_then(|a| self.sessions.snapshot().panes.iter().find(|p| p.address == a))
                    .map(|p| p.id.clone());
                if let Some(pane) = pane {
                    self.select_pane(pane, cx);
                }
            }
            TopicAction::Lead(member) => {
                self.change_open_topic(cx, move |topics, id| topics.set_lead(id, &member));
            }
            TopicAction::Mute(member, muted) => {
                self.change_open_topic(cx, move |topics, id| topics.set_muted(id, &member, muted));
            }
            TopicAction::Remove(member) => {
                self.change_open_topic(cx, move |topics, id| topics.remove_member(id, &member));
            }
            TopicAction::Add(name) => match find_member(&name, &self.workspace.bots) {
                Ok(member) => self.change_open_topic(cx, move |topics, id| {
                    topics.add_member(id, &member).map(|_| ())
                }),
                Err(err) => {
                    self.show_error(About::Other, tr(self.lang, NOT_DONE.0, NOT_DONE.1), &err, cx);
                }
            },
            TopicAction::Archive => {
                let Some(id) = self.topics.open.clone() else { return };
                let topic = id.clone();
                self.change_topics(
                    cx,
                    move |topics| topics.archive(&topic, "", ""),
                    move |app, done, cx| {
                        if done.is_some() {
                            app.end_topic_sessions(&id, cx);
                        }
                    },
                );
            }
            TopicAction::Delete if !self.topics.confirm_delete => self.topics.confirm_delete = true,
            TopicAction::Delete => {
                let Some(id) = self.topics.open.clone() else { return };
                self.leave_topic(cx);
                self.composer_mem.take_draft(&draft_key(&id));
                let topic = id.clone();
                self.change_topics(
                    cx,
                    move |topics| topics.delete(&topic),
                    move |app, done, cx| {
                        if done.is_some() {
                            app.end_topic_sessions(&id, cx);
                        }
                    },
                );
            }
            TopicAction::OpenFile(path) => opening::open(Kind::Named, path),
            TopicAction::ActOnNotice => self.act_on_update(cx),
            TopicAction::CloseNotice => self.close_notice(cx),
            TopicAction::Lightbox(item) => {
                let Some(id) = self.topics.open.clone() else { return };
                self.open_picture(item, Desk::Topic(id), cx);
            }
            TopicAction::FormChange(form, field, value) => {
                self.openui_form_state.entry(form).or_default().insert(field, value);
            }
            TopicAction::FormSubmit { by, key, values } => {
                let Some(id) = self.topics.open.clone() else { return };
                self.submitted_openui.insert(key);
                let lines = values.iter().map(|(field, value)| {
                    let text = value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string());
                    format!("{field}: {text}")
                });
                let text = format!("@{by}\n{}", lines.collect::<Vec<_>>().join("\n"));
                self.post_to_topic(id, Draft { text, ..Default::default() }, None, cx);
            }
        }
        cx.notify();
    }

    fn topic_actions(&self, wh: AnyWindowHandle, cx: &mut Context<Self>) -> OnTopic {
        let (entity, acx) = (cx.entity(), cx.to_async());
        Arc::new(move |action| {
            defer_win(&acx, wh, &entity, move |a, window, cx| {
                a.on_topic_action(action, window, cx);
            });
        })
    }

    /// Who can take part in a topic: the bots, then the installed agents.
    fn topic_candidates(&self) -> Vec<Candidate<'_>> {
        let bots = self.workspace.bots.iter().filter(|b| !b.name.trim().is_empty()).map(|b| {
            Candidate { name: b.name.trim().to_string(), agent: "omp".to_string(), bot: Some(b) }
        });
        let agents = launchable_agents(&self.sessions.snapshot().installed_agents).into_iter();
        let agents = agents
            .filter(|agent| agent != "shell")
            .map(|agent| Candidate { name: agent_name(&agent), agent, bot: None });
        bots.chain(agents).collect()
    }

    /// The header and page of the open topic.
    pub(super) fn render_topics(
        &self,
        wh: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) -> Option<(gpui::Div, AnyElement)> {
        let (th, lang) = (self.theme, self.lang);
        let on = self.topic_actions(wh, cx);
        let bots = &self.workspace.bots;

        let topic = self.topics.topic()?;
        let sessions: HashMap<String, &HerdrPane> = topic
            .members
            .iter()
            .filter_map(|m| {
                let pane = self.sessions.snapshot().panes.iter().find(|p| p.address == m.address)?;
                Some((m.id.clone(), pane))
            })
            .collect();
        let subtitle = match (topic.archived, lang) {
            (true, _) => tr(lang, "Archived", "已归档").to_string(),
            (_, Lang::Zh) => format!("{} 位成员", topic.members.len()),
            _ if topic.members.len() == 1 => "1 member".to_string(),
            _ => format!("{} members", topic.members.len()),
        };
        let panel = Some(self.topics.panel);
        let header = render_topic_header(&topic.title, &subtitle, panel, th, lang, &on);
        let is_in = |bot: &str| topic.members.iter().any(|m| m.bot == bot);
        let mut candidates = self.topic_candidates();
        candidates.retain(|c| c.bot.is_none_or(|b| !is_in(&b.id)));
        let page = render_topic_page(TopicPageProps {
            topic,
            posts: &self.topics.posts,
            loading: !self.topics.posts_read,
            bots,
            candidates: &candidates,
            sessions: &sessions,
            theme: th,
            lang,
            chat: &self.cfg.chat,
            svg_renderer: cx.svg_renderer(),
            input: self.topics.input.clone(),
            scroll: self.topics.scroll.clone(),
            panel_open: self.topics.panel,
            exits: &self.exits,
            confirm_delete: self.topics.confirm_delete,
            answering: self.topics.answering,
            form_state: &self.openui_form_state,
            submitted_forms: &self.submitted_openui,
            on,
        });
        Some((header, page))
    }
}

/// The topics, and what was posted since `seen`. The user has read the open one.
fn read_news(
    client: HerdrClient,
    open: Option<&str>,
    seen: &HashMap<String, u64>,
    loaded: bool,
) -> anyhow::Result<News> {
    let topics = Topics::new(client);
    let mut list = topics.list()?;
    let mut posts = HashMap::new();
    for topic in &mut list {
        let is_open = open == Some(topic.id.as_str());
        let since = seen.get(&topic.id).copied().unwrap_or(0);
        if topic.latest > since && (is_open || loaded) {
            posts.insert(topic.id.clone(), topics.posts(topic, since)?);
        }
        if is_open && topic.read < topic.latest {
            topics.mark_read(&topic.id, topic.latest)?;
            topic.read = topic.latest;
        }
    }
    Ok(News { list, posts })
}
