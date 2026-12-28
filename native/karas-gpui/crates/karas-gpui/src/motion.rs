//! Reusable 120fps GPUI 0.3 motion primitives matching Alma's HDS & HDC spring/easing physics.

use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, AnyView, App, Context, CursorStyle, ElementId, FontWeight,
    HighlightStyle, Hsla, IntoElement, Render, RenderOnce, ScrollHandle, SharedString,
    SpringAnimation, SpringConfig, Styled, StyledText, Transformation, Window, canvas, div,
    percentage, prelude::*, pulsating_between, px, relative, svg,
};

use crate::mark::Key;
use crate::theme::{KarasTheme, with_alpha};

/// Critically damped ~350ms zero-bounce spring matching Alma's `hdsFramerSpring(350ms, 0)`.
pub const HDS_SPRING: SpringConfig = SpringConfig::new(280.0, 33.4, 1.0);

/// Snappy ~240ms critically damped spring matching Alma's `artTabSpring` / `hdcSegments` thumb glide.
pub const TAB_SPRING: SpringConfig = SpringConfig::new(420.0, 41.0, 1.0);

/// Smooth fast-start, gentle-settle cubic ease-out curve (`1 - (1 - t)^3`).
pub fn ease_out_expo(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Renders an SVG icon continuously rotating 360° per 900ms, phase-synced across the app.
pub fn spinning_svg(
    id: impl Into<ElementId>,
    path: &'static str,
    size_px: f32,
    color: Hsla,
) -> AnyElement {
    svg()
        .path(path)
        .size(px(size_px))
        .text_color(color)
        .flex_shrink_0()
        .with_animation(
            id,
            Animation::new(Duration::from_millis(900))
                .repeat_synced()
                .with_steps(12),
            |el, delta| {
                el.with_transformation(Transformation::rotate(percentage(
                    delta.clamp(0.0, 1.0),
                )))
            },
        )
        .into_any_element()
}

/// Renders a chevron-right icon smoothly rotating `0° <-> 90°` on `TAB_SPRING` (Alma `hdcChevron`).
pub fn rotating_chevron(
    id: impl Into<ElementId>,
    open: bool,
    size_px: f32,
    color: Hsla,
) -> AnyElement {
    let target = if open { 0.25 } else { 0.0 };
    svg()
        .path("icons/chevron-right.svg")
        .size(px(size_px))
        .text_color(color)
        .flex_shrink_0()
        .with_spring(
            id,
            SpringAnimation::new(TAB_SPRING)
                .to(target)
                .with_epsilon(0.002),
            |el, turns| el.with_transformation(Transformation::rotate(percentage(turns))),
        )
        .into_any_element()
}

/// Renders a circular dot gently breathing between `0.42` and `1.0` opacity over 1400ms.
pub fn pulsing_dot(id: impl Into<ElementId>, color: Hsla, size_px: f32) -> AnyElement {
    div()
        .size(px(size_px))
        .rounded_full()
        .bg(color)
        .flex_shrink_0()
        .with_animation(
            id,
            Animation::new(Duration::from_millis(1400))
                .repeat_synced()
                .with_max_fps(12.0)
                .with_easing(pulsating_between(0.42, 1.0)),
            |el, alpha| el.opacity(alpha),
        )
        .into_any_element()
}

/// Alma `hdcRise`: smoothly glides an element vertically from `dy` to `0` while fading `0 -> 1`.
pub fn rise_in(
    id: impl Into<ElementId>,
    dy_px: f32,
    duration_ms: u64,
    el: impl IntoElement + Styled + 'static,
) -> AnyElement {
    el.with_animation(
        id,
        Animation::new(Duration::from_millis(duration_ms)).with_easing(ease_out_expo),
        move |this, t| {
            let offset = dy_px * (1.0 - t);
            let styled = this.opacity(t);
            if dy_px.abs() < 0.01 {
                styled
            } else {
                styled.mt(px(offset))
            }
        },
    )
    .into_any_element()
}

/// The hover background of the row it is the first child of, fading in and out.
#[derive(IntoElement)]
pub struct HoverFade {
    id: ElementId,
    color: Hsla,
    radius: f32,
}

impl HoverFade {
    pub fn new(id: impl Into<ElementId>, color: Hsla, radius: f32) -> Self {
        Self { id: id.into(), color, radius }
    }
}

impl RenderOnce for HoverFade {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hovered = window.use_keyed_state(self.id.clone(), cx, |_, _| false);
        let target = if *hovered.read(cx) { 1.0 } else { 0.0 };
        div()
            .id(self.id)
            .absolute()
            .inset_0()
            .on_hover(move |over, _, cx| {
                hovered.update(cx, |h, cx| {
                    *h = *over;
                    cx.notify();
                })
            })
            .child(
                div()
                    .size_full()
                    .rounded(px(self.radius))
                    .bg(self.color)
                    .with_spring(
                        "fade",
                        SpringAnimation::new(TAB_SPRING).to(target).with_epsilon(0.005),
                        |el, t| el.opacity(t.clamp(0.0, 1.0)),
                    ),
            )
    }
}

