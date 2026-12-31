//! Native GPUI Karas Sidebar — Alma-inspired serenity with Karas `Bots` + `Chats` modules:
//! - Frameless top bar (macOS traffic-light clearance + 3 uniform 28x28 ghost icon buttons)
//! - Module 1: `Bots` (34px rows, crisp circular avatars, nested workers, hover-only edit, drop target for sessions)
//! - Module 2: `Chats` (wrapping workspace filter chips + `Pinned` / `Needs you` / `Working` / `Settled` flat rows, unread bold+dot, muted bell, draft pencil, hover Pin/Mute/Close actions)
//! - Smooth drag-to-resize right edge handle + minimal borderless footer

use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{Local, TimeZone};
use gpui::{
    AnimationExt, AnyElement, Bounds, Context, CursorStyle, Div, ElementId, Entity, FontWeight,
    Hsla, ImageSource, MouseButton, Pixels, Render, SharedString, SpringAnimation, Window,
    canvas, div, hsla, img, prelude::*, px,
};
use karas_core::config::KarasConfig;
use karas_core::herdr::{HerdrPane, HerdrSnapshot};
use karas_core::i18n::{Lang, tr};
use karas_core::topic::Topic;
use karas_core::workspace::{BOT_COLORS, BotPartition, KarasBot};
use crate::app::core_host::CoreNotice;
use crate::app::exits::Exits;
use crate::app::updates::Update;
use crate::mark::Key;
use crate::command::Command;
use crate::components::{
    KarasTextInput, agent_mark, danger_menu_row, floating, menu_row, menu_sep, status_dot, svg_icon,
};
use crate::glide::{GlideList, ListOrigin};
use crate::image_cache::load_data_url_image;
use crate::mascot::{corner, render_mascot};
use crate::motion::{
    Exit, HoverFade, TAB_SPRING, come_and_go, detail_tooltip_view, render_overlay_scrollbar,
    rotating_chevron, spinning_svg, tooltip_view,
};
use crate::theme::{KarasTheme, hex_to_hsla, with_alpha};
use crate::topic_view::{OnTopic, TopicAction};
use crate::trigger_form::Note;

const BOT_ROW_H: f32 = 34.0;
const PANE_ROW_H: f32 = 32.0;

/// A session dragged by its row, and what follows the pointer meanwhile.
#[derive(Clone)]
struct DraggedSession {
    pane_id: String,
    agent: String,
    title: SharedString,
    owned: bool,
    theme: KarasTheme,
}

impl Render for DraggedSession {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let th = self.theme;
        div()
            .max_w(px(220.0))
            .h(px(PANE_ROW_H))
            .px(px(10.0))
            .rounded(px(8.0))
            .bg(th.popover)
            .border_1()
            .border_color(with_alpha(th.primary, 0.55))
            .shadow_lg()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(render_agent_mark(&self.agent, true, 14.5, th))
            .child(
                div()
                    .min_w_0()
                    .text_size(px(13.0))
                    .text_color(th.fg)
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(self.title.clone()),
            )
    }
}

pub struct SidebarCallbacks {
    pub on_toggle_search: Arc<dyn Fn() + 'static>,
    pub on_select_workspace: Arc<dyn Fn(Option<String>) + 'static>,
    pub on_toggle_bots_section: Arc<dyn Fn() + 'static>,
    pub on_toggle_bot_expand: Arc<dyn Fn(String) + 'static>,
    pub on_select_bot: Arc<dyn Fn(String) + 'static>,
    pub on_edit_bot: Arc<dyn Fn(String) + 'static>,
    pub on_new_bot: Arc<dyn Fn() + 'static>,
    pub on_new_bot_worker: Arc<dyn Fn(String) + 'static>,
    pub on_select_pane: Arc<dyn Fn(String) + 'static>,
    pub on_toggle_pin_pane: Arc<dyn Fn(String) + 'static>,
    pub on_toggle_mute_pane: Arc<dyn Fn(String) + 'static>,
    pub on_toggle_unread: Arc<dyn Fn(String) + 'static>,
    pub on_reveal_pane_folder: Arc<dyn Fn(String) + 'static>,
    pub on_copy_pane_cwd: Arc<dyn Fn(String) + 'static>,
    pub on_open_pane_context: Arc<dyn Fn(String, f32, f32) + 'static>,
    pub on_close_pane: Arc<dyn Fn(String) + 'static>,
    pub on_archive_pane: Arc<dyn Fn(String) + 'static>,
    /// Shows what is archived of a bot's.
    pub on_list_archived: Arc<dyn Fn(String) + 'static>,
    pub on_rename_pane: Arc<dyn Fn(String) + 'static>,
    /// Files a session under a bot, or with `None` back among the chats.
    pub on_move_pane: Arc<dyn Fn(String, Option<String>) + 'static>,
    /// Puts a session in a workspace, or with `None` back where its folder puts it.
    pub on_put_in_workspace: Arc<dyn Fn(String, Option<String>) + 'static>,
    pub on_new_chat: Arc<dyn Fn(String) + 'static>,
    pub on_open_settings: Arc<dyn Fn() + 'static>,
    pub on_core_action: Arc<dyn Fn() + 'static>,
    pub on_update: Arc<dyn Fn() + 'static>,
    pub on_start_resize: Arc<dyn Fn() + 'static>,
    pub on_topic: OnTopic,
}

/// The menu of a session's row: whose it is, where it was asked for, and what was so then.
pub struct PaneMenu {
    pub pane: HerdrPane,
    pub at: (f32, f32),
    pub pinned: bool,
    pub muted: bool,
    pub unread: bool,
    pub owned: bool,
    /// The bot it works for.
    pub owner: Option<String>,
}

pub struct SidebarViewData<'a> {
    pub cfg: &'a KarasConfig,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub snapshot: &'a HerdrSnapshot,
    pub core: Option<CoreNotice>,
    /// A newer Karas, if there is one to tell of.
    pub update: Option<&'a Update>,
    pub bots: &'a [KarasBot],
    /// What there is to say of a bot's triggers, by its id.
    pub trigger_notes: &'a HashMap<String, Note>,
    pub partition: &'a BotPartition,
    /// How many sessions of each bot are archived, if any are.
    pub archived: &'a HashMap<String, usize>,
    /// The bot of the archived session that is open.
    pub open_archived: Option<&'a str>,
    pub active_pane_id: Option<&'a str>,
    pub active_bot_id: Option<&'a str>,
    pub topics: &'a [Topic],
    pub active_topic: Option<&'a str>,
    pub viewport_h: f32,
    pub selected_workspace: Option<&'a str>,
    pub search_open: bool,
    pub search_query: &'a str,
    pub search_input: Entity<KarasTextInput>,
    pub group_by_workspace: bool,
    pub cmd_held: bool,
    pub exits: &'a Exits,
    pub pinned_panes: &'a HashSet<String>,
    /// A dialog covers the window.
    pub dialog_open: bool,
    pub muted_panes: &'a HashSet<String>,
    pub unread_panes: &'a HashSet<String>,
    pub draft_panes: &'a HashSet<String>,
    pub bots_collapsed: bool,
    pub expanded_bots: &'a HashSet<String>,
    pub scroll_handle: gpui::ScrollHandle,
    /// Where the active row was last laid out within the list, `None` when it isn't shown.
    pub active_row: Rc<Cell<Option<(Pixels, Pixels)>>>,
    /// The same for the selected workspace, within the strip of workspaces.
    pub active_chip: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub cb: SidebarCallbacks,
}

pub fn pane_needs_attention(pane: &HerdrPane) -> bool {
    pane.needs_attention()
}

/// It is at work, or waits for what it left running in the background.
pub fn pane_is_working(pane: &HerdrPane) -> bool {
    !pane_needs_attention(pane) && (pane.is_working() || pane.background > 0)
}

/// Deterministic priority ordering matching sidebar visual order (`Cmd+1..9`):
/// 1. `Needs you` (blocked / waiting), newest first.
/// 2. `Working`, newest first.
/// 3. `Settled` (remaining unassigned live panes), newest first.
pub fn ordered_quick_jump_panes<'a>(
    snapshot: &'a HerdrSnapshot,
    partition: &BotPartition,
) -> Vec<&'a HerdrPane> {
    let mut needs: Vec<&HerdrPane> = snapshot
        .panes
        .iter()
        .filter(|p| pane_needs_attention(p))
        .collect();
    needs.sort_by(|a, b| b.last_active_ms.cmp(&a.last_active_ms));

    let mut seen: HashSet<&str> = needs.iter().map(|p| p.id.as_str()).collect();
    let mut working: Vec<&HerdrPane> = snapshot
        .panes
        .iter()
        .filter(|p| {
            !partition.owned_panes.contains(&p.id)
                && pane_is_working(p)
                && seen.insert(p.id.as_str())
        })
        .collect();
    working.sort_by(|a, b| b.last_active_ms.cmp(&a.last_active_ms));

    let mut settled: Vec<&HerdrPane> = snapshot
        .panes
        .iter()
        .filter(|p| !partition.owned_panes.contains(&p.id) && seen.insert(p.id.as_str()))
        .collect();
    settled.sort_by(|a, b| b.last_active_ms.cmp(&a.last_active_ms));

    needs.extend(working);
    needs.extend(settled);
    needs
}

fn terracotta_dot(th: KarasTheme) -> Hsla {
    if th.dark {
        gpui::rgb(0xC88D6E).into()
    } else {
        gpui::rgb(0xC27850).into()
    }
}

