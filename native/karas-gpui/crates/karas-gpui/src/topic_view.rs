//! Topics in the main area: the group chat, its members, and starting a new one.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use gpui::{
    AnyElement, CursorStyle, Entity, FontWeight, MouseButton, ScrollHandle, SharedString,
    SvgRenderer, div, prelude::*, px, relative,
};
use karas_core::config::ChatConfig;
use karas_core::herdr::HerdrPane;
use karas_core::i18n::{Lang, tr};
use karas_core::topic::{Member, Post, PostKind, Topic, open_questions};
use karas_core::workspace::KarasBot;

use crate::mark::Key;
use crate::chat_selection::{Surface, selectable_plain_text, selection_surface};
use crate::components::{KarasTextInput, svg_icon};
use crate::markdown::{MarkdownRenderCtx, render_markdown_message};
use crate::motion::{render_overlay_scrollbar, rise_in, spinning_svg, tooltip_view};
use crate::rich_media::LightboxItem;
use crate::sidebar::{pane_is_working, pane_needs_attention, render_agent_mark, render_bot_avatar};
use crate::theme::{KarasTheme, font_family, with_alpha};

const COLUMN_W: f32 = 720.0;
const PANEL_W: f32 = 236.0;

#[derive(Clone)]
pub enum TopicAction {
    New,
    Open(String),
    /// Leaves the page of a new topic.
    CancelNew,
    TogglePick(String),
    PickFolder,
    Create,
    Send,
    /// Puts a member's name where the `@` is being typed.
    Mention(String),
    /// What is sent next settles this question; `None` takes that back.
    Answer(Option<u64>),
    TogglePanel,
    OpenSession(String),
    Lead(String),
    Mute(String, bool),
    Remove(String),
    Add(String),
    Archive,
    /// Asks once more before it does.
    Delete,
    OpenFile(String),
    CopyCode(String),
    Lightbox(LightboxItem),
    FormChange(String, String, serde_json::Value),
    FormSubmit { by: String, key: String, values: BTreeMap<String, serde_json::Value> },
}

pub type OnTopic = Arc<dyn Fn(TopicAction) + 'static>;

/// A topic being put together.
#[derive(Debug, Clone, Default)]
pub struct NewTopic {
    pub folder: String,
    /// Names of bots and agents; the first leads.
    pub picked: Vec<String>,
    pub creating: bool,
}

/// Someone who can be brought in.
pub struct Candidate<'a> {
    pub name: String,
    pub agent: String,
    pub bot: Option<&'a KarasBot>,
}

pub struct TopicPageProps<'a> {
    pub topic: &'a Topic,
    pub posts: &'a [Post],
    pub loading: bool,
    pub bots: &'a [KarasBot],
    pub candidates: &'a [Candidate<'a>],
    /// The session of each member that has one, by the member's id.
    pub sessions: &'a HashMap<String, &'a HerdrPane>,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub chat: &'a ChatConfig,
    pub svg_renderer: SvgRenderer,
    pub input: Entity<KarasTextInput>,
    pub scroll: ScrollHandle,
    pub panel_open: bool,
    pub confirm_delete: bool,
    pub answering: Option<u64>,
    /// Members that fit what follows the `@` being typed, and the one Enter takes.
    pub mentions: Vec<&'a Member>,
    pub mention_idx: usize,
    pub form_state: &'a HashMap<String, BTreeMap<String, serde_json::Value>>,
    pub submitted_forms: &'a HashSet<String>,
    pub banner: Option<&'a str>,
    pub on: OnTopic,
}

fn click(on: &OnTopic, action: TopicAction) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
    let on = on.clone();
    move |_, _, cx| {
        cx.stop_propagation();
        on(action.clone());
    }
}

fn icon_btn(id: impl Into<SharedString>, icon: &'static str, tip: &'static str, th: KarasTheme) -> gpui::Stateful<gpui::Div> {
    div()
        .key(id.into())
        .size(px(24.0))
        .rounded(px(6.0))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.bg(th.hover))
        .active(|s| s.opacity(0.68))
        .tooltip(tooltip_view(tip, None, th))
        .child(svg_icon(icon, 13.0, th.muted_fg))
}

