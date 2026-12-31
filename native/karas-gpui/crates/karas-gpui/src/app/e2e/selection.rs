//! The bar beside a selection, and who may copy it.
use serde_json::json;

use super::diff::{a_change, code, open_panel, turn};
use super::*;
use crate::chat_selection::selected_text;
use crate::components::InputCopy;
use crate::macos_chrome::{COPY_SIGNS, CopySigns, RELEASED};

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
        assert!(t.sees("side-sel-quote"));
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
        assert_eq!(t.app(|app, _| app.status_banner.clone()), None, "{what}");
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
        let press = |t: &mut E2e, at: Point<Pixels>| {
            t.move_to(at, None);
            for n in 1..=3 {
                t.press(MouseButton::Left, n);
                t.release(MouseButton::Left, n);
            }
            t.run(300);
        };
        press(t, point(block.left() + px(20.0), block.bottom() - px(8.0)));
        assert_eq!(selected_text().as_deref(), Some("cargo test"));
        assert!(t.sees("selection-bar"));
        press(t, point(block.left() + px(8.0), block.center().y));
        assert_eq!(selected_text().as_deref(), Some("    "));
        assert!(!t.sees("selection-bar"));
    });
}
