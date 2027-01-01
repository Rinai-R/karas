//! Messages of the user's with their pictures and reviews, and the time and the buttons below a message.

use std::sync::Arc;

use chrono::{DateTime, Local, TimeZone};
use gpui::{
    AnyElement, CursorStyle, Div, FontWeight, ImageSource, ObjectFit, RenderImage, SharedString,
    div, img, prelude::*, px, relative,
};
use karas_core::agents::openui::parse_openui_echo;
use karas_core::bots::briefing::{MISSING, MISSING_ZH, STALE, STALE_ZH};
use karas_core::review::Review;
use karas_core::system::i18n::{Lang, tr};
use crate::chat::blocks::FindMatchState;
use crate::chat::chat_view::ChatBodyProps;
use crate::chat::notes_view::{Changed, NotesCard, file_chip, own_images};
use crate::content::chat_selection::selectable_plain_text;
use crate::content::image_cache::load_any_image_ref;
use crate::content::rich_media::LightboxItem;
use crate::inspector::review_view::{ReviewCard, ReviewText};
use crate::ui::components::svg_icon;
use crate::ui::copy_button::{Copied, CopyButton};
use crate::ui::mark::Key;
use crate::ui::motion::tooltip_view;
use crate::ui::theme::{KarasTheme, with_alpha};

/// The transcript reader's own notices, in the interface language.
pub(crate) fn notice_label(text: &str, lang: Lang) -> &str {
    match text {
        "Context compacted" => tr(lang, "Context compacted", "上下文已压缩"),
        "Interrupted" => tr(lang, "Interrupted", "已中断"),
        STALE => tr(lang, STALE, STALE_ZH),
        MISSING => tr(lang, MISSING, MISSING_ZH),
        _ => text,
    }
}

/// Removes redundant `[Image #1, 1568x1109]` placeholder tags (both standalone and inline prefixes)
/// from user text once the real image thumbnail renders visually.
pub(super) fn clean_image_placeholder_lines(text: &str, has_rendered_images: bool) -> String {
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

/// When a message was sent, as `today` says it or with its day if that is over.
pub(super) fn full_msg_time(raw: &str, today: &str, lang: Lang) -> Option<String> {
    let at = DateTime::parse_from_rfc3339(raw.trim()).ok()?.with_timezone(&Local);
    let form = match (Local::now().date_naive() - at.date_naive()).num_days() {
        0 => today,
        1 => tr(lang, "Yesterday %H:%M", "昨天 %H:%M"),
        _ => tr(lang, "%b %-d, %Y, %H:%M", "%Y年%-m月%-d日 %H:%M"),
    };
    Some(at.format(form).to_string())
}

/// Its time, and what can be done with a message, while the pointer is over `grp_name`. They go
/// outwards from the side the message is on: the buttons, when it was, and whether it was copied,
/// which is last so that it moves nothing.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_msg_actions(
    msg_id: &str,
    time: &str,
    raw_text: &str,
    grp_name: SharedString,
    copied: Option<Copied>,
    th: KarasTheme,
    lang: Lang,
    on_quote: Arc<dyn Fn(String) + 'static>,
    on_resend: Option<Arc<dyn Fn(String) + 'static>>,
    on_change: Option<Arc<dyn Fn() + 'static>>,
    at_left: bool,
) -> gpui::Stateful<Div> {
    let mut told: Vec<AnyElement> = Vec::new();
    told.extend(copied.map(|copied| {
        let word = copied.word(th, lang).key(SharedString::from(format!("msg-copied-{msg_id}")));
        word.flex_shrink_0().into_any_element()
    }));
    if let Some(time) = format_msg_time(time, &Local) {
        let time = div()
            .key(SharedString::from(format!("msg-time-{msg_id}")))
            .text_size(px(10.5))
            .font_family(th.fonts.mono)
            .text_color(th.muted_fg)
            .child(time);
        let line = div().w(px(1.0)).h(px(10.0)).bg(with_alpha(th.divider, 0.85));
        told.extend([time.into_any_element(), line.into_any_element()]);
    }
    let (before, after) = if at_left {
        told.reverse();
        (Vec::new(), told)
    } else {
        (told, Vec::new())
    };
    let quote_text = raw_text.to_string();
    let resend_text = raw_text.to_string();
    div()
        // group_hover needs an id to redraw when the pointer enters the message.
        .key(SharedString::from(format!("msg-bar-{msg_id}")))
        .flex_shrink_0()
        .px(px(2.0))
        .py(px(1.0))
        .flex()
        .items_center()
        .gap(px(4.0))
        .opacity(if copied.is_some() { 1.0 } else { 0.0 })
        .when(copied.is_none(), |d| {
            d.group_hover(grp_name, |s| s.opacity(1.0)).hover(|s| s.opacity(1.0))
        })
        .children(before)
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
        .when_some(on_change, |d, change| {
            d.child(
                div()
                    .key(SharedString::from(format!("msg-change-{msg_id}")))
                    .px(px(4.0))
                    .py(px(1.5))
                    .rounded(px(5.0))
                    .flex()
                    .items_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
                    .active(|s| s.opacity(0.68))
                    .tooltip(tooltip_view(tr(lang, "Change the notes", "修改批注"), None, th))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        change();
                    })
                    .child(svg_icon("icons/pencil.svg", 11.0, th.muted_fg)),
            )
        })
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
        .child(CopyButton::of_message(msg_id, raw_text, th, lang))
        .children(after)
}

/// As high as the gap between an answer and the steps or the live line below it.
const ANSWER_ACTIONS: f32 = 14.0;

