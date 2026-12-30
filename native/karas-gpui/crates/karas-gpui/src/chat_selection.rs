//! Text selection that spans a whole chat feed: paragraphs, list items, table cells,
//! code blocks, formulas and messages.
//!
//! Every selectable run registers itself while it paints, so `runs` is the feed in
//! document order. A selection is two endpoints in that order, and one set of mouse
//! handlers per feed ([`selection_surface`]) moves them.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::ops::Range;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, CursorStyle, DispatchPhase, Element, ElementId, GlobalElementId,
    Hitbox, HitboxBehavior, Hsla, InspectorElementId, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollHandle, SharedString, StyledText, TextAlign,
    TextLayout, Window, canvas, fill, point, prelude::*, px, size,
};
use karas_core::openui::resolve_image_path;

use crate::components::word_range_at;
use crate::macos_chrome::open_external_path;
use crate::theme::{KarasTheme, with_alpha};

/// The feed a run belongs to. A selection never crosses from one feed into another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    Main,
    Side,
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
}

struct Run {
    surface: Surface,
    key: SharedString,
    text: SharedString,
    bounds: Bounds<Pixels>,
    /// `None` for blocks selected whole (formulas, diagrams, diffs).
    body: Option<RunBody>,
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

/// How far numbers are from their lines.
pub const NUMBER_GAP: f32 = 10.0;

/// How wide a digit is in the monospaced font.
pub fn digit_width(font_size: f32) -> f32 {
    font_size * 0.6
}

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
    content_top: [Pixels; 2],
}

thread_local! {
    static SELECTION: RefCell<ChatSelection> = const {
        RefCell::new(ChatSelection {
            runs: Vec::new(),
            painting: Surface::Main,
            walk: Walk::Before,
            selected: None,
            dragging: false,
            content_top: [Pixels::ZERO; 2],
        })
    };
}

fn with_selection<R>(f: impl FnOnce(&mut ChatSelection) -> R) -> R {
    SELECTION.with(|slot| f(&mut slot.borrow_mut()))
}

impl ChatSelection {
    fn endpoint_at(&self, surface: Surface, position: Point<Pixels>) -> Option<Endpoint> {
        let away = |run: &Run| distance(run.bounds, position);
        let run = self
            .runs
            .iter()
            .filter(|r| r.surface == surface)
            .min_by(|a, b| nearer(away(a), away(b)))?;
        Some(Endpoint {
            key: run.key.clone(),
            idx: run.index_at(position, true),
        })
    }

