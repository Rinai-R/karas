//! Text selection that spans a whole chat feed: paragraphs, list items, table cells,
//! code blocks, formulas and messages.
//!
//! Every selectable run registers itself while it paints, so `runs` is the feed in
//! document order. A selection is two endpoints in that order, and one set of mouse
//! handlers per feed ([`selection_surface`]) moves them.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, CursorStyle, DispatchPhase, Element, ElementId,
    GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollHandle, SharedString, StyledText, TextAlign,
    TextLayout, Window, canvas, fill, point, prelude::*, px, size,
};
use karas_core::agents::openui::resolve_image_path;

use crate::app::text_menu::{Edit, TextMenu};
use crate::content::selection_bar::Side;
use crate::platform::opening::{self, Kind};
use crate::ui::components::word_range_at;
use crate::ui::copy_button::{Copied, write_text};
use crate::ui::fade::faded;
use crate::ui::theme::{KarasTheme, with_alpha};

/// The feed a run belongs to. A selection never crosses from one feed into another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    Main,
    Side,
    /// The changes beside the conversation, where each file is a run of its own and a selection
    /// stays within one.
    Changes,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Endpoint {
    key: SharedString,
    idx: usize,
}

struct Selected {
    surface: Surface,
    anchor: Endpoint,
    head: Endpoint,
    pressed: Spot,
    /// Once the button is.
    let_go: Option<LetGo>,
}

/// A line of text the mouse was on, or as much around the mouse where there is none.
struct Spot {
    key: SharedString,
    /// From the top of its run, which had this `width`.
    line: Range<Pixels>,
    width: Pixels,
}

struct LetGo {
    at: Spot,
    /// From the left of its run.
    x: Pixels,
    /// Kept while it is scrolled, for as long as there is room.
    side: Side,
}

impl Selected {
    fn may_reach(&self, run: &Run) -> bool {
        run.surface == self.surface
            && (run.surface != Surface::Changes || run.key == self.anchor.key)
    }
}

struct Run {
    surface: Surface,
    key: SharedString,
    text: SharedString,
    bounds: Bounds<Pixels>,
    /// What can be seen of it.
    shown: Bounds<Pixels>,
    message: Option<Rc<Message>>,
    /// `None` for blocks selected whole (formulas, diagrams, diffs).
    body: Option<RunBody>,
}

/// What a [`selectable_message`] was made from.
struct Message {
    source: SharedString,
    /// What is outside of it is cut off.
    view: Bounds<Pixels>,
}

/// A line of a message, or a `piece` that is no text, such as a picture.
struct Line {
    top: Pixels,
    bottom: Pixels,
    piece: bool,
}

/// Lines of a run laid out as one text, which may leave some of the run's text out.
pub struct Part {
    pub layout: TextLayout,
    pub lines: Arc<[PartLine]>,
}

pub struct PartLine {
    /// Where it begins in what is laid out.
    pub from: usize,
    /// What it shows of the run's text.
    pub shows: Range<usize>,
    pub number: Option<LineNumber>,
}

/// A number beside a line, right-aligned before it.
pub struct LineNumber {
    pub text: SharedString,
    /// Where it is in the run's text.
    pub at: Range<usize>,
    pub color: Hsla,
}

/// What of a text a note is on.
#[derive(Clone)]
pub struct Noted {
    pub range: Range<usize>,
    /// It is the one that is talked about.
    pub is_lit: bool,
    /// Where the line it begins on is told, if it begins in this text.
    pub begins: Option<(Option<usize>, NoteLines)>,
}

/// By the number of each note, the middle of the line it begins on, in the window. What is only looked
/// at has no number.
pub type NoteLines = Rc<RefCell<Vec<(Option<usize>, Pixels)>>>;

/// Is told where the line is that is looked at.
pub type OnLook = Rc<dyn Fn(Pixels)>;

/// How far from what is laid out its numbers are, and how large.
const NOTE_LEFT: f32 = 15.0;
const NOTE_DISC: f32 = 16.0;

/// How far numbers are from their lines.
pub const NUMBER_GAP: f32 = 10.0;

/// How far from what is selected a right click is still about it. Little more than a line.
const NEAR: f32 = 24.0;

/// Of a line around the mouse where there is no text.
const HALF_LINE: f32 = 10.0;

impl Part {
    /// The line that shows what is at `at` in the run's text, or else the next one.
    fn line_at(&self, at: usize) -> Option<&PartLine> {
        self.lines.get(self.lines.partition_point(|l| l.shows.end < at))
    }

    fn position_of(&self, at: usize) -> Option<Point<Pixels>> {
        let line = self.line_at(at)?;
        self.layout.position_for_index(line.from + at.saturating_sub(line.shows.start))
    }

    /// The part of the layout that shows `range` of the run's text.
    fn laid_out(&self, range: &Range<usize>) -> Range<usize> {
        let first = self.lines.partition_point(|l| l.shows.end < range.start);
        let last = self.lines.partition_point(|l| l.shows.start < range.end);
        if first >= last {
            return 0..0;
        }
        let (first, last) = (&self.lines[first], &self.lines[last - 1]);
        let from = first.from + range.start.saturating_sub(first.shows.start);
        from..(last.from + range.end.min(last.shows.end) - last.shows.start).max(from)
    }

    /// Where in the run's text `position` is. `outer` takes along what a line doesn't show before
    /// and after itself, as selecting all of it should.
    fn index_at(&self, position: Point<Pixels>, text: &str, digit: Pixels, outer: bool) -> usize {
        let (Ok(i) | Err(i)) = self.layout.index_for_position(position);
        let line = self.lines.partition_point(|l| l.from <= i).saturating_sub(1);
        let Some(line) = self.lines.get(line) else {
            return 0;
        };
        let shows = &line.shows;
        let line_start = || text[..shows.start].rfind('\n').map_or(0, |n| n + 1);
        if let Some(number) = &line.number {
            let right = self.layout.bounds().left() - px(NUMBER_GAP);
            let top = self.layout.position_for_index(line.from).map_or(Pixels::ZERO, |p| p.y);
            if position.x < right && position.y < top + self.layout.line_height() {
                let digits = (f32::from(right - position.x) / f32::from(digit)).round() as usize;
                return if digits >= number.at.len() { line_start() } else { number.at.end - digits };
            }
        }
        let at = text.floor_char_boundary((shows.start + (i - line.from)).min(shows.end));
        if outer && at == shows.end && at > shows.start {
            text[at..].find('\n').map_or(text.len(), |n| at + n)
        } else if outer && at == shows.start && line.number.is_none() {
            line_start()
        } else {
            at
        }
    }
}

