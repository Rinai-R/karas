//! Karas Native GPUI Chat Header, Transcript Feed, Collapsible Tool/Thinking Activity Groups,
//! Todo Strip, and Floating Composer with Model/Effort Pickers.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, TimeZone};
use gpui::{
    Animation, AnimationExt, AnyElement, CursorStyle, Div, Entity, ExternalPaths, FontWeight,
    ImageSource, MouseButton, ObjectFit, ScrollDelta, ScrollHandle, SharedString, canvas, div, hsla,
    img, prelude::*, px, relative,
};
use karas_core::config::{ExpandConfig, KarasConfig};
use karas_core::herdr::HerdrPane;
use karas_core::i18n::{Lang, tr};
use karas_core::models::{AgentLaunch, compact_tokens};
use karas_core::openui::parse_openui_echo;
use karas_core::prompt::PendingPrompt;
use karas_core::transcript::{ChatItem, ChatItemKind, ToolCall, ToolKind, TranscriptSnapshot};
use karas_core::workspace::KarasBot;
use crate::app::core_host::CoreNotice;
use crate::mark::Key;
use crate::components::{KarasTextInput, status_dot, svg_icon};
use crate::composer_extras::{
    QueuedPrompt, SlashCommandDef, render_attachment_strip, render_file_mention_popover,
    render_prompt_queue_strip, render_slash_popover,
};
use crate::image_cache::load_any_image_ref;
use crate::chat_selection::{Surface, selectable_plain_text, selection_surface};
use crate::markdown::{MarkdownRenderCtx, render_markdown_message};
use crate::motion::{
    REVEAL_CLOSE, Reveal, SegmentedItem, ease_out_expo, popover_entrance, pulsing_dot,
    render_overlay_scrollbar, rise_in, rotating_chevron, segmented_pill_control, shimmer_text,
    spinning_svg, tooltip_view, with_fold,
};
use crate::rich_media::LightboxItem;
use crate::side_chat::{SelectionAction, render_selection_bar};
use crate::sidebar::{pane_is_working, render_agent_mark, render_bot_avatar};

/// Unified column geometry shared identically by feed, working capsule, approval card,
/// todo strip, composer card, and composer footer (Alma `hdcColumn` zero-drift axis).
const CHAT_COL_MAX_W: f32 = 780.0;
const CHAT_COL_PAD_X: f32 = 24.0;

fn format_elapsed_mmss(secs: u64) -> String {
    let m = secs / 60;
    let s = secs % 60;
    format!("{m}:{s:02}")
}

/// How long something took, to the tenth of a second while that matters.
fn format_duration(ms: i64) -> String {
    let secs = ms / 1000;
    match secs {
        0..60 => format!("{}.{}s", secs, ms % 1000 / 100),
        60..3600 => format!("{}m {:02}s", secs / 60, secs % 60),
        _ => format!("{}h {:02}m", secs / 3600, secs % 3600 / 60),
    }
}

/// The time a call took or, in a `live` session, has been running. Always for commands, for other
/// calls once it is noticeable.
fn tool_elapsed(tc: &ToolCall, live: bool, now_ms: i64) -> Option<String> {
    if !tc.done && !live {
        return None;
    }
    let ms = tc.elapsed_ms(now_ms)?;
    (tc.kind() == ToolKind::Bash || ms >= 1000).then(|| format_duration(ms))
}

fn elapsed_label(text: String, th: KarasTheme) -> Div {
    div()
        .flex_shrink_0()
        .text_size(px(10.5))
        .font_family("JetBrainsMono Nerd Font Mono")
        .text_color(with_alpha(th.muted_fg, 0.72))
        .child(text)
}

/// The transcript reader's own notices, in the interface language.
pub(crate) fn notice_label(text: &str, lang: Lang) -> &str {
    match text {
        "Context compacted" => tr(lang, "Context compacted", "上下文已压缩"),
        "Interrupted" => tr(lang, "Interrupted", "已中断"),
        _ => text,
    }
}

/// Longer than any row is wide; the row itself cuts it off with an ellipsis.
const SUMMARY_MAX_CHARS: usize = 200;

/// Extracts a calm, human-scannable tool summary so collapsed activity pills never dump
/// raw multi-line shell scripts (`PID=$(pgrep ...) WID=$(swift -e ...)`).
fn clean_tool_summary(tc: &ToolCall) -> String {
    let name = tc.name.trim();
    // What the agent said the call is for beats anything read off the call itself.
    if let Some(intent) = ["i", "description"]
        .iter()
        .find_map(|k| tc.input.get(k)?.as_str().map(str::trim).filter(|s| !s.is_empty()))
    {
        return intent.chars().take(SUMMARY_MAX_CHARS).collect();
    }
    if let Some(path) = tc
        .input
        .get("path")
        .or_else(|| tc.input.get("file_path"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        && !path.is_empty()
    {
        let short = path.rsplit('/').next().unwrap_or(path);
        return if name.is_empty() {
            short.to_string()
        } else {
            format!("{name} · {short}")
        };
    }
    let raw = tc.summary.trim();
    if raw.is_empty() {
        return name.to_string();
    }
    let mut s = raw
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#') && *l != "set -e" && *l != "set -euo pipefail")
        .unwrap_or(raw)
        .trim();
    if s.starts_with("PID=")
        || s.starts_with("WID=")
        || s.contains("CGWindowList")
        || s.contains("osascript -e")
    {
        return if name.is_empty() {
            "shell command".to_string()
        } else {
            format!("{name} command")
        };
    }
    // Strip flattened leading shell boilerplate (`set -e`, `set -euo pipefail`, `VAR=val `).
    loop {
        let before = s;
        for prefix in ["set -e ", "set -euo pipefail ", "set -o pipefail "] {
            if let Some(rest) = s.strip_prefix(prefix) {
                s = rest.trim_start();
            }
        }
        if let Some((tok, rest)) = s.split_once(char::is_whitespace)
            && let Some((k, v)) = tok.split_once('=')
            && !k.is_empty()
            && !v.starts_with("$(")
            && k.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            let next = rest.trim_start();
            if !next.is_empty() {
                s = next;
            }
        }
        if s == before {
            break;
        }
    }
    s.chars().take(SUMMARY_MAX_CHARS).collect()
}

fn latest_live_activity(items: &[ChatItem], lang: Lang) -> String {
    for it in items.iter().rev() {
        match &it.kind {
            ChatItemKind::Tool(tc) if !tc.done => {
                let sum = clean_tool_summary(tc);
                if !sum.is_empty() {
                    return sum;
                }
            }
            ChatItemKind::Thinking { .. } => {
                return tr(lang, "Thinking…", "思考中…").to_string();
            }
            ChatItemKind::Assistant { .. } | ChatItemKind::User { .. } => break,
            _ => {}
        }
    }
    tr(lang, "Working…", "执行中…").to_string()
}
use crate::theme::{KarasTheme, font_family, with_alpha};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveSurface {
    #[default]
    Chat,
    Split,
    Terminal,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PendingAttachment {
    pub name: String,
    pub path: String,
}

pub struct ChatHeaderProps<'a> {
    pub pane: Option<&'a HerdrPane>,
    pub bot: Option<&'a KarasBot>,
    pub surface: ActiveSurface,
    pub inspector_open: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub on_nav_back: Arc<dyn Fn() + 'static>,
    pub on_nav_forward: Arc<dyn Fn() + 'static>,
    pub on_switch_surface: Arc<dyn Fn(ActiveSurface) + 'static>,
}

/// Unified 28x28 borderless ghost icon button shared across header chrome (matching sidebar buttons).
pub fn header_icon_btn(
    id: &'static str,
    icon: &'static str,
    active: bool,
    show_dot: bool,
    th: KarasTheme,
) -> gpui::Stateful<Div> {
    let dot_col: gpui::Hsla = if th.dark {
        gpui::rgb(0xC88D6E).into()
    } else {
        gpui::rgb(0xC27850).into()
    };
    div()
        .key(id)
        .relative()
        .size(px(28.0))
        .rounded(px(7.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::PointingHand)
        .bg(if active {
            th.selected
        } else {
            hsla(0.0, 0.0, 0.0, 0.0)
        })
        .hover(move |s| s.bg(th.hover))
        .active(|s| s.opacity(0.68))
        .child(svg_icon(
            icon,
            14.5,
            if active { th.fg } else { th.muted_fg },
        ))
        .when(show_dot, |d| {
            d.child(
                div()
                    .absolute()
                    .top(px(5.0))
                    .right(px(5.0))
                    .size(px(5.5))
                    .rounded(px(99.0))
                    .bg(dot_col),
            )
        })
}

fn history_nav_btn(
    id: &'static str,
    icon: &'static str,
    enabled: bool,
    th: KarasTheme,
) -> gpui::Stateful<Div> {
    div()
        .key(id)
        .size(px(24.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .opacity(if enabled { 0.65 } else { 0.22 })
        .when(enabled, |d| {
            d.cursor(CursorStyle::PointingHand)
                .hover(move |s| s.opacity(1.0).bg(th.hover))
                .active(|s| s.opacity(0.45))
        })
        .child(svg_icon(icon, 13.5, th.fg))
}

pub fn render_chat_header(p: ChatHeaderProps<'_>) -> Div {
    let th = p.theme;
    let lang = p.lang;
    let on_back = p.on_nav_back.clone();
    let on_fwd = p.on_nav_forward.clone();
    let on_surf = p.on_switch_surface.clone();
    let title = if let Some(bot) = p.bot {
        bot.name.clone()
    } else if let Some(pane) = p.pane {
        pane.conversation_title()
    } else {
        tr(lang, "Karas", "Karas").to_string()
    };

    let folder_name = if p.bot.is_some() {
        String::new()
    } else {
        p.pane
            .and_then(|pn| {
                if !pn.workspace_label.is_empty() {
                    Some(pn.workspace_label.clone())
                } else {
                    std::path::Path::new(&pn.cwd)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                }
            })
            .unwrap_or_default()
    };

    // Lower above a terminal, whose first row needs no distance from it. What is in it stays level
    // with the window's buttons.
    let cut = if p.surface == ActiveSurface::Chat { 0.0 } else { 6.0 };
    div()
        .h(px(44.0 - cut))
        .pt(px(cut))
        .pr(px(14.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .window_control_area(gpui::WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |ev, window, _| {
            if ev.click_count == 2 {
                window.titlebar_double_click();
            }
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .min_w_0()
                .flex_1()
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(1.0))
                        .mr(px(4.0))
                        .flex_shrink_0()
                        .child(
                            history_nav_btn("hdr-nav-back", "icons/chevron-left.svg", p.can_go_back, th)
                                .tooltip(tooltip_view(tr(lang, "Back", "后退"), Some("⌘["), th))
                                .when(p.can_go_back, |d| {
                                    d.on_click(move |_, _, _| on_back())
                                }),
                        )
                        .child(
                            history_nav_btn("hdr-nav-fwd", "icons/chevron-right.svg", p.can_go_forward, th)
                                .tooltip(tooltip_view(tr(lang, "Forward", "前进"), Some("⌘]"), th))
                                .when(p.can_go_forward, |d| {
                                    d.on_click(move |_, _, _| on_fwd())
                                }),
                        ),
                )
                .when(!folder_name.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(13.0))
                            .line_height(relative(1.0))
                            .text_color(with_alpha(th.muted_fg, 0.85))
                            .whitespace_nowrap()
                            .child(folder_name),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .line_height(relative(1.0))
                            .text_color(with_alpha(th.muted_fg, 0.40))
                            .child("/"),
                    )
                })
                .child(
                    div()
                        .min_w_0()
                        .text_size(px(13.0))
                        .line_height(relative(1.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.fg)
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(title),
                ),
        )
        .child({
            let active_seg = match p.surface {
                ActiveSurface::Chat => 0,
                ActiveSurface::Split => 1,
                ActiveSurface::Terminal => 2,
            };
            let on_pick_seg = Arc::new(move |idx: usize| {
                let next = match idx {
                    0 => ActiveSurface::Chat,
                    1 => ActiveSurface::Split,
                    _ => ActiveSurface::Terminal,
                };
                on_surf(next);
            });
            let modes = segmented_pill_control(
                "hdr-mode-thumb",
                vec![
                    SegmentedItem {
                        id: "hdr-mode-chat".into(),
                        icon: Some("icons/message-square.svg"),
                        label: None,
                        tooltip: Some((SharedString::from(tr(lang, "Chat view", "对话视图")), None)),
                    },
                    SegmentedItem {
                        id: "hdr-mode-split".into(),
                        icon: Some("icons/columns-2.svg"),
                        label: None,
                        tooltip: Some((
                            SharedString::from(tr(lang, "Split Chat & Terminal", "分屏对照")),
                            Some("⌘\\"),
                        )),
                    },
                    SegmentedItem {
                        id: "hdr-mode-term".into(),
                        icon: Some("icons/terminal.svg"),
                        label: None,
                        tooltip: Some((
                            SharedString::from(tr(lang, "Ghostty Terminal", "原生终端")),
                            Some("⌘⇧T"),
                        )),
                    },
                ],
                active_seg,
                30.0,
                28.0,
                th,
                on_pick_seg,
            );
            // The panel's button lies over this until the panel is there to have it.
            let has_agent = p.pane.is_some_and(HerdrPane::has_agent);
            let room = if has_agent { 41.0 } else { 28.0 };
            let beside_button = div()
                .h(px(28.0))
                .flex_shrink_0()
                .overflow_hidden()
                .flex()
                .items_center()
                .when(has_agent, |d| {
                    d.child(
                        div()
                            .w(px(1.0))
                            .h(px(14.0))
                            .mx(px(4.0))
                            .flex_shrink_0()
                            .bg(with_alpha(th.divider, 0.7)),
                    )
                });
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .flex_shrink_0()
                // Without an agent there is only the terminal.
                .when(has_agent, |d| d.child(modes))
                .child(with_fold("hdr-insp-room", p.inspector_open, beside_button, move |el, t| {
                    el.w(px(room * (1.0 - t)))
                }))
        })
}

// =========================================================================
// Chat Feed + Collapsible Activity Groups + Composer + Model/Effort Popovers
// =========================================================================

fn dictate_button(
    on: bool,
    hold: bool,
    on_dictate: Arc<dyn Fn(bool) + 'static>,
    th: KarasTheme,
    lang: Lang,
) -> AnyElement {
    let label = match (on, hold) {
        (true, true) => tr(lang, "Release to finish", "松开结束"),
        (true, false) => tr(lang, "Stop dictating", "停止听写"),
        (false, true) => tr(lang, "Hold to talk", "按住说话"),
        (false, false) => tr(lang, "Dictate", "语音听写"),
    };
    let button = div()
        .key("cmp-dictate-btn")
        .size(px(26.0))
        .flex_shrink_0()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::PointingHand)
        .bg(if on { with_alpha(th.danger, 0.16) } else { hsla(0.0, 0.0, 0.0, 0.0) })
        .when(!on, |d| d.hover(move |s| s.bg(th.hover)))
        .tooltip(tooltip_view(label, None, th))
        .child(svg_icon("icons/mic.svg", 13.5, if on { th.danger } else { th.muted_fg }));
    if hold {
        let (start, stop, stop_out) = (on_dictate.clone(), on_dictate.clone(), on_dictate);
        button
            .on_mouse_down(MouseButton::Left, move |_, _, _| start(true))
            .on_mouse_up(MouseButton::Left, move |_, _, _| stop(false))
            .on_mouse_up_out(MouseButton::Left, move |_, _, _| stop_out(false))
            .into_any_element()
    } else {
        button.on_click(move |_, _, _| on_dictate(!on)).into_any_element()
    }
}

pub struct ChatBodyCallbacks {
    /// Folds or unfolds a block: its key, and whether it is to be open.
    pub on_set_open: Arc<dyn Fn(String, bool) + 'static>,
    pub on_toggle_todos: Arc<dyn Fn() + 'static>,
    pub on_send: Arc<dyn Fn() + 'static>,
    pub on_interrupt: Arc<dyn Fn() + 'static>,
    pub on_attach_file: Arc<dyn Fn() + 'static>,
    /// Starts dictating into the composer, or with `false` stops.
    pub on_dictate: Arc<dyn Fn(bool) + 'static>,
    pub on_remove_attachment: Arc<dyn Fn(usize) + 'static>,
    pub on_toggle_model_menu: Arc<dyn Fn() + 'static>,
    pub on_select_model: Arc<dyn Fn(String) + 'static>,
    pub on_toggle_effort_menu: Arc<dyn Fn() + 'static>,
    pub on_select_effort: Arc<dyn Fn(String) + 'static>,
    pub on_openui_change: Arc<dyn Fn(String, String, serde_json::Value) + 'static>,
    pub on_openui_submit:
        Arc<dyn Fn(String, usize, Option<String>, String, BTreeMap<String, serde_json::Value>) + 'static>,
    pub on_copy_code: Arc<dyn Fn(String) + 'static>,
    pub on_open_lightbox: Arc<dyn Fn(LightboxItem) + 'static>,
    pub on_new_chat_cta: Arc<dyn Fn() + 'static>,
    pub on_core_action: Arc<dyn Fn() + 'static>,
    pub on_open_terminal: Arc<dyn Fn() + 'static>,
    pub on_load_earlier: Arc<dyn Fn() + 'static>,
    pub on_jump_to_latest: Arc<dyn Fn() + 'static>,
    pub on_feed_scroll: Arc<dyn Fn() + 'static>,
    pub on_answer_prompt: Arc<dyn Fn(usize) + 'static>,
    pub on_submit_prompt: Arc<dyn Fn() + 'static>,
    pub on_cancel_prompt: Arc<dyn Fn() + 'static>,
    pub on_compact_context: Arc<dyn Fn() + 'static>,
    pub on_pick_slash_cmd: Arc<dyn Fn(&'static str) + 'static>,
    pub on_find_prev: Arc<dyn Fn() + 'static>,
    pub on_find_next: Arc<dyn Fn() + 'static>,
    pub on_find_close: Arc<dyn Fn() + 'static>,
    pub on_copy_message: Arc<dyn Fn(String, String) + 'static>,
    pub on_quote_message: Arc<dyn Fn(String) + 'static>,
    pub on_quote_selection: Arc<dyn Fn() + 'static>,
    pub on_side_chat_selection: Arc<dyn Fn() + 'static>,
    pub on_copy_selection: Arc<dyn Fn() + 'static>,
    pub on_resend_message: Arc<dyn Fn(String) + 'static>,
    pub on_wheel_up: Arc<dyn Fn() + 'static>,
    pub on_drop_paths: Arc<dyn Fn(Vec<PathBuf>) + 'static>,
    pub on_send_queued_now: Arc<dyn Fn(usize) + 'static>,
    pub on_remove_queued: Arc<dyn Fn(usize) + 'static>,
    pub on_pick_file_mention: Arc<dyn Fn(String) + 'static>,
}
pub struct ChatBodyProps<'a> {
    pub cfg: &'a KarasConfig,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub svg_renderer: gpui::SvgRenderer,
    /// Why there are no sessions to show.
    pub core: Option<CoreNotice>,
    pub pane: Option<&'a HerdrPane>,
    pub bot: Option<&'a KarasBot>,
    pub transcript: &'a TranscriptSnapshot,
    /// A message that was sent but isn't in the transcript yet.
    pub sent: Option<&'a str>,
    /// Its first read is still running, so an empty transcript isn't final.
    pub transcript_loading: bool,
    /// Changes when another conversation is shown, to fade it in.
    pub shown_seq: u64,
    pub launch: &'a AgentLaunch,
    pub chat_scroll_handle: gpui::ScrollHandle,
    pub model_list_scroll: gpui::ScrollHandle,
    pub cached_git_branch: Option<&'a str>,
    pub chat_pinned_bottom: bool,
    pub visible_limit: usize,
    pub pending_prompt: Option<&'a PendingPrompt>,
    pub open_state: &'a OpenState,
    pub openui_form_state: &'a HashMap<String, BTreeMap<String, serde_json::Value>>,
    pub submitted_openui: &'a HashSet<String>,
    pub composer_input: Entity<KarasTextInput>,
    pub composer_has_text: bool,
    pub composer_focused: bool,
    pub dictating: bool,
    pub working_elapsed_secs: Option<u64>,
    /// It stopped working just now; what says so is still on its way out.
    pub working_leaving: bool,
    pub model_search_input: Entity<KarasTextInput>,
    pub model_search_query: &'a str,
    pub model_menu_open: bool,
    pub effort_menu_open: bool,
    pub slash_matches: &'a [&'static SlashCommandDef],
    pub slash_selected_idx: usize,
    pub attachments: &'a [PendingAttachment],
    pub status_banner: Option<&'a str>,
    pub find_open: bool,
    pub find_input: Entity<KarasTextInput>,
    pub find_query: &'a str,
    pub find_active_idx: usize,
    pub copied_msg_id: Option<&'a str>,
    pub queued_prompts: &'a [QueuedPrompt],
    pub file_mentions: &'a [String],
    pub file_mention_idx: usize,
    pub cb: ChatBodyCallbacks,
}

/// What the reader folded or unfolded by hand, and when, by block key. Anything not in here
/// follows the settings.
pub type OpenState = HashMap<String, (bool, Instant)>;

/// Whether a block is open, and whether it needs its content: also while it is still closing.
pub(crate) fn resolve_open(state: &OpenState, key: &str, default_open: bool) -> (bool, bool) {
    match state.get(key) {
        Some(&(open, at)) => (open, open || at.elapsed() < REVEAL_CLOSE),
        None => (default_open, default_open),
    }
}

/// The key of a session's list of tasks among what is folded or unfolded.
pub(crate) fn todos_key(pane_id: &str) -> String {
    format!("todos-{pane_id}")
}

fn is_todo_done(status: &str) -> bool {
    matches!(status, "completed" | "done")
}

enum FeedBlock<'a> {
    Single(&'a ChatItem),
    ActivityGroup {
        key: String,
        items: Vec<&'a ChatItem>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FindMatchState {
    None,
    Matched,
    Active,
}

fn block_matches_query(block: &FeedBlock<'_>, needle_lower: &str) -> bool {
    match block {
        FeedBlock::Single(item) => match &item.kind {
            ChatItemKind::User { text, .. }
            | ChatItemKind::Assistant { text }
            | ChatItemKind::Notice { text }
            | ChatItemKind::Error { text } => text.to_lowercase().contains(needle_lower),
            _ => false,
        },
        FeedBlock::ActivityGroup { items, .. } => items.iter().any(|it| match &it.kind {
            ChatItemKind::Thinking { text } => text.to_lowercase().contains(needle_lower),
            ChatItemKind::Tool(tc) => {
                tc.name.to_lowercase().contains(needle_lower)
                    || tc.summary.to_lowercase().contains(needle_lower)
                    || tc
                        .result
                        .as_deref()
                        .is_some_and(|r| r.to_lowercase().contains(needle_lower))
            }
            _ => false,
        }),
    }
}

fn group_chat_items(items: &[ChatItem]) -> Vec<FeedBlock<'_>> {
    let mut blocks = Vec::new();
    let mut pending: Vec<&ChatItem> = Vec::new();
    for item in items {
        match &item.kind {
            ChatItemKind::Thinking { .. } | ChatItemKind::Tool(_) => {
                pending.push(item);
            }
            _ => {
                if !pending.is_empty() {
                    let key = format!("grp-{}", pending[0].id);
                    blocks.push(FeedBlock::ActivityGroup {
                        key,
                        items: std::mem::take(&mut pending),
                    });
                }
                blocks.push(FeedBlock::Single(item));
            }
        }
    }
    if !pending.is_empty() {
        let key = format!("grp-{}", pending[0].id);
        blocks.push(FeedBlock::ActivityGroup {
            key,
            items: pending,
        });
    }
    blocks
}

/// Computes the exact direct-child index inside `chat-feed-scroll` for the active `Cmd+F` match
/// so `ScrollHandle::scroll_to_item(idx)` scrolls the matching message straight into view.
pub fn chat_find_match_scroll_index(
    items: &[ChatItem],
    total_items: usize,
    visible_limit: usize,
    query: &str,
    active_idx: usize,
) -> Option<usize> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return None;
    }
    let total_mem = items.len();
    let all_blocks = group_chat_items(items);
    let block_cap = (visible_limit / 2).max(28);
    let block_start = all_blocks.len().saturating_sub(block_cap);
    let older_in_mem: usize = all_blocks[..block_start]
        .iter()
        .map(|b| match b {
            FeedBlock::Single(_) => 1,
            FeedBlock::ActivityGroup { items, .. } => items.len(),
        })
        .sum();
    let older_count = older_in_mem + total_items.saturating_sub(total_mem);
    let blocks: Vec<FeedBlock<'_>> = all_blocks.into_iter().skip(block_start).collect();
    let matches: Vec<usize> = blocks
        .iter()
        .enumerate()
        .filter_map(|(idx, blk)| block_matches_query(blk, &needle).then_some(idx))
        .collect();
    if matches.is_empty() {
        return None;
    }
    let matched_block_idx = matches[active_idx % matches.len()];
    let offset = usize::from(older_count > 0);
    Some(offset + matched_block_idx)
}

