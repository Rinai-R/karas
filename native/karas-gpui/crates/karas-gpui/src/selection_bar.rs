//! The bar beside a finished selection, with what can be done with it. One for every feed text can
//! be selected in.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, BoxShadow, CursorStyle, Element, ElementId, GlobalElementId, Hsla,
    InspectorElementId, LayoutId, Pixels, Point, ScrollHandle, Size, StyleRefinement, Window, div,
    point, prelude::*, px, size,
};
use karas_core::i18n::{Lang, tr};

use crate::chat_selection::{SelectionSpan, Surface, selection_span};
use crate::components::{floating, svg_icon};
use crate::mark::Key;
use crate::motion::{come_and_go, tooltip_view};
use crate::theme::{KarasTheme, with_alpha};

/// Little more than a line of text, to fit beside one without touching those around it.
const BAR_H: f32 = 28.0;
/// Between the bar and the text it belongs to.
const GAP: f32 = 7.0;
/// Between the bar and the edges of the view.
const MARGIN: f32 = 8.0;

/// What a bar belongs to, and whether that was just copied.
pub struct Marked {
    pub span: Rc<SelectionSpan>,
    pub copied: bool,
}

/// `None` while nothing is selected in `surface`.
pub fn marked_in(surface: Surface, scroll: &ScrollHandle, copied: bool) -> Option<Marked> {
    let span = selection_span(surface, scroll.bounds())?;
    Some(Marked { span: Rc::new(span), copied })
}

/// One action of the bar.
pub struct SelectionAction {
    pub id: &'static str,
    pub icon: &'static str,
    pub label: &'static str,
    pub run: Arc<dyn Fn() + 'static>,
}

/// The bar beside what is `shown` as selected in what `scroll` tracks, and whether it is on its way
/// out. The first of the `actions` leads, and copying comes last. Must be a child of the element
/// that scrolls: it moves with the text.
pub fn render_selection_bar(
    shown: Option<(&Marked, bool)>,
    scroll: &ScrollHandle,
    actions: Vec<SelectionAction>,
    copy: (&'static str, Arc<dyn Fn() + 'static>),
    lang: Lang,
    th: KarasTheme,
) -> Option<AnyElement> {
    let (marked, gone) = shown?;
    let button = |id: &'static str, run: Arc<dyn Fn() + 'static>| {
        div()
            .key(id)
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
            .active(|s| s.opacity(0.72))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                run();
            })
    };
    let (tint, more) = if th.dark { (0.2, 0.32) } else { (0.13, 0.22) };
    let quiet = move |s: StyleRefinement| s.bg(with_alpha(th.fg, 0.09));
    let alone = actions.is_empty();
    let actions = actions.into_iter().enumerate().map(|(n, action)| {
        let leads = n == 0;
        button(action.id, action.run)
            .map(|d| match leads {
                true => d
                    .bg(with_alpha(th.primary, tint))
                    .hover(move |s| s.bg(with_alpha(th.primary, more))),
                false => d.hover(quiet),
            })
            .child(svg_icon(action.icon, 13.5, if leads { th.primary } else { th.muted_fg }))
            .child(action.label)
    });
    let (id, run) = copy;
    let label = tr(lang, "Copy", "复制");
    let icon = match marked.copied {
        true => div().key("selection-copied").child(svg_icon("icons/check.svg", 13.5, th.success)),
        false => div().key("selection-copy").child(svg_icon("icons/copy.svg", 13.5, th.muted_fg)),
    };
    let copy = button(id, run).hover(quiet).child(icon).map(|d| match alone {
        true => d.child(label),
        false => d.tooltip(tooltip_view(label, Some("⌘C"), th)),
    });
    let line = div().w(px(1.0)).h(px(14.0)).mx(px(2.0)).bg(with_alpha(th.fg, 0.14));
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
        .children(actions)
        .when(!alone, |d| d.child(line))
        .child(copy);
    let bar = come_and_go("selection-bar-anim", gone, 4.0, bar);
    Some(
        Beside {
            span: marked.span.clone(),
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

/// Puts the bar where it hides least, once it is known how wide it is.
struct Beside {
    span: Rc<SelectionSpan>,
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
        let place = content + place(&self.span, seen, size(bounds.size.width, px(BAR_H)));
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

/// Where a bar of this size goes: near what is selected, where it hides the least text and none that
/// is selected. That is above it, below it, or level with one of the lines there, on the right of the
/// text if there is room. All of it is in what is `seen` for as long as any of the selection is.
fn place(span: &SelectionSpan, seen: Bounds<Pixels>, bar: Size<Pixels>) -> Point<Pixels> {
    let room = seen.inset(px(MARGIN));
    let (gap, half) = (px(GAP), bar.height / 2.0);
    let across = |x: Pixels| x.min(room.right() - bar.width).max(room.left());
    let (above, below) = (span.start.y - gap - bar.height, span.end.y + gap);

    // Those at the ends of what can be seen of the selection, and two more around it.
    let fits = |y: Pixels| y >= room.top() && y + bar.height <= room.bottom();
    let level = span.lines.iter().filter(|line| fits(line.letters.center().y - half));
    let level: Vec<_> = level.collect();
    let around = |at: usize| &level[at.saturating_sub(2)..(at + 3).min(level.len())];
    let first = level.iter().position(|line| line.selected).map(around);
    let last = level.iter().rposition(|line| line.selected).map(around);
    let near = first.into_iter().chain(last).flatten();
    let tops = [above, below].into_iter().filter(|y| fits(*y));
    let tops = tops.chain(near.map(|line| line.letters.center().y - half));

    let left = across(span.start.x - px(4.0));
    let places = tops.flat_map(|y| {
        let level = span.lines.iter().map(|line| line.letters);
        let level = level.filter(|line| line.bottom() > y && line.top() < y + bar.height);
        let end = level.fold(room.left(), |end, line| end.max(line.right()));
        let beside = end + gap + px(3.0);
        let beside = (beside + bar.width <= room.right()).then_some(point(beside, y));
        [Some(point(left, y)), beside].into_iter().flatten()
    });
    let cost = |at: Point<Pixels>| {
        let bar = Bounds::new(at, bar);
        let (mut hides, mut away) = (0.0, f32::INFINITY);
        for line in &span.lines {
            let hidden = line.letters.intersect(&bar).size;
            if hidden.width > px(0.0) && hidden.height > px(0.0) {
                let area = f32::from(hidden.width) * f32::from(hidden.height);
                // One line that can't be read is better than two that are cut.
                hides += 400.0 + if line.selected { area * 20.0 } else { area };
            }
            if let Some(marked) = span.marked(line) {
                let apart = |a: Pixels, b: Pixels| f32::from(a.max(b)).max(0.0);
                let x = apart(marked.left() - bar.right(), bar.left() - marked.right());
                let y = apart(marked.top() - bar.bottom(), bar.top() - marked.bottom());
                away = away.min(x + y);
            }
        }
        // To hide one line less it may be at least 40 pixels further off.
        hides + away.min(1000.0) * 10.0 + if at.y >= below { 40.0 } else { 0.0 }
    };
    let best = places.map(|at| (at, cost(at))).min_by(|a, b| a.1.total_cmp(&b.1));
    // Without a place in the view it leaves with the text.
    best.map_or(point(left, if span.end.y < room.top() { below } else { above }), |(at, _)| at)
}
