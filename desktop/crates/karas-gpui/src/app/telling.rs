//! What the window says of what was just done, and of what went wrong.

use std::collections::VecDeque;
use std::time::Duration;

use gpui::{Context, Task};
use karas_core::system::i18n::{Lang, Trouble, TroubleWith, tr};

use super::{ActiveModal, KarasApp};
use crate::chat::header::ActiveSurface;
use crate::platform::opening::{Kind, Unopened};
use crate::ui::notice_bar::Notice;

/// How long something is said that needs no attention.
const PASSING: Duration = Duration::from_millis(1600);

/// What a failure is about, by pane id. Once the same works, it is taken back.
#[derive(Debug, Clone, PartialEq)]
pub enum About {
    Sending(String),
    Stopping(String),
    Session(String),
    Copying,
    Other,
}

impl About {
    fn pane(&self) -> Option<&str> {
        match self {
            Self::Sending(id) | Self::Stopping(id) | Self::Session(id) => Some(id),
            Self::Copying | Self::Other => None,
        }
    }
}

struct Failure {
    about: About,
    /// The session, as it was called then. It may be gone.
    whose: String,
    text: String,
    /// It failed while a dialog or a picture was open, maybe because of what was pressed there.
    over: bool,
}

#[derive(Default)]
pub struct Told {
    /// It covers the others for a moment, and they are there again after it.
    passing: Option<(String, Task<()>)>,
    failed: Option<Failure>,
    /// Nothing failed, but it is too much to read in a moment. Each is said only once, so none
    /// takes the place of another.
    lasting: VecDeque<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    Composer,
    /// Without a composer, as above a terminal, which would have less room for its rows.
    Header,
    /// Over everything else.
    Over,
}

