//! The frame of the window: the buttons that close it and the like, its edges, and what moves it.
//! macOS draws its own. On Windows they are where and as Windows has them, and on Linux where the
//! desktop is set to have them.

use std::sync::atomic::{AtomicU32, Ordering};

use gpui::{App, Div, InteractiveElement, MouseButton, Pixels, Size, Window, WindowControlArea};

/// How much of the top of the window its buttons take, as the bits of an `f32`.
static LEFT: AtomicU32 = AtomicU32::new(0);
static RIGHT: AtomicU32 = AtomicU32::new(0);
/// How far the cards below them are from the edge.
static AROUND: AtomicU32 = AtomicU32::new(0);

/// What is at the top left begins this far from the edge of its card, past the window's buttons.
pub fn left() -> f32 {
    if cfg!(target_os = "macos") { 80.0 } else { 10.0 + f32::from_bits(LEFT.load(Ordering::Relaxed)) }
}

/// What is at the top right ends this much earlier.
pub fn right() -> f32 {
    f32::from_bits(RIGHT.load(Ordering::Relaxed))
}

/// Whether the desktop can show through the window, blurred.
pub fn has_glass() -> bool {
    imp::has_glass()
}

/// Has a part of the window move it, as a title bar does, and make it large with a double click.
pub fn moves_window(bar: Div) -> Div {
    let bar = bar.window_control_area(WindowControlArea::Drag);
    imp::moves_window(bar.on_mouse_down(MouseButton::Left, |ev, window, _| {
        if ev.click_count == 2 {
            window.titlebar_double_click();
        }
    }))
}

/// Notes what the buttons take, where the cards are `gap` from the edge.
pub fn measure(gap: f32, window: &Window, cx: &App) {
    AROUND.store(gap.to_bits(), Ordering::Relaxed);
    let (left, right) = imp::widths(window, cx);
    for (kept, width) in [(&LEFT, left), (&RIGHT, right)] {
        kept.store((width - gap).max(0.0).to_bits(), Ordering::Relaxed);
    }
}

/// How large the window opens: as it is meant to, unless the screen is smaller. macOS sees to that
/// itself. Elsewhere its top would be out of reach.
pub fn first_size(meant: Size<Pixels>, cx: &App) -> Size<Pixels> {
    /// Around it, for a taskbar too.
    const ROOM: f32 = 0.9;
    match cx.primary_display().map(|display| display.bounds().size) {
        Some(screen) if !cfg!(target_os = "macos") => meant.min(&screen.map(|side| side * ROOM)),
        _ => meant,
    }
}

