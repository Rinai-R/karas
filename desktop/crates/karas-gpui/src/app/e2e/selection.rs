//! The bar beside a selection, and who may copy it.
use serde_json::json;

use super::diff::{a_change, code, open_panel, turn};
use super::*;
use crate::content::chat_selection::selected_text;
use crate::platform::macos_chrome::{COPY_SIGNS, CopySigns, RELEASED};
use crate::ui::components::InputCopy;

const ANSWER: &str = "A short line.\n\nThe receiver stays simple and needs no buffer. The price is that two good frames were sent twice, which costs a lot on a line that loses many of them, and the longer the line is the more of them are under way when one is lost, so the more are sent again for nothing.\n\n- One point\n- Another point\n- The last point\n\nThe end of it.";

pub(super) fn answered(core: &FakeCore) {
    let address = core.add_session("omp", "alpha");
    core.record(&address, json!({ "role": "user", "content": [{ "type": "text", "text": "Why?" }] }));
    core.reply(&address, &(0..12).map(|_| ANSWER).collect::<Vec<_>>().join("\n\n").replacen("A short", "The first short", 1));
}

fn feed(t: &mut E2e) -> Bounds<Pixels> {
    t.app(|app, _| app.chat_scroll_handle.bounds())
}

/// Selects from the start of the first text with `from` to the end of the next with `to`.
pub(super) fn select(t: &mut E2e, from: &str, to: &str) -> (Bounds<Pixels>, Bounds<Pixels>) {
    let (from, to) = (t.text_bounds(from), t.text_bounds(to));
    let start = point(from.left() + px(1.0), from.top() + px(9.0));
    t.drag(start, point(to.right() - px(1.0), to.bottom() - px(9.0)));
    t.run(400);
    (from, to)
}

/// The bar, which has to be whole and within `view`.
#[track_caller]
fn bar(t: &mut E2e, view: Bounds<Pixels>) -> Bounds<Pixels> {
    let bar = t.bounds("selection-bar");
    assert!(bar.size.height > px(20.0), "{bar:?} is cut off");
    let inside = view.contains(&bar.origin) && view.contains(&bar.bottom_right());
    assert!(inside, "{bar:?} leaves {view:?}");
    bar
}

#[derive(Debug, PartialEq)]
enum On {
    Above,
    Below,
}

/// The bar has to be next to the line that has `at`, where the mouse was let go, and centred on that.
#[track_caller]
fn assert_beside(bar: Bounds<Pixels>, at: Point<Pixels>, on: On) {
    assert!((bar.center().x - at.x).abs() < px(1.0), "{bar:?} isn't centred on {at:?}");
    let away = if on == On::Above { at.y - bar.bottom() } else { bar.top() - at.y };
    // A line is 24 pixels high at most.
    assert!(away >= px(5.0) && away <= px(31.0), "{bar:?} is {away:?} from {at:?}, {on:?}");
}

fn click_times(t: &mut E2e, at: Point<Pixels>, times: usize) {
    t.move_to(at, None);
    for n in 1..=times {
        t.press(MouseButton::Left, n);
        t.release(MouseButton::Left, n);
    }
    t.run(400);
}

fn open_at_the_top(t: &mut E2e) -> Bounds<Pixels> {
    t.open_session("t1");
    t.until_text("The end of it.");
    let view = feed(t);
    t.move_to(view.center(), None);
    t.wheel(5000.0);
    t.run(300);
    view
}

#[test]
fn the_bar_of_a_selection_comes_up_where_the_mouse_was_let_go() {
    e2e(answered, |t| {
        let view = open_at_the_top(t);
        let long = t.text_bounds("The receiver stays simple");
        let short = t.text_bounds("Another point");
        // Letters of its first and second line, and of the end of a list below.
        let first = point(long.left() + px(400.0), long.top() + px(9.0));
        let second = point(long.left() + px(300.0), long.top() + px(33.0));
        let below = point(short.left() + px(40.0), short.center().y);
        for (what, from, to, on) in [
            ("down", first, below, On::Below),
            ("down_a_line", first, second, On::Below),
            ("up", below, second, On::Above),
            ("up_a_line", second, first, On::Above),
            ("along_a_line", second, second + point(px(90.0), px(3.0)), On::Above),
            ("back_along_a_line", second, second - point(px(90.0), px(3.0)), On::Above),
            // Beside the text it is on the line all the same.
            ("beside", first, point(short.left() + px(300.0), short.center().y), On::Below),
        ] {
            t.drag(from, to);
            t.run(400);
            let bar = bar(t, view);
            t.shot(what);
            assert_beside(bar, to, on);
            t.keys("escape");
            t.until("the bar to go", |t| t.all("selection-bar").is_empty());
        }

        // Further clicks at the same place don't hit it.
        click_times(t, second, 2);
        assert_beside(bar(t, view), second, On::Above);
        t.press(MouseButton::Left, 3);
        t.release(MouseButton::Left, 3);
        t.run(400);
        assert_beside(bar(t, view), second, On::Above);
        assert!(selected_text().unwrap().starts_with("The receiver stays"));
        t.shot("clicked");
        assert_eq!(t.app(|app, cx| app.composer_input.read(cx).text().to_string()), "");
    });
}

