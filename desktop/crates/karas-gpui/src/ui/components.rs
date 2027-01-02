use std::borrow::Cow;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, AvailableSpace, Bounds, ClipboardEntry, ClipboardItem, ContentMask, Context, CursorStyle,
    DispatchPhase, Div, ElementId, ElementInputHandler, Entity, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, Font, GlobalElementId, HighlightStyle, Hsla, KeyBinding, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, ScrollEvent, ShapedLine,
    SharedString, Style, Subscription, TextRun, UTF16Selection, UnderlineStyle, Window, actions, div,
    fill, point, prelude::*, px, relative, size, svg,
};
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

use crate::app::text_menu::{Edit, TextMenu};
use crate::content::chat_selection::edge_step;
use crate::content::markdown::highlight_code_syntect_cached;
use crate::picture::notes::copied;
use crate::ui::assets::agent_icon_asset;
use crate::ui::copy_button::{Copied, write_text};
use crate::ui::mark::Key;
use crate::ui::theme::{KarasTheme, with_alpha};

actions!(
    karas_input,
    [
        InputBackspace,
        InputDelete,
        InputLeft,
        InputRight,
        InputUp,
        InputDown,
        InputSelectLeft,
        InputSelectRight,
        InputSelectUp,
        InputSelectDown,
        InputSelectAll,
        InputHome,
        InputEnd,
        InputWordLeft,
        InputWordRight,
        InputSelectWordLeft,
        InputSelectWordRight,
        InputDeleteWordLeft,
        InputDeleteWordRight,
        InputLineStart,
        InputLineEnd,
        InputSelectLineStart,
        InputSelectLineEnd,
        InputDeleteLineStart,
        InputDeleteLineEnd,
        InputDocStart,
        InputDocEnd,
        InputSelectDocStart,
        InputSelectDocEnd,
        InputUndo,
        InputRedo,
        InputPaste,
        InputCut,
        InputCopy,
        InputSubmit,
        InputSubmitAll,
        InputNewline,
        InputTab,
    ]
);

const MAX_UNDO_HISTORY: usize = 100;

pub fn register_input_keybindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("backspace", InputBackspace, Some("KarasInput")),
        KeyBinding::new("delete", InputDelete, Some("KarasInput")),
        KeyBinding::new("left", InputLeft, Some("KarasInput")),
        KeyBinding::new("right", InputRight, Some("KarasInput")),
        KeyBinding::new("up", InputUp, Some("KarasInput")),
        KeyBinding::new("down", InputDown, Some("KarasInput")),
        KeyBinding::new("shift-left", InputSelectLeft, Some("KarasInput")),
        KeyBinding::new("shift-right", InputSelectRight, Some("KarasInput")),
        KeyBinding::new("shift-up", InputSelectUp, Some("KarasInput")),
        KeyBinding::new("shift-down", InputSelectDown, Some("KarasInput")),
        KeyBinding::new("cmd-a", InputSelectAll, Some("KarasInput")),
        KeyBinding::new("home", InputHome, Some("KarasInput")),
        KeyBinding::new("end", InputEnd, Some("KarasInput")),
        KeyBinding::new("alt-left", InputWordLeft, Some("KarasInput")),
        KeyBinding::new("alt-right", InputWordRight, Some("KarasInput")),
        KeyBinding::new("shift-alt-left", InputSelectWordLeft, Some("KarasInput")),
        KeyBinding::new("shift-alt-right", InputSelectWordRight, Some("KarasInput")),
        KeyBinding::new("alt-backspace", InputDeleteWordLeft, Some("KarasInput")),
        KeyBinding::new("alt-delete", InputDeleteWordRight, Some("KarasInput")),
        KeyBinding::new("cmd-left", InputLineStart, Some("KarasInput")),
        KeyBinding::new("ctrl-a", InputLineStart, Some("KarasInput")),
        KeyBinding::new("cmd-right", InputLineEnd, Some("KarasInput")),
        KeyBinding::new("ctrl-e", InputLineEnd, Some("KarasInput")),
        KeyBinding::new("shift-cmd-left", InputSelectLineStart, Some("KarasInput")),
        KeyBinding::new("shift-cmd-right", InputSelectLineEnd, Some("KarasInput")),
        KeyBinding::new("cmd-backspace", InputDeleteLineStart, Some("KarasInput")),
        KeyBinding::new("ctrl-k", InputDeleteLineEnd, Some("KarasInput")),
        KeyBinding::new("cmd-up", InputDocStart, Some("KarasInput")),
        KeyBinding::new("cmd-down", InputDocEnd, Some("KarasInput")),
        KeyBinding::new("shift-cmd-up", InputSelectDocStart, Some("KarasInput")),
        KeyBinding::new("shift-cmd-down", InputSelectDocEnd, Some("KarasInput")),
        KeyBinding::new("shift-home", InputSelectDocStart, Some("KarasInput")),
        KeyBinding::new("shift-end", InputSelectDocEnd, Some("KarasInput")),
        KeyBinding::new("cmd-z", InputUndo, Some("KarasInput")),
        KeyBinding::new("shift-cmd-z", InputRedo, Some("KarasInput")),
        KeyBinding::new("cmd-z", InputUndo, Some("KarasPicture")),
        KeyBinding::new("shift-cmd-z", InputRedo, Some("KarasPicture")),
        KeyBinding::new("cmd-v", InputPaste, Some("KarasInput")),
        KeyBinding::new("cmd-c", InputCopy, Some("KarasInput")),
        KeyBinding::new("cmd-x", InputCut, Some("KarasInput")),
        KeyBinding::new("enter", InputSubmit, Some("KarasInput")),
        KeyBinding::new("cmd-enter", InputSubmitAll, Some("KarasInput")),
        KeyBinding::new("shift-enter", InputNewline, Some("KarasInput")),
        KeyBinding::new("tab", InputTab, Some("KarasInput")),
    ]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Whitespace,
    Word,
    Cjk,
    Punct,
}

fn is_cjk(c: char) -> bool {
    matches!(
        c,
        '\u{3040}'..='\u{309F}'
            | '\u{30A0}'..='\u{30FF}'
            | '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{AC00}'..='\u{D7AF}'
            | '\u{F900}'..='\u{FAFF}'
    )
}

fn char_class(c: char) -> CharClass {
    if c.is_whitespace() {
        CharClass::Whitespace
    } else if is_cjk(c) {
        CharClass::Cjk
    } else if c.is_alphanumeric() || c == '_' {
        CharClass::Word
    } else {
        CharClass::Punct
    }
}

