//! The panel beside the conversation: changes, files and the browser.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, Focusable, Window, prelude::*};

use super::KarasApp;
use crate::browser::BrowserPane;
use crate::chat_view::{ActiveSurface, resolve_open};
use crate::files_panel::{
    InspectorRequest, InspectorTab, Review, change_key, load_diff, load_inspector_snapshot,
    review_block, touched_files,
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
                self.browser = Some(cx.new(|cx| BrowserPane::new(theme, lang, window, cx)));
            }
            Some(browser) if !shown && browser.read(cx).holds_keys(window, cx) => {
                let composer = self.composer_input.read(cx).focus_handle(cx);
                window.focus(&composer, cx);
            }
            _ => {}
        }
    }

    /// Picks the lines of a change to write about, as the mouse is dragged over their numbers.
    pub(super) fn pick_lines(&mut self, path: PathBuf, row: usize, begins: bool, cx: &mut Context<Self>) {
        if begins {
            self.review = Some(Review { path, from: row, to: row });
        } else if let Some(review) = self.review.as_mut().filter(|r| r.path == path && r.to != row) {
            review.to = row;
        } else {
            return;
        }
        cx.notify();
    }

    /// Quotes the picked lines in the composer, with the file and their numbers.
    pub(super) fn quote_picked_lines(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(review) = self.review.take() else { return };
        cx.notify();
        let (Some(pane), Some(rows)) =
            (self.active_pane(), self.inspector_snap.diffs.get(&review.path))
        else {
            return;
        };
        let name = review.path.strip_prefix(&pane.cwd).unwrap_or(&review.path).to_string_lossy();
        // The change may have become shorter meanwhile.
        let (first, end) = (*review.rows().start(), (review.rows().end() + 1).min(rows.len()));
        let Some(block) = rows.get(first..end).and_then(|rows| review_block(&name, rows)) else {
            return;
        };
        if self.shown_surface() == ActiveSurface::Terminal {
            // There is no composer beside a terminal of its own.
            self.switch_surface(ActiveSurface::Chat, window, cx);
        }
        self.quote_into_composer(&block, window, cx);
    }

    pub(super) fn set_diff_open(&mut self, path: PathBuf, open: bool, cx: &mut Context<Self>) {
        self.inspector_diffs_open
            .insert(change_key(&path), (open, Instant::now()));
        cx.notify();
        if !open || self.inspector_snap.diffs.contains_key(&path) {
            return;
        }
        let (seq, dark) = (self.inspector_seq, self.theme.dark);
        cx.spawn(async move |this, cx| {
            let (path, rows) = cx
                .background_executor()
                .spawn(async move {
                    let rows = load_diff(&path, dark);
                    (path, rows)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.inspector_seq == seq {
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
        // The files of a session on another machine can't be looked at from here.
        let elsewhere = self.active_pane().is_some_and(|p| p.machine().is_some());
        let cwd = match self.active_pane() {
            Some(pane) => pane.local_folder().unwrap_or_default().to_string(),
            None => self.start_folder(),
        };
        let cwd = PathBuf::from(cwd);
        let request = InspectorRequest {
            elsewhere,
            touched: touched_files(&self.feed.snapshot.items, &cwd),
            open_diffs: self
                .inspector_diffs_open
                .iter()
                .filter(|(_, (open, _))| *open)
                .map(|(path, _)| PathBuf::from(path))
                .collect(),
            open_file: self.inspector_file.clone(),
            expanded_dirs: self.inspector_expanded_dirs.clone(),
            dark: self.theme.dark,
            cwd,
        };
        self.inspector_stale = false;
        self.inspector_loaded_at = Some(Instant::now());
        self.inspector_seq += 1;
        let seq = self.inspector_seq;
        cx.spawn(async move |this, cx| {
            let mut snap = cx
                .background_executor()
                .spawn(async move { load_inspector_snapshot(&request) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.inspector_seq == seq {
                    // Diffs still folding away keep their rows until they are gone.
                    for (path, rows) in app.inspector_snap.diffs.drain() {
                        let key = change_key(&path);
                        if resolve_open(&app.inspector_diffs_open, &key, false).1 {
                            snap.diffs.entry(path).or_insert(rows);
                        }
                    }
                    app.inspector_snap = snap;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
