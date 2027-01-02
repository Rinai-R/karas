//! The settings page for remote control: the computers this one works with, the devices that work
//! with this one and what they may do, and the way to add either.

use std::rc::Rc;
use std::sync::Arc;

use anyhow::Result;
use gpui::{
    AnyElement, Bounds, CursorStyle, Div, FontWeight, SharedString, canvas, div, fill, point, prelude::*,
    px, size,
};
use karas_core::herdr::machines::Machine;
use karas_core::remote::computers::{Computer, Reach};
use karas_core::remote::dial::Unreached;
use karas_core::remote::link::State;
use karas_core::remote::phones::{Phone, Power};
use karas_core::system::i18n::{Lang, tr};
use karas_core::work::{Line, Why};
use qrcode::{Color, EcLevel, QrCode};

use crate::app::remote::{Joining, Offered, Pairing, Part, RemoteAct, digits_in};
use crate::settings::settings_modal::SettingsModalProps;
use crate::ui::components::svg_icon;
use crate::ui::copy_button::CopyButton;
use crate::ui::mark::Key;
use crate::ui::motion::{rotating_chevron, toggle_switch};
use crate::ui::sheet::{
    Dot, EDGE, Field, Ghost, INSET, alert, divider, dot, field_label, foot, ghost, icon_button, tag, tell_all,
};
use crate::ui::theme::KarasTheme;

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

