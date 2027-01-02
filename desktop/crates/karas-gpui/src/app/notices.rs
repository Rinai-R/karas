//! What goes on in sessions while the user looks elsewhere: notifications that lead back to them,
//! which of them have news, and those whose program ended by itself.

use gpui::{AnyWindowHandle, App, Context, SystemNotification, Window};
use karas_core::herdr::{Ended, HerdrPane, HerdrSnapshot};
use karas_core::sessions::activity::NotificationEvent;
use karas_core::system::i18n::{Lang, tr};

use super::computers::Via;
use super::{ActiveModal, KarasApp, address_in};

const SESSION: &str = "session:";
const TOPIC: &str = "topic:";

/// How a program ended, in words.
fn ended_note(ended: &Ended, lang: Lang) -> String {
    match (ended.reason.as_str(), ended.code, ended.signal) {
        ("server_stop", ..) => {
            tr(lang, "It ended when herdr-core was stopped", "herdr-core 停止时一起结束了").to_string()
        }
        ("host_shutdown", ..) => {
            tr(lang, "It ended when the computer shut down", "电脑关机时一起结束了").to_string()
        }
        (_, Some(code), _) => format!("{} {code}", tr(lang, "It exited with code", "程序已退出，退出码")),
        (_, _, Some(signal)) => {
            format!("{} {signal}", tr(lang, "It was ended by signal", "程序被信号终止："))
        }
        _ => tr(lang, "It ended unexpectedly", "程序意外结束了").to_string(),
    }
}

/// Brings the window in front of everything, also when it was put away.
pub(super) fn come_forward(window: &Window, cx: &App) {
    cx.activate(true);
    window.activate_window();
}

impl KarasApp {
    /// Opens what a notification is about once it is clicked.
    pub(super) fn listen_for_notices(&self, window: AnyWindowHandle, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        cx.on_system_notification_response(move |response, cx| {
            let _ = window.update(cx, |_, window, cx| {
                come_forward(window, cx);
                let _ = this.update(cx, |app, cx| app.open_notice(&response.tag, window, cx));
            });
        });
    }

    pub(super) fn open_notice(&mut self, tag: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.notices.remove(tag);
        let known = if let Some(id) = tag.strip_prefix(SESSION) {
            let known = self.sessions.snapshot().panes.iter().any(|p| p.id == id);
            if known {
                self.select_pane(id.to_string(), cx);
                self.activity.mark_read(id);
                self.share_seen(cx);
            }
            known
        } else if let Some(id) = tag.strip_prefix(TOPIC) {
            let known = self.topics.list.iter().any(|t| t.id == id);
            if known {
                self.open_topic(id.to_string(), window, cx);
            }
            known
        } else {
            false
        };
        // Nothing is being written in these, and they would hide what was opened.
        if known && matches!(self.active_modal, ActiveModal::Settings | ActiveModal::CommandPalette) {
            self.close_modal();
        }
        cx.notify();
    }

    fn post_notice(&mut self, tag: String, title: &str, body: &str, cx: &mut Context<Self>) {
        cx.show_system_notification(SystemNotification {
            tag: tag.clone().into(),
            title: title.to_string().into(),
            body: body.to_string().into(),
            actions: Vec::new(),
        });
        self.notices.insert(tag);
    }

    pub(super) fn post_topic_notice(
        &mut self,
        topic: &str,
        title: &str,
        body: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.window_active || self.topics.open.as_deref() != Some(topic) {
            self.post_notice(format!("{TOPIC}{topic}"), title, body, cx);
        }
    }

    /// Takes back the notifications about what has been looked at since.
    fn sweep_notices(&mut self, cx: &mut Context<Self>) {
        let (activity, open) = (&self.activity, &self.topics.open);
        let read_topic = open.as_ref().filter(|_| self.window_active);
        let mut read = Vec::new();
        self.notices.retain(|tag| {
            let news = match tag.strip_prefix(SESSION) {
                Some(id) => activity.is_unread(id),
                None => tag.strip_prefix(TOPIC) != read_topic.map(String::as_str),
            };
            if !news {
                read.push(tag.clone());
            }
            news
        });
        for tag in read {
            cx.dismiss_system_notification(&tag).detach();
        }
    }

    /// The session in front of the user, if any is.
    fn looking_at(&self) -> Option<&str> {
        self.active_pane_id.as_deref().filter(|_| self.window_active && !self.topics.is_shown())
    }

