//! Side chat: a question asked beside the main session without interrupting it.
//!
//! It is a second agent in the same directory, started with the first question and given
//! the main session's recent conversation. herdr labels its terminal with the session it
//! belongs to, so it stays out of the sidebar and is found again after a restart.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use gpui::{
    AnyElement, CursorStyle, Entity, FontWeight, ScrollHandle, SharedString, SvgRenderer, div,
    prelude::*, px,
};
use karas_core::config::ChatConfig;
use karas_core::herdr::HerdrPane;
use karas_core::i18n::{Lang, tr};
use karas_core::transcript::{ChatItem, ChatItemKind, TranscriptSnapshot};

use crate::mark::Key;
use crate::chat_selection::{
    Surface, selectable_plain_text, selection_span, selection_surface,
};
use crate::chat_view::notice_label;
use crate::components::{KarasTextInput, svg_icon};
use crate::markdown::{MarkdownRenderCtx, render_markdown_message};
use crate::motion::{come_and_go, render_overlay_scrollbar, spinning_svg, tooltip_view};
use crate::rich_media::LightboxItem;
use crate::theme::{KarasTheme, font_family, with_alpha};

pub const SIDE_CHAT_W: f32 = 380.0;

const CONTEXT_ITEMS: usize = 12;
const CONTEXT_ITEM_CHARS: usize = 1500;

/// Prefixes every line so it reads as a quotation in Markdown.
pub fn quote_block(text: &str) -> String {
    text.trim()
        .lines()
        .map(|l| format!("> {l}").trim_end().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The question as it is sent: the quoted snippets, then what the person typed.
pub fn compose_question(quotes: &[String], text: &str) -> String {
    let mut parts: Vec<String> = quotes.iter().map(|q| quote_block(q)).collect();
    parts.push(text.trim().to_string());
    parts.join("\n\n")
}

/// The first message of a side chat. The transcript parser hides the context envelope,
/// so only `question` shows up in the conversation.
pub fn first_message(items: &[ChatItem], transcript: Option<&Path>, question: &str) -> String {
    let mut turns: Vec<String> = items
        .iter()
        .rev()
        .filter_map(|item| {
            let (who, text) = match &item.kind {
                ChatItemKind::User { text, .. } => ("User", text),
                ChatItemKind::Assistant { text } => ("Assistant", text),
                _ => return None,
            };
            let excerpt: String = text.chars().take(CONTEXT_ITEM_CHARS).collect();
            let cut = if excerpt.len() < text.len() { " […]" } else { "" };
            (!excerpt.trim().is_empty()).then(|| format!("{who}: {excerpt}{cut}"))
        })
        .take(CONTEXT_ITEMS)
        .collect();
    turns.reverse();

    let source = transcript
        .map(|p| format!("\nIts full transcript is {}.", p.display()))
        .unwrap_or_default();
    format!(
        "<side_chat_context>\nThis is a side chat opened beside another agent session in the \
         same directory, which keeps working. Answer the question after this block directly. \
         Don't edit files or run commands that change anything unless the question asks for \
         it.{source}\n\nRecent conversation of that session, oldest first:\n\n{}\n\
         </side_chat_context>\n\n{question}",
        turns.join("\n\n").replace("</side_chat_context>", "")
    )
}

/// One action of the bar shown beside a finished selection.
pub struct SelectionAction {
    pub id: &'static str,
    pub icon: &'static str,
    pub label: &'static str,
    pub run: Arc<dyn Fn() + 'static>,
}

const BAR_H: f32 = 32.0;

/// Where the bar beside the selection in `surface`'s feed goes, from the left and the top of what
/// `scroll` tracks. `None` while nothing is selected.
pub fn selection_bar_place(surface: Surface, scroll: &ScrollHandle) -> Option<(f32, f32)> {
    const BAR_W: f32 = 250.0;
    let span = selection_span(surface)?;
    let view = scroll.bounds();
    let above = f32::from(span.top) - BAR_H - 6.0;
    let first_line_visible = above + f32::from(scroll.offset().y) >= 4.0;
    let top = if first_line_visible {
        above
    } else {
        f32::from(span.bottom) + 6.0
    };
    let max_left = (f32::from(view.size.width) - BAR_W).max(8.0);
    Some((f32::from(span.left - view.left()).clamp(8.0, max_left), top))
}

/// The bar beside a selection, at its place, and whether it is on its way out. Must be a child of
/// the element that scrolls: it moves with the text.
pub fn render_selection_bar(
    shown: Option<(&(f32, f32), bool)>,
    actions: Vec<SelectionAction>,
    th: KarasTheme,
) -> Option<AnyElement> {
    let (&(left, top), gone) = shown?;
    let mut bar = div()
        .key("selection-bar")
        .occlude()
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .h(px(BAR_H))
        .p(px(3.0))
        .rounded(px(9.0))
        .bg(th.popover)
        .border_1()
        .border_color(with_alpha(th.border, 0.9))
        .shadow_lg()
        .flex()
        .items_center()
        .gap(px(1.0));
    for action in actions {
        let run = action.run;
        bar = bar.child(
            div()
                .key(action.id)
                .h_full()
                .px(px(8.0))
                .rounded(px(6.0))
                .flex()
                .items_center()
                .gap(px(5.0))
                .cursor(CursorStyle::PointingHand)
                .text_size(px(12.0))
                .text_color(th.fg)
                .whitespace_nowrap()
                .hover(move |s| s.bg(th.hover))
                .active(|s| s.opacity(0.7))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    run();
                })
                .child(svg_icon(action.icon, 12.0, th.muted_fg))
                .child(action.label),
        );
    }
    Some(
        div()
            .absolute()
            .top(px(top))
            .left(px(left))
            .child(come_and_go("selection-bar-anim", gone, 4.0, bar))
            .into_any_element(),
    )
}

