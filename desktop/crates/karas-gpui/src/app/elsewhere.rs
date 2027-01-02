//! Sessions on other computers: what is handed out to them, and getting a computer back.

use std::sync::Arc;

use gpui::Context;
use karas_core::herdr::HerdrClient;
use karas_core::herdr::computer::HerdrComputer;
use karas_core::herdr::machines::Ask;
use karas_core::remote::computers::computers_dir;
use karas_core::remote::work::paired;
use karas_core::system::config::karas_config_dir;
use karas_core::system::i18n::tr;
use karas_core::transcript::TranscriptStore;
use karas_core::work::{Computer, Computers, Desk, Following, Jobs, Why, follow};

use super::KarasApp;
use super::launch::OFFLINE;
use super::telling::About;

/// Passes on what sessions on other computers say, for as long as it is kept.
pub(super) fn follow_work(transcripts: Arc<TranscriptStore>) -> Following {
    follow(Desk::new(Jobs::new(karas_config_dir())), move || computers(&transcripts))
}

/// As if Karas were closed.
#[cfg(test)]
pub(super) fn follow_nothing() -> Following {
    follow(Desk::new(Jobs::new(karas_config_dir().join("none"))), || None)
}

/// This computer and all others. `None` while nothing runs here that could be told anything.
fn computers(transcripts: &Arc<TranscriptStore>) -> Option<Computers> {
    let client = HerdrClient::connect_default()?;
    let here = HerdrComputer::here(&client, transcripts).ok()?;
    let by_ssh = HerdrComputer::others(&client, transcripts).unwrap_or_default();
    let by_ssh = by_ssh.into_iter().map(|other| Arc::new(other) as Arc<dyn Computer>);
    let paired = paired(&computers_dir()).unwrap_or_default();
    let paired = paired.into_iter().map(|other| Arc::new(other) as Arc<dyn Computer>);
    Some((Arc::new(here), by_ssh.chain(paired).collect()))
}

impl KarasApp {
    /// Does what gets the computer of the open session back.
    pub(super) fn get_computer_back(&mut self, cx: &mut Context<Self>) {
        let Some(pane) = self.active_pane() else { return };
        let (Some(off), Some(name)) = (pane.cut_off.clone(), pane.machine().map(str::to_string)) else {
            return;
        };
        if pane.far {
            if let Some((id, _)) = self.remote.computers.as_ref().and_then(|all| all.place(&pane.address)) {
                self.call_computer(id, cx);
            }
            return;
        }
        let about = About::Session(pane.id.clone());
        if !self.dialing.insert(name.clone()) {
            return;
        }
        cx.notify();
        let failed = tr(self.lang, "Connection failed", "连接失败");
        let Some(client) = self.herdr.clone() else {
            self.dialing.remove(&name);
            return self.show_error(about, failed, &OFFLINE.into(), cx);
        };
        let computer = name.clone();
        cx.spawn(async move |this, cx| {
            let tried = cx.background_executor().spawn(async move {
                let asked = match off.why {
                    // Both take what a person types.
                    Why::NeedsLogin => client.ask_in_terminal(Ask::Login(&name))?,
                    Why::NeedsUpdate => client.ask_in_terminal(Ask::Update(&name))?,
                    Why::Lost(_) => {
                        // If that fails the line goes on saying why.
                        client.reconnect_machine(&name)?;
                        return anyhow::Ok(None);
                    }
                };
                Ok(Some(asked))
            });
            let tried = tried.await;
            let _ = this.update(cx, |app, cx| {
                app.dialing.remove(&computer);
                match tried {
                    Ok(Some(terminal)) => {
                        let id = terminal.id.clone();
                        app.sessions.started(terminal);
                        app.sessions_changed(cx);
                        app.select_pane(id, cx);
                    }
                    Ok(None) => cx.notify(),
                    Err(err) => app.show_error(about, failed, &err, cx),
                }
            });
        })
        .detach();
    }
}
