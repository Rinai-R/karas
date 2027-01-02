//! The panel beside the conversation: changes, the workspace's files, and a browser.
//!
//! Changes unfold to their diff in place. A file opened from the tree takes the whole panel.

use std::collections::HashSet;
use std::ops::{Range, RangeInclusive};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, CursorStyle, Div, Element, ElementId, Entity, FontWeight,
    GlobalElementId, HighlightStyle, Hsla, InspectorElementId, LayoutId, MouseButton, ObjectFit,
    Pixels, Position, ScrollHandle, SharedString, Style, StyledText, TextLayout, Window, div, fill,
    img, point, prelude::*, px, relative, uniform_list,
};
use karas_core::review::snapshot::Why;
use karas_core::review::starts::Scope;
use karas_core::system::i18n::{Lang, tr};

use crate::chat::open_state::{OpenState, resolve_open};
use crate::content::chat_selection::{
    NUMBER_GAP, Part, PartLine, SelectionEnd, Surface, selectable_parts,
    selected_change, selection_surface,
};
use crate::content::markdown::highlight_code_syntect_cached;
use crate::content::selection_bar::{SelectionAction, render_selection_bar};
use crate::inspector::browser::BrowserPane;
use crate::inspector::web_page;
use crate::inspector::changes::{By, GitChange, InspectorSnapshot, Note, RepoChanges};
use crate::inspector::review_view::{
    Placed, ReviewAct, ReviewProps, Toolbar, framed, head_ground, note as noted,
};
use crate::platform::opening::{self, Kind};
use crate::sidebar::topic_view::clock;
use crate::ui::components::{context_menu, menu_row, svg_icon};
use crate::ui::mark::Key;
use crate::ui::motion::{
    Reveal, SegmentedItem, come_and_go, rotating_chevron, segmented_pill_control, slide_page_entrance,
    tooltip_view,
};
use crate::ui::theme::{KarasTheme, with_alpha};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorTab {
    #[default]
    Changes,
    Files,
    Browser,
}

const TABS: &[InspectorTab] = if web_page::IS_THERE {
    &[InspectorTab::Changes, InspectorTab::Files, InspectorTab::Browser]
} else {
    &[InspectorTab::Changes, InspectorTab::Files]
};

pub type Marks = Vec<(Range<usize>, HighlightStyle)>;

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub depth: usize,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Context,
    Added,
    Removed,
    /// Lines left out between two hunks.
    Gap,
}

#[derive(Debug, Clone)]
pub struct CodeRow {
    pub kind: RowKind,
    /// On its own side: what was removed has that of the file as it was.
    pub number: Option<usize>,
    /// What a line that stayed was before.
    pub old: Option<usize>,
    pub text: SharedString,
    pub marks: Marks,
    /// The part of a changed line that differs from what it replaced or became.
    pub changed: Range<usize>,
}

impl CodeRow {
    pub fn new(kind: RowKind, number: Option<usize>, text: &str) -> Self {
        let text = text.to_string().into();
        Self { kind, number, old: None, text, marks: Marks::new(), changed: 0..0 }
    }
}

/// The lines of a change being picked to write about, by where the drag began and is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickedLines {
    pub path: PathBuf,
    pub from: usize,
    pub to: usize,
}

impl PickedLines {
    pub fn rows(&self) -> RangeInclusive<usize> {
        self.from.min(self.to)..=self.from.max(self.to)
    }
}

/// The rows of a change with where each is in the text of its code, in which it is selected.
fn rows_in_text(rows: &[CodeRow]) -> impl Iterator<Item = (usize, Range<usize>)> {
    let code = rows.iter().enumerate().filter(|(_, row)| row.kind != RowKind::Gap);
    code.scan(0, |at, (i, row)| {
        let from = *at;
        *at += row.text.len() + 1;
        Some((i, from..from + row.text.len()))
    })
}

/// The rows that `selected` has something of.
pub fn selected_rows(rows: &[CodeRow], selected: &Range<usize>) -> Option<RangeInclusive<usize>> {
    let within = |at: &Range<usize>| at.start < selected.end && at.end >= selected.start;
    let mut rows = rows_in_text(rows).filter(|(_, at)| within(at)).map(|(i, _)| i);
    let first = rows.next()?;
    Some(first..=rows.last().unwrap_or(first))
}

const CODE_KEY: &str = "chg-code-";

/// Names the code of a change for selecting in it.
pub fn code_key(path: &Path) -> String {
    format!("{CODE_KEY}{}", path.to_string_lossy())
}

/// What was said about changes can be selected as well, but isn't commented on.
pub fn is_code_selected() -> bool {
    selected_change().is_some_and(|(key, _)| key.starts_with(CODE_KEY))
}

/// The lines are the same, whatever their colours.
pub fn same_lines(a: &[CodeRow], b: &[CodeRow]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(a, b)| (a.kind, a.number, a.old, &a.text) == (b.kind, b.number, b.old, &b.text))
}

#[derive(Debug, Clone)]
pub enum FileBody {
    Code(Arc<Vec<CodeRow>>),
    Image,
    /// Nothing that could be shown as text.
    Other,
}

#[derive(Debug, Clone)]
pub struct OpenFile {
    pub path: PathBuf,
    pub body: FileBody,
}

const MAX_TREE_DEPTH: usize = 6;
const MAX_TREE_ENTRIES: usize = 400;
pub(super) const MAX_DIFF_ROWS: usize = 400;
const MAX_FILE_BYTES: usize = 1024 * 1024;
pub(super) const MAX_FILE_ROWS: usize = 8000;