fn markdown_ctx<'a>(
    p: &'a ChatBodyProps<'_>,
    cwd: &'a str,
    message_id: &'a str,
    theme: KarasTheme,
    font_size: f32,
) -> MarkdownRenderCtx<'a> {
    MarkdownRenderCtx {
        message_id,
        cwd,
        theme,
        lang: p.lang,
        font_size,
        svg_renderer: p.svg_renderer.clone(),
        openui_form_state: p.openui_form_state,
        submitted_openui: p.submitted_openui,
        on_openui_change: p.cb.on_openui_change.clone(),
        on_openui_submit: p.cb.on_openui_submit.clone(),
        on_copy_code: p.cb.on_copy_code.clone(),
        on_open_lightbox: p.cb.on_open_lightbox.clone(),
    }
}

/// Lets what is scrolled under the header fade out instead of being cut off.
fn under_header(cfg: &KarasConfig, th: KarasTheme) -> Div {
    let edge = div().absolute().top_0().left_0().right_0();
    if KarasTheme::is_see_through(cfg) {
        // A fade would show as a band there.
        return edge.h(px(1.0)).bg(with_alpha(th.divider, 0.55));
    }
    let ground = th.main_fill(cfg);
    edge.h(px(28.0)).bg(gpui::linear_gradient(
        180.0,
        gpui::linear_color_stop(ground, 0.0),
        gpui::linear_color_stop(with_alpha(ground, 0.0), 1.0),
    ))
}

