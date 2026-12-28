//! Native GPUI Karas Sidebar — Alma-inspired serenity with Karas `Bots` + `Chats` modules:
//! - Frameless top bar (macOS traffic-light clearance + 3 uniform 28x28 ghost icon buttons)
//! - Clean host row + interactive Alma `More` popover (New session, Mark all read, Unread only, Group by status/workspace, Reconnect, Settings)
//! - Module 1: `Bots` (flat 32px rows, crisp circular avatars, nested workers, hover-only edit)
//! - Module 2: `Chats` (wrapping workspace filter chips + `Pinned` / `Needs you` / `Working` / `Settled` flat rows, unread bold+dot, muted bell, draft pencil, hover Pin/Mute/Close actions)
//! - Smooth drag-to-resize right edge handle + minimal borderless footer

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{
    AnyElement, CursorStyle, Div, Entity, FontWeight, Hsla, ImageSource, MouseButton, SharedString,
    div, hsla, img, prelude::*, px,
};
use karas_core::config::KarasConfig;
use karas_core::herdr::{HerdrPane, HerdrSnapshot};
use karas_core::i18n::{Lang, tr};
use karas_core::workspace::{BotPartition, KarasBot};
use crate::components::{KarasTextInput, agent_mark, status_dot, svg_icon};
use crate::image_cache::load_data_url_image;
use crate::motion::{
    popover_entrance, render_overlay_scrollbar, rise_in, rotating_chevron, spinning_svg,
    tooltip_view,
};
use crate::theme::{KarasTheme, hex_to_hsla, with_alpha};
pub struct SidebarCallbacks {
    pub on_collapse: Arc<dyn Fn() + 'static>,
    pub on_toggle_search: Arc<dyn Fn() + 'static>,
    pub on_toggle_more_menu: Arc<dyn Fn() + 'static>,
    pub on_toggle_unread_only: Arc<dyn Fn() + 'static>,
    pub on_toggle_group_by_workspace: Arc<dyn Fn() + 'static>,
    pub on_mark_all_read: Arc<dyn Fn() + 'static>,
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
    pub on_reveal_pane_folder: Arc<dyn Fn(String) + 'static>,
    pub on_copy_pane_cwd: Arc<dyn Fn(String) + 'static>,
    pub on_open_pane_context: Arc<dyn Fn(String, f32, f32) + 'static>,
    pub on_close_pane: Arc<dyn Fn(String) + 'static>,
    pub on_new_chat: Arc<dyn Fn(String) + 'static>,
    pub on_open_settings: Arc<dyn Fn() + 'static>,
    pub on_reconnect_herdr: Arc<dyn Fn() + 'static>,
    pub on_start_resize: Arc<dyn Fn() + 'static>,
}

pub struct SidebarViewData<'a> {
    pub cfg: &'a KarasConfig,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub snapshot: &'a HerdrSnapshot,
    pub bots: &'a [KarasBot],
    pub partition: &'a BotPartition,
    pub active_pane_id: Option<&'a str>,
    pub active_bot_id: Option<&'a str>,
    pub selected_workspace: Option<&'a str>,
    pub search_open: bool,
    pub search_query: &'a str,
    pub search_input: Entity<KarasTextInput>,
    pub more_menu_open: bool,
    pub unread_only: bool,
    pub group_by_workspace: bool,
    pub cmd_held: bool,
    pub context_menu: Option<(&'a str, f32, f32)>,
    pub pinned_panes: &'a HashSet<String>,
    pub muted_panes: &'a HashSet<String>,
    pub unread_panes: &'a HashSet<String>,
    pub draft_panes: &'a HashSet<String>,
    pub bots_collapsed: bool,
    pub expanded_bots: &'a HashSet<String>,
    pub scroll_handle: gpui::ScrollHandle,
    pub cb: SidebarCallbacks,
}

pub fn pane_needs_attention(pane: &HerdrPane) -> bool {
    !pane.blocked_kind.is_empty() || pane.status == "blocked" || pane.status == "waiting"
}

