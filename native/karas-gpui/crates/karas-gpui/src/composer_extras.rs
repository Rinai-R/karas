//! Composer slash-command popover, `@` file mention autocomplete, prompt queue strip,
//! per-pane draft & prompt history memory, and attachment strip with local image thumbnails.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    AnyElement, CursorStyle, FontWeight, ImageSource, ObjectFit, SharedString, div,
    prelude::*, px,
};
use karas_core::i18n::{Lang, tr};
use karas_core::outbox::{Attachment, Editor, Queued, View};
use karas_core::review::Review;
use karas_core::review_drafts::{Base, NotedPicture, Outgoing};

use crate::mark::Key;
use crate::command::{Command, Def};
use crate::components::{floating, menu_row, svg_icon};
use crate::image_cache::load_local_file_image;
use crate::theme::{KarasTheme, with_alpha};

const MAX_HISTORY_PER_PANE: usize = 50;

/// Renders the calm floating slash-command completion popover above the composer.
pub fn render_slash_popover(
    matches: &[&'static Def],
    selected_idx: usize,
    th: KarasTheme,
    lang: Lang,
    on_pick: Arc<dyn Fn(Command) + 'static>,
) -> AnyElement {
    let clamped_selected = if matches.is_empty() {
        0
    } else {
        selected_idx.min(matches.len() - 1)
    };
    let mut rows = Vec::with_capacity(matches.len());
    for (idx, def) in matches.iter().enumerate() {
        let is_selected = idx == clamped_selected;
        let pick = on_pick.clone();
        let command = def.command;
        let desc = def.about(lang);
        rows.push(
            menu_row(SharedString::from(format!("slash-cmd-{idx}")), is_selected, th)
                .flex_shrink_0()
                .on_click(move |_, _, _| pick(command))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .flex_shrink_0()
                        .child(svg_icon(
                            def.icon,
                            13.5,
                            if is_selected { th.fg } else { th.muted_fg },
                        ))
                        .child(
                            div()
                                .font_family("JetBrainsMono Nerd Font Mono")
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(th.fg)
                                .child(def.slash),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_right()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(11.5))
                        .text_color(th.muted_fg)
                        .child(desc),
                )
                .into_any_element(),
        );
    }

    floating(div().id("composer-slash-popover"), 12.0, th)
        .occlude()
        .w(px(380.0))
        // All of them fit: the arrows don't scroll.
        .max_h(px(300.0))
        .overflow_y_scroll()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .mb(px(6.0))
        .p(px(5.0))
        .flex()
        .flex_col()
        .gap(px(1.0))
        .children(rows)
        .into_any_element()
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ComposerDraft {
    pub text: String,
    pub attachments: Vec<Attachment>,
    /// The pictures that have notes, in the order they are numbered.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<NotedPicture>,
    /// They were sent before and are being changed, and only what is changed goes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub follows: Option<Base>,
}

impl ComposerDraft {
    pub fn new(text: String, attachments: Vec<Attachment>) -> Self {
        Self { text, attachments, ..Self::default() }
    }

    /// What a queued message was made from. `None` for a review of code, which the panel has.
    pub fn of(queued: &Queued) -> Option<Self> {
        let attachments = queued.attachments.clone();
        if queued.extra.is_none() {
            return Some(Self::new(queued.text.clone(), attachments));
        }
        if !queued.can_change() {
            // They go on as words, with their pictures.
            let words = Review::read(&queued.text).map_or(queued.text.clone(), |notes| notes.plain());
            return Some(Self::new(words, attachments));
        }
        let sent = Outgoing::of(queued).ok().filter(|out| !out.sent.pictures.is_empty())?.sent;
        let is_drawn = |file: &Attachment| sent.review.pictures.iter().any(|p| p.sent == file.path);
        let attachments = attachments.into_iter().filter(|file| !is_drawn(file)).collect();
        Some(Self { text: sent.review.opinion, attachments, notes: sent.pictures, follows: sent.follows })
    }

    /// Forgets notes that were to be changed and are as they were sent.
    pub fn settle(&mut self) {
        if self.follows.as_ref().is_some_and(|base| base.changed(&self.notes).is_empty()) {
            self.follows = None;
            self.notes.clear();
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.attachments.is_empty() && self.notes.is_empty()
    }

    /// Adds what was written after it.
    pub fn append_draft(&mut self, mut later: Self) {
        self.append(&later.text, &later.attachments);
        if self.notes.is_empty() {
            self.follows = later.follows;
        } else if later.follows.is_some() && later.follows != self.follows {
            // Only one message can be changed at a time. The others are new ones, then.
            let marks = later.notes.iter_mut().flat_map(|picture| &mut picture.marks);
            marks.for_each(|mark| mark.number = None);
        }
        for picture in later.notes {
            match self.notes.iter_mut().find(|known| known.id == picture.id) {
                Some(known) => known.marks.extend(picture.marks),
                None => self.notes.push(picture),
            }
        }
    }

    /// All of it as words.
    pub fn plain(&self) -> String {
        let mut lines = Vec::new();
        lines.extend((!self.text.is_empty()).then(|| self.text.clone()));
        lines.extend(self.attachments.iter().map(|a| format!("@{}", a.path)));
        let mut number = 0;
        for picture in &self.notes {
            lines.push(format!("{}:", picture.name));
            for mark in &picture.marks {
                number += 1;
                lines.push(format!("{number}. {}", mark.text.trim()));
            }
        }
        lines.join("\n")
    }

    /// Adds what was written after it, as a paragraph of its own.
    pub fn append(&mut self, text: &str, attachments: &[Attachment]) {
        if !text.trim().is_empty() {
            if !self.text.is_empty() {
                self.text.push_str("\n\n");
            }
            self.text.push_str(text);
        }
        self.attachments.extend_from_slice(attachments);
    }
}

/// Per-pane composer draft preservation and Up/Down prompt history navigation.
#[derive(Debug, Clone, Default)]
pub struct ComposerMemory {
    drafts: HashMap<String, ComposerDraft>,
    history: HashMap<String, Vec<String>>,
    history_cursor: HashMap<String, usize>,
    history_scratch: HashMap<String, String>,
}

impl ComposerMemory {
    pub fn with_drafts(drafts: HashMap<String, ComposerDraft>) -> Self {
        Self { drafts, ..Default::default() }
    }

    pub fn drafts(&self) -> &HashMap<String, ComposerDraft> {
        &self.drafts
    }

    pub fn save_draft(&mut self, pane_id: &str, draft: ComposerDraft) {
        if draft.is_empty() {
            self.drafts.remove(pane_id);
        } else {
            self.drafts.insert(pane_id.to_string(), draft);
        }
    }

    pub fn take_draft(&mut self, pane_id: &str) -> ComposerDraft {
        self.drafts.remove(pane_id).unwrap_or_default()
    }
    pub fn draft_mut(&mut self, pane_id: &str) -> &mut ComposerDraft {
        self.drafts.entry(pane_id.to_string()).or_default()
    }
    #[allow(dead_code)]
    pub fn has_draft(&self, pane_id: &str) -> bool {
        self.drafts.contains_key(pane_id)
    }
    pub fn draft_pane_ids(&self) -> std::collections::HashSet<String> {
        self.drafts.keys().cloned().collect()
    }
    pub fn push_history(&mut self, pane_id: &str, prompt: String) {
        self.history_cursor.remove(pane_id);
        self.history_scratch.remove(pane_id);
        if prompt.trim().is_empty() {
            return;
        }
        let entries = self.history.entry(pane_id.to_string()).or_default();
        if entries.last().map(|s| s.as_str()) != Some(prompt.as_str()) {
            entries.push(prompt);
            if entries.len() > MAX_HISTORY_PER_PANE {
                let overflow = entries.len() - MAX_HISTORY_PER_PANE;
                entries.drain(..overflow);
            }
        }
    }

    pub fn history_prev(&mut self, pane_id: &str, current_input: &str) -> Option<String> {
        let entries = self.history.get(pane_id)?;
        if entries.is_empty() {
            return None;
        }
        match self.history_cursor.get(pane_id).copied() {
            None => {
                let idx = entries.len() - 1;
                self.history_scratch
                    .insert(pane_id.to_string(), current_input.to_string());
                self.history_cursor.insert(pane_id.to_string(), idx);
                Some(entries[idx].clone())
            }
            Some(0) => None,
            Some(cur) => {
                let next = cur.min(entries.len()).saturating_sub(1);
                self.history_cursor.insert(pane_id.to_string(), next);
                Some(entries[next].clone())
            }
        }
    }

    pub fn history_next(&mut self, pane_id: &str) -> Option<String> {
        let cur = self.history_cursor.get(pane_id).copied()?;
        let entries = self.history.get(pane_id);
        if let Some(list) = entries
            && cur + 1 < list.len()
        {
            let next = cur + 1;
            self.history_cursor.insert(pane_id.to_string(), next);
            return Some(list[next].clone());
        }
        self.history_cursor.remove(pane_id);
        Some(self.history_scratch.remove(pane_id).unwrap_or_default())
    }
}

fn is_image_attachment(att: &Attachment) -> bool {
    Path::new(&att.path)
        .extension()
        .or_else(|| Path::new(&att.name).extension())
        .and_then(|e| e.to_str())
        .map(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "gif"
            )
        })
        .unwrap_or(false)
}

