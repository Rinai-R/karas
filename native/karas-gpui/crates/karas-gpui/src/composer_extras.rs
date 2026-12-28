//! Composer slash-command popover, per-pane draft & prompt history memory,
//! and attachment strip with local image thumbnails.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    AnyElement, CursorStyle, FontWeight, ImageSource, ObjectFit, SharedString, div, hsla,
    prelude::*, px,
};
use karas_core::i18n::{Lang, tr};

use crate::chat_view::PendingAttachment;
use crate::components::svg_icon;
use crate::image_cache::load_local_file_image;
use crate::theme::{KarasTheme, with_alpha};
const MAX_HISTORY_PER_PANE: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlashCommandDef {
    pub cmd: &'static str,
    pub label_en: &'static str,
    pub label_zh: &'static str,
    pub desc_en: &'static str,
    pub desc_zh: &'static str,
    pub icon: &'static str,
}

pub static SLASH_COMMANDS: &[SlashCommandDef] = &[
    SlashCommandDef {
        cmd: "/compact",
        label_en: "Compact",
        label_zh: "压缩上下文",
        desc_en: "Summarize conversation to save context",
        desc_zh: "压缩当前会话以节省上下文",
        icon: "icons/sparkles.svg",
    },
    SlashCommandDef {
        cmd: "/clear",
        label_en: "Clear",
        label_zh: "清空对话",
        desc_en: "Clear current conversation transcript",
        desc_zh: "清空当前对话记录",
        icon: "icons/trash-2.svg",
    },
    SlashCommandDef {
        cmd: "/model",
        label_en: "Model",
        label_zh: "切换模型",
        desc_en: "Switch active model",
        desc_zh: "切换当前使用的模型",
        icon: "icons/bot.svg",
    },
    SlashCommandDef {
        cmd: "/effort",
        label_en: "Effort",
        label_zh: "思考强度",
        desc_en: "Adjust reasoning effort level",
        desc_zh: "调整推理思考强度",
        icon: "icons/signal.svg",
    },
    SlashCommandDef {
        cmd: "/new",
        label_en: "New Session",
        label_zh: "新建会话",
        desc_en: "Start a new conversation session",
        desc_zh: "新建一个对话会话",
        icon: "icons/plus.svg",
    },
    SlashCommandDef {
        cmd: "/split",
        label_en: "Split View",
        label_zh: "分屏视图",
        desc_en: "Show Chat and Terminal side by side",
        desc_zh: "并排显示对话与原生终端",
        icon: "icons/columns-2.svg",
    },
    SlashCommandDef {
        cmd: "/terminal",
        label_en: "Terminal",
        label_zh: "切换终端",
        desc_en: "Toggle embedded terminal surface",
        desc_zh: "切换内嵌终端视图",
        icon: "icons/terminal.svg",
    },
    SlashCommandDef {
        cmd: "/files",
        label_en: "Files",
        label_zh: "文件面板",
        desc_en: "Toggle workspace files & git inspector",
        desc_zh: "切换工作区文件与变更面板",
        icon: "icons/folder.svg",
    },
    SlashCommandDef {
        cmd: "/settings",
        label_en: "Settings",
        label_zh: "打开设置",
        desc_en: "Open Karas preferences",
        desc_zh: "打开 Karas 偏好设置",
        icon: "icons/settings.svg",
    },
];

/// Returns slash commands matching `input` when it starts with `/` and has no spaces or newlines.
pub fn matching_slash_commands(input: &str) -> Vec<&'static SlashCommandDef> {
    if !input.starts_with('/') || input.contains('\n') || input.contains(' ') {
        return Vec::new();
    }
    let query = input[1..].to_ascii_lowercase();
    SLASH_COMMANDS
        .iter()
        .filter(|def| {
            if query.is_empty() {
                return true;
            }
            def.cmd[1..].to_ascii_lowercase().contains(&query)
                || def.label_en.to_ascii_lowercase().contains(&query)
        })
        .collect()
}

