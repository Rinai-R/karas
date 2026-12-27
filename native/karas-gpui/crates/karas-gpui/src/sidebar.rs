//! Native GPUI Karas Sidebar:
//! - Collapsible Bots hierarchy (avatar image or preset emoji + Bot Home + nested Workers)
//! - Deduplicated Chats grouped by Workspace (`owned_panes` never leak into Chats)
//! - Official agent SVG marks (gradient π for active OMP, Claude, Codex, Pi, Grok, Agy, Amp)
//! - Live search filter, status dots, new chat launcher, herdr-core connection pill, and Settings button

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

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
    pub on_toggle_bots_section: Arc<dyn Fn() + 'static>,
    pub on_toggle_bot_expand: Arc<dyn Fn(String) + 'static>,
    pub on_toggle_workspace: Arc<dyn Fn(String) + 'static>,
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
    pub search_open: bool,
    pub search_query: &'a str,
    pub search_input: Entity<KarasTextInput>,
    pub bots_collapsed: bool,
    pub expanded_bots: &'a HashSet<String>,
    pub collapsed_workspaces: &'a HashSet<String>,
    pub cb: SidebarCallbacks,
}

fn pane_status_color(pane: &HerdrPane, th: KarasTheme) -> Hsla {
    if !pane.blocked_kind.is_empty() || pane.status == "blocked" || pane.status == "waiting" {
        th.warning
    } else if pane.status == "working" || pane.status == "running" {
        th.success
    } else if pane.sleeping {
        with_alpha(th.muted_fg, 0.45)
    } else {
        with_alpha(th.muted_fg, 0.7)
    }
}