/// Renders wrapping composer attachment chips with 24×24 rounded thumbnails for existing local
/// image files (falling back to a paperclip icon) and a hover-visible `×` remove button.
pub fn render_attachment_strip(
    attachments: &[Attachment],
    th: KarasTheme,
    on_remove: Arc<dyn Fn(usize) + 'static>,
) -> Option<AnyElement> {
    if attachments.is_empty() {
        return None;
    }

    let mut chips = Vec::with_capacity(attachments.len());
    for (idx, att) in attachments.iter().enumerate() {
        let cb = on_remove.clone();
        let group_name = SharedString::from(format!("att-chip-grp-{idx}"));
        let path = PathBuf::from(&att.path);
        let leading: AnyElement = if is_image_attachment(att)
            && let Some(cached) = load_local_file_image(&path)
        {
            div()
                .size(px(24.0))
                .rounded(px(5.0))
                .overflow_hidden()
                .flex_shrink_0()
                .border_1()
                .border_color(with_alpha(th.border, 0.7))
                .child(
                    gpui::img(ImageSource::Render(cached.render))
                        .size(px(24.0))
                        .rounded(px(5.0))
                        .object_fit(ObjectFit::Cover),
                )
                .into_any_element()
        } else {
            div()
                .size(px(20.0))
                .rounded(px(5.0))
                .bg(with_alpha(th.border, 0.35))
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .child(svg_icon("icons/paperclip.svg", 11.5, th.muted_fg))
                .into_any_element()
        };

        chips.push(
            div()
                .key(SharedString::from(format!("att-chip-{idx}")))
                .group(group_name.clone())
                .pl(px(6.0))
                .pr(px(5.0))
                .py(px(4.0))
                .rounded(px(8.0))
                .bg(with_alpha(th.muted, 0.85))
                .border_1()
                .border_color(with_alpha(th.border, 0.85))
                .flex()
                .items_center()
                .gap(px(6.0))
                .max_w(px(220.0))
                .child(leading)
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(11.5))
                        .text_color(th.fg)
                        .child(att.name.clone()),
                )
                .child(
                    div()
                        .key(SharedString::from(format!("att-rm-{idx}")))
                        .size(px(18.0))
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .cursor(CursorStyle::PointingHand)
                        .opacity(0.55)
                        .group_hover(group_name, |s| s.opacity(0.9))
                        .hover(move |s| s.opacity(1.0).bg(th.hover))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            cb(idx);
                        })
                        .child(svg_icon("icons/x.svg", 11.0, th.muted_fg)),
                )
                .into_any_element(),
        );
    }

    Some(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.0))
            .pb(px(8.0))
            .children(chips)
            .into_any_element(),
    )
}