fn workspace_label_for_pane(pane: &HerdrPane) -> String {
    if !pane.workspace_label.trim().is_empty() {
        pane.workspace_label.clone()
    } else if !pane.cwd.is_empty() {
        std::path::Path::new(&pane.cwd)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| pane.cwd.clone())
    } else {
        "Workspace".to_string()
    }
}

pub fn format_relative_time<Z: TimeZone>(ts_ms: i64, now_ms: i64, zone: &Z, lang: Lang) -> String
where
    Z::Offset: std::fmt::Display,
{
    let Some(at) = zone.timestamp_millis_opt(ts_ms).single().filter(|_| ts_ms > 0) else {
        return String::new();
    };
    let diff_secs = ((now_ms - ts_ms) / 1000).max(0);
    if diff_secs < 60 {
        tr(lang, "Now", "刚刚").to_string()
    } else if diff_secs < 3600 {
        format!("{}m", diff_secs / 60)
    } else if diff_secs < 86_400 {
        at.format(tr(lang, "%-I:%M %p", "%H:%M")).to_string()
    } else if diff_secs < 172_800 {
        tr(lang, "Yesterday", "昨天").to_string()
    } else {
        format!("{}d", diff_secs / 86_400)
    }
}

/// Unified borderless 28x28 ghost icon button shared across sidebar & chat chrome.
pub fn sidebar_icon_btn(
    id: &'static str,
    icon: &'static str,
    active: bool,
    th: KarasTheme,
) -> gpui::Stateful<Div> {
    div()
        .key(id)
        .size(px(28.0))
        .rounded(px(7.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::PointingHand)
        .bg(if active {
            th.selected
        } else {
            hsla(0.0, 0.0, 0.0, 0.0)
        })
        .hover(move |s| s.bg(th.hover))
        .active(|s| s.opacity(0.68))
        .child(svg_icon(
            icon,
            14.5,
            if active { th.fg } else { th.muted_fg },
        ))
}

fn section_title(title: &'static str, th: KarasTheme) -> Div {
    div()
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(with_alpha(th.muted_fg, 0.80))
        .child(title)
}

/// Heads a section of the sidebar. The button at its end, given by its id, tooltip and shortcut,
/// makes a new one of what the section lists.
fn section_head(
    title: impl IntoElement,
    top_pad: f32,
    (id, tip, shortcut): (&'static str, &'static str, Option<&'static str>),
    dialog_open: bool,
    th: KarasTheme,
    on_new: impl Fn() + 'static,
) -> Div {
    div()
        .pl(px(16.0))
        .pr(px(10.25))
        .pt(px(top_pad))
        .pb(px(4.0))
        .flex()
        .items_center()
        .justify_between()
        .child(title)
        .child(
            div()
                .key(id)
                .size(px(24.0))
                .rounded(px(6.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .active(|s| s.opacity(0.68))
                // Else it would come up over the dialog while the mouse rests here.
                .when(!dialog_open, |d| d.tooltip(tooltip_view(tip, shortcut, th)))
                .on_click(move |_, _, _| on_new())
                .child(svg_icon("icons/plus.svg", 12.5, with_alpha(th.muted_fg, 0.72))),
        )
}

/// Says that a section lists nothing.
fn empty_hint(text: &'static str, th: KarasTheme) -> AnyElement {
    div()
        .px(px(16.0))
        .py(px(6.0))
        .text_size(px(12.0))
        .text_color(with_alpha(th.muted_fg, 0.55))
        .child(text)
        .into_any_element()
}

/// Ends what is listed below a bot with how much of it is archived, and leads there.
fn archived_row(
    bot: &str,
    count: usize,
    is_open: bool,
    lang: Lang,
    th: KarasTheme,
    on_list: Arc<dyn Fn(String)>,
) -> AnyElement {
    let id = bot.to_string();
    let color = with_alpha(th.muted_fg, if is_open { 1.0 } else { 0.62 });
    div()
        .key(SharedString::from(format!("sb-archived-{bot}")))
        .ml(px(28.0))
        .mr(px(8.0))
        .h(px(28.0))
        .px(px(8.0))
        .rounded(px(8.0))
        .flex()
        .items_center()
        .gap(px(9.0))
        .cursor(CursorStyle::PointingHand)
        .text_size(px(12.0))
        .text_color(color)
        .when(is_open, |d| d.bg(th.selected))
        .hover(move |s| s.bg(th.hover).text_color(th.fg))
        .active(|s| s.opacity(0.74))
        .on_click(move |_, _, _| on_list(id.clone()))
        .child(svg_icon("icons/archive.svg", 13.0, color))
        .child(format!("{} {count}", tr(lang, "Archived", "已归档")))
        .into_any_element()
}

/// Quiet Alma-style sub-group label (`Pinned`, `Needs you`, `Working`, `Settled`) inside `Chats`.
fn status_sublabel(label: impl Into<SharedString>, top_pad: f32, th: KarasTheme) -> AnyElement {
    div()
        .px(px(16.0))
        .pt(px(top_pad))
        .pb(px(3.0))
        .text_size(px(11.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(with_alpha(th.muted_fg, 0.62))
        .child(label.into())
        .into_any_element()
}

/// A topic among the sessions of the bot that leads it. `panes` are its members' sessions.
#[allow(clippy::too_many_arguments)]
fn render_topic_row(
    topic: &Topic,
    panes: &[&HerdrPane],
    active: bool,
    unread: bool,
    has_draft: bool,
    indented: bool,
    anchor: Option<AnyElement>,
    lang: Lang,
    th: KarasTheme,
    on_open: OnTopic,
) -> AnyElement {
    let id = topic.id.clone();
    let status: Option<(&'static str, AnyElement)> = if panes.iter().any(|p| pane_needs_attention(p)) {
        let dot = status_dot(terracotta_dot(th), 6.0).into_any_element();
        Some((tr(lang, "Needs you", "待处理"), dot))
    } else if panes.iter().any(|p| pane_is_working(p)) {
        let spinner = spinning_svg("icons/loader.svg", 11.5, with_alpha(th.muted_fg, 0.72));
        Some((tr(lang, "Working", "运行中"), spinner))
    } else if unread {
        Some((tr(lang, "New posts", "有新消息"), status_dot(th.primary, 6.0).into_any_element()))
    } else {
        None
    };
    div()
        .key(SharedString::from(format!("sb-topic-{}", topic.id)))
        .ml(px(if indented { 22.0 } else { 8.0 }))
        .mr(px(8.0))
        .h(px(PANE_ROW_H))
        .px(px(8.0))
        .rounded(px(8.0))
        .relative()
        .flex()
        .items_center()
        .gap(px(8.0))
        .cursor(CursorStyle::PointingHand)
        .bg(if active && anchor.is_none() { th.selected } else { hsla(0.0, 0.0, 0.0, 0.0) })
        .when(!active, |d| {
            d.child(HoverFade::new(
                SharedString::from(format!("sb-topic-hover-{}", topic.id)),
                th.hover,
                8.0,
            ))
        })
        .children(anchor)
        .active(|s| s.opacity(0.74))
        .on_click(move |_, _, _| on_open(TopicAction::Open(id.clone())))
        .child(div().w(px(20.0)).flex_shrink_0().flex().justify_center().child(svg_icon(
            "icons/message-square.svg",
            14.0,
            if active { th.fg } else { with_alpha(th.muted_fg, 0.78) },
        )))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(13.5))
                .font_weight(if active || unread { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                .text_color(if active || unread { th.fg } else { with_alpha(th.fg, 0.80) })
                .child(topic.title.clone()),
        )
        .when(has_draft, |d| {
            d.child(svg_icon("icons/pencil.svg", 11.0, with_alpha(th.muted_fg, 0.7)))
        })
        .when_some(status, |d, (label, mark)| {
            d.child(
                div()
                    .key(SharedString::from(format!("sb-topic-status-{}", topic.id)))
                    .size(px(12.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .tooltip(tooltip_view(label, None, th))
                    .child(mark),
            )
        })
        .into_any_element()
}

pub fn render_bot_avatar(bot: &KarasBot, size_px: f32, th: KarasTheme) -> AnyElement {
    if let Some(data_url) = bot.photo()
        && let Some(cached) = load_data_url_image(data_url)
    {
        return div()
            .size(px(size_px))
            .rounded(px(corner(size_px)))
            .overflow_hidden()
            .flex_shrink_0()
            .child(
                img(ImageSource::Render(cached.render))
                    .size(px(size_px))
                    .rounded(px(corner(size_px)))
                    .object_fit(gpui::ObjectFit::Cover),
            )
            .into_any_element();
    }
    let accent = hex_to_hsla(if bot.color.is_empty() { BOT_COLORS[0] } else { &bot.color });
    if let Some(mascot) = render_mascot(&bot.mascot, accent, size_px) {
        return mascot;
    }
    div()
        .size(px(size_px))
        .rounded(px(corner(size_px)))
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .bg(with_alpha(accent, 0.16))
        .text_size(px((size_px * 0.52).max(10.0)))
        .font_weight(FontWeight::MEDIUM)
        .text_color(th.fg)
        .child(bot.glyph())
        .into_any_element()
}

pub fn render_agent_mark(agent: &str, active: bool, size_px: f32, th: KarasTheme) -> AnyElement {
    let color = if active {
        th.fg
    } else {
        with_alpha(th.muted_fg, 0.78)
    };
    agent_mark(agent, size_px, active, color).into_any_element()
}

fn popover_menu_row(
    id: impl Into<ElementId>,
    icon: &'static str,
    label: impl Into<SharedString>,
    checked: bool,
    th: KarasTheme,
) -> gpui::Stateful<Div> {
    menu_row(id, false, th)
        .child(svg_icon(icon, 14.0, th.muted_fg))
        .child(div().flex_1().min_w_0().truncate().child(label.into()))
        .when(checked, |d| d.child(svg_icon("icons/check.svg", 12.5, th.primary)))
}

pub fn render_sidebar(data: SidebarViewData<'_>) -> Div {
    let th = data.theme;
    let lang = data.lang;
    let width = (data.cfg.sidebar.width as f32).clamp(210.0, 380.0);
    let q = data.search_query.trim().to_lowercase();
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);

    let pane_map: HashMap<&str, &HerdrPane> = data
        .snapshot
        .panes
        .iter()
        .map(|p| (p.id.as_str(), p))
        .collect();

    let on_search = data.cb.on_toggle_search.clone();
    let on_new_top = data.cb.on_new_chat.clone();
    let on_new_chats = data.cb.on_new_chat.clone();
    let on_settings = data.cb.on_open_settings.clone();
    let on_start_resize = data.cb.on_start_resize.clone();

    let default_cwd = data
        .selected_workspace
        .and_then(|ws_sel| {
            data.snapshot
                .workspaces
                .iter()
                .find(|w| w.label == ws_sel)
                .map(|w| w.folder.clone())
        })
        .filter(|folder| !folder.is_empty())
        .or_else(|| data.snapshot.panes.iter().find_map(|p| p.local_folder()).map(str::to_string))
        .unwrap_or_default();

    // The first active row in the list reports where it was laid out, for the pill
    // behind it. A pane can be listed twice; the others paint their own background.
    let content_origin = ListOrigin::default();
    let anchored = Cell::new(false);
    let row_anchor = |active: bool| -> Option<AnyElement> {
        if !active || anchored.replace(true) {
            return None;
        }
        let (origin, cell) = (content_origin.clone(), data.active_row.clone());
        let probe = canvas(
            move |bounds, window, _| {
                let at = bounds.origin - origin.get();
                if cell.replace(Some((at.x, at.y))) != Some((at.x, at.y)) {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        );
        Some(probe.absolute().top_0().left_0().size_full().into_any_element())
    };
    let pane_anchor =
        |pane: &HerdrPane| row_anchor(data.active_pane_id == Some(pane.id.as_str()));

    // ---- 1. FRAMELESS TOP CHROME (traffic lights on left, 3 uniform ghost icons on right) ----
    let header = div()
        .h(px(44.0))
        .pl(px(78.0))
        .pr(px(9.25))
        .flex()
        .items_center()
        .justify_end()
        .window_control_area(gpui::WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |ev, window, _| {
            if ev.click_count == 2 {
                window.titlebar_double_click();
            }
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .child(
                    sidebar_icon_btn("sb-search-btn", "icons/search.svg", data.search_open, th)
                        .tooltip(tooltip_view(
                            tr(lang, "Search sessions", "搜索会话"),
                            Some(Command::Search.shortcut()),
                            th,
                        ))
                        .on_click(move |_, _, _| on_search()),
                )
                .child(
                    sidebar_icon_btn("sb-new-chat-btn", "icons/square-pen.svg", false, th)
                        .when(!data.dialog_open, |d| {
                            d.tooltip(tooltip_view(
                                tr(lang, "New session", "新建会话"),
                                Some(Command::NewSession.shortcut()),
                                th,
                            ))
                        })
                        .on_click({
                            let cwd = default_cwd.clone();
                            move |_, _, _| on_new_top(cwd.clone())
                        }),
                ),
        );

    // Optional live search filter bar (recessed borderless pill).
    let search_bar = data.exits.search.reveal("sb-search", |()| {
        let field = div()
            .key("sb-search-bar")
            .px(px(8.0))
            .py(px(5.0))
            .rounded(px(8.0))
            .bg(with_alpha(th.muted, 0.85))
            .border_1()
            .border_color(with_alpha(th.border, 0.55))
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(svg_icon("icons/search.svg", 12.5, th.muted_fg))
            .child(div().flex_1().min_w_0().child(data.search_input.clone()));
        div().px(px(8.0)).pb(px(8.0)).child(field).into_any_element()
    });

    // Count duplicate titles so identical panes get subtle inline address disambiguation (`t201`).
    let mut title_counts: HashMap<String, usize> = HashMap::new();
    for p in &data.snapshot.panes {
        *title_counts.entry(p.conversation_title()).or_default() += 1;
    }

    // Collect distinct workspace labels & attention flags.
    let mut ws_order: Vec<String> = Vec::new();
    let mut ws_seen: HashSet<String> = HashSet::new();
    for ws in &data.snapshot.workspaces {
        let label = if ws.label.trim().is_empty() {
            ws.folder.clone()
        } else {
            ws.label.clone()
        };
        if !label.is_empty() && ws_seen.insert(label.clone()) {
            ws_order.push(label);
        }
    }
    for p in &data.snapshot.panes {
        let label = workspace_label_for_pane(p);
        if !label.is_empty() && ws_seen.insert(label.clone()) {
            ws_order.push(label);
        }
    }
    let mut ws_has_attention: HashSet<String> = HashSet::new();
    for p in &data.snapshot.panes {
        if pane_needs_attention(p) {
            ws_has_attention.insert(workspace_label_for_pane(p));
        }
    }

    let mut scroll_children = GlideList::default();

    // =========================================================================
    // MODULE 1: BOTS (Alma-grade flat rows, circular avatars, hover-only edit)
    // =========================================================================
    let on_toggle_bots = data.cb.on_toggle_bots_section.clone();
    let on_new_bot = data.cb.on_new_bot.clone();
    let mut topics: Vec<&Topic> = data
        .topics
        .iter()
        .filter(|t| !t.archived || data.active_topic == Some(t.id.as_str()))
        .collect();
    topics.sort_by_key(|t| Reverse(t.updated));
    let topic_fits = |t: &Topic| t.title.to_lowercase().contains(&q);
    let topics_of = |bot: &str| {
        let led = topics.iter().filter(|t| t.leader().is_some_and(|m| m.bot == bot));
        led.copied().collect::<Vec<&Topic>>()
    };
    // The sessions of its members, but for the bots: those show on their own rows.
    let topic_panes = |t: &Topic| -> Vec<&HerdrPane> {
        let members = t.members.iter().filter(|m| m.bot.is_empty() && !m.address.is_empty());
        members
            .filter_map(|m| data.snapshot.panes.iter().find(|p| p.address == m.address))
            .collect()
    };
    let topic_unread =
        |t: &Topic| data.active_topic != Some(t.id.as_str()) && t.latest > t.read;
    let topic_row = |t: &Topic, indented: bool, folds: bool| {
        let active = data.active_topic == Some(t.id.as_str());
        let has_draft = data.draft_panes.contains(&format!("topic:{}", t.id));
        let (panes, unread) = (topic_panes(t), topic_unread(t));
        let on_open = data.cb.on_topic.clone();
        let anchor = row_anchor(active && !folds);
        render_topic_row(t, &panes, active, unread, has_draft, indented, anchor, lang, th, on_open)
    };
    let visible_bots: Vec<&KarasBot> = data
        .bots
        .iter()
        .filter(|b| {
            q.is_empty()
                || b.name.to_lowercase().contains(&q)
                || topics_of(&b.id).into_iter().any(topic_fits)
        })
        .collect();

    scroll_children.push(
        "bots-head",
        section_head(
            section_title(tr(lang, "Bots", "机器人"), th)
                .key("sb-bots-toggle")
                .flex()
                .items_center()
                .gap(px(4.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.text_color(th.fg))
                .active(|s| s.opacity(0.70))
                .on_click(move |_, _, _| on_toggle_bots())
                .child(rotating_chevron(
                    "sb-bots-chev",
                    !data.bots_collapsed,
                    10.5,
                    with_alpha(th.muted_fg, 0.52),
                )),
            6.0,
            ("sb-new-bot-btn", tr(lang, "New bot", "新建机器人"), None),
            data.dialog_open,
            th,
            move || on_new_bot(),
        )
        .into_any_element(),
    );

    let mut pill_h = PANE_ROW_H;
    if let Some((_, bots_fold)) = data.exits.bots.shown() {
        if visible_bots.is_empty() {
            if q.is_empty() {
                let hint = empty_hint(tr(lang, "No bots yet", "还没有机器人"), th);
                scroll_children.push_or_fold("bots-empty", bots_fold, hint);
            }
        } else {
            for bot in visible_bots {
                let bot_id = bot.id.clone();
                let bot_id_edit = bot.id.clone();
                let bot_id_exp = bot.id.clone();
                let bot_id_worker = bot.id.clone();
                let grp_name = SharedString::from(format!("sb-bot-grp-{}", bot.id));
                let grp_worker = grp_name.clone();
                let grp_edit = grp_name.clone();
                let grp_trailing = grp_name.clone();
                let grp_status = grp_name.clone();
                let is_active = data.active_bot_id == Some(bot.id.as_str());
                let below = data.exits.bot_rows.get(&bot.id).and_then(Exit::shown);
                let ids = data.partition.worker_panes_by_bot.get(&bot.id).into_iter().flatten();
                let mut workers: Vec<&HerdrPane> =
                    ids.filter_map(|id| pane_map.get(id.as_str()).copied()).collect();
                // The core's time only changes with the state, so one at work stays where it is.
                workers.sort_by_key(|p| (PaneRowKind::of(p), Reverse(p.last_active_ms)));
                let own_topics = topics_of(&bot.id);
                let count = workers.len() + own_topics.len();
                let archived = data.archived.get(&bot.id).copied().unwrap_or(0);
                let folds_out = count + archived > 0;
                let expanded = data.expanded_bots.contains(&bot.id);
                // What a folded bot's workers and topics are up to shows on the bot itself.
                let shown_workers: &[&HerdrPane] = if expanded { &[] } else { &workers };
                let folded_topics: &[&Topic] = if expanded { &[] } else { &own_topics };
                let own: Vec<&HerdrPane> = data
                    .partition
                    .home_pane_by_bot
                    .get(&bot.id)
                    .and_then(|id| pane_map.get(id.as_str()))
                    .into_iter()
                    .chain(shown_workers)
                    .copied()
                    .chain(folded_topics.iter().flat_map(|t| topic_panes(t)))
                    .collect();
                let status: Option<(&'static str, AnyElement)> =
                    if let Some(p) = own.iter().find(|p| pane_needs_attention(p)) {
                        Some(if p.error.is_empty() {
                            (tr(lang, "Needs you", "待处理"), status_dot(terracotta_dot(th), 6.0).into_any_element())
                        } else {
                            (tr(lang, "Error", "出错"), status_dot(th.danger, 6.0).into_any_element())
                        })
                    } else if own.iter().any(|p| pane_is_working(p)) {
                        let spinner =
                            spinning_svg("icons/loader.svg", 12.5, with_alpha(th.muted_fg, 0.72));
                        Some((tr(lang, "Working", "运行中"), spinner))
                    } else if own.iter().any(|p| data.unread_panes.contains(&p.id)) {
                        Some((tr(lang, "Finished", "已完成"), status_dot(th.primary, 6.0).into_any_element()))
                    } else if folded_topics.iter().any(|t| topic_unread(t)) {
                        Some((tr(lang, "New posts", "有新消息"), status_dot(th.primary, 6.0).into_any_element()))
                    } else {
                        None
                    };
                let status = status.map(|(label, mark)| (label.into(), mark));
                let status: Option<(SharedString, AnyElement)> = status.or_else(|| {
                    let note = data.trigger_notes.get(&bot.id)?;
                    let mark = if note.short.is_empty() {
                        svg_icon("icons/clock.svg", 12.0, th.danger).into_any_element()
                    } else {
                        let quiet = with_alpha(th.muted_fg, 0.65);
                        div().text_size(px(11.0)).text_color(quiet).child(note.short.clone()).into_any_element()
                    };
                    Some((note.text.clone(), mark))
                });
                let status_label = status.as_ref().map(|(label, _)| label.clone());
                let on_sel_bot = data.cb.on_select_bot.clone();
                let on_edit_bot = data.cb.on_edit_bot.clone();
                let on_exp_bot = data.cb.on_toggle_bot_expand.clone();
                let on_new_worker = data.cb.on_new_bot_worker.clone();
                let on_drop_session = data.cb.on_move_pane.clone();
                let bot_id_drop = bot.id.clone();

                let anchor = row_anchor(is_active && !bots_fold);
                if anchor.is_some() {
                    pill_h = BOT_ROW_H;
                }
                scroll_children.push_or_fold(
                    format!("bot-{}", bot.id),
                    bots_fold,
                    div()
                        .key(SharedString::from(format!("sb-bot-{}", bot.id)))
                        .group(grp_name)
                        .mx(px(8.0))
                        .h(px(BOT_ROW_H))
                        .px(px(8.0))
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .cursor(CursorStyle::PointingHand)
                        .relative()
                        .bg(if is_active && anchor.is_none() {
                            th.selected
                        } else {
                            hsla(0.0, 0.0, 0.0, 0.0)
                        })
                        .when(!is_active, |d| {
                            d.child(HoverFade::new(
                                SharedString::from(format!("sb-bot-hover-{}", bot.id)),
                                th.hover,
                                8.0,
                            ))
                        })
                        .drag_over::<DraggedSession>(move |s, _, _, _| {
                            s.bg(with_alpha(th.primary, 0.20))
                        })
                        .on_drop(move |d: &DraggedSession, _, _| {
                            on_drop_session(d.pane_id.clone(), Some(bot_id_drop.clone()))
                        })
                        .children(anchor)
                        .active(|s| s.opacity(0.74))
                        .on_click(move |_, _, _| on_sel_bot(bot_id.clone()))
                        // Else it would come up over the bot's editor.
                        .when(!data.dialog_open, |d| {
                            d.tooltip(detail_tooltip_view(bot.name.clone().into(), status_label, th))
                        })
                        .child(
                            div()
                                .w(px(20.0))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(render_bot_avatar(bot, 20.0, th)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(13.5))
                                .font_weight(if is_active {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if is_active {
                                    th.fg
                                } else {
                                    with_alpha(th.fg, 0.80)
                                })
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(bot.name.clone()),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .key(SharedString::from(format!("sb-bot-trailing-{}", bot.id)))
                                        .relative()
                                        .h(px(20.0))
                                        .flex()
                                        .items_center()
                                        .justify_end()
                                        // As wide as the actions that take the status's place, so
                                        // the name ends before them.
                                        .group_hover(grp_trailing, |s| s.min_w(px(41.0)))
                                        .when_some(status, |d, (_, mark)| {
                                            d.child(
                                                div()
                                                    .key(SharedString::from(format!("sb-bot-status-{}", bot.id)))
                                                    .flex_shrink_0()
                                                    .group_hover(grp_status, |s| s.opacity(0.0))
                                                    .child(mark),
                                            )
                                        })
                                        .child(
                                            div()
                                                .absolute()
                                                // At the end of the row, their icons line up with
                                                // what ends the others.
                                                .right(px(if folds_out { 0.0 } else { -4.0 }))
                                                .flex()
                                                .items_center()
                                                .gap(px(1.0))
                                                .child(
                                                    div()
                                                        .key(SharedString::from(format!("sb-bot-neww-{}", bot.id)))
                                                        .size(px(20.0))
                                                        .rounded(px(5.0))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .opacity(0.0)
                                                        .group_hover(grp_worker, |s| s.opacity(0.78))
                                                        .hover(move |s| s.opacity(1.0).bg(th.hover))
                                                        .on_click(move |_, _, cx| {
                                                            cx.stop_propagation();
                                                            on_new_worker(bot_id_worker.clone());
                                                        })
                                                        .child(svg_icon("icons/plus.svg", 11.5, th.muted_fg)),
                                                )
                                                .child(
                                                    div()
                                                        .key(SharedString::from(format!("sb-bot-edit-{}", bot.id)))
                                                        .size(px(20.0))
                                                        .rounded(px(5.0))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .opacity(0.0)
                                                        .group_hover(grp_edit, |s| s.opacity(0.78))
                                                        .hover(move |s| s.opacity(1.0).bg(th.hover))
                                                        .on_click(move |_, _, cx| {
                                                            cx.stop_propagation();
                                                            on_edit_bot(bot_id_edit.clone());
                                                        })
                                                        .child(svg_icon("icons/pencil.svg", 11.5, th.muted_fg)),
                                                ),
                                        ),
                                )
                                .when(folds_out, |d| {
                                    d.child(
                                        div()
                                            .key(SharedString::from(format!("sb-bot-exp-{}", bot.id)))
                                            .pl(px(5.0))
                                            .h(px(20.0))
                                            .rounded(px(5.0))
                                            .flex()
                                            .items_center()
                                            .gap(px(3.0))
                                            .hover(move |s| s.bg(th.hover))
                                            .active(|s| s.opacity(0.70))
                                            .on_click(move |_, _, cx| {
                                                cx.stop_propagation();
                                                on_exp_bot(bot_id_exp.clone());
                                            })
                                            .when(count > 0, |d| {
                                                d.child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .font_family("JetBrainsMono Nerd Font Mono")
                                                        .text_color(with_alpha(th.muted_fg, 0.65))
                                                        .child(format!("{count}")),
                                                )
                                            })
                                            .child(rotating_chevron(
                                                SharedString::from(format!("sb-bot-chev-{}", bot.id)),
                                                expanded,
                                                10.5,
                                                with_alpha(th.muted_fg, 0.65),
                                            )),
                                    )
                                }),
                        )
                        .into_any_element(),
                );

                if let Some((_, folds)) = below {
                    let folds = folds || bots_fold;
                    for wp in workers {
                        let is_w_active = data.active_pane_id == Some(wp.id.as_str());
                        let show_addr = title_counts
                            .get(&wp.conversation_title())
                            .copied()
                            .unwrap_or(0)
                            > 1;
                        scroll_children.push_or_fold(wp.id.clone(), folds, render_pane_row(
                            wp,
                            PaneRowKind::of(wp),
                            PaneRowFlags {
                                active: is_w_active,
                                indented: true,
                                show_address_tag: show_addr,
                                pinned: data.pinned_panes.contains(&wp.id),
                                muted: data.muted_panes.contains(&wp.id),
                                unread: data.unread_panes.contains(&wp.id),
                                has_draft: !is_w_active && data.draft_panes.contains(&wp.id),
                                jump_num: None,
                                owned: true,
                            },
                            if folds { None } else { pane_anchor(wp) },
                            now_ms,
                            lang,
                            th,
                            data.cb.on_select_pane.clone(),
                            data.cb.on_toggle_pin_pane.clone(),
                            data.cb.on_toggle_mute_pane.clone(),
                            data.cb.on_open_pane_context.clone(),
                            data.cb.on_close_pane.clone(),
                        ));
                    }
                }
                // A search also finds the topics of a folded bot.
                for topic in own_topics {
                    let found = !q.is_empty() && topic_fits(topic);
                    if below.is_some() || found {
                        let folds = bots_fold || !expanded && !found;
                        let row = topic_row(topic, true, folds);
                        scroll_children.push_or_fold(format!("topic-{}", topic.id), folds, row);
                    }
                }
                if let Some((_, folds)) = below.filter(|_| archived > 0) {
                    let is_open = data.open_archived == Some(bot.id.as_str());
                    let on_list = data.cb.on_list_archived.clone();
                    scroll_children.push_or_fold(
                        format!("archived-{}", bot.id),
                        folds || bots_fold,
                        archived_row(&bot.id, archived, is_open, lang, th, on_list),
                    );
                }
            }
        }
    }

    // From before bots had to lead them, or the bot was deleted.
    let known = |t: &Topic| t.leader().is_some_and(|m| data.bots.iter().any(|b| b.id == m.bot));
    let mut left = topics.iter().filter(|t| !known(t) && topic_fits(t)).peekable();
    if left.peek().is_some() {
        let label = tr(lang, "Topics without a bot", "没有机器人的话题");
        scroll_children.push("topics-head", status_sublabel(label, 10.0, th));
    }
    for topic in left {
        scroll_children.push(format!("topic-{}", topic.id), topic_row(topic, false, false));
    }

    // =========================================================================
    // MODULE 2: CHATS (Workspace filter chips + Pinned / Needs you / Working / Settled)
    // =========================================================================
    let on_drop_chats = data.cb.on_move_pane.clone();
    scroll_children.push(
        "chats-head",
        section_head(
            section_title(tr(lang, "Chats", "会话"), th),
            14.0,
            (
                "sb-chats-new-btn",
                tr(lang, "New session", "新建会话"),
                Some(Command::NewSession.shortcut()),
            ),
            data.dialog_open,
            th,
            move || on_new_chats(default_cwd.clone()),
        )
        .key("sb-chats-head")
        .can_drop(|d, _, _| d.downcast_ref::<DraggedSession>().is_some_and(|d| d.owned))
        .drag_over::<DraggedSession>(move |s, _, _, _| s.bg(with_alpha(th.primary, 0.14)))
        .on_drop(move |d: &DraggedSession, _, _| on_drop_chats(d.pane_id.clone(), None))
        .into_any_element(),
    );

    // Alma's strip of workspaces under Chats (only when there is more than one).
    if ws_order.len() > 1 {
        let strip_origin = ListOrigin::default();
        let chip = |label: &str, target: Option<&String>, attention: bool| {
            let selected = data.selected_workspace == target.map(String::as_str);
            let (on_select, on_put) =
                (data.cb.on_select_workspace.clone(), data.cb.on_put_in_workspace.clone());
            let (select, put) = (target.cloned(), target.cloned());
            let key = target.map_or("", String::as_str);
            let place = selected.then(|| {
                let (origin, cell) = (strip_origin.clone(), data.active_chip.clone());
                canvas(
                    move |bounds, window, _| {
                        let at = Bounds::new(bounds.origin - origin.get(), bounds.size);
                        if cell.replace(Some(at)) != Some(at) {
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full()
            });
            div()
                .key(SharedString::from(format!("sb-ws-chip-{key}")))
                .relative()
                .px(px(8.5))
                .py(px(3.5))
                .rounded(px(7.0))
                .flex()
                .items_center()
                .gap(px(5.0))
                .cursor(CursorStyle::PointingHand)
                .when(!selected, |d| {
                    d.child(HoverFade::new(
                        SharedString::from(format!("sb-ws-hover-{key}")),
                        th.hover,
                        7.0,
                    ))
                })
                .children(place)
                .active(|s| s.opacity(0.74))
                .can_drop(|d, _, _| d.downcast_ref::<DraggedSession>().is_some_and(|d| !d.owned))
                .drag_over::<DraggedSession>(move |s, _, _, _| {
                    s.bg(with_alpha(th.primary, 0.20))
                })
                .on_drop(move |d: &DraggedSession, _, _| on_put(d.pane_id.clone(), put.clone()))
                .on_click(move |_, _, _| on_select(select.clone()))
                .when(attention, |d| d.child(status_dot(terracotta_dot(th), 5.0)))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if selected { th.fg } else { th.muted_fg })
                        .child(label.to_string()),
                )
        };
        let chips: Vec<_> = std::iter::once(chip(tr(lang, "All", "全部"), None, false))
            .chain(ws_order.iter().map(|ws| chip(ws, Some(ws), ws_has_attention.contains(ws))))
            .collect();
        // One pill behind them all glides to the selected one.
        let pill = data.active_chip.get().map(|at| {
            let spring =
                |to: Pixels| SpringAnimation::new(TAB_SPRING).to(f32::from(to)).with_epsilon(0.25);
            div()
                .absolute()
                .left_0()
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .child(
                            div()
                                .h(at.size.height)
                                .rounded(px(7.0))
                                .bg(th.selected)
                                .with_spring("width", spring(at.size.width), |el, w| {
                                    el.w(px(w.max(0.0)))
                                }),
                        )
                        .with_spring("left", spring(at.origin.x), |el, x| el.left(px(x))),
                )
                .with_spring("sb-ws-pill", spring(at.origin.y), |el, y| el.top(px(y)))
        });
        let strip_probe = canvas(
            move |bounds, _, _| strip_origin.set(bounds.origin),
            |_, _, _, _| {},
        );
        scroll_children.push(
            "workspaces",
            div()
                .relative()
                .px(px(10.0))
                .pt(px(2.0))
                .pb(px(4.0))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(3.0))
                .child(strip_probe.absolute().top_0().left_0().size_full())
                .children(pill)
                .children(chips)
                .into_any_element(),
        );
    } else {
        data.active_chip.set(None);
    }
    let ws_rank = |pane: &HerdrPane| {
        let label = workspace_label_for_pane(pane);
        ws_order.iter().position(|ws| *ws == label).unwrap_or(ws_order.len())
    };

    // Shared filter predicate for panes (workspace filter + live search query).
    let pane_matches = |pane: &HerdrPane| -> bool {
        if let Some(ws_sel) = data.selected_workspace
            && workspace_label_for_pane(pane) != ws_sel
        {
            return false;
        }
        if q.is_empty() {
            return true;
        }
        let title = pane.conversation_title().to_lowercase();
        title.contains(&q)
            || pane.cwd.to_lowercase().contains(&q)
            || pane.display_agent().to_lowercase().contains(&q)
            || pane.address.to_lowercase().contains(&q)
    };

    let jump_map: HashMap<&str, usize> = if data.cmd_held {
        ordered_quick_jump_panes(data.snapshot, data.partition)
            .into_iter()
            .take(9)
            .enumerate()
            .map(|(i, p)| (p.id.as_str(), i + 1))
            .collect()
    } else {
        HashMap::new()
    };

    let make_flags = |pane: &HerdrPane| -> PaneRowFlags {
        let is_active = data.active_pane_id == Some(pane.id.as_str());
        PaneRowFlags {
            active: is_active,
            indented: false,
            show_address_tag: title_counts
                .get(&pane.conversation_title())
                .copied()
                .unwrap_or(0)
                > 1,
            pinned: data.pinned_panes.contains(&pane.id),
            muted: data.muted_panes.contains(&pane.id),
            unread: data.unread_panes.contains(&pane.id),
            has_draft: !is_active && data.draft_panes.contains(&pane.id),
            jump_num: jump_map.get(pane.id.as_str()).copied(),
            owned: data.partition.owned_panes.contains(&pane.id),
        }
    };

    // Pinned section (always visible at top of Chats; blocked pinned panes still also show in Needs you).
    let mut pinned_list: Vec<&HerdrPane> = data
        .snapshot
        .panes
        .iter()
        .filter(|p| {
            !data.partition.owned_panes.contains(&p.id)
                && data.pinned_panes.contains(&p.id)
                && pane_matches(p)
        })
        .collect();
    pinned_list.sort_by(|a, b| b.last_active_ms.cmp(&a.last_active_ms));
    let pinned_ids: HashSet<&str> = pinned_list.iter().map(|p| p.id.as_str()).collect();

    if !pinned_list.is_empty() {
        scroll_children
            .push("label-pinned", status_sublabel(tr(lang, "Pinned", "已置顶"), 6.0, th));
        for pane in &pinned_list {
            scroll_children.push(pane.id.clone(), render_pane_row(
                pane,
                PaneRowKind::of(pane),
                make_flags(pane),
                pane_anchor(pane),
                now_ms,
                lang,
                th,
                data.cb.on_select_pane.clone(),
                data.cb.on_toggle_pin_pane.clone(),
                data.cb.on_toggle_mute_pane.clone(),
                data.cb.on_open_pane_context.clone(),
                data.cb.on_close_pane.clone(),
            ));
        }
    }

    // Needs you (always prioritized at top after Pinned, matching Alma).
    let mut needs_you: Vec<&HerdrPane> = data
        .snapshot
        .panes
        .iter()
        .filter(|p| pane_needs_attention(p) && !pinned_ids.contains(p.id.as_str()) && pane_matches(p))
        .collect();
    needs_you.sort_by(|a, b| b.last_active_ms.cmp(&a.last_active_ms));
    let needs_ids: HashSet<&str> = needs_you.iter().map(|p| p.id.as_str()).collect();

    if !needs_you.is_empty() {
        scroll_children
            .push("label-needs-you", status_sublabel(tr(lang, "Needs you", "待处理"), 6.0, th));
        for pane in &needs_you {
            scroll_children.push(pane.id.clone(), render_pane_row(
                pane,
                PaneRowKind::NeedsYou,
                make_flags(pane),
                pane_anchor(pane),
                now_ms,
                lang,
                th,
                data.cb.on_select_pane.clone(),
                data.cb.on_toggle_pin_pane.clone(),
                data.cb.on_toggle_mute_pane.clone(),
                data.cb.on_open_pane_context.clone(),
                data.cb.on_close_pane.clone(),
            ));
        }
    }

    let mut rendered_rest = 0usize;
    if data.group_by_workspace {
        let mut by_ws: BTreeMap<usize, Vec<&HerdrPane>> = BTreeMap::new();
        for pane in &data.snapshot.panes {
            if data.partition.owned_panes.contains(&pane.id)
                || pinned_ids.contains(pane.id.as_str())
                || needs_ids.contains(pane.id.as_str())
                || !pane_matches(pane)
            {
                continue;
            }
            rendered_rest += 1;
            by_ws.entry(ws_rank(pane)).or_default().push(pane);
        }
        for (rank, mut panes) in by_ws {
            panes.sort_by(|a, b| b.last_active_ms.cmp(&a.last_active_ms));
            let ws_label = workspace_label_for_pane(panes[0]);
            scroll_children
                .push(format!("label-ws-{rank}"), status_sublabel(ws_label, 10.0, th));
            for pane in panes {
                let kind = if pane_is_working(pane) {
                    PaneRowKind::Working
                } else {
                    PaneRowKind::Settled
                };
                scroll_children.push(pane.id.clone(), render_pane_row(
                    pane,
                    kind,
                    make_flags(pane),
                    pane_anchor(pane),
                    now_ms,
                    lang,
                    th,
                    data.cb.on_select_pane.clone(),
                    data.cb.on_toggle_pin_pane.clone(),
                    data.cb.on_toggle_mute_pane.clone(),
                    data.cb.on_open_pane_context.clone(),
                    data.cb.on_close_pane.clone(),
                ));
            }
        }
    } else {
        let mut working: Vec<&HerdrPane> = data
            .snapshot
            .panes
            .iter()
            .filter(|p| {
                !data.partition.owned_panes.contains(&p.id)
                    && !pinned_ids.contains(p.id.as_str())
                    && !needs_ids.contains(p.id.as_str())
                    && pane_is_working(p)
                    && pane_matches(p)
            })
            .collect();
        working.sort_by(|a, b| b.last_active_ms.cmp(&a.last_active_ms));

        let mut settled_by_ws: BTreeMap<usize, Vec<&HerdrPane>> = BTreeMap::new();
        let mut settled_count = 0usize;
        for pane in &data.snapshot.panes {
            if data.partition.owned_panes.contains(&pane.id)
                || pinned_ids.contains(pane.id.as_str())
                || needs_ids.contains(pane.id.as_str())
                || pane_is_working(pane)
                || !pane_matches(pane)
            {
                continue;
            }
            settled_count += 1;
            settled_by_ws.entry(ws_rank(pane)).or_default().push(pane);
        }
        rendered_rest = working.len() + settled_count;

        if !working.is_empty() {
            scroll_children
                .push("label-working", status_sublabel(tr(lang, "Working", "运行中"), 10.0, th));
            for pane in &working {
                scroll_children.push(pane.id.clone(), render_pane_row(
                    pane,
                    PaneRowKind::Working,
                    make_flags(pane),
                    pane_anchor(pane),
                    now_ms,
                    lang,
                    th,
                    data.cb.on_select_pane.clone(),
                    data.cb.on_toggle_pin_pane.clone(),
                    data.cb.on_toggle_mute_pane.clone(),
                    data.cb.on_open_pane_context.clone(),
                    data.cb.on_close_pane.clone(),
                ));
            }
        }

        if settled_count > 0 {
            scroll_children
                .push("label-settled", status_sublabel(tr(lang, "Settled", "已完成"), 10.0, th));
            let show_ws_sublabels = data.selected_workspace.is_none() && ws_order.len() > 1;
            for mut panes in settled_by_ws.into_values() {
                panes.sort_by(|a, b| b.last_active_ms.cmp(&a.last_active_ms));
                if show_ws_sublabels {
                    let ws_label = workspace_label_for_pane(panes[0]);
                    scroll_children.push(
                        format!("label-ws-{ws_label}"),
                        div()
                            .px(px(14.0))
                            .pt(px(5.0))
                            .pb(px(2.0))
                            .text_size(px(11.0))
                            .text_color(with_alpha(th.muted_fg, 0.52))
                            .child(ws_label)
                            .into_any_element(),
                    );
                }
                for pane in panes {
                    scroll_children.push(pane.id.clone(), render_pane_row(
                        pane,
                        PaneRowKind::Settled,
                        make_flags(pane),
                        pane_anchor(pane),
                        now_ms,
                        lang,
                        th,
                        data.cb.on_select_pane.clone(),
                        data.cb.on_toggle_pin_pane.clone(),
                        data.cb.on_toggle_mute_pane.clone(),
                        data.cb.on_open_pane_context.clone(),
                        data.cb.on_close_pane.clone(),
                    ));
                }
            }
        }
    }

    if pinned_list.is_empty() && needs_you.is_empty() && rendered_rest == 0 {
        scroll_children.push(
            "empty",
            empty_hint(
                match &data.core {
                    Some(core) if !data.snapshot.online => core.text,
                    _ => tr(lang, "No conversations yet", "还没有会话"),
                },
                th,
            ),
        );
    }

    // The pill sits where the active row was last laid out and springs to where it moved.
    if !anchored.get() {
        data.active_row.set(None);
    }
    let active_pill = data.active_row.get().map(|(left, top)| {
        div()
            .key("sb-active-row")
            .absolute()
            .left(left)
            .right(px(8.0))
            .h(px(pill_h))
            .rounded(px(8.0))
            .bg(th.selected)
            .with_spring(
                "sb-active-pill",
                SpringAnimation::new(TAB_SPRING)
                    .to(f32::from(top))
                    .with_epsilon(0.25),
                |el, y| el.top(px(y)),
            )
    });
    let scroll_children: Vec<_> = scroll_children.into_rows(&content_origin).collect();
    let content_origin_probe = canvas(
        move |bounds, _, _| content_origin.set(bounds.origin),
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();

    // ---- MINIMAL BORDERLESS FOOTER ----
    let notice = |key: &str, mark: AnyElement, text: SharedString, detail: String| {
        div()
            .key(SharedString::from(key.to_string()))
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_size(px(11.0))
            .text_color(with_alpha(th.muted_fg, 0.8))
            .when(!detail.is_empty(), |d| {
                d.tooltip(detail_tooltip_view(text.clone(), Some(detail.into()), th))
            })
            .child(mark)
            .child(div().min_w_0().truncate().child(text))
    };
    let notice_action = |key: &'static str, label: &'static str, act: Arc<dyn Fn()>| {
        div()
            .key(key)
            .flex_shrink_0()
            .px(px(7.0))
            .py(px(2.0))
            .rounded(px(5.0))
            .bg(th.muted)
            .text_color(th.fg)
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(th.hover))
            .on_click(move |_, _, _| act())
            .child(label)
    };
    let footer_notice = match (data.core, data.update) {
        (Some(core), _) => {
            let mark = if core.busy {
                spinning_svg("icons/loader.svg", 11.0, th.muted_fg)
            } else {
                status_dot(terracotta_dot(th), 5.5).into_any_element()
            };
            let act = data.cb.on_core_action.clone();
            let action = core.action.map(|job| notice_action("sb-core-action", job.label(lang), act));
            Some(notice("sb-core", mark, core.text.into(), core.detail).children(action))
        }
        (None, Some(update)) => {
            let mark = svg_icon("icons/sparkles.svg", 11.0, th.muted_fg).into_any_element();
            let act = data.cb.on_update.clone();
            let action = update.action(lang).map(|label| notice_action("sb-update-action", label, act));
            let text = update.text(lang).unwrap_or_default();
            Some(notice("sb-update", mark, text.into(), String::new()).children(action))
        }
        (None, None) => None,
    };
    let footer = div()
        .h(px(40.0))
        .pl(px(9.25))
        .pr(px(14.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            sidebar_icon_btn("sb-settings-btn", "icons/settings.svg", false, th)
                .tooltip(tooltip_view(tr(lang, "Settings", "设置"), Some(Command::Settings.shortcut()), th))
                .on_click(move |_, _, _| on_settings()),
        )
        .children(footer_notice);

    // Subtle 5px interactive drag-to-resize edge strip along sidebar's right border.
    let resize_handle = div()
        .key("sb-resize-handle")
        .absolute()
        .top_0()
        .bottom_0()
        .right(px(-2.0))
        .w(px(5.0))
        .cursor(CursorStyle::ResizeLeftRight)
        .hover(move |s| s.bg(with_alpha(th.primary, 0.35)))
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            on_start_resize();
        });
    // Right-click context menu popover for a sidebar pane row (Alma `hds_menu` parity).
    let context_popover = data.exits.pane_menu.shown().map(|(menu, gone)| {
        let (pane, (cx_pos, cy_pos)) = (&menu.pane, menu.at);
        let pid_pin = pane.id.clone();
        let pid_mute = pane.id.clone();
        let pid_close = pane.id.clone();
        let folder_here = pane.local_folder().map(str::to_string);
        let cwd_copy = pane.cwd.clone();
        let (is_pinned, is_muted, is_unread) = (menu.pinned, menu.muted, menu.unread);
        let (on_unread, pid_unread) = (data.cb.on_toggle_unread.clone(), pane.id.clone());
        let on_pin = data.cb.on_toggle_pin_pane.clone();
        let on_mute = data.cb.on_toggle_mute_pane.clone();
        let on_reveal = data.cb.on_reveal_pane_folder.clone();
        let on_copy = data.cb.on_copy_pane_cwd.clone();
        let on_close = data.cb.on_close_pane.clone();
        let (on_archive, pid_archive) = (data.cb.on_archive_pane.clone(), pane.id.clone());
        // Only those of a bot are found again below it.
        let can_be_archived = menu.owner.is_some() && pane.ended.is_none();
        let (on_rename, pid_rename) = (data.cb.on_rename_pane.clone(), pane.id.clone());
        // Nothing keeps the name of one that has ended.
        let can_be_named = pane.ended.is_none();
        let (owned, owner) = (menu.owned, menu.owner.as_deref());
        let bot_rows: Vec<_> = data
            .bots
            .iter()
            .map(|bot| {
                let on_move = data.cb.on_move_pane.clone();
                let (pid, bot_id) = (pane.id.clone(), bot.id.clone());
                popover_menu_row(
                    SharedString::from(format!("sb-ctx-bot-{}", bot.id)),
                    "icons/bot.svg",
                    bot.name.clone(),
                    owner == Some(bot.id.as_str()),
                    th,
                )
                .flex_shrink_0()
                .on_click(move |_, _, _| on_move(pid.clone(), Some(bot_id.clone())))
            })
            .collect();
        let on_move_out = data.cb.on_move_pane.clone();
        let pid_out = pane.id.clone();

        let left = (cx_pos - 12.0).clamp(8.0, (width - 220.0).max(8.0));
        // Before anything was finished there is nothing to have read.
        let can_be_unread = pane.turns > 0 || is_unread;
        let menu_h = 116.0
            + if can_be_named { 31.0 } else { 0.0 }
            + if can_be_unread { 31.0 } else { 0.0 }
            + if pane.cwd.is_empty() { 0.0 } else { 41.0 }
            + if folder_here.is_some() { 31.0 } else { 0.0 }
            + if bot_rows.is_empty() { 0.0 } else { 36.0 + 30.0 * bot_rows.len().min(5) as f32 }
            + if owned { 31.0 } else { 0.0 }
            + if can_be_archived { 31.0 } else { 0.0 };
        // The sidebar cuts off what is below it, and has a gap above and below.
        let room = data.viewport_h - 2.0 * (data.cfg.pane_gap as f32).min(16.0);
        let top = (cy_pos - 8.0).min(room - menu_h - 8.0).max(48.0);
        let card = floating(div().key("sb-ctx-popover"), 12.0, th)
            .occlude()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .w(px(214.0))
            .p(px(5.0))
            .flex()
            .flex_col()
            .gap(px(1.0))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                popover_menu_row(
                    "sb-ctx-pin",
                    "icons/pin.svg",
                    if is_pinned {
                        tr(lang, "Unpin", "取消置顶")
                    } else {
                        tr(lang, "Pin to top", "置顶会话")
                    },
                    is_pinned,
                    th,
                )
                .on_click(move |_, _, _| on_pin(pid_pin.clone())),
            )
            .when(can_be_named, |d| {
                d.child(
                    popover_menu_row(
                        "sb-ctx-rename",
                        "icons/pencil.svg",
                        tr(lang, "Rename…", "改名…"),
                        false,
                        th,
                    )
                    .on_click(move |_, _, _| on_rename(pid_rename.clone())),
                )
            })
            .when(can_be_unread, |d| {
                d.child(
                    popover_menu_row(
                        "sb-ctx-unread",
                        "icons/check-circle.svg",
                        if is_unread {
                            tr(lang, "Mark as read", "标为已读")
                        } else {
                            tr(lang, "Mark as unread", "标为未读")
                        },
                        false,
                        th,
                    )
                    .on_click(move |_, _, _| on_unread(pid_unread.clone())),
                )
            })
            .child(
                popover_menu_row(
                    "sb-ctx-mute",
                    "icons/bell-off.svg",
                    if is_muted {
                        tr(lang, "Unmute notifications", "取消静音")
                    } else {
                        tr(lang, "Mute notifications", "静音通知")
                    },
                    is_muted,
                    th,
                )
                .on_click(move |_, _, _| on_mute(pid_mute.clone())),
            )
            .when(!cwd_copy.is_empty(), |d| {
                d.child(menu_sep(th))
                .children(folder_here.map(|folder| {
                    popover_menu_row(
                        "sb-ctx-reveal",
                        "icons/external-link.svg",
                        tr(lang, "Reveal in Finder", "在访达中显示"),
                        false,
                        th,
                    )
                    .on_click(move |_, _, _| on_reveal(folder.clone()))
                }))
                .child(
                    popover_menu_row(
                        "sb-ctx-copy",
                        "icons/copy.svg",
                        tr(lang, "Copy folder path", "复制工作目录"),
                        false,
                        th,
                    )
                    .on_click(move |_, _, _| on_copy(cwd_copy.clone())),
                )
            })
            .when(!bot_rows.is_empty(), |d| {
                d.child(menu_sep(th))
                .child(
                    div()
                        .px(px(9.0))
                        .pt(px(3.0))
                        .pb(px(3.0))
                        .text_size(px(11.0))
                        .text_color(with_alpha(th.muted_fg, 0.75))
                        .child(tr(lang, "Move to bot", "移到机器人")),
                )
                .child(
                    div()
                        .key("sb-ctx-bots")
                        .max_h(px(150.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .children(bot_rows),
                )
            })
            .when(owned, |d| {
                d.child(
                    popover_menu_row(
                        "sb-ctx-out",
                        "icons/message-square.svg",
                        tr(lang, "Move to Chats", "移回会话"),
                        false,
                        th,
                    )
                    .on_click(move |_, _, _| on_move_out(pid_out.clone(), None)),
                )
            })
            .child(menu_sep(th))
            .when(can_be_archived, |d| {
                d.child(
                    popover_menu_row(
                        "sb-ctx-archive",
                        "icons/archive.svg",
                        tr(lang, "Archive", "归档"),
                        false,
                        th,
                    )
                    .on_click(move |_, _, _| on_archive(pid_archive.clone())),
                )
            })
            .child(
                danger_menu_row("sb-ctx-close", th)
                    .on_click(move |_, _, _| on_close(pid_close.clone()))
                    .child(svg_icon("icons/x.svg", 14.0, th.danger))
                    .child(tr(lang, "Close session", "关闭会话")),
            );
        div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .child(come_and_go("sb-ctx-pop-anim", gone, 4.0, card))
    });

    div()
        .relative()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .border_r_1()
        .border_color(with_alpha(th.divider, 0.55))
        .child(header)
        .child(search_bar)
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .key("sb-main-scroll")
                        .track_scroll(&data.scroll_handle)
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(
                            div()
                                .relative()
                                .w_full()
                                .pb(px(12.0))
                                .child(content_origin_probe)
                                .children(active_pill)
                                .children(scroll_children),
                        ),
                )
                .children(render_overlay_scrollbar(&data.scroll_handle, th)),
        )
        .child(footer)
        .children(context_popover)
        .child(resize_handle)
}

/// What a session is up to, the most pressing first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum PaneRowKind {
    NeedsYou,
    Working,
    Settled,
}

impl PaneRowKind {
    fn of(pane: &HerdrPane) -> Self {
        if pane_needs_attention(pane) {
            Self::NeedsYou
        } else if pane_is_working(pane) {
            Self::Working
        } else {
            Self::Settled
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct PaneRowFlags {
    active: bool,
    indented: bool,
    show_address_tag: bool,
    pinned: bool,
    muted: bool,
    unread: bool,
    has_draft: bool,
    jump_num: Option<usize>,
    /// It is one of a bot's.
    owned: bool,
}

#[allow(clippy::too_many_arguments)]
fn render_pane_row(
    pane: &HerdrPane,
    kind: PaneRowKind,
    flags: PaneRowFlags,
    anchor: Option<AnyElement>,
    now_ms: i64,
    lang: Lang,
    th: KarasTheme,
    on_select: Arc<dyn Fn(String) + 'static>,
    on_toggle_pin: Arc<dyn Fn(String) + 'static>,
    on_toggle_mute: Arc<dyn Fn(String) + 'static>,
    on_open_context: Arc<dyn Fn(String, f32, f32) + 'static>,
    on_close: Arc<dyn Fn(String) + 'static>,
) -> AnyElement {
    let pid = pane.id.clone();
    let pid_pin = pane.id.clone();
    let pid_mute = pane.id.clone();
    let pid_ctx = pane.id.clone();
    let pid_close = pane.id.clone();
    let grp_name = SharedString::from(format!("sb-row-grp-{}", pane.id));
    let grp_trailing = grp_name.clone();
    let grp_actions = grp_name.clone();
    let agent = pane.display_agent();
    let title = pane.conversation_title();
    let addr_suffix =
        (flags.show_address_tag && !pane.address.is_empty()).then(|| pane.address.clone());
    let is_dim = kind == PaneRowKind::Working && !flags.active;
    // The row cuts its title off and has no room for where the session runs.
    let row_detail = (!pane.cwd.is_empty()).then(|| {
        let home = std::env::var("HOME").unwrap_or_default();
        let cwd = match (pane.machine(), pane.cwd.strip_prefix(&home)) {
            (Some(machine), _) => format!("{machine}:{}", pane.cwd),
            (None, Some(rest)) if !home.is_empty() => format!("~{rest}"),
            _ => pane.cwd.clone(),
        };
        let error: String = pane.error.chars().take(240).collect();
        let gap = if error.is_empty() { "" } else { "\n" };
        SharedString::from(format!("{error}{gap}{agent} · {cwd}"))
    });

    let title_color = if flags.active || flags.unread {
        th.fg
    } else if kind == PaneRowKind::NeedsYou {
        with_alpha(th.fg, 0.90)
    } else if is_dim {
        with_alpha(th.fg, 0.54)
    } else {
        with_alpha(th.fg, 0.74)
    };

    let trailing: AnyElement = if let Some(num) = flags.jump_num {
        div()
            .px(px(5.0))
            .py(px(1.0))
            .rounded(px(4.5))
            .bg(with_alpha(th.primary, 0.16))
            .border_1()
            .border_color(with_alpha(th.primary, 0.40))
            .text_size(px(10.5))
            .font_family("JetBrainsMono Nerd Font Mono")
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(th.primary)
            .child(format!("⌘{num}"))
            .into_any_element()
    } else {
        match kind {
        PaneRowKind::NeedsYou => {
            let label = if !pane.error.is_empty() {
                tr(lang, "Error", "出错")
            } else if pane.blocked_kind.eq_ignore_ascii_case("approval")
                || pane.blocked_kind.eq_ignore_ascii_case("question")
            {
                tr(lang, "Needs input", "待回复")
            } else {
                tr(lang, "Waiting", "等待中")
            };
            div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .flex_shrink_0()
                .child(status_dot(
                    if pane.error.is_empty() { terracotta_dot(th) } else { th.danger },
                    6.0,
                ))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(with_alpha(th.muted_fg, 0.85))
                        .whitespace_nowrap()
                        .child(label),
                )
                .into_any_element()
        }
        PaneRowKind::Working => div()
            .flex_shrink_0()
            .child(spinning_svg("icons/loader.svg", 12.5, with_alpha(th.muted_fg, 0.72)))
            .into_any_element(),
        PaneRowKind::Settled => {
            let rel = format_relative_time(pane.last_active_ms, now_ms, &Local, lang);
            div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .flex_shrink_0()
                .when(flags.unread, |d| d.child(status_dot(th.primary, 6.0)))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(with_alpha(th.muted_fg, 0.55))
                        .whitespace_nowrap()
                        .child(rel),
                )
                .into_any_element()
        }
        }
    };
    let dragged = DraggedSession {
        pane_id: pane.id.clone(),
        agent: agent.to_string(),
        title: title.clone().into(),
        owned: flags.owned,
        theme: th,
    };
    let color_mark = flags.active || kind == PaneRowKind::NeedsYou;

    div()
        .key(SharedString::from(format!(
            "sb-{}-{}",
            match kind {
                PaneRowKind::NeedsYou => "need",
                PaneRowKind::Working => "work",
                PaneRowKind::Settled => "pane",
            },
            pane.id
        )))
        .group(grp_name)
        .relative()
        .mx(px(8.0))
        .ml(px(if flags.indented { 22.0 } else { 8.0 }))
        .h(px(PANE_ROW_H))
        .px(px(8.0))
        .rounded(px(8.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .cursor(CursorStyle::PointingHand)
        .bg(if flags.active && anchor.is_none() {
            th.selected
        } else {
            hsla(0.0, 0.0, 0.0, 0.0)
        })
        .when(!flags.active, |d| {
            d.child(HoverFade::new(
                SharedString::from(format!("sb-row-hover-{}", pane.id)),
                th.hover,
                8.0,
            ))
        })
        .on_drag(dragged, |d, _, _, cx| cx.new(|_| d.clone()))
        .children(anchor)
        .active(|s| s.opacity(0.74))
        .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
            cx.stop_propagation();
            on_open_context(
                pid_ctx.clone(),
                f32::from(ev.position.x),
                f32::from(ev.position.y),
            );
        })
        .on_click(move |_, _, _| on_select(pid.clone()))
        .tooltip(detail_tooltip_view(title.clone().into(), row_detail, th))
        .child(
            div()
                .w(px(20.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(render_agent_mark(agent, color_mark, 14.5, th)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(5.0))
                .overflow_hidden()
                .child(
                    div()
                        .min_w_0()
                        .flex_shrink(1.0)
                        .text_size(px(13.0))
                        // Only unread is bold, so bold means news. The open one has its highlight.
                        .font_weight(if flags.unread {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(title_color)
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(title),
                )
                .when(flags.muted, |d| {
                    d.child(svg_icon(
                        "icons/bell-off.svg",
                        10.5,
                        with_alpha(th.muted_fg, 0.45),
                    ))
                })
                .when(flags.has_draft, |d| {
                    d.child(svg_icon(
                        "icons/pencil.svg",
                        10.5,
                        with_alpha(th.muted_fg, 0.65),
                    ))
                })
                .when_some(addr_suffix, |d, addr| {
                    d.child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(11.0))
                            .font_family("JetBrainsMono Nerd Font Mono")
                            .text_color(with_alpha(th.muted_fg, 0.5))
                            .child(addr),
                    )
                }),
        )
        .child(
            div()
                .key(SharedString::from(format!("sb-pane-trailing-{}", pane.id)))
                .flex_shrink_0()
                // As wide as the actions that take its place, so the title ends before them.
                .group_hover(grp_trailing, |s| s.opacity(0.0).min_w(px(58.0)))
                .child(trailing),
        )
        .child(
            // Without an id it has no hover state, so hovering the row wouldn't redraw it.
            div()
                .key(SharedString::from(format!("sb-pane-actions-{}", pane.id)))
                .absolute()
                .right(px(4.0))
                .flex()
                .items_center()
                .gap(px(1.0))
                .opacity(0.0)
                .group_hover(grp_actions, |s| s.opacity(1.0))
                .child(
                    div()
                        .key(SharedString::from(format!("sb-pane-pin-{}", pane.id)))
                        .size(px(20.0))
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(move |s| s.bg(with_alpha(th.fg, 0.12)))
                        .tooltip(tooltip_view(
                            if flags.pinned {
                                tr(lang, "Unpin", "取消置顶")
                            } else {
                                tr(lang, "Pin to top", "置顶会话")
                            },
                            None,
                            th,
                        ))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            on_toggle_pin(pid_pin.clone());
                        })
                        .child(svg_icon(
                            "icons/pin.svg",
                            11.0,
                            if flags.pinned { th.primary } else { th.muted_fg },
                        )),
                )
                .child(
                    div()
                        .key(SharedString::from(format!("sb-pane-mute-{}", pane.id)))
                        .size(px(20.0))
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(move |s| s.bg(with_alpha(th.fg, 0.12)))
                        .tooltip(tooltip_view(
                            if flags.muted {
                                tr(lang, "Unmute notifications", "取消静音")
                            } else {
                                tr(lang, "Mute notifications", "静音通知")
                            },
                            None,
                            th,
                        ))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            on_toggle_mute(pid_mute.clone());
                        })
                        .child(svg_icon(
                            "icons/bell-off.svg",
                            11.0,
                            if flags.muted {
                                terracotta_dot(th)
                            } else {
                                th.muted_fg
                            },
                        )),
                )
                .child(
                    div()
                        .key(SharedString::from(format!("sb-pane-x-{}", pane.id)))
                        .size(px(20.0))
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(move |s| s.bg(with_alpha(th.danger, 0.22)))
                        .tooltip(tooltip_view(tr(lang, "Close session", "关闭会话"), None, th))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            on_close(pid_close.clone());
                        })
                        .child(svg_icon("icons/x.svg", 11.5, th.muted_fg)),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_pane(id: &str, title: &str, status: &str, blocked: &str, ts: i64) -> HerdrPane {
        HerdrPane {
            id: id.to_string(),
            address: id.to_string(),
            title: title.to_string(),
            status: status.to_string(),
            blocked_kind: blocked.to_string(),
            last_active_ms: ts,
            ..Default::default()
        }
    }

    #[test]
    fn quick_jump_orders_needs_you_then_working_then_settled() {
        let snap = HerdrSnapshot {
            online: true,
            panes: vec![
                mk_pane("t1", "idle-recent", "idle", "", 900),
                mk_pane("t2", "blocked-old", "blocked", "approval", 500),
                mk_pane("t3", "waiting-newer", "waiting", "question", 700),
                mk_pane("t4", "working-mid", "working", "", 600),
            ],
            ..Default::default()
        };
        let ordered = ordered_quick_jump_panes(&snap, &BotPartition::default());
        let ids: Vec<&str> = ordered.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["t3", "t2", "t4", "t1"]);
    }

    #[test]
    fn times_of_the_last_day_are_shown_by_the_local_clock() {
        let shown = |raw: &str, lang| {
            let at = chrono::DateTime::parse_from_rfc3339(raw).unwrap();
            let ts = at.timestamp_millis();
            format_relative_time(ts, ts + 2 * 3_600_000, at.offset(), lang)
        };
        assert_eq!(shown("2026-12-27T17:42:18+08:00", Lang::Zh), "17:42");
        assert_eq!(shown("2026-12-27T17:42:18+08:00", Lang::En), "5:42 PM");
        assert_eq!(shown("2026-12-27T00:05:00-05:00", Lang::Zh), "00:05");
        assert_eq!(shown("2026-12-27T00:05:00-05:00", Lang::En), "12:05 AM");
        assert_eq!(shown("2026-12-27T12:30:00+05:30", Lang::En), "12:30 PM");
    }

    #[test]
    fn needs_attention_detects_blocked_kind_and_waiting_status() {
        assert!(pane_needs_attention(&mk_pane("a", "x", "idle", "approval", 1)));
        assert!(pane_needs_attention(&mk_pane("b", "x", "waiting", "", 1)));
        assert!(pane_needs_attention(&mk_pane("c", "x", "blocked", "", 1)));
        assert!(!pane_needs_attention(&mk_pane("d", "x", "working", "", 1)));
        assert!(!pane_needs_attention(&mk_pane("e", "x", "idle", "", 1)));
        let mut failed = mk_pane("f", "x", "done", "", 1);
        failed.error = "connection lost".into();
        assert!(pane_needs_attention(&failed) && !pane_is_working(&failed));
    }
}
