//! Where the bar of a selection goes in the terminal. Lines are close together there, and often all
//! that is on screen is selected, so there isn't always room next to it.

use std::ops::Range;

use gpui::{Bounds, Pixels, Point, point, px};

use crate::content::selection_bar::{BAR_H, GAP, MARGIN};

/// What is on screen of a selection, and around it.
#[derive(Debug, Clone)]
pub struct BarPlace {
    /// The terminal in the window.
    pub view: Bounds<Pixels>,
    /// Of the first row.
    pub top: Pixels,
    pub row_h: f32,
    /// Where the mouse was let go.
    pub at: (Pixels, usize),
    /// It went down to there, so the bar goes on in that direction.
    pub went_down: bool,
    pub selected: Range<usize>,
    /// How far the text of each row goes to the right.
    pub ends: Vec<Pixels>,
}

impl BarPlace {
    /// Where a bar this wide covers nothing that is selected: below or above all of it, or else
    /// right of the text. `None` if it would everywhere.
    pub fn of_bar(&self, width: Pixels) -> Option<Point<Pixels>> {
        let (row_y, bar_h) = (|row: usize| self.top + px(row as f32 * self.row_h), px(BAR_H));
        let (left, right) = (self.view.left() + px(MARGIN), self.view.right() - px(MARGIN));
        let fits = |top: Pixels| {
            top >= self.view.top() + px(MARGIN) && top + bar_h + px(MARGIN) <= self.view.bottom()
        };
        let centred = (self.at.0 - width / 2.0).min(right - width).max(left);

        let above = row_y(self.selected.start) - px(GAP) - bar_h;
        let below = row_y(self.selected.end) + px(GAP);
        let sides = if self.went_down { [below, above] } else { [above, below] };
        if let Some(top) = sides.into_iter().find(|top| fits(*top)) {
            return Some(point(centred, top));
        }

        let high = (BAR_H / self.row_h).ceil() as usize;
        let beside = self.ends.windows(high).enumerate().filter_map(|(row, ends)| {
            let text = ends.iter().copied().max().unwrap_or_default();
            let left = centred.max(text + px(GAP * 2.0));
            let top = row_y(row) + (px(high as f32 * self.row_h) - bar_h) / 2.0;
            (left + width <= right && fits(top)).then_some((row + high / 2, point(left, top)))
        });
        beside.min_by_key(|(row, _)| row.abs_diff(self.at.1)).map(|(_, place)| place)
    }
}

#[cfg(test)]
mod tests {
    use gpui::size;

    use super::*;

    /// 20 rows of 18 pixels, each with 300 pixels of text.
    fn selected(rows: Range<usize>, at: usize, went_down: bool) -> BarPlace {
        BarPlace {
            view: Bounds::new(point(px(0.0), px(0.0)), size(px(600.0), px(371.0))),
            top: px(3.0),
            row_h: 18.0,
            at: (px(100.0), at),
            went_down,
            selected: rows,
            ends: vec![px(300.0); 20],
        }
    }

    #[test]
    fn the_bar_is_never_on_what_is_selected() {
        let bar = size(px(150.0), px(BAR_H));
        let on = |place: &BarPlace| place.of_bar(bar.width).map(|at| Bounds::new(at, bar));
        let row_y = |row: usize| px(3.0 + row as f32 * 18.0);
        for first in 0..20 {
            for last in first..20 {
                for (at, went_down) in [(last, true), (first, false)] {
                    let place = selected(first..last + 1, at, went_down);
                    let bar = on(&place).expect("there is room right of the text");
                    assert!(place.view.contains(&bar.origin) && place.view.contains(&bar.bottom_right()));
                    let touches = bar.bottom() > row_y(first) && bar.top() < row_y(last + 1);
                    assert!(!touches || bar.left() > px(300.0), "{first} to {last}: {bar:?}");
                }
            }
        }
        // On in the direction of the drag, and on the other side without room there.
        let top = |place: BarPlace| on(&place).unwrap().top();
        assert_eq!(top(selected(5..8, 7, true)), row_y(8) + px(GAP));
        assert_eq!(top(selected(5..8, 5, false)), row_y(5) - px(GAP + BAR_H));
        assert_eq!(top(selected(15..20, 19, true)), row_y(15) - px(GAP + BAR_H));
        // The text goes all the way.
        let full = BarPlace { ends: vec![px(590.0); 20], ..selected(0..20, 19, true) };
        assert_eq!(on(&full), None);
    }
}
