//! What is around the picture while notes are put on it: the field beside a mark, the words of the
//! others, and the numbers at the right, which unfold to a list.

use gpui::{BoxShadow, SharedString};

use super::*;

/// The field for a note, and the most it takes in height.
const FIELD: Size<f32> = size(300.0, 96.0);
/// Between it and what was marked.
const GAP: f32 = 8.0;
const LINE_HEIGHT: f32 = 18.85;
/// What the numbers and the list take of the window at the right.
const STRIP: f32 = 60.0;
const PANEL: f32 = 312.0;
const EDGE: f32 = 12.0;

/// Someone unfolded the list, or folded it.
pub struct Unfolded(pub bool);

impl EventEmitter<Unfolded> for PictureViewer {}

/// The mark that the pointer is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Over {
    mark: usize,
    /// How far down in the window, if it is on its number at the right.
    pub row: Option<f32>,
}

/// Where the field goes. The edge that is nearest to the mark stays while the field grows.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    left: f32,
    edge: Edge,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Edge {
    Top(f32),
    Bottom(f32),
}

impl Spot {
    /// Beside `marked`, all of it within `area`. `None` if there is no room on any side.
    fn beside(marked: Bounds<f32>, area: Bounds<f32>) -> Option<Self> {
        let (right, bottom) = (area.right() - FIELD.width, area.bottom() - FIELD.height);
        if right < area.left() || bottom < area.top() {
            return None;
        }
        // Only what is seen of it can be covered.
        let within = |at: Point<f32>| {
            point(at.x.clamp(area.left(), area.right()), at.y.clamp(area.top(), area.bottom()))
        };
        let (from, to) = (within(marked.origin), within(marked.bottom_right()));
        let left = from.x.min(right);
        if to.y + GAP <= bottom {
            return Some(Self { left, edge: Edge::Top(to.y + GAP) });
        }
        if from.y - GAP - FIELD.height >= area.top() {
            return Some(Self { left, edge: Edge::Bottom(from.y - GAP) });
        }
        let edge = Edge::Top(from.y.min(bottom));
        if to.x + GAP <= right {
            return Some(Self { left: to.x + GAP, edge });
        }
        let left = from.x - GAP - FIELD.width;
        (left >= area.left()).then_some(Self { left, edge })
    }

    fn put(self, el: gpui::Stateful<gpui::Div>, window: f32) -> gpui::Stateful<gpui::Div> {
        let el = el.absolute().left(px(self.left));
        match self.edge {
            Edge::Top(top) => el.top(px(top)),
            Edge::Bottom(bottom) => el.bottom(px(window - bottom)),
        }
    }
}

/// As `floating`, but over a light picture the shadow of that looks like dirt.
pub(super) fn over_picture<E: Styled>(el: E, radius: f32, th: KarasTheme) -> E {
    let shade = gpui::hsla(0.0, 0.0, 0.0, if th.dark { 0.22 } else { 0.12 });
    floating(el, radius, th).shadow(vec![BoxShadow::new(px(0.0), px(2.0), shade).blur_radius(px(8.0))])
}

/// A number as the pictures have them.
pub fn disc(number: usize, colour: u32, side: f32) -> gpui::Div {
    div()
        .size(px(side))
        .flex_shrink_0()
        .rounded_full()
        .bg(gpui::rgb(colour))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(if number < 100 { side * 0.6 } else { side * 0.45 }))
        .line_height(px(side))
        .font_weight(FontWeight::BOLD)
        .text_color(gpui::white())
        .child(number.to_string())
}

impl PictureViewer {
    /// What the numbers or the list leave of the window, left and right.
    pub(super) fn sides(&self) -> (f32, f32) {
        if self.is_listed() {
            (MARGIN, PANEL + MARGIN)
        } else if self.is_noting {
            // On both, or the picture would step aside for them.
            (STRIP, STRIP)
        } else {
            (MARGIN, MARGIN)
        }
    }

    /// The list is there because it was unfolded, or for a note that has no room beside its mark.
    pub(super) fn is_listed(&self) -> bool {
        self.is_noting && (self.is_unfolded || self.field.as_ref().is_some_and(|field| field.is_listed))
    }

