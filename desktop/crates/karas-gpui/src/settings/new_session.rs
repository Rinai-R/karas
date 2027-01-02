//! The new session dialog: on which computer, in which folder, and what to start.

use std::path::Path;
use std::sync::Arc;

use gpui::{
    AnimationExt, AnyElement, App, CursorStyle, Div, FontWeight, SharedString, SpringAnimation, Window, canvas, div,
    prelude::*, px,
};
use karas_core::cli::topic_cli::agent_name;
use karas_core::system::i18n::{Lang, tr};
use karas_core::system::reason::Reason;

use crate::app::exits::Exits;
use crate::app::launch::{AgentRow, Choice, NewAct, NewSession, Place};
use crate::ui::avatar::render_agent_mark;
use crate::ui::chips::{Mouse, Picked, chip, ground, name, names, place, row};
use crate::ui::components::{agent_mark, svg_icon};
use crate::ui::glide::ListOrigin;
use crate::ui::mark::Key;
use crate::ui::motion::{TAB_SPRING, modal_backdrop_fade, modal_card_glide, turning_chevron};
use crate::ui::sheet::{
    EDGE, Field, Ghost, INSET, alert, card, dim, divider, dot, faint, ghost, icon_button, on_card, tag, tell_all, title,
};
use crate::ui::theme::KarasTheme;

const ROW_H: f32 = 36.0;
const ROW_GAP: f32 = 1.0;
/// The room above and below the line before the terminal.
const LINE_ROOM: f32 = 5.0;

pub struct NewSessionProps<'a> {
    pub state: &'a NewSession,
    /// This computer and the others. With one there is nothing to choose.
    pub choices: Vec<Choice>,
    pub folders: Vec<String>,
    pub agents: Vec<AgentRow>,
    /// The one that Enter starts, and the one that was started last.
    pub agent: String,
    pub last: &'a str,
    /// The computer is being called.
    pub is_dialing: bool,
    pub exits: &'a Exits,
    pub height: f32,
    pub clear: bool,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub on_act: Arc<dyn Fn(NewAct) + 'static>,
}

impl NewSessionProps<'_> {
    fn act(&self, act: NewAct) -> Arc<dyn Fn() + 'static> {
        let on_act = self.on_act.clone();
        Arc::new(move || on_act(act.clone()))
    }
}

/// The names of the computers, as those of the workspaces in the sidebar.
#[derive(IntoElement)]
struct Places {
    choices: Vec<Choice>,
    picked: Place,
    at: Picked,
    on_act: Arc<dyn Fn(NewAct) + 'static>,
    th: KarasTheme,
}

impl RenderOnce for Places {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let th = self.th;
        let mouse = window.use_keyed_state("new-on-mouse", cx, |_, _| Mouse::default());
        let origin = ListOrigin::default();
        let id_of = |place: &Place| SharedString::from(format!("new-on-{}", place.id()));
        let chips: Vec<_> = self
            .choices
            .iter()
            .map(|choice| {
                let (id, is_picked) = (id_of(&choice.place), choice.place == self.picked);
                let is_over = mouse.read(cx).over.as_ref() == Some(&id);
                let here = is_picked.then(|| place(&origin, &self.at));
                let (at, on_act) = (choice.place.clone(), self.on_act.clone());
                let Choice { name: called, dot: how, is_ssh, .. } = choice.clone();
                chip(id, (is_picked, is_over && !is_picked), &mouse, th, cx, move |scale, color| {
                    row(scale)
                        .children(how.map(|how| dot(how, 7.0 * scale, th)))
                        .child(name(called.clone(), scale, color))
                        .when(is_ssh, |d| d.child(tag("SSH", scale, th)))
                })
                .children(here)
                .on_click(move |_, _, _| on_act(NewAct::Place(at.clone())))
            })
            .collect();
        let is_down = mouse.read(cx).down == Some(id_of(&self.picked));
        let behind = ground("new-on-ground", &self.at, is_down, th);
        let probe = canvas(move |bounds, _, _| origin.set(bounds.origin), |_, _, _, _| {});
        names().child(probe.absolute().top_0().left_0().size_full()).children(behind).children(chips)
    }
}

/// What a folder is called, and where it is.
fn parts(folder: &str) -> (String, String) {
    let path = Path::new(folder);
    let Some(leaf) = path.file_name() else { return (folder.to_string(), String::new()) };
    let parent = path.parent().map(|parent| parent.to_string_lossy().into_owned()).unwrap_or_default();
    let parent = if parent.is_empty() || parent.ends_with('/') { parent } else { format!("{parent}/") };
    (leaf.to_string_lossy().into_owned(), parent)
}

