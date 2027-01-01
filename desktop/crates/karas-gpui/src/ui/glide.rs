//! List rows that glide to where they belong when the list around them changes (Alma `hdsItem`).

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, Point, SharedString, Window, div, point,
    prelude::*, px,
};

use crate::ui::motion::come_and_go;

/// `TAB_SPRING`'s natural frequency: it is critically damped, so this alone describes it.
const OMEGA: f32 = 20.5;

/// Where the content of a list begins in the window. Rows measure themselves against it, so
/// scrolling isn't taken for a move.
pub type ListOrigin = Rc<Cell<Point<Pixels>>>;

/// The rows of a list, each known by a key that it keeps wherever in the list it goes.
#[derive(Default)]
pub struct GlideList {
    rows: Vec<(SharedString, bool, AnyElement)>,
    keys: HashSet<SharedString>,
}

impl GlideList {
    pub fn push(&mut self, key: impl Into<SharedString>, row: AnyElement) {
        self.push_or_fold(key, false, row);
    }

    /// As [`push`](Self::push). A row that is `gone` takes no room anymore, and fades on its way
    /// to the one it folds into.
    pub fn push_or_fold(&mut self, key: impl Into<SharedString>, gone: bool, row: AnyElement) {
        let mut key = key.into();
        // The same session can be listed twice. Only its first row takes over the motion.
        while !self.keys.insert(key.clone()) {
            key = format!("{key}'").into();
        }
        self.rows.push((key, gone, row));
    }

    pub fn into_rows(self, origin: &ListOrigin) -> impl Iterator<Item = Glide> {
        self.rows.into_iter().map(|(key, gone, row)| Glide {
            id: key.into(),
            origin: origin.clone(),
            row: come_and_go(
                "enter",
                gone,
                0.0,
                div().w_full().when(gone, |d| d.h(px(0.0))).child(row),
            ),
        })
    }
}

pub struct Glide {
    id: ElementId,
    origin: ListOrigin,
    row: AnyElement,
}

/// How far off its place a row was, how fast it moved, and when.
struct GlideState {
    y: f32,
    offset: f32,
    velocity: f32,
    since: Instant,
}

impl GlideState {
    fn at(&self, now: Instant) -> (f32, f32) {
        let t = now.duration_since(self.since).as_secs_f32();
        let (x, v, decay) = (self.offset, self.velocity, (-OMEGA * t).exp());
        let slope = v + OMEGA * x;
        ((x + slope * t) * decay, (v - OMEGA * slope * t) * decay)
    }
}

impl Element for Glide {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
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
        (self.row.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let origin = self.origin.get();
        let y = f32::from(bounds.origin.y - origin.y);
        let now = Instant::now();
        let offset = id.map_or(0.0, |id| {
            window.with_element_state(id, |state: Option<GlideState>, _| {
                let Some(mut state) = state else {
                    let state = GlideState { y, offset: 0.0, velocity: 0.0, since: now };
                    return (0.0, state);
                };
                if (state.y - y).abs() > 0.5 {
                    // From where it is seen now, not from where it was going.
                    let (offset, velocity) = state.at(now);
                    let offset = offset + state.y - y;
                    state = GlideState { y, offset, velocity, since: now };
                }
                (state.at(now).0, state)
            })
        });
        let shift = if offset.abs() < 0.25 {
            Point::default()
        } else {
            window.request_animation_frame();
            point(px(0.0), px(offset))
        };
        // What the row reports about its place is where it will come to rest.
        self.origin.set(origin + shift);
        window.with_element_offset(shift, |window| self.row.prepaint(window, cx));
        self.origin.set(origin);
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
