//! Remote control: the phones and computers that work with this one, and the computers this one
//! works with. Each is added in the settings, and stays connected while Karas runs.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::Result;
use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{Context, Entity, Focusable, ScrollHandle, Task, Window, prelude::*};
use karas_core::system::config::karas_config_dir;
use karas_core::work::Jobs;
use karas_core::herdr::HerdrPane;
use karas_core::herdr::machines::{Ask, Machine, Refusal};
use karas_core::remote::computers::{Computer, Computers, computers_dir};
use karas_core::remote::desk::{Desk, phones_dir};
use karas_core::remote::pairing::{Binding, EXPIRED, Invite, Join, Offer, SignIn, explain, relay_origin};
use karas_core::remote::phones::{Phone, Phones, Power};
use karas_core::system::i18n::{Lang, Trouble, tr};
use karas_core::system::reason::Reason;

use super::computers::FarChat;
use super::telling::About;
use super::{ActiveModal, KarasApp};
use crate::content::sketches;
use crate::settings::remote_page::QrImage;
use crate::settings::settings_modal::SettingsPage;
use crate::ui::components::{InputEvent, KarasTextInput};
use crate::ui::copy_button::{Copied, write_text};
use crate::ui::motion::FOLD;
use crate::ui::theme::KarasTheme;

const NO_CORE: Trouble = Trouble("herdr-core isn't running", "herdr-core 未运行");
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// herdr-core doesn't tell when the line to a computer changes.
const ASK_EVERY: Duration = Duration::from_secs(2);
/// How long it is said that something was copied or saved.
const SAID_FOR: Duration = Duration::from_millis(1600);
const CALLS_FOR: Duration = Duration::from_secs(4);

/// What can be done on the page. What removes something asks first, and does it when it comes again.
#[derive(Clone)]
pub enum RemoteAct {
    /// Shows a code for another device.
    Offer,
    Confirm,
    /// Whether the device that takes the code may run jobs.
    OfferJobs,
    /// Shows the fields for the relay, or puts them away as they were.
    ShowRelay,
    SaveRelay,
    /// Shows or hides what a device may do.
    Open(String),
    AllowJobs(String, bool),
    Remove(String),
    /// What was asked to be removed stays.
    Keep,
    /// Goes where a computer is added.
    GoAdd,
    /// Adds the computer whose code or address was typed.
    Add,
    /// Goes back to the lists, and gives up what is under way.
    Back,
    CopyDigits,
    Dismiss,
    RemoveComputer(String),
    RemoveMachine(String),
    Login(String),
    Update(String),
    Reconnect(String),
    /// Calls a paired computer now instead of in a while.
    CallNow(String),
}

/// What of the page is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Part {
    #[default]
    Lists,
    Add,
    /// The digits to enter at the other computer.
    Digits,
    /// The code for another device, and then where its digits are entered.
    Code,
    Enter,
}

/// Adding a computer.
#[derive(Default)]
pub enum Joining {
    #[default]
    None,
    Asking,
    /// Its digits wait to be entered at the other computer.
    Shown(Shown),
}

pub struct Shown {
    pub digits: String,
    pub expires_at: i64,
    join: Arc<Join>,
}

#[derive(Default)]
pub enum Pairing {
    #[default]
    None,
    /// The relay is asked for a code.
    Asking,
    Offered(Offered),
}

pub struct Offered {
    offer: Arc<Offer>,
    pub image: Rc<QrImage>,
    /// The phone has the code and shows its digits.
    pub scanned: bool,
    pub confirming: bool,
    cancelled: Arc<AtomicBool>,
}

impl Offered {
    /// What the picture says, for a phone that can't scan it.
    pub fn code(&self) -> String {
        self.offer.invite.code()
    }
}

