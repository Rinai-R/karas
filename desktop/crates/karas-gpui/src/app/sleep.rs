//! Sessions that go to sleep once nobody has used them for a while, and wake with a message.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::Context;
use karas_core::herdr::HerdrPane;
use karas_core::sessions::archive::{QUEUED, is_quiet};
use karas_core::sessions::sleep::{Sleep, stays_awake};
use karas_core::system::i18n::Trouble;

use super::KarasApp;

/// One that couldn't be put to sleep is left alone for as long.
const AGAIN: Duration = Duration::from_secs(600);
const OPEN: Trouble = Trouble("it is open", "它正打开着");

#[derive(Default)]
pub(super) struct SleepState {
    /// Those that are being put to sleep, or couldn't be, and since when. By address.
    tried: HashMap<String, Instant>,
    is_at_it: bool,
    /// Those whose terminal was lost, and the one that each goes on in once the window knows that.
    moved: Vec<(String, String)>,
}

impl KarasApp {
    /// Why the window needs the agent of this session now.
    fn needs_awake(&self, pane: &HerdrPane, cx: &Context<Self>) -> Option<Trouble> {
        let is_open = self.active_pane_id.as_ref() == Some(&pane.id);
        self.has_unsent(pane, cx).or(is_open.then_some(OPEN))
    }

    /// Puts those to sleep that nobody has used for long. One after the other, as each has to leave.
    pub(super) fn sleep_quiet(&mut self, cx: &mut Context<Self>) {
        self.sleep.tried.retain(|_, at| at.elapsed() < AGAIN);
        let client = self.herdr.clone().filter(|_| self.cfg.sleep.enabled && !self.sleep.is_at_it);
        let Some(client) = client else { return };
        let (now, hours) = (chrono::Utc::now().timestamp_millis(), self.cfg.sleep.after_hours);
        let snapshot = self.sessions.snapshot();
        let mut quiet: Vec<HerdrPane> = snapshot
            .panes
            .iter()
            .filter(|p| is_quiet(p, hours, now) && self.needs_awake(p, cx).is_none())
            .filter(|p| !self.sleep.tried.contains_key(&p.address) && !self.is_being_archived(&p.address))
            .filter(|p| stays_awake(p, snapshot, &self.workspace, &self.topics.list).is_none())
            .cloned()
            .collect();
        quiet.sort_by_key(|p| p.last_active_ms);
        if quiet.is_empty() {
            return;
        }
        self.sleep.is_at_it = true;
        let (sleep, transcripts) = (Sleep { client, outbox: self.outbox.clone() }, self.transcripts.clone());
        cx.spawn(async move |this, cx| {
            for pane in quiet {
                let address = pane.address.clone();
                let noted = this.update(cx, |app, _| app.sleep.tried.insert(address.clone(), Instant::now()));
                if noted.is_err() {
                    return;
                }
                let (first, store, seen) = (sleep.clone(), transcripts.clone(), pane.clone());
                let drowsy =
                    cx.background_executor().spawn(async move { first.prepare(&store, &seen) }).await;
                let slept = match drowsy {
                    Ok(drowsy) => {
                        // What the user did meanwhile counts.
                        let why = this.update(cx, |app, cx| app.needs_awake(&pane, cx));
                        let why = why.unwrap_or(Some(QUEUED));
                        let store = transcripts.clone();
                        cx.background_executor().spawn(async move { drowsy.fall_asleep(&store, why) }).await
                    }
                    Err(err) => Err(err),
                };
                if let Err(err) = slept {
                    log::info!("{address} was quiet for long and stays awake: {err:#}");
                }
            }
            let _ = this.update(cx, |app, _| app.sleep.is_at_it = false);
        })
        .detach();
    }

    /// Sets right what happened to those that sleep while nobody looked.
    pub(super) fn tend_sleepers(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.herdr.clone().filter(|_| self.outbox.is_kept()) else { return };
        cx.spawn(async move |this, cx| {
            let tended = cx.background_executor().spawn(async move { client.tend_sleepers() }).await;
            match tended {
                Ok(moved) => {
                    let _ = this.update(cx, |app, cx| {
                        if !moved.is_empty() {
                            app.sleep.moved = moved;
                            app.follow_moved(cx);
                            app.recompute_partition();
                        }
                    });
                }
                Err(err) => log::warn!("those that sleep weren't looked after: {err:#}"),
            }
        })
        .detach();
    }

    /// Has what is kept here of those that were lost go by their new terminal.
    pub(super) fn follow_moved(&mut self, cx: &mut Context<Self>) {
        let (Some(client), false) = (self.herdr.clone(), self.sleep.moved.is_empty()) else { return };
        for (old, new) in std::mem::take(&mut self.sleep.moved) {
            let is_there = self.sessions.snapshot().panes.iter().any(|p| p.address == new);
            if !is_there || !self.outbox.goes_on_at(&old, &new) {
                self.sleep.moved.push((old, new));
                continue;
            }
            self.goes_on_at(&old, &new, cx);
            let client = client.clone();
            cx.background_executor()
                .spawn(async move {
                    if let Err(err) = client.remove_lost(&old) {
                        log::warn!("{old} is still listed: {err:#}");
                    }
                })
                .detach();
        }
    }

    /// The session at `old` is in another terminal now, with all that was kept of it here.
    fn goes_on_at(&mut self, old: &str, new: &str, cx: &mut Context<Self>) {
        let (from, to) = (format!("hc:{old}"), format!("hc:{new}"));
        self.activity.goes_on_as(&from, &to);
        self.reviews.goes_on_as(&from, &to);
        if let Some(quotes) = self.side_quotes.remove(&from) {
            self.side_quotes.insert(to.clone(), quotes);
        }
        self.change_workspace(cx, |file| file.goes_on_at(old, new));
        let is_open = self.active_pane_id.as_ref() == Some(&from);
        if is_open {
            self.stash_draft(cx);
            self.composer_input.update(cx, |input, cx| input.clear(cx));
        }
        self.move_draft(&from, &to);
        if is_open {
            self.active_pane_id = None;
            self.select_pane_internal(to, cx);
        }
        cx.notify();
    }
}