struct RunBody {
    hitbox: Hitbox,
    parts: Vec<Part>,
    /// How wide a digit of the numbers is.
    digit: Pixels,
    links: Vec<(Range<usize>, String)>,
    cwd: SharedString,
}

impl Run {
    fn index_at(&self, position: Point<Pixels>, outer: bool) -> usize {
        match &self.body {
            Some(body) => {
                let away = |part: &Part| distance(part.layout.bounds(), position);
                let nearest = body.parts.iter().min_by(|a, b| nearer(away(a), away(b)));
                nearest.map_or(0, |part| part.index_at(position, &self.text, body.digit, outer))
            }
            None if position.y < self.bounds.center().y => 0,
            None => self.text.len(),
        }
    }

    fn spot_at(&self, position: Point<Pixels>) -> Spot {
        let rows = self.body.iter().flat_map(|body| &body.parts).find_map(|part| {
            let (bounds, height) = (part.layout.bounds(), part.layout.line_height());
            let rows = ((position.y - bounds.top()) / height).floor();
            let is_in = position.y >= bounds.top() && position.y < bounds.bottom();
            is_in.then(|| bounds.top() + height * rows..bounds.top() + height * (rows + 1.0))
        });
        let line = rows.unwrap_or(position.y - px(HALF_LINE)..position.y + px(HALF_LINE));
        let top = self.bounds.top();
        Spot {
            key: self.key.clone(),
            line: line.start - top..line.end - top,
            width: self.bounds.size.width,
        }
    }

    fn line_of(&self, spot: &Spot) -> Range<Pixels> {
        self.bounds.top() + spot.line.start..self.bounds.top() + spot.line.end
    }

    /// What can be seen of the lines with `range`. A run may be a whole file.
    fn lines_of(&self, range: &Range<usize>) -> Bounds<Pixels> {
        let top = self.letter_at(range.start).map_or(self.bounds.top(), |(at, _)| at.y);
        let bottom = self.letter_at(range.end).map_or(self.bounds.bottom(), |(at, high)| at.y + high);
        let (left, right) = (self.bounds.left(), self.bounds.right());
        Bounds::from_corners(point(left, top), point(right, bottom)).intersect(&self.shown)
    }

    /// Where the letter at `at` begins, and how high its line is.
    fn letter_at(&self, at: usize) -> Option<(Point<Pixels>, Pixels)> {
        let parts = &self.body.as_ref()?.parts;
        let part = parts.iter().find(|part| part.line_at(at).is_some())?;
        Some((part.position_of(at)?, part.layout.line_height()))
    }
}

fn line_range_at(text: &str, at: usize) -> Range<usize> {
    let start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    start..text[at..].find('\n').map_or(text.len(), |n| at + n)
}

/// How far below or above, and beside something a position is.
fn distance(bounds: Bounds<Pixels>, position: Point<Pixels>) -> (f32, f32) {
    let gap = |lo: Pixels, hi: Pixels, v: Pixels| f32::from((lo - v).max(v - hi)).max(0.0);
    (
        gap(bounds.top(), bounds.bottom(), position.y),
        gap(bounds.left(), bounds.right(), position.x),
    )
}

fn nearer(a: (f32, f32), b: (f32, f32)) -> Ordering {
    a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
}

/// Walks runs in document order, yielding the selected range of each.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Walk {
    #[default]
    Before,
    Inside,
    After,
}

impl Walk {
    fn step(&mut self, key: &str, len: usize, anchor: &Endpoint, head: &Endpoint) -> Range<usize> {
        let hit = |e: &Endpoint| (e.key == key).then_some(e.idx.min(len));
        match (*self, hit(anchor), hit(head)) {
            (Walk::Before, Some(a), Some(h)) => {
                *self = Walk::After;
                a.min(h)..a.max(h)
            }
            (Walk::Before, Some(i), None) | (Walk::Before, None, Some(i)) => {
                *self = Walk::Inside;
                i..len
            }
            (Walk::Inside, None, None) => 0..len,
            (Walk::Inside, Some(i), _) | (Walk::Inside, None, Some(i)) => {
                *self = Walk::After;
                0..i
            }
            _ => 0..0,
        }
    }
}

struct ChatSelection {
    /// The last painted frame, in document order within each surface.
    runs: Vec<Run>,
    painting: Surface,
    walk: Walk,
    selected: Option<Selected>,
    dragging: bool,
    /// Where each surface's scrolled content started (window y) when it last painted.
    content_top: [Pixels; 3],
    /// The message that is being painted.
    message: Option<Rc<Message>>,
    /// The lines of the message that is being laid out.
    lines: Option<Vec<Line>>,
}

thread_local! {
    static SELECTION: RefCell<ChatSelection> = const {
        RefCell::new(ChatSelection {
            runs: Vec::new(),
            painting: Surface::Main,
            walk: Walk::Before,
            selected: None,
            dragging: false,
            content_top: [Pixels::ZERO; 3],
            message: None,
            lines: None,
        })
    };
}

fn with_selection<R>(f: impl FnOnce(&mut ChatSelection) -> R) -> R {
    SELECTION.with(|slot| f(&mut slot.borrow_mut()))
}

