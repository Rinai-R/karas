//! Phones that work with this computer's sessions: pairing one in the settings, and keeping the
//! paired ones able to connect while Karas runs.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::Result;
use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{ClipboardItem, Context, Entity, Focusable, Window, prelude::*};
use karas_core::i18n::Lang;
use karas_core::remote::desk::{Desk, phones_dir};
use karas_core::remote::pairing::{Binding, EXPIRED, Offer, SignIn, explain};
use karas_core::remote::phones::{Phone, Phones};

use super::{ActiveModal, KarasApp};
use crate::components::{InputEvent, KarasTextInput};
use crate::phones_page::QrImage;
use crate::settings_modal::SettingsPage;
use crate::theme::KarasTheme;

const LOOK_EVERY: Duration = Duration::from_secs(1);

/// What can be done on the page.
pub enum PhoneAct {
    Pair,
    CopyCode,
    Confirm,
    Cancel,
    /// Asks first, and does it when it comes again for the same phone.
    Remove(String),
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

pub struct PhonesState {
    phones: Option<Phones>,
    /// Why no phone can connect.
    pub blocked: Option<String>,
    pub pairing: Pairing,
    pub trouble: Option<String>,
    /// The phone that was asked to be removed, until that is confirmed.
    pub removing: Option<String>,
    pub relay: Entity<KarasTextInput>,
    pub account: Entity<KarasTextInput>,
    pub password: Entity<KarasTextInput>,
    pub digits: Entity<KarasTextInput>,
}

impl PhonesState {
    pub fn new(theme: &KarasTheme, window: &mut Window, cx: &mut Context<KarasApp>) -> Self {
        let mut input = |placeholder: &'static str| {
            cx.new(|cx| {
                let mut input = KarasTextInput::new(cx, placeholder, false, true);
                input.apply_theme(theme);
                input
            })
        };
        let relay = input("https://relay.example.com");
        let [account, password, digits] = [input(""), input(""), input("0000 0000")];
        password.update(cx, |input, _| input.secret = true);
        digits.update(cx, |input, _| {
            input.monospace = true;
            input.font_size = 20.0;
        });

        let form = [&relay, &account, &password];
        for (at, input) in form.into_iter().enumerate() {
            let next = form[(at + 1) % form.len()].clone();
            cx.subscribe_in(input, window, move |app, _, event, window, cx| match event {
                InputEvent::Submitted(_) => app.start_pairing(window, cx),
                InputEvent::TabComplete => window.focus(&next.focus_handle(cx), cx),
                _ => cx.notify(),
            })
            .detach();
        }
        cx.subscribe(&digits, |app, _, event, cx| match event {
            InputEvent::Submitted(_) => app.confirm_pairing(cx),
            _ => cx.notify(),
        })
        .detach();

        Self {
            phones: None,
            blocked: None,
            pairing: Pairing::None,
            trouble: None,
            removing: None,
            relay,
            account,
            password,
            digits,
        }
    }

    pub fn inputs(&self) -> [&Entity<KarasTextInput>; 4] {
        [&self.relay, &self.account, &self.password, &self.digits]
    }