/// The messages that wait for a session. `edited`: the one that is being changed in the composer.
/// `edited_review`: in the panel.
pub fn render_prompt_queue_strip(
    view: &View,
    edited: Option<&str>,
    edited_review: Option<&str>,
    th: KarasTheme,
    lang: Lang,
    on_send_now: Arc<dyn Fn(String) + 'static>,
    on_edit: Arc<dyn Fn(String) + 'static>,
    on_cancel_edit: Arc<dyn Fn() + 'static>,
    on_cancel_review: Arc<dyn Fn() + 'static>,
    on_remove: Arc<dyn Fn(String) + 'static>,
    on_resume: Arc<dyn Fn() + 'static>,
) -> Option<AnyElement> {
    let (queue, held) = (&view.waiting, view.held);
    if queue.is_empty() {
        return None;
    }

    let header_label = match (held, lang) {
        (true, Lang::Zh) => format!("已暂停 ({})", queue.len()),
        (true, _) => format!("Paused ({})", queue.len()),
        (_, Lang::Zh) => format!("排队中 ({})", queue.len()),
        _ => format!("Queued ({})", queue.len()),
    };

    let mut rows = Vec::with_capacity(queue.len());
    for (idx, item) in queue.iter().enumerate() {
        let is_edited_review = edited_review == Some(item.id.as_str());
        let is_edited = is_edited_review || edited == Some(item.id.as_str());
        let elsewhere = view.edited.iter().any(|(id, by)| *id == item.id && *by == Editor::Phone);
        let (send_cb, send_id) = (on_send_now.clone(), item.id.clone());
        let (edit_cb, edit_id) = (on_edit.clone(), item.id.clone());
        let cancel_cb = if is_edited_review { &on_cancel_review } else { &on_cancel_edit }.clone();
        let (rm_cb, rm_id) = (on_remove.clone(), item.id.clone());
        let action = |key: String, label: &'static str| {
            div()
                .key(SharedString::from(key))
                .px(px(7.0))
                .py(px(2.5))
                .rounded(px(5.0))
                .cursor(CursorStyle::PointingHand)
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.muted_fg)
                .hover(move |s| s.bg(th.hover).text_color(th.fg))
                .child(label)
        };
        let review = item.extra.as_ref().and_then(|_| Review::read(&item.text));
        let title = item.extra.as_ref().map_or(&item.text, |extra| &extra.title);
        let text = review.as_ref().map_or(title.as_str(), Review::excerpt);
        let single_line: String = text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let excerpt = if !single_line.is_empty() || review.is_some() {
            single_line
        } else if !item.attachments.is_empty() {
            if lang == Lang::Zh {
                format!("{} 个附件", item.attachments.len())
            } else if item.attachments.len() == 1 {
                item.attachments[0].name.clone()
            } else {
                format!("{} attachments", item.attachments.len())
            }
        } else {
            tr(lang, "(empty prompt)", "(空消息)").to_string()
        };
        // The pictures of notes are told of already.
        let att_count = item.attachments.len()
            - review.as_ref().map_or(0, |r| r.sent_pictures()).min(item.attachments.len());

        let note = if elsewhere {
            Some(tr(lang, "Being edited on the phone", "正在手机上编辑"))
        } else if item.now {
            Some(tr(lang, "Goes next", "马上发送"))
        } else {
            item.why.as_ref().map(|why| why.in_lang(lang))
        };
        let row = div()
            .key(SharedString::from(format!("queued-prompt-{}-{}", item.id, idx)))
            .w_full()
            .px(px(8.0))
            .py(px(4.5))
            .rounded(px(7.0))
            .bg(if is_edited { with_alpha(th.primary, 0.14) } else { with_alpha(th.muted, 0.55) })
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .when(is_edited, |d| {
                        d.child(
                            div()
                                .key("queued-editing")
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .text_size(px(11.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(th.primary)
                                .child(svg_icon("icons/pencil.svg", 11.0, th.primary))
                                .child(tr(lang, "Editing", "正在编辑")),
                        )
                    })
                    .children(review.map(|review| {
                        div()
                            .key(SharedString::from(format!("queued-review-{idx}")))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .text_size(px(11.5))
                            .text_color(th.muted_fg)
                            .map(|d| match review.pictures.is_empty() {
                                true => d
                                    .child(svg_icon("icons/file-diff.svg", 11.5, th.muted_fg))
                                    .child(div().text_color(th.fg).child(tr(lang, "Review", "代码评审")))
                                    .child(review.verdict.label(lang))
                                    .when(!review.comments.is_empty(), |d| d.child(review.summary(lang))),
                                false => d
                                    .child(svg_icon("icons/image.svg", 11.5, th.muted_fg))
                                    .child(div().text_color(th.fg).child(match review.follows {
                                        Some(_) => tr(lang, "Changed notes", "修改了批注"),
                                        None => tr(lang, "Notes", "批注"),
                                    }))
                                    .child(review.summary(lang)),
                            })
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(11.5))
                            .text_color(th.fg_secondary)
                            .child(excerpt),
                    )
                    .when(att_count > 0 && !item.text.trim().is_empty(), |d| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(5.0))
                                .bg(with_alpha(th.border, 0.45))
                                .flex()
                                .items_center()
                                .gap(px(3.0))
                                .child(svg_icon("icons/paperclip.svg", 10.0, th.muted_fg))
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .font_family("JetBrainsMono Nerd Font Mono")
                                        .text_color(th.muted_fg)
                                        .child(att_count.to_string()),
                                ),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .flex_shrink_0()
                    .children(if is_edited {
                        let cancel = action(format!("queued-cancel-{idx}"), tr(lang, "Cancel", "取消编辑"));
                        Some(cancel.on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            cancel_cb();
                        }))
                    } else if item.can_change() {
                        let edit = action(format!("queued-edit-{idx}"), tr(lang, "Edit", "编辑"));
                        Some(edit.on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            edit_cb(edit_id.clone());
                        }))
                    } else {
                        None
                    })
                    .child(
                        action(format!("queued-send-{idx}"), tr(lang, "Send now", "立即发送"))
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                send_cb(send_id.clone());
                            }),
                    )
                    .child(
                        div()
                            .key(SharedString::from(format!("queued-rm-{idx}")))
                            .size(px(20.0))
                            .rounded(px(5.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .opacity(0.65)
                            .hover(move |s| s.opacity(1.0).bg(th.hover))
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                rm_cb(rm_id.clone());
                            })
                            .child(svg_icon("icons/x.svg", 11.0, th.muted_fg)),
                    ),
            );
        rows.push(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(row)
                .when_some(note.map(str::to_string), |d, note| {
                    d.child(
                        div()
                            .key(SharedString::from(format!("queued-note-{idx}")))
                            .px(px(8.0))
                            .text_size(px(11.0))
                            .text_color(if item.why.is_some() { th.warning } else { th.muted_fg })
                            .child(note),
                    )
                })
                .into_any_element(),
        );
    }
    let tint = if held { th.warning } else { th.muted_fg };

    Some(
        div()
            .key("composer-prompt-queue-strip")
            .w_full()
            .mb(px(6.0))
            .px(px(10.0))
            .py(px(7.0))
            .rounded(px(10.0))
            .bg(with_alpha(th.card, 0.85))
            .border_1()
            .border_color(if held { with_alpha(th.warning, 0.55) } else { with_alpha(th.divider, 0.9) })
            .flex()
            .flex_col()
            .gap(px(5.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.5))
                    .child(svg_icon(if held { "icons/pause.svg" } else { "icons/clock.svg" }, 11.5, tint))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(tint)
                            .child(header_label),
                    )
                    .when(held, |d| {
                        d.child(
                            div()
                                .key("queue-resume")
                                .px(px(7.0))
                                .py(px(1.5))
                                .rounded(px(5.0))
                                .cursor(CursorStyle::PointingHand)
                                .text_size(px(11.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(th.primary)
                                .hover(move |s| s.bg(th.hover))
                                .on_click(move |_, _, _| on_resume())
                                .child(tr(lang, "Continue all", "继续全部")),
                        )
                    })
                    .when(edited.or(edited_review).is_some(), |d| {
                        d.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_right()
                                .text_size(px(11.0))
                                .text_color(th.muted_fg)
                                .child(tr(
                                    lang,
                                    "The one being edited and those after it wait until you are done",
                                    "编辑结束前，这条和它后面的不会自动发送",
                                )),
                        )
                    }),
            )
            .children(rows)
            .into_any_element(),
    )
}

