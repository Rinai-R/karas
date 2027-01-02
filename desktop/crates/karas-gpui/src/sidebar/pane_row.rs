//! The row of a session, also while it is dragged.

use std::sync::Arc;

use chrono::Local;
use gpui::{
    AnyElement, Context, CursorStyle, FontWeight, MouseButton, Render, SharedString, Window, div,
    hsla, prelude::*, px,
};
use karas_core::herdr::HerdrPane;
use karas_core::system::i18n::{Lang, tr};
use karas_core::work::Why;

use crate::sidebar::panes::{
    cut_off_label, format_relative_time, pane_is_working, pane_needs_attention,
};
use crate::ui::avatar::render_agent_mark;
use crate::ui::components::svg_icon;
use crate::ui::mark::Key;
use crate::ui::motion::{HoverFade, detail_tooltip_view, tooltip_view};
use crate::ui::status::{Status, status_mark, terracotta};
use crate::ui::theme::{KarasTheme, with_alpha};

pub(super) const PANE_ROW_H: f32 = 32.0;
const TEXT_H: f32 = 20.0;

/// A session dragged by its row, and what follows the pointer meanwhile.
#[derive(Clone)]
pub struct DraggedSession {
    pub pane_id: String,
    agent: String,
    title: SharedString,
    pub owned: bool,
    theme: KarasTheme,
}

impl Render for DraggedSession {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let th = self.theme;
        div()
            .font_family(th.fonts.ui)
            .max_w(px(220.0))
            .h(px(PANE_ROW_H))
            .px(px(10.0))
            .rounded(px(8.0))
            .bg(th.popover)
            .border_1()
            .border_color(with_alpha(th.primary, 0.55))
            .shadow_lg()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(render_agent_mark(&self.agent, true, 14.5, th))
            .child(
                div()
                    .min_w_0()
                    .text_size(px(13.0))
                    .text_color(th.fg)
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(self.title.clone()),
            )
    }
}

/// What a session is up to, the most pressing first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum PaneRowKind {
    NeedsYou,
    Working,
    Settled,
}

