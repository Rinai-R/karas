//! The panel beside the conversation: uncommitted changes, the workspace's files, and a browser.
//!
//! Changes come from every repository the session edited files in, not only the one it was started
//! in, and unfold to their diff in place. A file opened from the tree takes the whole panel.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use gpui::{
    AnyElement, CursorStyle, Div, Entity, FontWeight, HighlightStyle, MouseButton, ObjectFit,
    SharedString, StyledText, div, img, prelude::*, px, uniform_list,
};
use karas_core::i18n::{Lang, tr};
use karas_core::transcript::{ChatItem, ChatItemKind, ToolCall, ToolKind};

use crate::mark::Key;
use crate::browser::BrowserPane;
use crate::chat_view::{OpenState, resolve_open};
use crate::components::svg_icon;
use crate::macos_chrome::open_external_path;
use crate::markdown::{MONO_FONT, highlight_code_syntect};
use crate::motion::{
    Reveal, SegmentedItem, rotating_chevron, segmented_pill_control, slide_page_entrance,
    tooltip_view,
};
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
    pub number: Option<usize>,
    pub text: SharedString,
    pub marks: Marks,
    /// The part of a changed line that differs from what it replaced or became.
    pub changed: Range<usize>,
}

impl CodeRow {
    pub fn new(kind: RowKind, number: Option<usize>, text: &str) -> Self {
        Self { kind, number, text: text.to_string().into(), marks: Marks::new(), changed: 0..0 }
    }
}

/// The lines of a change being picked to write about, by where the drag began and is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    pub path: PathBuf,
    pub from: usize,
    pub to: usize,
}

impl Review {
    pub fn rows(&self) -> std::ops::RangeInclusive<usize> {
        self.from.min(self.to)..=self.from.max(self.to)
    }
}

/// The picked `rows` of the file `name`, quoted with where they are. `None` without a line.
pub fn review_block(name: &str, rows: &[CodeRow]) -> Option<String> {
    let rows: Vec<&CodeRow> = rows.iter().filter(|r| r.kind != RowKind::Gap).collect();
    // The file as it is now has other numbers than what was removed from it.
    let is_there = rows.iter().any(|r| r.kind != RowKind::Removed);
    let numbers = || {
        rows.iter().filter(|r| !is_there || r.kind != RowKind::Removed).filter_map(|r| r.number)
    };
    let (first, last) = (numbers().min()?, numbers().max()?);
    let lines = if first == last { first.to_string() } else { format!("{first}-{last}") };
    let removed = if is_there { "" } else { " (removed)" };
    let changed = rows.iter().any(|r| r.kind != RowKind::Context);
    let mut block = format!("{name}:{lines}{removed}");
    for row in rows {
        let sign = match row.kind {
            _ if !changed => "",
            RowKind::Added => "+",
            RowKind::Removed => "-",
            _ => " ",
        };
        block.push_str(format!("\n> {sign}{}", row.text).trim_end());
    }
    Some(block)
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

fn syntax_of(path: &Path) -> String {
    // Some files, such as a Makefile, are known by their whole name.
    let ext = path
        .extension()
        .or(path.file_name())
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "ts" | "tsx" | "jsx" | "mjs" | "cjs" | "mts" | "cts" => "js".to_string(),
        "jsonc" => "json".to_string(),
        "zsh" => "sh".to_string(),
        _ => ext,
    }
}