/// Fades and lifts a popover smoothly in over 150ms using `ease_out_expo`.
pub fn popover_entrance(
    id: impl Into<ElementId>,
    el: impl IntoElement + Styled + 'static,
) -> AnyElement {
    el.with_animation(
        id,
        Animation::new(Duration::from_millis(150)).with_easing(ease_out_expo),
        |this, t| this.opacity(t).mt(px(4.0 * (1.0 - t))),
    )
    .into_any_element()
}

/// Fades a modal backdrop in from `0.0` to `1.0` opacity over 160ms using `ease_out_expo`.
pub fn modal_backdrop_fade(
    id: impl Into<ElementId>,
    el: impl IntoElement + Styled + 'static,
) -> AnyElement {
    el.with_animation(
        id,
        Animation::new(Duration::from_millis(160)).with_easing(ease_out_expo),
        |this, delta| this.opacity(delta),
    )
    .into_any_element()
}

/// Glides a modal card subtly up into place (`10px -> 0`) while fading in over 190ms.
pub fn modal_card_glide(
    id: impl Into<ElementId>,
    el: impl IntoElement + Styled + 'static,
) -> AnyElement {
    rise_in(id, 10.0, 190, el)
}

/// Slides and fades a page view in over 210ms with `ease_out_expo`.
///
/// `dir` controls slide direction (`+1.0` from right, `-1.0` from left, `0.0` fade only).
pub fn slide_page_entrance(
    id: impl Into<ElementId>,
    dir: f32,
    el: impl IntoElement + Styled + 'static,
) -> AnyElement {
    el.with_animation(
        id,
        Animation::new(Duration::from_millis(210)).with_easing(ease_out_expo),
        move |this, t| {
            let this = this.opacity(t);
            if dir == 0.0 {
                this
            } else {
                this.ml(px(dir * 18.0 * (1.0 - t)))
            }
        },
    )
    .into_any_element()
}

/// Animates an element's width toward `target_w` using `HDS_SPRING` with `0.5px` settling epsilon.
pub fn spring_width(
    id: impl Into<ElementId>,
    target_w: f32,
    initial_w: Option<f32>,
    el: impl IntoElement + Styled + 'static,
) -> AnyElement {
    let mut anim = SpringAnimation::new(HDS_SPRING)
        .to(target_w)
        .with_epsilon(0.5);
    if let Some(init) = initial_w {
        anim = anim.from(init);
    }
    el.with_spring(id, anim, |this, w| this.w(px(w.max(0.0))))
        .into_any_element()
}

/// Moves `el` along with a side of the window that folds: `place` gets 1 while that is open, 0 once
/// it is folded away, and what is between on the way. All that moves with one side has to use this
/// to stay in step.
pub fn with_fold<E: IntoElement + 'static>(
    id: &'static str,
    open: bool,
    el: E,
    place: impl Fn(E, f32) -> E + 'static,
) -> AnyElement {
    let target = if open { 1.0 } else { 0.0 };
    let spring = SpringAnimation::new(HDS_SPRING).to(target).from(target).with_epsilon(0.002);
    el.with_spring(id, spring, move |el, t| place(el, t.clamp(0.0, 1.0))).into_any_element()
}

