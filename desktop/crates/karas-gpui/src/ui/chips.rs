//! Names to pick one from, as those of the workspaces in the sidebar: they wrap, and the picked one has
//! a ground that glides to it.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnimationExt, AnyElement, App, Bounds, CursorStyle, Div, Entity, FontWeight, Hsla, MouseButton,
    Pixels, Rgba, SharedString, SpringAnimation, Stateful, Window, canvas, div, prelude::*, px,
    relative,
};

use crate::ui::glide::ListOrigin;
use crate::ui::mark::Key;
use crate::ui::motion::{QUICK_SPRING, TAB_SPRING};
use crate::ui::theme::KarasTheme;

const CHIP_H: f32 = 26.0;
const CHIP_RADIUS: f32 = 7.0;
const PRESSED: f32 = 0.96;

/// Where the picked name was last laid out, among the others.
pub type Picked = Rc<Cell<Option<Bounds<Pixels>>>>;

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
pub struct Mouse {
    pub over: Option<SharedString>,
    pub down: Option<SharedString>,
}

/// A name that lights up under the mouse and gives way when it is pressed. `content` draws what is
/// in it at a scale and in a color.
pub fn chip(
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

pub fn row(scale: f32) -> Div {
    div()
        .h(px(CHIP_H))
        .min_w_0()
        .max_w_full()
        .px(px(9.0 * scale))
        .flex()
        .items_center()
        .gap(px(5.0 * scale))
}

/// A name as it is in a chip.
pub fn name(text: impl Into<SharedString>, scale: f32, color: Hsla) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_size(px(12.5 * scale))
        .font_weight(FontWeight::MEDIUM)
        .text_color(color)
        .child(text.into())
}

/// To be in the picked chip, for [`ground`] to be behind it.
pub fn place(origin: &ListOrigin, picked: &Picked) -> AnyElement {
    let (origin, picked) = (origin.clone(), picked.clone());
    canvas(
        move |bounds, window, _| {
            let at = Bounds::new(bounds.origin - origin.get(), bounds.size);
            if picked.replace(Some(at)) != Some(at) {
                window.request_animation_frame();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// The one ground behind them all, which glides to the picked one.
pub fn ground(id: &'static str, picked: &Picked, is_down: bool, th: KarasTheme) -> Option<AnyElement> {
    let at = picked.get()?;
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
    let ground = div()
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
        .with_spring(id, spring(at.origin.y), |el, y| el.top(px(y)));
    Some(ground.into_any_element())
}

/// What the chips are in, after what is behind them.
pub fn names() -> Div {
    div().relative().px(px(8.0)).pt(px(2.0)).pb(px(4.0)).flex().flex_wrap().items_center().gap(px(2.0))
}