/// Renders the calm floating slash-command completion popover above the composer.
pub fn render_slash_popover(
    matches: &[&'static SlashCommandDef],
    selected_idx: usize,
    th: KarasTheme,
    lang: Lang,
    on_pick: Arc<dyn Fn(&'static str) + 'static>,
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
        let cmd = def.cmd;
        let desc = tr(lang, def.desc_en, def.desc_zh);
        rows.push(
            div()
                .id(SharedString::from(format!("slash-cmd-{idx}")))
                .h(px(28.0))
                .px(px(9.0))
                .rounded(px(6.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .cursor(CursorStyle::PointingHand)
                .bg(if is_selected {
                    th.selected
                } else {
                    hsla(0.0, 0.0, 0.0, 0.0)
                })
                .hover(move |s| {
                    s.bg(if is_selected {
                        th.selected
                    } else {
                        th.hover
                    })
                })
                .on_click(move |_, _, _| pick(cmd))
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
                                .child(def.cmd),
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

    div()
        .id("composer-slash-popover")
        .w(px(380.0))
        .max_h(px(210.0))
        .overflow_y_scroll()
        .mb(px(6.0))
        .p(px(4.0))
        .rounded(px(10.0))
        .bg(th.popover)
        .border_1()
        .border_color(with_alpha(th.border, 0.85))
        .shadow_lg()
        .flex()
        .flex_col()
        .gap(px(1.0))
        .children(rows)
        .into_any_element()
}

#[derive(Debug, Clone, Default)]
pub struct ComposerDraft {
    pub text: String,
    pub attachments: Vec<PendingAttachment>,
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
    pub fn save_draft(
        &mut self,
        pane_id: &str,
        text: String,
        attachments: Vec<PendingAttachment>,
    ) {
        if text.trim().is_empty() && attachments.is_empty() {
            self.drafts.remove(pane_id);
        } else {
            self.drafts.insert(
                pane_id.to_string(),
                ComposerDraft { text, attachments },
            );
        }
    }

    pub fn take_draft(&mut self, pane_id: &str) -> ComposerDraft {
        self.drafts.remove(pane_id).unwrap_or_default()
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

fn is_image_attachment(att: &PendingAttachment) -> bool {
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
    attachments: &[PendingAttachment],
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
                .id(SharedString::from(format!("att-chip-{idx}")))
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
                        .id(SharedString::from(format!("att-rm-{idx}")))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slash_command_matching_filters_correctly() {
        let all = matching_slash_commands("/");
        assert_eq!(all.len(), SLASH_COMMANDS.len());

        let c_matches: Vec<&str> = matching_slash_commands("/c")
            .into_iter()
            .map(|d| d.cmd)
            .collect();
        assert_eq!(c_matches, vec!["/compact", "/clear"]);

        let upper: Vec<&str> = matching_slash_commands("/MOD")
            .into_iter()
            .map(|d| d.cmd)
            .collect();
        assert_eq!(upper, vec!["/model"]);

        let by_label: Vec<&str> = matching_slash_commands("/view")
            .into_iter()
            .map(|d| d.cmd)
            .collect();
        assert_eq!(by_label, vec!["/split"]);

        assert!(matching_slash_commands("").is_empty());
        assert!(matching_slash_commands("hello").is_empty());
        assert!(matching_slash_commands("/compact now").is_empty());
        assert!(matching_slash_commands("/compact\nnext").is_empty());
        assert!(matching_slash_commands("/nonexistent").is_empty());
    }

    #[test]
    fn composer_memory_drafts_save_take_and_clear() {
        let mut mem = ComposerMemory::default();
        assert!(!mem.has_draft("pane-1"));

        // Saving whitespace-only text with no attachments removes / avoids storing draft.
        mem.save_draft("pane-1", "   \n\t ".into(), vec![]);
        assert!(!mem.has_draft("pane-1"));

        let att = PendingAttachment {
            name: "shot.png".into(),
            path: "/tmp/shot.png".into(),
        };
        mem.save_draft("pane-1", "draft body".into(), vec![att.clone()]);
        assert!(mem.has_draft("pane-1"));
        assert!(!mem.has_draft("pane-2"));

        let taken = mem.take_draft("pane-1");
        assert_eq!(taken.text, "draft body");
        assert_eq!(taken.attachments.len(), 1);
        assert_eq!(taken.attachments[0].name, "shot.png");
        assert!(!mem.has_draft("pane-1"));

        // Attachment-only draft is preserved, then cleared when saved empty.
        mem.save_draft("pane-1", String::new(), vec![att]);
        assert!(mem.has_draft("pane-1"));
        mem.save_draft("pane-1", "  ".into(), vec![]);
        assert!(!mem.has_draft("pane-1"));

        let empty = mem.take_draft("pane-1");
        assert!(empty.text.is_empty());
        assert!(empty.attachments.is_empty());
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
}