/// Keeps a conversation that is at its end there when what is below it grows or shrinks. Must fill
/// the same space and come before the feed, which then moves within the same frame.
fn follow_resize(scroll: ScrollHandle, at_end: bool) -> impl IntoElement {
    canvas(
        move |bounds, _, _| {
            // Every step counts: the last ones of an animation are tiny.
            if at_end && bounds.size.height != scroll.bounds().size.height {
                scroll.scroll_to_bottom();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

pub fn render_chat_body(p: ChatBodyProps<'_>) -> Div {
    let th = p.theme;
    let lang = p.lang;
    let chat_font = (p.cfg.chat.font_size as f32).clamp(10.0, 24.0);
    let cwd = p
        .pane
        .map(|pn| pn.cwd.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(p.transcript.settings.cwd.as_str());

    // Special case: no pane selected at all -> sleek Karas welcome landing.
    if p.pane.is_none() {
        let (title, text, button) = match p.core {
            Some(core) => {
                let act = core.action.map(|job| (job.label(lang), p.cb.on_core_action.clone()));
                (core.text, SharedString::from(core.detail), act)
            }
            None => (
                "Karas",
                tr(
                    lang,
                    "Select a running agent from the sidebar or start a new session.",
                    "从左侧栏选择运行中的 Agent，或新建会话。",
                )
                .into(),
                Some((tr(lang, "New Session", "新建会话"), p.cb.on_new_chat_cta.clone())),
            ),
        };
        return div()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(28.0))
            .child(
                div()
                    .w(px(440.0))
                    .p(px(26.0))
                    .rounded(px(16.0))
                    .bg(with_alpha(th.card, 0.85))
                    .border_1()
                    .border_color(th.border)
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(12.0))
                    .child(svg_icon("icons/sparkles.svg", 28.0, th.primary))
                    .child(
                        div()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(th.fg)
                            .child(title),
                    )
                    .when(!text.is_empty(), |d| {
                        d.child(
                            div()
                                .w_full()
                                .text_size(px(13.0))
                                .text_color(th.muted_fg)
                                .text_center()
                                .child(text),
                        )
                    })
                    .when_some(button, |d, (label, on_press)| {
                        d.child(
                            div()
                                .key("welcome-btn")
                                .mt(px(6.0))
                                .px(px(16.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .bg(th.primary)
                                .cursor(CursorStyle::PointingHand)
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.primary_fg)
                                .on_click(move |_, _, _| on_press())
                                .child(label),
                        )
                    }),
            );
    }

    let pane = p.pane.unwrap();
    let is_working = pane.status == "working" || pane.status == "running";
    // Group first, then slice the tail N visible conversation blocks so a tool-heavy turn
    // (e.g., 80 consecutive tool/thinking events = 1 collapsed block) never hides the chat history!
    let total_mem = p.transcript.items.len();
    let all_blocks = group_chat_items(&p.transcript.items);
    let block_cap = (p.visible_limit / 2).max(28);
    let block_start = all_blocks.len().saturating_sub(block_cap);
    let older_in_mem: usize = all_blocks[..block_start]
        .iter()
        .map(|b| match b {
            FeedBlock::Single(_) => 1,
            FeedBlock::ActivityGroup { items, .. } => items.len(),
        })
        .sum();
    let older_on_disk = p.transcript.total_items.saturating_sub(total_mem);
    let older_count = older_in_mem + older_on_disk;

    let blocks: Vec<FeedBlock<'_>> = all_blocks.into_iter().skip(block_start).collect();
    let has_blocks = !blocks.is_empty();
    let find_needle = if p.find_open {
        p.find_query.trim().to_lowercase()
    } else {
        String::new()
    };
    let matched_block_indices: Vec<usize> = if find_needle.is_empty() {
        Vec::new()
    } else {
        blocks
            .iter()
            .enumerate()
            .filter_map(|(idx, blk)| block_matches_query(blk, &find_needle).then_some(idx))
            .collect()
    };
    let find_total = matched_block_indices.len();
    let find_active_pos = if find_total > 0 {
        p.find_active_idx % find_total
    } else {
        0
    };
    let active_block_idx = matched_block_indices.get(find_active_pos).copied();
    let matched_block_set: HashSet<usize> = matched_block_indices.iter().copied().collect();
    let mut feed_els: Vec<AnyElement> = Vec::new();
    if older_count > 0 {
        let on_earlier = p.cb.on_load_earlier.clone();
        let label = if lang == Lang::Zh {
            format!("↑ 加载更早消息（还有 {older_count} 条）")
        } else {
            format!("↑ Load earlier messages ({older_count} older)")
        };
        feed_els.push(
            div()
                .w_full()
                .pb(px(4.0))
                .flex()
                .justify_center()
                .child(
                    div()
                        .key("chat-load-earlier-btn")
                        .px(px(12.0))
                        .py(px(5.0))
                        .rounded(px(99.0))
                        .bg(th.muted)
                        .border_1()
                        .border_color(th.border)
                        .cursor(CursorStyle::PointingHand)
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.fg_secondary)
                        .hover(move |s| s.bg(th.hover).text_color(th.fg))
                        .on_click(move |_, _, _| on_earlier())
                        .child(label),
                )
                .into_any_element(),
        );
    }

    // Reasoning is secondary to the reply it led to.
    let quiet = KarasTheme {
        fg: th.muted_fg,
        ..th
    };

    if blocks.is_empty() && (p.transcript_loading || p.sent.is_some() || is_working) {
        // Nothing yet: the transcript fades in as soon as it is read.
    } else if blocks.is_empty() {
        let fresh = pane.is_new_conversation();
        let title = match p.bot {
            Some(bot) => bot.name.clone(),
            None if fresh => tr(lang, "New session", "新会话").to_string(),
            None => pane.conversation_title(),
        };
        let detail = if fresh {
            tr(lang, "Send a message to start.", "发条消息就能开始。")
        } else {
            tr(
                lang,
                "This conversation can only be shown in its terminal.",
                "这个会话的内容只能在终端里看。",
            )
        };
        let on_term = p.cb.on_open_terminal.clone();
        feed_els.push(
            div()
                .w_full()
                .pt(px(140.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.0))
                .child(match p.bot {
                    Some(bot) => render_bot_avatar(bot, 48.0, th),
                    None => render_agent_mark(pane.display_agent(), true, 32.0, th),
                })
                .child(
                    div()
                        .mt(px(6.0))
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(th.fg)
                        .child(title),
                )
                .when_some(p.bot.filter(|b| fresh && !b.base_prompt.is_empty()), |d, bot| {
                    d.child(
                        div()
                            .max_w(px(420.0))
                            .text_center()
                            .line_clamp(3)
                            .text_size(px(12.5))
                            .text_color(with_alpha(th.muted_fg, 0.8))
                            .child(bot.base_prompt.clone()),
                    )
                })
                .child(div().text_size(px(13.0)).text_color(th.muted_fg).child(detail))
                .when(!fresh, |d| {
                    d.child(
                        div()
                            .key("empty-open-term-btn")
                            .mt(px(6.0))
                            .px(px(12.0))
                            .py(px(5.0))
                            .rounded(px(7.0))
                            .bg(th.muted)
                            .border_1()
                            .border_color(th.border)
                            .cursor(CursorStyle::PointingHand)
                            .text_size(px(12.0))
                            .text_color(th.fg)
                            .hover(move |s| s.bg(th.hover))
                            .on_click(move |_, _, _| on_term())
                            .child(tr(lang, "Open terminal", "打开终端")),
                    )
                })
                .into_any_element(),
        );
    } else {
        for (block_idx, block) in blocks.into_iter().enumerate() {
            let find_state = if active_block_idx == Some(block_idx) {
                FindMatchState::Active
            } else if matched_block_set.contains(&block_idx) {
                FindMatchState::Matched
            } else {
                FindMatchState::None
            };
            match block {
                FeedBlock::ActivityGroup { key, items } => {
                    feed_els.push(render_activity_group(
                        &key,
                        &items,
                        p.open_state,
                        &p.cfg.chat.expand,
                        pane_is_working(pane) || !pane.blocked_kind.is_empty(),
                        find_state,
                        &|id, text| {
                            let mctx = markdown_ctx(&p, cwd, id, quiet, (chat_font - 1.0).max(10.0));
                            render_markdown_message(text, &mctx)
                        },
                        th,
                        lang,
                        p.cb.on_set_open.clone(),
                    ));
                }
                FeedBlock::Single(item) => match &item.kind {
                    ChatItemKind::User { text, images, sender } => {
                        let is_copied = p.copied_msg_id == Some(item.id.as_str());
                        feed_els.push(render_user_message(
                            &item.id,
                            &item.time,
                            text,
                            images,
                            sender.as_deref(),
                            cwd,
                            chat_font,
                            is_copied,
                            find_state,
                            th,
                            lang,
                            p.cb.on_open_lightbox.clone(),
                            p.cb.on_copy_message.clone(),
                            p.cb.on_quote_message.clone(),
                            p.cb.on_resend_message.clone(),
                        ));
                    }
                    ChatItemKind::Assistant { text } => {
                        let mctx = markdown_ctx(&p, cwd, &item.id, th, chat_font);
                        let grp = SharedString::from(format!("asst-msg-grp-{}", item.id));
                        let is_copied = p.copied_msg_id == Some(item.id.as_str());
                        feed_els.push(
                            div()
                                .relative()
                                .group(grp.clone())
                                .w_full()
                                .py(px(4.0))
                                .when(find_state != FindMatchState::None, |d| {
                                    let (border_a, bg_a) = if find_state == FindMatchState::Active {
                                        (0.78, 0.08)
                                    } else {
                                        (0.38, 0.04)
                                    };
                                    d.px(px(10.0))
                                        .py(px(8.0))
                                        .rounded(px(10.0))
                                        .border_1()
                                        .border_color(with_alpha(th.primary, border_a))
                                        .bg(with_alpha(th.primary, bg_a))
                                })
                                .child(render_markdown_message(text, &mctx))
                                .child(render_msg_hover_bar(
                                    &item.id,
                                    &item.time,
                                    text,
                                    grp,
                                    is_copied,
                                    th,
                                    lang,
                                    p.cb.on_copy_message.clone(),
                                    p.cb.on_quote_message.clone(),
                                    None,
                                ))
                                .into_any_element(),
                        );
                    }
                    ChatItemKind::Notice { text } | ChatItemKind::Error { text } => {
                        let is_err = matches!(item.kind, ChatItemKind::Error { .. });
                        let is_short_divider =
                            !is_err && text.chars().count() <= 48 && !text.contains('\n');
                        if is_short_divider {
                            let line_col = if find_state == FindMatchState::Active {
                                with_alpha(th.primary, 0.72)
                            } else {
                                with_alpha(th.divider, 0.75)
                            };
                            feed_els.push(
                                div()
                                    .w_full()
                                    .py(px(8.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(div().flex_1().h(px(1.0)).bg(line_col))
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if find_state == FindMatchState::Active {
                                                th.primary
                                            } else {
                                                with_alpha(th.muted_fg, 0.78)
                                            })
                                            .whitespace_nowrap()
                                            .child(notice_label(text, lang).to_string()),
                                    )
                                    .child(div().flex_1().h(px(1.0)).bg(line_col))
                                    .into_any_element(),
                            );
                        } else {
                            let border_c = if find_state == FindMatchState::Active {
                                with_alpha(th.primary, 0.78)
                            } else if is_err {
                                with_alpha(th.danger, 0.30)
                            } else {
                                with_alpha(th.divider, 0.75)
                            };
                            feed_els.push(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .px(px(12.0))
                                    .py(px(8.0))
                                    .rounded(px(9.0))
                                    .bg(if is_err {
                                        with_alpha(th.danger, if th.dark { 0.08 } else { 0.05 })
                                    } else {
                                        with_alpha(th.card, 0.55)
                                    })
                                    .border_1()
                                    .border_color(border_c)
                                    .text_size(px(11.5))
                                    .line_height(relative(1.48))
                                    .text_color(if is_err {
                                        with_alpha(th.danger, 0.90)
                                    } else {
                                        th.muted_fg
                                    })
                                    .child(selectable_plain_text(
                                        format!("note-{}", item.id),
                                        text.clone(),
                                        th,
                                    ))
                                    .into_any_element(),
                            );
                        }
                    }
                    _ => {}
                },
            }
        }
    }
    if let Some(text) = p.sent {
        let bubble = render_user_message(
            "sent",
            "",
            text,
            &[],
            None,
            cwd,
            chat_font,
            false,
            FindMatchState::None,
            th,
            lang,
            p.cb.on_open_lightbox.clone(),
            p.cb.on_copy_message.clone(),
            p.cb.on_quote_message.clone(),
            p.cb.on_resend_message.clone(),
        );
        feed_els.push(div().w_full().opacity(0.72).child(bubble).into_any_element());
    }

    // The agent's tasks: a line while there are some to do, and a mark below the composer once
    // they are done. Either unfolds the list.
    let todos = &p.transcript.todos;
    let next_todo = todos
        .iter()
        .find(|t| t.status == "in_progress")
        .or_else(|| todos.iter().find(|t| t.status == "pending"));
    let todos_done = todos.iter().filter(|t| is_todo_done(&t.status)).count();
    let todos_open = resolve_open(p.open_state, &todos_key(&pane.id), false).0;
    let todo_count = format!("{todos_done}/{}", todos.len());
    let todo_line = next_todo.map(|next| {
        let label = if next.active_form.is_empty() { &next.content } else { &next.active_form };
        let on_toggle = p.cb.on_toggle_todos.clone();
        div()
            .key("todo-line")
            .w_full()
            .h(px(26.0))
            .px(px(4.0))
            .flex()
            .items_center()
            .gap(px(7.0))
            .cursor(CursorStyle::PointingHand)
            .text_size(px(12.0))
            .text_color(with_alpha(th.fg, 0.75))
            .hover(move |s| s.text_color(th.fg))
            .on_click(move |_, _, _| on_toggle())
            .child(rotating_chevron("todo-line-chev", todos_open, 12.0, th.muted_fg))
            .child(div().min_w_0().truncate().child(label.clone()))
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.0))
                    .font_family("JetBrainsMono Nerd Font Mono")
                    .text_color(with_alpha(th.muted_fg, 0.8))
                    .child(todo_count.clone()),
            )
    });
    let todo_list = (!todos.is_empty()).then(|| {
        let rows = todos.iter().map(|todo| {
            let current = todo.status == "in_progress";
            let mark = if is_todo_done(&todo.status) {
                svg_icon("icons/check.svg", 12.0, th.success).into_any_element()
            } else {
                let dot = if current { th.primary } else { with_alpha(th.muted_fg, 0.45) };
                status_dot(dot, 6.0).into_any_element()
            };
            div()
                .flex()
                .items_start()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(12.0))
                        .h(px(18.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(mark),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(if current { th.fg } else { th.muted_fg })
                        .child(todo.content.clone()),
                )
        });
        div()
            .key("todo-list")
            .w_full()
            .pb(px(8.0))
            .child(
                // Not `key`: it scrolls and has padding.
                div()
                    .id("todo-list-scroll")
                    .w_full()
                    .max_h(px(220.0))
                    .overflow_y_scroll()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(10.0))
                    .bg(th.card)
                    .border_1()
                    .border_color(th.divider)
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .children(rows),
            )
            .into_any_element()
    });
    let todo_list =
        Reveal::new(SharedString::from(format!("todo-list-{}", pane.id)), todos_open, todo_list);
    let todo_mark = (!todos.is_empty() && next_todo.is_none()).then(|| {
        let on_toggle = p.cb.on_toggle_todos.clone();
        div()
            .key("todo-mark")
            .flex()
            .items_center()
            .gap(px(4.5))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.text_color(th.fg))
            .on_click(move |_, _, _| on_toggle())
            .tooltip(tooltip_view(tr(lang, "All tasks done", "任务已全部完成"), None, th))
            .child(svg_icon("icons/check.svg", 11.0, th.success))
            .child(match lang {
                Lang::Zh => format!("{todo_count} 个任务"),
                Lang::En => format!("{todo_count} tasks"),
            })
            .child(rotating_chevron("todo-mark-chev", todos_open, 10.0, with_alpha(th.muted_fg, 0.68)))
    });

    // Current Model & Effort labels for Composer toolbar.
    let active_model_id = if !p.transcript.settings.model.is_empty() {
        p.transcript.settings.model.as_str()
    } else {
        p.launch.current_model.as_str()
    };
    let active_model_label = if active_model_id.is_empty() {
        tr(lang, "Default model", "默认模型").to_string()
    } else {
        p.launch.model_name(active_model_id)
    };
    let active_effort = if !p.transcript.settings.effort.is_empty() {
        p.transcript.settings.effort.as_str()
    } else if !p.launch.current_effort.is_empty() {
        p.launch.current_effort.as_str()
    } else {
        "medium"
    };
    let available_efforts = p.launch.efforts_for(active_model_id);

    let model_popover = p.model_menu_open.then(|| {
        let mq = p.model_search_query.trim().to_lowercase();
        let mut matched: Vec<&karas_core::models::AgentModelOption> = p
            .launch
            .models
            .iter()
            .filter(|m| {
                mq.is_empty()
                    || m.id.to_lowercase().contains(&mq)
                    || m.label.to_lowercase().contains(&mq)
                    || m.group.to_lowercase().contains(&mq)
            })
            .collect();

        // Sort cleanly by derived provider/sub-provider group (putting active model first when
        // unfiltered, and direct providers / specific gateways before `magpie / auto`).
        matched.sort_by(|a, b| {
            let a_sel = is_model_selected(a, active_model_id);
            let b_sel = is_model_selected(b, active_model_id);
            let a_grp = model_picker_group_key(a);
            let b_grp = model_picker_group_key(b);
            let a_rank = model_group_sort_rank(&a_grp);
            let b_rank = model_group_sort_rank(&b_grp);
            (
                !(mq.is_empty() && a_sel),
                a_rank,
                a_grp,
                a.id.as_str(),
            )
                .cmp(&(
                    !(mq.is_empty() && b_sel),
                    b_rank,
                    b_grp,
                    b.id.as_str(),
                ))
        });

        let total_matched = matched.len();
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut last_section = String::new();
        for (idx, m) in matched.into_iter().take(200).enumerate() {
            let selected = is_model_selected(m, active_model_id);
            let section = if mq.is_empty() && selected && idx == 0 {
                tr(lang, "Current", "当前使用").to_string()
            } else {
                model_picker_group_key(m)
            };
            if !section.is_empty() && section != last_section {
                let top_pad = if rows.is_empty() { 2.0 } else { 8.0 };
                last_section = section.clone();
                rows.push(
                    div()
                        .px(px(10.0))
                        .pt(px(top_pad))
                        .pb(px(3.0))
                        .text_size(px(10.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(with_alpha(th.muted_fg, 0.78))
                        .child(if section == "Other" {
                            tr(lang, "Other", "其他").to_string()
                        } else {
                            section
                        })
                        .into_any_element(),
                );
            }

            let (clean_title, is_auto_route) = format_model_picker_title(m);
            let mid = m.id.clone();
            let cb = p.cb.on_select_model.clone();
            let ctx_badge = (m.context_window > 0).then(|| compact_tokens(m.context_window));
            rows.push(
                div()
                    .key(SharedString::from(format!("mdl-opt-{idx}")))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(7.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .cursor(CursorStyle::PointingHand)
                    .bg(if selected {
                        th.selected
                    } else {
                        hsla(0.0, 0.0, 0.0, 0.0)
                    })
                    .hover(move |s| s.bg(th.hover))
                    .active(|s| s.opacity(0.72))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        cb(mid.clone());
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.5))
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .min_w_0()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex_shrink(1.0)
                                            .text_size(px(12.0))
                                            .font_weight(if selected {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::MEDIUM
                                            })
                                            .text_color(th.fg)
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .whitespace_nowrap()
                                            .child(clean_title),
                                    )
                                    .when(is_auto_route, |d| {
                                        d.child(
                                            div()
                                                .flex_shrink_0()
                                                .px(px(4.5))
                                                .py(px(0.5))
                                                .rounded(px(4.0))
                                                .bg(with_alpha(th.primary, 0.14))
                                                .text_size(px(9.5))
                                                .font_family("JetBrainsMono Nerd Font Mono")
                                                .text_color(th.primary)
                                                .child("auto"),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .font_family("JetBrainsMono Nerd Font Mono")
                                    .text_color(with_alpha(th.muted_fg, 0.78))
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(m.id.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .flex_shrink_0()
                            .when_some(ctx_badge, |d, badge| {
                                d.child(
                                    div()
                                        .px(px(5.5))
                                        .py(px(1.5))
                                        .rounded(px(5.0))
                                        .bg(th.muted)
                                        .text_size(px(10.0))
                                        .font_family("JetBrainsMono Nerd Font Mono")
                                        .text_color(th.muted_fg)
                                        .child(badge),
                                )
                            })
                            .when(selected, |d| {
                                d.child(svg_icon("icons/check.svg", 12.0, th.primary))
                            }),
                    )
                    .into_any_element(),
            );
        }
        if rows.is_empty() {
            rows.push(
                div()
                    .px(px(10.0))
                    .py(px(14.0))
                    .text_size(px(12.0))
                    .text_color(th.muted_fg)
                    .child(tr(lang, "No matching models", "无匹配模型"))
                    .into_any_element(),
            );
        }

        let pop_bottom = if is_working && p.pending_prompt.is_none() {
            166.0
        } else {
            116.0
        };
        popover_entrance(
            "cmp-model-pop-anim",
            div()
                .key("composer-model-popover")
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .absolute()
                .bottom(px(pop_bottom))
                .left(px(0.0))
                .w(px(380.0))
                .h(px(360.0))
                .rounded(px(12.0))
                .bg(th.popover)
                .border_1()
                .border_color(th.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(
                    div()
                        .p(px(8.0))
                        .border_b_1()
                        .border_color(th.divider)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .px(px(8.0))
                                .py(px(5.0))
                                .rounded(px(7.0))
                                .bg(th.muted)
                                .border_1()
                                .border_color(th.border)
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(svg_icon("icons/search.svg", 12.0, th.muted_fg))
                                .child(div().flex_1().min_w_0().child(p.model_search_input.clone())),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .px(px(5.5))
                                .py(px(2.0))
                                .rounded(px(5.0))
                                .bg(with_alpha(th.fg, if th.dark { 0.06 } else { 0.05 }))
                                .text_size(px(10.0))
                                .font_family("JetBrainsMono Nerd Font Mono")
                                .text_color(th.muted_fg)
                                .child(format!("{total_matched}")),
                        ),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .id("mdl-list-scroll")
                                .track_scroll(&p.model_list_scroll)
                                .on_scroll(|_, _, cx| cx.stop_propagation())
                                .flex_1()
                                .min_h_0()
                                .p(px(6.0))
                                .pr(px(12.0))
                                .overflow_y_scroll()
                                .child(
                                    div()
                                        .w_full()
                                        .flex()
                                        .flex_col()
                                        .gap(px(1.0))
                                        .children(rows),
                                ),
                        )
                        .children(render_overlay_scrollbar(&p.model_list_scroll, th)),
                ),
        )
    });

    // Optional Effort picker popover.
    let effort_popover = p.effort_menu_open.then(|| {
        let levels = if available_efforts.is_empty() {
            vec![
                "low".to_string(),
                "medium".to_string(),
                "high".to_string(),
                "xhigh".to_string(),
            ]
        } else {
            available_efforts
        };
        let mut pills = Vec::new();
        for lvl in levels {
            let selected = lvl == active_effort;
            let l_clone = lvl.clone();
            let cb = p.cb.on_select_effort.clone();
            pills.push(
                div()
                    .key(SharedString::from(format!("eff-opt-{lvl}")))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(7.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor(CursorStyle::PointingHand)
                    .bg(if selected {
                        th.selected
                    } else {
                        hsla(0.0, 0.0, 0.0, 0.0)
                    })
                    .hover(move |s| s.bg(th.hover))
                    .active(|s| s.opacity(0.72))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        cb(l_clone.clone());
                    })
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(th.fg)
                            .child(lvl),
                    )
                    .when(selected, |d| {
                        d.child(svg_icon("icons/check.svg", 12.0, th.primary))
                    })
                    .into_any_element(),
            );
        }
        let pop_bottom = if is_working && p.pending_prompt.is_none() {
            166.0
        } else {
            116.0
        };
        popover_entrance(
            "cmp-effort-pop-anim",
            div()
                .key("composer-effort-popover")
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .absolute()
                .bottom(px(pop_bottom))
                .left(px(156.0))
                .w(px(180.0))
                .p(px(6.0))
                .rounded(px(10.0))
                .bg(th.popover)
                .border_1()
                .border_color(th.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .children(pills),
        )
    });

    let att_strip = render_attachment_strip(
        p.attachments,
        th,
        p.cb.on_remove_attachment.clone(),
    );
    let slash_popover = (!p.slash_matches.is_empty()).then(|| {
        popover_entrance(
            "chat-slash-pop-anim",
            div().child(render_slash_popover(
                p.slash_matches,
                p.slash_selected_idx,
                th,
                lang,
                p.cb.on_pick_slash_cmd.clone(),
            )),
        )
    });
    let queue_strip = render_prompt_queue_strip(
        p.queued_prompts,
        th,
        lang,
        p.cb.on_send_queued_now.clone(),
        p.cb.on_remove_queued.clone(),
    );
    let file_mention_popover = (!p.file_mentions.is_empty()).then(|| {
        popover_entrance(
            "chat-file-mention-pop-anim",
            div().child(render_file_mention_popover(
                p.file_mentions,
                p.file_mention_idx,
                th,
                p.cb.on_pick_file_mention.clone(),
            )),
        )
    });
    let on_attach = p.cb.on_attach_file.clone();
    let on_model_btn = p.cb.on_toggle_model_menu.clone();
    let on_effort_btn = p.cb.on_toggle_effort_menu.clone();
    let on_send = p.cb.on_send.clone();
    let on_interrupt = p.cb.on_interrupt.clone();

    let prompt_card = p.pending_prompt.map(|prompt| {
        rise_in(
            "chat-prompt-card-rise",
            8.0,
            200,
            div().w_full().max_w(px(CHAT_COL_MAX_W)).mx_auto().child(
                render_pending_prompt_card(
                    prompt,
                    th,
                    lang,
                    p.cb.on_answer_prompt.clone(),
                    p.cb.on_submit_prompt.clone(),
                    p.cb.on_cancel_prompt.clone(),
                ),
            ),
        )
    });

    // What the agent is doing: a line of its own above the composer, whose size it leaves alone.
    let working_line = ((is_working || p.working_leaving) && p.pending_prompt.is_none()).then(|| {
        let live_label = latest_live_activity(&p.transcript.items, lang);
        let elapsed_str = p.working_elapsed_secs.map(format_elapsed_mmss);
        div()
            .key("chat-working-line")
            .w_full()
            .h(px(28.0))
            .px(px(4.0))
            .pb(px(6.0))
            .flex()
            .items_center()
            .gap(px(7.0))
            .child(spinning_svg(
                "chat-working-spin",
                "icons/loader.svg",
                12.0,
                with_alpha(th.muted_fg, 0.85),
            ))
            .child(div().min_w_0().child(shimmer_text(
                "chat-working-shimmer",
                live_label,
                12.0,
                with_alpha(th.fg, 0.42),
                with_alpha(th.fg, 0.88),
            )))
            .when_some(elapsed_str, |d, clock| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.0))
                        .font_family("JetBrainsMono Nerd Font Mono")
                        .text_color(with_alpha(th.muted_fg, 0.7))
                        .child(clock),
                )
            })
            .into_any_element()
    });
    let working_line = Reveal::new(
        SharedString::from(format!("chat-working-{}", pane.id)),
        is_working && p.pending_prompt.is_none(),
        working_line,
    );

    let stop_btn = (is_working && p.pending_prompt.is_none()).then(|| {
        div()
            .key("cmp-stop-btn")
            .size(px(26.0))
            .rounded_full()
            .bg(with_alpha(th.fg, 0.12))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(with_alpha(th.fg, 0.20)))
            .active(|s| s.opacity(0.68))
            .tooltip(tooltip_view(tr(lang, "Stop current turn", "停止当前任务"), None, th))
            .on_click(move |_, _, _| on_interrupt())
            .child(div().size(px(9.0)).rounded(px(2.0)).bg(th.fg))
    });

    let can_send = p.composer_has_text || !p.attachments.is_empty();
    let on_compact = p.cb.on_compact_context.clone();
    let folder_disp = p
        .pane
        .and_then(|pn| {
            if !pn.workspace_label.is_empty() {
                Some(pn.workspace_label.clone())
            } else {
                std::path::Path::new(&pn.cwd)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
            }
        })
        .unwrap_or_default();
    let branch_disp = if !p.transcript.settings.git_branch.is_empty() {
        Some(p.transcript.settings.git_branch.clone())
    } else {
        p.cached_git_branch
            .filter(|b| !b.is_empty())
            .map(ToOwned::to_owned)
    };
    let ctx_tokens = p.transcript.settings.context_tokens;
    let model_id = if !p.transcript.settings.model.is_empty() {
        p.transcript.settings.model.as_str()
    } else {
        p.launch.current_model.as_str()
    };
    let ctx_max = if p.transcript.settings.context_window > 0 {
        p.transcript.settings.context_window
    } else {
        p.launch.context_window_of(model_id)
    };
    let ctx_meta = (ctx_max > 0 && p.pane.is_some()).then(|| {
        let ratio = (ctx_tokens as f32 / ctx_max as f32).clamp(0.0, 1.0);
        let dot_col = th.context_tier_color(ratio as f64 * 100.0);
        let label = format!(
            "{} / {}",
            compact_tokens(ctx_tokens),
            compact_tokens(ctx_max)
        );
        (dot_col, label)
    });
    let card_border = if p.composer_focused {
        with_alpha(th.fg, if th.dark { 0.24 } else { 0.28 })
    } else {
        with_alpha(th.border, 0.88)
    };
    let meta_fg = with_alpha(th.muted_fg, 0.68);

    let composer = div()
        .w_full()
        .px(px(CHAT_COL_PAD_X))
        .pb(px(12.0))
        .pt(px(2.0))
        .flex()
        .flex_col()
        .items_center()
        .children(prompt_card)
        .child(
            div()
                .w_full()
                .max_w(px(CHAT_COL_MAX_W))
                .relative()
                .flex()
                .flex_col()
                .children(todo_line)
                .child(todo_list)
                .child(working_line)
                .children(queue_strip)
                .when_some(p.status_banner, |d, msg| {
                    d.child(
                        div()
                            .mb(px(6.0))
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(7.0))
                            .bg(with_alpha(th.primary, 0.14))
                            .text_size(px(11.5))
                            .text_color(th.fg)
                            .child(msg.to_string()),
                    )
                })
                .child(
                    div()
                        .w_full()
                        .pt(px(11.0))
                        .pb(px(8.0))
                        .rounded(px(14.0))
                        .bg(th.card)
                        .border_1()
                        .border_color(card_border)
                        .when(p.composer_focused, |d| d.shadow_sm())
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .when_some(att_strip, |d, strip| {
                            d.child(div().px(px(14.0)).child(strip))
                        })
                        .child(
                            div()
                                .key("composer-input")
                                .w_full()
                                .px(px(14.0))
                                .min_h(px(28.0))
                                .child(p.composer_input.clone()),
                        )
                        .child(
                            div()
                                .h(px(28.0))
                                .pl(px(8.0))
                                .pr(px(10.0))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .flex()
                                        .items_center()
                                        .gap(px(3.0))
                                        .child(
                                            div()
                                                .key("cmp-attach-btn")
                                                .size(px(26.0))
                                                .flex_shrink_0()
                                                .rounded_full()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor(CursorStyle::PointingHand)
                                                .hover(move |s| s.bg(th.hover))
                                                .active(|s| s.opacity(0.68))
                                                .tooltip(tooltip_view(
                                                    tr(lang, "Attach files or drop here", "添加附件或拖入文件"),
                                                    None,
                                                    th,
                                                ))
                                                .on_click(move |_, _, _| on_attach())
                                                .child(svg_icon(
                                                    "icons/paperclip.svg",
                                                    13.5,
                                                    th.muted_fg,
                                                )),
                                        )
                                        .when(p.cfg.voice.enabled, |d| {
                                            d.child(dictate_button(
                                                p.dictating,
                                                p.cfg.voice.mode == "hold",
                                                p.cb.on_dictate.clone(),
                                                th,
                                                lang,
                                            ))
                                        })
                                        .child(
                                            div()
                                                .key("cmp-model-btn")
                                                .min_w_0()
                                                .flex_shrink(1.0)
                                                .h(px(26.0))
                                                .px(px(8.0))
                                                .rounded(px(7.0))
                                                .bg(if p.model_menu_open {
                                                    th.selected
                                                } else {
                                                    hsla(0.0, 0.0, 0.0, 0.0)
                                                })
                                                .flex()
                                                .items_center()
                                                .gap(px(4.5))
                                                .cursor(CursorStyle::PointingHand)
                                                .hover(move |s| s.bg(th.hover))
                                                .active(|s| s.opacity(0.70))
                                                .on_click(move |_, _, _| on_model_btn())
                                                .child(
                                                    div()
                                                        .min_w_0()
                                                        .flex_shrink(1.0)
                                                        .max_w(px(210.0))
                                                        .text_size(px(12.0))
                                                        .line_height(relative(1.4))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(with_alpha(th.fg, 0.86))
                                                        .overflow_hidden()
                                                        .text_ellipsis()
                                                        .whitespace_nowrap()
                                                        .child(active_model_label),
                                                )
                                                .child(svg_icon(
                                                    "icons/chevron-down.svg",
                                                    11.0,
                                                    th.muted_fg,
                                                )),
                                        )
                                        .child(
                                            div()
                                                .key("cmp-effort-btn")
                                                .flex_shrink_0()
                                                .h(px(26.0))
                                                .px(px(8.0))
                                                .rounded(px(7.0))
                                                .bg(if p.effort_menu_open {
                                                    th.selected
                                                } else {
                                                    hsla(0.0, 0.0, 0.0, 0.0)
                                                })
                                                .flex()
                                                .items_center()
                                                .gap(px(4.5))
                                                .cursor(CursorStyle::PointingHand)
                                                .hover(move |s| s.bg(th.hover))
                                                .active(|s| s.opacity(0.70))
                                                .on_click(move |_, _, _| on_effort_btn())
                                                .child(svg_icon(
                                                    "icons/sparkles.svg",
                                                    11.5,
                                                    th.muted_fg,
                                                ))
                                                .child(
                                                    div()
                                                        .text_size(px(12.0))
                                                        .line_height(relative(1.0))
                                                        .text_color(th.muted_fg)
                                                        .child(active_effort.to_string()),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .flex_shrink_0()
                                        .when_some(ctx_meta, |d, (dot_col, label)| {
                                            d.child(
                                                div()
                                                    .key("cmp-ctx-meta")
                                                    .h(px(24.0))
                                                    .px(px(7.0))
                                                    .rounded(px(6.0))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(5.0))
                                                    .cursor(CursorStyle::PointingHand)
                                                    .text_size(px(11.0))
                                                    .font_family("JetBrainsMono Nerd Font Mono")
                                                    .text_color(meta_fg)
                                                    .hover(move |s| s.bg(th.hover).text_color(th.fg))
                                                    .active(|s| s.opacity(0.70))
                                                    .tooltip(tooltip_view(
                                                        tr(lang, "Context usage · Click to /compact", "上下文用量 · 点击执行 /compact"),
                                                        None,
                                                        th,
                                                    ))
                                                    .on_click(move |_, _, _| on_compact())
                                                    .child(status_dot(dot_col, 5.5))
                                                    .child(label),
                                            )
                                        })
                                        // Beside the send button, never in its place: a second
                                        // click on that must not stop the agent.
                                        .children(stop_btn)
                                        .child(
                                            div()
                                                .key("cmp-send-btn")
                                                .size(px(26.0))
                                                .rounded_full()
                                                .bg(if can_send {
                                                    th.fg
                                                } else {
                                                    with_alpha(th.fg, 0.10)
                                                })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor(if can_send {
                                                    CursorStyle::PointingHand
                                                } else {
                                                    CursorStyle::Arrow
                                                })
                                                .when(can_send, |d| {
                                                    d.hover(move |s| s.opacity(0.88))
                                                        .active(|s| s.opacity(0.68))
                                                })
                                                .tooltip(tooltip_view(
                                                    if is_working {
                                                        tr(lang, "Queue message", "排队发送")
                                                    } else {
                                                        tr(lang, "Send message", "发送消息")
                                                    },
                                                    Some("↵"),
                                                    th,
                                                ))
                                                .on_click(move |_, _, _| on_send())
                                                .child(svg_icon(
                                                    "icons/arrow-up.svg",
                                                    13.5,
                                                    if can_send {
                                                        th.bg
                                                    } else {
                                                        with_alpha(th.muted_fg, 0.55)
                                                    },
                                                )),
                                        ),
                                ),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .pt(px(6.0))
                        .px(px(4.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .text_size(px(11.0))
                        .text_color(meta_fg)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(12.0))
                                .when(!folder_disp.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(4.5))
                                            .child(svg_icon("icons/folder.svg", 11.0, meta_fg))
                                            .child(folder_disp),
                                    )
                                })
                                .when_some(branch_disp, |d, br| {
                                    d.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(4.5))
                                            .child(svg_icon("icons/git-branch.svg", 11.0, meta_fg))
                                            .child(br),
                                    )
                                })
                                .children(todo_mark),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(with_alpha(th.muted_fg, 0.52))
                                .child(if is_working {
                                    tr(lang, "↵ queue · ⇧↵ newline", "↵ 排队发送 · ⇧↵ 换行")
                                } else {
                                    tr(lang, "↵ send · ⇧↵ newline", "↵ 发送 · ⇧↵ 换行")
                                }),
                        ),
                )
                .children(slash_popover)
                .children(file_mention_popover)
                .children(model_popover)
                .children(effort_popover),
        );
    let on_feed_scroll = p.cb.on_feed_scroll.clone();
    let on_wheel_up = p.cb.on_wheel_up.clone();
    let on_drop_paths = p.cb.on_drop_paths.clone();
    let on_jump = p.cb.on_jump_to_latest.clone();
    let max_scroll_y = f32::from(p.chat_scroll_handle.max_offset().y);
    let cur_scroll_y = f32::from(p.chat_scroll_handle.offset().y);
    let actually_scrolled_up = max_scroll_y > 40.0 && cur_scroll_y > -max_scroll_y + 64.0;
    let show_jump_pill = !p.chat_pinned_bottom && actually_scrolled_up && has_blocks;

    // Wrap each feed element as a direct child of `chat-feed-scroll` so `scroll_to_item(idx)`
    // scrolls accurately to every Cmd+F search match while keeping the 780px centered column.
    let total_feed_els = feed_els.len();
    let centered_rows: Vec<AnyElement> = feed_els
        .into_iter()
        .enumerate()
        .map(|(i, el)| {
            div()
                .w_full()
                .px(px(CHAT_COL_PAD_X))
                .when(i == 0, |d| d.pt(px(16.0)))
                // Between messages there is room for the actions of the upper one.
                .pb(px(if i + 1 == total_feed_els { 36.0 } else { 22.0 }))
                .child(
                    div()
                        .w_full()
                        .max_w(px(CHAT_COL_MAX_W))
                        .mx_auto()
                        .child(el),
                )
                .into_any_element()
        })
        .collect();

    let on_edge_scroll = p.cb.on_feed_scroll.clone();
    let selection_bar = render_selection_bar(
        Surface::Main,
        &p.chat_scroll_handle,
        vec![
            SelectionAction {
                id: "sel-quote",
                icon: "icons/message-square.svg",
                label: tr(lang, "Quote", "引用"),
                run: p.cb.on_quote_selection.clone(),
            },
            SelectionAction {
                id: "sel-side-chat",
                icon: "icons/columns-2.svg",
                label: tr(lang, "Side chat", "侧聊"),
                run: p.cb.on_side_chat_selection.clone(),
            },
            SelectionAction {
                id: "sel-copy",
                icon: "icons/copy.svg",
                label: tr(lang, "Copy", "复制"),
                run: p.cb.on_copy_selection.clone(),
            },
        ],
        th,
    );
    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .overflow_hidden()
        .flex()
        .flex_col()
        .drag_over::<ExternalPaths>(move |s, _, _, _| {
            s.border_2()
                .border_dashed()
                .border_color(with_alpha(th.primary, 0.72))
                .bg(with_alpha(th.primary, if th.dark { 0.04 } else { 0.03 }))
        })
        .on_drop::<ExternalPaths>(move |paths, _, _| {
            let dropped: Vec<PathBuf> = paths.paths().to_vec();
            if !dropped.is_empty() {
                on_drop_paths(dropped);
            }
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .relative()
                .flex()
                .flex_col()
                .child(selection_surface(
                    Surface::Main,
                    p.chat_scroll_handle.clone(),
                    move || on_edge_scroll(),
                ))
                .child(follow_resize(p.chat_scroll_handle.clone(), p.chat_pinned_bottom))
                .child(
                    div()
                        .key("chat-feed-scroll")
                        .track_scroll(&p.chat_scroll_handle)
                        .on_scroll(move |ev, _, _| {
                            let dy = match ev.delta {
                                ScrollDelta::Pixels(pt) => f32::from(pt.y),
                                ScrollDelta::Lines(pt) => pt.y * 20.0,
                            };
                            if dy > 1.5 {
                                on_wheel_up();
                            }
                            on_feed_scroll();
                        })
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .when(!p.cfg.chat.font.trim().is_empty(), |d| {
                            d.font_family(font_family(&p.cfg.chat.font))
                        })
                        .children(centered_rows)
                        .children(selection_bar)
                        .with_animation(
                            SharedString::from(format!("chat-shown-{}", p.shown_seq)),
                            Animation::new(Duration::from_millis(180)).with_easing(ease_out_expo),
                            |el, t| el.opacity(t),
                        ),
                )
                .when(f32::from(p.chat_scroll_handle.offset().y) < -2.0, |d| {
                    d.child(under_header(p.cfg, th))
                })
                .children(render_overlay_scrollbar(&p.chat_scroll_handle, th))
                .when(p.find_open, |d| {
                    let on_prev = p.cb.on_find_prev.clone();
                    let on_next = p.cb.on_find_next.clone();
                    let on_close = p.cb.on_find_close.clone();
                    let has_query = !find_needle.is_empty();
                    let badge_text = if find_total == 0 {
                        "0 / 0".to_string()
                    } else {
                        format!("{} / {}", find_active_pos + 1, find_total)
                    };
                    let find_bar = div()
                        .key("chat-find-bar")
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_scroll(|_, _, cx| cx.stop_propagation())
                        .w(px(336.0))
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(10.0))
                        .bg(th.popover)
                        .border_1()
                        .border_color(with_alpha(th.border, 0.9))
                        .shadow_lg()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .child(svg_icon("icons/search.svg", 13.0, th.muted_fg))
                        .child(div().flex_1().min_w_0().child(p.find_input.clone()))
                        .when(has_query, |b| {
                            b.child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(5.5))
                                    .py(px(1.5))
                                    .rounded(px(5.0))
                                    .bg(th.muted)
                                    .text_size(px(10.5))
                                    .font_family("JetBrainsMono Nerd Font Mono")
                                    .text_color(if find_total == 0 {
                                        th.danger
                                    } else {
                                        th.muted_fg
                                    })
                                    .child(badge_text),
                            )
                        })
                        .child(
                            div()
                                .key("chat-find-prev-btn")
                                .size(px(22.0))
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .opacity(if find_total > 0 { 0.85 } else { 0.35 })
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.opacity(1.0).bg(th.hover))
                                .on_click(move |_, _, _| on_prev())
                                .child(svg_icon("icons/chevron-left.svg", 12.5, th.fg)),
                        )
                        .child(
                            div()
                                .key("chat-find-next-btn")
                                .size(px(22.0))
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .opacity(if find_total > 0 { 0.85 } else { 0.35 })
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.opacity(1.0).bg(th.hover))
                                .on_click(move |_, _, _| on_next())
                                .child(svg_icon("icons/chevron-right.svg", 12.5, th.fg)),
                        )
                        .child(
                            div()
                                .key("chat-find-close-btn")
                                .size(px(22.0))
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .opacity(0.7)
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.opacity(1.0).bg(th.hover))
                                .on_click(move |_, _, _| on_close())
                                .child(svg_icon("icons/x.svg", 12.0, th.muted_fg)),
                        );
                    d.child(
                        div()
                            .absolute()
                            .top(px(10.0))
                            .right(px(20.0))
                            .child(popover_entrance("chat-find-bar-anim", find_bar)),
                    )
                })
                .when(show_jump_pill, |d| {
                    let pill = div()
                        .key("chat-jump-latest-btn")
                        .h(px(28.0))
                        .px(px(10.0))
                        .rounded_full()
                        .bg(with_alpha(th.popover, 0.95))
                        .border_1()
                        .border_color(with_alpha(th.border, 0.85))
                        .shadow_md()
                        .cursor(CursorStyle::PointingHand)
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.fg)
                        .hover(move |s| s.bg(th.hover))
                        .active(|s| s.opacity(0.72))
                        .on_click(move |_, _, _| on_jump())
                        .child(svg_icon("icons/chevron-down.svg", 13.0, th.fg))
                        .when(is_working, |b| {
                            b.child(pulsing_dot("chat-jump-live-dot", th.primary, 5.5))
                        });
                    d.child(
                        div()
                            .absolute()
                            .bottom(px(12.0))
                            .left_0()
                            .right_0()
                            .flex()
                            .justify_center()
                            .child(rise_in("chat-jump-pill-anim", 6.0, 180, pill)),
                    )
                }),
        )
        .child(composer)
}