impl ChatSelection {
    /// Where the selection ends if it is taken to `position`.
    fn endpoint_at(&self, position: Point<Pixels>) -> Option<Endpoint> {
        let selected = self.selected.as_ref()?;
        let away = |run: &Run| distance(run.shown, position);
        let run = self
            .runs
            .iter()
            .filter(|r| selected.may_reach(r))
            // What is folded away lies behind what is below.
            .filter(|r| r.message.is_none() || r.shown.size.height > Pixels::ZERO)
            .min_by(|a, b| nearer(away(a), away(b)))?;
        Some(Endpoint {
            key: run.key.clone(),
            idx: run.index_at(position, true),
        })
    }

    fn drag_to(&mut self, position: Point<Pixels>) -> bool {
        let Some(next) = self.endpoint_at(position) else {
            return false;
        };
        match &mut self.selected {
            Some(sel) if sel.head != next => {
                sel.head = next;
                true
            }
            _ => false,
        }
    }

    /// Notes where the mouse left the selection, which is done with that.
    fn let_go(&mut self, position: Point<Pixels>, view: Bounds<Pixels>) {
        self.dragging = false;
        let Some(sel) = &self.selected else { return };
        let position = position.clamp(&view.origin, &view.bottom_right());
        let Some(run) = self.run(sel.surface, &sel.head.key) else { return };
        let at = run.spot_at(position);
        let line = run.line_of(&at);
        let pressed = self.run(sel.surface, &sel.pressed.key).map(|run| run.line_of(&sel.pressed));
        // On in the direction of the drag, so as not to cover what was just selected.
        let went_down = pressed.is_some_and(|from| line.start >= from.end - px(1.0));
        let side = if went_down { Side::Below } else { Side::Above };
        let side = side.with_room(&line, &(view.top()..view.bottom()));
        let let_go = LetGo { at, x: position.x - run.bounds.left(), side };
        if let Some(sel) = &mut self.selected {
            sel.let_go = Some(let_go);
        }
    }

    fn run(&self, surface: Surface, key: &SharedString) -> Option<&Run> {
        self.runs.iter().find(|run| run.surface == surface && run.key == *key)
    }

    /// Returns whether anything changed.
    fn press(
        &mut self,
        surface: Surface,
        view: Bounds<Pixels>,
        ev: &MouseDownEvent,
        window: &Window,
    ) -> bool {
        let hovered = self.runs.iter().find(|r| {
            r.surface == surface && r.body.as_ref().is_some_and(|b| b.hitbox.is_hovered(window))
        });
        let Some(run) = hovered else {
            return self.selected.take().is_some();
        };
        let idx = run.index_at(ev.position, ev.click_count != 2);
        let at = |idx| Endpoint {
            key: run.key.clone(),
            idx,
        };
        if ev.modifiers.shift
            && let Some(sel) = &mut self.selected
            && sel.may_reach(run)
        {
            sel.head = at(idx);
            self.dragging = true;
            return true;
        }
        let (range, dragging) = match ev.click_count {
            0 | 1 => (idx..idx, true),
            2 => (word_range_at(&run.text, idx), false),
            // A run may be a whole file or a block of code.
            _ => (line_range_at(&run.text, idx), false),
        };
        self.selected = Some(Selected {
            surface,
            anchor: at(range.start),
            head: at(range.end),
            pressed: run.spot_at(ev.position),
            let_go: None,
        });
        self.dragging = dragging;
        if !dragging {
            self.let_go(ev.position, view);
        }
        true
    }

    /// Ends a drag. A plain click selects nothing and returns the link under it.
    fn release(
        &mut self,
        view: Bounds<Pixels>,
        ev: &MouseUpEvent,
        window: &Window,
    ) -> Option<(String, SharedString)> {
        self.let_go(ev.position, view);
        if self.selected.as_ref().is_some_and(|s| s.anchor != s.head) {
            return None;
        }
        self.selected = None;
        let body = self
            .runs
            .iter()
            .filter_map(|r| r.body.as_ref())
            .find(|b| b.hitbox.is_hovered(window))?;
        // Only a run of a single part has links.
        let ix = body.parts.first()?.layout.index_for_position(ev.position).ok()?;
        let (_, url) = body.links.iter().find(|(r, _)| r.contains(&ix))?;
        Some((url.clone(), body.cwd.clone()))
    }

    /// All runs of the surface with a selection, and what is selected of each.
    fn walked(&self) -> Vec<(&Run, Range<usize>)> {
        let Some(sel) = &self.selected else {
            return Vec::new();
        };
        let mut walk = Walk::Before;
        self.runs
            .iter()
            .filter(|r| r.surface == sel.surface)
            .map(|r| (r, walk.step(&r.key, r.text.len(), &sel.anchor, &sel.head)))
            .collect()
    }

    fn selected_runs(&self) -> Vec<(&Run, Range<usize>)> {
        let mut runs = self.walked();
        runs.retain(|(_, range)| !range.is_empty());
        runs
    }

    fn text(&self) -> String {
        let mut out = String::new();
        let mut prev: Option<Bounds<Pixels>> = None;
        let mut add = |bounds: Bounds<Pixels>, text: &str| {
            if let Some(prev) = prev {
                // Cells of one table row sit side by side; everything else stacks.
                let same_row = bounds.top() < prev.bottom() && bounds.left() >= prev.right();
                out.push(if same_row { '\t' } else { '\n' });
            }
            out.push_str(text);
            prev = Some(bounds);
        };
        let walked = self.walked();
        let together = |a: &(&Run, Range<usize>), b: &(&Run, Range<usize>)| {
            a.0.message.as_ref().zip(b.0.message.as_ref()).is_some_and(|(a, b)| Rc::ptr_eq(a, b))
        };
        for runs in walked.chunk_by(together) {
            let (last, _) = &runs[runs.len() - 1];
            if let Some(message) = &last.message
                && runs.iter().all(|(run, range)| range.len() == run.text.len())
            {
                add(last.bounds, &message.source);
                continue;
            }
            for (run, range) in runs.iter().filter(|(_, range)| !range.is_empty()) {
                add(run.bounds, run.text.get(range.clone()).unwrap_or_default());
            }
        }
        out.replace('\u{202F}', "")
    }