    /// Where something can be put over the picture.
    fn area(&self) -> Bounds<f32> {
        let window = self.window.map(f32::from);
        let right = if self.is_listed() { PANEL + EDGE } else { STRIP };
        Bounds::from_corners(point(EDGE, TOP), point(window.width - right, window.height - EDGE))
    }

    /// Goes on in what is left of the window, which was `old` before.
    pub(super) fn settle(&mut self, old: Room, cx: &mut Context<Self>) {
        let room = self.room();
        if room == old {
            return;
        }
        let was_fitted = self.view.scale <= old.fit_scale() * 1.001;
        self.glide(if was_fitted { room.fit() } else { room.hold(self.view) }, cx);
    }

    /// Writes in the list if there is no room beside the mark, as for one around all that is seen.
    pub(super) fn give_field_room(&mut self, shapes: &[Shape], cx: &mut Context<Self>) {
        let area = self.area();
        let old = self.room();
        let Some(field) = self.field.as_mut().filter(|field| !field.is_listed) else { return };
        if Spot::beside(shapes[field.mark].keep_clear(), area).is_none() {
            field.is_listed = true;
            self.settle(old, cx);
        }
    }

    pub(super) fn set_noting(&mut self, is_noting: bool, cx: &mut Context<Self>) {
        self.close_field(cx);
        let old = self.room();
        self.is_noting = is_noting;
        (self.said, self.over) = (None, None);
        self.settle(old, cx);
        cx.notify();
    }

    fn unfold(&mut self, is_unfolded: bool, cx: &mut Context<Self>) {
        if self.field.as_ref().is_some_and(|field| field.is_listed) {
            self.close_field(cx);
        }
        let old = self.room();
        self.is_unfolded = is_unfolded;
        self.over = None;
        self.settle(old, cx);
        cx.emit(Unfolded(is_unfolded));
        cx.notify();
    }

    pub(super) fn hover(&mut self, over: Option<Over>, cx: &mut Context<Self>) {
        if self.over != over {
            self.over = over;
            cx.notify();
        }
    }

    pub(super) fn hover_picture(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let mark = self.mark_at(at).filter(|_| self.is_noting && self.press.is_none());
        self.hover(mark.map(|mark| Over { mark, row: None }), cx);
    }

    /// The mark that is written about or that the pointer is on stands out.
    pub(super) fn is_lit(&self, mark: usize) -> bool {
        self.over.is_some_and(|over| over.mark == mark)
            || self.field.as_ref().is_some_and(|field| field.mark == mark)
    }

    /// Writes about a mark that was picked at the right, which may be out of sight.
    fn go_to_mark(&mut self, mark: usize, cx: &mut Context<Self>) {
        self.close_field(cx);
        self.over = None;
        let (view, area) = (self.view, self.area());
        let shape = Shape::new(&self.marks[mark], view, self.place(view).map(f32::from), 1.0);
        let at = shape.bounds();
        if !area.contains(&at.origin) && !area.contains(&at.bottom_right()) {
            let by = area.center() - at.center();
            self.glide(self.panned(view, by), cx);
        }
        self.open_field(mark, false, cx);
    }

