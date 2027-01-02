//! What a session is at, as a small mark that moves. Only this draws one, so a state looks the same
//! wherever it shows.
//!
//! A mark is a few shapes that the window moves in the picture it already has. Anything that moves
//! by being drawn again has the whole window drawn again with it.

use std::cell::Cell;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, App, Easing, Hsla, IntoElement, RenderOnce, SharedString, Svg,
    TimedTransformation, Transformation, Window, div, point, prelude::*, px, radians, size, svg,
};

use crate::ui::mark::Key;
use crate::ui::motion::ease_out_expo;
use crate::ui::theme::KarasTheme;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Start,
    Think,
    Work,
    /// A command runs.
    Run,
    Write,
    /// It goes no further without the user.
    Ask,
    Failed,
    /// It finished, and the user hasn't seen it yet.
    Done,
    /// Its agent was quit, and starts again with a message.
    Asleep,
}

/// The orange of what waits for the user.
pub fn terracotta(th: KarasTheme) -> Hsla {
    if th.dark { gpui::rgb(0xC88D6E).into() } else { gpui::rgb(0xC27850).into() }
}

/// Where a shape is: moved by parts of the mark's side, and turned by degrees.
#[derive(Clone, Copy)]
struct Pose {
    x: f32,
    y: f32,
    scale: (f32, f32),
    turn: f32,
    alpha: f32,
}

const REST: Pose = Pose { x: 0.0, y: 0.0, scale: (1.0, 1.0), turn: 0.0, alpha: 1.0 };

/// A shape and its way. With reduced motion it stays at `from`, so those have to tell the states
/// apart too.
struct Layer {
    svg: &'static str,
    /// There and back.
    ms: u64,
    from: Pose,
    to: Pose,
    easing: Easing,
}

const fn still(svg: &'static str) -> Layer {
    Layer { svg, ms: 0, from: REST, to: REST, easing: Easing::Linear }
}

const fn swing(svg: &'static str, ms: u64, from: Pose, to: Pose) -> Layer {
    Layer { svg, ms, from, to, easing: Easing::EaseInOut }
}

const fn x(x: f32) -> Pose {
    Pose { x, ..REST }
}

const fn y(y: f32) -> Pose {
    Pose { y, ..REST }
}

const fn tall(height: f32) -> Pose {
    Pose { scale: (1.0, height), ..REST }
}

macro_rules! shape {
    ($shape:literal) => {
        concat!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">"#, $shape, "</svg>")
    };
}

