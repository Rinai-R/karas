//! Native GPUI Karas Sidebar — Alma-inspired serenity with Karas `Bots` + `Chats` modules:
//! - Frameless top bar (macOS traffic-light clearance + 3 uniform 28x28 ghost icon buttons)
//! - The workspaces, if there are several: what is in the others isn't shown
//! - Module 1: `Bots` (34px rows, crisp circular avatars, nested workers, hover-only edit, drop target for sessions)
//! - Module 2: `Chats` (`Pinned` / `Needs you` / `Working` / `Settled` flat rows, unread bold+dot, muted bell, draft pencil, hover Pin/Mute/Close actions)
//! - Smooth drag-to-resize right edge handle + minimal borderless footer

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{
    AnimationExt, AnyElement, CursorStyle, Div, Entity, MouseButton, Pixels, SpringAnimation,
    canvas, div, prelude::*, px,
};
use karas_core::bots::topic::Topic;
use karas_core::bots::workspace::{BotPartition, KarasBot};
use karas_core::herdr::{HerdrPane, HerdrSnapshot};
use karas_core::system::config::KarasConfig;
use karas_core::system::i18n::{Lang, TroubleWith, tr};
use crate::app::core_host::CoreNotice;
use crate::app::exits::Exits;
use crate::app::updates::Update;
use crate::app::workspaces::WorkspaceTab;
use crate::command::Command;
use crate::sidebar::bots::render_bots;
use crate::sidebar::chats::render_chats;
use crate::sidebar::footer::render_footer;
use crate::sidebar::pane_menu::render_pane_menu;
use crate::sidebar::panes::is_in_view;
use crate::sidebar::section::{section_row, section_title, sidebar_icon_btn};
use crate::sidebar::topic_view::OnTopic;
use crate::sidebar::workspace_bar::{BarPlaces, Opener, WorkspaceBar, header_name};
use crate::ui::components::{KarasTextInput, svg_icon};
use crate::ui::glide::{GlideList, ListOrigin};
use crate::ui::mark::Key;
use crate::ui::motion::{TAB_SPRING, render_overlay_scrollbar, tooltip_view};
use crate::ui::theme::{KarasTheme, with_alpha};

pub mod bots;
pub mod chats;
pub mod footer;
pub mod pane_menu;
pub mod pane_row;
pub mod panes;
pub mod section;
pub mod topic_row;
pub mod topic_view;
pub mod workspace_bar;

pub struct SidebarCallbacks {
    pub on_toggle_search: Arc<dyn Fn() + 'static>,
    pub on_select_workspace: Arc<dyn Fn(Option<String>) + 'static>,
    pub on_space_menu: Arc<dyn Fn(Opener) + 'static>,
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
    pub on_new_chat: Arc<dyn Fn() + 'static>,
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
    pub partition: &'a BotPartition,
    /// How many sessions of each bot are archived, if any are.
    pub archived: &'a HashMap<String, usize>,
    /// What keeps those from the archive that are due, by address.
    pub kept_by: &'a HashMap<String, TroubleWith>,
    /// The bot of the archived session that is open.
    pub open_archived: Option<&'a str>,
    pub active_pane_id: Option<&'a str>,
    pub active_bot_id: Option<&'a str>,
    /// Those of the selected workspace.
    pub topics: &'a [&'a Topic],
    pub active_topic: Option<&'a str>,
    pub viewport_h: f32,
    pub workspaces: &'a [WorkspaceTab],
    /// What is in no other is shown. `None` shows all.
    pub selected_workspace: Option<&'a str>,
    pub search_open: bool,
    pub search_query: &'a str,
    pub search_input: Entity<KarasTextInput>,
    /// The sessions that ⌘1 to ⌘9 open, while ⌘ is held.
    pub numbered: &'a [&'a HerdrPane],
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
    pub places: &'a BarPlaces,
    /// What opened the menu of workspaces, while it is open.
    pub space_menu: Option<Opener>,
    pub cb: SidebarCallbacks,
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

    let on_search = data.cb.on_toggle_search.clone();
    let on_new_top = data.cb.on_new_chat.clone();
    let on_start_resize = data.cb.on_start_resize.clone();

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

    // Its room is between the button that folds the sidebar and those at the end.
    let space_name = data.exits.space_name.shown().map(|(_, gone)| {
        let all = || tr(lang, "All", "全部").to_string();
        let name = data.selected_workspace.map_or_else(all, str::to_string);
        let is_open = data.space_menu == Some(Opener::Header);
        let on_menu = data.cb.on_space_menu.clone();
        header_name(name.into(), width - 179.0, gone, is_open, data.places, on_menu, th)
    });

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
        .child(div().flex_1().min_w_0().ml(px(31.0)).mr(px(1.0)).flex().children(space_name))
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
                        // Else the click takes the keyboard from where it goes back to later.
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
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
                        .on_click(move |_, _, _| on_new_top()),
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

    // Shared filter predicate for panes (workspace filter + live search query).
    let pane_matches = |pane: &HerdrPane| -> bool {
        if !is_in_view(pane, data.selected_workspace, data.partition) {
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

    let mut scroll_children = GlideList::default();

    // With one there is nothing to choose from.
    if data.workspaces.len() > 1 {
        let title = section_title(tr(lang, "Workspaces", "工作区"), th).key("sb-ws-head");
        scroll_children.push("workspaces-head", section_row(title, 6.0).into_any_element());
        let bar = WorkspaceBar {
            workspaces: data.workspaces.to_vec(),
            picked: data.selected_workspace.map(str::to_string),
            is_menu_open: data.space_menu == Some(Opener::More),
            places: data.places.clone(),
            scroll: data.scroll_handle.clone(),
            on_pick: data.cb.on_select_workspace.clone(),
            on_put: data.cb.on_put_in_workspace.clone(),
            on_menu: data.cb.on_space_menu.clone(),
            lang,
            th,
        };
        scroll_children.push("workspaces", bar.into_any_element());
    } else {
        data.places.forget();
    }

    let pill_h = render_bots(
        &data,
        &q,
        &pane_matches,
        now_ms,
        &title_counts,
        &row_anchor,
        &pane_anchor,
        &mut scroll_children,
    );

    render_chats(&data, &pane_matches, now_ms, &title_counts, &pane_anchor, &mut scroll_children);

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

    let context_popover = render_pane_menu(&data, width);
    let footer = render_footer(data.core, data.update, &data.cb, lang, th);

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