fn avatar(bot: Option<&KarasBot>, agent: &str, size: f32, th: KarasTheme) -> AnyElement {
    match bot {
        Some(bot) => render_bot_avatar(bot, size, th),
        None => div()
            .size(px(size))
            .rounded_full()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .bg(with_alpha(th.fg, 0.07))
            .child(render_agent_mark(agent, true, size * 0.58, th))
            .into_any_element(),
    }
}

fn member_avatar(member: &Member, bots: &[KarasBot], size: f32, th: KarasTheme) -> AnyElement {
    let bot = bots.iter().find(|b| !member.bot.is_empty() && b.id == member.bot);
    avatar(bot, &member.agent, size, th)
}

fn clock(at: i64) -> String {
    let Some(at) = chrono::DateTime::from_timestamp_millis(at) else { return String::new() };
    let at = at.with_timezone(&chrono::Local);
    let today = at.date_naive() == chrono::Local::now().date_naive();
    at.format(if today { "%H:%M" } else { "%m-%d %H:%M" }).to_string()
}

fn column(child: impl IntoElement) -> AnyElement {
    div()
        .w_full()
        .px(px(24.0))
        .child(div().w_full().max_w(px(COLUMN_W)).mx_auto().child(child))
        .into_any_element()
}

pub fn render_topic_header(
    title: &str,
    subtitle: &str,
    sidebar_open: bool,
    panel_open: Option<bool>,
    th: KarasTheme,
    lang: Lang,
    on_expand_sidebar: Arc<dyn Fn() + 'static>,
    on: &OnTopic,
) -> gpui::Div {
    div()
        .h(px(44.0))
        .flex_shrink_0()
        .pl(px(if sidebar_open { 18.0 } else { 80.0 }))
        .pr(px(14.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .window_control_area(gpui::WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |ev, window, _| {
            if ev.click_count == 2 {
                window.titlebar_double_click();
            }
        })
        .when(!sidebar_open, |d| {
            let tip = tr(lang, "Show sidebar", "展开侧边栏");
            d.child(
                icon_btn("topic-expand-sb", "icons/panel-left.svg", tip, th)
                    .on_click(move |_, _, _| on_expand_sidebar()),
            )
        })
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.fg)
                .child(title.to_string()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.0))
                .text_color(th.muted_fg)
                .child(subtitle.to_string()),
        )
        .when_some(panel_open, |d, open| {
            let tip = if open {
                tr(lang, "Hide members", "收起成员")
            } else {
                tr(lang, "Show members", "显示成员")
            };
            d.child(
                icon_btn("topic-panel", "icons/panel-right.svg", tip, th)
                    .when(open, |b| b.bg(th.selected))
                    .on_click(click(on, TopicAction::TogglePanel)),
            )
        })
}

fn name_line(name: &str, at: i64, tag: Option<String>, th: KarasTheme) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(7.0))
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.fg)
                .child(name.to_string()),
        )
        .when_some(tag, |d, tag| {
            d.child(
                div()
                    .px(px(6.0))
                    .py(px(1.0))
                    .rounded(px(5.0))
                    .bg(with_alpha(th.primary, 0.13))
                    .text_size(px(10.5))
                    .text_color(th.primary)
                    .child(tag),
            )
        })
        .child(
            div().text_size(px(10.5)).text_color(with_alpha(th.muted_fg, 0.7)).child(clock(at)),
        )
}

fn file_rows(post: &Post, th: KarasTheme, on: &OnTopic) -> Vec<AnyElement> {
    let row = |(idx, path): (usize, &String)| {
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        div()
            .key(SharedString::from(format!("topic-file-{}-{idx}", post.number)))
            .max_w(relative(1.0))
            .h(px(28.0))
            .px(px(9.0))
            .rounded(px(7.0))
            .border_1()
            .border_color(with_alpha(th.border, 0.8))
            .flex()
            .items_center()
            .gap(px(6.0))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(th.hover))
            .tooltip(tooltip_view(path.clone(), None, th))
            .on_click(click(on, TopicAction::OpenFile(path.clone())))
            .child(svg_icon("icons/file-text.svg", 12.5, th.muted_fg))
            .child(div().min_w_0().truncate().text_size(px(12.0)).text_color(th.fg).child(name))
            .into_any_element()
    };
    post.files.iter().enumerate().map(row).collect()
}