/// Whether `m` is the model a session reports, with or without its provider prefix.
pub(crate) fn is_model_selected(
    m: &karas_core::models::AgentModelOption,
    active_model_id: &str,
) -> bool {
    let is_suffix = |long: &str, short: &str| {
        long.strip_suffix(short).is_some_and(|head| head.is_empty() || head.ends_with('/'))
    };
    !active_model_id.is_empty()
        && (is_suffix(active_model_id, &m.id) || is_suffix(&m.id, active_model_id))
}

/// Derives a clean section header from the model's real selector (`id`) and `group`
/// (e.g. `magpie/glm-gateway/gemini-4-neon` -> `"magpie / glm-gateway"`,
/// `magpie/auto/glm-5.3-flash` -> `"magpie / auto"`, `glm-gateway/claude-opus-5-5` -> `"glm-gateway"`).
pub(crate) fn model_picker_group_key(m: &karas_core::models::AgentModelOption) -> String {
    let parts: Vec<&str> = m.id.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() >= 3 {
        format!("{} / {}", parts[0], parts[1])
    } else if parts.len() == 2 {
        parts[0].to_string()
    } else if !m.group.is_empty() {
        m.group.clone()
    } else {
        "Other".to_string()
    }
}

fn model_group_sort_rank(group_key: &str) -> u8 {
    if group_key.ends_with("/ auto") || group_key == "auto" {
        2
    } else if group_key.starts_with("magpie / ") {
        1
    } else {
        0
    }
}

