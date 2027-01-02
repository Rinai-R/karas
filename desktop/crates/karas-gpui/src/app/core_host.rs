//! Keeping herdr-core up. It is started once when Karas opens and finds it down. After that, and
//! to install or update it, the user is asked: they may have stopped it on purpose.

use gpui::Context;
use karas_core::herdr::core_setup::{self, CoreFit};
use karas_core::herdr::HerdrClient;
use karas_core::system::i18n::{Lang, tr};

use super::KarasApp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreJob {
    Start,
    Install,
    Update,
}

impl CoreJob {
    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Start => tr(lang, "Start", "启动"),
            Self::Install => tr(lang, "Install", "安装"),
            Self::Update => tr(lang, "Update", "更新"),
        }
    }

    pub fn doing(self, lang: Lang) -> &'static str {
        match self {
            Self::Start => tr(lang, "Starting herdr-core…", "正在启动 herdr-core…"),
            Self::Install => tr(lang, "Installing herdr-core…", "正在安装 herdr-core…"),
            Self::Update => tr(lang, "Updating herdr-core…", "正在更新 herdr-core…"),
        }
    }
}

#[derive(Default)]
pub struct CoreHost {
    pub busy: Option<CoreJob>,
    /// Why the last job failed.
    pub error: Option<String>,
    /// Whether it is installed; not known before it was looked for.
    pub(super) installed: Option<bool>,
    /// It has been up, or starting it was tried.
    settled: bool,
}

/// What stands between the user and their sessions.
pub struct CoreNotice {
    pub text: &'static str,
    pub detail: String,
    pub action: Option<CoreJob>,
    pub busy: bool,
}

impl KarasApp {
    pub(super) fn core_notice(&self) -> Option<CoreNotice> {
        let lang = self.lang;
        let notice = |text, detail: &str, action| {
            let detail = self.core.error.clone().unwrap_or_else(|| detail.to_string());
            Some(CoreNotice { text, detail, action, busy: false })
        };
        if let Some(job) = self.core.busy {
            let text = job.doing(lang);
            return Some(CoreNotice { text, detail: String::new(), action: None, busy: true });
        }
        if self.sessions.snapshot().online {
            return match self.sessions.snapshot().core_fit {
                CoreFit::Fits => None,
                CoreFit::TooOld => notice(
                    tr(lang, "herdr-core is too old", "herdr-core 版本过旧"),
                    tr(
                        lang,
                        "Some of what Karas does needs a newer one. Sessions keep running while it updates.",
                        "部分功能需要更新的版本。更新时会话会继续运行。",
                    ),
                    core_setup::is_ours().then_some(CoreJob::Update),
                ),
                CoreFit::TooNew => notice(
                    tr(lang, "Karas is too old", "Karas 版本过旧"),
                    tr(lang, "This herdr-core needs a newer Karas.", "当前的 herdr-core 需要更新版本的 Karas。"),
                    None,
                ),
            };
        }
        if !core_setup::is_ours() {
            return notice(tr(lang, "herdr-core isn't running", "herdr-core 未运行"), "", None);
        }
        match self.core.installed {
            None => Some(CoreNotice {
                text: tr(lang, "Connecting to herdr-core…", "正在连接 herdr-core…"),
                detail: String::new(),
                action: None,
                busy: true,
            }),
            Some(true) => notice(
                tr(lang, "herdr-core isn't running", "herdr-core 未运行"),
                tr(lang, "Your sessions run in it.", "会话都运行在它里面。"),
                Some(CoreJob::Start),
            ),
            Some(false) => notice(
                tr(lang, "herdr-core isn't installed", "未安装 herdr-core"),
                tr(
                    lang,
                    "Sessions run in it, and keep running when Karas closes. It is installed from herdr.dev into ~/.local/bin.",
                    "会话运行在它里面，关闭 Karas 也不会中断。它会从 herdr.dev 下载并安装到 ~/.local/bin。",
                ),
                Some(CoreJob::Install),
            ),
        }
    }

    /// Does what the notice offers.
    pub(super) fn run_core_action(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = self.core_notice().and_then(|notice| notice.action) {
            self.run_core_job(job, cx);
        }
    }

    /// What a poll found. Starts a core that is down when the app opens.
    pub(super) fn core_polled(&mut self, installed: Option<bool>, cx: &mut Context<Self>) {
        self.core.installed = installed.or(self.core.installed);
        if self.sessions.snapshot().online {
            self.core.settled = true;
        } else if !self.core.settled && self.core.installed == Some(true) && core_setup::is_ours() {
            self.run_core_job(CoreJob::Start, cx);
        }
    }

    pub(super) fn run_core_job(&mut self, job: CoreJob, cx: &mut Context<Self>) {
        if self.core.busy.is_some() {
            return;
        }
        self.core.busy = Some(job);
        self.core.error = None;
        self.core.settled = true;
        cx.notify();
        let transcripts = self.transcripts.clone();
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move {
                    let client = match job {
                        CoreJob::Start => core_setup::start(),
                        CoreJob::Install => core_setup::install(),
                        CoreJob::Update => core_setup::update(),
                    };
                    client
                        .and_then(|client| {
                            let mut snapshot =
                                client.fetch_snapshot().map_err(|err| format!("{err:#}"))?;
                            transcripts.mark_last_turns(&mut snapshot.panes);
                            Ok((client, snapshot))
                        })
                        .map_err(|why| (why, core_setup::find().is_some()))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.core.busy = None;
                match done {
                    Ok((client, snapshot)) => {
                        app.use_core(client, cx);
                        app.take_sessions(snapshot, Vec::new(), cx);
                    }
                    Err((why, installed)) => {
                        log::warn!("{job:?} of herdr-core failed: {why}");
                        app.core.installed = Some(installed);
                        app.core.error = Some(why);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn use_core(&mut self, client: HerdrClient, cx: &mut Context<Self>) {
        self.herdr = Some(client.clone());
        self.sessions.connected();
        self.terminal_view.update(cx, |terminal, _| terminal.set_herdr(Some(client)));
        self.watch_machines(cx);
    }
}