fn post_row(p: &TopicPageProps<'_>, post: &Post, open: &HashSet<u64>) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    let font = p.chat.font_size as f32;
    let key = format!("topic-{}-{}", p.topic.id, post.number);
    let settled = post.settles.and_then(|n| p.posts.iter().find(|q| q.number == n)).map(|q| {
        div()
            .pl(px(8.0))
            .border_l_2()
            .border_color(with_alpha(th.primary, 0.5))
            .truncate()
            .text_size(px(11.5))
            .text_color(th.muted_fg)
            .child(format!("#{} {}", q.number, q.headline()))
    });
    if post.kind == PostKind::Summary {
        let ctx = markdown_ctx(p, &key, post);
        return div()
            .w_full()
            .p(px(14.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(with_alpha(th.border, 0.8))
            .bg(with_alpha(th.fg, 0.025))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(name_line(tr(lang, "Topic archived", "话题已归档"), post.at, None, th))
            .when(!post.text.is_empty(), |d| d.child(render_markdown_message(&post.text, &ctx)))
            .into_any_element();
    }
    if post.from.is_empty() {
        return div()
            .w_full()
            .flex()
            .justify_end()
            .child(
                div()
                    .max_w(relative(0.84))
                    .min_w_0()
                    .px(px(13.0))
                    .py(px(9.0))
                    .rounded(px(14.0))
                    .bg(th.user_bubble_bg)
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .children(settled)
                    .child(
                        div()
                            .text_size(px(font))
                            .line_height(px(font * 1.52))
                            .text_color(th.fg)
                            .child(selectable_plain_text(key, post.text.clone(), th)),
                    ),
            )
            .into_any_element();
    }

    let is_open = open.contains(&post.number);
    let tag = match post.kind {
        PostKind::Question if is_open => Some(tr(lang, "Question", "提问").to_string()),
        PostKind::Question => Some(tr(lang, "Settled", "已解决").to_string()),
        PostKind::Decision => Some(tr(lang, "Decision", "决定").to_string()),
        _ => None,
    };
    let ctx = markdown_ctx(p, &key, post);
    let face = match p.topic.member(&post.from) {
        Some(member) => member_avatar(member, p.bots, 24.0, th),
        None => avatar(None, "", 24.0, th),
    };
    let on = &p.on;
    div()
        .w_full()
        .flex()
        .items_start()
        .gap(px(10.0))
        .child(face)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pt(px(3.0))
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(name_line(&post.name, post.at, tag, th))
                .children(settled)
                .child(render_markdown_message(&post.text, &ctx))
                .children(file_rows(post, th, on))
                .when(is_open && !p.topic.archived, |d| {
                    d.child(
                        div()
                            .key(SharedString::from(format!("topic-answer-{}", post.number)))
                            .w(px(64.0))
                            .h(px(25.0))
                            .rounded(px(7.0))
                            .border_1()
                            .border_color(with_alpha(th.border, 0.9))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .text_size(px(12.0))
                            .text_color(th.fg)
                            .hover(move |s| s.bg(th.hover))
                            .on_click(click(on, TopicAction::Answer(Some(post.number))))
                            .child(tr(lang, "Answer", "回答")),
                    )
                }),
        )
        .into_any_element()
}

fn markdown_ctx<'a>(p: &'a TopicPageProps<'a>, key: &'a str, post: &Post) -> MarkdownRenderCtx<'a> {
    let (copy, light, change, submit) = (p.on.clone(), p.on.clone(), p.on.clone(), p.on.clone());
    let by = post.name.clone();
    MarkdownRenderCtx {
        message_id: key,
        cwd: &p.topic.folder,
        theme: p.theme,
        lang: p.lang,
        font_size: p.chat.font_size as f32,
        svg_renderer: p.svg_renderer.clone(),
        openui_form_state: p.form_state,
        submitted_openui: p.submitted_forms,
        on_openui_change: Arc::new(move |form, field, value| {
            change(TopicAction::FormChange(form, field, value))
        }),
        on_openui_submit: Arc::new(move |message, line, _, _, values| {
            submit(TopicAction::FormSubmit {
                by: by.clone(),
                key: format!("{message}:{line}"),
                values,
            })
        }),
        on_copy_code: Arc::new(move |code| copy(TopicAction::CopyCode(code))),
        on_open_lightbox: Arc::new(move |item| light(TopicAction::Lightbox(item))),
    }
}

