//! The settings page for remote control: the computers this one works with, the devices that work
//! with this one and what they may do, and the way to add either.

use std::rc::Rc;
use std::sync::Arc;

use anyhow::Result;
use gpui::{
    AnyElement, Bounds, CursorStyle, Div, FontWeight, Hsla, SharedString, canvas, div, fill, point,
    prelude::*, px, size,
};
use karas_core::herdr::machines::Machine;
use karas_core::remote::computers::{Computer, Reach};
use karas_core::remote::dial::Unreached;
use karas_core::remote::link::State;
use karas_core::remote::phones::{Phone, Power};
use karas_core::system::i18n::{Lang, tr};
use karas_core::work::{Line, Why};
use qrcode::{Color, EcLevel, QrCode};

use crate::app::remote::{Joining, Offered, Pairing, RemoteAct, digits_in};
use crate::settings::settings_modal::{
    SettingsModalProps, group_title, page_container, pill_btn, row_sep, settings_group,
};
use crate::ui::components::svg_icon;
use crate::ui::copy_button::CopyButton;
use crate::ui::dialog::{action_button, form_footer, input_field, labelled};
use crate::ui::mark::Key;
use crate::ui::motion::toggle_switch;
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
        .key("remote-qr")
        .flex_shrink_0()
        .p(px(MARGIN))
        .rounded(px(10.0))
        .bg(gpui::white())
        .child(modules.size(side))
}

/// How a computer or device is, in a few words, and the color of its icon.
struct Standing {
    color: Hsla,
    text: String,
}

fn hint(th: KarasTheme, text: impl Into<SharedString>) -> Div {
    div().text_size(px(11.5)).text_color(th.muted_fg).child(text.into())
}

fn sessions(count: usize, lang: Lang) -> String {
    match (lang, count) {
        (Lang::Zh, n) => format!("{n} 个会话"),
        (_, 1) => "1 session".into(),
        (_, n) => format!("{n} sessions"),
    }
}

/// `3 minutes`, of something that began then.
fn since(since_ms: i64, lang: Lang) -> String {
    let minutes = (chrono::Utc::now().timestamp_millis() - since_ms).max(0) / 60_000;
    let (count, unit) = match minutes {
        0..60 => (minutes.max(1), ("min", "分钟")),
        60..1440 => (minutes / 60, ("h", "小时")),
        _ => (minutes / 1440, ("d", "天")),
    };
    format!("{count} {}", tr(lang, unit.0, unit.1))
}

fn cut_off(since_ms: i64, lang: Lang) -> String {
    format!("{} {}", tr(lang, "Disconnected", "已断开"), since(since_ms, lang))
}

fn computer_standing(computer: &Computer, th: KarasTheme, lang: Lang) -> Standing {
    let way = |text: &str| format!("{text} · {}", sessions(computer.home.sessions.len(), lang));
    let (color, text) = match computer.reach {
        Reach::Online { .. } if !computer.home.online => {
            (th.warning, tr(lang, "No sessions available", "会话不可用").into())
        }
        Reach::Online { direct: true } => (th.success, way(tr(lang, "Direct", "直连"))),
        Reach::Online { direct: false } => (th.success, way(tr(lang, "Relay", "中继"))),
        Reach::Connecting => (th.muted_fg, tr(lang, "Connecting…", "连接中…").into()),
        // Karas may not be open there, or the whole computer may be off. The relay can't tell.
        Reach::Offline { since_ms, why: Unreached::Away } => {
            (th.muted_fg, format!("{} {}", tr(lang, "Offline", "对方离线"), since(since_ms, lang)))
        }
        Reach::Offline { since_ms, .. } => {
            (th.muted_fg, format!("{} · {}", cut_off(since_ms, lang), tr(lang, "no relay", "中继不可用")))
        }
        Reach::Over { .. } => (th.danger, tr(lang, "Pairing expired", "配对已失效").into()),
    };
    Standing { color, text }
}

