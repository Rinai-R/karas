//! The workspaces to choose from, as in Alma: names that wrap above the sidebar's list, and the
//! picked one in its header once they are scrolled away. All of them are in a menu that either opens.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, CursorStyle, FontWeight, MouseButton, Pixels, ScrollHandle, SharedString,
    Window, canvas, div, prelude::*, px,
};
use karas_core::system::i18n::{Lang, tr};

use crate::app::workspaces::WorkspaceTab;
use crate::sidebar::pane_row::DraggedSession;
use crate::ui::chips::{Mouse, Picked, chip, ground, name as name_text, names, place, row};
use crate::ui::components::{status_dot, svg_icon};
use crate::ui::glide::ListOrigin;
use crate::ui::mark::Key;
use crate::ui::motion::{come_and_go, detail_tooltip_view};
use crate::ui::status::terracotta;
use crate::ui::theme::{KarasTheme, with_alpha};

/// How many names show when there are too many, with the one for all.
const SHOWN: usize = 9;

/// What opened the menu, which comes up below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opener {
    More,
    Header,
}

/// Where things were last laid out.
#[derive(Clone, Default)]
pub struct BarPlaces {
    /// The picked one, within the bar.
    picked: Picked,
    /// In the window.
    pub bar: Rc<Cell<Bounds<Pixels>>>,
    pub header: Rc<Cell<Bounds<Pixels>>>,
    /// The list is scrolled past the bar.
    pub is_past: Rc<Cell<bool>>,
}

impl BarPlaces {
    /// The bar isn't there.
    pub fn forget(&self) {
        self.picked.set(None);
        self.is_past.set(false);
    }
}

/// Those that show, and those behind "+N".
fn fold<'a>(
    tabs: &'a [WorkspaceTab],
    picked: Option<&str>,
) -> (Vec<&'a WorkspaceTab>, Vec<&'a WorkspaceTab>) {
    let mut shown: Vec<_> = tabs.iter().collect();
    // One alone isn't put away: "+1" would take its room.
    if 1 + shown.len() <= SHOWN + 1 {
        return (shown, Vec::new());
    }
    let mut rest = shown.split_off(SHOWN - 1);
    if let Some(at) = rest.iter().position(|tab| Some(tab.name.as_str()) == picked) {
        std::mem::swap(&mut rest[at], &mut shown[SHOWN - 2]);
    }
    (shown, rest)
}

/// A dot as in Alma: something in there waits. The mark of it is on the session's own row.
fn waits_dot(id: String, scale: f32, th: KarasTheme) -> impl IntoElement {
    let dot = status_dot(terracotta(th), 5.0 * scale);
    div().key(SharedString::from(id)).flex_shrink_0().child(dot)
}

/// The names. A session from outside the bots can be dropped on one.
#[derive(IntoElement)]
pub struct WorkspaceBar {
    pub workspaces: Vec<WorkspaceTab>,
    /// `None` is all of them.
    pub picked: Option<String>,
    pub is_menu_open: bool,
    pub places: BarPlaces,
    /// The list it is in.
    pub scroll: ScrollHandle,
    pub on_pick: Arc<dyn Fn(Option<String>)>,
    pub on_put: Arc<dyn Fn(String, Option<String>)>,
    pub on_menu: Arc<dyn Fn(Opener)>,
    pub lang: Lang,
    pub th: KarasTheme,
}