fn clamp_char_boundary(s: &str, offset: usize) -> usize {
    let mut i = offset.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

pub(crate) fn prev_word_boundary(s: &str, offset: usize) -> usize {
    let off = clamp_char_boundary(s, offset);
    if off == 0 {
        return 0;
    }
    let mut iter = s[..off].char_indices().rev().peekable();
    while let Some(&(_, c)) = iter.peek() {
        if char_class(c) == CharClass::Whitespace {
            iter.next();
        } else {
            break;
        }
    }
    let Some((mut start, first)) = iter.next() else {
        return 0;
    };
    let cls = char_class(first);
    for (idx, c) in iter {
        if char_class(c) == cls {
            start = idx;
        } else {
            break;
        }
    }
    start
}

pub(crate) fn next_word_boundary(s: &str, offset: usize) -> usize {
    let off = clamp_char_boundary(s, offset);
    if off >= s.len() {
        return s.len();
    }
    let mut iter = s[off..].char_indices().peekable();
    while let Some(&(_, c)) = iter.peek() {
        if char_class(c) == CharClass::Whitespace {
            iter.next();
        } else {
            break;
        }
    }
    let Some((rel, first)) = iter.next() else {
        return s.len();
    };
    let cls = char_class(first);
    let mut end = off + rel + first.len_utf8();
    for (rel_idx, c) in iter {
        if char_class(c) == cls {
            end = off + rel_idx + c.len_utf8();
        } else {
            break;
        }
    }
    end
}

pub(crate) fn word_range_at(s: &str, offset: usize) -> Range<usize> {
    if s.is_empty() {
        return 0..0;
    }
    let off = clamp_char_boundary(s, offset);
    let (anchor, ch) = if let Some(c) = s[off..].chars().next() {
        if c == '\n' || s[off..].starts_with("\r\n") {
            if let Some((prev_i, prev_c)) = s[..off].char_indices().next_back()
                && prev_c != '\n'
            {
                (prev_i, prev_c)
            } else {
                return off..off;
            }
        } else {
            (off, c)
        }
    } else if let Some((prev_i, prev_c)) = s[..off].char_indices().next_back() {
        if prev_c == '\n' {
            return off..off;
        }
        (prev_i, prev_c)
    } else {
        return 0..0;
    };

    let cls = char_class(ch);
    let mut start = anchor;
    for (i, c) in s[..anchor].char_indices().rev() {
        if c == '\n' || char_class(c) != cls {
            break;
        }
        start = i;
    }
    let mut end = anchor + ch.len_utf8();
    for (rel_i, c) in s[end..].char_indices() {
        if matches!(c, '\r' | '\n') || char_class(c) != cls {
            break;
        }
        end = anchor + ch.len_utf8() + rel_i + c.len_utf8();
    }
    start..end
}

pub(crate) fn line_start_at(s: &str, offset: usize) -> usize {
    let off = clamp_char_boundary(s, offset);
    s[..off].rfind('\n').map(|i| i + 1).unwrap_or(0)
}

pub(crate) fn line_end_at(s: &str, offset: usize) -> usize {
    let off = clamp_char_boundary(s, offset);
    let Some(len) = s[off..].find('\n') else { return s.len() };
    off + s[off..off + len].strip_suffix('\r').map_or(len, str::len)
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum InputEvent {
    Changed(String),
    Submitted(String),
    PastedImage {
        format: String,
        bytes: Vec<u8>,
    },
    PastedFiles(Vec<std::path::PathBuf>),
    HistoryPrev,
    HistoryNext,
    /// Up was pressed at the start of text that isn't replaced by an earlier entry.
    UpFromStart,
    TabComplete,
    /// Undo was asked for, and all of it is undone.
    NothingToUndo,
    /// Backspace was pressed, and there is no text.
    NothingToDelete,
}

/// One row of text as it is shown. A line wider than the input takes several.
struct InputRow {
    /// Where in the text it begins.
    start: usize,
    line: Rc<ShapedLine>,
    /// The next row goes on with the same line.
    wraps: bool,
}

impl InputRow {
    fn end(&self) -> usize {
        self.start + self.line.text.len()
    }

    fn x_of(&self, offset: usize) -> Pixels {
        self.line.x_for_index(offset.clamp(self.start, self.end()) - self.start)
    }

    /// The edge of a character that is nearest to `x`, which may be the end of the row.
    fn edge_at(&self, x: Pixels) -> usize {
        let (text, at) = (&self.line.text, self.line.closest_index_for_x(x));
        let is_edge = GraphemeCursor::new(at, text.len(), true).is_boundary(text, 0) != Ok(false);
        // One that is drawn in parts is still one.
        let at = if is_edge { at } else { text[..at].grapheme_indices(true).next_back().map_or(0, |(i, _)| i) };
        self.start + at
    }

    /// The character that is drawn at `x`, or the end of the row.
    fn char_at(&self, x: Pixels) -> usize {
        self.start + self.line.index_for_x(x).unwrap_or(self.line.text.len())
    }

    /// Where the caret goes at `x`.
    fn offset_at(&self, x: Pixels) -> usize {
        let at = self.edge_at(x);
        // Where a row wraps, its end is the start of the next one.
        if self.wraps && at == self.end() {
            self.start + self.line.text.grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
        } else {
            at
        }
    }
}

/// The row an offset is shown in.
fn row_of(rows: &[InputRow], offset: usize) -> usize {
    rows.iter().rposition(|row| row.start <= offset).unwrap_or(0)
}

/// Adds the rows of some whole lines, which begin at `from` in the text they are of.
fn layout_rows(
    rows: &mut Vec<InputRow>,
    lines: &str,
    from: usize,
    look: &Look,
    mut runs_of: impl FnMut(Range<usize>) -> Vec<TextRun>,
    window: &Window,
) {
    let system = window.text_system();
    let mut line_start = from;
    for whole in lines.split('\n') {
        // The caret doesn't get between the two characters of a line break.
        let line = whole.strip_suffix('\r').unwrap_or(whole);
        let runs = runs_of(line_start..line_start + line.len());
        let line_text = SharedString::from(line.to_string());
        let mut rest = system.shape_line(line_text.clone(), look.size, &runs, None);
        let mut start = line_start;
        if let Some(width) = look.wrap.filter(|width| rest.width() > *width)
            && let Ok(wrapped) = system.shape_text(line_text, look.size, &runs, Some(width), None)
        {
            for wrapped in &wrapped {
                for at in wrapped.wrap_boundaries() {
                    let glyph = &wrapped.runs()[at.run_ix].glyphs[at.glyph_ix];
                    let next = line_start + glyph.index;
                    if next > start {
                        let (row, after) = rest.split_at(next - start);
                        rows.push(InputRow { start, line: Rc::new(row), wraps: true });
                        (rest, start) = (after, next);
                    }
                }
            }
        }
        rows.push(InputRow { start, line: Rc::new(rest), wraps: false });
        line_start += whole.len() + 1;
    }
}

/// What the rows of a text depend on besides the text.
#[derive(Clone, PartialEq)]
struct Look {
    font: Font,
    size: Pixels,
    wrap: Option<Pixels>,
    color: Hsla,
    syntax: Option<&'static str>,
    dark: bool,
}

/// The rows last laid out. Long text is drawn many times over, and changes in few lines at once.
#[derive(Default)]
struct LaidOut {
    text: String,
    marked: Option<Range<usize>>,
    look: Option<Look>,
    rows: Vec<InputRow>,
}

/// The lines in which two texts differ, or what is marked in them: where these begin, and where
/// the lines after them do in either text, which is past its end if there are none.
fn changed_lines(
    (old, old_marked): (&str, Option<&Range<usize>>),
    (new, new_marked): (&str, Option<&Range<usize>>),
) -> (usize, usize, usize) {
    let marks = || old_marked.into_iter().chain(new_marked);
    let (a, b) = (old.as_bytes(), new.as_bytes());
    let same = a.iter().zip(b).take_while(|(a, b)| a == b).count();
    let same = marks().fold(same, |same, marked| same.min(marked.start));
    let start = b[..same].iter().rposition(|b| *b == b'\n').map_or(0, |at| at + 1);
    let (a_rest, b_rest) = (&a[same..], &b[same..]);
    let mut after = a_rest.iter().rev().zip(b_rest.iter().rev()).take_while(|(a, b)| a == b).count();
    for (text, marked) in [(a, old_marked), (b, new_marked)] {
        after = marked.map_or(after, |marked| after.min(text.len().saturating_sub(marked.end)));
    }
    let left = b[b.len() - after..].iter().position(|b| *b == b'\n').map(|at| after - at - 1);
    match left {
        Some(left) => (start, old.len() - left, new.len() - left),
        None => (start, old.len() + 1, new.len() + 1),
    }
}

impl LaidOut {
    /// Lays out `text`, if that isn't done. `colors` are those of its syntax.
    fn lay_out(
        &mut self,
        text: Cow<str>,
        marked: Option<Range<usize>>,
        look: Look,
        colors: impl FnOnce() -> Option<Arc<Vec<(Range<usize>, HighlightStyle)>>>,
        window: &Window,
    ) {
        let same_look = self.look.as_ref() == Some(&look);
        if same_look && self.text == *text && self.marked == marked {
            return;
        }
        // A change may colour lines far from it.
        let (from, old_to, to) = if same_look && look.syntax.is_none() {
            changed_lines((&self.text, self.marked.as_ref()), (&text, marked.as_ref()))
        } else {
            (0, self.text.len() + 1, text.len() + 1)
        };
        let colors = colors();
        let colors = colors.as_deref().map_or(&[][..], Vec::as_slice);
        let mut next_color = 0usize;
        let runs = |line: Range<usize>| {
            let mut runs = Vec::new();
            let mut at = line.start;
            while at < line.end {
                let (mut end, mut color, mut underline) = (line.end, look.color, None);
                while colors.get(next_color).is_some_and(|(r, _)| r.end <= at) {
                    next_color += 1;
                }
                if let Some((r, style)) = colors.get(next_color) {
                    if r.start <= at {
                        end = end.min(r.end);
                        color = style.color.unwrap_or(look.color);
                    } else {
                        end = end.min(r.start);
                    }
                }
                if let Some(marked) = &marked {
                    if at < marked.start {
                        end = end.min(marked.start);
                    } else if at < marked.end {
                        end = end.min(marked.end);
                        underline = Some(UnderlineStyle {
                            color: Some(color),
                            thickness: px(1.0),
                            wavy: false,
                        });
                    }
                }
                runs.push(TextRun {
                    len: end - at,
                    font: look.font.clone(),
                    color,
                    background_color: None,
                    underline,
                    strikethrough: None,
                });
                at = end;
            }
            runs
        };
        let mut rows = Vec::new();
        layout_rows(&mut rows, &text[from..to - 1], from, &look, runs, window);
        let first = self.rows.partition_point(|row| row.start < from);
        let last = self.rows.partition_point(|row| row.start < old_to);
        for row in &mut self.rows[last..] {
            row.start = row.start - old_to + to;
        }
        self.rows.splice(first..last, rows);
        self.text = text.into_owned();
        (self.marked, self.look) = (marked, Some(look));
    }
}

/// What a drag selects by, which is how often the mouse was pressed for it.
#[derive(Clone, Copy, PartialEq)]
enum By {
    Character,
    Word,
    Line,
}

/// A selection that is being dragged.
struct Drag {
    /// Where the mouse is.
    at: Point<Pixels>,
    by: By,
    /// The word or the line it began with, which stays selected.
    from: Range<usize>,
    /// It ends when the keyboard goes elsewhere, which it does with the window too.
    _ends: Subscription,
}

/// Room for the caret after the last character of a full row.
const CARET_W: Pixels = px(1.5);

/// Reusable GPUI native text input supporting single-line and multiline editing,
/// CJK IME composition, mouse selection, clipboard copy/cut/paste, and Enter submit.
pub struct KarasTextInput {
    pub focus_handle: FocusHandle,
    pub content: String,
    pub placeholder: SharedString,
    pub multiline: bool,
    pub monospace: bool,
    mono: &'static str,
    /// A password: it is not shown, and can't be copied.
    pub secret: bool,
    /// Colours the text as this language, by its syntect token.
    pub syntax: Option<&'static str>,
    dark: bool,
    pub submit_on_enter: bool,
    pub submit_on_cmd_enter: bool,
    /// Pasted files go with what is written.
    pub takes_files: bool,
    pub max_visible_lines: usize,
    /// A text it is given shows from its start. Otherwise one writes on at its end.
    pub opens_at_start: bool,
    pub font_size: f32,
    pub text_color: Hsla,
    pub placeholder_color: Hsla,
    pub caret_color: Hsla,
    pub selection_color: Hsla,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    laid_out: LaidOut,
    /// How far its content is scrolled, when there is more than it shows.
    scroll: Point<Pixels>,
    max_scroll: Point<Pixels>,
    /// The caret and text length last shown. When they change, the caret is scrolled to.
    shown_caret: Option<(usize, usize)>,
    /// A key was pressed that goes to the caret, which is scrolled to though it may not have moved.
    reveals_caret: bool,
    last_bounds: Option<Bounds<Pixels>>,
    /// Where up or down left the caret, and how far right they want it, past shorter lines too.
    column: Option<(usize, Pixels)>,
    drag: Option<Drag>,
    undo_stack: Vec<(String, Range<usize>)>,
    redo_stack: Vec<(String, Range<usize>)>,
}

impl EventEmitter<InputEvent> for KarasTextInput {}

impl Focusable for KarasTextInput {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl KarasTextInput {
    pub fn new(
        cx: &mut Context<Self>,
        placeholder: impl Into<SharedString>,
        multiline: bool,
        submit_on_enter: bool,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: String::new(),
            placeholder: placeholder.into(),
            multiline,
            monospace: false,
            mono: "",
            secret: false,
            syntax: None,
            dark: true,
            submit_on_enter,
            submit_on_cmd_enter: false,
            takes_files: false,
            max_visible_lines: 10,
            opens_at_start: false,
            font_size: 13.0,
            text_color: gpui::rgb(0xededf1).into(),
            placeholder_color: gpui::rgba(0x8b8b94cc).into(),
            caret_color: gpui::rgb(0x6aa6ff).into(),
            selection_color: gpui::rgba(0x6aa6ff44).into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            laid_out: LaidOut::default(),
            scroll: Point::default(),
            max_scroll: Point::default(),
            shown_caret: None,
            reveals_caret: false,
            last_bounds: None,
            column: None,
            drag: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn set_font_size(&mut self, size: f32) {
        if self.font_size != size {
            self.font_size = size;
            // Its rows are elsewhere now.
            self.shown_caret = None;
        }
    }

    pub fn apply_theme(&mut self, th: &KarasTheme) {
        self.mono = th.fonts.mono;
        self.dark = th.dark;
        self.text_color = th.fg;
        self.placeholder_color = with_alpha(th.muted_fg, 0.72);
        self.caret_color = th.primary;
        self.selection_color = with_alpha(th.primary, 0.28);
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.content = text.into();
        let caret = if self.opens_at_start { 0 } else { self.content.len() };
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
        self.drag = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        cx.notify();
    }

    /// What was typed until now is undone by whoever it belongs to.
    pub fn forget_undo(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.content.clear();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.drag = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        cx.emit(InputEvent::Changed(String::new()));
        cx.notify();
    }

    #[cfg(test)]
    pub fn selection(&self) -> Range<usize> {
        self.selected_range.clone()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn prev_char_boundary(&self, offset: usize) -> usize {
        let before = &self.content[..offset.min(self.content.len())];
        before.grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
    }

    fn next_char_boundary(&self, offset: usize) -> usize {
        let off = offset.min(self.content.len());
        self.content[off..].graphemes(true).next().map_or(self.content.len(), |c| off + c.len())
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8 = 0;
        let mut utf16 = 0;
        for ch in self.content.chars() {
            if utf16 >= offset {
                break;
            }
            utf16 += ch.len_utf16();
            utf8 += ch.len_utf8();
        }
        utf8
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16 = 0;
        let mut utf8 = 0;
        for ch in self.content.chars() {
            if utf8 >= offset {
                break;
            }
            utf8 += ch.len_utf8();
            utf16 += ch.len_utf16();
        }
        utf16
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        let off = offset.min(self.content.len());
        self.selected_range = off..off;
        self.selection_reversed = false;
        self.column = None;
        self.reveals_caret = true;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.extend_to(offset);
        self.column = None;
        self.reveals_caret = true;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn extend_to(&mut self, offset: usize) {
        let off = offset.min(self.content.len());
        if self.selection_reversed {
            self.selected_range.start = off;
        } else {
            self.selected_range.end = off;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
    }

    fn line_h(&self) -> Pixels {
        px(self.font_size * 1.45)
    }

    /// The rows on screen. Those of a placeholder are nothing to move in.
    fn rows(&self) -> &[InputRow] {
        if self.content.is_empty() { &[] } else { &self.laid_out.rows }
    }

    /// Lays out what it shows, for this much room.
    fn lay_out(&mut self, font: Font, wrap: Option<Pixels>, window: &Window) {
        let (syntax, dark) = (self.syntax, self.dark);
        let (size, mut color) = (px(self.font_size), self.text_color);
        let mut marked = self.marked_range.clone();
        let text = if self.content.is_empty() {
            (color, marked) = (self.placeholder_color, None);
            Cow::Borrowed(&*self.placeholder)
        } else if self.secret {
            // As long in bytes as the text, so that the caret and clicks land where they should.
            Cow::Owned("*".repeat(self.content.len()))
        } else {
            Cow::Borrowed(&*self.content)
        };
        let look = Look { font, size, wrap, color, syntax, dark };
        let content = &self.content;
        let colors = || {
            let lang = syntax.filter(|_| !content.is_empty())?;
            Some(highlight_code_syntect_cached(content, lang, dark))
        };
        self.laid_out.lay_out(text, marked, look, colors, window);
    }

    /// Places what shows within `bounds`. Returns too whether a drag goes on scrolling it.
    fn place(&mut self, bounds: Bounds<Pixels>, window: &Window) -> (InputPrepaint, bool) {
        let (line_h, font) = (self.line_h(), self.font(window));
        let wrap = self.multiline.then_some(bounds.size.width - CARET_W);
        self.lay_out(font, wrap, window);
        let rows = &self.laid_out.rows;
        let widest = match wrap {
            Some(_) => px(0.0),
            None => rows.iter().fold(px(0.0), |widest, row| widest.max(row.line.width())) + CARET_W,
        };
        self.max_scroll = point(
            (widest - bounds.size.width).max(px(0.0)),
            (line_h * rows.len() as f32 - bounds.size.height).max(px(0.0)),
        );
        self.last_bounds = Some(bounds);
        let goes_on = self.scroll_drag(bounds);

        let (rows, cursor) = (&self.laid_out.rows, self.cursor_offset());
        let caret_row = row_of(rows, cursor);
        let caret_at = point(rows[caret_row].x_of(cursor), line_h * caret_row as f32);
        let shown_caret = Some((cursor, self.content.len()));
        let moved = self.shown_caret != shown_caret && self.drag.is_none();
        if std::mem::take(&mut self.reveals_caret) || moved {
            let reach = |scroll: Pixels, at: Pixels, len: Pixels, shown: Pixels| {
                scroll.min(at).max(at + len - shown)
            };
            self.scroll.x = reach(self.scroll.x, caret_at.x, CARET_W, bounds.size.width);
            self.scroll.y = reach(self.scroll.y, caret_at.y, line_h, bounds.size.height);
        }
        self.shown_caret = shown_caret;
        self.scroll = self.scroll.clamp(&Point::default(), &self.max_scroll);

        let origin = bounds.origin - self.scroll;
        let first = (self.scroll.y / line_h).floor() as usize;
        let last = ((self.scroll.y + bounds.size.height) / line_h).ceil() as usize;
        let selected = &self.selected_range;
        let (mut shown, mut selections) = (Vec::new(), Vec::new());
        for (ix, row) in rows.iter().enumerate().take(last).skip(first) {
            let at = origin + point(px(0.0), line_h * ix as f32);
            let (from, to) = (selected.start.max(row.start), selected.end.min(row.end()));
            // An empty line has only its end to select.
            let is_empty = row.start == row.end() && from == row.start && selected.end > row.start;
            if from < to || is_empty {
                let end = if is_empty { px(self.font_size * 0.4) } else { row.x_of(to) };
                let (from, to) = (point(row.x_of(from), px(0.0)), point(end, line_h));
                selections.push(fill(Bounds::from_corners(at + from, at + to), self.selection_color));
            }
            shown.push((at, row.line.clone()));
        }
        let caret = selected.is_empty().then(|| {
            let at = origin + caret_at + point(px(0.0), px(1.0));
            fill(Bounds::new(at, size(CARET_W, line_h - px(2.0))), self.caret_color)
        });
        (InputPrepaint { rows: shown, selections, caret, line_h }, goes_on)
    }

    /// The row at a point, and how far right in it that is.
    fn row_at(&self, pos: Point<Pixels>) -> Option<(&InputRow, Pixels)> {
        let at = pos - self.last_bounds?.origin + self.scroll;
        let row = (at.y.max(px(0.0)) / self.line_h()).floor() as usize;
        let rows = self.rows();
        Some((rows.get(row).or(rows.last())?, at.x.max(px(0.0))))
    }

    fn index_for_mouse_position(&self, pos: Point<Pixels>) -> usize {
        let at = self.row_at(pos).map_or(0, |(row, x)| row.offset_at(x));
        clamp_char_boundary(&self.content, at)
    }

    /// Selects to where the mouse is, or to the edge it is past. Returns whether that is elsewhere.
    fn drag_on(&mut self) -> bool {
        let (Some(drag), Some(bounds)) = (&self.drag, self.last_bounds) else { return false };
        let last = bounds.bottom_right() - point(px(0.0), px(1.0));
        let Some((row, x)) = self.row_at(drag.at.clamp(&bounds.origin, &last)) else { return false };
        let before = (self.selected_range.clone(), self.selection_reversed);
        if drag.by == By::Character {
            // All of a row, also where it wraps.
            self.extend_to(clamp_char_boundary(&self.content, row.edge_at(x)));
        } else {
            let (to, from) = (self.around(row.char_at(x), drag.by), drag.from.clone());
            self.selection_reversed = to.start < from.start;
            self.selected_range = from.start.min(to.start)..from.end.max(to.end).min(self.content.len());
        }
        before != (self.selected_range.clone(), self.selection_reversed)
    }

    /// The word or the line at an offset, with what ends the line.
    fn around(&self, offset: usize, by: By) -> Range<usize> {
        match by {
            By::Character => offset..offset,
            By::Word => word_range_at(&self.content, offset),
            By::Line => {
                let end = self.next_char_boundary(line_end_at(&self.content, offset));
                line_start_at(&self.content, offset)..end
            }
        }
    }

    /// Scrolls while the mouse is held past an edge. Returns whether it did, and has to go on.
    fn scroll_drag(&mut self, bounds: Bounds<Pixels>) -> bool {
        let Some(at) = self.drag.as_ref().map(|drag| drag.at) else { return false };
        let step = point(
            edge_step(at.x, bounds.left()..bounds.right()),
            edge_step(at.y, bounds.top()..bounds.bottom()),
        );
        let scrolled = self.scroll_by(step);
        if scrolled {
            self.drag_on();
        }
        scrolled
    }

    /// Returns whether there was any further to go.
    fn scroll_by(&mut self, step: Point<Pixels>) -> bool {
        let to = (self.scroll + step).clamp(&Point::default(), &self.max_scroll);
        std::mem::replace(&mut self.scroll, to) != to
    }

    fn end_drag(&mut self, window: &Window) {
        if self.drag.take().is_some() {
            window.notify_text_selection_changed(&self.focus_handle);
        }
    }

    fn push_undo_snapshot(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO_HISTORY {
            self.undo_stack.remove(0);
        }
        self.undo_stack
            .push((self.content.clone(), self.selected_range.clone()));
        self.redo_stack.clear();
    }

    fn replace_range_utf8(
        &mut self,
        range: Range<usize>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.push_undo_snapshot();
        let start = clamp_char_boundary(&self.content, range.start);
        let end = clamp_char_boundary(&self.content, range.end).max(start);
        self.content.replace_range(start..end, new_text);
        let caret = start + new_text.len();
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(InputEvent::Changed(self.content.clone()));
        cx.notify();
    }

    fn on_backspace(&mut self, _: &InputBackspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.content.is_empty() {
            return cx.emit(InputEvent::NothingToDelete);
        }
        if self.selected_range.is_empty() {
            let cur = self.cursor_offset();
            if cur > 0 {
                let prev = self.prev_char_boundary(cur);
                self.replace_range_utf8(prev..cur, "", window, cx);
            }
        } else {
            self.replace_range_utf8(self.selected_range.clone(), "", window, cx);
        }
    }

    fn on_delete(&mut self, _: &InputDelete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let cur = self.cursor_offset();
            if cur < self.content.len() {
                let next = self.next_char_boundary(cur);
                self.replace_range_utf8(cur..next, "", window, cx);
            }
        } else {
            self.replace_range_utf8(self.selected_range.clone(), "", window, cx);
        }
    }

    fn on_left(&mut self, _: &InputLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.prev_char_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx);
        }
    }

    fn on_right(&mut self, _: &InputRight, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_char_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx);
        }
    }

    fn font(&self, window: &Window) -> Font {
        let mut style = window.text_style();
        if self.monospace {
            style.font_family = self.mono.into();
        }
        style.font()
    }

    /// Up and down recall earlier entries where there is no row to go to.
    fn recalls(&self) -> bool {
        self.content.starts_with('/') || !self.content.contains('\n')
    }

    /// Where the caret gets to a row up or down, if there is one, and the column it keeps to.
    fn a_row_on(&self, down: bool) -> Option<(usize, Pixels)> {
        let (rows, cursor) = (self.rows(), self.cursor_offset());
        let row = row_of(rows, cursor);
        let to = rows.get(if down { row + 1 } else { row.checked_sub(1)? })?;
        let kept = self.column.filter(|(at, _)| *at == cursor).map(|(_, x)| x);
        let x = kept.unwrap_or_else(|| rows[row].x_of(cursor));
        Some((clamp_char_boundary(&self.content, to.offset_at(x)), x))
    }

    fn on_up(&mut self, _: &InputUp, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((to, x)) = self.a_row_on(false) {
            self.move_to(to, window, cx);
            self.column = Some((to, x));
        } else if self.recalls() {
            cx.emit(InputEvent::HistoryPrev);
        } else if self.selected_range == (0..0) {
            cx.emit(InputEvent::UpFromStart);
        } else {
            self.move_to(0, window, cx);
        }
    }

    fn on_down(&mut self, _: &InputDown, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((to, x)) = self.a_row_on(true) {
            self.move_to(to, window, cx);
            self.column = Some((to, x));
        } else if self.recalls() {
            cx.emit(InputEvent::HistoryNext);
        } else {
            self.move_to(self.content.len(), window, cx);
        }
    }

    fn on_select_left(&mut self, _: &InputSelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.prev_char_boundary(self.cursor_offset());
        self.select_to(p, window, cx);
    }

    fn on_select_right(
        &mut self,
        _: &InputSelectRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let n = self.next_char_boundary(self.cursor_offset());
        self.select_to(n, window, cx);
    }

    fn on_select_up(&mut self, _: &InputSelectUp, window: &mut Window, cx: &mut Context<Self>) {
        let to = self.a_row_on(false);
        self.select_to(to.map_or(0, |(to, _)| to), window, cx);
        self.column = to;
    }

    fn on_select_down(&mut self, _: &InputSelectDown, window: &mut Window, cx: &mut Context<Self>) {
        let to = self.a_row_on(true);
        self.select_to(to.map_or(self.content.len(), |(to, _)| to), window, cx);
        self.column = to;
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        cx.notify();
    }

    fn on_select_all(&mut self, _: &InputSelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn on_home(&mut self, _: &InputHome, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
    }

    fn on_end(&mut self, _: &InputEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), window, cx);
    }

    fn on_word_left(&mut self, _: &InputWordLeft, window: &mut Window, cx: &mut Context<Self>) {
        let cur = if self.selected_range.is_empty() {
            self.cursor_offset()
        } else {
            self.selected_range.start
        };
        let target = prev_word_boundary(&self.content, cur);
        self.move_to(target, window, cx);
    }

    fn on_word_right(&mut self, _: &InputWordRight, window: &mut Window, cx: &mut Context<Self>) {
        let cur = if self.selected_range.is_empty() {
            self.cursor_offset()
        } else {
            self.selected_range.end
        };
        let target = next_word_boundary(&self.content, cur);
        self.move_to(target, window, cx);
    }

    fn on_select_word_left(
        &mut self,
        _: &InputSelectWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = prev_word_boundary(&self.content, self.cursor_offset());
        self.select_to(target, window, cx);
    }

    fn on_select_word_right(
        &mut self,
        _: &InputSelectWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = next_word_boundary(&self.content, self.cursor_offset());
        self.select_to(target, window, cx);
    }

    fn on_delete_word_left(
        &mut self,
        _: &InputDeleteWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.selected_range.is_empty() {
            self.replace_range_utf8(self.selected_range.clone(), "", window, cx);
        } else {
            let cur = self.cursor_offset();
            let prev = prev_word_boundary(&self.content, cur);
            if prev < cur {
                self.replace_range_utf8(prev..cur, "", window, cx);
            }
        }
    }

    fn on_delete_word_right(
        &mut self,
        _: &InputDeleteWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.selected_range.is_empty() {
            self.replace_range_utf8(self.selected_range.clone(), "", window, cx);
        } else {
            let cur = self.cursor_offset();
            let next = next_word_boundary(&self.content, cur);
            if next > cur {
                self.replace_range_utf8(cur..next, "", window, cx);
            }
        }
    }

    fn on_line_start(&mut self, _: &InputLineStart, window: &mut Window, cx: &mut Context<Self>) {
        let target = line_start_at(&self.content, self.cursor_offset());
        self.move_to(target, window, cx);
    }

    fn on_line_end(&mut self, _: &InputLineEnd, window: &mut Window, cx: &mut Context<Self>) {
        let target = line_end_at(&self.content, self.cursor_offset());
        self.move_to(target, window, cx);
    }

    fn on_select_line_start(
        &mut self,
        _: &InputSelectLineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = line_start_at(&self.content, self.cursor_offset());
        self.select_to(target, window, cx);
    }

    fn on_select_line_end(
        &mut self,
        _: &InputSelectLineEnd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = line_end_at(&self.content, self.cursor_offset());
        self.select_to(target, window, cx);
    }

    fn on_delete_line_start(
        &mut self,
        _: &InputDeleteLineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.selected_range.is_empty() {
            self.replace_range_utf8(self.selected_range.clone(), "", window, cx);
        } else {
            let cur = self.cursor_offset();
            let mut start = line_start_at(&self.content, cur);
            if start == cur {
                // Nothing of the line is left, so it goes on with the one above.
                start = self.prev_char_boundary(cur);
            }
            if start < cur {
                self.replace_range_utf8(start..cur, "", window, cx);
            }
        }
    }

    fn on_delete_line_end(
        &mut self,
        _: &InputDeleteLineEnd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.selected_range.is_empty() {
            self.replace_range_utf8(self.selected_range.clone(), "", window, cx);
        } else {
            let cur = self.cursor_offset();
            let mut end = line_end_at(&self.content, cur);
            if end == cur {
                end = self.next_char_boundary(cur);
            }
            if end > cur {
                self.replace_range_utf8(cur..end, "", window, cx);
            }
        }
    }

    fn on_doc_start(&mut self, _: &InputDocStart, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
    }

    fn on_doc_end(&mut self, _: &InputDocEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), window, cx);
    }

    fn on_select_doc_start(
        &mut self,
        _: &InputSelectDocStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(0, window, cx);
    }

    fn on_select_doc_end(
        &mut self,
        _: &InputSelectDocEnd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(self.content.len(), window, cx);
    }

    fn on_undo(&mut self, _: &InputUndo, window: &mut Window, cx: &mut Context<Self>) {
        let Some((prev_content, prev_sel)) = self.undo_stack.pop() else {
            return cx.emit(InputEvent::NothingToUndo);
        };
        if self.redo_stack.len() >= MAX_UNDO_HISTORY {
            self.redo_stack.remove(0);
        }
        self.redo_stack
            .push((self.content.clone(), self.selected_range.clone()));
        self.content = prev_content;
        let len = self.content.len();
        let start = clamp_char_boundary(&self.content, prev_sel.start.min(len));
        let end = clamp_char_boundary(&self.content, prev_sel.end.min(len)).max(start);
        self.selected_range = start..end;
        self.selection_reversed = false;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(InputEvent::Changed(self.content.clone()));
        cx.notify();
    }

    fn on_redo(&mut self, _: &InputRedo, window: &mut Window, cx: &mut Context<Self>) {
        let Some((next_content, next_sel)) = self.redo_stack.pop() else {
            return;
        };
        if self.undo_stack.len() >= MAX_UNDO_HISTORY {
            self.undo_stack.remove(0);
        }
        self.undo_stack
            .push((self.content.clone(), self.selected_range.clone()));
        self.content = next_content;
        let len = self.content.len();
        let start = clamp_char_boundary(&self.content, next_sel.start.min(len));
        let end = clamp_char_boundary(&self.content, next_sel.end.min(len)).max(start);
        self.selected_range = start..end;
        self.selection_reversed = false;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(InputEvent::Changed(self.content.clone()));
        cx.notify();
    }

    fn can_copy(&self) -> bool {
        !self.selected_range.is_empty() && !self.secret
    }

    fn copy(&self, cx: &App) -> Option<Copied> {
        self.can_copy().then(|| write_text(&self.content[self.selected_range.clone()], cx))
    }

    /// Takes nothing away that the clipboard didn't take.
    fn cut(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Copied> {
        let copied = self.copy(cx);
        if copied == Some(Copied::Yes) {
            self.replace_range_utf8(self.selected_range.clone(), "", window, cx);
        }
        copied
    }

    fn on_copy(&mut self, _: &InputCopy, _window: &mut Window, cx: &mut Context<Self>) {
        self.copy(cx);
    }

    fn on_cut(&mut self, _: &InputCut, window: &mut Window, cx: &mut Context<Self>) {
        self.cut(window, cx);
    }

    fn on_paste(&mut self, _: &InputPaste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(item) = cx.read_from_clipboard() {
            self.paste(&item, window, cx);
        }
    }

    pub fn paste(&mut self, item: &ClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
        if self.takes_files && let Some(notes) = copied(item) {
            cx.emit(InputEvent::PastedFiles(vec![notes.picture]));
            return self.replace_range_utf8(self.selected_range.clone(), &notes.text, window, cx);
        }
        for entry in item.entries() {
            if let ClipboardEntry::Image(img) = entry {
                cx.emit(InputEvent::PastedImage {
                    format: img.format.extension().to_string(),
                    bytes: img.bytes.clone(),
                });
                return;
            }
        }
        for entry in item.entries() {
            if let ClipboardEntry::ExternalPaths(ep) = entry {
                let paths = ep.paths().to_vec();
                if !paths.is_empty() {
                    cx.emit(InputEvent::PastedFiles(paths));
                    return;
                }
            }
        }
        if let Some(text) = item.text() {
            let clean = if self.multiline {
                text.replace("\r\n", "\n")
            } else {
                text.replace(['\r', '\n'], " ")
            };
            self.replace_range_utf8(self.selected_range.clone(), &clean, window, cx);
        }
    }

    fn on_submit(&mut self, _: &InputSubmit, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() {
            return;
        }
        if self.submit_on_enter {
            cx.emit(InputEvent::Submitted(self.content.clone()));
        } else if self.multiline {
            self.replace_range_utf8(self.selected_range.clone(), "\n", window, cx);
        }
    }

    fn on_submit_all(&mut self, _: &InputSubmitAll, _: &mut Window, cx: &mut Context<Self>) {
        if !self.submit_on_cmd_enter {
            cx.propagate();
        } else if self.marked_range.is_none() {
            cx.emit(InputEvent::Submitted(self.content.clone()));
        }
    }

    fn on_newline(&mut self, _: &InputNewline, window: &mut Window, cx: &mut Context<Self>) {
        if self.multiline {
            self.replace_range_utf8(self.selected_range.clone(), "\n", window, cx);
        } else {
            cx.emit(InputEvent::Submitted(self.content.clone()));
        }
    }

    fn on_tab(&mut self, _: &InputTab, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(InputEvent::TabComplete);
    }

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        let by = match ev.click_count {
            0 | 1 => By::Character,
            2 => By::Word,
            _ => By::Line,
        };
        let from = match by {
            By::Character => {
                let idx = self.index_for_mouse_position(ev.position);
                if ev.modifiers.shift {
                    self.select_to(idx, window, cx);
                } else {
                    self.move_to(idx, window, cx);
                }
                self.selected_range.clone()
            }
            By::Word | By::Line => {
                let at = self.row_at(ev.position).map_or(0, |(row, x)| row.char_at(x));
                self.selected_range = self.around(at, by);
                self.selection_reversed = false;
                window.notify_text_selection_changed(&self.focus_handle);
                cx.notify();
                self.selected_range.clone()
            }
        };
        let ends = cx.on_focus_out(&self.focus_handle, window, |input, _, window, _| {
            input.end_drag(window);
        });
        self.drag = Some(Drag { at: ev.position, by, from, _ends: ends });
    }

    fn on_right_press(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.focus(&self.focus_handle, cx);
        let mut edits = vec![(Edit::Paste, true), (Edit::SelectAll, true)];
        if self.can_copy() {
            edits.splice(0..0, [(Edit::Copy, true), (Edit::Cut, true)]);
        }
        let input = cx.entity();
        let run = move |edit, window: &mut Window, cx: &mut App| {
            input.update(cx, |input, cx| input.edit(edit, window, cx))
        };
        TextMenu::open(ev.position, edits, run, window, cx);
    }

    /// What the keys for it do.
    fn edit(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Self>) -> Option<Copied> {
        match edit {
            Edit::Copy => return self.copy(cx),
            Edit::Cut => return self.cut(window, cx),
            Edit::Paste => self.on_paste(&InputPaste, window, cx),
            Edit::SelectAll => self.on_select_all(&InputSelectAll, window, cx),
            Edit::Note | Edit::Quote | Edit::QuoteScreen | Edit::SideChat => {}
        }
        None
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, window: &mut Window, _cx: &mut Context<Self>) {
        self.end_drag(window);
    }

    /// The mouse moved during a drag, wherever it is.
    fn on_drag(&mut self, ev: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        // It was let go where the window didn't hear of it.
        if ev.pressed_button != Some(MouseButton::Left) {
            return self.end_drag(window);
        }
        let Some(drag) = &mut self.drag else { return };
        drag.at = ev.position;
        if self.drag_on() {
            window.notify_text_selection_changed(&self.focus_handle);
        } else if self.last_bounds.is_some_and(|bounds| bounds.contains(&ev.position)) {
            return;
        }
        cx.notify();
    }

    fn on_scroll(&mut self, ev: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let turned = ev.delta.pixel_delta(self.line_h());
        let sideways = self.max_scroll.x > px(0.5) && turned.x != px(0.0);
        if self.max_scroll.y > px(0.5) || sideways {
            self.scroll_by(-turned);
            if self.drag_on() {
                window.notify_text_selection_changed(&self.focus_handle);
            }
            cx.stop_propagation();
            cx.notify();
        }
    }
}