pub fn pane_is_working(pane: &HerdrPane) -> bool {
    !pane_needs_attention(pane) && (pane.status == "working" || pane.status == "running")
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

fn format_relative_time(ts_ms: i64, now_ms: i64, lang: Lang) -> String {
    if ts_ms <= 0 {
        return String::new();
    }
    let diff_secs = ((now_ms - ts_ms) / 1000).max(0);
    if diff_secs < 60 {
        tr(lang, "Now", "刚刚").to_string()
    } else if diff_secs < 3600 {
        format!("{}m", diff_secs / 60)
    } else if diff_secs < 86_400 {
        let total_mins = (ts_ms / 60_000).rem_euclid(24 * 60);
        let h24 = (total_mins / 60) as u32;
        let m = (total_mins % 60) as u32;
        if lang == Lang::Zh {
            format!("{h24:02}:{m:02}")
        } else {
            let (h12, suffix) = match h24 {
                0 => (12, "AM"),
                1..=11 => (h24, "AM"),
                12 => (12, "PM"),
                _ => (h24 - 12, "PM"),
            };
            format!("{h12}:{m:02} {suffix}")
        }
    } else if diff_secs < 172_800 {
        tr(lang, "Yesterday", "昨天").to_string()
    } else {
        format!("{}d", diff_secs / 86_400)
    }
}

/// Unified borderless 28x28 ghost icon button shared across sidebar & chat chrome.
fn sidebar_icon_btn(
    id: &'static str,
    icon: &'static str,
    active: bool,
    th: KarasTheme,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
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

pub fn render_bot_avatar(bot: &KarasBot, size_px: f32, th: KarasTheme) -> AnyElement {
    let accent = if !bot.color.is_empty() {
        hex_to_hsla(&bot.color)
    } else {
        th.primary
    };
    let img_source = [&bot.avatar, &bot.image]
        .into_iter()
        .find(|s| s.starts_with("data:image/"))
        .map(String::as_str);
    if let Some(data_url) = img_source
        && let Some(cached) = load_data_url_image(data_url)
    {
        return div()
            .size(px(size_px))
            .rounded_full()
            .overflow_hidden()
            .flex_shrink_0()
            .child(
                img(ImageSource::Render(cached.render))
                    .size(px(size_px))
                    .rounded_full()
                    .object_fit(gpui::ObjectFit::Cover),
            )
            .into_any_element();
    }
    let is_short_glyph = |s: &str| {
        !s.is_empty()
            && !s.starts_with("data:")
            && !s.starts_with("http")
            && !s.contains('/')
            && s.chars().count() <= 4
    };
    let glyph = if is_short_glyph(&bot.image) {
        bot.image.clone()
    } else if is_short_glyph(&bot.mascot) {
        bot.mascot.clone()
    } else {
        bot.name
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "B".to_string())
    };
    div()
        .size(px(size_px))
        .rounded_full()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .bg(with_alpha(accent, 0.16))
        .text_size(px((size_px * 0.52).max(10.0)))
        .font_weight(FontWeight::MEDIUM)
        .text_color(th.fg)
        .child(glyph)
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
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    checked: bool,
    th: KarasTheme,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .h(px(28.0))
        .px(px(8.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.bg(th.hover))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(7.0))
                .child(svg_icon(icon, 13.0, th.muted_fg))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(th.fg)
                        .whitespace_nowrap()
                        .child(label),
                ),
        )
        .when(checked, |d| d.child(svg_icon("icons/check.svg", 12.0, th.primary)))
}