/// Strips Magpie's synthetic `" · routing group"` / `" · GLM Gateway"` suffix from the primary
/// model title because the section header and exact monospace selector already show the provider/route.
pub(crate) fn format_model_picker_title(m: &karas_core::models::AgentModelOption) -> (String, bool) {
    let is_auto = m.id.contains("/auto/")
        || m.label.to_ascii_lowercase().contains("routing group");
    let raw = m.display_name().trim();
    let title = if let Some((head, tail)) = raw.split_once(" · ") {
        let tl = tail.trim().to_ascii_lowercase();
        if tl == "routing group" || tl == "glm gateway" || tl == "chatgpt" || tl == "zcode" {
            head.trim().to_string()
        } else {
            raw.to_string()
        }
    } else {
        raw.to_string()
    };
    (title, is_auto)
}

/// Removes redundant `[Image #1, 1568x1109]` placeholder tags (both standalone and inline prefixes)
/// from user text once the real image thumbnail renders visually.
fn clean_image_placeholder_lines(text: &str, has_rendered_images: bool) -> String {
    if !has_rendered_images {
        return text.to_string();
    }
    let mut out = Vec::new();
    for line in text.lines() {
        let mut rest = line.trim();
        while rest.starts_with("[Image #") {
            if let Some(end_idx) = rest.find(']')
                && end_idx <= 42
            {
                rest = rest[end_idx + 1..].trim_start();
            } else {
                break;
            }
        }
        if !rest.is_empty() {
            out.push(rest);
        }
    }
    out.join("\n").trim().to_string()
}

