//! Gives elements their id. In tests it also notes where each is drawn, so that an end-to-end
//! test can point at it the way the user does.

use gpui::{ElementId, ParentElement, Stateful, prelude::*};

/// Not for elements that scroll and have padding: the marker is as big as the element, which
/// makes them scroll further than they would. Those take a plain `id`.
pub trait Key: InteractiveElement + ParentElement + Sized {
    #[cfg(not(test))]
    fn key(self, id: impl Into<ElementId>) -> Stateful<Self> {
        self.id(id)
    }

    #[cfg(test)]
    fn key(self, id: impl Into<ElementId>) -> Stateful<Self> {
        use gpui::Styled;
        let id = id.into();
        let name = id.to_string();
        let mark = gpui::canvas(
            move |bounds, window, _| {
                let place = Place { bounds, visible: bounds.intersect(&window.content_mask().bounds) };
                PLACES.with_borrow_mut(|places| places.insert(name, place));
            },
            |_, (), _, _| {},
        );
        self.child(mark.absolute().inset_0()).id(id)
    }
}

impl<E: InteractiveElement + ParentElement> Key for E {}

#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub struct Place {
    pub bounds: gpui::Bounds<gpui::Pixels>,
    /// The part not cut off by what it scrolls in.
    pub visible: gpui::Bounds<gpui::Pixels>,
}

#[cfg(test)]
thread_local! {
    /// Everything drawn in the last frame.
    pub static PLACES: std::cell::RefCell<std::collections::BTreeMap<String, Place>> =
        const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}