/// The file as text, unless it is too big or not text.
pub(super) fn read_text(path: &Path) -> Option<String> {
    let len = std::fs::metadata(path).ok().filter(|m| m.is_file())?.len();
    if len > MAX_FILE_BYTES as u64 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.iter().take(8000).any(|&b| b == 0) {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Tells whether a file is still what it was. It is kept, so it has to stay the same between runs.
pub fn file_print(path: &Path) -> u64 {
    let Ok(about) = std::fs::metadata(path) else { return 0 };
    let print = |bytes: &[u8]| {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |sum, &b| {
            (sum ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        })
    };
    if about.len() <= MAX_FILE_BYTES as u64
        && let Ok(bytes) = std::fs::read(path)
    {
        return print(&bytes);
    }
    let changed = about.modified().ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
    print(format!("{} {:?}", about.len(), changed).as_bytes())
}

fn syntax_of(path: &Path) -> String {
    // Some files, such as a Makefile, are known by their whole name.
    path.extension()
        .or(path.file_name())
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Whether the code begins within a comment, going by a line that only ends one.
fn begins_in_comment(code: &str, syntax: &str) -> bool {
    let has_blocks = [
        "rs", "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "go", "c", "h", "cc", "cpp", "hpp",
        "m", "mm", "cs", "java", "scala", "php", "css",
    ];
    has_blocks.contains(&syntax)
        && code
            .lines()
            .take_while(|line| !line.contains("/*"))
            .any(|line| line.trim_end().ends_with("*/"))
}

/// Colours the rows as one piece of code, so comments and strings spanning lines come out right.
pub fn highlight_rows(rows: &mut [CodeRow], path: &Path, dark: bool) {
    let syntax = syntax_of(path);
    // What two hunks leave out may have ended what the first began.
    for rows in rows.split_mut(|row| row.kind == RowKind::Gap) {
        highlight_hunk(rows, &syntax, dark);
    }
}

fn highlight_hunk(rows: &mut [CodeRow], syntax: &str, dark: bool) {
    let mut code = String::new();
    let mut starts: Vec<usize> = Vec::with_capacity(rows.len());
    for row in rows.iter_mut() {
        row.marks.clear();
        starts.push(code.len());
        code.push_str(&row.text);
        code.push('\n');
    }
    if begins_in_comment(&code, syntax) {
        const OPENING: &str = "/*\n";
        code.insert_str(0, OPENING);
        starts.iter_mut().for_each(|start| *start += OPENING.len());
    }
    let mut at = 0;
    // An open file is read again every few seconds, mostly without a change.
    for (range, style) in highlight_code_syntect_cached(&code, syntax, dark).iter() {
        // One that goes on over several lines colours each of them.
        while at < starts.len() && starts[at] < range.end {
            let (row, from) = (&mut rows[at], starts[at]);
            let start = range.start.max(from) - from;
            let end = (range.end - from).min(row.text.len());
            if start < end {
                row.marks.push((start..end, *style));
            }
            if range.end <= from + row.text.len() {
                break;
            }
            at += 1;
        }
    }
}

pub(super) fn parse_diff(diff: &str) -> Vec<CodeRow> {
    let mut rows = Vec::new();
    let (mut old, mut new) = (0usize, 0usize);
    let mut in_hunk = false;
    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("@@ -") {
            let start = |s: &str| {
                s.split([',', ' '])
                    .next()
                    .and_then(|n| n.parse::<usize>().ok())
                    .unwrap_or(1)
            };
            old = start(rest);
            new = rest.split_once('+').map_or(1, |(_, s)| start(s));
            if in_hunk || new > 1 {
                let context = rest.split_once("@@").map_or("", |(_, c)| c.trim());
                rows.push(CodeRow::new(RowKind::Gap, None, context));
            }
            in_hunk = true;
            continue;
        }
        if !in_hunk {
            continue;
        }
        let (kind, number) = match line.as_bytes().first() {
            Some(b'+') => (RowKind::Added, new),
            Some(b'-') => (RowKind::Removed, old),
            Some(b'\\') => continue,
            _ => (RowKind::Context, new),
        };
        let row = CodeRow::new(kind, Some(number), line.get(1..).unwrap_or_default());
        rows.push(CodeRow { old: (kind == RowKind::Context).then_some(old), ..row });
        old += usize::from(kind != RowKind::Added);
        new += usize::from(kind != RowKind::Removed);
    }
    rows
}

pub fn code_rows(text: &str, kind: RowKind, max: usize) -> Vec<CodeRow> {
    text.lines()
        .take(max)
        .enumerate()
        .map(|(i, line)| CodeRow::new(kind, Some(i + 1), line))
        .collect()
}

pub(super) fn load_file(path: &Path, dark: bool) -> OpenFile {
    let ext = syntax_of(path);
    let body = if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg") {
        FileBody::Image
    } else if let Some(text) = read_text(path) {
        let mut rows = code_rows(&text, RowKind::Context, MAX_FILE_ROWS);
        highlight_rows(&mut rows, path, dark);
        FileBody::Code(Arc::new(rows))
    } else {
        FileBody::Other
    };
    OpenFile {
        path: path.to_path_buf(),
        body,
    }
}

pub(super) fn collect_tree(dir: &Path, depth: usize, expanded: &HashSet<PathBuf>, out: &mut Vec<FileEntry>) {
    if depth > MAX_TREE_DEPTH || out.len() >= MAX_TREE_ENTRIES {
        return;
    }
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<FileEntry> = read
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if matches!(
                name.as_str(),
                ".git" | "node_modules" | "target" | ".DS_Store" | "dist"
            ) {
                return None;
            }
            let path = e.path();
            Some(FileEntry {
                name,
                is_dir: path.is_dir(),
                path,
                depth,
            })
        })
        .collect();
    entries.sort_by_cached_key(|e| (!e.is_dir, e.name.to_lowercase(), e.name.clone()));
    for entry in entries {
        if out.len() >= MAX_TREE_ENTRIES {
            return;
        }
        let into = (entry.is_dir && expanded.contains(&entry.path)).then(|| entry.path.clone());
        out.push(entry);
        if let Some(dir) = into {
            collect_tree(&dir, depth + 1, expanded, out);
        }
    }
}

/// Key of a change in the panel's `OpenState`.
pub fn change_key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// What can be done with the scope of the changes.
#[derive(Debug, Clone, Copy)]
pub enum ScopeAct {
    /// Opens the menu, or closes it.
    Menu,
    /// The pointer is over this row of it.
    Point(usize),
    Pick(Scope),
}

/// Since when changes are shown, and the menu to choose that.
pub struct ScopeProps {
    pub scope: Scope,
    /// The changes of it are still being read.
    pub is_loading: bool,
    /// The row that is marked in the menu, and whether that is on its way out.
    pub menu: Option<(Option<usize>, bool)>,
    pub on: Arc<dyn Fn(ScopeAct) + 'static>,
}

pub fn scope_name(scope: Scope, lang: Lang) -> &'static str {
    match scope {
        Scope::Turn => tr(lang, "This turn", "这一轮"),
        Scope::Uncommitted => tr(lang, "Uncommitted", "未提交"),
        Scope::Session => tr(lang, "Whole session", "整个会话"),
    }
}

/// Those of which it is known where they begin, as the menu lists them.
pub fn scopes_of(snap: &InspectorSnapshot) -> Vec<Scope> {
    let is_known = |scope: &Scope| *scope == Scope::Uncommitted || snap.when.contains_key(scope);
    Scope::ALL.into_iter().filter(is_known).collect()
}

pub struct FilesPanelCallbacks {
    pub on_switch_tab: Arc<dyn Fn(InspectorTab) + 'static>,
    /// Folds or unfolds a change's diff.
    pub on_set_diff_open: Arc<dyn Fn(PathBuf, bool) + 'static>,
    pub on_toggle_dir: Arc<dyn Fn(PathBuf) + 'static>,
    /// Shows a file in place of the tree, or the tree again.
    pub on_open_file: Arc<dyn Fn(Option<PathBuf>) + 'static>,
    pub on_copy_path: Arc<dyn Fn(String) + 'static>,
    pub on_refresh: Arc<dyn Fn() + 'static>,
    pub on_start_resize: Arc<dyn Fn() + 'static>,
    /// Begins or goes on picking lines of a change: its file, the row, and whether it begins.
    pub on_pick: Arc<dyn Fn(PathBuf, usize, bool) + 'static>,
}

pub struct FilesPanelProps<'a> {
    pub snap: &'a InspectorSnapshot,
    pub tab: InspectorTab,
    pub expanded_dirs: &'a HashSet<PathBuf>,
    pub open_diffs: &'a OpenState,
    pub picked: Option<&'a PickedLines>,
    /// There is an agent to write to about a change.
    pub can_review: bool,
    /// What is selected and can be commented on, and whether its bar is on its way out.
    pub selection_bar: Option<(&'a Rc<SelectionEnd>, bool)>,
    pub review: ReviewProps<'a>,
    pub scope: ScopeProps,
    /// Of the changes, or what is in their place.
    pub scroll: ScrollHandle,
    pub browser: Option<Entity<BrowserPane>>,
    pub width: f32,
    pub lang: Lang,
    pub theme: KarasTheme,
    pub cb: FilesPanelCallbacks,
}

pub fn icon_btn(
    id: impl Into<SharedString>,
    icon: &'static str,
    label: &'static str,
    keys: Option<&'static str>,
    th: KarasTheme,
    on_click: impl Fn() + 'static,
) -> AnyElement {
    div()
        .key(id.into())
        .size(px(26.0))
        .flex_shrink_0()
        .rounded(px(7.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.bg(th.hover))
        .active(|s| s.opacity(0.68))
        .tooltip(tooltip_view(label, keys, th))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            on_click();
        })
        .child(svg_icon(icon, 13.5, th.muted_fg))
        .into_any_element()
}

