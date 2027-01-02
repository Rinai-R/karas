//! The column a conversation is written in: how wide it is, the edges it is widened by, and what
//! keeps the reader's place while its text breaks anew.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, CursorStyle, Div, Element, ElementId, GlobalElementId,
    InspectorElementId, LayoutId, MouseButton, Pixels, ScrollHandle, Window, canvas, div, point,
    prelude::*, px,
};
use karas_core::system::config::CHAT_WIDTHS;

use crate::ui::mark::Key;
use crate::ui::theme::{KarasTheme, with_alpha};

/// The least room left and right of the column. The edges to pull at lie in it.
pub const COLUMN_PAD: f32 = 24.0;
const EDGE_W: f32 = 9.0;

/// How wide the column is where there is this much room for the conversation.
fn column_in(room: Pixels, width: u32) -> f32 {
    (f32::from(room) - 2.0 * COLUMN_PAD).min(width as f32)
}

/// The column being made wider or narrower by one of its edges.
pub struct ColumnDrag {
    /// 1 for the right edge, -1 for the left one.
    side: f32,
    from_x: f32,
    from: f32,
    /// The most there is room for.
    room: f32,
    /// The width in the settings before.
    pub was: u32,
}

impl ColumnDrag {
    pub fn new(side: f32, x: f32, room: Pixels, width: u32) -> Self {
        let from = column_in(room, width);
        Self { side, from_x: x, from, room: column_in(room, u32::MAX), was: width }
    }

    /// The width for the mouse being at `x`. The column stays in the middle, so both edges move.
    pub fn width_at(&self, x: f32) -> u32 {
        let width = self.from + 2.0 * self.side * (x - self.from_x);
        if width >= self.room {
            // No less than it was: a wider window may have room for that again.
            return self.was.max(clamped(self.room));
        }
        clamped(width)
    }
}

fn clamped(width: f32) -> u32 {
    (width.round() as u32).clamp(*CHAT_WIDTHS.start(), *CHAT_WIDTHS.end())
}

/// The edges of the column. `on_press` gets the side, where the mouse is, and how often it was
/// clicked.
pub fn column_edges(
    width: u32,
    dragged: bool,
    th: KarasTheme,
    on_press: Arc<dyn Fn(f32, f32, usize) + 'static>,
) -> Div {
    let edge = |id: &'static str, side: f32| {
        let on_press = on_press.clone();
        let line = with_alpha(th.primary, 0.55);
        div()
            .key(id)
            .group(id)
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(EDGE_W))
            .map(|d| if side < 0.0 { d.left(px(-EDGE_W - 5.0)) } else { d.right(px(-EDGE_W - 5.0)) })
            .flex()
            .justify_center()
            .cursor(CursorStyle::ResizeLeftRight)
            // Has it redrawn when the pointer comes and goes.
            .hover(|s| s)
            .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                cx.stop_propagation();
                on_press(side, f32::from(ev.position.x), ev.click_count);
            })
            .child(
                div()
                    .w(px(2.0))
                    .h_full()
                    .when(dragged, |d| d.bg(line))
                    .group_hover(id, move |s| s.bg(line)),
            )
    };
    div().absolute().inset_0().px(px(COLUMN_PAD)).child(
        div()
            .relative()
            .w_full()
            .h_full()
            .max_w(px(width as f32))
            .mx_auto()
            .child(edge("chat-edge-left", -1.0))
            .child(edge("chat-edge-right", 1.0)),
    )
}

/// The row the reader is at, and where it is laid out this time.
#[derive(Clone)]
pub struct Place {
    pub row: usize,
    laid_out: Rc<Cell<Option<LayoutId>>>,
}

impl Place {
    pub fn of(scroll: &ScrollHandle) -> Self {
        Self { row: scroll.logical_scroll_top().0, laid_out: Rc::default() }
    }

    /// Wraps the row this is about.
    pub fn mark(&self, row: AnyElement) -> AnyElement {
        Marked { row, laid_out: self.laid_out.clone() }.into_any_element()
    }
}

/// The notes below parts of replies, by their ids: how far below the top of the conversation each was
/// in the last frame and how high, and where it is laid out in this one.
#[derive(Clone, Default)]
pub struct NoteCells {
    was: Rc<RefCell<HashMap<String, (Pixels, Pixels)>>>,
    laid_out: Rc<RefCell<Vec<(String, Rc<Cell<Option<LayoutId>>>)>>>,
    /// The column has another width, so they may have another height.
    stale: Rc<Cell<bool>>,
}

impl NoteCells {
    /// How high one is that is far from what is seen, and so needn't be drawn.
    pub fn is_far(&self, id: &str, scroll: &ScrollHandle) -> Option<Pixels> {
        let (from, high) = (-scroll.offset().y, scroll.bounds().size.height);
        let (at, height) = self.was.borrow().get(id).copied().filter(|_| !self.stale.get())?;
        (at + height < from - high || at > from + high * 2.0).then_some(height)
    }