/// Members at work, and those that need the user, under the posts.
fn activity(p: &TopicPageProps<'_>) -> Vec<AnyElement> {
    let (th, lang) = (p.theme, p.lang);
    let mut rows = Vec::new();
    for member in &p.topic.members {
        let Some(pane) = p.sessions.get(&member.id) else { continue };
        let (mark, label, color) = if pane_needs_attention(pane) {
            let label = if pane.error.is_empty() {
                tr(lang, "needs your answer in its session", "在它的会话里等你确认")
            } else {
                tr(lang, "stopped by an error", "因出错停止")
            };
            (svg_icon("icons/shield-alert.svg", 12.5, th.warning).into_any_element(), label, th.fg)
        } else if pane_is_working(pane) {
            let id = SharedString::from(format!("topic-spin-{}", member.id));
            let label = tr(lang, "is working", "正在处理");
            (spinning_svg(id, "icons/loader.svg", 12.5, th.muted_fg), label, th.muted_fg)
        } else {
            continue;
        };
        rows.push(
            div()
                .key(SharedString::from(format!("topic-activity-{}", member.id)))
                .flex()
                .items_center()
                .gap(px(7.0))
                .cursor(CursorStyle::PointingHand)
                .text_size(px(12.0))
                .text_color(color)
                .hover(move |s| s.text_color(th.fg))
                .on_click(click(&p.on, TopicAction::OpenSession(member.id.clone())))
                .child(mark)
                .child(format!("{} {label}", member.name))
                .into_any_element(),
        );
    }
    if p.topic.is_paused() {
        rows.push(
            div()
                .px(px(11.0))
                .py(px(8.0))
                .rounded(px(9.0))
                .bg(with_alpha(th.warning, 0.12))
                .text_size(px(12.0))
                .text_color(th.fg)
                .child(tr(
                    lang,
                    "Members called each other many times, so calls are paused. Say something to go on.",
                    "成员之间已经互相叫了很多次，先暂停了。你说句话就会继续。",
                ))
                .into_any_element(),
        );
    }
    rows
}

fn banner(text: &str, th: KarasTheme) -> AnyElement {
    div()
        .mb(px(8.0))
        .px(px(11.0))
        .py(px(7.0))
        .rounded(px(9.0))
        .bg(with_alpha(th.fg, 0.06))
        .text_size(px(12.0))
        .text_color(th.fg)
        .child(text.to_string())
        .into_any_element()
}

fn composer(p: &TopicPageProps<'_>) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    let answering = p.answering.and_then(|n| p.posts.iter().find(|q| q.number == n)).map(|q| {
        div()
            .pl(px(8.0))
            .border_l_2()
            .border_color(with_alpha(th.primary, 0.6))
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(th.muted_fg)
                    .child(format!("{} #{} {}", tr(lang, "Answering", "回答"), q.number, q.headline())),
            )
            .child(
                icon_btn("topic-answer-cancel", "icons/x.svg", tr(lang, "Cancel", "取消"), th)
                    .size(px(18.0))
                    .on_click(click(&p.on, TopicAction::Answer(None))),
            )
    });
    let popover = (!p.mentions.is_empty()).then(|| {
        let picked = p.mention_idx.min(p.mentions.len() - 1);
        div()
            .absolute()
            .bottom(relative(1.0))
            .left_0()
            .mb(px(6.0))
            .w(px(230.0))
            .p(px(4.0))
            .rounded(px(10.0))
            .bg(th.popover)
            .border_1()
            .border_color(with_alpha(th.border, 0.85))
            .shadow_lg()
            .occlude()
            .children(p.mentions.iter().enumerate().map(|(idx, member)| {
                div()
                    .key(SharedString::from(format!("topic-mention-{}", member.id)))
                    .h(px(30.0))
                    .px(px(7.0))
                    .rounded(px(7.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .cursor(CursorStyle::PointingHand)
                    .when(idx == picked, |d| d.bg(th.selected))
                    .hover(move |s| s.bg(th.hover))
                    .on_click(click(&p.on, TopicAction::Mention(member.name.clone())))
                    .child(member_avatar(member, p.bots, 18.0, th))
                    .child(div().text_size(px(12.5)).text_color(th.fg).child(member.name.clone()))
            }))
    });
    column(
        div()
            .relative()
            .mb(px(16.0))
            .children(p.banner.map(|text| banner(text, th)))
            .children(popover)
            .child(
                div()
                    .p(px(10.0))
                    .rounded(px(14.0))
                    .bg(th.composer_bg)
                    .border_1()
                    .border_color(with_alpha(th.border, 0.9))
                    .flex()
                    .flex_col()
                    .gap(px(7.0))
                    .children(answering)
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .key("topic-input")
                                    .flex_1()
                                    .min_w_0()
                                    .px(px(4.0))
                                    .child(p.input.clone()),
                            )
                            .child(
                                div()
                                    .key("topic-send")
                                    .size(px(26.0))
                                    .rounded_full()
                                    .flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .justify_center()
                                    .bg(th.primary)
                                    .cursor(CursorStyle::PointingHand)
                                    .active(|s| s.opacity(0.7))
                                    .on_click(click(&p.on, TopicAction::Send))
                                    .child(svg_icon("icons/arrow-up.svg", 14.0, th.primary_fg)),
                            ),
                    ),
            ),
    )
}