/// What a tab says when it has nothing to show.
pub fn empty_state(
    icon: &'static str,
    title: &'static str,
    hint: impl Into<SharedString>,
    th: KarasTheme,
) -> Div {
    div()
        .w_full()
        .px(px(28.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.0))
        .text_center()
        .child(svg_icon(icon, 22.0, with_alpha(th.muted_fg, 0.55)))
        .child(
            div()
                .mt(px(4.0))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.fg_secondary)
                .child(title),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(th.muted_fg)
                .child(hint.into()),
        )
}

fn centered(content: Div) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .pb(px(60.0))
        .flex()
        .items_center()
        .child(content)
        .into_any_element()
}

pub fn counts(added: usize, removed: usize, th: KarasTheme) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .gap(px(5.0))
        .text_size(px(10.5))
        .font_family(th.fonts.mono)
        .when(added > 0, |d| {
            d.child(div().text_color(th.success).child(format!("+{added}")))
        })
        .when(removed > 0, |d| {
            d.child(div().text_color(th.danger).child(format!("-{removed}")))
        })
}

/// What is before the code of a row.
#[derive(Debug, Clone, Copy)]
pub struct Gutter {
    /// How wide a column of numbers is.
    number: f32,
    /// The numbers of the file as it was and as it is have a column each.
    both: bool,
    /// Signs have a column of their own. Without one they stand in for a missing number.
    signs: bool,
}

const SIGN_W: f32 = 16.0;
/// What the code keeps at least. With less, the numbers of both sides share a column.
const CODE_ROOM: f32 = 300.0;

impl Gutter {
    const PLAIN: Self = Self { number: 42.0, both: false, signs: false };

    /// For the rows of a change that are `room` wide, if the numbers of both sides are known.
    pub fn of(rows: &[CodeRow], room: Option<f32>, th: KarasTheme) -> Self {
        let most = rows.iter().flat_map(|row| [row.number, row.old]).flatten().max().unwrap_or(0);
        let digits = (most.checked_ilog10().unwrap_or(0) + 1).max(2);
        let number = digits as f32 * th.fonts.digit_width(10.0) + 12.0;
        let both = room.is_some_and(|room| room - number * 2.0 - SIGN_W >= CODE_ROOM);
        Self { number, both, signs: true }
    }

    fn width(self) -> f32 {
        self.number * if self.both { 2.0 } else { 1.0 } + if self.signs { SIGN_W } else { 0.0 }
    }
}

pub fn render_code_row(row: &CodeRow, size: f32, wrap: bool, th: KarasTheme) -> Div {
    lay_out_row(row, size, wrap, Gutter::PLAIN, th).0
}

/// Rows whose code can be selected and copied, without their numbers and signs. `place` may put
/// something over or below each.
pub fn selectable_rows(
    key: String,
    rows: &[CodeRow],
    size: f32,
    gutter: Gutter,
    th: KarasTheme,
    mut place: impl FnMut(usize, &CodeRow, Div) -> AnyElement,
) -> AnyElement {
    let mut parts = Vec::with_capacity(rows.len());
    let mut text = String::new();
    let mut at = rows_in_text(rows);
    let list: Vec<AnyElement> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let (line, code) = lay_out_row(row, size, true, gutter, th);
            if let Some((layout, (_, shows))) = code.and_then(|layout| Some((layout, at.next()?))) {
                if shows.start > 0 {
                    text.push('\n');
                }
                text.push_str(&row.text);
                parts.push(Part { layout, lines: Arc::new([PartLine { from: 0, shows, number: None }]) });
            }
            place(i, row, line)
        })
        .collect();
    let list = div().w_full().flex().flex_col().children(list);
    selectable_parts(key, text, parts, size - 1.0, th, list)
}

/// A row, and how its code is laid out unless it is a gap.
fn lay_out_row(
    row: &CodeRow,
    size: f32,
    wrap: bool,
    gutter: Gutter,
    th: KarasTheme,
) -> (Div, Option<TextLayout>) {
    if row.kind == RowKind::Gap {
        let gap = div()
            .w_full()
            .h(px(22.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .bg(if gutter.signs { with_alpha(th.primary, 0.09) } else { with_alpha(th.fg, 0.03) })
            .text_size(px(10.5))
            .text_color(with_alpha(th.muted_fg, if gutter.signs { 1.0 } else { 0.75 }))
            .child("⋯")
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(row.text.clone()),
            );
        return (gap, None);
    }
    let tint = match row.kind {
        RowKind::Added => Some(th.success),
        RowKind::Removed => Some(th.danger),
        _ => None,
    };
    let mut text = StyledText::new(if row.text.is_empty() {
        SharedString::new_static(" ")
    } else {
        row.text.clone()
    });
    let mut marks = row.marks.clone();
    if let Some(tint) = tint.filter(|_| !row.changed.is_empty()) {
        let changed = HighlightStyle {
            background_color: Some(with_alpha(tint, 0.30)),
            ..Default::default()
        };
        marks = gpui::combine_highlights(marks, [(row.changed.clone(), changed)]).collect();
    }
    if !marks.is_empty() {
        text = text.with_highlights(marks);
    }
    let layout = text.layout().clone();
    let sign = match row.kind {
        RowKind::Added => Some("+"),
        RowKind::Removed => Some("-"),
        _ => None,
    };
    // Without a column for it, the sign says which side a row without a number is on.
    let own = row.number.map(|n| n.to_string()).or(sign.filter(|_| !gutter.signs).map(str::to_string));
    let numbers = if gutter.both {
        let own_was = row.kind == RowKind::Removed;
        let was = if own_was { own.clone() } else { row.old.map(|n| n.to_string()) };
        vec![was, own.filter(|_| !own_was)]
    } else {
        vec![own]
    };
    let numbers = numbers.into_iter().map(|number| {
        div()
            .w(px(gutter.number))
            .pr(px(if gutter.signs { 6.0 } else { NUMBER_GAP }))
            .flex_shrink_0()
            .text_right()
            .text_size(px(size - 1.0))
            .text_color(match tint {
                Some(c) => with_alpha(c, 0.75),
                None => with_alpha(th.muted_fg, if gutter.signs { 0.7 } else { 0.45 }),
            })
            .when_some(tint.filter(|_| gutter.signs), |d, c| d.bg(with_alpha(c, 0.12)))
            .children(number)
    });
    let sign = gutter.signs.then(|| {
        let color = tint.unwrap_or(th.muted_fg);
        div().w(px(SIGN_W)).flex_shrink_0().text_center().text_color(color).children(sign)
    });
    let line = div()
        .w_full()
        .flex()
        // The ground of the numbers goes on beside a line that wraps.
        .when(!gutter.signs, |d| d.items_start())
        .text_size(px(size))
        .line_height(px(size + 7.0))
        .font_family(th.fonts.mono)
        .when_some(tint, |d, c| d.bg(with_alpha(c, if th.dark { 0.11 } else { 0.10 })))
        .children(numbers)
        .children(sign)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pr(px(10.0))
                .text_color(with_alpha(th.fg, 0.88))
                .when(!wrap, |d| d.whitespace_nowrap())
                .child(text),
        );
    (line, Some(layout))
}

/// What a row of a change needs besides its line.
struct RowPlace<'a, 'p> {
    change: &'a GitChange,
    key: &'a str,
    gutter: Gutter,
    placed: &'a Placed<'p>,
}