/// A folder by its name, with as much of where it is as there is room for.
fn folder_line(folder: &str, th: KarasTheme) -> Div {
    let (leaf, parent) = parts(folder);
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_baseline()
        .gap(px(7.0))
        .child(
            div()
                .flex_shrink_0()
                .max_w(px(210.0))
                .truncate()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.fg)
                .child(leaf),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis_start()
                .text_size(px(11.5))
                .font_family(th.fonts.mono)
                .text_color(th.muted_fg)
                .child(parent),
        )
}

fn folder_bar(p: &NewSessionProps<'_>) -> Div {
    let (th, open) = (p.theme, p.state.folders_open);
    let toggle = p.act(NewAct::Folders);
    div().px(px(INSET)).pt(px(6.0)).pb(px(2.0)).child(
        div()
            .key("new-ws")
            .h(px(ROW_H))
            .px(px(8.0))
            .rounded(px(8.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(th.hover))
            .on_click(move |_, _, _| toggle())
            .child(svg_icon("icons/folder.svg", 14.0, th.muted_fg))
            .child(folder_line(&p.state.folder, th))
            .child(turning_chevron("new-ws-chevron", open, 13.0, th.muted_fg)),
    )
}

fn folder_list(p: &NewSessionProps<'_>) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    let rows = p.folders.iter().enumerate().map(|(at, folder)| {
        let (is_at, is_it) = (at == p.state.folder_at, *folder == p.state.folder);
        let (on_act, pick) = (p.on_act.clone(), p.act(NewAct::Folder(at)));
        div()
            .key(SharedString::from(format!("new-folder-{at}")))
            .h(px(34.0))
            .flex_shrink_0()
            .px(px(8.0))
            .rounded(px(8.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .cursor(CursorStyle::PointingHand)
            .when(is_at, |d| d.bg(th.selected))
            .on_mouse_move(move |_, _, _| {
                if !is_at {
                    on_act(NewAct::PointFolder(at));
                }
            })
            .on_click(move |_, _, _| pick())
            .child(folder_line(folder, th))
            .when(is_it, |d| d.child(svg_icon("icons/check.svg", 13.0, th.primary)))
    });
    let other = if p.state.typing {
        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(div().flex_1().min_w_0().child(Field::new("new-path", &p.state.path, th).height(30.0)))
            .child(ghost("new-path-ok", None, tr(lang, "OK", "确定"), Ghost::Accent, th, Some(p.act(NewAct::TakePath))))
            .child(ghost("new-path-no", None, tr(lang, "Cancel", "取消"), Ghost::Quiet, th, Some(p.act(NewAct::LeavePath))))
    } else {
        // Only the folders of this computer can be looked through.
        let (label, act) = match p.state.place {
            Place::Here => (tr(lang, "Choose another folder…", "选择其他文件夹…"), NewAct::Browse),
            _ => (tr(lang, "Type a path…", "输入目录路径…"), NewAct::TypePath),
        };
        div().flex().child(ghost("new-other", Some("icons/folder.svg"), label, Ghost::Plain, th, Some(p.act(act))))
    };
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(INSET))
                .pt(px(4.0))
                .pb(px(8.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .id("new-folders-scroll")
                        // Seven and a half, which tells that there are more.
                        .max_h(px(268.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .children(rows),
                )
                .child(other),
        )
        .child(divider(th))
        .into_any_element()
}

fn agent_rows(p: &NewSessionProps<'_>) -> Div {
    let (th, lang, state) = (p.theme, p.lang, p.state);
    let top = |at: usize| {
        let line = if p.agents[at].agent == "shell" && at > 0 { 1.0 + 2.0 * LINE_ROOM + ROW_GAP } else { 0.0 };
        4.0 + at as f32 * (ROW_H + ROW_GAP) + line
    };
    let picked = p.agents.iter().position(|row| row.agent == p.agent && row.installed);
    // At any time only one thing is picked: while the folders are open it is one of them.
    let glide = picked.filter(|_| !state.folders_open).map(|at| {
        div()
            .absolute()
            .left(px(INSET))
            .right(px(INSET))
            .h(px(ROW_H))
            .rounded(px(8.0))
            .bg(th.selected)
            .with_spring("new-ag-glide", SpringAnimation::new(TAB_SPRING).to(top(at)).with_epsilon(0.25), |el, y| {
                el.top(px(y))
            })
    });
    let mut list = div()
        .relative()
        .px(px(INSET))
        .pt(px(4.0))
        .pb(px(8.0))
        .flex()
        .flex_col()
        .gap(px(ROW_GAP))
        .when(state.missing, |d| d.opacity(0.55))
        .children(glide);
    for (at, AgentRow { agent, installed }) in p.agents.iter().enumerate() {
        let (is_shell, installed) = (agent == "shell", *installed);
        let starts = state.starting && *agent == p.agent;
        if is_shell && at > 0 {
            list = list.child(divider(th).mx(px(8.0)).my(px(LINE_ROOM)));
        }
        let quiet = |text: &'static str, color| div().text_size(px(11.5)).text_color(color).child(text);
        let end = if starts {
            quiet(tr(lang, "Starting…", "启动中…"), th.primary).font_weight(FontWeight::MEDIUM)
        } else if !installed {
            quiet(tr(lang, "Not installed", "未安装"), faint(th))
        } else if agent == p.last {
            quiet(tr(lang, "Last", "上次"), th.muted_fg)
        } else {
            let key = if at < 9 { (at + 1).to_string() } else { String::new() };
            div().text_size(px(11.5)).font_family(th.fonts.mono).text_color(th.muted_fg).child(key)
        };
        let called = if is_shell { tr(lang, "Terminal", "终端").to_string() } else { agent_name(agent) };
        let is_picked = Some(at) == picked;
        let (on_act, pointed, start) = (p.on_act.clone(), agent.clone(), p.act(NewAct::Start(agent.clone())));
        let mark = match installed {
            true => render_agent_mark(agent, true, 16.0, th),
            false => agent_mark(agent, 16.0, false, faint(th)),
        };
        list = list.child(
            div()
                .key(SharedString::from(format!("new-ag-{agent}")))
                .h(px(ROW_H))
                .px(px(8.0))
                .rounded(px(8.0))
                .flex()
                .items_center()
                .gap(px(10.0))
                .when(state.starting && !starts, |d| d.opacity(0.45))
                .when(installed && !state.starting && !state.missing, |d| {
                    d.cursor(CursorStyle::PointingHand)
                        // Only a moving pointer picks a row, not one that happens to rest where it opens.
                        .on_mouse_move(move |_, _, _| {
                            if !is_picked {
                                on_act(NewAct::Point(pointed.clone()));
                            }
                        })
                        .on_click(move |_, _, _| start())
                })
                .child(div().w(px(17.0)).flex().justify_center().flex_shrink_0().child(mark))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.0))
                        .when(installed, |d| d.font_weight(FontWeight::MEDIUM))
                        .text_color(if installed { th.fg } else { faint(th) })
                        .child(called),
                )
                .child(end.flex_shrink_0()),
        );
    }
    list
}