    fn drag_to(&mut self, position: Point<Pixels>) -> bool {
        let Some(surface) = self.selected.as_ref().map(|s| s.surface) else {
            return false;
        };
        let Some(next) = self.endpoint_at(surface, position) else {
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

    /// Returns whether anything changed.
    fn press(&mut self, surface: Surface, ev: &MouseDownEvent, window: &Window) -> bool {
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
            && sel.surface == surface
        {
            sel.head = at(idx);
            self.dragging = true;
            return true;
        }
        let (range, dragging) = match ev.click_count {
            0 | 1 => (idx..idx, true),
            2 => (word_range_at(&run.text, idx), false),
            _ => (0..run.text.len(), false),
        };
        self.selected = Some(Selected {
            surface,
            anchor: at(range.start),
            head: at(range.end),
        });
        self.dragging = dragging;
        true
    }

    /// Ends a drag. A plain click selects nothing and returns the link under it.
    fn release(&mut self, ev: &MouseUpEvent, window: &Window) -> Option<(String, SharedString)> {
        self.dragging = false;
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

    fn selected_runs(&self) -> Vec<(&Run, Range<usize>)> {
        let Some(sel) = &self.selected else {
            return Vec::new();
        };
        let mut walk = Walk::Before;
        self.runs
            .iter()
            .filter(|r| r.surface == sel.surface)
            .map(|r| (r, walk.step(&r.key, r.text.len(), &sel.anchor, &sel.head)))
            .filter(|(_, range)| !range.is_empty())
            .collect()
    }

    fn text(&self) -> String {
        let mut out = String::new();
        let mut prev: Option<Bounds<Pixels>> = None;
        for (run, range) in self.selected_runs() {
            if let Some(prev) = prev {
                // Cells of one table row sit side by side; everything else stacks.
                let same_row =
                    run.bounds.top() < prev.bottom() && run.bounds.left() >= prev.right();
                out.push(if same_row { '\t' } else { '\n' });
            }
            out.push_str(run.text.get(range).unwrap_or_default());
            prev = Some(run.bounds);
        }
        out.replace('\u{202F}', "")
    }

    /// Registers a painted run and returns the part of it to highlight.
    fn paint_run(&mut self, run: Run) -> Range<usize> {
        let range = match &self.selected {
            Some(sel) if sel.surface == run.surface => {
                self.walk
                    .step(&run.key, run.text.len(), &sel.anchor, &sel.head)
            }
            _ => 0..0,
        };
        self.runs.push(run);
        range
    }
}

/// The selected text, `None` when nothing is selected.
pub fn selected_text() -> Option<String> {
    with_selection(|s| Some(s.text()).filter(|t| !t.is_empty()))
}

/// The runs drawn last, with where they are.
#[cfg(test)]
pub fn painted() -> Vec<(String, Bounds<Pixels>)> {
    with_selection(|s| s.runs.iter().map(|r| (r.text.to_string(), r.bounds)).collect())
}

/// Drops the selection.
pub fn clear_selection() {
    with_selection(|s| {
        s.selected = None;
        s.dragging = false;
    });
}

/// First and last selected line of a finished selection, for placing actions beside it.
pub struct SelectionSpan {
    pub left: Pixels,
    /// Relative to the feed's scrolled content.
    pub top: Pixels,
    pub bottom: Pixels,
}

pub fn selection_span(surface: Surface) -> Option<SelectionSpan> {
    with_selection(|s| {
        if s.dragging || s.selected.as_ref()?.surface != surface {
            return None;
        }
        let content_top = s.content_top[surface as usize];
        let runs = s.selected_runs();
        let (first, from) = runs.first()?;
        let (last, to) = runs.last()?;
        // Either may lie between two parts.
        let start = first
            .body
            .as_ref()
            .and_then(|b| {
                b.parts.iter().find(|p| p.line_at(from.start).is_some())?.position_of(from.start)
            })
            .unwrap_or(first.bounds.origin);
        let bottom = last
            .body
            .as_ref()
            .and_then(|b| {
                let begins = |p: &&Part| p.lines.first().is_some_and(|l| l.shows.start <= to.end);
                let part = b.parts.iter().rfind(begins)?;
                let end = part.lines.last()?.shows.end.min(to.end);
                Some(part.position_of(end)?.y + part.layout.line_height())
            })
            .unwrap_or(last.bounds.bottom());
        Some(SelectionSpan {
            left: start.x,
            top: start.y - content_top,
            bottom: bottom - content_top,
        })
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
        |_, _, _| {},
        move |viewport, _, window, _| {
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
                    && with_selection(|s| s.press(surface, ev, window))
                {
                    window.refresh();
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
                        s.dragging = false;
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
                if let Some((url, cwd)) = with_selection(|s| s.release(ev, window)) {
                    match resolve_image_path(&url, &cwd) {
                        Some(local) => open_external_path(&local.to_string_lossy()),
                        None => open_external_path(&url),
                    }
                }
                window.refresh();
            });
        },
    )
    .absolute()
    .size_full()
}

/// Scrolls faster the further `mouse` is past the edge. Returns whether it moved.
fn edge_scroll(scroll: &ScrollHandle, viewport: Bounds<Pixels>, mouse: Point<Pixels>) -> bool {
    let past = if mouse.y > viewport.bottom() {
        mouse.y - viewport.bottom()
    } else if mouse.y < viewport.top() {
        mouse.y - viewport.top()
    } else {
        return false;
    };
    let step = px((f32::from(past) * 0.25).clamp(-24.0, 24.0));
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
    clipped: bool,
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
            clipped: false,
        }
    }

    /// Something around it may cut it off. What is hidden then doesn't lie over what is below.
    pub fn clipped(mut self) -> Self {
        self.clipped = true;
        self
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

/// Covers a block that has no selectable characters of its own (a formula, a diagram)
/// so that a selection passing over it includes `source`.
pub fn selectable_block(
    key: impl Into<SharedString>,
    source: impl Into<SharedString>,
    th: KarasTheme,
    block: AnyElement,
) -> AnyElement {
    let (key, text) = (key.into(), source.into());
    let cover = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let range = with_selection(|s| {
                s.paint_run(Run {
                    surface: s.painting,
                    key,
                    text,
                    bounds,
                    body: None,
                })
            });
            if !range.is_empty() {
                window.paint_quad(fill(bounds, highlight_color(th)).corner_radii(px(9.0)));
            }
        },
    )
    .absolute()
    .size_full();
    gpui::div()
        .relative()
        .w_full()
        .min_w_0()
        .child(block)
        .child(cover)
        .into_any_element()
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
    let digit = px(digit_width(number_size));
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
                let surface = s.painting;
                s.paint_run(Run { surface, key, text, bounds, body: Some(body) })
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
    if range.is_empty() {
        return;
    }
    let lh = layout.line_height();
    let Some(start) = layout.position_for_index(range.start) else {
        return;
    };
    let end = layout
        .position_for_index(range.end)
        .unwrap_or_else(|| point(bounds.right(), bounds.bottom() - lh));

    let pad = px(1.0);
    let height = (lh - pad * 2.0).max(px(4.0));
    let mut row = |x0: Pixels, x1: Pixels, y: Pixels| {
        let (x0, x1) = (x0.max(bounds.left()), x1.min(bounds.right()));
        if x1 > x0 {
            window.paint_quad(fill(
                Bounds::new(point(x0, y + pad), size(x1 - x0, height)),
                bg,
            ));
        }
    };
    if (start.y - end.y).abs() < lh * 0.5 {
        row(start.x, end.x, start.y);
        return;
    }
    row(start.x, bounds.right(), start.y);
    let mut y = start.y + lh;
    while y + lh * 0.5 < end.y {
        row(bounds.left(), bounds.right(), y);
        y += lh;
    }
    row(bounds.left(), end.x, end.y);
}

impl Element for SelectableText {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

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
    ) -> Hitbox {
        self.styled.prepaint(None, None, bounds, &mut (), window, cx);
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        hitbox: &mut Hitbox,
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

        let shown = if self.clipped { bounds.intersect(&window.content_mask().bounds) } else { bounds };
        let range = with_selection(|s| {
            s.paint_run(Run {
                surface: s.painting,
                key: self.key.clone(),
                text: self.text.clone(),
                bounds: shown,
                body: Some(RunBody {
                    hitbox: hitbox.clone(),
                    parts: vec![Part {
                        layout: layout.clone(),
                        lines: Arc::new([PartLine { from: 0, shows: 0..self.text.len(), number: None }]),
                    }],
                    digit: Pixels::ZERO,
                    links: std::mem::take(&mut self.links),
                    cwd: self.cwd.clone(),
                }),
            })
        });
        paint_highlight(&layout, range, bounds, self.highlight, window);
        self.styled
            .paint(None, None, bounds, &mut (), &mut (), window, cx);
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
    fn walk_within_one_run_orders_the_endpoints() {
        assert_eq!(walk(at("b", 7), at("b", 2)), vec![0..0, 2..7, 0..0, 0..0]);
    }
}
