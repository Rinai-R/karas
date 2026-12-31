//! The bar where the mouse left a finished selection, with what can be done with it. One for every
//! feed text can be selected in.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, BoxShadow, CursorStyle, Element, ElementId, GlobalElementId, Hsla,
    InspectorElementId, LayoutId, Pixels, Point, ScrollHandle, Size, Window, div, point,
    prelude::*, px, size,
};

use crate::chat_selection::SelectionEnd;
use crate::components::{floating, svg_icon};
use crate::mark::Key;
use crate::motion::come_and_go;
use crate::theme::{KarasTheme, with_alpha};

/// Little more than a line of text, to fit beside one without touching those around it.
const BAR_H: f32 = 28.0;
/// Between the bar and the line the mouse was let go on.
const GAP: f32 = 6.0;
/// Between the bar and the edges of the view.
const MARGIN: f32 = 8.0;

/// Of the line the mouse was let go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Above,
    Below,
}

impl Side {
    fn top(self, line: &Range<Pixels>) -> Pixels {
        match self {
            Side::Above => line.start - px(GAP + BAR_H),
            Side::Below => line.end + px(GAP),
        }
    }

    /// The other one if only that has room for the bar in what is `seen`.
    pub fn with_room(self, line: &Range<Pixels>, seen: &Range<Pixels>) -> Side {
        let other = if self == Side::Above { Side::Below } else { Side::Above };
        let fits = |side: Side| {
            let top = side.top(line);
            top >= seen.start + px(MARGIN) && top + px(BAR_H + MARGIN) <= seen.end
        };
        if !fits(self) && fits(other) { other } else { self }
    }
}

/// One action of the bar.
pub struct SelectionAction {
    pub id: &'static str,
    pub icon: &'static str,
    pub label: &'static str,
    pub run: Arc<dyn Fn() + 'static>,
}

/// The bar where the mouse left what is `shown` as selected in what `scroll` tracks, and whether it
/// is on its way out. The first of the `actions` leads. Must be a child of the element that scrolls:
/// it moves with the text.
pub fn render_selection_bar(
    shown: Option<(&Rc<SelectionEnd>, bool)>,
    scroll: &ScrollHandle,
    actions: Vec<SelectionAction>,
    th: KarasTheme,
) -> Option<AnyElement> {
    let (end, gone) = shown?;
    let (tint, more) = if th.dark { (0.2, 0.32) } else { (0.13, 0.22) };
    let actions = actions.into_iter().enumerate().map(|(n, action)| {
        let (leads, run) = (n == 0, action.run);
        div()
            .key(action.id)
            .h_full()
            .px(px(8.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .cursor(CursorStyle::PointingHand)
            .text_size(px(12.5))
            .text_color(th.fg)
            .whitespace_nowrap()
            .map(|d| match leads {
                true => d
                    .bg(with_alpha(th.primary, tint))
                    .hover(move |s| s.bg(with_alpha(th.primary, more))),
                false => d.hover(move |s| s.bg(with_alpha(th.fg, 0.09))),
            })
            .active(|s| s.opacity(0.72))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                run();
            })
            .child(svg_icon(action.icon, 13.5, if leads { th.primary } else { th.muted_fg }))
            .child(action.label)
    });
    // That of a menu would darken the lines around it.
    let shade = gpui::hsla(0.0, 0.0, 0.0, if th.dark { 0.34 } else { 0.12 });
    let shade = BoxShadow::new(px(0.0), px(2.0), shade).blur_radius(px(7.0));
    let bar = floating(div(), 8.0, th)
        .bg(ground(th))
        .border_color(with_alpha(th.fg, if th.dark { 0.16 } else { 0.13 }))
        .shadow(vec![shade])
        .key("selection-bar")
        .occlude()
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .h(px(BAR_H))
        .p(px(2.0))
        .flex()
        .items_center()
        .gap(px(2.0))
        .children(actions);
    let bar = come_and_go("selection-bar-anim", gone, 4.0, bar);
    Some(
        Beside {
            end: end.clone(),
            scroll: scroll.clone(),
            bar: div().absolute().top_0().left_0().child(bar).into_any_element(),
        }
        .into_any_element(),
    )
}

/// What floats has to stand out from the pane, and some themes have menus darker than that.
fn ground(th: KarasTheme) -> Hsla {
    if !th.dark || th.popover.l > th.canvas_bg.l { th.popover } else { th.card }
}

/// Puts the bar where the mouse was let go, once it is known how wide it is.
struct Beside {
    end: Rc<SelectionEnd>,
    scroll: ScrollHandle,
    bar: AnyElement,
}

impl Element for Beside {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.bar.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = self.scroll.bounds();
        let content = view.origin + point(px(0.0), self.scroll.offset().y);
        let seen = Bounds::new(view.origin - content, view.size);
        // It is measured higher while it comes and goes.
        let place = content + place(&self.end, seen, size(bounds.size.width, px(BAR_H)));
        let shift = place - bounds.origin;
        let shift = point(shift.x.round(), shift.y.round());
        window.with_element_offset(shift, |window| self.bar.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.bar.paint(window, cx);
    }
}

/// Where a bar of this size goes: next to the line the mouse was let go on, centred on the mouse. All
/// of it is in what is `seen` for as long as any of the line is, and then leaves with it.
fn place(end: &SelectionEnd, seen: Bounds<Pixels>, bar: Size<Pixels>) -> Point<Pixels> {
    let room = seen.inset(px(MARGIN));
    let left = (end.x - bar.width / 2.0).min(room.right() - bar.width).max(room.left());
    let top = end.side.with_room(&end.line, &(seen.top()..seen.bottom())).top(&end.line);
    let is_seen = end.line.end > seen.top() && end.line.start < seen.bottom();
    let top = if is_seen { top.min(room.bottom() - bar.height).max(room.top()) } else { top };
    point(left, top)
}