/// The folder isn't there.
fn missing(p: &NewSessionProps<'_>) -> Div {
    let (th, lang) = (p.theme, p.lang);
    let on = p.choices.iter().find(|choice| choice.place == p.state.place).map(|choice| choice.name.clone());
    let on = on.unwrap_or_default();
    let text = match lang {
        Lang::Zh => format!("{on}无此目录", on = if on.is_ascii() { format!("{on} ") } else { on }),
        Lang::En => format!("No such folder on {on}"),
    };
    let instead = p.folders.iter().find(|folder| **folder != p.state.folder).map(|folder| {
        let label = format!("{} {}", tr(lang, "Use", "用"), parts(folder).0);
        ghost("new-instead", None, label, Ghost::Accent, th, Some(p.act(NewAct::Instead))).into_any_element()
    });
    let pick = ghost("new-pick", None, tr(lang, "Choose", "选目录"), Ghost::Quiet, th, Some(p.act(NewAct::Folders)));
    let buttons = instead.into_iter().chain([pick.into_any_element()]);
    div().pl(px(EDGE)).pr(px(INSET)).child(alert("new-missing", text, th.warning, buttons))
}

fn failed(p: &NewSessionProps<'_>, why: &Reason) -> Div {
    let (th, lang) = (p.theme, p.lang);
    let text = format!("{} · {}", tr(lang, "Not started", "启动失败"), why.text);
    let again = ghost("new-retry", None, tr(lang, "Retry", "重试"), Ghost::Sure, th, Some(p.act(NewAct::Retry)));
    let close = icon_button("new-failed-close", "icons/x.svg", 24.0, th, p.act(NewAct::Dismiss));
    let buttons = [again.into_any_element(), close.into_any_element()];
    div().pl(px(EDGE)).pr(px(INSET)).pb(px(4.0)).child(tell_all(alert("new-failed", text, th.danger, buttons), why, th))
}

