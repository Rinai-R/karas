//! The settings page with the paired phones, and the way to pair another.

use std::rc::Rc;
use std::sync::Arc;

use anyhow::Result;
use gpui::{
    Bounds, Div, FontWeight, SharedString, canvas, div, fill, point, prelude::*, px, size,
};
use karas_core::remote::link::State;
use karas_core::remote::phones::Phone;
use karas_core::system::i18n::{Lang, tr};
use qrcode::{Color, EcLevel, QrCode};

use crate::app::phones::{Offered, Pairing, PhoneAct, PhonesState, digits_in};
use crate::settings::settings_modal::{
    SettingsModalProps, group_title, page_container, pill_btn, row_sep, settings_group,
};
use crate::ui::components::svg_icon;
use crate::ui::copy_button::CopyButton;
use crate::ui::dialog::{action_button, form_footer, input_field, labelled};
use crate::ui::mark::Key;
use crate::ui::theme::{KarasTheme, with_alpha};

/// A QR code, as the runs of dark modules in its rows.
pub struct QrImage {
    width: usize,
    /// Row, first column and length.
    runs: Vec<(usize, usize, usize)>,
}

impl QrImage {
    pub fn new(text: &str) -> Result<Self> {
        // It is read off a screen, where nothing is smudged. Fewer modules can be larger.
        let code = QrCode::with_error_correction_level(text, EcLevel::L)?;
        let (width, colors) = (code.width(), code.to_colors());
        let mut runs = Vec::new();
        for (row, modules) in colors.chunks(width).enumerate() {
            let mut at = 0;
            for run in modules.chunk_by(|a, b| a == b) {
                if run[0] == Color::Dark {
                    runs.push((row, at, run.len()));
                }
                at += run.len();
            }
        }
        Ok(Self { width, runs })
    }
}

fn qr_code(image: Rc<QrImage>) -> impl IntoElement {
    // Whole pixels, so that the edges are sharp, and the margin readers ask for.
    const MODULE: f32 = 3.0;
    const MARGIN: f32 = 4.0 * MODULE;
    let side = px(image.width as f32 * MODULE);
    let modules = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            for &(row, column, length) in &image.runs {
                let at = point(px(column as f32 * MODULE), px(row as f32 * MODULE));
                let run = size(px(length as f32 * MODULE), px(MODULE));
                window.paint_quad(fill(Bounds::new(bounds.origin + at, run), gpui::black()));
            }
        },
    );
    div()
        .key("phone-qr")
        .flex_shrink_0()
        .p(px(MARGIN))
        .rounded(px(10.0))
        .bg(gpui::white())
        .child(modules.size(side))
}

fn state_text(phone: &Phone, lang: Lang) -> &'static str {
    match phone.state {
        State::Connected if phone.direct => {
            tr(lang, "Connected over this network", "已通过同一网络直连")
        }
        State::Connecting => tr(lang, "Connecting to the relay…", "正在连接中继…"),
        State::Reachable => tr(lang, "Not connected right now", "当前未连接"),
        State::Connected => tr(lang, "Connected", "已连接"),
        State::Over(_) => tr(lang, "Pairing ended, pair it again", "配对已失效，请重新配对"),
    }
}

fn hint(th: KarasTheme, text: impl Into<SharedString>) -> Div {
    div().text_size(px(11.5)).text_color(th.muted_fg).child(text.into())
}

