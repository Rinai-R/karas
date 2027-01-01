//! What is around the picture while notes are put on it: the words beside each mark, which are a
//! field while they are written, and the numbers at the right, which unfold to a list.

use gpui::{BoxShadow, SharedString, TextRun};

use super::placing::{Areas, Needed, Place, arrange};
use super::*;

/// The words of a note: how large they are, and the most of them that is shown of one that nobody
/// reads, and of one that is written. More of it is scrolled.
const TEXT: f32 = 13.0;
const LINE_HEIGHT: f32 = 18.85;
const SHORT: usize = 2;
const LONG: usize = 4;
/// What is around them: the number before, the button behind, and above and below.
const DISC: f32 = 16.0;
const BUTTON: f32 = 20.0;
const PAD: f32 = 5.0;
const SIDES: f32 = 2.0 + PAD + DISC + 6.0 + 2.0 + BUTTON + 3.0;
const MOST_WIDE: f32 = 300.0;
/// Room for the caret, which an input keeps free.
const CARET: f32 = 1.5;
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
    pub mark: usize,
    pub at: At,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum At {
    /// On what it is held by.
    Mark(Grip),
    /// Between its line and its corners, which would be gone before one gets there.
    Around,
    Words,
    /// On its number at the right, this far down in the window.
    Row(f32),
}

/// How much room the words of a note take, without what is around them.
#[derive(Clone, Copy, Debug)]
pub(super) struct Extent {
    wide: f32,
    rows: usize,
}