/// What a computer that can't be used says instead of what could be started there.
fn blocked(p: &NewSessionProps<'_>, choice: &Choice) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    let fix = choice.fix.as_ref().map(|(label, _)| {
        let (label, act) = match p.is_dialing {
            true => (tr(lang, "Reconnecting…", "重连中…"), None),
            false => (*label, Some(p.act(NewAct::Fix))),
        };
        ghost("new-fix", None, label, Ghost::Accent, th, act)
    });
    div()
        .key("new-blocked")
        .h(px(148.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.0))
        .child(
            div()
                .max_w_full()
                .px(px(EDGE))
                .flex()
                .items_center()
                .gap(px(7.0))
                .children(choice.dot.map(|how| dot(how, 7.0, th)))
                .child(div().min_w_0().truncate().text_size(px(13.0)).text_color(th.muted_fg).child(choice.status.clone())),
        )
        .children(fix)
        .into_any_element()
}

/// Only the keys one wouldn't guess.
fn keys(p: &NewSessionProps<'_>, is_blocked: bool) -> Option<Div> {
    let (th, lang) = (p.theme, p.lang);
    let key = |key: String, text: &'static str| {
        div()
            .flex()
            .gap(px(5.0))
            .whitespace_nowrap()
            .child(div().font_family(th.fonts.mono).text_color(th.fg_secondary).child(key))
            .child(text)
    };
    let counted = p.agents.len().min(9);
    let all = [
        (!is_blocked && p.folders.len() > 1).then(|| key("←→".into(), tr(lang, "folder", "换目录"))),
        (p.choices.len() > 1).then(|| key("Tab".into(), tr(lang, "computer", "换电脑"))),
        (!is_blocked && counted > 1).then(|| key(format!("1–{counted}"), tr(lang, "start at once", "直接启动"))),
    ];
    let all: Vec<Div> = all.into_iter().flatten().collect();
    (!p.state.starting && !all.is_empty()).then(|| {
        div()
            .min_h(px(36.0))
            .flex_shrink_0()
            .px(px(EDGE))
            .py(px(8.0))
            .border_t_1()
            .border_color(th.divider)
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(14.0))
            .text_size(px(11.5))
            .text_color(th.muted_fg)
            .children(all)
    })
}

pub fn render_new_session(mut p: NewSessionProps<'_>) -> AnyElement {
    p.theme = on_card(p.theme);
    let (th, lang) = (p.theme, p.lang);
    let now = p.choices.iter().find(|choice| choice.place == p.state.place);
    let is_blocked = now.is_some_and(|choice| !choice.is_ready);
    let header = div()
        .h(px(46.0))
        .flex_shrink_0()
        .pl(px(EDGE))
        .pr(px(12.0))
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(title(tr(lang, "New session", "新建会话"), th))
        .child(icon_button("new-chat-close", "icons/x.svg", 28.0, th, p.act(NewAct::Close)));
    let places = (p.choices.len() > 1).then(|| Places {
        choices: p.choices.clone(),
        picked: p.state.place.clone(),
        at: p.state.names.clone(),
        on_act: p.on_act.clone(),
        th,
    });
    let form = |(): &()| {
        div()
            .flex()
            .flex_col()
            .child(folder_bar(&p))
            .child(p.exits.new_folders.reveal("new-folders", |()| folder_list(&p)))
            .when(p.state.missing, |d| d.child(missing(&p)))
            .child(agent_rows(&p))
            .children(p.state.failed.as_ref().map(|why| failed(&p, why)))
            .into_any_element()
    };
    let body = div()
        .id("new-chat-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .child(p.exits.new_blocked.reveal("new-blocked-fold", |choice| blocked(&p, choice)))
        .child(p.exits.new_form.reveal("new-form-fold", form));
    let sheet = card(div().key("new-chat-card"), th)
        .w(px(480.0))
        .max_w_full()
        .max_h_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(header)
        .children(places)
        .child(body)
        .children(keys(&p, is_blocked));
    let on_close = p.act(NewAct::Close);
    let backdrop = div()
        .key("new-chat-bg")
        .absolute()
        .inset_0()
        .bg(dim(p.clear, th))
        // Its top stays where it is, whatever is below.
        .pt(px((p.height * 0.15).clamp(24.0, 148.0)))
        .pb(px(12.0))
        .px(px(EDGE))
        .flex()
        .items_start()
        .justify_center()
        .on_click(move |_, _, _| on_close())
        .child(modal_card_glide("new-chat-glide", div().max_w_full().max_h_full().flex().child(sheet)));
    modal_backdrop_fade("new-chat-fade", backdrop)
}