/// Detects a trailing `@query` token at the end of `input` preceded by start-of-string or
/// whitespace, with no whitespace after `@`. Returns `(at_byte_index, query)`.
pub fn extract_at_mention_query(input: &str) -> Option<(usize, &str)> {
    if input.is_empty() {
        return None;
    }
    if input.chars().last().is_some_and(char::is_whitespace) {
        return None;
    }
    let token_start = input
        .rfind(char::is_whitespace)
        .map(|idx| idx + input[idx..].chars().next().map_or(1, char::len_utf8))
        .unwrap_or(0);
    let token = &input[token_start..];
    let query = token.strip_prefix('@')?;
    Some((token_start, query))
}

const MENTION_MAX_DEPTH: usize = 4;
const MENTION_MAX_VISITED: usize = 600;

fn is_skipped_mention_dir(name: &str) -> bool {
    matches!(name, ".git" | "target" | "node_modules" | "dist")
}

fn mention_match_rank(rel_lower: &str, query_lower: &str) -> Option<u8> {
    if query_lower.is_empty() {
        return Some(0);
    }
    let file_name = rel_lower.rsplit('/').next().unwrap_or(rel_lower);
    if file_name == query_lower {
        Some(0)
    } else if file_name.starts_with(query_lower) {
        Some(1)
    } else if file_name.contains(query_lower) {
        Some(2)
    } else if rel_lower.starts_with(query_lower) {
        Some(3)
    } else if rel_lower.contains(query_lower) {
        Some(4)
    } else {
        None
    }
}

