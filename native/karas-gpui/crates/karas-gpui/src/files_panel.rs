//! Right-side collapsible Files & Git Changes Inspector Dock for Karas GPUI.
//! Displays live `git status --porcelain` + unified `git diff` with colored `+/-` hunks
//! and a workspace file browser with quick text preview / reveal-in-Finder.

use std::path::{Path, PathBuf};
use std::process::Command;

use gpui::{
    AnyElement, CursorStyle, Div, FontWeight, SharedString, div, prelude::*, px,
};
use karas_core::i18n::{Lang, tr};

use crate::components::svg_icon;
use crate::macos_chrome::open_external_path;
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
    pub selected_path: Option<String>,
    pub preview_lines: Vec<String>,
    pub preview_is_diff: bool,
}

pub fn load_inspector_snapshot(cwd: &str, selected_path: Option<&str>, tab: InspectorTab) -> InspectorSnapshot {
    let mut snap = InspectorSnapshot {
        cwd: cwd.to_string(),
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

    // 2. Collect top-level workspace files (skipping .git / node_modules / target).
    if let Ok(rd) = std::fs::read_dir(root) {
        let mut entries: Vec<FileEntry> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                if matches!(name.as_str(), ".git" | "node_modules" | "target" | ".DS_Store") {
                    return None;
                }
                let meta = e.metadata().ok()?;
                Some(FileEntry {
                    name,
                    path: e.path(),
                    is_dir: meta.is_dir(),
                    size: meta.len(),
                })
            })
            .collect();
        entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        entries.truncate(120);
        snap.files = entries;
    }

    // 3. Load preview (diff or file excerpt) for selected path.
    let target = selected_path.map(str::to_string).or_else(|| {
        if tab == InspectorTab::Changes {
            snap.changes.first().map(|c| c.path.clone())
        } else {
            snap.files.iter().find(|f| !f.is_dir).map(|f| f.name.clone())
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

pub fn render_files_panel<FSelect, FTab, FRefresh, FClose>(
    snap: &InspectorSnapshot,
    tab: InspectorTab,
    lang: Lang,
    th: KarasTheme,
    on_select_path: FSelect,
    on_switch_tab: FTab,
    on_refresh: FRefresh,
    on_close: FClose,
) -> Div
where
    FSelect: Fn(String) + Clone + 'static,
    FTab: Fn(InspectorTab) + Clone + 'static,
    FRefresh: Fn() + 'static,
    FClose: Fn() + 'static,
{
    let panel_bg = th.card;
    let on_tab_changes = on_switch_tab.clone();
    let on_tab_files = on_switch_tab;

    let tab_btn = |id: &'static str, label: &'static str, active: bool| {
        div()
            .id(id)
            .px(px(10.0))
            .py(px(4.0))
            .rounded(px(7.0))
            .cursor(CursorStyle::PointingHand)
            .text_size(px(12.0))
            .font_weight(if active { FontWeight::MEDIUM } else { FontWeight::NORMAL })
            .bg(if active { th.selected } else { gpui::hsla(0.0, 0.0, 0.0, 0.0) })
            .text_color(if active { th.fg } else { th.muted_fg })
            .hover(move |s| s.bg(th.hover).text_color(th.fg))
            .child(label)
    };

    let header = div()
        .h(px(44.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .justify_between()
        .border_b_1()
        .border_color(with_alpha(th.divider, 0.55))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(3.0))
                .child(
                    tab_btn(
                        "insp-tab-changes",
                        tr(lang, "Changes", "变更"),
                        tab == InspectorTab::Changes,
                    )
                    .on_click(move |_, _, _| on_tab_changes(InspectorTab::Changes)),
                )
                .child(
                    tab_btn(
                        "insp-tab-files",
                        tr(lang, "Files", "文件"),
                        tab == InspectorTab::Files,
                    )
                    .on_click(move |_, _, _| on_tab_files(InspectorTab::Files)),
                ),
        )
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
                    let selected = snap.selected_path.as_deref() == Some(f.name.as_str());
                    let name_clone = f.name.clone();
                    let full_str = f.path.to_string_lossy().to_string();
                    let is_dir = f.is_dir;
                    let cb = on_select_path.clone();
                    list_items.push(
                        div()
                            .id(SharedString::from(format!("ws-file-{idx}")))
                            .px(px(10.0))
                            .py(px(5.0))
                            .mx(px(6.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .gap(px(7.0))
                            .cursor(CursorStyle::PointingHand)
                            .bg(if selected { th.selected } else { gpui::hsla(0.0, 0.0, 0.0, 0.0) })
                            .hover(move |s| s.bg(th.hover))
                            .on_click(move |_, _, _| {
                                if is_dir {
                                    open_external_path(&full_str);
                                } else {
                                    cb(name_clone.clone());
                                }
                            })
                            .child(svg_icon(
                                if f.is_dir { "icons/folder.svg" } else { "icons/file-text.svg" },
                                13.0,
                                if f.is_dir { th.primary } else { th.muted_fg },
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
    let full_selected = snap
        .selected_path
        .as_ref()
        .map(|rel| Path::new(&snap.cwd).join(rel).to_string_lossy().to_string());

    let mut preview_rows: Vec<AnyElement> = Vec::with_capacity(snap.preview_lines.len());
    for line in &snap.preview_lines {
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
            .px(px(10.0))
            .py(px(1.0))
            .text_size(px(11.0))
            .font_family("JetBrainsMono Nerd Font Mono")
            .text_color(fg)
            .whitespace_nowrap()
            .child(if line.is_empty() { " ".to_string() } else { line.clone() });
        if let Some(b) = bg {
            row = row.bg(b);
        }
        preview_rows.push(row.into_any_element());
    }

    div()
        .w(px(320.0))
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
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.fg)
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(preview_title),
                )
                .when_some(full_selected, |d, full| {
                    d.child(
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
}
