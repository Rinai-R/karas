//! What the chat panels show: transcripts read off the main thread, and the side chat
//! that lives beside the active session.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnimationExt, AnyElement, AnyWindowHandle, ClipboardItem, Context, Focusable, SpringAnimation,
    Window, div, prelude::*, px,
};
use karas_core::herdr::HerdrPane;
use karas_core::i18n::{Trouble, tr};
use karas_core::openui::{build_openui_submit_payload, parse_openui_echo};
use karas_core::sessions::Field;
use karas_core::transcript::{
    ChatItemKind, Commands, ToolCall, ToolKind, TranscriptLoad, TranscriptSnapshot, TranscriptStore,
    running_commands,
};
use karas_core::watch::{Watch, watch};
use futures::StreamExt;

use super::{KarasApp, Origin, defer_app, defer_win};
use crate::chat_selection::{clear_selection, selected_text, selection_id};
use crate::chat_view::is_model_selected;
use crate::motion::{HDS_SPRING, Inert, REVEAL_CLOSE};
use crate::side_chat::{
    SIDE_CHAT_W, SideChatCallbacks, SideChatProps, compose_question, first_message, quote_block,
    render_side_chat,
};

const MAX_CACHED_FEEDS: usize = 8;
const SIDE_FEED_ITEMS: usize = 200;
/// How long lines of a conversation are gathered before they are read.
const GATHER: Duration = Duration::from_millis(60);
/// How often to look how far running commands are.
const COMMANDS_EVERY: Duration = Duration::from_millis(120);
/// How long after it stopped an agent may still write its last lines.
const LAST_LINES: i64 = 8000;
/// How long the bar beside a selection says that it was copied.
const COPIED: Duration = Duration::from_millis(1600);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FeedSlot {
    Main,
    Side,
}

/// One conversation as last read from disk.
#[derive(Default)]
pub(super) struct Feed {
    pub(super) pane_id: Option<String>,
    pub(super) snapshot: TranscriptSnapshot,
    /// What its subagents at work did last, by their names.
    pub(super) agent_steps: HashMap<String, ToolCall>,
    /// How far its shell calls that run are, by their ids.
    pub(super) running: HashMap<String, Commands>,
    /// They are being looked at.
    looks_at_running: bool,
    /// File and length `snapshot` was read at, `None` before the first read.
    known: Option<(PathBuf, u64)>,
    /// Unique per showing, so a read started for another one is dropped.
    seq: u64,
    reading: bool,
    /// Asked for while it was being read, so it is read once more.
    again: bool,
    /// Tells when the file changes, for as long as the conversation is on screen.
    watch: Option<(PathBuf, Watch)>,
    /// The first read finished, whether or not it found a transcript.
    resolved: bool,
    /// Changes whenever other content comes up, to fade it in.
    pub(super) shown_seq: u64,
}

impl Feed {
    pub(super) fn loading(&self) -> bool {
        self.pane_id.is_some() && !self.resolved
    }

    fn questions(&self) -> usize {
        let is_user = |kind: &ChatItemKind| matches!(kind, ChatItemKind::User { .. });
        self.snapshot.items.iter().filter(|i| is_user(&i.kind)).count()
    }
}

/// A side question that was sent but isn't in the side chat's transcript yet.
pub(super) struct SidePending {
    text: String,
    /// How many questions the transcript had when it was sent.
    after: usize,
    /// The terminal started for it, once herdr answered.
    pub(super) address: Option<String>,
}

/// A message to a session that isn't in its transcript yet.
pub(super) struct Sent {
    text: String,
    /// How many items the transcript had when it was sent.
    after: usize,
    at: Instant,
}

impl KarasApp {
    fn feed_mut(&mut self, slot: FeedSlot) -> &mut Feed {
        match slot {
            FeedSlot::Main => &mut self.feed,
            FeedSlot::Side => &mut self.side_feed,
        }
    }

