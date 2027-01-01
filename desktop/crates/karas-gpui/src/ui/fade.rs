//! Text that fades out towards the edge where what it is in is cut off. The text itself does:
//! a ground drawn over it would show as a band in a window that lets the desktop through.

use std::cell::RefCell;
use std::ops::Range;

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, InspectorElementId,
    LayoutId, Pixels, StyledText, TextLayout, Window, canvas, div, point, prelude::*, px, size,
};

/// Low enough that no step can be seen.
const STRIP: Pixels = px(3.0);

/// Letters may reach out of their line by this much.
const OVERHANG: Pixels = px(4.0);

thread_local! {
    static FADE: RefCell<Option<Range<Pixels>>> = const { RefCell::new(None) };
}

/// What is laid out from now on fades out over this height of the window.
pub fn set_fade(fade: Option<Range<Pixels>>) {
    FADE.set(fade);
}

/// The text of `layout` in strips that are fainter the further down they are, to be painted in place
/// of the text. None if it doesn't fade.
pub fn faded(
    layout: &TextLayout,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let Some(fade) = FADE.with_borrow(Clone::clone) else { return Vec::new() };
    if bounds.bottom() <= fade.start || bounds.top() >= fade.end {
        return Vec::new();
    }
    let end = fade.end.min(bounds.bottom());
    // GPUI draws no letter in a strip that is further below the top of its line than its font is
    // high, though letters of another font may reach there. So the last strip of a line ends with it.
    let line = f32::from(layout.line_height());
    let mut reach = line;
    for laid_out in layout.line_layouts() {
        for run in laid_out.runs() {
            let font = window.text_system().bounding_box(run.font_id, laid_out.font_size());
            reach = reach.min(font.size.height.into());
        }
    }
    let begin = |at: Pixels, window: &Window| {
        let into = f32::from(at - bounds.top()).rem_euclid(line);
        // Between two pixels, both strips would draw what is there.
        window.pixel_snap(if into + 1.0 > reach { at + px(line - into) } else { at })
    };
    let mut strips = Vec::new();
    let mut add = |from: Pixels, to: Pixels, opacity: f32, window: &mut Window| {
        let layout = layout.clone();
        let text = canvas(
            |_, _, _| {},
            move |_, (), window, cx| {
                // What fails to shape has been logged when it was laid out.
                let _ = layout.paint_background(window, cx);
                let _ = layout.paint_foreground(window, cx);
            },
        );
        let room = size(bounds.size.width + OVERHANG * 2.0, to - from);
        let mut strip = div()
            .w(room.width)
            .h(room.height)
            .overflow_hidden()
            .opacity(opacity)
            .child(text.size_full())
            .into_any_element();
        let at = point(bounds.left() - OVERHANG, from);
        strip.prepaint_as_root(at, room.map(AvailableSpace::Definite), window, cx);
        strips.push(strip);
    };
    let first = begin(fade.start, window);
    let mut from = bounds.top() - OVERHANG;
    if from < first {
        add(from, first, 1.0, window);
        from = first;
    }
    while from < end {
        let to = begin(from + STRIP, window).min(end);
        add(from, to, ((fade.end - (from + to) / 2.0) / (fade.end - fade.start)).min(1.0), window);
        from = to;
    }
    strips
}

/// Text that can't be selected, such as the mark before a list's item.
pub struct FadingText(pub StyledText);

impl Element for FadingText {
    type RequestLayoutState = ();
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.0.request_layout(None, None, window, cx)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        self.0.prepaint(None, None, bounds, &mut (), window, cx);
        faded(self.0.layout(), bounds, window, cx)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        strips: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if strips.is_empty() {
            self.0.paint(None, None, bounds, &mut (), &mut (), window, cx);
        }
        for strip in strips {
            strip.paint(window, cx);
        }
    }
}
