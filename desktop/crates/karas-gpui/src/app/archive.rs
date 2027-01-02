//! Workers that are put away once they were quiet for long, and those that are brought back.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, Window, div, prelude::*, px};
use karas_core::bots::workspace::{KarasProfileSession, load_workspace, update_workspace};
use karas_core::herdr::HerdrPane;
use karas_core::sessions::archive::{Archive, QUEUED, Steady, bring_back, is_quiet, stays};
use karas_core::system::config::{load_state, save_state};
use karas_core::system::i18n::{Lang, Trouble, TroubleWith, tr};

use super::sends::Origin;
use super::telling::About;
use super::{ActiveModal, KarasApp, address_in, defer_app};
use crate::chat::composer_extras::ComposerDraft;
use crate::settings::settings_modal::{PaletteAction, PaletteItem};
use crate::sidebar::panes::format_relative_time;
use crate::ui::components::svg_icon;
use crate::ui::mark::Key;
use crate::ui::theme::with_alpha;

/// How often is looked for workers that were quiet for long.
const LOOK: Duration = Duration::from_secs(60);
/// One that couldn't be put away is left alone for as long.
const AGAIN: Duration = Duration::from_secs(600);
const TOLD_FILE: &str = "archive.json";
const STAYS: Trouble = Trouble("It stays archived", "没能唤醒，仍在归档里");

const DRAFT: Trouble = Trouble("there is something you wrote for it and didn't send", "里面还有你没发出的内容");
const AT_HAND: Trouble = Trouble("it is pinned or open", "它已置顶或正打开着");
const ELSEWHERE: Trouble =
    Trouble("another Karas has the queue, only that one archives", "排队的消息归另一个打开着的 Karas 管，请在那边归档");
const WAKES_FIRST: Trouble = Trouble("Wake this session first", "请先唤醒这个会话");

#[derive(Default)]
pub(super) struct ArchiveState {
    pub(super) steady: Steady,
    /// Those that are being put away, or couldn't be, and since when. By address.
    tried: HashMap<String, Instant>,
    /// What still runs in those that would be away otherwise, by address.
    pub(super) kept_by: HashMap<String, TroubleWith>,
    is_at_it: bool,
    /// What agents asked for and is being done, by address and time.
    heeded: HashSet<(String, i64)>,
    /// The archived session that is open, read-only.
    pub(super) open: Option<HerdrPane>,
    /// Those that are being woken, by the id of their record, with what they are told once they are.
    waking: HashMap<String, String>,
    /// The palette lists the archived sessions of this bot.
    pub(super) listed: Option<String>,
}

/// Where what goes to a session that is being woken is kept among the drafts.
fn waking_key(record: &str) -> String {
    format!("waking:{record}")
}