/// A row of a change. A `+` shows beside its number under the mouse. Pressing it there picks the row
/// to write about, and dragging takes in more.
fn render_change_row(
    at: &RowPlace<'_, '_>,
    i: usize,
    row: &CodeRow,
    line: Div,
    p: &FilesPanelProps<'_>,
) -> Div {
    let th = p.theme;
    let group = SharedString::from(format!("chg-row-{}-{i}", at.key));
    let jump = p.review.jump.filter(|jump| jump.path == at.change.path);
    let line = div()
        .relative()
        .w_full()
        .group(group.clone())
        .child(line)
        .children(jump.and_then(|jump| jump.mark(i, &p.review, &p.scroll, th)));
    if !p.can_review {
        return line;
    }
    let picking = p.picked.filter(|r| r.path == at.change.path);
    let picked = picking.is_some_and(|r| r.rows().contains(&i)) || at.placed.is_written_about(i);
    let (begin, extend) = (p.cb.on_pick.clone(), p.cb.on_pick.clone());
    let (begin_at, extend_at) = (at.change.path.clone(), at.change.path.clone());
    line.when(picking.is_some(), |d| {
        d.on_mouse_move(move |ev, _, _| {
            if ev.pressed_button == Some(MouseButton::Left) {
                extend(extend_at.clone(), i, false);
            }
        })
    })
    .when(picked, |d| {
        d.child(
            div()
                .absolute()
                .inset_0()
                .border_l_2()
                .border_color(th.warning)
                .bg(with_alpha(th.warning, 0.14)),
        )
    })
    .when(row.kind != RowKind::Gap, |d| {
        let plus = div()
            .absolute()
            .right_0()
            .top(px(1.0))
            .size(px(SIGN_W))
            .rounded(px(4.0))
            .bg(th.primary)
            .flex()
            .items_center()
            .justify_center()
            .child(svg_icon("icons/plus.svg", 11.0, th.primary_fg));
        // While lines are dragged over it stays with the last of them.
        let plus = match picking {
            Some(picking) => plus.when(picking.to != i, |d| d.opacity(0.0)),
            None => plus.opacity(0.0).group_hover(group, |s| s.opacity(1.0)),
        };
        d.child(
            div()
                .key(SharedString::from(format!("chg-line-{}-{i}", at.key)))
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(px(at.gutter.width()))
                .cursor(CursorStyle::PointingHand)
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    // The click would take the keyboard from where it is.
                    window.prevent_default();
                    cx.stop_propagation();
                    begin(begin_at.clone(), i, true);
                })
                .child(plus),
        )
    })
}

/// The rows of a change with the comments on them.
fn render_diff(change: &GitChange, key: &str, rows: &[CodeRow], p: &FilesPanelProps<'_>) -> Div {
    let (th, lang) = (p.theme, p.lang);
    let shown = &rows[..rows.len().min(MAX_DIFF_ROWS)];
    let placed = p.review.place(&change.path, shown, p.can_review);
    let gutter = Gutter::of(shown, Some(p.width - (BOX_MARGIN + 1.0) * 2.0), p.theme);
    let at = RowPlace { change, key, gutter, placed: &placed };
    let code = selectable_rows(code_key(&change.path), shown, 11.0, gutter, th, |i, row, line| {
        let line = render_change_row(&at, i, row, line, p);
        let below = placed.below(i, &p.review, &p.scroll, th, lang);
        if below.is_empty() {
            return line.into_any_element();
        }
        div().w_full().flex().flex_col().child(line).children(below).into_any_element()
    });
    div().w_full().child(code).children(placed.lost(&p.review, &p.scroll, th, lang))
}

/// How far the boxes of the files are from the sides of the panel.
const BOX_MARGIN: f32 = 8.0;
/// How high the head of a file is.
pub const FILE_HEAD_H: f32 = 36.0;

/// The head of a file, which lies over the top of its box. When that is scrolled out of view, the
/// head stays at the edge for as long as there is something of the box below.
struct StickyHead {
    head: AnyElement,
    scroll: ScrollHandle,
    /// Covers what is scrolled past below it.
    ground: Hsla,
}

impl Element for StickyHead {
    type RequestLayoutState = ();
    /// What the ground covers while the head has left its place.
    type PrepaintState = Option<Bounds<Pixels>>;

    fn id(&self) -> Option<ElementId> {
        None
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
        let mut style = Style { position: Position::Absolute, ..Style::default() };
        (style.inset.left, style.inset.top) = (px(0.0).into(), px(0.0).into());
        (style.size.width, style.size.height) = (relative(1.0).into(), relative(1.0).into());
        let head = self.head.request_layout(window, cx);
        (window.request_layout(style, [head], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let head = px(FILE_HEAD_H);
        let room = (bounds.size.height - head).max(px(0.0));
        let past = (self.scroll.bounds().top() - bounds.top()).clamp(px(0.0), room);
        window.with_element_offset(point(px(0.0), past), |window| self.head.prepaint(window, cx));
        let at = Bounds::new(bounds.origin + point(px(0.0), past), gpui::size(bounds.size.width, head));
        (past > px(0.0)).then_some(at)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        covers: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(at) = covers {
            window.paint_quad(fill(*at, self.ground));
        }
        self.head.paint(window, cx);
    }
}

/// A path that is cut off within its folders rather than its name.
fn path_label(rel: &str, th: KarasTheme) -> Div {
    let at = rel.rfind('/').map_or(0, |at| at + 1);
    let part = |text: &str| div().min_w_0().truncate().child(text.to_string());
    let mut folder = part(&rel[..at]).text_color(th.muted_fg);
    folder.style().flex_shrink = Some(1000.0);
    div()
        .min_w_0()
        .flex()
        .font_family(th.fonts.mono)
        .text_size(px(11.5))
        .text_color(th.fg)
        .when(at > 0, |d| d.child(folder))
        .child(part(&rel[at..]))
}

/// Marks a file as looked at, which folds it.
fn viewed_box(change: &GitChange, key: &str, p: &FilesPanelProps<'_>) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    let is_viewed = p.review.is_viewed(change);
    let (on, path) = (p.review.on.clone(), change.path.clone());
    let mark = div()
        .size(px(14.0))
        .flex_shrink_0()
        .rounded(px(4.0))
        .border_1()
        .flex()
        .items_center()
        .justify_center();
    let mark = if is_viewed {
        mark.border_color(th.primary).bg(th.primary).child(svg_icon("icons/check.svg", 10.0, th.primary_fg))
    } else {
        mark.border_color(with_alpha(th.muted_fg, 0.7))
    };
    div()
        .key(SharedString::from(format!("chg-view-{key}")))
        .h(px(24.0))
        .px(px(6.0))
        .flex_shrink_0()
        .rounded(px(6.0))
        .flex()
        .items_center()
        .gap(px(5.0))
        .cursor(CursorStyle::PointingHand)
        .text_size(px(11.5))
        .text_color(if is_viewed { th.fg } else { th.muted_fg })
        .hover(move |s| s.bg(th.hover))
        .tooltip(tooltip_view(
            tr(lang, "Viewed. It is cleared once the file changes again", "已看过。文件再变动时会自动取消"),
            None,
            th,
        ))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            on(ReviewAct::View(path.clone(), !is_viewed));
        })
        .child(mark)
        .when(is_roomy(change, p), |d| d.child(tr(lang, "Viewed", "已看过")))
        .into_any_element()
}