impl EntityInputHandler for KarasTextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        let text = if self.multiline {
            new_text.to_string()
        } else {
            new_text.replace(['\r', '\n'], "")
        };
        self.replace_range_utf8(range, &text, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        let start = range.start.min(self.content.len());
        let end = range.end.min(self.content.len()).max(start);
        self.content.replace_range(start..end, new_text);
        if !new_text.is_empty() {
            self.marked_range = Some(start..start + new_text.len());
        } else {
            self.marked_range = None;
        }
        let ins_utf16 = self.offset_to_utf16(start);
        let len_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|sel| {
                self.range_from_utf16(
                    &(ins_utf16 + sel.start.min(len_utf16)..ins_utf16 + sel.end.min(len_utf16)),
                )
            })
            .unwrap_or(start + new_text.len()..start + new_text.len());
        self.selection_reversed = false;
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(InputEvent::Changed(self.content.clone()));
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        let lh = self.line_h();
        let rows = self.rows();
        let row_ix = row_of(rows, range.start);
        let Some(row) = rows.get(row_ix) else {
            return Some(Bounds::new(bounds.origin, size(px(2.0), lh)));
        };
        let origin = bounds.origin - self.scroll + point(px(0.0), lh * row_ix as f32);
        Some(Bounds::from_corners(
            origin + point(row.x_of(range.start), px(0.0)),
            origin + point(row.x_of(range.end), lh),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        pos: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let utf8 = self.index_for_mouse_position(pos);
        Some(self.offset_to_utf16(utf8))
    }
}