/// Fast bounded workspace walk (up to depth 4, max 600 visited entries, skipping
/// `.git`/`target`/`node_modules`/`dist`) with case-insensitive substring scoring.
pub fn matching_workspace_files(cwd: &str, query: &str, limit: usize) -> Vec<String> {
    if cwd.trim().is_empty() || limit == 0 {
        return Vec::new();
    }
    let root = Path::new(cwd);
    if !root.is_dir() {
        return Vec::new();
    }

    let q_lower = query.trim().to_ascii_lowercase();
    let mut queue: VecDeque<(PathBuf, usize)> = VecDeque::new();
    queue.push_back((root.to_path_buf(), 0));

    let mut visited = 0usize;
    let mut scored: Vec<(u8, usize, String)> = Vec::new();

    while let Some((dir, depth)) = queue.pop_front() {
        if visited >= MENTION_MAX_VISITED || depth >= MENTION_MAX_DEPTH {
            continue;
        }
        let Ok(read_dir) = fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<fs::DirEntry> = read_dir.filter_map(|e| e.ok()).collect();
        entries.sort_by_key(|e| e.file_name());

        for entry in entries {
            if visited >= MENTION_MAX_VISITED {
                break;
            }
            visited += 1;

            let file_name = entry.file_name();
            let name_str = file_name.to_string_lossy();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                if is_skipped_mention_dir(&name_str) {
                    continue;
                }
                let child_depth = depth + 1;
                if child_depth < MENTION_MAX_DEPTH {
                    queue.push_back((entry.path(), child_depth));
                }
            } else if ft.is_file() {
                if name_str == ".DS_Store" {
                    continue;
                }
                let path = entry.path();
                let Ok(rel_path) = path.strip_prefix(root) else {
                    continue;
                };
                let rel = rel_path.to_string_lossy().replace('\\', "/");
                let rel_lower = rel.to_ascii_lowercase();
                if let Some(rank) = mention_match_rank(&rel_lower, &q_lower) {
                    let depth_hint = if q_lower.is_empty() {
                        rel.matches('/').count()
                    } else {
                        rel.len()
                    };
                    scored.push((rank, depth_hint, rel));
                }
            }
        }
    }

    scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2)));
    scored.into_iter().take(limit).map(|(_, _, rel)| rel).collect()
}