/// How long after folding something its content is still needed for the closing motion: until
/// `HDS_SPRING` has brought a few thousand pixels to rest.
pub const REVEAL_CLOSE: Duration = Duration::from_millis(650);

/// How long an overlay told to go stays for `leaving` to fade it out.
pub const LEAVE: Duration = Duration::from_millis(200);

/// Wraps an overlay that is rendered for `LEAVE` more after it was closed, fading it out then.
pub fn leaving(id: &'static str, gone: bool, overlay: AnyElement) -> AnyElement {
    div()
        .absolute()
        .inset_0()
        // Also keeps the mouse from a web page underneath.
        .occlude()
        .child(overlay)
        .with_spring(
            id,
            SpringAnimation::new(SpringConfig::new(1200.0, 69.3, 1.0))
                .to(if gone { 0.0 } else { 1.0 })
                .from(1.0)
                .with_epsilon(0.005),
            |el, t| el.opacity(t.clamp(0.0, 1.0)),
        )
        .into_any_element()
}

struct RevealState {
    /// Natural height of the content, once laid out.
    height: Option<f32>,
    /// It was seen folded, or was folded since: from now on it moves. What is open from the start
    /// is simply there.
    moves: bool,
}

/// Unfolds and folds `content` by its natural height on `HDS_SPRING`, pushing what is below along.
/// Pass the content while it is open and for `REVEAL_CLOSE` after, and render it in both states so
/// it knows where it comes from.
#[derive(IntoElement)]
pub struct Reveal {
    id: ElementId,
    open: bool,
    content: Option<AnyElement>,
}

impl Reveal {
    pub fn new(id: impl Into<ElementId>, open: bool, content: Option<AnyElement>) -> Self {
        Self {
            id: id.into(),
            open,
            content,
        }
    }
}