fn panel(p: &TopicPageProps<'_>) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    let label = |text: &'static str| {
        div()
            .px(px(6.0))
            .pt(px(10.0))
            .pb(px(3.0))
            .text_size(px(11.0))
            .text_color(with_alpha(th.muted_fg, 0.85))
            .child(text)
    };
    let live = !p.topic.archived;
    let members = p.topic.members.iter().map(|member| {
        let pane = p.sessions.get(&member.id);
        let state = match pane {
            Some(pane) if pane_needs_attention(pane) => tr(lang, "needs you", "等你"),
            Some(pane) if pane_is_working(pane) => tr(lang, "working", "处理中"),
            Some(_) => tr(lang, "idle", "空闲"),
            None => tr(lang, "not called yet", "还没叫过"),
        };
        let group = SharedString::from(format!("topic-member-{}", member.id));
        let is_lead = p.topic.lead == member.id;
        let act = |icon, tip, action| {
            icon_btn(format!("{group}-{icon}"), icon, tip, th)
                .size(px(20.0))
                .on_click(click(&p.on, action))
        };
        let id = member.id.clone();
        div()
            .key(group.clone())
            .group(group.clone())
            .relative()
            .h(px(38.0))
            .px(px(6.0))
            .rounded(px(8.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .hover(move |s| s.bg(th.hover))
            .when(pane.is_some(), |d| {
                d.cursor(CursorStyle::PointingHand)
                    .on_click(click(&p.on, TopicAction::OpenSession(id.clone())))
            })
            .child(member_avatar(member, p.bots, 22.0, th))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.5))
                            .text_color(th.fg)
                            .child(member.name.clone()),
                    )
                    .child(
                        div().truncate().text_size(px(10.5)).text_color(th.muted_fg).child(
                            [is_lead.then(|| tr(lang, "leads", "带队")), Some(state)]
                                .into_iter()
                                .flatten()
                                .chain(member.muted.then(|| tr(lang, "muted", "已静音")))
                                .collect::<Vec<_>>()
                                .join(" · "),
                        ),
                    ),
            )
            .when(live, |d| {
                d.child(
                    div()
                        .absolute()
                        .right(px(4.0))
                        .flex()
                        .rounded(px(6.0))
                        .bg(th.popover)
                        .opacity(0.0)
                        .group_hover(group.clone(), |s| s.opacity(1.0))
                        .when(!is_lead, |d| {
                            let tip = tr(lang, "Let it lead", "设为带队");
                            d.child(act("icons/sparkles.svg", tip, TopicAction::Lead(member.id.clone())))
                        })
                        .child({
                            let tip = if member.muted {
                                tr(lang, "Unmute", "取消静音")
                            } else {
                                tr(lang, "Mute: isn't called", "静音：不再叫它")
                            };
                            let action = TopicAction::Mute(member.id.clone(), !member.muted);
                            act("icons/bell-off.svg", tip, action)
                        })
                        .when(p.topic.members.len() > 1, |d| {
                            let tip = tr(lang, "Remove", "移出话题");
                            d.child(act("icons/x.svg", tip, TopicAction::Remove(member.id.clone())))
                        }),
                )
            })
            .into_any_element()
    });
    let add = p.candidates.iter().filter(|_| live).map(|c| {
        div()
            .key(SharedString::from(format!("topic-add-{}", c.name)))
            .h(px(30.0))
            .px(px(6.0))
            .rounded(px(8.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(th.hover))
            .on_click(click(&p.on, TopicAction::Add(c.name.clone())))
            .child(avatar(c.bot, &c.agent, 18.0, th))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.0))
                    .text_color(with_alpha(th.fg, 0.8))
                    .child(c.name.clone()),
            )
            .child(svg_icon("icons/plus.svg", 11.5, th.muted_fg))
            .into_any_element()
    });
    let command = |id: &'static str, icon, text: &'static str, color, action| {
        div()
            .key(id)
            .h(px(30.0))
            .px(px(6.0))
            .rounded(px(8.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(th.hover))
            .on_click(click(&p.on, action))
            .child(svg_icon(icon, 13.0, color))
            .child(div().text_size(px(12.0)).text_color(color).child(text))
    };
    let folder = p.topic.folder.rsplit('/').find(|s| !s.is_empty()).unwrap_or("/").to_string();
    div()
        .id("topic-panel-body")
        .w(px(PANEL_W))
        .h_full()
        .flex_shrink_0()
        .overflow_y_scroll()
        .border_l_1()
        .border_color(th.divider)
        .px(px(8.0))
        .pb(px(12.0))
        .flex()
        .flex_col()
        .child(label(tr(lang, "Members", "成员")))
        .children(members)
        .when(live && !p.candidates.is_empty(), |d| {
            d.child(label(tr(lang, "Bring in", "拉进来"))).children(add)
        })
        .child(label(tr(lang, "Topic", "话题")))
        .child(
            div()
                .key("topic-folder")
                .h(px(30.0))
                .px(px(6.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .tooltip(tooltip_view(p.topic.folder.clone(), None, th))
                .child(svg_icon("icons/folder.svg", 13.0, th.muted_fg))
                .child(div().truncate().text_size(px(12.0)).text_color(th.muted_fg).child(folder)),
        )
        .when(live, |d| {
            let text = tr(lang, "Archive and end its sessions", "归档并结束成员会话");
            d.child(command("topic-archive", "icons/check-circle.svg", text, th.muted_fg, TopicAction::Archive))
        })
        .child({
            let text = if p.confirm_delete {
                tr(lang, "Click again to delete for good", "再点一次，永久删除")
            } else {
                tr(lang, "Delete", "删除")
            };
            command("topic-delete", "icons/trash-2.svg", text, th.danger, TopicAction::Delete)
        })
        .into_any_element()
}

pub fn render_topic_page(p: TopicPageProps<'_>) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    let open: HashSet<u64> = open_questions(p.posts).iter().map(|q| q.number).collect();
    let mut rows: Vec<AnyElement> =
        p.posts.iter().map(|post| column(post_row(&p, post, &open))).collect();
    if rows.is_empty() && !p.loading {
        let lead = p.topic.member(&p.topic.lead).map(|m| m.name.as_str()).unwrap_or_default();
        let hint = match lang {
            Lang::Zh => format!("说说要做什么。@ 谁就叫谁，不 @ 的话由 {lead} 来接。"),
            _ => format!("Say what this is about. @ a member to call it; without one, {lead} takes it."),
        };
        rows.push(column(
            div()
                .pt(px(90.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.0))
                .child(div().flex().gap(px(6.0)).children(
                    p.topic.members.iter().map(|m| member_avatar(m, p.bots, 30.0, th)),
                ))
                .child(div().text_size(px(12.5)).text_color(th.muted_fg).child(hint)),
        ));
    }
    rows.extend(activity(&p).into_iter().map(column));

    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(selection_surface(Surface::Main, p.scroll.clone(), || {}))
                        .child(
                            div()
                                .id("topic-scroll")
                                .track_scroll(&p.scroll)
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .pt(px(14.0))
                                .pb(px(28.0))
                                .flex()
                                .flex_col()
                                .gap(px(18.0))
                                .when(!p.chat.font.trim().is_empty(), |d| {
                                    d.font_family(font_family(&p.chat.font))
                                })
                                .children(rows),
                        )
                        .children(render_overlay_scrollbar(&p.scroll, th)),
                )
                .when(!p.topic.archived, |d| d.child(composer(&p))),
        )
        .when(p.panel_open, |d| d.child(panel(&p)))
        .into_any_element()
}