    /// Registers a painted run and returns the part of it to highlight.
    fn paint_run(
        &mut self,
        key: SharedString,
        text: SharedString,
        bounds: Bounds<Pixels>,
        body: Option<RunBody>,
    ) -> Range<usize> {
        let range = match &self.selected {
            Some(sel) if sel.surface == self.painting => {
                self.walk.step(&key, text.len(), &sel.anchor, &sel.head)
            }
            _ => 0..0,
        };
        let message = self.message.clone();
        let shown = message.as_ref().map_or(bounds, |m| bounds.intersect(&m.view));
        self.runs.push(Run { surface: self.painting, key, text, bounds, shown, message, body });
        range
    }
}

/// The selected text, `None` when nothing is selected.
pub fn selected_text() -> Option<String> {
    with_selection(|s| Some(s.text()).filter(|t| !t.is_empty()))
}

/// Copies what is selected, if anything is, and tells whether that worked.
pub fn copy_selection(cx: &App) -> Option<Copied> {
    selected_text().map(|text| write_text(&text, cx))
}

fn is_near_selection(surface: Surface, position: Point<Pixels>) -> bool {
    with_selection(|s| {
        let is_near = |(run, range): &(&Run, Range<usize>)| {
            let (y, x) = distance(run.lines_of(range), position);
            y.max(x) <= NEAR && run.surface == surface
        };
        s.selected_runs().iter().any(is_near)
    })
}

/// What is selected in the conversation, as the keys of the first and the last text of it, with where in
/// each that begins and ends.
pub fn selected_ends() -> Option<[(SharedString, usize); 2]> {
    with_selection(|s| {
        s.selected.as_ref().filter(|sel| sel.surface == Surface::Main)?;
        let runs = s.selected_runs();
        let ((first, from), (last, to)) = (runs.first()?, runs.last()?);
        Some([(first.key.clone(), from.start), (last.key.clone(), to.end)])
    })
}

/// What is selected of a file in [`Surface::Changes`]: the key of its run, and where in its text.
pub fn selected_change() -> Option<(SharedString, Range<usize>)> {
    with_selection(|s| {
        s.selected.as_ref().filter(|sel| sel.surface == Surface::Changes)?;
        s.selected_runs().first().map(|(run, range)| (run.key.clone(), range.clone()))
    })
}

/// The runs drawn last, with where they are.
#[cfg(test)]
pub fn painted() -> Vec<(String, Bounds<Pixels>)> {
    with_selection(|s| s.runs.iter().map(|r| (r.text.to_string(), r.shown)).collect())
}

/// The texts drawn last, by their keys.
#[cfg(test)]
pub fn painted_keys() -> Vec<(String, String)> {
    with_selection(|s| s.runs.iter().map(|r| (r.key.to_string(), r.text.to_string())).collect())
}

/// The fonts `words` were drawn in last, wherever a run has them.
#[cfg(test)]
pub fn fonts_of(words: &str) -> Vec<gpui::FontId> {
    let font_at = |part: &Part, at: usize| {
        let line = part.line_at(at).filter(|line| line.shows.start <= at)?;
        let mut at = line.from + at - line.shows.start;
        for line in part.layout.line_layouts() {
            if at < line.len() {
                let begins = |run: &&gpui::ShapedRun| run.glyphs.iter().any(|glyph| glyph.index <= at);
                return line.runs().iter().rev().find(begins).map(|run| run.font_id);
            }
            at -= line.len() + 1;
        }
        None
    };
    with_selection(|s| {
        let bodies = s.runs.iter().filter_map(|run| Some((run.text.find(words)?, run.body.as_ref()?)));
        bodies.filter_map(|(at, body)| body.parts.iter().find_map(|part| font_at(part, at))).collect()
    })
}

/// Drops the selection.
pub fn clear_selection() {
    with_selection(|s| {
        s.selected = None;
        s.dragging = false;
    });
}

/// Drops what is selected in the changes, or only if it is in the run `key`.
pub fn clear_change_selection(key: Option<&str>) {
    let is_it = |sel: &Selected| {
        sel.surface == Surface::Changes && key.is_none_or(|key| sel.anchor.key == key)
    };
    if with_selection(|s| s.selected.as_ref().is_some_and(is_it)) {
        clear_selection();
    }
}

/// Where the mouse left a finished selection, for placing actions there. From the left of the view,
/// and from the top of what scrolls in it.
pub struct SelectionEnd {
    pub x: Pixels,
    pub line: Range<Pixels>,
    pub side: Side,
}

/// `view` is where the feed is seen in the window.
/// `None` also for a selection of nothing but blanks.
pub fn selection_end(surface: Surface, view: Bounds<Pixels>) -> Option<SelectionEnd> {
    with_selection(|s| {
        let sel = s.selected.as_ref().filter(|sel| !s.dragging && sel.surface == surface)?;
        let let_go = sel.let_go.as_ref()?;
        let is_blank = |(run, range): &(&Run, Range<usize>)| {
            run.text.get(range.clone()).is_none_or(|text| text.trim().is_empty())
        };
        if s.selected_runs().iter().all(is_blank) {
            return None;
        }
        let run = s.run(surface, &let_go.at.key)?;
        let (mut x, mut line) = (run.bounds.left() + let_go.x, run.line_of(&let_go.at));
        // The text was wrapped anew, so its line is another one.
        if run.bounds.size.width != let_go.at.width
            && let Some((at, height)) = run.letter_at(sel.head.idx)
        {
            (x, line) = (at.x, at.y..at.y + height);
        }
        let top = s.content_top[surface as usize];
        let line = line.start - top..line.end - top;
        Some(SelectionEnd { x: x - view.left(), line, side: let_go.side })
    })
}

