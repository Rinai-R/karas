//! The panel beside the conversation: uncommitted changes, the workspace's files, and a browser.
//!
//! Changes come from every repository the session edited files in, not only the one it was started
//! in, and unfold to their diff in place. A file opened from the tree takes the whole panel.

use std::collections::{HashMap, HashSet};
use std::ops::{Range, RangeInclusive};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, CursorStyle, Div, Element, ElementId, Entity, FontWeight,
    GlobalElementId, HighlightStyle, Hsla, InspectorElementId, LayoutId, MouseButton, ObjectFit,
    Pixels, Position, ScrollHandle, SharedString, Style, StyledText, TextLayout, Window, div, fill,
    img, point, prelude::*, px, relative, uniform_list,
};
use karas_core::i18n::{Lang, tr};
use karas_core::transcript::{ChatItem, ChatItemKind, ToolCall, ToolKind};

use crate::mark::Key;
use crate::browser::BrowserPane;
use crate::chat_selection::{
    NUMBER_GAP, Part, PartLine, Surface, digit_width, selectable_parts, selected_change,
    selection_surface,
};
use crate::chat_view::{OpenState, resolve_open};
use crate::components::svg_icon;
use crate::macos_chrome::open_external_path;
use crate::markdown::{MONO_FONT, highlight_code_syntect_cached};
use crate::motion::{
    Reveal, SegmentedItem, rotating_chevron, segmented_pill_control, slide_page_entrance,
    tooltip_view,
};
use crate::review_view::{Placed, ReviewAct, ReviewProps, framed, head_ground};
use crate::side_chat::{SelectionAction, render_selection_bar};
use crate::theme::{KarasTheme, with_alpha};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorTab {
    #[default]
    Changes,
    Files,
    Browser,
}

const TABS: [InspectorTab; 3] = [
    InspectorTab::Changes,
    InspectorTab::Files,
    InspectorTab::Browser,
];

pub type Marks = Vec<(Range<usize>, HighlightStyle)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitChange {
    /// `M`, `A`, `D`, …; `A` for files git doesn't track yet.
    pub status: char,
    pub path: PathBuf,
    /// Relative to the repository.
    pub rel: String,
    pub added: usize,
    pub removed: usize,
}

#[derive(Debug, Clone, Default)]
pub struct RepoChanges {
    pub name: String,
    pub branch: String,
    pub changes: Vec<GitChange>,
    /// How many more there are than `changes` lists.
    pub more: usize,
}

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

#[derive(Debug, Clone, Default)]
pub struct InspectorSnapshot {
    /// The session is on another machine, whose files can't be looked at from here.
    pub elsewhere: bool,
    /// None of the session's folders is in a git repository.
    pub no_git: bool,
    pub repos: Vec<RepoChanges>,
    pub files: Vec<FileEntry>,
    pub diffs: HashMap<PathBuf, Arc<Vec<CodeRow>>>,
    pub file: Option<OpenFile>,
    /// The [`file_print`] of the files that were looked at.
    pub prints: HashMap<PathBuf, u64>,
}

impl InspectorSnapshot {
    pub fn change_count(&self) -> usize {
        self.repos.iter().map(|r| r.changes.len() + r.more).sum()
    }
}

/// What to load, gathered on the main thread.
#[derive(Default)]
pub struct InspectorRequest {
    pub elsewhere: bool,
    pub cwd: PathBuf,
    /// Files the session edited, latest first.
    pub touched: Vec<PathBuf>,
    pub open_diffs: Vec<PathBuf>,
    pub open_file: Option<PathBuf>,
    pub viewed: Vec<PathBuf>,
    pub expanded_dirs: HashSet<PathBuf>,
    pub dark: bool,
}

const MAX_TREE_DEPTH: usize = 6;
const MAX_TREE_ENTRIES: usize = 400;
const MAX_CHANGES: usize = 120;
const MAX_DIFF_ROWS: usize = 400;
const MAX_FILE_BYTES: usize = 1024 * 1024;
const MAX_FILE_ROWS: usize = 8000;

