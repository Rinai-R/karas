//! Right-side collapsible Files & Git Changes Inspector Dock for Karas GPUI.
//! Displays live `git status --porcelain` + unified `git diff` with colored `+/-` hunks
//! and a workspace file browser with quick text preview / reveal-in-Finder.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use gpui::{
    AnyElement, CursorStyle, Div, FontWeight, MouseButton, SharedString, div, prelude::*, px,
};
use karas_core::i18n::{Lang, tr};

use crate::components::svg_icon;
use crate::macos_chrome::open_external_path;
use crate::motion::{SegmentedItem, rotating_chevron, segmented_pill_control, tooltip_view};
use crate::theme::{KarasTheme, with_alpha};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorTab {
    #[default]
    Changes,
    Files,
}

#[derive(Debug, Clone)]
pub struct GitChangeEntry {
    pub status: String,
    pub path: String,
    pub added: usize,
    pub removed: usize,
}

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub rel_path: String,
    pub depth: usize,
    pub is_dir: bool,
    #[allow(dead_code)]
    pub size: u64,
}

#[derive(Debug, Clone, Default)]
pub struct InspectorSnapshot {
    pub cwd: String,
    pub branch: String,
    pub changes: Vec<GitChangeEntry>,
    pub files: Vec<FileEntry>,
    #[allow(dead_code)]
    pub expanded_dirs: HashSet<PathBuf>,
    pub selected_path: Option<String>,
    pub preview_lines: Vec<String>,
    pub preview_is_diff: bool,
}

const MAX_TREE_DEPTH: usize = 6;
const MAX_TREE_ENTRIES: usize = 400;

fn should_skip_tree_entry(name: &str) -> bool {
    matches!(
        name,
        ".git" | "node_modules" | "target" | ".DS_Store" | "dist"
    )
}

fn collect_workspace_tree(
    root: &Path,
    dir: &Path,
    depth: usize,
    expanded_dirs: &HashSet<PathBuf>,
    out: &mut Vec<FileEntry>,
) {
    if depth > MAX_TREE_DEPTH || out.len() >= MAX_TREE_ENTRIES {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<FileEntry> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if should_skip_tree_entry(&name) {
                return None;
            }
            let path = e.path();
            let meta = e.metadata().ok()?;
            let rel_path = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            Some(FileEntry {
                name,
                path,
                rel_path,
                depth,
                is_dir: meta.is_dir(),
                size: meta.len(),
            })
        })
        .collect();
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });

    for entry in entries {
        if out.len() >= MAX_TREE_ENTRIES {
            break;
        }
        let recurse =
            entry.is_dir && depth < MAX_TREE_DEPTH && expanded_dirs.contains(&entry.path);
        let child_dir = entry.path.clone();
        out.push(entry);
        if recurse {
            collect_workspace_tree(root, &child_dir, depth + 1, expanded_dirs, out);
        }
    }
}