/// Starts a feed's frame and owns its mouse handling. Must cover the feed's viewport and
/// paint before its runs. Dragging past the top or bottom edge scrolls `scroll`.
pub fn selection_surface(
    surface: Surface,
    scroll: ScrollHandle,
    on_scroll: impl Fn() + 'static,
) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |viewport, hitbox, window, _| {
            let mouse = window.mouse_position();
            let scrolled = with_selection(|s| {
                let owns = s.selected.as_ref().is_some_and(|sel| sel.surface == surface);
                let mut scrolled = false;
                if owns {
                    let painted = |key: &SharedString| {
                        s.runs.iter().any(|r| r.surface == surface && r.key == *key)
                    };
                    let gone = s
                        .selected
                        .as_ref()
                        .is_some_and(|sel| !painted(&sel.anchor.key) || !painted(&sel.head.key));
                    if gone {
                        s.selected = None;
                        s.dragging = false;
                    } else if s.dragging {
                        scrolled = edge_scroll(&scroll, viewport, mouse);
                        if scrolled {
                            s.drag_to(mouse);
                        }
                    }
                    s.walk = Walk::Before;
                }
                s.runs.retain(|r| r.surface != surface);
                s.painting = surface;
                s.content_top[surface as usize] = viewport.top() + scroll.offset().y;
                scrolled
            });
            if scrolled {
                on_scroll();
                window.request_animation_frame();
            }

            window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, _| {
                if phase == DispatchPhase::Bubble
                    && ev.button == MouseButton::Left
                    && viewport.contains(&ev.position)
                    && with_selection(|s| s.press(surface, viewport, ev, window))
                {
                    window.refresh();
                }
            });
            window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && ev.button == MouseButton::Right
                    && hitbox.is_hovered(window)
                    && is_near_selection(surface, ev.position)
                {
                    cx.stop_propagation();
                    let copy = |_, _: &mut Window, cx: &mut App| copy_selection(cx);
                    let edits = vec![(Edit::Copy, true), (Edit::Note, surface == Surface::Main)];
                    let edits = edits.into_iter().filter(|(_, can)| *can).collect();
                    TextMenu::open(ev.position, edits, copy, window, cx);
                }
            });
            let owns_drag = move || {
                with_selection(|s| {
                    s.dragging && s.selected.as_ref().is_some_and(|sel| sel.surface == surface)
                })
            };
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, _| {
                if phase != DispatchPhase::Capture || !owns_drag() {
                    return;
                }
                let changed = with_selection(|s| {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        s.drag_to(ev.position)
                    } else {
                        s.let_go(ev.position, viewport);
                        true
                    }
                });
                if changed || !viewport.contains(&ev.position) {
                    window.refresh();
                }
            });
            window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, _| {
                if phase != DispatchPhase::Capture
                    || ev.button != MouseButton::Left
                    || !owns_drag()
                {
                    return;
                }
                if let Some((url, cwd)) = with_selection(|s| s.release(viewport, ev, window)) {
                    match resolve_image_path(&url, &cwd) {
                        Some(local) => opening::open(Kind::Named, local.to_string_lossy()),
                        None => opening::open(Kind::Link, url.as_str()),
                    }
                }
                window.refresh();
            });
        },
    )
    .absolute()
    .size_full()
}

/// How far a drag scrolls in a frame: faster the further the mouse is past the edge of what shows.
pub fn edge_step(mouse: Pixels, shown: Range<Pixels>) -> Pixels {
    let past = mouse - mouse.clamp(shown.start, shown.end);
    px((f32::from(past) * 0.25).clamp(-24.0, 24.0))
}

/// Returns whether it moved.
fn edge_scroll(scroll: &ScrollHandle, viewport: Bounds<Pixels>, mouse: Point<Pixels>) -> bool {
    let step = edge_step(mouse.y, viewport.top()..viewport.bottom());
    if step == px(0.0) {
        return false;
    }
    let offset = scroll.offset();
    let y = (offset.y - step).clamp(-scroll.max_offset().y, px(0.0));
    if y == offset.y {
        return false;
    }
    scroll.set_offset(point(offset.x, y));
    true
}

fn highlight_color(th: KarasTheme) -> Hsla {
    with_alpha(th.primary, if th.dark { 0.32 } else { 0.24 })
}

/// Rich text whose characters can be selected and whose links can be clicked.
pub struct SelectableText {
    key: SharedString,
    text: SharedString,
    styled: StyledText,
    highlight: Hsla,
    links: Vec<(Range<usize>, String)>,
    cwd: SharedString,
    noted: Vec<Noted>,
}

impl SelectableText {
    /// `styled` must lay out exactly `text`; `key` must be unique in the feed and stable.
    pub fn new(
        key: impl Into<SharedString>,
        text: impl Into<SharedString>,
        styled: StyledText,
        th: KarasTheme,
    ) -> Self {
        Self {
            key: key.into(),
            text: text.into(),
            styled,
            highlight: highlight_color(th),
            links: Vec::new(),
            cwd: SharedString::default(),
            noted: Vec::new(),
        }
    }

    pub fn noted(self, noted: Vec<Noted>) -> Self {
        Self { noted, ..self }
    }

    pub fn links(mut self, links: &[(Range<usize>, String)], cwd: &str) -> Self {
        if !links.is_empty() {
            self.links = links.to_vec();
            self.cwd = SharedString::from(cwd.to_string());
        }
        self
    }
}

pub fn selectable_plain_text(
    key: impl Into<SharedString>,
    text: impl Into<SharedString>,
    th: KarasTheme,
) -> AnyElement {
    let text = text.into();
    SelectableText::new(key, text.clone(), StyledText::new(text), th).into_any_element()
}

