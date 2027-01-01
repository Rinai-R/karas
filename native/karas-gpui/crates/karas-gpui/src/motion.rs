//! Reusable 120fps GPUI 0.3 motion primitives matching Alma's HDS & HDC spring/easing physics.

use std::cell::Cell;
use std::f32::consts::TAU;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, AnyView, App, Bounds, ContentMask, Context, CursorStyle,
    Easing, Element, ElementId, FontWeight, GlobalElementId, Hsla, InspectorElementId, IntoElement,
    LayoutId, Pixels, Render, RenderOnce, ScrollHandle, SharedString, SpringAnimation, SpringConfig,
    Styled, Task, TimedTransformation, Transformation, Window, canvas, div, prelude::*,
    px, radians, relative, svg,
};

use crate::fade::set_fade;
use crate::mark::Key;
use crate::theme::{KarasTheme, with_alpha};

/// Critically damped ~350ms zero-bounce spring matching Alma's `hdsFramerSpring(350ms, 0)`.
pub const HDS_SPRING: SpringConfig = SpringConfig::new(280.0, 33.4, 1.0);

/// Snappy ~240ms critically damped spring matching Alma's `artTabSpring` / `hdcSegments` thumb glide.
pub const TAB_SPRING: SpringConfig = SpringConfig::new(420.0, 41.0, 1.0);

/// For what answers the mouse, such as a color: about 150ms.
pub const QUICK_SPRING: SpringConfig = SpringConfig::new(1500.0, 77.5, 1.0);

/// What comes up over other things, and what goes: out is a bit faster than in.
const COME_SPRING: SpringConfig = SpringConfig::new(700.0, 52.9, 1.0);
const LEAVE_SPRING: SpringConfig = SpringConfig::new(1200.0, 69.3, 1.0);

/// Smooth fast-start, gentle-settle cubic ease-out curve (`1 - (1 - t)^3`).
pub fn ease_out_expo(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// An icon that keeps turning. The window turns it in the picture it already has: anything that
/// moves by being drawn again has the whole window drawn again with it.
pub fn spinning_svg(path: &'static str, size_px: f32, color: Hsla) -> AnyElement {
    let turn = TimedTransformation::rotation(Duration::from_millis(900), Transformation::default());
    svg()
        .path(path)
        .size(px(size_px))
        .text_color(color)
        .flex_shrink_0()
        .with_timed_transformation(turn.with_max_fps(30.0))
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
            // The spring goes a little past its ends, which `percentage` refuses.
            |el, turns| el.with_transformation(Transformation::rotate(radians(turns * TAU))),
        )
        .into_any_element()
}