struct InputTextElement {
    input: Entity<KarasTextInput>,
}

struct InputPrepaint {
    /// Those on screen, and where.
    rows: Vec<(Point<Pixels>, Rc<ShapedLine>)>,
    selections: Vec<PaintQuad>,
    caret: Option<PaintQuad>,
    line_h: Pixels,
}

impl gpui::Element for InputTextElement {
    type RequestLayoutState = ();
    type PrepaintState = InputPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let input = self.input.read(cx);
        let line_h = input.line_h();
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        if !input.multiline {
            style.size.height = line_h.into();
            return (window.request_layout(style, [], cx), ());
        }
        let (font, most) = (input.font(window), input.max_visible_lines);
        let input = self.input.clone();
        let id = window.request_measured_layout(style, move |known, available, window, cx| {
            let width = known.width.or(match available.width {
                AvailableSpace::Definite(width) => Some(width),
                _ => None,
            });
            let rows = input.update(cx, |input, _| {
                // Only asked for how wide it would like to be, which is as wide as there is room.
                let Some(width) = width else { return input.content.split('\n').count() };
                input.lay_out(font.clone(), Some(width - CARET_W), window);
                input.laid_out.rows.len()
            });
            size(width.unwrap_or_default(), line_h * rows.min(most) as f32)
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _req: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let (prepaint, goes_on) = self.input.update(cx, |input, _| input.place(bounds, window));
        if goes_on {
            window.request_animation_frame();
        }
        prepaint
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _req: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for q in prepaint.selections.drain(..) {
                window.paint_quad(q);
            }
            for (at, line) in &prepaint.rows {
                let _ = line.paint(*at, prepaint.line_h, gpui::TextAlign::Left, None, window, cx);
            }
            if focus_handle.is_focused(window)
                && let Some(caret) = prepaint.caret.take()
            {
                window.paint_quad(caret);
            }
        });
        // The mouse is followed beyond the input as well, and even beyond the window.
        let input = self.input.clone();
        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && input.read(cx).drag.is_some() {
                input.update(cx, |input, cx| input.on_drag(ev, window, cx));
            }
        });
        let input = self.input.clone();
        window.on_mouse_event(move |ev: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && input.read(cx).drag.is_some() {
                input.update(cx, |input, cx| input.on_scroll(ev, window, cx));
            }
        });
    }
}