pub fn render_new_topic(
    new: &NewTopic,
    candidates: &[Candidate<'_>],
    title: Entity<KarasTextInput>,
    ready: bool,
    notice: Option<&str>,
    th: KarasTheme,
    lang: Lang,
    on: &OnTopic,
) -> AnyElement {
    let caption = |text: &'static str| {
        div().text_size(px(11.5)).text_color(th.muted_fg).pb(px(6.0)).child(text)
    };
    let people = candidates.iter().map(|c| {
        let at = new.picked.iter().position(|n| *n == c.name);
        div()
            .key(SharedString::from(format!("topic-pick-{}", c.name)))
            .h(px(34.0))
            .pl(px(6.0))
            .pr(px(11.0))
            .rounded(px(17.0))
            .border_1()
            .border_color(if at.is_some() { th.primary } else { with_alpha(th.border, 0.9) })
            .bg(with_alpha(th.primary, if at.is_some() { 0.10 } else { 0.0 }))
            .flex()
            .items_center()
            .gap(px(7.0))
            .cursor(CursorStyle::PointingHand)
            .active(|s| s.opacity(0.74))
            .on_click(click(on, TopicAction::TogglePick(c.name.clone())))
            .child(avatar(c.bot, &c.agent, 22.0, th))
            .child(div().text_size(px(12.5)).text_color(th.fg).child(c.name.clone()))
            .when(at == Some(0), |d| {
                d.child(
                    div()
                        .text_size(px(10.5))
                        .text_color(th.primary)
                        .child(tr(lang, "leads", "带队")),
                )
            })
    });
    let form = div()
        .pt(px(56.0))
        .flex()
        .flex_col()
        .gap(px(20.0))
        .child(
            div()
                .text_size(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(th.fg)
                .child(tr(lang, "New topic", "新建话题")),
        )
        .child(
            div().child(caption(tr(lang, "What is it about?", "聊什么"))).child(
                div()
                    .key("topic-title")
                    .px(px(11.0))
                    .py(px(8.0))
                    .rounded(px(9.0))
                    .bg(th.composer_bg)
                    .border_1()
                    .border_color(with_alpha(th.border, 0.9))
                    .child(title),
            ),
        )
        .child(
            div()
                .child(caption(tr(
                    lang,
                    "Who takes part? The first one leads.",
                    "谁参加？先选的那个带队",
                )))
                .child(div().flex().flex_wrap().gap(px(8.0)).children(people)),
        )
        .child(
            div().child(caption(tr(lang, "Where do they work?", "在哪个文件夹里做"))).child(
                div()
                    .key("topic-new-folder")
                    .h(px(34.0))
                    .px(px(11.0))
                    .rounded(px(9.0))
                    .border_1()
                    .border_color(with_alpha(th.border, 0.9))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
                    .on_click(click(on, TopicAction::PickFolder))
                    .child(svg_icon("icons/folder.svg", 13.0, th.muted_fg))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.5))
                            .text_color(th.fg)
                            .child(new.folder.clone()),
                    ),
            ),
        )
        .children(notice.map(|text| banner(text, th)))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    div()
                        .key("topic-new-cancel")
                        .h(px(32.0))
                        .px(px(14.0))
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .cursor(CursorStyle::PointingHand)
                        .text_size(px(12.5))
                        .text_color(th.muted_fg)
                        .hover(move |s| s.bg(th.hover))
                        .on_click(click(on, TopicAction::CancelNew))
                        .child(tr(lang, "Cancel", "取消")),
                )
                .child(
                    div()
                        .key("topic-new-create")
                        .h(px(32.0))
                        .px(px(16.0))
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .bg(th.primary)
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.primary_fg)
                        .opacity(if ready { 1.0 } else { 0.45 })
                        .when(ready, |d| {
                            d.cursor(CursorStyle::PointingHand)
                                .on_click(click(on, TopicAction::Create))
                        })
                        .child(tr(lang, "Create", "创建")),
                ),
        );
    div()
        .key("topic-new")
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_y_scroll()
        .child(rise_in(
            "topic-new-in",
            6.0,
            180,
            div().child(column(div().max_w(px(520.0)).mx_auto().child(form))),
        ))
        .into_any_element()
}