pub struct RemoteState {
    phones: Option<Phones>,
    pub(super) computers: Option<Computers>,
    /// The open conversation, if it is on one of them.
    pub(super) chat: Option<FarChat>,
    /// Those herdr-core reaches with ssh, as last told while the page was open.
    pub machines: Vec<Machine>,
    /// Why no device can connect.
    pub blocked: Option<Reason>,
    pub pairing: Pairing,
    pub joining: Joining,
    pub trouble: Option<Reason>,
    /// What was asked to be removed, until that is confirmed.
    pub removing: Option<String>,
    /// The device whose permissions are shown.
    pub opened: Option<String>,
    pub offers_jobs: bool,
    pub relay_open: bool,
    pub relay_saved: bool,
    /// A computer is being added.
    pub adding: bool,
    pub digits_copied: bool,
    /// The lists are there again after another part.
    pub came_back: bool,
    asks_machines: Option<Task<()>>,
    pub scroll: ScrollHandle,
    pub address: Entity<KarasTextInput>,
    pub relay: Entity<KarasTextInput>,
    pub account: Entity<KarasTextInput>,
    pub password: Entity<KarasTextInput>,
    pub digits: Entity<KarasTextInput>,
}

impl RemoteState {
    /// Says on the page why something failed.
    fn tell(&mut self, err: &anyhow::Error, lang: Lang) {
        log::warn!("remote control: {err:#}");
        self.trouble = Some(explain(err, lang));
    }

    pub fn new(theme: &KarasTheme, window: &mut Window, cx: &mut Context<KarasApp>) -> Self {
        let mut input = |placeholder: &'static str| {
            cx.new(|cx| {
                let mut input = KarasTextInput::new(cx, placeholder, false, true);
                input.apply_theme(theme);
                input
            })
        };
        let relay = input("https://relay.example.com");
        let [address, account, password, digits] = [input("user@host"), input(""), input(""), input("0000 0000")];
        password.update(cx, |input, _| input.secret = true);
        digits.update(cx, |input, _| {
            input.monospace = true;
            input.font_size = 22.0;
        });

        cx.subscribe_in(&address, window, |app, _, event, _, cx| match event {
            InputEvent::Submitted(_) => app.add_computer(cx),
            _ => cx.notify(),
        })
        .detach();

        let form = [&relay, &account, &password];
        for (at, input) in form.into_iter().enumerate() {
            let next = form[(at + 1) % form.len()].clone();
            cx.subscribe_in(input, window, move |app, _, event, window, cx| match event {
                InputEvent::Submitted(_) => app.save_relay(window, cx),
                InputEvent::TabComplete => window.focus(&next.focus_handle(cx), cx),
                _ => cx.notify(),
            })
            .detach();
        }
        cx.subscribe(&digits, |app, _, event, cx| match event {
            InputEvent::Submitted(_) => app.confirm_pairing(cx),
            _ => {
                // As the other device shows them.
                let typed = app.remote.digits.read(cx).text().to_string();
                let digits: String = digits_in(&typed).chars().take(8).collect();
                let apart = match digits.split_at_checked(4) {
                    Some((first, second)) if !second.is_empty() => format!("{first} {second}"),
                    _ => digits,
                };
                if apart != typed {
                    app.remote.digits.update(cx, |input, cx| input.set_text(apart, cx));
                }
                cx.notify();
            }
        })
        .detach();

        Self {
            phones: None,
            computers: None,
            chat: None,
            machines: Vec::new(),
            blocked: None,
            pairing: Pairing::None,
            joining: Joining::None,
            trouble: None,
            removing: None,
            opened: None,
            offers_jobs: false,
            relay_open: false,
            relay_saved: false,
            adding: false,
            digits_copied: false,
            came_back: false,
            asks_machines: None,
            scroll: ScrollHandle::new(),
            address,
            relay,
            account,
            password,
            digits,
        }
    }

    pub fn part(&self) -> Part {
        match (&self.joining, &self.pairing) {
            (Joining::Shown(_), _) => Part::Digits,
            _ if self.adding => Part::Add,
            (_, Pairing::Offered(offered)) if offered.scanned => Part::Enter,
            (_, Pairing::Offered(_) | Pairing::Asking) => Part::Code,
            (_, Pairing::None) => Part::Lists,
        }
    }

    pub fn inputs(&self) -> [&Entity<KarasTextInput>; 5] {
        [&self.address, &self.relay, &self.account, &self.password, &self.digits]
    }

    /// The computers this one works with through the Karas there.
    pub fn computers(&self) -> Vec<Computer> {
        self.computers.as_ref().map(Computers::list).unwrap_or_default()
    }

    pub fn list(&self) -> Vec<Phone> {
        self.phones.as_ref().map(Phones::list).unwrap_or_default()
    }

    #[cfg(test)]
    pub(super) fn port(&self) -> Option<u16> {
        self.phones.as_ref().and_then(Phones::port)
    }

    #[cfg(test)]
    pub(super) fn take_phone(&self, binding: Binding) {
        self.phones.as_ref().unwrap().add(binding, &[]).unwrap();
    }

    /// As if Karas was quit.
    #[cfg(test)]
    pub(super) fn close_phones(&mut self) {
        self.phones = None;
    }

    fn offered(&mut self, offer: &Arc<Offer>) -> Option<&mut Offered> {
        match &mut self.pairing {
            Pairing::Offered(offered) if Arc::ptr_eq(&offered.offer, offer) => Some(offered),
            _ => None,
        }
    }
}