/// The files an edit names, in its input's order.
pub fn edited_files(tool: &ToolCall) -> Vec<&str> {
    let named = ["file_path", "path"]
        .iter()
        .filter_map(|k| tool.input.get(k)?.as_str());
    // Patches name their files on lines of their own.
    let patched = ["input", "patch"]
        .iter()
        .filter_map(|k| tool.input.get(k)?.as_str())
        .flat_map(str::lines)
        .filter_map(|line| {
            line.strip_prefix('[')
                .and_then(|l| l.strip_suffix(']')?.rsplit_once('#'))
                .map(|(path, _)| path)
                .or_else(|| line.strip_prefix("*** Update File: "))
                .or_else(|| line.strip_prefix("*** Add File: "))
        });
    let mut out = Vec::new();
    for path in named.chain(patched).map(str::trim) {
        if !path.is_empty() && !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

/// Files the session's edits name, latest first.
pub fn touched_files(items: &[ChatItem], cwd: &Path) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items.iter().rev() {
        let ChatItemKind::Tool(tool) = &item.kind else {
            continue;
        };
        if tool.kind() != ToolKind::Edit {
            continue;
        }
        for raw in edited_files(tool) {
            if raw.contains("://") {
                continue;
            }
            let path = cwd.join(raw);
            if seen.insert(path.clone()) {
                out.push(path);
            }
        }
    }
    out
}

fn repo_root(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .find(|dir| dir.join(".git").exists())
        .map(Path::to_path_buf)
}

fn git(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new("git").arg("-C").arg(root).args(args).output().ok()?;
    out.status.success().then_some(out.stdout)
}

fn load_changes(root: &Path) -> RepoChanges {
    let mut repo = RepoChanges {
        name: root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        branch: karas_core::transcript::git_branch_of(root),
        ..Default::default()
    };
    let Some(status) = git(root, &["status", "--porcelain=v1", "-z", "-uall", "--no-renames"])
    else {
        return repo;
    };
    let counts: HashMap<String, (usize, usize)> =
        git(root, &["diff", "HEAD", "--numstat", "-z", "--no-renames"])
            .map(|out| {
                String::from_utf8_lossy(&out)
                    .split('\0')
                    .filter_map(|line| {
                        let mut parts = line.splitn(3, '\t');
                        let added = parts.next()?.parse().unwrap_or(0);
                        let removed = parts.next()?.parse().unwrap_or(0);
                        Some((parts.next()?.to_string(), (added, removed)))
                    })
                    .collect()
            })
            .unwrap_or_default();
    let status = String::from_utf8_lossy(&status);
    let entries: Vec<&str> = status.split('\0').filter(|e| e.len() > 3).collect();
    repo.more = entries.len().saturating_sub(MAX_CHANGES);
    for entry in entries.into_iter().take(MAX_CHANGES) {
        let (code, rel) = (&entry[..2], &entry[3..]);
        let path = root.join(rel);
        let untracked = code == "??";
        let (added, removed) = if untracked {
            (read_text(&path).map_or(0, |t| t.lines().count()), 0)
        } else {
            counts.get(rel).copied().unwrap_or_default()
        };
        repo.changes.push(GitChange {
            status: if untracked {
                'A'
            } else {
                code.trim().chars().next().unwrap_or('M')
            },
            rel: rel.to_string(),
            path,
            added,
            removed,
        });
    }
    repo
}

/// The file as text, unless it is too big or not text.
fn read_text(path: &Path) -> Option<String> {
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

fn parse_diff(diff: &str) -> Vec<CodeRow> {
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

/// What was changed in this file since the last commit. Empty for what isn't text.
pub fn load_diff(path: &Path, dark: bool) -> Vec<CodeRow> {
    let Some(root) = repo_root(path) else {
        return Vec::new();
    };
    let diff = path.to_str().and_then(|p| {
        git(&root, &["diff", "HEAD", "--no-color", "--no-ext-diff", "--no-renames", "--", p])
    });
    let mut rows = match diff.filter(|d| !d.is_empty()) {
        Some(diff) => parse_diff(&String::from_utf8_lossy(&diff)),
        None => read_text(path)
            .map(|text| code_rows(&text, RowKind::Added, MAX_DIFF_ROWS + 1))
            .unwrap_or_default(),
    };
    rows.truncate(MAX_DIFF_ROWS + 1);
    highlight_rows(&mut rows, path, dark);
    rows
}

fn load_file(path: &Path, dark: bool) -> OpenFile {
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

fn collect_tree(dir: &Path, depth: usize, expanded: &HashSet<PathBuf>, out: &mut Vec<FileEntry>) {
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

pub fn load_inspector_snapshot(req: &InspectorRequest) -> InspectorSnapshot {
    if req.elsewhere {
        return InspectorSnapshot { elsewhere: true, ..Default::default() };
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    for path in req.touched.iter().chain([&req.cwd]) {
        if let Some(root) = repo_root(path)
            && !roots.contains(&root)
        {
            roots.push(root);
        }
    }
    let mut files = Vec::new();
    if req.cwd.is_dir() {
        collect_tree(&req.cwd, 0, &req.expanded_dirs, &mut files);
    }
    InspectorSnapshot {
        elsewhere: false,
        no_git: roots.is_empty(),
        repos: roots
            .iter()
            .map(|root| load_changes(root))
            .filter(|repo| !repo.changes.is_empty())
            .collect(),
        files,
        diffs: req
            .open_diffs
            .iter()
            .map(|path| (path.clone(), Arc::new(load_diff(path, req.dark))))
            .collect(),
        file: req.open_file.as_deref().map(|path| load_file(path, req.dark)),
        prints: req.viewed.iter().map(|path| (path.clone(), file_print(path))).collect(),
    }
}

/// Key of a change in the panel's `OpenState`.
pub fn change_key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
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
    /// Where the bar beside a selection is, whether that can be commented on, and whether the bar
    /// is on its way out.
    pub selection_bar: Option<(&'a ((f32, f32), bool), bool)>,
    pub review: ReviewProps<'a>,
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
    hint: &'static str,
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
                .child(hint),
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
        .font_family(MONO_FONT)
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
    pub fn of(rows: &[CodeRow], room: Option<f32>) -> Self {
        let most = rows.iter().flat_map(|row| [row.number, row.old]).flatten().max().unwrap_or(0);
        let digits = (most.checked_ilog10().unwrap_or(0) + 1).max(2);
        let number = digits as f32 * digit_width(10.0) + 12.0;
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
        .font_family(MONO_FONT)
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
    let gutter = Gutter::of(shown, Some(p.width - (BOX_MARGIN + 1.0) * 2.0));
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
        .font_family(MONO_FONT)
        .text_size(px(11.5))
        .text_color(th.fg)
        .when(at > 0, |d| d.child(folder))
        .child(part(&rel[at..]))
}

/// Marks a file as looked at, which folds it.
fn viewed_box(path: &Path, key: &str, p: &FilesPanelProps<'_>) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    let is_viewed = p.review.is_viewed(path);
    let (on, path) = (p.review.on.clone(), path.to_path_buf());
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
        .when(p.width >= 380.0, |d| d.child(tr(lang, "Viewed", "已看过")))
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
                .font_family(MONO_FONT)
                .text_color(status_color)
                .child(change.status.to_string()),
        )
        .when(change.status != 'D' && p.width >= 380.0, |d| {
            d.child(icon_btn(
                format!("chg-open-{key}"),
                "icons/external-link.svg",
                tr(lang, "Open in default app", "用默认应用打开"),
                None,
                th,
                move || open_external_path(&full),
            ))
        })
        .child(viewed_box(&change.path, &key, p));
    let content = framed(th)
        .relative()
        .child(div().h(px(FILE_HEAD_H)).flex_shrink_0())
        .child(Reveal::new(SharedString::from(format!("chg-body-{key}")), open, body))
        .child(StickyHead { head: head.into_any_element(), scroll: p.scroll.clone(), ground: th.canvas_bg });
    div().w_full().px(px(BOX_MARGIN)).pb(px(BOX_MARGIN)).child(content).into_any_element()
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
    let is_there = |path: &Path| {
        p.snap.repos.iter().any(|repo| repo.changes.iter().any(|change| change.path == path))
    };
    let lost = p.review.elsewhere(is_there, p.can_review).files();
    let changes = || p.snap.repos.iter().flat_map(|repo| &repo.changes);
    let viewed = changes().filter(|change| p.review.is_viewed(&change.path)).count();
    let can_finish = p.can_review && (p.snap.change_count() > 0 || !p.review.draft.is_empty());
    let toolbar = p.review.toolbar(viewed, p.snap.change_count(), can_finish, th, lang);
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
            empty_state(
                "icons/file-diff.svg",
                tr(lang, "No uncommitted changes", "没有未提交的改动"),
                tr(
                    lang,
                    "Files this session edits show up here.",
                    "这个会话改动的文件会显示在这里。",
                ),
                th,
            )
        });
        let has_toolbar = can_finish || !p.review.history.is_empty();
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
    let mut actions = vec![SelectionAction {
        id: "diff-sel-copy",
        icon: "icons/copy.svg",
        label: tr(lang, "Copy", "复制"),
        run: on(ReviewAct::CopySelection),
    }];
    if p.selection_bar.is_some_and(|((_, is_code), _)| *is_code) {
        let comment = SelectionAction {
            id: "diff-sel-comment",
            icon: "icons/message-square.svg",
            label: tr(lang, "Comment", "评论"),
            run: on(ReviewAct::Comment),
        };
        actions.insert(0, comment);
    }
    let selection_bar = p.selection_bar.map(|((place, _), gone)| (place, gone));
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
                .children(groups)
                .children(lost)
                .children(render_selection_bar(selection_bar, actions, th)),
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
            move || open_external_path(&opened),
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
            vec![
                item("insp-tab-changes", tr(lang, "Changes", "改动")),
                item("insp-tab-files", tr(lang, "Files", "文件")),
                item("insp-tab-browser", tr(lang, "Browser", "浏览器")),
            ],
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

    #[test]
    fn changes_come_from_repositories_the_session_edited_outside_its_folder() {
        let root = temp_dir("repos");
        let repo = root.join("worktrees/app");
        write(repo.join("src/中文 name.rs"), "one\n");
        let run = |args: &[&str]| {
            assert!(git(&repo, args).is_some(), "git {args:?}");
        };
        run(&["init", "-q"]);
        run(&["add", "."]);
        run(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "x"]);
        write(repo.join("src/中文 name.rs"), "one\ntwo\n");
        write(repo.join("new.rs"), "a\nb\n");

        let item = |input| ChatItem {
            id: "1".into(),
            time: String::new(),
            kind: ChatItemKind::Tool(ToolCall {
                id: "1".into(),
                name: "Edit".into(),
                summary: String::new(),
                input,
                result: None,
                is_error: false,
                done: true,
                ..Default::default()
            }),
        };
        let items = [item(serde_json::json!({
            "input": "[worktrees/app/new.rs#1A2B]\nPUT 1.=1:\n+a"
        }))];
        let touched = touched_files(&items, &root);
        assert_eq!(touched, [repo.join("new.rs")]);

        let snap = load_inspector_snapshot(&InspectorRequest {
            cwd: root.clone(),
            touched,
            ..Default::default()
        });
        let got: Vec<_> = snap.repos[0]
            .changes
            .iter()
            .map(|c| (c.status, c.rel.as_str(), c.added, c.removed))
            .collect();
        assert_eq!(got, [('M', "src/中文 name.rs", 1, 0), ('A', "new.rs", 2, 0)]);
        assert_eq!(load_diff(&repo.join("new.rs"), true).len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }
}