impl RenderOnce for Reveal {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = self.open;
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| RevealState {
            height: None,
            moves: !open,
        });
        if !open && !state.read(cx).moves {
            state.update(cx, |s, _| s.moves = true);
        }
        let Some(content) = self.content else {
            return div().into_any_element();
        };
        let (height, moves) = {
            let s = state.read(cx);
            (s.height, s.moves)
        };
        let measure = canvas(
            move |bounds, _, cx| {
                let h = f32::from(bounds.size.height);
                state.update(cx, |s, cx| {
                    if s.height.is_none_or(|old| (old - h).abs() > 0.5) {
                        s.height = Some(h);
                        if s.moves {
                            cx.notify();
                        }
                    }
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let body = div()
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(div().relative().w_full().flex_shrink_0().child(content).child(measure));
        if !moves {
            return body.into_any_element();
        }
        let full = height.unwrap_or(0.0);
        let target = if open { full } else { 0.0 };
        body.with_spring(
            self.id,
            SpringAnimation::new(HDS_SPRING)
                .to(target)
                .from(if open { 0.0 } else { full })
                .with_epsilon(0.5),
            move |el, h| {
                // At rest it takes its own height, so content that grows is never cut off.
                if open && height.is_some() && (h - target).abs() < 0.5 {
                    el
                } else {
                    el.h(px(h.max(0.0)))
                        .opacity((h / full.max(1.0)).clamp(0.0, 1.0))
                }
            },
        )
        .into_any_element()
    }
}

/// On/off switch whose knob glides and whose track fills on `TAB_SPRING`.
pub fn toggle_switch(
    id: &'static str,
    on: bool,
    th: KarasTheme,
    on_toggle: Arc<dyn Fn() + 'static>,
) -> AnyElement {
    let target = if on { 1.0 } else { 0.0 };
    let spring = || SpringAnimation::new(TAB_SPRING).to(target).with_epsilon(0.005);
    div()
        .key(id)
        .relative()
        .flex_shrink_0()
        .w(px(34.0))
        .h(px(20.0))
        .rounded_full()
        .bg(with_alpha(th.fg, if th.dark { 0.14 } else { 0.16 }))
        .cursor(CursorStyle::PointingHand)
        .on_click(move |_, _, _| on_toggle())
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded_full()
                .bg(th.primary)
                .with_spring("fill", spring(), |el, t| el.opacity(t.clamp(0.0, 1.0))),
        )
        .child(
            div()
                .absolute()
                .top(px(2.0))
                .size(px(16.0))
                .rounded_full()
                .bg(gpui::white())
                .shadow_xs()
                .with_spring("knob", spring(), |el, t| el.left(px(2.0 + 14.0 * t))),
        )
        .into_any_element()
}

/// Computes UTF-8-safe highlight ranges for Alma's sweeping luminous text shimmer (`hdcShimmer`).
pub(crate) fn shimmer_band_highlights(
    text: &str,
    phase: f32,
    base: Hsla,
    bright: Hsla,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let chars: Vec<(usize, usize)> = text
        .char_indices()
        .map(|(start, ch)| (start, start + ch.len_utf8()))
        .collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let n = chars.len() as f32;
    let center = (phase.clamp(0.0, 1.0) * (n + 10.0)) - 5.0;
    let half_w = (n * 0.22).clamp(2.5, 7.5);
    let mut out: Vec<(Range<usize>, HighlightStyle)> = Vec::with_capacity(chars.len());
    for (idx, (start, end)) in chars.into_iter().enumerate() {
        let dist = ((idx as f32) - center).abs();
        let weight = if dist >= half_w {
            0.0
        } else {
            let x = 1.0 - (dist / half_w);
            x * x * (3.0 - 2.0 * x)
        };
        let col = Hsla {
            h: base.h + (bright.h - base.h) * weight,
            s: base.s + (bright.s - base.s) * weight,
            l: base.l + (bright.l - base.l) * weight,
            a: base.a + (bright.a - base.a) * weight,
        };
        out.push((
            start..end,
            HighlightStyle {
                color: Some(col),
                ..Default::default()
            },
        ));
    }
    out
}

/// Alma `hdcShimmer`: continuous 1800ms phase-synced luminous shimmer sweeping across single-line text.
pub fn shimmer_text(
    id: impl Into<ElementId>,
    text: impl Into<String>,
    size_px: f32,
    base_color: Hsla,
    highlight_color: Hsla,
) -> AnyElement {
    let owned = text.into();
    div()
        .min_w_0()
        .flex_1()
        .text_size(px(size_px))
        .font_weight(FontWeight::MEDIUM)
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .with_animation(
            id,
            Animation::new(Duration::from_millis(1800))
                .repeat_synced()
                .with_max_fps(16.0),
            move |el, phase| {
                let hls = shimmer_band_highlights(&owned, phase, base_color, highlight_color);
                el.child(StyledText::new(owned.clone()).with_highlights(hls))
            },
        )
        .into_any_element()
}

/// Native macOS/Alma floating tooltip with optional monospace shortcut keycap (`⌘B`, `⌘\`, …).
pub struct KarasTooltip {
    label: SharedString,
    detail: Option<SharedString>,
    shortcut: Option<SharedString>,
    theme: KarasTheme,
}

impl Render for KarasTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let th = self.theme;
        div()
            .px(px(8.5))
            .py(px(4.5))
            .rounded(px(7.0))
            .bg(th.popover)
            .border_1()
            .border_color(with_alpha(th.border, 0.92))
            .shadow_md()
            .flex()
            .items_center()
            .gap(px(6.5))
            .child(
                div()
                    .max_w(px(420.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(th.fg)
                            .child(self.label.clone()),
                    )
                    .children(self.detail.clone().map(|detail| {
                        div().text_size(px(11.0)).text_color(th.muted_fg).child(detail)
                    })),
            )
            .when_some(self.shortcut.clone(), |d, kb| {
                d.child(
                    div()
                        .px(px(4.5))
                        .py(px(1.0))
                        .rounded(px(4.0))
                        .bg(with_alpha(th.fg, if th.dark { 0.10 } else { 0.07 }))
                        .text_size(px(10.0))
                        .font_family("JetBrainsMono Nerd Font Mono")
                        .text_color(with_alpha(th.muted_fg, 0.95))
                        .whitespace_nowrap()
                        .child(kb),
                )
            })
    }
}