/// The actions of an answer, whose first icon is right below where its text begins. They are as wide
/// as the answer, so that the pointer can come from anywhere in it and they stay.
pub(super) fn below_answer_actions(actions: gpui::Stateful<Div>) -> gpui::Stateful<Div> {
    actions
        .absolute()
        .top(relative(1.0))
        .left(px(-4.0))
        .right(px(0.0))
        .h(px(ANSWER_ACTIONS))
        .line_height(px(ANSWER_ACTIONS))
        .p(px(0.0))
}

/// The actions of a message of the user's, which is at the right.
pub(super) fn below_message(actions: gpui::Stateful<Div>) -> gpui::Stateful<Div> {
    actions.absolute().top(relative(1.0)).right(px(0.0))
}

/// A review with what came with it, which may have been left in the agent's input.
pub(super) fn review_message(
    p: &ChatBodyProps<'_>,
    id: &str,
    review: &Arc<Review>,
    (text, images): (&str, &[String]),
    changed: &Changed,
    font: f32,
    found: Option<gpui::Hsla>,
    actions: Option<AnyElement>,
) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    let cwd = p.pane.map_or("", |pane| pane.cwd.as_str());
    let others = &images[..images.len() - own_images(review, images)];
    let (mut others, _) = render_message_images(id, others, cwd, th, lang, &p.cb.on_open_lightbox);
    others.extend(review.files(text).into_iter().map(|file| file_chip(file, th)));
    if review.is_notes() {
        let card = NotesCard {
            review,
            noted: p.noted.get(&review.id).map(Vec::as_slice),
            first: review.follows.as_ref().and_then(|first| p.noted.get(first)).map(Vec::as_slice),
            changed: changed.get(review.follows.as_ref().unwrap_or(&review.id)),
            images,
            others,
            cwd,
            font,
            found,
            open_state: p.open_state,
            on_set_open: p.cb.on_set_open.clone(),
            on_open_lightbox: p.cb.on_open_lightbox.clone(),
            on_notes: p.cb.on_notes.clone(),
            actions,
            th,
            lang,
        };
        return card.render();
    }
    let card = ReviewCard { found, actions, ..review_card(p, review, font) }.render();
    if others.is_empty() {
        return card;
    }
    let others = div().flex().flex_wrap().justify_end().gap(px(8.0)).children(others);
    div().w_full().flex().flex_col().gap(px(6.0)).child(others).child(card).into_any_element()
}

fn review_card<'a>(p: &'a ChatBodyProps<'_>, review: &'a Arc<Review>, font: f32) -> ReviewCard<'a> {
    ReviewCard {
        review,
        font,
        found: None,
        open_state: p.open_state,
        text: ReviewText {
            cwd: p.pane.map(|pane| pane.cwd.clone()).unwrap_or_default(),
            theme: p.theme,
            lang: p.lang,
            svg_renderer: p.svg_renderer.clone(),
            on_open_lightbox: p.cb.on_open_lightbox.clone(),
        },
        on_set_open: p.cb.on_set_open.clone(),
        on: p.cb.on_review.clone(),
        actions: None,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_user_message(
    msg_id: &str,
    time: &str,
    text: &str,
    images: &[String],
    cwd: &str,
    ui_font: f32,
    copied: Option<Copied>,
    find_state: FindMatchState,
    th: KarasTheme,
    lang: Lang,
    on_open_lightbox: Arc<dyn Fn(LightboxItem) + 'static>,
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
                    .child(below_message(render_msg_actions(
                        msg_id,
                        time,
                        text,
                        grp,
                        copied,
                        th,
                        lang,
                        on_quote_message,
                        Some(on_resend_message),
                        None,
                        false,
                    ))),
            )
            .into_any_element();
    }

    let (img_els, decoded_any) =
        render_message_images(msg_id, images, cwd, th, lang, &on_open_lightbox);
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
                .child(below_message(render_msg_actions(
                    msg_id,
                    time,
                    text,
                    grp,
                    copied,
                    th,
                    lang,
                    on_quote_message,
                    Some(on_resend_message),
                    None,
                    false,
                ))),
        )
        .into_any_element()
}

/// A small picture that opens when it is clicked.
pub(crate) fn picture_thumb(
    key: String,
    render: Arc<RenderImage>,
    (width, height): (f32, f32),
    fit: ObjectFit,
    th: KarasTheme,
    on_open: impl Fn() + 'static,
) -> AnyElement {
    div()
        .key(SharedString::from(key))
        .w(px(width))
        .h(px(height))
        .rounded(px(9.0))
        .overflow_hidden()
        .border_1()
        .border_color(with_alpha(th.border, 0.85))
        .bg(th.code_bg)
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.border_color(th.primary))
        .on_click(move |_, _, _| on_open())
        .child(img(ImageSource::Render(render)).size_full().rounded(px(8.0)).object_fit(fit))
        .into_any_element()
}

/// The pictures of a message (blob:sha256, data:image, or local paths) as thumbnails, and whether
/// any of them could be read.
pub(super) fn render_message_images(
    msg_id: &str,
    images: &[String],
    cwd: &str,
    th: KarasTheme,
    lang: Lang,
    on_open_lightbox: &Arc<dyn Fn(LightboxItem) + 'static>,
) -> (Vec<AnyElement>, bool) {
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
            let key = format!("usr-img-{msg_id}-{idx}");
            let thumb = picture_thumb(key, cached.render, (thumb_w, thumb_h), ObjectFit::Cover, th, move || {
                lb(LightboxItem {
                    title: title_lb.clone(),
                    render: render_for_lb.clone(),
                    width: cw,
                    height: ch,
                    source_path: None,
                    drawing: None,
                });
            });
            img_els.push(thumb);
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
    (img_els, decoded_any)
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
}
