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
                let visible = bounds.intersect(&window.content_mask().bounds);
                PLACES.with_borrow_mut(|places| places.insert(name, visible));
            },
            |_, (), _, _| {},
        );
        self.child(mark.absolute().inset_0()).id(id)
    }
}

impl<E: InteractiveElement + ParentElement> Key for E {}

#[cfg(test)]
thread_local! {
    /// Where everything was drawn in the last frame, without what is cut off by a scrolled parent.
    pub static PLACES: std::cell::RefCell<
        std::collections::BTreeMap<String, gpui::Bounds<gpui::Pixels>>,
    > = const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}