impl RenderOnce for WorkspaceBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let th = self.th;
        let (shown, rest) = fold(&self.workspaces, self.picked.as_deref());
        let mouse = window.use_keyed_state("sb-ws-mouse", cx, |_, _| Mouse::default());
        let origin = ListOrigin::default();
        let name_chip = |name: Option<String>, waits: bool| {
            let is_picked = self.picked == name;
            let key = name.clone().unwrap_or_default();
            let id = SharedString::from(format!("sb-ws-chip-{key}"));
            let label: SharedString = match &name {
                Some(name) => name.clone().into(),
                None => tr(self.lang, "All", "全部").into(),
            };
            let is_over = mouse.read(cx).over.as_ref() == Some(&id);
            let place = is_picked.then(|| place(&origin, &self.places.picked));
            let (on_pick, on_put) = (self.on_pick.clone(), self.on_put.clone());
            let put = name.clone();
            chip(id, (is_picked, is_over && !is_picked), &mouse, th, cx, move |scale, color| {
                row(scale)
                    .when(waits, |d| d.child(waits_dot(format!("sb-ws-waits-{key}"), scale, th)))
                    .child(name_text(label.clone(), scale, color))
            })
            .children(place)
            .can_drop(|d, _, _| d.downcast_ref::<DraggedSession>().is_some_and(|d| !d.owned))
            .drag_over::<DraggedSession>(move |s, _, _, _| s.bg(with_alpha(th.primary, 0.20)))
            .on_drop(move |d: &DraggedSession, _, _| on_put(d.pane_id.clone(), put.clone()))
            .on_click(move |_, _, _| on_pick(name.clone()))
        };
        let mut chips = vec![name_chip(None, false)];
        chips.extend(shown.iter().map(|tab| name_chip(Some(tab.name.clone()), tab.waits)));
        if !rest.is_empty() {
            let id = SharedString::from("sb-ws-more");
            let (rest, waits) = (rest.len(), rest.iter().any(|tab| tab.waits));
            let on_menu = self.on_menu.clone();
            let is_lit = self.is_menu_open || mouse.read(cx).over.as_ref() == Some(&id);
            let tip = match self.lang {
                Lang::En => format!("{rest} more"),
                Lang::Zh => format!("还有 {rest} 个工作区"),
            };
            let more = chip(id, (is_lit, is_lit), &mouse, th, cx, move |scale, color| {
                row(scale)
                    .when(waits, |d| d.child(waits_dot("sb-ws-more-waits".into(), scale, th)))
                    .child(
                        div()
                            .text_size(px(12.0 * scale))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(color)
                            .child(format!("+{rest}")),
                    )
                    .child(svg_icon("icons/chevron-down.svg", 10.5 * scale, with_alpha(color, 0.8)))
            });
            let more = more
                // Else the click would close the menu and open it again.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .when(!self.is_menu_open, |d| d.tooltip(detail_tooltip_view(tip.into(), None, th)))
                .on_click(move |_, _, _| on_menu(Opener::More));
            chips.push(more);
        }
        let picked = format!("sb-ws-chip-{}", self.picked.as_deref().unwrap_or_default());
        let is_down = mouse.read(cx).down.as_deref() == Some(picked.as_str());
        let pill = ground("sb-ws-pill", &self.places.picked, is_down, th);
        let (places, scroll) = (self.places.clone(), self.scroll.clone());
        let probe = canvas(
            move |bounds, window, _| {
                origin.set(bounds.origin);
                places.bar.set(bounds);
                let is_past = bounds.bottom() < scroll.bounds().top();
                if places.is_past.replace(is_past) != is_past {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        );
        names()
            .child(probe.absolute().top_0().left_0().size_full())
            .children(pill)
            .children(chips)
    }
}

/// The picked workspace in the header of the sidebar, for which there are `room` pixels. `is_gone`
/// while it goes again.
pub fn header_name(
    name: SharedString,
    room: f32,
    is_gone: bool,
    is_menu_open: bool,
    places: &BarPlaces,
    on_menu: Arc<dyn Fn(Opener)>,
    th: KarasTheme,
) -> AnyElement {
    // In the narrowest sidebar there is just room for a short name.
    let is_tight = room < 64.0;
    let header = places.header.clone();
    let button = div()
        .key("sb-ws-name")
        .relative()
        .h(px(28.0))
        .min_w_0()
        .px(px(if is_tight { 3.0 } else { 6.0 }))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .gap(px(4.0))
        .cursor(CursorStyle::PointingHand)
        .when(is_menu_open, |d| d.bg(th.hover))
        .hover(move |s| s.bg(th.hover))
        .active(|s| s.opacity(0.74))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(!is_menu_open, |d| d.tooltip(detail_tooltip_view(name.clone(), None, th)))
        .on_click(move |_, _, _| on_menu(Opener::Header))
        .child(canvas(move |bounds, _, _| header.set(bounds), |_, _, _, _| {}).absolute().inset_0())
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(if is_tight { 12.0 } else { 13.0 }))
                .text_color(with_alpha(th.fg, 0.80))
                .child(name),
        )
        .when(!is_tight, |d| {
            let chevron = svg_icon("icons/chevron-down.svg", 11.0, th.muted_fg);
            d.child(div().flex_shrink_0().child(chevron))
        });
    come_and_go("sb-ws-name-anim", is_gone, 4.0, div().min_w_0().flex().child(button))
}
