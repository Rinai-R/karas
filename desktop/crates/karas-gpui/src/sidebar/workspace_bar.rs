//! The workspaces to choose from, as in Alma: names that wrap above the sidebar's list, and the
//! picked one in its header once they are scrolled away. All of them are in a menu that either opens.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnimationExt, AnyElement, App, Bounds, CursorStyle, Div, Entity, FontWeight, Hsla, MouseButton,
    Pixels, Rgba, ScrollHandle, SharedString, SpringAnimation, Stateful, Window, canvas, div,
    prelude::*, px, relative,
};
use karas_core::system::i18n::{Lang, tr};

use crate::app::workspaces::WorkspaceTab;
use crate::sidebar::pane_row::DraggedSession;
use crate::ui::components::{status_dot, svg_icon};
use crate::ui::glide::ListOrigin;
use crate::ui::mark::Key;
use crate::ui::motion::{QUICK_SPRING, TAB_SPRING, come_and_go, detail_tooltip_view};
use crate::ui::status::terracotta;
use crate::ui::theme::{KarasTheme, with_alpha};

/// How many names show when there are too many, with the one for all.
const SHOWN: usize = 9;
const CHIP_H: f32 = 26.0;
const CHIP_RADIUS: f32 = 7.0;
const PRESSED: f32 = 0.96;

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
    picked: Rc<Cell<Option<Bounds<Pixels>>>>,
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

fn mix(from: Hsla, to: Hsla, t: f32) -> Hsla {
    let (from, to) = (Rgba::from(from), Rgba::from(to));
    let at = |a: f32, b: f32| a + (b - a) * t.clamp(0.0, 1.0);
    Rgba { r: at(from.r, to.r), g: at(from.g, to.g), b: at(from.b, to.b), a: at(from.a, to.a) }.into()
}

fn quick(to: f32) -> SpringAnimation<f32> {
    SpringAnimation::new(QUICK_SPRING).to(to).with_epsilon(0.002)
}

/// What the mouse is on, and what it holds down.
#[derive(Default)]
struct Mouse {
    over: Option<SharedString>,
    down: Option<SharedString>,
}

/// A name that lights up under the mouse and gives way when it is pressed. `content` draws what is
/// in it at a scale and in a color.
fn chip(
    id: SharedString,
    (is_lit, is_filled): (bool, bool),
    mouse: &Entity<Mouse>,
    th: KarasTheme,
    cx: &App,
    content: impl Fn(f32, Hsla) -> Div + 'static,
) -> Stateful<Div> {
    let now = mouse.read(cx);
    let (is_over, is_down) = (now.over.as_ref() == Some(&id), now.down.as_ref() == Some(&id));
    let (on_hover, on_down) = (mouse.clone(), mouse.clone());
    let let_go = |mouse: Entity<Mouse>| {
        move |_: &gpui::MouseUpEvent, _: &mut Window, cx: &mut App| {
            mouse.update(cx, |mouse, cx| {
                if mouse.down.take().is_some() {
                    cx.notify();
                }
            });
        }
    };
    let (hovered, pressed) = (id.clone(), id.clone());
    let lit = if is_lit || is_over { 1.0 } else { 0.0 };
    let fill = if is_filled { 1.0 } else { 0.0 };
    // Nothing in GPUI scales an element. A copy that isn't seen keeps the room it takes.
    let room = content(1.0, th.fg).invisible();
    let seen = div().absolute().inset_0().with_spring(
        "press",
        quick(if is_down { PRESSED } else { 1.0 }),
        move |el, scale| {
            let ground = div()
                .absolute()
                .inset(relative((1.0 - scale) / 2.0))
                .rounded(px(CHIP_RADIUS))
                .bg(th.hover)
                .with_spring("fill", quick(fill), |el, t| el.opacity(t.clamp(0.0, 1.0)));
            let ink = div()
                .absolute()
                .top_0()
                .bottom_0()
                // So that no rounding cuts the name off.
                .left(px(-0.5))
                .right(px(-0.5))
                .flex()
                .justify_center()
                .with_spring("ink", quick(lit), move |el, t| {
                    el.child(content(scale, mix(th.muted_fg, th.fg, t)))
                });
            el.child(ground).child(ink)
        },
    );
    div()
        .key(id)
        .relative()
        .h(px(CHIP_H))
        .max_w_full()
        .flex()
        .rounded(px(CHIP_RADIUS))
        .cursor(CursorStyle::PointingHand)
        .on_hover(move |is_over, _, cx| {
            on_hover.update(cx, |mouse, cx| {
                if *is_over {
                    mouse.over = Some(hovered.clone());
                } else if mouse.over.as_ref() == Some(&hovered) {
                    *mouse = Mouse::default();
                }
                cx.notify();
            });
        })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            on_down.update(cx, |mouse, cx| {
                mouse.down = Some(pressed.clone());
                cx.notify();
            });
        })
        .on_mouse_up(MouseButton::Left, let_go(mouse.clone()))
        .on_mouse_up_out(MouseButton::Left, let_go(mouse.clone()))
        .child(room)
        .child(seen)
}

fn row(scale: f32) -> Div {
    div()
        .h(px(CHIP_H))
        .min_w_0()
        .max_w_full()
        .px(px(9.0 * scale))
        .flex()
        .items_center()
        .gap(px(5.0 * scale))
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
            let place = is_picked.then(|| {
                let (origin, cell) = (origin.clone(), self.places.picked.clone());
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
                .inset_0()
            });
            let (on_pick, on_put) = (self.on_pick.clone(), self.on_put.clone());
            let put = name.clone();
            chip(id, (is_picked, is_over && !is_picked), &mouse, th, cx, move |scale, color| {
                row(scale)
                    .when(waits, |d| d.child(waits_dot(format!("sb-ws-waits-{key}"), scale, th)))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.5 * scale))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(color)
                            .child(label.clone()),
                    )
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
        // One pill behind them all glides to the picked one.
        let pill = self.places.picked.get().map(|at| {
            let spring =
                |to: Pixels| SpringAnimation::new(TAB_SPRING).to(f32::from(to)).with_epsilon(0.25);
            let fill = div().absolute().inset_0().with_spring(
                "press",
                quick(if is_down { PRESSED } else { 1.0 }),
                move |el, scale| {
                    let inset = relative((1.0 - scale) / 2.0);
                    let fill = div().absolute().inset(inset).rounded(px(CHIP_RADIUS));
                    el.child(fill.bg(th.selected))
                },
            );
            div()
                .absolute()
                .left_0()
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .child(
                            div()
                                .relative()
                                .h(at.size.height)
                                .child(fill)
                                .with_spring("width", spring(at.size.width), |el, w| {
                                    el.w(px(w.max(0.0)))
                                }),
                        )
                        .with_spring("left", spring(at.origin.x), |el, x| el.left(px(x))),
                )
                .with_spring("sb-ws-pill", spring(at.origin.y), |el, y| el.top(px(y)))
        });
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
        div()
            .relative()
            .px(px(8.0))
            .pt(px(2.0))
            .pb(px(4.0))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(2.0))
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