/// A message that something around it may cut off. What is hidden doesn't lie over what is below,
/// and once all of it is selected it is copied as `source`. `measured` is told how much of it to
/// show if there is only `room` for some of its lines, which are about as high as `line`, or infinity
/// if hiding the rest isn't worth it.
pub fn selectable_message(
    source: impl Into<SharedString>,
    room: f32,
    line: f32,
    measured: impl Fn(f32) + 'static,
    content: AnyElement,
) -> AnyElement {
    let source = source.into();
    let begin = canvas(
        |_, _, _| with_selection(|s| s.lines = Some(Vec::new())),
        move |_, _, window, _| {
            let view = window.content_mask().bounds;
            with_selection(|s| s.message = Some(Rc::new(Message { source, view })));
        },
    );
    let end = canvas(
        move |bounds, _, _| {
            let lines = with_selection(|s| s.lines.take()).unwrap_or_default();
            let lines = lines.iter().map(|l| {
                (f32::from(l.top - bounds.top()), f32::from(l.bottom - bounds.top()), l.piece)
            });
            measured(first_lines(lines.collect(), room, line));
        },
        |_, _, _, _| with_selection(|s| s.message = None),
    );
    gpui::div()
        .relative()
        .w_full()
        .min_w_0()
        .child(begin.absolute().inset_0())
        .child(content)
        .child(end.absolute().inset_0())
        .into_any_element()
}

/// How high those of these lines are that there is `room` for, each given by its top, its bottom and
/// whether it is a piece that is no text, with some of the gap below. About one `line` more isn't
/// worth hiding.
fn first_lines(mut lines: Vec<(f32, f32, bool)>, room: f32, line: f32) -> f32 {
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Those of table cells are side by side.
    lines.dedup_by(|next, last| {
        let beside = next.0 < last.1 - 1.0;
        if beside {
            last.1 = last.1.max(next.1);
        }
        beside
    });
    let Some(&(_, first, _)) = lines.first() else { return f32::INFINITY };
    let end = lines.iter().fold(0.0, |end: f32, l| end.max(l.1));
    if end <= room + line * 1.5 {
        return f32::INFINITY;
    }
    match lines.iter().take_while(|l| l.1 <= room).count() {
        // A small picture is shown whole, of a large one only the top.
        0 if first <= room * 2.5 => first,
        0 => room,
        n => {
            let next = lines.get(n).map_or(room, |l| l.0);
            next.min(room).min(lines[n - 1].1 + line * 0.65)
        }
    }
}

/// Tells where the lines of a block are that has no selectable text.
pub fn tell_lines(bounds: &[Bounds<Pixels>]) {
    with_selection(|s| {
        if let Some(lines) = &mut s.lines {
            lines.extend(bounds.iter().map(|b| Line { top: b.top(), bottom: b.bottom(), piece: false }));
        }
    });
}

/// Covers a block that has no selectable characters of its own (a formula, a diagram)
/// so that a selection passing over it includes `source`.
pub fn selectable_block(
    key: impl Into<SharedString>,
    source: impl Into<SharedString>,
    th: KarasTheme,
    block: AnyElement,
) -> AnyElement {
    gpui::div()
        .relative()
        .w_full()
        .min_w_0()
        .child(block)
        .child(selectable_cover(key, source, th))
        .into_any_element()
}

/// Has what it lies over, its parent, selected as a whole, like a [`selectable_block`].
pub fn selectable_cover(
    key: impl Into<SharedString>,
    source: impl Into<SharedString>,
    th: KarasTheme,
) -> impl IntoElement {
    let (key, text) = (key.into(), source.into());
    canvas(
        |bounds, _, _| {
            with_selection(|s| {
                let Some(lines) = &mut s.lines else { return };
                // It may have told its lines.
                if !lines.iter().any(|l| l.top >= bounds.top() && l.bottom <= bounds.bottom()) {
                    lines.push(Line { top: bounds.top(), bottom: bounds.bottom(), piece: true });
                }
            });
        },
        move |bounds, _, window, _| {
            let range = with_selection(|s| s.paint_run(key, text, bounds, None));
            if !range.is_empty() {
                window.paint_quad(fill(bounds, highlight_color(th)).corner_radii(px(9.0)));
            }
        },
    )
    .absolute()
    // Without this it would be below the block.
    .inset_0()
}

/// One run whose lines are laid out in `parts` of `block`, with their numbers beside them. What of
/// `text` isn't shown is still copied with what is around it.
pub fn selectable_parts(
    key: impl Into<SharedString>,
    text: impl Into<SharedString>,
    parts: Vec<Part>,
    number_size: f32,
    th: KarasTheme,
    block: impl IntoElement,
) -> AnyElement {
    let (key, text) = (key.into(), text.into());
    let digit = px(th.fonts.digit_width(number_size));
    let ground = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            if hitbox.is_hovered(window) {
                window.set_cursor_style(CursorStyle::IBeam, &hitbox);
            }
            let shown: Vec<(TextLayout, Arc<[PartLine]>)> =
                parts.iter().map(|p| (p.layout.clone(), p.lines.clone())).collect();
            let range = with_selection(|s| {
                let body =
                    RunBody { hitbox, parts, digit, links: Vec::new(), cwd: SharedString::default() };
                s.paint_run(key, text, bounds, Some(body))
            });
            for (layout, lines) in shown {
                let part = Part { layout, lines };
                if !range.is_empty() {
                    let (laid_out, bounds) = (part.laid_out(&range), part.layout.bounds());
                    paint_highlight(&part.layout, laid_out, bounds, highlight_color(th), window);
                }
                paint_numbers(&part, &range, px(number_size), digit, th, window, cx);
            }
        },
    )
    .absolute()
    .size_full();
    gpui::div().relative().w_full().min_w_0().child(ground).child(block).into_any_element()
}