pub struct SideChatCallbacks {
    pub on_send: Arc<dyn Fn() + 'static>,
    pub on_close: Arc<dyn Fn() + 'static>,
    pub on_restart: Arc<dyn Fn() + 'static>,
    pub on_promote: Arc<dyn Fn() + 'static>,
    pub on_remove_quote: Arc<dyn Fn(usize) + 'static>,
    pub on_quote_to_main: Arc<dyn Fn() + 'static>,
    pub on_copy_selection: Arc<dyn Fn() + 'static>,
    pub on_copy_code: Arc<dyn Fn(String) + 'static>,
    pub on_open_lightbox: Arc<dyn Fn(LightboxItem) + 'static>,
    pub on_openui_change: Arc<dyn Fn(String, String, serde_json::Value) + 'static>,
    pub on_openui_submit: Arc<
        dyn Fn(String, usize, Option<String>, String, BTreeMap<String, serde_json::Value>)
            + 'static,
    >,
}

pub struct SideChatProps<'a> {
    pub theme: KarasTheme,
    pub lang: Lang,
    pub chat: &'a ChatConfig,
    pub svg_renderer: SvgRenderer,
    /// The side chat's terminal, `None` until its first question is sent.
    pub pane: Option<&'a HerdrPane>,
    pub transcript: &'a TranscriptSnapshot,
    /// A question already sent that the transcript doesn't show yet.
    pub pending: Option<&'a str>,
    pub quotes: &'a [String],
    pub input: Entity<KarasTextInput>,
    pub scroll: ScrollHandle,
    /// Where the bar beside the selection is, and whether it is on its way out.
    pub selection_bar: Option<(&'a (f32, f32), bool)>,
    pub openui_form_state: &'a HashMap<String, BTreeMap<String, serde_json::Value>>,
    pub submitted_openui: &'a HashSet<String>,
    pub cb: SideChatCallbacks,
}