pub fn render_sidebar(data: SidebarViewData<'_>) -> Div {
    let th = data.theme;
    let lang = data.lang;
    let width = (data.cfg.sidebar.width as f32).clamp(210.0, 380.0);
    let bg = th.sidebar_fill(data.cfg);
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
    let on_collapse = data.cb.on_collapse.clone();
    let on_new_top = data.cb.on_new_chat.clone();
    let on_new_chats = data.cb.on_new_chat.clone();
    let on_new_menu = data.cb.on_new_chat.clone();
    let on_reconnect = data.cb.on_reconnect_herdr.clone();
    let on_reconnect_menu = data.cb.on_reconnect_herdr.clone();
    let on_settings = data.cb.on_open_settings.clone();
    let on_settings_menu = data.cb.on_open_settings.clone();
    let on_more = data.cb.on_toggle_more_menu.clone();
    let on_unread_only = data.cb.on_toggle_unread_only.clone();
    let on_group_toggle = data.cb.on_toggle_group_by_workspace.clone();
    let on_mark_all = data.cb.on_mark_all_read.clone();
    let on_start_resize = data.cb.on_start_resize.clone();

    let default_cwd = data
        .selected_workspace
        .and_then(|ws_sel| {
            data.snapshot
                .workspaces
                .iter()
                .find(|w| w.label == ws_sel || w.folder == ws_sel)
                .map(|w| w.folder.clone())
        })
        .or_else(|| data.snapshot.workspaces.first().map(|w| w.folder.clone()))
        .or_else(|| data.snapshot.panes.first().map(|p| p.cwd.clone()))
        .unwrap_or_default();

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
                    sidebar_icon_btn("sb-collapse-btn", "icons/panel-left.svg", false, th)
                        .tooltip(tooltip_view(
                            tr(lang, "Toggle sidebar", "收起侧边栏"),
                            Some("⌘B"),
                            th,
                        ))
                        .on_click(move |_, _, _| on_collapse()),
                )
                .child(
                    sidebar_icon_btn("sb-search-btn", "icons/search.svg", data.search_open, th)
                        .tooltip(tooltip_view(
                            tr(lang, "Search sessions", "搜索会话"),
                            Some("⌘K"),
                            th,
                        ))
                        .on_click(move |_, _, _| on_search()),
                )
                .child(
                    sidebar_icon_btn("sb-new-chat-btn", "icons/square-pen.svg", false, th)
                        .tooltip(tooltip_view(
                            tr(lang, "New session", "新建会话"),
                            Some("⌘N"),
                            th,
                        ))
                        .on_click({
                            let cwd = default_cwd.clone();
                            move |_, _, _| on_new_top(cwd.clone())
                        }),
                ),
        );

    // Alma `More` Popover anchored cleanly upward above the footer's `…` button.
    let more_popover = data.more_menu_open.then(|| {
        let cwd_menu = default_cwd.clone();
        let has_unread = !data.unread_panes.is_empty();
        let card = div()
            .id("sb-more-popover")
            .w(px(194.0))
            .p(px(5.0))
            .rounded(px(10.0))
            .bg(th.popover)
            .border_1()
            .border_color(with_alpha(th.border, 0.85))
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(1.0))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                popover_menu_row(
                    "sb-pop-new",
                    "icons/plus.svg",
                    tr(lang, "New session…", "新建会话…"),
                    false,
                    th,
                )
                .on_click(move |_, _, _| on_new_menu(cwd_menu.clone())),
            )
            .when(has_unread, |d| {
                d.child(
                    popover_menu_row(
                        "sb-pop-mark-read",
                        "icons/check-circle.svg",
                        tr(lang, "Mark all read", "全部标为已读"),
                        false,
                        th,
                    )
                    .on_click(move |_, _, _| on_mark_all()),
                )
            })
            .child(
                div()
                    .h(px(1.0))
                    .my(px(3.0))
                    .mx(px(4.0))
                    .bg(with_alpha(th.divider, 0.65)),
            )
            .child(
                popover_menu_row(
                    "sb-pop-unread",
                    "icons/sparkles.svg",
                    tr(lang, "Unread only", "仅看未读"),
                    data.unread_only,
                    th,
                )
                .on_click(move |_, _, _| on_unread_only()),
            )
            .child(
                popover_menu_row(
                    "sb-pop-group",
                    "icons/folder.svg",
                    if data.group_by_workspace {
                        tr(lang, "Group by status", "按状态分组")
                    } else {
                        tr(lang, "Group by workspace", "按工作区分组")
                    },
                    data.group_by_workspace,
                    th,
                )
                .on_click(move |_, _, _| on_group_toggle()),
            )
            .child(
                div()
                    .h(px(1.0))
                    .my(px(3.0))
                    .mx(px(4.0))
                    .bg(with_alpha(th.divider, 0.65)),
            )
            .child(
                popover_menu_row(
                    "sb-pop-reconnect",
                    "icons/refresh-cw.svg",
                    tr(lang, "Reconnect", "重新连接"),
                    false,
                    th,
                )
                .on_click(move |_, _, _| on_reconnect_menu()),
            )
            .child(
                popover_menu_row(
                    "sb-pop-settings",
                    "icons/settings.svg",
                    tr(lang, "Settings…", "设置…"),
                    false,
                    th,
                )
                .on_click(move |_, _, _| on_settings_menu()),
            );
        div()
            .absolute()
            .bottom(px(44.0))
            .left(px(10.0))
            .child(popover_entrance("sb-more-pop-anim", card))
    });

    // Optional live search filter bar (recessed borderless pill).
    let search_bar = data.search_open.then(|| {
        rise_in(
            "sb-search-rise",
            -4.0,
            160,
            div()
                .px(px(8.0))
                .pb(px(8.0))
                .child(
                    div()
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
                        .child(div().flex_1().min_w_0().child(data.search_input.clone())),
                ),
        )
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

    let mut scroll_children: Vec<AnyElement> = Vec::new();

    // =========================================================================
    // MODULE 1: BOTS (Alma-grade flat rows, circular avatars, hover-only edit)
    // =========================================================================
    let on_toggle_bots = data.cb.on_toggle_bots_section.clone();
    let on_new_bot = data.cb.on_new_bot.clone();
    let on_new_bot_empty = data.cb.on_new_bot.clone();
    let visible_bots: Vec<&KarasBot> = data
        .bots
        .iter()
        .filter(|b| q.is_empty() || b.name.to_lowercase().contains(&q))
        .collect();

    scroll_children.push(
        div()
            .pl(px(16.0))
            .pr(px(10.25))
            .pt(px(6.0))
            .pb(px(4.0))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .id("sb-bots-toggle")
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .cursor(CursorStyle::PointingHand)
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(with_alpha(th.muted_fg, 0.80))
                    .hover(move |s| s.text_color(th.fg))
                    .active(|s| s.opacity(0.70))
                    .on_click(move |_, _, _| on_toggle_bots())
                    .child(tr(lang, "Bots", "机器人"))
                    .child(rotating_chevron(
                        "sb-bots-chev",
                        !data.bots_collapsed,
                        10.5,
                        with_alpha(th.muted_fg, 0.52),
                    )),
            )
            .child(
                div()
                    .id("sb-new-bot-btn")
                    .size(px(24.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
                    .active(|s| s.opacity(0.68))
                    .tooltip(tooltip_view(tr(lang, "New bot", "新建机器人"), None, th))
                    .on_click(move |_, _, _| on_new_bot())
                    .child(svg_icon(
                        "icons/plus.svg",
                        12.5,
                        with_alpha(th.muted_fg, 0.72),
                    )),
            )
            .into_any_element(),
    );

    if !data.bots_collapsed {
        if visible_bots.is_empty() {
            scroll_children.push(
                div()
                    .id("sb-bot-empty-new")
                    .mx(px(8.0))
                    .h(px(32.0))
                    .px(px(8.0))
                    .rounded(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
                    .on_click(move |_, _, _| on_new_bot_empty())
                    .child(svg_icon("icons/plus.svg", 13.5, with_alpha(th.muted_fg, 0.7)))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(with_alpha(th.muted_fg, 0.75))
                            .child(tr(lang, "New bot", "新建机器人")),
                    )
                    .into_any_element(),
            );
        } else {
            for bot in visible_bots {
                let bot_id = bot.id.clone();
                let bot_id_edit = bot.id.clone();
                let bot_id_exp = bot.id.clone();
                let bot_id_worker = bot.id.clone();
                let grp_name = SharedString::from(format!("sb-bot-grp-{}", bot.id));
                let grp_worker = grp_name.clone();
                let grp_edit = grp_name.clone();
                let is_active = data.active_bot_id == Some(bot.id.as_str());
                let home_working = data
                    .partition
                    .home_pane_by_bot
                    .get(&bot.id)
                    .and_then(|pid| pane_map.get(pid.as_str()))
                    .map(|p| pane_is_working(p))
                    .unwrap_or(false);
                let workers = data
                    .partition
                    .worker_panes_by_bot
                    .get(&bot.id)
                    .map(|v| v.as_slice())
                    .unwrap_or(&[]);
                let expanded = data.expanded_bots.contains(&bot.id);
                let on_sel_bot = data.cb.on_select_bot.clone();
                let on_edit_bot = data.cb.on_edit_bot.clone();
                let on_exp_bot = data.cb.on_toggle_bot_expand.clone();
                let on_new_worker = data.cb.on_new_bot_worker.clone();

                scroll_children.push(
                    div()
                        .id(SharedString::from(format!("sb-bot-{}", bot.id)))
                        .group(grp_name)
                        .mx(px(8.0))
                        .h(px(32.0))
                        .px(px(8.0))
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .cursor(CursorStyle::PointingHand)
                        .bg(if is_active {
                            th.selected
                        } else {
                            hsla(0.0, 0.0, 0.0, 0.0)
                        })
                        .hover(move |s| s.bg(th.hover))
                        .active(|s| s.opacity(0.74))
                        .on_click(move |_, _, _| on_sel_bot(bot_id.clone()))
                        .child(
                            div()
                                .w(px(20.0))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(render_bot_avatar(bot, 18.0, th)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(13.0))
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
                        .when(home_working, |d| {
                            d.child(spinning_svg(
                                SharedString::from(format!("sb-bot-spin-{}", bot.id)),
                                "icons/loader.svg",
                                11.5,
                                with_alpha(th.muted_fg, 0.72),
                            ))
                        })
                        .child(
                            div()
                                .id(SharedString::from(format!("sb-bot-neww-{}", bot.id)))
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
                                .id(SharedString::from(format!("sb-bot-edit-{}", bot.id)))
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
                        )
                        .when(!workers.is_empty(), |d| {
                            d.child(
                                div()
                                    .id(SharedString::from(format!("sb-bot-exp-{}", bot.id)))
                                    .pl(px(5.0))
                                    .pr(px(0.0))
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
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .font_family("JetBrainsMono Nerd Font Mono")
                                            .text_color(with_alpha(th.muted_fg, 0.65))
                                            .child(format!("{}", workers.len())),
                                    )
                                    .child(rotating_chevron(
                                        SharedString::from(format!("sb-bot-chev-{}", bot.id)),
                                        expanded,
                                        10.5,
                                        with_alpha(th.muted_fg, 0.65),
                                    )),
                            )
                        })
                        .into_any_element(),
                );

                if expanded {
                    for wid in workers {
                        if let Some(wp) = pane_map.get(wid.as_str()) {
                            let is_w_active = data.active_pane_id == Some(wp.id.as_str());
                            let show_addr = title_counts
                                .get(&wp.conversation_title())
                                .copied()
                                .unwrap_or(0)
                                > 1;
                            let kind = if pane_needs_attention(wp) {
                                PaneRowKind::NeedsYou
                            } else if pane_is_working(wp) {
                                PaneRowKind::Working
                            } else {
                                PaneRowKind::Settled
                            };
                            scroll_children.push(render_pane_row(
                                wp,
                                kind,
                                PaneRowFlags {
                                    active: is_w_active,
                                    indented: true,
                                    show_address_tag: show_addr,
                                    pinned: data.pinned_panes.contains(&wp.id),
                                    muted: data.muted_panes.contains(&wp.id),
                                    unread: !is_w_active && data.unread_panes.contains(&wp.id),
                                    has_draft: !is_w_active && data.draft_panes.contains(&wp.id),
                                    jump_num: None,
                                },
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
        }
    }

    // =========================================================================
    // MODULE 2: CHATS (Workspace filter chips + Pinned / Needs you / Working / Settled)
    // =========================================================================
    scroll_children.push(
        div()
            .pl(px(16.0))
            .pr(px(10.25))
            .pt(px(14.0))
            .pb(px(4.0))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(with_alpha(th.muted_fg, 0.80))
                            .child(tr(lang, "Chats", "会话")),
                    )
                    .when(data.unread_only, |d| {
                        d.child(
                            div()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(th.selected)
                                .text_size(px(10.0))
                                .text_color(th.fg)
                                .child(tr(lang, "Unread", "未读")),
                        )
                    }),
            )
            .child(
                div()
                    .id("sb-chats-new-btn")
                    .size(px(24.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
                    .active(|s| s.opacity(0.68))
                    .tooltip(tooltip_view(
                        tr(lang, "New session", "新建会话"),
                        Some("⌘N"),
                        th,
                    ))
                    .on_click(move |_, _, _| on_new_chats(default_cwd.clone()))
                    .child(svg_icon(
                        "icons/plus.svg",
                        12.5,
                        with_alpha(th.muted_fg, 0.72),
                    )),
            )
            .into_any_element(),
    );

    // Compact Alma workspace filter strip directly under Chats (only when multiple workspaces exist).
    if ws_order.len() > 1 {
        let all_selected = data.selected_workspace.is_none();
        let on_sel_all = data.cb.on_select_workspace.clone();
        let mut chip_row = div()
            .px(px(10.0))
            .pt(px(2.0))
            .pb(px(4.0))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(3.0))
            .child(
                div()
                    .id("sb-ws-chip-all")
                    .px(px(9.0))
                    .py(px(3.5))
                    .rounded(px(7.0))
                    .cursor(CursorStyle::PointingHand)
                    .bg(if all_selected {
                        th.selected
                    } else {
                        hsla(0.0, 0.0, 0.0, 0.0)
                    })
                    .hover(move |s| s.bg(th.hover))
                    .on_click(move |_, _, _| on_sel_all(None))
                    .text_size(px(12.0))
                    .font_weight(if all_selected {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if all_selected { th.fg } else { th.muted_fg })
                    .child(tr(lang, "All", "全部")),
            );

        for ws_label in &ws_order {
            let is_sel = data.selected_workspace == Some(ws_label.as_str());
            let has_attn = ws_has_attention.contains(ws_label);
            let target = ws_label.clone();
            let on_sel = data.cb.on_select_workspace.clone();
            chip_row = chip_row.child(
                div()
                    .id(SharedString::from(format!("sb-ws-chip-{ws_label}")))
                    .px(px(8.0))
                    .py(px(3.5))
                    .rounded(px(7.0))
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .cursor(CursorStyle::PointingHand)
                    .bg(if is_sel {
                        th.selected
                    } else {
                        hsla(0.0, 0.0, 0.0, 0.0)
                    })
                    .hover(move |s| s.bg(th.hover))
                    .on_click(move |_, _, _| on_sel(Some(target.clone())))
                    .when(has_attn, |d| d.child(status_dot(terracotta_dot(th), 5.0)))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(if is_sel {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if is_sel { th.fg } else { th.muted_fg })
                            .child(ws_label.clone()),
                    ),
            );
        }
        scroll_children.push(chip_row.into_any_element());
    }

    // Shared filter predicate for panes (workspace filter + unread filter + live search query).
    let pane_matches = |pane: &HerdrPane| -> bool {
        if let Some(ws_sel) = data.selected_workspace
            && workspace_label_for_pane(pane) != ws_sel
        {
            return false;
        }
        if data.unread_only
            && data.active_pane_id != Some(pane.id.as_str())
            && !pane_needs_attention(pane)
            && !data.unread_panes.contains(&pane.id)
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
            unread: !is_active && data.unread_panes.contains(&pane.id),
            has_draft: !is_active && data.draft_panes.contains(&pane.id),
            jump_num: jump_map.get(pane.id.as_str()).copied(),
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
        scroll_children.push(status_sublabel(tr(lang, "Pinned", "已置顶"), 6.0, th));
        for pane in &pinned_list {
            let kind = if pane_needs_attention(pane) {
                PaneRowKind::NeedsYou
            } else if pane_is_working(pane) {
                PaneRowKind::Working
            } else {
                PaneRowKind::Settled
            };
            scroll_children.push(render_pane_row(
                pane,
                kind,
                make_flags(pane),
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
        scroll_children.push(status_sublabel(tr(lang, "Needs you", "待处理"), 6.0, th));
        for pane in &needs_you {
            scroll_children.push(render_pane_row(
                pane,
                PaneRowKind::NeedsYou,
                make_flags(pane),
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
        let mut by_ws: BTreeMap<String, Vec<&HerdrPane>> = BTreeMap::new();
        for pane in &data.snapshot.panes {
            if data.partition.owned_panes.contains(&pane.id)
                || pinned_ids.contains(pane.id.as_str())
                || needs_ids.contains(pane.id.as_str())
                || !pane_matches(pane)
            {
                continue;
            }
            rendered_rest += 1;
            by_ws
                .entry(workspace_label_for_pane(pane))
                .or_default()
                .push(pane);
        }
        for (ws_label, mut panes) in by_ws {
            panes.sort_by(|a, b| b.last_active_ms.cmp(&a.last_active_ms));
            scroll_children.push(status_sublabel(ws_label, 10.0, th));
            for pane in panes {
                let kind = if pane_is_working(pane) {
                    PaneRowKind::Working
                } else {
                    PaneRowKind::Settled
                };
                scroll_children.push(render_pane_row(
                    pane,
                    kind,
                    make_flags(pane),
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

        let mut settled_by_ws: BTreeMap<String, Vec<&HerdrPane>> = BTreeMap::new();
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
            settled_by_ws
                .entry(workspace_label_for_pane(pane))
                .or_default()
                .push(pane);
        }
        rendered_rest = working.len() + settled_count;

        if !working.is_empty() {
            scroll_children.push(status_sublabel(tr(lang, "Working", "运行中"), 10.0, th));
            for pane in &working {
                scroll_children.push(render_pane_row(
                    pane,
                    PaneRowKind::Working,
                    make_flags(pane),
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
            scroll_children.push(status_sublabel(tr(lang, "Settled", "已完成"), 10.0, th));
            let show_ws_sublabels = data.selected_workspace.is_none() && ws_order.len() > 1;
            for (ws_label, mut panes) in settled_by_ws {
                panes.sort_by(|a, b| b.last_active_ms.cmp(&a.last_active_ms));
                if show_ws_sublabels {
                    scroll_children.push(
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
                    scroll_children.push(render_pane_row(
                        pane,
                        PaneRowKind::Settled,
                        make_flags(pane),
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
            div()
                .px(px(14.0))
                .py(px(14.0))
                .text_size(px(12.0))
                .text_color(with_alpha(th.muted_fg, 0.68))
                .child(if data.unread_only {
                    tr(lang, "All caught up", "已全部阅读")
                } else if data.snapshot.online {
                    tr(lang, "No conversations yet", "暂无会话")
                } else {
                    tr(lang, "herdr isn't running", "herdr 未运行")
                })
                .into_any_element(),
        );
    }

    // ---- MINIMAL BORDERLESS FOOTER (Settings + More popover + quiet online count) ----
    let footer = div()
        .h(px(40.0))
        .pl(px(9.25))
        .pr(px(10.0))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .child(
                    sidebar_icon_btn("sb-settings-btn", "icons/settings.svg", false, th)
                        .tooltip(tooltip_view(tr(lang, "Settings", "设置"), Some("⌘,"), th))
                        .on_click(move |_, _, _| on_settings()),
                )
                .child(
                    sidebar_icon_btn("sb-more-btn", "icons/more-horizontal.svg", data.more_menu_open, th)
                        .tooltip(tooltip_view(tr(lang, "More actions", "更多选项"), None, th))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            on_more();
                        }),
                ),
        )
        .child(
            div()
                .id("sb-herdr-status")
                .px(px(6.0))
                .py(px(3.0))
                .rounded(px(6.0))
                .flex()
                .items_center()
                .gap(px(5.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .active(|s| s.opacity(0.70))
                .tooltip(tooltip_view(
                    if data.snapshot.online {
                        tr(lang, "herdr-core connected · Click to refresh", "herdr-core 已连接 · 点击刷新")
                    } else {
                        tr(lang, "herdr-core offline · Click to reconnect", "herdr-core 未连接 · 点击重连")
                    },
                    None,
                    th,
                ))
                .on_click(move |_, _, _| on_reconnect())
                .child(status_dot(
                    if data.snapshot.online {
                        with_alpha(th.success, 0.75)
                    } else {
                        terracotta_dot(th)
                    },
                    5.5,
                ))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(with_alpha(th.muted_fg, 0.62))
                        .child(format!("{}", data.snapshot.panes.len())),
                ),
        );

    // Subtle 5px interactive drag-to-resize edge strip along sidebar's right border.
    let resize_handle = div()
        .id("sb-resize-handle")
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
    let context_popover = data.context_menu.and_then(|(ctx_pid, cx_pos, cy_pos)| {
        let pane = pane_map.get(ctx_pid)?;
        let pid_pin = pane.id.clone();
        let pid_mute = pane.id.clone();
        let pid_close = pane.id.clone();
        let cwd_reveal = pane.cwd.clone();
        let cwd_copy = pane.cwd.clone();
        let is_pinned = data.pinned_panes.contains(&pane.id);
        let is_muted = data.muted_panes.contains(&pane.id);
        let on_pin = data.cb.on_toggle_pin_pane.clone();
        let on_mute = data.cb.on_toggle_mute_pane.clone();
        let on_reveal = data.cb.on_reveal_pane_folder.clone();
        let on_copy = data.cb.on_copy_pane_cwd.clone();
        let on_close = data.cb.on_close_pane.clone();

        let left = (cx_pos - 12.0).clamp(8.0, (width - 196.0).max(8.0));
        let top = (cy_pos - 8.0).clamp(48.0, 560.0);
        let card = div()
            .id("sb-ctx-popover")
            .w(px(190.0))
            .p(px(5.0))
            .rounded(px(10.0))
            .bg(th.popover)
            .border_1()
            .border_color(with_alpha(th.border, 0.85))
            .shadow_lg()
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
            .when(!cwd_reveal.is_empty(), |d| {
                d.child(
                    div()
                        .h(px(1.0))
                        .my(px(3.0))
                        .mx(px(4.0))
                        .bg(with_alpha(th.divider, 0.65)),
                )
                .child(
                    popover_menu_row(
                        "sb-ctx-reveal",
                        "icons/external-link.svg",
                        tr(lang, "Reveal in Finder", "在访达中显示"),
                        false,
                        th,
                    )
                    .on_click(move |_, _, _| on_reveal(cwd_reveal.clone())),
                )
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
            .child(
                div()
                    .h(px(1.0))
                    .my(px(3.0))
                    .mx(px(4.0))
                    .bg(with_alpha(th.divider, 0.65)),
            )
            .child(
                div()
                    .id("sb-ctx-close")
                    .h(px(28.0))
                    .px(px(8.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(with_alpha(th.danger, 0.14)))
                    .on_click(move |_, _, _| on_close(pid_close.clone()))
                    .child(svg_icon("icons/x.svg", 13.0, th.danger))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(th.danger)
                            .child(tr(lang, "Close session", "关闭会话")),
                    ),
            );
        Some(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .child(popover_entrance("sb-ctx-pop-anim", card)),
        )
    });

    div()
        .relative()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .bg(bg)
        .border_r_1()
        .border_color(with_alpha(th.divider, 0.55))
        .child(header)
        .children(search_bar)
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("sb-main-scroll")
                        .track_scroll(&data.scroll_handle)
                        .flex_1()
                        .min_h_0()
                        .pb(px(12.0))
                        .overflow_y_scroll()
                        .children(scroll_children),
                )
                .children(render_overlay_scrollbar(&data.scroll_handle, th)),
        )
        .child(footer)
        .children(more_popover)
        .children(context_popover)
        .child(resize_handle)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaneRowKind {
    NeedsYou,
    Working,
    Settled,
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
}

#[allow(clippy::too_many_arguments)]
fn render_pane_row(
    pane: &HerdrPane,
    kind: PaneRowKind,
    flags: PaneRowFlags,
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
            let label = if pane.blocked_kind.eq_ignore_ascii_case("approval")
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
                .child(status_dot(terracotta_dot(th), 6.0))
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
            .child(spinning_svg(
                SharedString::from(format!("sb-spin-{}", pane.id)),
                "icons/loader.svg",
                12.5,
                with_alpha(th.muted_fg, 0.72),
            ))
            .into_any_element(),
        PaneRowKind::Settled => {
            let rel = format_relative_time(pane.last_active_ms, now_ms, lang);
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
    let color_mark = flags.active || kind == PaneRowKind::NeedsYou;

    div()
        .id(SharedString::from(format!(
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
        .h(px(32.0))
        .px(px(8.0))
        .rounded(px(8.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .cursor(CursorStyle::PointingHand)
        .bg(if flags.active {
            th.selected
        } else {
            hsla(0.0, 0.0, 0.0, 0.0)
        })
        .hover(move |s| s.bg(th.hover).text_color(th.fg))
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
                        .font_weight(if flags.unread {
                            FontWeight::SEMIBOLD
                        } else if flags.active {
                            FontWeight::MEDIUM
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
                .flex_shrink_0()
                .group_hover(grp_trailing, |s| s.opacity(0.0))
                .child(trailing),
        )
        .child(
            div()
                .absolute()
                .right(px(5.0))
                .flex()
                .items_center()
                .gap(px(1.0))
                .opacity(0.0)
                .group_hover(grp_actions, |s| s.opacity(1.0))
                .child(
                    div()
                        .id(SharedString::from(format!("sb-pane-pin-{}", pane.id)))
                        .size(px(20.0))
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(move |s| s.bg(th.hover))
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
                        .id(SharedString::from(format!("sb-pane-mute-{}", pane.id)))
                        .size(px(20.0))
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(move |s| s.bg(th.hover))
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
                        .id(SharedString::from(format!("sb-pane-x-{}", pane.id)))
                        .size(px(20.0))
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(move |s| s.bg(th.hover))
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
    fn needs_attention_detects_blocked_kind_and_waiting_status() {
        assert!(pane_needs_attention(&mk_pane("a", "x", "idle", "approval", 1)));
        assert!(pane_needs_attention(&mk_pane("b", "x", "waiting", "", 1)));
        assert!(pane_needs_attention(&mk_pane("c", "x", "blocked", "", 1)));
        assert!(!pane_needs_attention(&mk_pane("d", "x", "working", "", 1)));
        assert!(!pane_needs_attention(&mk_pane("e", "x", "idle", "", 1)));
    }
}
