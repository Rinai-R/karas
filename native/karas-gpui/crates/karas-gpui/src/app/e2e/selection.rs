//! The bar beside a selection, and what says that something was copied.
use serde_json::json;

use super::diff::{a_change, code, open_panel, turn};
use super::*;
use crate::components::InputCopy;
use crate::macos_chrome::ASKED_BY_APP;

const ANSWER: &str = "A short line.\n\nThe receiver stays simple and needs no buffer. The price is that two good frames were sent twice, which costs a lot on a line that loses many of them, and the longer the line is the more of them are under way when one is lost, so the more are sent again for nothing.\n\n- One point\n- Another point\n- The last point\n\nThe end of it.";

fn answered(core: &FakeCore) {
    let address = core.add_session("omp", "alpha");
    core.record(&address, json!({ "role": "user", "content": [{ "type": "text", "text": "Why?" }] }));
    core.reply(&address, &(0..12).map(|_| ANSWER).collect::<Vec<_>>().join("\n\n").replacen("A short", "The first short", 1));
}

fn feed(t: &mut E2e) -> Bounds<Pixels> {
    t.app(|app, _| app.chat_scroll_handle.bounds())
}

/// Selects from the start of the first text with `from` to the end of the next with `to`.
fn select(t: &mut E2e, from: &str, to: &str) -> (Bounds<Pixels>, Bounds<Pixels>) {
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

/// Whether there is nothing but the ground where the bar was, once nothing is selected.
fn is_empty_below(t: &mut E2e, bar: Bounds<Pixels>) -> bool {
    t.keys("escape");
    t.until("the bar to go", |t| t.all("selection-bar").is_empty());
    let below = t.picture_of(bar);
    let ground = *below.get_pixel(0, 0);
    below.pixels().all(|p| p.0.iter().zip(ground.0).all(|(a, b)| a.abs_diff(b) < 8))
}

#[test]
fn the_bar_of_a_selection_hides_nothing_where_there_is_room() {
    e2e(answered, |t| {
        t.open_session("t1");
        t.until_text("The end of it.");
        let view = feed(t);
        t.move_to(view.center(), None);
        t.wheel(5000.0);
        t.run(300);
        for (from, to) in [
            ("The first short", "The first short"),
            ("One point", "One point"),
            ("One point", "The last point"),
            ("Another point", "The end of it."),
        ] {
            select(t, from, to);
            let bar = bar(t, view);
            t.shot(&format!("{from}-{to}").replace(' ', "_"));
            assert!(is_empty_below(t, bar), "from {from} to {to}: {bar:?} hides something");
        }

        // Within a paragraph it can't but hide a line, never the one that is selected.
        let text = t.text_bounds("The receiver stays simple");
        let word = point(text.left() + px(300.0), text.top() + px(33.0));
        t.move_to(word, None);
        for n in 1..=2 {
            t.press(MouseButton::Left, n);
            t.release(MouseButton::Left, n);
        }
        t.run(400);
        let bar = bar(t, view);
        assert!(bar.bottom() < word.y - px(5.0) || bar.top() > word.y + px(5.0), "{bar:?} {word:?}");
        t.shot("word");
    });
}

#[test]
fn the_bar_of_a_selection_stays_in_the_view() {
    e2e(answered, |t| {
        t.open_session("t1");
        t.until_text("The end of it.");
        let view = feed(t);
        t.move_to(view.center(), None);
        t.wheel(5000.0);
        t.run(300);
        // The end of a line that is as wide as the column.
        let text = t.text_bounds("The receiver stays simple");
        let end = point(text.right() - px(4.0), text.top() + px(9.0));
        t.drag(end - point(px(40.0), px(0.0)), end);
        t.run(400);
        bar(t, view);

        // Its first line leaves the view, then all of its ends have.
        let from = t.text_bounds("The first short").center();
        t.drag(from, point(view.center().x, view.bottom() - px(3.0)));
        t.move_to(view.center(), None);
        for _ in 0..8 {
            bar(t, view);
            t.wheel(-40.0);
            t.run(60);
        }
        t.shot("scrolled");
        // It goes with what it belongs to.
        t.wheel(-5000.0);
        t.run(300);
        assert!(!t.sees("selection-bar"));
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
        select(t, "whatever the order", "whatever the order");
        let view = t.app(|app, _| app.side_scroll.bounds());
        bar(t, view);
        assert!(t.sees("side-sel-quote") && t.sees("side-sel-copy"));
        t.shot("side");
        t.click("side-close");
        t.run(600);

        open_panel(t);
        turn(t, "trip.ts");
        let from = code(t, "trip.ts", "const found", 2.0);
        t.drag(from, from + point(px(120.0), px(0.0)));
        t.run(400);
        let view = t.app(|app, _| app.reviews.scroll.bounds());
        bar(t, view);
        assert!(t.sees("diff-sel-comment") && t.sees("diff-sel-copy"));
        t.shot("changes");
    });
}

#[test]
fn a_copy_is_told_by_a_check_mark_unless_another_app_asked_for_it() {
    e2e(answered, |t| {
        t.open_session("t1");
        t.until_text("The end of it.");
        let told = |t: &mut E2e| t.app(|app, _| app.status_banner.clone());
        let clear = |t: &mut E2e| t.window(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into())));
        let pick = |t: &mut E2e| {
            t.window(|window, cx| window.dispatch_action(Box::new(InputCopy), cx));
            t.run(60);
        };
        let view = feed(t);
        t.move_to(view.center(), None);
        t.wheel(5000.0);
        select(t, "The first short", "The first short");
        for (n, copy) in [
            (|t: &mut E2e| t.click("sel-copy")) as fn(&mut E2e),
            |t| t.keys("cmd-c"),
            // As from the menu bar.
            |t| t.window(|window, cx| window.dispatch_action(Box::new(InputCopy), cx)),
        ].into_iter().enumerate() {
            clear(t);
            assert!(!t.sees("selection-copied"));
            copy(t);
            t.until("the check mark", |t| t.sees("selection-copied"));
            assert_eq!((t.clipboard().as_str(), told(t)), ("The first short line.", None), "{n}");
            t.until("the check mark to go", |t| !t.sees("selection-copied"));
            assert!(t.sees("selection-bar"));
        }

        // A tool that reads the selection gets it, and nothing says so.
        ASKED_BY_APP.set(true);
        for by_key in [true, false] {
            clear(t);
            if by_key { t.keys("cmd-c") } else { pick(t) }
            assert_eq!((t.clipboard().as_str(), told(t)), ("The first short line.", None));
            assert!(!t.sees("selection-copied") && t.sees("selection-bar"));
        }
        ASKED_BY_APP.set(false);

        // The mark belongs to what was copied, not to what is selected next.
        t.keys("cmd-c");
        t.until("the check mark", |t| t.sees("selection-copied"));
        select(t, "One point", "One point");
        assert!(!t.sees("selection-copied"));

        // Where no bar shows, the line above the composer says it.
        t.move_to(view.center(), None);
        t.wheel(-5000.0);
        t.run(200);
        assert!(!t.sees("selection-bar"));
        t.keys("cmd-c");
        assert_eq!((t.clipboard().as_str(), told(t).as_deref()), ("One point", Some("Copied selection")));
    });
}
