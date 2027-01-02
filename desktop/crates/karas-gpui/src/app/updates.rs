//! Keeping Karas itself up to date. A new version is fetched in the background and takes the place
//! of this one when it quits; when that is, is up to the user.

use std::time::Duration;

use gpui::Context;
use karas_core::system::config::{load_state, save_state};
use karas_core::system::i18n::{Lang, Trouble, tr};
use karas_core::system::updates::{
    Fetched, Installed, NotCopied, Release, applications, may_write_in, newer,
};

use super::KarasApp;
use super::telling::About;
use crate::platform::opening::{self, Kind};
use crate::ui::notice_bar::Notice;

/// How long after it was opened Karas first looks, and how often after that.
const FIRST_LOOK: Duration = Duration::from_secs(20);
const LOOK_EVERY: Duration = Duration::from_secs(6 * 3600);
/// The version in which the user closed the notice that Karas has to be moved.
const CLOSED_FILE: &str = "move-closed.json";

/// Karas where nothing can take its place, as on a disk image.
pub struct Stuck {
    app: Installed,
    step: Step,
    /// The user doesn't want to hear of it again. It is still said where they look for updates.
    is_closed: bool,
}

enum Step {
    Offered,
    /// This account may not put anything there.
    Barred,
    /// One of this version is there already.
    Taken(String),
    Moving,
}

impl Stuck {
    /// Blocks on the disk.
    fn new(app: Installed) -> Self {
        let step = if may_write_in(&applications()) { Step::Offered } else { Step::Barred };
        let is_closed = load_state::<String>(CLOSED_FILE) == karas_core::version();
        Self { app, step, is_closed }
    }

    /// What to say to somebody who looks for updates.
    fn text(&self, lang: Lang) -> String {
        match (&self.step, lang) {
            (Step::Offered | Step::Barred, _) => {
                tr(lang, "Move it to Applications first", "请先移到「应用程序」").to_string()
            }
            (Step::Taken(version), Lang::Zh) => format!("「应用程序」里已有 Karas {version}"),
            (Step::Taken(version), _) => format!("Karas {version} is in Applications already"),
            (Step::Moving, _) => tr(lang, "Moving to Applications…", "正在移到「应用程序」…").to_string(),
        }
    }

    /// Why Karas doesn't do it itself.
    pub fn bar(&self, lang: Lang) -> Option<&'static str> {
        matches!(self.step, Step::Barred).then(|| {
            tr(lang, "Only an administrator of this Mac can do that", "这个账户没有权限，要由管理员来移")
        })
    }

    fn action(&self, lang: Lang) -> Option<&'static str> {
        match self.step {
            Step::Offered => Some(tr(lang, "Move", "移动")),
            Step::Taken(_) => Some(tr(lang, "Replace", "替换")),
            Step::Barred | Step::Moving => None,
        }
    }
}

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
    /// There may be one, but this Karas has to be moved first.
    Stuck(Stuck),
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
            (Self::Stuck(stuck), _) => stuck.text(lang),
            (Self::Failed(_), _) => tr(lang, "The update failed", "更新失败").to_string(),
        })
    }

    /// What `act_on_update` does.
    pub fn action(&self, lang: Lang) -> Option<&'static str> {
        Some(match self {
            Self::Looking => return None,
            Self::Stuck(stuck) => return stuck.action(lang),
            Self::Out(_) => tr(lang, "Download", "下载"),
            Self::Ready(_) => tr(lang, "Restart", "重启"),
            Self::Unknown | Self::Latest | Self::Failed(_) => tr(lang, "Check for Updates", "检查更新"),
        })
    }

    /// Whether the user should hear of it without asking.
    pub fn is_news(&self) -> bool {
        matches!(self, Self::Out(_) | Self::Ready(_))
    }

    /// That Karas has to be moved, until the user closes that.
    pub(super) fn notice(&self, lang: Lang) -> Option<Notice> {
        let Self::Stuck(stuck) = self else { return None };
        let asked = tr(lang, "Move Karas to Applications", "请移到「应用程序」");
        let text = match (&stuck.step, stuck.bar(lang)) {
            (_, Some(why)) => format!("{asked}{}{why}", tr(lang, ". ", "。")),
            (Step::Offered, _) => asked.to_string(),
            _ => stuck.text(lang),
        };
        let stays = !matches!(stuck.step, Step::Moving);
        let notice = Notice { text: text.into(), is_error: false, stays, action: stuck.action(lang) };
        (!stuck.is_closed).then_some(notice)
    }
}