#[test]
fn the_bar_of_a_selection_is_whole_at_every_edge() {
    e2e(answered, |t| {
        let view = open_at_the_top(t);
        let text = t.text_bounds("The receiver stays simple");
        let start = point(text.left() + px(300.0), text.top() + px(33.0));
        let right = view.right() - px(3.0);
        for (what, to, on) in [
            ("left", point(view.left() + px(3.0), start.y), On::Above),
            ("right", point(right, start.y), On::Above),
            ("outside_right", point(right + px(400.0), start.y), On::Above),
        ] {
            t.drag(start, to);
            t.run(400);
            let bar = bar(t, view);
            t.shot(what);
            let edge = to.x.clamp(view.left(), view.right());
            let away = (edge - bar.left()).min(bar.right() - edge).abs();
            assert!(away < px(12.0), "{what}: {bar:?} is {away:?} from {to:?}");
            assert_beside(Bounds::centered_at(point(to.x, bar.center().y), bar.size), to, on);
        }

        // There is no room on in the direction of the drag.
        let top = t.text_bounds("The first short");
        t.move_to(view.center(), None);
        t.wheel(-f32::from(top.top() - view.top() - px(4.0)));
        t.run(300);
        let top = t.text_bounds("The first short");
        let from = t.text_bounds("One point").center();
        t.drag(from, top.center());
        t.run(400);
        assert_beside(bar(t, view), top.center(), On::Below);
        t.shot("top");
        t.keys("escape");
        // Past the edge the feed scrolls, and what counts is the nearest point inside.
        let from = t.text_bounds("One point").center();
        let out = point(view.center().x, view.bottom() + px(30.0));
        t.drag(from, out);
        t.run(400);
        let bar = bar(t, view);
        t.shot("bottom");
        assert!((bar.center().x - out.x).abs() < px(1.0));
        let away = view.bottom() - bar.bottom();
        assert!(away >= px(5.0) && away < px(48.0), "{bar:?} {view:?}");
    });
}

#[test]
fn the_bar_of_a_selection_goes_with_its_text() {
    e2e(answered, |t| {
        let view = open_at_the_top(t);
        let from = t.text_bounds("The first short").center();
        let to = t.text_bounds("Another point").center();
        t.drag(from, to);
        t.run(400);
        let mut last = bar(t, view);
        assert_beside(last, to, On::Below);
        t.move_to(view.center(), None);
        let mut at = to;
        while at.y > view.top() + px(40.0) {
            t.wheel(-30.0);
            at.y -= px(30.0);
            let now = bar(t, view);
            assert_eq!(now.origin, last.origin - point(px(0.0), px(30.0)));
            assert_beside(now, at, On::Below);
            last = now;
        }
        t.shot("scrolled");
        // It leaves with its line, and comes back with it.
        t.wheel(-150.0);
        t.run(300);
        assert!(!t.sees("selection-bar"));
        t.wheel(150.0);
        t.run(300);
        assert_eq!(bar(t, view), last);

        // Without the sidebar the text is elsewhere, and as wide as before.
        let was = t.text_bounds("Another point");
        t.keys("cmd-b");
        t.run(700);
        let now = t.text_bounds("Another point");
        assert_ne!(now.left(), was.left());
        let moved = feed(t);
        let shifted = bar(t, moved);
        assert!((shifted.left() - last.left() - (now.left() - was.left())).abs() < px(1.0));
        t.keys("cmd-b");
        t.run(700);

        // The panel makes the text narrower, so that the end of the second line goes to the third.
        let text = t.text_bounds("The receiver stays simple");
        t.move_to(view.center(), None);
        t.wheel(f32::from(view.top() + px(200.0) - text.top()));
        t.run(300);
        let text = t.text_bounds("The receiver stays simple");
        let first = point(text.left() + px(200.0), text.top() + px(9.0));
        t.drag(first, point(text.right() - px(2.0), text.top() + px(33.0)));
        t.run(400);
        assert!(bar(t, view).top() < text.bottom());
        t.click("hdr-insp-toggle");
        t.run(700);
        let narrow = t.text_bounds("The receiver stays simple");
        assert!(narrow.size.width < text.size.width);
        let view = feed(t);
        let bar = bar(t, view);
        t.shot("wrapped_anew");
        let away = bar.top() - narrow.bottom();
        assert!(away >= px(0.0) && away < px(12.0), "{bar:?} is {away:?} from {narrow:?}");
    });
}