impl KarasApp {
    /// Looks every minute whether a worker was quiet for long, for as long as the app is open.
    pub(super) fn follow_archive(&mut self, cx: &mut Context<Self>) {
        self.keep_what_was_for_waking();
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOK).await;
                if this.update(cx, |app, cx| app.archive_quiet(cx)).is_err() {
                    break;
                }
            }
        });
        self._bg_tasks.push(task);
    }

    /// Karas was quit while a session was being woken. Whether it was told is not known, so what it
    /// was to be told is a draft again.
    fn keep_what_was_for_waking(&mut self) {
        let left = self.composer_mem.drafts().keys().filter_map(|key| key.strip_prefix("waking:"));
        for record in left.map(str::to_string).collect::<Vec<_>>() {
            // It may be awake by now.
            let session = self.workspace.sessions.iter().find(|s| s.id == record);
            let to = match session {
                Some(s) if s.kept().is_none() => format!("hc:{}", address_in(&s.address)),
                _ => KarasProfileSession::stand_in_id(&record),
            };
            self.move_draft(&waking_key(&record), &to);
        }
    }

    /// Why the window needs this session as it is. The core knows nothing of these.
    fn has_unsent(&self, pane: &HerdrPane, cx: &Context<Self>) -> Option<Trouble> {
        let id = &pane.id;
        let in_composer = self.active_pane_id.as_ref() == Some(id)
            && !self.in_composer(cx).is_empty();
        let written = in_composer
            || self.composer_mem.draft_pane_ids().contains(id)
            || self.notes.is_leaving(id)
            || self.reviews.has_unsent(id)
            || self.side_quotes.contains_key(id)
            || self.side_pending.contains_key(id);
        written.then_some(DRAFT)
    }

    /// The user keeps it at hand.
    fn is_at_hand(&self, pane: &HerdrPane) -> bool {
        self.active_pane_id.as_ref() == Some(&pane.id) || self.activity.is_pinned(&pane.id)
    }

    pub(super) fn archive_quiet(&mut self, cx: &mut Context<Self>) {
        let now = chrono::Utc::now().timestamp_millis();
        let steady = self.archive.steady.is_steady(Instant::now(), now);
        if !self.outbox.is_kept() || !self.sessions.snapshot().online {
            return;
        }
        self.keep_those_that_stayed(now, cx);
        let (on, hours) = (self.cfg.archive.enabled, self.cfg.archive.after_hours);
        let snapshot = self.sessions.snapshot();
        self.archive.kept_by.retain(|address, _| {
            on && snapshot.panes.iter().any(|p| p.address == *address && is_quiet(p, hours, now))
        });
        if !steady || !on || self.archive.is_at_it {
            return;
        }
        self.archive.tried.retain(|_, at| at.elapsed() < AGAIN);
        let mut quiet: Vec<HerdrPane> = snapshot
            .panes
            .iter()
            .filter(|p| is_quiet(p, hours, now))
            .filter(|p| !self.is_at_hand(p) && self.has_unsent(p, cx).is_none())
            .filter(|p| !self.archive.tried.contains_key(&p.address))
            .filter(|p| stays(p, snapshot, &self.workspace, &self.topics.list).is_none())
            .cloned()
            .collect();
        quiet.sort_by_key(|p| p.last_active_ms);
        if quiet.is_empty() {
            return;
        }
        self.archive.is_at_it = true;
        cx.spawn(async move |this, cx| {
            let mut count = 0;
            for pane in quiet {
                let address = pane.address.clone();
                let Ok(task) = this.update(cx, |app, cx| app.put_away(pane, false, cx)) else { return };
                let Err(err) = task.await else {
                    count += 1;
                    continue;
                };
                log::info!("{address} was quiet for long and stays: {err:#}");
                let _ = this.update(cx, |app, cx| {
                    match err.downcast::<TroubleWith>() {
                        Ok(what) => app.archive.kept_by.insert(address, what),
                        Err(_) => app.archive.kept_by.remove(&address),
                    };
                    cx.notify();
                });
            }
            let _ = this.update(cx, |app, cx| {
                app.archive.is_at_it = false;
                app.tell_of_archive(count, cx);
            });
        })
        .detach();
    }

    /// Karas was quit, or the core lost, before a session that was to be put away had ended.
    fn keep_those_that_stayed(&mut self, now: i64, cx: &mut Context<Self>) {
        let live = self.sessions.snapshot().panes.clone();
        let mut after = self.workspace.clone();
        after.keep_those_that_stayed(&live, now);
        if after != self.workspace {
            self.change_workspace(cx, |file| file.keep_those_that_stayed(&live, now));
        }
    }

    /// Says once where they went, the first time several go by themselves.
    fn tell_of_archive(&mut self, count: usize, cx: &mut Context<Self>) {
        if count < 2 || load_state::<bool>(TOLD_FILE) {
            return;
        }
        let _ = save_state(TOLD_FILE, &true);
        let hours = self.cfg.archive.after_hours;
        let text = match self.lang {
            Lang::Zh => format!(
                "已归档 {count} 个超过 {hours} 小时没有动静的会话。它们在各个机器人下面的「已归档」里，需要时可以唤醒。"
            ),
            Lang::En => format!(
                "Archived {count} sessions that were quiet for {hours} h. They are under \
                 “Archived” below their bot, and can be woken again."
            ),
        };
        self.say_for_long(text, cx);
    }

    /// Puts a session away. Unless the user `asked`, not one they keep at hand.
    fn put_away(
        &mut self,
        pane: HerdrPane,
        asked: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Task<anyhow::Result<()>> {
        let Some(client) = self.herdr.clone() else {
            return gpui::Task::ready(Err(super::launch::OFFLINE.into()));
        };
        if !self.outbox.is_kept() {
            return gpui::Task::ready(Err(ELSEWHERE.into()));
        }
        if let Some(why) = self.has_unsent(&pane, cx) {
            return gpui::Task::ready(Err(why.into()));
        }
        self.archive.tried.insert(pane.address.clone(), Instant::now());
        let archive = Archive { client, outbox: self.outbox.clone() };
        let transcripts = self.transcripts.clone();
        cx.spawn(async move |this, cx| {
            let (first, store, seen) = (archive.clone(), transcripts.clone(), pane.clone());
            let leaving =
                cx.background_executor().spawn(async move { first.prepare(&store, &seen) }).await?;
            // What the user did meanwhile counts.
            let why = this.update(cx, |app, cx| {
                let at_hand = !asked && app.is_at_hand(&pane);
                app.has_unsent(&pane, cx).or(at_hand.then_some(AT_HAND))
            });
            let why = why.unwrap_or(Some(QUEUED));
            let left =
                cx.background_executor().spawn(async move { leaving.leave(&transcripts, why) }).await;
            let _ = this.update(cx, |app, cx| {
                if left.is_ok() {
                    app.sessions.ending(&pane.address);
                }
                app.reread_workspace(cx);
                app.sessions_changed(cx);
                cx.notify();
            });
            left
        })
    }

    /// Reads what another program, or a part of this one that isn't here, wrote.
    fn reread_workspace(&mut self, cx: &mut Context<Self>) {
        match load_workspace() {
            Ok((file, mtime)) => self.take_workspace(file, mtime, cx),
            Err(err) => self.show_workspace_error(&err, cx),
        }
    }

    pub(super) fn archive_by_hand(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        self.sidebar_context_menu = None;
        cx.notify();
        let snapshot = self.sessions.snapshot();
        let Some(pane) = snapshot.panes.iter().find(|p| p.id == pane_id).cloned() else { return };
        let about = About::Session(pane.id.clone());
        let task = self.put_away(pane, true, cx);
        cx.spawn(async move |this, cx| {
            if let Err(err) = task.await {
                let _ = this.update(cx, |app, cx| {
                    app.show_error(about, tr(app.lang, "Not archived", "没有归档"), &err, cx);
                });
            }
        })
        .detach();
    }

    /// Does what agents asked for from their own programs, which know nothing of the window.
    pub(super) fn heed_archive_asks(&mut self, cx: &mut Context<Self>) {
        const COUNTS_FOR_MS: i64 = 60_000;
        if self.workspace.asks.is_empty() || !self.outbox.is_kept() {
            return;
        }
        let now = chrono::Utc::now().timestamp_millis();
        for ask in self.workspace.asks.clone() {
            let old = now - ask.at > COUNTS_FOR_MS;
            if ask.why.is_some() || old || !self.archive.heeded.insert((ask.address.clone(), ask.at)) {
                continue;
            }
            let pane = self.sessions.snapshot().panes.iter().find(|p| p.address == ask.address);
            let task = pane.cloned().map(|pane| self.put_away(pane, true, cx));
            cx.spawn(async move |this, cx| {
                let done = match task {
                    Some(task) => task.await,
                    None => Err(super::launch::OFFLINE.into()),
                };
                let answered = cx.background_executor().spawn(async move {
                    update_workspace(|file| {
                        let is_it = |other: &karas_core::sessions::archive::Ask| {
                            other.address == ask.address && other.at == ask.at
                        };
                        match &done {
                            Ok(()) => file.asks.retain(|other| !is_it(other)),
                            Err(err) => {
                                for other in file.asks.iter_mut().filter(|other| is_it(other)) {
                                    other.why = Some(format!("{err:#}"));
                                }
                            }
                        }
                        Ok(())
                    })
                });
                if let Err(err) = answered.await {
                    log::warn!("an agent isn't told what became of a session: {err:#}");
                }
                let _ = this.update(cx, |app, cx| app.reread_workspace(cx));
            })
            .detach();
        }
    }

    // ---- What is archived ----

    /// How many there are of each bot, in the workspace `picked` or in all.
    pub(super) fn archived_counts(&self, picked: Option<&str>) -> HashMap<String, usize> {
        let of = |bot: &str| self.archived_in(picked, bot).len();
        let bots = self.workspace.bots.iter().map(|bot| (bot.id.clone(), of(&bot.id)));
        bots.filter(|(_, count)| *count > 0).collect()
    }

    pub(super) fn list_archived(&mut self, bot: String, window: &mut Window, cx: &mut Context<Self>) {
        self.active_modal = ActiveModal::None;
        self.open_palette(Some(bot), window, cx);
        cx.notify();
    }

    pub(super) fn archived_items(&self, bot: &str) -> Vec<PaletteItem> {
        let now = chrono::Utc::now().timestamp_millis();
        let item = |session: &KarasProfileSession| {
            let kept = session.kept()?;
            let about = match kept.domain.as_str() {
                "" => kept.folder.rsplit('/').next().unwrap_or_default().to_string(),
                domain => domain.to_string(),
            };
            Some(PaletteItem {
                id: session.id.clone(),
                category: tr(self.lang, "Archived", "已归档"),
                title: session.title.clone(),
                subtitle: about,
                shortcut: None,
                at: format_relative_time(kept.last_active, now, &chrono::Local, self.lang),
                icon: "icons/archive.svg",
                action: PaletteAction::OpenArchived(session.id.clone()),
            })
        };
        self.archived_in(self.selected_workspace(), bot).into_iter().filter_map(item).collect()
    }

    /// Shows the conversation of an archived session. Nothing is started.
    pub(super) fn open_archived(&mut self, record: &str, cx: &mut Context<Self>) {
        let session = self.workspace.sessions.iter().find(|s| s.id == record);
        let Some(pane) = session.and_then(KarasProfileSession::stand_in) else { return };
        let id = pane.id.clone();
        self.archive.open = Some(pane);
        self.select_pane(id, cx);
    }

    /// Goes to the terminal of the archived session that is open, if someone else woke it.
    pub(super) fn follow_open_archived(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.archive.open.as_ref().filter(|p| !self.archive.waking.contains_key(&p.away))
        else {
            return;
        };
        let session = self.workspace.sessions.iter().find(|s| s.id == open.away && s.kept().is_none());
        let Some(id) = session.map(|s| format!("hc:{}", address_in(&s.address))) else { return };
        if self.sessions.snapshot().panes.iter().any(|p| p.id == id) {
            self.go_on_in(&id, cx);
        }
    }

    /// Takes what was written for the archived session that was open to its new terminal `id`, and
    /// goes there if it still is.
    fn go_on_in(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(away) = self.archive.open.take().map(|open| open.id) else { return };
        let is_open = self.active_pane_id.as_ref() == Some(&away);
        if is_open {
            self.stash_draft(cx);
            self.composer_input.update(cx, |input, cx| input.clear(cx));
        }
        self.move_draft(&away, id);
        if is_open {
            self.active_pane_id = None;
            self.select_pane_internal(id.to_string(), cx);
        }
    }

    fn move_draft(&mut self, from: &str, to: &str) {
        let mut draft = self.composer_mem.take_draft(from);
        let later = self.composer_mem.take_draft(to);
        draft.append_draft(later);
        self.composer_mem.save_draft(to, draft);
    }

    /// Whose the archived session that is open is.
    pub(super) fn open_archived_of(&self) -> Option<&str> {
        let record = self.open_record()?;
        self.workspace.sessions.iter().find(|s| s.id == record).map(|s| s.owner.as_str())
    }

    /// The archived session that is open, if one is.
    pub(super) fn open_record(&self) -> Option<&str> {
        let pane = self.archive.open.as_ref()?;
        (self.active_pane_id.as_ref() == Some(&pane.id)).then_some(pane.away.as_str())
    }

    /// What it is about to be told, if the archived session that is open is being woken.
    pub(super) fn told_on_waking(&self) -> Option<&str> {
        self.archive.waking.get(self.open_record()?).map(String::as_str)
    }

    /// The message that woke the open session goes back to the composer, and the session just wakes. False
    /// if none did.
    pub(super) fn keep_from_waking(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(record) = self.open_record().map(str::to_string) else { return false };
        let Some(text) = self.archive.waking.get_mut(&record) else { return false };
        text.clear();
        let told = self.composer_mem.take_draft(&waking_key(&record));
        self.put_back_draft(&KarasProfileSession::stand_in_id(&record), told, cx);
        let back = tr(self.lang, "Not sent, your message is back", "没有发出去，内容已放回");
        self.flash_banner(back.to_string(), cx);
        true
    }

    /// False if the open session is archived, which it says. Its terminal is gone.
    pub(super) fn is_awake(&mut self, cx: &mut Context<Self>) -> bool {
        if self.open_record().is_some() {
            self.flash_banner(tr(self.lang, WAKES_FIRST.0, WAKES_FIRST.1).to_string(), cx);
            return false;
        }
        true
    }

    /// Has an archived session go on, and tells it `draft` once it does.
    pub(super) fn wake(&mut self, record: String, draft: ComposerDraft, cx: &mut Context<Self>) {
        let away = KarasProfileSession::stand_in_id(&record);
        let client = self.herdr.clone().filter(|_| !self.archive.waking.contains_key(&record));
        let Some(client) = client else {
            if !draft.is_empty() {
                self.put_back_draft(&away, draft, cx);
            }
            if self.herdr.is_none() {
                let failed = tr(self.lang, STAYS.0, STAYS.1);
                self.show_error(About::Session(away), failed, &super::launch::OFFLINE.into(), cx);
            }
            return;
        };
        let shown = match draft.has_notes() {
            false => draft.text.clone(),
            true => self.shown_with_notes(&draft).1,
        };
        self.archive.waking.insert(record.clone(), shown);
        // On disk as well until it is on its way.
        self.composer_mem.save_draft(&waking_key(&record), draft);
        self.settle(&About::Session(away.clone()), cx);
        cx.notify();
        let owner = self.workspace.sessions.iter().find(|s| s.id == record).map(|s| s.owner.clone());
        cx.spawn(async move |this, cx| {
            let id = record.clone();
            let woken =
                cx.background_executor().spawn(async move { bring_back(&client, &id, "") }).await;
            let _ = this.update(cx, |app, cx| {
                app.archive.waking.remove(&record);
                let told = app.composer_mem.take_draft(&waking_key(&record));
                app.reread_workspace(cx);
                let pane = match woken {
                    Ok(pane) => pane,
                    Err(err) => {
                        if !told.is_empty() {
                            app.put_back_draft(&away, told, cx);
                        }
                        let failed = tr(app.lang, STAYS.0, STAYS.1);
                        return app.show_error(About::Session(away), failed, &err, cx);
                    }
                };
                let (id, address) = (pane.id.clone(), pane.address.clone());
                app.sessions.started(pane);
                app.expanded_bots.extend(owner);
                // What was written meanwhile goes along, unsent.
                match app.archive.open.as_ref().is_some_and(|open| open.id == away) {
                    true => app.go_on_in(&id, cx),
                    false => app.move_draft(&away, &id),
                }
                app.sessions_changed(cx);
                if told.has_notes() {
                    app.send_notes(&id, told, cx);
                } else if !told.is_empty() {
                    app.send_message(&address, told.text, told.attachments, Origin::Composer, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Says above an archived conversation that nothing runs in it.
    pub(super) fn view_archived_note(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let record = self.open_record()?.to_string();
        let (th, lang) = (self.theme, self.lang);
        let is_waking = self.archive.waking.contains_key(&record);
        let (entity, acx) = (cx.entity(), cx.to_async());
        let text = if is_waking {
            tr(lang, "Waking it…", "正在唤醒…")
        } else {
            tr(lang, "Archived. A message wakes it.", "已归档，发消息会唤醒它。")
        };
        let button = div()
            .key("archived-wake")
            .flex_shrink_0()
            .px(px(10.0))
            .py(px(3.0))
            .rounded(px(7.0))
            .text_size(px(12.0))
            .text_color(th.fg_secondary)
            .bg(with_alpha(th.fg, 0.07))
            .cursor(gpui::CursorStyle::PointingHand)
            .hover(move |s| s.bg(with_alpha(th.fg, 0.13)))
            .on_click(move |_, _, _| {
                let record = record.clone();
                defer_app(&acx, &entity, move |app, cx| app.wake(record, ComposerDraft::default(), cx));
            })
            .child(SharedString::from(tr(lang, "Wake", "唤醒")));
        let line = div()
            .key("archived-note")
            .w_full()
            .max_w(px(self.cfg.chat.width as f32))
            .mx_auto()
            .px(px(12.0))
            .py(px(6.0))
            .rounded(px(10.0))
            .bg(with_alpha(th.fg, 0.04))
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(svg_icon("icons/archive.svg", 13.0, th.muted_fg))
            .child(div().flex_1().min_w_0().text_size(px(12.5)).text_color(th.muted_fg).child(text))
            .when(!is_waking, |d| d.child(button));
        Some(div().w_full().flex_shrink_0().px(px(24.0)).pb(px(6.0)).child(line).into_any_element())
    }
}