/// Renders a compact floating Alma `@` file-mention autocomplete popover above the composer.
pub fn render_file_mention_popover(
    matches: &[String],
    selected_idx: usize,
    th: KarasTheme,
    on_pick: Arc<dyn Fn(String) + 'static>,
) -> AnyElement {
    let clamped_selected = if matches.is_empty() {
        0
    } else {
        selected_idx.min(matches.len() - 1)
    };
    let mut rows = Vec::with_capacity(matches.len());
    for (idx, rel_path) in matches.iter().enumerate() {
        let is_selected = idx == clamped_selected;
        let pick = on_pick.clone();
        let picked_path = rel_path.clone();
        rows.push(
            menu_row(SharedString::from(format!("file-mention-{idx}")), is_selected, th)
                .flex_shrink_0()
                .on_click(move |_, _, _| pick(picked_path.clone()))
                .child(svg_icon(
                    "icons/file-text.svg",
                    13.0,
                    if is_selected { th.fg } else { th.muted_fg },
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .font_family("JetBrainsMono Nerd Font Mono")
                        .text_size(px(12.0))
                        .font_weight(if is_selected {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if is_selected { th.fg } else { th.fg_secondary })
                        .child(rel_path.clone()),
                )
                .into_any_element(),
        );
    }

    floating(div().id("composer-file-mention-popover"), 12.0, th)
        .occlude()
        .w(px(380.0))
        .max_h(px(300.0))
        .overflow_y_scroll()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .mb(px(6.0))
        .p(px(5.0))
        .flex()
        .flex_col()
        .gap(px(1.0))
        .children(rows)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composer_memory_drafts_save_take_and_clear() {
        let mut mem = ComposerMemory::default();
        assert!(!mem.has_draft("pane-1"));

        // Saving whitespace-only text with no attachments removes / avoids storing draft.
        mem.save_draft("pane-1", ComposerDraft::new("   \n\t ".into(), vec![]));
        assert!(!mem.has_draft("pane-1"));

        let att = Attachment {
            name: "shot.png".into(),
            path: "/tmp/shot.png".into(),
        };
        mem.save_draft("pane-1", ComposerDraft::new("draft body".into(), vec![att.clone()]));
        assert!(mem.has_draft("pane-1"));
        assert!(!mem.has_draft("pane-2"));

        let taken = mem.take_draft("pane-1");
        assert_eq!(taken.text, "draft body");
        assert_eq!(taken.attachments.len(), 1);
        assert_eq!(taken.attachments[0].name, "shot.png");
        assert!(!mem.has_draft("pane-1"));

        // Attachment-only draft is preserved, then cleared when saved empty.
        mem.save_draft("pane-1", ComposerDraft::new(String::new(), vec![att]));
        assert!(mem.has_draft("pane-1"));
        mem.save_draft("pane-1", ComposerDraft::new("  ".into(), vec![]));
        assert!(!mem.has_draft("pane-1"));

        let empty = mem.take_draft("pane-1");
        assert!(empty.text.is_empty());

        // Those that 0.3.2 kept have no notes.
        let old = r#"{"text":"half","attachments":[{"name":"a","path":"/a"}]}"#;
        let draft: ComposerDraft = serde_json::from_str(old).unwrap();
        assert_eq!((draft.text.as_str(), draft.attachments.len()), ("half", 1));
        assert_eq!(serde_json::to_string(&draft).unwrap(), old);
        assert!(empty.attachments.is_empty());
    }

    #[test]
    fn unsent_messages_merge_into_one_draft_that_survives_the_file() {
        let file = Attachment { name: "a.png".into(), path: "/tmp/a.png".into() };
        let mut draft = ComposerDraft::default();
        draft.append("queued", std::slice::from_ref(&file));
        draft.append("  ", &[]);
        draft.append("typed\nafter", &[]);
        assert_eq!(draft.text, "queued\n\ntyped\nafter");

        let stored = serde_json::to_string(&draft).unwrap();
        assert_eq!(serde_json::from_str::<ComposerDraft>(&stored).unwrap(), draft);
    }

    #[test]
    fn composer_memory_history_prev_next_roundtrip_and_dedup_cap() {
        let mut mem = ComposerMemory::default();
        assert_eq!(mem.history_prev("p1", "wip"), None);
        assert_eq!(mem.history_next("p1"), None);

        mem.push_history("p1", "first".into());
        mem.push_history("p1", "second".into());
        mem.push_history("p1", "second".into()); // consecutive duplicate ignored
        mem.push_history("p1", "third".into());

        // Navigate backwards, saving current draft "in progress".
        assert_eq!(mem.history_prev("p1", "in progress"), Some("third".into()));
        assert_eq!(mem.history_prev("p1", "third"), Some("second".into()));
        assert_eq!(mem.history_prev("p1", "second"), Some("first".into()));
        // At oldest entry, further prev returns None.
        assert_eq!(mem.history_prev("p1", "first"), None);

        // Navigate forwards back to the saved scratch input.
        assert_eq!(mem.history_next("p1"), Some("second".into()));
        assert_eq!(mem.history_next("p1"), Some("third".into()));
        assert_eq!(mem.history_next("p1"), Some("in progress".into()));
        assert_eq!(mem.history_next("p1"), None);

        // Verify 50-entry cap and cursor reset on push.
        assert_eq!(mem.history_prev("p1", ""), Some("third".into()));
        for i in 0..60 {
            mem.push_history("p1", format!("msg-{i}"));
        }
        assert_eq!(mem.history_next("p1"), None);
        assert_eq!(mem.history_prev("p1", "cur"), Some("msg-59".into()));
        let mut oldest = "msg-59".to_string();
        let mut count = 1;
        while let Some(prev) = mem.history_prev("p1", &oldest) {
            oldest = prev;
            count += 1;
        }
        assert_eq!(count, 50);
        assert_eq!(oldest, "msg-10");
    }

    #[test]
    fn extract_at_mention_query_detects_trailing_tokens() {
        assert_eq!(extract_at_mention_query(""), None);
        assert_eq!(extract_at_mention_query("hello"), None);
        assert_eq!(extract_at_mention_query("@"), Some((0, "")));
        assert_eq!(extract_at_mention_query("@main"), Some((0, "main")));
        assert_eq!(
            extract_at_mention_query("inspect @src/chat_view.rs"),
            Some((8, "src/chat_view.rs"))
        );
        assert_eq!(extract_at_mention_query("hello @"), Some((6, "")));
        assert_eq!(extract_at_mention_query("line1\n@foo"), Some((6, "foo")));
        assert_eq!(extract_at_mention_query("tab\t@bar.rs"), Some((4, "bar.rs")));
        assert_eq!(extract_at_mention_query("@first @second"), Some((7, "second")));

        // Non-mention emails or completed tokens with trailing space must not match.
        assert_eq!(extract_at_mention_query("user@example.com"), None);
        assert_eq!(extract_at_mention_query("contact user@example.com"), None);
        assert_eq!(extract_at_mention_query("check @src/main.rs "), None);
        assert_eq!(extract_at_mention_query("check @src/main.rs next"), None);
        assert_eq!(extract_at_mention_query("check @src/main.rs\n"), None);

        // UTF-8 byte index accuracy.
        let utf8 = "查看 @src/lib.rs";
        let (pos, q) = extract_at_mention_query(utf8).expect("should detect utf8 mention");
        assert_eq!(&utf8[pos..], "@src/lib.rs");
        assert_eq!(q, "src/lib.rs");
    }

    #[test]
    fn matching_workspace_files_filters_skips_ranks_and_bounds_depth() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "karas_mention_test_{}_{}",
            std::process::id(),
            stamp
        ));
        let _ = fs::remove_dir_all(&root);

        let write_file = |rel: &str| {
            let p = root.join(rel);
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(p, "test").unwrap();
        };

        write_file("README.md");
        write_file("src/chat.rs");
        write_file("src/chat_view.rs");
        write_file("src/nested/my_chat_helper.rs");
        write_file("a/b/c/depth4.rs");
        write_file("a/b/c/d/depth5_hidden.rs");
        write_file(".git/config");
        write_file("target/debug/chat.rs");
        write_file("node_modules/pkg/chat.js");
        write_file("dist/chat.bundle.js");

        let root_str = root.to_string_lossy().to_string();

        // Case-insensitive substring ranking: exact/prefix filename matches first; ignored dirs excluded.
        let chat_matches = matching_workspace_files(&root_str, "CHAT", 8);
        assert_eq!(
            chat_matches,
            vec![
                "src/chat.rs",
                "src/chat_view.rs",
                "src/nested/my_chat_helper.rs",
            ]
        );

        // Respects limit.
        let limited = matching_workspace_files(&root_str, "chat", 2);
        assert_eq!(limited.len(), 2);
        assert_eq!(limited[0], "src/chat.rs");

        // Depth 4 is included; depth 5 is excluded.
        assert_eq!(
            matching_workspace_files(&root_str, "depth4", 8),
            vec!["a/b/c/depth4.rs"]
        );
        assert!(matching_workspace_files(&root_str, "depth5", 8).is_empty());

        // Empty query returns shallow files first and excludes skipped dirs.
        let all = matching_workspace_files(&root_str, "", 8);
        assert_eq!(all.first().map(String::as_str), Some("README.md"));
        assert!(!all.iter().any(|p| {
            p.starts_with(".git/")
                || p.starts_with("target/")
                || p.starts_with("node_modules/")
                || p.starts_with("dist/")
        }));

        // Edge cases: empty or nonexistent cwd, zero limit.
        assert!(matching_workspace_files("", "chat", 8).is_empty());
        assert!(matching_workspace_files(&root_str, "chat", 0).is_empty());
        assert!(matching_workspace_files("/nonexistent_karas_dir_xyz", "chat", 8).is_empty());

        let _ = fs::remove_dir_all(&root);
    }
}