impl Render for KarasTextInput {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .key_context("KarasInput")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::on_backspace))
            .on_action(cx.listener(Self::on_delete))
            .on_action(cx.listener(Self::on_left))
            .on_action(cx.listener(Self::on_right))
            .on_action(cx.listener(Self::on_up))
            .on_action(cx.listener(Self::on_down))
            .on_action(cx.listener(Self::on_select_left))
            .on_action(cx.listener(Self::on_select_right))
            .on_action(cx.listener(Self::on_select_up))
            .on_action(cx.listener(Self::on_select_down))
            .on_action(cx.listener(Self::on_select_all))
            .on_action(cx.listener(Self::on_home))
            .on_action(cx.listener(Self::on_end))
            .on_action(cx.listener(Self::on_word_left))
            .on_action(cx.listener(Self::on_word_right))
            .on_action(cx.listener(Self::on_select_word_left))
            .on_action(cx.listener(Self::on_select_word_right))
            .on_action(cx.listener(Self::on_delete_word_left))
            .on_action(cx.listener(Self::on_delete_word_right))
            .on_action(cx.listener(Self::on_line_start))
            .on_action(cx.listener(Self::on_line_end))
            .on_action(cx.listener(Self::on_select_line_start))
            .on_action(cx.listener(Self::on_select_line_end))
            .on_action(cx.listener(Self::on_delete_line_start))
            .on_action(cx.listener(Self::on_delete_line_end))
            .on_action(cx.listener(Self::on_doc_start))
            .on_action(cx.listener(Self::on_doc_end))
            .on_action(cx.listener(Self::on_select_doc_start))
            .on_action(cx.listener(Self::on_select_doc_end))
            .on_action(cx.listener(Self::on_undo))
            .on_action(cx.listener(Self::on_redo))
            .on_action(cx.listener(Self::on_copy))
            .on_action(cx.listener(Self::on_cut))
            .on_action(cx.listener(Self::on_paste))
            .on_action(cx.listener(Self::on_submit))
            .on_action(cx.listener(Self::on_submit_all))
            .on_action(cx.listener(Self::on_newline))
            .on_action(cx.listener(Self::on_tab))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_press))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_scroll(cx.listener(Self::on_scroll))
            .child(InputTextElement {
                input: cx.entity().clone(),
            })
    }
}