pub fn load_inspector_snapshot(
    cwd: &str,
    selected_path: Option<&str>,
    tab: InspectorTab,
    expanded_dirs: &HashSet<PathBuf>,
) -> InspectorSnapshot {
    let mut snap = InspectorSnapshot {
        cwd: cwd.to_string(),
        expanded_dirs: expanded_dirs.clone(),
        selected_path: selected_path.map(str::to_string),
        ..Default::default()
    };
    if cwd.trim().is_empty() {
        return snap;
    }
    let root = Path::new(cwd);
    if !root.exists() {
        return snap;
    }
    snap.branch = karas_core::transcript::git_branch_of(root);
    // Resolve git repository root because `git status --porcelain` emits repo-root-relative paths.
    let git_root = Command::new("git")
        .args(["-C", cwd, "rev-parse", "--show-toplevel"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| cwd.to_string());

    // 1. Collect git status + numstat from the git toplevel so relative paths match consistently.
    if let Ok(out) = Command::new("git")
        .args(["-C", &git_root, "status", "--porcelain=v1", "-uall"])
        .output()
        && out.status.success()
    {
        let stdout = String::from_utf8_lossy(&out.stdout);
        let mut stats_map = std::collections::HashMap::<String, (usize, usize)>::new();
        if let Ok(ns) = Command::new("git")
            .args(["-C", &git_root, "diff", "HEAD", "--numstat"])
            .output()
            && ns.status.success()
        {
            for line in String::from_utf8_lossy(&ns.stdout).lines() {
                let mut parts = line.split('\t');
                if let (Some(a), Some(r), Some(p)) = (parts.next(), parts.next(), parts.next()) {
                    let add = a.parse::<usize>().unwrap_or(0);
                    let rem = r.parse::<usize>().unwrap_or(0);
                    stats_map.insert(p.to_string(), (add, rem));
                }
            }
        }
        for line in stdout.lines().take(120) {
            if line.len() < 4 {
                continue;
            }
            let st = line[..2].trim().to_string();
            let raw_path = line[3..].trim();
            let path = raw_path
                .split(" -> ")
                .last()
                .unwrap_or(raw_path)
                .trim_matches('"')
                .to_string();
            let (added, removed) = stats_map.get(&path).copied().unwrap_or((0, 0));
            snap.changes.push(GitChangeEntry {
                status: if st.is_empty() { "M".to_string() } else { st },
                path,
                added,
                removed,
            });
        }
    }

    // 2. Recursively collect workspace file tree honoring expanded directories (up to depth 6).
    collect_workspace_tree(root, root, 0, expanded_dirs, &mut snap.files);

    // 3. Load preview (diff or file excerpt) for selected path.
    let target = selected_path.map(str::to_string).or_else(|| {
        if tab == InspectorTab::Changes {
            snap.changes.first().map(|c| c.path.clone())
        } else {
            snap.files.iter().find(|f| !f.is_dir).map(|f| f.rel_path.clone())
        }
    });
    if let Some(rel) = target {
        snap.selected_path = Some(rel.clone());
        if tab == InspectorTab::Changes {
            let diff_out = Command::new("git")
                .args(["-C", &git_root, "diff", "HEAD", "--no-color", "--", &rel])
                .output()
                .ok()
                .filter(|o| o.status.success() && !o.stdout.is_empty())
                .or_else(|| {
                    Command::new("git")
                        .args(["-C", &git_root, "diff", "--no-color", "--", &rel])
                        .output()
                        .ok()
                        .filter(|o| o.status.success() && !o.stdout.is_empty())
                })
                .map(|o| String::from_utf8_lossy(&o.stdout).to_string());
            if let Some(diff) = diff_out {
                snap.preview_is_diff = true;
                snap.preview_lines = diff.lines().take(200).map(str::to_string).collect();
                return snap;
            }
        }
        let full = if tab == InspectorTab::Changes {
            Path::new(&git_root).join(&rel)
        } else {
            root.join(&rel)
        };
        if full.is_file()
            && let Ok(raw) = std::fs::read(&full)
        {
            let slice = &raw[..raw.len().min(24 * 1024)];
            let txt = String::from_utf8_lossy(slice);
            snap.preview_is_diff = false;
            snap.preview_lines = txt.lines().take(160).map(str::to_string).collect();
        }
    }

    snap
}

#[allow(clippy::too_many_arguments)]
pub fn render_files_panel<FSelect, FToggleDir, FCopyPath, FTab, FRefresh, FClose, FResize>(
    snap: &InspectorSnapshot,
    tab: InspectorTab,
    expanded_dirs: &HashSet<PathBuf>,
    width_px: f32,
    lang: Lang,
    th: KarasTheme,
    on_select_path: FSelect,
    on_toggle_dir: FToggleDir,
    on_copy_path: FCopyPath,
    on_switch_tab: FTab,
    on_refresh: FRefresh,
    on_close: FClose,
    on_start_resize: FResize,
) -> Div
where
    FSelect: Fn(String) + Clone + 'static,
    FToggleDir: Fn(PathBuf) + Clone + 'static,
    FCopyPath: Fn(String) + Clone + 'static,
    FTab: Fn(InspectorTab) + Clone + 'static,
    FRefresh: Fn() + 'static,
    FClose: Fn() + 'static,
    FResize: Fn() + 'static,
{
    let panel_bg = th.card;
    let on_pick_tab = Arc::new(move |idx: usize| {
        let next = if idx == 0 {
            InspectorTab::Changes
        } else {
            InspectorTab::Files
        };
        on_switch_tab(next);
    });

    let header = div()
        .h(px(44.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .justify_between()
        .border_b_1()
        .border_color(with_alpha(th.divider, 0.55))
        .child(segmented_pill_control(
            "insp-tab-thumb",
            vec![
                SegmentedItem {
                    id: "insp-tab-changes",
                    icon: None,
                    label: Some(SharedString::from(tr(lang, "Changes", "变更"))),
                    tooltip: Some((
                        SharedString::from(tr(lang, "Git changes & diffs", "Git 变更与差异")),
                        None,
                    )),
                },
                SegmentedItem {
                    id: "insp-tab-files",
                    icon: None,
                    label: Some(SharedString::from(tr(lang, "Files", "文件"))),
                    tooltip: Some((
                        SharedString::from(tr(lang, "Workspace file tree", "工作区文件树")),
                        Some("⌘P"),
                    )),
                },
            ],
            if tab == InspectorTab::Changes { 0 } else { 1 },
            68.0,
            26.0,
            th,
            on_pick_tab,
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .child(
                    div()
                        .id("insp-refresh")
                        .size(px(28.0))
                        .rounded(px(7.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.bg(th.hover))
                        .active(|s| s.opacity(0.68))
                        .tooltip(tooltip_view(tr(lang, "Refresh", "刷新"), None, th))
                        .on_click(move |_, _, _| on_refresh())
                        .child(svg_icon("icons/refresh-cw.svg", 14.0, th.muted_fg)),
                )
                .child(
                    div()
                        .id("insp-close")
                        .size(px(28.0))
                        .rounded(px(7.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.bg(th.hover))
                        .active(|s| s.opacity(0.68))
                        .tooltip(tooltip_view(
                            tr(lang, "Close inspector", "关闭侧栏面板"),
                            Some("⌘⇧I"),
                            th,
                        ))
                        .on_click(move |_, _, _| on_close())
                        .child(svg_icon("icons/x.svg", 14.5, th.muted_fg)),
                ),
        );
    let mut list_items: Vec<AnyElement> = Vec::new();
    match tab {
        InspectorTab::Changes => {
            if snap.changes.is_empty() {
                list_items.push(
                    div()
                        .px(px(12.0))
                        .py(px(18.0))
                        .text_size(px(12.0))
                        .text_color(th.muted_fg)
                        .child(tr(lang, "Working tree clean", "工作区干净，暂无未提交变更"))
                        .into_any_element(),
                );
            } else {
                for (idx, item) in snap.changes.iter().enumerate() {
                    let selected = snap.selected_path.as_deref() == Some(item.path.as_str());
                    let path_clone = item.path.clone();
                    let cb = on_select_path.clone();
                    let badge_color = match item.status.as_str() {
                        "?" | "??" | "A" => th.success,
                        "D" => th.danger,
                        _ => th.warning,
                    };
                    list_items.push(
                        div()
                            .id(SharedString::from(format!("git-chg-{idx}")))
                            .px(px(10.0))
                            .py(px(6.0))
                            .mx(px(6.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .cursor(CursorStyle::PointingHand)
                            .bg(if selected { th.selected } else { gpui::hsla(0.0, 0.0, 0.0, 0.0) })
                            .hover(move |s| s.bg(th.hover))
                            .on_click(move |_, _, _| cb(path_clone.clone()))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(7.0))
                                    .min_w_0()
                                    .flex_1()
                                    .child(
                                        div()
                                            .w(px(16.0))
                                            .text_size(px(10.5))
                                            .font_weight(FontWeight::BOLD)
                                            .font_family("JetBrainsMono Nerd Font Mono")
                                            .text_color(badge_color)
                                            .child(item.status.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(th.fg)
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .whitespace_nowrap()
                                            .child(item.path.clone()),
                                    ),
                            )
                            .when(item.added > 0 || item.removed > 0, |d| {
                                d.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .text_size(px(10.5))
                                        .font_family("JetBrainsMono Nerd Font Mono")
                                        .when(item.added > 0, |s| {
                                            s.child(div().text_color(th.success).child(format!("+{}", item.added)))
                                        })
                                        .when(item.removed > 0, |s| {
                                            s.child(div().text_color(th.danger).child(format!("-{}", item.removed)))
                                        }),
                                )
                            })
                            .into_any_element(),
                    );
                }
            }
        }
        InspectorTab::Files => {
            if snap.files.is_empty() {
                list_items.push(
                    div()
                        .px(px(12.0))
                        .py(px(18.0))
                        .text_size(px(12.0))
                        .text_color(th.muted_fg)
                        .child(tr(lang, "No workspace folder", "无可用工作区目录"))
                        .into_any_element(),
                );
            } else {
                for (idx, f) in snap.files.iter().enumerate() {
                    let selected =
                        !f.is_dir && snap.selected_path.as_deref() == Some(f.rel_path.as_str());
                    let is_dir = f.is_dir;
                    let is_expanded = is_dir && expanded_dirs.contains(&f.path);
                    let dir_path = f.path.clone();
                    let rel_clone = f.rel_path.clone();
                    let select_cb = on_select_path.clone();
                    let toggle_cb = on_toggle_dir.clone();
                    let indent_px = 8.0 + (f.depth as f32) * 14.0;
                    list_items.push(
                        div()
                            .id(SharedString::from(format!("ws-file-{idx}")))
                            .pl(px(indent_px))
                            .pr(px(10.0))
                            .py(px(5.0))
                            .mx(px(6.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .cursor(CursorStyle::PointingHand)
                            .bg(if selected {
                                th.selected
                            } else {
                                gpui::hsla(0.0, 0.0, 0.0, 0.0)
                            })
                            .hover(move |s| s.bg(th.hover))
                            .on_click(move |_, _, _| {
                                if is_dir {
                                    toggle_cb(dir_path.clone());
                                } else {
                                    select_cb(rel_clone.clone());
                                }
                            })
                            .child(if is_dir {
                                div()
                                    .w(px(12.0))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(rotating_chevron(
                                        SharedString::from(format!("ws-dir-chev-{idx}")),
                                        is_expanded,
                                        11.0,
                                        th.muted_fg,
                                    ))
                            } else {
                                div().w(px(12.0)).flex_shrink_0()
                            })
                            .child(svg_icon(
                                if is_dir {
                                    "icons/folder.svg"
                                } else {
                                    "icons/file-text.svg"
                                },
                                13.0,
                                if is_dir { th.primary } else { th.muted_fg },
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(12.0))
                                    .text_color(th.fg)
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(f.name.clone()),
                            )
                            .into_any_element(),
                    );
                }
            }
        }
    }

    let preview_title = snap
        .selected_path
        .clone()
        .unwrap_or_else(|| tr(lang, "Preview", "预览").to_string());
    let selected_actions = snap.selected_path.as_ref().map(|rel| {
        let full = Path::new(&snap.cwd).join(rel).to_string_lossy().to_string();
        (rel.clone(), full)
    });

    let mut preview_rows: Vec<AnyElement> = Vec::with_capacity(snap.preview_lines.len());
    for (idx, line) in snap.preview_lines.iter().enumerate() {
        let (bg, fg) = if snap.preview_is_diff {
            if line.starts_with('+') && !line.starts_with("+++") {
                (Some(with_alpha(th.success, 0.14)), th.success)
            } else if line.starts_with('-') && !line.starts_with("---") {
                (Some(with_alpha(th.danger, 0.14)), th.danger)
            } else if line.starts_with("@@") {
                (Some(with_alpha(th.primary, 0.12)), th.primary)
            } else {
                (None, th.muted_fg)
            }
        } else {
            (None, th.fg)
        };
        let mut row = div()
            .flex()
            .items_start()
            .px(px(6.0))
            .py(px(1.0))
            .text_size(px(11.0))
            .font_family("JetBrainsMono Nerd Font Mono")
            .child(
                div()
                    .w(px(30.0))
                    .flex_shrink_0()
                    .pr(px(8.0))
                    .text_right()
                    .text_size(px(10.0))
                    .text_color(with_alpha(th.muted_fg, 0.6))
                    .child(format!("{}", idx + 1)),
            )
            .child(
                div()
                    .text_color(fg)
                    .whitespace_nowrap()
                    .child(if line.is_empty() {
                        " ".to_string()
                    } else {
                        line.clone()
                    }),
            );
        if let Some(b) = bg {
            row = row.bg(b);
        }
        preview_rows.push(row.into_any_element());
    }

    let resize_handle = div()
        .id("insp-resize-handle")
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(-2.0))
        .w(px(5.0))
        .cursor(CursorStyle::ResizeLeftRight)
        .hover(move |s| s.bg(with_alpha(th.primary, 0.35)))
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            on_start_resize();
        });

    div()
        .relative()
        .w(px(width_px))
        .flex_shrink_0()
        .h_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(panel_bg)
        .border_l_1()
        .border_color(with_alpha(th.divider, 0.55))
        .child(header)
        .child(
            div()
                .id("insp-list-scroll")
                .h(px(210.0))
                .py(px(6.0))
                .overflow_y_scroll()
                .border_b_1()
                .border_color(with_alpha(th.divider, 0.55))
                .children(list_items),
        )
        .child(
            div()
                .px(px(12.0))
                .py(px(7.0))
                .flex()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(th.divider)
                .bg(th.muted)
                .gap(px(6.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.fg)
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(preview_title),
                )
                .when_some(selected_actions, |d, (rel, full)| {
                    let copy_cb = on_copy_path.clone();
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .flex_shrink_0()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .id("insp-copy-path")
                                    .px(px(5.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(3.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .text_size(px(10.5))
                                    .text_color(th.muted_fg)
                                    .hover(move |s| s.bg(th.hover).text_color(th.fg))
                                    .on_click(move |_, _, _| copy_cb(rel.clone()))
                                    .child(svg_icon("icons/copy.svg", 11.0, th.muted_fg))
                                    .child(tr(lang, "Copy", "复制")),
                            )
                            .child(
                                div()
                                    .id("insp-open-ext")
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .text_size(px(10.5))
                                    .text_color(th.muted_fg)
                                    .hover(move |s| s.bg(th.hover).text_color(th.fg))
                                    .on_click(move |_, _, _| open_external_path(&full))
                                    .child(tr(lang, "Open", "打开")),
                            ),
                    )
                }),
        )
        .child(
            div()
                .id("insp-preview-scroll")
                .flex_1()
                .min_h_0()
                .py(px(6.0))
                .overflow_y_scroll()
                .bg(th.code_bg)
                .children(preview_rows),
        )
        .child(resize_handle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_workspace(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "karas_files_panel_{tag}_{}_{}",
            std::process::id(),
            nanos
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn nested_directory_expansion_skips_ignored_and_respects_expanded_dirs() {
        let root = make_temp_workspace("nested");
        std::fs::create_dir_all(root.join(".git/objects")).unwrap();
        std::fs::create_dir_all(root.join("target/debug")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
        std::fs::create_dir_all(root.join("dist")).unwrap();
        std::fs::create_dir_all(root.join("src/nested")).unwrap();
        std::fs::create_dir_all(root.join("alpha")).unwrap();
        std::fs::write(root.join(".DS_Store"), b"junk").unwrap();
        std::fs::write(root.join("README.md"), b"# Karas\nline 2\n").unwrap();
        std::fs::write(root.join("alpha/a.txt"), b"a").unwrap();
        std::fs::write(root.join("src/lib.rs"), b"pub fn hi() {}\n").unwrap();
        std::fs::write(root.join("src/nested/deep.rs"), b"// deep\n").unwrap();

        // 1. Collapsed by default: only top-level non-ignored entries appear, dirs first.
        let empty_expanded = HashSet::new();
        let snap = load_inspector_snapshot(
            root.to_str().unwrap(),
            None,
            InspectorTab::Files,
            &empty_expanded,
        );
        let rels: Vec<(&str, usize, bool)> = snap
            .files
            .iter()
            .map(|f| (f.rel_path.as_str(), f.depth, f.is_dir))
            .collect();
        assert_eq!(
            rels,
            vec![
                ("alpha", 0, true),
                ("src", 0, true),
                ("README.md", 0, false),
            ]
        );

        // 2. Expand only `src` (not `alpha`, not `src/nested`): children of `src` appear at depth 1.
        let mut expanded = HashSet::new();
        expanded.insert(root.join("src"));
        let snap = load_inspector_snapshot(
            root.to_str().unwrap(),
            Some("src/lib.rs"),
            InspectorTab::Files,
            &expanded,
        );
        let rels: Vec<(&str, usize, bool)> = snap
            .files
            .iter()
            .map(|f| (f.rel_path.as_str(), f.depth, f.is_dir))
            .collect();
        assert_eq!(
            rels,
            vec![
                ("alpha", 0, true),
                ("src", 0, true),
                ("src/nested", 1, true),
                ("src/lib.rs", 1, false),
                ("README.md", 0, false),
            ]
        );
        assert_eq!(snap.selected_path.as_deref(), Some("src/lib.rs"));
        assert_eq!(snap.preview_lines, vec!["pub fn hi() {}"]);

        // 3. Also expand `src/nested`: depth 2 file appears cleanly.
        expanded.insert(root.join("src/nested"));
        let snap = load_inspector_snapshot(
            root.to_str().unwrap(),
            Some("src/nested/deep.rs"),
            InspectorTab::Files,
            &expanded,
        );
        let rels: Vec<(&str, usize, bool)> = snap
            .files
            .iter()
            .map(|f| (f.rel_path.as_str(), f.depth, f.is_dir))
            .collect();
        assert_eq!(
            rels,
            vec![
                ("alpha", 0, true),
                ("src", 0, true),
                ("src/nested", 1, true),
                ("src/nested/deep.rs", 2, false),
                ("src/lib.rs", 1, false),
                ("README.md", 0, false),
            ]
        );
        assert_eq!(snap.preview_lines, vec!["// deep"]);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn nested_directory_expansion_respects_max_depth_cap() {
        let root = make_temp_workspace("depth");
        let mut cur = root.clone();
        let mut expanded = HashSet::new();
        for level in 0..=8 {
            cur = cur.join(format!("d{level}"));
            std::fs::create_dir_all(&cur).unwrap();
            expanded.insert(cur.clone());
        }
        std::fs::write(cur.join("leaf.txt"), b"leaf").unwrap();

        let snap = load_inspector_snapshot(
            root.to_str().unwrap(),
            None,
            InspectorTab::Files,
            &expanded,
        );
        let max_seen_depth = snap.files.iter().map(|f| f.depth).max().unwrap_or(0);
        assert_eq!(max_seen_depth, MAX_TREE_DEPTH);
        assert!(!snap.files.iter().any(|f| f.name == "leaf.txt"));

        let _ = std::fs::remove_dir_all(&root);
    }
}