/// The digits in what was typed, which may have spaces as the phone shows them.
pub fn digits_in(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

impl KarasApp {
    /// Connects with what was paired before, if there is anything.
    pub(super) fn reach_paired_devices(&mut self, cx: &mut Context<Self>) {
        let has_any = |dir| std::fs::read_dir(dir).is_ok_and(|mut dir| dir.next().is_some());
        if has_any(phones_dir()) {
            self.open_phones(cx);
        }
        if has_any(computers_dir()) {
            self.open_computers(cx);
        }
    }

    pub(super) fn open_computers(&mut self, cx: &mut Context<Self>) {
        if self.remote.computers.is_some() {
            return;
        }
        let (tell, mut told) = mpsc::unbounded();
        let name = self.sessions.snapshot().host_name.clone();
        let opened = Computers::open(computers_dir(), &name, move || {
            // Nobody listens once the window is gone.
            let _ = tell.unbounded_send(());
        });
        match opened {
            Ok(computers) => self.remote.computers = Some(computers),
            Err(err) => {
                log::warn!("no other computer can be worked with: {err:#}");
                self.remote.tell(&err, self.lang);
                return;
            }
        }
        cx.spawn(async move |this, cx| {
            while told.next().await.is_some() {
                // What came meanwhile is told together.
                while told.try_recv().is_ok() {}
                if this.update(cx, |app, cx| app.take_far_sessions(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn open_phones(&mut self, cx: &mut Context<Self>) {
        if self.remote.phones.is_some() {
            return;
        }
        let (tell, mut told) = mpsc::unbounded();
        let opened = Desk::open(self.transcripts.clone(), self.outbox.clone(), sketches::drawer(cx.svg_renderer())).and_then(|desk| {
            Phones::open(phones_dir(), Arc::new(desk), move || {
                // Nobody listens once the window is gone.
                let _ = tell.unbounded_send(());
            })
        });
        match opened {
            Ok(phones) => {
                self.remote.phones = Some(phones);
                self.remote.blocked = None;
            }
            Err(err) => {
                log::warn!("no phone can connect: {err:#}");
                self.remote.blocked = Some(explain(&err, self.lang));
                return;
            }
        }
        cx.spawn(async move |this, cx| {
            while told.next().await.is_some() {
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn show_remote_page(&mut self, cx: &mut Context<Self>) {
        self.remote.trouble = None;
        self.remote.removing = None;
        self.remote.opened = None;
        self.remote.adding = false;
        self.remote.came_back = false;
        self.remote.relay_open = false;
        self.open_phones(cx);
        self.open_computers(cx);
        self.watch_machines(cx);
    }

    /// Asks herdr-core about the computers it reaches, and again for as long as they are shown.
    pub(super) fn watch_machines(&mut self, cx: &mut Context<Self>) {
        let asks = cx.spawn(async move |this, cx| {
            while let Ok(client) = this.update(cx, |app, _| app.herdr.clone()) {
                if let Some(client) = client {
                    let asked = cx.background_executor().spawn(async move { client.machines() }).await;
                    let _ = this.update(cx, |app, cx| {
                        // Also for how long something is cut off.
                        cx.notify();
                        match asked {
                            Ok(machines) => app.remote.machines = machines,
                            Err(err) => log::debug!("herdr-core tells of no computers: {err:#}"),
                        }
                    });
                }
                cx.background_executor().timer(ASK_EVERY).await;
                let shown = |app: &mut Self, _: &mut Context<Self>| {
                    app.shows_remote_page() || app.active_modal == ActiveModal::NewChat
                };
                if !this.update(cx, shown).unwrap_or(false) {
                    break;
                }
            }
        });
        self.remote.asks_machines = Some(asks);
    }

    fn shows_remote_page(&self) -> bool {
        self.active_modal == ActiveModal::Settings && self.settings_page == SettingsPage::Remote
    }

    /// Whether what is typed goes to a field that is gone from the page, as after pairing.
    pub(super) fn is_in_hidden_remote_field(&self, window: &Window, cx: &Context<Self>) -> bool {
        let state = &self.remote;
        let part = state.part();
        let shown = self.shows_remote_page();
        state.inputs().into_iter().any(|input| {
            let there = match input {
                input if *input == state.digits => part == Part::Enter,
                input if *input == state.address => part == Part::Add,
                _ => part == Part::Lists && state.relay_open,
            };
            let there = shown && there;
            !there && input.read(cx).focus_handle(cx).is_focused(window)
        })
    }

    pub(super) fn act_on_remote(
        &mut self,
        act: RemoteAct,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.remote.part();
        match act {
            RemoteAct::Offer => self.start_pairing(window, cx),
            RemoteAct::Confirm => self.confirm_pairing(cx),
            RemoteAct::OfferJobs => self.remote.offers_jobs ^= true,
            RemoteAct::ShowRelay => {
                self.remote.relay_open ^= true;
                self.remote.trouble = None;
                let (relay, state) = (self.cfg.relay.clone(), &self.remote);
                state.relay.update(cx, |input, cx| input.set_text(relay, cx));
                for input in [&state.account, &state.password] {
                    input.update(cx, |input, cx| input.clear(cx));
                }
                self.show_end_of_page(cx);
            }
            RemoteAct::SaveRelay => self.save_relay(window, cx),
            RemoteAct::Keep => self.remote.removing = None,
            RemoteAct::GoAdd => {
                self.remote.adding = true;
                self.remote.trouble = None;
                window.focus(&self.remote.address.focus_handle(cx), cx);
            }
            RemoteAct::Back => self.leave_part(cx),
            RemoteAct::CopyDigits => self.copy_digits(cx),
            RemoteAct::Dismiss => self.remote.trouble = None,
            RemoteAct::CallNow(id) => self.call_computer(id, cx),
            RemoteAct::Open(id) => {
                let open = self.remote.opened.as_ref() == Some(&id);
                self.remote.opened = (!open).then_some(id);
                self.remote.removing = None;
            }
            RemoteAct::AllowJobs(id, on) => {
                let allowed = self.remote.phones.as_ref().map(|phones| phones.allow(&id, Power::Jobs, on));
                if let Some(Err(err)) = allowed {
                    self.remote.tell(&err, self.lang);
                }
            }
            RemoteAct::Remove(id) => {
                let phones = self.remote.phones.clone();
                self.remove_paired(id, cx, move |id| phones.map_or(Ok(()), |phones| phones.remove(id)));
            }
            RemoteAct::Add => self.add_computer(cx),
            RemoteAct::RemoveComputer(id) => {
                let computers = self.remote.computers.clone();
                self.remove_paired(id, cx, move |id| computers.map_or(Ok(()), |all| all.remove(id)));
            }
            RemoteAct::RemoveMachine(name) => {
                let client = self.herdr.clone();
                self.remove_paired(name, cx, move |name| {
                    client.map_or(Ok(()), |client| client.remove_machine(name))
                });
            }
            RemoteAct::Login(name) => self.ask_about_machine(MachineAsk::Login(name), cx),
            RemoteAct::Update(name) => self.ask_about_machine(MachineAsk::Update(name), cx),
            RemoteAct::Reconnect(name) => self.reconnect_machine(name, cx),
        }
        self.remote.came_back = before != Part::Lists && self.remote.part() == Part::Lists;
        cx.notify();
    }

    /// The fields for the relay unfold at the end of the page, where they may be out of sight.
    fn show_end_of_page(&mut self, cx: &mut Context<Self>) {
        if !self.remote.relay_open {
            return;
        }
        cx.spawn(async move |this, cx| {
            let since = Instant::now();
            while since.elapsed() < FOLD {
                let _ = this.update(cx, |app, cx| {
                    app.remote.scroll.scroll_to_bottom();
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(16)).await;
            }
        })
        .detach();
    }

    /// Goes back to the lists, and gives up what is under way.
    fn leave_part(&mut self, cx: &mut Context<Self>) {
        self.remote.adding = false;
        self.remote.trouble = None;
        self.remote.came_back = true;
        self.cancel_joining(cx);
        self.cancel_pairing(cx);
    }

    /// Goes back one step on the page. False if there is none but to close it.
    pub(super) fn step_back_on_remote_page(&mut self, cx: &mut Context<Self>) -> bool {
        if self.settings_page != SettingsPage::Remote {
            return false;
        }
        if self.remote.part() != Part::Lists {
            self.leave_part(cx);
        } else if self.remote.removing.take().is_none() {
            return false;
        }
        true
    }

    fn save_relay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let relay = match relay_origin(self.remote.relay.read(cx).text()) {
            Ok(relay) => relay,
            Err(err) => return self.remote.tell(&err, self.lang),
        };
        self.remote.trouble = None;
        self.remote.relay_open = false;
        self.remote.relay_saved = true;
        if self.cfg.relay != relay {
            self.mutate_config(window, cx, |cfg| cfg.relay = relay);
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAID_FOR).await;
            let _ = this.update(cx, |app, cx| {
                app.remote.relay_saved = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn copy_digits(&mut self, cx: &mut Context<Self>) {
        let Joining::Shown(shown) = &self.remote.joining else { return };
        self.remote.digits_copied = write_text(&shown.digits, cx) == Copied::Yes;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAID_FOR).await;
            let _ = this.update(cx, |app, cx| {
                app.remote.digits_copied = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn call_computer(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(computers) = &self.remote.computers else { return };
        computers.call_now(&id);
        self.dialing.insert(id.clone());
        cx.spawn(async move |this, cx| {
            // It is told once it is there. If it isn't by then, one can try again.
            cx.background_executor().timer(CALLS_FOR).await;
            let _ = this.update(cx, |app, cx| {
                app.dialing.remove(&id);
                cx.notify();
            });
        })
        .detach();
    }

    fn start_pairing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.remote.pairing, Pairing::None) || self.remote.phones.is_none() {
            return;
        }
        let text = |input: &Entity<KarasTextInput>| input.read(cx).text().to_string();
        let relay = self.cfg.relay.clone();
        let account = text(&self.remote.account).trim().to_string();
        let password = text(&self.remote.password);
        let sign_in = (!account.is_empty()).then_some(SignIn { account, password });
        let name = match self.sessions.snapshot().host_name.as_str() {
            "" => "Karas".to_string(),
            name => name.to_string(),
        };
        self.remote.pairing = Pairing::Asking;
        self.remote.offers_jobs = false;
        self.remote.trouble = None;
        cx.notify();
        let make = cx
            .background_executor()
            .spawn(async move { Offer::make(&relay, &name, sign_in.as_ref()) });
        cx.spawn_in(window, async move |this, cx| {
            let made = make.await;
            let _ = this.update_in(cx, |app, window, cx| app.take_offer(made, window, cx));
        })
        .detach();
    }

    fn take_offer(&mut self, made: Result<Offer>, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.remote.pairing, Pairing::Asking) {
            // It was cancelled meanwhile.
            if let Ok(offer) = made {
                cx.background_executor().spawn(async move { offer.cancel() }).detach();
            }
            return;
        }
        self.remote.pairing = Pairing::None;
        self.remote.came_back = true;
        cx.notify();
        let made = made.and_then(|offer| Ok((QrImage::new(&offer.invite.code())?, offer)));
        let (image, offer) = match made {
            Ok(made) => made,
            Err(err) => return self.remote.tell(&err, self.lang),
        };
        self.remote.password.update(cx, |input, cx| input.clear(cx));
        let relay = offer.invite.server.clone();
        if self.cfg.relay != relay {
            self.mutate_config(window, cx, |cfg| cfg.relay = relay);
        }
        let offer = Arc::new(offer);
        self.remote.pairing = Pairing::Offered(Offered {
            offer: offer.clone(),
            image: Rc::new(image),
            scanned: false,
            confirming: false,
            cancelled: Arc::default(),
        });
        self.look_after(offer, window, cx);
    }

    /// Notices when the phone has scanned the code, and takes the code back when it runs out or
    /// nobody looks at it anymore.
    fn look_after(&mut self, offer: Arc<Offer>, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(Some(scanned)) = this.update(cx, |app, cx| app.check_offer(&offer, cx)) {
                if !scanned {
                    let asked = offer.clone();
                    let look = cx.background_executor().spawn(async move { asked.is_scanned() });
                    if look.await {
                        let _ = this.update_in(cx, |app, window, cx| {
                            app.ask_for_digits(&offer, window, cx);
                        });
                    }
                }
                cx.background_executor().timer(LOOK_EVERY).await;
            }
        })
        .detach();
    }

    /// Whether the phone has scanned it, or nothing if it is over.
    fn check_offer(&mut self, offer: &Arc<Offer>, cx: &mut Context<Self>) -> Option<bool> {
        let shown = self.shows_remote_page();
        let offered = self.remote.offered(offer)?;
        let scanned = offered.scanned;
        // From then on what the relay says decides.
        if offered.confirming {
            return Some(true);
        }
        let over = chrono::Utc::now().timestamp_millis() >= offer.invite.expires_at;
        if over {
            self.remote.tell(&EXPIRED.into(), self.lang);
        }
        if over || !shown {
            self.cancel_pairing(cx);
            return None;
        }
        Some(scanned)
    }

    fn ask_for_digits(&mut self, offer: &Arc<Offer>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(offered) = self.remote.offered(offer) else { return };
        offered.scanned = true;
        self.remote.digits.update(cx, |input, cx| input.clear(cx));
        window.focus(&self.remote.digits.focus_handle(cx), cx);
        cx.notify();
    }

    fn confirm_pairing(&mut self, cx: &mut Context<Self>) {
        let digits = digits_in(self.remote.digits.read(cx).text());
        let Pairing::Offered(offered) = &mut self.remote.pairing else { return };
        // The relay takes one try, so not before all are there.
        if !offered.scanned || offered.confirming || digits.len() != 8 {
            return;
        }
        offered.confirming = true;
        let (offer, cancelled) = (offered.offer.clone(), offered.cancelled.clone());
        cx.notify();
        let asked = offer.clone();
        let confirm =
            cx.background_executor().spawn(async move { asked.confirm(&digits, &cancelled) });
        cx.spawn(async move |this, cx| {
            let paired = confirm.await;
            let _ = this.update(cx, |app, cx| app.end_pairing(&offer, paired, cx));
        })
        .detach();
    }

    fn end_pairing(&mut self, offer: &Arc<Offer>, paired: Result<Binding>, cx: &mut Context<Self>) {
        let current = self.remote.offered(offer).is_some();
        if current {
            self.remote.pairing = Pairing::None;
            self.remote.came_back = true;
        }
        // Once the relay has paired them it is so, even if it was cancelled meanwhile.
        let added = paired.and_then(|binding| match &self.remote.phones {
            Some(phones) => {
                let powers: &[Power] = if self.remote.offers_jobs { &[Power::Jobs] } else { &[] };
                phones.add(binding, powers)
            }
            None => Ok(()),
        });
        if let Err(err) = added
            && current
        {
            self.remote.tell(&err, self.lang);
        }
        cx.notify();
    }

    fn cancel_pairing(&mut self, cx: &mut Context<Self>) {
        if let Pairing::Offered(offered) = std::mem::take(&mut self.remote.pairing) {
            offered.cancelled.store(true, Ordering::Relaxed);
            cx.background_executor().spawn(async move { offered.offer.cancel() }).detach();
        }
        cx.notify();
    }

    /// Removes what has this id, once that is asked for a second time.
    fn remove_paired(
        &mut self,
        id: String,
        cx: &mut Context<Self>,
        remove: impl FnOnce(&str) -> Result<()> + Send + 'static,
    ) {
        if self.remote.removing.as_ref() != Some(&id) {
            self.remote.removing = Some(id);
            return;
        }
        self.remote.removing = None;
        let removed = cx.background_executor().spawn(async move { remove(&id) });
        cx.spawn(async move |this, cx| {
            let removed = removed.await;
            let _ = this.update(cx, |app, cx| {
                if let Err(err) = removed {
                    app.remote.tell(&err, app.lang);
                }
                app.take_far_sessions(cx);
            });
        })
        .detach();
    }

    /// Adds the computer whose pairing code or ssh address was typed.
    fn add_computer(&mut self, cx: &mut Context<Self>) {
        let typed = self.remote.address.read(cx).text().trim().to_string();
        if typed.is_empty() || !matches!(self.remote.joining, Joining::None) {
            return;
        }
        self.remote.joining = Joining::Asking;
        self.remote.trouble = None;
        cx.notify();
        if !Invite::is_like(&typed) {
            return self.add_machine(typed, cx);
        }
        let name = match self.sessions.snapshot().host_name.as_str() {
            "" => "Karas".to_string(),
            name => name.to_string(),
        };
        let claimed = cx.background_executor().spawn(async move { Join::claim(&typed, &name) });
        cx.spawn(async move |this, cx| {
            let claimed = claimed.await;
            let _ = this.update(cx, |app, cx| app.show_digits(claimed, cx));
        })
        .detach();
    }

    fn show_digits(&mut self, claimed: Result<Join>, cx: &mut Context<Self>) {
        cx.notify();
        self.remote.joining = Joining::None;
        let join = match claimed {
            Ok(join) => Arc::new(join),
            Err(err) => return self.remote.tell(&err, self.lang),
        };
        self.remote.address.update(cx, |input, cx| input.clear(cx));
        self.remote.joining = Joining::Shown(Shown {
            digits: join.digits.clone(),
            expires_at: join.expires_at,
            join: join.clone(),
        });
        // Also counts down, and takes the code back once nobody looks at it anymore.
        cx.spawn(async move |this, cx| {
            while let Ok(true) = this.update(cx, |app, cx| app.is_joining(&join, cx)) {
                let asked = join.clone();
                let paired = match cx.background_executor().spawn(async move { asked.look() }).await {
                    Ok(Some(binding)) => Ok(binding),
                    Ok(None) => {
                        cx.background_executor().timer(LOOK_EVERY).await;
                        continue;
                    }
                    Err(err) => Err(err),
                };
                let _ = this.update(cx, |app, cx| app.end_joining(&join, paired, cx));
                return;
            }
        })
        .detach();
    }

    /// Whether these digits still wait to be entered.
    fn is_joining(&mut self, join: &Arc<Join>, cx: &mut Context<Self>) -> bool {
        cx.notify();
        let is_it = matches!(&self.remote.joining, Joining::Shown(shown) if Arc::ptr_eq(&shown.join, join));
        if is_it && !self.shows_remote_page() {
            self.cancel_joining(cx);
            return false;
        }
        is_it
    }

    fn end_joining(&mut self, join: &Arc<Join>, paired: Result<Binding>, cx: &mut Context<Self>) {
        let current = matches!(&self.remote.joining, Joining::Shown(shown) if Arc::ptr_eq(&shown.join, join));
        if current {
            self.remote.joining = Joining::None;
            self.remote.adding = false;
            self.remote.came_back = true;
        }
        // Once the relay has paired them it is so, even if it was cancelled meanwhile.
        let added = paired.and_then(|binding| match &self.remote.computers {
            Some(computers) => computers.add(binding),
            None => Ok(()),
        });
        if let Err(err) = added
            && current
        {
            self.remote.tell(&err, self.lang);
        }
        cx.notify();
    }

    fn cancel_joining(&mut self, cx: &mut Context<Self>) {
        if let Joining::Shown(shown) = std::mem::take(&mut self.remote.joining) {
            cx.background_executor().spawn(async move { shown.join.cancel() }).detach();
        }
        cx.notify();
    }

    fn add_machine(&mut self, target: String, cx: &mut Context<Self>) {
        let Some(client) = self.herdr.clone() else {
            self.remote.joining = Joining::None;
            self.remote.tell(&NO_CORE.into(), self.lang);
            return;
        };
        let asked = target.clone();
        let added = cx.background_executor().spawn(async move { client.add_machine(&asked, "") });
        cx.spawn(async move |this, cx| {
            let added = added.await;
            let _ = this.update(cx, |app, cx| {
                app.remote.joining = Joining::None;
                cx.notify();
                match added {
                    Ok(machine) => {
                        app.remote.adding = false;
                        app.remote.came_back = true;
                        app.remote.address.update(cx, |input, cx| input.clear(cx));
                        app.remote.machines.push(machine);
                    }
                    // It goes on where the user can answer.
                    Err(Refusal::NeedsTerminal(_)) => {
                        app.remote.address.update(cx, |input, cx| input.clear(cx));
                        app.ask_about_machine(MachineAsk::Add(target), cx);
                    }
                    Err(Refusal::Other(err)) => app.remote.tell(&err, app.lang),
                }
            });
        })
        .detach();
    }

    /// Opens a terminal in which ssh or herdr-core asks the user what it has to know.
    fn ask_about_machine(&mut self, ask: MachineAsk, cx: &mut Context<Self>) {
        let Some(client) = self.herdr.clone() else { return };
        let opened = cx.background_executor().spawn(async move {
            client.ask_in_terminal(match &ask {
                MachineAsk::Add(target) => Ask::Add { target, name: "" },
                MachineAsk::Login(name) => Ask::Login(name),
                MachineAsk::Update(name) => Ask::Update(name),
            })
        });
        cx.spawn(async move |this, cx| {
            let opened: Result<HerdrPane> = opened.await;
            let _ = this.update(cx, |app, cx| match opened {
                Ok(pane) => {
                    let id = pane.id.clone();
                    app.close_modal();
                    app.sessions.started(pane);
                    app.sessions_changed(cx);
                    app.select_pane(id, cx);
                }
                Err(err) if app.shows_remote_page() => {
                    app.remote.tell(&err, app.lang);
                    cx.notify();
                }
                Err(err) => {
                    let failed = tr(app.lang, "No terminal can be opened for it", "打不开用来操作的终端");
                    app.show_error(About::Other, failed, &err, cx);
                }
            });
        })
        .detach();
    }

    fn reconnect_machine(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(client) = self.herdr.clone() else { return };
        self.dialing.insert(name.clone());
        let asked = name.clone();
        let dialed = cx.background_executor().spawn(async move { client.reconnect_machine(&asked) });
        cx.spawn(async move |this, cx| {
            let dialed = dialed.await;
            let _ = this.update(cx, |app, cx| {
                app.dialing.remove(&name);
                // Why it still isn't there is said where it is listed.
                if let Err(err) = dialed {
                    log::info!("{name} can't be reached: {err:#}");
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows the sessions of the other computers as they are told now.
    pub(super) fn take_far_sessions(&mut self, cx: &mut Context<Self>) {
        let computers = self.remote.computers();
        let mut panes: Vec<_> = computers.iter().flat_map(Computer::panes).collect();
        Jobs::new(karas_config_dir()).mark_bosses(&mut panes);
        self.sessions.take_far(panes);
        self.sessions_changed(cx);
        cx.notify();
    }

    /// What the settings say about it at a glance.
    pub(super) fn remote_summary(&self) -> String {
        match (self.remote.list().len() + self.remote.computers().len(), self.lang) {
            (0, Lang::Zh) => "未配对".into(),
            (0, _) => "None paired".into(),
            (n, Lang::Zh) => format!("{n} 台设备"),
            (1, _) => "1 device".into(),
            (n, _) => format!("{n} devices"),
        }
    }
}

enum MachineAsk {
    Add(String),
    Login(String),
    Update(String),
}