/// Renders a Lucide SVG icon tinted to `color`.
pub fn svg_icon(path: &'static str, size_px: f32, color: Hsla) -> impl IntoElement {
    svg()
        .path(path)
        .size(px(size_px))
        .text_color(color)
        .flex_shrink_0()
}

/// Renders a coding agent mark (full-color gradient π for active OMP via `img()`, synchronous GPU
/// vector brand tint for Claude/Amp and monochrome marks via `svg()`).
pub fn agent_mark(agent: &str, size_px: f32, active: bool, muted_color: Hsla) -> gpui::AnyElement {
    if agent == "claude" {
        let col: Hsla = if active {
            gpui::rgb(0xD97757).into()
        } else {
            muted_color
        };
        return svg()
            .path("icons/agent-claude.svg")
            .size(px(size_px))
            .text_color(col)
            .flex_shrink_0()
            .into_any_element();
    }
    if agent == "amp" {
        let col: Hsla = if active {
            gpui::rgb(0xF34E3F).into()
        } else {
            muted_color
        };
        return svg()
            .path("icons/agent-amp.svg")
            .size(px(size_px))
            .text_color(col)
            .flex_shrink_0()
            .into_any_element();
    }
    let (path, tinted) = agent_icon_asset(agent, active);
    if tinted {
        svg()
            .path(path)
            .size(px(size_px))
            .text_color(muted_color)
            .flex_shrink_0()
            .into_any_element()
    } else {
        gpui::img(path)
            .size(px(size_px))
            .flex_shrink_0()
            .into_any_element()
    }
}
/// Small keyboard shortcut badge like `⌘/` or `⇧⌘,`.
#[allow(dead_code)]
pub fn kbd_badge(label: impl Into<SharedString>, th: &KarasTheme) -> impl IntoElement {
    div()
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(5.0))
        .bg(with_alpha(th.muted, 0.8))
        .border_1()
        .border_color(with_alpha(th.border, 0.8))
        .text_size(px(11.0))
        .text_color(th.muted_fg)
        .font_family(th.fonts.mono)
        .child(label.into())
}

