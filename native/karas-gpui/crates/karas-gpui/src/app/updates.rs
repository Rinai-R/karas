//! Keeping Karas itself up to date. A new version is put in place in the background; when to
//! change over to it is up to the user.

use std::time::Duration;

use gpui::Context;
use karas_core::i18n::{Lang, tr};
use karas_core::updates::{Installed, Release, newer};

use super::KarasApp;
use crate::macos_chrome::open_external_path;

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
    /// It is in place and starts with the next Karas.
    Ready(String),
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
            (Self::Ready(version), Lang::Zh) => format!("Karas {version} 已装好"),
            (Self::Ready(version), _) => format!("Karas {version} is ready"),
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
            Update::Out(release) => open_external_path(&release.page),
            _ => self.look_for_update(true, cx),
        }
    }

    /// Looks for a newer Karas and puts it in place. Unless it was `asked` for, only a build that
    /// can be replaced does, and nothing is said if it fails.
    pub(super) fn look_for_update(&mut self, asked: bool, cx: &mut Context<Self>) {
        if matches!(self.update, Update::Looking | Update::Ready(_)) {
            return;
        }
        self.update = Update::Looking;
        cx.notify();
        let look = cx.background_executor().spawn(async move {
            let installed = Installed::this();
            if installed.is_none() && !asked {
                return Ok(Update::Unknown);
            }
            let Some(release) = newer()? else { return Ok(Update::Latest) };
            let Some(installed) = installed else { return Ok(Update::Out(release)) };
            installed.replace_with(&release)?;
            log::info!("Karas {} is in place", release.version);
            Ok(Update::Ready(release.version))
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