fn phone_row(p: &SettingsModalProps<'_>, phone: &Phone) -> Div {
    let (th, lang) = (p.theme, p.lang);
    let color = match phone.state {
        State::Connected => th.success,
        State::Over(_) => th.danger,
        State::Connecting | State::Reachable => th.muted_fg,
    };
    let name = match phone.name.as_str() {
        "" => tr(lang, "New phone", "新手机").to_string(),
        name => name.to_string(),
    };
    let relay = phone.relay.split_once("://").map_or(phone.relay.as_str(), |(_, host)| host);
    let sure = p.phones.removing.as_ref() == Some(&phone.id);
    let label = if sure {
        tr(lang, "Really remove?", "确认移除？")
    } else {
        tr(lang, "Remove", "移除")
    };
    let (act, id) = (p.cb.on_phones.clone(), phone.id.clone());
    div()
        .w_full()
        .min_h(px(50.0))
        .py(px(8.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(svg_icon("icons/smartphone.svg", 16.0, color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().truncate().text_size(px(13.0)).text_color(th.fg).child(name))
                .child(
                    hint(th, format!("{} · {relay}", state_text(phone, lang))).truncate(),
                ),
        )
        .child(
            pill_btn(
                format!("phone-remove-{}", phone.id),
                th,
                label,
                false,
                Arc::new(move || act(PhoneAct::Remove(id.clone()))),
            )
            // Under the mouse the text takes the usual color, the border doesn't.
            .when(sure, |d| d.text_color(th.danger).border_color(th.danger)),
        )
}

fn pairing_form(p: &SettingsModalProps<'_>, state: &PhonesState) -> Div {
    let (th, lang) = (p.theme, p.lang);
    let asking = matches!(state.pairing, Pairing::Asking);
    let act = p.cb.on_phones.clone();
    let action = if asking {
        tr(lang, "Asking the relay…", "正在请求中继…")
    } else {
        tr(lang, "Show QR code", "显示二维码")
    };
    div()
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(labelled(
            tr(lang, "Relay", "中继地址"),
            th,
            input_field("phone-relay", &state.relay, th),
        ))
        .child(
            div()
                .flex()
                .gap(px(10.0))
                .child(
                    labelled(
                        tr(lang, "Account", "账号"),
                        th,
                        input_field("phone-account", &state.account, th),
                    )
                    .flex_1()
                    .min_w_0(),
                )
                .child(
                    labelled(
                        tr(lang, "Password", "密码"),
                        th,
                        input_field("phone-password", &state.password, th),
                    )
                    .flex_1()
                    .min_w_0(),
                ),
        )
        .child(hint(
            th,
            tr(
                lang,
                "Leave the account empty if the relay has none. The password is used once and not kept.",
                "中继没有账号就留空。密码只用这一次，不会保存。",
            ),
        ))
        .child(div().flex().justify_end().child(action_button(
            "phone-pair",
            action,
            !asking,
            th,
            move |_, _, _| act(PhoneAct::Pair),
        )))
}

fn code_to_scan(p: &SettingsModalProps<'_>, offered: &Offered) -> Div {
    let (th, lang) = (p.theme, p.lang);
    let on = |act: fn() -> PhoneAct| {
        let on_phones = p.cb.on_phones.clone();
        Arc::new(move || on_phones(act())) as Arc<dyn Fn()>
    };
    div()
        .p(px(16.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(12.0))
        .child(qr_code(offered.image.clone()))
        .child(div().text_size(px(13.0)).text_color(th.fg).child(tr(
            lang,
            "Scan this with Karas on your phone",
            "用手机上的 Karas 扫这个二维码",
        )))
        .child(
            div()
                .flex()
                .gap(px(8.0))
                .child(
                    CopyButton::new("phone-copy-code", offered.code(), th, lang)
                        .pill(tr(lang, "Copy code", "复制配对码")),
                )
                .child(pill_btn(
                    "phone-cancel",
                    th,
                    tr(lang, "Cancel", "取消"),
                    false,
                    on(|| PhoneAct::Cancel),
                )),
        )
}

fn digits_form(p: &SettingsModalProps<'_>, state: &PhonesState, offered: &Offered, typed: &str) -> Div {
    let (th, lang) = (p.theme, p.lang);
    let (cancel, confirm) = (p.cb.on_phones.clone(), p.cb.on_phones.clone());
    let action = if offered.confirming {
        tr(lang, "Pairing…", "正在配对…")
    } else {
        tr(lang, "Pair", "配对")
    };
    div()
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(labelled(
            tr(lang, "Enter the eight digits the phone shows", "输入手机上显示的八位数字"),
            th,
            input_field("phone-digits", &state.digits, th),
        ))
        .child(hint(
            th,
            tr(
                lang,
                "They make sure that it is your phone that scanned the code. A wrong number takes a new code.",
                "用来确认扫码的就是你的手机。输错需要重新扫码。",
            ),
        ))
        .child(form_footer(
            ("phone-cancel", "phone-confirm"),
            None,
            action,
            !offered.confirming && digits_in(typed).len() == 8,
            th,
            lang,
            Arc::new(move || cancel(PhoneAct::Cancel)),
            move |_, _, _| confirm(PhoneAct::Confirm),
        ))
}

pub fn render_phones_page(p: &SettingsModalProps<'_>) -> Div {
    let (th, lang, state) = (p.theme, p.lang, p.phones);
    let trouble = |text: &String| {
        div()
            .key("phone-trouble")
            .px(px(10.0))
            .py(px(8.0))
            .rounded(px(8.0))
            .bg(with_alpha(th.danger, 0.14))
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(th.danger)
            .child(text.clone())
    };
    let page = page_container();
    if let Some(why) = &state.blocked {
        return page.child(trouble(why));
    }

    let phones = state.list();
    let page = page.when(!phones.is_empty(), |page| {
        let mut list = settings_group(th);
        for (at, phone) in phones.iter().enumerate() {
            list = list.when(at > 0, |list| list.child(row_sep(th))).child(phone_row(p, phone));
        }
        page.child(group_title(th, tr(lang, "Paired", "已配对"))).child(list)
    });
    let pairing = match &state.pairing {
        Pairing::None | Pairing::Asking => pairing_form(p, state),
        Pairing::Offered(offered) if offered.scanned => digits_form(p, state, offered, p.phone_digits),
        Pairing::Offered(offered) => code_to_scan(p, offered),
    };
    page.child(group_title(th, tr(lang, "Pair a phone", "配对手机")))
        .child(settings_group(th).child(pairing))
        .children(state.trouble.as_ref().map(trouble))
        .child(hint(
            th,
            tr(
                lang,
                "A paired phone can do in your sessions what you can do here, while Karas is open. The relay passes messages on and can't read them.",
                "Karas 打开时，配对的手机可以像在这里一样操作你的会话。中继只负责转发，看不到内容。",
            ),
        ).px(px(4.0)))
}