impl PaneRowKind {
    pub(super) fn of(pane: &HerdrPane) -> Self {
        if pane_needs_attention(pane) {
            Self::NeedsYou
        } else if pane_is_working(pane) {
            Self::Working
        } else {
            Self::Settled
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct PaneRowFlags {
    pub(super) active: bool,
    pub(super) indented: bool,
    pub(super) show_address_tag: bool,
    pub(super) pinned: bool,
    pub(super) muted: bool,
    pub(super) unread: bool,
    pub(super) has_draft: bool,
    pub(super) jump_num: Option<usize>,
    /// It is one of a bot's.
    pub(super) owned: bool,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_pane_row(
    pane: &HerdrPane,
    // Said when the pointer is on it.
    note: Option<String>,
    kind: PaneRowKind,
    flags: PaneRowFlags,
    anchor: Option<AnyElement>,
    now_ms: i64,
    lang: Lang,
    th: KarasTheme,
    on_select: Arc<dyn Fn(String) + 'static>,
    on_toggle_pin: Arc<dyn Fn(String) + 'static>,
    on_toggle_mute: Arc<dyn Fn(String) + 'static>,
    on_open_context: Arc<dyn Fn(String, f32, f32) + 'static>,
    on_close: Arc<dyn Fn(String) + 'static>,
) -> AnyElement {
    let pid = pane.id.clone();
    let pid_pin = pane.id.clone();
    let pid_mute = pane.id.clone();
    let pid_ctx = pane.id.clone();
    let pid_close = pane.id.clone();
    let grp_name = SharedString::from(format!("sb-row-grp-{}", pane.id));
    let grp_trailing = grp_name.clone();
    let grp_actions = grp_name.clone();
    let agent = pane.display_agent();
    let title = pane.conversation_title();
    let address = (flags.show_address_tag && !pane.address.is_empty()).then_some(&pane.address);
    let here = address.filter(|_| pane.machine().is_none()).cloned();
    let far = pane.machine().map(|machine| {
        (machine.to_string(), address.map(|address| address[machine.len()..].to_string()))
    });
    let is_dim = kind == PaneRowKind::Working && !flags.active;
    // The row cuts its title off and has no room for where the session runs.
    let row_detail = (!pane.cwd.is_empty()).then(|| {
        let home = std::env::var("HOME").unwrap_or_default();
        let cwd = match (pane.machine(), pane.cwd.strip_prefix(&home)) {
            (Some(machine), _) => format!("{machine}:{}", pane.cwd),
            (None, Some(rest)) if !home.is_empty() => format!("~{rest}"),
            _ => pane.cwd.clone(),
        };
        let why = match pane.cut_off.as_ref().map(|off| &off.why) {
            Some(Why::Lost(why)) if !pane.far => why,
            _ => &pane.error,
        };
        let error: String = why.chars().take(240).collect();
        let gap = if error.is_empty() { "" } else { "\n" };
        let note = note.map(|note| format!("\n{note}")).unwrap_or_default();
        SharedString::from(format!("{error}{gap}{agent} · {cwd}{note}"))
    });

    let title_color = if flags.active || flags.unread {
        th.fg
    } else if kind == PaneRowKind::NeedsYou {
        with_alpha(th.fg, 0.90)
    } else if is_dim {
        with_alpha(th.fg, 0.54)
    } else {
        with_alpha(th.fg, 0.74)
    };

    // It ends the row in every state, so it changes in place.
    let mark = |status| status_mark(format!("sb-at-{}", pane.id), status, 14.0, th);
    let trailing: AnyElement = if let Some(num) = flags.jump_num {
        div()
            .px(px(5.0))
            .py(px(1.0))
            .rounded(px(4.5))
            .bg(with_alpha(th.primary, 0.16))
            .border_1()
            .border_color(with_alpha(th.primary, 0.40))
            .text_size(px(10.5))
            .font_family(th.fonts.mono)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(th.primary)
            .child(format!("⌘{num}"))
            .into_any_element()
    } else if let Some(off) = &pane.cut_off {
        div()
            .key(SharedString::from(format!("sb-cut-off-{}", pane.id)))
            .text_size(px(11.0))
            .text_color(with_alpha(th.muted_fg, 0.85))
            .whitespace_nowrap()
            .child(cut_off_label(off, pane.far, now_ms, lang))
            .into_any_element()
    } else {
        match kind {
        PaneRowKind::NeedsYou => {
            let label = if !pane.error.is_empty() {
                tr(lang, "Error", "出错")
            } else if pane.blocked_kind.eq_ignore_ascii_case("approval")
                || pane.blocked_kind.eq_ignore_ascii_case("question")
            {
                tr(lang, "Needs input", "待回复")
            } else {
                tr(lang, "Waiting", "等待中")
            };
            div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .flex_shrink_0()
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(with_alpha(th.muted_fg, 0.85))
                        .whitespace_nowrap()
                        .child(label),
                )
                .child(mark(if pane.error.is_empty() { Status::Ask } else { Status::Failed }))
                .into_any_element()
        }
        PaneRowKind::Working => mark(Status::Work).into_any_element(),
        PaneRowKind::Settled => {
            let rel = format_relative_time(pane.last_active_ms, now_ms, &Local, lang);
            div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .flex_shrink_0()
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(with_alpha(th.muted_fg, 0.55))
                        .whitespace_nowrap()
                        .child(rel),
                )
                .when(flags.unread, |d| d.child(mark(Status::Done)))
                .into_any_element()
        }
        }
    };
    let dragged = DraggedSession {
        pane_id: pane.id.clone(),
        agent: agent.to_string(),
        title: title.clone().into(),
        owned: flags.owned,
        theme: th,
    };
    let color_mark = flags.active || kind == PaneRowKind::NeedsYou;

    div()
        .id(SharedString::from(format!("sb-row-{}", pane.id)))
        .named(|| {
            let group = match kind {
                PaneRowKind::NeedsYou => "need",
                PaneRowKind::Working => "work",
                PaneRowKind::Settled => "pane",
            };
            format!("sb-{group}-{}", pane.id)
        })
        .group(grp_name)
        .relative()
        .mx(px(8.0))
        .ml(px(if flags.indented { 22.0 } else { 8.0 }))
        .h(px(PANE_ROW_H))
        .px(px(8.0))
        .rounded(px(8.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .cursor(CursorStyle::PointingHand)
        .bg(if flags.active && anchor.is_none() {
            th.selected
        } else {
            hsla(0.0, 0.0, 0.0, 0.0)
        })
        .when(!flags.active, |d| {
            d.child(HoverFade::new(
                SharedString::from(format!("sb-row-hover-{}", pane.id)),
                th.hover,
                8.0,
            ))
        })
        .on_drag(dragged, |d, _, _, cx| cx.new(|_| d.clone()))
        .children(anchor)
        .active(|s| s.opacity(0.74))
        .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
            cx.stop_propagation();
            on_open_context(
                pid_ctx.clone(),
                f32::from(ev.position.x),
                f32::from(ev.position.y),
            );
        })
        .on_click(move |_, _, _| on_select(pid.clone()))
        .tooltip(detail_tooltip_view(title.clone().into(), row_detail, th))
        .child(
            div()
                .w(px(20.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(render_agent_mark(agent, color_mark, 14.5, th)),
        )
        .child(
            // What doesn't fit beside the title gets to a second line, which is cut off.
            div()
                .flex_1()
                .min_w_0()
                .h(px(TEXT_H))
                .flex()
                .flex_wrap()
                .content_start()
                .gap(px(5.0))
                .overflow_hidden()
                .child(
                    div()
                        .min_w_0()
                        .h(px(TEXT_H))
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .child(
                            div()
                                .key(SharedString::from(format!("sb-title-{}", pane.id)))
                                .min_w_0()
                                .flex_shrink(1.0)
                                .text_size(px(13.0))
                                // Only unread is bold, so bold means news. The open one has its
                                // highlight.
                                .font_weight(if flags.unread {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(title_color)
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(title),
                        )
                        .when(flags.muted, |d| {
                            d.child(svg_icon("icons/bell-off.svg", 10.5, with_alpha(th.muted_fg, 0.45)))
                        })
                        .when(flags.has_draft, |d| {
                            d.child(svg_icon("icons/pencil.svg", 10.5, with_alpha(th.muted_fg, 0.65)))
                        })
                        .when_some(here, |d, address| {
                            d.child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(11.0))
                                    .font_family(th.fonts.mono)
                                    .text_color(with_alpha(th.muted_fg, 0.5))
                                    .child(address),
                            )
                        }),
                )
                .when_some(far, |d, (machine, number)| {
                    // With less room than this its name tells nothing.
                    let least = if number.is_some() { 48.0 } else { 30.0 };
                    d.child(
                        div()
                            .key(SharedString::from(format!("sb-machine-{}", pane.id)))
                            .flex_basis(px(least))
                            .flex_grow(1.0)
                            .min_w_0()
                            .h(px(TEXT_H))
                            .flex()
                            .items_center()
                            .text_size(px(11.0))
                            .text_color(with_alpha(th.muted_fg, 0.6))
                            .child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(machine),
                            )
                            .when_some(number, |d, number| {
                                d.child(div().flex_shrink_0().font_family(th.fonts.mono).child(number))
                            }),
                    )
                }),
        )
        .child(
            div()
                .key(SharedString::from(format!("sb-pane-trailing-{}", pane.id)))
                .flex_shrink_0()
                // As wide as the actions that take its place, so the title ends before them.
                .group_hover(grp_trailing, |s| s.opacity(0.0).min_w(px(58.0)))
                .child(trailing),
        )
        .child(
            // Without an id it has no hover state, so hovering the row wouldn't redraw it.
            div()
                .key(SharedString::from(format!("sb-pane-actions-{}", pane.id)))
                .absolute()
                .right(px(4.0))
                .flex()
                .items_center()
                .gap(px(1.0))
                .opacity(0.0)
                .group_hover(grp_actions, |s| s.opacity(1.0))
                .child(
                    div()
                        .key(SharedString::from(format!("sb-pane-pin-{}", pane.id)))
                        .size(px(20.0))
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(move |s| s.bg(with_alpha(th.fg, 0.12)))
                        .tooltip(tooltip_view(
                            if flags.pinned {
                                tr(lang, "Unpin", "取消置顶")
                            } else {
                                tr(lang, "Pin to top", "置顶会话")
                            },
                            None,
                            th,
                        ))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            on_toggle_pin(pid_pin.clone());
                        })
                        .child(svg_icon(
                            "icons/pin.svg",
                            11.0,
                            if flags.pinned { th.primary } else { th.muted_fg },
                        )),
                )
                .child(
                    div()
                        .key(SharedString::from(format!("sb-pane-mute-{}", pane.id)))
                        .size(px(20.0))
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(move |s| s.bg(with_alpha(th.fg, 0.12)))
                        .tooltip(tooltip_view(
                            if flags.muted {
                                tr(lang, "Unmute notifications", "取消静音")
                            } else {
                                tr(lang, "Mute notifications", "静音通知")
                            },
                            None,
                            th,
                        ))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            on_toggle_mute(pid_mute.clone());
                        })
                        .child(svg_icon(
                            "icons/bell-off.svg",
                            11.0,
                            if flags.muted {
                                terracotta(th)
                            } else {
                                th.muted_fg
                            },
                        )),
                )
                .child(
                    div()
                        .key(SharedString::from(format!("sb-pane-x-{}", pane.id)))
                        .size(px(20.0))
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(move |s| s.bg(with_alpha(th.danger, 0.22)))
                        .tooltip(tooltip_view(tr(lang, "Close session", "关闭会话"), None, th))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            on_close(pid_close.clone());
                        })
                        .child(svg_icon("icons/x.svg", 11.5, th.muted_fg)),
                ),
        )
        .into_any_element()
}