/// A dot that gently fades and comes back.
pub fn pulsing_dot(color: Hsla, size_px: f32) -> AnyElement {
    const DOT: &[u8] =
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><circle cx="4" cy="4" r="4"/></svg>"#;
    let fade = TimedTransformation::new(Duration::from_millis(1400))
        .to(Transformation::alpha(0.42))
        .with_easing(Easing::EaseInOut)
        .alternate()
        .with_max_fps(20.0);
    svg()
        .data(DOT)
        .size(px(size_px))
        .text_color(color)
        .flex_shrink_0()
        .with_timed_transformation(fade)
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

/// Fades what lies over other things in, up from `dy` below its place, and out the same way once
/// `gone`. Turned around halfway, it goes on from there. Render it as long as its [`Exit`] says.
pub fn come_and_go(
    id: impl Into<ElementId>,
    gone: bool,
    dy: f32,
    el: impl IntoElement + Styled + 'static,
) -> AnyElement {
    let spring = SpringAnimation::new(if gone { LEAVE_SPRING } else { COME_SPRING })
        .to(if gone { 0.0 } else { 1.0 })
        .from(0.0)
        .with_epsilon(0.005);
    let el = el.with_spring(id, spring, move |el, t| {
        let t = t.clamp(0.0, 1.0);
        let el = el.opacity(t);
        if dy == 0.0 { el } else { el.mt(px(dy * (1.0 - t))) }
    });
    Inert::when(gone, el)
}

/// Shows an element without the mouse finding it: clicks go to what is below.
pub struct Inert {
    child: AnyElement,
    inert: bool,
}

impl Inert {
    pub fn when(inert: bool, child: impl IntoElement) -> AnyElement {
        Self { child: child.into_any_element(), inert }.into_any_element()
    }
}

impl Element for Inert {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // Only where the mouse finds something is cut off here. It is painted without this mask.
        let nowhere = self.inert.then(|| ContentMask { bounds: Bounds::default() });
        window.with_content_mask(nowhere, |window| self.child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

/// Something that is shown for a moment longer once it is closed, to be seen going. Keeps what it
/// showed last, so that it goes as it was.
pub struct Exit<T = ()> {
    last: Option<T>,
    /// Set once it has had its time, and the timer that does so.
    leaving: Option<(Rc<Cell<bool>>, Task<()>)>,
}

impl<T> Default for Exit<T> {
    fn default() -> Self {
        Self { last: None, leaving: None }
    }
}

impl<T> Exit<T> {
    /// To be called on every frame. `now` is what it shows, or `None` while it is closed, which it
    /// still shows for as long as `stay`.
    pub fn follow<V: 'static>(&mut self, now: Option<T>, stay: Duration, cx: &Context<V>) {
        if now.is_some() {
            self.last = now;
            self.leaving = None;
            return;
        }
        match &self.leaving {
            Some((over, _)) if over.get() => self.forget(),
            None if self.last.is_some() => {
                let over = Rc::new(Cell::new(false));
                let told = over.clone();
                let timer = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(stay).await;
                    told.set(true);
                    let _ = this.update(cx, |_, cx| cx.notify());
                });
                self.leaving = Some((over, timer));
            }
            _ => {}
        }
    }

    /// What to show, if anything, and whether it is on its way out.
    pub fn shown(&self) -> Option<(&T, bool)> {
        self.last.as_ref().map(|last| (last, self.leaving.is_some()))
    }

    pub fn is_leaving(&self) -> bool {
        self.leaving.is_some()
    }

    /// Something that takes room, for an exit that stays for `FOLD`. To be rendered also while it
    /// is closed.
    pub fn reveal(
        &self,
        id: impl Into<ElementId>,
        content: impl FnOnce(&T) -> AnyElement,
    ) -> Reveal {
        let open = self.last.is_some() && self.leaving.is_none();
        Reveal::new(id, open, self.last.as_ref().map(content)).quick()
    }

    /// Takes it away at once.
    pub fn forget(&mut self) {
        *self = Self::default();
    }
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
    id: impl Into<ElementId>,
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

/// How long something that was closed stays for `come_and_go` or `leaving` to fade it out.
pub const LEAVE: Duration = Duration::from_millis(200);

/// The same for a `quick` [`Reveal`].
pub const FOLD: Duration = Duration::from_millis(320);

/// Wraps what covers the window and comes in by itself, fading it out once it is `gone`.
pub fn leaving(id: impl Into<ElementId>, gone: bool, overlay: impl IntoElement) -> AnyElement {
    let overlay = div()
        .absolute()
        .inset_0()
        // Also keeps the mouse from a web page underneath.
        .occlude()
        .child(overlay)
        .with_spring(
            id,
            SpringAnimation::new(LEAVE_SPRING)
                .to(if gone { 0.0 } else { 1.0 })
                .from(1.0)
                .with_epsilon(0.005),
            |el, t| el.opacity(t.clamp(0.0, 1.0)),
        );
    Inert::when(gone, overlay)
}

struct RevealState {
    /// Natural height of the content, once laid out.
    height: Option<f32>,
    /// How much of it shows while it is folded, if the content knows better than who asked for it.
    least: Option<f32>,
    /// It was seen folded, or was folded since: from now on it moves. What is open from the start
    /// is simply there.
    moves: bool,
    /// It was folded when it first came up.
    began_folded: bool,
}

/// What a line that unfolds the rest takes.
const MORE_ROOM: f32 = 24.0;

/// Unfolds and folds `content` by its natural height on `HDS_SPRING`, pushing what is below along.
/// Pass the content while it is open and for `REVEAL_CLOSE` after, and render it in both states so
/// it knows where it comes from.
#[derive(IntoElement)]
pub struct Reveal {
    id: ElementId,
    open: bool,
    content: Option<AnyElement>,
    peek: Option<Peek>,
    quick: bool,
}

struct Peek {
    height: f32,
    exact: Rc<Cell<Option<f32>>>,
    more: AnyElement,
}

impl Reveal {
    pub fn new(id: impl Into<ElementId>, open: bool, content: Option<AnyElement>) -> Self {
        Self {
            id: id.into(),
            open,
            content,
            peek: None,
            quick: false,
        }
    }

    /// For what is opened and closed all the time. Its content is needed for `FOLD` after.
    pub fn quick(mut self) -> Self {
        self.quick = true;
        self
    }

    /// Folded, it still shows this much of its content, which is then always needed, with text that
    /// fades out over the lower part. While it is laid out, the content sets in `exact` where it can
    /// be cut off. `more` stands below, unless folding would save no more room than that takes.
    pub fn peek(mut self, height: f32, exact: Rc<Cell<Option<f32>>>, more: AnyElement) -> Self {
        self.peek = Some(Peek { height, exact, more });
        self
    }
}

impl RenderOnce for Reveal {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = self.open;
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| RevealState {
            height: None,
            least: None,
            moves: !open,
            began_folded: !open,
        });
        if !open && !state.read(cx).moves {
            state.update(cx, |s, _| s.moves = true);
        }
        let Some(content) = self.content else {
            return div().into_any_element();
        };
        let (height, least, moves, began_folded) = {
            let s = state.read(cx);
            (s.height, s.least, s.moves, s.began_folded)
        };
        let peeks = self.peek.is_some();
        let exact = self.peek.as_ref().map(|peek| peek.exact.clone());
        let measure = canvas(
            move |bounds, _, cx| {
                let h = f32::from(bounds.size.height);
                let least = exact.as_ref().and_then(|exact| exact.get());
                state.update(cx, |s, cx| {
                    if s.least != least || s.height.is_none_or(|old| (old - h).abs() > 0.5) {
                        s.height = Some(h);
                        s.least = least;
                        if s.moves || peeks {
                            cx.notify();
                        }
                    }
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let full = height.unwrap_or(0.0);
        let fade_from = peeks.then(|| {
            canvas(
                move |shown, _, _| {
                    let hidden = px(full) - shown.size.height;
                    let end = shown.bottom();
                    // Shorter as the rest comes into view, so it doesn't end at once.
                    let start = end - hidden.min(shown.size.height * 0.7);
                    // The last line can still be read.
                    let end = end + hidden.min(px(10.0));
                    set_fade((hidden > px(0.5)).then_some(start..end));
                },
                |_, (), _, _| {},
            )
            .absolute()
            .inset_0()
        });
        let fade_to = peeks.then(|| canvas(|_, _, _| set_fade(None), |_, (), _, _| {}).absolute());
        let body = div()
            .relative()
            .w_full()
            .flex()
            .flex_col()
            // What stands open cuts off no shadow.
            .when(!self.quick, |d| d.overflow_hidden())
            .children(fade_from)
            .child(div().relative().w_full().flex_shrink_0().child(content).child(measure))
            .children(fade_to);
        let folds_away = !open && !peeks;
        let (least, more) =
            self.peek.map_or((0.0, None), |peek| (least.unwrap_or(peek.height), Some(peek.more)));
        if peeks && height.is_none() && !open {
            // Not measured yet, so there is nothing to move from.
            return body.max_h(px(least)).into_any_element();
        }
        let more = more.filter(|_| full > least + MORE_ROOM);
        if peeks && more.is_none() {
            return body.into_any_element();
        }
        let folded = least.min(full);
        let target = if open { full } else { folded };
        let body = if moves {
            let spring = match (self.quick, open) {
                (false, _) => HDS_SPRING,
                (true, true) => TAB_SPRING,
                (true, false) => LEAVE_SPRING,
            };
            let spring = SpringAnimation::new(spring)
                .to(target)
                .from(if open || (peeks && began_folded) { folded } else { full })
                .with_epsilon(0.5);
            body.with_spring(self.id, spring, move |el, h| {
                // At rest it takes its own height, so content that grows is never cut off.
                if open && height.is_some() && (h - target).abs() < 0.5 {
                    return el;
                }
                let el = el.h(px(h.max(0.0))).overflow_hidden();
                if peeks { el } else { el.opacity((h / full.max(1.0)).clamp(0.0, 1.0)) }
            })
            .into_any_element()
        } else {
            body.into_any_element()
        };
        match more {
            Some(more) => div().w_full().flex().flex_col().child(body).child(more).into_any_element(),
            None => Inert::when(folds_away, body),
        }
    }
}

/// On/off switch whose knob glides and whose track fills on `TAB_SPRING`.
pub fn toggle_switch(
    id: impl Into<ElementId>,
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
        // It isn't within what the window gives its font.
        div()
            .font_family(th.fonts.ui)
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
                        .font_family(th.fonts.mono)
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
    use gpui::{SpringState, white};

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
    fn motion_primitives_construct_elements() {
        let _ = spinning_svg("icons/loader.svg", 14.0, white());
        let _ = rotating_chevron("test-chev", true, 12.0, white());
        let _ = pulsing_dot(white(), 8.0);
        let _ = rise_in("test-rise", 8.0, 220, div());
        let _ = come_and_go("test-pop", false, 4.0, div());
        let _ = modal_backdrop_fade("test-backdrop", div());
        let _ = modal_card_glide("test-card-glide", div());
        let _ = slide_page_entrance("test-slide", 1.0, div());
        let _ = spring_width("test-spring-w", 660.0, Some(494.0), div());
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
