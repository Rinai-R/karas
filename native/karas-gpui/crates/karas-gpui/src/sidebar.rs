//! Native GPUI Karas Sidebar — Alma-inspired serenity with Karas `Bots` + `Chats` modules:
//! - Frameless top bar (macOS traffic-light clearance + 3 uniform 28x28 ghost icon buttons)
//! - Clean host row (no Alma/Herdr mode switcher)
//! - Module 1: `Bots` (flat 32px rows, crisp circular avatars, nested workers, hover-only edit)
//! - Module 2: `Chats` (wrapping workspace filter chips + `Needs you` / `Working` / `Settled` flat rows, hover-only close)
//! - Minimal borderless footer

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{
    AnyElement, CursorStyle, Div, Entity, FontWeight, Hsla, ImageSource, SharedString, div, hsla,
    img, prelude::*, px,
};
use karas_core::config::KarasConfig;
use karas_core::herdr::{HerdrPane, HerdrSnapshot};
use karas_core::i18n::{Lang, tr};
use karas_core::workspace::{BotPartition, KarasBot};

use crate::components::{KarasTextInput, agent_mark, status_dot, svg_icon};
use crate::image_cache::load_data_url_image;
use crate::theme::{KarasTheme, hex_to_hsla, with_alpha};

pub struct SidebarCallbacks {
    pub on_collapse: Arc<dyn Fn() + 'static>,
    pub on_toggle_search: Arc<dyn Fn() + 'static>,
    pub on_select_workspace: Arc<dyn Fn(Option<String>) + 'static>,
    pub on_toggle_bots_section: Arc<dyn Fn() + 'static>,
    pub on_toggle_bot_expand: Arc<dyn Fn(String) + 'static>,
    pub on_select_bot: Arc<dyn Fn(String) + 'static>,
    pub on_edit_bot: Arc<dyn Fn(String) + 'static>,
    pub on_new_bot: Arc<dyn Fn() + 'static>,
    pub on_select_pane: Arc<dyn Fn(String) + 'static>,
    pub on_close_pane: Arc<dyn Fn(String) + 'static>,
    pub on_new_chat: Arc<dyn Fn(String) + 'static>,
    pub on_open_settings: Arc<dyn Fn() + 'static>,
    pub on_reconnect_herdr: Arc<dyn Fn() + 'static>,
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
    pub bots_collapsed: bool,
    pub expanded_bots: &'a HashSet<String>,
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
        .child(svg_icon(
            icon,
            14.5,
            if active { th.fg } else { th.muted_fg },
        ))
}