/// When a message was written, by the clock of `zone`.
fn format_msg_time<Z: TimeZone>(raw: &str, zone: &Z) -> Option<String>
where
    Z::Offset: std::fmt::Display,
{
    let at = DateTime::parse_from_rfc3339(raw.trim()).ok()?;
    Some(at.with_timezone(zone).format("%H:%M").to_string())
}

#[allow(clippy::too_many_arguments)]
fn render_msg_hover_bar(
    msg_id: &str,
    time: &str,
    raw_text: &str,
    grp_name: SharedString,
    is_copied: bool,
    th: KarasTheme,
    lang: Lang,
    on_copy: Arc<dyn Fn(String, String) + 'static>,
    on_quote: Arc<dyn Fn(String) + 'static>,
    on_resend: Option<Arc<dyn Fn(String) + 'static>>,
) -> AnyElement {
    let time_label = format_msg_time(time, &Local);
    let copy_id = msg_id.to_string();
    let copy_text = raw_text.to_string();
    let quote_text = raw_text.to_string();
    let resend_text = raw_text.to_string();
    div()
        // group_hover needs an id to redraw when the pointer enters the message.
        .key(SharedString::from(format!("msg-bar-{msg_id}")))
        .absolute()
        .top(relative(1.0))
        .right(px(0.0))
        .px(px(2.0))
        .py(px(1.0))
        .flex()
        .items_center()
        .gap(px(4.0))
        .opacity(if is_copied { 1.0 } else { 0.0 })
        .when(!is_copied, |d| {
            d.group_hover(grp_name, |s| s.opacity(1.0)).hover(|s| s.opacity(1.0))
        })
        .when_some(time_label, |d, t| {
            d.child(
                div()
                    .text_size(px(10.5))
                    .font_family("JetBrainsMono Nerd Font Mono")
                    .text_color(th.muted_fg)
                    .child(t),
            )
            .child(
                div()
                    .w(px(1.0))
                    .h(px(10.0))
                    .bg(with_alpha(th.divider, 0.85)),
            )
        })
        .child(
            div()
                .key(SharedString::from(format!("msg-quote-{msg_id}")))
                .px(px(4.0))
                .py(px(1.5))
                .rounded(px(5.0))
                .flex()
                .items_center()
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .active(|s| s.opacity(0.68))
                .tooltip(tooltip_view(
                    tr(lang, "Quote into composer", "引用到输入框"),
                    None,
                    th,
                ))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    on_quote(quote_text.clone());
                })
                .child(svg_icon("icons/message-square.svg", 11.0, th.muted_fg)),
        )
        .when_some(on_resend, |d, cb| {
            d.child(
                div()
                    .key(SharedString::from(format!("msg-resend-{msg_id}")))
                    .px(px(4.0))
                    .py(px(1.5))
                    .rounded(px(5.0))
                    .flex()
                    .items_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
                    .active(|s| s.opacity(0.68))
                    .tooltip(tooltip_view(
                        tr(lang, "Edit & resend", "编辑重发"),
                        None,
                        th,
                    ))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        cb(resend_text.clone());
                    })
                    .child(svg_icon("icons/refresh-cw.svg", 11.0, th.muted_fg)),
            )
        })
        .child(
            div()
                .key(SharedString::from(format!("msg-copy-{msg_id}")))
                .px(px(4.0))
                .py(px(1.5))
                .rounded(px(5.0))
                .flex()
                .items_center()
                .gap(px(3.5))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .active(|s| s.opacity(0.68))
                .tooltip(tooltip_view(tr(lang, "Copy message", "复制消息"), None, th))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    on_copy(copy_id.clone(), copy_text.clone());
                })
                .when(is_copied, |d| {
                    d.child(svg_icon("icons/check.svg", 11.5, th.success)).child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(th.success)
                            .child(tr(lang, "Copied", "已复制")),
                    )
                })
                .when(!is_copied, |d| {
                    d.child(svg_icon("icons/copy.svg", 11.5, th.muted_fg))
                }),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_user_message(
    msg_id: &str,
    time: &str,
    text: &str,
    images: &[String],
    sender: Option<&str>,
    cwd: &str,
    ui_font: f32,
    is_copied: bool,
    find_state: FindMatchState,
    th: KarasTheme,
    lang: Lang,
    on_open_lightbox: Arc<dyn Fn(LightboxItem) + 'static>,
    on_copy_message: Arc<dyn Fn(String, String) + 'static>,
    on_quote_message: Arc<dyn Fn(String) + 'static>,
    on_resend_message: Arc<dyn Fn(String) + 'static>,
) -> AnyElement {
    let grp = SharedString::from(format!("usr-msg-grp-{msg_id}"));
    let bubble_border = match find_state {
        FindMatchState::Active => with_alpha(th.primary, 0.82),
        FindMatchState::Matched => with_alpha(th.primary, 0.45),
        FindMatchState::None => th.border,
    };

    // Compact OpenUI submission echo pill instead of raw JSON!
    if let Some(echo) = parse_openui_echo(text) {
        let mut kv_chips = Vec::new();
        for (k, v) in &echo.values {
            let val_s = match v {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            kv_chips.push(
                div()
                    .px(px(7.0))
                    .py(px(2.0))
                    .rounded(px(5.0))
                    .bg(th.muted)
                    .text_size(px(11.0))
                    .text_color(th.muted_fg)
                    .child(format!("{k}: {val_s}"))
                    .into_any_element(),
            );
        }
        return div()
            .w_full()
            .group(grp.clone())
            .flex()
            .justify_end()
            .child(
                div()
                    .relative()
                    .max_w(px(620.0))
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(12.0))
                    .bg(th.card)
                    .border_1()
                    .border_color(bubble_border)
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(svg_icon("icons/check.svg", 13.0, th.success))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(th.fg)
                                    .child(format!(
                                        "{} · {}",
                                        tr(lang, "Submitted", "已提交"),
                                        echo.label
                                    )),
                            ),
                    )
                    .when(!kv_chips.is_empty(), |d| {
                        d.child(div().flex().flex_wrap().gap(px(5.0)).children(kv_chips))
                    })
                    .child(render_msg_hover_bar(
                        msg_id,
                        time,
                        text,
                        grp,
                        is_copied,
                        th,
                        lang,
                        on_copy_message,
                        on_quote_message,
                        Some(on_resend_message),
                    )),
            )
            .into_any_element();
    }

    // Decode real pasted/attached images (blob:sha256, data:image, or local paths) into GPU thumbnails.
    let mut img_els: Vec<AnyElement> = Vec::new();
    let mut decoded_any = false;
    for (idx, img_ref) in images.iter().enumerate() {
        if let Some(cached) = load_any_image_ref(img_ref, cwd) {
            decoded_any = true;
            let aspect = (cached.width as f32 / cached.height.max(1) as f32).clamp(0.4, 3.0);
            let (thumb_w, thumb_h) = if aspect >= 1.0 {
                let w = 220.0f32.min(cached.width as f32).max(96.0);
                let h = (w / aspect).clamp(64.0, 150.0);
                (h * aspect, h)
            } else {
                let h = 150.0f32.min(cached.height as f32).max(80.0);
                let w = (h * aspect).clamp(64.0, 220.0);
                (w, w / aspect)
            };
            let lb = on_open_lightbox.clone();
            let render_for_lb = cached.render.clone();
            let cw = cached.width;
            let ch = cached.height;
            let title_lb = format!("{} #{} ({cw}×{ch})", tr(lang, "Image", "图片"), idx + 1);
            img_els.push(
                div()
                    .key(SharedString::from(format!("usr-img-{msg_id}-{idx}")))
                    .w(px(thumb_w))
                    .h(px(thumb_h))
                    .rounded(px(9.0))
                    .overflow_hidden()
                    .border_1()
                    .border_color(with_alpha(th.border, 0.85))
                    .bg(th.code_bg)
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.border_color(th.primary))
                    .on_click(move |_, _, _| {
                        lb(LightboxItem {
                            title: title_lb.clone(),
                            render: render_for_lb.clone(),
                            width: cw,
                            height: ch,
                            source_path: None,
                        });
                    })
                    .child(
                        img(ImageSource::Render(cached.render))
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    )
                    .into_any_element(),
            );
        } else {
            // Clean compact fallback badge — never dump raw 70-character sha256 blob hashes!
            img_els.push(
                div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(7.0))
                    .bg(th.muted)
                    .border_1()
                    .border_color(with_alpha(th.border, 0.7))
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .child(svg_icon("icons/paperclip.svg", 11.5, th.muted_fg))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(th.muted_fg)
                            .child(format!("{} #{}", tr(lang, "Image", "图片"), idx + 1)),
                    )
                    .into_any_element(),
            );
        }
    }

    let clean_text = clean_image_placeholder_lines(text, decoded_any);

    div()
        .w_full()
        .min_w_0()
        .group(grp.clone())
        .flex()
        .justify_end()
        .child(
            div()
                .relative()
                .max_w(relative(0.84))
                .min_w_0()
                .px(px(13.0))
                .py(px(9.0))
                .rounded(px(14.0))
                .bg(th.user_bubble_bg)
                .border_1()
                .border_color(if find_state == FindMatchState::None {
                    with_alpha(th.border, 0.55)
                } else {
                    bubble_border
                })
                .flex()
                .flex_col()
                .gap(px(8.0))
                .when_some(sender, |d, sender| {
                    d.child(
                        div()
                            .text_size(px(11.0))
                            .text_color(th.muted_fg)
                            .child(format!("{} {sender}", tr(lang, "From", "来自"))),
                    )
                })
                .when(!img_els.is_empty(), |d| {
                    d.child(div().flex().flex_wrap().gap(px(8.0)).children(img_els))
                })
                .when(!clean_text.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(ui_font))
                            .line_height(px(ui_font * 1.52))
                            .text_color(th.fg)
                            .child(selectable_plain_text(
                                SharedString::from(format!("usr-sel-{msg_id}")),
                                clean_text,
                                th,
                            )),
                    )
                })
                .child(render_msg_hover_bar(
                    msg_id,
                    time,
                    text,
                    grp,
                    is_copied,
                    th,
                    lang,
                    on_copy_message,
                    on_quote_message,
                    Some(on_resend_message),
                )),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_activity_group(
    key: &str,
    items: &[&ChatItem],
    open_state: &OpenState,
    expand: &ExpandConfig,
    live: bool,
    find_state: FindMatchState,
    render_thinking: &dyn Fn(&str, &str) -> AnyElement,
    th: KarasTheme,
    lang: Lang,
    on_set_open: Arc<dyn Fn(String, bool) + 'static>,
) -> AnyElement {
    // Something that is to be shown unfolded can't hide in a folded group.
    let default_open = items.iter().any(|it| match &it.kind {
        ChatItemKind::Thinking { .. } => expand.thinking,
        ChatItemKind::Tool(tc) => expand.tool(tc.kind()),
        _ => false,
    });
    let (expanded, mounted) = resolve_open(open_state, key, default_open);
    let now_ms = chrono::Utc::now().timestamp_millis();
    let mut elapsed = None;
    let mut tool_count = 0usize;
    let mut think_count = 0usize;
    let mut total_add = 0usize;
    let mut total_rem = 0usize;
    let mut running = false;
    let mut last_summary = String::new();

    for it in items {
        match &it.kind {
            ChatItemKind::Thinking { .. } => think_count += 1,
            ChatItemKind::Tool(tc) => {
                tool_count += 1;
                total_add += tc.diff_added;
                total_rem += tc.diff_removed;
                running |= !tc.done && live;
                elapsed = tool_elapsed(tc, live, now_ms)
                    .filter(|_| !tc.done || items.len() == 1)
                    .or(elapsed);
                last_summary = clean_tool_summary(tc);
            }
            _ => {}
        }
    }

    let summary_text = if tool_count > 0 && think_count > 0 {
        format!(
            "{} · {}",
            if lang == Lang::Zh {
                format!("{tool_count} 次工具 · {think_count} 段思考")
            } else {
                let s = |n: usize| if n == 1 { "" } else { "s" };
                format!(
                    "{tool_count} tool{} · {think_count} thought{}",
                    s(tool_count),
                    s(think_count)
                )
            },
            last_summary
        )
    } else if tool_count > 0 {
        if tool_count == 1 {
            last_summary
        } else if lang == Lang::Zh {
            format!("{tool_count} 次工具 · {last_summary}")
        } else {
            format!("{tool_count} tools · {last_summary}")
        }
    } else if lang == Lang::Zh {
        format!("思考过程 ({think_count})")
    } else {
        format!("Reasoning ({think_count})")
    };

    let key_click = key.to_string();
    let card_border = match find_state {
        FindMatchState::Active => with_alpha(th.primary, 0.78),
        FindMatchState::Matched => with_alpha(th.primary, 0.42),
        FindMatchState::None => with_alpha(th.divider, 0.75),
    };
    let card = div()
        .w_full()
        .rounded(px(10.0))
        .bg(if find_state == FindMatchState::Active {
            with_alpha(th.primary, 0.08)
        } else {
            with_alpha(th.card, 0.62)
        })
        .border_1()
        .border_color(card_border)
        .overflow_hidden()
        .child(
            div()
                .key(SharedString::from(format!("act-hdr-{key}")))
                .h(px(34.0))
                .px(px(12.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .active(|s| s.opacity(0.76))
                .on_click({
                    let on_set_open = on_set_open.clone();
                    move |_, _, _| on_set_open(key_click.clone(), !expanded)
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .min_w_0()
                        .flex_1()
                        .child(rotating_chevron(
                            SharedString::from(format!("act-chev-{key}")),
                            expanded,
                            11.5,
                            with_alpha(th.muted_fg, 0.75),
                        ))
                        .child(if running {
                            spinning_svg(
                                SharedString::from(format!("act-spin-{key}")),
                                "icons/loader.svg",
                                12.0,
                                with_alpha(th.muted_fg, 0.85),
                            )
                        } else {
                            svg_icon("icons/sparkles.svg", 12.0, with_alpha(th.muted_fg, 0.72))
                                .into_any_element()
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.0))
                                .text_color(with_alpha(th.muted_fg, 0.88))
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(summary_text),
                        ),
                )
                .when_some(elapsed, |d, t| d.child(elapsed_label(t, th)))
                .when(total_add > 0 || total_rem > 0, |d| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .flex_shrink_0()
                            .text_size(px(11.0))
                            .font_family("JetBrainsMono Nerd Font Mono")
                            .when(total_add > 0, |s| {
                                s.child(div().text_color(th.success).child(format!("+{total_add}")))
                            })
                            .when(total_rem > 0, |s| {
                                s.child(div().text_color(th.danger).child(format!("-{total_rem}")))
                            }),
                    )
                }),
        );

    let body = mounted.then(|| {
        let mut rows: Vec<AnyElement> = Vec::new();
        for it in items {
            match &it.kind {
                ChatItemKind::Thinking { text } if tool_count == 0 && think_count == 1 => {
                    // The group's own header already says this is reasoning.
                    rows.push(
                        div()
                            .px(px(12.0))
                            .py(px(7.0))
                            .border_t_1()
                            .border_color(th.divider)
                            .child(render_thinking(&it.id, text))
                            .into_any_element(),
                    );
                }
                ChatItemKind::Thinking { text } => {
                    let tkey = format!("{key}:{}", it.id);
                    let (open, mounted) =
                        resolve_open(open_state, &tkey, expand.thinking || tool_count == 0);
                    rows.push(render_thinking_row(
                        tkey,
                        text,
                        open,
                        mounted.then(|| render_thinking(&it.id, text)),
                        th,
                        lang,
                        on_set_open.clone(),
                    ));
                }
                ChatItemKind::Tool(tc) => {
                    let tkey = format!("{key}:{}", tc.id);
                    let default_open = tool_count == 1 || tc.is_error || expand.tool(tc.kind());
                    let (open, mounted) = resolve_open(open_state, &tkey, default_open);
                    rows.push(render_tool_row(
                        &tkey,
                        tc,
                        open,
                        mounted,
                        tool_elapsed(tc, live, now_ms),
                        th,
                        lang,
                        on_set_open.clone(),
                    ));
                }
                _ => {}
            }
        }
        div().flex().flex_col().children(rows).into_any_element()
    });
    card.child(Reveal::new(
        SharedString::from(format!("act-body-{key}")),
        expanded,
        body,
    ))
    .into_any_element()
}