    pub fn list(&self) -> Vec<Phone> {
        self.phones.as_ref().map(Phones::list).unwrap_or_default()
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
    /// Lets the phones paired before connect, if there are any.
    pub(super) fn reach_paired_phones(&mut self, cx: &mut Context<Self>) {
        if std::fs::read_dir(phones_dir()).is_ok_and(|mut dir| dir.next().is_some()) {
            self.open_phones(cx);
        }
    }

    fn open_phones(&mut self, cx: &mut Context<Self>) {
        if self.phones.phones.is_some() {
            return;
        }
        let (tell, mut told) = mpsc::unbounded();
        let opened = Desk::open(self.transcripts.clone(), self.outbox.clone()).and_then(|desk| {
            Phones::open(phones_dir(), Arc::new(desk), move || {
                // Nobody listens once the window is gone.
                let _ = tell.unbounded_send(());
            })
        });
        match opened {
            Ok(phones) => {
                self.phones.phones = Some(phones);
                self.phones.blocked = None;
            }
            Err(err) => {
                log::warn!("no phone can connect: {err:#}");
                self.phones.blocked = Some(explain(&err, self.lang));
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

    pub(super) fn show_phones_page(&mut self, cx: &mut Context<Self>) {
        self.open_phones(cx);
        self.phones.trouble = None;
        self.phones.removing = None;
        let relay = self.cfg.relay.clone();
        self.phones.relay.update(cx, |input, cx| input.set_text(relay, cx));
    }

    fn shows_phones_page(&self) -> bool {
        self.active_modal == ActiveModal::Settings && self.settings_page == SettingsPage::Phones
    }

    /// Whether what is typed goes to a field that is gone from the page, as after pairing.
    pub(super) fn is_in_hidden_phone_field(&self, window: &Window, cx: &Context<Self>) -> bool {
        let state = &self.phones;
        let (form, digits) = match &state.pairing {
            Pairing::None | Pairing::Asking => (state.blocked.is_none(), false),
            Pairing::Offered(offered) => (false, offered.scanned),
        };
        let shown = self.shows_phones_page();
        state.inputs().into_iter().any(|input| {
            let there = shown && if *input == state.digits { digits } else { form };
            !there && input.read(cx).focus_handle(cx).is_focused(window)
        })
    }

    pub(super) fn act_on_phones(
        &mut self,
        act: PhoneAct,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match act {
            PhoneAct::Pair => self.start_pairing(window, cx),
            PhoneAct::CopyCode => {
                if let Pairing::Offered(offered) = &self.phones.pairing {
                    cx.write_to_clipboard(ClipboardItem::new_string(offered.offer.invite.code()));
                }
            }
            PhoneAct::Confirm => self.confirm_pairing(cx),
            PhoneAct::Cancel => self.cancel_pairing(cx),
            PhoneAct::Remove(id) => self.remove_phone(id, cx),
        }
    }

    fn start_pairing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.phones.pairing, Pairing::None) || self.phones.phones.is_none() {
            return;
        }
        let text = |input: &Entity<KarasTextInput>| input.read(cx).text().to_string();
        let relay = text(&self.phones.relay);
        let account = text(&self.phones.account).trim().to_string();
        let password = text(&self.phones.password);
        let sign_in = (!account.is_empty()).then_some(SignIn { account, password });
        let name = match self.sessions.snapshot().host_name.as_str() {
            "" => "Karas".to_string(),
            name => name.to_string(),
        };
        self.phones.pairing = Pairing::Asking;
        self.phones.trouble = None;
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
        self.phones.pairing = Pairing::None;
        cx.notify();
        let made = made.and_then(|offer| Ok((QrImage::new(&offer.invite.code())?, offer)));
        let (image, offer) = match made {
            Ok(made) => made,
            Err(err) => return self.phones.trouble = Some(explain(&err, self.lang)),
        };
        self.phones.password.update(cx, |input, cx| input.clear(cx));
        let relay = offer.invite.server.clone();
        if self.cfg.relay != relay {
            self.mutate_config(window, cx, |cfg| cfg.relay = relay);
        }
        let offer = Arc::new(offer);
        self.phones.pairing = Pairing::Offered(Offered {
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
        let shown = self.shows_phones_page();
        let offered = self.phones.offered(offer)?;
        let scanned = offered.scanned;
        // From then on what the relay says decides.
        if offered.confirming {
            return Some(true);
        }
        let over = chrono::Utc::now().timestamp_millis() >= offer.invite.expires_at;
        if over {
            self.phones.trouble = Some(explain(&EXPIRED.into(), self.lang));
        }
        if over || !shown {
            self.cancel_pairing(cx);
            return None;
        }
        Some(scanned)
    }

    fn ask_for_digits(&mut self, offer: &Arc<Offer>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(offered) = self.phones.offered(offer) else { return };
        offered.scanned = true;
        self.phones.digits.update(cx, |input, cx| input.clear(cx));
        window.focus(&self.phones.digits.focus_handle(cx), cx);
        cx.notify();
    }

    fn confirm_pairing(&mut self, cx: &mut Context<Self>) {
        let digits = digits_in(self.phones.digits.read(cx).text());
        let Pairing::Offered(offered) = &mut self.phones.pairing else { return };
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
        let current = self.phones.offered(offer).is_some();
        if current {
            self.phones.pairing = Pairing::None;
        }
        // Once the relay has paired them it is so, even if it was cancelled meanwhile.
        let added = paired.and_then(|binding| match &self.phones.phones {
            Some(phones) => phones.add(binding),
            None => Ok(()),
        });
        if let Err(err) = added
            && current
        {
            self.phones.trouble = Some(explain(&err, self.lang));
        }
        cx.notify();
    }

    fn cancel_pairing(&mut self, cx: &mut Context<Self>) {
        if let Pairing::Offered(offered) = std::mem::take(&mut self.phones.pairing) {
            offered.cancelled.store(true, Ordering::Relaxed);
            cx.background_executor().spawn(async move { offered.offer.cancel() }).detach();
        }
        cx.notify();
    }

    fn remove_phone(&mut self, id: String, cx: &mut Context<Self>) {
        cx.notify();
        if self.phones.removing.as_ref() != Some(&id) {
            self.phones.removing = Some(id);
            return;
        }
        self.phones.removing = None;
        let Some(phones) = self.phones.phones.clone() else { return };
        let remove = cx.background_executor().spawn(async move { phones.remove(&id) });
        cx.spawn(async move |this, cx| {
            if let Err(err) = remove.await {
                let _ = this.update(cx, |app, cx| {
                    app.phones.trouble = Some(explain(&err, app.lang));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// What the settings say about the phones at a glance.
    pub(super) fn phones_summary(&self) -> String {
        match (self.phones.list().len(), self.lang) {
            (0, Lang::Zh) => "未配对".into(),
            (0, _) => "None paired".into(),
            (n, Lang::Zh) => format!("已配对 {n} 台"),
            (n, _) => format!("{n} paired"),
        }
    }
}