pub fn render_bot_avatar(bot: &KarasBot, size_px: f32, th: KarasTheme) -> AnyElement {
    let accent = if !bot.color.is_empty() {
        hex_to_hsla(&bot.color)
    } else {
        th.primary
    };
    // `~/.config/karas/workspace.json` stores base64 data URLs in `image` or `avatar`.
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
            .border_1()
            .border_color(with_alpha(accent, 0.45))
            .flex_shrink_0()
            .child(
                img(ImageSource::Render(cached.render))
                    .size(px(size_px))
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
        .bg(with_alpha(accent, 0.22))
        .border_1()
        .border_color(with_alpha(accent, 0.50))
        .text_size(px(size_px * 0.56))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(th.fg)
        .child(glyph)
        .into_any_element()
}

pub fn render_agent_mark(agent: &str, active: bool, size_px: f32, th: KarasTheme) -> AnyElement {
    let color = if active { th.fg } else { th.muted_fg };
    agent_mark(agent, size_px, active, color).into_any_element()
}

pub fn render_sidebar(data: SidebarViewData<'_>) -> Div {
    let th = data.theme;
    let lang = data.lang;
    let width = (data.cfg.sidebar.width as f32).clamp(200.0, 420.0);
    let bg = th.sidebar_fill(data.cfg);
    let q = data.search_query.trim().to_lowercase();

    let pane_map: HashMap<&str, &HerdrPane> = data
        .snapshot
        .panes
        .iter()
        .map(|p| (p.id.as_str(), p))
        .collect();

    // Top bar with macOS traffic-light clearance (76px left padding for close/min/zoom dots).
    let on_search = data.cb.on_toggle_search.clone();
    let on_collapse = data.cb.on_collapse.clone();
    let on_new_top = data.cb.on_new_chat.clone();
    let default_cwd = data
        .snapshot
        .workspaces
        .first()
        .map(|w| w.folder.clone())
        .or_else(|| data.snapshot.panes.first().map(|p| p.cwd.clone()))
        .unwrap_or_default();

    let header = div()
        .h(px(44.0))
        .pl(px(78.0))
        .pr(px(10.0))
        .flex()
        .items_center()
        .justify_between()
        .window_control_area(gpui::WindowControlArea::Drag)
        .border_b_1()
        .border_color(with_alpha(th.divider, 0.7))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(th.fg)
                        .child("Karas"),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .child(
                    div()
                        .id("sb-search-btn")
                        .size(px(26.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(CursorStyle::PointingHand)
                        .bg(if data.search_open {
                            th.selected
                        } else {
                            hsla(0.0, 0.0, 0.0, 0.0)
                        })
                        .hover(move |s| s.bg(th.hover))
                        .on_click(move |_, _, _| on_search())
                        .child(svg_icon("icons/search.svg", 13.5, th.muted_fg)),
                )
                .child(
                    div()
                        .id("sb-new-chat-btn")
                        .size(px(26.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.bg(th.hover))
                        .on_click(move |_, _, _| on_new_top(default_cwd.clone()))
                        .child(svg_icon("icons/square-pen.svg", 13.5, th.muted_fg)),
                )
                .child(
                    div()
                        .id("sb-collapse-btn")
                        .size(px(26.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.bg(th.hover))
                        .on_click(move |_, _, _| on_collapse())
                        .child(svg_icon("icons/panel-left.svg", 13.5, th.muted_fg)),
                ),
        );

    // Search filter strip.
    let search_bar = data.search_open.then(|| {
        div()
            .px(px(10.0))
            .py(px(7.0))
            .border_b_1()
            .border_color(with_alpha(th.divider, 0.6))
            .child(
                div()
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(7.0))
                    .bg(th.muted)
                    .border_1()
                    .border_color(th.border)
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(svg_icon("icons/search.svg", 12.5, th.muted_fg))
                    .child(div().flex_1().min_w_0().child(data.search_input.clone())),
            )
    });

    // Build scrollable content: Bots section + Workspace-grouped Chats section.
    let mut scroll_children: Vec<AnyElement> = Vec::new();

    // ---- 1. BOTS SECTION ----
    let on_toggle_bots = data.cb.on_toggle_bots_section.clone();
    let on_new_bot = data.cb.on_new_bot.clone();
    let visible_bots: Vec<&KarasBot> = data
        .bots
        .iter()
        .filter(|b| q.is_empty() || b.name.to_lowercase().contains(&q))
        .collect();

    scroll_children.push(
        div()
            .px(px(12.0))
            .pt(px(10.0))
            .pb(px(4.0))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .id("sb-bots-header")
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .cursor(CursorStyle::PointingHand)
                    .on_click(move |_, _, _| on_toggle_bots())
                    .child(svg_icon(
                        if data.bots_collapsed {
                            "icons/chevron-right.svg"
                        } else {
                            "icons/chevron-down.svg"
                        },
                        12.0,
                        th.muted_fg,
                    ))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(th.muted_fg)
                            .child(tr(lang, "BOTS", "机器人")),
                    )
                    .when(!data.bots.is_empty(), |d| {
                        d.child(
                            div()
                                .px(px(5.0))
                                .py(px(0.5))
                                .rounded(px(99.0))
                                .bg(th.muted)
                                .text_size(px(10.0))
                                .text_color(th.muted_fg)
                                .child(format!("{}", data.bots.len())),
                        )
                    }),
            )
            .child(
                div()
                    .id("sb-add-bot-btn")
                    .size(px(22.0))
                    .rounded(px(5.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
                    .on_click(move |_, _, _| on_new_bot())
                    .child(svg_icon("icons/plus.svg", 13.0, th.muted_fg)),
            )
            .into_any_element(),
    );

    if !data.bots_collapsed {
        if visible_bots.is_empty() {
            let on_new_empty = data.cb.on_new_bot.clone();
            scroll_children.push(
                div()
                    .id("sb-empty-bot-cta")
                    .mx(px(10.0))
                    .my(px(2.0))
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(with_alpha(th.border, 0.7))
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
                    .on_click(move |_, _, _| on_new_empty())
                    .child(svg_icon("icons/bot.svg", 13.5, th.muted_fg))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(th.muted_fg)
                            .child(tr(lang, "Create a Bot...", "新建机器人…")),
                    )
                    .into_any_element(),
            );
        } else {
            for bot in visible_bots {
                let home_id = data.partition.home_pane_by_bot.get(&bot.id);
                let home_pane = home_id.and_then(|id| pane_map.get(id.as_str()).copied());
                let workers = data
                    .partition
                    .worker_panes_by_bot
                    .get(&bot.id)
                    .cloned()
                    .unwrap_or_default();
                let is_bot_selected = data.active_bot_id == Some(bot.id.as_str())
                    || (home_id.is_some()
                        && data.active_pane_id == home_id.map(String::as_str));
                let expanded = data.expanded_bots.contains(&bot.id);

                let bid_sel = bot.id.clone();
                let bid_edit = bot.id.clone();
                let bid_exp = bot.id.clone();
                let on_sel = data.cb.on_select_bot.clone();
                let on_edit = data.cb.on_edit_bot.clone();
                let on_exp = data.cb.on_toggle_bot_expand.clone();

                let dot_color = home_pane
                    .map(|p| pane_status_color(p, th))
                    .unwrap_or_else(|| with_alpha(th.muted_fg, 0.35));

                let mut row = div()
                    .id(SharedString::from(format!("sb-bot-{}", bot.id)))
                    .mx(px(8.0))
                    .my(px(1.5))
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .cursor(CursorStyle::PointingHand)
                    .bg(if is_bot_selected {
                        th.selected
                    } else {
                        hsla(0.0, 0.0, 0.0, 0.0)
                    })
                    .hover(move |s| s.bg(th.hover))
                    .on_click(move |_, _, _| on_sel(bid_sel.clone()))
                    .child(render_bot_avatar(bot, 22.0, th))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(if is_bot_selected {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .text_color(th.fg)
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(bot.name.clone()),
                            )
                            .when_some(home_pane, |col, hp| {
                                col.child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(th.muted_fg)
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .child(hp.conversation_title()),
                                )
                            }),
                    )
                    .child(status_dot(dot_color, 6.5));

                if !workers.is_empty() {
                    row = row.child(
                        div()
                            .id(SharedString::from(format!("sb-bot-exp-{}", bot.id)))
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(5.0))
                            .bg(th.muted)
                            .text_size(px(10.0))
                            .text_color(th.muted_fg)
                            .hover(move |s| s.bg(th.hover).text_color(th.fg))
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                on_exp(bid_exp.clone());
                            })
                            .child(format!("{} {}", workers.len(), if expanded { "▾" } else { "▸" })),
                    );
                }

                row = row.child(
                    div()
                        .id(SharedString::from(format!("sb-bot-edit-{}", bot.id)))
                        .size(px(20.0))
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(move |s| s.bg(th.hover))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            on_edit(bid_edit.clone());
                        })
                        .child(svg_icon("icons/pencil.svg", 11.5, th.muted_fg)),
                );

                scroll_children.push(row.into_any_element());

                // Nested worker panes under this Bot.
                if expanded {
                    for wid in workers {
                        if let Some(wp) = pane_map.get(wid.as_str()) {
                            let is_active = data.active_pane_id == Some(wp.id.as_str());
                            scroll_children.push(render_pane_row(
                                wp,
                                is_active,
                                true,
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

    // ---- 2. CHATS SECTION (Unassigned live panes grouped by workspace) ----
    scroll_children.push(
        div()
            .px(px(12.0))
            .pt(px(14.0))
            .pb(px(4.0))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(th.muted_fg)
                    .child(tr(lang, "CHATS", "会话")),
            )
            .into_any_element(),
    );

    // Group non-owned panes by workspace label (preserving deterministic order).
    let mut groups: BTreeMap<String, (String, Vec<&HerdrPane>)> = BTreeMap::new();
    for ws in &data.snapshot.workspaces {
        let label = if ws.label.trim().is_empty() {
            ws.folder.clone()
        } else {
            ws.label.clone()
        };
        groups.entry(label).or_insert_with(|| (ws.folder.clone(), Vec::new()));
    }
    for pane in &data.snapshot.panes {
        if data.partition.owned_panes.contains(&pane.id) {
            continue;
        }
        let title = pane.conversation_title();
        if !q.is_empty()
            && !title.to_lowercase().contains(&q)
            && !pane.cwd.to_lowercase().contains(&q)
            && !pane.display_agent().to_lowercase().contains(&q)
        {
            continue;
        }
        let label = if !pane.workspace_label.trim().is_empty() {
            pane.workspace_label.clone()
        } else if !pane.cwd.is_empty() {
            std::path::Path::new(&pane.cwd)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| pane.cwd.clone())
        } else {
            "Workspace".to_string()
        };
        let entry = groups
            .entry(label)
            .or_insert_with(|| (pane.cwd.clone(), Vec::new()));
        if entry.0.is_empty() {
            entry.0 = pane.cwd.clone();
        }
        entry.1.push(pane);
    }

    let mut total_unassigned = 0usize;
    for (ws_label, (ws_cwd, mut panes)) in groups {
        if panes.is_empty() && !q.is_empty() {
            continue;
        }
        // Sort newest / active first within workspace.
        panes.sort_by(|a, b| b.last_active_ms.cmp(&a.last_active_ms));
        total_unassigned += panes.len();

        let ws_collapsed = data.collapsed_workspaces.contains(&ws_label);
        let ws_toggle_key = ws_label.clone();
        let ws_new_cwd = ws_cwd.clone();
        let on_ws_toggle = data.cb.on_toggle_workspace.clone();
        let on_ws_new = data.cb.on_new_chat.clone();

        scroll_children.push(
            div()
                .mx(px(8.0))
                .mt(px(4.0))
                .px(px(6.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .id(SharedString::from(format!("sb-ws-{ws_label}")))
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .flex_1()
                        .min_w_0()
                        .cursor(CursorStyle::PointingHand)
                        .on_click(move |_, _, _| on_ws_toggle(ws_toggle_key.clone()))
                        .child(svg_icon(
                            if ws_collapsed {
                                "icons/chevron-right.svg"
                            } else {
                                "icons/chevron-down.svg"
                            },
                            11.5,
                            th.muted_fg,
                        ))
                        .child(svg_icon("icons/folder.svg", 12.0, th.muted_fg))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(th.muted_fg)
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(ws_label.clone()),
                        ),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("sb-ws-new-{ws_label}")))
                        .size(px(20.0))
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.bg(th.hover))
                        .on_click(move |_, _, _| on_ws_new(ws_new_cwd.clone()))
                        .child(svg_icon("icons/plus.svg", 12.0, th.muted_fg)),
                )
                .into_any_element(),
        );

        if !ws_collapsed {
            for pane in panes {
                let is_active = data.active_pane_id == Some(pane.id.as_str());
                scroll_children.push(render_pane_row(
                    pane,
                    is_active,
                    false,
                    th,
                    data.cb.on_select_pane.clone(),
                    data.cb.on_close_pane.clone(),
                ));
            }
        }
    }

    if total_unassigned == 0 && data.snapshot.panes.is_empty() {
        scroll_children.push(
            div()
                .px(px(14.0))
                .py(px(16.0))
                .text_size(px(12.0))
                .text_color(th.muted_fg)
                .child(if data.snapshot.online {
                    tr(lang, "No active terminals yet", "暂无运行中的会话")
                } else {
                    tr(lang, "herdr-core offline", "herdr-core 未连接")
                })
                .into_any_element(),
        );
    }

    // ---- 3. BOTTOM FOOTER BAR ----
    let on_settings = data.cb.on_open_settings.clone();
    let on_reconnect = data.cb.on_reconnect_herdr.clone();
    let host_label = if data.snapshot.online {
        let host = if data.snapshot.host_name.is_empty() {
            "herdr-core".to_string()
        } else {
            data.snapshot.host_name.clone()
        };
        format!("{host} · {}", data.snapshot.panes.len())
    } else {
        tr(lang, "Offline · Retry", "离线 · 重连").to_string()
    };

    let footer = div()
        .h(px(44.0))
        .px(px(10.0))
        .flex()
        .items_center()
        .justify_between()
        .border_t_1()
        .border_color(with_alpha(th.divider, 0.7))
        .child(
            div()
                .id("sb-herdr-status")
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(7.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .on_click(move |_, _, _| on_reconnect())
                .child(status_dot(
                    if data.snapshot.online {
                        th.success
                    } else {
                        th.warning
                    },
                    7.0,
                ))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(th.muted_fg)
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(host_label),
                ),
        )
        .child(
            div()
                .id("sb-settings-btn")
                .px(px(8.0))
                .py(px(5.0))
                .rounded(px(7.0))
                .flex()
                .items_center()
                .gap(px(5.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .on_click(move |_, _, _| on_settings())
                .child(svg_icon("icons/settings.svg", 14.0, th.muted_fg))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(th.muted_fg)
                        .child(tr(lang, "Settings", "设置")),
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
        .border_color(th.divider)
        .child(header)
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

fn render_pane_row(
    pane: &HerdrPane,
    active: bool,
    indented: bool,
    th: KarasTheme,
    on_select: Arc<dyn Fn(String) + 'static>,
    on_close: Arc<dyn Fn(String) + 'static>,
) -> AnyElement {
    let pid = pane.id.clone();
    let pid_close = pane.id.clone();
    let agent = pane.display_agent();
    let dot_col = pane_status_color(pane, th);
    let title = pane.conversation_title();

    div()
        .id(SharedString::from(format!("sb-pane-{}", pane.id)))
        .mx(px(8.0))
        .ml(px(if indented { 24.0 } else { 8.0 }))
        .my(px(1.0))
        .px(px(8.0))
        .py(px(6.0))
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
        .child(render_agent_mark(agent, active, 15.0, th))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.5))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active { th.fg } else { th.muted_fg })
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(title),
        )
        .child(status_dot(dot_col, 6.0))
        .child(
            div()
                .id(SharedString::from(format!("sb-pane-x-{}", pane.id)))
                .size(px(18.0))
                .rounded(px(4.0))
                .flex()
                .items_center()
                .justify_center()
                .opacity(0.45)
                .hover(move |s| s.opacity(1.0).bg(th.hover))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    on_close(pid_close.clone());
                })
                .child(svg_icon("icons/x.svg", 11.0, th.muted_fg)),
        )
        .into_any_element()
}
