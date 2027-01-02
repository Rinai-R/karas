//! What the new session dialog and the pages of remote control are built from: rows that stand apart by
//! room alone, and buttons that have no ground until the pointer is on them.

use std::sync::Arc;

use gpui::{
    AnyElement, App, CursorStyle, Div, Entity, FontWeight, Hsla, MouseButton, SharedString, Stateful, Window,
    div, prelude::*, px, relative,
};

use karas_core::system::reason::Reason;

use crate::ui::components::{KarasTextInput, floating, svg_icon};
use crate::ui::mark::Key;
use crate::ui::motion::tooltip_view;
use crate::ui::theme::{KarasTheme, with_alpha};

/// How far everything is from the edges, and a list with rows of their own room less so.
pub const EDGE: f32 = 16.0;
pub const INSET: f32 = 8.0;
/// The room at either side of what a [`ghost`] says.
pub const GHOST_PAD: f32 = 8.0;

/// The theme for what is in a dialog: its card has nearly the color that lines and what is under the
/// pointer have in the window.
pub fn on_card(th: KarasTheme) -> KarasTheme {
    KarasTheme {
        hover: with_alpha(th.fg, 0.06),
        divider: with_alpha(th.fg, 0.08),
        border: with_alpha(th.fg, 0.13),
        ..th
    }
}

/// For what can't be used now.
pub fn faint(th: KarasTheme) -> Hsla {
    with_alpha(th.muted_fg, if th.dark { 0.78 } else { 0.86 })
}

/// The card of a dialog.
pub fn card<E: Styled>(el: E, th: KarasTheme) -> E {
    floating(el, 16.0, th).line_height(relative(1.4))
}

/// What dims the window behind a dialog.
pub fn dim(clear: bool, th: KarasTheme) -> Hsla {
    gpui::hsla(0.0, 0.0, 0.0, if clear || !th.dark { 0.30 } else { 0.48 })
}