/// Makes `el` look like what floats over the window: menus, and with a larger radius dialogs.
pub fn floating<E: Styled>(el: E, radius: f32, th: KarasTheme) -> E {
    let shade = |y: f32, blur: f32, alpha: f32| {
        gpui::BoxShadow::new(px(0.0), px(y), gpui::hsla(0.0, 0.0, 0.0, alpha)).blur_radius(px(blur))
    };
    let (far, near) = if th.dark { (0.46, 0.30) } else { (0.16, 0.08) };
    el.rounded(px(radius))
        .bg(th.popover)
        .border_1()
        .border_color(th.border)
        .shadow(vec![shade(18.0, 48.0, far), shade(2.0, 6.0, near)])
}

/// The card of a menu that a right click opens. Nothing below it hears of the mouse.
pub fn context_menu(
    id: impl Into<gpui::ElementId>,
    width: f32,
    th: KarasTheme,
) -> gpui::Stateful<Div> {
    floating(div().key(id), 12.0, th)
        .occlude()
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .w(px(width))
        .p(px(5.0))
        .flex()
        .flex_col()
        .gap(px(1.0))
        .on_click(|_, _, cx| cx.stop_propagation())
}

/// A row of a [`context_menu`].
pub fn popover_menu_row(
    id: impl Into<ElementId>,
    icon: &'static str,
    label: impl Into<SharedString>,
    checked: bool,
    th: KarasTheme,
) -> gpui::Stateful<Div> {
    menu_row(id, false, th)
        .child(svg_icon(icon, 14.0, th.muted_fg))
        .child(div().flex_1().min_w_0().truncate().child(label.into()))
        .when(checked, |d| d.child(svg_icon("icons/check.svg", 12.5, th.primary)))
}

/// A row of a menu. The one that is `picked` is what is set now, or what Enter takes.
pub fn menu_row(id: impl Into<gpui::ElementId>, picked: bool, th: KarasTheme) -> gpui::Stateful<Div> {
    bare_menu_row(id, th)
        .when(picked, |d| d.bg(th.selected))
        .when(!picked, |d| d.hover(move |s| s.bg(th.hover)))
}