/// Builds a tooltip closure for GPUI `Stateful<Div>::tooltip(...)`.
pub fn tooltip_view(
    label: impl Into<SharedString>,
    shortcut: Option<&'static str>,
    theme: KarasTheme,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let lbl: SharedString = label.into();
    let kb = shortcut.map(SharedString::from);
    move |_window: &mut Window, cx: &mut App| {
        let lbl = lbl.clone();
        let kb = kb.clone();
        cx.new(|_| KarasTooltip {
            label: lbl,
            detail: None,
            shortcut: kb,
            theme,
        })
        .into()
    }
}

/// A tooltip with a second, quieter line under its label.
pub fn detail_tooltip_view(
    label: SharedString,
    detail: Option<SharedString>,
    theme: KarasTheme,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| {
        cx.new(|_| KarasTooltip {
            label: label.clone(),
            detail: detail.clone(),
            shortcut: None,
            theme,
        })
        .into()
    }
}

/// Computes `(top_px, thumb_height_px)` for a vertical overlay scrollbar inside `viewport_h`.
/// Returns `None` when the content fits without scrolling.
pub fn compute_overlay_scrollbar(
    offset_y: f32,
    max_offset_y: f32,
    viewport_h: f32,
) -> Option<(f32, f32)> {
    if max_offset_y <= 8.0 || viewport_h <= 32.0 {
        return None;
    }
    let inset = 6.0f32;
    let track_h = (viewport_h - inset * 2.0).max(20.0);
    let content_h = viewport_h + max_offset_y;
    let thumb_h = ((viewport_h / content_h) * track_h).clamp(28.0, track_h * 0.85);
    let scrolled = (-offset_y).clamp(0.0, max_offset_y);
    let ratio = (scrolled / max_offset_y).clamp(0.0, 1.0);
    let top = inset + ratio * (track_h - thumb_h);
    Some((top, thumb_h))
}

/// Renders a quiet native macOS overlay scrollbar pill along the right edge of a scrollable region.
pub fn render_overlay_scrollbar(handle: &ScrollHandle, th: KarasTheme) -> Option<AnyElement> {
    let max_y = f32::from(handle.max_offset().y);
    let off_y = f32::from(handle.offset().y);
    let vp_h = f32::from(handle.bounds().size.height);
    let (top_px, thumb_h) = compute_overlay_scrollbar(off_y, max_y, vp_h)?;
    Some(
        div()
            .absolute()
            .top(px(top_px))
            .right(px(3.0))
            .w(px(5.0))
            .h(px(thumb_h))
            .rounded_full()
            .bg(with_alpha(th.fg, if th.dark { 0.22 } else { 0.20 }))
            .into_any_element(),
    )
}