fn machine_standing(machine: &Machine, count: usize, th: KarasTheme, lang: Lang) -> Standing {
    let (color, text) = match &machine.line {
        Line::Connected => (th.success, sessions(count, lang)),
        Line::Connecting => (th.muted_fg, tr(lang, "Connecting…", "连接中…").into()),
        Line::Off(off) => match off.why {
            Why::NeedsLogin => (th.warning, tr(lang, "Login required", "需要登录").into()),
            Why::NeedsUpdate => (th.warning, tr(lang, "Update required", "对方版本不符").into()),
            Why::Lost(_) => (th.muted_fg, cut_off(off.since_ms, lang)),
        },
    };
    let ends = machine.ends_at_logout.is_some() && machine.line == Line::Connected;
    let note = if ends { tr(lang, " · stops at logout", " · 登出后停止") } else { "" };
    Standing { color, text: format!("SSH · {text}{note}") }
}

fn device_standing(phone: &Phone, th: KarasTheme, lang: Lang) -> Standing {
    let (color, text) = match phone.state {
        State::Connected => (th.success, tr(lang, "Connected", "已连接")),
        State::Connecting | State::Reachable => (th.muted_fg, tr(lang, "Not connected", "未连接")),
        State::Over(_) => (th.danger, tr(lang, "Pairing expired", "配对已失效")),
    };
    let may = if phone.may(Power::Jobs) { tr(lang, "Sessions, jobs", "会话、派活") } else { tr(lang, "Sessions", "会话") };
    Standing { color, text: format!("{text} · {may}") }
}

fn row(
    icon: &'static str,
    name: impl Into<SharedString>,
    standing: Standing,
    th: KarasTheme,
    ends: impl IntoIterator<Item = AnyElement>,
) -> Div {
    div()
        .w_full()
        .min_h(px(50.0))
        .py(px(8.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(svg_icon(icon, 16.0, standing.color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().truncate().text_size(px(13.0)).text_color(th.fg).child(name.into()))
                .child(hint(th, standing.text).truncate()),
        )
        .children(ends)
}

/// A button that does it when it is pressed again.
fn remove_button(p: &SettingsModalProps<'_>, id: &str, act: RemoteAct) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    let sure = p.remote.removing.as_deref() == Some(id);
    let label = if sure { tr(lang, "Confirm", "确认移除") } else { tr(lang, "Remove", "移除") };
    let on_remote = p.cb.on_remote.clone();
    pill_btn(format!("remote-remove-{id}"), th, label, false, Arc::new(move || on_remote(act.clone())))
        // Under the mouse the text takes the usual color, the border doesn't.
        .when(sure, |d| d.text_color(th.danger).border_color(th.danger))
        .into_any_element()
}

fn pill(p: &SettingsModalProps<'_>, id: impl Into<SharedString>, label: &'static str, act: RemoteAct) -> AnyElement {
    let on_remote = p.cb.on_remote.clone();
    pill_btn(id, p.theme, label, false, Arc::new(move || on_remote(act.clone()))).into_any_element()
}

fn computer_rows(p: &SettingsModalProps<'_>) -> Vec<Div> {
    let (th, lang, state) = (p.theme, p.lang, p.remote);
    let own = state.computers().into_iter().map(|computer| {
        let name = if computer.name.is_empty() { "Mac".into() } else { computer.name.clone() };
        let standing = computer_standing(&computer, th, lang);
        let remove = remove_button(p, &computer.id, RemoteAct::RemoveComputer(computer.id.clone()));
        row("icons/monitor.svg", name, standing, th, [remove])
    });
    let over_ssh = state.machines.iter().map(|machine| {
        let name = &machine.name;
        let there = |address: &str| address.split_once('/').is_some_and(|(at, _)| at == name);
        let count = p.addresses.iter().filter(|address| there(address)).count();
        let ask = machine.off().and_then(|off| match off.why {
            Why::NeedsLogin => Some((tr(lang, "Log in", "登录"), RemoteAct::Login(name.clone()))),
            Why::NeedsUpdate => Some((tr(lang, "Update", "更新"), RemoteAct::Update(name.clone()))),
            Why::Lost(_) => Some((tr(lang, "Reconnect", "重连"), RemoteAct::Reconnect(name.clone()))),
        });
        let ask = ask.map(|(label, act)| pill(p, format!("remote-fix-{name}"), label, act));
        let remove = remove_button(p, name, RemoteAct::RemoveMachine(name.clone()));
        let standing = machine_standing(machine, count, th, lang);
        row("icons/terminal.svg", name.clone(), standing, th, ask.into_iter().chain([remove]))
    });
    own.chain(over_ssh).collect()
}

/// Something a device may do. Without a switch every paired one may.
fn power(
    th: KarasTheme,
    name: &'static str,
    note: Option<&'static str>,
    what: &'static str,
    switch: Option<AnyElement>,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(1.0))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(6.0))
                        .child(div().text_size(px(12.5)).text_color(th.fg).child(name))
                        .children(note.map(|note| hint(th, note))),
                )
                .child(hint(th, what)),
        )
        .children(switch)
}