    pub fn mark(&self, id: &str, cell: AnyElement) -> AnyElement {
        let laid_out = Rc::new(Cell::new(None));
        self.laid_out.borrow_mut().push((id.to_string(), laid_out.clone()));
        Marked { row: cell, laid_out }.into_any_element()
    }

    /// Whether any changed its height, and by how much those that are wholly above `seen` did.
    fn follow(&self, top: Pixels, seen: Pixels, window: &mut Window) -> (bool, Pixels) {
        let cells = self.laid_out.take().into_iter();
        let cells = cells.filter_map(|(id, laid_out)| Some((id, window.layout_bounds(laid_out.get()?))));
        let mut cells: Vec<_> = cells.map(|(id, is)| (id, is.top() - top, is.size.height)).collect();
        cells.sort_by(|a, b| f32::from(a.1).total_cmp(&f32::from(b.1)));
        let mut was = self.was.borrow_mut();
        let (mut changed, mut above) = (false, Pixels::ZERO);
        for (id, at, high) in &cells {
            let before = was.remove(id).map_or(Pixels::ZERO, |(_, high)| high);
            changed |= before != *high;
            if *at - above + before <= seen {
                above += *high - before;
            }
        }
        for (at, high) in was.drain().map(|(_, was)| was) {
            changed = true;
            if at + high <= seen {
                above -= high;
            }
        }
        was.extend(cells.into_iter().map(|(id, at, high)| (id, (at, high))));
        (changed, above)
    }

    /// Another conversation is shown, whose notes have been there all along.
    pub fn forget(&self) {
        self.was.take();
    }
}

/// Keeps a conversation that is at its end there when the space for it or what is in it changes
/// with the window, and otherwise the text the reader is at, which moves far when all of it breaks
/// anew. Notes that come, grow and go above what is read don't move that either. Must fill the same
/// space as the feed and come before it, which then moves within the same frame. `column` is how wide the column was in the last one.
pub fn keep_place(
    scroll: ScrollHandle,
    at_end: bool,
    place: Place,
    width: u32,
    column: Rc<Cell<f32>>,
    notes: NoteCells,
) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            let now = column_in(bounds.size.width, width);
            let rebroken = column.replace(now) != now;
            let offset = scroll.offset();
            let (notes_changed, above) = notes.follow(bounds.top(), -offset.y, window);
            if notes.stale.replace(rebroken) != rebroken && rebroken {
                window.request_animation_frame();
            }
            if at_end {
                // Every step counts: the last ones of an animation are tiny.
                if rebroken || notes_changed || bounds.size.height != scroll.bounds().size.height {
                    scroll.scroll_to_bottom();
                }
                return;
            }
            if !rebroken && above != Pixels::ZERO {
                return scroll.set_offset(point(offset.x, offset.y - above));
            }
            let (Some(was), Some(id)) = (scroll.bounds_for_item(place.row), place.laid_out.get())
            else {
                return;
            };
            if !rebroken || was.size.height <= px(0.0) {
                return;
            }
            let read = (scroll.bounds().top() - was.top() - offset.y) / was.size.height;
            let is = window.layout_bounds(id);
            scroll.set_offset(point(offset.x, bounds.top() - is.top() - is.size.height * read));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

/// An element that tells where it is laid out before it is drawn.
struct Marked {
    row: AnyElement,
    laid_out: Rc<Cell<Option<LayoutId>>>,
}

impl Element for Marked {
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
        let id = self.row.request_layout(window, cx);
        self.laid_out.set(Some(id));
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.row.prepaint(window, cx);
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
        self.row.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dragged_edge_gives_widths_within_bounds() {
        let right = ColumnDrag::new(1.0, 1000.0, px(1100.0), 780);
        let widths = [1000.0, 1050.0, 900.0, 0.0, 5000.0].map(|x| right.width_at(x));
        assert_eq!(widths, [780, 880, 580, 480, 1052]);
        assert_eq!(ColumnDrag::new(-1.0, 200.0, px(1100.0), 780).width_at(150.0), 880);

        // In a narrow window it starts from what shows, and only pulling inwards makes it less.
        let narrow = ColumnDrag::new(1.0, 600.0, px(648.0), 1000);
        assert_eq!([600.0, 700.0, 590.0].map(|x| narrow.width_at(x)), [1000, 1000, 580]);
        let tiny = ColumnDrag::new(1.0, 300.0, px(348.0), 780);
        assert_eq!([300.0, 200.0].map(|x| tiny.width_at(x)), [780, 480]);
    }
}