const BARS: [&str; 3] = [
    shape!(r#"<rect x="2" y="2.5" width="4.4" height="19" rx="2.2"/>"#),
    shape!(r#"<rect x="9.8" y="2.5" width="4.4" height="19" rx="2.2"/>"#),
    shape!(r#"<rect x="17.6" y="2.5" width="4.4" height="19" rx="2.2"/>"#),
];

const START: &[Layer] = &[
    swing(
        shape!(r#"<path d="M6.25 3.5H3Q1 3.5 1 5.5V18.5Q1 20.5 3 20.5H6.25a1.75 1.75 0 0 0 0-3.5H4.5V7H6.25a1.75 1.75 0 0 0 0-3.5Z"/>"#),
        1680,
        x(0.0),
        x(0.08),
    ),
    swing(
        shape!(r#"<path d="M17.75 3.5H21Q23 3.5 23 5.5V18.5Q23 20.5 21 20.5H17.75a1.75 1.75 0 0 1 0-3.5H19.5V7H17.75a1.75 1.75 0 0 1 0-3.5Z"/>"#),
        1680,
        x(0.0),
        x(-0.08),
    ),
];

const THINK: &[Layer] = &[
    swing(
        shape!(r#"<circle cx="4" cy="12" r="2.6"/><circle cx="20" cy="12" r="2.6"/>"#),
        2100,
        y(-0.04),
        y(0.04),
    ),
    swing(shape!(r#"<circle cx="12" cy="12" r="2.6"/>"#), 2100, y(0.09), y(-0.09)),
];

const WORK: &[Layer] = &[
    swing(BARS[0], 880, tall(0.34), tall(0.7225)),
    swing(BARS[1], 1120, tall(0.85), tall(0.391)),
    swing(BARS[2], 980, tall(0.306), tall(0.8075)),
];

/// Starts from the other end than `WORK`, which it would look like at rest.
const RUN: &[Layer] = &[
    swing(BARS[0], 440, tall(0.85), tall(0.3)),
    swing(BARS[1], 560, tall(0.345), tall(1.0)),
    swing(BARS[2], 490, tall(0.95), tall(0.27)),
];

const WRITE: &[Layer] = &[
    still(shape!(
        r#"<rect x="2" y="3.25" width="20" height="3.5" rx="1.75"/><rect x="2" y="10.25" width="13.5" height="3.5" rx="1.75"/><rect x="2" y="17.25" width="10" height="3.5" rx="1.75"/>"#
    )),
    // The end slides over the line that stays, so both keep their round ends.
    swing(shape!(r#"<rect x="2" y="17.25" width="10" height="3.5" rx="1.75"/>"#), 1540, x(0.0), x(0.25)),
];

const ASK: &[Layer] = &[Layer {
    svg: shape!(
        r#"<path fill-rule="evenodd" d="M7 2H17Q23 2 23 8V13.5Q23 19.5 17 19.5H12L6.5 23Q5 24 5 22V19.3Q1 18.5 1 13.5V8Q1 2 7 2ZM10 6.5a2 2 0 0 1 4 0l-.25 3a1.75 1.75 0 0 1-3.5 0ZM10.1 15.1a1.9 1.9 0 1 0 3.8 0a1.9 1.9 0 1 0-3.8 0Z"/>"#
    ),
    ms: 3400,
    from: Pose { scale: (0.96, 0.96), ..REST },
    to: Pose { y: -0.055, turn: -6.0, ..REST },
    easing: Easing::Heartbeat,
}];

const FAILED: &[Layer] = &[still(shape!(
    r#"<path d="M12 9l5-5a2.12 2.12 0 0 1 3 3l-5 5 5 5a2.12 2.12 0 0 1-3 3l-5-5-5 5a2.12 2.12 0 0 1-3-3l5-5-5-5a2.12 2.12 0 0 1 3-3Z"/>"#
))];

const DONE: &[Layer] = &[still(shape!(
    r#"<path d="M4 12.5 9.7 18.2 20.2 6.3" fill="none" stroke="currentColor" stroke-width="3.8" stroke-linecap="round" stroke-linejoin="round"/>"#
))];

const ASLEEP: &[Layer] = &[still(shape!(
    r#"<path d="M12 3.2a6.4 6.4 0 0 0 8.8 8.8A9 9 0 1 1 12 3.2Z" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linejoin="round"/>"#
))];

impl Status {
    fn layers(self) -> &'static [Layer] {
        match self {
            Self::Start => START,
            Self::Think => THINK,
            Self::Work => WORK,
            Self::Run => RUN,
            Self::Write => WRITE,
            Self::Ask => ASK,
            Self::Failed => FAILED,
            Self::Done => DONE,
            Self::Asleep => ASLEEP,
        }
    }

    fn color(self, th: KarasTheme) -> Hsla {
        match self {
            Self::Start | Self::Think | Self::Work | Self::Asleep => th.muted_fg,
            Self::Run | Self::Write | Self::Done => th.primary,
            Self::Ask => terracotta(th),
            Self::Failed => th.danger,
        }
    }
}

impl Layer {
    /// `grown` and `alpha` are the whole mark's.
    fn draw(&self, side: f32, color: Hsla, grown: f32, alpha: f32) -> Svg {
        let at = |pose: Pose| {
            let (width, height) = pose.scale;
            Transformation::scale(size(width * grown, height * grown))
                .with_translation(point(px(pose.x * side * grown), px(pose.y * side * grown)))
                .with_rotation(radians(pose.turn.to_radians()))
                .with_alpha(pose.alpha * alpha)
        };
        let way = TimedTransformation::new(Duration::from_millis(self.ms))
            .from(at(self.from))
            .to(at(self.to))
            .with_easing(self.easing)
            .with_max_fps(30.0);
        svg()
            .data(self.svg.as_bytes())
            .absolute()
            .inset_0()
            .size_full()
            .text_color(color)
            .with_timed_transformation(if self.easing == Easing::EaseInOut { way.alternate() } else { way })
    }
}

/// The mark of a state, in a square of `side`. Where the state changes while the mark is in view,
/// the new one lands. `id` says whose state it is, and is the same for all of its states.
pub fn status_mark(id: impl Into<SharedString>, status: Status, side: f32, th: KarasTheme) -> StatusMark {
    StatusMark { id: id.into(), status, side, color: status.color(th) }
}

#[derive(IntoElement)]
pub struct StatusMark {
    id: SharedString,
    status: Status,
    side: f32,
    color: Hsla,
}

impl RenderOnce for StatusMark {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, status, side, color } = self;
        // Forgotten once the mark is out of view, so nothing lands by being scrolled to.
        let seen = window.use_keyed_state(id.clone(), cx, |_, _| Cell::new((status, 0_usize)));
        let seen = seen.read(cx);
        let (before, changes) = seen.get();
        let changes = changes + usize::from(before != status);
        seen.set((status, changes));

        let layers = move |grown: f32, alpha: f32| {
            status.layers().iter().map(move |layer| layer.draw(side, color, grown, alpha))
        };
        let mark = div().key(format!("{id}-{status:?}")).relative().flex_shrink_0().size(px(side));
        if changes == 0 {
            return mark.children(layers(1.0, 1.0)).into_any_element();
        }
        mark.with_animation(
            ("status-lands", changes),
            Animation::new(Duration::from_millis(300)),
            move |mark, t| {
                let (grown, alpha) = landing(t);
                mark.children(layers(grown, alpha))
            },
        )
        .into_any_element()
    }
}

/// Comes up a bit too large, and settles.
fn landing(t: f32) -> (f32, f32) {
    const PEAK: f32 = 0.6;
    if t < PEAK {
        let t = ease_out_expo(t / PEAK);
        (0.3 + 0.88 * t, t)
    } else {
        (1.18 - 0.18 * ease_out_expo((t - PEAK) / (1.0 - PEAK)), 1.0)
    }
}
