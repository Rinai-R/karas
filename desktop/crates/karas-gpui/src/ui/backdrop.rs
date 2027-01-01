//! What the window's panes lie on. The ground is left out where a pane is, so that each of them
//! covers the blurred desktop by itself: laid on the ground, a pane as see-through as the sidebar
//! would only show the sidebar's color.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    Bounds, Div, Hsla, PathBuilder, Pixels, Window, canvas, fill, point, prelude::*, px, size,
};

use crate::ui::background::Laid;
use crate::ui::theme::with_alpha;

/// Where the panes were laid out in this frame.
#[derive(Clone, Default)]
pub struct Panes(Rc<RefCell<Vec<Bounds<Pixels>>>>);

impl Panes {
    /// Makes `pane` one of them. `border` is the width of its border.
    pub fn add(&self, pane: Div, border: f32) -> Div {
        let panes = self.0.clone();
        pane.relative().child(
            canvas(
                move |inner, window, _| {
                    let shown = inner.dilate(px(border)).intersect(&window.content_mask().bounds);
                    if shown.size.width > px(0.0) && shown.size.height > px(0.0) {
                        panes.borrow_mut().push(shown);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
    }

    /// Draws the ground and the panes on it. Has to be the first thing in the window.
    /// `picture` lies under both of their colors.
    pub fn backdrop(
        &self,
        ground: Hsla,
        pane: Hsla,
        radius: f32,
        picture: Option<Laid>,
    ) -> impl IntoElement + use<> {
        let panes = self.0.clone();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let panes = panes.borrow();
                if let Some(laid) = &picture {
                    // Where there is no picture it looks as it does without one.
                    window.paint_quad(fill(bounds, with_alpha(ground, 1.0)));
                    for bounds in panes.iter() {
                        let pane = fill(*bounds, with_alpha(pane, 1.0));
                        window.paint_quad(pane.corner_radii(px(radius)));
                    }
                    let whole = bounds.size;
                    laid.paint(bounds, size(whole.width.into(), whole.height.into()), window);
                }
                if ground.a >= 1.0 {
                    window.paint_quad(fill(bounds, ground));
                } else {
                    paint_around(bounds, &panes, px(radius), ground, window);
                }
                for bounds in panes.iter() {
                    window.paint_quad(fill(*bounds, pane).corner_radii(px(radius)));
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

/// Fills `bounds` but for the panes in it.
pub fn paint_around(
    bounds: Bounds<Pixels>,
    panes: &[Bounds<Pixels>],
    radius: Pixels,
    color: Hsla,
    window: &mut Window,
) {
    // Filled where an odd number of outlines lie around, so not within the panes.
    let mut path = PathBuilder::fill();
    outline(&mut path, bounds, px(0.0));
    for pane in panes {
        outline(&mut path, *pane, radius);
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn outline(path: &mut PathBuilder, b: Bounds<Pixels>, radius: Pixels) {
    let r = radius.min(b.size.width / 2.0).min(b.size.height / 2.0);
    let (left, top, right, bottom) = (b.left(), b.top(), b.right(), b.bottom());
    path.move_to(point(left + r, top));
    for (side, corner) in [
        (point(right - r, top), point(right, top + r)),
        (point(right, bottom - r), point(right - r, bottom)),
        (point(left + r, bottom), point(left, bottom - r)),
        (point(left, top + r), point(left + r, top)),
    ] {
        path.line_to(side);
        if r > px(0.0) {
            path.arc_to(point(r, r), px(0.0), false, true, corner);
        }
    }
    path.close();
}
