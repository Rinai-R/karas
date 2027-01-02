//! The bar above a conversation: whose it is, what to do with it, and which of chat and terminal shows.

use std::sync::Arc;

use gpui::{
    AnyElement, CursorStyle, Div, FontWeight, MouseButton, SharedString, div, hsla, prelude::*, px,
    relative,
};
use karas_core::bots::workspace::KarasBot;
use karas_core::herdr::HerdrPane;
use karas_core::system::i18n::{Lang, tr};
use crate::command::Command;
use crate::ui::components::svg_icon;
use crate::ui::mark::Key;
use crate::ui::motion::{SegmentedItem, segmented_pill_control, tooltip_view, with_fold};
use crate::ui::theme::{KarasTheme, with_alpha};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveSurface {
    #[default]
    Chat,
    Split,
    Terminal,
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
    /// What is said here, as there is no composer to say it above.
    pub notice: Option<AnyElement>,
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
                                .tooltip(tooltip_view(tr(lang, "Back", "后退"), Some(Command::Back.shortcut()), th))
                                .when(p.can_go_back, |d| {
                                    d.on_click(move |_, _, _| on_back())
                                }),
                        )
                        .child(
                            history_nav_btn("hdr-nav-fwd", "icons/chevron-right.svg", p.can_go_forward, th)
                                .tooltip(tooltip_view(tr(lang, "Forward", "前进"), Some(Command::Forward.shortcut()), th))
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
                )
                .when_some(p.pane.and_then(HerdrPane::machine), |d, machine| {
                    d.child(
                        div()
                            .key("hdr-machine")
                            .flex_shrink_0()
                            .max_w(px(160.0))
                            .text_size(px(12.0))
                            // As high as the title, whose line cuts off what hangs below it.
                            .line_height(relative(1.3))
                            .text_color(with_alpha(th.muted_fg, 0.85))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(machine.to_string()),
                    )
                }),
        )
        .children(p.notice)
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
                            Some(Command::SplitView.shortcut()),
                        )),
                    },
                    SegmentedItem {
                        id: "hdr-mode-term".into(),
                        icon: Some("icons/terminal.svg"),
                        label: None,
                        tooltip: Some((
                            SharedString::from(tr(lang, "Ghostty Terminal", "原生终端")),
                            Some(Command::Terminal.shortcut()),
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
                // Without an agent there is only the terminal, and of a far session only what is said.
                .when(has_agent && !p.pane.is_some_and(|pane| pane.far), |d| d.child(modes))
                .child(with_fold("hdr-insp-room", p.inspector_open, beside_button, move |el, t| {
                    el.w(px(room * (1.0 - t)))
                }))
        })
}