impl KarasApp {
    /// Says something that goes by itself.
    pub(super) fn flash_banner(&mut self, text: String, cx: &mut Context<Self>) {
        let end = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PASSING).await;
            let _ = this.update(cx, |app, cx| {
                app.told.passing = None;
                cx.notify();
            });
        });
        self.told.passing = Some((text, end));
        cx.notify();
    }

    /// Says something until [`Self::unsay`] takes it back.
    pub(super) fn say(&mut self, text: String, cx: &mut Context<Self>) {
        self.told.passing = Some((text, Task::ready(())));
        cx.notify();
    }

    pub(super) fn unsay(&mut self, text: &str, cx: &mut Context<Self>) {
        self.told.passing.take_if(|(said, _)| said == text);
        cx.notify();
    }

    /// Says something that stays until the user closes it, though nothing failed.
    pub(super) fn say_for_long(&mut self, text: String, cx: &mut Context<Self>) {
        self.told.lasting.push_back(text);
        cx.notify();
    }

    /// Says what went wrong, until the user closes it, something else fails or the same works after
    /// all. It stays in other sessions too, with the name of its own: it often fails when the user
    /// has gone elsewhere already, and would never be seen if it waited there. The log keeps it.
    pub(super) fn show_error(
        &mut self,
        about: About,
        what: &str,
        err: &anyhow::Error,
        cx: &mut Context<Self>,
    ) {
        log::warn!("{what}: {err:#}");
        let why = match err.downcast_ref::<Trouble>() {
            Some(Trouble(en, zh)) => tr(self.lang, en, zh).to_string(),
            None => match err.downcast_ref::<TroubleWith>() {
                Some(trouble) => trouble.in_lang(self.lang),
                None => format!("{err:#}"),
            },
        };
        let panes = &self.sessions.snapshot().panes;
        let pane = about.pane().and_then(|id| panes.iter().find(|p| p.id == id));
        let whose = pane.map(|pane| pane.conversation_title()).unwrap_or_default();
        let (text, over) = (format!("{what}: {why}"), self.is_covered());
        self.told.failed = Some(Failure { about, whose, text, over });
        // What it says may be that the same went well.
        self.told.passing = None;
        cx.notify();
    }

    /// It works now, so that it failed needn't be said anymore.
    pub(super) fn settle(&mut self, about: &About, cx: &mut Context<Self>) {
        if self.told.failed.take_if(|failed| failed.about == *about).is_some() {
            cx.notify();
        }
    }

    pub(super) fn close_notice(&mut self, cx: &mut Context<Self>) {
        if self.told.failed.take().is_none() && self.told.lasting.pop_front().is_none() {
            self.close_stuck();
        }
        cx.notify();
    }

    fn is_covered(&self) -> bool {
        self.active_modal != ActiveModal::None || self.viewer.is_some()
    }

    fn is_open_here(&self, pane_id: &str) -> bool {
        !self.topics.is_shown() && self.active_pane_id.as_deref() == Some(pane_id)
            || self.side_pane().is_some_and(|side| side.id == pane_id)
    }

    /// What there is to say, and where. Never in two places.
    pub(super) fn notice(&self) -> Option<(Notice, Place)> {
        let notice =
            |text: String, is_error, stays| Notice { text: text.into(), is_error, stays, action: None };
        let (notice, over) = if let Some((text, _)) = &self.told.passing {
            (notice(text.clone(), false, false), true)
        } else if let Some(failed) = &self.told.failed {
            let here = failed.about.pane().is_none_or(|id| self.is_open_here(id));
            let text = match here || failed.whose.is_empty() {
                true => failed.text.clone(),
                false => format!("{} · {}", failed.whose, failed.text),
            };
            (notice(text, true, true), failed.over)
        } else if let Some(text) = self.told.lasting.front() {
            (notice(text.clone(), false, true), false)
        } else if let Some(stuck) = self.update.notice(self.lang) {
            (stuck, false)
        } else {
            let waits = if self.topics.is_shown() { self.leaderless() } else { self.slow_notice() };
            (notice(waits?.to_string(), false, false), false)
        };
        Some((notice, if over && self.is_covered() { Place::Over } else { self.place() }))
    }

    pub(super) fn place(&self) -> Place {
        if self.topics.is_shown() {
            return if self.topics.has_composer() { Place::Composer } else { Place::Over };
        }
        let writes = match self.active_pane() {
            Some(pane) => pane.ended.is_none(),
            None => self.active_bot_id.is_some(),
        };
        match self.shown_surface() {
            ActiveSurface::Chat | ActiveSurface::Split if writes => Place::Composer,
            _ => Place::Header,
        }
    }

    /// Says that something the user pressed didn't open.
    pub(super) fn tell_unopened(&mut self, unopened: Unopened, cx: &mut Context<Self>) {
        let Unopened { name, kind, is_missing } = unopened;
        // Only what a session named may be on another machine, where nobody has looked.
        let elsewhere = (is_missing && kind == Kind::Named).then(|| self.machines_here()).unwrap_or_default();
        let what = match (kind, is_missing, self.lang) {
            (_, true, Lang::Zh) if let [machine] = &elsewhere[..] => {
                format!("这台电脑上没有这个文件，会话在 {machine} 上")
            }
            (_, true, Lang::En) if let [machine] = &elsewhere[..] => {
                format!("This file isn't on this computer, and the session is on {machine}")
            }
            (_, true, lang) if !elsewhere.is_empty() => {
                tr(lang, "This file isn't on this computer", "这台电脑上没有这个文件").to_string()
            }
            (Kind::Folder, true, lang) => tr(lang, "This folder can't be found", "找不到这个文件夹").to_string(),
            (_, true, lang) => tr(lang, "This file can't be found", "找不到这个文件").to_string(),
            (Kind::Folder, false, lang) => tr(lang, "This folder can't be opened", "打不开这个文件夹").to_string(),
            (Kind::Link, false, lang) => tr(lang, "This link can't be opened", "打不开这个链接").to_string(),
            (_, false, lang) => tr(lang, "This file can't be opened", "打不开这个文件").to_string(),
        };
        self.show_error(About::Other, &what, &anyhow::anyhow!(name), cx);
    }

    /// The other machines on which the open session, or members of the open topic, are.
    fn machines_here(&self) -> Vec<String> {
        let panes = &self.sessions.snapshot().panes;
        let open: Vec<_> = match self.topics.open.as_deref() {
            Some(topic) => panes.iter().filter(|pane| pane.topic == topic).collect(),
            None => self.active_pane().into_iter().collect(),
        };
        let mut machines: Vec<_> = open.iter().filter_map(|pane| pane.machine()).map(str::to_string).collect();
        // Another member may have named it.
        if !machines.is_empty() && open.iter().any(|pane| pane.machine().is_none()) {
            machines.push(String::new());
        }
        machines.sort();
        machines.dedup();
        machines
    }

    /// What is said, for tests.
    #[cfg(test)]
    pub(super) fn said(&self) -> Option<String> {
        self.notice().map(|(notice, _)| notice.text.to_string())
    }
}