/// How a computer is, in a few words, and what would get it back.
pub struct Standing {
    pub dot: Dot,
    pub text: String,
    pub fix: Option<(&'static str, RemoteAct)>,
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

pub fn computer_standing(computer: &Computer, lang: Lang) -> Standing {
    let way = |text: &str| format!("{text} · {}", sessions(computer.home.sessions.len(), lang));
    let (dot, text) = match computer.reach {
        Reach::Online { .. } if !computer.home.online => {
            (Dot::Asks, tr(lang, "herdr-core isn't running there", "对方 herdr-core 未运行").into())
        }
        Reach::Online { direct: true } => (Dot::On, way(tr(lang, "Direct", "直连"))),
        Reach::Online { direct: false } => (Dot::On, way(tr(lang, "Relay", "中继"))),
        Reach::Connecting => (Dot::Off, tr(lang, "Connecting…", "连接中…").into()),
        // Karas may not be open there, or the whole computer may be off. The relay can't tell.
        Reach::Offline { since_ms, why: Unreached::Away } => {
            (Dot::Off, format!("{} {}", tr(lang, "Offline", "对方离线"), since(since_ms, lang)))
        }
        Reach::Offline { since_ms, .. } => {
            (Dot::Off, format!("{} · {}", cut_off(since_ms, lang), tr(lang, "no relay", "中继不可用")))
        }
        Reach::Over { .. } => (Dot::Asks, tr(lang, "Pairing expired", "配对已失效").into()),
    };
    let fix = match computer.reach {
        Reach::Offline { .. } => Some((tr(lang, "Reconnect", "重连"), RemoteAct::CallNow(computer.id.clone()))),
        Reach::Over { .. } => Some((tr(lang, "Pair again", "重新配对"), RemoteAct::GoAdd)),
        Reach::Online { .. } | Reach::Connecting => None,
    };
    Standing { dot, text, fix }
}

pub fn machine_standing(machine: &Machine, count: usize, lang: Lang) -> Standing {
    let name = || machine.name.clone();
    let (dot, text, fix) = match &machine.line {
        Line::Connected => (Dot::On, sessions(count, lang), None),
        Line::Connecting => (Dot::Off, tr(lang, "Connecting…", "连接中…").into(), None),
        Line::Off(off) => match off.why {
            Why::NeedsLogin => (
                Dot::Asks,
                tr(lang, "Login required", "需要登录").into(),
                Some((tr(lang, "Log in", "登录"), RemoteAct::Login(name()))),
            ),
            Why::NeedsUpdate => (
                Dot::Asks,
                tr(lang, "Update required", "对方版本不符").into(),
                Some((tr(lang, "Update", "更新"), RemoteAct::Update(name()))),
            ),
            Why::Lost(_) => (
                Dot::Off,
                cut_off(off.since_ms, lang),
                Some((tr(lang, "Reconnect", "重连"), RemoteAct::Reconnect(name()))),
            ),
        },
    };
    let ends = machine.ends_at_logout.is_some() && machine.line == Line::Connected;
    let note = if ends { tr(lang, " · stops at logout", " · 登出后停止") } else { "" };
    Standing { dot, text: format!("{text}{note}"), fix }
}

/// What a device may do is said where it is listed.
fn device_standing(phone: &Phone, lang: Lang) -> Standing {
    let (dot, text) = match phone.state {
        State::Connected => (Dot::On, tr(lang, "Connected", "已连接")),
        State::Connecting | State::Reachable => (Dot::Off, tr(lang, "Not connected", "未连接")),
        State::Over(_) => (Dot::Asks, tr(lang, "Pairing expired", "配对已失效")),
    };
    let may = if phone.may(Power::Jobs) { tr(lang, "Sessions, jobs", "会话、派活") } else { tr(lang, "Sessions", "会话") };
    Standing { dot, text: format!("{text} · {may}"), fix: None }
}

fn hint(th: KarasTheme, text: impl Into<SharedString>) -> Div {
    div().text_size(px(11.5)).text_color(th.muted_fg).child(text.into())
}

fn act(p: &SettingsModalProps<'_>, act: RemoteAct) -> Option<Arc<dyn Fn() + 'static>> {
    let on_remote = p.cb.on_remote.clone();
    Some(Arc::new(move || on_remote(act.clone())))
}

/// The room a row takes: the names of computers and of devices begin at the same place.
fn row(icon: &'static str, name: String, is_ssh: bool, standing: &Standing, th: KarasTheme) -> Div {
    let color = if standing.dot == Dot::Asks { th.warning } else { th.muted_fg };
    div()
        .w_full()
        .min_h(px(48.0))
        .py(px(7.0))
        .pl(px(8.0))
        .pr(px(4.0))
        .rounded(px(8.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(dot(standing.dot, 7.0, th))
        .child(svg_icon(icon, 15.0, th.muted_fg))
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
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(th.fg)
                                .child(name),
                        )
                        .when(is_ssh, |d| d.child(tag("SSH", 1.0, th))),
                )
                .child(hint(th, standing.text.clone()).text_color(color).truncate()),
        )
}

/// What removes something, and once that is asked for, whether it is meant. `hides` keeps it out of
/// sight until the pointer is on its row.
fn remove(p: &SettingsModalProps<'_>, id: &str, does: RemoteAct, hides: bool) -> Vec<AnyElement> {
    let (th, lang) = (p.theme, p.lang);
    let key = format!("remote-remove-{id}");
    if p.remote.removing.as_deref() != Some(id) {
        let button = ghost(key, None, tr(lang, "Remove", "移除"), Ghost::Removes, th, act(p, does));
        let button = button.when(hides, |d| d.opacity(0.0).group_hover(ROW, |s| s.opacity(1.0)));
        return vec![button.into_any_element()];
    }
    vec![
        ghost(key, None, tr(lang, "Remove it", "确认移除"), Ghost::Sure, th, act(p, does)).into_any_element(),
        ghost("remote-keep", None, tr(lang, "Cancel", "取消"), Ghost::Quiet, th, act(p, RemoteAct::Keep))
            .into_any_element(),
    ]
}

/// What a row and the buttons in it are for one another.
const ROW: &str = "remote-row";

struct Listed {
    id: String,
    name: String,
    is_ssh: bool,
    standing: Standing,
    remove: RemoteAct,
}

fn computer_row(p: &SettingsModalProps<'_>, of: Listed) -> Div {
    let (th, lang) = (p.theme, p.lang);
    let is_asked = p.remote.removing.as_deref() == Some(of.id.as_str());
    let is_called = p.dialing.contains(&of.id);
    let fix = of.standing.fix.as_ref().filter(|_| !is_asked).map(|(label, does)| {
        let calls = matches!(does, RemoteAct::CallNow(_) | RemoteAct::Reconnect(_));
        let kind = if calls { Ghost::Plain } else { Ghost::Accent };
        let (label, does) = match calls && is_called {
            true => (tr(lang, "Reconnecting…", "重连中…"), None),
            false => (*label, act(p, does.clone())),
        };
        ghost(format!("remote-fix-{}", of.id), None, label, kind, th, does).into_any_element()
    });
    row("icons/monitor.svg", of.name, of.is_ssh, &of.standing, th)
        .group(ROW)
        .hover(move |s| s.bg(th.hover))
        .when(is_asked, |d| d.bg(th.hover))
        .child(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(2.0))
                .children(remove(p, &of.id, of.remove, true))
                .children(fix),
        )
}

fn computer_rows(p: &SettingsModalProps<'_>) -> Vec<Div> {
    let (lang, state) = (p.lang, p.remote);
    let paired = state.computers().into_iter().map(|computer| Listed {
        name: if computer.name.is_empty() { "Mac".into() } else { computer.name.clone() },
        is_ssh: false,
        standing: computer_standing(&computer, lang),
        remove: RemoteAct::RemoveComputer(computer.id.clone()),
        id: computer.id,
    });
    let by_ssh = state.machines.iter().map(|machine| {
        let name = &machine.name;
        let there = |address: &&&str| address.split_once('/').is_some_and(|(at, _)| at == name);
        Listed {
            id: name.clone(),
            name: name.clone(),
            is_ssh: true,
            standing: machine_standing(machine, p.addresses.iter().filter(there).count(), lang),
            remove: RemoteAct::RemoveMachine(name.clone()),
        }
    });
    paired.chain(by_ssh).map(|of| computer_row(p, of)).collect()
}

/// Something a device may do. Without a switch every paired one may.
fn power(th: KarasTheme, name: &'static str, note: Option<&'static str>, end: AnyElement) -> Div {
    div()
        .min_h(px(34.0))
        .flex()
        .items_center()
        .gap(px(12.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_baseline()
                .gap(px(6.0))
                .child(div().text_size(px(13.0)).text_color(th.fg).child(name))
                .children(note.map(|note| hint(th, note))),
        )
        .child(end)
}

/// What a device may do, and for a computer the switch for what it may do beside that.
fn powers(p: &SettingsModalProps<'_>, jobs: Option<(bool, Option<&'static str>, RemoteAct)>) -> Div {
    let (th, lang) = (p.theme, p.lang);
    let always = hint(th, tr(lang, "Always on", "始终开启")).into_any_element();
    let jobs = jobs.map(|(on, note, does)| {
        let on_remote = p.cb.on_remote.clone();
        let switch = toggle_switch("remote-jobs", on, th, Arc::new(move || on_remote(does.clone())));
        power(th, tr(lang, "Jobs", "派活"), note, switch)
    });
    div().flex().flex_col().child(power(th, tr(lang, "Sessions", "会话"), None, always)).children(jobs)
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
    let chevron = rotating_chevron(SharedString::from(format!("remote-chevron-{}", phone.id)), open, 14.0, th.muted_fg);
    let head = row(icon, name, false, &device_standing(phone, lang), th)
        .key(format!("remote-device-{}", phone.id))
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.bg(th.hover))
        .on_click(move |_, _, _| on_remote(RemoteAct::Open(id.clone())))
        .child(div().flex_shrink_0().pr(px(8.0)).child(chevron));
    let more = p.exits.devices.get(&phone.id).map(|exit| {
        exit.reveal(SharedString::from(format!("remote-powers-{}", phone.id)), |()| {
            let jobs = phone.computer.then(|| {
                let on = phone.may(Power::Jobs);
                (on, None, RemoteAct::AllowJobs(phone.id.clone(), !on))
            });
            let remove = remove(p, &phone.id, RemoteAct::Remove(phone.id.clone()), false);
            div()
                // Below the name, and as far to the right as what is above it says something.
                .pl(px(8.0 + 7.0 + 10.0 + 15.0 + 10.0))
                .pr(px(12.0))
                .pt(px(2.0))
                .pb(px(8.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(powers(p, jobs))
                .child(foot(remove))
                .into_any_element()
        })
    });
    div().flex().flex_col().child(head).children(more)
}

/// A list under its name, with the way to add to it beside that.
fn section(
    p: &SettingsModalProps<'_>,
    label: &'static str,
    (id, add, does): (&'static str, &'static str, RemoteAct),
    nothing: &'static str,
    rows: Vec<Div>,
) -> Div {
    let th = p.theme;
    let is_empty = rows.is_empty();
    div()
        .pt(px(4.0))
        .pb(px(8.0))
        .child(
            div()
                .pt(px(6.0))
                .pb(px(4.0))
                .pl(px(EDGE))
                .pr(px(12.0))
                .flex()
                .items_center()
                .justify_between()
                .child(field_label(label, th))
                .child(ghost(id, Some("icons/plus.svg"), add, Ghost::Plain, th, act(p, does))),
        )
        .child(
            div()
                .px(px(INSET))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .children(rows)
                .when(is_empty, |d| d.child(hint(th, nothing).px(px(8.0)).py(px(8.0)).text_size(px(12.0)))),
        )
}

/// With nothing paired yet: the two ways to begin.
fn first_steps(p: &SettingsModalProps<'_>) -> Div {
    let (th, lang) = (p.theme, p.lang);
    let step = |id: &'static str, icon: &'static str, name: &'static str, note: &'static str, does: RemoteAct| {
        let on_remote = p.cb.on_remote.clone();
        div()
            .key(id)
            .min_h(px(48.0))
            .px(px(8.0))
            .py(px(7.0))
            .rounded(px(8.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(th.hover))
            .on_click(move |_, _, _| on_remote(does.clone()))
            .child(svg_icon(icon, 15.0, th.muted_fg))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(th.fg).child(name))
                    .child(hint(th, note)),
            )
            .child(svg_icon("icons/chevron-right.svg", 14.0, th.muted_fg))
    };
    let add = step(
        "remote-go-add",
        "icons/monitor.svg",
        tr(lang, "Add a computer", "添加电脑"),
        tr(lang, "Pairing code or ssh address", "配对码或 SSH 地址"),
        RemoteAct::GoAdd,
    );
    let allow = p.remote.blocked.is_none().then(|| {
        step(
            "remote-offer",
            "icons/smartphone.svg",
            tr(lang, "Allow control of this Mac", "允许控制本机"),
            tr(lang, "Scan on a phone, paste on a Mac", "手机扫码，Mac 粘贴配对码"),
            RemoteAct::Offer,
        )
    });
    div()
        .pt(px(4.0))
        .pb(px(8.0))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(hint(th, tr(lang, "No devices yet", "暂无远程设备")).text_size(px(12.0)).px(px(EDGE)).pt(px(4.0)))
        .child(div().px(px(INSET)).flex().flex_col().gap(px(2.0)).child(add).children(allow))
}

/// Which relay it is, or the fields to change that in its place.
fn relay(p: &SettingsModalProps<'_>) -> Div {
    let (th, lang, state) = (p.theme, p.lang, p.remote);
    let host = p.cfg.relay.split_once("://").map_or(p.cfg.relay.as_str(), |(_, host)| host).to_string();
    let now = div()
        .min_h(px(38.0))
        .py(px(4.0))
        .pl(px(EDGE))
        .pr(px(12.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(div().text_size(px(12.0)).text_color(th.muted_fg).child(tr(lang, "Relay", "中继")))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(12.0))
                .font_family(th.fonts.mono)
                .text_color(th.fg_secondary)
                .child(host),
        )
        .when(state.relay_saved, |d| {
            d.child(hint(th, tr(lang, "Saved", "已保存")).text_color(th.success).flex_shrink_0())
        })
        .child(div().flex_1())
        .child(ghost(
            "remote-change-relay",
            None,
            tr(lang, "Change", "更改"),
            Ghost::Quiet,
            th,
            act(p, RemoteAct::ShowRelay),
        ));
    let field = |label, field: Field| {
        div().flex_1().min_w_0().flex().flex_col().gap(px(6.0)).child(field_label(label, th)).child(field)
    };
    let form = p.exits.relay.reveal("remote-relay-form", |()| {
        div()
            .px(px(EDGE))
            .pt(px(6.0))
            .pb(px(8.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(field(tr(lang, "Relay", "中继地址"), Field::new("remote-relay", &state.relay, th)))
            .child(
                div()
                    .flex()
                    .gap(px(10.0))
                    .child(field(
                        tr(lang, "Account (optional)", "账号（可选）"),
                        Field::new("remote-account", &state.account, th),
                    ))
                    .child(field(
                        tr(lang, "Password (not saved)", "密码（不保存）"),
                        Field::new("remote-password", &state.password, th),
                    )),
            )
            .child(foot([
                ghost("remote-relay-cancel", None, tr(lang, "Cancel", "取消"), Ghost::Quiet, th, act(p, RemoteAct::ShowRelay))
                    .into_any_element(),
                ghost("remote-relay-save", None, tr(lang, "Save", "保存"), Ghost::Accent, th, act(p, RemoteAct::SaveRelay))
                    .into_any_element(),
            ]))
            .into_any_element()
    });
    div().pt(px(4.0)).pb(px(8.0)).when(!state.relay_open, |d| d.child(now)).child(form)
}

fn trouble(p: &SettingsModalProps<'_>, closes: bool) -> Option<AnyElement> {
    let why = p.remote.trouble.as_ref()?;
    let on_remote = p.cb.on_remote.clone();
    let close = closes.then(|| {
        let close = Arc::new(move || on_remote(RemoteAct::Dismiss));
        icon_button("remote-trouble-close", "icons/x.svg", 24.0, p.theme, close).into_any_element()
    });
    let line = alert("remote-trouble", why.text.clone(), p.theme.danger, close);
    Some(tell_all(line, why, p.theme).into_any_element())
}

fn lists(p: &SettingsModalProps<'_>) -> Div {
    let (th, lang, state) = (p.theme, p.lang, p.remote);
    let (computers, devices) = (computer_rows(p), state.list());
    let apart = || divider(th).mx(px(EDGE)).mt(px(4.0)).mb(px(6.0));
    let page = div().flex().flex_col();
    let page = if computers.is_empty() && devices.is_empty() {
        page.child(first_steps(p))
    } else {
        let add = ("remote-go-add", tr(lang, "Add a computer", "添加电脑"), RemoteAct::GoAdd);
        let allow = ("remote-offer", tr(lang, "Allow control of this Mac", "允许控制本机"), RemoteAct::Offer);
        let rows = devices.iter().map(|phone| device_row(p, phone)).collect();
        page.child(section(p, tr(lang, "Can control", "可控制"), add, tr(lang, "No computers", "暂无电脑"), computers))
            .child(apart())
            .when(state.blocked.is_none(), |page| {
                let nothing = tr(lang, "No paired devices", "暂无已配对设备");
                page.child(section(p, tr(lang, "Can control this Mac", "可控制本机"), allow, nothing, rows))
            })
    };
    let blocked = state.blocked.as_ref().map(|why| {
        tell_all(alert("remote-blocked", why.text.clone(), th.danger, []), why, th)
    });
    page.children(blocked.map(|line| div().px(px(EDGE)).child(line)))
        .child(apart())
        .child(relay(p))
        .children(trouble(p, true).map(|line| div().pl(px(EDGE)).pr(px(12.0)).pb(px(4.0)).child(line)))
}

fn part() -> Div {
    div().px(px(EDGE)).pt(px(6.0)).pb(px(EDGE)).flex().flex_col().gap(px(14.0))
}

fn cancel(p: &SettingsModalProps<'_>) -> AnyElement {
    let label = tr(p.lang, "Cancel", "取消");
    ghost("remote-cancel", None, label, Ghost::Quiet, p.theme, act(p, RemoteAct::Back)).into_any_element()
}

fn add(p: &SettingsModalProps<'_>) -> Div {
    let (th, lang, state) = (p.theme, p.lang, p.remote);
    let busy = matches!(state.joining, Joining::Asking);
    let label = if busy { tr(lang, "Connecting…", "连接中…") } else { tr(lang, "Connect", "连接") };
    let does = act(p, RemoteAct::Add).filter(|_| !busy && p.has_remote_address);
    let field = div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(field_label(tr(lang, "Pairing code or ssh address", "配对码或 SSH 地址"), th))
        .child(Field::new("remote-address", &state.address, th));
    part()
        .child(field)
        .children(trouble(p, true))
        .child(foot([cancel(p), ghost("remote-add", None, label, Ghost::Accent, th, does).into_any_element()]))
}

/// The digits to enter at the other computer.
fn digits(p: &SettingsModalProps<'_>, digits: &str, expires_at: i64) -> Div {
    let (th, lang) = (p.theme, p.lang);
    let left = ((expires_at - chrono::Utc::now().timestamp_millis()) / 1000).max(0);
    let (first, second) = digits.split_at(digits.len() / 2);
    let on_copy = p.cb.on_remote.clone();
    let (below, color) = match p.remote.digits_copied {
        true => (tr(lang, "Copied", "已复制").to_string(), th.success),
        false => (format!("{} {}:{:02}", tr(lang, "Time left", "剩余"), left / 60, left % 60), th.muted_fg),
    };
    let stage = div()
        .pt(px(EDGE))
        .pb(px(10.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.0))
        .child(hint(th, tr(lang, "Enter on the other computer", "在对方电脑输入")).text_size(px(12.0)))
        .child(
            div()
                .key("remote-shown-digits")
                .px(px(14.0))
                .py(px(6.0))
                .rounded(px(8.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .on_click(move |_, _, _| on_copy(RemoteAct::CopyDigits))
                .font_family(th.fonts.mono)
                .text_size(px(30.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(th.fg)
                .child(format!("{first} {second}")),
        )
        .child(hint(th, below).font_family(th.fonts.mono).text_color(color));
    part().child(stage).child(foot([cancel(p)]))
}

fn code(p: &SettingsModalProps<'_>, offered: Option<&Offered>) -> Div {
    let (th, lang, state) = (p.theme, p.lang, p.remote);
    let plate = match offered {
        Some(offered) => div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.0))
            .child(qr_code(offered.image.clone()))
            .child(CopyButton::new("remote-copy-code", offered.code(), th, lang).ghost(tr(lang, "Copy code", "复制配对码"))),
        None => div().size(px(190.0)).flex().items_center().justify_center().child(hint(th, tr(lang, "Asking…", "请求中…"))),
    };
    let jobs = (state.offers_jobs, Some(tr(lang, "Mac only", "仅 Mac")), RemoteAct::OfferJobs);
    let words = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.fg)
                .child(tr(lang, "Scan on a phone, paste on a Mac", "手机扫码，Mac 粘贴配对码")),
        )
        .child(hint(th, tr(lang, "Your own devices only", "仅限本人设备")).text_color(th.warning))
        .child(powers(p, Some(jobs)).mt(px(4.0)));
    part()
        .child(div().flex().gap(px(18.0)).child(plate.flex_shrink_0()).child(words))
        .child(foot([cancel(p)]))
}

/// Where the digits that the other device shows are entered.
fn enter(p: &SettingsModalProps<'_>, offered: &Offered) -> Div {
    let (th, lang, state) = (p.theme, p.lang, p.remote);
    let label = if offered.confirming { tr(lang, "Pairing…", "配对中…") } else { tr(lang, "Pair", "配对") };
    let does = act(p, RemoteAct::Confirm).filter(|_| !offered.confirming && digits_in(p.remote_digits).len() == 8);
    let field = div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(field_label(tr(lang, "Digits shown on the other device", "对方显示的 8 位数字"), th))
        .child(Field::new("remote-digits", &state.digits, th).height(44.0).middle(126.0));
    part()
        .child(field)
        .child(foot([cancel(p), ghost("remote-confirm", None, label, Ghost::Accent, th, does).into_any_element()]))
}

pub fn render_remote_page(p: &SettingsModalProps<'_>) -> Div {
    let state = p.remote;
    match (state.part(), &state.joining, &state.pairing) {
        (Part::Digits, Joining::Shown(shown), _) => digits(p, &shown.digits, shown.expires_at),
        (Part::Add, ..) => add(p),
        (Part::Enter, _, Pairing::Offered(offered)) => enter(p, offered),
        (Part::Code, _, Pairing::Offered(offered)) => code(p, Some(offered)),
        (Part::Code, ..) => code(p, None),
        _ => lists(p),
    }
}