#[test]
fn the_bar_fits_into_the_panels_beside_the_conversation() {
    e2e(|core| a_change(core, "omp"), |t| {
        t.until_text("排好了");
        select(t, "排好了", "排好了");
        t.click("sel-side-chat");
        t.click("side-input");
        t.type_text("Why?");
        t.keys("enter");
        t.until("the side chat", |t| t.core.calls("terminal.run").len() == 1);
        t.core.reply("t2", "Because the earliest stop has to come first, whatever the order they were added in.");
        t.until_text("whatever the order");
        t.run(600);
        let view = t.app(|app, _| app.side_scroll.bounds());
        let text = t.text_bounds("whatever the order");
        let start = point(text.left() + px(40.0), text.top() + px(9.0));
        for to in [point(view.right() - px(2.0), start.y + px(24.0)), start - point(px(36.0), px(0.0))] {
            t.drag(start, to);
            t.run(400);
            let bar = bar(t, view);
            let away = if to.y > start.y { bar.top() - to.y } else { to.y - bar.bottom() };
            assert!(away >= px(5.0) && away <= px(31.0), "{bar:?} is {away:?} from {to:?}");
        }
        assert!(t.sees("side-sel-quote"));
        t.shot("side");
        t.click("side-close");
        t.run(600);

        open_panel(t);
        turn(t, "trip.ts");
        let from = code(t, "trip.ts", "const found", 2.0);
        let view = t.app(|app, _| app.reviews.scroll.bounds());
        let to = from + point(px(120.0), px(38.0));
        t.drag(from, to);
        t.run(400);
        assert_beside(bar(t, view), to, On::Below);
        assert!(t.sees("diff-sel-comment"));
        t.shot("changes");
    });
}

/// Tries every way to copy `text`, which is selected and has the focus if it can have it.
#[track_caller]
fn assert_only_the_person_copies(t: &mut E2e, text: &str) {
    const KEY: Option<bool> = Some(false);
    const POSTED: Option<bool> = Some(true);
    let now = Duration::ZERO;
    let later = Duration::from_millis(1500);
    for (what, key_is_posted, menu_in_use, since_release, copies) in [
        ("a tool in the menu bar right after selecting", None, false, now, false),
        ("the key of a tool right after selecting", POSTED, false, now, false),
        ("a tool in the menu bar later", None, false, later, true),
        ("the key of a tool later", POSTED, false, later, true),
        ("a pick in the menu bar right after selecting", None, true, now, true),
        ("a pick there with the keyboard", KEY, true, now, true),
        ("a pick there after a tool pressed a key", POSTED, true, now, true),
        ("a pick there that no menu told of", None, false, later, true),
        ("the keyboard right after selecting", KEY, false, now, true),
    ] {
        t.window(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into())));
        COPY_SIGNS.set(Some(CopySigns { key_is_posted, menu_in_use }));
        RELEASED.set(Some(Instant::now() - since_release));
        if key_is_posted.is_some() && !menu_in_use {
            t.keys("cmd-c");
        } else {
            // As from the menu bar.
            t.window(|window, cx| window.dispatch_action(Box::new(InputCopy), cx));
        }
        COPY_SIGNS.set(None);
        t.run(60);
        assert_eq!(t.clipboard(), if copies { text } else { "before" }, "{what}");
        assert_eq!(t.app(|app, _| app.said()), None, "{what}");
    }
}

#[test]
fn a_tool_that_reads_a_selection_leaves_the_clipboard_alone() {
    e2e(answered, |t| {
        t.open_session("t1");
        t.until_text("The end of it.");
        let view = feed(t);
        t.move_to(view.center(), None);
        t.wheel(5000.0);
        t.run(300);
        RELEASED.set(None);
        select(t, "The first short", "The first short");
        assert!(RELEASED.get().is_some());
        assert_only_the_person_copies(t, "The first short line.");
        assert!(t.sees("selection-bar"));
        // Also one that ends outside of the window.
        RELEASED.set(None);
        let from = t.text_bounds("The first short").center();
        t.drag(from, point(view.center().x, px(950.0)));
        assert!(RELEASED.get().is_some());
        t.keys("escape");

        t.click("composer-input");
        t.type_text("a draft");
        t.keys("cmd-a");
        assert_only_the_person_copies(t, "a draft");
    });
}

#[test]
fn a_tool_that_reads_the_terminal_leaves_the_clipboard_alone() {
    e2e(super::terminal::with_screen, |t| {
        super::terminal::show_terminal(t);
        super::terminal::print(t, "wide");
        t.keys("cmd-a");
        assert_only_the_person_copies(t, "wide");
    });
}

#[test]
fn a_triple_click_takes_a_line_and_blanks_offer_nothing() {
    let code = |core: &FakeCore| {
        let address = core.add_session("omp", "alpha");
        core.reply(&address, "Run it:\n\n```sh\ncargo check\n    \ncargo test\n```\n");
    };
    e2e(code, |t| {
        t.open_session("t1");
        let block = t.text_bounds("cargo check");
        click_times(t, point(block.left() + px(20.0), block.bottom() - px(8.0)), 3);
        assert_eq!(selected_text().as_deref(), Some("cargo test"));
        assert!(t.sees("selection-bar"));
        click_times(t, point(block.left() + px(8.0), block.center().y), 3);
        assert_eq!(selected_text().as_deref(), Some("    "));
        assert!(!t.sees("selection-bar"));
    });
}