/// How wide a text is, and where each of its rows begins. They break as those of an input do, so that
/// the same words are at the same place in one.
fn rows_of(text: &str, window: &Window) -> (f32, Vec<usize>) {
    let font = window.text_style().font();
    let run = TextRun { len: text.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
    let whole = SharedString::from(text.to_string());
    let shape = |wrap| {
        window.text_system().shape_text(whole.clone(), px(TEXT), std::slice::from_ref(&run), wrap, None).unwrap_or_default()
    };
    let most = MOST_WIDE - SIDES;
    let wide = shape(None).iter().fold(px(0.0), |wide, line| wide.max(line.width()));
    let wide = (f32::from(wide).ceil() + 2.0).min(most);
    let lines = shape((wide == most).then(|| px(most - CARET)));
    let (mut starts, mut start) = (Vec::new(), 0);
    for line in &lines {
        starts.push(start);
        let breaks = line.wrap_boundaries().iter();
        starts.extend(breaks.map(|at| start + line.runs()[at.run_ix].glyphs[at.glyph_ix].index));
        start += line.text.len() + 1;
    }
    (wide, starts)
}

/// As much of a text as so many rows take, if that isn't all.
pub fn shortened(text: &str, rows: usize, window: &Window) -> Option<String> {
    let end = *rows_of(text, window).1.get(rows)?;
    let mut kept = text[..end].trim_end();
    loop {
        let short = format!("{kept}…");
        if kept.is_empty() || rows_of(&short, window).1.len() <= rows {
            return Some(short);
        }
        kept = kept[..kept.char_indices().next_back().map_or(0, |(at, _)| at)].trim_end();
    }
}

impl Extent {
    fn of(text: &str, window: &Window) -> Self {
        let (wide, rows) = rows_of(text, window);
        Self { wide, rows: rows.len().max(1) }
    }

    /// With all that is around so many rows.
    fn with_sides(self, rows: usize) -> Size<f32> {
        size(self.wide + SIDES, 2.0 + 2.0 * PAD + rows as f32 * LINE_HEIGHT)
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

    /// Where things are once one goes there. It is the same wherever in the picture one is, so that
    /// no words move while it is moved.
    fn whole(&self) -> Bounds<f32> {
        let (area, room) = (self.area(), self.room());
        let picture = self.place(self.view).map(f32::from);
        let (left, right) = (room.sides.0, room.window.width - room.sides.1);
        let bottom = room.window.height - MARGIN;
        let along = |is_longer: bool, picture: f32, area: f32, edge: f32| {
            if is_longer { picture + area - edge } else { area }
        };
        let (is_wider, is_higher) = (picture.size.width > right - left, picture.size.height > bottom - TOP);
        Bounds::from_corners(
            point(
                along(is_wider, picture.left(), area.left(), left),
                along(is_higher, picture.top(), area.top(), TOP),
            ),
            point(
                along(is_wider, picture.right(), area.right(), right),
                along(is_higher, picture.bottom(), area.bottom(), bottom),
            ),
        )
    }

    pub(super) fn ask(&self) -> &'static str {
        tr(self.lang, "What should change here?", "这里要怎么改？")
    }

    /// Finds room for the words of each mark. What is written goes into the list if there is none
    /// beside its mark, as for one around all that is seen.
    pub(super) fn arrange(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.is_noting {
            return;
        }
        let written = self.field.as_ref().map(|field| field.mark);
        let ask = self.ask();
        let extent = |(at, mark): (usize, &Mark)| {
            let words = if Some(at) == written { &mark.note } else { mark.note.trim_end() };
            Extent::of(if words.trim().is_empty() { ask } else { words }, window)
        };
        self.extents = self.marks.iter().enumerate().map(extent).collect();
        if let Some(field) = &mut self.field {
            let extent = &mut self.extents[field.mark];
            extent.wide = extent.wide.max(*field.least.get_or_insert(extent.wide));
        }
        let needed = |(at, extent): (usize, &Extent)| Needed {
            now: extent.with_sides(extent.rows.min(if Some(at) == written { LONG } else { SHORT })),
            most: match Some(at) == written {
                true => Extent { wide: MOST_WIDE - SIDES, rows: LONG }.with_sides(LONG),
                false => extent.with_sides(extent.rows.min(LONG)),
            },
            is_empty: self.marks[at].note.trim().is_empty(),
        };
        let needed: Vec<_> = self.extents.iter().enumerate().map(needed).collect();
        self.places.resize(self.marks.len(), None);
        let is_listed = self.field.as_ref().is_some_and(|field| field.is_listed);
        // Where it glides to, or words would go to and fro on the way.
        let shapes = self.shapes_in(self.view);
        let areas = Areas { seen: self.area(), whole: self.whole() };
        self.places = arrange(&shapes, &needed, &self.places, written.filter(|_| !is_listed), areas);
        let Some(mark) = written else { return };
        if is_listed {
            self.places[mark] = None;
        } else if self.places[mark].is_none() {
            let old = self.room();
            if let Some(field) = &mut self.field {
                field.is_listed = true;
            }
            self.settle(old, cx);
            self.arrange(window, cx);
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
        if self.is_dragging() {
            return;
        }
        if !self.is_noting || self.press.is_some() {
            return self.hover(None, cx);
        }
        let shapes = self.shapes();
        let held = self.held_at(&shapes, at).map(|(mark, grip)| Over { mark, at: At::Mark(grip) });
        let over = held.or_else(|| {
            let over = self.over.filter(|over| matches!(over.at, At::Mark(_) | At::Around))?;
            let is_around = shapes.get(over.mark)?.is_around(at.map(f32::from));
            is_around.then_some(Over { at: At::Around, ..over })
        });
        self.hover(over, cx);
    }

    /// The mark that is there, and what it is held by. Only one that stands out shows its corners.
    pub(super) fn held_at(&self, shapes: &[Shape], at: Point<Pixels>) -> Option<(usize, Grip)> {
        let at = at.map(f32::from);
        let corner = || (0..shapes.len()).rev().find_map(|mark| {
            let corner = shapes[mark].corner_at(at).filter(|_| self.is_lit(mark))?;
            Some((mark, corner))
        });
        corner().or_else(|| Some((shapes.iter().rposition(|shape| shape.is_at(at))?, Grip::All)))
    }

    /// The mark that is written about or that the pointer is on stands out.
    pub(super) fn is_lit(&self, mark: usize) -> bool {
        self.over.is_some_and(|over| over.mark == mark)
            || self.field.as_ref().is_some_and(|field| field.mark == mark)
    }

    #[cfg(test)]
    pub fn lit(&self) -> Vec<bool> {
        (0..self.marks.len()).map(|mark| self.is_lit(mark)).collect()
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
        let lang = self.lang;
        let is_written = |mark| self.field.as_ref().is_some_and(|field| field.mark == mark);
        match self.over.map(|over| over.at) {
            Some(At::Mark(Grip::Corner { .. })) => tr(lang, "Drag to change its size.", "拖动可改大小。"),
            // The pointer is still on what was just drawn.
            _ if self.field.as_ref().is_some_and(|field| field.can_say_remove) => {
                tr(lang, "Backspace asks to remove this.", "按退格键，表示去掉这个。")
            }
            Some(At::Mark(Grip::All)) if self.over.is_some_and(|over| is_written(over.mark)) => {
                tr(lang, "Drag to move it.", "拖动可移走。")
            }
            Some(At::Mark(Grip::All)) => tr(lang, "Click to write, drag to move it.", "点一下写字，拖动可移走。"),
            _ => tr(lang, "Click or draw. Two fingers scroll.", "点选或直接画，双指滚动。"),
        }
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

    fn remove_button(&self, id: &'static str, mark: usize, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let (th, lang) = (self.th, self.lang);
        self.button(id)
            .tooltip(tooltip_view(tr(lang, "Remove the mark", "移除这个标注"), None, th))
            .on_click(cx.listener(move |this, _, _, cx| {
                // What it is on would be written otherwise.
                cx.stop_propagation();
                this.remove(mark, cx);
            }))
            .child(svg_icon("icons/trash-2.svg", 13.0, th.muted_fg))
    }

    /// What the words of a mark are in, whether they are read or written.
    fn card(&self, id: impl Into<SharedString>, mark: usize, here: Bounds<f32>, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let colour = self.marks[mark].colour();
        over_picture(div(), 9.0, self.th)
            .key(id.into())
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll(cx.listener(Self::on_scroll))
            .on_pinch(cx.listener(Self::on_pinch))
            .absolute()
            .left(px(here.left()))
            .top(px(here.top()))
            .w(px(here.size.width))
            .h(px(here.size.height))
            .border_color(with_alpha(gpui::rgb(colour).into(), if self.is_lit(mark) { 1.0 } else { 0.45 }))
            .pt(px(PAD))
            .pl(px(PAD))
            .pr(px(3.0))
            .flex()
            .items_start()
            .child(disc(self.number_of(mark), colour, DISC).mt(px((LINE_HEIGHT - DISC) / 2.0)).mr(px(6.0)))
    }

    fn small_button(&self, id: &'static str, mark: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let button = self.remove_button(id, mark, cx).size(px(BUTTON)).min_w(px(BUTTON)).ml_auto();
        button.mt(px((LINE_HEIGHT - BUTTON) / 2.0)).rounded(px(5.0))
    }

    /// Where the words of a mark are now, if there is room for them.
    fn words_at(&self, shapes: &[Shape], mark: usize, rows: usize) -> Option<Bounds<f32>> {
        let place = self.places[mark]?;
        Some(place.of(shapes[mark].keep_clear(), self.extents[mark].with_sides(rows)))
    }

    /// The words of the mark that is written about.
    pub(super) fn field_view(&self, shapes: &[Shape], cx: &mut Context<Self>) -> Option<AnyElement> {
        let field = self.field.as_ref().filter(|field| !field.is_listed)?;
        let (mark, extent) = (field.mark, self.extents[field.mark]);
        let here = self.words_at(shapes, mark, extent.rows.min(LONG))?;
        let input = div().w(px(extent.wide)).flex_shrink_0().flex().child(field.input.clone());
        let card = self.card("viewer-note", mark, here, cx).child(input);
        Some(card.child(self.small_button("viewer-remove-note", mark, cx)).into_any_element())
    }

    /// The words of a mark to be read. A click goes on with them right there.
    fn read(&self, id: String, mark: usize, here: Bounds<f32>, rows: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (extent, note) = (self.extents[mark], self.marks[mark].note.trim_end());
        let is_empty = note.trim().is_empty();
        let text: SharedString = match is_empty {
            true => self.ask().into(),
            false => shortened(note, rows, window).unwrap_or_else(|| note.to_string()).into(),
        };
        let muted = with_alpha(self.th.muted_fg, 0.72);
        let colour = match &self.marks[mark] {
            _ if is_empty => muted,
            mark if mark.is_removal() => self.th.danger,
            _ => self.th.fg,
        };
        let words = div()
            .w(px(extent.wide - CARET))
            .flex_shrink_0()
            .text_size(px(TEXT))
            .line_height(px(LINE_HEIGHT))
            .text_color(colour)
            .child(text);
        // While one draws, what is below them can be seen.
        let is_drawing = self.press.as_ref().is_some_and(|press| press.moved);
        let this = cx.weak_entity();
        let is_over = self.over == Some(Over { mark, at: At::Words });
        self.card(id, mark, here, cx)
            .cursor(CursorStyle::IBeam)
            .when(is_drawing, |d| d.opacity(0.25))
            .on_hover(move |is_over, _, cx| {
                let over = Over { mark, at: At::Words };
                let _ = this.update(cx, |this, cx| {
                    if *is_over && this.press.is_none() {
                        this.hover(Some(over), cx);
                    } else if this.over == Some(over) {
                        this.hover(None, cx);
                    }
                });
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.close_field(cx);
                this.over = None;
                this.open_field(mark, false, cx);
            }))
            .child(words)
            .when(is_over, |d| d.child(self.small_button("viewer-remove-words", mark, cx)))
            .into_any_element()
    }

    /// The words of all marks that have room for them, those last that the pointer is on.
    pub(super) fn words_view(&self, shapes: &[Shape], window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let all_seen = Bounds::new(Point::default(), self.window.map(f32::from));
        let written = self.field.as_ref().map(|field| field.mark);
        let mut marks: Vec<_> = (0..shapes.len()).filter(|mark| Some(*mark) != written).collect();
        marks.sort_by_key(|mark| self.is_lit(*mark));
        let words = marks.into_iter().filter_map(|mark| {
            let all = self.extents[mark].rows;
            let short = self.words_at(shapes, mark, all.min(SHORT)).filter(|here| here.intersects(&all_seen))?;
            let rows = if self.is_lit(mark) { self.fitting(mark, short) } else { all.min(SHORT) };
            let here = self.words_at(shapes, mark, rows)?;
            Some(self.read(format!("viewer-words-{mark}"), mark, here, rows, window, cx))
        });
        words.collect()
    }

    /// As many rows as there is room for in the window, away from the mark.
    fn fitting(&self, mark: usize, short: Bounds<f32>) -> usize {
        let (area, all) = (self.area(), self.extents[mark].rows);
        let room = match self.places[mark].is_some_and(Place::grows_up) {
            true => short.bottom() - area.top(),
            false => area.bottom() - short.top(),
        };
        all.min(((room - 2.0 - 2.0 * PAD) / LINE_HEIGHT) as usize).max(all.min(SHORT))
    }

    /// The words of the mark that the pointer is on, if they have no room or are out of sight.
    pub(super) fn hidden_words_view(&self, shapes: &[Shape], window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let over = self.over.filter(|over| !matches!(over.at, At::Row(_)) || !self.is_listed())?;
        let (mark, area) = (over.mark, self.area());
        let extent = self.extents[mark];
        let is_seen = |here: Bounds<f32>| here.intersects(&area);
        if self.field.as_ref().is_some_and(|field| field.mark == mark)
            || self.words_at(shapes, mark, extent.rows.min(SHORT)).is_some_and(is_seen)
        {
            return None;
        }
        let rows = extent.rows.min(LONG);
        let now = extent.with_sides(rows);
        // Beside its number at the right, if that hides no mark.
        let row = match over.at {
            At::Row(row) => {
                let top = (row - 17.0).min(area.bottom() - now.height).max(area.top());
                Some(Bounds::new(point(area.right() - now.width, top), now))
            }
            _ => None,
        };
        let row = row.filter(|row| !shapes.iter().any(|shape| row.intersects(&shape.keep_clear())));
        let here = row.or_else(|| {
            let marked = shapes[mark].keep_clear();
            let needed = Needed { now, most: now, is_empty: false };
            Some(Place::beside(marked, needed, area)?.of(marked, now))
        })?;
        Some(self.read(format!("viewer-hidden-words-{mark}"), mark, here, rows, window, cx))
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
            .text_color(match mark.is_removal() {
                true => th.danger,
                false if is_empty => th.muted_fg,
                false => th.fg,
            })
            .child(words)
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
            .child(disc(self.number_of(mark), self.marks[mark].colour(), 20.0))
    }

    fn on_row(&self, mark: usize, cx: &mut Context<Self>) -> impl Fn(&bool, &mut Window, &mut App) + use<> {
        let this = cx.weak_entity();
        move |is_over, window, cx| {
            let over = Over { mark, at: At::Row(window.mouse_position().y.into()) };
            let _ = this.update(cx, |this, cx| {
                if *is_over {
                    this.hover(Some(over), cx);
                } else if this.over.is_some_and(|over| over.mark == mark && matches!(over.at, At::Row(_))) {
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
                d.when(self.is_lit(mark), |d| d.bg(th.hover))
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.go_to_mark(mark, cx)))
            })
            .on_hover(self.on_row(mark, cx))
            .flex()
            .items_start()
            .gap(px(9.0))
            .child(disc(self.number_of(mark), self.marks[mark].colour(), 20.0))
            .child(match input {
                Some(input) => div().flex_1().min_w_0().flex().child(input),
                None => div().flex_1().min_w_0().child(self.words(&self.marks[mark])),
            })
            .when(is_here, |d| d.child(div().my(px(-4.0)).child(self.remove_button("viewer-remove-note", mark, cx))))
    }
}