/// A row for what can't be taken back. It comes last.
pub fn danger_menu_row(id: impl Into<gpui::ElementId>, th: KarasTheme) -> gpui::Stateful<Div> {
    bare_menu_row(id, th)
        .text_color(th.danger)
        .hover(move |s| s.bg(with_alpha(th.danger, 0.14)))
}

fn bare_menu_row(id: impl Into<gpui::ElementId>, th: KarasTheme) -> gpui::Stateful<Div> {
    div()
        .key(id)
        .min_h(px(30.0))
        .px(px(9.0))
        .rounded(px(7.0))
        .flex()
        .items_center()
        .gap(px(9.0))
        .cursor(CursorStyle::PointingHand)
        .text_size(px(13.0))
        .text_color(th.fg)
        .active(|s| s.opacity(0.72))
}

pub fn menu_sep(th: KarasTheme) -> Div {
    div().h(px(1.0)).my(px(4.0)).mx(px(9.0)).bg(with_alpha(th.divider, 0.65))
}

/// Small circular status indicator dot.
pub fn status_dot(color: Hsla, size_px: f32) -> impl IntoElement {
    div()
        .size(px(size_px))
        .rounded_full()
        .bg(color)
        .flex_shrink_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_boundaries_handle_ascii_identifiers_punctuation_and_whitespace() {
        let s = "foo_bar::baz  qux";
        assert_eq!(next_word_boundary(s, 0), 7); // "foo_bar"
        assert_eq!(next_word_boundary(s, 7), 9); // "::"
        assert_eq!(next_word_boundary(s, 9), 12); // "baz"
        assert_eq!(next_word_boundary(s, 12), 17); // skips spaces + "qux"
        assert_eq!(next_word_boundary(s, 17), 17);

        assert_eq!(prev_word_boundary(s, 17), 14); // "qux"
        assert_eq!(prev_word_boundary(s, 14), 9); // skips spaces + "baz"
        assert_eq!(prev_word_boundary(s, 9), 7); // "::"
        assert_eq!(prev_word_boundary(s, 7), 0); // "foo_bar"
        assert_eq!(prev_word_boundary(s, 0), 0);

        assert_eq!(prev_word_boundary("   ", 3), 0);
        assert_eq!(next_word_boundary("   ", 0), 3);
        assert_eq!(prev_word_boundary("", 0), 0);
        assert_eq!(next_word_boundary("", 0), 0);
    }

    #[test]
    fn word_boundaries_handle_cjk_and_mixed_utf8_safely() {
        let s = "hello 世界!テスト";
        let cjk_start = "hello ".len(); // 6
        let bang = "hello 世界".len(); // 12
        let kata_start = "hello 世界!".len(); // 13
        let end = s.len();

        assert_eq!(next_word_boundary(s, 0), 5); // "hello"
        assert_eq!(next_word_boundary(s, 5), bang); // " 世界"
        assert_eq!(next_word_boundary(s, bang), kata_start); // "!"
        assert_eq!(next_word_boundary(s, kata_start), end); // "テスト"

        assert_eq!(prev_word_boundary(s, end), kata_start);
        assert_eq!(prev_word_boundary(s, kata_start), bang);
        assert_eq!(prev_word_boundary(s, bang), cjk_start);
        assert_eq!(prev_word_boundary(s, cjk_start), 0);

        // Mid-character byte offset must clamp safely without panicking
        assert_eq!(prev_word_boundary(s, cjk_start + 1), 0);
        assert_eq!(next_word_boundary(s, cjk_start + 1), bang);

        // Adjacent ASCII and CJK split cleanly
        let mixed = "foo世界bar";
        assert_eq!(next_word_boundary(mixed, 0), 3);
        assert_eq!(next_word_boundary(mixed, 3), 9);
        assert_eq!(next_word_boundary(mixed, 9), 12);
        assert_eq!(prev_word_boundary(mixed, 12), 9);
        assert_eq!(prev_word_boundary(mixed, 9), 3);
        assert_eq!(prev_word_boundary(mixed, 3), 0);
    }

    #[test]
    fn word_range_at_selects_identifiers_punctuation_whitespace_and_cjk() {
        let s = "foo_bar(baz) 世界\nnext";
        assert_eq!(&s[word_range_at(s, 0)], "foo_bar");
        assert_eq!(&s[word_range_at(s, 4)], "foo_bar");
        assert_eq!(&s[word_range_at(s, 7)], "(");
        assert_eq!(&s[word_range_at(s, 9)], "baz");
        assert_eq!(&s[word_range_at(s, 12)], " ");
        let cjk_pos = "foo_bar(baz) ".len();
        assert_eq!(&s[word_range_at(s, cjk_pos)], "世界");
        assert_eq!(&s[word_range_at(s, cjk_pos + 3)], "世界");
        // Clicking right at the newline selects the word preceding it on that line
        let nl_pos = "foo_bar(baz) 世界".len();
        assert_eq!(&s[word_range_at(s, nl_pos)], "世界");
        // End of string selects last word
        assert_eq!(&s[word_range_at(s, s.len())], "next");
        assert_eq!(word_range_at("", 0), 0..0);
    }

    /// Keeps the lines around a change, and lays out the others anew.
    #[test]
    fn a_change_leaves_only_lines_as_they_were_that_it_did_not_touch() {
        let mut seed = 7u32;
        let mut below = |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as usize % n
        };
        let parts = ["a", "b", "\n", "\n", "\r\n", "行", "aa\na"];
        let (mut old, mut old_marked) = (String::new(), None::<Range<usize>>);
        for _ in 0..5000 {
            let at = |s: &str, n: usize| clamp_char_boundary(s, n);
            let mut new = old.clone();
            let from = at(&old, below(old.len() + 1));
            let to = at(&old, (from + below(6)).min(old.len()));
            new.replace_range(from..to, &(0..below(4)).map(|_| parts[below(7)]).collect::<String>());
            if new.len() > 60 {
                new.truncate(at(&new, 20));
            }
            let start = at(&new, below(new.len() + 1));
            let marked = (below(2) == 0).then(|| start..at(&new, (start + below(5)).min(new.len())));

            let (start, old_to, to) =
                changed_lines((&old, old_marked.as_ref()), (&new, marked.as_ref()));
            let what = format!("{old:?} {old_marked:?}, then {new:?} {marked:?}: {start} {old_to} {to}");
            assert!(old[..start] == new[..start] && old.get(old_to..) == new.get(to..), "{what}");
            for (text, to, marked) in [(&old, old_to, &old_marked), (&new, to, &marked)] {
                assert!(start == 0 || text.as_bytes()[start - 1] == b'\n', "{what}");
                assert!(to == text.len() + 1 || text.as_bytes()[to - 1] == b'\n', "{what}");
                assert!(start < to, "{what}");
                if let Some(marked) = marked {
                    assert!(start <= marked.start && marked.end < to, "{what}");
                }
            }
            (old, old_marked) = (new, marked);
        }
    }

    #[test]
    fn line_start_and_end_handle_single_and_multiline_utf8() {
        let s = "alpha\n你好 world\nomega";
        let line2_start = "alpha\n".len();
        let line2_mid = "alpha\n你".len();
        let line2_end = "alpha\n你好 world".len();
        let line3_start = line2_end + 1;

        assert_eq!(line_start_at(s, 0), 0);
        assert_eq!(line_start_at(s, 3), 0);
        assert_eq!(line_end_at(s, 0), 5);
        assert_eq!(line_end_at(s, 5), 5);

        assert_eq!(line_start_at(s, line2_start), line2_start);
        assert_eq!(line_start_at(s, line2_mid), line2_start);
        assert_eq!(line_end_at(s, line2_mid), line2_end);
        assert_eq!(line_start_at(s, line2_mid + 1), line2_start); // mid-char safe

        assert_eq!(line_start_at(s, line3_start), line3_start);
        assert_eq!(line_end_at(s, line3_start), s.len());
        assert_eq!(line_end_at(s, s.len()), s.len());
    }
}