    /// Stands where the name of the picture is otherwise.
    pub(super) fn notes_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (th, lang) = (self.th, self.lang);
        over_picture(div(), 9.0, th)
            .key("viewer-notes-bar")
            .occlude()
            .min_w_0()
            .p(px(2.0))
            .flex()
            .items_center()
            .gap(px(2.0))
            .child(self.undo_button(cx))
            .child(
                div()
                    .min_w_0()
                    .px(px(8.0))
                    .truncate()
                    .text_size(px(12.0))
                    .text_color(th.muted_fg)
                    .child(self.said.unwrap_or(self.hint())),
            )
            .child(
                self.button("viewer-copy-notes")
                    .px(px(9.0))
                    .text_color(th.fg)
                    .when(!self.is_ready(), |d| d.opacity(0.45))
                    .on_click(cx.listener(|this, _, _, cx| this.hand_out(Way::Copy, cx)))
                    .child(tr(lang, "Copy", "复制")),
            )
            .child(self.done_button(cx))
    }

    fn hint(&self) -> &'static str {
        tr(self.lang, "Click or draw. Two fingers scroll.", "点选或直接画，双指滚动。")
    }

    fn is_ready(&self) -> bool {
        !self.marks.is_empty() && self.leaving.is_none()
    }

    fn undo_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (th, lang) = (self.th, self.lang);
        self.button("viewer-undo")
            .tooltip(tooltip_view(tr(lang, "Undo", "撤销"), Some("⌘Z"), th))
            .when(self.past.is_empty() || self.is_putting(), |d| d.opacity(0.4))
            .on_click(cx.listener(|this, _, _, cx| this.undo(cx)))
            .child(svg_icon("icons/undo-2.svg", 14.0, th.muted_fg))
    }

    fn done_button(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let th = self.th;
        bare_button("viewer-put-notes")
            .px(px(10.0))
            .bg(th.primary)
            .text_color(th.primary_fg)
            .font_weight(FontWeight::MEDIUM)
            .hover(move |s| s.bg(with_alpha(th.primary, 0.88)))
            .map(|d| match self.desk {
                // They are in the message already.
                Desk::Composer(_) => d
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close_field(cx);
                        cx.emit(DismissEvent);
                    }))
                    .child(tr(self.lang, "Done", "完成")),
                _ => d
                    .when(!self.is_ready(), |d| d.opacity(0.45))
                    .on_click(cx.listener(|this, _, _, cx| this.hand_out(Way::Put, cx)))
                    .child(tr(self.lang, "Put into the message", "放进消息")),
            })
    }

    fn remove_button(&self, mark: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (th, lang) = (self.th, self.lang);
        self.button("viewer-remove-note")
            .tooltip(tooltip_view(tr(lang, "Remove the mark", "移除这个标注"), None, th))
            .on_click(cx.listener(move |this, _, _, cx| this.remove(mark, cx)))
            .child(svg_icon("icons/trash-2.svg", 13.0, th.muted_fg))
    }

    /// Beside the mark and never on it.
    pub(super) fn field_view(&self, shapes: &[Shape], cx: &mut Context<Self>) -> Option<AnyElement> {
        let field = self.field.as_ref().filter(|field| !field.is_listed)?;
        let spot = Spot::beside(shapes[field.mark].keep_clear(), self.area())?;
        let field_view = over_picture(div(), 9.0, self.th)
            .key("viewer-note")
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .w(px(FIELD.width));
        let field_view = spot
            .put(field_view, self.window.height.into())
            .p(px(4.0))
            .pl(px(10.0))
            .flex()
            .items_start()
            .gap(px(6.0))
            .child(div().flex_1().min_w_0().py(px(4.0)).flex().child(field.input.clone()))
            .child(self.remove_button(field.mark, cx));
        Some(field_view.into_any_element())
    }

    fn words(&self, mark: &Mark) -> gpui::Div {
        let th = self.th;
        let is_empty = mark.note.trim().is_empty();
        let words = match is_empty {
            true => tr(self.lang, "No words, only the mark", "只有标注，没写文字").into(),
            false => SharedString::from(mark.note.trim().to_string()),
        };
        div()
            .text_size(px(13.0))
            .line_height(px(LINE_HEIGHT))
            .text_color(if is_empty { th.muted_fg } else { th.fg })
            .child(words)
    }

    /// The words of the mark that the pointer is on, unless they are there to be read already.
    pub(super) fn words_view(&self, shapes: &[Shape]) -> Option<AnyElement> {
        let over = self.over.filter(|over| over.row.is_none() || !self.is_listed())?;
        if self.field.as_ref().is_some_and(|field| field.mark == over.mark) {
            return None;
        }
        let (window, area) = (self.window.map(f32::from), self.area());
        let marked = shapes[over.mark].keep_clear();
        let words = over_picture(div(), 9.0, self.th)
            .key(SharedString::from(format!("viewer-words-{}", over.mark)))
            .max_w(px(FIELD.width))
            .px(px(10.0))
            .py(px(7.0))
            .child(self.words(&self.marks[over.mark]).line_clamp(4));
        // Beside its number at the right, if that hides no mark.
        let row = over.row.map(|row| {
            let top = (row - 17.0).min(area.bottom() - FIELD.height).max(area.top());
            Bounds::new(point(area.right() - FIELD.width, top), FIELD)
        });
        let hides = |row: &Bounds<f32>| shapes.iter().any(|shape| row.intersects(&shape.keep_clear()));
        let words = match row.filter(|row| !hides(row)) {
            Some(row) => words.absolute().top(px(row.top())).right(px(window.width - row.right())),
            None => Spot::beside(marked, area)?.put(words, window.height),
        };
        Some(words.into_any_element())
    }

    fn number(&self, mark: usize, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let is_lit = self.is_lit(mark);
        let colour = gpui::rgb(self.marks[mark].colour()).into();
        div()
            .key(SharedString::from(format!("viewer-number-{mark}")))
            .p(px(3.0))
            .rounded_full()
            .flex_shrink_0()
            .cursor(CursorStyle::PointingHand)
            .when(is_lit, |d| d.bg(with_alpha(colour, 0.35)))
            .on_hover(self.on_row(mark, cx))
            .on_click(cx.listener(move |this, _, _, cx| this.go_to_mark(mark, cx)))
            .child(disc(self.first + mark + 1, self.marks[mark].colour(), 20.0))
    }

    fn on_row(&self, mark: usize, cx: &mut Context<Self>) -> impl Fn(&bool, &mut Window, &mut App) + use<> {
        let this = cx.weak_entity();
        move |is_over, window, cx| {
            let row = Some(window.mouse_position().y.into());
            let _ = this.update(cx, |this, cx| {
                if *is_over {
                    this.hover(Some(Over { mark, row }), cx);
                } else if this.over.is_some_and(|over| over.mark == mark && over.row.is_some()) {
                    this.hover(None, cx);
                }
            });
        }
    }

    fn fold_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (th, lang, is_listed) = (self.th, self.lang, self.is_listed());
        let tip = match is_listed {
            true => tr(lang, "Fold the list", "收起列表"),
            false => tr(lang, "Show all notes", "显示全部批注"),
        };
        self.button("viewer-fold")
            .tooltip(tooltip_view(tip, None, th))
            .on_click(cx.listener(move |this, _, _, cx| this.unfold(!is_listed, cx)))
            .child(svg_icon("icons/panel-right.svg", 13.0, th.muted_fg))
    }

    /// The numbers of the notes, or the list of them.
    pub(super) fn notes_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.is_listed() {
            return Some(self.list(cx).into_any_element());
        }
        if !self.is_noting || self.marks.is_empty() {
            return None;
        }
        let numbers: Vec<_> = (0..self.marks.len()).map(|mark| self.number(mark, cx)).collect();
        let strip = over_picture(div(), 11.0, self.th)
            .key("viewer-strip")
            .occlude()
            .absolute()
            .top(px(TOP))
            .right(px(EDGE))
            .max_h(self.window.height - px(TOP + EDGE))
            .p(px(5.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.0))
            .child(self.fold_button(cx))
            .child(
                div()
                    .key("viewer-numbers")
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .children(numbers),
            );
        Some(strip.into_any_element())
    }

    fn list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let th = self.th;
        let head = div()
            .h(px(40.0))
            .pl(px(14.0))
            .pr(px(8.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(2.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(th.muted_fg)
                    .child(self.said.unwrap_or(self.hint())),
            )
            .child(self.undo_button(cx))
            .child(
                self.button("viewer-copy-notes")
                    .tooltip(tooltip_view(tr(self.lang, "Copy", "复制"), None, th))
                    .when(!self.is_ready(), |d| d.opacity(0.45))
                    .on_click(cx.listener(|this, _, _, cx| this.hand_out(Way::Copy, cx)))
                    .child(svg_icon("icons/copy.svg", 13.0, th.muted_fg)),
            )
            .child(self.fold_button(cx));
        let rows: Vec<_> = (0..self.marks.len()).map(|mark| self.row(mark, cx)).collect();
        // At the edge and without a shadow.
        div()
            .key("viewer-list")
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .absolute()
            .top_0()
            .right_0()
            .bottom_0()
            .w(px(PANEL))
            .pt(px(50.0))
            .bg(th.popover)
            .border_l_1()
            .border_color(th.divider)
            .flex()
            .flex_col()
            .child(head)
            .child(
                div()
                    .key("viewer-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .children(rows),
            )
            .child(
                div()
                    .p(px(10.0))
                    .border_t_1()
                    .border_color(th.divider)
                    .child(self.done_button(cx).h(px(30.0)).w_full().text_size(px(12.5))),
            )
    }

    fn row(&self, mark: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let th = self.th;
        let field = self.field.as_ref().filter(|field| field.mark == mark);
        let is_written = field.is_some();
        // Unless it is written beside the mark.
        let input = field.filter(|field| field.is_listed).map(|field| field.input.clone());
        let is_here = input.is_some();
        div()
            .key(SharedString::from(format!("viewer-row-{mark}")))
            .flex_shrink_0()
            .mx(px(6.0))
            .px(px(8.0))
            .py(px(7.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(if is_written { with_alpha(th.primary, 0.7) } else { gpui::transparent_black() })
            .when(is_written, |d| d.bg(with_alpha(th.primary, 0.08)))
            .when(!is_written, |d| {
                d.cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.go_to_mark(mark, cx)))
            })
            .on_hover(self.on_row(mark, cx))
            .flex()
            .items_start()
            .gap(px(9.0))
            .child(disc(self.first + mark + 1, self.marks[mark].colour(), 20.0))
            .child(match input {
                Some(input) => div().flex_1().min_w_0().flex().child(input),
                None => div().flex_1().min_w_0().child(self.words(&self.marks[mark])),
            })
            .when(is_here, |d| d.child(div().my(px(-4.0)).child(self.remove_button(mark, cx))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_field_is_beside_what_was_marked_wherever_that_is() {
        let area = Bounds::from_corners(point(12.0, 56.0), point(1380.0, 888.0));
        let mut sides = [0; 4];
        for (wide, high) in [(40.0, 60.0), (500.0, 300.0), (300.0, 780.0), (1300.0, 500.0), (1000.0, 640.0)] {
            for step in 0..400 {
                let at = point((step % 20) as f32 * 80.0 - 100.0, (step / 20) as f32 * 55.0 - 100.0);
                let marked = Bounds::new(at, size(wide, high));
                let seen = marked.intersect(&area);
                let Some(Spot { left, edge }) = Spot::beside(marked, area) else {
                    assert!(seen.size.width > 1368.0 - 2.0 * 308.0 && seen.size.height > 832.0 - 2.0 * 104.0, "{marked:?}");
                    continue;
                };
                // As high as it gets, and with a single line.
                for high in [FIELD.height, 38.0] {
                    let top = match edge {
                        Edge::Top(top) => top,
                        Edge::Bottom(bottom) => bottom - high,
                    };
                    let field = Bounds::new(point(left, top), size(FIELD.width, high));
                    assert!(area.contains(&field.origin) && field.right() <= 1380.0 && field.bottom() <= 888.0, "{field:?}");
                    let is_apart = field.top() >= marked.bottom() + GAP - 0.01
                        || field.bottom() <= marked.top() - GAP + 0.01
                        || field.left() >= marked.right() + GAP - 0.01
                        || field.right() <= marked.left() - GAP + 0.01;
                    assert!(is_apart, "{field:?} at {marked:?}");
                }
                let side = match edge {
                    Edge::Bottom(_) => 1,
                    Edge::Top(top) if top >= marked.bottom() => 0,
                    Edge::Top(_) if left >= marked.right() => 2,
                    Edge::Top(_) => 3,
                };
                sides[side] += 1;
            }
        }
        assert!(sides.iter().all(|times| *times > 0), "{sides:?}");
    }
}
