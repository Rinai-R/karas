//! The panel beside the conversation: changes, files and the browser.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, Focusable, Window, prelude::*};

use super::KarasApp;
use crate::chat::open_state::resolve_open;
use crate::content::chat_selection::clear_change_selection;
use crate::inspector::browser::BrowserPane;
use crate::inspector::changes::{History, InspectorRequest, load_diff, load_inspector_snapshot};
use crate::inspector::files_panel::{
    CodeRow, InspectorTab, PickedLines, change_key, code_key, same_lines,
};

impl KarasApp {
    /// The panel's width: wide enough for a page, but never squeezing the conversation away.
    pub(super) fn inspector_w(&self, window: &Window) -> f32 {
        let gap = (self.cfg.pane_gap as f32).min(16.0);
        let sidebar = if self.sidebar_open {
            (self.cfg.sidebar.width as f32).clamp(210.0, 380.0) + gap
        } else {
            0.0
        };
        let room = f32::from(window.viewport_size().width) - gap * 3.0 - sidebar - 380.0;
        self.inspector_width.clamp(300.0, room.clamp(300.0, 1100.0))
    }

    /// Makes the browser when it is first shown, and gives the keyboard back when it is hidden.
    pub(super) fn sync_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.inspector_open
            && self.inspector_tab == InspectorTab::Browser
            && !self.topics.is_shown();
        match &self.browser {
            None if shown => {
                let (theme, lang) = (self.theme, self.lang);
                let browser = cx.new(|cx| BrowserPane::new(theme, lang, window, cx));
                let hear = |app: &mut Self, browser: &_, event: &_, window: &mut Window, cx: &mut Context<Self>| {
                    app.hear_browser(browser, event, window, cx);
                };
                cx.subscribe_in(&browser, window, hear).detach();
                self.browser = Some(browser);
            }
            Some(browser) if !shown && browser.read(cx).holds_keys(window, cx) => {
                let composer = self.composer_input.read(cx).focus_handle(cx);
                window.focus(&composer, cx);
            }
            _ => {}
        }
        if let Some(browser) = self.browser.clone() {
            self.sync_page_notes(&browser, shown, cx);
        }
    }

    /// Picks the lines of a change to write about, as the mouse is dragged over their numbers.
    pub(super) fn pick_lines(&mut self, path: PathBuf, row: usize, begins: bool, cx: &mut Context<Self>) {
        if begins {
            self.picked = Some(PickedLines { path, from: row, to: row });
        } else if let Some(picked) = self.picked.as_mut().filter(|r| r.path == path && r.to != row) {
            picked.to = row;
        } else {
            return;
        }
        cx.notify();
    }

    /// What was picked or selected in the change of `path` may be other lines now.
    fn forget_lines(&mut self, path: &Path) {
        self.picked.take_if(|picked| picked.path == path);
        clear_change_selection(Some(&code_key(path)));
    }

    pub(super) fn set_diff_open(&mut self, path: PathBuf, open: bool, cx: &mut Context<Self>) {
        self.inspector_diffs_open
            .insert(change_key(&path), (open, Instant::now()));
        if !open {
            self.forget_lines(&path);
        }
        cx.notify();
        if !open || self.inspector_snap.diffs.contains_key(&path) {
            return;
        }
        // The line that the changes of others are folded into has no diff of its own.
        if !self.inspector_snap.changes().any(|change| change.path == path) {
            return;
        }
        let (seq, dark) = (self.inspector_seq, self.theme.dark);
        let (between, starts) = (self.inspector_snap.between(&path), self.starts.clone());
        cx.spawn(async move |this, cx| {
            let (path, rows) = cx
                .background_executor()
                .spawn(async move {
                    let rows = load_diff(&between, starts.snapshots(), &path, dark);
                    (path, rows)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.inspector_seq == seq {
                    app.reviews.follow_code(&path, &[&rows]);
                    app.inspector_snap.diffs.insert(path, Arc::new(rows));
                    cx.notify();
                } else {
                    // A refresh began meanwhile without knowing of this diff.
                    app.inspector_stale = true;
                }
            });
        })
        .detach();
    }

    /// Reads the panel again after the conversation moved on, but not on every line of it.
    pub(super) fn refresh_stale_inspector(&mut self, cx: &mut Context<Self>) {
        let every = Duration::from_secs(if self.inspector_open { 2 } else { 15 });
        if self.inspector_stale && self.inspector_loaded_at.is_none_or(|at| at.elapsed() >= every) {
            self.refresh_inspector(cx);
        }
    }

    /// Runs git and walks the directory in the background; only the latest result counts.
    pub(super) fn refresh_inspector(&mut self, cx: &mut Context<Self>) {
        self.refresh_inspector_then(|_, _| {}, cx);
    }

    /// As [`Self::refresh_inspector`], and does `then` with what was read, unless that is read
    /// again before it is there.
    pub(super) fn refresh_inspector_then(
        &mut self,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        // The files of a session on another machine can't be looked at from here.
        let elsewhere = self.active_pane().is_some_and(|p| p.machine().is_some());
        let cwd = match self.active_pane() {
            Some(pane) => pane.local_folder().unwrap_or_default().to_string(),
            None => self.start_folder(),
        };
        let cwd = PathBuf::from(cwd);
        let history = self.active_pane().filter(|pane| pane.has_agent()).map(|pane| History {
            pane: pane.clone(),
            starts: self.starts.clone(),
            transcripts: self.transcripts.clone(),
        });
        let request = InspectorRequest {
            elsewhere,
            history,
            commented: self.reviews.commented(),
            open_diffs: self
                .inspector_diffs_open
                .iter()
                .filter(|(_, (open, _))| *open)
                .map(|(path, _)| PathBuf::from(path))
                .collect(),
            open_file: self.inspector_file.clone(),
            viewed: self.active_pane_id.iter().flat_map(|id| self.reviews.viewed(id)).cloned().collect(),
            expanded_dirs: self.inspector_expanded_dirs.clone(),
            dark: self.theme.dark,
            cwd,
        };
        self.inspector_stale = false;
        self.inspector_loaded_at = Some(Instant::now());
        self.inspector_seq += 1;
        let (seq, starts) = (self.inspector_seq, self.starts.clone());
        cx.spawn(async move |this, cx| {
            let mut snap = cx
                .background_executor()
                .spawn(async move { load_inspector_snapshot(&request, starts.snapshots()) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.inspector_seq == seq {
                    let same_scope = app.inspector_snap.scope == snap.scope;
                    // Diffs still folding away keep their rows until they are gone.
                    for (path, rows) in std::mem::take(&mut app.inspector_snap.diffs) {
                        if !snap.diffs.get(&path).is_some_and(|now| same_lines(now, &rows)) {
                            app.forget_lines(&path);
                        }
                        let key = change_key(&path);
                        if same_scope && resolve_open(&app.inspector_diffs_open, &key, false).1 {
                            snap.diffs.entry(path).or_insert(rows);
                        }
                    }
                    let commented = snap.beyond.keys().chain(snap.diffs.keys());
                    for path in commented.collect::<HashSet<_>>() {
                        let beyond = snap.beyond.get(path).into_iter().flatten();
                        // What a comment was written on tells best what was added and removed.
                        let all: Vec<&[CodeRow]> =
                            beyond.chain(snap.diffs.get(path)).map(|rows| rows.as_slice()).collect();
                        app.reviews.follow_code(path, &all);
                    }
                    if let Some(pane) = &app.active_pane_id {
                        app.reviews.follow_files(pane, &snap);
                    }
                    app.inspector_snap = snap;
                    app.scopes.picked = None;
                    then(app, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