/// Only those in view: a long file has thousands.
fn paint_numbers(
    part: &Part,
    selected: &Range<usize>,
    font_size: Pixels,
    digit: Pixels,
    th: KarasTheme,
    window: &mut Window,
    cx: &mut App,
) {
    if part.lines.iter().all(|line| line.number.is_none()) {
        return;
    }
    let (bounds, height) = (part.layout.bounds(), part.layout.line_height());
    let (view, style) = (window.content_mask().bounds, window.text_style());
    let right = bounds.left() - px(NUMBER_GAP);
    let mut y = bounds.top();
    for (line, layout) in part.lines.iter().zip(part.layout.line_layouts()) {
        let top = y;
        y += layout.size(height).height;
        if top > view.bottom() {
            break;
        }
        let Some(number) = line.number.as_ref().filter(|_| top + height >= view.top()) else {
            continue;
        };
        let left = right - digit * number.text.len() as f32;
        let from = selected.start.max(number.at.start);
        let to = selected.end.min(number.at.end);
        if from < to {
            let x = left + digit * (from - number.at.start) as f32;
            let area = size(digit * (to - from) as f32, height - px(2.0));
            window.paint_quad(fill(Bounds::new(point(x, top + px(1.0)), area), highlight_color(th)));
        }
        let mut run = style.to_run(number.text.len());
        run.color = number.color;
        let shaped = window.text_system().shape_line(number.text.clone(), font_size, &[run], None);
        // It only fails for a glyph that can't be drawn, which leaves out the number alone.
        let _ = shaped.paint(point(left, top), height, TextAlign::Left, None, window, cx);
    }
}

fn paint_highlight(
    layout: &TextLayout,
    range: Range<usize>,
    bounds: Bounds<Pixels>,
    bg: Hsla,
    window: &mut Window,
) {
    for row in rows_of(layout, range, bounds) {
        window.paint_quad(fill(row, bg));
    }
}

/// The ground of what a note is on, with a line below. `colour` is that of a selection.
fn paint_noted(note: &Noted, text: &str, layout: &TextLayout, bounds: Bounds<Pixels>, colour: Hsla, window: &mut Window) {
    let rows = worded_rows(layout, text, &note.range, bounds);
    if let (Some((number, lines)), Some(row)) = (&note.begins, rows.first()) {
        lines.borrow_mut().push((*number, row.center().y));
    }
    let view = window.content_mask().bounds;
    for row in rows.into_iter().filter(|row| row.bottom() > view.top() && row.top() < view.bottom()) {
        window.paint_quad(fill(row, colour.opacity(if note.is_lit { 1.0 } else { 0.5 })));
        let line = Bounds::new(point(row.left(), row.bottom() - px(1.5)), size(row.size.width, px(1.5)));
        window.paint_quad(fill(line, colour.alpha(0.75)));
    }
}

/// A formula or a drawing that notes are on.
pub fn noted_block(noted: Vec<Noted>, th: KarasTheme, block: AnyElement) -> AnyElement {
    let paint = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            for Noted { is_lit, begins, .. } in &noted {
                if let Some((number, lines)) = begins {
                    lines.borrow_mut().push((*number, bounds.top() + px(12.0)));
                }
                let colour = highlight_color(th).opacity(if *is_lit { 1.0 } else { 0.5 });
                window.paint_quad(fill(bounds, colour).corner_radii(px(9.0)));
            }
        },
    );
    gpui::div().relative().w_full().min_w_0().child(block).child(paint.absolute().inset_0()).into_any_element()
}

/// The numbers of notes left of a message, each beside the line its passage begins on. Has to paint
/// after the texts that tell of these, and its parent be as wide as the message.
pub fn note_numbers(lines: NoteLines, colour: u32, on_look: Option<OnLook>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let mut lines = std::mem::take(&mut *lines.borrow_mut());
            lines.sort_by(|a, b| f32::from(a.1).total_cmp(&f32::from(b.1)).then(a.0.cmp(&b.0)));
            let (disc, mut free) = (px(NOTE_DISC), px(f32::MIN));
            let mut style = window.text_style();
            style.font_weight = gpui::FontWeight::BOLD;
            for (number, middle) in lines {
                let Some(number) = number else {
                    on_look.iter().for_each(|on_look| on_look(middle));
                    continue;
                };
                // Two on one line stand below each other.
                let top = (middle - disc / 2.0).max(free).round();
                free = top + disc + px(1.0);
                let left = bounds.left() - px(NOTE_LEFT) - disc / 2.0;
                let place = Bounds::new(point(left, top), size(disc, disc));
                if !place.intersects(&window.content_mask().bounds) {
                    continue;
                }
                window.paint_quad(fill(place, gpui::rgb(colour)).corner_radii(disc / 2.0));
                let text = SharedString::from(number.to_string());
                let mut run = style.to_run(text.len());
                run.color = gpui::white();
                let letters = px(if number < 100 { 9.6 } else { 7.2 });
                let text = window.text_system().shape_line(text, letters, &[run], None);
                let at = point(place.center().x - text.width() / 2.0, top);
                // It only fails for a glyph that can't be drawn.
                let _ = text.paint(at, disc, TextAlign::Left, None, window, cx);
            }
        },
    )
    .absolute()
    .inset_0()
}

/// The parts of the lines that `range` is on.
fn rows_of(layout: &TextLayout, range: Range<usize>, bounds: Bounds<Pixels>) -> Vec<Bounds<Pixels>> {
    let mut rows = Vec::new();
    if range.is_empty() {
        return rows;
    }
    let lh = layout.line_height();
    let Some(start) = layout.position_for_index(range.start) else {
        return rows;
    };
    let end = layout
        .position_for_index(range.end)
        .unwrap_or_else(|| point(bounds.right(), bounds.bottom() - lh));

    let pad = px(1.0);
    let height = (lh - pad * 2.0).max(px(4.0));
    let mut row = |x0: Pixels, x1: Pixels, y: Pixels| {
        let (x0, x1) = (x0.max(bounds.left()), x1.min(bounds.right()));
        if x1 > x0 {
            rows.push(Bounds::new(point(x0, y + pad), size(x1 - x0, height)));
        }
    };
    if (start.y - end.y).abs() < lh * 0.5 {
        row(start.x, end.x, start.y);
        return rows;
    }
    row(start.x, bounds.right(), start.y);
    let mut y = start.y + lh;
    while y + lh * 0.5 < end.y {
        row(bounds.left(), bounds.right(), y);
        y += lh;
    }
    row(bounds.left(), end.x, end.y);
    rows
}