/// One reasoning passage among tool calls: its first line, unfolding to the whole.
fn render_thinking_row(
    tkey: String,
    text: &str,
    open: bool,
    body: Option<AnyElement>,
    th: KarasTheme,
    lang: Lang,
    on_set_open: Arc<dyn Fn(String, bool) + 'static>,
) -> AnyElement {
    let title = text
        .lines()
        .map(|l| l.trim().trim_matches(|c| c == '*' || c == '#').trim())
        .find(|l| !l.is_empty())
        .unwrap_or_default()
        .chars()
        .take(SUMMARY_MAX_CHARS)
        .collect::<String>();
    div()
        .border_t_1()
        .border_color(th.divider)
        .flex()
        .flex_col()
        .child(
            div()
                .key(SharedString::from(format!("think-row-{tkey}")))
                .h(px(TOOL_ROW_H))
                .px(px(12.0))
                .flex()
                .items_center()
                .gap(px(6.5))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .active(|s| s.opacity(0.74))
                .on_click({
                    let tkey = tkey.clone();
                    move |_, _, _| on_set_open(tkey.clone(), !open)
                })
                .child(rotating_chevron(
                    SharedString::from(format!("think-chev-{tkey}")),
                    open,
                    10.5,
                    with_alpha(th.muted_fg, 0.72),
                ))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.5))
                        .text_color(th.muted_fg)
                        .child(tr(lang, "Reasoning", "思考")),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(11.5))
                        .text_color(with_alpha(th.muted_fg, 0.72))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(title),
                ),
        )
        .child(Reveal::new(
            SharedString::from(format!("think-body-{tkey}")),
            open,
            body.map(|b| {
                div()
                    .pl(px(29.0))
                    .pr(px(12.0))
                    .pb(px(9.0))
                    .child(b)
                    .into_any_element()
            }),
        ))
        .into_any_element()
}

/// Every row inside an activity group is this tall, so their chevrons and text line up.
const TOOL_ROW_H: f32 = 30.0;

const MAX_TOOL_DIFF_LINES: usize = 24;

#[derive(Debug, Clone)]
enum ToolDiffLine {
    Header(String),
    Removed(String),
    Added(String),
    Context(String),
}

fn build_old_new_diff_lines(old_s: &str, new_s: &str) -> Vec<ToolDiffLine> {
    let old_lines: Vec<&str> = if old_s.is_empty() {
        Vec::new()
    } else {
        old_s.lines().collect()
    };
    let new_lines: Vec<&str> = if new_s.is_empty() {
        Vec::new()
    } else {
        new_s.lines().collect()
    };
    if old_lines.is_empty() && new_lines.is_empty() {
        return Vec::new();
    }

    let mut prefix = 0usize;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }
    if prefix == old_lines.len() && prefix == new_lines.len() {
        return Vec::new();
    }

    let mut suffix = 0usize;
    while suffix + prefix < old_lines.len()
        && suffix + prefix < new_lines.len()
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let mut out = Vec::new();
    if prefix > 0 {
        out.push(ToolDiffLine::Context(old_lines[prefix - 1].to_string()));
    }
    for line in &old_lines[prefix..old_lines.len() - suffix] {
        out.push(ToolDiffLine::Removed((*line).to_string()));
    }
    for line in &new_lines[prefix..new_lines.len() - suffix] {
        out.push(ToolDiffLine::Added((*line).to_string()));
    }
    if suffix > 0 {
        out.push(ToolDiffLine::Context(
            old_lines[old_lines.len() - suffix].to_string(),
        ));
    }
    out
}

fn parse_unified_diff_lines(raw: &str) -> Vec<ToolDiffLine> {
    let mut out = Vec::new();
    for line in raw.lines() {
        if line.starts_with("@@")
            || line.starts_with("+++ ")
            || line.starts_with("--- ")
            || line.starts_with("diff --git")
        {
            out.push(ToolDiffLine::Header(line.to_string()));
        } else if let Some(rest) = line.strip_prefix('+') {
            out.push(ToolDiffLine::Added(rest.to_string()));
        } else if let Some(rest) = line.strip_prefix('-') {
            out.push(ToolDiffLine::Removed(rest.to_string()));
        } else {
            out.push(ToolDiffLine::Context(
                line.strip_prefix(' ').unwrap_or(line).to_string(),
            ));
        }
    }
    out
}

fn result_looks_like_diff(res: &str, is_edit_or_write: bool) -> bool {
    let trimmed = res.trim_start();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with("@@")
        || trimmed.starts_with("--- ")
        || trimmed.starts_with("+++ ")
        || trimmed.starts_with("diff --git")
    {
        return true;
    }
    if trimmed.starts_with('+') || trimmed.starts_with('-') {
        if is_edit_or_write {
            return true;
        }
        let mut has_add = false;
        let mut has_rem = false;
        for l in trimmed.lines().take(24) {
            if l.starts_with("@@") {
                return true;
            }
            if l.starts_with('+') && !l.starts_with("+++") {
                has_add = true;
            } else if l.starts_with('-') && !l.starts_with("---") {
                has_rem = true;
            }
        }
        return has_add && has_rem;
    }
    false
}

fn extract_tool_diff(tc: &ToolCall) -> (Vec<ToolDiffLine>, usize, bool) {
    let is_edit_or_write = tc.name.eq_ignore_ascii_case("edit")
        || tc.name.eq_ignore_ascii_case("write")
        || tc.name.eq_ignore_ascii_case("multiedit");

    let mut lines: Vec<ToolDiffLine> = Vec::new();
    let mut from_result = false;

    if is_edit_or_write {
        let old_s = tc
            .input
            .get("old_string")
            .or_else(|| tc.input.get("old_text"))
            .or_else(|| tc.input.get("oldText"))
            .and_then(|v| v.as_str());
        let new_s = tc
            .input
            .get("new_string")
            .or_else(|| tc.input.get("new_text"))
            .or_else(|| tc.input.get("newText"))
            .and_then(|v| v.as_str());
        if old_s.is_some() || new_s.is_some() {
            lines = build_old_new_diff_lines(old_s.unwrap_or(""), new_s.unwrap_or(""));
        } else if tc.name.eq_ignore_ascii_case("multiedit")
            && let Some(arr) = tc.input.get("edits").and_then(|v| v.as_array())
        {
            for item in arr {
                let os = item
                    .get("old_string")
                    .or_else(|| item.get("old_text"))
                    .or_else(|| item.get("oldText"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let ns = item
                    .get("new_string")
                    .or_else(|| item.get("new_text"))
                    .or_else(|| item.get("newText"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                lines.extend(build_old_new_diff_lines(os, ns));
            }
        } else if let Some(patch) = tc
            .input
            .get("patch")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            lines = parse_unified_diff_lines(patch);
        } else if tc.name.eq_ignore_ascii_case("write")
            && let Some(content) = tc
                .input
                .get("content")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
        {
            lines = content
                .lines()
                .map(|l| ToolDiffLine::Added(l.to_string()))
                .collect();
        }
    }

    if lines.is_empty()
        && let Some(res) = tc.result.as_deref()
        && result_looks_like_diff(res, is_edit_or_write)
    {
        lines = parse_unified_diff_lines(res);
        from_result = true;
    }

    let overflow = lines.len().saturating_sub(MAX_TOOL_DIFF_LINES);
    lines.truncate(MAX_TOOL_DIFF_LINES);
    (lines, overflow, from_result)
}

fn render_tool_diff_block(
    lines: &[ToolDiffLine],
    overflow: usize,
    th: KarasTheme,
    lang: Lang,
) -> AnyElement {
    let del_bg = with_alpha(th.danger, if th.dark { 0.16 } else { 0.11 });
    let add_bg = with_alpha(th.success, if th.dark { 0.16 } else { 0.11 });
    let hdr_bg = with_alpha(th.primary, 0.10);

    let mut rows = Vec::with_capacity(lines.len() + usize::from(overflow > 0));
    for line in lines {
        let row = match line {
            ToolDiffLine::Header(text) => div()
                .w_full()
                .px(px(8.0))
                .py(px(1.5))
                .bg(hdr_bg)
                .font_family("JetBrainsMono Nerd Font Mono")
                .text_size(px(10.5))
                .text_color(with_alpha(th.primary, 0.92))
                .child(text.clone()),
            ToolDiffLine::Removed(text) => div()
                .w_full()
                .px(px(8.0))
                .py(px(1.0))
                .bg(del_bg)
                .flex()
                .items_start()
                .gap(px(6.0))
                .font_family("JetBrainsMono Nerd Font Mono")
                .text_size(px(11.0))
                .child(
                    div()
                        .w(px(10.0))
                        .flex_shrink_0()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.danger)
                        .child("-"),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(with_alpha(th.danger, 0.95))
                        .child(text.clone()),
                ),
            ToolDiffLine::Added(text) => div()
                .w_full()
                .px(px(8.0))
                .py(px(1.0))
                .bg(add_bg)
                .flex()
                .items_start()
                .gap(px(6.0))
                .font_family("JetBrainsMono Nerd Font Mono")
                .text_size(px(11.0))
                .child(
                    div()
                        .w(px(10.0))
                        .flex_shrink_0()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.success)
                        .child("+"),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(with_alpha(th.success, 0.95))
                        .child(text.clone()),
                ),
            ToolDiffLine::Context(text) => div()
                .w_full()
                .px(px(8.0))
                .py(px(1.0))
                .flex()
                .items_start()
                .gap(px(6.0))
                .font_family("JetBrainsMono Nerd Font Mono")
                .text_size(px(11.0))
                .child(div().w(px(10.0)).flex_shrink_0().text_color(th.muted_fg).child(" "))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(th.muted_fg)
                        .child(text.clone()),
                ),
        };
        rows.push(row.into_any_element());
    }

    if overflow > 0 {
        let more_label = if lang == Lang::Zh {
            format!("… 还有 {overflow} 行")
        } else {
            format!("… {overflow} more lines")
        };
        rows.push(
            div()
                .w_full()
                .px(px(8.0))
                .py(px(2.5))
                .font_family("JetBrainsMono Nerd Font Mono")
                .text_size(px(10.5))
                .text_color(th.muted_fg)
                .child(more_label)
                .into_any_element(),
        );
    }

    div()
        .w_full()
        .py(px(3.0))
        .rounded(px(6.0))
        .bg(th.code_bg)
        .border_1()
        .border_color(with_alpha(th.code_border, 0.7))
        .overflow_hidden()
        .flex()
        .flex_col()
        .children(rows)
        .into_any_element()
}