/// Descriptor for one item inside a spring-sliding Alma segmented control (`hdcSegmentsOpts`).
pub struct SegmentedItem {
    pub id: SharedString,
    pub icon: Option<&'static str>,
    pub label: Option<SharedString>,
    pub tooltip: Option<(SharedString, Option<&'static str>)>,
}

/// Computes exact border-box dimensions `(total_w, inner_w, inner_h)` for `segmented_pill_control`
/// so the `1px` outer border never squeezes or skews the sliding thumb.
pub(crate) fn segmented_pill_geometry(
    count: usize,
    seg_w: f32,
    height: f32,
    pad: f32,
    border: f32,
) -> (f32, f32, f32) {
    let c = count.max(1) as f32;
    let inner_w = seg_w * c;
    let total_w = inner_w + 2.0 * (pad + border);
    let inner_h = (height - 2.0 * (pad + border)).max(16.0);
    (total_w, inner_w, inner_h)
}

/// Alma `hdcSegmentsOpts` segmented pill control with a 120fps `TAB_SPRING` sliding thumb.
#[allow(clippy::too_many_arguments)]
pub fn segmented_pill_control(
    thumb_id: impl Into<ElementId>,
    items: Vec<SegmentedItem>,
    active_idx: usize,
    seg_w: f32,
    height: f32,
    th: KarasTheme,
    on_select: Arc<dyn Fn(usize) + 'static>,
) -> AnyElement {
    let count = items.len().max(1);
    let active_clamped = active_idx.min(count - 1);
    let pad = 2.0f32;
    let border = 1.0f32;
    let (total_w, inner_w, inner_h) = segmented_pill_geometry(count, seg_w, height, pad, border);
    let target_x = (active_clamped as f32) * seg_w;

    let track_bg = with_alpha(th.fg, if th.dark { 0.055 } else { 0.065 });
    let thumb_bg = if th.dark {
        with_alpha(th.fg, 0.14)
    } else {
        th.card
    };
    let thumb_border = if th.dark {
        with_alpha(th.fg, 0.09)
    } else {
        with_alpha(th.border, 0.78)
    };

    let thumb = div()
        .absolute()
        .top_0()
        .w(px(seg_w))
        .h(px(inner_h))
        .rounded(px(5.5))
        .bg(thumb_bg)
        .border_1()
        .border_color(thumb_border)
        .when(!th.dark, |d| d.shadow_xs())
        .with_spring(
            thumb_id,
            SpringAnimation::new(TAB_SPRING)
                .to(target_x)
                .with_epsilon(0.25),
            |el, x| el.left(px(x)),
        );

    let mut buttons: Vec<AnyElement> = Vec::with_capacity(items.len());
    for (idx, item) in items.into_iter().enumerate() {
        let is_active = idx == active_clamped;
        let cb = on_select.clone();
        let fg = if is_active {
            th.fg
        } else {
            with_alpha(th.muted_fg, 0.85)
        };
        let mut btn = div()
            .key(item.id)
            .w(px(seg_w))
            .h(px(inner_h))
            .rounded(px(5.5))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(4.5))
            .cursor(CursorStyle::PointingHand)
            .text_color(fg)
            .hover(move |s| s.text_color(th.fg))
            .active(|s| s.opacity(0.72))
            .on_click(move |_, _, _| cb(idx))
            .when_some(item.icon, |d, path| {
                d.child(
                    svg()
                        .path(path)
                        .size(px(13.5))
                        .text_color(fg)
                        .flex_shrink_0(),
                )
            })
            .when_some(item.label, |d, lbl| {
                d.child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(if is_active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .line_height(relative(1.0))
                        .child(lbl),
                )
            });
        if let Some((tip_lbl, tip_kb)) = item.tooltip {
            btn = btn.tooltip(tooltip_view(tip_lbl, tip_kb, th));
        }
        buttons.push(btn.into_any_element());
    }

