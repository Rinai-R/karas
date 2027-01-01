//! The menu of all workspaces, which "+N" and the name in the sidebar's header open.

use gpui::{
    AnyElement, Context, Entity, Focusable, ScrollHandle, SharedString, Window, div, point,
    prelude::*, px,
};
use karas_core::system::i18n::tr;

use super::workspaces::WorkspaceTab;
use super::{ActiveModal, KarasApp};
use crate::sidebar::workspace_bar::{BarPlaces, Opener};
use crate::ui::components::{InputEvent, KarasTextInput, context_menu, menu_row, status_dot, svg_icon};
use crate::ui::mark::Key;
use crate::ui::motion::{come_and_go, render_overlay_scrollbar};
use crate::ui::status::{Status, status_mark, terracotta};
use crate::ui::theme::with_alpha;

/// With as many there is a field to search them.
const SEARCHED_FROM: usize = 6;

pub(super) struct SpaceMenu {
    pub(super) places: BarPlaces,
    pub(super) open: Option<Opener>,
    /// The row that Enter takes.
    row: Option<usize>,
    pub(super) input: Entity<KarasTextInput>,
    scroll: ScrollHandle,
    /// It took the keyboard, which goes back once it is closed.
    pub(super) has_keys: bool,
}

/// A row. `name` is `None` for all workspaces.
struct Row {
    name: Option<String>,
    label: String,
    tab: WorkspaceTab,
}

impl SpaceMenu {
    pub(super) fn new(input: Entity<KarasTextInput>) -> Self {
        Self {
            places: BarPlaces::default(),
            open: None,
            row: None,
            input,
            scroll: ScrollHandle::new(),
            has_keys: false,
        }
    }
}

impl KarasApp {
    pub(super) fn toggle_space_menu(&mut self, opener: Opener, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        if self.spaces.open.take() == Some(opener) {
            return;
        }
        self.model_menu_open = false;
        self.effort_menu_open = false;
        self.sidebar_context_menu = None;
        self.spaces.open = Some(opener);
        self.spaces.row = None;
        self.spaces.has_keys = true;
        self.spaces.scroll.set_offset(Default::default());
        self.spaces.input.update(cx, |input, cx| input.clear(cx));
        // Its keys would else go to the composer or the terminal.
        let keys = match self.workspace_tabs().len() >= SEARCHED_FROM {
            true => self.spaces.input.read(cx).focus_handle(cx),
            false => self.focus_handle.clone(),
        };
        window.focus(&keys, cx);
    }

    /// Closes it when what opened it is gone, or something else came up.
    pub(super) fn settle_space_menu(&mut self) {
        let Some(opener) = self.spaces.open else { return };
        let has_opener = self.sidebar_open
            && self.workspace_tabs().len() > 1
            && self.spaces.places.is_past.get() == (opener == Opener::Header);
        let is_alone = self.active_modal == ActiveModal::None
            && self.viewer.is_none()
            && self.sidebar_context_menu.is_none()
            && self.text_menu.is_none()
            && !self.model_menu_open
            && !self.effort_menu_open;
        if !has_opener || !is_alone {
            self.spaces.open = None;
        }
    }

    /// Escape first takes back what was searched for.
    pub(super) fn step_back_in_space_menu(&mut self, cx: &mut Context<Self>) {
        self.spaces.row = None;
        if self.spaces.input.read(cx).text().is_empty() {
            self.spaces.open = None;
        } else {
            self.spaces.input.update(cx, |input, cx| input.clear(cx));
        }
    }

    pub(super) fn on_space_search(&mut self, event: &InputEvent, cx: &mut Context<Self>) {
        if self.spaces.open.is_none() {
            return;
        }
        match event {
            InputEvent::Changed(query) => {
                self.spaces.row = (!query.trim().is_empty()).then_some(0);
                self.spaces.scroll.set_offset(Default::default());
                cx.notify();
            }
            InputEvent::HistoryPrev => self.step_in_space_menu(-1, cx),
            InputEvent::HistoryNext => self.step_in_space_menu(1, cx),
            InputEvent::Submitted(_) => self.take_space_row(cx),
            _ => {}
        }
    }