fn render_tool_row(
    tkey: &str,
    tc: &ToolCall,
    expanded: bool,
    mounted: bool,
    elapsed: Option<String>,
    th: KarasTheme,
    lang: Lang,
    on_set_open: Arc<dyn Fn(String, bool) + 'static>,
) -> AnyElement {
    let badge_col = if tc.is_error {
        th.danger
    } else if !tc.done {
        th.warning
    } else {
        th.success
    };
    let status_sym = if tc.is_error {
        "✗"
    } else if !tc.done {
        "⋯"
    } else {
        "✓"
    };
    let (diff_lines, diff_overflow, diff_from_result) = extract_tool_diff(tc);
    let has_diff = !diff_lines.is_empty();
    let show_plain_result = (!has_diff || (tc.is_error && !diff_from_result))
        .then(|| tc.result.as_deref().filter(|r| !r.trim().is_empty()))
        .flatten();
    let has_detail = has_diff || show_plain_result.is_some();
    let summary = clean_tool_summary(tc);
    // The badge beside it already says the tool's name.
    let clean_sum = summary
        .strip_prefix(tc.name.as_str())
        .and_then(|rest| rest.strip_prefix(" · "))
        .map_or(summary.clone(), str::to_string);
    let tkey_click = tkey.to_string();

    let row = div()
        .border_t_1()
        .border_color(th.divider)
        .flex()
        .flex_col()
        .child(
            div()
                .key(SharedString::from(format!("tool-row-{tkey}")))
                .h(px(TOOL_ROW_H))
                .px(px(12.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .when(has_detail, |d| {
                    d.cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.bg(th.hover))
                        .active(|s| s.opacity(0.74))
                        .on_click(move |_, _, _| on_set_open(tkey_click.clone(), !expanded))
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.5))
                        .min_w_0()
                        .flex_1()
                        .child(if has_detail {
                            rotating_chevron(
                                SharedString::from(format!("tool-chev-{tkey}")),
                                expanded,
                                10.5,
                                with_alpha(th.muted_fg, 0.72),
                            )
                        } else {
                            // Keeps the columns of rows with nothing to unfold in line.
                            div().size(px(10.5)).flex_shrink_0().into_any_element()
                        })
                        .child(
                            div()
                                .w(px(12.0))
                                .flex_shrink_0()
                                .text_center()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(badge_col)
                                .child(status_sym),
                        )
                        .child(
                            div()
                                .px(px(6.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(th.muted)
                                .text_size(px(10.5))
                                .font_family("JetBrainsMono Nerd Font Mono")
                                .text_color(th.fg)
                                .child(tc.name.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(11.5))
                                .text_color(th.muted_fg)
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(clean_sum),
                        ),
                )
                .when_some(elapsed, |d, t| d.child(elapsed_label(t, th)))
                .when(tc.diff_added > 0 || tc.diff_removed > 0, |d| {
                    d.child(
                        div()
                            .flex()
                            .gap(px(4.0))
                            .flex_shrink_0()
                            .text_size(px(10.5))
                            .font_family("JetBrainsMono Nerd Font Mono")
                            .when(tc.diff_added > 0, |s| {
                                s.child(div().text_color(th.success).child(format!("+{}", tc.diff_added)))
                            })
                            .when(tc.diff_removed > 0, |s| {
                                s.child(div().text_color(th.danger).child(format!("-{}", tc.diff_removed)))
                            }),
                    )
                }),
        );

    let body = (has_detail && mounted).then(|| {
        let mut body = div()
            .pl(px(29.0))
            .pr(px(12.0))
            .pb(px(9.0))
            .flex()
            .flex_col()
            .gap(px(5.0));
        if has_diff {
            body = body.child(render_tool_diff_block(&diff_lines, diff_overflow, th, lang));
        }
        if let Some(res) = show_plain_result {
            let snippet: String = res.chars().take(600).collect();
            body = body.child(
                div()
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(th.code_bg)
                    .font_family("JetBrainsMono Nerd Font Mono")
                    .text_size(px(10.5))
                    .line_height(relative(1.42))
                    .text_color(if tc.is_error {
                        th.danger
                    } else {
                        th.muted_fg
                    })
                    .child(selectable_plain_text(format!("tool-out-{tkey}"), snippet, th)),
            );
        }
        body.into_any_element()
    });
    row.child(Reveal::new(
        SharedString::from(format!("tool-body-{tkey}")),
        expanded,
        body,
    ))
    .into_any_element()
}

fn render_pending_prompt_card(
    prompt: &PendingPrompt,
    th: KarasTheme,
    lang: Lang,
    on_answer: Arc<dyn Fn(usize) + 'static>,
    on_submit: Arc<dyn Fn() + 'static>,
    on_cancel: Arc<dyn Fn() + 'static>,
) -> AnyElement {
    let is_approval = prompt.command.is_some()
        || prompt.title.to_ascii_lowercase().contains("allow")
        || prompt.title.to_ascii_lowercase().contains("approval");
    let badge_color = if is_approval { th.warning } else { th.primary };
    let badge_text = if is_approval {
        tr(lang, "ACTION REQUIRED", "需要确认")
    } else {
        tr(lang, "AGENT QUESTION", "等待选择")
    };

    let mut option_rows: Vec<AnyElement> = Vec::with_capacity(prompt.options.len());
    for (idx, opt) in prompt.options.iter().enumerate() {
        let cb = on_answer.clone();
        let is_danger = opt.label.to_ascii_lowercase().starts_with("deny")
            || opt.label.eq_ignore_ascii_case("no");
        let active_border = if opt.selected {
            with_alpha(if is_danger { th.danger } else { badge_color }, 0.65)
        } else {
            th.border
        };
        let row_bg = if opt.selected {
            with_alpha(if is_danger { th.danger } else { badge_color }, 0.12)
        } else {
            th.muted
        };

        let leading: AnyElement = if let Some(checked) = opt.checked {
            div()
                .size(px(16.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(if checked {
                    th.primary
                } else {
                    with_alpha(th.muted_fg, 0.55)
                })
                .bg(if checked { th.primary } else { th.card })
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .when(checked, |d| d.child(svg_icon("icons/check.svg", 11.0, th.primary_fg)))
                .into_any_element()
        } else {
            div()
                .w(px(20.0))
                .h(px(20.0))
                .rounded(px(6.0))
                .bg(if opt.selected {
                    with_alpha(if is_danger { th.danger } else { badge_color }, 0.22)
                } else {
                    th.card
                })
                .border_1()
                .border_color(active_border)
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .font_family("JetBrainsMono Nerd Font Mono")
                .text_color(if is_danger {
                    th.danger
                } else if opt.selected {
                    th.fg
                } else {
                    th.muted_fg
                })
                .child(opt.number.clone())
                .into_any_element()
        };

        option_rows.push(
            div()
                .key(SharedString::from(format!("prompt-opt-{idx}")))
                .w_full()
                .px(px(10.0))
                .py(px(7.5))
                .rounded(px(8.0))
                .bg(row_bg)
                .border_1()
                .border_color(active_border)
                .cursor(CursorStyle::PointingHand)
                .flex()
                .items_center()
                .gap(px(10.0))
                .hover(move |s| s.bg(th.hover))
                .on_click(move |_, _, _| cb(idx))
                .child(leading)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.5))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(if opt.selected {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(if is_danger { th.danger } else { th.fg })
                                .child(opt.label.clone()),
                        )
                        .when(!opt.detail.is_empty(), |d| {
                            d.child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(th.muted_fg)
                                    .child(opt.detail.clone()),
                            )
                        }),
                )
                .when(opt.selected, |d| {
                    d.child(
                        div()
                            .px(px(6.0))
                            .py(px(1.5))
                            .rounded(px(4.0))
                            .bg(with_alpha(badge_color, 0.16))
                            .text_size(px(10.0))
                            .font_family("JetBrainsMono Nerd Font Mono")
                            .text_color(badge_color)
                            .child("⏎"),
                    )
                })
                .into_any_element(),
        );
    }

    let show_submit = prompt.is_multi_select();
    let submit_text = prompt
        .submit_label
        .clone()
        .unwrap_or_else(|| tr(lang, "Submit Selection", "提交选择").to_string());

    div()
        .w_full()
        .max_w(px(820.0))
        .mb(px(10.0))
        .p(px(14.0))
        .rounded(px(13.0))
        .bg(th.card)
        .border_1()
        .border_color(with_alpha(badge_color, 0.55))
        .shadow_md()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .min_w_0()
                        .child(svg_icon("icons/shield-alert.svg", 15.0, badge_color))
                        .child(
                            div()
                                .px(px(6.5))
                                .py(px(1.5))
                                .rounded(px(5.0))
                                .bg(with_alpha(badge_color, 0.16))
                                .text_size(px(10.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(badge_color)
                                .child(badge_text),
                        )
                        .when(
                            !prompt.title.is_empty()
                                && !prompt.title.eq_ignore_ascii_case("Agent Question")
                                && !prompt.title.eq_ignore_ascii_case("Approval Required"),
                            |d| {
                                d.child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(th.fg)
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .child(prompt.title.clone()),
                                )
                            },
                        ),
                )
                .when(prompt.allow_cancel, |d| {
                    let cancel_cb = on_cancel.clone();
                    d.child(
                        div()
                            .key("prompt-cancel-btn")
                            .px(px(8.0))
                            .py(px(3.5))
                            .rounded(px(6.0))
                            .bg(th.muted)
                            .border_1()
                            .border_color(th.border)
                            .cursor(CursorStyle::PointingHand)
                            .text_size(px(11.0))
                            .text_color(th.muted_fg)
                            .hover(move |s| s.bg(th.hover).text_color(th.fg))
                            .on_click(move |_, _, _| cancel_cb())
                            .child(tr(lang, "Esc · Cancel", "Esc · 取消")),
                    )
                }),
        )
        .when(!prompt.question.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(12.5))
                    .text_color(th.fg_secondary)
                    .child(prompt.question.clone()),
            )
        })
        .when_some(prompt.command.as_ref(), |d, cmd| {
            d.child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(7.5))
                    .rounded(px(8.0))
                    .bg(th.code_bg)
                    .border_1()
                    .border_color(th.code_border)
                    .font_family("JetBrainsMono Nerd Font Mono")
                    .text_size(px(11.5))
                    .text_color(th.fg)
                    .child(format!("$ {cmd}")),
            )
        })
        .child(div().flex().flex_col().gap(px(5.0)).children(option_rows))
        .when(show_submit || prompt.hints.is_some(), |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .pt(px(2.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(th.muted_fg)
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(prompt.hints.clone().unwrap_or_default()),
                    )
                    .when(show_submit, |s| {
                        let sub_cb = on_submit.clone();
                        s.child(
                            div()
                                .key("prompt-submit-btn")
                                .px(px(13.0))
                                .py(px(5.5))
                                .rounded(px(7.0))
                                .bg(th.primary)
                                .cursor(CursorStyle::PointingHand)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.primary_fg)
                                .on_click(move |_, _, _| sub_cb())
                                .child(submit_text),
                        )
                    }),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_times_are_shown_by_the_local_clock() {
        let shanghai = chrono::FixedOffset::east_opt(8 * 3600).unwrap();
        let shown = |raw| format_msg_time(raw, &shanghai);
        assert_eq!(shown("2026-12-27T09:42:18Z").as_deref(), Some("17:42"));
        assert_eq!(shown("2026-12-27T18:05:00.123+08:00").as_deref(), Some("18:05"));
        assert_eq!(shown(""), None);
    }

    #[test]
    fn extract_tool_diff_handles_edit_write_and_unified_result() {
        let edit_tc = ToolCall {
            id: "t1".into(),
            name: "Edit".into(),
            summary: "src/main.rs".into(),
            input: serde_json::json!({
                "old_string": "fn main() {\n    old();\n}",
                "new_string": "fn main() {\n    new_a();\n    new_b();\n}"
            }),
            result: Some("ok".into()),
            is_error: false,
            done: true,
            diff_added: 2,
            diff_removed: 1,
            ..Default::default()
        };
        let (lines, overflow, from_result) = extract_tool_diff(&edit_tc);
        assert_eq!(overflow, 0);
        assert!(!from_result);
        assert!(
            lines
                .iter()
                .any(|l| matches!(l, ToolDiffLine::Removed(s) if s.contains("old()")))
        );
        assert!(
            lines
                .iter()
                .any(|l| matches!(l, ToolDiffLine::Added(s) if s.contains("new_a()")))
        );
        assert!(
            lines
                .iter()
                .any(|l| matches!(l, ToolDiffLine::Added(s) if s.contains("new_b()")))
        );

        let alt_keys_tc = ToolCall {
            id: "t2".into(),
            name: "Edit".into(),
            summary: "lib.rs".into(),
            input: serde_json::json!({
                "old_text": "before",
                "new_text": "after"
            }),
            result: None,
            is_error: false,
            done: true,
            diff_added: 1,
            diff_removed: 1,
            ..Default::default()
        };
        let (lines2, _, _) = extract_tool_diff(&alt_keys_tc);
        assert!(matches!(
            lines2.as_slice(),
            [ToolDiffLine::Removed(a), ToolDiffLine::Added(b)] if a == "before" && b == "after"
        ));

        let result_diff_tc = ToolCall {
            id: "t3".into(),
            name: "Edit".into(),
            summary: "patch".into(),
            input: serde_json::json!({}),
            result: Some("@@ -1,2 +1,2 @@\n-old line\n+new line".into()),
            is_error: false,
            done: true,
            diff_added: 1,
            diff_removed: 1,
            ..Default::default()
        };
        let (lines3, _, from_res3) = extract_tool_diff(&result_diff_tc);
        assert!(from_res3);
        assert_eq!(lines3.len(), 3);
        assert!(matches!(lines3[0], ToolDiffLine::Header(_)));
        assert!(matches!(lines3[1], ToolDiffLine::Removed(_)));
        assert!(matches!(lines3[2], ToolDiffLine::Added(_)));
    }

    #[test]
    fn clean_tool_summary_prefers_intent_and_strips_shell_boilerplate() {
        let with_intent = ToolCall {
            id: "a".into(),
            name: "bash".into(),
            summary: "PID=$(pgrep Karas)".into(),
            input: serde_json::json!({"i": "Building release bundle"}),
            result: None,
            is_error: false,
            done: true,
            ..Default::default()
        };
        assert_eq!(clean_tool_summary(&with_intent), "Building release bundle");

        let raw_script = ToolCall {
            id: "b".into(),
            name: "bash".into(),
            summary: "PID=$(pgrep -n -x Karas) WID=$(swift -e ...)".into(),
            input: serde_json::json!({}),
            result: None,
            is_error: false,
            done: true,
            ..Default::default()
        };
        assert_eq!(clean_tool_summary(&raw_script), "bash command");
        assert_eq!(format_elapsed_mmss(75), "1:15");
        let took = [400, 12_345, 125_000, 3_900_000].map(format_duration);
        assert_eq!(took, ["0.4s", "12.3s", "2m 05s", "1h 05m"]);
    }

    #[test]
    fn model_picker_derives_subprovider_group_and_strips_routing_group_suffix() {
        let m_auto = karas_core::models::AgentModelOption {
            id: "magpie/auto/glm-5.3-flash".into(),
            label: "GLM-5.3-Flash · routing group".into(),
            group: "magpie".into(),
            description: String::new(),
            efforts: vec![],
            has_efforts: false,
            default_effort: String::new(),
            context_window: 1_000_000,
        };
        assert_eq!(model_picker_group_key(&m_auto), "magpie / auto");
        assert_eq!(
            format_model_picker_title(&m_auto),
            ("GLM-5.3-Flash".to_string(), true)
        );

        let m_gw = karas_core::models::AgentModelOption {
            id: "magpie/glm-gateway/gemini-4-neon".into(),
            label: "Gemini 4 Neon · GLM Gateway".into(),
            group: "magpie".into(),
            description: String::new(),
            efforts: vec![],
            has_efforts: false,
            default_effort: String::new(),
            context_window: 1_048_576,
        };
        assert_eq!(model_picker_group_key(&m_gw), "magpie / glm-gateway");
        assert_eq!(
            format_model_picker_title(&m_gw),
            ("Gemini 4 Neon".to_string(), false)
        );

        assert_eq!(
            clean_image_placeholder_lines("[Image #1, 1568x1295] 这个模型选项", true),
            "这个模型选项"
        );
    }
}