pub fn title(text: impl Into<SharedString>, th: KarasTheme) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(px(14.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(th.fg)
        .child(text.into())
}

pub fn divider(th: KarasTheme) -> Div {
    div().h(px(1.0)).flex_shrink_0().bg(th.divider)
}

/// A button that is only an icon, in a square of `side`.
pub fn icon_button(
    id: impl Into<SharedString>,
    icon: &'static str,
    side: f32,
    th: KarasTheme,
    on_click: Arc<dyn Fn() + 'static>,
) -> Stateful<Div> {
    div()
        .key(id.into())
        .size(px(side))
        .flex_shrink_0()
        .rounded(px(7.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.bg(th.hover))
        .on_click(move |_, _, _| on_click())
        .child(svg_icon(icon, side * 0.5, th.muted_fg))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ghost {
    /// A way out.
    Quiet,
    Plain,
    /// What one most likely wants.
    Accent,
    /// It takes something away, and looks like that under the pointer.
    Removes,
    /// The same, asked for a second time.
    Sure,
}

/// A button without a ground. It takes no clicks without `on_click`.
pub fn ghost(
    id: impl Into<SharedString>,
    icon: Option<&'static str>,
    label: impl Into<SharedString>,
    kind: Ghost,
    th: KarasTheme,
    on_click: Option<Arc<dyn Fn() + 'static>>,
) -> Stateful<Div> {
    let (rest, over, ground) = match kind {
        Ghost::Quiet => (th.muted_fg, th.fg, th.hover),
        Ghost::Plain => (th.fg_secondary, th.fg, th.hover),
        Ghost::Accent => (th.primary, th.primary, with_alpha(th.primary, 0.13)),
        Ghost::Removes => (th.muted_fg, th.danger, with_alpha(th.danger, 0.12)),
        Ghost::Sure => (th.danger, th.danger, with_alpha(th.danger, 0.12)),
    };
    let color = if on_click.is_some() { rest } else { faint(th) };
    let weight = if kind == Ghost::Sure { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM };
    div()
        .key(id.into())
        .h(px(26.0))
        .px(px(GHOST_PAD))
        .flex_shrink_0()
        .rounded(px(6.0))
        .flex()
        .items_center()
        .gap(px(5.0))
        .whitespace_nowrap()
        .text_size(px(12.0))
        .font_weight(weight)
        .text_color(color)
        .children(icon.map(|icon| svg_icon(icon, 13.0, color)))
        .child(label.into())
        .when_some(on_click, |d, on_click| {
            d.cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(ground).text_color(over))
                .active(|s| s.opacity(0.74))
                .on_click(move |_, _, cx| {
                    // A row it is in may do something else.
                    cx.stop_propagation();
                    on_click();
                })
        })
}

/// Buttons at the right end of a page. What the last one says ends where the fields above it do.
pub fn foot(buttons: impl IntoIterator<Item = AnyElement>) -> Div {
    div().flex().items_center().justify_end().gap(px(4.0)).mr(px(-GHOST_PAD)).children(buttons)
}

/// How a computer or device is, as the dot before its name says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dot {
    On,
    /// Someone has to do something.
    Asks,
    Off,
}

pub fn dot(dot: Dot, size: f32, th: KarasTheme) -> Div {
    let base = div().size(px(size)).flex_shrink_0().rounded_full();
    match dot {
        Dot::On => base.bg(th.success),
        Dot::Asks => base.bg(th.warning),
        Dot::Off => base.border_1().border_color(faint(th)),
    }
}

/// A short word beside a name, such as how it is reached. `scale` is for a name that gives way.
pub fn tag(text: &'static str, scale: f32, th: KarasTheme) -> Div {
    div()
        .h(px(17.0 * scale))
        .px(px(5.0 * scale))
        .flex_shrink_0()
        .rounded(px(4.0))
        .border_1()
        .border_color(th.border)
        .flex()
        .items_center()
        .text_size(px(10.5 * scale))
        .font_family(th.fonts.mono)
        .text_color(th.muted_fg)
        .child(text)
}

/// What is wrong, in one line, and what can be done about it.
pub fn alert(
    id: &'static str,
    text: impl Into<SharedString>,
    color: Hsla,
    buttons: impl IntoIterator<Item = AnyElement>,
) -> Stateful<Div> {
    div()
        .key(id)
        .min_h(px(34.0))
        .flex()
        .items_center()
        .gap(px(7.0))
        .text_size(px(12.0))
        .text_color(color)
        .child(svg_icon("icons/info.svg", 14.0, color))
        .child(div().flex_1().min_w_0().child(text.into()))
        .child(div().flex().flex_shrink_0().items_center().gap(px(2.0)).children(buttons))
}

/// Has an [`alert`] say all there is to know once the pointer rests on it.
pub fn tell_all(alert: Stateful<Div>, why: &Reason, th: KarasTheme) -> Stateful<Div> {
    alert.when_some(why.whole.clone(), |alert, whole| alert.tooltip(tooltip_view(whole, None, th)))
}

pub fn field_label(text: &'static str, th: KarasTheme) -> Div {
    div().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(th.muted_fg).child(text)
}

/// A field with a fine border, which tells when it has the keyboard.
#[derive(IntoElement)]
pub struct Field {
    id: &'static str,
    input: Entity<KarasTextInput>,
    height: f32,
    /// As wide as what is typed gets, in the middle.
    middle: Option<f32>,
    th: KarasTheme,
}

impl Field {
    pub fn new(id: &'static str, input: &Entity<KarasTextInput>, th: KarasTheme) -> Self {
        Self { id, input: input.clone(), height: 34.0, middle: None, th }
    }

    pub fn height(self, height: f32) -> Self {
        Self { height, ..self }
    }

    pub fn middle(self, width: f32) -> Self {
        Self { middle: Some(width), ..self }
    }
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, input, height, middle, th } = self;
        let has_keys = input.read(cx).focus_handle.is_focused(window);
        let focus = input.clone();
        div()
            .key(id)
            .h(px(height))
            .w_full()
            .px(px(10.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.0))
            .border_1()
            .border_color(if has_keys { th.primary } else { th.border })
            .bg(with_alpha(th.fg, 0.045))
            .cursor(CursorStyle::IBeam)
            // The text itself is only as tall as what is written.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                let handle = focus.read(cx).focus_handle.clone();
                window.focus(&handle, cx);
            })
            .child(match middle {
                Some(width) => div().w(px(width)).child(input),
                None => div().flex_1().min_w_0().child(input),
            })
    }
}