fn powers(p: &SettingsModalProps<'_>, jobs: Option<(bool, Option<&'static str>, RemoteAct)>) -> [Option<Div>; 2] {
    let (th, lang) = (p.theme, p.lang);
    let sessions = power(
        th,
        tr(lang, "Sessions", "会话"),
        None,
        tr(lang, "View, send, start", "查看、发送、新建"),
        None,
    );
    let jobs = jobs.map(|(on, note, act)| {
        let on_remote = p.cb.on_remote.clone();
        let switch = toggle_switch("remote-jobs", on, th, Arc::new(move || on_remote(act.clone())));
        let what = tr(lang, "Run commands, transfer code", "运行命令、收发代码");
        power(th, tr(lang, "Jobs", "派活"), note, what, Some(switch))
    });
    [Some(sessions), jobs]
}

fn device_row(p: &SettingsModalProps<'_>, phone: &Phone) -> Div {
    let (th, lang) = (p.theme, p.lang);
    let (icon, unnamed) = match phone.computer {
        true => ("icons/monitor.svg", tr(lang, "New computer", "新电脑")),
        false => ("icons/smartphone.svg", tr(lang, "New phone", "新手机")),
    };
    let name = if phone.name.is_empty() { unnamed.to_string() } else { phone.name.clone() };
    let open = p.remote.opened.as_ref() == Some(&phone.id);
    let (on_remote, id) = (p.cb.on_remote.clone(), phone.id.clone());
    let chevron = if open { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" };
    let head = row(icon, name, device_standing(phone, th, lang), th, [
        svg_icon(chevron, 14.0, th.muted_fg).into_any_element(),
    ])
    .key(format!("remote-device-{}", phone.id))
    .cursor(CursorStyle::PointingHand)
    .hover(move |s| s.bg(with_alpha(th.muted, 0.5)))
    .on_click(move |_, _, _| on_remote(RemoteAct::Open(id.clone())));
    let jobs = phone.computer.then(|| {
        let on = phone.may(Power::Jobs);
        (on, None, RemoteAct::AllowJobs(phone.id.clone(), !on))
    });
    div().flex().flex_col().child(head).when(open, |d| {
        d.child(
            div()
                .pl(px(38.0))
                .pr(px(12.0))
                .pb(px(12.0))
                .pt(px(2.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .children(powers(p, jobs).into_iter().flatten())
                .child(div().flex().justify_end().child(remove_button(
                    p,
                    &phone.id,
                    RemoteAct::Remove(phone.id.clone()),
                ))),
        )
    })
}

fn list(th: KarasTheme, rows: impl IntoIterator<Item = Div>) -> Div {
    let mut list = settings_group(th);
    for (at, row) in rows.into_iter().enumerate() {
        list = list.when(at > 0, |list| list.child(row_sep(th))).child(row);
    }
    list
}

fn title_line(th: KarasTheme, text: &'static str) -> Div {
    div().text_size(px(13.0)).text_color(th.fg).child(text)
}

fn add_form(p: &SettingsModalProps<'_>) -> Div {
    let (th, lang, state) = (p.theme, p.lang, p.remote);
    let busy = matches!(state.joining, Joining::Asking);
    let action = if busy { tr(lang, "Connecting…", "连接中…") } else { tr(lang, "Add", "添加") };
    let on_remote = p.cb.on_remote.clone();
    div()
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(title_line(th, tr(lang, "Add a computer", "添加电脑")))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().flex_1().min_w_0().child(input_field("remote-address", &state.address, th)))
                .child(action_button("remote-add", action, !busy && p.has_remote_address, th, move |_, _, _| {
                    on_remote(RemoteAct::Add);
                })),
        )
}

fn offer_form(p: &SettingsModalProps<'_>) -> Div {
    let (th, lang, state) = (p.theme, p.lang, p.remote);
    let asking = matches!(state.pairing, Pairing::Asking);
    let action = if asking { tr(lang, "Asking…", "请求中…") } else { tr(lang, "Show code", "显示配对码") };
    let (on_offer, on_relay) = (p.cb.on_remote.clone(), p.cb.on_remote.clone());
    let relay = &p.cfg.relay;
    let relay = relay.split_once("://").map_or(relay.as_str(), |(_, host)| host).to_string();
    let half = |label, id, input| labelled(label, th, input_field(id, input, th)).flex_1().min_w_0();
    div()
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(title_line(th, tr(lang, "Allow control of this Mac", "允许控制本机")))
                        .child(
                            div()
                                .flex()
                                .gap(px(8.0))
                                .child(hint(th, format!("{} {relay}", tr(lang, "Relay", "中继"))).truncate())
                                .child(
                                    hint(th, tr(lang, "Change", "更改"))
                                        .key("remote-change-relay")
                                        .flex_shrink_0()
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.text_color(th.fg))
                                        .on_click(move |_, _, _| on_relay(RemoteAct::ShowRelay)),
                                ),
                        ),
                )
                .child(action_button("remote-offer", action, !asking, th, move |_, _, _| {
                    on_offer(RemoteAct::Offer);
                })),
        )
        .when(state.relay_open, |d| {
            d.child(labelled(
                tr(lang, "Relay", "中继地址"),
                th,
                input_field("remote-relay", &state.relay, th),
            ))
            .child(
                div()
                    .flex()
                    .gap(px(10.0))
                    .child(half(tr(lang, "Account (optional)", "账号（可选）"), "remote-account", &state.account))
                    .child(half(tr(lang, "Password (not saved)", "密码（不保存）"), "remote-password", &state.password)),
            )
        })
}