pub use imp::view;

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use crate::ui::theme::KarasTheme;

    pub fn has_glass() -> bool {
        true
    }

    pub fn moves_window(bar: Div) -> Div {
        bar
    }

    pub fn widths(_: &Window, _: &App) -> (f32, f32) {
        (0.0, 0.0)
    }

    /// Nothing: the system draws it.
    pub fn view(_: KarasTheme, _: &Window, _: &App, _: impl Fn(&mut Window, &mut App) + Clone + 'static) -> Option<Div> {
        None
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use gpui::{FontFallbacks, Hsla, font, prelude::*, px, rgb, white};

    use super::*;
    use crate::ui::mark::Key;
    use crate::ui::theme::{KarasTheme, with_alpha};

    /// As Windows 11 draws them.
    const WIDTH: f32 = 46.0;
    const HEIGHT: f32 = 32.0;

    pub fn has_glass() -> bool {
        true
    }

    pub fn moves_window(bar: Div) -> Div {
        bar
    }

    pub fn widths(window: &Window, _: &App) -> (f32, f32) {
        (0.0, if window.is_fullscreen() { 0.0 } else { WIDTH * 3.0 })
    }

    /// Windows does what they are for, also the layouts that come up over the middle one.
    pub fn view(
        th: KarasTheme,
        window: &Window,
        _: &App,
        _: impl Fn(&mut Window, &mut App) + Clone + 'static,
    ) -> Option<Div> {
        if window.is_fullscreen() {
            return None;
        }
        let mut glyphs = font("Segoe Fluent Icons");
        // Windows 10 has the same signs in another one.
        glyphs.fallbacks = Some(FontFallbacks::from_fonts(vec!["Segoe MDL2 Assets".to_string()]));
        let active = window.is_window_active();
        let button = |id: &'static str, area, sign: &'static str, over: Hsla, sign_over: Hsla| {
            gpui::div()
                .key(id)
                .window_control_area(area)
                .occlude()
                .w(px(WIDTH))
                .h(px(HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .font(glyphs.clone())
                .text_size(px(10.0))
                .text_color(if active { th.fg } else { with_alpha(th.fg, 0.45) })
                .hover(move |s| s.bg(over).text_color(sign_over))
                .active(move |s| s.bg(with_alpha(over, over.a * 0.8)))
                .child(sign)
        };
        let plain = with_alpha(th.fg, 0.08);
        let close: Hsla = rgb(0xc42b1c).into();
        let larger = if window.is_maximized() { "\u{e923}" } else { "\u{e922}" };
        Some(
            gpui::div()
                .absolute()
                .top_0()
                .right_0()
                .flex()
                .child(button("win-min", WindowControlArea::Min, "\u{e921}", plain, th.fg))
                .child(button("win-max", WindowControlArea::Max, larger, plain, th.fg))
                .child(button("win-close", WindowControlArea::Close, "\u{e8bb}", close, white())),
        )
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::cell::Cell;

    use gpui::{
        CursorStyle, Decorations, ResizeEdge, WindowButton, WindowButtonLayout, prelude::*, px,
    };

    use super::*;
    use crate::ui::components::svg_icon;
    use crate::ui::mark::Key;
    use crate::ui::theme::{KarasTheme, with_alpha};

    const SIZE: f32 = 24.0;
    const GAP: f32 = 8.0;
    /// From the edge of the card. So they are in line with the rest of its header.
    const EDGE: f32 = 10.0;

    fn edge() -> f32 {
        EDGE + f32::from_bits(AROUND.load(Ordering::Relaxed))
    }

    /// Only KDE blurs what is behind a window, and only on Wayland. Without that the text behind it
    /// would mix with what is in it.
    pub fn has_glass() -> bool {
        let is_kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|name| name.contains("KDE"));
        is_kde && std::env::var_os("WAYLAND_DISPLAY").is_some()
    }

    pub fn moves_window(bar: Div) -> Div {
        thread_local! {
            /// The button went down on a bar. The window only moves once the mouse does, or a double
            /// click would never come.
            static HELD: Cell<bool> = const { Cell::new(false) };
        }
        bar.on_mouse_down(MouseButton::Left, |ev, window, _| {
            HELD.set(ev.click_count == 1);
            if ev.click_count == 2 {
                window.zoom_window();
            }
        })
        .on_mouse_up(MouseButton::Left, |_, _, _| HELD.set(false))
        .on_mouse_down(MouseButton::Right, |ev, window, _| window.show_window_menu(ev.position))
        .on_mouse_move(|ev, window, _| {
            if ev.pressed_button == Some(MouseButton::Left) && HELD.take() {
                window.start_window_move();
            }
        })
    }

    /// `None` if the desktop draws them, or there is no place for them.
    fn layout(window: &Window, cx: &App) -> Option<WindowButtonLayout> {
        let own = matches!(window.window_decorations(), Decorations::Client { .. }) && !window.is_fullscreen();
        own.then(|| cx.button_layout().unwrap_or_else(WindowButtonLayout::linux_default))
    }

    pub fn widths(window: &Window, cx: &App) -> (f32, f32) {
        let width = |buttons: &[Option<WindowButton>]| match buttons.iter().flatten().count() {
            0 => 0.0,
            count => edge() + (SIZE + GAP) * count as f32,
        };
        layout(window, cx).map_or((0.0, 0.0), |layout| (width(&layout.left), width(&layout.right)))
    }

    /// The buttons, and the edges that make the window larger or smaller. `close` is for its button.
    pub fn view(
        th: KarasTheme,
        window: &Window,
        cx: &App,
        close: impl Fn(&mut Window, &mut App) + Clone + 'static,
    ) -> Option<Div> {
        let layout = layout(window, cx)?;
        let can = window.window_controls();
        let is_large = window.is_maximized();
        let button = |which: WindowButton| {
            let (id, icon) = match which {
                WindowButton::Minimize => ("win-min", "icons/minus.svg"),
                WindowButton::Maximize if is_large => ("win-max", "icons/copy.svg"),
                WindowButton::Maximize => ("win-max", "icons/square.svg"),
                WindowButton::Close => ("win-close", "icons/x.svg"),
            };
            let close = close.clone();
            gpui::div()
                .key(id)
                .occlude()
                .size(px(SIZE))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(with_alpha(th.fg, 0.08))
                .hover(move |s| s.bg(with_alpha(th.fg, 0.14)))
                .active(move |s| s.bg(with_alpha(th.fg, 0.22)))
                .child(svg_icon(icon, 12.0, th.fg))
                .on_click(move |_, window, cx| match which {
                    WindowButton::Minimize => window.minimize_window(),
                    WindowButton::Maximize => window.zoom_window(),
                    WindowButton::Close => close(window, cx),
                })
        };
        let row = |buttons: &[Option<WindowButton>]| {
            let there = buttons.iter().flatten().filter(|which| match which {
                WindowButton::Minimize => can.minimize,
                WindowButton::Maximize => can.maximize,
                WindowButton::Close => true,
            });
            gpui::div().absolute().top(px(edge())).flex().gap(px(GAP)).children(there.map(|which| button(*which)))
        };
        Some(
            gpui::div()
                .absolute()
                .inset_0()
                .when(!is_large, |d| d.children(edges()))
                .child(row(&layout.left).left(px(edge())))
                .child(row(&layout.right).right(px(edge()))),
        )
    }

    fn edges() -> [Div; 8] {
        const THIN: f32 = 4.0;
        const CORNER: f32 = 12.0;
        let side = |edge, cursor| {
            gpui::div().absolute().occlude().cursor(cursor).on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.start_window_resize(edge);
                cx.stop_propagation();
            })
        };
        let (thin, corner) = (px(THIN), px(CORNER));
        let (rows, columns) = (CursorStyle::ResizeUpDown, CursorStyle::ResizeLeftRight);
        let (falling, rising) = (CursorStyle::ResizeUpLeftDownRight, CursorStyle::ResizeUpRightDownLeft);
        [
            side(ResizeEdge::Top, rows).top_0().left(corner).right(corner).h(thin),
            side(ResizeEdge::Bottom, rows).bottom_0().left(corner).right(corner).h(thin),
            side(ResizeEdge::Left, columns).left_0().top(corner).bottom(corner).w(thin),
            side(ResizeEdge::Right, columns).right_0().top(corner).bottom(corner).w(thin),
            side(ResizeEdge::TopLeft, falling).top_0().left_0().size(thin * 2.0),
            side(ResizeEdge::BottomRight, falling).bottom_0().right_0().size(thin * 2.0),
            side(ResizeEdge::TopRight, rising).top_0().right_0().size(thin * 2.0),
            side(ResizeEdge::BottomLeft, rising).bottom_0().left_0().size(thin * 2.0),
        ]
    }
}