/// Whether the code begins within a comment, going by a line that only ends one.
fn begins_in_comment(code: &str, syntax: &str) -> bool {
    let has_blocks = [
        "rs", "js", "go", "c", "h", "cc", "cpp", "hpp", "m", "mm", "cs", "java", "scala", "php", "css",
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
    for (range, style) in highlight_code_syntect(&code, syntax, dark) {
        // One that goes on over several lines colours each of them.
        while at < starts.len() && starts[at] < range.end {
            let (row, from) = (&mut rows[at], starts[at]);
            let start = range.start.max(from) - from;
            let end = (range.end - from).min(row.text.len());
            if start < end {
                row.marks.push((start..end, style));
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
        old += usize::from(kind != RowKind::Added);
        new += usize::from(kind != RowKind::Removed);
        rows.push(CodeRow::new(kind, Some(number), line.get(1..).unwrap_or_default()));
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
    pub on_review: Arc<dyn Fn(PathBuf, usize, bool) + 'static>,
}

pub struct FilesPanelProps<'a> {
    pub snap: &'a InspectorSnapshot,
    pub tab: InspectorTab,
    pub expanded_dirs: &'a HashSet<PathBuf>,
    pub open_diffs: &'a OpenState,
    pub review: Option<&'a Review>,
    /// There is an agent to write to about a change.
    pub can_review: bool,
    pub browser: Option<Entity<BrowserPane>>,
    pub width: f32,
    pub lang: Lang,
    pub theme: KarasTheme,
    pub cb: FilesPanelCallbacks,
}

const ROW_H: f32 = 30.0;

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

pub fn render_code_row(row: &CodeRow, size: f32, wrap: bool, th: KarasTheme) -> Div {
    if row.kind == RowKind::Gap {
        return div()
            .w_full()
            .h(px(22.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .bg(with_alpha(th.fg, 0.03))
            .text_size(px(10.5))
            .text_color(with_alpha(th.muted_fg, 0.75))
            .child("⋯")
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(row.text.clone()),
            );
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
    div()
        .w_full()
        .flex()
        .items_start()
        .text_size(px(size))
        .line_height(px(size + 7.0))
        .font_family(MONO_FONT)
        .when_some(tint, |d, c| d.bg(with_alpha(c, if th.dark { 0.11 } else { 0.10 })))
        .child(
            div()
                .w(px(42.0))
                .pr(px(10.0))
                .flex_shrink_0()
                .text_right()
                .text_size(px(size - 1.0))
                .text_color(match tint {
                    Some(c) => with_alpha(c, 0.75),
                    None => with_alpha(th.muted_fg, 0.45),
                })
                // Without a number the sign says which side it is on.
                .children(row.number.map(|n| n.to_string()).or(match row.kind {
                    RowKind::Added => Some("+".to_string()),
                    RowKind::Removed => Some("-".to_string()),
                    _ => None,
                })),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pr(px(10.0))
                .text_color(with_alpha(th.fg, 0.88))
                .when(!wrap, |d| d.whitespace_nowrap())
                .child(text),
        )
}

/// A row of a change. Its number is where it is picked to write about, dragged over for more.
fn render_change_row(
    change: &GitChange,
    key: &str,
    i: usize,
    row: &CodeRow,
    p: &FilesPanelProps<'_>,
) -> Div {
    let th = p.theme;
    let line = div().relative().w_full().child(render_code_row(row, 11.0, true, th));
    if !p.can_review {
        return line;
    }
    let review = p.review.filter(|r| r.path == change.path);
    let picked = review.is_some_and(|r| r.rows().contains(&i));
    let (begin, extend) = (p.cb.on_review.clone(), p.cb.on_review.clone());
    let (begin_at, extend_at) = (change.path.clone(), change.path.clone());
    line.when(review.is_some(), |d| {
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
                .border_color(th.primary)
                .bg(with_alpha(th.primary, 0.16)),
        )
    })
    .when(row.kind != RowKind::Gap, |d| {
        d.child(
            div()
                .key(SharedString::from(format!("chg-line-{key}-{i}")))
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(px(38.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(with_alpha(th.primary, 0.22)))
                .tooltip(tooltip_view(
                    tr(p.lang, "Click or drag to comment", "点击或拖选行号，写意见"),
                    None,
                    th,
                ))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    // The click would take the keyboard from the composer it is about to go to.
                    window.prevent_default();
                    cx.stop_propagation();
                    begin(begin_at.clone(), i, true);
                }),
        )
    })
}

fn render_change(change: &GitChange, p: &FilesPanelProps<'_>) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    let key = change_key(&change.path);
    let (open, mounted) = resolve_open(p.open_diffs, &key, false);
    let (dir, name) = change.rel.rsplit_once('/').unwrap_or(("", &change.rel));
    let status_color = match change.status {
        'A' => th.success,
        'D' => th.danger,
        _ => th.warning,
    };

    let body = mounted
        .then(|| p.snap.diffs.get(&change.path))
        .flatten()
        .map(|rows| {
            let (on_copy, rel) = (p.cb.on_copy_path.clone(), change.rel.clone());
            let full = change.path.to_string_lossy().into_owned();
            div()
                .w_full()
                .pb(px(8.0))
                .child(
                    div()
                        .h(px(28.0))
                        .pl(px(12.0))
                        .pr(px(8.0))
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_size(px(11.0))
                                .text_color(with_alpha(th.muted_fg, 0.8))
                                .child(change.rel.clone()),
                        )
                        .child(icon_btn(
                            format!("chg-copy-{key}"),
                            "icons/copy.svg",
                            tr(lang, "Copy path", "复制路径"),
                            None,
                            th,
                            move || on_copy(rel.clone()),
                        ))
                        .when(change.status != 'D', |d| {
                            d.child(icon_btn(
                                format!("chg-open-{key}"),
                                "icons/external-link.svg",
                                tr(lang, "Open in default app", "用默认应用打开"),
                                None,
                                th,
                                move || open_external_path(&full),
                            ))
                        }),
                )
                .when(rows.is_empty(), |d| {
                    d.child(
                        div()
                            .px(px(12.0))
                            .text_size(px(11.5))
                            .text_color(th.muted_fg)
                            .child(tr(lang, "Not a text file", "不是文本文件")),
                    )
                })
                .children(rows.iter().take(MAX_DIFF_ROWS).enumerate().map(|(i, row)| {
                    render_change_row(change, &key, i, row, p)
                }))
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
    div()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .key(SharedString::from(format!("chg-{key}")))
                .h(px(ROW_H))
                .mx(px(6.0))
                .px(px(8.0))
                .rounded(px(7.0))
                .flex()
                .items_center()
                .gap(px(7.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .active(|s| s.opacity(0.76))
                .on_click(move |_, _, _| on_set(path.clone(), !open))
                .child(rotating_chevron(
                    SharedString::from(format!("chg-chev-{key}")),
                    open,
                    10.5,
                    with_alpha(th.muted_fg, 0.7),
                ))
                .child(
                    div()
                        .flex_shrink_0()
                        .max_w(px((p.width * 0.55).max(120.0)))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(12.5))
                        .text_color(th.fg)
                        .when(change.status == 'D', |d| {
                            d.line_through().text_color(th.muted_fg)
                        })
                        .child(name.to_string()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(11.0))
                        .text_color(with_alpha(th.muted_fg, 0.6))
                        .child(dir.to_string()),
                )
                .child(counts(change.added, change.removed, th))
                .child(
                    div()
                        .w(px(10.0))
                        .flex_shrink_0()
                        .text_center()
                        .text_size(px(10.5))
                        .font_family(MONO_FONT)
                        .text_color(status_color)
                        .child(change.status.to_string()),
                ),
        )
        .child(Reveal::new(
            SharedString::from(format!("chg-body-{key}")),
            open,
            body,
        ))
        .into_any_element()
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
    if p.snap.repos.is_empty() {
        return centered(if p.snap.no_git {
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
            .pb(px(10.0))
            .child(
                div()
                    .h(px(30.0))
                    .pl(px(14.0))
                    .pr(px(31.0))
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
    div()
        .id("insp-changes")
        .flex_1()
        .min_h_0()
        .py(px(4.0))
        .overflow_y_scroll()
        .children(groups)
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
            .map(|r| (r.kind, r.number, r.text.as_ref()))
            .collect();
        assert_eq!(
            got,
            [
                (RowKind::Gap, None, "fn main() {"),
                (RowKind::Context, Some(12), "a"),
                (RowKind::Removed, Some(11), "old"),
                (RowKind::Added, Some(13), "new"),
                (RowKind::Context, Some(14), "b"),
            ]
        );
    }

    #[test]
    fn picked_lines_are_quoted_with_where_they_are() {
        let rows = parse_diff(
            "--- a/f\n+++ b/f\n@@ -10,4 +12,4 @@\n a\n-old\n-  older\n+new\n \n",
        );
        let quoted = |from: usize, to: usize| review_block("src/f.rs", &rows[from..=to]);
        assert_eq!(quoted(1, 5).unwrap(), "src/f.rs:12-14\n>  a\n> -old\n> -  older\n> +new\n>");
        assert_eq!(quoted(2, 3).unwrap(), "src/f.rs:11-12 (removed)\n> -old\n> -  older");
        assert_eq!(quoted(1, 1).unwrap(), "src/f.rs:12\n> a");
        assert_eq!(quoted(0, 0), None);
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