/// The same without what has no words: the room after the end of a line, and the blanks around it.
fn worded_rows(
    layout: &TextLayout,
    text: &str,
    range: &Range<usize>,
    bounds: Bounds<Pixels>,
) -> Vec<Bounds<Pixels>> {
    let (high, pad) = (layout.line_height(), px(1.0));
    let (mut rows, mut top, mut start) = (Vec::new(), bounds.top(), 0);
    for line in layout.line_layouts() {
        let end = start + line.len();
        let (from, to) = (range.start.max(start), range.end.min(end));
        let words = if from < to { text.get(from..to).unwrap_or_default() } else { "" };
        let from = from + words.len() - words.trim_start().len();
        let to = from + words.trim().len();
        if from < to {
            let shaped = &line.unwrapped_layout;
            let (from, to) = (shaped.x_for_index(from - start), shaped.x_for_index(to - start));
            let breaks = line.wrap_boundaries().iter().map(|at| shaped.runs[at.run_ix].glyphs[at.glyph_ix].position.x);
            let mut left = Pixels::ZERO;
            for (n, right) in breaks.chain([shaped.width]).enumerate() {
                let (x0, x1) = (from.max(left) - left, to.min(right) - left);
                if x1 > x0 {
                    let at = point(bounds.left() + x0, top + high * n as f32 + pad);
                    rows.push(Bounds::new(at, size(x1 - x0, (high - pad * 2.0).max(px(4.0)))));
                }
                left = right;
            }
        }
        top += line.size(high).height;
        start = end + 1;
    }
    rows
}

impl Element for SelectableText {
    type RequestLayoutState = ();
    /// And the text in strips, where it fades out.
    type PrepaintState = (Hitbox, Vec<AnyElement>);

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
        self.styled.request_layout(None, None, window, cx)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.styled.prepaint(None, None, bounds, &mut (), window, cx);
        with_selection(|s| {
            let Some(lines) = &mut s.lines else { return };
            let (layout, mut top) = (self.styled.layout(), bounds.top());
            let height = layout.line_height();
            for line in layout.line_layouts() {
                let end = top + line.size(height).height;
                while top + height * 0.5 < end {
                    lines.push(Line { top, bottom: top + height, piece: false });
                    top += height;
                }
            }
        });
        let strips = faded(self.styled.layout(), bounds, window, cx);
        (window.insert_hitbox(bounds, HitboxBehavior::Normal), strips)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        (hitbox, strips): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let layout = self.styled.layout().clone();
        if hitbox.is_hovered(window) {
            let over_link = !self.links.is_empty()
                && layout
                    .index_for_position(window.mouse_position())
                    .is_ok_and(|ix| self.links.iter().any(|(r, _)| r.contains(&ix)));
            let cursor = if over_link {
                CursorStyle::PointingHand
            } else {
                CursorStyle::IBeam
            };
            window.set_cursor_style(cursor, hitbox);
        }

        let body = RunBody {
            hitbox: hitbox.clone(),
            parts: vec![Part {
                layout: layout.clone(),
                lines: Arc::new([PartLine { from: 0, shows: 0..self.text.len(), number: None }]),
            }],
            digit: Pixels::ZERO,
            links: std::mem::take(&mut self.links),
            cwd: self.cwd.clone(),
        };
        let range = with_selection(|s| {
            s.paint_run(self.key.clone(), self.text.clone(), bounds, Some(body))
        });
        for note in &self.noted {
            paint_noted(note, &self.text, &layout, bounds, self.highlight, window);
        }
        paint_highlight(&layout, range, bounds, self.highlight, window);
        if strips.is_empty() {
            self.styled.paint(None, None, bounds, &mut (), &mut (), window, cx);
        }
        for strip in strips {
            strip.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(key: &'static str, idx: usize) -> Endpoint {
        Endpoint {
            key: SharedString::new_static(key),
            idx,
        }
    }

    fn walk(anchor: Endpoint, head: Endpoint) -> Vec<Range<usize>> {
        let mut walk = Walk::Before;
        ["a", "b", "c", "d"]
            .iter()
            .map(|key| walk.step(key, 10, &anchor, &head))
            .collect()
    }

    #[test]
    fn walk_covers_everything_between_endpoints_in_either_direction() {
        let expected = vec![0..0, 4..10, 0..10, 0..3];
        assert_eq!(walk(at("b", 4), at("d", 3)), expected);
        assert_eq!(walk(at("d", 3), at("b", 4)), expected);
    }

    #[test]
    fn only_whole_lines_show_of_what_is_folded() {
        let texts = |n: usize, high: f32| (0..n).map(move |i| (i as f32 * high, (i + 1) as f32 * high, false));
        assert_eq!(first_lines(texts(6, 20.0).collect(), 85.0, 20.0), 80.0);
        assert_eq!(first_lines(texts(5, 20.0).collect(), 80.0, 20.0), f32::INFINITY);
        // Rows of a table, the first with two lines in one of its cells.
        let cells = [(7.0, 27.0), (7.0, 27.0), (27.0, 47.0), (61.0, 81.0), (61.0, 81.0), (95.0, 115.0)];
        let mut rows: Vec<_> = cells.map(|(top, bottom)| (top, bottom, false)).into();
        assert_eq!(first_lines(rows.clone(), 90.0, 20.0), f32::INFINITY);
        rows.extend([(129.0, 149.0, false), (163.0, 183.0, false)]);
        assert_eq!(first_lines(rows, 90.0, 20.0), 90.0);
        let picture = |high: f32| vec![(0.0, high, true), (high, high + 20.0, false)];
        assert_eq!(first_lines(picture(60.0), 80.0, 20.0), f32::INFINITY);
        assert_eq!(first_lines(picture(180.0), 80.0, 20.0), 180.0);
        assert_eq!(first_lines(picture(400.0), 80.0, 20.0), 80.0);
    }

    #[test]
    fn walk_within_one_run_orders_the_endpoints() {
        assert_eq!(walk(at("b", 7), at("b", 2)), vec![0..0, 2..7, 0..0, 0..0]);
    }
}