fn render_change(change: &GitChange, p: &FilesPanelProps<'_>) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    let comments = p.review.count_on(&change.path);
    let key = change_key(&change.path);
    let (open, mounted) = resolve_open(p.open_diffs, &key, false);
    let status_color = match change.status {
        'A' => th.success,
        'D' => th.danger,
        _ => th.warning,
    };

    let body = mounted
        .then(|| p.snap.diffs.get(&change.path))
        .flatten()
        .map(|rows| {
            div()
                .w_full()
                // The corners of the box are round.
                .pb(px(6.0))
                .when(rows.is_empty(), |d| {
                    d.child(
                        div()
                            .px(px(12.0))
                            .pt(px(8.0))
                            .text_size(px(11.5))
                            .text_color(th.muted_fg)
                            .child(tr(lang, "Not a text file", "不是文本文件")),
                    )
                })
                .when(!rows.is_empty(), |d| d.child(render_diff(change, &key, rows, p)))
                .when(rows.len() > MAX_DIFF_ROWS, |d| {
                    d.child(
                        div()
                            .px(px(12.0))
                            .pt(px(8.0))
                            .text_size(px(11.0))
                            .text_color(th.muted_fg)
                            .child(tr(
                                lang,
                                "The rest of this diff is too long to show here",
                                "剩余差异过长，未在此显示",
                            )),
                    )
                })
                .into_any_element()
        });

    let (on_set, path) = (p.cb.on_set_diff_open.clone(), change.path.clone());
    let (on_copy, rel) = (p.cb.on_copy_path.clone(), change.rel.clone());
    let full = change.path.to_string_lossy().into_owned();
    let head = div()
        .key(SharedString::from(format!("chg-{key}")))
        // The code goes on below it while it stays in view.
        .block_mouse_except_scroll()
        .w_full()
        .h(px(FILE_HEAD_H))
        .pl(px(10.0))
        .pr(px(5.0))
        .bg(head_ground(th))
        .rounded_t(px(7.0))
        .when(open, |d| d.border_b_1().border_color(th.border))
        .when(!mounted, |d| d.rounded_b(px(7.0)))
        .flex()
        .items_center()
        .gap(px(6.0))
        .cursor(CursorStyle::PointingHand)
        .on_click(move |_, _, _| on_set(path.clone(), !open))
        .child(rotating_chevron(
            SharedString::from(format!("chg-chev-{key}")),
            open,
            10.5,
            with_alpha(th.muted_fg, 0.8),
        ))
        .child(path_label(&change.rel, th).when(change.status == 'D', |d| d.line_through()))
        .child(icon_btn(
            format!("chg-copy-{key}"),
            "icons/copy.svg",
            tr(lang, "Copy path", "复制路径"),
            None,
            th,
            move || on_copy(rel.clone()),
        ))
        .children(by_whom(change.by, lang).map(|(by, why)| {
            div()
                .key(SharedString::from(format!("chg-by-{key}")))
                .min_w(px(24.0))
                .truncate()
                .when(p.width >= 380.0, |d| d.flex_shrink_0())
                .text_size(px(11.0))
                .text_color(th.muted_fg)
                .tooltip(tooltip_view(why, None, th))
                .child(by)
        }))
        .child(div().flex_1())
        .when(comments > 0 && !open, |d| {
            d.child(
                div()
                    .key(SharedString::from(format!("review-count-{key}")))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(3.0))
                    .text_size(px(10.5))
                    .text_color(th.warning)
                    .child(svg_icon("icons/message-square.svg", 10.5, th.warning))
                    .child(comments.to_string()),
            )
        })
        .child(counts(change.added, change.removed, th))
        .child(
            div()
                .key(SharedString::from(format!("chg-status-{key}")))
                .w(px(10.0))
                .flex_shrink_0()
                .text_center()
                .text_size(px(10.5))
                .font_family(th.fonts.mono)
                .text_color(status_color)
                .child(change.status.to_string()),
        )
        .when(change.status != 'D' && is_roomy(change, p), |d| {
            d.child(icon_btn(
                format!("chg-open-{key}"),
                "icons/external-link.svg",
                tr(lang, "Open in default app", "用默认应用打开"),
                None,
                th,
                move || opening::open(Kind::File, &full),
            ))
        })
        .child(viewed_box(change, &key, p));
    let content = framed(th)
        .relative()
        .child(div().h(px(FILE_HEAD_H)).flex_shrink_0())
        .child(Reveal::new(SharedString::from(format!("chg-body-{key}")), open, body))
        .child(StickyHead { head: head.into_any_element(), scroll: p.scroll.clone(), ground: th.canvas_bg });
    div().w_full().px(px(BOX_MARGIN)).pb(px(BOX_MARGIN)).child(content).into_any_element()
}

/// Who changed a file if that isn't only this session, in short and in a sentence.
fn by_whom(by: By, lang: Lang) -> Option<(&'static str, &'static str)> {
    match by {
        By::Own => None,
        By::Both => Some((
            tr(lang, "others too", "两边都改过"),
            tr(lang, "This session and another one changed it", "这个会话和别的会话都改过它"),
        )),
        By::Unsure => Some((
            tr(lang, "not sure who", "不确定是谁改的"),
            tr(
                lang,
                "No session says it edited this. A command may have, or you",
                "没有会话说改过它，可能是某个命令改的，也可能是你改的",
            ),
        )),
    }
}

/// Whether the head of a file has room for more than what it needs.
fn is_roomy(change: &GitChange, p: &FilesPanelProps<'_>) -> bool {
    p.width >= if change.by == By::Own { 380.0 } else { 480.0 }
}

/// `“Fix login”`, `“Fix login” and “Docs”`, or how many there are.
fn named(names: &[String], lang: Lang) -> String {
    match (names, lang) {
        ([one], Lang::Zh) => format!("「{one}」"),
        ([one, two], Lang::Zh) => format!("「{one}」和「{two}」"),
        (_, Lang::Zh) => format!("另外 {} 个会话", names.len()),
        ([one], _) => format!("“{one}”"),
        ([one, two], _) => format!("“{one}” and “{two}”"),
        _ => format!("{} other sessions", names.len()),
    }
}

/// What a note says, for the scope that is shown.
fn note_text(said: &Note, scope: Scope, lang: Lang) -> String {
    let (this_zh, this) = match scope {
        Scope::Session => ("这个会话", "this session"),
        _ => ("这一轮", "this turn"),
    };
    let because = |why: Why| match (why, lang) {
        (Why::Slow, Lang::Zh) => "记下开头用了超过 5 秒，所以放弃了。".to_string(),
        (Why::Slow, _) => "Noting how it began took over 5 seconds, so that was given up. ".to_string(),
        (Why::Many, Lang::Zh) => "git 还不认识的文件超过 2 万个，所以没有记下开头。".to_string(),
        (Why::Many, _) => {
            "How it began wasn't noted, as there are over 20,000 files that git doesn't know. ".to_string()
        }
        (Why::Unseen, Lang::Zh) => format!("{this_zh}开始时 Karas 没有记下文件的样子。"),
        (Why::Unseen, _) => format!("Karas didn't note the files when {this} began. "),
        (Why::New, Lang::Zh) => "这个仓库是后来才改到的，没有记下它开头的样子。".to_string(),
        (Why::New, _) => "This repository was only worked in later, so how it began wasn't noted. ".to_string(),
        (Why::Gone, Lang::Zh) => "开头的记录已经清掉了。".to_string(),
        (Why::Gone, _) => "What was noted of how it began has been cleaned up. ".to_string(),
        (Why::Failed, Lang::Zh) => "没能记下开头的样子。".to_string(),
        (Why::Failed, _) => "How it began couldn't be noted. ".to_string(),
    };
    match (said, lang) {
        (Note::Since { why, commit }, Lang::Zh) => {
            format!("{}从当时的提交 {commit} 算起，那时还没提交的改动也在里面。", because(*why))
        }
        (Note::Since { why, commit }, _) => format!(
            "{}These are the changes since {commit}, the commit at that time, with what wasn't committed by then.",
            because(*why)
        ),
        (Note::SinceNothing(why), Lang::Zh) => format!("{}那时还没有提交，所以列出了全部文件。", because(*why)),
        (Note::SinceNothing(why), _) => {
            format!("{}There was no commit at that time, so all files are listed.", because(*why))
        }
        (Note::NoStart(_), Lang::Zh) => "不知道这里开头是什么样子，所以显示的是未提交的改动。".to_string(),
        (Note::NoStart(_), _) => "It isn't known how this began, so these are the uncommitted changes.".to_string(),
        (Note::Unread(Why::Many), Lang::Zh) => {
            "git 还不认识的文件超过 2 万个，所以这里看不了。可以改看「未提交」。".to_string()
        }
        (Note::Unread(Why::Many), _) => {
            "There are over 20,000 files that git doesn't know, so this can't be shown. “Uncommitted” can.".to_string()
        }
        (Note::Unread(Why::Slow), Lang::Zh) => "5 秒内没有读完这些文件，所以这里看不了。可以改看「未提交」。".to_string(),
        (Note::Unread(Why::Slow), _) => {
            "The files couldn't be read within 5 seconds, so this can't be shown. “Uncommitted” can.".to_string()
        }
        (Note::Unread(_), Lang::Zh) => "这些文件读不出来。可以改看「未提交」。".to_string(),
        (Note::Unread(_), _) => "The files can't be read. Try “Uncommitted” instead.".to_string(),
        (Note::Others(names), Lang::Zh) => {
            let their = if names.len() == 1 { "它" } else { "它们" };
            format!("{}这段时间也在这里工作，下面可能有{their}的改动。", named(names, lang))
        }
        (Note::Others(names), _) => {
            let their = if names.len() == 1 { "its" } else { "theirs" };
            format!("{} worked here as well. Some of these changes may be {their}.", named(names, lang))
        }
        (Note::Early, Lang::Zh) => "智能体动手时，开头还没记完。它最早的几处改动可能没有列出来。".to_string(),
        (Note::Early, _) => {
            "The agent was at work before it was noted how the files were. Its first changes may be missing.".to_string()
        }
        (Note::LeavesOut, Lang::Zh) => "用 Git LFS 一类工具存的文件不在这里比较，可以在「未提交」里看。".to_string(),
        (Note::LeavesOut, _) => {
            "Files kept by Git LFS or the like aren't compared here. They are in “Uncommitted”.".to_string()
        }
    }
}

