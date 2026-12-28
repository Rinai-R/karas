use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardEntry, ClipboardItem, Context, CursorStyle, ElementId,
    ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, Hsla, KeyBinding,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point,
    ShapedLine, SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window, actions, div,
    fill, point, prelude::*, px, relative, size, svg,
};

use crate::assets::agent_icon_asset;
use crate::theme::{KarasTheme, with_alpha};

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
        InputUndo,
        InputRedo,
        InputPaste,
        InputCut,
        InputCopy,
        InputSubmit,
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
        KeyBinding::new("cmd-z", InputUndo, Some("KarasInput")),
        KeyBinding::new("shift-cmd-z", InputRedo, Some("KarasInput")),
        KeyBinding::new("cmd-v", InputPaste, Some("KarasInput")),
        KeyBinding::new("cmd-c", InputCopy, Some("KarasInput")),
        KeyBinding::new("cmd-x", InputCut, Some("KarasInput")),
        KeyBinding::new("enter", InputSubmit, Some("KarasInput")),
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
        if c == '\n' {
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
        if c == '\n' || char_class(c) != cls {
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
    s[off..].find('\n').map(|i| off + i).unwrap_or(s.len())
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
    TabComplete,
}

/// Reusable GPUI native text input supporting single-line and multiline editing,
/// CJK IME composition, mouse selection, clipboard copy/cut/paste, and Enter submit.
pub struct KarasTextInput {
    pub focus_handle: FocusHandle,
    pub content: String,
    pub placeholder: SharedString,
    pub multiline: bool,
    pub monospace: bool,
    pub submit_on_enter: bool,
    pub max_visible_lines: Option<usize>,
    pub font_size: f32,
    pub text_color: Hsla,
    pub placeholder_color: Hsla,
    pub caret_color: Hsla,
    pub selection_color: Hsla,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_lines: Vec<(usize, ShapedLine)>,
    last_bounds: Option<Bounds<Pixels>>,
    is_selecting: bool,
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
            submit_on_enter,
            max_visible_lines: Some(10),
            font_size: 13.0,
            text_color: gpui::rgb(0xededf1).into(),
            placeholder_color: gpui::rgba(0x8b8b94cc).into(),
            caret_color: gpui::rgb(0x6aa6ff).into(),
            selection_color: gpui::rgba(0x6aa6ff44).into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_lines: Vec::new(),
            last_bounds: None,
            is_selecting: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn apply_theme(&mut self, th: &KarasTheme) {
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
        let len = self.content.len();
        self.selected_range = len..len;
        self.selection_reversed = false;
        self.marked_range = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.content.clear();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        cx.emit(InputEvent::Changed(String::new()));
        cx.notify();
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn prev_char_boundary(&self, offset: usize) -> usize {
        self.content[..offset.min(self.content.len())]
            .char_indices()
            .next_back()
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    fn next_char_boundary(&self, offset: usize) -> usize {
        let off = offset.min(self.content.len());
        self.content[off..]
            .chars()
            .next()
            .map(|c| off + c.len_utf8())
            .unwrap_or(self.content.len())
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
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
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
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn index_for_mouse_position(&self, pos: Point<Pixels>, line_h: Pixels) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let Some(bounds) = self.last_bounds else {
            return 0;
        };
        if self.last_lines.is_empty() {
            return 0;
        }
        let rel_y = (pos.y - bounds.top()).max(px(0.0));
        let row = ((rel_y / line_h).floor() as usize).min(self.last_lines.len() - 1);
        let (line_start, shaped) = &self.last_lines[row];
        let local_idx = shaped.closest_index_for_x((pos.x - bounds.left()).max(px(0.0)));
        (*line_start + local_idx).min(self.content.len())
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

    fn on_up(&mut self, _: &InputUp, window: &mut Window, cx: &mut Context<Self>) {
        let on_first_line = !self.content[..self.selected_range.start].contains('\n');
        if on_first_line && (self.content.starts_with('/') || !self.content.contains('\n')) {
            cx.emit(InputEvent::HistoryPrev);
            return;
        }
        if !self.multiline {
            self.move_to(0, window, cx);
            return;
        }
        let cur = self.cursor_offset();
        let before = &self.content[..cur];
        let Some(cur_nl) = before.rfind('\n') else {
            self.move_to(0, window, cx);
            return;
        };
        let col = before[cur_nl + 1..].chars().count();
        let prev_start = before[..cur_nl].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let prev_line = &self.content[prev_start..cur_nl];
        let target = prev_start
            + prev_line
                .char_indices()
                .nth(col)
                .map(|(i, _)| i)
                .unwrap_or(prev_line.len());
        self.move_to(target, window, cx);
    }

    fn on_down(&mut self, _: &InputDown, window: &mut Window, cx: &mut Context<Self>) {
        let on_last_line = !self.content[self.selected_range.end..].contains('\n');
        if on_last_line && (self.content.starts_with('/') || !self.content.contains('\n')) {
            cx.emit(InputEvent::HistoryNext);
            return;
        }
        if !self.multiline {
            self.move_to(self.content.len(), window, cx);
            return;
        }
        let cur = self.cursor_offset();
        let before = &self.content[..cur];
        let cur_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
        let col = self.content[cur_start..cur].chars().count();
        let Some(rel_nl) = self.content[cur..].find('\n') else {
            self.move_to(self.content.len(), window, cx);
            return;
        };
        let next_start = cur + rel_nl + 1;
        let next_end = self.content[next_start..]
            .find('\n')
            .map(|i| next_start + i)
            .unwrap_or(self.content.len());
        let next_line = &self.content[next_start..next_end];
        let target = next_start
            + next_line
                .char_indices()
                .nth(col)
                .map(|(i, _)| i)
                .unwrap_or(next_line.len());
        self.move_to(target, window, cx);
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
            let start = line_start_at(&self.content, cur);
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
            let end = line_end_at(&self.content, cur);
            if end > cur {
                self.replace_range_utf8(cur..end, "", window, cx);
            } else if cur < self.content.len() && self.content.as_bytes()[cur] == b'\n' {
                self.replace_range_utf8(cur..cur + 1, "", window, cx);
            }
        }
    }

    fn on_doc_start(&mut self, _: &InputDocStart, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
    }

    fn on_doc_end(&mut self, _: &InputDocEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), window, cx);
    }

    fn on_undo(&mut self, _: &InputUndo, window: &mut Window, cx: &mut Context<Self>) {
        let Some((prev_content, prev_sel)) = self.undo_stack.pop() else {
            return;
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

    fn on_copy(&mut self, _: &InputCopy, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn on_cut(&mut self, _: &InputCut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_range_utf8(self.selected_range.clone(), "", window, cx);
        }
    }

    fn on_paste(&mut self, _: &InputPaste, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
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
        let lh = px(self.font_size * 1.45);
        let idx = self.index_for_mouse_position(ev.position, lh);
        if ev.click_count >= 3 {
            self.is_selecting = false;
            let start = line_start_at(&self.content, idx);
            let mut end = line_end_at(&self.content, idx);
            if end < self.content.len() && self.content.as_bytes()[end] == b'\n' {
                end += 1;
            }
            self.selected_range = start..end;
            self.selection_reversed = false;
            window.notify_text_selection_changed(&self.focus_handle);
            cx.notify();
        } else if ev.click_count == 2 {
            self.is_selecting = false;
            self.selected_range = word_range_at(&self.content, idx);
            self.selection_reversed = false;
            window.notify_text_selection_changed(&self.focus_handle);
            cx.notify();
        } else {
            self.is_selecting = true;
            if ev.modifiers.shift {
                self.select_to(idx, window, cx);
            } else {
                self.move_to(idx, window, cx);
            }
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _cx: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            let lh = px(self.font_size * 1.45);
            let idx = self.index_for_mouse_position(ev.position, lh);
            self.select_to(idx, window, cx);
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
        let lh = px(self.font_size * 1.45);
        for (row_idx, (line_start, shaped)) in self.last_lines.iter().enumerate() {
            let line_end = line_start + shaped.text.len();
            if range.start >= *line_start && range.start <= line_end {
                let y0 = bounds.top() + lh * (row_idx as f32);
                let x0 = bounds.left() + shaped.x_for_index(range.start - line_start);
                let x1 = bounds.left()
                    + shaped.x_for_index(range.end.min(line_end).saturating_sub(*line_start));
                return Some(Bounds::from_corners(point(x0, y0), point(x1, y0 + lh)));
            }
        }
        Some(Bounds::new(bounds.origin, size(px(2.0), lh)))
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
        let lh = px(self.font_size * 1.45);
        let utf8 = self.index_for_mouse_position(pos, lh);
        Some(self.offset_to_utf16(utf8))
    }
}

struct InputTextElement {
    input: Entity<KarasTextInput>,
}

struct InputPrepaint {
    lines: Vec<(usize, ShapedLine)>,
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
        let line_count = if input.multiline {
            let raw = input.content.split('\n').count().max(1);
            match input.max_visible_lines {
                Some(cap) => raw.min(cap),
                None => raw,
            }
        } else {
            1
        };
        let lh = px(input.font_size * 1.45);
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = (lh * (line_count as f32)).into();
        (window.request_layout(style, [], cx), ())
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
        let input = self.input.read(cx);
        let font_size = px(input.font_size);
        let line_h = px(input.font_size * 1.45);
        let mut base_style = window.text_style();
        if input.monospace {
            base_style.font_family = "JetBrainsMono Nerd Font Mono".into();
        }
        let font = base_style.font();
        let is_empty = input.content.is_empty();
        let selected = input.selected_range.clone();
        let marked = input.marked_range.clone();
        let cursor = input.cursor_offset();
        let text_color = input.text_color;
        let ph_color = input.placeholder_color;
        let caret_color = input.caret_color;
        let sel_color = input.selection_color;

        let mut lines = Vec::new();
        let mut selections = Vec::new();
        let mut caret = None;

        if is_empty {
            let ph = input.placeholder.clone();
            let run = TextRun {
                len: ph.len(),
                font,
                color: ph_color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window
                .text_system()
                .shape_line(ph, font_size, &[run], None);
            lines.push((0, shaped));
            caret = Some(fill(
                Bounds::new(bounds.origin, size(px(1.5), line_h)),
                caret_color,
            ));
        } else {
            let mut offset = 0usize;
            for (row_idx, raw_line) in input.content.split('\n').enumerate() {
                let line_start = offset;
                let line_end = offset + raw_line.len();
                let mut runs = Vec::new();
                if let Some(mr) = &marked
                    && mr.start < line_end
                    && mr.end > line_start
                {
                    let ms = mr.start.max(line_start) - line_start;
                    let me = mr.end.min(line_end) - line_start;
                    if ms > 0 {
                        runs.push(TextRun {
                            len: ms,
                            font: font.clone(),
                            color: text_color,
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        });
                    }
                    if me > ms {
                        runs.push(TextRun {
                            len: me - ms,
                            font: font.clone(),
                            color: text_color,
                            background_color: None,
                            underline: Some(UnderlineStyle {
                                color: Some(text_color),
                                thickness: px(1.0),
                                wavy: false,
                            }),
                            strikethrough: None,
                        });
                    }
                    if raw_line.len() > me {
                        runs.push(TextRun {
                            len: raw_line.len() - me,
                            font: font.clone(),
                            color: text_color,
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        });
                    }
                } else if !raw_line.is_empty() {
                    runs.push(TextRun {
                        len: raw_line.len(),
                        font: font.clone(),
                        color: text_color,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    });
                }
                let shaped = window.text_system().shape_line(
                    SharedString::from(raw_line.to_string()),
                    font_size,
                    &runs,
                    None,
                );
                let y = bounds.top() + line_h * (row_idx as f32);
                if !selected.is_empty() && selected.start <= line_end && selected.end >= line_start
                {
                    let ss = selected.start.max(line_start) - line_start;
                    let se = selected.end.min(line_end) - line_start;
                    if se > ss {
                        let x0 = bounds.left() + shaped.x_for_index(ss);
                        let x1 = bounds.left() + shaped.x_for_index(se);
                        selections.push(fill(
                            Bounds::from_corners(point(x0, y), point(x1, y + line_h)),
                            sel_color,
                        ));
                    }
                }
                if selected.is_empty() && cursor >= line_start && cursor <= line_end {
                    let cx_pos = bounds.left() + shaped.x_for_index(cursor - line_start);
                    caret = Some(fill(
                        Bounds::new(point(cx_pos, y + px(1.0)), size(px(1.5), line_h - px(2.0))),
                        caret_color,
                    ));
                }
                lines.push((line_start, shaped));
                offset = line_end + 1;
            }
        }

        InputPrepaint {
            lines,
            selections,
            caret,
            line_h,
        }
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
        for q in prepaint.selections.drain(..) {
            window.paint_quad(q);
        }
        let lh = prepaint.line_h;
        for (idx, (_, shaped)) in prepaint.lines.iter().enumerate() {
            let origin = point(bounds.left(), bounds.top() + lh * (idx as f32));
            let _ = shaped.paint(origin, lh, gpui::TextAlign::Left, None, window, cx);
        }
        if focus_handle.is_focused(window)
            && let Some(c) = prepaint.caret.take()
        {
            window.paint_quad(c);
        }
        let saved_lines = std::mem::take(&mut prepaint.lines);
        self.input.update(cx, |input, _| {
            input.last_lines = saved_lines;
            input.last_bounds = Some(bounds);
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
            .on_action(cx.listener(Self::on_undo))
            .on_action(cx.listener(Self::on_redo))
            .on_action(cx.listener(Self::on_copy))
            .on_action(cx.listener(Self::on_cut))
            .on_action(cx.listener(Self::on_paste))
            .on_action(cx.listener(Self::on_submit))
            .on_action(cx.listener(Self::on_newline))
            .on_action(cx.listener(Self::on_tab))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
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
        .font_family("JetBrainsMono Nerd Font Mono")
        .child(label.into())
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