fn code_to_take(p: &SettingsModalProps<'_>, offered: &Offered) -> Div {
    let (th, lang) = (p.theme, p.lang);
    div()
        .p(px(16.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(12.0))
        .child(qr_code(offered.image.clone()))
        .child(title_line(th, tr(lang, "Scan on a phone, paste on a Mac", "手机扫码，Mac 粘贴配对码")))
        .child(
            div()
                .flex()
                .gap(px(8.0))
                .child(
                    CopyButton::new("remote-copy-code", offered.code(), th, lang)
                        .pill(tr(lang, "Copy code", "复制配对码")),
                )
                .child(pill(p, "remote-cancel", tr(lang, "Cancel", "取消"), RemoteAct::Cancel)),
        )
}

fn digits_form(p: &SettingsModalProps<'_>, offered: &Offered) -> Div {
    let (th, lang, state) = (p.theme, p.lang, p.remote);
    let (cancel, confirm) = (p.cb.on_remote.clone(), p.cb.on_remote.clone());
    let action = if offered.confirming { tr(lang, "Pairing…", "配对中…") } else { tr(lang, "Pair", "配对") };
    div()
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(labelled(
            tr(lang, "Digits shown on the other device", "输入对方显示的数字"),
            th,
            input_field("remote-digits", &state.digits, th),
        ))
        .child(form_footer(
            ("remote-cancel", "remote-confirm"),
            None,
            action,
            !offered.confirming && digits_in(p.remote_digits).len() == 8,
            th,
            lang,
            Arc::new(move || cancel(RemoteAct::Cancel)),
            move |_, _, _| confirm(RemoteAct::Confirm),
        ))
}

/// The digits to enter at the other computer.
fn digits_to_enter(p: &SettingsModalProps<'_>, digits: &str, expires_at: i64) -> Div {
    let (th, lang) = (p.theme, p.lang);
    let left = ((expires_at - chrono::Utc::now().timestamp_millis()) / 1000).max(0);
    let (first, second) = digits.split_at(digits.len() / 2);
    div()
        .p(px(16.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.0))
        .child(hint(th, tr(lang, "Enter on the other computer", "在对方电脑输入")))
        .child(
            div()
                .key("remote-shown-digits")
                .font_family(th.fonts.mono)
                .text_size(px(30.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(th.fg)
                .child(format!("{first} {second}")),
        )
        .child(hint(th, format!("{} {}:{:02}", tr(lang, "Time left", "剩余"), left / 60, left % 60)))
        .child(pill(p, "remote-cancel", tr(lang, "Cancel", "取消"), RemoteAct::CancelAdd))
}

pub fn render_remote_page(p: &SettingsModalProps<'_>) -> Div {
    let (th, lang, state) = (p.theme, p.lang, p.remote);
    let trouble = |text: &String| {
        div()
            .key("remote-trouble")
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
    let allow = group_title(th, tr(lang, "Allow control of this Mac", "允许控制本机"));
    if let Joining::Shown(join) = &state.joining {
        return page
            .child(group_title(th, tr(lang, "Add a computer", "添加电脑")))
            .child(settings_group(th).child(digits_to_enter(p, &join.digits, join.expires_at)));
    }
    match &state.pairing {
        Pairing::Offered(offered) if offered.scanned => {
            return page.child(allow).child(settings_group(th).child(digits_form(p, offered)));
        }
        Pairing::Offered(offered) => {
            let jobs = (state.offers_jobs, Some(tr(lang, "Mac only", "仅 Mac")), RemoteAct::OfferJobs);
            return page
                .child(allow)
                .child(settings_group(th).child(code_to_take(p, offered)))
                .child(group_title(th, tr(lang, "Permissions", "权限")))
                .child(
                    settings_group(th).child(
                        div()
                            .p(px(12.0))
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .children(powers(p, Some(jobs)).into_iter().flatten())
                            .child(
                                hint(th, tr(lang, "Only pair your own devices", "仅与自己的设备配对"))
                                    .text_color(th.warning),
                            ),
                    ),
                );
        }
        Pairing::None | Pairing::Asking => {}
    }

    let (computers, devices) = (computer_rows(p), state.list());
    page.when(!computers.is_empty(), |page| {
        page.child(group_title(th, tr(lang, "Can control", "可控制"))).child(list(th, computers))
    })
    .when(!devices.is_empty(), |page| {
        let rows = devices.iter().map(|phone| device_row(p, phone));
        page.child(group_title(th, tr(lang, "Can control this Mac", "可控制本机"))).child(list(th, rows))
    })
    .child(list(th, [
        Some(add_form(p)),
        state.blocked.is_none().then(|| offer_form(p)),
    ].into_iter().flatten()))
    .children(state.blocked.as_ref().map(trouble))
    .children(state.trouble.as_ref().map(trouble))
}