    /// Says what happened in the sessions since the last snapshot, and what of it is still news.
    pub(super) fn note_activity(&mut self, cx: &mut Context<Self>) {
        let looking_at = self.looking_at().map(str::to_string);
        let snap = self.sessions.snapshot();
        for event in self.activity.ingest_snapshot(snap, looking_at.as_deref()) {
            let snap = self.sessions.snapshot();
            let (pane_id, title, body) = match event {
                NotificationEvent::NeedsAttention { pane_id, title, kind } => {
                    let ended = snap.panes.iter().find(|p| p.id == pane_id).and_then(|p| p.ended.as_ref());
                    let body = if let Some(ended) = ended {
                        ended_note(ended, self.lang)
                    } else if kind.eq_ignore_ascii_case("approval") {
                        tr(self.lang, "Approval needed", "等待审批").to_string()
                    } else if kind == "error" {
                        tr(self.lang, "Stopped by an error", "因出错停止").to_string()
                    } else {
                        tr(self.lang, "Needs your input", "等待你的回复").to_string()
                    };
                    (pane_id, title, body)
                }
                // A member is done with every call; what it has to say it posts.
                NotificationEvent::Finished { pane_id, .. }
                    if snap.panes.iter().any(|p| p.id == pane_id && self.is_topic_session(p)) =>
                {
                    continue;
                }
                NotificationEvent::Finished { pane_id, title } => {
                    (pane_id, title, tr(self.lang, "Agent finished", "任务已完成").to_string())
                }
            };
            self.post_notice(format!("{SESSION}{pane_id}"), &title, &body, cx);
        }
        self.share_seen(cx);
        self.sweep_notices(cx);
    }

    /// Tells the core what was looked at, so that it stays read after a restart and elsewhere.
    pub(super) fn share_seen(&mut self, cx: &mut Context<Self>) {
        let mut notes = self.activity.take_notes();
        // The core has nothing to say about these anymore.
        notes.retain(|address, turn| !self.sessions.see_ended(address, *turn));
        let told = |(address, turn): (String, u64)| Some((self.via(&address)?, address, turn));
        let notes: Vec<_> = notes.into_iter().filter_map(told).collect();
        if notes.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let failed = cx
                .background_executor()
                .spawn(async move {
                    let failed = |(via, address, turn): (Via, String, u64)| {
                        via.set_seen(&address, turn).err().map(|_| address)
                    };
                    notes.into_iter().filter_map(failed).collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |app, _| {
                for address in failed {
                    app.activity.forget_note(&address);
                }
            });
        })
        .detach();
    }

    pub(super) fn toggle_unread(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        self.sidebar_context_menu = None;
        if self.activity.is_unread(pane_id) {
            self.activity.mark_read(pane_id);
        } else {
            self.activity.mark_unread(pane_id);
        }
        self.share_seen(cx);
        cx.notify();
    }

    /// The sessions with an agent as they are known, to find out what became of one that is gone.
    pub(super) fn watched_sessions(&self) -> Vec<HerdrPane> {
        let watched = |p: &&HerdrPane| p.has_agent() && p.topic.is_empty() && p.ended.is_none() && !p.far;
        self.sessions.snapshot().panes.iter().filter(watched).cloned().collect()
    }

    pub(super) fn close_ended(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let unsent = self.unsent(pane_id, cx);
        self.sessions.close_ended(pane_id);
        self.reviews.put_away(pane_id, &self.outbox.view(address_in(pane_id)).waiting);
        self.outbox.forget(address_in(pane_id));
        self.recompute_partition();
        self.leave_gone_session(cx);
        // Kept with the drafts, as what was in the composer is.
        self.composer_mem.save_draft(pane_id, unsent);
        cx.notify();
    }
}

/// Finds out which of the `watched` sessions ended by themselves. Blocks on the core.
pub(super) fn find_ended(
    client: &karas_core::herdr::HerdrClient,
    snap: &HerdrSnapshot,
    watched: Vec<HerdrPane>,
    lang: Lang,
) -> Vec<HerdrPane> {
    watched
        .into_iter()
        .filter(|was| !snap.panes.iter().any(|p| p.address == was.address))
        .filter_map(|pane| {
            let ended = client.ended(&pane.address)?;
            Some(HerdrPane {
                error: ended_note(&ended, lang),
                status: "done".to_string(),
                blocked_kind: String::new(),
                background: 0,
                ended: Some(ended),
                ..pane
            })
        })
        .collect()
}
