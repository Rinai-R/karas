//! Keeping Karas itself up to date. A new version is fetched in the background and takes the place
//! of this one when it quits; when that is, is up to the user.

use std::time::Duration;

use gpui::Context;
use karas_core::system::i18n::{Lang, tr};
use karas_core::system::updates::{Fetched, Installed, ONLY_TELLS, Release, newer};

use super::KarasApp;
use crate::platform::opening::{self, Kind};

/// How long after it was opened Karas first looks, and how often after that.
const FIRST_LOOK: Duration = Duration::from_secs(20);
const LOOK_EVERY: Duration = Duration::from_secs(6 * 3600);

#[derive(Default)]
pub enum Update {
    #[default]
    Unknown,
    Looking,
    Latest,
    /// It is out, but this build can't be replaced by it.
    Out(Release),
    /// It waits for this Karas to quit.
    Ready(Fetched),
    Failed(String),
}

impl Update {
    /// What there is to say about it.
    pub fn text(&self, lang: Lang) -> Option<String> {
        Some(match (self, lang) {
            (Self::Unknown, _) => return None,
            (Self::Looking, _) => tr(lang, "Looking for updates…", "正在检查更新…").to_string(),
            (Self::Latest, _) => tr(lang, "Up to date", "已是最新").to_string(),
            (Self::Out(release), Lang::Zh) => format!("Karas {} 已发布", release.version),
            (Self::Out(release), _) => format!("Karas {} is out", release.version),
            (Self::Ready(new), Lang::Zh) => format!("Karas {} 已就绪", new.version),
            (Self::Ready(new), _) => format!("Karas {} is ready", new.version),
            (Self::Failed(_), _) => tr(lang, "The update failed", "更新失败").to_string(),
        })
    }

    /// What `act_on_update` does.
    pub fn action(&self, lang: Lang) -> Option<&'static str> {
        Some(match self {
            Self::Looking => return None,
            Self::Out(_) => tr(lang, "Download", "下载"),
            Self::Ready(_) => tr(lang, "Restart", "重启"),
            Self::Unknown | Self::Latest | Self::Failed(_) => tr(lang, "Check for Updates", "检查更新"),
        })
    }

    /// Whether the user should hear of it without asking.
    pub fn is_news(&self) -> bool {
        matches!(self, Self::Out(_) | Self::Ready(_))
    }
}

impl KarasApp {
    pub(super) fn keep_up_to_date(&mut self, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            let mut wait = FIRST_LOOK;
            loop {
                cx.background_executor().timer(wait).await;
                wait = LOOK_EVERY;
                let look = |app: &mut Self, cx: &mut Context<Self>| {
                    if app.cfg.updates && !app.update.is_news() {
                        app.look_for_update(false, cx);
                    }
                };
                if this.update(cx, look).is_err() {
                    break;
                }
            }
        });
        self._bg_tasks.push(task);
    }

    pub(super) fn act_on_update(&mut self, cx: &mut Context<Self>) {
        match &self.update {
            Update::Ready(_) => cx.restart(),
            Update::Out(release) => {
                // A file that installs itself needs no words, unlike what is built from source.
                let what = if ONLY_TELLS { &release.archive } else { &release.page };
                opening::open(Kind::Link, what)
            }
            _ => self.look_for_update(true, cx),
        }
    }

    /// Changes over to the new version, if there is one. Only for when Karas quits.
    pub(super) fn finish_update(&mut self) {
        let Update::Ready(new) = std::mem::take(&mut self.update) else { return };
        let version = new.version.clone();
        match new.put_in_place() {
            Ok(()) => log::info!("Karas {version} is in place"),
            Err(why) => log::warn!("Karas {version} can't be put in place: {why}"),
        }
    }

    pub(super) fn look_for_update(&mut self, asked: bool, cx: &mut Context<Self>) {
        self.look_for_update_of(Installed::this, asked, cx);
    }

    /// Looks for a newer Karas, and fetches it where it can take the place of this one. Unless it was
    /// `asked` for, a build from source doesn't, and nothing is said if it fails.
    pub(super) fn look_for_update_of(
        &mut self,
        app: impl FnOnce() -> Option<Installed> + Send + 'static,
        asked: bool,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.update, Update::Looking | Update::Ready(_)) {
            return;
        }
        self.update = Update::Looking;
        cx.notify();
        let look = cx.background_executor().spawn(async move {
            let installed = app();
            if installed.is_none() && !asked && !ONLY_TELLS {
                return Ok(Update::Unknown);
            }
            let Some(release) = newer()? else { return Ok(Update::Latest) };
            let Some(installed) = installed else { return Ok(Update::Out(release)) };
            let new = installed.fetch(&release)?;
            log::info!("Karas {} takes over when this one quits", new.version);
            Ok(Update::Ready(new))
        });
        cx.spawn(async move |this, cx| {
            let found = look.await.unwrap_or_else(|why: String| {
                log::warn!("Karas can't be updated: {why}");
                if asked { Update::Failed(why) } else { Update::Unknown }
            });
            let _ = this.update(cx, |app, cx| {
                app.update = found;
                cx.notify();
            });
        })
        .detach();
    }
}