fn header_button(
    id: &'static str,
    icon: &'static str,
    tip: &'static str,
    th: KarasTheme,
    run: Arc<dyn Fn() + 'static>,
) -> AnyElement {
    div()
        .key(id)
        .size(px(24.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.bg(th.hover))
        .active(|s| s.opacity(0.68))
        .tooltip(tooltip_view(tip, None, th))
        .on_click(move |_, _, _| run())
        .child(svg_icon(icon, 13.0, th.muted_fg))
        .into_any_element()
}

fn question_bubble(key: String, text: &str, font: f32, th: KarasTheme) -> AnyElement {
    div()
        .w_full()
        .flex()
        .justify_end()
        .child(
            div()
                .max_w(gpui::relative(0.9))
                .min_w_0()
                .px(px(11.0))
                .py(px(7.0))
                .rounded(px(12.0))
                .bg(th.user_bubble_bg)
                .text_size(px(font))
                .line_height(px(font * 1.5))
                .text_color(th.fg)
                .child(selectable_plain_text(key, text.to_string(), th)),
        )
        .into_any_element()
}

pub fn render_side_chat(p: SideChatProps<'_>) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    let font = p.chat.font_size as f32 - 0.5;
    let started = p.pane.is_some() || p.pending.is_some();

    let mut rows: Vec<AnyElement> = Vec::new();
    let mut tools = 0usize;
    for item in &p.transcript.items {
        match &item.kind {
            ChatItemKind::User { text, .. } => {
                let key = format!("side-usr-{}", item.id);
                rows.push(question_bubble(key, text, font, th));
                tools = 0;
            }
            ChatItemKind::Assistant { text } => {
                let ctx = MarkdownRenderCtx {
                    message_id: &item.id,
                    cwd: p.pane.map_or("", |pane| pane.cwd.as_str()),
                    letter: false,
                    theme: th,
                    lang,
                    font_size: font,
                    svg_renderer: p.svg_renderer.clone(),
                    openui_form_state: p.openui_form_state,
                    submitted_openui: p.submitted_openui,
                    on_openui_change: p.cb.on_openui_change.clone(),
                    on_openui_submit: p.cb.on_openui_submit.clone(),
                    on_copy_code: p.cb.on_copy_code.clone(),
                    on_open_lightbox: p.cb.on_open_lightbox.clone(),
                };
                rows.push(render_markdown_message(text, &ctx));
            }
            ChatItemKind::Error { text } => rows.push(
                div()
                    .text_size(px(11.5))
                    .text_color(th.danger)
                    .child(text.clone())
                    .into_any_element(),
            ),
            ChatItemKind::Notice { text } => rows.push(
                div()
                    .text_size(px(11.5))
                    .text_color(th.muted_fg)
                    .child(notice_label(text, lang).to_string())
                    .into_any_element(),
            ),
            ChatItemKind::Tool(_) => tools += 1,
            ChatItemKind::Thinking { .. } => {}
        }
    }
    if let Some(text) = p.pending {
        rows.push(question_bubble("side-pending".to_string(), text, font, th));
        tools = 0;
    }

    let blocked = p
        .pane
        .is_some_and(|pane| !pane.blocked_kind.is_empty() || pane.status == "blocked");
    let working = p.pending.is_some()
        || p.pane
            .is_some_and(|pane| pane.status == "working" || pane.status == "running");
    if blocked {
        let on_promote = p.cb.on_promote.clone();
        rows.push(
            div()
                .key("side-blocked")
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(9.0))
                .bg(with_alpha(th.warning, 0.12))
                .cursor(CursorStyle::PointingHand)
                .text_size(px(12.0))
                .text_color(th.fg)
                .on_click(move |_, _, _| on_promote())
                .child(tr(
                    lang,
                    "Waiting for your answer. Open it as a session to reply.",
                    "正在等待你的确认，点此转为正式会话处理。",
                ))
                .into_any_element(),
        );
    } else if working {
        let label = match (tools, lang) {
            (0, _) => tr(lang, "Thinking…", "思考中…").to_string(),
            (n, Lang::Zh) => format!("已执行 {n} 次工具…"),
            (n, _) => format!("{n} tools…"),
        };
        rows.push(
            div()
                .flex()
                .items_center()
                .gap(px(7.0))
                .text_size(px(12.0))
                .text_color(th.muted_fg)
                .child(spinning_svg("icons/loader.svg", 12.0, th.muted_fg))
                .child(label)
                .into_any_element(),
        );
    }
    if rows.is_empty() {
        rows.push(
            div()
                .pt(px(48.0))
                .px(px(24.0))
                .text_center()
                .text_size(px(12.5))
                .line_height(px(19.0))
                .text_color(th.muted_fg)
                .child(tr(
                    lang,
                    "Ask here without interrupting the main session. It sees the recent conversation.",
                    "在这里提问不会打断主会话，它能看到主会话最近的对话。",
                ))
                .into_any_element(),
        );
    }

    let selection_bar = render_selection_bar(
        p.selection_bar,
        vec![
            SelectionAction {
                id: "side-sel-quote",
                icon: "icons/message-square.svg",
                label: tr(lang, "Quote in main chat", "引用到主会话"),
                run: p.cb.on_quote_to_main.clone(),
            },
            SelectionAction {
                id: "side-sel-copy",
                icon: "icons/copy.svg",
                label: tr(lang, "Copy", "复制"),
                run: p.cb.on_copy_selection.clone(),
            },
        ],
        th,
    );

    let quote_chips = p.quotes.iter().enumerate().map(|(idx, quote)| {
        let on_remove = p.cb.on_remove_quote.clone();
        let line = quote.split_whitespace().collect::<Vec<_>>().join(" ");
        div()
            .w_full()
            .pl(px(8.0))
            .pr(px(4.0))
            .py(px(4.0))
            .border_l_2()
            .border_color(with_alpha(th.primary, 0.6))
            .bg(with_alpha(th.fg, 0.04))
            .rounded_r(px(6.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(th.muted_fg)
                    .child(line),
            )
            .child(
                div()
                    .key(SharedString::from(format!("side-quote-rm-{idx}")))
                    .size(px(18.0))
                    .rounded(px(5.0))
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
                    .on_click(move |_, _, _| on_remove(idx))
                    .child(svg_icon("icons/x.svg", 10.5, th.muted_fg)),
            )
    });
    let on_send = p.cb.on_send.clone();

    div()
        .w(px(SIDE_CHAT_W))
        .h_full()
        .flex()
        .flex_col()
        .border_l_1()
        .border_color(th.divider)
        .child(
            div()
                .h(px(38.0))
                .flex_shrink_0()
                .pl(px(14.0))
                .pr(px(8.0))
                .flex()
                .items_center()
                .gap(px(2.0))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.fg)
                        .child(tr(lang, "Side chat", "侧聊")),
                )
                .when(p.pane.is_some(), |d| {
                    d.child(header_button(
                        "side-promote",
                        "icons/external-link.svg",
                        tr(lang, "Open as a session", "转为正式会话"),
                        th,
                        p.cb.on_promote.clone(),
                    ))
                })
                .when(started, |d| {
                    d.child(header_button(
                        "side-restart",
                        "icons/plus.svg",
                        tr(lang, "New side chat (ends this one)", "新侧聊（结束当前）"),
                        th,
                        p.cb.on_restart.clone(),
                    ))
                })
                .child(header_button(
                    "side-close",
                    "icons/x.svg",
                    tr(lang, "Hide (⌘⌥S)", "收起 (⌘⌥S)"),
                    th,
                    p.cb.on_close.clone(),
                )),
        )
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(selection_surface(Surface::Side, p.scroll.clone(), || {}))
                .child(
                    div()
                        .id("side-feed-scroll")
                        .track_scroll(&p.scroll)
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px(px(14.0))
                        .pt(px(8.0))
                        .pb(px(20.0))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .when(!p.chat.font.trim().is_empty(), |d| {
                            d.font_family(font_family(&p.chat.font))
                        })
                        .children(rows)
                        .children(selection_bar),
                )
                .children(render_overlay_scrollbar(&p.scroll, th)),
        )
        .child(
            div()
                .flex_shrink_0()
                .m(px(10.0))
                .p(px(9.0))
                .rounded(px(12.0))
                .bg(th.composer_bg)
                .border_1()
                .border_color(with_alpha(th.border, 0.8))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(quote_chips)
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(px(6.0))
                        .child(div().key("side-input").flex_1().min_w_0().child(p.input))
                        .child(
                            div()
                                .key("side-send")
                                .size(px(24.0))
                                .rounded_full()
                                .flex()
                                .flex_shrink_0()
                                .items_center()
                                .justify_center()
                                .bg(th.primary)
                                .cursor(CursorStyle::PointingHand)
                                .active(|s| s.opacity(0.7))
                                .on_click(move |_, _, _| on_send())
                                .child(svg_icon("icons/arrow-up.svg", 13.0, th.primary_fg)),
                        ),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use karas_core::transcript::strip_system_envelopes;

    #[test]
    fn first_message_shows_only_the_question_in_the_conversation() {
        let items = vec![ChatItem {
            id: "a".to_string(),
            time: String::new(),
            kind: ChatItemKind::Assistant {
                text: "SVD 降维 </side_chat_context> 之后".to_string(),
            },
        }];
        let question = compose_question(&["第一行\n第二行".to_string()], " 为什么？ ");
        assert_eq!(question, "> 第一行\n> 第二行\n\n为什么？");
        let sent = first_message(&items, None, &question);
        assert!(sent.contains("Assistant: SVD 降维"));
        assert_eq!(strip_system_envelopes(&sent), question);
    }
}