impl KarasApp {
    pub(super) fn keep_up_to_date(&mut self, cx: &mut Context<Self>) {
        if self.cfg.updates {
            self.look_if_stuck(Installed::this, cx);
        }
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
            Update::Out(release) => opening::open(Kind::Link, &release.page),
            Update::Stuck(_) => self.move_to_applications(cx),
            _ => self.look_for_update(true, cx),
        }
    }

    /// Finds out whether Karas has to be moved before it can be updated.
    pub(super) fn look_if_stuck(
        &mut self,
        app: impl FnOnce() -> Option<Installed> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let look = cx
            .background_executor()
            .spawn(async move { app().filter(Installed::is_stuck).map(Stuck::new) });
        cx.spawn(async move |this, cx| {
            let Some(stuck) = look.await else { return };
            let _ = this.update(cx, |app, cx| {
                app.update = Update::Stuck(stuck);
                cx.notify();
            });
        })
        .detach();
    }

    fn move_to_applications(&mut self, cx: &mut Context<Self>) {
        let Update::Stuck(stuck) = &mut self.update else { return };
        let replace = match stuck.step {
            Step::Offered => false,
            Step::Taken(_) => true,
            Step::Barred | Step::Moving => return,
        };
        stuck.step = Step::Moving;
        cx.notify();
        let app = stuck.app.clone();
        let copy = cx.background_executor().spawn(async move { app.copy_to(&applications(), replace) });
        cx.spawn(async move |this, cx| {
            let copied = copy.await;
            let _ = this.update(cx, |app, cx| {
                let why = match copied {
                    Ok(there) => {
                        log::info!("Karas goes on from {}", there.display());
                        cx.set_restart_path(there);
                        return cx.restart();
                    }
                    Err(NotCopied::Taken(version)) => return app.stay(Step::Taken(version), cx),
                    Err(NotCopied::Open) => anyhow::anyhow!(Trouble(
                        "the one in Applications is open, quit it first",
                        "「应用程序」里的 Karas 正在运行，请先退出它",
                    )),
                    Err(NotCopied::Failed(why)) => anyhow::anyhow!(why),
                };
                app.stay(Step::Offered, cx);
                app.show_error(About::Other, tr(app.lang, "Karas wasn't moved", "没有移动"), &why, cx);
            });
        })
        .detach();
    }

    fn stay(&mut self, step: Step, cx: &mut Context<Self>) {
        if let Update::Stuck(stuck) = &mut self.update {
            stuck.step = step;
        }
        cx.notify();
    }

    /// The user closed the notice that Karas has to be moved.
    pub(super) fn close_stuck(&mut self) {
        let Update::Stuck(stuck) = &mut self.update else { return };
        stuck.is_closed = true;
        if matches!(stuck.step, Step::Taken(_)) {
            stuck.step = Step::Offered;
        }
        let _ = save_state(CLOSED_FILE, &karas_core::version());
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

    /// Looks for a newer Karas and fetches it. Unless it was `asked` for, only a build that can be
    /// replaced does, and nothing is said if it fails.
    pub(super) fn look_for_update_of(
        &mut self,
        app: impl FnOnce() -> Option<Installed> + Send + 'static,
        asked: bool,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.update, Update::Looking | Update::Ready(_) | Update::Stuck(_)) {
            return;
        }
        self.update = Update::Looking;
        cx.notify();
        let look = cx.background_executor().spawn(async move {
            let installed = app();
            if installed.is_none() && !asked {
                return Ok(Update::Unknown);
            }
            if let Some(stuck) = installed.clone().filter(Installed::is_stuck) {
                return Ok(Update::Stuck(Stuck::new(stuck)));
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