    /// Whether the open menu took a key that no field did.
    pub(super) fn on_space_menu_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        match key {
            "up" => self.step_in_space_menu(-1, cx),
            "down" => self.step_in_space_menu(1, cx),
            "enter" => self.take_space_row(cx),
            _ => return false,
        }
        true
    }

    fn step_in_space_menu(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = self.space_rows(cx).len() as isize;
        if count > 0 {
            let from = self.spaces.row.map_or(if by > 0 { -1 } else { count }, |row| row as isize);
            let row = (from + by).rem_euclid(count) as usize;
            self.spaces.row = Some(row);
            self.spaces.scroll.scroll_to_item(row);
            cx.notify();
        }
    }

    fn take_space_row(&mut self, cx: &mut Context<Self>) {
        let mut rows = self.space_rows(cx);
        match self.spaces.row.filter(|row| *row < rows.len()) {
            Some(row) => self.pick_from_space_menu(rows.swap_remove(row).name, cx),
            None => self.spaces.open = None,
        }
        cx.notify();
    }

    fn pick_from_space_menu(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        self.spaces.open = None;
        self.sidebar_scroll_handle.set_offset(point(px(0.0), px(0.0)));
        self.pick_workspace(name, cx);
    }

    /// All of them, or those with every word that is searched for in their name or folder.
    fn space_rows(&self, cx: &Context<Self>) -> Vec<Row> {
        let tabs = self.workspace_tabs();
        let all = tr(self.lang, "All", "全部");
        let query = self.spaces.input.read(cx).text().to_lowercase();
        let sessions = tabs.iter().map(|tab| tab.sessions).sum();
        let first = Row {
            name: None,
            label: all.to_string(),
            tab: WorkspaceTab { sessions, folder: "all".into(), ..Default::default() },
        };
        let rest = tabs.into_iter().map(|tab| Row { name: Some(tab.name.clone()), label: tab.name.clone(), tab });
        let fits = |row: &Row| {
            let text = format!("{}\n{}", row.label, row.tab.folder).to_lowercase();
            query.split_whitespace().all(|word| text.contains(word))
        };
        std::iter::once(first).chain(rest).filter(fits).collect()
    }

    pub(super) fn view_space_menu(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let (opener, is_gone) = self.exits.space_menu.shown()?;
        let (th, lang) = (self.theme, self.lang);
        let is_searched = self.workspace_tabs().len() >= SEARCHED_FROM;
        let picked = self.selected_workspace();
        let places = &self.spaces.places;
        let (left, top, width) = match opener {
            Opener::More => {
                let bar = places.bar.get();
                // The names begin 8 pixels into the bar, and end 4 above its end.
                (bar.left() + px(8.0), bar.bottom() - px(1.0), (f32::from(bar.size.width) - 16.0).max(216.0))
            }
            Opener::Header => {
                let name = places.header.get();
                (name.left(), name.bottom() + px(3.0), if is_searched { 216.0 } else { 182.0 })
            }
        };
        let rows = self.space_rows(cx);
        let is_empty = rows.is_empty();
        let rows = rows.into_iter().enumerate().map(|(n, row)| {
            let key = row.name.clone().unwrap_or_default();
            let is_picked = row.name.as_deref() == picked;
            let (waits, works, sessions) = (row.tab.waits, row.tab.works, row.tab.sessions);
            let name = row.name;
            menu_row(SharedString::from(format!("space-menu-row-{key}")), self.spaces.row == Some(n), th)
                .h(px(26.0))
                .min_h(px(26.0))
                .flex_shrink_0()
                .px(px(6.5))
                .gap(px(6.5))
                .rounded(px(6.0))
                // Not when the rows move below it, which they do for the keys.
                .on_mouse_move(cx.listener(move |app, _, _, cx| {
                    if app.spaces.row != Some(n) {
                        app.spaces.row = Some(n);
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |app, _, _, cx| {
                    if app.spaces.open.is_some() {
                        app.pick_from_space_menu(name.clone(), cx);
                    }
                }))
                .child(div().size(px(5.0)).flex_shrink_0().when(is_picked, |d| {
                    d.child(div().key(SharedString::from(format!("space-menu-on-{key}"))).child(status_dot(th.fg, 5.0)))
                }))
                .child(div().flex_1().min_w_0().truncate().child(row.label))
                .when(waits, |d| d.child(status_dot(terracotta(th), 6.0)))
                .when(works && !waits, |d| {
                    d.child(status_mark(format!("space-menu-at-{key}"), Status::Work, 12.0, th))
                })
                .when(is_searched && sessions > 0, |d| {
                    let count = div().text_size(px(11.0)).text_color(th.muted_fg);
                    d.child(count.child(format!("{sessions}")))
                })
        });
        let has_query = !self.spaces.input.read(cx).text().is_empty();
        let search = is_searched.then(|| {
            div()
                .key("space-menu-search")
                .h(px(26.0))
                .mb(px(3.0))
                .pl(px(6.5))
                .pr(px(4.0))
                .rounded(px(6.0))
                .bg(with_alpha(th.fg, 0.04))
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(6.0))
                .child(svg_icon("icons/search.svg", 12.0, th.muted_fg))
                .child(div().flex_1().min_w_0().child(self.spaces.input.clone()))
                .when(has_query, |d| {
                    d.child(
                        div()
                            .key("space-menu-clear")
                            .size(px(18.0))
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(move |s| s.bg(th.hover))
                            .on_click(cx.listener(|app, _, _, cx| app.step_back_in_space_menu(cx)))
                            .child(svg_icon("icons/x.svg", 11.0, th.muted_fg)),
                    )
                })
        });
        let none = div()
            .py(px(10.0))
            .flex()
            .justify_center()
            .text_size(px(13.0))
            .text_color(th.muted_fg)
            .child(tr(lang, "No matching workspaces", "没有匹配的工作区"));
        let room = (f32::from(window.viewport_size().height) * 0.55).min(420.0);
        let list = div()
            .relative()
            .child(
                div()
                    .id("space-menu-list")
                    .track_scroll(&self.spaces.scroll)
                    .max_h(px(room))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .children(rows)
                    .when(is_empty, |d| d.child(none)),
            )
            .children(render_overlay_scrollbar(&self.spaces.scroll, th));
        let card = context_menu("space-menu", width, th).children(search).child(list);
        let card = come_and_go("space-menu-anim", is_gone, -4.0, card);
        Some(div().absolute().left(left).top(top).child(card).into_any_element())
    }
}
