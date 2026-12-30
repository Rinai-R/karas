//! What every dialog that makes something new is built from, so that they look and close alike.

use std::sync::Arc;

use gpui::{
    AnyElement, App, ClickEvent, CursorStyle, Div, Entity, FontWeight, MouseButton, Pixels, SharedString,
    Stateful, Window, div, hsla, prelude::*, px,
};
use karas_core::i18n::{Lang, tr};

use crate::components::{KarasTextInput, svg_icon};
use crate::mark::Key;
use crate::motion::{modal_backdrop_fade, modal_card_glide, tooltip_view};
use crate::theme::{KarasTheme, with_alpha};

const FIELD_H: f32 = 34.0;
/// What a dialog needs beside its body: header, footer and some air.
pub const AROUND_BODY: f32 = 170.0;

/// A card over the dimmed window. A click beside it or on the cross calls `on_close`.
pub fn dialog(
    id: &'static str,
    title: &'static str,
    body: Vec<AnyElement>,
    footer: impl IntoElement,
    on_close: Arc<dyn Fn() + 'static>,
    th: KarasTheme,
) -> AnyElement {
    let on_cross = on_close.clone();
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(14.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(th.fg)
                .child(title),
        )
        .child(
            div()
                .key(SharedString::from(format!("{id}-close")))
                .size(px(28.0))
                .rounded(px(7.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .on_click(move |_, _, _| on_cross())
                .child(svg_icon("icons/x.svg", 14.5, th.muted_fg)),
        );
    let card = div()
        .key(SharedString::from(format!("{id}-card")))
        .w(px(480.0))
        .rounded(px(14.0))
        .bg(th.popover)
        .border_1()
        .border_color(th.border)
        .shadow_lg()
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(18.0))
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(header)
        .children(body)
        .child(footer);
    let backdrop = div()
        .key(SharedString::from(format!("{id}-bg")))
        .absolute()
        .inset_0()
        .bg(hsla(0.0, 0.0, 0.0, 0.50))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, _, _| on_close())
        .child(modal_card_glide(SharedString::from(format!("{id}-glide")), card));
    modal_backdrop_fade(SharedString::from(format!("{id}-fade")), backdrop)
}

/// The parts of a long form, which scrolls once it is taller than `most`. It keeps the footer on
/// screen.
pub fn scrolled(id: &'static str, parts: Vec<AnyElement>, most: Pixels) -> AnyElement {
    div()
        .id(id)
        .max_h(most)
        .overflow_y_scroll()
        // Else the edge would cut the rings and borders of what is in it.
        .mx(px(-4.0))
        .px(px(4.0))
        .flex()
        .flex_col()
        .gap(px(18.0))
        .children(parts.into_iter().map(|part| div().flex_shrink_0().child(part)))
        .into_any_element()
}

pub fn label(text: &'static str, th: KarasTheme) -> Div {
    div().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(th.muted_fg).child(text)
}

/// Something to fill in, under its label.
pub fn labelled(text: &'static str, th: KarasTheme, field: impl IntoElement) -> Div {
    div().flex().flex_col().gap(px(6.0)).child(label(text, th)).child(field)
}

fn frame(id: &'static str, th: KarasTheme) -> Stateful<Div> {
    div()
        .key(id)
        .min_h(px(FIELD_H))
        .px(px(10.0))
        .py(px(7.0))
        .rounded(px(8.0))
        .bg(th.muted)
        .border_1()
        .border_color(th.border)
}

pub fn input_field(id: &'static str, input: &Entity<KarasTextInput>, th: KarasTheme) -> Stateful<Div> {
    let focus = input.clone();
    frame(id, th)
        .cursor(CursorStyle::IBeam)
        // The text itself is only as tall as what is written.
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            let handle = focus.read(cx).focus_handle.clone();
            window.focus(&handle, cx);
        })
        .child(input.clone())
}

/// Shows a folder; a click chooses another.
pub fn folder_field(
    id: &'static str,
    folder: &str,
    th: KarasTheme,
    lang: Lang,
    on_browse: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    frame(id, th)
        .flex()
        .items_center()
        .gap(px(8.0))
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.bg(th.hover))
        .tooltip(tooltip_view(tr(lang, "Choose a folder", "选择文件夹"), None, th))
        .on_click(on_browse)
        .child(svg_icon("icons/folder.svg", 13.0, th.muted_fg))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.5))
                .text_color(th.fg)
                .child(folder.to_string()),
        )
}

fn button(id: &'static str, text: &'static str) -> Stateful<Div> {
    div()
        .key(id)
        .px(px(16.0))
        .py(px(7.0))
        .rounded(px(8.0))
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .child(text)
}

/// The button that does what a form is for. It takes no clicks until that is `ready`.
pub fn action_button(
    id: &'static str,
    action: &'static str,
    ready: bool,
    th: KarasTheme,
    on_action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    button(id, action)
        .bg(if ready { th.primary } else { with_alpha(th.primary, 0.45) })
        .text_color(th.primary_fg)
        .when(ready, |d| {
            d.cursor(CursorStyle::PointingHand).active(|s| s.opacity(0.74)).on_click(on_action)
        })
}

/// The end of a form: `aside` on the left, then a way out and the button that does it.
pub fn form_footer(
    ids: (&'static str, &'static str),
    aside: Option<AnyElement>,
    action: &'static str,
    ready: bool,
    th: KarasTheme,
    lang: Lang,
    on_cancel: Arc<dyn Fn() + 'static>,
    on_action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(div().flex_1().flex().children(aside))
        .child(
            button(ids.0, tr(lang, "Cancel", "取消"))
                .text_color(th.muted_fg)
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .on_click(move |_, _, _| on_cancel()),
        )
        .child(action_button(ids.1, action, ready, th, on_action))
}