/// Quiet Alma-style sub-group label (`Needs you`, `Working`, `Settled`) inside `Chats`.
fn status_sublabel(label: impl Into<SharedString>, top_pad: f32, th: KarasTheme) -> AnyElement {
    div()
        .px(px(14.0))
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

pub fn render_sidebar(data: SidebarViewData<'_>) -> Div {
    let th = data.theme;
    let lang = data.lang;
    let width = (data.cfg.sidebar.width as f32).clamp(210.0, 420.0);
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
    let on_reconnect = data.cb.on_reconnect_herdr.clone();
    let on_settings = data.cb.on_open_settings.clone();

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
        .pr(px(10.0))
        .flex()
        .items_center()
        .justify_end()
        .window_control_area(gpui::WindowControlArea::Drag)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .child(
                    sidebar_icon_btn("sb-collapse-btn", "icons/panel-left.svg", false, th)
                        .on_click(move |_, _, _| on_collapse()),
                )
                .child(
                    sidebar_icon_btn("sb-search-btn", "icons/search.svg", data.search_open, th)
                        .on_click(move |_, _, _| on_search()),
                )
                .child(
                    sidebar_icon_btn("sb-new-chat-btn", "icons/square-pen.svg", false, th)
                        .on_click({
                            let cwd = default_cwd.clone();
                            move |_, _, _| on_new_top(cwd.clone())
                        }),
                ),
        );

    // ---- 2. QUIET HOST BAR (no Alma/Herdr switcher) ----
    let host_title = if !data.snapshot.online {
        tr(lang, "Offline", "未连接").to_string()
    } else if data.snapshot.host_name.is_empty() {
        tr(lang, "This computer", "本机").to_string()
    } else {
        data.snapshot.host_name.clone()
    };
    let on_settings_top = on_settings.clone();
    let host_bar = div()
        .px(px(12.0))
        .pt(px(2.0))
        .pb(px(6.0))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .id("sb-herdr-status")
                .px(px(4.0))
                .py(px(3.0))
                .rounded(px(6.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .min_w_0()
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .on_click(move |_, _, _| on_reconnect())
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(th.fg)
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(host_title),
                )
                .when(!data.snapshot.online, |d| {
                    d.child(status_dot(terracotta_dot(th), 6.0))
                }),
        )
        .child(
            div()
                .id("sb-more-btn")
                .size(px(24.0))
                .rounded(px(6.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .on_click(move |_, _, _| on_settings_top())
                .child(svg_icon(
                    "icons/more-horizontal.svg",
                    14.0,
                    with_alpha(th.muted_fg, 0.75),
                )),
        );

    // Optional live search filter bar (recessed borderless pill).
    let search_bar = data.search_open.then(|| {
        div()
            .px(px(10.0))
            .pb(px(8.0))
            .child(
                div()
                    .px(px(9.0))
                    .py(px(5.0))
                    .rounded(px(8.0))
                    .bg(with_alpha(th.muted, 0.85))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(svg_icon("icons/search.svg", 12.5, th.muted_fg))
                    .child(div().flex_1().min_w_0().child(data.search_input.clone())),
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
            .px(px(14.0))
            .pt(px(6.0))
            .pb(px(4.0))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .id("sb-bots-toggle")
                    .cursor(CursorStyle::PointingHand)
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(with_alpha(th.muted_fg, 0.80))
                    .hover(move |s| s.text_color(th.fg))
                    .on_click(move |_, _, _| on_toggle_bots())
                    .child(tr(lang, "Bots", "机器人")),
            )
            .child(
                div()
                    .id("sb-new-bot-btn")
                    .size(px(22.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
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
                let grp_name = SharedString::from(format!("sb-bot-grp-{}", bot.id));
                let is_active = data.active_bot_id == Some(bot.id.as_str());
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

                scroll_children.push(
                    div()
                        .id(SharedString::from(format!("sb-bot-{}", bot.id)))
                        .group(grp_name.clone())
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
                        .on_click(move |_, _, _| on_sel_bot(bot_id.clone()))
                        .child(render_bot_avatar(bot, 19.0, th))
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
                        .when(!workers.is_empty(), |d| {
                            d.child(
                                div()
                                    .id(SharedString::from(format!("sb-bot-exp-{}", bot.id)))
                                    .size(px(20.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .hover(move |s| s.bg(th.hover))
                                    .on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        on_exp_bot(bot_id_exp.clone());
                                    })
                                    .child(svg_icon(
                                        if expanded {
                                            "icons/chevron-down.svg"
                                        } else {
                                            "icons/chevron-right.svg"
                                        },
                                        11.0,
                                        with_alpha(th.muted_fg, 0.65),
                                    )),
                            )
                        })
                        .child(
                            div()
                                .id(SharedString::from(format!("sb-bot-edit-{}", bot.id)))
                                .size(px(20.0))
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .opacity(0.0)
                                .group_hover(grp_name, move |s| s.opacity(0.78))
                                .hover(move |s| s.opacity(1.0).bg(th.hover))
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    on_edit_bot(bot_id_edit.clone());
                                })
                                .child(svg_icon("icons/pencil.svg", 11.5, th.muted_fg)),
                        )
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
                                is_w_active,
                                true,
                                show_addr,
                                now_ms,
                                bg,
                                lang,
                                th,
                                data.cb.on_select_pane.clone(),
                                data.cb.on_close_pane.clone(),
                            ));
                        }
                    }
                }
            }
        }
    }

    // =========================================================================
    // MODULE 2: CHATS (Workspace filter chips + Needs you / Working / Settled)
    // =========================================================================
    scroll_children.push(
        div()
            .px(px(14.0))
            .pt(px(14.0))
            .pb(px(4.0))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(with_alpha(th.muted_fg, 0.80))
                    .child(tr(lang, "Chats", "会话")),
            )
            .child(
                div()
                    .id("sb-chats-new-btn")
                    .size(px(22.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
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

    // Partition visible unassigned panes into Alma's 3 calm tiers: Needs you / Working / Settled.
    let mut needs_you: Vec<&HerdrPane> = data
        .snapshot
        .panes
        .iter()
        .filter(|p| pane_needs_attention(p) && pane_matches(p))
        .collect();
    needs_you.sort_by(|a, b| b.last_active_ms.cmp(&a.last_active_ms));
    let needs_ids: HashSet<&str> = needs_you.iter().map(|p| p.id.as_str()).collect();

    let mut working: Vec<&HerdrPane> = data
        .snapshot
        .panes
        .iter()
        .filter(|p| {
            !data.partition.owned_panes.contains(&p.id)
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

    if !needs_you.is_empty() {
        scroll_children.push(status_sublabel(tr(lang, "Needs you", "待处理"), 6.0, th));
        for pane in &needs_you {
            let is_active = data.active_pane_id == Some(pane.id.as_str());
            let show_addr = title_counts
                .get(&pane.conversation_title())
                .copied()
                .unwrap_or(0)
                > 1;
            scroll_children.push(render_pane_row(
                pane,
                PaneRowKind::NeedsYou,
                is_active,
                false,
                show_addr,
                now_ms,
                bg,
                lang,
                th,
                data.cb.on_select_pane.clone(),
                data.cb.on_close_pane.clone(),
            ));
        }
    }

    if !working.is_empty() {
        scroll_children.push(status_sublabel(tr(lang, "Working", "运行中"), 10.0, th));
        for pane in &working {
            let is_active = data.active_pane_id == Some(pane.id.as_str());
            let show_addr = title_counts
                .get(&pane.conversation_title())
                .copied()
                .unwrap_or(0)
                > 1;
            scroll_children.push(render_pane_row(
                pane,
                PaneRowKind::Working,
                is_active,
                false,
                show_addr,
                now_ms,
                bg,
                lang,
                th,
                data.cb.on_select_pane.clone(),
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
                let is_active = data.active_pane_id == Some(pane.id.as_str());
                let show_addr = title_counts
                    .get(&pane.conversation_title())
                    .copied()
                    .unwrap_or(0)
                    > 1;
                scroll_children.push(render_pane_row(
                    pane,
                    PaneRowKind::Settled,
                    is_active,
                    false,
                    show_addr,
                    now_ms,
                    bg,
                    lang,
                    th,
                    data.cb.on_select_pane.clone(),
                    data.cb.on_close_pane.clone(),
                ));
            }
        }
    }

    if needs_you.is_empty() && working.is_empty() && settled_count == 0 {
        scroll_children.push(
            div()
                .px(px(14.0))
                .py(px(14.0))
                .text_size(px(12.0))
                .text_color(with_alpha(th.muted_fg, 0.68))
                .child(if data.snapshot.online {
                    tr(lang, "No conversations yet", "暂无会话")
                } else {
                    tr(lang, "herdr isn't running", "herdr 未运行")
                })
                .into_any_element(),
        );
    }

    // ---- MINIMAL BORDERLESS FOOTER ----
    let footer = div()
        .h(px(40.0))
        .px(px(10.0))
        .flex()
        .items_center()
        .justify_between()
        .child(
            sidebar_icon_btn("sb-settings-btn", "icons/settings.svg", false, th)
                .on_click(move |_, _, _| on_settings()),
        )
        .child(
            div()
                .px(px(6.0))
                .flex()
                .items_center()
                .gap(px(5.0))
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

    div()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .bg(bg)
        .border_r_1()
        .border_color(with_alpha(th.divider, 0.55))
        .child(header)
        .child(host_bar)
        .children(search_bar)
        .child(
            div()
                .id("sb-main-scroll")
                .flex_1()
                .min_h_0()
                .pb(px(12.0))
                .overflow_y_scroll()
                .children(scroll_children),
        )
        .child(footer)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaneRowKind {
    NeedsYou,
    Working,
    Settled,
}

#[allow(clippy::too_many_arguments)]
fn render_pane_row(
    pane: &HerdrPane,
    kind: PaneRowKind,
    active: bool,
    indented: bool,
    show_address_tag: bool,
    now_ms: i64,
    _sidebar_bg: Hsla,
    lang: Lang,
    th: KarasTheme,
    on_select: Arc<dyn Fn(String) + 'static>,
    on_close: Arc<dyn Fn(String) + 'static>,
) -> AnyElement {
    let pid = pane.id.clone();
    let pid_close = pane.id.clone();
    let grp_name = SharedString::from(format!("sb-row-grp-{}", pane.id));
    let grp_trailing = grp_name.clone();
    let grp_close = grp_name.clone();
    let agent = pane.display_agent();
    let title = pane.conversation_title();
    let addr_suffix = (show_address_tag && !pane.address.is_empty()).then(|| pane.address.clone());
    let is_dim = kind == PaneRowKind::Working && !active;

    let title_color = if active {
        th.fg
    } else if kind == PaneRowKind::NeedsYou {
        with_alpha(th.fg, 0.90)
    } else if is_dim {
        with_alpha(th.fg, 0.54)
    } else {
        with_alpha(th.fg, 0.74)
    };

    let trailing: AnyElement = match kind {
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
            .child(svg_icon(
                "icons/loader.svg",
                12.5,
                with_alpha(th.muted_fg, 0.55),
            ))
            .into_any_element(),
        PaneRowKind::Settled => {
            let rel = format_relative_time(pane.last_active_ms, now_ms, lang);
            div()
                .flex_shrink_0()
                .text_size(px(11.0))
                .text_color(with_alpha(th.muted_fg, 0.55))
                .whitespace_nowrap()
                .child(rel)
                .into_any_element()
        }
    };

    let color_mark = active || kind == PaneRowKind::NeedsYou;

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
        .ml(px(if indented { 22.0 } else { 8.0 }))
        .h(px(32.0))
        .px(px(8.0))
        .rounded(px(8.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .cursor(CursorStyle::PointingHand)
        .bg(if active {
            th.selected
        } else {
            hsla(0.0, 0.0, 0.0, 0.0)
        })
        .hover(move |s| s.bg(th.hover))
        .on_click(move |_, _, _| on_select(pid.clone()))
        .child(render_agent_mark(agent, color_mark, 14.5, th))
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
                        .font_weight(if active {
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
                .id(SharedString::from(format!("sb-pane-x-{}", pane.id)))
                .absolute()
                .right(px(6.0))
                .size(px(20.0))
                .rounded(px(5.0))
                .flex()
                .items_center()
                .justify_center()
                .opacity(0.0)
                .group_hover(grp_close, |s| s.opacity(0.85))
                .hover(move |s| s.opacity(1.0).bg(th.hover))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    on_close(pid_close.clone());
                })
                .child(svg_icon("icons/x.svg", 11.5, th.muted_fg)),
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