/// The changes that only other sessions tell of, folded into a line.
fn render_of_others(repo: &RepoChanges, p: &FilesPanelProps<'_>) -> Option<AnyElement> {
    let (th, lang) = (p.theme, p.lang);
    let count = repo.of_others.len();
    if count == 0 {
        return None;
    }
    let names = repo.notes.iter().find_map(|note| match note {
        Note::Others(names) => Some(names.as_slice()),
        _ => None,
    });
    let who = named(names.unwrap_or_default(), lang);
    let label = match lang {
        Lang::Zh => format!("只有{who}改过的 {count} 个文件"),
        _ if count == 1 => format!("1 file that only {who} changed"),
        _ => format!("{count} files that only {who} changed"),
    };
    let key = others_key(&repo.between.root);
    let (open, mounted) = resolve_open(p.open_diffs, &key, false);
    let (on_set, path) = (p.cb.on_set_diff_open.clone(), PathBuf::from(&key));
    let head = div()
        .key(SharedString::from(format!("chg-others-{}", repo.between.root.display())))
        .mx(px(8.0))
        .px(px(4.0))
        .h(px(28.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .gap(px(6.0))
        .cursor(CursorStyle::PointingHand)
        .text_size(px(11.5))
        .text_color(th.muted_fg)
        .hover(move |s| s.bg(th.hover).text_color(th.fg))
        .active(|s| s.opacity(0.76))
        .on_click(move |_, _, _| on_set(path.clone(), !open))
        .child(rotating_chevron(SharedString::from(format!("{key}-chev")), open, 10.5, with_alpha(th.muted_fg, 0.8)))
        .child(div().min_w_0().truncate().child(label));
    let list = mounted.then(|| {
        div().w_full().pt(px(4.0)).children(repo.of_others.iter().map(|c| render_change(c, p))).into_any_element()
    });
    Some(div().w_full().child(head).child(Reveal::new(SharedString::from(key), open, list)).into_any_element())
}

/// Key in the panel's `OpenState` of the changes of others in this repository. It is no path.
pub fn others_key(root: &Path) -> String {
    format!("others:{}", root.display())
}

/// Opens the menu of the scopes.
fn scope_button(p: &FilesPanelProps<'_>) -> AnyElement {
    let (th, on, is_open) = (p.theme, p.scope.on.clone(), p.scope.menu.is_some_and(|(_, gone)| !gone));
    div()
        .key("scope-btn")
        .h(px(26.0))
        .px(px(7.0))
        .flex_shrink_0()
        .rounded(px(6.0))
        .flex()
        .items_center()
        .gap(px(4.0))
        .cursor(CursorStyle::PointingHand)
        .text_size(px(12.5))
        .text_color(th.fg)
        .when(is_open, |d| d.bg(th.hover))
        .hover(move |s| s.bg(th.hover))
        .active(|s| s.opacity(0.76))
        .when(!is_open, |d| {
            d.tooltip(tooltip_view(tr(p.lang, "Since when changes are shown", "从什么时候开始看改动"), None, th))
        })
        // The window would close the menu, which the click then opens again.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, _, _| on(ScopeAct::Menu))
        .child(scope_name(p.scope.scope, p.lang))
        .child(svg_icon("icons/chevron-down.svg", 11.0, th.muted_fg))
        .into_any_element()
}

fn render_scope_menu(p: &FilesPanelProps<'_>) -> Option<AnyElement> {
    let (marked, is_gone) = p.scope.menu?;
    let (th, lang) = (p.theme, p.lang);
    let since = |at: i64| match lang {
        Lang::Zh => format!("{} 起", clock(at)),
        _ => format!("since {}", clock(at)),
    };
    let rows = scopes_of(p.snap).into_iter().enumerate().map(|(n, scope)| {
        let hint = match p.snap.when.get(&scope) {
            Some(at) => since(*at),
            None => tr(lang, "since the last commit", "和上次提交比").to_string(),
        };
        let (on_point, on_pick) = (p.scope.on.clone(), p.scope.on.clone());
        let is_shown = scope == p.scope.scope;
        menu_row(SharedString::from(format!("scope-row-{scope:?}")), marked == Some(n), th)
            .on_mouse_move(move |_, _, _| {
                if marked != Some(n) {
                    on_point(ScopeAct::Point(n));
                }
            })
            .on_click(move |_, _, _| on_pick(ScopeAct::Pick(scope)))
            .child(div().size(px(12.5)).flex_shrink_0().when(is_shown, |d| {
                d.child(svg_icon("icons/check.svg", 12.5, th.primary))
            }))
            .child(div().flex_1().min_w_0().truncate().child(scope_name(scope, lang)))
            .child(div().flex_shrink_0().text_size(px(11.5)).text_color(th.muted_fg).child(hint))
    });
    let card = context_menu("scope-menu", 248.0, th).children(rows);
    let card = come_and_go("scope-menu-anim", is_gone, -4.0, card);
    Some(div().absolute().left(px(8.0)).top(px(44.0 + 37.0)).child(card).into_any_element())
}

/// That nothing changed in this scope, and where there is something.
fn no_changes(p: &FilesPanelProps<'_>) -> Div {
    let (th, lang, snap) = (p.theme, p.lang, p.snap);
    let since = snap.when.get(&snap.scope).map(|at| match lang {
        Lang::Zh => format!("从 {} 开始到现在。", clock(*at)),
        _ => format!("Since {}.", clock(*at)),
    });
    let title = match snap.scope {
        Scope::Turn => tr(lang, "No changes in this turn", "这一轮没有改动"),
        Scope::Uncommitted => tr(lang, "No uncommitted changes", "没有未提交的改动"),
        Scope::Session => tr(lang, "No changes in this session", "这个会话没有改动"),
    };
    let hint = tr(lang, "Files this session edits show up here.", "这个会话改动的文件会显示在这里。");
    let hint = since.unwrap_or_else(|| hint.to_string());
    let nearby = snap.nearby.iter().map(|(scope, count)| {
        let files = if *count == 1 { "file" } else { "files" };
        let label = match (scope, lang) {
            (Scope::Turn, Lang::Zh) => format!("看这一轮改动的 {count} 个文件"),
            (Scope::Uncommitted, Lang::Zh) => format!("看未提交的 {count} 个文件"),
            (Scope::Session, Lang::Zh) => format!("看整个会话改动的 {count} 个文件"),
            (Scope::Turn, _) => format!("Show {count} {files} changed in this turn"),
            (Scope::Uncommitted, _) => format!("Show {count} uncommitted {files}"),
            (Scope::Session, _) => format!("Show {count} {files} changed in the whole session"),
        };
        let (on, scope) = (p.scope.on.clone(), *scope);
        div()
            .key(SharedString::from(format!("scope-nearby-{scope:?}")))
            .h(px(26.0))
            .px(px(9.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .cursor(CursorStyle::PointingHand)
            .text_size(px(12.0))
            .text_color(th.primary)
            .hover(move |s| s.bg(th.hover))
            .active(|s| s.opacity(0.76))
            .on_click(move |_, _, _| on(ScopeAct::Pick(scope)))
            .child(label)
    });
    let nearby = (!snap.nearby.is_empty())
        .then(|| div().mt(px(4.0)).flex().flex_col().items_center().gap(px(2.0)).children(nearby));
    empty_state("icons/file-diff.svg", title, hint, th).children(nearby)
}

fn elsewhere_state(p: &FilesPanelProps<'_>) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    centered(empty_state(
        "icons/folder.svg",
        tr(lang, "On another computer", "在另一台电脑上"),
        tr(
            lang,
            "Files and changes of this session can't be shown here yet.",
            "暂时还不能在这里查看这个会话的文件和改动。",
        ),
        th,
    ))
}

fn render_changes(p: &FilesPanelProps<'_>) -> AnyElement {
    if p.snap.elsewhere {
        return elsewhere_state(p);
    }
    let (th, lang) = (p.theme, p.lang);
    if let Some(page) = p.review.page {
        return p.review.page(page, &p.scroll, th, lang);
    }
    let is_there = |path: &Path| p.snap.changes().any(|change| change.path == path);
    let lost = p.review.elsewhere(is_there, p.can_review).files();
    let changes = || p.snap.repos.iter().flat_map(|repo| &repo.changes);
    let viewed = changes().filter(|change| p.review.is_viewed(change)).count();
    let has_scopes = !p.snap.when.is_empty();
    let can_finish = p.can_review && (p.snap.change_count() > 0 || !p.review.draft.is_empty());
    let toolbar = p.review.toolbar(
        Toolbar {
            scope: has_scopes.then(|| scope_button(p)),
            viewed,
            files: p.snap.change_count(),
            can_finish,
            is_narrow: p.width < 380.0,
        },
        th,
        lang,
    );
    let finish = p.review.finish_form(p.width, th, lang).filter(|_| can_finish);
    if p.snap.repos.is_empty() && lost.is_empty() {
        let empty = centered(if p.snap.no_git {
            empty_state(
                "icons/file-diff.svg",
                tr(lang, "Not a Git repository", "不在 Git 仓库中"),
                tr(
                    lang,
                    "Changes show up once this session edits files in one.",
                    "这个会话改动仓库里的文件后，会显示在这里。",
                ),
                th,
            )
        } else {
            no_changes(p)
        });
        let has_toolbar = can_finish || has_scopes || !p.review.history.is_empty();
        return div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .when(has_toolbar, |d| d.child(toolbar))
            .child(empty)
            .children(finish)
            .into_any_element();
    }
    let groups = p.snap.repos.iter().map(|repo| {
        let (added, removed) = repo
            .changes
            .iter()
            .fold((0, 0), |(a, r), c| (a + c.added, r + c.removed));
        div()
            .w_full()
            .flex()
            .flex_col()
            .pb(px(6.0))
            .child(
                div()
                    .h(px(30.0))
                    .px(px(12.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_size(px(11.0))
                    .text_color(th.muted_fg)
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(th.fg_secondary)
                            .child(repo.name.clone()),
                    )
                    .child(svg_icon("icons/git-branch.svg", 11.0, th.muted_fg))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(repo.branch.clone()),
                    )
                    .child(counts(added, removed, th)),
            )
            .children(repo.notes.iter().enumerate().map(|(n, said)| {
                let text = note_text(said, p.snap.scope, lang);
                let said = div().key(SharedString::from(format!("chg-note-{n}"))).child(noted(text, th));
                div().px(px(12.0)).pb(px(8.0)).child(said)
            }))
            .children(repo.changes.iter().map(|c| render_change(c, p)))
            .when(repo.more > 0, |d| {
                d.child(
                    div()
                        .px(px(14.0))
                        .py(px(6.0))
                        .text_size(px(11.0))
                        .text_color(th.muted_fg)
                        .child(if lang == Lang::Zh {
                            format!("还有 {} 个文件", repo.more)
                        } else {
                            format!("{} more files", repo.more)
                        }),
                )
            })
            .children(render_of_others(repo, p))
    });
    let lost = lost.into_iter().map(|(file, placed)| {
        let head = div()
            .w_full()
            .h(px(FILE_HEAD_H))
            .px(px(12.0))
            .flex()
            .items_center()
            .bg(head_ground(th))
            .border_b_1()
            .border_color(th.border)
            .child(path_label(file, th));
        let content = framed(th).child(head).children(placed.lost(&p.review, &p.scroll, th, lang));
        div().w_full().px(px(BOX_MARGIN)).pb(px(BOX_MARGIN)).child(content)
    });
    let on = |act: ReviewAct| {
        let on = p.review.on.clone();
        Arc::new(move || on(act.clone()))
    };
    let selection_bar = render_selection_bar(
        p.selection_bar,
        &p.scroll,
        vec![SelectionAction {
            id: "diff-sel-comment",
            icon: "icons/message-square.svg",
            label: tr(lang, "Comment", "评论"),
            run: on(ReviewAct::Comment),
        }],
        th,
    );
    let list = div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(selection_surface(Surface::Changes, p.scroll.clone(), || {}))
        .child(
            div()
                .id("insp-changes")
                .track_scroll(&p.scroll)
                .flex_1()
                .min_h_0()
                .py(px(4.0))
                .overflow_y_scroll()
                .when(p.scope.is_loading, |d| d.opacity(0.5))
                .children(groups)
                .children(lost)
                .children(selection_bar),
        );
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(toolbar)
        .child(list)
        .children(finish)
        .into_any_element()
}

fn render_tree(p: &FilesPanelProps<'_>) -> AnyElement {
    if p.snap.elsewhere {
        return elsewhere_state(p);
    }
    let (th, lang) = (p.theme, p.lang);
    if p.snap.files.is_empty() {
        return centered(empty_state(
            "icons/folder.svg",
            tr(lang, "Empty folder", "空文件夹"),
            tr(lang, "There is nothing here to show.", "这里没有可显示的文件。"),
            th,
        ));
    }
    let rows = p.snap.files.iter().map(|f| {
        let (is_dir, path) = (f.is_dir, f.path.clone());
        let (on_dir, on_file) = (p.cb.on_toggle_dir.clone(), p.cb.on_open_file.clone());
        let key = f.path.to_string_lossy();
        div()
            .key(SharedString::from(format!("ws-{key}")))
            .h(px(27.0))
            .mx(px(6.0))
            .pl(px(8.0 + f.depth as f32 * 14.0))
            .pr(px(8.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(th.hover))
            .active(|s| s.opacity(0.76))
            .on_click(move |_, _, _| {
                if is_dir {
                    on_dir(path.clone());
                } else {
                    on_file(Some(path.clone()));
                }
            })
            .child(if is_dir {
                rotating_chevron(
                    SharedString::from(format!("ws-chev-{key}")),
                    p.expanded_dirs.contains(&f.path),
                    10.5,
                    with_alpha(th.muted_fg, 0.7),
                )
            } else {
                div().size(px(10.5)).flex_shrink_0().into_any_element()
            })
            .child(svg_icon(
                if is_dir {
                    "icons/folder.svg"
                } else {
                    "icons/file-text.svg"
                },
                13.0,
                with_alpha(th.muted_fg, if is_dir { 0.95 } else { 0.65 }),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(12.5))
                    .text_color(if is_dir { th.fg } else { with_alpha(th.fg, 0.84) })
                    .child(f.name.clone()),
            )
    });
    div()
        .id("insp-files")
        .flex_1()
        .min_h_0()
        .py(px(6.0))
        .overflow_y_scroll()
        .children(rows)
        .into_any_element()
}

fn render_open_file(file: &OpenFile, p: &FilesPanelProps<'_>) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    let full = file.path.to_string_lossy().into_owned();
    let name = file
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (on_back, on_copy) = (p.cb.on_open_file.clone(), p.cb.on_copy_path.clone());
    let (copied, opened) = (full.clone(), full.clone());
    let bar = div()
        .h(px(36.0))
        .px(px(8.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(icon_btn(
            "file-back",
            "icons/chevron-left.svg",
            tr(lang, "Back to files", "返回文件列表"),
            None,
            th,
            move || on_back(None),
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.fg)
                .child(name),
        )
        .child(icon_btn(
            "file-copy",
            "icons/copy.svg",
            tr(lang, "Copy path", "复制路径"),
            None,
            th,
            move || on_copy(copied.clone()),
        ))
        .child(icon_btn(
            "file-open",
            "icons/external-link.svg",
            tr(lang, "Open in default app", "用默认应用打开"),
            None,
            th,
            move || opening::open(Kind::File, &opened),
        ));
    let body = match &file.body {
        FileBody::Code(rows) => {
            let rows = rows.clone();
            uniform_list(
                SharedString::from(format!("file-{full}")),
                rows.len(),
                move |range, _, _| {
                    range
                        .map(|i| render_code_row(&rows[i], 11.0, false, th))
                        .collect::<Vec<_>>()
                },
            )
            .flex_1()
            .min_h_0()
            .w_full()
            .into_any_element()
        }
        FileBody::Image => div()
            .flex_1()
            .min_h_0()
            .w_full()
            .p(px(14.0))
            .child(
                img(file.path.clone())
                    .size_full()
                    .object_fit(ObjectFit::ScaleDown),
            )
            .into_any_element(),
        FileBody::Other => centered(empty_state(
            "icons/file-text.svg",
            tr(lang, "Can't show this file", "无法显示此文件"),
            tr(
                lang,
                "It is not text, or larger than 1 MB.",
                "它不是文本，或超过 1 MB。",
            ),
            th,
        )),
    };
    slide_page_entrance(
        SharedString::from(format!("file-page-{full}")),
        1.0,
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(bar)
            .child(body),
    )
}

pub fn render_files_panel(p: FilesPanelProps<'_>) -> Div {
    let (th, lang) = (p.theme, p.lang);
    let on_switch = p.cb.on_switch_tab.clone();
    let item = |id: &'static str, label: &'static str| SegmentedItem {
        id: id.into(),
        icon: None,
        label: Some(label.into()),
        tooltip: None,
    };
    let on_refresh = p.cb.on_refresh.clone();
    let header = div()
        .h(px(44.0))
        .flex_shrink_0()
        .pl(px(10.0))
        // The button that folds the panel lies over the end.
        .pr(px(44.0))
        .flex()
        .items_center()
        .gap(px(2.0))
        .window_control_area(gpui::WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |ev, window, _| {
            if ev.click_count == 2 {
                window.titlebar_double_click();
            }
        })
        .child(segmented_pill_control(
            "insp-tab-thumb",
            TABS.iter()
                .map(|tab| match tab {
                    InspectorTab::Changes => item("insp-tab-changes", tr(lang, "Changes", "改动")),
                    InspectorTab::Files => item("insp-tab-files", tr(lang, "Files", "文件")),
                    InspectorTab::Browser => item("insp-tab-browser", tr(lang, "Browser", "浏览器")),
                })
                .collect(),
            TABS.iter().position(|t| *t == p.tab).unwrap_or(0),
            64.0,
            26.0,
            th,
            Arc::new(move |i| on_switch(TABS[i])),
        ))
        .child(div().flex_1())
        .when(p.tab != InspectorTab::Browser, |d| {
            d.child(icon_btn(
                "insp-refresh",
                "icons/refresh-cw.svg",
                tr(lang, "Refresh", "刷新"),
                None,
                th,
                move || on_refresh(),
            ))
        });

    let body = match p.tab {
        InspectorTab::Changes => render_changes(&p),
        InspectorTab::Files => match &p.snap.file {
            Some(file) => render_open_file(file, &p),
            None => render_tree(&p),
        },
        InspectorTab::Browser => div()
            .flex_1()
            .min_h_0()
            .w_full()
            .children(p.browser.clone())
            .into_any_element(),
    };

    let on_resize = p.cb.on_start_resize.clone();
    div()
        .relative()
        .w(px(p.width))
        .h_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(header)
        .child(body)
        .children(Some(&p).filter(|p| p.tab == InspectorTab::Changes).and_then(render_scope_menu))
        .child(
            div()
                .key("insp-resize-handle")
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(-2.0))
                .w(px(6.0))
                .cursor(CursorStyle::ResizeLeftRight)
                .hover(move |s| s.bg(with_alpha(th.primary, 0.35)))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    on_resize();
                }),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("karas_panel_{tag}_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn tree_lists_folders_first_skips_build_output_and_opens_only_what_is_expanded() {
        let root = temp_dir("tree");
        for f in [".git/HEAD", "target/x", "README.md", "alpha/a", "src/lib.rs", "src/in/deep"] {
            write(root.join(f), "x\n");
        }
        let names = |expanded: &[&str]| {
            let mut out = Vec::new();
            let expanded = expanded.iter().map(|d| root.join(d)).collect();
            collect_tree(&root, 0, &expanded, &mut out);
            out.into_iter().map(|f| (f.name, f.depth)).collect::<Vec<_>>()
        };
        let row = |name: &str, depth| (name.to_string(), depth);
        assert_eq!(names(&[]), [row("alpha", 0), row("src", 0), row("README.md", 0)]);
        assert_eq!(
            names(&["src"]),
            [
                row("alpha", 0),
                row("src", 0),
                row("in", 1),
                row("lib.rs", 1),
                row("README.md", 0)
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn diff_rows_carry_line_numbers_of_their_own_side() {
        let rows = parse_diff(
            "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -10,3 +12,3 @@ fn main() {\n a\n-old\n+new\n b\n",
        );
        let got: Vec<_> = rows
            .iter()
            .map(|r| (r.kind, r.old, r.number, r.text.as_ref()))
            .collect();
        assert_eq!(
            got,
            [
                (RowKind::Gap, None, None, "fn main() {"),
                (RowKind::Context, Some(10), Some(12), "a"),
                (RowKind::Removed, None, Some(11), "old"),
                (RowKind::Added, None, Some(13), "new"),
                (RowKind::Context, Some(12), Some(14), "b"),
            ]
        );
    }

    #[test]
    fn a_selection_takes_in_every_row_it_has_something_of() {
        let rows = parse_diff("@@ -1,2 +1,2 @@\n ab\n-\n+cd\n@@ -9 +9 @@\n ef\n");
        // `ab\n\ncd\nef`, with a gap before the last.
        assert_eq!(rows_in_text(&rows).map(|(i, _)| i).collect::<Vec<_>>(), [0, 1, 2, 4]);
        let picked = |at: Range<usize>| selected_rows(&rows, &at).unwrap();
        assert_eq!(picked(1..2), 0..=0);
        // Ending where a row begins has nothing of it.
        assert_eq!(picked(0..4), 0..=1);
        assert_eq!(picked(1..5), 0..=2);
        assert_eq!(picked(4..9), 2..=4);
    }
}