    /// Brings a panel to its pane's conversation: at once when it was shown before, and
    /// in the background for whatever the file has gained since.
    pub(super) fn refresh_feed(&mut self, slot: FeedSlot, cx: &mut Context<Self>) {
        let (pane, limit) = match slot {
            FeedSlot::Main => (
                self.active_pane().cloned(),
                self.chat_visible_limit.max(400),
            ),
            FeedSlot::Side => (
                // Until its agent reports a session, any transcript found for the
                // directory would be another session's.
                self.side_pane()
                    .filter(|p| {
                        let shown = self.side_open || self.exits.here.side.is_leaving();
                        shown && !p.session_id.is_empty()
                    })
                    .cloned(),
                SIDE_FEED_ITEMS,
            ),
        };
        self.show_feed(slot, pane.as_ref().map(|p| p.id.clone()));
        let Some(pane) = pane else {
            return;
        };
        let feed = self.feed_mut(slot);
        if feed.reading {
            feed.again = true;
            return;
        }
        feed.reading = true;
        let (seq, known) = (feed.seq, feed.known.clone());
        let (store, client) = (self.transcripts.clone(), self.herdr.clone());
        cx.spawn(async move |this, cx| {
            let load = cx
                .background_executor()
                .spawn(async move {
                    let run = |script: &str, args: &[&str]| {
                        let far = client.as_ref().zip(pane.machine());
                        let (client, machine) =
                            far.ok_or_else(|| anyhow::anyhow!("herdr-core isn't there"))?;
                        client.run_script(machine, script, args)
                    };
                    store.load(&pane, limit, known.as_ref(), &run)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.finish_read(slot, seq, load, cx);
                let feed = app.feed_mut(slot);
                if feed.seq == seq {
                    let again = std::mem::take(&mut feed.again);
                    app.watch_feed(slot, cx);
                    app.follow_commands(cx);
                    if again {
                        app.refresh_feed(slot, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Has the file the panel shows read again as soon as it changes.
    fn watch_feed(&mut self, slot: FeedSlot, cx: &mut Context<Self>) {
        let feed = self.feed_mut(slot);
        let path = feed.known.as_ref().map(|(path, _)| path.clone());
        if feed.watch.as_ref().map(|(path, _)| path) == path.as_ref() {
            return;
        }
        feed.watch = None;
        let Some(path) = path else { return };
        let (tell, mut told) = futures::channel::mpsc::unbounded();
        let watched = watch(TranscriptStore::files_of(&path), GATHER, move || {
            // Nobody listens once the watch has ended.
            let _ = tell.unbounded_send(());
        });
        match watched {
            Ok(watch) => feed.watch = Some((path, watch)),
            Err(err) => return log::warn!("a conversation is only read now and then: {err:#}"),
        }
        cx.spawn(async move |this, cx| {
            while told.next().await.is_some() {
                if this.update(cx, |app, cx| app.refresh_feed(slot, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// The shell calls of the open conversation that run.
    fn running_calls(&self) -> Vec<String> {
        let open = |p: &&HerdrPane| p.is_working() && self.feed.pane_id.as_ref() == Some(&p.id);
        if self.active_pane().filter(open).is_none() {
            return Vec::new();
        }
        let items = self.feed.snapshot.items.iter().rev();
        // Nothing before the last message still runs.
        let recent = items.take_while(|item| !matches!(item.kind, ChatItemKind::User { .. }));
        recent
            .filter_map(|item| match &item.kind {
                ChatItemKind::Tool(tc) if !tc.done && tc.kind() == ToolKind::Bash => Some(tc.id.clone()),
                _ => None,
            })
            .collect()
    }

    /// Keeps `running` up to date for as long as anything runs.
    fn follow_commands(&mut self, cx: &mut Context<Self>) {
        if self.feed.looks_at_running || self.running_calls().is_empty() {
            return;
        }
        self.feed.looks_at_running = true;
        let seq = self.feed.seq;
        cx.spawn(async move |this, cx| {
            while let Ok(Some(calls)) = this.update(cx, |app, _| {
                let calls = Some(app.running_calls()).filter(|calls| !calls.is_empty());
                if app.feed.seq == seq && calls.is_none() {
                    app.feed.running.clear();
                    app.feed.looks_at_running = false;
                }
                calls.filter(|_| app.feed.seq == seq)
            }) {
                let read = async move { running_commands(&calls) };
                let running = cx.background_executor().spawn(read).await;
                let _ = this.update(cx, |app, cx| {
                    if app.feed.seq == seq && app.feed.running != running {
                        app.feed.running = running;
                        app.follow_feed(FeedSlot::Main, false);
                        cx.notify();
                    }
                });
                cx.background_executor().timer(COMMANDS_EVERY).await;
            }
        })
        .detach();
    }

    /// The transcript of the open conversation and which of its subagents are at work.
    pub(super) fn agents_at_work(&self) -> Option<(PathBuf, Vec<String>)> {
        let pane = self.active_pane().filter(|p| self.feed.pane_id.as_ref() == Some(&p.id))?;
        let (path, _) = self.feed.known.as_ref()?;
        let now = chrono::Utc::now().timestamp_millis();
        let mut ids = Vec::new();
        for item in &self.feed.snapshot.items {
            if let ChatItemKind::Tool(tc) = &item.kind {
                let running = tc.agents.iter().filter(|a| a.runs(pane.created_ms, now));
                ids.extend(running.map(|a| a.id.clone()));
            }
        }
        (!ids.is_empty()).then(|| (path.clone(), ids))
    }

    /// Takes what the subagents of the conversation at `path` did last.
    pub(super) fn take_agent_steps(&mut self, path: &Path, steps: HashMap<String, ToolCall>) {
        if self.feed.known.as_ref().is_some_and(|(known, _)| known == path) {
            self.feed.agent_steps = steps;
        }
    }

    /// Something may be about to change that nobody tells of.
    pub(super) fn needs_look(&self) -> bool {
        let snapshot = self.sessions.snapshot();
        let now = chrono::Utc::now().timestamp_millis();
        let unread = |feed: &Feed| feed.pane_id.is_some() && feed.known.is_none();
        !snapshot.online
            || self.active_pane().is_some_and(|p| p.is_working() || p.needs_attention())
            || self.asks_unsaid()
            || self.agents_at_work().is_some()
            || snapshot.panes.iter().any(|p| !p.is_working() && now - p.last_active_ms < LAST_LINES)
            || unread(&self.feed)
            || unread(&self.side_feed)
            || !self.sent.is_empty()
            || !self.side_pending.is_empty()
            || (self.inspector_open && self.inspector_stale)
    }

    /// Shows a message in the open conversation until the transcript has it.
    pub(super) fn note_sent(&mut self, address: &str, text: &str) {
        let open = self.active_pane().filter(|p| p.address == address).map(|p| p.id.clone());
        if let Some(id) = open
            && self.feed.pane_id.as_ref() == Some(&id)
        {
            let after = self.feed.snapshot.total_items;
            self.sent.insert(id, Sent { text: text.to_string(), after, at: Instant::now() });
        }
    }

    pub(super) fn sent_message(&self) -> Option<&str> {
        let open = self.active_pane()?;
        let sent = self.sent.get(&open.id)?;
        // Some of what is sent, like a command, never gets there.
        let recent = sent.at.elapsed() < Duration::from_secs(20);
        (recent || self.outbox.is_under_way(&open.address)).then_some(sent.text.as_str())
    }

    fn show_feed(&mut self, slot: FeedSlot, pane_id: Option<String>) {
        if self.feed_mut(slot).pane_id == pane_id {
            return;
        }
        let mut next = pane_id
            .as_ref()
            .and_then(|id| self.feed_cache.remove(id))
            .unwrap_or_default();
        self.feed_seq += 1;
        next.pane_id = pane_id;
        next.seq = self.feed_seq;
        next.shown_seq = self.feed_seq;
        next.reading = false;
        next.looks_at_running = false;
        next.again = false;
        let mut prev = std::mem::replace(self.feed_mut(slot), next);
        prev.watch = None;
        if let Some(id) = prev.pane_id.clone()
            && prev.known.is_some()
        {
            if self.feed_cache.len() >= MAX_CACHED_FEEDS {
                self.feed_cache.clear();
            }
            self.feed_cache.insert(id, prev);
        }
    }

    /// Reads the main conversation again from the start of the file's kept items, for a
    /// larger `chat_visible_limit`.
    pub(super) fn reread_main_feed(&mut self, cx: &mut Context<Self>) {
        self.feed_seq += 1;
        self.feed.seq = self.feed_seq;
        self.feed.reading = false;
        self.feed.looks_at_running = false;
        self.feed.known = None;
        self.refresh_feed(FeedSlot::Main, cx);
    }

    fn finish_read(
        &mut self,
        slot: FeedSlot,
        seq: u64,
        load: TranscriptLoad,
        cx: &mut Context<Self>,
    ) {
        let next_seq = self.feed_seq + 1;
        let feed = self.feed_mut(slot);
        if feed.seq != seq {
            return;
        }
        feed.reading = false;
        let first = !std::mem::replace(&mut feed.resolved, true);
        let mut submitted = Vec::new();
        match load {
            TranscriptLoad::Unchanged => return,
            TranscriptLoad::Missing => {
                feed.known = None;
                feed.snapshot = TranscriptSnapshot::default();
            }
            TranscriptLoad::Loaded(snapshot) => {
                feed.known = snapshot.file_path.clone().map(|p| (p, snapshot.file_len));
                feed.snapshot = snapshot;
                if first {
                    feed.shown_seq = next_seq;
                    self.feed_seq = next_seq;
                }
                for item in &self.feed_mut(slot).snapshot.items {
                    if let ChatItemKind::User { text, .. } = &item.kind
                        && let Some(echo) = parse_openui_echo(text)
                    {
                        submitted.push((
                            format!("{}:{}", echo.message_id, echo.block_line),
                            echo.values,
                        ));
                    }
                }
                // Also without a new item: a command that ends has its output unfold.
                self.follow_feed(slot, first);
            }
        }
        for (key, values) in submitted {
            if self.submitted_openui.insert(key.clone()) {
                self.openui_form_state.insert(key, values);
            }
        }
        if slot == FeedSlot::Main {
            self.note_reviews_read(cx);
            self.inspector_stale = true;
            let total = self.feed.snapshot.total_items;
            if let Some(id) = &self.feed.pane_id
                && self.sent.get(id).is_some_and(|sent| total > sent.after)
            {
                self.sent.remove(id);
            }
        }
        if slot == FeedSlot::Side {
            let asked = self.side_feed.questions();
            if let Some(main) = self.active_pane_id.as_ref()
                && self.side_pending.get(main).is_some_and(|p| asked > p.after)
            {
                self.side_pending.remove(main);
            }
        }
        cx.notify();
    }

    fn follow_feed(&mut self, slot: FeedSlot, first: bool) {
        match slot {
            FeedSlot::Main if self.chat_pinned_bottom => {
                self.chat_scroll_handle.scroll_to_bottom();
                self.chat_follow_until.set(Some(Instant::now() + REVEAL_CLOSE));
            }
            FeedSlot::Main => {}
            FeedSlot::Side => {
                let scroll = &self.side_scroll;
                if first || -scroll.offset().y >= scroll.max_offset().y - px(60.0) {
                    scroll.scroll_to_bottom();
                }
            }
        }
    }

    /// Shows a banner that goes away by itself.
    pub(super) fn flash_banner(&mut self, text: String, cx: &mut Context<Self>) {
        self.status_banner = Some(text.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1600))
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.status_banner.as_deref() == Some(text.as_str()) {
                    app.status_banner = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Says for a moment what went wrong. The log keeps it.
    pub(super) fn flash_error(&mut self, err: impl std::fmt::Display, cx: &mut Context<Self>) {
        log::warn!("{err:#}");
        self.flash_banner(format!("{err:#}"), cx);
    }

    /// Says what went wrong until something else is said. The log keeps it.
    pub(super) fn show_error(&mut self, what: &str, err: &anyhow::Error, cx: &mut Context<Self>) {
        log::warn!("{what}: {err:#}");
        let why = match err.downcast_ref::<Trouble>() {
            Some(Trouble(en, zh)) => tr(self.lang, en, zh).to_string(),
            None => err.to_string(),
        };
        self.status_banner = Some(format!("{what}: {why}"));
        cx.notify();
    }

    /// Copies what is selected, if anything is. `tells` says so for a moment.
    pub(super) fn copy_selection(&mut self, tells: bool, cx: &mut Context<Self>) -> bool {
        let Some(text) = selected_text() else {
            return false;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        if !tells {
            return true;
        }
        if self.is_selection_in_view() {
            let moment = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(COPIED).await;
                let _ = this.update(cx, |app, cx| {
                    app.copied = None;
                    cx.notify();
                });
            });
            self.copied = Some((selection_id(), moment));
            cx.notify();
        } else {
            let copied = tr(self.lang, "Copied selection", "已复制选中内容").to_string();
            self.flash_banner(copied, cx);
        }
        true
    }

    /// Whether the bar beside what is selected can be seen.
    fn is_selection_in_view(&self) -> bool {
        let here = &self.exits.here;
        let changes = here.change_selection.shown().map(|((marked, _), gone)| (marked, gone));
        [
            (here.selection.shown(), &self.chat_scroll_handle),
            (here.side_selection.shown(), &self.side_scroll),
            (changes, &self.reviews.scroll),
        ]
        .into_iter()
        .any(|(shown, scroll)| {
            shown.is_some_and(|(marked, gone)| {
                let (above, view) = (scroll.offset().y, scroll.bounds().size.height);
                !gone && marked.span.end.y + above > px(0.0) && marked.span.start.y + above < view
            })
        })
    }

    /// Puts an already quoted `block` below what is typed in the composer, to write about it there.
    pub(super) fn quote_into_composer(
        &mut self,
        block: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composer_input.update(cx, |input, cx| {
            let before = input.text().trim_end();
            let gap = if before.is_empty() { "" } else { "\n\n" };
            let next = format!("{before}{gap}{block}\n\n");
            input.set_text(next, cx);
        });
        let focus = self.composer_input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn quote_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = selected_text() {
            clear_selection();
            self.quote_into_composer(&quote_block(&text), window, cx);
        }
    }

    // ---- Side chat ----

    /// The side chat opened beside the active session, once its terminal is up.
    pub(super) fn side_pane(&self) -> Option<&HerdrPane> {
        let main = &self.active_pane()?.address;
        self.sessions.side_chat(main)
    }

    pub(super) fn open_side_chat(
        &mut self,
        quote: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(main) = self.active_pane_id.clone() else {
            return;
        };
        if let Some(quote) = quote {
            clear_selection();
            self.side_quotes.entry(main).or_default().push(quote);
        }
        self.side_open = true;
        self.refresh_feed(FeedSlot::Side, cx);
        let focus = self.side_input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn toggle_side_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.side_open {
            self.side_open = false;
            clear_selection();
            cx.notify();
        } else {
            self.open_side_chat(None, window, cx);
        }
    }

    pub(super) fn send_side_chat(&mut self, cx: &mut Context<Self>) {
        let text = self.side_input.read(cx).text().trim().to_string();
        let Some(main) = self.active_pane().cloned() else {
            return;
        };
        let side = self.side_pane().cloned();
        // The first question is still starting its terminal: keep this one typed.
        let starting = side.is_none() && self.side_pending.contains_key(&main.id);
        if text.is_empty() || starting {
            return;
        }
        let Some(client) = self.herdr.clone() else {
            let offline = tr(self.lang, "herdr is offline", "herdr 未连接").to_string();
            self.flash_banner(offline, cx);
            return;
        };
        let quotes = self.side_quotes.remove(&main.id).unwrap_or_default();
        let question = compose_question(&quotes, &text);
        self.side_input.update(cx, |input, cx| input.clear(cx));
        self.side_pending.insert(
            main.id.clone(),
            SidePending {
                text: question.clone(),
                after: side.as_ref().map_or(0, |_| self.side_feed.questions()),
                address: side.as_ref().map(|p| p.address.clone()),
            },
        );
        self.side_scroll.scroll_to_bottom();
        cx.notify();
        if let Some(side) = side {
            self.send_message(&side.address, question, Vec::new(), Origin::SideChat, cx);
            return;
        }

        let shown = &self.feed.snapshot;
        let prompt = first_message(&shown.items, shown.agent_path.as_deref(), &question);
        // Agents known to take their first message as an argument.
        let agent = match main.display_agent() {
            known @ ("omp" | "pi" | "claude" | "codex") => known.to_string(),
            _ => "omp".to_string(),
        };
        let same_agent = agent == main.display_agent();
        let model = same_agent
            .then(|| self.active_launch())
            .and_then(|launch| {
                let current = &shown.settings.model;
                let found = launch.models.iter().find(|m| is_model_selected(m, current));
                found.map(|m| m.id.clone())
            });
        let effort = Some(shown.settings.effort.clone()).filter(|e| same_agent && !e.is_empty());
        cx.spawn(async move |this, cx| {
            let (address, cwd) = (main.address.clone(), main.cwd.clone());
            let started = cx
                .background_executor()
                .spawn(async move {
                    client.run_side_chat(
                        &address,
                        &cwd,
                        &agent,
                        model.as_deref(),
                        effort.as_deref(),
                        &prompt,
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| match started {
                Ok(pane) => {
                    if let Some(pending) = app.side_pending.get_mut(&main.id) {
                        pending.address = Some(pane.address.clone());
                    }
                    app.sessions.started(pane);
                    app.refresh_feed(FeedSlot::Side, cx);
                    cx.notify();
                }
                Err(err) => {
                    app.side_pending.remove(&main.id);
                    app.side_quotes.insert(main.id, quotes);
                    app.side_input.update(cx, |input, cx| input.set_text(text, cx));
                    app.show_error(tr(app.lang, "Side chat failed", "侧边对话失败"), &err, cx);
                }
            });
        })
        .detach();
    }

    /// Ends the current side chat and leaves a blank one.
    fn restart_side_chat(&mut self, cx: &mut Context<Self>) {
        if let Some(main) = &self.active_pane_id {
            self.side_pending.remove(main);
        }
        if let Some(address) = self.side_pane().map(|p| p.address.clone()) {
            self.sessions.ending(&address);
            if let Some(client) = self.herdr.clone() {
                cx.spawn(async move |this, cx| {
                    let side = address.clone();
                    let killed = cx
                        .background_executor()
                        .spawn(async move { client.kill_terminal(&side) })
                        .await;
                    if let Err(err) = killed {
                        let _ = this.update(cx, |app, cx| {
                            app.sessions.goes_on(&address);
                            app.flash_error(err, cx);
                        });
                    }
                })
                .detach();
            }
        }
        clear_selection();
        self.refresh_feed(FeedSlot::Side, cx);
        cx.notify();
    }

    fn promote_side_chat(&mut self, cx: &mut Context<Self>) {
        let (Some(pane), Some(client)) = (self.side_pane().cloned(), self.herdr.clone()) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let address = pane.address.clone();
            let detached = cx
                .background_executor()
                .spawn(async move { client.detach_side_chat(&address) })
                .await;
            let _ = this.update(cx, |app, cx| match detached {
                Ok(()) => {
                    app.side_open = false;
                    app.sessions.change(&pane.address, Field::SideOf, "");
                    app.sessions_changed(cx);
                    app.select_pane(pane.id, cx);
                }
                Err(err) => {
                    app.show_error(tr(app.lang, "Side chat failed", "侧边对话失败"), &err, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn render_side_dock(
        &self,
        window: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let panel = self.exits.here.side.shown();
        let panel = panel.map(|(_, gone)| Inert::when(gone, self.render_side_panel(window, cx)));
        let target = if self.side_open { 1.0 } else { 0.0 };
        div()
            .h_full()
            .flex_shrink_0()
            .overflow_hidden()
            .children(panel)
            .with_spring(
                "side-chat-spring",
                SpringAnimation::new(HDS_SPRING)
                    .to(target)
                    .from(target)
                    .with_epsilon(0.002),
                |el, t| {
                    let t = t.clamp(0.0, 1.0);
                    el.w(px(SIDE_CHAT_W * t)).opacity(t.sqrt())
                },
            )
            .into_any_element()
    }

    fn render_side_panel(&self, window: AnyWindowHandle, cx: &mut Context<Self>) -> AnyElement {
        let (entity, acx) = (cx.entity().clone(), cx.to_async());
        let act = |f: fn(&mut KarasApp, &mut Context<KarasApp>)| -> Arc<dyn Fn() + 'static> {
            let (entity, acx) = (entity.clone(), acx.clone());
            Arc::new(move || defer_app(&acx, &entity, f))
        };
        let act_win = |f: fn(&mut KarasApp, &mut Window, &mut Context<KarasApp>)| -> Arc<dyn Fn() + 'static> {
            let (entity, acx) = (entity.clone(), acx.clone());
            Arc::new(move || defer_win(&acx, window, &entity, f))
        };
        let main = self.active_pane_id.as_deref().unwrap_or_default();
        let pending = self
            .side_pending
            .get(main)
            .filter(|p| p.address.is_none() || self.side_feed.questions() <= p.after)
            .map(|p| p.text.as_str());

        render_side_chat(SideChatProps {
            theme: self.theme,
            lang: self.lang,
            chat: &self.cfg.chat,
            svg_renderer: cx.svg_renderer(),
            pane: self.side_pane(),
            transcript: &self.side_feed.snapshot,
            pending,
            quotes: self.side_quotes.get(main).map_or(&[], Vec::as_slice),
            input: self.side_input.clone(),
            scroll: self.side_scroll.clone(),
            selection_bar: self.exits.here.side_selection.shown(),
            openui_form_state: &self.openui_form_state,
            submitted_openui: &self.submitted_openui,
            cb: SideChatCallbacks {
                on_send: act(|a, cx| a.send_side_chat(cx)),
                on_close: act_win(|a, window, cx| a.toggle_side_chat(window, cx)),
                on_restart: act(|a, cx| a.restart_side_chat(cx)),
                on_promote: act(|a, cx| a.promote_side_chat(cx)),
                on_quote_to_main: act_win(|a, window, cx| a.quote_selection(window, cx)),
                on_copy_selection: act(|a, cx| {
                    a.copy_selection(true, cx);
                }),
                on_remove_quote: {
                    let (entity, acx) = (entity.clone(), acx.clone());
                    Arc::new(move |idx| {
                        defer_app(&acx, &entity, move |a, cx| {
                            if let Some(quotes) = a
                                .active_pane_id
                                .as_ref()
                                .and_then(|main| a.side_quotes.get_mut(main))
                                && idx < quotes.len()
                            {
                                quotes.remove(idx);
                                cx.notify();
                            }
                        });
                    })
                },
                on_copy_code: {
                    let (entity, acx) = (entity.clone(), acx.clone());
                    Arc::new(move |code: String| {
                        defer_app(&acx, &entity, move |_, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(code));
                        });
                    })
                },
                on_open_lightbox: {
                    let (entity, acx) = (entity.clone(), acx.clone());
                    Arc::new(move |item| {
                        defer_app(&acx, &entity, move |a, cx| {
                            a.lightbox_item = Some(item);
                            a.lightbox_zoom = 1.0;
                            cx.notify();
                        });
                    })
                },
                on_openui_change: {
                    let (entity, acx) = (entity.clone(), acx.clone());
                    Arc::new(move |form: String, field: String, value| {
                        defer_app(&acx, &entity, move |a, cx| {
                            a.openui_form_state
                                .entry(form)
                                .or_default()
                                .insert(field, value);
                            cx.notify();
                        });
                    })
                },
                on_openui_submit: {
                    let (entity, acx) = (entity.clone(), acx.clone());
                    Arc::new(
                        move |message: String,
                              line: usize,
                              form: Option<String>,
                              label: String,
                              values: BTreeMap<String, serde_json::Value>| {
                            defer_app(&acx, &entity, move |a, cx| {
                                let Some(address) = a.side_pane().map(|p| p.address.clone())
                                else {
                                    return;
                                };
                                let key = format!("{message}:{line}");
                                a.submitted_openui.insert(key.clone());
                                let payload = build_openui_submit_payload(
                                    &message,
                                    line,
                                    form.as_deref(),
                                    &label,
                                    &values,
                                );
                                let form = Origin::Form(key);
                                a.send_message(&address, payload, Vec::new(), form, cx);
                            });
                        },
                    )
                },
            },
        })
    }
}
