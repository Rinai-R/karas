//! Reusable 120fps GPUI 0.3 motion primitives matching Alma's HDS spring and easing physics.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, ElementId, Hsla, IntoElement, SpringAnimation,
    SpringConfig, Styled, Transformation, div, percentage, pulsating_between, px, svg,
};

/// Critically damped ~350ms zero-bounce spring matching Alma's `hdsFramerSpring(350ms, 0)`.
pub const HDS_SPRING: SpringConfig = SpringConfig::new(280.0, 33.4, 1.0);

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
            Animation::new(Duration::from_millis(900)).repeat_synced(),
            |el, delta| {
                el.with_transformation(Transformation::rotate(percentage(
                    delta.clamp(0.0, 1.0),
                )))
            },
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
                .with_easing(pulsating_between(0.42, 1.0)),
            |el, alpha| el.opacity(alpha),
        )
        .into_any_element()
}

/// Fades a popover in from `0.0` to `1.0` opacity over 150ms using `ease_out_expo`.
pub fn popover_entrance(
    id: impl Into<ElementId>,
    el: impl IntoElement + Styled + 'static,
) -> AnyElement {
    el.with_animation(
        id,
        Animation::new(Duration::from_millis(150)).with_easing(ease_out_expo),
        |this, delta| this.opacity(delta),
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

#[cfg(test)]
mod tests {
    use gpui::{SpringState, white};

    use super::*;

    #[test]
    fn ease_out_expo_clamps_and_eases_monotonically() {
        assert_eq!(ease_out_expo(-1.0), 0.0);
        assert_eq!(ease_out_expo(0.0), 0.0);
        assert_eq!(ease_out_expo(1.0), 1.0);
        assert_eq!(ease_out_expo(2.0), 1.0);
        assert!((ease_out_expo(0.5) - 0.875).abs() < 1e-6);

        let mut prev = 0.0;
        for step in 1..20 {
            let t = step as f32 / 20.0;
            let v = ease_out_expo(t);
            assert!(v > prev, "expected monotonic increase at t={t}");
            assert!(v > t, "expected fast-start ease-out above linear at t={t}");
            prev = v;
        }
    }

    #[test]
    fn hds_spring_is_critically_damped_and_settles_without_overshoot() {
        let (omega, zeta) = HDS_SPRING.canonical();
        assert!(omega > 15.0 && omega < 18.0);
        assert!((zeta - 1.0).abs() < 0.01);

        let target = 260.0;
        let dt = 1.0 / 120.0;
        let mut state = SpringState {
            position: 0.0,
            velocity: 0.0,
        };
        let mut max_pos = 0.0f32;
        for _ in 0..72 {
            state = HDS_SPRING.step(state, target, dt);
            max_pos = max_pos.max(state.position);
        }
        assert!(max_pos <= target + 0.5, "unexpected overshoot: {max_pos}");
        assert!(
            (state.position - target).abs() < 0.5,
            "spring did not settle within 600ms: {}",
            state.position
        );
    }

    #[test]
    fn motion_primitives_construct_elements() {
        let _ = spinning_svg("spin-test", "icons/loader.svg", 14.0, white());
        let _ = pulsing_dot("dot-test", white(), 8.0);
        let _ = popover_entrance("popover-test", div());
        let _ = modal_backdrop_fade("modal-test", div());
        let _ = slide_page_entrance("slide-right", 1.0, div());
        let _ = slide_page_entrance("slide-fade", 0.0, div());
        let _ = spring_width("spring-w-init", 260.0, Some(0.0), div());
        let _ = spring_width("spring-w-default", 260.0, None, div());
    }
}