    div()
        .w(px(total_w))
        .h(px(height))
        .p(px(pad))
        .rounded(px(8.0))
        .bg(track_bg)
        .border_1()
        .border_color(with_alpha(th.divider, if th.dark { 0.45 } else { 0.55 }))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .child(
            div()
                .relative()
                .w(px(inner_w))
                .h(px(inner_h))
                .flex()
                .items_center()
                .child(thumb)
                .child(
                    div()
                        .relative()
                        .w(px(inner_w))
                        .h(px(inner_h))
                        .flex()
                        .items_center()
                        .children(buttons),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui::{SpringState, hsla, white};

    use super::*;

    #[test]
    fn hds_spring_is_critically_damped_and_settles_without_overshoot() {
        let mut state = SpringState {
            position: 0.0,
            velocity: 0.0,
        };
        let target = 1.0_f32;
        let dt = 1.0 / 120.0;
        let mut max_pos = 0.0_f32;

        for _ in 0..120 {
            state = HDS_SPRING.step(state, target, dt);
            max_pos = max_pos.max(state.position);
        }

        assert!(max_pos <= target + 0.005, "max_pos={max_pos} overshot");
        assert!(
            HDS_SPRING.is_settled(state, target, 0.005),
            "spring did not settle: pos={}, vel={}",
            state.position,
            state.velocity
        );
    }

    #[test]
    fn tab_spring_settles_snappily_without_overshoot() {
        let mut state = SpringState {
            position: 0.0,
            velocity: 0.0,
        };
        let target = 100.0_f32;
        let dt = 1.0 / 120.0;
        let mut max_pos = 0.0_f32;
        for _ in 0..90 {
            state = TAB_SPRING.step(state, target, dt);
            max_pos = max_pos.max(state.position);
        }
        assert!(max_pos <= target + 0.5, "tab spring overshot: {max_pos}");
        assert!(
            TAB_SPRING.is_settled(state, target, 0.25),
            "tab spring did not settle: pos={}, vel={}",
            state.position,
            state.velocity
        );
    }

    #[test]
    fn ease_out_expo_clamps_and_eases_monotonically() {
        assert_eq!(ease_out_expo(-0.5), 0.0);
        assert_eq!(ease_out_expo(0.0), 0.0);
        assert_eq!(ease_out_expo(1.0), 1.0);
        assert_eq!(ease_out_expo(1.5), 1.0);
        assert!(ease_out_expo(0.25) > 0.5);
        assert!(ease_out_expo(0.5) > ease_out_expo(0.25));
        assert!(ease_out_expo(0.75) > ease_out_expo(0.5));
    }

    #[test]
    fn shimmer_band_highlights_preserves_cjk_utf8_boundaries() {
        let s = "正在执行 cargo test — 89 tests";
        let hls = shimmer_band_highlights(s, 0.45, hsla(0.0, 0.0, 0.5, 0.6), white());
        assert_eq!(hls.len(), s.chars().count());
        let mut cursor = 0usize;
        for (range, _) in &hls {
            assert_eq!(range.start, cursor);
            assert!(s.is_char_boundary(range.start));
            assert!(s.is_char_boundary(range.end));
            cursor = range.end;
        }
        assert_eq!(cursor, s.len());
    }

    #[test]
    fn motion_primitives_construct_elements() {
        let _ = spinning_svg("test-spin", "icons/loader.svg", 14.0, white());
        let _ = rotating_chevron("test-chev", true, 12.0, white());
        let _ = pulsing_dot("test-pulse", white(), 8.0);
        let _ = rise_in("test-rise", 8.0, 220, div());
        let _ = popover_entrance("test-pop", div());
        let _ = modal_backdrop_fade("test-backdrop", div());
        let _ = modal_card_glide("test-card-glide", div());
        let _ = slide_page_entrance("test-slide", 1.0, div());
        let _ = spring_width("test-spring-w", 660.0, Some(494.0), div());
        let _ = shimmer_text("test-shim", "Working…", 12.5, white(), white());
    }

    #[test]
    fn segmented_pill_geometry_accounts_for_border_and_padding_exactly() {
        let (total_w, inner_w, inner_h) = segmented_pill_geometry(3, 30.0, 28.0, 2.0, 1.0);
        assert_eq!(inner_w, 90.0);
        assert_eq!(total_w, 96.0);
        assert_eq!(inner_h, 22.0);
        assert_eq!(total_w - inner_w, 6.0);
    }

    #[test]
    fn compute_overlay_scrollbar_maps_scroll_progress_and_clamps() {
        assert_eq!(compute_overlay_scrollbar(0.0, 0.0, 600.0), None);
        let (top0, h0) = compute_overlay_scrollbar(0.0, 1200.0, 600.0).unwrap();
        let (top_mid, h_mid) = compute_overlay_scrollbar(-600.0, 1200.0, 600.0).unwrap();
        let (top_end, h_end) = compute_overlay_scrollbar(-1200.0, 1200.0, 600.0).unwrap();
        assert_eq!(h0, h_mid);
        assert_eq!(h0, h_end);
        assert!(top0 < top_mid && top_mid < top_end);
        assert!((top_end + h_end - (600.0 - 6.0)).abs() < 0.01);
    }
}
